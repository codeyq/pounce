//! The unit of processing: one quantum of the (stereo) program bus.

/// Internal processing quantum in frames. All engine work happens on a grid of `Q` frames anchored at sequence sample 0.
pub const Q: usize = 64;
/// Channels of the program bus.
pub const CH: usize = 2;

#[derive(Clone, Copy)]
#[repr(align(64))]
pub struct Block {
    pub ch: [[f32; Q]; CH],
}
impl Default for Block {
    fn default() -> Self {
        Block::ZERO
    }
}
impl Block {
    pub const ZERO: Block = Block { ch: [[0.0; Q]; CH] };
    pub fn clear(&mut self) {
        *self = Block::ZERO
    }
    pub fn add(&mut self, o: &Block) {
        for (d, s) in self.ch.iter_mut().zip(&o.ch) {
            for (d, s) in d.iter_mut().zip(s) {
                *d += *s;
            }
        }
    }
    pub fn scale(&mut self, g: f32) {
        for c in &mut self.ch {
            for x in c.iter_mut() {
                *x *= g;
            }
        }
    }
    /// Linear gain ramp from `a` (first sample) to `b` (first sample of the next quantum).
    pub fn ramp(&mut self, a: f32, b: f32) {
        if a == b {
            if a != 1.0 {
                self.scale(a);
            }
            return;
        }
        let d = (b - a) / Q as f32;
        for c in &mut self.ch {
            for (i, x) in c.iter_mut().enumerate() {
                *x *= a + d * i as f32;
            }
        }
    }
    /// self = self * (1 - t) + o * t, with t ramping from `a` to `b`.
    pub fn crossfade(&mut self, o: &Block, a: f32, b: f32) {
        let d = (b - a) / Q as f32;
        for (c, o) in self.ch.iter_mut().zip(&o.ch) {
            for (i, (x, y)) in c.iter_mut().zip(o).enumerate() {
                let t = a + d * i as f32;
                *x += (*y - *x) * t;
            }
        }
    }
    pub fn peak(&self) -> [f32; CH] {
        std::array::from_fn(|c| self.ch[c].iter().fold(0.0f32, |m, x| m.max(x.abs())))
    }
    pub fn peak_max(&self) -> f32 {
        self.peak().iter().fold(0.0f32, |m, x| m.max(*x))
    }
    /// Sum of squares per channel.
    pub fn energy(&self) -> [f64; CH] {
        std::array::from_fn(|c| energy(&self.ch[c]))
    }
    pub fn is_zero(&self) -> bool {
        self.ch.iter().all(|c| c.iter().all(|x| *x == 0.0))
    }
    /// Replaces NaN/Inf (from broken sources) by silence so that one bad sample can never poison a filter state.
    pub fn sanitize(&mut self) {
        for c in &mut self.ch {
            for x in c.iter_mut() {
                if !x.is_finite() {
                    *x = 0.0;
                }
            }
        }
    }
    pub fn interleave(&self, out: &mut [f32]) {
        for (i, f) in out.as_chunks_mut::<CH>().0.iter_mut().enumerate().take(Q) {
            f[0] = self.ch[0][i];
            f[1] = self.ch[1][i];
        }
    }
}
/// Sum of squares in f64 (lane-summed so that it vectorizes deterministically).
pub fn energy(x: &[f32]) -> f64 {
    let mut a = [0.0f64; 4];
    let (it, rem) = x.as_chunks::<4>();
    let rem = rem.iter().map(|v| *v as f64 * *v as f64).sum::<f64>();
    for c in it {
        for (a, v) in a.iter_mut().zip(c) {
            *a += *v as f64 * *v as f64;
        }
    }
    a.iter().sum::<f64>() + rem
}
/// Dot product, 8 lanes.
#[inline(always)]
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut acc = [[0.0f32; 8]; 2];
    let ((ac, ar), (bc, br)) = (a.as_chunks::<16>(), b.as_chunks::<16>());
    for (x, y) in ac.iter().zip(bc) {
        for k in 0..8 {
            acc[0][k] = x[k].mul_add(y[k], acc[0][k]);
        }
        for k in 0..8 {
            acc[1][k] = x[k + 8].mul_add(y[k + 8], acc[1][k]);
        }
    }
    let mut s = 0.0f32;
    for k in 0..8 {
        s += acc[0][k] + acc[1][k];
    }
    for (x, y) in ar.iter().zip(br) {
        s = x.mul_add(*y, s);
    }
    s
}
