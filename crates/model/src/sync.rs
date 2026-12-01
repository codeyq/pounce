//! Whether linked clips lie as they were shot, where that can be known: both show the same recording (or the same timeline) at the same constant
//! speed and in the same direction, or along the same ramp.
use crate::model::*;
use pn_base::*;
use std::collections::HashMap;

/// Where on the timeline the content of a clip has its time 0, and what has to be equal for that to be compared. None: it does not run evenly.
pub fn zero(c: &Clip) -> Option<(Time, f64)> {
    if !c.has_source() || c.freeze {
        return None;
    }
    if c.remap.len() > 1 {
        return Some((c.start - c.key_origin, f64::NAN));
    }
    let k = c.speed.abs();
    if k < 1e-9 {
        return None;
    }
    let by = c.src_in.mul_f64(1.0 / k);
    Some(if c.reverse { (c.end() + by, -k) } else { (c.start - by, k) })
}
/// How much later the content of `b` lies than that of `a` (< 0: earlier). None where that cannot be known.
pub fn offset(a: &Clip, b: &Clip) -> Option<Time> {
    let same = (a.kind, a.media, a.sequence) == (b.kind, b.media, b.sequence) && (a.media != 0 || a.sequence != 0);
    let ((x, u), (y, v)) = (zero(a).filter(|_| same)?, zero(b)?);
    let ramp = |c: &Clip| c.remap.len() > 1;
    let alike = if ramp(a) || ramp(b) { a.remap == b.remap } else { u == v };
    alike.then_some(y - x)
}
/// A clip that lies out of sync with the one it is linked to.
#[derive(Clone, Debug, PartialEq)]
pub struct Off {
    pub clip: Id,
    /// The track it lies on.
    pub on: Id,
    pub with: Id,
    /// Frames of the timeline: > 0 later than the other one.
    pub frames: i64,
}
/// Sounds whose content does not lie with that of the picture they are linked to, half a frame or more apart; without a picture against the sound of
/// another track. Of several pictures of one recording in a link (one that was cut) the nearest counts.
pub fn off(s: &Sequence) -> Vec<Off> {
    // what a sound is held against, with its track
    let mut first: HashMap<(Id, Id, Id), Vec<(Id, &ClipRef)>> = HashMap::new();
    let mut out = vec![];
    // pictures come before sounds
    for t in s.tracks().filter(|t| t.kind != TrackKind::Subtitle) {
        for c in t.clips.iter().filter(|c| c.link != 0 && c.has_source()) {
            let of = first.entry((c.link, c.media, c.sequence)).or_default();
            if t.kind == TrackKind::Video {
                of.push((t.id, c));
                continue;
            }
            let n = of.iter().filter(|x| x.0 != t.id).filter_map(|(_, x)| Some((s.rate.to_frame_round(offset(x, c)?), x.id))).min_by_key(|x| x.0.abs());
            if let Some((frames, with)) = n.filter(|n| n.0 != 0) {
                out.push(Off { clip: c.id, on: t.id, with, frames });
            }
            // the first sound of a link without a picture
            if of.is_empty() || of.iter().all(|x| x.0 == t.id) {
                of.push((t.id, c));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn known_and_unknown() {
        let f = |n: i64| FrameRate::new(24, 1).from_frame(n);
        let a = Clip { id: 1, link: 9, media: 7, start: f(100), dur: f(48), src_in: f(24), ..Default::default() };
        let b = Clip { id: 2, ..a.clone() };
        assert_eq!(offset(&a, &b), Some(Time::ZERO));
        // a J cut is in sync, what was moved or slipped is not
        assert_eq!(offset(&a, &Clip { start: f(90), dur: f(58), src_in: f(14), ..b.clone() }), Some(Time::ZERO));
        assert_eq!(offset(&a, &Clip { start: f(110), ..b.clone() }), Some(f(10)));
        assert_eq!(offset(&a, &Clip { src_in: f(34), ..b.clone() }), Some(f(-10)));
        let fast = Clip { speed: 2.0, ..a.clone() };
        assert_eq!(offset(&fast, &Clip { start: f(110), src_in: f(44), id: 2, ..fast.clone() }), Some(Time::ZERO));
        let back = Clip { reverse: true, ..a.clone() };
        assert_eq!(offset(&back, &Clip { dur: f(38), src_in: f(34), ..back.clone() }), Some(Time::ZERO));
        for (x, why) in [
            (Clip { media: 8, ..b.clone() }, "other media"),
            (Clip { speed: 2.0, ..b.clone() }, "other speed"),
            (Clip { reverse: true, ..b.clone() }, "other direction"),
            (Clip { freeze: true, ..b.clone() }, "one picture"),
            (Clip { kind: ClipKind::Title, media: 0, ..b.clone() }, "no recording"),
        ] {
            assert_eq!(offset(&a, &x), None, "{why}");
        }
        let track = |id, kind, clips: Vec<Clip>| Arc::new(Track { id, kind, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
        // two sounds of one picture, one of them moved; a link that holds two pairs
        let c = |id: Id, start: i64, src: i64| Clip { id, start: f(start), src_in: f(src), ..a.clone() };
        let s = Sequence {
            rate: FrameRate::new(24, 1),
            video: vec![track(1, TrackKind::Video, vec![c(1, 100, 24), c(5, 200, 300)])],
            audio: vec![track(2, TrackKind::Audio, vec![c(2, 100, 24), c(6, 200, 300)]), track(3, TrackKind::Audio, vec![c(3, 103, 24)])],
            ..Default::default()
        };
        assert_eq!(off(&s), [Off { clip: 3, on: 3, with: 1, frames: 3 }]);
        // sounds without a picture: against another track, never against the other part on their own
        let s = Sequence { video: vec![], audio: vec![track(2, TrackKind::Audio, vec![c(2, 100, 24), c(6, 200, 300)]), track(3, TrackKind::Audio, vec![c(3, 103, 24)])], ..s };
        assert_eq!(off(&s), [Off { clip: 3, on: 3, with: 2, frames: 3 }]);
    }
}
