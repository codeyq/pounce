//! A gapless timeline (edit-gapless, `Sequence::gapless`): its first video track is the primary storyline, which begins at 0 and has no gaps;
//! every clip of the other tracks is connected to a clip of it (`Clip::connected`: that clip and a moment of its content) and moves with it;
//! what moves so never covers another clip: it goes to a track where there is room. The edits are those of any timeline. When one is done, all of
//! its steps (`whole`: a command, or an operation that is called by itself), the timeline is made so again (`settle`):
//!  * a gap in the primary storyline closes: what follows moves up (a delete is a ripple delete);
//!  * everything else lies where the picture of the storyline is that it lay over before the edit: connected clips where their anchors are, linked
//!    ones together; captions, markers and the automation that follows clips too. A clip that was cut is found again by its parts, the picture in one that
//!    runs at another speed, or the other way round, by the moment of the recording that it is of (captions last as long as what is said there then);
//!  * what the edit itself moved, or put there, is connected where it lies now; what lies over a picture that is gone stays where it is and is
//!    connected to what is under it then;
//!  * locked tracks stay as they are; what would have moved there is named, and what belongs to a picture that moves stops the edit.
//!
//! Edits whose purpose is a gap in the primary storyline (a lift, a gap that is inserted) are refused by their commands with the reason.
use super::transaction::{Ed, Tr, all_or_nothing, step};
use super::primitives::trim_head;
use crate::model::*;
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Where the content of a clip begins on the timeline (a trimmed head leaves it where it is).
pub(crate) fn base(c: &Clip) -> Time {
    c.start - c.key_origin
}
/// The connection of `c` to `anchor`, where both lie now.
pub fn connection(anchor: &Clip, c: &Clip) -> Connection {
    Connection { to: anchor.id, at: base(c) - base(anchor) }
}
/// What the steps of an edit say of it.
#[derive(Default)]
struct Told {
    /// Clips that it named (and their partners): where they lie after it is where they are meant to be.
    chosen: HashSet<Id>,
    /// The part behind a cut, and the clip that was cut.
    parts: HashMap<Id, Id>,
    /// Clips that nobody named moved too, with time that opened or closed or with what they lie over.
    rippled: bool,
}
thread_local! {
    /// Edits of this thread that are in a `whole` one tell it what they do; without one, or in a timeline of tracks, nothing is kept.
    static TOLD: std::cell::RefCell<Option<Told>> = const { std::cell::RefCell::new(None) };
}
fn tell(f: impl FnOnce(&mut Told)) {
    TOLD.with(|t| {
        if let Some(t) = &mut *t.borrow_mut() {
            f(t)
        }
    })
}
pub(crate) fn chosen(id: Id) {
    tell(|t| _ = t.chosen.insert(id))
}
pub(crate) fn cut(right: Id, left: Id) {
    tell(|t| _ = t.parts.insert(right, left))
}
pub(crate) fn rippled() {
    tell(|t| t.rippled = true)
}
/// Runs an edit of one or more steps; gapless timelines that it changed are settled when all of them are done.
pub fn whole<R>(p: &mut Project, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
    struct Over;
    impl Drop for Over {
        fn drop(&mut self) {
            TOLD.with(|t| *t.borrow_mut() = None)
        }
    }
    let before: Vec<SequenceRef> = p.sequences.having(&["\"gapless\": true"]).filter(|s| s.gapless).cloned().collect();
    if before.is_empty() || TOLD.with(|t| t.borrow().is_some()) {
        return f(p);
    }
    TOLD.with(|t| *t.borrow_mut() = Some(Told::default()));
    let _over = Over;
    let lengths = shown(p);
    let r = f(p)?;
    let told = TOLD.with(|t| t.borrow_mut().take()).unwrap_or_default();
    // (what is done to settle them tells nobody)
    for was in before {
        let Some(now) = p.seq(was.id).filter(|s| s.gapless && !Arc::ptr_eq(s, &was) && (places(s) != places(&was) || runs_so(s, &was))).cloned() else { continue };
        let first = |s: &Sequence| s.video.first().map(|t| t.id);
        ensure!(
            first(&now) == first(&was) || was.video.first().is_none_or(|t| t.clips.is_empty()),
            "'{}' is gapless: {} is its primary storyline and stays its first video track. Switch the timeline to tracks for this (timeline op=settings values.mode=tracks)",
            was.name,
            was.track_label(first(&was).unwrap_or(0))
        );
        step(p, was.id, true, Some(&was), |e| settle(e, &was, &told))?;
    }
    end_with_what_they_show(p, &lengths, true)?;
    Ok(r)
}
/// The timelines that clips of primary storylines show.
fn storylines_show(p: &Project) -> HashSet<Id> {
    let storylines = p.sequences.values().filter(|s| s.gapless).filter_map(|s| s.video.first());
    storylines.flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.sequence).collect()
}
/// How far those reach in `p` (`nested::reach`: through what they show in turn).
fn shown(p: &Project) -> HashMap<Id, Time> {
    reached(p, storylines_show(p))
}
fn reached(p: &Project, ids: HashSet<Id>) -> HashMap<Id, Time> {
    let mut known = HashMap::new();
    ids.into_iter().filter(|id| p.seq(*id).is_some()).map(|id| (id, crate::nested::reach(p, id, &mut known))).collect()
}
/// What a join brings, as an edit by one hand: clips of primary storylines that show a timeline which reaches less far now than in `base` end with what
/// they show, and what follows closes up. What moved, in words.
pub(crate) fn joined(p: &mut Project, base: &Project) -> Vec<String> {
    if !p.sequences.having(&["\"gapless\": true"]).any(|s| s.gapless) {
        return vec![];
    }
    let was = reached(base, storylines_show(p));
    end_with_what_they_show(p, &was, false).unwrap_or_default()
}
/// Clips of a primary storyline, and what is linked to them, that show a timeline which reaches less far now than it did (`was`, `nested::reach`) end
/// with the last frame that shows something of it, at whatever speed, with a ramp or backwards; at both ends: behind that they would be black (silent)
/// in a film without gaps. What follows closes up. One of which nothing would be left stays, and so do clips that are linked to one on a locked track
/// (both are said to be black where they are). `strict`: an edit that cannot be settled so stops the edit; else (a join) that timeline stays as it is.
/// What moved, in words.
fn end_with_what_they_show(p: &mut Project, was: &HashMap<Id, Time>, strict: bool) -> Result<Vec<String>> {
    let mut told = vec![];
    {
        let mut known = HashMap::new();
        if !was.iter().any(|(id, w)| p.seq(*id).is_some() && crate::nested::reach(p, *id, &mut known) < *w) {
            return Ok(told);
        }
    }
    // (a timeline that becomes shorter so may be shown by another one in turn)
    for _ in 0..MAX_NESTING {
        let mut any = false;
        let ids: Vec<Id> = p.sequences.values().filter(|s| s.gapless).map(|s| s.id).collect();
        for id in ids {
            let s = p.seq(id).context("timeline")?.clone();
            let main = primary(&s);
            let mut known = HashMap::new();
            // (how much of its head and of its tail shows nothing now)
            let mut short = |c: &Clip| -> Option<(Time, Time)> {
                let w = *was.get(&c.sequence).filter(|_| c.is_nested())?;
                let now = crate::nested::reach(p, c.sequence, &mut known);
                if now >= w {
                    return None;
                }
                let (first, last) = crate::nested::frames_before(c, s.rate, now)?;
                let head = (s.rate.from_frame(first) - c.start).max(Time::ZERO);
                let tail = (c.end() - s.rate.from_frame(last + 1)).max(Time::ZERO);
                (head.0 > 0 || tail.0 > 0).then_some((head, tail))
            };
            let all: Vec<(&TrackRef, &ClipRef)> = s.tracks().flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|(_, c)| main.contains(&c.id)).collect();
            let fixed: HashSet<Id> = all.iter().filter(|(t, c)| s.fixed(t) && c.link != 0).map(|(_, c)| c.link).collect();
            let cut: Vec<(Id, Id, (Time, Time))> = all.iter().filter(|(t, c)| !s.fixed(t) && !fixed.contains(&c.link)).filter_map(|(_, c)| Some((c.id, c.sequence, short(c)?))).collect();
            if cut.is_empty() {
                continue;
            }
            let done = step(p, id, true, Some(&s), |e| {
                for (clip, _, (head, tail)) in &cut {
                    let (tr, i) = e.find(*clip)?;
                    let src = e.src(tr, e.c(tr, i));
                    let c = e.cm(tr, i);
                    if tail.0 > 0 {
                        super::primitives::trim_tail(c, Time::ZERO - *tail, &src)
                    }
                    if head.0 > 0 {
                        trim_head(c, *head, &src)
                    }
                }
                settle(e, &s, &Told::default())
            });
            match done {
                Ok(()) => {}
                Err(e) if strict => return Err(e),
                Err(_) => continue,
            }
            let pictures: HashSet<Id> = s.video.first().map_or(HashSet::new(), |t| t.clips.iter().map(|c| c.id).collect());
            for (clip, of, (head, tail)) in cut.iter().filter(|x| pictures.contains(&x.0)) {
                let n = s.rate.to_frame_round(*head + *tail);
                told.push(format!("clip:{clip} in '{}' shows timeline:{of}, which has less to show now: it ends with what it shows, {n} frames shorter, and what follows it moved up as much", s.name));
            }
            any = true;
        }
        if !any {
            break;
        }
    }
    Ok(told)
}
/// One step that is no part of a `whole` edit is one by itself.
pub(crate) fn alone<R>(p: &mut Project, seq: Id, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
    if TOLD.with(|t| t.borrow().is_some()) || !p.seq(seq).is_some_and(|s| s.gapless) {
        return f(p);
    }
    all_or_nothing(p, |p| whole(p, f))
}
/// What lies where.
fn places(s: &Sequence) -> Vec<(Id, Vec<(Id, Time, Time, Time)>)> {
    s.tracks().map(|t| (t.id, t.clips.iter().map(|c| (c.id, c.start, c.dur, c.key_origin)).collect())).collect()
}
/// A clip of the primary storyline runs otherwise, where everything lies as it did.
fn runs_so(s: &Sequence, was: &Sequence) -> bool {
    let (Some(a), Some(b)) = (s.video.first(), was.video.first()) else { return false };
    a.clips.iter().zip(&b.clips).any(|(n, o)| !Arc::ptr_eq(n, o) && n.id == o.id && runs_otherwise(o, n))
}
/// The clip of a track (in their order) under `t`: the one that contains it, else the nearest.
pub(crate) fn nearest(clips: &[ClipRef], t: Time) -> Option<&ClipRef> {
    let next = clips.partition_point(|c| c.start <= t);
    let far = |c: &&ClipRef| if t < c.start { c.start - t } else { (t - (c.end() - Time(1))).max(Time::ZERO) };
    clips[next.saturating_sub(1)..(next + 1).min(clips.len())].iter().min_by_key(far)
}
/// The clip of the primary storyline under `t`: the one that contains it, else the nearest.
pub fn under(s: &Sequence, t: Time) -> Option<&ClipRef> {
    nearest(&s.video.first()?.clips, t)
}
/// Gaps of the primary storyline: (from, to).
pub fn gaps(s: &Sequence) -> Vec<(Time, Time)> {
    let Some(v) = s.video.first() else { return vec![] };
    let mut out = vec![];
    let mut t = Time::ZERO;
    for c in &v.clips {
        if c.start > t {
            out.push((t, c.start))
        }
        t = t.max(c.end());
    }
    out
}
/// Ids of the clips of the primary storyline and of their linked partners.
fn primary(s: &Sequence) -> HashSet<Id> {
    let Some(v) = s.video.first() else { return HashSet::new() };
    let links: HashSet<Id> = v.clips.iter().map(|c| c.link).filter(|l| *l != 0).collect();
    let mut out: HashSet<Id> = v.clips.iter().map(|c| c.id).collect();
    out.extend(s.video.iter().skip(1).chain(&s.audio).flat_map(|t| &t.clips).filter(|c| c.link != 0 && links.contains(&c.link)).map(|c| c.id));
    out
}
/// The content of a clip is another one at the same place: both of its ends are later in it, or both earlier (a slip).
pub(crate) fn slipped(was: &Clip, now: &Clip) -> bool {
    let (a, b) = (now.key_origin - was.key_origin, (now.key_origin + now.dur) - (was.key_origin + was.dur));
    a.0 != 0 && b.0 != 0 && (a.0 > 0) == (b.0 > 0)
}
/// Time that closes on the primary storyline: its gaps, in order.
struct Closes(Vec<(Time, Time)>);
impl Closes {
    /// Where something that begins at `t` lies then; what begins inside of a gap stays in its place.
    fn stays(&self, t: Time) -> Time {
        self.0.iter().filter(|g| g.1 <= t).fold(t, |t, g| t - (g.1 - g.0))
    }
    /// A moment; those inside of a gap lie where it was.
    fn moment(&self, t: Time) -> Time {
        self.0.iter().fold(t, |x, g| x - (t.min(g.1) - g.0).max(Time::ZERO))
    }
}
/// What is there of a clip that the primary storyline had before: these times of it, and where its content begins now.
struct Part {
    id: Id,
    from: Time,
    to: Time,
    base: Time,
    /// It runs otherwise than that did: the clip as it was, as it is (where the edit has left it), and where its head goes.
    runs: Option<(ClipRef, ClipRef, Time)>,
}
impl Part {
    /// Where a moment of the clip is now, if this part shows it. `more`: so much of the timeline beyond its ends counts too, in which nothing of it is shown (a clip that runs
    /// otherwise is whole frames long: it may have lost the rest of one).
    fn at(&self, k: Time, more: Time) -> Option<Time> {
        let Some((was, now, head)) = &self.runs else { return (k >= self.from && k < self.to).then_some(self.base + k) };
        let t = base(was) + k;
        let src = was.contains(t).then(|| was.source_time(t))?;
        let ((from, to), more) = (now.source_range(), more.mul_f64(now.speed_at(now.end() - Time(1)).abs()));
        let last = *head + now.dur - Time(1);
        (src >= from - more && src < to + more).then(|| (*head + (super::retime::now_at(was, now, t) - now.start)).min(last))
    }
}
/// The same recording, shown at another speed, the other way round or with other points of speed. (One that stands still shows one picture all the time.)
pub(crate) fn runs_otherwise(was: &Clip, now: &Clip) -> bool {
    let of = |c: &Clip| (c.kind, c.media, c.sequence, c.stream);
    let same = was.speed == now.speed && was.reverse == now.reverse && was.remap == now.remap;
    !same && now.has_source() && of(was) == of(now) && !was.freeze && !now.freeze
}
/// Where what lay over [from, to) of a clip lies in what it is now.
pub(crate) fn carried(was: &Clip, now: &Clip, from: Time, to: Time) -> (Time, Time) {
    super::retime::carried(was, now, from, to)
}
/// The parts that there are of every clip that the primary storyline had before.
struct Parts {
    of: HashMap<Id, Vec<Part>>,
    /// A frame.
    fd: Time,
}
impl Parts {
    /// The part that shows a moment of a clip; what lay beside the clip stays beside it. None: that picture is gone.
    fn of(&self, a: &Clip, k: Time) -> Option<&Part> {
        let mine = self.of.get(&a.id)?;
        // (one that runs as it did first: another may show the same moment once more)
        let shows = |more: Time| move |p: &&Part| p.at(k, more).is_some();
        let exact = mine.iter().filter(|p| p.runs.is_none()).find(shows(Time::ZERO)).or_else(|| mine.iter().find(shows(Time::ZERO)));
        exact.or_else(|| mine.iter().find(shows(self.fd))).or_else(|| match () {
            _ if k < a.key_origin => mine.iter().min_by_key(|p| p.from),
            _ if k >= a.key_origin + a.dur => mine.iter().max_by_key(|p| p.to),
            _ => None,
        })
    }
    /// Where a moment of it is now.
    fn now(&self, a: &Clip, k: Time) -> Option<(Id, Time)> {
        self.of(a, k).map(|p| (p.id, p.at(k, self.fd).unwrap_or_else(|| p.beside(k))))
    }
    /// Where what lay over [k, to) of a clip is now: what it lies over, its beginning and its end. `by`: the moment whose picture it belongs to.
    fn over(&self, a: &Clip, (k, to): (Time, Time), by: Time) -> Option<(&Part, Time, Time)> {
        let p = self.of(a, by)?;
        Some(match &p.runs {
            Some((was, now, head)) => {
                let (x, y) = super::retime::carried(was, now, base(was) + k, base(was) + to);
                // (what lay over it begins over it)
                let last = if p.at(k, self.fd).is_some() { now.end() - self.fd } else { Time::MAX };
                (p, *head + (x.min(last) - now.start), *head + (y - now.start))
            }
            None => (p, p.base + k, p.base + to),
        })
    }
}
impl Part {
    fn turned(&self) -> bool {
        self.runs.as_ref().is_some_and(|(was, now, _)| super::retime::turned(was, now))
    }
    /// What lay in front of the clip or behind it, as far as it did.
    fn beside(&self, k: Time) -> Time {
        match &self.runs {
            Some((was, now, head)) if k >= was.key_origin + was.dur => *head + now.dur + (k - was.key_origin - was.dur),
            Some((was, _, head)) => *head + (k - was.key_origin),
            None => self.base + k,
        }
    }
}
/// How the timeline was before the edit.
struct Before<'a> {
    /// Its clips and their tracks.
    clips: HashMap<Id, (&'a ClipRef, Id)>,
    main: &'a [ClipRef],
    /// Those of the primary storyline by their numbers.
    anchors: HashMap<Id, &'a ClipRef>,
    told: &'a Told,
    /// Parts that are made now, as `Told::parts`.
    parts: std::cell::RefCell<HashMap<Id, Id>>,
}
impl Before<'_> {
    /// The clip that this one was, or was cut from.
    fn root(&self, id: Id) -> Option<&ClipRef> {
        let mut id = id;
        loop {
            match self.clips.get(&id) {
                Some((c, _)) => return Some(*c),
                None => id = self.told.parts.get(&id).copied().or_else(|| self.parts.borrow().get(&id).copied())?,
            }
        }
    }
    /// Where the head of a clip would lie if nothing had moved.
    fn place(&self, c: &Clip) -> Option<Time> {
        let was = self.root(c.id)?;
        Some(if was.id == c.id && slipped(was, c) { was.start } else { base(was) + c.key_origin })
    }
    /// The time that it would take up; of what is new, the one that it does.
    fn span(&self, c: &Clip) -> (Time, Time) {
        let a = self.place(c).unwrap_or(c.start);
        (a, a + c.dur)
    }
    /// How much of two clips would lie over each other.
    fn over(&self, a: &Clip, b: &Clip) -> Time {
        let (a, b) = (self.span(a), self.span(b));
        a.1.min(b.1) - a.0.max(b.0)
    }
    /// The edit put it where it lies: it is new, or it was named and lies elsewhere, or begins otherwise. Where no time opened or closed, whatever
    /// lies elsewhere was meant to.
    fn by_hand(&self, c: &Clip, track: Id) -> bool {
        let Some(was) = self.root(c.id) else { return true };
        let named = self.told.chosen.contains(&c.id);
        let elsewhere = self.place(c) != Some(c.start) || self.clips[&was.id].1 != track;
        elsewhere && (named || !self.told.rippled) || named && was.id == c.id && was.key_origin != c.key_origin
    }
    /// What a clip that nobody moved hung on, and the moment of it that lay under it at `in_it`: its head, of a caption its middle. What lies behind the end of the film
    /// hangs on nothing of it, but for what it was connected to.
    fn anchor(&self, c: &Clip, in_it: Time) -> Option<(&ClipRef, Time)> {
        let (was, at) = (self.root(c.id)?, self.place(c)? + in_it);
        let same = was.id == c.id && at == was.start && in_it.0 == 0;
        let named = self.anchors.get(&was.connected.to).copied().filter(|a| same && base(was) - base(a) == was.connected.at);
        let last = self.main.last()?;
        let a = named.filter(|a| at < last.end() || a.id != last.id).or_else(|| nearest(self.main, at).filter(|_| at < last.end()))?;
        Some((a, at - base(a)))
    }
}
/// The timeline made gapless again after an edit.
fn settle(e: &mut Ed, was: &Sequence, told: &Told) -> Result<()> {
    let Some(mut first) = e.s.video.first().cloned() else { return Ok(()) };
    let clips = was.tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, (c, t.id)))).collect();
    let main: &[ClipRef] = was.video.first().map_or(&[], |t| &t.clips);
    let b = Before { clips, main, anchors: main.iter().map(|c| (c.id, c)).collect(), told, parts: Default::default() };
    // the primary storyline from 0, without gaps (a locked one stays as it is)
    let closes = Closes(if first.locked { vec![] } else { gaps(&e.s) });
    let (mut to, mut by): (HashMap<Id, Time>, HashMap<Id, Time>) = Default::default();
    let mut parts = Parts { of: HashMap::new(), fd: e.fd() };
    let mut otherwise: HashSet<Id> = HashSet::new();
    for c in &first.clips {
        let t = closes.stays(c.start);
        to.insert(c.id, t);
        by.insert(c.id, t - c.start);
        if let Some(of) = b.root(c.id) {
            let from = if of.id == c.id && slipped(of, c) { of.key_origin } else { c.key_origin };
            let runs = runs_otherwise(of, c).then(|| (of.clone(), c.clone(), t));
            if runs.is_some() {
                otherwise.insert(c.id);
            }
            parts.of.entry(of.id).or_default().push(Part { id: c.id, from, to: from + c.dur, base: t - from, runs })
        }
    }
    let goes = |c: &Clip| by[&c.id].0 != 0 || b.place(c).is_some_and(|t| t != to[&c.id]) && !b.by_hand(c, first.id);
    let up = first.clips.iter().enumerate().filter(|(_, c)| goes(c)).map(|(i, _)| (Tr(TrackKind::Video, 0), i));
    e.check_locked_partners(up.collect::<Vec<_>>().into_iter())?;
    if part_sound(e, &b, &to) {
        first = e.s.video[0].clone()
    }
    // what is linked to its clips goes with them, as it lay beside them
    let mut of_link: HashMap<Id, Vec<&ClipRef>> = HashMap::new();
    first.clips.iter().filter(|c| c.link != 0).for_each(|c| of_link.entry(c.link).or_default().push(c));
    let mut main: HashSet<Id> = first.clips.iter().map(|c| c.id).collect();
    // the others by their links: (track, locked, clip)
    let mut groups: Vec<Vec<(Id, bool, ClipRef)>> = vec![];
    let mut of_group: HashMap<Id, usize> = HashMap::new();
    for t in e.s.tracks().filter(|t| t.id != first.id) {
        for c in &t.clips {
            let Some(v) = of_link.get(&c.link).and_then(|v| v.iter().max_by_key(|v| b.over(v, c))).filter(|v| t.kind != TrackKind::Subtitle || b.over(v, c).0 > 0) else {
                let n = groups.len();
                let g = if c.link == 0 { n } else { *of_group.entry(c.link).or_insert(n) };
                if g == n {
                    groups.push(vec![])
                }
                groups[g].push((t.id, t.locked, c.clone()));
                continue;
            };
            main.insert(c.id);
            let beside = || {
                // (with one that runs otherwise the edit has brought what belongs to it along: sound that began before its picture does so by less, captions are as long as what they say)
                let linked = b.root(c.id)?.link != 0 && b.root(c.id)?.link == b.root(v.id)?.link && !otherwise.contains(&v.id);
                (linked && !b.by_hand(c, t.id) && !b.by_hand(v, first.id)).then_some(b.place(c)? + to[&v.id] - b.place(v)?)
            };
            to.insert(c.id, beside().unwrap_or(c.start + by[&v.id]));
        }
    }
    // connected ones where their anchor is, or where they were put; linked ones together, by the lowest picture among them, else the first sound
    let mut hangs: HashMap<Id, Id> = HashMap::new();
    let mut hand: HashSet<Id> = HashSet::new();
    let mut left: HashSet<Id> = HashSet::new();
    // captions that last otherwise: how long, and as they were
    let mut lasts: Vec<(Id, Time, ClipRef)> = vec![];
    let caption = |t: Id| e.s.subs.iter().any(|s| s.id == t);
    let captions: HashSet<Id> = groups.iter().flatten().filter(|x| caption(x.0)).map(|x| x.0).collect();
    for g in groups.into_iter().flat_map(|g| at_once(g, &b)) {
        let put = g.iter().any(|x| b.by_hand(&x.2, x.0));
        let (caption, lead) = (captions.contains(&g[0].0), &g[0].2);
        let place = |x: &Clip| if put { x.start } else { b.place(x).unwrap_or(x.start) };
        let (on, at) = match put {
            // (over a picture that moves up it goes along)
            true => first.clips.iter().find(|v| v.contains(lead.start)).map_or((None, lead.start), |v| (Some(v.id), lead.start + by[&v.id])),
            false => {
                // (most of a caption is what lies over its picture: G-97 h)
                let half = if caption { e.s.rate.snap_down(lead.dur / 2) } else { Time::ZERO };
                let over = b.anchor(lead, half).and_then(|(a, k)| parts.over(a, (k - half, k - half + lead.dur), k));
                match over {
                    Some((p, from, to)) if p.runs.is_some() => {
                        // (the picture under its head is under its tail where that runs the other way round)
                        let from = if !caption && p.turned() { (to - lead.dur).max(p.base + p.from) } else { from };
                        // (sound by itself may begin between two frames)
                        let from = if e.s.audio.iter().any(|t| t.id == g[0].0) { from } else { e.snap(from) }.max(Time::ZERO);
                        let old = b.root(lead.id).filter(|o| caption && o.id == lead.id && (o.dur, o.key_origin) == (lead.dur, lead.key_origin) && g.len() == 1);
                        if let Some(o) = old {
                            lasts.push((lead.id, (e.snap(to) - from).max(e.fd()), o.clone()))
                        }
                        (Some(p.id), from)
                    }
                    // (the recording of a clip that runs a little slower may begin between two frames, what lies over it does not)
                    Some((p, from, _)) => (Some(p.id), if e.s.audio.iter().any(|t| t.id == g[0].0) { from } else { e.snap(from) }),
                    None => (None, closes.stays(lead.start)),
                }
            }
        };
        let far = at - place(lead);
        // a locked track stays as it is, with what is linked to a clip on it, and is named
        if g.iter().any(|x| x.1) {
            g.iter().filter(|x| place(&x.2) + far != x.2.start).for_each(|x| e.report.stay(x.0));
            continue;
        }
        for (_, _, x) in &g {
            to.insert(x.id, place(x) + far);
            hangs.extend(on.map(|a| (x.id, a)));
            if put {
                hand.insert(x.id);
            } else if on.is_none() {
                left.insert(x.id);
            }
        }
    }
    lay(e, &to)?;
    last(e, lasts)?;
    connect_to(&mut e.s, &main, &hangs);
    // (who stays where two meet: what belongs to the storyline, what was put there, what did not move)
    let moved = |c: &Clip| !hand.contains(&c.id) && b.place(c) != Some(c.start);
    clear_collisions(e, &main, &moved)?;
    part_captions(e, &left)?;
    if !e.s.markers_stay && (told.rippled || !otherwise.is_empty() || first.clips.iter().any(|c| b.place(c) != Some(to[&c.id]))) {
        mark(e, was, &b, &parts, &closes)
    }
    // what is told of the edit is what has moved now
    super::ripple::forget(&e.s);
    let gone = |t: &TrackRef| {
        let by = t.clips.iter().filter(|c| !told.chosen.contains(&c.id)).filter_map(|c| Some(c.start - b.clips.get(&c.id)?.0.start)).filter(|d| d.0 != 0);
        let (clips, by) = by.fold((0, Time::ZERO), |x, d| (x.0 + 1, d));
        (clips > 0).then_some(super::RippleMoved { track: t.id, by, clips })
    };
    e.report.moved = e.s.tracks().filter_map(gone).collect();
    Ok(())
}
/// Linked clips that lie over each other, directly or through one another, stay so; others of the link go each by itself.
fn at_once(g: Vec<(Id, bool, ClipRef)>, b: &Before) -> Vec<Vec<(Id, bool, ClipRef)>> {
    if g.len() < 2 {
        return vec![g];
    }
    let mut spans: Vec<(Time, Time)> = g.iter().map(|x| b.span(&x.2)).collect();
    spans.sort();
    let mut runs: Vec<(Time, Time)> = vec![];
    for (from, to) in spans {
        match runs.last_mut() {
            Some(l) if from < l.1 => l.1 = l.1.max(to),
            _ => runs.push((from, to)),
        }
    }
    let mut out = vec![vec![]; runs.len()];
    for x in g {
        let at = b.span(&x.2).0;
        out[runs.partition_point(|r| r.0 <= at) - 1].push(x)
    }
    out
}
/// Sound that belongs to several pictures of the storyline which do not move as one is cut where they part: each of them keeps its own. (In a timeline of tracks it stays
/// whole where there is no room for its parts.)
fn part_sound(e: &mut Ed, b: &Before, to: &HashMap<Id, Time>) -> bool {
    let mut of: std::collections::BTreeMap<Id, Vec<ClipRef>> = Default::default();
    e.s.video[0].clips.iter().filter(|c| c.link != 0).for_each(|c| of.entry(c.link).or_default().push(c.clone()));
    let main = e.s.video[0].id;
    let mut any = false;
    for (link, mut v) in of.into_iter().filter(|x| x.1.len() > 1) {
        let far = |c: &ClipRef| b.place(c).map(|t| to[&c.id] - t);
        if v.iter().any(|c| b.by_hand(c, main)) || v.windows(2).all(|w| far(&w[0]) == far(&w[1])) {
            continue;
        }
        v.sort_by_key(|c| b.place(c));
        // (where one begins that goes otherwise than the one before it)
        let parts: Vec<Time> = v.windows(2).filter(|w| far(&w[0]) != far(&w[1])).filter_map(|w| b.place(&w[1])).collect();
        for tr in e.open_tracks().into_iter().filter(|tr| tr.0 != TrackKind::Subtitle && *tr != Tr(TrackKind::Video, 0)) {
            let track = e.t(tr).id;
            for t in &parts {
                let cut = e.t(tr).clips.iter().position(|c| c.link == link && !b.by_hand(c, track) && b.place(c).is_some_and(|p| p < *t && *t < p + c.dur));
                if let Some(i) = cut {
                    let (c, p) = (e.c(tr, i).clone(), b.span(e.c(tr, i)).0);
                    let right = e.split_at(tr, i, c.start + (*t - p));
                    b.parts.borrow_mut().insert(right, c.id);
                }
            }
        }
        // a link for each
        let links: Vec<Id> = parts.iter().map(|_| e.p.new_id()).collect();
        for tr in e.open_tracks() {
            let of = |c: &Clip| {
                let s = b.span(c);
                parts.partition_point(|t| *t <= s.0 + (s.1 - s.0) / 2).checked_sub(1).map(|k| links[k])
            };
            let new: Vec<(usize, Id)> = e.t(tr).clips.iter().enumerate().filter(|(_, c)| c.link == link).filter_map(|(i, c)| Some((i, of(c)?))).collect();
            new.into_iter().for_each(|(i, l)| e.cm(tr, i).link = l)
        }
        e.cuts.clear();
        links.into_iter().chain([link]).for_each(|l| e.note_thinned(l));
        any = true
    }
    any
}
/// Where clips go that are moved by hand in a gapless timeline.
pub(crate) enum Dropped {
    /// Onto tracks beside the storyline.
    Beside,
    /// Onto the storyline, between two clips: as an insert, so far from where they are.
    Between(Time),
    /// Clips of the storyline have changed their order; these are the ones that were named.
    There(Vec<Id>),
}
impl Ed<'_> {
    /// Clips that are pulled along the storyline, or onto it, go between the two clips that are nearest to where the first of them would begin;
    /// where that is their own place nothing changes.
    pub(crate) fn dropped(&mut self, clips: &[Id], dt: Time, d_track: i32, copy: bool, linked: bool) -> Result<Dropped> {
        const V1: Tr = Tr(TrackKind::Video, 0);
        let named: HashSet<Id> = clips.iter().copied().collect();
        let lands = |tr: Tr| tr.0 == TrackKind::Video && tr.1 as i32 + d_track == 0;
        let all = self.all();
        let mut first: Option<(Tr, Time)> = None;
        for tr in all.iter().filter(|tr| lands(**tr)) {
            let c = self.t(*tr).clips.iter().find(|c| named.contains(&c.id));
            first = c.map(|c| (*tr, c.start)).into_iter().chain(first).min_by_key(|x| x.1)
        }
        let Some((from, start)) = first else { return Ok(Dropped::Beside) };
        self.unlocked(V1)?;
        let moves = from == V1 && !copy;
        let (go, stay): (Vec<ClipRef>, Vec<ClipRef>) = self.t(V1).clips.iter().cloned().partition(|c| moves && named.contains(&c.id));
        // (the film without them)
        let mut cuts = vec![Time::ZERO];
        stay.iter().for_each(|c| cuts.push(*cuts.last().unwrap() + c.dur));
        let goal = (start + dt).max(Time::ZERO);
        let (i, at) = cuts.iter().copied().enumerate().min_by_key(|(_, t)| (*t - goal).abs()).expect("a cut at 0");
        if !moves {
            // (with sound that begins before its picture an insert would cut what lies there)
            let links: HashSet<Id> = self.all().iter().flat_map(|tr| &self.t(*tr).clips).filter(|c| named.contains(&c.id) && linked && c.link != 0).map(|c| c.link).collect();
            let early = all.iter().flat_map(|tr| &self.t(*tr).clips).any(|c| (named.contains(&c.id) || links.contains(&c.link)) && c.start < start);
            return Ok(if early { Dropped::Beside } else { Dropped::Between(at - start) });
        }
        let order: Vec<ClipRef> = stay[..i].iter().chain(&go).chain(&stay[i..]).cloned().collect();
        let same = order.iter().zip(&self.t(V1).clips).all(|(a, b)| a.id == b.id);
        if !same {
            let mut t = Time::ZERO;
            for (k, c) in order.into_iter().enumerate() {
                let d = c.dur;
                self.tm(V1).clips[k] = c;
                self.cm(V1, k).start = t;
                t += d
            }
            // what belongs to them and what is connected to them follows when the edit is done
            rippled();
            if !linked {
                go.iter().for_each(|c| chosen(c.id))
            }
        }
        Ok(Dropped::There(go.iter().map(|c| c.id).collect()))
    }
    /// Clips that are put over connected ones lie beside them, on the next track above with room on which they are seen and heard as on their own
    /// (`room_like`); those that come onto the storyline cover what they cover.
    pub(crate) fn beside_connected(&mut self, moving: &mut [(Tr, Clip)], dt: Time) -> Result<()> {
        if !self.s.gapless || moving.iter().any(|(tr, _)| *tr == Tr(TrackKind::Video, 0)) {
            return Ok(());
        }
        let mut taken: Vec<(Tr, Time, Time)> = vec![];
        for j in 0..moving.len() {
            let (tr, c) = (moving[j].0, &moving[j].1);
            if tr.0 == TrackKind::Subtitle {
                continue;
            }
            let (a, b) = (c.start + dt, c.end() + dt);
            while tr.1 >= self.s.list(tr.0).len() {
                self.new_track(tr.0, None, "")?;
            }
            let room = |on: Tr| taken.iter().all(|x| x.0 != on || x.2 <= a || x.1 >= b);
            let (on, new) = if !self.t(tr).locked && self.is_free(tr, a, b) && room(tr) { (tr, false) } else { self.room_like(tr, (a, b), true, &room)? };
            if new {
                // (a track that comes between moves those above it up)
                let up = |x: &mut Tr| x.1 += usize::from(x.0 == on.0 && x.1 >= on.1);
                moving.iter_mut().for_each(|m| up(&mut m.0));
                taken.iter_mut().for_each(|t| up(&mut t.0));
            }
            moving[j].0 = on;
            taken.push((on, a, b))
        }
        Ok(())
    }
    /// A track for a clip that has no room on `from` over [a, b): the nearest one of its kind with room there (`up`: above it) on which it is seen and heard as on
    /// `from` (`alike`), and of pictures one with nothing between the two at that time, so that it stays over what it lay over and under what lay over it;
    /// else a new one like `from` just above it (true). `room`: what else is taken.
    fn room_like(&mut self, from: Tr, (a, b): (Time, Time), up: bool, room: &dyn Fn(Tr) -> bool) -> Result<(Tr, bool)> {
        let (kind, i) = (from.0, from.1);
        let me = self.s.list(kind)[i].clone();
        let open = |k: usize| self.is_free(Tr(kind, k), a, b) && room(Tr(kind, k));
        let fits = |k: &usize| *k != i && (!up || *k > i) && !self.t(Tr(kind, *k)).locked && open(*k) && alike(&me, self.t(Tr(kind, *k)));
        let between = |k: &usize| kind != TrackKind::Video || ((*k).min(i) + 1..(*k).max(i)).all(open);
        let near = (usize::from(kind == TrackKind::Video)..self.s.list(kind).len()).filter(fits).filter(between).min_by_key(|k| (k.abs_diff(i), *k < i));
        if let Some(k) = near {
            return Ok((Tr(kind, k), false));
        }
        let to = self.new_track(kind, Some(i + 1), "")?;
        let (mut fx, mut afx, mut feed) = (me.fx.clone(), me.afx.clone(), me.feed.clone());
        fx.iter_mut().chain(&mut afx).for_each(|e| super::primitives::fresh_fx(self.p, e));
        feed.sends.iter_mut().for_each(|s| s.id = self.p.new_id());
        let t = self.tm(to);
        (t.muted, t.solo, t.audio, t.fx, t.afx, t.feed, t.folder, t.sync_lock) = (me.muted, me.solo, me.audio.clone(), fx, afx, feed, me.folder, me.sync_lock);
        Ok((to, true))
    }
}
/// Two tracks do the same to what lies on them, as it is seen and heard: hidden or muted, solo, and of pictures their effects, of sound their levels, effects and
/// where it goes (the numbers of effects and sends aside).
fn alike(a: &Track, b: &Track) -> bool {
    let fx = |v: &[Effect]| -> Vec<Effect> {
        let shape = |m: &Arc<crate::vector::VShape>| Arc::new(crate::vector::VShape { id: 0, ..(**m).clone() });
        v.iter().map(|e| Effect { id: 0, masks: e.masks.iter().map(shape).collect(), ..e.clone() }).collect()
    };
    let feed = |f: &crate::mixing::Feed| crate::mixing::Feed { sends: f.sends.iter().map(|s| crate::mixing::SendTo { id: 0, ..s.clone() }).collect(), ..f.clone() };
    (a.kind, a.muted, a.solo) == (b.kind, b.muted, b.solo)
        && match a.kind {
            TrackKind::Video => fx(&a.fx) == fx(&b.fx),
            _ => a.audio == b.audio && fx(&a.afx) == fx(&b.afx) && feed(&a.feed) == feed(&b.feed),
        }
}
/// Clips where they go. What would begin before the timeline begins with it.
fn lay(e: &mut Ed, to: &HashMap<Id, Time>) -> Result<()> {
    for tr in e.open_tracks() {
        let moves: Vec<(usize, Time)> = e.t(tr).clips.iter().enumerate().filter_map(|(i, c)| Some((i, *to.get(&c.id)?)).filter(|m| m.1 != c.start)).collect();
        if moves.is_empty() {
            continue;
        }
        for (i, t) in moves {
            let src = e.src(tr, e.c(tr, i));
            let c = e.cm(tr, i);
            c.start = t;
            if t < Time::ZERO {
                let d = Time::ZERO - t;
                if d < c.dur { trim_head(c, d, &src) } else { c.start = Time::ZERO }
            }
        }
        e.tm(tr).clips.sort_by_key(|c| c.start);
    }
    Ok(())
}
/// Captions over a clip that runs otherwise last as long as their picture does, each of their words where it is said.
fn last(e: &mut Ed, them: Vec<(Id, Time, ClipRef)>) -> Result<()> {
    for (id, dur, was) in them {
        let (tr, i) = e.find(id)?;
        let c = e.cm(tr, i);
        if c.dur == dur {
            continue;
        }
        c.dur = dur;
        words_last(c, &was)
    }
    Ok(())
}
/// The words of a caption that is shorter or longer now.
pub(crate) fn words_last(c: &mut Clip, was: &Clip) {
    let (from, k) = (c.start, c.dur.0 as f64 / was.dur.0.max(1) as f64);
    if !was.words.is_empty() {
        super::ripple::words_at(c, was, |t| from + (t - was.start).mul_f64(k))
    }
}
/// What each clip is connected to: what it hangs on, else what lies under it; what belongs to the primary storyline is connected to nothing.
fn connect_to(s: &mut Sequence, main: &HashSet<Id>, hangs: &HashMap<Id, Id>) {
    let Some(v) = s.video.first().cloned() else { return };
    let anchors: HashMap<Id, &ClipRef> = v.clips.iter().map(|c| (c.id, c)).collect();
    for t in s.video.iter_mut().chain(&mut s.audio).filter(|t| !t.locked) {
        let of = |c: &Clip| match () {
            _ if main.contains(&c.id) => Connection::default(),
            _ => hangs.get(&c.id).and_then(|a| anchors.get(a).copied()).or_else(|| nearest(&v.clips, c.start)).map_or(Connection::default(), |a| connection(a, c)),
        };
        if t.clips.iter().any(|c| c.connected != of(c)) {
            for c in &mut Arc::make_mut(t).clips {
                let k = of(c);
                if c.connected != k {
                    Arc::make_mut(c).connected = k
                }
            }
        }
    }
}
/// Clips that cover others on a track go to the nearest track of their kind where there is room and on which they are seen and heard as before, a new one
/// like theirs when there is none (`room_like`): of two, one that is connected before one that belongs to the storyline, one that moved before one that did
/// not, else the later one; never one of the storyline itself.
fn clear_collisions(e: &mut Ed, main: &HashSet<Id>, moved: &dyn Fn(&Clip) -> bool) -> Result<()> {
    for kind in [TrackKind::Video, TrackKind::Audio] {
        let first = usize::from(kind == TrackKind::Video);
        let mut i = first;
        while i < e.s.list(kind).len() {
            let t = &e.s.list(kind)[i];
            let meet = t.clips.windows(2).find(|w| w[0].end() > w[1].start).filter(|_| !t.locked);
            let Some(w) = meet else {
                i += 1;
                continue;
            };
            let goes = |c: &Clip| (!main.contains(&c.id), moved(c));
            let c = if goes(&w[0]) > goes(&w[1]) { w[0].clone() } else { w[1].clone() };
            e.tm(Tr(kind, i)).clips.retain(|x| x.id != c.id);
            let (to, _) = e.room_like(Tr(kind, i), (c.start, c.end()), false, &|_| true)?;
            e.put_ref(to, c);
        }
    }
    Ok(())
}
/// Captions that came over each other: those whose picture is gone go to a track of their own, of others the one ends where the other begins.
fn part_captions(e: &mut Ed, left: &HashSet<Id>) -> Result<()> {
    let meet = |e: &Ed, tr: Tr| !e.t(tr).locked && e.t(tr).clips.windows(2).any(|w| w[0].end() > w[1].start);
    for tr in e.all().into_iter().filter(|tr| tr.0 == TrackKind::Subtitle).filter(|tr| meet(e, *tr)).collect::<Vec<_>>() {
        let all = e.t(tr).clips.clone();
        let over = |c: &ClipRef| all.iter().any(|x| x.id != c.id && x.start < c.end() && c.start < x.end());
        let (go, stay): (Vec<ClipRef>, Vec<ClipRef>) = all.iter().cloned().partition(|c| left.contains(&c.id) && over(c));
        e.tm(tr).clips = stay;
        let mut beside = vec![];
        for c in go {
            let free = beside.iter().copied().find(|t| e.is_free(*t, c.start, c.end()));
            let to = match free {
                Some(t) => t,
                None => {
                    let t = e.new_track(TrackKind::Subtitle, None, "")?;
                    let (language, style) = (e.t(tr).language.clone(), e.t(tr).style.clone());
                    (e.tm(t).language, e.tm(t).style) = (language, style);
                    beside.push(t);
                    t
                }
            };
            e.put_ref(to, c);
        }
        if meet(e, tr) {
            e.part_captions(tr)?
        }
    }
    Ok(())
}
/// Markers at the picture that they mark; where that is gone, where the edit has put them.
fn mark(e: &mut Ed, was: &Sequence, b: &Before, parts: &Parts, closes: &Closes) {
    let (fd, rate) = (e.fd(), e.s.rate);
    let under = |t: Time| nearest(b.main, t).filter(|c| c.contains(t));
    let of = |t: Time| under(t).and_then(|a| parts.now(a, t - base(a))).map(|x| x.1);
    for m in &mut e.s.markers {
        let Some(old) = was.markers.iter().find(|o| o.id == m.id) else { continue };
        // over a clip that runs otherwise: as long as its pictures are
        let end = old.t + old.dur.max(fd);
        let over = under(old.t).and_then(|a| parts.over(a, (old.t - base(a), end - base(a)), old.t - base(a)));
        if let Some((_, from, to)) = over.filter(|o| o.0.runs.is_some()) {
            m.t = rate.snap(from).max(Time::ZERO);
            if old.dur.0 > 0 {
                m.dur = (rate.snap(to) - m.t).max(fd)
            }
            continue;
        }
        let t = of(old.t).unwrap_or_else(|| closes.moment(m.t)).max(Time::ZERO);
        if old.dur.0 > 0 {
            let end = of(old.t + old.dur - fd).map(|t| t + fd).unwrap_or_else(|| closes.moment(m.t + m.dur));
            // (its end may lie in front of it now: then it is as long as it was)
            m.dur = if end > t { end - t } else { old.dur }
        }
        m.t = rate.snap(t)
    }
}
/// What moves with a clip that is connected: the linked clips that are none of the storyline, in the order of their tracks. The first of them says where they hang.
fn together(s: &Sequence, main: &HashSet<Id>, c: &Clip) -> Vec<ClipRef> {
    let with = |x: &&ClipRef| !main.contains(&x.id) && (x.id == c.id || c.link != 0 && x.link == c.link);
    s.video.iter().skip(1).chain(&s.audio).flat_map(|t| &t.clips).filter(with).cloned().collect()
}
/// Every clip of the other tracks connected to the clip of the primary storyline under its head, where it is not connected so already. (Locked tracks stay as they are: what lies on
/// them belongs to what is under it when they are unlocked.)
pub fn connect_all(s: &mut Sequence) {
    let main = primary(s);
    let Some(v) = s.video.first().cloned() else { return };
    let anchors: HashMap<Id, &ClipRef> = v.clips.iter().map(|c| (c.id, c)).collect();
    let mut joins: HashMap<Id, Connection> = HashMap::new();
    for c in s.video.iter().skip(1).chain(&s.audio).flat_map(|t| &t.clips).filter(|c| !main.contains(&c.id)) {
        let kept = anchors.get(&c.connected.to).is_some_and(|a| base(a) + c.connected.at == base(c));
        let head = || if c.link == 0 { c.start } else { together(s, &main, c).first().map_or(c.start, |x| x.start) };
        if !kept && let Some(u) = under(s, head()) {
            joins.insert(c.id, connection(u, c));
        }
    }
    for t in s.video.iter_mut().skip(1).chain(&mut s.audio).filter(|t| !t.locked) {
        if t.clips.iter().any(|c| joins.contains_key(&c.id)) {
            for c in &mut Arc::make_mut(t).clips {
                if let Some(j) = joins.get(&c.id) {
                    Arc::make_mut(c).connected = *j;
                }
            }
        }
    }
}
/// Copies of clips are connected to the copies of what those were connected to.
pub(crate) fn follow_copies(pairs: &mut [(&Clip, &mut Clip)]) {
    if pairs.iter().all(|(_, c)| c.connected.to == 0) {
        return;
    }
    let now: HashMap<Id, Id> = pairs.iter().map(|(old, c)| (old.id, c.id)).collect();
    for (_, c) in pairs {
        if let Some(to) = now.get(&c.connected.to) {
            c.connected.to = *to
        }
    }
}
/// Switches the mode of a timeline. Into gapless: its primary storyline must have no gaps (they are named), and every other clip is connected
/// where it lies; nothing moves. Out of it: connections are kept, and used again when it is switched back while they still hold.
pub fn set_gapless(p: &mut Project, seq: Id, on: bool) -> Result<()> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    ensure!(!s.multicam || !on, "'{}' is a multicam timeline: its angles lie side by side, not on one storyline", s.name);
    let mut q = (*s).clone();
    if on {
        let g = gaps(&q);
        ensure!(
            g.is_empty(),
            "the primary storyline ({}) of '{}' has {} gap(s): {}. A gapless timeline has none: close them first (edit op=close_all_gaps track={}) or fill them",
            q.track_label(q.video.first().map_or(0, |t| t.id)),
            q.name,
            g.len(),
            g.iter().take(6).map(|(a, b)| format!("{} to {}", a.clock(), b.clock())).collect::<Vec<_>>().join(", "),
            q.track_label(q.video.first().map_or(0, |t| t.id))
        );
        connect_all(&mut q);
    }
    q.gapless = on;
    p.sequences.insert(seq, Arc::new(q));
    Ok(())
}
/// Connects clips, with what is linked to them, to a clip of the primary storyline (`to`), or each to the one under its head; their place stays.
pub fn connect(p: &mut Project, seq: Id, clips: &[Id], to: Option<Id>) -> Result<Vec<(Id, Id)>> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    let v = s.video.first().context("the timeline has no video track: no primary storyline")?;
    let main = primary(&s);
    let anchor = to.map(|a| v.clips.iter().find(|c| c.id == a).with_context(|| format!("clip:{a} is not on the primary storyline ({})", s.track_label(v.id)))).transpose()?;
    let mut out = vec![];
    for id in clips {
        let c = s.clip(*id).with_context(|| format!("no clip:{id}"))?;
        ensure!(!main.contains(id), "'{}' is of the primary storyline ({}): what is connected lies on the other tracks", c.name, s.track_label(v.id));
        let (tr, _, _) = s.find(*id).context("clip")?;
        ensure!(tr.kind != TrackKind::Subtitle, "'{}' is a subtitle: subtitles follow the clips they are linked to", c.name);
        ensure!(!tr.locked, "'{}' lies on {}, a locked track", c.name, s.track_label(tr.id));
        let all = together(&s, &main, c);
        let at = all.first().map_or(c.start, |x| x.start);
        let a = anchor.or_else(|| under(&s, at)).with_context(|| format!("the primary storyline is empty: nothing to connect '{}' to", c.name))?;
        for x in all.iter().filter(|x| s.find(x.id).is_some_and(|f| !f.0.locked)) {
            if !out.contains(&(x.id, a.id)) {
                out.push((x.id, a.id));
            }
            p.clip_mut(seq, x.id)?.connected = connection(a, x);
        }
    }
    Ok(out)
}
