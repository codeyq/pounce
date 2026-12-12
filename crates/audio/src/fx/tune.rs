//! Pitch correction: the note that is sung is found as it comes (YIN, de Cheveigné and Kawahara, 2002, on a copy at about 12 kHz), and the voice is moved
//! to the nearest note of a key and scale by the pitch shift of this engine, quickly or slowly. Its formants stay where they are.
use super::{Fx, FxCtx, Par, factory};
use crate::dsp::{Block, Q, resample};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet, schemas};

pub const KEYS: [&str; 12] = ["c", "c_sharp", "d", "e_flat", "e", "f", "f_sharp", "g", "a_flat", "a", "b_flat", "b"];
pub const SCALES: [&str; 3] = ["chromatic", "major", "minor"];
/// Steps of each scale above its key.
pub(super) fn steps(scale: &str) -> &'static [i32] {
    match scale {
        "major" => &[0, 2, 4, 5, 7, 9, 11],
        "minor" => &[0, 2, 3, 5, 7, 8, 10],
        _ => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    }
}
/// What a voice may be: its lowest and highest fundamental.
const LOW: f64 = 70.0;
const HIGH: f64 = 1000.0;
/// The copy that is looked at, in samples a second (about).
const LOOK: f64 = 12_000.0;
/// YIN: a dip of the normalised difference below this is a period; above `VOICED` at its lowest there is none (breath, noise, silence).
const DIP: f64 = 0.12;
const VOICED: f64 = 0.3;
/// Quieter than this there is no note (about -54 dBFS).
const QUIET: f64 = 2e-3;
/// Away from a correction it glides back so quickly (seconds).
const BACK: f64 = 0.06;
/// A note that was the nearest one stays so until another is nearer by this much (semitones), so that a voice between two does not flutter.
const STAY: f64 = 0.15;

pub(super) struct TuneFx {
    rate: f64,
    pitch: Box<dyn Fx>,
    set: LiveSet,
    /// Indices in the set of the pitch shift: semitones, formant, mix.
    at: [usize; 3],
    /// key, scale, speed, amount, formant, mix
    p: [Par; 6],
    ear: Ear,
    blocks: usize,
    /// The note it is moved to (MIDI), and how far it is moved now (semitones).
    note: Option<f64>,
    shift: f64,
    /// Semitones that it is moved towards.
    want: f64,
}
impl TuneFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let ps: &'static ParamSchema = schemas::audio_fx("pitch_shift").expect("pitch_shift");
        let mut q = ParamSet::default();
        schemas::begin("pitch_shift", &mut q);
        let pitch = factory("pitch_shift").expect("pitch_shift")(rate, ps, &q);
        let set = LiveSet::new(ps, &q, rate);
        let at = ["semitones", "formant", "mix"].map(|k| ps.find(k).expect("pitch_shift param"));
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let ear = Ear::new(rate, pitch.latency());
        Box::new(TuneFx {
            rate,
            pitch,
            set,
            at,
            p: [p("tonic", 0.0), p("scale", 0.0), p("speed", 40.0), p("amount", 100.0), p("formant", 1.0), p("mix", 100.0)],
            ear,
            blocks: 0,
            note: None,
            shift: 0.0,
            want: 0.0,
        })
    }
    fn steer(&mut self, c: &FxCtx) {
        let key = KEYS.iter().position(|k| *k == self.p[0].choice(c.p)).unwrap_or(0) as i32;
        let scale = steps(self.p[1].choice(c.p));
        let amount = self.p[3].frac(c.p).clamp(0.0, 1.0) as f64;
        // every second block is listened to: some 2.7 ms at 48 kHz
        self.blocks += 1;
        if self.blocks % 2 == 0 {
            match self.ear.heard() {
                Some(f) => {
                    let m = 69.0 + 12.0 * (f / 440.0).log2();
                    let n = nearest(m, key, scale, self.note);
                    self.note = Some(n);
                    self.want = (n - m) * amount;
                }
                None => {
                    self.note = None;
                    self.want = 0.0;
                }
            }
        }
        let speed = if self.note.is_some() { self.p[2].get(c.p).max(0.0) as f64 / 1000.0 } else { BACK };
        let k = if speed <= 0.0 { 1.0 } else { 1.0 - (-(Q as f64) / (speed * self.rate)).exp() };
        self.shift += (self.want - self.shift) * k;
        self.set.put(self.at[0], self.shift as f32);
        self.set.put(self.at[1], if self.p[4].on(c.p) { 1.0 } else { 0.0 });
        self.set.put(self.at[2], self.p[5].get(c.p));
    }
}
impl Fx for TuneFx {
    fn latency(&self) -> usize {
        self.pitch.latency()
    }
    fn settle(&self, _: &LiveSet) -> usize {
        self.pitch.settle(&self.set) + self.ear.reach()
    }
    fn reset(&mut self, c: &FxCtx) {
        self.ear.clear();
        self.blocks = 0;
        (self.note, self.shift, self.want) = (None, 0.0, 0.0);
        self.set.put(self.at[0], 0.0);
        self.pitch.reset(&FxCtx { p: &self.set, ..*c })
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        // what comes in now is what the frames of the pitch that are made now are of
        self.ear.listen(b);
        self.steer(c);
        self.pitch.process(b, &FxCtx { p: &self.set, ..*c })
    }
}
/// The note of the scale nearest to a MIDI note; one that was the nearest (`held`) stays so until another is plainly nearer.
pub(super) fn nearest(m: f64, key: i32, scale: &[i32], held: Option<f64>) -> f64 {
    let base = m.round() as i32;
    let best = (base - 7..=base + 7)
        .filter(|n| scale.contains(&(n - key).rem_euclid(12)))
        .min_by(|a, b| (*a as f64 - m).abs().total_cmp(&(*b as f64 - m).abs()))
        .map_or(m.round(), |n| n as f64);
    match held {
        Some(n) if n != best && scale.contains(&(n as i32 - key).rem_euclid(12)) && (n - m).abs() < (best - m).abs() + STAY => n,
        _ => best,
    }
}

