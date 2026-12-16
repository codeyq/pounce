//! Primitives every operation is built from: trimming one clip, cutting, clearing, rippling, and new identities for copies.
use super::source::Src;
use super::transaction::{Cut, Ed, Sel, Tr};
use crate::model::*;
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

// ------------------------------------------------------------------ clip primitives (content stays put)
/// Moves the head by d (> 0 trims); tail, content and keyframes stay where they are.
pub(crate) fn trim_head(c: &mut Clip, d: Time, src: &Src) {
    let was = (c.key_origin, c.dur);
    // the part of a fade stays on its content, a whole one at its edge
    if c.fade_in_part.before.0 > 0 {
        let whole = c.fade_in + c.fade_in_part.before;
        let x = &mut c.fade_in_part;
        x.before = (x.before + d).max(Time::ZERO);
        c.fade_in = (whole - x.before).max(Time::ZERO);
    }
    c.life.before = if c.life.before.0 > 0 { (c.life.before + d).max(Time::ZERO) } else { Time::ZERO };
    c.start += d;
    c.dur -= d;
    c.key_origin += d;
    if c.has_source() && !src.still && !c.freeze && c.remap.len() < 2 && !c.reverse {
        c.src_in = src.settle(c.src_in + scale_up(d, c.speed), c).max(Time::ZERO);
    }
    refresh_src_in(c);
    super::keys_go::go(c, was.0, was.1);
}
/// Moves the tail by d (> 0 extends); head, content and keyframes stay where they are.
pub(crate) fn trim_tail(c: &mut Clip, d: Time, src: &Src) {
    let was = (c.key_origin, c.dur);
    if c.fade_out_part.after.0 > 0 {
        let whole = c.fade_out + c.fade_out_part.after;
        let x = &mut c.fade_out_part;
        x.after = (x.after - d).max(Time::ZERO);
        c.fade_out = (whole - x.after).max(Time::ZERO);
    }
    c.life.after = if c.life.after.0 > 0 { (c.life.after - d).max(Time::ZERO) } else { Time::ZERO };
    c.dur += d;
    if c.has_source() && !src.still && !c.freeze && c.remap.len() < 2 && c.reverse {
        c.src_in = src.settle(c.src_in - scale_up(d, c.speed), c).max(Time::ZERO);
    }
    refresh_src_in(c);
    super::keys_go::go(c, was.0, was.1);
}
/// `src_in` is the smallest source time used, also under a speed ramp.
pub(crate) fn refresh_src_in(c: &mut Clip) {
    if c.has_source() && !c.freeze && c.remap.len() > 1 {
        c.src_in = c.source_range().0.max(Time::ZERO);
    }
}
/// d / |speed|, rounded down.
pub(crate) fn unscale(d: Time, speed: f64) -> Time {
    let s = speed.abs();
    match small_ratio(s) {
        Some((n, k)) if n > 0 => Time(mul_div_floor(d.0, k, n)),
        _ => Time((d.0 as f64 / s.max(1e-9) * (1.0 + 5e-16)).floor() as i64),
    }
}
/// Part of a transition that lies before / after its cut.
pub(crate) fn before_cut(t: &Transition) -> Time {
    Time((t.dur.0 as f64 * t.align.clamp(0.0, 1.0) as f64).round() as i64)
}
pub(crate) fn after_cut(t: &Transition) -> Time {
    t.dur - before_cut(t)
}

