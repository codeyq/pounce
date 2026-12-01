//! Sound that runs with its picture stays in the picture's clip. This decides which sound that is, for writing.
use crate::walk::{Joint, joint_frames, joints};
use pn_base::*;
use pn_model::*;
use std::collections::{HashMap, HashSet};

/// Which sound clips go into which picture clips.
#[derive(Debug, Default)]
pub(super) struct Merge<'a> {
    /// Picture clip → (audio track index, sound clip).
    pub sound: HashMap<Id, Vec<(usize, &'a Clip)>>,
    pub merged: HashSet<Id>,
    /// Picture clips whose head (tail) transition also crossfades the sound.
    pub head: HashSet<Id>,
    pub tail: HashSet<Id>,
    fit: Fit,
}
/// Frames before and after the cut that a transition is written with, by the clip that comes. Final Cut needs media beside the cut for all of them
/// ("Encountered an unexpected value" at the transition otherwise, and nothing at all is imported).
#[derive(Debug, Default)]
struct Fit(HashMap<Id, [i64; 2]>);
impl Fit {
    fn of(p: &Project, s: &Sequence) -> Fit {
        let mut out = HashMap::new();
        for t in s.video.iter().chain(&s.audio) {
            for j in joints(t) {
                let Some(r) = j.right.filter(|_| j.left.is_some()) else { continue };
                let id = t.clips[r].id;
                let Ok(room) = pn_model::edit::Room::at(p, s, id, true) else { continue };
                let (b, a) = joint_frames(&j, s.rate);
                out.insert(id, [b.min(room.before.unwrap_or(b)), a.min(room.after.unwrap_or(a))]);
            }
        }
        Fit(out)
    }
}
/// Frames [start, end) of a transition with the clips it joins.
type Window = (Time, Time, Option<Id>, Option<Id>);
fn windows(t: &Track, list: &[Joint]) -> Vec<Window> {
    list.iter().map(|j| (j.start(), j.end(), j.left.map(|i| t.clips[i].id), j.right.map(|i| t.clips[i].id))).collect()
}

