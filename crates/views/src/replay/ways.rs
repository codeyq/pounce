//! Ways by hand that are found from what a call came to, whatever call it was: cutting, placing, moving, trimming, pasting, the same on several things. A way is done on the copy from its
//! beginning to its end; only one that comes to what the agent left is taught (`lesson.rs`). Where one call did many times the same, the first is taught and the others are told.
use super::changes::{self, Change, What};
use super::lesson::{self, Act, Hand, Maker, Move, Tried, alike};
use super::plan::{Plan, To};
use crate::layout::PanelId;
use crate::objects::*;
use crate::params::Table;
use crate::session::Page;
use crate::verbs::range::Range;
use pn_base::{Id, Time};
use pn_commands::replay::Step;
use pn_model::{Clip, ClipKind, ClipRef, Project, ProjectRef, Sequence, TrackKind, TrackRef};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// One thing of a way.
#[derive(Clone, Debug)]
enum Go {
    /// The first is clicked, the others with ⌘.
    Choose(Vec<Obj>),
    /// The playhead is put there.
    At(Time),
    /// A tab of the browser.
    Browse(&'static str),
    /// Something of the pool is clicked: it is in the viewer then.
    Media(Id),
    /// The playhead of the viewer of sources.
    Source(Time),
    /// A stretch of time on tracks.
    Range(Range),
    Press(&'static str),
    /// What is chosen is on the clipboard then.
    Copy,
    Do(Act, To),
    Set(Change),
}
/// More of them by one call are told with the first, and proven with it up to here.
const MANY: usize = 400;
/// As many clips are clicked one after the other.
const CLICKS: usize = 8;
/// So many values and places are put right after something was made.
const MORE: usize = 8;

type Way = Vec<Go>;
/// A way is found, tried out, and said. None: nothing of it stays.
pub(super) fn find(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    if m.before.active().is_none_or(|q| q.album) || m.before.active_sequence != m.after.active_sequence {
        return None;
    }
    let (n, now) = (m.out.len(), m.now.clone());
    for f in [taken_out, split, carried, trimmed, placed, pasted, attributes, family, made, dressed, undressed, sound_gone, on_track, track_switched, track_named, captions_look, mask_moves, on_all] {
        if f(m, step, plan, hand).is_some() {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now.clone()
    }
    None
}
/// The same; and where there is none for all of it, the first of several like things is taught.
pub(super) fn find_or_begin(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    if find(m, step, plan, hand).is_some() {
        return Some(());
    }
    let (n, now) = (m.out.len(), m.now.clone());
    if one_by_one(m, step, plan, hand).is_some() {
        return Some(());
    }
    m.out.truncate(n);
    m.now = now;
    None
}
// ------------------------------------------------------------------ trying it out
/// These commands can be tried out where all of a way is (`lesson::can_be_tried` has those that can be by themselves): what they do is done by calls that change the project.
pub(super) fn can_be_tried(id: &str) -> bool {
    const ALL: [&str; 11] = ["place.", "range.remove", "mark.", "trim.", "transition.add", "fade.", "ramp.", "target.", "pan.", "crop.", "pip."];
    const ONE: [&str; 12] = ["photo.camera", "object.reset", "object.cut", "object.copy", "object.paste", "object.pasteInsert", "title.add", "subtitle.add", "transcript.pauses", "marker.add", "grade.fromPrev", "subtitle.fromSpeech"];
    ALL.iter().any(|p| id.starts_with(p)) || ONE.contains(&id)
}
/// Done on the copy from where it stands. False: it does nothing there, or cannot be done.
pub(super) fn does(m: &mut Maker, hand: Hand, act: Act, to: Vec<To>) -> bool {
    let p = m.stands();
    match hand(&m.trial(act.clone(), p.clone())) {
        Tried::Came(then) if !Arc::ptr_eq(&then, &p) && *then != *p => {
            m.comes_to(act, to, then);
            true
        }
        _ => false,
    }
}
fn go(m: &mut Maker, hand: Hand, g: &Go) -> bool {
    match g {
        Go::Choose(v) => m.choose_all(v),
        Go::At(t) => m.playhead(*t),
        Go::Browse(t) => m.browse(t),
        Go::Media(i) => {
            m.now.panel = Some(PanelId::Browser);
            let name = m.before.media.get(i).map(|x| x.name.clone()).unwrap_or_default();
            m.lead(Act::Choose(Obj::Media(*i)), vec![To::Path(name), To::Path("browser/pool/search".into())]);
            (m.now.select, m.now.source) = (vec![Obj::Media(*i)], None)
        }
        Go::Source(t) => {
            m.now.panel = Some(PanelId::Viewer);
            m.lead(Act::Source(*t), vec![To::Source(*t)]);
            m.now.source = Some(*t)
        }
        Go::Range(r) => {
            m.now.panel = Some(PanelId::Timeline);
            m.lead(Act::Range(r.clone()), vec![To::Time(r.from)]);
            (m.now.select, m.now.range) = (vec![], Some(r.clone()))
        }
        Go::Press(id) => {
            let mut to = vec![To::Command(id)];
            // (what it is about: the stretch that is marked, what is chosen)
            let marked = m.stands().active().and_then(|q| q.mark_in.zip(q.mark_out)).filter(|_| id.starts_with("range.") || *id == "mark.clear");
            let range = marked.or(m.now.range.as_ref().map(|r| (r.from, r.to)));
            to.extend(range.map(|(a, b)| To::Span(a, b)));
            to.extend(id.strip_prefix("target.").map(|t| To::Path(format!("timeline/{}/target", t.to_uppercase()))));
            to.extend(m.now.select.last().map(|o| m.click_at(o)));
            m.now.panel = None;
            return does(m, hand, Act::Press(Some(id)), to);
        }
        Go::Copy => {
            let one = m.trial(Act::Press(Some("object.copy")), m.stands());
            let done = matches!(hand(&one), Tried::Came(_));
            m.lead(Act::Press(Some("object.copy")), vec![To::Command("object.copy")]);
            return done;
        }
        Go::Do(act, to) => {
            m.now.panel = Some(if matches!(act, Act::Drop(..) | Act::Take(..)) { PanelId::Browser } else { PanelId::Timeline });
            return does(m, hand, act.clone(), vec![to.clone()]);
        }
        Go::Set(c) => return set(m, hand, c),
    }
    true
}
/// A value is set where its control is.
fn set(m: &mut Maker, hand: Hand, c: &Change) -> bool {
    // (numbers in rows of their own: one after the other)
    let own = lesson::by_rows(&m.stands(), m.after, c);
    if own.len() > 1 || own[0] != *c {
        return own.iter().all(|x| {
            m.leads_to(x);
            let q = m.after.active().cloned();
            does(m, hand, Act::Set(x.clone()), vec![To::Addr(x.addr(q.as_deref()))])
        });
    }
    let chosen = m.now.select.clone();
    m.leads_to(c);
    // (several that are chosen stay chosen)
    if chosen.len() > 1 && chosen.contains(&c.obj) {
        m.now.select = chosen
    }
    let q = m.after.active().cloned();
    let to = vec![To::Addr(c.addr(q.as_deref())), To::Addr(changes::object(q.as_deref(), &c.obj))];
    match text_of(m.after, c) {
        Some(t) => does(m, hand, Act::Type("", t, Some(c.clone())), to),
        None => does(m, hand, Act::Set(c.clone()), to),
    }
}
/// The words of a value that has words.
fn text_of(p: &Project, c: &Change) -> Option<String> {
    let What::Value(id) = &c.what else { return None };
    let q = p.active()?;
    match (&c.obj, c.table, id.as_str()) {
        (Obj::Clip(i), Table::Content, "text") => Some(q.clip(*i)?.gen_params.text("text").to_string()),
        (Obj::Clip(i), Table::Own, "name") => Some(q.clip(*i)?.name.clone()),
        (Obj::Marker(i), Table::Own, "name") => Some(q.markers.iter().find(|x| x.id == *i)?.name.clone()),
        _ => None,
    }
}
/// It came to what the agent left; and wherever the playhead is, unless it was said where to put it.
fn proven(m: &Maker, n: usize, hand: Hand) -> bool {
    if m.out.len() == n || !alike(&m.stands(), m.after) {
        return false;
    }
    let l = &m.out[n..];
    if l.iter().any(|x| matches!(x.act, Act::Playhead(_))) {
        return true;
    }
    let end = m.before.active().map_or(Time::ZERO, |q| q.duration());
    [Time::ZERO, Time(end.0 / 3), Time(end.0 * 9 / 10)].into_iter().all(|t| {
        let mut p = m.before.clone();
        for x in l.iter().filter(|x| !x.leads) {
            let mut one = m.trial(x.act.clone(), p);
            one.scene = lesson::Scene { at: Some(t), ..x.scene.clone() };
            match hand(&one) {
                Tried::Came(then) => p = then,
                _ => return false,
            }
        }
        alike(&p, m.after)
    })
}
fn first_of(m: &mut Maker, hand: Hand, ways: impl IntoIterator<Item = Way>) -> Option<()> {
    one_of(m, hand, ways, right)
}
/// The same; nothing is put right behind it.
fn just_one_of(m: &mut Maker, hand: Hand, ways: impl IntoIterator<Item = Way>) -> Option<()> {
    one_of(m, hand, ways, |m, n, hand| proven(m, n, hand))
}
fn one_of(m: &mut Maker, hand: Hand, ways: impl IntoIterator<Item = Way>, good: impl Fn(&mut Maker, usize, Hand) -> bool) -> Option<()> {
    let (n, now) = (m.out.len(), m.now.clone());
    for w in ways {
        // (values have pages of their own)
        if !w.is_empty() {
            m.page(Page::Edit)
        }
        if w.iter().all(|g| go(m, hand, g)) && good(m, n, hand) {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now.clone()
    }
    None
}
/// What goes with nothing chosen. The clip under the playhead is always chosen by itself: where that comes to something else, the choice is taken away first. `n`: from this one on.
pub(super) fn freed(out: &mut Vec<Move>, n: usize, hand: Hand) {
    let mut k = n;
    while k < out.len() {
        let x = out[k].clone();
        let need = || {
            let (p, then) = x.states.as_ref().filter(|_| !x.leads && !x.told && !x.rough && matches!(x.act, Act::Press(Some(_))) && x.scene.select.is_empty() && x.scene.range.is_none())?;
            let t = x.scene.at?;
            let c = p.active().filter(|q| !q.album)?.video.iter().rev().filter(|k| !k.muted).find_map(|k| k.at(t).map(|c| c.1.id))?;
            Some((p.clone(), then.clone(), lesson::Scene { select: vec![Obj::Clip(c)], ..x.scene.clone() }))
        };
        if let Some((p, then, scene)) = need() {
            let one = Move { scene: scene.clone(), tries: true, states: Some((p.clone(), then.clone())), ..x.clone() };
            // (what cannot be tried out with it is told as it was)
            if matches!(hand(&one), Tried::Came(q) if !alike(&q, &then)) {
                let lead = Move { act: Act::Press(Some("selection.none")), leads: true, to: vec![To::Command("selection.none")], scene, states: Some((p.clone(), p)), ..x.clone() };
                out.insert(k, lead);
                k += 1
            }
        }
        k += 1
    }
}
/// What still differs is put right: values and places of what is there.
fn right(m: &mut Maker, n: usize, hand: Hand) -> bool {
    let mut had: Vec<Change> = vec![];
    for _ in 0..MORE {
        let p = m.stands();
        if alike(&p, m.after) {
            break;
        }
        let l = changes::between(&p, m.after);
        // (what was there before lies where it lies)
        let own = |c: &Change| match (&c.what, &c.obj) {
            (What::Value(_), _) => true,
            (What::Moved, Obj::Clip(i)) => m.before.active().is_some_and(|q| q.clip(*i).is_none()),
            _ => false,
        };
        // (words before how they look)
        let mut l: Vec<Change> = l.into_iter().filter(|c| !had.contains(c) && own(c)).collect();
        l.sort_by_key(|c| !matches!(&c.what, What::Value(id) if id == "text"));
        let Some(c) = l.into_iter().next() else {
            // (between two frames nobody sets a keyframe by hand)
            let near = m.out.len() > n && alike(&keys_moved(&p, m.after, &had), m.after);
            if near {
                m.out[n..].iter_mut().filter(|x| !x.leads).for_each(|x| x.rough = true)
            }
            return near;
        };
        had.push(c.clone());
        let done = match (&c.what, &c.obj) {
            (What::Value(id), _) if keys_of(m.after, &c, id).is_some_and(|k| !k.is_empty()) => keyed(m, hand, &c),
            (What::Value(_), _) => set(m, hand, &c),
            (_, Obj::Clip(i)) => {
                let (Some(x), Some(y)) = (p.active().and_then(|q| q.clip(*i)), m.after.active().and_then(|q| q.clip(*i))) else { return false };
                // (what comes behind it went along)
                let along = changes::between(&p, m.after).iter().any(|c| c.what == What::Moved && m.before.active().is_some_and(|q| matches!(c.obj, Obj::Clip(k) if q.clip(k).is_some())));
                let act = match x.start == y.start && x.dur != y.dur || x.end() == y.end() {
                    true if along => Act::Ripple(*i),
                    true => Act::Edge(*i),
                    false => Act::Carry(*i),
                };
                m.page(Page::Edit);
                m.choose_all(&[c.obj.clone()]);
                m.now.panel = Some(PanelId::Timeline);
                does(m, hand, act, vec![To::Addr(format!("clip:{i}"))])
            }
            _ => false,
        };
        if !done {
            return false;
        }
    }
    proven(m, n, hand)
}
/// A part of it is the goal: what a hand does there, as it is found; the rest is told. `n`: how many others there are.
fn begun(m: &mut Maker, first: &ProjectRef, n: usize, f: impl FnOnce(&mut Maker) -> Option<()>) -> Option<()> {
    let mut sub = Maker { out: std::mem::take(&mut m.out), now: m.now.clone(), step: m.step, before: m.before, after: first, part: true };
    let ok = f(&mut sub);
    (m.out, m.now) = (sub.out, sub.now);
    ok?;
    if n > 0 {
        m.now.select = vec![];
        m.now.range = None;
        m.comes_to(Act::Others(n), vec![], m.after.clone())
    }
    Some(())
}
fn call(m: &Maker, hand: Hand, p: &ProjectRef, tool: &'static str, a: serde_json::Value) -> Option<ProjectRef> {
    match hand(&m.trial(Act::Call(tool, a), p.clone())) {
        Tried::Came(x) => Some(x),
        _ => None,
    }
}
fn frames(q: &Sequence, t: Time) -> String {
    format!("{}f", q.rate.to_frame_round(t))
}
// ------------------------------------------------------------------ taking something out
/// What was taken out of a timeline: stretches of its time, on some or all of its tracks.
#[derive(Debug)]
struct Gone {
    ranges: Vec<(Time, Time)>,
    /// What comes later moved up.
    close: bool,
    /// None: all that have something there.
    tracks: Option<Vec<Id>>,
}
fn joined(mut v: Vec<(Time, Time)>) -> Vec<(Time, Time)> {
    v.sort();
    let mut out: Vec<(Time, Time)> = vec![];
    for (a, b) in v.into_iter().filter(|r| r.1 > r.0) {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}
/// `a` without `b`.
fn less(a: &[(Time, Time)], b: &[(Time, Time)]) -> Vec<(Time, Time)> {
    let mut out = vec![];
    for &(x, y) in a {
        let mut at = x;
        for &(f, t) in b.iter().filter(|r| r.1 > x && r.0 < y) {
            if f > at {
                out.push((at, f))
            }
            at = at.max(t)
        }
        if at < y {
            out.push((at, y))
        }
    }
    out
}
/// Where what a clip shows now lay before: it is the clip, or a piece of one. `behind`: of something that looks the same from its beginning to its end (a title, a still) and begins elsewhere
/// now, it is the end that is left.
fn lay(t: &TrackRef, y: &Clip, behind: bool) -> Option<Time> {
    let within = |x: &ClipRef| {
        if behind && !x.has_source() && x.kind == y.kind && y.start != x.start && y.dur < x.dur {
            return (x.gen_params == y.gen_params && x.generator == y.generator).then(|| x.end() - y.dur);
        }
        let same = (x.media, x.kind, x.sequence, x.reverse, x.freeze) == (y.media, y.kind, y.sequence, y.reverse, y.freeze) && x.generator == y.generator && x.speed == y.speed;
        let from = if x.speed > 0.0 { x.start + (y.src_in - x.src_in).mul_f64(1.0 / x.speed) } else { x.start };
        (same && from >= x.start && from + y.dur <= x.end()).then_some(from)
    };
    if let Some(f) = t.clips.iter().find(|x| x.id == y.id).and_then(within) {
        return Some(f);
    }
    // (what is taken out brings nothing later)
    t.clips.iter().filter_map(within).filter(|f| *f >= y.start).min_by_key(|f| *f - y.start)
}
fn gone(p: &Sequence, q: &Sequence) -> Option<Gone> {
    // (as few stretches as it can have been)
    let (a, b) = (gone_as(p, q, false), gone_as(p, q, true));
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.ranges.len() < a.ranges.len() { b } else { a }),
        (a, b) => a.or(b),
    }
}
fn gone_as(p: &Sequence, q: &Sequence, behind: bool) -> Option<Gone> {
    let mut all = vec![];
    let mut close = false;
    for t in p.video.iter().chain(&p.audio) {
        let now = q.track(t.id)?;
        let mut kept = vec![];
        for y in &now.clips {
            let from = lay(t, y, behind)?;
            if y.start > from {
                return None;
            }
            close |= y.start < from;
            kept.push((from, from + y.dur))
        }
        let full = joined(t.clips.iter().map(|c| (c.start, c.end())).collect());
        let left = less(&full, &joined(kept));
        all.push((t.id, full, left))
    }
    let ranges = joined(all.iter().flat_map(|x| x.2.clone()).collect());
    if ranges.is_empty() || q.tracks().any(|t| p.track(t.id).is_none()) {
        return None;
    }
    let (mut on, mut off) = (vec![], false);
    for (t, full, left) in &all {
        let want = less(full, &less(full, &ranges));
        match (want == *left, left.is_empty()) {
            (true, false) => on.push(*t),
            (true, true) => {}
            (false, true) => off = true,
            _ => return None,
        }
    }
    Some(Gone { ranges, close, tracks: off.then_some(on) })
}
fn taken_out(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let less = plan.changes.iter().any(|c| matches!(c.what, What::Removed | What::Moved) && matches!(c.obj, Obj::Clip(_)));
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    let g = if less { gone(&p, &q)? } else { return None };
    let on = |t: Id| g.tracks.as_ref().is_none_or(|v| v.contains(&t));
    // whole clips are chosen and removed
    let hit: Vec<(TrackKind, ClipRef)> = p.video.iter().chain(&p.audio).filter(|t| on(t.id)).flat_map(|t| t.clips.iter().map(|c| (t.kind, c.clone()))).filter(|(_, c)| g.ranges.iter().any(|r| c.start < r.1 && c.end() > r.0)).collect();
    let remove = match g.close {
        true => "object.removeClose",
        // (to be put in elsewhere)
        false if step.op == "cut" => "object.cut",
        false => "object.remove",
    };
    if hit.len() <= 2 * CLICKS && hit.iter().all(|(_, c)| g.ranges.iter().any(|r| r.0 <= c.start && c.end() <= r.1)) {
        // (what is linked to a picture goes with it)
        let pictures: BTreeSet<Id> = hit.iter().filter(|x| x.0 == TrackKind::Video).map(|x| x.1.link).filter(|l| *l != 0).collect();
        let v: Vec<Obj> = hit.iter().filter(|(k, c)| *k == TrackKind::Video || !pictures.contains(&c.link)).map(|(_, c)| Obj::Clip(c.id)).collect();
        if v.len() <= CLICKS {
            return first_of(m, hand, [vec![Go::Choose(v), Go::Press(remove)]]);
        }
    }
    // a command that does all of it
    if g.ranges.len() > 1 {
        let (n, now) = (m.out.len(), m.now.clone());
        for id in ["transcript.pauses"] {
            if first_of(m, hand, [vec![Go::Press(id)]]).is_some() {
                return Some(());
            }
            m.out.truncate(n);
            m.now = now.clone()
        }
    }
    // stretches of time: one, or the first of them
    let out = |m: &Maker, hand: Hand, p: &ProjectRef, (a, b): (Time, Time)| {
        let s = p.active()?.clone();
        let mut x = json!({"op": if g.close { "extract" } else { "lift" }, "from": frames(&s, a), "to": frames(&s, b)});
        if let Some(t) = &g.tracks {
            x["tracks"] = json!(t.iter().map(|t| s.track_label(*t)).collect::<Vec<_>>())
        }
        call(m, hand, p, "edit", x)
    };
    let mut near = false;
    let first = match g.ranges.as_slice() {
        [_] => m.after.clone(),
        l if l.len() <= MANY => {
            let first = out(m, hand, &m.before.clone(), l[0])?;
            let by = if g.close { l[0].1 - l[0].0 } else { Time::ZERO };
            let mut now = first.clone();
            for r in l[1..].iter().rev() {
                now = out(m, hand, &now, (r.0 - by, r.1 - by))?
            }
            near = !alike(&now, m.after);
            if near && !nearly(&now, m.after, l.len()) {
                return None;
            }
            first
        }
        _ => return None,
    };
    let (a, b) = g.ranges[0];
    let tracks: Vec<Id> = p.tracks().filter(|t| t.kind != TrackKind::Subtitle && !t.locked && g.tracks.as_ref().is_none_or(|v| v.contains(&t.id))).map(|t| t.id).collect();
    let range = Range { seq: p.id, from: a, to: b, tracks };
    let close = if g.close { "range.removeClose" } else { "range.remove" };
    let last = b - p.rate.frame_dur();
    let from = m.out.len();
    begun(m, &first, g.ranges.len() - 1, |m| {
        let (n, now) = (m.out.len(), m.now.clone());
        if lesson::cut_out(m, hand).is_some() {
            return Some(());
        }
        m.out.truncate(n);
        m.now = now;
        // (marks that were there are the person's)
        let free = (p.mark_in, p.mark_out, p.sound_in, p.sound_out) == (None, None, None, None);
        let marked = free.then(|| vec![Go::Choose(vec![]), Go::At(a), Go::Press("mark.in"), Go::At(last), Go::Press("mark.out"), Go::Press(close), Go::Press("mark.clear")]);
        just_one_of(m, hand, marked.into_iter().chain([vec![Go::Range(range.clone()), Go::Press(remove)]]))
    })?;
    if near {
        m.out[from..].iter_mut().filter(|x| !x.leads).for_each(|x| x.rough = true)
    }
    Some(())
}
/// The same but for a part of a frame: sound is cut between frames by programs, and at frames by hand. `n`: how many times.
fn nearly(a: &ProjectRef, b: &ProjectRef, n: usize) -> bool {
    let (Some(p), Some(q)) = (a.active(), b.active()) else { return false };
    let (one, all) = (p.rate.frame_dur(), p.rate.frame_dur() * n as i64);
    let mut x = (**a).clone();
    let Ok(s) = x.seq_mut(p.id) else { return false };
    for (t, w) in s.video.iter_mut().chain(&mut s.audio).chain(&mut s.subs).zip(q.tracks()) {
        if t.clips.len() != w.clips.len() || t.id != w.id {
            return false;
        }
        let fit = |c: &ClipRef, d: &ClipRef| {
            let close = (c.start - d.start).abs() <= all && (c.dur - d.dur).abs() <= one && (c.src_in - d.src_in).abs() <= one;
            if close && (c.start, c.dur, c.src_in) != (d.start, d.dur, d.src_in) { Arc::new(Clip { start: d.start, dur: d.dur, src_in: d.src_in, key_origin: d.key_origin, ..(**c).clone() }) } else { c.clone() }
        };
        let v = t.clips.iter().zip(w.clips.iter()).map(|(c, d)| fit(c, d)).collect();
        Arc::make_mut(t).clips = v
    }
    alike(&x, b)
}
// ------------------------------------------------------------------ cutting
fn split(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    if !plan.changes.iter().any(|c| c.what == What::Added) || p.duration() != q.duration() {
        return None;
    }
    // where a clip begins that lay inside of one before
    let mut at: BTreeMap<Time, Vec<Id>> = BTreeMap::new();
    for t in p.tracks() {
        for y in &q.track(t.id)?.clips {
            if let Some(x) = t.clips.iter().find(|x| x.start < y.start && y.start < x.end()) {
                at.entry(y.start).or_default().push(x.id)
            }
        }
    }
    let (t, cut) = at.iter().next().map(|(t, v)| (*t, v.clone()))?;
    if at.len() > MANY {
        return None;
    }
    let first = match at.len() {
        1 => m.after.clone(),
        _ => {
            let each = |m: &Maker, hand: Hand, p: &ProjectRef, t: Time| call(m, hand, p, "edit", json!({"op": "split", "at": frames(&q, t)}));
            let first = each(m, hand, &m.before.clone(), t)?;
            let mut now = first.clone();
            for t in at.keys().skip(1) {
                now = each(m, hand, &now, *t)?
            }
            if !alike(&now, m.after) {
                return None;
            }
            first
        }
    };
    let clips: Vec<Obj> = cut.iter().take(CLICKS).map(|c| Obj::Clip(*c)).collect();
    begun(m, &first, at.len() - 1, |m| {
        first_of(m, hand, [
            vec![Go::Choose(vec![]), Go::At(t), Go::Press("cut.split")],
            vec![Go::Choose(vec![]), Go::At(t), Go::Press("cut.splitAll")],
            vec![Go::Choose(clips[..1].to_vec()), Go::At(t), Go::Press("cut.split")],
            vec![Go::Choose(clips), Go::At(t), Go::Press("cut.split")],
        ])
    })
}
// ------------------------------------------------------------------ moving and trimming
/// Clips that lie elsewhere, or are longer or shorter, and nothing else.
fn only_moved(m: &Maker, plan: &Plan) -> Option<Vec<(ClipRef, ClipRef)>> {
    if plan.changes.is_empty() || !plan.changes.iter().all(|c| c.what == What::Moved && matches!(c.obj, Obj::Clip(_))) {
        return None;
    }
    let (p, q) = (m.before.active()?, m.after.active()?);
    let mut v: Vec<(ClipRef, ClipRef)> = plan.changes.iter().filter_map(|c| if let Obj::Clip(i) = c.obj { Some((p.clip(i)?.clone(), q.clip(i)?.clone())) } else { None }).collect();
    // (pictures before sound)
    let sound = |c: &ClipRef| p.find(c.id).is_some_and(|f| f.0.kind != TrackKind::Video);
    v.sort_by_key(|x| (sound(&x.0), x.0.start));
    Some(v)
}
/// It lies on a track of sound.
fn sounds(m: &Maker, i: Id) -> bool {
    m.before.active().and_then(|q| q.find(i)).is_some_and(|f| f.0.kind == TrackKind::Audio)
}
fn at_clip(i: Id) -> To {
    To::Addr(format!("clip:{i}"))
}
fn carried(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let same = |x: &(ClipRef, ClipRef)| x.0.dur == x.1.dur && x.0.src_in == x.1.src_in;
    let Some(v) = only_moved(m, plan).filter(|v| v.iter().all(same)) else {
        // (what lay where it was put is gone, or shorter: it was said what is moved)
        let p = m.before.active()?.clone();
        let all: Vec<Id> = step.args["clips"].as_array().filter(|_| step.tool == "edit" && step.op == "move")?.iter().filter_map(|c| c.as_str()?.strip_prefix("clip:")?.parse().ok()).filter(|i| p.clip(*i).is_some()).collect();
        let lead = *all.first()?;
        let chosen: Vec<Obj> = all.iter().map(|i| Obj::Clip(*i)).collect();
        return if chosen.len() <= CLICKS { just_one_of(m, hand, [Act::Carry(lead), Act::Insert(lead)].map(|a| vec![Go::Choose(chosen.clone()), Go::Do(a, at_clip(lead))])) } else { None };
    };
    let mut ways: Vec<Way> = vec![];
    // (first what it was said to be; then what went furthest: others only made room)
    let named = |c: &ClipRef| step.args["clips"].as_array().into_iter().flatten().any(|x| x.as_str().is_some_and(|x| x == format!("clip:{}", c.id)));
    let mut by_hand: Vec<&(ClipRef, ClipRef)> = v.iter().collect();
    by_hand.sort_by_key(|x| (!named(&x.0), sounds(m, x.0.id), std::cmp::Reverse((x.1.start - x.0.start).abs())));
    for (x, _) in by_hand.into_iter().take(6) {
        for act in [Act::Carry(x.id), Act::Insert(x.id)] {
            ways.push(vec![Go::Choose(vec![Obj::Clip(x.id)]), Go::Do(act, at_clip(x.id))])
        }
    }
    // several together: those that went as far as the first
    for lead in v.iter().take(2) {
        let by = lead.1.start - lead.0.start;
        let mut links = BTreeSet::new();
        let all: Vec<Obj> = v.iter().filter(|x| x.1.start - x.0.start == by && (x.0.link == 0 || links.insert(x.0.link))).map(|x| Obj::Clip(x.0.id)).collect();
        if (2..=CLICKS).contains(&all.len()) {
            for act in [Act::Carry(lead.0.id), Act::Insert(lead.0.id)] {
                ways.push(vec![Go::Choose(all.clone()), Go::Do(act, at_clip(lead.0.id))])
            }
        }
    }
    just_one_of(m, hand, ways)
}
fn trimmed(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let v = only_moved(m, plan)?;
    let mut ways: Vec<Way> = vec![];
    for (x, y) in v.iter().take(6) {
        let c = Go::Choose(vec![Obj::Clip(x.id)]);
        let (longer, slipped) = (x.dur != y.dur, x.src_in != y.src_in);
        let acts: Vec<Act> = match (longer, slipped) {
            (true, _) => vec![Act::Roll(x.id), Act::Edge(x.id), Act::Ripple(x.id)],
            (false, true) => vec![Act::Slip(x.id)],
            _ => vec![Act::Slide(x.id)],
        };
        ways.extend(acts.into_iter().map(|a| vec![c.clone(), Go::Do(a, at_clip(x.id))]))
    }
    just_one_of(m, hand, ways)
}
/// An edge that is dragged can be brought to the playhead by a key, where that comes to the same.
pub(super) fn by_key(m: &Move, hand: Hand) -> Option<(Time, &'static str)> {
    let (Act::Edge(k) | Act::Ripple(k) | Act::Roll(k)) = m.act else { return None };
    let (before, after) = m.states.as_ref().filter(|_| !m.told)?;
    let (x, y) = (before.active()?.clip(k)?.clone(), after.active()?.clip(k)?.clone());
    let head = y.src_in != x.src_in || y.start != x.start;
    let (t, id) = match (&m.act, head) {
        (Act::Edge(_), true) => (y.start, "trim.headOpen"),
        (Act::Edge(_), false) => (y.end(), "trim.tailOpen"),
        (Act::Ripple(_), true) => (x.start + (x.dur - y.dur), "trim.head"),
        (Act::Ripple(_), false) => (y.end(), "trim.tail"),
        (_, true) => (y.start, "trim.extend"),
        _ => (y.end(), "trim.extend"),
    };
    let select = if matches!(m.act, Act::Roll(_)) { vec![] } else { vec![Obj::Clip(k)] };
    let one = Move { act: Act::Press(Some(id)), tries: true, leads: false, to: vec![], scene: lesson::Scene { select, at: Some(t), ..m.scene.clone() }, ..m.clone() };
    matches!(hand(&one), Tried::Came(p) if alike(&p, after)).then_some((t, id))
}
// ------------------------------------------------------------------ placing and pasting
/// What came in: pictures first, each with what is linked to it.
fn came(p: &Sequence, q: &Sequence) -> Vec<Vec<(TrackKind, ClipRef)>> {
    let mut v: Vec<Vec<(TrackKind, ClipRef)>> = vec![];
    for t in q.video.iter().chain(&q.audio).chain(&q.subs) {
        for c in t.clips.iter().filter(|c| p.clip(c.id).is_none()) {
            match v.iter_mut().find(|g| c.link != 0 && g[0].1.link == c.link) {
                Some(g) => g.push((t.kind, c.clone())),
                None => v.push(vec![(t.kind, c.clone())]),
            }
        }
    }
    v.sort_by_key(|g| g[0].1.start);
    v
}
fn placed(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    if step.tool == "replace" {
        return replaced(m, plan, hand);
    }
    if !matches!(step.tool.as_str(), "place" | "transcript" | "batch" | "ui_control") {
        return None;
    }
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    // (in and out of the timeline say where something goes, and how much of it)
    if p.mark_in.is_some() || p.mark_out.is_some() {
        return None;
    }
    // (what it fell into is in two pieces: the second is no source)
    let piece = |c: &Clip| p.tracks().flat_map(|t| &t.clips).any(|x| (x.media, x.kind) == (c.media, c.kind) && x.src_in <= c.src_in && c.src_in + c.dur <= x.src_in + x.dur && q.clip(x.id).is_none_or(|y| y.dur < x.dur));
    let mut new = came(&p, &q);
    if new.len() > 1 {
        new.retain(|g| !piece(&g[0].1))
    }
    let [one] = &new[..] else { return None };
    let (kind, c) = one.first()?.clone();
    if c.kind != ClipKind::Media || c.speed != 1.0 || c.reverse || c.freeze {
        return None;
    }
    let item = m.before.media.get(&c.media)?.clone();
    // the part of it that was taken: by its marks, where it is not all of it
    let rate = item.info.video.first().map_or(q.rate, |v| v.rate);
    let long = item.info.duration.max(item.info.audio.iter().map(|a| a.duration).max().unwrap_or_default());
    let (from, to) = (c.src_in, c.src_in + c.dur);
    let near = |a: Time, b: Time| (a - b).abs() <= rate.frame_dur().max(q.rate.frame_dur());
    let whole = item.info.is_still() || near(from, Time::ZERO) && near(to, long);
    let marks = (item.mark_in, item.mark_out) == (Some(from), Some(to));
    if !whole && !marks && (item.mark_in.is_some() || item.mark_out.is_some()) {
        // (marks that were there are the person's)
        return None;
    }
    let mut start = vec![Go::Choose(vec![]), Go::Browse("pool"), Go::Media(c.media)];
    if !whole && !marks {
        // (from its beginning, to its end: there is nothing to mark)
        if !near(from, Time::ZERO) {
            start.extend([Go::Source(from), Go::Press("mark.in")])
        }
        if !near(to, long) {
            start.extend([Go::Source(to - rate.frame_dur()), Go::Press("mark.out")])
        }
    }
    // only its picture, or only its sound
    let alone = one.len() == 1 && item.info.has_video() && item.info.has_audio() && !item.info.is_still();
    let [insert, overwrite, append, on_top] = match kind {
        TrackKind::Video if alone => crate::verbs::cut::PICTURE,
        _ if alone => crate::verbs::cut::SOUND,
        _ => ["place.insert", "place.overwrite", "place.append", "place.onTop"],
    };
    let end = p.duration();
    let at_end = c.start == end || q.find(c.id).and_then(|f| p.track(f.0.id)).is_some_and(|t| t.end() == c.start);
    let mut ways: Vec<Way> = vec![];
    if at_end {
        ways.push([start.clone(), vec![Go::Press(append)]].concat())
    }
    for id in [insert, overwrite, on_top] {
        ways.push([start.clone(), vec![Go::At(c.start), Go::Press(id)]].concat())
    }
    if !alone {
        ways.push([start, vec![Go::Do(Act::Drop(Obj::Media(c.media), c.id, false), To::Path(item.name.clone()))]].concat())
    }
    first_of(m, hand, ways)
}
/// Another source in the place of a clip.
fn replaced(m: &mut Maker, plan: &Plan, hand: Hand) -> Option<()> {
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    let c = plan.changes.iter().find_map(|c| if let Obj::Clip(i) = c.obj { q.find(i).filter(|f| f.0.kind == TrackKind::Video).map(|f| f.2.clone()) } else { None })?;
    let was = p.clip(c.id).filter(|x| x.media != c.media)?;
    just_one_of(m, hand, [vec![Go::Choose(vec![]), Go::At(was.start + was.dur / 2), Go::Browse("pool"), Go::Media(c.media), Go::Press("place.replace")]])
}
/// Two clips show and sound the same, wherever they lie.
fn same_clip(a: &Clip, b: &Clip) -> bool {
    (a.media, a.kind, a.src_in, a.dur, a.speed) == (b.media, b.kind, b.src_in, b.dur, b.speed) && (a.sequence, a.comp, &a.generator) == (b.sequence, b.comp, &b.generator) && a.video == b.video && a.gen_params == b.gen_params
}
fn pasted(m: &mut Maker, step: &Step, _: &Plan, hand: Hand) -> Option<()> {
    if step.tool != "edit" || !matches!(step.op.as_str(), "paste" | "duplicate" | "copy") {
        return None;
    }
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    let new = came(&p, &q);
    let at = new.first()?[0].1.start;
    let of: Option<Vec<Obj>> = new.iter().map(|g| p.tracks().flat_map(|t| &t.clips).find(|x| same_clip(x, &g[0].1)).map(|x| Obj::Clip(x.id))).collect();
    let of = of.filter(|v| v.len() <= CLICKS)?;
    first_of(m, hand, [
        vec![Go::Choose(of.clone()), Go::Press("object.duplicate")],
        vec![Go::Choose(of.clone()), Go::Copy, Go::At(at), Go::Press("object.paste")],
        vec![Go::Choose(of), Go::Copy, Go::At(at), Go::Press("object.pasteInsert")],
    ])
}
/// What one clip has is pasted onto others.
fn attributes(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    if !matches!((step.tool.as_str(), step.op.as_str()), ("edit", "paste_attributes") | ("grade", "apply")) {
        return None;
    }
    let p = m.before.active()?.clone();
    let mut to: Vec<Id> = plan.changes.iter().filter_map(|c| if let Obj::Clip(i) | Obj::Node(i, _) | Obj::Window(i, ..) | Obj::Fx(i, _) = c.obj { Some(i) } else { None }).collect();
    to.sort_by_key(|i| p.clip(*i).map(|c| c.start));
    to.dedup();
    // (the sound goes with its picture)
    let pictures: BTreeSet<Id> = to.iter().filter_map(|i| p.find(*i)).filter(|f| f.0.kind == TrackKind::Video).map(|f| f.2.link).filter(|l| *l != 0).collect();
    to.retain(|i| p.find(*i).is_some_and(|f| f.0.kind == TrackKind::Video || !pictures.contains(&f.2.link)));
    if to.is_empty() || to.len() > CLICKS {
        return None;
    }
    let said = step.args["from"].as_str().and_then(|s| s.strip_prefix("clip:")).and_then(|s| s.parse::<Id>().ok());
    let from = p.video.iter().flat_map(|t| &t.clips).map(|c| c.id).filter(|i| !to.contains(i) && said.is_none_or(|x| x == *i)).take(12);
    let named: Vec<String> = match step.tool.as_str() {
        "grade" => vec!["grade".into()],
        _ => step.args["what"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(String::from)).collect(),
    };
    let on: Vec<Obj> = to.iter().map(|i| Obj::Clip(*i)).collect();
    let mut ways = vec![];
    for i in from {
        for what in [vec![], named.clone()] {
            ways.push(vec![Go::Choose(vec![Obj::Clip(i)]), Go::Copy, Go::Choose(on.clone()), Go::Do(Act::Onto(what), at_clip(to[0]))])
        }
    }
    just_one_of(m, hand, ways)
}
/// One of several commands that are of a kind (a frame of each shape, a move of each direction) does it.
fn family(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let of = |id: &'static str| id.split_once('.').map_or("", |x| x.0);
    let kinds: BTreeSet<&str> = super::hands::of(&step.tool, &step.op).iter().filter_map(|h| if let super::hands::Hand::Cmd(id) = h { Some(of(id)) } else { None }).filter(|k| matches!(*k, "pan" | "crop" | "pip" | "ramp" | "fade")).collect();
    let mut clips: Vec<Id> = plan.changes.iter().filter_map(|c| if let Obj::Clip(i) | Obj::Fx(i, _) = c.obj { Some(i) } else { None }).collect();
    clips.dedup();
    let p = m.before.active()?.clone();
    clips.retain(|i| p.find(*i).is_some_and(|f| f.0.kind == TrackKind::Video));
    clips.sort_by_key(|i| p.clip(*i).map(|c| c.start));
    clips.dedup();
    if kinds.is_empty() || clips.is_empty() {
        return None;
    }
    let ids = || crate::registry::CMDS.iter().map(|c| c.id).filter(|id| kinds.contains(of(id)) && can_be_tried(id) && *id != "pan.rects");
    let chosen = [vec![Obj::Clip(clips[0])], clips.iter().take(CLICKS).map(|i| Obj::Clip(*i)).collect()];
    let ways = chosen[..if clips.len() > 1 { 2 } else { 1 }].iter().flat_map(|v| ids().map(|id| vec![Go::Choose(v.clone()), Go::Press(id)]));
    just_one_of(m, hand, ways)
}
// ------------------------------------------------------------------ making something, and putting it right
/// Titles and subtitles: added where the playhead is, then written, moved and dressed.
fn made(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    // (a mark on the timeline)
    if let [Change { obj: Obj::Marker(i), what: What::Added, .. }] = &plan.changes[..] {
        let t = q.markers.iter().find(|x| x.id == *i)?.t;
        return first_of(m, hand, [vec![Go::Choose(vec![]), Go::At(t), Go::Press("marker.add")]]);
    }
    let new = came(&p, &q);
    let (kind, c) = new.first()?.first()?.clone();
    // (what is said, all of it)
    if kind == TrackKind::Subtitle && new.len() > 1 {
        return just_one_of(m, hand, [vec![Go::Press("subtitle.fromSpeech")]]);
    }
    if new.len() > 1 {
        return None;
    }
    let mut ways: Vec<Way> = vec![];
    let start = vec![Go::Choose(vec![]), Go::At(c.start)];
    match (kind, c.kind) {
        (TrackKind::Subtitle, _) => ways.push([start.clone(), vec![Go::Press("subtitle.add")]].concat()),
        (_, ClipKind::Title) => ways.push([start.clone(), vec![Go::Press("title.add")]].concat()),
        _ => {}
    }
    // from the browser
    let said = |k: &str| step.args["source"][k].as_str().or(step.args[k].as_str()).map(String::from);
    let of = match c.kind {
        ClipKind::Title => Some(("titles", format!("title:{}", said("preset").unwrap_or("basic".into())))),
        ClipKind::Adjustment => Some(("generators", "generator:adjustment".to_string())),
        ClipKind::Generator => Some(("generators", format!("generator:{}", c.generator))),
        _ => None,
    };
    if let Some((tab, key)) = of {
        ways.push([start, vec![Go::Browse(tab), Go::Do(Act::Take(tab, key.clone()), To::Addr(key.clone()))]].concat());
        // (at the end there is nothing that makes room)
        for insert in if c.start < p.duration() { [true, false] } else { [false, true] } {
            ways.push(vec![Go::Choose(vec![]), Go::Browse(tab), Go::Do(Act::Drop(Obj::Preset(key.as_str().into()), c.id, insert), To::Addr(key.clone()))])
        }
    }
    first_of(m, hand, ways)
}
/// What is put onto a clip or a cut from the browser, and then set.
fn dressed(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let q = m.after.active()?.clone();
    let new: Vec<&Change> = plan.changes.iter().filter(|c| c.what == What::Added).collect();
    // (one that is there becomes another)
    let other = plan.changes.first().filter(|c| matches!((&c.obj, &c.what), (Obj::Transition(..), What::Value(_))) && plan.changes.iter().all(|x| x.obj == c.obj));
    let one = match (&new[..], other) {
        ([one], _) => *one,
        ([], Some(c)) => c,
        _ => return None,
    };
    let (tab, key, lead) = match &one.obj {
        Obj::Fx(c, f) if *c != 0 => {
            let k = q.clip(*c)?;
            let e = k.fx.iter().chain(&k.afx).find(|e| e.id == *f)?;
            ("effects", format!("{}:{}", if k.afx.iter().any(|e| e.id == *f) { "afx" } else { "fx" }, e.kind), Go::Choose(vec![Obj::Clip(*c)]))
        }
        Obj::Transition(c, e) => {
            let k = q.clip(*c)?;
            let (t, at) = if *e == Edge::Head { (k.head.as_ref()?, k.start) } else { (k.tail.as_ref()?, k.end()) };
            ("transitions", format!("transition:{}", t.kind), Go::At(at))
        }
        _ => return None,
    };
    let take = Go::Do(Act::Take(tab, key.clone()), To::Addr(key.clone()));
    let clip = matches!(lead, Go::Choose(_));
    let mut ways = vec![];
    if other.is_some() {
        ways.push(vec![])
    } else if !clip {
        ways.push(vec![Go::Choose(vec![]), lead.clone(), Go::Press("transition.add")])
    }
    ways.push(if clip { vec![lead, Go::Browse(tab), take] } else { vec![Go::Choose(vec![]), lead, Go::Browse(tab), take] });
    first_of(m, hand, ways)
}
// ------------------------------------------------------------------ taking something off again
/// Transitions and effects that are removed: clicked, and removed. A grade that goes back to nothing.
fn undressed(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let p = m.before.active()?.clone();
    let gone: Vec<&Change> = plan.changes.iter().filter(|c| c.what == What::Removed).collect();
    // both sides of one cut are one transition
    let mut cuts: BTreeMap<(Id, Time), Obj> = BTreeMap::new();
    let mut fx: Vec<(Id, Id)> = vec![];
    for c in &gone {
        match &c.obj {
            Obj::Transition(i, e) => {
                let (t, _, k) = p.find(*i)?;
                let o = cuts.entry((t.id, if *e == Edge::Head { k.start } else { k.end() })).or_insert_with(|| c.obj.clone());
                // (it belongs to the clip behind the cut)
                if *e == Edge::Head {
                    *o = c.obj.clone()
                }
            }
            Obj::Fx(c, f) if *c != 0 => fx.push((*c, *f)),
            _ => {}
        }
    }
    if !cuts.is_empty() && fx.is_empty() {
        // (pictures before their sound, which goes with them)
        let mut v: Vec<Obj> = cuts.iter().filter(|(k, _)| p.video.iter().any(|t| t.id == k.0)).map(|x| x.1.clone()).collect();
        if v.is_empty() {
            v = cuts.values().cloned().collect()
        }
        return if v.len() <= CLICKS { just_one_of(m, hand, [vec![Go::Choose(v), Go::Press("object.remove")]]) } else { None };
    }
    // effects: each is clicked where the inspector has it, and removed
    if (1..=CLICKS).contains(&fx.len()) && cuts.is_empty() {
        let n = m.out.len();
        m.page(Page::Edit);
        for (c, f) in fx {
            if m.now.select != [Obj::Clip(c)] {
                m.choose_all(&[Obj::Clip(c)])
            }
            m.now.panel = Some(PanelId::Inspector);
            let at = To::Addr(format!("fx:{f}"));
            m.lead(Act::Choose(Obj::Fx(c, f)), vec![at.clone()]);
            m.now.select = vec![Obj::Clip(c), Obj::Fx(c, f)];
            if !does(m, hand, Act::Press(Some("object.remove")), vec![To::Command("object.remove"), at]) {
                return None;
            }
            m.now.select = vec![Obj::Clip(c)]
        }
        return proven(m, n, hand).then_some(());
    }
    // a mask: its line in the list, and the key
    if let ([Change { obj: o @ Obj::Window(c, n, w), .. }], 1) = (&gone[..].iter().map(|c| (*c).clone()).collect::<Vec<_>>()[..], plan.changes.len()) {
        let from = m.out.len();
        m.page(Page::Color);
        m.choose(&[Obj::Clip(*c), Obj::Node(*c, *n)]);
        m.shape(o)?;
        let at = lesson::grade_of(m.before, *c)?.nodes.iter().find(|x| x.id == *n)?.windows.iter().position(|x| x.id == *w)?;
        let done = does(m, hand, Act::Press(Some("object.remove")), vec![To::Command("object.remove"), To::Path(format!("windows/list/rows/{at}/row.{at}"))]);
        m.now.select = vec![Obj::Clip(*c), Obj::Node(*c, *n)];
        return (done && proven(m, from, hand)).then_some(());
    }
    // a grade
    let mut clips: Vec<Id> = plan.changes.iter().filter_map(|c| if let Obj::Node(i, _) | Obj::Window(i, ..) = c.obj { Some(i) } else { None }).collect();
    clips.sort();
    clips.dedup();
    let [c] = &clips[..] else { return None };
    let plain = m.after.active()?.clip(*c)?.grade.is_none() || lesson::graded(m.after, *c).is_none();
    let nodes: Vec<Id> = lesson::grade_of(m.before, *c).map(|g| g.nodes.iter().map(|n| n.id).collect())?;
    if !plain || nodes.len() != 1 {
        return None;
    }
    let n = m.out.len();
    m.page(Page::Color);
    m.choose(&[Obj::Clip(*c)]);
    // (with the clip alone chosen the key is for the clip)
    let o = Obj::Node(*c, nodes[0]);
    m.now.panel = Some(PanelId::Nodes);
    let at = m.click_at(&o);
    m.lead(Act::Choose(o.clone()), vec![at]);
    m.now.select = vec![Obj::Clip(*c), o];
    m.now.panel = None;
    let done = does(m, hand, Act::Press(Some("object.reset")), vec![To::Command("object.reset"), To::Addr(format!("clip:{c}"))]);
    (done && proven(m, n, hand)).then_some(())
}
/// The sound of clips goes, and their pictures stay: they are unlinked first.
fn sound_gone(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let p = m.before.active()?.clone();
    let mut v = vec![];
    for c in plan.changes.iter().filter(|c| c.what == What::Removed) {
        let Obj::Clip(i) = c.obj else { return None };
        let (t, _, k) = p.find(i)?;
        if t.kind != TrackKind::Audio {
            return None;
        }
        // (with a picture that stays)
        if k.link != 0 && p.video.iter().flat_map(|t| &t.clips).any(|x| x.link == k.link) {
            v.push(Obj::Clip(i))
        }
    }
    if v.is_empty() || v.len() > CLICKS {
        return None;
    }
    just_one_of(m, hand, [vec![Go::Choose(v.clone()), Go::Press("clip.link"), Go::Choose(vec![]), Go::Choose(v), Go::Press("object.remove")]])
}
// ------------------------------------------------------------------ tracks
/// An effect of sound on a track: its strip in the mixer has a place for it, with a menu.
fn on_track(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let new: Vec<&Change> = plan.changes.iter().filter(|c| c.what == What::Added).collect();
    let [Change { obj: Obj::Fx(0, f), .. }] = &new[..] else { return None };
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    let (t, e) = q.audio.iter().find_map(|t| t.afx.iter().find(|e| e.id == *f).map(|e| (t.clone(), e.clone())))?;
    let had = p.track(t.id)?.afx.len();
    pn_model::schemas::audio_fx(&e.kind)?;
    let (label, n) = (p.track_label(t.id), m.out.len());
    let slot = crate::params::look::intern(&format!("strip.{label}/insert.{}", had + 1));
    let item = crate::params::look::intern(&format!("fx:{}", e.kind));
    m.page(Page::Audio);
    m.choose_all(&[]);
    m.now.panel = Some(PanelId::Mixer);
    m.lead(Act::Open(slot), vec![To::Path(slot.into())]);
    m.now.menu = Some(slot);
    let then = call(m, hand, &m.stands(), "fx", json!({"op": "add", "target": format!("track:{label}"), "type": e.kind}))?;
    m.comes_to(Act::Item(item), vec![To::Item(item), To::Path(slot.into())], then);
    m.now.menu = None;
    (m.out.len() > n && alike(&m.stands(), m.after)).then_some(())
}
/// A track that is silent, hidden, alone or locked: the switch at its name.
fn track_switched(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let [Change { obj: Obj::Track(i), what: What::Other, .. }] = &plan.changes[..] else { return None };
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    let (a, b) = (p.track(*i)?, q.track(*i)?);
    let label = p.track_label(*i);
    let (id, key, to) = match () {
        _ if a.muted != b.muted => ("muted", "enabled", b.muted),
        _ if a.solo != b.solo => ("solo", "solo", b.solo),
        _ if a.locked != b.locked => ("locked", "lock", b.locked),
        _ => return None,
    };
    let path = crate::params::look::intern(&format!("timeline/{label}/{key}"));
    let then = call(m, hand, &m.stands(), "track", json!({"op": "set", "track": label, "values": {id: to}}))?;
    m.page(Page::Edit);
    m.now.panel = Some(PanelId::Timeline);
    m.comes_to(Act::At(path), vec![To::Path(path.into())], then);
    alike(&m.stands(), m.after).then_some(())
}
/// A track that gets a name: it is clicked, and its name is in the inspector.
fn track_named(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let [Change { obj: Obj::Track(i), what: What::Other, .. }] = &plan.changes[..] else { return None };
    let (p, q) = (m.before.active()?.clone(), m.after.active()?.clone());
    let (a, b) = (p.track(*i)?, q.track(*i)?);
    if a.name == b.name || b.name.is_empty() {
        return None;
    }
    let n = m.out.len();
    m.page(Page::Edit);
    m.choose_all(&[Obj::Track(*i)]);
    m.now.panel = Some(PanelId::Inspector);
    let c = Change { obj: Obj::Track(*i), table: Table::Own, what: What::Value("name".into()), sound: false };
    let to = vec![To::Addr(c.addr(Some(&q)))];
    (does(m, hand, Act::Type("", b.name.clone(), Some(c)), to) && proven(m, n, hand)).then_some(())
}
/// So many values of captions are set one after the other.
const LOOKS: usize = 24;
/// How all captions of a track look: the track is chosen, and its style is in the inspector. What is ready is in the list of caption styles.
fn captions_look(m: &mut Maker, step: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let i = if let Obj::Track(i) = plan.changes.first()?.obj { i } else { return None };
    let a = m.before.active()?.track(i).filter(|t| t.kind == TrackKind::Subtitle)?.clone();
    if plan.changes.len() > LOOKS || plan.changes.iter().any(|c| c.obj != Obj::Track(i) || c.sound || !matches!(c.what, What::Value(_))) {
        return None;
    }
    let n = m.out.len();
    // (one of them is seen)
    m.now.at = a.clips.first().map(|c| c.start + c.dur / 2);
    if let Some((look, (name, item))) = step.args["preset"].as_str().and_then(|l| Some((l, crate::inspector::title::look_called(l)?))) {
        m.page(Page::Edit);
        m.choose_all(&[Obj::Track(i)]);
        m.now.panel = Some(PanelId::Inspector);
        let call = json!({"op": "style", "track": format!("track:{i}"), "preset": look});
        let pick = Act::Pick { at: "look", name, item: item.into(), tool: "subtitle", call };
        return (does(m, hand, pick, vec![To::Path("look".into())]) && proven(m, n, hand)).then_some(());
    }
    (plan.changes.iter().all(|c| set(m, hand, c)) && proven(m, n, hand)).then_some(())
}
// ------------------------------------------------------------------ keyframes
/// A mask that moves: keyframes of its own values, on the Colour page.
fn mask_moves(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let [c @ Change { obj: Obj::Window(..), what: What::Value(id), .. }] = &plan.changes[..] else { return None };
    keys_of(m.after, c, id).filter(|k| !k.is_empty())?;
    let n = m.out.len();
    (keyed(m, hand, c) && proven(m, n, hand)).then_some(())
}
/// The moments of the timeline at which a value has keyframes that it did not have.
fn keys_of(p: &Project, c: &Change, id: &str) -> Option<Vec<Time>> {
    let (Obj::Clip(i) | Obj::Window(i, ..)) = c.obj else { return None };
    let k = p.active()?.clip(i)?;
    let set = match c.table {
        Table::Main if matches!(c.obj, Obj::Window(..)) => &lesson::window_of(p, &c.obj)?.params,
        Table::Main => &k.video,
        Table::Audio => &k.audio,
        Table::Content => &k.gen_params,
        _ => return None,
    };
    let v = set.find(id)?;
    Some(v.keys.iter().flat_map(|l| l.iter()).map(|x| k.start + (x.t - k.key_origin)).collect())
}
/// The state with the keyframes of these values where they are in `after`, as far as that is less than a frame away.
fn keys_moved(p: &ProjectRef, after: &ProjectRef, l: &[Change]) -> Project {
    let mut x = (**p).clone();
    let (Some(q), Some(w)) = (p.active(), after.active()) else { return x };
    let one = q.rate.frame_dur();
    for c in l {
        let (Obj::Clip(i), What::Value(id)) = (&c.obj, &c.what) else { continue };
        let of = |k: &Clip| match c.table {
            Table::Main => k.video.find(id).cloned(),
            Table::Audio => k.audio.find(id).cloned(),
            _ => None,
        };
        let (Some(a), Some(b)) = (q.clip(*i).and_then(|k| of(k)), w.clip(*i).and_then(|k| of(k))) else { continue };
        let (Some(s), Some(t)) = (&a.keys, &b.keys) else { continue };
        let range = t.iter().flat_map(|k| k.v).fold(0f32, |m, v| m.max(v.abs()));
        let close = s.len() == t.len() && s.iter().zip(t.iter()).all(|(x, y)| (x.t - y.t).abs() <= one && x.interp == y.interp && (0..4).all(|n| (x.v[n] - y.v[n]).abs() <= range * 0.1));
        if let (true, Ok(k), Some(y)) = (close, x.clip_mut(q.id, *i), w.clip(*i)) {
            match c.table {
                Table::Main => k.video.take(id, &y.video),
                _ => k.audio.take(id, &y.audio),
            }
        }
    }
    x
}
/// At each of them the playhead, the first time the diamond, and the value.
fn keyed(m: &mut Maker, hand: Hand, c: &Change) -> bool {
    let What::Value(id) = &c.what else { return false };
    let had = keys_of(m.before, c, id).unwrap_or_default();
    let Some(all) = keys_of(m.after, c, id).filter(|v| v.len() <= 6) else { return false };
    let q = m.after.active().cloned();
    let to = || vec![To::Diamond(c.addr(q.as_deref()))];
    for (n, t) in all.iter().filter(|t| !had.contains(t)).enumerate() {
        m.leads_to(c);
        if matches!(c.obj, Obj::Window(..)) && m.shape(&c.obj).is_none() {
            return false;
        }
        m.playhead(*t);
        m.now.panel = Some(PanelId::Inspector);
        if n == 0 && had.is_empty() && !does(m, hand, Act::Key(c.clone()), to()) {
            return false;
        }
        // (one that has this value already gets its keyframe by the diamond)
        let now = changes::value(&m.stands(), c, *t);
        if now != changes::value(m.after, c, *t) {
            if !does(m, hand, Act::Set(c.clone()), vec![To::Addr(c.addr(q.as_deref()))]) {
                return false;
            }
        } else if (n > 0 || !had.is_empty()) && !does(m, hand, Act::Key(c.clone()), to()) {
            return false;
        }
    }
    true
}
// ------------------------------------------------------------------ the same on several things
/// Values that several clips got alike: they are chosen together, and each is set once.
fn on_all(m: &mut Maker, _: &Step, plan: &Plan, hand: Hand) -> Option<()> {
    let mut by: BTreeMap<Id, BTreeSet<(String, u8)>> = BTreeMap::new();
    if plan.changes.iter().all(|c| matches!((&c.obj, &c.what), (Obj::Timeline(_), What::Value(_)))) {
        return first_of(m, hand, [vec![]]);
    }
    for c in plan.changes.iter().filter(|c| c.what != What::Moved) {
        let (Obj::Clip(i), What::Value(id)) = (&c.obj, &c.what) else { return None };
        by.entry(*i).or_default().insert((id.clone(), c.table as u8));
    }
    // (the sound of a picture goes with it)
    let p = m.before.active()?.clone();
    let of = |i: &Id| p.find(*i).map(|f| (f.0.kind, f.2.link));
    let pictures: BTreeSet<Id> = by.keys().filter_map(of).filter(|x| x.0 == TrackKind::Video && x.1 != 0).map(|x| x.1).collect();
    let together: Vec<Id> = by.keys().filter(|i| of(i).is_some_and(|x| x.0 == TrackKind::Audio && pictures.contains(&x.1))).copied().collect();
    let speed = by.values().all(|v| v.iter().all(|x| matches!(x.0.as_str(), "speed" | "reverse" | "freeze" | "fade_in" | "fade_out")));
    if speed && by.len() > together.len() + 1 {
        together.iter().for_each(|i| drop(by.remove(i)))
    }
    let first = by.values().next()?;
    if by.len() < 2 || by.len() > CLICKS || by.values().any(|v| v != first) {
        // (one clip: each where its control is)
        return if by.len() == 1 && first.len() <= MORE { first_of(m, hand, [vec![]]) } else { None };
    }
    let lead = *by.keys().next()?;
    let mut way = vec![Go::Choose(by.keys().map(|i| Obj::Clip(*i)).collect())];
    way.extend(plan.changes.iter().filter(|c| c.obj == Obj::Clip(lead) && c.what != What::Moved).map(|c| Go::Set(c.clone())));
    first_of(m, hand, [way])
}
/// So many that got something else each are taught one after the other.
const OTHERS: usize = 6;
/// One after the other: the first is taught, and the others are told where they got the same; where they got something else, each is taught.
fn one_by_one(m: &mut Maker, step: &Step, _: &Plan, hand: Hand) -> Option<()> {
    if m.part || m.before.active().is_none_or(|q| q.album) || m.before.active_sequence != m.after.active_sequence {
        return None;
    }
    if let Some(l) = unlike(m.before, m.after) {
        if l.is_empty() {
            return None;
        }
        let after = m.after;
        let mut from = m.before.clone();
        for (k, to) in l.iter().enumerate() {
            let to = if k + 1 == l.len() { after } else { to };
            let sub = Step { states: Ok((from.clone(), to.clone())), ..step.clone() };
            let plan = Plan::of(&sub);
            let mut x = Maker { out: std::mem::take(&mut m.out), now: m.now.clone(), step: m.step, before: &from, after: to, part: true };
            let ok = lesson::recipe(&mut x, &sub, &plan, hand).is_some() && x.out.last().is_some_and(|l| !l.told && l.act != Act::Whole);
            (m.out, m.now) = (x.out, x.now);
            if !ok {
                return None;
            }
            if let Some(s) = m.out.last_mut().and_then(|l| l.states.as_mut()) {
                s.1 = to.clone()
            }
            from = to.clone()
        }
        return Some(());
    }
    let (first, n) = begins_with(m.before, m.after)?;
    let sub = Step { states: Ok((m.before.clone(), first.clone())), ..step.clone() };
    let plan = Plan::of(&sub);
    begun(m, &first, n - 1, |m| lesson::recipe(m, &sub, &plan, hand))
}
/// Clips that got something, each something else: the states in between, one after the other; none where there are more than somebody does. None: they all got the same.
fn unlike(before: &ProjectRef, after: &ProjectRef) -> Option<Vec<ProjectRef>> {
    let (own, l) = own_clips(before, after)?;
    let q = after.active()?;
    // what a clip got, without whose it is
    let got = |i: Id| -> Vec<String> {
        let of = |c: &&Change| matches!(c.obj, Obj::Clip(x) | Obj::Transition(x, _) | Obj::Node(x, _) | Obj::Window(x, ..) | Obj::Fx(x, _) if x == i);
        let k = q.clip(i);
        let what = |c: &Change| {
            let v = changes::value(after, c, k.map_or(Time::ZERO, |k| k.start));
            let side = if let Obj::Transition(_, e) = c.obj { format!("{e:?}") } else { String::new() };
            format!("{:?} {:?} {:?} {side} {v:?}", c.obj.kind(), c.table as u8, c.what)
        };
        l.iter().filter(of).map(what).collect()
    };
    let first = got(*own.first()?);
    if own.len() < 2 || own.iter().all(|i| got(*i) == first) {
        return None;
    }
    if own.len() > OTHERS {
        return Some(vec![]);
    }
    let sid = before.active()?.id;
    let mut out = vec![];
    let mut x = (**before).clone();
    for i in own {
        *x.clip_mut(sid, i).ok()? = (**q.clip(i)?).clone();
        x.next_id = after.next_id;
        out.push(Arc::new(x.clone()))
    }
    Some(out)
}
/// The clips that are where they were and got something, pictures first; and what.
fn own_clips(before: &ProjectRef, after: &ProjectRef) -> Option<(Vec<Id>, Vec<Change>)> {
    let l = changes::between(before, after);
    let q = after.active()?;
    let mut own: Vec<Id> = vec![];
    for c in &l {
        let i = match (&c.obj, &c.what) {
            (_, What::Moved | What::Removed) => return None,
            (Obj::Clip(_), What::Added) => return None,
            (Obj::Clip(i) | Obj::Transition(i, _) | Obj::Node(i, _) | Obj::Window(i, ..) | Obj::Fx(i, _), _) if *i != 0 => *i,
            _ => return None,
        };
        if !own.contains(&i) {
            own.push(i)
        }
    }
    own.sort_by_key(|i| (q.find(*i).is_some_and(|f| f.0.kind != TrackKind::Video), q.clip(*i).map(|c| c.start)));
    Some((own, l))
}
/// The state in which only the first of several like things was done, and how many there are: things that were added, or clips that got something, each by itself.
fn begins_with(before: &ProjectRef, after: &ProjectRef) -> Option<(ProjectRef, usize)> {
    let l = changes::between(before, after);
    let (p, q) = (before.active()?, after.active()?);
    let new = came(p, q);
    let sid = p.id;
    if !new.is_empty() {
        // (what else there is moved or went: they are not alone)
        if new.len() < 2 || l.iter().any(|c| !matches!((&c.obj, &c.what), (Obj::Clip(_), What::Added) | (Obj::Track(_), What::Added))) {
            return None;
        }
        let kinds: BTreeSet<_> = new.iter().map(|g| (g[0].0 as u8, g[0].1.kind as u8)).collect();
        if kinds.len() > 1 {
            return None;
        }
        let drop: BTreeSet<Id> = new[1..].iter().flatten().map(|x| x.1.id).collect();
        let mut x = (**after).clone();
        let s = x.seq_mut(sid).ok()?;
        for t in s.video.iter_mut().chain(&mut s.audio).chain(&mut s.subs) {
            if t.clips.iter().any(|c| drop.contains(&c.id)) {
                Arc::make_mut(t).clips = t.clips.iter().filter(|c| !drop.contains(&c.id)).cloned().collect()
            }
        }
        return Some((Arc::new(x), new.len()));
    }
    // clips that are where they were, with something new
    let (own, _) = own_clips(before, after)?;
    if own.len() < 2 {
        return None;
    }
    let lead = own[0];
    let mut x = (**before).clone();
    let c = q.clip(lead)?.clone();
    *x.clip_mut(sid, lead).ok()? = (*c).clone();
    x.next_id = after.next_id;
    Some((Arc::new(x), own.len()))
}
