//! What changed in a timeline between two snapshots, at the cost of what changed. A clip an edit did not touch is the same object in both
//! (`Arc::ptr_eq`); a kept `ClipRef` therefore names its content as long as it is kept (not its address: that is used again).
use crate::comp::Comp;
use crate::expr::{Ref, Who};
use crate::links;
use crate::model::*;
use crate::params::ParamSet;
use pn_base::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipChanges {
    /// Clips of both whose content differs, or that lie on another track now.
    pub changed: Vec<Id>,
    pub added: Vec<Id>,
    pub removed: Vec<Id>,
    /// Tracks were added, removed or reordered, or have other settings: labels of clips that did not change may read differently.
    pub tracks: bool,
}
impl ClipChanges {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.added.is_empty() && self.removed.is_empty() && !self.tracks
    }
}
impl Sequence {
    /// What turned `old` into this: the same timeline at another time (undo is a change like any other).
    pub fn changes_since(&self, old: &Sequence) -> ClipChanges {
        let mut out = ClipChanges::default();
        if std::ptr::eq(self, old) {
            return out;
        }
        out.tracks = self.tracks().count() != old.tracks().count() || self.tracks().zip(old.tracks()).any(|(a, b)| !same_track(a, b));
        // clips that are not the same object at the same place on both sides; those that stand in the same order on their track are told at once (a ripple
        // moves thousands), the others are looked for by their ids
        let mut gone: crate::ids::HashMap<Id, (Id, &ClipRef)> = Default::default();
        let mut come: Vec<(Id, &ClipRef, Option<&ClipRef>)> = vec![];
        let mut known = vec![];
        for t in self.tracks() {
            known.push(t.id);
            let Some(was) = old.track(t.id) else {
                come.extend(t.clips.iter().map(|c| (t.id, c, None)));
                continue;
            };
            if Arc::ptr_eq(t, was) {
                continue;
            }
            let (a, b) = (&t.clips[..], &was.clips[..]);
            let head = a.iter().zip(b).take_while(|(x, y)| Arc::ptr_eq(x, y)).count();
            let (a, b) = (&a[head..], &b[head..]);
            let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| Arc::ptr_eq(x, y)).count();
            let (a, b) = (&a[..a.len() - tail], &b[..b.len() - tail]);
            let mut k = 0;
            for c in a {
                let near = b.get(k..(k + 3).min(b.len())).and_then(|l| l.iter().position(|o| o.id == c.id));
                if let Some(j) = near {
                    gone.extend(b[k..k + j].iter().map(|c| (c.id, (t.id, c))));
                    k += j + 1
                }
                come.push((t.id, c, near.map(|_| &b[k - 1])))
            }
            gone.extend(b[k..].iter().map(|c| (c.id, (t.id, c))));
        }
        for t in old.tracks().filter(|t| !known.contains(&t.id)) {
            gone.extend(t.clips.iter().map(|c| (c.id, (t.id, c))));
        }
        for (track, c, o) in come {
            match o.map(|o| (track, o)).or_else(|| gone.remove(&c.id)) {
                None => out.added.push(c.id),
                Some((was, o)) if was != track || !Arc::ptr_eq(o, c) && **o != **c => out.changed.push(c.id),
                Some(_) => {}
            }
        }
        out.removed = gone.into_keys().collect();
        out.removed.sort_unstable();
        out
    }
}
fn same_track(a: &Track, b: &Track) -> bool {
    let Track { id, kind, name, label, locked, position_lock, muted, solo, sync_lock, target, auto_select, source, height, audio, afx, fx, feed, folder, style, language, others, by_ai, clips: _ } = a;
    (id, kind, name, label, locked, position_lock, muted, solo, by_ai) == (&b.id, &b.kind, &b.name, &b.label, &b.locked, &b.position_lock, &b.muted, &b.solo, &b.by_ai)
        && (sync_lock, target, auto_select, source, height, audio, afx, feed, folder, style, language, others)
            == (&b.sync_lock, &b.target, &b.auto_select, &b.source, &b.height, &b.audio, &b.afx, &b.feed, &b.folder, &b.style, &b.language, &b.others)
        && *fx == b.fx
}

