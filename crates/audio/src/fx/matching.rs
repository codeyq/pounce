//! A sound made like another one: a curve of thirds of an octave, and the tone of a room.
use super::basic::{blend, output};
use super::spectral::NoiseProfile;
use super::{Fx, FxCtx, Par};
use crate::analysis::tone::{THIRDS, bell_of, curve_from, gains};
use crate::dsp::biquad::Biquad;
use crate::dsp::delay::Smooth;
use crate::dsp::fft::RealFft;
use crate::dsp::math::{Rng, lin};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};

pub(super) struct MatchEqFx {
    f: Vec<Biquad>,
    which: Vec<usize>,
    gains: [f64; THIRDS],
    rate: f64,
    amount: f32,
    wet: Smooth,
    out: Smooth,
    p: [Par; 3],
}
impl MatchEqFx {
    /// The curve travels as the text parameter `curve` (`analysis::tone::curve_text`).
    pub fn create(rate: f64, s: &'static ParamSchema, v: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let gains = curve_from(v.text("curve")).map_or([0.0; THIRDS], |c| gains(&c, rate));
        let which: Vec<usize> = (0..THIRDS).filter(|i| gains[*i].abs() > 0.02).collect();
        Box::new(MatchEqFx {
            f: vec![Biquad::default(); which.len()],
            which,
            gains,
            rate,
            amount: f32::NAN,
            wet: Smooth::new(rate, 0.02),
            out: Smooth::new(rate, 0.02),
            p: [p("amount", 100.0), p("output", 0.0), p("mix", 100.0)],
        })
    }
}
impl Fx for MatchEqFx {
    fn settle(&self, _: &LiveSet) -> usize {
        9600
    }
    fn reset(&mut self, _: &FxCtx) {
        self.f.iter_mut().for_each(Biquad::reset);
        self.amount = f32::NAN;
        self.wet.reset();
        self.out.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [amount, out, mix] = &self.p;
        let dry = *b;
        let k = amount.frac(c.p);
        if k == self.amount {
            crate::dsp::biquad::cascade(&mut self.f, b);
        } else {
            let fresh = self.amount.is_nan();
            for (f, i) in self.f.iter_mut().zip(&self.which) {
                let to = bell_of(*i, self.rate, self.gains[*i] * k as f64);
                if fresh {
                    f.c = to;
                }
                f.process_to(to, b);
            }
            self.amount = k;
        }
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
        output(&mut self.out, b, out.get(c.p));
    }
}

/// Frames of the tone before it begins again (2.7 s at 48 kHz).
const TURN: usize = 1 << 17;
/// Noise of a profile, under the sound: what is heard in a room when nothing happens.
pub(super) struct RoomToneFx {
    tone: [Vec<f32>; CH],
    gain: Smooth,
    p: [Par; 2],
}
impl RoomToneFx {
    /// The profile travels as the text parameter `profile` (`NoiseProfile::to_text`).
    pub fn create(rate: f64, s: &'static ParamSchema, v: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let turn = TURN * ((rate / 50000.0).ceil() as usize).next_power_of_two();
        let profile = NoiseProfile::from_text(v.text("profile"));
        let mut fft = RealFft::<f32>::new(turn);
        let mut one = |seed: u64| {
            let Some(profile) = &profile else { return vec![] };
            let (mut rng, mut re, mut im, mut x) = (Rng(seed), vec![0.0f32; turn / 2 + 1], vec![0.0f32; turn / 2 + 1], vec![0.0f32; turn]);
            for k in 1..turn / 2 {
                let hz = k as f64 * rate / turn as f64;
                if hz < 15.0 || hz > 0.46 * rate {
                    continue;
                }
                // the profile is of both sides together; a line of size A has the power A² / 2
                let power = 0.5 * 10f64.powf(profile.at(hz) as f64 / 10.0) * rate / turn as f64;
                let size = (2.0 * power).sqrt() * 0.5 * turn as f64;
                let (s, c) = (rng.unit() * std::f64::consts::TAU).sin_cos();
                (re[k], im[k]) = ((size * c) as f32, (size * s) as f32);
            }
            fft.inverse(&re, &im, &mut x);
            x
        };
        Box::new(RoomToneFx { tone: [one(21), one(22)], gain: Smooth::new(rate, 0.02), p: [p("level", 0.0), p("amount", 100.0)] })
    }
}
impl Fx for RoomToneFx {
    fn reset(&mut self, _: &FxCtx) {
        self.gain.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [level, amount] = &self.p;
        let (g0, g1) = self.gain.step(lin(level.get(c.p)) * amount.frac(c.p));
        let n = self.tone[0].len() as i64;
        if n == 0 || g0 == 0.0 && g1 == 0.0 {
            return;
        }
        let at = c.sample.rem_euclid(n) as usize;
        let d = (g1 - g0) / Q as f32;
        for (x, t) in b.ch.iter_mut().zip(&self.tone) {
            for (i, v) in x.iter_mut().enumerate() {
                *v += t[(at + i) % n as usize] * (g0 + d * i as f32);
            }
        }
    }
}
