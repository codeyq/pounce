//! `fx` op=measure: what is bright in a clip where a glow, a halation or light rays stand, stored with the effect. Their threshold comes from it when nobody
//! set it, and an edit that lets the clip show something else there (a grade, another recording, a trim) measures it again, in its own step. With the number
//! stands what it was measured of: one that is of something else (from an older version, a merge, or a measurement that took longer than a person waits)
//! says so until it is measured: behind a person's edit that did not wait for it, into that edit's own step; by the next edit; by fx(op=measure).
use super::*;
use pn_engine::Engine;
use pn_model::found_light::{FoundLight, MEASURED};
use pn_render::automatic;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

fn measured(e: &Effect) -> bool {
    MEASURED.contains(&e.kind.as_str())
}
/// Clips whose light is measured again with an edit; the others wait for fx(op=measure).
const AGAIN: usize = 4;

/// As long as a person waits for an edit.
const PATIENCE: std::time::Duration = std::time::Duration::from_millis(150);

/// Looks at moments of the whole clip. `until`: later than that nobody waits for it.
fn look(e: &Engine, p: &ProjectRef, seq: &SequenceRef, clip: Id, f: Id, until: Option<Instant>) -> Result<FoundLight> {
    let q = &pn_gpu::gpu().background;
    let found = automatic::measure(p, seq, clip, f, |plan| {
        life::check()?;
        ensure!(until.is_none_or(|t| Instant::now() < t), "nobody waits for it");
        let set = e.frames.collect(plan);
        automatic::light_before(q, plan, &e.frames.lookup(&set), clip, f)
    })?;
    found.with_context(|| format!("clip:{clip} shows nothing where fx:{f} stands: its media are missing, or it is transparent"))
}
fn put(p: &mut Project, sid: Id, found: &[(Id, Id, FoundLight)]) -> Result<()> {
    for (clip, f, l) in found {
        p.clip_mut(sid, *clip)?.fx.iter_mut().filter(|e| e.id == *f).for_each(|e| e.light = Some(*l))
    }
    Ok(())
}
/// The effects of light that a call is about.
fn named(app: &App, seq: &SequenceRef, a: &Args) -> Result<Vec<(Id, Id)>> {
    let on = |id: Id| seq.video.iter().flat_map(|t| &t.clips).find(|c| c.id == id);
    let all = |c: &Clip| c.fx.iter().filter(|e| measured(e)).map(|e| (c.id, e.id)).collect::<Vec<_>>();
    let mut out = vec![];
    let names = a.str("fx").map(str::to_string).into_iter().chain(a.strings("fxs")).chain(a.str("target").map(str::to_string));
    for n in names {
        if let Some(id) = n.strip_prefix("fx:") {
            let (c, f) = super::graphics::fx_of(seq, &format!("fx:{id}")).with_context(|| format!("fx:{id}: what is measured is of a clip: effects of tracks, timelines and groups have none"))?;
            let e = on(c).and_then(|c| c.fx.iter().find(|e| e.id == f)).context("fx")?;
            ensure!(measured(e), "fx:{f} is of type {}: a threshold is measured for {}", e.kind, MEASURED.join(", "));
            out.push((c, f))
        } else if n.starts_with("clip:") {
            let c = on(n[5..].parse().unwrap_or(0)).with_context(|| format!("there is no {n} on a video track"))?;
            out.extend(all(c))
        } else {
            bail!("'{n}' has no light of its own: measure clips (clip:12) and effects of clips (fx:88)")
        }
    }
    for id in a.clips("clips", app, seq)? {
        out.extend(on(id).into_iter().flat_map(|c| all(c)))
    }
    out.dedup();
    ensure!(!out.is_empty(), "there is no {} on these clips", MEASURED.join(", "));
    for (c, f) in &out {
        ensure!(on(*c).is_some_and(|c| c.kind != ClipKind::Adjustment), "fx:{f} stands on an adjustment clip, which has no light of its own: set its threshold, or put it on the clip below")
    }
    Ok(out)
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (seq, p) = (app.seq(a)?, app.project());
    let list = named(app, &seq, a)?;
    let mut found = vec![];
    for (k, (clip, f)) in list.iter().enumerate() {
        (c.progress)(k as f64 / list.len() as f64, "light");
        ensure!(!(c.cancelled)(), "cancelled; nothing was stored");
        found.push((*clip, *f, look(&app.engine, &p, &seq, *clip, *f, None)?))
    }
    let (_, info) = app.mutate(a, "Measure light", |p| put(p, seq.id, &found))?;
    let mut p = (*p).clone();
    put(&mut p, seq.id, &found)?;
    let p = std::sync::Arc::new(p);
    let seq = p.seq(seq.id).cloned().context("timeline")?;
    let rows: Vec<Value> = found
        .iter()
        .filter_map(|(clip, f, l)| {
            let e = seq.clip(*clip)?.fx.iter().find(|e| e.id == *f)?;
            let d = schemas::video_fx(&e.kind)?.def("threshold")?;
            let auto = automatic::automatic(&p, &seq, *clip, automatic::At::Effect(*f), d, Time::ZERO)?;
            let set = !e.params.is_default("threshold");
            let mut o = json!({"fx": format!("fx:{f}"), "clip": cid(*clip), "type": e.kind, "light": num(l.light), "automatic": num(auto.value), "threshold": if set { "set" } else { "automatic" }});
            o["from"] = json!(if auto.measured { "the light of the clip" } else { "its kind of footage: the light of the clip would be above it" });
            Some(o)
        })
        .collect();
    Ok(with(info, json!({"measured": rows})).into())
}
fn num(v: f32) -> f64 {
    ((v as f64) * 1e4).round() / 1e4
}
/// Effects whose light was measured of something that their clip does not show any more.
fn stale(p: &Project, seq: &Sequence) -> Vec<(Id, Id)> {
    let of = |c: &pn_model::ClipRef| -> Vec<(Id, Id)> { c.fx.iter().filter(|e| measured(e)).filter_map(|e| Some((c.id, e.id, e.light?))).filter(|(_, f, l)| l.of != FoundLight::of(p, c, *f)).map(|x| (x.0, x.1)).collect() };
    seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.fx.iter().any(|e| e.light.is_some())).flat_map(of).collect()
}
/// Some clip of the timeline that is open has light that was measured.
pub(crate) fn stored(app: &App) -> bool {
    let p = app.engine.doc.snapshot();
    p.active().is_some_and(|s| app.lit.lock().of(&s.video, |t| t.clips.iter().any(|c| c.fx.iter().any(|e| e.light.is_some()))).contains(&true))
}
/// The light of what is stale in a project: nothing of it when nobody waits any longer.
fn measure(e: &Engine, p: &ProjectRef, until: Option<Instant>) -> Option<(Id, Vec<(Id, Id, FoundLight)>)> {
    let seq = p.active()?;
    let found: Vec<_> = stale(p, seq).into_iter().take(AGAIN).filter_map(|(c, f)| Some((c, f, look(e, p, seq, c, f, until).ok()?))).collect();
    (!found.is_empty()).then(|| (seq.id, found))
}
/// The same project but for the light that was measured of its clips: the number of a person's edit may arrive while somebody else's edit is made, and is not
/// a change that this one has to know of (it is measured again in it where it is stale).
pub(crate) fn same(a: &Project, b: &Project) -> bool {
    // (only timelines that are not the same object in both can have other light: what neither has read is the same)
    let others: Vec<Id> = a.sequences.all_keys().copied().filter(|id| b.sequences.contains_key(id) && !a.sequences.same(id, &b.sequences)).collect();
    let bare = |p: &Project| {
        // (wherever the next numbers come from)
        let mut p = Project { lane: Default::default(), next_id: 0, ..p.clone() };
        let lit = |t: &TrackRef| t.clips.iter().any(|c| c.fx.iter().any(|e| e.light.is_some()));
        for id in &others {
            let Some(s) = p.sequences.get_mut(id).filter(|s| s.video.iter().any(lit)) else { continue };
            for t in Arc::make_mut(s).video.iter_mut().filter(|t| lit(t)) {
                Arc::make_mut(t).clips.iter_mut().filter(|c| c.fx.iter().any(|e| e.light.is_some())).for_each(|c| Arc::make_mut(c).fx.iter_mut().for_each(|e| e.light = None))
            }
        }
        p
    };
    *a == *b || bare(a) == bare(b)
}
pub(crate) fn changed(draft: &Project) -> bool {
    draft.active().is_some_and(|s| !stale(draft, s).is_empty())
}
pub(crate) fn patience() -> Instant {
    Instant::now() + PATIENCE
}
/// What an edit makes of the project, with the light of what it changed. What somebody would wait for too long stays as it was measured, and says so.
pub(crate) fn of_draft(e: &Engine, draft: &mut Project, until: Option<Instant>) {
    if let Some((sid, found)) = measure(e, &Arc::new(draft.clone()), until) {
        // (a clip that cannot be put cannot have been measured)
        let _ = put(draft, sid, &found);
    }
}
/// A person's edit that is seen: the gesture that it is, until its number is in it or nobody waits any longer.
pub(crate) struct Following {
    base: ProjectRef,
    until: Instant,
    done: Arc<AtomicBool>,
}
/// Makes a person's edit as a gesture, whose state is seen at once, and measures beside it; the number goes into the same step. `light_followed` ends it.
/// None: the project is another one by now, and the edit is made as ever.
pub(crate) fn shown_at_once(app: &App, label: &str, base: &ProjectRef, draft: Project) -> Result<Option<u64>> {
    let doc = &app.engine.doc;
    doc.gesture_begin(label);
    let Some(mine) = doc.gesture_base().filter(|b| **b == **base) else {
        doc.gesture_cancel();
        return Ok(None);
    };
    let seen = draft.clone();
    if let Err(e) = doc.gesture(|x| {
        *x = seen;
        Ok(())
    }) {
        doc.gesture_cancel();
        return Err(e);
    }
    let rev = doc.revision();
    follow(app, mine, draft);
    Ok(Some(rev))
}
/// Measures what the open gesture made of the project, for as long as a person waits.
fn follow(app: &App, base: ProjectRef, draft: Project) {
    let f = Following { base: base.clone(), until: patience(), done: Default::default() };
    let (e, until, done) = (app.engine.clone(), f.until, f.done.clone());
    *app.following.lock() = Some(f);
    sys::spawn("pounce.light", sys::Qos::UserInitiated, move || {
        let mine = || e.doc.gesture_base().is_some_and(|b| Arc::ptr_eq(&b, &base));
        let mut there = false;
        if let Some((sid, found)) = measure(&e, &Arc::new(draft.clone()), Some(until))
            && mine()
        {
            // into this gesture and no other one: another begins from another state, and the closure refuses it
            let r = pn_model::acting_as("person", || {
                e.doc.gesture(|x| {
                    ensure!(*x == *base, "nobody waits for it");
                    *x = draft;
                    put(x, sid, &found)
                })
            });
            match r {
                Ok(()) => there = true,
                Err(e) => logd!("light", "left: {e:#}"),
            }
        }
        done.store(true, Ordering::Release);
        if !there {
            // (the gesture ends with the next pass of the window, or with whatever comes first)
            let t = Instant::now();
            while mine() && t.elapsed() < std::time::Duration::from_secs(5) {
                std::thread::sleep(std::time::Duration::from_millis(5))
            }
            late(&e)
        }
    });
}
/// Nobody waited for the number of the last step: it is measured all the same, and goes into that step while it is the last thing that happened. Nothing is
/// written into anything else: an undo, another edit (which has its own number) or an open drag, and what it was measured of is what is shown.
fn late(e: &Engine) {
    // (a number that came too late because of something that came and went, a drag that was let go where it began, is tried again)
    for _ in 0..4 {
        let (p, rev) = e.doc.now();
        if e.doc.can_redo() {
            return;
        }
        let Some((sid, found)) = measure(e, &p, None) else { return };
        match pn_model::acting_as("person", || e.doc.amend(rev, |x| put(x, sid, &found))) {
            Ok(false) => {}
            Ok(true) => return,
            Err(e) => return logd!("light", "left: {e:#}"),
        }
    }
}
impl App {
    /// Ends the gesture of an edit whose light was measured, or that nobody waits for any longer (`now`: that nobody waits for). For the thread that drags, once
    /// a pass of the window.
    pub fn light_followed(&self, now: bool) {
        let mut f = self.following.lock();
        if f.as_ref().is_none_or(|f| !now && !f.done.load(Ordering::Acquire) && Instant::now() < f.until) {
            return;
        }
        let Some(f) = f.take() else { return };
        // it may have been ended by somebody else's edit, an undo, or another drag
        if self.engine.doc.gesture_base().is_some_and(|b| Arc::ptr_eq(&b, &f.base)) {
            self.engine.doc.gesture_commit()
        }
    }
    /// An edit of a person waits for its number.
    pub fn light_follows(&self) -> bool {
        self.following.lock().is_some()
    }
    /// The drag that ends now changed what some effect sees: it stays open until its number is in it (`light_followed` ends it). For the thread that drags.
    pub fn light_follows_drag(&self) -> bool {
        let doc = &self.engine.doc;
        let Some(base) = doc.gesture_base().filter(|_| stored(self)) else { return false };
        let now = doc.snapshot();
        if !changed(&now) {
            return false;
        }
        follow(self, base, (*now).clone());
        true
    }
}
