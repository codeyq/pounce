//! Photos are rendered as jobs of the render queue, in turn with films: `render op=add photos=…` queues one (`PhotoJob`), and `photo op=export` is the same by its
//! earlier name: it waits for its job and answers with the photos that were written. Neither is a step of the history: undo takes back the last edit, and the job stays.
use super::*;
use pn_engine::export::{Doing, Work, WorkDone};
use serde_json::Map;

/// What a job of photos keeps of a call: arguments of the writer, as `PhotoJob` names them.
pub const KEYS: &[&str] = &["format", "within", "quality", "space", "sharpen", "sharpness", "metadata", "location", "artist", "copyright", "watermark", "watermark_position", "watermark_size", "watermark_opacity", "border", "border_shape", "border_words", "name", "hdr", "again", "overwrite"];

/// Where the writer of a job puts what it answered, for the call that waits for it: that call's own. (Not of the process by project and job: two
/// applications in one process may have copies of one project, with its uuid and its ids, and each export of theirs is a job of the same number.)
pub type Answer = std::sync::Arc<std::sync::Mutex<Option<Value>>>;

/// Which photos a call means: ids (clip:12, media:7), an album (its name, timeline:<id>), or both.
pub struct Meant<'a> {
    pub ids: Option<&'a Value>,
    pub album: Option<&'a str>,
}
/// What a job of photos writes, of a preset and the values that go before what it says; with the folder that they name, and the preset.
fn settings(preset: Option<&str>, values: &Map<String, Value>) -> Result<(PhotoJob, Map<String, Value>, String)> {
    let mut v = Map::new();
    let mut from = String::new();
    if let Some(n) = preset {
        let all = out::presets();
        let p = all.iter().find(|p| p.id == n || p.name == n).with_context(|| format!("there is no preset of photos '{n}': {}", all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", ")))?;
        out::used(p);
        (v, from) = (p.values.clone(), p.id.clone());
    }
    v.extend(values.iter().filter(|x| !x.1.is_null()).map(|(k, x)| (k.clone(), x.clone())));
    // (a preset's quality is of its format: another one that loses nothing has none)
    if !values.contains_key("quality") && !matches!(v.get("format").and_then(Value::as_str).unwrap_or("jpeg"), "jpeg" | "heic" | "avif") {
        v.remove("quality");
    }
    if let Some(k) = v.keys().find(|k| !KEYS.contains(&k.as_str()) && *k != "folder") {
        bail!("photos are not written with '{k}'. Did you mean {}?", nearest(k, KEYS.iter().copied()).join(", "))
    }
    out::check(&Args::new(Value::Object(v.clone()))?)?;
    let mut x = v.clone();
    x.remove("folder");
    let job: PhotoJob = serde_json::from_value(Value::Object(x)).map_err(|e| anyhow!("photos are not written so: {e}"))?;
    Ok((job, v, from))
}
/// The job that a call says, and what its writer found out about it (`write` with `ready`). `values` go before what `preset` says; the folder is `folder`, else that
/// of the values or of the preset; `said` is what the call calls it.
pub fn plan(app: &App, meant: Meant, preset: Option<&str>, values: &Map<String, Value>, (said, folder): (&str, Option<&str>), name: Option<&str>) -> Result<(RenderJob, Value)> {
    let (mut x, mut v, from) = settings(preset, values)?;
    let folder = folder.map(str::to_string).or_else(|| v.get("folder").and_then(Value::as_str).map(str::to_string)).filter(|f| !f.trim().is_empty());
    let folder = abs_path(&folder.with_context(|| format!("the folder is required: where the photos go ({said})"))?);
    v.remove("folder");
    match (meant.ids, meant.album) {
        (None, None) => bail!("which photos: ids of photos (clip:12, media:7), or an album"),
        (ids, album) => {
            ids.map(|i| v.insert("ids".into(), i.clone()));
            album.map(|n| v.insert("album".into(), json!(n)));
        }
    }
    v.insert("folder".into(), json!(folder));
    let ready = super::write(app, &Ctx::none(), &Args::new(Value::Object(v))?, true)?.json;
    // (named ones are those; an album is what it has when the job runs)
    if meant.ids.is_some() {
        x.clips = ready["clips"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    }
    let mut j = RenderJob { name: name.unwrap_or("").trim().into(), sequence: ready["album"].as_u64().unwrap_or(0), preset: from, photos: Some(x), ..Default::default() };
    j.params.set_text("location", &folder.to_string_lossy());
    Ok((j, ready))
}
/// Photos of an answer of the writer whose files are gone or cannot be read, each in a sentence.
pub fn missing(o: &Value) -> Vec<String> {
    let of = |k: &str| o[k].as_array().cloned().unwrap_or_default();
    let gone = of("missing").into_iter().filter_map(|m| Some(format!("'{}' is missing and was not written", m["name"].as_str()?)));
    let unread = of("unread").into_iter().filter_map(|m| {
        let (n, why) = (m["name"].as_str()?, m["reason"].as_str()?);
        Some(format!("'{n}' cannot be read and was not written: {}", why.split_once(" cannot be read: ").map_or(why, |x| x.1)))
    });
    gone.chain(unread).collect()
}
/// The arguments of the writer that a job of photos says.
pub fn args_of(j: &RenderJob) -> Option<Value> {
    let x = j.photos.as_ref()?;
    let mut v = serde_json::to_value(x).ok()?;
    v.as_object_mut()?.remove("clips");
    if x.clips.is_empty() {
        v["album"] = json!(format!("timeline:{}", j.sequence))
    } else {
        v["ids"] = json!(x.clips.iter().map(|c| cid(*c)).collect::<Vec<_>>())
    }
    v["folder"] = json!(j.params.text("location"));
    Some(v)
}
/// What a job is called: its own name, else that of its photo, or of its album where it is of several.
pub fn name_of(j: &RenderJob, p: &Project) -> String {
    if !j.name.is_empty() {
        return j.name.clone();
    }
    if let Some([one]) = j.photos.as_ref().map(|x| &x.clips[..])
        && let Some(m) = p.seq(j.sequence).and_then(|s| s.clip(*one)).and_then(|c| p.media.get(&c.media))
    {
        return m.name.clone();
    }
    p.seq(j.sequence).map_or_else(|| format!("job:{}", j.id), |s| s.name.clone())
}
/// What it writes, in a line: format, size, colour space.
pub fn summary(x: &PhotoJob) -> String {
    let format = if x.format.is_empty() { "jpeg" } else { x.format.as_str() };
    let mut v = vec![format.to_uppercase()];
    v.extend(x.within.iter().map(|(k, n)| format!("{k} {n}")));
    v.push(if x.space.is_empty() { "colour space of the project".into() } else { x.space.clone() });
    v.join(" · ")
}
/// The files that a job of photos has written, in this session or before (also where it was cancelled or failed): its own to write again.
pub fn written(app: &App, id: Id) -> Vec<String> {
    app.engine.exporter.status(id).filter(|s| s.photos && !s.live()).map_or(vec![], |s| s.files)
}
/// The arguments of the writer of a job, with the files that it wrote itself (`written`).
pub fn args_with_own(app: &App, j: &RenderJob) -> Option<Value> {
    let mut v = args_of(j)?;
    let own = written(app, j.id);
    if !own.is_empty() {
        v[super::WRITTEN] = json!(own);
    }
    Some(v)
}
/// Begins a job of photos: it is asked now what would keep it from being written; the photos are developed as they are when its turn comes. `kept`: where
/// what the writer answers is put for a call that waits for it. `over`: files that are there under the names that it writes are replaced (`render op=start
/// overwrite=true`, this time); those that it wrote itself are replaced anyway.
pub fn begin(app: &App, id: Id, kept: Option<Answer>, over: bool) -> Result<Value> {
    let p = app.project();
    let j = p.queue.iter().find(|j| j.id == id).with_context(|| format!("no job:{id} in the queue"))?;
    let (Some(mut args), Some(x)) = (args_with_own(app, j), j.photos.as_ref()) else { bail!("job:{id} is not one of photos") };
    if over {
        args["overwrite"] = json!(true)
    }
    let ready = super::write(app, &Ctx::none(), &Args::new(args.clone())?, true)?.json;
    let n = ready["photos"].as_u64().unwrap_or(0) as i64;
    let Some(me) = app.me.get().cloned() else { bail!("Pounce is ending") };
    let (here, who) = (app.here(), pn_model::actor());
    let folder = PathBuf::from(j.params.text("location"));
    // (words over the photos are of who wrote them: this job, or the preset that it has; its other settings are how a file is written)
    let wrote_on = crate::makers::agents_of(&j.by_ai, &["text"]);
    let album = p.seq(j.sequence).map_or(String::new(), |s| s.name.clone());
    let what = format!("{} · {n} photos of '{album}' · {}", folder.display(), summary(x));
    let work: Work = Box::new(move |d: &Doing| {
        let Some(app) = me.upgrade() else { bail!("Pounce is ending") };
        app.for_project(&here, || -> Result<WorkDone> {
            let on = |f: f64, _: &str| d.progress(f);
            let stop = || d.cancelled();
            // (what it has written is known also when it is cancelled: its own to write again)
            let wrote = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
            let sink: crate::partial::Sink = { let w = wrote.clone(); std::sync::Arc::new(move |v: Value| if let Some(f) = v["path"].as_str() { w.lock().unwrap_or_else(|e| e.into_inner()).push(f.to_string()) }) };
            let o = crate::partial::telling(sink, || pn_model::by_ai::behind(&wrote_on, || super::write(&app, &Ctx { progress: &on, cancelled: &stop, actor: &who }, &Args::new(args)?, false)));
            d.wrote(std::mem::take(&mut *wrote.lock().unwrap_or_else(|e| e.into_inner())));
            let o = o?.json;
            let rows = o["photos"].as_array().cloned().unwrap_or_default();
            let text = |v: &Value| v.as_str().map(str::to_string);
            let done = WorkDone {
                files: rows.iter().filter_map(|r| text(&r["path"])).collect(),
                bytes: rows.iter().filter_map(|r| r["bytes"].as_u64()).sum(),
                warnings: rows.iter().flat_map(|r| r["warnings"].as_array().cloned().unwrap_or_default()).filter_map(|w| text(&w)).chain(missing(&o)).collect(),
            };
            if let Some(k) = kept {
                *k.lock().unwrap_or_else(|e| e.into_inner()) = Some(o);
            }
            Ok(done)
        })
    });
    app.engine.exporter.begin_work(id, &name_of(j, &p), &folder, n, &what, work)?;
    Ok(ready)
}
/// `render op=add` with `photos`: queues a job of photos, and starts it unless start is false.
pub fn add(app: &App, a: &Args) -> Result<Out> {
    let ids = a.get("photos").filter(|v| v.is_array());
    let album = a.get("photos").and_then(Value::as_str).or_else(|| a.str("album"));
    let values = a.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
    ensure!(a.get("settings").is_none(), "settings are of films; photos take values of their own (format, within, quality and the others of photo op=export)");
    let mut values = values;
    if a.bool("overwrite") == Some(true) {
        values.insert("overwrite".into(), json!(true));
    }
    let (mut j, ready) = plan(app, Meant { ids, album }, a.str("preset"), &values, ("path", a.str("path")), a.str("name"))?;
    let go = a.bool("start").unwrap_or(true) && a.bool("dry_run") != Some(true);
    let (id, info) = app.enqueue(a, "Add to queue", |p| {
        j.id = p.new_id();
        p.queue.push(j.clone());
        Ok(j.id)
    })?;
    if go {
        begin(app, id, None, false)?;
    }
    Ok(with(info, json!({"job": format!("job:{id}"), "kind": "photos", "photos": ready["photos"], "folder": ready["folder"], "files": ready["files"], "missing": ready.get("missing"), "album": format!("timeline:{}", j.sequence), "preset": (!j.preset.is_empty()).then_some(&j.preset), "started": go, "note": if go { "poll with job(op=wait, job=...)" } else { "start it with render(op=start)" }})).into())
}
/// How long `photo op=export` waits for a job that waits while somebody plays or records, before it answers that the job waits.
pub const HOLD: std::time::Duration = std::time::Duration::from_secs(10);
/// `photo op=export`: the same job, waited for. It answers as it did before it was a job: the photos with their files.
pub fn export(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    let values: Map<String, Value> = KEYS.iter().filter_map(|k| Some((k.to_string(), a.get(k)?.clone()))).collect();
    let (mut j, ready) = plan(app, Meant { ids: a.get("ids"), album: a.str("album") }, a.str("preset"), &values, ("folder", a.str("folder")), None)?;
    if a.bool("dry_run") == Some(true) {
        return Ok(ready.into());
    }
    let (id, info) = app.enqueue(a, "Add to queue", |p| {
        j.id = p.new_id();
        p.queue.push(j.clone());
        Ok(j.id)
    })?;
    let answer = Answer::default();
    begin(app, id, Some(answer.clone()), false)?;
    let ex = &app.engine.exporter;
    // (while somebody plays or records the job waits, and the call only so long: then it says so, and the job goes on by itself)
    let mut held_since: Option<std::time::Instant> = None;
    let s = loop {
        let s = ex.wait(id, std::time::Duration::from_millis(250)).with_context(|| format!("job:{id} is gone"))?;
        let held = ex.status(id).filter(|s| s.live()).and_then(|s| s.held.map(|w| (w, s.waiting)));
        let mut said = format!("{} of {} photos", s.frames_done, s.frames_total);
        if let Some((_, waiting)) = &held {
            said = format!("{said}; job:{id} {waiting}; this call answers after {} s of waiting, and the job goes on by itself", HOLD.as_secs());
        }
        (ctx.progress)(s.progress as f64, &said);
        if !s.live() {
            break s;
        }
        if (ctx.cancelled)() {
            ex.cancel(id);
        }
        held_since = held.as_ref().map(|_| held_since.unwrap_or_else(std::time::Instant::now));
        if let (Some((w, waiting)), Some(t)) = (held, held_since)
            && t.elapsed() >= HOLD
        {
            let o = json!({"job": format!("job:{id}"), "state": s.state, "held": w, "waiting": waiting, "written": s.frames_done, "photos": s.frames_total, "folder": s.path,
                "note": format!("the job waits in the render queue and goes on by itself when that ends: job(op=wait, job=job:{id}) waits for it, render(op=resume, job=job:{id}) lets it go on meanwhile")});
            return Ok(with(info, o).into());
        }
    };
    let answer = answer.lock().unwrap_or_else(|e| e.into_inner()).take();
    match s.state {
        JobState::Done => {
            let mut o = answer.unwrap_or_else(|| json!({"photos": s.files.iter().map(|f| json!({"path": f})).collect::<Vec<_>>(), "folder": s.path}));
            o["job"] = json!(format!("job:{id}"));
            o["note"] = json!("this is a job of the render queue now: render(op=add, photos=[...], path=folder) queues it without waiting");
            Ok(with(info, o).into())
        }
        JobState::Cancelled => bail!("cancelled after {} of {} photos; those are written", s.frames_done, s.frames_total),
        _ => Err(anyhow!("{}", s.error)),
    }
}
/// `render op=set` of a job of photos: its name, enabled, its preset and values (with folder). Which photos it writes stays.
pub fn set(a: &Args, j: &mut RenderJob) -> Result<()> {
    if let Some(k) = ["settings", "timeline", "from", "to"].iter().find(|k| a.get(k).is_some()) {
        bail!("{k} is of films; a job of photos takes name, enabled, preset and values (folder: where they go)")
    }
    let was = j.photos.clone().unwrap_or_default();
    if a.get("preset").is_some() || a.get("values").is_some() {
        // what it had stays where the call says nothing; a preset begins anew
        let mut values = match a.get("preset") {
            Some(_) => Map::new(),
            None => serde_json::to_value(&was)?.as_object().cloned().unwrap_or_default(),
        };
        values.remove("clips");
        values.extend(a.get("values").and_then(Value::as_object).into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
        let (mut x, v, from) = settings(a.str("preset"), &values)?;
        x.clips = was.clips;
        if let Some(f) = v.get("folder").and_then(Value::as_str).filter(|f| !f.trim().is_empty()) {
            j.params.set_text("location", &abs_path(f).to_string_lossy())
        }
        j.preset = if a.get("preset").is_some() { from } else { String::new() };
        j.photos = Some(x);
    }
    if let Some(n) = a.str("name") {
        j.name = n.trim().into()
    }
    if let Some(e) = a.bool("enabled") {
        j.held = !e
    }
    Ok(())
}
/// What `render op=set job=job:0` says of photos: true, false, or nothing.
pub fn of_photos(a: &Args) -> Result<Option<bool>> {
    match a.get("photos") {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(v) => bail!("photos of the new job: true (of its album) or false (a film), not {v}"),
    }
}
/// `render op=set job=job:0 photos=true`: the new job is one of photos of the album that it is of, with a preset of photos (`photos=false` makes it one of a film again).
pub fn draft(a: &Args, p: &Project, seq: Option<&SequenceRef>, j: &mut RenderJob) -> Result<()> {
    let s = seq.or_else(|| p.seq(j.sequence)).or_else(|| p.active()).context("there is no album: photos are rendered from an album")?;
    ensure!(s.album, "'{}' is a timeline, not an album: photos are rendered from an album", s.name);
    let values = a.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
    let (x, v, from) = settings(a.str("preset").or(Some(out::FIRST)), &values)?;
    if let Some(f) = v.get("folder").and_then(Value::as_str) {
        j.params.set_text("location", &abs_path(f).to_string_lossy())
    }
    // (values alone are no preset's)
    let from = if a.str("preset").is_none() && !values.is_empty() { String::new() } else { from };
    (j.photos, j.preset, j.sequence) = (Some(x), from, s.id);
    Ok(())
}
/// The new job as the window has it for the timeline that is open: of an album it is one of photos, of a film one of a film, whatever it was made for last.
pub fn draft_for(p: &Project, seq: Option<&Sequence>) -> RenderJob {
    let mut j = p.draft.clone();
    match seq {
        Some(s) if s.album => {
            if j.photos.is_none() {
                (j.photos, j.preset) = (Some(out::first()), out::FIRST.into())
            }
            j.sequence = s.id;
            j
        }
        Some(_) if j.photos.take().is_some() => {
            // (its preset and its album are of photos; its settings as a film are those that it had, and where they are a preset's it has that one)
            (j.preset, j.sequence) = (String::new(), 0);
            let mut j = pn_engine::job::as_used(j);
            if j.preset.is_empty() {
                let of = |id: &str| pn_engine::job::preset_params(id).is_some_and(|params| pn_engine::job::same_settings(&j, &RenderJob { params, ..Default::default() }));
                let first = Some(pn_engine::job::FIRST_PRESET.to_string()).filter(|id| of(id));
                if let Some(id) = first.or_else(|| pn_engine::job::preset_ids().into_iter().map(|id| id.to_string()).find(|id| of(id))) {
                    j.preset = id
                }
            }
            j
        }
        _ => pn_engine::job::draft(p),
    }
}
/// `render op=add` of the new job, where it is one of photos: of every photo of its album that is not rejected, into its folder.
pub fn add_draft(app: &App, a: &Args, d: &RenderJob, album: &SequenceRef) -> Result<Out> {
    let mut values: Map<String, Value> = serde_json::to_value(d.photos.clone().unwrap_or_default())?.as_object().cloned().unwrap_or_default();
    values.remove("clips");
    let folder = pn_engine::job::location(d).to_string_lossy().into_owned();
    let mut call = a.raw().clone();
    call["photos"] = json!(format!("timeline:{}", album.id));
    call["values"] = json!(values);
    call["path"] = json!(folder);
    if !d.preset.is_empty() {
        call["preset"] = json!(d.preset);
    }
    add(app, &Args::new(call)?)
}
/// A job of photos as `job` shows it.
pub fn show(p: &Project, j: &RenderJob, o: &mut Value) {
    let Some(x) = &j.photos else { return };
    o["kind"] = json!("photos");
    o["name"] = json!(name_of(j, p));
    o["album"] = json!(format!("timeline:{}", j.sequence));
    o["folder"] = json!(j.params.text("location"));
    o["path"] = o["folder"].clone();
    o["photos"] = json!(if x.clips.is_empty() { json!("every photo of the album that is not rejected") } else { json!(x.clips.len()) });
    o["summary"] = json!(summary(x));
    o["values"] = args_of(j).unwrap_or_default();
    if let Some(p) = preset_of(j) {
        o["preset"] = json!(p)
    }
}
/// The preset of a job of photos, where it is one of photos: a version before 8 shows such a job as a film and may set a preset of its own, of films,
/// beside `photos`, which says nothing of photos.
pub fn preset_of(j: &RenderJob) -> Option<&str> {
    (j.photos.is_some() && !j.preset.is_empty() && out::presets().iter().any(|p| p.id == j.preset)).then_some(j.preset.as_str())
}
