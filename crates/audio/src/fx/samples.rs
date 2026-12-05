//! Single samples of a recording made anew: drawn, or filled in from what is around them (`audio_process op=repair_samples`). Those of the recording that a clip
//! plays are changed where it is read (`crate::voice`), in front of everything that is done to the clip; the effect in the chain has those of earlier builds,
//! which are counted in the time of the clip.
use super::{Fx, FxCtx};
use crate::dsp::{Block, CH, Q};
use crate::plan::{Identity, RunSource};
use crate::recorded::Recorded;
use pn_model::samples::{KIND, Recording, SampleEdit, from_text, recording};
use pn_model::{ALL_STREAMS, Effect, ParamSchema, ParamSet};

pub use pn_model::samples::RATE;

/// By their beginning; the longest of them.
struct Edits {
    all: Vec<SampleEdit>,
    longest: i64,
}
impl Edits {
    fn new(mut all: Vec<SampleEdit>) -> Edits {
        all.sort_by_key(|e| e.start);
        let longest = all.iter().map(|e| e.values.len() as i64).max().unwrap_or(0);
        Edits { all, longest }
    }
    /// Shows what is another one of `n` frames from `from` on: the frame, the channel (0: all), its value.
    #[inline]
    fn each(&self, from: i64, n: usize, rate: f64, f: &mut impl FnMut(usize, u8, f32)) {
        let k = RATE as f64 / rate;
        let (a, b) = ((from as f64 * k).floor() as i64, ((from + n as i64) as f64 * k).ceil() as i64);
        let first = self.all.partition_point(|e| e.start < a - self.longest);
        for e in self.all[first..].iter().take_while(|e| e.start < b) {
            let len = e.values.len() as i64;
            if e.start + len <= a {
                continue;
            }
            for i in 0..n {
                let p = (from + i as i64) as f64 * k - e.start as f64;
                if p < 0.0 || p > (len - 1) as f64 {
                    continue;
                }
                // (at another rate between two of them)
                let j = p as usize;
                let d = (p - j as f64) as f32;
                let v = if d == 0.0 { e.values[j] } else { e.values[j] + (e.values[(j + 1).min(len as usize - 1)] - e.values[j]) * d };
                f(i, e.channel, v);
            }
        }
    }
}
/// What is another one of a recording.
pub(crate) struct Repairs(Vec<Edits>);
impl Repairs {
    /// Those that the effects of a clip have of what it plays. (A timeline inside is two sides: further pairs of channels are none of them.)
    pub fn of(fx: &[Effect], id: &Identity) -> Option<Box<Repairs>> {
        let source = &id.source;
        if id.pair > 1 && !matches!(source, RunSource::Media { .. }) {
            return None;
        }
        let mine = fx.iter().filter(|e| e.enabled && e.kind == KIND);
        let mut v: Vec<Edits> = vec![];
        for e in mine {
            let text = e.params.text("edits");
            if recording(text).is_some_and(|r| plays(source, &r)) {
                v.push(Edits::new(from_text(text)))
            }
        }
        v.retain(|e| !e.all.is_empty());
        (!v.is_empty()).then(|| Box::new(Repairs(v)))
    }
    /// In frames of `channels` channels, one after the other.
    pub fn frames(&self, from: i64, x: &mut [f32], channels: usize, rate: f64) {
        let n = x.len() / channels;
        for e in &self.0 {
            e.each(from, n, rate, &mut |i, c, v| match c as usize {
                0 => x[i * channels..(i + 1) * channels].fill(v),
                c if c <= channels => x[i * channels + c - 1] = v,
                _ => {}
            })
        }
    }
    /// In two sides.
    pub fn sides(&self, from: i64, l: &mut [f32], r: &mut [f32], rate: f64) {
        for e in &self.0 {
            e.each(from, l.len().min(r.len()), rate, &mut |i, c, v| {
                if c < 2 {
                    l[i] = v
                }
                if c == 0 || c == 2 {
                    r[i] = v
                }
            })
        }
    }
}
fn plays(s: &RunSource, r: &Recording) -> bool {
    let here = match s {
        RunSource::Media { media, stream } => Recording::Media { media: media.id, stream: *stream, holds: media.info.fingerprint },
        RunSource::Nested { seq, angle, tracks } => {
            let stream = match tracks {
                Recorded::Own => 0,
                Recorded::One(k) => *k,
                Recorded::All => ALL_STREAMS,
            };
            Recording::Inside { timeline: *seq, angle: angle.map(|a| (a, stream)) }
        }
        RunSource::Tone { .. } | RunSource::Ltc { .. } => Recording::Tone,
    };
    r.is(&here)
}

pub(super) struct SamplesFx {
    edits: Edits,
    rate: f64,
}
impl SamplesFx {
    /// The edits travel as the text parameter `edits`.
    pub fn create(rate: f64, _: &'static ParamSchema, v: &ParamSet) -> Box<dyn Fx> {
        let text = v.text("edits");
        let mut mine = if text.contains(';') { vec![] } else { from_text(text) };
        mine.retain(|e| e.channel as usize <= CH);
        Box::new(SamplesFx { edits: Edits::new(mine), rate })
    }
}
impl Fx for SamplesFx {
    fn reset(&mut self, _: &FxCtx) {}
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        if self.edits.all.is_empty() {
            return;
        }
        self.edits.each(c.local, Q, self.rate, &mut |i, side, v| {
            for ch in (0..CH).filter(|ch| side == 0 || side as usize == ch + 1) {
                b.ch[ch][i] = v;
            }
        })
    }
}
