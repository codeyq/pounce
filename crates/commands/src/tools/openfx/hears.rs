//! OpenFX plug-ins hear of every change of their parameters. One that comes with an edit is told at once, and what the plug-in sets in answer is part of that edit:
//! of an agent's before it is made, of a person's right behind it, into the same step (they see their own change without waiting for a plug-in). What changes
//! otherwise (an undo, a version that comes back) the plug-in hears as well, and everything stays as the project has it.
use super::super::params::{Target, with_sets};
use super::*;
use ofx::Kind;
use pn_engine::Engine;
use std::collections::BTreeMap;

/// Something that a plug-in draws whose parameters were changed.
#[derive(Clone, Debug)]
pub(super) struct Told {
    pub seq: Id,
    pub target: Target,
    /// What its instance is known by (`pn_media::ofx::instance`).
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub params: ParamSet,
    /// The same before; None: it is new.
    pub was: Option<ParamSet>,
    /// Where its time begins: a clip, or the timeline.
    pub clip: Id,
}
impl Told {
    /// How long it is, and where it begins in the time that its keyframes are at (as `pn_render` has it).
    pub fn span(&self, seq: &Sequence) -> (Time, Time) {
        if let Target::Transition(c, head) = self.target {
            let x = seq.clip(c).and_then(|c| if head { c.head.as_ref() } else { c.tail.as_ref() });
            return (x.map_or(Time::SECOND, |x| x.dur), Time::ZERO);
        }
        seq.clip(self.clip).map_or((seq.duration(), Time::ZERO), |c| (c.dur, c.key_origin))
    }
}
/// The instance of a transition at an edge of a clip (as `pn_render` has it: the clip that comes, or the one that goes where nothing comes).
fn at_edge(t: &Track, i: usize, head: bool) -> u64 {
    match t.adjacent_next(i) {
        _ if head => t.clips[i].id,
        Some(n) => n.id,
        None => t.clips[i].id ^ 1 << 63,
    }
}
/// A generated clip or a transition that a plug-in draws.
pub(super) fn at(s: &Sequence, target: &Target) -> Option<Told> {
    let ofx = |k: &str| k.starts_with(pn_model::plugins::OFX);
    match target {
        Target::Generator(id) => {
            let c = s.clip(*id).filter(|c| c.kind == ClipKind::Generator && ofx(&c.generator))?;
            Some(Told { seq: s.id, target: Target::Generator(c.id), id: c.id, kind: Kind::Generator, name: c.generator.clone(), params: c.gen_params.clone(), was: None, clip: c.id })
        }
        Target::Transition(id, head) => {
            let (t, i, c) = s.find(*id)?;
            let x = if *head { &c.head } else { &c.tail }.as_ref().filter(|x| ofx(&x.kind))?;
            Some(Told { seq: s.id, target: Target::Transition(c.id, *head), id: at_edge(t, i, *head), kind: Kind::Transition, name: x.kind.clone(), params: x.params.clone(), was: None, clip: 0 })
        }
        _ => None,
    }
}
/// What an edit changed of plug-ins; what the edit left alone is not gone through.
fn changed(before: &Project, after: &Project) -> Vec<Told> {
    let mut out: Vec<Told> = vec![];
    let ofx = |k: &str| k.starts_with(pn_model::plugins::OFX);
    let mut fx = |seq: Id, clip: Id, old: &[Effect], new: &[Effect]| {
        for e in new.iter().filter(|e| ofx(&e.kind)) {
            let was = old.iter().find(|o| o.id == e.id && o.kind == e.kind).map(|o| o.params.clone());
            if was.as_ref() != Some(&e.params) {
                out.push(Told { seq, target: Target::Fx(e.id), id: e.id, kind: Kind::Effect, name: e.kind.clone(), params: e.params.clone(), was, clip })
            }
        }
    };
    let mut rest: Vec<Told> = vec![];
    // (one that neither state has read is the same in both, and is not read for it: this hears of every change of the film)
    for (sid, s) in after.sequences.changed_having(&before.sequences, &["\"ofx:"]) {
        let old = before.sequences.get(sid);
        if old.is_some_and(|o| Arc::ptr_eq(o, s)) {
            continue;
        }
        fx(*sid, 0, old.map_or(&[], |o| &o.fx), &s.fx);
        for t in &s.video {
            let was = old.and_then(|o| o.video.iter().find(|x| x.id == t.id));
            if was.is_some_and(|o| Arc::ptr_eq(o, t)) {
                continue;
            }
            fx(*sid, 0, was.map_or(&[], |o| &o.fx), &t.fx);
            for (i, c) in t.clips.iter().enumerate() {
                let here = |o: &&pn_model::ClipRef| o.id == c.id;
                let was = was.and_then(|o| o.clips.get(i).filter(here).or_else(|| o.clips.iter().find(here)));
                if was.is_some_and(|o| Arc::ptr_eq(o, c)) {
                    continue;
                }
                fx(*sid, c.id, was.map_or(&[], |o| &o.fx), &c.fx);
                if !ofx(&c.generator) && !c.head.iter().chain(&c.tail).any(|x| ofx(&x.kind)) {
                    continue;
                }
                let edge = |c: &Clip, head: bool| if head { c.head.clone() } else { c.tail.clone() };
                for target in [Target::Generator(c.id), Target::Transition(c.id, true), Target::Transition(c.id, false)] {
                    let Some(now) = at(s, &target) else { continue };
                    let old = was.and_then(|o| match target {
                        Target::Transition(_, head) => edge(o, head).filter(|x| x.kind == now.name).map(|x| x.params),
                        _ => Some(o).filter(|o| o.generator == now.name).map(|o| o.gen_params.clone()),
                    });
                    if old.as_ref() != Some(&now.params) {
                        rest.push(Told { was: old, ..now })
                    }
                }
            }
        }
    }
    if let Some(seq) = after.active().map(|s| s.id).filter(|_| before.groups != after.groups) {
        for g in &after.groups {
            fx(seq, 0, before.groups.iter().find(|o| o.id == g.id).map_or(&[], |o| &o.fx), &g.fx)
        }
    }
    out.extend(rest);
    out
}
/// No plug-in of OpenFX has a table here: nothing in any project can be one that runs.
fn none() -> bool {
    !pn_model::plugins::any_openfx()
}
/// A second picture that an edit names is there, and can be given.
pub(crate) fn pictured(before: &Project, after: &Project) -> Result<()> {
    if none() {
        return Ok(());
    }
    let said = |p: &ParamSet| p.text(pn_model::plugins::SECOND).trim().to_string();
    for t in changed(before, after).iter().filter(|t| t.kind == Kind::Effect) {
        let now = said(&t.params);
        if now.is_empty() || t.was.as_ref().is_some_and(|w| said(w) == now) || schemas::video_fx(&t.name).is_none_or(|s| s.def(pn_model::plugins::SECOND).is_none()) {
            continue;
        }
        let name = pn_model::plugins::SECOND;
        let id = now.strip_prefix("media:").unwrap_or(&now).parse::<Id>().ok().with_context(|| format!("'{now}' is no media item: {name} = media:7"))?;
        let m = after.media.get(&id).with_context(|| format!("media:{id} is not in this project"))?;
        ensure!(m.info.has_video(), "'{}' (media:{id}) has no picture", m.name);
        ensure!(t.clip != 0, "effects of clips have a second picture; those of tracks, groups and timelines have none");
    }
    Ok(())
}
/// The moment of the playhead in what was changed.
fn moment(e: &Engine, p: &Project, t: &Told) -> Time {
    let Some(seq) = p.seq(t.seq) else { return Time::ZERO };
    let s = e.playback.state();
    let at = if s.seq == seq.id || s.seq == 0 && p.active_sequence == seq.id { s.t } else { Time::ZERO };
    seq.clip(t.clip).map_or(at, |c| at - c.start)
}
/// The plug-in hears of a change; returns what it sets in answer.
fn ask(p: &Project, t: &Told, at: Time) -> Result<Vec<Value>> {
    let Some(plugin) = ofx::seen(&t.name, t.kind).plugin.filter(|_| ofx::available() && ofx::blocked(&t.name).is_none()) else { return Ok(vec![]) };
    let seq = p.seq(t.seq).context("timeline")?;
    let frame = at.secs() * seq.rate.fps();
    // (new ones begin with what they are told, and an edit of them is heard)
    let was = t.was.clone().unwrap_or_default();
    with(&p.uuid, seq, t, &plugin, frame, &was, None, |i| i.answer(None, frame, &t.params))
}
/// Those that were there before and have other values now.
fn edited(before: &Project, after: &Project) -> Vec<Told> {
    if none() { vec![] } else { changed(before, after).into_iter().filter(|t| t.was.is_some()).collect() }
}
/// The edit of an agent or a script changed parameters of plug-ins, which is heard outside of the lock of the history.
pub(crate) fn asks(p: &Project) -> bool {
    let ofx = |k: &str| k.starts_with(pn_model::plugins::OFX);
    let of = |l: &[Effect]| l.iter().any(|e| ofx(&e.kind));
    !none()
        && (p.groups.iter().any(|g| of(&g.fx))
            // (of timelines that are not read, those whose text names one)
            || p.sequences.having(&["\"ofx:"]).any(|s| {
                of(&s.fx) || s.video.iter().any(|t| of(&t.fx) || t.clips.iter().any(|c| of(&c.fx) || ofx(&c.generator) || c.head.iter().chain(&c.tail).any(|x| ofx(&x.kind))))
            }))
}
/// Tells plug-ins what an edit makes of their parameters and puts what they set in answer into it.
pub(crate) fn answered(app: &App, before: &Project, draft: &mut Project) -> Result<()> {
    for t in edited(before, draft) {
        match ask(draft, &t, moment(&app.engine, draft, &t)) {
            Ok(l) => put(draft, &t, &l)?,
            Err(e) => value::warn(format!("the OpenFX plug-in {} did not hear of its new values: {e:#}", t.name.trim_start_matches(pn_model::plugins::OFX))),
        }
    }
    Ok(())
}
/// Sets what a plug-in set (`{"pid", "v" | "text", "frame"?}`).
pub(super) fn put(p: &mut Project, t: &Told, changes: &[Value]) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let rate = p.seq(t.seq).context("timeline")?.rate.fps();
    with_sets(p, t.seq, &t.target, |ps, s| {
        for c in changes {
            let pid = c["pid"].as_str().unwrap_or("");
            if let Some(x) = c["text"].as_str() {
                ps.set_text(pid, x);
                continue;
            }
            let v: Vec<f32> = c["v"].as_array().map(|v| v.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect()).unwrap_or_default();
            let v = [0, 1, 2, 3].map(|i| v.get(i).copied().unwrap_or(0.0));
            match c["frame"].as_f64() {
                Some(f) => ps.add_key(s, pid, pn_model::Keyframe::vec(Time::from_secs(f / rate), v))?,
                None => ps.set(s, pid, v, None)?,
            }
        }
        Ok(())
    })
    .map(|_| ())
}
/// What was changed and plug-ins have not heard of yet, the newest of each.
#[derive(Default)]
pub(crate) struct Waiting {
    list: BTreeMap<(u64, u8), Job>,
    runs: bool,
}
struct Job {
    told: Told,
    at: Time,
    of: Of,
}
#[derive(Copy, Clone, PartialEq)]
enum Of {
    /// A person's edit, whose answer goes into its step.
    Person,
    /// An edit that was answered, or will be.
    Edit,
    /// Nobody's edit (an undo): it has no answer.
    Undone,
}
/// How long a person's drag may go on until what a plug-in said to its beginning is not put any more.
const DRAG: std::time::Duration = std::time::Duration::from_secs(120);
/// A person's edit is seen; the plug-ins that it changed hear of it now, and what they set goes into its step.
pub(crate) fn followed(app: &App, before: &Project, after: &Project) {
    wait(&app.engine, &app.hears, after, edited(before, after), Of::Person)
}
thread_local! { static MINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// What is done in here is an edit, whose plug-ins are told by who makes it (`answered`, `followed`).
pub(crate) fn editing<R>(f: impl FnOnce() -> R) -> R {
    let was = MINE.replace(true);
    let r = f();
    MINE.set(was);
    r
}
/// Plug-ins that run hear of everything that changes their parameters.
pub(crate) fn listen(e: &Arc<Engine>, hears: &Arc<Mutex<Waiting>>) {
    let (engine, hears, last) = (Arc::downgrade(e), hears.clone(), Mutex::new(e.doc.snapshot()));
    e.doc.listen(move |p, _| {
        if none() {
            return;
        }
        let before = std::mem::replace(&mut *last.lock(), p.clone());
        let Some(e) = engine.upgrade().filter(|_| before.uuid == p.uuid) else { return };
        let l = edited(&before, p).into_iter().filter(|t| !ofx::living(&p.uuid, t.id, t.kind, &t.name).is_empty()).collect();
        wait(&e, &hears, p, l, if MINE.get() { Of::Edit } else { Of::Undone })
    });
}
fn wait(e: &Arc<Engine>, hears: &Arc<Mutex<Waiting>>, p: &Project, l: Vec<Told>, of: Of) {
    if l.is_empty() {
        return;
    }
    let mut w = hears.lock();
    w.list.extend(l.into_iter().map(|t| ((t.id, t.kind as u8), Job { at: moment(e, p, &t), told: t, of })));
    if std::mem::replace(&mut w.runs, true) {
        return;
    }
    let (e, hears) = (e.clone(), hears.clone());
    sys::spawn("pounce.ofx-hear", sys::Qos::UserInitiated, move || {
        loop {
            let next = {
                let mut w = hears.lock();
                let next = w.list.pop_first();
                w.runs = next.is_some();
                next
            };
            let Some((key, j)) = next else { return };
            if let Err(x) = tell(&e.doc, &|| hears.lock().list.contains_key(&key), &j) {
                logw!("openfx", "{}: {x:#}", j.told.name)
            }
        }
    });
}
/// `newer`: it was changed again meanwhile.
fn tell(doc: &Document, newer: &dyn Fn() -> bool, j: &Job) -> Result<()> {
    let t = &j.told;
    if j.of != Of::Person {
        let p = doc.snapshot();
        let frame = p.seq(t.seq).map_or(0.0, |s| j.at.secs() * s.rate.fps());
        for whose in ofx::living(&p.uuid, t.id, t.kind, &t.name) {
            // (one that has ended meanwhile is told when it is opened again)
            let none = || bail!("it has ended");
            let _ = ofx::with(&whose, None, none, |i| if j.of == Of::Edit { i.hear(frame, &t.params) } else { i.hear_only(frame, &t.params) });
        }
        return Ok(());
    }
    let l = ask(&doc.snapshot(), t, j.at)?;
    let from = std::time::Instant::now();
    // into the step that changed it, and nothing else: not while a drag goes on, not where it was undone or is another value by now
    while !l.is_empty() && from.elapsed() < DRAG && !newer() {
        if doc.gesture_base().is_some() {
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        let (p, rev) = doc.now();
        let (mut still, mut q) = (false, (*p).clone());
        with_sets(&mut q, t.seq, &t.target, |ps, _| {
            still = *ps == t.params;
            Ok(())
        })?;
        if !still || doc.can_redo() || editing(|| pn_model::acting_as("person", || doc.amend(rev, |x| put(x, t, &l))))? {
            break;
        }
    }
    Ok(())
}
