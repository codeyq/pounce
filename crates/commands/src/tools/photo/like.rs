//! What makes a photo that Pounce developed look like the picture that its camera made of it: exposure, a tone curve, and what happens to hues, to their saturation and
//! their lightness, as curves of a node, so that a person goes on from there. Both pictures are laid on each other (`Laid`) in small patches; a camera sharpens and lightens by
//! places, so no patch is held to be exact, and where nothing is known of a hue it stays near what it is. No colour may become another one: no curve falls, what red and blue differ by is
//! said by greys, and a hue is turned by so much at most (`Job::keep_hues`), also one that the photo does not have.
use crate::key_pick::{KeyColor, key_bright};
use pn_color::curve::{bake_curve, eval_curve};
use pn_color::{ColorSpace, DrtParams, Gamut};

/// A patch of both pictures.
#[derive(Clone, Copy, Debug)]
pub struct Patch {
    /// Ours, as it reaches the node.
    pub ours: [f32; 3],
    /// The camera's (`even`).
    pub want: [f64; 3],
    pub weight: f64,
    /// How much its colour says, 0 to 1: one that the camera could not show brighter says less. 0: it is no place, and says only how dark what is darkest is (`darkest`); these come last.
    pub colour: f64,
}
/// The node: stops, and the points of its curves (none: it does nothing).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Like {
    pub exposure: f32,
    pub y: Vec<[f32; 2]>,
    pub r: Vec<[f32; 2]>,
    pub g: Vec<[f32; 2]>,
    pub b: Vec<[f32; 2]>,
    pub hue_hue: Vec<[f32; 2]>,
    pub hue_sat: Vec<[f32; 2]>,
    pub hue_lum: Vec<[f32; 2]>,
    pub lum_sat: Vec<[f32; 2]>,
}
const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];
fn luma(c: [f64; 3]) -> f64 {
    (0..3).map(|k| c[k] * LUMA[k]).sum()
}
/// Light of Rec.709 (1 = white) in CIE L*a*b* (CIE 15:2018, 8.2.1), white D65.
pub fn lab(light: [f64; 3]) -> [f64; 3] {
    let m = [[0.4123908, 0.3575843, 0.1804808], [0.2126390, 0.7151687, 0.0721923], [0.0193308, 0.1191948, 0.9505322]];
    let f = |row: usize| {
        let white: f64 = m[row].iter().sum();
        let t = (0..3).map(|k| m[row][k] * light[k]).sum::<f64>() / white;
        if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 }
    };
    let (x, y, z) = (f(0), f(1), f(2));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// The same light by its L* and by the a and b of OKLab, about as large as those of CIE L*a*b*. There blue that gets paler goes to violet while its hue is said to be the same: a sky that
/// the display cannot show as strong as the camera did would be violet.
pub fn even(light: [f64; 3]) -> [f64; 3] {
    let [a, b] = oklab(light);
    [lab(light)[0], 350.0 * a, 350.0 * b]
}
/// The a and b of light of Rec.709 in OKLab.
fn oklab(l: [f64; 3]) -> [f64; 2] {
    let r = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]].map(|m| (0..3).map(|k| m[k] * l[k]).sum::<f64>().max(0.0).cbrt());
    [1.9779984951 * r[0] - 2.4285922050 * r[1] + 0.4505937099 * r[2], 0.0259040371 * r[0] + 0.7827717662 * r[1] - 0.8086757660 * r[2]]
}

