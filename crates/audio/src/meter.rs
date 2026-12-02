//! Level meters: sample peak, true peak, RMS, stereo correlation and gain-reduction read-outs.
use crate::dsp::truepeak::TruePeakMeter;
use crate::dsp::{Block, CH, Q};
use crate::loudness::{Loudness, LoudnessStats};
use pn_base::Id;

/// One bus for one render call. Levels are linear amplitudes, reductions are dB >= 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct BusMeter {
    /// Sample peak since the previous frame.
    pub peak: [f32; CH],
    /// RMS over 300 ms.
    pub rms: [f32; CH],
    pub gate: f32,
    pub comp: f32,
    pub limit: f32,
    pub duck: f32,
}
/// Levels of a main output of more than two channels, in their order; `channels` is 0 where there are no more.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct BedMeter {
    pub channels: u8,
    pub peak: [f32; crate::bed::CHANNELS],
    pub rms: [f32; crate::bed::CHANNELS],
    pub true_peak: [f32; crate::bed::CHANNELS],
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct TrackMeter {
    pub track: Id,
    pub bus: BusMeter,
}
/// Result of a render call. `tracks` is index-aligned with `Sequence::audio`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct MeterFrame {
    /// Sequence sample just after the measured range.
    pub end: i64,
    pub master: BusMeter,
    pub true_peak: [f32; CH],
    /// -1..1; 0 in silence.
    pub correlation: f32,
    /// Of all channels of the main output, as BS.1770 weighs them.
    pub loudness: LoudnessStats,
    /// Channel by channel, where the main output has more than two (`master` and `correlation` are those of the stereo that is made of them).
    pub bed: BedMeter,
    pub tracks: Vec<TrackMeter>,
    /// Index-aligned with `Sequence::buses`.
    pub buses: Vec<TrackMeter>,
}

