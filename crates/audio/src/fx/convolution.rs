//! Convolution with an impulse response (a room that was recorded): uniform partitions in the frequency domain. What a block needs of the past is added up
//! while the block before it plays, so that no quantum has much more to do than another. The latency of one partition is compensated by the engine.
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, highpass1, lowpass};
use crate::dsp::delay::{DelayLine, Smooth};
use crate::dsp::fft::RealFft;
use crate::dsp::{Block, CH, Q};
use crate::ir::{self, BINS, PART, Response, Slot};
use crate::live::LiveSet;
use parking_lot::Mutex;
use pn_model::{ParamSchema, ParamSet};
use std::sync::Arc;

const STEPS: usize = PART / Q;
/// What one processor needs besides the response, made away from the mix.
struct Work {
    ir: Arc<Response>,
    fft: RealFft<f32>,
    /// Spectra of the input, the last `parts` of them, a ring: side after side in each place.
    past: Vec<f32>,
    at: usize,
    /// Two partitions of the input per side: the last one and the one that comes.
    input: [Vec<f32>; CH],
    /// What the past adds to the next block; per side, real then imaginary.
    sum: [Vec<f32>; CH],
    out: [Vec<f32>; CH],
    t: Vec<f32>,
    /// Gain of each partition: the tail made shorter.
    tail: Vec<f32>,
    decay: f32,
}
impl Work {
    fn new(ir: Arc<Response>) -> Work {
        let n = ir.parts;
        Work {
            fft: RealFft::new(PART * 2),
            past: vec![0.0; n * CH * BINS * 2],
            at: 0,
            input: std::array::from_fn(|_| vec![0.0; PART * 2]),
            sum: std::array::from_fn(|_| vec![0.0; BINS * 2]),
            out: std::array::from_fn(|_| vec![0.0; PART]),
            t: vec![0.0; PART * 2],
            tail: vec![1.0; n],
            decay: 100.0,
            ir,
        }
    }
    fn reset(&mut self) {
        self.past.fill(0.0);
        self.input.iter_mut().chain(&mut self.sum).chain(&mut self.out).for_each(|v| v.fill(0.0));
        self.at = 0;
    }
    /// 100 = as it was recorded; less: it dies away in that share of its time.
    fn set_decay(&mut self, d: f32) {
        if d != self.decay {
            self.decay = d;
            let n = self.tail.len() as f32;
            let k = 100.0 / d.clamp(1.0, 100.0) - 1.0;
            // sixty decibels more at the end of what is left
            self.tail.iter_mut().enumerate().for_each(|(i, g)| *g = 10f32.powf(-3.0 * k * i as f32 / n));
        }
    }
    /// Adds partitions [a, b) of the response, with the spectra of the input that lie `k - ago` blocks back, to `sum`.
    fn add(&mut self, a: usize, b: usize, ago: usize) {
        let n = self.ir.parts;
        for k in a..b.min(n) {
            let place = (self.at + n - (k - ago)) % n;
            let g = self.tail[k];
            for (r, (from, to)) in self.ir.routes.iter().enumerate() {
                let h = &self.ir.spectra[(r * n + k) * BINS * 2..][..BINS * 2];
                let x = &self.past[(place * CH + from) * BINS * 2..][..BINS * 2];
                let (hr, hi) = h.split_at(BINS);
                let (xr, xi) = x.split_at(BINS);
                let (sr, si) = self.sum[*to].split_at_mut(BINS);
                for i in 0..BINS {
                    sr[i] += (hr[i] * xr[i] - hi[i] * xi[i]) * g;
                    si[i] += (hr[i] * xi[i] + hi[i] * xr[i]) * g;
                }
            }
        }
    }
    /// A quantum goes in at `pos`, one comes out.
    fn step(&mut self, b: &Block, pos: usize, w: &mut Block) {
        let q = pos / Q;
        for c in 0..CH {
            w.ch[c].copy_from_slice(&self.out[c][pos..pos + Q]);
            self.input[c][PART + pos..PART + pos + Q].copy_from_slice(&b.ch[c]);
        }
        // the past of the block that is coming in: partitions from 1 on; `at` is the newest spectrum, one block back
        let n = self.ir.parts.max(1) - 1;
        self.add(1 + n * q / STEPS, 1 + n * (q + 1) / STEPS, 1);
        if q + 1 < STEPS {
            return;
        }
        // the block is whole
        self.at = (self.at + 1) % self.ir.parts;
        for c in 0..CH {
            let x = &mut self.past[(self.at * CH + c) * BINS * 2..][..BINS * 2];
            let (re, im) = x.split_at_mut(BINS);
            self.fft.forward(&self.input[c], re, im);
            self.input[c].copy_within(PART.., 0);
        }
        self.add(0, 1, 0);
        for c in 0..CH {
            let (re, im) = self.sum[c].split_at(BINS);
            self.fft.inverse(re, im, &mut self.t);
            self.out[c].copy_from_slice(&self.t[PART..]);
            self.sum[c].fill(0.0);
        }
    }
}
pub(super) struct ConvolutionFx {
    slot: Arc<Slot>,
    work: Option<Box<Work>>,
    /// Made in the background when the response was not there at once.
    made: Option<Arc<Mutex<Option<Box<Work>>>>>,
    fault: String,
    pos: usize,
    dry: Vec<Block>,
    dpos: usize,
    pre: [DelayLine; CH],
    low: Biquad,
    high: Biquad,
    cuts: [f32; 2],
    level: Smooth,
    mix_dry: Smooth,
    mix_wet: Smooth,
    p: [Par; 7],
    rate: f64,
}
impl ConvolutionFx {
    pub fn create(rate: f64, s: &'static ParamSchema, set: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let path = set.text("ir").to_string();
        let slot = ir::get(&path, rate as u32);
        let mut f = ConvolutionFx {
            work: None,
            made: None,
            fault: String::new(),
            pos: 0,
            dry: vec![Block::ZERO; PART / Q],
            dpos: 0,
            pre: std::array::from_fn(|_| DelayLine::new((rate * 0.51) as usize + Q)),
            low: Biquad::default(),
            high: Biquad::default(),
            cuts: [0.0; 2],
            level: Smooth::new(rate, 0.03),
            mix_dry: Smooth::new(rate, 0.03),
            mix_wet: Smooth::new(rate, 0.03),
            p: [p("predelay", 0.0), p("length", 100.0), p("low_cut", 20.0), p("high_cut", 20000.0), p("width", 100.0), p("normalize", 1.0), p("mix", 30.0)],
            rate,
            slot,
        };
        match f.slot.get() {
            Some(Ok(r)) => f.work = Some(Box::new(Work::new(r.clone()))),
            Some(Err(e)) => f.fault = e.clone(),
            None if path.is_empty() => {}
            None => {
                let (slot, made) = (f.slot.clone(), Arc::new(Mutex::new(None)));
                f.made = Some(made.clone());
                pn_base::sys::spawn("pounce.ir", pn_base::sys::Qos::UserInitiated, move || {
                    slot.wait();
                    if let Some(Ok(r)) = slot.get() {
                        *made.lock() = Some(Box::new(Work::new(r.clone())))
                    }
                });
            }
        }
        Box::new(f)
    }
}
impl Fx for ConvolutionFx {
    fn latency(&self) -> usize {
        PART
    }
    fn settle(&self, p: &LiveSet) -> usize {
        let frames = self.work.as_ref().map_or(0, |w| w.ir.frames);
        PART + frames + (self.p[0].get(p) as f64 * 1e-3 * self.rate) as usize
    }
    fn reset(&mut self, _: &FxCtx) {
        if let Some(w) = &mut self.work {
            w.reset()
        }
        (self.pos, self.dpos) = (0, 0);
        self.dry.fill(Block::ZERO);
        self.pre.iter_mut().for_each(DelayLine::clear);
        self.low.reset();
        self.high.reset();
        self.level.reset();
        self.mix_dry.reset();
        self.mix_wet.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        // it has come: taken without waiting, at the beginning of a block
        if self.pos == 0 && self.work.is_none() {
            if let Some(w) = self.made.as_ref().and_then(|m| m.try_lock().and_then(|mut m| m.take())) {
                self.work = Some(w);
                self.made = None;
            }
            if let (true, Some(Err(e))) = (self.fault.is_empty(), self.slot.get()) {
                self.fault.clone_from(e)
            }
        }
        let [predelay, length, low, high, width, normalize, mix] = &self.p;
        let dry = std::mem::replace(&mut self.dry[self.dpos], *b);
        self.dpos = (self.dpos + 1) % self.dry.len();
        let mut w = Block::ZERO;
        if let Some(x) = &mut self.work {
            x.set_decay(length.get(c.p));
            x.step(b, self.pos, &mut w);
            self.pos = (self.pos + Q) % PART;
            let (g0, g1) = self.level.step(if normalize.on(c.p) { x.ir.level } else { 1.0 });
            w.ramp(g0, g1);
        }
        let late = (predelay.get(c.p) * 1e-3 * c.rate as f32).round() as usize;
        let cuts = [low.get(c.p), high.get(c.p)];
        if cuts != self.cuts {
            self.cuts = cuts;
            self.low.c = highpass1(c.rate, cuts[0] as f64);
            self.high.c = lowpass(c.rate, (cuts[1] as f64).min(0.49 * c.rate), std::f64::consts::FRAC_1_SQRT_2);
        }
        // at the ends of their ranges they are not there
        let (lo, hi) = (cuts[0] > 20.5, cuts[1] < 19_500.0);
        let wide = (width.frac(c.p)).clamp(0.0, 2.0);
        for i in 0..Q {
            let mut y = [w.ch[0][i] as f64, w.ch[1][i] as f64];
            if lo {
                y = self.low.tick(y)
            }
            if hi {
                y = self.high.tick(y)
            }
            for k in 0..CH {
                self.pre[k].push(y[k] as f32);
                y[k] = self.pre[k].get(late) as f64;
            }
            let (m, s) = ((y[0] + y[1]) * 0.5, (y[0] - y[1]) * 0.5 * wide as f64);
            (w.ch[0][i], w.ch[1][i]) = ((m + s) as f32, (m - s) as f32);
        }
        self.low.settle();
        self.high.settle();
        *b = dry;
        let m = mix.frac(c.p).clamp(0.0, 1.0);
        let (a, z) = self.mix_dry.step((2.0 * (1.0 - m)).min(1.0));
        b.ramp(a, z);
        let (a, z) = self.mix_wet.step((2.0 * m).min(1.0));
        w.ramp(a, z);
        b.add(&w);
    }
    fn fault(&self) -> Option<&str> {
        (!self.fault.is_empty()).then_some(&self.fault)
    }
}
