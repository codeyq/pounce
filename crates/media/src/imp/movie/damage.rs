//! What is wrong with a file, as data: samples that cannot be read (errors, asked for again after a moment) and samples that cannot be decoded
//! (everything that depends on them is marked, a neighbour stands in for what has no picture at all).
use super::*;
use crate::Damage;

/// After a reading error a sample counts as unreadable for this long; then it is tried again.
const RETRY: Duration = Duration::from_secs(1);
/// Data counts as damaged when it failed so often, each time in a decoder made after the failure before, over at least this time, and other
/// samples were decoded by such decoders meanwhile.
const TRIES: u8 = 3;
const SPAN: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 1000 });
/// Where there is nothing else to decode, longer.
const TRIES_ALONE: u8 = 5;
const SPAN_ALONE: Duration = Duration::from_millis(if cfg!(test) { 900 } else { 4000 });
/// A failure that moves (the decoder does not always notice at the same sample): so often, this near to each other, in the same time, and no
/// decoder got past the place meanwhile.
const TRIES_MOVING: u8 = 4;
const NEAR: u32 = 4;
/// Attempts at a frame with decoders that do not answer.
pub(super) const STALLS: u8 = 2;

pub(super) struct Bad {
    /// Samples before this one may depend on the bad one.
    end: u32,
    /// Failures that count.
    pub(super) tries: u8,
    /// Those that do not.
    idle: u32,
    first: Instant,
    last: Instant,
    /// Not tried before.
    pub(super) next: Instant,
    /// Decoders up to this number are not made anew: at the first failure, and at the last.
    from: u64,
    mark: u64,
    pub(super) status: i32,
    /// Nothing depends on it.
    leaf: bool,
    /// It is the data.
    proven: bool,
    /// That was seen in a place (up to this sample) where decoders failed at one sample or another: one of them decoded is not the whole place.
    moves: Option<u32>,
}
/// Failures in a group of pictures that depend on each other, as long as no decoder got past all of them.
pub(super) struct Place {
    low: u32,
    high: u32,
    tries: u8,
    first: Instant,
    from: u64,
    mark: u64,
}
pub(super) struct Unread {
    at: Instant,
    fault: Fault,
    text: String,
}
#[derive(Default)]
pub(super) struct Troubles {
    /// By decode-order sample.
    bad: BTreeMap<u32, Bad>,
    /// By the first sample of the group.
    places: BTreeMap<u32, Place>,
    /// (decoder, group) with a failure of something that others depend on.
    stumbled: BTreeSet<(u64, u32)>,
    unread: BTreeMap<u32, Unread>,
    /// Frames whose decoder did not answer.
    pub(super) stalls: HashMap<i64, u8>,
}
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Verdict {
    Sound,
    /// Decode it again first.
    Doubtful,
    Damaged,
}
impl Troubles {
    pub(super) fn unread(&mut self, sample: u32, fault: Fault, text: String) {
        if self.unread.len() > 1024 {
            self.unread.clear()
        }
        self.unread.insert(sample, Unread { at: Instant::now(), fault, text });
    }
    /// Nothing is known against this file.
    pub(super) fn none(&self) -> bool {
        self.bad.is_empty() && self.places.is_empty() && self.unread.is_empty() && self.stalls.is_empty()
    }
    /// Something failed and it is not known yet what it is.
    pub(super) fn doubtful(&self) -> bool {
        self.bad.values().any(|b| !b.proven)
    }
    /// A stalled frame that must not be tried again.
    pub(super) fn hopeless(&self, frame: i64) -> bool {
        self.stalls.get(&frame).is_some_and(|n| *n >= STALLS)
    }
}
impl Inner {
    /// Why samples `first..=target` cannot be had right now, if one of them could not be read a moment ago.
    pub(super) fn unreadable(&self, st: &State, start: u32, target: u32) -> Option<MediaError> {
        let from = if self.t.intra() { target } else { start };
        let u = st.troubles.unread.range(from..=target.max(from)).map(|x| x.1).find(|u| u.at.elapsed() < RETRY)?;
        let text = match u.fault {
            Fault::Unreadable => format!("{} cannot be read: {}", self.t.path.display(), u.text),
            _ => u.text.clone(),
        };
        Some(MediaError::new(u.fault, text))
    }
    /// The same for a frame.
    pub(super) fn unreadable_frame(&self, st: &State, frame: i64) -> Option<MediaError> {
        if st.troubles.unread.is_empty() {
            return None;
        }
        let s = self.t.sample_of(frame.max(self.t.first_decodable()));
        self.unreadable(st, self.t.start_for(s), s)
    }
    pub(super) fn verdict(&self, st: &State, sample: u32) -> Verdict {
        let of = |b: &Bad| if b.proven { Verdict::Damaged } else { Verdict::Doubtful };
        if st.troubles.bad.is_empty() {
            return Verdict::Sound;
        }
        if let Some((_, b)) = st.troubles.bad.range(..=sample).rev().find(|(_, b)| sample < b.end) {
            return of(b);
        }
        // leading pictures of the sync sample behind damage need what is before it
        let sync = self.t.sync_at(sample);
        if sync < sample && self.t.samples[sample as usize].pts < self.t.samples[sync as usize].pts {
            if let Some((_, b)) = st.troubles.bad.range(..sync).rev().find(|(_, b)| b.end == sync) {
                return of(b);
            }
        }
        Verdict::Sound
    }
    /// A sample was decoded: earlier trouble with it was not its data.
    pub(super) fn healed(&self, st: &mut State, sample: u32, decoder: u64) {
        if st.troubles.bad.is_empty() && st.troubles.places.is_empty() {
            return;
        }
        let group = self.t.sync_at(sample);
        let me = Some((self.id, group));
        if let Some(p) = st.troubles.places.get(&group).filter(|p| sample > p.high && !st.troubles.stumbled.contains(&(decoder, group))) {
            // past the whole place
            let low = p.low;
            st.troubles.places.remove(&group);
            if st.troubles.bad.get(&low).is_some_and(|b| b.moves.is_some()) {
                let b = st.troubles.bad.remove(&low).unwrap();
                service::shake(me);
                self.forget(low, b.end)
            }
        }
        if st.troubles.bad.get(&sample).is_some_and(|b| b.moves.is_none()) {
            let b = st.troubles.bad.remove(&sample).unwrap();
            if b.tries > 0 {
                service::shake(me)
            }
            self.forget(sample, b.end)
        }
    }
    /// The decoder failed on a sample in front of this one, in the same group of pictures: whether it is right nobody knows.
    pub(super) fn behind_failure(&self, st: &State, t: &Tag) -> bool {
        !self.t.intra() && st.tainted.range((t.decoder, self.t.sync_at(t.sample))..(t.decoder, t.sample)).next().is_some()
    }
    /// A sample that is (or may be) bad and that nothing depends on: it is only decoded for its own sake.
    pub(super) fn hurt(&self, st: &State, sample: u32) -> bool {
        st.troubles.bad.get(&sample).is_some_and(|b| b.leaf)
    }
    /// What is in doubt on the way from `start` to a sample.
    pub(super) fn doubt<'a>(&self, st: &'a State, start: u32, sample: u32) -> Option<&'a Bad> {
        let from = if self.t.intra() { sample } else { start };
        st.troubles.bad.range(from..=sample.max(from)).map(|x| x.1).find(|b| !b.proven && sample < b.end)
    }
    /// Decoders up to this number must not be used to decode from `start` to a sample: one made anew is what tells.
    pub(super) fn stale(&self, st: &State, start: u32, sample: u32) -> Option<u64> {
        self.doubt(st, start, sample).map(|b| b.mark)
    }
    /// Another sample that a new decoder has to get first, to see whether it works at all: where the one in doubt is the first it gets.
    pub(super) fn witness(&self, st: &State, start: u32, sample: u32) -> Option<u32> {
        let (at, b) = st.troubles.bad.range(start..=sample).find(|(_, b)| !b.proven && sample < b.end)?;
        if st.works > b.from || (*at != start && !self.t.intra()) {
            return None;
        }
        let good = |k: &u32| *k != *at && !st.troubles.bad.range(..=*k).next_back().is_some_and(|(_, b)| *k < b.end);
        if self.t.intra() {
            let n = self.t.samples.len() as u32;
            return (1..=64).flat_map(|d| [at.checked_sub(d), at.checked_add(d).filter(|k| *k < n)]).flatten().find(good);
        }
        let before = at.checked_sub(1).map(|k| self.t.sync_at(k)).filter(good);
        before.or_else(|| Some(self.t.next_sync(*at)).filter(|k| (*k as usize) < self.t.samples.len()).filter(good))
    }
    /// What a sample depends on is (or may be) bad: it fails for that, whatever decoder has it.
    fn consequence(&self, st: &State, sample: u32) -> bool {
        if st.troubles.bad.range(..sample).rev().any(|(_, b)| sample < b.end) {
            return true;
        }
        // leading pictures of the sync sample behind it
        let sync = self.t.sync_at(sample);
        sync < sample
            && self.t.samples[sample as usize].pts < self.t.samples[sync as usize].pts
            && st.troubles.bad.range(..sync).rev().any(|(_, b)| b.end == sync)
    }
    /// A sample was not decoded. `leaf`: nothing depends on it. `decoder`: the number of the one that failed.
    pub(super) fn spoiled(&self, st: &mut State, sample: u32, leaf: bool, cursor: u32, decoder: u64, status: i32) {
        let group = self.t.sync_at(sample);
        if !leaf && decoder != 0 {
            st.troubles.stumbled.insert((decoder, group));
            if st.troubles.stumbled.len() > 1024 {
                st.troubles.stumbled.pop_first();
            }
        }
        let replace = |st: &mut State| {
            if !st.broken.contains(&cursor) {
                st.broken.push(cursor)
            }
        };
        let newest = st.decoders;
        if self.consequence(st, sample) {
            // only other decoders failed at what is in front of it, as far as is known: the answer of this one may still come, or have come
            let first = decoder != 0 && st.tainted.range((decoder, 0)..=(decoder, u32::MAX)).next().is_none();
            let doubtful = st.troubles.bad.range(group..sample).any(|(_, b)| sample < b.end && !b.leaf && !b.proven);
            if first && doubtful && !leaf && !self.t.intra() {
                if let Some(at) = self.moved(st, group, sample, decoder, newest) {
                    return self.certain(st, at, self.t.next_sync(sample), status);
                }
                replace(st)
            }
            return;
        }
        if st.troubles.bad.get(&sample).is_some_and(|b| b.proven) {
            // the same again; what is behind it has another decoder
            return if leaf {
                replace(st)
            };
        }
        // a decoder that failed once fails on sound data behind that as well: its first failure is all that it tells
        let first = decoder == 0 || st.tainted.range((decoder, 0)..=(decoder, u32::MAX)).next().is_none();
        st.tainted.insert((decoder, sample));
        if st.tainted.len() > 4096 {
            st.tainted.pop_first();
        }
        let end = if leaf || self.t.intra() { sample + 1 } else { self.t.next_sync(sample) };
        let (now, works) = (Instant::now(), st.works);
        let new = Bad {
            end,
            tries: 0,
            idle: 0,
            first: now,
            last: now,
            next: now,
            from: newest,
            mark: newest,
            status,
            leaf,
            proven: false,
            moves: None,
        };
        let b = st.troubles.bad.entry(sample).or_insert(new);
        b.status = status;
        // what a decoder says that failed before, or was made before the last failure, is nothing new; it is tried again all the same, later
        if !first || (b.tries > 0 && decoder != 0 && decoder <= b.mark) {
            b.idle = b.idle.saturating_add(1);
            b.next = now + service::pause(b.idle);
            self.forget(sample, end);
            return replace(st);
        }
        // not while the decoders of the process are in trouble: it has to fail again and again when they are not
        if b.tries == 0 || service::shaken_since(b.first, (self.id, group)) {
            (b.first, b.from, b.tries) = (now, newest, 0);
        }
        b.tries = b.tries.saturating_add(1);
        (b.last, b.mark) = (now, newest);
        let span = b.last - b.first;
        // once it looks like the data, the last try is as early as it can be
        b.next = match b.tries.saturating_add(1) >= TRIES && works > b.from {
            true => (b.first + SPAN).max(now + service::pause(1)),
            false => now + service::pause(b.tries as u32),
        };
        b.proven = b.tries >= TRIES && span >= SPAN && works > b.from;
        // not decoded by the system: there is nothing that could fail but the data
        b.proven |= decoder == 0;
        b.proven |= b.tries >= TRIES_ALONE && span >= SPAN_ALONE && works <= b.from && service::blame(status) == service::Blame::Data;
        let proven = b.proven;
        // once 34, once 35: the group is bad from the first of them on
        let moved = if proven || leaf || self.t.intra() { None } else { self.moved(st, group, sample, decoder, newest) };
        if let Some(at) = moved {
            return self.certain(st, at, end, status);
        }
        if !proven || leaf {
            replace(st)
        }
        // pictures that came from it before anybody knew
        self.forget(sample, end)
    }
    /// A place is bad: everything from its first sample on.
    fn certain(&self, st: &mut State, (low, high): (u32, u32), end: u32, status: i32) {
        let (now, newest) = (Instant::now(), st.decoders);
        st.troubles.bad.retain(|k, b| b.leaf || !(low..end).contains(k));
        let moves = Some(high);
        let all = Bad {
            end,
            tries: TRIES,
            idle: 0,
            first: now,
            last: now,
            next: now,
            from: newest,
            mark: newest,
            status,
            leaf: false,
            proven: true,
            moves,
        };
        st.troubles.bad.insert(low, all);
        self.forget(low, end)
    }
    /// A failure, counted for the place it is in: the first and the last sample when that is certain now.
    fn moved(&self, st: &mut State, group: u32, sample: u32, decoder: u64, newest: u64) -> Option<(u32, u32)> {
        let now = Instant::now();
        let fresh = || Place { low: sample, high: sample, tries: 0, first: now, from: newest, mark: 0 };
        let works = st.works;
        let t = &mut st.troubles;
        if t.places.len() > 256 {
            t.places.clear()
        }
        let p = t.places.entry(group).or_insert_with(fresh);
        if sample.max(p.high) - sample.min(p.low) > NEAR || service::shaken_since(p.first, (self.id, group)) {
            *p = fresh()
        }
        // one that was made before the last of them tells nothing new
        if p.tries > 0 && decoder <= p.mark {
            return None;
        }
        (p.low, p.high) = (p.low.min(sample), p.high.max(sample));
        p.tries = p.tries.saturating_add(1);
        p.mark = newest;
        if p.low == p.high {
            return None;
        }
        // all of them have the same turn
        let span = now - p.first;
        let next = match p.tries.saturating_add(1) >= TRIES_MOVING && works > p.from {
            true => (p.first + SPAN).max(now + service::pause(1)),
            false => now + service::pause(p.tries as u32),
        };
        for (_, b) in t.bad.range_mut(p.low..=p.high) {
            b.next = next
        }
        (p.tries >= TRIES_MOVING && span >= SPAN && works > p.from).then_some((p.low, p.high))
    }
    /// Samples `from..end`, and the leading pictures of the sync sample behind them.
    fn reach(&self, from: u32, end: u32) -> Vec<u32> {
        let s = &self.t.samples;
        let sync = s.get(end as usize).filter(|e| e.sync && end > from + 1);
        let lead = sync.map(|e| {
            let next = s[end as usize + 1..].iter().enumerate().take_while(|x| !x.1.sync).take(64);
            next.filter(|x| x.1.pts < e.pts).map(|x| end + 1 + x.0 as u32).collect::<Vec<u32>>()
        });
        (from..end).chain(lead.into_iter().flatten()).collect()
    }
    /// Cached pictures of samples `from..end`, and of the leading pictures behind `end`, are worth nothing.
    fn forget(&self, from: u32, end: u32) {
        for k in self.reach(from, end) {
            if let Some(f) = self.t.pres.get(k as usize).filter(|f| **f >= 0) {
                cache().remove(self.id, *f as i64)
            }
        }
    }
    /// The last frame in front of what is bad on the way from `start` to a sample.
    pub(super) fn last_sound(&self, st: &State, start: u32, sample: u32) -> Option<i64> {
        let bad = *st.troubles.bad.range(start..=sample).next()?.0;
        let frame = |k: u32| self.t.pres.get(k as usize).map(|f| *f as i64).filter(|f| *f >= 0);
        let this = frame(sample)?;
        (start.max(bad.saturating_sub(16))..bad).filter_map(frame).filter(|f| *f < this).max()
    }
    /// Something to look at instead of a frame without a picture: the one before it, what came before the damage, the next one, anything, or
    /// black. None when nothing can be made.
    pub(super) fn stand_in(&self, st: &State, frame: i64) -> Option<FrameRef> {
        let s = self.t.sample_of(frame);
        let at = |i: i64| cache().peek(self.id, i);
        let prev = (1..=6)
            .find_map(|d| at(frame - d))
            .or_else(|| self.last_sound(st, self.t.start_for(s), s).and_then(at))
            .or_else(|| (1..=16).find_map(|d| at(frame - d).or_else(|| at(frame + d))))
            .map(|f| f.pb.clone());
        let prev = prev.or_else(|| st.last_good.as_ref().map(|g| g.1.clone())).or_else(|| {
            let r = &self.t.runs[self.t.run_of(self.t.sample_of(frame))];
            let (w, h) = r.proto.coded;
            format::black(r.chosen.load(Relaxed), w, h).ok()
        });
        let mut f = self.make(prev?, frame).ok()?;
        f.concealed = true;
        Some(Arc::new(f))
    }
    pub(super) fn damage(&self) -> Vec<Damage> {
        let st = self.st.lock();
        let mut v: Vec<(i64, Fault)> = vec![];
        for (from, b) in st.troubles.bad.iter().filter(|(_, b)| b.proven) {
            let hit = if b.leaf { vec![*from] } else { self.reach(*from, b.end) };
            v.extend(hit.into_iter().filter_map(|s| self.t.pres.get(s as usize)).filter(|f| **f >= 0).map(|f| (*f as i64, Fault::Damaged)));
        }
        for (from, _) in st.troubles.unread.iter().filter(|(_, u)| u.at.elapsed() < RETRY * 30) {
            let end = if self.t.intra() { from + 1 } else { self.t.next_sync(*from) };
            v.extend((*from..end).filter_map(|s| self.t.pres.get(s as usize)).filter(|f| **f >= 0).map(|f| (*f as i64, Fault::Unreadable)));
        }
        drop(st);
        v.sort_unstable_by_key(|x| x.0);
        v.dedup_by_key(|x| x.0);
        let mut out: Vec<Damage> = vec![];
        for (f, fault) in v {
            match out.last_mut() {
                Some(d) if d.to == f && d.fault == fault => d.to = f + 1,
                _ => out.push(Damage { from: f, to: f + 1, fault }),
            }
        }
        out
    }
}
