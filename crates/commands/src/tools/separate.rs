//! audio_process op=separate: the sound of clips taken apart. The clip keeps its place and what is set on it and plays the dialogue; what is left of the
//! sound lies under it as a clip of its own, with the same settings. Both together are the sound, to the bit that a file of 24 bits has: what is stretched or
//! shifted in pitch is taken apart as it is heard, because the parts would be stretched in other ways.
use super::produce::{bin, cancel, free_wav, snapped, unmade};
use super::*;
use pn_audio::{fx::voice, offline};
use pn_base::Taken;
use pn_model::edit as ed;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// So much of the recording is taken apart on either side of what is used, for trims.
const HANDLE: f64 = 5.0;
/// What makes another sound of the recording than its level: values of the clip that are in the parts already when they were made of what is heard.
const SHAPES: [&str; 2] = ["pitch", "stretch"];
/// It takes a while, and the person goes on: what does not fit the clips any more is made anew, so often.
const TRIES: usize = 6;
/// As long as the mixer fades where one sound goes on over a cut with another level (`plan`, `splice`).
const SEAM: f64 = 0.004;

/// A stretch of sound in two files: from when to when, on the axis of the clip that it was made of (`own`), and that clip as it was.
struct Parts {
    rate: u32,
    way: i32,
    p: ProjectRef,
    of: ClipRef,
    from: Time,
    to: Time,
    media: [MediaItem; 2],
}
/// Clips that play the same sound, near each other or one behind the other: they have their parts together, so that a cut between them stays one that is
/// not heard. What they need of it, and what is made.
struct Group {
    of: ClipRef,
    way: i32,
    ids: Vec<Id>,
    need: (Time, Time),
    make: (Time, Time),
}
/// An edge where the sound goes over into that of a clip that stays as it is: how long before and behind the cut, and the fade. `None`: one sound goes
/// straight on, and no fade was there.
#[derive(Clone)]
struct Seam {
    before: Time,
    after: Time,
    fade: Option<Transition>,
    straight: bool,
}
impl Seam {
    /// As it is heard, where nobody is beside the clip any more, or somebody else's sound.
    fn transition(&self) -> Result<Transition> {
        let mut t = self.fade.clone().unwrap_or(Transition { kind: "audio_fade".into(), dur: self.before + self.after, align: ed::align_for(self.before, self.before + self.after), ..Default::default() });
        if self.straight {
            (t.kind, t.params) = ("audio_fade".into(), Default::default());
            t.params.set_f(schemas::transition(&t.kind).context("fade")?, "curve", 0.0)?
        }
        Ok(t)
    }
    /// The same of the part that has no neighbour.
    fn alone(&self) -> Result<Option<Transition>> {
        Ok(Some(Transition { dur: self.before + self.after, ..self.transition()? }))
    }
}
/// What came of it: what is said of every clip, the parts that are in use, and whether their effects are on both now.
struct Placed {
    out: Vec<Value>,
    used: Vec<usize>,
    effects: bool,
}
/// How clips are stretched, and the tracks as they were when that was looked at: it is found out of the sound, which takes too long while the project is changed.
#[derive(Default)]
struct Ways {
    tracks: Vec<Arc<Track>>,
    of: BTreeMap<Id, i32>,
}
impl Ways {
    fn look(app: &App, p: &ProjectRef, seq: &Sequence, ids: &[Id]) -> Ways {
        let tracks: Vec<Arc<Track>> = seq.audio.iter().filter(|t| t.clips.iter().any(|k| ids.contains(&k.id) && shaped(k))).cloned().collect();
        let m = pn_audio::Mixer::new(seq.sample_rate);
        Ways { of: tracks.iter().flat_map(|t| m.stretched(p, t, ids, &*app.engine.sound.assets)).collect(), tracks }
    }
    fn still(&self, seq: &Sequence, ids: &[Id]) -> bool {
        let same = |t: &Arc<Track>| self.tracks.iter().any(|x| Arc::ptr_eq(x, t));
        seq.audio.iter().all(|t| same(t) || !t.clips.iter().any(|k| ids.contains(&k.id) && shaped(k)))
    }
}
/// Of every clip the seam at its head and the one at its tail.
type Seams = BTreeMap<Id, [Option<Seam>; 2]>;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let (sid, was) = (seq.id, app.project());
    let ids = a.need_clips("clips", app, &seq)?;
    still_there(&was, sid, &ids, &was)?;
    let mut isolate = Effect::new(1, "voice_isolation");
    schemas::begin(&isolate.kind, &mut isolate.params);
    ensure!(
        voice::method(&isolate.params) == voice::Method::Apple,
        "dialogue is taken apart with the sound isolation of macOS, which is not there or does not open here; the effect voice_isolation (fx op=add) turns down what is around a voice without it"
    );
    let mut made = Vec::<Parts>::new();
    let mut go = || -> Result<(Placed, Value)> {
        for _ in 0..TRIES {
            let p = app.project();
            let here = still_there(&p, sid, &ids, &was)?;
            let seq = p.seq(sid).context("timeline")?;
            let ways = Ways::look(app, &p, seq, &here);
            let (groups, _) = groups(&p, seq, &here, &ways)?;
            let todo: Vec<&Group> = groups.iter().filter(|g| fitting(&made, &p, g, seq.sample_rate).is_none()).collect();
            let mut done: f64 = made.iter().map(|m| (m.to - m.from).secs()).sum();
            let all = done + todo.iter().map(|g| (g.make.1 - g.make.0).secs()).sum::<f64>();
            for g in todo {
                cancel(c)?;
                let long = (g.make.1 - g.make.0).secs();
                made.push(take_apart(app, &p, seq, g, &isolate, &mut |x| {
                    (c.progress)(((done + x * long) / all).min(1.0), "separating");
                    !(c.cancelled)()
                })?);
                done += long
            }
            // (looked at again where nothing can be changed in between)
            let changed = Cell::new(false);
            match app.mutate(a, "Separate dialogue", |p| place(p, sid, &ids, &was, &made, &ways, &changed)) {
                Err(_) if changed.get() => {}
                done => return done,
            }
        }
        bail!("the clips are changed faster than they are taken apart; nothing was replaced: call it again when they stay as they are")
    };
    let done = go();
    // (what was made of clips that were changed since, or of all of them when nothing came of it)
    let idle = |i: usize| app.rehearsing(a) || done.as_ref().map_or(true, |d| !d.0.used.contains(&i));
    let left: Vec<String> = made.iter().enumerate().filter(|(i, _)| idle(*i)).flat_map(|(_, m)| &m.media).map(|m| m.path.to_string()).collect();
    let done = match done {
        Err(e) => Err(unmade(&left, e)),
        // (nothing came of these)
        ok => ok.inspect(|_| drop(unmade(&left, anyhow!("cancelled")))),
    };
    let (Placed { out, effects, .. }, info) = done?;
    let there = |id: &Id| out.iter().any(|x| x["clip"] == json!(cid(*id)));
    let lost: Vec<String> = ids.iter().filter(|id| !there(id)).map(|id| called(&was, sid, *id)).collect();
    let mut o = json!({"separated": out, "note": "the clips play the dialogue; what is left lies under them, and both together are the sound that was there; undo brings the original clips back"});
    if !lost.is_empty() {
        value::warn(format!("not on the timeline any more, and not taken apart: {}", lost.join(", ")))
    }
    if effects {
        o["effects"] =
            json!("the effects of the clips are on both parts now: what is not linear in them (dynamics) makes their sum another one")
    }
    Ok(with(info, o).into())
}
fn called(was: &Project, sid: Id, id: Id) -> String {
    was.seq(sid).and_then(|s| s.find(id)).map_or(cid(id), |x| x.2.name.clone())
}
/// Those of the clips that are on the timeline now; why not, where one of them cannot be taken apart.
fn still_there(p: &Project, sid: Id, ids: &[Id], was: &Project) -> Result<Vec<Id>> {
    let seq = p.seq(sid).context("this timeline was deleted meanwhile; nothing was replaced")?;
    let mut here = vec![];
    for id in ids {
        let Some((t, _, k)) = seq.find(*id) else { continue };
        ensure!(!t.locked, "track {} is locked: '{}' stays as it is; nothing was written", seq.track_label(t.id), k.name);
        ensure!(t.kind == TrackKind::Audio, "'{}' is not sound; give the clip on the audio track", k.name);
        ensure!(k.has_source(), "'{}' has no recording that could be taken apart", k.name);
        ensure!(!k.freeze, "'{}' is one held moment; there is nothing in it to take apart", k.name);
        here.push(*id)
    }
    if let ([id], true) = (ids, here.is_empty()) {
        bail!("'{}' is not on the timeline any more; nothing was replaced", called(was, sid, *id))
    }
    ensure!(!here.is_empty(), "the clips are not on the timeline any more; nothing was replaced");
    Ok(here)
}

