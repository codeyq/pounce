//! External mattes: the key of a node that is the picture of another medium ("media:7" in its parameters, as the picture of a transition is). An item and not a
//! file: it is found again, archived and counted as used like every other.
use crate::model::*;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A medium whose pictures are mattes of another one.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Attached {
    pub media: Id,
    /// What of its picture is the matte: `CHANNELS`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// Frames of the matte that come before the first frame of what it is of, in place of what both timecodes say; None: by timecode, else from the first frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
}
/// By what a matte lies beside what it is of.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum By {
    /// A number of frames that was given.
    Offset,
    /// Both clocks (timecodes), also over midnight.
    Timecode,
    /// The numbers of numbered pictures of both, where they have some in common.
    Numbers,
    /// From the first frame of both.
    First,
}
impl By {
    pub fn id(self) -> &'static str {
        match self {
            By::Offset => "offset",
            By::Timecode => "timecode",
            By::Numbers => "numbers",
            By::First => "first_frame",
        }
    }
}
/// The clock goes round once a day: 24 hours of labels at a rate (SMPTE ST 12-1: 2 labels of every minute but each tenth are dropped at 30, 4 at 60).
fn day(rate: FrameRate, drop: bool) -> Time {
    let n = rate.nominal();
    let dropped = if drop { n / 15 * 54 * 24 } else { 0 };
    rate.from_frame(n * 86_400 - dropped)
}
impl MediaItem {
    /// The time of day of its first picture: what its recording says, or what a person gave it. The numbers of numbered pictures are no clock.
    pub fn clock(&self) -> Option<Time> {
        let r = self.tc_rate()?;
        let n = self.info.start_tc?;
        let said = self.info.meta.get("timecode").is_some_and(|t| r.parse_timecode(t).is_some());
        if self.info.container == "image_sequence" && self.decode.start_tc.is_none() && !said {
            return None;
        }
        Some(r.from_frame(n))
    }
    /// The number of the first of numbered pictures, and how many there are.
    fn numbers(&self) -> Option<(i64, i64)> {
        let n = |k: &str| self.info.meta.get(k).and_then(|x| x.parse::<i64>().ok());
        (self.info.container == "image_sequence").then(|| Some((n("sequence.first")?, n("sequence.last")? + 1)))?
    }
    /// How a matte of it lies beside it: by what, and how much later in the matte a moment of it is.
    pub fn matte_by(&self, a: &Attached, matte: &MediaItem) -> (By, Time) {
        let rate = |m: &MediaItem| m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0);
        if let (Some(n), Some(r)) = (a.offset, rate(matte)) {
            return (By::Offset, r.from_frame(n));
        }
        if let (Some(x), Some(y)) = (self.clock(), matte.clock()) {
            let (d, day) = (x - y, day(self.tc_rate().unwrap_or_default(), self.info.drop_frame));
            // the nearer way round the clock
            let d = if d.0 * 2 > day.0 { d - day } else if d.0 * 2 < -day.0 { d + day } else { d };
            return (By::Timecode, d);
        }
        if let (Some((a0, a1)), Some((b0, b1)), Some(r)) = (self.numbers(), matte.numbers(), rate(self)) {
            if rate(matte) == Some(r) && self.clock().is_none() && matte.clock().is_none() && a0 < b1 && b0 < a1 {
                return (By::Numbers, r.from_frame(a0 - b0));
            }
        }
        (By::First, Time::ZERO)
    }
    /// Where a matte of it stands at a time of it.
    pub fn matte_time(&self, a: &Attached, matte: &MediaItem, t: Time) -> Time {
        t + self.matte_by(a, matte).1
    }
    /// The k-th matte of it, from 1.
    pub fn attached(&self, k: usize) -> Option<&Attached> {
        self.mattes.get(k.checked_sub(1)?)
    }
}

