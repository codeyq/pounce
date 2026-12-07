//! Requests and playback windows: what is wanted, with bounded queues.
use super::*;
use pn_base::sys::{self, Qos};

impl Inner {
    pub(super) fn check(&self, i: i64) -> Result<()> {
        let n = self.t.frames();
        ensure!((0..n).contains(&i), "frame {i} is outside 0..{n}");
        Ok(())
    }
    pub(super) fn get(self: &Arc<Self>, i: i64, prio: Priority) -> Result<FrameRef> {
        let ask = crate::Ask { prio, ..Default::default() };
        wait::collect(1, &ask, |_, t| self.want(i, prio, t)).pop().unwrap_or_else(|| Err(anyhow!("no answer")))
    }
    pub(super) fn want(self: &Arc<Self>, i: i64, prio: Priority, t: Ticket) {
        if let Err(e) = self.check(i) {
            return t.answer(Err(e));
        }
        match cache().get_as(self.id, i, prio) {
            Some(f) => t.answer(Ok(f)),
            None => self.enqueue(i, prio, Waiter::Need(t)),
        }
        if prio == Priority::Interactive {
            self.sequential(i)
        }
    }
    pub(super) fn request(self: &Arc<Self>, i: i64, prio: Priority, done: Done) {
        exec::throttle();
        if let Err(e) = self.check(i) {
            return exec::run(move || done(Err(e)));
        }
        if let Some(f) = cache().get_as(self.id, i, prio) {
            return exec::run(move || done(Ok(f)));
        }
        self.enqueue(i, prio, Waiter::Show(done));
    }
    fn enqueue(self: &Arc<Self>, i: i64, prio: Priority, w: Waiter) {
        let mut dropped: Vec<Waiter> = vec![];
        {
            let mut st = self.st.lock();
            if st.closed {
                drop(st);
                return finish(vec![w], cancelled("source closed"));
            }
            // the frame may have arrived between the cache miss and now
            if let Some(f) = cache().peek(self.id, i) {
                drop(st);
                return finish(vec![w], Ok(f));
            }
            if let Some(e) = self.unreadable_frame(&st, i) {
                drop(st);
                return finish(vec![w], Err(e));
            }
            if st.troubles.hopeless(i) {
                // asked for again: another chance
                st.troubles.stalls.remove(&i);
            }
            st.seq += 1;
            let seq = st.seq;
            match st.reqs.iter_mut().find(|r| r.frame == i) {
                Some(r) => {
                    r.prio = r.prio.max(prio);
                    r.seq = seq;
                    r.at = Instant::now();
                    if r.waiters.len() >= MAX_WAITERS {
                        if let Some(k) = r.waiters.iter().position(|w| !w.needs()) {
                            dropped.push(r.waiters.remove(k))
                        }
                    }
                    r.waiters.push(w);
                }
                None => {
                    let now = Instant::now();
                    st.reqs.push(Req { frame: i, prio, seq, at: now, born: now, barred: None, troubled: None, waiters: vec![w] });
                    let cap = match prio {
                        Priority::Interactive => MAX_INTERACTIVE,
                        Priority::Prefetch => MAX_PREFETCH,
                        Priority::Background => MAX_BACKGROUND,
                    };
                    // bounded queues: the oldest request for show gives way (needs are bounded by the threads that wait for them)
                    while st.reqs.iter().filter(|r| r.prio == prio && !r.needed()).count() > cap {
                        let Some(k) = st
                            .reqs
                            .iter()
                            .enumerate()
                            .filter(|(_, r)| r.prio == prio && !r.needed())
                            .min_by_key(|(_, r)| r.seq)
                            .map(|x| x.0)
                        else {
                            break;
                        };
                        dropped.extend(st.reqs.swap_remove(k).waiters);
                    }
                }
            }
            self.ensure_running(&mut st);
            self.note_interactive(&mut st);
            self.cv.notify_all();
        }
        if !dropped.is_empty() {
            finish(dropped, cancelled("superseded by a newer request"))
        }
    }
    /// Sequential `get` loops get read-ahead without asking for it.
    fn sequential(self: &Arc<Self>, i: i64) {
        let mut st = self.st.lock();
        let d = i.wrapping_sub(st.last_get);
        if d == 0 {
            return;
        }
        st.last_get = i;
        st.run = match d {
            1 => st.run.max(0) + 1,
            -1 => st.run.min(0) - 1,
            _ => 0,
        };
        let (run, on) = (st.run, st.stream(AUTO).is_some());
        let dir = run.signum() as i64;
        let next = (i + dir).clamp(0, self.t.frames() - 1);
        let covered = st.streams.iter().any(|s| s.id != AUTO && s.dir == dir && (s.lo..=s.hi).contains(&next));
        if run.abs() >= 2 && !covered {
            self.set_stream(&mut st, AUTO, Use::default(), next, dir, 10, 1);
        } else if on {
            self.drop_stream(&mut st, AUTO);
        } else {
            return;
        }
        self.ensure_running(&mut st);
        self.cv.notify_all();
    }
    pub(super) fn hint(self: &Arc<Self>, prio: Priority, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.hint_of(prio, false, stream, next, dir, ahead, step)
    }
    /// `once`: for a render.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn hint_of(self: &Arc<Self>, prio: Priority, once: bool, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        let background = prio != Priority::Interactive;
        if !background {
            PLAYED.store(millis(), Relaxed)
        } else if prio == Priority::Prefetch && dir != 0 {
            let (now, mut b) = (millis(), BEHIND.lock());
            b.retain(|x| x.0 != self.id && now.saturating_sub(x.1) < 500);
            b.push((self.id, now))
        }
        let mut st = self.st.lock();
        if st.closed {
            return;
        }
        if dir == 0 {
            self.drop_stream(&mut st, stream);
            return;
        }
        let next = next.clamp(0, self.t.frames() - 1);
        self.set_stream(&mut st, stream, Use { background, beside: prio == Priority::Prefetch, once }, next, dir.signum() as i64, ahead.max(1) as i64, step.max(1) as i64);
        self.ensure_running(&mut st);
        self.cv.notify_all();
    }
    fn set_stream(&self, st: &mut State, id: u64, of: Use, next: i64, dir: i64, ahead: i64, step: i64) {
        let n = self.t.frames();
        let fb = self.frame_bytes.load(Relaxed);
        let others = cache().window_count() + usize::from(st.stream(id).is_none());
        let allow = cache().allowance(fb, others);
        let ahead = ahead.min(allow).min(1024);
        let info = &self.t.info;
        // keyframes only when exact decoding could not keep up
        let load = step as f64 * info.rate.fps() * info.coded_w as f64 * info.coded_h as f64;
        let shuttle = step > 1 && !self.t.intra() && (load > 2.0e9 || step >= self.t.gop());
        let (lo, hi) = if dir > 0 {
            let hi = (next + ahead * step).min(n - 1);
            (
                if shuttle { self.t.sync_frame(next, false).unwrap_or(next) } else { next },
                if self.t.intra() || shuttle { hi } else { (hi + REORDER).min(n - 1) },
            )
        } else if shuttle || self.t.intra() || step > 1 {
            let lo = (next - ahead * step).max(0);
            (if shuttle { self.t.sync_frame(lo, false).unwrap_or(lo) } else { lo }, next)
        } else {
            (self.reverse_low(next, ahead, allow), next)
        };
        let now = Instant::now();
        match st.streams.iter_mut().find(|s| s.id == id) {
            Some(s) => *s = Stream { id, of, next, dir, ahead, step, seen: now, lo, hi, shuttle, allow },
            None => st.streams.push(Stream { id, of, next, dir, ahead, step, seen: now, lo, hi, shuttle, allow }),
        }
        cache().set_window(self.id, id, Some((lo, hi)), of.once);
    }
    pub(super) fn drop_stream(&self, st: &mut State, id: u64) {
        st.streams.retain(|s| s.id != id);
        cache().set_window(self.id, id, None, false)
    }
    /// Reverse decoding unit containing frame i: a GOP, or a slice of one that is too long to be held in memory.
    pub(super) fn unit(&self, i: i64, allow: i64) -> (i64, i64) {
        let (lo, hi) = self.t.segment(i);
        let c = (allow / 2).max(2);
        if hi - lo <= c {
            return (lo, hi);
        }
        let k = (i - lo) / c;
        (lo + k * c, (lo + (k + 1) * c).min(hi))
    }
    /// Lowest frame of a reverse window: whole units, at least `ahead` frames and two units when they fit.
    fn reverse_low(&self, next: i64, ahead: i64, allow: i64) -> i64 {
        let mut lo = self.unit(next, allow).0;
        let mut units = 1;
        while lo > 0 && (next - lo < ahead || units < 2) {
            let (l, _) = self.unit(lo - 1, allow);
            if next - l > allow {
                break;
            }
            lo = l;
            units += 1;
        }
        lo
    }
    fn ensure_running(self: &Arc<Self>, st: &mut State) {
        if st.running || st.closed {
            return;
        }
        st.running = true;
        let me = self.clone();
        sys::spawn("pn.media.decode", Qos::UserInteractive, move || me.run());
    }
    pub(super) fn note_interactive(&self, st: &mut State) {
        let now = st.reqs.iter().any(|r| r.prio == Priority::Interactive);
        if now != st.interactive {
            st.interactive = now;
            if now {
                INTERACTIVE.fetch_add(1, Relaxed);
            } else {
                INTERACTIVE.fetch_sub(1, Relaxed);
            }
        }
    }
    pub(super) fn close(&self) {
        let w = {
            let mut st = self.st.lock();
            st.closed = true;
            let w: Vec<Waiter> = st.reqs.drain(..).flat_map(|r| r.waiters).collect();
            st.streams.clear();
            self.note_interactive(&mut st);
            w
        };
        cache().clear_windows(self.id);
        // what is good enough to look at now must not pass for the truth later
        cache().remove_concealed(self.id);
        self.cv.notify_all();
        finish(w, cancelled("source closed"));
    }
    pub(super) fn release(&self) -> bool {
        let busy = {
            let mut st = self.st.lock();
            let all: Vec<u64> = st.streams.iter().map(|s| s.id).collect();
            for id in all {
                self.drop_stream(&mut st, id)
            }
            !st.reqs.is_empty() || !st.tags.is_empty()
        };
        self.t.release();
        busy
    }
}
