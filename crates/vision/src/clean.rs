//! Noise of a photograph, told from its light by a small network. It learned from photographs of the same light with noise and without, as the RAW engine of the system
//! develops them, made of CC0 pictures (`tools/noise`): its numbers are Pounce's own.
//!
//! Light is first put on a scale on which its noise is everywhere as strong (Anscombe, for light and reading: Makitalo, Foi 2013), so that one network does for every
//! sensitivity, and knows how strong noise is: what differs by more is detail.
use half::f16;
use pn_base::*;
use crate::net::{Net, mirror};
use pn_gpu::{Buf, gpu};
use pn_media::Light;
use rayon::prelude::*;

/// What is there before and after each step.
const STEPS: [(usize, usize); 12] = [(12, 48), (48, 48), (48, 64), (64, 64), (64, 96), (96, 96), (96, 64), (64, 64), (64, 48), (48, 48), (48, 48), (48, 12)];
static NUMBERS: &[u8] = include_bytes!("clean/net.bin");
/// Pixels of a side of what is looked at at once, and of its border, which is only looked at.
const TILE: usize = 768;
const EDGE: usize = 32;
/// Light that is slower than this is no noise.
const SLOW: usize = 32;

const MORE: f32 = 1.15;
fn net() -> Result<&'static Net> {
    static N: pn_gpu::Kept<Result<Net, String>> = pn_gpu::Kept::new();
    Net::of(&N, &STEPS, NUMBERS)
}
/// The noise in a tile of 12 channels, half as wide and high as its pixels.
fn noise_of(a: &Buf, w: usize, h: usize) -> Result<(Buf, pn_gpu::Fence)> {
    let n = net()?;
    let q = &gpu().background;
    let mut cmd = q.cmd("vision.clean");
    let room = |c: usize, k: usize| q.buffer((w / k) * (h / k) * c * 2);
    let out = room(12, 1);
    cmd.compute("net", |e| {
        let size = |k: usize| (w / k, h / k);
        let conv = |e: &mut pn_gpu::ComputeEnc, s: usize, a: &Buf, k: usize, b: Option<&Buf>| -> Buf {
            let b = b.cloned().unwrap_or_else(|| room(STEPS[s].1, k));
            n.conv(e, s, size(k), a, &b, s != 11);
            b
        };
        let less = |e: &mut pn_gpu::ComputeEnc, a: &Buf, c: usize, k: usize| -> Buf {
            let b = room(c, k * 2);
            n.less(e, c, size(k), a, &b);
            b
        };
        let more = |e: &mut pn_gpu::ComputeEnc, a: &Buf, was: &Buf, c: usize, k: usize| -> Buf {
            let b = room(c, k);
            n.more(e, c, size(k), a, was, &b);
            b
        };
        let x = conv(e, 0, a, 1, None);
        let one = conv(e, 1, &x, 1, None);
        let x = less(e, &one, 48, 1);
        let x = conv(e, 2, &x, 2, None);
        let two = conv(e, 3, &x, 2, None);
        let x = less(e, &two, 64, 2);
        let x = conv(e, 4, &x, 4, None);
        let x = conv(e, 5, &x, 4, None);
        let x = conv(e, 6, &x, 4, None);
        let x = more(e, &x, &two, 64, 2);
        let x = conv(e, 7, &x, 2, None);
        let x = conv(e, 8, &x, 2, None);
        let x = more(e, &x, &one, 48, 1);
        let x = conv(e, 9, &x, 1, None);
        let x = conv(e, 10, &x, 1, None);
        conv(e, 11, &x, 1, Some(&out));
    });
    Ok((out, cmd.commit()))
}
/// A photograph without its noise. `shot`, `read`: how strong it is (variance = shot x light + read); `amount`: 0..1. `done`: how much of it is; false stops it.
pub fn clean(l: &Light, shot: f32, read: f32, amount: f32, done: &dyn Fn(f64) -> bool) -> Result<Light> {
    let (w, h) = (l.w, l.h);
    // (what is measured is a little less than it is, and a pixel that stands out is left as detail)
    let (a, b) = (shot.max(1e-7) * MORE, read.max(1e-10) * MORE);
    let z = |v: f32| 2.0 / a * (a * v + 0.375 * a * a + b).max(0.0).sqrt();
    let back = |z: f32| (a * (0.25 * z * z - 0.375) - b / a).max(0.0);
    // what is slow
    let (gw, gh) = (w.div_ceil(SLOW), h.div_ceil(SLOW));
    let low: Vec<[f32; 3]> = (0..gw * gh)
        .into_par_iter()
        .map(|i| {
            let (x0, y0) = (i % gw * SLOW, i / gw * SLOW);
            let (x1, y1) = ((x0 + SLOW).min(w), (y0 + SLOW).min(h));
            let mut s = [0f32; 3];
            (y0..y1).for_each(|y| l.px[y * w + x0..y * w + x1].iter().for_each(|p| (0..3).for_each(|c| s[c] += z(p[c].to_f32()))));
            s.map(|v| v / ((x1 - x0) * (y1 - y0)) as f32)
        })
        .collect();
    let slow = |x: usize, y: usize| -> [f32; 3] {
        let at = |v: usize, n: usize| { let f = ((v as f32 + 0.5) / SLOW as f32 - 0.5).clamp(0.0, (n - 1) as f32); (f as usize, (f as usize + 1).min(n - 1), f.fract()) };
        let ((i, i1, u), (j, j1, v)) = (at(x, gw), at(y, gh));
        std::array::from_fn(|c| (low[j * gw + i][c] * (1.0 - u) + low[j * gw + i1][c] * u) * (1.0 - v) + (low[j1 * gw + i][c] * (1.0 - u) + low[j1 * gw + i1][c] * u) * v)
    };
    let step = TILE - 2 * EDGE;
    let (across, down) = (w.div_ceil(step), h.div_ceil(step));
    let mut px = l.px.clone();
    let mut waiting: std::collections::VecDeque<(usize, Buf, pn_gpu::Fence, Buf)> = Default::default();
    let half = TILE / 2;
    let area = half * half;
    let take = |px: &mut Vec<[f16; 3]>, (t, out, fence, _in): (usize, Buf, pn_gpu::Fence, Buf)| -> Result<()> {
        fence.wait()?;
        let n: Vec<f16> = out.read(0, area * 12);
        let (tx, ty) = (t % across * step, t / across * step);
        let rows = &mut px[ty * w..((ty + step).min(h)) * w];
        rows.par_chunks_mut(w).enumerate().for_each(|(j, row)| {
            for x in tx..(tx + step).min(w) {
                let (u, v) = (x - tx + EDGE, j + EDGE);
                let at = v / 2 * half + u / 2;
                row[x] = std::array::from_fn(|c| {
                    let k = c * 4 + v % 2 * 2 + u % 2;
                    let n = n[(k / 4 * area + at) * 4 + k % 4].to_f32();
                    f16::from_f32(back(z(row[x][c].to_f32()) - amount * n))
                })
            }
        });
        Ok(())
    };
    for t in 0..across * down {
        ensure!(done(t as f64 / (across * down) as f64), "cancelled");
        let (tx, ty) = ((t % across * step) as i64 - EDGE as i64, (t / across * step) as i64 - EDGE as i64);
        let mut d = vec![f16::ZERO; area * 12];
        // (three layers of four: a colour each)
        d.par_chunks_mut(area * 4).enumerate().for_each(|(c, d)| {
            for y in 0..TILE {
                let sy = mirror(ty + y as i64, h);
                for x in 0..TILE {
                    let sx = mirror(tx + x as i64, w);
                    d[(y / 2 * half + x / 2) * 4 + y % 2 * 2 + x % 2] = f16::from_f32(z(l.px[sy * w + sx][c].to_f32()) - slow(sx, sy)[c])
                }
            }
        });
        let a = gpu().main.buffer_with(&d);
        let (out, fence) = noise_of(&a, half, half)?;
        waiting.push_back((t, out, fence, a));
        if waiting.len() > 3 {
            let one = waiting.pop_front().context("tile")?;
            take(&mut px, one)?
        }
    }
    while let Some(one) = waiting.pop_front() {
        take(&mut px, one)?
    }
    ensure!(done(0.97), "cancelled");
    colour(&mut px, (w, h), &z, &back, amount);
    Ok(Light { px, ..l.clone() })
}
/// What the network leaves of the noise of colours: spots that are larger than it looks at, and a pattern from pixel to pixel that comes of making three colours out of one.
/// Colours come to those around them where they differ by less than their noise was, from near to far; light stays. `z`: to the scale on which noise is 1, `back`: from it.
fn colour(px: &mut [[f16; 3]], (w, h): (usize, usize), z: &(dyn Fn(f32) -> f32 + Sync), back: &(dyn Fn(f32) -> f32 + Sync), amount: f32) {
    if amount <= 0.0 || w < 64 || h < 64 {
        return;
    }
    // the light of a place, and red and blue against its green, half as wide and high
    // (a channel that holds nearly nothing is nearly all noise: in a dark blue thing the light is what blue says)
    let green = |v: [f32; 3], [r, b]: [f32; 2], like: [f32; 3]| {
        let k: [f32; 3] = std::array::from_fn(|c| [0.25, 0.65, 0.1][c] * like[c].max(0.3).powi(4));
        (k[0] * (v[0] - r) + k[1] * v[1] + k[2] * (v[2] - b)) / (k[0] + k[1] + k[2])
    };
    let of = |p: &[f16; 3]| p.map(|v| z(v.to_f32()));
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let first: Vec<[f32; 3]> = {
        let px = &*px;
        (0..hw * hh).into_par_iter().map(|i| {
            let (x, y) = (i % hw * 2, i / hw * 2);
            let (x1, y1) = ((x + 1).min(w - 1), (y + 1).min(h - 1));
            let v = [(x, y), (x1, y), (x, y1), (x1, y1)].map(|(x, y)| of(&px[y * w + x]));
            let v: [f32; 3] = std::array::from_fn(|k| v.iter().map(|v| v[k]).sum::<f32>() * 0.25);
            [green(v, [0.0; 2], v), v[0] - v[1], v[2] - v[1]]
        }).collect()
    };
    let mut c = first.clone();
    const BELL: [f32; 5] = [1.0, 4.0, 6.0, 4.0, 1.0];
    for (step, near) in [(1usize, 1.0f32), (2, 0.9), (4, 0.7), (8, 0.55), (16, 0.45)] {
        // (differences that count half)
        let (by, light) = (1.0 / (near * near), 1.0 / (1.6f32 * 1.6));
        c = (0..hw * hh).into_par_iter().map(|i| {
            let (x, y, p) = ((i % hw) as i64, (i / hw) as i64, c[i]);
            let (mut s, mut n) = ([0f32; 2], 0f32);
            for (j, kj) in BELL.iter().enumerate() {
                let v = (y + (j as i64 - 2) * step as i64).clamp(0, hh as i64 - 1) as usize * hw;
                for (k, ki) in BELL.iter().enumerate() {
                    let q = c[v + (x + (k as i64 - 2) * step as i64).clamp(0, hw as i64 - 1) as usize];
                    let d = ((q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)) * by + (q[0] - p[0]).powi(2) * light;
                    let g = kj * ki / (1.0 + d * d);
                    s = [s[0] + g * q[1], s[1] + g * q[2]];
                    n += g
                }
            }
            [p[0], s[0] / n, s[1] / n]
        }).collect()
    }
    // between four places of the half
    let at = |v: &[[f32; 3]], x: usize, y: usize| -> [f32; 2] {
        let one = |v: usize, n: usize| { let f = ((v as f32 - 0.5) * 0.5).clamp(0.0, (n - 1) as f32); (f as usize, (f as usize + 1).min(n - 1), f.fract()) };
        let ((i, i1, a), (j, j1, b)) = (one(x, hw), one(y, hh));
        [1, 2].map(|k| (v[j * hw + i][k] * (1.0 - a) + v[j * hw + i1][k] * a) * (1.0 - b) + (v[j1 * hw + i][k] * (1.0 - a) + v[j1 * hw + i1][k] * a) * b)
    };
    px.par_chunks_mut(w).enumerate().for_each(|(y, row)| row.iter_mut().enumerate().for_each(|(x, p)| {
        let v = of(p);
        let (r, b) = (v[0] - v[1], v[2] - v[1]);
        let (was, now) = (at(&first, x, y), at(&c, x, y));
        // what is finer than the half stays where it is more than noise
        let fine = |v: f32| v.signum() * (v.abs() - 0.8).max(0.0);
        let to = [now[0] + fine(r - was[0]), now[1] + fine(b - was[1])];
        let (r, b) = (r + (to[0] - r) * amount, b + (to[1] - b) * amount);
        let g = green(v, [r, b], v);
        *p = [g + r, g, g + b].map(|v| f16::from_f32(back(v)))
    }))
}
/// As sharp as the RAW engine makes a photograph that it develops by itself: what differs from its neighbours differs more, as bright as its colour is. 0..1 and more.
pub fn crisp(l: &mut Light, amount: f32) {
    let (w, h) = (l.w, l.h);
    let y: Vec<f32> = l.px.par_iter().map(|p| 0.25 * p[0].to_f32() + 0.6 * p[1].to_f32() + 0.15 * p[2].to_f32()).collect();
    l.px.par_chunks_mut(w).enumerate().for_each(|(j, row)| {
        let rows = [j.saturating_sub(1), j, (j + 1).min(h - 1)].map(|j| &y[j * w..(j + 1) * w]);
        let col = |x: usize| 0.25 * rows[0][x] + 0.5 * rows[1][x] + 0.25 * rows[2][x];
        for (x, p) in row.iter_mut().enumerate() {
            let soft = 0.25 * col(x.saturating_sub(1)) + 0.5 * col(x) + 0.25 * col((x + 1).min(w - 1));
            let v = rows[1][x];
            let k = ((v + amount * (v - soft)) / v.max(1e-6)).clamp(0.6, 1.7);
            *p = p.map(|c| f16::from_f32(c.to_f32() * k))
        }
    })
}
