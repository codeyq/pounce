//! A photograph with twice as many pixels each way. A small network says what they would have shown beside what lies smoothly between those that are there. It learned from
//! photographs and the same at half their size, of CC0 pictures (`tools/enlarge`): its numbers are Pounce's own.
use crate::net::{Net, mirror};
use half::f16;
use pn_base::*;
use pn_gpu::{Buf, gpu};
use pn_media::Light;
use rayon::prelude::*;

const F: usize = 48;
/// Channels before and after each step: 1 to 8 are pairs, each added to what it got.
const STEPS: [(usize, usize); 11] = [(4, F), (F, F), (F, F), (F, F), (F, F), (F, F), (F, F), (F, F), (F, F), (F, F), (F, 12)];
static NUMBERS: &[u8] = include_bytes!("enlarge/net.bin");
/// Pixels of a side of what is looked at at once, and of its border, which is only looked at.
const TILE: usize = 384;
const EDGE: usize = 16;
/// Light as the network sees it, and back: steps of tone are about as large as a person sees them.
const K: f32 = 32.0;
fn code(v: f32) -> f32 {
    (1.0 + K * v.max(0.0)).ln() / (1.0 + K).ln()
}
fn back(c: f32) -> f32 {
    (((c * (1.0 + K).ln()).exp() - 1.0) / K).max(0.0)
}
/// As light as the photographs that it learned from are in their middle.
const MIDDLE: f32 = 0.14;

