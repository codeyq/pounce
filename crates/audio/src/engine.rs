//! The sequence engine. Signal flow per audio track:
//!
//!   voices (clips) -> insert effects [key] -> phase/gate/EQ/compressor -> limiter -> look-ahead delay -> duck x fader x pan/width x mute -> sum
//!
//! and for the program bus: sum -> insert effects -> strip -> fader -> true-peak limiter. Between them: buses, sends and groups (`graph`).
//!
//! Sources are random access, so latency is compensated by reading ahead instead of delaying: every stage works on the content time that
//! leaves the engine at the right output sample. Everything runs on a grid of `Q`-frame quanta anchored at sequence sample 0, which makes
//! the result independent of the caller's block sizes. The fixed delay before the faders lets duckers hear their key early and makes the
//! order of tracks irrelevant. Gates and compressors may listen to another track: to its sound at [key], at the same place of the timeline, to
//! the sample; since that lies before its own dynamics, two tracks can be each other's key. A plug-in with a second input hears the same; it stands in
//! front of [key], so that a track that it listens to is made as much earlier as the plug-in is fed earlier than it is heard (`lead`), and waits that long.
use crate::bed::{self, Bed, PAIRS};
use crate::dsp::dynamics::linked;
use crate::dsp::limiter::Limiter;
use crate::dsp::{Block, Q};
use crate::fx::FxChain;
use crate::graph::{Graph, Group, Outs};
use crate::meter::{BusMeter, Levels};
use crate::plan::{Run, RunSource, compile, compile_pair};
use crate::source::Assets;
use crate::strip::{Key, Post, Strip};
use crate::voice::Voice;
use parking_lot::Mutex;
use pn_base::{Id, Time};
use pn_model::duck::Ear;
use pn_model::{ChannelFormat, Effect, Heard, ParamSet, Project, Sequence, Track, schemas::ta};
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

pub(crate) const MAX_DEPTH: u8 = 6;
/// The first problem of an offline render, with its place in the timeline. (Realtime playback goes on with silence.) Effects warm up on what
/// is in front of a render and limiters look ahead behind it: what they read there is not in the result.
#[derive(Default)]
pub(crate) struct Fault {
    /// Where the render begins; the problem.
    first: Mutex<(i64, Option<(i64, String)>)>,
    /// Do not wait for media any more.
    pub stop: OnceLock<Arc<AtomicBool>>,
}
impl Fault {
    /// A render begins at this sample.
    pub fn begin(&self, from: i64) {
        *self.first.lock() = (from, None);
    }
    pub fn set(&self, at: i64, e: impl FnOnce() -> String) {
        let mut g = self.first.lock();
        if at >= g.0 && g.1.as_ref().is_none_or(|x| at < x.0) {
            g.1 = Some((at, e()));
        }
    }
    /// What went wrong before sample `to`.
    pub fn take(&self, to: i64) -> Option<String> {
        self.first.lock().1.take_if(|x| x.0 < to).map(|x| x.1)
    }
    pub fn stopped(&self) -> bool {
        self.stop.get().is_some_and(|s| s.load(Relaxed))
    }
}
/// Largest number of quanta rendered per pass.
pub(crate) const MAX_PASS: usize = 64;
/// Voices are created this many frames before they are needed.
const LOOKAHEAD: i64 = 4096;

#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    pub project: &'a Arc<Project>,
    pub assets: &'a dyn Assets,
    pub fault: &'a Fault,
    pub rate: u32,
    /// Wait for media that is still being conformed.
    pub offline: bool,
    pub parallel: bool,
    /// Anti-click ramp in seconds.
    pub edge: f64,
    /// Longest pre-roll after a seek in seconds.
    pub preroll: f64,
    pub depth: u8,
    /// Where sample 0 of the timeline that is played is in the outermost one.
    pub origin: i64,
    /// Timeline sample of the outermost sequence that is being made.
    pub at: i64,
    /// `RenderOpts::field`.
    pub field: Option<(u8, u8)>,
    /// What is heard is for a listener, who may ask for sound fields binaurally.
    pub ears: bool,
}
/// Frames that the faders of tracks listen ahead.
pub(crate) fn look(rate: u32) -> usize {
    Q * 16 * ((rate as f64 / 50000.0).ceil() as usize).clamp(1, 4)
}
fn q_up(n: usize) -> usize {
    n.div_ceil(Q) * Q
}

