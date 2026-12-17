//! Tracks, links, enabled state, subtitles.
use super::transaction::{Ed, Sel, Tr, in_place, tx};
use crate::model::*;
use pn_base::*;
use crate::ids::{HashMap, HashSet};
use std::sync::Arc;

impl Ed<'_> {
    /// New empty track; index None = append (video: on top).
    pub(crate) fn new_track(&mut self, kind: TrackKind, index: Option<usize>, name: &str) -> Result<Tr> {
        let n = self.s.list(kind).len();
        let most = crate::limits::TRACKS;
        ensure!(n < most, "a timeline has at most {most} tracks of a kind");
        let i = index.unwrap_or(n);
        ensure!(i <= n, "track index {i} is out of range (0 to {n})");
        // without a name it is called by its place (V1, A2), which changes with it
        let style = if kind == TrackKind::Subtitle { crate::schemas::subtitle_style(self.s.width, self.s.height) } else { Default::default() };
        let t = Track { id: self.p.new_id(), kind, name: name.into(), style, ..Default::default() };
        self.s.list_mut(kind).insert(i, Arc::new(t));
        if i < n {
            self.remap_angles(kind, |a| if a >= i as u32 { a + 1 } else { a });
        }
        Ok(Tr(kind, i))
    }
    /// Multicam clips name angles by the index among the tracks of their kind: keep them on the same one when tracks of this timeline move.
    fn remap_angles(&mut self, kind: TrackKind, f: impl Fn(u32) -> u32) {
        let me = self.s.id;
        if kind == TrackKind::Audio {
            self.s.sound_angle = f(self.s.sound_angle);
        }
        // (those that show this one: of timelines that are not read, at a glance)
        let these: Vec<Id> = self.p.sequences.showing(&[me]).map(|s| s.id).collect();
        for id in these {
            let Some(s) = self.p.sequences.get_mut(&id) else { continue };
            let uses = |c: &ClipRef| c.kind == ClipKind::Multicam && c.sequence == me && f(c.angle) != c.angle;
            if s.list(kind).iter().any(|t| t.clips.iter().any(uses)) {
                for t in Arc::make_mut(s).list_mut(kind).iter_mut().filter(|t| t.clips.iter().any(uses)) {
                    Arc::make_mut(t).clips.iter_mut().filter(|c| uses(c)).for_each(|c| {
                        let c = Arc::make_mut(c);
                        c.angle = f(c.angle);
                    });
                }
            }
        }
    }
    /// An empty track goes.
    pub(crate) fn drop_track(&mut self, tr: Tr) {
        self.s.list_mut(tr.0).remove(tr.1);
        let (i, last) = (tr.1 as u32, (self.s.list(tr.0).len() as u32).saturating_sub(1));
        self.remap_angles(tr.0, |a| if a > i { a - 1 } else { a.min(last) });
    }
    /// The track to edit: the given one, else the first targeted one (created when the timeline has none of this kind). A locked one is never
    /// passed over for the next: what lies there was not meant.
    pub(crate) fn target_track(&mut self, kind: TrackKind, id: Option<Id>) -> Result<Tr> {
        let word = match kind {
            TrackKind::Video => "video",
            TrackKind::Audio => "audio",
            TrackKind::Subtitle => "subtitle",
        };
        if let Some(id) = id {
            let tr = self.track(id)?;
            ensure!(tr.0 == kind, "track {} is not a {word} track", self.label(tr));
            self.unlocked(tr)?;
            return Ok(tr);
        }
        let l = self.s.list(kind);
        if l.is_empty() {
            return self.new_track(kind, None, "");
        }
        ensure!(l.iter().any(|t| t.target), "no {word} track is targeted: target one or name the track");
        let tr = Tr(kind, l.iter().position(|t| t.target).unwrap_or(0));
        let label = self.label(tr);
        let how = if self.held.contains(&self.t(tr).id) { "locked in place" } else { "locked" };
        ensure!(!self.t(tr).locked, "{label} is {how}, and it is the targeted {word} track: unlock {label}, target another one, or name the track");
        Ok(tr)
    }
    /// n tracks from `first` on, created when missing.
    pub(crate) fn run_of_tracks(&mut self, first: Tr, n: usize) -> Result<Vec<Tr>> {
        let mut out = vec![first];
        for i in first.1 + 1..first.1 + n {
            let tr = if i < self.s.list(first.0).len() { Tr(first.0, i) } else { self.new_track(first.0, None, "")? };
            let label = self.label(tr);
            let how = if self.held.contains(&self.t(tr).id) { "locked in place" } else { "locked" };
            ensure!(!self.t(tr).locked, "{label} is {how}, and one of the sounds goes there: unlock {label}, or name another track for the first one");
            out.push(tr);
        }
        Ok(out)
    }
}

