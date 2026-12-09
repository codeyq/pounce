//! What the key of a photograph goes by (`qual_seen` of a node): the picture as it is seen, in codes of sRGB, as Pounce renders it for a display of SDR. Whatever it is shown on, written
//! for or stored in, a limit is the same; and how light a colour is goes from black, 0, to white, 1.
use crate::*;

/// What is seen of a picture of light, or (`made`) of one that was made for a display and is shown as it is.
#[derive(Clone, Debug)]
pub struct Keyed {
    space: ColorSpace,
    rendered: Option<DrtParams>,
    to: Mat3,
}
fn display() -> ColorSpace {
    pn_color::space("srgb")
}
fn rendering() -> Rendering {
    Rendering { drt: Drt::Pounce2, ..Default::default() }
}
/// The same for the shader. `white`: where the picture is white (`grade::Env`).
pub(crate) fn xform(space: ColorSpace, white: f32) -> uniforms::XformU {
    let mode = (white > grade::DISPLAY_WHITE) as i32;
    // (none: the nodes work in what is seen already)
    grade::xform(space, display(), mode, false, rendering()).map_or_else(|| grade::xform_to(space, display(), rendering()), |x| x.0)
}
impl Keyed {
    pub fn new(space: ColorSpace, made: bool) -> Keyed {
        Keyed { space, rendered: (!made).then(|| rendering().params(space.gamut, display())), to: space.gamut.to(Gamut::Rec709) }
    }
    /// What is seen of codes of the nodes.
    pub fn code(&self, c: [f32; 3]) -> [f32; 3] {
        let l = c.map(|v| self.space.tf.decode(v as f64));
        match &self.rendered {
            Some(d) => d.apply(l),
            None => self.to.apply(l).map(|v| Transfer::Srgb.encode(v)),
        }
        .map(|v| (v as f32).clamp(0.0, 1.0))
    }
    /// How light a colour of sRGB looks, 0 to 1 (`seen_light` in layer.metal): L* of CIELAB, and what a colour adds to it, which blue does more than yellow. M. D. Fairchild, E. Pirrotta:
    /// Predicting the lightness of chromatic object colors using CIELAB, Color Research and Application 16 (1991), 385-393; in the dark, which that says nothing of, less and less.
    pub fn light(code: [f32; 3]) -> f32 {
        let l = code.map(|v| Transfer::Srgb.decode(v.clamp(0.0, 1.0) as f64));
        let m = [[0.4338, 0.3763, 0.1899], [0.2127, 0.7151, 0.0722], [0.0178, 0.1095, 0.8727]];
        let f = m.map(|r| {
            let t: f64 = (0..3).map(|k| r[k] * l[k]).sum();
            if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 }
        });
        let (light, a, b) = (116.0 * f[1] - 16.0, 500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2]));
        let c = a.hypot(b);
        let more = if c > 1e-3 { (2.5 - 0.025 * light) * (0.116 * (0.5 - 0.5 * b / c).max(0.0).sqrt() + 0.085) * c * (light / 40.0).clamp(0.0, 1.0) } else { 0.0 };
        ((light + more) / 100.0).clamp(0.0, 1.0) as f32
    }
}
