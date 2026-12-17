//! States that were given a name, in the project file; and copies of single timelines that are kept as they change.
use super::*;
use std::collections::HashMap;
pub(super) use pn_model::named::{content, hash};
use pn_model::named::{each, last, with_last, without};
use pn_model::{Snapshot, new_uuid};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "snapshot", title: "Snapshots", zh: "快照", core: false, ro: false, destr: true, idem: false, ops: &["add", "list", "restore", "branch", "compare", "set", "remove"],
            desc: "States of the project that were given a name; they are kept in the project file as differences. op=add(name, note?) ; list ; restore(id) makes that state the current one (one undoable step; the snapshots stay) ; branch(id, path) writes it as a project file of its own ; compare(id, with?: another snapshot, default the current state) what changed since ; set(id, name?, note?) ; remove(id). Timelines alone: timeline_backup.",
            schema: || obj(json!({"id": st("Snapshot id or name."), "with": st("Snapshot id or name."), "name": st("Name."), "note": st("Note."), "path": st("New project file."), "overwrite": boolean("Replace an existing file.")})), run }.into(),
        D { name: "timeline_backup", title: "Timeline backups", zh: "时间线备份", core: false, ro: false, destr: false, idem: false, ops: &["keep", "list", "restore"],
            desc: "Copies of single timelines, independent of the project's restore points; Pounce keeps one about every ten minutes while a timeline changes. op=keep(timeline?) now ; list(timeline?) newest first ; restore(path, timeline?) as a new timeline beside the one that is there, whose history goes on.",
            schema: || obj(json!({"timeline": tl_s(), "path": st("Backup, from op=list.")})), run: backup }.into(),
    ]
}
fn now() -> u64 {
    crate::versions::unix_now()
}
/// What a step of the history is recognised by: everything undo brings back. Not the file it is kept in, and what only this session knows.
/// `by_file`: in this history there are states that nobody named, which are called like their file.
pub(super) fn state_hash(p: &Project, by_file: bool) -> Result<String> {
    let mut v = pn_model::serialize::project_value(p)?;
    if let Some(o) = v.as_object_mut() {
        for k in ["uuid", "ui", "offline", "origins"] {
            o.remove(k);
        }
        if by_file && (unnamed(p) || p.name == file_stem(&p.path)) {
            o.remove("name");
        }
        for m in o.get_mut("media").and_then(|m| m.as_object_mut()).into_iter().flat_map(|m| m.values_mut()) {
            m.as_object_mut().and_then(|m| m.remove("offline"));
        }
        // (how things came to their places, as who gave their ids: an older version that saves the film drops it)
        for s in o.get_mut("sequences").and_then(|s| s.as_object_mut()).into_iter().flat_map(|s| s.values_mut()) {
            s.as_object_mut().and_then(|s| s.remove("rel"));
        }
    }
    Ok(hash(&v))
}
fn unnamed(p: &Project) -> bool {
    p.name.is_empty() || p.name == "Untitled"
}
/// States of the history that nobody named.
pub(super) fn named_by_file(doc: &Document) -> bool {
    doc.any_unnamed()
}
fn damaged(s: &Snapshot) -> String {
    format!("the snapshot '{}' is damaged: it is not the state that was kept", s.name)
}
/// Snapshots that cannot be read: (index, why). Those that rest on one that cannot be read cannot either.
pub(super) fn problems(p: &Project) -> Vec<(usize, String)> {
    each(&p.snapshots).iter().enumerate().filter(|x| x.1.is_none()).map(|(i, _)| (i, damaged(&p.snapshots[i]))).collect()
}
/// The project with one more snapshot of itself.
pub(super) fn marked(p: &Project, name: &str) -> Result<Project> {
    let mut q = Project::clone(p);
    add(&mut q, name, "")?;
    Ok(q)
}
/// The snapshot that `from` has behind all others (`marked`), behind those that there are by now.
pub(super) fn take_over(p: &mut Project, from: &Project) {
    p.snapshots = with_last(&p.snapshots, &from.snapshots);
}
/// (Nobody waits until all of the film is made values, nor until those that it has are read: `pn_model::states`.)
fn add(p: &mut Project, name: &str, note: &str) -> Result<String> {
    let uid = new_uuid()[..12].to_string();
    let (hash, state) = pn_model::states::later(p);
    p.snapshots.push(Snapshot { uid: uid.clone(), name: name.into(), note: note.into(), author: pn_model::actor(), at: now(), hash, state });
    Ok(uid)
}
fn find<'a>(p: &'a Project, id: &str) -> Result<(usize, &'a Snapshot)> {
    let hit = |f: &dyn Fn(&Snapshot) -> bool| p.snapshots.iter().position(f);
    let i = hit(&|s| s.uid == id).or_else(|| hit(&|s| s.name == id));
    i.map(|i| (i, &p.snapshots[i])).with_context(|| format!("no snapshot '{id}'. Snapshots: {}", p.snapshots.iter().map(|s| format!("{} ({})", s.name, s.uid)).collect::<Vec<_>>().join(", ")))
}
pub(super) fn project_of(v: Value) -> Result<Project> {
    let mut v = v;
    v["format"] = json!("pounce");
    pn_model::serialize::project_from_str(&v.to_string(), None)
}
/// The project as it was in a snapshot.
pub(super) fn state(p: &Project, id: &str) -> Result<Project> {
    let (i, s) = find(p, id)?;
    pn_model::named::film(p, last(&p.snapshots[..=i]).with_context(|| damaged(s))?)
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "add" => {
            let name = a.need("name")?.trim().to_string();
            ensure!(!name.is_empty(), "a snapshot needs a name");
            let one = |p: &mut Project| {
                ensure!(!p.snapshots.iter().any(|s| s.name == name), "there is a snapshot '{name}' already");
                add(p, &name, a.str("note").unwrap_or(""))
            };
            let (id, info) = app.mutate(a, &format!("Snapshot {name}"), one)?;
            if let Some(s) = app.project().snapshots.iter().find(|s| s.uid == id) {
                s.state.make_soon()
            }
            with(info, json!({"id": id, "name": name}))
        }
        "list" => {
            let size = |s: &Snapshot| s.state.to_string().len();
            json!({"snapshots": p.snapshots.iter().map(|s| json!({"id": s.uid, "name": s.name, "note": s.note, "author": s.author, "at_unix": s.at, "bytes": size(s)})).collect::<Vec<_>>()})
        }
        "restore" => {
            let (_, s) = find(&p, a.need("id")?)?;
            let (name, uid) = (s.name.clone(), s.uid.clone());
            let old = state(&p, &uid)?;
            app.engine.playback.pause();
            app.engine.source.pause();
            let restore = |q: &mut Project| {
                let (keep, home, ui) = (q.snapshots.clone(), q.handoffs.clone(), q.ui.clone());
                crate::versions::bring_back(q, old);
                (q.snapshots, q.handoffs, q.ui) = (keep, home, ui);
                Ok(())
            };
            let (_, info) = pn_model::fence::again(&p, || app.mutate(a, &format!("Restore {name}"), restore))?;
            with(info, json!({"restored": name}))
        }
        "branch" => {
            let (_, s) = find(&p, a.need("id")?)?;
            let path = super::project::project_path(a.need("path")?)?;
            let mut q = state(&p, &s.uid)?;
            // (the person's word about voices is as it is now in a film that comes of an older state: `pn_model::decisions`)
            q.consents = p.consents.clone();
            q.name = format!("{} {}", p.name, s.name);
            q.sealed = p.sealed.clone();
            q.uuid = new_uuid();
            q.path = path.to_string_lossy().into_owned();
            let dir = path.parent().context("no folder")?;
            let text = pn_model::serialize::project_bytes(&q, Some(dir))?;
            crate::files::put(app, a, &path, text.as_bytes())?;
            pn_model::older::note_written(&path, text.as_bytes(), q.next_id);
            json!({"saved": path, "name": q.name})
        }
        "compare" => {
            let x = state(&p, a.need("id")?)?;
            let y = match a.str("with") {
                Some(w) => state(&p, w)?,
                None => Project::clone(&p),
            };
            json!({"diff": diff::project(&x, &y)})
        }
        "set" => {
            let uid = find(&p, a.need("id")?)?.1.uid.clone();
            let (_, info) = app.mutate(a, "Change snapshot", |p| {
                // (which one of them it is by now)
                let (i, _) = find(p, &uid)?;
                if let Some(n) = a.str("name") {
                    ensure!(!n.trim().is_empty(), "a snapshot needs a name");
                    ensure!(!p.snapshots.iter().enumerate().any(|(k, s)| k != i && s.name == n.trim()), "there is a snapshot '{n}' already");
                    p.snapshots[i].name = n.trim().into();
                }
                if let Some(n) = a.str("note") {
                    p.snapshots[i].note = n.into();
                }
                Ok(())
            })?;
            info
        }
        _ => {
            let uid = find(&p, a.need("id")?)?.1.uid.clone();
            app.of_what_is(|| {
                // (what they hold is read while others can edit)
                let was = app.project();
                let (i, s) = find(&was, &uid)?;
                let name = s.name.clone();
                let made = without(&was.snapshots, i).with_context(|| damaged(&was.snapshots[i + 1]))?;
                pn_base::fault::step("read");
                let (_, info) = app.mutate(a, &format!("Remove snapshot {name}"), |p| {
                    // as it was read: what stands before it and the one behind it. What was named since stands behind those, and is not looked at
                    let n = (i + 2).min(was.snapshots.len());
                    crate::as_read(p.snapshots.len() >= n && p.snapshots.iter().zip(&was.snapshots[..n]).all(|(a, b)| a.uid == b.uid && a.state.same(&b.state)) && (n == i + 2 || p.snapshots.len() == n))?;
                    p.snapshots.remove(i);
                    if let (Some(s), Some(m)) = (p.snapshots.get_mut(i), made.get(i)) {
                        s.state = m.state.clone()
                    }
                    Ok(())
                })?;
                Ok(with(info, json!({"removed": name})))
            })?
        }
    }
    .into())
}
// ------------------------------------------------------------------ single timelines
fn folder_of(p: &Project, id: Id) -> std::path::PathBuf {
    crate::versions::home(p).join("Timelines").join(id.to_string())
}
/// What a copy gives back. (The rest of the project changes with every edit elsewhere, and is no reason for another copy.)
fn brought_back(bytes: &[u8]) -> Option<[Value; 4]> {
    // (of a project that is locked, what is in it)
    let mut v: Value = serde_json::from_str(&pn_model::sealed::read(std::str::from_utf8(bytes).ok()?)?).ok()?;
    Some(["sequences", "media", "comps", "groups"].map(|k| v[k].take()))
}
/// Keeps a timeline as it is now, when it is another one than the newest copy that is there. The newest 40 stay.
pub(crate) fn keep(p: &Project, id: Id) -> Result<Option<std::path::PathBuf>> {
    // (what was kept before it had a place, or under another one, comes along first)
    crate::versions::settle(p);
    let Some(c) = copy(p, id)? else { return Ok(None) };
    write_atomic(&c.f, c.bytes.as_bytes())?;
    Ok(Some(c.made()))
}
/// A copy of a timeline that is to be written: where, what, and the copies that are there.
struct Copy {
    f: std::path::PathBuf,
    at: u64,
    bytes: String,
    have: Vec<(u64, std::path::PathBuf)>,
}
impl Copy {
    /// It is written: the newest 40 stay.
    fn made(mut self) -> std::path::PathBuf {
        self.have.insert(0, (self.at, self.f.clone()));
        for (_, old) in self.have.iter().skip(40) {
            let _ = std::fs::remove_file(old);
        }
        self.f
    }
}
/// The copy of a timeline as it is now, to be written; None: the newest copy that is there is the same. What was kept before it had a place has come
/// along (`versions::settle`).
fn copy(p: &Project, id: Id) -> Result<Option<Copy>> {
    let name = p.sequences.glance(&id).map(|g| g.name).with_context(|| format!("no timeline:{id}"))?;
    let d = folder_of(p, id);
    std::fs::create_dir_all(&d)?;
    // what it needs to stand alone: itself, what is nested in it, the media. Of timelines that are not read (`timelines`), that is found of them read
    // apart, and they stay unread in the film; the copy has them as their text, which is what they are written read
    let apart;
    let of = match p.sequences.unread() {
        0 => p,
        _ => {
            apart = Project { sequences: p.sequences.detached(), ..p.clone() };
            &apart
        }
    };
    let mut q = pn_engine::carry::package::only(of, &[id], true);
    if !std::ptr::eq(of, p) {
        let keep: Vec<Id> = q.sequences.all_keys().copied().collect();
        q.sequences = p.sequences.clone();
        q.sequences.retain_ids(|k| keep.contains(k));
    }
    let mut q = Project { queue: vec![], snapshots: vec![], handoffs: vec![], ui: Value::Null, ..q };
    q.active_sequence = id;
    q.name = name;
    let bytes = pn_model::serialize::project_bytes(&q, None)?;
    let have = list(&d);
    if let Some((_, f)) = have.first() {
        // (one that cannot be read is not the same)
        if std::fs::read(f).ok().and_then(|b| brought_back(&b)).is_some_and(|b| Some(b) == brought_back(bytes.as_bytes())) {
            return Ok(None);
        }
    }
    // two in one second are two, and the newest is the newest (the place of one that was turned out is free again)
    let at = now().max(have.first().map_or(0, |x| x.0 + 1));
    Ok(Some(Copy { f: d.join(format!("{at}.pounce")), at, bytes, have }))
}
/// Called now and then: keeps the timelines that changed since `before` and whose newest copy is ten minutes old. A timeline that is not read yet
/// (`timelines`) is as its file has it and nothing changed it here: it is read for a copy only when it has none. The copies are written together, with
/// one flush of the drive for several (`write_own_together`: the first save of a film from elsewhere makes one of every timeline).
pub fn keep_changed(before: &Project, p: &ProjectRef) {
    let known = KNOWN.lock().take().and_then(|k| Some((k.p.upgrade().filter(|k| k.uuid == p.uuid && k.sealed == p.sealed)?, k.copies)));
    let mut copies = HashMap::new();
    // (one that is not read is not read for it: `keep`)
    let ids: Vec<Id> = p.sequences.all_keys().filter(|k| !p.sequences.same(k, &before.sequences) && (p.sequences.is_read(k) || list(&folder_of(p, **k)).is_empty())).copied().collect();
    let mut making = vec![];
    for id in &ids {
        let newest = list(&folder_of(p, *id)).into_iter().next();
        let there = newest.as_ref().and_then(|x| Copied::of(&x.1));
        // (it holds what the timeline was, and the timeline is what it was)
        if there.is_some() && known.as_ref().is_some_and(|(k, c)| c.get(id) == there.as_ref() && same(k, p, *id)) {
            copies.extend(there.map(|c| (*id, c)));
        } else if newest.as_ref().map_or(0, |x| x.0) + 600 <= now() {
            if making.is_empty() {
                // (what was kept before it had a place, or under another one, comes along first)
                crate::versions::settle(p);
            }
            making.push((*id, there, copy(p, *id)));
        }
    }
    let files: Vec<(&std::path::Path, &[u8])> = making.iter().filter_map(|m| m.2.as_ref().ok()?.as_ref()).map(|c| (c.f.as_path(), c.bytes.as_bytes())).collect();
    let mut written = write_own_together(&files).into_iter();
    for (id, there, c) in making {
        // (each that was to be written has what became of it, in its order)
        let c = match c {
            Ok(Some(c)) => written.next().map_or(Ok(None), |w| w.map(|_| Some(c))),
            c => c,
        };
        match c {
            Ok(None) => copies.extend(there.map(|c| (id, c))),
            Ok(Some(c)) => copies.extend(Copied::of(&c.made()).map(|c| (id, c))),
            Err(e) => logw!("backup", "timeline {}: {e:#}", p.sequences.glance(&id).map(|g| g.name).unwrap_or_default()),
        }
    }
    *KNOWN.lock() = Some(Known { p: Arc::downgrade(p), copies })
}
/// A copy, as it lies there.
#[derive(Clone, PartialEq)]
struct Copied {
    path: std::path::PathBuf,
    size: u64,
    written: Option<std::time::SystemTime>,
}
impl Copied {
    fn of(f: &std::path::Path) -> Option<Copied> {
        let m = std::fs::metadata(f).ok()?;
        Some(Copied { path: f.into(), size: m.len(), written: m.modified().ok() })
    }
}
/// **What has not changed is not compared again**: a film has many timelines, most are at a save what they were at the one before, and to find out that a copy is the same takes putting the timeline
/// together with all that it needs, and reading both. The state at the last save, and the copies that held then what their timelines are in it.
struct Known {
    p: std::sync::Weak<Project>,
    copies: HashMap<Id, Copied>,
}
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
/// Everything that a copy of the timeline gives back is the same object in both states (`brought_back`).
fn same(k: &Project, p: &Project, id: Id) -> bool {
    let one = |q: &Id| p.sequences.get(q).zip(k.sequences.get(q)).is_some_and(|(a, b)| Arc::ptr_eq(a, b));
    let comps = || p.comps.len() == k.comps.len() && p.comps.iter().zip(&k.comps).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(a.1, b.1));
    one(&id) && p.media.same(&k.media) && comps() && p.groups == k.groups && pn_engine::carry::needs::reached(p, &[id]).iter().all(one)
}
fn list(d: &std::path::Path) -> Vec<(u64, std::path::PathBuf)> {
    let mut v: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| Some((e.path().file_stem()?.to_str()?.parse().ok()?, e.path()))).collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v
}
fn backup(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "keep" => {
            let s = app.seq(a)?;
            match keep(&p, s.id)? {
                Some(f) => json!({"kept": f, "timeline": format!("timeline:{}", s.id)}),
                None => json!({"kept": Value::Null, "note": "the newest copy is the same"}),
            }
        }
        "list" => {
            let ids: Vec<Id> = if a.get("timeline").is_some() { vec![app.seq(a)?.id] } else { p.sequences.keys().copied().collect() };
            let one = |id: Id| list(&folder_of(&p, id)).into_iter().map(move |(at, f)| json!({"timeline": format!("timeline:{id}"), "at_unix": at, "path": f}));
            json!({"backups": ids.into_iter().flat_map(one).collect::<Vec<_>>()})
        }
        _ => {
            let path = abs_path(a.need("path")?);
            let root = crate::versions::home(&p).join("Timelines");
            ensure!(path.starts_with(&root), "{} is no backup of a timeline of this project; timeline_backup(op=list) shows them", path.display());
            let old = pn_model::serialize::load_project(&path)?;
            let s = old.active().cloned().context("the backup holds no timeline")?;
            let at = path.file_stem().and_then(|x| x.to_str()).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            let (id, info) = app.mutate(a, &format!("Restore timeline {}", s.name), |p| {
                // (what has its number here may be another thing by now)
                let (old, next) = pn_model::ways::as_here(p, &old);
                let s = old.active().cloned().context("the backup holds no timeline")?;
                p.come_back(next);
                // media and groups that were removed since come back; what is nested is the timeline that is here, if it is here
                for (id, m) in &old.media {
                    if !p.media.contains_key(id) && *id < p.next_id {
                        let mut m = MediaItem::clone(m);
                        if !p.bins.iter().any(|b| b.id == m.bin) {
                            m.bin = 0;
                        }
                        p.media.insert(*id, Arc::new(m));
                    }
                }
                for g in &old.groups {
                    if !p.groups.iter().any(|x| x.id == g.id) {
                        p.groups.push(g.clone());
                    }
                }
                for (id, g) in &old.comps {
                    if !p.comps.contains_key(id) && *id < p.next_id {
                        p.comps.insert(*id, g.clone());
                    }
                }
                let mut nested: Vec<SequenceRef> = old.sequences.values().filter(|x| x.id != s.id && !p.sequences.contains_key(&x.id)).cloned().collect();
                nested.sort_by_key(|x| x.id);
                for x in nested {
                    p.sequences.insert(x.id, x);
                }
                let mut n = Sequence::clone(&s);
                n.id = p.new_id();
                n.name = format!("{} {}", s.name, sys::local_time(at));
                if !p.bins.iter().any(|b| b.id == n.bin) {
                    n.bin = 0;
                }
                pn_model::merge::fresh(p, &mut n);
                let id = n.id;
                p.sequences.insert(id, Arc::new(n));
                Ok(id)
            })?;
            with(info, json!({"timeline": format!("timeline:{id}")}))
        }
    }
    .into())
}
