//! Cue lists ↔ subtitle tracks. A caption is a title clip; captions that overlap need a track each.
use super::{Cue, CueList, rescale};
use crate::clock::Clock;
use crate::notes::Notes;
use crate::resolved::enabled_only;
use crate::{Warning, ids};
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

/// Captions that overlap at one moment beyond this are left out.
const MAX_TRACKS: usize = 16;

/// A caption has a place, a size, an opacity, a blend or effects of its own, beside its words and their style.
pub fn moved(c: &Clip) -> bool {
    c.video.iter().any(|v| !c.video.is_off(&v.id)) || c.fx.iter().any(|e| e.enabled) || c.fade_in > Time::ZERO || c.fade_out > Time::ZERO
}
/// The captions of a track.
pub fn from_track(s: &Sequence, t: &Track) -> CueList {
    let cues = t.clips.iter().filter(|c| c.enabled && c.kind == ClipKind::Title).map(|c| {
        let mut style = c.gen_params.clone();
        enabled_only(&mut style);
        style.reset("text");
        Cue { start: c.start, end: c.end(), text: c.gen_params.text("text").into(), style, runs: c.runs.clone(), speaker: String::new() }
    });
    let mut style = t.style.clone();
    enabled_only(&mut style);
    CueList { cues: cues.collect(), style, title: s.name.clone(), language: t.language.clone(), size: (s.width, s.height), rate: s.rate, drop: Clock::of(s).keeps(), from: s.start_tc, labels: None, left: vec![] }
}
/// Adds captions to a timeline as one new subtitle track, or several when they overlap. Times land on frames. `timed_for`: the rate the times
/// were made for when it is not the timeline's.
pub fn to_track(
    p: &mut Project,
    seq: Id,
    list: &CueList,
    name: &str,
    offset: Time,
    timed_for: Option<FrameRate>,
) -> Result<(Vec<Id>, Vec<Warning>)> {
    let mut notes = Notes::default();
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    let (rate, first) = (s.rate, s.subs.len());
    let mut lanes: Vec<Vec<Clip>> = vec![];
    for cue in &list.cues {
        let at = |t: Time| rate.snap(rescale(t, timed_for.unwrap_or(rate), Some(rate)) + offset);
        let (a, b) = (at(cue.start), at(cue.end));
        if b.0 <= 0 {
            notes.dropped("captions before the timeline", cue.start.clock());
            continue;
        }
        let a = a.max(Time::ZERO);
        // never shorter than a frame
        let b = b.max(rate.from_frame(rate.to_frame(a) + 1));
        let mut c = Clip { kind: ClipKind::Title, start: a, dur: b - a, gen_params: cue.style.clone(), runs: cue.runs.clone(), ..Default::default() };
        c.gen_params.set_text("text", &cue.text);
        c.name = crate::notes::clip(&cue.text, 60);
        if !cue.speaker.is_empty() {
            c.name = format!("{}: {}", crate::notes::clip(&cue.speaker, 40), c.name);
        }
        let free = lanes.iter().position(|l| l.last().is_none_or(|p| p.end() <= a));
        match free {
            Some(i) => lanes[i].push(c),
            // a caption that begins in the last frame of the one before it waits for it
            None => match lanes.first_mut().and_then(|l| l.last()).map(Clip::end) {
                Some(end) if end - a <= rate.frame_dur() && end < b => {
                    (c.start, c.dur) = (end, b - end);
                    lanes[0].push(c);
                }
                _ if lanes.len() < MAX_TRACKS => lanes.push(vec![c]),
                _ => notes.dropped("too many captions at one time", cue.start.clock()),
            },
        }
    }
    ensure!(!lanes.is_empty(), "no caption lies inside the timeline");
    if lanes.len() > 1 {
        notes.approximated("overlapping captions: they need several subtitle tracks", format!("{} tracks", lanes.len()));
    }
    let mut out = vec![];
    let mut tracks = vec![];
    for (i, mut clips) in lanes.into_iter().enumerate() {
        for c in &mut clips {
            ids::renumber_clip(p, c);
        }
        let name = match (name.is_empty(), i) {
            (true, _) => format!("S{}", first + i + 1),
            (false, 0) => name.to_string(),
            (false, _) => format!("{name} ({})", i + 1),
        };
        let t = Track {
            id: p.new_id(),
            kind: TrackKind::Subtitle,
            name,
            style: {
                // what a new track begins with, then what the file says
                let mut s = p.seq(seq).map_or_else(Default::default, |q| schemas::subtitle_style(q.width, q.height));
                s.merge(&list.style);
                s
            },
            language: list.language.clone(),
            clips: clips.into_iter().map(Arc::new).collect(),
            ..Default::default()
        };
        out.push(t.id);
        tracks.push(Arc::new(t));
    }
    p.seq_mut(seq)?.subs.extend(tracks);
    Ok((out, notes.into_vec()))
}
