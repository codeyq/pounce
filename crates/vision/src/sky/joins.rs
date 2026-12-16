//! Where a part of a picture meets the sky: does the sky go on into it, or does something else begin there?
//!
//! The sky is one surface whose colour changes slowly and that is smooth (Zafarifar and de With, "Blue sky detection for picture quality enhancement", ACIVS 2006:
//! colour, smoothness and place), and it ends at an edge (Laungrungthip and others, "Edge-based detection of sky regions in images for solar exposure prediction",
//! IVCNZ 2008). So a part that lies beside the open sky is sky if, all along where they meet, it has the colour of the sky beside it and is as smooth, or goes over
//! into it without a sharp edge; a blue dome, a blue shirt, a rock, snow on a mountain or the sea below the horizon each meet it with a step. What is lighter and
//! whiter than the sky beside it and as smooth may be a cloud, whose edge can be sharp: of that nothing is said here. What stands thinly between them (bars, twigs,
//! wires) is looked across: the sky between the bars of scaffolding goes on from that beside it, pane by pane.
use super::photo::even;
use crate::frames::Picture;
use rayon::prelude::*;

/// How a part meets the sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meets {
    /// Nowhere near it.
    Not,
    /// The sky goes on into it.
    Goes,
    /// With a step: something else begins there.
    Step,
}
/// So much may the colour differ where they meet (the largest of the three, as a share of how light the lighter is; what is dark differs by smaller numbers).
const SAME: f32 = 0.06;
/// So much rougher than the sky beside it may it be (twice, and a grain of so much).
const ROUGHER: f32 = 2.0;
const GRAIN: f32 = 0.01;
/// Of the places where they meet, so many have to be alike for the sky to go on, and fewer than so many for a step.
const GOES: f32 = 0.6;
const STEP: f32 = 0.3;
/// How far across something thin it looks, as a share of the height of the picture.
const ACROSS: f32 = 1.0 / 45.0;
/// What lies so near (places) is right beside it; an edge between two places that differ by so much (as `SAME`) is sharp.
const BESIDE: usize = 2;
const EDGE: f32 = 0.1;
/// So much less colour (of its lightness) has a cloud than the sky around it.
const WHITER: f32 = 0.1;