pub fn add_track(p: &mut Project, seq: Id, kind: TrackKind, index: Option<usize>, name: &str) -> Result<Id> {
    in_place(p, seq, |e| {
        let tr = e.new_track(kind, index, name)?;
        Ok(e.t(tr).id)
    })
}
pub fn remove_track(p: &mut Project, seq: Id, track: Id) -> Result<()> {
    tx(p, seq, |e| {
        let tr = e.track(track)?;
        e.unlocked(tr)?;
        let sel: Vec<Sel> = e.t(tr).clips.iter().enumerate().map(|(i, c)| Sel { tr, i, id: c.id, explicit: true }).collect();
        e.take(&sel);
        e.drop_track(tr);
        Ok(())
    })
}
pub fn move_track(p: &mut Project, seq: Id, track: Id, index: usize) -> Result<()> {
    in_place(p, seq, |e| {
        let tr = e.track(track)?;
        e.unlocked(tr)?;
        let l = e.s.list_mut(tr.0);
        ensure!(index < l.len(), "track index {index} is out of range (0 to {})", l.len() - 1);
        let t = l.remove(tr.1);
        l.insert(index, t);
        let (from, to) = (tr.1 as u32, index as u32);
        e.remap_angles(tr.0, |a| {
            if a == from {
                to
            } else if from < to && a > from && a <= to {
                a - 1
            } else if to < from && a >= to && a < from {
                a + 1
            } else {
                a
            }
        });
        Ok(())
    })
}

// ------------------------------------------------------------------ links
/// Every clip plus its linked partners: the given ones first, partners in track order.
pub fn expand_linked(s: &Sequence, clips: &[Id]) -> Vec<Id> {
    let mut seen = HashSet::default();
    let mut out: Vec<Id> = clips.iter().copied().filter(|c| seen.insert(*c)).collect();
    let links: HashSet<Id> = s.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0 && seen.contains(&c.id)).map(|c| c.link).collect();
    if !links.is_empty() {
        out.extend(s.tracks().flat_map(|t| &t.clips).filter(|c| links.contains(&c.link) && !seen.contains(&c.id)).map(|c| c.id));
    }
    out
}
/// Joins the clips (and the groups they already belong to) into one link.
/// The clips and the groups they are in become one group. A locked track never changes: members on it keep their link, and the others join it.
pub fn link(p: &mut Project, seq: Id, clips: &[Id]) -> Result<()> {
    in_place(p, seq, |e| {
        let sel = e.select(clips, true)?;
        ensure!(sel.len() > 1, "select at least two clips to link");
        let groups: HashSet<Id> = sel.iter().map(|s| e.c(s.tr, s.i).link).filter(|l| *l != 0).collect();
        // (link, track) of the members that cannot change
        let mut held: Vec<(Id, Tr)> = vec![];
        for tr in e.all().into_iter().filter(|tr| e.t(*tr).locked) {
            for c in e.t(tr).clips.iter().filter(|c| groups.contains(&c.link)) {
                if !held.iter().any(|h| h.0 == c.link) {
                    held.push((c.link, tr));
                }
            }
        }
        if let [first, second, ..] = held[..] {
            let (a, b) = (e.label(first.1), e.label(second.1));
            bail!("{a} and {b} are locked and hold members of different groups: unlock one of them, or unlink its clip");
        }
        let id = held.first().map_or_else(|| e.p.new_id(), |h| h.0);
        sel.iter().for_each(|s| e.cm(s.tr, s.i).link = id);
        Ok(())
    })
}
/// Captions (first) join the group of a clip (second); a clip without one gets one.
pub fn link_captions(p: &mut Project, seq: Id, pairs: &[(Id, Id)]) -> Result<()> {
    in_place(p, seq, |e| {
        for (caption, clip) in pairs {
            let (tr, i) = e.target(*caption)?;
            ensure!(tr.0 == TrackKind::Subtitle, "'{}' is no subtitle", e.c(tr, i).name);
            // (with itself it is no group)
            if caption == clip {
                continue;
            }
            let (to, k) = e.find(*clip)?;
            let mut link = e.c(to, k).link;
            if link == 0 {
                e.unlocked(to)?;
                link = e.p.new_id();
                e.cm(to, k).link = link;
            }
            if e.c(tr, i).link != link {
                let old = std::mem::replace(&mut e.cm(tr, i).link, link);
                e.note_thinned(old);
            }
        }
        Ok(())
    })
}
pub fn unlink(p: &mut Project, seq: Id, clips: &[Id]) -> Result<()> {
    in_place(p, seq, |e| {
        for s in e.select(clips, false)? {
            let old = std::mem::take(&mut e.cm(s.tr, s.i).link);
            e.note_thinned(old);
        }
        Ok(())
    })
}
pub fn set_enabled(p: &mut Project, seq: Id, clips: &[Id], on: bool) -> Result<()> {
    set_enabled_with(p, seq, clips, on, false)
}
/// `linked`: with what is linked to them; where that would change one on a locked track it is refused. Enabling takes back what one disabling did:
/// of the partners those that were disabled with the clip, and no partner of one that is on already.
pub fn set_enabled_with(p: &mut Project, seq: Id, clips: &[Id], on: bool, linked: bool) -> Result<()> {
    in_place(p, seq, |e| {
        let sel = e.select(clips, linked)?;
        // (link, which disabling) of what is enabled
        let back: HashSet<(Id, Id)> = sel.iter().filter(|s| s.explicit).map(|s| e.c(s.tr, s.i)).filter(|c| !c.enabled && c.link != 0).map(|c| (c.link, c.off_with)).collect();
        let now: HashSet<Id> = sel.iter().map(|s| (s, e.c(s.tr, s.i))).filter(|(s, c)| c.enabled != on && (!on || s.explicit || back.contains(&(c.link, c.off_with)))).map(|x| x.1.id).collect();
        let mut number: HashMap<Id, Id> = HashMap::default();
        if !on {
            let mut groups: HashMap<Id, Vec<ClipRef>> = sel.iter().filter(|s| now.contains(&s.id)).map(|s| (e.c(s.tr, s.i).link, vec![])).filter(|x| x.0 != 0).collect();
            // (one link nearly always: no table is asked for every clip)
            let one = if groups.len() == 1 { groups.keys().next().copied() } else { None };
            for c in e.s.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0 && one.is_none_or(|l| l == c.link)) {
                if let Some(v) = groups.get_mut(&c.link) {
                    v.push(c.clone())
                }
            }
            let mut groups: Vec<(Id, Vec<ClipRef>)> = groups.into_iter().collect();
            groups.sort_by_key(|g| g.0);
            for (link, all) in groups {
                // together with all that is linked: 0; else the number of one of them that says nothing else yet
                let used: HashSet<Id> = all.iter().filter(|c| !c.enabled).map(|c| c.off_with).collect();
                let n = if all.iter().all(|c| now.contains(&c.id)) { Some(0) } else { all.iter().map(|c| c.id).find(|i| now.contains(i) && !used.contains(i)) };
                number.insert(link, n.unwrap_or_else(|| e.p.new_id()));
            }
        }
        for s in sel.iter().filter(|s| now.contains(&s.id)) {
            let c = e.cm(s.tr, s.i);
            (c.enabled, c.off_with) = (on, number.get(&c.link).copied().unwrap_or(0));
        }
        Ok(())
    })
}

