//! Structural invariants (`validate`) and repair of loaded files (`repair`), which keeps everything it can.
use crate::edit::{Src, after_cut, before_cut, max_inputs, nests, settle_sequence, standard_rate, timeline_rate, topo_order, trim_head};
use crate::comp::{Comp, timelines_of};
use crate::model::*;
use pn_base::*;
use crate::ids::{HashMap, HashSet};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Larger ids are damage: they would leave no room for new ones.
pub(crate) const MAX_ID: Id = 1 << 53;
/// Larger times are damage (about 100 years); sums of a few of them still fit.
pub(crate) const MAX_T: Time = Time(i64::MAX / 4);
const KINDS: [TrackKind; 3] = [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle];

/// What is wrong with a grade graph; `next` = first unused id.
fn grade_errors(g: &Grade, next: Id, out: &mut Vec<String>, at: &dyn Fn() -> String) {
    // the usual grade: one corrector from source to output
    if let [n] = &g.nodes[..] {
        if n.id != 0 && n.id < next && n.windows.is_empty() && n.inputs == [0] && n.key_in == 0 && (g.output == n.id || g.output == 0) {
            return;
        }
    }
    let mut ids = HashSet::with_capacity_and_hasher(g.nodes.len(), Default::default());
    for n in &g.nodes {
        if n.id == 0 || n.id >= next || !ids.insert(n.id) {
            out.push(format!("{}: bad node id {}", at(), n.id));
        }
        if n.inputs.len() > max_inputs(n.kind) {
            out.push(format!("{}: node {} has too many inputs", at(), n.id));
        }
        let mut windows = HashSet::with_capacity_and_hasher(n.windows.len(), Default::default());
        for w in &n.windows {
            if w.id == 0 || w.id >= next || !windows.insert(w.id) {
                out.push(format!("{}: bad window id {}", at(), w.id));
            }
        }
    }
    let known = |id: &Id| *id == 0 || ids.contains(id);
    if !known(&g.output) || !g.nodes.iter().all(|n| n.inputs.iter().all(known) && known(&n.key_in)) {
        out.push(format!("{}: connection to a missing node", at()));
    } else if topo_order(g).is_none() {
        out.push(format!("{}: the node graph has a cycle", at()));
    }
    out.extend(crate::edit::compound::errors(g).into_iter().map(|e| format!("{}: {e}", at())));
}
/// Highest angle of a multicam clip: they are counted among the tracks of its kind.
fn last_angle(p: &Project, k: TrackKind, c: &Clip) -> u32 {
    p.seq(c.sequence).map_or(u32::MAX, |s| s.list(k).len().saturating_sub(1) as u32)
}
/// What is wrong with one clip on a track of kind k.
pub(crate) fn clip_errors(p: &Project, s: &Sequence, k: TrackKind, c: &Clip) -> Vec<String> {
    let mut out = vec![];
    let mut bad = |cond: bool, what: &str| {
        if cond {
            out.push(format!("clip {} '{}': {what}", c.id, c.name));
        }
    };
    bad(c.id == 0 || c.id >= p.next_id, "bad id");
    bad(c.dur.0 <= 0, "no duration");
    bad(c.start.0 < 0, "starts before 0");
    bad(c.start > MAX_T || c.dur > MAX_T || c.src_in > MAX_T || c.key_origin.abs() > MAX_T, "time out of range");
    bad(!came_from(&c.keys_from), "its keyframes come from an impossible length");
    let frame = s.rate.frame_dur().0.max(1);
    bad(k != TrackKind::Audio && (c.start.0 % frame != 0 || c.dur.0 % frame != 0), "not on the frame grid");
    bad(!(c.speed.is_finite() && c.speed > 0.0), "bad speed");
    bad(c.src_in.0 < 0, "negative source in");
    bad(c.remap.windows(2).any(|w| w[0].t >= w[1].t), "unsorted speed ramp");
    bad(c.remap.iter().any(|p| p.t.abs() > MAX_T || p.src.abs() > MAX_T), "speed ramp out of range");
    bad(c.remap.iter().any(|p| !p.ease_sound()), "bad curve of a speed ramp");
    bad(c.fade_in.0 < 0 || c.fade_out.0 < 0 || c.fade_in > c.dur || c.fade_out > c.dur - c.fade_in, "fades longer than the clip");
    let parts = [(c.fade_in, c.fade_in_part), (c.fade_out, c.fade_out_part)];
    bad([c.life.before, c.life.after].iter().any(|t| t.0 < 0 || *t > MAX_T), "bad part of its life");
    bad(parts.iter().any(|(t, x)| x.before.0 < 0 || x.after.0 < 0 || x.before > MAX_T || x.after > MAX_T || t.0 == 0 && *x != Beyond::default()), "bad part of a fade");
    bad(c.kind == ClipKind::Media && !p.media.contains_key(&c.media), "missing media");
    bad(c.is_nested() && !p.sequences.contains_key(&c.sequence), "missing timeline");
    bad(c.kind == ClipKind::Comp && !p.comps.contains_key(&c.comp), "missing composition");
    bad(c.fx.iter().any(|e| e.composed() && !p.comps.contains_key(&e.comp)), "an effect with a missing composition");
    bad(c.transition_comps().any(|i| !p.comps.contains_key(&i)), "a transition with a missing composition");
    for m in c.fx.iter().flat_map(|e| &e.masks) {
        bad(m.id == 0 || m.id >= p.next_id, "bad outline id");
        bad(m.error().is_some(), "an outline of an effect cannot be drawn");
    }
    bad(c.kind == ClipKind::Multicam && c.angle > last_angle(p, k, c), "missing angle");
    bad(!c.takes.is_empty() && c.take as usize >= c.takes.len(), "missing take");
    bad(c.link >= p.next_id, "bad link id");
    bad(c.group != 0 && !p.groups.iter().any(|g| g.id == c.group), "missing grade group");
    let mut effects = HashSet::with_capacity_and_hasher(c.fx.len() + c.afx.len(), Default::default());
    for e in c.fx.iter().chain(&c.afx) {
        bad(e.id == 0 || e.id >= p.next_id || !effects.insert(e.id), "bad effect id");
    }
    for t in c.head.iter().chain(&c.tail) {
        bad(t.dur.0 <= 0 || !t.align.is_finite() || !(0.0..=1.0).contains(&t.align), "bad transition");
    }
    bad(crate::rich::problem(&c.runs).is_some(), "bad runs of characters");
    bad(c.markers.iter().any(|m| m.dur.0 < 0 || m.t.abs() > MAX_T || m.dur > MAX_T), "bad marker time");
    bad(c.markers.iter().any(|m| m.chapter.is_some()), "a chapter on a clip");
    bad(!c.markers.iter().all(crate::drawn::shapes_sound), "bad shapes of a marker");
    for g in c.grade.iter().chain(&c.versions) {
        grade_errors(g, p.next_id, &mut out, &|| format!("clip {} '{}'", c.id, c.name));
    }
    out
}
/// Timelines that contain themselves.
fn nesting_cycles(p: &Project) -> Vec<Id> {
    let inner = |s: &Sequence| -> HashSet<Id> { s.tracks().flat_map(|t| &t.clips).flat_map(|c| timelines_of(p, c)).collect() };
    // (of timelines that are not read, what their text says: none is read for it)
    // (each asked once whether it is read)
    let parts = p.sequences.parted();
    let unread = parts.unread_lights().map(|(id, l)| (*id, l.clips.iter().flat_map(|u| crate::comp::timelines_of_use(p, u)).collect::<HashSet<Id>>()));
    let nested: BTreeMap<Id, HashSet<Id>> = parts.read.iter().map(|(id, s)| (**id, inner(s))).chain(unread).collect();
    // what nothing nests lies in no circle, nor what only that nests: usually that is everything
    let mut users: HashMap<Id, usize> = HashMap::default();
    nested.values().flatten().for_each(|x| *users.entry(*x).or_default() += 1);
    let mut free: Vec<Id> = nested.keys().copied().filter(|id| !users.contains_key(id)).collect();
    let mut nested = nested;
    while let Some(id) = free.pop() {
        for x in nested.remove(&id).into_iter().flatten() {
            let n = users.entry(x).or_default();
            *n = n.saturating_sub(1);
            if *n == 0 {
                free.push(x);
            }
        }
    }
    let reach = |from: Id| {
        let (mut seen, mut todo) = (HashSet::default(), vec![from]);
        while let Some(id) = todo.pop() {
            todo.extend(nested.get(&id).into_iter().flatten().copied().filter(|n| seen.insert(*n)));
        }
        seen
    };
    nested.keys().copied().filter(|id| !nested[id].is_empty() && reach(*id).contains(id)).collect()
}

