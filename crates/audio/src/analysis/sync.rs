//! Aligns two recordings of the same event by their sound (multicam, external recorders): coarse search over minutes with band-energy
//! changes, then sub-sample refinement at many places, which also yields the clock drift between the devices.
use crate::dsp::fft::{Fft, RealFft};
use crate::dsp::math::{hann, log2_fast};
use pn_base::{Result, ensure};
use pn_media::AudioAsset;
use rayon::prelude::*;
use std::sync::Arc;

/// Random-access mono audio.
pub trait MonoSource: Sync {
    fn frames(&self) -> i64;
    /// Out-of-range parts are silence.
    fn read(&self, start: i64, out: &mut [f32]);
}
impl MonoSource for &[f32] {
    fn frames(&self) -> i64 {
        self.len() as i64
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        for (i, o) in out.iter_mut().enumerate() {
            *o = usize::try_from(start + i as i64).ok().and_then(|k| self.get(k)).copied().unwrap_or(0.0);
        }
    }
}
impl MonoSource for Vec<f32> {
    fn frames(&self) -> i64 {
        self.len() as i64
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        (&self[..]).read(start, out)
    }
}
/// Mono mix of an asset.
pub struct AssetSource(Arc<dyn AudioAsset>);
impl AssetSource {
    /// Waits until the asset is conformed.
    pub fn new(a: Arc<dyn AudioAsset>) -> Result<AssetSource> {
        a.wait_ready(0)?;
        a.wait_ready(a.frames())?;
        Ok(AssetSource(a))
    }
}
impl MonoSource for AssetSource {
    fn frames(&self) -> i64 {
        self.0.frames()
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        let c = self.0.channels().max(1) as usize;
        let mut buf = vec![0.0f32; 4096 * c];
        for (k, o) in out.chunks_mut(4096).enumerate() {
            let b = &mut buf[..o.len() * c];
            self.0.read(start + (k * 4096) as i64, b);
            for (o, f) in o.iter_mut().zip(b.chunks_exact(c)) {
                *o = f.iter().sum::<f32>() / c as f32;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SyncOpts {
    /// Largest |offset| searched, in seconds.
    pub max_offset: f64,
    /// Shortest acceptable overlap, in seconds.
    pub min_overlap: f64,
}
impl Default for SyncOpts {
    fn default() -> Self {
        SyncOpts { max_offset: 600.0, min_overlap: 3.0 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct SyncResult {
    /// Sample of `a` at which sample 0 of `b` sounds (negative: b started earlier).
    pub offset: f64,
    /// Sample n of b lies at offset + n * (1 + drift_ppm * 1e-6) on a.
    pub drift_ppm: f64,
    /// 0..1; above 0.5 the match is safe.
    pub confidence: f32,
    /// Seconds in which both recordings run.
    pub overlap: f64,
    /// Places that agree with the result, and places examined.
    pub matched: usize,
    pub examined: usize,
    /// Scatter of the agreeing places around the result, in ms.
    pub residual_ms: f32,
    /// No other offset fits as well. (Where the sound repeats itself, a loop, a drum machine, a click, nothing in it says which of the places is meant.)
    #[serde(skip)]
    pub alone: bool,
}
impl SyncResult {
    /// Position on a of sample n of b.
    pub fn map(&self, n: f64) -> f64 {
        self.offset + n * (1.0 + self.drift_ppm * 1e-6)
    }
}

const BANDS: usize = 16;
/// Feature frames per second.
const FPS: usize = 125;
/// Band-energy changes, clipped and normalized per band.
fn features(s: &dyn MonoSource, rate: u32) -> Vec<[f32; BANDS]> {
    let hop = (rate as usize / FPS).max(1);
    let n = ((rate as f64 * 0.043) as usize).next_power_of_two();
    let frames = (s.frames().max(0) as usize).div_ceil(hop);
    let edge = |b: f64| 180.0 * (6500f64 / 180.0).powf(b / BANDS as f64);
    let bin = rate as f64 / n as f64;
    let bounds: Vec<(usize, usize)> = (0..BANDS)
        .map(|b| {
            (
                (edge(b as f64) / bin).round() as usize,
                ((edge(b as f64 + 1.0) / bin).round() as usize).max((edge(b as f64) / bin).round() as usize + 1),
            )
        })
        .collect();
    const CHUNK: usize = 2048;
    let logs: Vec<Vec<[f32; BANDS]>> = (0..frames.div_ceil(CHUNK))
        .into_par_iter()
        .map(|c| {
            let mut fft = RealFft::<f32>::new(n);
            let win: Vec<f32> = (0..n).map(|i| hann(i, n) as f32).collect();
            let (mut buf, mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n / 2 + 1], vec![0.0f32; n / 2 + 1]);
            let (a, b) = (c * CHUNK, ((c + 1) * CHUNK).min(frames));
            let mut x = vec![0.0f32; (b - a) * hop + n];
            s.read((a * hop) as i64 - (n / 2) as i64, &mut x);
            (0..b - a)
                .map(|i| {
                    for k in 0..n {
                        buf[k] = x[i * hop + k] * win[k];
                    }
                    fft.forward(&buf, &mut re, &mut im);
                    std::array::from_fn(|q| {
                        let (p, z) = bounds[q];
                        let e: f32 = (p..z.min(n / 2)).map(|k| re[k] * re[k] + im[k] * im[k]).sum();
                        log2_fast(e + 1e-7)
                    })
                })
                .collect()
        })
        .collect();
    let l = logs.concat();
    let mut f: Vec<[f32; BANDS]> = (0..l.len()).map(|i| std::array::from_fn(|b| l[i][b] - l[i.saturating_sub(2)][b])).collect();
    for b in 0..BANDS {
        let sd = (f.iter().map(|v| (v[b] as f64).powi(2)).sum::<f64>() / f.len().max(1) as f64).sqrt().max(1e-4) as f32;
        for v in &mut f {
            v[b] = (v[b] / sd).clamp(-3.0, 3.0);
        }
    }
    f
}
/// A lag in feature frames, how alike the recordings are there (per frame of both), and how many frames they have in common.
type Lag = (i64, f64, i64);
/// The other lags, more than a quarter of a second from `lag`, at which they are nearly as alike as there; places with much less in common do not count.
fn rivals(all: &[Lag], lag: i64) -> Vec<i64> {
    let near = FPS as i64 / 4;
    let Some(here) = all.iter().filter(|l| (l.0 - lag).abs() <= near).max_by(|x, y| x.1.total_cmp(&y.1)) else { return vec![] };
    let mut out: Vec<&Lag> = vec![];
    for l in all.iter().filter(|l| (l.0 - here.0).abs() > near && l.2 * 2 >= here.2 && l.1 >= here.1 * 0.8) {
        match out.last_mut() {
            Some(o) if l.0 - o.0 <= near => if l.1 > o.1 { *o = l },
            _ => out.push(l),
        }
    }
    out.sort_by(|x, y| y.1.total_cmp(&x.1));
    out.iter().take(24).map(|l| l.0 - here.0).collect()
}
/// Best lag in feature frames (a frame = b frame + lag) and its significance, with all of them. Memory does not grow with the length of the recordings: blocks
/// of b are correlated with their surroundings in a, as far as the largest offset.
fn coarse(a: &[[f32; BANDS]], b: &[[f32; BANDS]], o: &SyncOpts) -> Option<(i64, f64, Vec<Lag>)> {
    let (na, nb) = (a.len() as i64, b.len() as i64);
    let max = ((o.max_offset * FPS as f64) as i64).min(na.max(nb));
    let m = (2 * max + 1 + nb.min((2 * max).max(1 << 16))).max(16) as usize;
    let m = m.next_power_of_two();
    let block = (m as i64 - 2 * max - 1).min(nb);
    let blocks = (nb + block - 1) / block.max(1);
    type Work = (Fft<f32>, Vec<f32>, Vec<f32>);
    let sum = (0..blocks * BANDS as i64)
        .into_par_iter()
        .fold(
            || (vec![0.0f32; m], vec![0.0f32; m], None::<Work>),
            |(mut sr, mut si, work), job| {
                let (at, band) = (job / BANDS as i64 * block, (job % BANDS as i64) as usize);
                let (mut fft, mut re, mut im) = work.unwrap_or_else(|| (Fft::new(m), vec![0.0; m], vec![0.0; m]));
                // one complex transform carries both signals
                let from = at - max;
                for (k, r) in re.iter_mut().enumerate() {
                    *r = usize::try_from(from + k as i64).ok().and_then(|i| a.get(i)).map_or(0.0, |v| v[band]);
                }
                im.fill(0.0);
                for (i, v) in im.iter_mut().zip(&b[at as usize..(at + block).min(nb) as usize]) {
                    *i = v[band];
                }
                fft.forward(&mut re, &mut im);
                for k in 0..m {
                    let j = (m - k) % m;
                    let (ar, ai) = (0.5 * (re[k] + re[j]), 0.5 * (im[k] - im[j]));
                    let (br, bi) = (0.5 * (im[k] + im[j]), 0.5 * (re[j] - re[k]));
                    // A * conj(B)
                    sr[k] += ar * br + ai * bi;
                    si[k] += ai * br - ar * bi;
                }
                (sr, si, Some((fft, re, im)))
            },
        )
        .map(|(r, i, _)| (r, i))
        .reduce_with(|(mut ar, mut ai), (br, bi)| {
            for (x, y) in ar.iter_mut().zip(br) {
                *x += y;
            }
            for (x, y) in ai.iter_mut().zip(bi) {
                *x += y;
            }
            (ar, ai)
        })?;
    let (mut re, mut im) = sum;
    Fft::<f32>::new(m).inverse(&mut re, &mut im);
    let need = (o.min_overlap * FPS as f64) as i64;
    let lags: Vec<(i64, f64)> = (-max..=max)
        .filter_map(|l| {
            let overlap = (na - l.max(0)).min(nb + l.min(0));
            (overlap >= need).then(|| (l, re[(l + max) as usize] as f64 / m as f64 / (overlap as f64).sqrt()))
        })
        .collect();
    let best = lags.iter().max_by(|x, y| x.1.total_cmp(&y.1))?;
    let n = lags.len() as f64;
    let mean = lags.iter().map(|l| l.1).sum::<f64>() / n;
    let sd = (lags.iter().map(|l| (l.1 - mean).powi(2)).sum::<f64>() / n).sqrt().max(1e-12);
    let each = lags.iter().map(|l| {
        let overlap = (na - l.0.max(0)).min(nb + l.0.min(0));
        (l.0, l.1 / (overlap as f64).sqrt(), overlap)
    });
    Some((best.0, (best.1 - mean) / sd, each.collect()))
}
/// Where to start the fine work: the lag of the most alike stretch of b, (its middle in feature frames, lag). Over hours the clocks drift
/// apart by more than one lag bin, so that the overall lag is only an average.
fn anchor(a: &[[f32; BANDS]], b: &[[f32; BANDS]], lag: i64) -> (i64, i64) {
    let (lo, hi) = ((-lag).max(0), (a.len() as i64 - lag).min(b.len() as i64));
    let total = (hi - lo).max(1);
    let w = (60 * FPS as i64).min(total);
    let reach = 4 + (total as f64 * 2.5e-4) as i64;
    let mut best = (f64::MIN, (lo + total / 2, lag));
    for place in [0.5, 0.3, 0.7, 0.1, 0.9] {
        let s = lo + ((total - w) as f64 * place) as i64;
        for l in lag - reach..=lag + reach {
            let (mut ab, mut aa, mut bb) = (0.0f64, 1e-9f64, 1e-9f64);
            for i in s..s + w {
                let Some(x) = usize::try_from(i + l).ok().and_then(|k| a.get(k)) else { continue };
                let y = &b[i as usize];
                let (mut p, mut q, mut r) = (0.0f32, 0.0f32, 0.0f32);
                for k in 0..BANDS {
                    p += x[k] * y[k];
                    q += x[k] * x[k];
                    r += y[k] * y[k];
                }
                ab += p as f64;
                aa += q as f64;
                bb += r as f64;
            }
            let c = ab / (aa * bb).sqrt();
            if c > best.0 {
                best = (c, (s + w / 2, l));
            }
        }
        // short overlaps have only one place
        if total <= w {
            break;
        }
    }
    best.1
}

struct Fine {
    /// How much of the sound of the last measurement is in its peak, 0..1.
    height: f64,
    n: usize,
    seg: usize,
    fft: RealFft<f32>,
    x: Vec<f32>,
    ar: Vec<f32>,
    ai: Vec<f32>,
    br: Vec<f32>,
    bi: Vec<f32>,
}
impl Fine {
    fn new(rate: u32) -> Fine {
        let seg = ((rate as f64 * 1.3) as usize).next_power_of_two();
        let n = 2 * seg;
        Fine {
            height: 0.0,
            n,
            seg,
            fft: RealFft::new(n),
            x: vec![0.0; n],
            ar: vec![0.0; n / 2 + 1],
            ai: vec![0.0; n / 2 + 1],
            br: vec![0.0; n / 2 + 1],
            bi: vec![0.0; n / 2 + 1],
        }
    }
    /// Lag in samples (a = b + lag) around the prediction, for the segment of b starting at `at`; with the prominence of the peak. A known
    /// clock difference `slope` is taken out first, otherwise it would smear the peak over the segment.
    fn measure(
        &mut self,
        a: &dyn MonoSource,
        b: &dyn MonoSource,
        rate: u32,
        at: i64,
        predicted: f64,
        slope: f64,
        reach: usize,
    ) -> Option<(f64, f64)> {
        let base = predicted.round() as i64;
        let (seg, n) = (self.seg, self.n);
        let taper = |x: &mut [f32]| {
            let e = seg / 8;
            for i in 0..e {
                let w = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / e as f32).cos();
                x[i] *= w;
                x[seg - 1 - i] *= w;
            }
        };
        let level = |x: &[f32]| crate::dsp::block::energy(x) / seg as f64;
        self.x.fill(0.0);
        a.read(at + base, &mut self.x[..seg]);
        if level(&self.x[..seg]) < 1e-9 {
            return None;
        }
        taper(&mut self.x[..seg]);
        self.fft.forward(&self.x, &mut self.ar, &mut self.ai);
        self.x.fill(0.0);
        if (slope * seg as f64).abs() < 0.1 {
            b.read(at, &mut self.x[..seg]);
        } else {
            let pad = 80 + (slope.abs() * seg as f64) as usize;
            let mut y = vec![0.0f32; seg + 2 * pad];
            b.read(at - pad as i64, &mut y);
            let half = seg as f64 / 2.0;
            for (k, v) in self.x[..seg].iter_mut().enumerate() {
                let p = half + (k as f64 - half) / (1.0 + slope);
                *v = crate::dsp::resample::sample(&y, &y, -(pad as i64), p, 1.0)[0];
            }
        }
        if level(&self.x[..seg]) < 1e-9 {
            return None;
        }
        taper(&mut self.x[..seg]);
        self.fft.forward(&self.x, &mut self.br, &mut self.bi);
        // generalized cross correlation, mostly whitened, 120 Hz .. 9 kHz
        let bin = rate as f64 / n as f64;
        let mut whole = 0.0f64;
        for k in 0..=n / 2 {
            let hz = k as f64 * bin;
            let (re, im) = (self.ar[k] * self.br[k] + self.ai[k] * self.bi[k], self.ai[k] * self.br[k] - self.ar[k] * self.bi[k]);
            let w = if !(100.0..10000.0).contains(&hz) {
                0.0
            } else {
                let edge = (((hz - 100.0) / 60.0).min((10000.0 - hz) / 2000.0)).clamp(0.0, 1.0);
                edge / ((re * re + im * im) as f64).sqrt().max(1e-12).powf(0.8)
            };
            whole += ((re * re + im * im) as f64).sqrt() * w;
            self.ar[k] = (re as f64 * w) as f32;
            self.ai[k] = (im as f64 * w) as f32;
        }
        self.fft.inverse(&self.ar, &self.ai, &mut self.x);
        let at = |l: i64| self.x[l.rem_euclid(n as i64) as usize] as f64;
        let r = reach as i64;
        let best = (-r..=r).max_by(|p, q| at(*p).total_cmp(&at(*q)))?;
        let guard = (rate / 500) as i64;
        let second = (-r..=r).filter(|l| (l - best).abs() > guard).map(at).fold(f64::MIN, f64::max);
        let rms = ((-r..=r).map(|l| at(l).powi(2)).sum::<f64>() / (2 * r + 1) as f64).sqrt().max(1e-30);
        // (the inverse transform sums both halves of the spectrum)
        self.height = at(best) * n as f64 / (2.0 * whole).max(1e-30);
        if at(best) <= 0.0 || best.abs() >= r - 1 {
            return None;
        }
        // band-limited interpolation of the peak on a 1/32 sample grid, then a parabola
        let value = |t: f64| -> f64 {
            let c = t.floor() as i64;
            (c - 15..=c + 16)
                .map(|l| at(l) * crate::dsp::math::sinc(t - l as f64) * (0.5 + 0.5 * (std::f64::consts::PI * (t - l as f64) / 17.0).cos()))
                .sum()
        };
        let step = 1.0 / 32.0;
        let g = (-40..=40).max_by(|p, q| value(best as f64 + *p as f64 * step).total_cmp(&value(best as f64 + *q as f64 * step)))?;
        let t = best as f64 + g as f64 * step;
        let (l, c, u) = (value(t - step), value(t), value(t + step));
        let d = l - 2.0 * c + u;
        let t = t + if d < 0.0 { 0.5 * (l - u) / d * step } else { 0.0 };
        let prominence = (at(best) / second.max(1e-30)).min(at(best) / rms / 4.0);
        Some((base as f64 + t, prominence))
    }
}

/// Aligns two assets that are conformed to the same rate; waits for them.
pub fn align_assets(a: Arc<dyn AudioAsset>, b: Arc<dyn AudioAsset>, o: &SyncOpts) -> Result<Option<SyncResult>> {
    let rate = a.sample_rate();
    ensure!(rate == b.sample_rate(), "the recordings have different sample rates");
    Ok(align(&AssetSource::new(a)?, &AssetSource::new(b)?, rate, o))
}
/// Finds where `b` lies on `a`; None when nothing matches.
pub fn align(a: &dyn MonoSource, b: &dyn MonoSource, rate: u32, o: &SyncOpts) -> Option<SyncResult> {
    if a.frames() < rate as i64 || b.frames() < rate as i64 {
        return None;
    }
    let (fa, fb) = rayon::join(|| features_of(a, rate), || features_of(b, rate));
    align_known(a, b, &fa, &fb, rate, o)
}
/// What the coarse search compares, kept for aligning one recording with several.
#[derive(Default)]
pub struct Features(Vec<[f32; BANDS]>);
pub fn features_of(s: &dyn MonoSource, rate: u32) -> Features {
    Features(features(s, rate))
}
/// `align` with the features of both at hand.
pub fn align_known(a: &dyn MonoSource, b: &dyn MonoSource, fa: &Features, fb: &Features, rate: u32, o: &SyncOpts) -> Option<SyncResult> {
    if a.frames() < rate as i64 || b.frames() < rate as i64 {
        return None;
    }
    let (fa, fb) = (&fa.0, &fb.0);
    let (lag, z, all) = coarse(fa, fb, o)?;
    let others = rivals(&all, lag);
    let (place, lag) = anchor(fa, fb, lag);
    let hop = (rate as usize / FPS).max(1) as i64;
    let mut fine = Fine::new(rate);
    let seg = fine.seg as i64;
    // overlap in b's samples
    let lo = (-lag * hop).max(0);
    let hi = (a.frames() - lag * hop).min(b.frames());
    let overlap = (hi - lo) as f64 / rate as f64;
    let total = (hi - lo).max(1);
    let centre = (place * hop).clamp(lo, hi);
    let mut line = (lag as f64 * hop as f64, 0.0f64);
    let mut pts;
    let examined;
    // from the anchor outwards: every stage predicts the next one, so drift may accumulate to seconds
    let mut span = 60 * rate as i64;
    let mut first = true;
    let mut polished = false;
    loop {
        let whole = span >= 2 * total;
        let (p, q) = ((centre - span / 2).max(lo), ((centre + span / 2).min(hi) - seg).max(lo));
        let count = if whole { 32 } else { 14 };
        let mut got = vec![];
        for k in 0..count {
            let at = p + (q - p) * k / (count - 1).max(1);
            let predicted = line.0 + line.1 * (at + seg / 2) as f64;
            // the first look must absorb the coarse grid
            let reach = if first { (rate as usize) / 12 } else { (rate as usize) / 30 };
            if let Some((l, prom)) = fine.measure(a, b, rate, at, predicted, line.1, reach) {
                if prom > 1.15 {
                    got.push(((at + seg / 2) as f64, l));
                }
            }
        }
        first = false;
        if let Some(l) = fit(&got, rate) {
            line = l;
        }
        pts = got;
        if whole {
            // once more with the drift known
            if std::mem::replace(&mut polished, true) {
                examined = count as usize;
                break;
            }
            continue;
        }
        span = (span * 5).min(2 * total.max(1));
    }
    let tol = 0.0006 * rate as f64;
    let inl: Vec<&(f64, f64)> = pts.iter().filter(|p| (p.1 - line.0 - line.1 * p.0).abs() < tol).collect();
    let matched = inl.len();
    let residual = (inl.iter().map(|p| (p.1 - line.0 - line.1 * p.0).powi(2)).sum::<f64>() / matched.max(1) as f64).sqrt();
    // significance of the coarse peak and agreement of the fine ones
    let zc = ((z - 5.0) / 6.0).clamp(0.0, 1.0);
    let agree = matched as f64 / examined.max(1) as f64;
    let confidence = if matched >= 3 { (0.35 * zc + 0.65 * (agree * 1.6).min(1.0)) as f32 } else { (0.25 * zc) as f32 };
    // another place where it is nearly as alike: here it fits better second by second, by more than such differences scatter, or nothing says which one is meant. (Of the places where
    // the music of a machine fits, one fits better in some seconds and worse in others, by what little else is heard; with somebody who sings there is one.)
    let alone = others.iter().all(|d| {
        let reach = (rate / 12) as usize;
        let mut each = vec![];
        for k in 0..16 {
            let at = lo + (hi - seg - lo).max(0) * k / 15;
            let here = line.0 + line.1 * (at + seg / 2) as f64;
            let there = here + (d * hop) as f64;
            if (at as f64 + there) < 0.0 || at as f64 + there + seg as f64 > a.frames() as f64 {
                continue;
            }
            let mut height = |lag: f64| {
                fine.height = 0.0;
                fine.measure(a, b, rate, at, lag, line.1, reach);
                fine.height
            };
            each.push(height(here) - height(there))
        }
        let n = each.len() as f64;
        let mean = each.iter().sum::<f64>() / n.max(1.0);
        let scatter = (each.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0)).sqrt();
        n >= 4.0 && mean * n.sqrt() > 4.0 * scatter
    });
    Some(SyncResult {
        offset: line.0,
        drift_ppm: line.1 * 1e6,
        confidence,
        overlap,
        matched,
        examined,
        residual_ms: (residual / rate as f64 * 1e3) as f32,
        alone,
    })
}
/// Robust line through (position, lag): (lag at position 0, slope).
fn fit(p: &[(f64, f64)], rate: u32) -> Option<(f64, f64)> {
    if p.len() < 3 {
        return None;
    }
    let tol = 0.0006 * rate as f64;
    let span = p[p.len() - 1].0 - p[0].0;
    // short overlaps can not tell drift from scatter
    let slopes = span > 8.0 * rate as f64;
    let mut best: (usize, f64, (f64, f64)) = (0, f64::MAX, (0.0, 0.0));
    let mut consider = |l: (f64, f64)| {
        let (mut n, mut e) = (0, 0.0);
        for q in p {
            let d = (q.1 - l.0 - l.1 * q.0).abs();
            if d < tol {
                n += 1;
                e += d;
            }
        }
        if n > best.0 || (n == best.0 && e < best.1) {
            best = (n, e, l);
        }
    };
    for i in 0..p.len() {
        consider((p[i].1, 0.0));
        for j in i + 1..p.len() {
            if slopes && p[j].0 - p[i].0 > 0.2 * span {
                let s = (p[j].1 - p[i].1) / (p[j].0 - p[i].0);
                // consumer clocks stay within a few hundred ppm
                if s.abs() < 6e-4 {
                    consider((p[i].1 - s * p[i].0, s));
                }
            }
        }
    }
    if best.0 < 3 {
        return None;
    }
    let l = best.2;
    let q: Vec<&(f64, f64)> = p.iter().filter(|q| (q.1 - l.0 - l.1 * q.0).abs() < tol).collect();
    let n = q.len() as f64;
    let (mx, my) = (q.iter().map(|v| v.0).sum::<f64>() / n, q.iter().map(|v| v.1).sum::<f64>() / n);
    let sxx = q.iter().map(|v| (v.0 - mx).powi(2)).sum::<f64>();
    let sxy = q.iter().map(|v| (v.0 - mx) * (v.1 - my)).sum::<f64>();
    let s = if slopes && sxx > 0.0 { sxy / sxx } else { 0.0 };
    Some((my - s * mx, s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::biquad::{Biquad, rbj};
    use crate::dsp::math::Rng;
    use crate::dsp::resample::sample;
    /// Speech-like bursts with changing formants, not periodic over minutes.
    fn scene(secs: f64, seed: u64) -> Vec<f32> {
        scene_at(secs, seed, 48000.0)
    }
    fn scene_at(secs: f64, seed: u64, rate: f64) -> Vec<f32> {
        let mut r = Rng(seed);
        let n = (secs * rate) as usize;
        let mut x = vec![0.0f32; n];
        let mut at = 0;
        while at < n {
            let len = ((4000.0 + r.unit() * 16000.0) * rate / 48000.0) as usize;
            let (f, q) = (250.0 + r.unit() * 3000.0, 1.0 + r.unit() * 6.0);
            let mut b = Biquad::new(rbj::bandpass(rate, f, q));
            let g = if r.unit() < 0.25 { 0.0 } else { 0.1 + 0.4 * r.unit() };
            for i in 0..len.min(n - at) {
                let w = (std::f64::consts::PI * i as f64 / len as f64).sin();
                x[at + i] = (b.tick1(r.gauss() as f64 * 0.5) * g * w) as f32;
            }
            at += len;
        }
        x
    }
    /// Delayed by a fractional offset (samples) and resampled by a drift.
    fn recorded(x: &[f32], offset: f64, drift_ppm: f64, len: usize) -> Vec<f32> {
        let pad = 400usize;
        let mut p = vec![0.0f32; x.len() + 2 * pad];
        p[pad..pad + x.len()].copy_from_slice(x);
        (0..len)
            .map(|n| {
                let pos = offset + n as f64 * (1.0 + drift_ppm * 1e-6);
                if pos < -200.0 || pos > x.len() as f64 + 200.0 { 0.0 } else { sample(&p, &p, -(pad as i64), pos, 1.0)[0] }
            })
            .collect()
    }
    #[test]
    fn synthetic_offsets_are_found_below_a_sample() {
        let a = scene(40.0, 3);
        let mut worst = 0.0f64;
        for (off, drift) in
            [(0.0, 0.0), (48000.0 * 7.3 + 0.37, 0.0), (-48000.0 * 5.0 - 0.6, 0.0), (48000.0 * 3.0 + 11.25, 45.0), (200000.5, -120.0)]
        {
            let b = recorded(&a, off, drift, 48000 * 24);
            let s = align(&a, &b, 48000, &SyncOpts::default()).unwrap();
            worst = worst.max((s.offset - off).abs());
            assert!((s.offset - off).abs() < 0.5, "{off}: {} (drift {})", s.offset, s.drift_ppm);
            assert!((s.drift_ppm - drift).abs() < 1.0, "{drift}: {}", s.drift_ppm);
            assert!(s.confidence > 0.8, "{s:?}");
            // in the middle of the overlap, where it matters
            let m = 48000.0 * 12.0;
            assert!((s.map(m) - (off + m * (1.0 + drift * 1e-6))).abs() < 0.3);
        }
        println!("sync: worst synthetic offset error {worst:.3} samples");
    }
    #[test]
    fn noisy_and_coloured_recordings_stay_within_a_millisecond() {
        let a = scene(60.0, 5);
        let off = 48000.0 * 13.0 + 321.0;
        let mut b = recorded(&a, off, 30.0, 48000 * 40);
        let mut eq = [Biquad::new(rbj::highpass(48000.0, 250.0, 0.7)), Biquad::new(rbj::lowpass(48000.0, 5000.0, 0.7))];
        let mut r = Rng(77);
        let sig = (crate::dsp::block::energy(&b) / b.len() as f64).sqrt() as f32;
        let mut hist = vec![0.0f32; 48000];
        for (i, v) in b.iter_mut().enumerate() {
            let y = eq[0].tick1(*v as f64);
            let y = eq[1].tick1(y) as f32;
            // a late reflection and independent noise at 3 dB SNR
            let echo = hist[(i + 48000 - 1337) % 48000];
            hist[i % 48000] = y;
            *v = 0.4 * (y + 0.4 * echo) + r.gauss() * sig * 0.4 * 0.7;
        }
        let mut a2 = a.clone();
        for v in &mut a2 {
            *v += r.gauss() * sig * 0.3;
        }
        let s = align(&a2, &b, 48000, &SyncOpts::default()).unwrap();
        for n in [0.0, 48000.0 * 20.0, 48000.0 * 40.0] {
            let e = (s.map(n) - (off + n * (1.0 + 30e-6))).abs() / 48.0;
            assert!(e < 1.0, "at {n}: {e} ms ({s:?})");
            println!("sync: noisy error {e:.4} ms");
        }
        assert!(s.confidence > 0.5, "{s:?}");
    }
    /// An hour with clocks 90 ppm apart (0.3 s at the end), one recorder started much later.
    /// The same two seconds again and again: no place is the right one, whatever noise each microphone has. With somebody over it who sings much more softly there is one.
    #[test]
    fn sound_that_repeats_itself() {
        let (one, song) = (scene(2.0, 8), scene(60.0, 9));
        for (sings, alone) in [(0.0f32, false), (0.2, true)] {
            let mut r = Rng(4);
            let mut mic = |from: usize, n: usize| (from..from + n).map(|i| one[i % one.len()] + sings * song[i] + 0.004 * r.gauss()).collect::<Vec<f32>>();
            let (a, b) = (mic(0, 48000 * 60), mic(48000 * 21, 48000 * 24));
            let s = align(&a, &b, 48000, &SyncOpts::default()).unwrap();
            assert_eq!(s.alone, alone, "{sings}: {s:?}");
            assert!(!alone || (s.offset - 48000.0 * 21.0).abs() < 1.0, "{s:?}");
        }
        let (a, b) = (scene(60.0, 5), recorded(&scene(60.0, 5), 48000.0 * 13.0, 0.0, 48000 * 24));
        assert!(align(&a, &b, 48000, &SyncOpts::default()).unwrap().alone);
    }
    #[test]
    fn hours_of_drift_are_followed() {
        let rate = 8000u32;
        let a = scene_at(3600.0, 21, rate as f64);
        let off = 400.0 * rate as f64 + 0.25;
        let drift = 90.0;
        let b = recorded(&a, off, drift, 3150 * rate as usize);
        let s = align(&a, &b, rate, &SyncOpts::default()).unwrap();
        assert!((s.drift_ppm - drift).abs() < 0.05 && s.confidence > 0.8, "{s:?}");
        for n in [0.0, 1500.0, 3150.0] {
            let n = n * rate as f64;
            assert!((s.map(n) - (off + n * (1.0 + drift * 1e-6))).abs() < 0.5, "{s:?}");
        }
    }
    /// Both at once: ten minutes apart, to either side, by another microphone in noise, and drifting; and what was not recorded together is not sure.
    #[test]
    fn noisy_copies_ten_minutes_apart() {
        let rate = 16000u32;
        let r = rate as f64;
        let a = scene_at(660.0, 31, r);
        let mut g = Rng(4711);
        let noisy = |x: &[f32], g: &mut Rng, level: f32| -> Vec<f32> {
            let mut eq = [Biquad::new(rbj::highpass(r, 250.0, 0.7)), Biquad::new(rbj::lowpass(r, 4000.0, 0.7))];
            let sig = (crate::dsp::block::energy(x) / x.len() as f64).sqrt() as f32;
            x.iter()
                .map(|v| {
                    let y = eq[0].tick1(*v as f64);
                    eq[1].tick1(y) as f32 + g.gauss() * sig * level
                })
                .collect()
        };
        let long = noisy(&a, &mut g, 0.3);
        for (secs, drift) in [(599.4, 0.0), (598.0, 25.0), (-599.4, 0.0), (-597.0, -25.0)] {
            let off = f64::abs(secs) * r + 0.37;
            let short = noisy(&recorded(&a, off, drift, 40 * rate as usize), &mut g, 0.6);
            let s = if secs > 0.0 { align(&long, &short, rate, &SyncOpts::default()) } else { align(&short, &long, rate, &SyncOpts::default()) }.unwrap_or_else(|| panic!("{secs}: nothing"));
            // where the short one lies on the long one, at its beginning and at its end
            for n in [0.0, 39.0 * r] {
                let want = off + n * (1.0 + drift * 1e-6);
                let got = if secs > 0.0 { s.map(n) } else { (n - s.offset) / (1.0 + s.drift_ppm * 1e-6) };
                assert!((got - want).abs() / r < 1e-3, "{secs} {drift}: {} ms at {n}: {s:?}", (got - want) / r * 1e3);
            }
            assert!(s.confidence > 0.5, "{secs} {drift}: {s:?}");
        }
        for seed in [77, 78, 79] {
            let other = noisy(&scene_at(40.0, seed, r), &mut g, 0.6);
            for (x, y) in [(&long, &other), (&other, &long)] {
                if let Some(s) = align(x, y, rate, &SyncOpts::default()) {
                    assert!(s.confidence < 0.35, "{seed}: {s:?}");
                }
            }
        }
    }
    #[test]
    fn large_offsets_and_unrelated_material() {
        // ten minutes apart
        let rate = 16000;
        let a = scene_at(640.0, 9, rate as f64);
        let off = 16000 * 596 + 17;
        let b = a[off..off + 16000 * 30].to_vec();
        let s = align(&a, &b, rate, &SyncOpts::default()).unwrap();
        assert!((s.offset - off as f64).abs() < 0.5 && s.confidence > 0.8, "{s:?}");
        let s = align(&b, &a, rate, &SyncOpts::default()).unwrap();
        assert!((s.offset + off as f64).abs() < 0.5, "{s:?}");
        // a different scene must not look like a match
        let c = scene_at(40.0, 1234, rate as f64);
        if let Some(s) = align(&&a[..16000 * 60], &c, rate, &SyncOpts::default()) {
            assert!(s.confidence < 0.35, "{s:?}");
        }
    }
}
