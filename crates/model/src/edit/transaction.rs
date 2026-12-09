//! The edit transaction (`Ed`): a private copy of one timeline, published only when the operation succeeds, so a failing edit leaves
//! the project exactly as it was. Addressing, links, and what is put right when an edit ends.
use super::primitives::after_cut;
use super::ripple::{self, RippleReport, RippleTracks};
use super::source::Src;
use crate::model::*;
use crate::went::{self, MARKS, Ripples};
use pn_base::*;
use crate::ids::{HashMap, HashSet};
use std::sync::Arc;

/// A track address: list and index in it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Tr(pub TrackKind, pub usize);
/// A selected clip. `explicit` = named by the caller, otherwise pulled in through its link.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Sel {
    pub tr: Tr,
    pub i: usize,
    pub id: Id,
    pub explicit: bool,
}
/// A clip that was divided: its link and the removed range [a, b) (a = b for a plain cut).
pub(crate) struct Cut {
    pub link: Id,
    pub a: Time,
    pub b: Time,
    /// It is a caption that was cut.
    pub text: bool,
}
/// 1000 hours: far beyond any film, and every sum of times stays exact in f64 too.
pub(crate) const MAX_TIMELINE: Time = crate::limits::TIMELINE;
pub(crate) struct Ed<'a> {
    pub p: &'a mut Project,
    pub s: Sequence,
    pub cuts: Vec<Cut>,
    /// Links that lost a member; a single survivor is unlinked when the edit ends.
    pub thinned: HashSet<Id>,
    /// Links that a picture or a sound went from.
    pub lost: HashSet<Id>,
    /// Tracks that follow a ripple, whether links count, and what the edit's ripples did.
    pub ripple: RippleTracks,
    pub links: bool,
    /// Puts right what a file says: locks are for edits.
    pub repair: bool,
    /// Tracks whose clips stay where they are (`Sequence::holds`); while places are edited they are as locked ones.
    pub held: Vec<Id>,
    pub report: RippleReport,
    /// Time was opened or closed.
    pub rippled: bool,
    /// Where clips began whose heads were trimmed before the time behind them closes: what else closes looks at them there.
    pub stood: HashMap<Id, Time>,
    /// Captions that lost a part of themselves: a time at which what is left lies over its clip.
    pub over: HashMap<Id, Time>,
    /// Tracks that follow whatever else does (layers of the edit's own).
    pub along: Vec<Tr>,
    /// What went along with time that was opened or closed (`went`).
    pub went: Ripples,
}

/// Runs `f` on a private copy of the timeline and publishes it on success.
pub(crate) fn tx<R>(p: &mut Project, seq: Id, f: impl FnOnce(&mut Ed) -> Result<R>) -> Result<R> {
    transact(p, seq, true, f)
}
/// The same for what changes no place: names, links, grades, effects, levels, transitions. Where a clip must stay it is only looked whether it did.
pub(crate) fn in_place<R>(p: &mut Project, seq: Id, f: impl FnOnce(&mut Ed) -> Result<R>) -> Result<R> {
    transact(p, seq, false, f)
}
fn transact<R>(p: &mut Project, seq: Id, places: bool, f: impl FnOnce(&mut Ed) -> Result<R>) -> Result<R> {
    super::gapless::alone(p, seq, |p| step(p, seq, places, None, f))
}
/// `was`: how the timeline was before the steps that this one ends (of a gapless timeline, `gapless::whole`).
pub(crate) fn step<R>(p: &mut Project, seq: Id, places: bool, was: Option<&Sequence>, f: impl FnOnce(&mut Ed) -> Result<R>) -> Result<R> {
    let before = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    let mut s = (*before).clone();
    let (next_id, given) = (p.next_id, p.given());
    let held: Vec<Id> = before.tracks().filter(|t| !t.locked && before.holds(t)).map(|t| t.id).collect();
    if places {
        s.tracks_mut().filter(|t| held.contains(&t.id)).for_each(|t| Arc::make_mut(t).locked = true)
    }
    let mut e =
        Ed { p, s, cuts: vec![], thinned: HashSet::default(), lost: HashSet::default(), ripple: ripple::tracks_in_scope(), links: ripple::links_in_scope(), repair: false, held, report: RippleReport::default(), rippled: false, stood: HashMap::default(), over: HashMap::default(), along: vec![], went: Ripples::default() };
    let r = f(&mut e).and_then(|r| {
        let end = e.s.duration();
        ensure!(end <= MAX_TIMELINE, "the timeline would be {} long: the limit is {}", end.clock(), MAX_TIMELINE.clock());
        e.finish();
        if !e.repair {
            e.check_locked_tracks()?;
            e.check_places()?;
        }
        Ok(r)
    });
    if places {
        e.open_held(&before);
    }
    match r {
        Ok(r) => {
            e.name_apart();
            let Ed { p, mut s, report, mut went, rippled, .. } = e;
            ripple::report(report);
            super::follow::apply_since(was.unwrap_or(&before), &before, &mut s);
            (went.marks, went.made) = (went.marks || rippled && !s.markers_stay, Some(given));
            if s.markers_stay {
                went.opened.retain(|x| x.0 != MARKS)
            }
            went::note(&before, &mut s, &went);
            p.sequences.insert(seq, Arc::new(s));
            Ok(r)
        }
        Err(x) => {
            p.next_id = next_id;
            Err(x)
        }
    }
}

