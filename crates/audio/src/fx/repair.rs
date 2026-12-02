//! De-esser, de-hum, de-click, de-clip.
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, bell, cascade, rbj};
use crate::dsp::math::{db_fast, lin_fast, one_pole};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};
use std::f64::consts::PI;

// ------------------------------------------------------------------ de-esser
/// Dynamic band cut. Reused by the voice chains.
pub(super) struct DeEsser {
    rate: f64,
    band: Biquad,
    set: (f32, f32, bool),
    env: f32,
    /// Level of the whole signal.
    all: f32,
    g: f32,
}
#[derive(Clone, Copy)]
pub(super) struct DeEssParams {
    pub freq: f32,
    /// Octaves.
    pub width: f32,
    pub threshold: f32,
    pub range: f32,
    /// Everything above `freq` instead of a band around it.
    pub shelf: bool,
    /// Only the detected band is turned down; otherwise the whole signal.
    pub split: bool,
    /// Output the detector signal.
    pub listen: bool,
    /// The threshold is how far the band may be below the whole signal: works the same on loud and quiet voices.
    pub relative: bool,
}
impl DeEsser {
    pub fn new(rate: f64) -> DeEsser {
        DeEsser { rate, band: Biquad::default(), set: (0.0, 0.0, false), env: 0.0, all: 0.0, g: 0.0 }
    }
    pub fn reset(&mut self) {
        self.band.reset();
        self.env = 0.0;
        self.all = 0.0;
        self.g = 0.0;
        self.set = (0.0, 0.0, false);
    }
    /// Returns the gain reduction in dB.
    pub fn process(&mut self, b: &mut Block, p: &DeEssParams) -> f32 {
        if self.set != (p.freq, p.width, p.shelf) {
            let fresh = self.set.0 == 0.0;
            self.set = (p.freq, p.width, p.shelf);
            let f = (p.freq as f64).min(0.4 * self.rate);
            let k = 2f64.powf(p.width.clamp(0.1, 4.0) as f64);
            // bilinear designs: exactly in phase at the centre, so that subtracting the band cuts it cleanly
            let to = if p.shelf { rbj::highpass(self.rate, f, 0.707) } else { rbj::bandpass(self.rate, f, k.sqrt() / (k - 1.0)) };
            if fresh {
                self.band.c = to;
            }
            let mut d = *b;
            self.band.process_to(to, &mut d);
            return self.apply(b, &d, p);
        }
        let mut d = *b;
        self.band.process(&mut d);
        self.apply(b, &d, p)
    }
    fn apply(&mut self, b: &mut Block, d: &Block, p: &DeEssParams) -> f32 {
        let (ka, kr) = (one_pole(0.0008, self.rate) as f32, one_pole(0.045, self.rate) as f32);
        let dec = 1.0 - one_pole(0.007, self.rate) as f32;
        let slow = 1.0 - one_pole(0.05, self.rate) as f32;
        let mut peak = 0.0f32;
        for i in 0..Q {
            let lv = d.ch[0][i].abs().max(d.ch[1][i].abs());
            self.env = lv.max(self.env * dec);
            let mut over = db_fast(self.env) - p.threshold;
            if p.relative {
                let x = b.ch[0][i].abs().max(b.ch[1][i].abs());
                self.all = x.max(self.all * slow);
                // silence has no sibilance
                over = if self.env < 3e-4 { -60.0 } else { over - db_fast(self.all) };
            }
            // 4:1 above the threshold with a 6 dB knee
            let n = (over + 3.0).clamp(0.0, 6.0);
            let want = (0.75 * (n * n / 12.0 + (over - 3.0).max(0.0))).min(p.range.abs());
            self.g += (want - self.g) * if want > self.g { ka } else { kr };
            peak = peak.max(self.g);
            let cut = 1.0 - lin_fast(-self.g);
            for c in 0..CH {
                b.ch[c][i] = if p.listen { d.ch[c][i] } else { b.ch[c][i] - cut * if p.split { d.ch[c][i] } else { b.ch[c][i] } };
            }
        }
        crate::dsp::math::flush32(&mut self.env);
        crate::dsp::math::flush32(&mut self.all);
        crate::dsp::math::flush32(&mut self.g);
        peak
    }
}
pub(super) struct DeEsserFx {
    d: DeEsser,
    gr: f32,
    p: [Par; 7],
}
impl DeEsserFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(DeEsserFx {
            d: DeEsser::new(rate),
            gr: 0.0,
            p: [p("freq", 6500.0), p("width", 1.0), p("threshold", -30.0), p("range", 9.0), p("split", 1.0), p("listen", 0.0), p("detect", 0.0)],
        })
    }
}
impl Fx for DeEsserFx {
    fn settle(&self, _: &LiveSet) -> usize {
        9600
    }
    fn reset(&mut self, _: &FxCtx) {
        self.d.reset()
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [f, w, t, r, split, listen, detect] = &self.p;
        self.gr = self.d.process(
            b,
            &DeEssParams {
                freq: f.get(c.p),
                width: w.get(c.p),
                threshold: t.get(c.p),
                range: r.get(c.p),
                shelf: false,
                split: split.on(c.p),
                listen: listen.on(c.p),
                relative: detect.choice(c.p) == "relative",
            },
        );
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}

// ------------------------------------------------------------------ de-hum
const HARM: usize = 16;
struct Comb {
    f: [Biquad; HARM],
    n: usize,
}
impl Comb {
    fn new() -> Comb {
        Comb { f: [Biquad::default(); HARM], n: 0 }
    }
    /// Equal bandwidth at every harmonic: hum lines do not get wider with frequency.
    fn set(&mut self, rate: f64, f0: f64, n: usize, q: f64, depth: f64) {
        self.n = n.clamp(1, HARM).min((0.45 * rate / f0) as usize);
        for (k, f) in self.f[..self.n].iter_mut().enumerate() {
            let h = (k + 1) as f64;
            f.c = bell(rate, f0 * h, (q * h).min(500.0), -depth);
        }
    }
    fn reset(&mut self) {
        self.f.iter_mut().for_each(Biquad::reset)
    }
    fn process(&mut self, b: &mut Block) {
        cascade(&mut self.f[..self.n], b)
    }
}
/// Estimates how far the mains frequency is off by watching the phase of the first harmonics turn (10 measurements per second).
struct Tracker {
    i: [f64; TRACK_H],
    q: [f64; TRACK_H],
    last: [[f64; 2]; TRACK_H],
    n: usize,
    /// Smoothed offset in Hz, complex evidence.
    num: [f64; 2],
    den: f64,
    off: f64,
}
const TRACK_H: usize = 4;
impl Tracker {
    fn new() -> Tracker {
        Tracker { i: [0.0; TRACK_H], q: [0.0; TRACK_H], last: [[0.0; 2]; TRACK_H], n: 0, num: [0.0; 2], den: 0.0, off: 0.0 }
    }
    fn step(&mut self, b: &Block, f0: f64, rate: f64, sample: i64) {
        for h in 0..TRACK_H {
            let w = 2.0 * PI * f0 * (h + 1) as f64 / rate;
            let a = (w * (sample.rem_euclid((rate * 60.0) as i64)) as f64).rem_euclid(2.0 * PI);
            let (s, c) = a.sin_cos();
            let (ds, dc) = w.sin_cos();
            let (mut s, mut c) = (s, c);
            for k in 0..Q {
                let x = (b.ch[0][k] + b.ch[1][k]) as f64;
                self.i[h] += x * c;
                self.q[h] -= x * s;
                (c, s) = (c * dc - s * ds, s * dc + c * ds);
            }
        }
        self.n += Q;
        let span = (0.1 * rate) as usize / Q * Q;
        if self.n < span {
            return;
        }
        let dt = self.n as f64 / rate;
        self.num = self.num.map(|v| v * 0.93);
        self.den *= 0.93;
        for h in 0..TRACK_H {
            let z = [self.i[h], self.q[h]];
            let p = self.last[h];
            // phase step between consecutive windows, turned back by the harmonic number
            let (re, im) = (z[0] * p[0] + z[1] * p[1], z[1] * p[0] - z[0] * p[1]);
            let m = re.hypot(im);
            if m > 0.0 {
                let th = im.atan2(re) / (h + 1) as f64;
                self.num[0] += m * th.cos();
                self.num[1] += m * th.sin();
                self.den += m;
            }
            self.last[h] = z;
            self.i[h] = 0.0;
            self.q[h] = 0.0;
        }
        self.n = 0;
        let coherence = self.num[0].hypot(self.num[1]) / self.den.max(1e-30);
        if coherence > 0.9 {
            let f = self.num[1].atan2(self.num[0]) / (2.0 * PI * dt);
            self.off += (f.clamp(-1.0, 1.0) - self.off) * 0.3;
        }
    }
}
pub(super) struct DeHumFx {
    cur: Comb,
    next: Comb,
    set: (f32, usize, f32, f32),
    xf: f32,
    fresh: bool,
    track: Tracker,
    p: [Par; 5],
}
impl DeHumFx {
    pub fn create(_: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(DeHumFx {
            cur: Comb::new(),
            next: Comb::new(),
            set: (0.0, 0, 0.0, 0.0),
            xf: 1.0,
            fresh: true,
            track: Tracker::new(),
            p: [p("base", 0.0), p("harmonics", 6.0), p("reduction", 40.0), p("q", 60.0), p("track", 1.0)],
        })
    }
}
impl Fx for DeHumFx {
    fn settle(&self, _: &LiveSet) -> usize {
        72000
    }
    fn reset(&mut self, _: &FxCtx) {
        self.cur.reset();
        self.next.reset();
        self.fresh = true;
        self.track = Tracker::new();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [base, harm, red, q, track] = &self.p;
        let f0 = if base.choice(c.p) == "60" { 60.0 } else { 50.0 };
        if track.on(c.p) {
            self.track.step(b, f0, c.rate, c.sample);
        } else {
            self.track.off = 0.0;
        }
        // retune in steps of 0.02 Hz, each one crossfaded
        let hz = (f0 + (self.track.off * 50.0).round() / 50.0) as f32;
        let want = (hz, harm.get(c.p).round().max(1.0) as usize, q.get(c.p), red.get(c.p));
        let apply = |m: &mut Comb| m.set(c.rate, want.0 as f64, want.1, want.2 as f64, want.3 as f64);
        if self.fresh {
            self.fresh = false;
            self.set = want;
            apply(&mut self.cur);
            self.xf = 1.0;
        } else if want != self.set && self.xf >= 1.0 {
            self.set = want;
            // start from the running memories: the new notches are close to the old ones
            self.next.f = self.cur.f;
            apply(&mut self.next);
            self.xf = 0.0;
        }
        if self.xf >= 1.0 {
            return self.cur.process(b);
        }
        let mut w = *b;
        self.cur.process(b);
        self.next.process(&mut w);
        let t = (self.xf + 1.0 / 48.0).min(1.0);
        b.crossfade(&w, self.xf, t);
        self.xf = t;
        if t >= 1.0 {
            std::mem::swap(&mut self.cur, &mut self.next);
        }
    }
}

// ------------------------------------------------------------------ de-click
const ORDER: usize = 24;
/// Frames per hop and context on either side at 48 kHz.
const HOP: usize = 2048;
const PAD: usize = 1024;
/// Linear prediction of windowed samples: `K` is `N` + 1 coefficients, the first one is 1. None: there is nothing to predict.
fn predictor<const N: usize, const K: usize>(x: &[f32]) -> Option<[f64; K]> {
    let n = x.len();
    let mut r = [0.0f64; K];
    for (l, r) in r.iter_mut().enumerate() {
        *r = crate::dsp::block::dot(&x[l..], &x[..n - l]) as f64;
    }
    if r[0] < 1e-6 {
        return None;
    }
    r[0] *= 1.0 + 1e-5;
    let mut a = [0.0f64; K];
    a[0] = 1.0;
    let mut e = r[0];
    for i in 1..=N {
        let mut acc = r[i];
        for j in 1..i {
            acc += a[j] * r[i - j];
        }
        let g = -acc / e;
        let prev = a;
        for j in 1..i {
            a[j] = prev[j] + g * prev[i - j];
        }
        a[i] = g;
        e *= 1.0 - g * g;
        if e <= 0.0 {
            return None;
        }
    }
    Some(a)
}
/// Autocorrelation of a predictor: the normal equations of the interpolation.
fn normal<const K: usize>(a: &[f64; K]) -> [f64; K] {
    std::array::from_fn(|l| (0..K - l).map(|j| a[j] * a[j + l]).sum())
}
/// The samples `s` to `t` that the predictor expects between those around them (least squares), into `rhs`.
fn interpolate<const N: usize, const K: usize>(x: &[f32], s: usize, t: usize, bc: &[f64; K], band: &mut [[f64; K]], rhs: &mut [f64]) -> bool {
    let w = t - s;
    for r in 0..w {
        let p = s + r;
        let mut acc = 0.0;
        for l in 1..=N {
            if p < s + l {
                acc += bc[l] * x[p - l] as f64;
            }
            if p + l >= t {
                acc += bc[l] * x[p + l] as f64;
            }
        }
        rhs[r] = -acc;
    }
    solve::<N, K>(w, |r, j| bc[r - j], band, rhs)
}
/// Solves a symmetric system that is nothing but `N` places beside its diagonal: banded Cholesky, band[r][q] = L(r, r - q); the right side becomes the answer.
fn solve<const N: usize, const K: usize>(w: usize, of: impl Fn(usize, usize) -> f64, band: &mut [[f64; K]], rhs: &mut [f64]) -> bool {
    for r in 0..w {
        for j in r.saturating_sub(N)..=r {
            let mut v = of(r, j);
            for q in r.saturating_sub(N)..j {
                if j - q <= N {
                    v -= band[r][r - q] * band[j][j - q];
                }
            }
            if r == j {
                if v <= 1e-12 {
                    return false;
                }
                band[r][0] = v.sqrt();
            } else {
                band[r][r - j] = v / band[j][0];
            }
        }
    }
    for r in 0..w {
        let mut v = rhs[r];
        for q in r.saturating_sub(N)..r {
            v -= band[r][r - q] * rhs[q];
        }
        rhs[r] = v / band[r][0];
    }
    for r in (0..w).rev() {
        let mut v = rhs[r];
        for q in r + 1..(r + N + 1).min(w) {
            v -= band[q][q - r] * rhs[q];
        }
        rhs[r] = v / band[r][0];
    }
    true
}
/// Fills the samples `from` to `to` of `x` from what is around them. False: there is too little of it, or nothing to go by.
pub fn mend(x: &mut [f32], from: usize, to: usize) -> bool {
    let n = x.len();
    if to <= from || from < DEEP || to + DEEP > n {
        return false;
    }
    let mut y: Vec<f32> = x.to_vec();
    // (what is there is a click as a rule: the prediction is made of a straight line there first)
    let (a, b) = (y[from - 1], y[to]);
    for (i, v) in y[from..to].iter_mut().enumerate() {
        *v = a + (b - a) * (i + 1) as f32 / (to - from + 1) as f32;
    }
    let (mut band, mut rhs, mut w) = (vec![[0.0; DEEP + 1]; to - from], vec![0.0; to - from], vec![0.0f32; n]);
    for _ in 0..PASSES {
        w.iter_mut().enumerate().for_each(|(i, v)| *v = y[i] * crate::dsp::math::hann(i, n) as f32);
        let Some(p) = predictor::<DEEP, { DEEP + 1 }>(&w) else { break };
        if !interpolate::<DEEP, { DEEP + 1 }>(&y, from, to, &normal(&p), &mut band, &mut rhs) {
            break;
        }
        y[from..to].iter_mut().zip(&rhs).for_each(|(v, r)| *v = (*r as f32).clamp(-4.0, 4.0));
    }
    x[from..to].copy_from_slice(&y[from..to]);
    true
}
/// Impulse detection with forward and backward linear prediction residuals, repair by least-squares autoregressive interpolation.
pub(super) struct DeClickFx {
    hop: usize,
    pad: usize,
    win: usize,
    x: [Vec<f32>; CH],
    /// The same as it came: what is in `x` was mended in the window before already.
    raw: [Vec<f32>; CH],
    out: [Vec<f32>; CH],
    fill: usize,
    window: Vec<f32>,
    scratch: Vec<f32>,
    ef: Vec<f32>,
    eb: Vec<f32>,
    bad: Vec<bool>,
    med: [Vec<f32>; 2],
    band: Vec<[f64; ORDER + 1]>,
    rhs: Vec<f64>,
    p: [Par; 5],
    repaired: f32,
}
impl DeClickFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let scale = ((rate / 50000.0).ceil() as usize).next_power_of_two();
        let (hop, pad) = (HOP * scale, PAD * scale);
        let win = hop + 2 * pad;
        Box::new(DeClickFx {
            hop,
            pad,
            win,
            x: [vec![0.0; win], vec![0.0; win]],
            raw: [vec![0.0; win], vec![0.0; win]],
            out: [vec![0.0; hop], vec![0.0; hop]],
            fill: 0,
            window: (0..win).map(|i| crate::dsp::math::hann(i, win) as f32).collect(),
            scratch: vec![0.0; win],
            ef: vec![0.0; win],
            eb: vec![0.0; win],
            bad: vec![false; win],
            med: [vec![0.0; win / 256], vec![0.0; win / 256]],
            band: vec![[0.0; ORDER + 1]; pad],
            rhs: vec![0.0; pad],
            p: [p("sensitivity", 50.0), p("width", 2.0), p("crackle", 0.0), p("listen", 0.0), p("amount", 100.0)],
            repaired: 0.0,
        })
    }
    /// One pass over channel c: threshold in robust deviations, longest gap in samples. Returns the number of replaced samples.
    fn pass(&mut self, c: usize, k: f32, longest: usize) -> usize {
        let n = self.win;
        let x = &mut self.x[c];
        for (s, (v, w)) in self.scratch.iter_mut().zip(x.iter().zip(&self.window)) {
            *s = v * w;
        }
        let Some(a) = predictor::<ORDER, { ORDER + 1 }>(&self.scratch[..n]) else { return 0 };
        let f: [f32; ORDER + 1] = std::array::from_fn(|i| a[i] as f32);
        // an impulse shows up in both directions, the filter tails it leaves only in one
        for i in 0..n {
            let mut s = 0.0;
            let mut t = 0.0;
            for j in 0..=ORDER {
                if i >= j {
                    s += f[j] * x[i - j];
                }
                if i + j < n {
                    t += f[j] * x[i + j];
                }
            }
            self.ef[i] = s.abs();
            self.eb[i] = t.abs();
        }
        // the scale is local (quarter-kilosample blocks and their neighbours), so noisy passages and attacks are measured against themselves
        let mut median = |v: &[f32]| {
            self.scratch[..v.len()].copy_from_slice(v);
            *self.scratch[..v.len()].select_nth_unstable_by(v.len() / 2, f32::total_cmp).1
        };
        const B: usize = 256;
        let blocks = n / B;
        for (e, m) in [&self.ef, &self.eb].into_iter().zip(self.med.iter_mut()) {
            for (q, m) in m.iter_mut().enumerate().take(blocks) {
                *m = median(&e[q * B..(q + 1) * B]);
            }
        }
        for q in 0..blocks {
            let scale =
                |m: &[f32]| (k * m[q.saturating_sub(1)..(q + 2).min(blocks)].iter().fold(0.0f32, |a, b| a.max(*b)) / 0.6745).max(2e-5);
            let (tf, tb) = (scale(&self.med[0]), scale(&self.med[1]));
            for i in q * B..(q + 1) * B {
                self.bad[i] = i >= ORDER && i < n - ORDER && self.ef[i] > tf && self.eb[i] > tb;
            }
        }
        // autocorrelation of the predictor: the interpolator's normal equations
        let bc: [f64; ORDER + 1] = normal(&a);
        let mut fixed = 0;
        let mut i = ORDER;
        while i < n - ORDER {
            if !self.bad[i] {
                i += 1;
                continue;
            }
            // cluster: bridge small holes
            let mut end = i + 1;
            let mut hole = 0;
            let mut m = end;
            while m < n - ORDER && hole <= 6 {
                if self.bad[m] {
                    end = m + 1;
                    hole = 0;
                } else {
                    hole += 1;
                }
                m += 1;
            }
            let (s, t) = (i.saturating_sub(2), (end + 2).min(n - ORDER));
            i = end + 6;
            let w = t - s;
            if w > longest + 4 || w > self.band.len() || s < ORDER || t + ORDER > n {
                continue;
            }
            // a real onset keeps its energy afterwards, a click does not
            let energy = |a: usize, b: usize| x[a.min(n)..b.min(n)].iter().map(|v| v * v).sum::<f32>() / b.saturating_sub(a).max(1) as f32;
            if energy(t, t + 128) > 8.0 * energy(s.saturating_sub(128), s) + 1e-9 {
                continue;
            }
            if !interpolate::<ORDER, { ORDER + 1 }>(x, s, t, &bc, &mut self.band, &mut self.rhs) {
                continue;
            }
            for r in 0..w {
                x[s + r] = self.rhs[r].clamp(-4.0, 4.0) as f32;
            }
            fixed += w;
        }
        fixed
    }
}
impl Fx for DeClickFx {
    fn latency(&self) -> usize {
        self.hop + self.pad
    }
    fn settle(&self, _: &LiveSet) -> usize {
        2 * self.win
    }
    fn reset(&mut self, c: &FxCtx) {
        self.x.iter_mut().chain(&mut self.raw).chain(&mut self.out).for_each(|v| v.fill(0.0));
        // hops sit on a fixed timeline grid, whatever the start position
        self.fill = (c.sample + self.latency() as i64).rem_euclid(self.hop as i64) as usize;
        self.repaired = 0.0;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let (at, hop, pad) = (self.fill, self.hop, self.pad);
        for (ch, v) in b.ch.iter_mut().enumerate() {
            for i in 0..Q {
                self.raw[ch][2 * pad + at + i] = v[i];
                self.x[ch][2 * pad + at + i] = std::mem::replace(&mut v[i], self.out[ch][at + i]);
            }
        }
        self.fill += Q;
        if self.fill < hop {
            return;
        }
        self.fill = 0;
        let [sens, width, crackle, listen, amount] = &self.p;
        // sensitivity 0..100: 14 .. 4 robust deviations
        let k = 14.0 - 10.0 * sens.frac(c.p).clamp(0.0, 1.0);
        let longest = ((width.get(c.p) as f64 * 1e-3 * c.rate) as usize).max(1);
        let (crackle, listen, amount) = (crackle.on(c.p), listen.on(c.p), amount.frac(c.p));
        let fine = (0.0003 * c.rate) as usize;
        let mut fixed = 0;
        for ch in 0..CH {
            fixed += self.pass(ch, k, longest);
            if crackle {
                fixed += self.pass(ch, 0.6 * k, fine);
            }
            for j in 0..hop {
                let n = self.x[ch][pad + j];
                let was = self.raw[ch][pad + j];
                let n = if amount < 1.0 { was + (n - was) * amount } else { n };
                self.out[ch][j] = if listen { was - n } else { n };
            }
            self.x[ch].copy_within(hop.., 0);
            self.raw[ch].copy_within(hop.., 0);
        }
        self.repaired = self.repaired * 0.9 + fixed as f32;
    }
    fn reduction(&self) -> f32 {
        self.repaired * 0.01
    }
}