/// What is beside the smooth picture: 12 channels, the four pixels of each colour.
fn detail(a: &Buf) -> Result<(Buf, pn_gpu::Fence)> {
    static N: pn_gpu::Kept<Result<Net, String>> = pn_gpu::Kept::new();
    let n = Net::of(&N, &STEPS, NUMBERS)?;
    let q = &gpu().background;
    let mut cmd = q.cmd("vision.enlarge");
    let room = |c: usize| q.buffer(TILE * TILE * c * 2);
    let (out, first, y, x, z) = (room(12), room(F), room(F), room(F), room(F));
    let size = (TILE, TILE);
    cmd.compute("net", |e| {
        n.conv(e, 0, size, a, &first, true);
        // (the first pair begins with it, and must leave it as it is)
        n.conv(e, 1, size, &first, &x, true);
        n.conv(e, 2, size, &x, &y, false);
        n.sum(e, F, size, &y, &first);
        for s in [3, 5, 7] {
            n.conv(e, s, size, &y, &x, true);
            n.conv(e, s + 1, size, &x, &z, false);
            n.sum(e, F, size, &y, &z)
        }
        n.conv(e, 9, size, &y, &x, true);
        n.sum(e, F, size, &x, &first);
        n.conv(e, 10, size, &x, &out, false)
    });
    Ok((out, cmd.commit()))
}
/// What the network says is detail, and leaves the colour and the light of a place as they are: what it adds over several pixels is nothing. One value for each pixel of a tile.
fn drift(n: &[f16]) -> Vec<[f32; 3]> {
    let area = TILE * TILE;
    let mut m: Vec<[f32; 3]> = (0..area).into_par_iter().map(|i| std::array::from_fn(|c| { let p = &n[(c * area + i) * 4..][..4]; (p[0].to_f32() + p[1].to_f32() + p[2].to_f32() + p[3].to_f32()) * 0.25 })).collect();
    // (a bell of 1.5 pixels)
    const K: [f32; 4] = [0.270_7, 0.216_7, 0.111_2, 0.036_6];
    for step in [1, TILE] {
        m = (0..area).into_par_iter().map(|i| {
            let at = if step == 1 { i % TILE } else { i / TILE };
            let mut s = [0f32; 3];
            for (d, k) in K.iter().enumerate() {
                for far in if d == 0 { &[1i64][..] } else { &[1, -1][..] } {
                    let to = (at as i64 + far * d as i64).clamp(0, TILE as i64 - 1) - at as i64;
                    let p = m[(i as i64 + to * step as i64) as usize];
                    (0..3).for_each(|c| s[c] += k * p[c])
                }
            }
            s
        }).collect()
    }
    m
}
/// How much of four neighbours lies a quarter of a pixel beside the second one (a cubic of Keys, a = -1/2).
const NEAR: [f32; 4] = [-0.070_312_5, 0.867_187_5, 0.226_562_5, -0.023_437_5];
/// Twice as wide and high. `done`: how much of it is; false stops it.
pub fn enlarge(l: &Light, done: &dyn Fn(f64) -> bool) -> Result<Light> {
    let (w, h) = (l.w, l.h);
    ensure!(w > 0 && h > 0 && l.px.len() == w * h, "the picture is empty");
    let mut y: Vec<f32> = l.px.iter().step_by((w * h / 100_000).max(1)).map(|p| p[1].to_f32()).filter(|v| *v > 1e-5).collect();
    let mid = y.len() / 2;
    let gain = if y.is_empty() { 1.0 } else { (MIDDLE / *y.select_nth_unstable_by(mid, f32::total_cmp).1).clamp(0.25, 16.0) };
    let code = |v: f16| code(v.to_f32() * gain);
    let step = TILE - 2 * EDGE;
    let (across, down) = (w.div_ceil(step), h.div_ceil(step));
    let mut px = vec![[f16::ZERO; 3]; w * h * 4];
    // (its light too, finer than the network needs it)
    type Tile = (usize, Buf, pn_gpu::Fence, Buf, Vec<[f32; 3]>);
    let mut waiting: std::collections::VecDeque<Tile> = Default::default();
    let area = TILE * TILE;
    let take = |px: &mut Vec<[f16; 3]>, (t, out, fence, _a, d): Tile| -> Result<()> {
        fence.wait()?;
        let n: Vec<f16> = out.read(0, area * 12);
        let off = drift(&n);
        let (tx, ty) = (t % across * step, t / across * step);
        let rows = &mut px[ty * 2 * w * 2..((ty + step).min(h)) * 2 * w * 2];
        rows.par_chunks_mut(w * 2).enumerate().for_each(|(j, row)| {
            for x in tx * 2..(tx + step).min(w) * 2 {
                let (u, v) = (x / 2 - tx + EDGE, j / 2 + EDGE);
                let (gx, gy) = (if x % 2 == 0 { -1i64 } else { 1 }, if j % 2 == 0 { -1i64 } else { 1 });
                let mut up = [0f32; 3];
                for m in 0..4 {
                    for i in 0..4 {
                        let at = ((v as i64 + (m as i64 - 1) * gy) * TILE as i64 + u as i64 + (i as i64 - 1) * gx) as usize;
                        (0..3).for_each(|c| up[c] += NEAR[m] * NEAR[i] * d[at][c])
                    }
                }
                let at = v * TILE + u;
                row[x] = std::array::from_fn(|c| {
                    let k = c * 4 + j % 2 * 2 + x % 2;
                    f16::from_f32(back(up[c] + n[(k / 4 * area + at) * 4 + k % 4].to_f32() - off[at][c]) / gain)
                })
            }
        });
        Ok(())
    };
    for t in 0..across * down {
        ensure!(done(t as f64 / (across * down) as f64), "cancelled");
        let (tx, ty) = ((t % across * step) as i64 - EDGE as i64, (t / across * step) as i64 - EDGE as i64);
        let mut d = vec![[0f32; 3]; area];
        d.par_chunks_mut(TILE).enumerate().for_each(|(y, row)| {
            let sy = mirror(ty + y as i64, h);
            row.iter_mut().enumerate().for_each(|(x, q)| *q = l.px[sy * w + mirror(tx + x as i64, w)].map(code))
        });
        let a = gpu().main.buffer_with(&d.par_iter().map(|p| [f16::from_f32(p[0]), f16::from_f32(p[1]), f16::from_f32(p[2]), f16::ZERO]).collect::<Vec<[f16; 4]>>());
        let (out, fence) = detail(&a)?;
        waiting.push_back((t, out, fence, a, d));
        if waiting.len() > 2 {
            let one = waiting.pop_front().context("tile")?;
            take(&mut px, one)?
        }
    }
    while let Some(one) = waiting.pop_front() {
        take(&mut px, one)?
    }
    Ok(Light { w: w * 2, h: h * 2, px, ..l.clone() })
}
