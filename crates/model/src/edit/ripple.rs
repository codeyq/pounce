//! Opening and closing time (G-97). A ripple moves what begins at or after the edit point. On a track that is not the edit's own
//! nothing is ever cut or shortened: an item that spans the edit point, or begins inside the time that is closed, stays; what lies
//! behind it moves by the full amount, or the whole track stays and is named. Linked items of a moved clip move with it. Captions that
//! are linked belong to the edit of their clip (G-97 h): they lose what they say in time that closes.
use super::primitives::{FAR, trim_head, trim_tail};
use super::transaction::{Ed, Tr};
use super::trim::Edge;
use crate::model::*;
use pn_base::*;
use std::cell::RefCell;
use crate::ids::{HashMap, HashSet};
use std::sync::Arc;

/// Tracks that follow a ripple besides the edit's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RippleTracks {
    /// Those with sync lock.
    #[default]
    Locked,
    All,
    /// These; none = only the edit's own tracks.
    Only(Vec<Id>),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RippleOptions {
    pub tracks: RippleTracks,
}
/// `clips` clips moved by `by` (the last one's amount when they differ).
#[derive(Clone, Debug, PartialEq)]
pub struct RippleMoved {
    pub track: Id,
    pub by: Time,
    pub clips: usize,
}
/// What ripples did to the tracks, the edit's own among them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RippleReport {
    pub moved: Vec<RippleMoved>,
    /// Tracks that should have followed and did not (no room, or locked), and those on which a linked item was left behind.
    pub stayed: Vec<Id>,
    /// Captions that lost a part of themselves with the time that closed, or made room for those behind them, and those that went with it whole (G-97 h).
    pub shortened: Vec<Id>,
    pub gone: Vec<Id>,
    /// Layers of the edit's own tracks that lost what they had in the time that closed.
    pub layers: Vec<Id>,
}
impl RippleReport {
    pub(crate) fn stay(&mut self, track: Id) {
        if !self.stayed.contains(&track) {
            self.stayed.push(track);
        }
    }
    fn add(&mut self, m: RippleMoved) {
        match self.moved.iter_mut().find(|x| x.track == m.track) {
            Some(x) => (x.by, x.clips) = (x.by + m.by, x.clips.max(m.clips)),
            None => self.moved.push(m),
        }
    }
    fn merge(&mut self, o: RippleReport) {
        o.moved.into_iter().for_each(|m| self.add(m));
        o.stayed.into_iter().for_each(|t| self.stay(t));
        self.gone.extend(o.gone);
        let new = o.shortened.into_iter().filter(|c| !self.shortened.contains(c)).collect::<Vec<_>>();
        self.shortened.extend(new);
        let new = o.layers.into_iter().filter(|t| !self.layers.contains(t)).collect::<Vec<_>>();
        self.layers.extend(new);
        self.shortened.retain(|c| !self.gone.contains(c));
    }
    pub(super) fn shorten(&mut self, caption: Id) {
        if !self.shortened.contains(&caption) {
            self.shortened.push(caption);
        }
    }
}
thread_local! { static SCOPE: RefCell<Option<(RippleOptions, RippleReport)>> = const { RefCell::new(None) }; }
/// Runs edits with these options and reports what their ripples did. Edits outside of it ripple the tracks with sync lock.
pub fn rippling<R>(o: RippleOptions, f: impl FnOnce() -> Result<R>) -> Result<(R, RippleReport)> {
    struct Restore(Option<(RippleOptions, RippleReport)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPE.with(|s| *s.borrow_mut() = self.0.take());
        }
    }
    let _outer = Restore(SCOPE.with(|s| s.borrow_mut().replace((o, RippleReport::default()))));
    let r = f()?;
    let mut said = SCOPE.with(|s| s.borrow_mut().take()).map(|s| s.1).unwrap_or_default();
    // there and back again
    said.moved.retain(|m| m.by.0 != 0);
    Ok((r, said))
}
thread_local! { static UNLINKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Runs edits that take no word about links of their own (place, paste) with links followed, or ignored (GT-5, GT-6).
pub fn following_links<R>(on: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            UNLINKED.with(|x| x.set(self.0))
        }
    }
    let _outer = Restore(UNLINKED.with(|x| x.replace(!on)));
    f()
}
pub(crate) fn links_in_scope() -> bool {
    !UNLINKED.with(|x| x.get())
}
pub(crate) fn tracks_in_scope() -> RippleTracks {
    SCOPE.with(|s| s.borrow().as_ref().map(|s| s.0.tracks.clone()).unwrap_or_default())
}
pub(crate) fn report(r: RippleReport) {
    SCOPE.with(|s| {
        if let Some(s) = &mut *s.borrow_mut() {
            s.1.merge(r);
        }
    })
}
/// What was said of the tracks of a timeline does not hold any more (a gapless one, which is settled behind the edit).
pub(crate) fn forget(s: &Sequence) {
    SCOPE.with(|x| {
        if let Some(x) = &mut *x.borrow_mut() {
            x.1.moved.retain(|m| s.track(m.track).is_none());
            x.1.stayed.retain(|t| s.track(*t).is_none());
        }
    })
}

/// What begins at or after `at` moves by `d`; the edit's own tracks have points of their own.
#[derive(Clone)]
pub(crate) struct Step {
    pub at: Time,
    pub d: Time,
    pub own: Vec<(Tr, Time)>,
}
/// How far what begins at a time moves on one track: points in order with the sum up to each.
pub(crate) struct Table(Vec<(Time, Time)>);
impl Table {
    fn new(steps: &[Step], tr: Option<Tr>, only_own: bool) -> Table {
        let point = |s: &Step| s.own.iter().find(|o| Some(o.0) == tr).map(|o| o.1).or((!only_own).then_some(s.at));
        let mut t: Vec<(Time, Time)> = steps.iter().filter_map(|s| Some((point(s)?, s.d))).collect();
        t.sort_by_key(|x| x.0);
        let mut sum = Time::ZERO;
        t.iter_mut().for_each(|x| {
            sum += x.1;
            x.1 = sum;
        });
        Table(t)
    }
    pub(crate) fn at(&self, t: Time) -> Time {
        self.0[..self.0.partition_point(|x| x.0 <= t)].last().map_or(Time::ZERO, |x| x.1)
    }
}
/// An edited track: how its clips move, how far what begins at a time does, and whether it has no room for all of it.
pub(crate) struct OwnMoves(pub Tr, pub Moves, pub Table, pub bool);
/// How far a clip goes by these.
fn gone(moves: &[(Tr, Moves)], tr: Tr, i: usize) -> Time {
    let m = moves.iter().find(|m| m.0 == tr).map(|m| &m.1);
    m.and_then(|m| m.binary_search_by_key(&i, |m| m.0).ok().map(|k| m[k].1)).unwrap_or_default()
}
/// The words of a caption, where they are said now: `place` is where what was said at a time of the timeline is said.
pub(super) fn words_at(c: &mut Clip, was: &Clip, place: impl Fn(Time) -> Time) {
    for (w, o) in c.words.iter_mut().zip(&was.words) {
        let (a, b) = (was.start + (o.t - was.key_origin), was.start + (o.t + o.dur - was.key_origin));
        let (a, b) = (place(a), place(b));
        (w.t, w.dur) = (c.key_origin + (a.min(b) - c.start), (b - a).abs());
    }
    if !c.words.is_sorted_by_key(|w| w.t) {
        c.words.sort_by_key(|w| w.t)
    }
}
/// Time that an edit closes out of a clip: its link, from, to. Captions with this link lose what they say there (`close_captions`).
pub(crate) type Closed = (Id, Time, Time);
fn began(stood: &HashMap<Id, Time>, c: &Clip) -> Time {
    stood.get(&c.id).copied().unwrap_or(c.start)
}
/// Clips of one track by index and how far they move.
pub(super) type Moves = Vec<(usize, Time)>;
/// What tracks that are not the edit's own do: how their clips move, which of them are named, and captions that end earlier.
struct Following {
    moves: Vec<(Tr, Moves)>,
    named: Vec<Tr>,
    room: Vec<(Id, Time)>,
}
/// How far a clip of a track would move if its track followed.
type By<'a> = &'a dyn Fn(Tr, &Clip) -> Time;

