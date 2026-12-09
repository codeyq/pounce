//! Removing, moving, cutting, joining, ranges and gaps.
use super::PlaceMode;
use super::gapless::Dropped;
use super::primitives::{fresh_ids, fresh_links, trim_head};
use super::ripple::{Step, Table};
use super::source::SLOP;
use super::transaction::{Ed, Sel, Tr, tx};
use crate::model::*;
use crate::params::{ParamSchema, ParamSet};
use crate::schemas;
use pn_base::*;
use crate::ids::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

impl Ed<'_> {
    /// The named tracks (which must be unlocked), or every unlocked track.
    pub(super) fn tracks_or_all(&self, ids: &[Id]) -> Result<Vec<Tr>> {
        if ids.is_empty() {
            return Ok(self.open_tracks());
        }
        ids.iter().map(|id| self.track(*id).and_then(|tr| self.unlocked(tr).map(|_| tr))).collect()
    }
    /// The same for [a, b): of all tracks both of a pair are cut, or the edit is refused.
    fn cut_out_of(&self, ids: &[Id], a: Time, b: Time) -> Result<Vec<Tr>> {
        let on = self.tracks_or_all(ids)?;
        Ok(if ids.is_empty() { self.with_locked_partners(on, a, b) } else { on })
    }
    /// These without the captions that only go along with their clips (G-97 h).
    fn shapes(&self, sel: &[Sel], linked: bool) -> Vec<Sel> {
        let text = |s: &Sel| s.tr.0 == TrackKind::Subtitle;
        let links: HashSet<Id> = sel.iter().filter(|s| linked && !text(s)).map(|s| self.c(s.tr, s.i).link).filter(|l| *l != 0).collect();
        sel.iter().filter(|s| !text(s) || !links.contains(&self.c(s.tr, s.i).link)).copied().collect()
    }
    fn spans(&self, sel: &[Sel]) -> Vec<(Tr, Time, Time)> {
        sel.iter().map(|s| (s.tr, self.c(s.tr, s.i).start, self.c(s.tr, s.i).end())).collect()
    }
    /// Tracks on which clips linked to a clip under t (on `tracks`) also cross t.
    fn linked_across(&self, t: Time, tracks: &[Tr]) -> Vec<Tr> {
        let link = |tr: Tr| self.t(tr).at(t).filter(|(_, c)| c.start < t).map_or(0, |(_, c)| c.link);
        // (a caption is not divided because the clip under it is, and the clip not because the caption is)
        let text = |tr: Tr| tr.0 == TrackKind::Subtitle;
        let links: Vec<(bool, Id)> = tracks.iter().map(|tr| (text(*tr), link(*tr))).filter(|l| l.1 != 0).collect();
        self.all().into_iter().filter(|tr| !tracks.contains(tr) && links.contains(&(text(*tr), link(*tr)))).collect()
    }
    /// Range [a, b) on the frame grid.
    fn range(&self, a: Time, b: Time) -> Result<(Time, Time)> {
        let (a, b) = (self.snap(a), self.snap(b));
        ensure!(a.0 >= 0 && b > a, "the range must start at 0 or later and be at least one frame long");
        Ok((a, b))
    }
}

/// Ripple closes the time that became empty on the edited tracks.
pub fn remove_clips(p: &mut Project, seq: Id, clips: &[Id], ripple: bool, linked: bool) -> Result<()> {
    tx(p, seq, |e| {
        let sel = e.select(clips, linked)?;
        let gone = e.spans(&e.shapes(&sel, linked));
        e.links = linked;
        if ripple {
            e.check_locked_partners(sel.iter().map(|s| (s.tr, s.i)))?;
        }
        e.take(&sel);
        if ripple {
            let ranges = e.closable(gone, &[]);
            e.close_ranges(&ranges)?;
        }
        Ok(())
    })
}