// ------------------------------------------------------------------ patches
/// A picture, row by row: codes of the space of the node, or light of Rec.709 (1 is white).
pub struct Grid<'a> {
    pub w: usize,
    pub h: usize,
    pub at: &'a (dyn Fn(usize) -> [f32; 3] + Sync),
}
impl Grid<'_> {
    /// The pixels from and to of what it is wide and high; one at least.
    fn cut([a, b]: [f64; 2], len: usize) -> std::ops::Range<usize> {
        let [a, b] = [a, b].map(|v| (v * len as f64 + 1e-6).max(0.0) as usize);
        let a = a.min(len - 1);
        a..b.clamp(a + 1, len)
    }
    /// The mean light of a part.
    fn mean(&self, x: [f64; 2], y: [f64; 2], light: &dyn Fn(f64) -> f64) -> [f64; 3] {
        let (x, y) = (Self::cut(x, self.w), Self::cut(y, self.h));
        let n = (x.len() * y.len()) as f64;
        let mut s = [0.0; 3];
        y.for_each(|r| x.clone().for_each(|q| { let v = (self.at)(r * self.w + q); (0..3).for_each(|k| s[k] += light(v[k] as f64)) }));
        s.map(|v| v / n)
    }
}
/// Patches across and down.
const ACROSS: usize = 80;
/// Both pictures in patches of light, those first that say something: little changes inside of them, and they are not one of very many of the same colour.
pub fn patches(ours: &Grid, theirs: &Grid, space: ColorSpace) -> Vec<Patch> {
    let laid = Laid::of(ours, theirs, space);
    let long = theirs.w.max(theirs.h);
    let n = |v: usize| (v * ACROSS / long).max(1);
    let (nx, ny) = (n(theirs.w), n(theirs.h));
    // mean light of a patch (from and to of what the picture is wide and high), and how far it differs inside, in stops
    let of = |g: &Grid, x: [f64; 2], y: [f64; 2], light: &dyn Fn(f32) -> f64| -> ([f64; 3], f64) {
        let (xs, ys) = (Grid::cut(x, g.w), Grid::cut(y, g.h));
        let (mut s, mut lo, mut hi, mut k) = ([0.0; 3], f64::MAX, 0f64, 0.0);
        for r in ys {
            for q in xs.clone() {
                let l = (g.at)(r * g.w + q).map(light);
                let v = luma(l).max(0.0) + 0.002;
                (lo, hi, k) = (lo.min(v), hi.max(v), k + 1.0);
                (0..3).for_each(|i| s[i] += l[i]);
            }
        }
        (s.map(|v| v / k), (hi / lo).log2())
    };
    let (mut out, mut kinds) = (Vec::with_capacity(nx * ny), Vec::with_capacity(nx * ny));
    for y in 0..ny {
        for x in 0..nx {
            let (tx, ty) = ([x, x + 1].map(|v| v as f64 / nx as f64), [y, y + 1].map(|v| v as f64 / ny as f64));
            let (ox, oy) = laid.part(tx, ty);
            // (what ours does not have)
            if ox.iter().chain(&oy).any(|v| !(-1e-3..=1.001).contains(v)) {
                continue;
            }
            let (a, da) = of(ours, ox, oy, &|v| space.tf.decode(v as f64));
            let (b, db) = of(theirs, tx, ty, &|v| v.clamp(0.0, 1.0) as f64);
            if a.iter().chain(&b).any(|v| !v.is_finite()) {
                continue;
            }
            let calm = 1.0 / (1.0 + (da.max(db) / 0.5).powi(2));
            let top = b[0].max(b[1]).max(b[2]);
            kinds.push(lab(b).map(|v| (v / 10.0).floor() as i32));
            out.push(Patch { ours: a.map(|v| space.tf.encode(v) as f32), want: even(b), weight: calm, colour: 1.0 - 0.25 * ((top - 0.85) / 0.12).clamp(0.0, 1.0) })
        }
    }
    // a sky counts more than a flower, not a thousand times as much
    let mut many = std::collections::HashMap::new();
    out.iter().zip(&kinds).for_each(|(p, k)| *many.entry(*k).or_insert(0.0) += p.weight);
    let all: f64 = out.len() as f64;
    out.iter_mut().zip(&kinds).for_each(|(p, k)| p.weight *= (all / (many[k] + 0.004 * all)).powf(0.6));
    let sum: f64 = out.iter().map(|p| p.weight).sum::<f64>().max(1e-9);
    out.iter_mut().for_each(|p| p.weight /= sum);
    out.extend(darkest(ours, theirs, &laid, space));
    out
}
/// How much what is darkest counts, beside all patches, where it is lighter than that of the camera by so much (in L*): other photos have their dark from what is at its place. And which
/// shares of a picture it is.
const DARK: f64 = 0.2;
const HAZE: f64 = 1.0;
const DARKEST: [f64; 8] = [0.0, 0.002, 0.005, 0.01, 0.02, 0.04, 0.07, 0.1];
/// What is darkest in both: the shade between leaves, windows, small things, darker than any patch. A camera makes it darker than its patches say, as it does all that is fine. Of its lightness
/// alone, in order of it: the darkest hundredth of ours is the darkest of theirs.
fn darkest(ours: &Grid, theirs: &Grid, laid: &Laid, space: ColorSpace) -> Vec<Patch> {
    let to = space.gamut.to(Gamut::Rec709);
    let long = theirs.w.max(theirs.h);
    let n = |v: usize| (v * 4 * ACROSS / long).max(1);
    let (nx, ny) = (n(theirs.w), n(theirs.h));
    let (mut a, mut b): (Vec<[f64; 3]>, Vec<[f64; 3]>) = Default::default();
    for i in 0..nx * ny {
        let (tx, ty) = ([i % nx, i % nx + 1].map(|v| v as f64 / nx as f64), [i / nx, i / nx + 1].map(|v| v as f64 / ny as f64));
        let (ox, oy) = laid.part(tx, ty);
        if ox.iter().chain(&oy).any(|v| !(0.0..=1.0).contains(v)) {
            continue;
        }
        let (p, q) = (ours.mean(ox, oy, &|v| space.tf.decode(v)), theirs.mean(tx, ty, &|v| v.clamp(0.0, 1.0)));
        if p.iter().chain(&q).all(|v| v.is_finite()) {
            a.push(p);
            b.push(q)
        }
    }
    a.sort_by(|x, y| luma(to.apply(*x)).total_cmp(&luma(to.apply(*y))));
    b.sort_by(|x, y| luma(*x).total_cmp(&luma(*y)));
    let mean = |v: &[[f64; 3]]| [0, 1, 2].map(|k| v.iter().map(|c| c[k]).sum::<f64>() / v.len() as f64);
    let at = |share: f64| (share * a.len() as f64) as usize;
    let weight = DARK / (DARKEST.len() - 1) as f64;
    DARKEST.windows(2).filter(|w| at(w[1]) > at(w[0])).map(|w| Patch { ours: mean(&a[at(w[0])..at(w[1])]).map(|v| space.tf.encode(v) as f32), want: lab(mean(&b[at(w[0])..at(w[1])])), weight, colour: 0.0 }).collect()
}

