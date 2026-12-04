//! Pixels of a sensor that are always wrong: brighter or darker than everything beside them, in every frame, whatever is seen there.
use crate::frames::Pixels;

/// What was seen so far, pixel by pixel: in how many frames each stood out, and by how much at least.
pub struct Defects {
    w: u32,
    h: u32,
    n: u32,
    /// Frames in which it stood out above, below.
    up: Vec<[u8; 2]>,
    least: Vec<f32>,
}
impl Defects {
    pub fn new(w: u32, h: u32) -> Defects {
        let n = (w * h) as usize;
        Defects { w, h, n: 0, up: vec![[0; 2]; n], least: vec![f32::MAX; n] }
    }
    pub fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }
    pub fn add(&mut self, p: &Pixels) {
        if (p.w, p.h) != (self.w, self.h) || self.n == 255 {
            return;
        }
        self.n += 1;
        let (w, h) = (self.w as i64, self.h as i64);
        // (two pixels that lie beside each other may both be wrong: the ring around is two away)
        const RING: [(i64, i64); 16] = [(-2, -2), (-1, -2), (0, -2), (1, -2), (2, -2), (2, -1), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (-1, 2), (-2, 2), (-2, 1), (-2, 0), (-2, -1)];
        for y in 2..h - 2 {
            for x in 2..w - 2 {
                let i = (y * w + x) as usize;
                let c = p.px[i];
                let mut off = [0f32; 2];
                for k in 0..3 {
                    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                    for (dx, dy) in RING {
                        let v = p.px[((y + dy) * w + x + dx) as usize][k];
                        lo = lo.min(v);
                        hi = hi.max(v)
                    }
                    // further beyond everything beside it than that is uneven
                    let more = (hi - lo) * 0.75 + 0.04;
                    off[0] = off[0].max(c[k] - hi - more);
                    off[1] = off[1].max(lo - c[k] - more)
                }
                let s = &mut self.up[i];
                for k in 0..2 {
                    if off[k] > 0.0 {
                        s[k] += 1
                    }
                }
                self.least[i] = self.least[i].min(off[0].max(off[1]))
            }
        }
    }
    /// Those that stood out in nearly every frame, at most so many, the plainest first.
    pub fn found(&self, most: usize) -> Vec<(u32, u32)> {
        let enough = (self.n as f32 * 0.8).ceil() as u8;
        if self.n < 3 {
            return vec![];
        }
        let mut v: Vec<usize> = (0..self.up.len()).filter(|i| self.up[*i][0] >= enough || self.up[*i][1] >= enough).collect();
        v.sort_by(|a, b| self.least[*b].total_cmp(&self.least[*a]).then(a.cmp(b)));
        v.truncate(most);
        v.sort_unstable();
        v.into_iter().map(|i| (i as u32 % self.w, i as u32 / self.w)).collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_always_wrong_is_found_and_nothing_else() {
        let (w, h) = (160u32, 90u32);
        let dead = [(30u32, 20u32, 1.0f32), (31, 20, 1.0), (100, 60, 0.0), (140, 80, 0.95)];
        let hash = |x: u32, y: u32, s: u32| { let mut v = x.wrapping_mul(0x9E3779B1) ^ y.wrapping_mul(0x85EBCA77) ^ s.wrapping_mul(0xC2B2AE3D); v ^= v >> 15; v = v.wrapping_mul(0x2C1B3C6D); v ^= v >> 12; (v & 0xffff) as f32 / 65535.0 };
        let mut d = Defects::new(w, h);
        for t in 0..8u32 {
            let mut px: Vec<[f32; 3]> = (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    // a texture that moves, a star that does not stay, noise
                    let g = 0.3 + 0.2 * ((x + 7 * t) as f32 * 0.31).sin() * (y as f32 * 0.23).cos() + 0.02 * hash(x, y, t);
                    if (x, y) == (50 + 3 * t, 40) { [0.95; 3] } else { [g, g * 0.9, g * 0.8] }
                })
                .collect();
            dead.iter().for_each(|(x, y, v)| px[(y * w + x) as usize] = [*v; 3]);
            d.add(&Pixels { w, h, px })
        }
        assert_eq!(d.found(64), vec![(30, 20), (31, 20), (100, 60), (140, 80)]);
    }
}
