//! What makes a photo that Pounce developed look like the picture that its camera made of it: exposure, a tone curve, and what happens to hues, to their saturation and
//! their lightness, as curves of a node, so that a person goes on from there. Both pictures are laid on each other in small patches; a camera sharpens and lightens by
//! places, so no patch is held to be exact, and where nothing is known of a hue it goes with its neighbours, and the less the further they are.
use crate::key_pick::{KeyColor, key_color};
use pn_color::curve::{bake_curve, eval_curve};
use pn_color::{ColorSpace, DrtParams, Gamut};

/// A patch of both pictures.
#[derive(Clone, Copy, Debug)]
pub struct Patch {
    /// Ours, as it reaches the node.
    pub ours: [f32; 3],
    /// CIE L*a*b* of the camera's.
    pub want: [f64; 3],
    pub weight: f64,
}
/// The node: stops, and the points of its curves (none: it does nothing).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Like {
    pub exposure: f32,
    pub y: Vec<[f32; 2]>,
    pub r: Vec<[f32; 2]>,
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

// ------------------------------------------------------------------ patches
/// A picture, row by row: codes of the space of the node, or light of Rec.709 (1 is white).
pub struct Grid<'a> {
    pub w: usize,
    pub h: usize,
    pub at: &'a (dyn Fn(usize) -> [f32; 3] + Sync),
}
/// Patches across and down.
const ACROSS: usize = 80;
/// Both pictures in patches of light, those first that say something: little changes inside of them, and they are not one of very many of the same colour.
pub fn patches(ours: &Grid, theirs: &Grid, space: ColorSpace) -> Vec<Patch> {
    let long = ours.w.max(ours.h);
    let n = |v: usize| (v * ACROSS / long).max(1);
    let (nx, ny) = (n(ours.w), n(ours.h));
    // mean light of a patch, and how far it differs inside, in stops
    let of = |g: &Grid, x: usize, y: usize, light: &dyn Fn(f32) -> f64| -> ([f64; 3], f64) {
        let cut = |i: usize, n: usize, len: usize| (i * len / n, ((i + 1) * len / n).max(i * len / n + 1).min(len));
        let ((x0, x1), (y0, y1)) = (cut(x, nx, g.w), cut(y, ny, g.h));
        let (mut s, mut lo, mut hi, mut k) = ([0.0; 3], f64::MAX, 0f64, 0.0);
        for r in y0..y1 {
            for q in x0..x1 {
                let l = (g.at)(r * g.w + q).map(light);
                let v = luma(l).max(0.0) + 0.002;
                (lo, hi, k) = (lo.min(v), hi.max(v), k + 1.0);
                (0..3).for_each(|i| s[i] += l[i]);
            }
        }
        (s.map(|v| v / k), (hi / lo).log2())
    };
    let mut out = Vec::with_capacity(nx * ny);
    for y in 0..ny {
        for x in 0..nx {
            let (a, da) = of(ours, x, y, &|v| space.tf.decode(v as f64));
            let (b, db) = of(theirs, x, y, &|v| v.clamp(0.0, 1.0) as f64);
            if a.iter().chain(&b).any(|v| !v.is_finite()) {
                continue;
            }
            let calm = 1.0 / (1.0 + (da.max(db) / 0.5).powi(2));
            out.push(Patch { ours: a.map(|v| space.tf.encode(v) as f32), want: lab(b), weight: calm })
        }
    }
    // a sky counts more than a flower, not a thousand times as much
    let key = |p: &Patch| p.want.map(|v| (v / 10.0).floor() as i32);
    let mut many = std::collections::HashMap::new();
    out.iter().for_each(|p| *many.entry(key(p)).or_insert(0.0) += p.weight);
    let all: f64 = out.len() as f64;
    out.iter_mut().for_each(|p| p.weight *= (all / (many[&key(p)] + 0.004 * all)).powf(0.6));
    let sum: f64 = out.iter().map(|p| p.weight).sum::<f64>().max(1e-9);
    out.iter_mut().for_each(|p| p.weight /= sum);
    out
}

