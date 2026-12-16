//! Audio effects. Every effect is a `Fx` driven by its parameter schema; parameters are looked up by id once at construction, so schema
//! tables may grow without touching the DSP.
use crate::dsp::{Block, Q};
use crate::live::LiveSet;
use pn_base::{Id, Time};
use pn_model::duck::{self, Ear};
use pn_model::{Effect, ParamSchema, ParamSet, schemas};

pub struct FxCtx<'a> {
    pub p: &'a LiveSet,
    pub rate: f64,
    /// Timeline sample of the first frame at the effect's output.
    pub sample: i64,
    /// The same in the outermost timeline: what moves by itself (modulation) goes by this, and sounds the same inside a compound clip and out of it.
    pub clock: i64,
    /// The same in the time that keyframes count (of a clip its own content, of a track the timeline).
    pub local: i64,
    /// What another track sounds like where the effect is fed, for the second input of a plug-in.
    pub key: Option<&'a Block>,
}
pub trait Fx: Send {
    /// Constant latency in frames, a multiple of the quantum.
    fn latency(&self) -> usize {
        0
    }
    /// Frames of history that influence the output (pre-roll after seeks, ring-out after the input ends).
    fn settle(&self, _p: &LiveSet) -> usize {
        0
    }
    /// Forget everything; parameters are at their values for `c.sample`.
    fn reset(&mut self, c: &FxCtx);
    /// Parameters in `c.p` are the targets for the end of this quantum.
    fn process(&mut self, b: &mut Block, c: &FxCtx);
    /// Gain reduction read-out in dB, for meters.
    fn reduction(&self) -> f32 {
        0.0
    }
    /// Frames by which its parameters have to be known before the output they belong to (a processor that takes its input early).
    fn ahead(&self) -> usize {
        0
    }
    /// The effect of the project that it is (a plug-in has a window of its own).
    fn belongs(&mut self, _effect: Id) {}
    /// It needs more latency than it has (a plug-in that is later than it was): `grow` takes it, and the mixer places what it plays anew.
    fn outgrown(&self) -> bool {
        false
    }
    fn grow(&mut self) {}
    /// Why its output is not what it should be (a plug-in that crashed).
    fn fault(&self) -> Option<&str> {
        None
    }
}
/// Parameter handle resolved by id once; a schema without it falls back to `def`.
#[derive(Clone, Copy, Debug)]
pub struct Par {
    idx: Option<usize>,
    def: f32,
    choices: &'static [&'static str],
}
impl Par {
    pub fn new(s: &'static ParamSchema, id: &str, def: f32) -> Par {
        let idx = s.find(id);
        Par { idx, def, choices: idx.map_or(&[], |i| s.defs[i].choices) }
    }
    #[inline]
    pub fn get(&self, p: &LiveSet) -> f32 {
        self.idx.map_or(self.def, |i| p.f(i))
    }
    pub fn on(&self, p: &LiveSet) -> bool {
        self.get(p) > 0.5
    }
    /// Percent as 0..1 (or -1..1).
    pub fn frac(&self, p: &LiveSet) -> f32 {
        self.get(p) * 0.01
    }
    /// Id of the selected choice ("" when there is none).
    pub fn choice(&self, p: &LiveSet) -> &'static str {
        self.choices.get(self.get(p).round().max(0.0) as usize).copied().unwrap_or("")
    }
}

mod bands;
mod basic;
mod color;
mod convolution;
mod level;
mod matching;
mod modulation;
mod centre;
mod changer;
mod tune;
mod harmony;
mod pitch;
mod repair;
mod restore;
pub mod samples;
mod spectral;
mod time;
pub mod voice;
pub use repair::mend;
pub use tune::KEYS;
pub use spectral::{NoiseProfile, learn_noise_profile};

