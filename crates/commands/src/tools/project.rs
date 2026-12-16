use super::*;
use crate::unsaved;
use pn_model::limits;
use std::path::Path;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "project", title: "Project", zh: "项目", core: true, ro: false, destr: true, idem: false, ops: &["new", "open", "save", "save_as", "close", "autosave", "recover", "validate", "save_copy", "versions", "restore", "archive", "take_over", "recent", "recent_remove", "forget", "activate", "opened", "copy", "paste", "revert", "merge", "seal"],
            desc: "Project lifecycle. op=new(name?, path?, rate?, size? [w,h]) starts an empty project; open(path) (notes: what was damaged and has been repaired, not saved yet; a file that cannot be repaired is refused, with version= an older state of it opens in its place); save; save_as(path); files that exist are replaced only with overwrite=true. A file that was renamed or moved while it is open is saved where it is now (moved_from says so); one that cannot be found is not made again without overwrite=true. A project that another process has open is read, not written (held_by says who): take_over takes it over. A file that changed on disk since it was read is not written over (save with overwrite=true does, what was there goes into the backups). autosave; recover lists work that is in no file (or opens one of the list with path: nothing is written before it is saved); open names what belongs to its file (unsaved_work: who, when, how many edits): nobody else writes over it or removes it; forget(path) throws one of them away (it is kept for 30 days); validate checks the structure and lists what is missing or has no effect (media, measurements of stabilised clips, masks, LUTs, fonts, effects, keyframes); close = new empty project; save_copy(path) writes a second file and keeps working on the first; versions(path?) lists restore points and backups, with path those of a file that is not open (they are found by what the film is, also when it was renamed or moved; other_projects: of others that were here); open of a backup, an autosave or a thing in Removed by its own path opens a copy without a file; a save over what this was not made from (an older version was opened, work was put back over a newer film) keeps that apart: replaced in the answer, forget(path) throws it away; restore(path) brings one back as one undoable step; archive(path folder, media=true) copies the project and every file it uses into an empty folder; recent lists the projects that were open on this Mac, newest first (name, path, opened_unix, poster: a picture file, missing: the file is not there); recent_remove(path) takes one off that list, the file stays. Unsaved changes are kept in an autosave before new/open/close replace the project (unless discard=true: they are thrown away). Several projects: open(path, beside=true) keeps the one that is open in memory beside it; opened lists them; activate(id) works in another one, at once, with its undo history; close(id) closes one of several. copy(ids: media, timelines, bins) and, in another project, paste(bin?) take things of the pool over, with all that they need (clips of a timeline: edit copy, paste). open(path, readonly=true) looks at a project: edits are refused, the file is not written and stays for others to open. revert goes back to what is saved (history op=redo brings it back). merge(base, b, a?=now) brings two states together that went their own ways from base (a state: now, snapshot:<name>, step:3, or a file): what only one changed is taken, what both changed is listed as conflicts and nothing is done, until resolve={\"clip:12.video.opacity\": \"a\" or \"b\"} or prefer=a|b decides; with a file as a, what comes out is written to path. seal locks the project with a key in the keychain of this Mac (its file, states and unsaved work are encrypted from now on; seal on=false ends it), open(path, recovery) opens it on another Mac.",
            schema: || obj(json!({"name": st("Project name."), "path": st("Project file path (.pounce)."), "version": st("open: a file of op=versions, opened in the place of path and not saved yet."), "rate": st("Frame rate for new timelines, e.g. \"60\", \"23.976\", \"30000/1001\"."), "size": nums("[width, height] for new timelines."), "overwrite": boolean("Replace an existing file."), "discard": boolean("Do not keep unsaved work of your own; forget: whose it is wants that; of an agent, revert, restore, merge, open, new, recover and close: the person has said that what they made and did not save may be given up (it is kept as a state of the film first)."), "media": boolean("archive: copy media files too (default true)."), "beside": boolean("open, new: keep the open project open too."), "readonly": boolean("open: look at it only."), "recovery": secret("open: the code of a locked project."), "on": boolean("seal: false ends it."), "id": st("activate, close: project:3 of op=opened, its name or file."), "ids": strs("copy: media:7, timeline:3, bin:2."), "bin": st("paste: bin."), "base": st("merge: the state that both come from."), "a": st("merge: now (default) or a file."), "b": st("merge: the other state or file."), "resolve": free("merge: {conflict: \"a\" or \"b\"}."), "prefer": en(&["a", "b"], "merge: for all other conflicts.")})),
            run: project }.into(),
        D { name: "project_get", title: "Project state", zh: "项目状态", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Structured project state: name, path, revision, unsaved flag, settings, color management, timelines, media counts, bins, render queue, active timeline, playhead. fields limits the sections returned (project, color, timelines, media, bins, history, jobs, cameras).",
            schema: || obj(json!({"fields": strs("Sections to return; default all except history."), "format": en(&["full", "compact"], "compact: bins and timelines as lines."), "max_tokens": int("Answer no longer than this; left_out says what is missing.")})), run: project_get }.into(),
        D { name: "project_settings", title: "Project settings", zh: "项目设置", core: true, ro: false, destr: false, idem: true, ops: &["get", "set"],
            desc: "op=get reads, op=set changes project defaults and the settings of the active timeline. values: {name, notes, rate, size:[w,h], sample_rate: 48000, scaling: fit|fill|stretch|none (of pictures of another shape), decode: full|half|quarter (how large ProRes, CineForm, JPEG 2000 and RAW are decoded while this project plays, on this Mac, CineForm and JPEG 2000 at most half; what is rendered is always whole, no step of the history), pixel_aspect (width of a pixel over its height: 1:1, 4:3, 1.5, pal_wide; size is in such pixels), monitoring: {loudness_lufs, true_peak} what the loudness meters aim at, lut_dirs:[..]} for the project and its new timelines, {timeline_rate, timeline_size:[w,h], timeline_pixel_aspect, timeline_sample_rate, start_timecode, drop_frame} for the timeline. Changing timeline_rate re-snaps clips to the new frame grid.",
            schema: || obj(json!({"values": free("Settings to change."), "timeline": tl_s()})), run: settings }.into(),
        D { name: "history", title: "Undo history", zh: "历史记录", core: true, ro: false, destr: false, idem: false, ops: &["list", "undo", "redo", "jump", "revert", "log", "export_log", "runs", "steps", "replay"],
            desc: "Undo/redo. op=undo(count?=1), redo(count?) of your own steps, list(limit?, actor?, state?), jump(index) over anybody's. state=true adds a hash of each state, which is the same whenever that step is the current one. Of one editor only: undo(actor, count?) takes back the last steps of a person or an agent (\"person\", \"agent:claude\") and keeps what others did since; revert(index) takes back one step; both refuse with the reason when later steps build on it, and can be rehearsed with dry_run. log lists every call of agents with arguments and result (actor?, tool?, changes?, failed?, limit?, before?, format=full) ; export_log(path, the same filters). What an agent did as it can be watched: runs(limit?), steps(run?); replay(run?, step?, move?) shows it in the window and is the person's alone.",
            schema: || obj(json!({"count": int("Steps."), "index": int("History index (list shows them)."), "limit": int("Entries to list (newest last)."), "state": boolean("Add hashes of the states."), "actor": st("person, agent:<client>, cli."), "tool": st("log: only this tool."), "changes": boolean("log: only calls that changed something."), "failed": boolean("log: only calls that failed."), "before": int("log: only calls with a smaller number."), "format": en(&["compact", "full"], "log: one line per call, or everything."), "path": st("export_log: file (.jsonl)."), "overwrite": boolean("Replace an existing file."), "run": st("steps, replay: one of runs; the last one when it is left out."), "step": int("replay: which step, from 1."), "move": en(&["open", "step", "play", "pause", "next", "back", "close"], "replay: what it does; open when it is left out.")})), run: history }.into(),
    ]
}
/// What is open and not saved is kept before something else takes its place. What cannot be kept is not given up: then nothing happens at all.
/// `not`: an autosave that is being read.
/// `seen`: the revision when the call began.
fn keep(app: &App, a: &Args, seen: u64, not: Option<&Path>) -> Result<Held> {
    // (what others made here is given up with their word only, and kept as a state first)
    if let Some(k) = crate::unsaved::given_up(app, a, &format!("project(op={})", a.op()))? {
        crate::value::warn(format!("what others made here and did not save is kept as a state of the film: {}", k["note"].as_str().unwrap_or_default()))
    }
    // (and what others made and was undone: its state, as a step drops it)
    if !app.rehearsing(a) {
        app.engine.doc.keep_undone()?
    }
    let me = pn_model::actor();
    let others = if me.starts_with("agent:") { app.engine.doc.unsaved_of_others(&me) } else { vec![] };
    let discard = a.bool("discard") == Some(true);
    if discard && !others.is_empty() {
        // it is thrown away by who made it
        crate::value::warn(format!("not thrown away: it is also the work of {}. it is kept, see previous_autosaved_to", others.join(", ")))
    } else if discard {
        // (the window has a journal of its own for what a person leaves; what is not in there is kept)
        let window = me == "person";
        return Ok(Held { kept: None, rev: if window { app.engine.doc.kept_rev() } else { seen }, discard: !window });
    }
    let doc = &app.engine.doc;
    let rev = doc.revision();
    let kept = doc.prepare_autosave(not).with_context(|| format!("the unsaved changes of '{}' could not be kept, nothing was changed (project op=save or save_as saves them, discard=true gives them up)", doc.snapshot().name))?;
    Ok(Held { kept, rev, discard: false })
}
/// The unsaved state that was kept, and the revision up to which it is that, or is not wanted.
struct Held {
    kept: Option<pn_model::Kept>,
    rev: u64,
    /// What was kept of it before is thrown away.
    discard: bool,
}
/// Another project takes the place of the open one. Everything that can fail is behind: the old one is kept, the new one was read or written. What it says of
/// the person's decisions is what it says: their last word about a voice is kept on this Mac (`pn_model::voice_words`).
fn switch(app: &App, next: pn_model::Ready, held: Held) -> Result<Left> {
    life::whole(|| switched(app, next, held))
}
fn switched(app: &App, next: pn_model::Ready, mut held: Held) -> Result<Left> {
    rolling::end(app);
    let mut kept = held.kept.take().map(|k| app.engine.doc.keep_now(k)).transpose()?;
    // what was taken up and not changed is still where it was
    if kept.is_none() && !held.discard && app.engine.doc.dirty() {
        kept = app.engine.doc.taken_up().filter(|f| f.exists())
    }
    // somebody else edited while the next project was written
    let now = app.engine.doc.revision();
    if held.rev != now && !held.discard {
        kept = app.engine.doc.autosave()?.or(kept);
        held.rev = now
    }
    app.engine.playback.pause();
    app.engine.source.pause();
    app.engine.frames.close_all();
    app.met.lock().extend(app.engine.doc.path());
    let discarded = match held.discard.then(|| app.engine.doc.give_up()) {
        Some(Err(e)) => {
            crate::value::warn(format!("what is thrown away could not be kept for a while: {e:#}"));
            None
        }
        Some(Ok(to)) => to,
        None => None,
    };
    app.past.catch_up();
    // and until this very moment, also while it was thrown away
    if let Some(b) = app.engine.doc.switch_from(next, held.rev) {
        match Document::keep_behind(b) {
            Ok(f) => kept = Some(f),
            Err(e) => crate::value::warn(format!("what was edited while another project was opened could not be kept: {e:#}")),
        }
    }
    crate::bound::moved_on(&app.engine.doc);
    life::did(|| format!("'{}' was opened", app.engine.doc.snapshot().name));
    Ok(Left { kept, discarded })
}
/// What is kept was opened as a copy: it is said what it is, and its own film is this project's to write.
fn copied(app: &App, o: &mut Value, path: &Path) {
    let work = pn_model::unsaved::read(path).filter(|_| pn_model::saves::kept(path) != Some(pn_model::saves::Kept::Removed));
    let found = versions::copy_told(o, path);
    // (a copy of one that lies elsewhere: the film that it names itself)
    let named = || work.as_ref().and_then(|w| w.of.clone().filter(|f| versions::identity(f).is_some_and(|i| i.0 == w.uuid)));
    let film = if pn_model::saves::kept(path).is_none() { named() } else { found.as_ref().and_then(|f| f.film.clone()) };
    if let Some(w) = &work {
        unsaved::opened(o, w, film.as_deref(), found.is_some_and(|f| !f.maybe.is_empty()))
    }
    // one, when it is known which
    if let Some(f) = film {
        crate::files::own_file(app, &f, &app.engine.doc.snapshot().uuid);
    }
}
/// What stood in the film was not what this was made from: where it is, and how it is had back.
fn apart_told(o: &mut Value, film: &Path, state: &Path) {
    let id = versions::of_file(film).own.into_iter().find(|p| p.path == state).map(|p| p.id);
    let f = film.display();
    let back = id.as_ref().map_or(format!("project(op=open, path={}) opens it as a copy", state.display()), |i| format!("project(op=open, path={f}, version={i}) opens it in the place of the film"));
    o["replaced"] = json!({"path": state, "version": id, "note": format!("what stood in {f} was not what this was made from: it is kept here, and no save turns it out. {back}; project(op=forget, path={}) throws it away, else it stays for 13 weeks", state.display())});
}
/// What became of the unsaved work of the project before.
struct Left {
    kept: Option<std::path::PathBuf>,
    discarded: Option<std::path::PathBuf>,
}
impl Left {
    fn tell(self, o: &mut Value) {
        o["previous_autosaved_to"] = json!(self.kept);
        if let Some(d) = self.discarded {
            o["discarded_to"] = json!(d)
        }
    }
}
pub(super) fn size_of(v: &Value) -> Result<(u32, u32)> {
    let side = |i: usize| v[i].as_u64().or_else(|| v[i].as_f64().filter(|x| x.fract() == 0.0 && *x >= 0.0).map(|x| x as u64));
    let [lo, hi] = limits::SIDE.map(u64::from);
    let pair = v.as_array().is_some_and(|a| a.len() == 2);
    let (w, h) = side(0).zip(side(1)).filter(|_| pair).with_context(|| no_size(v))?;
    ensure!((lo..=hi).contains(&w) && (lo..=hi).contains(&h), "frame size {w}x{h} is out of range ({lo} to {hi})");
    Ok((crate::value::even("size.w", w as u32), crate::value::even("size.h", h as u32)))
}
pub(super) fn no_size(v: &Value) -> String {
    let [lo, hi] = limits::SIDE;
    format!("size must be [width, height], each {lo} to {hi}, not {v}")
}
fn project(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let doc = &app.engine.doc;
    let seen = doc.revision();
    Ok(match a.op() {
        "new" | "close" => {
            let besides = a.op() == "new" && a.bool("beside") == Some(true);
            ensure!(!besides || a.bool("discard") != Some(true), "beside=true keeps the open project as it is: there is nothing to discard");
            if a.op() == "close" && let Some(o) = together_files::close(app, a)? {
                return Ok(o.into());
            }
            // closing leaves an empty project without a place
            let path = a.str("path").filter(|_| a.op() == "new").map(project_path).transpose()?;
            let mut p = Project { name: a.str("name").unwrap_or("Untitled").into(), ..Project::for_new() };
            templates::begin(&mut p);
            if let Some(r) = a.str("rate") { p.default_rate = crate::reasons::frame_rate(r, "rate")? }
            if let Some(s) = a.get("size") { set_default_frame(&mut p, Some(size_of(s)?), None)? }
            p.default_chosen |= a.get("rate").is_some() || a.get("size").is_some();
            let fresh = path.as_deref().is_some_and(|f| crate::files::fresh(app, f));
            let left = path.as_deref().filter(|f| !f.exists()).and_then(|f| versions::left_here(f, None));
            let p = if p.next_id > 1 { p.begun() } else { p };
            // written first; the open project is let go of when there is nothing left that can fail
            let draft = path.as_deref().map(|f| doc.prepare(p.clone(), f, a.bool("overwrite") == Some(true))).transpose()?;
            let kept = if besides { None } else { Some(keep(app, a, seen, None)?) };
            let kept = life::whole(|| {
                let next = match draft {
                    Some(d) => d.commit()?,
                    None => pn_model::Ready::new(p),
                };
                match kept {
                    Some(kept) => switch(app, next, kept),
                    None => together_files::beside(app, next).map(|_| Left { kept: None, discarded: None }),
                }
            })?;
            if let Some(path) = path {
                if fresh {
                    crate::files::remember_of(app, &path, Some(doc.snapshot().uuid.clone()))
                }
                here(app)
            }
            let mut o = json!({"rev": doc.revision(), "name": doc.snapshot().name, "path": doc.snapshot().path});
            left.into_iter().for_each(crate::value::warn);
            kept.tell(&mut o);
            unsaved::many(&mut o);
            o
        }
        "open" => {
            // (what opening takes, for perf_stats scope=project)
            let _took = pn_base::perf::scope("project.open");
            let path = abs_path(a.need("path")?);
            let (besides, reading) = (a.bool("beside") == Some(true), a.bool("readonly") == Some(true));
            if let Some(code) = a.str("recovery") {
                pn_model::sealed::recover_for(code, &path)?;
            }
            // one that is open here is worked in as it is
            if let Some(id) = together_files::open_here(app, &path).filter(|i| a.str("version").is_none() && (besides || *i != doc.opened())) {
                ensure!(a.bool("discard") != Some(true), "{} is open here ({}): nothing is discarded by opening it. project(op=activate) works in it, project(op=close, id, discard) closes it", path.display(), doc.beside_at(&path).unwrap_or_default());
                ensure!(!reading, "{} is open here to be worked on: close it first (project op=close)", path.display());
                together_files::activate(app, id)?;
                here(app);
                let p = doc.snapshot();
                return Ok(json!({"rev": doc.revision(), "name": p.name, "path": p.path, "media": p.media.len(), "timelines": p.sequences.len(), "projects": together_files::list(app), "note": "it was open here: this is how it is, with what is not saved. project(op=revert) goes back to the file"}).into());
            }
            let next = match a.str("version") {
                Some(v) => pn_model::Ready::older(&path, &versions::version_of(&path, &versions::of_file(&path), v)?)?,
                None => pn_model::Ready::read(&path).map_err(|e| crate::refused::with_way_out(e, &path))?,
            };
            let next = if reading { next.reading() } else { next };
            let had = versions::identity(&path).is_none_or(|i| crate::foreign_facts::had(&i.0));
            let kept = if besides {
                together_files::beside(app, next)?;
                Left { kept: None, discarded: None }
            } else {
                let kept = keep(app, a, seen, None)?;
                switch(app, next, kept)?
            };
            if !had {
                crate::foreign_facts::note(&doc.snapshot())
            }
            here(app);
            closely(app, c);
            app.project_event("project.opened");
            let p = doc.snapshot();
            let mut o = json!({"rev": doc.revision(), "name": p.name, "path": p.path, "media": p.media.len(), "timelines": p.sequences.len(), "offline_media": p.media.values().filter(|m| m.offline).map(|m| json!({"id": mid(m.id), "path": m.path})).collect::<Vec<_>>()});
            kept.tell(&mut o);
            if reading {
                o["read_only"] = json!(true);
                o["note"] = json!("opened to be looked at: edits are refused and nothing is written. project(op=save_as) makes a copy that can be changed")
            }
            if besides {
                o["projects"] = together_files::list(app)
            }
            if p.path.is_empty() {
                copied(app, &mut o, &path)
            }
            unsaved::told(&mut o, Path::new(&p.path));
            unsaved::many(&mut o);
            let r = super::media::replaced(p.media.values());
            if !r.is_empty() {
                o["replaced_media"] = json!(r);
            }
            // (programs of custom nodes from elsewhere: opened, played without them, and said)
            let code = super::comp_code::not_drawn(&p);
            if !code.is_empty() {
                o["code"] = json!(code);
            }
            through(&path, Path::new(&p.path), elsewhere(doc, o))
        }
        op @ ("save" | "save_as") => {
            let to = if op == "save" { a.str("path") } else { Some(a.need("path")?) };
            let to = to.map(project_path).transpose()?;
            // (its own file is where it is now: it may have been moved while it was open)
            let fresh = crate::files::fresh(app, &to.clone().unwrap_or_else(|| crate::files::own_place(app)));
            let was = doc.path();
            let names = to.clone().or_else(|| doc.path()).map_or(0, |f| pn_model::guard::names(&f));
            let taken = doc.taken_up();
            // (a film that comes back to its place has left those itself)
            let me = doc.path().is_none().then(|| doc.uuid());
            let left = to.as_deref().filter(|f| !f.exists()).and_then(|f| versions::left_here(f, me.as_deref()));
            let before = doc.snapshot();
            let path = if a.bool("overwrite") == Some(true) { doc.save_over(to.as_deref()) } else { doc.save(to.as_deref()) }?;
            // (folders that were chosen on this Mac stay chosen under another name)
            if to.is_some() {
                if let Err(e) = pn_engine::chosen::carry(&before, &doc.snapshot()) {
                    logw!("project", "{e:#}")
                }
                app.engine.cache.look_again()
            }
            if fresh {
                crate::files::remember_of(app, &path, Some(doc.snapshot().uuid.clone()))
            }
            if to.is_some() {
                here(app)
            }
            // single timelines have copies of their own, also without a window
            super::snapshots::keep_changed(&Project::default(), &doc.snapshot());
            app.project_event("project.saved");
            let mut o = json!({"saved": path, "rev": doc.revision()});
            // (what others saved comes in with a save of a shared film: programs of custom nodes in it are from elsewhere)
            let code = super::comp_code::came_with(&before, &doc.snapshot());
            if !code.is_empty() {
                o["code"] = json!(code)
            }
            if let Some(f) = doc.kept_apart() {
                apart_told(&mut o, &path, &f)
            }
            left.into_iter().for_each(crate::value::warn);
            if let Some(t) = taken.filter(|t| !t.exists()) {
                o["no_longer_unsaved"] = json!(t)
            }
            // (a link that was put in its place is told of below)
            let link = |f: &Path| std::fs::symlink_metadata(f).is_ok_and(|m| m.file_type().is_symlink());
            let given = to.clone().or_else(|| was.clone()).unwrap_or_else(|| path.clone());
            if let Some(was) = was.filter(|w| to.is_none() && *w != path && !link(w)) {
                versions::settle(&doc.snapshot());
                o["moved_from"] = json!(was);
                o["note"] = json!(format!("{} was renamed or moved while it was open: this file is the project now, nothing was written in its old place", was.display()));
            }
            if names > 1 {
                o["note"] = json!(format!("{} had {names} names (hard links): this one is a separate file now, the others keep what they had", path.display()))
            }
            through(&given, &path, o)
        }
        "take_over" => {
            let had = doc.take_over()?;
            let mut o = json!({"taken_over_from": had, "rev": doc.revision()});
            if let Some(w) = doc.changed_on_disk() {
                o["changed_on_disk"] = json!(w);
                o["note"] = json!("what is open here is older than the file: project(op=open) reads it again");
            }
            o
        }
        "autosave" => json!({"autosaved": doc.autosave()?}),
        "recover" => match a.str("path") {
            Some(p) => {
                let path = abs_path(p);
                // what was open is kept like everywhere else, but not in the place of what is asked for
                let next = pn_model::Ready::unsaved(&path)?;
                let kept = keep(app, a, seen, Some(&path))?;
                let kept = switch(app, next, kept)?;
                let mut o = json!({"opened": p, "name": doc.snapshot().name, "rev": doc.revision(), "note": "unsaved: choose a file with save_as"});
                kept.tell(&mut o);
                copied(app, &mut o, &path);
                o
            }
            None => unsaved::list(),
        },
        "forget" => {
            let path = abs_path(a.need("path")?);
            let me = pn_model::actor();
            // a state of a film that was put apart
            if pn_model::saves::kept(&path) == Some(pn_model::saves::Kept::Backup) && pn_model::backups::put_apart(&path).is_some() {
                ensure!(a.bool("discard") == Some(true) || !me.starts_with("agent:"), "{} is what a film held before something was saved over it: it is thrown away with the word of who made it only. discard=true says that they have given it; nothing has to be done, it makes room by itself after 13 weeks", path.display());
                let to = pn_model::unsaved::put_aside(&path)?.with_context(|| format!("{} is gone", path.display()))?;
                return Ok(json!({"forgotten": path, "kept_in": to, "kept_for": "30 days"}).into());
            }
            let work = pn_model::unsaved::read(&path);
            // what is kept and cannot be read: whose it is nobody can say
            if work.is_none() && path.is_file() && pn_model::unsaved::unread().iter().any(|f| pn_model::guard::same(f, &path)) {
                ensure!(a.bool("discard") == Some(true) || !me.starts_with("agent:"), "{} is kept as unsaved work and cannot be read: nobody knows whose it is. discard=true says that a person wants it away; nothing has to be done, it stays until then", path.display());
                let to = pn_model::unsaved::put_aside(&path)?.with_context(|| format!("{} is gone", path.display()))?;
                return Ok(json!({"forgotten": path, "kept_in": to, "kept_for": "30 days"}).into());
            }
            if let Some(w) = work.as_ref().filter(|w| me.starts_with("agent:") && (w.who.is_empty() || w.who.iter().any(|x| **x != *me)))
                && a.bool("discard") != Some(true)
            {
                let who = if w.who.is_empty() { "somebody else".into() } else { w.who.iter().filter(|x| **x != *me).cloned().collect::<Vec<_>>().join(", ") };
                bail!("{} is the work of {who}: it is thrown away with their word only. discard=true says that they have given it; nothing has to be done, it stays until then", path.display())
            }
            let to = pn_model::unsaved::forget(&path)?;
            // whose work it was, and of which film
            json!({"forgotten": path, "who": work.as_ref().map(|w| &w.who), "edits": work.as_ref().and_then(|w| w.edits), "belonged_to": work.as_ref().and_then(|w| w.of.as_ref()), "kept_in": to, "kept_for": "30 days"})
        },
        "save_copy" => {
            let to = project_path(a.need("path")?)?;
            let path = pn_model::guard::real(&to)?;
            let mut p = (*doc.snapshot()).clone();
            p.path = path.to_string_lossy().into_owned();
            p.uuid = pn_model::saves::copy_uuid(&path, &doc.uuid());
            if let Some(h) = pn_model::lock::holder(&path) {
                bail!("{} is open in {h}; nothing was written. choose another name", path.display())
            }
            pn_model::serialize::save_project(&p, &path)?;
            pn_model::saves::copied(&p.uuid, &doc.uuid());
            super::render_carried(app, &doc.snapshot(), &p);
            app.past.copied(&p);
            crate::files::remember_of(app, &path, Some(doc.snapshot().uuid.clone()));
            app.met.lock().insert(path.clone());
            through(&to, &path, json!({"saved": path}))
        }
        "versions" => {
            let v = match a.str("path") {
                Some(p) => versions::of_file(&project_path(p)?),
                None => versions::of_project(&doc.snapshot()),
            };
            let mut o = json!({"versions": v.own});
            if !v.others.is_empty() {
                // what this project replaced, or what was here before: opened by its path as a copy of what it is
                o["other_projects"] = json!(v.others.iter().take(20).collect::<Vec<_>>());
                if v.others.len() > 20 {
                    o["other_projects_in_all"] = json!(v.others.len())
                }
                o["note"] = json!("other_projects are no versions of this one: they stay as they are, and project(op=open, path) opens one as a copy. same_origin: of another copy of the same template that was here, or of this film before its file came back from elsewhere")
            }
            o
        }
        "restore" => {
            let p = doc.snapshot();
            let path = versions::version_of(Path::new(&p.path), &versions::of_project(&p), a.need("path")?)?;
            let kept = crate::unsaved::given_up(app, a, "project(op=restore)")?;
            // (what Pounce has kept of this project named nothing that was not let in)
            let (_, info) = pn_model::fence::again(&p, || {
                let old = pn_model::serialize::load_as(&path, Path::new(&p.path))?;
                app.mutate(a, "Restore version", |p| {
                    versions::bring_back(p, old);
                    Ok(())
                })
            })?;
            if a.bool("dry_run") != Some(true) {
                doc.brought_back();
                app.engine.playback.pause();
                app.engine.source.pause();
            }
            with(info, json!({"restored": path, "kept_unix": versions::modified(&path), "kept": kept}))
        }
        "archive" => {
            let (p, media) = (doc.snapshot(), a.bool("media").unwrap_or(true));
            packages::archived(&p, &abs_path(a.need("path")?), media, c)?
        }
        "activate" => together_files::activated(app, a)?,
        "opened" => json!({"projects": together_files::list(app)}),
        "copy" => together_files::copy(app, a)?,
        "paste" => together_files::paste(app, a)?,
        "merge" => together_files::merge(app, a)?,
        "seal" => {
            let o = together_files::seal(app, a)?;
            if doc.sealed().is_some() {
                app.chat.locked(&doc.uuid())
            }
            o
        }
        "revert" => together_files::revert(app, a, || {
            let path = doc.path().context("the project has no file")?;
            let next = pn_model::Ready::read(&path).map_err(|e| crate::refused::with_way_out(e, &path))?;
            let kept = keep(app, a, seen, None)?;
            let kept = switch(app, next, kept)?;
            let mut o = json!({"rev": doc.revision()});
            kept.tell(&mut o);
            Ok(o)
        })?,
        "recent" => crate::recent::answer(app),
        "recent_remove" => {
            let path = abs_path(a.need("path")?).to_string_lossy().into_owned();
            app.recent.refresh();
            ensure!(app.recent.forget(&path), "'{path}' is not in the list (project op=recent shows it)");
            json!({"removed": path})
        }
        _ => {
            closely(app, c);
            validate(app)
        }
    }.into())
}
/// The open project is the newest of the list.
fn here(app: &App) {
    let p = app.engine.doc.snapshot();
    app.recent.opened(&p.path, &p.name)
}
/// Structure, and what this Mac has not or what has no effect, in every timeline (the active one first).
fn validate(app: &App) -> Value {
    let p = app.project();
    let mut all: Vec<&SequenceRef> = p.sequences.values().filter(|s| s.frame_count() > 0).collect();
    all.sort_by_key(|s| s.id != p.active_sequence);
    let mut found = vec![];
    // each file is opened once
    let mut reach = pn_engine::reached::Reach::default();
    let mut used: std::collections::BTreeMap<Id, Vec<String>> = Default::default();
    for s in all {
        let gone = reach.gone(&p, s, Time::ZERO, s.duration());
        for g in &gone {
            used.entry(g.media).or_default().push(format!("timeline:{}", s.id));
        }
        for f in pn_engine::reached::findings(&gone).into_iter().chain(pn_engine::reached::changed(&p, s, Time::ZERO, s.duration(), true)).chain(pn_engine::reached::sequences(&p, s, Time::ZERO, s.duration(), false)).chain(pn_engine::needs::findings(&p, s, Time::ZERO, s.duration(), true, true)) {
            let mut v = serde_json::to_value(&f).unwrap_or_default();
            v["timeline"] = json!(format!("timeline:{}", s.id));
            found.push(v)
        }
    }
    // all of them, also what no timeline uses
    let off: Vec<Value> = p
        .media
        .values()
        .filter_map(|m| reach.fault(m).map(|e| (m, e)))
        .map(|(m, e)| json!({"media": mid(m.id), "name": m.name, "path": m.path, "fault": e.fault.word(), "why": e.text, "used_in": used.get(&m.id).cloned().unwrap_or_default()}))
        .collect();
    let mut o = json!({"problems": pn_model::validate::validate(&p), "findings": found, "ok": found.iter().all(|f| f["level"] != "error")});
    if !off.is_empty() {
        o["offline_media"] = json!(off)
    }
    if !p.foreign.notes.is_empty() {
        o["notes"] = json!(p.foreign.notes)
    }
    o
}
/// Each file of the project is looked at closely: what is said next is about what lies there.
pub(super) fn closely(app: &App, c: &Ctx) {
    if c.actor != "person" {
        app.engine.doc.refresh_soon(Looked::Closely, crate::LOOK_CLOSELY)
    }
}
/// Says that a path was a link, and which file it stands for.
fn through(given: &Path, file: &Path, mut o: Value) -> Value {
    if std::fs::symlink_metadata(given).is_ok_and(|m| m.file_type().is_symlink()) {
        let said = o["note"].as_str().map_or(String::new(), |n| format!("; {n}"));
        o["note"] = json!(format!("{} is a link to {}: that file is opened and written, the link stays{said}", given.display(), file.display()));
    }
    o
}
/// Says who else has the project open, and that it changed on disk.
fn elsewhere(doc: &Document, mut o: Value) -> Value {
    if let Some(h) = doc.holder() {
        o["read_only"] = json!(true);
        o["note"] = json!(format!("open in {h}: it can be read and changed here, but saved only under another name, or after project(op=take_over)"));
        o["held_by"] = json!(h);
    }
    if doc.reading() {
        o["read_only"] = json!(true);
        o["note"] = json!("opened to be looked at: edits are refused and nothing is written. project(op=save_as) makes a copy that can be changed");
    }
    if let Some(n) = doc.path().map(|f| pn_model::guard::names(&f)).filter(|n| *n > 1 && o["read_only"].is_null()) {
        o["read_only"] = json!(true);
        o["note"] = json!(format!("the file has {n} names (hard links): it is saved only under another name, or with overwrite=true, which separates this name from the others"));
    }
    match doc.whereabouts() {
        pn_model::Whereabouts::There => {}
        pn_model::Whereabouts::Moved(to) => {
            o["moved_to"] = json!(to);
            o["note"] = json!("its file was renamed or moved while it was open: project(op=save) writes it there");
        }
        pn_model::Whereabouts::Gone(trash) => {
            o["file_gone"] = json!(if trash.is_some() { "in the Trash" } else { "deleted, or moved to another volume" });
            o["note"] = json!("project(op=save_as) writes another file, project(op=save, overwrite=true) makes it again in its place");
        }
        pn_model::Whereabouts::Aside { at, taken } => {
            o["file_gone"] = json!(format!("renamed to {}, which is not followed: {}", at.display(), if taken { "another file is in its place" } else { "that is no name of a project" }));
            o["note"] = json!("project(op=save_as) writes another file, project(op=save, overwrite=true) writes it in its old place (a file of this project that is there goes into the backups)");
        }
    }
    if let Some(name) = doc.other_in_place() {
        o["place_of"] = json!(name);
        o["note"] = json!(format!("another project ('{name}') is in its place now, which is never written over: project(op=save_as) writes this one into another file"));
    } else if let Some(w) = doc.changed_on_disk() {
        o["changed_on_disk"] = json!(w);
    }
    let foreign = doc.snapshot().foreign.clone();
    if !foreign.notes.is_empty() {
        o["notes"] = json!(foreign.notes);
    }
    let why = doc.untouched().map(|u| match u {
        pn_model::Unsaved::Repaired => format!("the file is damaged: {} repairs (notes) are not in it yet; project(op=save) writes them, the file as it is goes into the backups", foreign.repaired()),
        pn_model::Unsaved::Older => "opened from an older version, the file is unchanged: project(op=save) writes it there (the file as it is goes into the backups), project(op=save_as) elsewhere".into(),
    });
    if let Some(why) = why {
        o["unsaved_because"] = json!(why);
    }
    o
}
pub(super) fn project_path(p: &str) -> Result<std::path::PathBuf> {
    ensure!(!p.trim().is_empty(), "'path' is empty: give a project file");
    let file = abs_path(p);
    ensure!(file.file_name().is_some() && !file.is_dir(), "'{p}' is a folder: give a project file in it");
    Ok(if file.extension().is_some() { file } else { file.with_extension("pounce") })
}
fn project_get(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let doc = &app.engine.doc;
    let f = a.strings("fields");
    const SECTIONS: &[&str] = &["project", "color", "timelines", "media", "bins", "history", "jobs", "cameras"];
    if let Some(x) = f.iter().find(|x| !SECTIONS.contains(&x.as_str())) {
        bail!("fields: no '{x}'; there are {}", SECTIONS.join(", "))
    }
    let on = |k: &str, def: bool| if f.is_empty() { def } else { f.iter().any(|x| x == k) };
    let mut o = json!({"rev": doc.revision()});
    if on("project", true) {
        o["project"] = elsewhere(doc, json!({"name": p.name, "path": p.path, "unsaved": doc.dirty(), "default_rate": p.default_rate, "default_size": [p.default_w, p.default_h], "undo": doc.undo_label(), "redo": doc.redo_label()}));
        // what an AI did to the project's own settings, by whom (ai-provenance)
        if !p.by_ai.is_empty() {
            o["project"]["by_ai"] = json!(p.by_ai)
        }
    }
    if on("project", true) && doc.open_projects().len() > 1 {
        o["projects"] = together_files::list(app)
    }
    if on("color", true) {
        o["color"] = json!(p.color)
    }
    if on("timelines", true) {
        // (at a glance: this is what an agent asks first, and no timeline is read for it)
        o["timelines"] = json!(p.sequences.glances().map(|s| { let [v, a, u] = s.tracks; let mut o = json!({"id": format!("timeline:{}", s.id), "name": s.name, "active": s.id == p.active_sequence, "rate": s.rate, "size": [s.width, s.height], "frames": s.frame_count(), "duration_s": s.duration.secs(), "tracks": format!("V{v} A{a} S{u}"), "clips": s.clips}); if let Some(x) = s.pixels { (o["size"], o["pixel_aspect"], o["seen"]) = (json!(s.stored()), json!(x.name()), json!([s.width, s.height])) } let u = crate::shared::showing(&p, s.id); if !u.is_empty() { o["shown_in"] = json!(crate::shared::users_json(&u)) } o }).collect::<Vec<_>>())
    }
    if on("media", true) {
        let mut spaces: std::collections::BTreeMap<&str, u32> = Default::default();
        for m in p.media.values() {
            if m.info.has_video() {
                *spaces.entry(m.color_space()).or_default() += 1
            }
        }
        o["media"] = json!({"count": p.media.len(), "offline": p.media.values().filter(|m| m.offline).count(), "color_spaces": spaces});
    }
    let compact = a.str("format") == Some("compact");
    if compact {
        if let Some(l) = o["timelines"].as_array() {
            o["timelines"] = json!(l.iter().map(|t| format!("{} '{}'{} {} {}x{} {} frames, {}, {} clips", t["id"].as_str().unwrap_or(""), t["name"].as_str().unwrap_or(""), if t["active"] == true { " (active)" } else { "" }, t["rate"].as_str().unwrap_or(""), t["size"][0], t["size"][1], t["frames"], t["tracks"].as_str().unwrap_or(""), t["clips"])).collect::<Vec<_>>());
        }
        o["color"] = json!({"output": p.color.output, "working": p.color.working});
    }
    if on("bins", true) && !p.bins.is_empty() {
        o["bins"] = if compact { json!(p.bins.iter().map(|b| format!("bin:{} {}{}", b.id, b.name, if b.query.is_empty() { String::new() } else { format!(" ({})", b.query) })).collect::<Vec<_>>()) } else { json!(p.bins) }
    }
    if on("cameras", true) {
        let mut c: std::collections::BTreeMap<String, u32> = Default::default();
        for m in p.media.values() {
            if !m.info.camera().is_empty() {
                *c.entry(m.info.camera().to_string()).or_default() += 1
            }
        }
        o["cameras"] = json!(c);
        o["camera_rules"] = json!(p.camera_rules)
    }
    if on("history", false) {
        o["history"] = json!(doc.history())
    }
    if on("jobs", true) {
        let j = app.engine.exporter.list();
        if !j.is_empty() {
            o["jobs"] = json!(j)
        }
    }
    let st = app.engine.playback.state();
    if let Some(s) = p.active() {
        o["playhead"] = time_json(s, st.t);
        o["playing"] = json!(st.playing)
    }
    Ok(o.into())
}
fn settings(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "set" {
        let mut v = a.get("values").cloned().context("values is required for op=set")?;
        let sid = app.seq(a).map(|s| s.id).unwrap_or(0);
        // how it plays here is not of the project itself: no step
        let decode = v.get("decode").map(|d| super::cache::decode_of(d.as_str().unwrap_or(""))).transpose()?;
        if let (Some(n), Some(o)) = (decode, v.as_object_mut()) {
            o.remove("decode");
            if o.is_empty() {
                if !app.rehearsing(a) {
                    super::cache::set_decode(app, n)?
                }
                return settings_now(app, a);
            }
        }
        let (_, info) = app.mutate(a, "Project settings", |p| {
            for (k, x) in v.as_object().context("values must be an object")? {
                match k.as_str() {
                    "name" => p.name = x.as_str().context("name must be a string")?.into(),
                    "rate" => {
                        p.default_rate = crate::reasons::frame_rate(&x.as_str().map(str::to_string).unwrap_or(x.to_string()), k)?;
                        p.default_chosen = true
                    }
                    "size" => set_default_frame(p, Some(size_of(x)?), None)?,
                    // the word of every other object
                    "notes" | "note" => p.notes = x.as_str().context("notes is text")?.into(),
                    "sample_rate" => p.default_sample_rate = sample_rate(x)?,
                    "scaling" => {
                        let w = x.as_str().unwrap_or("");
                        p.default_scaling = schemas::FIT.iter().position(|f| *f == w).with_context(|| format!("scaling is one of {}, not {x}", schemas::FIT.join(", ")))? as u8
                    }
                    "timeline_sample_rate" => p.seq_mut(sid)?.sample_rate = sample_rate(x)?,
                    "pixel_aspect" => set_default_frame(p, None, Some(pixel_aspect(x)?))?,
                    // (both of them together, below)
                    "timeline_pixel_aspect" => drop(pixel_aspect(x)?),
                    "monitoring" => {
                        let o = x.as_object().context("monitoring is {loudness_lufs, true_peak}")?;
                        for (k, v) in o {
                            ensure!(["loudness_lufs", "true_peak"].contains(&k.as_str()), "monitoring has no '{k}'; valid: loudness_lufs (what the loudness meters aim at), true_peak");
                            let d = super::render::find_job(p, 0)?;
                            let n = crate::value::clamped();
                            crate::value::set(&mut d.params, schemas::job(), k, v, None, None)?;
                            // a setting is as it was asked for, or stays
                            let r = schemas::job().def(k).context("no such setting")?;
                            ensure!(crate::value::clamped() == n, "monitoring: {k} is {} to {} {}, not {v}; nothing was changed", r.min, r.max, r.unit)
                        }
                    }
                    "lut_dirs" => {
                        p.lut_dirs = x
                            .as_array()
                            .context("lut_dirs must be a list")?
                            .iter()
                            .map(|s| s.as_str().map(|s| abs_path(s).to_string_lossy().into_owned()).with_context(|| format!("lut_dirs: {s} is not a path")))
                            .collect::<Result<_>>()?
                    }
                    "timeline_size" => drop(size_of(x)?),
                    "start_timecode" => {
                        let s = p.seq_mut(sid)?;
                        let (f, d) = crate::reasons::start_timecode(x.as_str().context("start_timecode is a text, \"01:00:00:00\"")?, s.rate)?;
                        s.start_tc = s.rate.from_frame(f);
                        s.drop_frame |= d
                    }
                    "drop_frame" => p.seq_mut(sid)?.drop_frame = x.as_bool().context("true/false")?,
                    "timeline_rate" => {
                        let r = crate::reasons::timeline_rate(&x.as_str().map(str::to_string).unwrap_or(x.to_string()), k)?;
                        let s = p.seq_mut(sid)?;
                        s.auto = false;
                        retime(s, r)
                    }
                    _ => bail!(
                        "unknown setting '{k}'. Valid: name, notes, rate, size, sample_rate, scaling, decode, pixel_aspect, monitoring, lut_dirs, timeline_rate, timeline_size, timeline_pixel_aspect, timeline_sample_rate, start_timecode, drop_frame"
                    ),
                }
            }
            // what is in it follows once
            let (size, aspect) = (v.get("timeline_size").map(size_of).transpose()?, v.get("timeline_pixel_aspect").map(pixel_aspect).transpose()?);
            if size.is_some() || aspect.is_some() {
                let before = p.clone();
                let s = p.seq(sid).context("there is no timeline yet")?;
                let (size, aspect) = (size.unwrap_or(s.stored()), aspect.unwrap_or(s.pixel_aspect()));
                pn_model::edit::set_frame(p, sid, size, aspect)?;
                // as with param_set; a rate goes over locked tracks here
                crate::locked_untouched(&before, p)?;
                p.seq_mut(sid)?.auto = false
            }
            Ok(())
        })?;
        if let Some(n) = decode.filter(|_| !app.rehearsing(a)) {
            super::cache::set_decode(app, n)?
        }
        return Ok(info.into());
    }
    settings_now(app, a)
}
fn settings_now(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let shown = if a.get("timeline").is_some() { Some(app.seq(a)?) } else { p.active().cloned() };
    let (lufs, peak) = super::audio::project_target(&p);
    Ok(json!({"name": p.name, "rate": p.default_rate, "size": [p.default_pixels.map_or(p.default_w, |x| x.columns), p.default_h], "sample_rate": p.default_sample_rate, "scaling": schemas::FIT.get(p.default_scaling as usize).unwrap_or(&"fit"), "decode": super::cache::decode_now(app), "pixel_aspect": p.default_pixels.map_or("1:1".into(), |x| x.name()), "notes": p.notes, "monitoring": {"loudness_lufs": lufs, "true_peak": peak}, "lut_dirs": p.lut_dirs, "timeline": shown.map(|s| json!({"id": format!("timeline:{}", s.id), "name": s.name, "rate": s.rate, "size": [s.stored().0, s.height], "pixel_aspect": pn_model::pixels::said(s.pixel_aspect()), "seen": [s.width, s.height], "start_timecode": s.rate.timecode(s.rate.to_frame(s.start_tc), s.drop_frame), "drop_frame": s.drop_frame, "sample_rate": s.sample_rate, "notes": s.notes}))}).into())
}
/// Width of a pixel over its height: "4:3", 1.333, "pal_wide".
pub(super) fn pixel_aspect(v: &Value) -> Result<(u32, u32)> {
    match v {
        Value::Number(n) => pn_model::pixels::fraction(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => pn_model::pixels::parse(s),
        v => bail!("pixel_aspect {v} is no ratio: give width:height of a pixel (\"4:3\") or a number"),
    }
}
/// The frame of new timelines as it is stored, and the shape of its pixels.
pub(super) fn set_default_frame(p: &mut Project, size: Option<(u32, u32)>, aspect: Option<(u32, u32)>) -> Result<()> {
    let of = p.default_pixels;
    let (w, h) = size.unwrap_or((of.map_or(p.default_w, |x| x.columns), p.default_h));
    let (pixels, seen) = pn_model::pixels::Pixels::new(w, aspect.unwrap_or(of.map_or((1, 1), |x| (x.num, x.den))))?;
    (p.default_w, p.default_h, p.default_pixels, p.default_chosen) = (seen, h, pixels, true);
    Ok(())
}
fn sample_rate(v: &Value) -> Result<u32> {
    const RATES: [u32; 4] = [44100, 48000, 88200, 96000];
    let n = v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches("Hz").trim().parse().ok())).with_context(|| format!("sample_rate {v} is not a number of Hz"))?;
    ensure!(RATES.iter().any(|r| *r as f64 == n), "sample_rate {v}: one of {}", RATES.map(|r| r.to_string()).join(", "));
    Ok(n as u32)
}
/// Re-snap every clip to a new frame grid keeping cuts adjacent.
pub(super) fn retime(s: &mut Sequence, r: FrameRate) {
    s.rate = r;
    for t in s.tracks_mut() {
        let t = std::sync::Arc::make_mut(t);
        let mut last = Time::ZERO;
        t.clips.retain_mut(|c| {
            let c = std::sync::Arc::make_mut(c);
            let (a, b) = (r.snap(c.start).max(last), r.snap(c.end()));
            c.start = a;
            c.dur = b - a;
            last = b.max(last);
            c.dur.0 > 0
        });
    }
}
fn history(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if let Some(o) = crate::undo::beside_others(app, a)? {
        return Ok(o);
    }
    match a.op() {
        "undo" if a.get("actor").is_some() => return crate::undo::take_back(app, a),
        "revert" => return crate::undo::take_back(app, a),
        "log" => return crate::audit::log(app, a),
        "export_log" => return crate::audit::export(app, a),
        "runs" => return crate::replay::list(app, a),
        "steps" => return crate::replay::told(app, a),
        "replay" => return crate::replay::ask(app, c, a),
        _ => {}
    }
    let doc = &app.engine.doc;
    let before = doc.snapshot();
    let n = a.i64("count").unwrap_or(1);
    ensure!((1..=1000).contains(&n), "count must be 1 to 1000, not {n}");
    let done;
    let lost = doc.undo_trouble().lost;
    // looked at again where it is done: a step that somebody makes meanwhile is not passed over
    let expect = expected(a);
    let rev = doc.revision();
    let items = doc.history();
    let here = items.iter().position(|e| e.current).unwrap_or(0);
    let step = |i: usize| json!({"index": i, "label": items[i].label, "actor": items[i].actor});
    // (the steps that go, the steps that come back)
    let (gone, back): (Vec<usize>, Vec<usize>) = match a.op() {
        "undo" => ((1..=here).rev().take(n as usize).collect(), vec![]),
        "redo" => (vec![], (here + 1..items.len()).take(n as usize).collect()),
        "jump" => {
            let i = a.i64("index").context("index is required")?;
            let last = items.len().saturating_sub(1);
            ensure!((0..=last as i64).contains(&i), "no history entry {i}: index is 0 to {last} (history op=list shows them)");
            ((i as usize + 1..=here).rev().collect(), (here + 1..=i as usize).collect())
        }
        _ => (vec![], vec![]),
    };
    // (the person's decisions first: a move that would change one is refused as such, whose steps ever it passes)
    if matches!(a.op(), "undo" | "redo" | "jump") && !pn_model::decisions::by_hand() {
        let to = if gone.is_empty() { here + back.len() } else { here - gone.len() };
        // (one that cannot be read is passed over below, and where that leads is looked at there)
        if to != here && let Some(p) = doc.peek_at(to) {
            pn_model::decisions::check(&before, &p)?
        }
    }
    if matches!(a.op(), "undo" | "redo") {
        own_steps(c, a.op(), &items, gone.iter().chain(&back))?
    }
    if a.op() == "jump" && c.actor.starts_with("agent:") && gone.iter().any(|i| items[*i].actor != c.actor) {
        return back_as_a_step(app, a, &items, &gone)
    }
    match a.op() {
        "undo" | "redo" => {
            // the steps that were looked at
            done = doc.step_if(expect.or(Some(rev)), if a.op() == "undo" { -n } else { n })?;
            let r = doc.undo_trouble();
            let gone = if a.op() == "undo" && r.gone > 0 { format!(": {} older steps are gone ({})", r.gone, r.why) } else { String::new() };
            ensure!(done > 0 || a.op() == "redo" || !doc.undo_stops(), "what others have saved came in with the last step: undo does not go behind it. history(op=revert, index) takes back single steps of before");
            ensure!(done > 0, "nothing to {}{gone}", a.op())
        }
        "jump" => {
            let to = a.i64("index").unwrap_or(0) as usize;
            done = doc.jump_if(expect.or(Some(rev)), to)? as usize
        }
        _ => {
            let h = doc.history();
            let k = a.i64("limit").unwrap_or(30) as usize;
            let off = h.len().saturating_sub(k);
            // what is not an edit and cannot be undone
            let notices: Vec<_> = versions::notices(&before).into_iter().take(k).collect();
            let mine = |x: &pn_model::HistoryItem| a.str("actor").is_none_or(|w| crate::undo::is(&x.actor, w));
            let skip = if a.get("actor").is_some() { 0 } else { off };
            let by_file = a.bool("state") == Some(true) && snapshots::named_by_file(doc);
            let mut v = vec![];
            for (i, e) in h.iter().enumerate().skip(skip).filter(|(_, e)| mine(e)) {
                let mut o = json!({"index": i, "label": e.label, "current": e.current, "actor": e.actor, "at_unix": e.at});
                if a.bool("state") == Some(true) {
                    o["state"] = snapshots::state_hash(&*doc.state_at(i)?, by_file)?.into()
                }
                v.push(o)
            }
            let mut list = json!({"entries": v});
            // (how many there are, what they take, and what is not there any more)
            let r = doc.undo_room();
            list["kept"] = json!({"steps": r.steps, "in_window": r.window, "window_bytes": r.window_bytes, "packed_bytes": r.packed_bytes, "files": r.files, "file_bytes": r.file_bytes});
            if r.gone > 0 {
                list["gone"] = json!({"steps": r.gone, "why": r.why})
            }
            if r.lost > 0 {
                list["unreadable"] = json!({"steps": r.lost, "why": r.lost_why})
            }
            if !r.full.is_empty() {
                list["full"] = json!(r.full)
            }
            if !notices.is_empty() {
                list["notices"] = json!(notices)
            }
            return Ok(list.into());
        }
    }
    let (undo, redo) = crate::undo::labels(doc, c.actor);
    let mut o = json!({"steps": done, "rev": doc.revision(), "diff": diff::project(&before, &doc.snapshot()), "undo": undo, "redo": redo});
    // which steps, and whose they were
    for (k, l) in [("undone", &gone), ("redone", &back)] {
        if !l.is_empty() {
            o[k] = l.iter().take(50).map(|i| step(*i)).collect();
        }
    }
    let r = doc.undo_trouble();
    if r.lost > lost {
        o["unreadable"] = json!({"steps": r.lost - lost, "why": r.lost_why, "note": "these states could not be read back: they are no longer in the history"})
    }
    if a.op() == "jump" && done == 0 {
        o["note"] = json!(format!("the project is at entry {here} already"))
    }
    if a.bool("state") == Some(true) {
        o["state"] = snapshots::state_hash(&doc.snapshot(), snapshots::named_by_file(doc))?.into()
    }
    Ok(o.into())
}
/// An agent goes back over what others did: the state of there is put on top of the history, as one step of its own. Nothing of theirs leaves the history; one undo takes it back.
fn back_as_a_step(app: &App, a: &Args, items: &[pn_model::HistoryItem], gone: &[usize]) -> Result<Out> {
    if let Some(b) = gone.iter().find(|i| items[**i].actor == pn_model::doc::OTHERS) {
        bail!("what others have saved came in with step {b}: undo does not go behind it. history(op=revert, index) takes back single steps of before")
    }
    let to = gone.iter().min().context("nothing to go back over")? - 1;
    let was = app.engine.doc.position();
    let info = state_as_a_step(app, a, "Go back to an earlier state", app.engine.doc.state_at(to)?)?;
    if app.engine.doc.position() == was {
        return Ok(with(info, json!({"steps": 0, "undo": app.engine.doc.undo_label(), "redo": app.engine.doc.redo_label(), "note": format!("the project looks as it did at entry {to} already")})).into());
    }
    let steps: Vec<Value> = gone.iter().take(50).map(|i| json!({"index": i, "label": items[*i].label, "actor": items[*i].actor})).collect();
    let mut o = with(info, json!({"steps": gone.len(), "undone": steps, "undo": app.engine.doc.undo_label(), "redo": app.engine.doc.redo_label(), "note": "steps of others lie between: the state of there is on top of the history as one step of yours, and theirs stay below it. history(op=undo) takes it back"}));
    if a.bool("state") == Some(true) {
        o["state"] = snapshots::state_hash(&app.engine.doc.snapshot(), snapshots::named_by_file(&app.engine.doc))?.into()
    }
    Ok(o.into())
}
/// A state that the project had, as a step.
pub(super) fn state_as_a_step(app: &App, a: &Args, label: &str, then: ProjectRef) -> Result<Value> {
    let back = |p: &mut Project| {
        let ui = p.ui.clone();
        versions::bring_back(p, (*then).clone());
        p.ui = ui;
        Ok(())
    };
    // (what it names was let in before)
    pn_model::fence::back_to(vec![then.clone()], || app.mutate(a, label, back)).map(|x| x.1)
}
/// Undo and redo of an agent are about its own steps: somebody else's is named, and stays unless the agent says where it wants to go.
fn own_steps<'a>(c: &Ctx, op: &str, items: &[pn_model::HistoryItem], steps: impl Iterator<Item = &'a usize>) -> Result<()> {
    if !c.actor.starts_with("agent:") {
        return Ok(());
    }
    let mut own = 0;
    for i in steps {
        let e = &items[*i];
        if e.actor == c.actor {
            own += 1;
            continue;
        }
        ensure!(e.actor != pn_model::doc::OTHERS || op != "undo", "what others have saved came in with entry {i}: undo does not go behind it. history(op=revert, index) takes back single steps of before");
        let who = match e.actor.as_str() {
            "person" => "the person",
            "cli" => "the command line",
            "" => "somebody in an earlier session",
            x => x,
        };
        let first = if own == 0 { "nothing was done".to_string() } else { format!("count={own} takes the {own} that are yours; nothing was done") };
        bail!("{op} is for your own steps: entry {i} '{}' was made by {who}. {first}. history(op=jump, index={}) goes there all the same", e.label, if op == "undo" { i - 1 } else { *i });
    }
    Ok(())
}
#[allow(unused)]
fn _p(_: &Path) {}
