//! What photographs are to become, seen from how they were taken: exposures of one view are for one picture with all of its light, views that overlap are a panorama,
//! a view that is sharp elsewhere each time is a stack of focus.
use super::place::{self, Looked};
use crate::fit::Dof;
use crate::geom::*;
use crate::image::*;
use rayon::prelude::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Hdr,
    Panorama,
    HdrPanorama,
    Focus,
    Noise,
    Trails,
    Long,
    Empty,
}
impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Hdr, Kind::Panorama, Kind::HdrPanorama, Kind::Focus, Kind::Noise, Kind::Trails, Kind::Long, Kind::Empty];
    pub fn id(self) -> &'static str {
        ["hdr", "panorama", "hdr_panorama", "focus", "noise", "star_trails", "long_exposure", "without_people"][Kind::ALL.iter().position(|k| *k == self).unwrap_or(0)]
    }
    pub fn of(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }
}
/// A photograph, small. All of them are in the order in which they were taken.
pub struct One {
    pub time: Option<i64>,
    pub camera: String,
    /// Stops that the camera let in (`alike::Shot::exposure`).
    pub exposure: Option<f64>,
    pub iso: Option<f64>,
    /// `small`.
    pub look: Pyramid,
}
/// The picture that is compared: sRGB codes are even enough steps of light.
pub fn small(i: &pn_media::Image) -> Pyramid {
    let px = i.px.par_iter().map(|p| ((0.25 * p[0] + 0.6 * p[1] + 0.15 * p[2]).clamp(0.0, 1.0) * 65535.0) as u16).collect();
    Pyramid::build(Gray { w: i.w as usize, h: i.h as usize, px }, 6)
}
#[derive(Clone, Debug, PartialEq)]
pub struct Together {
    pub from: usize,
    /// The first that is none of them.
    pub to: usize,
    pub kind: Kind,
    /// Photographs of each view.
    pub each: usize,
}
/// The longest pause between two photographs of one picture, in seconds.
const PAUSE: i64 = 30;
/// Stops between exposures that were meant to differ.
const STEP: f64 = 0.6;
/// Noise is worth a stack from this sensitivity on.
const ISO: f64 = 1600.0;

/// How a photograph follows the one before it.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Next {
    /// Nothing of it.
    Other,
    Same,
    /// Another part of the same place.
    Beside,
}
fn next(a: &One, b: &One) -> Next {
    if a.camera != b.camera || a.time.zip(b.time).is_some_and(|(x, y)| (y - x).abs() > PAUSE) || a.look.levels.is_empty() || b.look.levels.is_empty() {
        return Next::Other;
    }
    let Some(p) = place::place(&Looked::new(&a.look), &Looked::new(&b.look), Dof::PERSPECTIVE) else { return Next::Other };
    let (w, h) = (a.look.w() as f64, a.look.h() as f64);
    let c = apply(&p.m, [w * 0.5, h * 0.5]);
    let off = ((c[0] - b.look.w() as f64 * 0.5) / w).abs().max(((c[1] - b.look.h() as f64 * 0.5) / h).abs());
    match off {
        o if o < 0.08 => Next::Same,
        o if o < 0.92 => Next::Beside,
        _ => Next::Other,
    }
}
/// How much detail each part of a picture has.
fn detail(p: &Pyramid) -> Vec<f32> {
    const N: usize = 12;
    let g = &p.levels[0];
    let mut s = vec![0f32; N * N];
    for y in 1..g.h - 1 {
        for x in 1..g.w - 1 {
            let i = |x: usize, y: usize| g.px[y * g.w + x] as f32 / 65535.0;
            let d = 4.0 * i(x, y) - i(x - 1, y) - i(x + 1, y) - i(x, y - 1) - i(x, y + 1);
            s[y * N / g.h * N + x * N / g.w] += d * d
        }
    }
    // what is everywhere is noise
    let least = s.iter().copied().fold(f32::MAX, f32::min);
    s.iter_mut().for_each(|v| *v -= least * 0.9);
    s
}
/// Sharp here and soft there, and the other way round in the other picture.
fn other_focus(a: &One, b: &One) -> bool {
    let (p, q) = (detail(&a.look), detail(&b.look));
    let strong = p.iter().chain(&q).copied().fold(0.0, f32::max) * 0.02;
    let (mut more, mut less) = (0, 0);
    for (x, y) in p.iter().zip(&q).filter(|x| x.0.max(*x.1) > strong) {
        more += (*x > y * 2.0) as usize;
        less += (*y > x * 2.0) as usize
    }
    more.min(less) >= 3
}
/// What belongs together, and what it is to become.
pub fn find(all: &[One]) -> Vec<Together> {
    let steps: Vec<Next> = all.par_windows(2).map(|w| next(&w[0], &w[1])).collect();
    // views: where the camera stood still
    let mut views: Vec<(usize, usize)> = vec![];
    for i in 0..all.len() {
        match views.last_mut() {
            Some(v) if i > 0 && steps[i - 1] == Next::Same && !again(all, v.0, i) => v.1 = i + 1,
            _ => views.push((i, i + 1)),
        }
    }
    let exposures = |v: &(usize, usize)| -> Option<Vec<f64>> { all[v.0..v.1].iter().map(|o| o.exposure).collect() };
    let bracket = |v: &(usize, usize)| v.1 - v.0 > 1 && exposures(v).is_some_and(|e| { let (lo, hi) = e.iter().fold((f64::MAX, f64::MIN), |m, x| (m.0.min(*x), m.1.max(*x))); hi - lo > STEP });
    let mut out = vec![];
    let mut i = 0;
    while i < views.len() {
        let v = views[i];
        let each = v.1 - v.0;
        let mut j = i + 1;
        while j < views.len() && steps[views[j].0 - 1] == Next::Beside && views[j].1 - views[j].0 == each && (each == 1 || bracket(&v) && bracket(&views[j])) {
            j += 1
        }
        if j - i > 1 {
            out.push(Together { from: v.0, to: views[j - 1].1, kind: if each > 1 { Kind::HdrPanorama } else { Kind::Panorama }, each });
            i = j;
            continue;
        }
        let one = |kind| Together { from: v.0, to: v.1, kind, each };
        if bracket(&v) {
            out.push(one(Kind::Hdr))
        } else if each > 1 && (v.0..v.1 - 1).any(|k| other_focus(&all[k], &all[k + 1])) {
            out.push(one(Kind::Focus))
        } else if each > 3 && all[v.0..v.1].iter().all(|o| o.iso.is_some_and(|i| i >= ISO)) {
            out.push(one(Kind::Noise))
        }
        i += 1
    }
    out
}
/// The exposures begin again: another series of the same view.
fn again(all: &[One], from: usize, i: usize) -> bool {
    let Some(e) = all[from..=i].iter().map(|o| o.exposure).collect::<Option<Vec<f64>>>() else { return false };
    let n = e.len() - 1;
    let steps = |v: &[f64]| v.windows(2).any(|w| (w[0] - w[1]).abs() > STEP);
    n > 1 && steps(&e[..n]) && (e[n] - e[0]).abs() < 0.2
}
