//! A voice of another kind: a child, a deep voice, a robot, a monster, a cartoon. One effect made of others of this engine (pitch, tremolo, flanger, distortion,
//! filter), with the values that each kind has; its pitch comes first in all of them, so that its latency is the same whatever is chosen.
use super::{Fx, FxCtx, Par, factory};
use crate::dsp::Block;
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet, schemas};

pub const STYLES: [&str; 5] = ["child", "deep", "robot", "monster", "cartoon"];
/// The effects of a kind and their values.
fn parts(style: &str) -> Vec<(&'static str, Vec<(&'static str, f32)>)> {
    match style {
        // higher, with the resonances of a smaller head
        "child" => vec![("pitch_shift", vec![("semitones", 5.0), ("formant", 0.0)]), ("filter", vec![("type", 1.0), ("freq", 140.0)])],
        // lower, as the same person
        "deep" => vec![("pitch_shift", vec![("semitones", -5.0), ("formant", 1.0)]), ("filter", vec![("type", 0.0), ("freq", 9000.0)])],
        // a quick beat of loud and quiet and a metal ring
        "robot" => vec![
            ("pitch_shift", vec![("semitones", 0.0), ("formant", 1.0)]),
            ("tremolo", vec![("rate", 36.0), ("depth", 100.0), ("shape", 0.0)]),
            ("flanger", vec![("rate", 0.05), ("depth", 0.2), ("delay", 4.0), ("feedback", 70.0), ("mix", 50.0)]),
        ],
        "monster" => vec![("pitch_shift", vec![("semitones", -9.0), ("formant", 0.0)]), ("distortion", vec![("type", 0.0), ("drive", 10.0)])],
        _ => vec![("pitch_shift", vec![("semitones", 9.0), ("formant", 0.0)])],
    }
}
pub(super) struct ChangerFx {
    rate: f64,
    style: Par,
    now: &'static str,
    parts: Vec<(Box<dyn Fx>, LiveSet)>,
    /// Of the pitch, the same for every kind.
    latency: usize,
}
fn made(style: &str, rate: f64) -> Vec<(Box<dyn Fx>, LiveSet)> {
    parts(style)
        .into_iter()
        .filter_map(|(kind, values)| {
            let s: &'static ParamSchema = schemas::audio_fx(kind)?;
            let mut p = ParamSet::default();
            schemas::begin(kind, &mut p);
            for (k, v) in values {
                let _ = p.set_f(s, k, v);
            }
            Some((factory(kind)?(rate, s, &p), LiveSet::new(s, &p, rate)))
        })
        .collect()
}
impl ChangerFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let parts = made(STYLES[0], rate);
        let latency = parts.iter().map(|p| p.0.latency()).sum();
        Box::new(ChangerFx { rate, style: Par::new(s, "style", 0.0), now: STYLES[0], parts, latency })
    }
    fn follow(&mut self, c: &FxCtx) -> bool {
        let want = STYLES.iter().find(|x| **x == self.style.choice(c.p)).copied().unwrap_or(STYLES[0]);
        if want == self.now {
            return false;
        }
        self.parts = made(want, self.rate);
        self.now = want;
        true
    }
}
impl Fx for ChangerFx {
    fn latency(&self) -> usize {
        self.latency
    }
    fn settle(&self, _: &LiveSet) -> usize {
        self.parts.iter().map(|(f, p)| f.settle(p)).sum::<usize>() + self.latency
    }
    fn reset(&mut self, c: &FxCtx) {
        self.follow(c);
        for (f, p) in &mut self.parts {
            f.reset(&FxCtx { p, ..*c })
        }
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        if self.follow(c) {
            for (f, p) in &mut self.parts {
                f.reset(&FxCtx { p, ..*c })
            }
        }
        for (f, p) in &mut self.parts {
            f.process(b, &FxCtx { p, ..*c })
        }
    }
}
