//! Level and loudness of a range, and the gain that brings it to a target.
use crate::dsp::math::db;
use crate::dsp::truepeak::TruePeakMeter;
use crate::dsp::{CH, Q};
use crate::loudness::{Loudness, LoudnessStats, SILENCE};
use crate::mixer::{Mixer, RenderOpts};
use crate::source::Assets;
use pn_base::{Result, bail, ensure};
use pn_media::AudioAsset;
use pn_model::{ChannelFormat, Project, Sequence};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct Measure {
    pub frames: i64,
    pub loudness: LoudnessStats,
    /// dBTP
    pub true_peak: f32,
    /// dBFS
    pub peak: f32,
    pub rms: f32,
    /// -1..1, 0 in silence.
    pub correlation: f32,
    /// Mean value per channel.
    pub dc: [f32; CH],
    /// Runs of three or more consecutive samples at or above full scale.
    pub clipped: u64,
}
/// Streaming measurement of interleaved stereo.
pub struct Measurer {
    loud: Loudness,
    tp: TruePeakMeter,
    block: [[f32; Q]; CH],
    fill: usize,
    n: i64,
    peak: f32,
    ee: [f64; CH],
    lr: f64,
    sum: [f64; CH],
    run: [u32; CH],
    clipped: u64,
}
impl Measurer {
    pub fn new(rate: u32) -> Measurer {
        Measurer::by(Loudness::stereo(rate as f64))
    }
    /// Of a programme of one channel, which is given on both sides: it is one loudspeaker, not two (BS.1770 adds up channels; two with the same are 3 LU more).
    pub fn mono(rate: u32) -> Measurer {
        Measurer::by(Loudness::mono(rate as f64))
    }
    /// For a main output.
    pub fn of(f: ChannelFormat, rate: u32) -> Measurer {
        if f == ChannelFormat::Mono { Measurer::mono(rate) } else { Measurer::new(rate) }
    }
    fn by(loud: Loudness) -> Measurer {
        Measurer {
            loud,
            tp: TruePeakMeter::default(),
            block: [[0.0; Q]; CH],
            fill: 0,
            n: 0,
            peak: 0.0,
            ee: [0.0; CH],
            lr: 0.0,
            sum: [0.0; CH],
            run: [0; CH],
            clipped: 0,
        }
    }
    pub fn push(&mut self, x: &[f32]) {
        for f in x.as_chunks::<CH>().0 {
            for c in 0..CH {
                let v = f[c];
                self.peak = self.peak.max(v.abs());
                self.ee[c] += v as f64 * v as f64;
                self.sum[c] += v as f64;
                if v.abs() >= 0.999_9 {
                    self.run[c] += 1;
                    self.clipped += (self.run[c] == 3) as u64;
                } else {
                    self.run[c] = 0;
                }
                self.block[c][self.fill] = v;
            }
            self.lr += f[0] as f64 * f[1] as f64;
            self.fill += 1;
            if self.fill == Q {
                self.fill = 0;
                self.tp.process(&self.block);
                self.loud.push(&[&self.block[0], &self.block[1]]);
            }
        }
        self.n += (x.len() / CH) as i64;
    }
    /// Running loudness (for progress displays).
    pub fn loudness(&mut self) -> LoudnessStats {
        self.loud.stats()
    }
    pub fn finish(mut self) -> Measure {
        let k = self.fill;
        if k > 0 {
            self.loud.push(&[&self.block[0][..k], &self.block[1][..k]]);
            self.block.iter_mut().for_each(|b| b[k..].fill(0.0));
            self.tp.process(&self.block);
        }
        // flush the interpolator
        self.tp.process(&[[0.0; Q]; CH]);
        let tp = self.tp.take().iter().fold(self.peak, |m, v| m.max(*v));
        let n = self.n.max(1) as f64;
        let d = (self.ee[0] * self.ee[1]).sqrt();
        Measure {
            frames: self.n,
            loudness: self.loud.stats(),
            true_peak: db(tp),
            peak: db(self.peak),
            rms: db(((self.ee[0] + self.ee[1]) / (2.0 * n)).sqrt() as f32),
            correlation: if d < 1e-12 { 0.0 } else { (self.lr / d) as f32 },
            dc: self.sum.map(|s| (s / n) as f32),
            clipped: self.clipped,
        }
    }
}
/// Interleaved stereo.
pub fn measure(x: &[f32], rate: u32) -> Measure {
    let mut m = Measurer::new(rate);
    m.push(x);
    m.finish()
}
/// The mix of a sequence over [range.0, range.1) samples.
pub fn measure_sequence(
    p: &Arc<Project>,
    s: &Arc<Sequence>,
    rate: u32,
    range: (i64, i64),
    assets: &dyn Assets,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<Measure> {
    ensure!(range.1 > range.0, "empty range");
    let mut mixer = Mixer::new(rate);
    let mut m = Measurer::of(s.main_format, rate);
    let o = RenderOpts { meters: false, ..RenderOpts::offline() };
    let mut buf = vec![0.0f32; rate as usize * CH];
    let mut at = range.0;
    while at < range.1 {
        let n = ((range.1 - at) as usize).min(rate as usize);
        mixer.render(p, s, at, &mut buf[..n * CH], assets, &o);
        if let Some(e) = mixer.take_fault() {
            bail!("cannot read the sound of {e}");
        }
        m.push(&buf[..n * CH]);
        at += n as i64;
        if !progress((at - range.0) as f64 / (range.1 - range.0) as f64) {
            bail!("cancelled");
        }
    }
    Ok(m.finish())
}
/// One channel of a main output, and what of it is heard where fewer loudspeakers play: 1 = as loud as its share of them, 0 = others take it away.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
pub struct ChannelMeasure {
    /// dBFS, dBTP, dBFS.
    pub peak: f32,
    pub true_peak: f32,
    pub rms: f32,
    pub kept_stereo: f32,
    pub kept_mono: f32,
}
/// A main output of more than two channels, the stereo that is made of it, and the mono of that.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct BedMeasure {
    pub channels: Vec<ChannelMeasure>,
    pub all: Measure,
    pub stereo: Measure,
    pub mono: Measure,
}
impl BedMeasure {
    /// Channels of which less than a quarter of their amplitude is left in the stereo (or the mono) that is made of them; what is silent is not lost.
    pub fn lost(&self, f: ChannelFormat, mono: bool) -> Vec<&'static str> {
        let kept = |c: &ChannelMeasure| if mono { c.kept_mono } else { c.kept_stereo };
        self.channels.iter().zip(crate::bed::names(f)).filter(|(c, _)| c.rms > -80.0 && kept(c) < 0.25).map(|x| *x.1).collect()
    }
}
const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Streaming measurement of all channels of a sound, interleaved in the order of a bed.
struct BedMeasurer {
    n: usize,
    frames: i64,
    loud: Loudness,
    each: Vec<Measurer>,
    stereo: Measurer,
    mono: Measurer,
    /// Of a channel with itself, with the side of the stereo that it is in, with the mono.
    sums: [[f64; 3]; crate::bed::CHANNELS],
    two: Vec<f32>,
    lr: Vec<f32>,
    mm: Vec<f32>,
}
impl BedMeasurer {
    fn new(n: usize, rate: u32) -> BedMeasurer {
        BedMeasurer {
            n,
            frames: 0,
            loud: Loudness::new(rate as f64, &crate::loudness::weights(n)),
            each: (0..n).map(|_| Measurer::new(rate)).collect(),
            stereo: Measurer::new(rate),
            mono: Measurer::new(rate),
            sums: Default::default(),
            two: vec![],
            lr: vec![],
            mm: vec![],
        }
    }
    fn push(&mut self, x: &[f32]) {
        let n = self.n;
        let side = |k: usize, l: f32, r: f32| match k {
            2 => 0.5 * (l + r),
            k if k % 2 == 0 => l,
            _ => r,
        };
        self.loud.push_interleaved(x);
        for (j, m) in self.each.iter_mut().enumerate() {
            self.two.clear();
            self.two.extend(x.chunks_exact(n).flat_map(|f| [f[j], 0.0]));
            m.push(&self.two);
        }
        (self.lr.clear(), self.mm.clear());
        for f in x.chunks_exact(n) {
            let (mut l, mut r) = (f[0], f.get(1).copied().unwrap_or(f[0]));
            for (c, v) in f.iter().enumerate().skip(2).filter(|(c, _)| *c != 3) {
                if c == 2 || c % 2 == 0 {
                    l += H * v
                }
                if c == 2 || c % 2 == 1 {
                    r += H * v
                }
            }
            let m = 0.5 * (l + r);
            self.lr.extend([l, r]);
            self.mm.extend([m, m]);
            for (c, v) in f.iter().enumerate() {
                let t = &mut self.sums[c];
                t[0] += (*v as f64).powi(2);
                t[1] += *v as f64 * side(c, l, r) as f64;
                t[2] += *v as f64 * m as f64;
            }
        }
        self.stereo.push(&self.lr);
        self.mono.push(&self.mm);
        self.frames += (x.len() / n) as i64;
    }
    fn finish(mut self) -> BedMeasure {
        let (n, sums) = (self.n, self.sums);
        let parts: Vec<Measure> = self.each.into_iter().map(Measurer::finish).collect();
        let frames = self.frames as f64;
        let kept = |c: usize, t: usize| -> f32 {
            let share = match (c, t) {
                (3, _) => return 0.0,
                (0 | 1, 1) => 1.0,
                (0 | 1, _) => 0.5,
                (2, _) => H as f64,
                (_, 1) => H as f64,
                _ => 0.5 * H as f64,
            };
            if sums[c][0] <= 0.0 { 1.0 } else { (sums[c][t] / (share * sums[c][0])) as f32 }
        };
        let channels = (0..n)
            .map(|c| {
                let rms = db((sums[c][0] / frames).sqrt() as f32);
                ChannelMeasure { peak: parts[c].peak, true_peak: parts[c].true_peak, rms, kept_stereo: kept(c, 1), kept_mono: kept(c, 2) }
            })
            .collect();
        let max = |f: &dyn Fn(&Measure) -> f32| parts.iter().map(f).fold(f32::MIN, f32::max);
        let total: f64 = sums[..n].iter().map(|s| s[0]).sum();
        let all = Measure {
            frames: self.frames,
            loudness: self.loud.stats(),
            true_peak: max(&|m| m.true_peak),
            peak: max(&|m| m.peak),
            rms: db((total / (n as f64 * frames)).sqrt() as f32),
        correlation: 0.0,
            dc: [0.0; CH],
            clipped: parts.iter().map(|m| m.clipped).sum(),
    };
    BedMeasure { channels, all, stereo: self.stereo.finish(), mono: self.mono.finish() }
    }
}
/// Measures all channels of a main output over [range.0, range.1) samples.
pub fn measure_bed(p: &Arc<Project>, s: &Arc<Sequence>, rate: u32, range: (i64, i64), assets: &dyn Assets, progress: &mut dyn FnMut(f64) -> bool) -> Result<BedMeasure> {
    ensure!(range.1 > range.0, "empty range");
    let n = s.main_format.channels();
    let mut mixer = Mixer::new(rate);
    let o = RenderOpts { meters: false, ..RenderOpts::offline() };
    let mut m = BedMeasurer::new(n, rate);
    let mut buf = vec![0.0f32; rate as usize * n];
    let mut at = range.0;
    while at < range.1 {
        let k = ((range.1 - at) as usize).min(rate as usize);
        let x = &mut buf[..k * n];
        mixer.render_bed(p, s, at, x, assets, &o);
        if let Some(e) = mixer.take_fault() {
            bail!("cannot read the sound of {e}");
        }
        m.push(x);
        at += k as i64;
        if !progress((at - range.0) as f64 / (range.1 - range.0) as f64) {
            bail!("cancelled");
        }
    }
    Ok(m.finish())
}
/// The place of every channel of a recording in a bed, by the labels of its layout, else by the order of SMPTE. None: it is no 5.1 or 7.1.
fn bed_order(channels: usize, layout: &str) -> Option<(ChannelFormat, Vec<usize>)> {
    let f = match channels {
        6 => ChannelFormat::Surround51,
        8 => ChannelFormat::Surround71,
        _ => return None,
    };
    let l = layout.to_ascii_lowercase();
    if l.starts_with("ambisonic") || l.starts_with("discrete") {
        return None;
    }
    let place = |n: &str| -> Option<usize> {
        Some(match n {
            "l" | "fl" | "left" => 0,
            "r" | "fr" | "right" => 1,
            "c" | "fc" | "center" | "centre" => 2,
            "lfe" | "sub" => 3,
            "ls" | "sl" | "lss" => 4,
            "rs" | "sr" | "rss" => 5,
            "lb" | "bl" | "lrs" | "rl" => if channels == 6 { 4 } else { 6 },
            "rb" | "br" | "rrs" | "rr" => if channels == 6 { 5 } else { 7 },
            _ => return None,
        })
    };
    let named: Vec<Option<usize>> = l.split([' ', ',', '/', '|']).filter(|s| !s.is_empty()).map(place).collect();
    let order: Vec<usize> = match named.len() == channels && named.iter().all(Option::is_some) {
        true => named.into_iter().flatten().collect(),
        false => (0..channels).collect(),
    };
    // every place once
    (0..channels).all(|k| order.contains(&k)).then_some((f, order))
}
/// All channels of a recording of 5.1 or 7.1 over [start, start + frames). None: it has no such channels.
pub fn measure_asset_bed(a: &dyn AudioAsset, layout: &str, start: i64, frames: i64) -> Result<Option<(ChannelFormat, BedMeasure)>> {
    let c = a.channels().max(1) as usize;
    let Some((f, order)) = bed_order(c, layout) else { return Ok(None) };
    let start = start.max(0);
    let end = (start + frames).min(a.frames());
    ensure!(end > start, "empty range");
    a.wait_ready(end)?;
    let mut m = BedMeasurer::new(c, a.sample_rate());
    const N: usize = 4096;
    let (mut src, mut x) = (vec![0.0f32; N * c], vec![0.0f32; N * c]);
    let mut at = start;
    while at < end {
        let n = ((end - at) as usize).min(N);
        a.read(at, &mut src[..n * c]);
        for (s, d) in src[..n * c].chunks_exact(c).zip(x.chunks_exact_mut(c)) {
            order.iter().zip(s).for_each(|(k, v)| d[*k] = *v);
        }
        m.push(&x[..n * c]);
        at += n as i64;
    }
    Ok(Some((f, m.finish())))
}
/// A media stream (downmixed like a clip with channel mode 0) over [start, start + frames).
pub fn measure_asset(a: &dyn AudioAsset, layout: &str, start: i64, frames: i64) -> Result<Measure> {
    let start = start.max(0);
    let end = (start + frames).min(a.frames());
    ensure!(end > start, "empty range");
    a.wait_ready(end)?;
    let c = a.channels().max(1) as usize;
    let map = crate::source::channel_map(c, 0, layout);
    let mut m = Measurer::new(a.sample_rate());
    const N: usize = 4096;
    let (mut src, mut l, mut r, mut st) = (vec![0.0f32; N * c], [0.0f32; N], [0.0f32; N], vec![0.0f32; N * 2]);
    let mut at = start;
    while at < end {
        let n = ((end - at) as usize).min(N);
        a.read(at, &mut src[..n * c]);
        map.apply(&src[..n * c], c, &mut l[..n], &mut r[..n]);
        for i in 0..n {
            st[2 * i] = l[i];
            st[2 * i + 1] = r[i];
        }
        m.push(&st[..n * 2]);
        at += n as i64;
    }
    Ok(m.finish())
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// Sample peak in dBFS.
    Peak(f32),
    /// True peak in dBTP.
    TruePeak(f32),
    /// Integrated loudness, as far as the true-peak limit allows.
    Lufs { lufs: f32, max_true_peak: f32 },
}
/// Common delivery specifications.
pub const PRESETS: [(&str, Target); 5] = [
    ("streaming", Target::Lufs { lufs: -14.0, max_true_peak: -1.0 }),
    ("podcast", Target::Lufs { lufs: -16.0, max_true_peak: -1.0 }),
    ("ebu_r128", Target::Lufs { lufs: -23.0, max_true_peak: -1.0 }),
    ("atsc_a85", Target::Lufs { lufs: -24.0, max_true_peak: -2.0 }),
    ("peak", Target::TruePeak(-1.0)),
];
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Normalize {
    /// Gain to apply in dB.
    pub gain: f32,
    /// The loudness target was not reached because of the peak limit (a limiter would be needed).
    pub limited_by_peak: bool,
    /// Expected result.
    pub lufs: f32,
    pub true_peak: f32,
}
/// None for silence.
pub fn normalize(m: &Measure, t: Target) -> Option<Normalize> {
    if m.peak < -100.0 {
        return None;
    }
    let (gain, limited) = match t {
        Target::Peak(p) => (p - m.peak, false),
        Target::TruePeak(p) => (p - m.true_peak, false),
        Target::Lufs { lufs, max_true_peak } => {
            // short programmes may never open the gate: fall back to the loudest momentary value
            let l = if m.loudness.integrated > SILENCE { m.loudness.integrated } else { m.loudness.max_momentary };
            if l <= SILENCE {
                return None;
            }
            let (want, room) = (lufs - l, max_true_peak - m.true_peak);
            (want.min(room), want > room + 0.01)
        }
    };
    Some(Normalize { gain, limited_by_peak: limited, lufs: m.loudness.integrated + gain, true_peak: m.true_peak + gain })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    fn tone(amp: f32, secs: f64) -> Vec<f32> {
        (0..(secs * 48000.0) as usize)
            .flat_map(|i| {
                let v = (2.0 * PI * 997.0 * i as f64 / 48000.0).sin() as f32 * amp;
                [v, v]
            })
            .collect()
    }
    #[test]
    fn measures_and_normalizes() {
        let m = measure(&tone(0.1, 5.0), 48000);
        assert!((m.peak + 20.0).abs() < 0.01 && (m.true_peak + 20.0).abs() < 0.05 && (m.rms + 23.01).abs() < 0.02);
        assert!((m.loudness.integrated + 20.0).abs() < 0.1 && (m.correlation - 1.0).abs() < 1e-6 && m.clipped == 0);
        let n = normalize(&m, Target::Lufs { lufs: -14.0, max_true_peak: -1.0 }).unwrap();
        assert!((n.gain - 6.0).abs() < 0.1 && !n.limited_by_peak && (n.lufs + 14.0).abs() < 0.01);
        // apply and measure again
        let y: Vec<f32> = tone(0.1, 5.0).iter().map(|v| v * 10f32.powf(n.gain / 20.0)).collect();
        assert!((measure(&y, 48000).loudness.integrated + 14.0).abs() < 0.05);
        // a spike leaves no room
        let mut x = tone(0.05, 5.0);
        x[1000] = 0.9;
        let n = normalize(&measure(&x, 48000), Target::Lufs { lufs: -14.0, max_true_peak: -1.0 }).unwrap();
        assert!(n.limited_by_peak && n.true_peak <= -0.99 && n.gain < 1.0);
        assert!((normalize(&measure(&tone(0.25, 1.0), 48000), Target::Peak(-6.0)).unwrap().gain - 6.04).abs() < 0.02);
        assert!(normalize(&measure(&vec![0.0; 96000], 48000), Target::Peak(-1.0)).is_none());
        let mut c = tone(0.5, 1.0);
        c[100..120].fill(1.0);
        assert_eq!(measure(&c, 48000).clipped, 2);
    }
}