/// Where the camera's picture is in ours. A camera makes straight what its lens bends, and cuts off what is left over, each in its own way; what developed ours does so in another, or not at
/// all. Often it is one of a hundred at the edges; the picture of a drone may be the inner nine tenths. Patches of other places are of other things, and what is dark and what is bright would
/// be held for each other: a fit of them has no black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    /// How much of ours it shows, across and down; how far its middle is from that of ours; how much further out is what is far out.
    v: [f64; 5],
    /// Width and height, as shares of what it is from corner to corner.
    shape: [f64; 2],
}
impl Laid {
    const SAME: [f64; 5] = [1.0, 1.0, 0.0, 0.0, 0.0];
    /// How far it goes.
    const MOST: [(f64, f64); 5] = [(0.7, 1.15), (0.7, 1.15), (-0.1, 0.1), (-0.1, 0.1), (-0.15, 0.15)];
    /// The place in ours of one in theirs: 0 is the middle, 0.5 an edge.
    fn at(&self, x: f64, y: f64) -> [f64; 2] {
        let (v, far) = (&self.v, 4.0 * ((x * self.shape[0]).powi(2) + (y * self.shape[1]).powi(2)));
        let k = 1.0 + v[4] * (far - 0.4);
        [x * v[0] * k + v[2], y * v[1] * k + v[3]]
    }
    /// The same of a patch: from and to of the width, and of the height.
    fn part(&self, x: [f64; 2], y: [f64; 2]) -> ([f64; 2], [f64; 2]) {
        let m = self.at(0.5 * (x[0] + x[1]) - 0.5, 0.5 * (y[0] + y[1]) - 0.5);
        let of = |k: usize, a: [f64; 2]| [-0.5, 0.5].map(|e| m[k] + 0.5 + e * (a[1] - a[0]) * self.v[k]);
        (of(0, x), of(1, y))
    }
    /// Found by what is fine in both. Where nothing is (a sky, fog), or nothing lies better, they lie as they are.
    pub fn of(ours: &Grid, theirs: &Grid, space: ColorSpace) -> Laid {
        use rayon::prelude::*;
        let across = (theirs.w as f64).hypot(theirs.h as f64);
        let same = Laid { v: Self::SAME, shape: [theirs.w as f64 / across, theirs.h as f64 / across] };
        let fine = |n: usize| (Fine::of(ours, n, &|v| space.tf.decode(v)), Fine::of(theirs, n, &|v| v));
        // (what is nearer to how they are is the likelier one)
        let far = |v: &[f64; 5]| 0.25 * (0..5).map(|k| (v[k] - Self::SAME[k]).abs()).sum::<f64>() + (v[0] - v[1]).abs();
        let of = |(a, b): &(Fine, Fine), v: [f64; 5]| b.alike(a, &Laid { v, ..same }) - far(&v);
        let coarse = fine(80);
        let tries: Vec<[f64; 5]> = (0..16).flat_map(|s| (-4..=4).flat_map(move |x| (-4..=4).map(move |y| [0.8 + 0.02 * s as f64, 0.8 + 0.02 * s as f64, 0.0125 * x as f64, 0.0125 * y as f64, 0.0]))).collect();
        let first = tries.par_iter().map(|v| (of(&coarse, *v), *v)).reduce(|| (f64::MIN, Self::SAME), |a, b| if b.0 > a.0 { b } else { a }).1;
        let fine = fine(160);
        let nearest = |mut v: [f64; 5]| {
            let (mut now, mut step) = (of(&fine, v), 0.008);
            while step > 0.0009 {
                let mut better = false;
                for k in 0..5 {
                    for by in [-step, step] {
                        let mut w = v;
                        w[k] = (w[k] + by).clamp(Self::MOST[k].0, Self::MOST[k].1);
                        let s = of(&fine, w);
                        if s > now + 1e-5 {
                            (v, now, better) = (w, s, true)
                        }
                    }
                }
                if !better {
                    step *= 0.5
                }
            }
            (now, v)
        };
        let (a, b) = rayon::join(|| nearest(first), || nearest(Self::SAME));
        let (best, v) = if a.0 > b.0 { a } else { b };
        if best > 0.3 && best > of(&fine, Self::SAME) + 0.01 { Laid { v, ..same } } else { same }
    }
}
/// What is fine in a picture, a small one: how many stops a place is brighter than what is around it.
struct Fine {
    w: usize,
    h: usize,
    v: Vec<f32>,
}
impl Fine {
    fn of(g: &Grid, long: usize, light: &dyn Fn(f64) -> f64) -> Fine {
        let k = (long as f64 / g.w.max(g.h) as f64).min(1.0);
        let (w, h) = (((g.w as f64 * k).round() as usize).max(1), ((g.h as f64 * k).round() as usize).max(1));
        let stops = |x: usize, y: usize| {
            let cut = |i: usize, n: usize, len: usize| i * len / n..((i + 1) * len / n).max(i * len / n + 1);
            let (mut s, mut n) = (0.0, 0.0);
            for r in cut(y, h, g.h) {
                for q in cut(x, w, g.w) {
                    let v = luma((g.at)(r * g.w + q).map(|v| v as f64));
                    (s, n) = (s + if v.is_finite() { v } else { 0.0 }, n + 1.0)
                }
            }
            (light(s / n).max(0.0) + 0.005).log2()
        };
        // sums of all that is above and before, for what is around
        let all: Vec<f64> = (0..w * h).map(|i| stops(i % w, i / w)).collect();
        let mut sum = vec![0f64; (w + 1) * (h + 1)];
        for y in 0..h {
            for x in 0..w {
                sum[(y + 1) * (w + 1) + x + 1] = all[y * w + x] + sum[y * (w + 1) + x + 1] + sum[(y + 1) * (w + 1) + x] - sum[y * (w + 1) + x]
            }
        }
        const AROUND: usize = 5;
        let near = |i: usize, n: usize| (i.saturating_sub(AROUND), (i + AROUND + 1).min(n));
        let v = (0..w * h).map(|i| {
            let ((x0, x1), (y0, y1)) = (near(i % w, w), near(i / w, h));
            let s = sum[y1 * (w + 1) + x1] - sum[y0 * (w + 1) + x1] - sum[y1 * (w + 1) + x0] + sum[y0 * (w + 1) + x0];
            (all[i] - s / ((x1 - x0) * (y1 - y0)) as f64) as f32
        }).collect();
        Fine { w, h, v }
    }
    /// How much this and ours, which lies so, are one picture: 1 is all of it, 0 nothing.
    fn alike(&self, ours: &Fine, l: &Laid) -> f64 {
        let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for y in 0..self.h {
            for x in 0..self.w {
                let p = l.at((x as f64 + 0.5) / self.w as f64 - 0.5, (y as f64 + 0.5) / self.h as f64 - 0.5);
                let (u, v) = ((p[0] + 0.5) * ours.w as f64 - 0.5, (p[1] + 0.5) * ours.h as f64 - 0.5);
                if u < 0.0 || v < 0.0 || u > (ours.w - 1) as f64 || v > (ours.h - 1) as f64 {
                    continue;
                }
                let (i, j) = (u as usize, v as usize);
                let (fx, fy, i1, j1) = (u - i as f64, v - j as f64, (i + 1).min(ours.w - 1), (j + 1).min(ours.h - 1));
                let o = |i: usize, j: usize| ours.v[j * ours.w + i] as f64;
                let p = (o(i, j) * (1.0 - fx) + o(i1, j) * fx) * (1.0 - fy) + (o(i, j1) * (1.0 - fx) + o(i1, j1) * fx) * fy;
                let q = self.v[y * self.w + x] as f64;
                (n, a, b, aa, bb, ab) = (n + 1.0, a + p, b + q, aa + p * p, bb + q * q, ab + p * q)
            }
        }
        // (half of it has to be there)
        if n < 0.5 * (self.w * self.h) as f64 {
            return -1.0;
        }
        (ab - a * b / n) / ((aa - a * a / n).max(0.0) * (bb - b * b / n).max(0.0)).sqrt().max(1e-9)
    }
}