/// Copy of a grade with new node and window ids.
pub(crate) fn fresh_grade(p: &mut Project, g: &Grade) -> Grade {
    let mut g = g.clone();
    let map: HashMap<Id, Id> = g.nodes.iter().map(|n| (n.id, p.new_id())).collect();
    map.iter().for_each(|(a, b)| crate::copies::of(*a, *b));
    g.map_ids(|id: Id| map.get(&id).copied().unwrap_or(0));
    for n in &mut g.nodes {
        n.windows.iter_mut().for_each(|w| w.id = p.new_id());
    }
    g
}
/// A copy of an effect: an id of its own, its outlines too.
pub fn fresh_fx(p: &mut Project, e: &mut Effect) {
    let was = std::mem::replace(&mut e.id, p.new_id());
    crate::copies::of(was, e.id);
    e.masks.iter_mut().for_each(|m| Arc::make_mut(m).id = p.new_id());
}
/// New ids for a copied clip and everything inside it. The link is left to the caller.
pub fn fresh_ids(p: &mut Project, c: &mut Clip) {
    let id = p.new_id();
    fresh_inside(p, c, id)
}
/// A clip that comes back as it was: where somebody else has a number of something inside it by now, what is inside gets new ones.
pub fn fresh_where_taken(p: &mut Project, c: &mut Clip) {
    let inside = |c: &Clip, out: &mut dyn FnMut(Id)| {
        c.fx.iter().chain(&c.afx).for_each(|e| {
            out(e.id);
            e.masks.iter().for_each(|m| out(m.id))
        });
        c.grade.iter().chain(&c.versions).flat_map(|g| &g.nodes).for_each(|n| {
            out(n.id);
            n.windows.iter().for_each(|w| out(w.id))
        })
    };
    let mut mine = std::collections::HashSet::new();
    inside(c, &mut |id| drop(mine.insert(id)));
    let mut taken = false;
    // (of timelines that are not read, those whose text has one of these numbers)
    let of: Vec<&SequenceRef> = p.sequences.having_ids(mine.iter().copied().collect()).collect();
    let others = of.iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).filter(|x| x.id != c.id);
    others.for_each(|x| inside(x, &mut |id| taken |= mine.contains(&id)));
    for s in of {
        let fx = s.master_fx.iter().chain(&s.fx).chain(s.buses.iter().flat_map(|b| &b.afx)).chain(s.tracks().flat_map(|t| t.afx.iter().chain(&t.fx)));
        taken |= fx.map(|e| e.id).any(|id| mine.contains(&id))
    }
    if taken {
        let id = c.id;
        fresh_inside(p, c, id)
    }
}
fn fresh_inside(p: &mut Project, c: &mut Clip, id: Id) {
    let before = crate::links::linked(c).then(|| c.clone());
    c.id = id;
    c.fx.iter_mut().chain(&mut c.afx).for_each(|e| fresh_fx(p, e));
    c.markers.iter_mut().for_each(|m| m.id = p.new_id());
    if let Some(g) = c.grade.take() {
        c.grade = Some(Arc::new(fresh_grade(p, &g)));
    }
    for v in &mut c.versions {
        *v = Arc::new(fresh_grade(p, v));
    }
    if let Some(old) = before {
        crate::links::follow_copy(&old, c);
    }
}
/// Gives every group of copied clips its own link; a copy without a copied partner is unlinked.
pub(crate) fn fresh_links<'c>(p: &mut Project, clips: impl Iterator<Item = &'c mut Clip>) {
    let mut clips: Vec<&mut Clip> = clips.collect();
    let mut n: HashMap<Id, usize> = HashMap::new();
    clips.iter().for_each(|c| *n.entry(c.link).or_default() += 1);
    let mut map: HashMap<Id, Id> = HashMap::new();
    for c in &mut clips {
        c.link = if c.link == 0 || n[&c.link] < 2 { 0 } else { *map.entry(c.link).or_insert_with(|| p.new_id()) };
    }
}

