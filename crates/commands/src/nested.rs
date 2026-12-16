//! Who shows a timeline that an edit has changed, and how much of it is black (silent) by that. An edit that leaves nothing of what somebody shows is
//! refused unless that is asked for.
use crate::*;
use pn_model::nested;
use std::collections::HashSet;

/// A clip that shows a changed timeline and has less to show than before.
struct Shown {
    timeline: Id,
    name: String,
    clip: Id,
    of: Id,
    sound: bool,
    /// Frames of the timeline it lies on: with nothing, with nothing before, of all.
    empty: i64,
    was: i64,
    all: i64,
    at: String,
}
impl Shown {
    fn words(&self) -> String {
        let what = if self.sound { "silent" } else { "black" };
        format!("clip:{} in '{}' (timeline:{}) shows timeline:{} and is {what} for {} of its {} frames now", self.clip, self.name, self.timeline, self.of, self.empty, self.all)
    }
}
/// Timelines that show one of `changed` themselves or through others.
fn above(p: &Project, changed: &HashSet<Id>) -> HashSet<Id> {
    let mut all = changed.clone();
    loop {
        // (of timelines that are not read, those that show one of them at a glance)
        let these: Vec<Id> = all.iter().copied().collect();
        let more: Vec<Id> = p
            .sequences
            .showing(&these)
            .filter(|s| !all.contains(&s.id) && s.tracks().flat_map(|t| &t.clips).any(|c| c.is_nested() && all.contains(&c.sequence)))
            .map(|s| s.id)
            .collect();
        if more.is_empty() {
            return all;
        }
        all.extend(more)
    }
}
fn less(before: &Project, after: &Project) -> Vec<Shown> {
    let changed: HashSet<Id> =
        after.sequences.changed(&before.sequences).filter(|s| before.sequences.get(&s.id).is_some_and(|w| !Arc::ptr_eq(w, s))).map(|s| s.id).collect();
    if changed.is_empty() || after.sequences.len() < 2 {
        return vec![];
    }
    let reach = above(after, &changed);
    let these: Vec<Id> = changed.iter().copied().collect();
    if reach.len() == changed.len() && !after.sequences.showing(&these).flat_map(|s| s.tracks()).flat_map(|t| &t.clips).any(|c| c.is_nested() && changed.contains(&c.sequence)) {
        return vec![];
    }
    let mut out = vec![];
    // (those that it reaches only, in their order: what is not read shows none of them)
    for s in after.sequences.all_keys().filter(|k| reach.contains(k)).filter_map(|k| after.sequences.get(k)) {
        let Some(was) = before.seq(s.id) else { continue };
        for (t, c) in s.tracks().flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|(_, c)| c.enabled && c.is_nested() && reach.contains(&c.sequence)) {
            // (what the edit put there is seen where it lies; one that it made shorter, as a compound of a storyline that ends with what it shows, is
            // measured as it was and as it is)
            let Some(o) = was.clip(c.id) else { continue };
            let sound = t.kind == TrackKind::Audio;
            let n = |x: Time| s.rate.to_frame_round(x);
            let frames = |p: &Project, c: &Clip| {
                let v = nested::empty(p, c, sound, s.rate);
                (v.iter().map(|(a, b)| n(*b) - n(*a)).sum::<i64>(), v.first().map(|x| x.0))
            };
            let ((empty, first), (old, _)) = (frames(after, c), frames(before, o));
            let all = n(c.end()) - n(c.start);
            if empty > old && (!sound || empty >= all) {
                let at = first.map_or(String::new(), |t| tc(s, t));
                out.push(Shown { timeline: s.id, name: s.name.to_string(), clip: c.id, of: c.sequence, sound, empty, was: old, all, at })
            }
        }
    }
    out
}
/// Clips that show a timeline whose frame or rate is another one now: (timeline, its name, clip, what it shows, how that is now).
fn reshaped(before: &Project, after: &Project) -> Vec<(Id, String, Id, Id, String)> {
    let mut out = vec![];
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(w) = before.seq(*id).filter(|w| (w.width, w.height, w.rate) != (s.width, s.height, s.rate)) else { continue };
        let now = if (w.width, w.height) != (s.width, s.height) { format!("{}x{} instead of {}x{}", s.width, s.height, w.width, w.height) } else { format!("{} frames per second instead of {}", s.rate, w.rate) };
        // (of timelines that are not read, those that show it at a glance)
        for q in after.sequences.showing(&[*id]) {
            // what was put there by the same edit is seen where it lies
            let shows = q.tracks().flat_map(|t| &t.clips).filter(|c| c.enabled && c.is_nested() && c.sequence == *id && before.seq(q.id).is_some_and(|b| b.clip(c.id).is_some()));
            out.extend(shows.map(|c| (q.id, q.name.to_string(), c.id, *id, now.clone())))
        }
    }
    out
}
/// It was asked for: by the call, or by one of a batch.
pub(crate) fn forced(a: &Args) -> bool {
    a.bool("force") == Some(true) || a.list("ops").iter().any(|o| o["args"]["force"] == true)
}
/// The call that does it all the same.
pub(crate) fn anyway(a: &Args) -> &'static str {
    let own = find(TOOL.get()).is_some_and(|t| t.has("force") && uses::takes(t.name, a.op(), "force"));
    if own { "force=true does it all the same" } else { "batch(ops=[this call], force=true) does it all the same" }
}
/// Multicam clips whose angle is gone with its track: another one is shown. (timeline, clip, the angle that was, the one that is.)
fn angles(before: &Project, after: &Project) -> Vec<(SequenceRef, ClipRef, u32, u32)> {
    let (mut removed, mut of): (HashSet<Id>, Vec<Id>) = Default::default();
    // (of those that both have: one that went is not read for it)
    for ((id, w), s) in before.sequences.differ(&after.sequences) {
        if Arc::ptr_eq(w, s) {
            continue;
        }
        let gone: Vec<Id> = w.tracks().filter(|t| s.track(t.id).is_none()).map(|t| t.id).collect();
        if !gone.is_empty() {
            removed.extend(gone);
            of.push(*id)
        }
    }
    if removed.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    // (of timelines that are not read, those that show one of them at a glance)
    for s in after.sequences.showing(&of) {
        for (t, c) in s.tracks().flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|x| x.1.kind == ClipKind::Multicam) {
            let (Some(was), Some(q)) = (before.seq(s.id).and_then(|w| w.clip(c.id)), before.seq(c.sequence)) else { continue };
            let list = if t.kind == TrackKind::Audio { &q.audio } else { &q.video };
            if was.sequence == c.sequence && list.get(was.angle as usize).is_some_and(|t| removed.contains(&t.id)) {
                out.push((s.clone(), c.clone(), was.angle, c.angle))
            }
        }
    }
    out
}
fn tell_angles(a: &Args, force: bool, info: &mut Value, before: &Project, after: &Project) -> Result<()> {
    let v = angles(before, after);
    let Some((s, c, was, now)) = v.first() else { return Ok(()) };
    let more = if v.len() > 1 { format!(" (and {} more)", v.len() - 1) } else { String::new() };
    let w = format!("clip:{} in '{}' shows angle {} of timeline:{}, whose track would be gone: it would show another picture (angle {}){more}", c.id, s.name, was + 1, c.sequence, now + 1);
    ensure!(force, "{w}. {}; nothing was changed", anyway(a));
    warn(info, Some(w.replace("would be gone", "is gone").replace("it would show", "it shows")));
    info["angles_lost"] = json!(v.iter().take(24).map(|(s, c, was, now)| json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "clip": format!("clip:{}", c.id), "angle": was, "now": now})).collect::<Vec<_>>());
    Ok(())
}
/// Says it in a result, or refuses: not where it was asked for, and not a person who does it by hand (they see what they do, and are told).
pub(crate) fn tell(a: &Args, force: bool, info: &mut Value, before: &Project, after: &Project) -> Result<()> {
    let force = force || pn_model::actor() == "person";
    tell_angles(a, force, info, before, after)?;
    let v = less(before, after);
    let shape = reshaped(before, after);
    if let Some((q, name, c, of, now)) = shape.first() {
        let more = if shape.len() > 1 { format!(" (and {} more, see shown_in)", shape.len() - 1) } else { String::new() };
        warn(info, Some(format!("clip:{c} in '{name}' (timeline:{q}) shows timeline:{of}, which is {now}{more}")));
        info["shown_in"] = json!(shape.iter().take(24).map(|x| json!({"timeline": format!("timeline:{}", x.0), "name": x.1, "clip": format!("clip:{}", x.2), "shows": format!("timeline:{}", x.3), "now": x.4})).collect::<Vec<_>>());
    }
    if v.is_empty() {
        return Ok(());
    }
    if let Some(x) = v.iter().find(|x| x.empty >= x.all && x.was < x.all && !force) {
        let more = if v.len() > 1 { format!(" ({} clips in all)", v.len()) } else { String::new() };
        bail!("this would leave nothing of timeline:{}: {}{more}. {}; nothing was changed", x.of, x.words(), anyway(a))
    }
    let first = &v[0];
    let more = if v.len() > 1 { format!(" (and {} more, see shown_in)", v.len() - 1) } else { String::new() };
    warn(info, Some(format!("{}, from {}{more}", first.words(), first.at)));
    let shaped = info["shown_in"].as_array().cloned().unwrap_or_default();
    info["shown_in"] = json!(v
        .iter()
        .take(24)
        .map(|x| json!({"timeline": format!("timeline:{}", x.timeline), "name": x.name, "clip": format!("clip:{}", x.clip), "shows": format!("timeline:{}", x.of), "sound": x.sound, "empty_f": x.empty, "was_empty_f": x.was, "of_f": x.all, "from": x.at}))
        .chain(shaped)
        .collect::<Vec<_>>());
    Ok(())
}
/// Subtitles that lie inside of timelines which a timeline shows: (timeline, its name, how many). Those of its own are none of them.
pub(crate) fn captions(p: &Project, s: &Sequence) -> Vec<(Id, String, usize)> {
    let (mut out, mut todo, mut seen) = (vec![], vec![s.id], vec![s.id]);
    while let Some(q) = todo.pop().and_then(|i| if i == s.id { Some(s) } else { p.seq(i).map(|q| &**q) }) {
        for c in q.tracks().flat_map(|t| &t.clips).filter(|c| c.enabled && c.is_nested()) {
            if seen.contains(&c.sequence) {
                continue;
            }
            seen.push(c.sequence);
            todo.push(c.sequence);
            if let Some(i) = p.seq(c.sequence) {
                let n = i.subs.iter().map(|t| t.clips.len()).sum::<usize>();
                if n > 0 {
                    out.push((i.id, i.name.to_string(), n))
                }
            }
        }
    }
    out.sort();
    out
}
/// Before a subtitle file is written: what is inside of others is not in it, and a file without any is not one.
pub(crate) fn captions_told(p: &Project, s: &Sequence, own: usize, how: &str) -> Result<()> {
    let inside = captions(p, s);
    if pn_model::actor() == "person" || inside.is_empty() && own > 0 {
        return Ok(());
    }
    let list = inside.iter().map(|x| format!("timeline:{} '{}' ({})", x.0, x.1, x.2)).collect::<Vec<_>>().join(", ");
    let n: usize = inside.iter().map(|x| x.2).sum();
    let what = format!("{n} subtitle{} inside of what '{}' shows: {list}; {how} with timeline=timeline:{} writes those", if n == 1 { " lies" } else { "s lie" }, s.name, inside.first().map_or(0, |x| x.0));
    if own == 0 {
        ensure!(!inside.is_empty(), "'{}' has no subtitles; nothing was written", s.name);
        bail!("'{}' has no subtitles of its own: {what}. Nothing was written", s.name)
    }
    crate::value::warn(format!("not in the file: {what}"));
    Ok(())
}
