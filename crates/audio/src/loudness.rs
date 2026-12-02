//! Loudness according to ITU-R BS.1770-4 / EBU R128 (Tech 3341, 3342): momentary (400 ms), short-term (3 s), gated integrated loudness and
//! loudness range. Any sample rate, any channel weighting, no allocation after construction, unlimited programme length (histogram gating).
use crate::dsp::biquad::{Biquad, Coefs};
use crate::dsp::{Block, CH};
use std::f64::consts::PI;

/// Reported for silence / not yet measurable.
pub const SILENCE: f32 = -120.0;
const ABS_GATE: f64 = -70.0;
const BINS: usize = 9000;
const BIN_PER_LU: f64 = 100.0;
/// 10 ms sub-blocks: 40 = momentary, 300 = short-term.
const SUBS: usize = 300;

pub fn lufs(power: f64) -> f64 {
    if power <= 1e-15 { SILENCE as f64 } else { -0.691 + 10.0 * power.log10() }
}
pub fn power_of(lufs: f64) -> f64 {
    10f64.powf((lufs + 0.691) / 10.0)
}

/// The two K-weighting sections (spherical head shelf, RLB high pass) at any rate.
pub fn k_weighting(rate: f64) -> [Coefs; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (PI * f0 / rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Coefs {
        b0: (vh + vb * k / q + k * k) / a0,
        b1: 2.0 * (k * k - vh) / a0,
        b2: (vh - vb * k / q + k * k) / a0,
        a1: 2.0 * (k * k - 1.0) / a0,
        a2: (1.0 - k / q + k * k) / a0,
    };
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = Coefs { b0: 1.0, b1: -2.0, b2: 1.0, a1: 2.0 * (k * k - 1.0) / a0, a2: (1.0 - k / q + k * k) / a0 };
    [shelf, hp]
}
/// What a loudspeaker counts for, by where it stands: degrees beside the front and above the ears (ITU-R BS.1770-4, annex 3, table 4).
pub fn weight(azimuth: f64, elevation: f64) -> f64 {
    if elevation.abs() < 30.0 && (60.0..=120.0).contains(&azimuth.abs()) { 1.41 } else { 1.0 }
}
/// The weights of the channels of common layouts (SMPTE order L R C LFE Ls Rs ...): by where their loudspeakers stand (ITU-R BS.2051); the LFE does not count.
pub fn weights(channels: usize) -> Vec<f64> {
    const L: Option<f64> = Some(30.0);
    const C: Option<f64> = Some(0.0);
    /// Of 2/2, 3/2 and 5.1.
    const LS: Option<f64> = Some(110.0);
    /// Of 7.1: the pair at the sides, the one behind.
    const LSS: Option<f64> = Some(90.0);
    const LRS: Option<f64> = Some(135.0);
    const LFE: Option<f64> = None;
    let stand: &[Option<f64>] = match channels {
        1 => &[C],
        2 => &[L, L],
        3 => &[L, L, C],
        4 => &[L, L, LS, LS],
        5 => &[L, L, C, LS, LS],
        6 => &[L, L, C, LFE, LS, LS],
        // (what a file has behind the eighth stands above, if it is anything that is known)
        _ => &[L, L, C, LFE, LSS, LSS, LRS, LRS],
    };
    (0..channels).map(|c| stand.get(c).map_or(1.0, |a| a.map_or(0.0, |a| weight(a, 0.0)))).collect()
}

/// Counts and exact energy sums in 0.01 LU bins above the absolute gate.
struct Histogram {
    count: Box<[u32]>,
    sum: Box<[f64]>,
}
impl Histogram {
    fn new() -> Self {
        Histogram { count: vec![0; BINS].into(), sum: vec![0.0; BINS].into() }
    }
    fn clear(&mut self) {
        self.count.fill(0);
        self.sum.fill(0.0);
    }
    fn add(&mut self, power: f64) {
        let l = lufs(power);
        if l > ABS_GATE {
            let i = (((l - ABS_GATE) * BIN_PER_LU) as usize).min(BINS - 1);
            self.count[i] += 1;
            self.sum[i] += power;
        }
    }
    fn total(&self, from: usize) -> (u64, f64) {
        self.count[from..].iter().zip(&self.sum[from..]).fold((0, 0.0), |(n, s), (c, e)| (n + *c as u64, s + e))
    }
    /// First bin above the relative gate `lu` below the mean of everything above the absolute gate.
    fn gate(&self, lu: f64) -> Option<usize> {
        let (n, s) = self.total(0);
        if n == 0 {
            return None;
        }
        let thr = lufs(s / n as f64) - lu;
        Some((((thr - ABS_GATE) * BIN_PER_LU).round().max(0.0) as usize).min(BINS - 1))
    }
    fn integrated(&self) -> f64 {
        let Some(g) = self.gate(10.0) else { return SILENCE as f64 };
        let (n, s) = self.total(g);
        if n == 0 { SILENCE as f64 } else { lufs(s / n as f64) }
    }
    fn range(&self) -> f64 {
        let Some(g) = self.gate(20.0) else { return 0.0 };
        let (n, _) = self.total(g);
        if n == 0 {
            return 0.0;
        }
        let at = |q: f64| {
            let want = (q * (n - 1) as f64).round() as u64;
            let mut c = 0u64;
            for (i, k) in self.count.iter().enumerate().skip(g) {
                c += *k as u64;
                if c > want {
                    return (i as f64 + 0.5) / BIN_PER_LU;
                }
            }
            0.0
        };
        at(0.95) - at(0.10)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct LoudnessStats {
    pub momentary: f32,
    pub short_term: f32,
    pub integrated: f32,
    pub range: f32,
    pub max_momentary: f32,
    pub max_short_term: f32,
}
impl Default for LoudnessStats {
    fn default() -> Self {
        LoudnessStats {
            momentary: SILENCE,
            short_term: SILENCE,
            integrated: SILENCE,
            range: 0.0,
            max_momentary: SILENCE,
            max_short_term: SILENCE,
        }
    }
}

pub struct Loudness {
    sub_len: usize,
    weights: Vec<f64>,
    /// Two stereo sections per channel pair.
    filt: Vec<[Biquad; 2]>,
    acc: f64,
    n: usize,
    ring: Box<[f64; SUBS]>,
    pos: usize,
    filled: usize,
    step: u32,
    blocks: Histogram,
    shorts: Histogram,
    stats: LoudnessStats,
    dirty: bool,
}
impl Loudness {
    pub fn new(rate: f64, weights: &[f64]) -> Self {
        let k = k_weighting(rate);
        Loudness {
            sub_len: (rate / 100.0).round() as usize,
            weights: weights.to_vec(),
            filt: vec![[Biquad::new(k[0]), Biquad::new(k[1])]; weights.len().div_ceil(2)],
            acc: 0.0,
            n: 0,
            ring: Box::new([0.0; SUBS]),
            pos: 0,
            filled: 0,
            step: 0,
            blocks: Histogram::new(),
            shorts: Histogram::new(),
            stats: LoudnessStats::default(),
            dirty: false,
        }
    }
    pub fn stereo(rate: f64) -> Self {
        Loudness::new(rate, &[1.0, 1.0])
    }
    /// One channel, given on both sides.
    pub fn mono(rate: f64) -> Self {
        Loudness::new(rate, &[1.0, 0.0])
    }
    /// Everything back to the start (also the integrated measurement).
    pub fn reset(&mut self) {
        self.filt.iter_mut().flatten().for_each(Biquad::reset);
        self.acc = 0.0;
        self.n = 0;
        self.ring.fill(0.0);
        self.pos = 0;
        self.filled = 0;
        self.step = 0;
        self.blocks.clear();
        self.shorts.clear();
        self.stats = LoudnessStats::default();
        self.dirty = false;
    }
    /// Restarts integrated loudness, range and maxima but keeps the sliding windows.
    pub fn restart_integration(&mut self) {
        self.blocks.clear();
        self.shorts.clear();
        self.stats.integrated = SILENCE;
        self.stats.range = 0.0;
        self.stats.max_momentary = SILENCE;
        self.stats.max_short_term = SILENCE;
        self.dirty = false;
    }
    fn close_sub(&mut self) {
        self.ring[self.pos] = self.acc;
        self.pos = (self.pos + 1) % SUBS;
        self.filled = (self.filled + 1).min(SUBS);
        self.acc = 0.0;
        self.n = 0;
        let power = |m: usize| (0..m).map(|i| self.ring[(self.pos + SUBS - 1 - i) % SUBS]).sum::<f64>() / (m * self.sub_len) as f64;
        self.step = (self.step + 1) % 10;
        let tick = self.step == 0;
        if self.filled >= 40 {
            let p = power(40);
            self.stats.momentary = lufs(p) as f32;
            self.stats.max_momentary = self.stats.max_momentary.max(self.stats.momentary);
            if tick {
                self.blocks.add(p);
                self.dirty = true;
            }
        }
        if self.filled >= SUBS {
            let p = power(SUBS);
            self.stats.short_term = lufs(p) as f32;
            self.stats.max_short_term = self.stats.max_short_term.max(self.stats.short_term);
            if tick {
                self.shorts.add(p);
            }
        }
    }
    /// Planar input, all slices the same length.
    pub fn push(&mut self, ch: &[&[f32]]) {
        let n = ch.first().map_or(0, |c| c.len());
        let mut at = 0;
        while at < n {
            let run = (self.sub_len - self.n).min(n - at);
            for (p, f) in self.filt.iter_mut().enumerate() {
                let (wa, wb) = (self.weights[2 * p], self.weights.get(2 * p + 1).copied().unwrap_or(0.0));
                if wa == 0.0 && wb == 0.0 {
                    continue;
                }
                let a = &ch[2 * p][at..at + run];
                let zero: &[f32] = &[];
                let b = ch.get(2 * p + 1).map_or(zero, |c| &c[at..at + run]);
                let (mut ea, mut eb) = (0.0f64, 0.0f64);
                let mut v = *f;
                for i in 0..run {
                    let x = [a[i] as f64, if b.is_empty() { 0.0 } else { b[i] as f64 }];
                    let y = v[0].tick(x);
                    let y = v[1].tick(y);
                    ea += y[0] * y[0];
                    eb += y[1] * y[1];
                }
                v[0].settle();
                v[1].settle();
                *f = v;
                self.acc += wa * ea + wb * eb;
            }
            self.n += run;
            at += run;
            if self.n == self.sub_len {
                self.close_sub();
            }
        }
    }
    pub fn push_block(&mut self, b: &Block) {
        debug_assert_eq!(self.weights.len(), CH);
        self.push(&[&b.ch[0], &b.ch[1]]);
    }
    /// Interleaved input with as many channels as there are weights.
    pub fn push_interleaved(&mut self, x: &[f32]) {
        let c = self.weights.len();
        let mut tmp = [[0.0f32; 256]; 8];
        assert!(c <= 8, "at most 8 channels");
        for chunk in x.chunks(256 * c) {
            let n = chunk.len() / c;
            for (i, f) in chunk.chunks_exact(c).enumerate() {
                for (k, v) in f.iter().enumerate() {
                    tmp[k][i] = *v;
                }
            }
            let refs: [&[f32]; 8] = std::array::from_fn(|k| &tmp[k][..n]);
            self.push(&refs[..c]);
        }
    }
    /// Current values; integrated loudness and range are recomputed lazily (a few µs when new blocks arrived).
    pub fn stats(&mut self) -> LoudnessStats {
        if self.dirty {
            self.dirty = false;
            self.stats.integrated = self.blocks.integrated() as f32;
            self.stats.range = self.shorts.range() as f32;
        }
        self.stats
    }
    /// Sliding values only (no histogram scan).
    pub fn live(&self) -> LoudnessStats {
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sine(secs: f64, dbfs: f64, rate: f64) -> Vec<f32> {
        tone(secs, dbfs, rate, 1000.0)
    }
    fn tone(secs: f64, dbfs: f64, rate: f64, f: f64) -> Vec<f32> {
        let a = 10f64.powf(dbfs / 20.0);
        (0..(secs * rate).round() as usize).map(|i| ((2.0 * PI * f * i as f64 / rate).sin() * a) as f32).collect()
    }
    fn stereo(segs: &[(f64, f64)], rate: f64) -> Vec<f32> {
        segs.iter().flat_map(|(s, d)| sine(*s, *d, rate)).collect()
    }
    fn run(x: &[f32], rate: f64) -> LoudnessStats {
        let mut l = Loudness::stereo(rate);
        for c in x.chunks(777) {
            l.push(&[c, c]);
        }
        l.stats()
    }
    fn near(v: f32, want: f64, tol: f64, what: &str) {
        assert!((v as f64 - want).abs() <= tol, "{what}: {v} expected {want}")
    }
    #[test]
    fn coefficients_match_the_recommendation_at_48k() {
        let [s, h] = k_weighting(48000.0);
        for (a, b) in [
            (s.b0, 1.53512485958697),
            (s.b1, -2.69169618940638),
            (s.b2, 1.19839281085285),
            (s.a1, -1.69065929318241),
            (s.a2, 0.73248077421585),
            (h.a1, -1.99004745483398),
            (h.a2, 0.99007225036621),
        ] {
            assert!((a - b).abs() < 1e-8, "{a} {b}");
        }
    }
    #[test]
    fn ebu_tech_3341_steady_and_gating() {
        let mut worst = 0.0f64;
        for rate in [44100.0, 48000.0, 96000.0] {
            let cases: [(&[(f64, f64)], f64); 5] = [
                (&[(20.0, -23.0)], -23.0),
                (&[(20.0, -33.0)], -33.0),
                (&[(10.0, -36.0), (60.0, -23.0), (10.0, -36.0)], -23.0),
                (&[(10.0, -72.0), (10.0, -36.0), (60.0, -23.0), (10.0, -36.0), (10.0, -72.0)], -23.0),
                (&[(20.0, -26.0), (20.1, -20.0), (20.0, -26.0)], -23.0),
            ];
            for (i, (segs, want)) in cases.iter().enumerate() {
                let s = run(&stereo(segs, rate), rate);
                near(s.integrated, *want, 0.1, &format!("case {} at {rate}", i + 1));
                worst = worst.max((s.integrated as f64 - want).abs());
                if i < 2 {
                    near(s.momentary, *want, 0.1, "momentary");
                    near(s.short_term, *want, 0.1, "short-term");
                }
            }
        }
        // case 6: 5.0
        let rate = 48000.0;
        let ch: Vec<Vec<f32>> = [-28.0, -28.0, -24.0, -30.0, -30.0].iter().map(|d| sine(20.0, *d, rate)).collect();
        let mut l = Loudness::new(rate, &weights(5));
        let refs: Vec<&[f32]> = ch.iter().map(|c| &c[..]).collect();
        l.push(&refs);
        near(l.stats().integrated, -23.0, 0.1, "case 6");
        println!("EBU 3341 worst integrated error {worst:.4} LU");
    }
    /// ITU-R BS.1770-4, annex 3, table 5: every loudspeaker of BS.2051 by its label (M on the plane of the ears, U above, T over the head, B below).
    #[test]
    fn loudspeakers_weigh_by_where_they_stand() {
        let middle = [(0.0, 1.0), (30.0, 1.0), (60.0, 1.41), (90.0, 1.41), (110.0, 1.41), (135.0, 1.0), (180.0, 1.0)];
        for (a, w) in middle {
            assert!(weight(a, 0.0) == w && weight(-a, 0.0) == w, "M{a:+}");
        }
        for (a, e) in [(0.0, 35.0), (30.0, 35.0), (45.0, 35.0), (90.0, 35.0), (110.0, 35.0), (135.0, 35.0), (180.0, 35.0), (0.0, 90.0), (0.0, -30.0), (45.0, -30.0), (90.0, -30.0)] {
            assert_eq!(weight(a, e), 1.0, "{a} {e}");
        }
        // table 4: from 60 to 120 degrees, below 30 of elevation
        assert_eq!([59.9, 60.0, 120.0, 120.1].map(|a| weight(a, 29.9)), [1.0, 1.41, 1.41, 1.0]);
        // table 3: L R C Ls Rs of 3/2
        assert_eq!(weights(5), [1.0, 1.0, 1.0, 1.41, 1.41]);
        assert_eq!((weights(1), weights(2)), (vec![1.0], vec![1.0; 2]));
        assert_eq!(weights(12)[8..], [1.0; 4], "what stands above");
    }
    #[test]
    fn ebu_tech_3341_short_term_and_momentary() {
        let rate = 48000.0;
        // 9: short-term constant after 3 s
        let x: Vec<f32> = (0..5).flat_map(|_| stereo(&[(1.34, -20.0), (1.66, -30.0)], rate)).collect();
        let mut l = Loudness::stereo(rate);
        for (i, c) in x.chunks(480).enumerate() {
            l.push(&[c, c]);
            if i >= 300 {
                near(l.live().short_term, -23.0, 0.1, "case 9");
            }
        }
        // 10: max short-term of a 3 s tone at any position
        for i in 0..20 {
            let s = run(&stereo(&[(i as f64 * 0.15, -200.0), (3.0, -23.0), (1.0, -200.0)], rate), rate);
            near(s.max_short_term, -23.0, 0.1, &format!("case 10.{i}"));
        }
        // 11: successive levels
        let mut l = Loudness::stereo(rate);
        for i in 0..20 {
            let x = stereo(&[(i as f64 * 0.15, -200.0), (3.0, -38.0 + i as f64), (3.0 - i as f64 * 0.15, -200.0)], rate);
            l.push(&[&x, &x]);
            near(l.live().max_short_term, -38.0 + i as f64, 0.1, &format!("case 11.{i}"));
        }
        // 12: momentary constant after 1 s
        let x: Vec<f32> = (0..25).flat_map(|_| stereo(&[(0.18, -20.0), (0.22, -30.0)], rate)).collect();
        let mut l = Loudness::stereo(rate);
        for (i, c) in x.chunks(480).enumerate() {
            l.push(&[c, c]);
            if i >= 100 {
                near(l.live().momentary, -23.0, 0.1, "case 12");
            }
        }
        // 13: max momentary of a 400 ms tone at any position
        for i in 0..20 {
            let s = run(&stereo(&[(i as f64 * 0.02, -200.0), (0.4, -23.0), (1.0, -200.0)], rate), rate);
            near(s.max_momentary, -23.0, 0.1, &format!("case 13.{i}"));
        }
        // 14
        let mut l = Loudness::stereo(rate);
        for i in 0..20 {
            let x = stereo(&[(i as f64 * 0.02, -200.0), (0.4, -38.0 + i as f64), (0.4 - i as f64 * 0.02, -200.0)], rate);
            l.push(&[&x, &x]);
            near(l.live().max_momentary, -38.0 + i as f64, 0.1, &format!("case 14.{i}"));
        }
    }
    #[test]
    fn ebu_tech_3341_true_peak() {
        use crate::dsp::{Q, truepeak::TruePeakMeter};
        let tp = |x: &[f32]| {
            let mut m = TruePeakMeter::default();
            for c in x.as_chunks::<Q>().0 {
                m.process(&[*c, *c]);
            }
            20.0 * m.peak()[0].log10() as f64
        };
        let sig = |div: f64, deg: f64, dbfs: f64| -> Vec<f32> {
            let n = 48000;
            let a = 10f64.powf(dbfs / 20.0);
            // tapered ends, as the published files
            (0..n)
                .map(|i| ((2.0 * PI * i as f64 / div + deg.to_radians()).sin() * a * (i.min(n - 1 - i) as f64 / 480.0).min(1.0)) as f32)
                .collect()
        };
        for (div, deg, dbfs, want) in
            [(4.0, 0.0, -6.0, -6.0), (4.0, 45.0, -6.0, -6.0), (6.0, 60.0, -6.0, -6.0), (8.0, 67.5, -6.0, -6.0), (4.0, 45.0, 3.0, 3.0)]
        {
            let v = tp(&sig(div, deg, dbfs));
            assert!(v <= want + 0.2 && v >= want - 0.4, "fs/{div} {deg}°: {v}");
        }
        // 20-23: 0 dBTP peak between samples, built at 4x and decimated with 0..3 samples offset
        for off in 0..4 {
            let n = 4 * 9600;
            let hi: Vec<f64> = (0..n)
                .map(|i| {
                    let a = if (n / 2..n / 2 + 16).contains(&i) { 1.0 } else { 0.5 };
                    (2.0 * PI * i as f64 / 16.0).sin() * a * ((i.min(n - 1 - i)) as f64 / 1920.0).min(1.0)
                })
                .collect();
            // band limit to 0.5 fs/4 with a long sinc, then decimate
            let h: Vec<f64> = (-400..=400)
                .map(|k| 0.25 * crate::dsp::math::sinc(k as f64 * 0.25) * crate::dsp::math::kaiser(k as f64 / 401.0, 9.0))
                .collect();
            let x: Vec<f32> = (0..n / 4)
                .map(|m| {
                    let c = (4 * m + off) as i64;
                    h.iter().enumerate().map(|(k, w)| w * hi.get((c + k as i64 - 400) as usize).copied().unwrap_or(0.0)).sum::<f64>() as f32
                })
                .collect();
            let v = tp(&x);
            assert!((-0.4..=0.2).contains(&v), "offset {off}: {v}");
        }
    }
    #[test]
    fn ebu_tech_3342_loudness_range() {
        let rate = 48000.0;
        for (segs, want) in [
            (vec![(20.0, -20.0), (20.0, -30.0)], 10.0),
            (vec![(20.0, -20.0), (20.0, -15.0)], 5.0),
            (vec![(20.0, -40.0), (20.0, -20.0)], 20.0),
            (vec![(20.0, -50.0), (20.0, -35.0), (20.0, -20.0), (20.0, -35.0), (20.0, -50.0)], 15.0),
        ] {
            let s = run(&stereo(&segs, rate), rate);
            near(s.range, want, 1.0, "LRA");
        }
    }
    #[test]
    fn block_size_does_not_matter_and_restart_works() {
        let x = stereo(&[(2.0, -20.0), (3.0, -26.0)], 48000.0);
        let a = run(&x, 48000.0);
        let mut l = Loudness::stereo(48000.0);
        let inter: Vec<f32> = x.iter().flat_map(|v| [*v, *v]).collect();
        for c in inter.chunks(2 * 1001) {
            l.push_interleaved(c);
        }
        let b = l.stats();
        assert!((a.integrated - b.integrated).abs() < 1e-6 && (a.momentary - b.momentary).abs() < 1e-6);
        l.restart_integration();
        assert_eq!(l.stats().integrated, SILENCE);
        assert!(l.stats().momentary > -27.0);
    }
}
