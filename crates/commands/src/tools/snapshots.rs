//! States that were given a name, in the project file; and copies of single timelines that are kept as they change.
use super::*;
use crate::steps::{apply, diff as delta};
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
/// What a snapshot holds: the project without its snapshots, its way home and what belongs to the session.
pub(super) fn content(p: &Project) -> Result<Value> {
    let mut v = pn_model::serialize::project_value(p)?;
    if let Some(o) = v.as_object_mut() {
        for k in ["snapshots", "handoffs", "ui"] {
            o.remove(k);
        }
    }
    Ok(v)
}
/// What a state is recognised by, whatever the order of its fields: a difference that is applied puts a new one at the end.
pub(super) fn hash(v: &Value) -> String {
    fn walk(v: &Value, h: u64) -> u64 {
        match v {
            Value::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort_unstable();
                keys.into_iter().fold(hash64(b"{", h), |h, k| walk(&o[k], hash64(k.as_bytes(), h)))
            }
            Value::Array(a) => a.iter().fold(hash64(format!("[{}", a.len()).as_bytes(), h), |h, x| walk(x, h)),
            x => hash64(x.to_string().as_bytes(), h),
        }
    }
    format!("{:016x}", walk(v, 0))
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
fn values(p: &Project) -> Result<Vec<Value>> {
    let mut out: Vec<Value> = vec![];
    for s in &p.snapshots {
        let mut d = Value::clone(&s.state);
        let v = match out.last() {
            None => d,
            Some(l) => {
                let mut v = l.clone();
                apply(&mut v, &mut d).with_context(|| format!("snapshot '{}' is damaged", s.name))?;
                v
            }
        };
        ensure!(hash(&v) == s.hash, "snapshot '{}' is damaged: it is not the state that was kept", s.name);
        out.push(v);
    }
    Ok(out)
}
/// Snapshots that cannot be read: (index, why). Those behind one that cannot be read cannot either.
pub(super) fn problems(p: &Project) -> Vec<(usize, String)> {
    let mut last: Option<Value> = None;
    for (i, s) in p.snapshots.iter().enumerate() {
        let mut d = Value::clone(&s.state);
        let v = match &last {
            None => Ok(d),
            Some(l) => {
                let mut v = l.clone();
                apply(&mut v, &mut d).map(|_| v)
            }
        };
        match v {
            Ok(v) if hash(&v) == s.hash => last = Some(v),
            _ => return vec![(i, format!("the snapshot '{}' is damaged: it is not the state that was kept", s.name))],
        }
    }
    vec![]
}
fn store(p: &mut Project, list: Vec<(Snapshot, Value)>) {
    let mut last: Option<Value> = None;
    p.snapshots = list
        .into_iter()
        .map(|(mut s, v)| {
            s.state = Arc::new(match &last {
                None => v.clone(),
                Some(l) => delta(l, &v),
            });
            last = Some(v);
            s
        })
        .collect();
}
/// The project with one more snapshot of itself.
pub(super) fn marked(p: &Project, name: &str) -> Result<Project> {
    let mut q = Project::clone(p);
    add(&mut q, name, "")?;
    Ok(q)
}
/// Snapshots of `from` (`come`) beside those of `p`, without some (`go`).
pub(super) fn joined(p: &mut Project, from: &Project, come: &std::collections::BTreeSet<String>, go: &std::collections::BTreeSet<String>) -> Result<()> {
    if come.is_empty() && !p.snapshots.iter().any(|s| go.contains(&s.uid)) {
        return Ok(());
    }
    let of = |p: &Project| -> Result<Vec<(Snapshot, Value)>> { Ok(p.snapshots.iter().cloned().zip(values(p)?).collect()) };
    let mut all: Vec<(Snapshot, Value)> = of(p)?.into_iter().filter(|(s, _)| !go.contains(&s.uid)).collect();
    all.extend(of(from)?.into_iter().filter(|(s, _)| come.contains(&s.uid)));
    all.sort_by_key(|(s, _)| s.at);
    // (two of one name are told apart)
    let mut seen = std::collections::BTreeSet::new();
    for (s, _) in &mut all {
        let name = s.name.clone();
        let mut n = 2;
        while !seen.insert(s.name.clone()) {
            s.name = format!("{name} {n}");
            n += 1
        }
    }
    store(p, all);
    Ok(())
}
/// Snapshots of `from` that `p` does not have.
pub(super) fn take_over(p: &mut Project, from: &Project) {
    p.snapshots = from.snapshots.clone();
}
fn add(p: &mut Project, name: &str, note: &str) -> Result<String> {
    let v = content(p)?;
    let state = match (p.snapshots.is_empty(), values(p)?.pop()) {
        (false, Some(l)) => delta(&l, &v),
        _ => v.clone(),
    };
    let uid = new_uuid()[..12].to_string();
    p.snapshots.push(Snapshot { uid: uid.clone(), name: name.into(), note: note.into(), author: pn_model::actor(), at: now(), hash: hash(&v), state: Arc::new(state) });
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
    let (i, _) = find(p, id)?;
    let v = values(p)?.swap_remove(i);
    project_of(v)
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "add" => {
            let name = a.need("name")?.trim().to_string();
            ensure!(!name.is_empty(), "a snapshot needs a name");
            ensure!(!p.snapshots.iter().any(|s| s.name == name), "there is a snapshot '{name}' already");
            let (id, info) = app.mutate(a, &format!("Snapshot {name}"), |p| add(p, &name, a.str("note").unwrap_or("")))?;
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
            q.name = format!("{} {}", p.name, s.name);
            q.sealed = p.sealed.clone();
            q.uuid = new_uuid();
            q.path = path.to_string_lossy().into_owned();
            let dir = path.parent().context("no folder")?;
            crate::files::put(app, a, &path, pn_model::serialize::project_bytes(&q, Some(dir))?.as_bytes())?;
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
            let (i, _) = find(&p, a.need("id")?)?;
            let (_, info) = app.mutate(a, "Change snapshot", |p| {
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
            let (i, s) = find(&p, a.need("id")?)?;
            let name = s.name.clone();
            let mut v = values(&p)?;
            let (_, info) = app.mutate(a, &format!("Remove snapshot {name}"), |p| {
                v.remove(i);
                let mut s = std::mem::take(&mut p.snapshots);
                s.remove(i);
                store(p, s.into_iter().zip(v).collect());
                Ok(())
            })?;
            with(info, json!({"removed": name}))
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
    let mut v: Value = serde_json::from_slice(bytes).ok()?;
    Some(["sequences", "media", "comps", "groups"].map(|k| v[k].take()))
}
/// Keeps a timeline as it is now, when it is another one than the newest copy that is there. The newest 40 stay.
pub(crate) fn keep(p: &Project, id: Id) -> Result<Option<std::path::PathBuf>> {
    let s = p.seq(id).with_context(|| format!("no timeline:{id}"))?;
    // (what was kept before it had a place, or under another one, comes along first)
    crate::versions::settle(p);
    let d = folder_of(p, id);
    std::fs::create_dir_all(&d)?;
    // what it needs to stand alone: itself, what is nested in it, the media
    let q = pn_engine::carry::package::only(p, &[id], true);
    let mut q = Project { queue: vec![], snapshots: vec![], handoffs: vec![], ui: Value::Null, ..q };
    q.active_sequence = id;
    q.name = s.name.clone();
    let bytes = pn_model::serialize::project_bytes(&q, None)?;
    let mut have = list(&d);
    if let Some((_, f)) = have.first() {
        if std::fs::read(f).is_ok_and(|b| brought_back(&b) == brought_back(bytes.as_bytes())) {
            return Ok(None);
        }
    }
    // two in one second are two, and the newest is the newest (the place of one that was turned out is free again)
    let at = now().max(have.first().map_or(0, |x| x.0 + 1));
    let f = d.join(format!("{at}.pounce"));
    write_atomic(&f, bytes.as_bytes())?;
    have.insert(0, (at, f.clone()));
    for (_, old) in have.iter().skip(40) {
        let _ = std::fs::remove_file(old);
    }
    Ok(Some(f))
}
/// Called now and then: keeps the timelines that changed since `before` and whose newest copy is ten minutes old.
pub fn keep_changed(before: &Project, p: &Project) {
    for (id, s) in &p.sequences {
        if before.sequences.get(id).is_some_and(|b| Arc::ptr_eq(b, s)) {
            continue;
        }
        let newest = list(&folder_of(p, *id)).first().map_or(0, |x| x.0);
        if newest + 600 <= now() {
            if let Err(e) = keep(p, *id) {
                logw!("backup", "timeline {}: {e:#}", s.name);
            }
        }
    }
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
