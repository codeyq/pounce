//! Loudness of a timeline measured faster than real time (BS.1770-4, EBU R128): the numbers of the programme and their history.
use crate::export::MixSource;
use pn_audio::analysis::measure::{BedMeasure, Measure, Measurer};
use pn_audio::dsp::limiter::Limiter;
use pn_audio::dsp::truepeak::TruePeakMeter;
use pn_audio::dsp::{Block, CH, Q};
use pn_audio::loudness::SILENCE;
use pn_audio::{MediaAssets, Mixer, RenderOpts};
use pn_base::*;
use pn_model::*;
use serde::Serialize;
use std::collections::VecDeque;

/// Seconds between two values of a history.
pub const STEP: f64 = 0.1;
/// Values every `STEP` seconds from `start` (timeline seconds).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct History {
    pub start: f64,
    /// LUFS.
    pub momentary: Vec<f32>,
    pub short_term: Vec<f32>,
    /// Highest true peak of the step, dBTP.
    pub true_peak: Vec<f32>,
}
impl History {
    pub fn len(&self) -> usize {
        self.momentary.len()
    }
    pub fn is_empty(&self) -> bool {
        self.momentary.is_empty()
    }
    /// Timeline seconds at the end of step `i` (the time its values belong to).
    pub fn time(&self, i: usize) -> f64 {
        self.start + (i + 1) as f64 * STEP
    }
    /// Starts of the steps whose true peak is above a limit.
    pub fn overs(&self, limit: f32) -> Vec<f64> {
        self.true_peak.iter().enumerate().filter(|(_, p)| **p > limit).map(|(i, _)| self.start + i as f64 * STEP).collect()
    }
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub measure: Measure,
    pub history: History,
}
fn db(x: f32) -> f32 {
    if x <= 1e-10 { -200.0 } else { 20.0 * x.log10() }
}
/// Measures samples [range.0, range.1) of anything that renders interleaved stereo. `one`: what is heard of it is one channel, the mean of both.
pub fn measure_with(
    rate: u32,
    range: (i64, i64),
    one: bool,
    render: &mut dyn FnMut(i64, &mut [f32]) -> Result<()>,
    progress: &dyn Fn(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Report> {
    ensure!(range.1 > range.0, "nothing to measure");
    let hop = (rate as f64 * STEP) as usize;
    let total = (range.1 - range.0) as usize;
    let mut m = if one { Measurer::mono(rate) } else { Measurer::new(rate) };
    let mut tp = TruePeakMeter::default();
    let (mut block, mut fill) = ([[0.0f32; Q]; CH], 0);
    let mut h = History { start: range.0 as f64 / rate as f64, ..Default::default() };
    let mut buf = vec![0.0f32; hop * 10 * CH];
    let mut done = 0;
    while done < total {
        if cancelled() {
            bail!("cancelled")
        }
        let n = (total - done).min(hop * 10);
        render(range.0 + done as i64, &mut buf[..n * CH])?;
        if one {
            for f in buf[..n * CH].as_chunks_mut::<CH>().0 {
                *f = [0.5 * (f[0] + f[1]); CH];
            }
        }
        for x in buf[..n * CH].chunks(hop * CH) {
            m.push(x);
            for f in x.as_chunks::<CH>().0 {
                block[0][fill] = f[0];
                block[1][fill] = f[1];
                fill += 1;
                if fill == Q {
                    fill = 0;
                    tp.process(&block);
                }
            }
            let l = m.loudness();
            h.momentary.push(l.momentary);
            h.short_term.push(l.short_term);
            h.true_peak.push(db(tp.take().iter().fold(0.0, |a: f32, b| a.max(*b))));
        }
        done += n;
        progress(done as f64 / total as f64);
    }
    Ok(Report { measure: m.finish(), history: h })
}
/// The whole of a main output of more than two channels, channel by channel, and what is left of it in stereo and mono. None: it has no more.
pub fn measure_bed(assets: &MediaAssets, p: &ProjectRef, s: &SequenceRef, range: (Time, Time), progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<Option<BedMeasure>> {
    if s.main_format.pairs() < 2 {
        return Ok(None);
    }
    let r = (range.0.to_scale(48000), range.1.to_scale(48000));
    let mut go = |x: f64| {
        progress(x);
        !cancelled()
    };
    pn_audio::analysis::measure::measure_bed(p, s, 48000, r, assets, &mut go).map(Some)
}
/// What a main output is measured by: all its channels, however many they are.
pub fn measure_main(assets: &MediaAssets, p: &ProjectRef, s: &SequenceRef, range: (Time, Time), progress: &dyn Fn(f64), cancelled: &dyn Fn() -> bool) -> Result<Measure> {
    match measure_bed(assets, p, s, range, progress, cancelled)? {
        Some(b) => Ok(b.all),
        None => Ok(measure(assets, p, s, range, progress, cancelled)?.measure),
    }
}
/// Measures the mix of a timeline between two times: a mono main output as the one channel that it is.
pub fn measure(
    assets: &MediaAssets,
    p: &ProjectRef,
    s: &SequenceRef,
    range: (Time, Time),
    progress: &dyn Fn(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Report> {
    measure_as(assets, p, s, range, s.main_format == ChannelFormat::Mono, progress, cancelled)
}
/// The same as something that is delivered: in one channel, or in both.
pub fn measure_as(
    assets: &MediaAssets,
    p: &ProjectRef,
    s: &SequenceRef,
    range: (Time, Time),
    one: bool,
    progress: &dyn Fn(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Report> {
    let rate = 48000u32;
    let mut mixer = Mixer::new(rate);
    let o = RenderOpts { meters: false, ..RenderOpts::offline() };
    let r = (range.0.to_scale(rate as i64), range.1.to_scale(rate as i64));
    measure_with(
        rate,
        r,
        one,
        &mut |at, out| {
            mixer.render(p, s, at, out, assets, &o);
            // media that cannot be read would be measured as silence
            mixer.take_fault().map_or(Ok(()), |e| Err(anyhow!("cannot read the sound of {e}")))
        },
        progress,
        cancelled,
    )
}
/// What a loudness-normalised render came to.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
pub struct Reached {
    /// Integrated loudness of the mix as it was.
    pub before: f32,
    /// Gain that was applied behind the mixer, dB.
    pub gain: f32,
    /// Integrated loudness that was written.
    pub lufs: f32,
    pub target: f32,
}
impl Reached {
    pub fn missed(&self) -> bool {
        (self.lufs - self.target).abs() > 0.5
    }
}
/// A mix with a gain behind the whole mixer and a true-peak limiter after it: the project and its faders are not touched, and their ranges
/// do not matter.
pub struct Normalised {
    mix: Box<dyn MixSource>,
    gain: f32,
    ceiling: f32,
    lim: Limiter,
    /// Sample that comes out next, sample that is read next.
    at: i64,
    read: i64,
    out: VecDeque<[f32; CH]>,
    /// Samples to drop: the limiter looks ahead.
    skip: usize,
    buf: Vec<f32>,
}
impl Normalised {
    pub fn new(mix: Box<dyn MixSource>, rate: u32, gain_db: f64, ceiling_db: f64) -> Normalised {
        let mut lim = Limiter::new(rate as f64);
        lim.configure(1000.0, true);
        Normalised {
            mix,
            gain: 10f64.powf(gain_db / 20.0) as f32,
            ceiling: ceiling_db as f32,
            lim,
            at: i64::MIN,
            read: 0,
            out: VecDeque::new(),
            skip: 0,
            buf: vec![0.0; Q * CH * 16],
        }
    }
}
impl MixSource for Normalised {
    fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        if start != self.at {
            self.lim.reset();
            self.out.clear();
            (self.at, self.read, self.skip) = (start, start, self.lim.latency());
        }
        let n = out.len() / CH;
        while self.out.len() < n {
            self.mix.render(self.read, &mut self.buf)?;
            self.read += (self.buf.len() / CH) as i64;
            for x in self.buf.as_chunks::<{ Q * CH }>().0 {
                let mut b = Block::ZERO;
                for (i, f) in x.as_chunks::<CH>().0.iter().enumerate() {
                    b.ch[0][i] = f[0] * self.gain;
                    b.ch[1][i] = f[1] * self.gain;
                }
                self.lim.process(&mut b, self.ceiling, 60.0, true);
                let drop = self.skip.min(Q);
                self.skip -= drop;
                self.out.extend((drop..Q).map(|i| [b.ch[0][i], b.ch[1][i]]));
            }
        }
        for (d, s) in out.as_chunks_mut::<CH>().0.iter_mut().zip(self.out.drain(..n)) {
            *d = s;
        }
        self.at += n as i64;
        Ok(())
    }
}
/// Gain in dB that brings a measurement to a loudness; None for silence.
pub fn gain_to(m: &Measure, lufs: f64) -> Option<f64> {
    let l = if m.loudness.integrated > SILENCE { m.loudness.integrated } else { m.loudness.max_momentary };
    (l > SILENCE).then_some(lufs - l as f64)
}
/// The timeline with its main fader moved by `gain` dB and its limiter at `ceiling`: what a loudness-normalised render plays.
pub fn with_gain(p: &ProjectRef, s: &SequenceRef, gain: f64, ceiling: f64) -> Result<(ProjectRef, SequenceRef)> {
    let sc = schemas::track_audio();
    let mut proj = (**p).clone();
    let q = proj.seq_mut(s.id)?;
    match q.master.keys("volume").filter(|k| !k.is_empty()).cloned() {
        Some(k) => {
            let k = k.iter().map(|k| Keyframe { v: [k.v[0] + gain as f32, 0.0, 0.0, 0.0], ..*k }).collect();
            q.master.set_keys(sc, "volume", k)?
        }
        None => {
            let v = q.master.float(sc, "volume", Time::ZERO) + gain as f32;
            q.master.set_f(sc, "volume", v)?
        }
    }
    let on = q.master.float(sc, "lim_on", Time::ZERO) > 0.5;
    let old = q.master.float(sc, "lim_ceiling", Time::ZERO);
    q.master.set_f(sc, "lim_on", 1.0)?;
    q.master.set_f(sc, "lim_ceiling", if on { old.min(ceiling as f32) } else { ceiling as f32 })?;
    let proj = std::sync::Arc::new(proj);
    let s = proj.seq(s.id).cloned().context("timeline")?;
    Ok((proj, s))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Sine(f32);
    impl MixSource for Sine {
        fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
            for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let v = ((start + i as i64) as f64 * 997.0 * std::f64::consts::TAU / 48000.0).sin() as f32 * self.0;
                *f = [v, v];
            }
            Ok(())
        }
    }
    /// B-11: no fader is in the way, the limiter delays nothing, and what cannot be reached is known.
    #[test]
    fn gain_behind_the_mixer() {
        let render = |amp: f32, gain: f64, at: i64, n: usize| {
            let mut v = vec![0.0; n * 2];
            let mut m = Normalised::new(Box::new(Sine(amp)), 48000, gain, -1.0);
            // in pieces, like a movie asks for it
            let mut done = 0;
            for k in [1usize, 63, 64, 1601, 5000, usize::MAX] {
                let k = k.min(n - done);
                m.render(at + done as i64, &mut v[done * 2..(done + k) * 2]).unwrap();
                done += k;
            }
            v
        };
        // −36 dBFS, 22 dB up: the same samples, louder
        let v = render(10f32.powf(-36.0 / 20.0), 22.0, 1234, 48000);
        let mut want = vec![0.0; 96000];
        Sine(10f32.powf(-14.0 / 20.0)).render(1234, &mut want).unwrap();
        let worst = v.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-3, "{worst}");
        // too loud: the peaks stay below the limit
        let v = render(0.5, 20.0, 0, 48000);
        let peak = v[9600..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak <= 10f32.powf(-1.0 / 20.0) + 1e-3 && peak > 0.8, "{peak}");
        assert!(!Reached { before: -36.0, gain: 22.0, lufs: -14.2, target: -14.0 }.missed());
        assert!(Reached { before: -36.0, gain: 12.0, lufs: -24.0, target: -14.0 }.missed());
    }
    #[test]
    fn history_and_numbers() {
        let rate = 48000u32;
        // 4 s at −23, 4 s at −33 dBFS (stereo 1 kHz sine: LUFS = dBFS)
        let mut f = |at: i64, out: &mut [f32]| {
            for (i, x) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let n = at + i as i64;
                let a = if n < 4 * rate as i64 { -23.0f64 } else { -33.0 };
                let v = ((n as f64 * 1000.0 * std::f64::consts::TAU / rate as f64).sin() * 10f64.powf(a / 20.0)) as f32;
                x[0] = v;
                x[1] = v;
            }
            Ok(())
        };
        let seen = std::cell::Cell::new(0.0);
        let r = measure_with(rate, (0, 8 * rate as i64), false, &mut f, &|p| seen.set(p), &|| false).unwrap();
        assert_eq!(seen.get(), 1.0);
        assert_eq!(r.history.len(), 80);
        assert!((r.history.momentary[30] + 23.0).abs() < 0.1, "{}", r.history.momentary[30]);
        assert!((r.history.short_term[79] + 33.0).abs() < 0.1);
        assert!((r.history.time(79) - 8.0).abs() < 1e-9);
        assert!((40..=41).contains(&r.history.overs(-24.0).len()), "{}", r.history.overs(-24.0).len());
        assert!((gain_to(&r.measure, -14.0).unwrap() - (-14.0 - r.measure.loudness.integrated as f64)).abs() < 1e-6);
        assert!(measure_with(rate, (0, 48000), false, &mut f, &|_| {}, &|| true).is_err());
    }
}
