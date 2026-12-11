//! Music for films, made here and the same every time for a style, a length and a number: chords, a bass, a melody and drums, played by instruments that are worked out sample by sample.
//! 48 kHz, stereo. It ends with the film: its tempo is the one at which its last chord falls where there is time for it to ring.
//!
//! | What | How |
//! |---|---|
//! | Piano, electric piano, marimba, bells | partials that die away, or one tone that bends another |
//! | Guitar | noise in a delay that is as long as the string |
//! | Pads, strings | sawtooths beside each other through a filter |
//! | Drums | tones that fall, and noise |
use crate::sfx::{Chance, Filter, Phase, Pink, dies, glide, hump, lerp, n, pan, room, soft};
use rayon::prelude::*;
use std::f32::consts::TAU;

pub const RATE: u32 = crate::sfx::RATE;
const R: f32 = RATE as f32;
/// The shortest and the longest piece, seconds.
pub const LENGTHS: (f32, f32) = (6.0, 1200.0);

#[derive(Copy, Clone, PartialEq, Debug)]
enum Kind {
    Lofi,
    Piano,
    Upbeat,
    Travel,
    Cinematic,
    Ambient,
    Tech,
}
pub struct Style {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// What it is good for.
    pub about: &'static str,
    pub bpm: f32,
    kind: Kind,
    minor: bool,
    /// Chords with their seventh.
    seven: bool,
    /// Four bars of chords, as steps of the scale.
    progs: &'static [[i32; 4]],
    /// The room it sounds in: seconds, how dark, how much of it.
    room: (f32, f32, f32),
    /// How long the last chord rings.
    tail: f32,
}
pub const STYLES: &[Style] = &[
    Style { id: "lofi", en: "Lo-fi", zh: "轻松慢节奏", about: "relaxed, for everyday life, study, food", bpm: 76.0, kind: Kind::Lofi, minor: false, seven: true, progs: &[[1, 4, 0, 5], [3, 2, 5, 4], [0, 5, 1, 4], [3, 4, 2, 5]], room: (1.1, 3500.0, 0.2), tail: 3.0 },
    Style { id: "piano", en: "Piano", zh: "温柔钢琴", about: "warm and quiet, for families, memories, weddings", bpm: 72.0, kind: Kind::Piano, minor: false, seven: false, progs: &[[0, 4, 5, 3], [5, 3, 0, 4], [3, 0, 4, 5], [0, 2, 3, 4]], room: (2.6, 4200.0, 0.32), tail: 4.0 },
    Style { id: "upbeat", en: "Upbeat", zh: "轻快活力", about: "bright and quick, for openings, products, sports", bpm: 116.0, kind: Kind::Upbeat, minor: false, seven: false, progs: &[[0, 4, 5, 3], [5, 3, 0, 4], [3, 4, 5, 0], [0, 5, 3, 4]], room: (1.2, 6000.0, 0.16), tail: 2.5 },
    Style { id: "travel", en: "Travel", zh: "旅行小调", about: "sunny, with guitar and marimba, for trips and vlogs", bpm: 102.0, kind: Kind::Travel, minor: false, seven: false, progs: &[[0, 4, 5, 3], [0, 3, 5, 4], [0, 5, 3, 4], [3, 4, 0, 5]], room: (1.0, 6000.0, 0.16), tail: 2.5 },
    Style { id: "cinematic", en: "Cinematic", zh: "电影史诗", about: "grows from quiet to large, for landscapes, drones, trailers", bpm: 84.0, kind: Kind::Cinematic, minor: true, seven: false, progs: &[[0, 5, 2, 6], [0, 3, 5, 6], [5, 6, 0, 0], [0, 6, 5, 6]], room: (3.2, 3800.0, 0.34), tail: 4.5 },
    Style { id: "ambient", en: "Ambient", zh: "空灵氛围", about: "no beat, floating, for nature, night, voice over it", bpm: 60.0, kind: Kind::Ambient, minor: false, seven: true, progs: &[[0, 0, 3, 3], [0, 5, 3, 0], [3, 0, 5, 4]], room: (5.0, 3200.0, 0.5), tail: 6.0 },
    Style { id: "tech", en: "Tech", zh: "科技电子", about: "electronic and steady, for devices, cities, time lapses", bpm: 122.0, kind: Kind::Tech, minor: true, seven: false, progs: &[[0, 0, 5, 6], [0, 2, 6, 5], [5, 6, 0, 2]], room: (1.4, 5000.0, 0.18), tail: 2.5 },
];
pub fn style(id: &str) -> Option<&'static Style> {
    STYLES.iter().find(|s| s.id == id)
}
/// A piece.
pub struct Piece {
    pub x: Vec<[f32; 2]>,
    pub bpm: f32,
    /// "F major".
    pub key: String,
    pub bars: usize,
    /// When each beat is, seconds, up to that of the last chord.
    pub beats: Vec<f32>,
}

