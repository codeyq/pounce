//! Timelines made of many sources at once: in a given order, with gaps, unused ends, handles and transitions; and a timeline whose clips lie
//! one after the other with handles.
use super::transaction::all_or_nothing;
use super::{PlaceMode, SourceSpec, handle_head, handle_tail, new_sequence, place, set_transition};
use crate::model::*;
use pn_base::*;

#[derive(Clone, Debug, Default)]
pub struct Build {
    pub name: String,
    /// None: as the first video.
    pub rate: Option<FrameRate>,
    pub size: Option<(u32, u32)>,
    /// Empty time between the clips.
    pub gap: Time,
    /// Left out at both ends of every source whose length is limited (material for transitions).
    pub trim_ends: Time,
    /// Added at both ends of a marked range, as far as the media reach.
    pub handles: Time,
    /// At every cut (gap 0), with a crossfade of the same length for the sound.
    pub transition: Option<Transition>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    pub seq: Id,
    pub clips: Vec<Id>,
    /// What could not be as asked, one sentence each.
    pub notes: Vec<String>,
}
/// Rate and size that a timeline of these sources takes: those of the first video, else of the first picture, else the project's.
pub fn format_of(p: &Project, medias: &[Id]) -> (FrameRate, u32, u32) {
    let items: Vec<&MediaItem> = medias.iter().filter_map(|i| p.media_item(*i).map(|m| &**m)).collect();
    let video = items.iter().find(|m| m.info.has_video() && !m.info.is_still()).or(items.iter().find(|m| m.info.has_video()));
    match video.map(|m| (m.info.is_still(), &m.info.video[0])) {
        Some((still, v)) if v.width >= 16 && v.height >= 16 => {
            let rate = if still { p.default_rate } else { v.rate };
            let rate = if super::nest::timeline_rate(rate) && !v.vfr { rate } else { super::nest::standard_rate(rate) };
            (rate, v.width.min(16384) & !1, v.height.min(16384) & !1)
        }
        _ => (p.default_rate, p.default_w, p.default_h),
    }
}
/// Sources one after the other on a new timeline.
pub fn build_sequence(p: &mut Project, items: &[SourceSpec], b: &Build) -> Result<Built> {
    ensure!(!items.is_empty(), "no media given");
    ensure!(b.gap.0 >= 0 && b.trim_ends.0 >= 0 && b.handles.0 >= 0, "gap, trim_ends and handles cannot be negative");
    ensure!(b.transition.is_none() || b.gap.0 == 0, "transitions need clips that touch: leave the gap out, or the transitions");
    let medias: Vec<Id> = items.iter().map(|s| s.media).filter(|m| *m != 0).collect();
    let (rate, w, h) = format_of(p, &medias);
    let (rate, (w, h)) = (b.rate.unwrap_or(rate), b.size.unwrap_or((w, h)));
    let first = medias.first().and_then(|m| p.media_item(*m)).map(|m| file_stem(&m.name).to_string()).unwrap_or_default();
    let name = if b.name.is_empty() { first } else { b.name.clone() };
    all_or_nothing(p, |p| {
        let mut out = Built { seq: new_sequence(p, &name, rate, w, h, 1, 1)?, ..Default::default() };
        let mut at = Time::ZERO;
        for s in items {
            let mut s = s.clone();
            if let Some(m) = p.media_item(s.media).cloned() {
                let lim = super::Src::media(&m, s.video_stream, None);
                if let Some(end) = lim.end {
                    let (a, z) = (s.src_in.unwrap_or(lim.start), s.src_out.unwrap_or(end));
                    let marked = s.src_in.is_some() || s.src_out.is_some();
                    let (mut x, mut y) = if marked { ((a - b.handles).max(lim.start), (z + b.handles).min(end)) } else { (a, z) };
                    if marked && b.handles.0 > 0 && (a - x < b.handles || y - z < b.handles) {
                        out.notes.push(format!("'{}' has handles of {} and {} only", m.name, (a - x).clock(), (y - z).clock()));
                    }
                    if b.trim_ends.0 > 0 {
                        let frame = lim.rate.unwrap_or(rate).frame_dur();
                        let cut = b.trim_ends.min(Time(((y - x - frame).0 / 2).max(0)));
                        if cut < b.trim_ends {
                            out.notes.push(format!("'{}' is too short to leave out {} at both ends", m.name, b.trim_ends.clock()));
                        }
                        (x, y) = (x + cut, y - cut);
                    }
                    (s.src_in, s.src_out) = (Some(x), Some(y));
                }
            }
            let r = place(p, out.seq, &s, PlaceMode::Overwrite, at, None, None, None)?;
            out.clips.extend(r.video.iter().chain(&r.audio));
            at = r.end + b.gap;
        }
        if let Some(t) = &b.transition {
            let cuts: Vec<(Id, bool)> = {
                let s = p.seq(out.seq).context("timeline")?;
                let touching = |t: &TrackRef| t.clips.iter().enumerate().filter(|(i, _)| t.adjacent_prev(*i).is_some()).map(|(_, c)| c.id).collect::<Vec<_>>();
                let v = s.video.iter().flat_map(touching).map(|c| (c, false));
                v.chain(s.audio.iter().flat_map(touching).map(|c| (c, true))).collect()
            };
            for (c, sound) in cuts {
                let tr = if sound { Transition { kind: "audio_fade".into(), params: Default::default(), ..t.clone() } } else { t.clone() };
                let notes = set_transition(p, out.seq, c, true, Some(tr))?;
                if !sound {
                    out.notes.extend(notes);
                }
            }
        }
        Ok(out)
    })
}
/// Every clip of footage of a timeline once more on a new one, in order of time and one after the other, with `handles` (time of the
/// timeline) at both ends as far as the media reach. Grades, effects and speeds come along; titles, generated pictures and ramps do not.
/// `between`: empty time between them.
pub fn with_handles(p: &mut Project, seq: Id, tracks: &[Id], handles: Time, between: Time, name: &str) -> Result<Built> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    ensure!(handles.0 >= 0 && between.0 >= 0, "handles and gap cannot be negative");
    let (h, gap) = (s.rate.snap(handles), s.rate.snap(between));
    let mut clips: Vec<ClipRef> = s.video.iter().filter(|t| tracks.is_empty() || tracks.contains(&t.id)).flat_map(|t| &t.clips).cloned().collect();
    clips.sort_by_key(|c| c.start);
    let (usable, rest): (Vec<_>, Vec<_>) = clips.into_iter().partition(|c| c.kind == ClipKind::Media && c.remap.len() < 2 && !c.freeze);
    ensure!(!usable.is_empty(), "'{}' has no clips of footage", s.name);
    all_or_nothing(p, |p| {
        let name = if name.is_empty() { format!("{} handles", s.name) } else { name.into() };
        let mut out = Built { seq: new_sequence(p, &name, s.rate, s.width, s.height, 1, 0)?, ..Default::default() };
        let q = p.seq_mut(out.seq)?;
        (q.start_tc, q.sphere, q.stereo) = (s.start_tc, s.sphere, s.stereo);
        let track = p.seq(out.seq).and_then(|q| q.video.first()).context("track")?.id;
        let mut at = Time::ZERO;
        for c in &usable {
            let (a, b) = (s.rate.snap_down(handle_head(p, c)).min(h), s.rate.snap_down(handle_tail(p, c)).min(h));
            if a < h || b < h {
                let n = |t: Time| s.rate.to_frame_round(t);
                out.notes.push(format!("'{}' clip:{} has handles of {} and {} of {} frames", c.name, c.id, n(a), n(b), n(h)));
            }
            let mut x = Clip { link: 0, group: c.group, head: None, tail: None, fade_in: Time::ZERO, fade_out: Time::ZERO, fade_in_part: Beyond::default(), fade_out_part: Beyond::default(), ..Clip::clone(c) };
            super::fresh_ids(p, &mut x);
            let lim = super::Src { grid: s.rate.frame_dur(), ..super::Src::of(p, &x, Some(TrackKind::Video)) };
            super::trim_head(&mut x, -a, &lim);
            super::trim_tail(&mut x, b, &lim);
            x.start = at;
            at = x.end() + gap;
            out.clips.push(x.id);
            p.track_mut(out.seq, track)?.clips.push(std::sync::Arc::new(x));
        }
        for c in rest {
            out.notes.push(format!("'{}' clip:{} is left out: {}", c.name, c.id, if c.kind == ClipKind::Media { "a ramp or a still frame has no handles" } else { "no footage" }));
        }
        Ok(out)
    })
}