// ------------------------------------------------------------------ de-clip
/// More than for clicks: what is missing is as long as a half wave of a voice.
const DEEP: usize = 40;
/// Passes over a window: prediction out of what was restored before (Janssen, Veldhuis, Vries, IEEE Trans. ASSP-34, 1986).
const PASSES: usize = 4;
/// Rows of the interpolation at 48 kHz: the longest run that is restored.
const LONGEST: usize = 512;
/// Runs of samples that stand at the limit of the recording are made anew: the predictor fills them between what is around them, never below the limit that they hit.
pub(super) struct DeClipFx {
    hop: usize,
    pad: usize,
    win: usize,
    x: [Vec<f32>; CH],
    out: [Vec<f32>; CH],
    fill: usize,
    window: Vec<f32>,
    scratch: Vec<f32>,
    work: Vec<f32>,
    runs: Vec<(usize, usize)>,
    band: Vec<[f64; DEEP + 1]>,
    rhs: Vec<f64>,
    p: [Par; 3],
    restored: f32,
}
impl DeClipFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let scale = ((rate / 50000.0).ceil() as usize).next_power_of_two();
        let (hop, pad) = (HOP * scale, PAD * scale);
        let win = hop + 2 * pad;
        Box::new(DeClipFx {
            hop,
            pad,
            win,
            x: [vec![0.0; win], vec![0.0; win]],
            out: [vec![0.0; hop], vec![0.0; hop]],
            fill: 0,
            window: (0..win).map(|i| crate::dsp::math::hann(i, win) as f32).collect(),
            scratch: vec![0.0; win],
            work: vec![0.0; win],
            runs: Vec::with_capacity(win / 2),
            band: vec![[0.0; DEEP + 1]; LONGEST * scale],
            rhs: vec![0.0; LONGEST * scale],
            p: [p("threshold", -0.5), p("amount", 100.0), p("listen", 0.0)],
            restored: 0.0,
        })
    }
    /// Restores channel `c` into `work`; the number of samples.
    fn restore(&mut self, c: usize, limit: f32) -> usize {
        let n = self.win;
        let x = &self.x[c];
        self.work.copy_from_slice(x);
        self.runs.clear();
        let mut i = DEEP;
        while i < n - DEEP {
            if x[i].abs() < limit {
                i += 1;
                continue;
            }
            let (s, up) = (i, x[i] > 0.0);
            while i < n - DEEP && x[i].abs() >= limit && (x[i] > 0.0) == up {
                i += 1;
            }
            if i - s <= self.band.len() {
                self.runs.push((s, i));
            }
        }
        if self.runs.is_empty() {
            return 0;
        }
        let mut done = 0;
        for pass in 0..PASSES {
            for (v, (w, x)) in self.scratch.iter_mut().zip(self.window.iter().zip(&self.work)) {
                *v = w * x;
            }
            let Some(a) = predictor::<DEEP, { DEEP + 1 }>(&self.scratch) else { return 0 };
            let bc = normal(&a);
            for (s, t) in &self.runs {
                if !interpolate::<DEEP, { DEEP + 1 }>(&self.work, *s, *t, &bc, &mut self.band, &mut self.rhs) {
                    continue;
                }
                for r in 0..t - s {
                    let was = x[s + r];
                    // (it went at least as far as the limit, to the same side)
                    let v = (self.rhs[r] as f32 * was.signum()).clamp(was.abs(), 8.0 * was.abs());
                    self.work[s + r] = v * was.signum();
                }
                if pass == 0 {
                    done += t - s;
                }
            }
        }
        done
    }
}
impl Fx for DeClipFx {
    fn latency(&self) -> usize {
        self.hop + self.pad
    }
    fn settle(&self, _: &LiveSet) -> usize {
        2 * self.win
    }
    fn reset(&mut self, c: &FxCtx) {
        self.x.iter_mut().chain(&mut self.out).for_each(|v| v.fill(0.0));
        self.fill = (c.sample + self.latency() as i64).rem_euclid(self.hop as i64) as usize;
        self.restored = 0.0;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let (at, hop, pad) = (self.fill, self.hop, self.pad);
        for (ch, v) in b.ch.iter_mut().enumerate() {
            for i in 0..Q {
                self.x[ch][2 * pad + at + i] = std::mem::replace(&mut v[i], self.out[ch][at + i]);
            }
        }
        self.fill += Q;
        if self.fill < hop {
            return;
        }
        self.fill = 0;
        let [threshold, amount, listen] = &self.p;
        let (limit, amount, listen) = (crate::dsp::math::lin(threshold.get(c.p)), amount.frac(c.p), listen.on(c.p));
        let mut n = 0;
        for ch in 0..CH {
            n += self.restore(ch, limit);
            for j in 0..hop {
                let was = self.x[ch][pad + j];
                let new = was + (self.work[pad + j] - was) * amount;
                self.out[ch][j] = if listen { was - new } else { new };
            }
            self.x[ch].copy_within(hop.., 0);
        }
        self.restored = self.restored * 0.9 + n as f32;
    }
    fn reduction(&self) -> f32 {
        self.restored * 0.01
    }
}
