//! Procedural moving pictures with exactly known motion, for tests and benchmarks of this crate.
use crate::fit::Rng;
use crate::geom::*;
use crate::image::Gray;
use rayon::prelude::*;
use std::sync::Arc;

/// Tileable texture, two texels per pixel so that sampling it anywhere is exact to a few thousandths.
pub struct Texture {
    n: usize,
    v: Vec<f32>,
}
fn smooth_lattice(n: usize, wave: usize, r: &mut Rng) -> impl Fn(usize, usize) -> f32 + Sync + use<> {
    let c = (n / wave).max(1);
    let g: Vec<f32> = (0..c * c).map(|_| r.unit() as f32 * 2.0 - 1.0).collect();
    move |x, y| {
        let (fx, fy) = ((x % wave) as f32 / wave as f32, (y % wave) as f32 / wave as f32);
        let (ix, iy) = (x / wave, y / wave);
        // uniform cubic B-spline over the lattice: smooth and free of high frequencies
        let w = |t: f32| {
            [
                (1.0 - t).powi(3) / 6.0,
                (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0,
                (-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) / 6.0,
                t * t * t / 6.0,
            ]
        };
        let (wx, wy) = (w(fx), w(fy));
        let mut s = 0.0;
        for (j, b) in wy.iter().enumerate() {
            for (i, a) in wx.iter().enumerate() {
                s += a * b * g[((iy + j + c - 1) % c) * c + (ix + i + c - 1) % c];
            }
        }
        s
    }
}
impl Texture {
    /// Natural-looking detail at every scale from hundreds of pixels down to four, plus hard-edged shapes.
    pub fn new(seed: u64) -> Arc<Texture> {
        Texture::with(seed, 1.0)
    }
    /// `contrast` scales the detail around mid grey.
    pub fn with(seed: u64, contrast: f32) -> Arc<Texture> {
        let n = 4096;
        let mut r = Rng::new(seed);
        // wavelength in texels (two per pixel), amplitude
        let octaves: Vec<_> = [(512, 0.55), (256, 0.45), (128, 0.38), (64, 0.34), (32, 0.30), (16, 0.26), (8, 0.20)]
            .iter()
            .map(|(l, a)| (smooth_lattice(n, *l, &mut r), *a))
            .collect();
        let shapes: Vec<(f32, f32, f32, f32, f32, bool)> = (0..140)
            .map(|_| {
                (
                    r.unit() as f32 * n as f32,
                    r.unit() as f32 * n as f32,
                    30.0 + r.unit() as f32 * 160.0,
                    30.0 + r.unit() as f32 * 160.0,
                    r.unit() as f32 * 0.5 - 0.25,
                    r.unit() < 0.5,
                )
            })
            .collect();
        let mut v = vec![0f32; n * n];
        v.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                *o = octaves.iter().map(|(f, a)| f(x, y) * a).sum::<f32>();
            }
            let wrap = |d: f32| {
                let m = d.rem_euclid(n as f32);
                if m > n as f32 * 0.5 { m - n as f32 } else { m }
            };
            for (cx, cy, a, b, k, round) in &shapes {
                let dy = wrap(y as f32 - cy);
                if dy.abs() > b + 4.0 {
                    continue;
                }
                let first = (cx - a - 4.0).floor() as i64;
                for i in 0..(2.0 * a + 8.0) as i64 {
                    let x = (first + i).rem_euclid(n as i64) as usize;
                    let dx = wrap(x as f32 - cx);
                    // signed distance in texels, edge two texels soft
                    let d = if *round { ((dx / a).hypot(dy / b) - 1.0) * a.min(*b) } else { (dx.abs() - a).max(dy.abs() - b) };
                    row[x] += k * (0.5 - d * 0.4).clamp(0.0, 1.0);
                }
            }
            for o in row.iter_mut() {
                *o = (0.5 + *o * 0.5 * contrast).clamp(0.02, 0.98);
            }
        });
        Arc::new(Texture { n, v })
    }
    /// Value at a position in pixels.
    pub fn at(&self, x: f64, y: f64) -> f32 {
        let (x, y) = (x * 2.0 - 0.5, y * 2.0 - 0.5);
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = ((x - ix) as f32, (y - iy) as f32);
        let w = |t: f32| {
            [
                -0.5 * t + t * t - 0.5 * t * t * t,
                1.0 - 2.5 * t * t + 1.5 * t * t * t,
                0.5 * t + 2.0 * t * t - 1.5 * t * t * t,
                -0.5 * t * t + 0.5 * t * t * t,
            ]
        };
        let (wx, wy) = (w(fx), w(fy));
        let m = self.n - 1;
        let (ix, iy) = (ix as i64, iy as i64);
        let mut s = 0.0;
        for j in 0..4 {
            let row = &self.v[((iy - 1 + j) as usize & m) * self.n..][..self.n];
            let l: f32 = (0..4).map(|i| row[(ix - 1 + i) as usize & m] * wx[i as usize]).sum();
            s += wy[j as usize] * l;
        }
        s
    }
}

