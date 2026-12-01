//! Automatic exposure and white balance. It looks at the scene-linear picture that reaches a grade, not at the finished one, so a LUT, a look or
//! the display rendering cannot mislead it, and it only corrects what it can see: a cast is measured on neutral surfaces, not on the average of
//! the frame (sand, foliage, sunsets and night skies have a colour of their own), and a key is moved only when it is far from normal.
use pn_color::{Gamut, Mat3, cct_xy};

mod grain;
use grain::Grain;

/// What was found and what is proposed, with the reasons.
#[derive(Copy, Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Balance {
    /// Contrast around mid grey (1: as it is; 0: nothing was judged).
    pub contrast: f32,
    /// Correction in stops, and in the units of the node's temperature and tint.
    pub exposure: f32,
    pub temp: f32,
    pub tint: f32,
    /// Share of the picture that is a neutral surface, and how sure that is (0..1).
    pub neutral_share: f32,
    pub confidence: f32,
    /// Cast of the neutral surfaces in mired (+ = warm) and tint units.
    pub cast: [f32; 2],
    /// Key of the picture in stops around mid grey, its light quarter, and its light and dark ends.
    pub key: f32,
    pub upper: f32,
    pub low: f32,
    pub high: f32,
    /// The lightest half percent: lamps, a small white shirt. And the share of the picture that is a stop over diffuse white.
    pub top: f32,
    pub burnt: f32,
    /// How many tones stand side by side (a flat or evenly lit wall: 1 to 2, scenes and charts: 3 and more): how much the key says.
    pub tones: f32,
    /// Hues that are found (of 24), those along the edge of the frame, and the share of the picture that has one.
    pub hues: f32,
    pub around: f32,
    pub coloured: f32,
    /// How sure it is that a colour chart is in the picture (0..1): the one thing in it whose reflectances are known.
    pub chart: f32,
    /// Stops the key alone asks for, how far light that is not past white now may go up before it is, and what is left of the first by that: worth
    /// suggesting, or 0. And how much of it the picture carries (0..1).
    pub asked: f32,
    pub room: f32,
    pub wanted: f32,
    pub weight: f32,
    /// Night, dusk and the like: dark on purpose. Or too few tones to judge by, or nothing that proves more than a little.
    pub low_key: bool,
    pub unsure: bool,
    /// Stops between the dark and the light neutral surfaces, and how likely the best other candidate is (0..1 and above).
    pub span: f32,
    pub rival: f32,
    /// Grain in per cent of the light; 0 where none is measured.
    pub grain: f32,
}
/// Mired per unit of temperature (see `balance_matrix` in pn-render).
const MIRED: f32 = 0.75;
/// How far cameras are usually off: deviations are judged against this.
const PRIOR: [f32; 2] = [11.0, 26.0];
/// Grid of casts: mired, tint units.
const STEP: [f32; 2] = [1.0, 2.5];
const HALF: i32 = 48;
/// Largest corrections.
const MOST: [f32; 3] = [1.2, 16.0, 24.0];
const MID: f32 = 0.18;
/// Diffuse white (90 %) in stops above mid grey.
const WHITE: f32 = 2.32;