// ------------------------------------------------------------------ track
pub(crate) struct TrackEngine {
    pub id: Id,
    track: Arc<Track>,
    rate: u32,
    runs: Vec<Arc<Run>>,
    voices: Vec<Voice>,
    /// Finished voices waiting to be freed outside the render path.
    retired: Vec<Voice>,
    pub chain: FxChain,
    pub strip: Strip,
    lim: Limiter,
    pub lim_gr: f32,
    pub post: Post,
    /// What it goes to: the format of the main output or of a bus.
    goes: ChannelFormat,
    outs: Outs,
    group: Group,
    delay: Vec<Block>,
    dpos: usize,
    pub out: Vec<Block>,
    key: Vec<f32>,
    /// The quantum between the insert effects and the strip: its sound, whether it is made at all, whether a clip is in it.
    dry: Block,
    made: bool,
    active: bool,
    /// Its levels, for those who listen to it, per quantum of a pass.
    taps: Vec<[f32; Q]>,
    tapped: bool,
    /// It listens to another track or is listened to by one.
    together: bool,
    /// Frames that its inserts are ahead of what plug-ins of others, which listen to it, put out; its last quanta behind the inserts, and where the newest begins.
    lead: usize,
    early: Vec<Block>,
    early_at: i64,
    newest: usize,
    /// Its sound between the inserts and the strip, per quantum of a pass, for plug-ins of buses that listen to it.
    wide: Vec<Block>,
    idle: bool,
    quiet: usize,
    /// Not rendered at all (muted / soloed away).
    asleep: bool,
    needs_seek: bool,
    /// Target of the mute ramp.
    audible: bool,
    muted: bool,
    pub levels: Levels,
    /// Which pair of its channels this is, see `Identity::pair`, and the others of a track that keeps them.
    pair: u8,
    more: Vec<TrackEngine>,
}
impl TrackEngine {
    fn new(t: &Arc<Track>, p: &Project, s: &Sequence, rate: u32, edge: f64, pass: usize, rest: f64) -> TrackEngine {
        let n = s.keeps(t.id) as u8;
        let mut e = TrackEngine::of_pair(t, p, s, (n > 1) as u8, rate, edge, pass, rest);
        e.more = (2..=n).map(|k| TrackEngine::of_pair(t, p, s, k, rate, edge, pass, rest)).collect();
        e
    }
    #[allow(clippy::too_many_arguments)]
    fn of_pair(t: &Arc<Track>, p: &Project, s: &Sequence, pair: u8, rate: u32, edge: f64, pass: usize, rest: f64) -> TrackEngine {
        let r = rate as f64;
        let look = look(rate) / Q;
        let mut post = Post::new(&t.audio, r);
        post.in_bed(s.beds());
        post.route = t.feed.channels;
        // (the centre and the LFE stand nowhere between left and right)
        post.plain = pair == 2;
        TrackEngine {
            pair,
            more: vec![],
            id: t.id,
            track: t.clone(),
            rate,
            runs: compile_pair(p, t, pair, rate, edge, rest),
            voices: Vec::with_capacity(16),
            retired: Vec::with_capacity(64),
            chain: if pair < 2 { FxChain::new(&t.afx, r) } else { FxChain::beside(&t.afx, r) },
            strip: Strip::new(&t.audio, r),
            lim: Limiter::new(r),
            lim_gr: 0.0,
            post,
            goes: ChannelFormat::Stereo,
            outs: Outs::new(&t.feed, t.id, &|_, _| true, rate),
            group: Group::new(s, t.feed.vca, rate),
            delay: vec![Block::ZERO; look],
            dpos: 0,
            out: vec![Block::ZERO; pass],
            key: vec![0.0; pass],
            dry: Block::ZERO,
            made: false,
            active: false,
            taps: vec![[0.0; Q]; pass],
            tapped: false,
            together: false,
            lead: 0,
            early: vec![],
            early_at: i64::MIN,
            newest: 0,
            wide: vec![],
            idle: true,
            quiet: 0,
            asleep: false,
            needs_seek: false,
            audible: true,
            muted: t.muted,
            levels: Levels::new(r),
        }
    }
    fn look(&self) -> usize {
        self.delay.len() * Q
    }
    /// Frames between a voice's output and the fader.
    fn latency(&self) -> usize {
        self.look() + self.lim.latency() + self.lead + self.chain.latency()
    }
    /// Its inserts are to be that much earlier than it needs them itself. Not in the render path.
    fn set_lead(&mut self, frames: usize) {
        self.lead = frames;
        self.early = vec![Block::ZERO; if frames > 0 { frames / Q + 2 } else { 0 }];
        (self.early_at, self.newest) = (i64::MIN, 0);
        self.more.iter_mut().for_each(|m| m.set_lead(frames));
    }
    /// A quantum behind the inserts, which begins at `at`, is kept for those who listen; what it keeps back comes out.
    fn keep(&mut self, b: Block, at: i64) -> Block {
        let n = self.early.len();
        if n == 0 {
            return b;
        }
        self.newest = (self.newest + 1) % n;
        self.early[self.newest] = b;
        self.early_at = at;
        self.early[(self.newest + n - self.lead / Q) % n]
    }
    /// What it sounds like behind its inserts at sample `at`, for plug-ins of others; silence where it is not made.
    fn early(&self, at: i64) -> Block {
        let n = self.early.len();
        let back = (self.early_at.saturating_sub(at)).max(-1) / Q as i64;
        if n == 0 || self.early_at == i64::MIN || self.early_at < at || back as usize >= n {
            return Block::ZERO;
        }
        let of = |t: &TrackEngine| t.early[(t.newest + n - back as usize) % n];
        if self.more.is_empty() {
            return of(self);
        }
        let mut w = bed::SILENT;
        w[0] = of(self);
        w[1..].iter_mut().zip(&self.more).for_each(|(b, m)| *b = of(m));
        bed::lo_ro(&w[..1 + self.more.len()])
    }
    fn settle(&self) -> usize {
        let p = &self.strip.live;
        let ms = |v: f32| (v as f64 * 1e-3 * self.rate as f64) as usize;
        let lim = if p.on(ta::LIM_ON) { ms(6.0 * p.f(ta::LIM_RELEASE)) } else { 0 };
        let duck = if p.on(ta::DUCK_ON) { ms(150.0 + 3.0 * p.f(ta::DUCK_RELEASE)) } else { 0 };
        (self.strip.settle() + self.chain.settle()).max(lim).max(duck)
    }
    fn reset(&mut self, c0: i64, audible: bool) {
        for v in self.voices.drain(..) {
            if self.retired.len() < self.retired.capacity() {
                self.retired.push(v);
            }
        }
        self.idle = true;
        self.quiet = 0;
        self.delay.fill(Block::ZERO);
        self.early.fill(Block::ZERO);
        self.early_at = i64::MIN;
        self.post.reset(c0, audible);
        self.outs.reset(c0);
        self.group.reset(c0);
        self.lim_gr = 0.0;
        self.levels.reset();
        self.more.iter_mut().for_each(|m| m.reset(c0, audible));
    }
    /// Adopts the ways of an edited track.
    fn route(&mut self, t: &Track, s: &Sequence, heard: &Heard, c0: i64) {
        let now = Time::from_scale(c0, self.rate as i64);
        self.post.in_bed(s.beds());
        self.post.route = t.feed.channels;
        self.outs.set(&t.feed, t.id, &|i, e| heard.open(i, e), heard.sounds(t.id), now);
        self.group.set(s, t.feed.vca, now);
    }
    /// It goes somewhere else now, and that has not as many channels: what it was fades out there, as what it is now comes here.
    fn turns(&self, t: &Track, s: &Sequence) -> bool {
        (self.track.feed.out, self.track.feed.sends_only) != (t.feed.out, t.feed.sends_only) && self.goes.pairs() != s.goes_into(t.id).pairs()
    }
    /// First run that is still audible at or after `from`.
    fn first_run(&self, from: i64) -> usize {
        self.runs.partition_point(|r| r.b <= from)
    }
    /// Creates the voices whose runs start before `to`.
    fn schedule(&mut self, from: i64, to: i64, seeking: bool, ctx: &Ctx) {
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].finished(from) {
                let v = self.voices.swap_remove(i);
                if self.retired.len() < self.retired.capacity() {
                    self.retired.push(v);
                }
            } else {
                i += 1;
            }
        }
        for i in self.first_run(from)..self.runs.len() {
            let run = &self.runs[i];
            if run.a >= to {
                break;
            }
            if self.voices.iter().any(|v| Arc::ptr_eq(&v.run, run) && !v.dying()) {
                continue;
            }
            let mut v = Voice::new(run, ctx);
            if !seeking && v.begin < from {
                // an edit made this run appear under the playhead
                v.fade_in();
                let warm = (v.chain_settle().min(ctx.rate as usize / 4) / Q) as i64;
                let mut sink = Block::ZERO;
                for k in (1..=warm).rev() {
                    let c = from - k * Q as i64;
                    if v.active(c) {
                        v.process(c, &mut sink, ctx);
                    }
                }
                v.fade_in();
            }
            self.voices.push(v);
        }
        self.more.iter_mut().for_each(|m| m.schedule(from, to, seeking, ctx));
    }
    /// Renders `nq` quanta of pre-fader signal; `c0` is the content time at the fader. What listens to another track hears silence here: it is
    /// warming up alone, or leaving.
    fn render(&mut self, c0: i64, nq: usize, ctx: &Ctx) {
        self.look_for_faults(c0, ctx);
        self.chain.hush();
        self.more.iter_mut().for_each(|m| m.chain.hush());
        for q in 0..nq {
            let c = c0 + (q * Q) as i64;
            self.sound(c, q, ctx);
            self.shape(c, q, self.strip.keyed().map(|k| k.map(|_| &SILENCE)));
        }
    }
    fn look_for_faults(&self, c0: i64, ctx: &Ctx) {
        if ctx.offline && let Some((id, why)) = self.chain.fault() {
            ctx.fault.set(c0, || format!("{id}: {why}"));
        }
        self.more.iter().for_each(|m| m.look_for_faults(c0, ctx));
    }
    /// Something is in it at `c`, or still rings.
    fn wants(&self, c: i64) -> bool {
        let v = c + self.latency() as i64;
        !self.idle || self.voices.iter().any(|x| x.active(v))
    }
    /// All its pairs, which are made as one or not at all.
    fn sound(&mut self, c: i64, q: usize, ctx: &Ctx) {
        if self.more.is_empty() {
            self.sound_one(c, q, ctx, false);
            if let Some(w) = self.wide.get_mut(q) {
                *w = if self.made { self.dry } else { Block::ZERO };
            }
            return;
        }
        let any = self.wants(c) || self.more.iter().any(|m| m.wants(c));
        self.sound_one(c, q, ctx, any);
        self.more.iter_mut().for_each(|m| m.sound_one(c, q, ctx, any));
        if self.tapped && any {
            self.taps[q] = bed::levels(&self.pairs_of(|t| &t.dry)[..1 + self.more.len()]);
        }
        if !self.wide.is_empty() {
            self.wide[q] = if any { bed::lo_ro(&self.pairs_of(|t| &t.dry)[..1 + self.more.len()]) } else { Block::ZERO };
        }
    }
    /// One block of each of its pairs.
    fn pairs_of(&self, of: impl Fn(&TrackEngine) -> &Block) -> Bed {
        let mut w = bed::SILENT;
        w[0] = *of(self);
        for (b, m) in w[1..].iter_mut().zip(&self.more) {
            *b = *of(m);
        }
        w
    }
    /// The strip of all pairs as one: the same filters, and one gain of gate, compressor and limiter for all of them, by the loudest channel.
    fn shape(&mut self, c: i64, q: usize, keys: [Key; 2]) {
        if self.more.is_empty() {
            return self.shape_one(c, q, keys);
        }
        if !self.made {
            self.out[q].clear();
            self.key[q] = 0.0;
            self.more.iter_mut().for_each(|m| m.out[q].clear());
            return;
        }
        let s = c + (self.look() + self.lim.latency()) as i64;
        let n = 1 + self.more.len();
        let mut all = self.pairs_of(|t| &t.dry);
        let w = &mut all[..n];
        self.strip.begin(&mut w[0], s);
        self.more.iter_mut().zip(&mut w[1..]).for_each(|(m, b)| m.strip.begin(b, s));
        if self.strip.gates() {
            let own = bed::levels(w);
            let key = keys[0].unwrap_or(&own);
            self.strip.gate(&mut w[0], key);
            self.more.iter_mut().zip(&mut w[1..]).for_each(|(m, b)| m.strip.gate(b, key));
        }
        self.strip.equalise(&mut w[0]);
        self.more.iter_mut().zip(&mut w[1..]).for_each(|(m, b)| m.strip.equalise(b));
        if self.strip.compresses() {
            let own = bed::levels(w);
            let key = keys[1].unwrap_or(&own);
            self.strip.compress(&mut w[0], key);
            self.more.iter_mut().zip(&mut w[1..]).for_each(|(m, b)| m.strip.compress(b, key));
        } else {
            self.strip.comp_gr = 0.0;
        }
        let p = &self.strip.live;
        let (ceiling, release, on) = (p.f(ta::LIM_CEILING), p.f(ta::LIM_RELEASE), p.on(ta::LIM_ON));
        let (mut need, mut busy) = self.lim.detect(&w[0], ceiling, on);
        for (m, b) in self.more.iter_mut().zip(&w[1..]) {
            let (x, y) = m.lim.detect(b, ceiling, on);
            need.iter_mut().zip(&x).for_each(|(n, x)| *n = n.min(*x));
            busy |= y;
        }
        self.lim_gr = self.lim.apply(&mut w[0], &need, busy, release);
        self.more.iter_mut().zip(&mut w[1..]).for_each(|(m, b)| _ = m.lim.apply(b, &need, busy, release));
        let pk = w.iter().map(|b| b.peak_max()).fold(0.0f32, f32::max);
        self.key[q] = pk;
        let active = self.active || self.more.iter().any(|m| m.active);
        let d = self.dpos;
        self.out[q] = std::mem::replace(&mut self.delay[d], w[0]);
        self.dpos = (d + 1) % self.delay.len();
        for (m, b) in self.more.iter_mut().zip(&w[1..]) {
            m.out[q] = std::mem::replace(&mut m.delay[d], *b);
            m.dpos = self.dpos;
        }
        if active || pk > 1e-7 {
            self.quiet = 0;
        } else {
            self.quiet += 1;
            if self.quiet > self.delay.len() + self.early.len() + 4 + self.chain.settle() / Q {
                self.idle = true;
                self.more.iter_mut().for_each(|m| m.idle = true);
            }
        }
    }
    /// Clips and insert effects of the quantum that is at the fader at `c`.
    fn sound_one(&mut self, c: i64, q: usize, ctx: &Ctx, anyway: bool) {
        let s = c + (self.look() + self.lim.latency()) as i64;
        // (where its inserts are: ahead of its strip when somebody listens)
        let h = s + self.lead as i64;
        let v = h + self.chain.latency() as i64;
        self.active = self.voices.iter().any(|x| x.active(v));
        self.made = !self.idle || self.active || anyway;
        if !self.made {
            self.taps[q] = SILENCE;
            self.keep(Block::ZERO, h);
            return;
        }
        if self.idle {
            self.idle = false;
            self.quiet = 0;
            self.chain.reset(h, Time::ZERO);
            self.strip.reset(s);
            self.lim.reset();
            self.delay.fill(Block::ZERO);
        }
        let mut b = Block::ZERO;
        let ctx = &Ctx { at: if ctx.depth == 0 { v } else { ctx.at }, ..*ctx };
        for x in &mut self.voices {
            if x.active(v) && !(x.dying() && x.finished(v)) {
                x.process(v, &mut b, ctx);
            }
        }
        b.sanitize();
        self.chain.process(&mut b, h, Time::ZERO);
        let b = self.keep(b, h);
        self.taps[q] = if self.tapped { linked(&b) } else { SILENCE };
        self.dry = b;
    }
    /// Strip, limiter and look-ahead delay of the same quantum.
    fn shape_one(&mut self, c: i64, q: usize, keys: [Key; 2]) {
        if !self.made {
            self.out[q].clear();
            self.key[q] = 0.0;
            return;
        }
        let s = c + (self.look() + self.lim.latency()) as i64;
        let mut b = self.dry;
        self.strip.process_keyed(&mut b, s, keys);
        let p = &self.strip.live;
        self.lim_gr = self.lim.process(&mut b, p.f(ta::LIM_CEILING), p.f(ta::LIM_RELEASE), p.on(ta::LIM_ON));
        let pk = b.peak_max();
        self.key[q] = pk;
        self.out[q] = std::mem::replace(&mut self.delay[self.dpos], b);
        self.dpos = (self.dpos + 1) % self.delay.len();
        if self.active || pk > 1e-7 {
            self.quiet = 0;
        } else {
            self.quiet += 1;
            if self.quiet > self.delay.len() + self.early.len() + 4 + self.chain.settle() / Q {
                self.idle = true;
            }
        }
    }
    /// Fader, group and ways of a track that keeps its channels; `w` is room. What its sends take, and what is returned, is the stereo of it.
    fn channels(&mut self, q: usize, c: i64, key: f32, audible: bool, w: &mut Bed, to: &mut dyn FnMut(Id, ChannelFormat, usize, &Block)) -> Block {
        let n = 1 + self.more.len();
        let w = &mut w[..];
        w[..n].copy_from_slice(&self.pairs_of(|t| &t.out[q])[..n]);
        let pre = if self.outs.pre() { bed::lo_ro(&w[..n]) } else { Block::ZERO };
        let a0 = self.post.audible;
        self.post.process(&mut w[0], c, key, audible);
        self.more.iter_mut().zip(&mut w[1..n]).for_each(|(m, b)| m.post.process(b, c, key, audible));
        let (x, y) = self.group.step(c);
        w[..n].iter_mut().for_each(|b| b.ramp(x, y));
        let stereo = bed::lo_ro(&w[..n]);
        self.levels.push(&stereo);
        let mut all = bed::SILENT;
        all[..n].copy_from_slice(&w[..n]);
        let mask = (1u8 << n) - 1;
        self.outs.run(&pre, &stereo, Some((&all, mask, self.track.feed.format)), (a0, self.post.audible), c, to);
        stereo
    }
    /// Re-enters the mix at content time `c0` (unmuted, newly added, rebuilt): warms up on the past, the caller fades it in.
    fn catch_up(&mut self, c0: i64, ctx: &Ctx) {
        let want = self.settle().min((ctx.preroll * self.rate as f64) as usize);
        let pre = q_up(self.latency() + want);
        self.reset(c0, false);
        let mut c = c0 - pre as i64;
        while c < c0 {
            let n = (((c0 - c) / Q as i64) as usize).min(self.out.len()).min(8);
            let v = c + self.latency() as i64;
            self.schedule(v, v + (n * Q) as i64 + LOOKAHEAD, true, ctx);
            self.render(c, n, ctx);
            c += (n * Q) as i64;
        }
        self.needs_seek = false;
        self.asleep = false;
    }
    /// Adopts an edited track. `c0` is the content time at the fader of the next quantum.
    fn update(&mut self, t: &Arc<Track>, p: &Arc<Project>, c0: i64, edge: f64, rest: f64) {
        let stale = self.runs.iter().any(|r| match &r.id.source {
            RunSource::Media { media, .. } => p.media_item(media.id).is_none_or(|m| !Arc::ptr_eq(m, media)),
            RunSource::Nested { seq, .. } => p.seq(*seq).is_none(),
            RunSource::Tone { .. } | RunSource::Ltc { .. } => false,
        });
        let same = Arc::ptr_eq(t, &self.track);
        let v0 = c0 + self.latency() as i64;
        if !same || stale {
            self.runs = compile_pair(p, t, self.pair, self.rate, edge, rest);
            for v in &mut self.voices {
                if v.dying() {
                    continue;
                }
                let at = v0;
                let hit = self
                    .runs
                    .iter()
                    .find(|r| r.id.same(&v.run.id) && r.a < v.run.b.max(at + LOOKAHEAD) && r.b > at && (r.a <= at || !v.started()));
                if !hit.is_some_and(|r| v.adopt(r, at, self.rate)) {
                    if v.started() {
                        v.die();
                    } else {
                        v.fade = 0.0;
                        v.step = -1.0;
                    }
                }
            }
        }
        for v in &mut self.voices {
            v.update_project(p, edge);
        }
        if !same {
            let s = Time::from_scale(v0 - self.chain.latency() as i64, self.rate as i64);
            self.strip.live.set(&t.audio, s);
            self.chain.set(&t.afx, s);
            self.post.live.set(&t.audio, Time::from_scale(c0, self.rate as i64));
            self.track = t.clone();
            self.muted = t.muted;
        }
        self.more.iter_mut().for_each(|m| m.update(t, p, c0, edge, rest));
    }
}

