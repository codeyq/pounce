//! Detail that a soft focus or enlarging took, brought back by a small network: it has seen what a lens, and what enlarging, make of sharp pictures. It works on
//! brightness (the square root of light), so that colours stay what they are. What it learned from is in `tools/noise`.
use crate::unet;
pub use crate::unet::Net;
use pn_base::*;
use pn_gpu::*;

/// Channels of a place of four pixels, before and after.
pub const SEEN: (usize, usize) = (8, 4);
const TILE: usize = 1024;
const EDGE: usize = 48;
fn pso(name: &str) -> Result<ComputePso> {
    gpu().compute_pipeline(&gpu().compile("vision.detail", include_str!("detail.metal"))?, name, &[])
}
/// How a picture became soft.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Soft {
    /// As wide as a Gaussian of so many pixels (standard deviation).
    pub sigma: f32,
    /// By enlarging, not by a lens.
    pub enlarged: bool,
}
impl Soft {
    fn how(self) -> [f32; 4] {
        [self.sigma, self.enlarged as u8 as f32, 0.0, 0.0]
    }
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Tile {
    at: [i32; 2],
    size: [i32; 2],
    how: [f32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Out {
    at: [i32; 2],
    size: [i32; 2],
    border: [i32; 2],
}
/// What is slow in a picture of brightness.
pub fn slow(cmd: &mut Cmd, q: &Queue, y: &Tex) -> Result<Tex> {
    let (p, low) = (pso("dt_slow")?, q.texture(y.width().div_ceil(16), y.height().div_ceil(16), fmt::R16F));
    cmd.compute("detail.slow", |e| {
        e.pipeline(&p);
        e.tex(0, &low);
        e.tex(1, y);
        e.dispatch(low.width() as usize, low.height() as usize);
    });
    Ok(low)
}
/// What the network sees of `w` x `h` places of four pixels from `at` (pixels) on: channels in layers of four.
pub fn seen(cmd: &mut Cmd, y: &Tex, low: &Tex, how: Soft, at: [i32; 2], (w, h): (usize, usize), o: &Buf) -> Result<()> {
    let see = pso("dt_see")?;
    cmd.compute("detail.see", |e| {
        e.pipeline(&see);
        e.tex(0, y);
        e.tex(1, low);
        e.buf(0, o);
        e.data(1, &[Tile { at, size: [w as i32, h as i32], how: how.how() }]);
        e.dispatch(w, h);
    });
    Ok(())
}
/// A picture of brightness as sharp as it may have been.
pub fn sharper(cmd: &mut Cmd, q: &Queue, net: &Net, y: &Tex, how: Soft) -> Result<Tex> {
    let with = pso("dt_with")?;
    let low = slow(cmd, q, y)?;
    let out = q.texture(y.width(), y.height(), fmt::R16F);
    let (across, down) = (unet::tiles(y.width() as usize, TILE), unet::tiles(y.height() as usize, TILE));
    let side = |t: &[(usize, usize)]| t.iter().map(|t| t.1).max().unwrap_or(8) / 2 + EDGE;
    let (tw, th) = (side(&across), side(&down));
    let room = net.room(q, tw, th);
    let (a, b) = (q.buffer(tw * th * SEEN.0 * 2), q.buffer(tw * th * SEEN.1 * 2));
    for v in &down {
        for x in &across {
            let at = [x.0 as i32, v.0 as i32];
            seen(cmd, y, &low, how, at.map(|v| v - EDGE as i32), (tw, th), &a)?;
            net.run(cmd, &room, &a, &b);
            cmd.compute("detail.with", |e| {
                e.pipeline(&with);
                e.tex(0, &out);
                e.tex(1, y);
                e.buf(0, &b);
                e.data(1, &[Out { at, size: [tw as i32, th as i32], border: [EDGE as i32; 2] }]);
                e.dispatch(x.1, v.1);
            })
        }
    }
    Ok(out)
}
