//! Noise of film, taken out by a small network: of footage that has been through a camera's codec and stands in a log curve or in that of a display. It sees the frame,
//! what it becomes when the frames around it, brought to it by their motion, are averaged with it, and what Pounce's own noise reduction makes of that, and says what is
//! still wrong with it. What it learned from is in `tools/noise`.
use crate::unet;
pub use crate::unet::Net;
use pn_base::*;
use pn_gpu::*;

/// Channels of a place of four pixels, before and after.
pub const SEEN: (usize, usize) = (44, 12);
/// Frames around it that are looked at, at the most.
pub const NEAR: usize = 4;
/// Pixels of a tile, and of its border, which is only looked at.
const TILE: usize = 1024;
const EDGE: usize = 48;

/// What is asked of it.
pub struct Film<'a> {
    pub frame: &'a Tex,
    /// Frames around it, each with the motion that leads from the frame to it: pictures, and flow in pixels of `per` of the frame's.
    pub near: &'a [(Tex, Tex)],
    pub per: [f32; 2],
    /// How strong the noise of luma and chroma is (1 x 1: standard deviations of code values).
    pub level: &'a Tex,
    /// The same as frames that follow each other have it, of single pixels and of means of `COARSE` x `COARSE` (1 x 1 each): what the network's change is held to
    /// (`fn_without`).
    pub fine: &'a Tex,
    pub coarse: &'a Tex,
    /// `fine`, and up to a twentieth more where the picture has grain of its own (`nr_told`): there what comes out is held to the frames pixel by pixel too.
    pub told: &'a Tex,
}
/// Pixels of the means that tell noise which is even from pixel to pixel (1 / `COARSE` of it is left in them) from what is blotchy, as a codec leaves it.
pub const COARSE: u32 = 4;
fn pso(name: &str, c: &[(u32, Const)]) -> Result<ComputePso> {
    gpu().compute_pipeline(&gpu().compile("vision.film_noise", include_str!("film_noise.metal"))?, name, c)
}
/// The frame averaged with those around it (how much of it is theirs: alpha), and what is slow in it.
pub fn fused(cmd: &mut Cmd, q: &Queue, f: &Film) -> Result<[Tex; 2]> {
    let (w, h) = (f.frame.width(), f.frame.height());
    let near = &f.near[..f.near.len().min(NEAR)];
    let (fuse, slow) = (pso("fn_fuse", &[(0, Const::Int(near.len() as i32))])?, pso("fn_slow", &[])?);
    let (o, low) = (q.texture(w, h, fmt::RGBA16F), q.texture(w.div_ceil(16), h.div_ceil(16), fmt::RGBA16F));
    cmd.compute("film_noise.fuse", |e| {
        e.pipeline(&fuse);
        e.tex(0, &o);
        e.tex(1, f.frame);
        e.tex(2, f.level);
        for i in 0..NEAR {
            let n = near.get(i);
            e.tex(3 + i, n.map_or(f.frame, |n| &n.0));
            e.tex(3 + NEAR + i, n.map_or(f.frame, |n| &n.1))
        }
        e.data(0, &[[f.per[0], f.per[1], 0.0, 0.0]]);
        e.dispatch(w as usize, h as usize);
    });
    cmd.compute("film_noise.slow", |e| {
        e.pipeline(&slow);
        e.tex(0, &low);
        e.tex(1, &o);
        e.dispatch(low.width() as usize, low.height() as usize);
    });
    Ok([o, low])
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Tile {
    at: [i32; 2],
    size: [i32; 2],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Out {
    at: [i32; 2],
    size: [i32; 2],
    border: [i32; 2],
    amount: f32,
    /// Frames around it that were fused.
    frames: f32,
}
/// What the network sees of `w` x `h` places of four pixels from `at` (pixels) on: channels in layers of four.
pub fn seen(cmd: &mut Cmd, f: &Film, [fused, low]: &[Tex; 2], own: &Tex, at: [i32; 2], (w, h): (usize, usize), o: &Buf) -> Result<()> {
    let see = pso("fn_see", &[])?;
    cmd.compute("film_noise.see", |e| {
        e.pipeline(&see);
        e.tex(0, f.frame);
        e.tex(1, fused);
        e.tex(2, low);
        e.tex(3, f.level);
        e.tex(4, own);
        e.buf(0, o);
        e.data(1, &[Tile { at, size: [w as i32, h as i32] }]);
        e.dispatch(w, h);
    });
    Ok(())
}
/// The frame without its noise. `made`: of `fused`. `own`: what Pounce's own noise reduction makes of the average, which the network goes on from. `amount`: 0 nothing, 1 all.
pub fn clean(cmd: &mut Cmd, q: &Queue, net: &Net, f: &Film, made: &[Tex; 2], own: &Tex, amount: f32) -> Result<Tex> {
    let (w, h) = (f.frame.width(), f.frame.height());
    let without = pso("fn_without", &[])?;
    let out = q.texture(w, h, f.frame.format());
    let (across, down) = (unet::tiles(w as usize, TILE), unet::tiles(h as usize, TILE));
    let side = |t: &[(usize, usize)]| t.iter().map(|t| t.1).max().unwrap_or(8) / 2 + EDGE;
    let (tw, th) = (side(&across), side(&down));
    let room = net.room(q, tw, th);
    let (a, b) = (q.buffer(tw * th * SEEN.0 * 2), q.buffer(tw * th * SEEN.1 * 2));
    for y in &down {
        for x in &across {
            let at = [x.0 as i32, y.0 as i32];
            seen(cmd, f, made, own, at.map(|v| v - EDGE as i32), (tw, th), &a)?;
            net.run(cmd, &room, &a, &b);
            cmd.compute("film_noise.without", |e| {
                e.pipeline(&without);
                e.tex(0, &out);
                e.tex(1, f.frame);
                e.tex(2, own);
                e.tex(3, f.level);
                e.tex(4, &made[0]);
                e.tex(5, f.fine);
                e.tex(6, f.coarse);
                e.tex(7, f.told);
                e.buf(0, &b);
                e.data(1, &[Out { at, size: [tw as i32, th as i32], border: [EDGE as i32; 2], amount, frames: f.near.len().min(NEAR) as f32 }]);
                e.dispatch(x.1, y.1);
            })
        }
    }
    Ok(out)
}
