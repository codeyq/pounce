//! Audio analysis: measurement and normalization, silence / speech / class ranges, onsets and beats, sync between recordings, spectra.
//! Everything works on plain sample buffers; helpers read assets and sequence ranges.
pub mod activity;
pub mod clap;
pub mod group;
pub mod key;
pub mod measure;
pub mod retime;
pub mod rhythm;
pub mod sections;
pub mod spectrum;
pub mod tone;
pub mod switch;
pub mod sync;
pub mod timecode;

use pn_base::Time;
use pn_media::AudioAsset;

/// A range of samples [start, end).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Span {
    pub start: i64,
    pub end: i64,
}
impl Span {
    pub fn len(&self) -> i64 {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
    pub fn times(&self, rate: u32) -> (Time, Time) {
        (Time::from_scale(self.start, rate as i64), Time::from_scale(self.end, rate as i64))
    }
}
/// The parts of [0, len) not covered by sorted, disjoint spans.
pub fn invert(spans: &[Span], len: i64) -> Vec<Span> {
    let mut out = vec![];
    let mut at = 0;
    for s in spans {
        if s.start > at {
            out.push(Span { start: at, end: s.start });
        }
        at = at.max(s.end);
    }
    if at < len {
        out.push(Span { start: at, end: len });
    }
    out
}
/// Mono average of interleaved audio.
pub fn to_mono(x: &[f32], channels: usize) -> Vec<f32> {
    let k = 1.0 / channels.max(1) as f32;
    x.chunks_exact(channels.max(1)).map(|f| f.iter().sum::<f32>() * k).collect()
}
/// Mono mix of an asset range; waits until it is conformed.
pub fn read_mono(a: &dyn AudioAsset, start: i64, frames: usize) -> pn_base::Result<Vec<f32>> {
    a.wait_ready((start + frames as i64).clamp(0, a.frames()))?;
    let c = a.channels().max(1) as usize;
    let mut out = Vec::with_capacity(frames);
    let mut buf = vec![0.0f32; 8192 * c];
    let mut at = 0;
    while at < frames {
        let n = (frames - at).min(8192);
        a.read(start + at as i64, &mut buf[..n * c]);
        out.extend(buf[..n * c].chunks_exact(c).map(|f| f.iter().sum::<f32>() / c as f32));
        at += n;
    }
    Ok(out)
}