/// The medium whose picture an effect is given beside that of its clip.
pub fn second(f: &Effect) -> Option<Id> {
    if !f.kind.starts_with(crate::plugins::OFX) {
        return None;
    }
    let s = f.params.text(crate::plugins::SECOND).trim();
    s.strip_prefix("media:").unwrap_or(s).parse().ok().filter(|i| *i != 0)
}
pub fn set_second(f: &mut Effect, id: Option<Id>) {
    match id {
        Some(i) => f.params.set_text(crate::plugins::SECOND, &format!("media:{i}")),
        None => f.params.reset(crate::plugins::SECOND),
    }
}
/// What a node says where its matte has no picture: before the first one or behind the last one.
pub const BEYOND: &str = "an external matte has no picture at this moment (it begins later or ends earlier than its clip): its node keys nothing here";
/// The times of the clip that shows the matte `m` of a node beside `c`: how much later in it each moment is (`offset`: frames of the node).
pub fn beside(p: &Project, c: &Clip, m: &MediaItem, offset: i64) -> Clip {
    let fd = m.info.video.first().filter(|v| v.rate.fps() > 0.0).map_or(Time::ZERO, |v| v.rate.frame_dur());
    let mut by = fd * offset;
    // attached to what the clip shows: by both timecodes
    if c.kind == ClipKind::Media {
        if let Some((own, a)) = p.media.get(&c.media).and_then(|o| Some((o, o.mattes.iter().find(|a| a.media == m.id)?))) {
            by += own.matte_time(a, m, Time::ZERO)
        }
    }
    let mut k = Clip { kind: ClipKind::Media, media: m.id, stream: 0, takes: vec![], fx: vec![], grade: None, versions: vec![], group: 0, head: None, tail: None, ..c.clone() };
    if c.is_nested() || c.kind == ClipKind::Media {
        k.src_in += by
    } else {
        (k.src_in, k.speed, k.freeze, k.reverse) = (by, 1.0, false, false)
    }
    if k.remap.len() > 1 {
        k.remap.iter_mut().for_each(|p| p.src += by)
    }
    k
}
/// Where a clip on a track has no picture of the external mattes of its nodes: (node, matte, frames, the first of them on the timeline).
pub fn beyond(p: &Project, rate: FrameRate, c: &Clip) -> Vec<(Id, Id, i64, Time)> {
    let mut out = vec![];
    let s = crate::schemas::node();
    for n in c.own_grade().iter().flat_map(|g| &g.nodes).filter(|n| n.enabled) {
        let Some(m) = matte(n).and_then(|id| p.media.get(&id)).filter(|m| m.info.has_video() && !m.offline && !m.info.is_still()) else { continue };
        let k = beside(p, c, m, n.params.i(s, crate::schemas::np::MATTE_OFFSET, c.key_origin) as i64);
        let frames = rate.to_frame(c.dur).max(1);
        let step = (frames / 4000).max(1);
        let (mut count, mut first) = (0, None);
        for f in (0..frames).step_by(step as usize) {
            let t = c.start + rate.from_frame(f);
            if p.shown(&k, TrackKind::Video, t).held != crate::shown::Held::No {
                count += step;
                first.get_or_insert(t);
            }
        }
        if let Some(t) = first {
            out.push((n.id, m.id, count.min(frames), t))
        }
    }
    out
}
/// Parameter of `schemas::node()`.
pub const MATTE: &str = "matte";
/// What of its picture is the key, by index of `matte_channel`.
pub const CHANNELS: &[&str] = &["luma", "alpha", "red", "green", "blue"];

/// The medium of a node's key.
pub fn matte(n: &Node) -> Option<Id> {
    if n.kind != NodeType::Corrector {
        return None;
    }
    let s = n.params.text(MATTE).trim();
    s.strip_prefix("media:").unwrap_or(s).parse().ok().filter(|i| *i != 0)
}
pub fn set_matte(n: &mut Node, id: Option<Id>) {
    match id {
        Some(i) => n.params.set_text(MATTE, &format!("media:{i}")),
        None => n.params.reset(MATTE),
    }
}
pub fn of_grade(g: &Grade) -> impl Iterator<Item = Id> + '_ {
    g.nodes.iter().filter_map(matte)
}
/// Of the grade that is in use and of its versions.
pub fn of_clip(c: &Clip) -> impl Iterator<Item = Id> + '_ {
    c.grade.iter().chain(&c.versions).flat_map(|g| of_grade(g))
}
/// Every matte gets another id; None takes it away. A grade without one is left alone.
pub fn map(g: &mut Arc<Grade>, to: &mut dyn FnMut(Id) -> Option<Id>) {
    if of_grade(g).next().is_none() {
        return;
    }
    for n in &mut Arc::make_mut(g).nodes {
        if let Some(i) = matte(n) {
            let x = to(i);
            if x != Some(i) {
                set_matte(n, x)
            }
        }
    }
}
/// A grade that goes where the media of its project are not.
pub fn without(g: &mut Grade) -> usize {
    let had = of_grade(g).count();
    g.nodes.iter_mut().filter(|n| matte(n).is_some()).for_each(|n| set_matte(n, None));
    had
}
