//! What is left hanging: at the rim of what was removed, something that lay under the stroke goes on beyond it and now ends there (a pole of which a stroke covers the upper
//! half, the twigs of a branch). What is behind it and goes on beyond the rim as well, as a log behind a post, is none of it.
use super::areas::{Way, differ};
use super::fill::Img;

/// How far what goes on beyond the rim differs from what was laid beside it, and from what is beside it there, at least.
const CUT: f32 = 0.09;
/// How far a thing differs from itself.
const LIKE: f32 = 0.1;
/// Parts of cells to each side of the rim that are looked at.
const DEEP: i32 = 4;
/// Cells around a place that tell what colour the sky has there.
const SKY: i32 = 6;
/// Places, at most.
const MOST: usize = 8;

/// What was made of a hole.
pub struct Made<'a> {
    /// The picture in parts of cells, `k` a side.
    pub fine: &'a Img,
    pub k: i32,
    pub hole: &'a [bool],
    /// The way of every cell of the hole in parts of cells, and how much lighter it is laid (powers of e).
    pub of: &'a [Option<Way>],
    pub light: &'a [[f32; 3]],
    /// Cells that are plain, in the hole and around it, and how much of every cell is sky; empty: nothing is.
    pub plain: &'a [bool],
    pub sky: &'a [f32],
}
struct Rim {
    /// The part of a cell outside of the rim, the way out, and the cell inside.
    at: [i32; 2],
    out: [i32; 2],
    cell: usize,
    /// What is there, what is laid beside it (in the middle of the stroke, if it is the thing that is there), and whether it is cut.
    there: [f32; 3],
    laid: [f32; 3],
    cut: bool,
}
fn mean(v: &mut dyn Iterator<Item = [f32; 3]>) -> Option<[f32; 3]> {
    let (mut s, mut n) = ([0f32; 3], 0.0);
    v.for_each(|c| {
        (0..3).for_each(|i| s[i] += c[i]);
        n += 1.0
    });
    (n > 0.0).then(|| s.map(|v| v / n))
}
/// Places (cells) at the rim where something is cut off. `onto`: the place of the middle of the stroke that is nearest to a place; `radius`: of the stroke (all in cells).
pub fn cut_off(m: &Made, onto: &dyn Fn([f32; 2]) -> [f32; 2], radius: f32) -> Vec<usize> {
    let (fine, k) = (m.fine, m.k);
    let (w, h) = (fine.w as i32 / k, fine.h as i32 / k);
    let cell = |x: i32, y: i32| { let (u, v) = (x.div_euclid(k), y.div_euclid(k)); (u >= 0 && v >= 0 && u < w && v < h).then(|| (v * w + u) as usize) };
    let in_hole = |x: i32, y: i32| cell(x, y).is_some_and(|c| m.hole[c]);
    let out_of = |x: i32, y: i32| cell(x, y).is_some_and(|c| !m.hole[c]);
    let plain = |c: usize| !m.plain.is_empty() && m.plain[c];
    // the sky around a cell: what most of it is
    let blue = |c: i32| -> Option<[f32; 3]> {
        let mut v: Vec<[f32; 3]> = (-SKY..=SKY).flat_map(|b| (-SKY..=SKY).map(move |a| (c % w + a, c / w + b))).filter(|(x, y)| *x >= 0 && *y >= 0 && *x < w && *y < h).map(|(x, y)| (y * w + x) as usize).filter(|i| !m.hole[*i] && m.plain[*i]).map(|i| fine.at(i as i32 % w * k + k / 2, i as i32 / w * k + k / 2)).collect();
        let mid = v.len() / 2;
        (!v.is_empty()).then(|| [0, 1, 2].map(|n| v.select_nth_unstable_by(mid, |a, b| a[n].total_cmp(&b[n])).1[n]))
    };
    let mut rim: Vec<Rim> = vec![];
    for c in (0..w * h).filter(|c| m.hole[*c as usize]) {
        let (x, y) = (c % w, c / w);
        let Some(way) = m.of[c as usize] else { continue };
        let lit = m.light.get(c as usize).map_or([1.0; 3], |l| l.map(|v| (v / 2.2).exp()));
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if !out_of((x + dx) * k, (y + dy) * k) {
                continue;
            }
            let sky = if plain(c as usize) { blue(c) } else { None };
            for t in 0..k {
                // the last part inside
                let p = [x * k + if dx > 0 { k - 1 } else if dx < 0 { 0 } else { t }, y * k + if dy > 0 { k - 1 } else if dy < 0 { 0 } else { t }];
                let beyond = mean(&mut (1..=DEEP).map(|d| [p[0] + dx * d, p[1] + dy * d]).filter(|q| out_of(q[0], q[1])).map(|q| fine.at(q[0], q[1])));
                let was = mean(&mut (0..DEEP).map(|d| [p[0] - dx * d, p[1] - dy * d]).filter(|q| in_hole(q[0], q[1])).map(|q| fine.at(q[0], q[1])));
                let laid = sky.or_else(|| mean(&mut (0..k).map(|d| [p[0] - dx * d + way[0], p[1] - dy * d + way[1]]).filter(|q| cell(q[0], q[1]).is_some()).map(|q| fine.at(q[0], q[1]))).map(|c| [0, 1, 2].map(|i| c[i] * lit[i])));
                if let (Some(there), Some(was), Some(laid)) = (beyond, was, laid) {
                    let d = differ(there, laid);
                    // (a cloud is no thing)
                    let cloud = cell(p[0] + dx, p[1] + dy).is_some_and(|o| !m.sky.is_empty() && m.sky[o] > 0.9);
                    rim.push(Rim { at: [p[0] + dx, p[1] + dy], out: [dx, dy], cell: c as usize, there, laid, cut: plain(c as usize) && !cloud && d > CUT && differ(there, was) < d * 0.5 })
                }
            }
        }
    }
    // the thing under the middle of the stroke that reaches out to the rim, and is no more where the stroke was
    let soft = |x: i32, y: i32| mean(&mut (0..9).map(|n| fine.at(x + n % 3 - 1, y + n / 3 - 1))).unwrap_or_default();
    let reach = radius * k as f32 * 1.5 + 6.0;
    for r in rim.iter_mut().filter(|r| !r.cut && !plain(r.cell)) {
        let p = r.at.map(|v| v as f32);
        let c = onto(p.map(|v| v / k as f32)).map(|v| v * k as f32);
        let d = (c[0] - p[0]).hypot(c[1] - p[1]);
        let Some((o, way)) = cell(c[0] as i32, c[1] as i32).and_then(|i| Some((i, m.of[i]?))) else { continue };
        if d > reach {
            continue;
        }
        let steps = (d / 2.0).ceil().max(2.0) as i32;
        let like: Vec<bool> = (1..=steps).map(|n| { let t = n as f32 / steps as f32; differ(soft((p[0] + (c[0] - p[0]) * t) as i32, (p[1] + (c[1] - p[1]) * t) as i32), r.there) < LIKE }).collect();
        let on = |v: &[bool]| v.iter().filter(|v| **v).count() * 4 >= v.len() * 3;
        let laid = if plain(o) { blue(o as i32).unwrap_or_default() } else { soft(c[0] as i32 + way[0], c[1] as i32 + way[1]) };
        if on(&like) && on(&like[like.len() * 2 / 3..]) && differ(laid, r.there) > CUT {
            (r.cut, r.laid) = (true, laid)
        }
    }
    let far = |a: [i32; 2], b: [i32; 2]| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
    // what is cut beside each other is one thing
    let mut seen = vec![false; rim.len()];
    let mut out: Vec<(f32, usize)> = vec![];
    for i in 0..rim.len() {
        if !rim[i].cut || seen[i] {
            continue;
        }
        seen[i] = true;
        let mut all = vec![i];
        let mut next = 0;
        while next < all.len() {
            for j in 0..rim.len() {
                if rim[j].cut && !seen[j] && far(rim[j].at, rim[all[next]].at) <= 2 {
                    seen[j] = true;
                    all.push(j)
                }
            }
            next += 1
        }
        let n = all.len() as i32;
        let of_all = |f: &dyn Fn(&Rim) -> [f32; 3]| mean(&mut all.iter().map(|j| f(&rim[*j]))).unwrap_or_default();
        let (own, laid) = (of_all(&|r| r.there), of_all(&|r| r.laid));
        // it is narrow: beside it on the rim is something else, which goes on
        let near = |r: &Rim| all.iter().map(|j| far(rim[*j].at, r.at)).min().unwrap_or(i32::MAX);
        let beside: Vec<[f32; 3]> = rim.iter().filter(|r| !r.cut && (2..=12).contains(&near(r))).map(|r| r.there).collect();
        let Some(side) = mean(&mut beside.iter().copied()) else { continue };
        let rough = (beside.iter().map(|c| differ(*c, side).powi(2)).sum::<f32>() / beside.len() as f32).sqrt();
        let gap = differ(own, side);
        if beside.len() < 6 || n < 2 || gap < CUT || rough > gap * 0.6 || differ(laid, side) > gap * 0.6 {
            continue;
        }
        let like = |x: f32, y: f32| cell(x.round() as i32, y.round() as i32).is_some() && differ(fine.at(x.round() as i32, y.round() as i32), own) < gap * 0.5;
        let (mx, my) = (all.iter().map(|j| rim[*j].at[0] as f32).sum::<f32>() / n as f32, all.iter().map(|j| rim[*j].at[1] as f32).sum::<f32>() / n as f32);
        // (the part of it that is nearest to its middle: it may go around a corner)
        let Some(mid) = all.iter().map(|j| &rim[*j]).min_by(|a, b| (a.at[0] as f32 - mx).hypot(a.at[1] as f32 - my).total_cmp(&(b.at[0] as f32 - mx).hypot(b.at[1] as f32 - my))) else { continue };
        let (mx, my) = (mid.at[0] as f32, mid.at[1] as f32);
        // it goes on outwards, straight or aslant
        let o = all.iter().fold([0f32; 2], |s, j| [s[0] + rim[*j].out[0] as f32, s[1] + rim[*j].out[1] as f32]);
        let a0 = if o == [0.0; 2] { (mid.out[1] as f32).atan2(mid.out[0] as f32) } else { o[1].atan2(o[0]) };
        let len = (n * 2).clamp(10, 40);
        let in_sky = all.iter().filter(|j| plain(rim[**j].cell)).count() * 2 > all.len();
        let goes = (-4..=4).any(|t| {
            let a = a0 + t as f32 * 0.24;
            let at = |d: f32, across: f32| [mx + a.cos() * d - a.sin() * across, my + a.sin() * d + a.cos() * across];
            let on = (1..=len).filter(|d| { let q = at(*d as f32, 0.0); out_of(q[0].round() as i32, q[1].round() as i32) && like(q[0], q[1]) }).count() as i32 * 4 >= len * 3;
            // (the top of a hill, which becomes wider, is no thing that hangs there)
            on && !(in_sky && [1.0, -1.0].iter().all(|s| { let q = at(len as f32, s * (n as f32 * 0.7 + 5.0)); like(q[0], q[1]) }))
        });
        // what comes out on the other side as well goes on behind what was removed (a fence, the edge of a field); in the sky nothing does
        let c = onto([mx / k as f32, my / k as f32]).map(|v| v * k as f32);
        let len = (c[0] - mx).hypot(c[1] - my).max(1.0);
        let d = [(c[0] - mx) / len, (c[1] - my) / len];
        let mut t = len;
        while in_hole((mx + d[0] * t).round() as i32, (my + d[1] * t).round() as i32) {
            t += 1.0
        }
        let through = (1..=8).filter(|s| (-3..=3).any(|l| { let (s, l) = (t + *s as f32, l as f32); let (x, y) = (mx + d[0] * s - d[1] * l, my + d[1] * s + d[0] * l); out_of(x.round() as i32, y.round() as i32) && like(x, y) })).count() >= 5;
        if goes && (in_sky || !through) {
            out.push((gap * (n as f32).sqrt(), ((my as i32).div_euclid(k).clamp(0, h - 1) * w + (mx as i32).div_euclid(k).clamp(0, w - 1)) as usize))
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.truncate(MOST);
    out.into_iter().map(|x| x.1).collect()
}