// ------------------------------------------------------------------ the node, as the renderer computes it
/// Where the tone curves have their points: stops from middle grey.
const STOPS: [f64; 11] = [-7.5, -5.5, -4.0, -2.75, -1.6, -0.5, 0.6, 1.6, 2.6, 3.6, 4.8];
const HUES: usize = 12;
const LUMS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
const N: usize = STOPS.len();
/// Values: tone, hue to hue, to saturation, to lightness, lightness to saturation, what red and blue differ from the tone by.
const BLOCKS: [usize; 7] = [N, HUES, HUES, HUES, LUMS.len(), N, N];
const COUNT: usize = 3 * N + 3 * HUES + LUMS.len();
const TONE: usize = 0;
const HUE: usize = 1;
const RED: usize = 5;
const BLUE: usize = 6;
/// So much of the tone is of each channel by itself, as it is in a camera: with more contrast there is more colour. The rest is of their brightness.
const EACH: f64 = 0.8;
const fn first(block: usize) -> usize {
    let (mut k, mut n) = (0, 0);
    while k < block {
        n += BLOCKS[k];
        k += 1
    }
    n
}
fn part(i: usize) -> (usize, usize) {
    let k = (0..BLOCKS.len()).rev().find(|k| first(*k) <= i).unwrap_or(0);
    (k, i - first(k))
}
const TABLE: usize = 512;
/// Curves: brightness, hue to hue, to saturation, to lightness, lightness to saturation, red, green, blue.
const KINDS: usize = 8;
/// The curves that a value moves.
fn moves(block: usize) -> &'static [usize] {
    match block {
        TONE => &[0, 5, 6, 7],
        RED => &[5],
        BLUE => &[7],
        1 => &[1],
        2 => &[2],
        3 => &[3],
        _ => &[4],
    }
}
struct Tables([Vec<f32>; KINDS]);
struct Shape {
    stops: [f32; N],
}
impl Shape {
    fn new(space: ColorSpace) -> Shape {
        Shape { stops: STOPS.map(|s| space.tf.encode(0.18 * s.exp2()) as f32) }
    }
    fn points(&self, v: &[f64; COUNT], k: usize) -> Vec<[f32; 2]> {
        let tone = |share: f64, own: Option<usize>| (0..N).map(|j| [self.stops[j], self.stops[j] + (v[j] * share + own.map_or(0.0, |b| v[first(b) + j])) as f32]).collect();
        let hue = |b: usize| (0..HUES).map(|j| [j as f32 / HUES as f32, (0.5 + v[first(b) + j] as f32).clamp(0.0, 1.0)]).collect();
        match k {
            0 => tone(1.0 - EACH, None),
            5 => tone(EACH, Some(RED)),
            6 => tone(EACH, None),
            7 => tone(EACH, Some(BLUE)),
            4 => (0..LUMS.len()).map(|j| [LUMS[j], (0.5 + v[first(4) + j] as f32).clamp(0.0, 1.0)]).collect(),
            k => hue(k),
        }
    }
    fn table(&self, v: &[f64; COUNT], k: usize) -> Vec<f32> {
        let p = self.points(v, k);
        match k {
            0 | 5..=7 => (0..TABLE).map(|i| eval_curve(&p, i as f32 / (TABLE - 1) as f32, false, 0.0)).collect(),
            4 => bake_curve(&p, TABLE, false, Some(0.5)),
            _ => {
                let mut q: Vec<[f32; 2]> = [HUES - 2, HUES - 1].iter().map(|i| [p[*i][0] - 1.0, p[*i][1]]).collect();
                q.extend(&p);
                q.extend(p[..2].iter().map(|x| [x[0] + 1.0, x[1]]));
                (0..=TABLE).map(|i| eval_curve(&q, i as f32 / TABLE as f32, false, 0.5)).collect()
            }
        }
    }
}
fn read(t: &[f32], x: f64) -> f64 {
    let p = x * (t.len() - 1) as f64;
    let i = (p.floor().max(0.0) as usize).min(t.len() - 2);
    let (a, b) = (t[i] as f64, t[i + 1] as f64);
    a + (b - a) * (p - i as f64)
}
fn turned(c: [f64; 3], a: f64) -> [f64; 3] {
    let y = luma(c);
    let (cb, cr) = ((c[2] - y) * 0.5389, (c[0] - y) * 0.6350);
    let (cs, sn) = (a.cos(), a.sin());
    let (r, b) = (y + (cb * sn + cr * cs) / 0.6350, y + (cb * cs - cr * sn) / 0.5389);
    [r, (y - LUMA[0] * r - LUMA[2] * b) / LUMA[1], b]
}
/// A colour on its way: with the exposure, and what its key is.
struct Colour {
    c: [f64; 3],
    key: KeyColor,
    /// How much of a hue it has, as the curves of hue count it.
    has: f64,
}
impl Colour {
    fn new(p: &[f32; 3], space: ColorSpace, to: &pn_color::Mat3, gain: f64) -> Colour {
        let key = key_bright(space, to, *p);
        let x = ((key.s as f64 - 0.02) / 0.18).clamp(0.0, 1.0);
        Colour { c: p.map(|v| space.tf.encode(space.tf.decode(v as f64) * gain)), key, has: x * x * (3.0 - 2.0 * x) }
    }
    /// Where `graded` reads each of the curves.
    fn places(&self, t: [&[f32]; KINDS]) -> [f64; KINDS] {
        let (h, y) = (self.key.h as f64, luma(self.c));
        let d = read(t[0], y) - y;
        [y, h, h, h, (self.key.l as f64).clamp(0.0, 1.0), self.c[0] + d, self.c[1] + d, self.c[2] + d]
    }
    fn graded(&self, t: [&[f32]; KINDS]) -> [f64; 3] {
        self.graded_by(t, KINDS, 0.0)
    }
    /// The same where a curve says so much more.
    fn graded_by(&self, t: [&[f32]; KINDS], which: usize, more: f64) -> [f64; 3] {
        let of = |k: usize, x: f64| read(t[k], x) + if k == which { more } else { 0.0 };
        let (h, y) = (self.key.h as f64, luma(self.c));
        let d = of(0, y) - y;
        let c = [0, 1, 2].map(|k| of(5 + k, self.c[k] + d));
        let k = (1.0 + (of(2, h) * 2.0 - 1.0) * self.has) * of(4, (self.key.l as f64).clamp(0.0, 1.0)) * 2.0;
        let up = (of(3, h) - 0.5) * 0.5 * self.has;
        let c = turned(c, (of(1, h) - 0.5) * (std::f64::consts::TAU / 3.0) * self.has);
        let y = luma(c);
        c.map(|v| y + (v - y) * k + up)
    }
}

