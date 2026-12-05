//! Speed, freeze frames, speed ramps, transitions.
use super::primitives::{after_cut, before_cut, fresh_ids, refresh_src_in, trim_tail};
use super::ripple::{Closed, Step, words_at};
use super::source::{SLOP, Src, check_speed, handle_head, handle_tail};
use super::transaction::{Ed, MAX_TIMELINE, Tr, in_place, tx};
use crate::model::*;
use crate::params::*;
use crate::schemas;
use pn_base::*;
use std::sync::Arc;

/// Every parameter set of a clip that can carry keyframes, with its schema.
pub(super) fn each_params(c: &mut Clip, f: &mut dyn FnMut(Option<&'static ParamSchema>, &mut ParamSet)) {
    f(Some(schemas::clip_video()), &mut c.video);
    f(Some(schemas::clip_audio()), &mut c.audio);
    let own = match c.kind {
        ClipKind::Title => Some(schemas::title()),
        // published parameters never move with a schema of their own here: they are numbers or held by their keys
        ClipKind::Comp => None,
        _ => schemas::generator(&c.generator),
    };
    f(own, &mut c.gen_params);
    for e in &mut c.fx {
        f(schemas::video_fx(&e.kind), &mut e.params);
        f(Some(schemas::window()), &mut e.mask_params);
    }
    c.afx.iter_mut().for_each(|e| f(schemas::audio_fx(&e.kind), &mut e.params));
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        let moving = |n: &Node| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated());
        if g.nodes.iter().any(moving) {
            for n in &mut Arc::make_mut(g).nodes {
                f(Some(n.schema()), &mut n.params);
                n.windows.iter_mut().for_each(|w| f(Some(schemas::window()), &mut w.params));
            }
        }
    }
}
/// Moves keyframes and markers with their content: t' = origin + (t - origin) * k, or mirrored within the old duration first.
fn retime_keys(c: &mut Clip, old_dur: Time, k: f64, mirror: bool) {
    if k == 1.0 && !mirror {
        return;
    }
    let (o, end) = (c.key_origin, c.key_origin + old_dur);
    let map = |t: Time| o + if mirror { end - t } else { t - o }.mul_f64(k);
    each_params(c, &mut |s, p| p.retime_keys_in(s, map, mirror));
    for m in c.fx.iter_mut().flat_map(|e| &mut e.masks).filter(|m| m.animated()) {
        Arc::make_mut(m).retime(map, mirror)
    }
    c.markers.iter_mut().for_each(|m| {
        let (a, b) = (map(m.t), map(m.t + m.dur));
        (m.t, m.dur) = (a.min(b), (b - a).abs());
    });
    c.markers.sort_by_key(|m| m.t);
}
/// A clip that has another place, length or speed now than it had as `old`: its keyframes follow by what they go with, its markers stay on their content.
pub(super) fn placed(c: &mut Clip, old: &Clip) {
    let same = |a: &Clip, b: &Clip| (a.speed, a.reverse, a.freeze, &a.remap) == (b.speed, b.reverse, b.freeze, &b.remap);
    if same(c, old) || !constant(old) || !constant(c) {
        super::keys_go::go(c, old.key_origin, old.dur);
        if !same(c, old) {
            markers_go(c, old)
        }
        return;
    }
    let markers = c.markers.clone();
    if c.keys_go == KeysGo::Content {
        // on the moment of the recording that they were on
        let (was, now) = (old.clone(), c.clone());
        let mirror = was.reverse != now.reverse;
        let src = |t: Time| { let d = t - was.key_origin; if was.reverse { was.src_in + (was.dur - d).mul_f64(was.speed) } else { was.src_in + d.mul_f64(was.speed) } };
        let map = move |t: Time| { let d = (src(t) - now.src_in).mul_f64(1.0 / now.speed); now.key_origin + if now.reverse { now.dur - d } else { d } };
        each_params(c, &mut |s, p| p.retime_keys_in(s, &map, mirror));
        for m in c.fx.iter_mut().flat_map(|e| &mut e.masks).filter(|m| m.animated()) {
            Arc::make_mut(m).retime(&map, mirror)
        }
    } else {
        super::keys_go::go(c, old.key_origin, old.dur)
    }
    c.markers = markers;
    markers_go(c, old);
}
/// Markers stay on their content where a clip runs otherwise than it did; one whose content is not shown any more keeps its place.
pub(super) fn markers_go(c: &mut Clip, was: &Clip) {
    if c.markers.is_empty() {
        return;
    }
    let now = c.clone();
    let place = |local: Time| -> Option<Time> {
        let t = was.start + (local - was.key_origin);
        let shown = t >= was.start && t < was.end();
        let src = shown.then(|| was.source_time(t))?;
        // (what is shown from the head on is not passed)
        let at = if now.source_time(now.start) == src { now.start } else { *now.moments(src).first()? };
        Some(at - now.start + now.key_origin)
    };
    for m in &mut c.markers {
        let Some(t) = place(m.t) else { continue };
        if m.dur.0 > 0 && let Some(end) = place(m.t + m.dur - Time(1)) {
            let (a, b) = (t.min(end), t.max(end) + Time(1));
            (m.t, m.dur) = (a, b - a);
            continue;
        }
        m.t = t;
    }
    c.markers.sort_by_key(|m| m.t);
}
/// Freezes animated parameters at their value at local time t.
fn hold_params(c: &mut Clip, t: Time) {
    each_params(c, &mut |s, p| {
        if let Some(s) = s {
            for d in s.defs.iter().filter(|d| p.animated(d.id)).collect::<Vec<_>>() {
                p.clear_keys(s, d.id, t);
            }
        }
    });
    for m in c.fx.iter_mut().flat_map(|e| &mut e.masks).filter(|m| m.animated()) {
        Arc::make_mut(m).hold(t)
    }
}

