//! Vocal remover: what lies in the middle of a stereo mix (the voice of most songs) taken out, or kept alone. Frequency by frequency, the cross-spectrum of the
//! two channels says how much of what is there is the same on both sides, in phase and as loud (after Avendano and Jot, "A frequency-domain approach to
//! multichannel upmix", JAES 52, 2004); that part is the middle. Below a crossover nothing is touched (bass and kick drum are in the middle too).
use super::{Fx, FxCtx, Par};
use crate::dsp::fft::RealFft;
use crate::dsp::math::hann;
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use pn_model::{ParamSchema, ParamSet};

/// How much of the cross-spectrum of the frame before stays (per hop of a quarter of a frame).
const KEEP: f32 = 0.6;
/// Below so much likeness (2 Re S_lr / (S_ll + S_rr)) nothing is the middle; above `ALL` all of it is.
const SOME: f32 = 0.7;
const ALL: f32 = 0.95;

pub(super) struct CentreFx {
    n: usize,
    hop: usize,
    rate: f64,
    fft: RealFft<f32>,
    win: Vec<f32>,
    x: [Vec<f32>; CH],
    ola: [Vec<f32>; CH],
    out: [Vec<f32>; CH],
    fill: usize,
    /// Spectra of the frame: re and im of each channel.
    re: [Vec<f32>; CH],
    im: [Vec<f32>; CH],
    t: Vec<f32>,
    /// Smoothed auto- and cross-spectra.
    ll: Vec<f32>,
    rr: Vec<f32>,
    lr: Vec<f32>,
    p: [Par; 3],
}
impl CentreFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let n = 4096 * ((rate / 50000.0).ceil() as usize).next_power_of_two();
        let b = n / 2 + 1;
        Box::new(CentreFx {
            n,
            hop: n / 4,
            rate,
            fft: RealFft::new(n),
            win: (0..n).map(|i| hann(i, n).sqrt() as f32).collect(),
            x: [vec![0.0; n], vec![0.0; n]],
            ola: [vec![0.0; n], vec![0.0; n]],
            out: [vec![0.0; n / 4], vec![0.0; n / 4]],
            fill: 0,
            re: [vec![0.0; b], vec![0.0; b]],
            im: [vec![0.0; b], vec![0.0; b]],
            t: vec![0.0; n],
            ll: vec![0.0; b],
            rr: vec![0.0; b],
            lr: vec![0.0; b],
            p: [p("vocals", 0.0), p("amount", 100.0), p("bass", 120.0)],
        })
    }
    fn frame(&mut self, keep: bool, amount: f32, bass: f32) {
        let (n, b) = (self.n, self.n / 2 + 1);
        for c in 0..CH {
            for i in 0..n {
                self.t[i] = self.x[c][i] * self.win[i];
            }
            self.fft.forward(&self.t, &mut self.re[c], &mut self.im[c]);
        }
        let hz = self.rate as f32 / n as f32;
        for k in 0..b {
            let (lr, li, rr, ri) = (self.re[0][k], self.im[0][k], self.re[1][k], self.im[1][k]);
            self.ll[k] = KEEP * self.ll[k] + (1.0 - KEEP) * (lr * lr + li * li);
            self.rr[k] = KEEP * self.rr[k] + (1.0 - KEEP) * (rr * rr + ri * ri);
            // Re (L conj R)
            self.lr[k] = KEEP * self.lr[k] + (1.0 - KEEP) * (lr * rr + li * ri);
            let like = 2.0 * self.lr[k] / (self.ll[k] + self.rr[k] + 1e-20);
            let w = ((like - SOME) / (ALL - SOME)).clamp(0.0, 1.0);
            let w = w * w * (3.0 - 2.0 * w);
            // above the crossover, over half an octave; below it nothing changes, whether the middle goes or stays alone
            let up = (((k as f32 * hz).max(1e-3) / bass).log2() * 2.0 + 0.5).clamp(0.0, 1.0);
            let (cr, ci) = (0.5 * w * (lr + rr), 0.5 * w * (li + ri));
            let a = amount * up;
            if keep {
                for c in 0..CH {
                    self.re[c][k] += a * (cr - self.re[c][k]);
                    self.im[c][k] += a * (ci - self.im[c][k]);
                }
            } else {
                for c in 0..CH {
                    self.re[c][k] -= a * cr;
                    self.im[c][k] -= a * ci;
                }
            }
        }
        // sqrt-Hann twice at 75 % overlap sums to 2
        for c in 0..CH {
            self.fft.inverse(&self.re[c], &self.im[c], &mut self.t);
            for i in 0..n {
                self.ola[c][i] += self.t[i] * self.win[i] * 0.5;
            }
        }
    }
}
impl Fx for CentreFx {
    fn latency(&self) -> usize {
        self.n
    }
    fn settle(&self, _: &LiveSet) -> usize {
        2 * self.n
    }
    fn reset(&mut self, c: &FxCtx) {
        for v in self.x.iter_mut().chain(&mut self.ola).chain(&mut self.out) {
            v.fill(0.0)
        }
        self.ll.fill(0.0);
        self.rr.fill(0.0);
        self.lr.fill(0.0);
        self.fill = (c.sample + self.n as i64).rem_euclid(self.hop as i64) as usize;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let (n, hop, at) = (self.n, self.hop, self.fill);
        for ch in 0..CH {
            for i in 0..Q {
                self.x[ch][n - hop + at + i] = std::mem::replace(&mut b.ch[ch][i], self.out[ch][at + i]);
            }
        }
        self.fill += Q;
        if self.fill < hop {
            return;
        }
        self.fill = 0;
        let [vocals, amount, bass] = self.p;
        self.frame(vocals.choice(c.p) == "keep", amount.frac(c.p).clamp(0.0, 1.0), bass.get(c.p).max(20.0));
        for ch in 0..CH {
            self.x[ch].copy_within(hop.., 0);
            self.out[ch].copy_from_slice(&self.ola[ch][..hop]);
            self.ola[ch].copy_within(hop.., 0);
            self.ola[ch][n - hop..].fill(0.0);
        }
    }
}