// ------------------------------------------------------------------ instruments
#[derive(Copy, Clone, PartialEq, Debug)]
enum Inst {
    Piano,
    Electric,
    /// How bright.
    Guitar(f32),
    Marimba,
    Bell,
    Whistle,
    /// How far its filter is open, hertz.
    Pad(f32),
    Strings(f32),
    Arp(f32),
    Bass,
    Synth,
    Kick(f32),
    Snare,
    Clap,
    Hat,
    Open,
    Shaker,
    Rim,
    Tom,
    Crash,
    Swell,
}
impl Inst {
    fn drum(self) -> bool {
        matches!(self, Inst::Kick(_) | Inst::Snare | Inst::Clap | Inst::Hat | Inst::Open | Inst::Shaker | Inst::Rim | Inst::Tom | Inst::Crash | Inst::Swell)
    }
    /// How loud it is in the mix, and how much of it goes into the room.
    fn level(self) -> (f32, f32) {
        match self {
            Inst::Piano => (0.30, 0.7),
            Inst::Electric => (0.19, 0.6),
            Inst::Guitar(_) => (0.46, 0.45),
            Inst::Marimba => (0.34, 0.6),
            Inst::Bell => (0.10, 1.0),
            Inst::Whistle => (0.13, 0.8),
            Inst::Pad(_) => (0.09, 0.7),
            Inst::Strings(_) => (0.16, 0.9),
            Inst::Arp(_) => (0.22, 0.5),
            Inst::Bass => (0.20, 0.05),
            Inst::Synth => (0.19, 0.05),
            Inst::Kick(_) => (0.40, 0.06),
            Inst::Snare => (0.60, 0.3),
            Inst::Clap => (0.62, 0.4),
            Inst::Hat => (0.16, 0.1),
            Inst::Open => (0.13, 0.15),
            Inst::Shaker => (0.14, 0.15),
            Inst::Rim => (0.36, 0.35),
            Inst::Tom => (0.40, 0.8),
            Inst::Crash => (0.11, 0.6),
            Inst::Swell => (0.12, 0.6),
        }
    }
}
struct Note {
    at: f32,
    secs: f32,
    /// As MIDI counts them: 69 is the A of 440 Hz.
    pitch: f32,
    loud: f32,
    inst: Inst,
    side: f32,
    seed: u32,
}
fn hertz(pitch: f32) -> f32 {
    440.0 * 2f32.powf((pitch - 69.0) / 12.0)
}
/// After its end a note is damped.
fn held(t: f32, secs: f32, half: f32) -> f32 {
    if t < secs { 1.0 } else { dies(t - secs, half) }
}
/// Sines that die away: (hertz, how loud, halved in seconds), each turned on by a step of rotation.
fn ring(parts: &[(f32, f32, f32)], len: usize) -> Vec<f32> {
    let mut out = vec![0f32; len];
    for (hz, a, half) in parts.iter().filter(|p| p.0 < R * 0.42) {
        let (s, c) = (TAU * hz / R).sin_cos();
        let keep = 0.5f32.powf(1.0 / (half * R));
        let (mut x, mut y) = (0f32, *a);
        for o in out.iter_mut() {
            *o += x;
            (x, y) = ((x * c + y * s) * keep, (y * c - x * s) * keep)
        }
    }
    out
}
fn played(v: &Note) -> Vec<f32> {
    let (hz, secs, loud) = (hertz(v.pitch), v.secs, v.loud);
    let mut c = Chance(v.seed | 1);
    match v.inst {
        Inst::Piano => {
            let long = lerp(2.2, 0.35, (hz / 55.0).log2() / 5.5);
            let len = n((secs + 0.5).min(long * 7.0));
            let parts: Vec<(f32, f32, f32)> = (1..=14)
                .flat_map(|k| {
                    let k = k as f32;
                    let f = hz * k * (1.0 + 0.0004 * k * k).sqrt();
                    let a = k.powf(-0.95) * (-(k - 1.0) * lerp(0.42, 0.1, loud)).exp();
                    let half = long / (1.0 + 0.3 * (k - 1.0));
                    // (two strings, not quite in tune)
                    [(f * 0.9996, a * 0.5, half), (f * 1.0004, a * 0.5, half * 1.1)]
                })
                .collect();
            let mut f = Filter::default();
            ring(&parts, len).into_iter().enumerate().map(|(i, x)| {
                let t = i as f32 / R;
                let felt = f.run(c.white(), 900.0, 0.7)[0] * 0.12 * dies(t, 0.012);
                (x + felt) * (t / 0.004).min(1.0) * held(t, secs, 0.07) * lerp(0.35, 1.0, loud)
            }).collect()
        }
        Inst::Electric => {
            let len = n(secs + 0.35);
            let mut ph = 0f32;
            (0..len).map(|i| {
                let t = i as f32 / R;
                ph = (ph + hz / R).fract();
                let p = ph * TAU;
                let bend = (0.5 + 2.0 * loud) * (0.3 + 0.7 * dies(t, 0.3));
                let tine = (p * 7.0).sin() * 0.22 * loud * dies(t, 0.1) + (p * 13.0).sin() * 0.08 * loud * dies(t, 0.03);
                ((p + bend * p.sin()).sin() + tine) * dies(t, 1.1) * (t / 0.003).min(1.0) * held(t, secs, 0.06) * lerp(0.4, 1.0, loud)
            }).collect()
        }
        Inst::Guitar(bright) => {
            let period = R / hz;
            let long = (period - 0.5) as usize;
            let frac = period - 0.5 - long as f32;
            let ap = (1.0 - frac) / (1.0 + frac);
            let mut f = Filter::default();
            let mut line: Vec<f32> = (0..long.max(2)).map(|_| f.run(c.white(), lerp(1200.0, 7000.0, loud * bright), 0.7)[0]).collect();
            // (where it is plucked)
            let at = (long as f32 * 0.18) as usize;
            for i in (at..line.len()).rev() {
                line[i] -= 0.8 * line[i - at]
            }
            let keep = 0.5f32.powf(1.0 / (hz * lerp(0.9, 0.35, (hz / 110.0).log2() / 3.0)));
            let (mut last, mut x1, mut y1) = (0f32, 0f32, 0f32);
            let len = n(secs + 0.2);
            let l = line.len();
            (0..len).map(|i| {
                let t = i as f32 / R;
                let y = line[i % l];
                let low = 0.5 * (y + last);
                last = y;
                let a = ap * low + x1 - ap * y1;
                (x1, y1) = (low, a);
                line[i % l] = a * keep;
                y * held(t, secs, 0.04) * lerp(0.4, 1.0, loud)
            }).collect()
        }
        Inst::Marimba => {
            let half = lerp(0.22, 0.07, (hz / 220.0).log2() / 3.0);
            let len = n(half * 9.0);
            let parts = [(hz, 1.0, half), (hz * 3.93, 0.28 * loud, half * 0.25), (hz * 9.2, 0.08 * loud, half * 0.1)];
            ring(&parts, len).into_iter().enumerate().map(|(i, x)| x * (i as f32 / R / 0.002).min(1.0) * lerp(0.4, 1.0, loud)).collect()
        }
        Inst::Bell => {
            let parts = [(hz, 1.0, 0.7), (hz * 2.0, 0.35, 0.45), (hz * 3.01, 0.2, 0.3), (hz * 5.4, 0.1, 0.12)];
            ring(&parts, n(3.2)).into_iter().enumerate().map(|(i, x)| x * (i as f32 / R / 0.003).min(1.0) * loud).collect()
        }
        Inst::Whistle => {
            let (mut p, mut f) = (Phase::default(), Filter::default());
            (0..n(secs + 0.12)).map(|i| {
                let t = i as f32 / R;
                let shake = 1.0 + 0.006 * (TAU * 5.2 * t).sin() * ((t - 0.15) / 0.25).clamp(0.0, 1.0);
                let a = (t / 0.045).min(1.0) * held(t, secs, 0.03);
                (p.sine(hz * shake) + f.run(c.white(), hz, 6.0)[1] * 0.10) * a * lerp(0.5, 1.0, loud)
            }).collect()
        }
        Inst::Pad(open) | Inst::Strings(open) => {
            let bowed = matches!(v.inst, Inst::Strings(_));
            let (up, down) = if bowed { (0.35, 0.35) } else { (0.7, 0.8) };
            let mut saws: [Phase; 3] = std::array::from_fn(|_| Phase(c.part()));
            let cents = [-7.0f32, 0.0, 6.0].map(|x| 2f32.powf((x + c.between(-2.0, 2.0)) / 1200.0));
            let mut f = [Filter::default(); 2];
            let len = n(secs + down * 2.0);
            (0..len).map(|i| {
                let t = i as f32 / R;
                let shake = if bowed { 1.0 + 0.003 * (TAU * 5.0 * t).sin() * (t / 0.6).min(1.0) } else { 1.0 };
                let x: f32 = saws.iter_mut().zip(cents).map(|(s, k)| s.saw(hz * k * shake)).sum::<f32>() / 3.0;
                let a = hump((t / up).min(1.0) * 0.5, 0.5) * held(t, secs, down * 0.35);
                let corner = open * lerp(0.6, 1.0, t / (up * 2.0));
                let y = f[0].run(x, corner, 0.6)[0];
                f[1].run(y, corner * 1.6, 0.6)[0] * a * loud
            }).collect()
        }
        Inst::Arp(open) => {
            let (mut p, mut q, mut f) = (Phase::default(), Phase(0.3), Filter::default());
            (0..n(secs + 0.15)).map(|i| {
                let t = i as f32 / R;
                let x = p.saw(hz) * 0.6 + q.saw(hz * 1.004) * 0.4;
                f.run(x, open * (0.25 + 0.75 * dies(t, 0.07)), 1.4)[0] * dies(t, 0.16) * (t / 0.002).min(1.0) * held(t, secs, 0.03) * loud
            }).collect()
        }
        Inst::Bass => {
            let mut p = Phase::default();
            (0..n(secs + 0.1)).map(|i| {
                let t = i as f32 / R;
                let x = p.sine(hz);
                soft((x + 0.22 * (2.0 * x * x - 1.0)) * 1.4) * 0.8 * dies(t, 1.2) * (t / 0.006).min(1.0) * held(t, secs, 0.03) * loud
            }).collect()
        }
        Inst::Synth => {
            let (mut p, mut q, mut f) = (Phase::default(), Phase::default(), Filter::default());
            (0..n(secs + 0.05)).map(|i| {
                let t = i as f32 / R;
                let x = p.saw(hz) * 0.5 + q.sine(hz) * 0.7;
                soft(f.run(x, glide(700.0, 180.0, t / 0.12), 0.9)[0] * 1.3) * (t / 0.004).min(1.0) * held(t, secs, 0.02) * loud
            }).collect()
        }
        Inst::Kick(hard) => {
            let mut p = Phase::default();
            (0..n(0.42)).map(|i| {
                let t = i as f32 / R;
                let x = p.sine(46.0 + (70.0 + 90.0 * hard) * dies(t, 0.016));
                (soft(x * 1.3) * dies(t, 0.075) + c.white() * 0.25 * hard * dies(t, 0.0012)) * loud
            }).collect()
        }
        Inst::Snare => {
            let mut f = [Filter::default(); 2];
            let mut p = Phase::default();
            (0..n(0.4)).map(|i| {
                let t = i as f32 / R;
                let w = c.white();
                let x = f[0].run(w, 1900.0, 0.7)[1] * 0.8 + f[1].run(w, 5500.0, 0.7)[2] * 0.25;
                (x * dies(t, 0.045) + p.sine(175.0 + 60.0 * dies(t, 0.01)) * 0.5 * dies(t, 0.035)) * loud
            }).collect()
        }
        Inst::Clap => {
            let mut f = Filter::default();
            (0..n(0.4)).map(|i| {
                let t = i as f32 / R;
                let a: f32 = [0.0f32, 0.011, 0.021].iter().map(|s| if t >= *s { dies(t - s, 0.004) } else { 0.0 }).sum::<f32>() + if t > 0.024 { 0.7 * dies(t - 0.024, 0.04) } else { 0.0 };
                f.run(c.white(), 1500.0, 0.9)[1] * a * loud
            }).collect()
        }
        Inst::Hat | Inst::Open => {
            let (mut f, half) = ([Filter::default(); 2], if v.inst == Inst::Open { 0.09 } else { 0.016 });
            (0..n(half * 9.0)).map(|i| {
                let t = i as f32 / R;
                let x = f[0].run(c.white(), 7500.0, 0.8)[2];
                f[1].run(x, 9500.0, 0.8)[2] * dies(t, half) * loud * 1.6
            }).collect()
        }
        Inst::Shaker => {
            let mut f = Filter::default();
            let len = n(0.09);
            (0..len).map(|i| f.run(c.white(), 6000.0, 1.0)[1] * hump(i as f32 / len as f32, 0.35) * loud * 1.5).collect()
        }
        Inst::Rim => ring(&[(1680.0, 1.0, 0.007), (820.0, 0.7, 0.01), (2900.0, 0.3, 0.004)], n(0.08)).into_iter().map(|x| x * loud).collect(),
        Inst::Tom => {
            let (mut p, mut f) = (Phase::default(), Filter::default());
            (0..n(1.4)).map(|i| {
                let t = i as f32 / R;
                (p.sine(hz * (1.0 + 0.5 * dies(t, 0.03))) * dies(t, 0.2) + f.run(c.white(), 320.0, 0.7)[0] * 0.5 * dies(t, 0.03)) * loud
            }).collect()
        }
        Inst::Crash => {
            let mut f = Filter::default();
            (0..n(2.6)).map(|i| f.run(c.white(), 4200.0, 0.7)[2] * dies(i as f32 / R, 0.42) * loud).collect()
        }
        Inst::Swell => {
            let mut f = Filter::default();
            let len = n(secs);
            (0..len).map(|i| { let t = i as f32 / len as f32; f.run(c.white(), lerp(2500.0, 6500.0, t), 0.7)[2] * t * t * t * loud }).collect()
        }
    }
}

