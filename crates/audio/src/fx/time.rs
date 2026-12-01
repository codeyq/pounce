//! Reverb, delay, chorus and flanger.
use super::basic::blend;
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, highpass1, lowpass};
use crate::dsp::delay::{DelayLine, Reverb, ReverbParams, Smooth};
use crate::dsp::{Block, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};
use std::f32::consts::TAU;

/// Balanced send-style mix: the dry signal stays at full level up to 50 %, then fades out; 100 % is wet only.
fn send_mix(dry: &mut Smooth, wet: &mut Smooth, b: &mut Block, w: &mut Block, mix: f32) {
    let m = mix.clamp(0.0, 1.0);
    let (a, z) = dry.step((2.0 * (1.0 - m)).min(1.0));
    b.ramp(a, z);
    let (a, z) = wet.step((2.0 * m).min(1.0));
    w.ramp(a, z);
    b.add(w);
}

// ------------------------------------------------------------------ reverb
pub(super) struct ReverbFx {
    rv: Reverb,
    dry: Smooth,
    wet: Smooth,
    p: [Par; 11],
}
impl ReverbFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(ReverbFx {
            rv: Reverb::new(rate),
            dry: Smooth::new(rate, 0.03),
            wet: Smooth::new(rate, 0.03),
            p: [
                p("space", 0.0),
                p("size", 45.0),
                p("decay", 1.6),
                p("predelay", 15.0),
                p("diffusion", 70.0),
                p("early", 50.0),
                p("damping", 6000.0),
                p("low_cut", 120.0),
                p("high_cut", 12000.0),
                p("width", 100.0),
                p("mix", 20.0),
            ],
        })
    }
    fn params(&self, p: &LiveSet) -> ReverbParams {
        let [space, size, decay, pre, diff, early, damp, lc, hc, width, _] = &self.p;
        let mut r = ReverbParams {
            decay: decay.get(p),
            size: size.frac(p),
            predelay: pre.get(p) * 1e-3,
            damping: damp.get(p),
            diffusion: diff.frac(p),
            low_cut: lc.get(p),
            high_cut: hc.get(p),
            width: width.frac(p),
            modulation: 0.25,
            early: early.frac(p),
            spring: false,
        };
        // the space sets the character around the user's values
        match space.choice(p) {
            "room" => r.size *= 0.55,
            "chamber" => {
                r.size *= 0.7;
                r.early *= 0.8;
                r.diffusion = r.diffusion.max(0.6);
            }
            "plate" => {
                r.size *= 0.5;
                r.early *= 0.1;
                r.diffusion = r.diffusion.max(0.85);
                r.modulation = 0.45;
            }
            "cathedral" => {
                r.size = (0.25 + r.size * 1.2).min(1.0);
                r.early *= 0.6;
            }
            "spring" => {
                r.size *= 0.35;
                r.early = 0.0;
                r.high_cut = r.high_cut.min(5500.0);
                r.low_cut = r.low_cut.max(150.0);
                r.modulation = 0.6;
                r.spring = true;
            }
            _ => {}
        }
        r
    }
}
impl Fx for ReverbFx {
    fn settle(&self, p: &LiveSet) -> usize {
        (self.p[2].get(p).min(10.0) * 48000.0) as usize
    }
    fn reset(&mut self, c: &FxCtx) {
        self.rv.reset(c.clock as f64 * 0.31 / c.rate);
        self.dry.reset();
        self.wet.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let r = self.params(c.p);
        let mut w = *b;
        self.rv.process(&mut w, &r);
        send_mix(&mut self.dry, &mut self.wet, b, &mut w, self.p[10].frac(c.p));
    }
}

