//! The codes of a display, by its profile. Windows are of Display P3, and the system converts what they show to the display; who wants certain codes to
//! arrive has to go the same way backwards.
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{CGColor, CGColorRenderingIntent, CGColorSpace, CGColorSpaceModel, kCGColorSpaceExtendedLinearDisplayP3};

/// Points of a curve.
const POINTS: usize = 128;
/// What a display makes of its codes.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayCodes {
    /// Linear light of Display P3 that its full red, green and blue are.
    light: [[f64; 3]; 3],
    /// Light of each channel, 1 when it is full, at the codes (i / (POINTS - 1))²: as a code of sRGB, in which the curves of displays are nearly straight.
    curves: [Vec<f64>; 3],
}
/// A display with the codes of the window.
impl Default for DisplayCodes {
    fn default() -> Self {
        let line: Vec<f64> = (0..POINTS).map(at).collect();
        DisplayCodes { light: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], curves: [line.clone(), line.clone(), line] }
    }
}
fn at(i: usize) -> f64 {
    (i as f64 / (POINTS - 1) as f64).powi(2)
}
/// Code of sRGB (and Display P3) of a light, and back.
fn encode(v: f64) -> f64 {
    v.signum() * if v.abs() <= 0.003_130_8 { 12.92 * v.abs() } else { 1.055 * v.abs().powf(1.0 / 2.4) - 0.055 }
}
fn decode(v: f64) -> f64 {
    v.signum() * if v.abs() <= 0.040_45 { v.abs() / 12.92 } else { ((v.abs() + 0.055) / 1.055).powf(2.4) }
}
impl DisplayCodes {
    /// Of a profile of three channels. None: it is of another kind.
    pub fn of(cs: &CGColorSpace) -> Option<DisplayCodes> {
        if CGColorSpace::model(Some(cs)) != CGColorSpaceModel::RGB || CGColorSpace::number_of_components(Some(cs)) != 3 {
            return None;
        }
        // SAFETY: a constant name exported by CoreGraphics.
        let linear = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceExtendedLinearDisplayP3 }))?;
        let black = convert(cs, &linear, [0.0; 3])?;
        // (a profile may have a black that is not dark: what is above it counts)
        let shown = |c: [f64; 3]| convert(cs, &linear, c).map(|l| [0, 1, 2].map(|i| l[i] - black[i]));
        let mut o = DisplayCodes { light: [[0.0; 3]; 3], curves: Default::default() };
        for k in 0..3 {
            let one = |v: f64| shown([0, 1, 2].map(|i| if i == k { v } else { 0.0 }));
            let full = one(1.0)?;
            let lead = (0..3).max_by(|a, b| full[*a].total_cmp(&full[*b]))?;
            if !full.iter().all(|v| v.is_finite()) || full[lead] < 0.05 {
                return None;
            }
            let mut last = 0.0f64;
            for i in 0..POINTS {
                last = last.max(encode(one(at(i))?[lead] / full[lead]));
                o.curves[k].push(last)
            }
            o.light[k] = full;
        }
        Some(o)
    }
    /// Of the bytes of a profile.
    pub fn of_profile(icc: &[u8]) -> Option<DisplayCodes> {
        Self::of(&*space(icc)?)
    }
    /// What the window has to be for this code of the display, as a code of Display P3.
    pub fn window(&self, code: [f64; 3]) -> [f64; 3] {
        let l: [f64; 3] = [0, 1, 2].map(|k| decode(self.curve(k, code[k])));
        [0, 1, 2].map(|i| encode((0..3).map(|k| self.light[k][i] * l[k]).sum()))
    }
    /// Light of Display P3 of full red, green and blue.
    pub fn primaries(&self) -> [[f64; 3]; 3] {
        self.light
    }
    /// Light of a channel at a code, as a code of sRGB.
    pub fn curve(&self, channel: usize, code: f64) -> f64 {
        let (c, x) = (&self.curves[channel], code.clamp(0.0, 1.0).sqrt() * (POINTS - 1) as f64);
        let i = (x as usize).min(POINTS - 2);
        // (the points lie at squares of their number)
        let f = (code.clamp(0.0, 1.0) - at(i)) / (at(i + 1) - at(i));
        c[i] + (c[i + 1] - c[i]) * f
    }
    /// The code at which a channel has this light (as a code of sRGB).
    pub fn code(&self, channel: usize, light: f64) -> f64 {
        let c = &self.curves[channel];
        let i = c.partition_point(|v| *v < light).clamp(1, POINTS - 1);
        let f = if c[i] > c[i - 1] { ((light - c[i - 1]) / (c[i] - c[i - 1])).clamp(0.0, 1.0) } else { 1.0 };
        at(i - 1) + (at(i) - at(i - 1)) * f
    }
}
/// The bytes of a colour space, to know it again.
pub fn profile_of(cs: &CGColorSpace) -> Vec<u8> {
    CGColorSpace::icc_data(Some(cs)).map_or(vec![], |d| d.to_vec())
}
fn space(icc: &[u8]) -> Option<CFRetained<CGColorSpace>> {
    let d = CFData::from_bytes(icc);
    // SAFETY: the data outlives the call.
    unsafe { CGColorSpace::with_icc_data(Some(d.as_ref())) }
}
/// What the system makes of a colour of one space in another one.
fn convert(from: &CGColorSpace, to: &CGColorSpace, c: [f64; 3]) -> Option<[f64; 3]> {
    let c = [c[0], c[1], c[2], 1.0];
    // SAFETY: four components, as many as a space of three has with its alpha; the colour lives as long as its components are read.
    unsafe {
        let c = CGColor::new(Some(from), c.as_ptr())?;
        let c = CGColor::new_copy_by_matching_to_color_space(Some(to), CGColorRenderingIntent::RenderingIntentRelativeColorimetric, Some(&c), None)?;
        let p = CGColor::components(Some(&c));
        (CGColor::number_of_components(Some(&c)) == 4).then(|| [0, 1, 2].map(|i| *p.add(i)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::kCGColorSpaceExtendedDisplayP3;
    /// What is worked out here for a code arrives as that code when the system converts it: for displays of every gamma that a Mac has a profile of.
    #[test]
    fn the_system_makes_the_codes_of_them() {
        // SAFETY: a constant name exported by CoreGraphics.
        let p3 = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceExtendedDisplayP3 })).unwrap();
        let mut seen = vec![];
        for name in ["sRGB Profile.icc", "Display P3.icc", "AdobeRGB1998.icc", "Generic RGB Profile.icc", "DCI(P3) RGB.icc", "ITU-709.icc"] {
            let Ok(d) = std::fs::read(format!("/System/Library/ColorSync/Profiles/{name}")) else { continue };
            let s = space(&d).unwrap();
            let x = DisplayCodes::of(&s).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(DisplayCodes::of_profile(&profile_of(&s)).unwrap(), x, "{name} again");
            let mut worst = (0.0f64, String::new());
            let mut r = 7u32;
            let mut codes: Vec<[f64; 3]> = (0..=255).map(|i| [i as f64 / 255.0; 3]).collect();
            while codes.len() < 512 {
                codes.push([0; 3].map(|_| {
                    r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (r >> 16) as f64 / 65535.0
                }));
            }
            for c in codes {
                let back = convert(&p3, &s, x.window(c)).unwrap();
                for k in 0..3 {
                    let d = (back[k] - c[k]).abs() * 255.0;
                    if d > worst.0 {
                        worst = (d, format!("{name}: {c:?} comes out as {back:?}"))
                    }
                    let again = x.code(k, x.curve(k, c[k]));
                    assert!((again - c[k]).abs() < 1e-9, "{name}: {} and back {again}", c[k]);
                }
            }
            // (of a white that is not D65 the system's matrices differ in the fifth digit, which a dark blue in a bright green shows)
            assert!(worst.0 < if name.starts_with("DCI") { 0.35 } else { 0.1 }, "{} of 255: {}", worst.0, worst.1);
            seen.push(name);
        }
        assert!(seen.len() >= 4, "{seen:?}");
    }
    /// The window's own codes, and what is no display.
    #[test]
    fn a_display_that_is_not_known() {
        for c in [[0.0, 0.5, 1.0], [0.2, 0.7, 0.04]] {
            let w = DisplayCodes::default().window(c);
            assert!((0..3).all(|k| (w[k] - c[k]).abs() < 1e-9), "{w:?}");
        }
        assert!(DisplayCodes::of(&CGColorSpace::new_device_gray().unwrap()).is_none() && DisplayCodes::of_profile(b"no profile").is_none());
        // SAFETY: a constant name exported by CoreGraphics.
        let p3 = CGColorSpace::with_name(Some(unsafe { objc2_core_graphics::kCGColorSpaceDisplayP3 })).unwrap();
        let x = DisplayCodes::of(&p3).unwrap();
        let w = x.window([0.0627, 0.5, 0.9216]);
        assert!((0..3).all(|k| (w[k] - [0.0627, 0.5, 0.9216][k]).abs() < 4e-4), "{w:?}");
    }
}
