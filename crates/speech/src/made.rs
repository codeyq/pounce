//! Voices that a person gave (aud-voice-tools): text said by a voice that is made of recorded sounds, and a voice turned into another one. Plain arithmetic on
//! samples, the same input gives the same output. What the numbers are is the package's form (`pn_vision::forms::Form`); they come here as floats.
use pn_audio::dsp::fft::RealFft;
use pn_audio::dsp::math::hann;
use pn_audio::dsp::wsola::Wsola;
use pn_audio::dsp::{Block, Q};
use pn_audio::live::LiveSet;
use pn_base::*;

/// A voice made of sounds: each said by some letters (`units`), with its samples one after the other (`lengths`).
pub struct Units<'a> {
    pub rate: u32,
    pub units: &'a [String],
    pub lengths: &'a [u32],
    pub samples: &'a [f32],
}
/// What was said, and the letters that the voice has no sound for (they are left out).
#[derive(Clone, Debug, PartialEq)]
pub struct Spoken {
    pub rate: u32,
    pub samples: Vec<f32>,
    pub unsaid: Vec<char>,
}
/// Pauses, in seconds: between words, after a comma, after a sentence.
const WORD: f64 = 0.09;
const COMMA: f64 = 0.25;
const SENTENCE: f64 = 0.45;
/// Where two sounds of a word meet they go over into each other, so long.
const JOIN: f64 = 0.004;
/// Text said by a voice of sounds: the longest sound that the letters begin with, one after the other; spaces and marks are pauses.
pub fn of_units(text: &str, v: &Units) -> Spoken {
    let mut at = vec![0usize];
    for n in v.lengths {
        at.push(at.last().copied().unwrap_or(0) + *n as usize)
    }
    let rate = v.rate as f64;
    let join = (JOIN * rate) as usize;
    let (mut out, mut unsaid) = (Vec::<f32>::new(), Vec::<char>::new());
    let letters: Vec<char> = text.to_lowercase().chars().collect();
    let longest = v.units.iter().map(|u| u.chars().count()).max().unwrap_or(1);
    let mut i = 0;
    // (a sound that follows one of the same word goes over into it)
    let mut in_word = false;
    while i < letters.len() {
        let c = letters[i];
        let pause = match c {
            '.' | '!' | '?' | '\n' | '。' | '！' | '？' => Some(SENTENCE),
            ',' | ';' | ':' | '，' | '；' | '：' => Some(COMMA),
            c if c.is_whitespace() || c == '-' => Some(WORD),
            _ => None,
        };
        if let Some(p) = pause {
            out.extend(std::iter::repeat_n(0.0, (p * rate) as usize));
            (in_word, i) = (false, i + 1);
            continue;
        }
        let found = (1..=longest.min(letters.len() - i)).rev().find_map(|n| {
            let s: String = letters[i..i + n].iter().collect();
            v.units.iter().position(|u| *u == s).map(|k| (k, n))
        });
        let Some((k, n)) = found else {
            if !c.is_ascii_punctuation() && !unsaid.contains(&c) {
                unsaid.push(c)
            }
            i += 1;
            continue;
        };
        let sound = &v.samples[at[k]..at[k + 1]];
        let j = if in_word { join.min(sound.len()).min(out.len()) } else { 0 };
        let start = out.len() - j;
        for (q, x) in sound.iter().enumerate() {
            if q < j {
                let w = (q as f32 + 0.5) / j as f32;
                out[start + q] = out[start + q] * (1.0 - w) + x * w
            } else {
                out.push(*x)
            }
        }
        (in_word, i) = (true, i + n);
    }
    // (silence at the end is no part of it)
    while out.last().is_some_and(|x| *x == 0.0) {
        out.pop();
    }
    Spoken { rate: v.rate, samples: out, unsaid }
}
/// The same, `speed` times as fast (1: as it is), its pitch kept.
pub fn faster(x: &[f32], rate: u32, speed: f64) -> Vec<f32> {
    if (speed - 1.0).abs() < 1e-6 || x.is_empty() {
        return x.to_vec();
    }
    let n = (x.len() as f64 / speed).round() as usize;
    let mut w = Wsola::new(rate as f64);
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    let mut at = 0usize;
    w.process(speed, &mut l, &mut r, &mut |a: &mut [f32], b: &mut [f32]| {
        for (k, (p, q)) in a.iter_mut().zip(b.iter_mut()).enumerate() {
            let v = x.get(at + k).copied().unwrap_or(0.0);
            (*p, *q) = (v, v)
        }
        at += a.len()
    });
    l
}
/// The same, `semitones` higher (below 0: lower), as long as it was; with `formants` the colour of the voice stays where it was.
pub fn pitched(x: &[f32], rate: u32, semitones: f32, formants: bool) -> Result<Vec<f32>> {
    if semitones == 0.0 || x.is_empty() {
        return Ok(x.to_vec());
    }
    let s = pn_model::schemas::audio_fx("pitch_shift").context("no pitch shift")?;
    let mut p = pn_model::ParamSet::default();
    p.set_f(s, "semitones", semitones.clamp(-24.0, 24.0))?;
    p.set_json(s, "formant", &serde_json::json!(formants), None)?;
    let (mut fx, s) = pn_audio::fx::create("pitch_shift", rate as f64, &p).context("no pitch shift")?;
    let live = LiveSet::new(s, &p, rate as f64);
    let late = fx.latency();
    let ctx = |at: i64| pn_audio::fx::FxCtx { p: &live, rate: rate as f64, sample: at, clock: at, local: at, key: None };
    fx.reset(&ctx(0));
    let mut out = Vec::with_capacity(x.len() + late + Q);
    let mut at = 0usize;
    while out.len() < x.len() + late {
        let mut b = Block::ZERO;
        for k in 0..Q {
            let v = x.get(at + k).copied().unwrap_or(0.0);
            (b.ch[0][k], b.ch[1][k]) = (v, v)
        }
        fx.process(&mut b, &ctx(at as i64));
        out.extend_from_slice(&b.ch[0]);
        at += Q
    }
    Ok(out[late..late + x.len()].to_vec())
}
/// A voice that another one is turned into: how its spectrum lies (a map of the levels of `bands` bands, in natural logarithms of their energy: `matrix` row
/// by row, then what is added), and how much higher it is.
pub struct Voice<'a> {
    pub bands: usize,
    pub matrix: &'a [f32],
    pub added: &'a [f32],
    pub semitones: f32,
}
/// The bands, from so low to so high, at even steps of pitch.
pub const LOWEST: f64 = 80.0;
pub const HIGHEST: f64 = 8000.0;
/// Of the spectrum: samples of a frame (at 48 kHz 21 ms) and the step between frames.
const FRAME: usize = 1024;
const HOP: usize = 256;
/// What a band is made louder or quieter by, at most (energy, as a factor of amplitude).
const MOST_UP: f32 = 16.0;
const MOST_DOWN: f32 = 0.01;
/// A frame quieter than this (-90 dBFS of energy over the frame) is left as it is: there is no voice to map.
const QUIET: f64 = 1e-9;
/// A recording of a voice in another voice: frame by frame, the levels of its bands go where the map takes them, then it is made higher or lower with its
/// formants kept (they are what the map has made them).
pub fn convert(x: &[f32], rate: u32, v: &Voice, cancelled: &dyn Fn() -> bool) -> Result<Vec<f32>> {
    let b = v.bands;
    ensure!(b >= 1 && v.matrix.len() == b * b && v.added.len() == b, "the voice is not whole");
    ensure!(!x.is_empty(), "there is no sound to turn into another voice");
    let bins = FRAME / 2 + 1;
    let hz = |k: usize| k as f64 * rate as f64 / FRAME as f64;
    // the band of every bin, and where between the middles of two bands it lies (for gains that go over smoothly)
    let place = |f: f64| ((f.max(LOWEST).min(HIGHEST) / LOWEST).ln() / (HIGHEST / LOWEST).ln() * b as f64).clamp(0.0, b as f64 - 1e-9);
    let band: Vec<usize> = (0..bins).map(|k| place(hz(k)) as usize).collect();
    let between: Vec<(usize, usize, f32)> = (0..bins)
        .map(|k| {
            let p = (place(hz(k)) - 0.5).clamp(0.0, b as f64 - 1.0);
            let lo = p.floor() as usize;
            (lo, (lo + 1).min(b - 1), (p - lo as f64) as f32)
        })
        .collect();
    let win: Vec<f32> = (0..FRAME).map(|i| hann(i, FRAME) as f32).collect();
    // what the windows add up to over the frames: Hann on the way in and out, a step of a quarter of a frame, 3/8 x 4
    let norm = 1.0 / 1.5;
    let mut fft = RealFft::<f32>::new(FRAME);
    let (mut re, mut im, mut frame, mut back) = (vec![0.0; bins], vec![0.0; bins], vec![0.0f32; FRAME], vec![0.0f32; FRAME]);
    let n = x.len();
    let mut out = vec![0.0f32; n + FRAME];
    let mut start: i64 = -(FRAME as i64) + HOP as i64;
    let (mut e, mut gains) = (vec![0.0f64; b], vec![1.0f32; b]);
    while start < n as i64 {
        if (start / HOP as i64) % 256 == 0 {
            ensure!(!cancelled(), "cancelled; no voice was changed");
        }
        for (i, f) in frame.iter_mut().enumerate() {
            let at = start + i as i64;
            *f = if at >= 0 && (at as usize) < n { x[at as usize] * win[i] } else { 0.0 }
        }
        fft.forward(&frame, &mut re, &mut im);
        e.iter_mut().for_each(|x| *x = 0.0);
        for k in 0..bins {
            e[band[k]] += (re[k] as f64).powi(2) + (im[k] as f64).powi(2)
        }
        let total: f64 = e.iter().sum::<f64>() / (FRAME as f64 * FRAME as f64);
        if total > QUIET {
            let l: Vec<f64> = e.iter().map(|x| (x / (FRAME as f64 * FRAME as f64) + 1e-12).ln()).collect();
            for (o, g) in gains.iter_mut().enumerate() {
                let to: f64 = (0..b).map(|i| v.matrix[o * b + i] as f64 * l[i]).sum::<f64>() + v.added[o] as f64;
                *g = (((to - l[o]) / 2.0).exp() as f32).clamp(MOST_DOWN, MOST_UP)
            }
        } else {
            gains.iter_mut().for_each(|g| *g = 1.0)
        }
        for k in 0..bins {
            let (lo, hi, w) = between[k];
            let g = gains[lo] * (1.0 - w) + gains[hi] * w;
            (re[k], im[k]) = (re[k] * g, im[k] * g)
        }
        fft.inverse(&re, &im, &mut back);
        for (i, y) in back.iter().enumerate() {
            let at = start + i as i64;
            if at >= 0 && (at as usize) < out.len() {
                out[at as usize] += y * win[i] * norm
            }
        }
        start += HOP as i64
    }
    out.truncate(n);
    pitched(&out, rate, v.semitones, true)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tone(f: f64, rate: u32, secs: f64, a: f32) -> Vec<f32> {
        (0..(secs * rate as f64) as usize).map(|i| a * (std::f64::consts::TAU * f * i as f64 / rate as f64).sin() as f32).collect()
    }
    /// The map of a voice that changes nothing gives the sound back as it was, but for the rounding of floats.
    #[test]
    fn a_voice_that_maps_nothing_changes_nothing() {
        let x: Vec<f32> = tone(220.0, 48000, 0.5, 0.3).iter().zip(tone(1310.0, 48000, 0.5, 0.1)).map(|(a, b)| a + b).collect();
        let eye: Vec<f32> = (0..64).map(|i| if i % 9 == 0 { 1.0 } else { 0.0 }).collect();
        let y = convert(&x, 48000, &Voice { bands: 8, matrix: &eye, added: &[0.0; 8], semitones: 0.0 }, &|| false).unwrap();
        let worst = x.iter().zip(&y).skip(1024).take(x.len() - 2048).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-4, "{worst}");
    }
}
