//! The grain of a picture, so that a grey that is noisy is still one grey: how far it throws a place in the light and in the plane of colours, the
//! picture with what is alike but for the grain taken together, and what is left of it, by which the search for neutral surfaces looks wider.
use super::{MID, Plane, TONES, tone};

/// How far grain moves a place, per tone: stops of light, mired, tint units.
#[derive(Clone, Debug, Default)]
pub(super) struct Grain {
    pub by: [[f32; 3]; TONES],
    /// Per cent of the light, alike in every channel.
    pub level: f32,
}
/// What one per cent of grain that is alike in every channel does to a grey: stops, mired, tint units. In a wide gamut it is twice what it is in Rec.709.
fn white(plane: &Plane) -> [f32; 3] {
    let of = |c: [f32; 3]| plane.at(c).map_or([0.0; 3], |p| [(p[2] / MID).log2(), p[0], p[1]]);
    let grey = of([MID; 3]);
    let mut sum = [0f32; 3];
    for c in 0..3 {
        let mut one = [MID; 3];
        one[c] *= 1.01;
        let moved = of(one);
        sum = [0, 1, 2].map(|k| sum[k] + (moved[k] - grey[k]).powi(2));
    }
    sum.map(|v| v.sqrt().max(1e-6))
}
/// Light and the two directions of colour may differ by this.
const ALIKE: f32 = 2.0;
/// And tones from each other.
const TONE: [f32; 2] = [0.7, 1.4];
/// Below the first nothing is done (every picture is drawn a little finer than it is looked at), from the second on all of it.
const DONE: [f32; 2] = [0.5, 1.0];
/// Pairs of places that a tone needs.
const FEW: usize = 150;
/// The fifth of the differences that is smallest; where that lies for a Gaussian.
const LEAST: f32 = 0.2;
const QUANTILE: f32 = 0.253_347;
/// What is alike: within so many times the grain, this many places around.
const RANGE: f32 = 3.0;
const REACH: usize = 5;

