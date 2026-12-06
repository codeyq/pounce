//! Broadband noise reduction: STFT with decision-directed Wiener gains and either an adaptive noise estimate (speech presence probability,
//! Gerkmann & Hendriks 2012, capped by a sliding minimum) or a learned profile.
use super::basic::blend;
use super::{Fx, FxCtx, Par};
use crate::dsp::delay::Smooth;
use crate::dsp::fft::Fft;
use crate::dsp::math::hann;
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};

const BANDS: usize = 64;
/// Noise floor measured on a noise-only passage: density in dB (full scale² / Hz, both channels summed) on 64 log-spaced bands 20 Hz..24 kHz.
#[derive(Clone, Debug, PartialEq)]
pub struct NoiseProfile {
    pub db: [f32; BANDS],
}
impl NoiseProfile {
    fn band_of(hz: f64) -> f64 {
        (hz.max(20.0) / 20.0).ln() / (24000f64 / 20.0).ln() * (BANDS - 1) as f64
    }
    /// Density in dB at a frequency.
    pub fn at(&self, hz: f64) -> f32 {
        let x = Self::band_of(hz).clamp(0.0, (BANDS - 1) as f64);
        let i = (x as usize).min(BANDS - 2);
        let f = (x - i as f64) as f32;
        self.db[i] + (self.db[i + 1] - self.db[i]) * f
    }
    /// Compact text for a `Str` effect parameter.
    pub fn to_text(&self) -> String {
        pn_base::base64_encode(&self.db.map(|d| ((d + 170.0) * 1.5).round().clamp(0.0, 255.0) as u8))
    }
    pub fn from_text(s: &str) -> Option<NoiseProfile> {
        let b = pn_base::base64_decode(s.trim()).ok()?;
        (b.len() == BANDS).then(|| NoiseProfile { db: std::array::from_fn(|i| b[i] as f32 / 1.5 - 170.0) })
    }
}
/// Learns a profile from interleaved stereo audio that contains only the noise (at least about 0.3 s).
pub fn learn_noise_profile(x: &[f32], rate: u32) -> Option<NoiseProfile> {
    let n = 4096;
    let frames = x.len() / CH;
    if frames < n {
        return None;
    }
    let mut fft = Fft::<f32>::new(n);
    let mut p = vec![0.0f64; n / 2 + 1];
    let mut count = 0.0;
    let mut s = 0;
    while s + n <= frames {
        let mut re: Vec<f32> = (0..n).map(|i| x[2 * (s + i)] * hann(i, n) as f32).collect();
        let mut im: Vec<f32> = (0..n).map(|i| x[2 * (s + i) + 1] * hann(i, n) as f32).collect();
        fft.forward(&mut re, &mut im);
        for (k, p) in p.iter_mut().enumerate() {
            let j = (n - k) % n;
            // |L|^2 + |R|^2 of the packed pair
            *p += 0.5 * ((re[k] as f64).powi(2) + (im[k] as f64).powi(2) + (re[j] as f64).powi(2) + (im[j] as f64).powi(2));
        }
        count += 1.0;
        s += n / 2;
    }
    // density: |X|^2 / (sum w^2 fs), sum w^2 = 3n/8
    let g = 1.0 / (count * 0.375 * n as f64 * rate as f64);
    let mut db = [0.0f32; BANDS];
    for (b, d) in db.iter_mut().enumerate() {
        let hz = |x: f64| 20.0 * (24000f64 / 20.0).powf(x / (BANDS - 1) as f64);
        let (a, z) = (hz(b as f64 - 0.5), hz(b as f64 + 0.5));
        let bin = rate as f64 / n as f64;
        let (i, j) = (((a / bin).floor() as usize).clamp(1, n / 2), ((z / bin).ceil() as usize).clamp(1, n / 2));
        let m = p[i..=j].iter().sum::<f64>() / (j - i + 1) as f64;
        *d = (10.0 * (m * g).max(1e-17).log10()) as f32;
    }
    Some(NoiseProfile { db })
}

