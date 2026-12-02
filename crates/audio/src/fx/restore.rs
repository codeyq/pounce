//! Reverberation and plosives taken out of speech, and what all of these effects have: hearing what is taken away.
use super::spectral::{DenoiseParams, Denoiser};
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, lowpass};
use crate::dsp::delay::Smooth;
use crate::dsp::fft::Fft;
use crate::dsp::math::{hann, lin, one_pole};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};

/// What was taken away instead of what is left, while somebody listens to it.
pub(super) fn removed(heard: &mut Smooth, dry: &Block, b: &mut Block, listen: bool) {
    let (l0, l1) = heard.step(listen as u8 as f32);
    if l0 > 0.0 || l1 > 0.0 {
        let mut rest = *dry;
        for ch in 0..CH {
            for (r, w) in rest.ch[ch].iter_mut().zip(&b.ch[ch]) {
                *r -= w;
            }
        }
        b.crossfade(&rest, l0, l1);
    }
}

// ------------------------------------------------------------------ de-reverb
/// Power of the reverberation against the direct sound that all of the amount takes it for. (Less than a room has: what is taken for noise is turned down by more than
/// its own level where there is nothing else.)
const TAIL: f32 = 0.12;
/// Late reverberation: what a room of this decay still says of what was, is taken out of every part of the spectrum.
pub(super) struct DeReverbFx {
    d: Denoiser,
    dry: Vec<Block>,
    pos: usize,
    heard: Smooth,
    p: [Par; 4],
}
impl DeReverbFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let d = Denoiser::new(rate, None);
        Box::new(DeReverbFx { dry: vec![Block::ZERO; d.latency() / Q], d, pos: 0, heard: Smooth::new(rate, 0.02), p: [p("amount", 70.0), p("decay", 0.6), p("depth", 24.0), p("listen", 0.0)] })
    }
}
impl Fx for DeReverbFx {
    fn latency(&self) -> usize {
        self.d.latency()
    }
    fn settle(&self, _: &LiveSet) -> usize {
        96000
    }
    fn reset(&mut self, c: &FxCtx) {
        self.d.reset(c.sample);
        self.dry.fill(Block::ZERO);
        self.pos = 0;
        self.heard.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [amount, decay, depth, listen] = &self.p;
        let dry = std::mem::replace(&mut self.dry[self.pos], *b);
        self.pos = (self.pos + 1) % self.dry.len();
        self.d.process(
            b,
            &DenoiseParams { amount: 0.0, bias: 0.0, smoothing: 0.4, wide: 0.0, learned: false, steady: false, room: amount.frac(c.p), decay: decay.get(c.p), depth: depth.get(c.p), tail: TAIL },
        );
        removed(&mut self.heard, &dry, b, listen.on(c.p));
    }
    fn reduction(&self) -> f32 {
        self.d.reduction
    }
}