// ------------------------------------------------------------------ master
/// The strip of one pair of channels of the main output.
pub(crate) struct Lane {
    pub chain: FxChain,
    pub strip: Strip,
    pub post: Post,
    pub lim: Limiter,
    pub lim_gr: f32,
}
impl Lane {
    /// The pair `k` (0: L and R) of a strip with these effects and values.
    pub fn new(k: usize, fx: &[Effect], p: &ParamSet, rate: f64) -> Lane {
        let mut post = Post::new(p, rate);
        post.plain = k == 1;
        let chain = if k == 0 { FxChain::new(fx, rate) } else { FxChain::beside(fx, rate) };
        Lane { chain, strip: Strip::new(p, rate), post, lim: Limiter::new(rate), lim_gr: 0.0 }
    }
}
pub(crate) struct Master {
    rate: u32,
    /// One for each pair; the first is L and R.
    pub lanes: Vec<Lane>,
    muted: bool,
    /// Mono: both channels are their mean. How far it is, 0 to 1, and where it goes.
    fold: f32,
    mono: bool,
}
impl Master {
    fn new(s: &Sequence, rate: u32) -> Master {
        let r = rate as f64;
        let lane = |k: usize| Lane::new(k, &s.master_fx, &s.master, r);
        let mono = s.main_format == ChannelFormat::Mono;
        Master { rate, lanes: (0..s.main_format.pairs()).map(lane).collect(), muted: s.master_muted, fold: mono as u8 as f32, mono }
    }
    /// The same effects for as many pairs: an edit only changed values.
    fn fits(&self, s: &Sequence) -> bool {
        self.lanes.len() == s.main_format.pairs() && self.lanes[0].chain.same_shape(&s.master_fx)
    }
    pub fn latency(&self) -> usize {
        let l = &self.lanes[0];
        l.chain.latency() + l.lim.latency()
    }
    fn settle(&self) -> usize {
        let l = &self.lanes[0];
        let p = &l.strip.live;
        let lim = if p.on(ta::LIM_ON) { (6e-3 * p.f(ta::LIM_RELEASE) as f64 * self.rate as f64) as usize } else { 0 };
        (l.strip.settle() + l.chain.settle()).max(lim)
    }
    fn reset(&mut self, n: i64) {
        for l in &mut self.lanes {
            let s = n + l.lim.latency() as i64;
            l.chain.reset(s, Time::ZERO);
            l.strip.reset(s);
            l.post.reset(s, !self.muted);
            l.lim.reset();
            l.lim_gr = 0.0;
        }
        self.fold = self.mono as u8 as f32;
    }
    fn set(&mut self, s: &Sequence, n: i64) {
        for l in &mut self.lanes {
            let t = Time::from_scale(n + l.lim.latency() as i64, self.rate as i64);
            l.chain.set(&s.master_fx, t);
            l.strip.live.set(&s.master, t);
            l.post.live.set(&s.master, t);
        }
        self.muted = s.master_muted;
        self.mono = s.main_format == ChannelFormat::Mono;
    }
    fn fault(&self) -> Option<(&'static str, &str)> {
        self.lanes.iter().find_map(|l| l.chain.fault())
    }
    /// `n` is the output sample of the quantum; `bed` has as many pairs as there are lanes.
    fn process(&mut self, bed: &mut [Block], n: i64) {
        if self.lanes.len() > 1 {
            return self.process_bed(bed, n);
        }
        for (l, b) in self.lanes.iter_mut().zip(bed) {
            let s = n + l.lim.latency() as i64;
            l.chain.process(b, s, Time::ZERO);
            l.strip.process(b, s);
            // no ducking on the program bus
            l.post.process(b, s, 0.0, !self.muted);
            bed::fold(b, &mut self.fold, self.mono);
            let p = &l.strip.live;
            l.lim_gr = l.lim.process(b, p.f(ta::LIM_CEILING), p.f(ta::LIM_RELEASE), p.on(ta::LIM_ON));
        }
    }
}
impl Master {
    /// All pairs as one: the same filters, and one gain of gate, compressor and limiter for all of them, by the loudest channel. (The LFE is turned with
    /// the others and turns nobody; the limiter, which holds a ceiling, minds it too.) The effects see pair by pair.
    fn process_bed(&mut self, bed: &mut [Block], n: i64) {
        let s = n + self.lanes[0].lim.latency() as i64;
        for (l, b) in self.lanes.iter_mut().zip(&mut *bed) {
            l.chain.process(b, s, Time::ZERO);
            l.strip.begin(b, s);
        }
        if self.lanes[0].strip.gates() {
            let key = bed::levels(bed);
            self.lanes.iter_mut().zip(&mut *bed).for_each(|(l, b)| l.strip.gate(b, &key));
        }
        self.lanes.iter_mut().zip(&mut *bed).for_each(|(l, b)| l.strip.equalise(b));
        if self.lanes[0].strip.compresses() {
            let key = bed::levels(bed);
            self.lanes.iter_mut().zip(&mut *bed).for_each(|(l, b)| l.strip.compress(b, &key));
        } else {
            self.lanes.iter_mut().for_each(|l| l.strip.comp_gr = 0.0);
        }
        let (mut need, mut busy) = ([1.0f32; Q], false);
        for (l, b) in self.lanes.iter_mut().zip(&mut *bed) {
            l.post.process(b, s, 0.0, !self.muted);
            let p = &l.strip.live;
            let (x, y) = l.lim.detect(b, p.f(ta::LIM_CEILING), p.on(ta::LIM_ON));
            need.iter_mut().zip(&x).for_each(|(n, x)| *n = n.min(*x));
            busy |= y;
        }
        for (l, b) in self.lanes.iter_mut().zip(bed) {
            l.lim_gr = l.lim.apply(b, &need, busy, l.strip.live.f(ta::LIM_RELEASE));
        }
    }
}
/// What the mixer reads to make samples `range` of a sequence: media, stream, source frames, and the samples of the outermost sequence in
/// which that is heard.
pub(crate) fn reads(p: &Project, s: &Sequence, only: Option<u32>, range: (i64, i64), outer: Option<(i64, i64)>, rate: u32, depth: u8, f: &mut dyn FnMut(&Arc<pn_model::MediaItem>, u32, (i64, i64), (i64, i64))) {
    let heard = Heard::of(s);
    let audible = |i: usize, t: &Track| match only {
        Some(a) if (a as usize) < s.audio.len() => i == a as usize,
        _ => heard.sounds(t.id),
    };
    // a track that is not heard may still be what another strip ducks to, or what its gate or compressor listens to
    let by = |id: Id, p: &ParamSet, fx: &[Effect]| pn_model::duck::heard_by(s, id, p).into_iter().chain(pn_model::duck::heard_by_fx(s, id, fx));
    let tracks = s.audio.iter().enumerate().filter(|(i, t)| audible(*i, t)).flat_map(|(_, t)| by(t.id, &t.audio, &t.afx));
    let buses = s.buses.iter().filter(|b| only.is_none() && heard.sounds(b.id)).flat_map(|b| by(b.id, &b.audio, &b.afx));
    let keys: Vec<usize> = tracks.chain(buses).collect();
    for (_, t) in s.audio.iter().enumerate().filter(|(i, t)| audible(*i, t) || !t.muted && keys.contains(i)) {
        for r in compile(p, t, rate, 0.0, 0.0) {
            let (a, b) = (r.a.max(range.0), r.b.min(range.1));
            if a >= b {
                continue;
            }
            // the map may turn around inside a run: a few places say where it goes
            let n = if r.id.map.unity() { 1 } else { 64 };
            let at = (0..=n).map(|k| r.id.map.pos(a + (b - 1 - a) * k / n, rate));
            let (lo, hi) = at.fold((f64::MAX, f64::MIN), |m, x| (m.0.min(x), m.1.max(x)));
            let src = (lo.floor() as i64, hi.ceil() as i64 + 1);
            let heard = outer.unwrap_or((a, b));
            match &r.id.source {
                RunSource::Media { media, stream } => media.info.streams(*stream).into_iter().for_each(|s| f(media, s, src, heard)),
                RunSource::Nested { seq, angle, tracks } if depth < MAX_DEPTH => {
                    if let Some(q) = p.seq(*seq) {
                        let q = &crate::recorded::heard(p, q, *angle, *tracks, r.id.format, r.id.pair);
                        reads(p, q, *angle, src, Some(heard), rate, depth + 1, f);
                    }
                }
                _ => {}
            }
        }
    }
}
/// A master chain being replaced by one with the same latency: the new one warms up silently, then both crossfade.
struct Swap {
    old: Master,
    warm: u32,
    xf: u32,
}
const SWAP_XF: u32 = 8;
/// The same for buses that were added, removed or wired differently.
struct GraphSwap {
    old: Box<Graph>,
    warm: u32,
    xf: u32,
}
/// What replaces the present state once the output has faded out (its latency is another one).
#[derive(Default)]
struct Resync {
    master: Option<Box<Master>>,
    graph: Option<Box<Graph>>,
    left: u32,
}