/// Where what lay over [a, b) of a clip, or reached past it, lies now that the clip runs otherwise. (In front of the head and behind the tail nothing runs otherwise; what is turned
/// round has neither.)
pub(super) fn carried(was: &Clip, now: &Clip, a: Time, b: Time) -> (Time, Time) {
    let (x, y) = (now_at(was, now, a), now_at(was, now, b));
    let hang = |d: Time| if turned(was, now) { Time::ZERO } else { d.max(Time::ZERO) };
    (x.min(y) - hang(was.start - a), x.max(y) + hang(b - was.end()))
}
/// Where what was shown at a time of the clip is shown now.
pub(super) fn now_at(was: &Clip, now: &Clip, t: Time) -> Time {
    let s = was.source_time(t.clamp(was.start, was.end()));
    now.moments(s).first().copied().unwrap_or_else(|| {
        let (a, b) = (now.source_time(now.start), now.source_time(now.end() - Time(1)));
        if (a - s).abs() <= (b - s).abs() { now.start } else { now.end() }
    })
}
pub(super) fn turned(was: &Clip, now: &Clip) -> bool {
    let back = |c: &Clip| c.source_time(c.start) > c.source_time(c.end() - Time(1));
    back(was) != back(now)
}

impl Ed<'_> {
    /// Clips with a source range of their own: the clip (an error when it has none) and its linked partners.
    fn timed(&self, tr: Tr, i: usize, linked: bool) -> Result<Vec<(Tr, usize)>> {
        let endless = |(tr, i): (Tr, usize)| !self.c(tr, i).has_source() || self.src(tr, self.c(tr, i)).end.is_none();
        ensure!(!endless((tr, i)), "'{}' has no speed: it is not footage", self.c(tr, i).name);
        let mut out = vec![(tr, i)];
        if linked {
            out.extend(self.companions(tr, i).iter().map(|s| (s.tr, s.i)).filter(|x| !endless(*x)));
        }
        Ok(out)
    }
    /// Fails when a changed clip overlaps a neighbour, or what moved along overlaps something between the changed clips.
    fn fits(&self, all: &[Id]) -> Result<()> {
        for id in all {
            let (tr, i) = self.find(*id)?;
            let (c, t) = (self.c(tr, i), self.t(tr));
            let next = t.clips.get(i + 1).map_or(Time::MAX, |n| n.start);
            let prev = if i == 0 { Time::ZERO } else { t.clips[i - 1].end() };
            let n = |t: Time| self.s.rate.to_frame_round(t);
            ensure!(
                c.start >= prev && c.end() <= next,
                "'{}' would need {} frames but only {} are free on {}: ripple, or keep the duration",
                c.name,
                n(c.dur),
                n(next.min(c.end()) - prev.max(c.start)).max(0),
                self.label(tr)
            );
            if let Some(w) = t.clips.windows(2).find(|w| w[0].end() > w[1].start) {
                bail!(
                    "'{}' would be moved into '{}' on {}: unlink the clips, or change them without ripple",
                    w[1].name,
                    w[0].name,
                    self.label(tr)
                );
            }
        }
        Ok(())
    }
    /// The captions linked to a clip that lie over it, as they are.
    fn captions_of(&self, tr: Tr, i: usize) -> Vec<ClipRef> {
        let c = self.c(tr, i);
        if !self.links || c.link == 0 || tr.0 == TrackKind::Subtitle {
            return vec![];
        }
        let over = |x: &ClipRef| x.link == c.link && x.start < c.end() && c.start < x.end();
        self.all().into_iter().filter(|t| t.0 == TrackKind::Subtitle).flat_map(|t| self.t(t).clips.iter().filter(|x| over(x)).cloned().collect::<Vec<_>>()).collect()
    }
    /// Captions stay with what they say when their clip runs otherwise (G-97 h); what reaches past the clip keeps its length. On a track where they would lie
    /// over each other they stay as they are, and it is named.
    fn retime_captions(&mut self, them: &[ClipRef], was: &Clip, now: &Clip) -> Result<()> {
        if them.is_empty() {
            return Ok(());
        }
        let fd = self.fd();
        let turned = turned(was, now);
        for tr in self.all().into_iter().filter(|t| t.0 == TrackKind::Subtitle) {
            let mut set: Vec<(Id, Time, Time)> = vec![];
            for c in self.t(tr).clips.iter().filter_map(|x| them.iter().find(|c| c.id == x.id)) {
                // (sound may begin and end between two frames, captions do not)
                let (a, b) = carried(was, now, c.start, c.end());
                let (a, b) = (self.snap(a), self.snap(b));
                set.push((c.id, a.max(Time::ZERO), b));
            }
            if set.is_empty() {
                continue;
            }
            set.sort_by_key(|x| (x.1, x.2));
            // each has a frame, within the clip
            for i in 1..set.len() {
                set[i].1 = set[i].1.max(set[i - 1].1 + fd)
            }
            let mut end = self.s.rate.snap_down(now.end());
            for x in set.iter_mut().rev() {
                x.1 = x.1.min(end - fd);
                x.2 = x.2.max(x.1 + fd);
                end = x.1
            }
            // and what reaches into the next one ends there
            let mut at: Vec<(Time, Time, Id, bool)> = self.t(tr).clips.iter().map(|c| (c.start, c.end(), c.id, false)).filter(|x| set.iter().all(|s| s.0 != x.2)).collect();
            at.extend(set.iter().map(|s| (s.1, s.2, s.0, true)));
            at.sort();
            let room = at[0].0.0 >= 0 && at.windows(2).all(|w| w[0].1 <= w[1].0 || w[1].0 - w[0].0 >= fd);
            if !room {
                let id = self.t(tr).id;
                self.report.stay(id);
                continue;
            }
            for i in 0..at.len() {
                let (a, mut b, id, mine) = at[i];
                if let Some(n) = at.get(i + 1).filter(|n| n.0 < b) {
                    b = n.0;
                    self.report.shorten(id);
                }
                let (_, k) = self.find(id)?;
                if mine {
                    let old = them.iter().find(|c| c.id == id).cloned();
                    let c = self.cm(tr, k);
                    (c.start, c.dur) = (a, b - a);
                    // (what stands past an end of the clip is said as far behind it as it was)
                    if let Some(o) = old.filter(|o| !o.words.is_empty()) {
                        words_at(c, &o, |t| now_at(was, now, t) + if turned { Time::ZERO } else { (t - was.end()).max(Time::ZERO) - (was.start - t).max(Time::ZERO) });
                    }
                } else if b < at[i].1 {
                    self.end_caption(id, b);
                }
            }
            self.tm(tr).clips.sort_by_key(|c| c.start);
        }
        Ok(())
    }
    /// Gives time to or takes it from every ripple track behind `at`; `own` tracks from their own point.
    fn ripple_by(&mut self, at: Time, d: Time, own: &[(Tr, Time)], change: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        if d.0 > 0 {
            self.open_time(at, d, own)?;
            change(self)?;
        } else {
            change(self)?;
            if d.0 < 0 {
                self.close_own(at + d, at, own)?;
            }
        }
        Ok(())
    }
}