/// Chromaticity plane around the white of the space, in mired along daylight and tint units across it.
struct Plane {
    to_xyz: Mat3,
    white: (f64, f64),
    inv: [f64; 4],
    fwd: [f64; 4],
}
impl Plane {
    fn new(g: Gamut) -> Plane {
        let m0 = 1e6 / 6504.0;
        let (a, b) = (cct_xy(1e6 / (m0 + 5.0)), cct_xy(1e6 / (m0 - 5.0)));
        let d = ((a.0 - b.0) / 10.0, (a.1 - b.1) / 10.0);
        let t = (0.00012, -0.00030);
        let det = d.0 * t.1 - t.0 * d.1;
        let w = g.white();
        Plane { to_xyz: g.to_xyz(), white: (w.0, w.1), inv: [t.1 / det, -t.0 / det, -d.1 / det, d.0 / det], fwd: [d.0, t.0, d.1, t.1] }
    }
    /// Distance from white and angle in the chromaticity diagram.
    fn polar(&self, p: &[f32; 3]) -> (f32, f32) {
        let (m, q) = (p[0] as f64, p[1] as f64);
        let (x, y) = (self.fwd[0] * m + self.fwd[1] * q, self.fwd[2] * m + self.fwd[3] * q);
        (x.hypot(y) as f32, y.atan2(x) as f32)
    }
    /// (mired, tint units, luminance)
    fn at(&self, c: [f32; 3]) -> Option<[f32; 3]> {
        let z = self.to_xyz.apply(c.map(|v| v as f64));
        let s = z[0] + z[1] + z[2];
        if z[1] <= 1e-6 || s <= 1e-6 {
            return None;
        }
        let (x, y) = (z[0] / s - self.white.0, z[1] / s - self.white.1);
        Some([(self.inv[0] * x + self.inv[1] * y) as f32, (self.inv[2] * x + self.inv[3] * y) as f32, z[1] as f32])
    }
}
fn smooth(h: &mut [f32], n: usize, sigma: [f32; 2]) {
    let mut pass = |dx: usize, dy: usize, sigma: f32| {
        let r = (sigma * 3.0).ceil() as i32;
        let k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
        let sum: f32 = k.iter().sum();
        let src = h.to_vec();
        for y in 0..n {
            for x in 0..n {
                let mut v = 0.0;
                for (i, w) in k.iter().enumerate() {
                    let o = i as i32 - r;
                    let (xx, yy) = (x as i32 + o * dx as i32, y as i32 + o * dy as i32);
                    if (0..n as i32).contains(&xx) && (0..n as i32).contains(&yy) {
                        v += w * src[yy as usize * n + xx as usize];
                    }
                }
                h[y * n + x] = v / sum;
            }
        }
    };
    pass(1, 0, sigma[0]);
    pass(0, 1, sigma[1]);
}
/// The picture without bars at its sides (upright or wide footage in another frame): (pixels, width).
fn trim(px: &[[f32; 3]], w: usize) -> (Vec<[f32; 3]>, usize) {
    let h = px.len() / w.max(1);
    if w < 2 || h < 2 {
        return (vec![], 0);
    }
    let bar = px[0];
    let col = |x: usize| (0..h).all(|y| px[y * w + x] == bar);
    let row = |y: usize| px[y * w..(y + 1) * w].iter().all(|c| *c == bar);
    let (x0, x1) = ((0..w).find(|x| !col(*x)).unwrap_or(0), (0..w).rfind(|x| !col(*x)).unwrap_or(w - 1));
    let (y0, y1) = ((0..h).find(|y| !row(*y)).unwrap_or(0), (0..h).rfind(|y| !row(*y)).unwrap_or(h - 1));
    let out = (y0..=y1).flat_map(|y| px[y * w + x0..=y * w + x1].iter().copied()).collect();
    (out, x1 + 1 - x0)
}
/// Judges a picture: `px` in linear light of gamut `g`, mid grey at 0.18, row by row.
pub fn judge(px: &[[f32; 3]], w: usize, g: Gamut) -> Balance {
    let plane = Plane::new(g);
    let (px, w) = trim(px, w);
    let h = px.len() / w.max(1);
    let mut out = Balance::default();
    if w < 2 || h < 2 {
        return out;
    }
    let pts: Vec<Option<[f32; 3]>> = px.iter().map(|c| if c.iter().all(|v| v.is_finite()) { plane.at(*c) } else { None }).collect();
    // ---- key: log luminance, the middle of the frame counts more
    let stops: Vec<f32> = pts.iter().map(|p| p.map_or(-12.0, |p| (p[2] / MID).log2().max(-12.0))).collect();
    let weight = |i: usize| {
        let (x, y) = ((i % w) as f32 / w as f32 - 0.5, (i / w) as f32 / h as f32 - 0.5);
        (-(x * x * 3.0 + y * y * 5.0)).exp()
    };
    let mut sorted: Vec<(f32, f32)> = stops.iter().enumerate().map(|(i, s)| (*s, weight(i))).collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    // means of bands, not single percentiles: those jump from one surface to the next when the share of a surface passes them
    out.key = 0.5 * (band(&sorted, 0.25, 0.75) + band(&sorted, 0.4, 0.6));
    out.upper = band(&sorted, 0.65, 0.85);
    sorted.iter_mut().for_each(|p| p.1 = 1.0);
    (out.low, out.high, out.top) = (band(&sorted, 0.01, 0.03), band(&sorted, 0.975, 0.985), band(&sorted, 0.995, 0.999));
    out.room = room(&sorted);
    out.burnt = stops.iter().map(|s| ramp(WHITE + 0.75, WHITE + 1.25, *s)).sum::<f32>() / stops.len() as f32;
    out.tones = tones(&stops, w, weight);
    let grain = Grain::of(&pts, w, &plane, out.key);
    out.grain = grain.level;
    let (soft, left) = grain.out_of(&px, w, &plane, &pts, out.key);
    cast(&mut out, &soft, (px.len() / w) as f32 * w as f32, &left);
    out.chart = chart(&mut out, &px, w, &plane, &pts);
    exposure(&mut out);
    out.contrast = contrast(&out);
    out
}
/// How sure it is that a colour chart is in the picture: many hues, alike in area, on little of the picture and not along its edge as those of a
/// place are, and something grey in many tones that is not all there is. Measured on a picture without grain.
fn chart(out: &mut Balance, px: &[[f32; 3]], w: usize, plane: &Plane, pts: &[Option<[f32; 3]>]) -> f32 {
    let even;
    (out.hues, out.around, out.coloured, even) = hues(pts, w, plane, out.high - 4.5);
    let colours =
        ramp(5.0, 7.5, out.hues) * ramp(0.5, 0.4, out.around / out.hues.max(1.0)) * ramp(0.35, 0.25, out.coloured) * ramp(5.5, 7.0, even);
    if colours == 0.0 {
        return 0.0;
    }
    let soft: Vec<_> = blur(px, w, 2).iter().map(|c| if c.iter().all(|v| v.is_finite()) { plane.at(*c) } else { None }).collect();
    let mut grey = Balance { key: out.key, ..Default::default() };
    cast(&mut grey, &soft, px.len() as f32, &Grain::default());
    colours * ramp(0.35, 0.65, grey.confidence) * ramp(0.08, 0.2, grey.neutral_share) * ramp(0.6, 0.45, grey.neutral_share)
}
/// Mean of the places around each.
fn blur(px: &[[f32; 3]], w: usize, r: usize) -> Vec<[f32; 3]> {
    let pass = |src: &[[f32; 3]], step: usize, n: usize, at: &dyn Fn(usize) -> usize| -> Vec<[f32; 3]> {
        (0..src.len())
            .map(|i| {
                let p = at(i);
                let (a, b) = (p.saturating_sub(r), (p + r).min(n - 1));
                std::array::from_fn(|c| (a..=b).map(|q| src[i + q * step - p * step][c]).sum::<f32>() / (b - a + 1) as f32)
            })
            .collect()
    };
    let across = pass(px, 1, w, &|i| i % w);
    pass(&across, w, px.len() / w, &|i| i / w)
}
/// How many of 24 hues are found, how many along the edge, the share of the picture that has one, and how many hues as even as these are not would
/// be; what is darker than `floor` stops is noise.
fn hues(pts: &[Option<[f32; 3]>], w: usize, plane: &Plane, floor: f32) -> (f32, f32, f32, f32) {
    const N: usize = 24;
    const EDGE: f32 = 0.12;
    let (mut h, mut edge) = ([0f32; N], [0f32; N]);
    let rows = (pts.len() / w).max(1);
    for (i, p) in pts.iter().enumerate() {
        let Some(p) = p else { continue };
        let (far, angle) = plane.polar(p);
        let q = ramp(0.02, 0.04, far) * ramp(floor, floor + 1.0, (p[2] / MID).log2());
        let a = (angle / std::f32::consts::TAU + 0.5) * N as f32;
        let k = a.floor();
        let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / rows as f32);
        let inside = (EDGE..1.0 - EDGE).contains(&x) && (EDGE..1.0 - EDGE).contains(&y);
        for (k, q) in [(k as usize, q * (1.0 - (a - k))), (k as usize + 1, q * (a - k))] {
            h[k % N] += q;
            edge[k % N] += if inside { 0.0 } else { q };
        }
    }
    let n = pts.len().max(1) as f32;
    let found = |h: &[f32]| h.iter().map(|v| 1.0 - (-v / n / ENOUGH).exp()).sum::<f32>();
    let all = h.iter().sum::<f32>();
    let even = h.iter().filter(|v| **v > 0.0).map(|v| -(v / all) * (v / all).ln()).sum::<f32>().exp();
    (found(&h), found(&edge), all / n, if all > 0.0 { even } else { 0.0 })
}
/// 0 at `a`, 1 at `b`, straight in between (`a` may be the larger one).
fn ramp(a: f32, b: f32, x: f32) -> f32 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}
/// Mean of the values between two shares of the weight; `v` is sorted.
fn band(v: &[(f32, f32)], from: f32, to: f32) -> f32 {
    let total: f64 = v.iter().map(|x| x.1 as f64).sum();
    let (a, b) = (from as f64 * total, to as f64 * total);
    let (mut acc, mut sum, mut got) = (0.0, 0.0, 0.0);
    for (x, q) in v {
        let m = ((acc + *q as f64).min(b) - acc.max(a)).max(0.0);
        (sum, got, acc) = (sum + m * *x as f64, got + m, acc + *q as f64);
    }
    if got > 0.0 { (sum / got) as f32 } else { 0.0 }
}
/// Stops from the light end of what is not past white to white. Half a percent of the picture may go over: the grain of a light place. What is past
/// white already (lamps, the sun) is no reason to leave the rest dark.
fn room(sorted: &[(f32, f32)]) -> f32 {
    let over = sorted.iter().rev().take_while(|x| x.0 > WHITE).count() as f32 / sorted.len().max(1) as f32;
    (WHITE - band(sorted, 1.0 - over - 0.0075, 1.0 - over - 0.0025)).max(0.0)
}
/// How many tones stand side by side: 1 / the chance that two places 6 and 12 % of a wide frame apart have the same one (within half a stop).
/// Walls, skies and their falling light are one tone to the next, whatever their range; what is below six stops is black.
fn tones(stops: &[f32], w: usize, weight: impl Fn(usize) -> f32) -> f32 {
    let (mut same, mut all) = (0f64, 0f64);
    for d in [0.08, 0.16] {
        let r = (((stops.len() as f32).sqrt() * d).round() as usize).max(1);
        for (i, s) in stops.iter().enumerate() {
            let right = (i % w + r < w).then_some(i + r);
            for j in [right, (i + r * w < stops.len()).then_some(i + r * w)].into_iter().flatten() {
                let q = (weight(i) * weight(j)).sqrt() as f64;
                let near = (1.0 - (s.max(-6.0) - stops[j].max(-6.0)).abs() / 0.5).max(0.0);
                (same, all) = (same + q * near as f64, all + q);
            }
        }
    }
    (all / same.max(1e-9)).min(99.0) as f32
}
/// Half stops of tone, `TONES` of them from `DARK` around the key.
const TONES: usize = 14;
const DARK: f32 = -4.0;
/// Which of them a place is in.
fn tone(stops: f32, key: f32) -> Option<usize> {
    let b = ((stops - key.clamp(-2.0, 2.0) - DARK) * 2.0).floor();
    (0.0..TONES as f32).contains(&b).then_some(b as usize)
}
/// Share of the frame that makes a tone count fully.
const ENOUGH: f32 = 0.004;
/// The cast of neutral surfaces. Something grey comes in many tones (a chart, clothes, stone, paint in light and shade, paper), a coloured wall
/// in one or two, so a tint is judged by the number of tones it is found in, not by the area it fills; bright ones say more than dark ones,
/// which are noise, flare and reflections of the surroundings.
/// `grain`: what is left of it in these places.
fn cast(out: &mut Balance, pts: &[Option<[f32; 3]>], total: f32, grain: &Grain) {
    let n = (2 * HALF + 1) as usize;
    let mut tones = vec![vec![0f32; n * n]; TONES];
    for p in pts.iter().flatten() {
        let (x, y) = ((p[0] / STEP[0]).round() as i32 + HALF, (p[1] / STEP[1]).round() as i32 + HALF);
        if let Some(b) = tone((p[2] / MID).log2(), out.key).filter(|_| (0..n as i32).contains(&x) && (0..n as i32).contains(&y)) {
            tones[b][y as usize * n + x as usize] += 1.0;
        }
    }
    const SIGMA: f32 = 2.0;
    // what one grey is spread over by its grain, in cells
    let spread = |b: usize| [grain.by[b][1] / STEP[0], grain.by[b][2] / STEP[1]];
    // mass of a cluster that is as tight as its grain lets it be behind a smoothed cell
    let gather = |b: usize| {
        let wide = spread(b).map(|g| (SIGMA * SIGMA + 2.0 * g * g).sqrt());
        2.0 * std::f32::consts::PI * wide[0] * wide[1] / total.max(1.0)
    };
    // how much wider than without grain what is one surface is
    let (mut many, mut var) = (0f32, [0f32; 2]);
    for (b, h) in tones.iter().enumerate() {
        let (k, g) = (h.iter().sum::<f32>(), spread(b));
        many += k;
        var = [0, 1].map(|c| var[c] + k * g[c] * g[c]);
    }
    let wider = var.map(|v| (1.0 + 2.0 * v / many.max(1.0) / (SIGMA * SIGMA)).sqrt());
    let mut votes = vec![0f32; n * n];
    for (b, h) in tones.iter_mut().enumerate() {
        if h.iter().all(|v| *v == 0.0) {
            continue;
        }
        smooth(h, n, spread(b).map(|g| (SIGMA * SIGMA + g * g).sqrt()));
        let s = DARK + (b as f32 + 0.5) * 0.5;
        let says = (0.3 + 0.7 * ((s + 3.0) / 3.0).clamp(0.0, 1.0)) * (1.0 - 0.5 * ((s - 2.0) / 1.0).clamp(0.0, 1.0));
        for (v, h) in votes.iter_mut().zip(h.iter()) {
            *v += says * (1.0 - (-h * gather(b) / ENOUGH).exp());
        }
    }
    let prior = |m: f32, q: f32| (-0.5 * ((m / PRIOR[0]).powi(2) + (q / PRIOR[1]).powi(2))).exp();
    let cell = |x: usize, y: usize| ((x as i32 - HALF) as f32 * STEP[0], (y as i32 - HALF) as f32 * STEP[1]);
    // the place with most votes, judged by how far cameras usually are off, outside an ellipse around `not`
    let best = |not: Option<(f32, f32)>| {
        let mut b = (0f32, 0f32, 0f32);
        for y in 0..n {
            for x in 0..n {
                let (m, q) = cell(x, y);
                let v = votes[y * n + x] * prior(m, q);
                if v > b.0 && not.is_none_or(|(a, c)| ((m - a) / (9.0 * wider[0])).powi(2) + ((q - c) / (24.0 * wider[1])).powi(2) > 1.0) {
                    b = (v, m, q);
                }
            }
        }
        b
    };
    let first = best(None);
    if first.0 <= 0.0 {
        return;
    }
    let (mut m, mut q) = (first.1, first.2);
    let near = |m: f32, q: f32, rm: f32, rq: f32| {
        let (rm, rq) = (rm * wider[0], rq * wider[1]);
        let (mut s, mut sm, mut sq, mut cells) = (0f32, 0f32, 0f32, 0f32);
        for y in 0..n {
            for x in 0..n {
                let (a, b) = cell(x, y);
                if ((a - m) / rm).powi(2) + ((b - q) / rq).powi(2) <= 1.0 {
                    let v = votes[y * n + x];
                    (s, sm, sq, cells) = (s + v, sm + v * a, sq + v * b, cells + 1.0);
                }
            }
        }
        (s, if s > 0.0 { sm / s } else { m }, if s > 0.0 { sq / s } else { q }, cells)
    };
    for _ in 0..4 {
        let c = near(m, q, 4.0, 10.0);
        (m, q) = (c.1, c.2);
    }
    let core = near(m, q, 4.0, 10.0);
    let wide = near(m, q, 14.0, 35.0);
    let in_core = |p: &[f32; 3]| ((p[0] - m) / (4.0 * wider[0])).powi(2) + ((p[1] - q) / (10.0 * wider[1])).powi(2) <= 1.0;
    out.neutral_share = pts.iter().flatten().filter(|p| in_core(p)).count() as f32 / total.max(1.0);
    // a surface is a peak; the slope of a sky or a sunset that passes through neutral is not
    let ring = (wide.0 - core.0) / (wide.3 - core.3).max(1.0);
    let peak = 1.0 - (ring / (core.0 / core.3.max(1.0)).max(1e-9)).min(1.0);
    let here = core.0 / core.3.max(1.0);
    // tones it is found in: how far apart they are
    let (cx, cy) = ((m / STEP[0]).round() as i32 + HALF, (q / STEP[1]).round() as i32 + HALF);
    let found: Vec<f32> = tones
        .iter()
        .enumerate()
        .map(|(b, h)| {
            let mut v = 0f32;
            let r = wider.map(|k| (2.0 * k).round() as i32);
            for (dx, dy) in (-r[1]..=r[1]).flat_map(|y| (-r[0]..=r[0]).map(move |x| (x, y))) {
                let (x, y) = (cx + dx, cy + dy);
                if (0..n as i32).contains(&x) && (0..n as i32).contains(&y) {
                    v = v.max(h[y as usize * n + x as usize]);
                }
            }
            1.0 - (-v * gather(b) / ENOUGH).exp()
        })
        .collect();
    let sum: f32 = found.iter().sum();
    let at = |share: f32| {
        let mut acc = 0.0;
        for (b, v) in found.iter().enumerate() {
            if acc + v >= share * sum {
                return (b as f32 + (share * sum - acc) / v.max(1e-9)) * 0.5;
            }
            acc += v;
        }
        0.0
    };
    let span = (at(0.85) - at(0.15)) / 0.7;
    // what else could be neutral
    let second = best(Some((m, q))).0 / (prior(m, q) * first.0 / prior(first.1, first.2)).max(1e-9);
    // the farther from what cameras usually do, the likelier it is the light: sky on a road, evening sun on a wall
    // (unless there is a lot of it)
    let far = prior(m * 1.2 / (1.0 + 2.0 * out.neutral_share), q);
    out.cast = [m, q];
    (out.span, out.rival) = (span, second);
    out.confidence = ((span - 2.0) / 1.4).clamp(0.0, 1.0)
        * ((here - 0.8) / 0.8).clamp(0.0, 1.0)
        * ((peak - 0.35) / 0.4).clamp(0.0, 1.0)
        * ((1.0 - second) / 0.35).clamp(0.0, 1.0)
        * far;
    out.temp = -(m * 0.9 * out.confidence).clamp(-MOST[1], MOST[1]) / MIRED;
    out.tint = -(q * 0.9 * out.confidence).clamp(-MOST[2], MOST[2]);
}
impl Balance {
    /// Why the exposure is not what the key alone asks for; "": it is, or the key asks for nothing.
    pub fn reason(&self) -> &'static str {
        if self.asked.abs() < WORTH || (self.asked - self.exposure).abs() < 0.05 {
            ""
        } else if self.low_key {
            "dark on purpose (night, dusk, or what is dark around something light): no exposure is suggested"
        } else if self.asked > 0.0 && self.wanted == 0.0 {
            "what is light is at white already: more exposure would take it past white"
        } else if self.unsure {
            "nothing in the picture proves more"
        } else {
            ""
        }
    }
}
/// What the picture cannot prove is a nudge upwards at most, and no cut.
const NUDGE: f32 = 0.12;
/// Suggestions are in tenths of a stop: one tenth is not worth saying.
const WORTH: f32 = 0.15;
/// Stops to add: nothing while the key is normal, a part of the way when it is not, never into the light end, and no more than a nudge unless
/// something in the picture tells exposure apart from what things are painted and dressed in. Every step from the picture to the result is
/// continuous: a little other picture gets a little other result.
fn exposure(b: &mut Balance) {
    const NORMAL: f32 = -0.35;
    const FREE: f32 = 0.55;
    let off = NORMAL - b.key;
    let want = (off.abs() - FREE).max(0.0) * off.signum() * 0.65;
    b.asked = want.clamp(-MOST[0], MOST[0]);
    // a few tones side by side: the key is that of a wall, and says nothing about the light on what stands before it
    let scene = ramp(2.1, 2.8, b.tones);
    let mut dark = 1.0;
    let mut e = want;
    let mut proof = b.chart;
    if want > 0.0 {
        e = e.min((WHITE - b.high).max(0.0));
        // a suggestion is larger than a nudge: it also minds what is light on less of the picture
        b.wanted = b.asked.min(e).min(b.room);
        // Night and dusk keep their dark, and so does what is dark around something light. A picture with nothing light in it is no night.
        dark = ramp(-3.4, -2.1, b.key) * ramp(-2.15, -0.65, b.upper);
        dark += (1.0 - dark) * ramp(3.6, 2.0, b.top - b.key);
    } else {
        // snow and fog are light on purpose
        e *= 0.4 + 0.6 * ramp(-0.5, -1.5, b.low);
        b.wanted = b.asked;
        // nothing that is painted is a stop over white
        proof = proof.max(ramp(0.15, 0.4, b.burnt));
    }
    b.weight = scene * dark;
    let carried = e.clamp(-MOST[0], MOST[0]) * b.weight;
    b.exposure = carried.clamp(-MOST[0] * proof, NUDGE + (MOST[0] - NUDGE) * proof);
    b.low_key = want > 0.1 && dark < 0.5;
    // it is kept dark, or what there is to say is a tenth of a stop
    if b.low_key || (want > 0.0 && b.wanted < WORTH) {
        b.wanted = 0.0;
    }
    b.unsure = (want.abs() > 0.1 && scene < 0.5) || (carried - b.exposure).abs() > 0.05;
}
/// A flat picture of a scene (several tones, and neither its dark nor its light end): half of the way to the range that a scene usually has, and no
/// more than a fifth. One with few tones is a wall, one that is dark on purpose stays, and less than a stop is no scene at all.
fn contrast(b: &Balance) -> f32 {
    const USUAL: f32 = 4.0;
    const MOST: f32 = 0.2;
    let range = b.high - b.low;
    if b.low_key || !range.is_finite() || range >= USUAL {
        return 1.0;
    }
    let want = (0.5 * (USUAL / range.max(1.0) - 1.0)).clamp(0.0, MOST);
    1.0 + want * ramp(2.1, 2.8, b.tones) * ramp(0.6, 1.2, range)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cast(c: [f32; 3], temp: f32, tint: f32) -> [f32; 3] {
        // as `balance_matrix` of pn-render moves a white
        let (m0, g) = (1e6 / 6504.0, Gamut::Rec709);
        let (w0, w1) = (cct_xy(1e6 / m0), cct_xy(1e6 / (m0 + temp as f64 * 0.75)));
        let w = (g.white().0 + w1.0 + tint as f64 * 0.00012 - w0.0, g.white().1 + w1.1 - tint as f64 * 0.00030 - w0.1);
        let m = g.to_xyz().inverse().mul(&pn_color::bradford(g.white(), w)).mul(&g.to_xyz());
        m.apply(c.map(|v| v as f64)).map(|v| v as f32)
    }
    /// A frame: part neutral surfaces of several tones, the rest one saturated colour.
    fn scene(share: f32, other: [f32; 3], temp: f32, tint: f32, gain: f32) -> Vec<[f32; 3]> {
        let n = 64 * 36;
        (0..n)
            .map(|i| {
                let v = 0.08 * (1.0 + (i * 7919 % 101) as f32 / 18.0);
                let c = if (i as f32) < share * n as f32 { [v; 3] } else { other.map(|o| o * v) };
                cast(c, temp, tint).map(|v| v * gain)
            })
            .collect()
    }
    #[test]
    fn casts_are_measured_on_neutral_surfaces() {
        for temp in [-14.0, -6.0, 0.0, 8.0, 15.0] {
            let b = judge(&scene(0.25, [1.6, 0.8, 0.35], temp, 0.0, 1.0), 64, Gamut::Rec709);
            assert!((b.cast[0] - temp * MIRED).abs() < 1.5, "{temp}: {b:?}");
            assert!((b.temp + temp).abs() < 2.0 + temp.abs() * 0.5, "{temp}: {b:?}");
            assert!(b.temp * temp <= 0.0, "never the wrong way: {b:?}");
        }
    }
    /// Pictures of a studio before a painted wall, under falling light, with noise: 0 nothing but the wall, 1 a chart, 2 a person in white and grey.
    fn studio(kind: usize, r: &mut dyn FnMut(f64, f64) -> f64) -> (Vec<[f32; 3]>, [f64; 2]) {
        let (w, h) = (160usize, 90usize);
        let (temp, tint) = (r(-18.0, 18.0), r(-12.0, 12.0));
        let (hue, sat, wall, size, noise, gain) =
            (r(0.0, std::f64::consts::TAU), r(0.03, 0.35), r(0.04, 0.5), r(0.35, 0.75), r(0.0005, 0.004), r(-1.0, 1.0).exp2());
        let paint = |hue: f64, sat: f64, y: f64| std::array::from_fn(|k| y * (1.0 + sat * (hue - k as f64 * 2.094).cos()));
        let mut px = vec![];
        for i in 0..w * h {
            let (u, v) = ((i % w) as f64 / w as f64, (i / w) as f64 / h as f64);
            let (a, b) = ((u - 0.5) / size + 0.5, (v - 0.5) / size + 0.5);
            let inside = (0.0..1.0).contains(&a) && (0.0..1.0).contains(&b);
            let mut s: [f64; 3] = paint(hue, sat, wall);
            if kind == 1 && inside {
                let (x, y) = ((a / 0.15) as usize, (b / 0.15) as usize);
                s = match (x, y) {
                    (0..=5, 3) => [[0.9, 0.59, 0.36, 0.19, 0.09, 0.03][x]; 3],
                    (0..=5, 0..=2) => paint((x * 7 + y * 5) as f64 * 0.9, 0.8, 0.25),
                    _ if b > 0.75 => [0.9 * (-a * 8.0).exp2(); 3],
                    _ => [0.3; 3],
                }
            }
            if kind == 2 && inside {
                s = match (b < 0.35, (a - 0.5).abs()) {
                    (true, x) if x < 0.14 => [0.46, 0.29, 0.21].map(|c| c * r(0.8, 1.1)),
                    (false, x) if x < 0.12 => [r(0.6, 0.85); 3],
                    (false, _) => [r(0.03, 0.14); 3],
                    _ => s,
                }
            }
            let light = (0.6 + 0.4 * u + 0.3 * (1.0 - v)) * gain;
            let c = cast(s.map(|x| (x * light) as f32), temp as f32, tint as f32);
            px.push(c.map(|x| x + (noise * (r(-1.0, 1.0) + r(-1.0, 1.0) + r(-1.0, 1.0))) as f32));
        }
        (px, [temp * MIRED as f64, tint])
    }
    /// A painted wall is no neutral surface, however much of the frame it fills, and what is neutral before it is found.
    #[test]
    fn a_coloured_wall_is_not_the_light() {
        let mut s = 99u32;
        let mut r = move |a: f64, b: f64| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            a + (b - a) * (s >> 8) as f64 / 16777216.0
        };
        for (kind, most) in [(0, 1.01), (1, 0.75), (2, 0.7)] {
            let (mut before, mut after) = (0.0, 0.0);
            for i in 0..60 {
                let (px, truth) = studio(kind, &mut r);
                let b = judge(&px, 160, Gamut::Rec709);
                let left = [truth[0] + (b.temp * MIRED) as f64, truth[1] + b.tint as f64];
                assert!(
                    left[0].abs() < truth[0].abs() + 2.0 && left[1].abs() < truth[1].abs() + 5.0,
                    "{kind} {i}: {truth:?} corrected to {left:?}, {b:?}"
                );
                before += truth[0].abs();
                after += left[0].abs();
            }
            assert!(after < before * most, "{kind}: {before} to {after}");
        }
    }
    /// Nor with grain: a wall that is painted is no noisy grey.
    #[test]
    fn grain_makes_no_cast_of_a_wall() {
        let mut s = 7u32;
        let mut r = move |a: f64, b: f64| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            a + (b - a) * (s >> 8) as f64 / 16777216.0
        };
        for (kind, most) in [(0, 1.02), (1, 0.8), (2, 0.8)] {
            for grain in [0.005, 0.01, 0.03, 0.05] {
                let (mut before, mut after) = (0.0, 0.0);
                for i in 0..24 {
                    let (mut px, truth) = studio(kind, &mut r);
                    for c in &mut px {
                        for v in c {
                            let n = (0..6).map(|_| r(-1.0, 1.0)).sum::<f64>() * 0.707;
                            *v = (*v as f64 * (1.0 + grain * n)) as f32;
                        }
                    }
                    let b = judge(&px, 160, Gamut::Rec709);
                    let left = [truth[0] + (b.temp * MIRED) as f64, truth[1] + b.tint as f64];
                    assert!(
                        left[0].abs() < truth[0].abs() + 2.0 && left[1].abs() < truth[1].abs() + 5.0,
                        "{kind} {i} at {grain}: {truth:?} corrected to {left:?}, {b:?}"
                    );
                    before += truth[0].abs();
                    after += left[0].abs();
                }
                assert!(after < before * most, "{kind} at {grain}: {before} to {after}");
            }
        }
        // a gradient that passes through neutral is no surface with grain either
        let px: Vec<[f32; 3]> = (0..160 * 90)
            .map(|i| {
                let k = (i / 160) as f32 / 90.0;
                [0.5 - 0.35 * k, 0.28, 0.1 + 0.5 * k].map(|v| v * (1.0 + 0.03 * ((0..6).map(|_| r(-1.0, 1.0)).sum::<f64>() * 0.707) as f32))
            })
            .collect();
        let b = judge(&px, 160, Gamut::Rec709);
        assert!(b.temp.abs() < 3.0 && b.grain > 1.0, "{b:?}");
    }
    #[test]
    fn colours_of_their_own_stay() {
        // sand, foliage, sunset sky without anything neutral
        for c in [[1.7, 0.9, 0.35], [0.5, 1.2, 0.4], [1.9, 0.8, 0.5], [0.3, 0.6, 1.8]] {
            let b = judge(&scene(0.0, c, 0.0, 0.0, 1.0), 64, Gamut::Rec709);
            assert!(b.temp.abs() < 1.0 && b.tint.abs() < 1.0, "{c:?}: {b:?}");
        }
        // a gradient from orange to blue passes through neutral but is no surface
        let px: Vec<[f32; 3]> = (0..64 * 36)
            .map(|i| {
                let k = i as f32 / 2304.0;
                [0.5 - 0.35 * k, 0.28, 0.1 + 0.5 * k]
            })
            .collect();
        let b = judge(&px, 64, Gamut::Rec709);
        assert!(b.temp.abs() < 3.0, "{b:?}");
    }
    #[test]
    fn exposure_moves_part_of_the_way_and_knows_night() {
        let key = |gain: f32| judge(&scene(1.0, [1.0; 3], 0.0, 0.0, gain), 64, Gamut::Rec709);
        assert!(key(0.5).exposure.abs() < 0.05, "{:?}", key(0.5));
        // greys without a reference: they may be dark or light paint
        let dark = key(0.12);
        assert!(dark.exposure == NUDGE && dark.unsure && dark.wanted > 0.4 && dark.wanted < 1.3, "{dark:?}");
        let bright = key(2.0);
        assert!(bright.exposure == 0.0 && bright.unsure && bright.wanted < -0.3, "{bright:?}");
        // a quarter of the picture far beyond white is no paint
        let burnt = key(5.0);
        assert!(burnt.exposure < -0.3, "{burnt:?}");
        let night: Vec<[f32; 3]> = (0..64 * 36).map(|i| if i % 40 == 0 { [2.0; 3] } else { [0.003; 3] }).collect();
        let b = judge(&night, 64, Gamut::Rec709);
        assert!(b.low_key && b.exposure < 0.2, "{b:?}");
    }
    /// What is kept dark on purpose is not suggested to be lighter in the same breath.
    #[test]
    fn what_is_kept_dark_has_no_suggestion() {
        let mut looked = 0;
        for lights in [20usize, 40, 100] {
            for floor in [0.0005, 0.003, 0.01] {
                let px: Vec<[f32; 3]> =
                    (0..64 * 36).map(|i| if i % lights == 0 { [2.0; 3] } else { [floor * (1.0 + (i % 7) as f32 * 0.2); 3] }).collect();
                let b = judge(&px, 64, Gamut::Rec709);
                looked += b.low_key as u32;
                assert!(!b.low_key || b.wanted == 0.0, "{lights} {floor}: {b:?}");
            }
        }
        // a person before a black wall is kept as dark
        for wall in [0.004, 0.01, 0.02] {
            for size in [0.05, 0.15, 0.4] {
                let b = stops_for(Shot { wall, size, ..SHOT });
                looked += b.low_key as u32;
                assert!(!b.low_key || b.wanted == 0.0, "wall {wall} size {size}: {b:?}");
            }
        }
        assert!(looked > 8, "nothing was tested ({looked})");
    }
    /// A suggestion takes nothing past white that is not clipped now, and is worth saying (over 0.1) or not there.
    #[test]
    fn a_suggestion_stops_at_white() {
        let past = |px: &[[f32; 3]], stops: f32| {
            let light = |c: &[f32; 3]| (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) / MID;
            let white = WHITE.exp2();
            px.iter().filter(|c| light(c) <= white && light(c) * stops.exp2() > white * 1.005).count() as f32 / px.len() as f32
        };
        let (mut said, mut none) = (0, 0);
        for (falls, texture) in [(0.0, 0.0), (3.0, 0.0), (0.0, 0.3), (0.0, 1.0)] {
            for wall in [0.015, 0.03, 0.06, 0.12] {
                for (size, shirt, light) in [
                    (0.02, 0.85, 1.0),
                    (0.05, 0.85, 0.7),
                    (0.15, 0.85, 1.0),
                    (0.4, 0.85, 0.5),
                    (0.15, 0.2, 1.0),
                    (0.4, 0.3, 0.6),
                    (0.05, 0.04, 1.0),
                ] {
                    let p = Shot { wall, size, shirt, light, falls, texture, ..SHOT };
                    let b = stops_for(p);
                    assert!(b.wanted <= 0.0 || b.wanted > 0.1, "{b:?}");
                    let new = past(&shot(p), b.wanted);
                    assert!(
                        new < 0.0075,
                        "+{:.2} takes {:.1} % past white: wall {wall} size {size} shirt {shirt} light {light} {falls} {texture}",
                        b.wanted,
                        new * 100.0
                    );
                    (said, none) = (said + (b.wanted > 0.1) as u32, none + (b.wanted == 0.0) as u32);
                    // the reason is the one that holds
                    if b.reason().contains("at white") {
                        assert!(b.asked >= WORTH && b.room.min(WHITE - b.high) < WORTH, "{b:?}");
                    }
                }
            }
        }
        assert!(said > 10 && none > 10, "{said} {none}");
        // lamps that are past white now are no reason against it
        let room = |lamps: usize| {
            let px: Vec<[f32; 3]> = (0..160 * 90)
                .map(|i| if i % 100 < lamps { [6.0; 3] } else { [0.017 * (1.0 + (i * 7919 % 101) as f32 / 18.0); 3] })
                .collect();
            judge(&px, 160, Gamut::Rec709)
        };
        assert!(room(0).wanted > 0.25 && (room(0).wanted - room(1).wanted).abs() < 0.1, "{:?} {:?}", room(0), room(1));
    }
    /// A person before a wall: how much of the frame is subject, the wall with falling light and texture (stops), the light on everything.
    #[derive(Copy, Clone)]
    struct Shot {
        wall: f32,
        size: f32,
        light: f32,
        shirt: f32,
        skin: f32,
        falls: f32,
        texture: f32,
        seed: u32,
    }
    const SHOT: Shot = Shot { wall: 0.03, size: 0.15, light: 1.0, shirt: 0.85, skin: 1.0, falls: 0.0, texture: 0.0, seed: 1 };
    const FRAME: (usize, usize) = (160, 90);
    fn shot(p: Shot) -> Vec<[f32; 3]> {
        let (w, h) = FRAME;
        // the reviewer's scene (picture review 3, R-2): an oval face lit from one side, a white shirt that rounds off to the sides
        let at = |i: usize| ((i % w) as f32 * 1920.0 / w as f32 - 960.0, (i / w) as f32 * 1080.0 / h as f32);
        let part = |k: f32, x: f32, y: f32| {
            let face = (x / (260.0 * k)).hypot((y - 420.0) / (330.0 * k)) < 1.0;
            let round = (1.0 - (x / (500.0 * k)).powi(2)).max(0.0);
            (face, !face && round > 0.0 && (x / (620.0 * k)).hypot((y - 1150.0) / (480.0 * k)) < 1.0, round)
        };
        let (mut lo, mut hi) = (0.05f32, 5.0f32);
        for _ in 0..30 {
            let k = (lo * hi).sqrt();
            let n = (0..w * h).filter(|i| matches!(part(k, at(*i).0, at(*i).1), (true, ..) | (_, true, _))).count();
            if (n as f32) < p.size * (w * h) as f32 { lo = k } else { hi = k }
        }
        let k = (lo * hi).sqrt();
        let mut s = p.seed.wrapping_mul(7919) + 3;
        let mut r = move || {
            (0..6).fold(0.0, |a, _| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                a + ((s >> 8) as f32 / 8388608.0 - 1.0) * 0.707
            })
        };
        let patches: Vec<f32> = (0..240).map(|_| r()).collect();
        (0..w * h)
            .map(|i| {
                let (x, y) = at(i);
                let (face, body, round) = part(k, x, y);
                let side = 0.45 + 0.75 * ((x + 260.0 * k) / (520.0 * k)).clamp(0.0, 1.0);
                let c = match (face, body) {
                    (true, _) => [0.5, 0.34, 0.26].map(|c| c * side * p.skin),
                    (_, true) => [p.shirt * (round * 0.95 + 0.0235); 3],
                    _ => [p.wall * (p.falls * x / 1920.0 + p.texture * patches[(i / w) * 12 / h * 20 + (i % w) / 8]).exp2(); 3],
                };
                c.map(|v| v * (1.0 + 0.0067 * r()) * p.light)
            })
            .collect()
    }
    fn stops_for(p: Shot) -> Balance {
        judge(&shot(p), FRAME.0, Gamut::Rec709)
    }
    fn steps(a: f32, b: f32, n: usize) -> impl Iterator<Item = f32> {
        (0..n).map(move |i| a * (b / a).powf(i as f32 / (n - 1) as f32))
    }
    /// R-2: what is exposed right stays, and takes that hardly differ are treated alike, whatever the wall, the subject and the clothes.
    #[test]
    fn a_portrait_that_is_exposed_right_stays() {
        let mut all = vec![];
        for (falls, texture) in [(0.0, 0.0), (3.0, 0.0), (6.0, 0.0), (0.0, 0.3), (0.0, 1.0), (0.0, 1.5), (3.0, 1.0)] {
            for wall in steps(0.005, 0.5, 8) {
                for size in [0.02, 0.05, 0.15, 0.4] {
                    all.push(Shot { wall, size, falls, texture, ..SHOT });
                }
                all.push(Shot { wall, falls, texture, shirt: 0.15, skin: 0.3, ..SHOT });
            }
        }
        let e: Vec<f32> = all.iter().map(|p| stops_for(*p).exposure).collect();
        for (p, e) in all.iter().zip(&e) {
            let who = format!("{e:+.2} for wall {} size {} shirt {} falling {} texture {}", p.wall, p.size, p.shirt, p.falls, p.texture);
            assert!(e.abs() < if p.texture > 0.0 { 0.13 } else { 0.08 }, "{who}");
        }
        // and it says why nothing is done where the key alone would do much
        let b = stops_for(SHOT);
        assert!(b.unsure && b.asked > 0.5 && b.weight < 0.1 && b.reason().contains("dark on purpose"), "{b:?}");
        let b = stops_for(Shot { wall: 0.06, shirt: 0.3, ..SHOT });
        assert!(b.unsure && b.wanted > 0.15 && b.reason().contains("proves"), "{b:?}");
    }
    /// Who stands in front of the camera and what they wear does not decide: the same scene and light with light, medium and dark skin, in white,
    /// grey and black, differ by 0.15 stop at most.
    #[test]
    fn skin_and_clothes_do_not_decide() {
        let mut looked = 0;
        for (falls, texture) in [(0.0, 0.0), (6.0, 0.0), (0.0, 0.3), (0.0, 1.0), (0.0, 1.5), (3.0, 1.0)] {
            for wall in steps(0.005, 0.5, 5) {
                for (size, light) in [(0.05, 1.0), (0.15, 0.35), (0.4, 1.0), (0.4, 1.5)] {
                    let people = [0.15, 0.4, 1.0].into_iter().flat_map(|skin| [0.04, 0.2, 0.85].map(|shirt| (skin, shirt)));
                    let e: Vec<f32> = people
                        .map(|(skin, shirt)| stops_for(Shot { wall, size, light, falls, texture, skin, shirt, ..SHOT }).exposure)
                        .collect();
                    let (lo, hi) = e.iter().fold((9f32, -9f32), |m, x| (m.0.min(*x), m.1.max(*x)));
                    assert!(
                        hi - lo < 0.13,
                        "wall {wall:.3} size {size} light {light} falling {falls} texture {texture}: {lo:+.2} to {hi:+.2}"
                    );
                    looked += (hi > 0.1) as u32;
                }
            }
        }
        assert!(looked > 10, "nothing was tested");
    }
    /// A tenth more or less of anything in the picture moves the result by a fifth of a stop at most: no flag flips.
    #[test]
    fn a_little_other_picture_gets_a_little_other_result() {
        type Walk = (&'static str, f32, f32, fn(f32) -> Shot);
        let walks: &[Walk] = &[
            ("wall", 0.005, 0.5, |x| Shot { wall: x, size: 0.03, ..SHOT }),
            ("wall, large subject", 0.005, 0.5, |x| Shot { wall: x, size: 0.4, ..SHOT }),
            ("size", 0.02, 0.4, |x| Shot { size: x, ..SHOT }),
            ("light", 0.1, 1.5, |x| Shot { light: x, ..SHOT }),
            ("shirt", 0.03, 0.9, |x| Shot { shirt: x, ..SHOT }),
            ("skin", 0.1, 1.2, |x| Shot { skin: x, ..SHOT }),
            ("textured wall", 0.005, 0.5, |x| Shot { wall: x, size: 0.05, texture: 1.0, ..SHOT }),
            ("textured wall, grey clothes", 0.005, 0.5, |x| Shot { wall: x, texture: 1.0, shirt: 0.2, skin: 0.4, ..SHOT }),
            ("size before texture", 0.02, 0.4, |x| Shot { size: x, texture: 1.0, shirt: 0.2, ..SHOT }),
            ("light with texture", 0.1, 1.5, |x| Shot { wall: 0.05, light: x, texture: 1.0, ..SHOT }),
            ("bright with texture", 0.1, 1.5, |x| Shot { wall: 0.3, light: x, texture: 1.0, ..SHOT }),
            ("texture", 0.1, 2.0, |x| Shot { texture: x, size: 0.05, ..SHOT }),
            ("falling light", 0.3, 8.0, |x| Shot { falls: x, ..SHOT }),
        ];
        let mut moved = 0;
        for (name, a, b, f) in walks {
            let v: Vec<(f32, f32)> = steps(*a, *b, 24).map(|x| (x, stops_for(f(x)).exposure)).collect();
            moved += v.iter().any(|x| x.1 > 0.1) as u32;
            for p in v.windows(2) {
                let tenth = (p[1].1 - p[0].1).abs() * 1.1f32.log2() / (p[1].0 / p[0].0).log2();
                assert!(tenth < 0.2, "{name} {:.3} to {:.3}: {:+.2} to {:+.2}", p[0].0, p[1].0, p[0].1, p[1].1);
            }
        }
        assert!(moved > 1, "nothing was tested");
    }
    /// N-5: the same chart a little or a lot too dark: raised alike, without a step where it might be night.
    #[test]
    fn dark_charts_are_treated_alike() {
        let (w, h) = FRAME;
        let mut s = 5u32;
        let mut r = move |a: f32, b: f32| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            a + (b - a) * (s >> 8) as f32 / 16777216.0
        };
        // a grey board with patches of all tones, a few lamps and two dozen colours, in a dark, slightly warm room
        let room: Vec<f32> = (0..144).map(|_| 0.03 * r(-1.0, 1.0).exp2()).collect();
        let patches: Vec<[f32; 3]> = (0..96)
            .map(|i| match i {
                _ if i % 31 == 0 => [6.0; 3],
                i if i % 4 == 1 => std::array::from_fn(|c| 0.25 * (1.0 + 0.8 * (i as f32 * 0.27 - c as f32 * 2.094).cos())),
                _ => [0.9 * (-r(0.0, 5.0)).exp2(); 3],
            })
            .collect();
        let px: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                let (a, b) = ((x - 0.5) / 0.62 + 0.5, (y - 0.5) / 0.62 + 0.5);
                let c = match (0.0..1.0).contains(&a) && (0.0..1.0).contains(&b) {
                    false => [1.06, 1.0, 0.9].map(|c| c * room[(y * 9.0) as usize * 16 + (x * 16.0) as usize]),
                    true if (a * 12.0).fract() < 0.8 && (b * 8.0).fract() < 0.8 => patches[(b * 8.0) as usize * 12 + (a * 12.0) as usize],
                    true => [0.2; 3],
                };
                c.map(|v| v * (1.0 + r(-0.02, 0.02)))
            })
            .collect();
        let b = judge(&px, w, Gamut::Rec709);
        assert!(b.chart > 0.9, "{b:?}");
        let at = |ev: f32| judge(&px.iter().map(|c| c.map(|v| v * ev.exp2())).collect::<Vec<_>>(), w, Gamut::Rec709).exposure;
        let mut last = at(0.5);
        for i in 1..=35 {
            let e = at(0.5 - i as f32 * 0.1);
            assert!((e - last).abs() < 0.15, "{:+.1}: {e:+.2} after {last:+.2}", 0.5 - i as f32 * 0.1);
            last = e;
        }
        assert!(at(-0.45) > at(0.0) + 0.2 && at(-1.0) > 0.4, "{} {} {}", at(0.0), at(-0.45), at(-1.0));
        assert!(at(-3.0) < 0.1, "{}", at(-3.0));
    }
    #[test]
    fn bars_are_not_the_picture() {
        let inner = scene(1.0, [1.0; 3], 0.0, 0.0, 0.5);
        let framed: Vec<[f32; 3]> =
            (0..192 * 36).map(|i| if (64..128).contains(&(i % 192)) { inner[i / 192 * 64 + i % 192 - 64] } else { [0.0; 3] }).collect();
        assert_eq!(judge(&framed, 192, Gamut::Rec709), judge(&inner, 64, Gamut::Rec709));
    }
    #[test]
    fn broken_input_changes_nothing() {
        assert_eq!(judge(&[], 0, Gamut::Rec709), Balance::default());
        let b = judge(&[[f32::NAN; 3]; 64], 8, Gamut::Rec709);
        assert!(b.temp == 0.0 && b.exposure.is_finite());
    }
}