// ------------------------------------------------------------------ what is played
const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
const NAMES: [&str; 12] = ["C", "D♭", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
/// What a bar is for.
#[derive(Clone, Copy, Debug)]
struct Bar {
    /// 0 nearly nothing, 3 everything.
    full: u8,
    /// Its chord, as a step of the scale.
    chord: i32,
    /// Where in four bars it stands; that a part begins or ends with it.
    of_four: usize,
    begins: bool,
    ends: bool,
}
struct Writer<'a> {
    st: &'a Style,
    notes: Vec<Note>,
    c: Chance,
    /// Seconds of a sixteenth, and how much later every second one is.
    step: f32,
    swing: f32,
    root: i32,
    bars: Vec<Bar>,
}
impl Writer<'_> {
    fn scale(&self, degree: i32) -> i32 {
        let s = if self.st.minor { MINOR } else { MAJOR };
        s[degree.rem_euclid(7) as usize] + 12 * degree.div_euclid(7)
    }
    /// A note on a sixteenth of a bar. `len` in sixteenths.
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, inst: Inst, bar: usize, at: f32, len: f32, pitch: i32, loud: f32, side: f32) {
        let late = if (at.floor() as i32) % 2 == 1 { self.swing * self.step } else { 0.0 };
        // (nobody plays to the sample; a kick nearly does)
        let human = if matches!(inst, Inst::Kick(_) | Inst::Bass | Inst::Synth) { 0.001 } else { 0.005 };
        let at = (bar as f32 * 16.0 + at) * self.step + late + self.c.between(-human, human);
        let loud = (loud * self.c.between(0.9, 1.06)).clamp(0.02, 1.0);
        let seed = self.c.next();
        self.notes.push(Note { at: at.max(0.0), secs: len * self.step, pitch: pitch as f32, loud, inst, side, seed })
    }
    /// The tones of a chord near `middle`, each where it moves least.
    fn voiced(&self, chord: i32, seven: bool, middle: i32) -> Vec<i32> {
        let mut v: Vec<i32> = [0, 2, 4, 6].iter().take(if seven { 4 } else { 3 }).map(|k| {
            let p = self.root + self.scale(chord + k);
            // the octave of it that is nearest
            p + 12 * ((middle - p) as f32 / 12.0).round() as i32
        }).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    fn bass(&self, chord: i32) -> i32 {
        let p = self.root + self.scale(chord);
        // between A1 and A♭2: lower ones are not heard where most people listen
        33 + (p - 33).rem_euclid(12)
    }
    /// A tune over bars that are full enough: two bars of rhythm that come again, and an end. `low`: the lowest note it has. `with`: what plays it too, an octave higher, where everything plays.
    fn tune(&mut self, inst: Inst, low: i32, least: u8, loud: f32, sparse: bool, with: Option<Inst>) {
        const BUSY: [&[(f32, f32)]; 5] = [&[(0.0, 4.0), (4.0, 2.0), (6.0, 4.0), (10.0, 2.0), (12.0, 4.0)], &[(0.0, 6.0), (6.0, 2.0), (8.0, 6.0), (14.0, 2.0)], &[(2.0, 2.0), (4.0, 4.0), (8.0, 2.0), (10.0, 2.0), (12.0, 4.0)], &[(0.0, 3.0), (3.0, 3.0), (6.0, 4.0), (12.0, 4.0)], &[(0.0, 4.0), (6.0, 2.0), (8.0, 4.0), (12.0, 2.0), (14.0, 2.0)]];
        const FEW: [&[(f32, f32)]; 4] = [&[(0.0, 8.0), (8.0, 4.0), (12.0, 4.0)], &[(4.0, 4.0), (8.0, 8.0)], &[(0.0, 6.0), (6.0, 10.0)], &[(2.0, 6.0), (8.0, 6.0)]];
        let all: &[&[(f32, f32)]] = if sparse { &FEW } else { &BUSY };
        let a = all[self.c.next() as usize % all.len()];
        let b = all[self.c.next() as usize % all.len()];
        // the steps of the first bar, which the third one takes again, and of the second
        let steps: Vec<i32> = (0..12).map(|_| [-1, 1, -1, 1, 2, -2, 1][self.c.next() as usize % 7]).collect();
        let base = (-7..14).find(|d| self.root + self.scale(*d) + 12 >= low).unwrap_or(0);
        let home = base + 3 + (self.c.next() % 3) as i32;
        let mut at = home;
        for i in 0..self.bars.len() {
            let bar = self.bars[i];
            if bar.full < least {
                continue;
            }
            if bar.of_four % 2 == 0 {
                at = home
            }
            let rhythm: &[(f32, f32)] = match bar.of_four { 0 | 2 => a, 1 => b, _ => if self.c.part() < 0.5 { &[(0.0, 4.0), (4.0, 10.0)] } else { &[(0.0, 12.0)] } };
            for (k, (s, len)) in rhythm.iter().enumerate() {
                let strong = (*s as i32) % 8 == 0;
                if k > 0 || bar.of_four % 2 == 1 {
                    at += steps[(k + if bar.of_four == 1 { 6 } else { 0 }) % steps.len()]
                }
                at = at.clamp(base, base + 9);
                if strong || bar.of_four == 3 {
                    // (on what is heavy a tone of the chord)
                    let own = |d: i32| [0, 2, 4].contains(&(d - bar.chord).rem_euclid(7));
                    at = (0..4).flat_map(|k| [at + k, at - k]).find(|d| own(*d) && (base..=base + 9).contains(d)).unwrap_or(at)
                }
                let pitch = self.root + self.scale(at) + 12;
                let l = loud * if strong { 1.0 } else { 0.82 };
                self.put(inst, i, *s, len * 0.95, pitch, l, 0.2);
                if let Some(w) = with.filter(|_| bar.full >= 3) {
                    self.put(w, i, *s, len * 0.95, pitch + 12, l * 0.75, -0.3)
                }
            }
        }
    }
    fn drums(&mut self, i: usize, hits: &[(Inst, &[(f32, f32)])]) {
        for (inst, at) in hits {
            for (s, l) in *at {
                let side = match inst { Inst::Hat | Inst::Open => 0.25, Inst::Shaker => -0.35, Inst::Rim => 0.3, Inst::Crash | Inst::Swell => -0.1, _ => 0.0 };
                let pitch = if *inst == Inst::Tom { 41 } else { 60 };
                let len = if *inst == Inst::Swell { 16.0 - s } else { 1.0 };
                self.put(*inst, i, *s, len, pitch, *l, side)
            }
        }
    }
    /// A part begins with a cymbal, and what comes before it leads there.
    fn turns(&mut self, i: usize, loud: f32) {
        let bar = self.bars[i];
        if bar.begins && i > 0 && bar.full >= 2 {
            self.drums(i, &[(Inst::Crash, &[(0.0, 0.8)])])
        }
        if bar.ends && self.bars.get(i + 1).is_some_and(|b| b.full > bar.full) {
            self.drums(i, &[(Inst::Swell, &[(4.0, 1.0)])])
        } else if bar.ends && bar.full >= 2 {
            let s = [(12.0, 0.45), (13.0, 0.35), (14.0, 0.6), (15.0, 0.7)].map(|x| (x.0, x.1 * loud));
            self.drums(i, &[(Inst::Snare, &s)])
        }
    }
    fn write(&mut self) {
        let count = self.bars.len();
        let seven = self.st.seven;
        match self.st.kind {
            Kind::Lofi => {
                for i in 0..count {
                    let b = self.bars[i];
                    let v = self.voiced(b.chord, true, self.root.rem_euclid(12) + 60 - 5);
                    let second = [6.0, 10.0, 7.0][i % 3];
                    for (k, p) in v.iter().enumerate() {
                        self.put(Inst::Electric, i, k as f32 * 0.12, second - 1.0, *p, 0.55, -0.2 + 0.13 * k as f32);
                        self.put(Inst::Electric, i, second, 15.0 - second, *p, 0.42, -0.2 + 0.13 * k as f32)
                    }
                    let low = self.bass(b.chord);
                    if b.full >= 1 {
                        self.put(Inst::Bass, i, 0.0, 5.5, low, 0.8, 0.0);
                        self.put(Inst::Bass, i, 10.0, 4.5, low + if b.of_four == 3 { 7 } else { 0 }, 0.65, 0.0)
                    }
                    if b.full >= 2 {
                        self.drums(i, &[(Inst::Kick(0.3), &[(0.0, 0.9), (7.0, 0.35), (10.0, 0.75)]), (Inst::Snare, &[(4.0, 0.6), (12.0, 0.65)]), (Inst::Hat, &[(0.0, 0.5), (2.0, 0.35), (4.0, 0.5), (6.0, 0.35), (8.0, 0.5), (10.0, 0.35), (12.0, 0.5), (14.0, 0.4), (15.0, 0.2)])]);
                        if b.full >= 3 {
                            self.drums(i, &[(Inst::Rim, &[(3.0, 0.3), (11.0, 0.25)])])
                        }
                    }
                }
                self.tune(Inst::Guitar(0.7), 62, 2, 0.85, true, None)
            }
            Kind::Piano => {
                for i in 0..count {
                    let b = self.bars[i];
                    let low = self.bass(b.chord) + 12;
                    let v = self.voiced(b.chord, false, 60);
                    // the left hand goes up and down the chord
                    let hand = [low, v[0], v[1 % v.len()], v[v.len() - 1], v[1 % v.len()], v[0], v[1 % v.len()], v[v.len() - 1]];
                    for (k, p) in hand.iter().enumerate().take(if b.full == 0 { 4 } else { 8 }) {
                        let wide = if b.full == 0 { 4.0 } else { 2.0 };
                        self.put(Inst::Piano, i, k as f32 * wide, 7.0, *p, if k == 0 { 0.6 } else { 0.4 }, -0.25 + 0.06 * k as f32)
                    }
                    if b.full >= 2 {
                        self.put(Inst::Piano, i, 0.0, 15.0, low - 12, 0.5, -0.2);
                        for (k, p) in v.iter().enumerate() {
                            self.put(Inst::Pad(900.0), i, 0.0, 16.0, *p, 0.8, -0.5 + 0.5 * k as f32)
                        }
                    }
                    if b.full >= 3 {
                        for (k, p) in v.iter().enumerate() {
                            self.put(Inst::Strings(1800.0), i, 0.0, 16.0, *p + 12, 0.7, 0.6 - 0.5 * k as f32)
                        }
                        self.put(Inst::Bass, i, 0.0, 15.0, low - 12, 0.45, 0.0)
                    }
                }
                self.tune(Inst::Piano, 69, 1, 0.75, true, None)
            }
            Kind::Upbeat => {
                for i in 0..count {
                    let b = self.bars[i];
                    let v = self.voiced(b.chord, seven, 64);
                    let low = self.bass(b.chord);
                    let stabs: &[f32] = if b.full == 0 { &[0.0, 8.0] } else { &[0.0, 3.0, 6.0, 8.0, 11.0, 14.0] };
                    for s in stabs {
                        for (k, p) in v.iter().enumerate() {
                            self.put(Inst::Guitar(0.9), i, *s + k as f32 * 0.06, 2.2, *p, if *s == 0.0 { 0.75 } else { 0.5 }, -0.4 + 0.15 * k as f32)
                        }
                    }
                    for (k, p) in v.iter().enumerate() {
                        self.put(Inst::Pad(1500.0), i, 0.0, 16.0, *p - 12, 0.55 + 0.15 * b.full as f32, 0.6 - 0.6 * k as f32)
                    }
                    if b.full >= 1 {
                        for k in 0..8 {
                            self.put(Inst::Bass, i, k as f32 * 2.0, 1.6, low + if k == 7 && b.of_four == 3 { 7 } else { 0 }, if k % 2 == 0 { 0.85 } else { 0.6 }, 0.0)
                        }
                        self.drums(i, &[(Inst::Hat, &[(2.0, 0.7), (6.0, 0.7), (10.0, 0.7), (14.0, 0.7)])])
                    }
                    if b.full >= 2 {
                        self.drums(i, &[(Inst::Kick(0.9), &[(0.0, 1.0), (4.0, 0.95), (8.0, 1.0), (12.0, 0.95)]), (Inst::Clap, &[(4.0, 0.8), (12.0, 0.85)])])
                    }
                    if b.full >= 3 {
                        self.drums(i, &[(Inst::Shaker, &[(0.0, 0.5), (1.0, 0.3), (2.0, 0.5), (3.0, 0.3), (4.0, 0.5), (5.0, 0.3), (6.0, 0.5), (7.0, 0.3), (8.0, 0.5), (9.0, 0.3), (10.0, 0.5), (11.0, 0.3), (12.0, 0.5), (13.0, 0.3), (14.0, 0.5), (15.0, 0.35)]), (Inst::Open, &[(14.0, 0.5)])])
                    }
                    self.turns(i, 0.8)
                }
                self.tune(Inst::Marimba, 69, 2, 0.8, false, Some(Inst::Bell))
            }
            Kind::Travel => {
                for i in 0..count {
                    let b = self.bars[i];
                    let v = self.voiced(b.chord, false, 66);
                    let low = self.bass(b.chord);
                    let strums: &[(f32, bool, f32)] = if b.full == 0 { &[(0.0, true, 0.7), (8.0, true, 0.55)] } else { &[(0.0, true, 0.8), (4.0, true, 0.6), (6.0, false, 0.5), (10.0, false, 0.55), (12.0, true, 0.65), (14.0, false, 0.5)] };
                    let four: Vec<i32> = v.iter().copied().chain(v.first().map(|p| p + 12)).collect();
                    for (s, down, l) in strums {
                        for k in 0..four.len() {
                            let p = if *down { four[k] } else { four[four.len() - 1 - k] };
                            self.put(Inst::Guitar(0.8), i, *s + k as f32 * 0.14, 3.0, p, *l, -0.3)
                        }
                    }
                    if b.full >= 1 {
                        self.put(Inst::Bass, i, 0.0, 5.0, low, 0.8, 0.0);
                        self.put(Inst::Bass, i, 6.0, 2.0, low, 0.55, 0.0);
                        self.put(Inst::Bass, i, 8.0, 5.0, low + 7, 0.7, 0.0);
                        self.drums(i, &[(Inst::Shaker, &[(0.0, 0.6), (2.0, 0.4), (4.0, 0.7), (6.0, 0.4), (8.0, 0.6), (10.0, 0.4), (12.0, 0.7), (14.0, 0.45)])])
                    }
                    if b.full >= 2 {
                        self.drums(i, &[(Inst::Kick(0.6), &[(0.0, 0.9), (8.0, 0.85), (11.0, 0.4)]), (Inst::Rim, &[(4.0, 0.7), (12.0, 0.7)])])
                    }
                    if b.full >= 3 {
                        self.drums(i, &[(Inst::Clap, &[(4.0, 0.5), (12.0, 0.55)]), (Inst::Hat, &[(2.0, 0.5), (6.0, 0.5), (10.0, 0.5), (14.0, 0.5)])]);
                        for (k, p) in v.iter().enumerate() {
                            self.put(Inst::Pad(1200.0), i, 0.0, 16.0, *p - 12, 0.6, 0.5 - 0.5 * k as f32)
                        }
                    }
                    self.turns(i, 0.6)
                }
                self.tune(Inst::Marimba, 67, 2, 0.75, false, Some(Inst::Whistle))
            }
            Kind::Cinematic => {
                for i in 0..count {
                    let b = self.bars[i];
                    let v = self.voiced(b.chord, false, 57);
                    let low = self.bass(b.chord);
                    let grow = (i as f32 + 1.0) / count as f32;
                    for (k, p) in v.iter().enumerate() {
                        self.put(Inst::Pad(700.0 + 1300.0 * grow), i, 0.0, 16.0, *p, 0.9, -0.5 + 0.5 * k as f32);
                        if b.full >= 2 {
                            self.put(Inst::Strings(1800.0 + 2600.0 * grow), i, 0.0, 16.0, *p + 12, 0.55 + 0.35 * grow, 0.6 - 0.6 * k as f32)
                        }
                    }
                    self.put(Inst::Strings(500.0), i, 0.0, 16.0, low + 12, 0.9, 0.0);
                    // a figure that does not stop
                    if b.full >= 1 {
                        for k in 0..8 {
                            let p = v[[0, 2, 1, 2][k % 4] % v.len()] + 12;
                            self.put(Inst::Piano, i, k as f32 * 2.0, 2.5, p, if k % 4 == 0 { 0.6 } else { 0.4 }, if k % 2 == 0 { -0.3 } else { 0.3 })
                        }
                        self.put(Inst::Bass, i, 0.0, 15.0, low, 0.6, 0.0)
                    }
                    if b.full >= 2 {
                        self.drums(i, &[(Inst::Tom, &[(0.0, 0.9), (6.0, 0.5), (8.0, 0.75), (14.0, 0.55)])])
                    }
                    if b.full >= 3 {
                        self.drums(i, &[(Inst::Tom, &[(3.0, 0.4), (10.0, 0.5), (11.0, 0.45), (15.0, 0.5)]), (Inst::Kick(0.4), &[(0.0, 0.9), (8.0, 0.8)]), (Inst::Snare, &[(4.0, 0.35), (12.0, 0.4)])])
                    }
                    self.turns(i, 0.5)
                }
                self.tune(Inst::Strings(2600.0), 67, 3, 0.9, true, None)
            }
            Kind::Ambient => {
                for i in (0..count).step_by(2) {
                    let b = self.bars[i];
                    let long = 16.0 * 2f32.min((count - i) as f32);
                    let v = self.voiced(b.chord, true, 58);
                    for (k, p) in v.iter().enumerate() {
                        let side = -0.7 + 1.4 * k as f32 / (v.len() - 1).max(1) as f32;
                        self.put(Inst::Pad(1000.0 + 500.0 * b.full as f32), i, k as f32 * 2.0, long - k as f32, *p, 0.9, side)
                    }
                    self.put(Inst::Pad(300.0), i, 0.0, long, self.bass(b.chord) + 12, 1.0, 0.0);
                    // bells, here and there
                    for _ in 0..(1 + b.full as usize) {
                        let s = (self.c.part() * long * 0.8).round();
                        let d = b.chord + [0, 2, 4, 7, 9][self.c.next() as usize % 5];
                        let p = self.root + self.scale(d) + 24;
                        let side = self.c.between(-0.7, 0.7);
                        let l = self.c.between(0.35, 0.7);
                        self.put(Inst::Bell, i, s, 4.0, p, l, side)
                    }
                }
                self.tune(Inst::Piano, 69, 2, 0.4, true, None)
            }
            Kind::Tech => {
                for i in 0..count {
                    let b = self.bars[i];
                    let v = self.voiced(b.chord, false, 62);
                    let low = self.bass(b.chord);
                    let open = 1500.0 + 1500.0 * b.full as f32;
                    for k in 0..16 {
                        let p = v[[0, 1, 2, 1, 2, 0, 1, 2][k % 8] % v.len()] + if k % 16 >= 12 { 12 } else { 0 };
                        self.put(Inst::Arp(open), i, k as f32, 0.9, p, if k % 4 == 0 { 0.85 } else { 0.55 }, if k % 2 == 0 { -0.35 } else { 0.35 })
                    }
                    if b.full >= 1 {
                        for k in 0..8 {
                            self.put(Inst::Synth, i, k as f32 * 2.0, 1.5, low, if k % 2 == 1 { 0.85 } else { 0.6 }, 0.0)
                        }
                        self.drums(i, &[(Inst::Hat, &[(2.0, 0.5), (6.0, 0.5), (10.0, 0.5), (14.0, 0.5)])])
                    }
                    if b.full >= 2 {
                        self.drums(i, &[(Inst::Kick(1.0), &[(0.0, 1.0), (4.0, 1.0), (8.0, 1.0), (12.0, 1.0)]), (Inst::Clap, &[(4.0, 0.6), (12.0, 0.6)])]);
                        for (k, p) in v.iter().enumerate() {
                            self.put(Inst::Pad(1100.0), i, 0.0, 16.0, *p - 12, 0.7, 0.6 - 0.6 * k as f32)
                        }
                    }
                    if b.full >= 3 {
                        self.drums(i, &[(Inst::Hat, &[(0.0, 0.16), (1.0, 0.16), (3.0, 0.2), (4.0, 0.16), (5.0, 0.16), (7.0, 0.2), (8.0, 0.16), (9.0, 0.16), (11.0, 0.2), (12.0, 0.16), (13.0, 0.16), (15.0, 0.24)]), (Inst::Open, &[(6.0, 0.4), (14.0, 0.5)])])
                    }
                    self.turns(i, 0.7)
                }
                self.tune(Inst::Bell, 72, 3, 0.6, true, None)
            }
        }
        self.last(count)
    }
    /// The chord that everything ends with.
    fn last(&mut self, bar: usize) {
        let tail = (self.st.tail / self.step).max(8.0);
        let (v, low) = (self.voiced(0, false, 60), self.bass(0));
        let inst = match self.st.kind { Kind::Lofi => Inst::Electric, Kind::Piano | Kind::Cinematic => Inst::Piano, Kind::Upbeat | Kind::Travel => Inst::Guitar(0.8), Kind::Ambient => Inst::Pad(700.0), Kind::Tech => Inst::Pad(1400.0) };
        for (k, p) in v.iter().chain(v.first().map(|p| p + 12).iter()).enumerate() {
            self.put(inst, bar, k as f32 * 0.1, tail * 0.7, *p, 0.7, -0.3 + 0.2 * k as f32);
            if matches!(self.st.kind, Kind::Cinematic | Kind::Piano) {
                self.put(Inst::Strings(1600.0), bar, 0.0, tail * 0.4, *p, 0.7, 0.4 - 0.25 * k as f32)
            }
        }
        if self.st.kind != Kind::Ambient {
            self.put(Inst::Bass, bar, 0.0, tail * 0.5, low, 0.75, 0.0);
        }
        match self.st.kind {
            Kind::Upbeat | Kind::Tech => self.drums(bar, &[(Inst::Kick(0.9), &[(0.0, 1.0)]), (Inst::Crash, &[(0.0, 0.9)])]),
            Kind::Travel => self.drums(bar, &[(Inst::Kick(0.6), &[(0.0, 0.9)]), (Inst::Shaker, &[(0.0, 0.6)])]),
            Kind::Cinematic => self.drums(bar, &[(Inst::Tom, &[(0.0, 1.0)]), (Inst::Kick(0.5), &[(0.0, 1.0)]), (Inst::Crash, &[(0.0, 0.8)])]),
            _ => {}
        }
    }
}
/// How full each bar is: it begins with little, has parts that differ, and ends with less, or (what grows) with the most.
fn form(bars: usize, grows: bool) -> Vec<u8> {
    if bars <= 4 {
        return vec![2; bars];
    }
    let intro = if bars >= 24 { 4 } else if bars >= 10 { 2 } else { 1 };
    let outro = if bars >= 24 { 4 } else if bars >= 12 { 2 } else { 1 };
    (0..bars).map(|i| {
        if grows {
            return (i * 4 / bars).min(3) as u8;
        }
        if i < intro {
            return (i * 2 >= intro && intro > 1) as u8;
        }
        if i >= bars - outro {
            return 1;
        }
        // eight bars of each
        let k = (i - intro) / 8;
        let near = bars - outro - i <= 8;
        match k % 3 { _ if near && bars >= 20 => 3, 0 => 2, 1 => 3, _ if (i - intro) % 8 < 4 => 1, _ => 2 }
    }).collect()
}
/// The notes of a piece, its tempo, and how long its last chord rings.
fn written(st: &'static Style, secs: f32, seed: u32, bpm: Option<f32>) -> (Writer<'static>, f32, f32) {
    let mut c = Chance(seed.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995 | 1);
    (0..8).for_each(|_| drop(c.next()));
    let tail = st.tail.min(secs * 0.3);
    // as many bars as fit, at about the tempo of the style
    let want = bpm.unwrap_or(st.bpm).clamp(40.0, 200.0);
    let bar = 240.0 / want;
    let body = secs - tail;
    let bars = match bpm { Some(_) => (body / bar).floor(), None => (body / bar).round() }.max(1.0) as usize;
    let tempo = match bpm { Some(_) => want, None => (bars as f32 * 240.0 / body).clamp(want * 0.8, want * 1.25) };
    let step = 15.0 / tempo;
    let root = 48 + [5, 7, 0, 2, 10, 9, 3][c.next() as usize % 7] - if st.minor { 3 } else { 0 };
    let progs = [st.progs[c.next() as usize % st.progs.len()], st.progs[c.next() as usize % st.progs.len()]];
    let full = form(bars, st.kind == Kind::Cinematic);
    let list: Vec<Bar> = (0..bars).map(|i| Bar { full: full[i], chord: progs[(full[i] == 3) as usize][i % 4], of_four: i % 4, begins: i == 0 || full[i] != full[i - 1], ends: i + 1 == bars || full[i] != full[i + 1] }).collect();
    let mut w = Writer { st, notes: vec![], c, step, swing: if st.kind == Kind::Lofi { 0.32 } else { 0.0 }, root, bars: list };
    w.write();
    (w, tempo, tail)
}
/// A piece of this style that is `secs` long, to the sample. `seed`: another number is another piece. `bpm`: a tempo, where one is wanted.
pub fn compose(st: &'static Style, secs: f32, seed: u32, bpm: Option<f32>) -> Piece {
    let secs = secs.clamp(LENGTHS.0, LENGTHS.1);
    let (w, tempo, tail) = written(st, secs, seed, bpm);
    let (step, bars, root) = (w.step, w.bars.len(), w.root);
    let len = (secs * R).round() as usize;
    let (mut music, mut drums, mut send) = (vec![[0f32; 2]; len], vec![[0f32; 2]; len], vec![[0f32; 2]; len]);
    for some in w.notes.chunks(96) {
        let made: Vec<Vec<f32>> = some.par_iter().map(played).collect();
        for (v, x) in some.iter().zip(made) {
            let at = (v.at * R) as usize;
            let (gain, wet) = v.inst.level();
            let l = pan(gain, v.side);
            let to = if v.inst.drum() { &mut drums } else { &mut music };
            for (i, s) in x.iter().enumerate().take(len.saturating_sub(at)) {
                for c in 0..2 {
                    to[at + i][c] += s * l[c];
                    send[at + i][c] += s * l[c] * wet
                }
            }
        }
    }
    // (with a kick on every beat the rest gives way to it)
    if matches!(st.kind, Kind::Upbeat | Kind::Tech) {
        for v in w.notes.iter().filter(|v| matches!(v.inst, Inst::Kick(_))) {
            let at = (v.at * R) as usize;
            for i in 0..n(0.22) {
                if let Some(x) = music.get_mut(at + i) {
                    let g = 1.0 - 0.4 * (1.0 - i as f32 / n(0.22) as f32);
                    *x = x.map(|a| a * g)
                }
            }
        }
    }
    let wet = room(&send, st.room.0, st.room.1, st.room.2, 0.0);
    let mut x: Vec<[f32; 2]> = (0..len).map(|i| [0, 1].map(|k| music[i][k] + drums[i][k] + wet[i][k] - send[i][k])).collect();
    drop((music, drums, send, wet));
    if st.kind == Kind::Lofi {
        old(&mut x, seed)
    }
    mastered(&mut x, tail);
    let last = bars as f32 * 4.0;
    let beats = (0..=last as usize).map(|b| b as f32 * step * 4.0).filter(|t| *t < secs).collect();
    Piece { x, bpm: tempo, key: format!("{} {}", NAMES[root.rem_euclid(12) as usize], if st.minor { "minor" } else { "major" }), bars, beats }
}
/// What each instrument has in a piece, for whoever tunes it: its name and its part of all the power.
#[doc(hidden)]
pub fn balance(st: &'static Style, secs: f32, seed: u32) -> Vec<(String, f32)> {
    let mut all: std::collections::BTreeMap<String, f32> = Default::default();
    for v in written(st, secs, seed, None).0.notes {
        let g = v.inst.level().0;
        let name = format!("{:?}", v.inst).split('(').next().unwrap_or("").to_string();
        *all.entry(name).or_default() += played(&v).iter().map(|x| x * x * g * g).sum::<f32>()
    }
    let sum: f32 = all.values().sum();
    all.into_iter().map(|(k, v)| (k, 10.0 * (v / sum).log10())).collect()
}
/// As from a record: no highs, a little dust.
fn old(x: &mut [[f32; 2]], seed: u32) {
    let mut c = Chance(seed ^ 0x1f83_d9ab | 1);
    let mut f = [[Filter::default(); 2]; 2];
    let mut pink = Pink::default();
    let mut click = 0f32;
    for v in x.iter_mut() {
        if c.part() < 5.0 / R {
            click = c.between(-0.02, 0.02)
        }
        let dust = pink.next(&mut c) * 0.0016 + click;
        click *= 0.6;
        for k in 0..2 {
            let y = f[0][k].run(v[k], 7200.0, 0.7)[0];
            v[k] = f[1][k].run(y, 45.0, 0.7)[2] + dust
        }
    }
}
/// As loud as music under films is, without anything that is too loud, and at rest at its end.
fn mastered(x: &mut [[f32; 2]], tail: f32) {
    let mut f = [Filter::default(); 2];
    for v in x.iter_mut() {
        for k in 0..2 {
            v[k] = f[k].run(v[k], 30.0, 0.7)[2]
        }
    }
    // (both sides are alike loud)
    let side = |k: usize, x: &[[f32; 2]]| x.iter().map(|v| v[k] * v[k]).sum::<f32>().max(1e-9);
    let tilt = (side(0, x) / side(1, x)).sqrt().clamp(0.6, 1.6).sqrt();
    x.iter_mut().for_each(|v| *v = [v[0] / tilt, v[1] * tilt]);
    let mut m = crate::loudness::Loudness::stereo(R as f64);
    let (l, r): (Vec<f32>, Vec<f32>) = x.iter().map(|v| (v[0], v[1])).unzip();
    m.push(&[&l, &r]);
    let now = m.stats().integrated;
    let g = if now.is_finite() && now > -70.0 { 10f32.powf((-16.0 - now) / 20.0) } else { 1.0 };
    for v in x.iter_mut() {
        // (up to three quarters as it is, then softer)
        *v = v.map(|a| { let a = a * g; if a.abs() < 0.6 { a } else { a.signum() * (0.6 + 0.29 * ((a.abs() - 0.6) / 0.29).tanh()) } })
    }
    let end = n((tail * 0.6).max(0.3)).min(x.len());
    let len = x.len();
    for i in 0..end {
        let t = i as f32 / end as f32;
        x[len - 1 - i] = x[len - 1 - i].map(|a| a * t * t * (3.0 - 2.0 * t))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn peak(x: &[[f32; 2]]) -> f32 {
        x.iter().flatten().fold(0.0, |a, v| a.max(v.abs()))
    }
    fn power(x: &[[f32; 2]]) -> f32 {
        x.iter().flatten().map(|v| v * v).sum::<f32>() / (2 * x.len()).max(1) as f32
    }
    /// Every style at many lengths: as long as it was asked for, as loud as the others, nothing too loud, no hole in it, at rest at its end; the same twice, and another one for another number.
    #[test]
    fn pieces_are_whole() {
        for st in STYLES {
            for (secs, seed) in [(6.0, 1), (15.0, 2), (31.3, 3), (60.0, 4), (95.0, 5)] {
                let p = compose(st, secs, seed, None);
                assert_eq!(p.x.len(), (secs * R).round() as usize, "{}", st.id);
                assert!(p.x.iter().flatten().all(|v| v.is_finite()), "{}", st.id);
                let (l, r): (Vec<f32>, Vec<f32>) = p.x.iter().map(|v| (v[0], v[1])).unzip();
                let mut m = crate::loudness::Loudness::stereo(R as f64);
                m.push(&[&l, &r]);
                let loud = m.stats().integrated;
                assert!((loud + 16.0).abs() < 1.5, "{} {secs}: {loud} LUFS", st.id);
                assert!(peak(&p.x) < 0.9 && peak(&p.x) > 0.15, "{} {secs}: peak {}", st.id, peak(&p.x));
                assert!(peak(&p.x[p.x.len() - 480..]) < 0.01, "{} {secs}: it stops all at once", st.id);
                // left and right are alike loud
                let (a, b) = (l.iter().map(|v| v * v).sum::<f32>(), r.iter().map(|v| v * v).sum::<f32>());
                assert!((a / b - 1.0).abs() < 0.35, "{} {secs}: {}", st.id, a / b);
                // no second is silent until the last chord rings out
                let body = ((secs - st.tail.min(secs * 0.3)) * R) as usize;
                for (i, s) in p.x[..body].chunks(RATE as usize).enumerate().filter(|s| s.1.len() > RATE as usize / 2) {
                    assert!(power(s).sqrt() > 0.004, "{} {secs}: second {i} has {}", st.id, power(s).sqrt())
                }
                assert!((p.bpm / st.bpm).ln().abs() < 0.26, "{} {secs}: {} bpm", st.id, p.bpm);
                assert!(p.beats.len() > 3 && p.beats.windows(2).all(|w| ((w[1] - w[0]) - 60.0 / p.bpm).abs() < 1e-3));
                // the last beat is the chord that rings
                assert!((p.beats.last().unwrap() + st.tail.min(secs * 0.3) - secs).abs() < 60.0 / p.bpm * 4.0 + 0.05, "{} {secs}", st.id);
            }
            let (a, b, c) = (compose(st, 12.0, 7, None), compose(st, 12.0, 7, None), compose(st, 12.0, 8, None));
            assert!(a.x == b.x && a.x != c.x, "{}", st.id);
            let t = compose(st, 20.0, 1, Some(100.0));
            assert_eq!(t.bpm, 100.0);
        }
    }
    /// Ten pieces of a style are in several keys, with several chords.
    #[test]
    fn no_piece_is_like_the_one_before() {
        for st in STYLES {
            let all: Vec<(i32, Vec<i32>)> = (1..=10).map(|seed| { let w = written(st, 40.0, seed, None).0; (w.root, w.bars.iter().map(|b| b.chord).collect()) }).collect();
            let keys: std::collections::BTreeSet<i32> = all.iter().map(|x| x.0).collect();
            let chords: std::collections::BTreeSet<&Vec<i32>> = all.iter().map(|x| &x.1).collect();
            assert!(keys.len() >= 4 && chords.len() >= 3, "{}: {keys:?} {chords:?}", st.id)
        }
    }
    #[test]
    fn it_begins_with_little_and_has_parts() {
        for bars in 1..80 {
            for grows in [false, true] {
                let f = form(bars, grows);
                assert_eq!(f.len(), bars);
                assert!(f.iter().all(|v| *v <= 3));
                if bars >= 16 {
                    assert!(f.contains(&3) && f[0] <= 1, "{bars} {f:?}")
                }
            }
        }
    }
}
