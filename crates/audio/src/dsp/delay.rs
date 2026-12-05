//! Delay lines: integer and fractional (third-order Lagrange) reads, plus the FDN reverb built on them.
use super::biquad::{Biquad, highpass1, lowpass};
use super::block::{Block, Q};
use super::math::{flush32, one_pole};
use std::f32::consts::TAU;

/// Single-channel ring with power-of-two length.
#[derive(Clone)]
pub struct DelayLine {
    b: Vec<f32>,
    w: usize,
}
impl DelayLine {
    pub fn new(max: usize) -> DelayLine {
        DelayLine { b: vec![0.0; (max + 8).next_power_of_two()], w: 0 }
    }
    pub fn clear(&mut self) {
        self.b.fill(0.0)
    }
    pub fn max(&self) -> usize {
        self.b.len() - 8
    }
    #[inline(always)]
    pub fn push(&mut self, x: f32) {
        let m = self.b.len() - 1;
        self.b[self.w & m] = x;
        self.w = self.w.wrapping_add(1);
    }
    /// Sample pushed `d` pushes ago (0 = newest).
    #[inline(always)]
    pub fn get(&self, d: usize) -> f32 {
        let m = self.b.len() - 1;
        self.b[self.w.wrapping_sub(1 + d) & m]
    }
    /// Fractional delay >= 1, cubic Lagrange.
    #[inline(always)]
    pub fn read(&self, d: f32) -> f32 {
        let i = d as usize;
        let f = d - i as f32;
        let (a, b, c, e) = (self.get(i.wrapping_sub(1)), self.get(i), self.get(i + 1), self.get(i + 2));
        let c0 = b;
        let c1 = c - a * (1.0 / 3.0) - b * 0.5 - e * (1.0 / 6.0);
        let c2 = 0.5 * (a + c) - b;
        let c3 = (e - a) * (1.0 / 6.0) + 0.5 * (b - c);
        ((c3 * f + c2) * f + c1) * f + c0
    }
}

