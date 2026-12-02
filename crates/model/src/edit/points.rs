//! Three- and four-point editing: any marks of source and timeline become a placement; marks of the sound that are not those of the picture.
use super::primitives::{trim_head, trim_tail, unscale};
use super::source::{Plan, SLOP, Want, plan};
use super::transaction::{Ed, Tr, in_place, tx};
use super::{PlaceMode, Placed, SourceSpec};
use crate::model::*;
use pn_base::*;

/// Marks of the timeline that an edit goes between. Where there is none the playhead counts.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Range {
    pub start: Option<Time>,
    pub end: Option<Time>,
    /// Marks of the sound, where they are not those of the picture.
    pub sound_start: Option<Time>,
    pub sound_end: Option<Time>,
}
/// What becomes of four points that do not agree: one of them is left out, or the speed makes them agree.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum FourPoint {
    /// Not decided: the edit is refused with the two lengths.
    #[default]
    Ask,
    Fit,
    /// Back-timed: the ends meet.
    IgnoreSourceIn,
    IgnoreSourceOut,
    /// Back-timed: the ends meet.
    IgnoreRangeIn,
    IgnoreRangeOut,
}
/// How it begins when four points do not agree (what asks a person looks for it).
pub const DISAGREE: &str = "four points do not agree: ";

