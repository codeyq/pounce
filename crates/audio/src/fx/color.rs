//! Saturation and distortion, 4x oversampled.
use super::basic::{blend, output};
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, lowpass1};
use crate::dsp::delay::Smooth;
use crate::dsp::math::lin;
use crate::dsp::oversample::{OS, Oversampler};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Soft,
    Tube,
    Tape,
    Hard,
    Foldback,
    Bitcrush,
}
fn shape(s: &str) -> Shape {
    match s {
        "tube" => Shape::Tube,
        "tape" => Shape::Tape,
        "hard" => Shape::Hard,
        "foldback" => Shape::Foldback,
        "bitcrush" => Shape::Bitcrush,
        _ => Shape::Soft,
    }
}
#[inline(always)]
fn curve(s: Shape, x: f32, levels: f32) -> f32 {
    match s {
        Shape::Soft => x.tanh(),
        // even harmonics from a shifted operating point, DC removed afterwards
        Shape::Tube => ((x + 0.35).tanh() - 0.336_375_6) * 1.12,
        Shape::Tape => x / (1.0 + x.abs().powf(1.6)).powf(1.0 / 1.6),
        Shape::Hard => x.clamp(-1.0, 1.0),
        Shape::Foldback => (x * std::f32::consts::FRAC_PI_2).sin(),
        Shape::Bitcrush => (x * levels).round() / levels,
    }
}
pub(super) struct DistortionFx {
    os: [Oversampler; CH],
    dry: Block,
    tone: Biquad,
    hz: f32,
    dc: [f32; CH],
    prev: [f32; CH],
    kind: Option<Shape>,
    drive: Smooth,
    comp: Smooth,
    wet: Smooth,
    out: Smooth,
    p: [Par; 5],
}
impl DistortionFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(DistortionFx {
            os: Default::default(),
            dry: Block::ZERO,
            tone: Biquad::default(),
            hz: 0.0,
            dc: [0.0; CH],
            prev: [0.0; CH],
            kind: None,
            drive: Smooth::new(rate, 0.02),
            comp: Smooth::new(rate, 0.02),
            wet: Smooth::new(rate, 0.02),
            out: Smooth::new(rate, 0.02),
            p: [p("type", 1.0), p("drive", 12.0), p("tone", 8000.0), p("output", 0.0), p("mix", 100.0)],
        })
    }
}
impl Fx for DistortionFx {
    fn latency(&self) -> usize {
        Oversampler::LATENCY
    }
    fn settle(&self, _: &LiveSet) -> usize {
        2048
    }
    fn reset(&mut self, _: &FxCtx) {
        self.os.iter_mut().for_each(Oversampler::reset);
        self.dry = Block::ZERO;
        self.tone.reset();
        self.dc = [0.0; CH];
        self.prev = [0.0; CH];
        self.kind = None;
        self.drive.reset();
        self.comp.reset();
        self.wet.reset();
        self.out.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [kind, drive, tone, out, mix] = &self.p;
        let s = shape(kind.choice(c.p));
        let from = self.kind.replace(s).unwrap_or(s);
        // a bit crusher is driven by losing resolution (10 bits at 0 dB, 2 bits at 48 dB), everything else by gain
        let crush = |k: Shape| k == Shape::Bitcrush;
        let levels = (9.0 - drive.get(c.p) / 6.0).exp2().max(1.0);
        let (d0, d1) = self.drive.step(if crush(s) { 1.0 } else { lin(drive.get(c.p)) });
        // a driven -12 dBFS signal keeps roughly its level
        let k = if crush(s) { 1.0 } else { 0.25 / curve(s, 0.25 * d1, levels).abs().max(1e-4) };
        let (c0, c1) = self.comp.step(k.min(1.0));
        let dry = std::mem::replace(&mut self.dry, *b);
        let n = (Q * OS) as f32;
        let r = 1.0 - 2.0 * std::f32::consts::PI * 5.0 / c.rate as f32;
        for ch in 0..CH {
            self.os[ch].process(&mut b.ch[ch], |v| {
                for (i, x) in v.iter_mut().enumerate() {
                    let t = i as f32 / n;
                    let d = *x * (d0 + (d1 - d0) * t);
                    // a change of type crossfades over the quantum
                    let y = if from == s {
                        curve(s, d, levels)
                    } else {
                        let o = curve(from, d, levels);
                        o + (curve(s, d, levels) - o) * t
                    };
                    *x = y * (c0 + (c1 - c0) * t);
                }
            });
            // 5 Hz DC blocker for the asymmetric curves
            for x in b.ch[ch].iter_mut() {
                let y = *x - self.prev[ch] + r * self.dc[ch];
                self.prev[ch] = *x;
                self.dc[ch] = y;
                *x = y;
            }
            crate::dsp::math::flush32(&mut self.dc[ch]);
        }
        let hz = tone.get(c.p).min(0.45 * c.rate as f32);
        if hz < 19_900.0 {
            let to = if hz == self.hz { self.tone.c } else { lowpass1(c.rate, hz as f64) };
            if self.hz == 0.0 {
                self.tone.c = to;
            }
            self.hz = hz;
            self.tone.process_to(to, b);
        }
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
        output(&mut self.out, b, out.get(c.p));
    }
}
