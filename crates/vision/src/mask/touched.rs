//! The thing that a stroke goes over roughly: one that the system tells from what is around it, or else what has the colours that are under the stroke and not those
//! around it, as far as an edge (Rother, Kolmogorov, Blake, "GrabCut", SIGGRAPH 2004).
use super::{Mask, edges, kept};
use crate::apple::{self, Instances};
use crate::frames::{Ctl, Picture, View};
use crate::geom::Box2;
use crate::heal::{cut::Cut, far};
use pn_base::*;
use rayon::prelude::*;

/// A stroke that stands for a thing: it goes over all of it, and `kept` (as `Kept::read` reads it) says where the thing is.
#[derive(Clone, Debug, PartialEq)]
pub struct Touched {
    pub points: Vec<[f32; 2]>,
    pub radius: f32,
    pub kept: String,
    /// The share of the photo that it is.
    pub covers: f32,
}
/// What was painted: places of the photo.
struct Over<'a> {
    points: &'a [[f32; 2]],
    radius: f32,
    aspect: f32,
    /// It goes around something: what it encloses is meant.
    around: bool,
    /// A press.
    dot: bool,
}
impl Over<'_> {
    fn new(points: &[[f32; 2]], radius: f32, aspect: f32) -> Over<'_> {
        let d = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]) * aspect).hypot(a[1] - b[1]);
        let long: f32 = points.windows(2).map(|v| d(v[0], v[1])).sum();
        let ends = points.first().zip(points.last()).map_or(0.0, |(a, b)| d(*a, *b));
        let across = points.iter().map(|p| d(*p, points[0])).fold(0.0, f32::max);
        Over { points, radius, aspect, around: points.len() > 5 && across > radius * 4.0 && ends < (long * 0.15).max(radius * 2.0), dot: across < radius * 0.5 }
    }
    /// How far a place is from it: below 0 inside.
    fn far(&self, q: [f32; 2]) -> f32 {
        let d = far(self.points, q, self.aspect);
        if self.around && inside(self.points, q) { -d - self.radius } else { d - self.radius }
    }
    fn bounds(&self) -> Box2 {
        let e = |k: usize, f: fn(f32, f32) -> f32| self.points.iter().map(|p| p[k]).fold(self.points[0][k], f);
        let (rx, ry) = (self.radius / self.aspect, self.radius);
        let (x0, y0, x1, y1) = ((e(0, f32::min) - rx).max(0.0), (e(1, f32::min) - ry).max(0.0), (e(0, f32::max) + rx).min(1.0), (e(1, f32::max) + ry).min(1.0));
        Box2::new(x0, y0, x1 - x0, y1 - y0)
    }
}
fn inside(v: &[[f32; 2]], q: [f32; 2]) -> bool {
    let mut on = false;
    let mut j = v.len() - 1;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[j]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
            on = !on
        }
        j = i
    }
    on
}
/// As much around a box as `m` heights of the photo.
fn wider(b: &Box2, m: f32, aspect: f32) -> Box2 {
    let (x0, y0, x1, y1) = ((b.x - m / aspect).max(0.0), (b.y - m).max(0.0), (b.x + b.w + m / aspect).min(1.0), (b.y + b.h + m).min(1.0));
    Box2::new(x0, y0, x1 - x0, y1 - y0)
}
/// Where a part of the photo lies in it: places of its pixels.
fn lies(p: &Picture, area: &Box2, part: &Picture) -> Box2 {
    let (w, h) = (p.w as f32, p.h as f32);
    Box2::new((area.x * w).floor() / w, (area.y * h).floor() / h, part.w as f32 / w, part.h as f32 / h)
}
/// Whether a stroke is a press (`aspect`: width of the photo over its height).
pub fn is_press(points: &[[f32; 2]], radius: f32, aspect: f32) -> bool {
    !points.is_empty() && Over::new(points, radius, aspect).dot
}
/// So large a photo is looked at for a press, as a film is; what is found is laid on the edges of the photo as large as it is.
const LOOKS: u32 = 1024;
/// The thing on a photo that is meant by a press or a stroke (shares of the photo; its radius in heights). A press is one in a film (`find`: a rider is not the horse), and where that has nothing
/// (a thing that stands out only when it is looked at from nearer by), as a stroke: what it is over (`touched`). None: nothing stands out there.
pub fn thing(p: &Picture, points: &[[f32; 2]], radius: f32) -> Result<Option<Touched>> {
    if pressable(p, points, radius) && let Some(t) = pressed(p, points[0])? {
        return Ok(Some(t));
    }
    touched(p, points, radius)
}
fn pressable(p: &Picture, points: &[[f32; 2]], radius: f32) -> bool {
    p.w >= 32 && p.h >= 32 && is_press(points, radius, p.w as f32 / p.h as f32)
}
/// Two results of a press of which less than this is the same are two things that can be meant there.
const OTHER: f32 = 0.8;
/// All that can be meant by a press on a photo, the likeliest first (`thing`): what it is in a film, and what it is over as a stroke, where that is another thing. The two fail at different things
/// (the one at one of many that are alike, the other at what touches something else), and no mask says whether it is the right one: so whoever pressed chooses. A stroke means one.
pub fn things(p: &Picture, points: &[[f32; 2]], radius: f32) -> Result<Vec<Touched>> {
    if !pressable(p, points, radius) {
        return Ok(touched(p, points, radius)?.into_iter().collect());
    }
    // (each asks the system for other things; side by side they take as long as the slower one)
    let (first, other) = rayon::join(|| pressed(p, points[0]), || touched(p, points, radius));
    let (first, other) = (first?, other?);
    let another = match (&first, &other) {
        (Some(a), Some(b)) => alike(&a.kept, &b.kept) < OTHER,
        _ => true,
    };
    Ok(first.into_iter().chain(other.filter(|_| another)).collect())
}
/// How much of two things (as `Touched::kept` says where they are) is the same: of all that either is, what both are.
pub fn alike(a: &str, b: &str) -> f32 {
    const N: usize = 240;
    let (Some(a), Some(b)) = (kept::Kept::read(a), kept::Kept::read(b)) else { return 0.0 };
    let (u, v) = (a.area(), b.area());
    let all = u.union(&v);
    let at = |k: &kept::Kept, r: &Box2, q: [f32; 2]| q[0] >= r.x && q[1] >= r.y && q[0] <= r.x + r.w && q[1] <= r.y + r.h && k.at(q) > 0.5;
    let (both, any) = (0..N * N)
        .into_par_iter()
        .map(|i| {
            let q = [all.x + all.w * ((i % N) as f32 + 0.5) / N as f32, all.y + all.h * ((i / N) as f32 + 0.5) / N as f32];
            let (x, y) = (at(&a, &u, q), at(&b, &v, q));
            ((x && y) as usize, (x || y) as usize)
        })
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    both as f32 / any.max(1) as f32
}
fn pressed(p: &Picture, at: [f32; 2]) -> Result<Option<Touched>> {
    let (src, view, size) = (crate::frames::still(p.clone()), View::Display(pn_color::space("srgb")), LOOKS.min(p.w.max(p.h)));
    let of = match super::subject_at(&src, 0, view, size, at)? {
        Some(super::Subject::EachPerson) => pn_model::OutlineOf::EachPerson,
        Some(_) => pn_model::OutlineOf::Objects,
        None => return Ok(None),
    };
    let o = pn_model::Outline { of, at: Some(at), size, ..Default::default() };
    let Some(m) = super::find(&src, 0, 0, view, &o, None, &Ctl::NONE)?.and_then(|t| t.get(0)) else { return Ok(None) };
    let Some(b) = m.bounds() else { return Ok(None) };
    // (its edge is where that of the photo is)
    let aspect = p.w as f32 / p.h as f32;
    let area = wider(&b, 0.02, aspect);
    let part = p.crop(&area);
    let area = lies(p, &area, &part);
    let (w, h) = (part.w as usize, part.h as usize);
    let there: Vec<f32> = (0..w * h).into_par_iter().map(|i| m.at([area.x + ((i % w) as f32 + 0.5) / w as f32 * area.w, area.y + ((i / w) as f32 + 0.5) / h as f32 * area.h])).collect();
    let m = edges::laid(&part, &there, (w.max(h) as f32 / 160.0).clamp(3.0, 14.0));
    Ok(stands_for(&area, w, h, &m, aspect))
}
/// The thing that a stroke (shares of the photo; its radius in heights) is over. None: nothing stands out there.
pub fn touched(p: &Picture, points: &[[f32; 2]], radius: f32) -> Result<Option<Touched>> {
    if points.is_empty() || p.w < 32 || p.h < 32 {
        return Ok(None);
    }
    let o = Over::new(points, radius, p.w as f32 / p.h as f32);
    let found = match told(p, &o)? {
        Some((x, true)) => Some(x),
        // (one of which the rest is not known is better than some spots under the stroke)
        told => match [1.0, 2.2, 5.0].iter().find_map(|k| cut_out(p, &o, *k)) {
            Some((x, share)) if share > 0.5 || told.is_none() => Some(x),
            _ => told.map(|x| x.0),
        },
    };
    Ok(found.and_then(|(area, part, m)| {
        // (its edge is where that of the picture is)
        let r = (part.w.max(part.h) as f32 / 160.0).clamp(3.0, 14.0);
        let m = edges::laid(&part, &m, r);
        stands_for(&area, part.w as usize, part.h as usize, &m, o.aspect)
    }))
}
/// Where a part of the photo lies, the part, and what of it is the thing.
type Part = (Box2, Picture, Vec<f32>);
/// How much of the edge of what is looked at a thing may be over that is whole.
const WHOLE: f32 = 0.06;
/// A press is on a thing that comes so near its middle (of its radius), however little of the press it covers.
const NEAR: f32 = 1.0 / 3.0;
/// So many times what the pieces around a stroke show cut off (pressed on the tip of a tail) is looked at again around all that is seen of it.
const AGAIN: usize = 2;
/// A smaller picture.
fn small(p: &Picture) -> Picture {
    let k = p.w.max(p.h).div_ceil(1024).max(1);
    let (w, h) = (p.w / k, p.h / k);
    let mean = |x: u32, y: u32, c: usize| ((0..k * k).map(|i| p.bgra[((y * k + i / k) * p.w + x * k + i % k) as usize * 4 + c] as u32).sum::<u32>() / (k * k)) as u8;
    Picture { w, h, bgra: (0..w * h).into_par_iter().flat_map_iter(|i| (0..4).map(move |c| mean(i % w, i / w, c))).collect() }
}
/// Colours of a thing, against how light it is: photos of one burst may be lighter and darker.
fn colours(p: &Picture, t: &kept::Kept) -> Vec<[f32; 3]> {
    const N: usize = 72;
    let b = t.area();
    let mut v: Vec<[f32; 3]> = (0..N * N)
        .map(|i| [b.x + b.w * ((i % N) as f32 + 0.5) / N as f32, b.y + b.h * ((i / N) as f32 + 0.5) / N as f32])
        .filter(|q| t.at(*q) > 0.5)
        .map(|q| {
            let o = ((q[1] * p.h as f32) as usize).min(p.h as usize - 1) * p.w as usize + ((q[0] * p.w as f32) as usize).min(p.w as usize - 1);
            let [b, g, r] = [0, 1, 2].map(|k| p.bgra[o * 4 + k] as f32 / 255.0 + 0.02);
            [0.3 * r + 0.59 * g + 0.11 * b, r / (r + g + b) * 2.0, b / (r + g + b) * 2.0]
        })
        .collect();
    let mean = v.iter().map(|c| c[0]).sum::<f32>() / v.len().max(1) as f32;
    v.iter_mut().for_each(|c| c[0] = c[0] / mean * 0.15);
    v
}
/// Two things of which most has the same colours.
pub(super) fn look_alike(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
    if a.len() < 24 || b.len() < 24 {
        return false;
    }
    let k = Kinds::of(a);
    let mut own: Vec<f32> = a.iter().map(|c| k.off(c)).collect();
    own.sort_by(f32::total_cmp);
    let most = own[own.len() * 95 / 100] + 1.0;
    b.iter().filter(|c| k.off(c) > most).count() * 3 < b.len()
}
/// The same thing in another photo of one burst (`q`), wherever it went there. `points`, `radius`: the stroke that it was found by in `p`. None: it is not in it.
pub fn again(p: &Picture, t: &Touched, points: &[[f32; 2]], radius: f32, q: &Picture) -> Result<Option<Touched>> {
    again_as(p, t, points, radius, q, false)
}
/// `again`; `other`: it is not the first of the `things` that its press can mean, and is looked for as that one was.
pub fn again_as(p: &Picture, t: &Touched, points: &[[f32; 2]], radius: f32, q: &Picture, other: bool) -> Result<Option<Touched>> {
    let Some(kept) = kept::Kept::read(&t.kept) else { return Ok(None) };
    let own = colours(p, &kept);
    // (what lies elsewhere and looks otherwise is another thing)
    Ok(went(p, t, &kept, points, radius, q, other)?.filter(|x| kept::Kept::read(&x.kept).is_some_and(|k| look_alike(&own, &colours(q, &k)))))
}
fn went(p: &Picture, t: &Touched, kept: &kept::Kept, points: &[[f32; 2]], radius: f32, q: &Picture, other: bool) -> Result<Option<Touched>> {
    let (b, aspect) = (kept.area(), q.w as f32 / q.h as f32);
    if (p.w as f32 / p.h as f32 / aspect).ln().abs() > 0.02 {
        return Ok(None);
    }
    let Some((to, sure)) = apple::BoxTracker::new(&small(p), &b)?.next(&small(q))? else { return Ok(None) };
    let (kx, ky) = (to.w / b.w, to.h / b.h);
    if sure < 0.3 || ![kx, ky].iter().all(|k| (0.5..2.0).contains(k)) {
        return Ok(None);
    }
    let there = |v: [f32; 2]| [to.x + (v[0] - b.x) * kx, to.y + (v[1] - b.y) * ky];
    let moved: Vec<[f32; 2]> = points.iter().map(|v| there(*v)).collect();
    let r = radius * (kx * ky).sqrt();
    let found = if other { touched(q, &moved, r)? } else { thing(q, &moved, r)? };
    let alike = |x: &Touched| {
        let o = kept::Kept::read(&x.kept).map_or(0.0, |k| { let both = k.area().intersect(&to).area(); both / (k.area().area() + to.area() - both) });
        o > 0.5 && (0.65..1.5).contains(&(x.covers / (t.covers * kx * ky)))
    };
    if found.as_ref().is_some_and(alike) {
        return Ok(found);
    }
    if sure < 0.5 {
        return Ok(None);
    }
    // it is there and looks as it did
    let area = wider(&to, 0.02, aspect);
    let part = q.crop(&area);
    let area = lies(q, &area, &part);
    let w = part.w as usize;
    let m: Vec<f32> = (0..w * part.h as usize)
        .into_par_iter()
        .map(|i| {
            let v = [area.x + ((i % w) as f32 + 0.5) / w as f32 * area.w, area.y + ((i / w) as f32 + 0.5) / part.h as f32 * area.h];
            let v = [b.x + (v[0] - to.x) / kx, b.y + (v[1] - to.y) / ky];
            if v[0] < b.x || v[1] < b.y || v[0] > b.x + b.w || v[1] > b.y + b.h { 0.0 } else { kept.at(v) }
        })
        .collect();
    let m = edges::laid(&part, &m, (part.w.max(part.h) as f32 / 160.0).clamp(3.0, 14.0));
    Ok(stands_for(&area, w, part.h as usize, &m, aspect))
}
/// One that the system tells, and whether it is whole.
fn told(p: &Picture, o: &Over) -> Result<Option<(Part, bool)>> {
    let b = o.bounds();
    let size = (b.w * o.aspect).max(b.h);
    let mut best: Option<(f32, Box2, Picture, Mask, bool)> = None;
    let mut seen: Vec<Box2> = vec![];
    // (pieces around the stroke, and whether people are looked for there)
    let mut areas: Vec<(Box2, bool)> = [0.3, 0.9, 2.4, 9.0].iter().map(|k| (wider(&b, (size * k).max(0.04), o.aspect), *k > 1.0)).collect();
    let (mut next, mut again, mut cut_off) = (0, 0, None::<Box2>);
    while next < areas.len() {
        let people = areas[next].1;
        next += 1;
        if next == areas.len() && again < AGAIN {
            again += 1;
            areas.push((b, true))
        }
        if next > 4 {
            // (around all that was seen cut off by its piece, where the best so far is not whole)
            let Some(t) = cut_off.filter(|_| best.as_ref().is_some_and(|x| !x.4)) else { break };
            areas[next - 1].0 = wider(&t, (t.w * o.aspect).max(t.h) * 0.5, o.aspect);
        }
        let area = areas[next - 1].0;
        if seen.contains(&area) {
            continue;
        }
        seen.push(area);
        let part = p.crop(&area);
        if part.w < 48 || part.h < 48 {
            continue;
        }
        let area = lies(p, &area, &part);
        let mut list = apple::instance_masks(&part, Instances::Foreground)?;
        if people {
            list.extend(apple::instance_masks(&part, Instances::Person)?)
        }
        for m in list.iter().map(|m| Mask::of(m, part.w, part.h)) {
            let step = (part.w.max(part.h) / 300).max(1) as usize;
            // (of several that it takes for one, those that the stroke is over)
            let m = under(m, &area, o, step);
            let (mut own, mut both, mut all, mut edge) = (0f32, 0f32, 0f32, 0f32);
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            // (of a press, how near it comes to its middle)
            let mut close = f32::MAX;
            for y in (0..part.h as usize).step_by(step) {
                for x in (0..part.w as usize).step_by(step) {
                    let q = [area.x + (x as f32 + 0.5) / part.w as f32 * area.w, area.y + (y as f32 + 0.5) / part.h as f32 * area.h];
                    let (v, c) = (m.v[y * part.w as usize + x] as f32 / 255.0, (o.far(q) < 0.0) as u8 as f32);
                    own += v;
                    all += c;
                    both += v * c;
                    if v > 0.5 {
                        (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k])));
                        if o.dot {
                            close = close.min(((q[0] - o.points[0][0]) * o.aspect).hypot(q[1] - o.points[0][1]))
                        }
                    }
                    let cut = (x < step && area.x > 0.0) || (y < step && area.y > 0.0) || (x + step >= part.w as usize && area.x + area.w < 1.0) || (y + step >= part.h as usize && area.y + area.h < 1.0);
                    if cut { edge += v }
                }
            }
            if own < 12.0 || all < 1.0 || hi[0] <= lo[0] {
                continue;
            }
            // (a press is on what comes near its middle, also where that is thinner than the press: the tip of a tail)
            let on = o.dot && close <= o.radius * NEAR;
            let (over, of_it) = (if on { 1.0 } else { both / all }, both / own);
            // most of the stroke is over it, and it over most of it; a press means all that is there
            let theirs = Box2::new(lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]);
            // (a scribble has no width)
            let much = of_it > 0.2 || o.dot || (size > o.radius * 5.0 && size > (theirs.w * o.aspect).min(theirs.h) * 0.4);
            if over < if o.around { 0.35 } else { 0.6 } || !much {
                continue;
            }
            let both = theirs.intersect(&b).area();
            let alike = both / (theirs.area() + b.area() - both).max(1e-9);
            // (what is cut off by the part that is looked at is not whole there; at the edge of the photo it is)
            let cut = edge * step as f32 / (part.w + part.h) as f32;
            if cut > WHOLE {
                cut_off = Some(cut_off.map_or(theirs, |c| c.union(&theirs)))
            }
            if cut > 0.5 {
                continue;
            }
            let score = over * (0.3 + alike) * if cut > WHOLE { 0.2 } else if cut > 0.02 { 0.6 } else { 1.0 };
            if best.as_ref().is_none_or(|x| score > x.0 * 1.05) {
                best = Some((score, area, part.clone(), m, cut < WHOLE))
            }
        }
    }
    Ok(best.map(|(_, area, part, m, all)| { let v = m.v.iter().map(|v| *v as f32 / 255.0).collect(); ((area, part, v), all) }))
}
/// What of a mask of a part of the photo hangs together with something that the stroke is over.
fn under(m: Mask, area: &Box2, o: &Over, step: usize) -> Mask {
    let (w, h) = ((m.w as usize).div_ceil(step), (m.h as usize).div_ceil(step));
    let on: Vec<bool> = (0..w * h).map(|i| m.v[i / w * step * m.w as usize + i % w * step] > 40).collect();
    let place = |i: usize| [area.x + ((i % w * step) as f32 + 0.5) / m.w as f32 * area.w, area.y + ((i / w * step) as f32 + 0.5) / m.h as f32 * area.h];
    let keep = whole(&on, w, h, &|i| o.far(place(i)) < 0.0);
    if keep == on {
        return m;
    }
    let mut m = m;
    let mw = m.w as usize;
    m.v.par_iter_mut().enumerate().filter(|v| *v.1 > 0).for_each(|(i, v)| {
        let (x, y) = (i % mw / step, i / mw / step);
        // (and the soft rim around it)
        let near = (y.saturating_sub(1)..(y + 2).min(h)).any(|y| (x.saturating_sub(1)..(x + 2).min(w)).any(|x| keep[y * w + x]));
        if !near {
            *v = 0
        }
    });
    m
}