// ------------------------------------------------------------------ subtitles
/// A Title clip on a Subtitle track; overwrites what is there.
pub fn add_subtitle(p: &mut Project, seq: Id, track: Option<Id>, start: Time, dur: Time, text: &str) -> Result<Id> {
    tx(p, seq, |e| {
        let tr = e.target_track(TrackKind::Subtitle, track)?;
        let (a, b) = (e.snap(start), e.snap(start + dur));
        ensure!(a.0 >= 0 && dur.0 > 0, "a subtitle needs a start of at least 0 and a positive duration");
        let b = b.max(a + e.fd());
        e.carve(tr, a, b);
        e.relink();
        let name: String = text.lines().next().unwrap_or("").chars().take(40).collect();
        let mut c = Clip { id: e.p.new_id(), kind: ClipKind::Title, name, start: a, dur: b - a, ..Default::default() };
        c.gen_params.set_text("text", text);
        Ok(e.put(tr, c))
    })
}

// ------------------------------------------------------------------ queries
/// Clips overlapping [a, b), in track order.
pub fn clips_in_range(s: &Sequence, a: Time, b: Time, k: Option<TrackKind>) -> Vec<Id> {
    s.tracks()
        .filter(|t| k.is_none_or(|k| t.kind == k))
        .flat_map(|t| t.clips[t.lower_bound(a)..].iter().take_while(move |c| c.start < b))
        .map(|c| c.id)
        .collect()
}
/// Sorted unique cut points + markers.
pub fn edit_points(s: &Sequence) -> Vec<Time> {
    let clips = s.tracks().flat_map(|t| &t.clips).flat_map(|c| [c.start, c.end()]);
    let marks = s.markers.iter().filter(|m| !m.off).flat_map(|m| [m.t, m.t + m.dur]);
    let mut all: Vec<Time> = clips.chain(marks).collect();
    all.sort_unstable();
    all.dedup();
    all
}
/// The closest edit point after (dir > 0) or before t; t itself when there is none.
pub fn next_edit(s: &Sequence, t: Time, dir: i32) -> Time {
    let clips = s.tracks().flat_map(|t| &t.clips).flat_map(|c| [c.start, c.end()]);
    let marks = s.markers.iter().filter(|m| !m.off).flat_map(|m| [m.t, m.t + m.dur]);
    let all = clips.chain(marks);
    if dir > 0 { all.filter(|x| *x > t).min() } else { all.filter(|x| *x < t).max() }.unwrap_or(t)
}