// ------------------------------------------------------------------ engine
pub(crate) struct Engine {
    pub rate: u32,
    only: Option<u32>,
    /// Of the clip that plays this timeline (`Identity::rest`).
    pub rest: f64,
    /// Where its sample 0 is in the outermost timeline.
    pub origin: i64,
    pass: usize,
    snap: Option<(Arc<Project>, Arc<Sequence>)>,
    pub tracks: Vec<TrackEngine>,
    /// Tracks removed or replaced by an edit, fading out.
    leaving: Vec<TrackEngine>,
    gone: Vec<TrackEngine>,
    old_masters: Vec<Swap>,
    /// Boxed, because moving a box in the render path neither allocates nor frees.
    #[allow(clippy::vec_box)]
    retired: Vec<Box<Master>>,
    #[allow(clippy::vec_box)]
    old_graphs: Vec<Box<Graph>>,
    pub master: Option<Box<Master>>,
    swap: Option<Swap>,
    pub graph: Box<Graph>,
    graph_swap: Option<GraphSwap>,
    /// Output sample of the next quantum.
    pub pos: i64,
    /// Processing has started (edits must not click).
    live: bool,
    seeking: bool,
    /// The latency of the buses or of the program bus changed: fade out, resync, fade in.
    resync: Option<Resync>,
    fade_in: u32,
    /// With the next seek effects of the buses and of the main output take the latency that they need.
    grow: bool,
    pub mix: Vec<Block>,
    /// The same with all channels, `PAIRS` blocks for each quantum, where the main output has more than two.
    pub bed: Vec<Block>,
    sum: Box<Bed>,
    other: Box<Bed>,
    room: Room,
    /// What is heard, quantum by quantum, when that is not `mix`.
    heard: Vec<Block>,
    /// Strips of the main output that were made, and ways of tracks into a bed, so far.
    pub lanes_made: u64,
    pub placed: u64,
    keys: Vec<f32>,
}
const RESYNC_Q: u32 = 6;
/// Listening to a bus instead of the main output: what it put out waits until the main output has come as far.
#[derive(Default)]
struct Room {
    /// What is wanted, and what is kept (0: the main output).
    want: Id,
    bus: Id,
    back: Vec<Block>,
    at: usize,
    /// Quanta that are kept already, and how much of the bus is heard.
    filled: usize,
    on: u32,
}
const ROOM_XF: u32 = 8;
const ROOM_MAX: usize = 1024;
impl Room {
    /// Nothing that is not the main output is heard, or will be.
    fn rests(&self) -> bool {
        self.want == 0 && self.bus == 0
    }
    /// The place where a bus is kept has the length of what it waits; `lm`: latency of the program bus.
    fn settle(&mut self, graph: &Graph, lm: usize) {
        let Some(out) = graph.ahead_of(self.bus) else { return };
        // (there is room for a second and more; no chain of effects is as late as that)
        let n = ((lm + out) / Q + 1).min(ROOM_MAX);
        if self.back.len() != n {
            self.back.resize(n, Block::ZERO);
            (self.at, self.filled) = (0, 0);
        }
    }
    /// What is heard of a quantum whose main output is `main`.
    fn step(&mut self, main: &Block, graph: &mut Graph, lm: usize, seeking: bool) -> Block {
        // another place: what is heard goes back to the main output first
        let leaves = self.want != self.bus;
        if leaves && self.on == 0 {
            self.bus = self.want;
            (self.at, self.filled) = (0, 0);
            graph.tapped = Block::ZERO;
            self.settle(graph, lm);
            return *main;
        }
        let there = graph.ahead_of(self.bus).is_some() && !self.back.is_empty();
        let mut b = if there { graph.tapped } else { Block::ZERO };
        if there {
            let n = self.back.len();
            self.back[self.at] = b;
            self.at = (self.at + 1) % n;
            b = self.back[self.at];
            self.filled = (self.filled + 1).min(n);
        }
        let ready = there && self.filled == self.back.len();
        // (nothing is heard yet while it seeks: no fade)
        let to = match (ready && !leaves, seeking) {
            (true, true) => ROOM_XF,
            (true, false) => (self.on + 1).min(ROOM_XF),
            _ => self.on.saturating_sub(1),
        };
        let k = 1.0 / ROOM_XF as f32;
        let mut h = *main;
        match (self.on, to) {
            (0, 0) => {}
            (_, ROOM_XF) if self.on == ROOM_XF || seeking => h = b,
            (x, y) => h.crossfade(&b, x as f32 * k, y as f32 * k),
        }
        self.on = to;
        h
    }
}

