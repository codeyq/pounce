//! Long movies on several encoders at once: how frames are shared out among them, and how what they give becomes one stream again. A segment begins
//! with a key frame and refers to nothing outside of itself, because an encoder of its own made it: put one after the other, segments are a stream as
//! one encoder would have made it. (Pictures that stand alone need no encoder of their own.)
use crate::{VideoCodec, WriterSettings};
use std::collections::BTreeMap;

/// Seconds of a segment of pictures that refer to each other: key frames are no farther apart than they would be, and an encoder is made rarely.
const SECONDS: f64 = 10.0;
/// Frames of a segment of pictures that stand alone.
const FEW: i64 = 4;
/// Frames that are rendered for one encoder before the next one gets some.
const BLOCK: i64 = 8;

#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Split {
    /// Frames of a segment.
    pub segment: i64,
    /// Encoders at once.
    pub lanes: u32,
    /// Pictures stand alone: an encoder goes on with its next segment.
    pub alone: bool,
}
impl Split {
    /// How `total` frames are shared out among `lanes`. None: one encoder does them.
    pub fn of(s: &WriterSettings, lanes: u32, total: i64) -> Option<Split> {
        let alone = s.codec.is_prores() || s.all_intra;
        let segment = if alone {
            FEW
        } else {
            // whole groups of pictures
            let group = if s.gop_secs > 0.0 { ((s.gop_secs as f64 * s.rate.fps()).round() as i64).max(1) } else { 1 };
            let want = (SECONDS * s.rate.fps()).round() as i64;
            (want + group - 1) / group * group
        };
        // no more encoders than segments; transparency is a layer of its own in HEVC, with configurations of its own
        let lanes = lanes.min(((total + segment - 1) / segment.max(1)).clamp(0, 16) as u32);
        let layered = s.codec == VideoCodec::Hevc && s.alpha.is_some();
        // (the processor's encoders use all of it by themselves)
        (lanes > 1 && !layered && s.eyes.is_none() && !s.codec.is_soft()).then_some(Split { segment, lanes, alone })
    }
    pub fn segment_of(&self, frame: i64) -> i64 {
        frame.div_euclid(self.segment.max(1))
    }
    /// Which encoder a frame goes to.
    pub fn lane(&self, frame: i64) -> usize {
        self.segment_of(frame).rem_euclid(self.lanes.max(1) as i64) as usize
    }
    /// The number of a frame in the clock of its encoder, which has no gaps: what it does for a second is for a second of its own pictures.
    pub fn local(&self, frame: i64) -> i64 {
        let s = self.segment.max(1);
        frame.rem_euclid(s) + if self.alone { self.segment_of(frame).div_euclid(self.lanes.max(1) as i64) * s } else { 0 }
    }
    /// The order in which frames are made: a few for every encoder in turn, so that none of them waits. Every frame once, and those of a segment in
    /// their own order.
    pub fn order(&self, total: i64) -> Vec<i64> {
        if self.alone {
            return (0..total).collect();
        }
        let group = self.segment * self.lanes as i64;
        let mut out = Vec::with_capacity(total.max(0) as usize);
        for from in (0..total).step_by(group.max(1) as usize) {
            for b in (0..self.segment).step_by(BLOCK as usize) {
                for lane in 0..self.lanes as i64 {
                    let at = from + lane * self.segment + b;
                    out.extend((at..(at + BLOCK).min(from + (lane + 1) * self.segment)).filter(|n| *n < total));
                }
            }
        }
        out
    }
}
/// Encoders for H.264 and HEVC, and for ProRes, that this Mac has, by the name of its chip: a Max has two, an Ultra four, the others one.
pub fn engines() -> u32 {
    of_chip(&pn_base::sys::chip())
}
fn of_chip(name: &str) -> u32 {
    match name.rsplit(' ').next() {
        Some("Ultra") => 4,
        Some("Max") => 2,
        _ => 1,
    }
}
/// Access units of several encoders in the order of the movie. Those of one segment come in the order of decoding, from one encoder.
pub struct Stitch<T> {
    segment: i64,
    /// The segment that is written, and how many of it were.
    now: i64,
    done: i64,
    waiting: BTreeMap<i64, Vec<T>>,
}
impl<T> Stitch<T> {
    pub fn new(segment: i64) -> Stitch<T> {
        Stitch { segment: segment.max(1), now: 0, done: 0, waiting: BTreeMap::new() }
    }
    /// What can be written now, in order.
    pub fn take(&mut self, frame: i64, x: T) -> Vec<T> {
        let s = frame.div_euclid(self.segment);
        if s != self.now {
            self.waiting.entry(s).or_default().push(x);
            return vec![];
        }
        let mut out = vec![x];
        self.done += 1;
        while self.done == self.segment {
            (self.now, self.done) = (self.now + 1, 0);
            let Some(v) = self.waiting.remove(&self.now) else { break };
            self.done = v.len() as i64;
            out.extend(v);
        }
        out
    }
    /// Units that wait for others.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.waiting.values().map(Vec::len).sum()
    }
    /// The last segment may be shorter. An error when others lack frames: `frames` is how many the movie has.
    pub fn end(self, frames: i64) -> Result<(), String> {
        if !self.waiting.is_empty() || self.now * self.segment + self.done != frames {
            return Err(format!("segment {} of the movie has {} of its frames, and {} later ones wait for them", self.now, self.done, self.waiting.values().map(Vec::len).sum::<usize>()));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::FrameRate;
    #[test]
    fn every_frame_once_and_in_its_order() {
        for (segment, lanes, alone) in [(4i64, 2u32, true), (250, 2, false), (240, 4, false), (8, 3, false), (7, 2, false), (1, 2, false)] {
            let s = Split { segment, lanes, alone };
            for total in [0i64, 1, 5, 8, 99, 250, 251, 999, 1000, 4000] {
                let o = s.order(total);
                let mut sorted = o.clone();
                sorted.sort();
                assert_eq!(sorted, (0..total).collect::<Vec<_>>(), "{s:?} {total}");
                // those of a segment in their own order, and no more segments begun than there are encoders
                let mut open: BTreeMap<i64, i64> = BTreeMap::new();
                for n in o {
                    let g = s.segment_of(n);
                    assert!(open.insert(g, n).is_none_or(|l| l + 1 == n), "{s:?} {total}: {n}");
                    let end = ((g + 1) * segment).min(total);
                    if n + 1 == end {
                        open.remove(&g);
                    }
                    assert!(open.len() <= lanes as usize, "{s:?} {total}: {open:?}");
                    // an encoder has one of them at a time
                    let l: std::collections::BTreeSet<usize> = open.keys().map(|g| s.lane(g * segment)).collect();
                    assert_eq!(l.len(), open.len(), "{s:?} {total}");
                }
            }
        }
    }
    #[test]
    fn clocks_of_encoders_have_no_gaps() {
        for s in [Split { segment: 4, lanes: 3, alone: true }, Split { segment: 50, lanes: 2, alone: false }] {
            let mut at: BTreeMap<i64, i64> = BTreeMap::new();
            for n in s.order(600) {
                let key = if s.alone { s.lane(n) as i64 } else { s.segment_of(n) };
                let e = at.entry(key).or_insert(0);
                assert_eq!(s.local(n), *e, "{s:?}: {n}");
                *e += 1;
            }
        }
    }
    #[test]
    fn segments_are_whole_groups() {
        let s = |codec, gop, fps: i32| WriterSettings { codec, gop_secs: gop, rate: FrameRate::new(fps, 1), ..Default::default() };
        assert_eq!(Split::of(&s(VideoCodec::Hevc10, 1.0, 60), 2, 10_000), Some(Split { segment: 600, lanes: 2, alone: false }));
        assert_eq!(Split::of(&s(VideoCodec::H264, 3.0, 25), 4, 10_000), Some(Split { segment: 300, lanes: 4, alone: false }));
        assert_eq!(Split::of(&s(VideoCodec::H264, 0.0, 25), 2, 10_000), Some(Split { segment: 250, lanes: 2, alone: false }));
        assert_eq!(Split::of(&s(VideoCodec::Prores422Hq, 1.0, 25), 2, 10_000), Some(Split { segment: 4, lanes: 2, alone: true }));
        // one encoder, or no more than one segment: as it always was
        assert_eq!(Split::of(&s(VideoCodec::Hevc10, 1.0, 60), 1, 10_000), None);
        assert_eq!(Split::of(&s(VideoCodec::Hevc10, 1.0, 60), 2, 600), None);
        assert_eq!(Split::of(&s(VideoCodec::Hevc10, 1.0, 60), 4, 700).map(|s| s.lanes), Some(2), "no more encoders than segments");
        assert_eq!(Split::of(&WriterSettings { alpha: Some(true), ..s(VideoCodec::Hevc, 1.0, 60) }, 2, 10_000), None, "alpha is a layer of its own");
        assert_eq!([("Apple M4 Pro", 1), ("Apple M4 Max", 2), ("Apple M3 Ultra", 4), ("Apple M1", 1), ("", 1)].map(|(n, want)| of_chip(n) == want), [true; 5]);
    }
    #[test]
    fn what_comes_in_any_order_goes_in_one() {
        // decoding order inside of a segment is whatever the encoder says; segments of 5, 23 frames
        let mut rng = 7u64;
        let mut next = move |n: usize| { rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); (rng >> 33) as usize % n };
        for _ in 0..200 {
            let mut lanes: Vec<Vec<i64>> = (0..5).map(|s| [0i64, 4, 2, 1, 3].into_iter().map(|k| s * 5 + k).filter(|n| *n < 23).collect()).collect();
            let want: Vec<i64> = lanes.concat();
            let (mut st, mut got, mut most) = (Stitch::new(5), vec![], 0);
            while lanes.iter().any(|l| !l.is_empty()) {
                let k = next(5);
                if !lanes[k].is_empty() {
                    let n = lanes[k].remove(0);
                    got.extend(st.take(n, n));
                    most = most.max(st.held());
                }
            }
            assert_eq!(got, want);
            assert!(most < 23);
            st.end(23).unwrap();
        }
        // one that is missing is told
        let mut st = Stitch::new(5);
        (0..23i64).filter(|n| *n != 7).for_each(|n| drop(st.take(n, n)));
        assert!(st.end(23).unwrap_err().contains("segment 1"));
        let mut st = Stitch::new(5);
        (0..22i64).for_each(|n| drop(st.take(n, n)));
        assert!(st.end(23).is_err(), "the end is missing");
    }
}
