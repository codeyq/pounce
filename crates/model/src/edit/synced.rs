//! Sound that another device recorded with a media item: kept on the item, laid with its picture wherever the item is placed.
use super::Placed;
use super::primitives::unscale;
use super::source::{SLOP, Src};
use super::transaction::{Ed, Tr};
use crate::model::*;
use pn_base::*;

/// Keeps `sound` with the item (in place of an earlier one of the same media).
pub fn attach_sound(p: &mut Project, media: Id, sound: SyncedSound) -> Result<()> {
    let other = p.media_item(sound.media).with_context(|| format!("no media with id {}", sound.media))?;
    ensure!(other.info.has_audio(), "'{}' has no sound", other.name);
    ensure!(sound.media != media, "'{}' cannot be its own external sound", other.name);
    ensure!((0.5..=2.0).contains(&sound.speed), "the clock of '{}' cannot run at {}: 1 is the same speed", other.name, sound.speed);
    let m = p.media_mut(media)?;
    ensure!(m.info.has_video(), "'{}' has no picture to keep sound with", m.name);
    match m.synced.iter_mut().find(|s| s.media == sound.media) {
        Some(s) => *s = sound,
        None => m.synced.push(sound),
    }
    Ok(())
}
/// Takes external sound away (None: all). Returns how many there were.
pub fn detach_sound(p: &mut Project, media: Id, sound: Option<Id>) -> Result<usize> {
    let m = p.media_mut(media)?;
    let n = m.synced.len();
    m.synced.retain(|s| sound.is_some_and(|x| x != s.media));
    let gone = n - m.synced.len();
    ensure!(gone > 0, "'{}' has no external sound{}", m.name, if sound.is_some() { " from that media" } else { "" });
    Ok(gone)
}
/// Moves external sound against the picture (positive: it is heard later). Any amount, to the flick.
pub fn nudge_synced(p: &mut Project, media: Id, sound: Option<Id>, by: Time) -> Result<Vec<(Id, Time)>> {
    let m = p.media_mut(media)?;
    let mut out = vec![];
    for s in m.synced.iter_mut().filter(|s| sound.is_none_or(|x| x == s.media)) {
        s.at += by;
        s.method = "offset".into();
        // (by hand: whatever was heard)
        s.of = [0; 2];
        out.push((s.media, s.at));
    }
    ensure!(!out.is_empty(), "'{}' has no external sound to move", m.name);
    Ok(out)
}
/// What an external sound plays during the part [a, b) of the item's time: its own start, and the part of [a, b) it covers.
pub fn sound_under(m: &MediaItem, s: &SyncedSound, a: Time, b: Time) -> Option<(Time, Time, Time)> {
    let end = Src::media(m, 0, Some(TrackKind::Audio)).end?;
    let (from, to) = (a.max(s.at), b.min(s.at + unscale(end + SLOP, s.speed)));
    (from < to).then(|| (scale_up(from - s.at, s.speed), from, to))
}
impl Ed<'_> {
    /// Lays the external sound of a placed item under its picture: in place of the item's own sound, or on the next free tracks.
    /// Sound that begins between two frames begins there.
    pub(crate) fn lay_synced(&mut self, out: &mut Placed) -> Result<()> {
        let Some(&id) = out.video.first() else { return Ok(()) };
        let (_, i) = self.find(id)?;
        let tr = self.find(id)?.0;
        let picture = self.c(tr, i).clone();
        if picture.kind != ClipKind::Media || picture.freeze || picture.remap.len() > 1 {
            return Ok(());
        }
        let Some(item) = self.p.media_item(picture.media).cloned() else { return Ok(()) };
        let list: Vec<(SyncedSound, MediaItem)> =
            item.synced.iter().filter_map(|s| Some((s.clone(), MediaItem::clone(self.p.media_item(s.media)?)))).filter(|(s, m)| !s.stale(&item, m)).collect();
        if list.is_empty() {
            return Ok(());
        }
        let (a, b) = picture.source_range();
        let mut own: Vec<Id> = out.audio.clone();
        let link = if picture.link != 0 { picture.link } else { self.p.new_id() };
        self.cm(tr, i).link = link;
        for (s, m) in list {
            let Some((first, from, to)) = sound_under(&m, &s, a, b) else { continue };
            // where [from, to) of the item lies on the timeline
            let place = |t: Time| if picture.reverse { picture.end() - unscale(t - a, picture.speed) } else { picture.start + unscale(t - a, picture.speed) };
            let (x, y) = if picture.reverse { (place(to), place(from)) } else { (place(from), place(to)) };
            let (x, y) = (x.max(picture.start), y.min(picture.end()));
            if x >= y {
                continue;
            }
            let c = Clip {
                link,
                media: m.id,
                name: m.name.clone(),
                start: x,
                dur: y - x,
                src_in: first,
                speed: picture.speed * s.speed,
                reverse: picture.reverse,
                preserve_pitch: s.speed == 1.0 || picture.speed != 1.0,
                ..Default::default()
            };
            let spot: Option<(Tr, usize)> = if s.replace { own.first().and_then(|id| self.find(*id).ok()) } else { None };
            match spot {
                Some((tr, i)) => {
                    // the first sound of the item gives its place (and its levels) to the external one
                    let old = self.c(tr, i).clone();
                    own.remove(0);
                    *self.cm(tr, i) = Clip { id: old.id, audio: old.audio, afx: old.afx, label: old.label, ..c };
                }
                None => {
                    let not: Vec<Tr> = vec![];
                    let tr = self.free_track(TrackKind::Audio, 0, x, y, &not)?;
                    let id = self.p.new_id();
                    out.audio.push(self.put(tr, Clip { id, ..c }));
                }
            }
            if s.replace {
                // further streams of the item are left out too
                for id in own.drain(..) {
                    let (tr, i) = self.find(id)?;
                    self.take(&[super::transaction::Sel { tr, i, id, explicit: true }]);
                    out.audio.retain(|x| *x != id);
                }
            }
        }
        Ok(())
    }
}
