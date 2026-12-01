//! Reading a track the way sequential formats describe it: clips, the gaps between them, and the transitions over the cuts.
use pn_base::*;
use pn_model::*;

pub(crate) enum Piece<'a> {
    Gap { start: Time, dur: Time },
    Clip(usize, &'a Clip),
}
/// Clips and gaps from time zero on.
pub(crate) fn pieces(t: &Track) -> Vec<Piece<'_>> {
    let mut out = vec![];
    let mut at = Time::ZERO;
    for (i, c) in t.clips.iter().enumerate() {
        if c.start > at {
            out.push(Piece::Gap { start: at, dur: c.start - at });
        }
        out.push(Piece::Clip(i, c));
        at = c.end();
    }
    out
}
/// A transition that plays, with the clips it joins (indices into the track).
pub(crate) struct Joint<'a> {
    pub at: Time,
    pub before: Time,
    pub after: Time,
    pub tr: &'a Transition,
    pub left: Option<usize>,
    pub right: Option<usize>,
}
impl Joint<'_> {
    pub fn start(&self) -> Time {
        self.at - self.before
    }
    pub fn end(&self) -> Time {
        self.at + self.after
    }
}
/// In order of time. A tail transition next to another clip does not play and is not listed, nor is one that is switched off.
pub(crate) fn joints(t: &Track) -> Vec<Joint<'_>> {
    let mut out = vec![];
    for (i, c) in t.clips.iter().enumerate() {
        if let Some(tr) = c.head.as_ref().filter(|h| h.dur.0 > 0 && !h.off) {
            let left = t.adjacent_prev(i).map(|_| i - 1);
            let before = if left.is_some() { tr.dur.mul_f64(tr.align as f64) } else { Time::ZERO };
            out.push(Joint { at: c.start, before, after: tr.dur - before, tr, left, right: Some(i) });
        }
        if let Some(tr) = c.tail.as_ref().filter(|x| x.dur.0 > 0 && !x.off && t.adjacent_next(i).is_none()) {
            out.push(Joint { at: c.end(), before: tr.dur, after: Time::ZERO, tr, left: Some(i), right: None });
        }
    }
    out
}
/// Frames before and after the cut; the two always add up to the rounded length.
pub(crate) fn joint_frames(j: &Joint, rate: FrameRate) -> (i64, i64) {
    let n = rate.to_frame_round(j.tr.dur);
    // the frames that are shown: of an odd number around a cut the smaller half lies before it
    let before = rate.to_frame(j.before + rate.frame_dur() / 100).clamp(0, n);
    (before, n - before)
}
/// "V1 'name' 01:00:00:00": where in the timeline something is.
pub(crate) fn place(s: &Sequence, t: &Track, c: &Clip) -> String {
    format!("{} '{}' {}", s.track_label(t.id), c.name, crate::clock::Clock::of(s).label(s.rate.to_frame_round(c.start)))
}
/// A timeline and everything nested in it, each once, the outermost first.
pub(crate) fn timelines(p: &Project, seq: Id) -> Vec<&Sequence> {
    let mut out: Vec<&Sequence> = vec![];
    let mut todo = vec![seq];
    while let Some(id) = todo.pop() {
        let Some(s) = p.seq(id).filter(|s| out.iter().all(|o| o.id != s.id)) else { continue };
        out.push(s);
        todo.extend(s.tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.sequence));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn gaps_and_joints() {
        let sec = |n: i64| Time::SECOND * n;
        let tr = |d: i64, align| Some(Transition { dur: sec(d), align, ..Default::default() });
        let clip = |start, dur| Clip { start: sec(start), dur: sec(dur), ..Default::default() };
        let t = Track {
            clips: [
                Clip { head: tr(1, 0.5), tail: tr(1, 0.0), ..clip(1, 3) },
                Clip { head: tr(2, 0.25), ..clip(4, 4) },
                Clip { tail: tr(1, 0.0), ..clip(10, 2) },
            ]
            .into_iter()
            .map(Arc::new)
            .collect(),
            ..Default::default()
        };
        let gaps: Vec<(i64, i64)> = pieces(&t)
            .iter()
            .filter_map(|p| if let Piece::Gap { start, dur } = p { Some((start.0 / FLICKS, dur.0 / FLICKS)) } else { None })
            .collect();
        assert_eq!(gaps, [(0, 1), (8, 2)]);
        let j: Vec<_> = joints(&t).iter().map(|j| (j.start().secs(), j.end().secs(), j.left, j.right)).collect();
        assert_eq!(j, [(1.0, 2.0, None, Some(0)), (3.5, 5.5, Some(0), Some(1)), (11.0, 12.0, Some(2), None)]);
    }
}