// ------------------------------------------------------------------ reverb
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbParams {
    /// Seconds to -60 dB at mid frequencies.
    pub decay: f32,
    /// 0..1 relative room size.
    pub size: f32,
    /// Seconds.
    pub predelay: f32,
    /// Hz: here the tail decays twice as fast as in the mids, above ever faster.
    pub damping: f32,
    /// 0..1
    pub diffusion: f32,
    /// Hz
    pub low_cut: f32,
    pub high_cut: f32,
    /// 0..1 stereo width of the tail.
    pub width: f32,
    /// 0..1 modulation depth.
    pub modulation: f32,
    /// 0..1 level of the early reflections.
    pub early: f32,
    /// Dispersive spring tank in front of the network.
    pub spring: bool,
}
const N: usize = 16;
/// Line lengths in ms at size 1, mutually incommensurate.
const LEN_MS: [f32; N] = [29.71, 33.17, 37.07, 41.11, 43.93, 47.33, 53.03, 55.79, 59.21, 61.13, 67.27, 71.89, 73.31, 79.07, 83.03, 89.17];
const AP_MS: [f32; 4] = [4.771, 3.595, 12.73, 9.307];
const EARLY_MS: [(f32, f32, f32); 10] = [
    (7.1, 0.84, 0.3),
    (11.3, 0.3, 0.71),
    (15.9, 0.62, 0.2),
    (19.7, 0.2, 0.6),
    (25.1, 0.45, 0.4),
    (29.3, 0.35, 0.48),
    (36.7, 0.4, 0.2),
    (43.1, 0.18, 0.37),
    (52.9, 0.26, 0.22),
    (61.7, 0.2, 0.26),
];
/// 16-line feedback delay network with Hadamard feedback, diffusers, frequency dependent decay, early reflections and slow modulation.
pub struct Reverb {
    rate: f32,
    pre: [DelayLine; 2],
    ap: [[DelayLine; 4]; 2],
    lines: Vec<DelayLine>,
    len: [f32; N],
    /// Length crossfade after size changes.
    next: [f32; N],
    xf: f32,
    lp: [f32; N],
    /// Phases of the modulated lines in turns: each has its own speed and wraps by itself.
    lfo: [f64; N / 4],
    cuts: [Biquad; 2],
    /// Line lengths that are wanted.
    target: [f32; N],
    cur: Option<ReverbParams>,
    g: [f32; N],
    d: [f32; N],
    /// Stretched all-pass chain memory of the spring tank: [channel][section][delay].
    spring: Box<[[[f32; SPRING_Z]; SPRING_N]; 2]>,
    sp: usize,
}
/// Turns of a line's oscillator per turn of the first one.
fn lfo_speed(line: usize) -> f64 {
    1.0 + 0.11 * line as f64
}
const SPRING_N: usize = 40;
const SPRING_Z: usize = 4;
impl Reverb {
    pub fn new(rate: f64) -> Reverb {
        let ms = |m: f32| (m as f64 * 1e-3 * rate) as usize;
        Reverb {
            rate: rate as f32,
            pre: std::array::from_fn(|_| DelayLine::new(ms(600.0))),
            ap: std::array::from_fn(|_| std::array::from_fn(|k| DelayLine::new(ms(AP_MS[k] * 2.0)))),
            lines: LEN_MS.iter().map(|m| DelayLine::new(ms(m * 1.7) + 64)).collect(),
            len: [1000.0; N],
            next: [1000.0; N],
            xf: 1.0,
            lp: [0.0; N],
            lfo: [0.0; N / 4],
            target: [1000.0; N],
            cuts: [Biquad::default(); 2],
            cur: None,
            g: [0.0; N],
            d: [0.0; N],
            spring: Box::new([[[0.0; SPRING_Z]; SPRING_N]; 2]),
            sp: 0,
        }
    }
    /// `turns` of the oscillator since time zero: the same place sounds the same whatever was played before.
    pub fn reset(&mut self, turns: f64) {
        self.pre.iter_mut().for_each(DelayLine::clear);
        self.ap.iter_mut().flatten().for_each(DelayLine::clear);
        self.lines.iter_mut().for_each(DelayLine::clear);
        self.lp = [0.0; N];
        self.lfo = std::array::from_fn(|k| (turns * lfo_speed(4 * k)).rem_euclid(1.0));
        self.cuts.iter_mut().for_each(Biquad::reset);
        self.spring.iter_mut().flatten().for_each(|z| z.fill(0.0));
        self.sp = 0;
        self.cur = None;
    }
    fn configure(&mut self, p: &ReverbParams) {
        let first = self.cur.is_none();
        let old = self.cur.replace(*p);
        let scale = 0.25 + 1.25 * p.size.clamp(0.0, 1.0);
        let target: [f32; N] = std::array::from_fn(|i| (LEN_MS[i] * 1e-3 * self.rate * scale).round());
        self.target = target;
        if first {
            self.len = target;
            self.next = target;
            self.xf = 1.0;
        }
        self.fade(p);
        if old.is_none_or(|o| o.low_cut != p.low_cut || o.high_cut != p.high_cut) {
            self.cuts[0].c = highpass1(self.rate as f64, p.low_cut.max(5.0) as f64);
            self.cuts[1].c = lowpass(self.rate as f64, p.high_cut.min(0.49 * self.rate) as f64, 0.707);
        }
    }
    /// Starts towards the wanted line lengths as soon as the last change is done, and fits the gains to the lengths.
    fn fade(&mut self, p: &ReverbParams) {
        if self.target != self.next && self.xf >= 1.0 {
            self.len = self.next;
            self.next = self.target;
            self.xf = 0.0;
        }
        let decay = p.decay.clamp(0.05, 60.0);
        for i in 0..N {
            let t = self.next[i] / self.rate;
            let g = 10f32.powf(-3.0 * t / decay);
            self.g[i] = g;
            // one-pole low pass with gain g (a second factor g: half the decay time) at the damping frequency
            let w = (TAU * p.damping.max(50.0) / self.rate).min(3.0);
            let g2 = (g * g).min(0.999_9) as f64;
            let k = 1.0 - g2 * (w as f64).cos();
            let d = (k - (k * k - (1.0 - g2) * (1.0 - g2)).max(0.0).sqrt()) / (1.0 - g2);
            self.d[i] = if p.damping >= 19_500.0 { 0.0 } else { d.clamp(0.0, 0.98) as f32 };
        }
    }
    /// Replaces `b` by the wet signal.
    pub fn process(&mut self, b: &mut Block, p: &ReverbParams) {
        if self.cur != Some(*p) {
            self.configure(p);
        } else if self.xf >= 1.0 && self.target != self.next {
            // what changed during the last fade
            self.fade(p);
        }
        for c in &mut self.cuts {
            c.process(b);
        }
        let pd = ((p.predelay * self.rate) as usize).min(self.pre[0].max() - 8);
        let early_ms = self.rate * 1e-3 * (0.4 + 0.9 * p.size);
        let ag = 0.35 + 0.35 * p.diffusion.clamp(0.0, 1.0);
        let dl: [f64; N / 4] = std::array::from_fn(|k| 0.31 / self.rate as f64 * lfo_speed(4 * k));
        let depth = p.modulation.clamp(0.0, 1.0) * 6.0 * self.rate / 48000.0;
        let dx = 1.0 / (0.06 * self.rate);
        for i in 0..Q {
            self.pre[0].push(b.ch[0][i]);
            self.pre[1].push(b.ch[1][i]);
            let mut x = [self.pre[0].get(pd), self.pre[1].get(pd)];
            let (mut el, mut er) = (0.0, 0.0);
            if p.early > 0.0 {
                for (ms, l, r) in EARLY_MS {
                    let d = pd + (ms * early_ms) as usize;
                    let (a, c) = (self.pre[0].get(d), self.pre[1].get(d));
                    el += a * l + c * r * 0.4;
                    er += c * l + a * r * 0.4;
                }
            }
            if p.spring {
                // first-order all passes in z^-4: low frequencies arrive first, the familiar chirp
                for (c, x) in x.iter_mut().enumerate() {
                    for z in self.spring[c].iter_mut() {
                        let d = z[self.sp];
                        let w = *x - 0.62 * d;
                        z[self.sp] = w;
                        *x = d + 0.62 * w;
                    }
                }
                self.sp = (self.sp + 1) % SPRING_Z;
            }
            for (c, x) in x.iter_mut().enumerate() {
                for (k, a) in self.ap[c].iter_mut().enumerate() {
                    let d = (AP_MS[k] * (1.0 + 0.07 * c as f32) * 1e-3 * self.rate) as usize;
                    let v = a.get(d);
                    let w = *x - ag * v;
                    a.push(w);
                    *x = v + ag * w;
                }
            }
            for (p, d) in self.lfo.iter_mut().zip(dl) {
                *p += d;
                if *p >= 1.0 {
                    *p -= 1.0;
                }
            }
            let mut y = [0.0f32; N];
            let fading = self.xf < 1.0;
            for k in 0..N {
                let md =
                    if k % 4 == 0 && depth > 0.0 { depth * (1.0 + (self.lfo[k / 4] as f32 * TAU + k as f32).sin()) } else { 0.0 };
                let mut v =
                    if md > 0.0 { self.lines[k].read(self.next[k] - 1.0 + md) } else { self.lines[k].get(self.next[k] as usize - 1) };
                if fading {
                    let o = self.lines[k].get(self.len[k] as usize - 1);
                    v = o + (v - o) * self.xf;
                }
                self.lp[k] = v + (self.lp[k] - v) * self.d[k];
                y[k] = self.lp[k] * self.g[k];
            }
            if fading {
                self.xf = (self.xf + dx).min(1.0);
            }
            // outputs: alternating signs decorrelate left and right
            let (mut l, mut r) = (0.0, 0.0);
            for k in 0..N {
                let s = if k & 2 == 0 { 1.0 } else { -1.0 };
                if k & 1 == 0 { l += s * y[k] } else { r += s * y[k] }
            }
            // Hadamard feedback
            let mut h = y;
            let mut step = 1;
            while step < N {
                let mut j = 0;
                while j < N {
                    for k in j..j + step {
                        let (a, c) = (h[k], h[k + step]);
                        h[k] = a + c;
                        h[k + step] = a - c;
                    }
                    j += 2 * step;
                }
                step *= 2;
            }
            for k in 0..N {
                let inj = if k & 1 == 0 { x[0] } else { x[1] };
                self.lines[k].push(h[k] * 0.25 + inj * 0.35);
            }
            let (m, s) = ((l + r) * 0.5, (l - r) * 0.5 * p.width);
            b.ch[0][i] = m + s + el * p.early * 0.5;
            b.ch[1][i] = m - s + er * p.early * 0.5;
        }
        self.lp.iter_mut().for_each(flush32);
    }
}
/// Smoothing helper for control values that must not jump (one value per quantum, linear inside).
#[derive(Clone, Copy, Debug)]
pub struct Smooth {
    v: f32,
    k: f32,
    fresh: bool,
}
impl Smooth {
    pub fn new(rate: f64, tau: f64) -> Smooth {
        Smooth { v: 0.0, k: one_pole(tau, rate / Q as f64) as f32, fresh: true }
    }
    pub fn reset(&mut self) {
        self.fresh = true
    }
    /// Stands at a value at once: (start, end) of this quantum.
    pub fn set(&mut self, to: f32) -> (f32, f32) {
        (self.v, self.fresh) = (to, false);
        (to, to)
    }
    /// (start, end) of this quantum.
    pub fn step(&mut self, to: f32) -> (f32, f32) {
        if self.fresh {
            self.fresh = false;
            self.v = to;
        }
        let a = self.v;
        self.v += (to - a) * self.k;
        if (to - self.v).abs() < 1e-5 * (1.0 + to.abs()) {
            self.v = to;
        }
        (a, self.v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_reads_are_accurate() {
        let mut d = DelayLine::new(1000);
        for i in 0..2000 {
            d.push((i as f32 * 0.05).sin());
        }
        for k in 0..50 {
            let t = 10.0 + k as f32 * 0.37;
            assert!((d.read(t) - ((1999.0 - t) * 0.05).sin()).abs() < 1e-4);
        }
    }
    fn reverb(size: f32, modulation: f32) -> ReverbParams {
        ReverbParams { decay: 1.0, size, predelay: 0.0, damping: 20000.0, diffusion: 0.5, low_cut: 5.0, high_cut: 20000.0, width: 1.0, modulation, early: 0.0, spring: false }
    }
    /// B-40: modulation does not click; B-41's neighbour: a place sounds the same whatever was played before.
    #[test]
    fn reverb_modulation_is_smooth_and_belongs_to_the_place() {
        const RATE: usize = 48000;
        let sine = |t: usize| {
            let mut b = Block::ZERO;
            for i in 0..Q {
                b.ch[0][i] = 0.25 * (std::f64::consts::TAU * 440.0 * (t + i) as f64 / RATE as f64).sin() as f32;
            }
            b.ch[1] = b.ch[0];
            b
        };
        for m in [0.2f32, 1.0] {
            let mut r = Reverb::new(RATE as f64);
            let p = reverb(0.5, m);
            let mut x: Vec<f32> = vec![];
            for k in 0..RATE * 11 / Q {
                let mut b = sine(k * Q);
                r.process(&mut b, &p);
                x.extend_from_slice(&b.ch[0]);
            }
            // sixth difference: a step stands out, 440 Hz does not
            for _ in 0..6 {
                for i in (1..x.len()).rev() {
                    x[i] -= x[i - 1];
                }
            }
            let e: Vec<f64> = x.chunks(480).map(|c| (c.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / 480.0).sqrt()).collect();
            let mut s = e[200..].to_vec();
            s.sort_by(f64::total_cmp);
            let med = s[s.len() / 2];
            let top = e[200..].iter().cloned().fold(0.0, f64::max);
            assert!(top < med * 4.0, "modulation {m}: a click {:.1} dB above the rest", 20.0 * (top / med).log10());
        }
        // the oscillators at 4 s: played up to there, and reset there
        let mut a = Reverb::new(RATE as f64);
        a.reset(0.0);
        for _ in 0..RATE * 4 / Q {
            a.process(&mut Block::ZERO.clone(), &reverb(0.5, 1.0));
        }
        let mut b = Reverb::new(RATE as f64);
        b.reset((RATE * 4 / Q * Q) as f64 * 0.31 / RATE as f64);
        for k in 0..N / 4 {
            let d = (a.lfo[k] - b.lfo[k]).abs();
            assert!(d.min(1.0 - d) < 1e-6, "{:?} {:?}", a.lfo, b.lfo);
        }
    }
    /// B-41: the size that was set last is the size that is heard, however fast it was set.
    #[test]
    fn reverb_keeps_the_last_size() {
        let hear = |r: &mut Reverb| -> Vec<f32> {
            let mut x = vec![];
            for k in 0..1500 {
                let mut b = Block::ZERO;
                if k == 0 {
                    (b.ch[0][0], b.ch[1][0]) = (1.0, 1.0);
                }
                r.process(&mut b, &reverb(0.8, 0.0));
                x.extend_from_slice(&b.ch[0]);
            }
            x
        };
        let quiet = |r: &mut Reverb, size: f32, n: usize| (0..n).for_each(|_| r.process(&mut Block::ZERO.clone(), &reverb(size, 0.0)));
        let mut fresh = Reverb::new(48000.0);
        quiet(&mut fresh, 0.8, 10);
        let want = hear(&mut fresh);
        for gap in [1usize, 10, 100, 3000] {
            let mut r = Reverb::new(48000.0);
            quiet(&mut r, 0.1, 100);
            quiet(&mut r, 0.3, gap);
            quiet(&mut r, 0.8, 20000);
            let got = hear(&mut r);
            let d: f64 = want.iter().zip(&got).map(|(a, b)| ((a - b) as f64).powi(2)).sum();
            let e: f64 = want.iter().map(|a| (*a as f64).powi(2)).sum();
            assert!(10.0 * (d / e).max(1e-12).log10() < -60.0, "{gap} blocks between: {:.1} dB off", 10.0 * (d / e).log10());
        }
    }
    #[test]
    fn reverb_decay_time_and_stability() {
        for decay in [0.8f32, 2.5] {
            let p = ReverbParams {
                decay,
                size: 0.6,
                predelay: 0.01,
                damping: 20000.0,
                diffusion: 0.7,
                low_cut: 20.0,
                high_cut: 20000.0,
                width: 1.0,
                modulation: 0.2,
                early: 0.5,
                spring: false,
            };
            let mut r = Reverb::new(48000.0);
            let n = (48000.0 * decay * 1.6) as usize / Q;
            let mut e = vec![];
            let (mut lr, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
            for k in 0..n {
                let mut b = Block::ZERO;
                if k == 0 {
                    b.ch[0][0] = 1.0;
                    b.ch[1][0] = 1.0;
                }
                r.process(&mut b, &p);
                e.push(b.energy().iter().sum::<f64>());
                if k > 100 {
                    for i in 0..Q {
                        lr += (b.ch[0][i] * b.ch[1][i]) as f64;
                        ll += (b.ch[0][i] * b.ch[0][i]) as f64;
                        rr += (b.ch[1][i] * b.ch[1][i]) as f64;
                    }
                }
            }
            // Schroeder integration, -5 .. -35 dB slope
            let mut acc = 0.0;
            let mut s: Vec<f64> = e
                .iter()
                .rev()
                .map(|x| {
                    acc += x;
                    acc
                })
                .collect();
            s.reverse();
            let t = |db: f64| s.iter().position(|v| 10.0 * (v / s[0]).log10() < db).unwrap() as f64 * Q as f64 / 48000.0;
            let rt = (t(-35.0) - t(-5.0)) * 2.0;
            assert!((rt / decay as f64 - 1.0).abs() < 0.15, "decay {decay}: {rt}");
            assert!((lr / (ll * rr).sqrt()).abs() < 0.25, "tail is decorrelated");
        }
    }
    #[test]
    fn damping_frequency_halves_the_decay_and_spring_is_stable() {
        for spring in [false, true] {
            let p = ReverbParams {
                decay: 2.0,
                size: 0.5,
                predelay: 0.0,
                damping: 4000.0,
                diffusion: 0.7,
                low_cut: 20.0,
                high_cut: 20000.0,
                width: 1.0,
                modulation: 0.0,
                early: 0.0,
                spring,
            };
            let mut r = Reverb::new(48000.0);
            let mut x = vec![];
            for k in 0..(96000 / Q) {
                let mut b = Block::ZERO;
                if k == 0 {
                    b.ch[0][0] = 1.0;
                }
                r.process(&mut b, &p);
                x.extend_from_slice(&b.ch[0]);
            }
            // decay slopes at 500 Hz and 4 kHz from band energies
            let band = |f: f64, a: usize| {
                let mut q = [Biquad::new(crate::dsp::biquad::bandpass(48000.0, f, 4.0)); 1];
                let mut e = 0.0;
                for (i, v) in x[a..a + 9600].iter().enumerate() {
                    let y = q[0].tick1(*v as f64);
                    if i > 1200 {
                        e += y * y;
                    }
                }
                10.0 * e.log10()
            };
            let rt = |f: f64| 60.0 * 0.5 / (band(f, 9600) - band(f, 9600 + 24000));
            let (mid, hi) = (rt(500.0), rt(4000.0));
            assert!((mid - 2.0).abs() < 0.5, "spring {spring}: mid decay {mid}");
            assert!((0.35..0.65).contains(&(hi / 2.0)), "spring {spring}: 4 kHz decay {hi}");
        }
    }
}
