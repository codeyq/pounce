//! Sound that goes with pictures of which every one is shown once at another rate: 1001/1000 faster (23.976 as 24) or 1000/1001 slower.
use super::*;
use pn_audio::dsp::resample::{reach, sample};

impl ExportSettings {
    /// How much faster the movie of a timeline is than the timeline, as a fraction: where every frame is shown once at another rate. None: it is as
    /// long as the timeline.
    pub fn pace(&self, seq: &Sequence) -> Option<(i64, i64)> {
        let to = self.rate.filter(|r| self.rate_change == RateChange::Frames && *r != seq.rate)?;
        crate::job::faster(seq.rate, to)
    }
}
/// A time of the timeline as it is in the movie.
pub(super) fn then(t: Time, pace: Option<(i64, i64)>) -> Time {
    pace.map_or(t, |(n, d)| Time(mul_div(t.0, d, n)))
}

/// A mix whose samples from `origin` on are read `num / den` times as fast: the interpolation of the mixer (`pn_audio::dsp::resample`), sample by sample
/// from positions that are whole numbers and a fraction, so that nothing drifts. It reads the mix once, forwards.
pub(super) struct Paced {
    m: Box<dyn MixSource>,
    origin: i64,
    num: i64,
    den: i64,
    /// What is read of the mix, channel by channel, from sample `base` on.
    have: Vec<Vec<f32>>,
    base: i64,
}
impl Paced {
    pub fn new(m: Box<dyn MixSource>, origin: i64, (num, den): (i64, i64)) -> Paced {
        Paced { m, origin, num, den, have: vec![], base: 0 }
    }
    fn go(&mut self, start: i64, out: &mut [f32], channels: usize) -> Result<()> {
        let ratio = self.num as f64 / self.den as f64;
        let reach = reach(ratio) + 1;
        let frames = (out.len() / channels) as i64;
        let at = |i: i64| {
            let x = (start - self.origin + i) as i128 * self.num as i128;
            (self.origin + (x / self.den as i128) as i64, (x % self.den as i128) as f64 / self.den as f64)
        };
        if frames == 0 {
            return Ok(());
        }
        let (first, last) = (at(0).0 - reach, at(frames - 1).0 + reach);
        if self.have.len() != channels || first < self.base || first > self.base + self.have[0].len() as i64 {
            (self.have, self.base) = (vec![vec![]; channels], first);
        }
        // (what lies before is not read any more)
        let gone = (first - self.base).max(0) as usize;
        self.have.iter_mut().for_each(|c| drop(c.drain(..gone)));
        self.base = first;
        let from = self.base + self.have[0].len() as i64;
        let n = (last + 1 - from).max(0);
        // (before the timeline there is nothing)
        let before = (-from).clamp(0, n);
        self.have.iter_mut().for_each(|c| c.resize(c.len() + before as usize, 0.0));
        if n > before {
            let mut buf = vec![0f32; (n - before) as usize * channels];
            if channels == 2 { self.m.render(from + before, &mut buf)? } else { self.m.render_bed(from + before, &mut buf)? }
            for f in buf.chunks_exact(channels) {
                self.have.iter_mut().zip(f).for_each(|(c, x)| c.push(*x));
            }
        }
        for pair in (0..channels).step_by(2) {
            let (l, r) = (&self.have[pair], &self.have[(pair + 1).min(channels - 1)]);
            for i in 0..frames {
                let (whole, part) = at(i);
                // (counted from what is held: a fraction is exact at any length of a film)
                let x = sample(l, r, 0, (whole - self.base) as f64 + part, ratio);
                let f = i as usize * channels + pair;
                out[f] = x[0];
                if pair + 1 < channels {
                    out[f + 1] = x[1];
                }
            }
        }
        Ok(())
    }
}
impl MixSource for Paced {
    fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        self.go(start, out, 2)
    }
    fn render_bed(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
        let n = self.m.bed_channels();
        self.go(start, out, n)
    }
    fn bed_channels(&self) -> usize {
        self.m.bed_channels()
    }
    fn stop_with(&mut self, stop: Arc<AtomicBool>) {
        self.m.stop_with(stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Channel c: a tone of (c + 1) times 1000 Hz at 48 kHz, as the timeline has it.
    struct Tones(usize, Option<i64>);
    impl Tones {
        fn fill(&mut self, start: i64, out: &mut [f32], channels: usize) -> Result<()> {
            ensure!(self.1.is_none_or(|n| n == start), "the mix is read forwards, once: {start} after {:?}", self.1);
            self.1 = Some(start + (out.len() / channels) as i64);
            for (i, f) in out.chunks_exact_mut(channels).enumerate() {
                for (c, x) in f.iter_mut().enumerate() {
                    *x = tone(c, (start + i as i64) as f64);
                }
            }
            Ok(())
        }
    }
    fn tone(c: usize, at: f64) -> f32 {
        ((c + 1) as f64 * 1000.0 * std::f64::consts::TAU * at / 48000.0).sin() as f32 * 0.5
    }
    impl MixSource for Tones {
        fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
            self.fill(start, out, 2)
        }
        fn render_bed(&mut self, start: i64, out: &mut [f32]) -> Result<()> {
            let n = self.0;
            self.fill(start, out, n)
        }
        fn bed_channels(&self) -> usize {
            self.0
        }
    }
    /// 23.976 as 24: sample n is what the timeline has 1001/1000 times as far from the beginning of the render, in every channel, in pieces of any length,
    /// within 100 dB; and 24 as 23.976 the other way.
    #[test]
    fn sound_is_as_much_faster_as_the_pictures() {
        let origin = 480_000;
        for (pace, channels) in [((1001, 1000), 2), ((1001, 1000), 6), ((1000, 1001), 8)] {
            let mut p = Paced::new(Box::new(Tones(channels, None)), origin, pace);
            let mut all = vec![];
            for n in [2000usize, 1, 333, 48_000, 2000] {
                let mut out = vec![0f32; n * channels];
                let at = origin + (all.len() / channels) as i64;
                if channels == 2 { p.render(at, &mut out).unwrap() } else { p.render_bed(at, &mut out).unwrap() }
                all.extend(out);
            }
            for (i, f) in all.chunks_exact(channels).enumerate() {
                for (c, x) in f.iter().enumerate() {
                    let want = tone(c, origin as f64 + i as f64 * pace.0 as f64 / pace.1 as f64);
                    assert!((x - want).abs() < 1e-4, "{pace:?}, channel {c}, sample {i}: {x} for {want}");
                }
            }
        }
    }
    /// Before the timeline there is silence, and the mix is not asked for it.
    #[test]
    fn a_film_begins_where_its_timeline_does() {
        let mut p = Paced::new(Box::new(Tones(2, Some(0))), 0, (1001, 1000));
        let mut out = vec![0f32; 4000];
        p.render(0, &mut out).unwrap();
        assert!((out[2 * 1500] - tone(0, 1501.5)).abs() < 1e-4);
    }
}