/// Objects of one kind that two snapshots do not have in common.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectChanges {
    pub changed: Vec<Id>,
    pub added: Vec<Id>,
    pub removed: Vec<Id>,
}
impl ObjectChanges {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
    fn all(&self) -> HashSet<Id> {
        self.changed.iter().chain(&self.added).chain(&self.removed).copied().collect()
    }
    /// The same of timelines: one that is not read in either is the same (`Timelines::same`), and is not read for it.
    fn timelines(new: &crate::timelines::Timelines, old: &crate::timelines::Timelines) -> ObjectChanges {
        let mut out = ObjectChanges::default();
        for id in new.all_keys() {
            match old.contains_key(id) {
                false => out.added.push(*id),
                true if !new.same(id, old) && **new.get(id).expect("there") != **old.get(id).expect("there") => out.changed.push(*id),
                true => {}
            }
        }
        out.removed = old.all_keys().filter(|id| !new.contains_key(id)).copied().collect();
        out
    }
    fn of<T: PartialEq>(new: &BTreeMap<Id, Arc<T>>, old: &BTreeMap<Id, Arc<T>>) -> ObjectChanges {
        let mut out = ObjectChanges::default();
        for (id, x) in new {
            match old.get(id) {
                None => out.added.push(*id),
                Some(o) if !Arc::ptr_eq(x, o) && **x != **o => out.changed.push(*id),
                Some(_) => {}
            }
        }
        out.removed = old.keys().filter(|id| !new.contains_key(id)).copied().collect();
        out
    }
    fn listed<T: PartialEq>(new: &[T], old: &[T], id: impl Fn(&T) -> Id) -> ObjectChanges {
        let mut out = ObjectChanges::default();
        for x in new {
            match old.iter().find(|o| id(o) == id(x)) {
                None => out.added.push(id(x)),
                Some(o) if x != o => out.changed.push(id(x)),
                Some(_) => {}
            }
        }
        out.removed = old.iter().map(&id).filter(|i| !new.iter().any(|x| id(x) == *i)).collect();
        out
    }
}
/// What turned one snapshot of a project into another, beside the order of things.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectChanges {
    pub media: ObjectChanges,
    pub timelines: ObjectChanges,
    pub comps: ObjectChanges,
    pub groups: ObjectChanges,
    pub bins: ObjectChanges,
    pub stills: ObjectChanges,
    pub jobs: ObjectChanges,
    /// Colour settings, camera rules, folders of LUTs: every picture can be another one.
    pub look: bool,
    /// Name, defaults of new timelines, layout, the next job.
    pub other: bool,
}
impl ProjectChanges {
    pub fn is_empty(&self) -> bool {
        *self == ProjectChanges::default()
    }
}
/// A timeline as it is seen: its own clips, and those that show something else now although they are the same objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimelineChanges {
    pub clips: ClipChanges,
    /// Clips whose media, composition (their own or of an effect), nested timeline, group or linked parameter is another one.
    pub shown: Vec<Id>,
    /// Nothing looks certainly as before.
    pub all: bool,
}
impl TimelineChanges {
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty() && self.shown.is_empty() && !self.all
    }
}
impl Project {
    /// What turned `old` into this, object by object, at the cost of what changed.
    pub fn changes_since(&self, old: &Project) -> ProjectChanges {
        if std::ptr::eq(self, old) {
            return ProjectChanges::default();
        }
        // without `..`: a field that is added does not compile until somebody has decided here
        let Project {
            format: _,
            version: _,
            minor: _,
            uuid,
            name,
            path,
            foreign: _,
            sealed: _,
            next_id: _,
            lane: _,
            origins: _,
            default_rate,
            default_w,
            default_h,
            default_chosen,
            default_sample_rate,
            default_scaling,
            default_pixels,
            notes,
            color,
            camera_rules,
            media,
            sequences,
            comps,
            bins,
            media_fields,
            active_sequence,
            stills,
            groups,
            queue,
            draft,
            lut_dirs,
            luts,
            spaces,
            targets,
            vars,
            raw,
            burn,
            folders,
            snapshots,
            handoffs,
            story,
            scores,
            writing,
            networks,
            by_ai,
            consents,
            ui,
        } = self;
        ProjectChanges {
            media: ObjectChanges::of(media, &old.media),
            timelines: ObjectChanges::timelines(sequences, &old.sequences),
            comps: ObjectChanges::of(comps, &old.comps),
            groups: ObjectChanges::listed(groups, &old.groups, |g| g.id),
            bins: ObjectChanges::listed(bins, &old.bins, |b| b.id),
            stills: ObjectChanges::listed(stills, &old.stills, |s| s.id),
            jobs: ObjectChanges::listed(queue, &old.queue, |j| j.id),
            look: (color, camera_rules, lut_dirs, luts, targets, networks) != (&old.color, &old.camera_rules, &old.lut_dirs, &old.luts, &old.targets, &old.networks),
            other: (uuid, name, path, default_rate, default_w, default_h) != (&old.uuid, &old.name, &old.path, &old.default_rate, &old.default_w, &old.default_h)
                || (active_sequence, draft, ui) != (&old.active_sequence, &old.draft, &old.ui)
                || (default_chosen, default_sample_rate, default_scaling, default_pixels, notes, folders) != (&old.default_chosen, &old.default_sample_rate, &old.default_scaling, &old.default_pixels, &old.notes, &old.folders)
                // words of one's own stand in names and burn-ins, which are made when a job runs
                || (vars, raw, burn, snapshots, handoffs, story) != (&old.vars, &old.raw, &old.burn, &old.snapshots, &old.handoffs, &old.story)
                // (pictures that follow notes are asked about in `timeline_changes`)
                || scores != &old.scores
                // (it is asked about, nothing is drawn by it)
                || writing != &old.writing
                // fields of one's own: what is written in them, and how it is edited
                || media_fields != &old.media_fields
                // (what an AI did is said in the movies, never seen)
                || by_ai != &old.by_ai
                // (whose voice may be used: nothing is drawn or heard by it)
                || consents != &old.consents
                // (what is under a name never changes)
                || spaces != &old.spaces,
        }
    }
    /// What turned a timeline of `old` into what it shows now. A kept `ClipRef` names the content of a clip, not what its composition, its media,
    /// its nested timeline, its group or a parameter it is linked to is: whoever keeps pictures of clips asks this.
    pub fn timeline_changes(&self, old: &Project, seq: Id) -> TimelineChanges {
        let (Some(new), Some(was)) = (self.seq(seq), old.seq(seq)) else {
            return TimelineChanges { all: self.seq(seq).is_some() != old.seq(seq).is_some(), ..Default::default() };
        };
        let mut out = TimelineChanges { clips: new.changes_since(was), ..Default::default() };
        let p = self.changes_since(old);
        out.all = p.look;
        let mut d = Dirty { p: self, media: p.media.all(), comps: p.comps.all(), groups: p.groups.all(), seqs: p.timelines.all() };
        // this one says itself which of its clips are others
        d.seqs.remove(&seq);
        if !d.media.is_empty() || !d.comps.is_empty() || !d.groups.is_empty() || !d.seqs.is_empty() {
            d.spread(seq)
        }
        let own = out.clips.changed.iter().chain(&out.clips.added).chain(&out.clips.removed).copied().collect::<HashSet<Id>>();
        let mut shown: HashSet<Id> = new.tracks().flat_map(|t| &t.clips).filter(|c| !own.contains(&c.id) && d.direct(c)).map(|c| c.id).collect();
        // links pass on from one to the next
        let linked: Vec<(&ClipRef, Vec<Who>)> = new.tracks().flat_map(|t| &t.clips).map(|c| (c, refs_through(self, c))).filter(|x| !x.1.is_empty()).collect();
        let of_fx: HashMap<Id, Id> = new.tracks().flat_map(|t| &t.clips).flat_map(|c| c.fx.iter().map(|f| (f.id, c.id))).collect();
        // what is heard or played
        let sound = !d.media.is_empty() || !d.seqs.is_empty() || heard_apart(new, was);
        let score = !Arc::ptr_eq(&self.scores, &old.scores) && self.scores != old.scores;
        if sound || score {
            let follows = |c: &&ClipRef| signals(self, c).iter().any(|r| if matches!(r.who, Who::Score(_)) { score } else { sound });
            shown.extend(new.tracks().flat_map(|t| &t.clips).filter(|c| !own.contains(&c.id)).filter(follows).map(|c| c.id))
        }
        // effects that are gone say nothing of where they were: the timeline they were in changed
        let gone_fx = |f: &Id| !of_fx.contains_key(f);
        loop {
            let mut more = vec![];
            for (c, refs) in linked.iter().filter(|x| !own.contains(&x.0.id) && !shown.contains(&x.0.id)) {
                let touched = |id: &Id| own.contains(id) || shown.contains(id);
                let hit = refs.iter().any(|r| match r {
                    Who::This | Who::OwnClip | Who::OwnNode(_) | Who::Track(_) | Who::Timeline | Who::Score(_) => false,
                    Who::Clip(x) | Who::Title(x) | Who::Generator(x) | Who::Node(x, _) => touched(x),
                    Who::Fx(f) => of_fx.get(f).is_some_and(touched) || gone_fx(f) && !own.is_empty(),
                    // `direct` has seen to it
                    Who::Comp(..) => false,
                });
                if hit {
                    more.push(c.id)
                }
            }
            if more.is_empty() {
                break;
            }
            shown.extend(more)
        }
        out.shown = new.tracks().flat_map(|t| &t.clips).map(|c| c.id).filter(|i| shown.contains(i)).collect();
        out
    }
}
/// What a picture of a clip can be made of, beside the clip.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub enum Reach {
    Media(Id),
    Comp(Id),
    Timeline(Id),
    Group(Id),
    /// Of the same timeline: one of its parameters is linked to.
    Clip(Id),
    /// Notes that a parameter follows.
    Score(Id),
}
/// What the parameters of a clip and of its compositions hear and play.
fn signals(p: &Project, c: &Clip) -> Vec<Ref> {
    let mut out = vec![];
    let mut add = |s: &ParamSet| out.extend(s.links().flat_map(|l| l.1.refs()).filter(|r| r.is_signal()).cloned());
    if links::linked(c) {
        [&c.video, &c.gen_params].into_iter().for_each(&mut add);
        c.fx.iter().for_each(|f| add(&f.params));
        c.grade.iter().flat_map(|g| &g.nodes).for_each(|n| add(&n.params));
    }
    for g in used(c).filter_map(|i| p.comp(i)).filter(|g| links::comp_linked(g)) {
        g.visit(&mut |n| add(&n.params))
    }
    out
}
/// The sound of two states of a timeline is not the same object.
fn heard_apart(a: &Sequence, b: &Sequence) -> bool {
    a.audio.len() != b.audio.len()
        || a.audio.iter().zip(&b.audio).any(|(x, y)| !Arc::ptr_eq(x, y) && **x != **y)
        || (&a.master, a.master_muted) != (&b.master, b.master_muted)
}
/// What the parameters of a clip and of its compositions refer to.
fn refs(p: &Project, c: &Clip) -> Vec<Who> {
    let mut out = vec![];
    if links::linked(c) {
        let mut sets = vec![&c.video, &c.gen_params];
        sets.extend(c.fx.iter().map(|f| &f.params));
        sets.extend(c.grade.iter().flat_map(|g| &g.nodes).map(|n| &n.params));
        out.extend(sets.into_iter().flat_map(|s| s.links()).flat_map(|l| l.1.refs().iter().map(|r| r.who)))
    }
    for g in used(c).filter_map(|i| p.comp(i)).filter(|g| links::comp_linked(g)) {
        g.visit(&mut |n| out.extend(n.params.links().flat_map(|l| l.1.refs().iter().map(|r| r.who))))
    }
    out
}
/// The same, with what the compositions refer to that are read by it.
fn refs_through(p: &Project, c: &Clip) -> Vec<Who> {
    let mut out = refs(p, c);
    let mut seen: HashSet<Id> = used(c).collect();
    let mut i = 0;
    while let Some(w) = out.get(i).copied() {
        i += 1;
        if let Who::Comp(g, _) = w
            && seen.insert(g)
            && let Some(g) = p.comp(g)
        {
            g.visit(&mut |n| out.extend(n.params.links().flat_map(|l| l.1.refs().iter().map(|r| r.who))))
        }
    }
    out
}
/// Compositions of a clip and of its effects.
fn used(c: &Clip) -> impl Iterator<Item = Id> {
    (c.kind == ClipKind::Comp).then_some(c.comp).into_iter().chain(c.fx.iter().map(|f| f.comp)).filter(|i| *i != 0).chain(c.transition_comps())
}
impl Project {
    /// Clips of a timeline that have an effect.
    fn clips_with(&self, seq: Id, fx: Id) -> impl Iterator<Item = &ClipRef> {
        let q = self.seq(seq).into_iter().flat_map(|q| q.tracks()).flat_map(|t| &t.clips);
        q.filter(move |c| c.fx.iter().any(|e| e.id == fx))
    }
    /// Whether a picture of a clip is made of more than itself, its media and its group.
    pub fn reaches_far(&self, c: &Clip) -> bool {
        c.is_nested() || used(c).next().is_some() || links::linked(c)
    }
    /// Everything a picture of a clip of a timeline can be made of, through each other. What has the same content in all of these looks the same.
    pub fn reach(&self, seq: Id, clip: &Clip) -> BTreeSet<Reach> {
        let mut out = BTreeSet::new();
        // clips with the timeline they are in, compositions, timelines that are still to be looked into
        let mut clips: Vec<(Id, &Clip)> = vec![(seq, clip)];
        let mut todo: Vec<Reach> = vec![];
        loop {
            while let Some((s, c)) = clips.pop() {
                let mut add = |r: Reach| {
                    if out.insert(r) {
                        todo.push(r)
                    }
                };
                if c.kind == ClipKind::Media && c.media != 0 {
                    add(Reach::Media(c.media))
                }
                if c.group != 0 {
                    add(Reach::Group(c.group))
                }
                if c.is_nested() {
                    add(Reach::Timeline(c.sequence))
                }
                used(c).for_each(|g| add(Reach::Comp(g)));
                for r in signals(self, c) {
                    match r.who {
                        Who::Score(i) => add(Reach::Score(i)),
                        // the whole of another timeline is in it already
                        _ if s != seq => {}
                        _ => add(Reach::Timeline(seq)),
                    }
                }
                for w in refs(self, c) {
                    match w {
                        Who::Comp(g, _) => add(Reach::Comp(g)),
                        // the whole of another timeline is in it already
                        _ if s != seq => {}
                        Who::Clip(x) | Who::Title(x) | Who::Generator(x) | Who::Node(x, _) => add(Reach::Clip(x)),
                        Who::Fx(f) => self.clips_with(seq, f).for_each(|c| add(Reach::Clip(c.id))),
                        Who::This | Who::OwnClip | Who::OwnNode(_) | Who::Track(_) | Who::Timeline | Who::Score(_) => {}
                    }
                }
            }
            match todo.pop() {
                None => break,
                Some(Reach::Media(_) | Reach::Group(_) | Reach::Score(_)) => {}
                Some(Reach::Clip(x)) => clips.extend(self.seq(seq).and_then(|q| q.clip(x)).map(|c| (seq, &**c))),
                Some(Reach::Timeline(x)) => clips.extend(self.seq(x).into_iter().flat_map(|q| q.tracks()).flat_map(|t| &t.clips).map(|c| (x, &**c))),
                Some(Reach::Comp(x)) => {
                    let Some(g) = self.comp(x) else { continue };
                    let mut more = vec![];
                    g.visit(&mut |n| {
                        more.extend((n.media != 0).then_some(Reach::Media(n.media)));
                        more.extend((n.sequence != 0).then_some(Reach::Timeline(n.sequence)));
                        for r in n.params.links().flat_map(|l| l.1.refs()) {
                            match r.who {
                                Who::Score(i) => more.push(Reach::Score(i)),
                                _ if r.is_signal() => more.push(Reach::Timeline(seq)),
                                Who::Comp(g, _) => more.push(Reach::Comp(g)),
                                Who::Clip(x) | Who::Title(x) | Who::Generator(x) | Who::Node(x, _) => more.push(Reach::Clip(x)),
                                Who::Fx(f) => more.extend(self.clips_with(seq, f).map(|c| Reach::Clip(c.id))),
                                Who::This | Who::OwnClip | Who::OwnNode(_) | Who::Track(_) | Who::Timeline => {}
                            }
                        }
                    });
                    todo.extend(more.into_iter().filter(|r| out.insert(*r)))
                }
            }
        }
        out.remove(&Reach::Clip(clip.id));
        out
    }
}
/// Objects that are others now, or show such.
struct Dirty<'a> {
    p: &'a Project,
    media: HashSet<Id>,
    comps: HashSet<Id>,
    groups: HashSet<Id>,
    seqs: HashSet<Id>,
}
impl Dirty<'_> {
    /// Compositions and other timelines that show any of it, through each other, until nothing is added.
    fn spread(&mut self, but: Id) {
        let p = self.p;
        loop {
            let comps: Vec<Id> = p.comps.iter().filter(|(id, g)| !self.comps.contains(*id) && self.graph(g)).map(|x| *x.0).collect();
            let seqs = p.sequences.iter().filter(|(id, _)| **id != but && !self.seqs.contains(*id));
            let seqs: Vec<Id> = seqs.filter(|(_, s)| s.tracks().flat_map(|t| &t.clips).any(|c| self.direct(c))).map(|x| *x.0).collect();
            if comps.is_empty() && seqs.is_empty() {
                return;
            }
            self.comps.extend(comps);
            self.seqs.extend(seqs)
        }
    }
    fn direct(&self, c: &Clip) -> bool {
        c.kind == ClipKind::Media && self.media.contains(&c.media)
            || c.group != 0 && self.groups.contains(&c.group)
            || c.is_nested() && self.seqs.contains(&c.sequence)
            || c.kind == ClipKind::Comp && self.comps.contains(&c.comp)
            || c.fx.iter().any(|f| f.comp != 0 && self.comps.contains(&f.comp))
            || !self.comps.is_empty() && links::linked(c) && refs(self.p, c).iter().any(|r| matches!(r, Who::Comp(g, _) if self.comps.contains(g)))
    }
    fn graph(&self, g: &Comp) -> bool {
        let mut hit = false;
        g.visit(&mut |n| {
            let linked = || n.params.links().flat_map(|l| l.1.refs()).any(|r| matches!(r.who, Who::Comp(x, _) if self.comps.contains(&x)));
            hit |= n.media != 0 && self.media.contains(&n.media) || n.sequence != 0 && self.seqs.contains(&n.sequence) || linked()
        });
        hit
    }
}