type Factory = fn(f64, &'static ParamSchema, &ParamSet) -> Box<dyn Fx>;
fn factory(kind: &str) -> Option<Factory> {
    Some(match kind {
        "eq" => basic::EqFx::create,
        "compressor" => basic::CompFx::create,
        "gate" => basic::GateFx::create,
        "limiter" => basic::LimiterFx::create,
        "filter" => basic::FilterFx::create,
        "stereo_tool" => basic::StereoFx::create,
        "de_esser" => repair::DeEsserFx::create,
        "de_hum" => repair::DeHumFx::create,
        "de_click" => repair::DeClickFx::create,
        "noise_reduction" => spectral::NoiseFx::create,
        "reverb" => time::ReverbFx::create,
        "delay" => time::DelayFx::create,
        "chorus" => time::ChorusFx::create,
        "flanger" => time::FlangerFx::create,
        "distortion" => color::DistortionFx::create,
        "pitch_shift" => pitch::PitchFx::create,
        "voice_changer" => changer::ChangerFx::create,
        "pitch_correct" => tune::TuneFx::create,
        "harmony" => harmony::HarmonyFx::create,
        "vocal_remover" => centre::CentreFx::create,
        "leveler" => level::LevelerFx::create,
        "voice_enhance" => level::VoiceEnhanceFx::create,
        "vocal_channel" => level::VocalChannelFx::create,
        "phaser" => modulation::PhaserFx::create,
        "tremolo" => modulation::TremoloFx::create,
        "vibrato" => modulation::VibratoFx::create,
        "voice_isolation" => voice::create,
        "convolution" => convolution::ConvolutionFx::create,
        "de_reverb" => restore::DeReverbFx::create,
        "de_clip" => repair::DeClipFx::create,
        "de_plosive" => restore::DePlosiveFx::create,
        "de_breath" => restore::DeBreathFx::create,
        "multiband" => bands::MultibandFx::create,
        "soft_clip" => bands::SoftClipFx::create,
        "heard_through" => bands::ThroughFx::create,
        "match_eq" => matching::MatchEqFx::create,
        "room_tone" => matching::RoomToneFx::create,
        "sample_repair" => samples::SamplesFx::create,
        k if pn_model::plugins::hosted(k) => crate::au::fx::PluginFx::create,
        _ => return None,
    })
}
/// Effect ids this engine can render.
pub fn supported(kind: &str) -> bool {
    factory(kind).is_some() && schemas::audio_fx(kind).is_some()
}
/// Every effect id implemented by the engine.
pub const KINDS: [&str; 38] = [
    "eq",
    "compressor",
    "gate",
    "limiter",
    "de_esser",
    "reverb",
    "delay",
    "noise_reduction",
    "filter",
    "pitch_shift",
    "voice_changer",
    "pitch_correct",
    "harmony",
    "vocal_remover",
    "chorus",
    "flanger",
    "distortion",
    "de_hum",
    "de_click",
    "leveler",
    "voice_enhance",
    "stereo_tool",
    "vocal_channel",
    "phaser",
    "tremolo",
    "vibrato",
    "voice_isolation",
    "convolution",
    "de_reverb",
    "de_clip",
    "de_plosive",
    "de_breath",
    "multiband",
    "soft_clip",
    "heard_through",
    "match_eq",
    "room_tone",
    "sample_repair",
];
pub fn create(kind: &str, rate: f64, p: &ParamSet) -> Option<(Box<dyn Fx>, &'static ParamSchema)> {
    let s = schemas::audio_fx(kind)?;
    Some((factory(kind)?(rate, s, p), s))
}

struct Slot {
    id: Id,
    kind: &'static str,
    fx: Box<dyn Fx>,
    live: LiveSet,
    /// What the effect was made from besides its parameters.
    made: String,
    /// Latency of the effects after this one.
    after: usize,
    /// The track that it listens to, and that track's next quantum.
    ear: Ear,
    key: Block,
}
/// A learned noise profile, the state of a plug-in, a method: another one needs another processor.
fn made(e: &Effect) -> String {
    match e.kind.as_str() {
        "voice_isolation" => format!("{:?}", voice::method(&e.params)),
        "convolution" => e.params.text("ir").into(),
        "match_eq" => e.params.text("curve").into(),
        "sample_repair" => e.params.text("edits").into(),
        // (the notes of an instrument by their length and sum: the text may be long)
        k if pn_model::plugins::hosted(k) => {
            let n = e.params.text("notes");
            format!("{}{}#{}:{}", if duck::fx_key(e).is_some() { "keyed " } else { "" }, e.params.text("state"), n.len(), n.bytes().fold(0u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)))
        }
        _ => e.params.text("profile").into(),
    }
}
/// Serial insert chain of the enabled effects of a clip, track or master bus.
pub struct FxChain {
    rate: f64,
    slots: Vec<Slot>,
    latency: usize,
    /// Where sample 0 is in the outermost timeline.
    pub origin: i64,
}
fn active(fx: &[Effect]) -> impl Iterator<Item = &Effect> {
    fx.iter().filter(|e| e.enabled && supported(&e.kind))
}
impl FxChain {
    pub fn new(fx: &[Effect], rate: f64) -> FxChain {
        let slots: Vec<Slot> = active(fx)
            .filter_map(|e| {
                let (mut f, s) = create(&e.kind, rate, &e.params)?;
                f.belongs(e.id);
                Some(Slot { id: e.id, kind: s.id, live: LiveSet::new(s, &e.params, rate), fx: f, made: made(e), after: 0, ear: Ear::Own, key: Block::ZERO })
            })
            .collect();
        let mut c = FxChain { rate, slots, latency: 0, origin: 0 };
        c.measure();
        c
    }
    fn measure(&mut self) {
        self.latency = 0;
        for s in self.slots.iter_mut().rev() {
            s.after = self.latency;
            self.latency += s.fx.latency();
        }
    }
    /// An effect needs more latency than it has. Not in the render path: `grow`.
    pub fn outgrown(&self) -> bool {
        self.slots.iter().any(|s| s.fx.outgrown())
    }
    pub fn grow(&mut self) {
        self.slots.iter_mut().for_each(|s| s.fx.grow());
        self.measure()
    }
    /// The same effects for another pair of channels: nobody sees their windows.
    pub fn beside(fx: &[Effect], rate: f64) -> FxChain {
        let fx: Vec<Effect> = fx.iter().map(|e| Effect { id: 0, ..e.clone() }).collect();
        FxChain::new(&fx, rate)
    }
    pub fn empty(rate: f64) -> FxChain {
        FxChain { rate, slots: vec![], latency: 0, origin: 0 }
    }
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
    /// The effects, which are those of `own`, listen to what they name. (A track that would hear itself over others is heard by nobody.)
    pub fn listen(&mut self, s: &pn_model::Sequence, own: Id, fx: &[Effect]) {
        for (x, e) in self.slots.iter_mut().zip(active(fx)) {
            x.ear = match duck::fx_key(e).filter(|of| *of != own) {
                None => Ear::Own,
                Some(of) => s.audio.iter().position(|t| t.id == of).filter(|_| !duck::in_a_circle(s, own, of)).map_or(Ear::Gone(of), Ear::Track),
            };
            x.key = Block::ZERO;
        }
    }
    /// Effects that listen to a track: which one, the place of the track, the frames by which what they are fed is ahead of what comes out of the chain.
    pub fn ears(&self) -> impl Iterator<Item = (usize, usize, usize)> {
        (0..self.slots.len()).filter_map(|i| self.ear(i).map(|(t, ahead)| (i, t, ahead)))
    }
    /// The same of one.
    pub fn ear(&self, at: usize) -> Option<(usize, usize)> {
        let s = &self.slots[at];
        if let Ear::Track(t) = s.ear { Some((t, s.after + s.fx.latency())) } else { None }
    }
    pub fn len(&self) -> usize {
        self.slots.len()
    }
    pub fn listens_to(&self, track: usize) -> bool {
        self.slots.iter().any(|s| s.ear == Ear::Track(track))
    }
    /// What the effect `at` of these hears in the next quantum.
    pub fn give(&mut self, at: usize, key: &Block) {
        self.slots[at].key = *key;
        self.slots[at].key.sanitize()
    }
    /// Nobody is heard in the next quantum.
    pub fn hush(&mut self) {
        self.slots.iter_mut().filter(|s| s.ear != Ear::Own).for_each(|s| s.key = Block::ZERO)
    }
    /// Frames; always a multiple of the quantum.
    pub fn latency(&self) -> usize {
        self.latency
    }
    pub fn settle(&self) -> usize {
        self.slots.iter().map(|s| s.fx.settle(&s.live)).sum()
    }
    /// True when `fx` describes the same processors in the same order (parameters may differ).
    pub fn same_shape(&self, fx: &[Effect]) -> bool {
        let mut n = 0;
        for e in active(fx) {
            if self.slots.get(n).is_none_or(|s| s.kind != e.kind || s.made != made(e)) {
                return false;
            }
            n += 1;
        }
        n == self.slots.len()
    }
    /// In-place parameter update (same shape only).
    pub fn set(&mut self, fx: &[Effect], now: Time) {
        for (s, e) in self.slots.iter_mut().zip(active(fx)) {
            s.id = e.id;
            s.live.set(&e.params, now);
        }
    }
    /// `sample` = timeline sample at the chain output, `base` is subtracted from timeline time to get key time.
    pub fn reset(&mut self, sample: i64, base: Time) {
        for s in &mut self.slots {
            let at = sample + s.after as i64;
            s.live.reset(Time::from_scale(at + s.fx.ahead() as i64, self.rate as i64) - base);
            s.fx.reset(&FxCtx { p: &s.live, rate: self.rate, sample: at, clock: at + self.origin, local: at - base.to_scale(self.rate as i64), key: None });
        }
    }
    pub fn process(&mut self, b: &mut Block, sample: i64, base: Time) {
        let zero = base;
        let base = if zero == Time::ZERO { 0 } else { zero.to_scale(self.rate as i64) };
        for s in &mut self.slots {
            // a sample that is not a number (a broken file, an effect or plug-in before it) is silence to each, so that none keeps it in what it
            // remembers and is silent from then on
            b.sanitize();
            let at = sample + s.after as i64;
            if s.live.moving() {
                s.live.tick(Time::from_scale(at + (s.fx.ahead() + Q) as i64, self.rate as i64) - zero);
            }
            let key = (s.ear != Ear::Own).then_some(&s.key);
            s.fx.process(b, &FxCtx { p: &s.live, rate: self.rate, sample: at, clock: at + self.origin, local: at - base, key });
        }
    }
    /// The first effect that does not do what it should, and why.
    pub fn fault(&self) -> Option<(&'static str, &str)> {
        self.slots.iter().find_map(|s| s.fx.fault().map(|f| (s.kind, f)))
    }
    /// (effect id, gain reduction in dB) of every effect.
    pub fn reductions(&self) -> impl Iterator<Item = (Id, f32)> {
        self.slots.iter().map(|s| (s.id, s.fx.reduction()))
    }
}