/// 300 ms RMS and running peak of one bus.
#[derive(Clone, Default)]
pub(crate) struct Levels {
    k: f64,
    ms: [f64; CH],
    peak: [f32; CH],
}
impl Levels {
    pub fn new(rate: f64) -> Self {
        Levels { k: crate::dsp::math::one_pole(0.3, rate / Q as f64), ..Default::default() }
    }
    pub fn reset(&mut self) {
        self.ms = [0.0; CH];
        self.peak = [0.0; CH];
    }
    pub fn push(&mut self, b: &Block) {
        let (p, e) = (b.peak(), b.energy());
        for c in 0..CH {
            self.peak[c] = self.peak[c].max(p[c]);
            self.ms[c] += (e[c] / Q as f64 - self.ms[c]) * self.k;
            if self.ms[c] < 1e-20 {
                self.ms[c] = 0.0;
            }
        }
    }
    pub fn rest(&mut self) {
        for c in 0..CH {
            self.ms[c] -= self.ms[c] * self.k;
            if self.ms[c] < 1e-20 {
                self.ms[c] = 0.0;
            }
        }
    }
    /// Peak resets, RMS keeps running.
    pub fn take(&mut self) -> ([f32; CH], [f32; CH]) {
        (std::mem::take(&mut self.peak), self.ms.map(|m| m.sqrt() as f32))
    }
}
/// Everything measured on the program bus.
pub(crate) struct MasterMeters {
    pub levels: Levels,
    tp: TruePeakMeter,
    k: f64,
    lr: f64,
    ll: f64,
    rr: f64,
    pub loud: Loudness,
    /// The pairs of a bed behind the first one, whose levels are in `first`.
    first: Levels,
    more: Vec<(Levels, TruePeakMeter)>,
    /// The main output is mono.
    one: bool,
}
impl MasterMeters {
    /// For a main output of that many channels: what was measured of another one is forgotten.
    pub fn set_channels(&mut self, channels: usize, rate: f64) {
        let pairs = channels.div_ceil(2);
        if (pairs, channels == 1) == (self.more.len() + 1, self.one) {
            return;
        }
        self.one = channels == 1;
        self.first = Levels::new(rate);
        self.more = (1..pairs).map(|_| (Levels::new(rate), TruePeakMeter::default())).collect();
        self.loud = match channels {
            // one channel is one loudspeaker, although both sides have it
            1 => Loudness::mono(rate),
            2 => Loudness::stereo(rate),
            _ => Loudness::new(rate, &crate::loudness::weights(2 * pairs)),
        };
        self.reset();
    }
    pub fn new(rate: f64) -> Self {
        MasterMeters {
            levels: Levels::new(rate),
            tp: TruePeakMeter::default(),
            k: crate::dsp::math::one_pole(0.3, rate / Q as f64),
            lr: 0.0,
            ll: 0.0,
            rr: 0.0,
            loud: Loudness::stereo(rate),
            first: Levels::new(rate),
            more: vec![],
            one: false,
        }
    }
    pub fn reset(&mut self) {
        self.first.reset();
        self.more.iter_mut().for_each(|m| {
            m.0.reset();
            m.1.reset();
        });
        self.levels.reset();
        self.tp.reset();
        self.lr = 0.0;
        self.ll = 0.0;
        self.rr = 0.0;
        self.loud.reset();
    }
    /// The stereo, and the whole where that is more. (While a main output changes its format the whole may be of the old one.)
    pub fn push(&mut self, b: &Block, bed: &[Block]) {
        self.levels.push(b);
        match bed {
            [] => self.tp.process(&b.ch),
            [one, more @ ..] => {
                self.first.push(one);
                self.tp.process(&one.ch);
                for ((l, t), b) in self.more.iter_mut().zip(more) {
                    l.push(b);
                    t.process(&b.ch);
                }
            }
        }
        let (mut lr, mut ll, mut rr) = (0.0f32, 0.0f32, 0.0f32);
        for (l, r) in b.ch[0].iter().zip(&b.ch[1]) {
            lr += l * r;
            ll += l * l;
            rr += r * r;
        }
        self.lr += (lr as f64 - self.lr) * self.k;
        self.ll += (ll as f64 - self.ll) * self.k;
        self.rr += (rr as f64 - self.rr) * self.k;
        match (self.more.len(), bed) {
            (0, _) => self.loud.push_block(b),
            (n, bed) => {
                const Z: &[f32; Q] = &[0.0; Q];
                let c: [&[f32]; crate::bed::CHANNELS] = std::array::from_fn(|k| bed.get(k / 2).map_or(Z, |b| &b.ch[k % 2]) as &[f32]);
                self.loud.push(&c[..2 * (n + 1)]);
            }
        }
    }
    pub fn correlation(&self) -> f32 {
        let d = (self.ll * self.rr).sqrt();
        if d < 1e-12 { 0.0 } else { (self.lr / d).clamp(-1.0, 1.0) as f32 }
    }
    pub fn fill(&mut self, f: &mut MeterFrame) {
        (f.master.peak, f.master.rms) = self.levels.take();
        f.true_peak = self.tp.take();
        f.bed = BedMeter::default();
        if !self.more.is_empty() {
            f.bed.channels = (2 * (self.more.len() + 1)) as u8;
            let one = f.true_peak;
            let mut put = |k: usize, (p, r): ([f32; CH], [f32; CH]), t: [f32; CH]| {
                for c in 0..CH {
                    (f.bed.peak[2 * k + c], f.bed.rms[2 * k + c], f.bed.true_peak[2 * k + c]) = (p[c], r[c], t[c]);
                    f.true_peak[c] = f.true_peak[c].max(t[c]);
                }
            };
            put(0, self.first.take(), one);
            for (k, (l, t)) in self.more.iter_mut().enumerate() {
                put(k + 1, l.take(), t.take());
            }
        }
        f.correlation = self.correlation();
        f.loudness = self.loud.stats();
    }
}
/// Phase correlation of a whole interleaved stereo signal.
pub fn correlation(x: &[f32]) -> f32 {
    let (mut lr, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
    for f in x.as_chunks::<2>().0 {
        lr += f[0] as f64 * f[1] as f64;
        ll += f[0] as f64 * f[0] as f64;
        rr += f[1] as f64 * f[1] as f64;
    }
    let d = (ll * rr).sqrt();
    if d < 1e-12 { 0.0 } else { (lr / d) as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_bed_is_measured_channel_by_channel() {
        let mut m = MasterMeters::new(48000.0);
        m.set_channels(6, 48000.0);
        let mut f = MeterFrame::default();
        // a tone of 0.5 in the centre, 0.25 on Rs, 0.8 in the LFE
        for k in 0..3000 {
            let mut bed = [Block::ZERO; 3];
            for i in 0..Q {
                let s = ((k * Q + i) as f32 * std::f32::consts::TAU * 1000.0 / 48000.0).sin();
                (bed[1].ch[0][i], bed[1].ch[1][i], bed[2].ch[1][i]) = (0.5 * s, 0.8 * s, 0.25 * s);
            }
            m.push(&crate::bed::lo_ro(&bed), &bed);
        }
        m.fill(&mut f);
        let near = |a: f32, b: f32| (a - b).abs() < 2e-3;
        assert!(f.bed.channels == 6 && near(f.bed.peak[2], 0.5) && near(f.bed.peak[3], 0.8) && near(f.bed.peak[5], 0.25) && f.bed.peak[0] == 0.0 && f.bed.peak[4] == 0.0);
        assert!(near(f.bed.rms[2], 0.5 / 2f32.sqrt()) && near(f.bed.true_peak[3], 0.8) && near(f.true_peak[0], 0.5) && near(f.true_peak[1], 0.8));
        // the LFE does not count, the surround by 1.41
        let p = |a: f64| a * a / 2.0;
        let one = { let mut l = Loudness::stereo(48000.0); let x: Vec<f32> = (0..48000 * 4).flat_map(|i| [(i as f32 * std::f32::consts::TAU * 1000.0 / 48000.0).sin() * 0.5, 0.0]).collect(); l.push_interleaved(&x); l.stats().momentary };
        let want = one as f64 + 10.0 * ((p(0.5) + 1.41 * p(0.25)) / p(0.5)).log10();
        assert!((f.loudness.momentary as f64 - want).abs() < 0.02, "{} and {want}", f.loudness.momentary);
        m.set_channels(2, 48000.0);
        m.push(&Block::ZERO, &[]);
        m.fill(&mut f);
        assert_eq!(f.bed, BedMeter::default());
    }
    #[test]
    fn levels_and_correlation() {
        let mut m = MasterMeters::new(48000.0);
        let mut f = MeterFrame::default();
        for k in 0..2000 {
            let mut b = Block::ZERO;
            for i in 0..Q {
                let s = ((k * Q + i) as f32 * 0.1309).sin() * 0.5;
                b.ch[0][i] = s;
                b.ch[1][i] = -s;
            }
            m.push(&b, &[]);
        }
        m.fill(&mut f);
        assert!((f.master.peak[0] - 0.5).abs() < 1e-3);
        assert!((f.master.rms[0] - 0.5 / 2f32.sqrt()).abs() < 1e-3);
        assert!((f.true_peak[0] - 0.5).abs() < 1e-3);
        assert!((f.correlation + 1.0).abs() < 1e-3);
        m.fill(&mut f);
        assert_eq!(f.master.peak, [0.0, 0.0]);
        assert!((correlation(&[1.0, 1.0, -0.5, -0.5]) - 1.0).abs() < 1e-6);
    }
}
