//! What two people did to one timeline of tracks . There everything has its time, and an edit does one of two things with the times of others: none, or it opens or closes time
//! at a place, and all that begins behind that goes along (`steps`). So of whatever lies elsewhere than it lay: either it went **along** with such steps, or a **hand** has put it there. What was opened
//! and closed is so for both. What a hand has put somewhere, or made, lies at a place of the film that it knew: it goes along with what the other one opened and closed before that place; what is linked
//! goes as one, and what lies over a shot that somebody took elsewhere goes with the shot.
use super::*;
use super::gapless::{Pair, fitted};
use crate::edit::gapless::base;
use crate::went;
use std::collections::{HashMap, HashSet};
mod steps;
use steps::{Did, MARKS, Spot, Step, in_order, main_of};

type Homes = BTreeMap<Id, (Id, ClipRef)>;
type Home = (Id, ClipRef);
/// What somebody has put somewhere: a new one, or one that a hand has moved.
struct Put {
    id: Id,
    side: Side,
    /// Where they have it, on which track, and what it is linked to.
    track: Id,
    at: Time,
    link: Id,
    /// How far from there it is because of something else.
    more: Time,
}
/// A timeline: its own members, its tracks, and clips wherever they are.
pub(super) fn sequence(b: &Sequence, o: &Sequence, t: &Sequence, name: &str, c: &mut Ctx) -> Sequence {
    let all = |s: &Sequence| -> Homes { s.tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, (t.id, c.clone())))).collect() };
    let (cb, co, ct) = (all(b), all(o), all(t));
    let join = Join::of([b, o, t], [&cb, &co, &ct], c);
    // markers: where they are is said below
    let bare = |s: &Sequence| Sequence { video: vec![], audio: vec![], subs: vec![], ..s.clone() };
    let (mut sb, so, mut st) = (bare(b), bare(o), bare(t));
    if !c.strange {
        for m in &o.markers {
            [&mut sb, &mut st].into_iter().flat_map(|s| &mut s.markers).filter(|x| x.id == m.id).for_each(|x| x.t = m.t)
        }
    }
    let mut s = one(Some(&Arc::new(sb)), Some(&Arc::new(so)), Some(&Arc::new(st)), name, c, &|_, _| {}).map_or_else(|| o.clone(), |x| (*x).clone());
    let at_time = |c: &ClipRef, t: Time| if c.start == t { c.clone() } else { Arc::new(Clip { start: t, ..(**c).clone() }) };
    let ids: BTreeSet<Id> = cb.keys().chain(co.keys()).chain(ct.keys()).copied().collect();
    let tracks: BTreeSet<Id> = [b, o, t].iter().flat_map(|s| s.tracks()).map(|t| t.id).collect();
    let mut homes: Homes = BTreeMap::new();
    let mut put: Vec<Put> = vec![];
    for id in ids {
        let (b, o, t) = (cb.get(&id), co.get(&id), ct.get(&id));
        let at = format!("clip:{id}");
        let puts = |h: &Home, side: Side, more: Time| Put { id, side, track: h.0, at: h.1.start, link: h.1.link, more };
        let home = match (b, o, t) {
            _ if c.strange => stranger(b, o, t, &at, c),
            (Some(b), Some(o), Some(t)) => {
                // (one has cut it, and what the other one did to its end is done to the end of its rest)
                let end = |side: Side, h: &Home| if join.ends.get(&id).is_some_and(|e| e.0 == side) { Arc::new(Clip { dur: b.1.dur, ..(*h.1).clone() }) } else { h.1.clone() };
                let there = |side: Side, h: &Home| (h.0, at_time(&end(side, h), o.1.start));
                let was = (b.0, at_time(&b.1, o.1.start));
                let Some((track, m)) = gapless::clip(id, Some(&was), Some(&there(Side::Ours, o)), Some(&there(Side::Theirs, t)), &tracks, c) else { continue };
                let start = match join.hands(id) {
                    [false, false] => {
                        let at = join.along(b, o, t);
                        // (both have trimmed its head: one of them holds)
                        let head = [(Side::Ours, o), (Side::Theirs, t)].map(|(side, n)| if n.1.key_origin == b.1.key_origin { Time::ZERO } else { join.head(side, b, n) });
                        if head.iter().all(|d| d.0 != 0) { at - head[usize::from(m.key_origin == o.1.key_origin)] } else { at }
                    }
                    [true, true] if join.adds => b.1.start + (o.1.start - b.1.start) + (t.1.start - b.1.start),
                    [x, y] => {
                        let alike = || o.0 == t.0 && join.spot(Side::Ours, o) == join.spot(Side::Theirs, t);
                        let side = match () {
                            _ if x != y => if x { Side::Ours } else { Side::Theirs },
                            _ if alike() => Side::Ours,
                            _ => c.add(&at, "start", MOVED),
                        };
                        let h = if side == Side::Ours { o } else { t };
                        put.push(puts(&(track, h.1.clone()), side, if x && y { Time::ZERO } else { join.head(other(side), b, if side == Side::Ours { t } else { o }) }));
                        h.1.start
                    }
                };
                Some((track, at_time(&m, start)))
            }
            (None, Some(x), None) => {
                put.push(puts(x, Side::Ours, Time::ZERO));
                Some((x.0, join.rest_of(Side::Ours, &x.1)))
            }
            (None, None, Some(x)) => {
                put.push(puts(x, Side::Theirs, Time::ZERO));
                Some((x.0, join.rest_of(Side::Theirs, &x.1)))
            }
            (Some(b), x, y) => {
                let Some(h) = x.or(y) else { continue };
                let side = if x.is_some() { Side::Ours } else { Side::Theirs };
                // (deleted by one, and by the other only moved along with the rest)
                if b.0 == h.0 && (b.1 == h.1 || *b.1 == Clip { start: b.1.start, ..(*h.1).clone() } && !join.did(side).0.by_hand(b, h)) {
                    continue;
                }
                if c.add(&at, "", gone_text(c, true, x.is_some(), y.is_some())) != side {
                    continue;
                }
                put.push(puts(h, side, Time::ZERO));
                Some(h.clone())
            }
            (None, x, y) if x == y => x.cloned(),
            (None, x, y) => match c.add(&at, "", gone_text(c, false, true, true)) {
                Side::Ours => x.cloned(),
                Side::Theirs => y.cloned(),
            },
        };
        if let Some(h) = home {
            homes.insert(id, h);
        }
    }
    let mut placed = HashMap::new();
    if !c.strange {
        placed = join.place(&mut homes, put, c);
        join.marks(&mut s, &homes, &placed, name, c)
    }
    let mut clips: BTreeMap<Id, Vec<ClipRef>> = BTreeMap::new();
    for (track, x) in homes.into_values() {
        clips.entry(track).or_default().push(x)
    }
    let mut apart = |tr: TrackRef, l: Vec<ClipRef>, c: &mut Ctx, out: &mut Vec<TrackRef>| apart(tr, l, &co, c, out);
    s.video = lay("video", [&b.video, &o.video, &t.video], &mut clips, name, c, &mut apart, None);
    s.audio = lay("audio", [&b.audio, &o.audio, &t.audio], &mut clips, name, c, &mut apart, None);
    s.subs = lay("subs", [&b.subs, &o.subs, &t.subs], &mut clips, name, c, &mut apart, None);
    if c.strange { went::put_by_hand(o, &mut s) } else { join.went(&mut s, &placed) }
    s
}
const MOVED: &str = "was moved to another place meanwhile";
/// A clip that something wrote which does not share the film: what it changed or took away is asked.
fn stranger(b: Option<&Home>, o: Option<&Home>, t: Option<&Home>, at: &str, c: &mut Ctx) -> Option<Home> {
    let same = |x: Option<&Home>, y: Option<&Home>| match (x, y) {
        (None, None) => true,
        (Some(x), Some(y)) => x.0 == y.0 && (Arc::ptr_eq(&x.1, &y.1) || x.1 == y.1),
        _ => false,
    };
    if same(o, t) || same(o, b) && b.is_none() {
        return t.cloned();
    }
    if same(t, b) {
        return o.cloned();
    }
    let (Some(b), Some(o), Some(t)) = (b, o, t) else {
        return match c.add(at, "", gone_text(c, b.is_some(), o.is_some(), t.is_some())) {
            Side::Ours => o.cloned(),
            Side::Theirs => t.cloned(),
        };
    };
    let track = if t.0 == b.0 || t.0 == o.0 {
        o.0
    } else {
        match c.add(at, "track", "was moved to another track meanwhile") {
            Side::Ours => o.0,
            Side::Theirs => t.0,
        }
    };
    let mut m = one(Some(&b.1), Some(&o.1), Some(&t.1), at, c, &|_, _| {}).unwrap_or(o.1.clone());
    thawed(&o.1, &t.1, &mut m);
    Some((track, m))
}
/// Something was done inside of a clip that the other one has taken elsewhere: the step, who made it, and where the clip ends there.
struct Elsewhere {
    step: Step,
    by: Side,
    to: Time,
    /// Nothing was behind it where it was done.
    end: bool,
}
/// The two of them.
struct Join<'a> {
    b: &'a Sequence,
    /// Clips of all three.
    homes: [&'a Homes; 3],
    o: Did<'a>,
    t: Did<'a>,
    /// What a hand has moved: of ours, of theirs.
    hand: HashMap<Id, [bool; 2]>,
    /// What both did, on each track.
    both: HashMap<Id, Vec<Step>>,
    elsewhere: Vec<Elsewhere>,
    /// Clips that one has cut, of which the other one has changed the end: who did that, the last part, and how much longer it is.
    ends: HashMap<Id, (Side, Id, Time)>,
    main: Id,
    undo: bool,
    /// Two moves of one clip add up: one's own step is taken back.
    adds: bool,
    whose: Option<&'a dyn Fn(Id) -> Option<Origin>>,
}
fn index(s: Side) -> usize {
    usize::from(s == Side::Theirs)
}
fn other(s: Side) -> Side {
    if s == Side::Ours { Side::Theirs } else { Side::Ours }
}
impl<'a> Join<'a> {
    fn of([b, o, t]: [&'a Sequence; 3], homes: [&'a Homes; 3], c: &Ctx<'a>) -> Join<'a> {
        let (mut eo, mut et) = (Did::of(b, o, c.others), Did::of(b, t, c.others));
        // (undo in a film with others takes back one's own step: in doubt nothing of theirs goes along. At the end of the film nothing tells whether time was closed or only something taken away, and what they have put behind it is theirs to place)
        if c.others {
            eo.end.clear();
            et.end.clear()
        }
        let mut hand: HashMap<Id, [bool; 2]> = HashMap::new();
        for (id, w) in homes[0] {
            let x = [(&eo, homes[1]), (&et, homes[2])].map(|(d, l)| l.get(id).is_some_and(|n| d.by_hand(w, n)));
            if x[0] || x[1] {
                hand.insert(*id, x);
            }
        }
        let tracks = b.tracks().map(|t| t.id).chain([MARKS]);
        let both = tracks.map(|k| (k, eo.sure(k).iter().filter(|s| et.sure(k).iter().any(|z| z.is(s))).cloned().collect::<Vec<_>>())).filter(|x: &(Id, Vec<Step>)| !x.1.is_empty()).collect();
        let mut j = Join { b, homes, o: eo, t: et, hand, both, elsewhere: vec![], ends: HashMap::new(), main: main_of(b), undo: c.decide.is_none(), adds: c.decide.is_none() && !c.others, whose: c.whose };
        // (what went with the shot that it lay over was not moved by itself, where the other one has moved it)
        let met: Vec<Id> = j.hand.iter().filter(|x| *x.1 == [true, true]).map(|x| *x.0).collect();
        for id in met {
            let with = [Side::Ours, Side::Theirs].map(|s| j.carried(s, id));
            if with[0] != with[1] {
                j.hand.insert(id, [!with[0], !with[1]]);
            }
        }
        for by in [Side::Ours, Side::Theirs] {
            let (l, ends) = (j.elsewhere(by), j.cut(by));
            j.elsewhere.extend(l);
            j.ends.extend(ends)
        }
        j
    }
    /// What one has done inside of clips that the other one has taken elsewhere.
    fn elsewhere(&self, by: Side) -> Vec<Elsewhere> {
        let (did, its) = self.did(by);
        let mut l: Vec<Elsewhere> = vec![];
        let there = self.b.tracks().flat_map(|t| did.sure(t.id)).map(|s| (s, false));
        for (s, end) in there.chain(did.end.iter().map(|s| (s, true))).filter(|s| s.0.in_clip != 0) {
            if !l.iter().any(|x| x.step == *s) && let Some(to) = self.taken(other(by), s.in_clip) {
                l.push(Elsewhere { step: s.clone(), by, to, end })
            }
        }
        // (where it was put into the film: the time that was opened for it is as long as it is now)
        let [b, n, t] = [self.homes[0], self.homes[1 + index(by)], self.homes[1 + index(other(by))]];
        for (id, b) in b.iter().filter(|x| self.hand.contains_key(x.0)) {
            let (Some(to), Some(n)) = (self.taken(other(by), *id), n.get(id)) else { continue };
            let more = l.iter().filter(|x| x.step.in_clip == *id).fold(n.1.dur - b.1.dur, |t, x| t - x.step.by);
            let shorter = more.0 < 0 && !did.parts.values().any(|w| w.0 == *id);
            if more.0 != 0 && t.get(id).is_some_and(|h| h.0 == self.main) && (b.0 != self.main || shorter) && its.put_in(*id) {
                l.push(Elsewhere { step: Step::at_last(more, *id), by, to, end: true })
            }
        }
        l
    }
    /// Clips that one has cut, and of which the other one has changed the end: what that did is done to the end of the last part.
    fn cut(&self, by: Side) -> Vec<(Id, (Side, Id, Time))> {
        let [b, n, t] = [self.homes[0], self.homes[1 + index(by)], self.homes[1 + index(other(by))]];
        let plain = |c: &Clip| !c.reverse && !c.freeze && c.remap.is_empty();
        let of = |(x, w): (&Id, &(Id, bool))| {
            let (x, b, t) = (n.get(x)?, b.get(&w.0)?, t.get(&w.0).filter(|_| w.1 && n.contains_key(&w.0))?);
            let more = t.1.dur - b.1.dur;
            // (a picture that stands is none of its parts, however long)
            let last = plain(&x.1) && x.1.key_origin + x.1.dur == b.1.key_origin + b.1.dur;
            let end = more.0 != 0 && x.1.dur + more > Time::ZERO && (t.1.speed, t.1.key_origin) == (b.1.speed, b.1.key_origin) && plain(&b.1) && plain(&t.1);
            (last && end).then_some((w.0, (other(by), x.1.id, more)))
        };
        self.did(by).0.parts.iter().filter_map(of).collect()
    }
    /// What one of them did, and what the other one.
    fn did(&self, side: Side) -> (&Did<'a>, &Did<'a>) {
        if side == Side::Ours { (&self.o, &self.t) } else { (&self.t, &self.o) }
    }
    fn hands(&self, id: Id) -> [bool; 2] {
        self.hand.get(&id).copied().unwrap_or_default()
    }
    /// A clip that one of them has taken elsewhere, and the other one not: where it ends there.
    fn taken(&self, side: Side, id: Id) -> Option<Time> {
        let h = self.hands(id);
        (h[index(side)] && !h[index(other(side))]).then(|| self.homes[1 + index(side)].get(&id).map(|h| h.1.end()))?
    }
    /// The picture that something of a film lies over: that of the film, else the lowest one that is none of its own.
    fn under(&self, s: &Sequence, track: Id, (id, link): (Id, Id), at: Time) -> Option<(Id, Id)> {
        let own = |x: &ClipRef| x.id == id || link != 0 && x.link == link;
        let below = || s.video.iter().take_while(|t| t.id != track);
        let of = |t: &TrackRef| t.at(at).filter(|x| !own(x.1)).map(|x| (t.id, x.1.id));
        below().find(|t| t.id == self.main).and_then(of).or_else(|| below().find_map(of))
    }
    /// It went with the shot that it lay over, which that one took elsewhere.
    fn carried(&self, side: Side, id: Id) -> bool {
        let (Some(b), l) = (self.homes[0].get(&id), self.homes[1 + index(side)]) else { return false };
        let Some((_, w)) = self.under(self.b, b.0, (id, b.1.link), b.1.start) else { return false };
        let far = |id: Id| l.get(&id).zip(self.homes[0].get(&id)).map(|(n, b)| n.1.start - b.1.start);
        self.hands(w)[index(side)] && far(w) == far(id) && self.did(side).0.carries(w)
    }
    /// Of two that were put into one place: what was there before (a step is taken back), else as both see it.
    fn first(&self, y: Id, x: Id) -> bool {
        if self.undo {
            return y < x;
        }
        let what = |id: Id| {
            let Some(h) = self.homes[1..].iter().find_map(|l| l.get(&id)) else { return String::new() };
            let mut c = Arc::new(Clip { start: Time::ZERO, ..(*h.1).clone() });
            crate::merge::map_clip(&mut c, &|n: &mut Id| *n = 0);
            serde_json::to_string(&*c).unwrap_or_default()
        };
        by_origin(self.whose, y, x).then_with(|| what(y).cmp(&what(x))).then(y.cmp(&x)).is_lt()
    }
    /// The steps of one of them on a track; `end`: with what was done at the end of the film.
    fn steps(&self, d: &Did, track: Id, under: Option<Id>, end: bool) -> Vec<Step> {
        let mut l = d.steps(track, under);
        if end {
            let more: Vec<Step> = d.end.iter().filter(|s| !l.contains(s)).cloned().collect();
            l.extend(more);
            in_order(&mut l)
        }
        l
    }
    /// It is on the track of the film, and joins on to what was there: where the film ends otherwise, it does so there.
    fn joins_on(&self, side: Side, id: Id, track: Id) -> bool {
        let Some(t) = self.did(side).0.seq.track(track).filter(|t| t.id == self.main) else { return false };
        let Some(mut i) = t.clips.iter().position(|x| x.id == id) else { return false };
        // (directly, or almost)
        while let Some(x) = i.checked_sub(1).map(|k| &t.clips[k]).filter(|x| t.clips[i].start - x.end() < Time::SECOND) {
            if self.homes[0].contains_key(&x.id) && !self.hands(x.id)[index(side)] {
                return true;
            }
            i -= 1
        }
        false
    }
    /// Where one of them has put something, in the film that both had.
    fn spot(&self, side: Side, h: &Home) -> Spot {
        Spot::of(&self.did(side).0.steps(h.0, None), h.1.start)
    }
    /// Where a clip lies that no hand has moved: where it was, and as far from there as both have moved it.
    fn along(&self, b: &Home, o: &Home, t: &Home) -> Time {
        let by = [o.1.start - b.1.start, t.1.start - b.1.start];
        let (spot, none) = (Spot::at(b.1.start), |_: Id, _: Id| false);
        let mut at = b.1.start + by[0] + by[1];
        if by[0].0 != 0 && by[1].0 != 0 {
            let l = self.both.get(&b.0).into_iter().flatten().filter(|s| !s.head_of(b.1.id));
            at = l.fold(at, |x, s| x - spot.by(s, b.0, &none))
        }
        for x in self.elsewhere.iter().filter(|x| x.step.in_clip != b.1.id && (x.end || self.did(x.by).0.steps(b.0, Some(self.main)).contains(&x.step))) {
            let (was, n) = (spot.by(&x.step, b.0, &none).0 != 0, if x.by == Side::Ours { t } else { o });
            match (was, n.1.start >= x.to) {
                (true, false) => at -= x.step.by,
                (false, true) => at += x.step.by,
                _ => {}
            }
        }
        at
    }
    /// How far the head of a clip is from where the steps of one who has not moved it have brought it: it was trimmed.
    fn head(&self, side: Side, b: &Home, n: &Home) -> Time {
        if self.carried(side, b.1.id) {
            return Time::ZERO;
        }
        n.1.start - b.1.start - Spot::at(b.1.start).goes(&self.did(side).0.steps(b.0, None), b.0)
    }
    /// How far something that one has put there goes along with what the other one did.
    fn far(&self, side: Side, id: Id, track: Id, at: Time, under: Option<Id>, sure: bool) -> Time {
        let (mine, its) = self.did(side);
        let end = self.joins_on(side, id, track);
        let l = self.steps(mine, track, under, end);
        let spot = Spot::of(&l, at);
        let m = if sure && track != self.main { its.sure(track).to_vec() } else { self.steps(its, track, under, end) };
        let (mut by, first) = (Time::ZERO, |y: Id, x: Id| self.first(y, x));
        for s in m.iter().filter(|s| !l.iter().any(|x| x.is(s))) {
            // (what was done inside of a clip is done where that one has taken it)
            match self.taken(side, s.in_clip) {
                Some(_) if s.in_clip == id => {}
                Some(to) => by += if at >= to { s.by } else { Time::ZERO },
                None => by += spot.by(s, track, &first),
            }
        }
        by += self.elsewhere.iter().filter(|x| x.end && !m.contains(&x.step) && x.by != side && x.step.in_clip != id && at >= x.to).fold(Time::ZERO, |t, x| t + x.step.by);
        for s in l.iter().filter(|s| s.in_clip != 0) {
            if let Some(to) = self.taken(other(side), s.in_clip) {
                match (spot.by(s, track, &first).0 != 0, spot.at + by >= to) {
                    (true, false) => by -= s.by,
                    (false, true) => by += s.by,
                    _ => {}
                }
            }
        }
        by
    }
    /// A new clip; where it is the rest of one that the other one has slipped it shows as much later a part, and where that one has changed its end it ends so.
    fn rest_of(&self, side: Side, x: &ClipRef) -> ClipRef {
        let Some(w) = self.did(side).0.parts.get(&x.id).filter(|w| w.1).map(|w| w.0) else { return x.clone() };
        let mut x = x.clone();
        if let Some((.., more)) = self.ends.get(&w).filter(|e| e.0 == other(side) && e.1 == x.id) {
            Arc::make_mut(&mut x).dur += *more
        }
        let of = self.homes[0].get(&w).zip(self.homes[1 + index(other(side))].get(&w));
        if let Some((b, n)) = of.filter(|(b, n)| b.1.dur == n.1.dur && b.1.key_origin != n.1.key_origin && x.has_source() && !x.freeze && x.remap.is_empty()) {
            let x = Arc::make_mut(&mut x);
            x.key_origin += n.1.key_origin - b.1.key_origin;
            x.src_in = (x.src_in + (n.1.src_in - b.1.src_in)).max(Time::ZERO)
        }
        x
    }
    /// What somebody has put somewhere: each goes along by itself, or with what it is a part of, is linked to, or lies over. All of them.
    fn place(&self, homes: &mut Homes, mut put: Vec<Put>, c: &mut Ctx) -> HashMap<Id, Side> {
        // (pictures from below, then sounds, captions)
        let ranks = [&self.o, &self.t].map(|d| d.seq.tracks().enumerate().map(|(i, t)| (t.id, i)).collect::<HashMap<Id, usize>>());
        let part = |p: &Put| self.did(p.side).0.parts.get(&p.id);
        put.sort_by_key(|p| (ranks[index(p.side)].get(&p.track).copied().unwrap_or(usize::MAX), part(p).is_some(), p.at, p.id));
        let placed: HashMap<Id, Side> = put.iter().map(|p| (p.id, p.side)).collect();
        let mut with: HashMap<(usize, Id), Vec<Id>> = HashMap::new();
        for side in [Side::Ours, Side::Theirs] {
            for x in self.did(side).0.seq.tracks().flat_map(|t| &t.clips).filter(|x| x.link != 0 && homes.contains_key(&x.id)) {
                with.entry((index(side), x.link)).or_default().push(x.id)
            }
        }
        let mut lead: HashMap<(usize, Id), Time> = HashMap::new();
        for p in &put {
            let (k, has) = ((index(p.side), p.link), self.homes[1 + index(p.side)]);
            let group = with.get(&k).filter(|_| p.link != 0);
            let rest = part(p).filter(|w| placed.get(&w.0).is_some_and(|s| *s != p.side)).and_then(|w| shown(homes, has, w.0));
            let partner = group.and_then(|l| l.iter().find(|x| !placed.contains_key(x)));
            let by = match rest.or_else(|| partner.and_then(|x| shown(homes, has, *x))).or_else(|| lead.get(&k).copied().filter(|_| p.link != 0)) {
                Some(d) => d + p.more,
                None => self.alone(p, homes, &placed, c),
            };
            lead.entry(k).or_insert(by - p.more);
            if let Some(h) = homes.get_mut(&p.id).filter(|_| by.0 != 0) {
                let heard = self.did(p.side).0.seq.audio.iter().any(|t| t.id == p.track);
                Arc::make_mut(&mut h.1).start = if heard { p.at + by } else { self.b.rate.snap(p.at + by) }
            }
        }
        self.with_pictures(homes);
        // (what would begin before the film begins with it)
        for (track, x) in homes.values_mut().filter(|h| h.1.start.0 < 0) {
            let (before, x) = (-x.start, Arc::make_mut(x));
            if before >= x.dur || *track == self.main { x.start = Time::ZERO } else { crate::edit::trim_head(x, before, &Default::default()) }
        }
        placed
    }
    /// The sound of a picture lies beside it as the two had both, and runs as it does.
    fn with_pictures(&self, homes: &mut Homes) {
        let all = || [self.b, self.o.seq, self.t.seq].into_iter().flat_map(|s| s.tracks());
        let of = |k: TrackKind| all().filter(|t| t.kind == k).map(|t| t.id).collect::<HashSet<Id>>();
        let (pictures, sounds) = (of(TrackKind::Video), of(TrackKind::Audio));
        let mut by: HashMap<Id, Vec<ClipRef>> = HashMap::new();
        homes.values().filter(|h| h.1.link != 0 && pictures.contains(&h.0)).for_each(|h| by.entry(h.1.link).or_default().push(h.1.clone()));
        for (id, h) in homes.iter_mut().filter(|h| sounds.contains(&h.1.0)) {
            let Some([v]) = by.get(&h.1.link).map(|v| &v[..]) else { continue };
            let has = |l: &Homes| { let (x, w) = (l.get(id)?, l.get(&v.id)?); Pair::of(&x.1, x.1.start, &w.1) };
            let had = self.homes.map(has);
            // (one of them has linked the two, and the other one has not touched the sound)
            if let [None, None, Some(_)] | [None, Some(_), None] = &had && self.homes.iter().all(|l| l.contains_key(id)) {
                let k = if had[1].is_some() { 1 } else { 2 };
                let its = |id: &Id| self.homes[0].get(id).zip(self.homes[3 - k].get(id)).map(|(b, n)| (b.1.dur == n.1.dur, b.1.key_origin == n.1.key_origin));
                let still = its(id) == Some((true, true)) && !self.hands(*id)[2 - k];
                match (its(&v.id).filter(|_| still), self.homes[k].get(id).zip(self.homes[k].get(&v.id))) {
                    (Some((true, true)), Some((x, w))) => Arc::make_mut(&mut h.1).start = v.start + (x.1.start - w.1.start),
                    // (it was slipped)
                    (Some((true, false)), _) => if let Some(x) = fitted(&h.1, v, [k, k, k].map(|k| has(self.homes[k])), false) { h.1 = Arc::new(x) },
                    _ => {}
                }
                continue;
            }
            let alone = self.homes[1].contains_key(id) != self.homes[2].contains_key(id);
            if let Some(x) = fitted(&h.1, v, had, alone).filter(|x| *x != *h.1) {
                h.1 = Arc::new(x)
            }
        }
    }
    /// The picture that something of one of them lies over: its track, and how far from where they have it that is, if somebody has put it somewhere and this goes with it.
    fn over(&self, side: Side, track: Id, what: (Id, Id), at: Time, homes: &Homes, placed: &HashMap<Id, Side>) -> Option<(Id, Option<(Id, Time)>)> {
        let (on, w) = self.under(self.did(side).0.seq, track, what, at)?;
        let goes = placed.get(&w).is_some_and(|s| *s == side || self.did(side).1.carries(w));
        Some((on, gone(homes, self.homes[1 + index(side)], w).filter(|_| goes).map(|d| (w, d))))
    }
    /// How far the other one has moved a thing that both had over a shot in that shot: where it was, and where that one has it. (Not where a hand of theirs took the shot away from under it.)
    fn in_it(&self, side: Side, w: Id, what: (Id, Id, Id), was: Time, now: Option<Time>) -> Time {
        if self.hands(w)[index(other(side))] {
            return Time::ZERO;
        }
        let (track, id, link) = what;
        let on = self.under(self.b, track, (id, link), was).map(|w| w.1);
        let begins = |l: &Homes| l.get(&w).map(|h| h.1.start);
        let Some((b, n)) = begins(self.homes[0]).zip(begins(self.homes[1 + index(other(side))])).filter(|_| on == Some(w)) else { return Time::ZERO };
        now.map_or(Time::ZERO, |now| (now - n) - (was - b))
    }
    fn alone(&self, p: &Put, homes: &Homes, placed: &HashMap<Id, Side>, c: &mut Ctx) -> Time {
        let over = self.over(p.side, p.track, (p.id, p.link), p.at, homes, placed);
        if let Some((w, d)) = over.and_then(|o| o.1) {
            let its = self.homes[1 + index(other(p.side))].get(&p.id).filter(|_| !self.hands(p.id)[index(other(p.side))]).map(|h| h.1.start);
            return d + self.homes[0].get(&p.id).map_or(Time::ZERO, |b| self.in_it(p.side, w, (b.0, p.id, b.1.link), b.1.start, its));
        }
        let under = over.map(|o| o.0);
        let by = p.more + self.far(p.side, p.id, p.track, p.at, under, false);
        if under.is_some() || c.decide.is_none() {
            return by;
        }
        // (where there is no picture, a track that had nothing behind the place does not tell whether it would have moved)
        let sure = p.more + self.far(p.side, p.id, p.track, p.at, under, true);
        if by == sure {
            return by;
        }
        let n = self.b.rate.to_frame_round((by - sure).abs());
        let on = self.did(p.side).0.seq.track_label(p.track);
        let text = format!("was put on {on} at {}, where nothing else lies; the other one made the film {n} frames {} before that place. Whether it goes along or keeps its time cannot be told", p.at.clock(), if by < sure { "shorter" } else { "longer" });
        if c.add(&format!("clip:{}", p.id), "start", text) == p.side { sure } else { by }
    }
    /// What hands have done to it (`went`).
    fn went(&self, s: &mut Sequence, placed: &HashMap<Id, Side>) {
        let [b, o, t] = [self.b, self.o.seq, self.t.seq];
        let places = |s: &Sequence| s.tracks().flat_map(|t| t.clips.iter().map(|c| (c.id, c.start))).chain(s.markers.iter().map(|m| (m.id, m.t))).collect::<HashMap<Id, Time>>();
        let (is, had) = (places(s), places(o));
        let marks = |s: &Sequence| s.markers.iter().map(|m| (m.id, m.t)).collect::<HashMap<Id, Time>>();
        let (mb, mt) = (marks(b), marks(t));
        let theirs = |id: Id| self.hands(id) == [false, true] || mb.get(&id).zip(mt.get(&id)).is_some_and(|(b, t)| b != t && self.t.mark_by_hand(id, *b, *t));
        let by_hand = |id: Id| is.get(&id).zip(had.get(&id)).filter(|_| theirs(id)).map_or(Time::ZERO, |(n, o)| *n - *o);
        let opened = |k: Id| {
            let more = if went::known(b, t) { t.went.opened(k) - b.went.opened(k) } else { steps::sum(self.t.sure(k)) };
            more - self.both.get(&k).map_or(Time::ZERO, |l| steps::sum(l))
        };
        let theirs = |id: Id| placed.get(&id) == Some(&Side::Theirs) || mt.get(&id).is_some_and(|t| had.get(&id) != Some(t) && is.get(&id) == Some(t));
        went::joined([b, o, t], s, &by_hand, &opened, &theirs, self.adds)
    }
    /// Markers: as clips.
    fn marks(&self, s: &mut Sequence, homes: &Homes, placed: &HashMap<Id, Side>, name: &str, c: &mut Ctx) {
        let of = |s: &Sequence| s.markers.iter().map(|m| (m.id, m.t)).collect::<HashMap<Id, Time>>();
        let [b, o, t] = [self.b, self.o.seq, self.t.seq].map(of);
        // (`its`: where it was, and where the other one has it, who has not moved it by hand)
        let put = |side: Side, t: Time, its: Option<(Time, Time)>| {
            let over = self.over(side, MARKS, (MARKS, 0), t, homes, placed);
            match over.and_then(|o| o.1) {
                Some((w, d)) => t + d + its.map_or(Time::ZERO, |(was, now)| self.in_it(side, w, (MARKS, MARKS, 0), was, Some(now))),
                None => t + self.far(side, MARKS, MARKS, t, over.map(|o| o.0), false),
            }
        };
        for m in &mut s.markers {
            let at = match (b.get(&m.id), o.get(&m.id), t.get(&m.id)) {
                (Some(b), Some(o), Some(t)) => {
                    let hand = [(&self.o, o), (&self.t, t)].map(|(d, n)| n != b && d.mark_by_hand(m.id, *b, *n));
                    let home = |t: &Time| (MARKS, Arc::new(Clip { id: m.id, start: *t, ..Default::default() }));
                    let side = match hand {
                        [false, false] => None,
                        [true, true] if self.adds => {
                            m.t = (*o + *t - *b).max(Time::ZERO);
                            continue;
                        }
                        [true, true] => Some(if self.spot(Side::Ours, &home(o)) == self.spot(Side::Theirs, &home(t)) { Side::Ours } else { c.add(name, &format!("markers.{}.t", m.id), MOVED) }),
                        [ours, _] => Some(if ours { Side::Ours } else { Side::Theirs }),
                    };
                    match side {
                        None => self.along(&home(b), &home(o), &home(t)),
                        Some(Side::Ours) => put(Side::Ours, *o, Some((*b, *t)).filter(|_| !hand[1])),
                        Some(Side::Theirs) => put(Side::Theirs, *t, Some((*b, *o)).filter(|_| !hand[0])),
                    }
                }
                (_, Some(o), None) => put(Side::Ours, *o, None),
                (_, None, Some(t)) => put(Side::Theirs, *t, None),
                _ => continue,
            };
            m.t = at.max(Time::ZERO)
        }
        s.markers.sort_by_key(|m| m.t)
    }
}
/// How far one is from where somebody has it.
fn gone(homes: &Homes, has: &Homes, id: Id) -> Option<Time> {
    homes.get(&id).zip(has.get(&id)).map(|(now, has)| now.1.start - has.1.start)
}
/// The same of what it shows, where its head was trimmed.
fn shown(homes: &Homes, has: &Homes, id: Id) -> Option<Time> {
    let (now, was) = (&homes.get(&id)?.1, &has.get(&id)?.1);
    Some(if now.dur == was.dur { now.start - was.start } else { base(now) - base(was) })
}
/// What lies over another one that is there: it goes to a track of its own.
fn apart(tr: TrackRef, l: Vec<ClipRef>, co: &Homes, c: &mut Ctx, out: &mut Vec<TrackRef>) {
    let id = tr.id;
    let mut laid: Vec<ClipRef> = vec![];
    let mut aside: Vec<ClipRef> = vec![];
    for x in l {
        let Some(w) = laid.last().filter(|w| w.end() > x.start).cloned() else {
            laid.push(x);
            continue;
        };
        // (it came to lie there by the other side's doing)
        let theirs = |x: &ClipRef| co.get(&x.id).is_none_or(|h| h.0 != id || (h.1.start, h.1.dur) != (x.start, x.dur));
        let (here, there) = if theirs(&w) && !theirs(&x) { (&x, &w) } else { (&w, &x) };
        let (of, over) = if c.decide.is_some() { (there, here) } else { (&w, &x) };
        let side = c.add(&format!("clip:{}", of.id), "start", format!("would lie over clip:{}, which is there now", over.id));
        let (stays, goes) = if side == Side::Ours { (here.clone(), there.clone()) } else { (there.clone(), here.clone()) };
        if stays.id == x.id {
            laid.pop();
            // (it may lie over more of them)
            while laid.last().is_some_and(|y| y.end() > x.start) {
                aside.extend(laid.pop())
            }
            laid.push(x)
        }
        aside.push(goes)
    }
    out.push(Arc::new(Track { clips: laid, ..(*tr).clone() }));
    while !aside.is_empty() {
        aside.sort_by_key(|x| (x.start, x.id));
        let (mut on, mut more): (Vec<ClipRef>, Vec<ClipRef>) = (vec![], vec![]);
        for x in aside {
            if on.last().is_none_or(|y| y.end() <= x.start) { on.push(x) } else { more.push(x) }
        }
        aside = more;
        let (n, kind) = (c.next, tr.kind);
        c.next += 1;
        out.push(Arc::new(Track { id: n, kind, clips: on, ..Default::default() }))
    }
}
