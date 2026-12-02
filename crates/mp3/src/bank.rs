//! From samples to lines: the polyphase bank (ISO/IEC 11172-3, C.1.3), the transform with its windows (C.1.5.3.3) and the butterflies between the bands.
use crate::tables::WINDOW;
use std::f64::consts::PI;

/// How the lines of a granule were made.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Block {
    #[default]
    Long,
    Start,
    Short,
    Stop,
}
pub struct Tables {
    window: [f32; 512],
    matrix: Vec<[f32; 64]>,
    long: [[f32; 36]; 4],
    /// cos of long and short transforms
    c36: Vec<[f32; 36]>,
    c12: [[f32; 12]; 6],
    cs: [f32; 8],
    ca: [f32; 8],
}
impl Tables {
    pub fn new() -> Tables {
        let mut window = [0f32; 512];
        for (i, w) in window.iter_mut().enumerate() {
            let h = WINDOW[if i <= 256 { i } else { 512 - i }] as f64 / 65536.0 / 32.0;
            *w = if (i / 64) % 2 == 1 { -h } else { h } as f32;
        }
        let matrix = (0..32)
            .map(|s| std::array::from_fn(|k| (((2 * s + 1) as f64) * (k as f64 - 16.0) * PI / 64.0).cos() as f32))
            .collect();
        let s36 = |i: usize| (PI / 36.0 * (i as f64 + 0.5)).sin() as f32;
        let s12 = |i: usize| (PI / 12.0 * (i as f64 + 0.5)).sin() as f32;
        let mut long = [[0f32; 36]; 4];
        for i in 0..36 {
            long[0][i] = s36(i);
            long[1][i] = match i {
                0..18 => s36(i),
                18..24 => 1.0,
                24..30 => s12(i - 18),
                _ => 0.0,
            };
            long[2][i] = if i < 12 { s12(i) } else { 0.0 };
            long[3][i] = match i {
                0..6 => 0.0,
                6..12 => s12(i - 6),
                12..18 => 1.0,
                _ => s36(i),
            };
        }
        // (a decoder adds two halves of the window squared: 4/n makes that the sample again)
        let cosines = |n: usize, i: usize, k: usize| ((PI / (2 * n) as f64 * (2 * k + 1 + n / 2) as f64 * (2 * i + 1) as f64).cos() * 4.0 / n as f64) as f32;
        let c = [-0.6f64, -0.535, -0.33, -0.185, -0.095, -0.041, -0.0142, -0.0037];
        Tables {
            window,
            matrix,
            long,
            c36: (0..18).map(|i| std::array::from_fn(|k| cosines(36, i, k))).collect(),
            c12: std::array::from_fn(|i| std::array::from_fn(|k| cosines(12, i, k))),
            cs: c.map(|c| (1.0 / (1.0 + c * c).sqrt()) as f32),
            ca: c.map(|c| (c / (1.0 + c * c).sqrt()) as f32),
        }
    }
}
/// The bank of one channel.
pub struct Bank {
    /// The last 512 samples, twice, so that they lie in a row.
    past: [f32; 1024],
    at: usize,
    /// Of the granule before, by band and time.
    last: [[f32; 18]; 32],
}
impl Bank {
    pub fn new() -> Bank {
        Bank { past: [0.0; 1024], at: 0, last: [[0.0; 18]; 32] }
    }
    /// 576 samples: 32 bands of 18.
    pub fn bands(&mut self, t: &Tables, x: &[f32]) -> [[f32; 18]; 32] {
        let mut out = [[0f32; 18]; 32];
        for (slot, x) in x.chunks_exact(32).enumerate() {
            for v in x {
                // the newest one lies first
                self.at = (self.at + 511) % 512;
                self.past[self.at] = *v;
                self.past[self.at + 512] = *v;
            }
            let z = &self.past[self.at..self.at + 512];
            let mut y = [0f32; 64];
            for j in 0..8 {
                for k in 0..64 {
                    y[k] += z[64 * j + k] * t.window[64 * j + k];
                }
            }
            for (s, m) in t.matrix.iter().enumerate() {
                let v: f32 = y.iter().zip(m).map(|(a, b)| a * b).sum();
                // every second sample of every second band is turned (C.1.5.3.3)
                out[s][slot] = if s & slot & 1 == 1 { -v } else { v };
            }
        }
        out
    }
    /// The lines of the granule `now` with the one before it. Of short blocks: by band of the polyphase, line and window (3 * line + window).
    pub fn lines(&mut self, t: &Tables, now: &[[f32; 18]; 32], block: Block) -> [f32; 576] {
        let mut out = [0f32; 576];
        for s in 0..32 {
            let mut z = [0f32; 36];
            z[..18].copy_from_slice(&self.last[s]);
            z[18..].copy_from_slice(&now[s]);
            let o = &mut out[s * 18..s * 18 + 18];
            if block == Block::Short {
                for w in 0..3 {
                    for (i, c) in t.c12.iter().enumerate() {
                        o[3 * i + w] = (0..12).map(|k| z[6 + 6 * w + k] * t.long[2][k] * c[k]).sum();
                    }
                }
            } else {
                for (z, w) in z.iter_mut().zip(&t.long[block as usize]) {
                    *z *= w
                }
                for (o, c) in o.iter_mut().zip(&t.c36) {
                    *o = z.iter().zip(c).map(|(a, b)| a * b).sum();
                }
            }
        }
        self.last = *now;
        if block != Block::Short {
            for s in 0..31 {
                for i in 0..8 {
                    let (d, u) = (out[18 * s + 17 - i], out[18 * s + 18 + i]);
                    out[18 * s + 17 - i] = d * t.cs[i] + u * t.ca[i];
                    out[18 * s + 18 + i] = u * t.cs[i] - d * t.ca[i];
                }
            }
        }
        out
    }
}
