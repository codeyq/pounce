//! The pace of a cut: what is seen as shots, one after another, and of these the long ones, the short ones, jump cuts and what is shown twice.
use crate::model::*;
use crate::schemas;
use pn_base::*;
use std::sync::Arc;

/// What is seen without a cut: from here to there, one recording that goes on. Its clips, in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub from: Time,
    pub to: Time,
    pub clips: Vec<Id>,
    /// The time of its source at its first and behind its last instant, forwards or backwards.
    pub source: (Time, Time),
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pace {
    Long,
    Short,
    /// It goes on from the shot before with the same recording and the same framing, at another time of it.
    Jump,
    /// Some of it is seen in another shot too.
    Repeat,
}
impl Pace {
    pub const ALL: [Pace; 4] = [Pace::Long, Pace::Short, Pace::Jump, Pace::Repeat];
    pub const IDS: [&'static str; 4] = ["long", "short", "jump_cut", "repeated"];
    pub fn id(self) -> &'static str {
        Pace::IDS[self as usize]
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Limits {
    /// Longer than this is long; shorter than this is short.
    pub long: Time,
    pub short: Time,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Flagged {
    pub shot: usize,
    pub what: Pace,
    /// Of a repeated one: the other shot.
    pub with: Option<usize>,
}
/// Titles and adjustments lie over shots and are none.
fn is_shot(c: &Clip) -> bool {
    c.enabled && !matches!(c.kind, ClipKind::Title | ClipKind::Adjustment)
}
/// It is laid over what is below and lets it be seen: light that is mixed with it, half transparent, or smaller than half of the frame.
fn lies_over(c: &Clip) -> bool {
    let (s, l) = (schemas::clip_video(), c.local_time(c.start + c.dur / 2));
    let v = |id: &str| c.video.value(s, id, l);
    let zoom = v("zoom");
    v("blend")[0] > 0.5 || v("opacity")[0] < 50.0 || (zoom[0] * zoom[1]).abs() < 0.5
}
/// Where a finished master of a timeline is cut, and which shot each piece of it is: wherever what is seen is another clip, or has another one over it that lets it be seen (words, a
/// small picture). What is off or on a track that is not seen is not in it, and an adjustment is no cut.
pub fn master(s: &Sequence) -> Vec<(Time, Time, ClipRef)> {
    let tracks = shown(s);
    let is = |c: &Clip| c.enabled && c.kind != ClipKind::Adjustment;
    let mut at: Vec<Time> = tracks.iter().flat_map(|t| &t.clips).filter(|c| is(c)).flat_map(|c| [c.start, c.end()]).collect();
    at.sort_unstable();
    at.dedup();
    let mut out: Vec<(Time, Time, Vec<ClipRef>)> = vec![];
    let mut next = vec![0usize; tracks.len()];
    for w in at.windows(2) {
        // from above down to what covers the rest
        let mut here: Vec<ClipRef> = vec![];
        for (k, t) in tracks.iter().enumerate() {
            while t.clips.get(next[k]).is_some_and(|c| c.end() <= w[0]) {
                next[k] += 1
            }
            if let Some(c) = t.clips.get(next[k]).filter(|c| c.start <= w[0] && is(c)) {
                here.push(c.clone());
                if is_shot(c) && !lies_over(c) {
                    break;
                }
            }
        }
        match out.last_mut().filter(|l| l.1 == w[0] && l.2.len() == here.len() && l.2.iter().zip(&here).all(|(a, b)| Arc::ptr_eq(a, b))) {
            Some(l) => l.1 = w[1],
            None => out.push((w[0], w[1], here)),
        }
    }
    out.into_iter().filter_map(|(a, b, mut v)| Some((a, b, v.pop()?))).collect()
}
/// The tracks of pictures that are seen, the uppermost first.
fn shown(s: &Sequence) -> Vec<&TrackRef> {
    let solo = s.video.iter().any(|t| t.solo);
    s.video.iter().rev().filter(|t| !t.muted && (!solo || t.solo)).collect()
}
/// What is on top, cut by cut.
fn seen(s: &Sequence) -> Vec<(Time, Time, ClipRef)> {
    let tracks = shown(s);
    let mut at: Vec<Time> = tracks.iter().flat_map(|t| &t.clips).filter(|c| is_shot(c)).flat_map(|c| [c.start, c.end()]).collect();
    at.sort_unstable();
    at.dedup();
    let mut out: Vec<(Time, Time, ClipRef)> = vec![];
    // (every track is walked once)
    let mut next = vec![0usize; tracks.len()];
    for w in at.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mut top = None;
        for (k, t) in tracks.iter().enumerate() {
            while t.clips.get(next[k]).is_some_and(|c| c.end() <= a) {
                next[k] += 1
            }
            if let Some(c) = t.clips.get(next[k]).filter(|c| c.start <= a && is_shot(c)) {
                top = Some(c.clone());
                break;
            }
        }
        let Some(c) = top else { continue };
        match out.last_mut().filter(|l| l.1 == a && Arc::ptr_eq(&l.2, &c)) {
            Some(l) => l.1 = b,
            None => out.push((a, b, c)),
        }
    }
    out
}
fn same_thing(a: &Clip, b: &Clip) -> bool {
    a.has_source() && (a.kind, a.media, a.sequence, a.stream, a.angle) == (b.kind, b.media, b.sequence, b.stream, b.angle)
}
fn framing(c: &Clip, t: Time) -> [f32; 4] {
    let (s, l) = (schemas::clip_video(), c.local_time(t));
    let v = |id: &str| c.video.value(s, id, l);
    let (zoom, at) = (v("zoom"), v("position"));
    [zoom[0], zoom[1], at[0], at[1]]
}
/// The shots of a timeline, in order. `frame`: what one picture lasts in the source may be lost at a cut that shows on.
pub fn shots(s: &Sequence) -> Vec<Shot> {
    let fd = s.rate.frame_dur();
    let mut out: Vec<(Shot, ClipRef)> = vec![];
    for (a, b, c) in seen(s) {
        let source = (c.source_time(a), c.source_time(b - Time(1)));
        let goes_on = |(l, k): &(Shot, ClipRef)| {
            l.to == a && same_thing(k, &c) && framing(k, a - Time(1)) == framing(&c, a) && (k.reverse, k.freeze) == (c.reverse, c.freeze) && {
                let step = Time((fd.0 as f64 * c.speed_at(a).abs().max(0.01)) as i64);
                (source.0 - l.source.1).abs() <= step + Time(64) && !c.freeze
            }
        };
        match out.last_mut().filter(|l| goes_on(l)) {
            Some((l, k)) => {
                (l.to, l.source.1) = (b, source.1);
                if l.clips.last() != Some(&c.id) {
                    l.clips.push(c.id)
                }
                *k = c
            }
            None => out.push((Shot { from: a, to: b, clips: vec![c.id], source }, c)),
        }
    }
    out.into_iter().map(|x| x.0).collect()
}
/// What is remarkable about the pace, in order.
pub fn check(s: &Sequence, limits: Limits) -> (Vec<Shot>, Vec<Flagged>) {
    let v = shots(s);
    let mut out = vec![];
    let clip = |i: usize, last: bool| s.clip(*if last { v[i].clips.last() } else { v[i].clips.first() }.unwrap_or(&0));
    let range = |x: &Shot| (x.source.0.min(x.source.1), x.source.0.max(x.source.1));
    // (those of one recording are compared with each other)
    let mut of: std::collections::HashMap<(u8, Id, Id, u32, u32), Vec<usize>> = Default::default();
    for i in 0..v.len() {
        if let Some(c) = clip(i, false).filter(|c| c.has_source() && !c.freeze) {
            of.entry((c.kind as u8, c.media, c.sequence, c.stream, c.angle)).or_default().push(i)
        }
    }
    let mut twice: Vec<Option<usize>> = vec![None; v.len()];
    for list in of.values() {
        for (k, i) in list.iter().enumerate() {
            for j in &list[k + 1..] {
                let ((a, b), (x, y)) = (range(&v[*i]), range(&v[*j]));
                // (a frame at an edge is none)
                if b.min(y) - a.max(x) > s.rate.frame_dur() {
                    twice[*i].get_or_insert(*j);
                    twice[*j].get_or_insert(*i);
                }
            }
        }
    }
    for (i, x) in v.iter().enumerate() {
        let len = x.to - x.from;
        if len > limits.long {
            out.push(Flagged { shot: i, what: Pace::Long, with: None })
        }
        if len < limits.short {
            out.push(Flagged { shot: i, what: Pace::Short, with: None })
        }
        let jump = i > 0 && v[i - 1].to == x.from && clip(i - 1, true).zip(clip(i, false)).is_some_and(|(a, b)| {
            let (f, g) = (framing(a, x.from - Time(1)), framing(b, x.from));
            // a sixth closer or wider is another shot; so is what stands elsewhere
            let near = |p: f32, q: f32| (p - q).abs() <= 0.15 * p.abs().max(q.abs()).max(1e-6);
            same_thing(a, b) && near(f[0], g[0]) && near(f[1], g[1]) && (f[2] - g[2]).hypot(f[3] - g[3]) < 0.05 * s.width as f32
        });
        if jump {
            out.push(Flagged { shot: i, what: Pace::Jump, with: Some(i - 1) })
        }
        if let Some(j) = twice[i] {
            out.push(Flagged { shot: i, what: Pace::Repeat, with: Some(j) })
        }
    }
    (v, out)
}
