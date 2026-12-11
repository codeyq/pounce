//! What only the listener hears: mono and side listening, dim, mute, the level of the room and its reference, trims and delays of the loudspeakers, test signals,
//! the input while recording, sounds that keys play. It is applied in the device callback, behind the meters; renders never contain it.
//!
//! Order: the programme (or the test signal in its place), the matrix of the mode, level, dim and mute; what is recorded, what keys play and the beeps of a count-in, which are not
//! turned down; trim and delay of each loudspeaker, which are for all of it.
use crate::dsp::fft::RealFft;
use crate::dsp::math::{Rng, lin};
use crate::ring::{Cell3, Ring};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListenMode {
    #[default]
    Stereo,
    /// (L + R) / 2 on both sides.
    Mono,
    Left,
    Right,
    /// (L − R) / 2 on both sides: what mono loses.
    Side,
    /// Sides exchanged.
    Swap,
}
pub const LISTEN_MODES: [ListenMode; 6] = [ListenMode::Stereo, ListenMode::Mono, ListenMode::Left, ListenMode::Right, ListenMode::Side, ListenMode::Swap];
impl ListenMode {
    pub fn id(self) -> &'static str {
        match self {
            ListenMode::Stereo => "stereo",
            ListenMode::Mono => "mono",
            ListenMode::Left => "left",
            ListenMode::Right => "right",
            ListenMode::Side => "side",
            ListenMode::Swap => "swap",
        }
    }
    pub fn parse(s: &str) -> Option<ListenMode> {
        LISTEN_MODES.into_iter().find(|m| m.id() == s)
    }
    fn matrix(self) -> [f32; 4] {
        match self {
            ListenMode::Stereo => [1.0, 0.0, 0.0, 1.0],
            ListenMode::Mono => [0.5, 0.5, 0.5, 0.5],
            ListenMode::Left => [1.0, 0.0, 1.0, 0.0],
            ListenMode::Right => [0.0, 1.0, 0.0, 1.0],
            ListenMode::Side => [0.5, -0.5, 0.5, -0.5],
            ListenMode::Swap => [0.0, 1.0, 1.0, 0.0],
        }
    }
}
/// A signal in the place of the programme.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    #[default]
    Off,
    /// A sine.
    Tone,
    /// Noise with as much in every octave, 20 Hz to 20 kHz.
    Pink,
    /// Noise with as much in every hertz, 20 Hz to 20 kHz.
    White,
    /// A sine of a tenth of a second, again and again.
    Beep,
}
pub const SIGNALS: [Signal; 5] = [Signal::Off, Signal::Tone, Signal::Pink, Signal::White, Signal::Beep];
impl Signal {
    pub fn id(self) -> &'static str {
        match self {
            Signal::Off => "off",
            Signal::Tone => "tone",
            Signal::Pink => "pink",
            Signal::White => "white",
            Signal::Beep => "beep",
        }
    }
    pub fn parse(s: &str) -> Option<Signal> {
        SIGNALS.into_iter().find(|m| m.id() == s)
    }
}
/// What the generator makes. Levels count the RMS against that of a sine at full scale, as AES17 does: a tone at -20 dBFS has peaks of 0.1, noise at -20 dBFS an
/// RMS of 0.0707.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Generator {
    pub signal: Signal,
    /// dBFS.
    pub level: f32,
    pub hz: f32,
    /// Seconds from beep to beep.
    pub every: f32,
    /// Left, right.
    pub to: [bool; 2],
}
impl Default for Generator {
    fn default() -> Generator {
        Generator { signal: Signal::Off, level: -20.0, hz: 1000.0, every: 1.0, to: [true; 2] }
    }
}
/// Length of a beep, and of its rise and fall, seconds.
const BEEP: f64 = 0.1;
const EDGE: f64 = 0.005;
/// Longest delay of a loudspeaker, seconds.
pub const DELAY_MAX: f64 = 0.1;
/// Frames of noise before it begins again.
const NOISE: usize = 1 << 18;
/// One turn of noise whose RMS is that of a sine at full scale: every line of its spectrum has the size that it should have (so it is exact over one turn), with
/// a phase by chance.
fn noise(rate: u32, pink: bool) -> Vec<f32> {
    let (mut rng, n) = (Rng(if pink { 11 } else { 12 }), NOISE);
    let (mut re, mut im) = (vec![0.0f32; n / 2 + 1], vec![0.0f32; n / 2 + 1]);
    let bin = rate as f64 / n as f64;
    for k in 1..n / 2 {
        let hz = k as f64 * bin;
        if !(20.0..=20000.0f64.min(0.45 * rate as f64)).contains(&hz) {
            continue;
        }
        let a = if pink { hz.sqrt().recip() } else { 1.0 };
        let (s, c) = (rng.unit() * std::f64::consts::TAU).sin_cos();
        (re[k], im[k]) = ((a * c) as f32, (a * s) as f32);
    }
    let mut x = vec![0.0f32; n];
    RealFft::<f32>::new(n).inverse(&re, &im, &mut x);
    let rms = (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / n as f64).sqrt();
    let k = (0.5f64.sqrt() / rms.max(1e-30)) as f32;
    x.iter_mut().for_each(|v| *v *= k);
    x
}
/// Settings, shared between the interface and the device callback.
pub struct Listen {
    mode: AtomicU32,
    dim: AtomicU32,
    mute: AtomicBool,
    /// Level of the room and its reference, dB; which of them counts.
    level: AtomicU32,
    reference: AtomicU32,
    at_reference: AtomicBool,
    /// Gain and delay (frames) of the loudspeakers.
    trim: [AtomicU32; 2],
    delay: [AtomicU32; 2],
    /// Signal, and left and right as bits 8 and 9; level (dBFS), frequency, seconds between.
    signal: AtomicU32,
    made: [AtomicU32; 3],
    noise: [OnceLock<Vec<f32>>; 2],
    rate: AtomicU32,
    /// Input monitoring: gain (0 = off), and why it was switched off.
    gain: AtomicU32,
    howl: AtomicBool,
    input: Ring,
    input_rate: AtomicU64,
    /// Beeps of a count-in: (host ns of the first beep, ns between, number).
    beeps: Cell3,
    /// Sounds that keys play (the sampler of foley).
    pub pads: crate::pads::Pads,
}
impl Default for Listen {
    fn default() -> Self {
        Listen {
            mode: AtomicU32::new(0),
            dim: AtomicU32::new(1f32.to_bits()),
            mute: AtomicBool::new(false),
            level: AtomicU32::new(0f32.to_bits()),
            reference: AtomicU32::new((-6f32).to_bits()),
            at_reference: AtomicBool::new(false),
            trim: std::array::from_fn(|_| AtomicU32::new(1f32.to_bits())),
            delay: Default::default(),
            signal: AtomicU32::new(0x300),
            made: [-20f32, 1000.0, 1.0].map(|v| AtomicU32::new(v.to_bits())),
            noise: Default::default(),
            rate: AtomicU32::new(48000),
            gain: AtomicU32::new(0f32.to_bits()),
            howl: AtomicBool::new(false),
            input: Ring::new(1 << 14),
            input_rate: AtomicU64::new(48000f64.to_bits()),
            beeps: Cell3::new([0; 3]),
            pads: Default::default(),
        }
    }
}
/// Level (linear) from which on the input counts as feedback when it stays there.
const HOWL: f32 = 0.7;
/// Frames of input that are kept between the two devices, as a multiple of what is asked for at once.
const AHEAD: u64 = 2;
impl Listen {
    pub fn mode(&self) -> ListenMode {
        LISTEN_MODES.get(self.mode.load(Relaxed) as usize).copied().unwrap_or_default()
    }
    pub fn set_mode(&self, m: ListenMode) {
        self.mode.store(m as u32, Relaxed)
    }
    /// Linear gain of the dimmed output (1 = not dimmed).
    pub fn dim(&self) -> f32 {
        f32::from_bits(self.dim.load(Relaxed))
    }
    pub fn set_dim(&self, v: f32) {
        self.dim.store(v.clamp(0.0, 1.0).to_bits(), Relaxed)
    }
    pub fn mute(&self) -> bool {
        self.mute.load(Relaxed)
    }
    pub fn set_mute(&self, on: bool) {
        self.mute.store(on, Relaxed)
    }
    /// Level of the room, dB.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }
    pub fn set_level(&self, db: f32) {
        self.level.store(db.clamp(-100.0, 12.0).to_bits(), Relaxed)
    }
    /// The level that it is brought to when reference is on, dB.
    pub fn reference(&self) -> f32 {
        f32::from_bits(self.reference.load(Relaxed))
    }
    pub fn set_reference(&self, db: f32) {
        self.reference.store(db.clamp(-100.0, 12.0).to_bits(), Relaxed)
    }
    pub fn at_reference(&self) -> bool {
        self.at_reference.load(Relaxed)
    }
    pub fn to_reference(&self, on: bool) {
        self.at_reference.store(on, Relaxed)
    }
    /// What the room is turned to, linear: the level or its reference, dim, mute.
    fn gain(&self) -> f32 {
        if self.mute() {
            return 0.0;
        }
        let db = if self.at_reference() { self.reference() } else { self.level() };
        // (at 0 dB it is the sound itself)
        self.dim() * if db == 0.0 { 1.0 } else if db <= -100.0 { 0.0 } else { lin(db) }
    }
    /// Gain (dB) and delay (ms) of the left and the right loudspeaker.
    pub fn speakers(&self) -> ([f32; 2], [f32; 2]) {
        let rate = self.rate.load(Relaxed) as f32;
        (self.trim.each_ref().map(|t| crate::dsp::math::db(f32::from_bits(t.load(Relaxed)))), self.delay.each_ref().map(|d| d.load(Relaxed) as f32 * 1000.0 / rate))
    }
    pub fn set_speakers(&self, trim: [f32; 2], ms: [f32; 2]) {
        let rate = self.rate.load(Relaxed) as f64;
        for k in 0..2 {
            let g = if trim[k] == 0.0 { 1.0 } else { lin(trim[k].clamp(-60.0, 12.0)) };
            self.trim[k].store(g.to_bits(), Relaxed);
            self.delay[k].store(((ms[k] as f64 * 1e-3).clamp(0.0, DELAY_MAX) * rate).round() as u32, Relaxed);
        }
    }
    pub fn generator(&self) -> Generator {
        let s = self.signal.load(Relaxed);
        let [level, hz, every] = self.made.each_ref().map(|v| f32::from_bits(v.load(Relaxed)));
        Generator { signal: SIGNALS.get((s & 0xff) as usize).copied().unwrap_or_default(), level, hz, every, to: [s >> 8 & 1 == 1, s >> 9 & 1 == 1] }
    }
    /// Noise is made here, not where it is heard.
    pub fn set_generator(&self, g: Generator) {
        let rate = self.rate.load(Relaxed);
        if matches!(g.signal, Signal::Pink | Signal::White) {
            let pink = g.signal == Signal::Pink;
            self.noise[!pink as usize].get_or_init(|| noise(rate, pink));
        }
        for (a, v) in self.made.iter().zip([g.level.clamp(-100.0, 0.0), g.hz.clamp(10.0, 0.45 * rate as f32), g.every.clamp(0.2, 60.0)]) {
            a.store(v.to_bits(), Relaxed)
        }
        self.signal.store(g.signal as u32 | (g.to[0] as u32) << 8 | (g.to[1] as u32) << 9, Release)
    }
    /// The rate of the player that it belongs to. Before anything is set.
    pub(crate) fn at_rate(self, rate: u32) -> Listen {
        self.rate.store(rate, Relaxed);
        self
    }
    /// Gain of the input in the output; 0 = not monitored.
    pub fn set_input(&self, gain: f32) {
        if gain > 0.0 {
            self.howl.store(false, Relaxed);
        }
        self.gain.store(gain.clamp(0.0, 2.0).to_bits(), Relaxed)
    }
    pub fn input(&self) -> f32 {
        f32::from_bits(self.gain.load(Relaxed))
    }
    /// The input was taken out of the output because it fed back.
    pub fn howled(&self) -> bool {
        self.howl.load(Relaxed)
    }
    pub fn set_input_rate(&self, rate: f64) {
        self.input_rate.store(rate.to_bits(), Relaxed)
    }
    /// From the capture callback: interleaved frames.
    pub fn push_input(&self, x: &[f32], channels: usize) {
        if self.input() <= 0.0 {
            return;
        }
        let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
        for c in x.chunks(256 * channels.max(1)) {
            let n = c.len() / channels.max(1);
            if self.input.written() - self.input.consumed() + n as u64 > self.input.capacity() {
                return;
            }
            for (i, f) in c.chunks_exact(channels.max(1)).enumerate() {
                (l[i], r[i]) = (f[0], f[(channels > 1) as usize]);
            }
            self.input.push(&l[..n], &r[..n]);
        }
    }
    /// A beep at `first` (host ns) and every `step` after it, `count` of them; the last one is higher.
    pub fn count_in(&self, first: u64, step: u64, count: u32) {
        self.beeps.set([first, step, count as u64])
    }
    /// Host times (ns) of the beeps that were asked for.
    pub fn beeps(&self) -> Vec<u64> {
        let [first, step, count] = self.beeps.get();
        (0..count).map(|k| first + k * step).collect()
    }
    pub fn no_beeps(&self) {
        self.beeps.set([0; 3])
    }
}
/// The callback's side: smooth changes, no locks, no allocation.
pub(crate) struct Ear {
    rate: f64,
    m: [f32; 4],
    dim: f32,
    gain: f32,
    /// Place in the input, frames.
    at: f64,
    running: bool,
    loud: f32,
    /// Samples the input has been loud.
    hot: u32,
    /// How much of the generator is heard instead of the programme, what it makes, its place, the phase of its sine.
    on: f32,
    made: Generator,
    amp: [f32; 2],
    place: u64,
    phase: f64,
    /// Loudspeakers: gain, what was heard, frames of delay.
    trim: [f32; 2],
    back: Box<[[f32; 2]]>,
    head: usize,
    kept: bool,
    delay: [u32; 2],
    pads: crate::pads::Voices,
}
impl Ear {
    pub fn new(rate: u32) -> Ear {
        let back = vec![[0.0; 2]; ((DELAY_MAX * rate as f64) as usize + 2).next_power_of_two()];
        Ear {
            rate: rate as f64,
            m: ListenMode::Stereo.matrix(),
            dim: 1.0,
            gain: 0.0,
            at: 0.0,
            running: false,
            loud: 0.0,
            hot: 0,
            on: 0.0,
            made: Generator::default(),
            amp: [0.0; 2],
            place: 0,
            phase: 0.0,
            trim: [1.0; 2],
            back: back.into(),
            head: 0,
            kept: false,
            delay: [0; 2],
            pads: crate::pads::Voices::new(rate),
        }
    }
    /// `host`: time at which the first frame is heard.
    pub fn process(&mut self, l: &Listen, out: &mut [f32], host: u64) {
        let n = out.len() / 2;
        if n == 0 {
            return;
        }
        self.generate(l, out, n);
        let (to, dim) = (l.mode().matrix(), l.gain());
        if to != self.m || dim != self.dim || to != ListenMode::Stereo.matrix() || dim != 1.0 {
            let k = 1.0 / n as f32;
            for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let t = (i + 1) as f32 * k;
                let m: [f32; 4] = std::array::from_fn(|j| self.m[j] + (to[j] - self.m[j]) * t);
                let d = self.dim + (dim - self.dim) * t;
                (f[0], f[1]) = ((m[0] * f[0] + m[1] * f[1]) * d, (m[2] * f[0] + m[3] * f[1]) * d);
            }
            (self.m, self.dim) = (to, dim);
        }
        self.input(l, out, n);
        self.pads.process(&l.pads, out, host);
        let [first, step, count] = l.beeps.get();
        if count > 0 && step > 0 {
            for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let t = host + (i as f64 * 1e9 / self.rate) as u64;
                if t < first {
                    continue;
                }
                let (k, into) = ((t - first) / step, ((t - first) % step) as f64 * 1e-9);
                if k < count && into < 0.06 {
                    let hz = if k + 1 == count { 1760.0 } else { 880.0 };
                    let env = (into / 0.002).min(1.0) * ((0.06 - into) / 0.03).clamp(0.0, 1.0);
                    let v = ((2.0 * std::f64::consts::PI * hz * into).sin() * env * 0.25) as f32;
                    f[0] += v;
                    f[1] += v;
                }
            }
        }
        self.speakers(l, out, n);
    }
    /// The generator in the place of the programme. Another signal fades out first; levels and frequencies move over one call.
    fn generate(&mut self, l: &Listen, out: &mut [f32], n: usize) {
        let want = l.generator();
        if want.signal == Signal::Off && self.on == 0.0 {
            self.place = 0;
            self.phase = 0.0;
            return;
        }
        let same = want.signal == self.made.signal;
        if !same && self.on == 0.0 {
            (self.made.signal, self.made.hz, self.made.every, self.place, self.phase) = (want.signal, want.hz, want.every, 0, 0.0);
            self.amp = [0.0; 2];
        }
        let heard = want.signal == self.made.signal;
        // (the generator goes as it comes: in 10 ms)
        let step = (1.0 / (0.01 * self.rate)) as f32;
        let noise = match self.made.signal {
            Signal::Pink => l.noise[0].get().map(|v| &v[..]),
            Signal::White => l.noise[1].get().map(|v| &v[..]),
            _ => None,
        };
        let full = lin(want.level);
        let amp = [0, 1].map(|k| if heard && want.to[k] { full } else if heard { 0.0 } else { self.amp[k] });
        let (hz0, hz1) = (self.made.hz as f64, if heard { want.hz as f64 } else { self.made.hz as f64 });
        let every = (self.made.every as f64 * self.rate) as u64;
        // (what is asked for while another signal still goes comes after it)
        let k = 1.0 / n as f32;
        // at its beginning it is as loud at once: the fade is the one of `on`
        let from = if self.on == 0.0 { amp } else { self.amp };
        for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let t = i as f32 * k;
            let x = match (self.made.signal, noise) {
                (Signal::Pink | Signal::White, Some(v)) => v[(self.place % v.len() as u64) as usize],
                (Signal::Tone, _) => (self.phase * std::f64::consts::TAU).sin() as f32,
                (Signal::Beep, _) => {
                    let into = (self.place % every.max(1)) as f64 / self.rate;
                    let env = (into / EDGE).min((BEEP - into) / EDGE).clamp(0.0, 1.0);
                    if env > 0.0 { ((into * hz0 * std::f64::consts::TAU).sin() * env) as f32 } else { 0.0 }
                }
                _ => 0.0,
            };
            self.place += 1;
            self.phase = (self.phase + (hz0 + (hz1 - hz0) * t as f64) / self.rate).fract();
            self.on = if heard && want.signal != Signal::Off { (self.on + step).min(1.0) } else { (self.on - step).max(0.0) };
            for c in 0..2 {
                let a = from[c] + (amp[c] - from[c]) * t;
                f[c] += (x * a - f[c]) * self.on;
            }
        }
        self.amp = amp;
        self.made.hz = hz1 as f32;
        if heard {
            self.made.every = want.every;
        }
    }
    /// Trim and delay of the loudspeakers; a new delay crossfades over the call.
    fn speakers(&mut self, l: &Listen, out: &mut [f32], n: usize) {
        let trim = l.trim.each_ref().map(|t| f32::from_bits(t.load(Relaxed)));
        let delay = l.delay.each_ref().map(|d| d.load(Relaxed).min(self.back.len() as u32 - 1));
        let mask = self.back.len() - 1;
        let (k, moved) = (1.0 / n as f32, delay != self.delay);
        if (trim, delay) == ([1.0; 2], [0; 2]) && (self.trim, self.delay) == ([1.0; 2], [0; 2]) {
            self.kept = false;
            return;
        }
        // (nothing is kept while nobody wants it: what was before is silence)
        if !std::mem::replace(&mut self.kept, true) {
            self.back.fill([0.0; 2]);
        }
        for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            self.back[self.head] = *f;
            let t = (i + 1) as f32 * k;
            for c in 0..2 {
                let at = |d: u32| self.back[self.head.wrapping_sub(d as usize) & mask][c];
                let x = if moved { at(self.delay[c]) + (at(delay[c]) - at(self.delay[c])) * t } else { at(delay[c]) };
                f[c] = x * (self.trim[c] + (trim[c] - self.trim[c]) * t);
            }
            self.head = (self.head + 1) & mask;
        }
        (self.trim, self.delay) = (trim, delay);
    }
    fn input(&mut self, l: &Listen, out: &mut [f32], n: usize) {
        let want = l.input();
        if want <= 0.0 && self.gain <= 0.0 {
            self.running = false;
            l.input.set_consumed(l.input.written());
            return;
        }
        let ratio = f64::from_bits(l.input_rate.load(Relaxed)) / self.rate;
        let need = (n as f64 * ratio).ceil() as u64 + 2;
        let have = l.input.written();
        if !self.running {
            if have < l.input.consumed() + AHEAD * need {
                return;
            }
            self.running = true;
            self.at = (have - AHEAD * need) as f64;
        }
        // the two devices have clocks of their own: far behind or ahead it starts again in the middle
        let left = have as f64 - self.at;
        if left < need as f64 || left > (3 * AHEAD * need) as f64 {
            self.running = false;
            self.gain = 0.0;
            l.input.set_consumed(have.saturating_sub(AHEAD * need));
            return;
        }
        let step = (want - self.gain) / n as f32;
        for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let p = self.at + i as f64 * ratio;
            let (k, t) = (p as u64, (p.fract()) as f32);
            let (a, b) = (l.input.get(k), l.input.get(k + 1));
            let g = self.gain + step * i as f32;
            for c in 0..2 {
                let v = a[c] + (b[c] - a[c]) * t;
                self.loud = v.abs().max(self.loud * 0.9995);
                f[c] = (f[c] + v * g).clamp(-1.0, 1.0);
            }
            self.hot = if self.loud > HOWL { self.hot + 1 } else { 0 };
        }
        self.gain = want;
        self.at += n as f64 * ratio;
        l.input.set_consumed(self.at as u64);
        // a fifth of a second close to full scale without a pause is a loop, not a voice
        if self.hot as f64 > self.rate * 0.2 {
            l.howl.store(true, Relaxed);
            l.gain.store(0f32.to_bits(), Relaxed);
            self.hot = 0;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(ear: &mut Ear, l: &Listen, x: [f32; 2], host: u64) -> Vec<f32> {
        let mut out: Vec<f32> = (0..512).flat_map(|_| x).collect();
        ear.process(l, &mut out, host);
        out
    }
    /// What the ear costs the device's thread for 512 frames: untouched, and with everything on (level, mute's ramp, trims, delays, a test signal).
    #[test]
    #[ignore = "a timing, on a Mac with nothing else to do (--release)"]
    fn what_the_ear_costs() {
        let time = |l: &Listen| {
            let mut e = Ear::new(48000);
            let mut x = vec![0.1f32; 1024];
            let t = std::time::Instant::now();
            for k in 0..2000u64 {
                e.process(l, &mut x, k * 10_666_667);
            }
            t.elapsed().as_secs_f64() * 1e6 / 2000.0
        };
        let best = |l: &Listen| (0..5).map(|_| time(l)).fold(f64::MAX, f64::min);
        let bare = best(&Listen::default());
        let all = Listen::default();
        all.set_mode(ListenMode::Mono);
        all.set_level(-6.0);
        all.set_speakers([-1.0, 1.0], [5.0, 2.0]);
        all.set_generator(Generator { signal: Signal::Pink, ..Default::default() });
        let full = best(&all);
        println!("the ear: {bare:.2} µs untouched, {full:.2} µs with everything on, for 512 frames");
        assert!(bare < 1.5 && full < 25.0, "{bare:.2} {full:.2}");
    }
    #[test]
    fn modes_are_exact_and_changes_are_smooth() {
        let (l, mut e) = (Listen::default(), Ear::new(48000));
        assert_eq!(run(&mut e, &l, [0.5, 0.25], 0), [0.5f32, 0.25].repeat(512));
        for (m, want) in [(ListenMode::Mono, [0.375, 0.375]), (ListenMode::Side, [0.125, 0.125]), (ListenMode::Left, [0.5, 0.5]), (ListenMode::Right, [0.25, 0.25]), (ListenMode::Swap, [0.25, 0.5])] {
            l.set_mode(m);
            let a = run(&mut e, &l, [0.5, 0.25], 0);
            let step = a.as_chunks::<2>().0.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
            assert!(step < 0.002, "{m:?} {step}");
            assert_eq!(run(&mut e, &l, [0.5, 0.25], 0), want.repeat(512), "{m:?}");
        }
        l.set_mode(ListenMode::Stereo);
        l.set_dim(0.1);
        run(&mut e, &l, [0.5, 0.25], 0);
        assert!((run(&mut e, &l, [0.5, 0.25], 0)[0] - 0.05).abs() < 1e-6);
    }
    #[test]
    fn input_is_heard_late_by_little_and_feedback_is_cut() {
        let (l, mut e) = (Listen::default(), Ear::new(48000));
        // off: nothing arrives
        l.push_input(&[0.1; 256], 1);
        assert!(run(&mut e, &l, [0.0; 2], 0).iter().all(|v| *v == 0.0));
        l.set_input(1.0);
        let mut n = 0u64;
        let mut late = None;
        for k in 0..40 {
            let x: Vec<f32> = (0..512).map(|i| if (n + i) == 4096 { 0.5 } else { 0.0 }).collect();
            l.push_input(&x, 1);
            n += 512;
            let y = run(&mut e, &l, [0.0; 2], 0);
            if let Some(i) = y.as_chunks::<2>().0.iter().position(|f| f[0] > 0.2) {
                late = Some(k * 512 + i as u64 - 4096);
            }
        }
        // the block itself and one more, 21 ms
        assert!(late.is_some_and(|v| v <= 1100), "{late:?}");
        assert!(!l.howled());
        for _ in 0..40 {
            l.push_input(&[0.95; 512], 1);
            run(&mut e, &l, [0.0; 2], 0);
        }
        assert!(l.howled() && l.input() == 0.0);
        l.push_input(&[0.95; 512], 1);
        run(&mut e, &l, [0.0; 2], 0);
        assert!(run(&mut e, &l, [0.0; 2], 0).iter().all(|v| *v == 0.0));
    }
    #[test]
    fn the_count_in_beeps_on_time() {
        let (l, mut e) = (Listen::default(), Ear::new(48000));
        l.count_in(1_000_000_000, 500_000_000, 3);
        let mut on = vec![];
        for k in 0..300u64 {
            let host = k * 512 * 1_000_000_000 / 48000;
            for (i, f) in run(&mut e, &l, [0.0; 2], host).as_chunks::<2>().0.iter().enumerate() {
                if f[0].abs() > 0.02 {
                    on.push(host as f64 * 1e-9 + i as f64 / 48000.0);
                }
            }
        }
        let starts: Vec<f64> = on.iter().copied().scan(-1.0, |p, t| { let s = t - *p > 0.1; *p = t; Some((s, t)) }).filter(|x| x.0).map(|x| x.1).collect();
        assert_eq!(starts.len(), 3);
        for (s, want) in starts.iter().zip([1.0, 1.5, 2.0]) {
            assert!((s - want).abs() < 0.001, "{s}");
        }
        assert!(on.last().unwrap() < &2.07);
    }
}
