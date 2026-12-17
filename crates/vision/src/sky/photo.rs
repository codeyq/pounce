//! The sky of a photograph. Every place of a small picture of it is asked questions (`scene`), and decisions that were made of photos whose sky was marked by hand say how surely it
//! is sky. Then, at the size of the mask, how much of the sky shows at every place: between leaves, beside hair, through a fence.
//!
//! Nothing here goes by columns, rows or tiles of a photo: a sky ends where something in the photo ends, or goes over into what is beside it.
use super::look::{Small, boxed, small};
use super::scene::{Ask, BUILT, Edges, LEAK, STEP, Says, asked, asked_again, detail, outdoor, outside};
use super::{STAGES, surely};
use super::trees::Forest;
use crate::frames::Picture;
use crate::mask::Mask;
use rayon::prelude::*;
use std::sync::OnceLock;

/// The decisions for photographs, set after set, each in the order in which its stages are asked (examples/sky_photos.rs makes them, of photos whose sky was marked by hand).
static TREES: &[u8] = include_bytes!("photo.bin");
fn stages() -> &'static [Forest] {
    static F: OnceLock<Vec<Forest>> = OnceLock::new();
    F.get_or_init(|| {
        let mut b = TREES;
        std::iter::from_fn(|| if b.is_empty() { None } else { Forest::read(&mut b) }).collect()
    })
}
/// So surely a photo is taken outside. If it is not: what is said of it as a whole, that there is sky, and of it and its parts (of a part a third of that); less, and there is none.
const OUTSIDE: f32 = 0.35;
const TRACE: f32 = 0.004;
pub(crate) const LEAST: f32 = 0.02;
/// How surely every place of the small picture was said to be sky, and how surely it is, with what is around it. Empty: there is none.
pub fn coarse(photo: &Picture, s: &Small, rough: &[f32], ask: Ask) -> [Vec<f32>; 2] {
    // (not even a trace of it, and not outside: nothing more is asked)
    let all = ask([0.0, 0.0, 1.0, 1.0]);
    let none = || [vec![], vec![]];
    if all[0] < TRACE && outside(&all) < OUTSIDE {
        return none();
    }
    let says = Says::of((s.w, s.h), all, ask);
    let film = surely(s);
    // (a white sky is hardly said to be one: outside, what is white up to the upper edge may be it)
    if all[0].max(says.most() * 0.3) < LEAST && outdoor(&all) < OUTSIDE && (outside(&all) < OUTSIDE || !white(s, &film)) {
        return none();
    }
    // (a photo of nothing but sky, without anything in it, is said to be one: a grey card is not)
    if all[0] < 0.6 && (0..3).all(|k| { let (lo, hi) = s.c.iter().fold((1f32, 0f32), |a, c| (a.0.min(c[k]), a.1.max(c[k]))); hi - lo < 0.06 }) {
        return none();
    }
    let e = Edges::new(s, STEP, LEAK);
    let l = asked(s, rough, &says, &film);
    let sets = stages().chunks(STAGES);
    // (the sets do not hear of each other: they are asked side by side, and what they say is added in their order)
    let each: Vec<Vec<f32>> = stages()
        .par_chunks(STAGES)
        .map(|set| {
            let mut l = super::look::Looks { n: l.n, all: l.all.clone() };
            let own = l.all.len();
            let mut p: Vec<f32> = vec![];
            for (k, f) in set.iter().enumerate() {
                l.all.truncate(own);
                if k > 0 { l.all.extend(asked_again(s, &e, &p)) }
                p = f.sum(&l).iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect()
            }
            p
        })
        .collect();
    let mut q = vec![0f32; s.w * s.h];
    for p in &each {
        q.iter_mut().zip(p).for_each(|(a, b)| *a += b / sets.len() as f32)
    }
    // (a sky is sure somewhere: what is nearly one everywhere is a wall, the sea from above, nothing at all)
    if q.iter().filter(|v| **v > 0.8).count() * 250 < q.len() {
        return none();
    }
    let mut o = settled(s, &q);
    goes_on(s, &q, &mut o);
    mirrored(s, &mut q, &mut o);
    for v in super::built::find(photo, s, &o) { out(s, &v, &mut q, &mut o) }
    alone(s, rough, &mut q, &mut o);
    houses(s, &mut q, &mut o, ask);
    [q, o]
}
/// Something that is as light as a white sky and surely one by its colours reaches from the upper edge over a part of the photo.
fn white(s: &Small, film: &[f32]) -> bool {
    let of = pieces(s.w, s.h, |i| film[i] > 0.8 && s.c[i].iter().all(|v| *v > 0.8));
    of.iter().filter(|v| v.iter().any(|i| *i < s.w)).map(|v| v.len()).sum::<usize>() * 25 > s.w * s.h
}
/// What is alike and touches is the same, however far it reaches: where nothing in the photo ends, no sky does.
fn settled(s: &Small, q: &[f32]) -> Vec<f32> {
    Edges::new(s, 0.005, 1e-4).flow(q, 5e-4).iter().map(|v| ramp(0.25, 0.75, *v)).collect()
}
/// How much may change on the way from the open sky, beyond what changes everywhere in it, and how surely it has to be it.
const WAY: f32 = 0.05;
const HALF: f32 = 0.08;
/// What the open sky goes over into without a step is it, if it was half said to be: clouds.
fn goes_on(s: &Small, said: &[f32], p: &mut [f32]) {
    let (w, h) = (s.w, s.h);
    let slope: Vec<f32> = (0..w * h)
        .map(|i| {
            let (c, mut m) = (s.c[i], 0f32);
            // (a step in the dark is a smaller number)
            let light = |c: [f32; 3]| c.iter().fold(0.0, |a: f32, b| a.max(*b));
            beside(i, w, h, |j| m = m.max((0..3).map(|k| (c[k] - s.c[j][k]).abs()).fold(0.0, f32::max) / (light(c).max(light(s.c[j])) / 0.35).clamp(0.15, 1.0)));
            0.0004 + (m - 0.012).max(0.0)
        })
        .collect();
    let mut way: Vec<f32> = p.iter().map(|v| if *v > 0.9 { 0.0 } else { 1e6 }).collect();
    for _ in 0..3 { near(&mut way, w, h, |i| slope[i]) }
    for i in 0..w * h { p[i] = p[i].max(ramp(WAY, WAY * 0.4, way[i]) * ramp(HALF, HALF * 2.0, said[i])) }
}
/// Places that hang together and are sky.
pub(crate) fn pieces(w: usize, h: usize, is: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let mut of = vec![false; w * h];
    let mut all = vec![];
    for i in 0..w * h {
        if of[i] || !is(i) {
            continue;
        }
        let mut piece = vec![i];
        let mut at = 0;
        of[i] = true;
        while at < piece.len() {
            beside(piece[at], w, h, |n| if !of[n] && is(n) { of[n] = true; piece.push(n) });
            at += 1
        }
        all.push(piece)
    }
    all
}
/// Where something fine stands before the sky: twigs, leaves, wires. (In the dark a step is a smaller number; what is as fine as most of the open sky is its noise, and stars.)
fn thin(s: &Small, rough: &[f32], sure: &[f32]) -> Vec<f32> {
    let v: Vec<f32> = (0..rough.len()).map(|i| rough[i] / (0.15 + 0.85 * s.c[i].iter().fold(0.0, |a: f32, b| a.max(*b)))).collect();
    let open = depth(&sure.iter().map(|v| *v > 0.6).collect::<Vec<_>>(), s.w, s.h);
    let mut sky: Vec<f32> = (0..v.len()).filter(|i| open[*i] > 2.0 && sure[*i] > 0.9).map(|i| v[i]).collect();
    let k = sky.len() / 3;
    let noise = if sky.is_empty() { 0.0 } else { *sky.select_nth_unstable_by(k, f32::total_cmp).1 };
    v.iter().map(|v| (v - 2.0 * noise).max(0.0)).collect()
}
/// So fine is what stands before it.
const THIN: f32 = 0.015;
/// How much of a piece of sky among branches is seen of them around it, how far its colour may be from that of the sky, and how surely it has to be it.
const AMONG: f32 = 0.4;
const SAME: f32 = 0.05;
const MAY: f32 = 0.1;
/// A place has the colour of the sky: nearly the same, or, where that has a colour, darker or lighter (a sky gets darker towards the edges of a photo).
fn same(c: [f32; 3], sky: [f32; 3]) -> bool {
    let most = |f: &dyn Fn(usize) -> f32| (0..3).map(f).fold(0.0, f32::max);
    let (hi, lo) = (most(&|k| sky[k]), 1.0 - most(&|k| 1.0 - sky[k]));
    let k = (0..3).map(|k| c[k] * sky[k]).sum::<f32>() / (0..3).map(|k| sky[k] * sky[k]).sum::<f32>().max(1e-4);
    most(&|i| (c[i] - sky[i]).abs()) < SAME || hi - lo > 0.15 * hi && (0.78..1.2).contains(&k) && most(&|i| (c[i] - k * sky[i]).abs()) < 0.7 * SAME
}
/// The colour that some places have, spread to all others: what is near counts, and what is far where nothing is.
fn spread(s: &Small, of: impl Fn(usize) -> bool) -> Vec<[f32; 3]> {
    let (w, h) = (s.w, s.h);
    let own: Vec<[f32; 4]> = (0..w * h).map(|i| if of(i) { let c = s.c[i]; [c[0], c[1], c[2], 1.0] } else { [0.0; 4] }).collect();
    let mut all = vec![[0f32; 4]; w * h];
    for (part, k) in [(12, 1.0), (6, 0.1), (3, 0.01), (1, 0.001)] {
        all.iter_mut().zip(even(&own, w, h, w.max(h) / part)).for_each(|(a, m)| (0..4).for_each(|q| a[q] += m[q] * k))
    }
    all.iter().map(|a| [0, 1, 2].map(|k| a[k] / a[3].max(1e-9))).collect()
}
/// Puts in what was not said to be sky and is it: places without anything before them that have its colour, with branches around them. They are taken or left as they hang together.
/// Those that were left: no gaps are looked for there.
fn pockets(s: &Small, said: &[f32], thin: &[f32], p: &mut [f32], ask: Ask) -> Vec<bool> {
    let (w, h) = (s.w, s.h);
    let sky = spread(s, |i| p[i] > 0.5 && thin[i] < THIN);
    let twigs = boxed(&thin.iter().map(|v| (*v > THIN) as u8 as f32).collect::<Vec<_>>(), w, h, 3, 3);
    // (a sky with clouds has more than one colour)
    let open: Vec<[f32; 3]> = (0..w * h).filter(|i| p[*i] > 0.9 && thin[*i] < THIN).map(|i| s.c[i]).collect();
    let one_of = |c: [f32; 3]| open.iter().filter(|o| (0..3).all(|k| (o[k] - c[k]).abs() < SAME * 0.6)).count() * 100 > open.len().max(1000);
    let mut far: Vec<f32> = p.iter().map(|v| if *v > 0.9 { 0.0 } else { 1e6 }).collect();
    near(&mut far, w, h, |_| 1.0);
    let mut left = vec![false; w * h];
    let mut all: Vec<Vec<usize>> = pieces(w, h, |i| p[i] < 0.9 && thin[i] < THIN).into_iter().filter(|v| v.len() >= 3).collect();
    all.sort_by_key(|v| std::cmp::Reverse(v.len()));
    let mut looks = 0;
    for v in &all {
        let n = v.len() as f32;
        let mean = |f: &dyn Fn(usize) -> f32| v.iter().map(|i| f(*i)).sum::<f32>() / n;
        let (c, of) = ([0, 1, 2].map(|k| mean(&|i| s.c[i][k])), [0, 1, 2].map(|k| mean(&|i| sky[i][k])));
        // (what is around it and is no sky: how much of that is fine, and how fine)
        let (mut round, mut how, mut m) = (0.0, 0.0, 0.0);
        for i in v {
            beside(*i, w, h, |j| if thin[j] >= THIN { round += twigs[j]; how += thin[j]; m += 1.0 })
        }
        let away = v.iter().map(|i| far[*i]).fold(f32::MAX, f32::min);
        let may = n < 0.05 * (w * h) as f32 && away < 0.15 * w.max(h) as f32 * (1.0 + (mean(&|i| said[i]) * 3.0).min(1.0)) && mean(&|i| said[i]) > MAY && m > 0.0 && round > AMONG * m && how > 3.0 * THIN * m && (same(c, of) || one_of(c));
        let house = may && looks < LOOKS && v.len() >= LARGE && { looks += 1; house(s, v, ask) };
        v.iter().for_each(|i| if may && !house { p[*i] = 1.0 } else if p[*i] < 0.5 { left[*i] = true })
    }
    left
}
/// How many pieces are looked at by themselves at most, and how large they have to be.
const LOOKS: usize = 12;
const LARGE: usize = 20;
/// A piece, looked at by itself, is something built: a white house between trees.
fn house(s: &Small, v: &[usize], ask: Ask) -> bool {
    let (w, h) = (s.w, s.h);
    let b = v.iter().fold([w, h, 0, 0], |b, i| [b[0].min(i % w), b[1].min(i / w), b[2].max(i % w + 1), b[3].max(i / w + 1)]);
    let (mx, my) = (1.0 + 0.1 * (b[2] - b[0]) as f32, 1.0 + 0.1 * (b[3] - b[1]) as f32);
    let part = [(b[0] as f32 - mx) / w as f32, (b[1] as f32 - my) / h as f32, (b[2] as f32 + mx) / w as f32, (b[3] as f32 + my) / h as f32].map(|v| v.clamp(0.0, 1.0));
    let a = ask(part);
    a[0] < 0.08 && BUILT.iter().any(|k| a[*k] > 0.15)
}
/// Takes out houses that are white as the sky: pieces that do not reach the upper edge, and are something built.
fn houses(s: &Small, said: &mut [f32], p: &mut [f32], ask: Ask) {
    let mut all: Vec<Vec<usize>> = pieces(s.w, s.h, |i| p[i] > 0.5).into_iter().filter(|v| v.len() >= LARGE && v.iter().all(|i| *i >= s.w)).collect();
    all.sort_by_key(|v| std::cmp::Reverse(v.len()));
    for v in all.iter().take(LOOKS) {
        if house(s, v, ask) {
            out(s, v, said, p)
        }
    }
}
/// Takes out a piece: with its edges it is said to be none.
fn out(s: &Small, v: &[usize], said: &mut [f32], p: &mut [f32]) {
    for i in v {
        (p[*i], said[*i]) = (0.0, 0.0);
        beside(*i, s.w, s.h, |j| { said[j] = 0.0; beside(j, s.w, s.h, |k| said[k] = 0.0) })
    }
}
/// So much alike (the correlation of both) are the sky and what is seen of it in water.
const MIRRORED: f32 = 0.5;
/// Takes out what lies below the sky, with something between them, and is the sky once more, upside down: a lake. (A sky that goes on below a bridge or a branch goes on as it
/// was: it gets lighter downwards above it and below it.)
fn mirrored(s: &Small, said: &mut [f32], p: &mut [f32]) {
    let (w, h) = (s.w, s.h);
    let all = pieces(w, h, |i| p[i] > 0.5);
    let mut sky = vec![false; w * h];
    all.iter().filter(|v| v.iter().any(|i| *i < w)).flatten().for_each(|i| sky[*i] = true);
    for v in all.iter().filter(|v| v.len() >= 100 && v.iter().all(|i| *i >= w)) {
        // of every column the row where it begins, and the last one above it that is sky
        let mut top = vec![h; w];
        v.iter().for_each(|i| top[i % w] = top[i % w].min(i / w));
        let shore: Vec<Option<usize>> = (0..w).map(|x| if top[x] < h { (0..top[x]).rev().find(|y| sky[y * w + x]).map(|y| y + top[x]) } else { None }).collect();
        // how light it is, and how warm: whichever is more alike
        let light = |i: usize| { let c = s.c[i]; 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] };
        let warm = |i: usize| s.c[i][0] - s.c[i][2];
        let alike = |pairs: &[(usize, usize)], f: &dyn Fn(usize) -> f32| {
            let n = pairs.len() as f32;
            let m = pairs.iter().fold([0.0; 2], |a, q| [a[0] + f(q.0) / n, a[1] + f(q.1) / n]);
            let v = pairs.iter().fold([0.0; 3], |a, q| { let d = [f(q.0) - m[0], f(q.1) - m[1]]; [a[0] + d[0] * d[0] / n, a[1] + d[1] * d[1] / n, a[2] + d[0] * d[1] / n] });
            // (where nothing changes nothing is said)
            v[2] / ((v[0] + 1e-4) * (v[1] + 1e-4)).sqrt()
        };
        // (the shore lies somewhere between both)
        let most = (-6..=6i64).map(|by| {
            let pairs: Vec<(usize, usize)> = v.iter().filter_map(|i| { let (x, y) = (i % w, i / w); let j = usize::try_from(shore[x]? as i64 + by - y as i64).ok()? * w + x; (j < *i && sky[j]).then_some((*i, j)) }).collect();
            if pairs.len() < 60 || pairs.len() * 2 < v.len() { 0.0 } else { alike(&pairs, &light).max(alike(&pairs, &warm)) }
        });
        let most = most.fold(0.0, f32::max);
            if most > MIRRORED {
            out(s, v, said, p)
        }
    }
}
/// What has the colour of the sky near by differs by no more than this from it (code values).
const LIKE: f32 = 0.07;
/// Takes out small places by themselves that are far from the open sky, or not surely sky: lamps, panes, a white wall between twigs.
fn alone(s: &Small, rough: &[f32], said: &mut [f32], p: &mut [f32]) {
    let (w, h) = (s.w, s.h);
    let pieces = pieces(w, h, |i| p[i] > 0.3);
    const SMALL: usize = 150;
    let mut far = vec![1e6f32; w * h];
    pieces.iter().filter(|v| v.len() >= SMALL).flatten().for_each(|i| far[*i] = 0.0);
    // (the colours of the open sky around, where nothing stands before it)
    let thin = thin(s, rough, p);
    let main = spread(s, |i| far[i] == 0.0 && (thin[i] < THIN || p[i] > 0.9 && thin[i] < 2.0 * THIN));
    near(&mut far, w, h, |_| 1.0);
    for v in pieces.iter().filter(|v| v.len() < SMALL) {
        let mean = |f: &dyn Fn(usize) -> f32| v.iter().map(|i| f(*i)).sum::<f32>() / v.len() as f32;
        let sure = mean(&|i| said[i]);
        let away = v.iter().map(|i| far[*i]).fold(f32::MAX, f32::min);
        // (of what is nearest to them in colour: twigs before the sky are darker)
        let mut other: Vec<f32> = v.iter().map(|i| (0..3).map(|k| (s.c[*i][k] - main[*i][k]).abs()).fold(0.0, f32::max)).collect();
        let k = other.len() / 4;
        let other = *other.select_nth_unstable_by(k, f32::total_cmp).1;
        if away > w.max(h) as f32 * 0.04 && sure < 0.9 || other > LIKE && sure < 0.9 || sure < 0.4 {
            // (what has another colour is no gap between twigs either)
            v.iter().for_each(|i| (p[*i], said[*i]) = (0.0, if other > LIKE { said[*i].min(0.01) } else { said[*i] }))
        }
    }
}
fn logit(v: f32) -> f32 {
    (v.max(1e-6) / (1.0 - v).max(1e-6)).ln()
}
pub(crate) fn beside(i: usize, w: usize, h: usize, mut f: impl FnMut(usize)) {
    let (x, y) = (i % w, i / w);
    if x > 0 { f(i - 1) }
    if x + 1 < w { f(i + 1) }
    if y > 0 { f(i - w) }
    if y + 1 < h { f(i + w) }
}
/// How far every place is from where `v` ends (beyond the edge of the picture it goes on).
fn depth(v: &[bool], w: usize, h: usize) -> Vec<f32> {
    let mut d: Vec<f32> = v.iter().map(|v| if *v { 1e6 } else { 0.0 }).collect();
    near(&mut d, w, h, |_| 1.0);
    d
}
/// Every place gets the least of what is there and of what its neighbours have and a step to them costs.
pub(super) fn near(d: &mut [f32], w: usize, h: usize, cost: impl Fn(usize) -> f32) {
    const S: f32 = std::f32::consts::SQRT_2;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let (c, mut v) = (cost(i), d[i]);
            if x > 0 { v = v.min(d[i - 1] + c) }
            if y > 0 {
                v = v.min(d[i - w] + c);
                if x > 0 { v = v.min(d[i - w - 1] + c * S) }
                if x + 1 < w { v = v.min(d[i - w + 1] + c * S) }
            }
            d[i] = v
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let (c, mut v) = (cost(i), d[i]);
            if x + 1 < w { v = v.min(d[i + 1] + c) }
            if y + 1 < h {
                v = v.min(d[i + w] + c);
                if x + 1 < w { v = v.min(d[i + w + 1] + c * S) }
                if x > 0 { v = v.min(d[i + w - 1] + c * S) }
            }
            d[i] = v
        }
    }
}
/// Mean over a square of (2 r + 1), of several things at once.
pub(super) fn even<const N: usize>(v: &[[f32; N]], w: usize, h: usize, r: usize) -> Vec<[f32; N]> {
    let along = |v: &[[f32; N]], w: usize, h: usize| -> Vec<[f32; N]> {
        // (turned over, so that the second way is along rows as well)
        let mut rows = vec![[0f32; N]; w * h];
        rows.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(o, v)| {
            let mut s = [0f64; N];
            v[..r.min(w)].iter().for_each(|c| (0..N).for_each(|k| s[k] += c[k] as f64));
            for x in 0..w {
                if x + r < w { (0..N).for_each(|k| s[k] += v[x + r][k] as f64) }
                if x > r { (0..N).for_each(|k| s[k] -= v[x - r - 1][k] as f64) }
                let n = ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f64;
                o[x] = s.map(|s| (s / n) as f32)
            }
        });
        let mut o = vec![[0f32; N]; w * h];
        o.par_chunks_mut(h).enumerate().for_each(|(x, o)| (0..h).for_each(|y| o[y] = rows[y * w + x]));
        o
    };
    along(&along(v, w, h), h, w)
}
/// Light that a code value stands for.
pub(super) fn light() -> [f32; 256] {
    std::array::from_fn(|i| { let v = i as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } })
}
pub(super) fn ramp(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// How far from its edge the sky is looked for between leaves, as a share of the longer side: 200 pixels of a photo of 24 million.
const REACH: f32 = 200.0 / 6000.0;
/// How far from the hue of the sky it may be, dimmed by leaves.
const DIMMED: f32 = 0.12;
/// A photo as light as a camera makes it, if it is darker: camera RAW that nobody has developed is by far, and a white sky in it is grey.
pub fn lit(p: &Picture) -> Option<Picture> {
    let mut many = [0usize; 256];
    p.bgra.chunks_exact(4).for_each(|c| many[c[0].max(c[1]).max(c[2]) as usize] += 1);
    let (mut n, mut top) = (0, 256);
    while top > 1 && n * 20 < p.bgra.len() / 4 {
        top -= 1;
        n += many[top]
    }
    let lin = light();
    let gain = (lin[LIGHT] / lin[top].max(1e-4)).min(8.0);
    if gain < 1.2 {
        return None;
    }
    let table: [u8; 256] = std::array::from_fn(|i| {
        let v = lin[i] * gain;
        let v = if v > 0.6 { 1.0 - 0.4 * (-(v - 0.6) / 0.4).exp() } else { v };
        ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
    });
    Some(Picture { w: p.w, h: p.h, bgra: p.bgra.iter().enumerate().map(|(i, v)| if i % 4 == 3 { *v } else { table[*v as usize] }).collect() })
}
/// So light (a code value) are the lightest twentieth of most photos that a camera made.
const LIGHT: usize = 238;
/// So surely the system says of a photo that there is sky in it, where none was found, for it to be looked for once more without the grain.
const SAID: f32 = 0.5;
/// A picture without its grain: means of 5 x 5 pixels.
fn calm(p: &Picture) -> Picture {
    let v: Vec<[f32; 4]> = p.bgra.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]].map(|v| v as f32)).collect();
    Picture { w: p.w, h: p.h, bgra: even(&v, p.w as usize, p.h as usize, 2).iter().flat_map(|c| c.map(|v| v.round() as u8)).collect() }
}
/// Of a sky that was found without the grain and has a colour (a blue one), what is seen of it elsewhere: what has its colour, as it is near by (`same`). The
/// decisions, which learned of skies without grain, are less sure there of small parts between twigs.
fn again(s: &Small, said: &mut [f32], p: &mut [f32]) {
    if p.iter().all(|v| *v <= 0.9) {
        return;
    }
    let sky = spread(s, |i| p[i] > 0.9);
    for i in 0..p.len() {
        let c = sky[i];
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        if hi - lo > 0.2 * hi && same(s.c[i], c) {
            (p[i], said[i]) = (1.0, said[i].max(0.9))
        }
    }
}
/// The sky of a photograph: how much of it shows at every place. Empty: there is none.
pub fn mask(p: &Picture, ask: Ask) -> Mask {
    found(p, ask, false).0
}
/// `mask`, and whether it was found only without the grain of the picture (`calm`). `grain`: it is known that there is grain (another frame of the recording said so): it is taken out at once, and only
/// where there is no sky then it is looked for with it.
pub(crate) fn found(p: &Picture, ask: Ask, grain: bool) -> (Mask, bool) {
    if grain {
        let (m, is) = looked(p, ask, true);
        if m.area() > 0.0 {
            return (m, is);
        }
    }
    looked(p, ask, false)
}
fn looked(p: &Picture, ask: Ask, grain: bool) -> (Mask, bool) {
    let none = (Mask::empty(p.w, p.h), false);
    if p.w < 32 || p.h < 32 {
        return none;
    }
    let mut s = small(p);
    let mut rough = detail(p, &s);
    let [mut said, mut sure] = if grain { [vec![], vec![]] } else { coarse(p, &s, &rough, ask) };
    // (no place of it is sure, and the system says that there is sky: grain all over it, which a sky that is asked for has not, is taken out and it is asked again)
    let grain = grain || sure.is_empty() && ask([0.0, 0.0, 1.0, 1.0])[0] >= SAID;
    if grain {
        let q = calm(p);
        s = small(&q);
        rough = detail(&q, &s);
        [said, sure] = coarse(&q, &s, &rough, ask);
        again(&s, &mut said, &mut sure)
    }
    if sure.iter().filter(|v| **v > 0.5).count() * 400 <= sure.len() {
        return none;
    }
    let thin = thin(&s, &rough, &sure);
    let left = pockets(&s, &said, &thin, &mut sure, ask);
    let mut m = fine(p, &s, &said, &sure, &thin, &left);
    let (kx, ky) = (s.w as f32 / p.w as f32, s.h as f32 / p.h as f32);
    super::hills::out(p, &mut m, &|x, y| said[((y as f32 * ky) as usize).min(s.h - 1) * s.w + ((x as f32 * kx) as usize).min(s.w - 1)]);
    super::haze::hills(p, &mut m, &|x, y| said[((y * s.h as f32) as usize).min(s.h - 1) * s.w + ((x * s.w as f32) as usize).min(s.w - 1)]);
    super::haze::soften(p, &mut m);
    (m, grain)
}
fn fine(p: &Picture, s: &Small, told: &[f32], sure: &[f32], thin: &[f32], left: &[bool]) -> Mask {
    let (w, h) = (p.w as usize, p.h as usize);
    let (sw, sh) = (s.w, s.h);
    let cell = w as f32 / sw as f32;
    let lin = light();
    let open = depth(&sure.iter().map(|v| *v > 0.6).collect::<Vec<_>>(), sw, sh);
    // ---- the colour of the sky, from where it is open, spread to where it is not
    let of = |c: [f32; 3]| c.map(|v| lin[(v * 255.0) as usize & 255]);
    let mut sky: Vec<[f32; 4]> = (0..sw * sh).map(|i| { let k = sure[i].powi(3) * if open[i] > 2.0 { 1.0 } else { 0.02 } / (1.0 + (thin[i] / 0.015).powi(2)); let c = of(s.c[i]); [c[0] * k, c[1] * k, c[2] * k, k] }).collect();
    let mut all = vec![[0f32; 4]; sw * sh];
    for r in [2, 5, 11, 24, 60, 224] {
        let m = even(&sky, sw, sh, r);
        // (what is near counts, until there is enough of it)
        all.iter_mut().zip(&m).for_each(|(a, m)| { let k = (0.02 - a[3]).max(0.0) / 0.02; (0..4).for_each(|q| a[q] += m[q] * k) })
    }
    sky.iter_mut().zip(&all).for_each(|(o, a)| *o = if a[3] > 1e-9 { [a[0] / a[3], a[1] / a[3], a[2] / a[3], 1.0] } else { [0.0; 4] });
    // beside a cloud there are two: the deepest blue of the open sky near by as well; and between leaves it is darker, with its own hue
    let deepest = |of: &dyn Fn(usize) -> Option<[f32; 3]>| -> Vec<[f32; 3]> {
        let mut blue: Vec<[f32; 3]> = (0..sw * sh).map(|i| of(i).unwrap_or([f32::MAX; 3])).collect();
        for turn in 0..40 {
            let was = blue.clone();
            for i in 0..sw * sh {
                // (far away only where there is none nearer)
                if turn < 14 || was[i][0] == f32::MAX {
                    beside(i, sw, sh, |j| if was[j][0] < blue[i][0] { blue[i] = was[j] })
                }
            }
        }
        blue.iter_mut().zip(&sky).for_each(|(b, s)| if b[0] == f32::MAX { *b = [s[0], s[1], s[2]] });
        blue
    };
    let dimmed = |i: usize| -> bool {
        let (c, s) = (of(s.c[i]), sky[i]);
        let k = (0..3).map(|q| c[q] * s[q]).sum::<f32>() / (0..3).map(|q| s[q] * s[q]).sum::<f32>().max(1e-6);
        k > 0.35 && (0..3).all(|q| (c[q] - k * s[q]).abs() < DIMMED * k * s[0].max(s[1]).max(s[2]))
    };
    let pure = |i: usize| open[i] > 1.5 && thin[i] < 0.02;
    let blue = deepest(&|i| pure(i).then(|| of(s.c[i])));
    let dim = deepest(&|i| (pure(i) || open[i] > 1.5 && dimmed(i)).then(|| of(s.c[i])));
    let at = |v: &dyn Fn(usize) -> f32, x: usize, y: usize| -> f32 {
        let (u, q) = (((x as f32 + 0.5) / cell - 0.5).clamp(0.0, sw as f32 - 1.0), ((y as f32 + 0.5) * sh as f32 / h as f32 - 0.5).clamp(0.0, sh as f32 - 1.0));
        let (i, j) = (u as usize, q as usize);
        let (fx, fy) = (u - i as f32, q - j as f32);
        let (i1, j1) = ((i + 1).min(sw - 1), (j + 1).min(sh - 1));
        (v(j * sw + i) * (1.0 - fx) + v(j * sw + i1) * fx) * (1.0 - fy) + (v(j1 * sw + i) * (1.0 - fx) + v(j1 * sw + i1) * fx) * fy
    };
    let n = w * h;
    let each = |f: &(dyn Fn(usize, usize, usize) -> f32 + Sync)| -> Vec<f32> { (0..n).into_par_iter().map(|i| f(i, i % w, i / w)).collect() };
    let soft = each(&|_, x, y| at(&|i| sure[i], x, y));
    // (its edge is laid on that of the picture, also where both sides are nearly alike: He and others, "Guided image filtering", PAMI 2013)
    let soft = {
        let r = (cell * 1.6) as usize;
        let y = |i: usize| { let q = i * 4; (p.bgra[q] as f32 * 0.2 + p.bgra[q + 1] as f32 * 0.5 + p.bgra[q + 2] as f32 * 0.3) / 255.0 };
        let m = even(&(0..n).into_par_iter().map(|i| { let g = y(i); [g, soft[i], g * g, g * soft[i]] }).collect::<Vec<_>>(), w, h, r);
        let k = even(&m.par_iter().map(|m| { let a = (m[3] - m[0] * m[1]) / (m[2] - m[0] * m[0] + 2e-5); [a, m[1] - a * m[0]] }).collect::<Vec<_>>(), w, h, r);
        (0..n).into_par_iter().map(|i| ramp(0.12, 0.88, k[i][0] * y(i) + k[i][1])).collect::<Vec<f32>>()
    };
    let px = |i: usize| { let q = i * 4; [lin[p.bgra[q + 2] as usize], lin[p.bgra[q + 1] as usize], lin[p.bgra[q] as usize]] };
    let two = |b: &[[f32; 3]]| -> Vec<[f32; 6]> { sky.iter().zip(b).map(|(a, b)| [a[0], a[1], a[2], b[0], b[1], b[2]]).collect() };
    let (both, between) = (two(&blue), two(&dim));
    let place = |x: usize, n: usize, m: usize| -> (usize, usize, f32) { let u = ((x as f32 + 0.5) * m as f32 / n as f32 - 0.5).clamp(0.0, m as f32 - 1.0); (u as usize, (u as usize + 1).min(m - 1), u.fract()) };
    let across: Vec<(usize, usize, f32)> = (0..w).map(|x| place(x, w, sw)).collect();
    let down: Vec<(usize, usize, f32)> = (0..h).map(|y| place(y, h, sh)).collect();
    let of_two = |v: &[[f32; 6]], x: usize, y: usize| -> [[f32; 3]; 2] {
        let ((i, i1, fx), (j, j1, fy)) = (across[x], down[y]);
        let (a, b, c, d) = (&v[j * sw + i], &v[j * sw + i1], &v[j1 * sw + i], &v[j1 * sw + i1]);
        let m: [f32; 6] = std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy);
        [[m[0], m[1], m[2]], [m[3], m[4], m[5]]]
    };
    let skies = |x: usize, y: usize| of_two(&both, x, y);
    let of_light = |c: &[f32; 3], s: &[f32; 3]| (0..3).map(|k| (c[k] + 0.004) / (s[k] + 0.004)).fold(f32::MAX, f32::min);
    // (with what is beside it)
    let twigs: Vec<f32> = (0..sw * sh).map(|i| { let (x, y) = (i % sw, i / sw); let mut m = 0f32; for b in y.saturating_sub(1)..=(y + 1).min(sh - 1) { for a in x.saturating_sub(1)..=(x + 1).min(sw - 1) { m = m.max(thin[b * sw + a]) } } m }).collect();
    // (where they are nearly everywhere: a wood, a crown)
    let wood = boxed(&thin.iter().map(|v| (*v > THIN) as u8 as f32).collect::<Vec<_>>(), sw, sh, 3, 3);
    let wood: Vec<f32> = (0..sw * sh).map(|i| if left[i] { 0.0 } else { 1.0 } * ramp(0.3, 0.6, wood[i]) * ramp(-5.6, -3.6, logit(told[i]))).collect();
    let twigs = each(&|_, x, y| ramp(0.01, 0.03, at(&|i| twigs[i], x, y)));
    // ---- what stands before it here, and how much of the sky shows
    let mut show = soft.clone();
    let mut sure_of = vec![1f32; n];
    let mut light_of = vec![1f32; n];
    let r = ((w.max(h) as f32 / 3072.0) * 14.0).round().max(3.0) as usize;
    // (how much of the light of the sky there can be in it at most)
    let as_sky = |i: usize, c: [f32; 3]| skies(i % w, i / w).iter().map(|s| of_light(&c, s)).fold(0.0, f32::max);
    for turn in 0..3 {
        let v: Vec<[f32; 4]> = (0..n)
            .into_par_iter()
            .map(|i| {
                let c = px(i);
                // (a wire is a mixture in every place: what is darker says more)
                let a = as_sky(i, c);
                let k = ((1.0 - show[i]).powi(2) + 1e-4 * (1.0 - soft[i])) * (1.0 - a.min(0.9)).powi(2) * (1.0 - ramp(0.5, 0.85, a) * ramp(0.03, 0.2, soft[i])) * (1.0 - ramp(0.88, 0.96, a));
                [c[0] * k, c[1] * k, c[2] * k, k]
            })
            .collect();
        let m = even(&v, w, h, if turn == 0 { r * 2 } else { r });
        let out: Vec<(f32, f32, f32)> = (0..n)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let c = px(i);
                let twig = twigs[i];
                let one = |s: [f32; 3]| {
                    // (where nothing stands before it: a tenth of its light)
                    let g = 3e-3;
                    let f = [0, 1, 2].map(|k| (m[i][k] + 0.1 * s[k] * g) / (m[i][3] + g));
                    let d = [0, 1, 2].map(|k| s[k] - f[k]);
                    let dd: f32 = d.iter().map(|v| v * v).sum();
                    let a = (0..3).map(|k| (c[k] - f[k]) * d[k]).sum::<f32>() / dd.max(1e-9);
                    let bright = s.iter().sum::<f32>() / 3.0;
                    // (a sky nearly as bright as what is before it says little)
                    let k = ramp(0.3, 0.6, dd.sqrt() / (bright + 0.02));
                    // no more of the sky shows than there is of its light
                    let a = ((a.min(of_light(&c, &s) * 1.12) - 0.08) / 0.84).clamp(0.0, 1.0);
                    // (where the sky is bluer than what is before it, and that is light, the share of blue says it as well: bark in the sun is as light as a grey sky)
                    let sum = |v: &[f32; 3]| v[0] + v[1] + v[2] + 1e-5;
                    let (st, ft, ct) = (sum(&s), sum(&f), sum(&c));
                    let (sb, fb, cb) = (s[2] / st, f[2] / ft, c[2] / ct);
                    let (x, y) = (ft * (cb - fb).max(0.0), st * (sb - cb).max(0.0));
                    let by_blue = twig * ramp(0.18, 0.36, ft / st) * ramp(0.03, 0.08, sb - fb) * ramp(0.03, 0.1, ct) * (1.0 - ramp(0.9, 1.1, ct / st));
                    let a = a + (a.min(1.15 * x / (x + y + 1e-9)) - a) * by_blue;
                    // a leaf in the sun has less blue than any mixture of both
                    let off = f[2] + a * d[2] - c[2];
                    (a * (1.0 - ramp(0.1, 0.25, off / dd.sqrt().max(1e-4))), k, s.iter().sum::<f32>())
                };
                let [a, b] = of_two(&between, x, y).map(one);
                if b.0 * b.1 > a.0 * a.1 { b } else { a }
            })
            .collect();
        for (i, (a, k, s)) in out.into_iter().enumerate() {
            (show[i], sure_of[i], light_of[i]) = (a, k, s)
        }
    }
    // ---- near the sky, on ways that are shorter where it shows
    let mut far: Vec<f32> = soft.iter().map(|v| if *v > 0.6 { 0.0 } else { 1e6 }).collect();
    for _ in 0..2 {
        near(&mut far, w, h, |i| if show[i] > 0.6 { 0.25 } else { 1.0 })
    }
    // (further where it was nearly said to be sky)
    let most: Vec<f32> = told.iter().map(|v| REACH * w.max(h) as f32 * (1.0 + 3.0 * ramp(-4.0, -1.5, logit(*v)) + 8.0 * ramp(-2.5, -0.5, logit(*v)))).collect();
    let most = each(&|_, x, y| at(&|i| most[i], x, y));
    // ---- what is as large as a wall, was not said to be sky and has another colour is no gap between leaves: with all of it up to its edges
    let mut wall = {
        let v: Vec<[f32; 2]> = (0..n)
            .into_par_iter()
            .map(|i| {
                if soft[i] >= 0.5 || far[i] >= most[i] {
                    return [0.0; 2];
                }
                let c = px(i);
                let code = |c: [f32; 3]| c.map(|v| v.powf(1.0 / 2.2));
                let same = skies(i % w, i / w).iter().any(|s| same(code(c), code(*s)));
                [(as_sky(i, c) > 0.6) as u8 as f32, same as u8 as f32]
            })
            .collect();
        let v = even(&v, w, h, r * 2 / 3);
        (0..n).into_par_iter().map(|i| { if v[i][0] < 0.93 { return 1e6 } let told = at(&|k| told[k], i % w, i / w); if told > 0.35 || v[i][1] > 0.6 && told > 0.02 && at(&|k| left[k] as u8 as f32, i % w, i / w) < 0.5 { 1e6 } else { 0.0 } }).collect::<Vec<f32>>()
    };
    near(&mut wall, w, h, |i| if as_sky(i, px(i)) > 0.35 { 1.0 } else { 1e3 });
    // the darkest colour that the open sky has near by
    let least: Vec<[f32; 3]> = (0..sw * sh)
        .map(|i| {
            let (x, y) = (i % sw, i / sw);
            let mut m = [sky[i][0], sky[i][1], sky[i][2]];
            for b in y.saturating_sub(2)..=(y + 2).min(sh - 1) {
                for a in x.saturating_sub(2)..=(x + 2).min(sw - 1) {
                    if open[b * sw + a] > 2.0 && (thin[b * sw + a] < 0.02 || dimmed(b * sw + a)) { let c = of(s.c[b * sw + a]); (0..3).for_each(|k| m[k] = m[k].min(c[k])) }
                }
            }
            m
        })
        .collect();
    // a gap has a place at which only the sky is seen; a hill in the haze beside dark leaves is half as light everywhere
    let full = {
        let t = (r / 3).max(2);
        let row = each(&|_, x, y| (x.saturating_sub(t)..=(x + t).min(w - 1)).map(|u| show[y * w + u]).fold(0.0, f32::max));
        each(&|_, x, y| (y.saturating_sub(t)..=(y + t).min(h - 1)).map(|v| row[v * w + x]).fold(0.0, f32::max))
    };
    let deep = each(&|_, x, y| at(&|i| open[i].min(9.0), x, y));
    let v: Vec<(f32, f32)> = (0..n)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let said = ramp(0.2, 0.8, soft[i]);
            let m = said + (show[i] - said) * sure_of[i];
            // open sky, with clouds lighter and darker than what is beside them; twigs and wires are darker by far, and leaves have another colour
            let c = px(i);
            let like = (0..3).map(|k| (c[k] + 0.004) / (at(&|i| least[i][k], x, y) + 0.004)).fold(f32::MAX, f32::min);
            let m = m + (1.0 - m) * ramp(2.0, 4.0, deep[i]) * ramp(0.2 + 0.25 * twigs[i], 0.45 + 0.25 * twigs[i], like);
            let may = (1.0 - ramp(most[i] * 0.75, most[i], far[i])) * ramp(0.5, 0.7, full[i]) * at(&|i| wood[i], x, y) * if wall[i] < r as f32 * 2.5 { 0.0 } else { 1.0 };
            // (what is lighter than the sky, in a gap, is something white)
            let [a, b] = skies(x, y);
            let of = [0, 1, 2].map(|k| (c[k] + 0.01) / (a[k].max(b[k]) + 0.01));
            // (one that is as blue is the sky, sharpened; one that is not has another colour)
            let white = if of[2] > 0.9 { (c.iter().sum::<f32>() + 0.03) / (a.iter().sum::<f32>().max(b.iter().sum::<f32>()) + 0.03) } else { of.iter().fold(0.0, |a: f32, b| a.max(*b)) };
            let m = m * (may * ramp(1.6, 1.25, white)).max(ramp(0.3, 0.6, soft[i]));
            // the share of the sky in the light of a place, not of its area: a dark leaf takes little of it away
            let (c, s) = (c.iter().sum::<f32>(), light_of[i]);
            ((m * s / c.max(m * s).max(1e-4)).max(m), c / s.max(1e-4))
        })
        .collect();
    // (a photo is larger than its mask: beside the sky what is dark goes with it, or a thin line of it stays)
    let v = (0..n)
        .into_par_iter()
        .map(|i| {
            let (m, dark) = v[i];
            let mut most = 0f32;
            beside(i, w, h, |j| most = most.max(v[j].0));
            (m.max(most * 0.9 * ramp(0.75, 0.35, dark)) * 255.0).round() as u8
        })
        .collect();
    Mask { w: p.w, h: p.h, v }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::scene::{Said, WORDS};
    const W: u32 = 1200;
    const H: u32 = 800;
    /// A tree before the sky, with gaps: their middles and how wide they are (pixels).
    const GAPS: [([f32; 2], f32); 5] = [([300.0, 415.0], 3.0), ([520.0, 420.0], 2.5), ([610.0, 412.0], 3.0), ([850.0, 424.0], 3.5), ([980.0, 417.0], 2.5)];
    fn drawn(f: impl Fn(f32, f32) -> [f32; 3]) -> Picture {
        let rgb: Vec<u8> = (0..W * H).flat_map(|i| f((i % W) as f32 + 0.5, (i / W) as f32 + 0.5).map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect();
        Picture::from_rgb(W, H, &rgb)
    }
    fn sky(y: f32) -> [f32; 3] {
        let k = y / H as f32;
        [0.45 + 0.6 * k, 0.6 + 0.45 * k, 0.88 + 0.12 * k]
    }
    fn leaves(x: f32, y: f32) -> [f32; 3] {
        let n = ((x * 0.71).sin() * (y * 0.63).cos() + (x * 0.23 + y * 0.31).sin() * 0.6) * 0.05;
        [0.12 + n, 0.17 + n, 0.07 + n * 0.5]
    }
    /// What the system says where there is so surely sky, water, something built, plants.
    fn said([sky, water, built, plants]: [f32; 4]) -> Said {
        WORDS.map(|w| match w[0] {
            "sky" | "blue_sky" => sky,
            "water" | "lake" => water,
            "structure" | "building" => built,
            "plant" | "foliage" | "land" => plants,
            "outdoor" => sky.max(plants),
            _ => 0.0,
        })
    }
    /// What it says of a photo whose upper half is open sky.
    fn says(a: [f32; 4]) -> Said {
        said(if a[1] < 0.5 { [0.9, 0.0, 0.0, if a[3] > 0.6 { 0.6 } else { 0.1 }] } else { [0.001, 0.0, 0.0, 0.8] })
    }
    fn at(m: &Mask, x: f32, y: f32) -> u8 {
        m.v[(y as u32 * m.w + x as u32) as usize]
    }
    #[test]
    fn the_sky_between_leaves_belongs_to_it() {
        let p = drawn(|x, y| if y < 400.0 || GAPS.iter().any(|(c, r)| (x - c[0]).hypot(y - c[1]) < *r) { sky(y) } else { leaves(x, y) });
        let m = mask(&p, &says);
        assert!(at(&m, 600.0, 200.0) > 250 && at(&m, 600.0, 600.0) < 5);
        for (c, _) in GAPS {
            assert!(at(&m, c[0], c[1]) > 200, "the gap at {c:?}: {}", at(&m, c[0], c[1]));
            assert!(at(&m, c[0] + 14.0, c[1] + 2.0) < 60, "the leaves beside it: {}", at(&m, c[0] + 14.0, c[1] + 2.0))
        }
    }
    /// Leaves and trunks in the sun, with the sky between them, are brighter than what is around them and none of it.
    #[test]
    fn leaves_in_the_sun_are_no_sky() {
        let n = |x: f32, y: f32, k: f32| ((x * k).sin() * (y * k * 0.83).cos() + (x * k * 0.37 + y * k * 0.51).sin()) * 0.5;
        // trunks, twigs and needles, sunlit; snow below
        let wood = |x: f32, y: f32| { let v = 0.52 + 0.20 * n(x, y * 0.12, 0.23) + 0.14 * n(x, y, 0.53) + 0.10 * n(x, y, 0.05); [v * 1.04, v, v * 0.72] };
        let p = drawn(|x, y| if y < 90.0 + 70.0 * n(x, 0.0, 0.02) || n(x, y, 0.31) > 0.80 && y < 420.0 { [0.74, 0.86, 0.95] } else if y > 520.0 + 20.0 * n(x, y, 0.01) { let v = 0.90 + 0.05 * n(x, y, 0.07); [v, v, v * 1.03] } else { wood(x, y) });
        let m = mask(&p, &says);
        let of: Vec<bool> = (0..4000).map(|i| ((i * 37 % 1180) as f32 + 10.0, 210.0 + (i * 13 % 170) as f32)).filter(|(x, y)| n(*x, *y, 0.31) < 0.6).map(|(x, y)| at(&m, x, y) > 100).collect();
        let share = of.iter().filter(|v| **v).count() as f32 / of.len() as f32;
        println!("{share}");
        assert!(share < 0.04, "{share}");
        assert!(at(&m, 600.0, 30.0) > 250)
    }
    /// Where the system says that there is no sky there is none, however blue it is; and what is said of a wall goes for the wall.
    #[test]
    fn a_studio_and_a_white_wall_are_no_sky() {
        let p = drawn(|x, y| if (x - 600.0).hypot(y - 500.0) < 200.0 { [0.5, 0.3, 0.2] } else { sky(y * 0.5) });
        assert_eq!(mask(&p, &|_| said([0.01, 0.0, 0.0, 0.0])).area(), 0.0, "a blue wall");
        // a white house below the trees
        let wall = |x: f32, y: f32| (400.0..700.0).contains(&x) && (470.0..640.0).contains(&y);
        let p = drawn(|x, y| if y < 400.0 { sky(y) } else if wall(x, y) { sky(390.0) } else { leaves(x, y) });
        let m = mask(&p, &|a| { let mid = [(a[0] + a[2]) * 0.5 * W as f32, (a[1] + a[3]) * 0.5 * H as f32]; if a[3] - a[1] < 0.4 && wall(mid[0], mid[1]) { said([0.01, 0.0, 0.8, 0.0]) } else { says(a) } });
        let most = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).filter(|(x, y)| wall(*x as f32, *y as f32)).map(|(x, y)| at(&m, x as f32, y as f32)).max();
        assert!(most < Some(40), "{most:?}");
        assert!(at(&m, 550.0, 200.0) > 250)
    }
    /// People before a white sky: hardly any sky is said, but that there is a house behind them. Before the white wall of a studio nothing is.
    #[test]
    fn a_white_sky_is_one_outside() {
        let person = |x: f32, y: f32| (450.0..700.0).contains(&x) && y > 250.0;
        let p = drawn(|x, y| if person(x, y) { [0.05, 0.22, 0.45] } else if y < 520.0 { let v = 0.965 - 0.02 * y / 520.0; [v, v + 0.004, v + 0.006] } else { leaves(x, y) });
        let m = mask(&p, &|_| said([0.01, 0.0, 0.8, 0.6]));
        assert!(at(&m, 200.0, 100.0) > 240 && at(&m, 1000.0, 300.0) > 240, "{} {}", at(&m, 200.0, 100.0), at(&m, 1000.0, 300.0));
        assert!(at(&m, 575.0, 500.0) < 20 && at(&m, 200.0, 700.0) < 20);
        assert_eq!(mask(&p, &|_| said([0.001, 0.0, 0.8, 0.003])).area(), 0.0, "a studio");
    }
    /// Camera RAW as it is is dark: its white sky is as light as one that a camera developed. What is as light is left alone.
    #[test]
    fn a_dark_photo_is_seen_as_light_as_a_camera_makes_it() {
        let of = |k: f32| drawn(move |_, y| if y < 300.0 { [0.96 * k, 0.965 * k, 0.97 * k] } else { [0.3 * k, 0.35 * k, 0.2 * k] });
        let l = lit(&of(0.5)).unwrap();
        assert!((0..3).all(|k| l.bgra[k] > 215), "the sky: {:?}", &l.bgra[..4]);
        let low = l.bgra.len() - 4;
        assert!(l.bgra[low + 1] > 60 && l.bgra[low + 1] < 130, "what is below it: {:?}", &l.bgra[low..]);
        assert!(lit(&of(1.0)).is_none())
    }
    /// A lake below the trees on its shore has the colours of the sky, and is none.
    #[test]
    fn a_lake_is_no_sky() {
        let p = drawn(|x, y| if y < 300.0 { sky(y) } else if y < 360.0 || y > 620.0 { leaves(x, y) } else { sky(660.0 - y) });
        let m = mask(&p, &|a| { let below = (a[1] + a[3]) * 0.5 > 0.42; said([if a[1] < 0.37 || below { 0.8 } else { 0.3 }, if below || a[3] - a[1] > 0.9 { 0.75 } else { 0.05 }, 0.0, 0.3]) });
        assert!(at(&m, 600.0, 150.0) > 250);
        assert!(at(&m, 600.0, 500.0) < 30, "{}", at(&m, 600.0, 500.0))
    }
    /// A cloud that goes over into the sky is sky, though what is said of it is half sure; a meadow of which as much is said is none.
    #[test]
    fn clouds_are_sky_and_meadows_are_not() {
        let cloud = |x: f32, y: f32| (1.0 - ((x - 600.0).hypot(y - 190.0) - 60.0) / 75.0).clamp(0.0, 1.0);
        let p = drawn(|x, y| {
            let k = cloud(x, y);
            if y < 375.0 { [0.25 + 0.65 * k, 0.45 + 0.45 * k, 0.85 + 0.05 * k] } else if y < 560.0 { leaves(x, y) } else { let n = leaves(x, y)[0] - 0.12; [0.40 + n, 0.60 + n, 0.15 + n] }
        });
        let m = mask(&p, &|a| {
            let (x, y) = ((a[0] + a[2]) * 0.5 * W as f32, (a[1] + a[3]) * 0.5 * H as f32);
            said([if a[3] - a[1] > 0.9 { 0.9 } else if y < 375.0 { 0.95 - 0.55 * cloud(x, y) } else if y < 560.0 { 0.01 } else { 0.4 }, 0.0, 0.0, if y < 375.0 { 0.1 } else { 0.8 }])
        });
        assert!(at(&m, 600.0, 190.0) > 230 && at(&m, 100.0, 100.0) > 250, "the cloud: {}, the sky beside it: {}", at(&m, 600.0, 190.0), at(&m, 100.0, 100.0));
        assert!(at(&m, 600.0, 700.0) < 30, "the meadow: {}", at(&m, 600.0, 700.0));
        assert!(at(&m, 600.0, 470.0) < 10, "the trees between them");
    }
}
