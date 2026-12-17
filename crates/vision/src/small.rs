//! People who are small in a picture. The detector of the system finds a face by its share of the picture that it is given, not by its points: of 83 people, whose faces are found in 75 pictures when they
//! are large, it finds none at 3 and 4 % of the height, 23 at 6 % and 62 at 10 %, as many in a picture of 1280 points as in one of 3840; in a part of the picture where the same face is 15 % of the height it
//! finds 71. So a picture is looked at as a whole and in parts that overlap by more than the faces that are looked for in them.
use crate::apple::{Face, Found, Seen};
use crate::frames::Picture;
use crate::geom::Box2;
use pn_base::Result;

/// Down to this share of the height of a picture a face is found as surely as a large one; half as large some are.
pub const SMALLEST: f32 = 0.03;
/// Parts as large as this, so many side by side and one above the other. The whole picture finds faces from a seventh of its height on, the first of these from a twelfth of it on.
const PARTS: [(f32, usize); 2] = [(0.55, 2), (0.2, 6)];
/// A face is looked for in a part of which it is a good tenth at least.
const SHARE: f32 = 0.11;
fn all() -> Vec<Box2> {
    let one = |(size, n): (f32, usize)| {
        let step = (1.0 - size) / (n - 1) as f32;
        (0..n * n).map(move |k| Box2::new((k % n) as f32 * step, (k / n) as f32 * step, size, size))
    };
    PARTS.into_iter().flat_map(one).collect()
}
/// How many parts are looked at besides the whole picture.
pub fn parts() -> usize {
    PARTS.iter().map(|p| p.1 * p.1).sum()
}
/// Looks for faces in pictures that follow each other. All parts are looked at every fifth of a second, which is five times for who is there for one second; between that the whole picture is, and in every
/// second one the parts in which somebody small was seen. A part in which nobody was found, and in which nothing is otherwise than it was then, is not looked at again: the answer would be the same.
pub struct Looker {
    parts: Vec<Box2>,
    /// Every so many pictures all of them.
    every: usize,
    n: usize,
    busy: Vec<bool>,
    /// How bright every place was when a part was looked at last, for each part; empty: it was not.
    was: Vec<Vec<u8>>,
    /// Every so many pictures people are looked for besides their faces. 0: never.
    bodies: usize,
    /// The pictures do not follow each other.
    apart: bool,
}
/// A face of fewer points than this is nobody's: what looks like one is a pattern, or somebody whom nobody can know.
const LEAST: f32 = 14.0;
/// Places of a picture whose brightness is compared, across and down: a face of 3 % of the height is larger than one of them.
const PLACES: (usize, usize) = (96, 54);
/// How much brighter or darker (of 255) one of them may be and still be as it was: more than the noise of a camera in the mean of a place, less than anybody who comes in.
const SAME: u8 = 3;
/// The mean brightness of every place.
pub fn light(p: &Picture) -> Vec<u8> {
    let (w, h) = (p.w as usize, p.h as usize);
    let (nx, ny) = (PLACES.0.min(w), PLACES.1.min(h));
    // (a hundred points of each say it as well as all of them)
    let skip = if w >= 2560 { 3 } else if w >= 960 { 2 } else { 1 };
    let mut out = vec![0u8; PLACES.0 * PLACES.1];
    for y in 0..ny {
        for x in 0..nx {
            let (mut sum, mut n) = (0u32, 0u32);
            for v in (y * h / ny..(y + 1) * h / ny).step_by(skip) {
                for u in (x * w / nx..(x + 1) * w / nx).step_by(skip) {
                    let o = (v * w + u) * 4;
                    sum += p.bgra[o] as u32 + 2 * p.bgra[o + 1] as u32 + p.bgra[o + 2] as u32;
                    n += 4
                }
            }
            out[y * PLACES.0 + x] = (sum / n.max(1)) as u8
        }
    }
    out
}
/// Nothing in this part is otherwise.
pub fn same(b: &Box2, was: &[u8], now: &[u8]) -> bool {
    let at = |v: f32, n: usize| ((v * n as f32).floor().max(0.0) as usize).min(n - 1);
    let (x0, x1, y0, y1) = (at(b.x, PLACES.0), at(b.r(), PLACES.0), at(b.y, PLACES.1), at(b.b(), PLACES.1));
    was.len() == now.len() && (y0..=y1).all(|y| (x0..=x1).all(|x| was[y * PLACES.0 + x].abs_diff(now[y * PLACES.0 + x]) <= SAME))
}
/// What one picture shows.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub faces: Vec<Face>,
    /// Of each face whether only a part of the picture shows it: the picture as a whole does not.
    pub small: Vec<bool>,
    /// The upper bodies of everybody, with a face that is found or without one (from behind, in a helmet, half out of the picture). None: nobody looked for them in this picture.
    pub bodies: Option<Vec<Box2>>,
}
impl Looker {
    /// `rate`: pictures a second that are looked at.
    pub fn new(rate: f64) -> Looker {
        Looker { parts: all(), every: ((rate * 0.2).round() as usize).clamp(1, 8), n: 0, busy: vec![], was: vec![], bodies: 0, apart: false }
    }
    /// Twice a second also for people whose face may not be seen: for whoever has to know whom no look at faces has found.
    pub fn with_bodies(self, rate: f64) -> Looker {
        Looker { bodies: ((rate * 0.5).round() as usize).max(1), ..self }
    }
    /// For pictures that do not follow each other: each in all of its parts.
    pub fn each() -> Looker {
        Looker { every: 1, apart: true, ..Looker::new(1.0) }
    }
    /// The next picture. `closer`: with the points of the faces and how usable they are (of small ones where all parts are looked at: it is for telling who they are).
    pub fn faces(&mut self, p: &Picture, closer: bool) -> Result<Vec<Face>> {
        Ok(self.look(p, closer)?.faces)
    }
    pub fn look(&mut self, p: &Picture, closer: bool) -> Result<Look> {
        let (seen, turn) = (Seen::of(p)?, self.n % self.every);
        let bodies = if self.bodies > 0 && self.n % self.bodies == 0 { Some(people(&seen)?) } else { None };
        self.n += 1;
        let whole = turn == 0;
        let now = if whole && !self.apart { light(p) } else { vec![] };
        self.was.resize(self.parts.len(), vec![]);
        let mut ask = vec![Box2::FULL];
        for (i, b) in self.parts.iter().enumerate() {
            let busy = self.busy.get(i) == Some(&true);
            if whole && (busy || now.is_empty() || !same(b, &self.was[i], &now)) {
                self.was[i] = now.clone();
                ask.push(*b)
            } else if !whole && turn % 2 == 0 && busy {
                ask.push(*b)
            }
        }
        let mut lists = seen.faces(&ask)?;
        for (i, l) in lists.iter_mut().enumerate() {
            l.retain_mut(|f| {
                f.part = i > 0;
                f.face.bounds.h * p.h as f32 >= LEAST
            })
        }
        let found = once(lists.into_iter().zip(&ask));
        if whole || ask.len() > 1 {
            self.busy = vec![false; self.parts.len()];
            for f in &found {
                if let Some(i) = self.best(&f.face.bounds) {
                    self.busy[i] = true
                }
            }
        }
        if !closer {
            let small = found.iter().map(|f| f.part).collect();
            return Ok(Look { faces: found.into_iter().map(|f| f.face).collect(), small, bodies });
        }
        let (look, rest): (Vec<Found>, Vec<Found>) = found.into_iter().partition(|f| whole || f.face.bounds.h >= SMALL);
        let small = look.iter().chain(&rest).map(|f| f.part).collect();
        let mut out = seen.closer(look)?;
        out.extend(rest.into_iter().map(|f| f.face));
        Ok(Look { faces: out, small, bodies })
    }
    /// The part in which a face is looked for that is small: where it lies farthest from the edges, of the largest that show it large enough. None: the whole picture finds it.
    fn best(&self, b: &Box2) -> Option<usize> {
        if b.h >= SMALL {
            return None;
        }
        let c = b.center();
        let inside = |p: &Box2| (c[0] - p.x).min(p.r() - c[0]).min(c[1] - p.y).min(p.b() - c[1]) / p.h;
        let fits = |p: &Box2| b.h >= SHARE * p.h || p.h <= PARTS[PARTS.len() - 1].0;
        (0..self.parts.len()).filter(|i| fits(&self.parts[*i])).max_by(|a, b| inside(&self.parts[*a]).total_cmp(&inside(&self.parts[*b])))
    }
}
/// Everybody in a picture: as a whole and in halves of it, as their size counts in the same way. (The same one twice does no harm: it is asked whether somebody is there. Who is cut off at the edge of a
/// part is whole in another one, and would be somebody without a head here.)
fn people(seen: &Seen) -> Result<Vec<Box2>> {
    let mut parts = vec![Box2::FULL];
    parts.extend((0..9).map(|k| Box2::new((k % 3) as f32 * 0.25, (k / 3) as f32 * 0.25, 0.5, 0.5)));
    Ok(seen.people(&parts)?.into_iter().zip(&parts).flat_map(|(l, part)| l.into_iter().filter(|b| b.1 >= 0.5 && !cut(part, &b.0)).map(|b| b.0)).collect())
}
/// From this share of the height on the whole picture finds a face.
const SMALL: f32 = 0.15;
/// It reaches to an edge of a part that is none of the picture.
fn cut(part: &Box2, b: &Box2) -> bool {
    let near = 0.01 * part.w;
    part.x > 0.0 && b.x < part.x + near || part.y > 0.0 && b.y < part.y + near || part.r() < 0.999 && b.r() > part.r() - near || part.b() < 0.999 && b.b() > part.b() - near
}
/// What several parts found is one face: of two that lie on each other the one that is not cut off at the edge of its part, then the surer one.
fn once<'a>(l: impl Iterator<Item = (Vec<Found>, &'a Box2)>) -> Vec<Found> {
    let mut v: Vec<(bool, Found)> = l
        .flat_map(|(v, part)| {
            v.into_iter().map(move |f| (cut(part, &f.face.bounds), f))
        })
        .collect();
    // (who is seen in the whole picture is that one, whatever a part of it shows of them)
    v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.part.cmp(&b.1.part)).then(b.1.face.confidence.total_cmp(&a.1.face.confidence)));
    let mut out: Vec<Found> = vec![];
    for (cut, f) in v {
        let b = f.face.bounds;
        // (two people side by side or behind each other do not share the middle of their faces; what an edge left of one lies somewhere on it)
        let least = if cut { 0.3 } else { 0.6 };
        let same = |o: &Box2| o.iou(&b) > 0.35 || o.intersect(&b).area() > least * o.area().min(b.area());
        if !out.iter().any(|o| same(&o.face.bounds)) {
            out.push(f)
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_part_that_is_as_it_was_is_told_from_one_into_which_somebody_comes() {
        let wall = |n: u32, who: Option<[u32; 2]>| -> Picture {
            // (the noise of a camera)
            let v = |x: u32, y: u32| { let h = (x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ n.wrapping_mul(83492791)).wrapping_mul(2654435761) >> 28; 110 + h as u8 };
            let rgb: Vec<u8> = (0..1920 * 1080u32).flat_map(|k| { let (x, y) = (k % 1920, k / 1920); let g = match who { Some([a, b]) if x.abs_diff(a) < 12 && y.abs_diff(b) < 16 => 150, _ => v(x, y) }; [g; 3] }).collect();
            Picture::from_rgb(1920, 1080, &rgb)
        };
        let (a, b, c) = (light(&wall(1, None)), light(&wall(2, None)), light(&wall(3, Some([700, 500]))));
        let changed = |x: &[u8], y: &[u8]| all().iter().filter(|p| !same(p, x, y)).cloned().collect::<Vec<_>>();
        assert_eq!(changed(&a, &b), vec![], "noise alone");
        let in_it = changed(&a, &c);
        let at = [700.0 / 1920.0, 500.0 / 1080.0];
        assert!(all().iter().all(|p| (!p.contains(at) || in_it.contains(p)) && (p.scaled(1.3).contains(at) || !in_it.contains(p))), "{in_it:?}");
    }
    #[test]
    fn every_place_lies_well_inside_of_a_part() {
        // (all of a face that is no higher than what parts overlap by is in one of them)
        let v = all();
        assert_eq!(v.len(), parts());
        for size in [SMALLEST, 0.04, 0.06, 0.08, 0.1] {
            let part = |p: &&Box2| if size <= 0.04 { p.h < 0.3 } else { p.h > 0.3 };
            for k in 0..10_000 {
                let (x, y) = ((k % 100) as f32 / 99.0 * (1.0 - size), (k / 100) as f32 / 99.0 * (1.0 - size));
                assert!(v.iter().filter(part).any(|p| p.x <= x + 1e-5 && p.y <= y + 1e-5 && p.r() >= x + size - 1e-5 && p.b() >= y + size - 1e-5), "{size}: {x} {y}")
            }
        }
    }
}
