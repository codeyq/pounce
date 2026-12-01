//! Gate, compressor and ducker. All detectors are stereo linked and work in the log domain; gains move per sample.
use super::block::{Block, Q};
use super::math::{db_fast, flush32, lin, lin_fast, log2_fast, one_pole};

/// Per-sample linked level |x| of a block.
#[inline]
pub fn linked(b: &Block) -> [f32; Q] {
    std::array::from_fn(|i| b.ch[0][i].abs().max(b.ch[1][i].abs()))
}
fn k(ms: f32, rate: f32) -> f32 {
    one_pole(ms as f64 * 1e-3, rate as f64) as f32
}

// ------------------------------------------------------------------ gate
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GateParams {
    pub threshold: f32,
    /// Maximum attenuation in dB.
    pub range: f32,
    pub attack: f32,
    pub hold: f32,
    pub release: f32,
    /// dB below the threshold at which an open gate closes.
    pub hysteresis: f32,
}
/// Downward gate with hysteresis, hold, and exponential dB ramps (attack/release = time to cover 90 % of the range).
#[derive(Clone)]
pub struct Gate {
    rate: f32,
    env: f32,
    open: bool,
    hold: f32,
    g: f32,
}
impl Gate {
    pub fn new(rate: f64) -> Self {
        Gate { rate: rate as f32, env: 0.0, open: true, hold: 0.0, g: 0.0 }
    }
    /// An active gate starts closed.
    pub fn reset(&mut self, p: &GateParams, on: bool) {
        *self = Gate::new(self.rate as f64);
        if on {
            self.open = false;
            self.g = -p.range;
        }
    }
    /// Returns the attenuation at the end of the quantum in dB (>= 0). `key` is the detector signal.
    pub fn process(&mut self, b: &mut Block, key: &[f32; Q], p: &GateParams, on: bool) -> f32 {
        if !on && self.g > -1e-3 {
            self.g = 0.0;
            self.open = true;
            return 0.0;
        }
        let (up, down, dec) = (k(p.attack / 2.3, self.rate), k(p.release / 2.3, self.rate), 1.0 - k(15.0, self.rate));
        let (thr, close, hold, range) = (lin(p.threshold), lin(p.threshold - p.hysteresis), p.hold * 1e-3 * self.rate, -p.range);
        let mut g = [0.0f32; Q];
        for i in 0..Q {
            self.env = key[i].max(self.env * dec);
            if self.env >= thr {
                self.open = true;
                self.hold = hold;
            } else if self.env >= close {
                if self.open {
                    self.hold = hold;
                }
            } else if self.hold > 0.0 {
                self.hold -= 1.0;
            } else {
                self.open = false;
            }
            let (to, c) = if self.open || !on { (0.0, up) } else { (range, down) };
            self.g += (to - self.g) * c;
            g[i] = self.g;
        }
        flush32(&mut self.env);
        flush32(&mut self.g);
        for c in &mut b.ch {
            for (x, g) in c.iter_mut().zip(&g) {
                *x *= lin_fast(*g);
            }
        }
        -self.g
    }
}

