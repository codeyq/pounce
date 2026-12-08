//! Decode cursors: a VideoToolbox session and the position it has reached.
use super::super::cf::FormatDesc;
use super::super::{image, jpegs, mpeg2};
use super::super::nal::{self, Codec};
use super::super::vt::{Data, Decoder, SampleBuf};
use super::*;
use pn_demux::Framing;

/// Owned by the scheduler thread.
pub(super) struct Cursor {
    pub(super) id: u32,
    pub(super) dec: Option<Decoder>,
    /// Configuration run the decoder is set up for.
    pub(super) run: usize,
    pub(super) fd: FormatDesc,
    pub(super) sets: Vec<Vec<u8>>,
    /// Next decode-order sample; the decoder holds every reference it needs when `valid`.
    pub(super) pos: u32,
    pub(super) valid: bool,
    /// After random access: leading pictures shown before this pts cannot be decoded.
    pub(super) skip: Option<i64>,
    pub(super) reset: bool,
    pub(super) owner: Option<u64>,
    pub(super) background: bool,
    /// Of a group that somebody looks about in: no look takes it along, or it would begin again.
    pub(super) about: bool,
    pub(super) used: Instant,
    pub(super) advised: u64,
    /// The sample at which it could not go on because decoders have to end first.
    pub(super) barred: Option<u32>,
    /// Number of the decoder.
    pub(super) decoder: u64,
    /// What of its way has to be decoded, when not all of it has.
    pub(super) plan: Option<Plan>,
    /// Samples on the way here that were left out and that the decoder would need to go on (ascending).
    pub(super) holes: Vec<u32>,
    /// Something was left out since the last sync sample that starts afresh.
    pub(super) thinned: bool,
}
/// Decode from `start` (sync) so that samples `first..=target` come out; a cursor between `start` and `first` just continues.
pub(super) struct Job {
    pub(super) cur: usize,
    pub(super) start: u32,
    pub(super) first: u32,
    pub(super) target: u32,
    pub(super) keep: (i64, i64),
    /// Frames that are wanted as much as the target is; those of `keep` are kept when they are decoded on the way.
    pub(super) whole: (i64, i64),
}
impl Inner {
    /// Submit the next useful sample of a job. False when a decoder has to end first.
    pub(super) fn advance(self: &Arc<Self>, cursors: &mut [Cursor], job: Job) -> bool {
        let Some(c) = cursors.get_mut(job.cur) else { return true };
        let samples = &self.t.samples;
        // what failed is tried in a decoder made after that
        let (stale, witness) = {
            let st = self.st.lock();
            let w = self.witness(&st, job.start, job.target);
            (self.stale(&st, job.start, job.target).is_some_and(|mark| c.decoder <= mark), w)
        };
        if stale && c.dec.is_some() {
            if !self.pass_on(c, u64::MAX) {
                c.barred = Some(c.pos);
                return false;
            }
            c.valid = false;
        }
        if self.t.intra() {
            c.pos = job.target;
            c.valid = true;
            c.skip = None
        } else {
            let on = c.valid && job.start <= c.pos && c.pos <= job.first;
            self.planned(c, &job, if on { c.pos } else { job.start });
            // (unless something that was left out on the way here is needed now)
            if !on || (!c.holes.is_empty() && c.plan.as_ref().is_none_or(|p| p.hits(&c.holes))) {
                c.pos = job.start;
                c.valid = true;
                c.skip = self.t.may_lead().then_some(samples[job.start as usize].pts);
                c.reset = true;
                c.holes.clear();
                c.thinned = false;
                let (a, b) =
                    (samples[job.start as usize].offset, samples[job.target as usize].offset + samples[job.target as usize].size as u64);
                if b > a && b - a < 96 << 20 {
                    match &c.plan {
                        Some(p) => p.bytes(samples).into_iter().for_each(|(at, n)| self.t.file.advise(at, n)),
                        None => self.t.file.advise(a, b - a),
                    }
                    c.advised = c.advised.max(b)
                }
            }
        }
        // ... which has to work at all
        if let Some(w) = witness.filter(|_| c.dec.is_none()) {
            let tag = {
                let mut st = self.st.lock();
                st.tag += 1;
                let tag = st.tag;
                let at = st.clock;
                st.tags.insert(tag, Tag { frame: -1, output: false, cursor: c.id, sample: w, decoder: 0, leaf: false, thin: false, at });
                tag
            };
            match self.submit(c, w, tag, false, true) {
                Submitted::Yes => c.reset = true,
                other => {
                    self.untag(tag, -1, false);
                    if matches!(other, Submitted::Barred) {
                        c.barred = Some(c.pos);
                        return false;
                    }
                }
            }
        }
        while c.pos <= job.target {
            let p = c.pos;
            let s = samples[p as usize];
            if let Some(lim) = c.skip {
                // leading pictures of the sync sample decoding started at
                if s.sync && s.pts > lim {
                    c.skip = None
                } else if s.pts < lim {
                    if p >= job.first {
                        // it is wanted: decoding has to start one GOP earlier
                        self.t.found_open_gop(job.start)
                    }
                    c.pos += 1;
                    continue;
                }
            }
            let frame = self.t.pres[p as usize] as i64;
            let tag = {
                let mut st = self.st.lock();
                if st.closed {
                    return true;
                }
                if p != job.target && self.hurt(&st, p) {
                    c.pos += 1;
                    continue;
                }
                let kept = (job.keep.0..=job.keep.1).contains(&frame);
                let asked = self.asked(&st, frame) || (job.whole.0..=job.whole.1).contains(&frame);
                let want = frame >= 0 && !st.flying.contains(&frame) && (asked || kept) && !cache().contains(self.id, frame);
                if p != job.target && c.plan.as_ref().is_some_and(|n| !n.needs(p) && !(want && asked && n.whole(p, &c.holes))) {
                    c.holes.push(p);
                    c.thinned = true;
                    c.pos += 1;
                    continue;
                }
                st.tag += 1;
                let tag = st.tag;
                if want {
                    st.flying.insert(frame);
                }
                if want || !self.t.intra() {
                    let at = st.clock;
                    st.tags.insert(tag, Tag { frame, output: want, cursor: c.id, sample: p, decoder: 0, leaf: false, thin: c.thinned, at });
                }
                (tag, want)
            };
            let (tag, want) = tag;
            if !want && self.t.intra() {
                c.pos += 1;
                continue;
            }
            match self.submit(c, p, tag, want, p == job.target) {
                Submitted::Yes => {
                    c.pos = p + 1;
                    c.barred = None;
                    if p == job.target {
                        // everything that what follows may refer to is there
                        c.holes.clear();
                        c.plan = None
                    }
                    if c.plan.is_none() {
                        self.read_ahead(c, p)
                    }
                    return true;
                }
                Submitted::Barred => {
                    self.untag(tag, frame, want);
                    c.barred = Some(p);
                    return false;
                }
                Submitted::Skipped => {
                    c.pos = p + 1;
                    self.untag(tag, frame, want)
                }
                Submitted::Failed(status) => {
                    c.pos = p + 1;
                    // as if the decoder had said so later
                    self.frame(tag, None, status);
                    return true;
                }
                Submitted::Unreadable(e) => {
                    self.untag(tag, frame, want);
                    // nothing behind it can be decoded by this cursor
                    c.valid = false;
                    if !self.told_unread.swap(true, Relaxed) {
                        logw!("media", "{} cannot be read: {e}", self.t.path.display())
                    }
                    // the file may be gone since it was opened
                    let why = match crate::reach(&self.t.path) {
                        Err(m) => m,
                        Ok(()) => MediaError::new(Fault::Unreadable, e),
                    };
                    self.st.lock().troubles.unread(p, why.fault, why.text);
                    return true;
                }
                Submitted::NoDecoder(_, Some(status)) if service::blame(status) != service::Blame::Format => {
                    self.untag(tag, frame, want);
                    c.valid = false;
                    service::shake(None);
                    self.outage(&mut self.st.lock(), status);
                    return true;
                }
                Submitted::NoDecoder(e, _) => {
                    self.untag(tag, frame, want);
                    c.valid = false;
                    let w = {
                        let mut st = self.st.lock();
                        st.backoff = Some(Instant::now() + Duration::from_millis(1500));
                        let w: Vec<Waiter> = st.reqs.drain(..).flat_map(|r| r.waiters).collect();
                        self.note_interactive(&mut st);
                        w
                    };
                    loge!("media", "{}: {e}", self.t.path.display());
                    finish(w, Err(MediaError::new(Fault::Decoder, format!("cannot decode {}: {e}", self.t.path.display()))));
                    return true;
                }
            }
        }
        true
    }
    fn untag(&self, tag: u64, frame: i64, want: bool) {
        let mut st = self.st.lock();
        st.tags.remove(&tag);
        if want {
            st.flying.remove(&frame);
        }
    }
    fn read_ahead(&self, c: &mut Cursor, p: u32) {
        let s = &self.t.samples[p as usize];
        let end = s.offset + s.size as u64;
        let window = ((self.t.info.bitrate / 8.0 * 0.35) as u64).clamp(2 << 20, 64 << 20);
        if end + window / 2 > c.advised || end + window * 4 < c.advised {
            let from = if (end..end + window).contains(&c.advised) { c.advised } else { end };
            self.t.file.advise(from, end + window - from);
            c.advised = end + window;
        }
    }
    fn submit(self: &Arc<Self>, c: &mut Cursor, p: u32, tag: u64, want: bool, target: bool) -> Submitted {
        let s = self.t.samples[p as usize];
        let since = Instant::now();
        let data = match self.t.read(&s) {
            Ok(d) => d,
            Err(e) => return Submitted::Unreadable(format!("{e:#}")),
        };
        self.reads.took(since.elapsed());
        if self.software.load(Relaxed) {
            let image = image::jpeg(data.bytes());
            let status = if image.is_ok() { 0 } else { NO_PICTURE };
            self.frame(tag, image.ok(), status);
            return Submitted::Yes;
        }
        let r = self.t.run_of(p);
        if r != c.run {
            if !self.switch_run(c, r, tag) {
                return Submitted::Barred;
            }
        }
        let b = &self.t.runs[r].bits;
        let data = if b.codec == Codec::Other {
            // the pictures before the first one of XDCAM: its group is closed, they need nothing else
            if s.sync && c.skip == Some(s.pts) && self.t.runs[r].codec.starts_with("mpeg") && pn_demux::closed_group(data.bytes()) {
                c.skip = None
            }
            match &*self.t.runs[r].codec {
                "mjpeg" => match jpegs::whole(data.bytes()) {
                    std::borrow::Cow::Owned(d) => Data::from_vec(d),
                    _ => data,
                },
                "mpeg2" => match mpeg2::fields(data.bytes(), self.t.desc.chroma) {
                    std::borrow::Cow::Owned(d) => Data::from_vec(d),
                    _ => data,
                },
                _ => data,
            }
        } else {
            let info = match b.framing {
                Framing::AnnexB => nal::au_info(b.codec, nal::AnnexB::new(data.bytes()), b.max_tid),
                _ => nal::au_info(b.codec, nal::Prefixed::new(data.bytes(), b.nal_len), b.max_tid),
            };
            if !want && !target && info.disposable {
                return Submitted::Skipped;
            }
            if info.disposable {
                if let Some(t) = self.st.lock().tags.get_mut(&tag) {
                    t.leaf = true
                }
            }
            if s.sync && c.skip == Some(s.pts) {
                // random access: pictures shown before an IDR are decodable, before any other sync picture they are not
                if info.idr { c.skip = None } else { self.t.found_open_gop(p) }
            }
            if info.idr {
                c.reset = false;
                c.thinned = false
            }
            if info.parameter_sets && s.sync {
                match self.reconfigure(c, b, data.bytes(), tag) {
                    Ok(true) => {}
                    Ok(false) => return Submitted::Barred,
                    Err(e) => logw!("media", "{}: {e:#}", self.t.path.display()),
                }
            }
            match b.framing {
                Framing::AnnexB => {
                    let mut v = Vec::new();
                    nal::annexb_to_prefixed(b.codec, data.bytes(), &mut v);
                    Data::from_vec(v)
                }
                _ => data,
            }
        };
        let frame = self.t.pres[p as usize];
        let (pts, dur) = if frame >= 0 {
            (self.t.pts(frame as i64), self.t.dur(frame as i64))
        } else {
            (Time::from_scale(s.pts, self.t.timescale), Time::ZERO)
        };
        if c.dec.is_none() {
            let ending = self.ending.load(Relaxed);
            if ending > ENDING {
                return Submitted::Barred;
            }
            #[cfg(test)]
            self.ended_at.1.fetch_max(ending, Relaxed);
            match self.open_decoder(&c.fd, c.run, !c.background) {
                Ok(d) => {
                    c.dec = Some(d);
                    let mut st = self.st.lock();
                    st.decoders += 1;
                    c.decoder = st.decoders
                }
                Err(e) => return Submitted::NoDecoder(format!("{e:#}"), e.downcast_ref::<vt::Status>().map(|s| s.0)),
            }
        }
        if let Some(t) = self.st.lock().tags.get_mut(&tag) {
            t.decoder = c.decoder
        }
        let sb = match SampleBuf::new(data, &c.fd, pts, dur, c.reset) {
            Ok(s) => s,
            Err(_) => return Submitted::Failed(BAD_SAMPLE),
        };
        c.reset = false;
        #[cfg(debug_assertions)]
        if let Some(status) = crate::inject::decode(&self.t.path, p) {
            return Submitted::Failed(status);
        }
        match c.dec.as_ref().unwrap().decode(&sb, tag, want) {
            Ok(()) => {
                self.did(&Work { decoded: 1, shown: want as u64, bytes: s.size as u64, ..Work::default() });
                Submitted::Yes
            }
            Err(e) => Submitted::Failed(e),
        }
    }
    /// A decoder of this source has had its day.
    pub(super) fn give_back(self: &Arc<Self>, d: Option<Decoder>) {
        if let Some(d) = d {
            self.ending.fetch_add(1, Relaxed);
            exec::reap(d, self.ended())
        }
    }
    /// What happens when a decoder has ended.
    fn ended(self: &Arc<Self>) -> impl FnOnce() + Send + 'static {
        let me = Arc::downgrade(self);
        move || {
            let Some(me) = me.upgrade() else { return };
            me.ending.fetch_sub(1, Relaxed);
            me.ended.fetch_add(1, Relaxed);
            #[cfg(test)]
            me.alive.0.fetch_sub(1, Relaxed);
            // whoever is barred looks again; the lock so that it does not miss it
            drop(me.st.lock());
            me.cv.notify_all();
        }
    }
    /// The decoder cannot follow what comes next. It ends by itself, which nothing waits for as long as few of them do; false when it has to stay
    /// for now. The frames it owes are those of a cursor that does not exist, so that they are given up (and decoded again) when they do not
    /// come. `next`: the one that the next decoder gets.
    fn pass_on(self: &Arc<Self>, c: &mut Cursor, next: u64) -> bool {
        let ending = self.ending.load(Relaxed);
        if ending >= ENDING {
            return false;
        }
        let Some(d) = c.dec.take() else { return true };
        #[cfg(test)]
        self.ended_at.0.fetch_max(ending + 1, Relaxed);
        self.ending.fetch_add(1, Relaxed);
        if let Err(d) = exec::try_reap(d, self.ended()) {
            self.ending.fetch_sub(1, Relaxed);
            c.dec = Some(d);
            return false;
        }
        let mut st = self.st.lock();
        st.cursor_seq += 1;
        let id = st.cursor_seq;
        st.tags.iter_mut().filter(|(k, t)| t.cursor == c.id && **k != next).for_each(|(_, t)| t.cursor = id);
        st.early.iter_mut().filter(|e| e.0.cursor == c.id).for_each(|e| e.0.cursor = id);
        true
    }
    /// The track's configuration changes here.
    fn switch_run(self: &Arc<Self>, c: &mut Cursor, run: usize, tag: u64) -> bool {
        let r = &self.t.runs[run];
        if c.dec.as_ref().is_some_and(|d| !d.accepts(&r.fd) || self.t.runs[c.run].formats != r.formats) && !self.pass_on(c, tag) {
            return false;
        }
        (c.run, c.fd, c.sets) = (run, r.fd.clone(), r.bits.sets.clone());
        true
    }
    /// In-band parameter sets: switch the format description (and the session when it cannot follow). False when that has to wait.
    fn reconfigure(self: &Arc<Self>, c: &mut Cursor, b: &format::Bits, au: &[u8], tag: u64) -> Result<bool> {
        let sets = match b.framing {
            Framing::AnnexB => nal::parameter_sets(b.codec, nal::AnnexB::new(au)),
            _ => nal::parameter_sets(b.codec, nal::Prefixed::new(au, b.nal_len)),
        };
        // a partial update keeps the sets it does not mention
        let mut merged = sets.clone();
        for old in &c.sets {
            if !merged.iter().any(|n| nal::nal_type(b.codec, n) == nal::nal_type(b.codec, old)) {
                merged.push(old.clone())
            }
        }
        merged.sort_by_key(|n| nal::nal_type(b.codec, n));
        if merged == c.sets || !nal::complete(b.codec, &merged) {
            return Ok(true);
        }
        if sets.iter().all(|n| c.sets.contains(n)) {
            return Ok(true);
        }
        let fd = format::describe_sets(b.codec, &merged, b.nal_len)?;
        if c.dec.as_ref().is_some_and(|d| !d.accepts(&fd)) && !self.pass_on(c, tag) {
            return Ok(false);
        }
        c.fd = fd;
        c.sets = merged;
        Ok(true)
    }
    fn opened(&self) {
        #[cfg(test)]
        {
            let n = self.alive.0.fetch_add(1, Relaxed) + 1;
            self.alive.1.fetch_max(n, Relaxed);
        }
    }
    fn open_decoder(self: &Arc<Self>, fd: &FormatDesc, run: usize, realtime: bool) -> Result<Decoder> {
        let _p = perf::scope("media.open_decoder");
        let t = &self.t;
        let r = &t.runs[run];
        vt::register_for(&r.codec);
        let reduced = (self.downscale > 1)
            .then(|| ((t.desc.coded_w / self.downscale as u32).max(16), (t.desc.coded_h / self.downscale as u32).max(16)));
        let chosen = r.chosen.load(Relaxed);
        let list: Vec<u32> = if chosen != 0 { vec![chosen] } else { r.formats.clone() };
        let mut fallback: Option<(u32, Decoder)> = None;
        let mut err = None;
        for f in list {
            let o = vt::Options { realtime, reduced, raw: &f.to_be_bytes() == b"bp16", eye: self.eye };
            #[cfg(debug_assertions)]
            if let Some(status) = crate::inject::open(&t.path) {
                return Err(vt::Status(status).into());
            }
            match Decoder::new(fd, f, o, self.clone()) {
                Ok(d) => {
                    self.did(&Work { decoders: 1, ..Work::default() });
                    self.hw.store(if d.hardware { 1 } else { 2 }, Relaxed);
                    if chosen != 0 || d.native {
                        r.chosen.store(f, Relaxed);
                        self.opened();
                        return Ok(d);
                    }
                    if fallback.is_none() {
                        fallback = Some((f, d))
                    }
                }
                Err(e) => err = Some(e),
            }
        }
        match fallback {
            Some((f, d)) => {
                r.chosen.store(f, Relaxed);
                self.opened();
                Ok(d)
            }
            None => Err(err.unwrap_or_else(|| anyhow!("no output format"))),
        }
    }
}
enum Submitted {
    Yes,
    /// A decoder has to end first.
    Barred,
    Skipped,
    Failed(i32),
    Unreadable(String),
    /// Why, and what the system said.
    NoDecoder(String, Option<i32>),
}
