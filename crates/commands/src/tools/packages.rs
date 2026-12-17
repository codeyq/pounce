//! Projects that travel: what a project needs, packages (one file), archives (one folder), hand-off with proxies and the way home.
use super::*;
use pn_engine::carry::package::{self, Options, Watch, With};
use pn_engine::carry::{folder, needs};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "project_package", title: "Package and archive", zh: "打包与归档", core: false, ro: false, destr: false, idem: false, ops: &["contents", "write", "archive", "verify", "restore", "merge", "handoff", "return"],
            desc: "Projects that travel. op=contents: what the open project needs (media with used time, LUTs, fonts, sizes), or with path what is in a package or archive ; write(path .pouncepkg, media=none|originals|proxies|both) one file with project, LUTs, stills and media ; archive(path new folder, media, handles?) the same as a folder that opens as it is; handles cuts movies to what is used plus so much on both sides without changing a picture ; verify(path) compares everything with its checksums, the project file and the list of contents as well (project: changed when another program, an older Pounce or the disk changed it; what Pounce saves in its archive is the archive's) ; restore(path, to new folder, search?: folders for media that did not come along, open=true) lets nothing through that verify would not, but the files that anyway names, and takes along what people have put into the folder of an archive since (added) ; merge(path) takes timelines and media of a package, archive or project file into the open project, in a bin of their own ; handoff(path) a package with proxies only, for work elsewhere ; return(path) brings that work home: media stay linked to the originals, what only one side changed is taken, a timeline changed on both sides comes beside the one here. Also timelines, used_only, sidecars, luts, stills, caches. An archive keeps everything. Packages and hand-offs leave out paths of this Mac, places, serial numbers and owners of recordings, and the named states of the project (they hold all of these); left_out says so (keep_private turns either round). A package is replaced only with overwrite=true, nothing else is written over; a cancelled or failed run leaves nothing.",
            schema: || obj(json!({"path": st("Package, archive folder or project file."), "to": st("New folder to restore into."), "media": en(&["none", "originals", "proxies", "both"], "Media that go along (archive: originals by default, package: none)."), "timelines": strs("Only these timelines and what is nested in them."), "used_only": boolean("Leave out media that no timeline uses."), "handles": dur_s("archive: cut movies to what is used, with this much on both sides."), "sidecars": boolean("Files cameras write beside their clips (default true)."), "luts": boolean("LUT files (default true)."), "stills": boolean("Pictures of stills (default true)."), "caches": boolean("Analyses of media that go along whole: masks, stabilization (archive: default true)."), "keep_private": boolean("Keep paths of this Mac, places, serial numbers, owners, named states (archive: default true)."), "verify": boolean("Read back and compare (default true)."), "overwrite": boolean("write, handoff: replace an existing package."), "search": strs("Folders searched for media that did not come along."), "anyway": strs("restore, of an archive: names in its list that are restored as they are, though they are not as they were archived (op=verify says which)."), "open": boolean("restore: open the project (default true)."), "discard": boolean("restore: do not autosave the open project first.")})), run }.into(),
    ]
}
fn watch<'a>(c: &'a Ctx<'a>) -> Watch<'a> {
    Watch { progress: c.progress, cancelled: c.cancelled }
}
/// `keep`: private things stay in unless asked otherwise.
fn options(app: &App, a: &Args, default: With, keep: bool) -> Result<Options> {
    let media = match a.str("media") {
        None => default,
        Some("none") => With::None,
        Some("originals") => With::Originals,
        Some("proxies") => With::Proxies,
        _ => With::Both,
    };
    let p = app.project();
    let mut o = Options::new(media);
    for t in a.list("timelines") {
        let id = id_of(&t).or_else(|| p.sequences.glances().find(|s| t.as_str() == Some(&s.name)).map(|s| s.id));
        o.timelines.push(id.filter(|i| p.sequences.contains_key(i)).with_context(|| format!("no timeline {t}. Timelines: {}", p.sequences.values().map(|s| format!("{} (timeline:{})", s.name, s.id)).collect::<Vec<_>>().join(", ")))?);
    }
    o.used_only = a.bool("used_only").unwrap_or(false);
    o.handles = a.dur("handles", p.default_rate)?;
    // less than what is used would cut away what is seen
    ensure!(o.handles.is_none_or(|h| h.0 >= 0), "'handles' cannot be negative: what is used is kept, and this much more");
    // (what was measured in pictures is a part of what they look like: an archive keeps everything)
    o.caches = keep;
    for (k, f) in [("sidecars", &mut o.sidecars), ("luts", &mut o.luts), ("stills", &mut o.stills), ("caches", &mut o.caches), ("verify", &mut o.verify)] {
        *f = a.bool(k).unwrap_or(*f);
    }
    o.keep_private = a.bool("keep_private").unwrap_or(keep);
    o.replace = a.bool("overwrite") == Some(true);
    Ok(o)
}
/// Recordings travel as they were shot: who is covered in the film is seen in them. Said where it is said what is private.
fn uncovered(p: &Project, o: &Options, v: &mut Value) {
    if o.media == With::None || !p.sequences.values().flat_map(|s| &s.video).flat_map(|t| &t.clips).any(|c| pn_model::looked::covered(c)) {
        return;
    }
    let said = format!("people, plates or screens are covered in this film, and its recordings are in it as they were shot; {}", pn_interchange::uncovered());
    v["private"] = json!(v["private"].as_str().map_or(said.clone(), |x| format!("{x}. And {said}")))
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    Ok(match a.op() {
        "contents" => match a.str("path") {
            Some(p) => manifest(&abs_path(p))?,
            None => report(&app.project()),
        },
        "write" | "handoff" => {
            let hand = a.op() == "handoff";
            let to = crate::files::target(a, crate::files::PACKAGE)?;
            let o = options(app, a, if hand { With::Proxies } else { With::None }, false)?;
            let mut p = Project::clone(&app.project());
            if !hand {
                let w = package::write(&p, &to, &o, &watch(c))?;
                crate::files::remember(app, &w.path);
                let mut v = json!(w);
                uncovered(&p, &o, &mut v);
                return Ok(v.into());
            }
            // the state it left in stays here, the package says which one it was
            let here = super::snapshots::marked(&p, &format!("Hand-off {}", file_stem(&to.to_string_lossy())))?;
            let snap = here.snapshots.last().context("no snapshot")?;
            p.handoffs.push(Handoff { uid: snap.uid.clone(), name: snap.name.clone(), at: snap.at });
            let w = package::write(&p, &to, &o, &watch(c))?;
            crate::files::remember(app, &w.path);
            // what is needed to bring it home, on this Mac only
            remember(&p, &snap.uid, &o)?;
            let mut v = json!(w);
            uncovered(&p, &o, &mut v);
            v["snapshot"] = json!(snap.uid);
            pn_base::fault::step("read");
            let (_, info) = app.mutate(a, "Hand off", |q| {
                super::snapshots::take_over(q, &here);
                Ok(())
            })?;
            with(v, info)
        }
        "archive" => {
            // the backup of the person who makes it: whoever removes the original afterwards loses nothing
            let o = options(app, a, With::Originals, true)?;
            let mut v = json!(folder::archive(&app.project(), &abs_path(a.need("path")?), &o, &watch(c))?);
            if o.keep_private {
                v["private"] = json!("paths of this Mac, places and serial numbers of recordings and the named states are in it; to give it away, pass keep_private=false or write a package. Undo steps, restore points and the log of agents are kept beside the project on this Mac: they are not in it, and restored on another Mac it begins without them");
            }
            uncovered(&app.project(), &o, &mut v);
            v
        }
        "verify" => {
            let path = abs_path(a.need("path")?);
            if path.is_dir() {
                let x = folder::verify(&path, &watch(c))?;
                let mut v = json!({"intact": x.damaged.is_empty(), "files": x.contents.files.len(), "bytes": x.contents.bytes(), "project": if x.project_changed { "changed" } else { "as it was archived or saved" }, "damaged": x.damaged.iter().map(|b| json!({"file": b.0, "why": b.1})).collect::<Vec<_>>()});
                // (what somebody has put there since it was made, and what they use from elsewhere)
                for (k, l, note) in [("added", &x.added, "put there since it was made: no checksum of these is known, and op=restore takes them along"), ("elsewhere", &x.elsewhere, "the project uses these where they lie: they are not in the archive, and op=restore leaves them there")] {
                    if !l.is_empty() {
                        (v[k], v[format!("{k}_files")], v[format!("{k}_note")]) = (json!(l.iter().take(SAID).collect::<Vec<_>>()), json!(l.len()), json!(note))
                    }
                }
                if !x.list_has_sum {
                    v["not"] = json!(["the list of contents itself: it has no checksum of its own (it was written before lists had one); a new archive has"])
                }
                v
            } else {
                match package::verify(&path, &watch(c)) {
                    Ok(m) => json!({"intact": true, "files": m.files.len(), "bytes": m.bytes()}),
                    Err(e) if !(c.cancelled)() => json!({"intact": false, "damaged": [{"file": path, "why": format!("{e:#}")}]}),
                    Err(e) => return Err(e),
                }
            }
        }
        "restore" => {
            let (path, to) = (abs_path(a.need("path")?), abs_path(a.need("to")?));
            ensure!(a.get("anyway").is_none() || path.is_dir(), "anyway: only an archive, which is a folder, has files that are restored as they are; a package is restored whole or not at all");
            let r = if path.is_dir() { folder::restore(&path, &to, &a.strings("anyway"), &watch(c))? } else { package::unpack(&path, &to, &watch(c))? };
            let mut v = json!(r);
            v["offline"] = json!(r.offline.iter().map(|i| mid(*i)).collect::<Vec<_>>());
            if r.added.len() > SAID {
                (v["added"], v["added_files"]) = (json!(r.added.iter().take(SAID).collect::<Vec<_>>()), json!(r.added.len()))
            }
            if a.bool("open").unwrap_or(true) {
                let o = app.call(c, "project", json!({"op": "open", "path": r.project, "discard": a.bool("discard").unwrap_or(false)}))?;
                v["opened"] = o.json["name"].clone();
                crate::unsaved::passed_on(&o.json, &mut v);
                let search = a.strings("search");
                if !search.is_empty() && !r.offline.is_empty() {
                    v["relinked"] = app.call(c, "media_relink", json!({"op": "auto", "folders": search}))?.json;
                }
            }
            v
        }
        "merge" => {
            let (p, dir) = load(&abs_path(a.need("path")?), c, a.bool("dry_run") == Some(true))?;
            let name = p.name.clone();
            let mut told = bins::spaces_told(&p);
            // (what the film says of what was made where somebody else wrote it: 0.4.x)
            told.extend(pn_model::older::of_others(&p.foreign.notes));
            let (r, info) = app.mutate(a, &format!("Merge {name}"), |q| Ok(pn_model::merge::absorb(q, p, &name)))?;
            told.into_iter().for_each(crate::value::warn);
            let mut v = json!(r);
            v["timelines"] = json!(r.timelines.iter().map(|i| format!("timeline:{i}")).collect::<Vec<_>>());
            v["media_added"] = json!(r.media_added.iter().map(|i| mid(*i)).collect::<Vec<_>>());
            v["bin"] = json!(format!("bin:{}", r.bin));
            if let Some(d) = dir {
                v["unpacked_to"] = json!(d);
            }
            with(info, v)
        }
        _ => come_home(app, c, a)?,
    }
    .into())
}
/// What is said of it one by one; its list of contents has the rest.
const SAID: usize = 40;
/// `project op=archive`, which is File > Archive project: the archive of op=archive, with the proxies as well. What is not in it is said, by name.
pub(super) fn archived(p: &Project, to: &Path, media: bool, c: &Ctx) -> Result<Value> {
    let o = Options { keep_private: true, caches: true, ..Options::new(if media { With::Both } else { With::None }) };
    let mut w = folder::archive(p, to, &o, &watch(c))?;
    if !media {
        // (one line for all of them: it was asked for)
        let n = w.left_out.len();
        w.left_out.retain(|l| l.why != package::NO_MEDIA);
        if w.left_out.len() < n {
            crate::value::warn(format!("media are not in it, as asked ({})", n - w.left_out.len()))
        }
    }
    for l in w.left_out.iter().take(SAID) {
        crate::value::warn(format!("not in it: {}: {}", l.what, l.why))
    }
    if w.left_out.len() > SAID {
        crate::value::warn(format!("and {} more are not in it: left_out of project_package(op=contents, path={}) names them all", w.left_out.len() - SAID, to.display()))
    }
    let fonts: Vec<&str> = w.fonts.iter().map(|f| f.name.as_str()).collect();
    if !fonts.is_empty() {
        crate::value::warn(format!("fonts are not in it: {}", fonts.join(", ")))
    }
    // (the project itself is none of the files that were copied)
    // (the window names all of them)
    let most = if c.actor == "person" { w.left_out.len() } else { SAID };
    Ok(json!({"archived": w.path, "files": w.files - 1, "bytes": w.bytes, "left_out": w.left_out.iter().take(most).collect::<Vec<_>>(), "fonts": fonts}))
}
fn manifest(path: &Path) -> Result<Value> {
    let m = if path.is_dir() { folder::contents(path)? } else { package::contents(path)? };
    let mut v = json!({"name": m.name, "project": m.project, "bytes": m.bytes(), "files": m.files.len(), "left_out": m.left_out, "fonts": m.fonts});
    let kinds: BTreeMap<String, usize> = m.files.iter().fold(BTreeMap::new(), |mut o, f| {
        *o.entry(json!(f.kind).as_str().unwrap_or("").to_string()).or_default() += 1;
        o
    });
    v["kinds"] = json!(kinds);
    v["list"] = json!(m.files.iter().take(200).collect::<Vec<_>>());
    Ok(v)
}
fn report(p: &Project) -> Value {
    let n = needs::needs(p);
    let media: Vec<Value> = n
        .uses
        .values()
        .filter_map(|u| p.media.get(&u.media).map(|m| (u, m)))
        .map(|(u, m)| json!({"id": mid(m.id), "name": m.name, "clips": u.clips, "used_s": round(u.total()), "of_s": round(needs::length(m)), "offline": m.offline}))
        .collect();
    json!({"used": media.len(), "unused": n.unused.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "offline": n.offline.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "luts": n.luts, "missing_luts": n.missing_luts, "stills": n.pictures.len(), "fonts": n.fonts, "graphics": n.graphics, "missing_graphics": n.missing_graphics, "media_bytes": n.media_bytes, "proxy_bytes": n.proxy_bytes, "media": media})
}
pub(super) fn round(t: Time) -> f64 {
    (t.secs() * 1e3).round() / 1e3
}
/// A project from a project file, an archive or a package; a package is unpacked beside itself first (media in it stay usable), in a rehearsal it is read
/// as it would be then.
fn load(path: &Path, c: &Ctx, dry: bool) -> Result<(Project, Option<PathBuf>)> {
    if path.is_dir() {
        let m = folder::contents(path)?;
        let f = path.join(&m.project);
        // (only the project is read: what is wrong with the rest is said by verify)
        if folder::project_changed(path) {
            crate::value::warn(format!("{} is not the project that was archived, nor one that Pounce saved there: op=verify says more", f.display()))
        }
        return Ok((pn_model::serialize::load_project(&f)?, None));
    }
    if file_ext(&path.to_string_lossy()) != package::EXTENSION {
        return Ok((pn_model::serialize::load_project(path)?, None));
    }
    let to = (1..1000).map(|n| if n == 1 { path.with_extension("") } else { output::numbered(&path.with_extension(""), n) }).find(|t| std::fs::symlink_metadata(t).is_err()).context("no free name for the unpacked folder")?;
    if dry {
        return Ok((package::project(path, &to)?, Some(to)));
    }
    let r = package::unpack(path, &to, &watch(c))?;
    Ok((pn_model::serialize::load_project(&r.project)?, Some(to)))
}
// ------------------------------------------------------------------ hand-off
fn home_of(uid: &str) -> PathBuf {
    support_dir().join("Handoffs").join(format!("{uid}.json"))
}
/// Which file here each name in the package stands for.
fn remember(p: &Project, uid: &str, o: &Options) -> Result<()> {
    let pre = package::prepare(p, o, &|_, _| None)?;
    let map: BTreeMap<String, String> = pre.copies.iter().map(|c| (c.item.path.clone(), c.from.to_string_lossy().into_owned())).collect();
    let f = home_of(uid);
    std::fs::create_dir_all(f.parent().context("no folder")?)?;
    write_atomic(&f, serde_json::to_string_pretty(&json!({"project": p.uuid, "files": map}))?.as_bytes())
}
fn come_home(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let path = abs_path(a.need("path")?);
    let (mut theirs, dir) = load(&path, c, a.bool("dry_run") == Some(true))?;
    let here = app.project();
    // the last hand-off that both know
    let snap = theirs.handoffs.iter().rev().find(|s| here.snapshots.iter().any(|x| x.uid == s.uid) && home_of(&s.uid).is_file());
    let snap = snap.with_context(|| format!("{} was not handed off from this project on this Mac; project_package(op=merge) takes its timelines and media in", path.display()))?.clone();
    let kept: Value = serde_json::from_slice(&std::fs::read(home_of(&snap.uid))?)?;
    // the same files, as they are called here
    let root = PathBuf::from(&theirs.path).parent().map(Path::to_path_buf).unwrap_or_default();
    pn_model::places::rename(&mut theirs, |_, s| {
        let rel = Path::new(s).strip_prefix(&root).map_or_else(|_| s.to_string(), |r| r.to_string_lossy().into_owned());
        kept["files"][&rel].as_str().map(str::to_string)
    });
    let base = super::snapshots::state(&here, &snap.uid)?;
    // what was made there, where this version did not write the film last (0.4.x), looks as it did there
    let film = PathBuf::from(&theirs.path);
    let notes = pn_model::older::came_home(&mut theirs, &film, base.next_id);
    // what never travels is as it was
    (theirs.queue, theirs.draft, theirs.lut_dirs, theirs.ui) = (base.queue.clone(), base.draft.clone(), base.lut_dirs.clone(), base.ui.clone());
    for (id, c) in theirs.comps.iter_mut() {
        if let Some(b) = base.comps.get(id) {
            Arc::make_mut(c).write_as(b)
        }
    }
    for (id, m) in theirs.media.iter_mut() {
        if let Some(b) = base.media.get(id) {
            let m = Arc::make_mut(m);
            (m.info, m.path, m.proxy_path) = (b.info.clone(), b.path.clone(), b.proxy_path.clone());
        }
    }
    // (what the person wrote down on the copy comes with it, in the order in which it was written: `pn_model::decisions`)
    let (r, info) = pn_model::decisions::from_elsewhere(|| app.mutate(a, "Bring work home", |q| Ok(pn_model::merge::come_home(q, &base, theirs))))?;
    let ids = |v: &[Id]| v.iter().map(|i| format!("timeline:{i}")).collect::<Vec<_>>();
    let mut v = json!({"updated": ids(&r.updated), "added": ids(&r.added), "removed": ids(&r.removed), "beside": r.beside.iter().map(|b| json!({"here": format!("timeline:{}", b.0), "returned": format!("timeline:{}", b.1)})).collect::<Vec<_>>(), "media_added": r.media_added.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "kept": r.kept});
    if let Some(d) = dir {
        v["unpacked_to"] = json!(d);
    }
    if !notes.is_empty() {
        v["notes"] = json!(notes);
    }
    Ok(with(info, v))
}
