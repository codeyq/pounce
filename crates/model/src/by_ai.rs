//! What an AI did to a clip, a track, a timeline, a medium, a group, the project or a render job (ai-provenance): an agent that edited it, or a network that was asked for
//! what is in it. Noted with the edit itself, so it goes where the clip goes (parts of it, copies, other projects) and undo takes it back with what was done.
//! What a clip is only moved by is nothing that was done to it; that the cut of its timeline changed is (what is taken away, moved, hidden, soloed).
//! What an agent caused is the agent's, by whatever way it went: its own call, the hand it has in the window, a macro or a control that it set up (`behind`).
use crate::model::*;
use pn_base::{Id, Time};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// By whom, and what (`KINDS`).
pub type ByAi = BTreeMap<String, BTreeSet<String>>;
/// cut: it was put there, or shows another part of its recording. names: what it is called, which a film shows where its burn-ins draw names
/// (`NAMES`). The others are what they are called.
pub const KINDS: [&str; 8] = ["cut", "speed", "picture", "colour", "effects", "text", "sound", "names"];
/// What a version of the grade of a medium is noted as (`colour:` and its name): it is the colour of the clips that have it (`Clip::shared`), those
/// that are made of the medium later with it included.
pub const VERSION: &str = "colour:";
/// What a default of the project that things made later take is noted as on the project (`DEFAULTS`): `default:` and its name, for whoever set it
/// last. It is in no film by itself: what is made later with it is theirs (`later_heirs`).
pub const DEFAULT: &str = "default:";
/// The defaults of the project that what is made later takes, and what they are of it: how RAW recordings imported later are developed, and the
/// rate, size, sample rate, scaling and pixels of timelines made later (whether rate and size are chosen or those of the first footage: `chosen`).
/// Every field of the project is placed in `of_project`; one that things made later take is placed here too, or nobody who made it is known.
pub const DEFAULTS: [(&str, &[&str]); 7] =
    [("raw", &["colour"]), ("rate", &["cut"]), ("size", &["picture"]), ("chosen", &["cut", "picture"]), ("sample_rate", &["sound"]), ("scaling", &["picture"]), ("pixels", &["picture"])];
/// No name is longer, and no clip has more of them.
const LONG: usize = 80;
const MOST: usize = 32;