impl Grain {
    /// From places beside each other and one apart: what is drawn differs more the further they are apart, grain as much.
    pub fn of(pts: &[Option<[f32; 3]>], w: usize, plane: &Plane, key: f32) -> Grain {
        let white = white(plane);
        let mut n = [usize::MAX; TONES];
        let mut seen = [[[0f32; 3]; TONES]; 2];
        for (lag, seen) in (1..).zip(&mut seen) {
            let mut d: Vec<[Vec<f32>; 3]> = (0..TONES).map(|_| Default::default()).collect();
            for (i, p) in pts.iter().enumerate() {
                let Some(p) = p else { continue };
                let s = (p[2] / MID).log2();
                for j in [(i % w + lag < w).then_some(i + lag), (i + w * lag < pts.len()).then_some(i + w * lag)].into_iter().flatten() {
                    let Some(q) = pts[j] else { continue };
                    let t = (q[2] / MID).log2();
                    let Some(b) = tone(0.5 * (s + t), key) else { continue };
                    for (v, x) in d[b].iter_mut().zip([t - s, q[0] - p[0], q[1] - p[1]]) {
                        v.push(x.abs())
                    }
                }
            }
            for (b, v) in d.iter_mut().enumerate() {
                n[b] = n[b].min(v[0].len());
                for (v, out) in v.iter_mut().zip(&mut seen[b]).filter(|(v, _)| v.len() >= FEW) {
                    let k = (v.len() as f32 * LEAST) as usize;
                    *out = *v.select_nth_unstable_by(k, f32::total_cmp).1 / (QUANTILE * std::f32::consts::SQRT_2);
                }
            }
        }
        // what would be left of the difference at no distance, as per cent of grain, squared
        let left = |b: usize, c: usize| (2.0 * seen[0][b][c].powi(2) - seen[1][b][c].powi(2)) / white[c].powi(2);
        let known: Vec<usize> = (0..TONES).filter(|b| n[*b] >= FEW).collect();
        let all: f32 = known.iter().map(|b| n[*b] as f32).sum();
        // the tone in the middle: what is drawn finely is in some of them
        let middle = |c: usize| {
            let mut v: Vec<(f32, f32)> = known.iter().map(|b| (left(*b, c), n[*b] as f32)).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut acc = 0.0;
            let half = |x: &&(f32, f32)| {
                acc += x.1;
                acc >= 0.5 * all
            };
            v.iter().find(half).map_or(0.0, |x| x.0)
        };
        // it is in both directions of colour (light differs by what is drawn, too)
        let level = middle(1).min(middle(2)).max(0.0).sqrt();
        let t = super::ramp(DONE[0], DONE[1], level);
        let mut g = Grain { level: level * t * t * (3.0 - 2.0 * t), ..Default::default() };
        for (b, by) in g.by.iter_mut().enumerate() {
            let known = n[b] >= FEW;
            let own = if known { left(b, 1).min(left(b, 2)).max(0.0).sqrt() } else { g.level };
            let k = own.clamp(TONE[0] * g.level, TONE[1] * g.level);
            for c in 0..3 {
                let x = if known && c > 0 { left(b, c).max(0.0).sqrt().clamp(k / ALIKE, k * ALIKE) } else { k };
                by[c] = x * white[c];
            }
        }
        g
    }
    /// The places with what is alike but for the grain taken together, and how much of the grain is left in them.
    pub fn out_of(&self, px: &[[f32; 3]], w: usize, plane: &Plane, pts: &[Option<[f32; 3]>], key: f32) -> (Vec<Option<[f32; 3]>>, Grain) {
        if self.level == 0.0 {
            return (pts.to_vec(), Grain::default());
        }
        let h = px.len() / w;
        let s: Vec<f32> = pts.iter().map(|p| p.map_or(-99.0, |p| (p[2] / MID).log2())).collect();
        let mut left = [[0f64; 2]; TONES];
        let mut soft = Vec::with_capacity(pts.len());
        for (i, p) in pts.iter().enumerate() {
            let Some(p) = p else {
                soft.push(None);
                continue;
            };
            let b = tone(s[i], key).unwrap_or(if s[i] < key { 0 } else { TONES - 1 });
            let r = self.by[b].map(|v| 1.0 / (RANGE * v).max(1e-6));
            let (x, y) = (i % w, i / w);
            let (mut sum, mut all, mut squares) = ([0f32; 3], 0f32, 0f32);
            for yy in y.saturating_sub(REACH)..=(y + REACH).min(h - 1) {
                for j in yy * w + x.saturating_sub(REACH)..=yy * w + (x + REACH).min(w - 1) {
                    let a = (s[j] - s[i]) * r[0];
                    let Some(q) = pts[j].filter(|_| a.abs() < 5.5) else { continue };
                    let e = a * a + ((q[0] - p[0]) * r[1]).powi(2) + ((q[1] - p[1]) * r[2]).powi(2);
                    if e < 30.0 {
                        let k = (-0.5 * e).exp();
                        for (s, v) in sum.iter_mut().zip(px[j]) {
                            *s += k * v;
                        }
                        (all, squares) = (all + k, squares + k * k);
                    }
                }
            }
            left[b][0] += (squares / (all * all)) as f64;
            left[b][1] += 1.0;
            soft.push(plane.at(sum.map(|v| v / all)));
        }
        let mut g = self.clone();
        for (by, l) in g.by.iter_mut().zip(left) {
            // of the mean of so many, and of what is drawn towards the place itself
            let k = (1.0 / (1.0 + RANGE * RANGE)).powi(2) + if l[1] > 0.0 { (l[0] / l[1]) as f32 } else { 0.0 };
            by.iter_mut().for_each(|v| *v *= k.sqrt());
        }
        (soft, g)
    }
}
