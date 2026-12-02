//! Loudness leveler and the macro voice processors built from the other effects.
use super::basic::{blend, output};
use super::repair::{DeEssParams, DeEsser};
use super::spectral::{DECAY, DEPTH, DenoiseParams, Denoiser};
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, Coefs, bell, high_shelf, highpass, low_shelf, lowpass};
use crate::dsp::delay::Smooth;
use crate::dsp::dynamics::{CompParams, Compressor, linked};
use crate::dsp::math::{lin, one_pole};
use crate::dsp::{Block, Q};
use crate::live::LiveSet;
use crate::loudness::k_weighting;
use pn_model::{ParamSchema, ParamSet};

// ------------------------------------------------------------------ leveler core
#[derive(Clone, Copy)]
pub(super) struct LevelParams {
    /// LUFS
    pub target: f32,
    /// 0..1 slow..fast
    pub speed: f32,
    /// Largest boost / cut in dB.
    pub boost: f32,
    pub cut: f32,
    /// Below this the gain is held (LUFS).
    pub floor: f32,
    /// Pauses and breaths are not raised.
    pub speech: bool,
    /// LU around the target that are left as they are.
    pub range: f32,
    /// dB by which breaths are turned down.
    pub breaths: f32,
}
/// LU below the speech at which something is no speech any more.
const BREATH: f32 = 13.0;
/// Seconds for which a word may be quiet before its gain goes, and in which it goes and comes back (well inside the look-ahead).
const HANG: f64 = 0.16;
/// Longer than a breath: soft speech.
const SOFT: f64 = 0.4;
const GO: f64 = 0.14;
const COME: f64 = 0.06;
const WAIT: f64 = 0.08;
/// A breath is air: hardly anything of it is below the first formants, it is quieter than the speech by more than this (LU), and it lasts longer than the
/// consonants that are air too (seconds). It goes within `LEAVE`.
const AIR: f64 = 0.12;
const AIR_LU: f32 = 8.0;
const AIR_SECS: f64 = 0.1;
const LEAVE: f64 = 0.06;
/// Rides the level towards a loudness target with 150 ms look-ahead; pauses hold the gain instead of pumping up the room.
pub(super) struct Leveler {
    rate: f64,
    kw: [Biquad; 2],
    fast: f64,
    slow: f64,
    g: f32,
    delay: Vec<Block>,
    pos: usize,
    started: bool,
    /// Share of a boost that is applied, and for how long nothing was said.
    open: f32,
    quiet: f64,
    doubt: f64,
    quick: f64,
    voiced: f64,
    /// Air: its filter, the levels below it and of everything, the level of vowels, for how long there was some, for how long somebody spoke, and how far it is down (0..1).
    deep: Biquad,
    below: f64,
    whole: f64,
    voice: f64,
    air: f64,
    spoke: f64,
    down: f32,
}
impl Leveler {
    pub fn new(rate: f64) -> Leveler {
        let look = ((0.15 * rate) as usize).div_ceil(Q);
        Leveler {
            rate,
            kw: k_weighting(rate).map(Biquad::new),
            fast: 0.0,
            slow: 0.0,
            g: 0.0,
            delay: vec![Block::ZERO; look],
            pos: 0,
            started: false,
            open: 1.0,
            quiet: 0.0,
            doubt: 0.0,
            quick: 0.0,
            voiced: 0.0,
            deep: Biquad::new(lowpass(rate, 350.0, 0.707)),
            below: 0.0,
            whole: 0.0,
            voice: 0.0,
            air: 0.0,
            spoke: 0.0,
            down: 0.0,
        }
    }
    pub fn latency(&self) -> usize {
        self.delay.len() * Q
    }
    pub fn reset(&mut self) {
        self.kw.iter_mut().for_each(Biquad::reset);
        self.fast = 0.0;
        self.slow = 0.0;
        self.g = 0.0;
        self.delay.fill(Block::ZERO);
        self.pos = 0;
        self.started = false;
        self.open = 1.0;
        self.quiet = 0.0;
        self.doubt = 0.0;
        self.quick = 0.0;
        self.voiced = 0.0;
        self.deep.reset();
        (self.below, self.whole, self.voice, self.air, self.spoke, self.down) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    }
    /// How far a breath is turned down at this moment of the input.
    fn breath(&mut self, b: &Block, floor: f32, on: bool) -> f32 {
        let qr = self.rate / Q as f64;
        let mut low = *b;
        self.deep.process(&mut low);
        let of = |b: &Block| b.energy().iter().sum::<f64>() / Q as f64;
        let k = one_pole(0.02, qr);
        self.below += (of(&low) - self.below) * k;
        self.whole += (of(b) - self.whole) * k;
        let lu = |p: f64| (-0.691 + 10.0 * p.max(1e-12).log10()) as f32;
        let now = lu(self.quick);
        let airy = self.below < AIR * self.whole;
        // what was said last, vowels alone: a soft sentence behind a loud one is measured by itself soon
        if !airy && now > floor {
            self.voice += (self.quick - self.voice) * one_pole(if self.quick > self.voice { 0.03 } else { 0.4 }, qr)
        }
        let soft = self.started && now <= lu(self.voice) - AIR_LU;
        self.air = if on && soft && airy && now > floor { self.air + 1.0 / qr } else { 0.0 };
        self.spoke = if !soft || !airy && now > floor { self.spoke + 1.0 / qr } else { 0.0 };
        // (it comes back when the next word is there, which the look-ahead has seen)
        let (to, secs) = if self.air > AIR_SECS { (1.0, LEAVE) } else if self.spoke > WAIT || !on { (0.0, COME) } else { (self.down, COME) };
        let step = (1.0 / (secs * qr)) as f32;
        self.down += (to - self.down).clamp(-step, step);
        self.down
    }
    /// `b` becomes the delayed, levelled signal; returns the gain in dB.
    pub fn process(&mut self, b: &mut Block, p: &LevelParams) -> f32 {
        let mut k = *b;
        for f in &mut self.kw {
            f.process(&mut k);
        }
        let e: f64 = k.energy().iter().sum::<f64>() / Q as f64;
        let qr = self.rate / Q as f64;
        self.fast += (e - self.fast) * one_pole(0.08, qr);
        let lu = |p: f64| (-0.691 + 10.0 * p.max(1e-12).log10()) as f32;
        // the slow meter only listens while there is programme
        let mut live = lu(self.fast) > p.floor;
        // the level of the moment: a pause is noticed before it is heard
        self.quick += (e - self.quick) * one_pole(0.02, qr);
        if p.speech && self.started {
            let now = lu(self.quick);
            if now > p.floor && now <= lu(self.slow) - BREATH {
                // a breath, unless it goes on: then somebody speaks softly
                self.doubt += 1.0 / qr;
                live &= self.doubt > SOFT;
                if live {
                    self.slow = self.quick
                }
            } else {
                self.doubt = 0.0;
                live &= now > p.floor
            }
        }
        let hushed = self.down;
        let hush = self.breath(b, p.floor, p.breaths > 0.0);
        let was = self.open;
        if p.speech {
            let said = live && lu(self.quick) > p.floor.max(lu(self.slow) - BREATH);
            self.quiet = if said { 0.0 } else { self.quiet + 1.0 / qr };
            // it comes back just in time: the look-ahead is longer than it takes, and what is before a word is often a breath
            self.voiced = if said { self.voiced + 1.0 / qr } else { 0.0 };
            let (to, secs) = if self.voiced > WAIT { (1.0, COME) } else if self.quiet > HANG { (0.0, GO) } else { (self.open, COME) };
            let step = (1.0 / (secs * qr)) as f32;
            self.open += (to - self.open).clamp(-step, step)
        } else {
            self.open = 1.0
        }
        if live {
            if !self.started {
                self.started = true;
                self.slow = self.fast;
            }
            let tau = 2.5 - 2.2 * p.speed.clamp(0.0, 1.0) as f64;
            // rises are followed faster than falls
            let tau = if self.fast > self.slow { tau * 0.4 } else { tau };
            self.slow += (self.fast - self.slow) * one_pole(tau, qr);
        }
        let g0 = self.g;
        if live {
            let off = p.target - lu(self.slow);
            let want = (off - off.clamp(-0.5 * p.range, 0.5 * p.range)).clamp(-p.cut.abs(), p.boost.abs());
            // dB per second
            let up = (2.0 + 10.0 * p.speed) / qr as f32;
            let down = (6.0 + 24.0 * p.speed) / qr as f32;
            self.g += (want - g0).clamp(-down, up);
        }
        *b = std::mem::replace(&mut self.delay[self.pos], *b);
        self.pos = (self.pos + 1) % self.delay.len();
        // only a boost is taken back
        let shown = |g: f32, open: f32| if g > 0.0 { g * open } else { g };
        let of = |g: f32, open: f32, hush: f32| shown(g, open) - p.breaths * hush;
        b.ramp(lin(of(g0, was, hushed)), lin(of(self.g, self.open, hush)));
        of(self.g, self.open, hush)
    }
}
pub(super) struct LevelerFx {
    l: Leveler,
    dry: Vec<Block>,
    pos: usize,
    wet: Smooth,
    out: Smooth,
    turned: bool,
    g: f32,
    p: [Par; 10],
}
impl LevelerFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let l = Leveler::new(rate);
        Box::new(LevelerFx {
            dry: vec![Block::ZERO; l.latency() / Q],
            l,
            pos: 0,
            wet: Smooth::new(rate, 0.02),
            out: Smooth::new(rate, 0.02),
            turned: false,
            g: 0.0,
            p: [p("target", -18.0), p("max_gain", 9.0), p("max_cut", 12.0), p("speed", 40.0), p("floor", -50.0), p("mix", 100.0), p("speech", 0.0), p("output", 0.0), p("range", 0.0), p("breaths", 0.0)],
        })
    }
}
impl Fx for LevelerFx {
    fn latency(&self) -> usize {
        self.l.latency()
    }
    fn settle(&self, _: &LiveSet) -> usize {
        48000 * 4
    }
    fn reset(&mut self, c: &FxCtx) {
        self.l.reset();
        self.dry.fill(Block::ZERO);
        self.pos = 0;
        self.wet.reset();
        self.out.reset();
        let db = self.p[7].get(c.p);
        self.out.step(lin(db));
        self.turned = db != 0.0;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [t, boost, cut, speed, floor, mix, speech, out, range, breaths] = &self.p;
        let dry = std::mem::replace(&mut self.dry[self.pos], *b);
        self.pos = (self.pos + 1) % self.dry.len();
        self.g = self.l.process(
            b,
            &LevelParams { target: t.get(c.p), speed: speed.frac(c.p), boost: boost.get(c.p), cut: cut.get(c.p), floor: floor.get(c.p), speech: speech.on(c.p), range: range.get(c.p), breaths: breaths.get(c.p) },
        );
        // untouched samples stay what they are
        self.turned |= out.get(c.p) != 0.0;
        if self.turned {
            output(&mut self.out, b, out.get(c.p));
        }
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
    }
    /// Positive = the leveler is turning down.
    fn reduction(&self) -> f32 {
        -self.g
    }
}

