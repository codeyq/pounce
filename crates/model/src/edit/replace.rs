//! Another source in the slot of a clip: place, length and links stay, and everything that is chosen to stay.
use super::source::{Plan, SLOP, Want, plan};
use super::transaction::{Ed, Sel, Tr, in_place};
use super::primitives::{trim_head, trim_tail};
use super::{Placed, SourceSpec};
use crate::model::*;
use crate::params::ParamSet;
use pn_base::*;

/// Which source frames come into the slot.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum ReplaceAlign {
    /// The source range begins at the head of the slot.
    #[default]
    Head,
    /// It ends at the tail.
    Tail,
    /// Source time `source` is seen at timeline time `at`, which lies in the slot.
    Sync { at: Time, source: Time },
    /// The whole source range, at the speed that fills the slot.
    Fit,
}
/// What of the old clip the new one takes over.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ReplaceKeep {
    /// Grade, its versions and its group.
    pub grade: bool,
    /// Effects on the picture.
    pub fx: bool,
    /// Position, zoom, crop, opacity …
    pub transform: bool,
    /// Volume, pan, channels and effects on the sound.
    pub audio: bool,
    /// Constant speed and direction; else the speed of the source (normal).
    pub speed: bool,
}
impl Default for ReplaceKeep {
    fn default() -> Self {
        ReplaceKeep { grade: true, fx: true, transform: true, audio: true, speed: false }
    }
}
impl ReplaceKeep {
    fn apply(&self, c: &mut Clip) {
        if !self.grade {
            (c.grade, c.group) = (None, 0);
            c.versions.clear();
        }
        if !self.fx {
            c.fx.clear();
        }
        if !self.transform {
            c.video = ParamSet::default();
        }
        if !self.audio {
            c.audio = ParamSet::default();
            c.afx.clear();
            c.channel_mode = 0;
            c.channel_order = vec![];
        }
    }
}

