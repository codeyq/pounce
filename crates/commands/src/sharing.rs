//! One film on storage that several computers share (`pn_model::doc::shared`): the operations of `collab` for it, and what others have locked in every edit.
use crate::together::{Place, touched};
use crate::tools::together_files::{Decision, key};
use crate::*;
use pn_model::doc::shared::{Held, Shared, Thing};
use pn_model::merge3::{Conflict, Side};
use std::collections::{BTreeMap, BTreeSet};

/// Edits of what others have locked are refused, whoever makes them and however.
pub(crate) fn guard(doc: &Arc<Document>) {
    doc.guard_shared(|s, before, after| {
        let held = s.of_others(before);
        if held.is_empty() {
            return Ok(());
        }
        let t = touched(before, after);
        match held.iter().find(|h| meets(h, &t, before, after)) {
            Some(h) => bail!("{}:{} '{}' is locked by {}: nothing was changed. collab(op=list) shows what is locked", h.thing.kind, h.thing.id, h.name, h.by),
            None => Ok(()),
        }
    });
    // whoever opens a film that is shared says that they are there, and goes on doing so
    let (me, last) = (Arc::downgrade(doc), std::sync::atomic::AtomicU64::new(0));
    doc.listen(move |_, _| {
        let Some(d) = me.upgrade() else { return };
        let now = d.opened();
        if last.swap(now, std::sync::atomic::Ordering::Relaxed) != now && d.shared().is_some() {
            d.watch_shared()
        }
    });
}
fn meets(h: &Held, t: &together::Touched, before: &Project, after: &Project) -> bool {
    let id = h.thing.id;
    match h.thing.kind.as_str() {
        "timeline" => t.meets(&Place::Timeline(id)),
        "clip" => t.meets(&Place::Clip(id)),
        "media" => t.meets(&Place::Media(id)),
        "bin" => {
            // (and the bins in it)
            let all: BTreeSet<Id> = [before, after].into_iter().flat_map(|p| below(p, id)).collect();
            let bins = |p: &Project| p.bins.iter().filter(|b| all.contains(&b.id)).cloned().collect::<Vec<_>>();
            let of = |b: Id| b != 0 && all.contains(&b);
            let comps = |p: &Project| p.comps.values().filter(|k| of(k.bin)).any(|k| before.comps.get(&k.id) != after.comps.get(&k.id));
            let inside = |p: &Project| p.media.values().any(|m| of(m.bin) && t.meets(&Place::Media(m.id))) || p.sequences.values().any(|s| of(s.bin) && t.meets(&Place::Timeline(s.id))) || comps(p);
            bins(before) != bins(after) || inside(before) || inside(after)
        }
        _ => false,
    }
}
/// A bin and those in it.
fn below(p: &Project, id: Id) -> BTreeSet<Id> {
    let mut all = BTreeSet::from([id]);
    loop {
        let more: Vec<Id> = p.bins.iter().filter(|b| all.contains(&b.parent) && !all.contains(&b.id)).map(|b| b.id).collect();
        if more.is_empty() {
            return all;
        }
        all.extend(more)
    }
}
fn thing(app: &App, v: &Value) -> Result<(Thing, String)> {
    let s = v.as_str().with_context(|| format!("{v} is no address: lock takes bin:2, timeline:3, clip:12, media:7"))?.trim();
    let (kind, id) = s.split_once(':').and_then(|(k, i)| Some((k, i.parse::<Id>().ok()?))).with_context(|| format!("'{s}' is no address: lock takes bin:2, timeline:3, clip:12, media:7"))?;
    let p = app.project();
    let name = match kind {
        "bin" => p.bins.iter().find(|b| b.id == id && !b.trash).map(|b| b.name.clone()),
        "timeline" => p.sequences.get(&id).map(|q| q.name.clone()),
        "media" => p.media.get(&id).map(|m| m.name.clone()),
        "clip" => p.sequences.having_id(id).find_map(|q| q.clip(id)).map(|c| c.name.clone()),
        _ => bail!("'{s}': {kind} cannot be locked; bin, timeline, clip and media can"),
    };
    Ok((Thing::of(&p, kind, id), name.with_context(|| format!("there is no {s}"))?))
}
fn shared(app: &App) -> Result<Arc<Shared>> {
    app.engine.doc.shared().context("the project is not shared: collab(op=share) lets several computers have it open at the same time (its file lies on storage that all of them see)")
}
fn held(h: &Held) -> Value {
    json!({"object": format!("{}:{}", h.thing.kind, h.thing.id), "name": h.name, "by": h.by.to_string(), "mine": h.mine, "since_unix": h.by.since})
}
/// Who has it open, what is locked, whether others have saved. Null: it is not shared.
pub(crate) fn told(app: &App) -> Value {
    let doc = &app.engine.doc;
    let Some(s) = doc.shared() else { return Value::Null };
    let present: Vec<Value> = s.present().iter().map(|p| json!({"who": p.who.to_string(), "name": p.who.name, "host": p.who.host, "me": p.me, "at": p.at, "since_unix": p.who.since})).collect();
    let mut o = json!({"present": present, "locks": s.locks(&app.project()).iter().map(held).collect::<Vec<_>>()});
    if let how @ 1.. = app.along.how.load(std::sync::atomic::Ordering::Acquire) {
        o["live"] = json!(if how == GOES { "what others save comes in, and what is made here goes to them, by themselves" } else { "what others save comes in by itself" })
    }
    let news = s.news();
    if !news.is_empty() {
        o["news"] = json!(news)
    }
    if let Some(w) = doc.changed_on_disk() {
        o["saved_by_others"] = json!(w);
        o["note"] = json!("others have saved: collab(op=refresh) brings it in; project(op=save) does it by itself")
    }
    o
}
// ------------------------------------------------------------------ live
/// What others save comes in by itself.
pub const COMES: u8 = 1;
/// And what is made here goes to them by itself.
pub const GOES: u8 = 2;
/// How far a film that is shared goes along with the others by itself (collab-live): nothing of it, `COMES`, `GOES`.
#[derive(Default)]
pub struct Along {
    how: std::sync::atomic::AtomicU8,
    runs: std::sync::atomic::AtomicBool,
}
/// How often it is looked whether others have saved, and how long nothing has to have been done here before it goes to them.
const LOOK: std::time::Duration = std::time::Duration::from_millis(500);
const STILL: std::time::Duration = std::time::Duration::from_secs(2);
/// And how long what was undone waits to be redone before what others have saved comes in.
const REDO: std::time::Duration = std::time::Duration::from_secs(30);
impl Along {
    /// What others save comes in by itself.
    pub fn on(&self) -> bool {
        self.how.load(std::sync::atomic::Ordering::Acquire) > 0
    }
}
impl App {
    /// A film that is shared goes along with the others from now on (0: no more). Nothing that is open is decided by it: what both changed waits for somebody's word, as
    /// with a save; nothing comes in while something is dragged, nor for half a minute while what was undone can be redone (which it costs). What was undone goes to the others as what
    /// was done does.
    pub fn along(&self, how: u8) {
        use std::sync::atomic::Ordering::*;
        if self.along.how.swap(how, AcqRel) == how && (how == 0 || self.along.runs.load(Acquire)) {
            return;
        }
        let Some(me) = self.me.get().cloned().filter(|_| how > 0 && self.engine.doc.shared().is_some()) else { return };
        if self.along.runs.swap(true, AcqRel) {
            return;
        }
        sys::spawn("pounce.along", sys::Qos::Utility, move || {
            // (what was refused, as it was: not tried again and again)
            let (mut no, mut not_saved) = (None, None);
            let mut since = (0, std::time::Instant::now());
            loop {
                std::thread::sleep(LOOK);
                let Some(app) = me.upgrade() else { return };
                let (doc, how) = (&app.engine.doc, app.along.how.load(Acquire));
                if how == 0 || doc.shared().is_none() {
                    app.along.runs.store(false, Release);
                    // (one that was joined in this very moment)
                    if app.along.how.load(Acquire) == 0 || doc.shared().is_none() || app.along.runs.swap(true, AcqRel) {
                        return;
                    }
                }
                let rev = doc.revision();
                if since.0 != rev {
                    since = (rev, std::time::Instant::now())
                }
                if doc.gesture_base().is_some() {
                    continue;
                }
                let now = doc.changed_on_disk();
                // (what was undone goes to the others where nothing has to come in first, also when that has come there only in this moment)
                let spare = since.1.elapsed() < REDO;
                if now.is_some() && doc.can_redo() && spare {
                    continue;
                }
                let waits = |e: &AnyError| e.is::<pn_model::doc::shared::UndoneWaits>();
                let goes = how == GOES && doc.dirty() && since.1.elapsed() >= STILL && not_saved != Some(rev);
                if let Some(now) = now {
                    let at = Some((rev, now));
                    if no != at {
                        no = match doc.come_in(spare) {
                            Ok(r) if r.open.is_empty() => None,
                            Ok(_) => at,
                            Err(e) if waits(&e) => None,
                            Err(e) => {
                                logd!("sharing", "{e:#}");
                                // (somebody saves at the moment)
                                if e.to_string().contains("at the moment") { None } else { at }
                            }
                        }
                    }
                } else if goes {
                    let a = pn_model::acting_as("cli", || doc.go_out(spare));
                    not_saved = a.err().filter(|e| !waits(e)).map(|e| {
                        logw!("sharing", "{e:#}");
                        rev
                    })
                }
            }
        });
    }
}
/// The film that is open is shared, and goes along with the others.
pub(crate) fn join(app: &App, a: &Args) -> Result<Value> {
    let doc = &app.engine.doc;
    doc.share(a.str("name").unwrap_or(""))?;
    doc.watch_shared();
    // (in the window what is made here is saved by itself when the person has said so in the settings)
    app.along(if app.prefs.read().is_some() { COMES } else { GOES });
    Ok(json!({"joined": doc.path(), "sharing": told(app), "note": "what others save comes in by itself, and what is made here goes to them a moment after it; what both changed at once waits for collab(op=refresh, prefer or resolve). Undo takes back your own steps and nobody else's. collab(op=leave) ends it"}))
}
/// What is made here is saved, what was locked is free, and nothing comes or goes by itself any more; the others go on.
pub(crate) fn leave(app: &App, c: &Ctx) -> Result<Value> {
    let doc = &app.engine.doc;
    let (s, path) = (shared(app)?, doc.path());
    if doc.dirty() {
        app.call(c, "project", json!({"op": "save"})).map_err(|e| anyhow!("{e:#}. You have not left: what you made is not with the others yet"))?;
    }
    let unlocked = s.unlock_all();
    app.along(0);
    Ok(json!({"left": path, "unlocked": unlocked, "others": s.present().iter().filter(|p| !p.me).count(), "note": "what you made is with the others. The film is still open here, and shared: project(op=close) closes it, collab(op=join) goes along again"}))
}
fn rows(l: &[Conflict]) -> Vec<Value> {
    l.iter().map(|c| json!({"key": key(c), "text": c.text})).collect()
}
/// What lost, as a state of the film: how it is had back.
pub(crate) fn kept(app: &App, file: &std::path::Path, whose: &str) -> Value {
    let id = versions::of_project(&app.project()).own.into_iter().find(|p| p.path == *file).map(|p| p.id);
    let back = id.clone().unwrap_or_else(|| file.display().to_string());
    json!({"whose": whose, "path": file, "version": id, "note": format!("what lost is kept as a state of the film, and no save turns it out: project(op=restore, path={back}) brings it back as a step, the panel History has it too")})
}
pub(crate) fn run(app: &App, a: &Args) -> Result<Value> {
    let doc = &app.engine.doc;
    Ok(match a.op() {
        "share" => {
            doc.share(a.str("name").unwrap_or(""))?;
            doc.watch_shared();
            let mut o = json!({"shared": doc.path(), "sharing": told(app), "note": "whoever opens this file with Pounce from now on has it open with you; it stays in this folder, which all of them see. What others save comes in with collab(op=refresh) and with every save; undo does not go behind it"});
            // (a folder that a service keeps in step is no storage that all of them see at once)
            if let Some(k) = doc.path().and_then(|p| pn_model::synced::keeper(&p)) {
                o["warning"] = json!(format!("{k} brings what is saved to the others when it comes to it: two may save at once, and locks are seen late. Copies that come of it: collab(op=cloud)"))
            }
            o
        }
        "unshare" => {
            doc.stop_sharing()?;
            app.along(0);
            json!({"shared": false})
        }
        "lock" => {
            let s = shared(app)?;
            let all = a.list("objects").iter().map(|v| thing(app, v)).collect::<Result<Vec<_>>>()?;
            ensure!(!all.is_empty(), "objects is required: bin:2, timeline:3, clip:12, media:7");
            let p = app.project();
            let mut got = vec![];
            for (t, name) in &all {
                if let Err(e) = s.lock(&p, t, name) {
                    // all of them or none
                    got.iter().for_each(|t| drop(s.unlock(&p, t)));
                    return Err(e);
                }
                got.push(t.clone());
            }
            let mut o = json!({"locked": all.iter().map(|(t, n)| json!({"object": format!("{}:{}", t.kind, t.id), "name": n})).collect::<Vec<_>>(), "note": "others cannot change them until collab(op=unlock), or until this session ends"});
            // (a lock decides nothing of what was made before it)
            if let Some(w) = doc.changed_on_disk() {
                o["saved_by_others"] = json!(w);
                o["warning"] = json!("others have saved since: what they have changed of it is not in here. collab(op=refresh) brings it in")
            }
            o
        }
        "unlock" => {
            let s = shared(app)?;
            let objects = a.list("objects");
            if objects.is_empty() {
                let n = s.unlock_all();
                return Ok(json!({"unlocked": n}));
            }
            let p = app.project();
            let mut n = 0;
            for v in &objects {
                let t = thing(app, v)?.0;
                ensure!(s.unlock(&p, &t), "{v} is not locked by this session");
                n += 1
            }
            json!({"unlocked": n})
        }
        "say" => {
            shared(app)?.say(a.str("note").unwrap_or(""));
            told(app)
        }
        _ => {
            let said = Decision::of(a, ["mine", "theirs"])?;
            // what others than this agent have made here and not saved is given up with their word
            let (me, word) = (pn_model::actor(), a.bool("discard") == Some(true));
            let asks: std::cell::RefCell<BTreeMap<String, Vec<String>>> = Default::default();
            let decide = |c: &Conflict| {
                let side = said.takes(c)?;
                if side == Side::Theirs && me.starts_with("agent:") && !word {
                    let who = doc.unsaved_by_others(&me, &c.object);
                    if !who.is_empty() {
                        asks.borrow_mut().insert(key(c), who);
                        return None;
                    }
                }
                Some(side)
            };
            shared(app)?;
            let before = doc.snapshot();
            let r = doc.refresh(&decide)?;
            if let Some((k, who)) = asks.borrow().first_key_value() {
                let more = asks.borrow().len() - 1;
                let what = if more > 0 { format!("{k} and {more} more") } else { k.clone() };
                bail!("{what} is the unsaved work of {}: it is given up for what others have saved with their word only; nothing was changed. discard=true says that they have given it (it is kept as a state of the film), mine keeps it", who.join(", "))
            }
            let mut o = json!({"changed": r.changed, "rev": doc.revision()});
            if !said.rest().is_empty() {
                o["no_conflict"] = json!(said.rest())
            }
            if !r.open.is_empty() {
                o["done"] = json!(false);
                o["conflicts"] = json!(rows(&r.open));
                o["note"] = json!("nothing was changed: you and others changed these. resolve={\"<key>\": \"mine\" | \"theirs\"} says which one holds, prefer=mine or theirs for all others");
            } else if r.changed {
                o["diff"] = diff::project(&before, &doc.snapshot());
                // (programs of custom nodes that others brought are from elsewhere)
                let code = crate::tools::comp_code::came_with(&before, &doc.snapshot());
                if !code.is_empty() {
                    o["code"] = json!(code)
                }
                o["settled"] = json!(r.settled.iter().map(|(c, s)| json!({"key": key(c), "holds": if *s == Side::Ours { "mine" } else { "theirs" }})).collect::<Vec<_>>());
                if !r.mended.is_empty() {
                    o["mended"] = json!(r.mended)
                }
                if !r.kept.is_empty() {
                    o["kept"] = json!(r.kept.iter().map(|(s, f)| kept(app, f, if *s == Side::Ours { "mine" } else { "theirs" })).collect::<Vec<_>>())
                }
            } else {
                o["note"] = json!("nobody has saved since")
            }
            o
        }
    })
}