// ------------------------------------------------------------------ what a clip plays
/// It is another sound than its recording: taken apart as it is heard.
fn shaped(k: &Clip) -> bool {
    k.speed != 1.0 || k.reverse || k.remap.len() > 1 || SHAPES.iter().any(|id| !k.audio.is_default(id))
}
/// What it plays: from when to when in its recording, or, where it is taken apart as it is heard, in its own time (a trim leaves that on the content).
fn own(k: &Clip) -> (Time, Time) {
    if shaped(k) { (k.key_origin, k.key_origin + k.dur) } else { k.source_range() }
}
/// How far its own time lies from the samples of the timeline.
fn phase(k: &Clip, rate: u32) -> Time {
    let t = k.start - k.key_origin;
    if shaped(k) { t - Time::from_scale(t.to_scale_floor(rate as i64), rate as i64) } else { Time::ZERO }
}
/// Both play the same sound on the same axis.
fn same((p, k): (&Project, &Clip), (q, l): (&Project, &Clip), rate: u32) -> bool {
    let source = |k: &Clip| (k.kind, k.media, k.stream, k.sequence, k.angle, k.channel_mode, k.channel_order.clone());
    let way = |k: &Clip| (k.speed, k.reverse, k.preserve_pitch, k.remap.clone());
    // what is played at the zero of its own time
    let zero = |k: &Clip| match (k.remap.len() > 1, k.reverse) {
        (true, _) => Time::ZERO,
        (_, false) => k.src_in - k.key_origin.mul_f64(k.speed),
        (_, true) => k.src_in + (k.key_origin + k.dur).mul_f64(k.speed),
    };
    let near = |a: Time, b: Time| (a - b).abs() < Time(200);
    source(k) == source(l)
        && shaped(k) == shaped(l)
        && (!shaped(k) || way(k) == way(l) && near(zero(k), zero(l)) && near(phase(k, rate), phase(l, rate)) && SHAPES.iter().all(|id| k.audio.find(id) == l.audio.find(id)))
        && same_recordings(p, q, k)
}
/// What it plays is in both projects the same: the file, and every timeline inside.
fn same_recordings(p: &Project, q: &Project, k: &Clip) -> bool {
    if std::ptr::eq(p, q) {
        return true;
    }
    let file = |id: Id| match (p.media_item(id), q.media_item(id)) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || (&a.path, a.offline, a.info.stamp(), a.channel_mode, &a.channel_order) == (&b.path, b.offline, b.info.stamp(), b.channel_mode, &b.channel_order),
        (a, b) => a.is_none() && b.is_none(),
    };
    if k.kind == ClipKind::Media {
        return file(k.media);
    }
    let (mut seen, mut todo) = (std::collections::BTreeSet::new(), vec![k.sequence]);
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        let (Some(a), Some(b)) = (p.seq(id), q.seq(id)) else { return false };
        if !(Arc::ptr_eq(a, b) || a == b) || !a.audio.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media).all(|c| file(c.media)) {
            return false;
        }
        todo.extend(a.audio.iter().flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.sequence));
    }
    true
}
/// How much more of its recording there is before and behind what it plays, in time of the timeline.
fn room(p: &Project, k: &Clip) -> (Time, Time) {
    let long = match k.kind {
        ClipKind::Media => p.media_item(k.media).map(|m| m.info.audio.first().map_or(m.info.duration, |a| a.duration)),
        _ => p.seq(k.sequence).map(|s| s.duration()),
    };
    let (lo, hi) = k.source_range();
    let Some(long) = long.filter(|d| *d > Time::ZERO) else { return (Time::ZERO, Time::ZERO) };
    if k.remap.len() > 1 {
        let (a, b) = (k.remap[0], k.remap[k.remap.len() - 1]);
        // (before its first point and behind its last one it goes on as fast as it was recorded)
        return ((a.src + k.key_origin - a.t).max(Time::ZERO), (long - b.src + b.t - k.key_origin - k.dur).max(Time::ZERO));
    }
    let on = |t: Time| Time((t.max(Time::ZERO).0 as f64 / k.speed.abs().max(1e-6)) as i64);
    let (a, b) = (on(lo), on(long - hi));
    if k.reverse { (b, a) } else { (a, b) }
}
/// Where the sound of these clips goes over into that of clips that stay as they are.
fn seams(p: &Project, seq: &Sequence, ids: &[Id]) -> Seams {
    let mut out = Seams::new();
    for t in seq.audio.iter().filter(|t| t.clips.iter().any(|k| ids.contains(&k.id))) {
        let cross: BTreeMap<Id, _> = pn_audio::crossfades(p, t, seq.sample_rate).into_iter().collect();
        // the cut before clip i
        let cut = |i: usize| -> Option<Seam> {
            let (l, r) = (&t.clips[i - 1], &t.clips[i]);
            if l.end() != r.start || ids.contains(&l.id) == ids.contains(&r.id) {
                return None;
            }
            if let Some(x) = cross.get(&r.id) {
                return Some(Seam { before: x.before, after: x.after, fade: r.head.clone(), straight: x.straight });
            }
            let on = r.head.is_none() && l.fade_out.0 <= 0 && r.fade_in.0 <= 0 && pn_model::crossfade::goes_on(p, l, r, seq.sample_rate);
            on.then(|| {
                // (within one sound another level is there at the end of the mixer's step that the cut lies in)
                let (rate, q) = (seq.sample_rate as i64, pn_audio::dsp::Q as i64);
                let step = Time::from_scale(-(-r.start.to_scale_floor(rate)).div_euclid(q) * q, rate);
                let (from, to) = if pn_model::crossfade::one(p, l, r, seq.sample_rate) { (step - Time::from_scale(q, rate), step) } else { (r.start, r.start + Time::from_secs(SEAM)) };
                Seam { before: (r.start - from).clamp(Time::ZERO, l.dur), after: (to - r.start).clamp(Time::ZERO, r.dur), fade: None, straight: true }
            })
        };
        for (i, k) in t.clips.iter().enumerate().filter(|(_, k)| ids.contains(&k.id)) {
            out.insert(k.id, [if i > 0 { cut(i) } else { None }, if i + 1 < t.clips.len() { cut(i + 1) } else { None }]);
        }
    }
    out
}
fn groups(p: &Project, seq: &Sequence, ids: &[Id], ways: &Ways) -> Result<(Vec<Group>, Seams)> {
    let (rate, seams) = (seq.sample_rate, seams(p, seq, ids));
    let mut all: Vec<Group> = vec![];
    for id in ids {
        let k = seq.find(*id).context("clip")?.2;
        let [head, tail] = &seams[id];
        let (a, b) = own(k);
        let need = (a - head.as_ref().map_or(Time::ZERO, |s| s.before), b + tail.as_ref().map_or(Time::ZERO, |s| s.after));
        let (more, h) = (room(p, k), Time::from_secs(HANDLE));
        let make = (need.0.min(a - more.0.min(h)), need.1.max(b + more.1.min(h)));
        all.push(Group { of: k.clone(), way: ways.of.get(id).copied().unwrap_or(0), ids: vec![*id], need, make });
    }
    all.sort_by_key(|g| g.make.0);
    let mut out: Vec<Group> = vec![];
    for g in all {
        match out.iter_mut().find(|o| g.make.0 <= o.make.1 && o.way == g.way && same((p, &o.of), (p, &g.of), rate)) {
            Some(o) => {
                o.ids.extend(g.ids);
                (o.need, o.make) = ((o.need.0.min(g.need.0), o.need.1.max(g.need.1)), (o.make.0, o.make.1.max(g.make.1)))
            }
            None => out.push(g),
        }
    }
    Ok((out, seams))
}
/// The parts that have all that these clips need now.
fn fitting(made: &[Parts], p: &Project, g: &Group, rate: u32) -> Option<usize> {
    made.iter().position(|m| (m.rate, m.way) == (rate, g.way) && m.from <= g.need.0 && g.need.1 <= m.to && same((&m.p, &m.of), (p, &g.of), rate))
}