fn constant(c: &Clip) -> bool {
    !c.freeze && c.remap.len() < 2
}
/// A speed change: the clip it was asked for, and how content moves: t' = start + (t - start) * k, mirrored inside the clip when the
/// direction flips.
struct Retime {
    first: Clip,
    speed: f64,
    reverse: bool,
    keep: bool,
    k: f64,
    mirror: bool,
}
impl Retime {
    fn new(first: &Clip, speed: f64, reverse: bool, keep_duration: bool) -> Retime {
        let k = if constant(first) { first.speed.abs() / speed } else { first.source_span().0 as f64 / speed / first.dur.0 as f64 };
        Retime {
            first: first.clone(),
            speed,
            reverse,
            keep: keep_duration || first.freeze,
            k,
            mirror: constant(first) && first.reverse != reverse,
        }
    }
    /// A clip of the link after the change. `resume` = the source position at which a frozen clip goes on.
    fn apply(&self, e: &Ed, tr: Tr, old: &Clip, resume: Option<Time>) -> Result<Clip> {
        let (src, fd) = (e.src(tr, old), e.fd());
        let end = src.end.unwrap_or(Time::MAX);
        let map = |t: Time| self.first.start + if self.mirror { self.first.end() - t } else { t - self.first.start }.mul_f64(self.k);
        let (a, b) = (map(old.start).min(map(old.end())), map(old.start).max(map(old.end())));
        let mut c = old.clone();
        if !self.keep {
            c.start = e.snap(a).max(Time::ZERO);
            c.dur = (e.snap(b) - c.start).max(fd);
        }
        if old.freeze && old.id != self.first.id {
            return Ok(c); // a frozen partner stays frozen and follows
        }
        // partners of another speed or direction keep their relation to the clip
        let same = !constant(&self.first) || !constant(old) || (old.speed, old.reverse) == (self.first.speed, self.first.reverse);
        (c.speed, c.reverse) = if same { (self.speed, self.reverse) } else { (old.speed.abs() / self.k, old.reverse != self.mirror) };
        check_speed(c.speed)?;
        c.freeze = false;
        c.remap.clear();
        let (lo, hi) = old.source_range();
        let hi = src.settle(hi, &Clip { reverse: false, ..old.clone() });
        // the source position at the new head: what was there, shifted by what the frame grid moved it
        let late = (c.start - a).mul_f64(c.speed);
        let mut at = resume.unwrap_or(if c.reverse { hi } else { lo }) + if c.reverse { -late } else { late };
        let (frame, missing) = (fd.mul_f64(c.speed), if c.reverse { at - end } else { -at });
        if !self.keep && missing > SLOP && missing <= frame && c.dur > fd {
            (c.start, c.dur) = (c.start + fd, c.dur - fd);
            at += if c.reverse { -frame } else { frame };
        }
        let outside = |c: &Clip| c.src_in < -SLOP || c.source_range().1 > end + SLOP;
        let fit = |c: &mut Clip| c.src_in = src.settle(if c.reverse { at - c.source_span() } else { at }, c);
        fit(&mut c);
        if !self.keep && outside(&c) && c.dur > fd {
            c.dur -= fd; // rounding up to whole frames asked for a little too much
            fit(&mut c);
        }
        let have = if c.reverse { at } else { end - at };
        ensure!(
            !outside(&c),
            "not enough media in '{}' for {} frames at speed {:.4}: {} available, use at most {:.4}",
            c.name,
            e.s.rate.to_frame_round(c.dur),
            c.speed,
            have.clock(),
            have.0 as f64 / c.dur.0 as f64
        );
        c.src_in = c.src_in.max(Time::ZERO);
        if constant(old) {
            let (k, mirror) = (old.speed.abs() / c.speed, old.reverse != c.reverse);
            match c.keys_go {
                KeysGo::Content => retime_keys(&mut c, old.dur, k, mirror),
                _ => {
                    // (markers are on the content, whatever keyframes are)
                    let was = c.clone();
                    retime_keys(&mut c, old.dur, k, mirror);
                    super::keys_go::restore(&mut c, &was);
                    super::keys_go::go(&mut c, old.key_origin, old.dur);
                }
            }
        }
        Ok(c)
    }
}
/// Constant speed (clears a speed ramp and a freeze). The frame at the head stays; keyframes and markers stay on their content.
/// keep_duration changes how much source is used, otherwise the duration changes: ripple moves what follows, without it the
/// longer clip must fit in the free space. Linked partners keep sync. A frozen clip keeps its duration and resumes in sync with its
/// linked sound when that has the same speed, else from the frozen frame.
pub fn set_speed(
    p: &mut Project,
    seq: Id,
    clip: Id,
    speed: f64,
    reverse: bool,
    ripple: bool,
    keep_duration: bool,
    linked: bool,
) -> Result<()> {
    tx(p, seq, |e| {
        check_speed(speed)?;
        let (tr, i) = e.target(clip)?;
        e.links = linked;
        let first = e.c(tr, i).clone();
        // unfreezing concerns the picture only
        let all = e.timed(tr, i, linked && !first.freeze)?;
        let guide = e.partners(tr, i).into_iter().map(|s| e.c(s.tr, s.i)).find(|c| {
            first.freeze
                && linked
                && constant(c)
                && (c.media, c.sequence, c.speed, c.reverse) == (first.media, first.sequence, speed, reverse)
                && c.contains(first.start)
        });
        // (on the storyline of a gapless timeline what follows always moves)
        let ripple = ripple || e.s.gapless && all.iter().any(|x| x.0 == Tr(TrackKind::Video, 0));
        let resume = guide.map(|g| g.source_time(first.start) + Time(g.reverse as i64));
        let change = Retime::new(&first, speed, reverse, keep_duration);
        let changed: Vec<Clip> = all.iter().map(|(tr, i)| change.apply(e, *tr, e.c(*tr, *i), resume)).collect::<Result<_>>()?;
        let ids: Vec<Id> = changed.iter().map(|c| c.id).collect();
        // per track: old and new end of the last changed clip; what follows moves by the largest growth, so nothing collides
        let mut ends: Vec<(Tr, Time, Time)> = vec![];
        for ((tr, i), c) in all.iter().zip(&changed) {
            let old = e.c(*tr, *i).end();
            match ends.iter_mut().find(|x| x.0 == *tr) {
                Some(x) => (x.1, x.2) = (x.1.max(old), x.2.max(c.end())),
                None => ends.push((*tr, old, c.end())),
            }
        }
        if ripple {
            e.check_locked_partners(all.iter().copied())?;
        }
        let own: Vec<(Tr, Time)> = ends.iter().map(|x| (x.0, x.1)).collect();
        let d = ends.iter().map(|x| x.2 - x.1).max().filter(|_| ripple).unwrap_or_default();
        let at = own.iter().map(|o| o.1).min().unwrap_or_default();
        let captions = if change.keep { vec![] } else { e.captions_of(tr, i) };
        let now = changed.iter().find(|c| c.id == clip).cloned().unwrap_or_else(|| first.clone());
        e.ripple_by(at, d, &own, |e| {
            for ((tr, i), c) in all.iter().zip(changed) {
                e.tm(*tr).clips[*i] = Arc::new(c);
            }
            own.iter().for_each(|(tr, _)| e.tm(*tr).clips.sort_by_key(|c| c.start));
            e.retime_captions(&captions, &first, &now)?;
            if d.0 < 0 {
                let step = Step { at, d: e.whole(d), own: own.clone() };
                e.close_captions(&[], &[(at + d, at)], &[step], &[], if captions.is_empty() { 0 } else { first.link })?;
            }
            Ok(())
        })?;
        e.fits(&ids)
    })
}
/// Whole clip shows the frame at timeline time t.
pub fn set_freeze(p: &mut Project, seq: Id, clip: Id, t: Time) -> Result<()> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        e.timed(tr, i, false)?;
        ensure!(tr.0 == TrackKind::Video, "only video can be frozen");
        let c = e.c(tr, i);
        ensure!(c.contains(t), "{} is not inside '{}' ({} to {})", e.tc(t), c.name, e.tc(c.start), e.tc(c.end()));
        let at = still_at(e, tr, c, t);
        let c = e.cm(tr, i);
        (c.src_in, c.freeze) = (at, true);
        c.remap.clear();
        Ok(())
    })
}
/// Start of the source frame shown at timeline time t.
fn still_at(e: &Ed, tr: Tr, c: &Clip, t: Time) -> Time {
    let src = e.src(tr, c);
    let s = c.source_time(e.s.rate.snap_down(t).max(c.start));
    let s = src.rate.map_or(s, |r| r.snap_down(s));
    let last = src.end.map_or(Time::MAX, |end| end - src.rate.map_or(Time(1), |r| r.frame_dur()));
    s.min(last).max(Time::ZERO)
}
/// Splits and ripples a freeze clip of `dur` in at t (t = the clip's end holds its last frame). Grade and effects are copied,
/// animated parameters hold their value at t. Returns the freeze clip.
pub fn insert_freeze(p: &mut Project, seq: Id, clip: Id, t: Time, dur: Time) -> Result<Id> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        e.timed(tr, i, false)?;
        ensure!(tr.0 == TrackKind::Video, "only video can be frozen");
        let (t, d) = (e.snap(t), e.snap(dur));
        ensure!(d.0 > 0, "a freeze frame needs at least one frame");
        let c = e.c(tr, i).clone();
        ensure!(c.start <= t && t <= c.end(), "{} is not inside '{}' ({} to {})", e.tc(t), c.name, e.tc(c.start), e.tc(c.end()));
        let shown = t.min(c.end() - e.fd());
        let mut f = Clip {
            start: t,
            dur: d,
            freeze: true,
            src_in: still_at(e, tr, &c, shown),
            link: 0,
            fade_in: Time::ZERO,
            fade_out: Time::ZERO,
            fade_in_part: Beyond::default(),
            fade_out_part: Beyond::default(),
            head: None,
            tail: None,
            remap: vec![],
            markers: vec![],
            key_origin: c.local_time(t),
            ..c.clone()
        };
        hold_params(&mut f, c.local_time(shown));
        fresh_ids(e.p, &mut f);
        let mut own = vec![(tr, t)];
        // (where something lies over it that is not linked to the clip, nothing is cut: G-97 c)
        let others = |e: &Ed, tr: Tr| e.t(tr).at(t).is_some_and(|(_, x)| x.start < t && x.link != c.link);
        for s in e.companions(tr, i).into_iter().filter(|s| s.tr != tr && !e.t(s.tr).locked && !others(e, s.tr)).collect::<Vec<_>>() {
            if !own.contains(&(s.tr, t)) {
                own.push((s.tr, t));
            }
        }
        e.open_time(t, d, &own)?;
        Ok(e.put(tr, f))
    })
}
/// Speed ramp: local time -> source time, at least two points (none = back to constant speed). ripple_to_fit ends the clip at the
/// last point and moves what follows.
pub fn set_remap(p: &mut Project, seq: Id, clip: Id, pts: Vec<RemapPoint>, ripple_to_fit: bool) -> Result<()> {
    set_remap_len(p, seq, clip, pts, ripple_to_fit, None)
}
/// The same; the clip gets a length of its own. Without a ripple what follows stays, so there has to be room.
pub fn set_remap_len(p: &mut Project, seq: Id, clip: Id, pts: Vec<RemapPoint>, ripple_to_fit: bool, len: Option<Time>) -> Result<()> {
    set_remap_with(p, seq, clip, pts, ripple_to_fit, len, false)
}
/// The same; `sounds`: its linked sound of the same recording will take the ramp too, so that its captions go with it.
pub fn set_remap_with(p: &mut Project, seq: Id, clip: Id, pts: Vec<RemapPoint>, ripple_to_fit: bool, len: Option<Time>, sounds: bool) -> Result<()> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        e.timed(tr, i, false)?;
        if ripple_to_fit {
            e.check_locked_partners([(tr, i)].into_iter())?;
        }
        let (old, src) = (e.c(tr, i).clone(), e.src(tr, e.c(tr, i)));
        let end = src.end.unwrap_or(Time::MAX);
        let mut c = Clip { freeze: false, remap: pts, ..old.clone() };
        if c.remap.is_empty() {
            c.src_in = src.settle(old.source_range().0, &c);
            if ripple_to_fit {
                let max = Src { end: Some(end), ..Default::default() }.room(&Clip { dur: Time::ZERO, reverse: false, ..c.clone() }, SLOP).1;
                c.dur = c.dur.min(e.s.rate.snap_down(max)).max(e.fd());
            }
        } else {
            ensure!(c.remap.len() > 1, "a speed ramp needs at least two points");
            c.remap.sort_by_key(|p| p.t);
            for w in c.remap.windows(2) {
                ensure!(w[0].t < w[1].t, "two ramp points at {}", w[0].t.clock());
            }
            for p in &c.remap {
                ensure!(p.t.abs() <= MAX_TIMELINE, "ramp point time {} is out of range", p.t.clock());
                ensure!(p.ease_sound(), "the curve of a ramp point is four numbers from 0 to 1 (x1, y1, x2, y2): inside of a stretch the source goes one way");
                ensure!(p.src.0 >= 0 && p.src <= end + SLOP, "ramp point {} is outside the media (0 to {})", p.src.clock(), end.clock());
            }
            if let Some(d) = len {
                c.dur = e.snap(d);
                ensure!(c.dur.0 > 0, "a clip is at least a frame long");
            } else if ripple_to_fit {
                c.dur = e.snap(c.remap[c.remap.len() - 1].t - c.key_origin);
                ensure!(c.dur.0 > 0, "the last ramp point must lie behind the clip's head");
            }
            refresh_src_in(&mut c);
        }
        let (a, b) = c.source_range();
        ensure!(
            a >= -SLOP && b <= end + SLOP,
            "the ramp runs out of media: it needs {} to {} of 0 to {}",
            a.clock(),
            b.clock(),
            end.clock()
        );
        c.src_in = c.src_in.max(Time::ZERO);
        super::keys_go::go(&mut c, old.key_origin, old.dur);
        markers_go(&mut c, &old);
        let d = c.dur - old.dur;
        // linked sound that keeps its speed keeps the captions of its words; where there is none they go with the picture (G-97 h)
        let captions = {
            let partners = e.partners(tr, i);
            let sound = partners.iter().filter(|s| s.tr.0 == TrackKind::Audio).map(|s| e.c(s.tr, s.i));
            let along = |x: &Clip| sounds && x.media == old.media && x.start - x.key_origin == old.start - old.key_origin;
            let keeps = sound.clone().any(|x| !along(x)) && !sound.clone().any(along);
            if keeps || d.0 == 0 { vec![] } else { e.captions_of(tr, i) }
        };
        if !ripple_to_fit || d.0 == 0 {
            e.retime_captions(&captions, &old, &c)?;
            e.tm(tr).clips[i] = Arc::new(c);
            return e.fits(&[clip]);
        }
        let (end, new_end) = (old.end(), c.end());
        // (captions that end with the clip are no edges of it)
        let edges: Vec<_> = e.edges(tr, i, false, true).into_iter().filter(|x| x.0.0 != TrackKind::Subtitle).collect();
        // linked sound keeps its speed and its own edit: what follows it on its track moves from there. One that ends before the picture
        // and has silence behind it is no edit: there the picture's end counts, unless something else lies over it.
        let early = |e: &Ed, x: &(Tr, usize, bool)| e.c(x.0, x.1).end() < end && e.t(x.0).adjacent_next(x.1).is_none();
        let spanned = |e: &Ed, tr: Tr| e.t(tr).at(end).is_some_and(|(_, c)| c.start < end);
        let own: Vec<(Tr, Time)> = edges
            .iter()
            .filter(|x| !early(e, x) || !spanned(e, x.0))
            .map(|x| (x.0, if early(e, x) { end } else { e.c(x.0, x.1).end() }))
            .collect();
        let at = own.iter().map(|o| o.1).min().unwrap_or(end);
        if d.0 > 0 {
            e.open_time(at, d, &own)?;
            e.retime_captions(&captions, &old, &c)?;
            e.tm(tr).clips[i] = Arc::new(c);
            return e.fits(&[clip]);
        }
        e.retime_captions(&captions, &old, &c)?;
        e.tm(tr).clips[i] = Arc::new(c);
        let mut closed: Vec<Closed> = vec![];
        for (tr, i, _) in edges.into_iter().filter(|x| x.0 != tr) {
            let (was, split) = (e.c(tr, i).end(), e.t(tr).adjacent_next(i).is_some());
            // a split edit keeps its distance to the picture's end; sound that has silence behind it is only cut where the picture ends
            let cut = if split || was > end { d } else { (new_end - was).min(Time::ZERO) };
            // pictures are cut by whole frames, also beside sound that is not
            let cut = if tr.0 == TrackKind::Audio { cut } else { e.whole(cut) };
            if e.c(tr, i).dur > -cut {
                let src = e.src(tr, e.c(tr, i));
                if tr.0 == TrackKind::Audio && cut.0 < 0 && e.c(tr, i).link != 0 && captions.is_empty() {
                    closed.push((e.c(tr, i).link, was + cut, was));
                }
                trim_tail(e.cm(tr, i), cut, &src);
            }
        }
        let d = -e.can_give(&own, -d);
        if d.0 < 0 {
            let but = captions.first().map_or(0, |c| c.link);
            let step = Step { at, d: e.whole(d), own: own.clone() };
            e.close_captions(&closed, &[(at + d, at)], &[step], &[], but)?;
            e.close_own(at + d, at, &own)?;
        }
        e.fits(&[clip])
    })
}

