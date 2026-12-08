//! Projects on disk: libraries (folders that hold projects), what is in them, moving and copying with checksums, backup and check.
use super::*;
use pn_engine::carry::clean;
use pn_engine::hash::{Sum, Verify};
use pn_engine::walk::{Limits, walk};
use pn_model::saves::Moving;
use pn_render::{Plan, RenderOpts};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const TRASH: &str = ".Removed";
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "project_manager", title: "Projects and libraries", zh: "项目与项目库", core: false, ro: false, destr: true, idem: false, ops: &["list", "info", "picture", "rename", "duplicate", "move", "copy", "folder", "trash", "restore", "library_add", "library_list", "library_remove", "library_check", "library_backup", "library_restore"],
            desc: "Projects on disk. Libraries are folders that hold projects. op=library_add(path, name?) ; library_list ; library_remove(name) forgets the library, its files stay ; list(library?, text?, sort=name|modified|size|timelines|duration, removed?) with sizes, timelines, media, missing media ; info(path) one project with its timelines ; picture(path, frame?, width?) what it looks like, without opening it: its active timeline where it was left ; rename(path, name) ; duplicate(path, name?) with an identity of its own ; move / copy(path, to: library or folder) compared by checksum, media stay where they are and are found from the new place ; folder(to, name) ; trash(path) moves it into the library's trash, restore(path) takes it out again ; library_check(library) reads every project and says what is wrong ; library_backup(library, to new folder) copies it with a list of checksums ; library_restore(path, to new folder) brings a backup back and compares. The project that is open is not renamed, moved or removed (project op=save_as).",
            schema: || obj(json!({"path": st("Project file (or backup folder)."), "to": st("Library name or folder."), "name": st("Name."), "library": st("Library name."), "text": st("Filter by name."), "sort": en(&["name", "modified", "size", "timelines", "duration"], "Order."), "removed": boolean("list: what is in the trash."), "frame": int("picture: frame of its timeline, from 0."), "width": int("picture: width (default 640)."), "limit": int("Most entries (default 200).")})), run }.into(),
    ]
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Library {
    name: String,
    path: PathBuf,
}
fn file() -> PathBuf {
    support_dir().join("Libraries.json")
}
static WRITING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
fn libraries() -> Result<Vec<Library>> {
    match std::fs::read(file()) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", file().display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
fn change<R>(f: impl FnOnce(&mut Vec<Library>) -> Result<R>) -> Result<R> {
    let _one = WRITING.lock();
    let mut v = libraries()?;
    let r = f(&mut v)?;
    write_atomic(&file(), serde_json::to_string_pretty(&v)?.as_bytes())?;
    Ok(r)
}
fn library(name: &str) -> Result<Library> {
    let v = libraries()?;
    v.iter().find(|l| l.name == name).cloned().with_context(|| format!("no library '{name}'. Libraries: {}", v.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(", ")))
}
/// A library by its name, or a folder.
fn place(to: &str) -> Result<PathBuf> {
    if let Some(l) = libraries()?.into_iter().find(|l| l.name == to) {
        return Ok(l.path);
    }
    let d = abs_path(to);
    ensure!(d.is_dir(), "'{to}' is neither a library nor a folder");
    Ok(d)
}
/// What is known about a project without opening it. Kept by name, size and date.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Card {
    bytes: u64,
    modified_ns: u128,
    name: String,
    timelines: usize,
    media: usize,
    clips: usize,
    /// Of the active timeline, seconds.
    duration: f64,
    size: [u32; 2],
    rate: String,
    problem: String,
}
fn cards_file() -> PathBuf {
    cache_dir().join("projects.json")
}
fn card(p: &Path, kept: &mut BTreeMap<String, Card>) -> Card {
    let m = std::fs::metadata(p);
    let bytes = m.as_ref().map_or(0, |m| m.len());
    let modified_ns = m.and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let key = p.to_string_lossy().into_owned();
    if let Some(c) = kept.get(&key).filter(|c| (c.bytes, c.modified_ns) == (bytes, modified_ns)) {
        return c.clone();
    }
    let base = Card { bytes, modified_ns, ..Default::default() };
    let c = match pn_base::bounded::text(p, pn_base::bounded::PROJECT).map_err(AnyError::from).and_then(|s| pn_model::serialize::project_unrepaired(&s, p.parent())) {
        Err(e) => Card { problem: format!("{e:#}"), name: file_stem(&key).into(), ..base },
        Ok(q) => {
            let s = q.active();
            let unnamed = q.name.is_empty() || q.name == "Untitled";
            Card {
                name: if unnamed { file_stem(&key).into() } else { q.name.clone() },
                timelines: q.sequences.len(),
                media: q.media.len(),
                clips: q.sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum(),
                duration: s.map_or(0.0, |s| (s.duration().secs() * 1e3).round() / 1e3),
                size: s.map_or([q.default_w, q.default_h], |s| [s.width, s.height]),
                rate: s.map_or(q.default_rate, |s| s.rate).to_string(),
                ..base
            }
        }
    };
    kept.insert(key, c.clone());
    c
}
/// Project files below a folder; what could not be looked into.
fn projects(root: &Path, removed: bool, c: &Ctx) -> (Vec<PathBuf>, Vec<(String, String)>) {
    let at = if removed { root.join(TRASH) } else { root.to_path_buf() };
    if removed && !at.is_dir() {
        return (vec![], vec![]);
    }
    let w = walk(&at, Limits { depth: 12, files: 200_000 }, &|_| true, c.cancelled);
    (w.found.into_iter().map(|f| f.path).filter(|p| p.extension().is_some_and(|x| x == "pounce")).collect(), w.missed)
}
fn unix(ns: u128) -> u64 {
    (ns / 1_000_000_000) as u64
}
fn shown(p: &Path, c: &Card, library: &str) -> Value {
    let mut o = json!({"path": p, "name": c.name, "bytes": c.bytes, "modified_unix": unix(c.modified_ns), "timelines": c.timelines, "media": c.media, "clips": c.clips, "duration_s": c.duration, "size": c.size, "rate": c.rate});
    if !library.is_empty() {
        o["library"] = json!(library);
    }
    if !c.problem.is_empty() {
        o["problem"] = json!(c.problem);
    }
    o
}
/// Not the one that is open: its file belongs to the document.
fn closed(app: &App, p: &Path, what: &str) -> Result<()> {
    let open = app.engine.doc.snapshot().path.clone();
    ensure!(open.is_empty() || Path::new(&open) != p, "{} is open: {what} it with project(op=save_as) or after opening another one", p.display());
    Ok(())
}
/// Nobody's word moves, renames or removes what is Pounce's own or a camera's, but for the person's in the window.
fn going(app: &App, p: &Path) -> Result<()> {
    match crate::files::fixed(app, p) {
        Some(why) => bail!("cannot move, rename or remove {}: {why}. Nothing was done", p.display()),
        None if DRY.get() => Ok(()),
        None => crate::rights::may_go(app, p),
    }
}
/// The states beside a project go where it goes, never over anything, and know it there (`saves::Moving`, from before it was moved). The folder of earlier
/// versions may be shared by several projects: those of this one are copied, the folder stays.
fn states_along(m: Option<Moving>, from: &Path, to: &Path) {
    use pn_model::serialize::shared_saves_of;
    let copy = |a: &Path, b: &Path, which: &dyn Fn(&Path) -> bool| {
        for f in std::fs::read_dir(a).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|e| e == "pounce") && which(f)) {
            let to = |name| b.join(name);
            let r = pn_base::ground::folder(b).map_err(AnyError::from).and_then(|_| {
                let at = to(f.file_name().context("no name")?);
                write_output(&at, &pn_base::bounded::read(&f, pn_base::bounded::PROJECT)?, Taken::Fail)?;
                // (what Pounce noted of a state's bytes goes with them: `pn_model::older::writer`)
                pn_model::older::note_along(&f, &at);
                Ok(())
            });
            if let Err(e) = r {
                logw!("project", "{}: {e:#}", f.display())
            }
        }
    };
    // (another volume: copied; what was there stays)
    if let Some(m) = m {
        m.done(to, &|a, b| copy(a, b, &|_| true))
    }
    let (a, b) = (shared_saves_of(from), shared_saves_of(to));
    if let (true, Some((uuid, _))) = (a.is_dir() && a != b, crate::versions::identity(to)) {
        copy(&a, &b, &|f| crate::versions::identity(f).is_some_and(|i| i.0 == uuid))
    }
}
fn project_file(a: &Args) -> Result<PathBuf> {
    let p = abs_path(a.need("path")?);
    ensure!(p.is_file(), "{} is not there", p.display());
    ensure!(p.extension().is_some_and(|x| x == "pounce"), "{} is not a project file", p.display());
    Ok(p)
}
fn free(dir: &Path, stem: &str) -> Result<PathBuf> {
    let f = dir.join(format!("{stem}.pounce"));
    (1..10_000).map(|n| if n == 1 { f.clone() } else { output::numbered(&f, n) }).find(|f| std::fs::symlink_metadata(f).is_err()).context("no free name")
}
/// Where a project goes that is removed: into the trash of the library it is in, else of its folder.
fn removed_at(p: &Path) -> Result<PathBuf> {
    let root = libraries()?.into_iter().map(|l| l.path).filter(|l| p.starts_with(l)).max_by_key(|l| l.components().count()).or_else(|| p.parent().map(Path::to_path_buf)).context("no folder")?;
    let rel = p.strip_prefix(&root)?.parent().map(Path::to_path_buf).unwrap_or_default();
    free(&root.join(TRASH).join(rel), file_stem(&p.to_string_lossy()))
}
/// Writes a project to a new place; media are named relative to it there. The checksum of what was written is read back.
fn put(app: &App, q: &Project, to: &Path) -> Result<String> {
    crate::files::allowed(app, to, false)?;
    let dir = to.parent().context("no folder")?;
    let text = pn_model::serialize::project_bytes(q, Some(dir))?;
    write_output(to, text.as_bytes(), Taken::Fail)?;
    // (as every film that Pounce writes: what 0.4.x makes in it later is known, `pn_model::older::writer`)
    pn_model::older::note_written(to, text.as_bytes(), q.next_id);
    let back = std::fs::read(to)?;
    ensure!(back == text.as_bytes(), "{} is not what was written", to.display());
    Ok(sum(&back))
}
fn sum(b: &[u8]) -> String {
    let mut s = Sum::new(Verify::Xxh64);
    s.update(b);
    s.hex()
}
/// The content of two project files is the same, wherever they lie.
fn same(a: &Project, b: &Project) -> bool {
    let plain = |p: &Project| {
        let mut p = p.clone();
        (p.path, p.uuid, p.name) = Default::default();
        p.media.values_mut().for_each(|m| Arc::make_mut(m).offline = false);
        p
    };
    plain(a) == plain(b)
}
/// Whose word the hooks of its jobs are goes with a film that Pounce writes elsewhere.
fn hooks_along(app: &App, was: Option<&Project>, to: &Path) {
    if let (Some(was), Ok(now)) = (was, pn_model::serialize::load_project(to)) {
        super::render_carried(app, was, &now)
    }
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    Ok(match a.op() {
        "library_add" => {
            let path = abs_path(a.need("path")?);
            ensure!(path.is_dir(), "{} is no folder", path.display());
            let name = a.str("name").map(str::to_string).unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            ensure!(!name.trim().is_empty(), "a library needs a name");
            change(|v| {
                ensure!(!v.iter().any(|l| l.name == name), "there is a library '{name}' already");
                ensure!(!v.iter().any(|l| l.path == path), "{} is a library already", path.display());
                v.push(Library { name: name.clone(), path: path.clone() });
                Ok(())
            })?;
            json!({"added": name, "path": path})
        }
        "library_list" => json!({"libraries": libraries()?.iter().map(|l| json!({"name": l.name, "path": l.path, "there": l.path.is_dir(), "free_bytes": sys::free_space(&l.path)})).collect::<Vec<_>>()}),
        "library_remove" => {
            let name = a.need("name").or_else(|_| a.need("library"))?.to_string();
            library(&name)?;
            change(|v| {
                v.retain(|l| l.name != name);
                Ok(())
            })?;
            json!({"forgotten": name, "note": "the files stay where they are"})
        }
        "list" => list(a, c)?,
        "info" => {
            let p = project_file(a)?;
            let q = pn_model::serialize::load_project(&p)?;
            json!({"path": p, "name": q.name, "bytes": std::fs::metadata(&p)?.len(), "timelines": q.sequences.values().map(|s| json!({"id": format!("timeline:{}", s.id), "name": s.name, "duration_s": (s.duration().secs() * 1e3).round() / 1e3, "size": [s.width, s.height], "rate": s.rate, "clips": s.tracks().map(|t| t.clips.len()).sum::<usize>()})).collect::<Vec<_>>(), "media": q.media.len(), "offline_media": q.media.values().filter(|m| m.offline).count(), "snapshots": q.snapshots.len(), "notes": q.notes})
        }
        "picture" => {
            let p = project_file(a)?;
            let (q, s, left) = crate::recent::shown(&p)?;
            let t = a.i64("frame").map_or(left, |f| s.rate.from_frame(f));
            ensure!((Time::ZERO..s.duration()).contains(&t), "frame {} is not on {}: it has {} frames", s.rate.to_frame(t), s.name, s.frame_count());
            let (w, h) = crate::part::fit(&s, a.i64("width").unwrap_or(640) as u32, 2160);
            let opts = RenderOpts { output: Some("srgb".into()), peak_nits: Some(100.0), ..RenderOpts::new(w, h) };
            let pic = app.engine.picture(&Plan::build(&q, &s, t, &opts))?;
            let mut o = json!({"path": p, "name": q.name, "timeline": s.name, "at": s.rate.timecode(s.rate.to_frame_round(t + s.start_tc), s.drop_frame), "frame": s.rate.to_frame(t), "size": [w, h]});
            if let Err(e) = pic.whole() {
                o["lacks"] = json!(format!("{e:#}"));
            }
            let bytes = pn_media::encode_image(&pic.image, pn_media::ImageFormat::Jpeg, 0.86)?;
            return Ok(Out { json: o, images: vec![Image { bytes, mime: "image/jpeg", label: "project".into() }] });
        }
        "rename" => {
            let p = project_file(a)?;
            closed(app, &p, "rename")?;
            let name = a.need("name")?.trim().to_string();
            ensure!(!name.is_empty(), "'name' is empty");
            let to = p.with_file_name(format!("{}.pounce", clean(&name)));
            going(app, &p)?;
            if DRY.get() {
                ensure!(to == p || std::fs::symlink_metadata(&to).is_err(), "{} is there already", to.display());
                return Ok(json!({"would_rename": p, "to": to, "name": name}).into());
            }
            let along = Moving::of(&p);
            let was = pn_model::serialize::load_project(&p).ok();
            if to != p {
                sys::rename_new(&p, &to).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { anyhow!("{} is there already", to.display()) } else { anyhow!("{}: {}", p.display(), pn_engine::walk::why(&e)) })?;
            }
            let named = || -> Result<bool> {
                let there = Seen::of(&to);
                let mut q = pn_model::serialize::load_project(&to)?;
                // (what was repaired when it was read is nobody's word to write: a damaged file stays as it is, byte for byte)
                let whole = q.foreign.repairs().is_empty();
                if whole && q.name != name && q.name != "Untitled" && !q.name.is_empty() {
                    q.name = name.clone();
                    let text = pn_model::serialize::project_bytes(&q, to.parent())?;
                    write_output(&to, text.as_bytes(), Taken::OnlyOrFail(there))?;
                    pn_model::older::note_written(&to, text.as_bytes(), q.next_id);
                }
                Ok(whole)
            };
            let r = named();
            states_along(along, &p, &to);
            let whole = r?;
            hooks_along(app, was.as_ref(), &to);
            app.recent.moved(&p.to_string_lossy(), &to.to_string_lossy());
            let mut o = json!({"renamed": to, "from": p, "name": name});
            if !whole {
                o["note"] = json!("the project is damaged: only its file has the new name, nothing in it was changed. Opening it repairs it");
            }
            o
        }
        "duplicate" => {
            let p = project_file(a)?;
            let mut q = pn_model::serialize::load_project(&p)?;
            let dir = p.parent().context("no folder")?;
            let to = match a.str("name") {
                Some(n) => dir.join(format!("{}.pounce", clean(n))),
                None => free(dir, &format!("{} copy", file_stem(&p.to_string_lossy())))?,
            };
            q.uuid = pn_model::new_uuid();
            if let Some(n) = a.str("name") {
                q.name = n.into();
            }
            q.path = to.to_string_lossy().into_owned();
            put(app, &q, &to)?;
            hooks_along(app, pn_model::serialize::load_project(&p).ok().as_ref(), &to);
            json!({"duplicate": to})
        }
        op @ ("move" | "copy") => {
            let p = project_file(a)?;
            let moving = op == "move";
            if moving {
                closed(app, &p, "move")?;
                going(app, &p)?;
            }
            let dir = place(a.need("to")?)?;
            let to = dir.join(p.file_name().context("no name")?);
            ensure!(to != p, "it is there already");
            if DRY.get() {
                crate::files::allowed(app, &to, false)?;
                return Ok(json!({"would_move": p, "to": to}).into());
            }
            let there = Seen::of(&p);
            let before = pn_base::bounded::read(&p, pn_base::bounded::PROJECT)?;
            let mut q = pn_model::serialize::load_project(&p)?;
            if !moving {
                q.uuid = pn_model::new_uuid();
            }
            put(app, &q, &to)?;
            let back = pn_model::serialize::load_project(&to)?;
            // (what was written is whole, and says nothing of what was repaired)
            let whole = q.foreign.repairs().is_empty();
            if !whole {
                q.foreign = back.foreign.clone()
            }
            if !same(&q, &back) {
                output::unmake(&to);
                bail!("the project in {} is not the same; nothing was changed", dir.display());
            }
            hooks_along(app, pn_model::serialize::load_project(&p).ok().as_ref(), &to);
            let mut o = json!({(if moving { "moved" } else { "copied" }): to, "from": p, "offline_media": back.media.values().filter(|m| m.offline).count(), "was_offline": q.media.values().filter(|m| m.offline).count()});
            if moving {
                ensure!(pn_base::bounded::read(&p, pn_base::bounded::PROJECT)? == before, "{} changed meanwhile; it was copied, not moved", p.display());
                let along = Moving::of(&p);
                let stays = || format!("it was copied to {}, but {} cannot be removed", to.display(), p.display());
                if whole {
                    let gone = there.map_or(Ok(false), |t| t.remove_exactly(&p)).with_context(stays)?;
                    ensure!(gone, "{} changed meanwhile; it was copied, not moved", p.display());
                } else {
                    // (what was written there is the repaired project: what the damaged file holds is nowhere else)
                    let kept = removed_at(&p)?;
                    pn_base::ground::folder(kept.parent().context("no folder")?)?;
                    sys::rename_new(&p, &kept).with_context(stays)?;
                    (o["damaged"], o["note"]) = (json!(kept), json!("the project was damaged and is repaired where it is now; the file as it was is kept"));
                }
                states_along(along, &p, &to);
                app.recent.moved(&p.to_string_lossy(), &to.to_string_lossy());
            }
            o
        }
        "folder" => {
            let d = place(a.need("to")?)?.join(clean(a.need("name")?));
            pn_base::ground::file(&d)?;
            std::fs::create_dir(&d).map_err(|e| anyhow!("{}: {}", d.display(), if e.kind() == std::io::ErrorKind::AlreadyExists { "it is there already".into() } else { pn_engine::walk::why(&e) }))?;
            json!({"folder": d})
        }
        "trash" => {
            let p = project_file(a)?;
            closed(app, &p, "remove")?;
            going(app, &p)?;
            let to = removed_at(&p)?;
            let dir = to.parent().context("no folder")?.to_path_buf();
            if DRY.get() {
                return Ok(json!({"would_remove": p, "kept": to}).into());
            }
            pn_base::ground::folder(&dir)?;
            let along = Moving::of(&p);
            sys::rename_new(&p, &to)?;
            states_along(along, &p, &to);
            json!({"removed": p, "kept": to, "back": {"op": "restore", "path": to}})
        }
        "restore" => {
            let p = project_file(a)?;
            let root = p.ancestors().find(|d| d.file_name().is_some_and(|n| n == TRASH)).with_context(|| format!("{} is not in a trash; project_manager(op=list, removed=true) shows what is", p.display()))?;
            let dir = root.parent().context("no folder")?.join(p.strip_prefix(root)?.parent().unwrap_or(Path::new("")));
            let to = free(&dir, file_stem(&p.to_string_lossy()))?;
            going(app, &p)?;
            if DRY.get() {
                return Ok(json!({"would_restore": p, "to": to}).into());
            }
            pn_base::ground::folder(&dir)?;
            let along = Moving::of(&p);
            sys::rename_new(&p, &to)?;
            states_along(along, &p, &to);
            json!({"restored": to, "from": p})
        }
        "library_check" => {
            let l = library(a.need("library")?)?;
            ensure!(l.path.is_dir(), "{} is not there", l.path.display());
            let (files, missed) = projects(&l.path, false, c);
            let (mut sound, mut bad) = (0, vec![]);
            for (i, f) in files.iter().enumerate() {
                ensure!(!(c.cancelled)(), "cancelled");
                (c.progress)(i as f64 / files.len().max(1) as f64, file_name(&f.to_string_lossy()));
                let r = pn_base::bounded::text(f, pn_base::bounded::PROJECT).map_err(|e| anyhow!("{}", pn_engine::walk::why(&e))).and_then(|s| pn_model::serialize::project_unrepaired(&s, f.parent()));
                let r = r.and_then(|mut q| {
                    let known = q.minor <= FORMAT_MINOR;
                    pn_model::load::settle(&mut q, known)
                });
                match r {
                    Ok(e) if e.is_empty() => sound += 1,
                    Ok(e) => bad.push(json!({"path": f, "problems": e, "help": "opening it repairs it; project_check(op=report, path) tells more"})),
                    Err(e) => bad.push(json!({"path": f, "problems": [format!("{e:#}")], "help": "project(op=versions) of a project with the same name, library_restore from a backup, or its autosave (project op=recover)"})),
                }
            }
            json!({"library": l.name, "sound": sound, "damaged": bad, "not_looked_into": missed})
        }
        "library_backup" => backup(a, c)?,
        _ => restore(a, c)?,
    }
    .into())
}
fn list(a: &Args, c: &Ctx) -> Result<Value> {
    let all = match a.str("library") {
        Some(n) => vec![library(n)?],
        None => libraries()?,
    };
    ensure!(!all.is_empty(), "there is no library yet: project_manager(op=library_add, path=folder with projects)");
    let mut kept: BTreeMap<String, Card> = std::fs::read(cards_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let before = kept.clone();
    let text = a.str("text").unwrap_or("").to_lowercase();
    let (mut v, mut missed, mut gone): (Vec<(PathBuf, Card, String)>, Vec<(String, String)>, Vec<String>) = (vec![], vec![], vec![]);
    for l in &all {
        if !l.path.is_dir() {
            gone.push(l.name.clone());
            continue;
        }
        let (files, m) = projects(&l.path, a.bool("removed") == Some(true), c);
        missed.extend(m);
        for f in files {
            ensure!(!(c.cancelled)(), "cancelled");
            let k = card(&f, &mut kept);
            if text.is_empty() || k.name.to_lowercase().contains(&text) || f.to_string_lossy().to_lowercase().contains(&text) {
                v.push((f, k, l.name.clone()));
            }
        }
    }
    if kept != before {
        let _ = write_atomic(&cards_file(), &serde_json::to_vec(&kept)?);
    }
    let by = a.str("sort").unwrap_or("name");
    v.sort_by(|x, y| {
        let name = || pn_engine::files::natural_cmp(&x.1.name, &y.1.name).then_with(|| x.0.cmp(&y.0));
        match by {
            "modified" => y.1.modified_ns.cmp(&x.1.modified_ns).then_with(name),
            "size" => y.1.bytes.cmp(&x.1.bytes).then_with(name),
            "timelines" => y.1.timelines.cmp(&x.1.timelines).then_with(name),
            "duration" => y.1.duration.total_cmp(&x.1.duration).then_with(name),
            _ => name(),
        }
    });
    let n = v.len();
    let limit = a.i64("limit").unwrap_or(200) as usize;
    let mut o = json!({"count": n, "projects": v.iter().take(limit).map(|(p, c, l)| shown(p, c, l)).collect::<Vec<_>>()});
    if !gone.is_empty() {
        o["libraries_not_there"] = json!(gone);
    }
    if !missed.is_empty() {
        o["not_looked_into"] = json!(missed);
    }
    Ok(o)
}
const CONTENTS: &str = "library.json";
/// Everything in the library's folder, with checksums, into a new folder.
fn backup(a: &Args, c: &Ctx) -> Result<Value> {
    let l = library(a.need("library")?)?;
    let to = abs_path(a.need("to")?);
    ensure!(!to.starts_with(&l.path), "a backup inside of the library would be part of it; choose another folder");
    let (files, missed) = projects(&l.path, false, c);
    let items: Vec<(PathBuf, String)> = files.into_iter().map(|f| (f.strip_prefix(&l.path).unwrap_or(&f).to_path_buf(), String::new())).collect();
    copy_all(&l.path, &to, items, &l.name, missed, c)
}
fn restore(a: &Args, c: &Ctx) -> Result<Value> {
    let from = abs_path(a.need("path")?);
    let to = abs_path(a.need("to")?);
    let b = pn_base::bounded::read(&from.join(CONTENTS), pn_base::bounded::DOCUMENT).with_context(|| format!("{} is no backup of a library", from.display()))?;
    let v: Value = serde_json::from_slice(&b).context("its list of contents cannot be read")?;
    ensure!(v["format"] == "pounce-library", "{} is no backup of a library", from.display());
    let items: Vec<(PathBuf, String)> = v["files"].as_object().into_iter().flatten().map(|(k, s)| Ok((pn_engine::carry::inside(Path::new(""), k)?, s.as_str().unwrap_or("").to_string()))).collect::<Result<_>>()?;
    copy_all(&from, &to, items, v["name"].as_str().unwrap_or("Library"), vec![], c)
}
fn copy_all(from: &Path, to: &Path, items: Vec<(PathBuf, String)>, name: &str, missed: Vec<(String, String)>, c: &Ctx) -> Result<Value> {
    pn_engine::carry::fresh_folder(to)?;
    let made = pn_engine::carry::package::Stage::new(to)?;
    let mut sums: BTreeMap<String, String> = BTreeMap::new();
    let n = items.len();
    for (i, (rel, want)) in items.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled; nothing was left behind");
        (c.progress)(i as f64 / n.max(1) as f64, &rel.to_string_lossy());
        let src = from.join(rel);
        let data = pn_base::bounded::read(&src, pn_base::bounded::PROJECT).map_err(|e| anyhow!("{}: {}", src.display(), pn_engine::walk::why(&e)))?;
        let s = sum(&data);
        ensure!(want.is_empty() || *want == s, "{} is damaged: its checksum is another one; nothing was restored", src.display());
        let dst = made.dir.join(rel);
        pn_base::ground::folder(dst.parent().context("no folder")?)?;
        write_output(&dst, &data, Taken::Fail)?;
        pn_model::older::note_along(&src, &dst);
        ensure!(sum(&std::fs::read(&dst)?) == s, "{} is not what was written", dst.display());
        sums.insert(rel.to_string_lossy().into_owned(), s);
    }
    let list = json!({"format": "pounce-library", "version": 1, "name": name, "files": sums});
    write_output(&made.dir.join(CONTENTS), serde_json::to_string_pretty(&list)?.as_bytes(), Taken::Fail)?;
    let path = made.finish()?;
    let mut o = json!({"path": path, "projects": n, "verified": true});
    if !missed.is_empty() {
        o["not_looked_into"] = json!(missed);
    }
    Ok(o)
}
