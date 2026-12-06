//! Pitch-preserving time stretch and pitch shift for clips.
//!
//! Two engines share one time map. Speech and other sources that splice cleanly (measured on the clip itself) use WSOLA, which keeps the
//! waveform shape of voices intact. Everything else uses a phase vocoder with phase-gradient heap integration (Průša & Holighaus 2017):
//!  * stereo: only channel-summed phase differences are used and one rotation per bin is applied to both channels, so the image is exact;
//!  * transients: onsets of the source are played 1:1 in a short zone around them (the time map is warped, onsets stay on time) and bins whose
//!    energy rises there get their original phases back;
//!  * random access: phases restart at fixed chunk boundaries and glide there without amplitude dips (WSOLA restarts in the quietest moment
//!    around every 30 s), so any position sounds the same no matter where playback started.
//!
//! Pitch shifting stretches first and resamples the result.
use crate::dsp::fft::{Fft, RealFft};
use crate::dsp::math::hann;
use crate::dsp::{Block, Q, resample};
use crate::plan::Identity;
use crate::source::Window;
use pn_base::{FLICKS, Time};
use std::f32::consts::{PI, TAU};

type Fetch<'a> = &'a mut dyn FnMut(i64, &mut [f32], &mut [f32]);
fn wrap(x: f32) -> f32 {
    x - TAU * (x * (1.0 / TAU)).round_ties_even()
}
/// atan2 with ~1e-5 rad error, branch free.
#[inline(always)]
fn atan2(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let a = ax.min(ay) / ax.max(ay).max(1e-30);
    let s = a * a;
    let r = (-0.011_721_2f32)
        .mul_add(s, 0.052_653_32)
        .mul_add(s, -0.116_432_87)
        .mul_add(s, 0.193_543_46)
        .mul_add(s, -0.332_623_47)
        .mul_add(s, 0.999_977_26)
        * a;
    let r = if ay > ax { std::f32::consts::FRAC_PI_2 - r } else { r };
    let r = if x < 0.0 { PI - r } else { r };
    if y < 0.0 { -r } else { r }
}

// ------------------------------------------------------------------ onsets
/// Local, position-deterministic onset detector on a mono view of the source.
struct Onsets {
    hop: i64,
    n: usize,
    fft: RealFft<f32>,
    win: Vec<f32>,
    buf: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    last: Vec<f32>,
    /// Flux per frame index.
    flux: Vec<f32>,
    first: i64,
    len: usize,
    next: i64,
    /// Sorted onset positions found so far.
    found: Vec<i64>,
    decided: i64,
}
const FLUX_RING: usize = 1024;
const CTX: i64 = 16;
impl Onsets {
    fn new(rate: u32) -> Onsets {
        let scale = (rate as usize).div_ceil(50000).next_power_of_two();
        let n = 1024 * scale;
        Onsets {
            hop: (n / 4) as i64,
            n,
            fft: RealFft::new(n),
            win: (0..n).map(|i| hann(i, n) as f32).collect(),
            buf: vec![0.0; n],
            re: vec![0.0; n / 2 + 1],
            im: vec![0.0; n / 2 + 1],
            last: vec![0.0; n / 2 + 1],
            flux: vec![0.0; FLUX_RING],
            first: 0,
            len: 0,
            next: 0,
            found: Vec::with_capacity(512),
            decided: 0,
        }
    }
    /// Source frames beyond a position that must be readable to decide whether it is an onset.
    fn ahead(&self) -> i64 {
        (CTX + 2) * self.hop + 2 * self.n as i64
    }
    fn behind(&self) -> i64 {
        (CTX + 3) * self.hop + 2 * self.n as i64
    }
    fn restart(&mut self, from: i64) {
        self.first = (from - self.behind()).div_euclid(self.hop);
        self.next = self.first;
        self.len = 0;
        self.found.clear();
        self.decided = self.first + CTX + 1;
    }
    fn frame(&mut self, w: &Window) {
        let i = self.next;
        let o = (i * self.hop - self.n as i64 / 2 - w.base()) as usize;
        let (l, r) = (&w.left()[o..o + self.n], &w.right()[o..o + self.n]);
        let mut e = 0.0f32;
        for k in 0..self.n {
            let x = l[k] + r[k];
            e += x * x;
            self.buf[k] = x * self.win[k];
        }
        let mut flux = 0.0;
        if e > 1e-9 {
            self.fft.forward(&self.buf, &mut self.re, &mut self.im);
            let g = 2.0 / self.n as f32;
            for k in 4..self.n / 2 {
                // log compression makes the detector level independent above about -60 dBFS
                let m = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt() * g;
                let v = crate::dsp::math::log2_fast(1.0 + 1000.0 * m);
                flux += (v - self.last[k]).max(0.0);
                self.last[k] = v;
            }
            flux /= (self.n / 2) as f32;
        } else {
            self.last.fill(0.0);
        }
        self.flux[(i.rem_euclid(FLUX_RING as i64)) as usize] = if self.len == 0 { 0.0 } else { flux };
        self.len += 1;
        self.next += 1;
    }
    fn at(&self, i: i64) -> f32 {
        self.flux[i.rem_euclid(FLUX_RING as i64) as usize]
    }
    /// Decides everything up to source frame `to`; `w` must cover [last decided - behind, to + ahead).
    fn scan(&mut self, to: i64, w: &Window) {
        while (self.decided * self.hop) < to + self.n as i64 {
            while self.next <= self.decided + CTX {
                self.frame(w);
            }
            let i = self.decided;
            self.decided += 1;
            let v = self.at(i);
            if v < 0.12 || (i - 3..=i + 3).any(|j| self.at(j) > v || (j < i && self.at(j) == v)) {
                continue;
            }
            let mean = (i - CTX..=i + CTX).map(|j| self.at(j)).sum::<f32>() / (2 * CTX + 1) as f32;
            if v < 1.7 * mean + 0.1 {
                continue;
            }
            let p = self.refine(i, w);
            if self.found.last().is_none_or(|l| p - l > 2 * self.n as i64) {
                if self.found.len() == self.found.capacity() {
                    self.found.remove(0);
                }
                self.found.push(p);
            }
        }
    }
    /// Steepest energy rise near flux frame `i`.
    fn refine(&self, i: i64, w: &Window) -> i64 {
        const B: i64 = 32;
        let c = i * self.hop;
        let n = self.n as i64;
        let (a, b) = (c - n / 4, c + n / 2 + self.hop);
        let x = |p: i64| -> f32 {
            let k = p - w.base();
            if k < 1 || k as usize >= w.left().len() {
                0.0
            } else {
                let k = k as usize;
                w.left()[k] + w.right()[k] - w.left()[k - 1] - w.right()[k - 1]
            }
        };
        let energy = |j: i64| (0..B).map(|t| x(j * B + t).powi(2)).sum::<f32>() + 1e-9;
        let (j0, j1) = (a.div_euclid(B), b.div_euclid(B));
        let (mut best, mut at) = (f32::MIN, c);
        let mut e = [energy(j0 - 3), energy(j0 - 2), energy(j0 - 1), energy(j0)];
        for j in j0..j1 {
            let n1 = energy(j + 1);
            let s = ((e[3] + n1) / (e[0] + e[1] + e[2])).ln() + 0.15 * (e[3] + n1).ln();
            if s > best {
                best = s;
                at = j * B;
            }
            e = [e[1], e[2], e[3], n1];
        }
        at
    }
    /// Neighbouring onsets of source position p.
    fn around(&self, p: f64) -> (Option<i64>, Option<i64>) {
        let i = self.found.partition_point(|o| (*o as f64) <= p);
        (i.checked_sub(1).map(|k| self.found[k]), self.found.get(i).copied())
    }
}

