//! Shared support for effect tests: procedural source pictures, synthetic frames and projects, metrics, contact sheets.
#![allow(dead_code)]
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::*;
use pn_render::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

pub const OUT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/fx");
/// Timeline size for picture tests: small while iterating, UHD with POUNCE_FULL=1 (final verification, see tools/perf/guard).
pub fn timeline() -> (u32, u32) {
    if std::env::var_os("POUNCE_FULL").is_some() { (3840, 2160) } else { (1280, 720) }
}
pub type V3 = [f32; 3];
pub type V4 = [f32; 4];

// ------------------------------------------------------------------ math
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn mix3(a: V3, b: V3, t: f32) -> V3 {
    std::array::from_fn(|i| mix(a[i], b[i], t))
}
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E3779B1) ^ (y as u32).wrapping_mul(0x85EBCA77) ^ s.wrapping_mul(0xC2B2AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16777216.0
}
pub fn vnoise(x: f32, y: f32, s: u32) -> f32 {
    let (xf, yf) = (x.floor(), y.floor());
    let (fx, fy) = (x - xf, y - yf);
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (xf as i32, yf as i32);
    mix(mix(hash(i, j, s), hash(i + 1, j, s), fx), mix(hash(i, j + 1, s), hash(i + 1, j + 1, s), fx), fy)
}
pub fn fbm(mut x: f32, mut y: f32, oct: u32, s: u32) -> f32 {
    let (mut a, mut r) = (0.5, 0.0);
    for i in 0..oct {
        r += a * vnoise(x, y, s + i * 17);
        (x, y) = (x * 1.6 - y * 1.2 + 11.3, x * 1.2 + y * 1.6 + 5.7);
        a *= 0.5;
    }
    r
}
/// Standard normal noise, deterministic per pixel.
pub fn gauss(x: i32, y: i32, s: u32) -> f32 {
    (-2.0 * hash(x, y, s).max(1e-7).ln()).sqrt() * (std::f32::consts::TAU * hash(x, y, s ^ 0x55AA)).cos()
}

