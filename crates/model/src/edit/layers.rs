//! Layers of a track of sound: other recordings of the same, each on a track of its own that is not heard (`Feed::layer_of`). Parts of them are promoted to the track.
use super::handles::{Short, put_transition};
use super::primitives::{fresh_ids, trim_head, trim_tail};
use super::source::Src;
use crate::model::*;
use crate::params::ParamSet;
use pn_base::*;
use std::sync::Arc;

/// A new layer of a track, behind those that it has.
pub fn add_layer(p: &mut Project, seq: Id, track: Id, name: &str) -> Result<Id> {
    let s = p.seq(seq).with_context(|| format!("no timeline:{seq}"))?.clone();
    let k = s.audio.iter().position(|t| t.id == track).context("that is not an audio track")?;
    ensure!(s.audio[k].feed.layer_of == 0, "{} is a layer itself", s.track_label(track));
    let last = s.audio.iter().rposition(|t| t.feed.layer_of == track).unwrap_or(k);
    let n = s.layers(track).count() + 1;
    let of = if s.audio[k].name.is_empty() { s.track_label(track) } else { s.audio[k].name.clone() };
    let name = if name.is_empty() { format!("{of} layer {n}") } else { name.into() };
    let id = super::add_track(p, seq, TrackKind::Audio, Some(last + 1), &name)?;
    let t = p.track_mut(seq, id)?;
    t.feed.layer_of = track;
    // nothing lands there by itself
    (t.target, t.auto_select, t.label, t.folder) = (false, false, s.audio[k].label, s.audio[k].folder);
    Ok(id)
}
/// A track becomes a layer of another one, or (0) a track of its own again, muted.
pub fn set_layer(p: &mut Project, seq: Id, track: Id, of: Id) -> Result<()> {
    let s = p.seq(seq).with_context(|| format!("no timeline:{seq}"))?.clone();
    let t = s.audio.iter().find(|t| t.id == track).context("that is not an audio track")?;
    if of == 0 {
        let t = p.track_mut(seq, track)?;
        (t.feed.layer_of, t.muted) = (0, true);
        return Ok(());
    }
    ensure!(of != track && s.audio.iter().any(|x| x.id == of && x.feed.layer_of == 0), "a layer is of another track of sound, which is none itself");
    ensure!(s.layers(track).next().is_none(), "{} has layers itself", s.track_label(t.id));
    p.track_mut(seq, track)?.feed.layer_of = of;
    Ok(())
}
/// What a layer has in [a, b) takes the place of what its track has there, with a crossfade of `fade` at both ends where something joins. The new clips, and what
/// could not be as asked.
pub fn promote(p: &mut Project, seq: Id, layer: Id, a: Time, b: Time, fade: Time) -> Result<(Vec<Id>, Vec<String>)> {
    let s = p.seq(seq).with_context(|| format!("no timeline:{seq}"))?.clone();
    let l = s.audio.iter().find(|t| t.id == layer).context("that is not an audio track")?;
    let to = l.feed.layer_of;
    ensure!(to != 0, "{} is no layer", s.track_label(layer));
    let home = s.audio.iter().find(|t| t.id == to).context("the layer has no track any more")?;
    ensure!(!home.locked, "track {} is locked", s.track_label(to));
    let (a, b) = (s.rate.snap(a), s.rate.snap(b));
    ensure!(b > a && a.0 >= 0, "the range is empty");
    let part: Vec<ClipRef> = l.clips.iter().filter(|c| c.start < b && c.end() > a).cloned().collect();
    ensure!(!part.is_empty(), "{} has nothing from {:.3} to {:.3} s", s.track_label(layer), a.secs(), b.secs());
    super::lift(p, seq, a, b, &[to])?;
    let mut made = vec![];
    for c in part {
        let mut k = (*c).clone();
        let src = Src::of(p, &k, Some(TrackKind::Audio));
        (k.head, k.tail, k.link) = (None, None, 0);
        if k.start < a {
            (k.fade_in, k.fade_in_part) = Default::default();
            let d = a - k.start;
            trim_head(&mut k, d, &src);
        }
        if k.end() > b {
            (k.fade_out, k.fade_out_part) = Default::default();
            let d = b - k.end();
            trim_tail(&mut k, d, &src);
        }
        fresh_ids(p, &mut k);
        made.push(k.id);
        let t = p.track_mut(seq, to)?;
        t.clips.push(Arc::new(k));
        t.clips.sort_by_key(|c| c.start);
    }
    let mut notes = vec![];
    if fade.0 > 0 {
        let s = p.seq(seq).context("timeline")?.clone();
        let t = s.track(to).context("track")?;
        // where something joins at either end: the clip that begins there
        for at in [a, b] {
            let Some(k) = t.clips.iter().position(|c| c.start == at) else { continue };
            if t.adjacent_prev(k).is_none() {
                continue;
            }
            let tr = Transition { kind: "audio_fade".into(), dur: fade, align: 0.5, params: ParamSet::default(), ..Default::default() };
            let (_, n) = put_transition(p, seq, t.clips[k].id, true, tr, Short::Fit)?;
            notes.extend(n);
        }
    }
    Ok((made, notes))
}