// ------------------------------------------------------------------ delay
pub(super) struct DelayFx {
    line: [DelayLine; 2],
    /// Current and next delay in samples, crossfaded when the time changes.
    cur: usize,
    next: usize,
    xf: f32,
    fresh: bool,
    lc: Biquad,
    hc: Biquad,
    cuts: [f32; 2],
    dry: Smooth,
    wet: Smooth,
    fb: Smooth,
    p: [Par; 8],
}
impl DelayFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let max = (5.0 * rate) as usize + 64;
        Box::new(DelayFx {
            line: [DelayLine::new(max), DelayLine::new(max)],
            cur: Q,
            next: Q,
            xf: 1.0,
            fresh: true,
            lc: Biquad::default(),
            hc: Biquad::default(),
            cuts: [0.0; 2],
            dry: Smooth::new(rate, 0.02),
            wet: Smooth::new(rate, 0.02),
            fb: Smooth::new(rate, 0.02),
            p: [
                p("time", 350.0),
                p("feedback", 30.0),
                p("ping_pong", 0.0),
                p("low_cut", 100.0),
                p("high_cut", 8000.0),
                p("mix", 25.0),
                p("sync", 0.0),
                p("tempo", 120.0),
            ],
        })
    }
    /// Milliseconds: the time, or the length of a note at the tempo.
    fn ms(&self, p: &LiveSet) -> f32 {
        let b = super::modulation::beats(self.p[6].choice(p));
        if b > 0.0 { (b * 60000.0 / self.p[7].get(p).max(1.0)).min(5000.0) } else { self.p[0].get(p) }
    }
}
impl Fx for DelayFx {
    fn settle(&self, p: &LiveSet) -> usize {
        // repeats until -60 dB
        let fb = self.p[1].frac(p).clamp(0.0, 0.99);
        let n = if fb < 0.01 { 1.0 } else { (0.001f32.ln() / fb.ln()).clamp(1.0, 60.0) };
        ((self.ms(p) * 0.048 * n) as usize).min(48000 * 15)
    }
    fn reset(&mut self, _: &FxCtx) {
        self.line.iter_mut().for_each(DelayLine::clear);
        self.lc.reset();
        self.hc.reset();
        self.fresh = true;
        self.dry.reset();
        self.wet.reset();
        self.fb.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let ms = self.ms(c.p);
        let [_, feedback, ping, low, high, mix, ..] = &self.p;
        let t = ((ms * 1e-3 * c.rate as f32).round() as usize).clamp(2, self.line[0].max() - 8);
        if self.fresh {
            self.fresh = false;
            self.cur = t;
            self.next = t;
            self.xf = 1.0;
        } else if t != self.next && self.xf >= 1.0 {
            self.cur = self.next;
            self.next = t;
            self.xf = 0.0;
        }
        let cuts = [low.get(c.p), high.get(c.p)];
        if cuts != self.cuts {
            self.cuts = cuts;
            self.lc.c = highpass1(c.rate, cuts[0] as f64);
            self.hc.c = lowpass(c.rate, (cuts[1] as f64).min(0.49 * c.rate), 0.6);
        }
        let ping = ping.on(c.p);
        let (f0, f1) = self.fb.step(feedback.frac(c.p).clamp(0.0, 0.99));
        let df = (f1 - f0) / Q as f32;
        let dx = 1.0 / (0.03 * c.rate as f32);
        let mut w = Block::ZERO;
        for i in 0..Q {
            let mut y = [0.0f32; 2];
            for k in 0..2 {
                let n = self.line[k].get(self.next - 1);
                y[k] = if self.xf < 1.0 {
                    let o = self.line[k].get(self.cur - 1);
                    o + (n - o) * self.xf
                } else {
                    n
                };
            }
            self.xf = (self.xf + dx).min(1.0);
            let f = self.lc.tick([y[0] as f64, y[1] as f64]);
            let f = self.hc.tick(f);
            let fb = f0 + df * i as f32;
            let (x0, x1) = (b.ch[0][i], b.ch[1][i]);
            if ping {
                // every bounce loses the feedback factor
                self.line[0].push((x0 + x1) * 0.5 + f[1] as f32 * fb);
                self.line[1].push(f[0] as f32 * fb);
            } else {
                self.line[0].push(x0 + f[0] as f32 * fb);
                self.line[1].push(x1 + f[1] as f32 * fb);
            }
            w.ch[0][i] = f[0] as f32;
            w.ch[1][i] = f[1] as f32;
        }
        self.lc.settle();
        self.hc.settle();
        send_mix(&mut self.dry, &mut self.wet, b, &mut w, mix.frac(c.p));
    }
}

