//! Dominant colors of a picture.
use crate::fit::Rng;
use crate::frames::Pixels;
use crate::stats::{from_oklab, oklab};
use pn_color::Transfer;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swatch {
    /// sRGB, 0..1.
    pub rgb: [f32; 3],
    /// Share of the picture.
    pub share: f32,
}
impl Swatch {
    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", byte(self.rgb[0]), byte(self.rgb[1]), byte(self.rgb[2]))
    }
}
fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}
fn d2(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    // lightness differences are less of a "different color" than hue differences
    0.5 * (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) * 2.0 + (a[2] - b[2]).powi(2) * 2.0
}
/// At most `n` clearly different colors of sRGB-encoded pixels (a display view), largest first.
pub fn dominant(p: &Pixels, n: usize) -> Vec<Swatch> {
    let srgb = Transfer::Srgb;
    let step = (p.px.len() / 12_000).max(1);
    let pts: Vec<[f64; 3]> = p.px.iter().step_by(step).map(|c| oklab(c.map(|v| srgb.decode(v.clamp(0.0, 1.0) as f64)))).collect();
    if pts.is_empty() || n == 0 {
        return vec![];
    }
    // more clusters than asked for, joined afterwards: small but striking colors survive that way
    let k = (n * 2).clamp(4, 24);
    let mut rng = Rng::new(17);
    let mut c: Vec<[f64; 3]> = vec![pts[pts.len() / 2]];
    while c.len() < k {
        let d: Vec<f64> = pts.iter().map(|q| c.iter().map(|m| d2(q, m)).fold(f64::MAX, f64::min)).collect();
        let total: f64 = d.iter().sum();
        if total < 1e-9 {
            break;
        }
        let mut t = rng.unit() * total;
        let i = d
            .iter()
            .position(|v| {
                t -= v;
                t <= 0.0
            })
            .unwrap_or(d.len() - 1);
        c.push(pts[i]);
    }
    let mut count = vec![0usize; c.len()];
    for _ in 0..24 {
        let mut sum = vec![[0.0; 3]; c.len()];
        count = vec![0; c.len()];
        for q in &pts {
            let i = (0..c.len()).min_by(|a, b| d2(q, &c[*a]).total_cmp(&d2(q, &c[*b]))).unwrap_or(0);
            (0..3).for_each(|k| sum[i][k] += q[k]);
            count[i] += 1;
        }
        let mut moved = 0.0f64;
        for i in 0..c.len() {
            if count[i] > 0 {
                let m = sum[i].map(|v| v / count[i] as f64);
                moved = moved.max(d2(&m, &c[i]));
                c[i] = m;
            }
        }
        if moved < 1e-8 {
            break;
        }
    }
    let mut v: Vec<([f64; 3], f64)> = c.into_iter().zip(count).filter(|x| x.1 > 0).map(|(c, n)| (c, n as f64 / pts.len() as f64)).collect();
    // join what looks alike, then the closest pairs until few enough are left
    loop {
        let mut best: Option<(f64, usize, usize)> = None;
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                let d = d2(&v[i].0, &v[j].0);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, i, j));
                }
            }
        }
        let Some((d, i, j)) = best.filter(|b| b.0 < 0.0032 || v.len() > n) else { break };
        let _ = d;
        let (a, b) = (v[i], v.remove(j));
        let w = a.1 + b.1;
        v[i] = (std::array::from_fn(|k| (a.0[k] * a.1 + b.0[k] * b.1) / w), w);
    }
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.into_iter()
        .map(|(c, share)| Swatch { rgb: from_oklab(c).map(|v| srgb.encode(v.clamp(0.0, 1.0)) as f32), share: share as f32 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_colors_and_their_shares() {
        let set = [([0.85, 0.15, 0.12], 0.5), ([0.1, 0.2, 0.6], 0.3), ([0.92, 0.9, 0.86], 0.15), ([0.95, 0.8, 0.1], 0.05)];
        let (w, h) = (200u32, 100u32);
        let px = (0..w * h)
            .map(|i| {
                let x = (i % w) as f32 / w as f32;
                let mut t = 0.0;
                let c = set
                    .iter()
                    .find(|s| {
                        t += s.1;
                        x < t
                    })
                    .unwrap_or(&set[3])
                    .0;
                let n = ((i as f32 * 12.9898).sin() * 43758.5453).fract() * 0.03 - 0.015;
                c.map(|v: f32| (v + n).clamp(0.0, 1.0))
            })
            .collect();
        let p = Pixels { w, h, px };
        let v = dominant(&p, 5);
        assert_eq!(v.len(), 4, "{v:?}");
        for (s, (c, share)) in v.iter().zip(set) {
            assert!((0..3).all(|k| (s.rgb[k] - c[k]).abs() < 0.03) && (s.share - share).abs() < 0.02, "{s:?} {c:?}");
        }
        assert_eq!(dominant(&p, 5), v, "deterministic");
        assert_eq!(dominant(&p, 2).len(), 2);
        assert!(v[0].hex().starts_with('#') && v[0].hex().len() == 7);
        assert!(dominant(&Pixels::default(), 5).is_empty());
    }
}
