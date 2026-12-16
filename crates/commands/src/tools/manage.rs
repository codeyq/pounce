//! Media on the move: what timelines use is copied, moved or transcoded into one place, cut to handles where asked, and linked there.
use super::*;
use pn_engine::carry::looked::{self, Is};
use pn_engine::carry::package::{self, Cut, Watch, shift};
use pn_engine::carry::{Names, bwf, folder, needs, tied, transcode as copy_of, trim};
use pn_engine::{analysis, import};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_manage", title: "Consolidate media", zh: "整合媒体", core: false, ro: false, destr: true, idem: false, ops: &["plan", "copy", "move", "transcode", "extract_audio", "clone", "verify", "ingest", "ingest_presets", "ingest_save", "ingest_remove", "ingest_restore", "status"],
            desc: "Brings media into one place and links them there. op=plan: what would be done, with sizes ; copy(to) copies are read back and compared by checksum, the originals stay ; move(to) the same, and the originals are removed when the copies are proven and whole (other projects that use them have to be relinked; media that other items of this project use stay) ; transcode(to, codec=prores422) renders the used parts with camera code values, sound and timecode: follow with job(op=wait), then op=status links them ; extract_audio(ids, to, depth=24|32f) all channels as Broadcast Wave with the timecode, as a new item ; clone(paths, to, also?, name?, verify?, report?) copies cards, folders and files into one or several places with checksums, as media_ingest does, and imports nothing ; verify(path: .mhl list, or a folder with lists) holds checksum lists against what lies there now: bad names every file that differs or is missing ; ingest(preset, paths?) does what a preset of an ingest says: copies and verifies, renames, brings into a bin, sets metadata and colour, starts proxies (paths, to, also, name, verify, bin of the call go before those of the preset; without paths: every camera card that is connected; dry_run says the names); ingest_save(name, values, overwrite?) keeps one: {to, also, name (subfolder), verify, rename, bin (\"Rushes/{date}\", made when it is not there), values (as media_set op=set), transform {mode, lut, lut_input, look ...} (as media_set op=transform), rules: [{text: search of the pool, \"cam:zf\", values?, transform?}], proxy: {codec?, height?, only_hard?}}; words of name, rename and bin: {name} {card} {camera} {reel} {date} {time} {year} {month} {day} {hour} {minute} {second} {counter} {counter:4}; what lies beside a recording follows it, recordings of several files keep their names ; ingest_presets lists them, with cards: what is connected ; ingest_remove(name), ingest_restore(name). Which media: ids, or timelines, default everything that is used. handles: only what is used plus this much on both sides (copy and move cut without changing a picture where the file allows it, others stay whole). Linking is one undoable step; failures are listed and the rest goes on. to defaults to the project's media folder (media_location).",
            schema: || obj(json!({"ids": strs("media ids"), "timelines": strs("Timelines."), "to": st("Folder."), "handles": dur_s("What is used plus this much on both sides."), "codec": en(&["prores422_proxy", "prores422_lt", "prores422", "prores422_hq", "prores4444", "hevc10"], "Codec of transcodes."), "depth": en(&["24", "32f"], "Sample format of extracted sound."), "sidecars": boolean("Files cameras write beside their clips (default true)."), "paths": strs("clone, ingest: cards, folders, files."), "also": strs("clone, ingest: further folders."), "name": st("clone, ingest: subfolder; ingest_*: preset."), "verify": en(&["xxh64", "md5", "off"], "clone, ingest: checksum."), "path": st("verify: list, or folder with lists."), "preset": st("ingest: preset."), "values": free("ingest_save: what it does."), "bin": st("ingest: bin, with / for one in another."), "report": st("clone, ingest: list to write (.csv, .html, .pdf ...)."), "overwrite": boolean("Replace an existing list.")})), run }.into(),
    ]
}
struct Job {
    media: Id,
    from: PathBuf,
    size: u64,
    modified: SystemTime,
    /// From where to where it is used.
    used: Option<(Time, Time)>,
    /// The part that is used, with handles.
    want: Option<(Time, Time)>,
    /// What of it can be cut out without decoding, or why it is copied whole.
    cut: Option<(Time, Time)>,
    whole: String,
    files: usize,
}
/// What a call is about: the media, and what of them is used.
fn wants(p: &Project, a: &Args) -> Result<(Vec<Id>, std::collections::BTreeMap<Id, needs::MediaUse>)> {
    let ids: Vec<Id> = a.ids("ids", "media")?;
    let mut tl = vec![];
    for t in a.list("timelines") {
        tl.push(id_of(&t).filter(|i| p.sequences.contains_key(i)).or_else(|| p.sequences.glances().find(|s| t.as_str() == Some(&s.name)).map(|s| s.id)).with_context(|| format!("no timeline {t}"))?);
    }
    // (the chosen timelines say which media; what is linked is linked for all of them, so that nothing is cut away that another one shows)
    // (what is used, as an archive of that has it: also what only another recording names, as that of the right eye)
    let want: Vec<Id> = if ids.is_empty() { package::only(p, &tl, true).media.keys().copied().collect() } else { ids };
    Ok((want.clone(), uses_of(p, &want)))
}
/// What is used of these media, in every timeline that may use them: whose text names one of them, or a composition that shows one (timelines that are
/// not read and name none are not read for it), with those inside them.
fn uses_of(p: &Project, want: &[Id]) -> std::collections::BTreeMap<Id, needs::MediaUse> {
    let mut named: Vec<Id> = want.to_vec();
    named.extend(p.comps.values().filter(|g| g.sources().0.iter().any(|m| want.contains(m))).map(|g| g.id));
    let near: Vec<Id> = p.sequences.having_ids(named).map(|s| s.id).collect();
    if near.is_empty() {
        return Default::default();
    }
    needs::uses(p, &near)
}
/// The files that op=move would move, as they are named at this moment: whoever is asked about it is told of each.
pub(crate) fn goes(app: &App, a: &Value) -> Vec<PathBuf> {
    let p = app.project();
    let ids = Args::new(a.clone()).and_then(|a| wants(&p, &a)).map_or(vec![], |w| w.0);
    let mut v: Vec<PathBuf> = ids.iter().filter_map(|i| p.media.get(i)).flat_map(|m| needs::files_of(m)).collect();
    let mut seen = std::collections::HashSet::new();
    v.retain(|f| seen.insert(f.clone()));
    v
}
/// And where to.
pub(crate) fn place(app: &App, a: &Value) -> PathBuf {
    Args::new(a.clone()).and_then(|a| wanted(&app.project(), &a)).unwrap_or_default()
}
fn chosen(app: &App, a: &Args) -> Result<(ProjectRef, Vec<Job>, Vec<Value>)> {
    let p = app.project();
    let (want, uses) = wants(&p, a)?;
    let handles = a.dur("handles", p.default_rate)?;
    // less than what is used would cut away what is seen
    ensure!(handles.is_none_or(|h| h.0 >= 0), "'handles' cannot be negative: what is used is kept, and this much more");
    let (mut jobs, mut failed) = (vec![], vec![]);
    for id in want {
        let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
        let files = needs::files_of(m);
        let first = files.first().cloned().unwrap_or_default();
        let x = match std::fs::metadata(&first) {
            Ok(x) => x,
            Err(e) => {
                failed.push(json!({"media": mid(id), "name": m.name, "error": format!("{}: {}", first.display(), pn_engine::walk::why(&e))}));
                continue;
            }
        };
        let size = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|x| x.len()).sum();
        let shared = p.media.values().any(|o| o.id != id && o.path == m.path);
        // (a run of numbered pictures is cut by its files: each picture is one)
        let run = matches!(m.pictures(), Pictures::Run { .. });
        let want = match (handles, uses.get(&id)) {
            (Some(h), Some(u)) if (files.len() == 1 || run) && !m.info.is_still() && !shared && m.limit.is_none() => {
                let r = u.with_handles(m, h);
                r.iter().map(|x| x.0).min().map(|t| tied::from(&p, id, t)).zip(r.iter().map(|x| x.1).max())
            }
            _ => None,
        };
        let part = |w| match run {
            true => trim::run_plan(m, w).ok_or_else(|| "what is used of the run is nearly all of it: it is copied whole".to_string()),
            false => trim::planned(&first, &[w]).unwrap_or_else(|e| Err(format!("{e:#}"))),
        };
        let (cut, whole) = match want.map(part) {
            Some(Ok(c)) if tied::from(&p, id, c.0) == c.0 => (Some(c), String::new()),
            Some(Ok(_)) => (None, "what lies beside its pictures (sound of its own, a matte) begins elsewhere: it is copied whole".into()),
            Some(Err(why)) => (None, why),
            None => (None, String::new()),
        };
        let used = uses.get(&id).and_then(|u| Some((u.ranges.iter().map(|r| r.0).min()?, u.ranges.iter().map(|r| r.1).max()?)));
        jobs.push(Job { media: id, from: PathBuf::from(&m.path), size, modified: x.modified().unwrap_or(SystemTime::UNIX_EPOCH), used, want, cut, whole, files: files.len() });
    }
    Ok((p, jobs, failed))
}
fn wanted(p: &Project, a: &Args) -> Result<PathBuf> {
    let d = match a.str("to") {
        Some(t) => abs_path(t),
        None => places::folder(p, &p.folders.media).context("'to' is required: a folder (or set the project's media folder with media_location)")?,
    };
    ensure!(!d.is_file(), "{} is a file", d.display());
    Ok(d)
}
fn target(p: &Project, a: &Args) -> Result<PathBuf> {
    let d = wanted(p, a)?;
    pn_base::ground::folder(&d)?;
    Ok(d)
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    Ok(match a.op() {
        "plan" => {
            let (p, jobs, failed) = chosen(app, a)?;
            let rows: Vec<Value> = jobs
                .iter()
                .map(|j| {
                    let m = &p.media[&j.media];
                    let mut o = json!({"media": mid(j.media), "name": m.name, "bytes": j.size, "files": j.files});
                    if let Some((x, y)) = j.want {
                        o["used_s"] = json!([packages::round(x), packages::round(y)]);
                        o["cut"] = match j.cut {
                            Some((x, y)) => json!({"s": [packages::round(x), packages::round(y)], "bytes": (j.size as f64 * (y - x).secs() / needs::length(m).secs().max(1e-9)) as u64}),
                            None => json!(format!("whole file: {}; transcode makes a part of it", j.whole)),
                        };
                    }
                    o
                })
                .collect();
            json!({"media": rows, "bytes": jobs.iter().map(|j| j.size).sum::<u64>(), "failed": failed})
        }
        "copy" | "move" => carry(app, c, a, a.op() == "move")?,
        "transcode" => transcode(app, a)?,
        "extract_audio" => extract(app, c, a)?,
        "clone" => return super::media::ingest(app, c, a),
        "verify" => super::media::check_copies(c, a)?,
        "ingest" => return super::ingest::run(app, c, a),
        "ingest_presets" | "ingest_save" | "ingest_remove" | "ingest_restore" => super::ingest::presets(app, a)?,
        _ => status(app, a)?,
    }
    .into())
}
/// Device, inode, size, time, what its ends hold.
type Same = (u64, u64, u64, i64, i64, u64);
fn same(f: &Path) -> Option<Same> {
    use std::os::unix::fs::MetadataExt;
    let x = std::fs::symlink_metadata(f).ok()?;
    Some((x.dev(), x.ino(), x.size(), x.mtime(), x.mtime_nsec(), pn_media::ends(f)))
}
/// Copies take their time, and people go on meanwhile: why a copy that was begun when a recording was `m` does not take the place of what that is by now in `p`. `part`: what of it there is in the copy, and
/// whatever of it was used at first.
fn late(p: &Project, m: &MediaItem, uses: &std::collections::BTreeMap<Id, needs::MediaUse>, part: Option<(Time, Time)>) -> Option<String> {
    let Some(now) = p.media.get(&m.id) else { return Some("it was removed from the project meanwhile".into()) };
    if now.path != m.path || now.pictures() != m.pictures() {
        return Some("another file took its place in the project meanwhile".into());
    }
    let (from, to) = part?;
    let more = uses.get(&m.id).is_some_and(|u| u.ranges.iter().any(|r| r.0 < from || r.1 > to));
    (more || now.limit != m.limit).then(|| "more of it is used in the project by now than there is in the copy".into())
}
/// All of these.
fn around(v: impl IntoIterator<Item = Option<(Time, Time)>>) -> Option<(Time, Time)> {
    v.into_iter().flatten().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}
