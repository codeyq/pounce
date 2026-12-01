//! EQ, compressor, gate, limiter, filter and stereo utility as insert effects.
use super::{Fx, FxCtx, Par};
use crate::dsp::biquad::{Biquad, rbj};
use crate::dsp::delay::{DelayLine, Smooth};
use crate::dsp::dynamics::{CompParams, Compressor, Gate, GateParams, linked};
use crate::dsp::eq::{Band, BandKind, Eq};
use crate::dsp::limiter::Limiter;
use crate::dsp::math::{lin, one_pole};
use crate::dsp::{Block, CH, Q};
use crate::live::LiveSet;
use crate::strip::{apply_matrix, pan_gains};
use pn_model::{ParamSchema, ParamSet};

/// Gain of an output stage in dB, smoothed.
pub(super) fn output(s: &mut Smooth, b: &mut Block, db: f32) {
    let (a, z) = s.step(lin(db));
    b.ramp(a, z);
}
/// Replaces the processed block by a dry/wet crossfade (0 = dry, 1 = wet).
pub(super) fn blend(s: &mut Smooth, dry: &Block, b: &mut Block, mix: f32) {
    let (a, z) = s.step(mix.clamp(0.0, 1.0));
    if a == 1.0 && z == 1.0 {
        return;
    }
    let mut o = *dry;
    o.crossfade(b, a, z);
    *b = o;
}

// ------------------------------------------------------------------ eq
pub(super) struct EqFx {
    eq: Eq<6>,
    par: [[Par; 4]; 6],
    out: Par,
    gain: Smooth,
}
impl EqFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let par = std::array::from_fn(|i| {
            let p = |w: &str, d: f32| Par::new(s, &format!("eq{}_{w}", i + 1), d);
            [p("type", 0.0), p("freq", 1000.0), p("gain", 0.0), p("q", 0.71)]
        });
        Box::new(EqFx { eq: Eq::new(rate), par, out: Par::new(s, "output", 0.0), gain: Smooth::new(rate, 0.02) })
    }
    fn bands(&self, p: &LiveSet) -> [Band; 6] {
        std::array::from_fn(|i| {
            let [t, f, g, q] = &self.par[i];
            Band { kind: BandKind::from_name(t.choice(p)), freq: f.get(p), gain: g.get(p), q: q.get(p) }
        })
    }
}
impl Fx for EqFx {
    fn settle(&self, _: &LiveSet) -> usize {
        4096
    }
    fn reset(&mut self, c: &FxCtx) {
        let b = self.bands(c.p);
        self.eq.reset(&b, true);
        self.gain.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let bands = self.bands(c.p);
        self.eq.process(&bands, true, b);
        output(&mut self.gain, b, self.out.get(c.p));
    }
}