/// Move by dt and d_track (same-kind track offset; tracks above the last are created). Named clips change track; clips pulled in by
/// a link only follow when a named clip is of their kind. Overwrite carves what is underneath. Insert takes the clips out, closes
/// the time they leave and ripple-inserts them at their old start + dt: clips of following tracks that lie wholly over or under that
/// time travel along.
/// copy = leave originals. dt is clamped at 0 on the left edge. Returns moved/copied ids in track order.
pub fn move_clips(
    p: &mut Project,
    seq: Id,
    clips: &[Id],
    dt: Time,
    d_track: i32,
    mode: PlaceMode,
    copy: bool,
    linked: bool,
) -> Result<Vec<Id>> {
    tx(p, seq, |e| {
        ensure!(matches!(mode, PlaceMode::Overwrite | PlaceMode::Insert), "clips can be moved by overwrite or insert only");
        // (on a storyline without gaps clips change their order: nothing there is covered)
        let (mut mode, mut dt) = (mode, dt);
        if e.s.gapless && mode == PlaceMode::Overwrite {
            match e.dropped(clips, dt, d_track, copy, linked)? {
                Dropped::Beside => {}
                Dropped::Between(d) => (mode, dt) = (PlaceMode::Insert, d),
                Dropped::There(ids) => return Ok(ids),
            }
        }
        let sel = e.select(clips, linked)?;
        e.links = linked;
        if mode == PlaceMode::Insert && !copy {
            e.check_locked_partners(sel.iter().map(|s| (s.tr, s.i)))?;
        }
        // (captions that go with their clips say nothing about where: G-97 h)
        let shapes = e.shapes(&sel, linked);
        let text = |tr: Tr| tr.0 == TrackKind::Subtitle;
        let alone = shapes.len() == sel.len();
        let with: HashSet<Tr> = shapes.iter().filter(|s| text(s.tr)).map(|s| s.tr).collect();
        let (a, b) = e.spans(&shapes).iter().fold((Time::MAX, Time::ZERO), |(a, b), s| (a.min(s.1), b.max(s.2)));
        let dt = e.snap(dt).max(-e.s.rate.snap_down(a));
        // destination tracks
        let named: HashSet<TrackKind> = sel.iter().filter(|s| s.explicit).map(|s| s.tr.0).collect();
        let offset = |k: TrackKind| if named.contains(&k) { d_track } else { 0 };
        let mut to = Vec::with_capacity(sel.len());
        for s in &sel {
            let i = s.tr.1 as i32 + offset(s.tr.0);
            ensure!(i >= 0, "'{}' cannot move {} tracks down from {}", e.c(s.tr, s.i).name, -offset(s.tr.0), e.label(s.tr));
            while e.s.list(s.tr.0).len() <= i as usize {
                e.new_track(s.tr.0, None, "")?;
            }
            let tr = Tr(s.tr.0, i as usize);
            // a partner that stays on its track is looked at when the edit ends
            if s.explicit || tr != s.tr {
                e.unlocked(tr)?;
            }
            to.push(tr);
        }
        let gone = e.spans(&shapes);
        let mut moving: Vec<(Tr, Clip)> = if copy {
            let mut v: Vec<Clip> = sel.iter().map(|s| e.c(s.tr, s.i).clone()).collect();
            v.iter_mut().for_each(|c| fresh_ids(e.p, c));
            fresh_links(e.p, v.iter_mut());
            to.iter().copied().zip(v).collect()
        } else {
            to.iter().copied().zip(e.take(&sel).into_iter().map(|x| x.1)).collect()
        };
        // (what would begin before the timeline does: captions in front of their clips)
        for (tr, c) in moving.iter_mut().filter(|x| x.1.start + dt < Time::ZERO) {
            let src = e.src(*tr, c);
            if c.end() + dt >= e.fd() {
                trim_head(c, -(c.start + dt), &src);
                if !copy {
                    e.report.shorten(c.id)
                }
            } else {
                c.start = -dt
            }
        }
        let mut marks: Vec<Marker> = vec![];
        if mode == PlaceMode::Insert {
            let mut into: Vec<Tr> = to.iter().filter(|tr| alone || !text(**tr) || !with.is_empty()).copied().collect();
            into.sort_by_key(|t| (t.0 as u8, t.1));
            into.dedup();
            let ranges = if copy { vec![] } else { e.closable(gone, &into) };
            let close = e.closing(&ranges);
            // where it opens, as a time before the edit
            let before = {
                let q = e.s.rate.snap_down(a + dt);
                e.insides(&ranges).iter().fold(q, |q, r| if q > r.0 { q + (r.1 - r.0) } else { q })
            };
            // time opens at a frame, also where sound begins between two
            let q = e.s.rate.snap_down(a + dt);
            if !alone {
                e.close_captions(&[], &ranges.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), &close, &[], 0)?;
            }
            // linked partners of what it falls into are cut there too (G-97 a)
            let (captions, with): (Vec<_>, Vec<_>) = e.insert_after(&into, before, &close).into_iter().partition(|x| text(x.0));
            let mut came: HashMap<Id, Time> = with.iter().flat_map(|(tr, m)| m.iter().map(|m| (e.c(*tr, m.0).id, m.1))).collect();
            let links: Vec<Id> = into.iter().filter_map(|tr| e.t(*tr).at(before).filter(|(_, c)| c.start < before && c.link != 0).map(|(_, c)| c.link)).collect();
            // (captions of what it falls into are cut too, and go with the parts that they lie over)
            for tr in into.iter().chain(with.iter().chain(&captions).map(|x| &x.0)) {
                let left = e.t(*tr).at(before).map(|(_, c)| c.id);
                if let Some(right) = e.split_track(*tr, before)
                    && let Some(d) = left.and_then(|l| came.get(&l).copied())
                {
                    came.insert(right, d);
                }
            }
            e.relink();
            let with: Vec<Tr> = with.into_iter().map(|x| x.0).collect();
            into.extend(&with);
            let (ranges, len) = (e.insides(&ranges), e.whole(b + dt - q));
            let mut edited = Ed::own_of(&close);
            edited.extend(into.iter().filter(|tr| !edited.contains(tr)).copied().collect::<Vec<_>>());
            if e.s.audio.iter().any(|t| t.feed.layer_of != 0) {
                let mut at: Vec<Time> = ranges.iter().flat_map(|r| [r.0, r.1]).collect();
                at.push(before);
                e.layers_go(&edited, &at)
            }
            let open = [Step { at: q, d: len, own: into.iter().map(|tr| (*tr, q)).collect() }];
            // the edited tracks close their own gaps, then they open: with them go their partners on the others
            let mine: Vec<Tr> = edited.iter().filter(|tr| !with.contains(tr)).copied().collect();
            let closed = e.where_own_go(&mine, &close);
            let opens: Vec<Table> = edited.iter().map(|tr| e.own_table(*tr, &open)).collect();
            // the other tracks in one go: the time that closes, the time that opens, and what rides along
            let by = |tr: Tr, c: &Clip| {
                if let Some(i) = edited.iter().position(|x| *x == tr) {
                    let d = match closed.iter().find(|x| x.0 == tr) {
                        Some(x) => x.2.at(c.start),
                        None => came.get(&c.id).copied().unwrap_or_default(),
                    };
                    return d + opens[i].at(c.start + d);
                }
                if let Some((_, y, _)) = ranges.iter().find(|(x, y, _)| c.start >= *x && c.start < *y) {
                    return if c.end() <= *y { dt } else { Time::ZERO };
                }
                let closed = ranges.iter().filter(|r| c.start >= r.1).fold(Time::ZERO, |d, r| d + r.0 - r.1);
                if c.start + closed >= q { closed + len } else { closed }
            };
            let mut points: Vec<Time> = ranges.iter().flat_map(|r| [r.0, r.1]).collect();
            points.push(before);
            let others = e.followers(&edited, &points, &by, false);
            e.opens(&edited, &others, &by, close.iter().fold(len, |t, s| t + s.d));
            // (what rides on the clips that are moved is moved with them, by hand)
            let rides = |c: &Clip| ranges.iter().any(|r| c.start >= r.0 && c.end() <= r.1);
            let riding: Vec<Id> = others.iter().flat_map(|(tr, m)| m.iter().map(|m| (*tr, m.0))).map(|(tr, i)| e.c(tr, i)).filter(|c| rides(c)).map(|c| c.id).collect();
            e.went.rides.extend(riding);
            e.shift_clips(others)?;
            for (x, y, _) in &ranges {
                marks.extend(e.s.markers.extract_if(.., |m| m.t >= *x && m.t < *y));
            }
            e.went.rides.extend(marks.iter().map(|m| m.id));
            e.ripple_on(&mine, &close)?;
            let moves = with.iter().map(|tr| (*tr, e.t(*tr).clips.iter().enumerate().filter_map(|(i, c)| Some((i, came.get(&c.id).copied()?))).filter(|m| m.1.0 != 0).collect())).collect();
            e.shift_clips(moves)?;
            e.close_markers(&ranges);
            // (partners that stay whole, as where links are ignored, are named)
            let across = |e: &Ed, tr: Tr| e.t(tr).at(q).filter(|(_, c)| c.start < q && c.link != 0).map(|(_, c)| c.link);
            for tr in e.all().into_iter().filter(|tr| !into.contains(tr)) {
                if across(e, tr).is_some_and(|l| links.contains(&l)) {
                    let id = e.t(tr).id;
                    e.report.stay(id);
                }
            }
            for tr in &into {
                e.split_track(*tr, q);
            }
            e.relink();
            e.ripple_on(&edited, &open)?;
            e.map_markers(|t| if t >= q { t + len } else { t });
        } else {
            e.beside_connected(&mut moving, dt)?;
            for (tr, c) in &moving {
                e.carve(*tr, c.start + dt, c.end() + dt);
            }
        }
        let ids = moving.iter().map(|(_, c)| c.id).collect();
        let beside = !alone;
        for (tr, mut c) in moving.drain(..) {
            c.start += dt;
            if beside && text(tr) {
                e.tm(tr).clips.push(Arc::new(c));
                e.part_captions(tr)?;
                continue;
            }
            e.put(tr, c);
        }
        e.s.markers.extend(marks.into_iter().map(|m| Marker { t: m.t + dt, ..m }));
        Ok(ids)
    })
}