type Motion = Arc<dyn Fn(f64) -> Mat3 + Send + Sync>;
/// A textured plane. `motion(t)` maps its pixels to the screen at time t (frames); it shows inside `shape` (None = everywhere).
#[derive(Clone)]
pub struct Layer {
    pub tex: Arc<Texture>,
    pub shape: Option<Vec<P2>>,
    pub motion: Motion,
    /// Brightness factor of this layer.
    pub level: f32,
}
impl Layer {
    pub fn new(tex: &Arc<Texture>, motion: impl Fn(f64) -> Mat3 + Send + Sync + 'static) -> Layer {
        Layer { tex: tex.clone(), shape: None, motion: Arc::new(motion), level: 1.0 }
    }
    pub fn shaped(mut self, p: Vec<P2>) -> Layer {
        self.shape = Some(p);
        self
    }
    pub fn level(mut self, k: f32) -> Layer {
        self.level = k;
        self
    }
}
#[derive(Clone)]
pub struct Scene {
    pub w: usize,
    pub h: usize,
    /// Top first.
    pub layers: Vec<Layer>,
    /// Standard deviation of sensor noise, 0..1 units.
    pub noise: f64,
    /// Fraction of the frame interval the shutter is open.
    pub shutter: f64,
    pub shutter_samples: usize,
    /// Fraction of the frame interval between the first and the last row (the middle row is on time).
    pub readout: f64,
    /// (gain, bias) over time.
    pub light: Arc<dyn Fn(f64) -> (f32, f32) + Send + Sync>,
    /// Samples per pixel and axis.
    pub aa: usize,
    pub seed: u64,
}
impl Scene {
    pub fn new(w: usize, h: usize, layers: Vec<Layer>) -> Scene {
        Scene { w, h, layers, noise: 0.0, shutter: 0.0, shutter_samples: 1, readout: 0.0, light: Arc::new(|_| (1.0, 0.0)), aa: 1, seed: 1 }
    }
    pub fn noise(mut self, sigma: f64) -> Scene {
        self.noise = sigma;
        self
    }
    pub fn blur(mut self, shutter: f64, samples: usize) -> Scene {
        (self.shutter, self.shutter_samples) = (shutter, samples);
        self
    }
    pub fn rolling(mut self, readout: f64) -> Scene {
        self.readout = readout;
        self
    }
    pub fn light(mut self, f: impl Fn(f64) -> (f32, f32) + Send + Sync + 'static) -> Scene {
        self.light = Arc::new(f);
        self
    }
    pub fn aa(mut self, n: usize) -> Scene {
        self.aa = n;
        self
    }
    /// The picture at time t (frames).
    pub fn frame(&self, t: f64) -> Gray {
        let (gain, bias) = (self.light)(t);
        let times: Vec<f64> =
            (0..self.shutter_samples).map(|k| ((k as f64 + 0.5) / self.shutter_samples as f64 - 0.5) * self.shutter).collect();
        let place = |dt: f64| -> Vec<Mat3> { self.layers.iter().map(|l| inverse(&(l.motion)(t + dt))).collect() };
        let fixed: Vec<Vec<Mat3>> = if self.readout == 0.0 { times.iter().map(|d| place(*d)).collect() } else { vec![] };
        let mut px = vec![0u16; self.w * self.h];
        px.par_chunks_mut(self.w).enumerate().for_each(|(y, row)| {
            let rolled: Vec<Vec<Mat3>>;
            let inv = if self.readout == 0.0 {
                &fixed
            } else {
                let d = ((y as f64 + 0.5) / self.h as f64 - 0.5) * self.readout;
                rolled = times.iter().map(|s| place(s + d)).collect();
                &rolled
            };
            let mut noise = Rng::new(self.seed ^ ((t * 64.0) as i64 as u64).wrapping_mul(0x1_0001_0001) ^ (y as u64) << 20);
            for (x, o) in row.iter_mut().enumerate() {
                let mut s = 0.0;
                for m in inv {
                    for j in 0..self.aa {
                        for i in 0..self.aa {
                            let p = [x as f64 + (i as f64 + 0.5) / self.aa as f64, y as f64 + (j as f64 + 0.5) / self.aa as f64];
                            for (l, m) in self.layers.iter().zip(m) {
                                let q = apply(m, p);
                                if l.shape.as_ref().is_none_or(|s| inside(s, q)) {
                                    s += l.tex.at(q[0], q[1]) * l.level;
                                    break;
                                }
                            }
                        }
                    }
                }
                let mut v = (s / (inv.len() * self.aa * self.aa) as f32 * gain + bias) as f64;
                if self.noise > 0.0 {
                    v += noise.normal() * self.noise;
                }
                *o = (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
            }
        });
        Gray { w: self.w, h: self.h, px }
    }
}
/// Smooth random shake: a sum of sines between `lo` and `hi` Hz-like cycles per frame, unit RMS.
pub fn shake(seed: u64, lo: f64, hi: f64) -> impl Fn(f64) -> f64 + Send + Sync + Clone {
    let mut r = Rng::new(seed);
    let w: Vec<(f64, f64, f64)> = (0..9).map(|_| (lo + (hi - lo) * r.unit(), r.unit() * std::f64::consts::TAU, 0.5 + r.unit())).collect();
    let norm = (w.iter().map(|w| w.2 * w.2 * 0.5).sum::<f64>()).sqrt();
    move |t| w.iter().map(|(f, p, a)| a * (std::f64::consts::TAU * f * t + p).sin()).sum::<f64>() / norm
}

/// Minimal PNG (stored blocks) for looking at test pictures.
pub fn png(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
    assert_eq!(rgb.len(), w * h * 3);
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for row in rgb.chunks(w * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let n = raw.chunks(65535).count();
    for (i, c) in raw.chunks(65535).enumerate() {
        z.push((i + 1 == n) as u8);
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + *v as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&(b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |tag: &[u8; 4], d: &[u8]| {
        out.extend_from_slice(&(d.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(d);
        let mut c = !0u32;
        for v in &out[start..] {
            c ^= *v as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 };
            }
        }
        out.extend_from_slice(&(!c).to_be_bytes());
    };
    let mut head = vec![];
    head.extend_from_slice(&(w as u32).to_be_bytes());
    head.extend_from_slice(&(h as u32).to_be_bytes());
    head.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}
pub fn rgb_of(g: &Gray) -> Vec<u8> {
    g.px.iter()
        .flat_map(|v| {
            let b = (v >> 8) as u8;
            [b, b, b]
        })
        .collect()
}