/// What note is sung: a copy at about 12 kHz of the newest sound, looked at so long before the newest sample that it is where the frames of a pitch shift
/// of this latency are made now.
pub(super) struct Ear {
    rate: f64,
    /// The copy: every `every`th sample, after two poles that keep what lies below its half.
    every: usize,
    lp: [f64; 2],
    k: f64,
    phase: usize,
    /// The copy, the oldest first from `head`: `span` samples that are looked at, then those that are newer than the frames of the pitch made now.
    ring: Vec<f32>,
    head: usize,
    span: usize,
    d: Vec<f64>,
}
impl Ear {
    pub fn new(rate: f64, latency: usize) -> Ear {
        let every = (rate / LOOK).round().max(1.0) as usize;
        let look = rate / every as f64;
        // one pole at a quarter of the copy's rate, twice
        let k = 1.0 - (-std::f64::consts::TAU * look * 0.25 / rate).exp();
        // the longest period twice, and the window over which it is compared
        let n = (2.5 * look / LOW).ceil() as usize + 2;
        let w = n - (look / LOW).ceil() as usize - 1;
        // The frames of the pitch that are made now lie half a window of it (and what the resampling reads) after the moment that is heard now, and the
        // pitch that it is given now sets how far the second frame after them lies from the first: it decides the pitch between them, one and a half steps
        // further. What is looked at lies about there, so much before the newest sample that came in.
        let v = crate::stretch::Vocoder::new(rate as u32);
        let there = v.w as i64 / 2 + 3 * v.hs / 2 + resample::reach(1.0);
        let newer = (latency as i64 - there - (w * every / 2) as i64).max(0) as usize / every;
        Ear { rate, every, lp: [0.0; 2], k, phase: 0, ring: vec![0.0; n + newer], head: 0, span: n, d: Vec::with_capacity(n) }
    }
    pub fn clear(&mut self) {
        self.ring.fill(0.0);
        (self.head, self.phase, self.lp) = (0, 0, [0.0; 2]);
    }
    /// Samples that it remembers.
    pub fn reach(&self) -> usize {
        self.ring.len() * self.every
    }
    /// The rate of the copy.
    fn look(&self) -> f64 {
        self.rate / self.every as f64
    }
    /// The fundamental of what was heard last, in Hz.
    pub fn heard(&mut self) -> Option<f64> {
        let look = self.look();
        let (n, all) = (self.span, self.ring.len());
        let (lo, hi) = ((look / HIGH).floor() as usize, (look / LOW).ceil() as usize);
        let w = n - hi - 1;
        // the oldest first
        let x = |i: usize| self.ring[(self.head + i) % all] as f64;
        let energy = (0..w).map(|i| x(i + hi) * x(i + hi)).sum::<f64>() / w as f64;
        if energy.sqrt() < QUIET {
            return None;
        }
        self.d.clear();
        self.d.resize(hi + 2, 0.0);
        // the difference of the newest window with what lies τ before it
        let base = n - w;
        for t in 1..=hi + 1 {
            let mut s = 0.0;
            for i in 0..w {
                let v = x(base + i) - x(base + i - t);
                s += v * v;
            }
            self.d[t] = s;
        }
        // normalised by its mean so far
        let mut run = 0.0;
        self.d[0] = 1.0;
        for t in 1..=hi + 1 {
            run += self.d[t];
            self.d[t] = if run > 0.0 { self.d[t] * t as f64 / run } else { 1.0 };
        }
        let lowest = (lo.max(2)..=hi).min_by(|a, b| self.d[*a].total_cmp(&self.d[*b]))?;
        if self.d[lowest] > VOICED {
            return None;
        }
        // the first dip below the threshold, at its bottom; else the lowest
        let mut t = (lo.max(2)..=hi).find(|t| self.d[*t] < DIP).unwrap_or(lowest);
        while t < hi && self.d[t + 1] < self.d[t] {
            t += 1
        }
        let (a, b, c) = (self.d[t - 1], self.d[t], self.d[t + 1]);
        let bend = a - 2.0 * b + c;
        let off = if bend > 1e-12 { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0.0 };
        Some(look / (t as f64 + off))
    }
    pub fn listen(&mut self, b: &Block) {
        for i in 0..Q {
            let v = 0.5 * (b.ch[0][i] + b.ch[1][i]) as f64;
            self.lp[0] += self.k * (v - self.lp[0]);
            self.lp[1] += self.k * (self.lp[0] - self.lp[1]);
            self.phase += 1;
            if self.phase == self.every {
                self.phase = 0;
                self.ring[self.head] = self.lp[1] as f32;
                self.head = (self.head + 1) % self.ring.len();
            }
        }
    }
}