// ------------------------------------------------------------------ cutting
/// tracks empty = all unlocked. Returns the right-hand clips (none when nothing is there to cut).
pub fn split(p: &mut Project, seq: Id, t: Time, tracks: &[Id], linked: bool) -> Result<Vec<Id>> {
    tx(p, seq, |e| {
        let t = e.snap(t);
        let mut on = e.tracks_or_all(tracks)?;
        if linked {
            on.extend(e.linked_across(t, &on));
        }
        let out = on.into_iter().filter_map(|tr| e.split_track(tr, t)).collect();
        e.relink();
        Ok(out)
    })
}
/// A stretch of time on some tracks (none = all unlocked) as clips of its own: cut at both ends, like two splits. Returns what lies in it, track by track.
pub fn cut_out(p: &mut Project, seq: Id, from: Time, to: Time, tracks: &[Id], linked: bool) -> Result<Vec<Id>> {
    let (from, to) = tx(p, seq, |e| e.range(from, to))?;
    for t in [from, to] {
        split(p, seq, t, tracks, linked)?;
    }
    let s = p.seq(seq).context("no such timeline")?;
    let on = |t: &Track| if tracks.is_empty() { !t.locked } else { tracks.contains(&t.id) };
    Ok(s.tracks().filter(|t| on(t)).flat_map(|t| &t.clips).filter(|c| c.start >= from && c.end() <= to).map(|c| c.id).collect())
}
pub fn split_clip(p: &mut Project, seq: Id, clip: Id, t: Time, linked: bool) -> Result<Id> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        e.cut(tr, i, t, linked)
    })
}
impl Ed<'_> {
    /// Cuts one clip (and its linked partners) at t; returns the right part.
    pub(crate) fn cut(&mut self, tr: Tr, i: usize, t: Time, linked: bool) -> Result<Id> {
        let (t, c) = (self.snap(t), self.c(tr, i));
        ensure!(c.start < t && t < c.end(), "{} is not inside '{}' ({} to {})", self.tc(t), c.name, self.tc(c.start), self.tc(c.end()));
        let link = c.link;
        let right = self.split_at(tr, i, t);
        if linked && link != 0 {
            let text = |tr: Tr| tr.0 == TrackKind::Subtitle;
            for tr in self.all().into_iter().filter(|x| text(*x) == text(tr)) {
                if self.t(tr).at(t).is_some_and(|(_, c)| c.start < t && c.link == link) {
                    self.split_track(tr, t);
                }
            }
        }
        self.relink();
        Ok(right)
    }
}
/// The clip without identity, position and edge decoration: equal for the two parts of one cut clip.
fn content(c: &Clip) -> Clip {
    let strip = |g: &Arc<Grade>| {
        let mut g = Grade::clone(g);
        let ids: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
        g.map_ids(|id: Id| ids.iter().position(|x| *x == id).map_or(0, |i| i as Id + 1));
        for n in &mut g.nodes {
            n.windows.iter_mut().for_each(|w| w.id = 0);
        }
        Arc::new(g)
    };
    let fx = |l: &[Effect]| l.iter().map(|e| Effect { id: 0, masks: e.masks.iter().map(|m| Arc::new(crate::vector::VShape { id: 0, ..(**m).clone() })).collect(), ..e.clone() }).collect();
    let zero = Time::ZERO;
    Clip {
        id: 0,
        link: 0,
        off_with: 0,
        start: zero,
        dur: zero,
        src_in: zero,
        key_origin: zero,
        fade_in: zero,
        fade_out: zero,
        fade_in_part: Beyond::default(),
        fade_out_part: Beyond::default(),
        life: Beyond::default(),
        head: None,
        tail: None,
        markers: vec![],
        fx: fx(&c.fx),
        afx: fx(&c.afx),
        grade: c.grade.as_ref().map(strip),
        versions: c.versions.iter().map(strip).collect(),
        // (what an AI did to a part is no setting of it: the clip that they make again has what was done to either)
        by_ai: Default::default(),
        ..c.clone()
    }
}
fn animated(c: &Clip) -> bool {
    let fx = c.fx.iter().chain(&c.afx).any(|e| e.animated());
    let node = |n: &Node| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated());
    c.video.any_animated()
        || c.audio.any_animated()
        || c.gen_params.any_animated()
        || fx
        || c.grade.iter().chain(&c.versions).any(|g| g.nodes.iter().any(node))
}
/// Schema of what a clip generates.
fn generated(c: &Clip) -> Option<&'static ParamSchema> {
    match c.kind {
        ClipKind::Title => Some(schemas::title()),
        ClipKind::Generator => schemas::generator(&c.generator),
        _ => None,
    }
}
/// The left one of two parts of a clip with the keyframes of both, each on its own side of the cut. None: they differ in more than that.
fn with_keys_of(l: &Clip, r: &Clip, step: Time) -> Option<Clip> {
    let (a, cut) = (l.key_origin, l.key_origin + l.dur);
    let span = (a, cut, cut + r.dur);
    let one = |x: &ParamSet, y: &ParamSet, s: Option<&ParamSchema>| x.joined(y, s, span, step);
    let mut out = l.clone();
    out.video = one(&l.video, &r.video, Some(schemas::clip_video()))?;
    out.audio = one(&l.audio, &r.audio, Some(schemas::clip_audio()))?;
    out.gen_params = one(&l.gen_params, &r.gen_params, generated(l))?;
    let stacks = [(&mut out.fx, &l.fx, &r.fx, schemas::video_fx as fn(&str) -> Option<&'static ParamSchema>), (&mut out.afx, &l.afx, &r.afx, schemas::audio_fx)];
    for (to, x, y, schema) in stacks {
        if x.len() != y.len() {
            return None;
        }
        for ((to, x), y) in to.iter_mut().zip(x).zip(y) {
            to.params = one(&x.params, &y.params, schema(&x.kind))?;
            to.mask_params = one(&x.mask_params, &y.mask_params, Some(schemas::window()))?;
        }
    }
    if let (Some(x), Some(y)) = (&l.grade, &r.grade) {
        if x.nodes.len() != y.nodes.len() {
            return None;
        }
        let mut g = Grade::clone(x);
        for ((to, x), y) in g.nodes.iter_mut().zip(&x.nodes).zip(&y.nodes) {
            if x.kind != y.kind || x.windows.len() != y.windows.len() {
                return None;
            }
            to.params = one(&x.params, &y.params, Some(x.schema()))?;
            for ((to, x), y) in to.windows.iter_mut().zip(&x.windows).zip(&y.windows) {
                to.params = one(&x.params, &y.params, Some(schemas::window()))?;
            }
        }
        out.grade = Some(Arc::new(g));
    }
    // everything else is the same: the right one with the same keyframes is no other clip
    let mut twin = r.clone();
    (twin.video, twin.audio, twin.gen_params) = (out.video.clone(), out.audio.clone(), out.gen_params.clone());
    for (to, from) in twin.fx.iter_mut().zip(&out.fx).chain(twin.afx.iter_mut().zip(&out.afx)) {
        (to.params, to.mask_params) = (from.params.clone(), from.mask_params.clone());
    }
    if let (Some(to), Some(from)) = (&mut twin.grade, &out.grade) {
        for (to, from) in Arc::make_mut(to).nodes.iter_mut().zip(&from.nodes) {
            to.params = from.params.clone();
            to.windows.iter_mut().zip(&from.windows).for_each(|(a, b)| a.params = b.params.clone());
        }
    }
    (content(&out) == content(&twin)).then_some(out)
}
/// The right one of two clips that touch shows what the left one would show next, and nothing lies on the edit between them: a through edit.
pub fn goes_on(l: &Clip, r: &Clip) -> bool {
    bare(l, r) && content_goes_on(l, r) && lives_on(l, r)
}
/// Both are parts of the same, or neither is a part of anything.
fn lives_on(l: &Clip, r: &Clip) -> bool {
    let (a, b) = (l.life, r.life);
    (a.after, b.before) == (Time::ZERO, Time::ZERO) || b.before == a.before + l.dur && a.after == r.dur + b.after
}
/// No transition on the edit, and no fade but one that goes on.
fn bare(l: &Clip, r: &Clip) -> bool {
    r.head.is_none() && crate::through::fades_go_on(l, r)
}
pub(crate) fn content_goes_on(l: &Clip, r: &Clip) -> bool {
    let near = |a: Time, b: Time| (a - b).abs() <= SLOP * 8;
    let same = (l.kind, l.media, l.sequence, l.stream, l.angle, l.freeze, l.reverse) == (r.kind, r.media, r.sequence, r.stream, r.angle, r.freeze, r.reverse);
    same && match () {
        _ if !l.has_source() || l.remap.len() > 1 || r.remap.len() > 1 => r.key_origin == l.key_origin + l.dur,
        _ if l.freeze => near(l.src_in, r.src_in),
        _ if l.reverse => near(l.src_in, r.source_range().1),
        _ => near(r.src_in, l.source_range().1),
    }
}
impl Ed<'_> {
    /// Why clips[i] and its right neighbour are not one continuous clip.
    fn seam(&self, tr: Tr, i: usize) -> Option<String> {
        let l = self.c(tr, i);
        let Some(r) = self.t(tr).adjacent_next(i) else { return Some(format!("nothing directly follows '{}'", l.name)) };
        if !bare(l, r) {
            return Some("a transition or fade sits on this edit: remove it first".into());
        }
        if !content_goes_on(l, r) || !lives_on(l, r) {
            return Some("the content is not continuous across this edit".into());
        }
        let keys = r.key_origin == l.key_origin + l.dur;
        if !keys && (animated(l) || animated(r) || !l.markers.is_empty() || !r.markers.is_empty()) || content(l) != content(r) && with_keys_of(l, r, self.fd()).is_none() {
            return Some("the two parts have different settings: make them equal first".into());
        }
        None
    }
    fn join(&mut self, tr: Tr, i: usize) {
        let r = Arc::unwrap_or_clone(self.tm(tr).clips.remove(i + 1));
        self.note_thinned(r.link);
        let step = self.fd();
        let l = self.cm(tr, i);
        if content(l) != content(&r) {
            if let Some(m) = with_keys_of(l, &r, step) {
                *l = m
            }
        }
        if l.reverse && !l.freeze && l.remap.len() < 2 {
            l.src_in = r.src_in;
        }
        l.dur += r.dur;
        l.life.after = r.life.after;
        // a fade that the cut fell into is one again
        if r.fade_in.0 > 0 {
            (l.fade_in, l.fade_in_part.after) = (l.fade_in + r.fade_in, r.fade_in_part.after);
        }
        (l.fade_out, l.fade_out_part) = match l.fade_out.0 > 0 {
            true => (l.fade_out + r.fade_out, Beyond { before: l.fade_out_part.before, after: r.fade_out_part.after }),
            false => (r.fade_out, r.fade_out_part),
        };
        l.tail = r.tail.or(l.tail.take());
        l.markers.extend(r.markers);
        l.by_ai = crate::by_ai::both(&l.by_ai, &r.by_ai);
        super::primitives::refresh_src_in(l);
    }
}
/// Inverse of split when the edit is continuous (through edit); linked partners cut at the same place are joined too.
pub fn join_through(p: &mut Project, seq: Id, left: Id) -> Result<()> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(left)?;
        if let Some(why) = e.seam(tr, i) {
            bail!("cannot join: {why}");
        }
        let (end, links) = (e.c(tr, i).end(), (e.c(tr, i).link, e.c(tr, i + 1).link));
        e.join(tr, i);
        if links.0 != 0 && links.1 != 0 {
            for tr in e.all() {
                let Some(i) = e.t(tr).clips.iter().position(|c| c.end() == end && c.link == links.0) else { continue };
                if e.t(tr).clips.get(i + 1).is_some_and(|r| r.link == links.1) && e.seam(tr, i).is_none() {
                    e.join(tr, i);
                }
            }
        }
        Ok(())
    })
}