/// Colours that are near each other, some kinds of them (a mixture of Gaussians).
pub(super) struct Kinds(Vec<([f32; 3], [f32; 6], f32)>);
impl Kinds {
    pub(super) fn of(v: &[[f32; 3]]) -> Kinds {
        const N: usize = 6;
        // the first in the middle, each other one where it is farthest from those
        let mut at: Vec<[f32; 3]> = vec![{ let n = v.len() as f32; let mut m = [0f32; 3]; v.iter().for_each(|c| (0..3).for_each(|k| m[k] += c[k] / n)); m }];
        let mut near: Vec<f32> = vec![f32::MAX; v.len()];
        nearer(v, &at[0], &mut near);
        while at.len() < N {
            // (not the very farthest: a single place is no kind; each distance beside its colour's number, which is as large as a number alone)
            let mut by: Vec<(f32, u32)> = near.iter().zip(0..).map(|(n, i)| (*n, i)).collect();
            let k = (v.len() * 95 / 100).min(v.len() - 1);
            by.select_nth_unstable_by(k, |a, b| a.0.total_cmp(&b.0));
            let c = v[by[k].1 as usize];
            nearer(v, &c, &mut near);
            at.push(c)
        }
        let mut of = vec![0u32; v.len()];
        for _ in 0..6 {
            // (the nearest, the first of those as near: some colours at once)
            for (of, v) in of.chunks_mut(LANES).zip(v.chunks(LANES)) {
                let c = lanes(v);
                let (mut best, mut b) = ([f32::INFINITY; LANES], [0u32; LANES]);
                for (i, at) in at.iter().enumerate() {
                    let mut e = [0f32; LANES];
                    (0..LANES).for_each(|j| e[j] = apart(&c, j, at));
                    for j in 0..LANES {
                        b[j] = if e[j] < best[j] { i as u32 } else { b[j] };
                        best[j] = if e[j] < best[j] { e[j] } else { best[j] }
                    }
                }
                of.copy_from_slice(&b[..of.len()])
            }
            // (the sums of each kind, and how many it has)
            let mut s = [[0f32; 4]; N];
            of.iter().zip(v).for_each(|(o, c)| { let (s, c) = (&mut s[*o as usize], [c[0], c[1], c[2], 1.0]); (0..4).for_each(|k| s[k] += c[k]) });
            (0..N).filter(|i| s[*i][3] > 0.0).for_each(|i| at[i] = [s[i][0] / s[i][3], s[i][1] / s[i][3], s[i][2] / s[i][3]])
        }
        // (every kind in one pass: each adds its own colours in their order, as a pass of its own did)
        let mut sums = [([0f32; 6], 0f32); N];
        for (c, i) in v.iter().zip(of.iter().map(|i| *i as usize)) {
            let (s, n) = &mut sums[i];
            let e = [c[0] - at[i][0], c[1] - at[i][1], c[2] - at[i][2]];
            [e[0] * e[0], e[1] * e[1], e[2] * e[2], e[0] * e[1], e[0] * e[2], e[1] * e[2]].iter().enumerate().for_each(|(k, x)| s[k] += x);
            *n += 1.0
        }
        Kinds((0..N)
            .filter_map(|i| {
                let (s, n) = sums[i];
                if n < 4.0 {
                    return None;
                }
                let mut s = s.map(|x| x / n);
                (0..3).for_each(|k| s[k] += 4e-4);
                let [a, b, c, f, g, h] = s;
                let i6 = [b * c - h * h, a * c - g * g, a * b - f * f, g * h - f * c, f * h - g * b, f * g - a * h];
                let det = (a * i6[0] + f * i6[3] + g * i6[4]).max(1e-12);
                Some((at[i], i6.map(|x| x / det), (n / v.len() as f32).ln() - 0.5 * det.ln()))
            })
            .collect())
    }
    /// How unlike them a colour is.
    pub(super) fn off(&self, c: &[f32; 3]) -> f32 {
        let one = |(m, s, l): &([f32; 3], [f32; 6], f32)| {
            let e = [c[0] - m[0], c[1] - m[1], c[2] - m[2]];
            0.5 * (e[0] * e[0] * s[0] + e[1] * e[1] * s[1] + e[2] * e[2] * s[2] + 2.0 * (e[0] * e[1] * s[3] + e[0] * e[2] * s[4] + e[1] * e[2] * s[5])) - l
        };
        self.0.iter().map(one).fold(f32::MAX, f32::min)
    }
    /// `off` of every colour, some at once.
    pub(super) fn offs(&self, v: &[[f32; 3]]) -> Vec<f32> {
        let mut out = vec![0f32; v.len()];
        for (o, v) in out.chunks_mut(LANES).zip(v.chunks(LANES)) {
            let c = lanes(v);
            let mut least = [f32::MAX; LANES];
            for (m, s, l) in &self.0 {
                for j in 0..LANES {
                    let e = [c[0][j] - m[0], c[1][j] - m[1], c[2][j] - m[2]];
                    let x = 0.5 * (e[0] * e[0] * s[0] + e[1] * e[1] * s[1] + e[2] * e[2] * s[2] + 2.0 * (e[0] * e[1] * s[3] + e[0] * e[2] * s[4] + e[1] * e[2] * s[5])) - l;
                    least[j] = least[j].min(x)
                }
            }
            o.copy_from_slice(&least[..o.len()])
        }
        out
    }
}
/// Colours that are worked on at once: each of their three numbers side by side.
const LANES: usize = 16;
fn lanes(v: &[[f32; 3]]) -> [[f32; LANES]; 3] {
    let mut c = [[0f32; LANES]; 3];
    v.iter().enumerate().for_each(|(j, v)| (0..3).for_each(|k| c[k][j] = v[k]));
    c
}
/// How far colour `j` of some is from another, squared.
#[inline(always)]
fn apart(c: &[[f32; LANES]; 3], j: usize, o: &[f32; 3]) -> f32 {
    let e = [c[0][j] - o[0], c[1][j] - o[1], c[2][j] - o[2]];
    e[0] * e[0] + e[1] * e[1] + e[2] * e[2]
}
/// The distance of every colour to another one, where it is less than what is there.
fn nearer(v: &[[f32; 3]], o: &[f32; 3], near: &mut [f32]) {
    for (n, v) in near.chunks_mut(LANES).zip(v.chunks(LANES)) {
        let c = lanes(v);
        let mut d = [0f32; LANES];
        (0..LANES).for_each(|j| d[j] = apart(&c, j, o));
        n.iter_mut().zip(d).for_each(|(n, d)| *n = n.min(d))
    }
}
/// The longest side of what is cut, in cells.
const CELLS: f32 = 320.0;
/// What has the colours of what is under the stroke, and how much of the stroke is over it.
/// `k`: how far around it is looked.
fn cut_out(p: &Picture, o: &Over, k: f32) -> Option<(Part, f32)> {
    let b = o.bounds();
    let size = (b.w * o.aspect).max(b.h);
    let reach = (size * 0.4).min(o.radius * 3.0 + (b.w * o.aspect).min(b.h) * 0.3).max(0.04) * k;
    if reach > 0.7 {
        return None;
    }
    let area = wider(&b, reach * 1.25, o.aspect);
    let part = p.crop(&area);
    let area = lies(p, &area, &part);
    let k = (CELLS / part.w.max(part.h) as f32).min(1.0);
    let (w, h) = (((part.w as f32 * k) as usize).max(8), ((part.h as f32 * k) as usize).max(8));
    let place = |i: usize| [area.x + ((i % w) as f32 + 0.5) / w as f32 * area.w, area.y + ((i / w) as f32 + 0.5) / h as f32 * area.h];
    // the mean of what is in a cell, as the eye sees it
    let c: Vec<[f32; 3]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, x1) = (x * part.w as usize / w, ((x + 1) * part.w as usize / w).max(x * part.w as usize / w + 1));
            let (y0, y1) = (y * part.h as usize / h, ((y + 1) * part.h as usize / h).max(y * part.h as usize / h + 1));
            let mut s = [0f32; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let q = (y * part.w as usize + x) * 4;
                    (0..3).for_each(|k| s[k] += part.bgra[q + 2 - k] as f32)
                }
            }
            let s = s.map(|v| v / 255.0 / ((x1 - x0) * (y1 - y0)) as f32);
            let l = 0.3 * s[0] + 0.59 * s[1] + 0.11 * s[2];
            [l, (s[0] - l) * 1.6, (s[2] - l) * 1.3]
        })
        .collect();
    let d: Vec<f32> = (0..w * h).into_par_iter().map(|i| o.far(place(i))).collect();
    let out = |i: usize| d[i] > reach;
    // what is under the stroke and is not like what lies around: a stroke over a thin thing is over more than that
    let around: Vec<[f32; 3]> = (0..w * h).filter(|i| d[*i] > reach * 0.5).map(|i| c[i]).collect();
    if around.len() < 24 {
        return None;
    }
    let far_off = Kinds::of(&around);
    let mut usual: Vec<f32> = around.iter().map(|c| far_off.off(c)).collect();
    usual.sort_by(f32::total_cmp);
    let usual = usual[usual.len() * 93 / 100] + 0.5;
    let core: Vec<bool> = (0..w * h).into_par_iter().map(|i| d[i] < 0.0 && far_off.off(&c[i]) > usual).collect();
    let (n, under) = (core.iter().filter(|v| **v).count(), d.iter().filter(|d| **d < 0.0).count());
    if n < 24 || n * 25 < under {
        return None;
    }
    let mut on = core.clone();
    let pairs: Vec<[u32; 4]> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i - 1), (y + 1 < h).then_some(i + w), (y > 0).then(|| i - w)].map(|v| v.map_or(u32::MAX, |v| v as u32)) }).collect();
    let step = |a: usize, b: usize| (0..3).map(|k| (c[a][k] - c[b][k]).powi(2)).sum::<f32>();
    let (mut s, mut m) = (0f64, 0f64);
    (0..w * h).filter(|i| i % w + 1 < w && !out(*i)).for_each(|i| { s += step(i, i + 1) as f64; m += 1.0 });
    let edge = ((s / m.max(1.0)) as f32).max(2e-5);
    let mut cut = Cut::new(pairs);
    for _ in 0..4 {
        let pick = |f: &dyn Fn(usize) -> bool| -> Vec<[f32; 3]> { (0..w * h).filter(|i| f(*i)).map(|i| c[i]).collect() };
        let (mine, theirs) = (pick(&|i| on[i] && !out(i)), pick(&|i| !on[i]));
        if mine.len() < 24 || theirs.len() < 24 {
            return None;
        }
        let (mine, theirs) = (Kinds::of(&mine), Kinds::of(&theirs));
        cut.clear();
        let says: Vec<f32> = c.par_iter().map(|c| (theirs.off(c) - mine.off(c)).clamp(-5.0, 5.0)).collect();
        for i in 0..w * h {
            // (a stroke is over the thing; the farther from it the less)
            let near = if core[i] { 1.5 } else if d[i] < 0.0 { if o.around { 1.5 } else { 0.3 } } else { -4.0 * d[i] / reach };
            let v = if out(i) { -60.0 } else { says[i] + near };
            cut.cost(i, -v);
            for (k, j) in [(0, i + 1), (2, i + w)] {
                if (k == 0 && i % w + 1 < w) || (k == 2 && i + w < w * h) {
                    let e = 7.0 * (-step(i, j) / (2.0 * edge)).exp() + 0.4;
                    cut.pair(i, k, e, e)
                }
            }
        }
        let new = cut.solve();
        let same = new == on;
        on = new;
        if same {
            break;
        }
    }
    let on = whole(&on, w, h, &|i| core[i]);
    // it ends, and is about what was painted over (a scribble is about as long as the thing)
    let span = size / area.h * h as f32;
    let (mut mine, mut both, mut rim, mut open) = (0usize, 0usize, 0usize, 0usize);
    for i in (0..w * h).filter(|i| on[*i]) {
        mine += 1;
        both += (d[i] < 0.0) as usize;
        let (x, y) = (i % w, i / w);
        let ends = [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i.wrapping_sub(1)), (y + 1 < h).then_some(i + w), (y > 0).then(|| i.wrapping_sub(w))];
        rim += ends.iter().flatten().any(|j| !on[*j]) as usize;
        open += ends.iter().flatten().any(|j| out(*j)) as usize
    }
    if mine < 16 || both * 5 < n * 2 || open * 8 > rim || mine as f32 > (under as f32).max(64.0).max(span * span) * 5.0 {
        return None;
    }
    let small = Mask { w: w as u32, h: h as u32, v: on.iter().map(|v| *v as u8 * 255).collect() };
    let m = (0..(part.w * part.h) as usize).into_par_iter().map(|i| small.at([((i % part.w as usize) as f32 + 0.5) / part.w as f32, ((i / part.w as usize) as f32 + 0.5) / part.h as f32])).collect();
    Some(((area, part, m), both as f32 / under.max(1) as f32))
}
/// What hangs together with a place of `core`, its small gaps filled.
pub(super) fn whole(on: &[bool], w: usize, h: usize, core: &dyn Fn(usize) -> bool) -> Vec<bool> {
    // (what hangs together with the places of `list`, which are in `seen`: they are put into both)
    let fill = |list: &mut Vec<usize>, seen: &mut [bool], may: &dyn Fn(usize) -> bool| {
        let mut k = 0;
        while k < list.len() {
            let i = list[k];
            k += 1;
            let (x, y) = (i % w, i / w);
            for j in [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i.wrapping_sub(1)), (y + 1 < h).then_some(i + w), (y > 0).then(|| i.wrapping_sub(w))].into_iter().flatten() {
                if !seen[j] && may(j) {
                    seen[j] = true;
                    list.push(j)
                }
            }
        }
    };
    let mut v = vec![false; w * h];
    let mut list: Vec<usize> = (0..w * h).filter(|i| on[*i] && core(*i)).collect();
    list.iter().for_each(|i| v[*i] = true);
    fill(&mut list, &mut v, &|i| on[i]);
    let n = list.len();
    // a gap that is small and has it all around
    let (mut out, mut done) = (v.clone(), v.clone());
    for i in 0..w * h {
        if done[i] {
            continue;
        }
        let mut list = vec![i];
        done[i] = true;
        fill(&mut list, &mut done, &|j| !v[j]);
        let edge = list.iter().any(|j| j % w == 0 || j % w == w - 1 || j / w == 0 || j / w == h - 1);
        if !edge && list.len() * 50 < n {
            list.iter().for_each(|j| out[*j] = true)
        }
    }
    out
}
/// A stroke that is where a mask of a part of the photo is.
fn stands_for(area: &Box2, w: usize, h: usize, m: &[f32], aspect: f32) -> Option<Touched> {
    let on = |x: usize, y: usize| m[y * w + x] > 0.5;
    let (mut lo, mut hi, mut n) = ([usize::MAX; 2], [0usize; 2], 0usize);
    for y in 0..h {
        for x in (0..w).filter(|x| on(*x, y)) {
            (lo, hi, n) = ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)], n + 1)
        }
    }
    if n < 16 {
        return None;
    }
    let (x0, y0, x1, y1) = (lo[0].saturating_sub(2), lo[1].saturating_sub(2), (hi[0] + 3).min(w), (hi[1] + 3).min(h));
    let at = |x: usize, y: usize| [area.x + area.w * x as f32 / w as f32, area.y + area.h * y as f32 / h as f32];
    let (a, b) = (at(x0, y0), at(x1, y1));
    let (cw, ch) = (x1 - x0, y1 - y0);
    let k = (kept::LONG as f32 / cw.max(ch) as f32).min(1.0);
    let (gw, gh) = (((cw as f32 * k) as usize).max(2), ((ch as f32 * k) as usize).max(2));
    let cells = (0..gw * gh).map(|i| on(x0 + ((i % gw) as f32 + 0.5).mul_add(cw as f32 / gw as f32, 0.0) as usize, y0 + (((i / gw) as f32 + 0.5) * ch as f32 / gh as f32) as usize));
    let kept = kept::write([a[0], a[1], b[0], b[1]], gw, gh, cells);
    // over all of it: along its middle, as wide as it is
    let (bw, bh) = ((b[0] - a[0]) * aspect, b[1] - a[1]);
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let (points, radius) = if bw >= bh { (vec![[a[0], mid[1]], [b[0], mid[1]]], bh / 2.0) } else { (vec![[mid[0], a[1]], [mid[0], b[1]]], bw / 2.0) };
    Some(Touched { points, radius: radius + 0.002, kept, covers: n as f32 / (w * h) as f32 * area.w * area.h })
}
#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 900;
    const H: u32 = 600;
    /// The kinds of colours, as they were found before each distance was taken once and the kinds were summed in one pass.
    fn kinds_before(v: &[[f32; 3]]) -> Kinds {
        const N: usize = 6;
        let d = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>();
        let mut at: Vec<[f32; 3]> = vec![{ let n = v.len() as f32; let mut m = [0f32; 3]; v.iter().for_each(|c| (0..3).for_each(|k| m[k] += c[k] / n)); m }];
        let mut near: Vec<f32> = v.iter().map(|c| d(c, &at[0])).collect();
        while at.len() < N {
            let mut by: Vec<usize> = (0..v.len()).collect();
            let k = v.len() * 95 / 100;
            by.select_nth_unstable_by(k.min(v.len() - 1), |a, b| near[*a].total_cmp(&near[*b]));
            let c = v[by[k.min(v.len() - 1)]];
            near.iter_mut().zip(v).for_each(|(n, x)| *n = n.min(d(x, &c)));
            at.push(c)
        }
        let mut of = vec![0usize; v.len()];
        for _ in 0..6 {
            of.par_iter_mut().zip(v).for_each(|(o, c)| *o = (0..N).min_by(|a, b| d(c, &at[*a]).total_cmp(&d(c, &at[*b]))).unwrap_or(0));
            let mut s = [([0f32; 3], 0f32); N];
            of.iter().zip(v).for_each(|(o, c)| { (0..3).for_each(|k| s[*o].0[k] += c[k]); s[*o].1 += 1.0 });
            (0..N).filter(|i| s[*i].1 > 0.0).for_each(|i| at[i] = s[i].0.map(|x| x / s[i].1))
        }
        Kinds((0..N)
            .filter_map(|i| {
                let mut s = [0f32; 6];
                let mut n = 0f32;
                for c in v.iter().zip(&of).filter(|x| *x.1 == i).map(|x| x.0) {
                    let e = [c[0] - at[i][0], c[1] - at[i][1], c[2] - at[i][2]];
                    [e[0] * e[0], e[1] * e[1], e[2] * e[2], e[0] * e[1], e[0] * e[2], e[1] * e[2]].iter().enumerate().for_each(|(k, x)| s[k] += x);
                    n += 1.0
                }
                if n < 4.0 {
                    return None;
                }
                let mut s = s.map(|x| x / n);
                (0..3).for_each(|k| s[k] += 4e-4);
                let [a, b, c, f, g, h] = s;
                let i6 = [b * c - h * h, a * c - g * g, a * b - f * f, g * h - f * c, f * h - g * b, f * g - a * h];
                let det = (a * i6[0] + f * i6[3] + g * i6[4]).max(1e-12);
                Some((at[i], i6.map(|x| x / det), (n / v.len() as f32).ln() - 0.5 * det.ln()))
            })
            .collect())
    }
    /// How unlike some kinds many colours are, found some at once, is what it is of each colour, bit for bit.
    #[test]
    fn colours_at_once_are_told_as_each_is() {
        let mut r = crate::fit::Rng::new(3);
        for n in [90, 100, 1_001, 40_000] {
            let v: Vec<[f32; 3]> = (0..n).map(|_| [r.unit() as f32, (r.unit() as f32 - 0.5) * 0.4, (r.unit() as f32 - 0.5) * 0.3]).collect();
            let k = Kinds::of(&v[..n / 2]);
            assert!(!k.0.is_empty() && k.offs(&v).iter().zip(&v).all(|(a, c)| a.to_bits() == k.off(c).to_bits()), "{n}");
        }
        assert!(Kinds(vec![]).offs(&[[0.5; 3]; 3]) == [f32::MAX; 3]);
    }
    /// What hangs together, its small gaps filled, is what the code before gave (2026-12-15, kept here), which looked at every place for every gap.
    #[test]
    fn what_hangs_together_is_what_it_was() {
        fn before(on: &[bool], w: usize, h: usize, core: &dyn Fn(usize) -> bool) -> Vec<bool> {
            let fill = |from: Vec<usize>, may: &dyn Fn(usize) -> bool| {
                let mut seen = vec![false; w * h];
                let mut list = from;
                list.iter().for_each(|i| seen[*i] = true);
                while let Some(i) = list.pop() {
                    let (x, y) = (i % w, i / w);
                    for j in [(x + 1 < w).then_some(i + 1), (x > 0).then(|| i.wrapping_sub(1)), (y + 1 < h).then_some(i + w), (y > 0).then(|| i.wrapping_sub(w))].into_iter().flatten() {
                        if !seen[j] && may(j) {
                            seen[j] = true;
                            list.push(j)
                        }
                    }
                }
                seen
            };
            let v = fill((0..w * h).filter(|i| on[*i] && core(*i)).collect(), &|i| on[i]);
            let n = v.iter().filter(|v| **v).count();
            let (mut out, mut done) = (v.clone(), v.clone());
            for i in 0..w * h {
                if done[i] {
                    continue;
                }
                let gap = fill(vec![i], &|j| !v[j]);
                let list: Vec<usize> = (0..w * h).filter(|j| gap[*j]).collect();
                let edge = list.iter().any(|j| j % w == 0 || j % w == w - 1 || j / w == 0 || j / w == h - 1);
                list.iter().for_each(|j| done[*j] = true);
                if !edge && list.len() * 50 < n {
                    list.iter().for_each(|j| out[*j] = true)
                }
            }
            out
        }
        let mut r = crate::fit::Rng::new(8);
        for (w, h, full) in [(1, 1, 0.5), (40, 30, 0.5), (90, 70, 0.7), (90, 70, 0.93), (121, 64, 0.6)] {
            for _ in 0..4 {
                let on: Vec<bool> = (0..w * h).map(|_| r.unit() < full).collect();
                let core: Vec<bool> = (0..w * h).map(|_| r.unit() < 0.02).collect();
                assert!(whole(&on, w, h, &|i| core[i]) == before(&on, w, h, &|i| core[i]), "{w}x{h} {full}");
            }
        }
    }
    /// The kinds of colours of what is held and of who holds it are what they were, bit for bit: few colours and many, colours that come again
    /// (ties between kinds), a picture's cells.
    #[test]
    fn the_kinds_of_colours_are_what_they_were_bit_for_bit() {
        let bits = |k: &Kinds| k.0.iter().map(|(m, s, l)| (m.map(f32::to_bits), s.map(f32::to_bits), l.to_bits())).collect::<Vec<_>>();
        let mut r = crate::fit::Rng::new(11);
        for (n, levels) in [(24, 0), (100, 0), (999, 4), (5_000, 0), (40_000, 0), (40_000, 3), (12_345, 16)] {
            let v: Vec<[f32; 3]> = (0..n)
                .map(|_| {
                    let c = [r.unit() as f32, (r.unit() as f32 - 0.5) * 0.4, (r.unit() as f32 - 0.5) * 0.3];
                    if levels > 0 { c.map(|x| (x * levels as f32).round() / levels as f32) } else { c }
                })
                .collect();
            assert_eq!(bits(&Kinds::of(&v)), bits(&kinds_before(&v)), "{n} colours, {levels} levels");
        }
    }
    fn drawn(px: impl Fn(f32, f32) -> Option<[f32; 3]>, behind: impl Fn(f32, f32) -> [f32; 3]) -> Picture {
        let rgb: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let (x, y) = ((i % W) as f32 / W as f32, (i / W) as f32 / H as f32);
                let n = (i.wrapping_mul(2654435761) >> 24) as f32 / 255.0 * 0.04;
                px(x, y).unwrap_or_else(|| behind(x, y)).map(|v| ((v + n) * 255.0) as u8)
            })
            .collect();
        Picture::from_rgb(W, H, &rgb)
    }
    /// How much of what is there and of what was found is both.
    fn same(t: &Touched, there: impl Fn(f32, f32) -> bool) -> f32 {
        let k = kept::Kept::read(&t.kept).unwrap();
        let a = k.area();
        let (mut both, mut any) = (0f32, 0f32);
        for i in 0..W * H / 4 {
            let (x, y) = (((i * 2) % W) as f32 / W as f32, (i * 2 / W * 2) as f32 / H as f32);
            let found = x > a.x && y > a.y && x < a.x + a.w && y < a.y + a.h && k.at([x, y]) > 0.5;
            both += (found && there(x, y)) as u8 as f32;
            any += (found || there(x, y)) as u8 as f32
        }
        both / any
    }
    fn sky(_: f32, y: f32) -> [f32; 3] {
        if y < 0.7 { [0.4 + y * 0.3, 0.55 + y * 0.2, 0.8] } else { [0.3, 0.4, 0.2] }
    }
    /// A stroke that is wider than a pole takes the pole, not the sky beside it.
    #[test]
    fn a_thin_thing_is_not_what_is_behind_it() {
        let pole = |x: f32, y: f32| (x - 0.5).abs() < 0.008 && (0.2..0.85).contains(&y);
        let p = drawn(|x, y| pole(x, y).then_some([0.15, 0.1, 0.08]), sky);
        let t = touched(&p, &[[0.5, 0.25], [0.5, 0.5], [0.5, 0.8]], 0.04).unwrap().unwrap();
        assert!(same(&t, pole) > 0.6, "{} {}", same(&t, pole), t.covers)
    }
    /// A loop around a thing means what is inside; a stroke over a part of it means all of it.
    #[test]
    fn around_it_or_over_it() {
        let ball = |x: f32, y: f32| ((x - 0.45) * 1.5).hypot(y - 0.45) < 0.15;
        let p = drawn(|x, y| ball(x, y).then(|| [0.8 - y * 0.4, 0.2, 0.15]), sky);
        let ring: Vec<[f32; 2]> = (0..=24).map(|i| (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| [0.45 + c * 0.14, 0.45 + s * 0.2]).collect();
        for (line, r) in [(ring, 0.01), (vec![[0.42, 0.4], [0.48, 0.48]], 0.06)] {
            let t = touched(&p, &line, r).unwrap().unwrap();
            assert!(same(&t, ball) > 0.85, "{} {line:?}", same(&t, ball))
        }
        assert!(touched(&p, &[[0.8, 0.2], [0.85, 0.25]], 0.03).unwrap().is_none(), "there is nothing")
    }
    /// What went elsewhere in another photo is found there.
    #[test]
    fn it_is_found_again() {
        let ball = |x: f32, y: f32, at: f32| ((x - at) * 1.5).hypot(y - 0.45) < 0.12;
        let scene = |at: f32| drawn(move |x, y| ball(x, y, at).then(|| [0.8 - y * 0.4, 0.2, 0.15]), sky);
        let (a, b) = (scene(0.4), scene(0.47));
        let line = [[0.38, 0.4], [0.42, 0.48]];
        let t = touched(&a, &line, 0.05).unwrap().unwrap();
        let u = again(&a, &t, &line, 0.05, &b).unwrap().unwrap();
        assert!(same(&u, |x, y| ball(x, y, 0.47)) > 0.8, "{}", same(&u, |x, y| ball(x, y, 0.47)));
        let other = drawn(|x, y| ball(x, y, 0.42).then(|| [0.2, 0.6 - y * 0.3, 0.15]), sky);
        assert!(again(&a, &t, &line, 0.05, &other).unwrap().is_none(), "one of another colour is another one")
    }
}
