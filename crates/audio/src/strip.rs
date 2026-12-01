//! Channel strip described by `schemas::track_audio`: phase, gate, EQ, compressor (pre fader), limiter, and the fader section
//! (volume, constant-power pan, width, mute, ducking).
use crate::bed::{self, Bed, Matrix};
use crate::dsp::dynamics::{CompParams, Compressor, DuckParams, Ducker, Gate, GateParams, linked};
use crate::dsp::eq::{Band, BandKind, Eq};
use crate::dsp::math::fader;
use crate::dsp::{Block, Q};
use crate::live::LiveSet;
use pn_base::Time;
use pn_model::duck::{self, Ear};
use pn_model::{BedChannels, ChannelFormat, ParamSet, schemas, schemas::ta};

/// Constant-power (-3 dB) pan normalized to unity at the centre: gains for pan in -100..100.
pub fn pan_gains(pan: f32) -> [f32; 2] {
    if pan == 0.0 {
        return [1.0, 1.0];
    }
    let th = (pan.clamp(-100.0, 100.0) as f64 / 100.0 + 1.0) * std::f64::consts::FRAC_PI_4;
    let k = std::f64::consts::SQRT_2;
    [(k * th.cos()).max(0.0) as f32, (k * th.sin()).max(0.0) as f32]
}
pub fn eq_bands(p: &LiveSet) -> [Band; 6] {
    std::array::from_fn(|i| {
        let o = ta::EQ1_TYPE + 4 * i;
        Band { kind: BandKind::from_index(p.i(o)), freq: p.f(o + 1), gain: p.f(o + 2), q: p.f(o + 3) }
    })
}
/// Bands of a static parameter set (UI response curves).
pub fn eq_bands_at(p: &ParamSet, t: Time) -> ([Band; 6], bool) {
    let s = schemas::track_audio();
    let b = std::array::from_fn(|i| {
        let o = ta::EQ1_TYPE + 4 * i;
        Band { kind: BandKind::from_index(p.i(s, o, t)), freq: p.f(s, o + 1, t), gain: p.f(s, o + 2, t), q: p.f(s, o + 3, t) }
    });
    (b, p.b(s, ta::EQ_ON, t))
}
fn comp_params(p: &LiveSet) -> CompParams {
    CompParams {
        threshold: p.f(ta::COMP_THRESHOLD),
        ratio: p.f(ta::COMP_RATIO),
        knee: p.f(ta::COMP_KNEE),
        attack: p.f(ta::COMP_ATTACK),
        release: p.f(ta::COMP_RELEASE),
        makeup: p.f(ta::COMP_MAKEUP),
        mix: p.f(ta::COMP_MIX) * 0.01,
    }
}
fn gate_params(p: &LiveSet) -> GateParams {
    GateParams {
        threshold: p.f(ta::GATE_THRESHOLD),
        range: p.f(ta::GATE_RANGE),
        attack: p.f(ta::GATE_ATTACK),
        hold: p.f(ta::GATE_HOLD),
        release: p.f(ta::GATE_RELEASE),
        hysteresis: 4.0,
    }
}