impl Ed<'_> {
    pub(crate) fn follows(&self, tr: Tr) -> bool {
        let t = self.t(tr);
        if self.along.contains(&tr) {
            return true;
        }
        // (a layer does what its track does, which does nothing where it is locked)
        let home = t.feed.layer_of;
        if home != 0 && self.s.track(home).is_some_and(|h| h.locked) {
            return false;
        }
        match &self.ripple {
            RippleTracks::Locked => if home == 0 { t.sync_lock } else { self.s.track(home).is_none_or(|h| h.sync_lock) },
            RippleTracks::All => true,
            RippleTracks::Only(ids) => ids.contains(&t.id) || home != 0 && ids.contains(&home),
        }
    }
    /// The layers of a track of sound that can be cut.
    fn layers_of(&self, tr: Tr) -> Vec<Tr> {
        if tr.0 != TrackKind::Audio {
            return vec![];
        }
        let id = self.t(tr).id;
        (0..self.s.audio.len()).map(|i| Tr(TrackKind::Audio, i)).filter(|l| self.t(*l).feed.layer_of == id && !self.t(*l).locked).collect()
    }
    /// Layers are other recordings of the same: time that is opened or closed on their track is opened or closed on them.
    fn with_layers(&mut self, steps: &[Step]) -> Vec<Step> {
        let mut out = steps.to_vec();
        let edited = Self::own_of(steps);
        for s in &mut out {
            for (tr, point) in s.own.clone() {
                for l in self.layers_of(tr).into_iter().filter(|l| !edited.contains(l)) {
                    if s.d.0 > 0 {
                        self.split_track(l, point);
                        s.own.push((l, point));
                        continue;
                    }
                    // (what closes behind a head that was trimmed lies behind it)
                    let head = self.t(tr).clips.iter().any(|c| self.stood.get(&c.id) == Some(&point));
                    let (a, b) = if head { (point, point - s.d) } else { (point + s.d, point) };
                    let t = self.t(l);
                    if t.clips.get(t.lower_bound(a)).is_some_and(|c| c.start < b) {
                        let id = t.id;
                        if !self.report.layers.contains(&id) {
                            self.report.layers.push(id)
                        }
                        self.carve(l, a, b);
                    }
                    s.own.push((l, b));
                }
            }
            // a track that goes along and is not cut: neither are its layers kept whole where time opens
            if s.d.0 > 0 {
                let whole = |tr: &Tr| tr.0 == TrackKind::Audio && !edited.contains(tr) && self.follows(*tr) && !self.t(*tr).locked && self.t(*tr).at(s.at).is_none_or(|(_, c)| c.start >= s.at);
                let on: Vec<Tr> = self.all().into_iter().filter(whole).flat_map(|tr| self.layers_of(tr)).filter(|l| !edited.contains(l)).collect();
                for l in on {
                    self.split_track(l, s.at);
                }
            }
        }
        if !self.cuts.is_empty() {
            self.relink();
        }
        out
    }
    /// A part of a layer that goes otherwise than what it lies beside on its track is named.
    fn name_layers(&mut self, moves: &[(Tr, Moves)]) {
        for k in 0..self.s.audio.len() {
            let (l, home) = (Tr(TrackKind::Audio, k), self.s.audio[k].feed.layer_of);
            let Some(h) = self.s.audio.iter().position(|t| home != 0 && t.id == home).map(|i| Tr(TrackKind::Audio, i)) else { continue };
            let of = &self.t(h).clips;
            let apart = self.t(l).clips.iter().enumerate().any(|(i, c)| {
                let first = self.t(h).lower_bound(c.start);
                of[first..].iter().enumerate().take_while(|(_, x)| x.start < c.end()).any(|(n, _)| gone(moves, h, first + n) != gone(moves, l, i))
            });
            if apart {
                let id = self.t(l).id;
                self.report.stay(id)
            }
        }
    }
    /// The layers of these tracks are cut at these times and go along by themselves.
    pub(crate) fn layers_go(&mut self, tracks: &[Tr], at: &[Time]) {
        for l in tracks.iter().flat_map(|tr| self.layers_of(*tr)).filter(|l| !tracks.contains(l)).collect::<Vec<_>>() {
            at.iter().for_each(|t| _ = self.split_track(l, *t));
            self.along.push(l)
        }
        self.relink();
    }
    /// Whether clips of the track stay apart when these move; `order`: and in their order, so that nothing jumps over what stays.
    pub(super) fn apart(&self, tr: Tr, moves: &Moves, order: bool) -> bool {
        let mut by = vec![Time::ZERO; self.t(tr).clips.len()];
        moves.iter().for_each(|(i, d)| by[*i] = *d);
        let mut at: Vec<(Time, Time)> = self.t(tr).clips.iter().zip(by).map(|(c, d)| (c.start + d, c.end() + d)).collect();
        if !order {
            at.sort()
        }
        at.first().is_none_or(|x| x.0.0 >= 0) && at.windows(2).all(|w| w[0].1 <= w[1].0)
    }
    /// Linked items that do not move with their partners by themselves: those that span an edit point, those that begin inside the time that
    /// is closed and those on tracks that do not follow. Returns them with the amount of their partners, and the tracks of those that cannot
    /// come along because a partner stays.
    fn pulled(&self, own: &[Tr], points: &[Time], by: By) -> (HashMap<Id, Time>, Vec<Tr>) {
        let all: Vec<Tr> = self.open_tracks();
        // (captions: at the end)
        let open: Vec<Tr> = all.iter().filter(|tr| tr.0 != TrackKind::Subtitle).copied().collect();
        let mut points = points.to_vec();
        points.sort();
        let spans = |c: &Clip| points.get(points.partition_point(|p| *p <= c.start)).is_some_and(|p| *p < c.end());
        let (mut links, mut amounts): (HashSet<Id>, HashMap<Id, Time>) = Default::default();
        for tr in &open {
            let follows = own.contains(tr) || self.follows(*tr);
            for c in self.t(*tr).clips.iter().filter(|c| c.link != 0) {
                let d = by(*tr, c);
                // also who goes by another amount than a partner (an own track closes its own gap, another one what is closed at all)
                if spans(c) || !follows && d.0 != 0 || *amounts.entry(c.link).or_insert(d) != d {
                    links.insert(c.link);
                }
            }
        }
        let mut groups: HashMap<Id, Vec<(Tr, &ClipRef)>> = HashMap::default();
        if !links.is_empty() {
            for tr in &open {
                let clips = self.t(*tr).clips.iter().filter(|c| links.contains(&c.link));
                clips.for_each(|c| groups.entry(c.link).or_default().push((*tr, c)));
            }
        }
        let (mut out, mut left) = (HashMap::default(), vec![]);
        let was = self.p.seq(self.s.id);
        // an edited clip was in sync with what lay over it before the edit
        let reach = |tr: Tr, c: &Clip| {
            let old = was.filter(|_| own.contains(&tr)).and_then(|s| s.clip(c.id));
            (old.map_or(c.start, |o| o.start.min(c.start)), old.map_or(c.end(), |o| o.end().max(c.end())))
        };
        for group in groups.into_values() {
            let mut group: Vec<(Time, Time, Tr, &ClipRef)> = group
                .into_iter()
                .map(|(tr, c)| {
                    let (a, b) = reach(tr, c);
                    (a, b, tr, c)
                })
                .collect();
            group.sort_by_key(|x| x.0);
            // parts that lie over each other in time are in sync with each other
            let (mut k, mut end) = (0, Time::ZERO);
            for n in 0..=group.len() {
                if n < group.len() && (n == k || group[n].0 < end) {
                    end = if n == k { group[n].1 } else { end.max(group[n].1) };
                    continue;
                }
                let part: Vec<(Tr, &ClipRef)> = group[k..n].iter().map(|x| (x.2, x.3)).collect();
                let goes = |tr: Tr, c: &Clip| by(tr, c).0 != 0 && (own.contains(&tr) || self.follows(tr));
                // of those that begin last: one that moves
                // (what a track does that does not follow says nothing)
                let any = part.iter().any(|x| goes(x.0, x.1));
                if let Some((tr, last)) = part.iter().filter(|x| !any || own.contains(&x.0) || self.follows(x.0)).max_by_key(|x| (x.1.start, goes(x.0, x.1))) {
                    let d = by(*tr, last);
                    // held where it is by (b): it spans an edit point or begins inside the time that is closed
                    let held = |tr: Tr, c: &Clip| !own.contains(&tr) && (spans(c) || by(tr, c).0 == 0 || !self.follows(tr));
                    // a part that ends before the last one begins to move stays where it is, and so does what is in sync with it
                    let whole = part.iter().all(|(tr, c)| by(*tr, c) == d || held(*tr, c) && c.end() > last.start);
                    let moves = part.iter().any(|(tr, c)| (own.contains(tr) || self.follows(*tr)) && by(*tr, c) == d);
                    for (tr, c) in &part {
                        // (what its track does, as far as that follows)
                        let does = |tr: Tr, c: &Clip| if goes(tr, c) { by(tr, c) } else { Time::ZERO };
                        let apart = |(u, x): &(Tr, &ClipRef)| does(*u, x) != does(*tr, c) && x.start < c.end() && c.start < x.end();
                        if moves && !own.contains(tr) && (whole || d.0 != 0 && by(*tr, c) == d) {
                            out.insert(c.id, d);
                        } else if !(own.contains(tr) && goes(*tr, c)) && (spans(c) || held(*tr, c)) && part.iter().any(apart) {
                            left.push(*tr);
                        }
                    }
                }
                if n < group.len() {
                    (k, end) = (n, group[n].1);
                }
            }
        }
        (out, left)
    }
    /// Captions of these tracks go with what they lie over of their group (G-97 h), the sound first: (track, index, how far). `goes`: what clips of pictures and
    /// sounds do. Those that are linked to captions alone are none of them.
    fn told(&self, on: &[Tr], goes: &dyn Fn(Tr, usize, &Clip) -> Time) -> Vec<(Tr, usize, Time)> {
        let captions = || on.iter().flat_map(|tr| self.t(*tr).clips.iter().enumerate().filter(|(_, c)| c.link != 0).map(move |(i, c)| (*tr, i, c)));
        let mut of: HashMap<Id, Vec<(Tr, usize, &ClipRef)>> = captions().map(|x| (x.2.link, vec![])).collect();
        if of.is_empty() {
            return vec![];
        }
        for tr in self.all().into_iter().filter(|tr| tr.0 != TrackKind::Subtitle) {
            for (i, c) in self.t(tr).clips.iter().enumerate() {
                if let Some(v) = of.get_mut(&c.link) {
                    v.push((tr, i, c))
                }
            }
        }
        let place = |(tr, i, c): (Tr, usize, &ClipRef)| {
            let over = |x: &Clip| x.end().min(c.end()) - x.start.max(c.start);
            let (on, k, x) = of[&c.link].iter().max_by_key(|(on, _, x)| (over(x), on.0 == TrackKind::Audio))?;
            // (one that lies over none of them goes as its track does, if that follows)
            (over(x).0 > 0 || !self.follows(tr)).then(|| (tr, i, goes(*on, *k, x)))
        };
        captions().filter_map(place).collect()
    }
    /// The links that pictures and sounds have.
    fn links_of_clips(&self) -> HashSet<Id> {
        self.all().into_iter().filter(|tr| tr.0 != TrackKind::Subtitle).flat_map(|tr| self.t(tr).clips.iter().map(|c| c.link)).filter(|l| *l != 0).collect()
    }
    /// What moves on the tracks that are not the edit's own; names those that cannot follow.
    /// `order`: clips keep their order (time opens and closes); a move by insert carries some past others.
    pub(crate) fn followers(&mut self, own: &[Tr], points: &[Time], by: By, order: bool) -> Vec<(Tr, Moves)> {
        let f = self.following(own, points, by, order);
        for tr in f.named {
            let id = self.t(tr).id;
            self.report.stay(id);
        }
        for (id, end) in f.room {
            self.end_caption(id, end);
        }
        f.moves
    }
    /// The same, before anything is done.
    fn following(&self, own: &[Tr], points: &[Time], by: By, order: bool) -> Following {
        // Tracks that would follow and cannot. Who is linked to a clip on one of them is not pulled by it (Q-046), which may leave another
        // track without room: looked at again until no further track stays.
        let mut stays: Vec<Tr> = vec![];
        loop {
            let at = |tr: Tr, c: &Clip| if stays.contains(&tr) { Time::ZERO } else { by(tr, c) };
            let (mut pulled, left) = if self.links { self.pulled(own, points, &at) } else { Default::default() };
            let (mut out, mut named, mut more) = (vec![], left, vec![]);
            let mut room: Vec<(Id, Time)> = vec![];
            let mut words = false;
            for tr in self.all().into_iter().filter(|tr| !own.contains(tr)) {
                // (captions are the last: what they lie over has its place)
                if tr.0 == TrackKind::Subtitle && self.links && !words {
                    words = true;
                    let on: Vec<Tr> = self.open_tracks().into_iter().filter(|tr| tr.0 == TrackKind::Subtitle && !own.contains(tr)).collect();
                    let goes = |on: Tr, i: usize, x: &Clip| if own.contains(&on) { at(on, x) } else { gone(&out, on, i) };
                    for (tr, i, d) in self.told(&on, &goes) {
                        let c = self.c(tr, i);
                        if d != (if self.follows(tr) { at(tr, c) } else { Time::ZERO }) {
                            pulled.insert(c.id, d);
                        }
                    }
                }
                let follows = self.follows(tr);
                let clips = self.t(tr).clips.iter().enumerate();
                let alone = |c: &Clip| if follows { at(tr, c) } else { Time::ZERO };
                let moves = |f: &dyn Fn(&Clip) -> Time| -> Moves { clips.clone().map(|(i, c)| (i, f(c))).filter(|m| m.1.0 != 0).collect() };
                if stays.contains(&tr) {
                    // it stays as a whole, also what a partner would pull
                    named.push(tr);
                    continue;
                }
                let all = moves(&|c| pulled.get(&c.id).copied().unwrap_or_else(|| alone(c)));
                if all.is_empty() {
                    continue;
                }
                let without = moves(&alone);
                let chosen = if self.t(tr).locked {
                    None
                } else if self.apart(tr, &all, order) {
                    Some(all.clone())
                } else if let Some((m, cut)) = self.captions_go(tr, &all, order) {
                    room.extend(cut);
                    Some(m)
                } else {
                    Some(without.clone()).filter(|m| !m.is_empty() && self.apart(tr, m, order))
                };
                if chosen.as_ref() != Some(&all) {
                    named.push(tr);
                }
                if chosen.is_none() && !without.is_empty() {
                    more.push(tr);
                }
                out.extend(chosen.map(|m| (tr, m)));
            }
            if more.is_empty() {
                return Following { moves: out, named, room };
            }
            stays.extend(more);
        }
    }
    /// Captions that have no room as they are: some end earlier, or those that are linked go without the others of their track. What moves, and which end where.
    fn captions_go(&self, tr: Tr, all: &Moves, order: bool) -> Option<(Moves, Vec<(Id, Time)>)> {
        if tr.0 != TrackKind::Subtitle || !self.links || all.iter().all(|m| self.c(tr, m.0).link == 0) {
            return None;
        }
        let of_clips = self.links_of_clips();
        if let Some(cut) = self.room_for_captions(tr, all, order, &of_clips) {
            return Some((all.clone(), cut));
        }
        let told: Moves = all.iter().filter(|m| of_clips.contains(&self.c(tr, m.0).link)).copied().collect();
        if told.is_empty() {
            return None;
        }
        if self.apart(tr, &told, order) {
            return Some((told, vec![]));
        }
        self.room_for_captions(tr, &told, order, &of_clips).map(|cut| (told, cut))
    }
    /// Captions go where their clips go (G-97 h): one that stays and reaches into the place of one behind it, which goes with its clip, ends there. None
    /// where nothing would be left of it. Returns the captions that end earlier, and where.
    fn room_for_captions(&self, tr: Tr, moves: &Moves, order: bool, of_clips: &HashSet<Id>) -> Option<Vec<(Id, Time)>> {
        let clips = &self.t(tr).clips;
        let mut by = vec![Time::ZERO; clips.len()];
        moves.iter().for_each(|(i, d)| by[*i] = *d);
        let mut at: Vec<(Time, usize)> = clips.iter().zip(&by).enumerate().map(|(i, (c, d))| (c.start + *d, i)).collect();
        if !order {
            at.sort()
        }
        let mut out = vec![];
        for w in at.windows(2) {
            let ((a, i), (b, k)) = (w[0], w[1]);
            if a + clips[i].dur > b {
                // (what is linked to nothing is no reason to end one)
                if by[i].0 != 0 || by[k].0 == 0 || !of_clips.contains(&clips[k].link) || b - a < self.fd() {
                    return None;
                }
                out.push((clips[i].id, b));
            }
        }
        (at.first().is_none_or(|x| x.0.0 >= 0)).then_some(out)
    }
    /// Captions that were put over each other: of two the one ends and the other begins where the least of both goes that lies over their clips; where nothing would be
    /// left of one the shorter of them goes to a track beside it.
    pub(super) fn part_captions(&mut self, tr: Tr) -> Result<()> {
        let fd = self.fd();
        let mut c: Vec<ClipRef> = std::mem::take(&mut self.tm(tr).clips);
        for x in c.iter_mut().filter(|x| x.start.0 < 0) {
            // (one that begins before the timeline does)
            let src = self.src(tr, x);
            let x = Arc::make_mut(x);
            if x.end() >= fd { trim_head(x, -x.start, &src) } else { x.start = Time::ZERO }
        }
        c.sort_by_key(|c| c.start);
        let mut clips: HashMap<Id, Vec<(Time, Time)>> = c.iter().filter(|c| c.link != 0).map(|c| (c.link, vec![])).collect();
        self.tm(tr).clips = c;
        for x in self.all().into_iter().filter(|t| t.0 != TrackKind::Subtitle).flat_map(|t| &self.t(t).clips) {
            if let Some(v) = clips.get_mut(&x.link) {
                v.push((x.start, x.end()))
            }
        }
        // how much of a stretch of a caption lies over its clip; what is linked to nothing counts whole
        let over = |c: &Clip, a: Time, b: Time| match clips.get(&c.link).filter(|v| !v.is_empty()) {
            _ if a >= b => Time::ZERO,
            Some(v) => v.iter().fold(Time::ZERO, |m, x| m.max(x.1.min(b) - x.0.max(a))),
            None => b - a,
        };
        let mut i = 1;
        while i < self.t(tr).clips.len() {
            let (p, q) = (self.t(tr).clips[i - 1].clone(), self.t(tr).clips[i].clone());
            if p.end() <= q.start {
                i += 1;
                continue;
            }
            // where one ends and the other begins; the second way round where that one lies inside of the first
            let edges = |c: &Clip| clips.get(&c.link).into_iter().flatten().flat_map(|x| [x.0, x.1]).collect::<Vec<_>>();
            let mut best: Option<((Time, Time), bool, Time)> = None;
            for (x, y, turned) in [(&p, &q, false), (&q, &p, true)] {
                let (lo, hi) = (y.start.max(x.start + fd), x.end().min(y.end() - fd));
                let places = edges(x).into_iter().chain(edges(y)).map(|t| self.snap(t)).chain([lo, hi]).filter(|t| *t >= lo && *t <= hi);
                for t in places {
                    let lost = over(x, t, x.end()) + over(y, y.start, t);
                    let all = (x.end() - t).max(Time::ZERO) + (t - y.start).max(Time::ZERO);
                    if best.is_none_or(|b| (lost, all) < b.0) {
                        best = Some(((lost, all), turned, t))
                    }
                }
            }
            if let Some((_, turned, t)) = best {
                let (first, second) = if turned { (&q, &p) } else { (&p, &q) };
                for (c, head) in [(first, false), (second, true)] {
                    let (_, k) = self.find(c.id)?;
                    let src = self.src(tr, c);
                    if head && t > c.start {
                        trim_head(self.cm(tr, k), t - c.start, &src);
                        self.report.shorten(c.id)
                    } else if !head && t < c.end() {
                        trim_tail(self.cm(tr, k), t - c.end(), &src);
                        self.report.shorten(c.id)
                    }
                }
            } else {
                let k = if p.dur <= q.dur { i - 1 } else { i };
                let c = self.tm(tr).clips.remove(k);
                let to = self.free_track(TrackKind::Subtitle, 0, c.start, c.end(), &[tr])?;
                self.put_ref(to, c);
            }
            self.tm(tr).clips.sort_by_key(|c| c.start);
            i = i.max(2) - 1
        }
        Ok(())
    }
    pub(super) fn end_caption(&mut self, id: Id, end: Time) {
        let Ok((tr, i)) = self.find(id) else { return };
        let (src, d) = (self.src(tr, self.c(tr, i)), end - self.c(tr, i).end());
        trim_tail(self.cm(tr, i), d, &src);
        self.report.shorten(id);
    }
    /// What an edit closes out of these edges, for the captions linked to their clips: where the sound of a clip closes, else its picture.
    pub(super) fn closed_at(&self, edges: &[Edge], g: Time) -> Vec<Closed> {
        let mut out: Vec<(bool, Closed)> = vec![];
        for (tr, i, head) in edges.iter().filter(|x| x.0.0 != TrackKind::Subtitle) {
            let c = self.c(*tr, *i);
            if c.link == 0 || !self.links {
                continue;
            }
            let (a, b) = if *head { (c.start, c.start + g) } else { (c.end() - g, c.end()) };
            let sound = tr.0 == TrackKind::Audio;
            match out.iter_mut().find(|x| x.1.0 == c.link) {
                Some(x) if sound == x.0 => x.1 = (c.link, if *head { x.1.1.min(a) } else { x.1.1.max(a) }, if *head { x.1.2.min(b) } else { x.1.2.max(b) }),
                Some(x) if sound => *x = (sound, (c.link, a, b)),
                Some(_) => {}
                None => out.push((sound, (c.link, a, b))),
            }
        }
        out.into_iter().map(|x| x.1).collect()
    }
    /// Captions belong to the edit of their clip (G-97 h): what is linked loses what it says in time that closes, unless a picture or a sound that it belongs to still is
    /// there. `closed`: the time that goes of the clips that are edited, whose captions go too where they say nothing else; `ranges`: the time that closes for all
    /// others, whose clips go along with the ripple (`steps`). Times are as before it. Not on `besides` (tracks that are cut themselves), nor those of the link `but`.
    pub(super) fn close_captions(&mut self, closed: &[Closed], ranges: &[(Time, Time)], steps: &[Step], besides: &[Tr], but: Id) -> Result<()> {
        if !self.links {
            return Ok(());
        }
        let on: Vec<Tr> = self.all().into_iter().filter(|tr| tr.0 == TrackKind::Subtitle && !besides.contains(tr)).collect();
        let mut hit: Vec<(Tr, Id, Id)> = vec![];
        for tr in &on {
            let over = |c: &Clip, a: Time, b: Time| c.start < b && a < c.end();
            let one = |c: &Clip| closed.iter().any(|x| x.0 == c.link && over(c, x.1, x.2)) || ranges.iter().any(|x| over(c, x.0, x.1));
            hit.extend(self.t(*tr).clips.iter().filter(|c| c.link != 0 && c.link != but && one(c)).map(|c| (*tr, c.id, c.link)));
        }
        // (nothing is looked for where no caption lies)
        let mut there: HashMap<Id, Vec<(Time, Time)>> = hit.iter().map(|x| (x.2, vec![])).collect();
        if hit.is_empty() {
            return Ok(());
        }
        // (and whether the time closes for it: it moves, or it lies in front on a track that goes along)
        let own = Self::own_of(steps);
        let (others, mine) = (Table::new(steps, None, false), self.where_own_go(&own, steps));
        let points: Vec<Time> = steps.iter().map(|s| s.at).collect();
        let by = |tr: Tr, c: &Clip| mine.iter().find(|x| x.0 == tr).map_or(&others, |x| &x.2).at(began(&self.stood, c));
        let moves: Vec<(Tr, Moves)> = self.following(&own, &points, &by, true).moves.into_iter().chain(mine.iter().map(|x| (x.0, x.1.clone()))).collect();
        let mut along: HashMap<Id, Vec<(Tr, bool, bool)>> = HashMap::default();
        for tr in self.all().into_iter().filter(|tr| tr.0 != TrackKind::Subtitle) {
            let t = self.t(tr);
            let stays = || t.clips.iter().enumerate().any(|(i, c)| by(tr, c).0 != 0 && gone(&moves, tr, i).0 == 0);
            let goes = own.contains(&tr) || self.follows(tr) && !t.locked && !stays();
            for (i, c) in t.clips.iter().enumerate() {
                if let Some(v) = there.get_mut(&c.link) {
                    v.push((c.start, c.end()));
                    let moves = gone(&moves, tr, i).0 != 0;
                    along.entry(c.link).or_default().push((tr, goes || moves, moves));
                }
            }
        }
        for (tr, id, link) in hit {
            let (_, i) = self.find(id)?;
            let (from, to) = (self.c(tr, i).start, self.c(tr, i).end());
            let there = &there[&link];
            let mine: Vec<(Time, Time)> = closed.iter().filter(|x| x.0 == link).map(|x| (x.1, x.2)).collect();
            let over = |x: &(Time, Time)| x.1.min(to) - x.0.max(from);
            // (of several clips it belongs to those that it lies over: where another one than these is edited it stays with them)
            let edited = mine.iter().any(|x| over(x).0 > 0) || !mine.is_empty() && there.iter().all(|x| over(x).0 <= 0);
            let mine = if edited { mine } else { vec![] };
            // (a locked track stays as it is, and is no reason to stop where its clip is not edited: G-97 e)
            if self.t(tr).locked && !edited {
                continue;
            }
            // (linked to captions alone it belongs to no clip; where its clip stays no time closes for it)
            let of = there.iter().zip(along.get(&link).into_iter().flatten()).max_by_key(|(x, (tr, ..))| (over(x), tr.0 == TrackKind::Audio));
            let follows = self.follows(tr);
            if !edited && of.is_none_or(|(x, (_, goes, moves))| if over(x).0 > 0 || follows { !goes } else { !moves }) {
                continue;
            }
            let goes = |r: &(Time, Time)| !there.iter().any(|x| x.0 < r.1 && r.0 < x.1);
            let times: Vec<(Time, Time)> = mine.into_iter().chain(ranges.iter().copied()).filter(|r| r.0 < to && from < r.1).filter_map(|r| self.inside(r.0, r.1)).filter(goes).collect();
            // what is left of it
            let mut parts = vec![(from, to)];
            for (a, b) in &times {
                parts = parts.into_iter().flat_map(|(x, y)| [(x, y.min(*a)), (x.max(*b), y)]).filter(|r| r.0 < r.1).collect();
            }
            if parts == [(from, to)] {
                continue;
            }
            // most of it lies here; the rest stands before and behind that
            let over = |r: &(Time, Time)| there.iter().fold(Time::ZERO, |sum, x| sum.max(x.1.min(r.1) - x.0.max(r.0)));
            // (one that lies over none of its clips goes as its track does: by where it begins)
            let first = self.follows(tr) && parts.iter().all(|r| over(r).0 <= 0);
            let most = |r: &(Time, Time)| if first { -r.0 } else { r.1 - r.0 };
            let main = parts.iter().copied().enumerate().max_by_key(|(_, r)| (over(r), most(r))).filter(|(_, r)| !edited || over(r).0 > 0);
            let Some((k, (x, y))) = main else {
                // (what is told of no part that goes stays: only its own clip takes a caption along)
                if edited {
                    self.unlocked(tr)?;
                    self.tm(tr).clips.remove(i);
                    self.note_thinned(link);
                    self.report.gone.push(id);
                }
                continue;
            };
            let long = |r: &[(Time, Time)]| r.iter().fold(Time::ZERO, |sum, r| sum + (r.1 - r.0));
            let (x, y, at) = (x - long(&parts[..k]), y + long(&parts[k + 1..]), x + (y - x) / 2);
            self.unlocked(tr)?;
            let src = self.src(tr, self.c(tr, i));
            let was = self.c(tr, i).clone();
            trim_tail(self.cm(tr, i), y - to, &src);
            trim_head(self.cm(tr, i), x - from, &src);
            // its words as they are said now: those of the parts beside it come as much nearer
            let place = |t: Time| {
                let n = parts.iter().position(|p| t < p.1).unwrap_or(parts.len() - 1);
                let gap = |r: std::ops::Range<usize>| r.fold(Time::ZERO, |sum, j| sum + parts[j + 1].0 - parts[j].1);
                let t = t.clamp(parts[n].0, parts[n].1);
                if n > k { t - gap(k..n) } else { t + gap(n..k) }
            };
            words_at(self.cm(tr, i), &was, place);
            self.over.insert(id, at);
            self.report.shorten(id);
        }
        Ok(())
    }
    /// How an edited track moves by these steps when it has the room for all of them (`where_own_go`).
    pub(crate) fn own_table(&self, tr: Tr, steps: &[Step]) -> Table {
        Table::new(steps, Some(tr), !self.follows(tr))
    }
    /// What moves on the edited tracks, and how far what begins at a time does: with everything that happens, else (named) only with their own part of it.
    pub(crate) fn where_own_go(&self, tracks: &[Tr], steps: &[Step]) -> Vec<OwnMoves> {
        let moves = |tr: Tr, t: &Table| -> Moves { self.t(tr).clips.iter().enumerate().map(|(i, c)| (i, t.at(began(&self.stood, c)))).filter(|m| m.1.0 != 0).collect() };
        let of = |tr: &Tr| {
            let mine = Table::new(steps, Some(*tr), true);
            let alone = moves(*tr, &mine);
            if !self.follows(*tr) {
                return OwnMoves(*tr, alone, mine, false);
            }
            let table = Table::new(steps, Some(*tr), false);
            let all = moves(*tr, &table);
            if all == alone || self.apart(*tr, &all, true) { OwnMoves(*tr, all, table, false) } else { OwnMoves(*tr, alone, mine, true) }
        };
        tracks.iter().map(of).collect()
    }
    /// The same when they go: those that have no room for everything are named.
    fn told_of_own(&mut self, mine: Vec<OwnMoves>) -> Vec<(Tr, Moves)> {
        for x in mine.iter().filter(|x| x.3) {
            let id = self.t(x.0).id;
            self.report.stay(id)
        }
        mine.into_iter().map(|x| (x.0, x.1)).collect()
    }
    pub(crate) fn shift_clips(&mut self, moves: Vec<(Tr, Moves)>) -> Result<()> {
        self.check_locked_partners(moves.iter().flat_map(|(tr, m)| m.iter().map(|m| (*tr, m.0))))?;
        super::gapless::rippled();
        for (tr, m) in moves {
            let Some(last) = m.last() else { continue };
            let moved = RippleMoved { track: self.t(tr).id, by: last.1, clips: m.len() };
            self.report.add(moved);
            let t = Arc::make_mut(&mut self.s.list_mut(tr.0)[tr.1]);
            self.went.along.push((t.id, m.iter().map(|(i, d)| (t.clips[*i].id, *d)).collect()));
            m.into_iter().for_each(|(i, d)| Arc::make_mut(&mut t.clips[i]).start += d);
            if !t.clips.is_sorted_by_key(|c| c.start) {
                t.clips.sort_by_key(|c| c.start);
            }
        }
        Ok(())
    }
    pub(crate) fn own_of(steps: &[Step]) -> Vec<Tr> {
        let mut own: Vec<Tr> = steps.iter().flat_map(|s| s.own.iter().map(|o| o.0)).collect();
        own.sort_by_key(|t| (t.0 as u8, t.1));
        own.dedup();
        own
    }
    /// Moves everything by the steps (times before the edit, in order).
    pub(crate) fn ripple(&mut self, steps: &[Step]) -> Result<()> {
        if let RippleTracks::Only(ids) = &self.ripple {
            ids.iter().try_for_each(|id| self.track(*id).map(drop))?;
        }
        let layers = self.s.audio.iter().any(|t| t.feed.layer_of != 0);
        let with;
        let steps = if layers {
            with = self.with_layers(steps);
            &with[..]
        } else {
            steps
        };
        let own = Self::own_of(steps);
        let points: Vec<Time> = steps.iter().map(|s| s.at).collect();
        let (others, mine) = (Table::new(steps, None, false), self.where_own_go(&own, steps));
        let stood = self.stood.clone();
        let by = |tr: Tr, c: &Clip| mine.iter().find(|x| x.0 == tr).map_or(&others, |x| &x.2).at(began(&stood, c));
        let mut moves = self.followers(&own, &points, &by, true);
        self.opens(&own, &moves, &by, others.at(FAR));
        mine.iter().for_each(|x| self.went.opened.push((self.s.list(x.0.0)[x.0.1].id, x.2.at(FAR))));
        // captions of the edited tracks go with their clips too, where there is room
        let on: Vec<Tr> = own.iter().filter(|tr| tr.0 == TrackKind::Subtitle && self.links && own.iter().any(|o| o.0 != TrackKind::Subtitle)).copied().collect();
        let goes = |on: Tr, i: usize, _: &Clip| gone(&moves, on, i) + mine.iter().find(|x| x.0 == on).and_then(|x| x.1.binary_search_by_key(&i, |m| m.0).ok().map(|k| x.1[k].1)).unwrap_or_default();
        let told = self.told(&on, &goes);
        let mut mine = self.told_of_own(mine);
        for (tr, m) in mine.iter_mut().filter(|x| on.contains(&x.0)) {
            let mut with: std::collections::BTreeMap<usize, Time> = m.iter().copied().collect();
            told.iter().filter(|x| x.0 == *tr).for_each(|(_, i, d)| _ = with.insert(*i, *d));
            let with: Moves = with.into_iter().filter(|m| m.1.0 != 0).collect();
            // (what opens there is for what comes)
            let opens: Vec<(Time, Time)> = steps.iter().filter(|s| s.d.0 > 0).flat_map(|s| s.own.iter().filter(|o| o.0 == *tr).map(|o| (o.1, o.1 + s.d))).collect();
            let free = || self.t(*tr).clips.iter().enumerate().all(|(i, c)| {
                let (a, b) = { let d = with.binary_search_by_key(&i, |m| m.0).map_or(Time::ZERO, |k| with[k].1); (c.start + d, c.end() + d) };
                opens.iter().all(|o| b <= o.0 || a >= o.1)
            });
            if with == *m {
                continue;
            }
            if free() && self.apart(*tr, &with, true) {
                *m = with
            } else {
                // (they are not where what they say is)
                let id = self.t(*tr).id;
                self.report.stay(id)
            }
        }
        moves.extend(mine);
        if layers {
            self.name_layers(&moves)
        }
        self.shift_clips(moves)
    }
    /// The same for some tracks alone.
    pub(crate) fn ripple_on(&mut self, tracks: &[Tr], steps: &[Step]) -> Result<()> {
        let mine = self.where_own_go(tracks, steps);
        mine.iter().for_each(|x| self.went.opened.push((self.s.list(x.0.0)[x.0.1].id, x.2.at(FAR))));
        let moves = self.told_of_own(mine);
        self.shift_clips(moves)
    }
    /// So much time was opened on every track that follows, besides the edit's own; one of which something should have moved (`by`) and nothing does stays.
    pub(super) fn opens(&mut self, own: &[Tr], moves: &[(Tr, Moves)], by: By, d: Time) {
        let goes = |tr: &Tr| !own.contains(tr) && self.follows(*tr) && !self.t(*tr).locked && (moves.iter().any(|m| m.0 == *tr) || self.t(*tr).clips.last().is_none_or(|c| by(*tr, c).0 == 0));
        let on: Vec<Id> = self.all().into_iter().filter(goes).map(|tr| self.t(tr).id).collect();
        self.went.opened.extend(on.into_iter().map(|t| (t, d)))
    }
    /// The own tracks of an insert at `t` (G-97 a, c): these, and where it falls into a clip those of its linked partners, which are cut there
    /// too. Where links are ignored they are not, and are named.
    pub(crate) fn insert_points(&mut self, tracks: &[Tr], t: Time) -> Vec<(Tr, Time)> {
        let mut own: Vec<(Tr, Time)> = vec![];
        for tr in tracks {
            if !own.contains(&(*tr, t)) {
                own.push((*tr, t))
            }
        }
        for tr in self.across(tracks, t) {
            if self.links {
                // (one on a locked track stops the edit)
                if !self.t(tr).locked {
                    own.push((tr, t))
                }
            } else {
                let id = self.t(tr).id;
                self.report.stay(id)
            }
        }
        own
    }
    /// The link of the clip that spans `t`.
    fn spanning(&self, tr: Tr, t: Time) -> Option<(usize, Id)> {
        self.t(tr).at(t).filter(|(_, c)| c.start < t && c.link != 0).map(|(i, c)| (i, c.link))
    }
    /// Tracks besides these on which a linked partner of what spans `t` on these spans it too.
    fn across(&self, tracks: &[Tr], t: Time) -> Vec<Tr> {
        let links: Vec<Id> = tracks.iter().filter_map(|tr| self.spanning(*tr, t)).map(|x| x.1).collect();
        self.all().into_iter().filter(|tr| !tracks.contains(tr) && self.spanning(*tr, t).is_some_and(|x| links.contains(&x.1))).collect()
    }
    /// The same for an insert at `t` after time has closed (`close`; `t` is a time before that): an insert falls into a partner too where that comes along
    /// with the clip. Where it stays (b, d) it does not lie there any more: its track is none of the edit's own. With what moves there when the time closes.
    pub(crate) fn insert_after(&mut self, tracks: &[Tr], t: Time, close: &[Step]) -> Vec<(Tr, Moves)> {
        let with: Vec<Tr> = if self.links { self.across(tracks, t).into_iter().filter(|tr| !self.t(*tr).locked).collect() } else { vec![] };
        if with.is_empty() {
            return vec![];
        }
        let mut own = Self::own_of(close);
        own.extend(tracks.iter().filter(|tr| !own.contains(tr)).copied().collect::<Vec<_>>());
        let points: Vec<Time> = close.iter().map(|s| s.at).collect();
        let others = Table::new(close, None, false);
        let mine = self.where_own_go(&own, close);
        let by = |tr: Tr, c: &Clip| mine.iter().find(|x| x.0 == tr).map_or(&others, |x| &x.2).at(c.start);
        let f = self.following(&own, &points, &by, true);
        let of = |link: Id| tracks.iter().filter_map(|tr| Some((*tr, self.spanning(*tr, t)?))).find(|x| x.1.1 == link).map_or(Time::ZERO, |(tr, (i, _))| by(tr, self.c(tr, i)));
        let comes = |tr: &Tr| self.spanning(*tr, t).is_some_and(|(i, link)| gone(&f.moves, *tr, i) == of(link));
        let out: Vec<(Tr, Moves)> = with.into_iter().filter(comes).map(|tr| (tr, f.moves.iter().find(|m| m.0 == tr).map_or(vec![], |m| m.1.clone()))).collect();
        // (what spans the time that closes is named, also where an insert falls into it)
        let named: Vec<Id> = out.iter().filter(|x| f.named.contains(&x.0)).map(|x| self.t(x.0).id).collect();
        named.into_iter().for_each(|t| self.report.stay(t));
        out
    }
    /// Opens d > 0 at `at`; the edit's own tracks from their points in `own`, where a clip that spans one is divided. Markers too.
    pub fn open_time(&mut self, at: Time, d: Time, own: &[(Tr, Time)]) -> Result<()> {
        let d = self.whole(d);
        self.check_locked_partners(
            own.iter().filter_map(|(tr, t)| self.t(*tr).at(*t).filter(|(_, c)| c.start < *t).map(|(i, _)| (*tr, i))),
        )?;
        for (tr, t) in own {
            self.split_track(*tr, *t);
        }
        self.relink();
        self.ripple(&[Step { at, d, own: own.to_vec() }])?;
        self.map_markers(|t| if t >= at { t + d } else { t });
        Ok(())
    }
    /// Removes [a, b) from the edit's own tracks and closes it up; markers inside collect at a.
    pub fn close_time(&mut self, a: Time, b: Time, edited: &[Tr]) -> Result<()> {
        self.close_ranges(&[(a, b, edited.to_vec())])
    }
    /// The same for several disjoint, sorted ranges, each with its own tracks.
    pub fn close_ranges(&mut self, ranges: &[(Time, Time, Vec<Tr>)]) -> Result<()> {
        self.close_ranges_of(ranges, &[])
    }
    /// The same; `links`: of clips that the edit took out of these ranges before.
    pub(crate) fn close_ranges_of(&mut self, ranges: &[(Time, Time, Vec<Tr>)], links: &[Id]) -> Result<()> {
        // what is cut counts like what moves (G-97 e); what is taken out as a whole leaves nothing behind that could be out of sync
        let cut: Vec<(Tr, usize)> = ranges
            .iter()
            .flat_map(|(a, b, own)| own.iter().map(move |tr| (*a, *b, *tr)))
            .flat_map(|(a, b, tr)| {
                let clips = self.t(tr).clips.iter().enumerate();
                let cut = move |c: &ClipRef| c.start < b && a < c.end() && (c.start < a || b < c.end());
                clips.filter(move |(_, c)| cut(c)).map(move |(i, _)| (tr, i)).collect::<Vec<_>>()
            })
            .collect();
        self.check_locked_partners(cut.into_iter())?;
        let (mut closed, mut times, mut besides): (Vec<Closed>, Vec<(Time, Time)>, Vec<Tr>) = Default::default();
        for (a, b, own) in ranges.iter().rev() {
            // (captions of what is cut there, by their links; a gap between captions is theirs alone)
            let shapes = own.iter().any(|tr| tr.0 != TrackKind::Subtitle);
            closed.extend(links.iter().filter(|_| shapes).map(|l| (*l, *a, *b)));
            for tr in own.iter().filter(|tr| tr.0 != TrackKind::Subtitle) {
                let t = self.t(*tr);
                for c in t.clips[t.lower_bound(*a)..].iter().take_while(|c| c.start < *b).filter(|c| c.link != 0) {
                    closed.push((c.link, c.start.max(*a), c.end().min(*b)))
                }
            }
            own.iter().for_each(|tr| self.carve(*tr, *a, *b));
            times.extend(shapes.then_some((*a, *b)));
            besides.extend(own.iter().filter(|tr| tr.0 == TrackKind::Subtitle));
        }
        let steps = self.closing(ranges);
        self.close_captions(&closed, &times, &steps, &besides, 0)?;
        self.relink();
        self.ripple(&steps)?;
        self.close_markers(&self.insides(ranges));
        Ok(())
    }
    pub(crate) fn close_markers(&mut self, ranges: &[(Time, Time, Vec<Tr>)]) {
        self.map_markers(|t| {
            let gone = ranges.iter().map(|(a, b, _)| if t >= *b { *b - *a } else { (t - *a).max(Time::ZERO) });
            t - gone.fold(Time::ZERO, |x, y| x + y)
        });
    }
    /// How much of d the edit's own tracks can all close in front of what follows their points.
    pub(crate) fn can_give(&self, own: &[(Tr, Time)], d: Time) -> Time {
        own.iter().fold(d, |d, (tr, at)| {
            let t = self.t(*tr);
            let i = t.clips.partition_point(|c| c.start < *at);
            let before = if i == 0 { Time::ZERO } else { t.clips[i - 1].end() };
            t.clips.get(i).map_or(d, |c| d.min(c.start - before))
        })
    }
    /// Closes [a, b), which the edit emptied on its own tracks; they move from points of their own.
    pub(crate) fn close_own(&mut self, a: Time, b: Time, own: &[(Tr, Time)]) -> Result<()> {
        let a = b + self.whole(a - b);
        if a == b {
            return Ok(());
        }
        self.ripple(&[Step { at: b, d: a - b, own: own.to_vec() }])?;
        self.map_markers(|t| if t >= b { t - (b - a) } else { t.min(a) });
        Ok(())
    }
    /// Time that can be closed after clips were taken out: per group of overlapping removals, where all its tracks are empty.
    pub fn closable(&self, mut gone: Vec<(Tr, Time, Time)>, also: &[Tr]) -> Vec<(Time, Time, Vec<Tr>)> {
        gone.sort_by_key(|g| g.1);
        let (mut out, mut k): (Vec<(Time, Time, Vec<Tr>)>, usize) = (vec![], 0);
        while k < gone.len() {
            let (a, mut b, mut tracks) = (gone[k].1, gone[k].2, also.to_vec());
            while k < gone.len() && (gone[k].1 < b || gone[k].1 == a) {
                b = b.max(gone[k].2);
                if !tracks.contains(&gone[k].0) {
                    tracks.push(gone[k].0);
                }
                k += 1;
            }
            for (x, y) in self.free_ranges(a, b, &tracks) {
                match out.last_mut() {
                    // sounds that meet between two frames leave one time
                    Some((_, end, of)) if *end == x && self.snap(x) != x && of.len() == tracks.len() && of.iter().all(|t| tracks.contains(t)) => {
                        *end = y
                    }
                    _ => out.push((x, y, tracks.clone())),
                }
            }
        }
        out
    }
    /// The whole frames of each range.
    pub(crate) fn insides(&self, ranges: &[(Time, Time, Vec<Tr>)]) -> Vec<(Time, Time, Vec<Tr>)> {
        ranges.iter().filter_map(|(a, b, own)| self.inside(*a, *b).map(|(a, b)| (a, b, own.clone()))).collect()
    }
    /// Closes the whole frames of each range. Ranges that touch are one closed time, whatever tracks they belong to: on tracks that are not
    /// the edit's own only what begins at or after its end moves.
    pub(crate) fn closing(&self, ranges: &[(Time, Time, Vec<Tr>)]) -> Vec<Step> {
        let mut end = Time::MAX;
        let mut next = Time::MAX;
        let mut steps: Vec<Step> = ranges
            .iter()
            .rev()
            .filter_map(|(a, b, own)| {
                if *b != next {
                    end = *b
                }
                next = *a;
                let (x, y) = self.inside(*a, *b)?;
                Some(Step { at: self.s.rate.snap_down(end), d: x - y, own: own.iter().map(|tr| (*tr, y)).collect() })
            })
            .collect();
        steps.reverse();
        steps
    }
}
