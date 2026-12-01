//! Onsets, tempo and beat grid (for beat-synced cutting and snapping).
use crate::dsp::fft::{Fft, RealFft};
use crate::dsp::math::{hann, log2_fast};
use rayon::prelude::*;

/// Novelty curve: how much new energy appears, per frame.
#[derive(Clone, Debug)]
pub struct Novelty {
    pub value: Vec<f32>,
    /// Amplitude of the bass (below 150 Hz): kicks.
    pub bass: Vec<f32>,
    /// Amplitude of everything.
    pub level: Vec<f32>,
    /// Samples per frame; frame i describes the attack at about sample i * hop.
    pub hop: usize,
}
const BANDS: usize = 40;
/// Log-band spectral flux at about 190 frames per second.
pub fn novelty(x: &[f32], rate: u32) -> Novelty {
    let scale = (rate as usize).div_ceil(50000).next_power_of_two();
    let (n, hop) = (1024 * scale, 256 * scale);
    let frames = x.len().div_ceil(hop);
    // band edges: 40 mel-like bands between 40 Hz and 16 kHz
    let mel = |hz: f64| 1127.0 * (1.0 + hz / 700.0).ln();
    let (lo, hi) = (mel(40.0), mel(16000.0f64.min(rate as f64 * 0.48)));
    let band: Vec<usize> = (0..=n / 2)
        .map(|k| {
            let m = mel(k as f64 * rate as f64 / n as f64);
            if m < lo || m >= hi { usize::MAX } else { ((m - lo) / (hi - lo) * BANDS as f64) as usize }
        })
        .collect();
    const CHUNK: usize = 1024;
    let parts: Vec<Vec<[f32; BANDS + 2]>> = (0..frames.div_ceil(CHUNK))
        .into_par_iter()
        .map(|c| {
            let mut fft = RealFft::<f32>::new(n);
            let win: Vec<f32> = (0..n).map(|i| hann(i, n) as f32).collect();
            let (mut buf, mut re, mut im) = (vec![0.0f32; n], vec![0.0f32; n / 2 + 1], vec![0.0f32; n / 2 + 1]);
            (c * CHUNK..((c + 1) * CHUNK).min(frames))
                .map(|f| {
                    let start = (f * hop) as i64 - n as i64 / 2;
                    for (i, b) in buf.iter_mut().enumerate() {
                        *b = usize::try_from(start + i as i64).ok().and_then(|k| x.get(k)).copied().unwrap_or(0.0) * win[i];
                    }
                    fft.forward(&buf, &mut re, &mut im);
                    let g = (2.0 / n as f32).powi(2);
                    let mut e = [0.0f32; BANDS + 2];
                    for k in 1..=n / 2 {
                        let p = (re[k] * re[k] + im[k] * im[k]) * g;
                        if band[k] != usize::MAX {
                            e[band[k].min(BANDS - 1)] += p;
                        }
                        if k as f64 * rate as f64 / (n as f64) < 150.0 {
                            e[BANDS] += p;
                        }
                        e[BANDS + 1] += p;
                    }
                    // compression: levels below about -70 dBFS do not count
                    let (bass, level) = (e[BANDS].sqrt(), e[BANDS + 1].sqrt());
                    let mut e = e.map(|v| log2_fast(1.0 + 3e5 * v));
                    (e[BANDS], e[BANDS + 1]) = (bass, level);
                    e
                })
                .collect()
        })
        .collect();
    let spec = parts.concat();
    // compare with two frames (10 ms) before: robust against the window's own slope
    let flux = |i: usize, k: usize| (spec[i][k] - if i >= 2 { spec[i - 2][k] } else { spec[0][k] }).max(0.0);
    let value = (0..frames).map(|i| (0..BANDS).map(|k| flux(i, k)).sum::<f32>() / BANDS as f32).collect();
    let of = |k: usize| spec.iter().map(|s| s[k]).collect();
    Novelty { value, bass: of(BANDS), level: of(BANDS + 1), hop }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Onset {
    pub sample: i64,
    /// Relative to the strongest onset of the recording.
    pub strength: f32,
}
/// Attacks of a mono signal. `sensitivity` 0 (only strong ones) .. 1.
pub fn onsets(x: &[f32], rate: u32, sensitivity: f32) -> Vec<Onset> {
    pick(&novelty(x, rate), x, rate, sensitivity)
}
fn pick(nv: &Novelty, x: &[f32], rate: u32, sensitivity: f32) -> Vec<Onset> {
    let v = &nv.value;
    let top = v.iter().fold(0.0f32, |m, a| m.max(*a));
    if top <= 0.0 {
        return vec![];
    }
    let s = sensitivity.clamp(0.0, 1.0);
    let fps = rate as f64 / nv.hop as f64;
    let (near, wide) = ((0.03 * fps).round() as usize, (0.25 * fps).round() as usize);
    let mut out: Vec<Onset> = vec![];
    for i in 0..v.len() {
        let (a, b) = (i.saturating_sub(near), (i + near + 1).min(v.len()));
        if v[a..b].iter().any(|w| *w > v[i]) {
            continue;
        }
        let (a, b) = (i.saturating_sub(wide), (i + wide / 2).min(v.len()));
        let mean = v[a..b].iter().sum::<f32>() / (b - a).max(1) as f32;
        if v[i] < (2.2 - s) * mean + (0.10 - 0.08 * s) * top {
            continue;
        }
        let p = refine(x, (i * nv.hop) as i64, nv.hop as i64);
        if out.last().is_none_or(|l| p - l.sample > (0.05 * rate as f64) as i64) {
            out.push(Onset { sample: p, strength: v[i] / top });
        }
    }
    out
}
/// Where the level rises most steeply near `c` (about 1 ms resolution).
fn refine(x: &[f32], c: i64, hop: i64) -> i64 {
    const B: i64 = 32;
    let at = |p: i64| usize::try_from(p).ok().filter(|k| *k >= 1 && *k < x.len()).map_or(0.0, |k| x[k] - x[k - 1]);
    let energy = |j: i64| (0..B).map(|t| at(j * B + t).powi(2)).sum::<f32>() + 1e-9;
    let (j0, j1) = ((c - 4 * hop).div_euclid(B), (c + 3 * hop).div_euclid(B));
    let e: Vec<f32> = (j0 - 4..=j1 + 2).map(energy).collect();
    let mut best = (f32::MIN, c);
    for j in j0..j1 {
        let k = (j - j0 + 4) as usize;
        let after = e[k] + e[k + 1];
        let before = e[k - 1] + e[k - 2] + e[k - 3] + e[k - 4];
        let s = (after / before).ln() + 0.2 * after.ln();
        if s > best.0 {
            best = (s, j * B);
        }
    }
    best.1.max(0)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct BeatGrid {
    /// Average tempo in beats per minute.
    pub bpm: f64,
    /// 0..1: how regular and salient the pulse is (below about 0.3 there is hardly a beat).
    pub confidence: f32,
    /// Beat positions in samples.
    pub beats: Vec<i64>,
    /// Where the tempo is another one from: sample, beats per minute. One entry for a steady recording.
    pub tempi: Vec<(i64, f64)>,
    /// Beats of a bar: 4, or 3 or 6 where the accents say so plainly.
    pub meter: u8,
    /// Index of the first downbeat within `beats`.
    pub downbeat: usize,
    /// The place of every beat in its bar, from 0. (A bar may be shorter where a song goes on with another tempo.)
    pub bar: Vec<u8>,
    pub downbeat_confidence: f32,
}
/// Tempo and beats of a mono signal; None for recordings without attacks or shorter than three seconds.
pub fn beats(x: &[f32], rate: u32) -> Option<BeatGrid> {
    if x.len() < rate as usize * 3 {
        return None;
    }
    let nv = novelty(x, rate);
    let fps = rate as f64 / nv.hop as f64;
    let n = nv.value.len();
    // detrend and normalize: local mean over 1 s removed, half-wave rectified, smoothed over 3 frames
    let half = (0.5 * fps) as usize;
    let mut pre = vec![0.0f64; n + 1];
    for i in 0..n {
        pre[i + 1] = pre[i] + nv.value[i] as f64;
    }
    let d: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half).min(n));
            (nv.value[i] as f64 - (pre[b] - pre[a]) / (b - a) as f64).max(0.0)
        })
        .collect();
    let mut o: Vec<f64> = (0..n).map(|i| 0.25 * d[i.saturating_sub(1)] + 0.5 * d[i] + 0.25 * d[(i + 1).min(n - 1)]).collect();
    let sd = (o.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    if sd < 1e-4 {
        return None;
    }
    o.iter_mut().for_each(|v| *v = (*v / sd).min(6.0));
    // kicks decide between a tempo and its double
    let rise = |v: &[f32]| -> Vec<f64> { (0..n).map(|i| (v[i] - v[i.saturating_sub(3)]).max(0.0) as f64).collect() };
    let (kicks, hits) = (rise(&nv.bass), rise(&nv.level));
    let (period, salience) = tempo_period(&o, &kicks, fps)?;
    let one = on_kicks(track(&o, period), &kicks, n);
    if one.len() < 4 {
        return None;
    }
    let ons = pick(&nv, x, rate, 0.6);
    let steady = place(&one, &ons, &nv, rate, x.len(), true);
    // a recording whose tempo changes: beats that follow it, where one tempo misses attacks or puts beats where nothing is
    let local = local_tempi(&o, &hits, fps, steady.bpm).map(|(p, s)| (on_kicks(track_by(&o, &p, fps), &kicks, n), s)).filter(|l| l.0.len() >= 4);
    let local = local.map(|(v, s)| (place(&v, &ons, &nv, rate, x.len(), false), v, s));
    let (g, idx, salience) = local.unwrap_or((steady, one, salience));
    let Placed { beats, bpm, tempi, hits } = g;
    if beats.len() < 2 {
        return None;
    }
    // regularity of the snapped beats and energy on the beat versus between
    let on_beat: f64 =
        idx.iter().map(|i| o[i.saturating_sub(1)..(*i + 2).min(n)].iter().fold(0.0f64, |m, v| m.max(*v))).sum::<f64>() / idx.len() as f64;
    let contrast = (on_beat / (o.iter().sum::<f64>() / n as f64).max(1e-9) / 6.0).min(1.0);
    let confidence = (salience.clamp(0.0, 1.0).sqrt() * 0.5 + contrast * 0.25 + hits * 0.25) as f32;
    // bars: the phase with the strongest bass and level accents
    // (of a recording without bass: of everything)
    let accents = |v: &[f32]| -> Vec<f64> {
        let of = |b: &i64| {
            let i = (*b as usize / nv.hop).min(n - 1);
            // rise within 60 ms after the beat
            let after = v[i..(i + 12).min(n)].iter().fold(0.0f32, |m, a| m.max(*a));
            let before = v[i.saturating_sub(6)..i.saturating_sub(1).max(1).min(n)].iter().fold(f32::MAX, |m, a| m.min(*a));
            (after - if before == f32::MAX { 0.0 } else { before }).max(0.0) as f64
        };
        beats.iter().map(of).collect()
    };
    let (bass, all) = (accents(&nv.bass), accents(&nv.level));
    let acc = if bass.iter().sum::<f64>() < 0.2 * all.iter().sum::<f64>() { all } else { bass };
    let meter = meter_of(&acc);
    let phase = phases(&acc, meter);
    let best = (0..meter).max_by(|a, b| phase[*a].total_cmp(&phase[*b])).unwrap_or(0);
    let second = (0..meter).filter(|p| *p != best).map(|p| phase[p]).fold(0.0, f64::max);
    let bar = if tempi.len() > 1 { bars_of(&acc, &beats, &tempi, meter) } else { (0..beats.len()).map(|i| ((i + meter - best) % meter) as u8).collect() };
    let best = bar.iter().position(|b| *b == 0).unwrap_or(0);
    Some(BeatGrid {
        bpm,
        confidence: confidence.clamp(0.0, 1.0),
        beats,
        tempi,
        meter: meter as u8,
        downbeat: best,
        bar,
        downbeat_confidence: ((phase[best] - second) / phase[best].max(1e-9)).clamp(0.0, 1.0) as f32,
    })
}
/// The mean accent of every place of bars of `m` beats.
fn phases(acc: &[f64], m: usize) -> Vec<f64> {
    (0..m).map(|p| acc.iter().skip(p).step_by(m).sum::<f64>() / acc.iter().skip(p).step_by(m).count().max(1) as f64).collect()
}
/// Beats of a bar by the accents of the beats: four, unless every third stands out and every fourth does not; six where every other of those threes is
/// accented less. Too few beats are four.
pub fn meter_of(acc: &[f64]) -> usize {
    let all = acc.iter().sum::<f64>() / acc.len().max(1) as f64;
    if acc.len() < 18 || all <= 0.0 {
        return 4;
    }
    // how far the strongest place stands out of the others
    let out = |m: usize| {
        let p = phases(acc, m);
        let best = p.iter().fold(0.0f64, |a, b| a.max(*b));
        (best - (p.iter().sum::<f64>() - best) / (m - 1) as f64) / all
    };
    let (four, three) = (out(4), out(3));
    if three < 0.25 || three < 1.6 * four {
        return 4;
    }
    let p = phases(acc, 6);
    let best = (0..6).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap_or(0);
    if (p[best] - p[(best + 3) % 6]) / all > 0.35 { 6 } else { 3 }
}
/// Where the bars begin when the tempo changes: every `m` beats, on those that are accented, and a new count where the accents say so, more easily
/// where the tempo is another one.
fn bars_of(acc: &[f64], beats: &[i64], tempi: &[(i64, f64)], m: usize) -> Vec<u8> {
    const AGAIN: f64 = 4.0;
    const AGAIN_HERE: f64 = 1.0;
    let mean = (acc.iter().sum::<f64>() / acc.len().max(1) as f64).max(1e-9);
    let here = |i: usize| {
        let (a, b) = (beats[i.saturating_sub(4)], beats[(i + 4).min(beats.len() - 1)]);
        tempi.iter().skip(1).any(|t| t.0 >= a && t.0 <= b)
    };
    let first = |i: usize, s: usize| if s == 0 { (acc[i] / mean).min(4.0) - 1.0 } else { 0.0 };
    let mut score: Vec<f64> = (0..m).map(|s| first(0, s)).collect();
    let mut back = vec![vec![0u8; m]];
    for i in 1..acc.len() {
        let again = if here(i) { AGAIN_HERE } else { AGAIN };
        let mut next = vec![0.0; m];
        let mut from = vec![0u8; m];
        for s in 0..m {
            let usual = (s + m - 1) % m;
            // (a new count begins with a bar)
            let b = (0..m).filter(|k| *k == usual || s == 0).map(|k| (score[k] - if k == usual { 0.0 } else { again }, k)).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((score[usual], usual));
            (next[s], from[s]) = (b.0 + first(i, s), b.1 as u8)
        }
        score = next;
        back.push(from)
    }
    let mut s = (0..m).max_by(|a, b| score[*a].total_cmp(&score[*b])).unwrap_or(0);
    let mut out = vec![0u8; acc.len()];
    for i in (0..acc.len()).rev() {
        out[i] = s as u8;
        s = back[i][s] as usize
    }
    out
}
/// Beats that lie between the kicks are half a beat late: hats are heard in more bands than a kick, and say less.
fn on_kicks(idx: Vec<usize>, kicks: &[f64], n: usize) -> Vec<usize> {
    if idx.len() < 8 {
        return idx;
    }
    let rise = |i: usize| kicks[i.saturating_sub(3)..(i + 8).min(n)].iter().fold(0.0f64, |m, v| m.max(*v));
    let mean = |v: &[usize]| v.iter().map(|i| rise(*i)).sum::<f64>() / v.len() as f64;
    let mut mid: Vec<usize> = idx.windows(2).map(|w| (w[0] + w[1]) / 2).collect();
    let (first, last) = (idx[1] - idx[0], idx[idx.len() - 1] - idx[idx.len() - 2]);
    if idx[0] >= first / 2 {
        mid.insert(0, idx[0] - first / 2)
    }
    if idx[idx.len() - 1] + last / 2 < n {
        mid.push(idx[idx.len() - 1] + last / 2)
    }
    // (below -46 dB there is no kick)
    if mean(&mid) > 1.5 * mean(&idx).max(0.005 / 1.5) { mid } else { idx }
}
/// Beats on their samples.
struct Placed {
    beats: Vec<i64>,
    bpm: f64,
    tempi: Vec<(i64, f64)>,
    /// Part of them on an attack.
    hits: f64,
}
/// Frames of beats on the attacks near them; `even`: on one line where most of them lie on one.
fn place(idx: &[usize], ons: &[Onset], nv: &Novelty, rate: u32, len: usize, even: bool) -> Placed {
    // beats on real attacks snap to them; the others keep the regular grid
    let tol = (0.045 * rate as f64) as i64;
    let raw: Vec<i64> = idx.iter().map(|i| (*i * nv.hop) as i64).collect();
    let snapped: Vec<Option<i64>> = raw
        .iter()
        .map(|b| {
            let k = ons.partition_point(|o| o.sample < *b - tol);
            ons[k..].iter().take_while(|o| o.sample <= *b + tol).max_by(|a, c| a.strength.total_cmp(&c.strength)).map(|o| o.sample)
        })
        .collect();
    // a steady recording follows one line: fit it robustly through the snapped beats
    let pts: Vec<(f64, f64)> = snapped.iter().enumerate().filter_map(|(i, s)| s.map(|v| (i as f64, v as f64))).collect();
    let line = (even && pts.len() >= 8).then(|| robust_line(&pts)).flatten();
    let mut beats = vec![];
    let steady = line.is_some_and(|(a, b)| {
        let within = pts.iter().filter(|(i, v)| (v - (a + b * i)).abs() < 0.03 * rate as f64).count();
        within * 10 >= pts.len() * 8
    });
    for (i, r) in raw.iter().enumerate() {
        let grid = line.filter(|_| steady).map(|(a, b)| a + b * i as f64);
        let v = match (grid, snapped[i]) {
            // on a steady grid an attack close to the line wins, strays are ignored
            (Some(g), Some(s)) if (s as f64 - g).abs() < 0.012 * rate as f64 => s,
            (Some(g), _) => g.round() as i64,
            (None, Some(s)) => s,
            (None, None) => *r,
        };
        if v >= 0 && (v as usize) < len && beats.last().is_none_or(|l| v > *l) {
            beats.push(v);
        }
    }
    let span = beats.last().zip(beats.first()).map_or(0, |(b, a)| b - a) as f64;
    let mean = span / beats.len().saturating_sub(1).max(1) as f64;
    let bpm = 60.0 * rate as f64 / if steady { line.map_or(mean, |l| l.1) } else { mean.max(1.0) };
    let hits = snapped.iter().flatten().count() as f64 / snapped.len().max(1) as f64;
    let tempi = if steady { vec![(0, bpm)] } else { tempi_of(&beats, rate, bpm) };
    Placed { beats, bpm, tempi, hits }
}
/// Tempi of a list of beats: a new one where the beats are more than 3 % nearer or farther for longer than three of them.
fn tempi_of(beats: &[i64], rate: u32, bpm: f64) -> Vec<(i64, f64)> {
    if beats.len() < 8 {
        return vec![(0, bpm)];
    }
    let gaps: Vec<f64> = beats.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
    let middle = |v: &[f64]| {
        let mut v = v.to_vec();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let smooth: Vec<f64> = (0..gaps.len()).map(|i| middle(&gaps[i.saturating_sub(2)..(i + 3).min(gaps.len())])).collect();
    let mut out: Vec<(usize, usize)> = vec![];
    let mut from = 0;
    for i in 1..=smooth.len() {
        let here = middle(&smooth[from..i]);
        if i == smooth.len() || i - from >= 3 && i + 3 <= smooth.len() && smooth[i..i + 3].iter().all(|g| (g / here - 1.0).abs() > 0.03) {
            out.push((from, i));
            from = i
        }
    }
    out.iter().enumerate().map(|(k, (a, b))| (if k == 0 { 0 } else { beats[*a] }, (60.0 * rate as f64 / (gaps[*a..*b].iter().sum::<f64>() / (b - a) as f64) * 100.0).round() / 100.0)).collect()
}
/// Beats per minute that are looked for: 48 in an octave from 45.
const TEMPI: usize = 109;
fn tempo_at(c: usize) -> f64 {
    45.0 * 2f64.powf(c as f64 / 48.0)
}
/// Tempo (`tempo_at`) at every half second, and how much repeats at it, of a recording whose tempo changes: the strongest pulse of eight seconds around
/// it, along a path that changes little or seldom. `one`: the tempo of the whole; None when there is no other one.
fn local_tempi(o: &[f64], hits: &[f64], fps: f64, one: f64) -> Option<(Vec<usize>, f64)> {
    let win = ((8.0 * fps) as usize).min(o.len());
    let hop = (0.5 * fps) as usize;
    if win < (4.0 * fps) as usize {
        return None;
    }
    let steps = o.len().div_ceil(hop);
    let periods: Vec<f64> = (0..TEMPI).map(|c| 60.0 * fps / tempo_at(c)).collect();
    let lags = (win as f64 * 0.7) as usize;
    let score: Vec<(Vec<f64>, Vec<f64>, Vec<f64>)> = (0..steps)
        .into_par_iter()
        .map(|w| {
            let a = (w * hop + hop / 2).saturating_sub(win / 2).min(o.len() - win);
            let Some(ac) = autocorrelation(&o[a..a + win], lags, fps) else { return (vec![0.0; TEMPI], vec![0.0; TEMPI], vec![0.0; TEMPI]) };
            let hc = autocorrelation(&hits[a..a + win], lags, fps);
            let near = |ac: &[f64], l: f64| -> Option<f64> {
                let r = 1.0 + 0.008 * l;
                let (x, y) = ((l - r).floor().max(1.0) as usize, (l + r).ceil() as usize);
                (y < ac.len()).then(|| ac[x..=y].iter().fold(f64::MIN, |m, v| m.max(*v)))
            };
            let both = |l: f64| Some(0.75 * near(&ac, l)? + 0.25 * hc.as_ref().map_or(Some(0.0), |k| near(k, l))?);
            let v: Vec<f64> = periods
                .iter()
                .map(|p| {
                    let Some(b1) = both(*p) else { return 0.0 };
                    let b2 = both(2.0 * p);
                    let sum = [(Some(b1), 1.0), (b2, 1.0), (both(4.0 * p), 0.8)].into_iter().filter_map(|(v, k)| v.map(|v| (v * k, k))).fold((0.0, 0.0), |m, x| (m.0 + x.0, m.1 + x.1));
                    let comb = (sum.0 / sum.1).max(0.0);
                    let prior = (-0.5 * ((60.0 * fps / p / 118.0).log2() / 0.6).powi(2)).exp();
                    // what does not repeat after a beat, but after two, is none: by how loud it is
                    let own = hc.as_ref().map_or(1.0, |h| {
                        let (p1, p2) = (near(h, *p).unwrap_or(0.0), near(h, 2.0 * p).unwrap_or(0.0));
                        // (where loudness repeats neither way, it says nothing)
                        if p2 < 0.15 { 1.0 } else { ((p1 / p2 - 0.3) / 0.5).clamp(0.0, 1.0) }
                    });
                    comb * prior * (0.15 + 0.85 * own)
                })
                .collect();
            let top = v.iter().fold(0.0f64, |m, x| m.max(*x));
            // where nothing repeats, nothing is said
            let say = (top / 0.1).min(1.0) / top.max(1e-9);
            (v.iter().map(|x| x * say).collect(), periods.iter().map(|p| near(&ac, *p).unwrap_or(0.0)).collect(), periods.iter().map(|p| hc.as_ref().and_then(|h| near(h, *p)).unwrap_or(0.0)).collect())
        })
        .collect();
    // (the double and the half of a tempo are the same one, more often than not)
    let cost = |d: usize| if (45..=51).contains(&d) { 3.0 } else { (0.06 * d as f64).min(1.2) };
    let mut best = score[0].0.clone();
    let mut back: Vec<Vec<u8>> = vec![vec![0; TEMPI]];
    for (s, _, _) in &score[1..] {
        let (far, f) = best.iter().enumerate().fold((f64::MIN, 0), |m, (i, v)| if *v > m.0 { (*v, i) } else { m });
        let mut next = vec![0.0; TEMPI];
        let mut from = vec![0u8; TEMPI];
        for c in 0..TEMPI {
            let mut b = (far - cost(c.abs_diff(f)).max(1.2), f);
            for k in c.saturating_sub(20)..(c + 21).min(TEMPI) {
                let v = best[k] - cost(c.abs_diff(k));
                if v > b.0 {
                    b = (v, k)
                }
            }
            next[c] = b.0 + s[c];
            from[c] = b.1 as u8
        }
        best = next;
        back.push(from)
    }
    let mut c = (0..TEMPI).max_by(|a, b| best[*a].total_cmp(&best[*b]))?;
    let mut path = vec![0usize; steps];
    for w in (0..steps).rev() {
        path[w] = c;
        c = back[w][c] as usize
    }
    let salience = path.iter().zip(&score).map(|(c, s)| s.1[*c].max(0.0)).sum::<f64>() / steps as f64;
    // is it another tempo at all: for two seconds at least nothing repeats at the one tempo and something does at this, or as much and as loud twice as often
    let c1 = (0..TEMPI).min_by(|a, b| (tempo_at(*a) / one).ln().abs().total_cmp(&(tempo_at(*b) / one).ln().abs())).unwrap_or(0);
    let other = path.iter().zip(&score).filter(|(c, s)| {
        let (is, was) = (s.1[**c], s.1[c1]);
        let up = **c as i64 - c1 as i64;
        // (every other beat is louder than the ones between in much music: that is no slower one while there is anything between)
        let (twice, half) = ((up - 48).abs() <= 2, (up + 48).abs() <= 2);
        is > 0.3 && (was < if half { 0.2 } else { 0.7 } * is || twice && is > 0.8 * was && s.2[**c] > 0.5 && s.2[**c] > 0.85 * s.2[c1])
    });
    let other = other.count();
    if other < 4 {
        return None;
    }
    Some((path, salience))
}
/// Normalized autocorrelation up to `lags` of at most four minutes from the middle.
fn autocorrelation(o: &[f64], lags: usize, fps: f64) -> Option<Vec<f64>> {
    let take = o.len().min((240.0 * fps) as usize);
    let s = &o[(o.len() - take) / 2..(o.len() - take) / 2 + take];
    let mean = s.iter().sum::<f64>() / s.len() as f64;
    let m = (2 * s.len()).next_power_of_two();
    let mut f = Fft::<f64>::new(m);
    let (mut re, mut im) = (vec![0.0; m], vec![0.0; m]);
    for (r, v) in re.iter_mut().zip(s) {
        *r = v - mean;
    }
    f.forward(&mut re, &mut im);
    for (r, i) in re.iter_mut().zip(im.iter_mut()) {
        *r = *r * *r + *i * *i;
        *i = 0.0;
    }
    f.forward(&mut re, &mut im);
    let r0 = re[0] / s.len() as f64;
    (r0 > 0.0).then(|| (0..lags.min(s.len() - 1)).map(|l| re[l] / (s.len() - l) as f64 / r0).collect())
}
/// Beat period in frames and its salience, from the autocorrelation with a preference for moderate tempi.
fn tempo_period(o: &[f64], kicks: &[f64], fps: f64) -> Option<(f64, f64)> {
    let max_lag = ((8.0 * 60.0 / 44.0) * fps) as usize + 2;
    let ac = autocorrelation(o, max_lag, fps)?;
    let kc = autocorrelation(kicks, max_lag, fps);
    let look = |ac: &[f64], l: f64| -> f64 {
        let i = l as usize;
        if i + 1 >= ac.len() { 0.0 } else { ac[i] + (ac[i + 1] - ac[i]) * (l - i as f64) }
    };
    let at = |l: f64| look(&ac, l);
    // A pattern that repeats every bar has energy only at multiples of the bar frequency: the Fourier view rejects periods that merely occur
    // between some attacks (dotted figures), where the autocorrelation is fooled.
    // tempi from 45 to 215; their subdivisions are looked at too
    let (lp, l0, l1) = (60.0 / 430.0 * fps, 60.0 / 215.0 * fps, 60.0 / 45.0 * fps);
    let steps = ((l1 - lp) / 0.25) as usize;
    let win = ((12.0 * fps) as usize).min(o.len());
    let starts: Vec<usize> = (0..=(o.len() - win) / (win / 2).max(1)).map(|k| k * (win / 2)).take(40).collect();
    let pulse: Vec<f64> = (0..steps)
        .into_par_iter()
        .map(|i| {
            let w = std::f64::consts::TAU / (lp + 0.25 * i as f64);
            let (dc, ds) = (w.cos(), w.sin());
            starts
                .iter()
                .map(|a| {
                    let (mut c, mut s, mut re, mut im) = (1.0f64, 0.0f64, 0.0, 0.0);
                    for (k, v) in o[*a..a + win].iter().enumerate() {
                        let h = v * (0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / win as f64).cos());
                        re += h * c;
                        im += h * s;
                        (c, s) = (c * dc - s * ds, s * dc + c * ds);
                    }
                    re.hypot(im)
                })
                .sum::<f64>()
        })
        .collect();
    let mut best = (f64::MIN, 0.0);
    let skip = ((l0 - lp) / 0.25).ceil() as usize;
    let mut l = lp + 0.25 * skip as f64;
    let mut at_i = skip;
    let top = pulse[skip..].iter().fold(1e-12f64, |m, v| m.max(*v));
    while l < l1 && at_i < steps {
        // Bars repeat: multiples by powers of two (or three and six in triple time) separate the beat from dotted and triplet figures, which
        // are strong at short lags only.
        let both = |l: f64| 0.75 * at(l) + 0.25 * kc.as_ref().map_or(0.0, |k| look(k, l));
        let duple = (both(l) + both(2.0 * l) + 1.2 * both(4.0 * l) + 0.8 * both(8.0 * l)) / 4.0;
        let triple = (both(l) + 1.2 * both(3.0 * l) + both(6.0 * l)) / 3.2;
        let comb = duple.max(0.9 * triple);
        let bpm = 60.0 * fps / l;
        let prior = (-0.5 * ((bpm / 118.0).log2() / 0.6).powi(2)).exp();
        // the pulse of the subdivision counts for the beat too
        let sub = ((0.5 * l - lp) / 0.25).round().max(0.0) as usize;
        let seen = pulse[at_i].max(0.5 * pulse.get(sub).copied().unwrap_or(0.0)) / top;
        let score = comb * prior * (0.15 + seen);
        if score > best.0 {
            best = (score, l);
        }
        l += 0.25;
        at_i += 1;
    }
    if best.1 == 0.0 {
        return None;
    }
    let mut p = best.1;
    // kicks on what looks like the off-beat: the real tempo is twice as fast
    if let Some(kc) = &kc {
        let near = |l: f64| (-4..=4).map(|q| look(kc, l + q as f64 * 0.5)).fold(f64::MIN, f64::max);
        if 60.0 * fps / p < 105.0 && near(p) > 0.1 && near(0.5 * p) > 0.65 * near(p) {
            p *= 0.5;
        } else if 60.0 * fps / p > 120.0 && near(2.0 * p) > 0.1 && near(p) < 0.35 * near(2.0 * p) {
            // every other pulse has no kick: those are eighths
            p *= 2.0;
        }
    }
    // refine on a far multiple: the eighth repetition fixes the period to a small fraction of a frame
    for k in [2.0f64, 4.0, 8.0] {
        let mut b = (f64::MIN, p);
        for q in -12..=12 {
            let c = p * k + q as f64 * 0.25;
            let v = at(c - 0.5) + 2.0 * at(c) + at(c + 0.5);
            if v > b.0 {
                b = (v, c / k);
            }
        }
        if b.0 > 0.0 {
            p = b.1;
        }
    }
    Some((p, at(p).max(0.0)))
}
/// Dynamic programming beat tracker (Ellis 2007): frames of the beats.
fn track(o: &[f64], period: f64) -> Vec<usize> {
    const TIGHT: f64 = 100.0;
    let n = o.len();
    let (near, far) = ((period * 0.5).round() as usize, (period * 2.0).round() as usize);
    if near == 0 || n <= far {
        return vec![];
    }
    let cost: Vec<f64> = (near..=far).map(|l| -TIGHT * (l as f64 / period).ln().powi(2)).collect();
    follow(o, near, 1.5 * period, &|_| &cost)
}
/// The best chain of frames: `cost(i)[k]` for a beat at frame i that is `near + k` frames behind the one before; it ends within `tail` of the end.
fn follow<'a>(o: &[f64], near: usize, tail: f64, cost: &(dyn Fn(usize) -> &'a Vec<f64> + '_)) -> Vec<usize> {
    let n = o.len();
    let mut score = vec![0.0f64; n];
    let mut back = vec![usize::MAX; n];
    let top = o.iter().fold(0.0f64, |m, v| m.max(*v));
    let mut open = true;
    for i in 0..n {
        let mut b = (f64::MIN, usize::MAX);
        for (k, c) in cost(i).iter().enumerate() {
            let l = near + k;
            if i < l {
                break;
            }
            let v = score[i - l] + c;
            if v > b.0 {
                b = (v, i - l);
            }
        }
        if b.1 == usize::MAX || (open && o[i] < 0.01 * top) {
            score[i] = o[i];
        } else {
            score[i] = o[i] + b.0;
            back[i] = b.1;
            open = false;
        }
    }
    // end on the best of the last period and a half
    let from = n.saturating_sub(tail as usize);
    let mut i = (from..n).max_by(|a, b| score[*a].total_cmp(&score[*b])).unwrap_or(n - 1);
    let mut out = vec![i];
    while back[i] != usize::MAX {
        i = back[i];
        out.push(i);
    }
    out.reverse();
    out
}
/// The same where the tempo changes (`local_tempi`): around a change both the one before and the one behind it are right.
fn track_by(o: &[f64], tempi: &[usize], fps: f64) -> Vec<usize> {
    const TIGHT: f64 = 100.0;
    const OTHER: f64 = 0.5;
    let n = o.len();
    let hop = (0.5 * fps) as usize;
    let least = tempi.iter().min().zip(tempi.iter().max());
    let Some((slow, fast)) = least.map(|(a, b)| (60.0 * fps / tempo_at(*a), 60.0 * fps / tempo_at(*b))) else { return vec![] };
    let (near, far) = ((fast * 0.5).round() as usize, (slow * 2.0).round() as usize);
    if near == 0 || n <= far {
        return vec![];
    }
    // the cost of a distance by what is right there: the tempo here, or one within four seconds
    let here: Vec<Vec<usize>> = (0..tempi.len())
        .map(|w| {
            let mut v: Vec<usize> = [0i64, -2, 2, -4, 4, -6, 6, -8, 8].iter().filter_map(|d| tempi.get(usize::try_from(w as i64 + d).ok()?).copied()).collect();
            let first = v[0];
            v.sort();
            v.dedup();
            v.sort_by_key(|c| *c != first);
            v
        })
        .collect();
    let mut tables: std::collections::HashMap<Vec<usize>, Vec<f64>> = Default::default();
    for v in &here {
        if !tables.contains_key(v) {
            let table = (near..=far)
                .map(|l| {
                    v.iter()
                        .enumerate()
                        .map(|(k, c)| -TIGHT * (l as f64 * tempo_at(*c) / (60.0 * fps)).ln().powi(2) - if k > 0 { OTHER } else { 0.0 })
                        .fold(f64::MIN, f64::max)
                })
                .collect();
            tables.insert(v.clone(), table);
        }
    }
    let of: Vec<&Vec<f64>> = here.iter().map(|v| &tables[v]).collect();
    follow(o, near, 1.5 * 60.0 * fps / tempo_at(*tempi.last().unwrap_or(&0)), &|i| of[(i / hop).min(of.len() - 1)])
}
/// Theil-Sen style line through (index, sample) points: (offset, slope).
fn robust_line(p: &[(f64, f64)]) -> Option<(f64, f64)> {
    let n = p.len();
    let gap = (n / 3).max(1);
    let mut s: Vec<f64> = (0..n - gap).map(|i| (p[i + gap].1 - p[i].1) / (p[i + gap].0 - p[i].0)).collect();
    let k = s.len() / 2;
    let slope = *s.select_nth_unstable_by(k, f64::total_cmp).1;
    let mut r: Vec<f64> = p.iter().map(|(i, v)| v - slope * i).collect();
    let k = r.len() / 2;
    let off = *r.select_nth_unstable_by(k, f64::total_cmp).1;
    // least squares over the inliers
    let tol = 0.12 * slope;
    let q: Vec<&(f64, f64)> = p.iter().filter(|(i, v)| (v - off - slope * i).abs() < tol).collect();
    if q.len() < 4 {
        return None;
    }
    let m = q.len() as f64;
    let (mx, my) = (q.iter().map(|p| p.0).sum::<f64>() / m, q.iter().map(|p| p.1).sum::<f64>() / m);
    let sxy: f64 = q.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let sxx: f64 = q.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let b = sxy / sxx.max(1e-9);
    Some((my - b * mx, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::math::Rng;
    /// Kick on every beat, snare on 2 and 4, hats on eighths, bass line.
    fn groove(bpm: f64, secs: f64, start: f64, swing: f64) -> (Vec<f32>, Vec<i64>) {
        let n = (secs * 48000.0) as usize;
        let mut x = vec![0.0f32; n];
        let mut r = Rng(5);
        let p = 60.0 / bpm;
        let mut beats = vec![];
        let mut k = 0;
        loop {
            let t = start + k as f64 * p;
            if t > secs - 0.3 {
                break;
            }
            beats.push((t * 48000.0) as i64);
            let mut add = |t: f64, f: &mut dyn FnMut(f64) -> f64, len: f64| {
                let a = (t * 48000.0) as usize;
                for i in 0..(len * 48000.0) as usize {
                    if a + i < n {
                        x[a + i] += f(i as f64 / 48000.0) as f32;
                    }
                }
            };
            let accent = if k % 4 == 0 { 0.8 } else { 0.5 };
            add(
                t,
                &mut |u| {
                    (2.0 * std::f64::consts::PI * (55.0 * u + 8.0 * (1.0 - (-u * 40.0).exp()) / 1.0)).sin() * (-u * 14.0).exp() * accent
                },
                0.3,
            );
            if k % 2 == 1 {
                add(t, &mut |u| r.gauss() as f64 * (-u * 25.0).exp() * 0.2, 0.2);
            }
            add(t + p * (0.5 + swing), &mut |u| r.gauss() as f64 * (-u * 90.0).exp() * 0.08, 0.05);
            k += 1;
        }
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f64 / 48000.0;
            *v += (0.04 * (2.0 * std::f64::consts::PI * 220.0 * t).sin() + 0.03 * (2.0 * std::f64::consts::PI * 329.6 * t).sin()) as f32
                + r.gauss() * 0.002;
        }
        (x, beats)
    }
    #[test]
    fn tempo_and_beats_of_steady_grooves() {
        for (bpm, start, swing) in
            [(84.0, 0.31, 0.0), (100.0, 0.05, 0.08), (120.0, 0.7, 0.0), (128.5, 0.2, 0.0), (141.3, 0.44, 0.0), (160.0, 0.1, 0.0)]
        {
            let (x, truth) = groove(bpm, 24.0, start, swing);
            let g = beats(&x, 48000).unwrap();
            assert!((g.bpm / bpm - 1.0).abs() < 0.002, "{bpm}: {}", g.bpm);
            let tol = 48 * 17;
            let hit = truth.iter().filter(|t| g.beats.iter().any(|b| (*b - **t).abs() < tol)).count() as f64 / truth.len() as f64;
            let prec = g.beats.iter().filter(|b| truth.iter().any(|t| (**b - *t).abs() < tol)).count() as f64 / g.beats.len() as f64;
            let f = 2.0 * hit * prec / (hit + prec);
            assert!(f > 0.95, "{bpm}: F {f} ({hit} {prec})");
            assert!(g.confidence > 0.4, "{bpm}: {}", g.confidence);
            assert_eq!(g.tempi, [(0, g.bpm)], "{bpm}: one tempo");
            // bars start on the accented beat
            let d = g.beats[g.downbeat];
            let k = truth.iter().position(|t| (*t - d).abs() < tol);
            assert_eq!(k.map(|k| k % 4), Some(0), "{bpm}: downbeat");
        }
    }
    /// Clicks (a higher one on the first of four) where the tempo is `bpm(t)`: the signal and the places of the beats. `off`: what is heard between them,
    /// on the eighths.
    fn clicks(secs: f64, start: f64, off: f32, loose: f64, bpm: &dyn Fn(f64) -> f64) -> (Vec<f32>, Vec<i64>) {
        let n = (secs * 48000.0) as usize;
        let mut r = Rng(11);
        let mut x: Vec<f32> = (0..n).map(|_| r.gauss() * 0.0005).collect();
        let (mut t, mut k, mut beats) = (start, 0, vec![]);
        let mut add = |t: f64, hz: f64, g: f32| {
            let a = (t * 48000.0) as usize;
            for i in 0..1600.min(n.saturating_sub(a)) {
                let u = i as f64 / 48000.0;
                x[a + i] += g * ((std::f64::consts::TAU * hz * u).sin() * (-u * 180.0).exp()) as f32;
            }
        };
        while t < secs - 0.2 {
            let at = t + loose * r.gauss() as f64;
            beats.push((at * 48000.0) as i64);
            add(at, if k % 4 == 0 { 1600.0 } else { 1000.0 }, if k % 4 == 0 { 0.6 } else { 0.4 });
            let p = 60.0 / bpm(t);
            if off > 0.0 {
                add(t + 0.5 * p, 3000.0, off)
            }
            t += p;
            k += 1
        }
        (x, beats)
    }
    /// Drums over chords at one tempo and then at another one: both are found, and where the second begins.
    #[test]
    fn a_groove_that_changes_its_tempo() {
        for (a, b, secs) in [(100.0, 132.0, 20.0), (128.0, 96.0, 24.0), (120.0, 124.5, 30.0), (84.0, 141.0, 16.0)] {
            let (mut x, mut truth) = groove(a, secs, 0.2, 0.0);
            let (y, more) = groove(b, secs, 0.1, 0.0);
            let cut = x.len() as i64;
            x.extend(&y);
            truth.extend(more.iter().map(|m| m + cut));
            let g = beats(&x, 48000).unwrap();
            let f = f_measure(&g.beats, &truth);
            println!("{a} to {b}: F {f:.3}, {:?}, confidence {:.2}", g.tempi, g.confidence);
            assert!(f >= 0.95 && g.confidence > 0.4, "{a} to {b}: F {f}, {}", g.confidence);
            let (p, q) = (g.tempi[0].1, g.tempi[g.tempi.len() - 1].1);
            assert!((p / a - 1.0).abs() < 0.02 && (q / b - 1.0).abs() < 0.02, "{a} to {b}: {:?}", g.tempi);
            let at = g.tempi.iter().find(|t| (t.1 / b - 1.0).abs() < 0.02).unwrap().0;
            assert!((at - cut).abs() < 48000 * 2, "{a} to {b}: changes at {:.2} s", at as f64 / 48000.0);
            assert!(g.tempi.len() <= 3, "{a} to {b}: {:?}", g.tempi);
        }
    }
    /// F-measure of what was found, within 40 ms.
    fn f_measure(found: &[i64], truth: &[i64]) -> f64 {
        let tol = 48 * 40;
        let hit = truth.iter().filter(|t| found.iter().any(|b| (*b - **t).abs() <= tol)).count() as f64 / truth.len() as f64;
        let prec = found.iter().filter(|b| truth.iter().any(|t| (**b - *t).abs() <= tol)).count() as f64 / found.len().max(1) as f64;
        if hit + prec > 0.0 { 2.0 * hit * prec / (hit + prec) } else { 0.0 }
    }
    /// aud-beats: click tracks whose tempo changes.
    #[test]
    fn beats_of_clicks_whose_tempo_changes() {
        let step = |at: Vec<(f64, f64)>| move |t: f64| at.iter().rev().find(|x| t >= x.0).map_or(at[0].1, |x| x.1);
        let ramp = |a: f64, b: f64, s: f64, e: f64| move |t: f64| a + (b - a) * ((t - s) / (e - s)).clamp(0.0, 1.0);
        type Tempo = Box<dyn Fn(f64) -> f64>;
        let mut all: Vec<(String, Tempo)> = vec![];
        // (an eighth of 70 is a beat of 140: what an eighth is cannot be told of tempi below 75)
        for b in [50.0, 60.0, 70.0, 80.0, 92.0, 100.0, 120.0, 140.0, 165.0, 190.0] {
            all.push((format!("{b}"), Box::new(move |_| b)));
        }
        for (a, b) in [(100.0, 140.0), (140.0, 100.0), (120.0, 126.0), (90.0, 150.0), (160.0, 120.0), (70.0, 140.0), (140.0, 70.0), (112.0, 84.0)] {
            all.push((format!("{a} to {b}"), Box::new(step(vec![(0.0, a), (20.0, b)]))));
            all.push((format!("{a} and {b} at the end"), Box::new(step(vec![(0.0, a), (33.0, b)]))));
            all.push((format!("{a} and {b} from the beginning"), Box::new(step(vec![(0.0, a), (7.0, b)]))));
        }
        all.push(("three tempi".into(), Box::new(step(vec![(0.0, 120.0), (13.0, 90.0), (27.0, 160.0)]))));
        all.push(("and back".into(), Box::new(step(vec![(0.0, 110.0), (15.0, 132.0), (26.0, 110.0)]))));
        all.push(("faster".into(), Box::new(ramp(90.0, 150.0, 4.0, 36.0))));
        all.push(("slower".into(), Box::new(ramp(140.0, 85.0, 4.0, 36.0))));
        all.push(("slower at the end".into(), Box::new(ramp(120.0, 96.0, 28.0, 40.0))));
        all.push(("as people play".into(), Box::new(|t: f64| 118.0 + 7.0 * (t * 0.35).sin())));
        let mut bad = vec![];
        for (name, bpm) in &all {
            for (what, off, loose) in [("clicks", 0.0, 0.0), ("with eighths", 0.12, 0.0), ("loose", 0.0, 0.006)] {
                let (x, truth) = clicks(40.0, 0.4, off, loose, bpm);
                if off > 0.0 && (0..400).any(|k| bpm(k as f64 * 0.1) < 75.0) {
                    continue;
                }
                let g = beats(&x, 48000).unwrap();
                let f = f_measure(&g.beats, &truth);
                // bars begin on the first of four (where its tempo is found, so are its bars)
                let loud: Vec<i64> = truth.iter().step_by(4).copied().collect();
                let bars: Vec<i64> = g.beats.iter().zip(&g.bar).filter(|b| *b.1 == 0).map(|b| *b.0).collect();
                let on = bars.iter().filter(|b| loud.iter().any(|t| (**b - t).abs() <= 48 * 40)).count();
                if on * 10 < bars.len() * 8 {
                    bad.push(format!("{name} {what}: {on} of {} bars", bars.len()))
                }
                println!("{name} {what}: {on}/{} bars, F {f:.3}, {:.1} bpm, confidence {:.2}", bars.len(), g.bpm, g.confidence);
                if f < 0.95 {
                    bad.push(format!("{name} {what}: {f:.3}"))
                }
            }
        }
        assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
    }
    /// Kicks with the accents of a bar, hats between them, from `start` on at the tempi of its parts (bpm, seconds).
    fn in_bars(accents: &[f64], parts: &[(f64, f64)], start: f64) -> (Vec<f32>, Vec<i64>) {
        let secs: f64 = start + parts.iter().map(|p| p.1).sum::<f64>();
        let n = (secs * 48000.0) as usize;
        let mut x = vec![0.0f32; n];
        let mut r = Rng(11);
        let (mut beats, mut k, mut t) = (vec![], 0usize, start);
        let mut until = start;
        for (bpm, len) in parts {
            until += len;
            let p = 60.0 / bpm;
            while t < until - 0.05 && t < secs - 0.3 {
                beats.push((t * 48000.0) as i64);
                let amp = 0.8 * accents[k % accents.len()];
                let a = (t * 48000.0) as usize;
                for i in 0..14400.min(n - a) {
                    let u = i as f64 / 48000.0;
                    x[a + i] += ((std::f64::consts::TAU * (55.0 * u + 8.0 * (1.0 - (-u * 40.0).exp()))).sin() * (-u * 14.0).exp() * amp) as f32;
                }
                let h = ((t + p * 0.5) * 48000.0) as usize;
                for i in 0..2400.min(n.saturating_sub(h)) {
                    x[h + i] += (r.gauss() as f64 * (-(i as f64) / 530.0).exp() * 0.06) as f32;
                }
                t += p;
                k += 1
            }
        }
        for (i, v) in x.iter_mut().enumerate() {
            *v += (0.04 * (std::f64::consts::TAU * 220.0 * i as f64 / 48000.0).sin()) as f32 + r.gauss() * 0.002
        }
        (x, beats)
    }
    /// aud-beats: bars of three and six are found by their accents, at several tempi and when the tempo changes, and begin where they do; bars of four and two
    /// beats, and beats that are all alike, are four as ever.
    #[test]
    fn bars_of_three_and_six() {
        let mut bad = vec![];
        for (what, accents, meter) in [
            ("three", vec![1.0, 0.45, 0.45], 3usize),
            ("three, softly", vec![1.0, 0.7, 0.65], 3),
            ("six", vec![1.0, 0.35, 0.35, 0.6, 0.35, 0.35], 6),
            ("four", vec![1.0, 0.5, 0.7, 0.5], 4),
            ("four, like a march", vec![1.0, 0.6, 0.6, 0.6], 4),
            ("two", vec![1.0, 0.5], 4),
            ("alike", vec![0.8], 4),
        ] {
            for parts in [vec![(84.0, 24.0)], vec![(100.0, 24.0)], vec![(126.0, 24.0)], vec![(92.0, 14.0), (118.0, 14.0)]] {
                for start in [0.0, 0.43] {
                    let (x, truth) = in_bars(&accents, &parts, start);
                    let g = beats(&x, 48000).unwrap();
                    let f = f_measure(&g.beats, &truth);
                    let name = format!("{what} at {parts:?} from {start}");
                    if f < 0.95 || g.meter as usize != meter {
                        bad.push(format!("{name}: {} beats a bar, F {f:.3}, {:.1} bpm", g.meter, g.bpm));
                        continue;
                    }
                    assert!(g.bar.iter().all(|b| (*b as usize) < meter) && g.bar.len() == g.beats.len());
                    if accents.len() >= 3 {
                        let first: Vec<i64> = truth.iter().step_by(accents.len()).copied().collect();
                        let bars: Vec<i64> = g.beats.iter().zip(&g.bar).filter(|b| *b.1 == 0).map(|b| *b.0).collect();
                        let on = bars.iter().filter(|b| first.iter().any(|t| (**b - t).abs() <= 48 * 40)).count();
                        if on * 10 < bars.len() * 9 || bars.len() * 10 < first.len() * 8 {
                            bad.push(format!("{name}: {on} of {} bars begin where the {} do", bars.len(), first.len()))
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
    }
    #[test]
    fn noise_has_no_confident_beat() {
        let mut x: Vec<f32> = vec![];
        for seed in 2..12 {
            let mut r = Rng(seed);
            x = (0..48000 * 12).map(|_| r.gauss() * 0.1).collect();
            if let Some(g) = beats(&x, 48000) {
                assert!(g.confidence < 0.35, "{seed}: {}", g.confidence);
            }
        }
        assert!(beats(&vec![0.0; 48000 * 12], 48000).is_none());
        assert!(beats(&x[..48000], 48000).is_none());
    }
    #[test]
    fn onsets_are_found_to_the_millisecond() {
        let mut r = Rng(9);
        let mut x: Vec<f32> = (0..48000 * 8).map(|i| ((i as f64 * 0.02).sin() * 0.05) as f32 + r.gauss() * 0.001).collect();
        let truth: Vec<usize> = (1..20).map(|k| k * 18000 + (k * 1733) % 4000).collect();
        for t in &truth {
            for i in 0..4000 {
                x[t + i] += r.gauss() * 0.3 * (-(i as f32) / 600.0).exp();
            }
        }
        let o = onsets(&x, 48000, 0.5);
        assert_eq!(o.len(), truth.len(), "{o:?}");
        for (a, b) in o.iter().zip(&truth) {
            assert!((a.sample - *b as i64).abs() < 96, "{} vs {b}", a.sample);
        }
    }
}