/// Which edge of which clip is held because a head transition has too little media there, one sentence each.
pub fn held_edges(p: &Project, s: &Sequence, track: &Track, i: usize) -> Vec<String> {
    let (Some(c), Some(l)) = (track.clips.get(i), track.adjacent_prev(i)) else { return vec![] };
    let Some(t) = c.head.as_ref() else { return vec![] };
    let n = |t: Time| s.rate.to_frame_round(t);
    let one = |c: &Clip, need: Time, have: Time, side: &str| (need > have + SLOP).then(|| format!("'{}' has {} of {} frames of media {side} the cut that its transition needs: its edge frame is held", c.name, n(s.rate.snap_down(have)), n(need)));
    [one(l, after_cut(t), handle_tail(p, l), "after"), one(c, before_cut(t), handle_head(p, c), "before")].into_iter().flatten().collect()
}
/// None removes. The duration is clamped to the clips; missing handles are allowed (the engine holds edge frames). Both are
/// reported, one sentence each.
pub fn set_transition(p: &mut Project, seq: Id, clip: Id, head: bool, tr: Option<Transition>) -> Result<Vec<String>> {
    in_place(p, seq, |e| {
        let (pos, i) = e.target(clip)?;
        let Some(mut t) = tr else {
            let c = e.cm(pos, i);
            if head {
                c.head = None
            } else {
                c.tail = None
            }
            return Ok(vec![]);
        };
        let sound = pos.0 == TrackKind::Audio;
        let valid = schemas::TRANSITIONS.iter().filter(|s| (s.category == "audio") == sound);
        // (one of a plug-in stays what it is where that is not; one that is a composition has it)
        let of_others = !sound && (t.kind.starts_with(crate::plug::PLUG) || t.kind.starts_with(crate::plugins::OFX) || t.kind == crate::transition::COMP && e.p.comps.contains_key(&t.comp));
        ensure!(
            of_others || valid.clone().any(|s| s.id == t.kind),
            "'{}' is not {} transition. Valid: {}",
            t.kind,
            if sound { "an audio" } else { "a video" },
            valid.map(|s| s.id).collect::<Vec<_>>().join(", ")
        );
        ensure!(
            t.dur.0 > 0 && t.align.is_finite() && (0.0..=1.0).contains(&t.align),
            "a transition needs a positive duration and an alignment from 0 to 1"
        );
        t.dur = e.snap(t.dur).max(e.fd());
        let asked = t.dur;
        let c = e.cm(pos, i);
        if head {
            c.head = Some(t)
        } else {
            c.tail = Some(t)
        }
        e.settle(pos);
        let (c, track) = (e.c(pos, i), e.t(pos));
        let n = |t: Time| e.s.rate.to_frame_round(t);
        let mut notes = vec![];
        let t = if head { c.head.as_ref() } else { c.tail.as_ref() }.context("transition vanished")?;
        if t.dur < asked {
            notes.push(format!("shortened from {} to {} frames: the clips are too short", n(asked), n(t.dur)));
        }
        if head {
            let instead = super::missing_word(t);
            // whole frames are shown: of 25 centred ones 12 lie before the cut
            let (all, before) = (n(t.dur), super::frames_before(n(t.dur), t.align as f64));
            let mut handle = |c: &Clip, need: i64, have: Time, side: &str| {
                let have = if have < Time::SECOND * 86_400 { e.s.rate.to_frame(have + SLOP) } else { i64::MAX };
                if need > have {
                    notes.push(format!("'{}' has {have} of {need} frames of media {side} the cut: {instead}", c.name));
                }
            };
            if let Some(l) = track.adjacent_prev(i) {
                handle(l, all - before, e.src(pos, l).room(l, Time::ZERO).1, "after");
                handle(c, before, e.src(pos, c).room(c, Time::ZERO).0, "before");
            }
        } else if track.adjacent_next(i).is_some() {
            notes.push("a clip follows directly: this transition plays only when the end is free".into());
        }
        Ok(notes)
    })
}
