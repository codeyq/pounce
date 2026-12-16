//! The distortion of a lens, from the edges of one picture: what is straight in the world is straight in a picture without one.
//!
//! The model is that of the renderer (`distort` and `distort_edge` of a clip): `Model`.
use crate::geom::P2;
use crate::image::Gray;

/// What was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    /// The parameters `distort` and `distort_edge` (-1 to 1) that make lines straight.
    pub distort: f64,
    pub edge: f64,
    /// How many edges agree, and what they are together as long as: shares of the diagonal.
    pub lines: usize,
    pub length: f64,
    /// How far those edges bend, as a share of the height of the picture: the mean of what each would be as long as the picture is wide (the bend of an arc
    /// grows with the square of its length); as they are, and corrected.
    pub before: f64,
    pub after: f64,
}
/// `distort` for a coefficient of the model and back: positive ones count half.
pub fn param(k: f64) -> f64 {
    if k > 0.0 { k * 2.0 } else { k }
}
pub fn coefficient(distort: f64) -> f64 {
    if distort > 0.0 { distort * 0.5 } else { distort }
}
/// What the renderer does about a lens (`layer.metal`, `layer_point`, mirrors it): a place p of the corrected picture, counted from the middle with r = 1 at
/// the corners, shows what lies at p (1 / (1 - k1 r²) + k2 r⁴) of the recorded one.
///
/// These are the radial terms of the model of Brown and Conrady: A. E. Conrady, "Decentred lens-systems", Monthly Notices of the Royal Astronomical
/// Society 79 (1919) 384-390; D. C. Brown, "Decentering distortion of lenses", Photogrammetric Engineering 32 (1966) 444-462. Written from the place
/// without distortion to the distorted one, x_d = x_u (1 + K1 r² + K2 r⁴ + K3 r⁶ + …) with r of x_u, as Heikkilä and Silvén ("A four-step camera
/// calibration procedure with implicit image correction", CVPR 1997) and OpenCV's calib3d write it. `distort` is the series of one coefficient,
/// K1 r² + K1² r⁴ + K1³ r⁶ + … = 1 / (1 - K1 r²) - 1, as projects have always had it (positive ones count half); `distort_edge` adds K2 r⁴, K2 half of
/// it. A wave ("moustache": barrel in the middle, less or pincushion at the corners) has the two of opposite signs.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub k1: f64,
    pub k2: f64,
}
impl Model {
    /// Of the parameters `distort` and `distort_edge` of a clip.
    pub fn of(distort: f64, edge: f64) -> Model {
        Model { k1: coefficient(distort), k2: edge * 0.5 }
    }
    /// What a clip does about its lens at a time of its own.
    pub fn of_clip(c: &pn_model::Clip, t: pn_base::Time) -> Model {
        use pn_model::schemas::{self, cv};
        let s = schemas::clip_video();
        Model::of(c.video.f(s, cv::DISTORT, t) as f64, c.video.f(s, cv::DISTORT_EDGE, t) as f64)
    }
    pub fn is_none(&self) -> bool {
        self.k1 == 0.0 && self.k2 == 0.0
    }
    /// How many times as far from the middle the recorded place lies as the corrected one, at r² of that. (`layer.metal` keeps 1 - k1 r² from 0.02
    /// up: so far out lies nothing of a picture.)
    pub fn factor(&self, r2: f64) -> f64 {
        1.0 / (1.0 - self.k1 * r2).max(0.02) + self.k2 * r2 * r2
    }
    /// The place of the recorded picture that a place of the corrected one shows.
    pub fn recorded(&self, p: P2) -> P2 {
        let f = self.factor(p[0] * p[0] + p[1] * p[1]);
        [p[0] * f, p[1] * f]
    }
    /// Where a place of the recorded picture lies in the corrected one. None: no place shows it (the lens draws the picture out without end before it).
    pub fn corrected(&self, p: P2) -> Option<P2> {
        let to = p[0].hypot(p[1]);
        if to < 1e-12 || self.is_none() {
            return Some(p);
        }
        // one term: r / (1 - k1 r²) = to has r = 2 to / (1 + √(1 + 4 k1 to²))
        let d = 1.0 + 4.0 * self.k1 * to * to;
        let mut r = if d >= 0.0 { 2.0 * to / (1.0 + d.sqrt()) } else if self.k2 == 0.0 { return None } else { to };
        if self.k2 != 0.0 {
            // the second from there, by Newton: (r f(r²))' = 1 / q + 2 k1 r² / q² + 5 k2 r⁴, q = 1 - k1 r²
            for _ in 0..30 {
                let r2 = r * r;
                let q = (1.0 - self.k1 * r2).max(0.02);
                let slope = 1.0 / q + if q > 0.02 { 2.0 * self.k1 * r2 / (q * q) } else { 0.0 } + 5.0 * self.k2 * r2 * r2;
                if slope <= 1e-9 {
                    return None;
                }
                let step = (r * self.factor(r2) - to) / slope;
                r = (r - step).max(0.0);
                if step.abs() < 1e-13 {
                    break;
                }
            }
            if (r * self.factor(r * r) - to).abs() > 1e-9 {
                return None;
            }
        }
        Some([p[0] * r / to, p[1] * r / to])
    }
}
/// Edges as chains of places, in pixels.
fn chains(g: &Gray) -> Vec<Vec<P2>> {
    let (w, h) = (g.w as i64, g.h as i64);
    // smoothed a little, then differences
    let soft = |x: i64, y: i64| -> f32 {
        let b = [1.0f32, 2.0, 1.0];
        let mut s = 0.0;
        for j in -1..=1 {
            for i in -1..=1 {
                s += g.at(x + i, y + j) * b[(i + 1) as usize] * b[(j + 1) as usize]
            }
        }
        s / 16.0
    };
    let pic: Vec<f32> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| soft(x, y)).collect();
    let at = |x: i64, y: i64| pic[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    let grad = |x: i64, y: i64| [(at(x + 1, y) - at(x - 1, y)) * 0.5, (at(x, y + 1) - at(x, y - 1)) * 0.5];
    let mag: Vec<f32> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| { let d = grad(x, y); d[0].hypot(d[1]) }).collect();
    let m = |x: i64, y: i64| mag[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    // what is an edge here: well over what the picture has everywhere
    let mut all: Vec<f32> = mag.iter().copied().step_by(7).collect();
    all.sort_by(f32::total_cmp);
    let least = (all[all.len() * 7 / 10] * 2.0).max(0.012);
    // the top of the ridge, between pixels
    let mut top: Vec<Option<(P2, [f64; 2])>> = vec![None; (w * h) as usize];
    for y in 2..h - 2 {
        for x in 2..w - 2 {
            let v = m(x, y);
            if v < least {
                continue;
            }
            let d = grad(x, y);
            let (n, across) = ([d[0] / v, d[1] / v], d[0].abs() >= d[1].abs());
            let (a, b) = if across { (m(x - 1, y), m(x + 1, y)) } else { (m(x, y - 1), m(x, y + 1)) };
            if v < a || v <= b {
                continue;
            }
            let off = (0.5 * (a - b) / (a - 2.0 * v + b).min(-1e-9)).clamp(-0.5, 0.5) as f64;
            let p = if across { [x as f64 + 0.5 + off, y as f64 + 0.5] } else { [x as f64 + 0.5, y as f64 + 0.5 + off] };
            top[(y * w + x) as usize] = Some((p, [n[0] as f64, n[1] as f64]));
        }
    }
    let mut used = vec![false; (w * h) as usize];
    let mut out = vec![];
    let follow = |from: i64, way: f64, used: &mut Vec<bool>| -> Vec<P2> {
        let mut v = vec![];
        let mut i = from;
        let mut last: Option<[f64; 2]> = None;
        while let Some((p, n)) = top[i as usize] {
            let (x, y) = (i % w, i / w);
            // along the edge, the light on the same side all the way
            let t = [-n[1] * way, n[0] * way];
            let go = last.unwrap_or(t);
            let mut best: Option<(f64, i64, [f64; 2])> = None;
            for dy in -2..=2i64 {
                for dx in -2..=2i64 {
                    let (qx, qy) = (x + dx, y + dy);
                    if (dx, dy) == (0, 0) || qx < 2 || qy < 2 || qx >= w - 2 || qy >= h - 2 {
                        continue;
                    }
                    let j = qy * w + qx;
                    let Some((q, m)) = top[j as usize].filter(|_| !used[j as usize]) else { continue };
                    let e = [q[0] - p[0], q[1] - p[1]];
                    let l = e[0].hypot(e[1]).max(1e-9);
                    let (ahead, alike) = ((e[0] * go[0] + e[1] * go[1]) / l, m[0] * n[0] + m[1] * n[1]);
                    if ahead < 0.9 || alike < 0.95 {
                        continue;
                    }
                    let cost = l + (1.0 - ahead) * 4.0;
                    if best.is_none_or(|b| cost < b.0) {
                        best = Some((cost, j, e.map(|x| x / l)))
                    }
                }
            }
            let Some((_, j, e)) = best else { break };
            // the direction follows slowly: a corner is the end
            let d = last.unwrap_or(e);
            let mixed = [d[0] * 0.8 + e[0] * 0.2, d[1] * 0.8 + e[1] * 0.2];
            let l = mixed[0].hypot(mixed[1]).max(1e-9);
            last = Some(mixed.map(|x| x / l));
            used[j as usize] = true;
            v.extend(top[j as usize].map(|x| x.0));
            i = j;
        }
        v
    };
    let mut order: Vec<i64> = (0..w * h).filter(|i| top[*i as usize].is_some()).collect();
    order.sort_by(|a, b| mag[*b as usize].total_cmp(&mag[*a as usize]).then(a.cmp(b)));
    for i in order {
        if used[i as usize] {
            continue;
        }
        used[i as usize] = true;
        let mut back = follow(i, -1.0, &mut used);
        back.reverse();
        back.extend(top[i as usize].map(|x| x.0));
        back.extend(follow(i, 1.0, &mut used));
        out.push(back);
    }
    out
}
/// How far points lie from their best line: the root of the mean square.
fn bend(v: &[P2]) -> f64 {
    let n = v.len() as f64;
    let (mx, my) = (v.iter().map(|p| p[0]).sum::<f64>() / n, v.iter().map(|p| p[1]).sum::<f64>() / n);
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for p in v {
        let (x, y) = (p[0] - mx, p[1] - my);
        (a, b, c) = (a + x * x, b + x * y, c + y * y);
    }
    (((a + c) / 2.0 - (((a - c) / 2.0).powi(2) + b * b).sqrt()) / n).max(0.0).sqrt()
}
/// None: no edges long enough to say anything, or what they say is no lens (few agree).
pub fn find(g: &Gray) -> Option<Lens> {
    let (w, h) = (g.w as f64, g.h as f64);
    if g.w < 160 || g.h < 90 {
        return None;
    }
    let half = w.hypot(h) / 2.0;
    let to = |p: &P2| [(p[0] - w / 2.0) / half, (p[1] - h / 2.0) / half];
    // places from the middle, 1 at the corners; enough of each
    let mut all: Vec<Vec<P2>> = vec![];
    for c in chains(g) {
        let v: Vec<P2> = c.iter().map(to).collect();
        let (a, b) = (v[0], v[v.len() - 1]);
        let long = (a[0] - b[0]).hypot(a[1] - b[1]);
        // a line through the middle stays one whatever the lens does
        let off = ((b[0] - a[0]) * a[1] - (b[1] - a[1]) * a[0]).abs() / long.max(1e-9);
        if long > 0.16 && off > 0.1 {
            all.push(v)
        }
    }
    if all.len() < 4 {
        return None;
    }
    let long = |v: &[P2]| (v[0][0] - v[v.len() - 1][0]).hypot(v[0][1] - v[v.len() - 1][1]);
    // what is round in the world bends more than any lens that leaves it so: beyond this an edge has no say
    let cost_of = |of: &[Vec<P2>], m: Model| -> f64 {
        of.iter()
            .map(|v| {
                let Some(u) = v.iter().map(|p| m.corrected(*p)).collect::<Option<Vec<P2>>>() else { return long(v) };
                let e = bend(&u) / long(&u).max(1e-9) / 0.004;
                long(v) * e * e / (1.0 + e * e)
            })
            .sum::<f64>()
    };
    // the first term alone, as a lens of one has it
    let cost = |k: f64| cost_of(&all, Model { k1: k, k2: 0.0 });
    let range = [-1.0, 0.5];
    let mut best = (f64::MAX, 0.0);
    for i in 0..=150 {
        let k = range[0] + (range[1] - range[0]) * i as f64 / 150.0;
        let c = cost(k);
        if c < best.0 {
            best = (c, k)
        }
    }
    let (mut a, mut b) = (best.1 - 0.01, best.1 + 0.01);
    for _ in 0..40 {
        let (p, q) = (a + (b - a) * 0.382, a + (b - a) * 0.618);
        if cost(p) < cost(q) { b = q } else { a = p }
    }
    let mut m = Model { k1: ((a + b) / 2.0).clamp(range[0], range[1]), k2: 0.0 };
    // then both (a wave): on fewer places of each edge (the bend of 48 of them is that of all), a grid about the first, then ever finer steps
    let few: Vec<Vec<P2>> = all
        .iter()
        .map(|v| {
            let step = v.len().div_ceil(48);
            (0..v.len()).step_by(step).chain([v.len() - 1]).map(|i| v[i]).collect::<Vec<P2>>()
        })
        .collect();
    let one = cost_of(&few, m);
    let mut two = (one, m);
    let (k1s, k2s) = ([(m.k1 - 0.4).max(range[0]), (m.k1 + 0.4).min(range[1])], [-0.4, 0.4]);
    for i in 0..=20 {
        for j in 0..=20 {
            let t = Model { k1: k1s[0] + (k1s[1] - k1s[0]) * i as f64 / 20.0, k2: k2s[0] + (k2s[1] - k2s[0]) * j as f64 / 20.0 };
            let c = cost_of(&few, t);
            if c < two.0 {
                two = (c, t)
            }
        }
    }
    let mut step = 0.02;
    while step > 2e-5 {
        let at = two.1;
        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0)] {
            let t = Model { k1: (at.k1 + x * step).clamp(range[0], range[1]), k2: (at.k2 + y * step).clamp(k2s[0], k2s[1]) };
            let c = cost_of(&few, t);
            if c < two.0 {
                two = (c, t)
            }
        }
        if two.1 == at {
            step *= 0.5
        }
    }
    // a second term only where it makes edges straighter that one leaves bent: not for what noise says
    if two.0 < one * 0.8 {
        m = two.1
    }
    // those that are straight now
    let fit: Vec<(f64, f64, f64)> = all
        .iter()
        .filter_map(|v| {
            let u: Vec<P2> = v.iter().map(|p| m.corrected(*p)).collect::<Option<_>>()?;
            // of a line as long as the picture is wide
            let wide = (w / half / long(v)).powi(2);
            Some((long(v), bend(v) * wide, bend(&u) * wide))
        })
        .filter(|x| x.2 / (w / half / x.0).powi(2) / x.0 < 0.004)
        .collect();
    let length: f64 = fit.iter().map(|x| x.0).sum();
    let total: f64 = all.iter().map(|v| long(v)).sum();
    if fit.len() < 4 || length < 1.0 || length < total * 0.4 {
        return None;
    }
    let share = half / h;
    let mean = |f: &dyn Fn(&(f64, f64, f64)) -> f64| fit.iter().map(|x| f(x) * x.0).sum::<f64>() / length * share;
    Some(Lens { distort: param(m.k1).clamp(-1.0, 1.0), edge: (m.k2 * 2.0).clamp(-1.0, 1.0), lines: fit.len(), length: length / 2.0, before: mean(&|x| x.1), after: mean(&|x| x.2) })
}
/// Edges that are straight and at least so long (a share of the diagonal), in pixels.
pub fn lines(g: &Gray, least: f64) -> Vec<[P2; 2]> {
    let diagonal = (g.w as f64).hypot(g.h as f64);
    chains(g)
        .into_iter()
        .filter_map(|c| {
            let (a, b) = (*c.first()?, *c.last()?);
            let long = (a[0] - b[0]).hypot(a[1] - b[1]);
            (long > least * diagonal && bend(&c) < 0.006 * long).then_some([a, b])
        })
        .collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    /// A grid as a lens of the model `m` records it, with texture and noise over it.
    fn grid(w: usize, h: usize, m: Model, noise: f64) -> Gray {
        let half = (w as f64).hypot(h as f64) / 2.0;
        Gray::from_fn(w, h, |x, y| {
            let p = m.corrected([(x - w as f64 / 2.0) / half, (y - h as f64 / 2.0) / half]).unwrap_or([9.0, 9.0]);
            let cell = 0.23;
            let d = |v: f64| { let f = (v / cell + 0.3).rem_euclid(1.0); (f.min(1.0 - f)) * cell * half };
            let line = (2.2 - d(p[0]).min(d(p[1]))).clamp(0.0, 1.0);
            let n = ((x * 12.9898 + y * 78.233).sin() * 43758.5453).rem_euclid(1.0) - 0.5;
            0.8 - 0.6 * line + n * noise
        })
    }
    #[test]
    fn the_distortion_of_a_grid_is_found() {
        for k in [-0.45, -0.2, -0.08, 0.0, 0.06, 0.15, 0.3] {
            for noise in [0.0, 0.06] {
                let l = find(&grid(960, 540, Model { k1: k, k2: 0.0 }, noise)).unwrap_or_else(|| panic!("nothing at {k} {noise}"));
                // (a lens of one term has no second)
                assert!((coefficient(l.distort) - k).abs() < 0.012 && l.edge == 0.0, "{k} {noise}: {l:?}");
                assert!(l.after < 0.02 && l.after <= l.before + 1e-3 && l.lines >= 6 && (k.abs() < 0.1 || l.before > 2.0 * l.after), "{k}: {l:?}");
            }
        }
    }
    /// Barrel in the middle and less or pincushion at the corners, and the other way round: both terms.
    #[test]
    fn both_terms_of_a_wave_are_found() {
        for (k1, k2) in [(-0.1, 0.07), (-0.2, 0.16), (-0.12, 0.05), (0.06, -0.08), (0.1, -0.15)] {
            for noise in [0.0, 0.06] {
                let l = find(&grid(960, 540, Model { k1, k2 }, noise)).unwrap_or_else(|| panic!("nothing at {k1} {k2} {noise}"));
                assert!((coefficient(l.distort) - k1).abs() < 0.015 && (l.edge * 0.5 - k2).abs() < 0.015, "{k1} {k2} {noise}: {l:?}");
                assert!(l.after < 0.02 && l.after < l.before && l.lines >= 6, "{k1} {k2}: {l:?}");
            }
        }
    }
    #[test]
    fn what_is_round_or_empty_says_nothing() {
        assert_eq!(find(&Gray::from_fn(960, 540, |_, _| 0.5)), None);
        // discs alone
        let discs = Gray::from_fn(960, 540, |x, y| {
            let (u, v) = ((x / 160.0).fract() - 0.5, (y / 160.0).fract() - 0.5);
            if u.hypot(v) < 0.35 { 0.9 } else { 0.1 }
        });
        assert_eq!(find(&discs), None, "{:?}", find(&discs));
    }
    #[test]
    fn the_model_goes_there_and_back() {
        for (k1, k2) in [(-0.8, 0.0), (-0.2, 0.0), (0.0, 0.0), (0.1, 0.0), (0.4, 0.0), (-0.1, 0.08), (-0.3, 0.25), (0.05, -0.04), (0.0, 0.15), (0.0, -0.1)] {
            let m = Model { k1, k2 };
            for r in [0.1, 0.5, 0.9, 1.0] {
                let p = [r * 0.8, r * 0.6];
                // a place of the corrected picture shows the recorded one, and that one lies there in it
                let q = m.recorded(p);
                let back = m.corrected(q).unwrap_or_else(|| panic!("{k1} {k2} {r}"));
                assert!((back[0] - p[0]).abs() < 1e-9 && (back[1] - p[1]).abs() < 1e-9, "{k1} {k2} {r}: {back:?}");
                // one term: what it always was
                if k2 == 0.0 {
                    let w = 1.0 / (1.0 - k1 * r * r);
                    assert!((q[0] - p[0] * w).abs() < 1e-12 && (q[1] - p[1] * w).abs() < 1e-12, "{k1} {r}");
                }
            }
        }
        // (a lens that bends that much records nothing further out)
        assert_eq!(Model { k1: -0.8, k2: 0.0 }.corrected([0.6, 0.0]), None);
        for d in [-1.0, -0.3, 0.0, 0.2, 1.0] {
            assert!((param(coefficient(d)) - d).abs() < 1e-12);
        }
        assert_eq!(Model::of(0.4, -0.1), Model { k1: 0.2, k2: -0.05 });
    }
}
