//! Where the scenes of a flat file change (media-scene-detect): hard cuts by what moving does not explain of the difference between two pictures, and dissolves
//! by what two pictures that are laid over each other look like. Light that goes on and off, a camera that turns and things that pass by are no cuts.
use std::collections::BTreeSet;

/// Size of the pictures that it looks at.
pub const W: usize = 64;
pub const H: usize = 36;
pub type Frame = Vec<[f32; 4]>;
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The first picture of the next scene; of a dissolve the middle of it.
    pub frame: usize,
    /// How sure: 1 is just enough.
    pub score: f32,
    /// Of a dissolve: first and last frame of the mixture.
    pub span: Option<(usize, usize)>,
}
fn luma(p: &[f32; 4]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}
struct Plane {
    y: Vec<f32>,
    cb: Vec<f32>,
    cr: Vec<f32>,
    hist: [f32; 48],
    var: f32,
}
fn plane(f: &Frame) -> Plane {
    let y: Vec<f32> = f.iter().map(luma).collect();
    let n = y.len() as f32;
    let cb = f.iter().zip(&y).map(|(p, l)| p[2] - l).collect();
    let cr = f.iter().zip(&y).map(|(p, l)| p[0] - l).collect();
    let mut hist = [0f32; 48];
    for p in f {
        for c in 0..3 {
            // each value belongs to the two nearest steps, so that a little light more is a little difference
            let x = (p[c].clamp(0.0, 1.0) * 15.0).min(14.999);
            let k = x as usize;
            hist[c * 16 + k] += (1.0 - x.fract()) / n;
            hist[c * 16 + k + 1] += x.fract() / n;
        }
    }
    let m = y.iter().sum::<f32>() / n;
    let var = y.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / n;
    Plane { y, cb, cr, hist, var }
}
const BX: usize = 8;
const BY: usize = 6;
/// How far apart two pictures are when every block is looked for where it may have moved to.
fn apart(a: &Plane, b: &Plane) -> f32 {
    let (mut sum, mut chroma, mut n) = (0f32, 0f32, 0f32);
    for by in 0..H / BY {
        for bx in 0..W / BX {
            let (x0, y0) = (bx * BX, by * BY);
            let mut best = (f32::MAX, 0i32, 0i32);
            for (dx, dy) in SEARCH.iter() {
                let (x, y) = (x0 as i32 + dx, y0 as i32 + dy);
                if x < 0 || y < 0 || x as usize + BX > W || y as usize + BY > H {
                    continue;
                }
                let mut s = 0f32;
                for r in 0..BY {
                    let (p, q) = ((y0 + r) * W + x0, (y as usize + r) * W + x as usize);
                    for c in 0..BX {
                        s += (b.y[p + c] - a.y[q + c]).abs()
                    }
                    if s > best.0 {
                        break;
                    }
                }
                if s < best.0 {
                    best = (s, *dx, *dy)
                }
            }
            let mut ch = 0f32;
            for r in 0..BY {
                for c in 0..BX {
                    let (p, q) = ((y0 + r) * W + x0 + c, ((y0 + r) as i32 + best.2) as usize * W + (x0 as i32 + best.1) as usize + c);
                    ch += (b.cb[p] - a.cb[q]).abs() + (b.cr[p] - a.cr[q]).abs()
                }
            }
            sum += best.0;
            chroma += ch;
            n += (BX * BY) as f32
        }
    }
    let dh: f32 = a.hist.iter().zip(&b.hist).map(|(x, y)| (x - y).abs()).sum::<f32>() / 6.0;
    sum / n + 0.5 * chroma / n + 0.35 * dh
}
/// Moves that are tried, the nearest first (the first of equals is kept).
const SEARCH: [(i32, i32); 91] = {
    let mut out = [(0, 0); 91];
    let mut k = 0;
    let mut d = 0;
    while d <= 9 {
        let mut y = -3;
        while y <= 3 {
            let mut x = -6;
            while x <= 6 {
                let (ax, ay) = (if x < 0 { -x } else { x }, if y < 0 { -y } else { y });
                if ax + ay == d {
                    out[k] = (x, y);
                    k += 1;
                }
                x += 1;
            }
            y += 1;
        }
        d += 1;
    }
    out
};
/// What differs where nothing is looked for elsewhere.
fn plain(a: &Plane, b: &Plane) -> f32 {
    let n = a.y.len() as f32;
    let mut s = 0f32;
    for i in 0..a.y.len() {
        s += (a.y[i] - b.y[i]).abs() + 0.5 * ((a.cb[i] - b.cb[i]).abs() + (a.cr[i] - b.cr[i]).abs())
    }
    s / n
}
/// What is left of a picture when it is said to be a mixture of two others.
fn unmixed(a: &Plane, b: &Plane, x: &Plane, k: f32) -> f32 {
    let n = a.y.len() as f32;
    let mut s = 0f32;
    for i in 0..a.y.len() {
        let mix = |u: &Vec<f32>, v: &Vec<f32>| u[i] * (1.0 - k) + v[i] * k;
        s += (x.y[i] - mix(&a.y, &b.y)).abs() + 0.5 * ((x.cb[i] - mix(&a.cb, &b.cb)).abs() + (x.cr[i] - mix(&a.cr, &b.cr)).abs())
    }
    s / n
}
fn hist_apart(a: &Plane, b: &Plane) -> f32 {
    a.hist.iter().zip(&b.hist).map(|(x, y)| (x - y).abs()).sum::<f32>() / 6.0
}
/// How alike two pictures are in structure, whatever their light: the correlation of their luminance.
fn alike(a: &Plane, b: &Plane) -> f32 {
    let n = a.y.len() as f32;
    let (ma, mb) = (a.y.iter().sum::<f32>() / n, b.y.iter().sum::<f32>() / n);
    let c: f32 = a.y.iter().zip(&b.y).map(|(x, y)| (x - ma) * (y - mb)).sum::<f32>() / n;
    c / (a.var * b.var).sqrt().max(1e-6)
}
/// Every change of scene. `sensitivity` 0 (strict) .. 1.
pub fn find(frames: &[Frame], sensitivity: f32) -> Vec<Found> {
    let p: Vec<Plane> = frames.iter().map(plane).collect();
    let d: Vec<f32> = p.windows(2).map(|w| apart(&w[0], &w[1])).collect();
    let s = sensitivity.clamp(0.0, 1.0);
    let k = 6.0 - 4.0 * s;
    let floor = 0.10 - 0.08 * s;
    let mut out: Vec<Found> = vec![];
    let mut lit: BTreeSet<usize> = Default::default();
    for i in 0..d.len() {
        let (a, b) = (i.saturating_sub(8), (i + 9).min(d.len()));
        // (the two largest of those around it may be cuts as well: what is usual here is the middle one)
        let mut near: Vec<f32> = (a..b).filter(|j| *j != i).map(|j| d[j]).collect();
        near.sort_by(f32::total_cmp);
        let usual = near.get(near.len() / 2).copied().unwrap_or(0.0);
        let is_max = (i.saturating_sub(2)..(i + 3).min(d.len())).all(|j| d[j] <= d[i]);
        if is_max && d[i] > floor && d[i] > k * usual.max(0.004) {
            // a flash returns to the same picture a few frames later: behind it, or before its end
            let after = (2..=5).find(|x| i + x < p.len() && apart(&p[i], &p[i + x]) < d[i] * 0.35).map(|x| i + 1..i + x);
            let before = (2..=5).find(|x| i + 1 >= *x && apart(&p[i + 1 - x], &p[i + 1]) < d[i] * 0.35).map(|x| i + 2 - x..i + 1);
            let flash = after.is_some() || before.is_some();
            for r in [after, before].into_iter().flatten() {
                lit.extend(r)
            }
            if !flash {
                out.push(Found { frame: i + 1, score: d[i] / (k * usual.max(0.004)), span: None })
            }
        }
    }
    dissolves(&p, &d, &lit, s, &mut out);
    out.sort_by_key(|x| x.frame);
    out
}
fn dissolves(p: &[Plane], d: &[f32], lit: &BTreeSet<usize>, s: f32, out: &mut Vec<Found>) {
    const STEP: usize = 4;
    let cuts: Vec<usize> = out.iter().map(|c| c.frame).collect();
    let floor = 0.12 - 0.06 * s;
    let excess = 1.75 - 0.9 * s;
    // what moving does not explain of four frames
    let e: Vec<f32> = (0..p.len().saturating_sub(STEP)).map(|i| if cuts.iter().any(|c| *c > i && *c <= i + STEP) || lit.contains(&i) || lit.contains(&(i + STEP)) { f32::NAN } else { apart(&p[i], &p[i + STEP]) }).collect();
    let mut spans: Vec<(f32, usize, usize)> = vec![];
    for len in [8usize, 10, 12, 14, 17, 20, 24, 28, 33, 40, 48, 56] {
        for a in 0..p.len().saturating_sub(len) {
            let b = a + len;
            if cuts.iter().any(|c| *c > a && *c <= b) {
                continue;
            }
            let base = plain(&p[a], &p[b]);
            if base < floor {
                continue;
            }
            // a mixture goes on evenly: light that goes on and off is none
            if lit.contains(&a) || lit.contains(&b) {
                continue;
            }
            let mut sm: Vec<f32> = (a..b).filter(|i| !lit.contains(i) && !lit.contains(&(i + 1))).map(|i| d[i]).collect();
            sm.sort_by(f32::total_cmp);
            if sm.len() < 4 || sm[sm.len() - 1] > 2.2 * sm[sm.len() / 2] + 0.012 {
                continue;
            }
            let mut r5: Vec<f32> = (1..6).map(|q| a + len * q / 6).filter(|f| !lit.contains(f)).map(|f| unmixed(&p[a], &p[b], &p[f], (f - a) as f32 / len as f32) / base).collect();
            r5.sort_by(f32::total_cmp);
            if r5.len() < 3 {
                continue;
            }
            let rest = r5[r5.len() / 2];
            // two pictures that are laid over each other have less contrast than either of them has
            let mut v3: Vec<f32> = [a + len / 2 - 1, a + len / 2, a + len / 2 + 1].iter().map(|i| p[*i].var).collect();
            v3.sort_by(f32::total_cmp);
            let dip = v3[1] / (0.5 * (p[a].var + p[b].var)).max(1e-6);
            if dip > 0.85 || rest > 1.0 - 0.5 * dip {
                continue;
            }
            let mid = |v: &mut Vec<f32>| -> Option<f32> {
                v.retain(|x| x.is_finite());
                v.sort_by(f32::total_cmp);
                v.get(v.len() / 2).copied()
            };
            let inside = mid(&mut e[a..b - STEP + 1].to_vec());
            let (c0, c1) = (cuts.iter().rev().find(|c| **c <= a).copied().unwrap_or(0), cuts.iter().find(|c| **c > b).copied().unwrap_or(p.len()));
            let before = mid(&mut e[c0.max(a.saturating_sub(16))..a.saturating_sub(STEP).max(c0.max(a.saturating_sub(16)))].to_vec());
            let after = mid(&mut e[b.min(e.len())..(b + 16).min(c1.saturating_sub(STEP)).min(e.len()).max(b.min(e.len()))].to_vec());
            let Some(inside) = inside else { continue };
            let usual = match (before, after) {
                (Some(x), Some(y)) => 0.5 * (x + y),
                (Some(x), None) | (None, Some(x)) => x,
                _ => continue,
            };
            if inside < usual * excess + 0.004 {
                continue;
            }
            if alike(&p[a], &p[b]) > 0.85 && hist_apart(&p[a], &p[b]) < 0.4 {
                continue;
            }
            spans.push((rest * usual / inside, a, b))
        }
    }
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut taken: Vec<(usize, usize)> = vec![];
    for (rest, a, b) in spans {
        if taken.iter().any(|t| a < t.1 + 4 && t.0 < b + 4) {
            continue;
        }
        taken.push((a, b));
        out.push(Found { frame: (a + b) / 2, score: (1.0 / rest.max(0.05)).min(20.0), span: Some((a, b)) })
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    struct R(u64);
    impl R {
        fn n(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
        fn f(&mut self) -> f32 { (self.n() % 1_000_000) as f32 / 1e6 }
        fn r(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.f() }
    }
    #[derive(Clone)]
    struct Scene { c: [f32; 3], g: [f32; 3], waves: Vec<[f32; 7]>, v: [f32; 2], zoom: f32, obj: [f32; 7], flick: f32, flash: i32 }
    fn scene(r: &mut R, like: Option<&Scene>) -> Scene {
        let mut waves = vec![];
        for _ in 0..6 { waves.push([r.r(-0.35, 0.35), r.r(-0.35, 0.35), r.r(0.0, 6.28), r.r(0.03, 0.14), r.f() * 0.8 + 0.2, r.f() * 0.8 + 0.2, r.f() * 0.8 + 0.2]) }
        let c = match like { Some(l) => l.c, None => [r.r(0.15, 0.7), r.r(0.15, 0.7), r.r(0.15, 0.7)] };
        Scene { c, g: [r.r(-0.2, 0.2), r.r(-0.2, 0.2), r.r(-0.2, 0.2)], waves, v: [r.r(-1.2, 1.2), r.r(-0.4, 0.4)], zoom: r.r(-0.004, 0.004),
            obj: [r.r(5.0, 59.0), r.r(5.0, 31.0), r.r(-1.0, 1.0), r.r(-0.4, 0.4), r.r(3.0, 9.0), r.r(0.0, 1.0), r.r(0.0, 1.0)], flick: if r.f() < 0.1 { 0.06 } else { 0.0 }, flash: if r.f() < 0.1 { 9 } else { -1 } }
    }
    fn draw(s: &Scene, t: i32, r: &mut R) -> Frame {
        let mut f = Vec::with_capacity(W * H);
        let z = 1.0 + s.zoom * t as f32;
        let light = 1.0 + s.flick * (t as f32 * 1.1).sin();
        for y in 0..H { for x in 0..W {
            let (u, v) = ((x as f32 - 32.0) * z + s.v[0] * t as f32, (y as f32 - 18.0) * z + s.v[1] * t as f32);
            let mut p = [s.c[0] + s.g[0] * (x as f32 / 64.0 - 0.5), s.c[1] + s.g[1] * (x as f32 / 64.0 - 0.5), s.c[2] + s.g[2] * (y as f32 / 36.0 - 0.5)];
            for w in &s.waves { let k = (w[0] * u + w[1] * v + w[2]).sin() * w[3]; for c in 0..3 { p[c] += k * w[4 + c] } }
            let (ox, oy) = (s.obj[0] + s.obj[2] * t as f32 - x as f32, s.obj[1] + s.obj[3] * t as f32 - y as f32);
            if ox * ox + oy * oy < s.obj[4] * s.obj[4] { p = [s.obj[5], s.obj[6], 0.5] }
            let fl = if s.flash >= 0 && (t - s.flash).abs() <= 1 { 0.5 } else { 0.0 };
            let q = p.map(|v| ((v * light + fl) + r.r(-0.012, 0.012)).clamp(0.0, 1.0));
            f.push([q[0], q[1], q[2], 1.0])
        } }
        f
    }
    /// (pictures, where scenes change: from, to, whether it is a dissolve)
    fn reel(seed: u64, scenes: usize, dissolves: usize) -> (Vec<Frame>, Vec<(usize, usize, bool)>) {
        let mut r = R(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut at: Vec<usize> = (1..scenes).collect();
        for i in (1..at.len()).rev() {
            let j = (r.n() as usize) % (i + 1);
            at.swap(i, j)
        }
        let mixed = at[..dissolves].to_vec();
        let (mut frames, mut truth) = (vec![], vec![]);
        let (mut s, mut t) = (scene(&mut r, None), 0);
        for i in 0..scenes {
            for _ in 0..r.r(16.0, 46.0) as i32 {
                frames.push(draw(&s, t, &mut r));
                t += 1
            }
            if i + 1 == scenes {
                break;
            }
            let near = r.f() < 0.15;
            let next = scene(&mut r, if near { Some(&s) } else { None });
            let mut nt = 0;
            let a = frames.len();
            if mixed.contains(&(i + 1)) {
                let l = r.r(8.0, 36.0) as i32;
                for k in 1..=l {
                    let (x, y) = (draw(&s, t, &mut r), draw(&next, nt, &mut r));
                    let m = k as f32 / (l + 1) as f32;
                    frames.push(x.iter().zip(&y).map(|(p, q)| std::array::from_fn(|c| p[c] * (1.0 - m) + q[c] * m)).collect());
                    t += 1;
                    nt += 1
                }
            }
            truth.push((a, frames.len(), mixed.contains(&(i + 1))));
            (s, t) = (next, nt)
        }
        (frames, truth)
    }
    /// (recall, precision, dissolves that were found)
    fn score(found: &[Found], truth: &[(usize, usize, bool)]) -> (f32, f32, usize) {
        let mut used = vec![false; truth.len()];
        for f in found {
            let hit = truth.iter().position(|x| match (x.2, f.span) {
                (false, None) => f.frame.abs_diff(x.0) <= 1,
                (true, Some((a, b))) => a < x.1 + 3 && x.0 < b + 3,
                _ => false,
            });
            if let Some(i) = hit {
                used[i] = true
            }
        }
        let hits = used.iter().filter(|u| **u).count() as f32;
        (hits / truth.len() as f32, hits / found.len().max(1) as f32, truth.iter().zip(&used).filter(|(t, u)| t.2 && **u).count())
    }
    /// The reel of the definition, of seeds that nothing was tuned on: scenes whose camera turns and zooms, with noise, flashes, light that flickers, things
    /// that pass by, and neighbours of one palette: 200 cuts and 20 dissolves.
    #[test]
    fn a_reel_of_two_hundred_cuts_and_twenty_dissolves() {
        for seed in [31, 36, 40] {
            let (frames, truth) = reel(seed, 221, 20);
            assert_eq!((truth.len(), truth.iter().filter(|t| t.2).count()), (220, 20));
            let found = find(&frames, 0.5);
            let (recall, precision, dissolves) = score(&found, &truth);
            assert!(recall >= 0.98 && precision >= 0.97 && dissolves >= 17, "seed {seed}: recall {recall}, precision {precision}, {dissolves} of 20 dissolves");
        }
    }
    /// A camera that turns, an object that passes, flashes and light that flickers are no cuts, without one scene that changes.
    #[test]
    fn what_moves_and_flashes_is_no_cut() {
        let mut r = R(7);
        let mut all = vec![];
        for k in 0..12 {
            let mut s = scene(&mut r, None);
            s.v = [if k % 2 == 0 { 2.5 } else { -2.0 }, 0.6];
            (s.flick, s.flash) = (0.06, 20 + k);
            let f: Vec<Frame> = (0..80).map(|t| draw(&s, t, &mut r)).collect();
            all.extend(find(&f, 0.5));
        }
        assert!(all.len() <= 1, "{all:?}");
    }
    /// The threshold: a difference that a middle sensitivity lets pass is found by a high one, and not by a low one.
    #[test]
    fn the_threshold_is_adjustable() {
        let flat = |v: f32| -> Frame { (0..W * H).map(|k| [v + (k % 7) as f32 * 0.01, v * 0.9, v * 0.8, 1.0]).collect() };
        let f: Vec<Frame> = (0..60).map(|i| if i < 30 { flat(0.40) } else { flat(0.412) }).collect();
        assert_eq!((find(&f, 1.0).len(), find(&f, 0.0).len()), (1, 0));
        assert_eq!(find(&f, 1.0)[0].frame, 30);
    }
}