// ------------------------------------------------------------------ the fit
impl Like {
    /// What becomes of codes.
    pub fn graded(&self, space: ColorSpace) -> impl Fn([f32; 3]) -> [f64; 3] + use<> {
        let hue = |p: &[[f32; 2]], around: bool| -> Vec<f32> {
            let mut v = bake_curve(p, TABLE, around, Some(0.5));
            if around {
                v.push(v[0])
            }
            v
        };
        let tone = |p: &[[f32; 2]]| (0..TABLE).map(|i| i as f32 / (TABLE - 1) as f32).map(|x| eval_curve(p, x, false, x)).collect();
        let t = [tone(&self.y), hue(&self.hue_hue, true), hue(&self.hue_sat, true), hue(&self.hue_lum, true), hue(&self.lum_sat, false), tone(&self.r), tone(&self.g), tone(&self.b)];
        let (to, gain) = (space.gamut.to(Gamut::Rec709), (self.exposure as f64).exp2());
        move |c| Colour::new(&c, space, &to, gain).graded(std::array::from_fn(|k| t[k].as_slice()))
    }
}
/// What the display shows of the codes of a node.
pub struct Display {
    pub space: ColorSpace,
    pub drt: DrtParams,
}
impl Display {
    /// How bright a grey is that has this code: 0 is black, 1 is white.
    pub fn tone(&self, code: f32) -> f32 {
        let v = self.space.tf.decode(code as f64);
        luma(self.drt.apply([v; 3])) as f32
    }
    /// The light of a grey that has this code, 1 is white.
    pub fn light(&self, code: f32) -> f64 {
        let v = [self.space.tf.decode(code as f64); 3];
        if self.drt.drt == pn_color::Drt::None { self.drt.out.tf.decode(self.drt.apply(v)[1]) } else { self.drt.render(v)[1] }
    }
    pub fn lab(&self, code: [f64; 3]) -> [f64; 3] {
        lab(self.shown(code))
    }
    /// As patches are compared (`even`).
    fn seen(&self, code: [f64; 3]) -> [f64; 3] {
        even(self.shown(code))
    }
    /// Light of Rec.709.
    fn shown(&self, code: [f64; 3]) -> [f64; 3] {
        let out = self.drt.render(code.map(|v| self.space.tf.decode(v)));
        if self.drt.out.gamut == Gamut::Rec709 { out } else { self.drt.out.gamut.to(Gamut::Rec709).apply(out) }
    }
}
pub struct Fitted {
    pub like: Like,
    /// How far the patches are from those of the camera, before and then: the middle one of them by what it counts.
    pub apart: [f64; 2],
    /// Only tones were taken: the other picture has no colours, or one.
    pub grey: bool,
}
/// How much of the colours of the other picture is said by those of ours, from 0 to 1: in black and white, or in one colour, nothing is.
fn said(patches: &[Patch], ours: &[[f64; 3]]) -> f64 {
    let all = patches.iter().map(|p| p.weight).sum::<f64>().max(1e-12);
    let mean = |f: &dyn Fn(usize) -> f64| patches.iter().enumerate().map(|(i, p)| p.weight * f(i)).sum::<f64>() / all;
    let x: [f64; 2] = [1, 2].map(|k| mean(&|i| ours[i][k]));
    let y: [f64; 2] = [1, 2].map(|k| mean(&|i| patches[i].want[k]));
    let (ox, oy) = (|i: usize, k: usize| ours[i][k + 1] - x[k], |i: usize, k: usize| patches[i].want[k + 1] - y[k]);
    let (aa, ab, bb) = (mean(&|i| ox(i, 0).powi(2)), mean(&|i| ox(i, 0) * ox(i, 1)), mean(&|i| ox(i, 1).powi(2)));
    let spread = [0, 1].map(|k| mean(&|i| oy(i, k).powi(2)));
    // (a grey day has no colours in either)
    if aa + bb < 4.0 {
        return 1.0;
    }
    if spread[0] + spread[1] < 0.05 * (aa + bb) {
        return 0.0;
    }
    let det = (aa * bb - ab * ab).max(1e-9) + 1e-6 * (aa + bb);
    let kept: f64 = [0, 1]
        .map(|k| {
            let (p, q) = (mean(&|i| ox(i, 0) * oy(i, k)), mean(&|i| ox(i, 1) * oy(i, k)));
            (p * p * bb - 2.0 * p * q * ab + q * q * aa) / det
        })
        .iter()
        .sum();
    kept / (spread[0] + spread[1])
}
/// Curves with which patches of ours become those of the camera.
pub fn fit(patches: &[Patch], d: &Display) -> Fitted {
    let space = d.space;
    let to = space.gamut.to(Gamut::Rec709);
    let shape = Shape::new(space);
    let mut v = [0f64; COUNT];
    // as bright in the middle: the curve has the rest
    let all = patches;
    let patches = &all[..all.iter().take_while(|p| p.colour > 0.0).count()];
    let plain: Vec<[f64; 3]> = patches.iter().map(|p| d.seen(p.ours.map(|v| v as f64))).collect();
    let apart = |now: &dyn Fn(usize) -> [f64; 3]| {
        let mut e: Vec<(f64, f64)> = patches.iter().enumerate().map(|(i, p)| ((0..3).map(|k| (now(i)[k] - p.want[k]).powi(2)).sum::<f64>().sqrt(), p.weight)).collect();
        middle(&mut e)
    };
    let before = apart(&|i| plain[i]);
    let grey = said(patches, &plain) < 0.3;
    let exposure = {
        let (mut lo, mut hi) = (-3.0f64, 4.0f64);
        for _ in 0..14 {
            let m = 0.5 * (lo + hi);
            let mut e: Vec<(f64, f64)> = patches.iter().map(|p| (d.seen(p.ours.map(|v| space.tf.encode(space.tf.decode(v as f64) * m.exp2())))[0] - p.want[0], p.weight)).collect();
            if middle(&mut e) < 0.0 { lo = m } else { hi = m }
        }
        (0.5 * (lo + hi) * 100.0).round() / 100.0
    };
    let colours: Vec<Colour> = all.iter().map(|p| Colour::new(&p.ours, space, &to, exposure.exp2())).collect();
    let stiff: [f64; N] = std::array::from_fn(|j| {
        let x = shape.stops[j] as f64;
        let (lo, hi) = (if j > 0 { shape.stops[j - 1] as f64 } else { x - 0.05 }, if j + 1 < N { shape.stops[j + 1] as f64 } else { x + 0.05 });
        let greys: f64 = patches.iter().zip(&colours).zip(&plain).map(|((p, c), l)| {
            let y = luma(c.c);
            let hat = if y < x { (y - lo) / (x - lo) } else { (hi - y) / (hi - x) }.max(0.0);
            p.weight * hat * (-(l[1].hypot(l[2]).min(p.want[1].hypot(p.want[2])) / 9.0).powi(2)).exp()
        }).sum();
        1.0 + 2.0 / (1.0 + greys / 0.02)
    });
    let job = Job { stiff, patches, colours: &colours, d, shape: &shape };
    // (of one whose colours say nothing tones alone are taken)
    let (blocks, colour): (&[usize], f64) = if grey { (&[TONE], 0.0) } else { (&[0, 1, 2, 3, 4, 5, 6], 1.0) };
    job.settle(&mut v, blocks, colour);
    // a photo that is hazy where the camera's is not
    let t = job.tables(&v);
    let (dark, t) = (&all[patches.len()..], std::array::from_fn(|k| t.0[k].as_slice()));
    let haze = dark.iter().zip(&colours[patches.len()..]).map(|(p, c)| d.seen(c.graded(t))[0] - p.want[0]).sum::<f64>() / dark.len().max(1) as f64;
    if haze > HAZE {
        Job { patches: all, ..job }.settle(&mut v, blocks, colour)
    }
    if !grey {
        job.keep_hues(&mut v, exposure)
    }
    let now = Tables(std::array::from_fn(|k| shape.table(&v, k)));
    let round = |p: Vec<[f32; 2]>| -> Vec<[f32; 2]> { p.into_iter().map(|q| q.map(|x| (x * 1e4).round() / 1e4)).collect() };
    let of = |k: usize| round(shape.points(&v, k));
    let t = std::array::from_fn(|k| now.0[k].as_slice());
    let after = apart(&|i| d.seen(colours[i].graded(t)));
    let like = Like { exposure: exposure as f32, y: of(0), hue_hue: of(1), hue_sat: of(2), hue_lum: of(3), lum_sat: of(4), r: of(5), g: of(6), b: of(7) };
    Fitted { like, apart: [before, after], grey }
}
#[derive(Clone, Copy)]
struct Job<'a> {
    /// How stiff what red and blue differ by is at each of the stops: where no grey is seen a colour alone would say it.
    stiff: [f64; N],
    patches: &'a [Patch],
    colours: &'a [Colour],
    d: &'a Display,
    shape: &'a Shape,
}
impl Job<'_> {
    fn tables(&self, v: &[f64; COUNT]) -> Tables {
        Tables(std::array::from_fn(|k| self.shape.table(v, k)))
    }
    /// A difference of colours as it counts: in lightness, in how much of a colour there is, and in its hue, which is seen first. Of a strong colour lightness counts twice: one that the
    /// camera shows brighter and stronger than the display can here is as bright and has less of its colour; it is not darker.
    fn counts(p: &Patch, colour: f64, d: [f64; 3]) -> [f64; 3] {
        let c = p.want[1].hypot(p.want[2]).max(1e-6);
        let (x, y) = (p.want[1] / c, p.want[2] / c);
        let w = colour * p.colour;
        let hue = 1.0 + 1.5 * (c / 20.0).min(1.0);
        [d[0] * (1.0 + (c / 40.0).min(1.0)), w * (d[1] * x + d[2] * y), w * hue * (d[2] * x - d[1] * y)]
    }
    fn cost(&self, t: &Tables, v: &[f64; COUNT], colour: f64) -> f64 {
        let t = std::array::from_fn(|k| t.0[k].as_slice());
        let one = |(c, p): (&Colour, &Patch)| {
            let l = self.d.seen(c.graded(t));
            p.weight * robust(Self::counts(p, colour, [0, 1, 2].map(|k| l[k] - p.want[k])).iter().map(|x| x * x).sum())
        };
        self.colours.iter().zip(self.patches).map(one).sum::<f64>() + tied(v, &self.stiff).iter().map(|r| r.1 * r.1).sum::<f64>()
    }
    /// No colour becomes another one, also none that the photo does not have: hues all around, pale and strong, dark and bright, are turned (in OKLab) by no more than `TURN`. What turns one
    /// further is made less: the curve of its hue, or what red and blue differ by.
    fn keep_hues(&self, v: &mut [f64; COUNT], exposure: f64) {
        let space = self.d.space;
        let (m, to) = (Gamut::Rec709.to(space.gamut), space.gamut.to(Gamut::Rec709));
        let mut all = vec![];
        for h in 0..24 {
            for s in [0.15, 0.4, 0.8] {
                for stops in -5..=4 {
                    let side = |n: f64| { let k = (n + h as f64 / 4.0) % 6.0; pn_color::Transfer::Srgb.decode(1.0 - s * k.min(4.0 - k).clamp(0.0, 1.0)) };
                    let l = [side(5.0), side(3.0), side(1.0)].map(|v| v * (stops as f64 - exposure).exp2());
                    all.push(Colour::new(&m.apply(l).map(|v| space.tf.encode(v) as f32), space, &to, exposure.exp2()))
                }
            }
        }
        let ok = |c: [f64; 3]| oklab(self.d.shown(c));
        // what turns hues: their own curve, and what red and blue differ by
        let without = |v: &[f64; COUNT], blocks: &[usize]| -> Tables { self.tables(&std::array::from_fn(|i| if blocks.contains(&part(i).0) { 0.0 } else { v[i] })) };
        let seen = |c: &Colour, t: &Tables| ok(c.graded(std::array::from_fn(|k| t.0[k].as_slice())));
        let t = without(v, &[HUE, RED, BLUE]);
        let was: Vec<[f64; 2]> = all.iter().map(|c| seen(c, &t)).collect();
        // as a share of how far it may be: what is turned further than this goes past 1
        let turn = |a: &[f64; 2], b: [f64; 2]| -> f64 {
            let by = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).abs();
            // (what is nearly grey has no hue)
            let far = 2.0 * (a[0].hypot(a[1]) * b[0].hypot(b[1])).sqrt() * (0.5 * by).sin();
            // red to yellow, where skin is, less than elsewhere
            let off = ((a[1].atan2(a[0]).to_degrees() - 60.0 + 180.0).rem_euclid(360.0) - 180.0).abs();
            let most = TURN.0 + (TURN.1 - TURN.0) * ((off - 50.0) / 40.0).clamp(0.0, 1.0);
            if far < 0.03 { 0.0 } else { by.to_degrees() / most }
        };
        for _ in 0..48 {
            let t = self.tables(v);
            let (by, i) = all.iter().zip(&was).map(|(c, a)| turn(a, seen(c, &t))).enumerate().fold((0.0, 0), |m, (i, x)| if x > m.0 { (x, i) } else { m });
            if by <= 1.0 {
                break;
            }
            let k = (1.0 / by).max(0.7) - 0.03;
            let (hue, channels) = (turn(&was[i], seen(&all[i], &without(v, &[RED, BLUE]))), turn(&was[i], seen(&all[i], &without(v, &[HUE]))));
            if hue >= channels {
                for j in [0, 1] {
                    v[first(HUE) + ((all[i].key.h as f64 * HUES as f64) as usize + j) % HUES] *= k
                }
            } else {
                [RED, BLUE].iter().for_each(|b| (0..N).for_each(|j| v[first(*b) + j] *= k))
            }
        }
    }
    /// The values of some blocks with which the patches are nearest.
    fn settle(&self, v: &mut [f64; COUNT], blocks: &[usize], colour: f64) {
        let free: Vec<usize> = (0..COUNT).filter(|i| blocks.contains(&part(*i).0)).collect();
        let n = free.len();
        let place: Vec<Option<usize>> = (0..COUNT).map(|i| free.iter().position(|f| *f == i)).collect();
        let mut damp = 1e-2;
        let mut now = self.tables(v);
        let mut least = self.cost(&now, v, colour);
        for _ in 0..12 {
            // what each value does to the curves, here
            const D: f64 = 2e-3;
            let moved: Vec<Vec<(usize, Vec<f32>)>> = free
                .iter()
                .map(|i| {
                    let mut w = *v;
                    w[*i] += D;
                    moves(part(*i).0).iter().map(|k| (*k, self.shape.table(&w, *k))).collect()
                })
                .collect();
            let (mut a, mut b) = (vec![vec![0f64; n]; n], vec![0f64; n]);
            let t0: [&[f32]; KINDS] = std::array::from_fn(|k| now.0[k].as_slice());
            let mut those: Vec<(usize, [f64; 3])> = Vec::with_capacity(n);
            for (c, p) in self.colours.iter().zip(self.patches) {
                let g = c.graded(t0);
                let l = self.d.seen(g);
                let e = Self::counts(p, colour, [0, 1, 2].map(|k| p.want[k] - l[k]));
                let w = p.weight * slope(e.iter().map(|x| x * x).sum());
                // how what is seen follows each channel, and each of the curves
                let j: [[f64; 3]; 3] = std::array::from_fn(|k| {
                    let mut x = g;
                    x[k] += 1e-3;
                    let s = self.d.seen(x);
                    Self::counts(p, colour, [0, 1, 2].map(|r| (s[r] - l[r]) / 1e-3))
                });
                let by: [[f64; 3]; KINDS] = std::array::from_fn(|k| {
                    let x = c.graded_by(t0, k, 1e-3);
                    std::array::from_fn(|r| (0..3).map(|q| j[q][r] * (x[q] - g[q]) / 1e-3).sum())
                });
                let at = c.places(t0);
                those.clear();
                for (q, curves) in moved.iter().enumerate() {
                    let mut row = [0f64; 3];
                    for (k, t) in curves {
                        let s = (read(t, at[*k]) - read(t0[*k], at[*k])) / D;
                        if s != 0.0 {
                            (0..3).for_each(|r| row[r] += s * by[*k][r])
                        }
                    }
                    if row != [0.0; 3] {
                        those.push((q, row))
                    }
                }
                for (x, (i, ri)) in those.iter().enumerate() {
                    for (k, rk) in &those[..=x] {
                        a[*i][*k] += w * (0..3).map(|r| ri[r] * rk[r]).sum::<f64>()
                    }
                    b[*i] += w * (0..3).map(|r| ri[r] * e[r]).sum::<f64>()
                }
            }
            for (g, r) in tied(v, &self.stiff) {
                for (i, x) in &g {
                    let Some(i) = place[*i] else { continue };
                    for (k, y) in &g {
                        if let Some(k) = place[*k].filter(|k| *k <= i) {
                            a[i][k] += x * y
                        }
                    }
                    b[i] -= x * r
                }
            }
            let mut better = false;
            // (a long step that is cut off at a limit may lead to nothing better; a shorter one does)
            for _ in 0..10 {
                let s = solved(&a, &b, damp);
                let mut w = *v;
                free.iter().zip(&s).for_each(|(i, s)| w[*i] = (v[*i] + s.clamp(-0.12, 0.12)).clamp(-MOST[part(*i).0], MOST[part(*i).0]));
                rising(self.shape, &mut w);
                let t = self.tables(&w);
                let c = self.cost(&t, &w, colour);
                if c < least {
                    better = least - c > 2e-3 * least;
                    (*v, now, least, damp) = (w, t, c, (damp * 0.2).max(1e-6));
                    break;
                }
                damp *= 8.0
            }
            if !better {
                break;
            }
        }
    }
}
/// Degrees by which a hue is turned at most: from red to yellow, where skin is and everybody knows them, and elsewhere.
const TURN: (f64, f64) = (22.0, 40.0);
/// How far a value goes: the code of a tone, hue (a turn of 0.5 is 60 degrees), saturation (0.5 is none or twice), lightness of a hue, saturation of a tone, red, blue.
const MOST: [f64; BLOCKS.len()] = [0.2, 0.3, 0.3, 0.2, 0.3, 0.02, 0.02];
/// From this distance on (`even`) a patch counts by its distance, no more by the square of it: a camera does some things by places. It counts all the same: of a wall that came out in
/// another colour none of it may be given up for a sky.
const FAR: f64 = 8.0;
fn robust(e: f64) -> f64 {
    if e < FAR * FAR { e } else { FAR * (2.0 * e.sqrt() - FAR) }
}
fn slope(e: f64) -> f64 {
    if e < FAR * FAR { 1.0 } else { FAR / e.sqrt() }
}
fn middle(v: &mut [(f64, f64)]) -> f64 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = v.iter().map(|x| x.1).sum::<f64>() * 0.5;
    let mut s = 0.0;
    v.iter().find(|x| { s += x.1; s >= half }).map_or(0.0, |x| x.0)
}
/// How stiff they are: tones; hue to hue, to saturation, to lightness; lightness to saturation; red and blue.
const TIED: (f64, [(f64, f64); 3], (f64, f64), (f64, f64)) = (5.0, [(3.0, 2.0), (1.5, 2.0), (1.5, 2.0)], (1.0, 2.0), (30.0, 30.0));
/// Values that hold together: each of them (factors of values, what they make together) is to be nothing.
fn tied(v: &[f64; COUNT], stiff: &[f64; N]) -> Vec<(Vec<(usize, f64)>, f64)> {
    let mut out: Vec<Vec<(usize, f64)>> = vec![];
    let (n, t) = (N, TIED.0);
    (1..n - 1).for_each(|i| out.push(vec![(i - 1, t), (i, -2.0 * t), (i + 1, t)]));
    out.push(vec![(0, t), (1, -t)]);
    out.push(vec![(n - 1, t), (n - 2, -t)]);
    // (each to nothing, and to the one beside it)
    for (k, (own, next)) in TIED.1.into_iter().enumerate() {
        let f = first(HUE + k);
        for j in 0..HUES {
            out.push(vec![(f + j, own)]);
            out.push(vec![(f + j, next), (f + (j + 1) % HUES, -next)]);
        }
    }
    let f = first(4);
    for j in 0..LUMS.len() {
        out.push(vec![(f + j, TIED.2.0)]);
        if j > 0 {
            out.push(vec![(f + j, TIED.2.1), (f + j - 1, -TIED.2.1)])
        }
    }
    for k in [RED, BLUE] {
        let (f, (own, even)) = (first(k), TIED.3);
        for j in 0..n {
            out.push(vec![(f + j, own * stiff[j])]);
            if j > 0 && j + 1 < n {
                out.push(vec![(f + j - 1, even), (f + j, -2.0 * even), (f + j + 1, even)])
            }
        }
    }
    out.into_iter().map(|g| { let r = g.iter().map(|(i, x)| v[*i] * x).sum(); (g, r) }).collect()
}
/// No tone turns around, none is flat, and none is darker than black; also not of one channel.
fn rising(s: &Shape, v: &mut [f64; COUNT]) {
    v[0] = v[0].max(-s.stops[0] as f64);
    for i in 1..N {
        let dx = (s.stops[i] - s.stops[i - 1]) as f64;
        v[i] = v[i].max(v[i - 1] - 0.8 * dx);
        for b in [RED, BLUE] {
            let f = first(b);
            let step = EACH * (v[i] - v[i - 1]);
            v[f + i] = v[f + i].max(v[f + i - 1] - step - 0.9 * dx)
        }
    }
}
/// Least squares with a damped diagonal (Cholesky; the matrix is given by its lower half).
fn solved(a: &[Vec<f64>], b: &[f64], damp: f64) -> Vec<f64> {
    let n = b.len();
    let mut l = vec![vec![0f64; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let s = a[i][j] + if i == j { damp * a[i][i] + 1e-9 } else { 0.0 } - (0..j).map(|k| l[i][k] * l[j][k]).sum::<f64>();
            l[i][j] = if i == j { s.max(1e-12).sqrt() } else { s / l[j][j] }
        }
    }
    let mut y = vec![0f64; n];
    for i in 0..n {
        y[i] = (b[i] - (0..i).map(|k| l[i][k] * y[k]).sum::<f64>()) / l[i][i]
    }
    let mut x = vec![0f64; n];
    for i in (0..n).rev() {
        x[i] = (y[i] - (i + 1..n).map(|k| l[k][i] * x[k]).sum::<f64>()) / l[i][i]
    }
    x
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A value that moves nothing where a colour is read does nothing to that colour: the fit leaves it out.
    #[test]
    fn what_is_left_out_does_nothing() {
        let space = pn_color::space("davinci-intermediate");
        let (shape, to) = (Shape::new(space), space.gamut.to(Gamut::Rec709));
        let mut v = [0f64; COUNT];
        (0..COUNT).for_each(|i| v[i] = ((i * 37 % 11) as f64 - 5.0) * 0.004);
        let now: [Vec<f32>; KINDS] = std::array::from_fn(|k| shape.table(&v, k));
        let t: [&[f32]; KINDS] = std::array::from_fn(|k| now[k].as_slice());
        let (mut out, mut all) = (0, 0);
        for i in 0..COUNT {
            let mut w = v;
            w[i] += 2e-3;
            let moved: Vec<(usize, Vec<f32>)> = moves(part(i).0).iter().map(|k| (*k, shape.table(&w, *k))).collect();
            for n in 0..300usize {
                let p = [n * 7 % 97, n * 13 % 89, n * 29 % 101].map(|x| 0.05 + x as f32 * 0.007);
                let c = Colour::new(&p, space, &to, 1.2);
                let at = c.places(t);
                all += 1;
                if moved.iter().all(|(k, m)| read(m, at[*k]) == read(t[*k], at[*k])) {
                    let mut other = t;
                    moved.iter().for_each(|(k, m)| other[*k] = m);
                    assert_eq!(c.graded(other), c.graded(t), "value {i} and the colour {p:?}");
                    out += 1
                }
            }
        }
        assert!(out * 2 > all && out < all, "{out} of {all} are left out");
    }
}
