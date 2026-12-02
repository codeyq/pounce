//! Camera RAW of movies (ProRes RAW): the mosaic that the decoder hands out, developed on the GPU into the space that the recording is read in.
use super::*;
use pn_media::{FrameColor, Layout, VideoFrame};
use pn_model::decode::{Demosaic, Develop};

pub(super) static M: Module = Module::new("fx.develop", &[include_str!("develop.metal")]);
/// What a recording that does not say its white balance was made in.
const DAYLIGHT: f64 = 5500.0;

/// Levels, white balance, and the matrix from balanced sensor values to the linear light of `to`. `shot_iso`: as the file says it.
pub(crate) fn numbers(c: &FrameColor, d: &Develop, to: ColorSpace, shot_iso: Option<f32>) -> [[f32; 4]; 5] {
    let iso = Some(d.iso).filter(|i| *i > 0).and_then(|i| shot_iso.filter(|s| *s >= 1.0).map(|s| i as f64 / s as f64)).unwrap_or(1.0);
    let gain = c.raw_gain[3] as f64 * 2f64.powf(d.exposure as f64 / 100.0) * iso;
    let camera = pn_color::Mat3(c.raw_matrix.map(|v| v as f64));
    let mut m = camera;
    if d.kelvin > 0 {
        // the light that it is said to be, as the light that the recording is balanced for
        let shot = if c.raw_kelvin > 0.0 { c.raw_kelvin as f64 } else { DAYLIGHT };
        let x = Gamut::Rec2020.to_xyz();
        let adapt = pn_color::bradford(white(d.kelvin as f64, d.tint as f64 / 10.0), pn_color::cct_xy(shot));
        m = x.inverse().mul(&adapt).mul(&x).mul(&m);
    }
    let m = Gamut::Rec2020.to(to.gamut).mul(&m);
    let row = |i: usize| [m.0[i * 3], m.0[i * 3 + 1], m.0[i * 3 + 2], 0.0].map(|v| (v * gain) as f32);
    let [black, full] = c.raw_levels;
    [[black, 1.0 / (full - black).max(1e-6), 0.0, 0.0], [c.raw_gain[0], c.raw_gain[1], c.raw_gain[2], 1.0], row(0), row(1), row(2)]
}
/// The colour of a light: on the line of the colours of light, and beside it, square to that line: below zero the picture becomes green, above it magenta.
fn white(kelvin: f64, tint: f64) -> (f64, f64) {
    let uv = |k: f64| {
        let (x, y) = pn_color::cct_xy(k);
        let s = -2.0 * x + 12.0 * y + 3.0;
        (4.0 * x / s, 6.0 * y / s)
    };
    // (below 4000 K and from there on it is made of two lines: the direction is that of one of them)
    let (u, v) = uv(kelvin);
    let (a, b) = if kelvin >= 4000.0 { ((u, v), uv(kelvin * 1.02)) } else { (uv(kelvin * 0.98), (u, v)) };
    // (a light that is greener than the line makes the picture magenta when it is taken out)
    let (du, dv) = (b.0 - a.0, b.1 - a.1);
    let far = tint / 3000.0 / (du * du + dv * dv).sqrt().max(1e-9);
    let (u, v) = (u + dv.abs() * far * -(du * dv).signum(), v + du.abs() * far);
    let t = 2.0 * u - 8.0 * v + 4.0;
    (3.0 * u / t, 2.0 * v / t)
}
/// The frame as a picture in `l.src_space`; one that is none of a sensor stays as it is.
pub(crate) fn developed(cmd: &mut Cmd, env: &Env, l: &Layer, f: &FrameRef) -> Result<FrameRef> {
    let Layout::Bayer { pattern } = f.layout else { return Ok(f.clone()) };
    let d = l.media.as_ref().map(|m| m.decode.raw).unwrap_or_default();
    let iso = l.media.as_ref().and_then(|m| m.info.meta.get("iso")?.parse::<f32>().ok());
    let u = numbers(&f.color, &d, l.src_space, iso);
    let mut c = Ctx::new(cmd, env, l.local_t, l.src_space);
    let fine = match d.demosaic {
        Demosaic::Auto => c.quality() > Quality::Draft,
        Demosaic::Fast => false,
        Demosaic::Fine => true,
    };
    let t = &f.planes[0];
    // what plays may give up detail (`playback` decode): half the size is as little as a mosaic has in every colour. A picture that is kept, or looked at, never
    let bin = d.demosaic == Demosaic::Auto && c.quality() == Quality::Draft && c.decode() >= 2 && t.width().min(t.height()) >= 64;
    let (w, h) = if bin { (t.width() / 2, t.height() / 2) } else { (t.width(), t.height()) };
    let out = c.pass(&M, "dv_mosaic").modes(&[(pattern & 3) as i32, fine as i32, !d.clip_highlights as i32, bin as i32]).ins(&[t]).u(&u).at(w, h, fmt::RGBA16F)?;
    cmd.keep(f.clone());
    let VideoFrame { pb, index, pts, dur, crop, concealed, .. } = &**f;
    let crop = if bin { crop.map(|v| v * 0.5) } else { *crop };
    let color = FrameColor { matrix: 0, full_range: true, siting: 1, ..Default::default() };
    Ok(Arc::new(VideoFrame { pb: pb.clone(), index: *index, pts: *pts, dur: *dur, crop, layout: Layout::Rgba, color, planes: vec![out], concealed: *concealed }))
}