// ------------------------------------------------------------------ compressor
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompParams {
    pub threshold: f32,
    pub ratio: f32,
    /// Full knee width in dB.
    pub knee: f32,
    /// Time constants (63 %) in ms.
    pub attack: f32,
    pub release: f32,
    pub makeup: f32,
    /// 0..1 parallel mix.
    pub mix: f32,
}
impl CompParams {
    /// Static gain reduction (dB, >= 0) for an input level in dB.
    pub fn reduction(&self, x: f32) -> f32 {
        let w = self.knee.max(1e-3);
        let o = x - self.threshold;
        let n = (o + 0.5 * w).clamp(0.0, w);
        (1.0 - 1.0 / self.ratio.max(1.0)) * (n * n / (2.0 * w) + (o - 0.5 * w).max(0.0))
    }
}
/// Feed-forward compressor: peak detector, soft knee gain computer, then a smooth decoupled attack/release ballistic on the gain
/// reduction. The release is program dependent: it speeds up on spiky material and slows down on dense material (crest factor).
#[derive(Clone)]
pub struct Compressor {
    rate: f32,
    y1: f32,
    yl: f32,
    pk: f32,
    ms: f32,
    /// Smoothed enable, and last quantum's wet gain terms for ramping.
    on: f32,
    makeup: f32,
    wet: f32,
}
impl Compressor {
    pub fn new(rate: f64) -> Self {
        Compressor { rate: rate as f32, y1: 0.0, yl: 0.0, pk: 0.0, ms: 0.0, on: 0.0, makeup: f32::NAN, wet: f32::NAN }
    }
    pub fn reset(&mut self, on: bool) {
        *self = Compressor::new(self.rate as f64);
        self.on = on as u8 as f32;
    }
    /// Still audible (on, or fading out after being switched off).
    pub fn engaged(&self) -> bool {
        self.on > 0.0
    }
    /// `key` is the detector signal (normally `linked(b)`). Returns the gain reduction at the end of the quantum in dB (>= 0).
    pub fn process(&mut self, b: &mut Block, key: &[f32; Q], p: &CompParams, on: bool) -> f32 {
        let aim = on as u8 as f32;
        if self.on == 0.0 && !on {
            self.y1 = 0.0;
            self.yl = 0.0;
            return 0.0;
        }
        // crest factor (200 ms) decides the effective release
        let (e, m) = key.iter().fold((0.0f32, 0.0f32), |(e, m), x| (e + x * x, m.max(x * x)));
        let c = 1.0 - (1.0 - k(200.0, self.rate)).powi(Q as i32);
        self.ms += (e / Q as f32 - self.ms) * c;
        self.pk = m.max(self.pk + (m - self.pk) * c);
        let crest = self.pk / self.ms.max(1e-12);
        let auto = (8.0 / crest.max(1.0)).sqrt().clamp(0.5, 2.0);
        let (ka, kr) = (k(p.attack, self.rate), k(p.release * auto, self.rate));
        // gain computer (vectorized)
        let w = p.knee.max(1e-3);
        let slope = 1.0 - 1.0 / p.ratio.max(1.0);
        let (hw, kw, thr) = (0.5 * w, slope / (2.0 * w), p.threshold);
        let mut g = [0.0f32; Q];
        for (g, x) in g.iter_mut().zip(key) {
            let o = db_fast(*x) - thr;
            let n = (o + hw).clamp(0.0, w);
            *g = (kw * n).mul_add(n, slope * (o - hw).max(0.0));
        }
        let (mut y1, mut yl) = (self.y1, self.yl);
        for g in g.iter_mut() {
            y1 = g.max(y1 + (*g - y1) * kr);
            yl += (y1 - yl) * ka;
            *g = yl;
        }
        self.y1 = y1;
        self.yl = yl;
        flush32(&mut self.y1);
        flush32(&mut self.yl);
        // apply: 1 + wet * (gain * makeup - 1), enable ramped over ~5 ms
        let step = (aim - self.on).clamp(-0.25, 0.25);
        let on1 = self.on + step;
        let (wet1, mk1) = (p.mix * on1, p.makeup);
        if self.wet.is_nan() {
            self.wet = p.mix * self.on;
            self.makeup = mk1;
        }
        let (w0, m0) = (self.wet, self.makeup);
        let (dw, dm) = ((wet1 - w0) / Q as f32, (mk1 - m0) / Q as f32);
        let f: [f32; Q] = std::array::from_fn(|i| {
            let t = i as f32;
            let gain = lin_fast(m0 + dm * t - g[i]);
            (w0 + dw * t).mul_add(gain - 1.0, 1.0)
        });
        for c in &mut b.ch {
            for (x, f) in c.iter_mut().zip(&f) {
                *x *= f;
            }
        }
        self.on = on1;
        self.wet = wet1;
        self.makeup = mk1;
        self.yl
    }
}

