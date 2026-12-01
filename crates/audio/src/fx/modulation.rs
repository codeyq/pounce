//! Phaser, tremolo and vibrato, and the note lengths of tempo-synced effects.
use super::basic::blend;
use super::{Fx, FxCtx, Par};
use crate::dsp::delay::{DelayLine, Smooth};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};
use std::f32::consts::TAU;

/// Length of a note in quarter notes by its id ("1/4", "1/8d" dotted, "1/8t" triplet); 0 = not synced.
pub(super) fn beats(note: &str) -> f32 {
    let (n, k) = match note.as_bytes().last() {
        Some(b'd') => (&note[..note.len() - 1], 1.5),
        Some(b't') => (&note[..note.len() - 1], 2.0 / 3.0),
        _ => (note, 1.0),
    };
    n.strip_prefix("1/").and_then(|d| d.parse::<f32>().ok()).filter(|d| *d > 0.0).map_or(0.0, |d| 4.0 / d * k)
}
/// Oscillator whose phase is a pure function of the timeline while its rate is constant.
#[derive(Clone, Copy, Default)]
struct Lfo {
    ph: f64,
}
impl Lfo {
    fn reset(&mut self, hz: f32, c: &FxCtx) {
        self.ph = (c.sample as f64 * hz as f64 / c.rate).rem_euclid(1.0)
    }
    /// Phase at the start of the quantum (cycles), increment per sample.
    fn step(&mut self, hz: f32, c: &FxCtx) -> (f32, f32) {
        let a = self.ph;
        let d = hz as f64 / c.rate;
        self.ph = (a + d * Q as f64).fract();
        (a as f32, d as f32)
    }
}

// ------------------------------------------------------------------ phaser
const STAGES: usize = 12;
pub(super) struct PhaserFx {
    z: [[f32; STAGES]; CH],
    last: [f32; CH],
    lfo: Lfo,
    wet: Smooth,
    depth: Smooth,
    fb: Smooth,
    p: [Par; 7],
}
impl PhaserFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(PhaserFx {
            z: [[0.0; STAGES]; CH],
            last: [0.0; CH],
            lfo: Lfo::default(),
            wet: Smooth::new(rate, 0.02),
            depth: Smooth::new(rate, 0.05),
            fb: Smooth::new(rate, 0.02),
            p: [p("rate", 0.5), p("depth", 2.0), p("center", 900.0), p("stages", 6.0), p("feedback", 30.0), p("phase", 90.0), p("mix", 50.0)],
        })
    }
}
impl Fx for PhaserFx {
    fn settle(&self, _: &LiveSet) -> usize {
        9600
    }
    fn reset(&mut self, c: &FxCtx) {
        self.z = [[0.0; STAGES]; CH];
        self.last = [0.0; CH];
        self.lfo.reset(self.p[0].get(c.p), c);
        self.wet.reset();
        self.depth.reset();
        self.fb.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [rate, depth, center, stages, feedback, phase, mix] = &self.p;
        let (ph, dp) = self.lfo.step(rate.get(c.p), c);
        let (d0, d1) = self.depth.step(depth.get(c.p));
        let (f0, f1) = self.fb.step(feedback.frac(c.p).clamp(-0.95, 0.95));
        let n = ((stages.get(c.p) / 2.0).round() as usize * 2).clamp(2, STAGES);
        let off = phase.get(c.p) / 360.0;
        let dry = *b;
        for ch in 0..CH {
            // the sweep moves in octaves around the centre; the coefficient glides through the quantum
            let coef = |i: usize, oct: f32| {
                let t = ph + dp * i as f32 + off * ch as f32;
                let hz = (center.get(c.p) * 2f32.powf(oct * 0.5 * (TAU * t).sin())).clamp(20.0, 0.45 * c.rate as f32);
                let w = (std::f32::consts::PI * hz / c.rate as f32).tan();
                (w - 1.0) / (w + 1.0)
            };
            let (a0, a1) = (coef(0, d0), coef(Q, d1));
            for i in 0..Q {
                let u = i as f32 / Q as f32;
                let a = a0 + (a1 - a0) * u;
                let mut x = b.ch[ch][i] + self.last[ch] * (f0 + (f1 - f0) * u);
                for z in &mut self.z[ch][..n] {
                    let y = a * x + *z;
                    *z = x - a * y;
                    x = y;
                }
                self.last[ch] = x;
                b.ch[ch][i] = x;
            }
            self.z[ch].iter_mut().for_each(crate::dsp::math::flush32);
        }
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
    }
}