/// The timeline with nothing muted or soloed but one track.
fn only_track(s: &Sequence, i: usize) -> Sequence {
    let mut q = s.clone();
    for (k, t) in q.audio.iter_mut().enumerate().filter(|(k, t)| t.solo || t.muted != (*k != i)) {
        let t = Arc::make_mut(t);
        (t.muted, t.solo) = (k != i, false);
    }
    for b in q.buses.iter_mut().filter(|b| b.solo) {
        Arc::make_mut(b).solo = false;
    }
    q
}
/// Receives every track's post-fader quantum: (track index, quantum index in pass, block).
pub(crate) type StemTap<'a> = &'a mut dyn FnMut(usize, usize, &Block);

const SILENCE: [f32; Q] = [0.0; Q];
const QUIET: Block = Block::ZERO;
/// Marks the tracks that listen to another one, and those that are listened to, by tracks and by buses. Are there any of the first?
fn listen(tracks: &mut [TrackEngine], graph: &Graph, old: Option<&Graph>) -> bool {
    let mut any = false;
    for i in 0..tracks.len() {
        let by_fx = tracks.iter().any(|o| !o.asleep && o.chain.listens_to(i));
        let by_track = by_fx || tracks.iter().any(|o| !o.asleep && o.strip.listens_to(i));
        let by_bus = graph.keyed_by(i) || old.is_some_and(|g| g.keyed_by(i));
        let t = &mut tracks[i];
        let listens = !t.asleep && (t.strip.keyed().iter().any(|k| matches!(k, Some(Ear::Track(_)))) || t.chain.ears().next().is_some());
        (t.tapped, t.together) = (by_track || by_bus, by_track || listens);
        any |= listens;
    }
    any
}
/// Tracks of which one listens to another: all of them are made up to their inserts before any of them goes on. (They are all at one place of the
/// timeline there: their latencies in front of it are compensated.)
fn render_together(tracks: &mut [TrackEngine], c0: i64, nq: usize, ctx: &Ctx) {
    for t in tracks.iter().filter(|t| t.together && !t.asleep) {
        t.look_for_faults(c0, ctx);
    }
    for q in 0..nq {
        let c = c0 + (q * Q) as i64;
        for i in 0..tracks.len() {
            if !tracks[i].together || tracks[i].asleep {
                continue;
            }
            for k in 0..tracks[i].chain.len() {
                let t = &tracks[i];
                let Some((of, ahead)) = t.chain.ear(k) else { continue };
                // (where the plug-in is fed: what it hears was made before, or is made in this quantum already)
                let at = c + (t.look() + t.lim.latency() + t.lead + ahead) as i64;
                let key = tracks.get(of).filter(|o| !o.muted && !o.asleep).map_or(Block::ZERO, |o| o.early(at));
                tracks[i].chain.give(k, &key);
                tracks[i].more.iter_mut().for_each(|m| m.chain.give(k, &key));
            }
            tracks[i].sound(c, q, ctx);
        }
        for i in 0..tracks.len() {
            if !tracks[i].together || tracks[i].asleep {
                continue;
            }
            // muted is silent as a key too, soloed away is not
            let key = tracks[i].strip.keyed().map(|k| {
                k.map(|k| match k {
                    Ear::Track(k) => tracks.get(k).filter(|t| !t.muted && !t.asleep).map_or(SILENCE, |t| t.taps[q]),
                    _ => SILENCE,
                })
            });
            tracks[i].shape(c, q, [key[0].as_ref(), key[1].as_ref()]);
        }
    }
}
impl Engine {
    pub fn new(rate: u32, depth: u8, only: Option<u32>) -> Engine {
        let pass = if depth == 0 { MAX_PASS } else { 8 };
        Engine {
            rate,
            only,
            rest: 0.0,
            origin: 0,
            pass,
            snap: None,
            tracks: vec![],
            leaving: Vec::with_capacity(16),
            gone: Vec::with_capacity(16),
            old_masters: Vec::with_capacity(4),
            retired: Vec::with_capacity(4),
            old_graphs: Vec::with_capacity(4),
            master: None,
            swap: None,
            graph: Box::new(Graph::new(&Sequence::default(), &Heard::default(), rate, 0)),
            graph_swap: None,
            pos: 0,
            live: false,
            seeking: false,
            resync: None,
            fade_in: 0,
            grow: false,
            mix: vec![Block::ZERO; pass],
            bed: vec![],
            sum: Box::new(bed::SILENT),
            other: Box::new(bed::SILENT),
            room: Room::default(),
            heard: vec![],
            lanes_made: 0,
            placed: 0,
            keys: vec![],
        }
    }
    pub fn sequence(&self) -> Option<&Arc<Sequence>> {
        self.snap.as_ref().map(|s| &s.1)
    }
    pub fn same_snapshot(&self, p: &Arc<Project>, s: &Arc<Sequence>) -> bool {
        self.snap.as_ref().is_some_and(|(a, b)| Arc::ptr_eq(a, p) && Arc::ptr_eq(b, s))
    }
    /// Forget the playback state (the next render starts cold and without fades).
    pub fn stop(&mut self) {
        self.live = false
    }
    fn audible(&self, i: usize, t: &Track, s: &Sequence, heard: &Heard) -> bool {
        match self.only {
            Some(a) if (a as usize) < s.audio.len() => i == a as usize,
            _ => heard.sounds(t.id),
        }
    }
    /// What only the listener hears instead of the main output (meters stay with that): a bus, behind its fader; 0: the main output. Not in the render path.
    pub fn listen_at(&mut self, bus: Id) {
        self.room.want = bus;
        if bus != 0 && self.heard.is_empty() {
            self.heard = vec![Block::ZERO; self.pass];
            self.room.back.reserve(ROOM_MAX);
        }
        let lm = self.master.as_ref().map_or(0, |m| m.latency());
        self.room.settle(&self.graph, lm);
    }
    /// Is what is heard another thing than the main output? The quantum `q` of it.
    pub fn heard(&self, q: usize) -> &Block {
        if self.room.rests() { &self.mix[q] } else { &self.heard[q] }
    }
    /// Frames the tracks run ahead of the output.
    fn ahead(&self) -> i64 {
        (self.master.as_ref().map_or(0, |m| m.latency()) + self.graph.depth()) as i64
    }
    /// Adopts a project snapshot. While playing, parameters glide, changed clips crossfade and removed tracks fade out.
    pub fn set_snapshot(&mut self, p: &Arc<Project>, s: &Arc<Sequence>, edge: f64) {
        if self.same_snapshot(p, s) {
            return;
        }
        // (buses that are sound fields are the loudspeakers on which they are heard)
        let (own, decoded) = (s, crate::field_bus::decoded(p, s).map(Arc::new));
        let seq_same = self.snap.as_ref().is_some_and(|(_, o)| Arc::ptr_eq(o, s));
        let s = decoded.as_ref().unwrap_or(s);
        let switched = self.snap.as_ref().is_none_or(|(_, o)| o.id != s.id);
        if switched {
            self.live = false;
            self.leaving.clear();
            self.swap = None;
            self.graph_swap = None;
            self.resync = None;
        }
        let live = self.live;
        // an angle is heard whatever is muted around it
        let heard = match self.only {
            Some(a) if (a as usize) < s.audio.len() => Heard::of(&only_track(s, a as usize)),
            _ => Heard::of(s),
        };
        if s.main_format.pairs() > 1 && self.bed.is_empty() {
            self.bed = vec![Block::ZERO; self.pass * PAIRS];
        }
        let c0 = self.pos + self.ahead();
        let mut old = std::mem::take(&mut self.tracks);
        if switched {
            old.clear();
        }
        for t in &s.audio {
            let found = old.iter().position(|e| e.id == t.id).map(|k| old.swap_remove(k));
            let e = match found {
                Some(mut e) if e.chain.same_shape(&t.afx) && 1 + e.more.len() == s.keeps(t.id) && !e.turns(t, s) => {
                    e.update(t, p, c0, edge, self.rest);
                    e.route(t, s, &heard, c0);
                    e
                }
                other => {
                    if let Some(mut e) = other.filter(|e| live && !e.asleep) {
                        e.audible = false;
                        self.leaving.push(e);
                    }
                    let mut n = TrackEngine::new(t, p, s, self.rate, edge, self.pass, self.rest);
                    n.chain.origin = self.origin;
                    n.more.iter_mut().for_each(|m| m.chain.origin = self.origin);
                    n.route(t, s, &heard, c0);
                    n.needs_seek = live;
                    n
                }
            };
            self.tracks.push(e);
        }
        for mut e in old {
            if live && !e.asleep {
                e.audible = false;
                self.leaving.push(e);
            }
        }
        self.lead(p, s, &heard, live, edge, c0);
        for i in 0..self.tracks.len() {
            let t = &s.audio[i];
            self.tracks[i].audible = self.audible(i, t, s, &heard);
            self.tracks[i].post.key_of = pn_model::duck::place(s, &s.audio[i]);
            let key = self.tracks[i].post.key_of;
            self.tracks[i].more.iter_mut().for_each(|m| m.post.key_of = key);
            self.tracks[i].strip.listen(s, t.id, &t.audio);
            self.tracks[i].muted = t.muted || s.groups(t.feed.vca).any(|v| v.muted);
        }
        self.keys.resize(self.tracks.len(), 0.0);
        if !seq_same {
            self.set_graph(s, &heard, live && !switched);
        }
        match &mut self.master {
            Some(m) if !switched => {
                if !seq_same {
                    let same = m.fits(s);
                    if same {
                        m.set(s, self.pos);
                    }
                    if let Some(r) = &mut self.resync {
                        // still fading out: aim for the newest structure
                        if !same || r.master.is_some() {
                            r.master = Some(Box::new(Master::new(s, self.rate)));
                        }
                    } else if !same {
                        let mut n = Box::new(Master::new(s, self.rate));
                        let crossfading = self.swap.as_ref().is_some_and(|w| w.warm == 0);
                        if !live {
                            self.master = Some(n);
                        } else if n.latency() != m.latency() || n.lanes.len() != m.lanes.len() || crossfading {
                            // from wherever a running fade-in has got to
                            self.resync = Some(Resync { master: Some(n), graph: None, left: RESYNC_Q - self.fade_in });
                            self.fade_in = 0;
                        } else {
                            n.reset(self.pos);
                            let warm = ((n.latency() + n.settle().min(self.rate as usize / 5)) / Q) as u32;
                            let old = std::mem::replace(m, n);
                            match &mut self.swap {
                                // the first replacement never became audible
                                Some(w) => w.warm = warm,
                                None => self.swap = Some(Swap { old: *old, warm, xf: SWAP_XF }),
                            }
                        }
                    }
                }
            }
            _ => self.master = Some(Box::new(Master::new(s, self.rate))),
        }
        self.snap = Some((p.clone(), own.clone()));
    }
    /// Tracks that plug-ins of others listen to are made as much earlier as those are fed earlier than they are heard.
    fn lead(&mut self, p: &Arc<Project>, s: &Sequence, heard: &Heard, live: bool, edge: f64, c0: i64) {
        for (e, t) in self.tracks.iter_mut().zip(&s.audio) {
            e.chain.listen(s, t.id, &t.afx);
            e.more.iter_mut().for_each(|m| m.chain.listen(s, t.id, &t.afx));
            let wide = s.buses.iter().any(|b| pn_model::duck::fx_hears(&b.afx, t.id));
            if wide == e.wide.is_empty() {
                e.wide = if wide { vec![Block::ZERO; self.pass] } else { vec![] }
            }
        }
        let mut lead = vec![0; self.tracks.len()];
        // (nobody hears themselves over others, so this ends; one quantum more, so that the order of the tracks is none)
        for _ in 0..lead.len() {
            for (i, e) in self.tracks.iter().enumerate() {
                for (_, of, ahead) in e.chain.ears() {
                    lead[of] = lead[of].max(lead[i] + ahead + Q);
                }
            }
        }
        for (i, want) in lead.into_iter().enumerate() {
            let e = &mut self.tracks[i];
            if e.lead == want {
                continue;
            }
            if live && !e.asleep && !e.needs_seek {
                // it begins anew at another place, as after a change of its effects
                let mut n = TrackEngine::new(&s.audio[i], p, s, self.rate, edge, self.pass, self.rest);
                n.chain.origin = self.origin;
                n.more.iter_mut().for_each(|m| m.chain.origin = self.origin);
                n.route(&s.audio[i], s, heard, c0);
                n.chain.listen(s, s.audio[i].id, &s.audio[i].afx);
                n.more.iter_mut().for_each(|m| m.chain.listen(s, s.audio[i].id, &s.audio[i].afx));
                n.wide = std::mem::take(&mut e.wide);
                n.needs_seek = true;
                let mut old = std::mem::replace(e, n);
                old.audible = false;
                self.leaving.push(old);
            }
            self.tracks[i].set_lead(want);
        }
    }
    fn set_graph(&mut self, s: &Sequence, heard: &Heard, live: bool) {
        let c = self.pos + self.master.as_ref().map_or(0, |m| m.latency()) as i64;
        self.graph.push_tracks(s);
        if let Some(w) = &mut self.graph_swap {
            w.old.push_tracks(s);
        }
        if self.graph.fits(s) && self.resync.as_ref().is_none_or(|r| r.graph.is_none()) {
            self.graph.set(s, heard, c);
            return;
        }
        let mut n = Box::new(Graph::new(s, heard, self.rate, self.origin));
        if let Some(r) = &mut self.resync {
            r.graph = Some(n);
        } else if !live {
            self.graph = n;
        } else if n.depth() != self.graph.depth() || !n.same_beds(&self.graph) || self.graph_swap.as_ref().is_some_and(|w| w.warm == 0) {
            self.resync = Some(Resync { master: None, graph: Some(n), left: RESYNC_Q - self.fade_in });
            self.fade_in = 0;
        } else {
            n.reset(c);
            let warm = ((n.depth() + n.settle().min(self.rate as usize / 5)) / Q) as u32;
            let old = std::mem::replace(&mut self.graph, n);
            match &mut self.graph_swap {
                Some(w) => w.warm = warm,
                None => self.graph_swap = Some(GraphSwap { old, warm, xf: SWAP_XF }),
            }
        }
    }
    /// Creates upcoming voices and frees finished ones; may allocate and open media.
    pub fn prefetch(&mut self, horizon: i64, ctx: &Ctx) {
        self.gone.clear();
        self.old_masters.clear();
        self.retired.clear();
        self.old_graphs.clear();
        let ahead = self.ahead();
        for t in &mut self.tracks {
            t.retired.clear();
            if t.asleep && !t.audible {
                continue;
            }
            let v = self.pos + ahead + t.latency() as i64;
            if !t.needs_seek {
                t.schedule(v, v + horizon, !self.live, ctx);
            }
            for x in &mut t.voices {
                x.prefetch(horizon, ctx);
            }
            for m in &mut t.more {
                m.retired.clear();
                m.voices.iter_mut().for_each(|x| x.prefetch(horizon, ctx));
            }
        }
    }
    /// Frames of pre-roll a seek will render.
    fn preroll(&self, ctx: &Ctx) -> usize {
        let m = self.master.as_ref().map_or((0, 0), |m| (m.latency(), m.settle()));
        let buses = self.graph.settle();
        let (mut fill, mut settle) = (0, m.1.max(buses + m.1.min(self.rate as usize / 10)));
        for t in self.tracks.iter().filter(|t| t.audible) {
            fill = fill.max(t.latency());
            settle = settle.max(t.settle() + m.1.min(self.rate as usize / 10) + buses.min(self.rate as usize / 10));
        }
        q_up(m.0 + self.graph.depth() + fill + settle.min((ctx.preroll * self.rate as f64) as usize))
    }
    /// Positions the engine so that the next quantum contains output sample `to`.
    pub fn seek(&mut self, to: i64, ctx: &Ctx) {
        self.seek_in(to, ctx, 0)
    }
    /// `keep` quanta at the start of `mix` hold finished output: the pre-roll must not touch them.
    fn seek_in(&mut self, to: i64, ctx: &Ctx, keep: usize) {
        let q = Q as i64;
        let at = to.div_euclid(q) * q;
        self.gone.append(&mut self.leaving);
        self.old_masters.extend(self.swap.take());
        self.old_graphs.extend(self.graph_swap.take().map(|w| w.old));
        if let Some(r) = self.resync.take() {
            if let Some(m) = r.master {
                self.retired.extend(self.master.replace(m));
            }
            if let Some(g) = r.graph {
                self.old_graphs.push(std::mem::replace(&mut self.graph, g));
            }
        }
        self.fade_in = 0;
        if std::mem::take(&mut self.grow) {
            if let Some(m) = &mut self.master {
                m.lanes.iter_mut().for_each(|l| l.chain.grow())
            }
            self.graph.grow();
        }
        let pre = self.preroll(ctx) as i64;
        self.pos = at - pre;
        let lm = self.master.as_ref().map_or(0, |m| m.latency()) as i64;
        if let Some(m) = &mut self.master {
            m.reset(self.pos);
        }
        self.graph.reset(self.pos + lm);
        (self.room.at, self.room.filled, self.room.on) = (0, 0, 0);
        self.room.settle(&self.graph, lm as usize);
        let ahead = self.ahead();
        for t in &mut self.tracks {
            let a = t.audible;
            t.reset(self.pos + ahead, a);
            t.needs_seek = false;
            t.asleep = false;
        }
        self.seeking = true;
        while self.pos < at {
            let n = (((at - self.pos) / q) as usize).min(self.pass - keep);
            self.pass(keep, n, ctx, &mut None);
        }
        self.seeking = false;
        self.live = true;
        self.graph.rest_levels();
        for t in &mut self.tracks {
            t.levels.reset();
        }
    }
    /// Renders the next `nq` (<= pass) quanta into `mix`.
    pub fn process(&mut self, nq: usize, ctx: &Ctx, mut stems: Option<StemTap>) {
        debug_assert!(nq <= self.pass);
        let mut done = 0;
        // a plug-in is later than it was (there is nothing in it now): what it plays is read that much earlier from here on
        for t in &mut self.tracks {
            if t.chain.outgrown() || t.more.iter().any(|m| m.chain.outgrown()) {
                t.chain.grow();
                t.more.iter_mut().for_each(|m| m.chain.grow());
                t.needs_seek = true;
            }
        }
        if self.live && self.resync.is_none() && (self.graph.outgrown() || self.master.as_ref().is_some_and(|m| m.lanes.iter().any(|l| l.chain.outgrown()))) {
            self.grow = true;
            self.resync = Some(Resync { left: RESYNC_Q - self.fade_in, ..Default::default() });
            self.fade_in = 0;
        }
        while done < nq {
            // a resync that has faded out takes effect before the next quantum
            if self.resync.as_ref().is_some_and(|r| r.left == 0) {
                let pos = self.pos;
                self.seek_in(pos, ctx, done);
                self.fade_in = RESYNC_Q;
            }
            let mut n = nq - done;
            if let Some(r) = &self.resync {
                n = n.min(r.left as usize);
            }
            self.pass(done, n, ctx, &mut stems);
            done += n;
        }
    }
    fn pass(&mut self, at: usize, nq: usize, ctx: &Ctx, stems: &mut Option<StemTap>) {
        let base = self.pos;
        let Some(master) = &mut self.master else {
            self.mix[at..at + nq].fill(Block::ZERO);
            self.bed.iter_mut().skip(at * PAIRS).take(nq * PAIRS).for_each(Block::clear);
            self.pos += (nq * Q) as i64;
            return;
        };
        let lm = master.latency() as i64;
        let c0 = base + lm + self.graph.depth() as i64;
        let old = self.graph_swap.as_ref().map(|w| &*w.old);
        for i in 0..self.tracks.len() {
            let needed = {
                let t = &self.tracks[i];
                let listens = |o: &TrackEngine| o.post.duck_source() == Some(i) || o.strip.listens_to(i) || o.chain.listens_to(i);
                let listened = || self.tracks.iter().any(|o| o.audible && listens(o)) || self.graph.listens_to(i) || old.is_some_and(|g| g.listens_to(i));
                t.audible || t.post.audible > 0.0 || !t.muted && listened()
            };
            let t = &mut self.tracks[i];
            if !needed {
                if !t.asleep {
                    t.reset(c0, false);
                    t.asleep = true;
                }
                continue;
            }
            if t.needs_seek || t.asleep {
                t.catch_up(c0, ctx);
            }
            let v = c0 + t.latency() as i64;
            t.schedule(v, v + (nq * Q) as i64 + LOOKAHEAD, self.seeking, ctx);
        }
        for t in &mut self.leaving {
            let v = c0 + t.latency() as i64;
            t.schedule(v, v, true, ctx);
        }
        // tracks that listen to each other are made together, quantum by quantum
        let keyed = listen(&mut self.tracks, &self.graph, self.graph_swap.as_ref().map(|w| &*w.old));
        if ctx.parallel && self.tracks.len() > 1 {
            self.tracks.par_iter_mut().with_max_len(1).for_each(|t| {
                if !t.asleep && !t.together {
                    t.render(c0, nq, ctx)
                }
            });
        } else {
            for t in self.tracks.iter_mut().filter(|t| !t.asleep && !t.together) {
                t.render(c0, nq, ctx);
            }
        }
        if keyed {
            render_together(&mut self.tracks, c0, nq, ctx);
        }
        for t in &mut self.leaving {
            t.render(c0, nq, ctx);
        }
        let pairs = self.graph.pairs();
        for t in &mut self.tracks {
            t.goes = self.graph.format_of(t.outs.dest());
        }
        for q in 0..nq {
            let c = c0 + (q * Q) as i64;
            for (k, t) in self.keys.iter_mut().zip(&self.tracks) {
                *k = if t.muted || t.asleep { 0.0 } else { t.key[q] * t.post.fader() * t.group.gain() };
            }
            let (graph, mut old) = (&mut self.graph, self.graph_swap.as_mut().map(|w| &mut w.old));
            let taps = |i: usize| self.tracks.get(i).filter(|t| !t.muted && !t.asleep).map_or(&SILENCE, |t| &t.taps[q]);
            graph.push_keys(self.keys.iter().copied());
            let wide = |i: usize| self.tracks.get(i).filter(|t| !t.muted && !t.asleep).and_then(|t| t.wide.get(q)).unwrap_or(&QUIET);
            graph.push_taps(taps, wide);
            if let Some(g) = &mut old {
                g.push_keys(self.keys.iter().copied());
                g.push_taps(taps, wide);
            }
            let mut to = |dest: Id, of: ChannelFormat, pair: usize, b: &Block| {
                graph.add(dest, of, pair, b);
                if let Some(g) = &mut old {
                    g.add(dest, of, pair, b);
                }
            };
            for (i, t) in self.tracks.iter_mut().enumerate() {
                if t.asleep {
                    t.levels.rest();
                    continue;
                }
                let key = t.post.duck_source().and_then(|s| self.keys.get(s)).copied().unwrap_or(0.0);
                if !t.more.is_empty() {
                    let stereo = t.channels(q, c, key, t.audible, &mut self.other, &mut to);
                    if let Some(f) = stems {
                        f(i, at + q, &stereo);
                    }
                    continue;
                }
                let b = &mut t.out[q];
                let placed = t.goes.pairs() > 1;
                let pre = if placed || t.outs.pre() { *b } else { Block::ZERO };
                let a0 = t.post.audible;
                t.post.process(b, c, key, t.audible);
                let into = if placed { t.post.place(&pre, t.goes, &mut self.other) } else { 0 };
                let (x, y) = t.group.step(c);
                b.ramp(x, y);
                (0..PAIRS).filter(|k| into >> k & 1 == 1).for_each(|k| self.other[k].ramp(x, y));
                self.placed += into.count_ones() as u64;
                t.levels.push(b);
                t.outs.run(&pre, b, placed.then_some((&*self.other, into, t.goes)), (a0, t.post.audible), c, &mut to);
                if let Some(f) = stems {
                    f(i, at + q, b);
                }
            }
            for t in &mut self.leaving {
                if !t.more.is_empty() {
                    t.channels(q, c, 0.0, false, &mut self.other, &mut to);
                    continue;
                }
                let b = &mut t.out[q];
                let placed = t.goes.pairs() > 1;
                let pre = if placed || t.outs.pre() { *b } else { Block::ZERO };
                let a0 = t.post.audible;
                t.post.process(b, c, 0.0, false);
                let into = if placed { t.post.place(&pre, t.goes, &mut self.other) } else { 0 };
                let (x, y) = t.group.step(c);
                b.ramp(x, y);
                (0..PAIRS).filter(|k| into >> k & 1 == 1).for_each(|k| self.other[k].ramp(x, y));
                t.outs.run(&pre, b, placed.then_some((&*self.other, into, t.goes)), (a0, t.post.audible), c, &mut to);
            }
            let n = base + (q * Q) as i64;
            let (sum, other) = (&mut self.sum[..pairs], &mut *self.other);
            self.graph.heard_at = self.room.bus;
            self.graph.run(n + lm, sum);
            if let Some(w) = &mut self.graph_swap {
                w.old.run(n + lm, &mut other[..pairs]);
                if w.warm > 0 {
                    w.warm -= 1;
                } else {
                    let k = 1.0 / SWAP_XF as f32;
                    let t = (SWAP_XF - w.xf) as f32 * k;
                    other.iter_mut().zip(&*sum).for_each(|(o, s)| o.crossfade(s, t, t + k));
                    w.xf -= 1;
                }
                sum.copy_from_slice(&other[..pairs]);
                if w.xf == 0 {
                    self.old_graphs.extend(self.graph_swap.take().map(|w| w.old));
                }
            }
            if let Some(w) = &mut self.swap {
                let o = &mut other[..pairs];
                o.copy_from_slice(sum);
                w.old.process(o, n);
                master.process(sum, n);
                if w.warm > 0 {
                    w.warm -= 1;
                } else {
                    let k = 1.0 / SWAP_XF as f32;
                    let t = (SWAP_XF - w.xf) as f32 * k;
                    o.iter_mut().zip(&*sum).for_each(|(o, s)| o.crossfade(s, t, t + k));
                    w.xf -= 1;
                }
                sum.copy_from_slice(o);
                if w.xf == 0 {
                    // freed outside the render path
                    self.old_masters.extend(self.swap.take());
                }
            } else {
                master.process(sum, n);
            }
            self.lanes_made += pairs as u64;
            if let Some(Resync { left, .. }) = &mut self.resync {
                let k = 1.0 / RESYNC_Q as f32;
                sum.iter_mut().for_each(|b| b.ramp(*left as f32 * k, (*left - 1) as f32 * k));
                *left -= 1;
            } else if self.fade_in > 0 {
                let k = 1.0 / RESYNC_Q as f32;
                let t = (RESYNC_Q - self.fade_in) as f32 * k;
                sum.iter_mut().for_each(|b| b.ramp(t, t + k));
                self.fade_in -= 1;
            }
            self.mix[at + q] = match sum {
                [one] => *one,
                all => {
                    if let Some(o) = self.bed.get_mut((at + q) * PAIRS..(at + q + 1) * PAIRS) {
                        o[..pairs].copy_from_slice(all);
                        o[pairs..].fill(Block::ZERO);
                    }
                    bed::lo_ro(all)
                }
            };
            if !self.room.rests() {
                let h = self.room.step(&self.mix[at + q], &mut self.graph, lm as usize, self.seeking);
                if let Some(x) = self.heard.get_mut(at + q) {
                    *x = h;
                }
            }
        }
        if ctx.offline && let Some((id, why)) = master.fault().or_else(|| self.graph.fault()) {
            ctx.fault.set(base, || format!("{id}: {why}"));
        }
        let mut i = 0;
        while i < self.leaving.len() {
            if self.leaving[i].post.audible <= 0.0 {
                let t = self.leaving.swap_remove(i);
                self.gone.push(t);
            } else {
                i += 1;
            }
        }
        self.pos += (nq * Q) as i64;
    }
    pub fn track_meter(&mut self, i: usize) -> BusMeter {
        let t = &mut self.tracks[i];
        let (peak, rms) = t.levels.take();
        BusMeter { peak, rms, gate: t.strip.gate_gr, comp: t.strip.comp_gr, limit: t.lim_gr, duck: t.post.duck_gr }
    }
    pub fn master_meter(&self) -> BusMeter {
        self.master.as_ref().map(|m| &m.lanes[0]).map_or(BusMeter::default(), |m| BusMeter {
            gate: m.strip.gate_gr,
            comp: m.strip.comp_gr,
            limit: m.lim_gr,
            ..Default::default()
        })
    }
}

