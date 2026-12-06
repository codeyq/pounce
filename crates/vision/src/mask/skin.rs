//! What of somebody is skin: the colours of their cheeks and nose are known, and so are those at the rim of their head and of what they wear; which of the rest goes with
//! which is the smallest cut through the picture (Rother, Kolmogorov, Blake, "GrabCut", SIGGRAPH 2004), so that a forehead ends where the hair begins and not where a
//! forehead usually ends.
use super::Mask;
use super::parts::{P, smooth};
use crate::frames::Picture;
use crate::heal::cut::Cut;
use rayon::prelude::*;

/// A place: two of its colour, its light, and how rough it is (hair is streaked, skin is not).
pub(crate) type Look = [f32; 4];
const N: usize = 4;
/// What the light and the roughness count for against colour, and the least spread of each.
const SPREAD: Look = [0.010, 0.010, 0.10, 0.22];

/// Looks of something: a few of them, each with its spread and its share.
pub(crate) struct Looks {
    v: Vec<(Look, Look, f32)>,
    /// It shines: what is lighter of the same colour belongs to it.
    shines: bool,
}
impl Looks {
    pub(crate) fn of(v: &[Look]) -> Looks {
        // (the darkest, the lightest and those between begin)
        let mut by: Vec<&Look> = v.iter().collect();
        by.sort_by(|a, b| a[2].total_cmp(&b[2]));
        let k = (v.len() / 12).clamp(1, 5);
        let mut mid: Vec<Look> = (0..k).map(|i| *by[(2 * i + 1) * by.len() / (2 * k)]).collect();
        let near = |mid: &[Look], c: &Look| (0..mid.len()).min_by(|a, b| { let d = |i: usize| (0..N).map(|n| ((c[n] - mid[i][n]) / SPREAD[n]).powi(2)).sum::<f32>(); d(*a).total_cmp(&d(*b)) }).unwrap_or(0);
        let mut own: Vec<usize> = vec![0; v.len()];
        for _ in 0..6 {
            v.iter().zip(&mut own).for_each(|(c, o)| *o = near(&mid, c));
            for (i, m) in mid.iter_mut().enumerate() {
                let n = own.iter().filter(|o| **o == i).count() as f32;
                if n > 0.0 {
                    *m = std::array::from_fn(|k| v.iter().zip(&own).filter(|x| *x.1 == i).map(|x| x.0[k]).sum::<f32>() / n)
                }
            }
        }
        let all = v.len() as f32;
        let v = mid
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let n = own.iter().filter(|o| **o == i).count() as f32;
                let s = std::array::from_fn(|k| (v.iter().zip(&own).filter(|x| *x.1 == i).map(|x| (x.0[k] - m[k]).powi(2)).sum::<f32>() / n.max(1.0)).sqrt().hypot(SPREAD[k]));
                (n > 0.0).then_some((*m, s, n / all))
            })
            .collect();
        Looks { v, shines: false }
    }
    fn of_skin(v: &[Look]) -> Looks {
        Looks { shines: true, ..Looks::of(v) }
    }
    /// How far its colour is from all of them, whatever its light.
    fn tint(&self, c: &Look) -> f32 {
        self.v.iter().map(|(m, s, _)| ((c[0] - m[0]) / s[0]).hypot((c[1] - m[1]) / s[1])).fold(f32::MAX, f32::min)
    }
    /// How unlike a place is to all of them.
    pub(crate) fn off(&self, c: &Look) -> f32 {
        let far = |m: &Look, s: &Look, k: usize| (c[k] - m[k]) / if self.shines && k == 2 && c[k] > m[k] { s[k] * 3.0 } else { s[k] };
        self.v.iter().map(|(m, s, w)| (0..N).map(|k| 0.5 * far(m, s, k).powi(2) + (s[k] / SPREAD[k]).ln()).sum::<f32>() - w.ln()).fold(f32::MAX, f32::min)
    }
}
/// What is known of a place of somebody before it is looked at.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Known {
    Skin,
    /// The rim of the head: hair, if there is any, or a hat.
    Head,
    Worn,
    /// Beside the face, where ears are: in their own shade, and skin rather than hair.
    Ear,
    /// Above the face and beside it, where hair is if there is any: no shade of the face goes on into it; what it is, its colour says.
    Crown,
    /// Nobody knows: of the head, or below it.
    Above,
    Below,
}
/// How far colours may be from those of skin, in their spreads, whatever the light.
const TINT: f32 = 4.5;
/// The same of a hand, all of it together.
const HAND: f32 = 2.2;
/// Skin of somebody in a part of a picture, 0 to 1 at every pixel. `there`: where they are.
/// `rest`: it is of the face, and no skin (eyes, brows, lips): it goes with the skin around it and says nothing of its colour. `unit`: pixels between the eyes.
pub(super) fn skin(p: &Picture, there: &Mask, unit: f32, known: &(dyn Fn(P) -> Known + Sync), rest: &(dyn Fn(P) -> bool + Sync)) -> Vec<f32> {
    let (pw, ph) = (p.w as usize, p.h as usize);
    // so fine that an ear is a few places wide, and not more of them than are parted soon
    let k = (unit / 28.0).max(((pw * ph) as f32 / 60_000.0).sqrt()).max(1.0);
    let (w, h) = ((pw as f32 / k).ceil() as usize, (ph as f32 / k).ceil() as usize);
    let at = |i: usize| [((i % w) as f32 + 0.5) * k, ((i / w) as f32 + 0.5) * k];
    let px = |x: usize, y: usize| { let o = (y.min(ph - 1) * pw + x.min(pw - 1)) * 4; [p.bgra[o + 2], p.bgra[o + 1], p.bgra[o]].map(|v| v as f32 / 255.0) };
    let cells: Vec<(Look, f32, [f32; 3])> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x0, y0) = (((i % w) as f32 * k) as usize, ((i / w) as f32 * k) as usize);
            let n = k.ceil() as usize;
            let (mut c, mut l, mut l2, mut a) = ([0f32; 3], 0f32, 0f32, 0f32);
            for y in y0..y0 + n {
                for x in x0..x0 + n {
                    let v = px(x, y);
                    let y1 = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
                    (0..3).for_each(|k| c[k] += v[k]);
                    l += y1;
                    l2 += y1 * y1;
                    a += there.v[y.min(ph - 1) * pw + x.min(pw - 1)] as f32 / 255.0
                }
            }
            let m = (n * n) as f32;
            let (c, l, l2) = (c.map(|v| v / m), l / m, l2 / m);
            let s = (c[0] + c[1] + c[2]).max(0.05);
            let rough = (l2 - l * l).max(0.0).sqrt() / (l + 0.04);
            ([c[0] / s, c[2] / s, (l + 0.03).ln(), (rough + 0.01).ln() * (n > 2) as u8 as f32], a / m, c)
        })
        .collect();
    let on: Vec<bool> = cells.iter().map(|c| c.1 > 0.5).collect();
    let mut no = vec![u32::MAX; w * h];
    let list: Vec<usize> = (0..w * h).filter(|i| on[*i]).collect();
    list.iter().enumerate().for_each(|(n, i)| no[*i] = n as u32);
    let says: Vec<(Known, bool)> = list.par_iter().map(|i| (known(at(*i)), rest(at(*i)))).collect();
    let of = |n: usize| &cells[list[n]].0;
    let sure: Vec<Look> = (0..list.len()).filter(|n| says[*n] == (Known::Skin, false)).map(|n| *of(n)).collect();
    if sure.len() < 12 {
        return vec![0.0; pw * ph];
    }
    let first = Looks::of_skin(&sure);
    // what they are not is asked again: the rim of a bald head is skin
    let usual = { let mut v: Vec<f32> = sure.iter().map(|c| first.off(c)).collect(); v.sort_by(f32::total_cmp); v[v.len() * 9 / 10] };
    let seeds = |k: Known| (0..list.len()).filter(|n| says[*n].0 == k && first.off(of(*n)) > usual + 2.5).map(|n| *of(n)).collect::<Vec<Look>>();
    let (head, worn) = (seeds(Known::Head), seeds(Known::Worn));
    let others = |a: &[Look], b: &[Look]| -> Vec<Looks> { [a, b].into_iter().filter(|v| v.len() >= 8).map(Looks::of).collect() };
    let mut not = others(&head, &worn);
    let near: Vec<[u32; 4]> = list.iter().map(|i| { let (x, y) = (i % w, i / w); [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i - 1), (y + 1 < h).then_some(i + w), (y > 0).then(|| i - w)].map(|n| n.map_or(u32::MAX, |n| no[n])) }).collect();
    let mut is: Vec<bool>;
    if not.is_empty() {
        is = (0..list.len()).map(|n| says[n].1 || first.off(of(n)) < usual + 6.0).collect()
    } else {
        let mut own = Looks::of_skin(&sure);
        let step = |a: usize, b: usize| (0..3).map(|c| (cells[a].2[c] - cells[b].2[c]).powi(2)).sum::<f32>();
        let pairs = || (0..list.len()).flat_map(|n| [0usize, 2].map(|d| (n, d))).filter(|(n, d)| near[*n][*d] != u32::MAX);
        let (mut sum, mut count) = (0.0, 0.0);
        pairs().for_each(|(n, d)| { sum += step(list[n], list[near[n][d] as usize]); count += 1.0 });
        let beta = 0.5 / (sum / f32::max(count, 1.0)).max(1e-6);
        is = vec![false; list.len()];
        for turn in 0..5 {
            let mut c = Cut::new(near.clone());
            for n in 0..list.len() {
                // (above 0: it is rather none)
                let off = |l: &[Looks]| l.iter().map(|l| l.off(of(n))).fold(f32::MAX, f32::min);
                let v = match says[n] {
                    (_, true) | (Known::Skin, _) => -60.0,
                    (Known::Head, _) if first.off(of(n)) > usual + 2.5 => 60.0,
                    // (what has none of the colours of skin is none, whatever else it is like)
                    _ if first.tint(of(n)) > TINT => 8.0,
                    _ => (own.off(of(n)) - off(&not)).clamp(-8.0, 8.0) - if says[n].0 == Known::Ear { 3.5 } else { 0.0 },
                };
                c.cost(n, v)
            }
            pairs().for_each(|(n, d)| {
                let e = 1.0 + 9.0 * (-beta * step(list[n], list[near[n][d] as usize])).exp();
                c.pair(n, d, e, e)
            });
            let now = c.solve();
            let same = now == is;
            is = now;
            if same || turn == 4 {
                break;
            }
            // (what it is now thought to be, as far as it is not too far from what was sure)
            let part = |f: &dyn Fn(usize) -> bool| (0..list.len()).filter(|n| !says[*n].1 && f(*n)).map(|n| *of(n)).collect::<Vec<_>>();
            let low = |n: usize| matches!(says[n].0, Known::Worn | Known::Below);
            let skin = part(&|n| is[n] && first.off(of(n)) < usual + 8.0);
            let more = others(&part(&|n| !is[n] && !low(n)), &part(&|n| !is[n] && low(n)));
            if skin.len() < 12 || more.is_empty() {
                break;
            }
            (own, not) = (Looks::of_skin(&skin), more)
        }
    }
    // skin goes on where its light changes by little at a time: the cheek in the shade, whose light is of another colour (a blue window, a green shirt beside it),
    // hangs together with the one in the light by a soft slope; hair, clothes and what is behind begin at an edge, are rough, or darker than any shade of a face
    {
        let rough = |n: usize| of(n)[3];
        let sure: Vec<usize> = (0..list.len()).filter(|n| says[*n] == (Known::Skin, false)).collect();
        let quantile = |mut v: Vec<f32>, q: usize| { v.sort_by(f32::total_cmp); v.get(v.len() * q / 10).copied() };
        let smooth_skin = quantile(sure.iter().map(|n| rough(*n)).collect(), 9).unwrap_or(f32::MAX);
        let darkest = quantile(sure.iter().map(|n| of(*n)[2]).collect(), 0).unwrap_or(0.0);
        let light = |a: usize| 0.2126 * cells[a].2[0] + 0.7152 * cells[a].2[1] + 0.0722 * cells[a].2[2];
        // (as a share of the light there: a step in the dark is no smaller than the same in the light)
        let step = |a: usize, b: usize| (0..3).map(|c| (cells[a].2[c] - cells[b].2[c]).powi(2)).sum::<f32>().sqrt() / (0.5 * (light(a) + light(b)) + 0.04);
        // (and its colour: a shade turns it slowly, where grey or brown hair begins it turns at once)
        let hue = |a: usize, b: usize| (of(a)[0] - of(b)[0]).hypot(of(a)[1] - of(b)[1]);
        let inside: Vec<(usize, usize)> = (0..list.len()).filter(|n| is[*n]).flat_map(|n| [0usize, 2].map(|d| (n, d))).filter(|(n, d)| near[*n][*d] != u32::MAX && is[near[*n][*d] as usize]).map(|(n, d)| (n, near[n][d] as usize)).collect();
        let soft = quantile(inside.iter().map(|(a, b)| step(list[*a], list[*b])).collect(), 7).unwrap_or(0.0).max(0.01) * 1.5;
        let soft_hue = quantile(inside.iter().map(|(a, b)| hue(*a, *b)).collect(), 7).unwrap_or(0.0).max(0.002) * 1.5;
        // (where clothes are sure to be, a neck may still go on in the shade: as little of another colour as below the chin)
        let may = |n: usize| {
            let far = if matches!(says[n].0, Known::Below | Known::Worn) { TINT * 0.8 } else { TINT * 2.0 };
            !says[n].1 && !matches!(says[n].0, Known::Head | Known::Crown) && rough(n) <= smooth_skin + 0.15 && first.tint(of(n)) < far && of(n)[2] > darkest - 0.8
        };
        let mut todo: Vec<usize> = (0..list.len()).filter(|n| is[*n]).collect();
        while let Some(n) = todo.pop() {
            for q in near[n].iter().filter(|q| **q != u32::MAX).map(|q| *q as usize) {
                if !is[q] && may(q) && step(list[n], list[q]) < soft && hue(n, q) < soft_hue {
                    is[q] = true;
                    todo.push(q)
                }
            }
        }
    }
    // what hangs together
    let pieces = |is: &[bool], want: bool| -> Vec<Vec<usize>> {
        let (mut seen, mut out) = (vec![false; list.len()], vec![]);
        for i in 0..list.len() {
            if seen[i] || is[i] != want {
                continue;
            }
            seen[i] = true;
            let (mut todo, mut all) = (vec![i], vec![]);
            while let Some(n) = todo.pop() {
                all.push(n);
                for q in near[n].iter().filter(|q| **q != u32::MAX).map(|q| *q as usize) {
                    if is[q] == want && !seen[q] {
                        seen[q] = true;
                        todo.push(q)
                    }
                }
            }
            out.push(all)
        }
        out
    };
    let size = |v: &[usize]| v.len() as f32 * k * k / (unit * unit);
    // a small dark place in the skin of a head is a shade of it: the inside of an ear
    for v in pieces(&is, false) {
        if size(&v) < 0.15 && v.iter().all(|n| matches!(says[*n].0, Known::Ear | Known::Above | Known::Skin)) {
            v.iter().for_each(|n| is[*n] = true)
        }
    }
    // what hangs together with none of the face is a hand or an arm, or something of their colour: a patch, a visor
    for v in pieces(&is, true).into_iter().filter(|v| !v.iter().any(|n| says[*n].0 == Known::Skin)) {
        let tint = v.iter().map(|n| first.tint(of(*n))).sum::<f32>() / v.len() as f32;
        // (a finger is small, and so are the stripes of a flag: those have to be nearer)
        if size(&v) < 0.04 || tint > if size(&v) < 0.35 { HAND * 0.55 } else { HAND } {
            v.iter().for_each(|n| is[*n] = false)
        }
    }
    // ---- at every pixel: between the two, by the colours that both have right there
    let label = |i: usize| (no[i] != u32::MAX).then(|| is[no[i] as usize]);
    let mean = |want: bool| -> Vec<([f32; 3], f32)> {
        const R: i32 = 4;
        let one = |v: &[([f32; 3], f32)], across: bool| -> Vec<([f32; 3], f32)> {
            (0..w * h)
                .into_par_iter()
                .map(|i| {
                    let (x, y) = ((i % w) as i32, (i / w) as i32);
                    let (mut c, mut n) = ([0f32; 3], 0f32);
                    for r in -R..=R {
                        let (u, q) = if across { (x + r, y) } else { (x, y + r) };
                        if u >= 0 && q >= 0 && u < w as i32 && q < h as i32 {
                            let o = &v[q as usize * w + u as usize];
                            let k = 1.0 - r.abs() as f32 / (R + 1) as f32;
                            (0..3).for_each(|j| c[j] += o.0[j] * k);
                            n += o.1 * k
                        }
                    }
                    (c, n)
                })
                .collect()
        };
        let v: Vec<([f32; 3], f32)> = (0..w * h).map(|i| if label(i) == Some(want) && !(want && says[no[i] as usize].1) { (cells[i].2, 1.0) } else { ([0.0; 3], 0.0) }).collect();
        one(&one(&v, true), false)
    };
    let (skin, none) = (mean(true), mean(false));
    // (where hair and skin look the same the edge is told by the cut alone, in steps: there it is soft)
    let soft: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (mut l, mut m) = (0.0, 0.0);
            for b in -3..=3i32 {
                for a in -3..=3i32 {
                    let (x, y) = ((i % w) as i32 + a, (i / w) as i32 + b);
                    if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && let Some(t) = label(y as usize * w + x as usize) {
                        let g = (-((a * a + b * b) as f32) / 4.5).exp();
                        l += g * t as u8 as f32;
                        m += g
                    }
                }
            }
            if m > 0.0 { l / m } else { 0.0 }
        })
        .collect();
    (0..pw * ph)
        .into_par_iter()
        .map(|i| {
            let a = there.v[i] as f32 / 255.0;
            if a <= 0.02 {
                return 0.0;
            }
            let (x, y) = ((i % pw) as f32 / k, (i / pw) as f32 / k);
            let j = (y as usize).min(h - 1) * w + (x as usize).min(w - 1);
            let (s, n) = (&skin[j], &none[j]);
            // (as far as anybody is there: between places by how near they are)
            let (u, v) = (x - 0.5, y - 0.5);
            let (mut l, mut m, mut e2) = (0.0, 0.0, 0.0);
            for (b, c) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (e, f) = (u.floor() + b as f32, v.floor() + c as f32);
                if e >= 0.0 && f >= 0.0 && (e as usize) < w && (f as usize) < h && let Some(t) = label(f as usize * w + e as usize) {
                    let g = (1.0 - (u - e).abs()) * (1.0 - (v - f).abs());
                    l += g * t as u8 as f32;
                    e2 += g * soft[f as usize * w + e as usize];
                    m += g
                }
            }
            let (l, wide) = if m > 0.0 { (l / m, e2 / m) } else { let t = (s.1 > n.1) as u8 as f32; (t, t) };
            if s.1 < 0.05 || n.1 < 0.05 {
                return a * l;
            }
            let (s, n) = (s.0.map(|v| v / s.1), n.0.map(|v| v / n.1));
            let c = px(i % pw, i / pw);
            let d: [f32; 3] = std::array::from_fn(|k| s[k] - n[k]);
            let far = d.iter().map(|v| v * v).sum::<f32>();
            let t = (0..3).map(|k| (c[k] - n[k]) * d[k]).sum::<f32>() / far.max(1e-6);
            // (where both look alike only the cut says which it is)
            let clear = smooth(0.004, 0.02, far);
            let own = smooth(0.2, 0.8, t * 0.8 + l * 0.2);
            // a pixel may go with the other side near the edge alone, some cells wide: where wisps of hair made cells of skin none, the edge follows the
            // pixels and not the cells
            let edge = 1.0 - (2.0 * wide - 1.0).abs().powi(4);
            let told = l + (own - l) * edge.max(0.0);
            a * (wide + (told - wide) * clear)
        })
        .collect()
}
