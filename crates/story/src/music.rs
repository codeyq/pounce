//! Music as an editor hears it: beats, bars, and sections with how much happens in them.
use pn_audio::analysis::rhythm;
use pn_audio::analysis::spectrum::spectrogram;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Seconds.
    pub start: f64,
    pub end: f64,
    /// Index of its first beat.
    pub beat: usize,
    /// 0 quiet .. 1 the fullest of the piece.
    pub energy: f32,
    /// intro, calm, verse, build, high, break, outro: by what its energy does, not by what the composer calls it.
    pub kind: String,
    pub why: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Music {
    pub secs: f64,
    pub bpm: f64,
    /// 0..1; below about 0.3 there is hardly a beat.
    pub confidence: f32,
    /// Seconds.
    pub beats: Vec<f64>,
    /// Index of the first beat of a bar.
    pub downbeat: usize,
    /// Beats of a bar; 0 (of what was kept before it was looked for) is four.
    #[serde(default)]
    pub meter: usize,
    pub sections: Vec<Section>,
    /// Seconds between two values of `level`.
    pub step: f64,
    /// Loudness over time, dB.
    pub level: Vec<f32>,
}
impl Music {
    /// Seconds of a beat; the pulse goes on beyond the last one that was found.
    pub fn at(&self, beat: usize) -> f64 {
        match self.beats.get(beat) {
            Some(t) => *t,
            None => match self.beats.last() {
                Some(l) => l + (beat + 1 - self.beats.len()) as f64 * 60.0 / self.bpm.max(20.0),
                None => beat as f64 * 60.0 / self.bpm.max(20.0),
            },
        }
    }
    pub fn section(&self, t: f64) -> Option<&Section> {
        self.sections.iter().rev().find(|s| t >= s.start - 1e-6).or(self.sections.first())
    }
    /// Beats of a bar.
    pub fn bar(&self) -> usize {
        if self.meter == 0 { 4 } else { self.meter }
    }
    /// Where the pulse is the first of a bar.
    pub fn is_bar(&self, beat: usize) -> bool {
        beat % self.bar() == self.downbeat % self.bar()
    }
    /// Distance in seconds to the nearest beat.
    pub fn off(&self, t: f64) -> f64 {
        let k = self.beats.partition_point(|b| *b < t);
        let d = |i: usize| self.beats.get(i).map_or(f64::MAX, |b| (b - t).abs());
        k.checked_sub(1).map_or(f64::MAX, d).min(d(k)).min((self.at(self.beats.len()) - t).abs())
    }
    /// A pulse without music, for cuts without one.
    pub fn metronome(bpm: f64, secs: f64) -> Music {
        let n = (secs * bpm / 60.0).floor() as usize + 1;
        let beats: Vec<f64> = (0..n).map(|i| i as f64 * 60.0 / bpm).collect();
        let s = Section { end: secs, energy: 0.5, kind: "verse".into(), why: "no music: an even pulse".into(), ..Default::default() };
        Music { secs, bpm, confidence: 0.0, beats, sections: vec![s], step: 0.1, ..Default::default() }
    }
}

const BANDS: usize = 20;
/// Bars on each side that are compared to find where something new begins.
const SIDE: usize = 4;

