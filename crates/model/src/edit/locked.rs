//! Locked tracks and links (G-97 e). A locked track never changes, and nothing that is linked to a clip on it is moved, cut or changed without it:
//! an edit reaches the linked partners on locked tracks as it reaches the others, and where that would change one of them the whole edit is
//! refused, with the name of the track. So an edit that moves nothing of the partner goes, and one that is meant for a single clip
//! (`linked` = false, a named track, unlinked clips) never reaches the partner.
//!
//! Ripples never reach a locked track: what they change or move is looked at before they do it (`check_locked_partners`).
use super::transaction::{Ed, Tr};
use crate::model::*;
use pn_base::*;
use crate::ids::HashMap;
use std::sync::Arc;

/// Locks a track or opens it.
pub fn lock_track(p: &mut Project, seq: Id, track: Id, on: bool) -> Result<()> {
    p.track_mut(seq, track)?.locked = on;
    unlink_widows(p, seq)
}
/// A clip on a locked track keeps its link when its partners go; once the track is open again the link means nothing.
pub fn unlink_widows(p: &mut Project, seq: Id) -> Result<()> {
    let s = p.seq(seq).context("timeline")?;
    let mut n: HashMap<Id, u32> = HashMap::default();
    s.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0).for_each(|c| *n.entry(c.link).or_default() += 1);
    let alone = |c: &Clip| c.link != 0 && n[&c.link] == 1;
    if !s.tracks().any(|t| !t.locked && t.clips.iter().any(|c| alone(c))) {
        return Ok(());
    }
    for t in p.seq_mut(seq)?.tracks_mut().filter(|t| !t.locked && t.clips.iter().any(|c| alone(c))) {
        Arc::make_mut(t).clips.iter_mut().filter(|c| alone(c)).for_each(|c| Arc::make_mut(c).link = 0)
    }
    Ok(())
}
/// Of a copy that is taken apart: nothing of it must stay where it is.
pub fn open_places(p: &mut Project, seq: Id) {
    let Some(s) = p.seq(seq).filter(|s| s.position_lock || s.tracks().any(|t| t.position_lock)).cloned() else { return };
    let mut s = (*s).clone();
    s.position_lock = false;
    s.tracks_mut().filter(|t| t.position_lock).for_each(|t| Arc::make_mut(t).position_lock = false);
    p.sequences.insert(seq, Arc::new(s));
}
/// Why clips of this track cannot be moved.
pub fn held_why(s: &Sequence, t: &Track) -> String {
    match s.position_lock {
        true => "the clips of this timeline are locked in place: unlock their places to edit them".into(),
        false => format!("the clips of track {} are locked in place: unlock their places to edit them", s.track_label(t.id)),
    }
}
/// The timeline as it was, if every clip that must stay where it is (`Sequence::holds`) does; the first that does not otherwise. A clip may show
/// something else (another take, angle or file), not another part of the same.
pub fn kept_places(was: &Sequence, now: &Sequence) -> std::result::Result<(), String> {
    for old in was.tracks().filter(|t| was.holds(t)) {
        let Some(t) = now.track(old.id) else {
            if old.clips.is_empty() {
                continue;
            }
            return Err(held_why(was, old));
        };
        if Arc::ptr_eq(t, old) || !now.holds(t) {
            continue;
        }
        if t.clips.len() != old.clips.len() || t.clips.iter().zip(&old.clips).any(|(a, b)| !Arc::ptr_eq(a, b) && !same_place(a, b)) {
            return Err(held_why(was, old));
        }
    }
    // (nothing comes to it on a track of its own either)
    if was.position_lock && now.position_lock {
        if let Some(t) = now.tracks().find(|t| was.track(t.id).is_none() && !t.clips.is_empty()) {
            return Err(held_why(was, t));
        }
    }
    Ok(())
}
fn same_place(a: &Clip, b: &Clip) -> bool {
    let of = |c: &Clip| (c.kind, c.media, c.sequence, c.comp, c.take);
    let part = |c: &Clip| (c.src_in, c.speed, c.reverse, c.freeze);
    (a.id, a.start, a.dur) == (b.id, b.start, b.dur) && (of(a) != of(b) || part(a) == part(b) && a.remap == b.remap)
}
impl Ed<'_> {
    /// The end of every edit: what must stay where it is does.
    pub(crate) fn check_places(&self) -> Result<()> {
        let Some(was) = self.p.seq(self.s.id).filter(|s| s.position_lock || !self.held.is_empty()) else { return Ok(()) };
        kept_places(was, &self.s).map_err(|e| anyhow!("{e}"))
    }
    /// The tracks that were as locked ones while places were edited are open again.
    pub(crate) fn open_held(&mut self, before: &Sequence) {
        let held = std::mem::take(&mut self.held);
        if held.is_empty() {
            return;
        }
        for t in self.s.tracks_mut().filter(|t| held.contains(&t.id)) {
            let old = before.track(t.id).filter(|o| ***o == Track { locked: false, ..(**t).clone() });
            match old {
                Some(o) => *t = o.clone(),
                None => Arc::make_mut(t).locked = false,
            }
        }
        // (who is linked with whom is no matter of places)
        self.unlink_thinned();
    }
    fn refuse(&self, c: &Clip, on: Tr, locked: Tr) -> AnyError {
        let (a, b) = (self.label(on), self.label(locked));
        if self.held.contains(&self.t(locked).id) {
            return anyhow!("'{}' on {a} is linked to a clip on {b}, whose clips are locked in place: unlock their places, or unlink the clips", c.name);
        }
        anyhow!("'{}' on {a} is linked to a clip on {b}, which is locked: unlock {b}, or unlink the clips", c.name)
    }
    /// The end of every edit: the locked tracks are as they were.
    pub(crate) fn check_locked_tracks(&self) -> Result<()> {
        let Some(was) = self.p.seq(self.s.id) else { return Ok(()) };
        for old in was.tracks().filter(|t| t.locked || self.held.contains(&t.id)) {
            let Some(locked) = self.all().into_iter().find(|tr| self.t(*tr).id == old.id) else { continue };
            let now = self.t(locked);
            if now.clips == old.clips || !now.locked {
                continue;
            }
            let changed = old.clips.iter().find(|c| now.clips.iter().all(|x| *x != **c));
            let link = changed.or_else(|| now.clips.iter().find(|c| !old.clips.contains(c))).map_or(0, |c| c.link);
            // of its partners the one that the edit was about, else any: as it was, or the copy that was made
            let of = |s: &Sequence, same: bool| {
                let (tr, c) = s
                    .tracks()
                    .filter(|t| !t.locked && !self.held.contains(&t.id))
                    .flat_map(|t| t.clips.iter().map(move |c| (t.id, c)))
                    .find(|(_, c)| link != 0 && c.link == link && (same || self.s.clip(c.id).is_none_or(|x| x != *c)))?;
                Some((self.track(tr).ok()?, c.clone()))
            };
            let Some((on, c)) = of(was, false).or_else(|| of(was, true)).or_else(|| of(&self.s, true)) else {
                return self.unlocked(locked);
            };
            return Err(self.refuse(&c, on, locked));
        }
        Ok(())
    }
    /// An edit that changes or moves a clip is refused when a partner of it lies on a locked track (it would lose its sync).
    pub(crate) fn check_locked_partners(&self, clips: impl Iterator<Item = (Tr, usize)>) -> Result<()> {
        if !self.links {
            return Ok(());
        }
        let locked: Vec<Tr> = self.all().into_iter().filter(|tr| self.t(*tr).locked).collect();
        let links: HashMap<Id, Tr> =
            locked.into_iter().flat_map(|tr| self.t(tr).clips.iter().filter(|c| c.link != 0).map(move |c| (c.link, tr))).collect();
        if links.is_empty() {
            return Ok(());
        }
        for (tr, i) in clips {
            let c = self.c(tr, i);
            if let Some(on) = links.get(&c.link) {
                return Err(self.refuse(c, tr, *on));
            }
        }
        Ok(())
    }
    /// The tracks, and the locked ones on which a partner of something that they hold in [a, b) lies there too: what is cut out of all tracks
    /// cuts both.
    pub(crate) fn with_locked_partners(&self, mut on: Vec<Tr>, a: Time, b: Time) -> Vec<Tr> {
        fn inside(t: &Track, a: Time, b: Time) -> impl Iterator<Item = &Arc<Clip>> {
            t.clips[t.lower_bound(a)..].iter().take_while(move |c| c.start < b).filter(|c| c.link != 0)
        }
        let links: Vec<Id> = on.iter().flat_map(|tr| inside(self.t(*tr), a, b)).map(|c| c.link).collect();
        let partner = |tr: &Tr| self.t(*tr).locked && !on.contains(tr) && inside(self.t(*tr), a, b).any(|c| links.contains(&c.link));
        let more: Vec<Tr> = self.all().into_iter().filter(partner).collect();
        on.extend(more);
        on
    }
}
