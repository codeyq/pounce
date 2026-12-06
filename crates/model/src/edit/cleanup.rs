//! Tracks of pictures put in order: what is seen stays the same at every time. Clips fall onto lower tracks where those are free, whole tracks come
//! together, kinds get tracks of their own, empty tracks go. Clips that a transition (or a cut that shows the same on) holds together go together.
use super::transaction::{Ed, Tr, tx};
use super::whole::on_air;
use crate::ParamSet;
use crate::model::*;
use crate::through::one_source;
use pn_base::*;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Arrange {
    #[default]
    Stay,
    /// Every clip onto the lowest track that it can have.
    Lowest,
    /// Tracks come together where one has room for all of the next one.
    Compact,
    /// Pictures, titles and graphics, adjustments: tracks of their own.
    ByKind,
}
impl Arrange {
    pub const IDS: [&'static str; 4] = ["stay", "lowest", "compact", "by_type"];
    pub fn parse(s: &str) -> Option<Arrange> {
        use Arrange::*;
        Self::IDS.iter().position(|x| *x == s).map(|i| [Stay, Lowest, Compact, ByKind][i])
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleanup<'a> {
    pub arrange: Arrange,
    /// Tracks of pictures, sounds and captions on which nothing lies and of which nothing is set go away; one of pictures and one of sound stays.
    pub remove_empty: bool,
    /// Only these clips (and what a transition holds together with them) go to another track; empty = all.
    pub clips: &'a [Id],
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanedUp {
    pub moved: Vec<Id>,
    /// Tracks that were made, and those that went (their label before).
    pub made: Vec<Id>,
    pub removed: Vec<(Id, String)>,
    /// Empty ones that stay, because something is set on them or they are locked.
    pub kept: Vec<Id>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Kind {
    Picture,
    Graphic,
    Adjustment,
}
fn kind_of(c: &Clip) -> Kind {
    match c.kind {
        ClipKind::Title | ClipKind::Generator => Kind::Graphic,
        ClipKind::Adjustment => Kind::Adjustment,
        _ => Kind::Picture,
    }
}
/// Clips of one track that stay together, in order.
#[derive(Clone)]
struct Unit {
    track: usize,
    clips: Vec<ClipRef>,
    stays: bool,
}
impl Unit {
    fn meets(&self, c: &Clip) -> bool {
        self.clips.iter().any(|x| x.start < c.end() && c.start < x.end())
    }
    fn over(&self, o: &Unit) -> bool {
        self.clips.first().unwrap().start < o.clips.last().unwrap().end() && o.clips.first().unwrap().start < self.clips.last().unwrap().end() && o.clips.iter().any(|c| self.meets(c))
    }
    fn kind(&self) -> Kind {
        kind_of(&self.clips[0])
    }
}
/// Touching clips that are seen in each other's transition, whose transition is none because they touch, or of which one goes on as the other: they stay
/// beside each other, and no others come to be so.
fn hold(l: &Clip, r: &Clip) -> bool {
    l.end() == r.start && (l.tail.is_some() || r.head.is_some() || one_source(l, r))
}
fn units(t: &Track, track: usize, stays: &dyn Fn(&Clip) -> bool) -> Vec<Unit> {
    let mut out: Vec<Unit> = vec![];
    for c in &t.clips {
        match out.last_mut().filter(|u| hold(u.clips.last().unwrap(), c)) {
            Some(u) => {
                u.stays |= stays(c);
                u.clips.push(c.clone())
            }
            None => out.push(Unit { track, clips: vec![c.clone()], stays: stays(c) }),
        }
    }
    out
}
/// The tracks as they become: lists of units. `new` counts tracks beyond those that are there.
struct Plan<'a> {
    s: &'a Sequence,
    on: Vec<Vec<Unit>>,
}
impl Plan<'_> {
    /// A clip of `from` looks on `to` as it does there.
    fn alike(&self, from: usize, to: usize) -> bool {
        let v = &self.s.video;
        let plain = |t: &Track| t.fx.is_empty() && !self.s.fixed(t);
        match v.get(to) {
            None => plain(&v[from]) && on_air(v, &v[from]) && !v.iter().any(|t| t.solo),
            Some(t) => from == to || plain(t) && plain(&v[from]) && (t.muted, t.solo) == (v[from].muted, v[from].solo),
        }
    }
    /// It lies apart from what is there, and touches nothing whose transitions would change.
    fn fits(&self, u: &Unit, to: usize) -> bool {
        let (first, last) = (u.clips.first().unwrap(), u.clips.last().unwrap());
        self.on[to].iter().all(|o| !u.over(o) && !hold(o.clips.last().unwrap(), first) && !hold(last, o.clips.first().unwrap()))
    }
    fn free(&self, u: &Unit, to: usize) -> bool {
        self.on[to].iter().all(|o| !u.over(o))
    }
}
fn arranged(s: &Sequence, how: Arrange, only: &[Id]) -> Vec<Vec<Unit>> {
    let v = &s.video;
    let stays = |c: &Clip| !only.is_empty() && !only.contains(&c.id);
    let all: Vec<Vec<Unit>> = v
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let mut u = units(t, k, &stays);
            if s.fixed(t) || !t.fx.is_empty() {
                u.iter_mut().for_each(|u| u.stays = true)
            }
            u
        })
        .collect();
    let mut p = Plan { s, on: vec![vec![]; v.len()] };
    match how {
        Arrange::Stay => return all,
        Arrange::Lowest => {
            for (k, list) in all.into_iter().enumerate() {
                for u in list {
                    let mut to = k;
                    if !u.stays {
                        // it falls as far as nothing lies under it, and stays at the lowest place that fits
                        for j in (0..k).rev() {
                            if !p.free(&u, j) {
                                break;
                            }
                            if p.alike(k, j) && p.fits(&u, j) {
                                to = j
                            }
                        }
                    }
                    p.on[to].push(u);
                }
            }
        }
        Arrange::Compact => {
            for (k, list) in all.into_iter().enumerate() {
                let mut to = k;
                if !list.is_empty() && list.iter().all(|u| !u.stays) {
                    for j in (0..k).rev() {
                        if !list.iter().all(|u| p.free(u, j)) {
                            break;
                        }
                        if p.alike(k, j) && list.iter().all(|u| p.fits(u, j)) {
                            to = j
                        }
                    }
                }
                p.on[to].extend(list);
            }
        }
        Arrange::ByKind => {
            // (what each track is for; those with what stays on them are for nobody else)
            let mut of: Vec<Option<Kind>> = vec![None; v.len()];
            let blocked: Vec<bool> = all.iter().map(|l| l.iter().any(|u| u.stays)).collect();
            let mut done: Vec<(usize, Unit)> = vec![];
            for (k, list) in all.into_iter().enumerate() {
                for u in list {
                    // above everything that it lies over
                    let least = done.iter().filter(|(_, o)| u.over(o)).map(|(t, _)| t + 1).max().unwrap_or(0);
                    let to = if u.stays {
                        k
                    } else {
                        let there = |j: &usize| !blocked.get(*j).copied().unwrap_or(false) && p.alike(k, *j) && of[*j].is_none_or(|x| x == u.kind()) && p.fits(&u, *j);
                        (least..p.on.len()).find(there).unwrap_or_else(|| {
                            p.on.push(vec![]);
                            of.push(None);
                            p.on.len() - 1
                        })
                    };
                    // what stays cannot lie over what had to go above it: then all of it stays as it is
                    if u.stays && to < least || p.on.len() > crate::limits::TRACKS || p.on.len() > v.len() && !p.alike(k, v.len()) {
                        return arranged(s, Arrange::Stay, only);
                    }
                    of[to].get_or_insert(u.kind());
                    done.push((to, u.clone()));
                    p.on[to].push(u);
                }
            }
        }
    }
    p.on
}
/// Nothing is set on it that a person would miss.
fn bare(t: &Track) -> bool {
    let plain = Track { id: t.id, kind: t.kind, name: t.name.clone(), height: t.height, sync_lock: t.sync_lock, target: t.target, auto_select: t.auto_select, style: t.style.clone(), ..Default::default() };
    *t == plain
}
impl Ed<'_> {
    fn sweep(&mut self, out: &mut CleanedUp) -> Vec<Id> {
        let mut go = vec![];
        for kind in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
            let list = self.s.list(kind);
            let mut left = list.len();
            for t in list.iter().rev().filter(|t| t.clips.is_empty()) {
                    let hears = |p: &ParamSet| crate::duck::LISTENS.iter().any(|(k, _)| crate::duck::named(p, k) == Some(t.id));
                let wired = kind == TrackKind::Audio && (self.s.audio.iter().any(|x| hears(&x.audio) || crate::duck::fx_hears(&x.afx, t.id)) || self.s.buses.iter().any(|x| hears(&x.audio) || crate::duck::fx_hears(&x.afx, t.id)) || hears(&self.s.master));
                if self.s.fixed(t) || !bare(t) || wired {
                    out.kept.push(t.id);
                } else if left > 1 || kind == TrackKind::Subtitle {
                    left -= 1;
                    go.push(t.id);
                }
            }
        }
        go
    }
}
/// Puts the tracks of a timeline in order.
pub fn clean_up(p: &mut Project, seq: Id, what: &Cleanup) -> Result<CleanedUp> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    ensure!(!s.multicam, "'{}' is a multicam timeline: its tracks are its angles", s.name);
    for c in what.clips {
        let (t, ..) = s.find(*c).with_context(|| format!("no clip with id {c}"))?;
        ensure!(t.kind == TrackKind::Video, "'{}' is no picture: tracks of pictures are put in order", s.clip(*c).map_or("", |c| c.name.as_str()));
    }
    let mut out = CleanedUp::default();
    tx(p, seq, |e| {
        let plan = arranged(&s, what.arrange, what.clips);
        let changed: Vec<usize> = (0..plan.len()).filter(|k| plan[*k].iter().any(|u| u.track != *k) || s.video.get(*k).is_some_and(|t| t.clips.len() != plan[*k].iter().map(|u| u.clips.len()).sum::<usize>())).collect();
        let main = e.t(Tr(TrackKind::Video, 0)).id;
        ensure!(!e.s.gapless || !changed.contains(&0), "'{}' is gapless: putting its tracks in order would change its primary storyline ({}); clips=[...] names those that may go", e.s.name, e.s.track_label(main));
        for k in &changed {
            while *k >= e.s.video.len() {
                let tr = e.new_track(TrackKind::Video, None, "")?;
                out.made.push(e.t(tr).id);
            }
            e.unlocked(Tr(TrackKind::Video, *k))?;
            let mut clips: Vec<ClipRef> = plan[*k].iter().flat_map(|u| &u.clips).cloned().collect();
            clips.sort_by_key(|c| c.start);
            out.moved.extend(plan[*k].iter().filter(|u| u.track != *k).flat_map(|u| u.clips.iter().map(|c| c.id)));
            e.tm(Tr(TrackKind::Video, *k)).clips = clips;
        }
        if what.remove_empty {
            let go = e.sweep(&mut out);
            for id in go {
                let tr = e.track(id)?;
                out.removed.push((id, s.track_label(id)));
                e.drop_track(tr);
            }
        }
        Ok(())
    })?;
    out.kept.sort_unstable();
    Ok(out)
}
/// At each time at which something begins or ends: what is shown there from below to above (clip, and whether its track is seen).
pub fn stack(s: &Sequence, t: Time) -> Vec<Id> {
    s.video.iter().filter(|k| on_air(&s.video, k)).filter_map(|k| k.at(t)).map(|x| x.1.id).collect()
}