/// Beats and sections of a mono recording; None without a pulse.
pub fn analyze(x: &[f32], rate: u32) -> Option<Music> {
    let g = rhythm::beats(x, rate)?;
    let sec = |s: i64| s as f64 / rate as f64;
    let beats: Vec<f64> = g.beats.iter().map(|b| sec(*b)).collect();
    let secs = x.len() as f64 / rate as f64;
    let hop = rate as usize / 20;
    let sp = spectrogram(x, rate, 4096, hop, BANDS, 40.0, 14000.0);
    let step = hop as f64 / rate as f64;
    let level: Vec<f32> = (0..sp.frames)
        .map(|f| {
            let a = f.saturating_sub(1) * hop;
            let b = ((f + 2) * hop).min(x.len());
            let e = x[a.min(b)..b].iter().map(|v| (v * v) as f64).sum::<f64>() / (b - a.min(b)).max(1) as f64;
            (10.0 * e.max(1e-9).log10()) as f32
        })
        .collect();
    let (beats, bpm, downbeat, meter) = settle(&beats, g.bpm, (g.downbeat % g.meter as usize, g.meter as usize), &rhythm::novelty(x, rate), rate, secs);
    let mut m = Music { secs, bpm, confidence: g.confidence, beats, downbeat, meter, sections: vec![], step, level };
    let ons = rhythm::onsets(x, rate, 0.5);
    m.sections = sections(&m, &sp.db, &ons.iter().map(|o| (sec(o.sample), o.strength)).collect::<Vec<_>>());
    Some(m)
}
/// The pulse that the bass agrees with: a tracker may follow the off-beats, or twice the beat, because the hats are there. Kicks are not.
fn settle(beats: &[f64], bpm: f64, (downbeat, meter): (usize, usize), nv: &rhythm::Novelty, rate: u32, secs: f64) -> (Vec<f64>, f64, usize, usize) {
    if beats.len() < 12 {
        return (beats.to_vec(), bpm, downbeat, meter);
    }
    let n = nv.bass.len();
    let rise = |t: f64| -> f64 {
        let i = (t * rate as f64 / nv.hop as f64).round().max(0.0) as usize;
        if i + 12 >= n {
            return 0.0;
        }
        let after = nv.bass[i..i + 12].iter().fold(0.0f32, |m, v| m.max(*v));
        let before = nv.bass[i.saturating_sub(6)..i.saturating_sub(1).max(1)].iter().fold(f32::MAX, |m, v| m.min(*v));
        (after - if before == f32::MAX { 0.0 } else { before }).max(0.0) as f64
    };
    let mean = |v: &[f64]| v.iter().map(|t| rise(*t)).sum::<f64>() / v.len().max(1) as f64;
    let (mut b, mut bpm) = (beats.to_vec(), bpm);
    let half = 30.0 / bpm;
    // half a beat off
    let mut mid: Vec<f64> = b.windows(2).map(|w| (w[0] + w[1]) * 0.5).collect();
    if b[0] - half > -0.02 {
        mid.insert(0, (b[0] - half).max(0.0));
    }
    if b[b.len() - 1] + half < secs {
        mid.push(b[b.len() - 1] + half);
    }
    if mean(&mid) > 1.4 * mean(&b).max(1e-6) {
        b = mid;
    }
    // twice too fast
    if bpm > 132.0 {
        let every = |k: usize| b.iter().skip(k).step_by(2).copied().collect::<Vec<f64>>();
        let (p, q) = (every(0), every(1));
        let (x, y) = (mean(&p), mean(&q));
        if x.max(y) > 1.35 * x.min(y).max(1e-6) {
            b = if x >= y { p } else { q };
            bpm *= 0.5;
        }
    }
    // bars begin where the bass is heaviest (another pulse than the one that was counted has bars of its own)
    let meter = if b == beats { meter } else { rhythm::meter_of(&b.iter().map(|t| rise(*t)).collect::<Vec<_>>()) };
    let phase: Vec<f64> = (0..meter).map(|k| mean(&b.iter().skip(k).step_by(meter).copied().collect::<Vec<_>>())).collect();
    let best = (0..meter).max_by(|x, y| phase[*x].total_cmp(&phase[*y])).unwrap_or(0);
    (b, bpm, best, meter)
}
/// What a bar sounds like.
struct Bar {
    beat: usize,
    start: f64,
    end: f64,
    bands: [f32; BANDS],
    level: f32,
    onsets: f32,
}
fn sections(m: &Music, db: &[f32], ons: &[(f64, f32)]) -> Vec<Section> {
    let n = m.beats.len();
    let mut edges: Vec<usize> = (m.downbeat..n).step_by(m.bar()).collect();
    if edges.first().is_none_or(|e| *e > 0) {
        edges.insert(0, 0)
    }
    let mut bars: Vec<Bar> = vec![];
    for (i, b) in edges.iter().enumerate() {
        let (start, end) = (if i == 0 { 0.0 } else { m.at(*b) }, edges.get(i + 1).map_or(m.secs.min(m.at(*b + m.bar())), |e| m.at(*e)));
        let (a, z) = ((start / m.step) as usize, ((end / m.step) as usize).max((start / m.step) as usize + 1));
        let mut bands = [-100.0f32; BANDS];
        let (mut lin, mut k) = ([0.0f64; BANDS], 0.0);
        let (mut e, mut q) = (0.0f64, 0.0);
        for f in a..z.min(m.level.len()) {
            for (c, l) in lin.iter_mut().enumerate() {
                *l += 10f64.powf(db[f * BANDS + c] as f64 / 10.0);
            }
            e += 10f64.powf(m.level[f] as f64 / 10.0);
            k += 1.0;
            q += 1.0;
        }
        if k > 0.0 {
            for c in 0..BANDS {
                bands[c] = (10.0 * (lin[c] / k).max(1e-10).log10()) as f32;
            }
        }
        let hits: f32 = ons.iter().filter(|o| o.0 >= start && o.0 < end).map(|o| o.1.sqrt()).sum();
        let dur = (end - start).max(0.1);
        bars.push(Bar { beat: *b, start, end, bands, level: (10.0 * (e / f64::max(q, 1.0)).max(1e-9).log10()) as f32, onsets: hits / dur as f32 });
    }
    if bars.len() < 3 {
        return vec![Section { end: m.secs, energy: 0.5, kind: "verse".into(), why: "too short for sections".into(), ..Default::default() }];
    }
    // what stands out of the piece, not its average timbre
    let mean: [f32; BANDS] = std::array::from_fn(|c| bars.iter().map(|b| b.bands[c].max(-70.0)).sum::<f32>() / bars.len() as f32);
    let feat: Vec<Vec<f32>> = bars
        .iter()
        .map(|b| {
            let mut v: Vec<f32> = (0..BANDS).map(|c| ((b.bands[c].max(-70.0) - mean[c]) / 8.0).clamp(-3.0, 3.0)).collect();
            v.push((b.level.max(-50.0)) / 3.0);
            v.push(b.onsets * 0.8);
            v
        })
        .collect();
    let dist = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>().sqrt();
    let avg = |r: std::ops::Range<usize>| -> Vec<f32> {
        let k = r.len().max(1) as f32;
        (0..feat[0].len()).map(|c| feat[r.clone()].iter().map(|f| f[c]).sum::<f32>() / k).collect()
    };
    // what comes is different from what was: the mean of the bars behind against the mean of the bars before, in units of how much bars differ anyway
    let within: f32 = {
        let mut d: Vec<f32> = feat.windows(2).map(|w| dist(&w[0], &w[1])).collect();
        d.sort_by(f32::total_cmp);
        d[d.len() / 2].max(0.35)
    };
    let nov: Vec<f32> = (0..bars.len())
        .map(|i| {
            if i == 0 {
                return 0.0;
            }
            let (a, b) = (i.saturating_sub(SIDE), (i + SIDE).min(bars.len()));
            let (p, q) = (avg(a..i), avg(i..b));
            // at the bar itself the step must be seen too
            0.6 * dist(&p, &q) / within + 0.4 * dist(&feat[i - 1], &feat[i]) / within
        })
        .collect();
    let mut sorted = nov[1..].to_vec();
    sorted.sort_by(f32::total_cmp);
    let floor = (sorted[sorted.len() * 6 / 10] * 1.15).max(1.1);
    let mut cuts: Vec<usize> = (1..bars.len())
        .filter(|i| {
            let (a, b) = (i.saturating_sub(2).max(1), (i + 3).min(bars.len()));
            nov[*i] >= floor && nov[a..b].iter().all(|v| *v <= nov[*i])
        })
        .collect();
    // two bars are no section
    cuts.dedup_by(|b, a| *b - *a < 2);
    // long stretches change in smaller steps, at whole phrases
    let mut inner = vec![];
    let ends: Vec<usize> = std::iter::once(0).chain(cuts.iter().copied()).chain([bars.len()]).collect();
    for w in ends.windows(2).filter(|w| w[1] - w[0] >= 12) {
        let mut v: Vec<f32> = nov[w[0] + 2..w[1] - 1].to_vec();
        v.sort_by(f32::total_cmp);
        let usual = v[v.len() / 2];
        inner.extend((w[0] + 4..w[1] - 3).step_by(4).filter(|i| nov[*i] >= 1.12 * usual && nov[*i] > 0.5 && nov[i - 2..i + 3].iter().all(|x| *x <= nov[*i])));
    }
    cuts.extend(inner);
    cuts.sort_unstable();
    let mut e: Vec<usize> = std::iter::once(0).chain(cuts).collect();
    e.push(bars.len());
    let parts: Vec<(usize, usize)> = e.windows(2).map(|w| (w[0], w[1])).filter(|w| w.1 > w.0).collect();
    let mean_of = |r: &(usize, usize), f: &dyn Fn(&Bar) -> f32| bars[r.0..r.1].iter().map(f).sum::<f32>() / (r.1 - r.0) as f32;
    let levels: Vec<f32> = parts.iter().map(|r| mean_of(r, &|b| b.level)).collect();
    let busy: Vec<f32> = parts.iter().map(|r| mean_of(r, &|b| b.onsets)).collect();
    // the last ring and silence say nothing about how full the rest is
    let counts: Vec<bool> = parts.iter().zip(&levels).map(|(r, l)| r.1 - r.0 >= 2 && *l > levels.iter().copied().fold(f32::MIN, f32::max) - 14.0).collect();
    // (a quiet part of some length is a part)
    let quiet = parts.iter().zip(&counts).any(|(r, c)| !c && r.1 - r.0 >= 4);
    let norm = |v: &[f32], least: f32| -> Vec<f32> {
        let own = || v.iter().zip(&counts).filter(|x| *x.1).map(|x| *x.0);
        let (lo, hi) = (own().fold(f32::MAX, f32::min), own().fold(f32::MIN, f32::max));
        let even = |x: f32| match quiet {
            // the rest is alike, and fuller than a part that is as good as silent
            true if x < lo - least => 0.0,
            true => 1.0,
            false => 0.5,
        };
        v.iter().map(|x| if hi - lo < least { even(*x) } else { ((x - lo) / (hi - lo)).clamp(0.0, 1.0) }).collect()
    };
    let (ln, bn) = (norm(&levels, 1.0), norm(&busy, 0.3));
    let energy: Vec<f32> = ln.iter().zip(&bn).map(|(l, b)| 0.6 * l + 0.4 * b).collect();
    let k = parts.len();
    parts
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let (en, before, after) = (energy[i], i.checked_sub(1).map(|j| energy[j]), energy.get(i + 1).copied());
            let rise = {
                let h = (r.0 + r.1) / 2;
                if h > r.0 && h < r.1 { mean_of(&(h, r.1), &|b| b.level) - mean_of(&(r.0, h), &|b| b.level) } else { 0.0 }
            };
            let kind = if i == 0 && k > 1 && en <= after.unwrap_or(0.0) + 0.05 {
                "intro"
            } else if i + 1 == k && k > 1 && en < before.unwrap_or(1.0) - 0.15 {
                "outro"
            } else if en >= 0.8 {
                "high"
            } else if before.is_some_and(|b| b > en + 0.2) && after.is_some_and(|a| a > en + 0.1) {
                "break"
            } else if after.is_some_and(|a| a > en + 0.15) && rise > 0.5 {
                "build"
            } else if en < 0.3 {
                "calm"
            } else {
                "verse"
            };
            Section {
                start: bars[r.0].start,
                end: if i + 1 == k { m.secs } else { bars[r.1 - 1].end },
                beat: bars[r.0].beat,
                energy: (en * 100.0).round() / 100.0,
                kind: kind.into(),
                why: format!("{} bars at {:.1} dB, {:.1} attacks a second", r.1 - r.0, levels[i], busy[i]),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Kicks on every beat, hats in the loud parts: 8 bars thin, 8 bars full, 8 bars thin.
    fn song(bpm: f64, bar: usize) -> Vec<f32> {
        let rate = 48000.0;
        let beat = 60.0 / bpm;
        let n = (beat * 96.0 * rate) as usize;
        let mut x = vec![0.0f32; n];
        for b in 0..96 {
            let full = (32..64).contains(&b);
            let at = (b as f64 * beat * rate) as usize;
            let amp = if b % bar == 0 { 0.9 } else { 0.55 } * if full { 1.0 } else { 0.5 };
            for i in 0..9000.min(n - at) {
                let t = i as f64 / rate;
                x[at + i] += (amp * (-t * 18.0).exp() * (std::f64::consts::TAU * 62.0 * t).sin()) as f32;
            }
            if full {
                for h in 0..4 {
                    let at = at + (h as f64 * beat / 4.0 * rate) as usize;
                    let mut s = crate::seed::Seed::new((b * 4 + h) as u64);
                    for i in 0..2500.min(n.saturating_sub(at)) {
                        let v = (s.next() >> 40) as f32 / (1u64 << 23) as f32 - 1.0;
                        x[at + i] += 0.35 * v * (-(i as f32) / 700.0).exp();
                    }
                }
            }
        }
        x
    }
    #[test]
    fn sections_begin_where_the_music_changes() {
        for bpm in [92.0, 120.0] {
            let m = analyze(&song(bpm, 4), 48000).expect("a pulse");
            assert!((m.bpm - bpm).abs() < 0.3 && m.bar() == 4, "{} {}", m.bpm, m.bar());
            let bar = 240.0 / bpm;
            let inner: Vec<f64> = m.sections[1..].iter().map(|s| s.start).collect();
            assert_eq!(inner.len(), 2, "{:?}", m.sections);
            assert!((inner[0] - 8.0 * bar).abs() < 0.06 && (inner[1] - 16.0 * bar).abs() < 0.06, "{inner:?}");
            assert!(m.sections[1].energy > 0.9 && m.sections[0].energy < 0.3 && m.sections[1].kind == "high", "{:?}", m.sections);
        }
    }
    /// A song in three: its bars are of three beats and begin where they do, and its sections begin with bars (of 32 beats the 33rd is the third of one, so
    /// the change is heard at the bar that is nearest).
    #[test]
    fn a_song_in_three() {
        for bpm in [92.0, 120.0] {
            let m = analyze(&song(bpm, 3), 48000).expect("a pulse");
            assert!((m.bpm - bpm).abs() < 0.3 && m.bar() == 3, "{} {}", m.bpm, m.bar());
            let beat = 60.0 / bpm;
            let off = |t: f64| (t / (3.0 * beat) - (t / (3.0 * beat)).round()).abs() * 3.0 * beat;
            let bars: Vec<f64> = (0..m.beats.len()).filter(|b| m.is_bar(*b)).map(|b| m.beats[b]).collect();
            assert!(bars.len() >= 30 && bars.iter().all(|t| off(*t) < 0.06), "{bars:?}");
            let inner: Vec<f64> = m.sections[1..].iter().map(|s| s.start).collect();
            assert!(inner.len() == 2 && (inner[0] - 32.0 * beat).abs() <= 2.0 * beat + 0.06 && (inner[1] - 64.0 * beat).abs() <= 2.0 * beat + 0.06 && inner.iter().all(|t| off(*t) < 0.06), "{inner:?}");
        }
        // what was kept before bars were counted is of four
        let old: Music = serde_json::from_value(serde_json::json!({"secs": 10.0, "bpm": 120.0, "confidence": 0.5, "beats": [0.0, 0.5], "downbeat": 1, "sections": [], "step": 0.1, "level": []})).unwrap();
        assert!(old.bar() == 4 && old.is_bar(5) && !old.is_bar(4));
    }
    #[test]
    fn a_metronome_is_a_pulse() {
        let m = Music::metronome(120.0, 10.0);
        assert_eq!(m.beats.len(), 21);
        assert!((m.at(30) - 15.0).abs() < 1e-9 && m.off(3.1) - 0.1 < 1e-9 && m.is_bar(4) && !m.is_bar(5));
        assert_eq!(m.section(3.0).unwrap().energy, 0.5);
    }
}
