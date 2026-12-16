//! How the things of a timeline came to lie where they lie : an edit that opens or closes time takes along what lies behind, everything else is moved by a hand. Two films that
//! come together, and a step that is taken back from under others, have to know which of the two it was.
//!
//! So a timeline says **how far hands have moved each thing** (clips, markers), all in all, and **how much time was opened and closed on each track**. Both belong to a state, as places do: between
//! two states of a timeline what lies elsewhere and has the same number went along, as far as it lies elsewhere; what has another number was moved by a hand.
//!
//! It says nothing of what a film is: timelines that differ in it alone are the same.
use crate::ids::{HashMap, HashSet};
use crate::model::*;
use pn_base::*;
use std::sync::Arc;

/// The place of markers among tracks.
pub(crate) const MARKS: Id = 0;
/// Numbers of things, by their ids in order; those that are 0 are left out.
type Table = Arc<Vec<(Id, Time)>>;
#[derive(Clone, Default)]
pub struct Went {
    /// From where on it counts: a state of the timeline, by where everything lay in it (`places`). None: nothing is known.
    of: Option<u64>,
    hand: Table,
    opened: Table,
    /// As a file has it, while it is written or read.
    text: Option<Box<str>>,
}
impl PartialEq for Went {
    fn eq(&self, _: &Went) -> bool {
        true
    }
}
impl std::fmt::Debug for Went {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Went({:?}, hands {:?}, opened {:?})", self.of, self.hand, self.opened)
    }
}
fn get(t: &Table, id: Id) -> Time {
    t.binary_search_by_key(&id, |x| x.0).map_or(Time::ZERO, |i| t[i].1)
}
/// With these added.
fn add(t: &mut Table, mut more: Vec<(Id, Time)>) {
    if more.is_empty() {
        return;
    }
    more.sort_unstable_by_key(|x| x.0);
    let mut out: Vec<(Id, Time)> = Vec::with_capacity(t.len() + more.len());
    let (mut x, mut y) = (t.iter().copied().peekable(), more.into_iter().peekable());
    while let Some((id, d)) = match (x.peek(), y.peek()) {
        (Some(a), Some(b)) if b.0 < a.0 => y.next(),
        (Some(_), _) => x.next(),
        _ => y.next(),
    } {
        match out.last_mut() {
            Some(l) if l.0 == id => l.1 += d,
            _ => out.push((id, d)),
        }
    }
    out.retain(|x| x.1.0 != 0);
    *t = Arc::new(out)
}
/// Of timelines without gaps and of albums nothing is written down: nobody sets where something lies there, the order does.
fn counts(s: &Sequence) -> bool {
    !s.gapless && !s.album
}
/// Where everything lies, as one number: another one as soon as something lies elsewhere.
fn places(s: &Sequence) -> u64 {
    let mut d: Vec<u8> = vec![];
    for t in s.tracks() {
        d.extend_from_slice(&[t.kind as u8, 0xff]);
        t.clips.iter().for_each(|c| [c.start, c.dur].iter().for_each(|t| d.extend_from_slice(&t.0.to_le_bytes())))
    }
    d.push(0xfe);
    s.markers.iter().for_each(|m| d.extend_from_slice(&m.t.0.to_le_bytes()));
    hash64(&d, 0x3e27).max(1)
}
/// What an edit did to the times of others: how far it took clips along, how much time it opened on which tracks, and what of all that a hand did all the same (what rides on a clip that is moved).
#[derive(Default)]
pub(crate) struct Ripples {
    /// Each time, on each track: the clips in their order.
    pub along: Vec<(Id, Vec<(Id, Time)>)>,
    pub opened: Vec<(Id, Time)>,
    /// Markers go along.
    pub marks: bool,
    /// Ids from here on are of things that it made.
    pub made: Option<Id>,
    pub rides: HashSet<Id>,
}
impl Went {
    /// It counts from this state on.
    fn from_here(s: &Sequence) -> Went {
        Went { of: counts(s).then(|| places(s)), ..Went::default() }
    }
    /// It is the same record, not only an equal one.
    fn same(&self, o: &Went) -> bool {
        self.of == o.of && Arc::ptr_eq(&self.hand, &o.hand) && Arc::ptr_eq(&self.opened, &o.opened)
    }
    fn from(&self, o: &Went) -> bool {
        self.of == o.of && self.of.is_some()
    }
    /// How far hands have moved it.
    pub(crate) fn hand(&self, id: Id) -> Time {
        get(&self.hand, id)
    }
    /// How much time was opened on a track.
    pub(crate) fn opened(&self, track: Id) -> Time {
        get(&self.opened, track)
    }
    /// Every id that it names.
    pub(crate) fn map_ids(&mut self, up: &dyn Fn(&mut Id)) {
        for t in [&mut self.hand, &mut self.opened] {
            let mut l = t.to_vec();
            l.iter_mut().filter(|x| x.0 != MARKS).for_each(|x| up(&mut x.0));
            if l != **t {
                l.sort_unstable_by_key(|x| x.0);
                *t = Arc::new(l)
            }
        }
    }
}
/// Both count from the same state, so that they can be compared: what a hand did between them is known.
pub(crate) fn known(b: &Sequence, n: &Sequence) -> bool {
    // (tests of what is done without it)
    if cfg!(debug_assertions) && std::env::var_os("POUNCE_TEST_NO_WENT").is_some() {
        return false;
    }
    counts(b) && counts(n) && b.rate == n.rate && b.went.from(&n.went)
}
/// How many clips that came from another track (or are new) are looked for one by one before a table of all clips is made.
const STRAYS: usize = 16;
/// An edit has made `s` of `b`: what lies elsewhere and did not go along with a ripple was moved by a hand.
pub(crate) fn note(b: &Sequence, s: &mut Sequence, r: &Ripples) {
    if !counts(s) || !counts(b) || s.went.of.is_none() {
        s.went = Went::from_here(s);
        return;
    }
    let (mut hand, mut lost): (Vec<(Id, Time)>, bool) = (vec![], false);
    let mut along: Option<HashMap<Id, Time>> = None;
    // (one that came from another track is looked for there; a table of all clips is made only for many of them)
    let (mut all, mut sought): (Option<HashMap<Id, &ClipRef>>, usize) = (None, 0);
    let mut tracks: Vec<(&TrackRef, bool)> = s.tracks().map(|t| (t, true)).collect();
    while let Some((t, quick)) = tracks.pop() {
        let was = b.track(t.id);
        if was.is_some_and(|w| Arc::ptr_eq(w, t)) {
            continue;
        }
        let old = was.map_or(&[][..], |w| &w.clips[..]);
        // (what went along on this track stands in the order of its clips: where it does not any more, or comes from another one, it is looked up)
        let mut lists: Vec<_> = r.along.iter().filter(|l| quick && l.0 == t.id).map(|l| l.1.iter().peekable()).collect();
        let (mut k, mut stray, first) = (0, false, hand.len());
        for c in &t.clips {
            let mut went = match quick {
                true => lists.iter_mut().filter_map(|l| l.next_if(|x| x.0 == c.id)).fold(Time::ZERO, |t, x| t + x.1),
                false => {
                    let all = || r.along.iter().flat_map(|l| &l.1);
                    along.get_or_insert_with(|| { let mut m = HashMap::default(); all().for_each(|x| *m.entry(x.0).or_default() += x.1); m }).get(&c.id).copied().unwrap_or_default()
                }
            };
            // (nearly always the next one of the same track)
            let near = match old.get(k) {
                Some(o) if o.id == c.id => Some(0),
                _ if r.made.is_some_and(|n| c.id >= n) => continue,
                _ => old.get(k..(k + 3).min(old.len())).and_then(|l| l.iter().position(|o| o.id == c.id)),
            };
            let o = match near {
                Some(i) => {
                    lost |= i > 0;
                    k += i + 1;
                    &old[k - 1]
                }
                None => {
                    sought += 1;
                    let o = match sought <= STRAYS && all.is_none() {
                        true => b.find(c.id).map(|x| x.2),
                        false => all.get_or_insert_with(|| b.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect()).get(&c.id).copied(),
                    };
                    match o {
                        Some(o) => {
                            stray = true;
                            o
                        }
                        None => continue,
                    }
                }
            };
            if Arc::ptr_eq(o, c) {
                continue;
            }
            if went.0 != 0 && r.rides.contains(&c.id) {
                went = Time::ZERO
            }
            let d = c.start - o.start - went;
            // (a head that was trimmed: what it shows is where it was)
            if d.0 != 0 && !(c.dur != o.dur && d == c.key_origin - o.key_origin) {
                hand.push((c.id, d))
            }
        }
        lost |= k < old.len();
        if quick && (lists.iter_mut().any(|l| l.peek().is_some()) || stray && !r.along.is_empty()) {
            hand.truncate(first);
            tracks.push((t, false))
        }
    }
    if b.markers.len() != s.markers.len() || b.markers.iter().zip(&s.markers).any(|(x, y)| (x.id, x.t) != (y.id, y.t)) {
        let was: HashMap<Id, Time> = b.markers.iter().map(|m| (m.id, m.t)).collect();
        let by = |m: &Marker| was.get(&m.id).map(|t| (m.id, m.t - *t)).filter(|x| x.1.0 != 0 && (!r.marks || r.rides.contains(&m.id)));
        hand.extend(s.markers.iter().filter_map(by));
        lost = true
    }
    add(&mut s.went.hand, hand);
    add(&mut s.went.opened, r.opened.clone());
    if lost && !s.went.hand.is_empty() {
        let w = s.went.hand.clone();
        s.went.hand = only(s, &w)
    }
}
/// Those of things that are there.
fn only(s: &Sequence, t: &Table) -> Table {
    let there: HashSet<Id> = s.tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).chain(s.markers.iter().map(|m| m.id)).collect();
    match t.iter().all(|x| there.contains(&x.0)) {
        true => t.clone(),
        false => Arc::new(t.iter().filter(|x| there.contains(&x.0)).copied().collect()),
    }
}
/// The same of a whole project, for what did not go through an edit of a timeline (`transaction`), which notes it itself.
pub(crate) fn note_rest(b: &Project, p: &mut Project) {
    let ids: Vec<Id> = p.sequences.changed(&b.sequences).map(|s| s.id).collect();
    // (what has a number that was not given before the edit was made by it: nobody moved it)
    let made = Ripples { made: Some(b.next_id), ..Default::default() };
    for id in ids {
        let Some(s) = p.sequences.get_mut(&id) else { continue };
        match b.sequences.get(&id) {
            Some(b) => if !Arc::ptr_eq(b, s) && b.went.same(&s.went) && moved(b, s) { note(b, Arc::make_mut(s), &made) },
            None => if s.went.of.is_none() { start(s) },
        }
    }
}
/// Something of it lies elsewhere.
fn moved(b: &Sequence, s: &Sequence) -> bool {
    let track = |(x, y): (&TrackRef, &TrackRef)| !Arc::ptr_eq(x, y) && (x.id != y.id || x.clips.len() != y.clips.len() || x.clips.iter().zip(&y.clips).any(|(x, y)| !Arc::ptr_eq(x, y) && (x.id, x.start) != (y.id, y.start)));
    b.gapless != s.gapless || b.tracks().count() != s.tracks().count() || b.tracks().zip(s.tracks()).any(track) || b.markers.len() != s.markers.len() || b.markers.iter().zip(&s.markers).any(|(x, y)| (x.id, x.t) != (y.id, y.t))
}
/// Of a timeline that came of two: it counts as `o` does. `by_hand`: how far `t` has moved something by hand, where its own numbers cannot be compared; `opened`: how much more time there is on a track by `t`;
/// where both have moved something, it lies where `t` has put it (`theirs`), or both did (`adds`).
pub(crate) fn joined([b, o, t]: [&Sequence; 3], s: &mut Sequence, by_hand: &dyn Fn(Id) -> Time, opened: &dyn Fn(Id) -> Time, theirs: &dyn Fn(Id) -> bool, adds: bool) {
    if !counts(s) || o.went.of.is_none() {
        s.went = Went::from_here(s);
        return;
    }
    let (tells, shares) = (known(b, t) && known(o, t), o.went.from(&t.went));
    let things = |s: &Sequence| s.tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).chain(s.markers.iter().map(|m| m.id)).collect::<HashSet<Id>>();
    let ours = things(o);
    let hand = |id: Id| {
        let [hb, ho, ht] = [b, o, t].map(|s| s.went.hand(id));
        let h = match () {
            _ if !ours.contains(&id) => if shares { ht } else { Time::ZERO },
            _ if !tells => ho + by_hand(id),
            _ if ho == hb => ht,
            _ if ht != hb && adds => ho + (ht - hb),
            _ if ht != hb && theirs(id) => ht,
            _ => ho,
        };
        (h.0 != 0).then_some((id, h))
    };
    let mut l: Vec<(Id, Time)> = things(s).into_iter().filter_map(hand).collect();
    l.sort_unstable_by_key(|x| x.0);
    let mut out = Went { of: o.went.of, hand: Arc::new(l), opened: o.went.opened.clone(), text: None };
    add(&mut out.opened, b.tracks().map(|t| t.id).chain([MARKS]).map(|k| (k, opened(k))).collect());
    s.went = out
}
/// The same where what the other one did cannot be told: whatever lies elsewhere than `o` has it was moved by a hand.
pub(crate) fn put_by_hand(o: &Sequence, s: &mut Sequence) {
    s.went = o.went.clone();
    note(o, s, &Ripples::default())
}

