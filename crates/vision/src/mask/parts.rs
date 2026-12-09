//! Parts of faces as masks: eyes, brows, lips and teeth, from the points that the system finds on a face. What is between the lips is told by its colour.
use super::{Mask, Subject};
use crate::frames::Picture;
use crate::landmarks::{self as lm, Part};
use pn_base::*;
use rayon::prelude::*;

/// Places of a picture in its pixels.
pub(super) type P = [f32; 2];
pub(super) fn mid(v: &[P]) -> P {
    let n = v.len().max(1) as f32;
    [v.iter().map(|p| p[0]).sum::<f32>() / n, v.iter().map(|p| p[1]).sum::<f32>() / n]
}
pub(super) fn add(a: P, b: P, k: f32) -> P {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}
/// How far a place is inside of a closed line (negative: outside), in pixels.
pub(super) fn depth(q: P, v: &[P]) -> f32 {
    let (mut d, mut inside) = (f32::MAX, false);
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        d = d.min(super::away(q, a, b));
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside
        }
    }
    if inside { d } else { -d }
}
fn soft(d: f32, rim: f32) -> f32 {
    (d / rim.max(1.0) + 0.5).clamp(0.0, 1.0)
}
pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub(super) struct Face {
    pub(super) p: Vec<P>,
    /// Between the eyes; from one to the other; down the face (as long).
    pub(super) eyes: P,
    pub(super) across: P,
    pub(super) down: P,
}
impl Face {
    pub(super) fn of(p: &[[f32; 2]], w: f32, h: f32) -> Face {
        let p: Vec<P> = p.iter().map(|v| [v[0] * w, v[1] * h]).collect();
        let get = |q: &Part| mid(&p[q.0..q.0 + q.1]);
        let (a, b) = (get(&lm::LEFT_EYE), get(&lm::RIGHT_EYE));
        let across = [b[0] - a[0], b[1] - a[1]];
        Face { eyes: mid(&[a, b]), across, down: [-across[1], across[0]], p }
    }
    pub(super) fn part(&self, q: &Part) -> &[P] {
        &self.p[q.0..q.0 + q.1]
    }
    /// Distance of the eyes.
    pub(super) fn unit(&self) -> f32 {
        self.across[0].hypot(self.across[1]).max(1.0)
    }
    /// The whole face: its contour, and over the brows as high as a forehead is.
    pub(super) fn outline(&self) -> Vec<P> {
        let mut v = self.part(&lm::CONTOUR).to_vec();
        let (l, r) = (v[0], v[v.len() - 1]);
        let (c, half) = (mid(&[l, r]), [(r[0] - l[0]) * 0.5, (r[1] - l[1]) * 0.5]);
        // up from where the contour ends: as far as the brows are from the tip of the nose
        let brows = mid(&[mid(self.part(&lm::LEFT_BROW)), mid(self.part(&lm::RIGHT_BROW))]);
        let along = |p: P| ((p[0] - c[0]) * self.down[0] + (p[1] - c[1]) * self.down[1]) / self.unit();
        let up = -(along(brows) - 0.72 * self.unit()).min(-0.5 * self.unit());
        let dir = [-self.down[0] / self.unit(), -self.down[1] / self.unit()];
        v.extend((1..12).map(|i| {
            let a = std::f32::consts::PI * i as f32 / 12.0;
            add(add(c, half, a.cos()), dir, up * a.sin())
        }));
        v
    }
}
/// What of a face is no skin: eyes, brows and lips.
pub(super) struct Features {
    eyes: [Vec<P>; 2],
    brows: [Vec<P>; 2],
    lips: Vec<P>,
    unit: f32,
    /// Down the face, one long.
    down: P,
    /// Along each brow: how light the skin above and below it is; and how much darker than that its hair is.
    skin: [[[f32; 2]; ALONG]; 2],
    hair: [f32; 2],
}
const ALONG: usize = 24;
/// How far above and below a brow there is skin, in distances of the eyes.
const ABOVE: f32 = 0.17;
const BELOW: f32 = 0.11;
impl Features {
    pub fn of(p: &Picture, f: &Face) -> Features {
        let (u, part) = (f.unit(), |q: &Part| f.part(q).to_vec());
        let mut o = Features { eyes: [part(&lm::LEFT_EYE), part(&lm::RIGHT_EYE)], brows: [part(&lm::LEFT_BROW), part(&lm::RIGHT_BROW)], lips: part(&lm::LIPS), unit: u, down: f.down.map(|v| v / u), skin: [[[0.0; 2]; ALONG]; 2], hair: [0.0; 2] };
        let light = |q: P, r: f32| {
            let v: Vec<f32> = (-2..=2).flat_map(|b| (-2..=2).map(move |a| (a, b))).map(|(a, b)| [q[0] + a as f32 * r * 0.5, q[1] + b as f32 * r * 0.5]).filter(|q| q[0] >= 0.0 && q[1] >= 0.0 && q[0] < p.w as f32 && q[1] < p.h as f32).map(|q| colour(p, q[0] as u32, q[1] as u32)[2]).collect();
            v.iter().sum::<f32>() / v.len().max(1) as f32
        };
        for i in 0..2 {
            for t in 0..ALONG {
                let q = o.on(i, t as f32 / (ALONG - 1) as f32);
                o.skin[i][t] = [light(add(q, o.down, -ABOVE * u), 0.04 * u), light(add(q, o.down, BELOW * u), 0.02 * u)]
            }
            let mut v: Vec<f32> = (0..ALONG).flat_map(|t| (-6..=6).map(move |d| (t, d))).map(|(t, d)| add(o.on(i, t as f32 / (ALONG - 1) as f32), o.down, d as f32 * 0.01 * u)).map(|q| o.dark(p, i, q)).collect();
            v.sort_by(f32::total_cmp);
            o.hair[i] = v[v.len() * 85 / 100]
        }
        o
    }
    /// A place along a brow, 0 to 1.
    fn on(&self, i: usize, t: f32) -> P {
        let v = &self.brows[i];
        let x = t.clamp(0.0, 1.0) * (v.len() - 1) as f32;
        let k = (x as usize).min(v.len() - 2);
        add(v[k], [v[k + 1][0] - v[k][0], v[k + 1][1] - v[k][1]], x - k as f32)
    }
    /// How far along a brow a place is, and how far below its line, in distances of the eyes.
    fn at_brow(&self, i: usize, q: P) -> (f32, f32) {
        let v = &self.brows[i];
        let mut best = (f32::MAX, 0.0, 0.0);
        for (k, s) in v.windows(2).enumerate() {
            let (d, e) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [q[0] - s[0][0], q[1] - s[0][1]]);
            let n = (d[0] * d[0] + d[1] * d[1]).max(1e-6);
            let t = ((e[0] * d[0] + e[1] * d[1]) / n).clamp(0.0, 1.0);
            let o = [e[0] - d[0] * t, e[1] - d[1] * t];
            let far = o[0].hypot(o[1]);
            if far < best.0 {
                best = (far, (k as f32 + t) / (v.len() - 1) as f32, o[0] * self.down[0] + o[1] * self.down[1])
            }
        }
        (best.1, if best.2 < 0.0 { -best.0 } else { best.0 } / self.unit)
    }
    /// How much darker a place is than the skin above and below the brow there.
    fn dark(&self, p: &Picture, i: usize, q: P) -> f32 {
        if q[0] < 0.0 || q[1] < 0.0 || q[0] >= p.w as f32 || q[1] >= p.h as f32 {
            return 0.0;
        }
        let (t, d) = self.at_brow(i, q);
        let [a, b] = self.skin[i][(t * (ALONG - 1) as f32).round() as usize];
        let k = ((d + ABOVE) / (ABOVE + BELOW)).clamp(0.0, 1.0);
        // (single hairs are light between dark)
        let r = self.unit * 0.012;
        let light = [[0.0, 0.0], [r, 0.0], [-r, 0.0], [0.0, r], [0.0, -r]].iter().map(|o| colour(p, (q[0] + o[0]).max(0.0) as u32, (q[1] + o[1]).max(0.0) as u32)[2]).sum::<f32>() / 5.0;
        1.0 - light / (a + (b - a) * k).max(0.02)
    }
    fn band(&self, i: usize, q: P) -> f32 {
        let (_, d) = self.at_brow(i, q);
        smooth(0.0, 0.03, if d < 0.0 { 0.125 + d } else { 0.09 - d })
    }
    /// A place belongs to one of them, as far as its place says.
    pub fn has(&self, q: P) -> bool {
        self.eyes.iter().any(|e| depth(q, e) > -0.05 * self.unit) || depth(q, &self.lips) > -0.04 * self.unit || (0..2).any(|i| self.band(i, q) > 0.3)
    }
    /// How much of a place is hair of a brow.
    pub fn brows(&self, p: &Picture, q: P) -> f32 {
        (0..2)
            .map(|i| {
                let a = self.band(i, q);
                if a <= 0.0 || self.hair[i] < 0.07 { 0.0 } else { a * smooth(0.3, 0.7, self.dark(p, i, q) / self.hair[i]) }
            })
            .fold(0.0, f32::max)
    }
    /// How much of a place is one of them.
    pub fn at(&self, p: &Picture, q: P) -> f32 {
        let rim = (self.unit * 0.02).max(1.5);
        let eyes = self.eyes.iter().map(|e| soft(depth(q, e) + self.unit * 0.02, rim)).fold(0.0, f32::max);
        eyes.max(soft(depth(q, &self.lips) + self.unit * 0.01, rim)).max(self.brows(p, q))
    }
}
/// Colour without brightness, and brightness (0..1).
pub(super) fn colour(p: &Picture, x: u32, y: u32) -> [f32; 3] {
    let q = ((y.min(p.h - 1) * p.w + x.min(p.w - 1)) * 4) as usize;
    let [b, g, r] = [0, 1, 2].map(|k| p.bgra[q + k] as f32 / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let n = (r + g + b).max(0.06);
    [r / n, b / n, y]
}
/// A colour that skin may have, of whomever: in the shade of a lamp as well as in the sun, and not only skin.
pub(super) fn skin_like(c: [f32; 3]) -> bool {
    (0.365..0.6).contains(&c[0]) && c[1] < 0.31 && c[0] > 1.06 * (1.0 - c[0] - c[1]) && c[2] > 0.03
}
/// Mean and spread of what lies around some places.
pub(super) fn typical(p: &Picture, at: &[P], r: f32) -> ([f32; 3], [f32; 3]) {
    let mut v: Vec<[f32; 3]> = vec![];
    for c in at {
        for j in -6..=6 {
            for i in -6..=6 {
                let q = [c[0] + i as f32 * r / 6.0, c[1] + j as f32 * r / 6.0];
                if q[0] >= 0.0 && q[1] >= 0.0 && q[0] < p.w as f32 && q[1] < p.h as f32 {
                    v.push(colour(p, q[0] as u32, q[1] as u32))
                }
            }
        }
    }
    let one = |k: usize| {
        let mut x: Vec<f32> = v.iter().map(|c| c[k]).collect();
        x.sort_by(f32::total_cmp);
        let of = |q: f32| x.get((x.len() as f32 * q) as usize).copied().unwrap_or(0.0);
        (of(0.5), (of(0.84) - of(0.16)) * 0.5)
    };
    let a = [one(0), one(1), one(2)];
    (a.map(|x| x.0), a.map(|x| x.1))
}
/// Of masks of faces (one for each that `landmarks::look_at_photo` finds) the one of whoever is at a place; or what can be told of them without a face. None: nothing.
pub(super) fn of_one(p: &Picture, masks: Vec<Mask>, of: Subject, q: [f32; 2]) -> Result<Option<Mask>> {
    let (w, h) = (p.w as f32, p.h as f32);
    let faces: Vec<Face> = lm::look_at_photo(p)?.iter().map(|f| Face::of(f, w, h)).collect();
    let all = super::figure::each(p)?;
    let who = super::who::at(&all, q);
    let k = match who {
        Some(i) => (0..faces.len()).map(|k| (k, all[i].1.at([faces[k].eyes[0] / w, faces[k].eyes[1] / h]))).filter(|x| x.1 > 0.5).max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0),
        // (so near that nobody is seen as a whole)
        None => faces.iter().position(|f| depth([q[0] * w, q[1] * h], &f.outline()) > 0.0),
    };
    match (k, who) {
        (Some(k), _) => Ok(masks.into_iter().nth(k)),
        (None, Some(i)) if super::behind::tells(of) => super::behind::one(p, &all[i].1, &crate::apple::bodies(p)?, of),
        _ => Ok(None),
    }
}
/// One mask per face: eyes, brows, lips, teeth.
pub(super) fn find(p: &Picture, of: Subject, photo: bool) -> Result<Vec<Mask>> {
    Ok(if photo { lm::look_at_photo(p)? } else { lm::look(p)? }.iter().map(|f| one(p, &Face::of(f, p.w as f32, p.h as f32), of)).collect())
}
fn one(p: &Picture, f: &Face, of: Subject) -> Mask {
    let (u, of_one) = (f.unit(), of);
    let rim = (u * 0.02).max(1.5);
    let eyes = [f.part(&lm::LEFT_EYE), f.part(&lm::RIGHT_EYE)];
    let brows = [f.part(&lm::LEFT_BROW), f.part(&lm::RIGHT_BROW)];
    let (lips, mouth) = (f.part(&lm::LIPS), f.part(&lm::MOUTH));
    let features = Features::of(p, f);
    let inside = |q: P, v: &[P], grow: f32| soft(depth(q, v) + grow, rim);
    let area: Vec<P> = match of {
        Subject::Eyes => eyes.concat(),
        Subject::Brows => brows.concat(),
        _ => lips.to_vec(),
    };
    let edge = |k: usize, m: fn(f32, f32) -> f32, s: f32, d: f32| area.iter().map(|p| p[k]).fold(s, m) + d;
    let wide = u * 0.15 + 2.0;
    let (x0, x1) = (edge(0, f32::min, f32::MAX, -wide).max(0.0) as u32, edge(0, f32::max, 0.0, wide).clamp(0.0, p.w as f32) as u32);
    let (y0, y1) = (edge(1, f32::min, f32::MAX, -wide).max(0.0) as u32, edge(1, f32::max, 0.0, wide).clamp(0.0, p.h as f32) as u32);
    let mut m = Mask::empty(p.w, p.h);
    // how bright what is between the lips is, where it is brightest; and the colour of the lips, halfway between their edges
    let top = {
        let mut v: Vec<f32> = vec![];
        for y in (y0..y1).step_by(2) {
            v.extend((x0..x1).step_by(2).filter(|x| depth([*x as f32, y as f32], mouth) > 0.0).map(|x| colour(p, x, y)[2]))
        }
        v.sort_by(f32::total_cmp);
        v.get(v.len() * 9 / 10).copied().unwrap_or(1.0)
    };
    let near = |q: P| mouth.iter().copied().min_by(|a, b| (a[0] - q[0]).hypot(a[1] - q[1]).total_cmp(&(b[0] - q[0]).hypot(b[1] - q[1]))).unwrap_or(q);
    let halfway: Vec<P> = lips.iter().map(|q| add(*q, { let m = near(*q); [m[0] - q[0], m[1] - q[1]] }, 0.4)).collect();
    let (red, _) = typical(p, &halfway, u * 0.02);
    // teeth are lighter than the lips and of less colour; what lies between teeth above and below is the mouth too, as it is told from left to right
    let (along, down) = (f.across.map(|v| v / u), f.down.map(|v| v / u));
    let o = mid(lips);
    let tooth = |q: P| { let c = colour(p, q[0] as u32, q[1] as u32); smooth(0.02, 0.05, red[0] - c[0]) * smooth(0.15, 0.4, (c[2] - red[2]) / (top - red[2]).max(0.04)) };
    let columns: Vec<(f32, f32)> = (0..64)
        .map(|i| {
            let a = (i as f32 + 0.5) / 64.0 * 2.4 - 1.2;
            let at = |d: i32| add(add(o, along, a * u), down, d as f32 * 0.0125 * u);
            // from the middle of the mouth (of the lips, beside it) up and down, as far as teeth go on
            let of = |v: &[P]| { let (mut n, mut s) = (0, 0); (-48..=48).filter(|d| depth(at(*d), v) > 0.0).for_each(|d| { n += 1; s += d }); (n > 0).then(|| s / n) };
            let Some(m) = of(mouth).or_else(|| of(lips)).filter(|_| matches!(of_one, Subject::Lips | Subject::Teeth)) else { return (f32::MAX, f32::MIN) };
            let is = |d: i32| { let q = at(d); q[0] > 0.0 && q[1] > 0.0 && depth(q, lips) > rim && tooth(q) > 0.5 };
            let Some(first) = (0..6).flat_map(|k| [m + k, m - k]).find(|d| is(*d)) else { return (f32::MAX, f32::MIN) };
            // (a gap between two teeth is narrow)
            let end = |s: i32| { let (mut d, mut gap) = (first, 0); for k in 1..60 { if is(first + s * k) { (d, gap) = (first + s * k, 0) } else { gap += 1 } if gap > 2 { break } } d };
            // (the lower lip shines like teeth: it begins where the mouth ends)
            let low = (-48..=48).filter(|d| depth(at(*d), mouth) > 0.0).max().map_or(m + 5, |d| d + 1);
            (end(-1) as f32 * 0.0125, end(1).min(low) as f32 * 0.0125)
        })
        .collect();
    let between = |q: P| {
        let v = [q[0] - o[0], q[1] - o[1]];
        let (a, d) = ((v[0] * along[0] + v[1] * along[1]) / u, (v[0] * down[0] + v[1] * down[1]) / u);
        let i = ((a + 1.2) / 2.4 * 64.0) as i32;
        let (lo, hi) = (i - 1..=i + 1).filter(|i| (0..64).contains(i)).map(|i| columns[i as usize]).fold((f32::MAX, f32::MIN), |m, c| (m.0.min(c.0), m.1.max(c.1)));
        if lo > hi { 0.0 } else { smooth(-0.02, 0.01, (d - lo).min(hi - d)) }
    };
    m.v.par_chunks_mut(p.w as usize).enumerate().filter(|r| (y0..y1).contains(&(r.0 as u32))).for_each(|(y, row)| {
        for x in x0..x1 {
            let q = [x as f32 + 0.5, y as f32 + 0.5];
            let v = match of {
                Subject::Eyes => eyes.iter().map(|e| inside(q, e, u * 0.01)).fold(0.0, f32::max),
                Subject::Brows => features.brows(p, q),
                Subject::Lips => { let a = inside(q, lips, 0.0) * (1.0 - inside(q, mouth, 0.0)); if a > 0.0 { a * (1.0 - between(q)) } else { 0.0 } }
                _ => {
                    let a = inside(q, mouth, u * 0.01).max(between(q));
                    let c = if a > 0.0 { colour(p, x, y as u32) } else { [0.0; 3] };
                    // bright, and of less colour than the lips
                    a * smooth(0.45, 0.7, c[2] / top.max(0.05)) * (1.0 - smooth(0.42, 0.5, c[0]))
                }
            };
            row[x as usize] = (v * 255.0).round() as u8
        }
    });
    m
}