// ------------------------------------------------------------------ phase vocoder
struct Spec {
    lr: Vec<f32>,
    li: Vec<f32>,
    rr: Vec<f32>,
    ri: Vec<f32>,
}
impl Spec {
    fn new(b: usize) -> Spec {
        Spec { lr: vec![0.0; b], li: vec![0.0; b], rr: vec![0.0; b], ri: vec![0.0; b] }
    }
}
/// Frames per chunk and length of the phase glide after a chunk boundary (5.5 s / 3.4 s: a partial is never detuned by more than 0.15 Hz).
const CHUNK: i64 = 256;
const GLIDE: i64 = 160;
pub(crate) struct Vocoder {
    pub w: usize,
    n: usize,
    pub hs: i64,
    delta: i64,
    fft: Fft<f32>,
    window: Vec<f32>,
    norm: f32,
    zr: Vec<f32>,
    zi: Vec<f32>,
    cur: Spec,
    prev: Spec,
    aux: Spec,
    mag: Vec<f32>,
    mag_prev: Vec<f32>,
    omega: Vec<f32>,
    omega_prev: Vec<f32>,
    adv: Vec<f32>,
    dphi: Vec<f32>,
    /// Rotation of the running chain, of the chain of the previous chunk while gliding, and the glide difference.
    th: Vec<f32>,
    old: Vec<f32>,
    d: Vec<f32>,
    done: Vec<u8>,
    heap: Vec<(f32, u32)>,
    /// Frame index to process next; i64::MIN = cold.
    pub k: i64,
    /// Integer source centre of the last frame.
    c: i64,
    have_prev: bool,
    has_old: bool,
    glide: i64,
    ola_l: Vec<f32>,
    ola_r: Vec<f32>,
    /// Output before this sample is not wanted (first frames after a restart).
    pub from: i64,
    /// Pitch ratio of a following resampling stage whose shift of the spectral envelope is to be undone.
    pub formant: Option<f32>,
    env: Option<Box<Envelope>>,
}
/// Smooth spectral envelope by iterated cepstral smoothing ("true envelope") over what lies from partial to partial.
struct Envelope {
    fft: RealFft<f32>,
    /// Hz of a bin.
    bin: f32,
    wide: Vec<f32>,
    log: Vec<f32>,
    env: Vec<f32>,
    zero: Vec<f32>,
    im: Vec<f32>,
    ceps: Vec<f32>,
    /// Lifter: quefrencies below 1.8 ms pass, above 2.7 ms are gone.
    lifter: Vec<f32>,
    gain: Vec<f32>,
}
/// A partial is louder than this part of the loudest one (-35 dB).
const PARTIAL: f32 = 0.018;
impl Envelope {
    fn new(n: usize, rate: u32) -> Envelope {
        let b = n / 2 + 1;
        let (a, z) = (0.0018 * rate as f32, 0.0027 * rate as f32);
        let lifter = (0..n)
            .map(|i| {
                let q = i.min(n - i) as f32;
                if q <= a {
                    1.0
                } else if q >= z {
                    0.0
                } else {
                    0.5 + 0.5 * (PI * (q - a) / (z - a)).cos()
                }
            })
            .collect();
        Envelope {
            fft: RealFft::new(n),
            bin: rate as f32 / n as f32,
            wide: vec![0.0; b],
            log: vec![0.0; b],
            env: vec![0.0; b],
            zero: vec![0.0; b],
            im: vec![0.0; b],
            ceps: vec![0.0; n],
            lifter,
            gain: vec![1.0; b],
        }
    }
    /// The lowest partial, and how far apart partials are (the median, in bins); None where there are not two.
    fn partials(&mut self, mag: &[f32], top: f32) -> Option<(usize, usize)> {
        let b = mag.len();
        let near = ((50.0 / self.bin).ceil() as usize).max(2);
        let (mut first, mut last, mut n) = (0, 0, 0);
        for m in 1..b - 1 {
            let v = mag[m];
            if v < top * PARTIAL || v < mag[m - 1] || v <= mag[m + 1] || mag[m.saturating_sub(near)..(m + near + 1).min(b)].iter().any(|x| *x > v) {
                continue;
            }
            if n == 0 {
                first = m
            } else {
                // (kept in the room for the spectrum: there are fewer gaps than bins)
                self.wide[n - 1] = (m - last) as f32
            }
            last = m;
            n += 1
        }
        if n < 2 {
            return None;
        }
        let gaps = &mut self.wide[..n - 1];
        let mid = gaps.len() / 2;
        let gap = *gaps.select_nth_unstable_by(mid, f32::total_cmp).1;
        Some((first, gap as usize))
    }
    /// What lies between partials is none of the envelope: filled up to the line between them (a closing over a little more than their distance).
    fn close(&mut self, first: usize, gap: usize) {
        let b = self.log.len();
        let k = (gap * 2).div_ceil(3).min(b / 4);
        let low = self.log[first];
        self.log[..first].fill(low);
        for m in 0..b {
            self.wide[m] = self.log[m.saturating_sub(k)..(m + k + 1).min(b)].iter().fold(f32::MIN, |a, v| a.max(*v));
        }
        for m in 0..b {
            self.log[m] = self.wide[m.saturating_sub(k)..(m + k + 1).min(b)].iter().fold(f32::MAX, |a, v| a.min(*v));
        }
    }
    /// Gains that move the envelope so that resampling by `r` puts it back in place. A tone that has no partials but one has no formants; what has them is
    /// as loud as it was.
    fn update(&mut self, mag: &[f32], r: f32) {
        let b = mag.len();
        let top = mag.iter().fold(1e-9f32, |m, v| m.max(*v));
        let Some((first, gap)) = self.partials(mag, top) else { return self.gain.fill(1.0) };
        for (l, m) in self.log.iter_mut().zip(mag) {
            *l = crate::dsp::math::log2_fast(m.max(top * 1e-4));
        }
        self.close(first, gap);
        self.env.copy_from_slice(&self.log);
        for _ in 0..4 {
            // the envelope must not fall below the partials
            for (e, l) in self.env.iter_mut().zip(&self.log) {
                *e = e.max(*l);
            }
            self.fft.inverse(&self.env, &self.zero, &mut self.ceps);
            for (c, w) in self.ceps.iter_mut().zip(&self.lifter) {
                *c *= w;
            }
            self.fft.forward(&self.ceps, &mut self.env, &mut self.im);
        }
        for m in 0..b {
            let x = (m as f32 * r).min((b - 1) as f32);
            let i = (x as usize).min(b - 2);
            let e = self.env[i] + (self.env[i + 1] - self.env[i]) * (x - i as f32);
            // within +/- 30 dB
            self.gain[m] = crate::dsp::math::exp2_fast((e - self.env[m]).clamp(-5.0, 5.0));
        }
        // (of what is still there when it has been moved)
        let (mut was, mut is) = (1e-20f32, 1e-20f32);
        for (m, v) in mag.iter().enumerate().take_while(|x| (x.0 as f32) * r < b as f32) {
            was += v * v;
            is += (v * self.gain[m]).powi(2);
        }
        let k = (was / is).sqrt().clamp(0.03, 32.0);
        self.gain.iter_mut().for_each(|g| *g *= k);
    }
}
impl Vocoder {
    pub fn new(rate: u32) -> Vocoder {
        let scale = (rate as usize).div_ceil(50000).next_power_of_two();
        let n = 4096 * scale;
        let w = 4096 * scale;
        let hs = w / 4;
        let b = n / 2 + 1;
        let window: Vec<f32> = (0..w).map(|i| hann(i, w) as f32).collect();
        Vocoder {
            w,
            n,
            hs: hs as i64,
            delta: (w / 8) as i64,
            fft: Fft::new(n),
            window,
            norm: 1.0 / (0.375 * (w / hs) as f32 * n as f32),
            zr: vec![0.0; n],
            zi: vec![0.0; n],
            cur: Spec::new(b),
            prev: Spec::new(b),
            aux: Spec::new(b),
            mag: vec![0.0; b],
            mag_prev: vec![0.0; b],
            omega: vec![0.0; b],
            omega_prev: vec![0.0; b],
            adv: vec![0.0; b],
            dphi: vec![0.0; b],
            th: vec![0.0; b],
            old: vec![0.0; b],
            d: vec![0.0; b],
            done: vec![0; b],
            heap: Vec::with_capacity(4 * b),
            k: i64::MIN,
            c: 0,
            have_prev: false,
            has_old: false,
            glide: 0,
            ola_l: vec![0.0; 2 * n],
            ola_r: vec![0.0; 2 * n],
            from: i64::MIN,
            formant: None,
            env: None,
        }
    }
    fn bins(&self) -> usize {
        self.n / 2 + 1
    }
    /// Allocates what formant preservation needs (not on the realtime path).
    pub fn with_formants(mut self, rate: u32) -> Vocoder {
        self.env = Some(Box::new(Envelope::new(self.n, rate)));
        self
    }
    /// Source frames needed before / after a frame centre.
    pub fn reach(&self) -> i64 {
        self.w as i64 / 2 + self.delta + 1
    }
    pub fn restart(&mut self, k: i64) {
        self.k = k;
        self.have_prev = false;
        self.has_old = false;
        self.glide = 0;
        self.ola_l.fill(0.0);
        self.ola_r.fill(0.0);
        self.th.fill(0.0);
    }
    fn analyze(&mut self, which: u8, c: i64, src: &Window) {
        let (w, n) = (self.w, self.n);
        let o = (c - w as i64 / 2 - src.base()) as usize;
        let (l, r) = (&src.left()[o..o + w], &src.right()[o..o + w]);
        // zero-phase placement: window centre at index 0
        let h = w / 2;
        self.zr.fill(0.0);
        self.zi.fill(0.0);
        for i in 0..h {
            self.zr[i] = l[h + i] * self.window[h + i];
            self.zi[i] = r[h + i] * self.window[h + i];
            self.zr[n - h + i] = l[i] * self.window[i];
            self.zi[n - h + i] = r[i] * self.window[i];
        }
        self.fft.forward(&mut self.zr, &mut self.zi);
        let s = if which == 0 { &mut self.cur } else { &mut self.aux };
        for m in 0..=n / 2 {
            let j = (n - m) % n;
            let (ar, ai, br, bi) = (self.zr[m], self.zi[m], self.zr[j], -self.zi[j]);
            s.lr[m] = 0.5 * (ar + br);
            s.li[m] = 0.5 * (ai + bi);
            s.rr[m] = 0.5 * (ai - bi);
            s.ri[m] = 0.5 * (br - ar);
        }
    }
    /// Processes frame `self.k` centred at source frame `c`; `attack` marks frames in a transient zone. Adds it to the output when `synth`.
    pub fn frame(&mut self, c: i64, attack: bool, synth: bool, src: &Window) {
        let b = self.bins();
        std::mem::swap(&mut self.cur, &mut self.prev);
        std::mem::swap(&mut self.mag, &mut self.mag_prev);
        std::mem::swap(&mut self.omega, &mut self.omega_prev);
        self.analyze(0, c, src);
        self.analyze(1, c - self.delta, src);
        let (cur, aux) = (&self.cur, &self.aux);
        let bin_w = TAU / self.n as f32;
        let del = self.delta as f32;
        for m in 0..b {
            let (lr, li, rr, ri) = (cur.lr[m], cur.li[m], cur.rr[m], cur.ri[m]);
            self.mag[m] = (lr * lr + li * li + rr * rr + ri * ri).sqrt();
            let re = lr * aux.lr[m] + li * aux.li[m] + rr * aux.rr[m] + ri * aux.ri[m];
            let im = li * aux.lr[m] - lr * aux.li[m] + ri * aux.rr[m] - rr * aux.ri[m];
            let w0 = bin_w * m as f32;
            self.omega[m] = w0 + wrap(atan2(im, re) - wrap(w0 * del)) / del;
        }
        let ha = c - self.c;
        self.c = c;
        let fresh = !self.have_prev || ha < 0 || ha > 4 * self.n as i64;
        if fresh {
            self.th.fill(0.0);
            self.has_old = false;
            self.glide = 0;
        } else {
            self.advance(ha, attack);
        }
        self.have_prev = true;
        let j = self.k.rem_euclid(CHUNK);
        if j == 0 && !fresh {
            // a new chain starts here from the original phases; the old one keeps running while the output glides over
            std::mem::swap(&mut self.th, &mut self.old);
            self.th.fill(0.0);
            self.has_old = true;
            self.glide = GLIDE;
            self.difference(true);
        } else if self.has_old {
            self.difference(false);
        }
        if synth {
            self.synthesize();
        }
        if self.has_old {
            self.glide -= 1;
            if self.glide <= 0 {
                self.has_old = false;
            }
        }
        self.k += 1;
    }
    /// Moves the rotation(s) from the previous frame to this one.
    fn advance(&mut self, ha: i64, attack: bool) {
        let b = self.bins();
        let hs = self.hs;
        let (cur, prev) = (&self.cur, &self.prev);
        if ha == hs {
            self.adv.fill(0.0);
        } else {
            let (hsf, haf) = (hs as f32, ha as f32);
            let hop_based = ha > 0 && ha <= self.w as i64 / 2;
            for m in 0..b {
                let re = cur.lr[m] * prev.lr[m] + cur.li[m] * prev.li[m] + cur.rr[m] * prev.rr[m] + cur.ri[m] * prev.ri[m];
                let im = cur.li[m] * prev.lr[m] - cur.lr[m] * prev.li[m] + cur.ri[m] * prev.rr[m] - cur.rr[m] * prev.ri[m];
                let psi = atan2(im, re);
                let w = 0.5 * (self.omega[m] + self.omega_prev[m]);
                self.adv[m] = if hop_based {
                    // unwrap the hop phase with the instantaneous frequency
                    let u = psi + TAU * ((w * haf - psi) * (1.0 / TAU)).round_ties_even();
                    u / haf * (hsf - haf)
                } else {
                    hsf * w - psi
                };
            }
        }
        let alpha = if ha <= 0 { 4.0 } else { (hs as f32 / ha as f32).clamp(0.125, 8.0) };
        for m in 0..b - 1 {
            let re = cur.lr[m + 1] * cur.lr[m] + cur.li[m + 1] * cur.li[m] + cur.rr[m + 1] * cur.rr[m] + cur.ri[m + 1] * cur.ri[m];
            let im = cur.li[m + 1] * cur.lr[m] - cur.lr[m + 1] * cur.li[m] + cur.ri[m + 1] * cur.rr[m] - cur.rr[m + 1] * cur.ri[m];
            self.dphi[m] = (alpha - 1.0) * atan2(im, re);
        }
        let top = self.mag.iter().chain(&self.mag_prev).fold(0.0f32, |a, v| a.max(*v));
        let tol = top * 1e-4;
        self.heap.clear();
        let two = self.has_old;
        for m in 0..b {
            let (v, p) = (self.mag[m], self.mag_prev[m]);
            if attack && v > 1.4 * p {
                // new energy: original phases
                self.th[m] = 0.0;
                self.old[m] = 0.0;
                self.d[m] = 0.0;
                self.done[m] = 1;
                if v > tol {
                    push(&mut self.heap, v, m as u32 * 2 + 1);
                }
            } else if v <= tol {
                self.done[m] = 1;
                self.th[m] = wrap(self.th[m] + self.adv[m]);
                if two {
                    self.old[m] = wrap(self.old[m] + self.adv[m]);
                }
            } else {
                self.done[m] = 0;
                push(&mut self.heap, p, m as u32 * 2);
            }
        }
        while let Some((_, id)) = pop(&mut self.heap) {
            let m = (id / 2) as usize;
            if id & 1 == 0 {
                if self.done[m] == 0 {
                    self.done[m] = 1;
                    self.th[m] = wrap(self.th[m] + self.adv[m]);
                    if two {
                        self.old[m] = wrap(self.old[m] + self.adv[m]);
                    }
                    push(&mut self.heap, self.mag[m], id + 1);
                }
                continue;
            }
            if m + 1 < b && self.done[m + 1] == 0 {
                self.done[m + 1] = 1;
                self.th[m + 1] = wrap(self.th[m] + self.dphi[m]);
                if two {
                    self.old[m + 1] = wrap(self.old[m] + self.dphi[m]);
                }
                push(&mut self.heap, self.mag[m + 1], id + 2);
            }
            if m > 0 && self.done[m - 1] == 0 {
                self.done[m - 1] = 1;
                self.th[m - 1] = wrap(self.th[m] - self.dphi[m - 1]);
                if two {
                    self.old[m - 1] = wrap(self.old[m] - self.dphi[m - 1]);
                }
                push(&mut self.heap, self.mag[m - 1], id - 2);
            }
        }
    }
    /// Difference old chain - new chain, unwrapped inside each spectral peak and along time.
    fn difference(&mut self, first: bool) {
        let b = self.bins();
        let mut m = 0;
        while m < b {
            // region: up to the next valley
            let mut pk = m;
            let mut e = m;
            while e + 1 < b && (self.mag[e + 1] >= self.mag[e] || e < pk + 1 && self.mag[e + 1] >= self.mag[pk]) {
                e += 1;
                if self.mag[e] > self.mag[pk] {
                    pk = e;
                }
            }
            while e + 1 < b && self.mag[e + 1] < self.mag[e] {
                e += 1;
            }
            let raw = |s: &Self, i: usize| wrap(s.old[i] - s.th[i]);
            let r = raw(self, pk);
            let before = self.d[pk];
            let new = first || self.mag_prev[pk] < 0.1 * self.mag[pk];
            self.d[pk] = if new { r } else { r + TAU * ((before - r) * (1.0 / TAU)).round_ties_even() };
            for i in pk + 1..=e {
                let r = raw(self, i);
                self.d[i] = r + TAU * ((self.d[i - 1] - r) * (1.0 / TAU)).round_ties_even();
            }
            for i in (m..pk).rev() {
                let r = raw(self, i);
                self.d[i] = r + TAU * ((self.d[i + 1] - r) * (1.0 / TAU)).round_ties_even();
            }
            m = e + 1;
        }
    }
    fn synthesize(&mut self) {
        let (w, n, b) = (self.w, self.n, self.bins());
        let g = if self.has_old { self.glide as f32 / GLIDE as f32 } else { 0.0 };
        let shape = match (&mut self.env, self.formant) {
            (Some(e), Some(r)) => {
                e.update(&self.mag, r);
                true
            }
            _ => false,
        };
        for m in 0..b {
            let t = if m == 0 || m == b - 1 {
                0.0
            } else if g > 0.0 {
                self.th[m] + g * self.d[m]
            } else {
                self.th[m]
            };
            let (mut s, mut c) = if t == 0.0 { (0.0, 1.0) } else { t.sin_cos() };
            if shape {
                let k = self.env.as_ref().map_or(1.0, |e| e.gain[m]);
                s *= k;
                c *= k;
            }
            let x = &self.cur;
            let (lr, li) = (x.lr[m] * c - x.li[m] * s, x.lr[m] * s + x.li[m] * c);
            let (rr, ri) = (x.rr[m] * c - x.ri[m] * s, x.rr[m] * s + x.ri[m] * c);
            // Z = L + jR
            self.zr[m] = lr - ri;
            self.zi[m] = li + rr;
            if m > 0 && m < n / 2 {
                self.zr[n - m] = lr + ri;
                self.zi[n - m] = rr - li;
            }
        }
        self.fft.inverse(&mut self.zr, &mut self.zi);
        let h = w / 2;
        let len = self.ola_l.len() as i64;
        let start = self.k * self.hs - h as i64;
        for i in (self.from.saturating_sub(start)).clamp(0, w as i64) as usize..w {
            let z = if i < h { n - h + i } else { i - h };
            let g = self.window[i] * self.norm;
            let o = (start + i as i64).rem_euclid(len) as usize;
            self.ola_l[o] += self.zr[z] * g;
            self.ola_r[o] += self.zi[z] * g;
        }
    }
    /// Takes finished output samples [y, y + l.len()) and clears them.
    pub fn take(&mut self, y: i64, l: &mut [f32], r: &mut [f32]) {
        let len = self.ola_l.len() as i64;
        for i in 0..l.len() {
            let o = (y + i as i64).rem_euclid(len) as usize;
            l[i] = std::mem::take(&mut self.ola_l[o]);
            r[i] = std::mem::take(&mut self.ola_r[o]);
        }
    }
}
fn push(h: &mut Vec<(f32, u32)>, v: f32, id: u32) {
    h.push((v, id));
    let mut i = h.len() - 1;
    while i > 0 {
        let p = (i - 1) / 2;
        if h[p].0 >= h[i].0 {
            break;
        }
        h.swap(p, i);
        i = p;
    }
}
fn pop(h: &mut Vec<(f32, u32)>) -> Option<(f32, u32)> {
    if h.is_empty() {
        return None;
    }
    let top = h.swap_remove(0);
    let n = h.len();
    let mut i = 0;
    loop {
        let l = 2 * i + 1;
        if l >= n {
            break;
        }
        let c = if l + 1 < n && h[l + 1].0 > h[l].0 { l + 1 } else { l };
        if h[i].0 >= h[c].0 {
            break;
        }
        h.swap(i, c);
        i = c;
    }
    Some(top)
}