// ------------------------------------------------------------------ in a file
// One text, `rel` of a timeline. The name: versions before 11 pass over it without a word wherever it stands, and do not write it (`watch::aside`); anything else that they do not know they keep as it was, also
// when it is not true any more, and refuse to join films that hold it.
//   "<from where it counts> <places> <id>:<frames> … / <track>:<frames> …"
// Ids that follow each other and went as far are one ("12-40:25"). Times between frames end in "f" (flicks). Places: the hash of where everything lies; where it is another one something else has written the file since.
fn write_words(rate: FrameRate, l: &[(Id, Time)], out: &mut String) {
    for run in l.chunk_by(|x, y| x.0 + 1 == y.0 && x.1 == y.1) {
        let ((a, t), b) = (run[0], run[run.len() - 1].0);
        let n = rate.to_frame_round(t);
        out.push_str(&if a == b { format!(" {a}:") } else { format!(" {a}-{b}:") });
        out.push_str(&if rate.from_frame(n) == t { n.to_string() } else { format!("{}f", t.0) })
    }
}
fn read_word(rate: FrameRate, w: &str, out: &mut Vec<(Id, Time)>) -> Option<()> {
    let (ids, n) = w.split_once(':')?;
    let t = match n.strip_suffix('f') {
        Some(f) => Time(f.parse::<i64>().ok().filter(|n| n.unsigned_abs() < 1 << 58)?),
        None => rate.from_frame(n.parse::<i64>().ok().filter(|n| n.unsigned_abs() < 1 << 32)?),
    };
    let (a, b): (Id, Id) = match ids.split_once('-') {
        Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
        None => (ids.parse().ok()?, ids.parse().ok()?),
    };
    // (no file makes this one hold millions of them)
    if b < a || b - a > 1 << 20 || out.len() > 1 << 20 {
        return None;
    }
    out.extend((a..=b).map(|id| (id, t)));
    Some(())
}
impl Went {
    fn words(&self, s: &Sequence, first: &str) -> String {
        let mut out = format!("{} {first}", self.of.map_or("-".into(), |h| format!("{h:x}")));
        write_words(s.rate, &only(s, &self.hand), &mut out);
        if !self.opened.is_empty() {
            out.push_str(" /");
            write_words(s.rate, &self.opened.iter().filter(|x| x.0 == MARKS || s.track(x.0).is_some()).copied().collect::<Vec<_>>(), &mut out)
        }
        out
    }
    fn read(rate: FrameRate, text: &str, first: &str) -> Option<Went> {
        let mut w = text.split(' ');
        let of = match w.next()? {
            "-" => None,
            h => Some(u64::from_str_radix(h, 16).ok()?),
        };
        if w.next()? != first {
            return None;
        }
        let (mut hand, mut opened, mut behind) = (vec![], vec![], false);
        for x in w {
            match x {
                "/" => behind = true,
                _ => read_word(rate, x, if behind { &mut opened } else { &mut hand })?,
            }
        }
        let table = |mut l: Vec<(Id, Time)>| {
            l.sort_unstable_by_key(|x| x.0);
            l.dedup_by_key(|x| x.0);
            Arc::new(l)
        };
        Some(Went { of, hand: table(hand), opened: table(opened), text: None })
    }
    /// Nothing of it is written.
    pub(crate) fn unsaid(&self) -> bool {
        self.text.is_none()
    }
}
/// What a file says of a timeline.
pub(crate) fn for_file(s: &Sequence) -> Option<Went> {
    if !crate::twin::in_file() || !counts(s) || s.went.of.is_none() {
        return None;
    }
    let at = places(s);
    // (read as it is, it is the same)
    if s.went.of == Some(at) && s.went.hand.is_empty() && s.went.opened.is_empty() {
        return None;
    }
    Some(Went { text: Some(s.went.words(s, &format!("{at:x}")).into()), ..Went::default() })
}
/// A timeline that was read has said it.
pub(crate) fn from_file(s: &mut Sequence) {
    if let Some(t) = s.went.text.take() {
        s.went = Went::read(s.rate, &t, &format!("{:x}", places(s))).unwrap_or_else(|| Went::from_here(s))
    }
}
/// A film that was read: timelines of which it says nothing count from here.
pub(crate) fn begin(p: &mut Project) {
    p.sequences.values_mut().filter(|s| s.went.of.is_none()).for_each(start)
}
/// The same of one timeline (read later: `timelines`).
pub(crate) fn begin_one(s: &mut SequenceRef) {
    if s.went.of.is_none() {
        start(s)
    }
}
/// A timeline that is new here.
pub(crate) fn start(s: &mut SequenceRef) {
    if counts(s) {
        let s = Arc::make_mut(s);
        s.went = Went::from_here(s)
    }
}
/// Of a state that is packed (`past`): what hands did, and the rest; and back.
pub(crate) fn keep(s: &Sequence) -> (String, String) {
    let t = s.went.words(s, "-");
    t.split_once(" /").map_or_else(|| (t.clone(), String::new()), |(a, b)| (a.into(), b.into()))
}
pub(crate) fn kept(rate: FrameRate, hands: &[u8], opened: &[u8]) -> Went {
    let text = [hands, b" /", opened].concat();
    std::str::from_utf8(&text).ok().and_then(|t| Went::read(rate, t, "-")).unwrap_or_default()
}
/// Nothing is known of any timeline, as of a film that a version before has saved, for tests.
#[doc(hidden)]
pub fn forget(p: &mut Project) {
    p.sequences.values_mut().for_each(|s| Arc::make_mut(s).went = Went::default())
}
/// What a timeline says of it, for tests: "<id>:<frames> … / <track>:<frames> …"; None: nothing is known.
#[doc(hidden)]
pub fn said(s: &Sequence) -> Option<String> {
    s.went.of.map(|_| s.went.words(s, "").split_once(' ').map_or(String::new(), |x| x.1.trim().to_string()))
}
impl serde::Serialize for Went {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.text.as_deref().unwrap_or_default())
    }
}
impl<'de> serde::Deserialize<'de> for Went {
    /// What cannot be read says nothing.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Went, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(Went { text: v.as_str().map(Into::into), ..Went::default() })
    }
}
