//! Several projects open at the same time, what is taken from one to another, and files that went their own ways: the operations of `project` for them.
use super::*;
use pn_model::merge3::{Conflict, Side};
use pn_model::ways;
use std::collections::BTreeSet;
use std::path::Path;

fn address(id: u64) -> String {
    format!("project:{id}")
}
/// All that are open, the one that is worked in first.
pub(super) fn list(app: &App) -> Value {
    let v: Vec<Value> = app.engine.doc.open_projects().into_iter().map(|x| {
        let mut o = json!({"id": address(x.id), "name": x.name, "path": x.path, "active": x.active, "unsaved": x.unsaved, "timelines": x.timelines, "media": x.media});
        if x.read_only {
            o["read_only"] = json!(true)
        }
        o
    }).collect();
    json!(v)
}
/// "project:3", its number, its file or its name.
fn named(app: &App, v: &str) -> Result<u64> {
    let all = app.engine.doc.open_projects();
    let there = || all.iter().map(|x| format!("{} '{}'", address(x.id), x.name)).collect::<Vec<_>>().join(", ");
    if let Some(n) = v.strip_prefix("project:").unwrap_or(v).trim().parse::<u64>().ok() {
        return all.iter().find(|x| x.id == n).map(|x| x.id).with_context(|| format!("no project with the id {n} is open. Open: {}", there()));
    }
    if v.contains('/') {
        return app.engine.doc.open_at(&abs_path(v)).with_context(|| format!("{v} is not open. Open: {}", there()));
    }
    match all.iter().filter(|x| x.name == v).map(|x| x.id).collect::<Vec<_>>()[..] {
        [one] => Ok(one),
        [] => bail!("no project '{v}' is open. Open: {}", there()),
        _ => bail!("several open projects are called '{v}': use the id. Open: {}", there()),
    }
}
/// What is in no file is kept on the disk before something else is worked in: it comes back with the project, and also when this process does not.
fn keep(app: &App) -> Result<()> {
    rolling::end(app);
    let doc = &app.engine.doc;
    if doc.dirty() && !doc.is_kept() {
        doc.autosave().with_context(|| format!("the unsaved changes of '{}' could not be kept, nothing was changed (project op=save or save_as saves them)", doc.snapshot().name))?;
    }
    Ok(())
}
fn left(app: &App) {
    app.engine.playback.pause();
    app.engine.source.pause();
    app.engine.frames.close_all();
}
/// `next` is opened beside what is open.
pub(super) fn beside(app: &App, next: pn_model::Ready) -> Result<()> {
    life::whole(|| {
        keep(app)?;
        left(app);
        app.met.lock().extend(app.engine.doc.path());
        app.engine.doc.open_beside(next);
        crate::bound::moved_on(&app.engine.doc);
        life::did(|| format!("'{}' was opened", app.engine.doc.snapshot().name));
        Ok(())
    })
}
pub(super) fn activate(app: &App, id: u64) -> Result<bool> {
    life::whole(|| {
        let doc = &app.engine.doc;
        if id == doc.opened() {
            return Ok(false);
        }
        keep(app)?;
        left(app);
        let done = doc.activate(id)?;
        crate::bound::moved_on(doc);
        life::did(|| format!("'{}' was activated", doc.snapshot().name));
        Ok(done)
    })
}
pub(super) fn activated(app: &App, a: &Args) -> Result<Value> {
    let id = named(app, a.need("id")?)?;
    let done = activate(app, id)?;
    let p = app.engine.doc.snapshot();
    let mut o = json!({"rev": app.engine.doc.revision(), "name": p.name, "path": p.path, "projects": list(app)});
    if !done {
        o["note"] = json!("this project was worked in already")
    }
    Ok(o)
}
/// One of several is closed. `None`: it is the only one, and an empty project takes its place.
pub(super) fn close(app: &App, a: &Args) -> Result<Option<Value>> {
    let doc = &app.engine.doc;
    let all = doc.open_projects();
    let id = match a.str("id") {
        Some(v) => named(app, v)?,
        None => doc.opened(),
    };
    if all.len() < 2 {
        return Ok(None);
    }
    let x = all.iter().find(|x| x.id == id).context("it was closed meanwhile")?.clone();
    let discard = a.bool("discard") == Some(true);
    let me = pn_model::actor();
    // what is thrown away is so by who made it
    let others = if me.starts_with("agent:") && id == doc.opened() { doc.unsaved_of_others(&me) } else { vec![] };
    ensure!(!discard || id == doc.opened(), "discard is for the project that is worked in: activate it first (project op=activate)");
    let given = if id == doc.opened() { crate::unsaved::given_up(app, a, "project(op=close)")? } else { None };
    if id == doc.opened() && !app.rehearsing(a) {
        doc.keep_undone()?
    }
    let mut o = json!({"closed": {"id": address(id), "name": x.name, "path": x.path}, "kept": given});
    life::whole(|| -> Result<()> {
        if id == doc.opened() {
            let thrown = discard && others.is_empty();
            if discard && !thrown {
                crate::value::warn(format!("not thrown away: it is also the work of {}. it is kept, see previous_autosaved_to", others.join(", ")))
            }
            if thrown {
                o["discarded_to"] = json!(doc.give_up()?)
            } else {
                keep(app)?
            }
            left(app);
            // the one that was worked in before
            doc.activate(all[1].id)?;
            crate::bound::moved_on(doc);
            let kept = doc.close_beside(id)?;
            o["previous_autosaved_to"] = json!(kept.filter(|_| !thrown));
        } else {
            o["previous_autosaved_to"] = json!(doc.close_beside(id)?)
        }
        // (a copy that is open has the same)
        if !doc.open_projects().iter().any(|p| p.uuid == x.uuid) {
            app.together.let_go(&x.uuid)
        }
        Ok(())
    })?;
    let p = doc.snapshot();
    o["rev"] = json!(doc.revision());
    (o["name"], o["path"], o["projects"]) = (json!(p.name), json!(p.path), list(app));
    Ok(Some(o))
}
// ------------------------------------------------------------------ from one to another
/// What is on the clipboard of the pool, with all that it needs, for another project.
pub(super) fn copy(app: &App, a: &Args) -> Result<Value> {
    let p = app.project();
    let items: Vec<String> = a.strings("ids");
    ensure!(!items.is_empty(), "'ids' is required: media, timelines, bins or compositions (media:7, timeline:3, bin:2)");
    let q = bins::some(&p, &items)?;
    let n = json!({"media": q.media.len(), "timelines": q.sequences.len(), "bins": q.bins.len(), "compositions": q.comps.len()});
    let content: Value = serde_json::from_str(&pn_model::serialize::project_bytes(&q, None)?)?;
    app.set_clipboard(json!({"pounce": "pool", "items": items, "project": p.uuid, "name": p.name, "content": content}));
    Ok(json!({"copied": items, "with_what_it_needs": n}))
}
pub(super) fn paste(app: &App, a: &Args) -> Result<Value> {
    let c = app.clipboard();
    let from = c["opened"].as_u64().filter(|_| c["pounce"] == "pool" && !c["content"].is_object());
    ensure!(c["pounce"] == "pool" && (c["content"].is_object() || from.is_some()), "nothing of a pool is on the clipboard: project(op=copy, ids) puts it there; clips of a timeline are pasted with edit(op=paste)");
    let q = match from {
        // (copied in the window: it is looked for where it was copied)
        Some(n) => {
            let p = app.engine.doc.project_open(n).context("the project that it was copied from is not open any more")?;
            let items: Vec<String> = c["items"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
            bins::some(&p, &items)?
        }
        None => pn_model::serialize::project_from_str(&c["content"].to_string(), None).context("the clipboard is damaged")?,
    };
    let p = app.project();
    let bin = a.get("bin").map(|v| media::place_of(&p, v)).transpose()?.unwrap_or(0);
    ensure!(p.bins.iter().find(|b| b.id == bin).is_none_or(|b| b.query.is_empty() && !b.trash), "it goes into an ordinary bin, not into a smart bin or the Trash");
    let told = bins::spaces_told(&q);
    let (r, info) = app.mutate(a, &format!("Paste from {}", c["name"].as_str().unwrap_or("another project")), |p| Ok(bins::take(p, q, bin).0))?;
    Ok(with(info, json!({
        "timelines": r.timelines.iter().map(|i| format!("timeline:{i}")).collect::<Vec<_>>(),
        "media": r.media_added.iter().map(|i| mid(*i)).collect::<Vec<_>>(),
        "media_shared": r.media_shared,
        "warnings": r.left_out.iter().map(|l| bins::left_out(l)).chain(told).collect::<Vec<_>>(),
    })))
}
// ------------------------------------------------------------------ back to what is saved
pub(super) fn revert(app: &App, a: &Args, reopen: impl FnOnce() -> Result<Value>) -> Result<Value> {
    let doc = &app.engine.doc;
    let path = doc.path().context("the project was never saved: there is nothing to go back to")?;
    let other = doc.changed_on_disk();
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"dry_run": true, "rev": doc.revision(), "unsaved": doc.dirty(), "from": path, "changed_on_disk": other}));
    }
    // (what others made here is given up with their word only, and kept as a state first)
    let given = crate::unsaved::given_up(app, a, "project(op=revert)")?;
    // (an agent does not go back over what others did: what is saved is put on top of it, as one step)
    let me = pn_model::actor();
    if other.is_none()
        && me.starts_with("agent:")
        && !doc.unsaved_of_others(&me).is_empty()
        && let Some(then) = doc.saved_state()
    {
        let info = project::state_as_a_step(app, a, "Revert to saved", then)?;
        left(app);
        return Ok(with(info, json!({"reverted_to": path, "state": snapshots::state_hash(&doc.snapshot(), snapshots::named_by_file(doc))?, "unsaved": doc.dirty(), "kept": given, "note": "what others did since it was saved stays in the history, below this step: history(op=undo) brings it back"})));
    }
    // what others have saved meanwhile is what is saved
    if other.is_none() {
        match doc.revert_to_saved(expected(a)) {
            Ok(went) => {
                left(app);
                let mut o = json!({"rev": doc.revision(), "reverted_to": path, "state": snapshots::state_hash(&doc.snapshot(), snapshots::named_by_file(doc))?, "unsaved": doc.dirty(), "kept": given});
                o["note"] = json!(if went { "history(op=redo) brings back what was taken away, until something else is done" } else { "nothing was changed since it was saved" });
                return Ok(o);
            }
            Err(e) if doc.reading() => return Err(e),
            Err(e) => logd!("project", "{e:#}"),
        }
    }
    let mut o = reopen()?;
    o["reverted_to"] = json!(path);
    o["kept"] = json!(given);
    o["state"] = json!(snapshots::state_hash(&doc.snapshot(), snapshots::named_by_file(doc))?);
    o["note"] = json!("the file was read again; what was not saved is in previous_autosaved_to");
    Ok(o)
}
// ------------------------------------------------------------------ locked with the keychain
/// Its file is written so that nobody reads it without its key, or as ever again.
pub(super) fn seal(app: &App, a: &Args) -> Result<Value> {
    let doc = &app.engine.doc;
    let path = doc.path().context("the project has no file yet: project(op=save_as) gives it one")?;
    let on = a.bool("on").unwrap_or(true);
    let was = doc.sealed();
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"dry_run": true, "sealed": was.is_some(), "would_be": on, "path": path}));
    }
    // who may know the code: the person whose project it is
    let person = !pn_model::actor().starts_with("agent:");
    let code = |c: String| if person { json!(c) } else { Value::Null };
    let key = match (on, &was) {
        (true, Some(id)) => return Ok(json!({"sealed": true, "key": &**id, "recovery": code(pn_model::sealed::recovery(id)?), "note": "it was locked already"})),
        (false, None) => return Ok(json!({"sealed": false, "note": "it was not locked"})),
        (true, None) => Some(pn_model::sealed::new_key(&doc.snapshot().name)?),
        (false, Some(_)) => None,
    };
    doc.set_sealed(key.as_ref().map(|k| k.0.as_str()))?;
    if let Err(e) = doc.save(None) {
        doc.set_sealed(was.as_deref())?;
        return Err(e.context("it was not saved, and is as it was"));
    }
    let Some((id, c)) = key else { return Ok(json!({"sealed": false, "path": path})) };
    crate::audit::seal(&doc.snapshot());
    // what was kept of it before is locked as well
    let (locked, left) = versions::lock(&doc.snapshot(), &id);
    app.recent.no_picture(&path.to_string_lossy());
    let mut o = json!({"sealed": true, "path": path, "key": id, "recovery": code(c), "locked_too": locked, "note": "its file, its older states, the copies of its timelines, its unsaved work and the log of calls are encrypted, those of before too; the key is in the keychain of this Mac. Keep the recovery code: without it nobody opens the project where that keychain is not. Where the project and its media lie Pounce still knows; what was rendered, packed or saved elsewhere is as it was"});
    if !left.is_empty() {
        o["plain_states"] = json!(left.len());
        o["plain"] = json!(left.iter().take(20).collect::<Vec<_>>());
        crate::value::warn(format!("{} of what was kept of the project before it was locked could not be encrypted, and can be read: {}", left.len(), left.iter().take(5).map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ")));
    }
    if !person {
        crate::value::warn("the recovery code is shown to the person only (project op=seal in the window or at the command line)".into());
    }
    Ok(o)
}
// ------------------------------------------------------------------ files that went their own ways
/// Who decides a conflict: what was said of it, of its object, of all.
pub(crate) struct Decision {
    some: std::collections::BTreeMap<String, Side>,
    all: Option<Side>,
    used: std::cell::RefCell<BTreeSet<String>>,
}
impl Decision {
    /// `words`: what the two sides are called.
    pub(crate) fn of(a: &Args, words: [&str; 2]) -> Result<Decision> {
        let side = |v: &Value, of: &str| match v.as_str() {
            Some(x) if x == words[0] => Ok(Side::Ours),
            Some(x) if x == words[1] => Ok(Side::Theirs),
            _ => bail!("{of}: {v} is neither \"{}\" nor \"{}\"", words[0], words[1]),
        };
        let all = a.get("prefer").map(|v| side(v, "prefer")).transpose()?;
        let mut some = std::collections::BTreeMap::new();
        for (k, v) in a.get("resolve").and_then(Value::as_object).into_iter().flatten() {
            some.insert(k.clone(), side(v, &format!("resolve {k}"))?);
        }
        Ok(Decision { some, all, used: Default::default() })
    }
    pub(crate) fn takes(&self, c: &Conflict) -> Option<Side> {
        for k in [key(c), c.object.clone()] {
            if let Some(s) = self.some.get(&k) {
                self.used.borrow_mut().insert(k);
                return Some(*s);
            }
        }
        self.all
    }
    /// What was said of things that are in no conflict.
    pub(crate) fn rest(&self) -> Vec<&str> {
        let used = self.used.borrow();
        self.some.keys().filter(|k| !used.contains(*k)).map(|k| k.as_str()).collect()
    }
    fn whole(&self) -> Result<()> {
        let rest = self.rest();
        ensure!(rest.is_empty(), "resolve: nothing conflicts at {}; without resolve the conflicts are listed with their keys", rest.join(", "));
        Ok(())
    }
}
pub(crate) fn key(c: &Conflict) -> String {
    if c.field.is_empty() { c.object.clone() } else { format!("{}.{}", c.object, c.field) }
}
fn rows(l: &[Conflict]) -> Vec<Value> {
    l.iter().map(|c| json!({"key": key(c), "object": c.object, "field": c.field, "text": c.text})).collect()
}
/// What becomes of them: what is common, and the two.
pub(crate) fn joined(base: &Project, ours: &Project, theirs: &Project, decide: &dyn Fn(&Conflict) -> Option<Side>) -> Result<ways::Joined> {
    ways::join(base, ours, theirs, decide)
}
pub(super) fn merge(app: &App, a: &Args) -> Result<Value> {
    let state = |k: &str| -> Result<Project> { super::differ::project(app, a.need(k)?) };
    let (base, theirs) = (state("base")?, state("b")?);
    let said = Decision::of(a, ["a", "b"])?;
    let into_file = a.str("a").is_some_and(|x| x != "now");
    let decide = |c: &Conflict| said.takes(c);
    // (into what is open: what others made here and did not save loses with their word only)
    let me = pn_model::actor();
    if !into_file && me.starts_with("agent:") && a.bool("discard") != Some(true) && !app.engine.doc.unsaved_of_others(&me).is_empty() {
        let lost = std::cell::RefCell::new(vec![]);
        let _ = joined(&base, &app.project(), &theirs, &|c| said.takes(c).inspect(|s| if *s == Side::Theirs { lost.borrow_mut().push(c.clone()) }));
        let asks: std::collections::BTreeMap<String, Vec<String>> = lost.into_inner().iter().filter_map(|c| Some((key(c), Some(app.engine.doc.unsaved_by_others(&me, &c.object)).filter(|w| !w.is_empty())?))).collect();
        if let Some((k, who)) = asks.first_key_value() {
            let what = if asks.len() > 1 { format!("{k} and {} more", asks.len() - 1) } else { k.clone() };
            bail!("{what} is the unsaved work of {}: b takes its place with their word only; nothing was changed. discard=true says that they have given it (it is kept as a state of the film), a keeps it", who.join(", "))
        }
    }
    ensure!(into_file || a.get("path").is_none(), "path is for two files: what comes of them is written there (a=<file>); without a it is an undo step of this project");
    let told = |j: &ways::Joined| json!({"settled": j.settled.iter().map(|(c, s)| json!({"key": key(c), "taken": if *s == Side::Ours { "a" } else { "b" }, "text": c.text})).collect::<Vec<_>>(), "mended": j.mended, "renumbered": j.numbers.len()});
    let open = |l: &[Conflict]| json!({"merged": false, "conflicts": rows(l), "note": "nothing was changed: both changed these things. resolve={\"<key>\": \"a\" | \"b\"} or {\"clip:12\": \"b\"} says which one holds, prefer=\"a\" or \"b\" for all others"});
    if into_file {
        let ours = state("a")?;
        let j = joined(&base, &ours, &theirs, &decide)?;
        said.whole()?;
        if !j.open.is_empty() {
            return Ok(open(&j.open));
        }
        let path = project_path(a.need("path")?)?;
        if a.bool("dry_run") != Some(true) {
            ensure!(!path.exists() || a.bool("overwrite") == Some(true), "{} exists: overwrite=true replaces it", path.display());
            if let Some(why) = pn_model::guard::never(&ours, &path) {
                bail!("cannot write {}: {why}; choose another place", path.display())
            }
            let mut p = j.p.clone();
            p.path = path.to_string_lossy().into_owned();
            p.uuid = pn_model::doc::new_uuid();
            if let Some(h) = pn_model::lock::holder(&path) {
                bail!("{} is open in {h}; nothing was written. choose another name", path.display())
            }
            ensure!(app.engine.doc.open_at(&path).is_none(), "{} is open here; nothing was written. choose another name", path.display());
            // (what is replaced, one of the two perhaps, is among its states first)
            pn_model::serialize::prepare(&p, &path, pn_base::Taken::Replace)?.commit(true)?;
            app.met.lock().insert(path.clone());
        }
        return Ok(with(told(&j), json!({"merged": true, "path": path})));
    }
    let was = app.project();
    let found = std::cell::RefCell::new(None);
    let r = app.mutate(a, "Merge", |p| {
        let j = joined(&base, p, &theirs, &decide)?;
        said.whole()?;
        if !j.open.is_empty() {
            *found.borrow_mut() = Some(j.open);
            bail!("conflicts")
        }
        let (path, uuid) = (p.path.clone(), p.uuid.clone());
        *p = j.p.clone();
        (p.path, p.uuid) = (path, uuid);
        let lost = |side: Side| j.settled.iter().any(|x| x.1 != side);
        Ok((told(&j), lost(Side::Ours), lost(Side::Theirs)))
    });
    match (found.into_inner(), r) {
        (Some(l), _) => Ok(open(&l)),
        (None, Ok(((mut o, ours, others), info))) => {
            // what lost is a state of the film (undo brings back what it was here, and the other file is as it was)
            let mut kept = vec![];
            for (lost, p, whose) in [(ours, &*was, "a"), (others, &theirs, "b")] {
                if !lost || app.rehearsing(a) || app.engine.doc.path().is_none() {
                    continue;
                }
                match app.engine.doc.keep_state(p) {
                    Ok(f) => kept.push(crate::sharing::kept(app, &f, whose)),
                    Err(e) => crate::value::warn(format!("what lost of {whose} could not be kept as a state of the film: {e:#}")),
                }
            }
            if !kept.is_empty() {
                o["kept"] = json!(kept)
            }
            // (programs of custom nodes that came with it are from elsewhere)
            let code = super::comp_code::came_with(&was, &app.project());
            if !code.is_empty() {
                o["code"] = json!(code)
            }
            Ok(with(with(info, o), json!({"merged": true})))
        }
        (None, Err(e)) => Err(e),
    }
}
fn project_path(s: &str) -> Result<std::path::PathBuf> {
    super::project::project_path(s)
}
/// Whether a file that is opened is one that is open here: then that one is worked in.
pub(super) fn open_here(app: &App, path: &Path) -> Option<u64> {
    app.engine.doc.open_at(path)
}