// ------------------------------------------------------------------ ducker
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuckParams {
    pub amount: f32,
    pub threshold: f32,
    pub attack: f32,
    pub release: f32,
}
/// Side-chain ducker at quantum rate: key peaks above the threshold pull the gain down by `amount` dB, a 150 ms hold bridges the gaps
/// between words, then the gain recovers. Returns linear gains (start, end) of the quantum for a ramp.
#[derive(Clone)]
pub struct Ducker {
    qrate: f32,
    env: f32,
    hold: f32,
    g: f32,
    last: f32,
}
impl Ducker {
    pub fn new(rate: f64) -> Self {
        Ducker { qrate: rate as f32 / Q as f32, env: 0.0, hold: 0.0, g: 0.0, last: 1.0 }
    }
    pub fn reset(&mut self) {
        *self = Ducker::new(self.qrate as f64 * Q as f64)
    }
    pub fn idle(&self) -> bool {
        self.g == 0.0 && self.last == 1.0
    }
    pub fn step(&mut self, key_peak: f32, p: &DuckParams, on: bool) -> (f32, f32) {
        let dec = 1.0 - k(30.0, self.qrate);
        self.env = key_peak.max(self.env * dec);
        if self.env >= lin(p.threshold) {
            self.hold = 0.15 * self.qrate;
        } else if self.env < lin(p.threshold - 3.0) {
            self.hold = (self.hold - 1.0).max(0.0);
        }
        let active = on && self.hold > 0.0;
        let (to, ms) = if active { (-p.amount, p.attack) } else { (0.0, p.release) };
        self.g += (to - self.g) * k(ms / 2.3, self.qrate);
        if !active && self.g > -5e-3 {
            self.g = 0.0;
        }
        flush32(&mut self.env);
        let a = self.last;
        self.last = if self.g == 0.0 { 1.0 } else { lin(self.g) };
        (a, self.last)
    }
    /// Current attenuation in dB (>= 0).
    pub fn reduction(&self) -> f32 {
        -self.g
    }
}