/// What was put somewhere: the file that it is a copy of, what that was before it was copied, and the copy, as it was made.
type Put = (PathBuf, Option<Same>, PathBuf, Option<Seen>);
/// Copies in `dir` that were made and are not linked go again: those of which the original lies there as it was, and that nothing uses.
fn unmade(dir: &Path, made: &[Put], used: &std::collections::BTreeSet<PathBuf>) {
    for (_, _, f, is) in made.iter().filter(|x| x.1.is_some() && same(&x.0) == x.1 && !used.contains(&x.2)) {
        is.iter().for_each(|s| _ = s.remove_exactly(f));
        f.parent().into_iter().for_each(|d| emptied(dir, d))
    }
}
/// Folders in `dir` that were made for copies go, when there is nothing in them.
fn emptied(dir: &Path, d: &Path) {
    d.ancestors().take_while(|d| *d != dir && d.starts_with(dir)).try_for_each(|d| std::fs::remove_dir(d)).unwrap_or_default()
}
fn carry(app: &App, c: &Ctx, a: &Args, going: bool) -> Result<Value> {
    let (p, jobs, mut failed) = chosen(app, a)?;
    // (as it was when this was begun)
    let begun = p.clone();
    if going {
        // all of them, before the first is copied
        for f in jobs.iter().flat_map(|j| needs::files_of(&p.media[&j.media])) {
            if let Some(why) = crate::files::fixed(app, &f) {
                bail!("cannot move {}: {why}. It can be copied (op=copy); only the person in the window moves the original. Nothing was done", f.display())
            }
            if !DRY.get() {
                crate::rights::may_go(app, &f)?
            }
        }
        if DRY.get() {
            let to = wanted(&p, a)?;
            let rows: Vec<Value> = jobs.iter().map(|j| json!({"media": mid(j.media), "name": p.media[&j.media].name, "bytes": j.size, "from": j.from})).collect();
            return Ok(json!({"would_move": rows, "to": to, "bytes": jobs.iter().map(|j| j.size).sum::<u64>(), "failed": failed}));
        }
    }
    let dir = target(&p, a)?;
    let total: u64 = jobs.iter().map(|j| j.size).sum::<u64>().max(1);
    if let Some(free) = sys::free_space(&dir) {
        ensure!(free > total + (64 << 20), "{} needs {} but has {} free", dir.display(), pn_engine::ingest::size(total), pn_engine::ingest::size(free));
    }
    let w = Watch { progress: &|_, _| {}, cancelled: c.cancelled };
    let mut names = Names::default();
    for e in std::fs::read_dir(&dir)?.flatten() {
        names.give("", &e.file_name().to_string_lossy());
    }
    let mut buf = vec![0u8; 4 << 20];
    let mut done = 0u64;
    // (media, file, part of the original)
    let mut made: Vec<(Id, PathBuf, Option<(Time, Time)>)> = vec![];
    // with what each file was before it was copied: another one under its name is not removed
    let mut originals: Vec<(Id, Vec<(PathBuf, Same)>)> = vec![];
    // (a run of pictures is called by one of them, which may be an item by itself: that is another thing)
    let mut by_path: std::collections::HashMap<(PathBuf, String), PathBuf> = Default::default();
    let read = |j: &Job| (j.from.clone(), format!("{:?}", p.media[&j.media].pictures()));
    // what a file of one folder and name is called there
    let mut stems: std::collections::HashMap<(PathBuf, String), String> = Default::default();
    let mut sided: std::collections::HashSet<PathBuf> = Default::default();
    let stem_of = |f: &Path| (f.parent().map(PathBuf::from).unwrap_or_default(), file_stem(&f.to_string_lossy()).to_lowercase());
    let mut stopped = false;
    let mut kept: Vec<PathBuf> = vec![];
    let mut there: std::collections::HashMap<Id, Vec<Put>> = Default::default();
    for j in &jobs {
        if (c.cancelled)() {
            stopped = true;
            break;
        }
        let m = &p.media[&j.media];
        let start = done;
        (c.progress)(done as f64 / total as f64, &m.name);
        done = start + j.size;
        if let Some(to) = by_path.get(&read(j)) {
            made.push((j.media, to.clone(), None));
            continue;
        }
        // what lies there already is where it should be
        if j.from.parent() == Some(&*dir) && j.cut.is_none() {
            continue;
        }
        let seen = needs::files_of(m).into_iter().map(|f| same(&f).map(|s| (f, s))).collect::<Option<Vec<_>>>();
        let mut odd = vec![];
        let mut put: Vec<Put> = vec![];
        let mut folders: Vec<PathBuf> = vec![];
        let r = (|| -> Result<PathBuf> {
            // (as an archive and a package have it: `needs::recording`)
            let needs::Recording { files, beside, missed, together, .. } = needs::recording(m, a.bool("sidecars").unwrap_or(true));
            // (whoever wrote the film: what it calls a recording is one, before anything of it is copied)
            files.iter().try_for_each(|(f, _)| looked::at(Is::Recording(m), f).with_context(|| f.display().to_string()))?;
            odd.extend(missed);
            let beside: Vec<(PathBuf, PathBuf)> = beside.into_iter().filter(|(s, _)| looked::at(Is::Beside, s).map_err(|e| odd.push(format!("{}: {e:#}", s.display()))).is_ok()).collect();
            if together {
                let sub = dir.join(names.give("", file_stem(&m.path)));
                let mut named = sub.join(file_name(&m.path));
                // of a run that is cut: the files of its part, called as they were; the first of them names it
                let part = j.cut.and_then(|c| trim::run_part(m, c));
                let head = part.as_ref().and_then(|r| r.files.first().cloned()).unwrap_or_else(|| j.from.clone());
                let files = files.into_iter().filter(|(f, _)| part.as_ref().is_none_or(|r| r.files.contains(f)));
                for (f, rel) in files.chain(beside) {
                    let x = std::fs::metadata(&f).map_err(|e| anyhow!("{}: {}", f.display(), pn_engine::walk::why(&e)))?;
                    let to = sub.join(rel);
                    folders.push(to.parent().context("no folder")?.into());
                    pn_base::ground::folder(to.parent().context("no folder")?)?;
                    let was = same(&f);
                    folder::copy_file(&f, &to, (x.len(), x.modified()?), true, &mut buf, &w, &mut |_| {})?;
                    worn(&f, &to);
                    put.push((f.clone(), was, to.clone(), Seen::of(&to)));
                    if f == head {
                        named = to;
                    }
                }
                // what cannot be read as the same recording there is not linked, and its originals stay
                let (here, there) = (pn_media::others(&j.from).len(), pn_media::others(&named).len());
                ensure!(here == there, "the copy has {} of {} pieces of the recording", there + 1, here + 1);
                return Ok(named);
            }
            // what cameras wrote beside it goes with it under its name, also when that is another one there
            let with = stems.get(&stem_of(&j.from)).cloned();
            // (what lies beside both is there with the first)
            let side: Vec<PathBuf> = beside.into_iter().map(|s| s.0).filter(|s| with.is_none() || !sided.contains(s)).collect();
            let all: Vec<String> = std::iter::once(file_name(&m.path).to_string()).chain(side.iter().map(|s| s.file_name().unwrap_or_default().to_string_lossy().into_owned())).collect();
            // (camera RAW and the picture beside it are one photo by their name: they have one there)
            let given = with.and_then(|s| names.give_under("", &all, &s));
            let given = given.unwrap_or_else(|| names.give_together("", &all));
            stems.entry(stem_of(&j.from)).or_insert_with(|| file_stem(&given[0]).to_string());
            let to = dir.join(&given[0]);
            let was = same(&j.from);
            match j.cut {
                Some(part) => trim::write(&j.from, &to, part, &mut |f| {
                    (c.progress)((start as f64 + f * j.size as f64) / total as f64, &m.name);
                    ensure!(!(c.cancelled)(), "cancelled");
                    Ok(())
                })?,
                None => {
                    let mut n = 0;
                    folder::copy_file(&j.from, &to, (j.size, j.modified), true, &mut buf, &w, &mut |k| {
                        n += k;
                        (c.progress)((start as f64 + n as f64 / 2.0) / total as f64, &m.name)
                    })?;
                    worn(&j.from, &to)
                }
            }
            put.push((j.from.clone(), was, to.clone(), Seen::of(&to)));
            for (s, n) in side.iter().zip(&given[1..]) {
                let (x, was) = (std::fs::metadata(s)?, same(s));
                folder::copy_file(s, &dir.join(n), (x.len(), x.modified()?), true, &mut buf, &w, &mut |_| {})?;
                worn(s, &dir.join(n));
                put.push((s.clone(), was, dir.join(n), Seen::of(&dir.join(n))));
                sided.insert(s.clone());
            }
            Ok(to)
        })();
        // (nothing half of it stays there)
        if r.is_err() {
            unmade(&dir, &put, &Default::default());
            folders.iter().for_each(|d| emptied(&dir, d));
            put.iter().for_each(|x| _ = sided.remove(&x.0))
        }
        failed.extend(odd.into_iter().map(|e| json!({"media": mid(j.media), "name": m.name, "error": e})));
        match r {
            Ok(to) => {
                by_path.insert(read(j), to.clone());
                there.insert(j.media, put);
                made.push((j.media, to, j.cut));
                // a part is no copy: the rest is nowhere else
                match seen.filter(|_| j.cut.is_none()) {
                    Some(v) => originals.push((j.media, v)),
                    None if going => kept.push(j.from.clone()),
                    None => {}
                }
            }
            Err(_) if (c.cancelled)() => {
                stopped = true;
                break;
            }
            Err(e) => failed.push(json!({"media": mid(j.media), "name": m.name, "error": format!("{e:#}")})),
        }
    }
    // linking happens only for what is whole
    let infos: Vec<(Id, PathBuf, Option<(Time, Time)>, MediaInfo)> = made
        .iter()
        .filter_map(|(id, to, cut)| match there.get(id).and_then(|v| v.iter().find(|x| !x.2.is_file())).map_or_else(|| pn_gpu::autorelease(|| pn_media::probe_as(to, &read_as(&p.media[id], *cut))), |x| Err(anyhow!("{}: {}", x.2.display(), "it is not there"))) {
            Ok(i) => Some((*id, to.clone(), *cut, i)),
            Err(e) => {
                failed.push(json!({"media": mid(*id), "name": p.media[id].name, "error": format!("the copy cannot be read: {e:#}")}));
                None
            }
        })
        .collect();
    let mut info = json!({});
    // what somebody has done meanwhile stands: a copy that does not fit any more is not linked
    let not: std::cell::RefCell<Vec<(Id, String)>> = Default::default();
    let begun_as = |id: &Id| jobs.iter().find(|j| j.media == *id);
    // (what was whole before it was stopped is linked; whoever is gone waits for nothing)
    let link = |p: &mut Project| {
        let uses = if infos.iter().any(|x| x.2.is_some()) { needs::uses(p, &[]) } else { Default::default() };
        let why = |id: &Id, cut: Option<(Time, Time)>| {
            let part = cut.and_then(|_| around([cut, begun_as(id)?.used, begun_as(id)?.want]));
            let apart = || cut.filter(|c| tied::from(p, *id, c.0) != c.0).map(|_| "something lies beside its pictures by now".to_string());
            late(p, &begun.media[id], &uses, part).or_else(apart)
        };
        let no: Vec<(Id, String)> = infos.iter().filter_map(|x| Some((x.0, why(&x.0, x.2)?))).collect();
        let fits = || infos.iter().filter(|x| !no.iter().any(|n| n.0 == x.0));
        // (its named states have the whole of it, where that lies)
        let lie = fits().map(|(id, to, cut, _)| (*id, (begun.media[id].path.clone(), if going && cut.is_none() { to.to_string_lossy().into_owned() } else { begun.media[id].path.clone() }))).collect();
        pn_model::named::stay(p, &lie);
        for (id, to, cut, i) in fits() {
            if let Some((x, y)) = cut {
                shift(p, *id, &Cut { from: *x, to: *y });
            }
            let run = cut.and_then(|c| trim::run_part(&begun.media[id], c));
            let m = p.media_mut(*id)?;
            if let Some(r) = run {
                m.info.meta.insert("sequence.first".into(), r.first.to_string());
            }
            m.path = to.to_string_lossy().into_owned();
            (m.info.fingerprint, m.info.file_size, m.info.mtime_ns) = (i.fingerprint, i.file_size, i.mtime_ns);
            m.info.members = i.members.clone();
            m.offline = false;
        }
        *not.borrow_mut() = no;
        Ok(())
    };
    if !infos.is_empty() {
        go_along(app, infos.iter().filter_map(|x| Some((x.0, x.2?.0))), &link);
        if not.borrow().len() < infos.len() {
            match life::part(|| app.mutate(a, if going { "Move media" } else { "Consolidate media" }, &link)) {
                Ok(x) => info = x.1,
                // (nothing is linked: expect_rev, and somebody has edited)
                Err(e) => {
                    let used = needs::all_files(&app.project());
                    there.values().for_each(|v| unmade(&dir, v, &used));
                    return Err(e);
                }
            }
        }
    }
    let not = not.borrow().clone();
    failed.extend(not.iter().map(|(id, why)| json!({"media": mid(*id), "name": begun.media[id].name, "error": format!("{why}: it was left as it is, and can be copied again")})));
    let infos: Vec<_> = infos.iter().filter(|x| !not.iter().any(|n| n.0 == x.0)).collect();
    let left: Vec<&Vec<Put>> = there.iter().filter(|x| !infos.iter().any(|i| i.0 == *x.0)).map(|x| x.1).collect();
    if !left.is_empty() {
        let used = needs::all_files(&app.project());
        left.into_iter().for_each(|v| unmade(&dir, v, &used))
    }
    let (mut removed, mut in_use) = (vec![], vec![]);
    if going {
        let linked: Vec<Id> = infos.iter().map(|i| i.0).collect();
        // whatever the film has another use for: as a picture of a run, a piece of a recording, a watermark, in a named state
        let used: std::collections::HashSet<(u64, u64)> = needs::all_files(&app.project()).iter().filter_map(|f| id_of_file(f)).collect();
        // (at this moment, each file of it: a disk may be gone by now, and somebody may have tidied up)
        let copied = |id: &Id, f: &Path| {
            let long = |f: &Path| std::fs::metadata(f).ok().filter(|m| m.is_file()).map(|m| m.len());
            there.get(id).is_some_and(|v| v.iter().any(|x| x.0 == f && long(&x.2).is_some_and(|n| long(f) == Some(n))))
        };
        for (id, files) in originals.iter().filter(|o| linked.contains(&o.0)) {
            for (f, was) in files {
                life::part(life::check)?;
                // (two items of it went)
                if removed.contains(f) {
                    continue;
                }
                if same(f).as_ref() != Some(was) {
                    failed.push(json!({"media": mid(*id), "error": format!("{} was copied and linked, but not removed: it is another file now", f.display())}));
                    continue;
                }
                if id_of_file(f).is_some_and(|i| used.contains(&i)) {
                    in_use.push(f.clone());
                    continue;
                }
                if !copied(id, f) {
                    failed.push(json!({"media": mid(*id), "error": format!("{} was not removed: its copy does not lie there any more", f.display())}));
                    continue;
                }
                match std::fs::remove_file(f) {
                    Ok(()) => {
                        life::did(|| format!("{} was removed", f.display()));
                        removed.push(f.clone())
                    }
                    Err(e) => failed.push(json!({"media": mid(*id), "error": format!("{} was copied and linked, but not removed: {}", f.display(), pn_engine::walk::why(&e))})),
                }
            }
        }
    }
    let mut o = json!({"linked": infos.iter().map(|(id, to, cut, _)| json!({"media": mid(*id), "path": to, "part_s": cut.map(|c| [packages::round(c.0), packages::round(c.1)])})).collect::<Vec<_>>(), "failed": failed});
    if stopped {
        o["cancelled"] = json!(true);
        o["note"] = json!("what was whole by then is linked; run it again for the rest");
    }
    if going {
        o["removed"] = json!(removed);
        if !kept.is_empty() {
            o["originals_stay"] = json!(kept);
            o["note"] = json!("of these only a part was copied (handles): the originals stay where they are");
        }
        if !in_use.is_empty() {
            o["in_use"] = json!(in_use);
            o["in_use_note"] = json!("these were copied and stay where they are as well: something else in this project uses them (another item, a run of pictures, a recording of several files, a picture in a title, a snapshot)");
        }
        o["undo"] = json!("undo links the old places again, where the files are no more: media_relink(op=auto, folders=[the new folder]) or redo");
    }
    Ok(with(info, o))
}
/// How a copy is read: as the recording was, and a run that was cut from its first picture on.
fn read_as(m: &MediaItem, cut: Option<(Time, Time)>) -> pn_model::Decode {
    let mut d = m.source();
    if let (Some(r), pn_model::Pictures::Run { rate, shape, .. }) = (cut.and_then(|c| trim::run_part(m, c)), d.pictures) {
        d.pictures = pn_model::Pictures::Run { first: r.first, frames: r.frames, rate, shape }
    }
    d
}
/// Which file it is, whatever it is called.
fn id_of_file(f: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(f).ok().map(|x| (x.dev(), x.ino()))
}
/// What a file has besides its bytes goes with it: tags and comments of the Finder, its icon, who may read it, when it was made.
fn worn(from: &Path, to: &Path) {
    let wear = |f: std::fs::File| {
        let left = sys::wear(from, &f);
        // (what is written of it changes its time)
        let _ = std::fs::metadata(from).and_then(|m| f.set_modified(m.modified()?));
        left
    };
    let left = std::fs::File::options().write(true).open(to).map_or(vec!["what it has besides its bytes".into()], wear);
    if !left.is_empty() {
        output::say(format!("{}: {} could not be kept", to.display(), left.join(", ")))
    }
}
/// What was measured in recordings is there under the names of the files that take their places, before anybody draws them.
pub(super) fn go_along(app: &App, cut: impl Iterator<Item = (Id, Time)>, link: &dyn Fn(&mut Project) -> Result<()>) {
    let was = app.project();
    let mut now = Project::clone(&was);
    if link(&mut now).is_ok() {
        for (id, d) in cut {
            let r = was.media.get(&id).and_then(|m| m.info.video.first()).map(|v| v.rate).filter(|r| r.num > 0);
            tied::measured(&was, &now, id, -r.map_or(0, |r| r.to_frame_round(d)))
        }
    }
}
// ------------------------------------------------------------------ transcodes
/// A transcode that is being rendered: what it becomes when it is done.
struct Pending {
    /// The application that started it (`App::session`): the list is of the process, and another application in it, with a copy of the project
    /// perhaps (two windows, an agent's session beside the person's), gives its jobs the same numbers and has nothing to do with it.
    app: u64,
    project: String,
    job: Id,
    media: Id,
    path: PathBuf,
    part: (Time, Time),
    /// What it was when that was begun, and what of it was used then.
    was: Arc<MediaItem>,
    used: Option<(Time, Time)>,
    /// What of the recording is not in it.
    left: Vec<String>,
}
static PENDING: parking_lot::Mutex<Vec<Pending>> = parking_lot::Mutex::new(vec![]);
fn transcode(app: &App, a: &Args) -> Result<Value> {
    let (p, jobs, mut failed) = chosen(app, a)?;
    let dir = target(&p, a)?;
    let codec = serde_json::from_value(json!(a.str("codec").unwrap_or("prores422")))?;
    let mut out = vec![];
    for j in &jobs {
        let m = &p.media[&j.media];
        if !m.info.has_video() || m.info.is_still() {
            failed.push(json!({"media": mid(j.media), "name": m.name, "error": "it has no moving picture; copy takes it along"}));
            continue;
        }
        let r = (|| -> Result<Value> {
            let (proj, seq) = analysis::source_timeline(&p, m);
            let rate = seq.rate;
            let end = seq.duration();
            let (x, y) = j.want.unwrap_or((Time::ZERO, end));
            let (x, y) = (rate.snap_down(x.max(Time::ZERO)), rate.from_frame(rate.to_frame(y.min(end) - Time(1)) + 1));
            ensure!(x < y, "nothing of it is used");
            let mut s = Sequence::clone(&seq);
            for t in s.tracks_mut() {
                for c in &mut Arc::make_mut(t).clips {
                    let c = Arc::make_mut(c);
                    (c.src_in, c.dur, c.start) = (x, y - x, Time::ZERO);
                }
            }
            (s.start_tc, s.mark_in, s.mark_out) = (s.start_tc + x, None, None);
            let s = Arc::new(s);
            let mut proj = Project::clone(&proj);
            proj.sequences.insert(s.id, s.clone());
            let (set, left) = copy_of::settings(m, codec);
            let path = pn_engine::job::free_path(&dir.join(format!("{}.mov", file_stem(&m.path))));
            let job = app.engine.exporter.add_snapshot(Arc::new(proj), s, &path, set, false)?;
            let mut o = json!({"media": mid(j.media), "job": format!("job:{job}"), "path": path, "part_s": [packages::round(x), packages::round(y)]});
            if !left.is_empty() {
                (o["left_out"], o["note"]) = (json!(left), json!("without all of its sound the copy does not take the place of the recording: it is written beside, and not linked"))
            }
            PENDING.lock().push(Pending { app: app.session, project: p.uuid.clone(), job, media: j.media, path: path.clone(), part: (x, y), was: m.clone(), used: j.used, left });
            Ok(o)
        })();
        match r {
            Ok(v) => out.push(v),
            Err(e) => failed.push(json!({"media": mid(j.media), "name": m.name, "error": format!("{e:#}")})),
        }
    }
    Ok(json!({"jobs": out, "failed": failed, "note": "media_manage(op=status) links them when they are done"}))
}
fn status(app: &App, a: &Args) -> Result<Value> {
    let p = app.project();
    let (mut linked, mut failed, mut rendering) = (vec![], vec![], vec![]);
    // (only its own: those of other applications stay in the list, unseen)
    let list: Vec<Pending> = {
        let mut all = PENDING.lock();
        let (mine, others) = std::mem::take(&mut *all).into_iter().partition(|x: &Pending| x.app == app.session);
        *all = others;
        mine
    };
    let mut keep = vec![];
    for x in list {
        if x.project != p.uuid {
            keep.push(x);
            continue;
        }
        match app.engine.exporter.status(x.job) {
            Some(s) if s.live() => {
                rendering.push(json!({"media": mid(x.media), "path": x.path, "progress": s.progress}));
                keep.push(x);
            }
            Some(s) if s.state != JobState::Done => failed.push(json!({"media": mid(x.media), "path": x.path, "error": s.error})),
            s => {
                let path = s.filter(|s| !s.path.is_empty()).map_or(x.path.clone(), |s| s.path.into());
                match link(app, a, &x, &path) {
                    Ok(()) => linked.push(json!({"media": mid(x.media), "path": path})),
                    Err(e) => failed.push(json!({"media": mid(x.media), "path": path, "error": format!("{e:#}")})),
                }
            }
        }
    }
    PENDING.lock().extend(keep);
    Ok(json!({"linked": linked, "failed": failed, "rendering": rendering}))
}
fn link(app: &App, a: &Args, x: &Pending, path: &Path) -> Result<()> {
    ensure!(x.left.is_empty(), "the copy has not all of the recording and is not linked: {}", x.left.join("; "));
    let new = import::item(path)?;
    let link = |p: &mut Project| {
        let old = p.media.get(&x.media).cloned().with_context(|| format!("media:{} is gone", x.media))?;
        copy_of::fits(&old.info, &new.info)?;
        // (what somebody has done meanwhile stands)
        if let Some(why) = late(p, &x.was, &needs::uses(p, &[]), around([Some(x.part), x.used])) {
            bail!("{why}: it was left as it is, and the copy is not linked")
        }
        let was = p.clone();
        pn_model::named::stay(p, &[(x.media, (old.path.clone(), old.path.clone()))].into());
        shift(p, x.media, &Cut { from: x.part.0, to: x.part.1 });
        let m = p.media_mut(x.media)?;
        m.path = path.to_string_lossy().into_owned();
        let meta = std::mem::replace(&mut m.info, new.info.clone()).meta;
        // the picture still has the camera's code values, and what the camera wrote about the take
        (m.info.color_space, m.info.color_confidence, m.info.color_reason, m.info.range_hint) = (old.info.color_space.clone(), old.info.color_confidence, old.info.color_reason.clone(), old.info.range_hint);
        for (k, v) in meta.into_iter().filter(|(k, _)| !k.starts_with("ftyp") && !k.starts_with("video.") && k.as_str() != "encoder") {
            m.info.meta.entry(k).or_insert(v);
        }
        if m.info.reel.is_empty() {
            m.info.reel = old.info.reel.clone();
        }
        m.offline = false;
        // (the new file may have a timecode where the old one had none, and is no run of numbered pictures)
        tied::keep(&was, p, x.media, x.part.0);
        Ok(())
    };
    go_along(app, std::iter::once((x.media, x.part.0)), &link);
    app.mutate(a, "Transcode media", &link)?;
    Ok(())
}
fn extract(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let p = app.project();
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
    // all of them are there, before the first is written
    crate::there::media(&p, &ids)?;
    let dir = target(&p, a)?;
    let d = if a.str("depth") == Some("32f") { bwf::Depth::Float32 } else { bwf::Depth::Int24 };
    let (mut made, mut failed) = (vec![], vec![]);
    for (k, id) in ids.iter().enumerate() {
        let m = p.media.get(id).with_context(|| format!("no media:{id}"))?;
        let to = pn_engine::job::free_path(&dir.join(format!("{}.wav", file_stem(&m.path))));
        let r = bwf::extract(m, &to, d, &mut |f| {
            (c.progress)((k as f64 + f) / ids.len() as f64, &m.name);
            ensure!(!(c.cancelled)(), "cancelled");
            Ok(())
        });
        match r.and_then(|to| Ok((import::item(&to)?, to))) {
            Ok((mut n, to)) => {
                n.bin = m.bin;
                n.fields = m.fields.clone();
                made.push((*id, n, to));
            }
            Err(e) if (c.cancelled)() => return Err(e),
            Err(e) => failed.push(json!({"media": mid(*id), "name": m.name, "error": format!("{e:#}")})),
        }
    }
    if made.is_empty() {
        return Ok(json!({"made": [], "failed": failed}));
    }
    let (new, info) = app.mutate(a, "Extract sound", |p| Ok(made.iter().map(|x| p.add_media(x.1.clone())).collect::<Vec<_>>()))?;
    Ok(with(info, json!({"made": new.iter().zip(&made).map(|(n, x)| json!({"media": mid(*n), "from": mid(x.0), "path": x.2})).collect::<Vec<_>>(), "failed": failed})))
}
