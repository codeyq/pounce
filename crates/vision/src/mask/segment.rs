//! From pictures to mask tracks: segmentation per frame, instances followed through the clip.
use super::finish::{Edges, Plate, between, finish_with};
use super::{Mask, MaskTrack, Subject};
use crate::apple::{self, Instances, Level, PersonSegmenter};
use crate::frames::*;
use crate::geom::Box2;
use pn_base::*;
use pn_media::VideoSource;
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Copy, Clone, Debug)]
pub struct SegmentOptions {
    pub subject: Subject,
    /// Longest side of the mask.
    pub size: u32,
    /// 0 = every frame on its own, 1 = strongest temporal smoothing.
    pub steady: f32,
    /// Follow the edges of the picture.
    pub refine: bool,
    /// Of a photo, parts of faces: of whoever is at this place alone.
    pub at: Option<[f32; 2]>,
}
impl Default for SegmentOptions {
    fn default() -> Self {
        SegmentOptions { subject: Subject::People, size: 960, steady: 0.7, refine: true, at: None }
    }
}

/// Assigns the instances of each frame to running numbers by overlap with where they were.
#[derive(Default)]
pub struct Follower {
    last: Vec<Seen>,
    next: u32,
}
struct Seen {
    id: u32,
    mask: Mask,
    /// Normalized center and its motion per frame.
    at: [f32; 2],
    v: [f32; 2],
    missing: u32,
}
pub(super) fn centroid(m: &Mask) -> [f32; 2] {
    let (mut s, mut x, mut y) = (0f64, 0f64, 0f64);
    for (i, v) in m.v.iter().enumerate() {
        s += *v as f64;
        x += *v as f64 * (i as u32 % m.w) as f64;
        y += *v as f64 * (i as u32 / m.w) as f64;
    }
    if s == 0.0 { [0.5, 0.5] } else { [((x / s + 0.5) / m.w as f64) as f32, ((y / s + 0.5) / m.h as f64) as f32] }
}
fn moved_iou(a: &Mask, b: &Mask, d: [f32; 2]) -> f32 {
    let (dx, dy) = ((d[0] * a.w as f32).round() as i64, (d[1] * a.h as f32).round() as i64);
    let (mut i, mut u) = (0u64, 0u64);
    for y in (0..a.h as i64).step_by(2) {
        for x in (0..a.w as i64).step_by(2) {
            let p = b.v[(y * b.w as i64 + x) as usize];
            let (sx, sy) = (x - dx, y - dy);
            let q = if sx < 0 || sy < 0 || sx >= a.w as i64 || sy >= a.h as i64 { 0 } else { a.v[(sy * a.w as i64 + sx) as usize] };
            i += p.min(q) as u64;
            u += p.max(q) as u64;
        }
    }
    if u == 0 { 0.0 } else { i as f32 / u as f32 }
}
impl Follower {
    /// Number of each mask; the same number means the same thing as in earlier frames.
    pub fn assign(&mut self, masks: &[Mask]) -> Vec<u32> {
        let mut pairs: Vec<(f32, usize, usize)> = vec![];
        for (i, s) in self.last.iter().enumerate() {
            for (j, m) in masks.iter().enumerate() {
                let k = (s.missing + 1) as f32;
                let d = centroid(m);
                // where it would be if it went on moving, or simply stayed; the actual displacement settles large motions
                let o = moved_iou(&s.mask, m, [s.v[0] * k, s.v[1] * k])
                    .max(s.mask.iou(m))
                    .max(moved_iou(&s.mask, m, [d[0] - s.at[0], d[1] - s.at[1]]) * 0.8);
                let far = (d[0] - s.at[0] - s.v[0] * k).hypot(d[1] - s.at[1] - s.v[1] * k);
                if o > 0.25 && far < 0.25 {
                    pairs.push((o - far, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let (mut owner, mut used) = (vec![None; masks.len()], vec![false; self.last.len()]);
        for (_, i, j) in pairs {
            if owner[j].is_none() && !used[i] {
                (owner[j], used[i]) = (Some(i), true);
            }
        }
        let mut ids = vec![];
        for (j, m) in masks.iter().enumerate() {
            let at = centroid(m);
            match owner[j] {
                Some(i) => {
                    let s = &mut self.last[i];
                    let k = (s.missing + 1) as f32;
                    s.v = [0.5 * s.v[0] + 0.5 * (at[0] - s.at[0]) / k, 0.5 * s.v[1] + 0.5 * (at[1] - s.at[1]) / k];
                    (s.at, s.mask, s.missing) = (at, m.clone(), 0);
                    ids.push(s.id);
                }
                None => {
                    self.next += 1;
                    self.last.push(Seen { id: self.next, mask: m.clone(), at, v: [0.0; 2], missing: 0 });
                    ids.push(self.next);
                }
            }
        }
        for (i, u) in used.iter().enumerate() {
            if !u {
                self.last[i].missing += 1;
            }
        }
        self.last.retain(|s| s.missing <= 12);
        ids
    }
}
/// The instance under a normalized point, the smallest one when several overlap.
pub fn pick(masks: &[Mask], p: [f32; 2]) -> Option<usize> {
    (0..masks.len()).filter(|i| masks[*i].at(p) > 0.5).min_by(|a, b| masks[*a].area().total_cmp(&masks[*b].area()))
}

/// What stands at a place (0..1) of a frame: a person, or a thing in front of the background. None: only background. `view` must be a display view.
pub fn subject_at(src: &Arc<dyn VideoSource>, frame: i64, view: View, size: u32, p: [f32; 2]) -> Result<Option<Subject>> {
    let pic = grab(src, frame, &Want::picture(size.max(320), view))?.picture.context("no picture")?;
    let masks = |k: Instances| -> Result<Vec<Mask>> {
        Ok(apple::instance_masks(&pic, k)?.iter().map(|m| Mask::from_raw(m, pic.w, pic.h)).filter(|m| m.area() > 2e-4).collect())
    };
    let people = masks(Instances::Person)?;
    if let Some(m) = pick(&people, p).and_then(|k| people.get(k)) {
        if witnesses(&pic)?.iter().any(|b| covered(m, b) > 0.3) {
            return Ok(Some(Subject::EachPerson));
        }
    }
    if pick(&masks(Instances::Foreground)?, p).is_some() {
        return Ok(Some(Subject::Objects));
    }
    // (one that stands out from what is around it, though not in the whole frame)
    Ok(super::pressed::stands_out(&pic, p)?.then_some(Subject::Objects))
}
/// Share of a box that a mask covers.
pub(crate) fn covered(m: &Mask, b: &Box2) -> f32 {
    let b = b.clamped();
    let mut s = 0.0;
    for j in 0..12 {
        for i in 0..12 {
            s += m.at([b.x + b.w * (i as f32 + 0.5) / 12.0, b.y + b.h * (j as f32 + 0.5) / 12.0]);
        }
    }
    s / 144.0
}
/// Places where an independent detector sees somebody.
pub(crate) fn witnesses(p: &Picture) -> Result<Vec<Box2>> {
    let mut v: Vec<Box2> = apple::faces(p, false, false)?.iter().map(|f| f.bounds).collect();
    v.extend(apple::people(p, true)?.iter().map(|b| b.0));
    v.extend(apple::people(p, false)?.iter().map(|b| b.0));
    Ok(v)
}
/// The part of somebody that the network of everybody has to see.
const SEEN: f64 = 0.25;
/// Frames between two checks of person masks against the face and body detectors.
const WITNESS: i64 = 5;
/// Neighbours used on either side.
pub(super) const REACH: i64 = 2;
/// The sky is looked for in every so many frames, and goes along with the picture between them: what knows it takes as long as ten frames of film may.
const SKY: i64 = 4;
/// Frames that are so much unlike (on average, of 255) are of two shots.
const CUT: f32 = 24.0;
/// How unlike two pictures are.
fn unlike(a: &Picture, b: &[u8]) -> f32 {
    let v = spots(a);
    if v.len() != b.len() { return f32::MAX }
    v.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f32).sum::<f32>() / v.len().max(1) as f32
}
/// Some of its pixels.
fn spots(p: &Picture) -> Vec<u8> {
    let (w, h) = (p.w as usize, p.h as usize);
    (0..64 * 36).flat_map(|i| { let o = ((i / 64 * 2 + 1) * h / 72 * w + (i % 64 * 2 + 1) * w / 128) * 4; [p.bgra[o], p.bgra[o + 1], p.bgra[o + 2]] }).collect()
}
struct Entry {
    index: i64,
    plate: Plate,
    /// Instance number and raw mask.
    raw: Vec<(u32, Mask)>,
}
/// Segments frames `from..=to`; one track per subject, only those that cover a visible area for at least a few frames. `view` must be a display view.
/// The person segmentation networks invent people in empty pictures, so a person counts only when a face or body detector saw one there too.
pub fn segment(
    src: &Arc<dyn VideoSource>,
    media: u64,
    stream: u32,
    from: i64,
    to: i64,
    view: View,
    o: &SegmentOptions,
    ctl: &Ctl,
) -> Result<Vec<MaskTrack>> {
    ensure!(from <= to, "no frames to segment");
    // a photo is one picture, and looked at longer
    let photo = o.size >= super::PHOTO && src.frame_count() == 1;
    let land = o.subject.of_land();
    let mut seg = (o.subject == Subject::People && !photo).then(|| PersonSegmenter::new(Level::Accurate));
    // (the edges of small parts of a face, and of the sky between leaves, are finer than what looks for edges)
    let looked = photo && matches!(o.subject, Subject::People | Subject::EachPerson);
    let refine = o.refine && (!o.subject.of_face() || o.subject == Subject::Hair && !photo || o.subject == Subject::Clothes) && !(photo && o.subject == Subject::Sky) && land.is_none();
    let edges = match o.subject {
        _ if !refine => Edges::Stay,
        Subject::People | Subject::EachPerson | Subject::Objects | Subject::Sky => Edges::Gently,
        _ => Edges::Moved,
    };
    let raw = matches!(view, View::Display(s) if s.tf.is_log() || s.tf == pn_color::Transfer::Linear);
    let film_sky = o.subject == Subject::Sky && !photo;
    let reach = if film_sky { SKY } else { REACH };
    // (of the sky: the frame that was looked at last, and what the last one of all was like)
    let (mut looked_at, mut like): (Option<i64>, _) = (None, vec![]);
    let mut follow = Follower::default();
    let mut window: VecDeque<Entry> = VecDeque::new();
    let mut tracks: Vec<MaskTrack> = vec![];
    let mut dims = (0, 0);
    let mut confirmed: Vec<u32> = vec![];
    let (mut people, mut known) = (Follower::default(), vec![]);
    // finishes the entry at position k of the window
    let emit = |window: &VecDeque<Entry>, k: usize, tracks: &mut Vec<MaskTrack>, dims: (u32, u32)| -> Result<()> {
        let e = &window[k];
        let empty = Mask::empty(dims.0, dims.1);
        let mut ids: Vec<u32> = window.iter().flat_map(|w| w.raw.iter().map(|r| r.0)).collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let find = |w: &Entry| w.raw.iter().find(|r| r.0 == id).map(|r| r.1.clone());
            let own = find(e);
            // a frame on which the subject was missed takes part only through its neighbours
            let around: Vec<(i64, &Plate, Mask)> = window
                .iter()
                .filter(|w| w.index != e.index && (w.index - e.index).abs() <= reach)
                .filter_map(|w| Some((w.index - e.index, &w.plate, find(w)?)))
                .collect();
            if own.is_none() && around.len() < 2 {
                continue;
            }
            let mut near: Vec<(i64, &Plate, &Mask)> = around.iter().map(|(d, p, m)| (*d, *p, m)).collect();
            let m = match &own {
                Some(m) => finish_with(&e.plate, m, &near, o.steady, edges)?,
                None => {
                    near.sort_by_key(|x| x.0.abs());
                    between(&e.plate, &near, edges)?
                }
            };
            let t = match tracks.iter_mut().find(|t| t.instance == id) {
                Some(t) => t,
                None => {
                    tracks.push(MaskTrack::new(media, stream, o.subject, id, e.index, dims.0, dims.1));
                    tracks.last_mut().unwrap()
                }
            };
            while t.first + (t.len() as i64) < e.index {
                t.push(&empty);
            }
            t.push(&m);
        }
        Ok(())
    };
    let mut k = 0usize;
    // every frame has its mask, also one that only repeats its neighbour
    read_all(src, Order::new(from, to), &Want::picture(o.size.max(320), view), ctl, |f| {
        let p = f.picture.context("no picture")?;
        dims = (p.w, p.h);
        let masks: Vec<Mask> = match (&mut seg, o.subject) {
            (Some(s), _) => {
                let mut all = Mask::from_raw(&s.next(&p)?, p.w, p.h);
                // what it misses of somebody the network that sees people one by one has: of those whom both see in part, or a detector sees
                let each: Vec<Mask> = apple::instance_masks(&p, Instances::Person)?.iter().map(|m| Mask::from_raw(m, p.w, p.h)).filter(|m| m.area() > 2e-4).collect();
                let ids = people.assign(&each);
                for (id, m) in ids.iter().zip(&each).filter(|x| !known.contains(x.0)).collect::<Vec<_>>() {
                    let (own, both) = m.v.iter().zip(&all.v).fold((0u64, 0u64), |(a, b), (x, y)| (a + *x as u64, b + *x.min(y) as u64));
                    if both as f64 >= SEEN * own as f64 {
                        known.push(*id)
                    }
                }
                if (f.index - from) % WITNESS == 0 && ids.iter().any(|i| !known.contains(i)) {
                    let boxes = witnesses(&p)?;
                    let seen: Vec<u32> = ids.iter().zip(&each).filter(|(i, m)| !known.contains(i) && boxes.iter().any(|b| covered(m, b) > 0.3)).map(|x| *x.0).collect();
                    known.extend(seen)
                }
                for (_, m) in ids.iter().zip(&each).filter(|x| known.contains(x.0)) {
                    all.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b))
                }
                vec![all]
            }
            (None, Subject::People) => super::photo::everybody(&p)?,
            (None, Subject::EachPerson) if photo => super::photo::each(&p)?,
            (None, Subject::EachPerson) => {
                apple::instance_masks(&p, Instances::Person)?.iter().map(|m| Mask::from_raw(m, p.w, p.h)).collect()
            }
            (None, Subject::Sky) if photo => vec![super::photo::sky(&p, raw)?],
            (None, _) if land.is_some() => vec![super::photo::land(&p, raw, land.unwrap_or(&[]))?],
            (None, Subject::Sky) => {
                let cut = unlike(&p, &like) > CUT;
                like = spots(&p);
                if cut || looked_at.is_none_or(|i| f.index - i >= SKY) || f.index == to {
                    looked_at = Some(f.index);
                    vec![super::photo::film_sky(&p, raw)?]
                } else {
                    vec![]
                }
            }
            (None, of) if of.of_face() => {
                let all = if matches!(of, Subject::FaceSkin | Subject::Skin | Subject::Hair | Subject::Clothes) { super::hair::find(&p, of, photo)? } else { super::parts::find(&p, of, photo)? };
                match o.at.filter(|_| photo) {
                    Some(q) => super::parts::of_one(&p, all, of, q)?.into_iter().collect(),
                    None => all,
                }
            }
            (None, _) => apple::instance_masks(&p, Instances::Foreground)?.iter().map(|m| Mask::from_raw(m, p.w, p.h)).collect(),
        };
        let least = if o.subject.of_face() { 1e-6 } else if photo { 2e-5 } else { 2e-4 };
        // (that there is no sky is known as well)
        let masks: Vec<Mask> = masks.into_iter().filter(|m| film_sky || m.area() > least).collect();
        let ids = if matches!(o.subject, Subject::People | Subject::Sky) || land.is_some() { vec![1; masks.len()] } else { follow.assign(&masks) };
        if looked {
            confirmed = ids.clone()
        }
        if !matches!(o.subject, Subject::Objects | Subject::Sky) && land.is_none() && !looked && !o.subject.of_face() && (f.index - from) % WITNESS == 0 && ids.iter().any(|i| !confirmed.contains(i)) {
            let boxes = witnesses(&p)?;
            confirmed.extend(
                ids.iter()
                    .zip(&masks)
                    .filter(|(i, m)| !confirmed.contains(i) && boxes.iter().any(|b| covered(m, b) > 0.3))
                    .map(|(i, _)| *i)
                    .collect::<Vec<_>>(),
            );
        }
        window.push_back(Entry { index: f.index, plate: Plate::new(&p)?, raw: ids.into_iter().zip(masks).collect() });
        if window.len() as i64 > reach {
            emit(&window, k, &mut tracks, dims)?;
            if k as i64 == reach {
                window.pop_front();
            } else {
                k += 1
            }
        }
        Ok(true)
    })?;
    while k < window.len() {
        emit(&window, k, &mut tracks, dims)?;
        k += 1;
    }
    let total = (to - from + 1) as usize;
    let least = (total / 20).clamp(1, 5);
    tracks.retain(|t| {
        (matches!(o.subject, Subject::Objects | Subject::Sky) || land.is_some() || o.subject.of_face() || confirmed.contains(&t.instance)) && t.frames.iter().filter(|f| !f.is_empty()).count() >= least
    });
    let empty = Mask::empty(dims.0, dims.1);
    for t in &mut tracks {
        while t.first + (t.len() as i64) <= to {
            t.push(&empty);
        }
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::super::tests::disc;
    use super::*;
    #[test]
    fn instances_keep_their_numbers() {
        let mut f = Follower::default();
        let at = |i: usize| {
            vec![disc(320, 180, [60.0 + 6.0 * i as f32, 90.0], 25.0, 2.0), disc(320, 180, [250.0 - 5.0 * i as f32, 80.0], 30.0, 2.0)]
        };
        let first = f.assign(&at(0));
        for i in 1..8 {
            let mut m = at(i);
            // the detector lists them in any order
            if i % 2 == 1 {
                m.reverse();
            }
            let mut ids = f.assign(&m);
            if i % 2 == 1 {
                ids.reverse();
            }
            assert_eq!(ids, first, "frame {i}");
        }
        // one disappears for a moment and comes back, something new gets a new number
        assert_eq!(f.assign(&at(8)[..1]), vec![first[0]]);
        assert_eq!(f.assign(&at(9)), first);
        let mut m = at(10);
        m.push(disc(320, 180, [160.0, 30.0], 12.0, 2.0));
        assert_eq!(f.assign(&m)[2], 3);
        assert_eq!(pick(&at(0), [60.0 / 320.0, 0.5]), Some(0));
        assert_eq!(pick(&at(0), [0.02, 0.02]), None);
    }
}