// ------------------------------------------------------------------ de-plosive
/// Lines of the spectrum that can be turned down: up to 700 Hz.
const LINES: usize = 32;
/// What one of them has against the voice before anybody spoke.
const SHARE: f32 = 0.003;
/// Bursts of air on the microphone: for a moment there is far more below the voice than in it. They are brought down to what the voice is.
pub(super) struct DePlosiveFx {
    n: usize,
    hop: usize,
    rate: f64,
    fft: Fft<f32>,
    win: Vec<f32>,
    x: [Vec<f32>; CH],
    ola: [Vec<f32>; CH],
    out: [Vec<f32>; CH],
    dry: Vec<Block>,
    pos: usize,
    fill: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    /// What is usually below the voice, all of it and in every line, what every line has against the voice while somebody speaks, and its gain of the last frame.
    usual: f32,
    calm: [f32; LINES],
    share: [f32; LINES],
    g: [f32; LINES],
    inside: bool,
    frames: u32,
    heard: Smooth,
    reduction: f32,
    p: [Par; 4],
}
impl DePlosiveFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let n = 2048 * ((rate / 50000.0).ceil() as usize).next_power_of_two();
        Box::new(DePlosiveFx {
            n,
            hop: n / 8,
            rate,
            fft: Fft::new(n),
            win: (0..n).map(|i| hann(i, n).sqrt() as f32).collect(),
            x: [vec![0.0; n], vec![0.0; n]],
            ola: [vec![0.0; n], vec![0.0; n]],
            out: [vec![0.0; n / 8], vec![0.0; n / 8]],
            dry: vec![Block::ZERO; n / Q],
            pos: 0,
            fill: 0,
            re: vec![0.0; n],
            im: vec![0.0; n],
            usual: 0.0,
            calm: [0.0; LINES],
            share: [SHARE; LINES],
            g: [1.0; LINES],
            inside: false,
            frames: 0,
            heard: Smooth::new(rate, 0.02),
            reduction: 0.0,
            p: [p("amount", 30.0), p("sensitivity", 50.0), p("freq", 150.0), p("listen", 0.0)],
        })
    }
    fn frame(&mut self, amount: f32, sensitivity: f32, freq: f64) {
        let (n, half) = (self.n, self.n / 2);
        for i in 0..n {
            self.re[i] = self.x[0][i] * self.win[i];
            self.im[i] = self.x[1][i] * self.win[i];
        }
        self.fft.forward(&mut self.re, &mut self.im);
        self.frames += 1;
        let bin = self.rate / n as f64;
        let at = |hz: f64| ((hz / bin).round() as usize).clamp(1, half - 1);
        let power = |a: usize, b: usize, re: &[f32], im: &[f32]| -> f32 { (a..b).map(|k| re[k] * re[k] + im[k] * im[k] + re[n - k] * re[n - k] + im[n - k] * im[n - k]).sum() };
        // below the voice, and the voice: a vowel has several times as much there as at its fundamental
        let (low, voice) = (power(1, at(0.8 * freq), &self.re, &self.im), power(at(1.4 * freq), at(1500.0), &self.re, &self.im));
        // what is usual goes up slowly and down quickly: a burst is not usual
        let per = self.hop as f64 / self.rate;
        let k = |tau: f64| 1.0 - (-per / tau).exp() as f32;
        let follow = |v: &mut f32, x: f32, up: f32, down: f32, frames: u32| {
            *v = if frames <= 8 { if frames == 1 { x } else { v.min(x) } } else { *v + (x - *v) * if x > *v { up } else { down } }
        };
        let (up, down, learn) = (k(1.5), k(0.2), k(0.6));
        if self.frames <= 8 {
            follow(&mut self.usual, low, up, down, self.frames);
        }
        // 0 to 100 %: from twelve decibels above the voice to three below it
        let over = 10f32.powf((12.0 - 0.15 * sensitivity) / 10.0);
        // a burst has begun, and goes on until there is no more than the voice and the room account for
        let expected = self.share[1..at(0.8 * freq).min(LINES)].iter().sum::<f32>() * voice + self.usual;
        let begins = low > (over * voice).max(4.0 * self.usual) && low > 1e-6;
        self.inside = self.frames > 8 && (begins || self.inside && low > 1.2 * expected);
        let burst = self.inside;
        if !burst && self.frames > 8 {
            follow(&mut self.usual, low, up, down, self.frames);
        }
        let (a, b) = (at(freq) as f32, at(1.6 * freq).max(at(freq) + 1) as f32);
        let least = 10f32.powf(-amount / 20.0);
        let mut most = 1.0f32;
        for i in 1..LINES.min(half) {
            let p = self.re[i] * self.re[i] + self.im[i] * self.im[i] + self.re[n - i] * self.re[n - i] + self.im[n - i] * self.im[n - i];
            if !burst && voice > 1e-3 {
                self.share[i] += ((p / voice).min(1.0) - self.share[i]) * learn;
            }
            // what there would be without it
            let want = if burst { ((self.share[i] * voice + 0.5 * self.calm[i]) / p.max(1e-12)).min(1.0).sqrt().max(least) } else { 1.0 };
            if !burst {
                follow(&mut self.calm[i], p, up, down, self.frames);
            }
            // it goes at once and comes back over a few frames
            let g = &mut self.g[i];
            *g = if want < *g { want } else { *g + (want - *g) * 0.5 };
            let t = ((i as f32 - a) / (b - a)).clamp(0.0, 1.0);
            let t = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
            let g = *g + (1.0 - *g) * t;
            if g < 0.999 {
                most = most.min(g);
                self.re[i] *= g;
                self.im[i] *= g;
                self.re[n - i] *= g;
                self.im[n - i] *= g;
            }
        }
        // (nothing of a voice is at the bottom)
        if burst {
            self.re[0] *= least;
            self.im[0] *= least;
        }
        self.reduction = -20.0 * most.max(1e-3).log10();
        self.fft.inverse(&mut self.re, &mut self.im);
        // square-root Hann twice, eight times over: four
        let s = 1.0 / (4.0 * n as f32);
        for i in 0..n {
            let w = self.win[i] * s;
            self.ola[0][i] += self.re[i] * w;
            self.ola[1][i] += self.im[i] * w;
        }
    }
}
impl Fx for DePlosiveFx {
    fn latency(&self) -> usize {
        self.n
    }
    fn settle(&self, _: &LiveSet) -> usize {
        96000
    }
    fn reset(&mut self, c: &FxCtx) {
        for v in self.x.iter_mut().chain(&mut self.ola).chain(&mut self.out) {
            v.fill(0.0);
        }
        self.dry.fill(Block::ZERO);
        self.pos = 0;
        self.fill = (c.sample + self.n as i64).rem_euclid(self.hop as i64) as usize;
        (self.usual, self.calm, self.share, self.g, self.frames, self.reduction) = (0.0, [0.0; LINES], [SHARE; LINES], [1.0; LINES], 0, 0.0);
        self.inside = false;
        self.heard.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [amount, sensitivity, freq, listen] = self.p.each_ref().map(|p| p.get(c.p));
        let (n, hop, at) = (self.n, self.hop, self.fill);
        let dry = std::mem::replace(&mut self.dry[self.pos], *b);
        self.pos = (self.pos + 1) % self.dry.len();
        for ch in 0..CH {
            for i in 0..Q {
                self.x[ch][n - hop + at + i] = std::mem::replace(&mut b.ch[ch][i], self.out[ch][at + i]);
            }
        }
        self.fill += Q;
        if self.fill >= hop {
            self.fill = 0;
            self.frame(amount, sensitivity, freq as f64);
            for ch in 0..CH {
                self.x[ch].copy_within(hop.., 0);
                self.out[ch].copy_from_slice(&self.ola[ch][..hop]);
                self.ola[ch].copy_within(hop.., 0);
                self.ola[ch][n - hop..].fill(0.0);
            }
        }
        removed(&mut self.heard, &dry, b, listen > 0.5);
    }
    fn reduction(&self) -> f32 {
        self.reduction
    }
}

