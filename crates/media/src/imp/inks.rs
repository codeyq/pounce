//! Pictures in the colours of an ICC profile (a printer on its paper) and back: what is printed, and how it will look. ColorSync does it, as it does when they are printed.
use super::cf::*;
use super::image::{CGBitmapContextCreate, FLOAT, LE32, color_space_for, draw, upright};
use crate::*;
use objc2_core_foundation::*;
use objc2_core_graphics::*;

fn space(icc: &[u8]) -> Result<(CFRetained<CGColorSpace>, usize)> {
    // SAFETY: the data outlives the call.
    let cs = unsafe { CGColorSpace::with_icc_data(Some(cfdata(icc).as_ref())) }.context("this is no colour profile that can be used")?;
    let n = CGColorSpace::number_of_components(Some(&cs));
    ensure!(matches!(n, 1 | 3 | 4), "a profile of {n} inks cannot be used here");
    Ok((cs, n))
}
/// Light of the darkest that a device with that profile makes, against its white.
pub fn darkest(icc: &[u8]) -> Result<f64> {
    let black = Image { w: 1, h: 1, px: vec![[0.0, 0.0, 0.0, 1.0]], color_space: "srgb".into() };
    let (_, v) = sent(&black, icc, false)?;
    let p = from_profile(1, 1, &v, icc, "srgb")?.px[0].map(|v| pn_color::Transfer::Srgb.decode(v as f64));
    Ok((0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).clamp(0.0, 0.5))
}
/// A picture whose black is that light (black point compensation: what is darker than ink keeps its differences).
pub fn paler(img: &Image, black: f64) -> Image {
    let tf = pn_color::space(&img.color_space).tf;
    let up = |v: f32| tf.encode(tf.decode(v as f64) * (1.0 - black) + black) as f32;
    Image { px: img.px.iter().map(|p| [up(p[0]), up(p[1]), up(p[2]), p[3]]).collect(), color_space: img.color_space.clone(), ..*img }
}
/// What is sent to a device with that profile: its number of inks, and how much of each a pixel has (0..1; of grey and of RGB the light).
pub fn to_profile(img: &Image, icc: &[u8], perceptual: bool) -> Result<(usize, Vec<f32>)> {
    let black = if perceptual { 0.0 } else { darkest(icc)? };
    if black > 1e-4 { sent(&paler(img, black), icc, perceptual) } else { sent(img, icc, perceptual) }
}
fn sent(img: &Image, icc: &[u8], perceptual: bool) -> Result<(usize, Vec<f32>)> {
    let (cs, n) = space(icc)?;
    let (w, h) = (img.w as usize, img.h as usize);
    // (a bitmap of three has a fourth place that nobody looks at)
    let (m, alpha) = match n {
        3 => (4, CGImageAlphaInfo::NoneSkipLast.0),
        n => (n, CGImageAlphaInfo::None.0),
    };
    let mut v = vec![0f32; w * h * m];
    // SAFETY: v holds exactly w*h pixels of m floats and outlives the context.
    let ctx = unsafe { CGBitmapContextCreate(v.as_mut_ptr().cast(), w, h, 32, w * m * 4, Some(&cs), alpha | FLOAT | LE32).map(|c| CFRetained::from_raw(c)) };
    let ctx = ctx.context("nothing can be drawn in the colours of this profile")?;
    CGContext::set_rendering_intent(Some(&ctx), if perceptual { CGColorRenderingIntent::RenderingIntentPerceptual } else { CGColorRenderingIntent::RenderingIntentRelativeColorimetric });
    let i = upright(img)?;
    CGContext::draw_image(Some(&ctx), CGRect { origin: CGPoint { x: 0., y: 0. }, size: CGSize { width: w as f64, height: h as f64 } }, Some(&i));
    drop(ctx);
    if m != n {
        v = v.chunks_exact(m).flat_map(|p| [p[0], p[1], p[2]]).collect()
    }
    Ok((n, v))
}
/// How it looks, in a colour space of the registry.
pub fn from_profile(w: u32, h: u32, v: &[f32], icc: &[u8], to: &str) -> Result<Image> {
    let (cs, n) = space(icc)?;
    let (w, h) = (w as usize, h as usize);
    ensure!(v.len() == w * h * n, "the picture has another size");
    let data: Vec<u8> = v.iter().flat_map(|x| x.clamp(0.0, 1.0).to_le_bytes()).collect();
    let p = CGDataProvider::with_cf_data(Some(&cfdata(&data))).context("image data")?;
    let info = CGBitmapInfo(CGImageAlphaInfo::None.0 | FLOAT | LE32);
    // SAFETY: the provider owns exactly h rows of w*n floats.
    let i = unsafe { CGImage::new(w, h, 32, 32 * n, w * n * 4, Some(&cs), info, Some(&p), std::ptr::null(), false, CGColorRenderingIntent::RenderingIntentRelativeColorimetric) }.context("no picture")?;
    let out = color_space_for(to).with_context(|| format!("there is no profile of '{to}'"))?;
    Ok(Image { w: w as u32, h: h as u32, px: draw(&i, w, h, &out)?, color_space: to.into() })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn picture(px: &[[f32; 3]]) -> Image {
        Image { w: px.len() as u32, h: 1, px: px.iter().map(|p| [p[0], p[1], p[2], 1.0]).collect(), color_space: "display-p3".into() }
    }
    /// Inks: paper is none of them, and what paper cannot show comes back as what it can.
    #[test]
    fn colours_go_to_inks_and_back() {
        let icc = std::fs::read("/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc").unwrap();
        let i = picture(&[[1.0, 1.0, 1.0], [0.5, 0.5, 0.5], [0.0, 1.0, 0.0]]);
        let (n, v) = to_profile(&i, &icc, false).unwrap();
        assert_eq!((n, v.len()), (4, 12));
        // what is darker than ink keeps its steps
        let dark = picture(&[[0.0; 3], [0.04; 3], [0.08; 3], [0.12; 3]]);
        let (_, d) = to_profile(&dark, &icc, false).unwrap();
        let d = from_profile(4, 1, &d, &icc, "display-p3").unwrap();
        let black = darkest(&icc).unwrap();
        assert!((0.002..0.02).contains(&black) && d.px.windows(2).all(|p| p[1][1] > p[0][1] + 0.002), "{black} {:?}", d.px);
        // black is sent as the light of the darkest ink, white as paper
        let up = paler(&picture(&[[0.0; 3], [1.0; 3]]), black);
        let light = |k: usize| pn_color::Transfer::Srgb.decode(up.px[k][1] as f64);
        assert!((light(0) - black).abs() < 1e-5 && (light(1) - 1.0).abs() < 1e-5, "{:?}", up.px);
        assert_eq!(to_profile(&dark, &icc, false).unwrap(), sent(&paler(&dark, black), &icc, false).unwrap());
        assert!(v[..4].iter().all(|x| *x < 0.02), "white is paper: {v:?}");
        let back = from_profile(3, 1, &v, &icc, "display-p3").unwrap();
        let far = |k: usize| (0..3).map(|c| (back.px[k][c] - i.px[k][c]).abs()).fold(0.0, f32::max);
        assert!(far(0) < 0.02 && far(1) < 0.03, "{:?}", back.px);
        assert!(far(2) > 0.2, "there is no such green on paper: {:?}", back.px[2]);
    }
    /// A profile of three colours is one that a picture can be in without a loss.
    #[test]
    fn a_profile_of_light_keeps_what_it_has() {
        let icc = icc_profile("adobe-rgb").unwrap();
        let i = picture(&[[0.8, 0.4, 0.2], [0.1, 0.2, 0.3]]);
        let (n, v) = to_profile(&i, &icc, false).unwrap();
        assert_eq!((n, v.len()), (3, 6));
        let back = from_profile(2, 1, &v, &icc, "display-p3").unwrap();
        assert!(back.px.iter().zip(&i.px).all(|(a, b)| (0..3).all(|c| (a[c] - b[c]).abs() < 0.01)), "{:?}", back.px);
        assert!(to_profile(&i, b"nothing", false).is_err());
    }
}