/// Phase, gate, EQ, compressor.
pub struct Strip {
    rate: f64,
    pub live: LiveSet,
    eq: Eq<6>,
    gate: Gate,
    comp: Compressor,
    phase: f32,
    bands: [Band; 6],
    pub gate_gr: f32,
    pub comp_gr: f32,
    /// What the gate and the compressor listen to.
    pub ears: [Ear; 2],
}
/// Levels of another track, frame by frame, at the same place of the timeline.
pub type Key<'a> = Option<&'a [f32; Q]>;
impl Strip {
    pub fn new(p: &ParamSet, rate: f64) -> Strip {
        let live = LiveSet::new(schemas::track_audio(), p, rate);
        let bands = eq_bands(&live);
        Strip {
            rate,
            live,
            eq: Eq::new(rate),
            gate: Gate::new(rate),
            comp: Compressor::new(rate),
            phase: 1.0,
            bands,
            gate_gr: 0.0,
            comp_gr: 0.0,
            ears: [Ear::Own; 2],
        }
    }
    /// What it listens to is named in `p`, the parameters of `own`.
    pub fn listen(&mut self, s: &pn_model::Sequence, own: pn_base::Id, p: &ParamSet) {
        self.ears = [duck::GATE_KEY, duck::COMP_KEY].map(|k| duck::ear(s, own, p, k));
    }
    /// What drives the gate and the compressor instead of the sound itself, while they work.
    pub fn keyed(&self) -> [Option<Ear>; 2] {
        let p = &self.live;
        let works = [p.on(ta::GATE_ON) || self.gate_gr > 0.0, p.on(ta::COMP_ON) || self.comp.engaged()];
        std::array::from_fn(|i| Some(self.ears[i]).filter(|e| works[i] && *e != Ear::Own))
    }
    /// Places of the tracks it listens to at the moment.
    pub fn listens_to(&self, track: usize) -> bool {
        self.keyed().contains(&Some(Ear::Track(track)))
    }
    pub fn reset(&mut self, sample: i64) {
        self.live.reset(Time::from_scale(sample, self.rate as i64));
        self.bands = eq_bands(&self.live);
        self.eq.reset(&self.bands, self.live.on(ta::EQ_ON));
        self.gate.reset(&gate_params(&self.live), self.live.on(ta::GATE_ON));
        self.comp.reset(self.live.on(ta::COMP_ON));
        self.phase = if self.live.on(ta::PHASE) { -1.0 } else { 1.0 };
        self.gate_gr = 0.0;
        self.comp_gr = 0.0;
    }
    /// `sample` is the timeline sample of the block's first frame.
    pub fn process(&mut self, b: &mut Block, sample: i64) {
        self.process_keyed(b, sample, [None; 2])
    }
    /// With the levels that the gate and the compressor listen to instead of the block itself.
    pub fn process_keyed(&mut self, b: &mut Block, sample: i64, keys: [Key; 2]) {
        self.begin(b, sample);
        if self.gates() {
            let own = linked(b);
            self.gate(b, keys[0].unwrap_or(&own));
        }
        self.equalise(b);
        if self.compresses() {
            let own = linked(b);
            self.compress(b, keys[1].unwrap_or(&own));
        } else {
            self.comp_gr = 0.0;
        }
    }
    /// The same stage by stage, for strips that work as one on several pairs of channels: the values of this quantum, and the phase.
    pub fn begin(&mut self, b: &mut Block, sample: i64) {
        if self.live.moving() && self.live.tick(Time::from_scale(sample + Q as i64, self.rate as i64)) {
            self.bands = eq_bands(&self.live);
        }
        let p = &self.live;
        let ph = if p.on(ta::PHASE) { -1.0 } else { 1.0 };
        // a polarity flip passes through silence in about 10 ms
        let ph = self.phase + (ph - self.phase).clamp(-0.25, 0.25);
        b.ramp(self.phase, ph);
        self.phase = ph;
    }
    pub fn gates(&self) -> bool {
        self.live.on(ta::GATE_ON) || self.gate_gr > 0.0
    }
    pub fn gate(&mut self, b: &mut Block, key: &[f32; Q]) {
        let p = &self.live;
        self.gate_gr = self.gate.process(b, key, &gate_params(p), p.on(ta::GATE_ON));
    }
    pub fn equalise(&mut self, b: &mut Block) {
        self.eq.process(&self.bands, self.live.on(ta::EQ_ON), b);
    }
    pub fn compresses(&self) -> bool {
        self.live.on(ta::COMP_ON) || self.comp.engaged()
    }
    pub fn compress(&mut self, b: &mut Block, key: &[f32; Q]) {
        let p = &self.live;
        self.comp_gr = self.comp.process(b, key, &comp_params(p), p.on(ta::COMP_ON));
    }
    /// Frames after which the past no longer matters (about -60 dB).
    pub fn settle(&self) -> usize {
        let p = &self.live;
        let mut s = 0.03f32;
        if p.on(ta::EQ_ON) {
            let f = self.bands.iter().filter(|b| b.kind != BandKind::Off).map(|b| b.freq / b.q.max(0.5)).fold(1e9, f32::min);
            s = s.max(2.5 / f.max(8.0));
        }
        if p.on(ta::COMP_ON) {
            s = s.max(4.5e-3 * (p.f(ta::COMP_RELEASE) + p.f(ta::COMP_ATTACK)));
        }
        if p.on(ta::GATE_ON) {
            s = s.max(1e-3 * (p.f(ta::GATE_HOLD) + 2.0 * p.f(ta::GATE_RELEASE)));
        }
        (s as f64 * self.rate) as usize
    }
}

