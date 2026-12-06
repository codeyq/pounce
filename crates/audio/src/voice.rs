//! A voice plays one run: source reading, retiming, clip effects, level envelope.
use crate::dsp::math::fader;
use crate::dsp::{Block, Q, resample};
use crate::engine::{Ctx, Stream};
use crate::fx::FxChain;
use crate::fx::samples::Repairs;
use crate::placed::Placed;
use crate::plan::{Run, RunSource, TimeMap};
use crate::recorded;
use crate::source::{ChannelMap, Window};
use crate::stretch::Stretcher;
use crate::strip::pan_gains;
use pn_base::Time;
use pn_media::AudioAsset;
use pn_model::MediaItem;
use std::sync::Arc;

/// Frames fetched from an asset per call.
const CHUNK: usize = 512;
/// Frames of a reversed nested render cached at once.
const REV_CHUNK: usize = 8192;

enum Feed {
    /// No asset (offline, still opening); retried by `Reader::retry`.
    Missing,
    Asset {
        a: Arc<dyn AudioAsset>,
        media: Arc<MediaItem>,
        map: ChannelMap,
        nch: usize,
        scratch: Vec<f32>,
        /// The file is shorter than it was: what is missing ends here (0: it is all there).
        until: i64,
        /// A sound field: decoded and turned in the place of `map`.
        field: Option<Box<crate::sound_field::Heard>>,
    },
    Nested {
        s: Box<Stream>,
        rev: Option<Box<RevCache>>,
    },
    /// Cycles per frame, amplitude.
    Tone(f64, f64),
    /// Time code, and the word (with its fraction) at frame 0 of the source.
    Ltc(Box<crate::ltc::Writer>, f64),
}
/// Two forward-rendered chunks of a reversed nested sequence: the one being read and the next (earlier) one.
struct RevCache {
    cur: RevChunk,
    next: RevChunk,
}
struct RevChunk {
    l: Vec<f32>,
    r: Vec<f32>,
    /// Real frame of index 0; i64::MIN = empty.
    base: i64,
}
impl RevChunk {
    fn new() -> RevChunk {
        RevChunk { l: vec![0.0; REV_CHUNK], r: vec![0.0; REV_CHUNK], base: i64::MIN }
    }
    fn has(&self, f: i64) -> bool {
        self.base != i64::MIN && f >= self.base && f < self.base + REV_CHUNK as i64
    }
    fn fill(&mut self, base: i64, s: &mut Stream, ctx: &Ctx) {
        self.base = base;
        s.render(base, &mut self.l, &mut self.r, ctx, &mut |_, _, _| {});
    }
}
/// Stereo frames of a run's source, addressed in playing direction (virtual frame v = real frame, or -real when reversed).
pub(crate) struct Reader {
    feed: Feed,
    backwards: bool,
    /// Samples of it that were made anew.
    repairs: Option<Box<Repairs>>,
    /// Media that cannot be heard, for what is not played but measured or written.
    why: Option<String>,
    /// The timeline inside, the project that says what its recordings are, and the timeline as it is heard (`recorded`).
    inside: Option<(Arc<pn_model::Sequence>, Arc<pn_model::Project>, Arc<pn_model::Sequence>)>,
}
/// What keeps the sound of media from being opened, in words.
pub(crate) fn unavailable(m: &pn_model::MediaItem, stream: u32) -> String {
    if m.offline || m.path.is_empty() {
        return "it is offline; relink it".into();
    }
    if stream != pn_model::ALL_STREAMS && m.info.audio.get(stream as usize).is_none() && (m.info.has_audio() || m.info.has_video()) {
        return format!("it has no sound stream {}", stream + 1);
    }
    pn_media::reach(std::path::Path::new(&m.path)).err().map_or_else(|| "its sound cannot be opened".into(), |e| e.text)
}
impl Reader {
    fn new(run: &Run, ctx: &Ctx) -> Reader {
        let backwards = run.id.map.backwards();
        let mut r = Reader { feed: Feed::Missing, backwards, repairs: Repairs::of(&run.afx, &run.id), why: None, inside: None };
        r.connect(run, ctx);
        r
    }
    fn connect(&mut self, run: &Run, ctx: &Ctx) {
        self.feed = match &run.id.source {
            // a field mix does not open what is no sound field
            RunSource::Media { media, stream } if ctx.field.is_some() && crate::sound_field::field_of(media, *stream).is_none() => Feed::Tone(0.0, 0.0),
            RunSource::Media { media, stream } => match recorded::asset(ctx.assets, media, *stream, ctx.rate) {
                Some(a) => {
                    let nch = (a.channels() as usize).max(1);
                    let layout = media.sound_layout(*stream);
                    let layout = layout.as_ref();
                    // an export needs the true length from the start; what cannot be read is a fault where it is read
                    if ctx.offline {
                        let _ = a.wait_until(0, &|| ctx.fault.stopped());
                    }
                    // a file that was cut short since it was imported is not silent from there on, it is not all there; another recording that is
                    // shorter is not either, where it was used
                    let was = media.imported();
                    let known = was.audio.get(*stream as usize).map_or(0, |s| (s.start + s.duration).to_scale(ctx.rate as i64));
                    let less = media.info.file_size != was.file_size || std::fs::metadata(&media.path).is_ok_and(|m| m.len() < was.file_size);
                    let cut = ctx.offline && a.frames() + (ctx.rate / 5) as i64 <= known && less;
                    let field = crate::sound_field::of(layout, nch).filter(|_| run.id.mode == 0).map(|(order, format)| {
                        Box::new(match ctx.field {
                            // a field mix: a pair of its channels, as they are
                            Some((to, k)) => crate::sound_field::Heard::ambix(order, format, nch, to as usize, k as usize),
                            None => crate::sound_field::Heard::new(order, format, nch, run.id.format, run.id.pair as usize, ctx.ears, ctx.rate),
                        })
                    });
                    Feed::Asset {
                        field,
                        until: if cut { known } else { 0 },
                        map: match run.id.pair as usize {
                            // (what is placed is decoded for its pair afterwards)
                            k if k == 0 || run.id.placed => crate::formats::ordered(nch, run.id.mode, layout, run.id.format, &run.id.order),
                            k => crate::formats::of_pair(nch, run.id.mode, layout, run.id.format, &run.id.order, k - 1),
                        },
                        nch,
                        scratch: vec![0.0; CHUNK * nch],
                        media: media.clone(),
                        a,
                    }
                }
                None => {
                    self.why = ctx.offline.then(|| format!("{}: {}", media.name, ctx.assets.why(media, *stream, ctx.rate).unwrap_or_else(|| unavailable(media, *stream))));
                    Feed::Missing
                }
            },
            RunSource::Nested { seq, angle, tracks } => match ctx.project.seq(*seq) {
                Some(s) if ctx.depth < crate::engine::MAX_DEPTH => {
                    let q = recorded::heard(ctx.project, s, *angle, *tracks, run.id.format, run.id.pair);
                    let mut st = Box::new(Stream::new(ctx.rate, ctx.depth + 1, *angle));
                    st.engine.rest = run.id.rest;
                    st.engine.origin = if let TimeMap::Shift(s) = run.id.map { ctx.origin - s } else { 0 };
                    st.engine.set_snapshot(ctx.project, &q, ctx.edge);
                    self.inside = Some((s.clone(), ctx.project.clone(), q));
                    let rev = self.backwards.then(|| Box::new(RevCache { cur: RevChunk::new(), next: RevChunk::new() }));
                    Feed::Nested { s: st, rev }
                }
                _ => Feed::Missing,
            },
            // (a field mix has no tones nor time code)
            RunSource::Tone { .. } | RunSource::Ltc { .. } if ctx.field.is_some() => Feed::Tone(0.0, 0.0),
            RunSource::Tone { hz, amp } => Feed::Tone(hz / ctx.rate as f64, *amp),
            RunSource::Ltc { rate, drop, origin, amp } => Feed::Ltc(Box::new(crate::ltc::Writer::new(*rate, *drop, ctx.rate, 0).level(*amp as f32)), *origin),
        };
    }
    pub fn missing(&self) -> bool {
        matches!(self.feed, Feed::Missing)
    }
    /// How a sound field is turned where the next quantum begins and where it ends, in degrees.
    fn turn(&mut self, from: [f64; 3], to: [f64; 3]) {
        if let Feed::Asset { field: Some(h), .. } = &mut self.feed {
            h.set_turn(from, to)
        }
    }
    /// Propagates a new project snapshot into nested engines.
    fn update(&mut self, run: &Run, project: &Arc<pn_model::Project>, edge: f64) {
        let RunSource::Nested { seq, angle, tracks } = &run.id.source else { return };
        match (project.seq(*seq), &mut self.feed) {
            (Some(q), Feed::Nested { s, rev }) => {
                // (the same timeline with the same recordings is heard as it was)
                let same = self.inside.as_ref().filter(|x| Arc::ptr_eq(&x.0, q) && x.1.media.same(&project.media)).map(|x| x.2.clone());
                let h = same.unwrap_or_else(|| recorded::heard(project, q, *angle, *tracks, run.id.format, run.id.pair));
                self.inside = Some((q.clone(), project.clone(), h.clone()));
                if !s.engine.same_snapshot(project, &h) {
                    s.engine.set_snapshot(project, &h, edge);
                    if let Some(c) = rev {
                        c.cur.base = i64::MIN;
                        c.next.base = i64::MIN;
                    }
                }
            }
            (None, _) => self.feed = Feed::Missing,
            _ => {}
        }
    }
    /// Gets ready to be read from virtual frame `v` on.
    fn prime(&mut self, v: i64, ctx: &Ctx) {
        match &mut self.feed {
            Feed::Nested { s, rev: None } => s.prime(v, ctx),
            Feed::Nested { s, rev: Some(c) } if !c.cur.has(-v) && !c.next.has(-v) => c.cur.fill(-v - REV_CHUNK as i64 + 1, s, ctx),
            _ => {}
        }
    }
    /// Work that may allocate, ahead of the reads.
    fn prefetch(&mut self, horizon: i64, ctx: &Ctx) {
        if let Feed::Nested { s, rev } = &mut self.feed {
            match rev {
                None => s.prefetch(horizon, ctx),
                Some(c) if c.cur.base != i64::MIN => {
                    let want = c.cur.base - REV_CHUNK as i64;
                    if c.next.base != want {
                        c.next.fill(want, s, ctx);
                    }
                }
                _ => {}
            }
        }
    }
    pub fn fetch(&mut self, v: i64, l: &mut [f32], r: &mut [f32], ctx: &Ctx) {
        let n = l.len();
        let real = if self.backwards { -(v + n as i64 - 1) } else { v };
        match &mut self.feed {
            Feed::Missing => {
                if let (true, Some(e)) = (ctx.offline, &self.why) {
                    ctx.fault.set(ctx.at, || e.clone());
                }
                l.fill(0.0);
                r.fill(0.0);
                return;
            }
            Feed::Asset { a, media, map, nch, scratch, until, field } => {
                if ctx.offline {
                    let end = (real + n as i64).min(a.frames());
                    if a.ready() < end
                        && let Err(e) = a.wait_until(end, &|| ctx.fault.stopped())
                    {
                        ctx.fault.set(ctx.at, || format!("{}: {e:#}", media.name));
                    }
                    if real < *until && real + n as i64 > a.frames() {
                        ctx.fault.set(ctx.at, || format!("{}: the file is shorter than it was when it was imported", media.name));
                    }
                }
                for (k, (l, r)) in l.chunks_mut(CHUNK).zip(r.chunks_mut(CHUNK)).enumerate() {
                    let s = &mut scratch[..l.len() * *nch];
                    a.read(real + (k * CHUNK) as i64, s);
                    if let Some(x) = &self.repairs {
                        x.frames(real + (k * CHUNK) as i64, s, *nch, ctx.rate as f64)
                    }
                    match field.as_deref_mut() {
                        Some(h) => h.hear(s, l, r, k * CHUNK, n, self.backwards),
                        None => map.apply(s, *nch, l, r),
                    }
                }
            }
            Feed::Tone(step, amp) => {
                // the phase follows from the frame: the same sample wherever it is read from
                for (i, (l, r)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                    let turns = (real + i as i64) as f64 * *step;
                    let v = (*amp * (std::f64::consts::TAU * (turns - turns.floor())).sin()) as f32;
                    (*l, *r) = (v, v)
                }
                if let Some(x) = &self.repairs {
                    x.sides(real, l, r, ctx.rate as f64)
                }
            }
            Feed::Ltc(w, origin) => {
                // the word follows from the frame, as the phase of a tone does
                let x = *origin + real as f64 * w.rate().fps() / ctx.rate as f64;
                let k = x.floor();
                w.seek(k as i64, ((x - k) * ctx.rate as f64 / w.rate().fps()).round() as i64);
                w.fill(l);
                r.copy_from_slice(l);
            }
            Feed::Nested { s, rev: None } => {
                s.render(real, l, r, ctx, &mut |_, _, _| {});
                if let Some(x) = &self.repairs {
                    x.sides(real, l, r, ctx.rate as f64)
                }
                return;
            }
            Feed::Nested { s, rev: Some(c) } => {
                // render forward in chunks, hand out backwards
                for i in 0..n {
                    let f = -(v + i as i64);
                    if !c.cur.has(f) {
                        let c = &mut **c;
                        std::mem::swap(&mut c.cur, &mut c.next);
                        if !c.cur.has(f) {
                            c.cur.fill(f - REV_CHUNK as i64 + 1, s, ctx);
                        }
                    }
                    let k = (f - c.cur.base) as usize;
                    l[i] = c.cur.l[k];
                    r[i] = c.cur.r[k];
                    if let Some(x) = &self.repairs {
                        x.sides(f, &mut l[i..=i], &mut r[i..=i], ctx.rate as f64)
                    }
                }
                return;
            }
        }
        if self.backwards {
            l.reverse();
            r.reverse();
        }
    }
}