// ------------------------------------------------------------------ tremolo
pub(super) struct TremoloFx {
    lfo: Lfo,
    depth: Smooth,
    p: [Par; 4],
}
impl TremoloFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(TremoloFx { lfo: Lfo::default(), depth: Smooth::new(rate, 0.02), p: [p("rate", 5.0), p("depth", 50.0), p("shape", 0.0), p("phase", 0.0)] })
    }
}
/// 1 at the top, 0 at the bottom; the square has flanks of 4 % so that it does not click.
fn wave(shape: &str, t: f32) -> f32 {
    let t = t.rem_euclid(1.0);
    match shape {
        "triangle" => 1.0 - 2.0 * (t - 0.5).abs(),
        "square" => {
            let e = 0.04;
            // high in the first half
            let up = (t / e).min(1.0);
            let down = ((0.5 + e - t) / e).clamp(0.0, 1.0);
            up.min(down)
        }
        _ => 0.5 + 0.5 * (TAU * t).sin(),
    }
}
impl Fx for TremoloFx {
    fn reset(&mut self, c: &FxCtx) {
        self.lfo.reset(self.p[0].get(c.p), c);
        self.depth.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [rate, depth, shape, phase] = &self.p;
        let (ph, dp) = self.lfo.step(rate.get(c.p), c);
        let (d0, d1) = self.depth.step(depth.frac(c.p).clamp(0.0, 1.0));
        let (shape, off) = (shape.choice(c.p), phase.get(c.p) / 360.0);
        for (ch, v) in b.ch.iter_mut().enumerate() {
            for (i, x) in v.iter_mut().enumerate() {
                let d = d0 + (d1 - d0) * i as f32 / Q as f32;
                *x *= 1.0 - d * (1.0 - wave(shape, ph + dp * i as f32 + off * ch as f32));
            }
        }
    }
}

// ------------------------------------------------------------------ vibrato
/// Centre of the moving delay, which is the latency: 1024 frames at 48 kHz (swings of 100 cents down to half a turn per second).
fn centre(rate: f64) -> usize {
    1024 * ((rate / 50000.0).ceil() as usize).next_power_of_two()
}
pub(super) struct VibratoFx {
    line: [DelayLine; CH],
    lfo: Lfo,
    swing: Smooth,
    mid: usize,
    dry: Vec<Block>,
    at: usize,
    wet: Smooth,
    p: [Par; 4],
}
impl VibratoFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let mid = centre(rate);
        Box::new(VibratoFx {
            line: [DelayLine::new(2 * mid + 64), DelayLine::new(2 * mid + 64)],
            lfo: Lfo::default(),
            swing: Smooth::new(rate, 0.05),
            mid,
            dry: vec![Block::ZERO; mid / Q],
            at: 0,
            wet: Smooth::new(rate, 0.02),
            p: [p("rate", 5.0), p("depth", 30.0), p("phase", 0.0), p("mix", 100.0)],
        })
    }
}
impl Fx for VibratoFx {
    fn latency(&self) -> usize {
        self.mid
    }
    fn settle(&self, _: &LiveSet) -> usize {
        2 * self.mid
    }
    fn reset(&mut self, c: &FxCtx) {
        self.line.iter_mut().for_each(DelayLine::clear);
        self.lfo.reset(self.p[0].get(c.p), c);
        self.swing.reset();
        self.dry.fill(Block::ZERO);
        self.at = 0;
        self.wet.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [rate, depth, phase, mix] = &self.p;
        let hz = rate.get(c.p).max(0.05);
        let (ph, dp) = self.lfo.step(hz, c);
        // delay d(t) = mid + A sin: the pitch moves by 2 pi f A / rate
        let ratio = 2f32.powf(depth.get(c.p).abs() / 1200.0) - 1.0;
        let a = (ratio * c.rate as f32 / (TAU * hz)).min(self.mid as f32 - 4.0);
        let (a0, a1) = self.swing.step(a);
        let off = phase.get(c.p) / 360.0;
        let dry = std::mem::replace(&mut self.dry[self.at], *b);
        self.at = (self.at + 1) % self.dry.len();
        for (ch, v) in b.ch.iter_mut().enumerate() {
            for (i, x) in v.iter_mut().enumerate() {
                self.line[ch].push(*x);
                let s = a0 + (a1 - a0) * i as f32 / Q as f32;
                let t = ph + dp * i as f32 + off * ch as f32;
                *x = self.line[ch].read(self.mid as f32 + s * (TAU * t).sin());
            }
        }
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_have_their_lengths() {
        for (n, want) in [("1/1", 4.0), ("1/4", 1.0), ("1/8", 0.5), ("1/8d", 0.75), ("1/4t", 2.0 / 3.0), ("off", 0.0), ("1/0", 0.0)] {
            assert!((beats(n) - want).abs() < 1e-6, "{n}");
        }
        for s in ["sine", "triangle", "square"] {
            for i in 0..1000 {
                let v = wave(s, i as f32 / 1000.0);
                assert!((0.0..=1.0).contains(&v), "{s} {i} {v}");
            }
        }
    }
}