// ------------------------------------------------------------------ ranges & gaps
/// Clears [a, b) and leaves a gap. tracks empty = all unlocked.
pub fn lift(p: &mut Project, seq: Id, a: Time, b: Time, tracks: &[Id]) -> Result<()> {
    tx(p, seq, |e| {
        let (a, b) = e.range(a, b)?;
        for tr in e.cut_out_of(tracks, a, b)? {
            e.carve(tr, a, b);
        }
        e.relink();
        Ok(())
    })
}
/// Removes [a, b) on the given tracks (empty = all unlocked) and closes it.
pub fn extract(p: &mut Project, seq: Id, a: Time, b: Time, tracks: &[Id]) -> Result<()> {
    tx(p, seq, |e| {
        let (a, b) = e.range(a, b)?;
        let edited = e.cut_out_of(tracks, a, b)?;
        e.close_time(a, b, &edited)
    })
}
/// The same for several ranges in one ripple, each on its own tracks. They must not overlap.
pub fn extract_ranges(p: &mut Project, seq: Id, ranges: &[(Time, Time, Vec<Id>)]) -> Result<()> {
    tx(p, seq, |e| {
        let mut v = vec![];
        for (a, b, tracks) in ranges {
            let (a, b) = e.range(*a, *b)?;
            v.push((a, b, e.tracks_or_all(tracks)?))
        }
        v.sort_by_key(|r| (r.0, r.1));
        ensure!(v.windows(2).all(|w| w[0].1 <= w[1].0), "the ranges overlap");
        e.close_ranges(&v)
    })
}
impl Ed<'_> {
    fn gaps(&self, tr: Tr) -> Vec<(Time, Time)> {
        let clips = &self.t(tr).clips;
        let ends = std::iter::once(Time::ZERO).chain(clips.iter().map(|c| c.end()));
        ends.zip(clips.iter().map(|c| c.start)).filter_map(|(a, b)| self.inside(a, b)).collect()
    }
}
/// Ripple-delete the gap containing t.
pub fn close_gap(p: &mut Project, seq: Id, track: Id, t: Time) -> Result<()> {
    tx(p, seq, |e| {
        let tr = e.track(track)?;
        e.unlocked(tr)?;
        let (a, b) = e
            .gaps(tr)
            .into_iter()
            .find(|(a, b)| *a <= t && t < *b)
            .with_context(|| format!("there is no gap before a clip at {} on {}", e.tc(t), e.label(tr)))?;
        e.close_time(a, b, &[tr])
    })
}
/// Captions that lie in gaps of the pictures, over nothing: they go to a track beside their own, so that those behind them stay with what is said there (G-97 b).
fn captions_aside(e: &mut Ed, gaps: &[(Time, Time)]) -> Result<()> {
    let others: Vec<Tr> = e.all().into_iter().filter(|tr| tr.0 != TrackKind::Subtitle).collect();
    let free = |e: &Ed, a: Time, b: Time| others.iter().all(|tr| e.t(*tr).clips.iter().all(|c| c.end() <= a || c.start >= b));
    for tr in e.open_tracks().into_iter().filter(|tr| tr.0 == TrackKind::Subtitle) {
        let of = |c: &&ClipRef| c.link == 0 && gaps.iter().any(|g| g.0 <= c.start && c.end() <= g.1) && free(e, c.start, c.end());
        for c in e.t(tr).clips.iter().filter(of).cloned().collect::<Vec<_>>() {
            // (where nothing lies behind it, it is in nobody's way)
            if e.t(tr).clips.last().is_some_and(|l| l.id == c.id) {
                continue;
            }
            e.tm(tr).clips.retain(|x| x.id != c.id);
            let had = e.s.subs.len();
            let to = e.free_track(TrackKind::Subtitle, 0, c.start, c.end(), &[tr])?;
            if e.s.subs.len() > had {
                let (language, style) = (e.t(tr).language.clone(), e.t(tr).style.clone());
                (e.tm(to).language, e.tm(to).style) = (language, style)
            }
            e.put_ref(to, c);
        }
    }
    Ok(())
}
/// Closes every gap; returns how many.
pub fn close_all_gaps(p: &mut Project, seq: Id, track: Id) -> Result<usize> {
    tx(p, seq, |e| {
        let tr = e.track(track)?;
        e.unlocked(tr)?;
        let gaps = e.gaps(tr);
        if tr == Tr(TrackKind::Video, 0) {
            captions_aside(e, &gaps)?
        }
        let gaps: Vec<(Time, Time, Vec<Tr>)> = gaps.into_iter().map(|(a, b)| (a, b, vec![tr])).collect();
        e.close_ranges(&gaps)?;
        Ok(gaps.len())
    })
}
/// Opens an empty range on every track that follows ripples; clips that span t stay whole and where they are.
pub fn insert_gap(p: &mut Project, seq: Id, t: Time, dur: Time) -> Result<()> {
    tx(p, seq, |e| {
        let (t, d) = (e.snap(t), e.snap(dur));
        ensure!(t.0 >= 0 && d.0 > 0, "a gap needs a start of at least 0 and at least one frame");
        e.open_time(t, d, &[])
    })
}