/// Places a source between the marks: three points decide, the fourth follows. Out points without an in point are met (back-timing); four points
/// that do not agree are `four`.
#[allow(clippy::too_many_arguments)]
pub fn place_range(
    p: &mut Project,
    seq: Id,
    src: &SourceSpec,
    mode: PlaceMode,
    playhead: Time,
    range: Range,
    four: FourPoint,
    video_track: Option<Id>,
    audio_track: Option<Id>,
) -> Result<Placed> {
    super::place::apart(p, seq, src, |p| {
        tx(p, seq, |e| {
            let mark = |t: Option<Time>| t.map(|t| e.snap(t));
            let (a, b) = (mark(range.start), mark(range.end));
            if let (Some(a), Some(b)) = (a, b) {
                ensure!(a < b, "the timeline range must be longer than 0");
            }
            let sound = (mark(range.sound_start), mark(range.sound_end));
            let mut src = heard(src);
            // only what has a length of its own has an out point
            let ends = src.src_in.is_some() && src.src_out.is_some();
            let natural = |e: &Ed, s: &SourceSpec| -> Result<Time> { Ok(plan(e, s, Want::Natural)?.clip.dur) };
            let (at, want) = match (a, b) {
                (Some(a), Some(b)) if mode == PlaceMode::FitToFill => (a, Want::Fit(b - a)),
                (Some(a), Some(b)) => {
                    let fill = b - a;
                    let own = if ends && plan(e, &src, Want::Natural)?.ends { Some(natural(e, &src)?) } else { None };
                    match (own, four) {
                        (Some(d), _) if d == fill => (a, Want::Natural),
                        (None, _) => (a, Want::Exactly(fill)),
                        (Some(d), FourPoint::Ask) => {
                            let n = |t: Time| e.s.rate.to_frame_round(t);
                            bail!("{DISAGREE}the source is {} frames long, the range {}; fit the speed, or leave one of the four points out", n(d), n(fill))
                        }
                        (_, FourPoint::Fit) => (a, Want::Fit(fill)),
                        (_, FourPoint::IgnoreSourceIn) => {
                            src.src_in = None;
                            (a, Want::Exactly(fill))
                        }
                        (_, FourPoint::IgnoreSourceOut) => {
                            src.src_out = None;
                            (a, Want::Exactly(fill))
                        }
                        (Some(d), FourPoint::IgnoreRangeIn) => (b - d, Want::Natural),
                        (Some(_), FourPoint::IgnoreRangeOut) => (a, Want::Natural),
                    }
                }
                (Some(a), None) => (a, Want::Natural),
                // back-timed: it ends at the mark
                (None, Some(b)) => (b - natural(e, &src)?, Want::Natural),
                (None, None) => (playhead, Want::Natural),
            };
            ensure!(mode != PlaceMode::FitToFill || matches!(want, Want::Fit(_)), "fit to fill needs a timeline range");
            e.place_at(&src, mode, at, video_track, audio_track, want, sound)
        })
    })
}
/// A source of which only the sound is wanted has the marks of its sound.
pub(super) fn heard(s: &SourceSpec) -> SourceSpec {
    let mut s = s.clone();
    if !s.want_video {
        (s.src_in, s.src_out) = (s.sound_in.or(s.src_in), s.sound_out.or(s.src_out));
        (s.sound_in, s.sound_out) = (None, None);
    }
    s
}
/// d / speed, also of what lies before.
fn unscaled(d: Time, speed: f64) -> Time {
    if d.0 < 0 { -unscale(-d, speed) } else { unscale(d, speed) }
}
impl Ed<'_> {
    /// How much later (earlier) than the picture the sound begins and ends: by the marks of the timeline, else by those of the source.
    pub(super) fn sound_edges(&self, s: &SourceSpec, plan: &Plan, at: Time, range: (Option<Time>, Option<Time>)) -> Result<(Time, Time)> {
        if plan.video.is_none() || plan.audio.is_empty() {
            return Ok(Default::default());
        }
        let c = &plan.clip;
        let (x, y) = c.source_range();
        let later = |t: Option<Time>, of: Time| t.map_or(Time::ZERO, |t| unscaled(t - of, c.speed));
        let (first, last) = if c.reverse { (-later(s.sound_out, y), -later(s.sound_in, x)) } else { (later(s.sound_in, x), later(s.sound_out, y)) };
        let head = range.0.map_or(self.snap(first), |t| t - at);
        let tail = range.1.map_or(self.snap(last), |t| t - at - c.dur);
        ensure!(c.dur + tail > head, "the marks of the sound leave nothing of it");
        // what its media has
        let (before, after) = super::source::Src::of(self.p, c, Some(TrackKind::Audio)).room(c, SLOP);
        let n = |t: Time| self.s.rate.to_frame_round(t);
        ensure!(-head <= before, "not enough sound in '{}' before the picture: {} frames needed, {} available", c.name, n(-head), n(before));
        ensure!(tail <= after, "not enough sound in '{}' behind the picture: {} frames needed, {} available", c.name, n(tail), n(after));
        Ok((head, tail))
    }
    /// The edges of a sound clip that lies under its picture.
    pub(super) fn split_sound(&self, tr: Tr, c: &mut Clip, (head, tail): (Time, Time)) {
        let src = self.src(tr, c);
        if tail.0 != 0 {
            trim_tail(c, tail, &src);
        }
        if head.0 != 0 {
            trim_head(c, head, &src);
        }
    }
}
/// The track that a track of a source lands on: `source` counts from 1 (V1, A1). None: on none.
pub fn set_destination(p: &mut Project, seq: Id, track: Id, source: u32) -> Result<()> {
    in_place(p, seq, |e| {
        let tr = e.track(track)?;
        ensure!(tr.0 != TrackKind::Subtitle, "a subtitle track is no destination of a source");
        ensure!(source <= 64, "a source has at most 64 tracks of a kind");
        for i in 0..e.s.list(tr.0).len() {
            if e.s.list(tr.0)[i].source == source && source != 0 {
                e.tm(Tr(tr.0, i)).source = 0;
            }
        }
        e.tm(tr).source = source;
        Ok(())
    })
}
impl Ed<'_> {
    /// Somebody said where tracks of sources land.
    pub(super) fn patched(&self, kind: TrackKind) -> bool {
        self.s.list(kind).iter().any(|t| t.source != 0)
    }
    /// Where the n-th track of a source lands.
    pub(super) fn destination(&self, kind: TrackKind, n: u32) -> Result<Option<Tr>> {
        let Some(i) = self.s.list(kind).iter().position(|t| t.source == n) else { return Ok(None) };
        self.unlocked(Tr(kind, i))?;
        Ok(Some(Tr(kind, i)))
    }
}
