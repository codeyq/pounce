//! What one of two did to the times of a timeline of tracks: where time was opened or closed, what went along, and what a hand has put where it lies. There are no edits to look at, only the film that
//! both had and the one that this one has. What hands did is written down there (`went`): whatever else lies elsewhere went along. Where it is not (a version before 11 has saved the film), it is read off the
//! tracks: **time was opened or closed where what lies behind it went as much farther as was put in or taken out before it.**
use super::*;
use crate::went;
pub(super) use crate::went::MARKS;

/// Why: what both have done counts once.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Why {
    /// This part of what a clip showed is out.
    Out(Id, Time, Time),
    /// A clip of that track shows more, before its head or behind its tail.
    More { clip: Id, track: Id, head: bool },
    /// Something came in: the first of it.
    In(Id),
    /// Nothing but a gap that is longer or shorter.
    Gap,
}
/// Time that was closed, [from, to) of the common film, or opened (there: both are the place). What begins at `to` or behind it goes `by`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Step {
    pub from: Time,
    pub to: Time,
    pub by: Time,
    pub why: Why,
    /// The clip in which that was done: where the other one takes it elsewhere, it is done there.
    pub in_clip: Id,
}
impl Step {
    fn out(from: Time, to: Time, why: Why, in_clip: Id) -> Step {
        Step { from, to, by: from - to, why, in_clip }
    }
    fn opens(at: Time, by: Time, why: Why, in_clip: Id) -> Step {
        Step { from: at, to: at, by, why, in_clip }
    }
    fn gap(at: Time, by: Time) -> Step {
        Step { from: at + by.min(Time::ZERO), to: at, by, why: Why::Gap, in_clip: 0 }
    }
    /// Time that is opened or closed behind a clip wherever it is.
    pub fn at_last(by: Time, in_clip: Id) -> Step {
        Step { from: Time::MAX, to: Time::MAX, by, why: Why::Gap, in_clip }
    }
    /// Both have done it.
    pub fn is(&self, o: &Step) -> bool {
        self.by == o.by && self.why == o.why && (self.why != Why::Gap || self.to == o.to)
    }
    /// It is done at the head of that clip, which does not move by it.
    pub fn head_of(&self, id: Id) -> bool {
        matches!(self.why, Why::More { clip, head: true, .. } if clip == id)
    }
}
pub(super) fn sum(l: &[Step]) -> Time {
    l.iter().fold(Time::ZERO, |x, s| x + s.by)
}
pub(super) fn in_order(l: &mut [Step]) {
    l.sort_by_key(|s| (s.to, s.from))
}
/// A place in the common film; `inside`: in the time that what this one put in has opened there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spot {
    pub at: Time,
    pub inside: Option<Id>,
}
impl Spot {
    pub fn at(at: Time) -> Spot {
        Spot { at, inside: None }
    }
    /// The place of a time of the film of one who made these steps.
    pub fn of(steps: &[Step], t: Time) -> Spot {
        let mut by = Time::ZERO;
        for s in steps {
            let here = s.from + by;
            if t < here {
                break;
            }
            if s.by.0 > 0 && t < here + s.by {
                return Spot { at: s.to, inside: if let Why::In(x) = s.why { Some(x) } else { None } };
            }
            by += s.by
        }
        Spot::at(t - by)
    }
    /// How far what lies here on a track goes by a step. `first`: whether one comes before the other where both were put into one place.
    pub fn by(self, s: &Step, track: Id, first: &dyn Fn(Id, Id) -> bool) -> Time {
        let behind = match (&s.why, self.inside) {
            _ if s.from < s.to => s.to <= self.at,
            _ if s.to != self.at => s.to < self.at,
            (Why::In(y), Some(x)) => first(*y, x),
            (Why::More { head: true, track: t, .. }, _) => *t != track,
            _ => true,
        };
        if behind { s.by } else { Time::ZERO }
    }
    /// By all of them.
    pub fn goes(self, steps: &[Step], track: Id) -> Time {
        steps.iter().fold(Time::ZERO, |x, s| x + self.by(s, track, &|_, _| false))
    }
}
/// A clip of a track, or a part of one, that is there still and in its order: the time of the common film that it has of it, and how far that is from where it was.
struct Piece {
    id: Id,
    of: Id,
    from: Time,
    to: Time,
    by: Time,
    /// What it shows besides.
    head: Time,
    tail: Time,
}
impl Piece {
    fn of(w: &Clip, n: &Clip) -> Option<Piece> {
        let piece = |from: Time, to: Time, by: Time, head: Time, tail: Time| Piece { id: n.id, of: w.id, from, to, by, head: head.max(Time::ZERO), tail: tail.max(Time::ZERO) };
        // (by what it shows: its head may have been trimmed)
        let (a, b) = (n.key_origin - w.key_origin, n.key_origin + n.dur - w.key_origin);
        if (n.id != w.id || a.0 != 0 && n.dur != w.dur) && a < w.dur && b.0 > 0 {
            return Some(piece(w.start + a.max(Time::ZERO), w.start + b.min(w.dur), base(n) - base(w), -a, b - w.dur));
        }
        (n.id == w.id).then(|| piece(w.start, w.start + w.dur.min(n.dur), n.start - w.start, Time::ZERO, n.dur - w.dur))
    }
    /// Where it begins now.
    fn now(&self) -> Time {
        self.from + self.by
    }
}
/// The clip of a track that a new one is the rest of, behind a cut.
fn cut_from<'a>(x: &Clip, was: &'a [ClipRef], here: &HashMap<Id, &ClipRef>) -> Option<&'a ClipRef> {
    let like = |w: &Clip| (w.kind, w.media, w.sequence, w.comp, w.stream, w.speed, w.reverse, &w.generator) == (x.kind, x.media, x.sequence, x.comp, x.stream, x.speed, x.reverse, &x.generator);
    let shows = |w: &Clip| !w.has_source() || (w.source_time(base(w) + x.key_origin) - x.source_time(x.start)).0.abs() < FLICKS / 16;
    let of = |w: &&ClipRef| w.key_origin < x.key_origin && x.key_origin < w.key_origin + w.dur && like(w) && here.get(&w.id).is_none_or(|h| h.key_origin + h.dur <= x.key_origin) && shows(w);
    was.iter().find(of)
}
/// Those that stand in their order, as much of them as can; of as much, those that went as far as others did.
fn stay(l: Vec<Piece>) -> Vec<Piece> {
    if l.windows(2).all(|w| w[0].now() < w[1].now()) {
        return l;
    }
    let mut far: HashMap<i64, i64> = HashMap::new();
    l.iter().for_each(|p| *far.entry(p.by.0).or_default() += 1);
    let mut at: Vec<i64> = l.iter().map(|p| p.now().0).collect();
    at.sort_unstable();
    at.dedup();
    // (the most that stands before a place, and which one is the last of it)
    let mut best: Vec<(i128, usize)> = vec![(0, usize::MAX); at.len() + 1];
    let mut before = vec![usize::MAX; l.len()];
    for (i, p) in l.iter().enumerate() {
        let k = at.partition_point(|t| *t < p.now().0);
        let (mut most, mut j) = ((0, usize::MAX), k);
        while j > 0 {
            if best[j].0 > most.0 {
                most = best[j]
            }
            j &= j - 1
        }
        before[i] = most.1;
        let mine = (most.0 + i128::from((p.to - p.from).0.max(1)) * 65536 + i128::from(far[&p.by.0]), i);
        let mut j = k + 1;
        while j < best.len() {
            if mine.0 > best[j].0 {
                best[j] = mine
            }
            j += j & j.wrapping_neg()
        }
    }
    let mut last = best.iter().max_by_key(|b| b.0).map_or(usize::MAX, |b| b.1);
    let mut keep = vec![false; l.len()];
    while last != usize::MAX {
        keep[last] = true;
        last = before[last]
    }
    l.into_iter().zip(keep).filter(|x| x.1).map(|x| x.0).collect()
}
/// A track as one of them has it.
struct Line {
    track: Id,
    pieces: Vec<Piece>,
    /// Before each piece: how much farther it went than the one before it, and what did that (none: nothing on this track did).
    steps: Vec<(Time, Vec<Step>)>,
    /// What was taken out and put in behind all of them.
    end: Vec<Step>,
    /// New clips that are the rest of one that was there, or were put into it; and whether they are its rest.
    parts: Vec<(Id, Id, bool)>,
}
impl Line {
    /// `hands`: what is known to have been moved by a hand.
    fn of(track: Id, was: &[ClipRef], now: &[ClipRef], hands: &HashSet<Id>) -> Line {
        let (old, here): (HashMap<Id, &ClipRef>, HashMap<Id, &ClipRef>) = (was.iter().map(|c| (c.id, c)).collect(), now.iter().map(|c| (c.id, c)).collect());
        let mut parts = vec![];
        let mut all: Vec<Piece> = vec![];
        for x in now.iter().filter(|x| !hands.contains(&x.id)) {
            let w = old.get(&x.id).copied().or_else(|| cut_from(x, was, &here).inspect(|w| parts.push((x.id, w.id, true))));
            all.extend(w.and_then(|w| Piece::of(w, x)))
        }
        all.sort_by_key(|p| (p.from, p.now()));
        let pieces = stay(all);
        // what is out of each clip, and what came in
        let mut of: HashMap<Id, Vec<&Piece>> = HashMap::new();
        pieces.iter().for_each(|p| of.entry(p.of).or_default().push(p));
        let mut out: Vec<Step> = vec![];
        for w in was {
            let mut t = w.start;
            let ends = of.get(&w.id).into_iter().flatten().map(|p| (p.from, p.to)).chain([(w.end(), w.end())]);
            for (from, to) in ends {
                if from > t {
                    out.push(Step::out(t, from, Why::Out(w.id, t - base(w), from - base(w)), if here.contains_key(&w.id) && of.contains_key(&w.id) { w.id } else { 0 }))
                }
                t = t.max(to)
            }
        }
        let stays: HashSet<Id> = pieces.iter().map(|p| p.id).collect();
        let came: Vec<&ClipRef> = now.iter().filter(|x| !stays.contains(&x.id)).collect();
        let (mut out, mut came) = (out.into_iter().peekable(), came.into_iter().peekable());
        // between two pieces
        let mut between = |i: Option<&Piece>, j: Option<&Piece>| -> Vec<Step> {
            let (to, by) = i.map_or((Time::ZERO, Time::ZERO), |p| (p.to, p.by));
            let mut l: Vec<Step> = vec![];
            l.extend(i.filter(|p| p.tail.0 > 0).map(|p| Step::opens(p.to, p.tail, Why::More { clip: p.of, track, head: false }, p.of)));
            let mut long = sum(&l);
            let inside = i.zip(j).filter(|(i, j)| i.of == j.of).map_or(0, |x| x.0.of);
            while let Some(x) = came.next_if(|x| j.is_none_or(|j| x.start < j.now())) {
                let at = (x.start - by - long).max(to);
                let at = j.map_or(at, |j| at.min(j.from));
                match l.last_mut() {
                    Some(s) if s.to == at && matches!(s.why, Why::In(_)) => s.by += x.dur,
                    _ => l.push(Step::opens(at, x.dur, Why::In(x.id), inside)),
                }
                if inside != 0 {
                    parts.push((x.id, inside, false))
                }
                long += x.dur
            }
            while let Some(s) = out.next_if(|s| j.is_none_or(|j| s.to <= j.from)) {
                l.push(s)
            }
            l.extend(j.filter(|p| p.head.0 > 0).map(|p| Step::opens(p.from, p.head, Why::More { clip: p.of, track, head: true }, p.of)));
            l
        };
        let mut steps = vec![];
        for k in 0..pieces.len() {
            let (i, j) = (k.checked_sub(1).map(|k| &pieces[k]), &pieces[k]);
            let l = between(i, Some(j));
            let far = j.by - i.map_or(Time::ZERO, |p| p.by);
            steps.push((far, made(far, l)))
        }
        // (what stands in the place of something as long has opened and closed nothing)
        let end = Some(between(pieces.last(), None)).filter(|l| sum(l).0 != 0).unwrap_or_default();
        let mut l = Line { track, pieces, steps, end, parts };
        l.slid();
        l
    }
    /// A clip that was slid between its neighbours: the one before it is as much longer as the one behind it is shorter, and nothing else went anywhere.
    fn slid(&mut self) {
        for k in 1..self.pieces.len() {
            let ends = |l: &[Step], of: Id| l.len() == 1 && match l[0].why { Why::Out(w, ..) | Why::More { clip: w, .. } => w == of, _ => false };
            let (before, behind) = (&self.steps[k - 1], &self.steps[k]);
            if before.0.0 != 0 && before.0 == -behind.0 && k >= 2 && ends(&before.1, self.pieces[k - 2].of) && ends(&behind.1, self.pieces[k].of) {
                (self.steps[k - 1].1, self.steps[k].1) = (vec![], vec![])
            }
        }
    }
    /// Moments: markers.
    fn marks(b: &Sequence, n: &Sequence, hands: &HashSet<Id>) -> Line {
        let now: HashMap<Id, Time> = n.markers.iter().filter(|m| !hands.contains(&m.id)).map(|m| (m.id, m.t)).collect();
        let mut l: Vec<Piece> = b.markers.iter().filter_map(|m| Some(Piece { id: m.id, of: m.id, from: m.t, to: m.t, by: *now.get(&m.id)? - m.t, head: Time::ZERO, tail: Time::ZERO })).collect();
        l.sort_by_key(|p| (p.from, p.now()));
        let pieces = stay(l);
        let steps = (0..pieces.len()).map(|k| (pieces[k].by - k.checked_sub(1).map_or(Time::ZERO, |k| pieces[k].by), vec![])).collect();
        Line { track: MARKS, pieces, steps, end: vec![], parts: vec![] }
    }
    /// Where the one before that begins.
    fn before(&self, k: usize) -> Time {
        k.checked_sub(1).map_or(Time(-1), |k| self.pieces[k].from)
    }
}
/// Which of these moved what is behind them so far: all of them, or the fewest that make it.
fn made(far: Time, l: Vec<Step>) -> Vec<Step> {
    if far.0 == 0 || l.is_empty() {
        return vec![];
    }
    if sum(&l) == far {
        return l;
    }
    if l.len() > 10 {
        return vec![];
    }
    let mut some: Vec<u32> = (1..1u32 << l.len()).collect();
    some.sort_by_key(|m| m.count_ones());
    let of = |m: u32| l.iter().enumerate().filter(|x| m >> x.0 & 1 == 1).map(|x| x.1.clone()).collect::<Vec<_>>();
    some.into_iter().map(of).find(|l| sum(l) == far).unwrap_or_default()
}
/// Time that one of them has opened or closed, and the tracks on which something was done for it.
struct Ripple {
    step: Step,
    own: BTreeSet<Id>,
}
/// Of those, what lies between two places and makes so much.
fn makes(all: &[Ripple], from: Time, to: Time, far: Time) -> Option<Vec<usize>> {
    let l: Vec<usize> = (0..all.len()).filter(|k| all[*k].step.to > from && all[*k].step.to <= to).collect();
    if l.is_empty() || far.0 == 0 {
        return None;
    }
    if l.iter().fold(Time::ZERO, |x, k| x + all[*k].step.by) == far {
        return Some(l);
    }
    l.into_iter().find(|k| all[*k].step.by == far).map(|k| vec![k])
}
/// The track that the film is on: the one with many shots and much of it (below or above it may be a background, words, pictures over it).
pub(super) fn main_of(b: &Sequence) -> Id {
    let much = |t: &TrackRef, words: bool| {
        let l = || t.clips.iter().filter(|c| words || !matches!(c.kind, ClipKind::Title | ClipKind::Generator));
        let long = l().fold(0f64, |x, c| x + c.dur.secs());
        l().count() as f64 * long * long
    };
    let of = |words: bool| b.video.iter().rev().map(|t| (much(t, words), t.id)).filter(|x| x.0 > 0.0).max_by(|x, y| x.0.total_cmp(&y.0)).map(|x| x.1);
    of(false).or_else(|| of(true)).unwrap_or(MARKS)
}
/// Clips that went so far alone: time that is opened or closed moves all that is behind it. (What is linked is one thing.)
fn lone(b: &Sequence, n: &Sequence) -> HashSet<Id> {
    let mut far: HashMap<i64, HashSet<Id>> = HashMap::new();
    let mut went: Vec<(Id, i64)> = vec![];
    for t in b.tracks() {
        let Some(x) = n.track(t.id) else { continue };
        let now: HashMap<Id, &ClipRef> = x.clips.iter().map(|c| (c.id, c)).collect();
        for w in &t.clips {
            if let Some(p) = now.get(&w.id).and_then(|x| Piece::of(w, x)).filter(|p| p.by.0 != 0) {
                far.entry(p.by.0).or_default().insert(if w.link != 0 { w.link } else { w.id });
                went.push((w.id, p.by.0))
            }
        }
    }
    let marks: HashMap<Id, Time> = n.markers.iter().map(|m| (m.id, m.t)).collect();
    for m in &b.markers {
        if let Some(d) = marks.get(&m.id).map(|t| *t - m.t).filter(|d| d.0 != 0) {
            far.entry(d.0).or_default().insert(m.id);
        }
    }
    went.into_iter().filter(|(_, d)| far[d].len() == 1).map(|x| x.0).collect()
}
/// Of what a hand has moved, that with which something went which lay over it: they went as one.
fn carrying(b: &Sequence, n: &Sequence, hands: &HashSet<Id>) -> HashSet<Id> {
    let now: HashMap<Id, Time> = n.tracks().flat_map(|t| &t.clips).filter(|c| hands.contains(&c.id)).map(|c| (c.id, c.start)).collect();
    let mut by: BTreeMap<i64, Vec<(Id, &ClipRef)>> = BTreeMap::new();
    for t in b.tracks() {
        for c in &t.clips {
            if let Some(s) = now.get(&c.id) {
                by.entry((*s - c.start).0).or_default().push((t.id, c))
            }
        }
    }
    let mut out = HashSet::new();
    for l in by.values_mut() {
        l.sort_by_key(|x| x.1.start);
        for (i, (t, w)) in l.iter().enumerate() {
            let over = |(u, x): &(Id, &ClipRef)| u != t && (w.link == 0 || x.link != w.link) && x.start >= w.start;
            let first = l[..i].partition_point(|x| x.1.start < w.start);
            if l[first..].iter().take_while(|x| x.1.start < w.end()).take(64).any(over) {
                out.insert(w.id);
            }
        }
    }
    out
}
/// What one of them did to the times of a film.
pub(super) struct Did<'a> {
    pub seq: &'a Sequence,
    /// The steps of each track, as what lies there tells them, and the place of the last that tells something.
    told: HashMap<Id, (Vec<Step>, Time)>,
    /// What went along with them.
    along: HashSet<Id>,
    /// What a hand has moved, where that is written down (`went`).
    hands: Option<HashSet<Id>>,
    /// Of that, what was moved with what lay over it.
    carry: HashSet<Id>,
    /// What else there is for tracks on which nothing tells it: opened or closed for all of them.
    all: Vec<Step>,
    /// What was taken out and put in at the end of the film.
    pub end: Vec<Step>,
    /// New clips that are the rest of one that was there (true), or were put into it.
    pub parts: HashMap<Id, (Id, bool)>,
}
impl<'a> Did<'a> {
    /// `wary`: where it can be doubted, it was a hand.
    pub fn of(b: &Sequence, n: &'a Sequence, wary: bool) -> Did<'a> {
        let things = || b.tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).chain(b.markers.iter().map(|m| m.id));
        let hands: Option<HashSet<Id>> = went::known(b, n).then(|| things().filter(|id| b.went.hand(*id) != n.went.hand(*id)).collect());
        let (known, by_hand) = (hands.is_some(), hands.clone().unwrap_or_default());
        let lone = if wary && !known { lone(b, n) } else { HashSet::new() };
        let rest = |l: &[ClipRef]| l.iter().filter(|c| !lone.contains(&c.id)).cloned().collect::<Vec<ClipRef>>();
        let mut lines: Vec<Line> = b.tracks().filter_map(|t| n.track(t.id).map(|x| Line::of(t.id, &rest(&t.clips), &rest(&x.clips), &by_hand))).collect();
        lines.push(Line::marks(b, n, &by_hand));
        // what is linked to each, on other tracks: the line, its place there, how far it went
        let links: HashMap<Id, Id> = n.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0).map(|c| (c.id, c.link)).collect();
        let mut with: HashMap<Id, Vec<(usize, usize)>> = HashMap::new();
        for (i, l) in lines.iter().enumerate() {
            l.pieces.iter().enumerate().filter_map(|(k, p)| Some((*links.get(&p.id)?, k))).for_each(|(x, k)| with.entry(x).or_default().push((i, k)))
        }
        // (it goes as far as one that it is linked to, where something was done for that)
        let partner = |lines: &[Line], i: usize, k: usize| {
            let p = &lines[i].pieces[k];
            links.get(&p.id).and_then(|x| with.get(x)).is_some_and(|v| v.iter().any(|(j, m)| *j != i && *j < lines.len() && lines[*j].pieces[*m].by == p.by && !lines[*j].steps[*m].1.is_empty()))
        };
        // what says of itself why, once for all tracks
        let mut all: Vec<Ripple> = vec![];
        for (i, l) in lines.iter().enumerate() {
            for (k, (by, steps)) in l.steps.iter().enumerate().filter(|x| !x.1.1.is_empty()) {
                if let Some(m) = makes(&all, l.before(k), l.pieces[k].from, *by) {
                    m.into_iter().for_each(|i| _ = all[i].own.insert(l.track))
                } else if !partner(&lines[..=i], i, k) {
                    all.extend(steps.iter().map(|s| Ripple { step: s.clone(), own: [l.track].into() }))
                }
            }
        }
        // what does not: it went along with those, or was moved by a hand, or a gap has changed
        let mut gaps: Vec<(usize, usize)> = vec![];
        let mut hand: HashSet<Id> = by_hand;
        for i in 0..lines.len() {
            let mut k = 0;
            while k < lines[i].pieces.len() {
                let l = &lines[i];
                let by = l.steps[k].0;
                if by.0 == 0 || !l.steps[k].1.is_empty() {
                    k += 1;
                    continue;
                }
                let went = |from: usize, to: usize, by: Time| makes(&all, l.before(from), l.pieces[to].from, by).map(|m| m.into_iter().map(|i| all[i].step.clone()).collect::<Vec<_>>());
                let (mut set, mut next) = (None, k + 1);
                if let Some(m) = went(k, k, by) {
                    set = Some((k, by, m))
                } else if partner(&lines, i, k) {
                    set = Some((k, by, vec![Step::gap(l.pieces[k].from, by)]))
                } else if let Some((from, m)) = (k.saturating_sub(8)..k).rev().take_while(|j| l.steps[*j].0.0 == 0 && !hand.contains(&l.pieces[*j].id)).find_map(|from| went(from, k, l.pieces[k].by - from.checked_sub(1).map_or(Time::ZERO, |k| l.pieces[k].by)).map(|m| (from, m))) {
                    // (some before it that did not move lie in the time that was opened)
                    hand.extend(l.pieces[from..k].iter().map(|p| p.id));
                    let l = &mut lines[i];
                    (from..k).for_each(|j| l.steps[j] = (Time::ZERO, vec![]));
                    l.steps[k] = (sum(&m), m)
                } else if known {
                    // (it did go along. Markers in time that was closed lie where that was: those behind them tell how far it was)
                    let inside = |p: &Piece| all.iter().any(|r| r.step.from <= p.from && p.from < r.step.to);
                    let to = k + l.pieces[k..].iter().take_while(|p| l.track == MARKS && inside(p)).count();
                    let far = l.pieces.get(to).map_or(Time::ZERO, |p| p.by - k.checked_sub(1).map_or(Time::ZERO, |k| l.pieces[k].by));
                    let m = if far.0 == 0 { Some(vec![]) } else { went(k, to, far) };
                    match m.filter(|_| to > k) {
                        Some(m) if to < l.pieces.len() => (set, next) = (Some((to, far, m)), to + 1),
                        Some(_) => {
                            let l = &mut lines[i];
                            (k..to).for_each(|j| l.steps[j] = (Time::ZERO, vec![]));
                            next = to
                        }
                        None => gaps.push((i, k)),
                    }
                } else {
                    // (some that lie elsewhere, and those behind them lie where they should)
                    let start = k.checked_sub(1).map_or(Time::ZERO, |k| l.pieces[k].by);
                    for to in k + 1..l.pieces.len().min(k + 17) {
                        let d = l.pieces[to].by - start;
                        let m = if d.0 == 0 { Some(vec![]) } else { went(k, to, d) };
                        if let Some(m) = m {
                            hand.extend(l.pieces[k..to].iter().map(|p| p.id));
                            (set, next) = (Some((to, d, m)), to + 1);
                            break;
                        }
                    }
                    if set.is_none() {
                        gaps.push((i, k))
                    }
                }
                if let Some((to, by, m)) = set {
                    let l = &mut lines[i];
                    (k..to).for_each(|j| l.steps[j] = (Time::ZERO, vec![]));
                    l.steps[to] = (by, m)
                }
                k = next
            }
        }
        // (a gap that is another one for all that is behind it: on several tracks, or for more than one clip; a single last clip was moved by a hand)
        let range = |x: &(usize, usize)| (lines[x.0].before(x.1), lines[x.0].pieces[x.1].from);
        let mut other: Vec<(usize, usize, Step, bool)> = vec![];
        for x in &gaps {
            let (l, k) = (&lines[x.0], x.1);
            let by = l.steps[k].0;
            let link = |x: &(usize, usize)| links.get(&lines[x.0].pieces[x.1].id);
            let with: Vec<Time> = gaps.iter().filter(|y| y.0 != x.0 && lines[y.0].steps[y.1].0 == by && range(x).0 < range(y).1 && range(y).0 < range(x).1 && (link(x).is_none() || link(x) != link(y))).map(|y| range(y).1).collect();
            let several = l.steps.get(k + 1).is_some_and(|s| s.0.0 == 0 || !s.1.is_empty()) && l.track != MARKS;
            if with.is_empty() && !several && !known {
                hand.extend(l.pieces[k..].iter().map(|p| p.id));
                continue;
            }
            let at = with.iter().copied().min().unwrap_or(range(x).1).min(range(x).1);
            other.push((x.0, k, Step::gap(at, by), !with.is_empty() || known))
        }
        for (i, k, step, both) in other {
            lines[i].steps[k].1 = vec![step.clone()];
            let track = lines[i].track;
            if both {
                match all.iter_mut().find(|r| r.step.is(&step)) {
                    Some(r) => _ = r.own.insert(track),
                    None => all.push(Ripple { step, own: [track].into() }),
                }
            }
        }
        let mut told: HashMap<Id, (Vec<Step>, Time)> = HashMap::new();
        for l in &lines {
            let mut steps: Vec<Step> = l.steps.iter().flat_map(|s| s.1.iter().cloned()).collect();
            in_order(&mut steps);
            told.insert(l.track, (steps, l.pieces.iter().rev().find(|p| !hand.contains(&p.id)).map_or(Time(-1), |p| p.from)));
        }
        // what was done for all tracks: of those that have something behind it, not only those on which it was done went along
        let mut others: Vec<Step> = vec![];
        for r in &all {
            let behind = || lines.iter().filter(|l| !r.own.contains(&l.track) && l.track != MARKS && n.track(l.track).is_some_and(|t| t.sync_lock && !t.locked) && told[&l.track].1 >= r.step.to);
            if behind().next().is_none() || behind().any(|l| told[&l.track].0.contains(&r.step)) {
                others.push(r.step.clone())
            }
        }
        in_order(&mut others);
        let main = main_of(b);
        if known {
            // (what was opened and closed behind all that lies on a track; that of the film first)
            let mut order: Vec<&Line> = lines.iter().collect();
            order.sort_by_key(|l| l.track != main);
            for l in order {
                let far = n.went.opened(l.track) - b.went.opened(l.track) - told.get(&l.track).map_or(Time::ZERO, |t| sum(&t.0));
                let last = l.pieces.last().map_or(Time(-1), |p| p.from);
                let of_film: Vec<Step> = told.get(&main).filter(|_| l.track != main).map_or(vec![], |t| t.0.iter().filter(|s| s.to > last).cloned().collect());
                let of_all = || all.iter().map(|r| r.step.clone()).filter(|s| s.to > last).collect::<Vec<_>>();
                let follows = if l.track == MARKS { !n.markers_stay } else { n.track(l.track).is_some_and(|t| t.sync_lock && !t.locked) };
                // (all of those of the film, where they come to as much: also to nothing, where something went from one place to another)
                let mut more = if follows && sum(&of_film) == far { of_film.clone() } else { made(far, l.end.clone()) };
                if more.is_empty() {
                    more = made(far, of_film)
                }
                if more.is_empty() {
                    more = made(far, of_all())
                }
                if more.is_empty() && far.0 != 0 {
                    let at = l.pieces.last().map_or(Time::ZERO, |p| p.to);
                    more.push(Step { from: at, to: at + (-far).max(Time::ZERO), by: far, why: Why::Gap, in_clip: 0 })
                }
                if let Some(t) = told.get_mut(&l.track) {
                    more.retain(|s| !t.0.contains(s));
                    t.0.extend(more);
                    in_order(&mut t.0)
                }
            }
        }
        let mut end = lines.iter().find(|l| l.track == main).map(|l| l.end.clone()).unwrap_or_default();
        in_order(&mut end);
        let along = lines.iter().flat_map(|l| &l.pieces).map(|p| p.id).filter(|id| !hand.contains(id)).collect();
        let parts = lines.iter().flat_map(|l| l.parts.iter().map(|x| (x.0, (x.1, x.2)))).collect();
        let carry = hands.as_ref().map(|h| carrying(b, n, h)).unwrap_or_default();
        Did { seq: n, told, along, hands, carry, all: others, end, parts }
    }
    /// The steps of a track. Behind all that tells something there: those of the pictures under a thing (`under`), else those of all tracks.
    pub fn steps(&self, track: Id, under: Option<Id>) -> Vec<Step> {
        if self.hands.is_some() && let Some(t) = self.told.get(&track) {
            return t.0.clone();
        }
        let (mut l, last) = self.told.get(&track).cloned().unwrap_or((vec![], Time(-1)));
        let goes = if track == MARKS { !self.seq.markers_stay } else { self.seq.track(track).is_none_or(|t| t.sync_lock && !t.locked) };
        if goes && under != Some(track) {
            let more = under.and_then(|u| self.told.get(&u)).map_or(&self.all, |t| &t.0);
            // (what lies there tells whether this track went along with those so far: one that did not does not begin to behind the last of it)
            let here = Spot::at(last);
            if last.0 >= 0 && here.goes(&l, track) != here.goes(more, track) {
                return l;
            }
            let more: Vec<Step> = more.iter().filter(|s| s.to > last && !l.contains(s)).cloned().collect();
            l.extend(more);
            in_order(&mut l)
        }
        l
    }
    /// Those alone that what lies there tells.
    pub fn sure(&self, track: Id) -> &[Step] {
        self.told.get(&track).map_or(&[], |t| &t.0)
    }
    /// A clip that a hand has put where it lies.
    pub fn by_hand(&self, b: &Home, n: &Home) -> bool {
        if self.along.contains(&n.1.id) && n.0 == b.0 || n.1.start == b.1.start {
            return false;
        }
        if self.hands.as_ref().is_some_and(|h| h.contains(&n.1.id)) {
            return true;
        }
        n.1.start != b.1.start + Spot::at(b.1.start).goes(&self.steps(n.0, None), n.0)
    }
    /// The same of a marker. (Those of time that was closed lie where it was.)
    pub fn mark_by_hand(&self, id: Id, was: Time, now: Time) -> bool {
        if let Some(h) = &self.hands {
            return h.contains(&id);
        }
        let l = self.steps(MARKS, None);
        let closed = l.iter().any(|s| (s.from..s.to).contains(&was) && s.from + Spot::at(s.from).goes(&l, MARKS) == now);
        !closed && !self.along.contains(&id)
    }
    /// Time was opened where it put that clip.
    pub fn put_in(&self, id: Id) -> bool {
        self.told.values().any(|t| t.0.iter().any(|s| s.why == Why::In(id)))
    }
    /// Time was opened or closed where it took that clip from or to.
    pub fn carries(&self, id: Id) -> bool {
        let of = |s: &Step| matches!(s.why, Why::In(x) | Why::Out(x, ..) if x == id);
        self.carry.contains(&id) || self.told.values().any(|t| t.0.iter().any(of))
    }
}
