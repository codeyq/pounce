//! Pitch shift as an insert effect: the clip stretcher's phase vocoder on a running stream, followed by resampling. Latency is compensated by
//! the engine like every other effect's.
use super::basic::blend;
use super::{Fx, FxCtx, Par};
use crate::dsp::delay::Smooth;
use crate::dsp::{Block, Q, resample};
use crate::live::LiveSet;
use crate::source::Window;
use crate::stretch::Vocoder;
use pn_model::{ParamSchema, ParamSet};

/// What the resampling reads around a place, and how far a frame may be off it while the pitch moves.
const MARGIN: usize = 64;
/// Remembered frame centres (a power of two).
const MEMORY: usize = 64;
pub(super) struct PitchFx {
    voc: Vocoder,
    src: Window,
    y: Window,
    /// Source centre of frame k is `centre[k % MEMORY]`.
    centre: [f64; MEMORY],
    next_y: i64,
    latency: usize,
    dry: Vec<Block>,
    pos: usize,
    wet: Smooth,
    /// semitones, cents, formant, mix
    p: [Par; 4],
    cold: bool,
}
impl PitchFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let voc = Vocoder::new(rate as u32).with_formants(rate as u32);
        // two octaves down, the frame that the newest sample needs lies four times half a window ahead of it, and is read to half a window behind that
        let latency = (4 * (voc.w / 2 + 2 * MARGIN) + voc.reach() as usize).next_multiple_of(Q);
        Box::new(PitchFx {
            src: Window::new(4 * (latency + 2 * voc.w)),
            y: Window::new(16384),
            centre: [0.0; MEMORY],
            next_y: 0,
            dry: vec![Block::ZERO; latency / Q],
            latency,
            pos: 0,
            wet: Smooth::new(rate, 0.02),
            p: [p("semitones", 0.0), p("cents", 0.0), p("formant", 1.0), p("mix", 100.0)],
            voc,
            cold: true,
        })
    }
    fn ratio(&self, p: &LiveSet) -> f64 {
        2f64.powf(((self.p[0].get(p) as f64 + self.p[1].get(p) as f64 / 100.0) / 12.0).clamp(-2.0, 2.0))
    }
    fn slot(k: i64) -> usize {
        k.rem_euclid(MEMORY as i64) as usize
    }
    /// Stretched position that plays source position n (frame grid interpolation, so pitch moves never drift in time).
    fn y_of(&self, n: f64, newest: i64) -> f64 {
        let hs = self.voc.hs as f64;
        let mut k = newest - 1;
        while k > newest - MEMORY as i64 + 2 && self.centre[Self::slot(k)] > n {
            k -= 1;
        }
        let (a, b) = (self.centre[Self::slot(k)], self.centre[Self::slot(k + 1)]);
        (k as f64 + (n - a) / (b - a).max(1e-6)) * hs
    }
}
impl Fx for PitchFx {
    fn latency(&self) -> usize {
        self.latency
    }
    fn settle(&self, _: &LiveSet) -> usize {
        2 * self.latency
    }
    fn reset(&mut self, _: &FxCtx) {
        self.cold = true;
        self.src.clear();
        self.y.clear();
        self.dry.fill(Block::ZERO);
        self.pos = 0;
        self.wet.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let dry = std::mem::replace(&mut self.dry[self.pos], *b);
        self.pos = (self.pos + 1) % self.dry.len();
        let r = self.ratio(c.p);
        self.voc.formant = if self.p[2].on(c.p) && (r - 1.0).abs() > 1e-3 { Some(r as f32) } else { None };
        let n = c.sample;
        // newest input frame + 1
        let end = n + self.latency as i64 + Q as i64;
        let hs = self.voc.hs as f64;
        let reach = self.voc.reach();
        if self.cold {
            self.cold = false;
            let k = ((n as f64 * r / hs).floor() as i64) - 6;
            self.voc.restart(k);
            self.next_y = (k + 3) * self.voc.hs;
            self.voc.from = self.next_y;
            for i in 0..MEMORY as i64 {
                let j = k + 1 - MEMORY as i64 + i;
                self.centre[Self::slot(j)] = j as f64 * hs / r;
            }
            self.centre[Self::slot(k)] = k as f64 * hs / r;
            self.centre[Self::slot(k + 1)] = (k + 1) as f64 * hs / r;
        }
        let inp = *b;
        let lo = (self.centre[Self::slot(self.voc.k)].floor() as i64 - reach - 64).min(end - 2 * reach - 64);
        self.src.ensure(lo, end, |s, l, rr| {
            for i in 0..l.len() {
                let at = s + i as i64 - (end - Q as i64);
                let hit = (0..Q as i64).contains(&at);
                l[i] = if hit { inp.ch[0][at as usize] } else { 0.0 };
                rr[i] = if hit { inp.ch[1][at as usize] } else { 0.0 };
            }
        });
        // `centre` always knows the frame after the next one to render
        let newest = self.voc.k + 1;
        let (p0, p1) = (self.y_of(n as f64, newest), self.y_of((n + Q as i64) as f64, newest));
        let yr = resample::reach(r);
        let (a, z) = (p0.floor() as i64 - yr, p1.ceil() as i64 + yr + 1);
        let PitchFx { voc, src, y, centre, next_y, .. } = self;
        y.ensure(a.max(i64::MIN + 1), z, |s, l, rr| {
            // a restart of the window (first call) begins before the vocoder output: silence there
            let skip = (*next_y - s).clamp(0, l.len() as i64) as usize;
            l[..skip].fill(0.0);
            rr[..skip].fill(0.0);
            if s + skip as i64 > *next_y {
                // never read: drop what lies between
                let mut junk = ([0.0f32; 256], [0.0f32; 256]);
                while *next_y < s + skip as i64 {
                    let m = ((s + skip as i64 - *next_y) as usize).min(256);
                    step(voc, src, centre, hs, r, reach, end, *next_y + m as i64);
                    voc.take(*next_y, &mut junk.0[..m], &mut junk.1[..m]);
                    *next_y += m as i64;
                }
            }
            let mut at = skip;
            while at < l.len() {
                let m = (l.len() - at).min(1024);
                step(voc, src, centre, hs, r, reach, end, *next_y + m as i64);
                voc.take(*next_y, &mut l[at..at + m], &mut rr[at..at + m]);
                *next_y += m as i64;
                at += m;
            }
        });
        let d = (p1 - p0) / Q as f64;
        for i in 0..Q {
            let v = resample::sample(y.left(), y.right(), y.base(), p0 + d * i as f64, r);
            b.ch[0][i] = v[0];
            b.ch[1][i] = v[1];
        }
        blend(&mut self.wet, &dry, b, self.p[3].frac(c.p));
    }
}
/// Runs frames until the output before `until` is final.
fn step(voc: &mut Vocoder, src: &Window, centre: &mut [f64; MEMORY], hs: f64, r: f64, reach: i64, end: i64, until: i64) {
    let half = voc.w as i64 / 2;
    while voc.k * voc.hs - half < until {
        let k = voc.k;
        let c = (centre[PitchFx::slot(k)].round() as i64).min(end - reach).max(src.base() + reach);
        voc.frame(c, false, true, src);
        centre[PitchFx::slot(k + 2)] = centre[PitchFx::slot(k + 1)] + hs / r;
    }
}
