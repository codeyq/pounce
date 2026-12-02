//! Compressor of four bands, soft clipper, and what a sound is heard through (telephone, radio, the next room).
use super::basic::{blend, output};
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, Coefs, bell, cascade, highpass, low_shelf, lowpass, rbj};
use crate::dsp::delay::{DelayLine, Smooth};
use crate::dsp::dynamics::{CompParams, Compressor, linked};
use crate::dsp::math::lin;
use crate::dsp::oversample::{OS, Oversampler};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};

// ------------------------------------------------------------------ multiband
const BANDS: usize = 4;
const BUTTER: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// Two bands that are the input again when they are added, but for its phase: Linkwitz and Riley, fourth order (two Butterworth filters each; J. Audio Eng. Soc.
/// 24, 1976). What is added is the allpass of the same frequency.
struct Crossover {
    lo: [Biquad; 2],
    hi: [Biquad; 2],
}
impl Crossover {
    fn new() -> Crossover {
        Crossover { lo: [Biquad::default(); 2], hi: [Biquad::default(); 2] }
    }
    fn reset(&mut self) {
        self.lo.iter_mut().chain(&mut self.hi).for_each(Biquad::reset)
    }
    /// `b` becomes the lower band; the upper one.
    fn split(&mut self, b: &mut Block, rate: f64, hz: f64, fresh: bool) -> Block {
        let (lo, hi) = (rbj::lowpass(rate, hz, BUTTER), rbj::highpass(rate, hz, BUTTER));
        if fresh {
            self.lo.iter_mut().for_each(|f| f.c = lo);
            self.hi.iter_mut().for_each(|f| f.c = hi);
        }
        let mut up = *b;
        if self.lo[0].c == lo {
            cascade(&mut self.lo, b);
            cascade(&mut self.hi, &mut up);
        } else {
            self.lo.iter_mut().for_each(|f| f.process_to(lo, b));
            self.hi.iter_mut().for_each(|f| f.process_to(hi, &mut up));
        }
        up
    }
}
/// The phase of a crossover that a band does not go through.
fn turn(f: &mut Biquad, b: &mut Block, rate: f64, hz: f64, fresh: bool) {
    let c: Coefs = rbj::allpass(rate, hz, BUTTER);
    if fresh {
        f.c = c;
    }
    f.process_to(c, b);
}
pub(super) struct MultibandFx {
    cross: [Crossover; BANDS - 1],
    turns: [Biquad; 2],
    comp: [Compressor; BANDS],
    gain: [Smooth; BANDS],
    out: Smooth,
    fresh: bool,
    gr: f32,
    freq: [Par; BANDS - 1],
    band: [[Par; 6]; BANDS],
    p: [Par; 4],
}
impl MultibandFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let band = std::array::from_fn(|i| {
            let q = |w: &str, d: f32| Par::new(s, &format!("band{}_{w}", i + 1), d);
            [q("on", 1.0), q("threshold", -24.0), q("ratio", 2.0), q("attack", 10.0), q("release", 120.0), q("gain", 0.0)]
        });
        Box::new(MultibandFx {
            cross: std::array::from_fn(|_| Crossover::new()),
            turns: [Biquad::default(); 2],
            comp: std::array::from_fn(|_| Compressor::new(rate)),
            gain: std::array::from_fn(|_| Smooth::new(rate, 0.02)),
            out: Smooth::new(rate, 0.02),
            fresh: true,
            gr: 0.0,
            freq: [p("freq1", 120.0), p("freq2", 800.0), p("freq3", 5000.0)],
            band,
            p: [p("knee", 6.0), p("listen", 0.0), p("output", 0.0), p("mix", 100.0)],
        })
    }
}
impl Fx for MultibandFx {
    fn settle(&self, p: &LiveSet) -> usize {
        4800 + (0.048 * 4.5 * self.band.iter().map(|b| b[4].get(p)).fold(0.0, f32::max)) as usize
    }
    fn reset(&mut self, c: &FxCtx) {
        self.cross.iter_mut().for_each(Crossover::reset);
        self.turns.iter_mut().for_each(Biquad::reset);
        self.comp.iter_mut().zip(&self.band).for_each(|(k, b)| k.reset(b[0].on(c.p)));
        self.gain.iter_mut().for_each(Smooth::reset);
        self.out.reset();
        self.fresh = true;
        self.gr = 0.0;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [knee, listen, out, mix] = &self.p;
        // each a third of an octave above the one below it, at least
        let f1 = self.freq[0].get(c.p) as f64;
        let f2 = (self.freq[1].get(c.p) as f64).max(1.26 * f1);
        let f3 = (self.freq[2].get(c.p) as f64).max(1.26 * f2).min(0.42 * c.rate);
        let (f2, f1) = (f2.min(f3 / 1.26), f1.min(f3 / 1.5876));
        let fresh = std::mem::take(&mut self.fresh);
        let mut low = *b;
        let mut high = self.cross[1].split(&mut low, c.rate, f2, fresh);
        turn(&mut self.turns[0], &mut low, c.rate, f3, fresh);
        turn(&mut self.turns[1], &mut high, c.rate, f1, fresh);
        let mid_low = self.cross[0].split(&mut low, c.rate, f1, fresh);
        let top = self.cross[2].split(&mut high, c.rate, f3, fresh);
        let mut bands = [low, mid_low, high, top];
        // one band alone, or all
        let only = (listen.get(c.p).round().max(0.0) as usize).checked_sub(1);
        b.clear();
        self.gr = 0.0;
        for (i, x) in bands.iter_mut().enumerate() {
            let [on, threshold, ratio, attack, release, gain] = &self.band[i];
            let p = CompParams { threshold: threshold.get(c.p), ratio: ratio.get(c.p), knee: knee.get(c.p), attack: attack.get(c.p), release: release.get(c.p), makeup: 0.0, mix: mix.frac(c.p) };
            let key = linked(x);
            let gr = self.comp[i].process(x, &key, &p, on.on(c.p));
            self.gr = self.gr.max(gr);
            let g = if only.is_some_and(|o| o != i) { 0.0 } else if on.on(c.p) { lin(gain.get(c.p)) } else { 1.0 };
            let (u, v) = self.gain[i].step(g);
            x.ramp(u, v);
            b.add(x);
        }
        output(&mut self.out, b, out.get(c.p));
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}

// ------------------------------------------------------------------ soft clip
/// Straight up to the knee, from there bent into the ceiling; four times the rate inside.
pub(super) struct SoftClipFx {
    os: [Oversampler; CH],
    dry: Block,
    drive: Smooth,
    wet: Smooth,
    out: Smooth,
    last: (f32, f32),
    gr: f32,
    p: [Par; 5],
}
impl SoftClipFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(SoftClipFx {
            os: Default::default(),
            dry: Block::ZERO,
            drive: Smooth::new(rate, 0.02),
            wet: Smooth::new(rate, 0.02),
            out: Smooth::new(rate, 0.02),
            last: (0.0, 0.0),
            gr: 0.0,
            p: [p("drive", 0.0), p("ceiling", -1.0), p("softness", 6.0), p("output", 0.0), p("mix", 100.0)],
        })
    }
}
/// `knee` and `top` are linear: below the first one a sound is itself, above the second one nothing is.
fn bend(x: f32, knee: f32, top: f32) -> f32 {
    let a = x.abs();
    if a <= knee {
        return x;
    }
    let room = (top - knee).max(1e-6);
    (knee + room * ((a - knee) / room).tanh()).copysign(x)
}
impl Fx for SoftClipFx {
    fn latency(&self) -> usize {
        Oversampler::LATENCY
    }
    fn settle(&self, _: &LiveSet) -> usize {
        256
    }
    fn reset(&mut self, _: &FxCtx) {
        self.os.iter_mut().for_each(Oversampler::reset);
        self.dry = Block::ZERO;
        self.drive.reset();
        self.wet.reset();
        self.out.reset();
        self.last = (0.0, 0.0);
        self.gr = 0.0;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [drive, ceiling, softness, out, mix] = &self.p;
        let top = lin(ceiling.get(c.p));
        let knee = lin(ceiling.get(c.p) - softness.get(c.p));
        if self.last.1 == 0.0 {
            self.last = (knee, top);
        }
        let ((k0, t0), (k1, t1)) = (self.last, (knee, top));
        self.last = (knee, top);
        let (d0, d1) = self.drive.step(lin(drive.get(c.p)));
        let dry = std::mem::replace(&mut self.dry, *b);
        let n = (Q * OS) as f32;
        let mut most = 0.0f32;
        for ch in 0..CH {
            self.os[ch].process(&mut b.ch[ch], |v| {
                for (i, x) in v.iter_mut().enumerate() {
                    let t = i as f32 / n;
                    let d = *x * (d0 + (d1 - d0) * t);
                    let y = bend(d, k0 + (k1 - k0) * t, t0 + (t1 - t0) * t);
                    most = most.max(d.abs() / y.abs().max(1e-9));
                    *x = y;
                }
            });
        }
        self.gr = if most > 1.0001 && most.is_finite() { 20.0 * most.log10() } else { 0.0 };
        // (what the filters ring behind a steep edge does not pass the ceiling either)
        if most > 1.0001 {
            b.ch.iter_mut().flatten().for_each(|x| *x = x.clamp(-t1.max(t0), t1.max(t0)));
        }
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
        output(&mut self.out, b, out.get(c.p));
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}

// ------------------------------------------------------------------ heard through
/// Filters, grit (dB of drive) and reflections of something that a sound is heard through.
#[derive(Clone, Copy)]
struct Through {
    cut: [f64; 2],
    /// Butterworth sections of each end.
    order: usize,
    bell: (f64, f64, f64),
    shelf: f64,
    drive: f32,
    /// ms, gain of the first reflections.
    walls: [(f32, f32); 4],
}
/// The band of a telephone is that of ITU-T G.712 (300 to 3400 Hz); the others are by ear.
fn through(name: &str) -> Through {
    const NO: [(f32, f32); 4] = [(0.0, 0.0); 4];
    match name {
        "radio" => Through { cut: [250.0, 4500.0], order: 1, bell: (1200.0, 0.8, 5.0), shelf: 0.0, drive: 12.0, walls: NO },
        "next_room" => Through { cut: [60.0, 520.0], order: 2, bell: (180.0, 0.9, 3.0), shelf: 2.0, drive: 0.0, walls: [(11.0, 0.45), (19.0, 0.35), (31.0, 0.25), (47.0, 0.18)] },
        "television" => Through { cut: [180.0, 7000.0], order: 1, bell: (2500.0, 0.9, 3.0), shelf: 0.0, drive: 4.0, walls: [(4.0, 0.2), (9.0, 0.12), (0.0, 0.0), (0.0, 0.0)] },
        "megaphone" => Through { cut: [500.0, 4000.0], order: 2, bell: (1500.0, 1.2, 8.0), shelf: 0.0, drive: 24.0, walls: NO },
        _ => Through { cut: [300.0, 3400.0], order: 3, bell: (1800.0, 0.8, 3.0), shelf: 0.0, drive: 8.0, walls: NO },
    }
}
/// Q of the sections of a Butterworth filter of twice the order.
fn butter(n: usize, k: usize) -> f64 {
    1.0 / (2.0 * ((2 * k + 1) as f64 * std::f64::consts::PI / (4 * n) as f64).cos())
}
pub(super) struct ThroughFx {
    f: [Biquad; 8],
    of: &'static str,
    os: [Oversampler; CH],
    walls: [DelayLine; CH],
    dry: Block,
    wet: Smooth,
    out: Smooth,
    amount: Smooth,
    p: [Par; 4],
}
impl ThroughFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(ThroughFx {
            f: [Biquad::default(); 8],
            of: "",
            os: Default::default(),
            walls: std::array::from_fn(|_| DelayLine::new((0.06 * rate) as usize + 8)),
            dry: Block::ZERO,
            wet: Smooth::new(rate, 0.02),
            out: Smooth::new(rate, 0.02),
            amount: Smooth::new(rate, 0.02),
            p: [p("through", 0.0), p("grit", 50.0), p("output", 0.0), p("mix", 100.0)],
        })
    }
    fn coefs(t: &Through, rate: f64) -> [Coefs; 8] {
        let mut c = [Coefs::ID; 8];
        for k in 0..t.order {
            c[k] = highpass(rate, t.cut[0], butter(t.order, k));
            c[3 + k] = lowpass(rate, t.cut[1].min(0.42 * rate), butter(t.order, k));
        }
        c[6] = bell(rate, t.bell.0, t.bell.1, t.bell.2);
        c[7] = if t.shelf == 0.0 { Coefs::ID } else { low_shelf(rate, 150.0, 0.7, t.shelf) };
        c
    }
}
impl Fx for ThroughFx {
    fn latency(&self) -> usize {
        Oversampler::LATENCY
    }
    fn settle(&self, _: &LiveSet) -> usize {
        9600
    }
    fn reset(&mut self, _: &FxCtx) {
        self.f.iter_mut().for_each(Biquad::reset);
        self.of = "";
        self.os.iter_mut().for_each(Oversampler::reset);
        self.walls.iter_mut().for_each(DelayLine::clear);
        self.dry = Block::ZERO;
        self.wet.reset();
        self.out.reset();
        self.amount.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [what, grit, out, mix] = &self.p;
        let name = what.choice(c.p);
        let t = through(name);
        let dry = std::mem::replace(&mut self.dry, *b);
        if self.of != name {
            let to = Self::coefs(&t, c.rate);
            // another one is turned to over a quantum
            if self.of.is_empty() {
                self.f.iter_mut().zip(to).for_each(|(f, c)| f.c = c);
                cascade(&mut self.f, b);
            } else {
                self.f.iter_mut().zip(to).for_each(|(f, c)| f.process_to(c, b));
            }
            self.of = name;
        } else {
            cascade(&mut self.f, b);
        }
        // as loud as it was, driven by as much
        let (d0, d1) = self.amount.step(lin(t.drive * 2.0 * grit.frac(c.p)));
        let n = (Q * OS) as f32;
        for ch in 0..CH {
            self.os[ch].process(&mut b.ch[ch], |v| {
                for (i, x) in v.iter_mut().enumerate() {
                    let d = d0 + (d1 - d0) * i as f32 / n;
                    // (a level of -18 dBFS keeps it)
                    *x = if d > 1.0001 { (*x * d).tanh() * 0.126 / (0.126 * d).tanh() } else { *x };
                }
            });
            for x in b.ch[ch].iter_mut() {
                self.walls[ch].push(*x);
                for (ms, g) in t.walls.iter().filter(|w| w.1 > 0.0) {
                    // (the two ears are not as far from them)
                    let d = (*ms * 1e-3 * c.rate as f32 * if ch == 0 { 1.0 } else { 1.13 }) as usize;
                    *x += self.walls[ch].get(d) * g;
                }
            }
        }
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
        output(&mut self.out, b, out.get(c.p));
    }
}
