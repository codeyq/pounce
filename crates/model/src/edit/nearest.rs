//! Edit points and clips chosen by direction: the nearest to a time, the next one across tracks and edits, the sides of an edit, its picture and its sound.
use crate::model::*;
use pn_base::*;

/// Where clips of a track meet, or one of them begins or ends.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EditPoint {
    pub track: Id,
    pub t: Time,
    pub left: Option<Id>,
    pub right: Option<Id>,
}
/// Which edges of an edit point are meant.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum EditSide {
    /// The end of what is before it.
    Out,
    /// The start of what is after it.
    In,
    #[default]
    Both,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Toward {
    Left,
    Right,
    Up,
    Down,
}
/// Picture and sound of linked clips.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum EditMedium {
    Picture,
    Sound,
    #[default]
    Both,
}
impl EditSide {
    pub const IDS: [&'static str; 3] = ["out", "in", "both"];
    pub fn of(s: &str) -> Option<EditSide> {
        Self::IDS.iter().position(|x| *x == s).map(|i| [EditSide::Out, EditSide::In, EditSide::Both][i])
    }
}
impl Toward {
    pub const IDS: [&'static str; 4] = ["left", "right", "up", "down"];
    pub fn of(s: &str) -> Option<Toward> {
        Self::IDS.iter().position(|x| *x == s).map(|i| [Toward::Left, Toward::Right, Toward::Up, Toward::Down][i])
    }
}
impl EditMedium {
    pub const IDS: [&'static str; 3] = ["video", "audio", "both"];
    pub fn of(s: &str) -> Option<EditMedium> {
        Self::IDS.iter().position(|x| *x == s).map(|i| [EditMedium::Picture, EditMedium::Sound, EditMedium::Both][i])
    }
}
/// An edge of a clip: (clip, at its end).
pub type EdgeAt = (Id, bool);

impl EditPoint {
    /// Its edges on a side; where it has none on that side (a clip that nothing touches) the one that it has.
    pub fn edges(&self, side: EditSide) -> Vec<EdgeAt> {
        let (l, r) = (self.left.map(|c| (c, true)), self.right.map(|c| (c, false)));
        match side {
            EditSide::Both => [l, r].into_iter().flatten().collect(),
            EditSide::Out => l.or(r).into_iter().collect(),
            EditSide::In => r.or(l).into_iter().collect(),
        }
    }
}
fn point(k: &Track, i: usize, tail: bool) -> EditPoint {
    let c = &k.clips[i];
    let (left, right, t) = match tail {
        false => (k.adjacent_prev(i).map(|x| x.id), Some(c.id), c.start),
        true => (Some(c.id), k.adjacent_next(i).map(|x| x.id), c.end()),
    };
    EditPoint { track: k.id, t, left, right }
}
/// The edit point of an edge.
pub fn edit_point(q: &Sequence, (clip, tail): EdgeAt) -> Option<EditPoint> {
    q.find(clip).map(|(k, i, _)| point(k, i, tail))
}
/// The edit points of a track in their order.
pub fn points_of(k: &Track) -> Vec<EditPoint> {
    let mut v: Vec<EditPoint> = vec![];
    for i in 0..k.clips.len() {
        for tail in [false, true] {
            let p = point(k, i, tail);
            if v.last() != Some(&p) {
                v.push(p)
            }
        }
    }
    v
}
/// The edit point nearest to a time on the tracks that count. A cut between two clips goes before an open end at the same distance.
pub fn nearest_edit(q: &Sequence, t: Time, counts: &dyn Fn(&Track) -> bool) -> Option<EditPoint> {
    let mut best: Option<(i64, EditPoint)> = None;
    for k in q.tracks().filter(|k| !k.locked && counts(k)) {
        let i = k.lower_bound(t);
        for n in i.saturating_sub(1)..(i + 2).min(k.clips.len()) {
            for tail in [false, true] {
                let p = point(k, n, tail);
                let d = (p.t - t).abs().0 * 2 + (p.left.is_none() || p.right.is_none()) as i64;
                if best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, p));
                }
            }
        }
    }
    best.map(|b| b.1)
}
/// The clip at a time on the tracks that count, of pictures the topmost one; else the nearest.
pub fn nearest_clip(q: &Sequence, t: Time, counts: &dyn Fn(&Track) -> bool) -> Option<Id> {
    let far = |c: &Clip| if c.contains(t) { 0 } else { (c.start - t).0.max((t - c.end()).0 + 1) };
    q.video
        .iter()
        .rev()
        .chain(&q.audio)
        .chain(&q.subs)
        .filter(|k| !k.locked && counts(k))
        .filter_map(|k| k.clips.iter().min_by_key(|c| far(c)))
        .min_by_key(|c| far(c))
        .map(|c| c.id)
}
/// Tracks as they stand below each other, those without clips and locked ones left out.
fn rows(q: &Sequence) -> Vec<&Track> {
    q.subs.iter().rev().chain(q.video.iter().rev()).chain(&q.audio).map(|t| &**t).filter(|t| !t.clips.is_empty() && !t.locked).collect()
}
fn beside<'a>(q: &'a Sequence, track: Id, to: Toward) -> Option<&'a Track> {
    let v = rows(q);
    let i = v.iter().position(|t| t.id == track)?;
    let n = if to == Toward::Up { i.checked_sub(1)? } else { i + 1 };
    v.get(n).copied()
}
/// Edges by the edit points that they are of, with the side that is meant of each.
pub fn by_point(q: &Sequence, edges: &[EdgeAt]) -> Vec<(EditPoint, EditSide)> {
    let mut v: Vec<(EditPoint, EditSide)> = vec![];
    for e in edges {
        let Some(p) = edit_point(q, *e) else { continue };
        let side = if e.1 { EditSide::Out } else { EditSide::In };
        match v.iter_mut().find(|x| x.0 == p) {
            Some(x) if x.1 != side => x.1 = EditSide::Both,
            Some(_) => {}
            None => v.push((p, side)),
        }
    }
    v
}
fn gather(list: impl IntoIterator<Item = EdgeAt>) -> Vec<EdgeAt> {
    let mut v: Vec<EdgeAt> = vec![];
    for e in list {
        if !v.contains(&e) {
            v.push(e)
        }
    }
    v
}
/// The edit points beside the ones that are chosen, with the same sides; one that has none there stays.
pub fn edges_beside(q: &Sequence, edges: &[EdgeAt], to: Toward) -> Vec<EdgeAt> {
    let next = |p: &EditPoint| -> Option<EditPoint> {
        if matches!(to, Toward::Up | Toward::Down) {
            return points_of(beside(q, p.track, to)?).into_iter().min_by_key(|x| ((x.t - p.t).abs(), x.t));
        }
        let v = points_of(q.track(p.track)?);
        let i = v.iter().position(|x| x == p)?;
        v.get(if to == Toward::Left { i.checked_sub(1)? } else { i + 1 }).copied()
    };
    // the side that is meant stays meant, where an open end has only the other as well
    let side = |p: &EditPoint, s: EditSide| if p.left.is_none() || p.right.is_none() { EditSide::Both } else { s };
    gather(by_point(q, edges).into_iter().flat_map(|(p, s)| next(&p).unwrap_or(p).edges(side(&p, s))))
}
/// The clips beside the ones that are chosen: on the same track the one before or after; on the next track the one that lies with them the longest,
/// else the nearest. One that has none there stays.
pub fn clips_beside(q: &Sequence, clips: &[Id], to: Toward) -> Vec<Id> {
    let next = |id: Id| -> Option<Id> {
        let (k, i, c) = q.find(id)?;
        if let Toward::Left | Toward::Right = to {
            return k.clips.get(if to == Toward::Left { i.checked_sub(1)? } else { i + 1 }).map(|c| c.id);
        }
        let with = |x: &Clip| (c.end().min(x.end()) - c.start.max(x.start)).0;
        beside(q, k.id, to)?.clips.iter().max_by_key(|x| (with(x), std::cmp::Reverse(x.start))).map(|x| x.id)
    };
    let mut v: Vec<Id> = vec![];
    for c in clips {
        let n = next(*c).unwrap_or(*c);
        if !v.contains(&n) {
            v.push(n)
        }
    }
    v
}
/// The clips from a time on, or back from it, with those that lie there.
pub fn clips_from(q: &Sequence, at: Time, later: bool, on: &dyn Fn(&Track) -> bool) -> Vec<Id> {
    q.tracks().filter(|k| on(k)).flat_map(|k| &k.clips).filter(|c| if later { c.end() > at } else { c.start <= at }).map(|c| c.id).collect()
}
/// Both edges of the chosen edit points, or the one on a side.
pub fn edges_on(q: &Sequence, edges: &[EdgeAt], side: EditSide) -> Vec<EdgeAt> {
    gather(by_point(q, edges).into_iter().flat_map(|(p, _)| p.edges(side)))
}
/// What in, out and both follows on what is chosen now: both, then the end before it, then the start after it.
pub fn next_side(q: &Sequence, edges: &[EdgeAt]) -> EditSide {
    let v = by_point(q, edges);
    let all = |s: EditSide| v.iter().filter(|(p, _)| p.left.is_some() && p.right.is_some()).all(|x| x.1 == s);
    match () {
        _ if all(EditSide::Both) => EditSide::Out,
        _ if all(EditSide::Out) => EditSide::In,
        _ => EditSide::Both,
    }
}
/// The edges of clips linked with these at the same time.
fn linked(q: &Sequence, edges: &[EdgeAt]) -> Vec<EdgeAt> {
    let at = |c: &Clip, tail: bool| if tail { c.end() } else { c.start };
    let mut v = edges.to_vec();
    for (id, tail) in edges {
        let Some(c) = q.clip(*id).filter(|c| c.link != 0) else { continue };
        let with = q.tracks().filter(|k| !k.locked).flat_map(|k| &k.clips).filter(|x| x.link == c.link && at(x, *tail) == at(c, *tail));
        v.extend(with.map(|x| (x.id, *tail)));
    }
    gather(v)
}
fn heard(q: &Sequence, id: Id) -> bool {
    q.find(id).is_some_and(|f| f.0.kind == TrackKind::Audio)
}
/// The chosen edges with those of the linked clips at the same time, or of them those of the picture or of the sound alone.
pub fn edges_of(q: &Sequence, edges: &[EdgeAt], what: EditMedium) -> Vec<EdgeAt> {
    let all = linked(q, edges);
    match what {
        EditMedium::Both => all,
        EditMedium::Picture => all.into_iter().filter(|e| !heard(q, e.0)).collect(),
        EditMedium::Sound => all.into_iter().filter(|e| heard(q, e.0)).collect(),
    }
}
/// What follows on what is chosen now: both, the picture, the sound.
pub fn next_medium(q: &Sequence, edges: &[EdgeAt]) -> EditMedium {
    let (sound, picture) = (edges.iter().any(|e| heard(q, e.0)), edges.iter().any(|e| !heard(q, e.0)));
    match (picture, sound) {
        (true, true) => EditMedium::Picture,
        (true, false) if linked(q, edges).iter().any(|e| heard(q, e.0)) => EditMedium::Sound,
        _ => EditMedium::Both,
    }
}