// ------------------------------------------------------------------ grains (WSOLA)
/// Hops between restarts, and how far around the nominal restart the quietest moment is looked for.
const GRID: i64 = 3000;
const SPAN: i64 = 200;
const DEC: usize = 4;
struct Grains {
    h: i64,
    r: i64,
    fade: Vec<f32>,
    /// Next hop, start of the last grain, and whether there is one.
    k: i64,
    s: i64,
    have: bool,
    next_reset: i64,
    /// The previous hop was inside a transient zone.
    zone: bool,
    /// Output of hop `k - 1`.
    ol: Vec<f32>,
    or: Vec<f32>,
    tmpl: Vec<f32>,
    cand: Vec<f32>,
}
impl Grains {
    fn new(rate: u32) -> Grains {
        let h = ((rate as f64 * 0.010) as usize).next_multiple_of(16);
        let r = ((rate as f64 * 0.012) as usize).next_multiple_of(DEC);
        Grains {
            h: h as i64,
            r: r as i64,
            fade: (0..h).map(|i| hann(i, 2 * h) as f32).collect(),
            k: 0,
            s: 0,
            have: false,
            next_reset: i64::MAX,
            zone: false,
            ol: vec![0.0; h],
            or: vec![0.0; h],
            tmpl: vec![0.0; h / DEC],
            cand: vec![0.0; (2 * r + h) / DEC + 1],
        }
    }
    fn reach(&self) -> i64 {
        self.r + 4 * self.h
    }
    /// Renders hop `k` whose grain nominally starts at source frame `nom`.
    fn hop(&mut self, nom: i64, steady: bool, synth: bool, src: &Window) {
        let natural = self.s + self.h;
        let reset = !self.have || self.k >= self.next_reset;
        let s = if reset {
            nom
        } else if steady && self.zone && (natural - nom).abs() <= self.r {
            natural
        } else if steady {
            // entering the zone around an onset: when the onset masks the splice, be exactly on time, else stay close
            let energy = |a: i64, n: i64| {
                let o = (a - src.base()) as usize;
                src.left()[o..o + n as usize].iter().chain(&src.right()[o..o + n as usize]).map(|x| x * x).sum::<f32>()
            };
            if energy(natural, self.h) * 3.0 < 0.15 * energy(nom, 3 * self.h) { nom } else { self.search(natural, nom, self.r / 3, src) }
        } else {
            self.search(natural, nom, self.r, src)
        };
        self.zone = steady;
        if synth {
            let from = if self.have { natural } else { nom };
            let (a, b) = ((from - src.base()) as usize, (s - src.base()) as usize);
            let (l, r) = (src.left(), src.right());
            for i in 0..self.h as usize {
                let f = self.fade[i];
                self.ol[i] = l[a + i] + (l[b + i] - l[a + i]) * f;
                self.or[i] = r[a + i] + (r[b + i] - r[a + i]) * f;
            }
        }
        self.s = s;
        self.have = true;
        self.k += 1;
    }
    fn search(&mut self, natural: i64, nom: i64, r_max: i64, src: &Window) -> i64 {
        let (rk, full) = ((r_max / DEC as i64) as usize, (self.r / DEC as i64) as usize);
        let (l, r, base) = (src.left(), src.right(), src.base());
        let mono = |p: i64| -> f32 {
            let k = (p - base) as usize;
            let mut s = 0.0;
            for i in k..k + DEC {
                s += l[i] + 0.61 * r[i];
            }
            s
        };
        for (i, t) in self.tmpl.iter_mut().enumerate() {
            *t = mono(natural + (i * DEC) as i64);
        }
        let lo = nom - self.r;
        for (i, c) in self.cand.iter_mut().enumerate() {
            *c = mono(lo + (i * DEC) as i64);
        }
        let n = self.tmpl.len();
        let (k0, k1) = (full - rk, (full + rk).min(self.cand.len() - n - 1));
        let mut e: f32 = self.cand[k0..k0 + n].iter().map(|x| x * x).sum();
        let (mut best, mut at) = (f32::MIN, nom);
        for k in k0..=k1 {
            let p = lo + (k * DEC) as i64;
            let dev = (p - nom) as f32 / self.r as f32;
            let c = crate::dsp::block::dot(&self.tmpl, &self.cand[k..k + n]) / (e + 1e-9).sqrt() * (1.0 - 0.03 * dev * dev);
            if c > best {
                best = c;
                at = p;
            }
            e = (e + self.cand[k + n].powi(2) - self.cand[k].powi(2)).max(0.0);
        }
        let h = self.h as usize;
        let a = (natural - base) as usize;
        let (xl, xr) = (&l[a..a + h], &r[a..a + h]);
        let (mut best, mut fine) = (f32::MIN, at);
        for p in at - DEC as i64 + 1..at + DEC as i64 {
            let b = (p - base) as usize;
            let (yl, yr) = (&l[b..b + h], &r[b..b + h]);
            let dot = crate::dsp::block::dot;
            let c = (dot(xl, yl) + dot(xr, yr)) / (dot(yl, yl) + dot(yr, yr) + 1e-9).sqrt();
            if c > best {
                best = c;
                fine = p;
            }
        }
        fine
    }
}

