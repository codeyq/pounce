//! Skin, hair and clothes of people. The system tells who somebody is from what is behind them, and where a face is; what of the rest is skin is the smallest cut
//! (`super::skin`), hair is what else lies over the forehead and goes on from there, and what is left below the chin is worn.
use super::parts::{Face, Features, P, add, colour, depth, smooth, typical};
use super::skin::Known;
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
/// How far from where it is thought to be the edge of hair may lie, in distances of the eyes.
const EDGE: f32 = 0.12;
/// How far a colour is from others, in their spreads.
fn off(c: [f32; 3], of: &([f32; 3], [f32; 3])) -> f32 {
    let (m, s) = of;
    let d = [0, 1].map(|k| (c[k] - m[k]) / (s[k] * 2.5 + 0.02));
    // (brightness says less: hair shines)
    let l = ((c[2] + 0.04) / (m[2] + 0.04)).ln() / ((s[2] / (m[2] + 0.04)) * 2.0 + 0.45);
    (d[0] * d[0] + d[1] * d[1] + l * l).sqrt()
}
/// One mask per face.
pub(super) fn find(p: &Picture, of: Subject, photo: bool) -> Result<Vec<Mask>> {
    let faces = lm::look(p)?;
    // (everybody in the photo, when that is asked)
    let who = std::cell::OnceCell::new();
    let all = || who.get_or_init(|| super::photo::each(p).unwrap_or_default()).as_slice();
    let faces: Vec<Face> = faces.iter().map(|f| Face::of(f, p.w as f32, p.h as f32)).collect();
    (0..faces.len()).map(|k| one(p, &faces, k, of, photo, &all)).collect()
}
fn one<'a>(p: &Picture, faces: &[Face], k: usize, of: Subject, photo: bool, who: &dyn Fn() -> &'a [Mask]) -> Result<Mask> {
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
    // ---- what is looked at: the head and the shoulders of somebody, or all of them
    let eyes = [f.eyes[0] / w, f.eyes[1] / h];
    let find = || who().iter().filter(|m| m.at(eyes) > 0.5).min_by(|a, b| a.area().total_cmp(&b.area()));
    let mut mine = if others || matches!(of, Subject::Clothes | Subject::Skin) { find() } else { None };
    let (l, t, r, b) = match of {
        Subject::Hair => (3.2, top.abs() + 2.2, 3.2, chin + 5.0),
        Subject::FaceSkin => (2.6, top.abs() + 2.2, 2.6, chin + 1.8),
        _ => (10.0, top.abs() + 2.2, 10.0, 36.0),
    };
    let corners = [to(-l, -t), to(r, -t), to(-l, b), to(r, b)];
    let e = |k: usize, m: fn(f32, f32) -> f32, s: f32| corners.iter().map(|q| q[k]).fold(s, m);
    let (x0, x1) = (e(0, f32::min, f32::MAX).clamp(0.0, w - 1.0).floor(), e(0, f32::max, f32::MIN).clamp(1.0, w).ceil());
    let (y0, y1) = (e(1, f32::min, f32::MAX).clamp(0.0, h - 1.0).floor(), e(1, f32::max, f32::MIN).clamp(1.0, h).ceil());
    let mut out = Mask::empty(p.w, p.h);
    if x1 - x0 < 24.0 || y1 - y0 < 24.0 {
        return Ok(out);
    }
    let part = p.crop(&Box2::new(x0 / w, y0 / h, (x1 - x0) / w, (y1 - y0) / h));
    let mut there = Mask::of(&PersonSegmenter::new(Level::Accurate).next(&part)?, part.w, part.h);
    // (what it misses of them the network has that sees people one by one)
    let here = [(f.eyes[0] - x0) / part.w as f32, (f.eyes[1] - y0) / part.h as f32];
    for m in apple::instance_masks(&part, Instances::Person)?.iter().map(|m| Mask::of(m, part.w, part.h)).filter(|m| m.at(here) > 0.5) {
        there.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b))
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
        mine = mine.or_else(find);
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
    if others {
        let head = |f: &Face, q: P| super::away(q, add(f.eyes, f.down, -0.6), add(f.eyes, f.down, 1.2)) / f.unit();
        there.v.par_iter_mut().enumerate().filter(|x| *x.1 > 0).for_each(|(i, v)| {
            let q = at(i);
            // (of those who are near enough)
            let other = (0..faces.len()).filter(|n| *n != k && (q[0] - faces[*n].eyes[0]).abs().max((q[1] - faces[*n].eyes[1]).abs()) < 4.0 * faces[*n].unit()).map(|n| head(&faces[n], q)).fold(f32::MAX, f32::min);
            if other < THEIRS * 1.1 {
                *v = (*v as f32 * smooth(0.95, 1.05, other / head(f, q).max(1e-3)).max(smooth(THEIRS, THEIRS * 1.1, other))) as u8
            }
        })
    }
    let seen = |q: P| { let (x, y) = ((q[0] - x0) as i64, (q[1] - y0) as i64); if x < 0 || y < 0 || x >= pw as i64 || y >= ph as i64 { 0.0 } else { there.v[y as usize * pw + x as usize] as f32 / 255.0 } };
    // ---- what is skin: sure of the cheeks, and of the rim of the head and the shoulders that they are none (unless they look the same)
    let features = Features::of(p, f);
    let crown: Vec<f32> = (0..pw).map(|x| (0..ph).find(|y| there.v[y * pw + x] > 127).map_or(f32::MAX, |y| y as f32)).collect();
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
            Known::Ear
        } else if d[1] < -0.2 && depth(g, &face) < 0.0 {
            Known::Crown
        } else if d[1] < chin {
            if depth(g, &face) > -0.15 * u { Known::Above } else { Known::Beside }
        } else if d[1] < chin + 0.9 && d[0].abs() < 0.85 {
            Known::Throat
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
    let skin = if (hw * hh) as f32 > 0.8 * (pw * ph) as f32 || hw < 24 || hh < 24 {
        super::skin::skin(&part, &there, u, &known, &rest)
    } else {
        let rows = |y: usize| (hy0 + y) * pw + hx0;
        let near = Picture { w: hw as u32, h: hh as u32, bgra: (0..hh).flat_map(|y| part.bgra[rows(y) * 4..][..hw * 4].iter().copied()).collect() };
        let here = Mask { w: hw as u32, h: hh as u32, v: (0..hh).flat_map(|y| there.v[rows(y)..][..hw].iter().copied()).collect() };
        let back = |q: P| [q[0] + hx0 as f32, q[1] + hy0 as f32];
        let fine = super::skin::skin(&near, &here, u, &|q| known(back(q)), &|q| rest(back(q)));
        let fine_at = |x: usize, y: usize| if (hx0..hx1).contains(&x) && (hy0..hy1).contains(&y) { Some(fine[(y - hy0) * hw + x - hx0]) } else { None };
        let head = |q: P| { let d = place([q[0] + x0, q[1] + y0]); smooth(chin + 1.5, chin + 1.0, d[1]) * smooth(2.5, 2.1, d[0].abs()) };
        let known = |q: P| match known(q) {
            Known::Skin => Known::Skin,
            k if head(q) > 0.5 => fine_at(q[0] as usize, q[1] as usize).map_or(k, |v| Known::Is(v > 0.5)),
            k => k,
        };
        let mut skin = super::skin::skin(&part, &there, u, &known, &rest);
        skin.par_iter_mut().enumerate().for_each(|(i, s)| {
            if let Some(f) = fine_at(i % pw, i / pw) {
                *s += (f - *s) * head([(i % pw) as f32 + 0.5, (i / pw) as f32 + 0.5])
            }
        });
        skin
    };
    let is_skin = |q: P| { let (x, y) = ((q[0] - x0) as i64, (q[1] - y0) as i64); if x < 0 || y < 0 || x >= pw as i64 || y >= ph as i64 { 0.0 } else { skin[y as usize * pw + x as usize] } };
    // ---- the colours of hair (above the face, where somebody is and no skin) and of what is worn (below the neck)
    // (light itself is no hair: a window or the sky behind it, which the networks take for somebody)
    let white = |q: P| { let o = ((q[1] as u32).min(p.h - 1) * p.w + (q[0] as u32).min(p.w - 1)) as usize * 4; smooth(0.94, 0.985, p.bgra[o..o + 3].iter().min().copied().unwrap_or(0) as f32 / 255.0) };
    let crown: Vec<P> = (-16..=16).flat_map(|a| (0..24).map(move |d| (a, d))).map(|(a, d)| to(a as f32 * 0.1, -0.1 - d as f32 * 0.1)).filter(|q| seen(*q) > 0.9 && is_skin(*q) < 0.05 && depth(*q, &face) < 0.0 && white(*q) < 0.5).collect();
    let hair = (crown.len() >= 4).then(|| typical(p, &crown, u * 0.03));
    let body: Vec<P> = [-1.0f32, 0.0, 1.0].iter().flat_map(|a| [1.6f32, 2.3].map(|d| to(*a, chin + d))).filter(|q| seen(*q) > 0.9 && is_skin(*q) < 0.2).collect();
    let worn = (body.len() >= 2).then(|| typical(p, &body, u * 0.2));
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
                if d[1] > 0.65 { d[1] < chin + 0.6 && d[0].abs() < 1.6 && depth(q, &face) > -0.12 * u } else { d[1] > -0.2 && (0.8..1.7).contains(&d[0].abs()) && (-0.25 * u..0.3 * u).contains(&depth(q, &face)) }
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
                if (piece.len() as f32) < 0.25 * u * u {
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
    if matches!(of, Subject::FaceSkin | Subject::Skin) {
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
        return Ok(out);
    }
    // ---- how much every place is hair: what is no skin, and below the chin by its colour
    let says = |i: usize| -> f32 {
        let a = there.v[i] as f32 / 255.0 * (1.0 - skin[i]) * (1.0 - white(at(i)));
        let Some(hair) = hair.as_ref().filter(|_| a > 0.02) else { return 0.0 };
        let q = at(i);
        let d = place(q);
        let low = smooth(0.7, chin, d[1]);
        if low <= 0.0 {
            return a;
        }
        let c = colour(p, q[0] as u32, q[1] as u32);
        let mine = off(c, hair);
        // clothes are asked below the chin alone: black hair over a black coat is told by where it is
        let other = worn.as_ref().filter(|_| d[1] > chin + 0.2).map_or(1.8, |w| off(c, w) * 1.15);
        let own = smooth(-0.6, 0.6, other - mine - 0.6 * (d[1] - chin - 0.5).max(0.0)) * smooth(4.2, 2.6, mine);
        a * (1.0 + (own - 1.0) * low)
    };
    let mut v: Vec<f32> = (0..pw * ph).into_par_iter().map(says).collect();
    // within the face it is none: glasses, a beard
    v.par_iter_mut().enumerate().for_each(|(i, v)| {
        let q = at(i);
        let d = place(q);
        if *v > 0.0 && d[1] > -0.5 && d[1] < chin + 0.1 && d[0].abs() < 1.6 {
            *v *= smooth(0.06 * u, -0.04 * u, depth(q, &face))
        }
    });
    // it goes on below the chin where it hangs beside the jaw from beside the ears: a dark collar or hood does not, nor does a beard
    let v_at = |a: f32, d: f32| { let q = to(a, d); let (x, y) = ((q[0] - x0) as i64, (q[1] - y0) as i64); if x < 0 || y < 0 || x >= pw as i64 || y >= ph as i64 { 0.0 } else { let i = y as usize * pw + x as usize; v[i] * (1.0 - beard[i]) } };
    let long = [-1.0f32, 1.0].iter().any(|s| {
        let beside = [1.25f32, 1.5].iter().flat_map(|a| [0.55f32, 0.7, 0.85].map(|d| v_at(s * a, chin * d))).filter(|v| *v > 0.5).count();
        let from = [1.25f32, 1.5, 1.8, 2.1].iter().flat_map(|a| [0.3f32, 0.6].map(|d| v_at(s * a, d))).filter(|v| *v > 0.5).count();
        beside >= 4 && from >= 2
    });
    if !long {
        v.par_iter_mut().enumerate().for_each(|(i, v)| *v *= smooth(chin * 0.75, chin * 0.6, place(at(i))[1]))
    }
    // ---- what goes on from over the forehead
    let k = ((u * 0.05) as usize).max(1);
    let (gw, gh) = (pw.div_ceil(k), ph.div_ceil(k));
    let mut on = vec![false; gw * gh];
    let cell = |g: usize| { let (x, y) = ((g % gw * k + k / 2).min(pw - 1), (g / gw * k + k / 2).min(ph - 1)); y * pw + x };
    let mut todo: Vec<usize> = (0..gw * gh).filter(|g| v[cell(*g)] > 0.6 && { let d = place(at(cell(*g))); d[1] < top + 0.2 || (d[0].abs() > 1.0 && d[1] < 0.2) }).collect();
    todo.iter().for_each(|g| on[*g] = true);
    // (short hair goes on below the eyes only where more of it lies above: what else is dark beside a neck is a collar, a hood or the wall)
    while let Some(g) = todo.pop() {
        let (x, y) = (g % gw, g / gw);
        for (ok, n) in [(x > 0, g.wrapping_sub(1)), (x + 1 < gw, g + 1), (y > 0, g.wrapping_sub(gw)), (y + 1 < gh, g + gw)] {
            if ok && !on[n] && v[cell(n)] > 0.45 && (long || { let (a, b) = (place(at(cell(g)))[1], place(at(cell(n)))[1]); b < 0.2 || (b - a) * u > 0.2 * k as f32 }) {
                on[n] = true;
                todo.push(n)
            }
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
    // ----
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
            if a <= 0.02 || d[1] < chin - 0.2 {
                continue;
            }
            // hands, arms and the neck are skin
            a * (1.0 - skin[i]) * (1.0 - hair_at[i]) * smooth(chin - 0.1, chin + 0.35, d[1] + 0.12 * d[0] * d[0])
        };
        out.v[n] = (s * 255.0).round() as u8
    }
    Ok(out)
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
