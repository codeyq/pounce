//! Voice isolation: keeps a voice and takes everything else away. The sound isolation unit of macOS does it when it can be hosted (a trained
//! model, in the helper process); else a spectral method of our own, which is good against steady noise and weaker against music and other
//! voices. Which one runs is said by `method`.
use super::basic::blend;
use super::spectral::{DECAY, DEPTH, DenoiseParams, Denoiser};
use super::{Fx, FxCtx, Par};
use crate::au::fx::PluginFx;
use crate::dsp::biquad::{Biquad, highpass, lowpass};
use crate::dsp::delay::Smooth;
use crate::dsp::math::{db_fast, lin_fast, one_pole};
use crate::dsp::{Block, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};

/// Apple's AUSoundIsolation.
pub const APPLE: &str = "aufx:vois:appl";
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Apple,
    Spectral,
}
/// The method an effect with these parameters uses here.
pub fn method(p: &ParamSet) -> Method {
    let s = pn_model::schemas::audio_fx("voice_isolation");
    let want = s.map_or(0.0, |s| p.float(s, "method", pn_base::Time::ZERO)).round() as u32;
    // playback never waits for a first look at the unit (whoever adds the effect sees to it ahead; else it is looked at beside what plays); a render does
    let known = || {
        crate::au::known(APPLE).or_else(|| {
            if !crate::au::fx::is_realtime() {
                return crate::au::probe(APPLE, false).ok();
            }
            crate::au::look_beside(APPLE);
            None
        })
    };
    let apple = || crate::au::available() && installed() && known().is_some_and(|k| k.problem.is_empty());
    if want != 2 && apple() { Method::Apple } else { Method::Spectral }
}
pub(crate) fn installed() -> bool {
    static I: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *I.get_or_init(|| crate::au::installed().iter().any(|c| c.id == APPLE))
}
pub(super) fn create(rate: f64, s: &'static ParamSchema, v: &ParamSet) -> Box<dyn Fx> {
    match method(v) {
        // all of it wet, as the unit opens; how much is heard is mixed here, with the dry sound in time
        // its model is a frame early against its own dry path at 48 kHz (measured: tests/voice.rs)
        Method::Apple => PluginFx::with(AU_KIND, rate, s, v, "", "amount", if rate == 48000.0 { -1 } else { 0 }, &|_| None),
        Method::Spectral => Box::new(Spectral::new(rate, s)),
    }
}
const AU_KIND: &str = "au:aufx:vois:appl";

/// Wiener filter with a noise estimate that follows quickly, then a gate that closes between words.
struct Spectral {
    rate: f64,
    nr: Denoiser,
    side: [Biquad; 2],
    dry: Vec<Block>,
    at: usize,
    wet: Smooth,
    /// Level of the voice band and its floor (power), gate gain in dB.
    level: f64,
    floor: f64,
    g: f32,
    p: [Par; 2],
}
impl Spectral {
    fn new(rate: f64, s: &'static ParamSchema) -> Spectral {
        let nr = Denoiser::new(rate, None);
        let dry = vec![Block::ZERO; nr.latency() / Q];
        Spectral {
            rate,
            nr,
            side: [Biquad::new(highpass(rate, 200.0, 0.707)), Biquad::new(lowpass(rate, 3500.0, 0.707))],
            dry,
            at: 0,
            wet: Smooth::new(rate, 0.02),
            level: 0.0,
            floor: 0.0,
            g: 0.0,
            p: [Par::new(s, "amount", 100.0), Par::new(s, "room", 0.0)],
        }
    }
}
impl Fx for Spectral {
    fn latency(&self) -> usize {
        self.nr.latency()
    }
    fn settle(&self, _: &LiveSet) -> usize {
        (2.0 * self.rate) as usize
    }
    fn reset(&mut self, c: &FxCtx) {
        self.nr.reset(c.sample);
        self.side.iter_mut().for_each(Biquad::reset);
        self.dry.fill(Block::ZERO);
        self.at = 0;
        self.wet.reset();
        (self.level, self.floor, self.g) = (0.0, 0.0, 0.0);
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [amount, room] = &self.p;
        let dry = std::mem::replace(&mut self.dry[self.at], *b);
        self.at = (self.at + 1) % self.dry.len();
        self.nr.process(b, &DenoiseParams { amount: 30.0, bias: 0.0, smoothing: 0.3, wide: 0.0, learned: false, steady: false, room: room.frac(c.p), decay: DECAY, depth: DEPTH, tail: 0.0 });
        // between words what is left of the noise is turned down
        let mut k = *b;
        self.side.iter_mut().for_each(|f| f.process(&mut k));
        let e = k.energy().iter().sum::<f64>() / Q as f64;
        let qr = self.rate / Q as f64;
        self.level += (e - self.level) * one_pole(if e > self.level { 0.004 } else { 0.06 }, qr);
        let slow = one_pole(if self.level < self.floor || self.floor == 0.0 { 0.05 } else { 6.0 }, qr);
        self.floor += (self.level - self.floor) * slow;
        let over = 0.5 * db_fast((self.level / self.floor.max(1e-12)) as f32).clamp(-60.0, 120.0);
        let want = -(6.0 - 1.5 * over).clamp(0.0, 6.0);
        let step = one_pole(if want > self.g { 0.004 } else { 0.12 }, qr) as f32;
        let g0 = self.g;
        self.g += (want - self.g) * step;
        b.ramp(lin_fast(g0), lin_fast(self.g));
        blend(&mut self.wet, &dry, b, amount.frac(c.p));
    }
    fn reduction(&self) -> f32 {
        self.nr.reduction - self.g
    }
}
