//! How the right eye of a stereo pair lies against the left one (vr-stereo). Two cameras of a rig, or two lenses of one, are never quite the same: the right
//! picture is turned a little, a little larger or smaller, a little higher or lower. Places where the same things are in both are found (corners of the left
//! one, followed into the right one); what lies across between them is depth, what lies up and down is the fault. A right picture that is turned by a
//! clockwise, s times as large and t lower has its place (x, y) (from the middle) of one of the left picture at height y = (cos(a) y' - sin(a) x' - cos(a) t) / s,
//! whatever its depth (that moved it across before it was turned): fitted by least squares, places that do not fit are left out.
use crate::geom::P2;
use crate::image::*;
use crate::klt::*;

/// The right eye against the left one.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Misalign {
    /// Pixels that it lies lower (of the middle of the frame).
    pub down: f64,
    /// Degrees that it is turned clockwise.
    pub roll: f64,
    /// How large it is against the left one (1: the same).
    pub scale: f64,
    /// How far its places lie to the right of those of the left one, pixels: the 5th percentile (nearest), the middle, the 95th (farthest).
    pub across: [f64; 3],
    /// What is left up and down of the places that fit, root mean square, pixels.
    pub rest: f64,
    /// Places that fit, of those that were found.
    pub points: (usize, usize),
}
/// Fewer places than this say nothing.
const FEWEST: usize = 12;
/// The shift of all of the right picture against the left one at a small size: where following begins.
fn shift(l: &Gray, r: &Gray) -> P2 {
    let (mut a, mut b) = (l.clone(), r.clone());
    let mut k = 1.0;
    while a.w > 320 && a.h > 32 {
        (a, b) = (a.half(), b.half());
        k *= 2.0;
    }
    let (w, h) = (a.w as i64, a.h as i64);
    let (rx, ry) = (w / 6, h / 12);
    let mut best = (f64::MAX, 0i64, 0i64);
    for dy in -ry..=ry {
        for dx in -rx..=rx {
            let (mut sum, mut n) = (0.0f64, 0u32);
            for y in (ry..h - ry).step_by(2) {
                for x in (rx..w - rx).step_by(2) {
                    sum += (a.at(x, y) - b.at(x + dx, y + dy)).abs() as f64;
                    n += 1
                }
            }
            let e = sum / n.max(1) as f64;
            if e < best.0 {
                best = (e, dx, dy)
            }
        }
    }
    [best.1 as f64 * k, best.2 as f64 * k]
}
/// Least squares of dy = t + p x + q y: (t, p, q).
fn fit(v: &[(f64, f64, f64)]) -> Option<[f64; 3]> {
    let mut m = [[0.0f64; 4]; 3];
    for &(x, y, d) in v {
        let r = [1.0, x, y];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += r[i] * r[j]
            }
            m[i][3] += r[i] * d
        }
    }
    // Gauss-Jordan with pivots
    for c in 0..3 {
        let p = (c..3).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs()))?;
        m.swap(c, p);
        if m[c][c].abs() < 1e-12 {
            return None;
        }
        for r in 0..3 {
            if r != c {
                let f = m[r][c] / m[c][c];
                for k in c..4 {
                    m[r][k] -= f * m[c][k]
                }
            }
        }
    }
    Some([m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]])
}
fn percentile(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}
/// The right picture against the left one, both of the same size. Err: too little in them that can be followed (a plain wall, one of them black).
pub fn misalign(l: &Gray, r: &Gray) -> Result<Misalign, String> {
    if (l.w, l.h) != (r.w, r.h) || l.w < 64 || l.h < 64 {
        return Err(format!("both eyes are pictures of the same size, at least 64 pixels: {}×{} and {}×{}", l.w, l.h, r.w, r.h));
    }
    let start = shift(l, r);
    let (a, b) = (Pyramid::build(l.clone(), 6), Pyramid::build(r.clone(), 6));
    let o = CornerOptions { max: 600, spacing: 12.0, cell: (l.w.max(l.h) as f64 / 12.0).max(32.0), ..Default::default() };
    let found = corners(l, [0.0, 0.0, l.w as f64, l.h as f64], |_| true, &o);
    let klt = Klt { r: 9, top: 3, bottom: 0, interp: Interp::Fine };
    let (mut s, mut buf) = (Scratch::default(), vec![]);
    let (cx, cy) = (l.w as f64 * 0.5, l.h as f64 * 0.5);
    let mut v: Vec<(f64, f64, f64, f64)> = vec![];
    for c in &found {
        let guess = [c.p[0] + start[0], c.p[1] + start[1]];
        if let Some(h) = klt.track_checked(&a, &b, c.p, guess, 0.05, &mut s, &mut buf).filter(|h| h.ncc > 0.9) {
            // the place in the right picture, and how much lower the left one is than it
            v.push((h.p[0] - cx, h.p[1] - cy, h.p[0] - c.p[0], c.p[1] - h.p[1]))
        }
    }
    let all = v.len();
    if all < FEWEST {
        return Err(format!("{all} places were found in both eyes, {FEWEST} are needed: the picture has too little that can be followed"));
    }
    let mut keep: Vec<bool> = vec![true; all];
    let mut f = [0.0; 3];
    for _ in 0..4 {
        let used: Vec<(f64, f64, f64)> = v.iter().zip(&keep).filter(|x| *x.1).map(|(p, _)| (p.0, p.1, p.3)).collect();
        if used.len() < FEWEST {
            return Err(format!("{} of {all} places agree on how the eyes lie: too few", used.len()));
        }
        f = fit(&used).ok_or("the places lie on one line")?;
        let off: Vec<f64> = v.iter().map(|p| p.3 - (f[0] + f[1] * p.0 + f[2] * p.1)).collect();
        let rms = (off.iter().zip(&keep).filter(|x| *x.1).map(|x| x.0 * x.0).sum::<f64>() / used.len() as f64).sqrt();
        keep = off.iter().map(|d| d.abs() <= (3.0 * rms).max(0.05)).collect();
    }
    let used: Vec<&(f64, f64, f64, f64)> = v.iter().zip(&keep).filter(|x| *x.1).map(|x| x.0).collect();
    let rest = (used.iter().map(|p| (p.3 - (f[0] + f[1] * p.0 + f[2] * p.1)).powi(2)).sum::<f64>() / used.len().max(1) as f64).sqrt();
    let mut across: Vec<f64> = used.iter().map(|p| p.2).collect();
    let across = [percentile(&mut across, 0.05), percentile(&mut across, 0.5), percentile(&mut across, 0.95)];
    // y = p x' + q y' + r: p = -sin(a) / s, q = cos(a) / s, r = -q t
    let (p, q) = (f[1], 1.0 + f[2]);
    Ok(Misalign { down: -f[0] / q, roll: (-p).atan2(q).to_degrees(), scale: 1.0 / p.hypot(q), across, rest, points: (used.len(), all) })
}
impl Misalign {
    /// What brings the right eye onto the left one, as the parameters of a clip have it (`align_vertical`, `align_roll`, `align_zoom`): % of the height it
    /// is moved up, degrees it is turned clockwise, % it is made larger; of a frame `h` pixels high.
    pub fn correction(&self, h: f64) -> [f64; 3] {
        let k = 1.0 / self.scale;
        [k * self.roll.to_radians().cos() * self.down / h * 100.0, -self.roll, (k - 1.0) * 100.0]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Dots of a chart at many depths, the right eye turned, larger and lower.
    fn chart(w: usize, h: usize, right: Option<(f64, f64, f64)>) -> Gray {
        let dots: Vec<(f64, f64, f64)> = (0..13).flat_map(|i| (0..7).map(move |j| (i as f64 / 12.0 - 0.5, j as f64 / 6.0 - 0.5, ((i * 7 + j * 3) % 5) as f64 * 3.0))).collect();
        Gray::from_fn(w, h, |x, y| {
            let (mut x, mut y) = (x - w as f64 * 0.5, y - h as f64 * 0.5);
            if let Some((down, roll, scale)) = right {
                // back from the right picture into the left one
                let (yy, (s, c)) = (y - down, (-roll).to_radians().sin_cos());
                (x, y) = ((c * x - s * yy) / scale, (s * x + c * yy) / scale);
            }
            let mut v = 0.15;
            for (i, (dx, dy, depth)) in dots.iter().enumerate() {
                let shift = if right.is_some() { -depth } else { 0.0 };
                let (px, py) = (dx * w as f64 * 0.9 + shift, dy * h as f64 * 0.85);
                let d = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                let r = 6.0 + (i % 3) as f64 * 2.0;
                v += 0.7 * (r + 0.5 - d).clamp(0.0, 1.0) * if i % 2 == 0 { 1.0 } else { 0.6 }
            }
            v
        })
    }
    #[test]
    fn a_turned_larger_lower_right_eye_is_measured() {
        let (w, h) = (960, 540);
        let l = chart(w, h, None);
        let r = chart(w, h, Some((4.0, 0.6, 1.008)));
        let m = misalign(&l, &r).unwrap();
        assert!((m.down - 4.0).abs() < 0.05 && (m.roll - 0.6).abs() < 0.01 && (m.scale - 1.008).abs() < 2e-4, "{m:?}");
        // the depths of the chart: 0 to 12 pixels to the left
        assert!(m.across[0] < -10.0 && m.across[2] > -1.0 && m.rest < 0.1, "{m:?}");
        let same = misalign(&l, &l).unwrap();
        assert!(same.down.abs() < 0.01 && same.roll.abs() < 0.001 && (same.scale - 1.0).abs() < 1e-5, "{same:?}");
        assert!(misalign(&Gray::from_fn(w, h, |_, _| 0.3), &r).is_err());
    }
}