/// What is wrong with the transcripts of a media item.
pub(crate) fn transcript_errors(m: &MediaItem) -> Vec<String> {
    let mut seen = HashSet::default();
    let errors = m.transcripts.iter().filter_map(|t| {
        let first = seen.insert((t.stream, t.language.as_str()));
        t.errors().or((!first).then_some("two in the same language"))
    });
    errors.map(|e| format!("transcript of media {}: {e}", m.id)).collect()
}
/// And with what was measured of its sound and seen in its pictures.
fn known_errors(m: &MediaItem) -> Vec<String> {
    let more = crate::heard::wrong(m).into_iter().chain(crate::seen::wrong(m)).map(|e| format!("media {}: {e}", m.id));
    transcript_errors(m).into_iter().chain(more).collect()
}
pub(crate) fn mend_transcripts(m: &mut MediaItem) {
    m.transcripts.iter_mut().for_each(|t| Arc::make_mut(t).repair());
    let mut seen: HashSet<(u32, String)> = HashSet::default();
    m.transcripts.retain(|t| seen.insert((t.stream, t.language.clone())));
}
/// What is wrong with the notes that a project keeps.
pub(crate) fn score_errors(p: &Project) -> Vec<String> {
    p.scores.iter().filter(|s| s.errors()).map(|s| format!("score {}: notes that cannot be", s.id)).collect()
}
pub(crate) fn mend_comments(s: &mut Sequence) {
    for c in &mut s.comments {
        (c.t, c.dur) = (c.t.clamp(Time::ZERO, MAX_T), c.dur.clamp(Time::ZERO, MAX_T));
        c.shapes.retain(|x| x.problem().is_none());
    }
}
pub(crate) fn comments_sound(s: &Sequence) -> bool {
    s.comments.iter().all(|c| c.t.0 >= 0 && c.dur.0 >= 0 && c.t <= MAX_T && c.dur <= MAX_T && c.shapes.iter().all(|x| x.problem().is_none()))
}
pub(crate) fn limit_sound(m: &MediaItem) -> bool {
    m.limit.is_none_or(|[a, b]| a.0 >= 0 && a < b)
}
/// What a take says of its source is possible.
pub(crate) fn take_sound(t: &Take) -> bool {
    let within = |x: Time| x.abs() <= MAX_T;
    within(t.src_in)
        && t.src_in.0 >= 0
        && within(t.key_origin)
        && within(t.dur)
        && t.dur.0 >= 0
        && (0.01..=100.0).contains(&t.speed)
        && t.remap.iter().all(|p| within(p.t) && within(p.src) && p.src.0 >= 0 && p.ease_sound())
        && t.remap.windows(2).all(|w| w[0].t < w[1].t)
}
pub(crate) fn mend_take(t: &mut Take) {
    let within = |x: Time| if x.abs() > MAX_T { Time::ZERO } else { x };
    (t.src_in, t.key_origin, t.dur) = (within(t.src_in).max(Time::ZERO), within(t.key_origin), within(t.dur).max(Time::ZERO));
    t.speed = if t.speed.is_finite() && t.speed > 0.0 { t.speed.clamp(0.01, 100.0) } else { 1.0 };
    t.remap.retain(|p| p.t.abs() <= MAX_T && (0..=MAX_T.0).contains(&p.src.0));
    t.remap.iter_mut().filter(|p| !p.ease_sound()).for_each(|p| p.ease = crate::EASE_DEFAULT);
    t.remap.sort_by_key(|p| p.t);
    t.remap.dedup_by_key(|p| p.t);
}
/// Bins from which no way leads to the root.
fn mend_shapes(m: &mut Marker) {
    m.shapes.retain(|x| x.problem().is_none());
    m.shapes.truncate(crate::drawn::MAX_SHAPES);
}
fn rootless(bins: &[Bin]) -> Vec<Id> {
    let parent: HashMap<Id, Id> = bins.iter().map(|b| (b.id, b.parent)).collect();
    // what is known of a bin: whether it leads to the root
    let mut known: HashMap<Id, bool> = [(0, true)].into_iter().collect();
    for b in bins {
        let (mut way, mut at) = (vec![], b.id);
        let mut on_it = HashSet::default();
        let leads = loop {
            if let Some(k) = known.get(&at) {
                break *k;
            }
            match parent.get(&at) {
                Some(up) if on_it.insert(at) => {
                    way.push(at);
                    at = *up;
                }
                _ => break false,
            }
        };
        way.into_iter().for_each(|x| _ = known.insert(x, leads));
    }
    bins.iter().map(|b| b.id).filter(|id| !known[id]).collect()
}
/// Every violated invariant, in words; empty = the project is sound.
pub fn validate(p: &Project) -> Vec<String> {
    checked(p).0
}
/// The same, with every id that it found, in their order.
fn checked(p: &Project) -> (Vec<String>, Vec<(Id, &'static str)>) {
    let mut out = vec![];
    let mut ids: Vec<(Id, &'static str)> = Vec::with_capacity(1024);
    let bins: HashMap<Id, Id> = p.bins.iter().map(|b| (b.id, b.parent)).collect();
    for (k, m) in &p.media {
        ids.push((m.id, "media"));
        if *k != m.id {
            out.push(format!("media {} is filed under {k}", m.id));
        }
        if m.bin != 0 && !bins.contains_key(&m.bin) {
            out.push(format!("media {} is in a missing bin", m.id));
        }
        out.extend(known_errors(m));
        for g in &m.grades {
            grade_errors(g, p.next_id, &mut out, &|| format!("media {}", m.id));
        }
        if !limit_sound(m) {
            out.push(format!("media {} is limited to an empty range", m.id));
        }
        // (load: `media.eye`)
        if let Some(e) = m.decode.right_eye.filter(|e| !p.media.contains_key(&e.media)) {
            out.push(format!("media {}: its right eye, media {}, is not in the project", m.id, e.media));
        }
    }
    ids.extend(p.bins.iter().map(|b| (b.id, "bin")));
    ids.extend(p.stills.iter().map(|x| (x.id, "still")));
    ids.extend(p.groups.iter().map(|x| (x.id, "grade group")));
    ids.extend(p.groups.iter().flat_map(|x| &x.fx).map(|e| (e.id, "effect")));
    ids.extend(p.queue.iter().map(|x| (x.id, "job")));
    if !crate::drawn::fields_sound(p) {
        out.push("bad fields of media".into());
    }
    out.extend(rootless(&p.bins).into_iter().map(|b| format!("bin {b} has no way to the root")));
    for x in &p.stills {
        grade_errors(&x.grade, p.next_id, &mut out, &|| format!("still {}", x.id));
    }
    for x in &p.groups {
        x.graphs().for_each(|g| grade_errors(g, p.next_id, &mut out, &|| format!("grade group {}", x.id)));
        effect_errors(&x.fx, p.next_id, &mut out, &|| format!("grade group {}", x.id));
    }
    if p.active_sequence != 0 && !p.sequences.contains_key(&p.active_sequence) {
        out.push("the active timeline is missing".into());
    }
    let mut links: HashMap<Id, Id> = HashMap::default();
    for (k, s) in &p.sequences {
        ids.push((s.id, "timeline"));
        ids.extend(s.markers.iter().map(|m| (m.id, "marker")));
        let mut bad = |cond: bool, what: &str| {
            if cond {
                out.push(format!("timeline {} '{}': {what}", s.id, s.name));
            }
        };
        bad(*k != s.id, "filed under another id");
        bad(s.bin != 0 && !bins.contains_key(&s.bin), "in a missing bin");
        bad(!timeline_rate(s.rate) || !crate::load::size_ok(s.width, s.height) || s.sample_rate == 0, "bad format");
        bad(s.markers.iter().any(|m| m.t.0 < 0 || m.dur.0 < 0 || m.t > MAX_T || m.dur > MAX_T || m.chapter.as_ref().is_some_and(|c| c.thumb.abs() > MAX_T)), "bad marker time");
        bad(!s.markers.iter().all(crate::drawn::shapes_sound), "bad shapes of a marker");
        bad(!crate::drawn::guides_sound(s), "bad guides");
        bad(!comments_sound(s), "bad comment");
        if !timeline_rate(s.rate) {
            continue;
        }
        if let Some(g) = &s.grade {
            grade_errors(g, p.next_id, &mut out, &|| format!("timeline {}", s.id));
        }
        out.extend(crate::mixing::errors(s, p.next_id));
        ids.extend(crate::mixing::ids(s).map(|i| (i, "bus or send")));
        effect_errors(&s.fx, p.next_id, &mut out, &|| format!("timeline {}", s.id));
        ids.extend(s.picture_fx().map(|e| (e.id, "effect")));
        let fd = s.rate.frame_dur();
        for kind in KINDS {
            for t in s.list(kind) {
                ids.push((t.id, "track"));
                if t.kind != kind {
                    out.push(format!("track {} is in the wrong list", t.id));
                }
                effect_errors(&t.fx, p.next_id, &mut out, &|| format!("track {}", t.id));
                for (i, c) in t.clips.iter().enumerate() {
                    ids.push((c.id, "clip"));
                    ids.extend(c.markers.iter().map(|m| (m.id, "marker")));
                    out.extend(clip_errors(p, s, kind, c));
                    if c.link != 0 && *links.entry(c.link).or_insert(s.id) != s.id {
                        out.push(format!("link {} spans two timelines", c.link));
                    }
                    // (what a cut divided is one for them)
                    let sum = |a: usize, b: usize| t.clips[a..=b].iter().fold(Time::ZERO, |x, c| x + c.dur);
                    let behind = || sum(i, crate::through::last_part(t, i)) + fd;
                    if c.head.as_ref().is_some_and(|h| after_cut(h) > c.dur + fd && after_cut(h) > behind())
                        || c.tail.as_ref().is_some_and(|x| x.dur > c.dur + fd && x.dur > sum(crate::through::first_part(t, i), i) + fd)
                    {
                        out.push(format!("clip {} '{}': transition longer than the clip", c.id, c.name));
                    }
                    let Some(l) = i.checked_sub(1).map(|i| &t.clips[i]) else { continue };
                    if l.end() > c.start {
                        out.push(format!("clips {} and {} overlap or are unsorted on {}", l.id, c.id, s.track_label(t.id)));
                    }
                    if l.end() == c.start && c.head.as_ref().is_some_and(|h| before_cut(h) > l.dur + fd && before_cut(h) > sum(crate::through::first_part(t, i - 1), i - 1) + fd) {
                        out.push(format!("the transition of clip {} is longer than the clip before", c.id));
                    }
                }
            }
        }
    }
    for (k, c) in &p.comps {
        ids.push((c.id, "composition"));
        if *k != c.id {
            out.push(format!("composition {} is filed under {k}", c.id));
        }
        if c.bin != 0 && !bins.contains_key(&c.bin) {
            out.push(format!("composition {} is in a missing bin", c.id));
        }
        out.extend(crate::comp::comp_errors(c, p.next_id));
    }
    ids.extend(p.scores.iter().map(|s| (s.id, "score")));
    ids.extend(p.consents.iter().map(|c| (c.id, "record of consent")));
    out.extend(score_errors(p));
    out.extend(crate::links::circles(p));
    out.extend(nesting_cycles(p).into_iter().map(|id| format!("timeline {id} contains itself")));
    out.extend(
        ids.iter()
            .filter(|(id, _)| *id == 0 || *id >= p.next_id)
            .map(|(id, what)| format!("{what} id {id} is not below next_id {}", p.next_id)),
    );
    ids.sort_unstable();
    out.extend(ids.windows(2).filter(|w| w[0].0 == w[1].0).map(|w| format!("id {} is used by a {} and a {}", w[0].0, w[0].1, w[1].1)));
    (out, ids)
}

/// `validate(after)` for an edit of `before`, which must be sound itself: the cost of what the edit changed, not of the project.
pub fn validate_edit(before: &Project, after: &Project) -> Vec<String> {
    let out = if surely_sound(before, after) { vec![] } else { apart(before, after).unwrap_or_else(|| validate(after)) };
    // (of copies whose timelines are read apart: `timelines`)
    #[cfg(debug_assertions)]
    {
        let all = |p: &Project| Project { sequences: p.sequences.detached(), ..p.clone() };
        let (after, before) = (all(after), all(before));
        debug_assert!(out.is_empty() == validate(&after).is_empty() || !validate(&before).is_empty(), "validate_edit missed {:?}", validate(&after));
    }
    out
}
/// `validate(after)` of a project with timelines that are not read (`timelines`), without reading them; None: it cannot be told so. Those that are not
/// read in `after` are those of `before`, as they were, and were sound there: they stay so while nothing that they name by its id is gone, no id that
/// they have is given to anything else, and none of them is in a circle of expressions (those that a way may lead into are read for it, `links::in_ways`; the
/// others are as they were) or of timelines (looked at of their text, as `nesting_cycles` does). The rest is validated as ever.
fn apart(before: &Project, after: &Project) -> Option<Vec<String>> {
    if after.sequences.unread() == 0 || !after.sequences.unread_as_in(&before.sequences) {
        return None;
    }
    // (those that a circle of expressions may go through are read before anything is looked at: what is read by then is looked at whole)
    crate::links::in_ways(after);
    let (out, now) = crate::timelines::opening(|| checked(after));
    let (_, was) = crate::timelines::opening(|| checked(before));
    let (now, was): (HashSet<Id>, HashSet<Id>) = (now.into_iter().map(|x| x.0).collect(), was.into_iter().map(|x| x.0).collect());
    // ids that are gone (with timelines that are gone), and those below `next_id` of before that something has now that nothing had
    let gone = was.iter().filter(|i| !now.contains(i)).chain(before.sequences.all_keys().filter(|k| !after.sequences.contains_key(k)));
    let new = now.iter().filter(|i| **i < before.next_id && !was.contains(i));
    let mut asked = gone.chain(new).copied().peekable();
    if asked.peek().is_some() && after.sequences.unread_name_any(asked) {
        return None;
    }
    Some(out)
}
/// Proves that an edit of a sound project left it sound, looking only at what the two do not share; false = not proven.
///
/// Shared objects keep their own soundness while everything they refer to stays (media, timelines, groups, bins, rate, `next_id`). Ids stay
/// unique when the changed objects use each id once, and only ids that changed objects had before or that are new.
#[doc(hidden)]
pub fn surely_sound(b: &Project, a: &Project) -> bool {
    fn same_ids<T>(x: &[T], y: &[T], id: impl Fn(&T) -> Id) -> bool {
        x.len() == y.len() && x.iter().zip(y).all(|(x, y)| id(x) == id(y))
    }
    let kept = a.next_id >= b.next_id
        && a.bins == b.bins
        && same_ids(&a.groups, &b.groups, |g| g.id)
        && same_ids(&a.stills, &b.stills, |s| s.id)
        && same_ids(&a.queue, &b.queue, |j| j.id)
        && same_ids(&a.consents, &b.consents, |c| c.id)
        // (media that are added, as an import adds them, are looked at below)
        && (a.media.same(&b.media) || a.media.keys().eq(b.media.keys()) || a.media.len() > b.media.len() && b.media.keys().all(|k| a.media.contains_key(k)))
        && a.sequences.keys().eq(b.sequences.keys())
        && a.comps.len() == b.comps.len()
        && a.comps.iter().zip(&b.comps).all(|(x, y)| x.0 == y.0 && Arc::ptr_eq(x.1, y.1))
        && (a.active_sequence == 0 || a.sequences.contains_key(&a.active_sequence));
    if !kept {
        return false;
    }
    let in_bin = |bin: Id| bin == 0 || a.bins.iter().any(|b| b.id == bin);
    let sound = |m: &MediaItem, o: &MediaItem| limit_sound(m) && (m.transcripts == o.transcripts || transcript_errors(m).is_empty()) && (m.measured == o.measured || crate::heard::wrong(m).is_none()) && (m.seen == o.seen || crate::seen::wrong(m).is_none());
    let media = !a.media.same(&b.media);
    let pairs = || a.media.iter().filter(|_| media).filter_map(|(k, m)| Some((k, m, b.media.get(k)?)));
    if pairs().any(|(k, m, o)| !Arc::ptr_eq(m, o) && (m.id != *k || !in_bin(m.bin) || !sound(m, o))) {
        return false;
    }
    // what was added is sound by itself, and its other eye is there; its id is new (below)
    let added: Vec<(&Id, &Arc<MediaItem>)> = a.media.iter().filter(|(k, _)| media && !b.media.contains_key(k)).collect();
    let alone = |m: &MediaItem| limit_sound(m) && known_errors(m).is_empty() && m.decode.right_eye.is_none_or(|e| a.media.contains_key(&e.media));
    if added.iter().any(|(k, m)| m.id != **k || !in_bin(m.bin) || !alone(m)) {
        return false;
    }
    let mut errors = vec![];
    let nowhere = || String::new();
    let mut grade = |g: Option<&Arc<Grade>>, o: Option<&Arc<Grade>>| {
        if let Some(g) = g.filter(|g| !o.is_some_and(|o| Arc::ptr_eq(g, o))) {
            grade_errors(g, a.next_id, &mut errors, &nowhere);
        }
    };
    for (x, o) in a.stills.iter().zip(&b.stills) {
        grade(Some(&x.grade), Some(&o.grade));
    }
    for (_, m, o) in pairs().filter(|(_, m, o)| !Arc::ptr_eq(m, o)) {
        for (i, g) in m.grades.iter().enumerate() {
            grade(Some(g), o.grades.get(i));
        }
    }
    for (_, m) in &added {
        m.grades.iter().for_each(|g| grade(Some(g), None));
    }
    for (x, o) in a.groups.iter().zip(&b.groups) {
        if x.fx != o.fx {
            return false;
        }
        grade(x.pre.as_ref(), o.pre.as_ref());
        grade(x.post.as_ref(), o.post.as_ref());
        for (i, v) in x.versions.iter().enumerate() {
            let was = o.versions.get(i);
            grade(v.pre.as_ref(), was.and_then(|w| w.pre.as_ref()));
            grade(v.post.as_ref(), was.and_then(|w| w.post.as_ref()));
        }
    }
    // ids of the changed objects, before and after; links of the changed clips
    let (mut old, mut new): (Vec<Id>, Vec<Id>) = (vec![], added.iter().map(|x| x.1.id).collect());
    let (mut old_links, mut new_links) = (vec![], vec![]);
    let mut nested = false;
    for ((k, s), o) in a.sequences.differ(&b.sequences).filter(|((_, s), o)| !Arc::ptr_eq(s, o)) {
        let thumb = |m: &Marker| m.chapter.as_ref().is_none_or(|c| c.thumb.abs() <= MAX_T);
        let marks = s.markers.iter().all(|m| m.t.0 >= 0 && m.dur.0 >= 0 && m.t <= MAX_T && m.dur <= MAX_T && thumb(m) && crate::drawn::shapes_sound(m)) && comments_sound(s) && crate::drawn::guides_sound(s);
        // clips elsewhere name its tracks
        if [TrackKind::Video, TrackKind::Audio].into_iter().any(|k| s.list(k).len() < o.list(k).len()) {
            return false;
        }
        if s.id != *k || s.rate != o.rate || !crate::load::size_ok(s.width, s.height) || s.sample_rate == 0 || !in_bin(s.bin) || !marks {
            return false;
        }
        if s.fx != o.fx || !crate::mixing::errors(s, a.next_id).is_empty() {
            return false;
        }
        new.extend(crate::mixing::ids(s));
        old.extend(crate::mixing::ids(o));
        grade(s.grade.as_ref(), o.grade.as_ref());
        new.extend(s.markers.iter().map(|m| m.id).chain(s.tracks().map(|t| t.id)));
        old.extend(o.markers.iter().map(|m| m.id).chain(o.tracks().map(|t| t.id)));
        let fd = s.rate.frame_dur();
        let ids = |v: &mut Vec<Id>, c: &Clip| v.extend([c.id].into_iter().chain(c.markers.iter().map(|m| m.id)));
        for kind in KINDS {
            for was in o.list(kind).iter().filter(|w| !s.list(kind).iter().any(|t| t.id == w.id)) {
                for c in &was.clips {
                    ids(&mut old, c);
                    old_links.push((c.link, *k));
                }
            }
            for t in s.list(kind) {
                let was = o.list(kind).iter().find(|w| w.id == t.id);
                if was.is_some_and(|w| Arc::ptr_eq(w, t)) {
                    continue;
                }
                if t.kind != kind || was.map_or(!t.fx.is_empty(), |w| w.fx != t.fx) {
                    return false;
                }
                // both lists are in time order: a merge finds the shared clips without a table
                let mut rest = was.map_or([].as_slice(), |w| &w.clips);
                let mut gone = |c: &Clip| {
                    ids(&mut old, c);
                    old_links.push((c.link, *k));
                };
                let mut left: Option<&ClipRef> = None;
                for c in &t.clips {
                    let shared = rest.iter().take(8).position(|x| Arc::ptr_eq(x, c));
                    if let Some(n) = shared {
                        rest[..n].iter().for_each(|x| gone(x));
                        rest = &rest[n + 1..];
                    } else {
                        if let Some((x, tail)) = rest.split_first().filter(|(x, _)| x.id == c.id) {
                            gone(x);
                            rest = tail;
                        }
                        if !clip_errors(a, s, kind, c).is_empty() {
                            return false;
                        }
                        ids(&mut new, c);
                        new_links.push((c.link, *k));
                        nested |= c.is_nested() || !timelines_of(a, c).is_empty();
                        // a new link, or one that is followed further: the whole graph of references is looked at
                        if crate::links::linked(c) || c.kind == ClipKind::Comp || c.fx.iter().any(|f| f.comp != 0) || c.transition_comps().next().is_some() {
                            return false;
                        }
                    }
                    // (longer than the clip: what it goes on with decides, and that may be what the edit changed)
                    if c.head.as_ref().is_some_and(|h| after_cut(h) > c.dur + fd) || c.tail.as_ref().is_some_and(|x| x.dur > c.dur + fd) {
                        return false;
                    }
                    if let Some(l) = left {
                        let end = l.end();
                        if end > c.start || end == c.start && c.head.as_ref().is_some_and(|h| before_cut(h) > l.dur + fd) {
                            return false;
                        }
                    }
                    left = Some(c);
                }
                rest.iter().for_each(|x| gone(x));
            }
        }
    }
    if !errors.is_empty() || nested && !nesting_cycles(a).is_empty() {
        return false;
    }
    old.sort_unstable();
    new.sort_unstable();
    // (a draft that gives its numbers from a lane, after an undo and in a film that several share, has the end of the lane for its next one: what the lane has not
    // given is new all the same)
    let lane = b.lane.next.max(b.lane.below)..b.lane.end;
    let fresh = |id: Id| id >= b.next_id || lane.contains(&id);
    if new.windows(2).any(|w| w[0] == w[1]) || !new.iter().all(|id| *id != 0 && *id < a.next_id && (fresh(*id) || old.binary_search(id).is_ok())) {
        return false;
    }
    // a link belongs to one timeline
    if a.sequences.len() > 1 {
        new_links.retain(|l| l.0 != 0);
        new_links.sort_unstable();
        old_links.sort_unstable();
        return new_links.windows(2).all(|w| w[0].0 != w[1].0 || w[0].1 == w[1].1)
            && new_links.iter().all(|l| fresh(l.0) || old_links.binary_search(l).is_ok());
    }
    true
}

// ------------------------------------------------------------------ repair
/// Hands out ids: keeps the first use of a sane id, replaces the rest.
struct Ids {
    used: HashSet<Id>,
    next: Id,
}
impl Ids {
    fn fresh(&mut self) -> Id {
        self.next += 1;
        self.next - 1
    }
    fn claim(&mut self, id: &mut Id) {
        if *id == 0 || *id >= MAX_ID || !self.used.insert(*id) {
            *id = self.fresh();
            self.used.insert(*id);
        }
    }
}
pub(crate) fn highest_id(p: &Project) -> Id {
    let grade = |g: &Grade| {
        g.nodes.iter().flat_map(|n| std::iter::once(n.id).chain(n.windows.iter().map(|w| w.id))).filter(|i| *i < MAX_ID).max().unwrap_or(0)
    };
    let mut top = 0;
    let mut see = |id: Id| top = top.max(if id < MAX_ID { id } else { 0 });
    p.media.iter().for_each(|(k, m)| [*k, m.id].into_iter().for_each(&mut see));
    p.bins.iter().for_each(|b| see(b.id));
    p.stills.iter().for_each(|x| [x.id, grade(&x.grade)].into_iter().for_each(&mut see));
    p.groups.iter().for_each(|x| x.graphs().map(|g| grade(g)).chain([x.id]).for_each(&mut see));
    p.groups.iter().flat_map(|x| &x.fx).flat_map(|e| std::iter::once(e.id).chain(e.masks.iter().map(|m| m.id))).for_each(&mut see);
    p.queue.iter().for_each(|x| see(x.id));
    p.scores.iter().for_each(|x| see(x.id));
    p.consents.iter().for_each(|x| see(x.id));
    for (k, c) in &p.comps {
        see(*k);
        c.visit(&mut |n| {
            [n.id, n.media, n.sequence].into_iter().chain(n.shapes.iter().map(|s| s.id)).for_each(&mut see);
        });
    }
    for (k, s) in &p.sequences {
        [*k, s.id]
            .into_iter()
            .chain(s.markers.iter().map(|m| m.id))
            .chain(s.master_fx.iter().map(|e| e.id))
            .chain(s.picture_fx().flat_map(|e| std::iter::once(e.id).chain(e.masks.iter().map(|m| m.id))))
            .chain(crate::mixing::all_ids(s))
            .chain(s.grade.iter().map(|g| grade(g)))
            .for_each(&mut see);
        for t in s.tracks() {
            std::iter::once(t.id).chain(t.afx.iter().map(|e| e.id)).for_each(&mut see);
            for c in &t.clips {
                let own = [c.id, c.link, c.media, c.sequence, c.group];
                own.into_iter()
                    .chain(c.fx.iter().chain(&c.afx).map(|e| e.id))
                    .chain(c.fx.iter().flat_map(|e| &e.masks).map(|m| m.id))
                    .chain([c.comp])
                    .chain(c.fx.iter().map(|e| e.comp))
                    .chain(c.transition_comps())
                    .chain(c.takes.iter().flat_map(|t| [t.media, t.sequence]))
                    .chain(c.markers.iter().map(|m| m.id))
                    .chain(c.grade.iter().chain(&c.versions).map(|g| grade(g)))
                    .for_each(&mut see);
            }
        }
    }
    top
}
/// Effects of a track, a timeline or a grade group: of the picture, without compositions (those are of clips).
fn effect_errors(l: &[Effect], next: Id, out: &mut Vec<String>, who: &dyn Fn() -> String) {
    for e in l {
        if e.id == 0 || e.id >= next {
            out.push(format!("{}: bad effect id", who()))
        }
        if e.composed() {
            out.push(format!("{}: a composition as an effect is of clips only", who()))
        }
        if e.masks.iter().any(|m| m.id == 0 || m.id >= next || m.error().is_some()) {
            out.push(format!("{}: an outline of an effect cannot be drawn", who()))
        }
    }
}
fn repair_effects(l: &mut Vec<Effect>, ids: &mut Ids) {
    l.retain(|e| !e.composed());
    for e in l {
        ids.claim(&mut e.id);
        repair_masks(e, ids)
    }
}
fn repair_masks(e: &mut Effect, ids: &mut Ids) {
    let masks = std::mem::take(&mut e.masks);
    e.masks = masks
        .into_iter()
        .filter_map(|m| Arc::unwrap_or_clone(m).repaired())
        .map(|mut m| {
            if m.id == 0 || m.id >= MAX_ID {
                m.id = ids.fresh();
            }
            Arc::new(m)
        })
        .collect();
}
fn repair_grade(g: &mut Arc<Grade>, ids: &mut Ids) {
    let mut errors = vec![];
    grade_errors(g, ids.next, &mut errors, &String::new);
    if errors.is_empty() {
        return;
    }
    let g = Arc::make_mut(g);
    let mut seen = HashSet::default();
    for n in &mut g.nodes {
        if n.id == 0 || n.id >= MAX_ID || !seen.insert(n.id) {
            n.id = ids.fresh();
            seen.insert(n.id);
        }
        let mut wins = HashSet::default();
        for w in &mut n.windows {
            if w.id == 0 || w.id >= MAX_ID || !wins.insert(w.id) {
                w.id = ids.fresh();
                wins.insert(w.id);
            }
        }
        n.inputs.truncate(max_inputs(n.kind));
    }
    let fix = |id: &mut Id| {
        if !seen.contains(id) {
            *id = 0
        }
    };
    for n in &mut g.nodes {
        n.inputs.iter_mut().for_each(fix);
        fix(&mut n.key_in);
    }
    fix(&mut g.output);
    crate::edit::compound::mend(g);
    if topo_order(g).is_none() {
        // keep every connection that does not close a cycle
        let wires: Vec<(Vec<Id>, Id)> =
            g.nodes.iter_mut().map(|n| (std::mem::take(&mut n.inputs), std::mem::take(&mut n.key_in))).collect();
        for (i, (inputs, key)) in wires.into_iter().enumerate() {
            for x in inputs {
                g.nodes[i].inputs.push(x);
                if topo_order(g).is_none() {
                    *g.nodes[i].inputs.last_mut().unwrap() = 0;
                }
            }
            g.nodes[i].key_in = key;
            if topo_order(g).is_none() {
                g.nodes[i].key_in = 0;
            }
        }
    }
}
/// Nothing, or a length that a clip can have had, with keyframes in their order.
fn came_from(f: &Option<Arc<KeysFrom>>) -> bool {
    let ok = |t: Time| (1..=MAX_T.0).contains(&t.0);
    let key = |k: &(Time, Time, bool)| k.0.abs() <= MAX_T && k.1.abs() <= MAX_T;
    f.as_ref().is_none_or(|f| f.go != KeysGo::Content && ok(f.base) && ok(f.len) && f.keys.iter().all(key) && f.keys.is_sorted_by(|a, b| a.0 < b.0 && a.1 <= b.1))
}
/// None = nothing usable is left of the clip.
fn repair_clip(mut c: Clip, k: TrackKind, rate: FrameRate, ids: &mut Ids, groups: &HashSet<Id>) -> Option<Clip> {
    ids.claim(&mut c.id);
    if c.dur.0 <= 0 || c.dur > MAX_T || c.start > MAX_T || c.end().0 <= 0 {
        return None;
    }
    let keep = |t: Time| if t.abs() > MAX_T { Time::ZERO } else { t };
    (c.src_in, c.key_origin) = (keep(c.src_in).max(Time::ZERO), keep(c.key_origin));
    if !came_from(&c.keys_from) {
        c.keys_from = None
    }
    if !c.speed.is_finite() || c.speed == 0.0 {
        c.speed = 1.0;
    }
    if c.speed < 0.0 {
        (c.speed, c.reverse) = (-c.speed, !c.reverse);
    }
    if c.start.0 < 0 {
        let d = -c.start;
        trim_head(&mut c, d, &Src::default());
    }
    if k != TrackKind::Audio {
        let end = rate.snap(c.end());
        c.start = rate.snap(c.start);
        c.dur = (end - c.start).max(rate.frame_dur());
    }
    c.remap.retain(|p| p.t.abs() <= MAX_T && p.src.abs() <= MAX_T);
    c.remap.iter_mut().filter(|p| !p.ease_sound()).for_each(|p| p.ease = crate::EASE_DEFAULT);
    c.remap.sort_by_key(|p| p.t);
    c.remap.dedup_by_key(|p| p.t);
    c.fit_fades();
    for t in [&mut c.head, &mut c.tail] {
        if t.as_ref().is_some_and(|t| t.dur.0 <= 0 || t.dur > MAX_T) {
            *t = None;
        }
        if let Some(t) = t {
            t.align = if t.align.is_finite() { t.align.clamp(0.0, 1.0) } else { 0.5 };
        }
    }
    if c.take as usize >= c.takes.len().max(1) {
        c.take = 0;
    }
    c.takes.iter_mut().filter(|t| !take_sound(t)).for_each(mend_take);
    if c.group != 0 && !groups.contains(&c.group) {
        c.group = 0;
    }
    if c.link >= MAX_ID {
        c.link = 0;
    }
    let mut seen = HashSet::default();
    for e in c.fx.iter_mut().chain(&mut c.afx) {
        if e.id == 0 || e.id >= MAX_ID || !seen.insert(e.id) {
            e.id = ids.fresh();
            seen.insert(e.id);
        }
    }
    c.fx.iter_mut().for_each(|e| repair_masks(e, ids));
    c.runs.retain(|r| r.problem().is_none());
    c.runs.truncate(crate::rich::MOST_RUNS);
    c.markers.retain(|m| m.t.abs() <= MAX_T && m.dur.0 >= 0 && m.dur <= MAX_T);
    c.markers.iter_mut().for_each(|m| (m.chapter, _) = (None, ids.claim(&mut m.id)));
    c.markers.iter_mut().filter(|m| !crate::drawn::shapes_sound(m)).for_each(mend_shapes);
    c.grade.iter_mut().chain(&mut c.versions).for_each(|g| repair_grade(g, ids));
    Some(c)
}
/// What is valid but cannot be worked with.
fn usable(p: &mut Project) {
    // pictures are coded in pairs of rows and columns, and something has to be open
    for s in p.sequences.values_mut().filter(|s| s.width % 2 == 1 || s.height % 2 == 1) {
        let s = Arc::make_mut(s);
        (s.width, s.height) = ((s.width & !1).max(16), (s.height & !1).max(16));
        s.pixels = s.pixels.and_then(|p| p.mended(s.width));
    }
    if p.active_sequence == 0 {
        p.active_sequence = p.sequences.keys().next().copied().unwrap_or(0);
    }
    // a clip whose partners are gone; on a locked track nothing changes
    for s in p.sequences.values_mut() {
        let mut n: HashMap<Id, usize> = HashMap::default();
        s.tracks().flat_map(|t| &t.clips).for_each(|c| *n.entry(c.link).or_default() += 1);
        let alone = |c: &Clip| c.link != 0 && n[&c.link] < 2;
        if s.tracks().any(|t| !t.locked && t.clips.iter().any(|c| alone(c))) {
            for t in Arc::make_mut(s).tracks_mut().filter(|t| !t.locked) {
                Arc::make_mut(t).clips.iter_mut().filter(|c| alone(c)).for_each(|c| Arc::make_mut(c).link = 0)
            }
        }
    }
}
/// Makes a loaded project sound. Clips are only dropped when they have no duration; clips that overlap move to new tracks, missing
/// media and timelines become placeholders, impossible connections are cut.
pub fn repair(p: &mut Project) {
    if !p.uuid.is_empty() && !crate::doc::safe_uuid(&p.uuid) {
        p.uuid = crate::doc::new_uuid();
    }
    usable(p);
    if validate(p).is_empty() {
        return;
    }
    let mut ids = Ids { used: HashSet::default(), next: highest_id(p) + 1 };
    ids.next = ids.next.max(if p.next_id < MAX_ID { p.next_id } else { 0 });
    // containers keyed by id: the key wins
    for (k, m) in std::mem::take(&mut p.media) {
        let mut id = k;
        ids.claim(&mut id);
        let mut m = if m.id == id { m } else { Arc::new(MediaItem { id, ..Arc::unwrap_or_clone(m) }) };
        if !transcript_errors(&m).is_empty() {
            mend_transcripts(Arc::make_mut(&mut m));
        }
        if crate::heard::wrong(&m).is_some() {
            crate::heard::mend(Arc::make_mut(&mut m));
        }
        p.media.insert(id, m);
    }
    let keys: Vec<Id> = p.sequences.keys().copied().collect();
    let mut new_key = HashMap::default();
    for k in keys {
        let mut id = k;
        ids.claim(&mut id);
        new_key.insert(k, id);
    }
    p.bins.iter_mut().for_each(|b| ids.claim(&mut b.id));
    p.groups.iter_mut().for_each(|g| ids.claim(&mut g.id));
    p.stills.iter_mut().for_each(|x| ids.claim(&mut x.id));
    p.queue.iter_mut().for_each(|x| ids.claim(&mut x.id));
    for x in &mut p.stills {
        repair_grade(&mut x.grade, &mut ids);
    }
    for x in &mut p.groups {
        x.graphs_mut().for_each(|g| repair_grade(g, &mut ids));
        repair_effects(&mut x.fx, &mut ids);
    }
    let bins: HashSet<Id> = p.bins.iter().map(|b| b.id).collect();
    for (k, c) in std::mem::take(&mut p.comps) {
        let mut c = Arc::unwrap_or_clone(c);
        c.id = k;
        ids.claim(&mut c.id);
        if !bins.contains(&c.bin) {
            c.bin = 0;
        }
        crate::comp::repair_comp(&mut c, &mut || ids.fresh(), MAX_ID);
        // users keep finding it under its old number
        if c.id != k {
            let to = c.id;
            for s in p.sequences.values_mut() {
                for t in Arc::make_mut(s).video.iter_mut().map(Arc::make_mut) {
                    for x in t.clips.iter_mut().map(Arc::make_mut) {
                        if x.comp == k {
                            x.comp = to;
                        }
                        x.fx.iter_mut().filter(|f| f.comp == k).for_each(|f| f.comp = to);
                        x.transition_comps_mut().filter(|i| **i == k).for_each(|i| *i = to);
                    }
                }
            }
        }
        p.comps.insert(c.id, Arc::new(c));
    }
    for m in p.media.values_mut().filter(|m| m.bin != 0 && !bins.contains(&m.bin)) {
        Arc::make_mut(m).bin = 0;
    }
    for m in p.media.values_mut().filter(|m| !limit_sound(m)) {
        Arc::make_mut(m).limit = None;
    }
    for m in p.media.values_mut().filter(|m| !m.grades.is_empty()) {
        Arc::make_mut(m).grades.iter_mut().for_each(|g| repair_grade(g, &mut ids));
    }
    for i in 0..p.bins.len() {
        let (mut up, mut hops) = (p.bins[i].parent, 0);
        while let Some(x) = p.bins.iter().find(|x| x.id == up).filter(|_| hops <= bins.len()) {
            (up, hops) = (x.parent, hops + 1);
        }
        if up != 0 {
            p.bins[i].parent = 0;
        }
    }
    let groups: HashSet<Id> = p.groups.iter().map(|g| g.id).collect();
    let mut links: HashMap<Id, Id> = HashMap::default();
    for (k, s) in std::mem::take(&mut p.sequences) {
        let mut s = Arc::unwrap_or_clone(s);
        s.id = new_key[&k];
        if !timeline_rate(s.rate) {
            s.rate = standard_rate(s.rate);
        }
        s.width = if s.width == 0 { 1920 } else { s.width };
        s.height = if s.height == 0 { 1080 } else { s.height };
        s.sample_rate = if s.sample_rate == 0 { 48000 } else { s.sample_rate };
        if !bins.contains(&s.bin) {
            s.bin = 0;
        }
        s.markers.retain(|m| m.t <= MAX_T && m.dur <= MAX_T);
        s.markers.iter_mut().for_each(|m| {
            ids.claim(&mut m.id);
            (m.t, m.dur) = (m.t.max(Time::ZERO), m.dur.max(Time::ZERO));
            m.chapter.iter_mut().for_each(|c| c.thumb = c.thumb.clamp(-MAX_T, MAX_T));
        });
        s.markers.iter_mut().filter(|m| !crate::drawn::shapes_sound(m)).for_each(mend_shapes);
        crate::drawn::mend_guides(&mut s);
        mend_comments(&mut s);
        if let Some(g) = &mut s.grade {
            repair_grade(g, &mut ids);
        }
        repair_effects(&mut s.fx, &mut ids);
        let mut own: HashMap<Id, Id> = HashMap::default();
        let (me, rate) = (s.id, s.rate);
        for kind in KINDS {
            let mut spill: Vec<Clip> = vec![];
            for t in s.list_mut(kind).iter_mut().map(Arc::make_mut) {
                ids.claim(&mut t.id);
                t.kind = kind;
                repair_effects(&mut t.fx, &mut ids);
                let mut clips: Vec<Clip> = std::mem::take(&mut t.clips)
                    .into_iter()
                    .filter_map(|c| repair_clip(Arc::unwrap_or_clone(c), kind, rate, &mut ids, &groups))
                    .collect();
                clips.sort_by_key(|c| c.start);
                for mut c in clips {
                    if c.link != 0 && *links.entry(c.link).or_insert(me) != me {
                        c.link = *own.entry(c.link).or_insert_with(|| ids.fresh());
                        links.insert(c.link, me);
                    }
                    if t.clips.last().is_some_and(|l| l.end() > c.start) { spill.push(c) } else { t.clips.push(Arc::new(c)) }
                }
            }
            while !spill.is_empty() {
                spill.sort_by_key(|c| c.start);
                let mut t = Track { id: ids.fresh(), kind, name: "Recovered".into(), ..Default::default() };
                for c in std::mem::take(&mut spill) {
                    if t.clips.last().is_some_and(|l| l.end() > c.start) { spill.push(c) } else { t.clips.push(Arc::new(c)) }
                }
                s.list_mut(kind).push(Arc::new(t));
            }
        }
        crate::mixing::repair(&mut s, &mut |id| ids.claim(id));
        p.sequences.insert(s.id, Arc::new(s));
    }
    p.active_sequence = new_key.get(&p.active_sequence).copied().unwrap_or(0);
    if p.active_sequence == 0 {
        p.active_sequence = p.sequences.keys().next().copied().unwrap_or(0);
    }
    missing_comps(p, &mut ids);
    missing_references(p, &mut ids, &new_key);
    cut_comp_cycles(p);
    for (o, id, way) in crate::links::break_circles(p) {
        Arc::make_mut(&mut p.foreign).notes.push(format!("{}.{id}: its link was removed ({way})", o.address()));
    }
    repair_angles(p);
    // (last: what else has the number keeps it, nothing names a record)
    p.consents.iter_mut().for_each(|c| ids.claim(&mut c.id));
    p.next_id = ids.next;
    let all: Vec<Id> = p.sequences.keys().copied().collect();
    all.into_iter().for_each(|id| settle_sequence(p, id));
    // clips that were dropped leave partners behind
    usable(p);
}
/// Placeholders for compositions that clips and effects refer to but the file lacks.
fn missing_comps(p: &mut Project, ids: &mut Ids) {
    let mut lost: HashMap<Id, Id> = HashMap::default();
    let uses = |c: &Clip| [(c.kind == ClipKind::Comp).then_some(c.comp)].into_iter().flatten().chain(c.fx.iter().filter(|f| f.composed()).map(|f| f.comp)).chain(c.transition_comps()).collect::<Vec<_>>();
    let wanted: Vec<(Id, String)> =
        p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).flat_map(|c| uses(c).into_iter().map(|i| (i, c.name.clone()))).collect();
    for (id, name) in wanted {
        if p.comps.contains_key(&id) || lost.contains_key(&id) {
            continue;
        }
        let mut new = id;
        ids.claim(&mut new);
        lost.insert(id, new);
        p.comps.insert(new, Arc::new(Comp { id: new, name: format!("Missing: {name}"), ..Default::default() }));
    }
    if lost.iter().all(|(a, b)| a == b) {
        return;
    }
    for s in p.sequences.values_mut() {
        for t in Arc::make_mut(s).video.iter_mut().map(Arc::make_mut) {
            for c in t.clips.iter_mut().map(Arc::make_mut) {
                let to = |id: &mut Id| {
                    if let Some(n) = lost.get(id) {
                        *id = *n
                    }
                };
                to(&mut c.comp);
                c.fx.iter_mut().for_each(|f| to(&mut f.comp));
                c.transition_comps_mut().for_each(to);
            }
        }
    }
}
/// Compositions that show a timeline in which they are: their loaders lose it.
fn cut_comp_cycles(p: &mut Project) {
    for _ in 0..=p.comps.len() {
        let Some(id) = nesting_cycles(p).first().copied() else { return };
        let mut hit = false;
        for (k, c) in p.comps.clone() {
            if c.sources().1.iter().any(|t| nests(p, *t, id)) && p.comp_users(k).iter().any(|u| nests(p, id, u.0) || u.0 == id) {
                fn cut(c: &mut Comp, p: &Project, id: Id) {
                    for n in &mut c.nodes {
                        if n.kind == "timeline" && nests(p, n.sequence, id) {
                            n.sequence = 0
                        }
                        if let Some(g) = &mut n.inner {
                            cut(Arc::make_mut(g), p, id)
                        }
                    }
                }
                let mut c = Comp::clone(&c);
                cut(&mut c, p, id);
                for n in c.made.iter_mut().flat_map(|m| Arc::make_mut(m)) {
                    if n.kind == "timeline" && nests(p, n.sequence, id) {
                        n.sequence = 0
                    }
                }
                p.comps.insert(k, Arc::new(c));
                hit = true;
            }
        }
        if !hit {
            return;
        }
    }
}
fn repair_angles(p: &mut Project) {
    let mut wrong = vec![];
    for (id, s) in &p.sequences {
        for k in [TrackKind::Video, TrackKind::Audio] {
            let clips = s.list(k).iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Multicam);
            wrong.extend(clips.map(|c| (*id, c.id, c.angle, last_angle(p, k, c))).filter(|x| x.2 > x.3));
        }
    }
    for (seq, clip, _, last) in wrong {
        if let Ok(c) = p.clip_mut(seq, clip) {
            c.angle = last;
        }
    }
}
/// Placeholders for media and timelines that clips refer to but the file lacks; breaks nesting cycles the same way.
fn missing_references(p: &mut Project, ids: &mut Ids, renamed: &HashMap<Id, Id>) {
    let ids_of: Vec<Id> = p.sequences.keys().copied().collect();
    let mut lost: BTreeMap<Id, Id> = BTreeMap::new();
    let mut cut = |p: &mut Project, ids: &mut Ids, seq: Id, stop: &dyn Fn(&Clip) -> bool| {
        let Some(s) = p.sequences.get(&seq).cloned() else { return };
        for t in s.tracks() {
            for c in t.clips.iter().filter(|c| stop(c)) {
                let (mut media, mut sequence) = (c.media, c.sequence);
                if c.kind == ClipKind::Media && !p.media.contains_key(&media) {
                    ids.claim(&mut media);
                    p.media.insert(media, Arc::new(MediaItem { id: media, name: c.name.clone(), offline: true, ..Default::default() }));
                }
                if c.is_nested() {
                    sequence = *lost.entry(sequence).or_insert_with(|| ids.fresh());
                    p.sequences.entry(sequence).or_insert_with(|| {
                        Arc::new(Sequence {
                            id: sequence,
                            name: format!("Missing: {}", c.name),
                            rate: s.rate,
                            width: s.width,
                            height: s.height,
                            ..Default::default()
                        })
                    });
                }
                if let Ok(c) = p.clip_mut(seq, c.id) {
                    (c.media, c.sequence) = (media, sequence);
                }
            }
        }
    };
    for id in &ids_of {
        // follow renamed timelines first
        let moved = |c: &Clip| c.is_nested() && renamed.get(&c.sequence).is_some_and(|n| *n != c.sequence);
        let hits: Vec<(Id, Id)> =
            p.sequences[id].tracks().flat_map(|t| &t.clips).filter(|c| moved(c)).map(|c| (c.id, renamed[&c.sequence])).collect();
        for (clip, to) in hits {
            if let Ok(c) = p.clip_mut(*id, clip) {
                crate::samples::shows_copy(c, to)
            }
        }
        let (media, seqs): (HashSet<Id>, HashSet<Id>) = (p.media.keys().copied().collect(), p.sequences.keys().copied().collect());
        cut(p, ids, *id, &|c| c.kind == ClipKind::Media && !media.contains(&c.media) || c.is_nested() && !seqs.contains(&c.sequence));
    }
    for _ in 0..=ids_of.len() {
        let Some(id) = nesting_cycles(p).first().copied() else { break };
        let loops: HashSet<Id> = p.sequences.keys().copied().filter(|x| nests(p, *x, id)).collect();
        cut(p, ids, id, &|c| c.is_nested() && loops.contains(&c.sequence));
    }
}