/// For each part (places of `p`), how it meets `sky`.
pub fn meets(p: &Picture, sky: &[bool], parts: &[&[usize]]) -> Vec<Meets> {
    let (w, h) = (p.w as usize, p.h as usize);
    let n = w * h;
    let c = |i: usize| { let q = i * 4; [p.bgra[q + 2], p.bgra[q + 1], p.bgra[q]].map(|v| v as f32 / 255.0) };
    let mut of = vec![false; n];
    parts.iter().for_each(|v| v.iter().for_each(|i| of[*i] = true));
    // (inside each, a place from its edge: what lies on the edge is mixed with what is beside it)
    let inner = |m: &[bool]| -> Vec<bool> {
        (0..n).map(|i| { let (x, y) = (i % w, i / w); m[i] && (x == 0 || m[i - 1]) && (x + 1 == w || m[i + 1]) && (y == 0 || m[i - w]) && (y + 1 == h || m[i + w]) }).collect()
    };
    let (s_in, of_in) = (inner(sky), inner(&of));
    // (a part that is thin all over, a line along a twig, is held against the sky as it is)
    let slight: Vec<bool> = parts.iter().map(|v| v.iter().all(|i| !of_in[*i])).collect();
    let mut thin = vec![false; n];
    parts.iter().zip(&slight).filter(|x| *x.1).for_each(|(v, _)| v.iter().for_each(|i| thin[*i] = true));
    // how rough every place is, of those beside it that lie on the same side
    let rough = |m: &[bool], i: usize| -> f32 {
        let a = c(i);
        let mut t = 0f32;
        for j in [i + 1, i + w] {
            if j < n && m[j] && (j != i + 1 || (i + 1) % w != 0) {
                let b = c(j);
                t += (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
            }
        }
        t
    };
    let r = ((h as f32 * ACROSS).round() as usize).max(2);
    // (how sharp an edge is at every place, of those beside it; the largest near by: a cloud goes over into the sky, a dome stands before it)
    let light = |a: [f32; 3]| a[0].max(a[1]).max(a[2]);
    let sharp: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let a = c(i);
            let mut most = 0f32;
            for (ok, j) in [(x + 1 < w, i + 1), (y + 1 < h, i + w)] {
                if ok {
                    let b = c(j);
                    most = most.max((0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) / (0.15 + 0.85 * light(a).max(light(b))))
                }
            }
            most
        })
        .collect();
    let sharp = widest(&sharp, w, h, BESIDE);
    // (what each part is like near every place of it)
    let own: Vec<[f32; 10]> = (0..n)
        .into_par_iter()
        .map(|i| {
            let (q, t) = (of_in[i] as u8 as f32, thin[i] as u8 as f32);
            let k = c(i);
            let g = if q > 0.0 { rough(&of_in, i) } else if t > 0.0 { rough(&thin, i) } else { 0.0 };
            [k[0] * q, k[1] * q, k[2] * q, g * q, q, k[0] * t, k[1] * t, k[2] * t, g * t, t]
        })
        .collect();
    let near = even(&own, w, h, (r / 2).max(1));
    let mut parts_left: Vec<usize> = (0..parts.len()).collect();
    let mut out = vec![Meets::Not; parts.len()];
    let mut sky = s_in;
    // (pane by pane: what goes on from the sky is sky, and the next part is held against it)
    for _ in 0..8 {
        let all: Vec<[f32; 5]> = (0..n)
            .into_par_iter()
            .map(|i| {
                let s = sky[i] as u8 as f32;
                let k = c(i);
                let g = if s > 0.0 { rough(&sky, i) } else { 0.0 };
                [k[0] * s, k[1] * s, k[2] * s, g * s, s]
            })
            .collect();
        let m = even(&all, w, h, r);
        let close = even(&all, w, h, BESIDE);
        let mut grew = false;
        parts_left.retain(|k| {
            let (mut met, mut alike, mut cloud) = (0usize, 0usize, 0usize);
            for i in parts[*k] {
                let b = if slight[*k] { &near[*i][5..] } else { &near[*i][..5] };
                // (sky near by, and some of the part: right beside it, or across something thin)
                let beside = close[*i][4] * ((2 * BESIDE + 1) * (2 * BESIDE + 1)) as f32 > 0.5;
                let a = if beside { &close[*i] } else { &m[*i] };
                if a[4] * ((2 * r + 1) * (2 * r + 1)) as f32 <= 0.5 || b[4] <= 0.0 || !beside && m[*i][4] * ((2 * r + 1) * (2 * r + 1)) as f32 <= 2.0 {
                    continue;
                }
                met += 1;
                let s = [a[0] / a[4], a[1] / a[4], a[2] / a[4]];
                let q = [b[0] / b[4], b[1] / b[4], b[2] / b[4]];
                let step = (0..3).map(|k| (s[k] - q[k]).abs()).fold(0.0, f32::max) / (0.15 + 0.85 * light(s).max(light(q)));
                let (rs, rq) = (a[3] / a[4], b[3] / b[4]);
                let smooth = rq < ROUGHER * rs + GRAIN;
                let same = (step < SAME || beside && sharp[*i] < EDGE) && smooth;
                alike += same as usize;
                // (lighter than a sky that has a colour, and whiter, and as smooth: a cloud, whose edge may be sharp as well; below a white sky that is snow or a wall)
                let colour = |c: [f32; 3]| (light(c) - c[0].min(c[1]).min(c[2])) / light(c).max(1e-3);
                cloud += (!same && smooth && light(q) > light(s) && colour(q) + WHITER < colour(s)) as usize
            }
            // (a few places are an edge where nothing is said)
            if met < r * 2 {
                return true;
            }
            let share = alike as f32 / met as f32;
            let or_cloud = (alike + cloud) as f32 / met as f32;
            out[*k] = if share >= GOES { Meets::Goes } else if share < STEP && or_cloud < GOES { Meets::Step } else { Meets::Not };
            if out[*k] == Meets::Goes {
                grew = true;
                parts[*k].iter().for_each(|i| sky[*i] = sky[*i] || of_in[*i]);
            }
            out[*k] == Meets::Not
        });
        if !grew || parts_left.is_empty() {
            break;
        }
    }
    out
}
/// How much may change from a place to the next where the sky goes over into what is beside it (the largest of the three, as `SAME`, in a picture `WIDE`
/// places across), and how much more than that in all on the way.
const SLOWLY: f32 = 0.01;
const WIDE: f32 = 640.0;
const WAY: f32 = 0.015;
/// The places of `into` that the sky of `from` goes over into without a step: the band along the horizon where a deep blue sky grows pale does so slowly, and
/// snow begins at an edge (a soft one too: what changes faster than a sky does adds up on the way over it). Looked at are means of 5 x 5 places, of which
/// the noise of a film is a fifth.
pub fn goes_over(p: &Picture, from: &[bool], into: &[bool]) -> Vec<bool> {
    let (w, h) = (p.w as usize, p.h as usize);
    // (of the sky alone: not of the rock that stands in it)
    let c: Vec<[f32; 4]> = (0..w * h).map(|i| { let (q, k) = (i * 4, (from[i] || into[i]) as u8 as f32); [p.bgra[q + 2] as f32 / 255.0 * k, p.bgra[q + 1] as f32 / 255.0 * k, p.bgra[q] as f32 / 255.0 * k, k] }).collect();
    let c: Vec<[f32; 3]> = even(&c, w, h, 2).iter().map(|c| [c[0], c[1], c[2]].map(|v| v / c[3].max(1e-6))).collect();
    let light = |a: &[f32; 3]| a[0].max(a[1]).max(a[2]);
    let free = SLOWLY * WIDE / w.max(h) as f32;
    let slope: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            if !from[i] && !into[i] {
                return 1.0;
            }
            let mut most = 0f32;
            super::photo::beside(i, w, h, |j| if from[j] || into[j] { most = most.max((0..3).map(|k| (c[i][k] - c[j][k]).abs()).fold(0.0, f32::max) / (0.15 + 0.85 * light(&c[i]).max(light(&c[j])))) });
            (most - free).max(0.0)
        })
        .collect();
    let mut way: Vec<f32> = from.iter().map(|v| if *v { 0.0 } else { 1e6 }).collect();
    for _ in 0..3 {
        super::photo::near(&mut way, w, h, |i| slope[i])
    }
    let over: Vec<bool> = (0..w * h).map(|i| into[i] && way[i] < WAY).collect();
    // (the means near an edge are of both sides of it: what lies so near and has itself the colour of the sky beside it is sky up to that edge)
    let raw = |i: usize| { let q = i * 4; [p.bgra[q + 2], p.bgra[q + 1], p.bgra[q]].map(|v| v as f32 / 255.0) };
    let own: Vec<[f32; 4]> = (0..w * h).map(|i| if over[i] { let c = raw(i); [c[0], c[1], c[2], 1.0] } else { [0.0; 4] }).collect();
    let near = even(&own, w, h, 3);
    (0..w * h)
        .map(|i| {
            over[i] || into[i] && near[i][3] > 0.0 && {
                let (a, b) = (raw(i), [near[i][0], near[i][1], near[i][2]].map(|v| v / near[i][3]));
                (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) / (0.15 + 0.85 * light(&a).max(light(&b))) < SAME
            }
        })
        .collect()
}
/// Whether a part (places of `p`) is the sky of `sky` seen elsewhere, past what stands between them: inside both (a place from their edges), it has their
/// colour (as `SAME` where they meet, of the means) and is as smooth (`ROUGHER`, `GRAIN`).
pub fn alike(p: &Picture, sky: &[usize], part: &[usize]) -> bool {
    let (w, n) = (p.w as usize, (p.w * p.h) as usize);
    let c = |i: usize| { let q = i * 4; [p.bgra[q + 2], p.bgra[q + 1], p.bgra[q]].map(|v| v as f32 / 255.0) };
    let mut of = vec![0u8; n];
    sky.iter().for_each(|i| of[*i] = 1);
    part.iter().for_each(|i| of[*i] = 2);
    let look = |v: &[usize], k: u8| -> Option<([f32; 3], f32)> {
        let (mut m, mut r, mut t) = ([0f64; 3], 0f64, 0usize);
        for &i in v {
            let (x, y) = (i % w, i / w);
            if x == 0 || x + 1 == w || y == 0 || i + w >= n || [i - 1, i + 1, i - w, i + w].iter().any(|j| of[*j] != k) {
                continue;
            }
            let a = c(i);
            (0..3).for_each(|q| m[q] += a[q] as f64);
            r += [i + 1, i + w].iter().map(|j| { let b = c(*j); (0..3).map(|q| (a[q] - b[q]).abs()).fold(0.0, f32::max) }).sum::<f32>() as f64;
            t += 1
        }
        (t > 0).then(|| (m.map(|v| (v / t as f64) as f32), (r / t as f64) as f32))
    };
    let (Some((s, rs)), Some((q, rq))) = (look(sky, 1), look(part, 2)) else { return false };
    let light = |a: [f32; 3]| a[0].max(a[1]).max(a[2]);
    let step = (0..3).map(|k| (s[k] - q[k]).abs()).fold(0.0, f32::max) / (0.15 + 0.85 * light(s).max(light(q)));
    step < SAME && rq < ROUGHER * rs + GRAIN
}
/// The largest over a square of (2 r + 1).
fn widest(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let rows: Vec<f32> = (0..w * h).into_par_iter().map(|i| { let (x, y) = (i % w, i / w); (x.saturating_sub(r)..=(x + r).min(w - 1)).map(|u| v[y * w + u]).fold(0.0, f32::max) }).collect();
    (0..w * h).into_par_iter().map(|i| { let (x, y) = (i % w, i / w); (y.saturating_sub(r)..=(y + r).min(h - 1)).map(|q| rows[q * w + x]).fold(0.0, f32::max) }).collect()
}
/// The parts of what `is`, with what is thin in them (a line along a twig, a sliver beside a branch) apart from what is not: each meets the sky in its own way.
pub fn parts(w: usize, h: usize, is: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let n = w * h;
    let m: Vec<bool> = (0..n).map(|i| is(i)).collect();
    let all = |m: &[bool], i: usize, f: &dyn Fn(bool, bool) -> bool, start: bool| {
        let (x, y) = (i % w, i / w);
        let mut v = start;
        for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
            if ok { v = f(v, m[j]) }
        }
        v
    };
    let eroded: Vec<bool> = (0..n).map(|i| m[i] && all(&m, i, &|a, b| a && b, true)).collect();
    let core: Vec<bool> = (0..n).map(|i| m[i] && (eroded[i] || all(&eroded, i, &|a, b| a || b, false))).collect();
    let mut v = super::photo::pieces(w, h, |i| core[i]);
    v.extend(super::photo::pieces(w, h, |i| m[i] && !core[i]));
    v
}
