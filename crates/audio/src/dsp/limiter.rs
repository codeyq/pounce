//! Look-ahead true-peak limiter. The gain needed at every sample comes from a 4x oversampled detector; a sliding minimum over the
//! look-ahead window followed by two box filters gives a smooth gain curve that is mathematically never above the required gain at
//! the (delayed) sample it is applied to, so sample peaks can not exceed the ceiling and inter-sample peaks stay within 0.1 dB.
use super::block::{Block, CH, Q};
use super::math::{lin, one_pole};
use super::truepeak::{DELAY, TAPS, TruePeak};

/// Largest possible inter-sample / sample peak ratio of the detector interpolator (sum of |h|), used to skip quiet blocks.
const SAFE: f32 = 3.0;

#[derive(Clone)]
pub struct Limiter {
    rate: f64,
    /// Total latency in frames, a multiple of Q.
    lat: usize,
    /// Look-ahead window in samples.
    win: usize,
    true_peak: bool,
    det: [TruePeak; CH],
    /// Quanta left during which the detector history may still be loud.
    warm: u32,
    prev_iv: f32,
    rel: f64,
    delay: Vec<[f32; CH]>,
    dpos: usize,
    /// Required gains waiting for their place when the window is shorter than the latency.
    hold: Vec<f32>,
    hpos: usize,
    /// Monotonic queue of (index, gain) for the sliding minimum; power-of-two ring.
    dq: Vec<(u64, f32)>,
    head: usize,
    len: usize,
    n: u64,
    /// Two box filters.
    b1: Vec<f32>,
    b2: Vec<f32>,
    s1: f64,
    s2: f64,
    blen: usize,
    bpos: usize,
    /// Samples since the gain was last below one anywhere in the pipeline.
    idle: usize,
}
impl Limiter {
    /// The channel-strip limiter: 2.7 ms total latency at 48 kHz.
    pub fn new(rate: f64) -> Self {
        let scale = ((rate / 50000.0).ceil() as usize).clamp(1, 4);
        let lat = 2 * Q * scale;
        Limiter::build(rate, lat, lat - DELAY)
    }
    /// Latency for look-ahead windows up to `max_ms`.
    pub fn with_lookahead(rate: f64, max_ms: f64) -> Self {
        let lat = ((max_ms * 1e-3 * rate) as usize + DELAY).next_multiple_of(Q);
        Limiter::build(rate, lat, lat - DELAY)
    }
    fn build(rate: f64, lat: usize, win: usize) -> Self {
        let cap = lat + 2;
        let mut l = Limiter {
            rate,
            lat,
            win,
            true_peak: true,
            det: Default::default(),
            warm: 0,
            prev_iv: 0.0,
            rel: 1.0,
            delay: vec![[0.0; CH]; lat],
            dpos: 0,
            hold: vec![1.0; lat],
            hpos: 0,
            dq: vec![(0, 1.0); (cap + 1).next_power_of_two()],
            head: 0,
            len: 0,
            n: 0,
            b1: vec![1.0; cap],
            b2: vec![1.0; cap],
            s1: 0.0,
            s2: 0.0,
            blen: 1,
            bpos: 0,
            idle: 0,
        };
        l.reset();
        l
    }
    pub fn latency(&self) -> usize {
        self.lat
    }
    pub fn reset(&mut self) {
        self.det.iter_mut().for_each(TruePeak::reset);
        self.warm = 0;
        self.prev_iv = 0.0;
        self.rel = 1.0;
        self.delay.fill([0.0; CH]);
        self.dpos = 0;
        self.n = 0;
        self.pipeline(1.0);
        self.idle = usize::MAX / 2;
    }
    /// Restarts the gain smoothing at a constant gain.
    fn pipeline(&mut self, g: f32) {
        self.blen = self.win / 2 + 1;
        self.b1.fill(g);
        self.b2.fill(g);
        self.s1 = self.blen as f64 * g as f64;
        self.s2 = self.s1;
        self.bpos = 0;
        self.hold.fill(1.0);
        self.hpos = 0;
        self.head = 0;
        self.len = 1;
        self.dq[0] = (self.n.saturating_sub(1), g);
        self.idle = 0;
    }
    /// Look-ahead window and detector. The latency never changes.
    pub fn configure(&mut self, lookahead_ms: f32, true_peak: bool) {
        let win = ((lookahead_ms as f64 * 1e-3 * self.rate) as usize).clamp(1, self.lat - DELAY);
        self.true_peak = true_peak;
        if win != self.win {
            self.win = win;
            let g = (self.s2 / self.blen as f64) as f32;
            self.pipeline(g);
        }
    }
    /// Returns the largest gain reduction of the quantum in dB (>= 0). Latency is constant, also when off.
    pub fn process(&mut self, b: &mut Block, ceiling_db: f32, release_ms: f32, on: bool) -> f32 {
        let (need, busy) = self.detect(b, ceiling_db, on);
        self.apply(b, &need, busy, release_ms)
    }
    /// The gain that the quantum needs, frame by frame, and whether any of them is less than one.
    pub fn detect(&mut self, b: &Block, ceiling_db: f32, on: bool) -> ([f32; Q], bool) {
        let pk = b.peak_max();
        // a hair below the nominal ceiling covers the residual detector error
        let ceil = lin(ceiling_db - 0.02);
        let hot = on && pk * SAFE > ceil;
        if hot {
            self.warm = (TAPS / Q + 3) as u32;
        }
        let mut need = [1.0f32; Q];
        let mut busy = false;
        if self.warm > 0 {
            self.warm -= 1;
            let mut iv = [[0.0f32; Q]; CH];
            for c in 0..CH {
                self.det[c].process(&b.ch[c], &mut iv[c]);
            }
            for i in 0..Q {
                let v = if self.true_peak {
                    iv[0][i].max(iv[1][i])
                } else {
                    // sample peaks, at the same place in time
                    self.det[0].sample(i).max(self.det[1].sample(i))
                };
                let m = v.max(self.prev_iv);
                self.prev_iv = v;
                if on && m > ceil {
                    need[i] = ceil / m;
                    busy = true;
                }
            }
        } else {
            for c in 0..CH {
                self.det[c].feed_only(&b.ch[c]);
            }
            self.prev_iv = 0.0;
        }
        (need, busy)
    }
    /// The second half of `process`, with the gains that this block needs, or that several need together.
    pub fn apply(&mut self, b: &mut Block, need: &[f32; Q], busy: bool, release_ms: f32) -> f32 {
        if !busy && self.rel == 1.0 && self.idle > 2 * self.lat + 2 * Q {
            // unity everywhere: plain delay
            self.skip(b);
            return 0.0;
        }
        let kr = one_pole(release_ms as f64 * 1e-3, self.rate);
        let (win, blen) = (self.win as u64, self.blen);
        let extra = self.lat - DELAY - self.win;
        let mask = self.dq.len() - 1;
        let inv = 1.0 / blen as f64;
        let mut lowest = 1.0f32;
        for i in 0..Q {
            let mut want = need[i];
            if extra > 0 {
                std::mem::swap(&mut want, &mut self.hold[self.hpos]);
                self.hpos += 1;
                if self.hpos >= extra {
                    self.hpos = 0;
                }
            }
            // release, then sliding minimum over win + 1 values
            self.rel = (want as f64).min(self.rel + (1.0 - self.rel) * kr);
            if self.rel > 0.999_99 && want == 1.0 {
                self.rel = 1.0;
            }
            let rel = self.rel as f32;
            while self.len > 0 && self.dq[(self.head + self.len - 1) & mask].1 >= rel {
                self.len -= 1;
            }
            self.dq[(self.head + self.len) & mask] = (self.n, rel);
            self.len += 1;
            while self.dq[self.head].0 + win < self.n {
                self.head = (self.head + 1) & mask;
                self.len -= 1;
            }
            let m = self.dq[self.head].1;
            self.n += 1;
            // sums of f32 values in f64 are exact here, so the running sums never drift
            self.s1 += m as f64 - self.b1[self.bpos] as f64;
            self.b1[self.bpos] = m;
            let a = (self.s1 * inv) as f32;
            self.s2 += a as f64 - self.b2[self.bpos] as f64;
            self.b2[self.bpos] = a;
            let g = (self.s2 * inv) as f32;
            self.bpos += 1;
            if self.bpos == blen {
                self.bpos = 0;
            }
            lowest = lowest.min(g);
            let d = &mut self.delay[self.dpos];
            for c in 0..CH {
                let x = d[c];
                d[c] = b.ch[c][i];
                b.ch[c][i] = x * g;
            }
            self.dpos += 1;
            if self.dpos == self.lat {
                self.dpos = 0;
            }
        }
        self.idle = if busy || self.rel < 1.0 || lowest < 1.0 { 0 } else { self.idle.saturating_add(Q) };
        -20.0 * lowest.max(1e-6).log10()
    }
    fn skip(&mut self, b: &mut Block) {
        for i in 0..Q {
            let d = &mut self.delay[self.dpos];
            for c in 0..CH {
                std::mem::swap(&mut d[c], &mut b.ch[c][i]);
            }
            self.dpos += 1;
            if self.dpos == self.lat {
                self.dpos = 0;
            }
        }
        // all queued gains are one: restart the window bookkeeping cheaply
        self.n += Q as u64;
        self.head = 0;
        self.len = 1;
        self.dq[0] = (self.n - 1, 1.0);
        self.idle = self.idle.saturating_add(Q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::math::Rng;
    use crate::dsp::truepeak::true_peak_reference;
    use std::f64::consts::PI;
    fn run(x: &[f32], ceiling: f32, rel: f32) -> Vec<f32> {
        let mut l = Limiter::new(48000.0);
        let mut out = vec![];
        for c in x.chunks(Q).chain(std::iter::repeat_n(&[0.0f32; Q][..], 4)) {
            let mut b = Block::ZERO;
            b.ch[0][..c.len()].copy_from_slice(c);
            b.ch[1][..c.len()].copy_from_slice(c);
            l.process(&mut b, ceiling, rel, true);
            out.extend_from_slice(&b.ch[0]);
        }
        out
    }
    /// Linear-phase 20 kHz band limit.
    fn band20k(x: &[f32]) -> Vec<f32> {
        use crate::dsp::math::{kaiser, sinc};
        let fc = 20200.0 / 24000.0;
        let h: Vec<f64> = (-160..=160).map(|k| fc * sinc(k as f64 * fc) * kaiser(k as f64 / 161.0, 10.0)).collect();
        (0..x.len() as i64)
            .map(|n| {
                h.iter().enumerate().map(|(i, c)| c * x.get((n + i as i64 - 160) as usize).copied().unwrap_or(0.0) as f64).sum::<f64>()
                    as f32
            })
            .collect()
    }
    fn signals() -> Vec<(&'static str, Vec<f32>)> {
        let n = 24000usize;
        let mut r = Rng(11);
        // faded ends: a hard-truncated tone is not band limited
        let w = |i: usize| 0.5 - 0.5 * (PI * (i.min(n - 1 - i) as f64 / 960.0).min(1.0)).cos();
        let s = |f: f64, ph: f64, a: f64| {
            (0..n).map(|i| ((2.0 * PI * f * i as f64 / 48000.0 + ph).sin() * a * w(i)) as f32).collect::<Vec<_>>()
        };
        let mut music = vec![0.0f32; n];
        for (i, m) in music.iter_mut().enumerate() {
            let t = i as f64 / 48000.0;
            let env = (-(t % 0.25) * 18.0).exp();
            *m = ((2.0 * PI * 55.0 * t).sin() * 0.9 + (2.0 * PI * 440.0 * t).sin() * 0.4 + (2.0 * PI * 5230.0 * t).sin() * 0.3) as f32
                + r.gauss() * env as f32 * 1.2;
        }
        vec![
            ("sine 1k +6", s(997.0, 0.3, 2.0)),
            ("fs/4 45deg", s(12000.0, PI / 4.0, 1.4)),
            ("fs/6 60deg", s(8000.0, PI / 3.0, 2.0)),
            ("18k", s(18000.0, 0.1, 1.5)),
            ("19.9k", s(19900.0, 0.77, 1.5)),
            ("bass 40", s(40.0, 0.0, 3.0)),
            ("noise", (0..n).map(|_| r.gauss() * 0.7).collect()),
            ("square 441", (0..n).map(|i| if (i * 441 / 24000) % 2 == 0 { 1.5 } else { -1.5 }).collect()),
            (
                "impulses",
                (0..n)
                    .map(|i| {
                        if i % 997 == 0 {
                            3.0
                        } else if i % 997 == 1 {
                            2.8
                        } else {
                            0.0
                        }
                    })
                    .collect(),
            ),
            (
                "bursts",
                (0..n)
                    .map(
                        |i| if (i / 2400) % 2 == 0 { ((i as f64 * 0.4).sin() * 4.0) as f32 } else { ((i as f64 * 0.4).sin() * 0.1) as f32 },
                    )
                    .collect(),
            ),
            ("music", music.clone()),
            ("noise 20k", band20k(&(0..n).map(|_| r.gauss() * 0.7).collect::<Vec<_>>())),
            ("music 20k", band20k(&music)),
        ]
    }
    #[test]
    fn true_peak_stays_under_the_ceiling() {
        let mut worst = -1e9f32;
        for (name, x) in signals() {
            for (ceiling, rel) in [(-1.0, 60.0), (-1.0, 5.0), (-6.0, 200.0)] {
                let y = run(&x, ceiling, rel);
                let sp = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(20.0 * sp.log10() <= ceiling + 1e-3, "{name}: sample peak");
                let tp = 20.0 * true_peak_reference(&y).log10();
                // band-limited signals obey the 0.1 dB spec; hard steps put energy right up to Nyquist where no 4x meter is exact
                // program material is band limited to ~20 kHz and obeys the 0.1 dB spec; white noise and hard steps have energy right up
                // to Nyquist where the brick-wall reference and every practical meter disagree
                let full_band = matches!(name, "noise" | "square 441" | "impulses" | "music");
                assert!(tp <= ceiling + if full_band { 0.35 } else { 0.1 }, "{name} c{ceiling} r{rel}: {tp} dBTP");
                if !full_band {
                    worst = worst.max(tp - ceiling);
                }
            }
        }
        println!("worst true-peak overshoot {worst:.3} dB");
    }
    #[test]
    fn lookahead_and_sample_peak_options() {
        for ms in [0.0f32, 0.7, 3.0, 10.0, 20.0] {
            for tp in [true, false] {
                let mut l = Limiter::with_lookahead(48000.0, 20.0);
                assert_eq!(l.latency() % Q, 0);
                let lat = l.latency();
                let x: Vec<f32> =
                    (0..48000).map(|i| ((i as f64 * 0.31).sin() * if (i / 8000) % 2 == 0 { 2.5 } else { 0.1 }) as f32).collect();
                let mut y = vec![];
                for c in x.as_chunks::<Q>().0 {
                    let mut b = Block::ZERO;
                    b.ch[0].copy_from_slice(c);
                    b.ch[1].copy_from_slice(c);
                    l.configure(ms, tp);
                    l.process(&mut b, -3.0, 5.0, true);
                    y.extend_from_slice(&b.ch[0]);
                }
                let pk = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(20.0 * pk.log10() <= -3.0 + 1e-3, "{ms} ms: {}", 20.0 * pk.log10());
                // timing is the same whatever the window (a quiet stretch long after the last peak)
                assert!((y[46000 + lat] - x[46000]).abs() < 1e-6, "{ms}");
            }
        }
    }
    #[test]
    fn steady_tone_sits_at_the_ceiling() {
        let x: Vec<f32> = (0..96000).map(|i| ((2.0 * PI * 997.0 * i as f64 / 48000.0).sin() * 2.0) as f32).collect();
        let y = run(&x, -1.0, 100.0);
        let sp = y[48000..90000].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((20.0 * sp.log10() + 1.0).abs() < 0.1, "{}", 20.0 * sp.log10());
    }
    #[test]
    fn quiet_material_is_a_pure_delay_and_null_tests() {
        let mut r = Rng(3);
        let x: Vec<f32> = (0..4800).map(|_| r.bipolar() * 0.2).collect();
        let y = run(&x, -1.0, 60.0);
        let lat = Limiter::new(48000.0).latency();
        assert_eq!(lat % Q, 0);
        for i in 0..x.len() - lat {
            assert_eq!(x[i], y[i + lat]);
        }
        // recovers to exact unity after limiting
        let mut x: Vec<f32> = (0..48000).map(|i| ((i as f64 * 0.05).sin() * if i < 4800 { 3.0 } else { 0.1 }) as f32).collect();
        x.truncate(47936);
        let y = run(&x, -1.0, 10.0);
        for i in 40000..47000 {
            assert_eq!(x[i], y[i + lat], "{i}");
        }
    }
}
