//! The scheduler thread: picks the most urgent sample and the cursor that gets there soonest.
use super::cursor::{Cursor, Job};
use super::thin::BEFORE;
use super::*;

/// What lies in front of a frame that is looked at is made when it was looked at for so long.
const PAUSE: Duration = Duration::from_millis(250);

enum Pick {
    Submit(Job),
    /// Something changed without decoding: look again.
    Again,
    Wait,
}
impl Inner {
    pub(super) fn run(self: Arc<Self>) {
        let mut cursors: Vec<Cursor> = vec![];
        let (mut idle, mut kept) = (Instant::now(), Instant::now());
        let mut panics = 0;
        loop {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                pn_gpu::autorelease(|| self.step(&mut cursors, &mut idle, &mut kept))
            }));
            match r {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => {
                    // never leave callers waiting on a dead scheduler
                    panics += 1;
                    loge!("media", "{}: internal error in the decode scheduler", self.t.path.display());
                    let mut st = self.st.lock();
                    let w: Vec<Waiter> = st.reqs.drain(..).flat_map(|r| r.waiters).collect();
                    st.streams.clear();
                    st.flying.clear();
                    st.tags.clear();
                    self.note_interactive(&mut st);
                    if panics > 3 {
                        st.running = false
                    }
                    drop(st);
                    for c in cursors.drain(..) {
                        self.give_back(c.dec)
                    }
                    finish(w, Err(MediaError::new(Fault::Decoder, "internal error while decoding")));
                    if panics > 3 {
                        break;
                    }
                }
            }
        }
        for c in cursors {
            self.give_back(c.dec)
        }
    }
    fn step(self: &Arc<Self>, cursors: &mut Vec<Cursor>, idle: &mut Instant, kept: &mut Instant) -> bool {
        let mut st = self.st.lock();
        if st.closed {
            st.running = false;
            return false;
        }
        if kept.elapsed() > ROUND {
            st.clock += kept.elapsed().min(ROUND * 2);
            *kept = Instant::now();
            self.housekeeping(&mut st, cursors)
        }
        while let Some(id) = st.broken.pop() {
            self.retire(&mut st, cursors, id, false)
        }
        let pick = self.pick(&mut st, cursors);
        match pick {
            Pick::Submit(job) => {
                *idle = Instant::now();
                drop(st);
                if !self.advance(cursors, job) {
                    // a decoder has to end first; those of other files do not tell
                    self.cv.wait_for(&mut self.st.lock(), Duration::from_millis(5));
                }
                true
            }
            Pick::Again => true,
            Pick::Wait => {
                let busy = !st.tags.is_empty() || !st.reqs.is_empty() || !st.streams.is_empty();
                if busy {
                    *idle = Instant::now()
                }
                // decoders of other files that end do not tell
                let barred = busy && cursors.iter().any(|c| c.barred.is_some());
                let r = self.cv.wait_for(
                    &mut st,
                    Duration::from_millis(if barred {
                        5
                    } else if busy {
                        100
                    } else {
                        400
                    }),
                );
                if !r.timed_out() {
                    return true;
                }
                // an open file keeps its volume from being ejected
                if idle.elapsed() > Duration::from_secs(2) && !busy {
                    self.t.release()
                }
                if idle.elapsed() > Duration::from_secs(6)
                    && st.reqs.is_empty()
                    && st.streams.is_empty()
                    && st.tags.is_empty()
                    && !st.closed
                {
                    st.running = false;
                    st.last_good = None;
                    return false;
                }
                true
            }
        }
    }
    /// Give up on a cursor: its outstanding frames go back to "not decoded". `stuck`: the decoder does not answer; frames that this happens to
    /// more than once are errors.
    fn retire(self: &Arc<Self>, st: &mut State, cursors: &mut Vec<Cursor>, id: u32, stuck: bool) {
        let k = cursors.iter().position(|c| c.id == id);
        let dead: Vec<(u64, Tag)> = st.tags.iter().filter(|(_, t)| t.cursor == id).map(|(k, t)| (*k, *t)).collect();
        for (k, t) in dead {
            st.tags.remove(&k);
            st.given_up.insert(k, (t.decoder, t.sample));
            if st.given_up.len() > 1024 {
                st.given_up.pop_first();
            }
            if t.output {
                st.flying.remove(&t.frame);
            }
            if t.output && stuck {
                *st.troubles.stalls.entry(t.frame).or_default() += 1;
            }
        }
        // what waited for them is decoded again as well
        let State { early, flying, .. } = st;
        early.retain(|e| {
            if e.0.cursor == id && e.0.output {
                flying.remove(&e.0.frame);
            }
            e.0.cursor != id
        });
        st.delivered.remove(&id);
        if stuck {
            let why = MediaError::new(Fault::Unavailable, format!("the decoder of {} does not answer", self.t.path.display()));
            let mut k = 0;
            while k < st.reqs.len() {
                if st.troubles.hopeless(st.reqs[k].frame) { finish(st.reqs.swap_remove(k).waiters, Err(why.clone())) } else { k += 1 }
            }
            self.note_interactive(st);
        }
        // decoders that were passed on are ending already
        let Some(k) = k else { return };
        self.give_back(cursors.remove(k).dec);
        if !self.recovered.swap(true, Relaxed) {
            logw!("media", "{}: a decoder failed; another one takes over", self.t.path.display())
        }
    }
    fn housekeeping(self: &Arc<Self>, st: &mut State, cursors: &mut Vec<Cursor>) {
        let gone: Vec<u64> = st.streams.iter().filter(|s| s.seen.elapsed() > STREAM_TTL).map(|s| s.id).collect();
        for id in gone {
            self.drop_stream(st, id)
        }
        let State { delivered, tags, .. } = st;
        delivered.retain(|id, _| cursors.iter().any(|c| c.id == *id) || tags.values().any(|t| t.cursor == *id));
        // a decoder that has work and gives nothing back (one that is merely slow does)
        let silent = |t: &Tag| st.clock - t.at.max(st.delivered.get(&t.cursor).copied().unwrap_or(t.at)) > watchdog();
        if let Some(id) = st.tags.values().find(|t| silent(t)).map(|t| t.cursor) {
            self.retire(st, cursors, id, true)
        }
        // what waits in vain: none of the decoders that have to end first did
        let mut k = 0;
        while k < st.reqs.len() {
            if st.reqs[k].barred.is_some_and(|b| st.clock - b.0 > watchdog() && self.in_vain(&b)) {
                let why = format!("the decoder of {} does not end", self.t.path.display());
                finish(st.reqs.swap_remove(k).waiters, Err(MediaError::new(Fault::Unavailable, why)))
            } else {
                k += 1
            }
        }
        self.note_interactive(st);
        let mut k = 0;
        while k < cursors.len() {
            let c = &cursors[k];
            let live = c.owner.is_some_and(|o| st.stream(o).is_some());
            if !live && st.inflight(c.id) == 0 && c.used.elapsed() > Duration::from_secs(4) {
                self.give_back(cursors.remove(k).dec)
            } else {
                k += 1
            }
        }
    }
    fn pick(&self, st: &mut State, cursors: &mut Vec<Cursor>) -> Pick {
        if st.backoff.is_some_and(|t| t > Instant::now()) && !st.reqs.iter().any(|r| r.prio == Priority::Interactive) {
            return Pick::Wait;
        }
        // requests nobody waits for any more, and those for data that could not be read a moment ago
        for r in st.reqs.iter_mut() {
            r.waiters.retain(|w| !w.dead())
        }
        st.reqs.retain(|r| !r.waiters.is_empty());
        let mut k = 0;
        while k < st.reqs.len() {
            match self.unreadable_frame(st, st.reqs[k].frame) {
                Some(e) => finish(st.reqs.swap_remove(k).waiters, Err(e)),
                None => k += 1,
            }
        }
        // stale scrubs: an unblocked interactive request that newer ones have overtaken for a while
        let newest = st.reqs.iter().filter(|r| r.prio == Priority::Interactive).map(|r| r.seq).max().unwrap_or(0);
        let mut k = 0;
        let mut dropped = vec![];
        while k < st.reqs.len() {
            let r = &st.reqs[k];
            if r.prio == Priority::Interactive
                && r.seq < newest
                && !r.needed()
                && r.at.elapsed() > Duration::from_millis(500)
                && !st.flying.contains(&r.frame)
            {
                dropped.extend(st.reqs.swap_remove(k).waiters)
            } else {
                k += 1
            }
        }
        if !dropped.is_empty() {
            finish(dropped, cancelled("superseded by a newer request"))
        }
        let mut k = 0;
        while k < st.reqs.len() {
            let i = st.reqs[k].frame;
            match self.cached(i) {
                Some(f) => finish(st.reqs.swap_remove(k).waiters, Ok(f)),
                None => k += 1,
            }
        }
        self.tell_unavailable(st);
        self.note_interactive(st);
        if st.outage.as_ref().is_some_and(|o| o.next > Instant::now()) {
            return Pick::Wait;
        }
        // background needs keep their share while somebody plays the same file
        st.turn += 1;
        if st.turn.is_multiple_of(4)
            && st.reqs.iter().any(|r| r.prio == Priority::Background && r.needed() && r.born.elapsed() > Duration::from_millis(300))
        {
            if let Some(Pick::Submit(j)) = self.pick_request(st, cursors, Priority::Background) {
                return Pick::Submit(j);
            }
        }
        // the group that somebody looks about in, and the looks, take turns; a look that it comes to sooner by itself has only to wait for it
        if (st.turn.is_multiple_of(2) || self.look_by_group(st, cursors))
            && let Some(j) = self.pick_about(st, cursors, false)
        {
            return Pick::Submit(j);
        }
        match self.pick_request(st, cursors, Priority::Interactive) {
            Some(Pick::Wait) => return self.pick_about(st, cursors, false).map_or(Pick::Wait, Pick::Submit),
            Some(p) => return p,
            None => {}
        }
        if let Some(p) = self.pick_stream(st, cursors) {
            return p;
        }
        if let Some(p) = self.pick_request(st, cursors, Priority::Prefetch) {
            return p;
        }
        if let Some(p) = self.pick_request(st, cursors, Priority::Background) {
            return p;
        }
        if let Some(j) = self.pick_about(st, cursors, true) {
            return Pick::Submit(j);
        }
        self.pick_before(st, cursors).unwrap_or(Pick::Wait)
    }
    /// The frames in front of one that somebody looks at, as far as they were left out on the way there: when there is nothing else to do. (Whoever
    /// goes on stepping back has a window.)
    fn pick_before(&self, st: &mut State, cursors: &mut Vec<Cursor>) -> Option<Pick> {
        let b = st.before?;
        if !self.thins() || !st.troubles.none() {
            st.before = None;
            return None;
        }
        if attended() || st.tags.len() >= 4 || b.since.elapsed() < PAUSE {
            return None;
        }
        let way = |f: i64| self.t.start_for(self.t.sample_of(f));
        let missing = |f: &i64| !cache().contains(self.id, *f) && !st.flying.contains(f);
        let (from, last) = match b.part {
            Some(p) => p,
            None => {
                let mut all = (b.frame - BEFORE).max(self.t.first_decodable())..b.frame;
                let Some(last) = all.clone().rev().find(missing) else {
                    st.before = None;
                    return None;
                };
                (all.find(|f| way(*f) == way(last))?, last)
            }
        };
        // what is left of them (what is under way is not)
        let samples: Vec<u32> = (from..=last).filter(missing).map(|f| self.t.sample_of(f)).collect();
        let (Some(first), Some(target)) = (samples.iter().min().copied(), samples.iter().max().copied()) else {
            st.before = None;
            return None;
        };
        let start = way(last);
        // it does not come
        if b.turns > target - start + 8 {
            st.before = None;
            return None;
        }
        let cur = self.choose(st, cursors, first, start, None, false);
        st.before = Some(Before { part: Some((from, last)), turns: b.turns + 1, ..b });
        Some(Pick::Submit(Job { cur, start, first, target, keep: NONE, whole: (from, last) }))
    }
    fn pick_request(&self, st: &mut State, cursors: &mut Vec<Cursor>, prio: Priority) -> Option<Pick> {
        let mut order: Vec<usize> =
            (0..st.reqs.len()).filter(|k| st.reqs[*k].prio == prio && !st.flying.contains(&st.reqs[*k].frame)).collect();
        // needs first (oldest first), then the newest asynchronous request; batch work in arrival order
        order.sort_by_key(|k| {
            let r = &st.reqs[*k];
            let b = r.needed();
            (!b, if b || prio != Priority::Interactive { r.seq } else { u64::MAX - r.seq })
        });
        let cap = if prio == Priority::Interactive || !attended() { 12 } else { 5 };
        let mut blocked = false;
        for k in order {
            let frame = st.reqs[k].frame.max(self.t.first_decodable());
            if st.flying.contains(&frame) {
                continue;
            }
            let s = self.t.sample_of(frame);
            let start = self.t.start_for(s);
            if self.too_early(st, start, s) {
                blocked = true;
                continue;
            }
            if prio == Priority::Interactive && self.group_comes_to(st, cursors, start, s) {
                // (it is looked at, like any other)
                if st.last_target.0 != frame {
                    st.last_target = (frame, 0);
                    st.about.looked(start, frame, Instant::now())
                }
                blocked = true;
                continue;
            }
            let cur = self.choose(st, cursors, s, start, None, prio != Priority::Interactive);
            if self.barred(&cursors[cur], start, s) {
                let clock = st.clock;
                let r = &mut st.reqs[k];
                r.barred = r.barred.filter(|b| self.in_vain(b)).or(Some((clock, self.ended.load(Relaxed), exec::done())));
                blocked = true;
                continue;
            }
            if st.inflight(cursors[cur].id) >= cap {
                blocked = true;
                if prio == Priority::Interactive { break } else { continue }
            }
            // stepping backwards: keep the whole run-up, it is needed next
            if st.last_target.0 != frame {
                // (0: not back)
                let back = if st.last_target.0 > frame { st.last_target.0 - frame } else { 0 };
                st.last_target = (frame, back);
                if prio == Priority::Interactive {
                    st.about.looked(start, frame, Instant::now());
                    st.before = (back == 0 || back > 48).then(|| Before { frame, since: Instant::now(), part: None, turns: 0 })
                }
            }
            let back = (1..=48).contains(&st.last_target.1);
            let allow = cache().allowance(self.frame_bytes.load(Relaxed), 1).min(96);
            let mut keep = (if back { frame - allow } else { frame - BEFORE }, frame + 12);
            // the second time through damage: the picture in front of it stands in for what has none
            if let Some(good) = self.last_sound(st, start, s) {
                keep.0 = keep.0.min(good)
            }
            // a step, not a seek that happens to go back
            let whole = if back && st.last_target.1 <= BEFORE + 2 { (frame - BEFORE, frame) } else { NONE };
            return Some(Pick::Submit(Job { cur, start, first: s, target: s, keep, whole }));
        }
        blocked.then_some(Pick::Wait)
    }
    /// Nothing that it waits for has ended since: its own decoders, or any when those are not what is in the way.
    fn in_vain(&self, b: &(Duration, usize, u64)) -> bool {
        b.1 == self.ended.load(Relaxed) && (self.ending.load(Relaxed) >= ENDING || b.2 == exec::done())
    }
    /// A cursor cannot go on towards a sample because decoders have to end first.
    pub(super) fn barred(&self, c: &Cursor, start: u32, s: u32) -> bool {
        let Some(p) = c.barred else { return false };
        let there = if self.t.intra() { self.t.run_of(s) != c.run } else { c.valid && c.pos == p && (start..=s).contains(&p) };
        there && (self.ending.load(Relaxed) >= ENDING || !exec::room())
    }
    /// Cached frame; frames before the first decodable picture repeat it.
    pub(super) fn cached(&self, i: i64) -> Option<FrameRef> {
        if let Some(f) = cache().peek(self.id, i) {
            return Some(f);
        }
        if i >= self.t.first_decodable() {
            return None;
        }
        let f = cache().peek(self.id, self.t.first_decodable())?;
        let mut f = self.make(f.pb.clone(), i).ok()?;
        f.concealed = true;
        let f = Arc::new(f);
        cache().insert(self.id, i, f.clone());
        Some(f)
    }
    /// Frames a stream needs, most urgent first.
    fn stream_frames<'a>(&'a self, s: &'a Stream) -> Box<dyn Iterator<Item = i64> + 'a> {
        let n = self.t.frames();
        if s.shuttle {
            let mut last = -1;
            return Box::new((0..=s.ahead).map(move |k| s.next + k * s.step * s.dir).take_while(move |f| (0..n).contains(f)).filter_map(
                move |f| {
                    let g = self.t.sync_frame(f, false)?;
                    if g == last {
                        None
                    } else {
                        last = g;
                        Some(g)
                    }
                },
            ));
        }
        if s.dir > 0 {
            return Box::new((0..=s.ahead).map(move |k| s.next + k * s.step).take_while(move |f| *f < n));
        }
        if s.step > 1 {
            return Box::new((0..=s.ahead).map(move |k| s.next - k * s.step).take_while(|f| *f >= 0));
        }
        Box::new((s.lo..=s.hi).rev())
    }
    pub(super) fn wants(&self, s: &Stream, f: i64) -> bool {
        if f < s.lo || f > s.hi {
            return false;
        }
        if s.shuttle {
            return self.t.samples[self.t.sample_of(f) as usize].sync;
        }
        s.step == 1 || (f - s.next) % s.step == 0 || (s.dir > 0 && f > s.next + s.ahead * s.step)
    }
    fn pick_stream(&self, st: &mut State, cursors: &mut Vec<Cursor>) -> Option<Pick> {
        // (for a render, lead in frames, stream index, first missing frame)
        let mut need: Vec<(bool, i64, usize, i64)> = vec![];
        for (k, s) in st.streams.iter().enumerate() {
            let mut lead = -1;
            let m = cache().first_missing(self.id, self.stream_frames(s).inspect(|_| lead += 1), |f| {
                st.flying.contains(&f) || st.troubles.hopeless(f) || self.unreadable_frame(st, f).is_some() || self.doubted(st, f)
            });
            if let Some(m) = m {
                need.push((s.of.background, lead, k, m))
            }
        }
        need.sort_unstable();
        let wanted_elsewhere = !st.interactive && INTERACTIVE.load(Relaxed) > 0;
        let mut blocked = false;
        for (background, _, k, m) in need {
            let cap = window_cap(background, st.streams[k].of.beside, attended(), wanted_elsewhere, behind_cap);
            if m < self.t.first_decodable() && self.cached(m).is_some() {
                return Some(Pick::Again);
            }
            let s = &st.streams[k];
            let (sid, frame) = (s.id, m.max(self.t.first_decodable()));
            if st.flying.contains(&frame) {
                continue;
            }
            let at = self.t.sample_of(frame);
            let (mut first, mut target) = (at, at);
            if s.dir < 0 && !s.shuttle && s.step == 1 && !self.t.intra() {
                // decode everything that is missing from this unit in one pass
                for f in self.unit(m, s.allow).0.max(s.lo)..m {
                    if st.flying.contains(&f) || cache().contains(self.id, f) {
                        continue;
                    }
                    let x = self.t.sample_of(f.max(self.t.first_decodable()));
                    (first, target) = (first.min(x), target.max(x));
                }
            }
            let start = self.t.start_for(at).min(self.t.start_for(first));
            if self.too_early(st, start, target) {
                blocked = true;
                continue;
            }
            let cur = self.choose(st, cursors, first, start, Some(sid), false);
            if self.barred(&cursors[cur], start, first) {
                blocked = true;
                continue;
            }
            if st.inflight(cursors[cur].id) >= cap {
                blocked = true;
                continue;
            }
            return Some(Pick::Submit(Job { cur, start, first, target, keep: NONE, whole: NONE }));
        }
        blocked.then_some(Pick::Wait)
    }
    pub(super) fn another(&self, st: &mut State, cursors: &mut Vec<Cursor>, background: bool) -> usize {
        st.cursor_seq += 1;
        cursors.push(Cursor {
            id: st.cursor_seq,
            dec: None,
            run: 0,
            fd: self.t.runs[0].fd.clone(),
            sets: self.t.runs[0].bits.sets.clone(),
            pos: 0,
            valid: false,
            skip: None,
            reset: false,
            owner: None,
            background,
            about: false,
            used: Instant::now(),
            advised: 0,
            barred: None,
            decoder: 0,
            plan: None,
            holes: vec![],
            thinned: false,
        });
        cursors.len() - 1
    }
    /// Cursor for decoding sample `s` whose GOP starts at `start`.
    fn choose(&self, st: &mut State, cursors: &mut Vec<Cursor>, s: u32, start: u32, stream: Option<u64>, background: bool) -> usize {
        let intra = self.t.intra();
        let active = |c: &Cursor, st: &State| c.owner.is_some_and(|o| st.stream(o).is_some());
        let cont = |c: &Cursor| c.valid && start <= c.pos && c.pos <= s;
        let mut best: Option<(bool, u64, Instant, usize)> = None;
        for (k, c) in cursors.iter().enumerate() {
            let own = stream.is_some() && c.owner == stream;
            let free = !active(c, st) && !c.about && c.background == background;
            // another stream's cursor may be used when it is about to pass here anyway
            let ride = !intra && !c.about && cont(c) && s - c.pos <= 12;
            if !own && !free && !ride {
                continue;
            }
            let reseek = !intra && !cont(c);
            let cost = if reseek {
                (s - start) as u64 + 8
            } else if intra {
                st.inflight(c.id) as u64 * 2
            } else {
                (s - c.pos) as u64 * 2
            };
            let key = (reseek, cost + u64::from(!own), c.used, k);
            if best.is_none_or(|b| key < b) {
                best = Some(key)
            }
        }
        let own = cursors.iter().position(|c| stream.is_some() && c.owner == stream);
        let free = cursors.iter().filter(|c| !active(c, st) && !c.about && c.background == background).count();
        let k = match (best, own) {
            (Some((false, _, _, k)), _) => k,
            (_, Some(k)) => k,
            // keep a recently used position when another free cursor may still be opened
            (Some((true, _, used, k)), _)
                if !(cursors.len() < MAX_CURSORS && free < if background { 1 } else { 2 } && used.elapsed() < Duration::from_secs(1)) =>
            {
                k
            }
            _ if cursors.len() < MAX_CURSORS => self.another(st, cursors, background),
            // every cursor belongs to a running stream: share the least recently used one
            _ => cursors.iter().enumerate().min_by_key(|(_, c)| (c.about, c.used)).map_or(0, |x| x.0),
        };
        let now_active = active(&cursors[k], st);
        let c = &mut cursors[k];
        c.used = Instant::now();
        if !now_active {
            c.owner = stream
        }
        k
    }
}
