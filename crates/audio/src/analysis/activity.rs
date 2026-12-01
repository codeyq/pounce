//! Where is sound, where is speech, what kind of sound is it.
use super::Span;
use crate::dsp::fft::RealFft;
use crate::dsp::math::hann;
use rayon::prelude::*;

// ------------------------------------------------------------------ silence
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SilenceOpts {
    /// dBFS RMS; None = chosen from the level distribution.
    pub threshold: Option<f32>,
    /// Shorter pauses stay part of the sound (seconds).
    pub min_silence: f64,
    /// Shorter sounds (clicks) do not interrupt a silence.
    pub min_sound: f64,
    /// Kept around every sound.
    pub pad: f64,
}
impl Default for SilenceOpts {
    fn default() -> Self {
        SilenceOpts { threshold: None, min_silence: 0.35, min_sound: 0.06, pad: 0.08 }
    }
}
/// RMS level in dB every 5 ms (10 ms window).
pub fn level_curve(x: &[f32], rate: u32) -> (Vec<f32>, usize) {
    let hop = (rate as usize / 200).max(1);
    let n = x.len().div_ceil(hop);
    let e: Vec<f64> = (0..n).map(|i| crate::dsp::block::energy(&x[i * hop..((i + 1) * hop).min(x.len())])).collect();
    let db = (0..n)
        .map(|i| {
            let a = e[i] + if i + 1 < n { e[i + 1] } else { 0.0 };
            (10.0 * (a / (2 * hop) as f64).max(1e-12).log10()) as f32
        })
        .collect();
    (db, hop)
}
/// Threshold between the noise floor and the programme of a recording, dBFS RMS.
pub fn auto_threshold(levels: &[f32]) -> f32 {
    let mut v: Vec<f32> = levels.iter().copied().filter(|l| *l > -100.0).collect();
    if v.is_empty() {
        return -60.0;
    }
    v.sort_by(f32::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
    let (floor, loud) = (at(0.1), at(0.9));
    (floor + (0.35 * (loud - floor)).max(6.0)).clamp(-65.0, -25.0)
}
/// Where silence ends, and how that was found.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Gate {
    /// dBFS RMS: what is louder is sound.
    pub threshold: f32,
    /// It was found in the levels; false: it was given.
    pub found: bool,
    /// The quietest and the loudest tenth of the levels, dBFS RMS.
    pub floor: f32,
    pub loud: f32,
}
/// A gate that is found is never above this: noise that is louder is heard as noise, whatever else there is.
pub const NOT_SILENCE: f32 = -50.0;
/// Levels that differ by less have no pauses in them.
const ONE_LEVEL: f32 = 6.0;
fn tenths(levels: &[f32]) -> (f32, f32) {
    let mut v: Vec<f32> = levels.iter().copied().filter(|l| *l > -100.0).collect();
    v.sort_by(f32::total_cmp);
    let at = |q: f64| v.get(((v.len().max(1) - 1) as f64 * q) as usize).copied().unwrap_or(-120.0);
    (at(0.1), at(0.9))
}
/// The gate of what is cut out of a recording: between its noise and what is said, however loud the noise is. A recording of one level that is not silent by
/// itself has no silence.
fn cutting(levels: &[f32]) -> Gate {
    let (floor, loud) = tenths(levels);
    let one = loud - floor < ONE_LEVEL && floor > NOT_SILENCE;
    Gate { threshold: if one { floor - ONE_LEVEL } else { auto_threshold(levels) }, found: true, floor, loud }
}
/// What is silent in a mono signal, to the sample and without any pad, and the gate. Without a threshold the gate is found: 35 % of the way from the quietest
/// tenth of the levels to the loudest, at least 6 dB above the former, between -65 and -50 dBFS RMS. Pauses shorter than `min_silence` seconds are not
/// listed, sounds shorter than 60 ms do not end one.
pub fn silence_map(x: &[f32], rate: u32, threshold: Option<f32>, min_silence: f64) -> (Vec<Span>, Gate) {
    let (lv, hop) = level_curve(x, rate);
    let (floor, loud) = tenths(&lv);
    let gate = match threshold {
        Some(threshold) => Gate { threshold, found: false, floor, loud },
        None => Gate { threshold: auto_threshold(&lv).min(NOT_SILENCE), found: true, floor, loud },
    };
    let len = x.len() as i64;
    // (the curve has steps of 5 ms: what is nearly long enough is looked at too)
    let o = SilenceOpts { threshold: Some(gate.threshold), min_silence: (min_silence - 0.02).max(0.01), pad: 0.0, ..Default::default() };
    let amp = 10f32.powf(gate.threshold / 20.0);
    let reach = 3 * hop as i64;
    let peak = |a: i64, b: i64| x[a.clamp(0, len) as usize..b.clamp(a.clamp(0, len), len) as usize].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let spans = silence(x, rate, &o)
        .into_iter()
        .filter_map(|s| {
            // louder than the gate and than the noise inside (a click inside is none of it)
            let over = amp.max((1.25 * peak(s.start + reach, s.end - reach)).min(4.0 * amp));
            let loud = |i: &i64| x[*i as usize].abs() > over;
            let start = if s.start <= 0 { 0 } else { ((s.start - reach).max(0)..(s.start + reach).min(len)).rev().find(loud).map_or(s.start, |i| i + 1) };
            let end = if s.end >= len { len } else { ((s.end - reach).max(0)..(s.end + reach).min(len)).find(loud).unwrap_or(s.end) };
            (end - start >= (min_silence * rate as f64).round() as i64).then_some(Span { start, end })
        })
        .collect();
    (spans, gate)
}
/// Silent ranges of a mono signal.
pub fn silence(x: &[f32], rate: u32, o: &SilenceOpts) -> Vec<Span> {
    silence_gated(x, rate, o).0
}
/// The same, with the gate.
pub fn silence_gated(x: &[f32], rate: u32, o: &SilenceOpts) -> (Vec<Span>, Gate) {
    let (lv, hop) = level_curve(x, rate);
    let gate = match o.threshold {
        Some(threshold) => {
            let (floor, loud) = tenths(&lv);
            Gate { threshold, found: false, floor, loud }
        }
        None => cutting(&lv),
    };
    let thr = gate.threshold;
    let mut on = Vec::with_capacity(lv.len());
    let mut st = lv.first().is_some_and(|l| *l > thr);
    for l in &lv {
        // 3 dB hysteresis around the threshold
        if st && *l < thr - 1.5 {
            st = false;
        } else if !st && *l > thr + 1.5 {
            st = true;
        }
        on.push(st);
    }
    let sounds = runs(&on, hop, x.len() as i64);
    (super::invert(&shape(sounds, rate, o.min_sound, o.min_silence, o.pad, x.len() as i64), x.len() as i64), gate)
}
fn runs(on: &[bool], hop: usize, len: i64) -> Vec<Span> {
    let mut out: Vec<Span> = vec![];
    let mut start = None;
    for (i, v) in on.iter().chain(std::iter::once(&false)).enumerate() {
        match (v, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(Span { start: (s * hop) as i64, end: ((i * hop) as i64).min(len) });
                start = None;
            }
            _ => {}
        }
    }
    out
}
/// Drops blips, bridges short gaps, pads.
fn shape(mut s: Vec<Span>, rate: u32, min_on: f64, min_off: f64, pad: f64, len: i64) -> Vec<Span> {
    let k = |t: f64| (t * rate as f64) as i64;
    s.retain(|x| x.len() >= k(min_on));
    let mut out: Vec<Span> = vec![];
    for x in s {
        match out.last_mut() {
            Some(l) if x.start - l.end < k(min_off) => l.end = x.end,
            _ => out.push(x),
        }
    }
    let mut pads: Vec<Span> = vec![];
    for x in out {
        let y = Span { start: (x.start - k(pad)).max(0), end: (x.end + k(pad)).min(len) };
        match pads.last_mut() {
            Some(l) if y.start <= l.end => l.end = y.end,
            _ => pads.push(y),
        }
    }
    pads
}

