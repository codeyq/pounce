//! What a clip shows at a moment: the source time with its limits, the frame there, its neighbour and how much of it. Picture, sound
//! and analysis ask the same question here, so that they cannot answer it differently.
use crate::model::*;
use pn_base::*;

/// Beyond the source: picture holds the first or last frame, sound is silent.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Held {
    #[default]
    No,
    Before,
    After,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Shown {
    /// Source time, always inside the source.
    pub t: Time,
    pub held: Held,
    /// Signed source seconds per second; 0 = a still moment.
    pub speed: f64,
}
/// Where the frames of a source lie, by their own time stamps.
pub trait FrameTimes {
    fn count(&self) -> i64;
    /// The frame on screen at t.
    fn at(&self, t: Time) -> i64;
    fn start(&self, frame: i64) -> Time;
}
/// Frames at a constant rate from 0 on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Even {
    pub rate: FrameRate,
    pub count: i64,
}
impl FrameTimes for Even {
    fn count(&self) -> i64 {
        self.count
    }
    fn at(&self, t: Time) -> i64 {
        self.rate.to_frame(t)
    }
    fn start(&self, frame: i64) -> Time {
        self.rate.from_frame(frame)
    }
}
/// `frame` with `weight` of `other` over it (0 = `frame` alone; then `other` may be the same).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Mix {
    pub frame: i64,
    pub other: i64,
    pub weight: f64,
}
impl Shown {
    pub fn frame(&self, f: &impl FrameTimes) -> i64 {
        f.at(self.t).clamp(0, (f.count() - 1).max(0))
    }
    /// The frame k further on in the source, None beyond its ends.
    pub fn near(&self, f: &impl FrameTimes, k: i64) -> Option<i64> {
        Some(self.frame(f) + k).filter(|i| (0..f.count()).contains(i))
    }
    /// The two frames around the moment in the direction of play. The weight grows from 0 at the frame's first instant; played
    /// backwards that is its end, so a reversed clip is the mirror of the forward one.
    pub fn mix(&self, f: &impl FrameTimes) -> Mix {
        let frame = self.frame(f);
        let alone = Mix { frame, other: frame, weight: 0.0 };
        if self.held != Held::No || self.speed == 0.0 {
            return alone;
        }
        let back = self.speed < 0.0;
        let Some(other) = self.near(f, if back { -1 } else { 1 }) else { return alone };
        let (a, b) = (f.start(frame), f.start(frame + 1));
        if b <= a {
            return alone;
        }
        let gone = if back { b - Time(1) - self.t } else { self.t - a };
        Mix { frame, other, weight: (gone.0 as f64 / (b - a).0 as f64).clamp(0.0, 1.0) }
    }
}
impl Sequence {
    /// The frames a nested use of this timeline can show.
    pub fn frames(&self) -> Even {
        Even { rate: self.rate, count: self.frame_count() }
    }
}
impl Project {
    /// What `c`, on a track of this kind, shows at timeline time `tl` (also outside the clip, as transitions need it).
    pub fn shown(&self, c: &Clip, kind: TrackKind, tl: Time) -> Shown {
        let t = c.source_time(tl);
        let speed = if c.has_source() { c.speed_at(tl) } else { 0.0 };
        if !c.has_source() {
            return Shown { t: t.max(Time::ZERO), held: Held::No, speed };
        }
        let src = crate::edit::Src::of(self, c, Some(kind));
        if src.still {
            return Shown { t: Time::ZERO, held: Held::No, speed: 0.0 };
        }
        // (a subclip begins where it begins)
        let held = match src.end {
            _ if t < src.start => Held::Before,
            Some(end) if t >= end => Held::After,
            _ => Held::No,
        };
        let last = src.end.map_or(Time::MAX, |end| (end - Time(1)).max(src.start));
        Shown { t: t.clamp(src.start, last), held, speed }
    }
}