thread_local! {
    static WITH: RefCell<Vec<(String, &'static str)>> = const { RefCell::new(vec![]) };
    static BEHIND: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    static MADE: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    static DRAFTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
/// Edits of `f` on this thread are also those of these agents (names without "agent:"): who drives the window, who set up the macro or the control that runs.
pub fn behind<R>(agents: &[String], f: impl FnOnce() -> R) -> R {
    struct Back(usize, usize, (usize, usize));
    impl Drop for Back {
        fn drop(&mut self) {
            BEHIND.with_borrow_mut(|w| w.truncate(self.0));
            DEPTH.set(DEPTH.get() - 1);
            // (a call on a draft makes no step: what it was made with is of the step that the draft becomes)
            if DRAFTS.get() == 0 {
                forget((self.1, self.2))
            }
        }
    }
    DEPTH.set(DEPTH.get() + 1);
    let _back = Back(BEHIND.with_borrow(Vec::len), MADE.with_borrow(Vec::len), crate::copies::mark());
    BEHIND.with_borrow_mut(|w| w.extend(agents.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty())));
    f()
}
fn forget((made, copies): (usize, (usize, usize))) {
    MADE.with_borrow_mut(|w| w.truncate(made));
    crate::copies::forget(copies)
}
/// Calls of `f` work on a draft, which becomes one step at its end (a batch, a drag): what each of them was made with and copied is of that step.
pub fn on_a_draft<R>(f: impl FnOnce() -> R) -> R {
    struct Back(usize, (usize, usize));
    impl Drop for Back {
        fn drop(&mut self) {
            DRAFTS.set(DRAFTS.get() - 1);
            if DRAFTS.get() == 0 {
                forget((self.0, self.1))
            }
        }
    }
    DRAFTS.set(DRAFTS.get() + 1);
    let _back = Back(MADE.with_borrow(Vec::len), crate::copies::mark());
    f()
}
/// What this call makes from here on is also of these agents (names without "agent:"): who made a thing of the library that it takes, a look, a preset,
/// a template (I-11: what the person makes of what an agent made carries that agent too). Until the call ends, or the draft that it works on is a step;
/// outside of one, nothing.
pub fn made_with(agents: &[String]) {
    if DEPTH.get() == 0 {
        return;
    }
    let behind = BEHIND.with_borrow(Clone::clone);
    MADE.with_borrow_mut(|w| {
        for a in agents.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
            if !w.iter().chain(&behind).any(|x| x == a) {
                w.push(a.to_string())
            }
        }
    })
}
/// The agents who stand behind what is done on this thread now (names without "agent:").
pub fn agents_behind() -> Vec<String> {
    BEHIND.with_borrow(Clone::clone).into_iter().chain(MADE.with_borrow(Clone::clone)).collect()
}
/// Agents stand behind what is done on this thread now.
pub(crate) fn behind_some() -> bool {
    BEHIND.with_borrow(|b| !b.is_empty()) || MADE.with_borrow(|b| !b.is_empty())
}
/// Edits of `f` on this thread have what a network made: (which, what of the clips).
pub fn with<R>(network: Option<(&str, &'static str)>, f: impl FnOnce() -> R) -> R {
    struct Back(usize);
    impl Drop for Back {
        fn drop(&mut self) {
            WITH.with_borrow_mut(|w| w.truncate(self.0))
        }
    }
    let _back = Back(WITH.with_borrow(Vec::len));
    if let Some((n, what)) = network {
        WITH.with_borrow_mut(|w| w.push((n.into(), what)))
    }
    f()
}
/// What was done to either of two clips that become one.
pub fn both(a: &ByAi, b: &ByAi) -> ByAi {
    let mut all = a.clone();
    b.iter().for_each(|(by, what)| all.entry(by.clone()).or_default().extend(what.iter().cloned()));
    all
}
/// The kinds of what is true, in their order.
fn kinds(all: [bool; 8]) -> Vec<&'static str> {
    KINDS.into_iter().zip(all).filter(|x| x.1).map(|x| x.0).collect()
}
/// What was done to a clip that was there. Every field is named, without `..`: one that changes what the film shows or plays has its kind, the others say
/// why not; a field that is added does not compile until somebody has decided here (as `pn_render::identity` does for pictures). Where it lies is the
/// timeline's (`note`): a clip that is only moved shows what it showed.
fn done(a: &Clip, b: &Clip) -> Vec<&'static str> {
    let Clip {
        id: _,
        link: _,         // what moves together
        conform_lock: _, // what conforming may do
        connected: _,    // where it hangs: its place says it
        takes: _,        // the one in use is written into the clip
        off_with: _, // what is enabled with it
        label: _,
        flags: _,
        note: _,
        by_ai: _,
        start: _,    // the timeline's
        keys_go: _,  // where keyframes go when it is edited next
        versions: _, // the one in use is `grade`
        markers: _,
        others: _,
        hdrs_beside: _, // always empty: the grades have it (it is only written beside them)
        looked: _, // what was seen of it, not what it is
        shares_beside: _, // always empty: `shared` has it
        kind,
        media,
        sequence,
        comp,
        runs,
        stream,
        input,
        burn,
        angle,
        angle_grade,
        grade_off,
        take,
        enabled,
        role,
        dur,
        src_in,
        speed,
        reverse,
        freeze,
        preserve_pitch,
        retime,
        flow,
        remap,
        key_origin,
        video,
        fx,
        grade,
        shared,
        group,
        by_frame,
        way,
        trims,
        gen_params,
        generator,
        stabilization,
        audio,
        afx,
        channel_mode,
        channel_order,
        fade_in,
        fade_out,
        fade_in_part,
        fade_out_part,
        life,
        head,
        tail,
        keys_from,
        data,
        words,
        name,
    } = b;
    let text = *kind == ClipKind::Title;
    let cut = (&a.kind, &a.media, &a.sequence, &a.comp, &a.stream, &a.angle, &a.take, &a.enabled, &a.generator) != (kind, media, sequence, comp, stream, angle, take, enabled, generator) || (&a.src_in, &a.dur) != (src_in, dur);
    let speed = (&a.speed, &a.reverse, &a.freeze, &a.retime, &a.flow, &a.preserve_pitch) != (speed, reverse, freeze, retime, flow, preserve_pitch) || a.remap != *remap;
    let fades = (&a.fade_in, &a.fade_out, &a.fade_in_part, &a.fade_out_part) != (fade_in, fade_out, fade_in_part, fade_out_part) || (&a.head, &a.tail) != (head, tail);
    let sound = (&a.audio, &a.afx, &a.channel_mode, &a.channel_order, &a.role) != (audio, afx, channel_mode, channel_order, role);
    let picture = (&a.video, &a.stabilization, &a.key_origin, &a.keys_from, &a.by_frame, &a.way, &a.life) != (video, stabilization, key_origin, keys_from, by_frame, way, life) || fades;
    let colour = (&a.grade, &a.input, &a.grade_off, &a.angle_grade, &a.shared, &a.group, &a.trims) != (grade, input, grade_off, angle_grade, shared, group, trims);
    let words = (&a.gen_params, &a.runs, &a.burn, &a.data, &a.words) != (gen_params, runs, burn, data, words);
    kinds([cut && !text, speed, picture, colour, a.fx != *fx, words, sound, a.name != *name])
}
/// Notes what this edit did, where an AI made it: the one place that sees every edit (`Document` calls it for each of its steps, gestures and amends
/// included), and looks at all of the project that the films are made of: timelines with their tracks and clips, media, groups and the project's own
/// settings. (An edit of a person costs a look at who it is.) Whether it noted anything.
pub fn note(base: &Project, p: &mut Project) -> bool {
    let inherited = inherit(heirs(base, p), p) | made_later(base, p) | crate::copies::note(base, p, &done) | by_links(base, p) | brought(base, p);
    let who = crate::actor();
    // (several who did it together are a list, one in a line)
    let mut agents: Vec<String> = who.strip_prefix("agent:").into_iter().flat_map(|w| w.split('\n')).map(str::trim).filter(|w| !w.is_empty()).map(str::to_string).collect();
    agents_behind().into_iter().for_each(|a| if !agents.contains(&a) { agents.push(a) });
    let nets = WITH.with_borrow(Clone::clone);
    if agents.is_empty() && nets.is_empty() {
        return inherited;
    }
    let noted = put(found(base, p), &agents, &nets, p);
    inherited || noted
}
/// Who made the pictures in a file that comes in as a medium (names without "agent:").
pub type MakersOf = fn(&MediaItem) -> Vec<String>;
static MAKERS: std::sync::OnceLock<MakersOf> = std::sync::OnceLock::new();
/// Whoever knows it says who made files that come in: asked once for every medium of every step that brings some.
pub fn files_are_known_by(f: MakersOf) {
    let _ = MAKERS.set(f);
}
/// Media that came in from `base` to `p` and are pictures of what agents made (a frame that was saved) are theirs too, whoever brought them.
fn brought(base: &Project, p: &mut Project) -> bool {
    let Some(of) = MAKERS.get().filter(|_| !p.media.same(&base.media)) else { return false };
    let come: Vec<(Id, Vec<String>)> = p.media.iter().filter(|(id, _)| !base.media.contains_key(id)).map(|(id, m)| (*id, of(m))).filter(|x| !x.1.is_empty()).collect();
    inherit_later(come.into_iter().map(|(id, who)| (false, id, who.into_iter().map(|w| (w, &["picture"][..])).collect())).collect(), p)
}
/// What a step from `before` to `after` that `actor` made did is noted on `onto`, on what of it is there: a step that stays when one before it is taken
/// back keeps what it did, also where the one that is taken back had done the same; so do the clips that it gave a version of the grade that an agent
/// made (`inherit`), whoever's step it was. (Agents behind a step and networks are not known of it afterwards: what they added first is in its state.)
pub fn again(before: &Project, after: &Project, actor: &str, onto: &mut Project) {
    inherit(heirs(before, after), onto);
    // (a default that the step set is theirs from now on: whoever had set it before is no more; what it made is who set it)
    let set = defaults_set(before, after);
    if !set.is_empty() {
        unmark(&set, &mut onto.by_ai);
    }
    inherit_later(later_heirs(before, after), onto);
    let Some(agent) = actor.strip_prefix("agent:").map(str::trim).filter(|w| !w.is_empty()) else { return };
    put(found(before, after), &[agent.to_string()], &[], onto);
}
/// Of a step from `base` to `p`: a default that it set is nobody's any more (the agents of the step note it as theirs: `of_project`), and what it made
/// with a default that an agent set is that agent's (`later_heirs`). Whether anything was noted.
fn made_later(base: &Project, p: &mut Project) -> bool {
    let set = defaults_set(base, p);
    let mut any = false;
    if !set.is_empty() && p.by_ai.values().any(|w| set.iter().any(|d| w.contains(*d))) {
        unmark(&set, &mut p.by_ai);
        any = true
    }
    let heirs = later_heirs(base, p);
    inherit_later(heirs, p) || any
}
/// The defaults of the project that a step set (`DEFAULTS`), as their marks.
fn defaults_set(a: &Project, b: &Project) -> Vec<&'static str> {
    let changed = [
        a.raw != b.raw,
        a.default_rate != b.default_rate,
        (a.default_w, a.default_h) != (b.default_w, b.default_h),
        a.default_chosen != b.default_chosen,
        a.default_sample_rate != b.default_sample_rate,
        a.default_scaling != b.default_scaling,
        a.default_pixels != b.default_pixels,
    ];
    MARKS.into_iter().zip(changed).filter(|x| x.1).map(|x| x.0).collect()
}
/// `DEFAULT` and the name of each of `DEFAULTS`, in their order.
const MARKS: [&str; 7] = ["default:raw", "default:rate", "default:size", "default:chosen", "default:sample_rate", "default:scaling", "default:pixels"];
fn unmark(set: &[&str], ai: &mut ByAi) {
    for w in ai.values_mut() {
        set.iter().for_each(|d| {
            w.remove(*d);
        })
    }
    ai.retain(|_, w| !w.is_empty())
}
/// Something made by a step, and who it is of with what: a timeline (true) or a medium, by id.
type Heir = (bool, Id, Vec<(String, &'static [&'static str])>);
/// What is made from `base` to `after` with a default of the project that an agent set (`DEFAULT`): a RAW recording imported with the development of
/// the project, a timeline with its rate, size, sample rate, scaling or pixels. (Where no agent set a default, a look at the project is all.)
fn later_heirs(base: &Project, after: &Project) -> Vec<Heir> {
    let set: Vec<(&String, &str)> = after.by_ai.iter().flat_map(|(who, w)| w.iter().filter_map(|x| x.strip_prefix(DEFAULT)).map(move |x| (who, x))).collect();
    if set.is_empty() {
        return vec![];
    }
    let who = |took: &[(&str, bool)]| -> Vec<(String, &'static [&'static str])> {
        let mut v = vec![];
        for (name, kinds) in DEFAULTS.iter().filter(|d| took.iter().any(|t| t.1 && t.0 == d.0)) {
            v.extend(set.iter().filter(|x| x.1 == *name).map(|x| (x.0.clone(), *kinds)))
        }
        v
    };
    let mut all = vec![];
    // recordings imported now, developed as the project develops RAW
    if set.iter().any(|x| x.1 == "raw") && !after.media.same(&base.media) {
        for (id, m) in after.media.iter().filter(|(id, _)| !base.media.contains_key(id)) {
            let raw = m.is_raw() && m.decode.raw == after.raw && after.raw != Default::default();
            let v = who(&[("raw", raw)]);
            if !v.is_empty() {
                all.push((false, *id, v))
            }
        }
    }
    // timelines made now, with what they take of the project (only those: one that was there before is not read for it)
    for q in after.sequences.all_keys().filter(|k| !base.sequences.contains_key(k)).filter_map(|k| after.sequences.get(k)) {
        let size = (q.width, q.height) == (after.default_w & !1, after.default_h & !1);
        let v = who(&[
            ("rate", q.rate == after.default_rate),
            ("size", size),
            ("chosen", after.default_chosen && q.rate == after.default_rate && size),
            ("sample_rate", q.sample_rate == after.default_sample_rate),
            ("scaling", q.scaling == after.default_scaling),
            ("pixels", q.pixels.is_some() && q.pixels == after.default_pixels),
        ]);
        if !v.is_empty() {
            all.push((true, q.id, v))
        }
    }
    all
}
/// Notes what `later_heirs` found on what of it is in `p`. Whether it noted anything.
fn inherit_later(heirs: Vec<Heir>, p: &mut Project) -> bool {
    let mut any = false;
    for (timeline, id, who) in heirs {
        let was = if timeline { p.seq(id).map(|s| &s.by_ai) } else { p.media.get(&id).map(|m| &m.by_ai) };
        let Some(was) = was else { continue };
        let mut ai = was.clone();
        for (w, kinds) in who {
            ai.entry(w).or_default().extend(kinds.iter().map(|k| k.to_string()))
        }
        if ai == *was {
            continue;
        }
        if timeline {
            if let Ok(s) = p.seq_mut(id) {
                (s.by_ai, any) = (ai, true)
            }
        } else if let Ok(m) = p.media_mut(id) {
            (m.by_ai, any) = (ai, true)
        }
    }
    any
}
/// Where an edit did something, and what (`KINDS`): clips and tracks by timeline, timelines, media, groups and jobs by id (the draft: None), the project.
/// (Of a medium also the versions of its grade that are others now: `versions`.)
#[derive(Default)]
struct Found {
    clips: Vec<(Id, Id, Vec<&'static str>)>,
    tracks: Vec<(Id, Id, Vec<&'static str>)>,
    timelines: Vec<(Id, Vec<&'static str>)>,
    media: Vec<(Id, Vec<String>)>,
    groups: Vec<(Id, Vec<&'static str>)>,
    jobs: Vec<(Option<Id>, Vec<&'static str>)>,
    project: Vec<&'static str>,
}
fn found(base: &Project, p: &Project) -> Found {
    let mut f = Found::default();
    let none = Sequence::default();
    for q in p.sequences.changed(&base.sequences).filter(|q| !base.sequences.get(&q.id).is_some_and(|b| Arc::ptr_eq(b, q))) {
        let was = base.sequences.get(&q.id).map_or(&none, |b| b);
        let c = q.changes_since(was);
        // what is taken away, switched off, moved to another time or track, or what tracks lie over which: the cut of the timeline (a clip that is only
        // moved shows what it showed, the film at that time does not)
        let mut cut = !c.removed.is_empty() || q.video.iter().map(|t| t.id).ne(was.video.iter().map(|t| t.id));
        for id in c.changed.iter().chain(&c.added) {
            let Some((t, _, b)) = q.find(*id) else { continue };
            let did = match was.find(*id) {
                Some((o, _, a)) => {
                    // (a clip that is switched off is out of the film, as one taken away is; one that is shorter or seen in other transitions
                    // leaves what lies under it or beside it)
                    cut |= o.id != t.id || a.start != b.start || a.enabled != b.enabled || (a.dur, &a.head, &a.tail) != (b.dur, &b.head, &b.tail);
                    done(a, b)
                }
                None => vec![if b.kind == ClipKind::Title { "text" } else { "cut" }],
            };
            // (one that is only moved has nothing done to it: nothing is noted on it)
            if !did.is_empty() {
                f.clips.push((q.id, *id, did))
            }
        }
        // what is done to a whole track, and to all of the timeline
        for t in q.tracks() {
            let did = match was.track(t.id) {
                Some(a) if Arc::ptr_eq(a, t) => continue,
                Some(a) => of_track(a, t),
                None => of_track(&Track { kind: t.kind, ..Default::default() }, t),
            };
            f.tracks.push((q.id, t.id, did))
        }
        let mut did = of_timeline(was, q);
        if cut && !did.contains(&"cut") {
            did.insert(0, "cut")
        }
        f.timelines.push((q.id, did))
    }
    // what is done to a medium is done to every clip of it, those that are made of it later included
    if !p.media.same(&base.media) {
        for (id, m) in p.media.iter() {
            let Some(a) = base.media.get(id).filter(|a| !Arc::ptr_eq(a, m)) else { continue };
            let did = of_medium(a, m).into_iter().map(String::from).chain(versions(a, m)).collect();
            f.media.push((*id, did))
        }
    }
    for g in &p.groups {
        if let Some(a) = base.groups.iter().find(|a| a.id == g.id) {
            f.groups.push((g.id, of_group(a, g)))
        }
    }
    f.project = of_project(base, p);
    // (the defaults that it set, for what is made later: `DEFAULT`)
    f.project.extend(defaults_set(base, p));
    // what is chosen of the settings of a job that change its film; a new job against what it was made of, as near as that is known
    if p.queue != base.queue || p.draft != base.draft {
        let bare = RenderJob::default();
        let made_of: Vec<&RenderJob> = [&bare, &base.draft].into_iter().chain(&base.queue).collect();
        for (i, j) in p.queue.iter().map(|j| (Some(j.id), j)).chain([(None, &p.draft)]) {
            let was = if i.is_none() { Some(&base.draft) } else { base.queue.iter().find(|b| b.id == j.id) };
            let did = match was {
                Some(a) if a == j => continue,
                Some(a) => of_job(p, a, j),
                None => made_of.iter().map(|a| of_job(p, a, j)).min_by_key(Vec::len).unwrap_or_default(),
            };
            f.jobs.push((i, did))
        }
    }
    f
}
/// Notes what was found as done by these agents and networks on what of it is in `p`. Whether it noted anything.
fn put(f: Found, agents: &[String], nets: &[(String, &'static str)], p: &mut Project) -> bool {
    let add = |ai: &ByAi, did: &[&str]| -> ByAi {
        let mut ai = ai.clone();
        if did.is_empty() {
            return ai;
        }
        let mut one = |by: &str, what: &[&str]| {
            let by: String = by.chars().filter(|c| !c.is_control()).take(LONG).collect();
            if ai.contains_key(&by) || ai.len() < MOST {
                ai.entry(by).or_default().extend(what.iter().map(|w| w.to_string()))
            }
        };
        agents.iter().for_each(|a| one(a, did));
        nets.iter().for_each(|(n, w)| one(n, &[w]));
        ai
    };
    let mut noted = false;
    // (an object is written only where something is added to it: what is not is shared with the state before)
    for (q, id, did) in f.clips {
        let Some(c) = p.seq(q).and_then(|s| s.clip(id)) else { continue };
        let ai = add(&c.by_ai, &did);
        if ai != c.by_ai
            && let Ok(c) = p.clip_mut(q, id)
        {
            (c.by_ai, noted) = (ai, true)
        }
    }
    for (q, id, did) in f.tracks {
        let Some(t) = p.seq(q).and_then(|s| s.track(id)) else { continue };
        let ai = add(&t.by_ai, &did);
        if ai != t.by_ai
            && let Ok(t) = p.track_mut(q, id)
        {
            (t.by_ai, noted) = (ai, true)
        }
    }
    for (q, did) in f.timelines {
        let Some(s) = p.seq(q) else { continue };
        let ai = add(&s.by_ai, &did);
        if ai != s.by_ai
            && let Ok(s) = p.seq_mut(q)
        {
            (s.by_ai, noted) = (ai, true)
        }
    }
    for (id, did) in f.media {
        let Some(m) = p.media.get(&id) else { continue };
        let ai = add(&m.by_ai, &did.iter().map(String::as_str).collect::<Vec<_>>());
        if ai != m.by_ai
            && let Ok(m) = p.media_mut(id)
        {
            (m.by_ai, noted) = (ai, true)
        }
    }
    for (id, did) in f.groups {
        if let Some(g) = p.groups.iter_mut().find(|g| g.id == id) {
            let ai = add(&g.by_ai, &did);
            if ai != g.by_ai {
                (g.by_ai, noted) = (ai, true)
            }
        }
    }
    for (id, did) in f.jobs {
        let j = match id {
            Some(id) => p.queue.iter_mut().find(|j| j.id == id),
            None => Some(&mut p.draft),
        };
        if let Some(j) = j {
            let ai = add(&j.by_ai, &did);
            if ai != j.by_ai {
                (j.by_ai, noted) = (ai, true)
            }
        }
    }
    let whole = add(&p.by_ai, &f.project);
    if whole != p.by_ai {
        (p.by_ai, noted) = (whole, true)
    }
    noted
}
/// A clip that takes a version of the grade of its recording, made of it with that version (`MediaItem::default_grade`) or given it, takes who made
/// that version with it (`VERSION`): its colour is theirs, whoever's step it is, and stays theirs with the clip. These clips of an edit from `base` to
/// `p`, by timeline, with who made their versions. (Where no medium has a version of an agent, a look at the media is all.)
fn heirs(base: &Project, p: &Project) -> Vec<(Id, Id, Vec<String>)> {
    if !versions_made(p) {
        return vec![];
    }
    let (none, mut all) = (Sequence::default(), vec![]);
    for q in p.sequences.changed(&base.sequences).filter(|q| !base.sequences.get(&q.id).is_some_and(|b| Arc::ptr_eq(b, q))) {
        let was = base.sequences.get(&q.id).map_or(&none, |b| b);
        let c = q.changes_since(was);
        for id in c.changed.iter().chain(&c.added) {
            let Some((_, _, b)) = q.find(*id) else { continue };
            if b.shared.is_empty() || b.kind != ClipKind::Media || was.find(*id).is_some_and(|(_, _, a)| a.shared == b.shared) {
                continue;
            }
            let Some(m) = p.media.get(&b.media) else { continue };
            let of = |w: &BTreeSet<String>| w.iter().any(|x| x.strip_prefix(VERSION).is_some_and(|v| pn_base::sys::same_name(v, &b.shared)));
            let who: Vec<String> = m.by_ai.iter().filter(|x| of(x.1)).map(|x| x.0.clone()).collect();
            if !who.is_empty() {
                all.push((q.id, *id, who))
            }
        }
    }
    all
}
/// A medium has a version of its grade that an agent made (`VERSION`).
pub fn versions_made(p: &Project) -> bool {
    p.media.values().any(|m| m.by_ai.values().any(|w| w.iter().any(|x| x.starts_with(VERSION))))
}
/// Notes the colour of the clips that `heirs` found as that of who made their versions, on those of them that are in `p`. Whether it noted anything.
fn inherit(heirs: Vec<(Id, Id, Vec<String>)>, p: &mut Project) -> bool {
    let mut any = false;
    for (q, id, who) in heirs {
        let Some(c) = p.seq(q).and_then(|s| s.clip(id)) else { continue };
        let mut ai = c.by_ai.clone();
        for w in who {
            ai.entry(w).or_default().insert("colour".into());
        }
        if ai != c.by_ai
            && let Ok(c) = p.clip_mut(q, id)
        {
            (c.by_ai, any) = (ai, true)
        }
    }
    any
}
/// A clip that begins to follow a value of an agent's by an expression (`follows`) has it as that agent's, whoever's step it is, and keeps it when the link
/// becomes a value. (What the agent changes there later is read with the film: `seen_clip`.) Whether it noted anything.
fn by_links(base: &Project, p: &mut Project) -> bool {
    let mut all: Vec<(Id, Id, Vec<(String, &'static str)>)> = vec![];
    for q in p.sequences.changed(&base.sequences) {
        let was = base.sequences.get(&q.id);
        if was.is_some_and(|b| Arc::ptr_eq(b, q)) {
            continue;
        }
        for t in q.tracks() {
            let old = was.and_then(|b| b.tracks().find(|x| x.id == t.id));
            if old.is_some_and(|b| Arc::ptr_eq(b, t)) {
                continue;
            }
            // (of thousands of clips only those that are not the same objects at both ends of the track)
            let (_, _, clips) = clips_apart(old.map_or(&[][..], |b| &b.clips), &t.clips);
            for c in clips.iter().filter(|c| crate::links::linked(c)) {
                let before = was.and_then(|b| b.clip(c.id));
                if before.is_some_and(|b| Arc::ptr_eq(b, c)) {
                    continue;
                }
                let had = before.map(|b| follows(base, b)).unwrap_or_default();
                let new: Vec<_> = follows(p, c).into_iter().filter(|x| !had.contains(x) && !c.by_ai.get(&x.0).is_some_and(|w| w.contains(x.1))).collect();
                if !new.is_empty() {
                    all.push((q.id, c.id, new))
                }
            }
        }
    }
    let any = !all.is_empty();
    for (q, id, new) in all {
        if let Ok(c) = p.clip_mut(q, id) {
            new.into_iter().for_each(|(who, what)| _ = c.by_ai.entry(who).or_default().insert(what.into()))
        }
    }
    any
}
/// What each setting of a render job does to its film (`schemas::job()`, every one of them: `every_setting_of_a_job_is_placed`). None: how the film is
/// coded, where it goes, what is said of the file or of the Mac that makes it, not what is seen and heard in it.
pub const JOB: &[(&str, &[&str])] = &[
    ("file_name", &[]),
    ("location", &[]),
    ("range", &[]), // the range itself is compared (`queue::span`)
    ("kind", &["cut"]), // a picture, or only the sound
    ("container", &[]),
    ("codec", &[]),
    ("image_format", &[]),
    ("size", &["picture"]),
    ("fit", &["picture"]), // filled is cropped
    ("rate", &["cut"]),
    ("bitrate_mbps", &[]),
    ("quality", &[]),
    ("color_space", &["colour"]),
    ("target", &["colour"]),
    ("full_range", &["colour"]),
    ("excursions", &["colour"]),
    ("peak_nits", &["colour"]),
    ("tag_primaries", &["colour"]), // how players show its colours
    ("tag_transfer", &["colour"]),
    ("tag_matrix", &["colour"]),
    ("bypass_grades", &["colour"]),
    ("audio", &["sound"]), // none: no sound
    ("audio_bitrate_kbps", &[]),
    ("audio_channels", &["sound"]),
    ("sample_rate", &[]),
    ("loudness_on", &["sound"]),
    ("loudness_lufs", &["sound"]),
    ("true_peak", &["sound"]),
    ("burn_subtitles", &["text"]),
    ("burn_timecode", &["text"]),
    ("burn_annotations", &["text"]),
    ("all_intra", &[]),
    ("gop_secs", &[]),
    ("b_frames", &[]),
    ("timecode_track", &[]),
    ("faststart", &[]),
    ("use_proxies", &["picture"]),
    ("title", &[]), // said of the file
    ("metadata", &[]),
    ("damaged", &["picture", "sound"]), // what stands in where a recording cannot be read
    ("embed_subtitles", &["text"]),
    ("sidecar", &["text"]),
    ("alpha", &["picture"]),
    ("animation", &[]),
    ("loops", &[]),
    ("colors", &["colour"]),
    ("dither", &["colour"]),
    ("mode", &["cut"]), // a file for every clip
    ("handles", &["cut"]),
    ("source_size", &["picture"]),
    ("audio_tracks", &["sound"]),
    ("burn_top_left", &["text"]),
    ("burn_top", &["text"]),
    ("burn_top_right", &["text"]),
    ("burn_bottom_left", &["text"]),
    ("burn_bottom", &["text"]),
    ("burn_bottom_right", &["text"]),
    ("burn_size", &["text"]),
    ("watermark", &["text"]), // a text, or a picture written over it
    ("watermark_position", &["text"]),
    ("watermark_size", &["text"]),
    ("watermark_opacity", &["text"]),
    ("chapters", &[]), // names of places in it
    ("cover", &[]),    // a picture beside the film, not of it
    ("max_cll", &["colour"]), // how displays map its light
    ("max_fall", &["colour"]),
    ("master_max", &["colour"]),
    ("master_min", &["colour"]),
    ("master_display", &["colour"]),
    ("collision", &[]),
    ("use_kept", &[]), // pictures that prove to be the same
    ("without_watermark", &["text"]),
    ("audio_file", &[]),
    ("audio_of", &["sound"]),
    ("burn_track", &["text"]),
    ("embed_as", &["text"]),
    ("grade_version", &["colour"]),
    ("roles", &["cut", "sound"]),
    ("audio_languages", &[]),
    ("burn_project", &["text"]),
    ("rate_control", &[]),
    ("profile", &[]),
    ("level", &[]),
    ("pixel_aspect", &["picture"]),
    ("best_quality", &[]),
    ("exr_compression", &[]),
    ("exr_float", &[]),
    ("parallel", &[]),
    ("two_passes", &[]),
    ("matte_of", &["picture"]),
    ("patch", &["cut"]),
    ("patch_at", &["cut"]),
    ("passthrough", &[]), // what nothing changed, as it is
    ("hooks", &[]),       // of the Mac that renders
    ("dynamic_hdr", &["colour"]),
    ("dynamic_hdr_file", &["colour"]),
    ("mxf_pattern", &[]),
    ("package", &[]),
    ("dcp_standard", &[]),
    ("dcp_format", &["picture"]), // flat, scope, full
    ("content_kind", &[]),
    ("reel_minutes", &[]),
    ("subtitle_font", &["text"]),
    ("base_package", &[]),
    ("rate_change", &["speed"]), // every frame once: faster or slower
    ("master_package", &[]),
    ("store_provider", &[]),
    ("store_title", &[]),
    ("store_textless", &["text"]),
    ("j2k_bits", &[]),
    ("refuse_missing", &[]), // whether it is made at all
    ("credentials", &[]),    // what it says of itself
    ("credentials_name", &[]),
    ("encrypt", &[]),
    ("eyes", &["picture"]),
];
/// What was chosen of a job's own settings that changes its film: its range, its settings (`JOB`), what it makes of photos. Which timeline it is of is
/// what its film is (the credentials of that timeline are those of the film).
pub fn of_job(p: &Project, a: &RenderJob, b: &RenderJob) -> Vec<&'static str> {
    let RenderJob {
        id: _,
        name: _,
        sequence: _, // which film it is
        preset: _,   // its settings say what it chose
        renamed: _,
        held: _, // whether Render all skips it
        by_ai: _,
        mark_in: _, // as `queue::span` reads them
        mark_out: _,
        params,
        photos,
    } = b;
    let mut all = [false; 8];
    let mut on = |what: &[&str]| what.iter().for_each(|w| all[KINDS.iter().position(|k| k == w).unwrap_or(0)] = true);
    let s = crate::schemas::job();
    for (id, what) in JOB {
        if (a.params.value(s, id, pn_base::Time::ZERO), a.params.text(id)) != (params.value(s, id, pn_base::Time::ZERO), params.text(id)) {
            on(what)
        }
    }
    let timeline = if b.sequence == 0 { p.active() } else { p.seq(b.sequence) };
    let span = |j: &RenderJob, q: &Sequence| {
        let ((x, _), (y, _)) = crate::queue::span(j, q);
        (x, y)
    };
    if timeline.is_some_and(|q| span(a, q) != span(b, q)) {
        on(&["cut"])
    }
    if photos != &a.photos {
        let none = PhotoJob::default();
        let (x, y) = (a.photos.as_ref().unwrap_or(&none), photos.as_ref().unwrap_or(&none));
        let PhotoJob { format: _, quality: _, metadata: _, location: _, artist: _, copyright: _, name: _, again: _, overwrite: _, clips, within, space, sharpen, sharpness, watermark, watermark_position, watermark_size, watermark_opacity, border, border_shape, border_words, hdr } = y;
        if (&x.clips, a.photos.is_some()) != (clips, photos.is_some()) {
            on(&["cut"])
        }
        if x.within != *within {
            on(&["picture"])
        }
        if (&x.space, &x.hdr) != (space, hdr) {
            on(&["colour"])
        }
        if (&x.sharpen, &x.sharpness) != (sharpen, sharpness) {
            on(&["effects"])
        }
        if (&x.watermark, &x.watermark_position, &x.watermark_size, &x.watermark_opacity) != (watermark, watermark_position, watermark_size, watermark_opacity) {
            on(&["text"])
        }
        if (&x.border, &x.border_shape) != (border, border_shape) {
            on(&["picture"])
        }
        if x.border_words != *border_words {
            on(&["text"])
        }
    }
    kinds(all)
}
/// What was done to a whole track: what it shows or plays through its own effects, levels and style, or whether it is seen and heard at all (hidden,
/// muted, alone: what is in the film, as a cut chooses it).
fn of_track(a: &Track, b: &Track) -> Vec<&'static str> {
    let Track {
        id: _,
        kind: _,
        name: _,
        label: _,
        locked: _,
        position_lock: _,
        sync_lock: _,
        target: _,
        auto_select: _,
        source: _, // where sources land next
        height: _,
        folder: _,   // where it stands in the mixer
        language: _, // what it is said to be in
        others: _,
        by_ai: _,
        clips: _, // the clips' own, and the timeline's
        muted,
        solo,
        audio,
        afx,
        fx,
        feed,
        style,
    } = b;
    kinds([(a.muted, a.solo) != (*muted, *solo), false, false, false, a.fx != *fx, a.style != *style, (&a.afx, &a.audio, &a.feed) != (afx, audio, feed), false])
}
/// What a bus or a fader of groups does to the sound.
fn heard(b: &crate::mixing::Bus) -> impl PartialEq + '_ {
    let crate::mixing::Bus { id: _, name: _, label: _, muted, solo, audio, afx, feed } = b;
    (muted, solo, audio, afx, feed)
}
fn heard_vca(v: &crate::mixing::Vca) -> impl PartialEq + '_ {
    let crate::mixing::Vca { id: _, name: _, label: _, muted, solo, params, vca } = v;
    (muted, solo, params, vca)
}
/// What was done to all of a timeline: its size, rate and shape, its own effects and grade, where the picture lies in the frame, its sound after the
/// tracks. (Its tracks and clips are their own, and what lies where is `note`'s.)
fn of_timeline(a: &Sequence, b: &Sequence) -> Vec<&'static str> {
    let Sequence {
        id: _,
        bin: _,
        gapless: _, // how it is edited
        auto: _,
        off: _,
        decompose: _, // how it is placed elsewhere
        video: _,     // tracks are their own; their order is `note`'s
        audio: _,
        subs: _,
        markers: _,
        comments: _,
        mark_in: _,
        mark_out: _,
        sound_in: _,
        sound_out: _,
        automation_follows: _, // how it is edited
        guides: _,
        markers_stay: _,
        position_lock: _,
        linked: _, // controls that move together: what they set is elsewhere
        folders: _,
        script: _,
        notes: _,
        loudness: _, // what the meters aim at
        true_peak: _,
        by_ai: _,
        came: _, // where it is from, and what is only handed on
        dolby: _,
        others: _,
        went: _, // how its things came to their places
        rate,
        width,
        height,
        sample_rate,
        multicam,
        angle_sound,
        sound_angle,
        album,
        sphere,
        stereo,
        vr180,
        grade,
        fx,
        sizing,
        master,
        master_fx,
        master_muted,
        main_format,
        buses,
        vcas,
        scaling,
        pixels,
        output,
        peak_nits,
        target,
        trims,
        name,
        // what its frames are called: time code generators and burn-ins draw it
        start_tc,
        drop_frame,
    } = b;
    let cut = (&a.rate, &a.multicam) != (rate, multicam);
    let picture = (&a.width, &a.height, &a.sizing, &a.scaling, &a.pixels) != (width, height, sizing, scaling, pixels) || (&a.album, &a.sphere, &a.stereo, &a.vr180) != (album, sphere, stereo, vr180);
    let colour = (&a.grade, &a.output, &a.peak_nits, &a.target, &a.trims) != (grade, output, peak_nits, target, trims);
    let busses = a.buses.iter().map(|b| heard(b)).ne(buses.iter().map(|b| heard(b))) || a.vcas.iter().map(heard_vca).ne(vcas.iter().map(heard_vca));
    let sound = (&a.master, &a.master_fx, &a.master_muted, &a.main_format, &a.sample_rate, &a.angle_sound, &a.sound_angle) != (master, master_fx, master_muted, main_format, sample_rate, angle_sound, sound_angle) || busses;
    kinds([cut, false, picture, colour, a.fx != *fx, (&a.start_tc, &a.drop_frame) != (start_tc, drop_frame), sound, a.name != *name])
}
/// What was done to a medium, and so to every clip of it: which recording it is, how it is read and coloured, how its sound goes.
fn of_medium(a: &MediaItem, b: &MediaItem) -> Vec<&'static str> {
    let MediaItem {
        id: _,
        bin: _,
        label: _,
        flags: _,
        rating: _,
        keywords: _,
        mark_in: _, // marks for the next edit
        mark_out: _,
        sound_in: _,
        sound_out: _,
        order: _,
        good: _,
        limit: _,       // the edits keep inside it
        original: _,    // where it came from, to go back
        original_in: _,
        default_grade: _, // `versions`
        grades: _,
        grew: _,          // what it became is in `info`
        growing: _,
        by_ai: _,
        offline: _, // of this session
        proxy_gone: _,
        replaced: _,
        // always empty while a project is held: `decode` has them (they are only written beside it)
        eye_beside: _,
        fisheye_beside: _,
        fov_beside: _,
        curve_beside: _,
        processor_beside: _,
        hdr_beside: _,
        hdrs_beside: _,
        // (of an opening: said in its notes, then forgotten)
        fisheye_set_aside: _,
        path,
        info,
        proxy_path,
        photo,
        color_space_override,
        range_override,
        exposure,
        pipeline,
        decode,
        mattes,
        channel_mode,
        channel_order,
        synced,
        transcripts,
        measured,
        seen,
        // what burn-ins draw of a take: its name (of a clip without one), what was written of the scene, the take and the reel, the note
        name,
        fields,
        notes,
    } = b;
    let cut = (&a.path, &a.info, &a.proxy_path, &a.photo) != (path, info, proxy_path, photo);
    let colour = (&a.color_space_override, &a.range_override, &a.exposure, &a.pipeline, &a.decode) != (color_space_override, range_override, exposure, pipeline, decode);
    // (what is said and seen in it, and how loud it is: what effects and parameters that follow it read)
    let read = (&a.transcripts, &a.measured, &a.seen) != (transcripts, measured, seen);
    let sound = (&a.channel_mode, &a.channel_order, &a.synced) != (channel_mode, channel_order, synced);
    kinds([cut, false, a.mattes != *mattes, colour, read, false, sound, (&a.name, &a.fields, &a.notes) != (name, fields, notes)])
}
/// A recording that came in as `was` was set to be as it is while it was brought in (a preset of an ingest): whoever does it now, and who stands behind
/// that, has made its colour and sound. (A recording that only comes in is nobody's: `found`.)
pub fn came_in(was: &MediaItem, m: &mut MediaItem) {
    let mut who: Vec<String> = crate::actor().strip_prefix("agent:").map(str::to_string).into_iter().collect();
    who.extend(agents_behind());
    let did: Vec<String> = of_medium(was, m).into_iter().filter(|w| *w != "names").map(String::from).collect();
    for w in who.into_iter().filter(|_| !did.is_empty()) {
        m.by_ai.entry(w).or_default().extend(did.iter().cloned())
    }
}
/// The versions of the grade of a medium that are others now (`VERSION`), and the one that clips made of it later get.
fn versions(a: &MediaItem, b: &MediaItem) -> Vec<String> {
    let other = |g: &&Arc<Grade>| !a.grades.iter().any(|x| x.name == g.name && (Arc::ptr_eq(x, g) || x == *g));
    let made = (b.default_grade != a.default_grade && !b.default_grade.is_empty()).then(|| b.default_grade.clone());
    b.grades.iter().filter(other).map(|g| g.name.clone()).chain(made).map(|v| format!("{VERSION}{v}")).collect()
}
/// The project without what is noted of who did what (of the project, its timelines, tracks, clips, media, groups and jobs): what its films are.
/// What an agent reverts is the saved state with the note that it took the person's unsaved work out (I-11): the saved state is this of it.
pub fn without(p: &Project) -> Project {
    let mut p = p.clone();
    p.by_ai.clear();
    let ids: Vec<Id> = p.media.iter().filter(|m| !m.1.by_ai.is_empty()).map(|m| *m.0).collect();
    for id in ids {
        if let Ok(m) = p.media_mut(id) {
            m.by_ai.clear()
        }
    }
    for s in p.sequences.values_mut() {
        let s = Arc::make_mut(s);
        s.by_ai.clear();
        for t in s.video.iter_mut().chain(s.audio.iter_mut()).chain(s.subs.iter_mut()) {
            let t = Arc::make_mut(t);
            t.by_ai.clear();
            for c in t.clips.iter_mut().filter(|c| !c.by_ai.is_empty()) {
                Arc::make_mut(c).by_ai.clear()
            }
        }
    }
    p.groups.iter_mut().for_each(|g| g.by_ai.clear());
    p.queue.iter_mut().chain([&mut p.draft]).for_each(|j| j.by_ai.clear());
    p
}
/// A version of the grade of a medium is called otherwise: what is noted of it goes with it.
pub fn renamed(ai: &mut ByAi, was: &str, to: &str) {
    let (was, to) = (format!("{VERSION}{was}"), format!("{VERSION}{to}"));
    for what in ai.values_mut() {
        if what.remove(&was) {
            what.insert(to.clone());
        }
    }
}
/// What was done to a group, and so to every clip in it.
fn of_group(a: &GradeGroup, b: &GradeGroup) -> Vec<&'static str> {
    let GradeGroup { id: _, name: _, versions: _, version: _, by_ai: _, pre, post, fx, white } = b;
    kinds([false, false, false, (&a.pre, &a.post, &a.white) != (pre, post, white), a.fx != *fx, false, false, false])
}
/// What was done to the project's own settings that every timeline is made with.
fn of_project(a: &Project, b: &Project) -> Vec<&'static str> {
    let Project {
        format: _,
        version: _,
        minor: _,
        uuid: _,
        path: _,
        foreign: _,
        sealed: _,
        next_id: _,
        lane: _,
        origins: _,
        // of timelines that are made later and of media that are imported later: noted as who set them (`DEFAULTS`, `defaults_set`), in no film
        // until something is made with them
        default_rate: _,
        default_w: _,
        default_h: _,
        default_chosen: _,
        default_sample_rate: _,
        default_scaling: _,
        default_pixels: _,
        raw: _,
        notes: _,
        media: _,     // `of_medium`
        sequences: _, // `note`
        groups: _,    // `of_group`
        bins: _,
        media_fields: _,
        active_sequence: _,
        stills: _,
        queue: _, // what is made of the films, not what they show
        draft: _,
        lut_dirs: _, // where LUTs are looked for: those in use are `luts`
        folders: _,
        snapshots: _,
        handoffs: _,
        story: _,
        writing: _,
        by_ai: _,
        consents: _, // whose voice may be used; what speaks is noted where it speaks
        ui: _,
        color,
        camera_rules,
        comps,
        luts,
        spaces,
        targets,
        networks,
        vars,
        burn,
        scores,
        name, // burn-ins draw it
    } = b;
    let colour = (&a.color, &a.camera_rules, &a.luts, &a.spaces, &a.targets) != (color, camera_rules, luts, spaces, targets);
    // (pictures may follow the notes of music)
    let effects = (&a.comps, &a.networks, &a.scores) != (comps, networks, scores);
    kinds([false, false, false, colour, effects, (&a.vars, &a.burn) != (vars, burn), false, a.name != *name])
}
// ------------------------------------------------------------------ what a film says of it
/// What a picture or the sound of a clip reads beside the clip itself: the media (its recording with the recording of its right eye and the sound synced
/// to it, the mattes of the nodes of its grades, what effects of another maker are given beside it, what its compositions show) and the timelines that
/// its compositions show. (A timeline inside of it and a movie that stands in its place are its reader's: `read`.) A way of reading another medium that
/// is not here is found by `pn-render`'s identity tests, which read the media of every picture (`the_notes_of_what_is_drawn_are_read`).
pub fn reads(p: &Project, c: &Clip) -> (Vec<Id>, Vec<Id>) {
    let (mut media, mut timelines) = (vec![], vec![]);
    let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    if c.kind == ClipKind::Media
        && let Some(m) = p.media.get(&c.media)
    {
        media.push(m.id);
        media.extend(m.decode.right_eye.map(|r| r.media));
        media.extend(m.synced.iter().map(|s| s.media));
    }
    // (pictures of its transitions and effects, mattes of its grades, and of those of its group)
    media.extend(crate::transition::pictures(c));
    let group_grades = group.into_iter().flat_map(|g| g.pre.iter().chain(&g.post));
    media.extend(group_grades.flat_map(|g| crate::mattes::of_grade(g)));
    media.extend(group.into_iter().flat_map(|g| &g.fx).filter_map(crate::mattes::second));
    let comps = (c.kind == ClipKind::Comp).then_some(c.comp).into_iter().chain(c.fx.iter().map(|f| f.comp)).chain(c.transition_comps());
    for g in comps.filter(|i| *i != 0).collect::<BTreeSet<Id>>() {
        let Some(g) = p.comp(g) else { continue };
        // (groups of nodes in it with it)
        g.visit(&mut |n| {
            media.extend((n.media != 0).then_some(n.media));
            timelines.extend((n.sequence != 0).then_some(n.sequence));
        });
    }
    media.sort_unstable();
    media.dedup();
    timelines.sort_unstable();
    timelines.dedup();
    (media, timelines)
}
/// The agents whose values those of a clip follow by expressions (`links`), and what of the clip it is that does: a value that is another's, or is made of
/// another's, is also of whoever made that. (Followed as far as it goes; values of compositions and scores are the project's, whose notes are of every film.)
pub fn follows(p: &Project, c: &Clip) -> Vec<(String, &'static str)> {
    use crate::params::ParamSet;
    let mut out = vec![];
    let mut each = |s: &ParamSet, what: &'static str| {
        let mut who = BTreeSet::new();
        let mut seen = BTreeSet::new();
        s.links().flat_map(|l| l.1.refs()).for_each(|r| followed(p, r, &mut seen, &mut who));
        out.extend(who.into_iter().map(|w| (w, what)))
    };
    if crate::links::linked(c) {
        each(&c.video, "picture");
        each(&c.gen_params, "text");
        c.fx.iter().for_each(|f| each(&f.params, "effects"));
        c.grade.iter().flat_map(|g| &g.nodes).for_each(|n| each(&n.params, "colour"))
    }
    let comps = (c.kind == ClipKind::Comp).then_some(c.comp).into_iter().chain(c.fx.iter().map(|f| f.comp)).chain(c.transition_comps());
    for g in comps.filter_map(|i| p.comp(i)).filter(|g| crate::links::comp_linked(g)) {
        g.visit(&mut |n| each(&n.params, "effects"))
    }
    out
}
/// Who made what a reference of an expression means.
fn followed(p: &Project, r: &crate::expr::Ref, seen: &mut BTreeSet<String>, out: &mut BTreeSet<String>) {
    use crate::expr::Who;
    if seen.len() > 1000 || !seen.insert(format!("{}.{}", r.who.address(), r.param)) {
        return;
    }
    let clips = || p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips);
    let is = |id: Id| clips().find(|c| c.id == id);
    let mut of = |ai: &ByAi, kind: &str| out.extend(ai.iter().filter(|x| x.1.contains(kind)).map(|x| x.0.clone()));
    let next = match r.who {
        Who::Clip(id) => is(id).and_then(|c| {
            of(&c.by_ai, if r.is_signal() { "sound" } else { "picture" });
            c.video.link(&r.param)
        }),
        Who::Title(id) | Who::Generator(id) => is(id).and_then(|c| {
            of(&c.by_ai, "text");
            c.gen_params.link(&r.param)
        }),
        Who::Node(id, n) => is(id).and_then(|c| {
            of(&c.by_ai, "colour");
            c.grade.as_ref().and_then(|g| g.node(n)).and_then(|n| n.params.link(&r.param))
        }),
        Who::Fx(id) => clips().find_map(|c| Some((c, c.fx.iter().find(|f| f.id == id)?))).and_then(|(c, f)| {
            of(&c.by_ai, "effects");
            f.params.link(&r.param)
        }),
        Who::Track(id) => {
            for t in p.sequences.values().flat_map(|s| s.tracks()).filter(|t| t.id == id) {
                of(&t.by_ai, "sound");
                t.clips.iter().for_each(|c| of(&c.by_ai, "sound"))
            }
            None
        }
        Who::This | Who::OwnClip | Who::OwnNode(_) | Who::Comp(..) | Who::Timeline | Who::Score(_) => None,
    };
    let more: Vec<crate::expr::Ref> = next.map(|e| e.refs().to_vec()).unwrap_or_default();
    more.iter().for_each(|r| followed(p, r, seen, out))
}
/// What else is known of a clip or a timeline where they are in a film (`read`).
pub enum Of<'a> {
    Clip(&'a Clip),
    /// With its tracks that are seen and heard.
    Timeline(&'a Sequence, Vec<&'a Track>),
}
/// Who did what, and when it is seen or heard.
type All = BTreeMap<(String, String), Vec<(Time, Time)>>;
/// Who did what to a range of a timeline as it is seen and heard, and when: what is noted (`note`) of its clips and of everything that they read, of its
/// tracks as they are seen, of it and of the project. `more` is told of each clip and timeline where it is in the film, and adds what else is known of it
/// (networks that their settings ask for). "names" stands as it is: whoever shows the film knows whether names are drawn.
pub fn read(p: &Project, seq: &Sequence, (a, b): (Time, Time), more: &mut dyn FnMut(Of, &mut dyn FnMut(&str, &str))) -> Vec<(String, String, Vec<(Time, Time)>)> {
    let mut all = All::new();
    seen_timeline(p, seq, (a, b), Some((a, b)), 0, &mut all, more);
    // (the defaults that somebody set are in what was made with them)
    for (who, what) in &p.by_ai {
        what.iter().filter(|w| !w.starts_with(DEFAULT)).for_each(|w| all.entry((who.clone(), w.clone())).or_default().push((a, b)))
    }
    let joined = |mut v: Vec<(Time, Time)>| {
        v.sort_unstable();
        let mut o: Vec<(Time, Time)> = vec![];
        for (x, y) in v {
            match o.last_mut().filter(|l| x <= l.1) {
                Some(l) => l.1 = l.1.max(y),
                None => o.push((x, y)),
            }
        }
        o
    };
    all.into_iter().map(|((who, what), v)| (who, what, joined(v))).collect()
}
fn seen_clip(p: &Project, c: &Clip, deep: u32, at: (Time, Time), out: &mut All, more: &mut dyn FnMut(Of, &mut dyn FnMut(&str, &str))) {
    let mut add = |who: &str, what: &str| out.entry((who.into(), what.into())).or_default().push(at);
    c.by_ai.iter().for_each(|(who, what)| what.iter().for_each(|w| add(who, w)));
    // what was done to what it reads (every clip of a medium shows that; a version of the grade of a recording is the clips' that have it: `inherit`),
    // and to its group
    let (media, timelines) = reads(p, c);
    for m in media.iter().filter_map(|m| p.media.get(m)) {
        m.by_ai.iter().for_each(|(who, what)| what.iter().filter(|w| !w.starts_with(VERSION)).for_each(|w| add(who, w)))
    }
    if let Some(g) = p.groups.iter().find(|g| c.group != 0 && g.id == c.group) {
        g.by_ai.iter().for_each(|(who, what)| what.iter().for_each(|w| add(who, w)))
    }
    follows(p, c).iter().for_each(|(who, what)| add(who, what));
    more(Of::Clip(c), &mut add);
    // (a movie of it stands in its place: what it was made of is in there)
    if let Some((o, _)) = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media && deep < 16).and_then(|m| m.rendered_from()) {
        seen_clip(p, o, deep + 1, at, out, more)
    }
    // (a timeline inside of it, or one that its compositions show, is seen as long as it is: what was done to it, its tracks and its clips)
    if deep < 16 {
        let inside = c.is_nested().then_some(c.sequence);
        for q in inside.into_iter().chain(timelines).filter_map(|q| p.seq(q)) {
            seen_timeline(p, q, at, None, deep + 1, out, more)
        }
    }
}
/// Tracks of a timeline, and whether each is seen or heard: not hidden or muted, and alone where one of its kind is (as `pn_render::plan` and the mix
/// choose them).
pub fn tracks(seq: &Sequence) -> impl Iterator<Item = (&Track, bool)> {
    [&seq.video, &seq.audio, &seq.subs].into_iter().flat_map(|list| {
        let alone = list.iter().any(|t| t.solo);
        list.iter().map(move |t| (&**t, !t.muted && (!alone || t.solo)))
    })
}
/// What was done to a timeline in a span of the film: to its clips there (`clips`: the range of the timeline; None: all of it, as a timeline inside of a
/// clip is), to its tracks and to all of it. A track that is not seen shows nothing of what was done to it, but that it is not seen (`cut`).
fn seen_timeline(p: &Project, seq: &Sequence, at: (Time, Time), clips: Option<(Time, Time)>, deep: u32, out: &mut All, more: &mut dyn FnMut(Of, &mut dyn FnMut(&str, &str))) {
    for (t, on) in tracks(seq) {
        for (who, what) in &t.by_ai {
            what.iter().filter(|w| on || *w == "cut").for_each(|w| out.entry((who.clone(), w.clone())).or_default().push(at))
        }
        if !on {
            continue;
        }
        for (i, c) in t.clips.iter().enumerate().filter(|c| c.1.enabled) {
            // (seen as long as it is, and in the transitions on either side of it)
            let head = |c: &Clip| c.head.as_ref().filter(|h| !h.off).map_or(Time::ZERO, |h| h.dur);
            let next = t.clips.get(i + 1).filter(|n| n.start == c.end()).map_or(Time::ZERO, |n| head(n));
            let (x, y) = (c.start - head(c), c.end() + next);
            match clips {
                Some((a, b)) if x < b && y > a => seen_clip(p, c, deep, (x.max(a), y.min(b)), out, more),
                Some(_) => {}
                None => seen_clip(p, c, deep, at, out, more),
            }
        }
    }
    let mut add = |who: &str, what: &str| out.entry((who.into(), what.into())).or_default().push(at);
    seq.by_ai.iter().for_each(|(who, what)| what.iter().for_each(|w| add(who, w)));
    more(Of::Timeline(seq, tracks(seq).filter(|x| x.1).map(|x| x.0).collect()), &mut add)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Every field of a clip that an edit can change is somewhere: what is done to it is noted.
    #[test]
    fn what_is_done_has_a_name() {
        let a = Clip { dur: Time(10), ..Default::default() };
        for (b, want) in [
            (Clip { start: Time(5), ..a.clone() }, ""),
            (Clip { src_in: Time(5), ..a.clone() }, "cut"),
            (Clip { speed: 2.0, dur: Time(5), ..a.clone() }, "cut,speed"),
            (Clip { fade_in: Time(2), ..a.clone() }, "picture"),
            (Clip { grade: Some(Arc::default()), ..a.clone() }, "colour"),
            (Clip { fx: vec![Effect::new(1, "glow")], ..a.clone() }, "effects"),
            (Clip { kind: ClipKind::Title, runs: vec![Default::default()], ..a.clone() }, "text"),
            (Clip { channel_mode: 2, ..a.clone() }, "sound"),
        ] {
            assert_eq!(done(&Clip { kind: b.kind, ..a.clone() }, &b).join(","), want);
        }
    }
    /// Every setting of a render job is placed once, with kinds that are known: one that is added fails here until somebody has decided.
    #[test]
    fn every_setting_of_a_job_is_placed() {
        let ids: Vec<&str> = crate::schemas::job().defs.iter().map(|d| d.id).collect();
        let placed: Vec<&str> = JOB.iter().map(|x| x.0).collect();
        let mut sorted = placed.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), placed.len(), "placed twice");
        assert_eq!(ids.iter().filter(|i| !placed.contains(i)).collect::<Vec<_>>(), Vec::<&&str>::new(), "not placed");
        assert_eq!(placed.iter().filter(|i| !ids.contains(i)).collect::<Vec<_>>(), Vec::<&&str>::new(), "no setting");
        assert!(JOB.iter().flat_map(|x| x.1.iter()).all(|w| KINDS.contains(w)));
    }
}