// ------------------------------------------------------------------ frame features
/// One 10 ms frame (43 ms window).
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    /// dBFS RMS of the window.
    pub level: f32,
    /// 200..4000 Hz power in dB.
    pub voice: f32,
    /// Normalized autocorrelation peak for 70..400 Hz.
    pub harmonic: f32,
    /// Spectral flatness 300..4000 Hz, 0 tonal .. 1 noise.
    pub flatness: f32,
    /// Log-spectral flux (rising part).
    pub flux: f32,
    /// Cosine similarity of the whitened spectrum with that of 80 ms before.
    pub stable: f32,
    /// Spectral centroid in Hz.
    pub centroid: f32,
}
pub const FRAMES_PER_SEC: usize = 100;
const BANDS: usize = 48;
struct Extractor {
    n: usize,
    rate: u32,
    fft: RealFft<f32>,
    win: Vec<f32>,
    /// Autocorrelation of the window (bias of the lag estimate).
    wac: Vec<f32>,
    buf: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    zero: Vec<f32>,
    ac: Vec<f32>,
}
impl Extractor {
    fn new(rate: u32) -> Extractor {
        let n = ((rate as f64 * 0.0427) as usize).next_power_of_two();
        let win: Vec<f32> = (0..n).map(|i| hann(i, n) as f32).collect();
        let e: f32 = win.iter().map(|w| w * w).sum();
        let wac = (0..n / 2).map(|l| crate::dsp::block::dot(&win[l..], &win[..n - l]) / e).collect();
        // zero padded to twice the window so that the autocorrelation is linear
        Extractor {
            n,
            rate,
            fft: RealFft::new(2 * n),
            win,
            wac,
            buf: vec![0.0; 2 * n],
            re: vec![0.0; n + 1],
            im: vec![0.0; n + 1],
            zero: vec![0.0; n + 1],
            ac: vec![0.0; 2 * n],
        }
    }
    fn frame(&mut self, x: &[f32], centre: i64, bands: &mut [f32; BANDS]) -> Frame {
        let n = self.n;
        let start = centre - n as i64 / 2;
        let mut e = 0.0f64;
        for i in 0..n {
            let v = usize::try_from(start + i as i64).ok().and_then(|k| x.get(k)).copied().unwrap_or(0.0);
            e += v as f64 * v as f64;
            self.buf[i] = v * self.win[i];
        }
        let mut f = Frame { level: (10.0 * (e / n as f64).max(1e-12).log10()) as f32, flatness: 1.0, ..Default::default() };
        bands.fill(0.0);
        if f.level < -100.0 {
            f.voice = -120.0;
            return f;
        }
        self.buf[n..].fill(0.0);
        self.fft.forward(&self.buf, &mut self.re, &mut self.im);
        let bin = self.rate as f32 / (2 * n) as f32;
        let k = |hz: f32| ((hz / bin) as usize).min(n);
        let g = (2.0 / n as f32).powi(2);
        let (mut voice, mut lg, mut ar, mut cnt, mut num, mut den) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (f3, f4, v2) = (k(300.0), k(4000.0), k(200.0));
        let (lo, hi) = (80f32.ln(), 8000f32.ln());
        for i in 1..n {
            let p = self.re[i] * self.re[i] + self.im[i] * self.im[i];
            let hz = i as f32 * bin;
            if (v2..f4).contains(&i) {
                voice += p;
            }
            if (f3..f4).contains(&i) {
                lg += crate::dsp::math::log2_fast(p + 1e-12);
                ar += p;
                cnt += 1.0;
            }
            num += p * hz;
            den += p;
            if hz > 80.0 && hz < 8000.0 {
                let b = ((hz.ln() - lo) / (hi - lo) * BANDS as f32) as usize;
                bands[b.min(BANDS - 1)] += p * g;
            }
            // power spectrum in place for the autocorrelation
            self.re[i] = p;
        }
        self.re[0] = 0.0;
        self.re[n] = 0.0;
        f.voice = 10.0 * (voice * g).max(1e-12).log10();
        f.flatness = ((lg / cnt).exp2() / (ar / cnt).max(1e-12)).min(1.0);
        f.centroid = num / den.max(1e-12);
        for b in bands.iter_mut() {
            *b = crate::dsp::math::log2_fast(*b + 1e-9);
        }
        self.fft.inverse(&self.re, &self.zero, &mut self.ac);
        let r0 = self.ac[0].max(1e-20);
        let (a, z) = ((self.rate / 400) as usize, ((self.rate / 70) as usize).min(n / 2 - 1));
        for l in a..z {
            // a real peak, not the shoulder of lag zero
            if self.ac[l] >= self.ac[l - 1] && self.ac[l] >= self.ac[l + 1] {
                f.harmonic = f.harmonic.max(self.ac[l] / (r0 * self.wac[l].max(0.2)));
            }
        }
        f.harmonic = f.harmonic.min(1.0);
        f
    }
}
/// Features of a mono signal at 100 frames per second.
pub fn frames(x: &[f32], rate: u32) -> Vec<Frame> {
    let hop = (rate as usize / FRAMES_PER_SEC).max(1);
    let n = x.len().div_ceil(hop);
    const CHUNK: usize = 1000;
    const LAG: usize = 8;
    let parts: Vec<Vec<Frame>> = (0..n.div_ceil(CHUNK))
        .into_par_iter()
        .map(|c| {
            let mut ex = Extractor::new(rate);
            let (a, b) = (c * CHUNK, ((c + 1) * CHUNK).min(n));
            // spectra of the last frames, starting early so that chunks join exactly
            let mut hist = vec![[0.0f32; BANDS]; LAG + 1];
            let mut out = Vec::with_capacity(b - a);
            for i in a.saturating_sub(LAG)..b {
                let mut s = [0.0f32; BANDS];
                let mut f = ex.frame(x, (i * hop + hop / 2) as i64, &mut s);
                let prev = hist[(i + LAG) % (LAG + 1)];
                let old = hist[(i + 1) % (LAG + 1)];
                f.flux = s.iter().zip(&prev).map(|(p, q)| (p - q).max(0.0)).sum::<f32>() / BANDS as f32;
                // whitening: deviation from a 9-band local mean
                let white = |v: &[f32; BANDS]| -> [f32; BANDS] {
                    std::array::from_fn(|k| {
                        let (p, q) = (k.saturating_sub(4), (k + 5).min(BANDS));
                        v[k] - v[p..q].iter().sum::<f32>() / (q - p) as f32
                    })
                };
                let (p, q) = (white(&s), white(&old));
                let dot = |a: &[f32; BANDS], b: &[f32; BANDS]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
                f.stable = dot(&p, &q) / (dot(&p, &p) * dot(&q, &q)).sqrt().max(1e-9);
                hist[i % (LAG + 1)] = s;
                if i >= a {
                    if i == 0 {
                        f.flux = 0.0;
                        f.stable = 0.0;
                    }
                    out.push(f);
                }
            }
            out
        })
        .collect();
    parts.concat()
}