// ------------------------------------------------------------------ compressor
pub(super) struct CompFx {
    comp: Compressor,
    ms: f32,
    gr: f32,
    wet: Smooth,
    p: [Par; 9],
}
impl CompFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(CompFx {
            comp: Compressor::new(rate),
            ms: 0.0,
            gr: 0.0,
            wet: Smooth::new(rate, 0.02),
            p: [
                p("threshold", -18.0),
                p("ratio", 3.0),
                p("knee", 6.0),
                p("attack", 8.0),
                p("release", 120.0),
                p("makeup", 0.0),
                p("mix", 100.0),
                p("auto_makeup", 0.0),
                p("detector", 1.0),
            ],
        })
    }
    fn params(&self, p: &LiveSet) -> CompParams {
        let [t, r, k, a, rel, m, mix, auto, _] = &self.p;
        let mut c = CompParams {
            threshold: t.get(p),
            ratio: r.get(p),
            knee: k.get(p),
            attack: a.get(p),
            release: rel.get(p),
            makeup: m.get(p),
            mix: mix.frac(p),
        };
        if auto.on(p) {
            // half of what a full-scale signal would lose: the customary static compensation
            c.makeup += 0.5 * c.reduction(0.0);
        }
        c
    }
}
impl Fx for CompFx {
    fn settle(&self, p: &LiveSet) -> usize {
        (0.048 * 4.5 * self.p[4].get(p)) as usize + 2400
    }
    fn reset(&mut self, _: &FxCtx) {
        self.comp.reset(true);
        self.ms = 0.0;
        self.gr = 0.0;
        self.wet.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let mut key = linked(b);
        if self.p[8].choice(c.p) == "rms" {
            // AES17 convention: a sine reads the same in both detectors
            let k = one_pole(0.008, c.rate) as f32;
            for x in key.iter_mut() {
                self.ms += (*x * *x - self.ms) * k;
                *x = (2.0 * self.ms).sqrt();
            }
            crate::dsp::math::flush32(&mut self.ms);
        }
        let p = self.params(c.p);
        self.gr = self.comp.process(b, &key, &p, true);
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}

// ------------------------------------------------------------------ gate
pub(super) struct GateFx {
    gate: Gate,
    gr: f32,
    p: [Par; 6],
}
impl GateFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(GateFx {
            gate: Gate::new(rate),
            gr: 0.0,
            p: [p("threshold", -45.0), p("range", 24.0), p("attack", 2.0), p("hold", 40.0), p("release", 150.0), p("hysteresis", 4.0)],
        })
    }
    fn params(&self, p: &LiveSet) -> GateParams {
        let [t, r, a, h, rel, hy] = &self.p;
        GateParams { threshold: t.get(p), range: r.get(p), attack: a.get(p), hold: h.get(p), release: rel.get(p), hysteresis: hy.get(p) }
    }
}
impl Fx for GateFx {
    fn settle(&self, p: &LiveSet) -> usize {
        (0.048 * (self.p[3].get(p) + 2.0 * self.p[4].get(p))) as usize
    }
    fn reset(&mut self, c: &FxCtx) {
        let p = self.params(c.p);
        self.gate.reset(&p, true);
        self.gr = p.range;
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let key = linked(b);
        let p = self.params(c.p);
        self.gr = self.gate.process(b, &key, &p, true);
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}

// ------------------------------------------------------------------ limiter
pub(super) struct LimiterFx {
    lim: Limiter,
    gain: Smooth,
    gr: f32,
    p: [Par; 5],
}
impl LimiterFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(LimiterFx {
            lim: Limiter::with_lookahead(rate, 20.0),
            gain: Smooth::new(rate, 0.02),
            gr: 0.0,
            p: [p("ceiling", -1.0), p("release", 60.0), p("gain", 0.0), p("lookahead", 3.0), p("true_peak", 1.0)],
        })
    }
}
impl Fx for LimiterFx {
    fn latency(&self) -> usize {
        self.lim.latency()
    }
    fn settle(&self, p: &LiveSet) -> usize {
        self.lim.latency() + (0.048 * 6.0 * self.p[1].get(p)) as usize
    }
    fn reset(&mut self, c: &FxCtx) {
        self.lim.configure(self.p[3].get(c.p), self.p[4].on(c.p));
        self.lim.reset();
        self.gain.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let [ceil, rel, gain, look, tp] = &self.p;
        output(&mut self.gain, b, gain.get(c.p));
        self.lim.configure(look.get(c.p), tp.on(c.p));
        self.gr = self.lim.process(b, ceil.get(c.p), rel.get(c.p), true);
    }
    fn reduction(&self) -> f32 {
        self.gr
    }
}

// ------------------------------------------------------------------ filter
pub(super) struct FilterFx {
    eq: Eq<4>,
    wet: Smooth,
    p: [Par; 5],
}
impl FilterFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        Box::new(FilterFx {
            eq: Eq::new(rate),
            wet: Smooth::new(rate, 0.01),
            p: [p("type", 1.0), p("freq", 80.0), p("q", 0.71), p("slope", 1.0), p("mix", 100.0)],
        })
    }
    fn bands(&self, p: &LiveSet) -> [Band; 4] {
        let [t, f, q, slope, _] = &self.p;
        let kind = BandKind::from_name(t.choice(p));
        let q = q.get(p).clamp(0.1, 30.0);
        let band = |gain: f32, q: f32| Band { kind, freq: f.get(p), gain, q };
        let off = Band::default();
        let n = match slope.choice(p) {
            "12" => 1,
            "48" => 4,
            _ => 2,
        };
        match kind {
            // the strip's cut bands take their slope from the gain field
            BandKind::LowCut | BandKind::HighCut => match n {
                1 => [band(12.0, q), off, off, off],
                2 => [band(24.0, q), off, off, off],
                _ => {
                    // eighth-order Butterworth; Q shapes the sharpest section
                    let k = q / std::f32::consts::FRAC_1_SQRT_2;
                    [band(12.0, 0.509_795_6), band(12.0, 0.601_344_9), band(12.0, 0.899_976_2), band(12.0, 2.562_915_4 * k)]
                }
            },
            _ => std::array::from_fn(|i| if i < n { band(0.0, q) } else { off }),
        }
    }
}
impl Fx for FilterFx {
    fn settle(&self, _: &LiveSet) -> usize {
        4096
    }
    fn reset(&mut self, c: &FxCtx) {
        let b = self.bands(c.p);
        self.eq.reset(&b, true);
        self.wet.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let bands = self.bands(c.p);
        let dry = *b;
        self.eq.process(&bands, true, b);
        blend(&mut self.wet, &dry, b, self.p[4].frac(c.p));
    }
}

