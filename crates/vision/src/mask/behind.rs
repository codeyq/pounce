//! Hair, clothes and skin of somebody in a photo whose face is not seen: from behind, or turned away. Where the head is the joints of the body say, or its shape; what is
//! above it is hair, what is below is worn, and skin is what has the colours of a cheek or a neck that is seen.
use super::figure;
use super::hair;
use super::hat;
use super::parts::{P, add, colour, smooth, typical};
use super::skin::Known;
use super::tresses::Place;
use super::{Mask, Subject};
use crate::apple::{self, Body};
use crate::frames::Picture;
use crate::geom::Box2;
use pn_base::*;
use rayon::prelude::*;

/// How sure a joint has to be.
const SURE: f32 = 0.2;
/// How far the neck is below the ears, how wide a head is with its hair, in distances of eyes.
const NECK: f32 = 2.9;
const WIDE: f32 = 2.75;
/// How large a head is at the least, in pixels between eyes.
const SMALL: f32 = 24.0;
/// How dark hair is that may be told from nothing else.
const BLACK: f32 = 0.1;
/// How far from the colours of the hair skin has to be, in their spreads.
const UNLIKE: f32 = 1.2;

/// A head whose face is not seen.
#[derive(Clone, Debug)]
struct Head {
    /// Its middle, as high as the ears.
    at: P,
    /// As far as eyes are apart.
    unit: f32,
    /// To the neck, one long.
    down: P,
    /// An ear and the nose, where both are seen.
    side: Option<(P, P)>,
    /// Where arms and hands may be bare.
    arms: Vec<P>,
}
fn far(a: P, b: P) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn head(p: &Picture, m: &Mask, bodies: &[Body]) -> Option<Head> {
    let (w, h) = (p.w as f32, p.h as f32);
    let on = |b: &Body, j: usize| (b[j][2] > SURE).then(|| [b[j][0] * w, b[j][1] * h]);
    let mid = |v: &[P]| (!v.is_empty()).then(|| super::parts::mid(v));
    // the joints of whom the mask is of
    let of = |b: &&Body| { let v: Vec<bool> = b.iter().filter(|j| j[2] > SURE).map(|j| m.at([j[0], j[1]]) > 0.5).collect(); let n = v.iter().filter(|x| **x).count(); (n * 10 > v.len() * 6).then_some(n) };
    if let Some(b) = bodies.iter().filter(|b| of(b).is_some()).max_by_key(of)
        && let Some(neck) = on(b, 7)
        && let (ear, nose) = (mid(&[3, 4].iter().filter_map(|j| on(b, *j)).collect::<Vec<_>>()), on(b, 0).or_else(|| mid(&[1, 2].iter().filter_map(|j| on(b, *j)).collect::<Vec<_>>())))
        && let Some(at) = ear.or(nose)
    {
        let d = far(at, neck).max(1.0);
        let to_neck = [(neck[0] - at[0]) / d, (neck[1] - at[1]) / d];
        // (from the side a head stands upright to where it looks, however the neck is bent)
        let down = ear.zip(nose).filter(|(e, n)| far(*e, *n) > 0.2 * d).map_or(to_neck, |(e, n)| { let k = far(e, n); let v = [-(n[1] - e[1]) / k, (n[0] - e[0]) / k]; if v[0] * to_neck[0] + v[1] * to_neck[1] < 0.0 { [-v[0], -v[1]] } else { v } });
        return Some(Head { at, unit: d / NECK, down, side: ear.zip(nose), arms: [(8, 10), (9, 11)].iter().filter_map(|(e, w)| Some((on(b, *e)?, on(b, *w)?))).flat_map(|(e, w)| [0.5, 0.75, 1.15].map(|t| add(e, [w[0] - e[0], w[1] - e[1]], t))).collect() });
    }
    // or the shape: as far down from its top as a head is wide there, with shoulders below
    let b = m.bounds()?;
    let y0 = (b.y * h) as u32;
    if y0 < 3 {
        return None;
    }
    let run = |y: u32| {
        let row = &m.v[(y.min(m.h - 1) * m.w) as usize..][..m.w as usize];
        let (mut best, mut from) = ((0, 0), None);
        for x in 0..=row.len() {
            match (x < row.len() && row[x] > 127, from) {
                (true, None) => from = Some(x),
                (false, Some(a)) => {
                    if x - a > best.1 - best.0 { best = (a, x) }
                    from = None
                }
                _ => {}
            }
        }
        best
    };
    let mut wide = 0;
    let y1 = (y0..m.h).find(|y| { let r = run(*y); wide = wide.max(r.1 - r.0); (y - y0) as f32 > 0.55 * wide as f32 })?;
    let (r, u) = (run(y1), wide as f32 / WIDE);
    let shoulders = (y1..(y1 + wide as u32 * 3).min(m.h)).step_by(4).map(|y| { let r = run(y); r.1 - r.0 }).max().unwrap_or(0);
    (shoulders as f32 > 1.4 * wide as f32).then_some(Head { at: [(r.0 + r.1) as f32 * 0.5, y1 as f32], unit: u, down: [0.0, 1.0], side: None, arms: vec![] })
}
/// Of everybody in a photo in which no face is seen, one mask each.
pub(super) fn find(p: &Picture, of: Subject) -> Result<Vec<Mask>> {
    let all = figure::each(p)?;
    if all.is_empty() {
        return Ok(vec![]);
    }
    let bodies = apple::bodies(p)?;
    Ok(all.iter().map(|(_, m)| one(p, m, &bodies, of)).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect())
}
/// What can be told of them.
pub(super) fn tells(of: Subject) -> bool {
    matches!(of, Subject::Hair | Subject::Clothes | Subject::Skin)
}
/// Of one person. None: nothing can be told.
pub(super) fn one(p: &Picture, m: &Mask, bodies: &[Body], of: Subject) -> Result<Option<Mask>> {
    let Some(head) = head(p, m, bodies).filter(|h| h.unit > SMALL) else { return Ok(None) };
    let (w, h, u) = (p.w as f32, p.h as f32, head.unit);
    let across = [head.down[1], -head.down[0]];
    let place = |q: P| { let v = [q[0] - head.at[0], q[1] - head.at[1]]; [(v[0] * across[0] + v[1] * across[1]) / u, (v[0] * head.down[0] + v[1] * head.down[1]) / u] };
    let to = |a: f32, d: f32| add(add(head.at, across, a * u), head.down, d * u);
    // ---- what is looked at
    let Some(b) = m.bounds() else { return Ok(None) };
    let whole = Box2::new(b.x - u / w, b.y - u / h, b.w + 2.0 * u / w, b.h + 2.0 * u / h);
    let near = { let v = [to(-5.0, -6.0), to(5.0, -6.0), to(-5.0, 8.0), to(5.0, 8.0)]; let e = |k: usize| v.iter().fold((f32::MAX, f32::MIN), |m, q| (m.0.min(q[k]), m.1.max(q[k]))); let (x, y) = (e(0), e(1)); Box2::new(x.0 / w, y.0 / h, (x.1 - x.0) / w, (y.1 - y.0) / h) };
    let area = if of == Subject::Hair { near.intersect(&whole) } else { whole }.clamped();
    if area.w * w < 24.0 || area.h * h < 24.0 {
        return Ok(None);
    }
    let part = p.crop(&area);
    let (x0, y0, pw, ph) = ((area.x * w).floor() as usize, (area.y * h).floor() as usize, part.w as usize, part.h as usize);
    let there = Mask { w: part.w, h: part.h, v: (0..pw * ph).map(|i| { let (x, y) = (x0 + i % pw, y0 + i / pw); if x < p.w as usize && y < p.h as usize { m.v[y * p.w as usize + x] } else { 0 } }).collect() };
    let full = |q: P| [q[0] + x0 as f32, q[1] + y0 as f32];
    let seen = |q: P| m.at([q[0] / w, q[1] / h]);
    // ---- the colours of the hair, and of skin: of the cheek before the ear, or of the neck
    let disc = |c: P, r: f32| (-5..=5).flat_map(|b| (-5..=5).map(move |a| (a as f32 / 5.0, b as f32 / 5.0))).filter(|(a, b)| a.hypot(*b) <= 1.0).map(|(a, b)| [c[0] + a * r * u, c[1] + b * r * u]).filter(|q| q[0] >= 0.0 && q[1] >= 0.0 && q[0] < w && q[1] < h && seen(*q) > 0.8).collect::<Vec<P>>();
    let crown = disc(to(0.0, -1.0), 0.8);
    let over = (crown.len() >= 8).then(|| typical(p, &crown, u * 0.03));
    let skin_like = |q: P| super::parts::skin_like(colour(p, q[0] as u32, q[1] as u32));
    let bare = head.side.map(|(e, n)| add(add(e, [n[0] - e[0], n[1] - e[1]], 0.6), head.down, 0.3 * u)).into_iter().chain([to(0.0, 1.9), to(0.4, 1.6), to(-0.4, 1.6)]).chain(head.arms.iter().copied()).find(|c| {
        let v = disc(*c, 0.3);
        let like: Vec<P> = v.iter().filter(|q| skin_like(**q)).copied().collect();
        like.len() * 10 > v.len() * 7 && like.len() >= 20 && over.as_ref().is_none_or(|o| { let c = typical(p, &like, u * 0.02).0; hair::off(c, o) > UNLIKE || c[2] > 2.2 * o.0[2] })
    });
    let top: Vec<f32> = (0..pw).map(|x| (0..ph).find(|y| there.v[y * pw + x] > 127).map_or(f32::MAX, |y| y as f32)).collect();
    let facing = |q: P| head.side.is_some_and(|(e, n)| (q[0] - e[0]) * (n[0] - e[0]) + (q[1] - e[1]) * (n[1] - e[1]) > 0.15 * far(e, n).powi(2));
    let known = |q: P| {
        let g = full(q);
        let d = place(g);
        if bare.is_some_and(|c| far(c, g) < 0.3 * u) && skin_like(g) {
            Known::Skin
        } else if d[1] < -0.5 && d[0].abs() < 1.4 && q[1] - top[(q[0] as usize).min(pw - 1)] < 0.22 * u && !facing(g) {
            Known::Head
        } else if d[1] > 3.2 && d[0].abs() < 2.6 {
            Known::Worn
        } else if d[0].abs() > 2.6 || d[1] > 2.6 {
            Known::Below
        } else if facing(g) && d[1] > -1.0 {
            Known::Above
        } else if d[1] < 0.0 {
            Known::Crown
        } else if d[1] > 1.5 && d[0].abs() < 0.9 {
            Known::Throat
        } else {
            Known::Beside
        }
    };
    let skin = if bare.is_some() { super::skin::skin(&part, &there, u, false, &known, &|_| false).0 } else { vec![0.0; pw * ph] };
    // ---- hair: the head, as far as it is no skin, and what goes on from there
    let covered = hat::on(p, head.at, u)? != hat::On::Nothing;
    let mut hair = vec![0.0; pw * ph];
    // (what is black may be anything)
    let black = over.as_ref().is_some_and(|o| o.0[2] < BLACK);
    if !covered && of != Subject::Skin {
        let what = |q: P| {
            let g = full(q);
            let d = place(g);
            if d[0].abs() > 5.0 || d[1] > 8.0 {
                return Place::Far;
            }
            let a = 0.6 * (d[1] - 1.5).clamp(0.0, 4.0);
            if (d[0] / 1.5).hypot((d[1] + 0.35) / 1.7) < 1.0 && !(facing(g) && d[1] > -0.7) {
                Place::Hair
            } else if d[1] < 0.2 {
                Place::Away
            } else if d[1] > 3.0 && d[0].abs() > 0.9 || d[1] > 5.0 {
                Place::Worn(a)
            } else {
                Place::Maybe(a)
            }
        };
        if let Some(t) = super::tresses::hair(&part, &there, &skin, u, !black, &what) {
            // (what is worn and looks like it begins at the neck)
            let ends = |i: usize| if t.alike { smooth(2.1, 1.6, place(full([(i % pw) as f32, (i / pw) as f32]))[1]) } else { 1.0 };
            let v: Vec<f32> = (0..pw * ph).into_par_iter().map(|i| if t.v[i] > 0.0 { there.v[i] as f32 / 255.0 * (1.0 - skin[i]) * t.v[i] * ends(i) } else { 0.0 }).collect();
            hair = joined(&v, pw, ph, ((u * 0.05) as usize).max(1), &|q| { let d = place(full(q)); d[0].hypot(d[1] + 0.35) < 1.5 });
            if of == Subject::Hair {
                hair = super::edges::laid(&part, &super::edges::laid(&part, &hair, hair::EDGE * u), hair::EDGE * u)
            }
        }
    }
    // ----
    let mut out = Mask::empty(p.w, p.h);
    for i in (0..pw * ph).filter(|i| there.v[*i] > 0) {
        let (x, y) = (x0 + i % pw, y0 + i / pw);
        if x >= p.w as usize || y >= p.h as usize {
            continue;
        }
        let g = [x as f32 + 0.5, y as f32 + 0.5];
        let a = there.v[i] as f32 / 255.0;
        let s = match of {
            Subject::Hair => hair[i],
            Subject::Skin => skin[i],
            _ => {
                let d = place(g);
                let up = if covered { !(facing(g) && d[1] > -0.7 && d[1] < 1.8) as u8 as f32 } else { smooth(2.2, 2.6, d[0].abs()) * smooth(-0.3, 0.3, d[1]) };
                a * (1.0 - skin[i]) * (1.0 - hair[i]) * smooth(1.3, 2.0, d[1] + 0.12 * d[0] * d[0]).max(up)
            }
        };
        out.v[y * p.w as usize + x] = (s * 255.0).round() as u8
    }
    Ok(Some(out))
}
/// What of a field hangs together with places of it, cells of `k` pixels.
fn joined(v: &[f32], w: usize, h: usize, k: usize, from: &dyn Fn(P) -> bool) -> Vec<f32> {
    let (gw, gh) = (w.div_ceil(k), h.div_ceil(k));
    let most: Vec<f32> = (0..gw * gh).into_par_iter().map(|g| { let (x, y) = (g % gw * k, g / gw * k); (y..(y + k).min(h)).flat_map(|b| (x..(x + k).min(w)).map(move |a| b * w + a)).map(|i| v[i]).fold(0.0, f32::max) }).collect();
    let mut on: Vec<bool> = (0..gw * gh).map(|g| most[g] > 0.6 && from([(g % gw * k + k / 2) as f32, (g / gw * k + k / 2) as f32])).collect();
    let mut todo: Vec<usize> = (0..gw * gh).filter(|g| on[*g]).collect();
    while let Some(g) = todo.pop() {
        let (x, y) = (g % gw, g / gw);
        for (ok, n) in [(x > 0, g.wrapping_sub(1)), (x + 1 < gw, g + 1), (y > 0, g.wrapping_sub(gw)), (y + 1 < gh, g + gw)] {
            if ok && !on[n] && most[n] > 0.45 {
                on[n] = true;
                todo.push(n)
            }
        }
    }
    (0..w * h).into_par_iter().map(|i| { let (x, y) = (i % w / k, i / w / k); if v[i] > 0.0 && (y.saturating_sub(1)..=(y + 1).min(gh - 1)).any(|b| (x.saturating_sub(1)..=(x + 1).min(gw - 1)).any(|a| on[b * gw + a])) { v[i] } else { 0.0 } }).collect()
}