/// What a clip shows counts from its beginning or to its end, so the parts of it have to know what they are parts of.
pub fn lives(t: &Track, c: &Clip) -> bool {
    let animated = |p: &crate::params::ParamSet| ["anim_in", "anim_out", "roll"].iter().any(|i| p.find(i).is_some());
    c.life != Beyond::default()
        || match c.kind {
            ClipKind::Title => t.kind == TrackKind::Video || animated(&c.gen_params) || animated(&t.style),
            ClipKind::Generator => ["countdown", "timer"].contains(&&*c.generator),
            ClipKind::Comp => true,
            _ => false,
        }
        // (what an effect draws may come with the clip and leave with it, whatever the clip is)
        || c.fx.iter().any(|f| f.comp != 0)
        || crate::links::linked(c)
}
/// Cuts d off its beginning: the rest shows on what it showed (a trim on purpose, `trim_head`, has the fade at its new edge).
pub(crate) fn cut_head(c: &mut Clip, d: Time, lives: bool, src: &Src) {
    let (fades, life) = (c.fades_behind(c.start + d), c.life.before + d);
    // (so do its keyframes, whatever they do with a trim)
    let go = std::mem::take(&mut c.keys_go);
    trim_head(c, d, src);
    c.keys_go = go;
    c.set_fades(fades);
    if lives {
        c.life.before = life
    }
}
/// The same for its end.
pub(crate) fn cut_tail(c: &mut Clip, d: Time, lives: bool, src: &Src) {
    let (fades, life) = (c.fades_before(c.end() - d), c.life.after + d);
    let go = std::mem::take(&mut c.keys_go);
    trim_tail(c, -d, src);
    c.keys_go = go;
    c.set_fades(fades);
    if lives {
        c.life.after = life
    }
}
/// Behind everything.
pub(super) const FAR: Time = Time(super::transaction::MAX_TIMELINE.0 * 2);
impl Ed<'_> {
    // -------------------------------------------------------------- placing and clearing
    /// Inserts into free space.
    pub fn put(&mut self, tr: Tr, c: Clip) -> Id {
        self.put_ref(tr, Arc::new(c))
    }
    /// The same for one that is as it was on another track.
    pub fn put_ref(&mut self, tr: Tr, c: ClipRef) -> Id {
        let (id, t) = (c.id, self.tm(tr));
        let i = t.clips.partition_point(|x| x.start < c.start);
        debug_assert!(t.clips.get(i).is_none_or(|n| n.start >= c.end()) && (i == 0 || t.clips[i - 1].end() <= c.start), "put over a clip");
        t.clips.insert(i, c);
        id
    }
    /// Removes clips (indices valid before the call) and returns them in the given order.
    pub fn take(&mut self, sel: &[Sel]) -> Vec<(Tr, Clip)> {
        let mut out: Vec<(Tr, Clip)> = Vec::with_capacity(sel.len());
        for s in sel {
            let c = self.s.list(s.tr.0)[s.tr.1].clips[s.i].clone();
            self.note_gone(s.tr, c.link);
            out.push((s.tr, Arc::unwrap_or_clone(c)));
        }
        let mut gone: HashMap<Tr, HashSet<Id>> = HashMap::new();
        sel.iter().for_each(|s| {
            gone.entry(s.tr).or_default().insert(s.id);
        });
        for (tr, ids) in gone {
            self.tm(tr).clips.retain(|c| !ids.contains(&c.id));
        }
        out
    }
    /// A clip with this link went from a track.
    fn note_gone(&mut self, tr: Tr, link: Id) {
        self.note_thinned(link);
        if tr.0 != TrackKind::Subtitle {
            self.lost.insert(link);
        }
    }
    pub fn note_thinned(&mut self, link: Id) {
        if link != 0 {
            self.thinned.insert(link);
        }
    }
    /// Divides clips[i] at t (strictly inside); the right part gets index i + 1 and new ids. Call `relink` when the cut is complete.
    pub fn split_at(&mut self, tr: Tr, i: usize, t: Time) -> Id {
        let c = self.c(tr, i);
        debug_assert!(c.start < t && t < c.end());
        let src = self.src(tr, c);
        let (mut l, mut r) = (c.clone(), c.clone());
        let at = l.local_time(t);
        (l.markers, r.markers) = std::mem::take(&mut l.markers).into_iter().partition(|m| m.t < at);
        let markers = std::mem::take(&mut r.markers);
        fresh_ids(self.p, &mut r);
        r.markers = markers;
        // both show on what they showed
        let (start, end, lives) = (l.start, l.end(), lives(self.t(tr), &l));
        cut_tail(&mut l, end - t, lives, &src);
        cut_head(&mut r, t - start, lives, &src);
        (l.tail, r.head) = (None, None);
        let id = r.id;
        super::gapless::cut(id, l.id);
        self.cuts.push(Cut { link: r.link, a: t, b: t, text: tr.0 == TrackKind::Subtitle });
        let t = self.tm(tr);
        t.clips[i] = Arc::new(l);
        t.clips.insert(i + 1, Arc::new(r));
        id
    }
    /// Divides the clip crossing t, if any.
    pub fn split_track(&mut self, tr: Tr, t: Time) -> Option<Id> {
        let (i, c) = self.t(tr).at(t)?;
        (c.start < t).then(|| self.split_at(tr, i, t))
    }
    /// Clears [a, b): clips inside go, clips reaching in are trimmed, a clip spanning it is divided.
    pub fn carve(&mut self, tr: Tr, a: Time, b: Time) {
        let mut i = self.t(tr).lower_bound(a);
        let mut gone = 0;
        while let Some(c) = self.t(tr).clips.get(i + gone) {
            let (start, end) = (c.start, c.end());
            if start >= b {
                break;
            }
            let (src, lives) = (self.src(tr, c), lives(self.t(tr), c));
            if start < a && end > b {
                self.split_at(tr, i, a);
                let cut = self.cuts.last_mut().unwrap();
                cut.b = b;
                cut_head(self.cm(tr, i + 1), b - a, lives, &src);
                break;
            } else if start < a {
                let l = self.cm(tr, i);
                cut_tail(l, end - a, lives, &src);
                l.tail = None;
                i += 1;
            } else if end > b {
                let r = self.cm(tr, i + gone);
                cut_head(r, b - start, lives, &src);
                r.head = None;
                break;
            } else {
                let link = c.link;
                self.note_gone(tr, link);
                gone += 1;
            }
        }
        if gone > 0 {
            self.tm(tr).clips.drain(i..i + gone);
        }
    }
    /// Moves marker ends through a monotonic map.
    pub fn map_markers(&mut self, f: impl Fn(Time) -> Time) {
        self.rippled = true;
        super::gapless::rippled();
        self.went.opened.push((crate::went::MARKS, f(FAR) - FAR));
        for m in &mut self.s.markers {
            let end = if m.dur.0 > 0 { f(m.t + m.dur) } else { Time::ZERO };
            m.t = f(m.t);
            if m.dur.0 > 0 {
                m.dur = (end - m.t).max(Time::ZERO);
            }
        }
    }
}