// ------------------------------------------------------------------ classification
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundClass {
    Silence,
    Speech,
    Music,
    Noise,
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct ClassSpan {
    pub span: Span,
    pub class: SoundClass,
    /// 0..1
    pub confidence: f32,
}
/// Features of a two-second window, in the order the classifier weighs them.
pub const FEATURES: usize = 10;
/// Statistics of a window of frames; None when it is silent.
pub fn window_features(f: &[Frame]) -> Option<[f32; FEATURES]> {
    let peak = f.iter().fold(-120.0f32, |m, x| m.max(x.level));
    if peak < -62.0 || f.len() < 20 {
        return None;
    }
    let n = f.len() as f32;
    let lin: Vec<f32> = f.iter().map(|x| 10f32.powf(x.level / 20.0)).collect();
    let mean = lin.iter().sum::<f32>() / n;
    let low = lin.iter().filter(|v| **v < 0.5 * mean).count() as f32 / n;
    let sd = (lin.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n).sqrt() / mean.max(1e-9);
    // only audible frames tell about timbre
    let live: Vec<&Frame> = f.iter().filter(|x| x.level > peak - 30.0).collect();
    let m = live.len().max(1) as f32;
    let avg = |g: &dyn Fn(&Frame) -> f32| live.iter().map(|x| g(x)).sum::<f32>() / m;
    let harm = avg(&|x| x.harmonic);
    let harm_sd = (live.iter().map(|x| (x.harmonic - harm).powi(2)).sum::<f32>() / m).sqrt();
    let flat = avg(&|x| x.flatness.max(1e-4).log10());
    let flux = avg(&|x| x.flux);
    let flux_sd = (live.iter().map(|x| (x.flux - flux).powi(2)).sum::<f32>() / m).sqrt();
    let stable = avg(&|x| x.stable);
    let cen = avg(&|x| (x.centroid.max(50.0) / 1000.0).log2());
    let cen_sd = (live.iter().map(|x| ((x.centroid.max(50.0) / 1000.0).log2() - cen).powi(2)).sum::<f32>() / m).sqrt();
    // share of the level modulation between 2.5 and 8 Hz (syllables)
    let (mut syl, mut all) = (0.0f32, 1e-9f32);
    for hz in 1..=16 {
        let w = std::f32::consts::TAU * (hz as f32 * 0.5 + 0.5) / FRAMES_PER_SEC as f32;
        let (mut c, mut s) = (0.0f32, 0.0f32);
        for (i, v) in lin.iter().enumerate() {
            c += (v - mean) * (w * i as f32).cos();
            s += (v - mean) * (w * i as f32).sin();
        }
        let p = c * c + s * s;
        all += p;
        if (2.5..=8.0).contains(&(hz as f32 * 0.5 + 0.5)) {
            syl += p;
        }
    }
    Some([low, sd, harm, harm_sd, flat, flux, flux_sd, stable, cen_sd, syl / all])
}
/// Softmax weights (bias last) for speech, music, noise. Fitted on speech-synthesizer voices (clean, noisy, reverberant, quiet), instrument
/// loops and mixes of them, and synthetic noises; 96 % of two-second windows right in cross validation.
const W: [[f32; FEATURES + 1]; 3] = [
    [2.2210, -0.3014, 7.2424, 8.2191, -0.1419, 6.2829, -2.8527, -0.7380, 2.5895, 0.7264, -9.0360],
    [0.8077, 0.1854, -5.8435, 5.6234, -0.4145, -1.3867, 6.3503, 6.2854, -1.3264, -0.2660, -0.6849],
    [-3.0287, 0.1156, -1.3989, -13.8425, 0.5564, -4.8964, -3.4976, -5.5473, -1.2631, -0.4604, 9.7210],
];
/// Probabilities of (speech, music, noise).
pub fn class_probabilities(f: &[f32; FEATURES]) -> [f32; 3] {
    let z: [f32; 3] = std::array::from_fn(|c| f.iter().zip(&W[c]).map(|(x, w)| x * w).sum::<f32>() + W[c][FEATURES]);
    let top = z.iter().fold(f32::MIN, |m, v| m.max(*v));
    let e = z.map(|v| (v - top).exp());
    let s: f32 = e.iter().sum();
    e.map(|v| v / s)
}
/// Splits a mono signal into ranges of one kind (half-second resolution).
pub fn classify(x: &[f32], rate: u32) -> Vec<ClassSpan> {
    classify_frames(&frames(x, rate), rate, x.len() as i64)
}
fn classify_frames(f: &[Frame], rate: u32, len: i64) -> Vec<ClassSpan> {
    const HOP: usize = FRAMES_PER_SEC / 2;
    const HALF: usize = FRAMES_PER_SEC;
    let hop = (rate as usize / FRAMES_PER_SEC).max(1);
    let steps = f.len().div_ceil(HOP);
    let p: Vec<Option<[f32; 3]>> = (0..steps)
        .map(|s| {
            let c = s * HOP + HOP / 2;
            // a quiet half second is silence whatever surrounds it
            let own = &f[s * HOP..((s + 1) * HOP).min(f.len())];
            if own.iter().all(|x| x.level < -60.0) {
                return None;
            }
            window_features(&f[c.saturating_sub(HALF)..(c + HALF).min(f.len())]).map(|w| class_probabilities(&w))
        })
        .collect();
    let mut out: Vec<ClassSpan> = vec![];
    for s in 0..steps {
        let span = Span { start: (s * HOP * hop) as i64, end: (((s + 1) * HOP * hop) as i64).min(len) };
        let (class, conf) = match p[s] {
            None => (SoundClass::Silence, 1.0),
            Some(_) => {
                // neighbours smooth the decision
                let mut q = [0.0f32; 3];
                let mut w = 0.0;
                for (k, g) in [(-1i64, 0.5f32), (0, 1.0), (1, 0.5)] {
                    if let Some(Some(v)) = usize::try_from(s as i64 + k).ok().and_then(|i| p.get(i)) {
                        for c in 0..3 {
                            q[c] += g * v[c];
                        }
                        w += g;
                    }
                }
                let b = (0..3).max_by(|a, b| q[*a].total_cmp(&q[*b])).unwrap_or(0);
                ([SoundClass::Speech, SoundClass::Music, SoundClass::Noise][b], q[b] / w)
            }
        };
        match out.last_mut() {
            Some(l) if l.class == class => {
                let (a, b) = (l.span.len() as f32, span.len() as f32);
                l.confidence = (l.confidence * a + conf * b) / (a + b).max(1.0);
                l.span.end = span.end;
            }
            _ => out.push(ClassSpan { span, class, confidence: conf }),
        }
    }
    out
}

// ------------------------------------------------------------------ speech activity
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SpeechOpts {
    /// 0 (only clear speech) .. 1 (everything that might be).
    pub sensitivity: f32,
    /// Pauses shorter than this stay inside a range (seconds).
    pub min_pause: f64,
    pub min_speech: f64,
    /// Kept before and after every range.
    pub pad: f64,
    /// Ignore stretches that are clearly music or noise.
    pub reject_other: bool,
}
impl Default for SpeechOpts {
    fn default() -> Self {
        SpeechOpts { sensitivity: 0.5, min_pause: 0.35, min_speech: 0.12, pad: 0.06, reject_other: true }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct SpeechSpan {
    pub span: Span,
    pub confidence: f32,
}
/// Ranges that contain speech. Edges follow the level at 5 ms resolution.
pub fn speech(x: &[f32], rate: u32, o: &SpeechOpts) -> Vec<SpeechSpan> {
    let f = frames(x, rate);
    let hop = (rate as usize / FRAMES_PER_SEC).max(1);
    if f.is_empty() {
        return vec![];
    }
    // local noise floor of the voice band: 10th percentile over +/- 6 s, every second
    let blocks = f.len().div_ceil(FRAMES_PER_SEC);
    let floor: Vec<f32> = (0..blocks)
        .map(|b| {
            let (p, q) = (b.saturating_sub(6) * FRAMES_PER_SEC, ((b + 7) * FRAMES_PER_SEC).min(f.len()));
            let mut v: Vec<f32> = f[p..q].iter().map(|x| x.voice).filter(|v| *v > -110.0).collect();
            if v.is_empty() {
                return -110.0;
            }
            let k = v.len() / 10;
            *v.select_nth_unstable_by(k, f32::total_cmp).1
        })
        .collect();
    let sens = o.sensitivity.clamp(0.0, 1.0);
    let need = 12.0 - 8.0 * sens;
    let score: Vec<f32> = f
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let t = i as f32 / FRAMES_PER_SEC as f32 - 0.5;
            let a = (t.max(0.0) as usize).min(blocks - 1);
            let fl = floor[a] + (floor[(a + 1).min(blocks - 1)] - floor[a]) * (t - a as f32).clamp(0.0, 1.0);
            // never below -75 dBFS in the voice band
            let snr = (x.voice - fl.max(-85.0)).min(x.voice + 75.0);
            let loud = 1.0 / (1.0 + (-(snr - need) * 0.6).exp());
            let voiced = ((x.harmonic - 0.3) / 0.3).clamp(0.0, 1.0);
            loud * (0.45 + 0.55 * voiced)
        })
        .collect();
    // a voiced core must exist; unvoiced consonants around it are kept by the hangover of min_pause
    let mut on = vec![false; f.len()];
    let mut st = false;
    for i in 0..f.len() {
        let s = score[i.saturating_sub(1)..(i + 2).min(f.len())].iter().sum::<f32>() / 3.0;
        st = if st { s > 0.28 } else { s > 0.5 };
        on[i] = st;
    }
    // grow over adjacent loud frames (consonants before and after the voiced part)
    let loud = |i: usize| score[i] > 0.25;
    for i in 1..f.len() {
        if on[i - 1] && !on[i] && loud(i) {
            on[i] = true;
        }
    }
    for i in (0..f.len() - 1).rev() {
        if on[i + 1] && !on[i] && loud(i) {
            on[i] = true;
        }
    }
    let mut spans = runs(&on, hop, x.len() as i64);
    spans.retain(|s| s.len() >= (o.min_speech * rate as f64) as i64);
    // a frame sees +/- 21 ms: pull the edges to where the level really changes
    let (lv, lh) = level_curve(x, rate);
    let reach = (rate as f64 * 0.04) as i64;
    for s in &mut spans {
        let at = |p: i64| lv[((p / lh as i64).max(0) as usize).min(lv.len() - 1)];
        let body = {
            let (a, b) = ((s.start / lh as i64) as usize, ((s.end / lh as i64) as usize).min(lv.len()));
            lv[a.min(b.saturating_sub(1))..b].iter().fold(-120.0f32, |m, v| m.max(*v))
        };
        let edge = body - 32.0;
        let (a, b) = (s.start, s.end);
        let mut p = a;
        while p < a + reach && at(p) < edge {
            p += lh as i64;
        }
        s.start = p;
        let mut q = b;
        while q > b - reach && at(q - 1) < edge {
            q -= lh as i64;
        }
        s.end = q.max(s.start + lh as i64);
    }
    let len = x.len() as i64;
    let spans = shape(spans, rate, o.min_speech, o.min_pause, o.pad, len);
    let classes = if o.reject_other { classify_frames(&f, rate, len) } else { vec![] };
    spans
        .into_iter()
        .filter_map(|span| {
            let (a, b) = ((span.start as usize / hop).min(f.len() - 1), (span.end as usize / hop).min(f.len()));
            let conf = score[a..b.max(a + 1)].iter().sum::<f32>() / (b.max(a + 1) - a) as f32;
            let other: i64 = classes
                .iter()
                .filter(|c| matches!(c.class, SoundClass::Music | SoundClass::Noise) && c.confidence > 0.75)
                .map(|c| (c.span.end.min(span.end) - c.span.start.max(span.start)).max(0))
                .sum();
            (other * 2 < span.len()).then_some(SpeechSpan { span, confidence: conf.clamp(0.0, 1.0) })
        })
        .collect()
}