// ------------------------------------------------------------------ the node, as the renderer computes it
/// Where the tone curve has its points: stops from middle grey.
const STOPS: [f64; 10] = [-7.5, -5.5, -4.0, -2.75, -1.6, -0.5, 0.6, 1.6, 2.6, 3.8];
const HUES: usize = 12;
const LUMS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
const COUNT: usize = 3 * STOPS.len() + 3 * HUES + LUMS.len();
/// What every value counts as one step of: code, turns of the hue canvas, share of the saturation, code.
fn part(i: usize) -> (usize, usize) {
    match i {
        i if i < STOPS.len() => (0, i),
        i if i < STOPS.len() + 3 * HUES => (1 + (i - STOPS.len()) / HUES, (i - STOPS.len()) % HUES),
        i if i < STOPS.len() + 3 * HUES + LUMS.len() => (4, i - STOPS.len() - 3 * HUES),
        i => (5 + (i - STOPS.len() - 3 * HUES - LUMS.len()) / STOPS.len(), (i - STOPS.len() - 3 * HUES - LUMS.len()) % STOPS.len()),
    }
}
const TABLE: usize = 512;
/// Tone, hue to hue, to saturation, to lightness, lightness to saturation, red, blue.
const KINDS: usize = 7;
struct Tables([Vec<f32>; KINDS]);
struct Shape {
    stops: [f32; STOPS.len()],
}
impl Shape {
    fn new(space: ColorSpace) -> Shape {
        Shape { stops: STOPS.map(|s| space.tf.encode(0.18 * s.exp2()) as f32) }
    }
    fn points(&self, v: &[f64; COUNT], k: usize) -> Vec<[f32; 2]> {
        (0..COUNT)
            .filter(|i| part(*i).0 == k)
            .map(|i| {
                let j = part(i).1;
                match k {
                    0 | 5 | 6 => [self.stops[j], self.stops[j] + v[i] as f32],
                    4 => [LUMS[j], (0.5 + v[i] as f32).clamp(0.0, 1.0)],
                    _ => [j as f32 / HUES as f32, (0.5 + v[i] as f32).clamp(0.0, 1.0)],
                }
            })
            .collect()
    }
    fn table(&self, v: &[f64; COUNT], k: usize) -> Vec<f32> {
        let p = self.points(v, k);
        match k {
            0 | 5 | 6 => (0..TABLE).map(|i| eval_curve(&p, i as f32 / (TABLE - 1) as f32, false, 0.0)).collect(),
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
}
impl Colour {
    fn new(p: &[f32; 3], space: ColorSpace, to: &pn_color::Mat3, gain: f64) -> Colour {
        Colour { c: p.map(|v| space.tf.encode(space.tf.decode(v as f64) * gain)), key: key_color(space, to, *p) }
    }
    /// Where `graded` reads each of the tables.
    fn places(&self, t: [&[f32]; KINDS]) -> [f64; KINDS] {
        let (h, y) = (self.key.h as f64, luma(self.c));
        let d = read(t[0], y) - y;
        [y, h, h, h, (self.key.l as f64).clamp(0.0, 1.0), self.c[0] + d, self.c[2] + d]
    }
    fn graded(&self, t: [&[f32]; KINDS]) -> [f64; 3] {
        let (h, s, l) = (self.key.h as f64, self.key.s as f64, self.key.l as f64);
        let x = ((s - 0.02) / 0.18).clamp(0.0, 1.0);
        let cw = x * x * (3.0 - 2.0 * x);
        let d = read(t[0], luma(self.c)) - luma(self.c);
        let mut c = self.c.map(|v| v + d);
        (c[0], c[2]) = (read(t[5], c[0]), read(t[6], c[2]));
        let k = (1.0 + (read(t[2], h) * 2.0 - 1.0) * cw) * read(t[4], l.clamp(0.0, 1.0)) * 2.0;
        let up = (read(t[3], h) - 0.5) * 0.5 * cw;
        c = turned(c, (read(t[1], h) - 0.5) * (std::f64::consts::TAU / 3.0) * cw);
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
        let t = [tone(&self.y), hue(&self.hue_hue, true), hue(&self.hue_sat, true), hue(&self.hue_lum, true), hue(&self.lum_sat, false), tone(&self.r), tone(&self.b)];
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
        let out = self.drt.render(code.map(|v| self.space.tf.decode(v)));
        lab(if self.drt.out.gamut == Gamut::Rec709 { out } else { self.drt.out.gamut.to(Gamut::Rec709).apply(out) })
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
    let plain: Vec<[f64; 3]> = patches.iter().map(|p| d.lab(p.ours.map(|v| v as f64))).collect();
    let apart = |now: &dyn Fn(usize) -> [f64; 3]| {
        let mut e: Vec<(f64, f64)> = patches.iter().enumerate().map(|(i, p)| ((0..3).map(|k| (now(i)[k] - p.want[k]).powi(2)).sum::<f64>().sqrt(), p.weight)).collect();
        middle(&mut e)
    };
    let before = apart(&|i| plain[i]);
    let grey = said(patches, &plain) < 0.3;
    // (then its colours say nothing: tones alone are taken)
    let colour = if grey { 0.0 } else { 1.0 };
    let free = if grey { STOPS.len() } else { COUNT };
    let exposure = {
        let (mut lo, mut hi) = (-3.0f64, 4.0f64);
        for _ in 0..14 {
            let m = 0.5 * (lo + hi);
            let mut e: Vec<(f64, f64)> = patches.iter().map(|p| (d.lab(p.ours.map(|v| space.tf.encode(space.tf.decode(v as f64) * m.exp2())))[0] - p.want[0], p.weight)).collect();
            if middle(&mut e) < 0.0 { lo = m } else { hi = m }
        }
        (0.5 * (lo + hi) * 100.0).round() / 100.0
    };
    let colours: Vec<Colour> = patches.iter().map(|p| Colour::new(&p.ours, space, &to, exposure.exp2())).collect();
    let mut damp = 1e-2;
    let tables = |v: &[f64; COUNT]| Tables(std::array::from_fn(|k| shape.table(v, k)));
    let cost = |t: &Tables, v: &[f64; COUNT]| -> f64 {
        let t = std::array::from_fn(|k| t.0[k].as_slice());
        let e: f64 = colours
            .iter()
            .zip(patches)
            .map(|(c, p)| {
                let l = d.lab(c.graded(t));
                p.weight * robust((0..3).map(|k| [1.0, colour, colour][k] * (l[k] - p.want[k]).powi(2)).sum())
            })
            .sum();
        e + tied(v).iter().map(|r| r.1 * r.1).sum::<f64>()
    };
    let mut now = tables(&v);
    let mut least = cost(&now, &v);
    for _ in 0..12 {
        // what each value does to the curves, here
        const D: f64 = 2e-3;
        let moved: Vec<Vec<f32>> = (0..COUNT)
            .map(|i| {
                let mut w = v;
                w[i] += D;
                shape.table(&w, part(i).0)
            })
            .collect();
        let (mut a, mut b) = (vec![[0f64; COUNT]; COUNT], [0f64; COUNT]);
        let t0: [&[f32]; KINDS] = std::array::from_fn(|k| now.0[k].as_slice());
        for (c, p) in colours.iter().zip(patches) {
            let g = c.graded(t0);
            let l = d.lab(g);
            let e: [f64; 3] = std::array::from_fn(|k| [1.0, colour, colour][k] * (p.want[k] - l[k]));
            let w = p.weight * slope(e.iter().map(|x| x * x).sum());
            if w < 1e-12 {
                continue;
            }
            // how what is seen follows each channel
            let j: [[f64; 3]; 3] = std::array::from_fn(|k| {
                let mut x = g;
                x[k] += 1e-3;
                let m = d.lab(x);
                std::array::from_fn(|r| [1.0, colour, colour][r] * (m[r] - l[r]) / 1e-3)
            });
            // (a value moves a part of its curve: most of them do nothing to this colour)
            let (at, mut row, mut those, mut n) = (c.places(t0), [[0f64; 3]; COUNT], [0usize; COUNT], 0);
            for i in 0..COUNT {
                let k = part(i).0;
                if read(&moved[i], at[k]) == read(t0[k], at[k]) {
                    continue;
                }
                let mut t = t0;
                t[k] = &moved[i];
                let x = c.graded(t);
                let dc = [0, 1, 2].map(|q| (x[q] - g[q]) / D);
                row[i] = std::array::from_fn(|r| (0..3).map(|q| j[q][r] * dc[q]).sum());
                if row[i] != [0.0; 3] {
                    those[n] = i;
                    n += 1
                }
            }
            for (q, i) in those[..n].iter().enumerate() {
                for k in &those[..=q] {
                    a[*i][*k] += w * (0..3).map(|r| row[*i][r] * row[*k][r]).sum::<f64>()
                }
                b[*i] += w * (0..3).map(|r| row[*i][r] * e[r]).sum::<f64>()
            }
        }
        for (g, r) in tied(&v) {
            for (i, x) in &g {
                for (k, y) in &g {
                    if k <= i {
                        a[*i][*k] += x * y
                    }
                }
                b[*i] -= x * r
            }
        }
        let mut better = false;
        for _ in 0..5 {
            let s = solved(&a, &b, damp);
            let mut w = v;
            (0..free).for_each(|i| w[i] = (v[i] + s[i].clamp(-0.12, 0.12)).clamp(-MOST[part(i).0], MOST[part(i).0]));
            rising(&shape, &mut w);
            let t = tables(&w);
            let c = cost(&t, &w);
            if c < least {
                better = least - c > 2e-3 * least;
                (v, now, least, damp) = (w, t, c, (damp * 0.2).max(1e-6));
                break;
            }
            damp *= 8.0
        }
        if !better {
            break;
        }
    }
    let round = |p: Vec<[f32; 2]>| -> Vec<[f32; 2]> { p.into_iter().map(|q| q.map(|x| (x * 1e4).round() / 1e4)).collect() };
    let of = |k: usize| round(shape.points(&v, k));
    let t = std::array::from_fn(|k| now.0[k].as_slice());
    let after = apart(&|i| d.lab(colours[i].graded(t)));
    let like = Like { exposure: exposure as f32, y: of(0), hue_hue: of(1), hue_sat: of(2), hue_lum: of(3), lum_sat: of(4), r: of(5), b: of(6) };
    Fitted { like, apart: [before, after], grey }
}
/// How far a value goes: the code of a tone, hue (a turn of 0.5 is 60 degrees), saturation (0.5 is none or twice), lightness of a hue, saturation of a tone.
const MOST: [f64; KINDS] = [0.2, 0.3, 0.3, 0.2, 0.3, 0.05, 0.05];
/// From this distance on (its square in L*a*b*) a patch is of something that only the camera did.
const FAR: f64 = 64.0;
fn robust(e: f64) -> f64 {
    FAR * (1.0 + e / FAR).ln()
}
fn slope(e: f64) -> f64 {
    1.0 / (1.0 + e / FAR)
}
fn middle(v: &mut [(f64, f64)]) -> f64 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = v.iter().map(|x| x.1).sum::<f64>() * 0.5;
    let mut s = 0.0;
    v.iter().find(|x| { s += x.1; s >= half }).map_or(0.0, |x| x.0)
}
/// Values that hold together: each of them (factors of values, what they make together) is to be nothing.
fn tied(v: &[f64; COUNT]) -> Vec<(Vec<(usize, f64)>, f64)> {
    let mut out: Vec<Vec<(usize, f64)>> = vec![];
    let first = |k: usize| (0..COUNT).find(|i| part(*i).0 == k).unwrap_or(0);
    let n = STOPS.len();
    (1..n - 1).for_each(|i| out.push(vec![(i - 1, TONE), (i, -2.0 * TONE), (i + 1, TONE)]));
    out.push(vec![(0, TONE), (1, -TONE)]);
    out.push(vec![(n - 1, TONE), (n - 2, -TONE)]);
    for k in 1..=3 {
        let f = first(k);
        for j in 0..HUES {
            out.push(vec![(f + j, HUE.0)]);
            out.push(vec![(f + j, HUE.1), (f + (j + 1) % HUES, -HUE.1)]);
        }
    }
    for k in 5..KINDS {
        let f = first(k);
        for j in 0..n {
            out.push(vec![(f + j, CHANNEL.0)]);
            if j > 0 && j + 1 < n {
                out.push(vec![(f + j - 1, CHANNEL.1), (f + j, -2.0 * CHANNEL.1), (f + j + 1, CHANNEL.1)])
            }
        }
    }
    let f = first(4);
    for j in 0..LUMS.len() {
        out.push(vec![(f + j, LUM.0)]);
        if j > 0 {
            out.push(vec![(f + j, LUM.1), (f + j - 1, -LUM.1)])
        }
    }
    out.into_iter().map(|g| { let r = g.iter().map(|(i, x)| v[*i] * x).sum(); (g, r) }).collect()
}
const TONE: f64 = 12.0;
const HUE: (f64, f64) = (1.5, 3.0);
const LUM: (f64, f64) = (1.0, 2.0);
const CHANNEL: (f64, f64) = (10.0, 20.0);
/// No tone turns around, none is flat, and none is darker than black.
fn rising(s: &Shape, v: &mut [f64; COUNT]) {
    v[0] = v[0].max(-s.stops[0] as f64);
    for i in 1..STOPS.len() {
        let dx = (s.stops[i] - s.stops[i - 1]) as f64;
        v[i] = v[i].max(v[i - 1] - 0.8 * dx)
    }
}
/// Least squares with a damped diagonal (Cholesky; the matrix is given by its lower half).
fn solved(a: &[[f64; COUNT]], b: &[f64; COUNT], damp: f64) -> [f64; COUNT] {
    let mut l = vec![[0f64; COUNT]; COUNT];
    for i in 0..COUNT {
        for j in 0..=i {
            let s = a[i][j] + if i == j { damp * a[i][i] + 1e-9 } else { 0.0 } - (0..j).map(|k| l[i][k] * l[j][k]).sum::<f64>();
            l[i][j] = if i == j { s.max(1e-12).sqrt() } else { s / l[j][j] }
        }
    }
    let mut y = [0f64; COUNT];
    for i in 0..COUNT {
        y[i] = (b[i] - (0..i).map(|k| l[i][k] * y[k]).sum::<f64>()) / l[i][i]
    }
    let mut x = [0f64; COUNT];
    for i in (0..COUNT).rev() {
        x[i] = (y[i] - (i + 1..COUNT).map(|k| l[k][i] * x[k]).sum::<f64>()) / l[i][i]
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
            let k = part(i).0;
            let mut w = v;
            w[i] += 2e-3;
            let moved = shape.table(&w, k);
            for n in 0..300usize {
                let p = [n * 7 % 97, n * 13 % 89, n * 29 % 101].map(|x| 0.05 + x as f32 * 0.007);
                let c = Colour::new(&p, space, &to, 1.2);
                let at = c.places(t)[k];
                all += 1;
                if read(&moved, at) == read(t[k], at) {
                    let mut other = t;
                    other[k] = &moved;
                    assert_eq!(c.graded(other), c.graded(t), "value {i} and the colour {p:?}");
                    out += 1
                }
            }
        }
        assert!(out * 2 > all && out < all, "{out} of {all} are left out");
    }
}
