//! Who speaks: the words of one recording in groups that sound alike. Stretches of speech are described by the shape of their spectrum and their
//! pitch; the two that are most likely the same voice are put together until none are (Bayesian information criterion), or until there are as many
//! voices as somebody said; then every stretch goes to the voice it fits best.
use crate::recognise::{Ctl, Read};
use crate::timeline::SENTENCE_PAUSE;
use pn_audio::dsp::fft::RealFft;
use pn_audio::dsp::math::hann;
use pn_base::*;
use pn_model::Word;
use rayon::prelude::*;
use std::ops::Range;

/// Mel-frequency cepstrum without its first (the level), and pitch.
const CEPS: usize = 14;
const DIM: usize = CEPS + 1;
const BANDS: usize = 28;
const FRAME: usize = 512;
/// Samples per second that are looked at.
const RATE: u32 = 16000;
const HOP: usize = 160;
type Vector = [f64; DIM];

struct Extract {
    fft: RealFft<f32>,
    window: Vec<f32>,
    mel: Vec<(usize, Vec<f32>)>,
    re: Vec<f32>,
    im: Vec<f32>,
    buf: Vec<f32>,
}
impl Extract {
    fn new() -> Extract {
        let mel = |f: f64| 2595.0 * (1.0 + f / 700.0).log10();
        let hz = |m: f64| 700.0 * (10f64.powf(m / 2595.0) - 1.0);
        let (lo, hi) = (mel(90.0), mel(7200.0));
        let edge = |i: usize| hz(lo + (hi - lo) * i as f64 / (BANDS + 1) as f64) * FRAME as f64 / RATE as f64;
        let bank = (0..BANDS)
            .map(|b| {
                let (x, y, z) = (edge(b), edge(b + 1), edge(b + 2));
                let from = x.floor() as usize;
                let w = (from..=z.ceil() as usize)
                    .map(|k| (((k as f64 - x) / (y - x)).min((z - k as f64) / (z - y))).max(0.0) as f32)
                    .collect();
                (from, w)
            })
            .collect();
        let n = FRAME / 2 + 1;
        Extract {
            fft: RealFft::new(FRAME),
            window: (0..FRAME).map(|i| hann(i, FRAME) as f32).collect(),
            mel: bank,
            re: vec![0.0; n],
            im: vec![0.0; n],
            buf: vec![0.0; FRAME],
        }
    }
    /// None where nobody has a voice: consonants and noise say little about who it is.
    fn frame(&mut self, x: &[f32]) -> Option<Vector> {
        let e: f32 = x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
        if e < 1e-7 {
            return None;
        }
        // pitch by autocorrelation, 70 to 400 Hz
        let mut best = (0.0f32, 0usize);
        for lag in (RATE as usize / 400)..(RATE as usize / 70) {
            let (a, b) = (&x[..FRAME - lag], &x[lag..]);
            let (mut ab, mut aa, mut bb) = (0.0f32, 1e-9f32, 1e-9f32);
            for (p, q) in a.iter().zip(b).step_by(2) {
                ab += p * q;
                aa += p * p;
                bb += q * q
            }
            let r = ab / (aa * bb).sqrt();
            // of multiples of the period the first that is nearly as good
            if r > best.0 + 0.03 {
                best = (r, lag)
            }
        }
        if best.0 < 0.55 {
            return None;
        }
        let mut last = x[0];
        for (i, (b, v)) in self.buf.iter_mut().zip(x).enumerate() {
            *b = (v - 0.95 * last) * self.window[i];
            last = *v
        }
        self.fft.forward(&self.buf, &mut self.re, &mut self.im);
        let logs: Vec<f64> = self
            .mel
            .iter()
            .map(|(from, w)| {
                let s: f32 = w
                    .iter()
                    .enumerate()
                    .map(|(k, w)| w * (self.re[(from + k).min(FRAME / 2)].powi(2) + self.im[(from + k).min(FRAME / 2)].powi(2)))
                    .sum();
                (s as f64).max(1e-10).ln()
            })
            .collect();
        let mut v = [0.0; DIM];
        for (c, o) in v.iter_mut().take(CEPS).enumerate() {
            *o = logs
                .iter()
                .enumerate()
                .map(|(b, l)| l * (std::f64::consts::PI * (c + 1) as f64 * (b as f64 + 0.5) / BANDS as f64).cos())
                .sum::<f64>()
                / BANDS as f64
        }
        // an octave counts about as much as a formant that moves
        v[CEPS] = (RATE as f64 / best.1 as f64).ln() * 0.8;
        Some(v)
    }
}
/// Frames of one voice: how many, their mean, their scatter.
#[derive(Clone)]
struct Voice {
    n: f64,
    mean: Vector,
    scatter: Box<[[f64; DIM]; DIM]>,
    logdet: f64,
}
impl Voice {
    fn of(v: &[Vector]) -> Voice {
        let n = v.len() as f64;
        let mut mean = [0.0; DIM];
        v.iter().for_each(|x| mean.iter_mut().zip(x).for_each(|(m, x)| *m += x / n));
        let mut s = Box::new([[0.0; DIM]; DIM]);
        for x in v {
            for i in 0..DIM {
                for j in 0..DIM {
                    s[i][j] += (x[i] - mean[i]) * (x[j] - mean[j])
                }
            }
        }
        Voice { n, mean, scatter: s, logdet: 0.0 }.ready()
    }
    fn with(&self, o: &Voice) -> Voice {
        let n = self.n + o.n;
        let (p, q) = (self.n / n, o.n / n);
        let mut mean = [0.0; DIM];
        for i in 0..DIM {
            mean[i] = self.mean[i] * p + o.mean[i] * q
        }
        let mut s = self.scatter.clone();
        for i in 0..DIM {
            for j in 0..DIM {
                s[i][j] += o.scatter[i][j] + n * p * q * (self.mean[i] - o.mean[i]) * (self.mean[j] - o.mean[j])
            }
        }
        Voice { n, mean, scatter: s, logdet: 0.0 }.ready()
    }
    fn ready(mut self) -> Voice {
        self.logdet = cholesky(&self.covariance()).map_or(0.0, |l| 2.0 * (0..DIM).map(|i| l[i][i].ln()).sum::<f64>());
        self
    }
    /// With a little of a round one, so that short stretches have one too.
    fn covariance(&self) -> [[f64; DIM]; DIM] {
        let mut c = [[0.0; DIM]; DIM];
        for i in 0..DIM {
            for j in 0..DIM {
                c[i][j] = self.scatter[i][j] / self.n.max(1.0)
            }
            c[i][i] += 0.004 + 0.02 / self.n.max(1.0)
        }
        c
    }
    /// How much worse one voice explains both than two: negative = the same voice.
    fn apart(&self, o: &Voice, penalty: f64) -> f64 {
        let both = self.with(o);
        // neighbouring frames say the same: a third of them counts
        let k = 1.0 / 3.0;
        let gain = 0.5 * k * (both.n * both.logdet - self.n * self.logdet - o.n * o.logdet);
        let d = DIM as f64;
        gain - penalty * 0.5 * (d + d * (d + 1.0) / 2.0) * (k * both.n).max(2.0).ln()
    }
}
fn cholesky(a: &[[f64; DIM]; DIM]) -> Option<[[f64; DIM]; DIM]> {
    let mut l = [[0.0; DIM]; DIM];
    for i in 0..DIM {
        for j in 0..=i {
            let s: f64 = (0..j).map(|k| l[i][k] * l[j][k]).sum();
            if i == j {
                let d = a[i][i] - s;
                if d <= 0.0 {
                    return None;
                }
                l[i][i] = d.sqrt()
            } else {
                l[i][j] = (a[i][j] - s) / l[j][j]
            }
        }
    }
    Some(l)
}
/// How well frames fit a voice, mean log likelihood.
fn fits(v: &[Vector], voice: &Voice, l: &[[f64; DIM]; DIM]) -> f64 {
    let mut sum = 0.0;
    for x in v {
        let mut y = [0.0; DIM];
        for i in 0..DIM {
            let s: f64 = (0..i).map(|k| l[i][k] * y[k]).sum();
            y[i] = (x[i] - voice.mean[i] - s) / l[i][i]
        }
        sum -= 0.5 * (y.iter().map(|v| v * v).sum::<f64>() + voice.logdet)
    }
    sum / v.len().max(1) as f64
}
/// Runs of words without a pause that are taken to be of one person: at most a few seconds.
fn stretches(w: &[Word]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for i in 0..w.len() {
        let go = match out.last() {
            Some(r) => {
                let (a, b) = (&w[i - 1], &w[r.start]);
                w[i].start - a.end < SENTENCE_PAUSE / 4 && !crate::timeline::ends_sentence(&a.text) && w[i].end - b.start < Time::SECOND * 4
            }
            None => false,
        };
        match out.last_mut() {
            Some(r) if go => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}
/// The speaker of each word, counted from 1 in the order in which they begin to speak. `count`: how many there are, when somebody knows.
/// `read` and `rate` are the sound the words were heard in.
pub fn find(words: &[Word], read: Read, rate: u32, count: Option<usize>, ctl: &Ctl) -> Result<Vec<u32>> {
    let parts = stretches(words);
    let mut frames: Vec<Vec<Vector>> = vec![];
    for (i, r) in parts.iter().enumerate() {
        ctl.check()?;
        (ctl.progress)(0.8 * i as f64 / parts.len() as f64);
        let (a, b) = (words[r.start].start, words[r.end - 1].end);
        let from = a.to_scale(rate as i64);
        let x = read(from, (b.to_scale(rate as i64) - from).max(1) as usize)?;
        frames.push(features(&x, rate))
    }
    let usable: Vec<usize> = (0..parts.len()).filter(|i| frames[*i].len() >= 20).collect();
    if usable.is_empty() {
        return Ok(vec![1; words.len()]);
    }
    // put together what is alike
    let mut voices: Vec<(Voice, Vec<usize>)> = usable.iter().map(|i| (Voice::of(&frames[*i]), vec![*i])).collect();
    let penalty = 1.6;
    let mut table: Vec<Vec<f64>> =
        voices.par_iter().enumerate().map(|(i, v)| voices[..i].iter().map(|o| v.0.apart(&o.0, penalty)).collect()).collect();
    while voices.len() > count.unwrap_or(1).max(1) {
        ctl.check()?;
        let mut best = (f64::INFINITY, 0, 0);
        for (i, row) in table.iter().enumerate() {
            for (j, d) in row.iter().enumerate() {
                if *d < best.0 {
                    best = (*d, i, j)
                }
            }
        }
        let (d, i, j) = best;
        if count.is_none() && d >= 0.0 {
            break;
        }
        // j < i
        let (v, mut own) = voices.remove(i);
        table.remove(i);
        table.iter_mut().skip(i).for_each(|r| {
            r.remove(i);
        });
        voices[j].0 = voices[j].0.with(&v);
        voices[j].1.append(&mut own);
        for k in 0..voices.len() {
            if k == j {
                continue;
            }
            let x = voices[k].0.apart(&voices[j].0, penalty);
            if k > j { table[k][j] = x } else { table[j][k] = x }
        }
    }
    // a voice of hardly a second is somebody else's who coughs
    if count.is_none() {
        let total: f64 = voices.iter().map(|v| v.0.n).sum();
        let keep: Vec<bool> = voices.iter().map(|v| v.0.n >= 60.0f64.min(total * 0.1)).collect();
        if keep.iter().any(|k| *k) {
            let mut k = keep.iter();
            voices.retain(|_| k.next() == Some(&true))
        }
    }
    // everybody to the voice that fits best, twice
    let mut of: Vec<usize> = vec![0; parts.len()];
    for _ in 0..2 {
        ctl.check()?;
        let chol: Vec<_> = voices.iter().map(|v| cholesky(&v.0.covariance())).collect();
        for (i, o) in of.iter_mut().enumerate() {
            let score = |k: usize| chol[k].as_ref().map_or(f64::MIN, |l| fits(&frames[i], &voices[k].0, l));
            if !frames[i].is_empty() {
                *o = (0..voices.len()).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(0)
            } else if i > 0 {
                // nothing to hear: whoever spoke before
                *o = usize::MAX
            }
        }
        for i in 0..of.len() {
            if of[i] == usize::MAX {
                of[i] = of[i - 1]
            }
        }
        for (k, v) in voices.iter_mut().enumerate() {
            let own: Vec<Vector> = (0..parts.len()).filter(|i| of[*i] == k).flat_map(|i| frames[i].iter().copied()).collect();
            if own.len() >= 20 {
                v.0 = Voice::of(&own)
            }
        }
    }
    let mut order: Vec<usize> = vec![];
    let mut out = vec![0; words.len()];
    for (r, k) in parts.iter().zip(&of) {
        let n = order.iter().position(|o| o == k).unwrap_or_else(|| {
            order.push(*k);
            order.len() - 1
        });
        out[r.clone()].fill(n as u32 + 1)
    }
    (ctl.progress)(1.0);
    Ok(out)
}
fn features(x: &[f32], rate: u32) -> Vec<Vector> {
    // every n-th sample after a mean of n: enough for what is looked at
    let n = (rate / RATE).max(1) as usize;
    let y: Vec<f32> = if n == 1 { x.to_vec() } else { x.chunks_exact(n).map(|c| c.iter().sum::<f32>() / n as f32).collect() };
    let mut e = Extract::new();
    (0..y.len().saturating_sub(FRAME) / HOP).filter_map(|i| e.frame(&y[i * HOP..i * HOP + FRAME])).collect()
}

/// Share of the spoken time that went to the wrong speaker, with the best pairing of names.
pub fn error(truth: &[u32], found: &[u32], dur: &[f64]) -> f64 {
    let mut t: Vec<u32> = truth.to_vec();
    t.sort_unstable();
    t.dedup();
    let mut f: Vec<u32> = found.to_vec();
    f.sort_unstable();
    f.dedup();
    let with = |a: u32, b: u32| (0..truth.len()).filter(|i| truth[*i] == a && found[*i] == b).map(|i| dur[i]).sum::<f64>();
    // few names: the best pairing by trying
    fn best(t: &[u32], f: &mut Vec<u32>, with: &dyn Fn(u32, u32) -> f64) -> f64 {
        let Some((a, rest)) = t.split_first() else { return 0.0 };
        let mut b = best(rest, f, with);
        for i in 0..f.len() {
            let x = f.remove(i);
            b = b.max(with(*a, x) + best(rest, f, with));
            f.insert(i, x)
        }
        b
    }
    1.0 - best(&t, &mut f, &with) / dur.iter().sum::<f64>().max(1e-9)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A voice: pitch and how long its vocal tract is (formants scale with it), saying vowels.
    fn speak(pitch: f64, tract: f64, seconds: f64, seed: u64, rate: u32) -> Vec<f32> {
        let vowels: [[f64; 3]; 5] =
            [[730.0, 1090.0, 2440.0], [270.0, 2290.0, 3010.0], [300.0, 870.0, 2240.0], [530.0, 1840.0, 2480.0], [570.0, 840.0, 2410.0]];
        let mut rng = pn_audio::dsp::math::Rng(seed);
        let n = (seconds * rate as f64) as usize;
        let syll = rate as usize / 5;
        let mut phase = 0.0;
        let order: Vec<usize> = (0..n / syll + 2).map(|_| (rng.next_u64() % 5) as usize).collect();
        (0..n)
            .map(|i| {
                let (k, x) = (i / syll, (i % syll) as f64 / syll as f64);
                let f0 = pitch * (1.0 + 0.06 * (i as f64 / rate as f64 * 2.3).sin());
                phase += f0 / rate as f64;
                let (a, b) = (&vowels[order[k]], &vowels[order[k + 1]]);
                let m = ((x - 0.7) / 0.3).clamp(0.0, 1.0);
                let env = (x / 0.1).min((1.0 - x) / 0.08).clamp(0.15, 1.0);
                let v: f64 = (1..40)
                    .map(|h| {
                        let f = f0 * h as f64;
                        let shape: f64 = (0..3)
                            .map(|q| {
                                let c = (a[q] + (b[q] - a[q]) * m) / tract;
                                (-((f - c) / (70.0 + 40.0 * q as f64)).powi(2)).exp() / (1.0 + q as f64 * 0.7)
                            })
                            .sum();
                        (shape + 0.01) * (std::f64::consts::TAU * phase * h as f64).sin()
                    })
                    .sum();
                (v * 0.15 * env) as f32 + rng.bipolar() * 0.0006
            })
            .collect()
    }
    fn talk(voices: &[(f64, f64)], turns: &[usize], rate: u32) -> (Vec<f32>, Vec<Word>, Vec<u32>) {
        let (mut x, mut words, mut truth) = (vec![], vec![], vec![]);
        for (i, v) in turns.iter().enumerate() {
            let (p, t) = voices[*v];
            let d = 1.6 + 0.4 * (i % 4) as f64;
            let at = x.len() as f64 / rate as f64;
            x.extend(speak(p, t, d, 100 + i as u64, rate));
            x.extend(std::iter::repeat_n(0.0f32, rate as usize / 3));
            let n = (d / 0.4) as usize;
            for k in 0..n {
                words.push(Word::new(
                    Time::from_secs(at + k as f64 * d / n as f64),
                    Time::from_secs(at + (k + 1) as f64 * d / n as f64),
                    "w",
                ));
                truth.push(*v as u32 + 1)
            }
        }
        (x, words, truth)
    }
    fn der(voices: &[(f64, f64)], turns: &[usize], count: Option<usize>) -> (f64, usize) {
        let rate = 48000;
        let (x, w, truth) = talk(voices, turns, rate);
        let read = |a: i64, n: usize| Ok(x[a as usize..(a as usize + n).min(x.len())].to_vec());
        let f = find(&w, &read, rate, count, &Ctl::NONE).unwrap();
        let dur: Vec<f64> = w.iter().map(|w| w.dur().secs()).collect();
        let n = f.iter().max().copied().unwrap_or(0) as usize;
        (error(&truth, &f, &dur), n)
    }
    const FOUR: [(f64, f64); 4] = [(115.0, 1.0), (210.0, 0.86), (150.0, 1.12), (255.0, 0.95)];
    #[test]
    fn two_and_four_voices() {
        let turns = [0, 1, 0, 1, 1, 0, 1, 0, 0, 1];
        let (e, n) = der(&FOUR[..2], &turns, None);
        assert!(e <= 0.12 && n == 2, "two voices: {e:.3} {n}");
        let (e, _) = der(&FOUR[..2], &turns, Some(2));
        assert!(e <= 0.05, "two voices, known: {e:.3}");
        let turns = [0, 1, 2, 3, 1, 0, 3, 2, 2, 1, 0, 3, 1, 2];
        let (e, _) = der(&FOUR, &turns, Some(4));
        assert!(e <= 0.12, "four voices, known: {e:.3}");
        let (e, n) = der(&FOUR, &turns, None);
        assert!(e <= 0.12, "four voices: {e:.3} {n}");
    }
    #[test]
    fn one_voice_is_one() {
        assert_eq!(der(&FOUR[..1], &[0; 8], None), (0.0, 1));
        let read = |_: i64, n: usize| Ok(vec![0.0f32; n]);
        let w = [Word::new(Time::ZERO, Time::SECOND, "a")];
        assert_eq!(find(&w, &read, 48000, None, &Ctl::NONE).unwrap(), [1]);
        assert!(find(&[], &read, 48000, None, &Ctl::NONE).unwrap().is_empty());
    }
    #[test]
    fn errors_are_counted_by_time() {
        assert_eq!(error(&[1, 1, 2], &[2, 2, 1], &[1.0, 1.0, 2.0]), 0.0);
        assert_eq!(error(&[1, 1, 2, 2], &[1, 2, 2, 2], &[1.0, 1.0, 1.0, 1.0]), 0.25);
        assert_eq!(error(&[1, 2], &[1, 1], &[1.0, 3.0]), 0.25);
    }
}