/// An engine read at arbitrary positions and block sizes.
pub(crate) struct Stream {
    pub engine: Engine,
    depth: u8,
    fifo: Block,
    fifo_bed: Box<Bed>,
    off: usize,
    next: Option<i64>,
}
/// Where frames of the output go: how many were there before, the first frame of a block and how many of it, the block, and all pairs of it where there
/// are more than one.
pub(crate) type Tap<'a> = &'a mut dyn FnMut(i64, &Block, &[Block]);
pub(crate) type Put<'a> = &'a mut dyn FnMut(usize, std::ops::Range<usize>, &Block, &[Block]);
impl Stream {
    pub fn new(rate: u32, depth: u8, only: Option<u32>) -> Stream {
        Stream { engine: Engine::new(rate, depth, only), depth, fifo: Block::ZERO, fifo_bed: Box::new(bed::SILENT), off: Q, next: None }
    }
    /// The quantum `q` of the last pass waits to be read.
    fn keep(&mut self, q: usize, off: usize) {
        self.fifo = *self.engine.heard(q);
        if self.engine.graph.pairs() > 1 {
            self.fifo_bed.copy_from_slice(&self.engine.bed[q * PAIRS..(q + 1) * PAIRS]);
        }
        self.off = off;
    }
    pub fn next(&self) -> Option<i64> {
        self.next
    }
    pub fn stop(&mut self) {
        self.next = None;
        self.engine.stop();
    }
    /// Seeks ahead of time so that a render from `start` continues seamlessly.
    pub fn prime(&mut self, start: i64, ctx: &Ctx) {
        if self.next == Some(start) {
            return;
        }
        let ctx = &Ctx { depth: self.depth, origin: self.engine.origin, parallel: false, ..*ctx };
        self.engine.seek(start, ctx);
        self.off = Q;
        let skip = (start - self.engine.pos) as usize;
        if skip > 0 {
            self.engine.process(1, ctx, None);
            self.keep(0, skip);
        }
        self.next = Some(start);
    }
    pub fn prefetch(&mut self, horizon: i64, ctx: &Ctx) {
        let ctx = &Ctx { depth: self.depth, origin: self.engine.origin, parallel: false, ..*ctx };
        self.engine.prefetch(horizon, ctx);
    }
    /// Renders output samples [start, start + l.len()); `tap` sees every engine quantum with its output position.
    pub fn render(&mut self, start: i64, l: &mut [f32], r: &mut [f32], ctx: &Ctx, tap: Tap) {
        self.render_with(start, l, r, ctx, tap, None)
    }
    pub fn render_with(
        &mut self,
        start: i64,
        l: &mut [f32],
        r: &mut [f32],
        ctx: &Ctx,
        tap: Tap,
        stems: Option<&mut dyn FnMut(usize, i64, &Block)>,
    ) {
        let n = l.len();
        let mut put = |done: usize, f: std::ops::Range<usize>, b: &Block, _: &[Block]| {
            let to = done..done + f.len();
            l[to.clone()].copy_from_slice(&b.ch[0][f.clone()]);
            r[to].copy_from_slice(&b.ch[1][f]);
        };
        self.render_to(start, n, ctx, tap, stems, &mut put)
    }
    /// Renders output samples [start, start + n).
    pub fn render_to(
        &mut self,
        start: i64,
        n: usize,
        ctx: &Ctx,
        tap: Tap,
        mut stems: Option<&mut dyn FnMut(usize, i64, &Block)>,
        put: Put,
    ) {
        let ctx = &Ctx { depth: self.depth, origin: self.engine.origin, parallel: ctx.parallel && self.depth == 0, ..*ctx };
        let mut done = 0;
        if self.next != Some(start) {
            self.engine.seek(start, ctx);
            self.off = Q;
            let skip = (start - self.engine.pos) as usize;
            if skip > 0 {
                self.pull(1, ctx, &mut stems);
                let pairs = self.engine.graph.pairs();
                tap(self.engine.pos - Q as i64, &self.engine.mix[0], if pairs > 1 { &self.engine.bed[..pairs] } else { &[] });
                self.keep(0, skip);
            }
        }
        while done < n {
            if self.off < Q {
                let k = (Q - self.off).min(n - done);
                let bed = if self.engine.graph.pairs() > 1 { &self.fifo_bed[..self.engine.graph.pairs()] } else { &[] };
                put(done, self.off..self.off + k, &self.fifo, bed);
                self.off += k;
                done += k;
                continue;
            }
            let want = (n - done).div_ceil(Q).min(self.engine.pass);
            let from = self.engine.pos;
            self.pull(want, ctx, &mut stems);
            for q in 0..want {
                let b = &self.engine.mix[q];
                let pairs = self.engine.graph.pairs();
                let bed = if pairs > 1 { &self.engine.bed[q * PAIRS..q * PAIRS + pairs] } else { &[] };
                tap(from + (q * Q) as i64, b, bed);
                let k = Q.min(n - done);
                put(done, 0..k, self.engine.heard(q), bed);
                done += k;
                if k < Q {
                    self.keep(q, k);
                }
            }
        }
        self.next = Some(start + n as i64);
    }
    fn pull(&mut self, nq: usize, ctx: &Ctx, stems: &mut Option<&mut dyn FnMut(usize, i64, &Block)>) {
        // tracks run ahead of the output by the latency of the program bus
        let from = self.engine.pos + self.engine.ahead();
        match stems {
            Some(f) => {
                let mut g = |t: usize, q: usize, b: &Block| f(t, from + (q * Q) as i64, b);
                self.engine.process(nq, ctx, Some(&mut g));
            }
            None => self.engine.process(nq, ctx, None),
        }
    }
}