// ------------------------------------------------------------------ clip stretcher
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Undecided,
    Voc,
    Grains,
}
pub(crate) struct Stretcher {
    mode: Mode,
    voc: Vocoder,
    grains: Grains,
    onsets: Onsets,
    src: Window,
    /// Local time zero in timeline samples.
    anchor: i64,
    /// Audible range of the run, for deciding the engine.
    range: (i64, i64),
    /// Next stretched sample the output is final for.
    y: i64,
    cold: bool,
    /// Transient zone lengths after / before an onset, in output samples.
    za: f64,
    zb: f64,
    /// Resampling stage for pitch changes.
    ybuf: Option<Window>,
    /// Running stretched position for animated pitch: (timeline sample, y).
    yclock: Option<(i64, f64)>,
    /// Gain at the end of the quantum before; NaN where there was none: then it is as it is from the first sample on.
    last_gain: f32,
    /// Source frames on either side of a position in which onsets matter.
    look: i64,
}
/// Timeline sample <-> stretched sample.
#[derive(Clone, Copy)]
struct PitchMap {
    n0: f64,
    y0: f64,
    r: f64,
}
impl PitchMap {
    fn y(&self, n: f64) -> f64 {
        self.y0 + (n - self.n0) * self.r
    }
    fn n(&self, y: f64) -> f64 {
        self.n0 + (y - self.y0) / self.r
    }
}
impl Stretcher {
    /// `random` = the source can be read anywhere cheaply (media, not nested sequences).
    pub fn new(rate: u32, id: &Identity, range: (i64, i64), random: bool) -> Stretcher {
        let voc = Vocoder::new(rate);
        let grains = Grains::new(rate);
        let onsets = Onsets::new(rate);
        let (za, zb) = (voc.w as f64 * 0.5, voc.w as f64 * 0.4);
        let v = id.map.max_speed().clamp(0.05, FASTEST);
        let look = lookaround(v, za, zb) + voc.w as i64;
        let reach = voc.reach().max(grains.reach());
        let span = 2 * look + 2 * reach + onsets.ahead() + onsets.behind() + 3 * onsets.n as i64 + (voc.hs as f64 * v * 2.0) as i64;
        let anchor = (id.base.0 as f64 * rate as f64 / FLICKS as f64).round() as i64;
        let ybuf = (id.pitched() || !id.preserve).then(|| Window::new(16384));
        Stretcher {
            mode: if random { Mode::Undecided } else { Mode::Voc },
            src: Window::new(2 * span as usize),
            voc,
            grains,
            onsets,
            anchor,
            range,
            y: 0,
            cold: true,
            za,
            zb,
            ybuf,
            yclock: None,
            last_gain: f32::NAN,
            look,
        }
    }
    /// As a voice (1) or as anything (2), see `pn_model::schemas::STRETCH`; 0: that was not looked at yet.
    pub fn way(&self) -> i32 {
        match self.mode {
            Mode::Undecided => 0,
            Mode::Grains => 1,
            Mode::Voc => 2,
        }
    }
    /// Pitch ratio of the resampling stage at timeline sample n.
    fn ratio(id: &Identity, n: i64, rate: u32) -> f64 {
        let t = if id.pitch.animated() { Time::from_scale(n, rate as i64) - id.base } else { Time::ZERO };
        let p = 2f64.powf(id.pitch.at(t) as f64 / 12.0);
        // without pitch preservation the speed change is heard as pitch, the pitch parameter comes on top
        if id.preserve { p } else { p * ((id.map.pos(n + Q as i64, rate) - id.map.pos(n, rate)).abs() / Q as f64).clamp(0.02, 32.0) }
    }
    fn varying(id: &Identity) -> bool {
        id.pitch.animated() || (!id.preserve && matches!(id.map, crate::plan::TimeMap::Remap(_)))
    }
    /// Prepares everything so that the next `process` at n is cheap.
    pub fn prime(&mut self, n: i64, id: &Identity, rate: u32, fetch: Fetch) {
        let mut b = Block::ZERO;
        let gain = self.last_gain;
        self.render(n, id, &mut b, rate, fetch);
        self.last_gain = gain;
        if self.ybuf.is_none() {
            // hand the quantum back
            match self.mode {
                Mode::Grains => self.cold = true,
                _ => {
                    self.y -= Q as i64;
                    let len = self.voc.ola_l.len() as i64;
                    for i in 0..Q {
                        let o = (self.y + i as i64).rem_euclid(len) as usize;
                        self.voc.ola_l[o] = b.ch[0][i];
                        self.voc.ola_r[o] = b.ch[1][i];
                    }
                }
            }
        }
    }
    /// Renders timeline samples [n, n + Q).
    pub fn process(&mut self, n: i64, id: &Identity, b: &mut Block, rate: u32, fetch: Fetch) {
        self.render(n, id, b, rate, fetch);
        // a (nearly) standing source fades out instead of droning
        let speed = (pos_at(id, (n + Q as i64) as f64, rate) - pos_at(id, n as f64, rate)).abs() / Q as f64;
        // and what is too fast to be followed is silent: by how fast the stretcher itself goes (it has more to do for a lower pitch, and less for a higher
        // one), and by what can be resampled
        let ratio = if self.ybuf.is_some() { Self::ratio(id, n, rate) } else { 1.0 };
        // (without its pitch kept the ratio is the speed itself, up to 32)
        let fast = if !id.preserve && ratio >= 31.9 { FASTEST + 1.0 } else { speed / ratio };
        let g1 = (((speed - 0.02) / 0.04).clamp(0.0, 1.0) * (FASTEST + 1.0 - fast).clamp(0.0, 1.0)) as f32;
        let g0 = if self.last_gain.is_nan() { g1 } else { self.last_gain };
        if g0 != 1.0 || g1 != 1.0 {
            b.ramp(g0, g1);
        }
        self.last_gain = g1;
    }
    fn render(&mut self, n: i64, id: &Identity, b: &mut Block, rate: u32, fetch: Fetch) {
        let sg = if id.map.backwards() { -1.0 } else { 1.0 };
        if self.mode == Mode::Undecided {
            self.decide(id, rate, sg, &mut *fetch);
        }
        let [l, r] = &mut b.ch;
        let anchor = self.anchor;
        if self.ybuf.is_none() {
            let pos = |yy: f64| sg * pos_at(id, anchor as f64 + yy, rate);
            self.generate(n - anchor, l, r, &pos, fetch);
            return;
        }
        let ratio = Self::ratio(id, n, rate);
        let pm = if Self::varying(id) {
            let (n0, y0) = match self.yclock {
                Some((m, y)) if m == n => (m, y),
                _ => (n, self.integrate(n, id, rate)),
            };
            self.yclock = Some((n + Q as i64, y0 + ratio * Q as f64));
            PitchMap { n0: n0 as f64, y0, r: ratio }
        } else {
            PitchMap { n0: anchor as f64, y0: 0.0, r: ratio }
        };
        let pos = |yy: f64| sg * pos_at(id, pm.n(yy), rate);
        let (p0, p1) = (pm.y(n as f64), pm.y((n + Q as i64) as f64));
        let reach = resample::reach(ratio);
        let (lo, hi) = (p0.floor() as i64 - reach, p1.ceil() as i64 + reach + 1);
        let Some(mut yb) = self.ybuf.take() else { return };
        yb.ensure(lo, hi, |s, l, r| self.generate(s, l, r, &pos, &mut *fetch));
        let step = (p1 - p0) / Q as f64;
        for i in 0..Q {
            let v = resample::sample(yb.left(), yb.right(), yb.base(), p0 + step * i as f64, ratio);
            l[i] = v[0];
            r[i] = v[1];
        }
        self.ybuf = Some(yb);
    }
    /// Speech-like material goes through WSOLA: the splice quality is sampled along the clip.
    fn decide(&mut self, id: &Identity, rate: u32, sg: f64, fetch: Fetch) {
        use crate::dsp::wsola::{SPLICE_SEG, splice_quality};
        if id.stretch != 0 {
            return self.be(if id.stretch == 1 { Mode::Grains } else { Mode::Voc }, rate);
        }
        let k = (rate as usize / 48000).max(1);
        let n = SPLICE_SEG * k;
        let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
        let (a, b) = (sg * pos_at(id, self.range.0 as f64, rate), sg * pos_at(id, self.range.1 as f64, rate));
        let (a, b) = (a.min(b), a.max(b));
        // probes sit on a fixed source grid so that trimming rarely changes the decision
        let grid = (rate as f64 * 0.2).max((b - a) / 48.0);
        let mut v = Vec::with_capacity(64);
        let mut g = (a / grid).ceil();
        while g * grid < b {
            fetch((g * grid) as i64, &mut l, &mut r);
            for (x, y) in l.iter_mut().zip(&r) {
                *x += 0.61 * *y;
            }
            v.push(splice_quality(&l));
            g += 1.0;
        }
        self.be(if crate::dsp::wsola::prefers_splicing(&v) { Mode::Grains } else { Mode::Voc }, rate);
    }
    fn be(&mut self, mode: Mode, rate: u32) {
        self.mode = mode;
        if self.mode == Mode::Grains {
            self.za = rate as f64 * 0.020;
            self.zb = rate as f64 * 0.012;
        }
        self.src.clear();
    }
    /// Stretched position of timeline sample n for a varying ratio, from the anchor in quantum steps.
    fn integrate(&self, n: i64, id: &Identity, rate: u32) -> f64 {
        let q = Q as i64;
        let (mut y, a) = (0.0, self.anchor.div_euclid(q) * q);
        if n >= a {
            let mut m = a;
            while m < n {
                y += Self::ratio(id, m, rate) * q as f64;
                m += q;
            }
        } else {
            let mut m = a;
            while m > n {
                m -= q;
                y -= Self::ratio(id, m, rate) * q as f64;
            }
        }
        y
    }
    /// Produces stretched samples [y, y + l.len()).
    fn generate(&mut self, y: i64, l: &mut [f32], r: &mut [f32], pos: &dyn Fn(f64) -> f64, fetch: Fetch) {
        let restart = self.cold || y != self.y;
        self.cold = false;
        if self.mode == Mode::Grains {
            return self.generate_grains(restart, y, l, r, pos, fetch);
        }
        let half = self.voc.w as i64 / 2;
        let hs = self.voc.hs;
        if restart {
            // first frame that touches y, then back to the start of its chunk (one more when still gliding)
            let first = (y - half).div_euclid(hs) + 1;
            let mut k = first.div_euclid(CHUNK) * CHUNK;
            if first - k < GLIDE {
                k -= CHUNK;
            }
            self.voc.restart(k);
            self.voc.from = y;
            self.onsets.restart(pos((k * hs) as f64).floor() as i64 - self.look);
            self.src.clear();
            self.y = y;
            while self.voc.k < first {
                self.step(false, pos, fetch);
            }
        }
        // longest run per pass is limited by the OLA ring
        let pass = (self.voc.ola_l.len() - self.voc.w - hs as usize) as i64;
        let mut at = 0usize;
        while at < l.len() {
            let n = (l.len() - at).min(pass as usize);
            let end = self.y + n as i64;
            while self.voc.k * hs - half < end {
                self.step(true, pos, fetch);
            }
            self.voc.take(self.y, &mut l[at..at + n], &mut r[at..at + n]);
            self.y = end;
            at += n;
        }
    }
    fn generate_grains(&mut self, restart: bool, y: i64, l: &mut [f32], r: &mut [f32], pos: &dyn Fn(f64) -> f64, fetch: Fetch) {
        let h = self.grains.h;
        if restart {
            let first = y.div_euclid(h);
            let mut j = (first + SPAN).div_euclid(GRID);
            let mut k = self.quiet(j, pos, fetch);
            if k > first {
                j -= 1;
                k = self.quiet(j, pos, fetch);
            }
            self.grains.have = false;
            self.grains.k = k;
            self.grains.next_reset = self.quiet(j + 1, pos, fetch);
            self.onsets.restart(pos(((k + 1) * h) as f64).floor() as i64 - self.look);
            self.src.clear();
            while self.grains.k < first {
                self.hop(self.grains.k == first - 1, pos, fetch);
            }
            self.y = y;
        }
        let mut at = 0usize;
        while at < l.len() {
            let k = self.y.div_euclid(h);
            if self.grains.k <= k {
                self.hop(true, pos, fetch);
            }
            let o = (self.y - k * h) as usize;
            let n = (h as usize - o).min(l.len() - at);
            l[at..at + n].copy_from_slice(&self.grains.ol[o..o + n]);
            r[at..at + n].copy_from_slice(&self.grains.or[o..o + n]);
            at += n;
            self.y += n as i64;
        }
    }
    /// Hop of restart j: the quietest moment around its nominal place.
    fn quiet(&mut self, j: i64, pos: &dyn Fn(f64) -> f64, fetch: Fetch) -> i64 {
        let h = self.grains.h;
        let g = j * GRID;
        let (mut best, mut at) = (f32::MAX, g);
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        let mut k = g - SPAN;
        let mut last = [0.0f32; 2];
        while k < g + SPAN {
            let mut e = 0.0;
            for half in 0..2 {
                fetch(pos(((k + 1) * h + half * h / 2) as f64) as i64, &mut l, &mut r);
                e += l.iter().chain(&r).map(|x| x * x).sum::<f32>();
            }
            // smoothed over three probes; ties go to the nominal place
            let s = e + last[0] + last[1] + 1e-7 * ((k - g).abs() as f32 / SPAN as f32);
            last = [e, last[0]];
            if s < best {
                best = s;
                at = k - 2;
            }
            k += 2;
        }
        at
    }
    fn hop(&mut self, synth: bool, pos: &dyn Fn(f64) -> f64, fetch: Fetch) {
        let h = self.grains.h;
        let y = ((self.grains.k + 1) * h) as f64;
        let p = pos(y);
        self.view(p, &mut *fetch);
        let v = self.speed(pos, y);
        let (c, _, exact) = self.warp(y, p, v, pos);
        self.grains.hop(c - h, exact, synth, &self.src);
        if self.grains.k > self.grains.next_reset {
            let j = (self.grains.next_reset + SPAN).div_euclid(GRID);
            self.grains.next_reset = self.quiet(j + 1, pos, fetch);
        }
    }
    /// Makes the source around position p readable and its onsets known.
    fn view(&mut self, p: f64, fetch: Fetch) {
        let at = p.floor() as i64;
        let n = self.onsets.n as i64;
        let reach = self.voc.reach().max(self.grains.reach());
        let (lo, hi) = (at - self.look - self.onsets.behind() - n, at + self.look + self.onsets.ahead() + reach + n);
        self.src.ensure(lo, hi, &mut *fetch);
        // (where the source jumps, as behind a point of a speed map that holds, what was looked at for onsets lies outside of what is read now: they
        // are looked for anew from here)
        let next = self.onsets.next * self.onsets.hop - n / 2;
        if next < self.src.base() || next > at + self.look + self.onsets.ahead() {
            self.onsets.restart(at - self.look)
        }
        self.onsets.scan(at + self.look, &self.src);
    }
    fn speed(&self, pos: &dyn Fn(f64) -> f64, y: f64) -> f64 {
        let h = 512.0;
        ((pos(y + h) - pos(y - h)) / (2.0 * h)).clamp(0.02, FASTEST)
    }
    fn step(&mut self, synth: bool, pos: &dyn Fn(f64) -> f64, fetch: Fetch) {
        let y = (self.voc.k * self.voc.hs) as f64;
        let p = pos(y);
        self.view(p, fetch);
        let v = self.speed(pos, y);
        let (c, attack, _) = self.warp(y, p, v, pos);
        self.voc.frame(c, attack, synth, &self.src);
    }
    /// Source position for stretched time y: the nominal position p, bent so that the neighbourhood of onsets runs at 1:1. Also tells
    /// whether an onset is inside the analysis window, and whether y lies in a 1:1 zone.
    fn warp(&self, y: f64, p: f64, v: f64, pos: &dyn Fn(f64) -> f64) -> (i64, bool, bool) {
        let (c, attack, exact) = self.warp_at(y, p, v, pos);
        // (where the source jumps, as behind a point of a speed map that holds, onsets on the other side bend it beyond what is read: it is not bent
        // there)
        if (c as f64 - p).abs() > self.look as f64 { (p.round() as i64, false, false) } else { (c, attack, exact) }
    }
    fn warp_at(&self, y: f64, p: f64, v: f64, pos: &dyn Fn(f64) -> f64) -> (i64, bool, bool) {
        // (beyond the fastest there is nothing to bend: what lies around it is not at hand)
        if (v - 1.0).abs() < 1e-9 || v >= FASTEST {
            return (p.round() as i64, false, false);
        }
        let (za, zb) = (self.za, self.zb);
        let tmax = (za + zb) / zone_limit(v);
        let (a, b) = self.onsets.around(p);
        // output times of the neighbouring onsets
        let inv = |o: i64| {
            let mut t = y + (o as f64 - p) / v;
            for _ in 0..3 {
                let s = self.speed(pos, t);
                t += (o as f64 - pos(t)) / s;
            }
            t
        };
        let ta = a.map(|o| (o as f64, inv(o))).filter(|t| y - t.1 < 2.0 * tmax);
        let tb = b.map(|o| (o as f64, inv(o))).filter(|t| t.1 - y < 2.0 * tmax);
        let dist = match (ta, tb) {
            (Some(a), Some(b)) => b.1 - a.1,
            _ => f64::MAX,
        };
        let k = (zone_limit(v) * dist / (za + zb)).min(1.0);
        let (za, zb) = (za * k, zb * k);
        let near = |t: Option<(f64, f64)>| t.is_some_and(|t| (y - t.1).abs() < self.voc.w as f64 * 0.5);
        let attack = near(ta) || near(tb);
        if let Some((o, t)) = ta {
            if y - t <= za {
                return ((o + (y - t)).round() as i64, attack, true);
            }
        }
        if let Some((o, t)) = tb {
            if t - y <= zb {
                return ((o - (t - y)).round() as i64, attack, true);
            }
        }
        let c = match (ta, tb) {
            (Some((oa, t0)), Some((ob, t1))) if dist < 2.0 * tmax => {
                let (y0, y1, p0, p1) = (t0 + za, t1 - zb, oa + za, ob - zb);
                p0 + (p1 - p0) * (y - y0) / (y1 - y0).max(1.0)
            }
            _ => {
                // recover the deviation over tmax on either side
                let mut dev = 0.0;
                if let Some((o, t)) = ta {
                    if y - t < tmax {
                        let start = (o + za) - pos(t + za);
                        dev += start * (1.0 - (y - t - za) / (tmax - za).max(1.0));
                    }
                }
                if let Some((o, t)) = tb {
                    if t - y < tmax {
                        let start = (o - zb) - pos(t - zb);
                        dev += start * (1.0 - (t - y - zb) / (tmax - zb).max(1.0));
                    }
                }
                p + dev
            }
        };
        (c.round() as i64, attack, false)
    }
}
/// The pitch is kept up to this speed; what is faster is silent.
pub(crate) const FASTEST: f64 = 16.0;
fn pos_at(id: &Identity, n: f64, rate: u32) -> f64 {
    match &id.map {
        crate::plan::TimeMap::Linear { z, v } => z + n * v,
        m => {
            let f = n.floor();
            let (a, b) = (m.pos(f as i64, rate), m.pos(f as i64 + 1, rate));
            a + (b - a) * (n - f)
        }
    }
}
/// Largest fraction of the distance between two onsets that may run at 1:1 without distorting the rest too much.
fn zone_limit(v: f64) -> f64 {
    if v >= 1.0 { 0.6 * v / (1.6 * v - 1.0) } else { 0.6 * v / (1.0 - 0.4 * v) }
}
/// Source frames on either side of a position in which onsets can matter.
fn lookaround(v: f64, za: f64, zb: f64) -> i64 {
    (2.0 * (za + zb) / zone_limit(v) * v) as i64 + 4096
}