/// Several steps that succeed or fail together.
pub(crate) fn all_or_nothing<R>(p: &mut Project, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
    let mut draft = p.clone();
    let r = f(&mut draft)?;
    *p = draft;
    Ok(r)
}
/// After several steps: what is as it was before them is the same object again.
pub(crate) fn share(p: &mut Project, old: &Sequence) {
    let before: HashMap<Id, &ClipRef> = old.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect();
    let Ok(s) = p.seq_mut(old.id) else { return };
    for t in s.tracks_mut() {
        let back = |c: &ClipRef| before.get(&c.id).copied().filter(|o| !Arc::ptr_eq(o, c) && **o == *c).cloned();
        if t.clips.iter().any(|c| back(c).is_some()) {
            for c in &mut Arc::make_mut(t).clips {
                if let Some(o) = back(c) {
                    *c = o
                }
            }
        }
        if let Some(o) = old.track(t.id).filter(|o| !Arc::ptr_eq(o, t) && **o == *t) {
            *t = o.clone()
        }
    }
}
/// Fades and transitions of a whole timeline fit between their clips: when a file is opened, and where clips were given another source, angle or kind
/// outside of an edit of the timeline (what a cut divided is one for a transition only as long as it shows the same).
pub fn settle_sequence(p: &mut Project, seq: Id) {
    let _ = tx(p, seq, |e| {
        e.repair = true;
        e.all().into_iter().for_each(|tr| e.settle(tr));
        Ok(())
    });
}

