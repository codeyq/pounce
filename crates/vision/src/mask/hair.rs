//! Skin, hair and clothes of people. The system tells who somebody is from what is behind them, and where a face is; what of the rest is skin is the smallest cut
//! (`super::skin`), hair is what else lies over the forehead and goes on from there, and what is left below the chin is worn.
use super::figure::Figure;
use super::hat::{self, On, Under, Where};
use super::parts::{Face, Features, P, add, colour, depth, mid, smooth, typical};
use super::skin::Known;
use super::tresses::Place;
use super::{Mask, Subject};
use crate::apple::{self, Instances, Level, PersonSegmenter};
use crate::frames::Picture;
use crate::geom::Box2;
use crate::landmarks as lm;
use pn_base::*;
use rayon::prelude::*;

/// How rough a beard is at the least (`rough` in `one`), and where it surely is.
const ROUGH: (f32, f32) = (0.04, 0.07);
/// How far from the middle of a face its head reaches, in distances of its eyes.
const THEIRS: f32 = 2.0;
/// How light hair is at the least that can be told from the dark.
const BLACK: f32 = 0.06;
/// How far from the rest of the hair a tail begins, the same.
const TAIL: f32 = 0.3;
/// How far from the skin of the neck it begins, the same.
const NAPE: f32 = 0.1;
/// How much of an edge of what is looked at somebody has to reach who goes on beyond it, the same.
const BEYOND: f32 = 0.15;
/// How much farther it reaches of hair that lies over somebody else, the same.
const OVER: f32 = 0.4;
/// How far from where it is thought to be the edge of hair may lie, in distances of the eyes.
pub(super) const EDGE: f32 = 0.12;
/// How far from the line of its joints an arm is seen, and how far beside the face at the least, in distances of the eyes.
const ARM: f32 = 1.3;
const ASIDE: f32 = 1.7;
/// How far below the lips a beard begins at the most, the same.
const CHIN: f32 = 0.35;
/// How much hair there is at the least that is any, in squares of it.
const FEW: f32 = 0.06;
/// How much of what is behind is seen between two fingers at the most, in squares of it.
const FINGERS: f32 = 0.3;
/// How far from its middle a neck may be seen, the same.
const NECK: f32 = 1.35;
/// How far somebody looks to a side whose head is larger than what is looked at where others stand (`side` in `one`).
const ASIDE_OF: f32 = 1.1;
/// How near somebody is of whom that is seen, in pixels between the eyes.
const NEAR: f32 = 32.0;
/// How far above the eyes a hand or a hat may be.
const UP: f32 = 12.0;
/// How far a colour is from others, in their spreads.
pub(super) fn off(c: [f32; 3], of: &([f32; 3], [f32; 3])) -> f32 {
    let (m, s) = of;
    let d = [0, 1].map(|k| (c[k] - m[k]) / (s[k] * 2.5 + 0.02));
    // (brightness says less: hair shines)
    let l = ((c[2] + 0.04) / (m[2] + 0.04)).ln() / ((s[2] / (m[2] + 0.04)) * 2.0 + 0.45);
    (d[0] * d[0] + d[1] * d[1] + l * l).sqrt()
}
/// One mask per face.
pub(super) fn find(p: &Picture, of: Subject, photo: bool) -> Result<Vec<Mask>> {
    let faces = if photo { lm::look_at_photo(p)? } else { lm::look(p)? };
    // (from behind, or turned away: what can be told without a face)
    if faces.is_empty() && photo && super::behind::tells(of) {
        return super::behind::find(p, of);
    }
    // (everybody in the photo, when that is asked)
    let who = std::cell::OnceCell::new();
    let all = || who.get_or_init(|| super::figure::each(p).unwrap_or_default()).as_slice();
    let faces: Vec<Face> = faces.iter().map(|f| Face::of(f, p.w as f32, p.h as f32)).collect();
    (0..faces.len()).map(|k| one(p, &faces, k, of, photo, &all, false)).collect()
}
/// `bare`: there is nothing on their head, whatever the system says.
fn one<'a>(p: &Picture, faces: &[Face], k: usize, of: Subject, photo: bool, who: &dyn Fn() -> &'a [(Figure, Mask)], bare: bool) -> Result<Mask> {
    let (w, h) = (p.w as f32, p.h as f32);
    let (f, others) = (&faces[k], faces.len() > 1);
    let u = f.unit();
    let (across, down) = (f.across.map(|v| v / u), f.down.map(|v| v / u));
    let to = |a: f32, d: f32| add(add(f.eyes, across, a * u), down, d * u);
    // in eye distances from between the eyes: to the side, and down the face
    let place = |q: P| { let v = [q[0] - f.eyes[0], q[1] - f.eyes[1]]; [(v[0] * across[0] + v[1] * across[1]) / u, (v[0] * down[0] + v[1] * down[1]) / u] };
    let face = f.outline();
    let chin = { let c = f.part(&lm::CONTOUR); c.iter().map(|q| place(*q)[1]).fold(0.0, f32::max) };
    let top = face.iter().map(|q| place(*q)[1]).fold(0.0, f32::min);
    // ---- what is on the head (of film it would come and go)
    let on = if photo && of != Subject::FaceSkin && !bare {
        // (from the side the eyes are near together)
        let mouth = mid(f.part(&lm::LIPS));
        hat::on(p, f.eyes, u.max((mouth[0] - f.eyes[0]).hypot(mouth[1] - f.eyes[1]) * 0.9))?
    } else {
        On::Nothing
    };
    let covered = on != On::Nothing;
    // (below a helmet, or within a scarf, no shade of a jaw is seen, nor of somebody far away)
    let still = photo && !covered && u > NEAR;
    // ---- what is looked at: the head and the shoulders of somebody, or all of them
    let eyes = [f.eyes[0] / w, f.eyes[1] / h];
    let find = || who().iter().filter(|m| m.1.at(eyes) > 0.5).min_by(|a, b| a.1.area().total_cmp(&b.1.area()));
    let found = if others || matches!(of, Subject::Clothes | Subject::Skin) { find() } else { None };
    let mut mine = found.map(|x| &x.1);
    // (how far a place is from the arms, where their joints are seen)
    let arms: Vec<(P, P)> = found.filter(|x| photo && x.0.whole && u > NEAR).map_or(vec![], |x| x.0.arms.iter().map(|(a, b)| ([a[0] * w, a[1] * h], [b[0] * w, b[1] * h])).collect());
    // (the sleeve of one that is held up is wider)
    let raised: Vec<f32> = arms.iter().map(|(a, b)| if place(*a)[1].min(place(*b)[1]) < chin { 1.5 } else { 1.0 }).collect();
    let arm = |q: P| arms.iter().zip(&raised).map(|((a, b), wide)| super::away(q, *a, *b) / wide).fold(f32::MAX, f32::min) / u;
    // (from the side the eyes are nearer together, and a head is larger against that)
    let side = (chin / 2.3).clamp(1.0, 1.6);
    // (where others stand no more than heads need is looked at)
    let far = if others { 1.0 } else { side };
    let mut more = false;
    let (l, t, r, b) = match of {
        Subject::Hair => (3.2 * far, top.abs() + 2.2 * far, 3.2 * far, chin + 5.0),
        Subject::FaceSkin => (2.6, top.abs() + 2.2, 2.6, chin + 1.8),
        // (as high as an arm is held up, or a hat is, and as far down as they are seen)
        _ => {
            let ends: Vec<f32> = mine.filter(|_| photo).and_then(|m| m.bounds()).map_or(vec![], |b| [b.x, b.r()].iter().flat_map(|x| [b.y, b.b()].map(|y| place([x * w, y * h])[1])).collect());
            let (up, down) = ends.iter().fold((0f32, 0f32), |a, d| (a.0.max(-d), a.1.max(*d)));
            let high = up > top.abs() + 2.2 && (covered || arms.iter().any(|(a, b)| place(*a)[1].min(place(*b)[1]) < top - 1.0));
            more = high || down > 36.0;
            (10.0, if high { (up + 0.2).min(UP) } else { top.abs() + 2.2 }, 10.0, if down > 36.0 { (down + 0.2).min(60.0) } else { 36.0 })
        }
    };
    let mut out = Mask::empty(p.w, p.h);
    let look = |l: f32, t: f32, r: f32| -> Result<Option<(P, Picture, Mask)>> {
        let corners = [to(-l, -t), to(r, -t), to(-l, b), to(r, b)];
        let e = |k: usize, m: fn(f32, f32) -> f32, s: f32| corners.iter().map(|q| q[k]).fold(s, m);
        let (x0, x1) = (e(0, f32::min, f32::MAX).clamp(0.0, w - 1.0).floor(), e(0, f32::max, f32::MIN).clamp(1.0, w).ceil());
        let (y0, y1) = (e(1, f32::min, f32::MAX).clamp(0.0, h - 1.0).floor(), e(1, f32::max, f32::MIN).clamp(1.0, h).ceil());
        if x1 - x0 < 24.0 || y1 - y0 < 24.0 {
            return Ok(None);
        }
        let part = p.crop(&Box2::new(x0 / w, y0 / h, (x1 - x0) / w, (y1 - y0) / h));
        // (what one network misses of them the other has, which sees people one by one: both are asked at once)
        let (all, each) = rayon::join(|| PersonSegmenter::new(Level::Accurate).next(&part), || apple::instance_masks(&part, Instances::Person));
        let mut there = Mask::of(&all?, part.w, part.h);
        let here = [(f.eyes[0] - x0) / part.w as f32, (f.eyes[1] - y0) / part.h as f32];
        let (own, rest): (Vec<Mask>, Vec<Mask>) = each?.iter().map(|m| Mask::of(m, part.w, part.h)).partition(|m| m.at(here) > 0.5);
        for m in &own {
            there.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b))
        }
        // (the hair of those whose faces are not seen is theirs)
        if of == Subject::Hair && photo && !others && !own.is_empty() {
            for m in &rest {
                there.v.iter_mut().enumerate().zip(&m.v).filter(|(x, v)| **v > 127 && own.iter().all(|o| o.v[x.0] < 128)).for_each(|(x, _)| *x.1 = 0)
            }
        }
        Ok(Some(([x0, y0], part, there)))
    };
    let Some(mut looked) = look(l, t, r)? else { return Ok(out) };
    // (hair that stands away from a head, or floats, may be higher and wider than heads are: what goes on beyond the part, above the chin, is looked at again; where
    // others stand, what is theirs)
    if photo && of == Subject::Hair && (!others || mine.is_some() && side > ASIDE_OF) {
        let ([x0, y0], part, there) = &looked;
        let (pw, ph) = (part.w, part.h);
        let out = |x: u32, y: u32| {
            let q = [x0 + x as f32 + 0.5, y0 + y as f32 + 0.5];
            let d = place(q)[1];
            d < chin * 0.8 && there.v[(y * pw + x) as usize] > 127 && (!others || d < 0.5 && mine.is_some_and(|m| m.at([q[0] / w, q[1] / h]) > 0.5))
        };
        let inside = |v: f32, most: f32| v > 1.0 && v < most - 1.0;
        let edge = |n: u32, f: &dyn Fn(u32) -> bool| (0..n).filter(|i| f(*i)).count() as f32 > BEYOND * u;
        let up = inside(*y0, h) && edge(pw, &|x| out(x, 0));
        let aside = inside(*x0, w) && edge(ph, &|y| out(0, y)) || inside(x0 + pw as f32, w) && edge(ph, &|y| out(pw - 1, y));
        if up || aside {
            let wide = if aside { l * 1.6 } else { l };
            looked = look(wide, if up { t + 2.5 } else { t }, wide)?.unwrap_or(looked)
        }
    }
    let ([x0, y0], part, mut there) = looked;
    let here = [(f.eyes[0] - x0) / part.w as f32, (f.eyes[1] - y0) / part.h as f32];
    // (the more is looked at, the less of an ear is seen)
    if let Some(m) = mine.filter(|_| more) {
        let (ox, oy) = (x0 as u32, y0 as u32);
        there.v.par_iter_mut().enumerate().for_each(|(i, v)| {
            let (x, y) = (ox + i as u32 % part.w, oy + i as u32 / part.w);
            if x < p.w && y < p.h { *v = (*v).max(m.v[(y * p.w + x) as usize]) }
        })
    }
    // (of its skin, up to where a bald head ends)
    let my_face = |q: P| {
        let d = place(q);
        if d[0].abs() > 2.0 || d[1] > chin + 0.3 || d[1] < top - 0.7 {
            return 0.0;
        }
        let up = if matches!(of, Subject::FaceSkin | Subject::Skin) && d[1] < 0.0 { 0.6 } else { 0.2 };
        smooth(-up * u, (0.15 - up) * u, depth(q, &face))
    };
    // (everybody, for hair that lies over somebody else)
    let anybody = (others && of == Subject::Hair).then(|| there.clone());
    // (where others stand, only who it is)
    let near = [[0.0, 0.0], [0.08, 0.0], [-0.08, 0.0], [0.0, 0.08], [0.0, -0.08]].map(|d| [d[0] * u / w, d[1] * u / h]);
    // (unless it has no head)
    let head = |m: &Mask| [-0.6f32, 0.0, 0.6].iter().map(|a| { let q = to(*a, top - 0.15); m.at([q[0] / w, q[1] / h]) }).sum::<f32>() > 1.5;
    if let Some(m) = mine.filter(|m| others && head(m)) {
        let pw = part.w;
        there.v.par_iter_mut().enumerate().filter(|x| *x.1 > 0).for_each(|(i, v)| {
            let q = [(x0 + (i as u32 % pw) as f32 + 0.5) / w, (y0 + (i as u32 / pw) as f32 + 0.5) / h];
            // (the face is theirs whatever is thought of who stands behind it)
            let own = near.iter().map(|d| m.at([q[0] + d[0], q[1] + d[1]])).fold(0.0, f32::max);
            *v = (*v).min((own.max(if own < 1.0 { my_face([q[0] * w, q[1] * h]) } else { 1.0 }) * 255.0) as u8)
        })
    }
    // (and whom neither sees so near, in the whole photo)
    if there.at(here) < 0.5 {
        mine = mine.or_else(|| find().map(|x| &x.1));
        if let Some(m) = mine {
            let (ox, oy) = (x0 as u32, y0 as u32);
            for (i, v) in there.v.iter_mut().enumerate() {
                let (x, y) = (ox + i as u32 % part.w, oy + i as u32 / part.w);
                if x < p.w && y < p.h { *v = (*v).max(m.v[(y * p.w + x) as usize]) }
            }
        }
    }
    let (pw, ph) = (part.w as usize, part.h as usize);
    let at = |i: usize| [(i % pw) as f32 + 0.5 + x0, (i / pw) as f32 + 0.5 + y0];
    // (the head of somebody else is theirs, whoever the networks think it is of)
    let head = |f: &Face, q: P| super::away(q, add(f.eyes, f.down, -0.6), add(f.eyes, f.down, 1.2)) / f.unit();
    let left = |i: usize, v: u8| {
        let q = at(i);
        // (of those who are near enough)
        let other = (0..faces.len()).filter(|n| *n != k && (q[0] - faces[*n].eyes[0]).abs().max((q[1] - faces[*n].eyes[1]).abs()) < 4.0 * faces[*n].unit()).map(|n| head(&faces[n], q)).fold(f32::MAX, f32::min);
        if other < THEIRS * 1.1 { (v as f32 * smooth(0.95, 1.05, other / head(f, q).max(1e-3)).max(smooth(THEIRS, THEIRS * 1.1, other))) as u8 } else { v }
    };
    if others {
        there.v.par_iter_mut().enumerate().filter(|x| *x.1 > 0).for_each(|(i, v)| *v = left(i, *v))
    }
    let seen = |q: P| { let (x, y) = ((q[0] - x0) as i64, (q[1] - y0) as i64); if x < 0 || y < 0 || x >= pw as i64 || y >= ph as i64 { 0.0 } else { there.v[y as usize * pw + x as usize] as f32 / 255.0 } };
    // ---- what is skin: sure of the cheeks, and of the rim of the head and the shoulders that they are none (unless they look the same)
    let features = Features::of(p, f);
    // (above a head there may be a hand)
    let crown: Vec<f32> = (0..pw).map(|x| (0..ph).find(|y| there.v[y * pw + x] > 127 && (!more || place(at(y * pw + x))[1] > top - 2.2)).map_or(f32::MAX, |y| y as f32)).collect();
    let known = |q: P| {
        let g = [q[0] + x0, q[1] + y0];
        let d = place(g);
        if (0.3..0.8).contains(&d[1]) && d[0].abs() < 0.75 && depth(g, &face) > 0.06 * u {
            Known::Skin
        } else if d[1] < -0.5 && d[0].abs() < 1.4 && q[1] - crown[(q[0] as usize).min(pw - 1)] < 0.22 * u {
            Known::Head
        } else if d[1] > chin + 0.8 && (1.3..2.6).contains(&d[0].abs()) || d[1] > chin + 2.2 && d[0].abs() < 1.3 {
            Known::Worn
        } else if (-0.25..0.85).contains(&d[1]) && d[0].abs() < 1.9 && (-0.5 * u..0.0).contains(&depth(g, &face)) {
            Known::Ear(d[0] > 0.0)
        } else if d[0].abs() > ASIDE && d[1] < chin + 0.8 && arm(g) < ARM {
            // (an arm that is held up)
            Known::Below
        } else if d[1] < -0.2 && depth(g, &face) < 0.0 {
            Known::Crown
        } else if d[1] < chin {
            if depth(g, &face) > -0.15 * u { if d[1] < -0.45 { Known::Fringe } else { Known::Above } } else if (0.85..1.35).contains(&d[1]) && depth(g, &face) > -0.7 * u { Known::Jaw(d[0] > 0.0) } else if photo && d[1] > 1.35 && d[0].abs() < NECK { Known::Under } else { Known::Beside }
        } else if d[1] < chin + 0.9 && d[0].abs() < 0.85 {
            Known::Throat
        } else if photo && d[1] < chin + 0.6 && d[0].abs() < NECK {
            Known::Neck
        } else {
            Known::Below
        }
    };
    let rest = |q: P| features.has([q[0] + x0, q[1] + y0]);
    // (the head is looked at from near by, however much else is: cells as fine as of the skin of a face)
    let (hx0, hx1, hy0, hy1) = {
        let v = [to(-2.6, top - 2.2), to(2.6, top - 2.2), to(-2.6, chin + 1.8), to(2.6, chin + 1.8)].map(|q| [q[0] - x0, q[1] - y0]);
        let e = |k: usize, n: usize| { let (a, b) = v.iter().fold((f32::MAX, f32::MIN), |m, q| (m.0.min(q[k]), m.1.max(q[k]))); ((a.max(0.0) as usize).min(n - 1), (b.max(1.0).ceil() as usize).min(n)) };
        let (x, y) = (e(0, pw), e(1, ph));
        (x.0, x.1, y.0, y.1)
    };
    let (hw, hh) = (hx1 - hx0, hy1 - hy0);
    let (skin, hangs) = if (hw * hh) as f32 > 0.8 * (pw * ph) as f32 || hw < 24 || hh < 24 {
        super::skin::skin(&part, &there, u, still, &known, &rest)
    } else {
        let rows = |y: usize| (hy0 + y) * pw + hx0;
        let near = Picture { w: hw as u32, h: hh as u32, bgra: (0..hh).flat_map(|y| part.bgra[rows(y) * 4..][..hw * 4].iter().copied()).collect() };
        let here = Mask { w: hw as u32, h: hh as u32, v: (0..hh).flat_map(|y| there.v[rows(y)..][..hw].iter().copied()).collect() };
        let back = |q: P| [q[0] + hx0 as f32, q[1] + hy0 as f32];
        let (fine, hangs) = super::skin::skin(&near, &here, u, still, &|q| known(back(q)), &|q| rest(back(q)));
        let fine_at = |x: usize, y: usize| if (hx0..hx1).contains(&x) && (hy0..hy1).contains(&y) { Some(fine[(y - hy0) * hw + x - hx0]) } else { None };
        let head = |q: P| { let d = place([q[0] + x0, q[1] + y0]); smooth(chin + 1.5, chin + 1.0, d[1]) * smooth(2.5, 2.1, d[0].abs()) };
        let known = |q: P| match known(q) {
            Known::Skin => Known::Skin,
            k if head(q) > 0.5 => fine_at(q[0] as usize, q[1] as usize).map_or(k, |v| Known::Is(v > 0.5)),
            k => k,
        };
        let mut skin = super::skin::skin(&part, &there, u, still, &known, &rest).0;
        skin.par_iter_mut().enumerate().for_each(|(i, s)| {
            if let Some(f) = fine_at(i % pw, i / pw) {
                *s += (f - *s) * head([(i % pw) as f32 + 0.5, (i / pw) as f32 + 0.5])
            }
        });
        (skin, hangs)
    };
    let is_skin = |q: P| { let (x, y) = ((q[0] - x0) as i64, (q[1] - y0) as i64); if x < 0 || y < 0 || x >= pw as i64 || y >= ph as i64 { 0.0 } else { skin[y as usize * pw + x as usize] } };
    // ---- hair that shows below a hat
    let shows = match on {
        On::Hat(kind) if hw >= 24 && hh >= 24 => {
            let rows = |y: usize| (hy0 + y) * pw + hx0;
            let near = Picture { w: hw as u32, h: hh as u32, bgra: (0..hh).flat_map(|y| part.bgra[rows(y) * 4..][..hw * 4].iter().copied()).collect() };
            let here = Mask { w: hw as u32, h: hh as u32, v: (0..hh).flat_map(|y| there.v[rows(y)..][..hw].iter().copied()).collect() };
            let back = |q: P| [q[0] + hx0 as f32 + x0, q[1] + hy0 as f32 + y0];
            let at = |q: P| {
                let g = back(q);
                let (d, deep) = (place(g), depth(g, &face) / u);
                if d[1] < top - 0.1 && d[0].abs() < 1.7 {
                    if d[1] < top - 0.5 { Where::Crown } else { Where::Over }
                } else if (-0.3..chin * 0.85).contains(&d[1]) && (-0.9..-0.05).contains(&deep) {
                    Where::Side(d[1], d[0] > 0.0)
                } else if (chin * 0.85..chin + 1.5).contains(&d[1]) && (0.8..2.4).contains(&d[0].abs()) {
                    Where::Low
                } else if deep > 0.0 && (0.2..chin * 0.9).contains(&d[1]) {
                    Where::Face
                } else if (chin + 0.1..chin + 0.6).contains(&d[1]) && d[0].abs() < 0.6 {
                    Where::Chin
                } else {
                    Where::Else
                }
            };
            match hat::under(&near, &here, u, kind, &|q| is_skin(back(q)), &at) {
                Under::Bare => return one(p, faces, k, of, photo, who, true),
                Under::Hair(s) => Some(s),
                Under::None => None,
            }
        }
        _ => None,
    };
    let shown = |q: P| shows.as_ref().is_some_and(|s| s.hair([q[0] - hx0 as f32, q[1] - hy0 as f32]));
    let taken = shows.as_ref().is_some_and(|s| s.taken);
    // ---- the colours of hair (above the face, where somebody is and no skin)
    // (light itself is no hair: a window or the sky behind it, which the networks take for somebody)
    let white = |q: P| { let o = ((q[1] as u32).min(p.h - 1) * p.w + (q[0] as u32).min(p.w - 1)) as usize * 4; smooth(0.94, 0.985, p.bgra[o..o + 3].iter().min().copied().unwrap_or(0) as f32 / 255.0) };
    let crown: Vec<P> = (-16..=16).flat_map(|a| (0..24).map(move |d| (a, d))).map(|(a, d)| to(a as f32 * 0.1, -0.1 - d as f32 * 0.1)).filter(|q| seen(*q) > 0.9 && is_skin(*q) < 0.05 && depth(*q, &face) < 0.0 && white(*q) < 0.5).collect();
    // (what is on a head is none)
    let hair = (crown.len() >= 4 && !covered).then(|| typical(p, &crown, u * 0.03));
    // ---- a beard: below the nose and over the jaw, as thick as hairs of the colour of the hair (of who has none on the head: much darker than the cheeks) lie
    // there, and none of the colour of the cheeks. It is hair and no skin.
    let cheeks: Vec<P> = [-0.45f32, 0.45].iter().flat_map(|a| [0.4f32, 0.6].map(|d| to(*a, d))).filter(|q| is_skin(*q) > 0.8).collect();
    let cheek = (cheeks.len() >= 2).then(|| typical(p, &cheeks, u * 0.05));
    let beard: Vec<f32> = match &cheek {
        None => vec![0.0; pw * ph],
        Some(cheek) => {
            // (hairs make it rough: how much the light goes up and down from one pixel to the next, against how bright it is there; an edge of a
            // shade is rough along a line only)
            let l: Vec<f32> = (0..pw * ph).into_par_iter().map(|i| { let q = at(i); colour(p, q[0] as u32, q[1] as u32)[2] }).collect();
            let fine: Vec<f32> = l.iter().zip(box_mean(&l, pw, ph, 1)).map(|(a, b)| (a - b).abs()).collect();
            let r = ((u * 0.07) as usize).max(1);
            let rough: Vec<f32> = box_mean(&fine, pw, ph, r).into_iter().zip(box_mean(&l, pw, ph, r)).map(|(f, m)| f / (m + 0.03)).collect();
            // (and before the ears, where it goes over into the hair)
            let lower = |q: P| {
                let d = place(q);
                if d[1] > 0.65 { d[1] < chin + 0.6 && d[0].abs() < 1.6 && depth(q, &face) > if covered { 0.05 * u } else { -0.12 * u } } else if covered { false } else { d[1] > -0.2 && (0.8..1.7).contains(&d[0].abs()) && (-0.25 * u..0.3 * u).contains(&depth(q, &face)) }
            };
            let like: Vec<f32> = (0..pw * ph)
                .into_par_iter()
                .map(|i| {
                    let q = at(i);
                    if there.v[i] < 128 || !lower(q) {
                        return 0.0;
                    }
                    let c = colour(p, q[0] as u32, q[1] as u32);
                    let dark = c[2] / cheek.0[2].max(0.02);
                    // (skin in a shade is as smooth as in the light)
                    smooth(ROUGH.0, ROUGH.1, rough[i])
                        * match &hair {
                            Some(h) => smooth(3.0, 1.5, off(c, h)) * smooth(0.6, 0.4, dark),
                            None => smooth(0.45, 0.3, dark),
                        }
                })
                .collect();
            let mut beard: Vec<f32> = box_mean(&like, pw, ph, r).into_iter().map(|t| smooth(0.2, 0.42, t)).collect();
            let lip = f.part(&lm::LIPS).iter().map(|q| place(*q)[1]).fold(0.0, f32::max);
            // (a beard or a moustache is a piece as large as a moustache at the least: a darker spot of a stubble is none)
            let mut seen = vec![false; pw * ph];
            for i in 0..pw * ph {
                if seen[i] || beard[i] < 0.5 {
                    continue;
                }
                let (mut piece, mut todo) = (vec![i], vec![i]);
                seen[i] = true;
                while let Some(j) = todo.pop() {
                    let (x, y) = (j % pw, j / pw);
                    for (ok, n) in [(x > 0, j.wrapping_sub(1)), (x + 1 < pw, j + 1), (y > 0, j.wrapping_sub(pw)), (y + 1 < ph, j + pw)] {
                        if ok && !seen[n] && beard[n] >= 0.5 {
                            seen[n] = true;
                            piece.push(n);
                            todo.push(n)
                        }
                    }
                }
                // (and one that begins below the chin is the shade of it)
                let from = || piece.iter().map(|j| place(at(*j))[1]).fold(f32::MAX, f32::min);
                if (piece.len() as f32) < 0.25 * u * u || photo && from() > lip + CHIN {
                    // (with its soft rim)
                    let (x0, x1, y0, y1) = piece.iter().fold((pw, 0, ph, 0), |(a, b, c, d), j| (a.min(j % pw), b.max(j % pw), c.min(j / pw), d.max(j / pw)));
                    let m = r + 1;
                    for y in y0.saturating_sub(m)..(y1 + m + 1).min(ph) {
                        for x in x0.saturating_sub(m)..(x1 + m + 1).min(pw) {
                            beard[y * pw + x] = 0.0
                        }
                    }
                }
            }
            beard
        }
    };
    let skin: Vec<f32> = skin.iter().zip(&beard).map(|(s, b)| s * (1.0 - b)).collect();
    let skin_of = |skin: &[f32], out: &mut Mask| {
        // of a face: down to the jaw, and beside it the ears
        let face_of = |q: P, d: P| smooth(-0.03 * u, 0.02 * u, depth(q, &face)).max(smooth(1.0, 0.85, d[1]) * smooth(2.0, 1.8, d[0].abs()));
        for i in (0..pw * ph).filter(|i| skin[*i] > 0.0) {
            let q = at(i);
            let (x, y) = (q[0] as u32, q[1] as u32);
            if x < p.w && y < p.h {
                let s = skin[i] * (1.0 - features.at(p, q)) * if of == Subject::FaceSkin { face_of(q, place(q)) } else { mine.map_or(1.0, |m| { let a = m.v[(y * p.w + x) as usize]; if a < 127 { (a as f32 / 127.0).max(my_face(q)) } else { 1.0 } }) };
                out.v[(y * p.w + x) as usize] = (s * 255.0).round() as u8
            }
        }
    };
    if matches!(of, Subject::FaceSkin | Subject::Skin) && !taken {
        skin_of(&skin, &mut out);
        return Ok(out);
    }
    // (hair that was taken for skin)
    let bald: Vec<f32> = match shows.as_ref().filter(|_| taken) {
        Some(s) => skin.iter().enumerate().map(|(i, v)| if s.no_skin([(i % pw) as f32 - hx0 as f32, (i / pw) as f32 - hy0 as f32]) { 0.0 } else { *v }).collect(),
        None => vec![],
    };
    let with_skin = if taken { &bald } else { &skin };
    // ---- how much every place is hair: what is no skin, and beside the face and below it by its looks (`super::tresses`)
    // (what is thought to be of somebody else is theirs, unless it is near and looks more like this hair than like anything else)
    let wide = anybody.map(|mut m| {
        m.v.par_iter_mut().zip(&there.v).enumerate().for_each(|(i, (v, t))| *v = if *v > *t && head(f, at(i)) < THEIRS + OVER { left(i, *v).max(*t) } else { *t });
        m
    });
    let wide = wide.as_ref().unwrap_or(&there);
    // (as large as heads are, with short hair on them; from the side the eyes are nearer together, and most of it is behind them)
    let back = face.iter().map(|q| place(*q)[0]).sum::<f32>();
    let head_is = |d: P| (d[0] / if d[0] * back > 0.0 { 1.7 * side * side } else { 1.7 }).hypot((d[1] + 0.7) / (1.8 * side)) < 1.0;
    let what = |q: P| {
        let g = [q[0] + x0, q[1] + y0];
        let d = place(g);
        // (of clothes much more is looked at than where hair may be)
        if d[1] > chin + 5.0 || d[0].abs() > 5.4 * side {
            return Place::Far;
        }
        let deep = depth(g, &face) / u;
        // (the farther down the less, and before the throat less still)
        let throat = smooth(chin - 0.2, chin + 0.1, d[1]);
        let a = -3.0 * smooth(chin, 0.2, d[1]) + (d[1] - chin).clamp(0.0, 4.0) + 3.0 * smooth(0.75, 0.5, d[0].abs()) * throat;
        let worn = d[1] > chin + 0.8 && (1.3..2.6).contains(&d[0].abs()) || d[1] > chin + 2.2;
        if seen(g) < 0.3 && deep < 0.0 {
            return Place::Maybe(3.0 + (d[1] - chin).clamp(0.0, 4.0));
        }
        if shown(q) {
            Place::Hair
        } else if features.has(g) {
            Place::Never
        } else if d[1] > -0.5 && d[1] < chin + 0.1 && d[0].abs() < 1.6 && deep > 0.0 {
            // within the face it is none (glasses, a beard), but it may hang over its edge
            if deep > 0.3 || d[1] > 0.9 { Place::Never } else { Place::Maybe(2.0 + 20.0 * deep) }
        } else if shows.is_some() && (d[1] < -0.2 || d[1] < 0.2 && d[0].abs() > 1.6) {
            // (a hat is worn)
            Place::Worn(if matches!(on, On::Hat(k) if k.plain) { 4.0 } else { 1.0 })
        } else if head_is(d) && (d[1] < top + 0.2 || d[1] < -0.2 || d[0].abs() > 1.0 && d[1] < 0.2) || !photo && d[1] < 0.7 {
            // (in film all that is no skin as far down as the mouth: what is asked anew in every frame comes and goes)
            Place::Hair
        } else if d[1] < 0.2 {
            Place::Away
        } else if worn {
            Place::Worn(a)
        } else if throat > 0.0 && d[0].abs() < 1.0 {
            Place::Throat(a, smooth(1.0, 0.6, d[0].abs()) * throat)
        } else {
            Place::Maybe(a)
        }
    };
    let tresses = if covered && shows.is_none() { None } else { super::tresses::hair(&part, wide, with_skin, u, side > 1.3, &what) };
    let alike = tresses.as_ref().is_none_or(|t| t.alike);
    let mut v: Vec<f32> = match &tresses {
        Some(t) => (0..pw * ph).into_par_iter().map(|i| if t.v[i] > 0.0 { wide.v[i] as f32 / 255.0 * (1.0 - with_skin[i]) * (1.0 - white(at(i))) * t.v[i] } else { 0.0 }).collect(),
        None => vec![0.0; pw * ph],
    };
    // clothes that look like it are none: it goes on below the chin where it hangs beside the jaw from beside the ears, which a dark collar or hood does not, nor a beard
    let v_at = |a: f32, d: f32| { let q = to(a, d); let (x, y) = ((q[0] - x0) as i64, (q[1] - y0) as i64); if x < 0 || y < 0 || x >= pw as i64 || y >= ph as i64 { 0.0 } else { let i = y as usize * pw + x as usize; v[i] * (1.0 - beard[i]) } };
    let long = [-1.0f32, 1.0].iter().any(|s| {
        let beside = [1.25f32, 1.5].iter().flat_map(|a| [0.55f32, 0.7, 0.85].map(|d| v_at(s * a, chin * d))).filter(|v| *v > 0.5).count();
        let from = [1.25f32, 1.5, 1.8, 2.1].iter().flat_map(|a| [0.3f32, 0.6].map(|d| v_at(s * a, d))).filter(|v| *v > 0.5).count();
        beside >= 4 && from >= 2
    });
    let long = long || hangs;
    // (and in film what is not long ends there: what is behind a neck would come and go)
    if !long && (alike || !photo) {
        v.par_iter_mut().enumerate().for_each(|(i, v)| *v *= smooth(chin * 0.75, chin * 0.6, place(at(i))[1]))
    }
    // ---- what goes on from over the forehead
    let k = ((u * 0.05) as usize).max(1);
    let (gw, gh) = (pw.div_ceil(k), ph.div_ceil(k));
    let mut on = vec![false; gw * gh];
    let cell = |g: usize| { let (x, y) = ((g % gw * k + k / 2).min(pw - 1), (g / gw * k + k / 2).min(ph - 1)); y * pw + x };
    // (a strand is thinner than a cell; in film what hangs on one would come and go)
    let most: Vec<f32> = (0..gw * gh).into_par_iter().map(|g| if !photo { v[cell(g)] } else { let (x, y) = (g % gw * k, g / gw * k); (y..(y + k).min(ph)).flat_map(|b| (x..(x + k).min(pw)).map(move |a| (a, b))).map(|(a, b)| v[b * pw + a]).fold(0.0, f32::max) }).collect();
    let mut todo: Vec<usize> = (0..gw * gh).filter(|g| v[cell(*g)] > 0.6 && if shows.is_some() { let i = cell(*g); shown([(i % pw) as f32, (i / pw) as f32]) } else { let d = place(at(cell(*g))); head_is(d) && (d[1] < top + 0.2 || d[0].abs() > 1.0 && d[1] < 0.2) }).collect();
    todo.iter().for_each(|g| on[*g] = true);
    // (short hair goes on below the eyes only where more of it lies above: what else is dark beside a neck is a collar, a hood or the wall)
    while let Some(g) = todo.pop() {
        let (x, y) = (g % gw, g / gw);
        for (ok, n) in [(x > 0, g.wrapping_sub(1)), (x + 1 < gw, g + 1), (y > 0, g.wrapping_sub(gw)), (y + 1 < gh, g + gw)] {
            if ok && !on[n] && most[n] > 0.45 && (long || { let (a, b) = (place(at(cell(g)))[1], place(at(cell(n)))[1]); b < 0.2 || (b - a) * u > 0.2 * k as f32 }) {
                on[n] = true;
                todo.push(n)
            }
        }
    }
    // and what does not hang together with it but is as near as a tail behind a neck: where nothing that is worn looks like it (what is black may be anything; in
    // film it would come and go)
    if let Some(t) = tresses.as_ref().filter(|t| photo && !t.alike && hair.as_ref().is_some_and(|h| h.0[2] > BLACK)) {
        let round = |g: usize, r: f32, is: &dyn Fn(usize) -> bool| { let (x, y, r) = (g % gw, g / gw, ((r * u / k as f32).ceil() as usize).max(1)); (y.saturating_sub(r)..=(y + r).min(gh - 1)).any(|b| (x.saturating_sub(r)..=(x + r).min(gw - 1)).any(|a| is(b * gw + a))) };
        let tail = |piece: &Vec<usize>| {
            let place = |g: &usize| place(at(cell(*g)));
            let clear = || piece.iter().filter(|g| { let i = cell(**g); t.clear(i % pw, i / pw) }).count() * 2 > piece.len();
            // (from beside the head or the neck, not before it, and from higher up than any collar is)
            (piece.len() * k * k) as f32 > 0.03 * u * u && piece.iter().any(|g| place(g)[1] < chin * 0.65) && piece.iter().all(|g| { let d = place(g); d[0].abs() > 0.5 || d[1] < chin }) && clear()
        };
        // (from behind the neck: beside its skin)
        let behind = |piece: &[usize]| piece.iter().any(|g| { let d = place(at(cell(*g))); d[1] > 0.5 && d[1] < chin + 0.8 && round(*g, NAPE, &|n| skin[cell(n)] > 0.5) });
        let mut rest: Vec<Vec<usize>> = pieces(gw, gh, &|g| most[g] > 0.45 && !on[g]).into_iter().filter(tail).collect();
        loop {
            let (more, left): (Vec<_>, Vec<_>) = rest.into_iter().partition(|v| behind(v) || v.iter().any(|g| round(*g, TAIL, &|n| on[n])));
            rest = left;
            if more.is_empty() {
                break;
            }
            more.into_iter().flatten().for_each(|g| on[g] = true)
        }
    }
    let joined = |i: usize| { let (x, y) = (i % pw / k, i / pw / k); (y.saturating_sub(1)..=(y + 1).min(gh - 1)).any(|b| (x.saturating_sub(1)..=(x + 1).min(gw - 1)).any(|a| on[b * gw + a])) };
    let hair_at: Vec<f32> = (0..pw * ph).into_par_iter().map(|i| if v[i] > 0.0 && joined(i) { v[i] } else { 0.0 }.max(beard[i] * there.v[i] as f32 / 255.0)).collect();
    // (of a photo the edges are laid here, as wide as the face is large; of film after they are steadied)
    let mut hair_at = hair_at;
    if photo && of == Subject::Hair {
        hair_at = super::edges::laid(&part, &super::edges::laid(&part, &hair_at, EDGE * u), EDGE * u);
        // (a beard is all of it, with the skin that is seen between its hairs)
        hair_at.par_iter_mut().enumerate().for_each(|(i, v)| *v = v.max(beard[i] * there.v[i] as f32 / 255.0))
    }
    if of == Subject::Skin {
        let left: Vec<f32> = skin.iter().zip(&hair_at).map(|(s, h)| s * (1.0 - h)).collect();
        skin_of(&left, &mut out);
        return Ok(out);
    }
    // ----
    let mut high = vec![];
    for i in 0..pw * ph {
        let q = at(i);
        let (x, y) = (q[0] as u32, q[1] as u32);
        if x >= p.w || y >= p.h {
            continue;
        }
        let n = (y * p.w + x) as usize;
        let s = if of == Subject::Hair {
            hair_at[i]
        } else {
            let a = mine.map_or(there.v[i], |m| m.v[n]) as f32 / 255.0;
            let d = place(q);
            // (what is on a head is worn too, and the sleeve of an arm that is held up)
            let up = if covered {
                if d[0].abs() > 2.0 || d[1] > chin + 0.3 || d[1] < -0.7 { 1.0 } else { 1.0 - features.at(p, q).max(smooth(0.05, 0.25, depth(q, &face) / u) * smooth(-0.5, -0.3, d[1])) }
            } else if d[1] < chin + 0.8 && d[0].abs() > ASIDE {
                smooth(ASIDE, ASIDE + 0.4, d[0].abs()) * smooth(ARM, ARM * 0.7, arm(q))
            } else {
                0.0
            };
            if a <= 0.02 || d[1] < chin - 0.2 && up <= 0.0 {
                continue;
            }
            if d[1] < chin - 0.2 && !covered {
                high.push(i)
            }
            // hands, arms and the neck are skin
            a * (1.0 - skin[i]) * (1.0 - hair_at[i]) * smooth(chin - 0.1, chin + 0.35, d[1] + 0.12 * d[0] * d[0]).max(up)
        };
        out.v[n] = (s * 255.0).round() as u8
    }
    // (a few hairs are none: there is no hair)
    if photo && of == Subject::Hair && out.v.iter().map(|v| *v as u64).sum::<u64>() as f32 / 255.0 < FEW * u * u {
        return Ok(Mask::empty(p.w, p.h));
    }
    // (between the fingers of a hand that is held up nothing is worn)
    if !high.is_empty() {
        let mut on = vec![false; pw * ph];
        let of = |i: usize| (y0 as usize + i / pw) * p.w as usize + x0 as usize + i % pw;
        // (nor along its edge)
        let worn: Vec<f32> = (0..pw * ph).map(|i| out.v.get(of(i)).map_or(0.0, |v| *v as f32 / 255.0)).collect();
        let wide = box_mean(&worn, pw, ph, ((u * 0.15) as usize).max(1));
        high.iter().for_each(|i| out.v[of(*i)] = (worn[*i] * smooth(0.3, 0.5, wide[*i]) * 255.0) as u8);
        high.iter().filter(|i| out.v[of(**i)] > 40).for_each(|i| on[*i] = true);
        for v in pieces(pw, ph, &|i| on[i]).into_iter().filter(|v| (v.len() as f32) < FINGERS * u * u) {
            // (a piece of a sleeve goes on below)
            if v.iter().all(|i| place(at(*i))[1] < chin - 0.3) {
                v.into_iter().for_each(|i| out.v[of(i)] = 0)
            }
        }
    }
    Ok(out)
}
/// What hangs together of a field, piece by piece.
pub(super) fn pieces(w: usize, h: usize, is: &dyn Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let (mut seen, mut out) = (vec![false; w * h], vec![]);
    for i in 0..w * h {
        if seen[i] || !is(i) {
            continue;
        }
        seen[i] = true;
        let (mut piece, mut todo) = (vec![], vec![i]);
        while let Some(g) = todo.pop() {
            piece.push(g);
            let (x, y) = (g % w, g / w);
            for (ok, n) in [(x > 0, g.wrapping_sub(1)), (x + 1 < w, g + 1), (y > 0, g.wrapping_sub(w)), (y + 1 < h, g + w)] {
                if ok && !seen[n] && is(n) {
                    seen[n] = true;
                    todo.push(n)
                }
            }
        }
        out.push(piece)
    }
    out
}
/// The mean of a field over a square of 2r+1 around every place (what lies outside counts as none).
fn box_mean(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut s = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0f64;
        for x in 0..w {
            row += v[y * w + x] as f64;
            s[(y + 1) * (w + 1) + x + 1] = s[y * (w + 1) + x + 1] + row
        }
    }
    let n = ((2 * r + 1) * (2 * r + 1)) as f64;
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (a, b, c, d) = (x.saturating_sub(r), y.saturating_sub(r), (x + r + 1).min(w), (y + r + 1).min(h));
            ((s[d * (w + 1) + c] - s[b * (w + 1) + c] - s[d * (w + 1) + a] + s[b * (w + 1) + a]) / n) as f32
        })
        .collect()
}