// ------------------------------------------------------------------ stereo tool
pub(super) struct StereoFx {
    m: Option<[f32; 4]>,
    hp: [Biquad; 2],
    hz: f32,
    bass: Smooth,
    line: [DelayLine; CH],
    dly: Smooth,
    p: [Par; 7],
}
impl StereoFx {
    pub fn create(rate: f64, s: &'static ParamSchema, _: &ParamSet) -> Box<dyn Fx> {
        let p = |id: &str, d: f32| Par::new(s, id, d);
        let max = (0.051 * rate) as usize;
        Box::new(StereoFx {
            m: None,
            hp: [Biquad::default(); 2],
            hz: 0.0,
            bass: Smooth::new(rate, 0.02),
            line: [DelayLine::new(max), DelayLine::new(max)],
            dly: Smooth::new(rate, 0.05),
            p: [
                p("mode", 0.0),
                p("width", 100.0),
                p("balance", 0.0),
                p("bass_mono", 0.0),
                p("invert_l", 0.0),
                p("invert_r", 0.0),
                p("delay", 0.0),
            ],
        })
    }
    fn matrix(&self, p: &LiveSet) -> [f32; 4] {
        let [mode, width, bal, _, il, ir, _] = &self.p;
        // rows: left out, right out
        let m = match mode.choice(p) {
            "swap" => [0.0, 1.0, 1.0, 0.0],
            "mono" | "mid" => [0.5, 0.5, 0.5, 0.5],
            "left" => [1.0, 0.0, 1.0, 0.0],
            "right" => [0.0, 1.0, 0.0, 1.0],
            "side" => [0.5, -0.5, 0.5, -0.5],
            _ => [1.0, 0.0, 0.0, 1.0],
        };
        let w = width.frac(p).clamp(0.0, 4.0);
        let (a, b) = (0.5 * (1.0 + w), 0.5 * (1.0 - w));
        let m = [a * m[0] + b * m[2], a * m[1] + b * m[3], b * m[0] + a * m[2], b * m[1] + a * m[3]];
        let [gl, gr] = pan_gains(bal.get(p));
        let (gl, gr) = (if il.on(p) { -gl } else { gl }, if ir.on(p) { -gr } else { gr });
        [m[0] * gl, m[1] * gl, m[2] * gr, m[3] * gr]
    }
}
impl Fx for StereoFx {
    fn settle(&self, _: &LiveSet) -> usize {
        4800
    }
    fn reset(&mut self, _: &FxCtx) {
        self.m = None;
        self.hp.iter_mut().for_each(Biquad::reset);
        self.bass.reset();
        self.line.iter_mut().for_each(DelayLine::clear);
        self.dly.reset();
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        let hz = self.p[3].get(c.p);
        let (w0, w1) = self.bass.step((hz >= 10.0) as u8 as f32);
        if w0 > 0.0 || w1 > 0.0 {
            if hz >= 10.0 && hz != self.hz {
                self.hz = hz;
                self.hp.iter_mut().for_each(|f| f.c = rbj::highpass(c.rate, hz as f64, 0.707));
            }
            // the side signal loses its bass (Linkwitz-Riley 24 dB/oct)
            let mut s = Block::ZERO;
            for i in 0..Q {
                s.ch[0][i] = 0.5 * (b.ch[0][i] - b.ch[1][i]);
            }
            let full = s;
            for f in &mut self.hp {
                f.process(&mut s);
            }
            let d = (w1 - w0) / Q as f32;
            for i in 0..Q {
                let k = (full.ch[0][i] - s.ch[0][i]) * (w0 + d * i as f32);
                b.ch[0][i] -= k;
                b.ch[1][i] += k;
            }
        }
        // switches fade through the matrix over about 10 ms
        let to = self.matrix(c.p);
        let from = self.m.unwrap_or(to);
        let next: [f32; 4] = std::array::from_fn(|i| from[i] + (to[i] - from[i]).clamp(-0.25, 0.25));
        apply_matrix(b, &from, &next);
        self.m = Some(next);
        // right channel later (negative: left channel later), gliding
        let (d0, d1) = self.dly.step(self.p[6].get(c.p) * 1e-3 * c.rate as f32);
        for i in 0..Q {
            let d = d0 + (d1 - d0) * i as f32 / Q as f32;
            for ch in 0..CH {
                self.line[ch].push(b.ch[ch][i]);
                let t = if ch == 1 { d.max(0.0) } else { (-d).max(0.0) };
                if t >= 1.0 {
                    b.ch[ch][i] = self.line[ch].read(t);
                } else if t > 0.0 {
                    // below one sample: linear, the cubic needs a newer neighbour
                    b.ch[ch][i] += (self.line[ch].get(1) - b.ch[ch][i]) * t;
                }
            }
        }
    }
}