// ------------------------------------------------------------------ chorus / flanger
/// LFO whose phase is a pure function of the timeline position while its rate is constant.
#[derive(Clone, Copy)]
struct Lfo {
    ph: f64,
}
impl Lfo {
    fn reset(&mut self, hz: f32, c: &FxCtx) {
        self.ph = (c.clock as f64 * hz as f64 / c.rate).rem_euclid(1.0)
    }
    /// Phase at the start of the quantum (cycles) and increment per sample.
    fn step(&mut self, hz: f32, c: &FxCtx) -> (f32, f32) {
        let a = self.ph;
        let d = hz as f64 / c.rate;
        self.ph = (a + d * Q as f64).fract();
        (a as f32, d as f32)
    }
}
pub(super) struct ChorusFx {
    line: [DelayLine; 2],
    lfo: Lfo,
    wet: Smooth,
    depth: Smooth,
    base: Smooth,
    p: [Par; 6],
}
impl ChorusFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let max = (0.115 * rate) as usize;
        Box::new(ChorusFx {
            line: [DelayLine::new(max), DelayLine::new(max)],
            lfo: Lfo { ph: 0.0 },
            wet: Smooth::new(rate, 0.02),
            depth: Smooth::new(rate, 0.05),
            base: Smooth::new(rate, 0.05),
            p: [p("rate", 0.8), p("depth", 3.0), p("delay", 18.0), p("voices", 3.0), p("spread", 80.0), p("mix", 50.0)],
        })
    }
}
impl Fx for ChorusFx {
    fn settle(&self, _: &LiveSet) -> usize {
        9600
    }
    fn reset(&mut self, c: &FxCtx) {
        self.line.iter_mut().for_each(DelayLine::clear);
        self.lfo.reset(self.p[0].get(c.p), c);
        self.wet.reset();
        self.depth.reset();
        self.base.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [rate, depth, delay, voices, spread, mix] = &self.p;
        let (ph, dp) = self.lfo.step(rate.get(c.p), c);
        let k = c.rate as f32 * 1e-3;
        let n = (voices.get(c.p).round() as usize).clamp(1, 8);
        let (b0, b1) = self.base.step(delay.get(c.p) * k);
        let (d0, d1) = self.depth.step(depth.get(c.p) * k);
        let wd = spread.frac(c.p).clamp(0.0, 1.0);
        let norm = 1.0 / (n as f32).sqrt();
        let mut w = Block::ZERO;
        for i in 0..Q {
            let u = i as f32 / Q as f32;
            let (base, swing) = (b0 + (b1 - b0) * u, d0 + (d1 - d0) * u);
            self.line[0].push(b.ch[0][i]);
            self.line[1].push(b.ch[1][i]);
            let t = ph + dp * i as f32;
            let (mut l, mut r) = (0.0, 0.0);
            for v in 0..n {
                let o = v as f32 / n as f32;
                // the delay swings between `delay` and `delay + depth`
                let a = base + swing * (0.5 + 0.5 * (TAU * (t + o)).sin());
                let z = base + swing * (0.5 + 0.5 * (TAU * (t + o + 0.25 * wd)).sin());
                l += self.line[0].read(a.max(1.0));
                r += self.line[1].read(z.max(1.0));
            }
            w.ch[0][i] = l * norm;
            w.ch[1][i] = r * norm;
        }
        let dry = std::mem::replace(b, w);
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
    }
}

pub(super) struct FlangerFx {
    line: [DelayLine; 2],
    lfo: Lfo,
    wet: Smooth,
    depth: Smooth,
    base: Smooth,
    fb: Smooth,
    p: [Par; 6],
}
impl FlangerFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let max = (0.04 * rate) as usize;
        Box::new(FlangerFx {
            line: [DelayLine::new(max), DelayLine::new(max)],
            lfo: Lfo { ph: 0.0 },
            wet: Smooth::new(rate, 0.02),
            depth: Smooth::new(rate, 0.05),
            base: Smooth::new(rate, 0.05),
            fb: Smooth::new(rate, 0.02),
            p: [p("rate", 0.25), p("depth", 2.0), p("delay", 1.0), p("feedback", 40.0), p("phase", 90.0), p("mix", 50.0)],
        })
    }
}
impl Fx for FlangerFx {
    fn settle(&self, _: &LiveSet) -> usize {
        9600
    }
    fn reset(&mut self, c: &FxCtx) {
        self.line.iter_mut().for_each(DelayLine::clear);
        self.lfo.reset(self.p[0].get(c.p), c);
        self.wet.reset();
        self.depth.reset();
        self.base.reset();
        self.fb.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [rate, depth, delay, feedback, phase, mix] = &self.p;
        let (ph, dp) = self.lfo.step(rate.get(c.p), c);
        let k = c.rate as f32 * 1e-3;
        let (b0, b1) = self.base.step(delay.get(c.p) * k);
        let (s0, s1) = self.depth.step(depth.get(c.p) * k);
        let (f0, f1) = self.fb.step(feedback.frac(c.p).clamp(-0.98, 0.98));
        let off = phase.get(c.p) / 360.0;
        let mut w = Block::ZERO;
        for i in 0..Q {
            let u = i as f32 / Q as f32;
            let (base, swing, fb) = (b0 + (b1 - b0) * u, s0 + (s1 - s0) * u, f0 + (f1 - f0) * u);
            let t = ph + dp * i as f32;
            for ch in 0..2 {
                let d = (base + swing * (0.5 + 0.5 * (TAU * (t + off * ch as f32)).sin())).max(1.0);
                // read before write: the newest sample is one sample old
                let y = self.line[ch].read((d - 1.0).max(1.0));
                self.line[ch].push(b.ch[ch][i] + y * fb);
                w.ch[ch][i] = y;
            }
        }
        let dry = std::mem::replace(b, w);
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
    }
}