// ------------------------------------------------------------------ pictures
#[derive(Clone)]
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub px: Vec<V4>,
}
impl Pic {
    pub fn new(w: usize, h: usize) -> Pic {
        Pic { w, h, px: vec![[0.0, 0.0, 0.0, 1.0]; w * h] }
    }
    /// f(x, y, px, py): x in 0..aspect, y in 0..1 (pixel centres), plus integer pixel position.
    pub fn from_fn(w: usize, h: usize, f: impl Fn(f32, f32, i32, i32) -> V4 + Sync) -> Pic {
        let mut p = Pic::new(w, h);
        let rows = h.div_ceil(8);
        let f = &f;
        std::thread::scope(|s| {
            for (c, chunk) in p.px.chunks_mut(rows * w).enumerate() {
                s.spawn(move || {
                    for (i, v) in chunk.iter_mut().enumerate() {
                        let (px, py) = (i % w, c * rows + i / w);
                        *v = f((px as f32 + 0.5) / h as f32, (py as f32 + 0.5) / h as f32, px as i32, py as i32)
                    }
                });
            }
        });
        p
    }
    pub fn flat(w: usize, h: usize, v: V4) -> Pic {
        Pic::from_fn(w, h, |_, _, _, _| v)
    }
    pub fn at(&self, x: usize, y: usize) -> V4 {
        self.px[y * self.w + x]
    }
    pub fn from_image(i: &Image) -> Pic {
        Pic { w: i.w as usize, h: i.h as usize, px: i.px.clone() }
    }
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Pic {
        Pic::from_fn(w, h, |_, _, i, j| self.at((x + i as usize).min(self.w - 1), (y + j as usize).min(self.h - 1)))
    }
    pub fn box_down(&self, k: usize) -> Pic {
        let (w, h) = (self.w / k, self.h / k);
        Pic::from_fn(w, h, |_, _, i, j| {
            let mut a = [0.0; 4];
            for y in 0..k {
                for x in 0..k {
                    let v = self.at(i as usize * k + x, j as usize * k + y);
                    for c in 0..4 {
                        a[c] += v[c]
                    }
                }
            }
            a.map(|v| v / (k * k) as f32)
        })
    }
    /// A Rec.709 picture at another size by the book and by nothing of the renderer: Lanczos-3 (as wide as a reduction asks for) in premultiplied
    /// linear light, over the edges the last texel goes on.
    pub fn resampled(&self, w: usize, h: usize) -> Pic {
        let sinc = |x: f64| if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
        let taps = |n: usize, m: usize| -> Vec<Vec<(usize, f64)>> {
            let rate = n as f64 / m as f64;
            let sc = rate.max(1.0);
            let at = |i: usize| (i as f64 + 0.5) * rate;
            (0..m)
                .map(|i| {
                    let (a, b) = ((at(i) - 3.0 * sc - 0.5).ceil() as i64, (at(i) + 3.0 * sc - 0.5).floor() as i64);
                    let one = |j: i64| {
                        let x = (j as f64 + 0.5 - at(i)) / sc;
                        (j.clamp(0, n as i64 - 1) as usize, if x.abs() < 3.0 { sinc(x) * sinc(x / 3.0) } else { 0.0 })
                    };
                    let l: Vec<(usize, f64)> = (a..=b).map(one).collect();
                    let sum: f64 = l.iter().map(|t| t.1).sum();
                    l.into_iter().map(|t| (t.0, t.1 / sum)).collect()
                })
                .collect()
        };
        let dec = |v: f32| (v as f64).abs().powf(2.4).copysign(v as f64);
        let enc = |l: f64| (l.abs().powf(1.0 / 2.4)).copysign(l) as f32;
        // straight code values in premultiplied pictures
        let light: Vec<[f64; 4]> = self
            .px
            .iter()
            .map(|p| {
                let a = p[3] as f64;
                let k = |c: usize| if p[3] > 1e-6 { dec(p[c] / p[3]) * a } else { 0.0 };
                [k(0), k(1), k(2), a]
            })
            .collect();
        let sum = |t: &[(usize, f64)], at: &dyn Fn(usize) -> [f64; 4]| -> [f64; 4] {
            let mut v = [0.0; 4];
            for x in t {
                let c = at(x.0);
                (0..4).for_each(|k| v[k] += c[k] * x.1)
            }
            v
        };
        let (tx, ty) = (taps(self.w, w), taps(self.h, h));
        let (tx, ty, light) = (&tx, &ty, &light);
        // rows first, then columns, in double precision
        let rows: Vec<[f64; 4]> = {
            let mut r = vec![[0.0; 4]; w * self.h];
            let n = self.h.div_ceil(8);
            std::thread::scope(|s| {
                for (c, chunk) in r.chunks_mut(n * w).enumerate() {
                    s.spawn(move || {
                        for (i, v) in chunk.iter_mut().enumerate() {
                            let y = c * n + i / w;
                            *v = sum(&tx[i % w], &|x| light[y * self.w + x])
                        }
                    });
                }
            });
            r
        };
        let rows = &rows;
        Pic::from_fn(w, h, |_, _, x, y| {
            let v = sum(&ty[y as usize], &|j| rows[j * w + x as usize]);
            let a = v[3];
            let k = |c: usize| if a > 1e-6 { enc(v[c] / a) * a as f32 } else { 0.0 };
            [k(0), k(1), k(2), a as f32]
        })
    }
    /// The same picture displaced by a fraction of a pixel, by the same reference kernel.
    pub fn displaced(&self, dx: f64, dy: f64) -> Pic {
        // a window of Lanczos-3 at the displaced positions, in linear light
        let dec = |v: f32| (v as f64).abs().powf(2.4).copysign(v as f64);
        let enc = |l: f64| (l.abs().powf(1.0 / 2.4)).copysign(l) as f32;
        let sinc = |x: f64| if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
        let weights = |f: f64| -> Vec<(i32, f64)> {
            let l: Vec<(i32, f64)> =
                (-3..=3).map(|k| (k, k as f64 - f)).filter(|x| x.1.abs() < 3.0).map(|(k, x)| (k, sinc(x) * sinc(x / 3.0))).collect();
            let sum: f64 = l.iter().map(|x| x.1).sum();
            l.into_iter().map(|(k, w)| (k, w / sum)).collect()
        };
        let (wx, wy) = (weights(dx), weights(dy));
        let lin: Vec<[f64; 3]> = self.px.iter().map(|p| [dec(p[0]), dec(p[1]), dec(p[2])]).collect();
        let (wx, wy, lin) = (&wx, &wy, &lin);
        Pic::from_fn(self.w, self.h, |_, _, x, y| {
            let mut v = [0.0f64; 3];
            for (j, a) in wy {
                for (i, b) in wx {
                    let q = (y + j).clamp(0, self.h as i32 - 1) as usize * self.w + (x + i).clamp(0, self.w as i32 - 1) as usize;
                    (0..3).for_each(|c| v[c] += lin[q][c] * a * b)
                }
            }
            [enc(v[0]), enc(v[1]), enc(v[2]), 1.0]
        })
    }
    /// Area-ish resize for sheets.
    pub fn resize(&self, w: usize, h: usize) -> Pic {
        if (w, h) == (self.w, self.h) {
            return self.clone();
        }
        let (kx, ky) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        Pic::from_fn(w, h, |_, _, i, j| {
            let (x0, x1, y0, y1) = (i as f32 * kx, (i + 1) as f32 * kx, j as f32 * ky, (j + 1) as f32 * ky);
            let (mut a, mut n) = ([0.0f32; 4], 0.0);
            for y in y0 as usize..(y1.ceil() as usize).min(self.h).max(y0 as usize + 1) {
                for x in x0 as usize..(x1.ceil() as usize).min(self.w).max(x0 as usize + 1) {
                    let wx = ((x + 1) as f32).min(x1) - (x as f32).max(x0);
                    let wy = ((y + 1) as f32).min(y1) - (y as f32).max(y0);
                    let k = (wx * wy).max(1e-4);
                    let v = self.at(x.min(self.w - 1), y.min(self.h - 1));
                    for c in 0..4 {
                        a[c] += v[c] * k
                    }
                    n += k;
                }
            }
            a.map(|v| v / n)
        })
    }
    pub fn mean(&self) -> V4 {
        let mut a = [0f64; 4];
        for p in &self.px {
            for c in 0..4 {
                a[c] += p[c] as f64
            }
        }
        a.map(|v| (v / self.px.len() as f64) as f32)
    }
    pub fn finite(&self) -> bool {
        self.px.iter().all(|p| p.iter().all(|v| v.is_finite()))
    }
    /// Over a grey checkerboard, opaque.
    pub fn over_checker(&self) -> Pic {
        let s = (self.h / 24).max(4);
        Pic::from_fn(self.w, self.h, |_, _, i, j| {
            let c = if (i as usize / s + j as usize / s).is_multiple_of(2) { 0.35 } else { 0.5 };
            let p = self.at(i as usize, j as usize);
            [0, 1, 2, 3].map(|k| if k == 3 { 1.0 } else { p[k] + c * (1.0 - p[3]) })
        })
    }
}
pub fn mse(a: &Pic, b: &Pic) -> f64 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let mut s = 0f64;
    for (p, q) in a.px.iter().zip(&b.px) {
        for c in 0..3 {
            let d = (p[c].clamp(0.0, 1.0) - q[c].clamp(0.0, 1.0)) as f64;
            s += d * d
        }
    }
    s / (a.px.len() * 3) as f64
}
pub fn psnr(a: &Pic, b: &Pic) -> f64 {
    let m = mse(a, b);
    if m <= 1e-12 { 120.0 } else { -10.0 * m.log10() }
}
/// The displacement between two pictures of the same thing, in pixels (x, y): least squares of their difference on the gradients of their
/// mean. A symmetric kernel, whatever its sharpness, displaces nothing.
pub fn displacement(a: &Pic, b: &Pic) -> (f64, f64) {
    assert_eq!((a.w, a.h), (b.w, b.h));
    // a little blur makes the gradients of fine detail meaningful
    let smooth = |p: &Pic| -> Vec<f64> {
        let l: Vec<f64> = p.px.iter().map(|v| luma(*v).clamp(0.0, 1.0) as f64).collect();
        let at = |x: i32, y: i32| l[y.clamp(0, p.h as i32 - 1) as usize * p.w + x.clamp(0, p.w as i32 - 1) as usize];
        (0..p.w * p.h)
            .map(|i| {
                let (x, y) = ((i % p.w) as i32, (i / p.w) as i32);
                let mut v = 0.0;
                for j in -1..=1 {
                    for k in -1..=1 {
                        v += at(x + k, y + j) * [0.25, 0.5, 0.25][(k + 1) as usize] * [0.25, 0.5, 0.25][(j + 1) as usize]
                    }
                }
                v
            })
            .collect()
    };
    let (p, q) = (smooth(a), smooth(b));
    let (mut xx, mut xy, mut yy, mut tx, mut ty) = (1e-12, 0.0, 1e-12, 0.0, 0.0);
    for y in 1..a.h - 1 {
        for x in 1..a.w - 1 {
            let i = y * a.w + x;
            let m = |j: usize| (p[j] + q[j]) * 0.5;
            let (gx, gy, d) = ((m(i + 1) - m(i - 1)) * 0.5, (m(i + a.w) - m(i - a.w)) * 0.5, q[i] - p[i]);
            xx += gx * gx;
            xy += gx * gy;
            yy += gy * gy;
            tx += gx * d;
            ty += gy * d
        }
    }
    let det = xx * yy - xy * xy;
    ((yy * tx - xy * ty) / det, (xx * ty - xy * tx) / det)
}
/// How much of the mean light the pictures differ by, in code values (255 = white), signed, b - a. What a reduction may not change.
pub fn light_offset(a: &Pic, b: &Pic) -> f64 {
    let mean = |p: &Pic| {
        let l: f64 = p.px.iter().flat_map(|v| [v[0], v[1], v[2]]).map(|v| (v as f64).clamp(0.0, 1.0).powf(2.4)).sum();
        (l / (p.px.len() * 3) as f64).powf(1.0 / 2.4) * 255.0
    };
    mean(b) - mean(a)
}
/// The middle of all differences b - a of code values (255 = white): what a constant offset is, also where there is hardly any light. Edges, where
/// kernels differ, are few and lie on both sides of it.
pub fn median_offset(a: &Pic, b: &Pic) -> f64 {
    let mut d: Vec<f32> = a.px.iter().zip(&b.px).flat_map(|(p, q)| [q[0] - p[0], q[1] - p[1], q[2] - p[2]]).collect();
    let m = d.len() / 2;
    d.select_nth_unstable_by(m, f32::total_cmp);
    d[m] as f64 * 255.0
}
pub fn max_diff(a: &Pic, b: &Pic) -> f32 {
    a.px.iter().zip(&b.px).map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
pub fn luma(p: V4) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

// ------------------------------------------------------------------ procedural scenes (display code values, Rec.709 gamma 2.4)
fn disc(x: f32, y: f32, cx: f32, cy: f32, r: f32, px: f32) -> f32 {
    let d = (x - cx).hypot(y - cy);
    (((r - d) / px) + 0.5).clamp(0.0, 1.0)
}
/// Landscape: sky gradient, sun, ridges, water with sparkles, detailed foreground.
pub fn vista(x: f32, y: f32, px: f32) -> V3 {
    let horizon = 0.56;
    let (sx, sy) = (1.28, 0.36);
    let d = (x - sx).hypot(y - sy);
    let mut c;
    if y < horizon {
        let t = (y / horizon).powf(1.3);
        c = mix3([0.13, 0.27, 0.52], [0.93, 0.66, 0.42], t);
        let cl = smooth(0.46, 0.72, fbm(x * 2.2 + 3.0, y * 7.0, 5, 3));
        c = mix3(c, mix3([0.72, 0.72, 0.78], [1.0, 0.86, 0.7], t), cl * 0.6);
        let g = (-d * 7.0).exp();
        c = [c[0] + 0.55 * g, c[1] + 0.40 * g, c[2] + 0.18 * g];
        c = mix3(c, [1.0, 0.97, 0.88], disc(x, y, sx, sy, 0.035, px * 2.0));
    } else {
        // water: reflected gradient, ripples and glitter
        let t = (y - horizon) / (1.0 - horizon);
        c = mix3([0.78, 0.54, 0.38], [0.06, 0.12, 0.18], t.powf(0.6));
        let r = fbm(x * (30.0 - 18.0 * t), y * 130.0 - t * 40.0, 4, 11);
        let path = (-(x - sx).abs() * (4.0 - 2.0 * t)).exp();
        let gl = smooth(0.60, 0.72, r) * path;
        c = mix3(c, [1.0, 0.9, 0.7], gl * 0.9);
        c = c.map(|v| v * (0.9 + 0.25 * (r - 0.45)));
    }
    for (k, (base, amp, col)) in [(0.50f32, 0.10f32, [0.42f32, 0.36, 0.42]), (0.55, 0.09, [0.23, 0.21, 0.28])].iter().enumerate() {
        let hgt = base - amp * (fbm(x * (2.1 + k as f32 * 1.3) + 9.0 * k as f32, 0.5, 6, 21 + k as u32) - 0.25);
        if y < horizon {
            let m = ((y - hgt) / px + 0.5).clamp(0.0, 1.0);
            let tex = 0.8 + 0.5 * fbm(x * 24.0, y * 34.0, 5, 31);
            c = mix3(c, mix3(col.map(|v| v * tex), [0.85, 0.6, 0.45], 0.25 * (1.0 - k as f32)), m)
        }
    }
    // foreground: rocks and grass
    let fg = 0.86 - 0.10 * fbm(x * 1.8, 2.0, 6, 41) - 0.06 * smooth(0.9, 0.0, x);
    let m = ((y - fg) / px + 0.5).clamp(0.0, 1.0);
    if m > 0.0 {
        let t = fbm(x * 55.0, y * 55.0, 6, 51);
        let blade = smooth(0.35, 0.65, vnoise(x * 420.0 + y * 60.0, y * 26.0, 61));
        let g = mix3([0.07, 0.075, 0.05], [0.36, 0.34, 0.20], t * 0.8 + 0.3 * blade * smooth(fg, fg + 0.05, y));
        c = mix3(c, g, m);
    }
    c.map(|v| v.clamp(0.0, 1.0))
}
/// Head-and-shoulders figure: (colour, coverage). Skin shading, pores, eyes, hair strands.
pub fn figure(x: f32, y: f32, px: f32) -> (V3, f32) {
    let (cx, cy) = (0.89, 0.43);
    let (dx, dy) = ((x - cx) / 0.185, (y - cy) / 0.255);
    let r = (dx * dx + dy * dy).sqrt();
    let head = ((1.0 - r) / (px / 0.2) + 0.5).clamp(0.0, 1.0);
    let light = (0.62 + 0.30 * (-dx * 0.8 - dy * 0.35) + 0.10 * (1.0 - r * r)).clamp(0.12, 1.0);
    let skin = mix3([0.40, 0.22, 0.16], [0.93, 0.74, 0.62], light);
    let pores = (fbm(x * 260.0, y * 260.0, 3, 71) - 0.45) * 0.07 + (fbm(x * 60.0, y * 60.0, 3, 72) - 0.45) * 0.05;
    let blush = (-((dx.abs() - 0.5).powi(2) + (dy - 0.25).powi(2)) * 14.0).exp() * 0.08;
    let mut c = [skin[0] + pores + blush, skin[1] + pores, skin[2] + pores];
    for s in [-1.0f32, 1.0] {
        let (ex, ey) = (cx + s * 0.07, cy - 0.02);
        let e = disc((x - ex) * 0.62 + ex, y, ex, ey, 0.022, px);
        c = mix3(c, [0.93, 0.92, 0.9], e);
        c = mix3(c, [0.20, 0.13, 0.08], disc(x, y, ex, ey, 0.0145, px));
        c = mix3(c, [0.02, 0.02, 0.02], disc(x, y, ex, ey, 0.0065, px));
        c = mix3(c, [1.0, 1.0, 1.0], disc(x, y, ex - 0.004, ey - 0.005, 0.003, px));
        let brow = smooth(0.011, 0.005, (y - (ey - 0.048 + (x - ex).powi(2) * 4.0)).abs()) * smooth(0.05, 0.035, (x - ex).abs());
        c = mix3(c, [0.16, 0.10, 0.07], brow * (0.6 + 0.4 * vnoise(x * 900.0, y * 200.0, 73)));
    }
    let lip = smooth(0.016, 0.006, (y - (cy + 0.125) + ((x - cx) * (x - cx)) * 1.4).abs()) * smooth(0.06, 0.045, (x - cx).abs());
    c = mix3(c, [0.72, 0.30, 0.28], lip);
    let nose = (-((x - cx - 0.012).powi(2) * 2600.0 + (y - cy - 0.05).powi(2) * 300.0)).exp();
    c = c.map(|v| v - 0.06 * nose);
    let mut a = head;
    // neck and shoulders
    let neck = (smooth(0.085 + px, 0.085, (x - cx).abs()) * smooth(cy + 0.15, cy + 0.2, y)).min(1.0);
    if neck > a {
        c = mix3([0.45, 0.27, 0.20], [0.78, 0.56, 0.46], light * 0.8);
    }
    a = a.max(neck);
    let sh = 0.80 + 0.5 * (x - cx).powi(2) * 2.4;
    let body = (((y - sh) / px) + 0.5).clamp(0.0, 1.0) * smooth(0.60 + px, 0.60, (x - cx).abs());
    let weave = 0.5 + 0.5 * ((x * 520.0).sin() * (y * 520.0).sin());
    let cloth = mix3([0.10, 0.16, 0.30], [0.22, 0.30, 0.48], 0.35 * weave + 0.65 * fbm(x * 8.0, y * 8.0, 4, 74));
    c = mix3(c, cloth, body);
    a = a.max(body);
    // hair: dense cap plus separate strands crossing the outline
    let (hx, hy) = ((x - cx) / 0.215, (y - cy + 0.055) / 0.262);
    let hr = (hx * hx + hy * hy).sqrt();
    let cap = ((1.0 - hr) / (px / 0.2) + 0.5).clamp(0.0, 1.0)
        * smooth(-0.35, -0.5, dy - 0.35 * dx.abs().powf(1.5) + 0.1 * (hx * 3.0).sin())
        + 0.0;
    let ang = hy.atan2(hx);
    let strand = smooth(0.50, 0.75, vnoise(ang * 60.0, hr * 4.0, 75));
    let hair = mix3([0.055, 0.035, 0.025], [0.34, 0.20, 0.11], strand * 0.8);
    c = mix3(c, hair, cap.min(1.0));
    a = a.max(cap.min(1.0));
    for k in 0..46 {
        let a0 = -2.95 + k as f32 * 0.0605;
        let len = 0.06 + 0.10 * hash(k, 3, 9);
        let curl = (hash(k, 5, 9) - 0.5) * 2.2;
        // strand as arc leaving the cap
        let (ox, oy) = (cx + 0.205 * a0.cos(), cy - 0.055 + 0.25 * a0.sin());
        let (ux, uy) = (a0.cos(), a0.sin());
        let (rx, ry) = (x - ox, y - oy);
        let along = rx * ux + ry * uy;
        if along > -0.02 && along < len {
            let t = (along / len).max(0.0);
            let off = rx * -uy + ry * ux - curl * t * t * 0.06;
            let wid = 0.0011 * (1.0 - 0.6 * t);
            let m = ((wid - off.abs()) / px + 0.5).clamp(0.0, 1.0) * (1.0 - t * t);
            if m > 0.0 {
                c = mix3(c, [0.20, 0.12, 0.07], m / (a + m - a * m).max(1e-3) * (1.0 - a) + 0.0);
                a = a + m - a * m
            }
        }
    }
    (c.map(|v| v.clamp(0.0, 1.0)), a.clamp(0.0, 1.0))
}
/// Dark street: point lights, neon, wet reflections.
pub fn night(x: f32, y: f32, px: f32) -> V3 {
    let mut c = mix3([0.015, 0.02, 0.05], [0.06, 0.05, 0.09], y);
    let b = smooth(0.0, 1.0, vnoise(x * 5.0, 0.0, 81));
    let top = 0.25 + 0.25 * b;
    if y > top && y < 0.72 {
        let (gx, gy) = ((x * 34.0).fract(), (y * 30.0).fract());
        let lit = hash((x * 34.0) as i32, (y * 30.0) as i32, 82);
        c = mix3(c, [0.05, 0.05, 0.07], 0.8);
        if lit > 0.72 {
            let m = smooth(0.18, 0.24, gx) * smooth(0.82, 0.76, gx) * smooth(0.22, 0.28, gy) * smooth(0.78, 0.72, gy);
            c = mix3(c, mix3([1.0, 0.72, 0.36], [0.55, 0.75, 1.0], (lit - 0.72) * 3.0), m * 0.75)
        }
    }
    // neon tubes
    let ring = smooth(0.0062, 0.0035, ((x - 0.42).hypot(y - 0.33) - 0.10).abs());
    let bar = smooth(0.0062, 0.0035, (y - 0.30 - 0.04 * (x * 22.0).sin()).abs()) * smooth(0.98, 1.0, x) * smooth(1.42, 1.40, x);
    c = mix3(c, [1.0, 0.25, 0.62], ring);
    c = mix3(c, [0.25, 0.95, 1.0], bar);
    // street lamps and distant point lights
    for k in 0..7 {
        let lx = 0.12 + 0.26 * k as f32;
        c = mix3(c, [1.0, 0.93, 0.80], disc(x, y, lx, 0.60 - 0.02 * (k % 3) as f32, 0.0065 + 0.003 * hash(k, 1, 83), px))
    }
    for k in 0..60 {
        let (lx, ly) = (1.78 * hash(k, 2, 84), 0.60 + 0.12 * hash(k, 3, 84));
        let col = [[1.0, 0.35, 0.2], [1.0, 0.9, 0.7], [0.4, 1.0, 0.5], [0.6, 0.75, 1.0]][(k % 4) as usize];
        c = mix3(c, col, disc(x, y, lx, ly, 0.0016 + 0.0016 * hash(k, 4, 84), px))
    }
    if y > 0.74 {
        let w = fbm(x * 18.0, y * 80.0, 4, 85);
        let m = night(x + (w - 0.45) * 0.02, 1.48 - y + (w - 0.45) * 0.05, px.max(0.004));
        c = mix3([0.02, 0.02, 0.03], m, 0.55 * smooth(0.3, 0.7, w + 0.15));
    }
    c.map(|v| v.clamp(0.0, 1.0))
}
/// Technical chart: ramps, colour patches, zone plate, slanted edges, line pairs.
pub fn chart(x: f32, y: f32, px: f32) -> V3 {
    if y < 0.12 {
        return [x / 1.7778; 3];
    }
    if y < 0.22 {
        return [(x / 1.7778 * 20.0).floor() / 19.0; 3];
    }
    if y < 0.36 {
        let k = (x / 1.7778 * 8.0) as usize;
        return [
            [0.46, 0.33, 0.27],
            [0.78, 0.58, 0.50],
            [0.91, 0.76, 0.66],
            [0.75, 0.2, 0.2],
            [0.2, 0.62, 0.3],
            [0.2, 0.3, 0.72],
            [0.9, 0.8, 0.15],
            [0.2, 0.7, 0.72],
        ][k.min(7)];
    }
    if x < 0.62 {
        let (dx, dy) = (x - 0.31, y - 0.68);
        let r2 = dx * dx + dy * dy;
        let f = 900.0;
        let att = smooth(0.0035 / px.max(1e-6) * px, 0.0, 0.0).max(1.0);
        return [0.5 + 0.45 * (f * r2).cos() * att * smooth(0.31, 0.29, r2.sqrt()); 3];
    }
    if x < 1.2 {
        let (dx, dy) = (x - 0.91, y - 0.68);
        let a = 5f32.to_radians();
        let (u, v) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
        let m = ((0.17 - u.abs()) / px + 0.5).clamp(0.0, 1.0) * ((0.17 - v.abs()) / px + 0.5).clamp(0.0, 1.0);
        return mix3([0.18; 3], [0.82; 3], m);
    }
    let k = ((y - 0.36) / 0.64 * 6.0) as i32;
    let f = 2f32.powi(k) * 18.0;
    [0.5 + 0.4 * if ((x - 1.2) * f * std::f32::consts::TAU).sin() > 0.0 { 1.0 } else { -1.0 }; 3]
}
pub fn portrait(x: f32, y: f32, px: f32) -> V3 {
    let mut bg = mix3([0.10, 0.13, 0.15], [0.30, 0.25, 0.20], fbm(x * 1.4, y * 1.4, 3, 91));
    for k in 0..16 {
        let (lx, ly, r) = (1.8 * hash(k, 1, 92), 0.75 * hash(k, 2, 92), 0.02 + 0.03 * hash(k, 3, 92));
        let m = disc(x, y, lx, ly, r, r * 0.25);
        bg = mix3(bg, mix3([1.0, 0.75, 0.45], [0.55, 0.8, 1.0], hash(k, 4, 92)), m * 0.55)
    }
    let (c, a) = figure(x, y, px);
    mix3(bg, c, a)
}
/// The figure in front of an unevenly lit green screen with spill and soft shadow (linear-light composite like a camera).
pub fn green_screen(x: f32, y: f32, px: f32) -> V3 {
    let lit = 0.82 + 0.16 * (1.0 - ((x - 0.7) * 0.9).powi(2) - (y - 0.4).powi(2)) - 0.10 * smooth(0.4, 1.0, y);
    let scr = [0.16f32, 0.66, 0.22].map(|v| (v * lit).powf(2.4));
    let (c, a) = figure(x, y, px);
    let mut f = c.map(|v| v.powf(2.4));
    let (_, a2) = figure(x + 0.012, y - 0.004, px * 4.0);
    let spill = 0.10 * (1.0 - a2) + 0.018;
    for (k, s) in [0.25, 1.0, 0.30].iter().enumerate() {
        f[k] += spill * s * 0.45
    }
    std::array::from_fn(|k| (f[k] * a + scr[k] * (1.0 - a)).max(0.0).powf(1.0 / 2.4))
}
pub fn green_truth(x: f32, y: f32, px: f32) -> f32 {
    figure(x, y, px).1
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scene {
    Vista,
    Portrait,
    Night,
    Chart,
    Green,
    Noisy,
    Flat,
}
pub const PHOTO: [Scene; 4] = [Scene::Vista, Scene::Portrait, Scene::Night, Scene::Chart];
pub fn scene(s: Scene, w: usize, h: usize) -> Arc<Pic> {
    static C: OnceLock<Mutex<HashMap<(Scene, usize, usize), Arc<Pic>>>> = OnceLock::new();
    let m = C.get_or_init(Default::default);
    if let Some(p) = m.lock().unwrap().get(&(s, w, h)) {
        return p.clone();
    }
    let px = 1.0 / h as f32;
    let o = |c: V3| [c[0], c[1], c[2], 1.0];
    let p = match s {
        Scene::Vista => Pic::from_fn(w, h, |x, y, _, _| o(vista(x, y, px))),
        Scene::Portrait => Pic::from_fn(w, h, |x, y, _, _| o(portrait(x, y, px))),
        Scene::Night => Pic::from_fn(w, h, |x, y, _, _| o(night(x, y, px))),
        Scene::Chart => Pic::from_fn(w, h, |x, y, _, _| o(chart(x, y, px))),
        Scene::Green => Pic::from_fn(w, h, |x, y, _, _| o(green_screen(x, y, px))),
        Scene::Noisy => {
            let clean = scene(Scene::Portrait, w, h);
            Pic::from_fn(w, h, |_, _, i, j| {
                let c = clean.at(i as usize, j as usize);
                let y = luma(c);
                let s = 0.030 * mix(1.35, 0.7, y);
                let n = gauss(i, j, 7) * s * 0.7;
                [0, 1, 2, 3].map(|k| if k == 3 { 1.0 } else { c[k] + n + gauss(i, j, 100 + k as u32) * s * 0.75 })
            })
        }
        Scene::Flat => Pic::from_fn(w, h, |_, _, _, _| [0.5, 0.4, 0.3, 1.0]),
    };
    let p = Arc::new(p);
    m.lock().unwrap().insert((s, w, h), p.clone());
    p
}

// ------------------------------------------------------------------ frames and projects
/// 10-bit 4:4:4 video-range frame holding R'G'B' code values.
pub fn frame(p: &Pic) -> FrameRef {
    frame_idx(p, 0)
}
pub fn frame_idx(p: &Pic, index: i64) -> FrameRef {
    let (w, h) = (p.w, p.h);
    let mut pb = PixelBuffer::new(w as u32, h as u32, fourcc(b"x444")).unwrap();
    let m = uniforms::rgb_to_yuv(1);
    let m: [f32; 9] = m.0.map(|v| v as f32);
    let q = |v: f32| ((v.round().clamp(0.0, 1023.0)) as u16) << 6;
    let yuv: Vec<[u16; 3]> = {
        let mut o = vec![[0u16; 3]; w * h];
        let rows = h.div_ceil(8);
        std::thread::scope(|s| {
            for (c, chunk) in o.chunks_mut(rows * w).enumerate() {
                let px = &p.px;
                s.spawn(move || {
                    for (i, v) in chunk.iter_mut().enumerate() {
                        let c = px[c * rows * w + i];
                        let y = m[0] * c[0] + m[1] * c[1] + m[2] * c[2];
                        let u = m[3] * c[0] + m[4] * c[1] + m[5] * c[2];
                        let w = m[6] * c[0] + m[7] * c[1] + m[8] * c[2];
                        *v = [q(64.0 + 876.0 * y), q(512.0 + 896.0 * u), q(512.0 + 896.0 * w)]
                    }
                });
            }
        });
        o
    };
    pb.map_write(0, |d, bpr| {
        for y in 0..h {
            let row: &mut [u16] = bytemuck::cast_slice_mut(&mut d[y * bpr..y * bpr + w * 2]);
            for x in 0..w {
                row[x] = yuv[y * w + x][0]
            }
        }
    })
    .unwrap();
    pb.map_write(1, |d, bpr| {
        for y in 0..h {
            let row: &mut [u16] = bytemuck::cast_slice_mut(&mut d[y * bpr..y * bpr + w * 4]);
            for x in 0..w {
                row[x * 2] = yuv[y * w + x][1];
                row[x * 2 + 1] = yuv[y * w + x][2]
            }
        }
    })
    .unwrap();
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    Arc::new(VideoFrame {
        pb,
        index,
        pts: Time::ZERO,
        dur: FrameRate::new(24, 1).frame_dur(),
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 },
        color: FrameColor { matrix: 1, full_range: false, ..Default::default() },
        planes,
        concealed: false,
    })
}
/// Half-float RGBA frame with straight alpha.
pub fn frame_rgba(p: &Pic) -> FrameRef {
    frame_rgba_at(p, 0, Time::ZERO)
}
pub fn frame_rgba_at(p: &Pic, index: i64, pts: Time) -> FrameRef {
    let (w, h) = (p.w, p.h);
    let mut pb = PixelBuffer::new(w as u32, h as u32, fourcc(b"RGhA")).unwrap();
    pb.map_write(0, |d, bpr| {
        for y in 0..h {
            let row: &mut [half::f16] = bytemuck::cast_slice_mut(&mut d[y * bpr..y * bpr + w * 8]);
            for x in 0..w {
                for c in 0..4 {
                    row[x * 4 + c] = half::f16::from_f32(p.at(x, y)[c])
                }
            }
        }
    })
    .unwrap();
    let pb = pb.freeze();
    let planes = vec![pb.texture(0, PixelBuffer::plane_format(pb.format(), 0).unwrap()).unwrap()];
    Arc::new(VideoFrame {
        pb,
        index,
        pts,
        dur: FrameRate::new(24, 1).frame_dur(),
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: Layout::Rgba,
        color: FrameColor::default(),
        planes,
        concealed: false,
    })
}
pub fn scene_frame(s: Scene, w: usize, h: usize) -> FrameRef {
    static C: OnceLock<Mutex<HashMap<(Scene, usize, usize), FrameRef>>> = OnceLock::new();
    let m = C.get_or_init(Default::default);
    if let Some(p) = m.lock().unwrap().get(&(s, w, h)) {
        return p.clone();
    }
    let f = frame(&scene(s, w, h));
    m.lock().unwrap().insert((s, w, h), f.clone());
    f
}
/// One media clip of 10 s on a `w`×`h` timeline (media of the same size).
pub struct Setup {
    pub p: Project,
    pub clip: Clip,
    pub w: u32,
    pub h: u32,
    pub rate: FrameRate,
}
impl Setup {
    pub fn new(w: u32, h: u32) -> Setup {
        Setup::space(w, h, "rec709")
    }
    pub fn space(w: u32, h: u32, space: &str) -> Setup {
        let rate = FrameRate::new(24, 1);
        let mut p = Project::default();
        let v = VideoStream {
            width: w,
            height: h,
            coded_w: w,
            coded_h: h,
            par: 1.0,
            rate,
            frames: 2400,
            duration: Time::SECOND * 100,
            bit_depth: 10,
            chroma: 444,
            ..Default::default()
        };
        let m = p.add_media(MediaItem {
            name: "m".into(),
            path: "/synthetic".into(),
            info: MediaInfo {
                video: vec![v],
                duration: Time::SECOND * 100,
                color_space: space.into(),
                range_hint: -1,
                ..Default::default()
            },
            ..Default::default()
        });
        let clip = Clip { id: p.new_id(), media: m, dur: Time::SECOND * 10, ..Default::default() };
        Setup { p, clip, w, h, rate }
    }
    pub fn build(self) -> (ProjectRef, SequenceRef) {
        let Setup { mut p, clip, w, h, rate } = self;
        let tid = p.new_id();
        let s = Sequence {
            width: w,
            height: h,
            rate,
            video: vec![Arc::new(Track { id: tid, clips: vec![Arc::new(clip)], ..Default::default() })],
            ..Default::default()
        };
        let sid = p.add_sequence(s);
        let p = Arc::new(p);
        let s = p.seq(sid).unwrap().clone();
        (p, s)
    }
}
pub fn render_info(plan: &Plan, f: &dyn Frames) -> (Pic, RenderInfo) {
    let (img, info) = render_image(&gpu().main, plan, f).unwrap();
    (Pic::from_image(&img), info)
}
/// Renders and insists that everything could be done as asked.
pub fn render_plan(plan: &Plan, f: &dyn Frames) -> Pic {
    let (p, info) = render_info(plan, f);
    assert!(info.complete && info.warnings.iter().all(|w| asks(w)), "complete {} warnings {:?}", info.complete, info.warnings);
    p
}
pub fn opts(w: u32, h: u32) -> RenderOpts {
    RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(w, h) }
}
/// Render a setup at time t and output size (ow, oh).
pub fn render_at(p: &ProjectRef, s: &SequenceRef, t: Time, o: &RenderOpts, f: &dyn Frames) -> Pic {
    render_plan(&Plan::build(p, s, t, o), f)
}
/// Best GPU time of n runs.
pub fn gpu_ms(plan: &Plan, f: &dyn Frames, n: usize) -> f64 {
    let q = &gpu().main;
    let t = q.texture(plan.opts.w, plan.opts.h, fmt::RGBA16F);
    let mut best = f64::MAX;
    for _ in 0..n {
        let mut cmd = q.cmd("bench");
        Renderer::global().render(&mut cmd, plan, f, &t, q).unwrap();
        best = best.min(cmd.commit().wait().unwrap().gpu_ms);
    }
    best
}
/// The depth of the media of a `Setup` (which has no file: its number is 0), so that effects that go by it do something: nearer below, and a disc in front.
pub fn deep() {
    static MADE: OnceLock<()> = OnceLock::new();
    MADE.get_or_init(|| deep_of(0));
}
/// The same of a media with a number, in the cache as it is now.
pub fn deep_of(media: u64) {
    use pn_vision::mask::{Mask, MaskTrack, PIECE, Subject, depth, piece};
    {
        let (w, h) = (256u32, 144u32);
        let v: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                let disc = ((x - 0.5) * 16.0 / 9.0).hypot(y - 0.45) < 0.28;
                ((if disc { 0.9 } else { y * 0.7 }) * 255.0) as u8
            })
            .collect();
        for k in 0..2 {
            let mut t = MaskTrack::new(media, 0, Subject::GuessedDepth, 1, k * PIECE, w, h);
            (0..PIECE).for_each(|_| t.push(&Mask { w, h, v: v.clone() }));
            t.keep(&piece(&depth(), k * PIECE)).unwrap()
        }
    }
    found_of(media)
}
/// What else is found in recordings: a sky above, a thing in the middle, a face, a surface (`surface_track`).
fn found_of(media: u64) {
    use pn_vision::mask::{self, Mask, MaskTrack, PIECE, Subject, piece};
    use pn_vision::{landmarks, points, surface};
    let (w, h) = (256u32, 144u32);
    let of = |f: &dyn Fn(f32, f32) -> f32| Mask { w, h, v: (0..w * h).map(|i| (f(((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32).clamp(0.0, 1.0) * 255.0) as u8).collect() };
    let keep = |o: &Outline, s: Subject, m: Mask| {
        let last = if mask::is_open(o) { 2 } else { 1 };
        for k in 0..last {
            let p = piece(o, k * PIECE);
            let mut t = MaskTrack::new(media, 0, s, 1, p.first, m.w, m.h);
            (p.first..=p.last).for_each(|_| t.push(&m));
            t.keep(&p).unwrap()
        }
    };
    keep(&mask::sky(), Subject::Sky, of(&|_, y| (0.35 - y) * h as f32 + 0.5));
    for (o, s) in [(OutlineOf::Objects, Subject::Objects), (OutlineOf::People, Subject::People)] {
        keep(&mask::open(o, 960), s, of(&|x, y| (0.3 - ((x - 0.5) * 16.0 / 9.0).hypot(y - 0.5)) * h as f32 + 0.5))
    }
    let mut m = Mask::empty((landmarks::FACES * landmarks::POINTS) as u32, points::ROWS);
    for (i, p) in face_points().iter().enumerate() {
        points::put(&mut m, i, *p, 1.0)
    }
    keep(&mask::faces(), Subject::Faces, m);
    let n = surface::CELLS + 1;
    let mut m = Mask::empty((n * n) as u32, points::ROWS + surface::MAP as u32);
    for i in 0..n * n {
        let (u, v) = ((i % n) as f32 / (n - 1) as f32, (i / n) as f32 / (n - 1) as f32);
        points::put(&mut m, i, [0.2 + 0.6 * u, 0.2 + 0.6 * v + 0.05 * (u * 5.0).sin()], 1.0)
    }
    keep(&serde_json::from_str(&surface_track()).unwrap(), Subject::Surface, m)
}
/// The parameter `track` of a surface that `deep_of` makes.
pub fn surface_track() -> String {
    serde_json::to_string(&Outline { of: OutlineOf::Surface, frame: 0, first: 0, last: 255, size: 1280, quad: Some([[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]]), ..Default::default() }).unwrap()
}
/// A face in the middle of the picture (0..1), its eyes a quarter of the height apart.
fn face_points() -> Vec<[f32; 2]> {
    use std::f32::consts::{PI, TAU};
    let ring = |cx: f32, cy: f32, a: f32, b: f32, n: usize| (0..n).map(move |i| { let t = PI + i as f32 / n as f32 * TAU; [cx + a * t.cos(), cy + b * t.sin()] }).collect::<Vec<_>>();
    let line = |x0: f32, x1: f32, y: f32, n: usize| (0..n).map(move |i| [x0 + (x1 - x0) * i as f32 / (n - 1) as f32, y]).collect::<Vec<_>>();
    let mut v = [ring(-0.125, 0.0, 0.05, 0.022, 8), ring(0.125, 0.0, 0.05, 0.022, 8), line(-0.18, -0.07, -0.06, 5), line(0.07, 0.18, -0.06, 5), line(-0.04, 0.04, 0.13, 6), ring(0.0, 0.23, 0.09, 0.035, 12), ring(0.0, 0.23, 0.06, 0.012, 8)].concat();
    v.extend((0..15).map(|i| { let t = PI * (1.0 - i as f32 / 14.0); [0.27 * t.cos(), 0.03 + 0.35 * t.sin()] }));
    v.extend([[-0.125, 0.0], [0.125, 0.0]]);
    v.into_iter().map(|p: [f32; 2]| [0.5 + p[0] * 9.0 / 16.0, 0.45 + p[1]]).collect()
}
/// Settings of effects that go by what was found, or by what was said of their clip.
pub fn found_active(id: &str) -> Option<serde_json::Value> {
    use serde_json::json;
    Some(match id {
        "face" => json!({"smooth": 80, "forehead": 60, "lips_amount": 100, "eyes_size": 60, "slim": 60}),
        "surface" => json!({"track": surface_track(), "show_mesh": true}),
        "dead_pixels" => json!({"map": "[[30, 30], [100, 60], [200, 90]]", "size": 4}),
        "retouch" => json!({"spots": r#"[{"id":1,"how":"clone","points":[[0.4,0.4]],"radius":0.15,"soft":0.3,"from":[0.3,0.2],"amount":1}]"#}),
        _ => return None,
    })
}
/// What an effect says that has not been told yet where it works, or has nothing to work with (a frame that is replaced where every frame is; a
/// subject or a sky that `mask op=make` has not found yet).
pub fn asks(w: &str) -> bool {
    ["no outline", "follows nothing", "no picture yet", "no good frame is near", "has not been found yet (mask op=make)", "uses no network for the age of faces"].iter().any(|x| w.contains(x))
}
/// Effect with JSON parameters.
pub fn effect(kind: &str, params: serde_json::Value) -> Effect {
    let mut e = Effect::new(77, kind);
    let s = schemas::video_fx(kind).unwrap_or_else(|| panic!("no effect '{kind}'"));
    if let Some(o) = params.as_object() {
        for (k, v) in o {
            e.params.set_json(s, k, v, None).unwrap()
        }
    }
    e
}

// ------------------------------------------------------------------ PNG and contact sheets
pub struct Sheet {
    cols: usize,
    tw: usize,
    th: usize,
    cells: Vec<(String, Pic)>,
}
impl Sheet {
    pub fn new(cols: usize, tw: usize, th: usize) -> Sheet {
        Sheet { cols, tw, th, cells: vec![] }
    }
    pub fn add(&mut self, label: impl Into<String>, p: &Pic) {
        self.cells.push((label.into(), p.over_checker().resize(self.tw, self.th)))
    }
    /// Without resampling (crops).
    pub fn add_raw(&mut self, label: impl Into<String>, p: &Pic) {
        self.cells.push((label.into(), p.over_checker().crop(0, 0, self.tw, self.th)))
    }
    pub fn save(&self, name: &str) -> PathBuf {
        let (lab, gap) = (13, 4);
        let rows = self.cells.len().div_ceil(self.cols);
        let (w, h) = (self.cols * (self.tw + gap) + gap, rows * (self.th + lab + gap) + gap);
        let mut px = vec![[24u8, 24, 26]; w * h];
        for (i, (l, p)) in self.cells.iter().enumerate() {
            let (x0, y0) = (gap + i % self.cols * (self.tw + gap), gap + i / self.cols * (self.th + lab + gap));
            for y in 0..self.th {
                for x in 0..self.tw {
                    let v = p.at(x, y);
                    px[(y0 + lab + y) * w + x0 + x] = [0, 1, 2].map(|c| (v[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
                }
            }
            text(&mut px, w, h, x0, y0 + 2, l);
        }
        let dir = PathBuf::from(OUT);
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("{name}.png"));
        std::fs::write(&path, png(w, h, &px)).unwrap();
        path
    }
}
pub fn save_png(name: &str, p: &Pic) {
    let px: Vec<[u8; 3]> = p.over_checker().px.iter().map(|v| [0, 1, 2].map(|c| (v[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    let _ = std::fs::create_dir_all(OUT);
    std::fs::write(PathBuf::from(OUT).join(format!("{name}.png")), png(p.w, p.h, &px)).unwrap()
}
fn text(px: &mut [[u8; 3]], w: usize, h: usize, x: usize, y: usize, s: &str) {
    for (i, ch) in s.bytes().enumerate() {
        let k = if (32..127).contains(&ch) { (ch - 32) as usize } else { 0 };
        for c in 0..5 {
            let col = FONT[k * 5 + c];
            for r in 0..7 {
                if col >> r & 1 == 1 {
                    let (px_, py) = (x + i * 6 + c, y + r);
                    if px_ < w && py < h {
                        px[py * w + px_] = [230, 230, 220]
                    }
                }
            }
        }
    }
}
/// PNG with LZ77 + fixed Huffman.
pub fn png(w: usize, h: usize, px: &[[u8; 3]]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(h * (w * 3 + 1));
    for y in 0..h {
        raw.push(1); // sub filter
        for x in 0..w {
            for c in 0..3 {
                raw.push(px[y * w + x][c].wrapping_sub(if x > 0 { px[y * w + x - 1][c] } else { 0 }))
            }
        }
    }
    let mut o = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = vec![];
    ihdr.extend((w as u32).to_be_bytes());
    ihdr.extend((h as u32).to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    chunk(&mut o, b"IHDR", &ihdr);
    chunk(&mut o, b"IDAT", &zlib(&raw));
    chunk(&mut o, b"IEND", &[]);
    o
}
pub fn chunk(o: &mut Vec<u8>, ty: &[u8; 4], d: &[u8]) {
    o.extend((d.len() as u32).to_be_bytes());
    let s = o.len();
    o.extend(ty);
    o.extend(d);
    let mut c = !0u32;
    for b in &o[s..] {
        c ^= *b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }
        }
    }
    o.extend((!c).to_be_bytes());
}
fn zlib(d: &[u8]) -> Vec<u8> {
    struct Bits {
        o: Vec<u8>,
        acc: u64,
        n: u32,
    }
    impl Bits {
        fn put(&mut self, v: u32, n: u32) {
            self.acc |= (v as u64) << self.n;
            self.n += n;
            while self.n >= 8 {
                self.o.push(self.acc as u8);
                self.acc >>= 8;
                self.n -= 8
            }
        }
        fn huff(&mut self, code: u32, n: u32) {
            self.put(code.reverse_bits() >> (32 - n), n)
        }
    }
    let mut b = Bits { o: vec![0x78, 0x9c], acc: 0, n: 0 };
    b.put(1, 1);
    b.put(1, 2);
    let lit = |b: &mut Bits, v: u32| match v {
        0..=143 => b.huff(0x30 + v, 8),
        144..=255 => b.huff(0x190 + v - 144, 9),
        256..=279 => b.huff(v - 256, 7),
        _ => b.huff(0xc0 + v - 280, 8),
    };
    const LB: [u16; 29] =
        [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    const LE: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
    const DB: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289,
        16385, 24577,
    ];
    const DE: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
    let mut head = vec![usize::MAX; 1 << 15];
    let mut i = 0;
    while i < d.len() {
        let mut best = (0usize, 0usize);
        if i + 4 <= d.len() {
            let k = (u32::from_le_bytes(d[i..i + 4].try_into().unwrap()).wrapping_mul(2654435761) >> 17) as usize;
            let c = head[k];
            if c != usize::MAX && i - c <= 32768 {
                let m = (d.len() - i).min(258);
                let mut l = 0;
                while l < m && d[c + l] == d[i + l] {
                    l += 1
                }
                if l >= 4 {
                    best = (l, i - c)
                }
            }
            head[k] = i;
        }
        if best.0 >= 4 {
            let l = LB.iter().rposition(|b| *b as usize <= best.0).unwrap();
            lit(&mut b, 257 + l as u32);
            b.put((best.0 - LB[l] as usize) as u32, LE[l] as u32);
            let k = DB.iter().rposition(|b| *b as usize <= best.1).unwrap();
            b.huff(k as u32, 5);
            b.put((best.1 - DB[k] as usize) as u32, DE[k] as u32);
            i += best.0;
        } else {
            lit(&mut b, d[i] as u32);
            i += 1
        }
    }
    lit(&mut b, 256);
    b.put(0, 7);
    let (mut s1, mut s2) = (1u32, 0u32);
    for v in d {
        s1 = (s1 + *v as u32) % 65521;
        s2 = (s2 + s1) % 65521
    }
    b.o.extend((s2 << 16 | s1).to_be_bytes());
    b.o
}
#[rustfmt::skip]
const FONT: [u8; 95 * 5] = [
    0,0,0,0,0, 0,0,0x5f,0,0, 0,7,0,7,0, 0x14,0x7f,0x14,0x7f,0x14, 0x24,0x2a,0x7f,0x2a,0x12, 0x23,0x13,8,0x64,0x62, 0x36,0x49,0x56,0x20,0x50, 0,8,7,3,0, 0,0x1c,0x22,0x41,0, 0,0x41,0x22,0x1c,0,
    0x2a,0x1c,0x7f,0x1c,0x2a, 8,8,0x3e,8,8, 0,0x80,0x70,0x30,0, 8,8,8,8,8, 0,0,0x60,0x60,0, 0x20,0x10,8,4,2, 0x3e,0x51,0x49,0x45,0x3e, 0,0x42,0x7f,0x40,0, 0x72,0x49,0x49,0x49,0x46, 0x21,0x41,0x49,0x4d,0x33,
    0x18,0x14,0x12,0x7f,0x10, 0x27,0x45,0x45,0x45,0x39, 0x3c,0x4a,0x49,0x49,0x31, 0x41,0x21,0x11,9,7, 0x36,0x49,0x49,0x49,0x36, 0x46,0x49,0x49,0x29,0x1e, 0,0,0x14,0,0, 0,0x40,0x34,0,0, 0,8,0x14,0x22,0x41, 0x14,0x14,0x14,0x14,0x14,
    0,0x41,0x22,0x14,8, 2,1,0x59,9,6, 0x3e,0x41,0x5d,0x59,0x4e, 0x7c,0x12,0x11,0x12,0x7c, 0x7f,0x49,0x49,0x49,0x36, 0x3e,0x41,0x41,0x41,0x22, 0x7f,0x41,0x41,0x41,0x3e, 0x7f,0x49,0x49,0x49,0x41, 0x7f,9,9,9,1, 0x3e,0x41,0x41,0x51,0x73,
    0x7f,8,8,8,0x7f, 0,0x41,0x7f,0x41,0, 0x20,0x40,0x41,0x3f,1, 0x7f,8,0x14,0x22,0x41, 0x7f,0x40,0x40,0x40,0x40, 0x7f,2,0x1c,2,0x7f, 0x7f,4,8,0x10,0x7f, 0x3e,0x41,0x41,0x41,0x3e, 0x7f,9,9,9,6, 0x3e,0x41,0x51,0x21,0x5e,
    0x7f,9,0x19,0x29,0x46, 0x26,0x49,0x49,0x49,0x32, 3,1,0x7f,1,3, 0x3f,0x40,0x40,0x40,0x3f, 0x1f,0x20,0x40,0x20,0x1f, 0x3f,0x40,0x38,0x40,0x3f, 0x63,0x14,8,0x14,0x63, 3,4,0x78,4,3, 0x61,0x59,0x49,0x4d,0x43, 0,0x7f,0x41,0x41,0x41,
    2,4,8,0x10,0x20, 0,0x41,0x41,0x41,0x7f, 4,2,1,2,4, 0x40,0x40,0x40,0x40,0x40, 0,3,7,8,0, 0x20,0x54,0x54,0x78,0x40, 0x7f,0x28,0x44,0x44,0x38, 0x38,0x44,0x44,0x44,0x28, 0x38,0x44,0x44,0x28,0x7f, 0x38,0x54,0x54,0x54,0x18,
    0,8,0x7e,9,2, 0x18,0xa4,0xa4,0x9c,0x78, 0x7f,8,4,4,0x78, 0,0x44,0x7d,0x40,0, 0x20,0x40,0x40,0x3d,0, 0x7f,0x10,0x28,0x44,0, 0,0x41,0x7f,0x40,0, 0x7c,4,0x78,4,0x78, 0x7c,8,4,4,0x78, 0x38,0x44,0x44,0x44,0x38,
    0xfc,0x18,0x24,0x24,0x18, 0x18,0x24,0x24,0x18,0xfc, 0x7c,8,4,4,8, 0x48,0x54,0x54,0x54,0x24, 4,4,0x3f,0x44,0x24, 0x3c,0x40,0x40,0x20,0x7c, 0x1c,0x20,0x40,0x20,0x1c, 0x3c,0x40,0x30,0x40,0x3c, 0x44,0x28,0x10,0x28,0x44, 0x4c,0x90,0x90,0x90,0x7c,
    0x44,0x64,0x54,0x4c,0x44, 0,8,0x36,0x41,0, 0,0,0x77,0,0, 0,0x41,0x36,8,0, 2,1,2,4,2,
];
/// A small deep picture in a file of its own (for what has an input of deep pictures): two samples in every pixel, the nearer half as light on the left.
pub fn deep_file() -> String {
    static F: OnceLock<String> = OnceLock::new();
    F.get_or_init(|| {
        let d = pn_media::DeepPicture::of(32, 18, |i, j| vec![(2.0, 2.0, [0.3, 0.2 + j as f32 * 0.02, 0.1, if i < 16 { 0.5 } else { 0.8 }]), (5.0, 6.0, [0.1, 0.4, 0.6, 0.9])]);
        let f = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("deep-{}.exr", std::process::id()));
        std::fs::write(&f, pn_media::encode_deep(&d, true)).unwrap();
        f.to_string_lossy().into_owned()
    })
    .clone()
}
