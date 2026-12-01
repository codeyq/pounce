//! Pixel readout under the cursor.
use super::kernel;
use crate::scopes::{Source, ycbcr};
use crate::*;
use serde::Serialize;

/// One pixel (or the average of a square) in every unit a colorist asks for. Encoded values may lie outside 0..1.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Probe {
    pub x: u32,
    pub y: u32,
    /// Code values and alpha.
    pub rgb: [f32; 3],
    pub alpha: f32,
    pub code8: [i32; 3],
    pub code10: [i32; 3],
    pub percent: [f32; 3],
    pub luma_percent: f32,
    /// Y'CbCr, chroma ±0.5.
    pub ycbcr: [f32; 3],
    /// Linear light relative to SDR white.
    pub linear: [f32; 3],
    /// Display light per channel and luminance (SDR white = 100 nits).
    pub nits: [f32; 3],
    pub luminance_nits: f32,
    /// CIE 1931 chromaticity, None for black.
    pub xy: Option<[f32; 2]>,
    /// Hue in degrees and saturation of the code values.
    pub hue: f32,
    pub saturation: f32,
    /// Hue in degrees, saturation and lightness (the middle of the extremes) of the code values.
    pub hsl: [f32; 3],
}
/// Linear light relative to SDR white of display code values (f64 reference of the viewer shader).
pub fn display_linear(sp: ColorSpace, peak: f32, c: [f64; 3]) -> [f64; 3] {
    match sp.tf {
        Transfer::Hlg => {
            let lw = peak.clamp(100.0, 10000.0) as f64;
            let e = c.map(|v| if v > 0.0 { hlg_inv_oetf(v) } else { 0.0 });
            let l = sp.gamut.luma();
            let y = (e[0] * l[0] + e[1] * l[1] + e[2] * l[2]).max(1e-9);
            let k = lw / HDR_WHITE_NITS * y.powf(hlg_gamma(lw) - 1.0);
            e.map(|x| x * k)
        }
        t => c.map(|v| t.decode(v)),
    }
}
impl Probe {
    pub fn new(x: u32, y: u32, c: [f32; 4], sp: ColorSpace, peak: f32) -> Probe {
        let v = [c[0], c[1], c[2]].map(|x| x as f64);
        let lin = display_linear(sp, peak, v);
        let white = if matches!(sp.tf, Transfer::Pq | Transfer::Hlg) { HDR_WHITE_NITS } else { 100.0 };
        let yc = ycbcr(sp, v);
        let xyz = sp.gamut.to_xyz().apply(lin);
        let sum = xyz[0] + xyz[1] + xyz[2];
        let (mx, mn) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
        let d = mx - mn;
        let hue = if d < 1e-9 {
            0.0
        } else if mx == v[0] {
            60.0 * ((v[1] - v[2]) / d).rem_euclid(6.0)
        } else if mx == v[1] {
            60.0 * ((v[2] - v[0]) / d + 2.0)
        } else {
            60.0 * ((v[0] - v[1]) / d + 4.0)
        };
        let f = |a: [f64; 3]| a.map(|x| x as f32);
        Probe {
            x,
            y,
            rgb: f(v),
            alpha: c[3],
            code8: v.map(|x| (x * 255.0).round() as i32),
            code10: v.map(|x| (x * 1023.0).round() as i32),
            percent: f(v.map(|x| x * 100.0)),
            luma_percent: (yc[0] * 100.0) as f32,
            ycbcr: f(yc),
            linear: f(lin),
            nits: f(lin.map(|x| x * white)),
            luminance_nits: (xyz[1] * white) as f32,
            xy: (sum > 1e-6).then(|| [(xyz[0] / sum) as f32, (xyz[1] / sum) as f32]),
            hue: hue as f32,
            saturation: if mx > 1e-9 { (d / mx) as f32 } else { 0.0 },
            hsl: f([hue, if d > 1e-9 { d / (1.0 - (mx + mn - 1.0).abs()).max(1e-9) } else { 0.0 }, (mx + mn) * 0.5]),
        }
    }
}
/// A readout travelling through the GPU; `result` after the command buffer has finished.
pub struct PendingProbe {
    buf: Buf,
    x: u32,
    y: u32,
    average: bool,
    space: ColorSpace,
    peak: f32,
}
/// Record a readout of pixel (x, y), averaged over a square of `radius` pixels around it (0 = the pixel itself).
pub fn record_probe(cmd: &mut Cmd, q: &Queue, src: &Source, x: u32, y: u32, radius: u32) -> Result<PendingProbe> {
    ensure!(radius <= 64, "probe radius must be at most 64 pixels, got {radius}");
    let buf = q.buffer(32);
    let k = kernel("vw_probe")?;
    cmd.compute("viewer.probe", |e| {
        e.pipeline(&k);
        e.tex(0, &src.tex);
        e.data(0, &[[x as i32, y as i32, radius as i32, 0]]);
        e.buf(1, &buf);
        e.dispatch(1, 1);
    });
    Ok(PendingProbe {
        buf,
        x: x.min(src.tex.width() - 1),
        y: y.min(src.tex.height() - 1),
        average: radius > 0,
        space: src.space,
        peak: src.rendering.peak,
    })
}
impl PendingProbe {
    pub fn result(&self) -> Probe {
        let v = self.buf.read::<[f32; 4]>(0, 2);
        Probe::new(self.x, self.y, v[self.average as usize], self.space, self.peak)
    }
}
/// Blocking readout (MCP, tests).
pub fn probe(q: &Queue, src: &Source, x: u32, y: u32, radius: u32) -> Result<Probe> {
    let mut cmd = q.cmd("viewer.probe");
    let p = record_probe(&mut cmd, q, src, x, y, radius)?;
    cmd.commit().wait()?;
    Ok(p.result())
}