impl<'a> Merge<'a> {
    pub fn of(p: &Project, s: &'a Sequence) -> Merge<'a> {
        let mut m = Merge { fit: Fit::of(p, s), ..Default::default() };
        let mut groups: HashMap<Id, Vec<(usize, &TrackRef, &'a ClipRef)>> = HashMap::new();
        for (i, t) in s.audio.iter().enumerate() {
            for c in t.clips.iter().filter(|c| c.link != 0) {
                groups.entry(c.link).or_default().push((i, t, c));
            }
        }
        for (vi, t) in s.video.iter().enumerate() {
            for v in t.clips.iter().filter(|c| c.link != 0 && carries_sound(p, c)) {
                let mut taken: Vec<(usize, &Clip)> = vec![];
                for (ai, at, a) in groups.get(&v.link).into_iter().flatten() {
                    let free = !m.merged.contains(&a.id)
                        && taken
                            .iter()
                            .all(|(_, x)| (x.stream, x.channel_mode) != (a.stream, a.channel_mode) && offset_cut(v, x).is_none());
                    // only media clips can say which component is which track
                    let placed = v.kind == ClipKind::Media || (taken.is_empty() && *ai == vi);
                    let same_track = at.muted == t.muted;
                    if free && placed && same_track && fits(v, a) && (offset_cut(v, a).is_none() || taken.is_empty()) {
                        taken.push((*ai, &***a));
                        m.merged.insert(a.id);
                    }
                }
                if !taken.is_empty() {
                    m.sound.insert(v.id, taken);
                }
            }
        }
        let picture: Vec<Window> = s.video.iter().flat_map(|t| windows(t, &m.joints(s, t))).collect();
        let sound: Vec<Window> = s.audio.iter().flat_map(|t| windows(t, &m.joints(s, t))).collect();
        m.separate(&picture, &sound);
        m
    }
    /// The transitions of a track as they are written: on frames, no longer than the media beside their cut.
    pub fn joints<'t>(&self, s: &Sequence, t: &'t Track) -> Vec<Joint<'t>> {
        let mut v = joints(t);
        v.retain_mut(|j| {
            let [b, a] = match j.right.filter(|_| j.left.is_some()).and_then(|r| self.fit.0.get(&t.clips[r].id)) {
                Some(x) => *x,
                None => return true,
            };
            (j.before, j.after) = (s.rate.from_frame(b), s.rate.from_frame(a));
            a + b > 0
        });
        v
    }
    /// Transitions that have become shorter, or none at all: (where, what is left of it).
    pub fn short(&self, s: &Sequence) -> Vec<(String, bool)> {
        let mut out = vec![];
        for t in s.video.iter().chain(&s.audio) {
            for j in joints(t) {
                let Some(r) = j.right.filter(|_| j.left.is_some()) else { continue };
                let (b, a) = joint_frames(&j, s.rate);
                if let Some(x) = self.fit.0.get(&t.clips[r].id).filter(|x| x[0] + x[1] < a + b) {
                    let kind = crate::transitions::display_name(&j.tr.kind);
                    out.push((
                        format!("{kind}, {} of {} frames, {}", x[0] + x[1], a + b, crate::walk::place(s, t, &t.clips[r])),
                        x[0] + x[1] > 0,
                    ));
                }
            }
        }
        out
    }
    /// Takes sound out again whose transitions are not those of its picture, until all that is left agrees.
    fn separate(&mut self, picture: &[Window], sound: &[Window]) {
        let by_left: HashMap<Id, &Window> = picture.iter().filter_map(|w| Some((w.2?, w))).collect();
        let by_right: HashMap<Id, &Window> = picture.iter().filter_map(|w| Some((w.3?, w))).collect();
        loop {
            let home: HashMap<Id, Id> = self.sound.iter().flat_map(|(v, l)| l.iter().map(move |(_, a)| (a.id, *v))).collect();
            let mut out: HashSet<Id> = HashSet::new();
            (self.head, self.tail) = Default::default();
            for (start, end, left, right) in sound {
                let ends: Vec<Id> = left.iter().chain(right).copied().collect();
                let homes: Vec<Option<Id>> = ends.iter().map(|a| home.get(a).copied()).collect();
                if homes.iter().all(Option::is_none) {
                    continue;
                }
                let want = (left.and_then(|l| home.get(&l).copied()), right.and_then(|r| home.get(&r).copied()));
                let shown = want.1.and_then(|v| by_right.get(&v)).or_else(|| want.0.and_then(|v| by_left.get(&v)));
                let agrees =
                    homes.iter().all(Option::is_some) && shown.is_some_and(|w| (w.0, w.1, w.2, w.3) == (*start, *end, want.0, want.1));
                if !agrees {
                    out.extend(ends.iter().filter(|a| home.contains_key(a)));
                } else if let Some(v) = want.1 {
                    self.head.insert(v);
                } else if let Some(v) = want.0 {
                    self.tail.insert(v);
                }
            }
            if out.is_empty() {
                return;
            }
            self.merged.retain(|a| !out.contains(a));
            for l in self.sound.values_mut() {
                l.retain(|(_, a)| !out.contains(&a.id));
            }
            self.sound.retain(|_, l| !l.is_empty());
        }
    }
}
impl Merge<'_> {
    /// Linked clips that will not be found to belong together again: those that neither run in the picture's clip nor are its sound, detached.
    pub fn lost_links(&self, s: &Sequence) -> Vec<String> {
        let mut first: HashMap<Id, &Clip> = HashMap::new();
        let mut out = vec![];
        for (picture, t) in s.video.iter().map(|t| (true, t)).chain(s.audio.iter().map(|t| (false, t))) {
            for c in t.clips.iter().filter(|c| c.link != 0 && !self.merged.contains(&c.id)) {
                let Some(v) = first.get(&c.link) else {
                    first.insert(c.link, c);
                    continue;
                };
                let detached = !picture
                    && (v.media, v.sequence, v.start, v.dur, v.src_in) == (c.media, c.sequence, c.start, c.dur, c.src_in)
                    && c.has_source()
                    && !self.sound.contains_key(&v.id);
                if !detached {
                    out.push(crate::walk::place(s, t, c));
                }
            }
        }
        out
    }
    /// Sound and picture of one source over the same time that are not linked: they read back as a clip and its detached sound, linked.
    pub fn gained_links(&self, s: &Sequence) -> Vec<String> {
        let key = |c: &Clip| (c.media, c.sequence, c.start, c.dur, c.src_in);
        let pictures: HashMap<_, Id> = s
            .video
            .iter()
            .flat_map(|t| &t.clips)
            .filter(|c| c.has_source() && !self.sound.contains_key(&c.id))
            .map(|c| (key(c), c.link))
            .collect();
        let sounds = s
            .audio
            .iter()
            .flat_map(|t| t.clips.iter().map(move |c| (t, c)))
            .filter(|(_, c)| c.has_source() && !self.merged.contains(&c.id));
        sounds
            .filter(|(_, c)| pictures.get(&key(c)).is_some_and(|l| c.link == 0 || *l != c.link))
            .map(|(t, c)| crate::walk::place(s, t, c))
            .collect()
    }
}
fn carries_sound(p: &Project, c: &Clip) -> bool {
    match c.kind {
        ClipKind::Media => p.media_item(c.media).is_some_and(|m| m.info.has_audio() && m.info.has_video() && !m.info.is_still()),
        ClipKind::Compound | ClipKind::Multicam => true,
        _ => false,
    }
}
/// Sound that is in sync but starts or ends elsewhere than the picture (a J or L cut).
pub(super) fn offset_cut(v: &Clip, a: &Clip) -> Option<()> {
    (v.start != a.start || v.dur != a.dur).then_some(())
}
fn fits(v: &Clip, a: &Clip) -> bool {
    let same = v.kind == a.kind
        && v.media == a.media
        && v.sequence == a.sequence
        && v.enabled == a.enabled
        && v.name == a.name
        && a.markers.is_empty();
    let retimed = (v.speed, v.reverse, v.freeze, &v.remap) == (a.speed, a.reverse, a.freeze, &a.remap);
    if !same || !retimed {
        return false;
    }
    if offset_cut(v, a).is_none() {
        return v.src_in == a.src_in && (v.remap.len() < 2 || v.key_origin == a.key_origin);
    }
    let plain = v.kind == ClipKind::Media && v.speed == 1.0 && !v.reverse && !v.freeze && v.remap.len() < 2;
    plain && a.src_in - v.src_in == a.start - v.start && a.head.is_none() && a.tail.is_none()
}