/// A set that every clip of a timeline is asked about: nearly always one id, or two.
enum Few {
    Some(Vec<Id>),
    Many(HashSet<Id>),
}
impl Few {
    fn of(ids: impl ExactSizeIterator<Item = Id>) -> Few {
        if ids.len() > 8 {
            return Few::Many(ids.collect());
        }
        let mut v: Vec<Id> = ids.collect();
        v.sort_unstable();
        v.dedup();
        Few::Some(v)
    }
    fn len(&self) -> usize {
        match self {
            Few::Some(v) => v.len(),
            Few::Many(s) => s.len(),
        }
    }
    fn contains(&self, id: &Id) -> bool {
        match self {
            Few::Some(v) => v.contains(id),
            Few::Many(s) => s.contains(id),
        }
    }
}
impl Ed<'_> {
    // -------------------------------------------------------------- time grid
    pub fn fd(&self) -> Time {
        self.s.rate.frame_dur()
    }
    /// Nearest frame boundary; times far outside any timeline are cut off so that sums cannot overflow.
    pub fn snap(&self, t: Time) -> Time {
        self.s.rate.snap(Time(t.0.clamp(-4 * MAX_TIMELINE.0, 4 * MAX_TIMELINE.0)))
    }
    pub fn frames(&self, n: i64) -> Time {
        self.s.rate.from_frame(n)
    }
    /// Time that opens or closes is whole frames, also where sound lies between them: enough when it opens, not more than there is when it
    /// closes (d < 0).
    pub fn whole(&self, d: Time) -> Time {
        -self.s.rate.snap_down(-d)
    }
    /// The whole frames inside of [a, b).
    pub fn inside(&self, a: Time, b: Time) -> Option<(Time, Time)> {
        let (a, b) = (self.whole(a), self.s.rate.snap_down(b));
        (a < b).then_some((a, b))
    }
    /// "00:00:05:00" at this timeline's rate, for messages.
    pub fn tc(&self, t: Time) -> String {
        self.s.rate.timecode(self.s.rate.to_frame_round(t + self.s.start_tc), self.s.drop_frame)
    }

    // -------------------------------------------------------------- addressing
    pub fn all(&self) -> Vec<Tr> {
        [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle]
            .into_iter()
            .flat_map(|k| (0..self.s.list(k).len()).map(move |i| Tr(k, i)))
            .collect()
    }
    pub fn open_tracks(&self) -> Vec<Tr> {
        self.all().into_iter().filter(|tr| !self.t(*tr).locked).collect()
    }
    pub fn t(&self, tr: Tr) -> &Track {
        &self.s.list(tr.0)[tr.1]
    }
    pub fn tm(&mut self, tr: Tr) -> &mut Track {
        Arc::make_mut(&mut self.s.list_mut(tr.0)[tr.1])
    }
    pub fn c(&self, tr: Tr, i: usize) -> &Clip {
        &self.s.list(tr.0)[tr.1].clips[i]
    }
    pub fn cm(&mut self, tr: Tr, i: usize) -> &mut Clip {
        Arc::make_mut(&mut self.tm(tr).clips[i])
    }
    pub fn src(&self, tr: Tr, c: &Clip) -> Src {
        Src { grid: self.fd(), ..Src::of(self.p, c, Some(tr.0)) }
    }
    pub fn label(&self, tr: Tr) -> String {
        self.s.track_label(self.t(tr).id)
    }
    pub fn unlocked(&self, tr: Tr) -> Result<()> {
        if self.held.contains(&self.t(tr).id) && self.t(tr).locked {
            bail!("{}", super::locked::held_why(&self.s, self.t(tr)))
        }
        ensure!(!self.t(tr).locked, "track {} is locked: unlock it to edit it", self.label(tr));
        Ok(())
    }
    pub fn track(&self, id: Id) -> Result<Tr> {
        self.all().into_iter().find(|tr| self.t(*tr).id == id).with_context(|| format!("no track with id {id}"))
    }
    pub fn find(&self, id: Id) -> Result<(Tr, usize)> {
        self.all().into_iter().find_map(|tr| self.t(tr).index_of(id).map(|i| (tr, i))).with_context(|| format!("no clip with id {id}"))
    }
    /// The clip, on an unlocked track.
    pub fn target(&self, id: Id) -> Result<(Tr, usize)> {
        let (tr, i) = self.find(id)?;
        self.unlocked(tr)?;
        super::gapless::chosen(id);
        Ok((tr, i))
    }
    /// Named clips (which must exist on unlocked tracks) plus, when linked, their partners; in track order.
    pub fn select(&self, clips: &[Id], linked: bool) -> Result<Vec<Sel>> {
        ensure!(!clips.is_empty(), "no clips given");
        let want = Few::of(clips.iter().copied());
        let (mut out, mut links) = (Vec::with_capacity(want.len() * 2), HashSet::default());
        for tr in self.all() {
            for (i, c) in self.t(tr).clips.iter().enumerate().filter(|(_, c)| want.contains(&c.id)) {
                self.unlocked(tr)?;
                super::gapless::chosen(c.id);
                out.push(Sel { tr, i, id: c.id, explicit: true });
                if linked && c.link != 0 {
                    links.insert(c.link);
                }
            }
        }
        if out.len() != want.len() {
            let have: HashSet<Id> = out.iter().map(|s| s.id).collect();
            bail!("no clip with id {}", clips.iter().find(|c| !have.contains(c)).unwrap());
        }
        if !links.is_empty() {
            let links = Few::of(links.into_iter());
            for tr in self.all() {
                out.extend(
                    self.t(tr)
                        .clips
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.link != 0 && links.contains(&c.link) && !want.contains(&c.id))
                        .map(|(i, c)| {
                            super::gapless::chosen(c.id);
                            Sel { tr, i, id: c.id, explicit: false }
                        }),
                );
            }
            out.sort_by_key(|s| (s.tr.0 as u8, s.tr.1, s.i));
        }
        Ok(out)
    }

    // -------------------------------------------------------------- links
    /// After cutting (before anything moves): right parts of one link form a new link, unless an undivided partner still spans the cut.
    pub fn relink(&mut self) {
        #[derive(Default)]
        struct Group {
            cuts: Vec<(Time, Time)>,
            /// A picture or a sound was cut, not captions alone.
            clips: bool,
            spanned: bool,
            /// Members per segment between the cuts.
            seg: Vec<Vec<(Tr, usize)>>,
        }
        let (cuts, over) = (std::mem::take(&mut self.cuts), std::mem::take(&mut self.over));
        let mut g: HashMap<Id, Group> = HashMap::default();
        for c in cuts.iter().filter(|c| c.link != 0) {
            let e = g.entry(c.link).or_default();
            e.clips |= !c.text;
            if !e.cuts.contains(&(c.a, c.b)) {
                e.cuts.push((c.a, c.b));
            }
        }
        if g.is_empty() {
            return;
        }
        for e in g.values_mut() {
            e.cuts.sort();
            e.seg.resize(e.cuts.len() + 1, vec![]);
        }
        // (a cut is of one link nearly always: no table is asked for every clip)
        let few: Option<Vec<Id>> = (g.len() <= 4).then(|| g.keys().copied().collect());
        for tr in self.all() {
            let locked = self.t(tr).locked;
            for (i, c) in self.t(tr).clips.iter().enumerate() {
                let of = c.link != 0 && few.as_ref().is_none_or(|f| f.contains(&c.link));
                let Some(e) = of.then(|| g.get_mut(&c.link)).flatten() else { continue };
                // a caption belongs to the part that most of it lies over
                if tr.0 == TrackKind::Subtitle && e.clips {
                    let mid = over.get(&c.id).copied().unwrap_or(c.start + c.dur / 2);
                    let k = e.cuts.partition_point(|(a, _)| *a <= mid);
                    // (one on a locked track keeps its link, and so does what it belongs to)
                    e.spanned |= k > 0 && locked;
                    e.seg[k].push((tr, i));
                    continue;
                }
                let k = e.cuts.partition_point(|(a, _)| *a <= c.start);
                // a member reaching over the next cut was not divided there (or lies inside the cleared range)
                e.spanned |= e.cuts.get(k).is_some_and(|(_, b)| c.end() > *b) || k > 0 && (c.end() <= e.cuts[k - 1].1 || locked);
                e.seg[k].push((tr, i));
            }
        }
        let mut groups: Vec<(Id, Group)> = g.into_iter().filter(|(_, e)| !e.spanned).collect();
        groups.sort_by_key(|(l, _)| *l);
        for (_, e) in groups {
            for (k, members) in e.seg.iter().enumerate() {
                let link = match (k, members.len()) {
                    (_, 0 | 1) => Some(0),
                    // captions of what is gone
                    _ if e.clips && members.iter().all(|m| m.0.0 == TrackKind::Subtitle) => Some(0),
                    (0, _) => None,
                    _ => Some(self.p.new_id()),
                };
                let Some(link) = link else { continue };
                for (tr, i) in members {
                    if !self.t(*tr).locked {
                        self.cm(*tr, *i).link = link;
                    }
                }
            }
        }
    }

    // -------------------------------------------------------------- end of edit
    /// What is alone in its link is linked to nothing.
    pub(super) fn unlink_thinned(&mut self) {
        if !self.thinned.is_empty() {
            let mut n: HashMap<Id, Vec<(Tr, usize)>> = HashMap::default();
            for tr in self.all() {
                for (i, c) in self.t(tr).clips.iter().enumerate() {
                    if c.link != 0 && self.thinned.contains(&c.link) {
                        n.entry(c.link).or_default().push((tr, i));
                    }
                }
            }
            // one alone is linked to nothing, and so are captions of what is gone
            for (_, v) in n.into_iter().filter(|(l, v)| v.len() == 1 || self.lost.contains(l) && v.iter().all(|m| m.0.0 == TrackKind::Subtitle)).collect::<Vec<_>>() {
                for (tr, i) in v {
                    if !self.t(tr).locked {
                        self.cm(tr, i).link = 0;
                    }
                }
            }
        }
    }
    fn finish(&mut self) {
        self.relink();
        self.unlink_thinned();
        if self.rippled {
            match self.s.markers_stay {
                true => self.leave_markers(),
                false => self.follow_pictures(),
            }
        }
        self.s.markers.sort_by_key(|m| (m.t, m.id));
        let old = self.p.sequences.get(&self.s.id).cloned();
        for tr in self.all() {
            let now = &self.s.list(tr.0)[tr.1];
            let was = old.as_ref().and_then(|o| o.track(now.id)).cloned();
            if was.as_ref().is_none_or(|o| !Arc::ptr_eq(o, now)) {
                self.settle(tr);
                if let Some(was) = was {
                    self.same_objects(tr, &was);
                }
            }
        }
    }
    /// A clip that ended where and as it was is the same object again (what moved there and back, a trim by nothing).
    fn same_objects(&mut self, tr: Tr, was: &Track) {
        let (mut k, mut back) = (0, vec![]);
        for (i, c) in self.t(tr).clips.iter().enumerate() {
            while was.clips.get(k).is_some_and(|o| o.start < c.start) {
                k += 1;
            }
            let Some(o) = was.clips.get(k) else { break };
            if o.start == c.start && !Arc::ptr_eq(o, c) && **o == **c {
                back.push((i, o.clone()));
            }
        }
        if !back.is_empty() {
            let t = self.tm(tr);
            back.into_iter().for_each(|(i, c)| t.clips[i] = c);
        }
    }
    /// A timeline into which clips of this one were put: its fades and transitions fit there as at the end of every edit.
    pub(crate) fn settled(&mut self, inner: Sequence) -> Sequence {
        let outer = std::mem::replace(&mut self.s, inner);
        self.all().into_iter().for_each(|tr| self.settle(tr));
        std::mem::replace(&mut self.s, outer)
    }
    /// Fades and transitions never outgrow their clips, and two transitions never overlap inside one.
    pub(crate) fn settle(&mut self, tr: Tr) {
        let fd = self.fd();
        let fit = |max: Time| -> Time { self.s.rate.snap_down(max.max(Time::ZERO)).max(fd) };
        // (boxed: a clip is large, and nearly none has to be changed)
        let mut fixes: Vec<(usize, Box<Clip>)> = vec![];
        let clips = &self.t(tr).clips;
        // what a cut divided is one for the transitions at its ends: where a run of parts begins, and how long it is
        let begins: Vec<bool> = (0..clips.len()).map(|i| i == 0 || !crate::through::one_source(&clips[i - 1], &clips[i])).collect();
        let mut long: Vec<Time> = clips.iter().map(|c| c.dur).collect();
        for i in (1..clips.len()).rev() {
            if !begins[i] {
                long[i - 1] = long[i - 1] + long[i]
            }
        }
        // and from its beginning up to the end of each part: as far as a tail reaches
        let mut upto: Vec<Time> = clips.iter().map(|c| c.dur).collect();
        for i in 1..clips.len() {
            if !begins[i] {
                long[i] = long[i - 1];
                upto[i] = upto[i - 1] + upto[i]
            }
        }
        // how much of the run its own head transition covers, and of the one before
        let (mut used, mut prev_used) = (Time::ZERO, Time::ZERO);
        for (i, c) in clips.iter().enumerate() {
            let prev = (i > 0 && clips[i - 1].end() == c.start).then(|| long[i - 1]);
            let last = clips.get(i + 1).is_none_or(|n| n.start != c.end());
            if begins[i] {
                (prev_used, used) = (used, Time::ZERO)
            }
            let mut n: Option<Box<Clip>> = None;
            if !c.fades_fit() {
                n = Some(Box::new(Clip::clone(c)));
                n.as_mut().unwrap().fit_fades();
            }
            let mut head = c.head.as_ref().map(|h| h.dur);
            if let Some(h) = &c.head {
                let mut h = h.clone();
                let a = h.align.clamp(0.0, 1.0) as f64;
                let side = |room: Time, part: f64| if part <= 0.0 { Time::MAX } else { Time((room.0 as f64 / part).floor() as i64) };
                let max = side(long[i], 1.0 - a).min(prev.map_or(Time::MAX, |p| side(p - prev_used, a)));
                if h.dur > max {
                    h.dur = h.dur.min(fit(max));
                    head = Some(h.dur);
                }
                used = after_cut(&h).min(long[i]);
            }
            let tail = c.tail.as_ref().map(|t| t.dur.min(fit(if last { upto[i] - used } else { upto[i] })));
            if (head, tail) != (c.head.as_ref().map(|h| h.dur), c.tail.as_ref().map(|t| t.dur)) {
                let n = n.get_or_insert_with(|| Box::new(Clip::clone(c)));
                if let (Some(h), Some(d)) = (&mut n.head, head) {
                    h.dur = d;
                }
                if let (Some(t), Some(d)) = (&mut n.tail, tail) {
                    t.dur = d;
                }
            }
            fixes.extend(n.map(|n| (i, n)));
        }
        if !fixes.is_empty() {
            let t = self.tm(tr);
            fixes.into_iter().for_each(|(i, c)| t.clips[i] = Arc::new(*c));
        }
    }
}