/// The processor, also used inside the voice chain.
pub(super) struct Denoiser {
    n: usize,
    hop: usize,
    rate: f64,
    fft: Fft<f32>,
    win: Vec<f32>,
    x: [Vec<f32>; CH],
    ola: [Vec<f32>; CH],
    out: [Vec<f32>; CH],
    fill: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    noise: Vec<f32>,
    smooth: Vec<f32>,
    min_cur: Vec<f32>,
    min_old: Vec<f32>,
    spp: Vec<f32>,
    /// a-priori SNR memory: G^2 gamma of the previous frame.
    prior: Vec<f32>,
    gain: Vec<f32>,
    cum: Vec<f32>,
    frames: u32,
    fixed: Option<Vec<f32>>,
    /// Smoothed power of the last frames (late reverberation estimate) and the estimate itself.
    past: Vec<Vec<f32>>,
    late: Vec<f32>,
    pub reduction: f32,
}
/// Frames between the direct sound and what counts as late reverberation (about 53 ms).
const LATE: usize = 5;
/// Share of the power that is no room where nobody speaks any more, and where somebody does; how far a room is taken down then (dB).
const SILENT: f32 = 0.02;
const SPOKEN: f32 = 0.1;
const WITHIN: f32 = 4.0;
#[derive(Clone, Copy)]
pub(super) struct DenoiseParams {
    /// Largest attenuation in dB.
    pub amount: f32,
    /// Extra noise estimate in dB (over-subtraction).
    pub bias: f32,
    /// 0..1 spectral smoothing of the gains.
    pub smoothing: f32,
    /// The same where hardly anything but noise is left, over a wider part.
    pub wide: f32,
    /// Use the learned profile when there is one.
    pub learned: bool,
    /// Without a profile: forget the noise estimate only very slowly.
    pub steady: bool,
    /// 0..1 suppression of late reverberation (with `tail`: how far down it is taken).
    pub room: f32,
    /// What a room does: its reverberation time (seconds for 60 dB), and how far down it is taken at most (dB).
    pub decay: f32,
    pub depth: f32,
    /// Reverberation against the direct sound, as power, where that is said (0: everything that a room could still say of what was counts as reverberation).
    pub tail: f32,
}
/// Of a room that nobody has said anything of.
pub(super) const DECAY: f32 = 0.5;
pub(super) const DEPTH: f32 = 15.0;
impl Denoiser {
    pub fn new(rate: f64, profile: Option<&NoiseProfile>) -> Denoiser {
        let scale = ((rate / 50000.0).ceil() as usize).next_power_of_two();
        let n = 2048 * scale;
        let b = n / 2 + 1;
        // density -> |X|^2 with a Hann-root window (sum w^2 = n / 2)
        let fixed = profile
            .map(|p| (0..b).map(|k| (10f64.powf(p.at(k as f64 * rate / n as f64) as f64 / 10.0) * 0.5 * n as f64 * rate) as f32).collect());
        Denoiser {
            n,
            hop: n / 4,
            rate,
            fft: Fft::new(n),
            win: (0..n).map(|i| hann(i, n).sqrt() as f32).collect(),
            x: [vec![0.0; n], vec![0.0; n]],
            ola: [vec![0.0; n], vec![0.0; n]],
            out: [vec![0.0; n / 4], vec![0.0; n / 4]],
            fill: 0,
            re: vec![0.0; n],
            im: vec![0.0; n],
            noise: vec![0.0; b],
            smooth: vec![0.0; b],
            min_cur: vec![f32::MAX; b],
            min_old: vec![f32::MAX; b],
            spp: vec![0.5; b],
            prior: vec![1.0; b],
            gain: vec![1.0; b],
            cum: vec![0.0; b],
            frames: 0,
            fixed,
            past: vec![vec![0.0; b]; LATE],
            late: vec![0.0; b],
            reduction: 0.0,
        }
    }
    pub fn latency(&self) -> usize {
        self.n
    }
    /// `sample` = timeline sample at the output.
    pub fn reset(&mut self, sample: i64) {
        for v in self.x.iter_mut().chain(&mut self.ola).chain(&mut self.out) {
            v.fill(0.0);
        }
        self.noise.fill(0.0);
        self.smooth.fill(0.0);
        self.min_cur.fill(f32::MAX);
        self.min_old.fill(f32::MAX);
        self.spp.fill(0.5);
        self.prior.fill(1.0);
        self.gain.fill(1.0);
        self.past.iter_mut().for_each(|v| v.fill(0.0));
        self.late.fill(0.0);
        self.frames = 0;
        self.fill = (sample + self.n as i64).rem_euclid(self.hop as i64) as usize;
        self.reduction = 0.0;
    }
    pub fn process(&mut self, b: &mut Block, p: &DenoiseParams) {
        let (n, hop, at) = (self.n, self.hop, self.fill);
        for c in 0..CH {
            for i in 0..Q {
                self.x[c][n - hop + at + i] = std::mem::replace(&mut b.ch[c][i], self.out[c][at + i]);
            }
        }
        self.fill += Q;
        if self.fill < hop {
            return;
        }
        self.fill = 0;
        self.frame(p);
        for c in 0..CH {
            self.x[c].copy_within(hop.., 0);
            self.out[c].copy_from_slice(&self.ola[c][..hop]);
            self.ola[c].copy_within(hop.., 0);
            self.ola[c][n - hop..].fill(0.0);
        }
    }
    fn frame(&mut self, p: &DenoiseParams) {
        let (n, half) = (self.n, self.n / 2);
        for i in 0..n {
            self.re[i] = self.x[0][i] * self.win[i];
            self.im[i] = self.x[1][i] * self.win[i];
        }
        self.fft.forward(&mut self.re, &mut self.im);
        self.frames += 1;
        // the first frames after a reset are only partly filled: no statistics from them
        let first = self.frames <= 6;
        // sliding minimum over 1.2 .. 2.4 s (12 .. 24 s when steady)
        let turn = (if p.steady { 12.0 } else { 1.2 } * self.rate / self.hop as f64) as u32;
        let roll = self.frames.is_multiple_of(turn.max(1));
        // bias of a minimum over that many frames
        let cap = if p.steady { 6.0 } else { 4.0 };
        let room = p.room.clamp(0.0, 1.0);
        let floor = 10f32.powf(-(p.amount.abs() + p.depth * room) / 20.0);
        // power decay per hop
        let rho = (-13.8 * self.hop as f64 / (p.decay.max(0.05) as f64 * self.rate)).exp() as f32;
        let kappa = rho.powi(LATE as i32);
        let slot = self.frames as usize % LATE;
        let bias = 10f32.powf(p.bias / 10.0);
        let learned = if p.learned { self.fixed.as_deref() } else { None };
        const XI: f32 = 31.623;
        let keep = if p.tail > 0.0 { 0.8 } else { 0.96 };
        let (mut e_in, mut e_out, mut spoken) = (1e-12f32, 1e-12f32, 0.0f32);
        for k in 0..=half {
            let j = (n - k) % n;
            let y = 0.5 * (self.re[k] * self.re[k] + self.im[k] * self.im[k] + self.re[j] * self.re[j] + self.im[j] * self.im[j]);
            // adaptive estimate
            let nz = &mut self.noise[k];
            if first || *nz <= 0.0 {
                *nz = y;
                self.smooth[k] = y;
            }
            self.smooth[k] += 0.15 * (y - self.smooth[k]);
            let g = y / nz.max(1e-12);
            let mut s = 1.0 / (1.0 + (1.0 + XI) * (-g * XI / (1.0 + XI)).max(-60.0).exp());
            self.spp[k] = 0.9 * self.spp[k] + 0.1 * s;
            if self.spp[k] > 0.99 {
                s = s.min(0.99);
            }
            let est = (1.0 - s) * y + s * *nz;
            *nz += 0.2 * (est - *nz);
            if !first && self.smooth[k] > 1e-13 {
                self.min_cur[k] = self.min_cur[k].min(self.smooth[k]);
            }
            let m = self.min_cur[k].min(self.min_old[k]);
            if self.frames > 20 && m < f32::MAX {
                *nz = nz.min(cap * m + 1e-12);
            }
            if roll {
                self.min_old[k] = self.min_cur[k];
                self.min_cur[k] = self.smooth[k];
            }
            let mut noise = learned.map_or(*nz, |f| f[k]) * bias;
            if room > 0.0 {
                let over = if p.tail > 0.0 {
                    // what was said a moment ago goes on in the room (Lebart, Boucher, Denbigh, Acta Acustica 87, 2001: a decay of white noise)
                    self.late[k] = rho * self.late[k] + (1.0 - rho) * p.tail * self.past[slot][k];
                    self.past[slot][k] = (self.smooth[k] - self.late[k]).max(0.0);
                    1.0
                } else {
                    self.late[k] = (rho * self.late[k]).max(kappa * self.past[slot][k]);
                    self.past[slot][k] = self.smooth[k];
                    2.0 * room
                };
                // with the noise amount at zero only the reverberation is removed
                noise = if p.amount.abs() < 0.1 { 0.0 } else { noise } + over * self.late[k];
            }
            // decision directed Wiener gain
            let gamma = (y / noise.max(1e-12)).min(1e4);
            let xi = (keep * self.prior[k] + (1.0 - keep) * (gamma - 1.0).max(0.0)).max(1e-3);
            let w = xi / (1.0 + xi);
            self.prior[k] = w * w * gamma;
            // (what is taken for a room leaves the power of what is said, not less)
            self.gain[k] = if p.tail > 0.0 { w.sqrt() } else { w }.max(floor);
            e_in += y;
            e_out += y * self.gain[k] * self.gain[k];
            spoken += y * w;
        }
        if p.tail > 0.0 {
            // where somebody speaks hardly anything is turned down: the voice hides the room, and the ends of words are as weak as what the room says of their beginnings
            let said = ((spoken / e_in - SILENT) / (SPOKEN - SILENT)).clamp(0.0, 1.0);
            let least = floor.powf(1.0 - said) * 10f32.powf(-WITHIN * room / 20.0).max(floor).powf(said);
            self.gain[..=half].iter_mut().for_each(|g| *g = g.max(least));
        }
        // musical noise (after Esch and Vary): where hardly anything but noise is left, the gain is that of a wider part of the spectrum, so that no single
        // peak of the noise stands alone
        let left = e_out / e_in;
        const MOST: f32 = 0.4;
        const WIDEST: f32 = 24.0;
        let w = (p.wide.clamp(0.0, 1.0) * WIDEST * (1.0 - left / MOST).max(0.0)).round() as usize;
        if w > 0 {
            let mut sum = 0.0;
            for k in 0..=half {
                sum += self.gain[k];
                self.cum[k] = sum
            }
            for k in 0..=half {
                let (a, b) = (k.saturating_sub(w), (k + w).min(half));
                let s = self.cum[b] - if a > 0 { self.cum[a - 1] } else { 0.0 };
                self.gain[k] = s / (b - a + 1) as f32
            }
        }
        // smooth the gains across frequency against musical noise
        let a = 0.25 * p.smoothing.clamp(0.0, 1.0);
        let mut prev = self.gain[0];
        for k in 1..half {
            let cur = self.gain[k];
            self.gain[k] = cur + a * (prev + self.gain[k + 1] - 2.0 * cur);
            prev = cur;
        }
        for k in 0..n {
            let g = self.gain[if k <= half { k } else { n - k }];
            self.re[k] *= g;
            self.im[k] *= g;
        }
        self.fft.inverse(&mut self.re, &mut self.im);
        // sqrt-Hann twice at 75 % overlap sums to 2
        let s = 1.0 / (2.0 * n as f32);
        for i in 0..n {
            let w = self.win[i] * s;
            self.ola[0][i] += self.re[i] * w;
            self.ola[1][i] += self.im[i] * w;
        }
        self.reduction = 10.0 * (e_in / e_out).log10();
    }
}
pub(super) struct NoiseFx {
    d: Denoiser,
    dry: Vec<Block>,
    pos: usize,
    wet: Smooth,
    heard: Smooth,
    has_profile: bool,
    p: [Par; 6],
}
impl NoiseFx {
    /// A learned profile travels as the text parameter `profile` ([`NoiseProfile::to_text`]) and is used while `adaptive` is off.
    pub fn create(rate: f64, s: &'static ParamSchema, v: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let profile = NoiseProfile::from_text(v.text("profile"));
        let d = Denoiser::new(rate, profile.as_ref());
        Box::new(NoiseFx {
            dry: vec![Block::ZERO; d.latency() / Q],
            d,
            pos: 0,
            wet: Smooth::new(rate, 0.02),
            heard: Smooth::new(rate, 0.02),
            has_profile: profile.is_some(),
            p: [p("reduction", 12.0), p("sensitivity", 50.0), p("smoothing", 50.0), p("adaptive", 1.0), p("listen", 0.0), p("mix", 100.0)],
        })
    }
}
impl Fx for NoiseFx {
    fn latency(&self) -> usize {
        self.d.latency()
    }
    fn settle(&self, _: &LiveSet) -> usize {
        96000
    }
    fn reset(&mut self, c: &FxCtx) {
        self.d.reset(c.sample);
        self.dry.fill(Block::ZERO);
        self.pos = 0;
        self.wet.reset();
        self.heard.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [red, sens, smooth, adaptive, listen, mix] = &self.p;
        let dry = std::mem::replace(&mut self.dry[self.pos], *b);
        self.pos = (self.pos + 1) % self.dry.len();
        let adaptive = adaptive.on(c.p);
        // 0..100 % around 50: -6 .. +6 dB on the noise estimate
        let bias = (sens.get(c.p) - 50.0) * 0.12;
        self.d.process(
            b,
            &DenoiseParams {
                amount: red.get(c.p),
                bias,
                smoothing: smooth.frac(c.p),
                wide: smooth.frac(c.p),
                learned: !adaptive && self.has_profile,
                steady: !adaptive,
                room: 0.0,
                decay: DECAY,
                depth: DEPTH,
                tail: 0.0,
            },
        );
        super::restore::removed(&mut self.heard, &dry, b, listen.on(c.p));
        blend(&mut self.wet, &dry, b, mix.frac(c.p));
    }
    fn reduction(&self) -> f32 {
        self.d.reduction
    }
}