// ------------------------------------------------------------------ tone helper
/// Filters with a fixed structure whose settings glide.
struct Tone<const N: usize> {
    f: [Biquad; N],
    set: Option<[Coefs; N]>,
}
impl<const N: usize> Tone<N> {
    fn new() -> Self {
        Tone { f: [Biquad::default(); N], set: None }
    }
    fn reset(&mut self) {
        self.f.iter_mut().for_each(Biquad::reset);
        self.set = None;
    }
    fn process(&mut self, b: &mut Block, c: [Coefs; N]) {
        let fresh = self.set.is_none();
        self.set = Some(c);
        for (f, c) in self.f.iter_mut().zip(c) {
            if fresh {
                f.c = c;
            }
            f.process_to(c, b);
        }
    }
}
/// Gains of exactly zero would collapse to the identity and could not glide.
fn g(db: f32) -> f64 {
    if db.abs() < 1e-3 { 1e-3 } else { db as f64 }
}

// ------------------------------------------------------------------ voice enhance
/// Dialogue clean-up in one effect: rumble filter, noise and room removal, de-essing, tone, compression, levelling.
pub(super) struct VoiceEnhanceFx {
    rate: f64,
    nr: Denoiser,
    ess: DeEsser,
    tone: Tone<6>,
    comp: Compressor,
    lev: Leveler,
    dry: Vec<Block>,
    pos: usize,
    wet: Smooth,
    gr: f32,
    p: [Par; 7],
}
impl VoiceEnhanceFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let (nr, lev) = (Denoiser::new(rate, None), Leveler::new(rate));
        let lat = nr.latency() + lev.latency();
        Box::new(VoiceEnhanceFx {
            rate,
            nr,
            ess: DeEsser::new(rate),
            tone: Tone::new(),
            comp: Compressor::new(rate),
            lev,
            dry: vec![Block::ZERO; lat / Q],
            pos: 0,
            wet: Smooth::new(rate, 0.02),
            gr: 0.0,
            p: [
                p("character", 0.0),
                p("clarity", 40.0),
                p("warmth", 20.0),
                p("noise", 30.0),
                p("room", 0.0),
                p("level", 40.0),
                p("mix", 100.0),
            ],
        })
    }
}
impl Fx for VoiceEnhanceFx {
    fn latency(&self) -> usize {
        self.dry.len() * Q
    }
    fn settle(&self, _: &LiveSet) -> usize {
        48000 * 4
    }
    fn reset(&mut self, c: &FxCtx) {
        self.nr.reset(c.sample + self.lev.latency() as i64);
        self.ess.reset();
        self.tone.reset();
        self.comp.reset(true);
        self.lev.reset();
        self.dry.fill(Block::ZERO);
        self.pos = 0;
        self.wet.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [ch, clarity, warmth, noise, room, level, mix] = &self.p;
        let p = c.p;
        let dry = std::mem::replace(&mut self.dry[self.pos], *b);
        self.pos = (self.pos + 1) % self.dry.len();
        let r = self.rate;
        let (cl, wm, lv) = (clarity.frac(p).clamp(0.0, 1.0), warmth.frac(p).clamp(0.0, 1.0), level.frac(p).clamp(0.0, 1.0));
        self.nr.process(
            b,
            &DenoiseParams {
                amount: 30.0 * noise.frac(p).clamp(0.0, 1.0),
                bias: 1.0,
                smoothing: 0.7,
                wide: 0.0,
                learned: false,
                steady: false,
                room: room.frac(p),
                decay: DECAY,
                depth: DEPTH,
                tail: 0.0,
            },
        );
        // character: (rumble filter, body, mud, presence, air, top cut, compression)
        let (hp, body, mud, pres, air, lp, squeeze): (f64, f32, f32, f32, f32, f64, f32) = match ch.choice(p) {
            "warm" => (70.0, 2.5, 0.0, -1.0, -2.0, 18000.0, 1.0),
            "bright" => (90.0, -1.5, -2.0, 2.5, 3.0, 20000.0, 1.0),
            "broadcast" => (65.0, 3.0, -2.5, 2.0, 1.5, 20000.0, 1.8),
            "telephone" => (320.0, 0.0, 0.0, 4.0, 0.0, 3300.0, 1.5),
            _ => (75.0, 0.0, 0.0, 0.0, 0.0, 20000.0, 1.0),
        };
        self.tone.process(
            b,
            [
                highpass(r, hp, 0.707),
                low_shelf(r, 180.0, 0.7, g(body + 4.0 * wm)),
                bell(r, 320.0, 0.9, g(mud - 3.5 * cl)),
                bell(r, 3600.0, 0.8, g(pres + 5.0 * cl)),
                high_shelf(r, 9500.0, 0.7, g(air + 3.0 * cl)),
                lowpass(r, lp.min(0.45 * r), 0.707),
            ],
        );
        // brighter settings need more sibilance control
        self.ess.process(
            b,
            &DeEssParams {
                freq: 6200.0,
                width: 1.5,
                threshold: -27.0 - 6.0 * cl,
                range: 4.0 + 6.0 * cl,
                shelf: true,
                split: true,
                listen: false,
                relative: false,
            },
        );
        let key = linked(b);
        self.gr = self.comp.process(
            b,
            &key,
            &CompParams {
                threshold: -24.0,
                ratio: 1.0 + 2.5 * lv * squeeze,
                knee: 10.0,
                attack: 6.0,
                release: 110.0,
                makeup: 2.0 * lv * squeeze,
                mix: 1.0,
            },
            true,
        );
        self.lev.process(b, &LevelParams { target: -20.0, speed: 0.5, boost: 14.0 * lv, cut: 14.0 * lv, floor: -48.0, speech: false, range: 0.0, breaths: 0.0 });
        blend(&mut self.wet, &dry, b, mix.frac(p));
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}

// ------------------------------------------------------------------ vocal channel
/// Classic vocal strip: low cut, three-band tone, compressor, de-esser.
pub(super) struct VocalChannelFx {
    rate: f64,
    cut: Tone<1>,
    tone: Tone<3>,
    comp: Compressor,
    ess: DeEsser,
    cut_on: Smooth,
    tone_on: Smooth,
    ess_on: Smooth,
    out: Smooth,
    gr: f32,
    p: [Par; 15],
}
impl VocalChannelFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let sm = || Smooth::new(rate, 0.01);
        Box::new(VocalChannelFx {
            rate,
            cut: Tone::new(),
            tone: Tone::new(),
            comp: Compressor::new(rate),
            ess: DeEsser::new(rate),
            cut_on: sm(),
            tone_on: sm(),
            ess_on: sm(),
            out: Smooth::new(rate, 0.02),
            gr: 0.0,
            p: [
                p("hpf_on", 1.0),
                p("hpf_freq", 80.0),
                p("eq_on", 1.0),
                p("low", 0.0),
                p("mid", 0.0),
                p("mid_freq", 2500.0),
                p("high", 0.0),
                p("comp_on", 1.0),
                p("comp_threshold", -20.0),
                p("comp_ratio", 3.0),
                p("comp_makeup", 3.0),
                p("deess_on", 1.0),
                p("deess_threshold", -28.0),
                p("deess_freq", 6500.0),
                p("output", 0.0),
            ],
        })
    }
}
impl Fx for VocalChannelFx {
    fn settle(&self, _: &LiveSet) -> usize {
        48000
    }
    fn reset(&mut self, c: &FxCtx) {
        self.cut.reset();
        self.tone.reset();
        self.comp.reset(self.p[7].on(c.p));
        self.ess.reset();
        self.cut_on.reset();
        self.tone_on.reset();
        self.ess_on.reset();
        self.out.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [hpf_on, hpf, eq_on, low, mid, mid_f, high, comp_on, thr, ratio, makeup, ess_on, ess_t, ess_f, out] = &self.p;
        let (p, r) = (c.p, self.rate);
        // each section keeps running and is faded in or out when switched
        let dry = *b;
        self.cut.process(b, [highpass(r, hpf.get(p) as f64, 0.707)]);
        blend(&mut self.cut_on, &dry, b, hpf_on.on(p) as u8 as f32);
        let dry = *b;
        self.tone.process(
            b,
            [
                low_shelf(r, 160.0, 0.7, g(low.get(p))),
                bell(r, mid_f.get(p) as f64, 0.8, g(mid.get(p))),
                high_shelf(r, 9000.0, 0.7, g(high.get(p))),
            ],
        );
        blend(&mut self.tone_on, &dry, b, eq_on.on(p) as u8 as f32);
        let key = linked(b);
        self.gr = self.comp.process(
            b,
            &key,
            &CompParams {
                threshold: thr.get(p),
                ratio: ratio.get(p),
                knee: 8.0,
                attack: 5.0,
                release: 110.0,
                makeup: makeup.get(p),
                mix: 1.0,
            },
            comp_on.on(p),
        );
        let dry = *b;
        self.ess.process(
            b,
            &DeEssParams { freq: ess_f.get(p), width: 1.2, threshold: ess_t.get(p), range: 10.0, shelf: false, split: true, listen: false, relative: false },
        );
        blend(&mut self.ess_on, &dry, b, ess_on.on(p) as u8 as f32);
        output(&mut self.out, b, out.get(p));
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}
