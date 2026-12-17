use pn_model::queue::{self, Of};
use super::*;
use pn_engine::burnin::own_words;
use pn_engine::export::{ExportSettings, frame_path, JobStatus, PRESETS, preset};
use pn_engine::job as jobs;
use std::path::{Path, PathBuf};
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "render", title: "Render", zh: "渲染", core: true, ro: false, destr: true, idem: false,
            ops: &["add", "patch", "set", "start", "pause", "resume", "cancel", "remove", "move", "duplicate", "check", "presets", "validate", "clear", "live"],
            desc: "The render queue, of films and photos. op=add(path?, preset? and/or settings?, values?, from?, to?, timeline?, start=true) queues a job and renders it at once (start=false leaves it waiting); add(photos: ids of photos or an album, path: the folder, preset?: a preset of photos (full, web, small, print, or one's own of photo op=export_presets), values?: what photo op=export takes) queues a job of photos, set(job, preset?, values?: with folder, name?, enabled?) changes one; without preset and settings it is the timeline as it is: its size and rate, H.265 10 bit, the mix without loudness normalisation; delivery in the answer says what it will be. The draft (job:0, what the interface shows as the new job) gives place, name, timeline and range; duplicate(job=job:0) queues it with its settings; returns job:<id>, follow with job(op=wait). Default range: timeline in/out or everything. settings: {kind: movie|image_sequence|audio_only|still|animation, mode: single|individual (a file for every clip, named after its source; handles in frames, source_size), animation: gif|apng|webp|heics (codec=gif says both) with loops, colors, dither, rate, width, alpha: none|straight|premultiplied (ProRes 4444, HEVC 8 bit in .mov, PNG, TIFF, EXR, animations), codec: h264|hevc|hevc10|hevc42210|prores422_proxy|prores422_lt|prores422|prores422_hq|prores4444|prores4444_xq|dnxhr_lb|dnxhr_sq|dnxhr_hq|dnxhr_hqx|dnxhr_444 (VC-3 in .mxf with PCM; mxf_pattern: op1a|op_atom, a file for each track), width, height, fit: fit|fill|stretch|inside, rate, bitrate_mbps or quality 0..1, all_intra, color_space (output id such as rec709, pq, hlg, display-p3, acescg), full_range, excursions (video range keeps sub-black and super-white), audio: none|aac|pcm16|pcm24|pcm32f|alac, audio_bitrate_kbps, audio_channels 1|2, audio_file: wav|aiff|m4a (aac, alac)|flac|mp3 and audio_of: main, one track or one bus (audio_only; the kind of file is that of the path; title, metadata and cover are its tags), image_format: png8|png16|jpeg|heic|tiff8|tiff16|exr|dpx10, embed_subtitles (a track of the file per language, as embed_as: timed_text|webvtt, .mp4, or closed_captions: CEA-608 and 708 of the first two), sidecar: none|srt|vtt|ttml|ass|scc|stl|imsc|ebutt|ebuttd|itt (files beside it), burn_subtitles (all that show, or with burn_track one, hidden or not), burn_timecode, burn_top_left, burn_top, burn_top_right, burn_bottom_left, burn_bottom, burn_bottom_right (texts with {timecode} {frame} {timeline} {project} {clip} {file} {source_timecode} {camera} {lens} {iso} {shutter} {aperture} {shot_date} {note} {date} {time}), burn_size, watermark (a text or the path of a picture) with watermark_position, watermark_size, watermark_opacity, audio_tracks: main|tracks|main_and_tracks (streams of a movie, WAV files), chapters (from markers), cover (picture file), max_cll, max_fall, master_max, master_min (HDR10; 0 = measured), master_display: p3_d65|bt2020|bt709, bypass_grades, loudness_lufs, true_peak, peak_nits, metadata:[[k,v]], damaged: fail (default) | conceal (media that cannot be decoded: another picture or silence stands in, every place is listed; what cannot be read always fails)}; values are the same as parameters of the job (param_get target=job:0 all=true). Container from the extension (.mov/.mp4/.mxf). file_name takes words in braces ({timeline} {project} {size} {counter} {camera} {in} {out} ...) and / for folders; collision: ask|number|replace|skip says what is done when the name is taken. set(job, preset?, values?, name?, enabled? (false: Render all skips it), timeline?, from?, to?) changes a waiting job (job:0 = draft) ; start(job | jobs, none = all that wait, overwrite? | keep_both?, force=true renders although check finds errors) ; pause(job) ; resume(job), also one that waits while somebody plays or records (held) ; cancel(job) ; remove(job | jobs) ; move(job, index) ; duplicate(job) ; check(job, deep?) lists offline media, gaps, settings that cannot work, disk space, existing file and with deep=true gamut, loudness and true peak ; presets lists presets ; validate checks settings without queueing, or the DCP or IMF folder that path names (settings.base_package: the one it supplements) ; clear removes finished jobs ; live(path, at?, dur? (3 s), overwrite?) a photo that moves, as phones have them: path.jpg, the picture at `at`, and path.mov, the seconds around it ; patch(path, from, to, overwrite=true, picture?, settings?) puts the pictures of the range into the movie that is there, in the place of those that its timecode (or picture, the first one of them) says: the movie keeps every other picture, its sound and everything else byte for byte; only of movies whose pictures stand alone (ProRes, all intra). settings.passthrough copies pictures that nothing has changed from recordings of the same codec, size, rate and colours as they are coded (copied_frames says how many) and encodes the others. A name that is not given is made unique (Trip 2.mp4; renamed says what was taken). Existing files are only replaced with overwrite=true, a place another job writes to never. A job that failed with can_conceal=true can be delivered with values={damaged: conceal} and start; its damage lists the places (damage_partial: at least these); outcome=done_with_damage: the same list for what was delivered, also in damage_report beside the file. A job that is done may have warnings (a loudness target that was not met, another name because a file appeared).",
            schema: || obj(json!({"path": st("Output file."), "preset": st("Preset id."), "settings": free("Render settings."), "values": free("Job parameters: {\"codec\": \"prores422_hq\", \"size\": [1920,1080], \"file_name\": \"{timeline} {size}\", ...}."), "from": time_s(), "to": time_s(), "job": st("job:<id>, job:0 = draft; cancel: also job_... of a long tool"), "jobs": strs("Several jobs."), "index": int("New position, 0 = first."), "at": time_s(), "dur": dur_s("live: how long it moves (default 3 s)."), "picture": int("patch: which picture of the movie the range begins with."), "name": st("Name of the job."), "enabled": boolean("false: skipped when everything is started (D in the window)."), "start": boolean("Render at once (default true)."), "deep": boolean("Also look at pictures and listen to the mix (slow)."), "overwrite": boolean("Replace an existing file."), "keep_both": boolean("Add a number when the file exists."), "force": boolean("Render although the check finds errors (offline media, disk space)."), "hash": st("start: the mark of the files that are replaced, as they were named; other ones are not."), "timeline": tl_s(), "photos": json!({"description": "add: ids of photos (clip:12, media:7), or an album (its name, timeline:<id>): a job of photos. set of job:0: true makes the new job one of photos of its album, false one of a film.", "anyOf": [{"type": "array", "items": {"type": "string"}}, {"type": "string"}, {"type": "boolean"}]})})), run: render }.into(),
        D { name: "job", title: "Jobs", zh: "任务", core: true, ro: true, destr: false, idem: true, ops: &["list", "get", "wait", "log"],
            desc: "Jobs: renders (job:<id>) and long tools such as analysis (job_...), with the same words for both. op=list all, the queue in order ; get(job) one with its settings ; wait(job, timeout seconds ≤ 25) returns when finished or with progress, the time left and the results so far: call again until state is done/failed/cancelled ; log(job:<id>) what happened to it, oldest first, all tries, earlier sessions too. render(op=cancel, job) stops either kind. A long tool changes the project it was started for and no other (a copy of it, or the same file opened again, is another one): it ends with 'not applied' and where its result is. not_applied in a result names the clips that were deleted or changed meanwhile.",
            schema: || obj(json!({"job": st("job:<id> or job_..."), "timeout": num("Seconds to wait (max 25).")})), run: job }.into(),
    ]
}
fn preset_ids() -> String {
    jobs::preset_ids().join(", ")
}
/// Sound in DTS is asked for, by its name or by that of a file: nothing here makes it, and what is handed on instead is said (fmt-dts).
fn no_dts(a: &Args) -> Result<()> {
    let is = |s: &str| ["dts-", "dts_", "dts:", "dts "].iter().any(|w| s.starts_with(w)) || pn_engine::natives::DTS.contains(&s);
    let word = |k: &str, v: &str| matches!(k, "audio" | "audio_file" | "codec" | "container" | "format") && is(&v.trim().to_lowercase());
    let of_dts = |p: &str| is(&file_ext(p));
    let named = |v: Option<&Value>| v.and_then(Value::as_object).is_some_and(|o| o.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))).any(|(k, v)| word(k, v) || k == "file_name" && of_dts(v)));
    let file = a.str("path").is_some_and(of_dts);
    ensure!(
        !file && !named(a.get("settings")) && !named(a.get("values")),
        "sound in DTS is not written: its encoder is licensed by its maker. Write the sound as PCM (kind=audio_only to a .wav, all channels or stems; or audio=pcm24 in a movie) and hand that to a licensed encoder"
    );
    Ok(())
}
fn settings(a: &Args) -> Result<ExportSettings> {
    let mut v = match a.str("preset") {
        Some(p) => {
            super::presets::used(p);
            let own = pn_engine::render_presets::get(p).map(|x| ExportSettings::from_params(&x.params)).transpose()?;
            serde_json::to_value(own.or_else(|| preset(p)).with_context(|| format!("unknown preset '{p}'. Presets: {}", preset_ids()))?)?
        }
        None => serde_json::to_value(ExportSettings::default())?,
    };
    if let Some(s) = a.get("settings").and_then(|s| s.as_object()) {
        for (k, x) in s {
            // an animation by the name of its format
            if let ("codec", Some(f @ ("gif" | "apng" | "webp" | "heics"))) = (k.as_str(), x.as_str()) {
                let other = |k: &str, is: &str| s.get(k).is_some_and(|v| v.as_str() != Some(is));
                ensure!(!other("kind", "animation") && !other("animation", f), "codec={f} is an animation: leave kind and animation out, or say the same there");
                (v["kind"], v["animation"]) = (json!("animation"), json!(f));
                continue;
            }
            ensure!(
                v.get(k).is_some(),
                "unknown render setting '{k}'. Did you mean {}?",
                nearest(k, v.as_object().unwrap().keys().map(|s| s.as_str())).join(", ")
            );
            // names between commas, or a list of them
            if let ("hooks", Some(l)) = (k.as_str(), x.as_array()) {
                let names: Option<Vec<&str>> = l.iter().map(|n| n.as_str()).collect();
                v[k] = json!(names.with_context(|| format!("hooks: {x} are no names of hooks"))?.join(", "));
                continue;
            }
            ensure!(k != "hooks" || x.is_string(), "hooks: {x} is no name of a hook");
            ensure!(k != "burn_track" || x.is_string(), "burn_track: {x} is no name; use all (those that show) or a subtitle track (\"S1\", its name)");
            ensure!(k != "matte_of" || x.is_string(), "matte_of: {x} is no address; use none or a node (node:<clip>/<node>)");
            ensure!(k != "audio_of" || x.is_string(), "audio_of: {x} is no name; use main (the main output), a track (\"A1\", its name) or a bus (\"bus:Music\")");
            v[k] = x.clone()
        }
    }
    if let Some(r) = v.get("rate").cloned() {
        if r.is_number() {
            v["rate"] = json!(r.to_string())
        }
    }
    // pictures of JPEG 2000 in the coding of a movie
    if a.get("settings").is_some_and(|s| s["image_format"] == "j2c" && s["codec"] == "htj2k") {
        v["image_format"] = json!("htj2k")
    }
    let s: ExportSettings = serde_json::from_value(v).map_err(|e| anyhow!("invalid render settings: {e}"))?;
    ensure!(s.color_space.is_empty() || pn_color::find_space(&s.color_space).is_some(), "unknown color_space '{}'", s.color_space);
    // what a job can hold is the schema's business (E-1)
    s.to_params("mov")?;
    Ok(s)
}
/// "job:12"; 0, "job:0", "draft" = the draft.
pub(crate) fn job_id(v: &Value) -> Option<Id> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) if matches!(s.trim(), "job:0" | "0" | "draft" | "new") => Some(0),
        v => id_of(v),
    }
}
fn one(a: &Args) -> Result<Id> {
    let v = a.get("job").context("missing 'job' (job:<id>, job:0 = draft)")?;
    job_id(v).with_context(|| format!("cannot read {v} as a job; use job:<id>"))
}
fn many(a: &Args) -> Result<Vec<Id>> {
    let mut v: Vec<Id> = a.list("jobs").iter().map(|v| job_id(v).with_context(|| format!("cannot read {v} as a job"))).collect::<Result<_>>()?;
    if a.get("job").is_some() {
        v.insert(0, one(a)?);
    }
    Ok(v)
}
fn addr(id: Id) -> String {
    format!("job:{id}")
}
pub(crate) fn find_job(p: &mut Project, id: Id) -> Result<&mut RenderJob> {
    if id == 0 {
        p.draft = jobs::draft(p);
        return Ok(&mut p.draft);
    }
    p.queue.iter_mut().find(|j| j.id == id).with_context(|| format!("no job:{id} in the queue"))
}
/// Sets a parameter back to what the preset says; false when there is no such parameter.
pub(crate) fn reset(j: &mut RenderJob, k: &str) -> bool {
    if schemas::job().find(k).is_none() {
        return false;
    }
    let pv = jobs::preset_value(j, k);
    j.params.reset(k);
    j.params.merge(&pv);
    if k == "hooks" {
        of_preset(&mut j.params, &j.preset);
    }
    true
}
/// Where the ends of a range come from, in words.
fn of(x: (Of, Of)) -> &'static str {
    match x {
        (Of::Given, Of::Given) => "from and to",
        (Of::Given, Of::Mark) => "from, and the out mark",
        (Of::Given, Of::Whole) => "from, to the end of the timeline",
        (Of::Given, Of::Kept) => "from; its end stays",
        (Of::Mark, Of::Given) => "to, and the in mark",
        (Of::Whole, Of::Given) => "to, from the beginning of the timeline",
        (Of::Kept, Of::Given) => "to; its beginning stays",
        (Of::Mark, Of::Mark) => "in and out marks",
        (Of::Mark, Of::Whole) => "in mark, to the end of the timeline",
        (Of::Mark, Of::Kept) => "in mark; its end stays",
        (Of::Whole, Of::Mark) => "out mark, from the beginning of the timeline",
        (Of::Kept, Of::Mark) => "out mark; its beginning stays",
        (Of::Whole, Of::Whole) => "whole timeline",
        (Of::Whole, Of::Kept) => "from the beginning of the timeline; its end stays",
        (Of::Kept, Of::Whole) => "to the end of the timeline; its beginning stays",
        (Of::Kept, Of::Kept) => "as it was added or last set",
    }
}
/// The range of a job: which, where it came from, and what of it the timeline does not have any more.
fn range_json(j: &RenderJob, s: &Sequence, from: Option<(Of, Of)>) -> Value {
    let ((a, x), (b, y)) = queue::span(j, s);
    let from = from.unwrap_or((x, y));
    let words = if from == (Of::Kept, Of::Kept) && queue::whole(j) { "whole timeline, as it was when it was added or last set" } else { of(from) };
    let mut o = json!({"from": time_json(s, a), "to": time_json(s, b), "of": words});
    match jobs::range(j, s) {
        Ok((x, y)) => {
            o["frames"] = json!(y - x);
            o["seconds"] = json!(((s.rate.from_frame(y) - s.rate.from_frame(x)).secs() * 1e6).round() / 1e6);
            if jobs::cut(j, s) > 0 {
                o["cut_frames"] = json!(jobs::cut(j, s));
                o["note"] = json!(format!("the timeline ends at {} now", tc(s, s.duration())))
            }
        }
        Err(e) => {
            o["frames"] = json!(0);
            o["note"] = json!(format!("{e:#}"))
        }
    }
    o
}
/// Settings that somebody else than a person gives the draft are not what `add` takes: said with them.
pub(crate) fn of_draft(was: &RenderJob, now: &RenderJob) {
    if now.id == 0 && pn_model::actor() != "person" && !jobs::same_settings(was, now) {
        value::warn("render(op=add) takes place, name, timeline and range of the draft (job:0), not its settings: render(op=duplicate, job=job:0) queues it with them, or give preset, settings or values to add".into())
    }
}
/// preset, values, name, enabled, timeline, from, to. What is said of its range, where that came from.
fn apply(app: &App, a: &Args, j: &mut RenderJob, seq: &SequenceRef, p: &Project) -> Result<Option<(Of, Of)>> {
    match a.str("preset") {
        // (the window's: a job that an agent queued with values of its own has none)
        Some("") => jobs::no_preset(j),
        Some(x) => {
            super::presets::used(x);
            jobs::apply_preset(j, x)?;
            of_preset(&mut j.params, x);
        }
        None => {}
    }
    if let Some(v) = a.get("values").and_then(|v| v.as_object()) {
        for (k, x) in v {
            if !(x.is_null() && reset(j, k)) {
                value::set(&mut j.params, schemas::job(), k, x, None, Some(seq))?
            }
        }
        crate::sound_file::set(&j.params, v.keys())?
    }
    if let Some(n) = a.str("name") {
        j.name = n.into()
    }
    if let Some(e) = a.bool("enabled") {
        j.held = !e
    }
    if a.get("timeline").is_some() {
        j.sequence = seq.id
    }
    let s = jobs::sequence(p, j).unwrap_or(seq).clone();
    let (from, to) = edges(app, a, &s)?;
    // another timeline, or the range itself: it is looked at anew, as it is now
    let anew = a.get("timeline").is_some() || a.get("values").is_some_and(|v| v.get("range").is_some());
    if anew {
        queue::anew(j)
    }
    // an empty text takes it away
    let said = |k: &str, t: Option<Time>| t.is_some() || a.str(k) == Some("");
    if said("from", from) {
        j.mark_in = from
    }
    if said("to", to) {
        j.mark_out = to
    }
    // the draft looks at the marks until it is added
    if j.id == 0 || !(anew || said("from", from) || said("to", to)) {
        return Ok(None);
    }
    let (x, y) = queue::take(j, &s);
    jobs::range(j, &s)?;
    Ok(Some((if from.is_some() { Of::Given } else { x }, if to.is_some() { Of::Given } else { y })))
}
fn name_of(j: &RenderJob, p: &Project) -> String {
    if !j.name.is_empty() {
        return j.name.clone();
    }
    jobs::sequence(p, j).map(|s| jobs::file_stem_of(j, p, s)).unwrap_or_else(|| addr(j.id))
}
/// Where a job may write now. An image sequence writes its frames, not the file it is named after.
fn writable(app: &App, a: &Args, path: PathBuf, j: &RenderJob, seq: &Sequence) -> Result<PathBuf> {
    let s = ExportSettings::from_params(&j.params)?;
    let (replace, number) = agreed(app, a, j);
    let frames = jobs::range(j, seq)?;
    let ex = &app.engine.exporter;
    let taken = |p: &Path| -> Option<PathBuf> {
        if ex.claimed(p, s.kind, frames).is_some_and(|x| x.id != j.id || j.id == 0) {
            return Some(p.into());
        }
        if s.mode == pn_engine::export::Mode::Individual {
            return jobs::existing(j, &app.project(), seq);
        }
        if s.kind == pn_engine::export::Kind::ImageSequence {
            return (frames.0..frames.1).map(|n| frame_path(p, n)).find(|f| f.exists());
        }
        // (one that needs somebody's word goes before one that does not)
        let there: Vec<PathBuf> = jobs::files_at(p, &s, seq).into_iter().filter(|f| f.exists()).collect();
        there.iter().find(|f| crate::files::foreign(app, f)).or(there.first()).cloned()
    };
    if !number {
        // nobody can agree to take a place from a job that is writing there
        if let Some(x) = ex.claimed(&path, s.kind, frames).filter(|x| x.id != j.id || j.id == 0) {
            bail!("{} is being written by '{}' (job:{}); wait for it, cancel it, pass keep_both=true or choose another name", path.display(), x.name, x.id)
        }
    }
    if let Some(why) = pn_model::guard::never(&app.project(), &path) {
        bail!("cannot write {}: {why}; choose another place", path.display())
    }
    let there = taken(&path);
    if let Some((f, why)) = there.as_deref().filter(|_| a.bool("keep_both") != Some(true) && crate::files::by_agent(app)).and_then(|f| Some((f, crate::files::theirs(app, f)?))) {
        bail!("cannot write {}: {why}; choose another name, or keep_both=true", f.display())
    }
    if let Some(why) = there.as_deref().filter(|_| a.bool("keep_both") != Some(true) && !crate::files::by_hand(app)).and_then(|f| Some((f, pn_model::guard::among_recordings(&app.project(), f, |x| crate::files::made(app, x))?))) {
        bail!("cannot write {}: {}; choose another name, or keep_both=true", why.0.display(), why.1)
    }
    // clips as files of their own are looked at one by one; of an image sequence every frame
    let original = |f: &Path| match s.mode {
        pn_engine::export::Mode::Individual => pn_engine::export::original_at(f, pn_engine::export::Kind::Movie, frames),
        _ => pn_engine::export::original_at(&path, s.kind, frames),
    };
    if let Some((f, camera)) = there.as_deref().filter(|_| !number).and_then(original) {
        bail!("cannot write {}: it is an original, recorded by {camera}; choose another name, or keep_both=true", f.display())
    }
    // the name that is written, whatever the one was that the call gave
    if let Some(f) = there.as_deref().filter(|f| replace && !number && a.bool("dry_run") != Some(true) && crate::files::foreign(app, f)) {
        let several = s.kind == pn_engine::export::Kind::ImageSequence || s.mode == pn_engine::export::Mode::Individual;
        let granted = crate::rights::was_granted(f) || several && crate::rights::was_granted(&path);
        ensure!(granted, "cannot replace {}: it was not made by this session, or was changed since, and nobody was asked about it; nothing was written there", f.display())
    }
    let Some(there) = there.filter(|_| !replace || number) else { return Ok(path) };
    // individual clips get their numbers one by one when they are written
    if number && s.mode == pn_engine::export::Mode::Individual {
        return Ok(path);
    }
    if number {
        let ps = path.to_string_lossy();
        let (ext, stem) = (file_ext(&ps), path.with_extension(""));
        return (2..10_000).map(|n| PathBuf::from(format!("{} {n}.{ext}", stem.display()))).find(|p| taken(p).is_none()).context("no free name");
    }
    bail!("{} exists; pass overwrite=true, keep_both=true or choose another name", there.display())
}
/// What was agreed about a name that is taken, now or as a setting of the job: it is replaced, it gets a number.
fn agreed(app: &App, a: &Args, j: &RenderJob) -> (bool, bool) {
    let (over, both) = (a.bool("overwrite"), a.bool("keep_both"));
    let policy = if over.is_some() || both.is_some() { Collision::Ask } else { Collision::of(j) };
    // (a new job says what this call says)
    let replace = policy == Collision::Replace && (j.id == 0 || crate::files::by_agent(app) || theirs(app, &app.project(), j));
    (over == Some(true) || replace, both == Some(true) || policy == Collision::Number)
}
use pn_engine::naming::Collision;
/// The mark of a job as it is: where it writes (its name has words that others change: that of the timeline; not those of the clock, which nobody does), and that it replaces. In this
/// session, and in the file that its project has.
fn marks(p: &Project, j: &RenderJob) -> [String; 2] {
    let at = jobs::sequence(p, j).map(|s| jobs::output_path_at(j, p, s, pn_engine::naming::NO_TIME)).unwrap_or_default();
    marks_of("job", p, &at.to_string_lossy(), j)
}
fn marks_of(what: &str, p: &Project, at: &str, j: &RenderJob) -> [String; 2] {
    let job = format!("{at} {}", serde_json::to_string(j).unwrap_or_default());
    ["", &p.path].map(|at| crate::makers::at(&format!("{what} of {} {at}", p.uuid), &job))
}
fn maker(app: &App, p: &Project, j: &RenderJob) -> Option<String> {
    known(app, p, marks(p, j))
}
fn known(app: &App, p: &Project, [now, kept]: [String; 2]) -> Option<String> {
    app.jobs_by.lock().get(&now).cloned().or_else(|| if p.path.is_empty() { None } else { crate::makers::of(&kept) })
}
fn know(app: &App, p: &Project, j: &RenderJob, [now, kept]: [String; 2], by: &str) {
    app.jobs_by.lock().insert(now, by.into());
    // (of one that has no file yet when it is saved)
    if let Some(Err(e)) = (!p.path.is_empty()).then(|| crate::makers::put(&kept, by)) {
        logw!("render", "who has made job:{}: {e:#}", j.id)
    }
}
// ------------------------------------------------------------------ whose word the hooks of a job are
/// **The hooks of a job are those that the person has named for it**, whatever it was made from. Whose word they are is known of a job as it is (its mark), and only when somebody
/// says it: in a call that names hooks for a job, or with a job that is made of something in which the person has named them (the draft, another job, a preset that they
/// have kept). What somebody else named in it is left out of what is made of it (`unnamed`). What was not said is nobody's: it came with a project, or it is there again by undo
/// (then it is whose it was). A job that somebody else changes is not the one for which the person named them.
///
/// (By its name and what it says of its folder, not by where that is: a project that is saved elsewhere takes its renders with it.)
fn hook_marks(p: &Project, j: &RenderJob) -> [String; 2] {
    let name = jobs::sequence(p, j).map(|s| pn_engine::naming::stem_at(j, p, s, pn_engine::naming::NO_TIME)).unwrap_or_default();
    marks_of("hooks of a job", p, &format!("{} {name}", p.folders.renders), j)
}
/// It names hooks that are the person's programs and addresses.
fn names_hooks(j: &RenderJob) -> bool {
    names_some(&j.params)
}
pub(super) fn names_some(p: &ParamSet) -> bool {
    crate::hooks::names(p.text("hooks")).any(|n| !crate::hooks::anybodys(n))
}
/// Those are left out: which.
pub(super) fn unnamed(p: &mut ParamSet) -> Vec<String> {
    let (stay, go): (Vec<String>, Vec<String>) = crate::hooks::names(p.text("hooks")).map(str::to_string).partition(|n| crate::hooks::anybodys(n));
    if go.is_empty() {
        return go;
    }
    p.reset("hooks");
    if !stay.is_empty() {
        p.set_text("hooks", &stay.join(", "))
    }
    go
}
fn named_by(app: &App, p: &Project, j: &RenderJob) -> Option<String> {
    known(app, p, hook_marks(p, j))
}
/// The person has named the hooks of this job, or it names none.
pub(super) fn hooks_theirs(app: &App, p: &Project, j: &RenderJob) -> bool {
    !names_hooks(j) || named_by(app, p, j).is_some_and(|b| crate::makers::own(&b))
}
/// The same of a job of the queue, or of the draft (0), for the window.
pub fn hooks_of_person(app: &App, id: Id) -> bool {
    let p = app.project();
    if id == 0 { hooks_theirs(app, &p, &p.draft) } else { p.queue.iter().find(|j| j.id == id).is_some_and(|j| hooks_theirs(app, &p, j)) }
}
/// Whoever calls says the hooks of this job, as it is now.
pub(super) fn hooks_said(app: &App, id: Id) {
    let p = app.project();
    let Some(j) = (if id == 0 { Some(&p.draft) } else { p.queue.iter().find(|j| j.id == id) }).filter(|j| names_hooks(j)) else { return };
    know(app, &p, j, hook_marks(&p, j), &crate::doors::maker_of(app, &pn_model::actor()))
}
/// Hooks that came with a preset stay when the person has kept them in it.
pub(super) fn of_preset(v: &mut ParamSet, preset: &str) -> Vec<String> {
    if from_preset(v, preset) && !super::presets::hooks_theirs(preset) { unnamed(v) } else { vec![] }
}
fn from_preset(v: &ParamSet, preset: &str) -> bool {
    names_some(v) && pn_engine::render_presets::get(preset).is_some_and(|p| p.params.text("hooks") == v.text("hooks"))
}
/// A preset was applied to a job: hooks that it has from it (those of the person, `of_preset`) are said by whoever applied it.
pub(super) fn hooks_by_preset(app: &App, id: Id, preset: &str) {
    let p = app.project();
    if (if id == 0 { Some(&p.draft) } else { p.queue.iter().find(|j| j.id == id) }).is_some_and(|j| from_preset(&j.params, preset)) {
        hooks_said(app, id)
    }
}
/// The call says which hooks a job has. (What it takes back to its preset too: `reset`.)
fn says_hooks(tool: &str, a: &Args) -> bool {
    matches!((tool, a.op()), ("param_set", _) | ("render", "set" | "add")) && ["values", "settings"].iter().any(|k| a.get(k).is_some_and(|v| v.get("hooks").is_some()))
}
/// The person has made this job what it is: that it replaces what lies there is their word. One that came with a project, or that an agent has made or changed, has no
/// word of theirs: whoever starts it says what may go (and an agent is asked for it).
fn theirs(app: &App, p: &Project, j: &RenderJob) -> bool {
    maker(app, p, j).is_some_and(|b| crate::makers::own(&b))
}
/// The project was saved: what is known of its jobs is known of this file. `was`: its mark, its file and its name when it was opened or saved before.
pub(crate) fn saved(app: &App, was: Option<[String; 3]>) {
    let p = app.project();
    // (under another file it is another project, with the same jobs: whose word their hooks are goes with them)
    let old = was.filter(|w| w[0] != p.uuid).map(|[uuid, path, name]| Project { uuid, path, name, ..(*p).clone() });
    for j in p.queue.iter().chain([&p.draft]).filter(|j| Collision::of(j) == Collision::Replace || names_hooks(j)) {
        if let Some(by) = old.as_ref().filter(|_| names_hooks(j)).and_then(|o| named_by(app, o, j)) {
            know(app, &p, j, hook_marks(&p, j), &by)
        }
        for [now, kept] in [marks(&p, j), hook_marks(&p, j)] {
            let by = app.jobs_by.lock().get(&now).cloned();
            if let Some(Err(e)) = by.map(|by| crate::makers::put(&kept, &by)) {
                logw!("render", "who has made job:{}: {e:#}", j.id)
            }
        }
    }
}
/// Pounce has written the film `was` under another name or at another place, or a copy of it (`now`): whose word the hooks of its jobs are goes along, as when it is saved elsewhere.
pub(crate) fn carried(app: &App, was: &Project, now: &Project) {
    for j in now.queue.iter().chain([&now.draft]).filter(|j| names_hooks(j)) {
        let old = if j.id == 0 { Some(&was.draft) } else { was.queue.iter().find(|x| x.id == j.id) };
        if let Some(by) = old.and_then(|o| named_by(app, was, o)) {
            know(app, now, j, hook_marks(now, j), &by)
        }
    }
}
fn replacing(j: &RenderJob) -> bool {
    !j.params.is_default("collision") && Collision::of(j) == Collision::Replace
}
/// What a job says that is the person's word, or nobody's: that it replaces what lies there, which hooks run around it.
fn vouched(j: &RenderJob) -> bool {
    replacing(j) || names_hooks(j)
}
pub(crate) fn any_replaces(p: &Project) -> bool {
    p.queue.iter().chain([&p.draft]).any(vouched)
}
/// Who has made a job what it is, where it replaces what lies there, and whose word its hooks are. (Asked after every command that could have changed one; `before`: None when
/// no job did so then.)
pub(crate) fn written(app: &App, c: &Ctx, (tool, a): (&str, &Args), before: Option<&Project>, after: &Project) {
    if before.is_some_and(|b| b.uuid != after.uuid || std::ptr::eq(b, after)) {
        return;
    }
    for j in after.queue.iter().chain([&after.draft]).filter(|j| vouched(j)) {
        let was = before.and_then(|b| Some((b, if std::ptr::eq(j, &after.draft) { &b.draft } else { b.queue.iter().find(|x| x.id == j.id)? })));
        if was.is_some_and(|(b, w)| marks(b, w)[0] == marks(after, j)[0]) {
            continue;
        }
        if replacing(j) {
            // (the person's hand in it takes nothing from what somebody else has made)
            let old = was.filter(|o| replacing(o.1)).map(|(b, o)| maker(app, b, o).unwrap_or_else(|| crate::makers::unknown("a job", "")));
            let by = crate::doors::both(&old.unwrap_or_default(), &crate::doors::maker(app, c));
            know(app, after, j, marks(after, j), &by)
        }
        if names_hooks(j) {
            let same = was.filter(|w| w.1.params.text("hooks") == j.params.text("hooks"));
            let by = crate::doors::maker(app, c);
            if same.is_none() && says_hooks(tool, a) {
                know(app, after, j, hook_marks(after, j), &by)
            } else if let (Some((b, w)), None) = (same, named_by(app, after, j)) {
                let old = named_by(app, b, w).unwrap_or_else(|| crate::makers::unknown("a job", ""));
                know(app, after, j, hook_marks(after, j), &crate::doors::both(&old, &by))
            }
        }
    }
}
/// Every file that a job takes the place of which a call adds (`path` is said): of an OP-Atom the sound beside the pictures, and subtitles. None: it adds none.
pub(crate) fn of_new_job(app: &App, a: &Value) -> Option<Vec<PathBuf>> {
    let (p, a) = (app.project(), Args::new(a.clone()).ok()?);
    let Plan { seq, j, path, .. } = value::quietly(|| plan(app, &a, &p, false)).ok()?;
    Some(jobs::replaces(&path?, &j, &p, &seq).into_iter().map(|f| f.0).collect())
}
/// Every file that these jobs take the place of as they are now, and the mark of all of it: whoever is asked about them is told of each, and `start` with that mark (hash)
/// replaces these and nothing else.
pub fn replaced(app: &App, ids: &[Id]) -> (Vec<(PathBuf, Seen)>, String) {
    let p = app.project();
    let mut v = vec![];
    for j in p.queue.iter().filter(|j| ids.contains(&j.id)) {
        if let Some(s) = jobs::sequence(&p, j) {
            v.extend(jobs::replaces(&jobs::output_path(j, &p, s), j, &p, s))
        }
    }
    let m = plain::mark(json!(v.iter().map(|(f, s)| format!("{} {s:?}", f.display())).collect::<Vec<_>>()).to_string().as_bytes());
    (v, m)
}
fn render(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    no_dts(a)?;
    let ex = &app.engine.exporter;
    match a.op() {
        "presets" => {
            let mut all: Vec<Value> = PRESETS.iter().map(|p| json!({"id": p.id, "name": p.en, "name_zh": p.zh, "group": p.group, "extension": p.ext, "settings": serde_json::from_str::<Value>(p.json).unwrap_or_default()})).collect();
            all.extend(presets::listed());
            // (presets of photos are those of photo op=export, and render op=add photos=… takes them)
            all.extend(super::photo::out::presets().iter().map(|p| json!({"id": p.id, "name": p.names.map_or(p.name.as_str(), |n| n.0), "name_zh": p.names.map(|n| n.1), "group": "photos", "own": p.own, "values": p.values})));
            return Ok(json!({"presets": all, "size_families": ["1280x720", "1920x1080", "3840x2160", "4096x2160", "7680x4320", "1080x1920", "2160x3840", "1080x1350", "1080x1080"]}).into());
        }
        "cancel" => {
            let id = one(a)?;
            let hit = ex.cancel(id);
            // (whoever cancels is there, a hand as any other: what comes after it in the queue goes on once the clocks have seen a sleep, or no sleep came;
            // never into the sleep that comes seconds after the notice. The one cancelled ends at once, asleep or not)
            app.engine.sign_of_life("a render was cancelled");
            ensure!(hit, "job:{id} is not being rendered and does not wait to be");
            return Ok(json!({"cancelling": addr(id)}).into());
        }
        "pause" | "resume" => {
            let id = one(a)?;
            ensure!(ex.pause(id, a.op() == "pause"), "job:{id} is not being rendered");
            return Ok(json!({"job": addr(id), "paused": a.op() == "pause"}).into());
        }
        "validate" => return validate(app, c, a),
        "check" => return check(app, c, a),
        "start" => return start(app, a),
        "add" if a.get("photos").is_some() => return super::photo::queued::add(app, a),
        "add" => return add(app, a),
        "patch" => return super::patch_movie::run(app, a),
        "live" => return super::live_photo::run(app, a),
        _ => {}
    }
    let seq = app.seq(a);
    let p0 = app.project();
    let label = match a.op() {
        "set" if a.bool("enabled").is_some() => if a.bool("enabled") == Some(false) { "Disable job" } else { "Enable job" },
        "set" => "Render job",
        "remove" | "clear" => "Remove from queue",
        "move" => "Queue order",
        _ => "Duplicate job",
    };
    let (r, info) = match a.op() {
        "set" => {
            let id = one(a)?;
            let s = match seq {
                Ok(s) => s,
                Err(e) if a.get("timeline").is_some() => return Err(e),
                Err(_) => Default::default(),
            };
            ensure!(!ex.status(id).is_some_and(|s| s.state == JobState::Running), "job:{id} is being rendered; cancel it to change it");
            let keys = a.get("values").and_then(|v| v.as_object()).map(|m| m.keys().cloned().collect::<Vec<_>>().join(",")).unwrap_or_default();
            // another preset is another step
            let preset = a.str("preset").unwrap_or_default();
            app.mutate_key(a, label, &format!("job:{id}:{preset}:{keys}"), |p| {
                let album = app.seq(a).ok().filter(|_| a.get("timeline").is_some());
                let j = find_job(p, id)?;
                // (the new job becomes one of photos, or of a film again)
                let photos = if id == 0 { super::photo::queued::of_photos(a)? } else { None };
                if photos == Some(true) {
                    super::photo::queued::draft(a, &p0, album.as_ref(), j)?;
                    return Ok(json!({"job": addr(id), "photos": true}));
                }
                if photos == Some(false) && j.photos.take().is_some() && a.get("preset").is_none() {
                    jobs::apply_preset(j, jobs::FIRST_PRESET)?
                }
                if j.photos.is_some() {
                    super::photo::queued::set(a, j)?;
                    return Ok(json!({"job": addr(id)}));
                }
                let was = j.clone();
                let of = apply(app, a, j, &s, &p0)?;
                let j = j.clone();
                of_draft(&was, &j);
                let mut o = json!({"job": addr(id)});
                if let Some(s) = jobs::sequence(p, &j) {
                    o["range"] = range_json(&j, s, of);
                    o["delivery"] = delivery(&j, s)
                }
                Ok(o)
            }).inspect(|_| if !app.rehearsing(a) { hooks_by_preset(app, id, preset) })?
        }
        "remove" => {
            let ids = many(a)?;
            ensure!(!ids.is_empty() && !ids.contains(&0), "name the jobs to remove");
            crate::there::jobs(&p0, &ids)?;
            let dry = a.bool("dry_run") == Some(true);
            for id in ids.iter().filter(|_| !dry) {
                ex.cancel(*id);
            }
            let (mut o, info) = app.mutate(a, label, |p| {
                let n = p.queue.len();
                p.queue.retain(|j| !ids.contains(&j.id));
                ensure!(p.queue.len() < n, "none of these jobs is in the queue");
                Ok(json!({"removed": n - p.queue.len()}))
            })?;
            // what renders is stopped with it
            let live: Vec<String> = ids.iter().filter(|i| dry && ex.status(**i).is_some_and(|s| s.live())).map(|i| addr(*i)).collect();
            if !live.is_empty() {
                o["would_cancel"] = json!(live)
            }
            (o, info)
        }
        "clear" => {
            let done: Vec<Id> = p0.queue.iter().map(|j| j.id).filter(|i| ex.status(*i).is_some_and(|s| !s.live())).collect();
            if a.bool("dry_run") != Some(true) {
                ex.clear_finished();
            }
            if done.is_empty() {
                return Ok(json!({"removed": 0, "jobs": ex.list()}).into());
            }
            app.mutate(a, "Remove finished", |p| {
                p.queue.retain(|j| !done.contains(&j.id));
                Ok(json!({"removed": done.len()}))
            })?
        }
        "move" => {
            let id = one(a)?;
            let k = a.i64("index").context("index is required: the new place, 0 = first")?;
            app.mutate(a, label, |p| {
                let i = p.queue.iter().position(|j| j.id == id).with_context(|| format!("no job:{id} in the queue"))?;
                let j = p.queue.remove(i);
                let k = crate::reasons::place("index", k, p.queue.len())?;
                p.queue.insert(k, j);
                Ok(json!({"job": addr(id), "index": k}))
            })?
        }
        _ => {
            let id = one(a)?;
            let mut made = (0, vec![]);
            let r = app.mutate(a, label, |p| {
                let mut j = jobs::job(p, id).with_context(|| format!("no job:{id} in the queue"))?;
                // (what somebody else has named is not named by whoever copies it)
                let of = if id == 0 { Some(&p.draft) } else { p.queue.iter().find(|j| j.id == id) };
                if !of.is_some_and(|of| hooks_theirs(app, p, of)) {
                    made.1 = unnamed(&mut j.params)
                }
                ensure!(id != 0 || j.sequence == 0 || jobs::sequence(p, &j).is_some(), "{}", no_timeline(j.sequence));
                // (a job of photos is of its album, whichever timeline is open later)
                if j.photos.is_some() && j.sequence == 0 {
                    j.sequence = p.active_sequence
                }
                let at = p.queue.iter().position(|x| x.id == id).map_or(p.queue.len(), |i| i + 1);
                j.id = p.new_id();
                let n = j.id;
                made.0 = n;
                jobs::make_unique(p, &mut j, &stopped(app));
                let mut o = json!({"job": addr(n), "index": at});
                if let Some(s) = jobs::sequence(p, &j).filter(|_| j.photos.is_none()) {
                    o["range"] = range_json(&j, s, None);
                    o["delivery"] = delivery(&j, s)
                }
                p.queue.insert(at, j);
                Ok(o)
            })?;
            if !app.rehearsing(a) {
                hooks_said(app, made.0);
                app.hooks_left_out(made.0, &made.1)
            }
            return Ok(with(r.1, r.0).into());
        }
    };
    ex.kick();
    Ok(with(info, r).into())
}
/// The timeline of a new job: the one that is named, else the one that the draft was given, else the one that is open, as it always is in the window.
fn of_new(app: &App, a: &Args, p: &Project) -> Result<SequenceRef> {
    let named = ["timeline", "seq"].iter().any(|k| a.get(k).is_some_and(|v| !v.is_null()));
    let d = p.draft.sequence;
    if named || d == 0 || pn_model::actor() == "person" {
        return app.seq(a);
    }
    p.seq(d).cloned().with_context(|| no_timeline(d))
}
fn no_timeline(d: Id) -> String {
    format!("there is no timeline to render: the draft (job:0) is of timeline:{d}, which is gone; name one (timeline=...), or give the draft one with render(op=set, job=job:0, timeline=...)")
}
/// A job as a call of `add` or `validate` says it. `draft`: the window's own new job is what is added. Else it is a preset, or the timeline as it is, with the
/// settings and values of the call; where it goes and what it is called come from the draft, and without preset and settings the part of the timeline too.
struct Plan {
    seq: SequenceRef,
    j: RenderJob,
    path: Option<PathBuf>,
    of: (Of, Of),
    /// Hooks that somebody else has named in what it is made of: they are left out of it.
    unnamed: Vec<String>,
}
fn plan(app: &App, a: &Args, p: &Project, draft: bool) -> Result<Plan> {
    let seq = of_new(app, a, p)?;
    let said = a.get("preset").is_some() || a.get("settings").is_some();
    let d = if draft { super::photo::queued::draft_for(p, Some(&*seq)) } else { jobs::draft(p) };
    let path = a.str("path").map(abs_path);
    let mut j = if draft { d.clone() } else { RenderJob::default() };
    let mut left = vec![];
    if !draft {
        let mut s = settings(a)?;
        crate::sound_file::complete(a, &mut s, &seq, path.as_deref())?;
        let ext = path.as_deref().map(|p| file_ext(&p.to_string_lossy())).or_else(|| a.str("preset").and_then(jobs::preset_params).map(|p| jobs::extension(&p).to_string())).unwrap_or_default();
        j.params = s.to_params(&ext)?;
        j.preset = a.str("preset").unwrap_or("").into();
        if a.get("settings").is_none_or(|s| s.get("hooks").is_none()) {
            left = of_preset(&mut j.params, &j.preset)
        }
        for k in ["location", "file_name"] {
            j.params.set_text(k, d.params.text(k));
        }
        // what happens to a name that is taken goes with the name
        let sc = schemas::job();
        if !d.params.is_default("collision") && (Collision::of(&d) != Collision::Replace || theirs(app, p, &p.draft)) {
            j.params.set_f(sc, "collision", d.params.float(sc, "collision", Time::ZERO))?
        }
        if !said {
            let sc = schemas::job();
            j.params.set_f(sc, "range", d.params.float(sc, "range", Time::ZERO))?;
            (j.mark_in, j.mark_out) = (d.mark_in, d.mark_out)
        }
    }
    // (that it replaces is said by whoever has made the draft)
    if draft && Collision::of(&j) == Collision::Replace && !theirs(app, p, &p.draft) {
        j.params.set_f(schemas::job(), "collision", 0.0)?
    }
    if draft && !hooks_theirs(app, p, &p.draft) {
        left = unnamed(&mut j.params)
    }
    // times of another timeline are none of this one
    if d.sequence != 0 && d.sequence != seq.id {
        queue::anew(&mut j)
    }
    j.name = String::new();
    j.sequence = seq.id;
    if let Some(v) = a.get("values").and_then(|v| v.as_object()) {
        for (k, x) in v {
            value::set(&mut j.params, schemas::job(), k, x, None, Some(&seq))?
        }
    }
    if let Some(n) = a.str("name") {
        j.name = n.into()
    }
    // what is no role there would be a film of nothing
    let roles = j.params.text("roles").to_string();
    if !draft && !roles.is_empty() {
        pn_model::roles::there(&seq, &roles)?;
    }
    // sound at the rate of the timeline, unless somebody chose another
    if !draft && j.params.is_default("sample_rate") && seq.sample_rate != 48000 && a.get("settings").is_none_or(|s| s.get("sample_rate").is_none()) {
        let rate = seq.sample_rate.to_string();
        if schemas::job().def("sample_rate").is_some_and(|d| d.choices.contains(&rate.as_str())) {
            value::set(&mut j.params, schemas::job(), "sample_rate", &json!(rate), None, None)?
        }
    }
    let (from, to) = edges(app, a, &seq)?;
    j.mark_in = from.or(j.mark_in);
    j.mark_out = to.or(j.mark_out);
    // in the queue it is this one from now on, whatever becomes of the marks (`queue::settle`)
    let ((_, x), (_, y)) = queue::span(&j, &seq);
    let given = |x: Of| if x == Of::Kept { Of::Given } else { x };
    let of = (given(x), given(y));
    if let Some(f) = &path {
        let f = f.to_string_lossy().into_owned();
        let ext = file_ext(&f);
        let s = ExportSettings::from_params(&j.params)?;
        let bad = own_words(&s, p).problems(&seq, &ext);
        ensure!(bad.is_empty(), "{}", bad.join("; "));
        let dir = Path::new(&f).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        j.params.set_text("location", &dir);
        j.params.set_text("file_name", file_stem(&f));
        if pn_model::schemas_job::CONTAINERS.contains(&ext.as_str()) {
            j.params.set_json(schemas::job(), "container", &json!(ext), None)?
        }
        // (a film package is called like its film's number)
        if jobs::extension(&j.params) == "itmsp" && ext == "itmsp" && !j.params.text("store_title").trim().is_empty() {
            let name = jobs::output_path(&j, p, &seq);
            ensure!(name == Path::new(&f), "a film package is called like its film's number: {}", name.display());
        }
        ensure!(jobs::output_path(&j, p, &seq) == Path::new(&f), "'{}' cannot be written with these settings: the extension would be .{}", file_name(&f), jobs::extension(&j.params));
    }
    let s = ExportSettings::from_params(&j.params)?;
    let bad = own_words(&s, p).problems(&seq, jobs::extension(&j.params));
    ensure!(bad.is_empty(), "{}", bad.join("; "));
    jobs::range(&j, &seq)?;
    Ok(Plan { seq, j, path, of, unnamed: left })
}
/// What a job will be: preset, size, rate, codec, and the loudness that it is brought to, with the reason.
fn delivery(j: &RenderJob, seq: &Sequence) -> Value {
    use pn_engine::export::Kind;
    use pn_media::AudioCodec;
    let Ok(s) = ExportSettings::from_params(&j.params) else { return Value::Null };
    // (a package decides its coding; one for a store has that of its master)
    use pn_engine::export::PackageKind;
    let package = Some(s.dcp.package).filter(|p| s.kind == Kind::Movie && *p != PackageKind::None);
    if package.is_some() && s.dcp.store() {
        return json!({"package": package, "master": s.dcp.master_package, "why": "the frames and the sound of the master as they are: nothing is rendered"});
    }
    let (w, h) = s.frame_size(seq);
    let (pictures, moving) = (s.kind != Kind::AudioOnly, matches!(s.kind, Kind::Movie | Kind::ImageSequence | Kind::Animation));
    let sound = matches!(s.kind, Kind::Movie | Kind::AudioOnly) && s.audio != AudioCodec::None;
    let loudness = match s.loudness_lufs.filter(|_| sound) {
        None => json!({"target_lufs": null, "why": if sound { "none: the mix as it is" } else { "no sound" }}),
        Some(l) => {
            let own = || jobs::preset_params(&j.preset).and_then(|p| ExportSettings::from_params(&p).ok());
            let of = preset(&j.preset).or_else(own).and_then(|p| p.loudness_lufs) == Some(l);
            json!({"target_lufs": l, "why": if of { format!("the preset {} says so", j.preset) } else { "this job says so (loudness_on, loudness_lufs)".into() }})
        }
    };
    let mut out = json!({
        "preset": if j.preset.is_empty() { Value::Null } else { json!(j.preset) },
        "size": pictures.then_some([w, h]),
        "rate": moving.then(|| s.rate.unwrap_or(seq.rate).to_string()),
        "codec": match s.kind { Kind::Movie if s.dcp.on() => json!("jpeg2000"), Kind::Movie => json!(s.codec), Kind::AudioOnly => json!(s.audio), Kind::Animation => json!(s.animation), _ => json!(s.image_format) },
        "audio": sound.then_some(if package.is_some() { AudioCodec::Pcm24 } else { s.audio }),
        "loudness": loudness,
        "constant_rate": s.capped().then(|| json!({"mbps": s.bitrate_mbps, "why": jobs::constant_rate(s.bitrate_mbps)})),
    });
    if s.best_quality && s.rate_first() {
        out["best_quality"] = json!({"used": false, "why": jobs::RATE_FIRST});
    }
    if let Some(p) = package {
        out["package"] = json!(p);
    }
    out
}
fn validate(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let there = pn_base::abs_path(a.need("path")?);
    // a package that is there is looked at itself
    let others: Vec<PathBuf> = a.get("settings").and_then(|s| s["base_package"].as_str()).map(|b| pn_base::abs_path(b)).into_iter().collect();
    let mut on = |done: u64, all: u64| {
        (c.progress)(done as f64 / all as f64, &format!("{:.1} of {:.1} GB", done as f64 / 1e9, all as f64 / 1e9));
        !(c.cancelled)()
    };
    if let Some((kind, found)) = pn_media::package_findings(&there, &others, &mut on) {
        ensure!(!(c.cancelled)(), "cancelled: not all of the package was looked at");
        return Ok(json!({"ok": found.is_empty(), "package": kind, "findings": found, "path": there}).into());
    }
    let Plan { seq, j, path, .. } = plan(app, a, &p, false)?;
    let path = path.context("path")?;
    ensure!(a.bool("overwrite") == Some(true) || !path.exists(), "{} exists; pass overwrite=true or choose another name", path.display());
    let s = ExportSettings::from_params(&j.params)?;
    let r = jobs::range(&j, &seq)?;
    let n = r.1 - r.0;
    let span = (seq.rate.from_frame(r.0), seq.rate.from_frame(r.1));
    let secs = (span.1 - span.0).secs();
    // what this range uses, also inside of compounds
    let off: Vec<Value> = jobs::gone(&p, &seq, &s, span).iter().map(|g| gone_json(&seq, g)).collect();
    // (these do not stop it, as they do not stop add)
    not_meant(app, &p, &j);
    Ok(json!({"ok": off.is_empty(), "offline_media": off, "settings": s, "timeline": format!("timeline:{}", seq.id), "delivery": delivery(&j, &seq), "path": path, "frames": n, "from": time_json(&seq, seq.rate.from_frame(r.0)), "to": time_json(&seq, seq.rate.from_frame(r.1)), "estimated_bytes": s.estimate(&seq, secs)}).into())
}
/// A media item that cannot be read, why, where it is first used and what it is inside of.
pub(crate) fn gone_json(seq: &Sequence, g: &pn_engine::reached::Gone) -> Value {
    let mut o = json!({"media": mid(g.media), "name": g.name, "fault": g.fault.word(), "why": g.why});
    if let Some((t, inside)) = g.at.first() {
        o["at"] = json!(tc(seq, *t));
        if let Some((id, name)) = inside {
            o["inside"] = json!(format!("{} {name}", cid(*id)))
        }
    }
    o
}
/// `from` and `to` of a range: the frame that begins there, else the next one, so that ranges that meet have every frame once.
fn edges(app: &App, a: &Args, seq: &Sequence) -> Result<(Option<Time>, Option<Time>)> {
    let (from, to) = crate::there::range(app, a, seq)?;
    let edge = |t: Time| {
        let down = seq.rate.snap_down(t);
        seq.rate.snap(if down == t { t } else { down + seq.rate.frame_dur() })
    };
    Ok((from.map(edge), to.map(edge)))
}
pub(super) fn add(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let said = a.get("preset").is_some() || a.get("settings").is_some();
    let person = pn_model::actor() == "person";
    // the window's new job, where it is one of photos of the album that is open (a file that is named is a film's)
    if person && !said && (p.draft.photos.is_some() || a.get("path").is_none()) {
        let seq = of_new(app, a, &p)?;
        let d = super::photo::queued::draft_for(&p, Some(&*seq));
        if d.photos.is_some() {
            return super::photo::queued::add_draft(app, a, &d, &seq);
        }
    }
    let Plan { seq, mut j, path, of, unnamed } = plan(app, a, &p, person && !said)?;
    // what somebody chose for the next job of the window is not taken, and that is said
    let d = jobs::draft(&p);
    let chosen = !jobs::same_settings(&d, &jobs::draft(&Project::default()));
    if chosen && !said && !person {
        let what = if d.preset.is_empty() { "settings of its own".to_string() } else { format!("settings of its own (preset {})", d.preset) };
        value::warn(format!("the draft (job:0, what the window shows as its new job) has {what}, which add does not take: render(op=duplicate, job=job:0) queues it as it is, with them"))
    }
    let go = a.bool("start").unwrap_or(true) && a.bool("dry_run") != Some(true);
    if go {
        sound(app, a, &p, &j)?;
    }
    // a running job must find its place free; a waiting one is asked again when it starts
    // a name that nobody asked for gets a number when it is taken; a path that was asked for is an answer or an error
    // (asked before it has a number: who has made it is written down after the call)
    let over = agreed(app, a, &j).0;
    let numbered = path.is_none() && !over && jobs::make_unique(&p, &mut j, &stopped(app));
    let out = jobs::output_path(&j, &p, &seq);
    let out = if go || path.is_some() { writable(app, a, out, &j, &seq)? } else { out };
    if out != jobs::output_path(&j, &p, &seq) {
        j.params.set_text("location", &out.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default());
        j.params.set_text("file_name", file_stem(&out.to_string_lossy()));
    }
    ensure!(out.file_name().is_some_and(|n| n.len() <= 255), "the file name is too long");
    if let Some(why) = path.as_ref().and_then(|_| jobs::no_place(&out)) {
        bail!("{why}")
    }
    if go {
        // what can keep the job from starting is found before it is in the queue
        let dir = out.parent().context("the file needs a folder")?;
        pn_base::ground::folder(dir).with_context(|| {
            let there = dir.ancestors().find(|d| d.is_dir()).unwrap_or(Path::new("/"));
            format!("cannot create the folder {} (it does not exist; {} does)", dir.display(), there.display())
        })?;
    }
    let (id, mut info) = app.mutate(a, "Add to queue", |p| {
        j.id = p.new_id();
        let id = j.id;
        p.queue.push(j.clone());
        Ok(id)
    })?;
    // whose word its hooks are is known before it begins
    if a.bool("dry_run") != Some(true) {
        hooks_said(app, id);
        app.hooks_left_out(id, &unnamed)
    }
    let gone = if go { begin(app, over, id, &out, &j, &seq)? } else { vec![] };
    // a rehearsal says what the render will be, too
    if info["cost"].is_object()
        && let Ok((x, y)) = jobs::range(&j, &seq)
    {
        let secs = (seq.rate.from_frame(y) - seq.rate.from_frame(x)).secs();
        info["cost"]["render"] = json!({"frames": y - x, "seconds_of_film": (secs * 1e3).round() / 1e3, "bytes": ExportSettings::from_params(&j.params).unwrap_or_default().estimate(&seq, secs)})
    }
    not_meant(app, &app.project(), &j);
    let renamed = numbered.then(|| format!("{} exists already", j.renamed));
    if !go {
        // what will keep it from being right is said now, not when it starts
        for f in jobs::quick_check(&app.project(), &j, &stopped(app)).into_iter().filter(|f| f.level == jobs::Level::Error) {
            value::warn(f.message)
        }
    }
    Ok(with(info, json!({"job": addr(id), "path": out, "replaces": (!gone.is_empty()).then_some(gone), "renamed": renamed, "started": go, "timeline": format!("timeline:{}", seq.id), "range": range_json(&j, &seq, Some(of)), "delivery": delivery(&j, &seq), "note": if go { "poll with job(op=wait, job=...)" } else { "start it with render(op=start)" }})).into())
}
/// What is written would not be what was meant, and nothing stops it: LUTs that the range is shown without, media whose file is another recording
/// now, a file that another job writes too, sound that is not heard by its speed, a setting that another one leaves without effect. (A person sees the check beside the job.)
fn not_meant(app: &App, p: &Project, j: &RenderJob) {
    if pn_model::actor() == "person" {
        return;
    }
    for f in jobs::quick_check(p, j, &stopped(app)) {
        if matches!(f.kind, "lut" | "replaced" | "same" | "speed" | "best_quality" | "covers") {
            value::warn(f.message)
        }
    }
}
/// Jobs of the queue whose render was cancelled or failed: they write nothing until they are started again (`jobs::Stopped`).
fn stopped(app: &App) -> impl Fn(Id) -> bool + '_ {
    move |id| app.engine.exporter.stopped(id)
}
/// What a check calls an error stops a render before it starts.
fn sound(app: &App, a: &Args, p: &Project, j: &RenderJob) -> Result<()> {
    if a.bool("force") == Some(true) {
        return Ok(());
    }
    let bad: Vec<String> = jobs::quick_check(p, j, &stopped(app)).into_iter().filter(|f| f.level == jobs::Level::Error).map(|f| f.message).collect();
    ensure!(bad.is_empty(), "{}", bad.join("; "));
    Ok(())
}
/// Begins a job. What it may replace are the files that are there now under the names that it writes, and which nobody else has to say yes to: every other one stays.
fn begin(app: &App, over: bool, id: Id, out: &Path, j: &RenderJob, s: &SequenceRef) -> Result<Vec<PathBuf>> {
    let ex = &app.engine.exporter;
    // the hooks that it names run when the person has named them
    let p = app.project();
    let q = p.queue.iter().find(|x| x.id == id).unwrap_or(j);
    app.hooks.vouch(&p.uuid, id, hooks_theirs(app, &p, q));
    if !over {
        ex.start(id, out, false)?;
        return Ok(vec![]);
    }
    let mut files = jobs::replaces(out, j, &app.project(), s);
    files.retain(|f| !crate::files::foreign(app, &f.0) || crate::rights::was_granted(&f.0));
    ex.start_over(id, out, &files)?;
    Ok(files.into_iter().map(|f| f.0).collect())
}
fn start(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let ex = &app.engine.exporter;
    let mut ids = many(a)?;
    let all = ids.is_empty();
    if all {
        ids = p.queue.iter().filter(|j| !j.held && !ex.status(j.id).is_some_and(|s| s.state != JobState::Cancelled && s.state != JobState::Failed)).map(|j| j.id).collect();
        ensure!(!ids.is_empty(), "nothing waits in the queue; add a job with render(op=add)");
    }
    if let Some(h) = a.str("hash") {
        let (files, now) = replaced(app, &ids);
        ensure!(h == now, "what these jobs would replace is not what it was when it was named: {}. Nothing was started", if files.is_empty() { "nothing lies there by now".into() } else { files.iter().map(|f| f.0.display().to_string()).collect::<Vec<_>>().join(", ") });
    }
    let (mut ok, mut no) = (vec![], vec![]);
    for id in ids {
        let r = (|| -> Result<(PathBuf, Vec<PathBuf>)> {
            let j = p.queue.iter().find(|j| j.id == id).with_context(|| format!("no job:{id} in the queue"))?;
            // where it stands comes before what would be in its way
            match ex.status(id).filter(|s| s.live()).map(|s| s.state) {
                Some(JobState::Queued) => bail!("it waits in the queue already"),
                Some(_) => bail!("it is being rendered already"),
                None => {}
            }
            ensure!(!j.held, "it is disabled; render(op=set, enabled=true) enables it");
            if j.photos.is_some() {
                super::photo::queued::begin(app, id, None, a.bool("overwrite") == Some(true))?;
                return Ok((PathBuf::from(j.params.text("location")), vec![]));
            }
            let s = jobs::sequence(&p, j).context("its timeline is gone; choose another one")?;
            sound(app, a, &p, j)?;
            if Collision::of(j) == Collision::Skip {
                if let Some(there) = jobs::existing(j, &p, s) {
                    bail!("{} exists and is skipped", there.display())
                }
            }
            let out = writable(app, a, jobs::output_path(j, &p, s), j, s)?;
            let gone = begin(app, agreed(app, a, j).0, id, &out, j, s)?;
            not_meant(app, &p, j);
            Ok((out, gone))
        })();
        match r {
            Ok((f, gone)) => {
                let j = p.queue.iter().find(|j| j.id == id).filter(|j| j.photos.is_none());
                let range = j.and_then(|j| Some(range_json(j, jobs::sequence(&p, j)?, None)));
                let mut o = json!({"job": addr(id), "path": f, "range": range});
                if !gone.is_empty() {
                    o["replaces"] = json!(gone)
                }
                ok.push(o)
            }
            Err(e) => no.push((id, e)),
        }
    }
    if ok.is_empty() {
        if let Some((id, e)) = no.into_iter().next() {
            return Err(e.context(format!("job:{id} was not started")));
        }
        bail!("nothing was started")
    }
    Ok(json!({"started": ok, "refused": no.iter().map(|(id, e)| json!({"job": addr(*id), "reason": format!("{e:#}")})).collect::<Vec<_>>()}).into())
}
/// What lies in a part of the timeline and is not in its picture, as `audio::unheard`: a solo of another track, a hidden one.
fn unseen(seq: &Sequence, range: (Time, Time)) -> Vec<(String, bool)> {
    let label = |t: &&TrackRef| format!("{}{}", seq.track_label(t.id), if t.name.is_empty() { String::new() } else { format!(" {}", t.name) });
    let list = |l: &[&TrackRef]| l.iter().map(label).collect::<Vec<_>>().join(", ");
    let used = |l: &'_ [TrackRef]| -> Vec<Id> { l.iter().filter(|t| t.clips.iter().any(|c| c.enabled && c.start < range.1 && c.end() > range.0)).map(|t| t.id).collect() };
    let (video, subs) = (used(&seq.video), used(&seq.subs));
    let mut out = vec![];
    let solo: Vec<&TrackRef> = seq.video.iter().filter(|t| t.solo).collect();
    if !solo.is_empty() {
        let rest: Vec<&TrackRef> = seq.video.iter().filter(|t| !t.solo && video.contains(&t.id)).collect();
        out.push((format!("only {} is seen, it is solo{}", list(&solo), if rest.is_empty() { String::new() } else { format!("; not seen: {}", list(&rest)) }), true));
    }
    let off: Vec<&TrackRef> = seq.video.iter().filter(|t| t.muted && video.contains(&t.id) && (solo.is_empty() || t.solo)).chain(seq.subs.iter().filter(|t| t.muted && subs.contains(&t.id))).collect();
    if !off.is_empty() {
        out.push((format!("{} is hidden and not in the picture", list(&off)), false));
    }
    out
}
fn check(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    super::project::closely(app, c);
    let p = app.project();
    let id = if a.get("job").is_some() { one(a)? } else { 0 };
    let mut j = jobs::job(&p, id).with_context(|| format!("no job:{id}"))?;
    // (of photos: what would keep them from being written, as when it was added)
    if let Some(args) = super::photo::queued::args_with_own(app, &j) {
        let r = super::photo::write(app, &Ctx::none(), &Args::new(args)?, true);
        let found: Vec<jobs::Finding> = r.as_ref().err().map(|e| jobs::Finding::new("photos", jobs::Level::Error, format!("{e:#}"))).into_iter().collect();
        return Ok(json!({"job": addr(id), "ok": r.is_ok(), "photos": r.ok().map(|o| o.json["photos"].clone()), "findings": found}).into());
    }
    if a.get("timeline").is_some() {
        let s = app.seq(a)?.id;
        ensure!(id == 0 || jobs::sequence(&p, &j).is_some_and(|q| q.id == s), "job:{id} is of another timeline than timeline:{s}");
        j.sequence = s;
    }
    // (the encoder is asked now: what it says is in what follows)
    let asked = jobs::sequence(&p, &j).zip(ExportSettings::from_params(&j.params).ok()).and_then(|(s, set)| jobs::passes(s, &set, true));
    let mut v = jobs::quick_check(&p, &j, &stopped(app));
    v.extend(asked.filter(|f| f.level == jobs::Level::Info));
    // (not for pictures without sound)
    if let Some((s, (x, y))) = jobs::sequence(&p, &j).and_then(|s| Some((s, jobs::range(&j, s).ok()?))) {
        let set = ExportSettings::from_params(&j.params).unwrap_or_default();
        if set.kind != pn_engine::export::Kind::AudioOnly {
            for (text, all) in unseen(s, (s.rate.from_frame(x), s.rate.from_frame(y))) {
                v.push(jobs::Finding::new("seen", if all { jobs::Level::Warning } else { jobs::Level::Info }, text))
            }
        }
        if !matches!(set.kind, pn_engine::export::Kind::ImageSequence | pn_engine::export::Kind::Still) {
            for (text, all) in super::audio::unheard(s, (s.rate.from_frame(x), s.rate.from_frame(y))) {
                v.push(jobs::Finding::new("heard", if all { jobs::Level::Warning } else { jobs::Level::Info }, text))
            }
        }
    }
    // ok is of what was looked at: settings and what is there, and with deep some of the pictures and all of the sound
    let mut looked = json!({"pictures": 0, "sound": false, "for": "settings, media and what can be seen and heard of the timeline; deep=true decodes some pictures and the sound"});
    if a.bool("deep") == Some(true) {
        if let Some((s, (x, y))) = jobs::sequence(&p, &j).and_then(|s| Some((s, jobs::range(&j, s).ok()?))) {
            let set = ExportSettings::from_params(&j.params).unwrap_or_default();
            let at = if set.kind == pn_engine::export::Kind::AudioOnly { vec![] } else { pn_engine::job::sampled(s, (x, y)) };
            let heard = set.audio != pn_media::AudioCodec::None && s.audio.iter().any(|t| !t.clips.is_empty());
            looked = json!({"pictures": at.len(), "of": y - x, "frames": at, "sound": heard, "for": "pictures that cannot be read or leave the range of the output, in these frames; loudness and peak of all the sound; qc(op=scan) looks at every frame"});
        }
        v.extend(pn_engine::job::deep_check(&app.engine, &p, &j, &|x, what| (c.progress)(x, what), &|| (c.cancelled)())?);
    }
    v.sort_by_key(|f| std::cmp::Reverse(f.level));
    let worst = v.iter().map(|f| f.level).max();
    Ok(json!({"job": addr(id), "timeline": jobs::sequence(&p, &j).map(|s| format!("timeline:{}", s.id)), "range": jobs::sequence(&p, &j).map(|s| range_json(&j, s, None)), "delivery": jobs::sequence(&p, &j).map(|s| delivery(&j, s)), "ok": worst.is_none_or(|l| l < jobs::Level::Error), "looked_at": looked, "findings": v}).into())
}
fn show(p: &Project, j: &RenderJob, s: Option<JobStatus>, full: bool) -> Value {
    let seq = jobs::sequence(p, j);
    let set = ExportSettings::from_params(&j.params).unwrap_or_default();
    let done_with_damage = s.as_ref().is_some_and(JobStatus::done_with_damage);
    let mut o = match s {
        Some(s) => {
            let mut v = serde_json::to_value(&s).unwrap_or_default();
            if let Some(m) = v.as_object_mut() {
                m.remove("id");
            }
            v
        }
        None => json!({"state": "waiting", "path": seq.map(|s| jobs::output_path(j, p, s))}),
    };
    if done_with_damage {
        o["outcome"] = json!("done_with_damage");
    }
    o["job"] = json!(addr(j.id));
    o["name"] = json!(name_of(j, p));
    // (`held` is what it waits for at this moment: playing, recording)
    o["enabled"] = json!(!j.held);
    if j.photos.is_some() {
        super::photo::queued::show(p, j, &mut o);
        return o;
    }
    if let Some(n) = jobs::renamed(p, j) {
        o["renamed"] = json!(format!("{n} exists already"));
    }
    if let Some(s) = seq {
        o["timeline"] = json!(format!("timeline:{}", s.id));
        o["summary"] = json!(set.summary(s, &p.color_of(s).output));
        o["range"] = range_json(j, s, None);
        o["delivery"] = delivery(j, s);
        if let Ok((x, y)) = jobs::range(j, s) {
            o["frames"] = json!(y - x);
            o["estimated_bytes"] = json!(set.estimate(s, (s.rate.from_frame(y) - s.rate.from_frame(x)).secs()));
        }
    }
    if full {
        o["preset"] = json!(j.preset);
        o["values"] = j.params.to_view(schemas::job(), None);
    }
    o
}
fn job(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let ex = &app.engine.exporter;
    let p = app.project();
    // the queue first, then other work (proxies)
    let other = |s: &JobStatus| {
        let mut v = serde_json::to_value(s).unwrap_or_default();
        // numbers of the queue belong to the project that is open: a render of another one is shown, not addressed
        if s.project == p.uuid || s.key().project.is_empty() {
            v["job"] = json!(addr(s.id));
        } else {
            v["of"] = json!(format!("project '{}'", s.project_name));
        }
        if let Some(m) = v.as_object_mut() {
            m.remove("id");
        }
        v
    };
    let one_of = |id: Id, full: bool| -> Result<Value> {
        match jobs::job(&p, id) {
            Some(j) if id == 0 || p.queue.iter().any(|x| x.id == id) => Ok(show(&p, &j, ex.status(id).filter(|_| id != 0), full)),
            _ => Ok(other(&ex.status(id).with_context(|| format!("no job:{id}"))?)),
        }
    };
    Ok(match a.op() {
        "list" => {
            let mut v: Vec<Value> = p.queue.iter().map(|j| show(&p, j, ex.status(j.id), false)).collect();
            v.extend(ex.list().iter().filter(|s| s.project != p.uuid || !p.queue.iter().any(|j| j.id == s.id)).map(other));
            json!({"jobs": v})
        }
        "get" => one_of(one(a)?, true)?,
        "log" => {
            let id = one(a)?;
            // it is there at all
            one_of(id, false)?;
            let lines = ex.log_of(id).into_iter().map(|l| {
                let mut v = json!({"at": sys::local_time(l.at), "what": l.what});
                if !l.text.is_empty() {
                    v["text"] = json!(l.text)
                }
                v
            });
            json!({"job": addr(id), "log": lines.collect::<Vec<_>>()})
        }
        _ => {
            let id = one(a)?;
            let end = std::time::Instant::now() + std::time::Duration::from_secs_f64(crate::value::capped("timeout", a.f64("timeout").unwrap_or(20.0), crate::value::WAIT));
            loop {
                let left = end.saturating_duration_since(std::time::Instant::now()).min(std::time::Duration::from_millis(500));
                let s = ex.wait(id, left).with_context(|| match p.queue.iter().any(|j| j.id == id) {
                    true => format!("job:{id} has not been started; use render(op=start)"),
                    false => format!("no job:{id}. Jobs: {}", p.queue.iter().map(|j| addr(j.id)).chain(ex.list().iter().map(|s| addr(s.id))).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")),
                })?;
                (c.progress)(s.progress as f64, "rendering");
                if !s.live() || std::time::Instant::now() >= end || (c.cancelled)() {
                    break one_of(id, false)?;
                }
            }
        }
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    use std::sync::Arc;
    fn app() -> (Arc<App>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pn-render-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project::default();
        let sid = {
            p.next_id = 100;
            let t = Track { id: 50, clips: vec![Arc::new(Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND, ..Default::default() })], ..Default::default() };
            p.add_sequence(Sequence { name: "EP01".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() })
        };
        p.active_sequence = sid;
        (App::new(Engine::with(Document::new(p))), dir)
    }
    fn call(a: &App, tool: &str, v: Value) -> Value {
        a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    #[test]
    fn queue_is_part_of_the_project() {
        let (a, dir) = app();
        // the draft is always there, with the first preset
        let d = call(&a, "job", json!({"op": "get", "job": "job:0"}));
        assert_eq!(d["preset"], "youtube_4k");
        call(&a, "param_set", json!({"target": "job:0", "values": {"location": dir.to_string_lossy(), "file_name": "{timeline} {codec}"}}));
        call(&a, "render", json!({"op": "set", "job": "job:0", "preset": "master_prores"}));
        let r = call(&a, "render", json!({"op": "add", "start": false, "preset": "master_prores"}));
        assert!(r["path"].as_str().unwrap().ends_with("EP01 prores422_hq.mov"), "{r}");
        let id = r["job"].as_str().unwrap().to_string();
        let p = a.engine.doc.snapshot();
        assert_eq!((p.queue.len(), p.queue[0].preset.as_str()), (1, "master_prores"));
        // parameters through param_set, reset goes back to the preset
        call(&a, "param_set", json!({"target": id, "values": {"codec": "prores422"}}));
        assert_eq!(call(&a, "param_get", json!({"target": id, "params": ["codec"]}))["params"][0]["value"], "prores422");
        call(&a, "param_set", json!({"target": id, "values": {"codec": null}}));
        assert_eq!(call(&a, "param_get", json!({"target": id, "params": ["codec"]}))["params"][0]["value"], "prores422_hq");
        // order, copies, hold
        let two = call(&a, "render", json!({"op": "duplicate", "job": id}))["job"].as_str().unwrap().to_string();
        call(&a, "render", json!({"op": "move", "job": two, "index": 0}));
        call(&a, "render", json!({"op": "set", "job": two, "enabled": false, "name": "B"}));
        let l = call(&a, "job", json!({"op": "list"}));
        assert_eq!((l["jobs"][0]["name"].as_str(), l["jobs"][0]["enabled"].as_bool(), l["jobs"][1]["state"].as_str()), (Some("B"), Some(false), Some("waiting")));
        call(&a, "render", json!({"op": "remove", "jobs": [two]}));
        assert_eq!(a.engine.doc.snapshot().queue.len(), 1);
        a.engine.doc.undo();
        assert_eq!(a.engine.doc.snapshot().queue.len(), 2, "removing a job is undoable");
        // errors say what to do
        let e = format!("{:#}", a.call(&Ctx::none(), "render", json!({"op": "add", "path": "/tmp/x.mp4", "preset": "master_prores"})).err().unwrap());
        assert!(e.contains(".mov"), "{e}");
        let e = format!("{:#}", a.call(&Ctx::none(), "render", json!({"op": "set", "job": "job:0", "preset": "nope"})).err().unwrap());
        assert!(e.contains("youtube_4k"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn checks_name_object_cause_and_next_step() {
        let (a, dir) = app();
        call(&a, "param_set", json!({"target": "job:0", "values": {"location": dir.to_string_lossy()}}));
        call(&a, "render", json!({"op": "set", "job": "job:0", "preset": "vertical_1080"}));
        let r = call(&a, "render", json!({"op": "check", "job": "job:0"}));
        let kinds: Vec<&str> = r["findings"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["shape"], "{r}");
        // a gap and an existing file
        a.engine.doc.edit("gap", "", |p| {
            let s = p.active_sequence;
            let t = p.seq_mut(s)?.video[0].id;
            p.track_mut(s, t)?.clips.push(Arc::new(Clip { id: 60, kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * 2, dur: Time::SECOND, ..Default::default() }));
            Ok(())
        }).unwrap();
        std::fs::write(dir.join("EP01.mp4"), b"x").unwrap();
        let r = call(&a, "render", json!({"op": "check", "job": "job:0"}));
        let kinds: Vec<&str> = r["findings"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
        assert!(kinds.contains(&"gaps") && kinds.contains(&"exists"), "{r}");
        assert!(r["ok"].as_bool().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn wait(a: &App, j: &Value) -> Value {
        // one wait ends after 25 s at most; on a busy machine the job may not have begun by then
        let mut v = Value::Null;
        for _ in 0..12 {
            v = call(a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
            if v["paused"] == true || !matches!(v["state"].as_str(), Some("running" | "waiting" | "queued")) {
                break;
            }
        }
        v
    }
    /// B-6: two jobs never write one file, and nothing is replaced that was not agreed to.
    #[test]
    fn one_place_one_job() {
        let (a, dir) = app();
        let path = dir.join("mix.wav");
        let add = |extra: Value| {
            let mut v = json!({"op": "add", "path": path, "settings": {"kind": "audio_only", "audio": "pcm24"}});
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            a.call(&Ctx::none(), "render", v)
        };
        // the others wait behind a sequence that is paused while it is being written
        call(&a, "render", json!({"op": "set", "job": "job:0", "preset": "png16", "values": {"location": dir.to_string_lossy(), "size": [1920, 1080], "file_name": "busy"}}));
        let busy = call(&a, "render", json!({"op": "add", "preset": "png16", "values": {"size": [1920, 1080]}}));
        let id: Id = busy["job"].as_str().unwrap()[4..].parse().unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while a.engine.exporter.status(id).is_none_or(|s| s.state == JobState::Queued) {
            assert!(std::time::Instant::now() < end, "the sequence does not start");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(a.engine.exporter.pause(id, true), "{:?}", a.engine.exporter.status(id));
        let one = add(json!({})).unwrap().json;
        let n = a.engine.doc.snapshot().queue.len();
        for x in [json!({}), json!({"overwrite": true})] {
            let e = format!("{:#}", add(x).err().unwrap());
            assert!(e.contains("is being written by"), "{e}");
        }
        assert_eq!(a.engine.doc.snapshot().queue.len(), n, "a refused job is not queued");
        let two = add(json!({"keep_both": true})).unwrap().json;
        assert!(two["path"].as_str().unwrap().ends_with("mix 2.wav"), "{two}");
        // a frame of the sequence that is being written is taken too
        let e = format!("{:#}", a.call(&Ctx::none(), "render", json!({"op": "add", "path": dir.join("busy.000003.png"), "settings": {"kind": "still", "image_format": "png16"}})).err().unwrap());
        assert!(e.contains("is being written by"), "{e}");
        // what appears meanwhile is not replaced either
        std::fs::write(&path, b"mine").unwrap();
        call(&a, "render", json!({"op": "resume", "job": busy["job"]}));
        let r = wait(&a, &one);
        assert_eq!((r["state"].as_str(), std::fs::read(&path).unwrap().as_slice()), (Some("done"), &b"mine"[..]), "{r}");
        assert!(r["path"].as_str().unwrap() != path.to_string_lossy() && Path::new(r["path"].as_str().unwrap()).exists() && r["warnings"][0].as_str().unwrap().contains("could not be used"), "{r}");
        wait(&a, &two);
        // over media of the project: never
        std::fs::write(dir.join("src.wav"), b"x").unwrap();
        a.engine.doc.edit("m", "", |p| {
            let id = p.new_id();
            p.media.insert(id, Arc::new(MediaItem { id, name: "src.wav".into(), path: dir.join("src.wav").to_string_lossy().into(), ..Default::default() }));
            Ok(())
        }).unwrap();
        let e = format!("{:#}", a.call(&Ctx::none(), "render", json!({"op": "add", "path": dir.join("SRC.wav"), "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}})).err().unwrap());
        assert!(e.contains("media of this project"), "{e}");
        assert_eq!(std::fs::read(dir.join("src.wav")).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// B-14: the old file is there until the new one is complete, whatever happens.
    #[test]
    fn a_wav_is_replaced_only_by_a_complete_one() {
        let (a, dir) = app();
        let path = dir.join("old.wav");
        std::fs::write(&path, b"precious").unwrap();
        let go = || call(&a, "render", json!({"op": "add", "path": path, "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}}));
        // a full disk, at the start and at the end (the last bytes are written when the file is closed)
        for left in [10, 100_000] {
            pn_base::output::simulate_full(&dir, Some(left));
            let r = wait(&a, &go());
            assert_eq!((r["state"].as_str(), r["cause"]["kind"].as_str()), (Some("failed"), Some("disk_full")), "{r}");
            assert_eq!(std::fs::read(&path).unwrap(), b"precious");
        }
        pn_base::output::simulate_full(&dir, None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing is left behind");
        let r = wait(&a, &go());
        assert_eq!(r["state"], "done", "{r}");
        assert!(std::fs::read(&path).unwrap().starts_with(b"RIFF"));
        // an image sequence on a full disk says so as well
        pn_base::output::simulate_full(&dir, Some(10));
        let r = call(&a, "render", json!({"op": "add", "path": dir.join("s.png"), "settings": {"kind": "image_sequence", "image_format": "png8", "width": 320, "height": 180}}));
        assert_eq!(wait(&a, &r)["cause"]["kind"], "disk_full");
        pn_base::output::simulate_full(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// B-11: a quiet recording reaches the target whatever the fader's range; a target that peaks keep out of reach is reported.
    #[test]
    fn loudness_is_reached_or_reported() {
        let (a, dir) = app();
        let sine = |db: f32, click: bool| -> Vec<f32> {
            (0..48000 * 4)
                .flat_map(|i| {
                    let v = (i as f32 * 997.0 * std::f32::consts::TAU / 48000.0).sin() * 10f32.powf(db / 20.0);
                    let v = if click && i % 9600 < 24 { 0.9 } else { v };
                    [v, v]
                })
                .collect()
        };
        for (name, db, click) in [("quiet", -36.0, false), ("peaky", -50.0, true)] {
            let src = dir.join(format!("{name}.wav"));
            pn_audio::offline::write_wav(&src, 48000, 2, 24, &sine(db, click)).unwrap();
            call(&a, "media_import", json!({"paths": [src]}));
            let m = a.engine.doc.snapshot().media.values().find(|m| m.name.starts_with(name)).unwrap().id;
            call(&a, "timeline", json!({"op": "from_media", "name": name, "media": [format!("media:{m}")]}));
            let out = dir.join(format!("{name}-out.wav"));
            let j = call(&a, "render", json!({"op": "add", "path": out, "settings": {"kind": "audio_only", "audio": "pcm24", "loudness_lufs": -14}}));
            let r = wait(&a, &j);
            assert_eq!(r["state"], "done", "{r}");
            call(&a, "media_import", json!({"paths": [out]}));
            let m = a.engine.doc.snapshot().media.values().find(|m| m.path == out.to_string_lossy()).unwrap().id;
            let f = call(&a, "audio_measure", json!({"op": "loudness", "target": format!("media:{m}")}));
            let (lufs, tp) = (f["integrated_lufs"].as_f64().unwrap(), f["true_peak_dbtp"].as_f64().unwrap());
            assert!(tp <= -0.9, "{f}");
            // what is claimed is what is in the file
            let n = &r["normalised"];
            assert!((n["lufs"].as_f64().unwrap() - lufs).abs() < 0.3, "{n} {lufs}");
            if click {
                assert!(lufs < -15.0 && r["warnings"][0].as_str().unwrap().contains("instead of -14.0"), "{r}");
            } else {
                assert!((lufs + 14.0).abs() < 0.3 && r["warnings"].is_null() && (n["gain"].as_f64().unwrap() - 22.0).abs() < 0.5, "{r}");
            }
            // the project's faders are as they were
            assert_eq!(a.engine.doc.snapshot().active().unwrap().master.float(schemas::track_audio(), "volume", Time::ZERO), 0.0);
        }
        // the main fader itself ends at +12 dB: the tool says what it reached
        let q = a.engine.doc.snapshot().sequences.values().find(|s| s.name == "quiet").unwrap().id;
        let r = call(&a, "audio_process", json!({"op": "normalize", "target": "master", "level": -14, "timeline": format!("timeline:{q}")}));
        assert!((r["gain_db"].as_f64().unwrap() - 12.0).abs() < 0.01 && (r["reached"].as_f64().unwrap() + 24.0).abs() < 0.5 && r["warning"].as_str().unwrap().contains("end of its travel"), "{r}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// The light level of an HDR10 movie is that of its pictures, in the job and in the file. One small hardware encode: run by hand.
    #[test]
    #[ignore = "uses the hardware encoder"]
    fn light_level_is_measured() {
        let (a, dir) = app();
        call(&a, "timeline", json!({"op": "create", "name": "hdr", "rate": "25", "size": [640, 360]}));
        call(&a, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}));
        let out = dir.join("hdr.mov");
        let j = call(&a, "render", json!({"op": "add", "path": out, "settings": {"codec": "hevc10", "color_space": "pq", "audio": "none", "bitrate_mbps": 8}}));
        let r = wait(&a, &j);
        assert_eq!(r["state"], "done", "{r}");
        let (cll, fall) = (r["light"]["max_cll"].as_f64().unwrap(), r["light"]["max_fall"].as_f64().unwrap());
        // one grey picture: the brightest pixel is the average, and it is not what is assumed for HDR10
        assert!((cll - fall).abs() < 1.0 && cll > 5.0 && cll < 900.0, "{r}");
        let c = pn_media::probe(&out).unwrap().video[0].tags.clone();
        assert!((c.max_cll as f64 - cll).abs() < 2.0 && (c.max_fall as f64 - fall).abs() < 2.0 && (c.master_max - 1000.0).abs() < 1.0, "{c:?} {r}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// B-7: job numbers belong to their project.
    #[test]
    fn jobs_of_two_projects() {
        let (a, dir) = app();
        let wav = |n: &str, start: bool| json!({"op": "add", "path": dir.join(n), "start": start, "settings": {"kind": "audio_only", "audio": "pcm24"}});
        let ja = call(&a, "render", wav("A.wav", true));
        assert_eq!(wait(&a, &ja)["state"], "done");
        // a long job of A that goes on
        call(&a, "render", json!({"op": "set", "job": "job:0", "preset": "png16", "values": {"location": dir.to_string_lossy(), "size": [320, 180], "file_name": "a"}}));
        let long = call(&a, "render", json!({"op": "add", "preset": "png16", "values": {"size": [320, 180]}}));
        let long_id: Id = long["job"].as_str().unwrap()[4..].parse().unwrap();
        assert!(a.engine.exporter.pause(long_id, true));
        let before = a.engine.doc.snapshot();
        // project B: the same numbers
        let mut b = Project { uuid: "another".into(), name: "B".into(), next_id: before.queue[0].id, ..(*before).clone() };
        b.queue.clear();
        a.engine.doc.reset(b);
        let jb = call(&a, "render", wav("B.wav", false));
        assert_eq!(jb["job"], ja["job"], "the numbers meet in this test");
        assert_eq!(call(&a, "job", json!({"op": "get", "job": jb["job"]}))["state"], "waiting", "what A did is not B's");
        let jc = call(&a, "render", wav("C.wav", false));
        assert_eq!(jc["job"], long["job"]);
        // nothing of B stops A's render
        assert!(a.call(&Ctx::none(), "render", json!({"op": "cancel", "job": jc["job"]})).is_err());
        assert!(a.call(&Ctx::none(), "render", json!({"op": "pause", "job": jc["job"]})).is_err());
        call(&a, "render", json!({"op": "clear"}));
        assert_eq!(a.engine.doc.snapshot().queue.len(), 2, "unrendered jobs stay");
        // A's render is listed, without a number
        let l = call(&a, "job", json!({"op": "list"}));
        let other = l["jobs"].as_array().unwrap().iter().find(|j| j["of"].is_string() && j["paused"] == true).unwrap_or_else(|| panic!("{l}"));
        assert!(other["job"].is_null());
        // B's own can be started
        let key = a.engine.exporter.list().into_iter().find(|s| s.id == long_id).unwrap().key();
        let r = call(&a, "render", json!({"op": "start"}));
        assert_eq!(r["started"].as_array().unwrap().len(), 2, "{r}");
        assert!(a.engine.exporter.cancel_key(&key), "the person may stop A's from the list of tasks");
        assert_eq!((wait(&a, &jb)["state"].as_str(), wait(&a, &jc)["state"].as_str()), (Some("done"), Some("done")));
        assert!(dir.join("B.wav").exists() && dir.join("C.wav").exists());
        // back in A its results are A's
        a.engine.doc.reset((*before).clone());
        assert_eq!(call(&a, "job", json!({"op": "get", "job": ja["job"]}))["path"], json!(dir.join("A.wav")));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn renders_pause_cancel_and_fail() {
        let (a, dir) = app();
        call(&a, "render", json!({"op": "set", "job": "job:0", "preset": "png16", "values": {"location": dir.to_string_lossy(), "size": [320, 180]}}));
        let id = call(&a, "render", json!({"op": "add", "start": false, "preset": "png16", "values": {"size": [320, 180]}}))["job"].as_str().unwrap().to_string();
        let n: Id = id[4..].parse().unwrap();
        let ex = a.engine.exporter.clone();
        assert!(ex.status(n).is_none(), "adding does not start");
        // started, paused before it is done, resumed, done
        call(&a, "render", json!({"op": "start", "job": id}));
        assert!(ex.pause(n, true));
        std::thread::sleep(std::time::Duration::from_millis(150));
        let st = ex.status(n).unwrap();
        assert!(st.paused && st.live(), "{st:?}");
        call(&a, "render", json!({"op": "resume", "job": id}));
        let r = call(&a, "job", json!({"op": "wait", "job": id, "timeout": 25}));
        assert_eq!((r["state"].as_str(), r["frames_done"].as_i64()), (Some("done"), Some(25)), "{r}");
        assert!(dir.join("EP01.000000.png").exists() && r["size"].as_u64().unwrap() > 1000);
        // the same again: asked first, then replaced on request
        let e = format!("{:#}", a.call(&Ctx::none(), "render", json!({"op": "start", "job": id})).err().unwrap());
        assert!(e.contains("EP01.000000.png exists"), "{e}");
        call(&a, "render", json!({"op": "start", "job": id, "overwrite": true}));
        ex.cancel(n);
        ex.wait(n, std::time::Duration::from_secs(20));
        assert!(matches!(ex.status(n).unwrap().state, JobState::Cancelled | JobState::Done));
        // a still, written once; then the file exists (no movies here: tests keep off the hardware encoder)
        call(&a, "render", json!({"op": "set", "job": "job:0", "values": {"kind": "still", "file_name": "m"}}));
        let m = call(&a, "render", json!({"op": "add", "preset": "png16", "values": {"kind": "still", "size": [320, 180]}}))["job"].as_str().unwrap().to_string();
        let r = call(&a, "job", json!({"op": "wait", "job": m, "timeout": 25}));
        assert_eq!(r["state"], "done", "{r}");
        let e = format!("{:#}", a.call(&Ctx::none(), "render", json!({"op": "start", "job": m})).err().unwrap());
        assert!(e.contains("overwrite=true"), "{e}");
        let r = call(&a, "render", json!({"op": "start", "job": m, "keep_both": true}));
        assert!(r["started"][0]["path"].as_str().unwrap().ends_with("m 2.png"), "{r}");
        ex.wait(m[4..].parse().unwrap(), std::time::Duration::from_secs(25));
        // the mix at a loudness: silence is left alone
        call(&a, "render", json!({"op": "set", "job": "job:0", "preset": "wav", "values": {"loudness_on": true, "file_name": "s"}}));
        let w = call(&a, "render", json!({"op": "add", "preset": "wav", "values": {"loudness_on": true}}))["job"].as_str().unwrap().to_string();
        let r = call(&a, "job", json!({"op": "wait", "job": w, "timeout": 25}));
        assert_eq!(r["state"], "done", "{r}");
        // what cannot work fails with words, before anything is written
        call(&a, "render", json!({"op": "set", "job": m, "values": {"color_space": "nope"}}));
        let e = format!("{:#}", a.call(&Ctx::none(), "render", json!({"op": "start", "job": m, "keep_both": true})).err().unwrap());
        assert!(e.contains("nope"), "{e}");
        // finished jobs leave the queue together and come back with undo
        call(&a, "render", json!({"op": "clear"}));
        assert!(a.engine.doc.snapshot().queue.is_empty());
        a.engine.doc.undo();
        assert_eq!(a.engine.doc.snapshot().queue.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