enum Retime {
    /// Unity speed: virtual frame = n + shift.
    Direct(i64),
    Vari {
        win: Window,
        last_gain: f32,
    },
    Stretch(Box<Stretcher>),
}
pub(crate) struct Voice {
    pub run: Arc<Run>,
    reader: Reader,
    retime: Retime,
    chain: FxChain,
    /// It is put into the sound field.
    placed: Option<Box<Placed>>,
    /// First quantum this voice processes when it starts naturally.
    pub begin: i64,
    /// Gains [l, r] at the end of the last quantum, and the decaying offset of an edit glide.
    g: [f32; 2],
    off: [f32; 2],
    decay: f32,
    started: bool,
    primed: bool,
    /// Structural fade (edits): gain and change per quantum.
    pub fade: f32,
    pub step: f32,
}
/// Quanta of a structural fade (about 10 ms at 48 kHz).
const FADE_Q: f32 = 8.0;

impl Voice {
    pub fn new(run: &Arc<Run>, ctx: &Ctx) -> Voice {
        let placed = run.id.placed.then(|| Box::new(Placed::new(run, ctx.field, ctx.ears, ctx.rate)));
        let ctx = &own(run, ctx);
        let reader = Reader::new(run, ctx);
        let mut chain = if run.id.pair < 2 { FxChain::new(&run.afx, ctx.rate as f64) } else { FxChain::beside(&run.afx, ctx.rate as f64) };
        chain.origin = ctx.origin;
        let pitched = run.id.pitched();
        let retime = match (&run.id.map, pitched) {
            (TimeMap::Shift(s), false) => Retime::Direct(*s),
            (TimeMap::Mirror(c), false) => Retime::Direct(-*c),
            (_, false) if !run.id.preserve => {
                let m = run.id.map.max_speed().min(64.0);
                let span = 2 * resample::reach(m) as usize + (Q as f64 * m * 1.5) as usize + 64;
                Retime::Vari { win: Window::new(2 * span), last_gain: f32::NAN }
            }
            _ => Retime::Stretch(Box::new(Stretcher::new(
                ctx.rate,
                &run.id,
                (run.a, run.b),
                matches!(run.id.source, RunSource::Media { .. }),
            ))),
        };
        let lat = chain.latency() as i64;
        let begin = (run.a - lat).div_euclid(Q as i64) * Q as i64;
        Voice {
            run: run.clone(),
            reader,
            retime,
            chain,
            placed,
            begin,
            g: [0.0; 2],
            off: [0.0; 2],
            decay: (-(Q as f64) / (0.012 * ctx.rate as f64)).exp() as f32,
            started: false,
            primed: false,
            fade: 1.0,
            step: 0.0,
        }
    }
    /// Content quanta [begin, end) this voice contributes to.
    pub fn active(&self, c: i64) -> bool {
        c + Q as i64 > self.begin && c < self.run.b
    }
    pub fn finished(&self, c: i64) -> bool {
        c >= self.run.b || (self.fade <= 0.0 && self.step <= 0.0)
    }
    pub fn started(&self) -> bool {
        self.started
    }
    pub fn dying(&self) -> bool {
        self.step < 0.0 || self.fade <= 0.0
    }
    pub fn die(&mut self) {
        self.step = -1.0 / FADE_Q
    }
    pub fn fade_in(&mut self) {
        self.fade = 0.0;
        self.step = 1.0 / FADE_Q;
    }
    pub fn chain_settle(&self) -> usize {
        self.chain.settle() + self.chain.latency()
    }
    /// Everything that may allocate or take long, ahead of time: opening sources, warming up nested engines and stretchers.
    pub fn prefetch(&mut self, horizon: i64, ctx: &Ctx) {
        let ctx = &own(&self.run, ctx);
        if self.reader.missing() {
            self.reader.connect(&self.run.clone(), ctx);
        }
        if !self.started && !self.primed {
            self.primed = true;
            // first quantum that reads the source
            let n = self.run.a.div_euclid(Q as i64) * Q as i64;
            match &mut self.retime {
                Retime::Direct(s) => self.reader.prime(n + *s, ctx),
                Retime::Vari { .. } => {
                    let mut b = Block::ZERO;
                    self.read(n, &mut b, ctx);
                }
                Retime::Stretch(s) => {
                    let reader = &mut self.reader;
                    s.prime(n, &self.run.id, ctx.rate, &mut |v, l, r| reader.fetch(v, l, r, ctx));
                }
            }
        }
        self.reader.prefetch(horizon, ctx);
    }
    /// How it is stretched, if it is (`Stretcher::way`).
    pub fn way(&mut self, ctx: &Ctx) -> Option<i32> {
        if !matches!(self.retime, Retime::Stretch(_)) {
            return None;
        }
        self.prefetch(self.run.a, ctx);
        match &self.retime {
            Retime::Stretch(s) => Some(s.way()),
            _ => None,
        }
    }
    pub fn update_project(&mut self, p: &Arc<pn_model::Project>, edge: f64) {
        let run = self.run.clone();
        self.reader.update(&run, p, edge);
    }
    /// Continues with an edited run that reads the same audio. False when the edit changes what is audible right now too abruptly.
    pub fn adopt(&mut self, run: &Arc<Run>, now: i64, rate: u32) -> bool {
        if !run.id.same(&self.run.id) || !self.chain.same_shape(&run.afx) {
            return false;
        }
        if self.started {
            if now < run.a || now >= run.b || (envelope(&self.run, now) - envelope(run, now)).abs() > 0.02 {
                return false;
            }
            let g = gains(run, now, rate);
            let cur: [f32; 2] = std::array::from_fn(|i| self.g[i] - g[i]);
            self.off = cur;
        }
        let m = run.member(now);
        let t = Time::from_scale(now, rate as i64) - m.base;
        self.chain.set(&run.afx, t);
        if let Some(p) = &mut self.placed {
            p.moved(m, t)
        }
        self.run = run.clone();
        if !self.started {
            self.begin = (run.a - self.chain.latency() as i64).div_euclid(Q as i64) * Q as i64;
        }
        true
    }
    fn read(&mut self, n: i64, b: &mut Block, ctx: &Ctx) {
        let run = &self.run;
        // nothing of the source is heard before the audible start
        if n + Q as i64 <= run.a {
            b.clear();
            return;
        }
        // the turn of a sound field
        if run.id.turn.iter().any(|k| k.animated() || k.at(Time::ZERO) != 0.0) {
            let at = |n: i64| {
                let t = Time::from_scale(n, ctx.rate as i64) - run.id.base;
                run.id.turn.each_ref().map(|k| k.at(t) as f64)
            };
            self.reader.turn(at(n), at(n + Q as i64));
        }
        let [l, r] = &mut b.ch;
        match &mut self.retime {
            Retime::Direct(s) => self.reader.fetch(n + *s, l, r, ctx),
            Retime::Vari { win, last_gain } => {
                let sg = if self.reader.backwards { -1.0 } else { 1.0 };
                let (p0, p1) = (run.id.map.pos(n, ctx.rate) * sg, run.id.map.pos(n + Q as i64, ctx.rate) * sg);
                let step = (p1 - p0) / Q as f64;
                let ratio = step.abs().min(64.0);
                let reach = resample::reach(ratio);
                let (lo, hi) = (p0.min(p1).floor() as i64 - reach, p0.max(p1).ceil() as i64 + reach + 1);
                let reader = &mut self.reader;
                win.ensure(lo, hi, |s, l, r| reader.fetch(s, l, r, ctx));
                let (wl, wr, base) = (win.left(), win.right(), win.base());
                // a stalled ramp would hold one sample: fade it away
                let g1 = ((ratio - 0.01) / 0.02).clamp(0.0, 1.0) as f32;
                // (nothing was in front of the first quantum: it is as it is)
                let g0 = if last_gain.is_nan() { g1 } else { *last_gain };
                let dg = (g1 - g0) / Q as f32;
                *last_gain = g1;
                for i in 0..Q {
                    let v = resample::sample(wl, wr, base, p0 + step * i as f64, ratio);
                    let g = g0 + dg * i as f32;
                    l[i] = v[0] * g;
                    r[i] = v[1] * g;
                }
            }
            Retime::Stretch(s) => {
                let reader = &mut self.reader;
                s.process(n, &run.id, b, ctx.rate, &mut |v, l, r| reader.fetch(v, l, r, ctx));
            }
        }
        if n < run.a {
            let k = (run.a - n) as usize;
            for c in &mut b.ch {
                c[..k].fill(0.0);
            }
        }
        if run.micro_in > 0 && n < run.a + run.micro_in {
            let [l, r] = &mut b.ch;
            for (i, (l, r)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                let x = (n + i as i64 - run.a) as f64 + 0.5;
                if x < run.micro_in as f64 {
                    let g = crate::plan::FadeCurve::SCurve.gain(x / run.micro_in as f64);
                    *l *= g;
                    *r *= g;
                }
            }
        }
    }
    /// Adds the output quantum for content [c, c + Q) to `bus`.
    pub fn process(&mut self, c: i64, bus: &mut Block, ctx: &Ctx) {
        if self.placed.is_none() {
            return self.level(c, bus, ctx);
        }
        // its sound, then where it is
        let mut x = Block::ZERO;
        self.level(c, &mut x, &own(&self.run, ctx));
        let (m, at) = (self.run.member(c + Q as i64), |n: i64| Time::from_scale(n, ctx.rate as i64));
        if let Some(p) = &mut self.placed {
            p.put(&mut x, m, (at(c) - m.base, at(c + Q as i64) - m.base), bus)
        }
    }
    fn level(&mut self, c: i64, bus: &mut Block, ctx: &Ctx) {
        let lat = self.chain.latency() as i64;
        let base = self.run.member(c).base;
        if !self.started {
            self.started = true;
            self.chain.reset(c, base);
            self.g = gains(&self.run, c, ctx.rate);
        }
        let mut b = Block::ZERO;
        self.read(c + lat, &mut b, ctx);
        if !self.chain.is_empty() {
            b.sanitize();
            self.chain.process(&mut b, c, base);
            if ctx.offline && let Some((id, why)) = self.chain.fault() {
                ctx.fault.set(ctx.at, || format!("{id}: {why}"));
            }
        }
        // level: automation ramp + edit glide
        let run = &self.run;
        let g0 = self.g;
        let g1 = gains(run, c + Q as i64, ctx.rate);
        let mut to: [f32; 2] = std::array::from_fn(|i| g1[i] + self.off[i] * self.decay);
        for o in &mut self.off {
            *o *= self.decay;
            if o.abs() < 1e-5 {
                *o = 0.0;
            }
        }
        if self.off == [0.0; 2] {
            to = g1;
        }
        self.g = to;
        let f0 = self.fade;
        let f1 = (f0 + self.step).clamp(0.0, 1.0);
        self.fade = f1;
        if self.step > 0.0 && f1 >= 1.0 {
            self.step = 0.0;
        }
        let end = c + Q as i64;
        let shaped = run.rise.is_some_and(|r| (c as f64) < r.x1)
            || run.fall.is_some_and(|f| end as f64 > f.x0)
            || end > run.b - run.micro_out
            || c < run.a;
        let (a, z): ([f32; 2], [f32; 2]) = (std::array::from_fn(|k| g0[k] * f0), std::array::from_fn(|k| to[k] * f1));
        if !shaped {
            for k in 0..2 {
                let d = (z[k] - a[k]) / Q as f32;
                if d == 0.0 {
                    for (o, x) in bus.ch[k].iter_mut().zip(&b.ch[k]) {
                        *o += x * a[k];
                    }
                } else {
                    for (i, (o, x)) in bus.ch[k].iter_mut().zip(&b.ch[k]).enumerate() {
                        *o += x * (a[k] + d * i as f32);
                    }
                }
            }
            return;
        }
        let env: [f32; Q] = std::array::from_fn(|i| envelope(run, c + i as i64));
        for k in 0..2 {
            let d = (z[k] - a[k]) / Q as f32;
            for (i, (o, x)) in bus.ch[k].iter_mut().zip(&b.ch[k]).enumerate() {
                *o += x * (a[k] + d * i as f32) * env[i];
            }
        }
    }
}
/// What is put into the sound field is read as what it is: not as a pair of a field mix, and not for the ears yet.
fn own<'a>(run: &Run, ctx: &Ctx<'a>) -> Ctx<'a> {
    if run.id.placed { Ctx { field: None, ears: false, ..*ctx } } else { *ctx }
}
/// Fades, crossfades and edges at sample n.
fn envelope(run: &Run, n: i64) -> f32 {
    if n < run.a || n >= run.b {
        return 0.0;
    }
    let mut g = 1.0;
    if let Some(r) = &run.rise {
        g *= r.rise(n);
    }
    if let Some(f) = &run.fall {
        g *= f.fall(n);
    }
    if run.micro_out > 0 && n >= run.b - run.micro_out {
        g *= crate::plan::FadeCurve::SCurve.gain(((run.b - n) as f64 - 0.5) / run.micro_out as f64);
    }
    g
}
/// Clip volume and pan at sample n.
fn gains(run: &Run, n: i64, rate: u32) -> [f32; 2] {
    let m = run.member(n);
    let t = if m.gain.animated() || m.pan.animated() { Time::from_scale(n, rate as i64) - m.base } else { Time::ZERO };
    let v = fader(m.gain.at(t));
    let [l, r] = pan_gains(m.pan.at(t));
    [v * l, v * r]
}