/// The parts in the place of the clips as they are now.
fn place(p: &mut Project, sid: Id, ids: &[Id], was: &Project, made: &[Parts], ways: &Ways, changed: &Cell<bool>) -> Result<Placed> {
    let here = still_there(p, sid, ids, was)?;
    let seq = p.seq(sid).cloned().context("timeline")?;
    let rate = seq.sample_rate;
    if !ways.still(&seq, &here) {
        changed.set(true);
        bail!("cancelled")
    }
    let (groups, seams) = groups(p, &seq, &here, ways)?;
    let mut of: BTreeMap<Id, usize> = BTreeMap::new();
    for g in &groups {
        let Some(n) = fitting(made, p, g, rate) else {
            changed.set(true);
            bail!("cancelled")
        };
        of.extend(g.ids.iter().map(|id| (*id, n)))
    }
    let fades = |p: &Project| -> Result<BTreeMap<Id, (Time, Time)>> {
        let s = p.seq(sid).context("timeline")?;
        let mine = |t: &&Arc<Track>| seq.track(t.id).is_some_and(|t| t.clips.iter().any(|k| here.contains(&k.id)));
        Ok(s.audio.iter().filter(mine).flat_map(|t| pn_audio::crossfades(p, t, rate)).map(|(id, x)| (id, (x.before, x.after))).collect())
    };
    let before = fades(p)?;
    let b = bin(p, "Separated");
    let mut media: BTreeMap<usize, [Id; 2]> = BTreeMap::new();
    for n in of.values() {
        if !media.contains_key(n) {
            media.insert(*n, made[*n].media.clone().map(|m| p.add_media(MediaItem { bin: b, ..m })));
        }
    }
    let set = |k: &mut Clip, media: Id, src_in: Time| {
        if shaped(k) {
            (k.speed, k.reverse, k.remap) = (1.0, false, vec![]);
            SHAPES.iter().for_each(|id| k.audio.reset(id));
        }
        (k.kind, k.media, k.stream, k.sequence, k.angle) = (ClipKind::Media, media, 0, 0, 0);
        (k.channel_mode, k.channel_order, k.src_in) = (0, vec![], src_in);
    };
    // what is left of every clip, by the track that it came from
    let mut rests: Vec<(Id, Vec<(Id, Clip)>)> = vec![];
    for id in &here {
        let (t, i, k) = seq.find(*id).context("clip")?;
        let (n, [head, tail]) = (of[id], &seams[id]);
        let ([voice, rest], at) = (media[&n], own(k).0 - made[n].from);
        let mut other = (**k).clone();
        (other.id, other.name) = (p.new_id(), p.media_item(rest).map_or(String::new(), |m| m.name.clone()));
        other.afx.iter_mut().for_each(|e| e.id = p.new_id());
        other.takes.clear();
        // (beside a sound that stays in one piece the rest fades by itself, as long and in the same way)
        let early = head.as_ref().map_or(Time::ZERO, |s| s.before);
        set(&mut other, rest, at - early);
        (other.start, other.dur, other.key_origin) = (k.start - early, k.dur + early, k.key_origin - early);
        if let Some(s) = head {
            other.head = s.alone()?
        }
        match tail {
            Some(s) => (other.dur, other.tail) = (other.dur + s.after, s.alone()?),
            // (what is at the end of a clip that another one follows is not heard)
            None if t.clips.get(i + 1).is_some_and(|x| x.start == k.end()) => other.tail = None,
            None => {}
        }
        set(p.clip_mut(sid, *id)?, voice, at);
        // a sound that went straight on over the cut does so in two pieces as well
        if let Some(s) = head.as_ref().filter(|s| s.straight) {
            p.clip_mut(sid, *id)?.head = Some(s.transition()?)
        }
        if let Some((s, next)) = tail.as_ref().filter(|s| s.straight).zip(t.clips.get(i + 1)) {
            p.clip_mut(sid, next.id)?.head = Some(s.transition()?)
        }
        match rests.iter_mut().find(|x| x.0 == t.id) {
            Some(x) => x.1.push((*id, other)),
            None => rests.push((t.id, vec![(*id, other)])),
        }
    }
    let mut out: BTreeMap<Id, Value> = BTreeMap::new();
    for (t, list) in rests {
        let t = seq.track(t).context("track")?;
        let to = beneath(p, sid, t, &list)?;
        let label = p.seq(sid).context("timeline")?.track_label(to);
        for (id, other) in list {
            let k = seq.find(id).context("clip")?.2;
            let [voice, rest] = media[&of[&id]];
            out.insert(id, json!({"clip": cid(id), "media": mid(voice), "rest": {"clip": cid(other.id), "media": mid(rest), "track": label}, "was": mid(k.media)}));
            let list = &mut p.track_mut(sid, to)?.clips;
            let at = list.partition_point(|x| x.start < other.start);
            list.insert(at, Arc::new(other));
        }
    }
    let after = fades(p)?;
    if let Some(id) = before.iter().find(|(id, x)| after.get(id) != Some(x)).map(|x| *x.0) {
        bail!("the fade at the beginning of '{}' is longer than what lies beside it, which would be another sound afterwards; nothing was replaced: take the clips on both sides of it apart together", seq.find(id).map_or(cid(id), |x| x.2.name.clone()))
    }
    let effects = here.iter().any(|id| seq.find(*id).is_some_and(|x| x.2.afx.iter().any(|e| e.enabled)));
    Ok(Placed { out: here.iter().filter_map(|id| out.remove(id)).collect(), used: media.into_keys().collect(), effects })
}
/// The track under another one for what is left of it: one that was made for that and has room, or a new one that is set as the other is.
fn beneath(p: &mut Project, sid: Id, t: &Track, list: &[(Id, Clip)]) -> Result<Id> {
    let s = p.seq(sid).cloned().context("timeline")?;
    let name = format!("{} rest", if t.name.is_empty() { s.track_label(t.id) } else { t.name.clone() });
    let mut spans: Vec<(Time, Time)> = list.iter().map(|x| (x.1.start, x.1.end())).collect();
    spans.sort();
    ensure!(spans.windows(2).all(|w| w[0].1 <= w[1].0), "two of the clips fade into the same short one between them; nothing was replaced: take that one apart together with them");
    let i = s.audio.iter().position(|x| x.id == t.id).context("track")?;
    let free = |x: &Track| !x.locked && x.name == name && spans.iter().all(|(a, b)| x.clips.iter().all(|k| k.end() <= *a || k.start >= *b));
    if let Some(x) = s.audio.get(i + 1).filter(|x| free(x)) {
        return Ok(x.id);
    }
    let new = pn_model::edit::add_track(p, sid, TrackKind::Audio, Some(i + 1), &name)?;
    let afx = t.afx.iter().map(|e| Effect { id: p.new_id(), ..e.clone() }).collect();
    let mut feed = t.feed.clone();
    feed.sends.iter_mut().for_each(|x| x.id = p.new_id());
    let x = p.track_mut(sid, new)?;
    let (name, height) = (std::mem::take(&mut x.name), x.height);
    *x = Track { id: new, name, height, clips: vec![], locked: false, afx, feed, ..t.clone() };
    Ok(new)
}
/// Two files of what these clips play, and of some more on either side: the voices in it, and all the rest.
fn take_apart(app: &App, p: &ProjectRef, seq: &Sequence, g: &Group, isolate: &Effect, progress: &mut dyn FnMut(f64) -> bool) -> Result<Parts> {
    let (rate, k) = (seq.sample_rate, &g.of);
    // from a whole sample on: of the recording, or of the timeline where it is taken apart as it is heard
    let base = if shaped(k) { k.start - k.key_origin } else { Time::ZERO };
    let from = Time::from_scale((g.make.0 + base).to_scale_floor(rate as i64), rate as i64) - base;
    let n = -(from - g.make.1).to_scale_floor(rate as i64);
    ensure!(n > 0, "'{}' has no sound that could be taken apart", k.name);
    let to = from + Time::from_scale(n, rate as i64);
    let source = if shaped(k) {
        let (a, b) = own(k);
        let mut c = Clip {
            id: 1,
            link: 0,
            start: Time::ZERO,
            dur: to - from,
            key_origin: from,
            src_in: k.src_in - if k.reverse { to - b } else { a - from }.mul_f64(k.speed),
            enabled: true,
            afx: vec![],
            head: None,
            tail: None,
            ..(**k).clone()
        };
        c.set_fade_in(Time::ZERO);
        c.set_fade_out(Time::ZERO);
        let ids: Vec<&str> = schemas::clip_audio().defs.iter().map(|d| d.id).filter(|id| !SHAPES.contains(id)).collect();
        ids.into_iter().for_each(|id| c.audio.reset(id));
        // (what is in front and behind it does not decide how it is stretched)
        if g.way > 0 {
            c.audio.set_f(schemas::clip_audio(), "stretch", g.way as f32)?
        }
        c
    } else {
        // (a fade may begin before the recording does: there it is silent)
        Clip {
            id: 1,
            kind: k.kind,
            media: k.media,
            sequence: k.sequence,
            stream: k.stream,
            angle: k.angle,
            channel_mode: k.channel_mode,
            channel_order: k.channel_order.clone(),
            start: (-from).max(Time::ZERO),
            dur: to - from.max(Time::ZERO),
            src_in: from.max(Time::ZERO),
            ..Default::default()
        }
    };
    // a timeline with nothing but it, as it was recorded, and the same with the voices isolated
    let alone = |afx: Vec<Effect>| -> Result<_> {
        let mut q = (**p).clone();
        let s = q.seq_mut(seq.id)?;
        *s = Sequence { id: s.id, rate: s.rate, sample_rate: rate, ..Default::default() };
        s.audio = vec![Arc::new(Track {
            id: 2,
            kind: TrackKind::Audio,
            clips: vec![Arc::new(Clip { afx, ..source.clone() })],
            ..Default::default()
        })];
        snapped(q, seq.id)
    };
    let (whole, voices) = (alone(vec![])?, alone(vec![isolate.clone()])?);
    let dir = super::record::sound_dir(app, "Separated");
    let paths: [PathBuf; 2] = [free_wav(&dir, &format!("{} dialogue", k.name))?, free_wav(&dir, &format!("{} rest", k.name))?];
    let made = offline::split_wavs(
        [(&paths[0], Taken::Number), (&paths[1], Taken::Number)],
        [&whole, &voices],
        rate,
        (0, n),
        &*app.engine.sound.assets,
        progress,
    )?;
    let all = || made.iter().map(|m| m.to_string_lossy().into_owned()).collect::<Vec<_>>();
    let item = |x: &PathBuf| -> Result<MediaItem> {
        let mut m = pn_engine::import::item(x).map_err(|e| unmade(&all(), e))?;
        m.name = x.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(m)
    };
    Ok(Parts { rate, way: g.way, p: p.clone(), of: k.clone(), from, to, media: [item(&made[0])?, item(&made[1])?] })
}