// ------------------------------------------------------------------ breaths
/// Breaths are air: hardly anything below the first formants, without a pitch, quieter than the vowels around them, longer than the consonants that are air too.
pub(super) struct DeBreathFx {
    rate: f64,
    deep: Biquad,
    /// Power of every quantum of the last 20 ms: all of it, what is below 350 Hz.
    ring: [[f64; 2]; AIR_Q],
    at: usize,
    /// The last 43 ms at 6 kHz, for the pitch; whether there was one.
    soft: [Biquad; 2],
    slow: [f32; PITCH],
    turn: u32,
    pitched: bool,
    /// Level of vowels (power), how many quanta there was air, which of those that wait in `delay` are of a breath, how far it is down (0 to 1).
    voice: f64,
    air: usize,
    breath: Vec<bool>,
    down: f32,
    delay: Vec<Block>,
    pos: usize,
    heard: Smooth,
    g: f32,
    p: [Par; 3],
}
const AIR_Q: usize = 15;
const PITCH: usize = 256;
/// How alike a sound has to be to itself a period later.
const ALIKE: f32 = 0.45;
/// Share of the power that may be below 350 Hz, dB below the vowels, seconds that it lasts.
const AIR: f64 = 0.12;
const AIR_DB: f64 = 8.0;
const AIR_SECS: f64 = 0.09;
/// Seconds that it sees ahead, in which it goes, and comes back.
const AHEAD: f64 = 0.125;
const GOES: f64 = 0.03;
const COMES: f64 = 0.03;
impl DeBreathFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(DeBreathFx {
            rate,
            deep: Biquad::new(lowpass(rate, 350.0, 0.707)),
            ring: [[0.0; 2]; AIR_Q],
            at: 0,
            soft: [Biquad::new(lowpass(rate, 1200.0, 0.541)), Biquad::new(lowpass(rate, 1200.0, 1.307))],
            slow: [0.0; PITCH],
            turn: 0,
            pitched: false,
            voice: 0.0,
            air: 0,
            breath: vec![false; ((AHEAD * rate) as usize).div_ceil(Q)],
            down: 0.0,
            delay: vec![Block::ZERO; ((AHEAD * rate) as usize).div_ceil(Q)],
            pos: 0,
            heard: Smooth::new(rate, 0.02),
            g: 0.0,
            p: [p("amount", 24.0), p("floor", -60.0), p("listen", 0.0)],
        })
    }
}
impl DeBreathFx {
    /// Is there a pitch between 70 and 400 Hz in the last 43 ms?
    fn pitch(&mut self, b: &Block) {
        let mut m = *b;
        crate::dsp::biquad::cascade(&mut self.soft, &mut m);
        // every eighth frame, or every sixteenth or thirty-second of the higher rates
        let n = 8 / ((self.rate / 50000.0).ceil() as usize).next_power_of_two().min(4);
        let d = Q / n;
        let per = self.rate / d as f64;
        self.slow.copy_within(n.., 0);
        for (i, x) in self.slow[PITCH - n..].iter_mut().enumerate() {
            *x = m.ch[0][i * d] + m.ch[1][i * d];
        }
        self.turn += 1;
        if self.turn % 4 != 0 {
            return;
        }
        let w = PITCH - 88;
        let x = &self.slow[88..];
        let e0 = crate::dsp::block::dot(x, x);
        let (lo, hi) = ((per / 400.0) as usize, ((per / 70.0) as usize).min(88));
        let mut best = 0.0f32;
        for lag in lo..hi {
            let y = &self.slow[88 - lag..88 - lag + w];
            let e = e0 * crate::dsp::block::dot(y, y);
            if e > 1e-16 {
                best = best.max(crate::dsp::block::dot(x, y) / e.sqrt());
            }
        }
        self.pitched = best > ALIKE;
    }
}
impl Fx for DeBreathFx {
    fn latency(&self) -> usize {
        self.delay.len() * Q
    }
    fn settle(&self, _: &LiveSet) -> usize {
        48000 * 2
    }
    fn reset(&mut self, _: &FxCtx) {
        self.deep.reset();
        self.soft.iter_mut().for_each(Biquad::reset);
        (self.slow, self.turn, self.pitched) = ([0.0; PITCH], 0, false);
        self.ring = [[0.0; 2]; AIR_Q];
        (self.at, self.voice, self.air, self.down) = (0, 0.0, 0, 0.0);
        self.breath.fill(false);
        self.delay.fill(Block::ZERO);
        self.pos = 0;
        self.heard.reset();
        self.g = 0.0;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [amount, floor, listen] = self.p.each_ref().map(|p| p.get(c.p));
        let floor = floor as f64;
        let qr = self.rate / Q as f64;
        let mut low = *b;
        self.deep.process(&mut low);
        let of = |b: &Block| b.energy().iter().sum::<f64>() / Q as f64;
        self.ring[self.at] = [of(b), of(&low)];
        self.at = (self.at + 1) % AIR_Q;
        let [all, deep] = self.ring.iter().fold([0.0; 2], |s, x| [s[0] + x[0], s[1] + x[1]]).map(|x| x / AIR_Q as f64);
        let lv = |p: f64| 10.0 * p.max(1e-14).log10();
        let (there, airy) = (lv(all) > floor, deep < AIR * all);
        if there && !airy {
            let k = one_pole(if all > self.voice { 0.03 } else { 0.4 }, qr);
            self.voice += (all - self.voice) * k;
        }
        self.pitch(b);
        let breath = there && airy && !self.pitched && self.voice > 0.0 && lv(all) < lv(self.voice) - AIR_DB;
        self.air = if breath { self.air + 1 } else { 0 };
        // the place of this quantum, and the oldest one, which comes out now
        let n = self.delay.len();
        let here = self.pos;
        let dry = std::mem::replace(&mut self.delay[here], *b);
        let first = self.breath[here];
        self.breath[here] = false;
        let long = (AIR_SECS * qr) as usize;
        if self.air == long {
            // what began a moment ago was a breath
            (0..long.min(n)).for_each(|k| self.breath[(here + n - k) % n] = true);
        } else if self.air > long {
            self.breath[here] = true;
        }
        self.pos = (here + 1) % n;
        // (it comes back before the next word is there)
        let soon = (here + (COMES * qr) as usize) % n;
        let was = self.down;
        let (to, secs) = if first && self.breath[soon] { (1.0, GOES) } else { (0.0, COMES) };
        let step = (1.0 / (secs * qr)) as f32;
        self.down += (to - self.down).clamp(-step, step);
        *b = dry;
        self.g = amount * self.down;
        if was > 0.0 || self.down > 0.0 {
            b.ramp(lin(-amount * was), lin(-self.g));
        }
        removed(&mut self.heard, &dry, b, listen > 0.5);
    }
    fn reduction(&self) -> f32 {
        self.g
    }
}
