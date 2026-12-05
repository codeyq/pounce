//! Pictures made for the tests: gradients, rings, edges and noise of a fixed seed, at any depth.
#![allow(dead_code)]
pub struct Made {
    pub width: u32,
    pub height: u32,
    pub planes: Vec<(Vec<i32>, u8, u8, u8, bool)>,
}
impl Made {
    pub fn picture(&self) -> pn_j2k::Picture<'_> {
        pn_j2k::Picture {
            width: self.width,
            height: self.height,
            planes: self.planes.iter().map(|p| pn_j2k::Plane { data: &p.0, dx: p.1, dy: p.2, bits: p.3, signed: p.4 }).collect(),
        }
    }
    pub fn wants(&self) -> Vec<super::common::Want> {
        self.planes
            .iter()
            .map(|p| super::common::Want {
                w: self.width.div_ceil(p.1 as u32) as usize,
                h: self.height.div_ceil(p.2 as u32) as usize,
                bits: p.3,
                signed: p.4,
                dx: p.1,
                dy: p.2,
            })
            .collect()
    }
    pub fn components(&self) -> Vec<Vec<i32>> {
        self.planes.iter().map(|p| p.0.clone()).collect()
    }
}
/// `n` components of `bits` bits, the 2nd and 3rd sampled every (dx, dy).
pub fn make(w: u32, h: u32, n: usize, bits: u8, signed: bool, sub: (u8, u8), seed: u64) -> Made {
    let mut s = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut rnd = move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) as f64) / (1u64 << 31) as f64
    };
    let max = ((1u64 << bits) - 1) as f64;
    let mut planes = vec![];
    for c in 0..n {
        let (dx, dy) = if c == 1 || c == 2 { sub } else { (1, 1) };
        let (cw, ch) = (w.div_ceil(dx as u32), h.div_ceil(dy as u32));
        let mut v = Vec::with_capacity((cw * ch) as usize);
        for y in 0..ch {
            for x in 0..cw {
                let (fx, fy) = ((x * dx as u32) as f64 / w as f64, (y * dy as u32) as f64 / h as f64);
                let r = ((fx - 0.5).powi(2) + (fy - 0.4).powi(2)).sqrt();
                let mut t = 0.45 + 0.3 * (fx - fy) * (1.0 + c as f64 * 0.2) + 0.15 * (r * 40.0 + c as f64).sin();
                if (fx * 7.0).fract() < 0.1 && fy > 0.6 {
                    t = 0.95 - c as f64 * 0.1;
                }
                if fy > 0.8 {
                    t += (rnd() - 0.5) * 0.2;
                }
                let u = (t.clamp(0.0, 1.0) * max).round() as i64;
                v.push(if signed { (u - (1i64 << (bits - 1))) as i32 } else { u as i32 });
            }
        }
        planes.push((v, dx, dy, bits, signed));
    }
    Made { width: w, height: h, planes }
}
/// PSNR of two sets of components, against the peak of `bits` bits.
pub fn psnr(a: &[Vec<i32>], b: &[Vec<i32>], bits: u8) -> f64 {
    let (mut se, mut n) = (0f64, 0usize);
    for (x, y) in a.iter().zip(b) {
        for (p, q) in x.iter().zip(y) {
            se += ((*p - *q) as f64).powi(2);
            n += 1;
        }
    }
    let peak = ((1u64 << bits) - 1) as f64;
    if se == 0.0 { f64::INFINITY } else { 10.0 * (peak * peak / (se / n as f64)).log10() }
}