/// Fader section at the end of a strip.
pub struct Post {
    rate: f64,
    pub live: LiveSet,
    duck: Ducker,
    /// The place of the track that it ducks under; none: nothing is heard there.
    pub key_of: Option<usize>,
    /// 2x2 matrix [ll, lr, rl, rr] at the end of the last quantum.
    m: [f32; 4],
    fresh: bool,
    /// Smoothed mute/solo gain.
    pub audible: f32,
    pub duck_gr: f32,
    /// Gains of ducking and mute at both ends of the last quantum.
    ramp: [f32; 4],
    /// What goes into a bed at the end of the last quantum; none: nothing went yet.
    into: Option<Box<Matrix>>,
    into_fresh: bool,
    /// Where it goes in a bed.
    pub route: BedChannels,
    /// A pair of a main output without sides (centre and LFE): pan and width have no meaning there.
    pub plain: bool,
}
/// Quanta of a mute/solo fade (about 7 ms at 48 kHz).
const MUTE_STEP: f32 = 0.2;
impl Post {
    pub fn new(p: &ParamSet, rate: f64) -> Post {
        Post {
            rate,
            live: LiveSet::new(schemas::track_audio(), p, rate),
            duck: Ducker::new(rate),
            key_of: None,
            m: [1.0, 0.0, 0.0, 1.0],
            fresh: true,
            audible: 1.0,
            duck_gr: 0.0,
            ramp: [1.0; 4],
            into: None,
            into_fresh: true,
            route: BedChannels::Panned,
            plain: false,
        }
    }
    /// Makes room for what goes into a bed (it stays when the main output is stereo again: the old one still fades out). Not in the render path.
    pub fn in_bed(&mut self, beds: bool) {
        if beds && self.into.is_none() {
            self.into = Some(Box::new(bed::NOTHING));
            self.into_fresh = true;
        }
    }
    pub fn reset(&mut self, sample: i64, audible: bool) {
        self.live.reset(Time::from_scale(sample, self.rate as i64));
        self.duck.reset();
        self.fresh = true;
        self.into_fresh = true;
        self.audible = (audible && !self.live.on(ta::MUTE)) as u8 as f32;
        self.duck_gr = 0.0;
    }
    fn matrix(&self) -> [f32; 4] {
        let p = &self.live;
        let v = fader(p.f(ta::VOLUME));
        if self.plain {
            return [v, 0.0, 0.0, v];
        }
        let [gl, gr] = pan_gains(p.f(ta::PAN));
        let w = (p.f(ta::WIDTH) * 0.01).clamp(0.0, 2.0);
        let (a, b) = (0.5 * (1.0 + w), 0.5 * (1.0 - w));
        [v * gl * a, v * gl * b, v * gr * b, v * gr * a]
    }
    /// Fader gain (without pan) for side-chain keys: a source that only a solo elsewhere silences still ducks.
    pub fn fader(&self) -> f32 {
        fader(self.live.f(ta::VOLUME))
    }
    pub fn duck_source(&self) -> Option<usize> {
        self.key_of.filter(|_| self.live.on(ta::DUCK_ON) || !self.duck.idle())
    }
    /// `key` = peak of the side-chain source (looking ahead), `audible` = not muted / soloed away.
    pub fn process(&mut self, b: &mut Block, sample: i64, key: f32, audible: bool) {
        if self.fresh {
            self.m = self.matrix();
            self.fresh = false;
        }
        if self.live.moving() {
            self.live.tick(Time::from_scale(sample + Q as i64, self.rate as i64));
        }
        let p = &self.live;
        let d = DuckParams {
            amount: p.f(ta::DUCK_AMOUNT),
            threshold: p.f(ta::DUCK_THRESHOLD),
            attack: p.f(ta::DUCK_ATTACK),
            release: p.f(ta::DUCK_RELEASE),
        };
        let (d0, d1) = if p.on(ta::DUCK_ON) || !self.duck.idle() { self.duck.step(key, &d, p.on(ta::DUCK_ON)) } else { (1.0, 1.0) };
        self.duck_gr = self.duck.reduction();
        let a0 = self.audible;
        let audible = audible && !self.live.on(ta::MUTE);
        let a1 = if audible { (a0 + MUTE_STEP).min(1.0) } else { (a0 - MUTE_STEP).max(0.0) };
        self.audible = a1;
        let to = self.matrix();
        let from: [f32; 4] = std::array::from_fn(|i| self.m[i] * d0 * a0);
        let end: [f32; 4] = std::array::from_fn(|i| to[i] * d1 * a1);
        self.m = to;
        self.ramp = [d0, a0, d1, a1];
        apply_matrix(b, &from, &end);
    }
    fn bed_matrix(&self, f: ChannelFormat) -> Matrix {
        let p = &self.live;
        bed::routed(
            f,
            self.route,
            &bed::Place {
                volume: fader(p.f(ta::VOLUME)),
                pan: p.f(ta::PAN),
                width: p.f(ta::WIDTH) * 0.01,
                depth: p.f(ta::PAN_DEPTH),
                divergence: p.f(ta::DIVERGENCE) * 0.01,
                lfe: bed::lfe(p.f(ta::LFE)),
            },
        )
    }
    /// The quantum that `process` has just done, as it goes into a bed: `pre` is what it was in front of the fader. Tells which pairs got something.
    pub fn place(&mut self, pre: &Block, f: ChannelFormat, out: &mut Bed) -> u8 {
        let to = self.bed_matrix(f);
        let [d0, a0, d1, a1] = self.ramp;
        let Some(m) = &mut self.into else { return 0 };
        if std::mem::take(&mut self.into_fresh) {
            **m = to;
        }
        let mut pairs = 0;
        for k in 0..f.pairs() {
            let (from, end) = (bed::of_pair(m, k), bed::of_pair(&to, k));
            if from == [0.0; 4] && end == [0.0; 4] {
                continue;
            }
            out[k] = *pre;
            apply_matrix(&mut out[k], &from.map(|x| x * d0 * a0), &end.map(|x| x * d1 * a1));
            pairs |= 1 << k;
        }
        **m = to;
        pairs
    }
}
/// Stereo 2x2 matrix moving linearly over the quantum.
pub fn apply_matrix(b: &mut Block, from: &[f32; 4], to: &[f32; 4]) {
    if from == to {
        if *from == [1.0, 0.0, 0.0, 1.0] {
            return;
        }
        let [l, r] = &mut b.ch;
        if from[1] == 0.0 && from[2] == 0.0 {
            for (l, r) in l.iter_mut().zip(r.iter_mut()) {
                *l *= from[0];
                *r *= from[3];
            }
        } else {
            for (l, r) in l.iter_mut().zip(r.iter_mut()) {
                (*l, *r) = (from[0] * *l + from[1] * *r, from[2] * *l + from[3] * *r);
            }
        }
        return;
    }
    let d: [f32; 4] = std::array::from_fn(|i| (to[i] - from[i]) / Q as f32);
    let [l, r] = &mut b.ch;
    for (i, (l, r)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
        let t = i as f32;
        let m: [f32; 4] = std::array::from_fn(|k| d[k].mul_add(t, from[k]));
        (*l, *r) = (m[0] * *l + m[1] * *r, m[2] * *l + m[3] * *r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pan_is_constant_power_with_unity_centre() {
        assert_eq!(pan_gains(0.0), [1.0, 1.0]);
        for p in -100..=100 {
            let [l, r] = pan_gains(p as f32);
            assert!((l * l + r * r - 2.0).abs() < 1e-5);
        }
        let [l, r] = pan_gains(-100.0);
        assert!((l - 2f32.sqrt()).abs() < 1e-6 && r.abs() < 1e-6);
        // centre is 3 dB below hard pan
        assert!((20.0 * (1.0 / l).log10() + 3.01).abs() < 0.01);
    }
    #[test]
    fn width_and_fader() {
        let s = schemas::track_audio();
        let mut p = ParamSet::default();
        p.set_f(s, "width", 0.0).unwrap();
        p.set_f(s, "volume", -6.0).unwrap();
        let mut post = Post::new(&p, 48000.0);
        post.reset(0, true);
        let mut b = Block::ZERO;
        b.ch[0] = [1.0; Q];
        b.ch[1] = [0.5; Q];
        post.process(&mut b, 0, 0.0, true);
        let want = 0.75 * crate::dsp::math::lin(-6.0);
        assert!(b.ch.iter().flatten().all(|x| (x - want).abs() < 1e-6));
        // silence at the bottom of the fader
        p.set_f(s, "volume", -100.0).unwrap();
        let mut post = Post::new(&p, 48000.0);
        post.reset(0, true);
        post.process(&mut b, 0, 0.0, true);
        assert!(b.is_zero());
    }
    /// What begins to play where the mute is on is silent from the first sample: there is nothing to fade from.
    #[test]
    fn begins_silent_where_the_mute_is_on() {
        let s = schemas::track_audio();
        let key = |t: f64, v: f32| pn_model::Keyframe::new(Time::from_secs(t), v).with(pn_model::Interp::Hold);
        let mut p = ParamSet::default();
        p.set_keys(s, "mute", vec![key(0.0, 0.0), key(1.0, 1.0)]).unwrap();
        let first = |at: i64| {
            let mut post = Post::new(&p, 48000.0);
            post.reset(at, true);
            let mut b = Block::ZERO;
            b.ch = [[1.0; Q]; 2];
            post.process(&mut b, at, 0.0, true);
            b
        };
        assert!(first(72000).is_zero());
        assert!(!first(0).is_zero());
    }
}
