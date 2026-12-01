//! Locked tracks and links (G-97 e). A locked track never changes, and nothing that is linked to a clip on it is moved, cut or changed without it:
//! an edit reaches the linked partners on locked tracks as it reaches the others, and where that would change one of them the whole edit is
//! refused, with the name of the track. So an edit that moves nothing of the partner goes, and one that is meant for a single clip
//! (`linked` = false, a named track, unlinked clips) never reaches the partner.
//!
//! Ripples never reach a locked track: what they change or move is looked at before they do it (`check_locked_partners`).
use super::transaction::{Ed, Tr};
use crate::model::*;
use pn_base::*;
use std::collections::HashMap;
use std::sync::Arc;

impl Ed<'_> {
    fn refuse(&self, c: &Clip, on: Tr, locked: Tr) -> AnyError {
        let (a, b) = (self.label(on), self.label(locked));
        anyhow!("'{}' on {a} is linked to a clip on {b}, which is locked: unlock {b}, or unlink the clips", c.name)
    }
    /// The end of every edit: the locked tracks are as they were.
    pub(crate) fn check_locked_tracks(&self) -> Result<()> {
        let Some(was) = self.p.seq(self.s.id) else { return Ok(()) };
        for old in was.tracks().filter(|t| t.locked) {
            let Some(locked) = self.all().into_iter().find(|tr| self.t(*tr).id == old.id) else { continue };
            let now = self.t(locked);
            if now.clips == old.clips {
                continue;
            }
            let changed = old.clips.iter().find(|c| now.clips.iter().all(|x| *x != **c));
            let link = changed.or_else(|| now.clips.iter().find(|c| !old.clips.contains(c))).map_or(0, |c| c.link);
            // of its partners the one that the edit was about, else any: as it was, or the copy that was made
            let of = |s: &Sequence, same: bool| {
                let (tr, c) = s
                    .tracks()
                    .filter(|t| !t.locked)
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
