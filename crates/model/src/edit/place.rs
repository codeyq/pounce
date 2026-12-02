//! Three and four point editing.
use super::source::{Plan, Want, plan};
use super::transaction::{Ed, Sel, Tr, tx};
use super::{PlaceMode, Placed, SourceSpec};
use crate::model::*;
use pn_base::*;
use std::collections::HashSet;

impl Ed<'_> {
    pub(crate) fn is_free(&self, tr: Tr, a: Time, b: Time) -> bool {
        let t = self.t(tr);
        t.clips.get(t.lower_bound(a)).is_none_or(|c| c.start >= b)
    }
    /// Parts of [a, b) where every one of the tracks is empty.
    pub(crate) fn free_ranges(&self, a: Time, b: Time, tracks: &[Tr]) -> Vec<(Time, Time)> {
        let mut free = vec![(a, b)];
        for tr in tracks {
            let t = self.t(*tr);
            for c in t.clips[t.lower_bound(a)..].iter().take_while(|c| c.start < b) {
                free = free.into_iter().flat_map(|(x, y)| [(x, y.min(c.start)), (x.max(c.end()), y)]).filter(|(x, y)| x < y).collect();
            }
        }
        free
    }
    /// First unlocked track from index `from` on that is empty in [a, b), else a new one.
    pub(crate) fn free_track(&mut self, kind: TrackKind, from: usize, a: Time, b: Time, not: &[Tr]) -> Result<Tr> {
        let found = (from..self.s.list(kind).len())
            .map(|i| Tr(kind, i))
            .find(|tr| !self.t(*tr).locked && !not.contains(tr) && self.is_free(*tr, a, b));
        found.map_or_else(|| self.new_track(kind, None, ""), Ok)
    }
    /// Where a search for free tracks begins: the named or the first targeted ones. What lies on top needs none for its picture: without one
    /// that can be used it goes over all tracks.
    fn base(&mut self, kind: TrackKind, id: Option<Id>) -> Result<Tr> {
        match self.s.list(kind).iter().position(|t| t.target) {
            Some(i) if id.is_none() => Ok(Tr(kind, i)),
            _ => match (self.target_track(kind, id), self.s.list(kind).len().checked_sub(1)) {
                (Err(_), Some(top)) if id.is_none() && kind == TrackKind::Video => Ok(Tr(kind, top)),
                (x, _) => x,
            },
        }
    }
    /// Target tracks for the plan's clips. Tracks of the source that have no destination go out of the plan.
    fn targets(&mut self, plan: &mut Plan, video: Option<Id>, audio: Option<Id>) -> Result<(Option<Tr>, Vec<Tr>)> {
        let v = match plan.video {
            Some(_) if video.is_none() && self.patched(TrackKind::Video) => self.destination(TrackKind::Video, 1)?,
            Some(_) => Some(self.target_track(TrackKind::Video, video)?),
            None => None,
        };
        if v.is_none() {
            plan.video = None;
        }
        let a = match plan.audio.len() {
            0 => vec![],
            n if audio.is_none() && self.patched(TrackKind::Audio) => {
                let to = (1..=n as u32).map(|k| self.destination(TrackKind::Audio, k)).collect::<Result<Vec<_>>>()?;
                let (streams, tracks) = plan.audio.iter().zip(&to).filter_map(|(s, t)| Some((*s, (*t)?))).unzip();
                plan.audio = streams;
                tracks
            }
            n => {
                let first = self.target_track(TrackKind::Audio, audio)?;
                self.run_of_tracks(first, n)?
            }
        };
        ensure!(v.is_some() || !a.is_empty(), "no track is the destination of '{}': choose one for its picture or its sound", plan.clip.name);
        Ok((v, a))
    }
    /// Puts the plan's clips (all linked) into free space.
    fn lay(&mut self, plan: &Plan, at: Time, v: Option<Tr>, a: &[Tr]) -> Placed {
        let link = if v.is_some() as usize + a.len() > 1 { self.p.new_id() } else { 0 };
        let mut out = Placed { start: at, end: at + plan.clip.dur, ..Default::default() };
        let streams = plan.video.iter().zip(v.iter()).chain(plan.audio.iter().zip(a));
        for (stream, tr) in streams {
            let mut c = Clip { id: self.p.new_id(), link, stream: *stream, start: at, ..plan.clip.clone() };
            super::multicam::first_angle(self.p, tr.0, &mut c);
            if tr.0 == TrackKind::Audio && v.is_some() {
                self.split_sound(*tr, &mut c, plan.sound);
            }
            let id = self.put(*tr, c);
            if tr.0 == TrackKind::Video { &mut out.video } else { &mut out.audio }.push(id);
        }
        out
    }
    /// The clip under t on the track a replace edit addresses: video first, audio when there is no video to replace.
    fn victim(&mut self, src: &SourceSpec, t: Time, video: Option<Id>, audio: Option<Id>) -> Result<(Tr, usize)> {
        let mut looked = vec![];
        for (kind, want, id) in [(TrackKind::Video, src.want_video, video), (TrackKind::Audio, src.want_audio, audio)] {
            if want && !self.s.list(kind).is_empty() {
                let tr = self.target_track(kind, id)?;
                if let Some((i, _)) = self.t(tr).at(t) {
                    return Ok((tr, i));
                }
                looked.push(self.label(tr));
            }
        }
        bail!("no clip to replace at {} on {}", self.tc(t), if looked.is_empty() { "any track".into() } else { looked.join(" or ") })
    }
    /// Linked partners of a clip.
    pub(crate) fn partners(&self, tr: Tr, i: usize) -> Vec<Sel> {
        let (id, link) = (self.c(tr, i).id, self.c(tr, i).link);
        if link == 0 {
            return vec![];
        }
        let on = |tr: Tr| {
            self.t(tr).clips.iter().enumerate().filter(|(_, c)| c.link == link && c.id != id).map(move |(i, c)| Sel {
                tr,
                i,
                id: c.id,
                explicit: false,
            })
        };
        self.all().into_iter().flat_map(on).collect()
    }

    /// Linked partners that lie over the clip in time, directly or through each other: what has to stay in sync with it.
    pub(crate) fn companions(&self, tr: Tr, i: usize) -> Vec<Sel> {
        let (mut a, mut b) = (self.c(tr, i).start, self.c(tr, i).end());
        let (mut far, mut out) = (self.partners(tr, i), vec![]);
        loop {
            let (near, rest): (Vec<Sel>, Vec<Sel>) =
                far.into_iter().partition(|s| self.c(s.tr, s.i).start < b && self.c(s.tr, s.i).end() > a);
            if near.is_empty() {
                return out;
            }
            for c in near.iter().map(|s| self.c(s.tr, s.i)) {
                (a, b) = (a.min(c.start), b.max(c.end()));
            }
            out.extend(near);
            far = rest;
        }
    }

    /// Same place, duration, grade, transform and link; new source.
    fn replace(&mut self, src: &SourceSpec, t: Time, video: Option<Id>, audio: Option<Id>) -> Result<Placed> {
        let (tr, i) = self.victim(src, t, video, audio)?;
        let plan = plan(self, src, Want::Exactly(self.c(tr, i).dur))?;
        self.refill(tr, i, plan, &super::ReplaceKeep::default())
    }
    /// Replaces the clip under t by the whole source and ripples the difference.
    fn ripple_overwrite(&mut self, src: &SourceSpec, t: Time, video: Option<Id>, audio: Option<Id>, want: Want) -> Result<Placed> {
        let (tr, i) = self.victim(src, t, video, audio)?;
        // pictures begin with a frame, also in the place of sound that does not
        let (start, end) = (self.whole(self.c(tr, i).start), self.whole(self.c(tr, i).end()));
        let mut plan = plan(self, src, want)?;
        let mut old = self.partners(tr, i);
        old.push(Sel { tr, i, id: self.c(tr, i).id, explicit: true });
        let sound = old.iter().find(|s| s.tr.0 == TrackKind::Audio).map(|s| self.t(s.tr).id);
        let (v, a) = self.targets(&mut plan, if tr.0 == TrackKind::Video { Some(self.t(tr).id) } else { video }, audio.or(sound))?;
        let mut edited: Vec<Tr> = old.iter().map(|s| s.tr).chain(v).chain(a.iter().copied()).collect();
        // (captions of what was there go with it and are no edges of the time that closes: G-97 h)
        edited.retain(|t| t.0 != TrackKind::Subtitle || tr.0 == TrackKind::Subtitle);
        edited.sort_by_key(|t| (t.0 as u8, t.1));
        edited.dedup();
        self.check_locked_partners(old.iter().map(|s| (s.tr, s.i)))?;
        self.take(&old);
        let new_end = start + plan.clip.dur;
        if new_end > end {
            let own: Vec<(Tr, Time)> = edited.iter().map(|tr| (*tr, end)).collect();
            self.open_time(end, new_end - end, &own)?;
        } else {
            let ranges: Vec<_> = self.free_ranges(new_end, end, &edited).into_iter().map(|(x, y)| (x, y, edited.clone())).collect();
            self.close_ranges(&ranges)?;
        }
        for tr in v.iter().chain(&a) {
            self.carve(*tr, start, new_end);
        }
        self.relink();
        Ok(self.lay(&plan, start, v, &a))
    }
}