impl Ed<'_> {
    /// Puts a planned source into the slot of a clip; the sound of its linked partners is replaced with it.
    pub(crate) fn refill(&mut self, tr: Tr, i: usize, plan: Plan, keep: &ReplaceKeep) -> Result<Placed> {
        let old = self.c(tr, i).clone();
        let on_video = tr.0 == TrackKind::Video;
        ensure!(!on_video || plan.video.is_some(), "'{}' has no video to replace '{}' with", plan.clip.name, old.name);
        let mut out = Placed { start: old.start, end: old.end(), ..Default::default() };
        let swap = |c: &mut Clip, stream: u32| {
            let n = plan.clip.clone();
            *c = Clip {
                kind: n.kind,
                media: n.media,
                sequence: n.sequence,
                comp: n.comp,
                runs: n.runs,
                stream,
                // how the former source was read says nothing of this one
                input: Default::default(),
                angle: 0,
                // what a multicam clip says of the grades of its angles means nothing for another source
                angle_grade: if n.kind == ClipKind::Multicam { c.angle_grade } else { Default::default() },
                grade_off: n.kind == ClipKind::Multicam && c.grade_off,
                // (what was settled was the former source)
                conform_lock: false,
                name: n.name,
                generator: n.generator,
                gen_params: n.gen_params,
                src_in: n.src_in,
                speed: n.speed,
                reverse: n.reverse,
                freeze: false,
                remap: vec![],
                stabilization: None,
                ..c.clone()
            };
            keep.apply(c);
        };
        let under = |s: &Sel| s.tr.0 == TrackKind::Audio && self.c(s.tr, s.i).start < old.end() && self.c(s.tr, s.i).end() > old.start;
        let mut sounds: Vec<Sel> = self.partners(tr, i).into_iter().filter(under).collect();
        if on_video {
            swap(self.cm(tr, i), plan.video.unwrap_or(0));
            out.video.push(old.id);
        } else {
            sounds.insert(0, Sel { tr, i, id: old.id, explicit: true });
        }
        if plan.audio.is_empty() {
            return Ok(out);
        }
        for (s, stream) in sounds.iter().zip(&plan.audio) {
            let part = self.c(s.tr, s.i).clone();
            // the planned length is whole frames; sound between frames gets the rest where there are media for it
            let mut c = Clip { start: old.start, dur: plan.clip.dur, ..part.clone() };
            swap(&mut c, *stream);
            // split edits keep their offsets as far as the new sound reaches
            let limits = self.src(s.tr, &c);
            let (h, t) = limits.room(&c, SLOP);
            let (h, t) = (self.s.rate.snap_down(h), self.s.rate.snap_down(t));
            let (dh, dt) = ((part.start - c.start).max(-h), (part.end() - c.end()).min(t));
            trim_head(&mut c, dh, &limits);
            trim_tail(&mut c, dt, &limits);
            c.key_origin = part.key_origin;
            out.audio.push(c.id);
            *self.cm(s.tr, s.i) = c;
        }
        // sound of the old media that the new one does not have
        let extra: Vec<Sel> = sounds.iter().skip(plan.audio.len()).copied().collect();
        self.take(&extra);
        Ok(out)
    }
    /// A source for a slot, aligned as asked; fails with the range that would work.
    fn aligned(&self, old: &Clip, src: &SourceSpec, align: ReplaceAlign) -> Result<Plan> {
        let exactly = Want::Exactly(old.dur);
        let mut s = src.clone();
        match align {
            ReplaceAlign::Head => plan(self, &s, exactly),
            ReplaceAlign::Fit => plan(self, &s, Want::Fit(old.dur)),
            ReplaceAlign::Tail => {
                if s.src_out.is_none() && let Some(m) = self.p.media.get(&s.media).filter(|_| s.kind == ClipKind::Media) {
                    s.src_out = super::source::Src::media(m, s.video_stream, None).end;
                }
                if s.src_out.is_some() {
                    s.src_in = None;
                }
                plan(self, &s, exactly)
            }
            ReplaceAlign::Sync { at, source } => {
                let at = self.s.rate.snap_down(at);
                ensure!(old.contains(at), "{} is not inside '{}' ({} to {})", self.tc(at), old.name, self.tc(old.start), self.tc(old.end()));
                // what is planned without a place says rate and limits of the source
                let free = plan(self, &SourceSpec { src_in: None, src_out: None, ..s.clone() }, Want::Natural)?;
                let on = if free.video.is_some() { TrackKind::Video } else { TrackKind::Audio };
                let lim = self.src(Tr(on, 0), &free.clip);
                let Some(end) = lim.end else { return plan(self, &s, exactly) };
                let source = lim.rate.map_or(source, |r| r.snap_down(source));
                ensure!(source >= lim.start && source < end, "source time {} is outside of '{}' ({} to {})", source.clock(), free.clip.name, lim.start.clock(), end.clock());
                let back = s.speed < 0.0;
                let (before, after) = (at - old.start, old.end() - at);
                let (before, after) = (scale_up(before, s.speed), scale_up(after, s.speed));
                let frame = lim.rate.map_or(Time::ZERO, |r| r.frame_dur());
                let lo = if back { source + frame - after } else { source - before };
                let hi = if back { source + frame + before } else { source + after };
                if lo < lim.start - SLOP || hi > end + SLOP {
                    let n = |t: Time| self.s.rate.to_frame_round(t.mul_f64(1.0 / s.speed.abs().max(1e-6))).max(0);
                    let (have_before, have_after) = if back { (end - source - frame, source + frame - lim.start) } else { (source - lim.start, end - source) };
                    bail!(
                        "'{}' does not cover the slot of '{}' when {} lies at {}: {} of {} frames before it and {} of {} from it on; put the source playhead elsewhere, align by head or tail, or fit the speed",
                        free.clip.name,
                        old.name,
                        source.clock(),
                        self.tc(at),
                        n(have_before).min(n(if back { hi - source - frame } else { source - lo })),
                        self.s.rate.to_frame_round(at - old.start),
                        n(have_after).min(self.s.rate.to_frame_round(old.end() - at)),
                        self.s.rate.to_frame_round(old.end() - at)
                    );
                }
                (s.src_in, s.src_out) = (Some(lo.max(lim.start)), None);
                plan(self, &s, exactly)
            }
        }
    }
}
/// Replaces the source of a clip: same place, length and link.
pub fn replace_clip(p: &mut Project, seq: Id, clip: Id, src: &SourceSpec, align: ReplaceAlign, keep: ReplaceKeep) -> Result<Placed> {
    in_place(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        ensure!(tr.0 != TrackKind::Subtitle, "a subtitle has no source to replace");
        let old = e.c(tr, i).clone();
        e.check_locked_partners([(tr, i)].into_iter())?;
        let mut src = src.clone();
        if keep.speed && align != ReplaceAlign::Fit {
            ensure!(old.remap.len() < 2 && !old.freeze, "'{}' has a speed ramp or is frozen: its speed cannot be kept for another source", old.name);
            src.speed = if old.reverse { -old.speed.abs() } else { old.speed.abs() };
        }
        let plan = e.aligned(&old, &src, align)?;
        e.refill(tr, i, plan, &keep)
    })
}