/// Peak level of a quantum in dB.
pub fn block_db(b: &Block) -> f32 {
    6.020_6 * log2_fast(b.peak_max())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    const SR: f64 = 48000.0;
    fn tone(k: usize, f: f64, a: f32) -> Block {
        let mut b = Block::ZERO;
        for i in 0..Q {
            let s = (2.0 * PI * f * (k * Q + i) as f64 / SR).sin() as f32 * a;
            b.ch[0][i] = s;
            b.ch[1][i] = s;
        }
        b
    }
    const P: CompParams = CompParams { threshold: -18.0, ratio: 4.0, knee: 6.0, attack: 8.0, release: 120.0, makeup: 0.0, mix: 1.0 };
    #[test]
    fn compressor_static_curve_and_thd() {
        for level in [-40.0f32, -20.0, -18.0, -15.0, -10.0, 0.0] {
            let mut c = Compressor::new(SR);
            c.reset(true);
            let mut out = vec![];
            for n in 0..1500 {
                let mut b = tone(n, 1000.0, lin(level));
                let key = linked(&b);
                c.process(&mut b, &key, &P, true);
                if n >= 750 {
                    out.extend(b.ch[0].iter().map(|v| *v as f64));
                }
            }
            let n = out.len() as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in out.iter().enumerate() {
                let a = 2.0 * PI * 1000.0 * i as f64 / SR;
                re += v * a.cos();
                im += v * a.sin();
            }
            let amp = 2.0 * (re * re + im * im).sqrt() / n;
            let want = level - P.reduction(level);
            assert!((20.0 * amp.log10() as f32 - want).abs() < 0.35, "{level}: {} vs {want}", 20.0 * amp.log10());
            let total: f64 = out.iter().map(|v| v * v).sum::<f64>() / n;
            let thd = (total - amp * amp / 2.0).max(0.0).sqrt() / (amp / 2f64.sqrt());
            assert!(thd < 0.01, "{level}: thd+n {thd}");
        }
    }
    #[test]
    fn compressor_ballistics() {
        let mut c = Compressor::new(SR);
        c.reset(true);
        let mut gr = vec![];
        for n in 0..3500 {
            let mut b = tone(
                n,
                1000.0,
                if n < 1000 {
                    lin(-40.0)
                } else if n < 2000 {
                    lin(-6.0)
                } else {
                    lin(-40.0)
                },
            );
            let key = linked(&b);
            gr.push(c.process(&mut b, &key, &P, true));
        }
        let full = P.reduction(-6.0);
        let q = |ms: f64| (ms * 1e-3 * SR / Q as f64) as usize;
        assert!(gr[999] < 0.01);
        assert!(gr[1000 + q(3.0)] < 0.5 * full, "attack too fast");
        assert!(gr[1000 + q(8.0 * 3.0)] > 0.9 * full, "attack too slow {}", gr[1000 + q(24.0)]);
        assert!(
            gr[2000 + q(50.0)] > 0.35 * full && gr[2000 + q(1500.0)] < 0.05 * full,
            "release {} {}",
            gr[2000 + q(50.0)],
            gr[2000 + q(1500.0)]
        );
    }
    #[test]
    fn compressor_mix_and_toggle() {
        let mut c = Compressor::new(SR);
        c.reset(true);
        let mut b = Block::ZERO;
        for n in 0..1000 {
            b = tone(n, 997.0, 0.5);
            let key = linked(&b);
            c.process(&mut b, &key, &CompParams { mix: 0.0, makeup: 12.0, ..P }, true);
        }
        let t = tone(999, 997.0, 0.5);
        assert!(b.ch[0].iter().zip(&t.ch[0]).all(|(a, b)| (a - b).abs() < 1e-6));
        // off is transparent
        let mut c = Compressor::new(SR);
        let mut b = tone(3, 997.0, 0.5);
        let key = linked(&b);
        assert_eq!(c.process(&mut b, &key, &P, false), 0.0);
        assert_eq!(b.ch, tone(3, 997.0, 0.5).ch);
    }
    #[test]
    fn gate_opens_holds_and_closes() {
        let p = GateParams { threshold: -40.0, range: 30.0, attack: 2.0, hold: 50.0, release: 100.0, hysteresis: 4.0 };
        let mut g = Gate::new(SR);
        g.reset(&p, true);
        let mut att = vec![];
        for n in 0..2500 {
            let mut b = tone(n, 200.0, if (800..1200).contains(&n) { lin(-20.0) } else { lin(-60.0) });
            let key = linked(&b);
            att.push(g.process(&mut b, &key, &p, true));
        }
        let q = |ms: f64| (ms * 1e-3 * SR / Q as f64) as usize;
        assert!((att[790] - 30.0).abs() < 0.1, "closed {}", att[790]);
        assert!(att[800 + q(6.0)] < 1.0, "open {}", att[800 + q(6.0)]);
        assert!(att[1200 + q(45.0)] < 0.5, "hold {}", att[1200 + q(45.0)]);
        let end = 1200 + q(50.0 + 110.0 + 100.0);
        assert!(att[end] > 25.0, "release {}", att[end]);
    }
    #[test]
    fn ducker_follows_key() {
        let p = DuckParams { amount: 12.0, threshold: -35.0, attack: 80.0, release: 600.0 };
        let mut d = Ducker::new(SR);
        let q = |ms: f64| (ms * 1e-3 * SR / Q as f64) as usize;
        let mut v = vec![];
        for n in 0..4000 {
            v.push(d.step(if (500..1500).contains(&n) { lin(-20.0) } else { 0.0 }, &p, true).1);
        }
        let db = |x: f32| 20.0 * x.log10();
        assert_eq!(v[499], 1.0);
        assert!((db(v[500 + q(200.0)]) + 12.0).abs() < 0.2);
        assert!(db(v[1500 + q(100.0)]) < -11.5, "hold");
        assert!(v[1500 + q(2800.0)] == 1.0);
    }
}