/// The tracks that sources would go to; those that would be made for them are left out, and what cannot be placed goes nowhere.
pub fn lands_on<'a>(p: &Project, seq: Id, srcs: impl IntoIterator<Item = &'a SourceSpec>, video_track: Option<Id>, audio_track: Option<Id>) -> Result<Vec<Id>> {
    let there: Vec<Id> = p.seq(seq).context("no such timeline")?.tracks().map(|t| t.id).collect();
    let mut on = tx(&mut p.clone(), seq, |e| {
        let mut on: Vec<Id> = vec![];
        for src in srcs {
            let to = plan(e, src, Want::Natural).and_then(|mut plan| e.targets(&mut plan, video_track, audio_track));
            on.extend(to.iter().flat_map(|(v, a)| v.iter().chain(a)).map(|t| e.t(*t).id));
        }
        Ok(on)
    })?;
    on.retain(|t| there.contains(t));
    on.sort_unstable();
    on.dedup();
    Ok(on)
}
/// Tracks None = first targeted track (created when the timeline has none). One audio clip per audio stream on consecutive
/// unlocked tracks, all linked. `fill` is the timeline length: it overrides the source out point (the in point when only an out
/// point is given), and FitToFill changes the speed to match it.
pub fn place(
    p: &mut Project,
    seq: Id,
    src: &SourceSpec,
    mode: PlaceMode,
    t: Time,
    video_track: Option<Id>,
    audio_track: Option<Id>,
    fill: Option<Time>,
) -> Result<Placed> {
    apart(p, seq, src, |p| {
        tx(p, seq, |e| {
            ensure!(fill.is_none_or(|f| f.0 > 0), "the timeline range must be longer than 0");
            let want = fill.map_or(Want::Natural, Want::Exactly);
            let want = if mode == PlaceMode::FitToFill { Want::Fit(fill.context("fit to fill needs a timeline range")?) } else { want };
            e.place_at(src, mode, t, video_track, audio_track, want, (None, None))
        })
    })
}
/// A timeline that is placed as its clips (`SourceSpec::decompose`, else what it says itself) is taken apart where it lies, or nothing is placed.
pub(super) fn apart(p: &mut Project, seq: Id, src: &SourceSpec, place: impl FnOnce(&mut Project) -> Result<Placed>) -> Result<Placed> {
    let on = src.kind == ClipKind::Compound && src.decompose.unwrap_or_else(|| p.seq(src.sequence).is_some_and(|s| s.decompose));
    if !on {
        return place(p);
    }
    super::transaction::all_or_nothing(p, |p| {
        let mut out = place(p)?;
        let ids = |p: &Project| -> HashSet<Id> { p.seq(seq).into_iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| c.id).collect() };
        let before = ids(p);
        for id in out.video.iter().chain(&out.audio).copied().collect::<Vec<_>>() {
            // (its sound goes with its picture)
            if ids(p).contains(&id) {
                super::decompose(p, seq, id)?
            }
        }
        let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
        let made = |kinds: &[TrackKind]| -> Vec<Id> {
            let mut v: Vec<&ClipRef> = s.tracks().filter(|t| kinds.contains(&t.kind)).flat_map(|t| &t.clips).filter(|c| !before.contains(&c.id)).collect();
            v.sort_by_key(|c| c.start);
            v.into_iter().map(|c| c.id).collect()
        };
        (out.video, out.audio) = (made(&[TrackKind::Video, TrackKind::Subtitle]), made(&[TrackKind::Audio]));
        Ok(out)
    })
}
impl Ed<'_> {
    /// `sound`: where its sound begins and ends on the timeline, where that is not where the picture does.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place_at(
        &mut self,
        src: &SourceSpec,
        mode: PlaceMode,
        t: Time,
        video_track: Option<Id>,
        audio_track: Option<Id>,
        want: Want,
        sound: (Option<Time>, Option<Time>),
    ) -> Result<Placed> {
        let e = self;
        ensure!(t.0 >= 0, "cannot place before the start of the timeline");
        let t = e.snap(t);
        let src = &super::points::heard(src);
        match mode {
            PlaceMode::Replace | PlaceMode::RippleOverwrite => {
                let whole = mode == PlaceMode::Replace;
                let mut out = if whole { e.replace(src, t, video_track, audio_track)? } else { e.ripple_overwrite(src, t, video_track, audio_track, want)? };
                e.lay_synced(&mut out)?;
                return Ok(out);
            }
            _ => {}
        }
        let mut plan = plan(e, src, want)?;
        let dur = plan.clip.dur;
        if mode == PlaceMode::PlaceOnTop {
            // above where it would land: its destinations, else the targeted tracks
            let on = |e: &Ed, kind, n| e.s.list(kind).iter().position(|t| t.source == n).map(|i| Tr(kind, i));
            let v = match plan.video {
                Some(_) if video_track.is_none() && e.patched(TrackKind::Video) => on(e, TrackKind::Video, 1),
                Some(_) => Some(e.base(TrackKind::Video, video_track)?),
                None => None,
            };
            if v.is_none() {
                plan.video = None;
            }
            let mut from = vec![];
            if audio_track.is_none() && e.patched(TrackKind::Audio) {
                let to: Vec<Option<Tr>> = (1..=plan.audio.len() as u32).map(|k| on(e, TrackKind::Audio, k)).collect();
                (plan.audio, from) = plan.audio.iter().zip(to).filter_map(|(s, t)| Some((*s, t?))).unzip();
            } else {
                for _ in 0..plan.audio.len() {
                    from.push(e.base(TrackKind::Audio, audio_track)?)
                }
            }
            ensure!(v.is_some() || !from.is_empty(), "no track is the destination of '{}': choose one for its picture or its sound", plan.clip.name);
            plan.sound = e.sound_edges(src, &plan, t, sound)?;
            let (head, tail) = plan.sound;
            ensure!(from.is_empty() || (t + head).0 >= 0, "the sound would begin before the start of the timeline");
            let v = v.map(|tr| e.free_track(tr.0, tr.1 + 1, t, t + dur, &[])).transpose()?;
            let mut a: Vec<Tr> = vec![];
            for tr in from {
                a.push(e.free_track(TrackKind::Audio, tr.1, t + head, t + dur + tail, &a)?);
            }
            return Ok(e.lay(&plan, t, v, &a));
        }
        let (v, a) = e.targets(&mut plan, video_track, audio_track)?;
        plan.sound = e.sound_edges(src, &plan, t, sound)?;
        let (head, tail) = plan.sound;
        let tracks: Vec<Tr> = v.iter().chain(&a).copied().collect();
        let mut at = t;
        match mode {
            PlaceMode::Insert => {
                let own = e.insert_points(&tracks, t);
                e.open_time(t, dur, &own)?;
                // sound that reaches over the edit lies over what is there
                a.iter().for_each(|tr| {
                    e.carve(*tr, t + head.min(Time::ZERO), t);
                    e.carve(*tr, t + dur, t + dur + tail.max(Time::ZERO));
                });
                e.relink();
            }
            PlaceMode::Append => {
                at =
                    e.s.rate
                        .from_frame(e.s.rate.to_frame(tracks.iter().map(|tr| e.t(*tr).end()).max().unwrap_or_default() + e.fd() - Time(1)))
            }
            _ => {
                tracks.iter().for_each(|tr| if tr.0 == TrackKind::Audio { e.carve(*tr, t + head, t + dur + tail) } else { e.carve(*tr, t, t + dur) });
                e.relink();
            }
        }
        if mode == PlaceMode::Append {
            a.iter().for_each(|tr| e.carve(*tr, at + head, at + dur + tail));
            e.relink();
        }
        ensure!(a.is_empty() || (at + head).0 >= 0, "the sound would begin before the start of the timeline");
        let mut out = e.lay(&plan, at, v, &a);
        e.lay_synced(&mut out)?;
        Ok(out)
    }
}
