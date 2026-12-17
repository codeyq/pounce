use super::*;
use pn_model::limits;
use pn_engine::files::{self, Entry};
use pn_engine::hash::Verify;
use pn_engine::import::Watch;
use pn_engine::query::{Around, Query};
use pn_engine::{clones, ingest as copy, looks, relink as search};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "media_import", title: "Import media", zh: "导入媒体", core: true, ro: false, destr: false, idem: true, ops: &[],
            desc: "Import files and folders (recursive) into the media pool. Probes codec, size, rate, audio, timecode, camera metadata, sidecars (DJI .LRF becomes the proxy) and detects the log/gamut color space with evidence. Already imported files are returned as existing. The first footage of a project whose rate and size nobody chose decides those of new timelines (in the diff); chosen ones stay. Folders stay folders, as bins inside the bin (bins=false: everything flat). Recordings that a camera wrote as several files (GoPro chapters, DJI and AVCHD pieces, the sound files of P2) are one item. Numbered pictures are stills (listed as alike); as_sequence=true, or a pattern as a path (a.%04d.png, a.####.png), makes one clip of them (time-lapses, camera RAW too; one file named: of all beside it; holes of up to 10 numbers are in sequence.missing and show a neighbour, pictures of another shape in sequence.other_shape). EXR and DPX in numbers, and photographs taken at equal intervals (24 and more of one shape: lapses), are clips unless as_sequence=false. watch=<folder> (bin?, proxy?, wait?) instead of paths: what is written into it from now on is imported, each file once, when it has not changed for 2 s and is there to its end (longer when it does not say its length: 5 s, 30 s), or for wait seconds when that is longer; numbered pictures that a program writes one by one (renders, EXR, DPX) come as one sequence when the newest are whole; a writer that pauses longer than that brings a part, which is taken up again whole in a step of its own and marked grew (media_get); another recording saved under a name that came is a new item; stop=true ends it; watched lists them with their wait, what is there and waits: rests, incomplete, room (taken, not written), no_end (does not say its length), zeros (ends with zeros), written (open in another program), sequence (more pictures come), unreadable.",
            schema: || obj(json!({"watch": st("A folder: what is written into it from now on is imported when it is whole (media_proxy op=watch: proxies of it)."), "stop": boolean("watch: no more."), "wait": num("watch: seconds a file stands still at least before it comes (default 2; 0 = the default; at most 3600)."), "paths": strs("Absolute paths of files or folders (~ allowed)."), "as_sequence": boolean("Numbered pictures are one clip."), "parts": boolean("Every layer of a Photoshop document and every page of a PDF as an item of its own (blend mode and opacity of a layer are in its metadata)."), "rate": st("Frame rate of image sequences (24, 23.976, 60000/1001); default: what the files say, else the timeline's."), "bin": st("Bin id to import into."), "bins": boolean("Folders become bins, as they are nested (default true).")})), run: import }.into(),
        D { name: "media_get", title: "Media info", zh: "媒体信息", core: true, ro: true, destr: false, idem: true, ops: &[],
            desc: "Query media pool items: filter by ids, text, camera, space, bin, kind (video/audio/still), unused=true. text is the search language of the pool: words match names, metadata, notes, keywords; field:value terms cam, space, codec, fps, res, iso, lens, label, rating, used, kind, dur, date, reel, note, key, bin, offline, proxy, sure, person, meta (meta:iso=800) with >= <= > < (e.g. \"cam:zf fps:60 rating:>=3 -used:0\"); a | b either, (…) groups, -(…) not. fields: basic (default), streams, meta, color, usage, layers (of ids: OpenEXR, Photoshop), peaks (of ids: lowest and highest sample of each of bins (100) equal parts of the first stream of sound, between from and to (seconds); 400 values in all at most; with rms the RMS as a third; not_yet while the sound is made ready), rms, extensions (the media extensions that read, decode and develop it). Durations in seconds. as=tape lays what was found end to end as one clip (order: name, timecode, camera, duration, date, bin): at names the clip and its time at a second of the tape, from/to gives the sources of a stretch, ready for place(sources).",
            schema: || obj(json!({"ids": strs("media:7 ..."), "text": st("Search."), "camera": st("Camera make/model contains."), "space": st("Color space id."), "bin": st("Bin id or name; bin:0 the main one; a smart bin gives what it shows; bins that Pounce fills: bin:all, bin:unused, bin:offline, bin:rejected, bin:unsure, bin:camera-1a2b."), "kind": en(&["video", "audio", "still"], "Media kind."), "unused": boolean("Only items not used in any timeline."), "offline": boolean("Only missing files."), "fields": strs("basic, streams, meta, color, usage, layers, peaks, rms, extensions"), "limit": int("Max items (default 100)."), "offset": int("Skip items."), "bins": int("Parts of the sound."), "max_tokens": int("Answer no longer than this; left_out says what is missing."), "as": en(&["list", "tape"], "How it is shown."), "order": en(super::story::reel::ORDERS, "as=tape: order."), "at": num("as=tape: second of the tape."), "from": num("Seconds."), "to": num("Seconds.")})), run: get }.into(),
        D { name: "media_set", title: "Edit media items", zh: "修改媒体", core: false, ro: false, destr: true, idem: true, ops: &["set", "mark", "transform", "trash", "restore", "trash_empty", "remove", "duplicate", "order", "bin_create", "bin_set", "bin_rename", "bin_remove", "bin_move", "bin_auto"],
            desc: "op=set(ids, values:{name,label,rating(-1 rejects),notes,keywords, meta:{scene,shot,take,camera,reel,comments,keywords,field:<name of one's own>}, custom:{<field of media_table op=define>: value}, audio_map ([2,1]: the channel of the file at every place, 0 = none; \"\" = as it is), color_space,range(auto|video|full),exposure,proxy_path, growing (a file still being written: its length and pictures follow it), alpha(auto|ignore|straight|premultiplied), par (pixel aspect, 0 = file's; 1.33 desqueezes anamorphic), rotation (degrees clockwise, on top of the file's: 0, 90, 180, 270), start_timecode (hh:mm:ss:ff, \"\" = file's), sequence_rate, part (PSD layer, PDF page), long_side (vector graphics, px), sound_field (auto|ambix|fuma|n3d: what sound of 4, 9 or 16 channels is, where its file does not say it), raw:{space,exposure,temperature,tint,highlights,noise,sharpness,lens,size}}); mark(ids, in, out, sound_in?, sound_out?: marks of the sound where they are others) source marks (empty string clears); transform(ids, mode=managed|lut|bypass|inherit, lut?, lut_input?, lut_mix?, look?, look_mix?) how these items reach the screen, stronger than the camera rule (color_manage rule_set); trash(ids: media, timelines, bins with all they hold) puts them into the Trash bin, timelines keep the clips, restore(ids, bin?) takes them out again, trash_empty removes for good what is in the Trash and not used elsewhere; remove(ids, force) removes from the project (force also deletes timeline clips); order(ids, by: places | before: id | after: id) manual order of media inside a bin, or of bins among their neighbours; duplicate(ids: media, timelines, bins with all they hold, bin?) adds second items of the same files with their own metadata, marks and colour; bin_create(name, parent, query?) (a bin with a query is a smart bin showing every match of the search language), bin_set(bin, name?, parent?, label?, query?, enabled?) (a disabled bin is left out of searches and smart bins), bin_rename(bin,name), bin_remove(bin) keeps its contents one level up; bin_move(ids, bin) moves media, timelines and bins; bin_auto(kinds: camera, date, space, rate, keyword, person (who speaks, by name), content, quality, people, unused, offline; default all) makes smart bins by what there is, again only for what is new.",
            schema: || obj(json!({"ids": strs("media ids (timelines and bins too for bin_move)"), "values": free("Properties to change."), "in": st("Source in (seconds or frames)."), "out": st("Source out."), "sound_in": st("Source in of its sound, where it is another."), "sound_out": st("Source out of its sound."), "force": boolean("Remove even when used."), "bin": st("Bin id."), "by": int("Places, negative = towards the start."), "before": st("media id"), "after": st("media id"), "enabled": boolean("Bin takes part in searches and smart bins."), "name": st("Bin name."), "parent": st("Parent bin id."), "query": st("Search of a smart bin."), "kinds": strs("bin_auto: camera, date, space, rate, keyword, person, content, quality, people, unused, offline."), "label": st("Undo label; with bin_set the label color goes into color."), "color": st("Label color of a bin."), "mode": en(&["managed", "lut", "bypass", "inherit"], "Transform mode."), "lut": st("LUT path or builtin:<id>."), "lut_input": st("Space the LUT expects: auto, native or an id."), "lut_output": st("Space the LUT emits."), "lut_mix": num("0..1"), "look": st("Creative look."), "look_mix": num("0..1")})), run: set }.into(),
        D { name: "media_relink", title: "Relink media", zh: "重新链接媒体", core: false, ro: false, destr: false, idem: true, ops: &["list", "suggest", "auto", "set", "along"],
            desc: "Find missing media. op=list shows offline items, and those whose file is another recording now than the one imported (replaced; set with the same path takes it as it is); suggest(folders?, ids?) looks for files without changing anything (by default around the other media, the project and on other volumes) and scores them; evidence of a match: content (the file that was imported, whatever it is called), size (name and size, for items from before contents were remembered), timecode (another file recorded at the same time: first timecode other than 0, rate, length, reel), name, other_content (same name, another recording); auto(folders?) relinks what is certain (content, size; with match=timecode what was recorded at the same time, whatever it is called; with loose any name); set(id, path) points one item to a file. What is linked is probed: another recording brings its own length, rate, size, colour and sound, and the answer says what is different. not_searched: folders that could not be read. along: files that stay on this Mac when the film is packed, archived or copied, because they are not those that it was made with as far as it knows; only the person lets them go along, in the window.",
            schema: || obj(json!({"folders": strs("Folders to search recursively."), "ids": strs("Only these items."), "id": st("media id"), "path": st("New file path."), "paths": strs("along: files that the person lets go along."), "match": en(&["content", "timecode"], "timecode: every media file in the folders is opened, and files of other names that were recorded at the same time are found (auto: taken)."), "loose": boolean("Accept files of which only the name agrees.")})), run: relink }.into(),
        D { name: "media_browse", title: "Browse disks and looks", zh: "浏览磁盘与风格", core: false, ro: true, destr: false, idem: true, ops: &["volumes", "list", "info", "luts", "suggest"],
            desc: "What there is to import. op=volumes: disks with free space, network volumes, camera cards ; list(path, deep?) a folder: folders, media files with size and date, what is imported already; camera folder structures (DCIM, M4ROOT, CLIPS001 ...) show their clips ; info(path) codec, size, rate, camera, color space with evidence, without importing ; luts: LUT files of the library and other applications with the camera space they expect; origin=content: byte for byte the file its maker published (known by checksum), name: only named like the maker's, its content is unknown ; suggest(ids? media | space, camera?) LUTs for a camera, best first, and where a missing official LUT is offered and belongs.",
            schema: || obj(json!({"path": st("Folder or file."), "deep": boolean("Everything below, without folders."), "text": st("Filter by name."), "ids": strs("media ids"), "space": st("Color space id."), "camera": st("Camera model."), "limit": int("Max entries (default 200).")})), run: browse }.into(),
        D { name: "media_ingest", title: "Copy and import", zh: "拷贝并导入", core: false, ro: false, destr: false, idem: true, ops: &[],
            desc: "Copy camera media to a folder and import the copies. Every file is copied with its companions (XML, LRF, SRT), read back from the disk (past the memory of the system) and compared by checksum, and listed in an .mhl file, also when the copy is cancelled; nothing is overwritten. failed names everything that is not in the copy: files and folders that could not be read, what changed or appeared meanwhile. Only proven=true means that all of it is there and was read back: do not erase a card otherwise. paths: files, folders or whole cards; to: destination folder; name: subfolder (default: name of the card or folder); verify: xxh64 (default), md5 or off; also: further folders, better disks, that each get a copy of their own, made of the first proven one and held against the original (places says what became of each; proven is of all of them); report: a list of every file and place (.csv, .tsv, .json, .html, .pdf). media_manage op=verify holds the .mhl against the copies later.",
            schema: || req(obj(json!({"paths": strs("Files, folders or cards."), "to": st("Destination folder."), "name": st("Subfolder."), "verify": en(&["xxh64", "md5", "off"], "Checksum."), "also": strs("Further folders."), "report": st("List to write."), "overwrite": boolean("Replace an existing list."), "import": boolean("Import the copies (default true)."), "bin": st("Bin id."), "bins": boolean("The folders of the copy become bins (default false).")})), &["paths", "to"]), run: ingest }.into(),
    ]
}
/// A folder that is watched, or is no more.
fn watch(app: &App, a: &Args) -> Result<Out> {
    let path = abs_path(a.need("watch")?);
    ensure!(a.get("paths").is_none(), "paths are imported now, a folder is watched from now on: give one of them");
    // what is there and has not come yet, and why
    let waits = |path: &std::path::Path| {
        let l = app.engine.watched.waiting(path);
        let one = |(p, why): &(std::path::PathBuf, pn_engine::watched::Why)| json!({"path": p, "why": why.id()});
        (l.len(), l.iter().take(50).map(one).collect::<Vec<_>>())
    };
    let told = |app: &App| {
        let one = |f: &pn_engine::watched::Folder| {
            let (n, l) = waits(&f.path);
            let wait = f.wait.unwrap_or(pn_engine::watched::REST).max(pn_engine::watched::REST).as_secs_f64();
            let mut v = json!({"path": f.path, "bin": f.bin, "proxy": f.proxy, "wait": wait});
            if n > 0 {
                (v["waiting"], v["waits"]) = (json!(n), json!(l))
            }
            v
        };
        json!({"watched": app.engine.watched.folders().iter().map(one).collect::<Vec<_>>()})
    };
    // how long a file stands still before it comes: of this folder
    let wait = match a.get("wait") {
        None => None,
        Some(v) => {
            // (the schema holds it to 0..=3600: check::RANGES)
            let w = v.as_f64().unwrap_or(0.0).clamp(0.0, pn_engine::watched::LONGEST.as_secs_f64());
            ensure!(a.bool("stop") != Some(true), "wait is for a folder that is watched, not with stop");
            Some((w > 0.0).then(|| std::time::Duration::from_secs_f64(w)))
        }
    };
    if a.bool("stop") == Some(true) {
        let n = app.engine.watched.end(Some(&path));
        super::photo_follow::ended(app, &path);
        ensure!(n > 0, "{} is not watched", path.display());
        return Ok(told(app).into());
    }
    ensure!(path.is_dir(), "{} is no folder", path.display());
    if let Some(why) = pn_engine::import::way_round(&path).filter(|_| pn_engine::natives::folder(&path)) {
        app.returns.asked(&path);
        bail!("{why}")
    }
    let bin = a.get("bin").map_or(Ok(0), |v| place_of(&app.project(), v))?;
    if a.bool("dry_run") != Some(true) {
        app.engine.watched.begin(app.engine.doc.opened(), &path, bin);
        if let Some(w) = wait {
            app.engine.watched.wait(&path, w);
        }
        pn_engine::watched::run(&app.engine);
    }
    Ok(told(app).into())
}
fn import(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    if a.get("watch").is_some() {
        return watch(app, a);
    }
    ensure!(a.get("stop").is_none(), "stop is for watch");
    ensure!(a.get("wait").is_none(), "wait is for watch: how long a file in a watched folder stands still before it comes");
    ensure!(a.get("paths").is_some(), "paths is required: files or folders");
    let bin = a.get("bin").map_or(Ok(0), |v| place_of(&app.project(), v))?;
    (c.progress)(0.0, "probing");
    // (a project of another program: what is exported there is linked to it when it comes)
    a.strings("paths").iter().map(|p| abs_path(p)).filter(|p| pn_engine::natives::lies(p)).for_each(|p| app.returns.asked(&p));
    let dry = a.bool("dry_run") == Some(true);
    let w = Watch { progress: &|n, all, name| (c.progress)(n as f64 / all.max(1) as f64, name), cancelled: c.cancelled, dry, opened: bound::opened(), soon: c.actor == "person", ..Watch::none() };
    let rate = a.get("rate").map(|v| crate::reasons::frame_rate(&v.as_str().map_or_else(|| v.to_string(), str::to_string), "rate")).transpose()?;
    if let Some(r) = rate.filter(|r| !(0.1..=1000.0).contains(&r.fps())) {
        bail!("rate: {r} pictures a second are not possible; use 24, 23.976 or 60000/1001")
    }
    let runs = match a.bool("as_sequence") {
        Some(true) => Numbered::Run,
        Some(false) => Numbered::Single,
        None => Numbered::Auto,
    };
    // (a sound that comes with Pounce goes with the project)
    let paths = a.strings("paths").into_iter().map(|p| match pn_engine::sounds::own_of(&abs_path(&p)) {
        Some(s) => Ok(super::sounds::beside(app, a, s)?.to_string_lossy().into_owned()),
        None => Ok(p),
    });
    let paths = paths.collect::<Result<Vec<String>>>()?;
    let rep = pn_engine::import::import_numbers(
        &app.engine.doc,
        &paths,
        bin,
        &if a.bool("bins").unwrap_or(true) { pn_engine::import::folders(&a.strings("paths")) } else { vec![] },
        a.label(""),
        pn_engine::lapse::Numbers { runs, rate, parts: a.bool("parts") == Some(true) },
        &w,
    )
    .map_err(bound::told)?;
    let mut o = imported(app, &rep);
    if dry {
        o["dry_run"] = json!(true);
    }
    Ok(o.into())
}
fn imported(app: &App, rep: &pn_engine::import::ImportReport) -> Value {
    let p = rep.change.as_ref().map_or_else(|| app.project(), |c| c.1.clone());
    if let Some((x, y)) = rep.change.as_ref().filter(|(x, y)| (x.default_rate, x.default_w, x.default_h) != (y.default_rate, y.default_w, y.default_h)) {
        crate::value::warn(format!(
            "new timelines follow the first footage: {} fps {}x{} (was {} fps {}x{}); project_settings(op=set, values={{rate, size}}) chooses something else",
            y.default_rate, y.default_w, y.default_h, x.default_rate, x.default_w, x.default_h
        ))
    }
    // the same name, and another file behind it
    for m in rep.existing.iter().filter_map(|i| p.media.get(i)).filter(|m| !m.offline) {
        if pn_engine::reached::another(m) {
            crate::value::warn(format!("{} is another file now than the one that was imported as media:{}: media_relink(op=set, id=media:{}, path=...) reads it again", m.path, m.id, m.id))
        }
    }
    if rep.homeless && !rep.imported.is_empty() {
        crate::value::warn("the bin was deleted meanwhile: what was imported lies at the top".into())
    }
    let alike = if rep.imported.is_empty() { &[][..] } else { &rep.alike };
    let mut notes: Vec<String> =
        alike.iter().take(10).map(|(a, b, n, _)| format!("{a} to {b} are {n} stills; as_sequence=true makes one clip of them")).collect();
    if alike.len() > 10 {
        notes.push(format!("and {} more rows of numbered stills", alike.len() - 10))
    }
    notes.extend(said(rep));
    // curves without a formula: which LUT they go through
    let mut curves: std::collections::BTreeMap<String, usize> = Default::default();
    for (id, _) in &rep.closed {
        if let Some(t) = p.media.get(id).and_then(|m| closed::said(m, &p.resolve_pipeline(None, Some(m)))) {
            *curves.entry(t["text"].as_str().unwrap_or("").to_string()).or_default() += 1
        }
    }
    notes.extend(curves.into_iter().map(|(t, n)| if n > 1 { format!("{t} ({n} recordings)") } else { t }));
    for m in rep.imported.iter().filter_map(|i| p.media.get(i)) {
        if let Some(s) = pn_engine::reached::parts(m).filter(|s| !s.shapes.is_empty()) {
            let size = m.info.video.first().map_or(String::new(), |v| format!("{} x {}", v.width, v.height));
            let l: Vec<&str> = s.shapes.iter().map(|x| &x.1[..]).collect();
            notes.push(format!("of the {} pictures of {} {} {} of another shape than its {size}: shown whole in the middle of that, with nothing around", s.pictures, m.name, few(&l), are(l.len())))
        }
    }
    // what a file says of everything around that is more than one whole picture of one eye
    for m in rep.imported.iter().filter_map(|i| p.media.get(i)) {
        let t = m.sphere_told(0);
        if !t.is_empty() {
            notes.push(format!("{}: {t}", m.name))
        }
    }
    // of an animation: what is in its file and is not drawn
    for m in rep.imported.iter().filter_map(|i| p.media.get(i)) {
        if let Some(l) = m.info.meta.get("lottie.left_out") {
            notes.push(format!("{}: not drawn: {l}", m.name))
        }
    }
    let brief = |ids: &[Id]| ids.iter().filter_map(|i| p.media.get(i)).map(|m| basic(m)).collect::<Vec<_>>();
    let mut o = json!({"imported": brief(&rep.imported), "existing": rep.existing.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "failed": rep.failed.iter().map(|f| json!({"path": f.0, "error": f.1})).collect::<Vec<_>>(), "rev": app.engine.doc.revision(), "diff": rep.change.as_ref().map_or(json!({}), |(x, y)| diff::project(x, y))});
    if !rep.lapses.is_empty() {
        o["lapses"] = json!(rep.lapses);
    }
    if !rep.undecoded.is_empty() {
        o["no_decoder"] = json!(rep.undecoded.iter().take(20).map(|x| json!({"path": x.0, "why": x.1})).collect::<Vec<_>>());
        let names: Vec<&str> = rep.undecoded.iter().map(|x| file_name(&x.0)).collect();
        notes.push(format!("the pictures of {} cannot be decoded on this Mac: a media extension or Apple's Pro Video Formats may add a decoder, or convert to ProRes; the sound is there", few(&names)))
    }
    // sound that nothing decodes is said where it comes in: no other sound takes its place
    let unheard: Vec<(String, String)> = rep.imported.iter().filter_map(|i| p.media.get(i)).filter_map(|m| m.info.audio.iter().find_map(|a| pn_media::unheard_of(&a.codec)).map(|w| (m.name.clone(), w))).collect();
    if !unheard.is_empty() {
        o["no_sound_decoder"] = json!(unheard.iter().take(20).map(|x| json!({"name": x.0, "why": x.1})).collect::<Vec<_>>());
        notes.extend(unheard.iter().take(3).map(|(n, w)| format!("the sound of {n} is {w}")))
    }
    let unlike: Vec<(&str, &str)> = rep.imported.iter().filter_map(|i| p.media.get(i)).filter_map(|m| Some((&m.name[..], pn_media::not_exact(&m.info)?))).collect();
    if !unlike.is_empty() {
        o["not_exact"] = json!(unlike.iter().take(20).map(|x| json!({"name": x.0, "why": x.1})).collect::<Vec<_>>());
        notes.extend(unlike.iter().take(3).map(|(n, w)| format!("{n} is {w}")))
    }
    if !rep.skipped.is_empty() {
        o["skipped"] = json!({"count": rep.skipped.len(), "folders": rep.skipped.iter().take(20).map(|x| json!({"path": x.0, "is": x.1})).collect::<Vec<_>>()});
        // (a project of another program in the folder that was brought: what to export there)
        let (others, rest): (Vec<&str>, Vec<&str>) = rep.skipped.iter().map(|x| x.0.as_str()).partition(|p| pn_engine::natives::folder(std::path::Path::new(p)));
        notes.extend(others.iter().take(3).filter_map(|p| pn_engine::natives::way_round(std::path::Path::new(p))));
        let names: Vec<&str> = rest.iter().map(|p| file_name(p)).collect();
        if !names.is_empty() {
            notes.push(format!("{} folder{} left out: {}; a folder that is named itself is read", names.len(), if names.len() == 1 { " is" } else { "s are" }, few(&names)))
        }
    }
    if !alike.is_empty() {
        o["alike"] = json!(alike.iter().map(|(a, b, n, f)| json!({"first": a, "last": b, "count": n, "folder": f})).collect::<Vec<_>>());
    }
    if !notes.is_empty() && !(rep.imported.is_empty() && rep.existing.is_empty()) {
        o["notes"] = json!(notes)
    }
    o
}
fn few(v: &[&str]) -> String {
    let more = if v.len() > 3 { format!(" and {} more", v.len() - 3) } else { String::new() };
    format!("{}{more}", v.iter().take(3).copied().collect::<Vec<_>>().join(", "))
}
fn are(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}
/// What became of files that were to be a sequence, or that have several names.
fn said(rep: &pn_engine::import::ImportReport) -> Vec<String> {
    let mut v = vec![];
    for (no_number, why) in [(true, "the pictures of a sequence are named alike and end in a number (shot_0001.png)"), (false, "no other picture is numbered beside it")] {
        let l: Vec<&str> = rep.single.iter().filter(|x| x.1 == no_number).map(|x| &x.0[..]).collect();
        if !l.is_empty() {
            v.push(format!("as_sequence: {} {}: {why}", few(&l), if l.len() == 1 { "is a still" } else { "are stills" }))
        }
    }
    if rep.no_rate {
        v.push("rate: nothing of this is a sequence of pictures; as_sequence=true makes one of numbered stills".into())
    }
    let mut of: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for (a, b) in &rep.same {
        of.entry(file_name(b)).or_default().push(file_name(a))
    }
    let other: Vec<String> = of.into_iter().map(|(b, l)| (b, l.into_iter().filter(|a| *a != b).collect::<Vec<_>>())).filter(|x| !x.1.is_empty()).map(|(b, l)| format!("{} {} the same file as {b}, which is taken once", few(&l), are(l.len()))).collect();
    let more = other.len().saturating_sub(10);
    v.extend(other.into_iter().take(10));
    if more > 0 {
        v.push(format!("and {more} more files have several names"))
    }
    v
}
fn chroma(c: u16) -> &'static str {
    match c {
        420 => "4:2:0",
        422 => "4:2:2",
        _ => "4:4:4",
    }
}
/// "its file is another recording now ..."
fn its(m: &MediaItem, text: &str) -> String {
    format!("its {} {text}", if matches!(m.pictures(), Pictures::Run { .. }) { "sequence" } else { "file" })
}
pub(crate) fn basic(m: &MediaItem) -> Value {
    let mut o = json!({"id": mid(m.id), "name": m.name});
    // (a photo lasts as long as it is wanted)
    if !m.info.is_still() {
        o["duration_s"] = json!((m.info.duration.secs() * 1e4).round() / 1e4)
    }
    if let Some(v) = m.info.video.first() {
        let turn = if v.rotation != 0 { format!(" rot{}", v.rotation) } else { String::new() };
        let key = if m.info.is_still() { "photo" } else { "video" };
        o[key] = if m.info.is_still() { json!(format!("{}x{} {}{}-bit{turn}", v.width, v.height, if v.raw { "camera RAW " } else { "" }, v.bit_depth)) } else { json!(format!("{}x{} {} fps {} {}-bit {}{turn}", v.width, v.height, v.rate, v.codec, v.bit_depth, chroma(v.chroma))) };
        o["space"] = json!(m.color_space());
        if m.info.color_confidence < 0.6 && m.color_space_override.is_empty() {
            o["space_note"] = json!(m.info.color_reason)
        }
    }
    if let Some(s) = m.info.audio.first() {
        o["audio"] = json!(format!("{} {} Hz {} ch ×{}", s.codec, s.sample_rate, s.channels, m.info.audio.len()))
    }
    if !m.info.camera().is_empty() {
        o["camera"] = json!(m.info.camera())
    }
    for k in ["segments", "sound_files"] {
        if let Some(n) = m.info.meta.get(k) {
            o[k] = json!(n)
        }
    }
    if let Some(n) = m.info.meta.get("sound.unheard") {
        o["not_heard"] = json!(n)
    }
    if let Some(n) = m.info.meta.get("sequence.holes") {
        o["holes"] = json!(format!("no files for {n}; the picture before stands in"))
    }
    if m.offline {
        o["offline"] = json!(true)
    }
    if !m.fields.is_empty() {
        o["fields"] = json!(m.fields)
    }
    if m.good {
        o["good"] = json!(true)
    }
    if let Some([a, b]) = m.limit {
        o["subclip_s"] = json!([a.secs(), b.secs()])
    }
    // what an AI did to it, by whom (ai-provenance)
    if !m.by_ai.is_empty() {
        o["by_ai"] = json!(m.by_ai)
    }
    if let Some(t) = pn_engine::reached::replaced(m) {
        o["replaced"] = json!(its(m, &t))
    }
    if let Some(g) = m.grew {
        o["grew"] = json!({"was_s": (g.was.secs() * 1e3).round() / 1e3, "waited_s": (g.wait.secs() * 1e3).round() / 1e3, "text": format!("it grew after it came: its writer paused longer than the watched folder waited ({:.1} s); media_import watch wait= waits longer", g.wait.secs())})
    }
    if let Some(s) = pn_engine::reached::parts(m) {
        let mut q = json!({"pictures": s.pictures, "first": s.first, "last": s.last});
        for (k, v) in [("missing", &s.missing), ("replaced", &s.replaced), ("unreadable", &s.unreadable), ("written", &s.written)] {
            if !v.is_empty() {
                // (of thousands the first are enough)
                q[k] = json!(v.iter().take(50).map(|x| &x.1).collect::<Vec<_>>());
                if v.len() > 50 {
                    q[format!("{k}_count")] = json!(v.len())
                }
            }
        }
        if !s.shapes.is_empty() {
            q["other_shape"] = json!(s.shapes.iter().take(50).map(|x| &x.1).collect::<Vec<_>>());
            if s.shapes.len() > 50 {
                q["other_shape_count"] = json!(s.shapes.len())
            }
        }
        if !s.new.is_empty() {
            q["new"] = json!(s.new.iter().take(50).collect::<Vec<_>>())
        }
        o["sequence"] = q
    }
    if !m.proxy().is_empty() {
        o["proxy"] = json!(true)
    } else if m.proxy_gone {
        o["proxy"] = json!("missing: the recording is used")
    }
    o
}
pub(super) fn bin_of(p: &Project, v: &Value) -> Result<Id> {
    let by_id = id_of(v).filter(|i| p.bins.iter().any(|b| b.id == *i));
    let inside = |b: &Bin| p.bins.iter().find(|x| x.id == b.parent).map_or("at the top".to_string(), |x| format!("in '{}'", x.name));
    let by_name = |n: &str| crate::reasons::called("bin", n, p.bins.iter().map(|b| (b.id, b.name.clone(), inside(b))));
    match by_id {
        Some(i) => Some(i),
        None => v.as_str().map(by_name).transpose()?.flatten(),
    }
        .with_context(|| format!("no bin {v}. Bins: {}", p.bins.iter().map(|b| format!("{} (bin:{})", b.name, b.id)).collect::<Vec<_>>().join(", ")))
}
/// A bin that something is put into, or 0 for the main one: 0, "0", "bin:0" or "".
pub(super) fn place_of(p: &Project, v: &Value) -> Result<Id> {
    if v.as_i64() == Some(0) || matches!(v.as_str().map(str::trim), Some("" | "0" | "bin:0")) {
        return Ok(0);
    }
    let id = bin_of(p, v)?;
    ensure!(p.bins.iter().any(|b| b.id == id && b.query.is_empty()), "a smart bin shows what matches its search; nothing can be put into it");
    Ok(id)
}
/// Bins that Pounce fills, and the search each one is.
const AUTOMATIC: [(&str, &str); 5] = [("all", ""), ("unused", "used:0"), ("offline", "offline:yes"), ("rejected", "rating:<0"), ("unsure", "sure:<0.6 kind:video")];
/// A field without what it is compared with matches everything: who does not type it just now has made a mistake.
fn finished(k: &str, q: &Query) -> Result<()> {
    if let Some(f) = q.unfinished().first().filter(|_| pn_model::actor() != "person") {
        bail!("'{k}': {f}: names nothing, it needs what it is compared with ({f}:<...>)")
    }
    Ok(())
}
/// A search that finds nothing now is said: a word may be wrong, or what it looks for may come.
fn finds_nothing(p: &Project, q: &str) {
    if q.is_empty() || pn_model::actor() == "person" {
        return;
    }
    let (query, used) = (Query::parse(q), pn_model::use_counts(p));
    let trash = p.trashed_bins();
    let all = p.media.values().filter(|m| !trash.contains(&m.bin));
    let n = all.clone().count();
    let names: HashMap<Id, &str> = p.bins.iter().map(|b| (b.id, b.name.as_str())).collect();
    let photos = super::PhotoFacts::of(p, [&query]);
    let hit = |m: &MediaItem| query.matches(m, &Around { used: used.get(&m.id).copied().unwrap_or(0) as usize, bin: names.get(&m.bin).copied().unwrap_or(""), offline: m.offline || !m.lies_there(), ..photos.around(m.id) });
    if n > 0 && !all.clone().any(|m| hit(m)) {
        crate::value::warn(format!("the search \"{q}\" finds none of the {n} media items now; what comes later and fits lies in the bin"))
    }
}
/// The search of a smart bin; an empty one makes it a plain bin.
fn search_of(a: &Args) -> Result<Option<String>> {
    let Some(q) = a.str("query") else { return Ok(None) };
    finished("query", &Query::parse(q))?;
    Ok(Some(if crate::args::blank(q) { String::new() } else { q.into() }))
}
fn get(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids: Vec<Id> = a.ids("ids", "media")?;
    let used = pn_model::use_counts(&p);
    if let Some(i) = ids.iter().find(|i| !p.media.contains_key(i)) {
        bail!("no media:{i}. Items: media_get without ids lists them{}", if p.media.is_empty() { " (the pool is empty)" } else { "" })
    }
    // bins that Pounce fills are known by their words
    let word = a.str("bin").and_then(|b| b.strip_prefix("bin:")).filter(|w| AUTOMATIC.iter().any(|x| x.0 == *w) || w.starts_with("camera-")).map(str::to_string);
    let filled = word.as_deref().and_then(|w| AUTOMATIC.iter().find(|x| x.0 == w)).map(|x| Query::parse(x.1));
    let camera = word.as_deref().and_then(|w| w.strip_prefix("camera-")).map(|x| u64::from_str_radix(x, 16).context("a bin of a camera is bin:camera-1a2b")).transpose()?;
    // (bin:0 is the main one, what lies in no other)
    let main = |v: &Value| v.as_i64() == Some(0) || matches!(v.as_str(), Some("0" | "bin:0"));
    let bin = a.get("bin").filter(|_| word.is_none()).map(|v| if main(v) { Ok(0) } else { bin_of(&p, v) }).transpose()?;
    let smart = bin.and_then(|b| p.bins.iter().find(|x| x.id == b)).filter(|b| !b.query.is_empty()).map(|b| Query::parse(&b.query));
    let bin = if smart.is_some() { None } else { bin };
    let query = Query::parse(a.str("text").unwrap_or(""));
    finished("text", &query)?;
    query.unknown().into_iter().for_each(crate::value::warn);
    if let Some(cam) = a.str("camera").filter(|c| !c.trim().is_empty()) {
        let known: std::collections::BTreeSet<&str> = p.media.values().map(|m| m.info.camera()).filter(|c| !c.is_empty()).collect();
        if !known.iter().any(|k| k.to_lowercase().contains(&cam.to_lowercase())) {
            crate::value::warn(format!("no media is of a camera '{cam}'; cameras: {}", if known.is_empty() { "none is known".into() } else { known.into_iter().collect::<Vec<_>>().join(", ") }))
        }
    }
    if let Some(s) = a.str("space") {
        ensure!(pn_engine::query::space_known(&s.to_lowercase()), "unknown color space '{s}'. Similar: {}", nearest(s, pn_color::SPACES.iter().map(|x| x.id)).join(", "));
    }
    let smart = smart.or(filled);
    let trash = if query.is_empty() && smart.is_none() && camera.is_none() { p.trashed_bins() } else { p.quiet_bins() };
    let bin_names = pn_engine::query::bin_paths(&p);
    let fields = a.strings("fields");
    const FIELDS: &[&str] = &["basic", "streams", "meta", "color", "usage", "layers", "peaks", "rms", "extensions"];
    if let Some(f) = fields.iter().find(|f| !FIELDS.contains(&f.as_str())) {
        bail!("fields: no '{f}'; there are {}", FIELDS.join(", "))
    }
    let has = |k: &str| fields.iter().any(|f| f == k);
    let offline = |m: &MediaItem| m.offline || !m.lies_there();
    let need_offline = a.str("text").is_some_and(|t| t.contains("offline")) || a.bool("offline") == Some(true) || smart.is_some();
    let photos = super::PhotoFacts::of(&p, smart.iter().chain([&query]));
    let items: Vec<&std::sync::Arc<MediaItem>> = p
        .media
        .values()
        .filter(|m| {
            // every condition counts; what is named is shown, wherever it is
            let named = !ids.is_empty();
            if named && !ids.contains(&m.id) {
                return false;
            }
            let around = Around {
                used: used.get(&m.id).copied().unwrap_or(0) as usize,
                bin: bin_names.get(&m.bin).map_or("", String::as_str),
                offline: need_offline && offline(m),
                ..photos.around(m.id)
            };
            bin.map_or(named || !trash.contains(&m.bin), |b| m.bin == b)
                && query.matches(m, &around)
                && smart.as_ref().is_none_or(|q| q.matches(m, &around))
                && camera.is_none_or(|n| looks::CameraKey::of(m).is_some_and(|k| k.number() == n))
                && a.str("camera").is_none_or(|c| Query::parse(&format!("cam:\"{c}\"")).matches(m, &around))
                && a.str("space").is_none_or(|s| pn_color::input_space(s).map_or(s, |d| d.id) == m.color_space())
                && a.str("kind").is_none_or(|k| Query::parse(&format!("kind:{k}")).matches(m, &around))
                && (a.bool("unused") != Some(true) || around.used == 0)
                && (a.bool("offline") != Some(true) || around.offline)
        })
        .collect();
    if a.str("as") == Some("tape") {
        let ids: Vec<Id> = items.iter().map(|m| m.id).collect();
        return Ok(super::story::reel::answer(&p, &ids, a)?.into());
    }
    let total = items.len();
    let rms = has("rms");
    let bins = if has("peaks") || rms { Some(crate::peaks::asked(a, items.len(), rms)?) } else { None };
    let page = items.into_iter().skip(a.u32("offset").unwrap_or(0) as usize).take(a.u32("limit").unwrap_or(100) as usize);
    let out: Vec<Value> = page
        .map(|m| -> Result<Value> {
            let mut o = basic(m);
            if let Some(n) = bins {
                o["peaks"] = crate::peaks::of(app, m, a, n, rms)?;
            }
            if let Some(b) = p.foreign.beside(m) {
                o["beside"] = json!(if b.taken { format!("from beside the project; its old place is {}", b.other) } else { format!("from its old place; another recording lies beside the project: {}", b.other) })
            }
            o["path"] = json!(m.path);
            if m.bin != 0 {
                o["bin"] = json!(format!("bin:{}", m.bin))
            }
            if m.rating != 0 {
                o["rating"] = json!(m.rating)
            }
            if !m.flags.is_empty() {
                o["flags"] = json!(m.flags)
            }
            if !m.keywords.is_empty() {
                o["keywords"] = json!(m.keywords)
            }
            if !m.notes.is_empty() {
                o["notes"] = json!(m.notes)
            }
            if m.label != LabelColor::None {
                o["label"] = json!(m.label)
            }
            // marks of the source, in its seconds; those of the sound only where they are others
            let marks = [("in", m.mark_in), ("out", m.mark_out), ("sound_in", m.sound_in), ("sound_out", m.sound_out)];
            if marks.iter().any(|x| x.1.is_some()) {
                o["marks_s"] = marks.iter().filter_map(|(k, t)| Some((k.to_string(), json!(t.as_ref()?.secs())))).collect::<serde_json::Map<_, _>>().into()
            }
            if m.order != 0.0 {
                o["order"] = json!(m.order)
            }
            if has("streams") {
                o["streams"] = json!({"video": m.info.video, "audio": m.info.audio});
                for (i, a) in m.info.audio.iter().enumerate() {
                    if let Some(why) = pn_media::unheard_of(&a.codec) {
                        o["streams"]["audio"][i]["no_decoder"] = json!(why)
                    }
                }
                if !m.info.tracks.is_empty() {
                    o["streams"]["tracks"] = json!(m.info.tracks)
                }
            }
            if has("meta") {
                o["meta"] = json!(m.info.meta);
                if let (Some(tc), Some(r)) = (m.info.start_tc, m.tc_rate()) {
                    o["start_timecode"] = json!(r.timecode(tc, m.info.drop_frame))
                }
            }
            if has("color") {
                o["color"] = json!({"detected": m.info.color_space, "curve": closed::said(m, &p.resolve_pipeline(None, Some(m))), "reason": m.info.color_reason, "confidence": m.info.color_confidence, "override": m.color_space_override, "range": m.range_override, "exposure": m.exposure, "own_transform": m.pipeline, "pipeline": p.resolve_pipeline(None, Some(m))});
                if crate::doubt::unsure(m) {
                    o["color"]["likely"] = super::color::likely_json(m)
                }
            }
            if !m.mattes.is_empty() {
                // by what it lies beside it: both clocks, numbers, the first frames or frames that were given
                let by = |a: &pn_model::mattes::Attached| p.media.get(&a.media).map(|x| m.matte_by(a, x)).map(|(b, t)| json!({"by": b.id(), "frames": x_frames(m, t)}));
                o["mattes"] = json!(m.mattes.iter().map(|a| json!({"media": mid(a.media), "channel": if a.channel.is_empty() { "luma" } else { &a.channel }, "offset": a.offset, "lies": by(a)})).collect::<Vec<_>>())
            }
            if has("layers") {
                o["layers"] = layers(m)?
            }
            if has("extensions") {
                o["extensions"] = made_by(m)
            }
            if has("usage") {
                let clips: Vec<String> = p
                    .sequences
                    .values()
                    .flat_map(|s| s.tracks().flat_map(|t| t.clips.iter()).filter(|c| media_of(&p, c).contains(&m.id)).map(|c| format!("timeline:{} clip:{}", s.id, c.id)).collect::<Vec<_>>())
                    .collect();
                o["used_by"] = json!(clips)
            }
            Ok(o)
        })
        .collect::<Result<_>>()?;
    Ok(json!({"total": total, "items": out}).into())
}
/// The media extensions that read, decode and develop a file (null: none, the system's own or Pounce's), and of a movie of a sensor who develops it.
fn made_by(m: &MediaItem) -> Value {
    let reader = m.info.meta.get("reader").and_then(|r| r.strip_suffix(" (a media extension)"));
    let v = m.info.video.first();
    let decoder = v.and_then(|v| pn_media::decoder_extension(&v.codec, &v.fourcc));
    let mut o = json!({"reader": reader, "decoder": decoder});
    if super::decode::get(m, "raw_processor").is_some() {
        let (by, extension) = pn_media::processor_of_codec(&v.map_or(String::new(), |v| v.fourcc.clone()));
        o["processor"] = json!(if by == "extension" { Some(extension) } else { None });
        o["developed_by"] = json!(if m.decode.raw.processor == pn_model::decode::RawProcessor::System { "system" } else { "pounce" });
        match by {
            "none" => o["note"] = json!(format!("no RAW processor of macOS for it: {}", pn_media::PROCESSOR_FROM)),
            "off" => o["note"] = json!("the RAW processor of a media extension for it is switched off (System Settings, General, Login Items & Extensions)"),
            // (what it can be set to, as the processor says)
            _ => o["processor_settings"] = json!(pn_media::processing(std::path::Path::new(&m.path)).map(|p| p.parameters).unwrap_or_default()),
        }
    }
    o
}
/// The layers of a picture file, by the number that `part` takes.
fn layers(m: &MediaItem) -> Result<Value> {
    if !m.info.has_video() || m.offline || !m.lies_there() {
        return Ok(json!([]));
    }
    let all = pn_media::layers(std::path::Path::new(&m.path))?;
    Ok(all
        .into_iter()
        .enumerate()
        .map(|(i, l)| {
            let mut o = json!({"part": i + 1, "name": l.name});
            if !l.channels.is_empty() {
                o["channels"] = json!(l.channels);
                o["compression"] = json!(l.compression);
                if l.deep {
                    o["deep"] = json!(true)
                }
            } else {
                (o["visible"], o["opacity"], o["blend"]) = (json!(l.visible), json!(l.opacity), json!(l.blend.trim()));
                if !l.groups.is_empty() {
                    o["groups"] = json!(l.groups)
                }
            }
            o
        })
        .collect())
}
/// Media, bins and timelines: what a bin can hold. The address of something else is a mistake.
fn pool_ids(a: &Args) -> Result<Vec<Id>> {
    let one = |v: &Value| {
        let other = v.as_str().and_then(|s| s.split_once(':')).is_some_and(|(p, _)| !["media", "bin", "timeline"].contains(&p.trim()));
        id_of(v).filter(|_| !other).with_context(|| format!("'ids': {v} is not in the media pool; use media:7, bin:3 or timeline:1"))
    };
    a.list("ids").iter().map(one).collect()
}
fn set(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "bin_auto" {
        return super::story::bins::auto(app, a);
    }
    let ids: Vec<Id> = if matches!(a.op(), "trash" | "restore" | "duplicate" | "order" | "bin_move" | "bin_remove") { pool_ids(a)? } else { a.ids("ids", "media")? };
    let need = || {
        ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
        Ok(())
    };
    let op = a.op();
    let label = match op {
        "trash" => "Move to the Trash",
        "remove" => "Remove media",
        "restore" => "Restore media",
        "bin_create" => "New bin",
        "bin_move" => "Move to bin",
        "transform" => "Transform",
        "duplicate" => "Duplicate media",
        "order" => "Order media",
        "trash_empty" => "Empty Trash",
        _ => "Edit media",
    };
    let pulls = if op == "set" { decode::pulldowns(&app.project(), a, &ids)? } else { Default::default() };
    let (r, info) = app.mutate(a, label, |p| {
        match op {
            "set" => {
                need()?;
                let mut v = a.get("values").and_then(|v| v.as_object()).context("values is required")?.clone();
                // fields of one's own, as their kinds have them
                let mut theirs = v.remove("custom").unwrap_or(json!({}));
                let named: Vec<String> = v.keys().filter(|k| k.strip_prefix("field:").is_some_and(|f| pn_model::drawn::field(p, f).is_some())).cloned().collect();
                for k in named {
                    theirs[&k[6..]] = v.remove(&k).unwrap_or_default()
                }
                if let Some(meta) = v.get_mut("meta").and_then(|m| m.as_object_mut()) {
                    let named: Vec<String> = meta.keys().filter(|k| k.strip_prefix("field:").is_some_and(|f| pn_model::drawn::field(p, f).is_some())).cloned().collect();
                    for k in named {
                        theirs[&k[6..]] = meta.remove(&k).unwrap_or_default()
                    }
                }
                let own = custom(p, Some(theirs))?;
                let mattes = v.remove("mattes").map(|x| attached(p, &ids, &x)).transpose()?;
                let mut turned = vec![];
                for id in &ids {
                    if let Some(x) = &mattes {
                        p.media_mut(*id)?.mattes = x.clone();
                        let own = p.media.get(id).cloned().context("media")?;
                        for a in x {
                            let Some(m) = p.media.get(&a.media) else { continue };
                            let (by, t) = own.matte_by(a, m);
                            let why = if m.clock().is_none() { "has no timecode" } else { "has a timecode, and the recording has none" };
                            if by == pn_model::mattes::By::First && (own.clock().is_some() || m.clock().is_some()) {
                                crate::value::warn(format!("'{}' {why}: it lies beside '{}' from the first picture of both; offset moves it", m.name, own.name))
                            } else if by == pn_model::mattes::By::Timecode && t != Time::ZERO {
                                crate::value::warn(format!("'{}' lies beside '{}' by both timecodes, {} frames later in it", m.name, own.name, x_frames(m, t)))
                            }
                        }
                    }
                    let m = p.media_mut(*id)?;
                    for (k, x) in &own {
                        if x.is_empty() { drop(m.fields.remove(k)) } else { drop(m.fields.insert(k.clone(), x.clone())) }
                    }
                    let v = match pulls.get(id) {
                        Some(x) => decode::with_pulldown(&v, x),
                        None => v.clone(),
                    };
                    let was = m.color_space().to_string();
                    let before = m.clone();
                    for (k, x) in &v {
                        crate::applies::check_media(m, k)?;
                        set_one(m, k, x)?
                    }
                    if m.decode.turn != before.decode.turn {
                        turned.push(std::sync::Arc::new(before))
                    }
                    if v.contains_key("color_space") {
                        closed::settle(p, &[(*id, was)], None);
                    }
                }
                super::photo::turned::went(p, &turned)?;
            }
            "mark" => {
                need()?;
                for id in &ids {
                    let m = p.media_mut(*id)?;
                    let r = m.info.video.first().map(|v| v.rate).unwrap_or_default();
                    if let Some(s) = a.str("in") {
                        m.mark_in = if s.is_empty() { None } else { a.dur("in", r)? }
                    }
                    if let Some(s) = a.str("out") {
                        m.mark_out = if s.is_empty() { None } else { a.dur("out", r)? }
                    }
                    if let Some(s) = a.str("sound_in") {
                        m.sound_in = if s.is_empty() { None } else { a.dur("sound_in", r)? }
                    }
                    if let Some(s) = a.str("sound_out") {
                        m.sound_out = if s.is_empty() { None } else { a.dur("sound_out", r)? }
                    }
                    if let (Some(i), Some(o)) = (m.sound_in, m.sound_out) {
                        ensure!(o > i, "sound_out must be after sound_in")
                    }
                    // one frame of grace: the out mark stands behind the last frame
                    let end = m.info.duration + r.frame_dur();
                    for (what, t) in [("in", m.mark_in), ("out", m.mark_out), ("in", m.sound_in), ("out", m.sound_out)] {
                        ensure!(
                            t.is_none_or(|t| t.0 >= 0 && (m.info.duration.0 <= 0 || t <= end && (what == "out" || t < m.info.duration))),
                            "the {what} mark lies outside of '{}' ({:.3} s): {:.3} s",
                            m.name,
                            m.info.duration.secs(),
                            t.unwrap_or_default().secs()
                        )
                    }
                    if let (Some(i), Some(o)) = (m.mark_in, m.mark_out) {
                        ensure!(o > i, "out must be after in: in {:.3} s, out {:.3} s", i.secs(), o.secs())
                    }
                }
            }
            "transform" => {
                need()?;
                for id in &ids {
                    let m = p.media_mut(*id)?;
                    crate::applies::check_media(m, "mode")?;
                    let base = if a.str("mode") == Some("inherit") { ColorPipeline::default() } else { m.pipeline.clone() };
                    m.pipeline = color::pipeline_from(a, base)?;
                }
            }
            "trash" => {
                need()?;
                let bin = match p.bins.iter().find(|b| b.trash) {
                    Some(b) => b.id,
                    None => {
                        let id = p.new_id();
                        p.bins.push(Bin { id, name: "Trash".into(), trash: true, ..Default::default() });
                        id
                    }
                };
                let to = Place::new(p, bin);
                for id in &ids {
                    ensure!(*id != bin, "the Trash cannot be removed; trash_empty empties it");
                    put(p, *id, &to)?
                }
                // what is being edited is not in the Trash
                let gone = p.trashed_bins();
                if p.active().is_some_and(|s| gone.contains(&s.bin)) {
                    p.active_sequence = p.sequences.values().find(|s| !gone.contains(&s.bin)).map_or(0, |s| s.id)
                }
            }
            "restore" => {
                need()?;
                let b = a.get("bin").map(|v| place_of(p, v)).transpose()?.unwrap_or(0);
                ensure!(!p.trashed_bins().contains(&b), "that bin is in the Trash");
                let to = Place::new(p, b);
                // one that is not in the Trash would be taken out of its bin
                let gone = p.trashed_bins();
                let lies = |id: &Id| p.bins.iter().find(|x| x.id == *id).map(|x| x.parent).or(p.seq(*id).map(|s| s.bin)).or(p.media.get(id).map(|m| m.bin));
                if let Some(id) = ids.iter().find(|i| pn_model::actor() != "person" && lies(i).is_some_and(|b| !gone.contains(&b))) {
                    let what = if p.bins.iter().any(|b| b.id == *id) { "bin" } else if p.sequences.contains_key(id) { "timeline" } else { "media" };
                    bail!("{what}:{id} is not in the Trash: restore takes out of it (bin_move moves to another bin); nothing was changed")
                }
                for id in &ids {
                    put(p, *id, &to)?
                }
                if p.active_sequence == 0 {
                    p.active_sequence = ids.iter().copied().find(|i| p.sequences.contains_key(i)).unwrap_or(0)
                }
            }
            "trash_empty" => return empty_trash(p),
            "order" => {
                need()?;
                if p.bins.iter().any(|b| b.id == ids[0]) { order_bins(p, &ids, a)? } else { order(p, &ids, a)? }
            }
            "remove" => {
                need()?;
                let clips = |s: &Sequence| s.tracks().flat_map(|t| t.clips.iter()).filter(|c| ids.contains(&c.media)).map(|c| c.id).collect::<Vec<Id>>();
                // (of timelines that are not read, only those whose text names one of them are read for it)
                let mut used: Vec<String> = p.sequences.having_ids(ids.clone()).flat_map(|s| clips(s).into_iter().map(|c| format!("clip:{c} in {}", s.name)).collect::<Vec<_>>()).collect();
                // whoever loads it shows nothing then; the composition itself stays
                let loads = p.comps.values().filter(|g| g.sources().0.iter().any(|m| ids.contains(m)));
                used.extend(loads.map(|g| format!("comp:{} {}", g.id, g.name)));
                // a transition that shows it goes on without it
                let drives = |c: &Clip| pn_model::transition::pictures(c).any(|i| ids.contains(&i));
                used.extend(p.sequences.having_ids(ids.clone()).flat_map(|s| s.tracks().flat_map(|t| t.clips.iter()).filter(|c| drives(c)).map(|c| format!("a transition or a matte of clip:{} in {}", c.id, s.name)).collect::<Vec<_>>()));
                // the recording of a right eye is the pair's (`immersive op=pair`): with force the pair is parted, the left one shows itself in both eyes
                let pairs: Vec<Id> = p.media.values().filter(|m| !ids.contains(&m.id) && m.decode.right_eye.is_some_and(|r| ids.contains(&r.media))).map(|m| m.id).collect();
                used.extend(pairs.iter().map(|l| format!("the pair of media:{l} {} as its right eye", p.media[l].name)));
                if a.bool("force") != Some(true) {
                    ensure!(used.is_empty(), "still used by {}; pass force=true to delete those clips, empty those loaders and part those pairs too, or use op=trash", used.iter().take(8).cloned().collect::<Vec<_>>().join(", "))
                }
                for l in &pairs {
                    let m = p.media_mut(*l)?;
                    m.decode.right_eye = None;
                    crate::value::warn(format!("the pair of media:{l} {} is parted: it shows itself in both eyes", m.name));
                }
                pn_model::merge::unload_media(p, &ids);
                let sids: Vec<Id> = p.sequences.having_ids(ids.clone()).map(|s| s.id).collect();
                for s in sids {
                    let cl = p.seq(s).map(|s| clips(s)).unwrap_or_default();
                    if !cl.is_empty() {
                        pn_model::edit::remove_clips(p, s, &cl, false, false)?
                    }
                }
                let sids: Vec<Id> = p.sequences.having_ids(ids.clone()).filter(|s| s.tracks().any(|t| t.clips.iter().any(|c| drives(c)))).map(|s| s.id).collect();
                for s in sids {
                    for t in p.seq_mut(s)?.tracks_mut().filter(|t| t.clips.iter().any(|c| drives(c))) {
                        for c in std::sync::Arc::make_mut(t).clips.iter_mut().filter(|c| drives(c)) {
                            pn_model::transition::map_pictures(std::sync::Arc::make_mut(c), &mut |i| (!ids.contains(&i)).then_some(i));
                        }
                    }
                }
                for id in &ids {
                    ensure!(p.media.remove(id).is_some(), "no media:{id}")
                }
            }
            "duplicate" => {
                need()?;
                let to = a.get("bin").map(|v| place_of(p, v)).transpose()?;
                let mut made = Made::default();
                if let Some(to) = to.map(|b| Place::new(p, b)) {
                    ids.iter().try_for_each(|id| to.takes(*id))?
                }
                // what is copied is what is there now: nothing that this writes is copied again
                let held = Held::of(p);
                for id in &ids {
                    duplicate(p, &held, *id, to, &mut made)?
                }
                return Ok(json!({"media": made.media.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "bins": made.bins, "timelines": made.timelines}));
            }
            "bin_create" => {
                let parent = a.get("parent").map(|v| place_of(p, v)).transpose()?.unwrap_or(0);
                let query = search_of(a)?.unwrap_or_default();
                finds_nothing(p, &query);
                ensure!(!crate::args::blank(a.need("name")?), "a bin needs a name");
                let id = p.new_id();
                p.bins.push(Bin { id, name: a.need("name")?.into(), parent, query, ..Default::default() });
                crate::reasons::namesakes("bin", id, p.bins.iter().filter(|b| b.parent == parent && !b.trash).map(|b| (b.id, &*b.name)));
                return Ok(json!({"bin": id}));
            }
            "bin_set" | "bin_rename" => {
                let id = bin_of(p, a.get("bin").context("'bin' is required")?)?;
                let parent = a.get("parent").map(|v| place_of(p, v)).transpose()?;
                if let Some(to) = parent {
                    Place::new(p, to).takes(id)?
                }
                let label = a.get("color").map(|c| serde_json::from_value(c.clone()).with_context(|| format!("unknown label {c}"))).transpose()?;
                let query = search_of(a)?;
                finds_nothing(p, query.as_deref().unwrap_or(""));
                let full = query.as_ref().is_some_and(|q| !q.is_empty()) && holds(p, id);
                let b = p.bins.iter_mut().find(|b| b.id == id).context("no such bin")?;
                ensure!(!b.trash || parent.is_none(), "the Trash stays where it is");
                if let Some(n) = a.str("name") {
                    ensure!(!n.trim().is_empty(), "a bin needs a name");
                    b.name = n.trim().into()
                }
                if let Some(to) = parent {
                    b.parent = to
                }
                if let Some(l) = label {
                    b.label = l
                }
                if let Some(q) = query {
                    ensure!(!b.trash, "the Trash shows what was put into it, no search");
                    ensure!(!full, "the bin holds something; a smart bin shows a search and holds nothing: make a new one, or move what is in it");
                    b.query = q
                }
                if let Some(on) = a.bool("enabled") {
                    ensure!(!b.trash, "the Trash is always left out of searches");
                    b.off = !on
                }
                let at = b.parent;
                if a.get("name").is_some() || parent.is_some() {
                    crate::reasons::namesakes("bin", id, p.bins.iter().filter(|b| b.parent == at && !b.trash).map(|b| (b.id, &*b.name)));
                }
            }
            "bin_remove" => {
                let mut gone: Vec<Id> = a.get("bin").into_iter().chain(&a.list("ids")).map(|v| bin_of(p, v)).collect::<Result<_>>()?;
                ensure!(!gone.is_empty(), "'bin' is required");
                gone.sort_unstable();
                gone.dedup();
                for id in gone {
                    let b = p.bins.iter().find(|b| b.id == id).context("no such bin")?;
                    ensure!(!b.trash, "the Trash cannot be removed; trash_empty empties it");
                    let parent = b.parent;
                    p.bins.retain(|b| b.id != id);
                    for b in p.bins.iter_mut().filter(|b| b.parent == id) {
                        b.parent = parent
                    }
                    let ms: Vec<Id> = p.media.values().filter(|m| m.bin == id).map(|m| m.id).collect();
                    for m in ms {
                        p.media_mut(m)?.bin = parent
                    }
                    let ss: Vec<Id> = p.sequences.values().filter(|s| s.bin == id).map(|s| s.id).collect();
                    for s in ss {
                        p.seq_mut(s)?.bin = parent
                    }
                    for c in p.comps.values_mut().filter(|c| c.bin == id) {
                        Arc::make_mut(c).bin = parent
                    }
                }
            }
            _ => {
                need()?;
                let b = a.get("bin").map(|v| place_of(p, v)).transpose()?.unwrap_or(0);
                let to = Place::new(p, b);
                for id in &ids {
                    ensure!(!p.bins.iter().any(|x| x.id == *id && x.trash), "the Trash stays where it is");
                    put(p, *id, &to)?
                }
            }
        }
        Ok(Value::Null)
    })?;
    Ok(with(info, r).into())
}
/// A bin with all that it lies in: what may go into it, moved or copied, is none of them.
struct Place {
    bin: Id,
    above: HashSet<Id>,
}
impl Place {
    fn new(p: &Project, bin: Id) -> Place {
        let parent: HashMap<Id, Id> = p.bins.iter().map(|b| (b.id, b.parent)).collect();
        let (mut above, mut up) = (HashSet::new(), bin);
        while up != 0 && above.insert(up) {
            up = parent.get(&up).copied().unwrap_or(0)
        }
        Place { bin, above }
    }
    fn takes(&self, id: Id) -> Result<()> {
        ensure!(!self.above.contains(&id), "a bin cannot be inside itself");
        Ok(())
    }
}
/// Media, a timeline or a bin goes into a bin.
fn put(p: &mut Project, id: Id, to: &Place) -> Result<()> {
    let bin = to.bin;
    if p.bins.iter().any(|b| b.id == id) {
        to.takes(id)?;
        if let Some(b) = p.bins.iter_mut().find(|b| b.id == id) {
            b.parent = bin
        }
    } else if p.sequences.contains_key(&id) {
        p.seq_mut(id)?.bin = bin
    } else {
        p.media_mut(id)?.bin = bin
    }
    Ok(())
}
/// Something lies in a bin.
fn holds(p: &Project, bin: Id) -> bool {
    p.bins.iter().any(|b| b.parent == bin) || p.media.values().any(|m| m.bin == bin) || p.sequences.values().any(|s| s.bin == bin) || p.comps.values().any(|c| c.bin == bin)
}
/// Removes what is in the Trash. Media, timelines and compositions that something outside of it still uses stay there.
fn empty_trash(p: &mut Project) -> Result<Value> {
    let bins = p.trashed_bins();
    let mut keep: HashSet<Id> = p.sequences.values().filter(|s| !bins.contains(&s.bin)).map(|s| s.id).collect();
    keep.extend(p.queue.iter().filter_map(|j| pn_engine::job::sequence(p, j)).map(|s| s.id));
    // what these show through clips, takes, compositions and what was rendered in place; and what a composition loads that is kept for itself
    keep.extend(p.comps.values().filter(|g| !bins.contains(&g.bin)).flat_map(|g| g.sources().1));
    keep.extend(pn_engine::carry::needs::reached(p, &keep.iter().copied().collect::<Vec<_>>()));
    let timelines: Vec<Id> = p.sequences.keys().copied().filter(|i| !keep.contains(i)).collect();
    for i in &timelines {
        p.sequences.remove(i);
    }
    // what is open is not one that is gone
    if timelines.contains(&p.active_sequence) {
        p.active_sequence = p.sequences.values().find(|s| !bins.contains(&s.bin)).or(p.sequences.values().next()).map_or(0, |s| s.id)
    }
    let sounds = p.media.values().flat_map(|m| m.synced.iter().map(|s| s.media).chain(m.mattes.iter().map(|a| a.media)));
    let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| t.clips.iter());
    let loaded = p.comps.values().filter(|g| !bins.contains(&g.bin)).flat_map(|g| g.sources().0);
    let mut used: HashSet<Id> = clips.flat_map(|c| media_of(p, c)).chain(pn_engine::carry::needs::uses(p, &[]).into_keys()).chain(sounds).chain(loaded).collect();
    // the recording of a right eye, while the recording of its left eye stays (`immersive op=pair`)
    let eyes: Vec<Id> = p.media.values().filter(|m| !bins.contains(&m.bin) || used.contains(&m.id)).filter_map(|m| m.decode.right_eye.map(|r| r.media)).collect();
    used.extend(eyes);
    let (in_use, gone): (Vec<Id>, Vec<Id>) = p.media.values().filter(|m| bins.contains(&m.bin)).map(|m| m.id).partition(|i| used.contains(i));
    for i in &gone {
        p.media.remove(i);
    }
    // compositions, unless something that stays is made with them
    let left: Vec<Id> = p.sequences.keys().copied().collect();
    let mut made = pn_engine::carry::needs::comps(p, &left);
    let originals = p.media.values().filter_map(|m| m.original.as_ref());
    made.extend(originals.flat_map(|c| pn_engine::carry::needs::comps_of(p, c)).collect::<Vec<_>>());
    let comps: Vec<Id> = p.comps.values().filter(|c| bins.contains(&c.bin) && !made.contains(&c.id)).map(|c| c.id).collect();
    for i in &comps {
        p.comps.remove(i);
    }
    // bins from the inside out, while nothing is left in them
    let n = p.bins.len();
    loop {
        let full: HashSet<Id> = p.media.values().map(|m| m.bin).chain(p.sequences.values().map(|s| s.bin)).chain(p.comps.values().map(|c| c.bin)).chain(p.bins.iter().map(|b| b.parent)).collect();
        let before = p.bins.len();
        p.bins.retain(|b| b.trash || !bins.contains(&b.id) || full.contains(&b.id));
        if p.bins.len() == before {
            break;
        }
    }
    Ok(json!({"removed": {"media": gone.len(), "timelines": timelines.len(), "compositions": comps.len(), "bins": n - p.bins.len()}, "in_use": in_use.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "timelines_in_use": timelines_in_use(p, &bins)}))
}
/// Timelines that stay in the Trash, and what needs them: jobs of the queue, clips of timelines that stay.
fn timelines_in_use(p: &Project, bins: &HashSet<Id>) -> Vec<Value> {
    p.sequences
        .values()
        .filter(|s| bins.contains(&s.bin))
        .map(|s| {
            let jobs = p.queue.iter().filter(|j| pn_engine::job::sequence(p, j).is_some_and(|q| q.id == s.id)).map(|j| format!("job:{}", j.id));
            let shown = p.sequences.values().filter(|q| q.id != s.id && q.tracks().flat_map(|t| &t.clips).any(|c| c.is_nested() && c.sequence == s.id)).map(|q| format!("'{}' (timeline:{})", q.name, q.id));
            json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "by": jobs.chain(shown).take(8).collect::<Vec<_>>()})
        })
        .collect()
}
/// Moves media to another place in the manual order of their bin.
fn order(p: &mut Project, ids: &[Id], a: &Args) -> Result<()> {
    crate::there::media(p, ids)?;
    let bin = p.media.get(&ids[0]).with_context(|| format!("no media:{}", ids[0]))?.bin;
    for i in ids {
        ensure!(p.media.get(i).is_some_and(|m| m.bin == bin), "items of one bin are ordered at a time");
    }
    let mut list: Vec<(f64, Id)> = p.media.values().filter(|m| m.bin == bin).map(|m| (m.place(), m.id)).collect();
    list.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    let moved: HashSet<Id> = ids.iter().copied().collect();
    let rest: Vec<(f64, Id)> = list.iter().copied().filter(|x| !moved.contains(&x.1)).collect();
    let at = match (a.i64("by"), a.get("before").and_then(id_of), a.get("after").and_then(id_of)) {
        (Some(by), None, None) => {
            // the first moved item, counted among those that stay
            let first = list.iter().position(|x| moved.contains(&x.1)).unwrap_or(0);
            let last = list.iter().rposition(|x| moved.contains(&x.1)).unwrap_or(0);
            let from = if by < 0 { first } else { last + 1 - moved.len().min(last + 1) };
            crate::value::place("by", from as i64 + by, rest.len())
        }
        (None, Some(b), None) => rest.iter().position(|x| x.1 == b).with_context(|| format!("media:{b} is not another item of this bin"))?,
        (None, None, Some(b)) => rest.iter().position(|x| x.1 == b).with_context(|| format!("media:{b} is not another item of this bin"))? + 1,
        _ => bail!("give one of by, before, after"),
    };
    // between its neighbours; only what moves changes
    let lo = if at == 0 { None } else { Some(rest[at - 1].0) };
    let hi = rest.get(at).map(|x| x.0);
    let (lo, hi) = match (lo, hi) {
        (Some(l), Some(h)) => (l, h),
        (None, Some(h)) => (h - 1.0 - moved.len() as f64, h),
        (Some(l), None) => (l, l + 1.0 + moved.len() as f64),
        (None, None) => (0.0, 1.0 + moved.len() as f64),
    };
    let step = (hi - lo) / (moved.len() as f64 + 1.0);
    let mut order: Vec<Id> = list.iter().map(|x| x.1).filter(|i| moved.contains(i)).collect();
    if step < 1e-7 {
        // no room left between the neighbours: everything gets a place of its own
        let mut all: Vec<Id> = rest.iter().map(|x| x.1).collect();
        all.splice(at..at, order.drain(..));
        for (i, id) in all.into_iter().enumerate() {
            p.media_mut(id)?.order = (i + 1) as f64
        }
        return Ok(());
    }
    for (i, id) in order.into_iter().enumerate() {
        let x = lo + step * (i + 1) as f64;
        // zero would mean "never moved"
        p.media_mut(id)?.order = if x == 0.0 { step * 0.5 } else { x }
    }
    Ok(())
}
/// "Take 1" → "Take 1 2", counting on while that name is taken.
/// What a duplicate made, at its top.
#[derive(Default)]
struct Made {
    media: Vec<Id>,
    bins: Vec<Id>,
    timelines: Vec<Id>,
}
/// What is in the bins of a project.
#[derive(Default)]
struct Held {
    bins: HashMap<Id, Vec<Id>>,
    media: HashMap<Id, Vec<Id>>,
    timelines: HashMap<Id, Vec<Id>>,
}
impl Held {
    fn of(p: &Project) -> Held {
        let mut h = Held::default();
        p.bins.iter().for_each(|b| h.bins.entry(b.parent).or_default().push(b.id));
        p.media.values().for_each(|m| h.media.entry(m.bin).or_default().push(m.id));
        p.sequences.glances().for_each(|s| h.timelines.entry(s.bin).or_default().push(s.id));
        h
    }
}
/// A second media item of the same file, a second timeline, or a second bin with second ones of all it `held` before the first copy was made. `to`:
/// the bin it goes into. It ends however deep bins lie inside each other.
fn duplicate(p: &mut Project, held: &Held, id: Id, to: Option<Id>, made: &mut Made) -> Result<()> {
    let mut todo = vec![(id, to, true)];
    while let Some((id, to, top)) = todo.pop() {
        if let Some(b) = p.bins.iter().find(|b| b.id == id).cloned() {
            ensure!(!b.trash, "there is one Trash");
            let parent = to.unwrap_or(b.parent);
            let taken = |n: &str| p.bins.iter().any(|x| x.parent == parent && sys::same_name(&x.name, n) && x.query.is_empty() == b.query.is_empty());
            let name = if taken(&b.name) { (2..).map(|k| format!("{} {k}", b.name)).find(|n| !taken(n)).unwrap_or_default() } else { b.name.clone() };
            let new = p.new_id();
            p.bins.push(Bin { id: new, parent, name, order: 0, ..b });
            let inside = [&held.bins, &held.media, &held.timelines].into_iter().filter_map(|h| h.get(&id)).flatten();
            let n = todo.len();
            todo.extend(inside.map(|x| (*x, Some(new), false)));
            // in their order
            todo[n..].reverse();
            if top {
                made.bins.push(new)
            }
            continue;
        }
        if let Some(q) = p.seq(id).cloned() {
            let name = timeline_copy_name(p, &q.name);
            let new = pn_model::edit::duplicate_sequence(p, id, &name)?;
            p.seq_mut(new)?.bin = to.unwrap_or(q.bin);
            if top {
                made.timelines.push(new)
            }
            continue;
        }
        let mut m = (**p.media.get(&id).with_context(|| format!("there is nothing with the id {id}"))?).clone();
        m.id = 0;
        m.order = 0.0;
        if top {
            m.name = copy_name(p, &m.name)
        }
        if let Some(b) = to {
            m.bin = b
        }
        let new = p.add_media(m);
        if top {
            made.media.push(new)
        }
    }
    Ok(())
}
/// What a copy of a timeline is called: "Film 2".
pub(super) fn timeline_copy_name(p: &Project, name: &str) -> String {
    // (names at a glance: no timeline is read for them)
    let names: Vec<String> = p.sequences.glances().map(|g| g.name).collect();
    let taken = |n: &str| names.iter().any(|s| sys::same_name(s, n));
    (2..).map(|k| format!("{name} {k}")).find(|n| !taken(n)).unwrap_or_default()
}
/// Bins among their neighbours.
fn order_bins(p: &mut Project, ids: &[Id], a: &Args) -> Result<()> {
    let b = p.bins.iter().find(|b| b.id == ids[0]).context("no such bin")?;
    ensure!(!b.trash, "the Trash stays at the end");
    let (parent, smart) = (b.parent, !b.query.is_empty());
    let mut list: Vec<Id> = pn_engine::files::bins_in(p, parent, smart).iter().map(|b| b.id).collect();
    ensure!(ids.iter().all(|i| list.contains(i)), "bins that are beside each other are ordered at a time");
    let first = list.iter().position(|i| ids.contains(i)).unwrap_or(0);
    let moved: Vec<Id> = list.iter().copied().filter(|i| ids.contains(i)).collect();
    list.retain(|i| !ids.contains(i));
    let beside = |k: &str| a.get(k).and_then(id_of).map(|x| list.iter().position(|i| *i == x).with_context(|| format!("bin:{x} is not beside it"))).transpose();
    let at = match (a.i64("by"), beside("before")?, beside("after")?) {
        (Some(by), None, None) => (first as i64).saturating_add(by).clamp(0, list.len() as i64) as usize,
        (None, Some(b), None) => b,
        (None, None, Some(x)) => x + 1,
        _ => bail!("give one of by, before, after"),
    };
    list.splice(at..at, moved);
    for (k, i) in list.iter().enumerate() {
        if let Some(b) = p.bins.iter_mut().find(|b| b.id == *i) {
            b.order = k as u32 + 1
        }
    }
    Ok(())
}
fn copy_name(p: &Project, name: &str) -> String {
    let base = match name.rsplit_once(' ') {
        Some((b, n)) if n.parse::<u32>().is_ok_and(|n| n > 1) && p.media.values().any(|m| sys::same_name(&m.name, b)) => b,
        _ => name,
    };
    (2..).map(|n| format!("{base} {n}")).find(|n| !p.media.values().any(|m| sys::same_name(&m.name, n))).unwrap_or_default()
}
/// Values of fields of one's own; a name that has no kind is none of them.
fn custom(p: &Project, v: Option<Value>) -> Result<Vec<(String, String)>> {
    let Some(v) = v else { return Ok(vec![]) };
    let o = v.as_object().context("custom must be an object: {\"shoot_day\": \"2\"}")?;
    o.iter()
        .map(|(k, x)| {
            let f = pn_model::drawn::field(p, k).with_context(|| format!("there is no field '{k}' of one's own; there are {}. media_table(op=define) makes one", if p.media_fields.is_empty() { "none".into() } else { p.media_fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ") }))?;
            let text = match x {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                Value::Bool(b) => if *b { "yes".into() } else { String::new() },
                Value::Number(n) => n.to_string(),
                x => bail!("'{k}' is a {}, not {x}", f.kind.id()),
            };
            Ok((f.name.clone(), f.read(&text)?))
        })
        .collect()
}
/// Media that are mattes of others: `["media:7", {"media": "media:8", "channel": "alpha", "offset": 12}]`.
/// A time of a recording in its frames.
fn x_frames(m: &MediaItem, t: Time) -> i64 {
    m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0).map_or(0, |r| r.to_frame_round(t))
}
fn attached(p: &Project, to: &[Id], x: &Value) -> Result<Vec<pn_model::mattes::Attached>> {
    let one = |x: &Value| -> Result<pn_model::mattes::Attached> {
        let o = x.as_object();
        if let Some(k) = o.and_then(|o| o.keys().find(|k| !["media", "channel", "offset"].contains(&k.as_str()))) {
            bail!("mattes has no '{k}': media, channel, offset")
        }
        let said = o.map_or(x, |o| o.get("media").unwrap_or(&Value::Null));
        let id = said.as_u64().or(said.as_str().and_then(|s| s.trim().strip_prefix("media:").unwrap_or(s).parse().ok())).with_context(|| format!("mattes: {x} is no media item (media:7)"))?;
        let m = p.media.get(&id).with_context(|| format!("media:{id} is not in this project"))?;
        ensure!(m.info.has_video(), "'{}' (media:{id}) has no picture: it is no matte", m.name);
        ensure!(!to.contains(&id), "'{}' (media:{id}) cannot be a matte of itself", m.name);
        let channel = o.and_then(|o| o.get("channel")).and_then(Value::as_str).unwrap_or("");
        ensure!(channel.is_empty() || pn_model::mattes::CHANNELS.contains(&channel), "channel '{channel}' is none of {}", pn_model::mattes::CHANNELS.join(", "));
        let offset = match o.and_then(|o| o.get("offset")) {
            None | Some(Value::Null) => None,
            Some(n) => Some(n.as_i64().filter(|n| n.abs() < 10_000_000).with_context(|| format!("offset: {n} is no number of frames"))?),
        };
        Ok(pn_model::mattes::Attached { media: id, channel: channel.into(), offset })
    };
    let list: Vec<Value> = match x {
        Value::Null => vec![],
        Value::Array(l) => l.clone(),
        x => vec![x.clone()],
    };
    let out: Vec<pn_model::mattes::Attached> = list.iter().map(one).collect::<Result<_>>()?;
    for (i, m) in out.iter().enumerate() {
        ensure!(!out[..i].iter().any(|o| o.media == m.media && o.channel == m.channel), "media:{} is named twice", m.media)
    }
    ensure!(out.len() <= 16, "a recording has at most 16 mattes, not {}", out.len());
    Ok(out)
}
pub(super) fn set_one(m: &mut MediaItem, k: &str, x: &Value) -> Result<()> {
    let s = || x.as_str().with_context(|| format!("{k} must be a string"));
    match k {
        "name" => {
            ensure!(!s()?.trim().is_empty(), "a media item needs a name");
            m.name = s()?.trim().into()
        }
        "notes" => m.notes = s()?.into(),
        // media-growing: what is added to the file is taken up as it comes
        "growing" => super::objects::set_growing(m, x.as_bool().context("growing is true or false")?),
        "proxy_path" => m.proxy_path = if s()?.is_empty() { String::new() } else { abs_path(s()?).to_string_lossy().into_owned() },
        "label" => m.label = serde_json::from_value(x.clone()).with_context(|| format!("unknown label {x}"))?,
        "rating" => {
            let r = x.as_i64().context("rating must be -1 (rejected) to 5")?;
            let [lo, hi] = limits::RATING;
            ensure!((lo as i64..=hi as i64).contains(&r), "rating must be {lo} (rejected) to {hi}, not {r}");
            m.rating = r as i8
        }
        "keywords" => m.keywords = x.as_array().context("keywords must be a list")?.iter().map(|s| s.as_str().map(Into::into).with_context(|| format!("keywords: expected texts, not {s}"))).collect::<Result<_>>()?,
        "color_space" => {
            let id = s()?;
            m.color_space_override = match id {
                "" | "auto" => String::new(),
                id => crate::reasons::input_space(id)?.id.into(),
            }
        }
        "range" => {
            m.range_override = match s()? {
                "auto" => None,
                "video" | "limited" => Some(false),
                "full" | "data" => Some(true),
                o => bail!("range must be auto|video|full, not {o}"),
            }
        }
        "exposure" => {
            let e = x.as_f64().context("exposure in stops")?;
            m.exposure = super::color::between(e, limits::EXPOSURE, "exposure", "stops")?
        }
        // the same properties as param_set on a media item
        "attributes" | "raw" => {
            for (n, v) in x.as_object().with_context(|| format!("{k} must be an object"))? {
                decode::set_json(m, &decode::long_name(k, n), v)?
            }
        }
        k if decode::is(k) => decode::set_json(m, k, x)?,
        // the number of the channel at every place, as a text or a list; null = as the file has them
        "audio_map" | "channel_order" => {
            let text = match x {
                Value::Null => String::new(),
                Value::String(s) => s.clone(),
                Value::Array(l) => l.iter().map(|n| n.as_u64().map(|n| n.to_string()).or(n.is_null().then(|| "0".into())).with_context(|| format!("{k}: expected numbers of channels, not {n}"))).collect::<Result<Vec<_>>>()?.join(" "),
                x => bail!("{k} is a list of channels ([2, 1]) or a text (\"2 1\"), not {x}"),
            };
            m.channel_order = super::objects::order(&text, super::objects::widest(m), &m.name)?
        }
        // the fields that people write, as they stand together in the inspector
        "meta" => {
            for (n, v) in x.as_object().context("meta must be an object")? {
                match n.as_str() {
                    "comments" => set_one(m, "notes", v)?,
                    "keywords" | "notes" => set_one(m, n, v)?,
                    n if super::objects::TAKE.contains(&n) || n.starts_with("field:") && n.len() > 6 => set_one(m, n, v)?,
                    n => bail!("unknown field '{n}' of meta. Valid: {}, comments, keywords, field:<name of one's own>", super::objects::TAKE.join(", ")),
                }
            }
        }
        k if super::objects::TAKE.contains(&k) => super::objects::set_field(m, k, if x.is_null() { "" } else { s()? }),
        k if k.starts_with("field:") && k.len() > 6 => super::objects::set_field(m, k[6..].trim(), if x.is_null() { "" } else { s()? }),
        _ => bail!("unknown media property '{k}'. Valid: name, notes, label, rating, keywords, {}, field:<name>, color_space, range, exposure, audio_map, proxy_path, growing, {}", super::objects::TAKE.join(", "), decode::ids().join(", ")),
    }
    Ok(())
}
/// Items whose file is not the one that was imported, and what it is.
pub(crate) fn replaced<'a>(all: impl IntoIterator<Item = &'a Arc<MediaItem>>) -> Vec<Value> {
    all.into_iter().filter_map(|m| Some(json!({"id": mid(m.id), "name": m.name, "path": m.path, "why": its(m, &pn_engine::reached::replaced(m)?)}))).collect()
}
/// Says of clips that ask more of a media item than there is.
fn reaches(v: &[(Id, pn_engine::reached::Behind)]) -> Option<String> {
    let (none, short): (Vec<_>, Vec<_>) = v.iter().partition(|b| b.1.end.is_none());
    let list = |v: &[&(Id, pn_engine::reached::Behind)]| {
        let more = if v.len() > 5 { format!(" and {} more", v.len() - 5) } else { String::new() };
        v.iter().take(5).map(|b| b.1.shown()).collect::<Vec<_>>().join(", ") + &more
    };
    let mut t = vec![];
    if let Some(most) = short.iter().map(|b| b.1.by()).max() {
        let (what, by) = if short.len() == 1 { ("1 clip reaches".to_string(), "") } else { (format!("{} clips reach", short.len()), "up to ") };
        t.push(format!("{what} behind its end, by {by}{:.2} s: {}; trim, or link a longer file", most.secs(), list(&short)))
    }
    if !none.is_empty() {
        t.push(format!("it has nothing for {} clip{}: {}", none.len(), if none.len() == 1 { "" } else { "s" }, list(&none)))
    }
    (!t.is_empty()).then(|| t.join(". "))
}
fn behind_json(v: &[(Id, pn_engine::reached::Behind)]) -> Value {
    if v.is_empty() {
        return json!({});
    }
    json!({"behind_end": v.iter().map(|(s, b)| behind_one(b, Some(*s))).collect::<Vec<_>>()})
}
pub(crate) fn behind_one(b: &pn_engine::reached::Behind, timeline: Option<Id>) -> Value {
    let s = |t: Time| (t.secs() * 1e4).round() / 1e4;
    let mut o = json!({"clip": cid(b.clip), "name": b.clip_name, "media": mid(b.media), "sound": b.sound, "used_until_s": s(b.until)});
    match b.end {
        Some(e) => {
            o["ends_s"] = json!(s(e));
            o["by_s"] = json!(s(b.by()));
        }
        None => o["has"] = json!(if b.sound { "no sound" } else { "no picture" }),
    }
    if let Some(t) = timeline {
        o["timeline"] = json!(format!("timeline:{t}"))
    }
    o
}
fn relink(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let only: Vec<Id> = a.ids("ids", "media")?;
    crate::there::media(&p, &only)?;
    let missing = || -> Vec<Id> { search::offline(&p).into_iter().filter(|i| only.is_empty() || only.contains(i)).collect() };
    let timecode = a.str("match") == Some("timecode");
    let find = |ids: &[Id]| {
        let mut folders: Vec<PathBuf> =
            if a.get("folders").is_some() { a.strings("folders").iter().map(|f| abs_path(f)).collect() } else { search::likely_folders(&p, ids) };
        // who is held to folders looks nowhere else
        if let Some(f) = pn_model::fence::now() {
            folders.retain(|d| f.may_name(&d.to_string_lossy()))
        }
        search::search(&p, ids, &folders, timecode, c.cancelled, &|n| (c.progress)(0.0, &format!("{n} files")))
    };
    let told = |m: &[(String, String)]| json!(m.iter().map(|f| json!({"path": f.0, "error": f.1})).collect::<Vec<_>>());
    match a.op() {
        "list" => {
            let l: Vec<Value> = missing().iter().filter_map(|i| p.media.get(i)).map(|m| json!({"id": mid(m.id), "name": m.name, "path": m.path})).collect();
            let mut o = json!({"offline": l});
            let r = replaced(p.media.values().filter(|m| only.is_empty() || only.contains(&m.id)));
            if !r.is_empty() {
                o["replaced"] = json!(r);
            }
            Ok(o.into())
        }
        "suggest" => {
            let ids = missing();
            let (v, missed) = find(&ids);
            Ok(json!({"offline": ids.len(), "candidates": v, "not_searched": told(&missed)}).into())
        }
        "along" => {
            use pn_engine::carry::{here, looked};
            let stay: Vec<(Id, PathBuf)> = looked::staying(&p).into_iter().filter(|x| only.is_empty() || only.contains(&x.0)).collect();
            if a.get("paths").is_none() {
                // (what no item of the pool is has none: a watermark, a sound of a room)
                let one = |(id, f): &(Id, PathBuf)| match p.media.get(id) {
                    Some(m) => json!({"id": mid(*id), "name": m.name, "path": f}),
                    None => json!({"path": f}),
                };
                return Ok(json!({"stay": stay.iter().map(one).collect::<Vec<_>>()}).into());
            }
            ensure!(crate::files::by_hand(app) && !DRY.get(), "which files go along with a film of which it does not know them is said by the person at this Mac, in the window (File > Files That Stay Behind)");
            let named: Vec<PathBuf> = a.strings("paths").iter().map(|f| abs_path(f)).collect();
            if let Some(f) = named.iter().find(|f| !stay.iter().any(|x| x.1 == **f)) {
                bail!("{} is not one of the files that stay behind", f.display())
            }
            here::let_along(&named)?;
            Ok(json!({"along": named}).into())
        }
        "set" => {
            let (id, path) = (a.id("id")?, abs_path(a.need("path")?));
            let m = p.media.get(&id).cloned().with_context(|| format!("no media:{id}"))?;
            let e = search::evidence(&m, &path);
            let how = search::read_as(&m, &path);
            let path = search::path_of(&m, how, &path);
            let info = search::linked(&m, &path, how, e)?;
            // the person named the file: it is taken, and what is different is said
            let mut warn = if e == search::Evidence::Content { vec![] } else { search::differences(m.imported(), &info) };
            let mut behind = vec![];
            let (_, o) = app.mutate(a, "Relink", |p| {
                let m = p.media_mut(id)?;
                if m.proxy_of_another() && !m.proxy_path.is_empty() {
                    warn.push("its proxy was made of the other recording and is detached".into());
                    m.proxy_path.clear();
                }
                let by_itself = pn_engine::numbers::own_name(m).is_some_and(|n| n == m.name);
                m.path = path.to_string_lossy().into_owned();
                m.info = info.clone();
                m.replaced = None;
                m.offline = false;
                // (it may be written still: it is known again when it is longer)
                if m.growing {
                    pn_media::mark_growing(std::path::Path::new(&m.path), &mut m.info);
                }
                // a sequence that is called after its pictures
                if let Some(n) = pn_engine::numbers::own_name(m).filter(|_| by_itself) {
                    m.name = n;
                }
                let before = pn_engine::relink::before(m);
                if !before.is_empty() {
                    let l: Vec<&str> = before.iter().map(|x| &x[..]).collect();
                    warn.push(format!("{} {} before its first picture and {} no part of it, so that the others keep their places", few(&l), if l.len() == 1 { "lies" } else { "lie" }, are(l.len())))
                }
                if let Some(o) = pn_engine::reached::parts(m) {
                    let o = pn_engine::reached::Parts { replaced: vec![], ..o };
                    if !o.said().is_empty() {
                        warn.push(format!("of its {} pictures {}: a neighbour stands in there", o.pictures, o.said()))
                    }
                    if !o.shapes.is_empty() {
                        let l: Vec<&str> = o.shapes.iter().map(|x| &x.1[..]).collect();
                        warn.push(format!("of its {} pictures {} {} of another shape: shown whole in the middle of its own", o.pictures, few(&l), are(l.len())))
                    }
                }
                behind = pn_engine::reached::behind_of(p, id);
                Ok(())
            })?;
            warn.extend(reaches(&behind));
            Ok(with(with(o, json!({"evidence": e, "warnings": warn})), behind_json(&behind)).into())
        }
        _ => {
            let ids = missing();
            let loose = a.bool("loose").unwrap_or(false);
            let (found, missed) = find(&ids);
            let mut best: HashMap<Id, search::Candidate> = HashMap::new();
            for x in found.iter().filter(|x| loose || x.sure() || timecode && x.evidence == search::Evidence::Timecode) {
                best.entry(x.id).or_insert_with(|| x.clone());
            }
            ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
            let mut hits: Vec<search::Candidate> = best.into_values().collect();
            hits.sort_by_key(|h| h.id);
            // what takes the place of an item is looked into first: its length, size, colour and sound are part of the link
            let mut linked: Vec<(search::Candidate, MediaInfo, Vec<String>)> = vec![];
            let mut failed = vec![];
            for (i, h) in hits.into_iter().enumerate() {
                ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
                let Some(m) = p.media.get(&h.id) else { continue };
                (c.progress)(i as f64 / ids.len().max(1) as f64, file_name(&h.path));
                // what it is is there: the same pictures, whatever lies beside them
                let at = std::path::Path::new(&h.path);
                let how = if h.evidence == search::Evidence::Content { m.pictures() } else { search::read_as(m, at) };
                match search::linked(m, at, how, h.evidence) {
                    Ok(info) => {
                        let warn = if h.evidence == search::Evidence::Content { vec![] } else { search::differences(&m.info, &info) };
                        linked.push((h, info, warn))
                    }
                    Err(e) => failed.push((h.path.clone(), format!("{e:#}"))),
                }
            }
            let mut left = bound::Left::default();
            let mut behind = vec![];
            let o = if linked.is_empty() {
                json!({"rev": app.engine.doc.revision()})
            } else {
                let r = app.mutate(a, "Relink", |now| {
                    let mut n = 0;
                    for (h, info, _) in &linked {
                        let Some(m) = left.media(now, h.id, p.media.get(&h.id).map_or("", |m| m.name.as_str())) else { continue };
                        m.path = h.path.clone();
                        m.info = info.clone();
                        m.replaced = None;
                        m.offline = false;
                        n += 1;
                    }
                    behind = linked.iter().flat_map(|(h, _, _)| pn_engine::reached::behind_of(now, h.id)).collect();
                    left.some(n)
                });
                let found = || linked.iter().map(|(h, _, _)| format!("{} is {}", mid(h.id), h.path)).collect::<Vec<_>>().join(", ");
                bound::kept(r, || format!("What was found: {}", found()))?.1
            };
            linked.retain(|h| !left.has(h.0.id));
            let still: Vec<String> = ids.iter().filter(|i| !linked.iter().any(|h| h.0.id == **i)).map(|i| mid(*i)).collect();
            // same name, other content: not taken, but worth knowing
            let other: Vec<Value> = found
                .iter()
                .filter(|x| x.evidence == search::Evidence::OtherContent && !linked.iter().any(|h| h.0.id == x.id))
                .take(50)
                .map(|x| json!({"id": mid(x.id), "path": x.path}))
                .collect();
            let l: Vec<Value> = linked
                .iter()
                .map(|(h, _, w)| {
                    let own: Vec<_> = behind.iter().filter(|b| b.1.media == h.id).cloned().collect();
                    let w: Vec<String> = w.iter().cloned().chain(reaches(&own)).collect();
                    json!({"id": mid(h.id), "path": h.path, "evidence": h.evidence, "warnings": w})
                })
                .collect();
            let o = with(o, behind_json(&behind));
            let mut o = with(o, json!({"relinked": l, "offline": still, "same_name_other_content": other, "failed": told(&failed), "not_searched": told(&missed)}));
            left.say(&mut o);
            Ok(o.into())
        }
    }
}
fn browse(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let limit = a.i64("limit").unwrap_or(200) as usize;
    match a.op() {
        "volumes" => {
            let mut o = json!({"volumes": app.engine.files.disks().volumes()});
            // (whoever is held to folders sees the disks that those are on)
            if let (Some(f), Some(l)) = (pn_model::fence::now(), o["volumes"].as_array_mut()) {
                l.retain(|v| v["path"].as_str().is_some_and(|p| f.is_on(p)))
            }
            Ok(o.into())
        }
        "list" => {
            let dir = abs_path(a.need("path")?).to_string_lossy().into_owned();
            if let Some(f) = pn_model::fence::now().filter(|f| !f.may_name(&dir)) {
                return Err(f.refused(a.need("path")?));
            }
            let l = files::list(&dir, a.bool("deep").unwrap_or(false));
            ensure!(l.error.is_empty(), "cannot read {dir}: {}", l.error);
            let t = sys::folded(a.str("text").unwrap_or(""));
            let known: HashMap<&str, Id> = p.media.values().map(|m| (m.path.as_str(), m.id)).collect();
            let v: Vec<&Entry> = l.entries.iter().filter(|e| t.is_empty() || sys::folded(&e.name).contains(&t)).collect();
            let out: Vec<Value> = v
                .iter()
                .take(limit)
                .map(|e| {
                    let mut o = json!({"path": e.path, "kind": e.kind});
                    if e.kind != files::EntryKind::Folder {
                        o["bytes"] = json!(e.size);
                        o["modified"] = json!(sys::local_time(e.modified))
                    }
                    if let Some(id) = known.get(&*e.path) {
                        o["imported"] = json!(mid(*id))
                    }
                    o
                })
                .collect();
            Ok(json!({"folder": dir, "card": l.card, "total": v.len(), "entries": out}).into())
        }
        "info" => {
            let m = pn_engine::import::item(&abs_path(a.need("path")?))?;
            let mut o = basic(&m);
            o["id"] = Value::Null;
            o["path"] = json!(m.path);
            o["meta"] = json!(m.info.meta);
            o["color"] = json!({"detected": m.info.color_space, "reason": m.info.color_reason, "confidence": m.info.color_confidence});
            Ok(o.into())
        }
        "luts" => {
            let l = app.engine.looks.library_now(&p);
            let t = sys::folded(a.str("text").unwrap_or(""));
            let v: Vec<Value> = l
                .files
                .iter()
                .filter(|f| t.is_empty() || sys::folded(&f.path).contains(&t))
                .take(limit)
                .map(|f| json!({"lut": f.path, "name": f.name, "size": f.size_text(), "input": f.input, "vendor": f.vendor, "official": f.official(), "origin": f.origin, "known_as": f.known.map(|k| k.name), "folder": l.roots[f.root].name}))
                .collect();
            Ok(json!({"folders": l.roots, "total": l.files.len(), "luts": v}).into())
        }
        _ => {
            let l = app.engine.looks.library_now(&p);
            let ids: Vec<Id> = a.ids("ids", "media")?;
            crate::there::media(&p, &ids)?;
            let mut keys: Vec<looks::CameraKey> =
                ids.iter().filter_map(|i| p.media.get(i)).filter_map(|m| looks::CameraKey::of(m)).collect();
            if let Some(s) = a.str("space") {
                let d = crate::reasons::input_space(s)?;
                keys.push(looks::CameraKey { model: a.str("camera").unwrap_or("").into(), space: d.id.into() })
            }
            ensure!(!keys.is_empty(), "give ids (media) or space");
            keys.sort();
            keys.dedup();
            let out: Vec<Value> =
                keys.iter().map(|k| json!({"camera": k.model, "space": k.space, "luts": looks::suggest(&l, &k.space, &k.model), "missing_official": looks::hint(&l, &k.space)})).collect();
            Ok(json!({"cameras": out}).into())
        }
    }
}
/// What a preset adds to a copy.
#[derive(Default)]
pub(super) struct How<'a> {
    /// Names of the copies.
    pub rename: &'a str,
    pub card: &'a str,
    /// What is done with what came, in the step that brings it.
    pub then: Option<&'a pn_engine::import::Then<'a>>,
}
pub(super) fn ingest(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    ingest_as(app, c, a, &How::default())
}
pub(super) fn ingest_as(app: &App, c: &Ctx, a: &Args, how: &How) -> Result<Out> {
    // (`media_manage op=clone` only copies)
    let import = a.op() != "clone" && a.bool("import").unwrap_or(true);
    // a folder that is the project of another program is no card: what to export there is said, as where it is imported
    let library = |f: &std::path::Path| pn_engine::import::way_round(f).filter(|_| pn_engine::natives::folder(f));
    if import && let Some((f, why)) = a.strings("paths").iter().map(|f| abs_path(f)).find_map(|f| library(&f).map(|w| (f, w))) {
        app.returns.asked(&f);
        bail!("{why}")
    }
    let to = abs_path(a.need("to")?);
    let bin = a.get("bin").map_or(Ok(0), |v| place_of(&app.project(), v))?;
    let verify = a.str("verify").and_then(Verify::parse).unwrap_or_default();
    // (a word that is no place is not taken for a folder beside wherever this runs)
    if let Some(x) = a.strings("also").iter().find(|x| !x.starts_with(['/', '~'])) {
        bail!("also: '{x}' is no folder; write the whole path, /Volumes/...")
    }
    let places: Vec<PathBuf> = std::iter::once(to).chain(a.strings("also").iter().map(|x| abs_path(x))).collect();
    let mut plans = clones::plans(&a.strings("paths"), &places, a.str("name").unwrap_or(""))?;
    let mut kept = vec![];
    if !how.rename.is_empty() {
        for p in &mut plans {
            kept = pn_engine::ingest_presets::rename(p, how.rename, how.card)?
        }
    }
    let plan = &plans[0];
    let told = |m: &[(String, String)]| json!(m.iter().map(|f| json!({"path": f.0, "error": f.1})).collect::<Vec<_>>());
    let into = plans.iter().map(|p| p.folder.display().to_string()).collect::<Vec<_>>();
    let one_disk = pn_engine::second::on_one_disk(&plans);
    if a.bool("dry_run") == Some(true) || DRY.get() {
        let would = format!("copies {} files ({}) into {}{}", plan.items.len(), copy::size(plan.bytes), into.join(" and "), if import { " and imports what can be used from there" } else { "" });
        let mut o = json!({"dry_run": true, "done": false, "undoable": false, "would": would, "folder": plan.folder, "files": plan.items.len(), "bytes": plan.bytes, "failed": told(&plan.missed)});
        if plans.len() > 1 {
            o["folders"] = json!(into)
        }
        if !one_disk.is_empty() {
            o["one_disk"] = json!(one_disk)
        }
        if !how.rename.is_empty() {
            o["names"] = json!(plan.items.iter().take(50).map(|i| json!({"from": i.from, "to": i.to})).collect::<Vec<_>>());
            o["kept_names"] = told(&kept)
        }
        return Ok(o.into());
    }
    ensure!(
        !plan.items.is_empty(),
        "nothing to copy{}",
        plan.missed.iter().take(3).map(|m| format!("; {}: {}", m.0, m.1)).collect::<String>()
    );
    // where the list goes is asked before anything is copied
    let report = a.str("report").filter(|r| !r.is_empty()).map(|r| crate::files::ended(abs_path(r), crate::files::LISTS));
    if let Some(f) = &report {
        crate::files::allowed(app, f, a.bool("overwrite") == Some(true))?;
        ensure!(pn_interchange::report::Kind::of(&file_ext(&f.to_string_lossy())).is_some_and(|k| k != pn_interchange::report::Kind::Ale), "report: {} is no list; use .csv, .tsv, .json, .html or .pdf", f.display());
    }
    let n = plans.len();
    let done = clones::run(
        &plans,
        verify,
        &|k, p| {
            if p.waiting {
                return (c.progress)(k as f64 / n as f64, "waiting for another copy into the same folder");
            }
            let what = if p.verifying { "verifying" } else { "copying" };
            let place = if n > 1 { format!(" to {} ({} of {n})", plans[k].folder.display(), k + 1) } else { String::new() };
            (c.progress)((k as f64 + p.fraction() as f64) / n as f64, &format!("{what} {} ({} of {}){place}, {}/s, {:.0} s left", p.name, p.file + 1, p.files, copy::size(p.bytes_per_s as u64), p.left_s()))
        },
        c.cancelled,
    );
    let names = |r: &copy::Report| -> Vec<String> { r.copied.iter().chain(&r.existing).map(|f| file_name(f).to_string()).collect() };
    let whole = || -> String {
        let all: Vec<String> = done
            .iter()
            .filter_map(|d| {
                let r = d.report.as_ref().ok()?;
                let v = names(r);
                let few = few(&v.iter().map(String::as_str).collect::<Vec<_>>());
                (!v.is_empty()).then(|| format!("the copies that are whole stay in {} ({few}){}", d.folder.display(), if r.list.is_empty() { String::new() } else { format!(" and are listed in {}", r.list) }))
            })
            .collect();
        if all.is_empty() { "nothing is left of it".to_string() } else { all.join("; ") }
    };
    if (c.cancelled)() || done.iter().any(|d| d.report.as_ref().is_ok_and(|r| r.cancelled)) {
        let first = done.first().and_then(|d| d.report.as_ref().ok()).map_or(0, |r| names(r).len());
        bail!("cancelled after {first} of {} files; {}", plan.items.len(), whole())
    }
    let good = done.iter().find_map(|d| Some((&d.folder, d.report.as_ref().ok()?)));
    let Some((folder, rep)) = good else {
        let why: Vec<String> = done.iter().map(|d| d.report.as_ref().err().cloned().unwrap_or_default()).collect();
        bail!("{}", why.join("; "))
    };
    if let Some(f) = &report {
        let k = pn_interchange::report::Kind::of(&file_ext(&f.to_string_lossy())).context("report")?;
        crate::files::put(app, a, f, &copies(&done, verify, &one_disk).write(k, false, Default::default())?)?;
    }
    let facts = |r: &copy::Report| {
        let o = json!({"copied": r.copied.len(), "already_there": r.existing.len(), "verified": r.verified, "complete": r.failed.is_empty(), "proven": r.proven(), "failed": told(&r.failed), "bytes": r.bytes, "seconds": (r.seconds * 10.0).round() / 10.0, "checksums": r.list});
        if r.note.is_empty() { o } else { with(o, json!({"note": r.note})) }
    };
    let mut o = with(facts(rep), json!({"folder": folder}));
    // (of any place: proven is of all of them)
    if let Some(r) = done.iter().filter_map(|d| d.report.as_ref().ok()).find(|r| !r.note.is_empty()) {
        o["note"] = json!(r.note)
    }
    if n > 1 {
        o["places"] = json!(done.iter().map(|d| match &d.report {
            Ok(r) => with(facts(r), json!({"folder": d.folder})),
            Err(e) => json!({"folder": d.folder, "error": e, "proven": false, "complete": false}),
        }).collect::<Vec<_>>());
        // all of it, everywhere
        (o["proven"], o["complete"]) = (json!(done.iter().all(clones::Place::proven)), json!(done.iter().all(|d| d.report.as_ref().is_ok_and(|r| r.failed.is_empty()))));
    }
    if !one_disk.is_empty() {
        o["one_disk"] = json!(one_disk)
    }
    if let Some(f) = &report {
        o["report"] = json!(f)
    }
    if !kept.is_empty() {
        o["kept_names"] = told(&kept)
    }
    if import {
        // only what was asked for: folders as a whole, single files without their companions
        let media: Vec<String> = rep.copied.iter().chain(&rep.existing).filter(|f| matches!(files::kind_of(f), files::EntryKind::Video | files::EntryKind::Audio | files::EntryKind::Image)).cloned().collect();
        // (a library that lay on the card is copied as it is, and nothing of its insides comes into the pool)
        let of = |f: &String| std::path::Path::new(f).ancestors().skip(1).take_while(|d| d.starts_with(&folder)).find_map(|d| library(d).map(|w| (d.to_path_buf(), w)));
        let (others, media): (Vec<String>, Vec<String>) = media.into_iter().partition(|f| of(f).is_some());
        let others: std::collections::BTreeMap<PathBuf, String> = others.iter().filter_map(of).collect();
        if let Some(l) = o["failed"].as_array_mut() {
            l.extend(others.iter().map(|(f, why)| json!({"path": f, "error": why})))
        }
        if !media.is_empty() {
            let r = pn_engine::import::import_watched(
                &app.engine.doc,
                &media,
                bin,
                &if a.bool("bins").unwrap_or(false) { vec![folder.clone()] } else { vec![] },
                a.label(""),
                &Watch { opened: bound::opened(), cancelled: c.cancelled, then: how.then, ..Watch::none() },
            )
            .map_err(bound::told);
            ensure!(r.is_ok() || !(c.cancelled)(), "cancelled after the copy; nothing was imported, {}", whole());
            // files that could not be copied and files that could not be read are told together
            let mut failed = o["failed"].as_array().cloned().unwrap_or_default();
            let mut r = match r {
                Ok(r) => imported(app, &r),
                // the copies are there, whatever is in them
                Err(e) => json!({"imported": [], "existing": [], "failed": [{"path": folder, "error": format!("{e:#}; the copies are there: media_import(paths=[\"{}\"]) brings them in", folder.display())}]}),
            };
            failed.extend(r["failed"].as_array().cloned().unwrap_or_default());
            r["failed"] = json!(failed);
            o = with(o, r)
        }
    }
    Ok(o.into())
}
/// The list of a copy for people: every file in every place, with its checksum and whether it was read back.
fn copies(done: &[clones::Place], verify: Verify, about: &[String]) -> pn_interchange::report::Table {
    use pn_interchange::report::{Table, col, num};
    let name = done.first().and_then(|d| d.folder.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut t = Table { title: format!("{name} · {}", sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))), ..Default::default() };
    t.columns = vec![num("no", "No", "编号", 4), num("place", "Place", "位置", 5), col("file", "File", "文件", 36), num("bytes", "Bytes", "字节", 12), col("checksum", "Checksum", "校验和", 20), col("state", "State", "状态", 20), col("read_back", "Read back", "已回读", 9)];
    for (k, d) in done.iter().enumerate() {
        match &d.report {
            Err(e) => t.about.push(format!("{}: {} · {e}", k + 1, d.folder.display())),
            Ok(r) => {
                t.about.push(format!("{}: {} · {} files · {} · {} · {}", k + 1, d.folder.display(), r.copied.len() + r.existing.len(), copy::size(r.files.iter().filter(|f| f.why.is_empty()).map(|f| f.size).sum()), if verify == Verify::Off { "not verified" } else { verify.name() }, if r.proven() { "proven" } else { "NOT proven" }));
                if !r.note.is_empty() {
                    t.about.push(format!("{}: {}", k + 1, r.note))
                }
                for f in &r.files {
                    let rel = if f.why.is_empty() { f.to.strip_prefix(&d.folder).unwrap_or(&f.to).to_string_lossy().into_owned() } else { f.from.to_string_lossy().into_owned() };
                    let state = if !f.why.is_empty() { f.why.clone() } else if f.existing { "already there".into() } else { "copied".into() };
                    t.rows.push(vec![(t.rows.len() + 1).to_string(), (k + 1).to_string(), rel, f.size.to_string(), f.sum.clone(), state, if f.proven { "yes" } else { "no" }.into()]);
                }
                for (p, why) in r.failed.iter().filter(|x| !r.files.iter().any(|f| f.from.to_string_lossy() == x.0)) {
                    t.rows.push(vec![(t.rows.len() + 1).to_string(), (k + 1).to_string(), p.clone(), String::new(), String::new(), why.clone(), "no".into()]);
                }
            }
        }
    }
    t.about.extend_from_slice(about);
    t
}
/// `media_manage op=verify`: a checksum list, or the lists of a folder, held against what lies there.
pub(super) fn check_copies(c: &Ctx, a: &Args) -> Result<Value> {
    let path = abs_path(a.need("path")?);
    let lists = if path.is_dir() { clones::lists(&path) } else { vec![path.clone()] };
    ensure!(!lists.is_empty(), "there is no checksum list (.mhl) in {}", path.display());
    let (mut rows, mut ok, mut files, mut bad) = (vec![], true, 0, vec![]);
    for (k, l) in lists.iter().enumerate() {
        let r = clones::check_list(l, &|x, all, name| (c.progress)((k as f64 + x as f64 / all.max(1) as f64) / lists.len() as f64, &format!("verifying {name}")), c.cancelled)?;
        ok &= r.ok();
        files += r.files.len();
        for (name, _, state) in &r.files {
            let words = match state {
                clones::State::Same => "same".to_string(),
                clones::State::Differs(want, got) => format!("differs: {want} in the list, {got} there"),
                clones::State::Missing => "missing".into(),
                clones::State::No(why) => why.clone(),
            };
            if *state != clones::State::Same {
                bad.push(json!({"file": name, "list": l, "state": words}));
            }
        }
        rows.push(json!({"list": l, "files": r.files.len(), "ok": r.ok(), "not_listed": r.more.iter().take(50).collect::<Vec<_>>(), "not_listed_count": r.more.len()}));
    }
    let o = json!({"ok": ok, "files": files, "bad": bad.iter().take(200).collect::<Vec<_>>(), "bad_count": bad.len(), "lists": rows});
    Ok(o)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> std::sync::Arc<App> {
        let mut p = Project::default();
        for (n, cam, space) in [("a.mov", "NIKON Z f", "nlog"), ("b.mov", "NIKON Z f", "nlog"), ("c.mov", "ILCE-7RM5", "slog3-sgamut3cine")] {
            let mut m = MediaItem { name: n.into(), path: format!("/no/{n}"), ..Default::default() };
            m.info.video.push(VideoStream { width: 3840, height: 2160, rate: FrameRate::new(60, 1), frames: 60, ..Default::default() });
            m.info.duration = Time::SECOND;
            m.info.color_space = space.into();
            m.info.meta.insert("camera.model".into(), cam.into());
            p.add_media(m);
        }
        App::new(pn_engine::Engine::with(Document::new(p)))
    }
    fn call(app: &App, tool: &str, v: Value) -> Result<Value> {
        app.call(&Ctx::none(), tool, v).map(|o| o.json)
    }
    #[test]
    fn bins_smart_bins_and_trash() {
        let app = app();
        let bin = call(&app, "media_set", json!({"op": "bin_create", "name": "Day 01"})).unwrap()["bin"].as_u64().unwrap();
        let smart = call(&app, "media_set", json!({"op": "bin_create", "name": "Zf", "query": "cam:zf"})).unwrap()["bin"].as_u64().unwrap();
        let ids: Vec<String> = app.project().media.keys().map(|i| format!("media:{i}")).collect();
        call(&app, "media_set", json!({"op": "bin_move", "ids": [ids[0]], "bin": format!("bin:{bin}")})).unwrap();
        assert!(call(&app, "media_set", json!({"op": "bin_move", "ids": [ids[0]], "bin": format!("bin:{smart}")})).is_err());
        assert_eq!(call(&app, "media_get", json!({"bin": "Day 01"})).unwrap()["total"], 1);
        assert_eq!(call(&app, "media_get", json!({"bin": "Zf"})).unwrap()["total"], 2);
        call(&app, "media_set", json!({"op": "trash", "ids": [ids[1]]})).unwrap();
        assert_eq!(call(&app, "media_get", json!({})).unwrap()["total"], 2);
        assert_eq!(call(&app, "media_get", json!({"bin": "Trash"})).unwrap()["total"], 1);
        call(&app, "media_set", json!({"op": "restore", "ids": [ids[1]]})).unwrap();
        assert_eq!(call(&app, "media_get", json!({"text": "cam:zf"})).unwrap()["total"], 2);
        // a bin cannot end up inside itself
        let inner = call(&app, "media_set", json!({"op": "bin_create", "name": "x", "parent": format!("bin:{bin}")})).unwrap()["bin"].as_u64().unwrap();
        assert!(call(&app, "media_set", json!({"op": "bin_set", "bin": format!("bin:{bin}"), "parent": format!("bin:{inner}")})).is_err());
        call(&app, "media_set", json!({"op": "bin_set", "bin": format!("bin:{bin}"), "name": "Day 1", "color": "teal"})).unwrap();
        assert_eq!(app.project().bins.iter().find(|b| b.id == bin).unwrap().label, LabelColor::Teal);
        call(&app, "media_set", json!({"op": "bin_remove", "bin": format!("bin:{bin}")})).unwrap();
        assert_eq!(app.project().media.values().filter(|m| m.bin == 0).count(), 3);
        // every step is undoable
        while app.engine.doc.undo() {}
        assert!(app.project().bins.is_empty());
    }
    /// Bins are copied with what they hold and ordered among their neighbours; the main bin is 0 in every spelling.
    #[test]
    fn bins_are_copied_and_ordered() {
        let mut p = Project::default();
        let (a, b, c) = (p.new_id(), p.new_id(), p.new_id());
        for (id, name, parent) in [(a, "Day 1", 0), (b, "Day 2", 0), (c, "Sound", a)] {
            p.bins.push(Bin { id, name: name.into(), parent, off: id == c, ..Default::default() });
        }
        let m = p.add_media(MediaItem { name: "x".into(), bin: c, ..Default::default() });
        p.add_sequence(Sequence { name: "Cut".into(), bin: a, ..Default::default() });
        let app = App::new(Engine::with(Document::new(p)));
        let o = call(&app, "media_set", json!({"op": "duplicate", "ids": [format!("bin:{a}")]})).unwrap();
        let new = o["bins"][0].as_u64().unwrap();
        let p = app.project();
        let bin = |n: u64| p.bins.iter().find(|b| b.id == n).cloned().unwrap();
        assert_eq!((bin(new).name.as_str(), bin(new).parent), ("Day 1 2", 0));
        let inner = p.bins.iter().find(|x| x.parent == new).cloned().unwrap();
        assert!(inner.name == "Sound" && inner.off);
        let copy = p.media.values().find(|x| x.bin == inner.id).unwrap();
        assert!(copy.name == "x" && copy.id != m);
        assert!(p.sequences.values().any(|s| s.bin == new) && p.sequences.len() == 2);
        let names = |app: &App| pn_engine::files::bins_in(&app.project(), 0, false).iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&app), ["Day 1", "Day 1 2", "Day 2"]);
        call(&app, "media_set", json!({"op": "order", "ids": [format!("bin:{b}")], "by": -1})).unwrap();
        assert_eq!(names(&app), ["Day 1", "Day 2", "Day 1 2"]);
        call(&app, "media_set", json!({"op": "order", "ids": [format!("bin:{a}")], "after": format!("bin:{new}")})).unwrap();
        assert_eq!(names(&app), ["Day 2", "Day 1 2", "Day 1"]);
        assert!(call(&app, "media_set", json!({"op": "order", "ids": [format!("bin:{a}"), format!("bin:{c}")], "by": 1})).is_err(), "not beside each other");
        for (i, main) in [json!(0), json!("0"), json!("bin:0"), json!("")].into_iter().enumerate() {
            call(&app, "media_set", json!({"op": "bin_move", "ids": [mid(m)], "bin": format!("bin:{a}")})).unwrap();
            call(&app, "media_set", json!({"op": "bin_move", "ids": [mid(m)], "bin": main})).unwrap();
            assert_eq!(app.project().media[&m].bin, 0, "{i}");
        }
        assert!(call(&app, "media_set", json!({"op": "trash", "ids": ["clip:1"]})).is_err());
        assert!(pn_model::validate::validate(&app.project()).is_empty());
    }
    #[test]
    fn trash_takes_bins_and_timelines_with_what_they_hold() {
        let app = app();
        let ids: Vec<Id> = app.project().media.keys().copied().collect();
        let bin = call(&app, "media_set", json!({"op": "bin_create", "name": "Day 01"})).unwrap()["bin"].as_u64().unwrap();
        let inner = call(&app, "media_set", json!({"op": "bin_create", "name": "A", "parent": format!("bin:{bin}")})).unwrap()["bin"].as_u64().unwrap();
        call(&app, "media_set", json!({"op": "bin_move", "ids": [mid(ids[0])], "bin": format!("bin:{inner}")})).unwrap();
        let n = call(&app, "media_get", json!({})).unwrap()["total"].as_u64().unwrap();
        call(&app, "media_set", json!({"op": "trash", "ids": [format!("bin:{bin}")]})).unwrap();
        let p = app.project();
        let t = p.bins.iter().find(|b| b.trash).unwrap().id;
        // the bin is in the Trash as it was, its contents are out of sight
        assert_eq!((p.bins.iter().find(|b| b.id == bin).unwrap().parent, p.media[&ids[0]].bin), (t, inner));
        assert_eq!(call(&app, "media_get", json!({})).unwrap()["total"].as_u64().unwrap(), n - 1);
        assert!(call(&app, "media_set", json!({"op": "trash", "ids": [format!("bin:{t}")]})).is_err());
        call(&app, "media_set", json!({"op": "restore", "ids": [format!("bin:{bin}")]})).unwrap();
        assert_eq!(call(&app, "media_get", json!({})).unwrap()["total"].as_u64().unwrap(), n);
        // a timeline: another one becomes the active one
        let q = call(&app, "timeline", json!({"op": "create", "name": "One"})).unwrap()["timeline"].as_str().unwrap().to_string();
        let r = call(&app, "timeline", json!({"op": "create", "name": "Two"})).unwrap()["timeline"].as_str().unwrap().to_string();
        call(&app, "media_set", json!({"op": "trash", "ids": [r, format!("bin:{bin}")]})).unwrap();
        assert_eq!(format!("timeline:{}", app.project().active_sequence), q);
        let v = call(&app, "media_set", json!({"op": "trash_empty"})).unwrap();
        assert_eq!((v["removed"]["media"].as_u64(), v["removed"]["timelines"].as_u64(), v["removed"]["bins"].as_u64()), (Some(1), Some(1), Some(2)), "{v}");
        let p = app.project();
        assert!(!p.media.contains_key(&ids[0]) && p.bins.len() == 1 && p.bins[0].trash);
        assert!(pn_model::validate::validate(&p).is_empty());
    }
    #[test]
    fn what_is_used_survives_an_emptied_trash() {
        let app = app();
        let m = app.project().media.values().find(|m| m.info.has_video()).unwrap().id;
        call(&app, "timeline", json!({"op": "from_media", "media": [mid(m)], "name": "T"})).unwrap();
        call(&app, "media_set", json!({"op": "trash", "ids": [mid(m)]})).unwrap();
        let v = call(&app, "media_set", json!({"op": "trash_empty"})).unwrap();
        assert_eq!(v["in_use"], json!([mid(m)]));
        assert!(app.project().media.contains_key(&m));
    }
    #[test]
    fn disabled_bins_are_left_out_of_searches() {
        let app = app();
        let ids: Vec<Id> = app.project().media.keys().copied().collect();
        let name = app.project().media[&ids[0]].name.clone();
        let bin = format!("bin:{}", call(&app, "media_set", json!({"op": "bin_create", "name": "Old"})).unwrap()["bin"]);
        call(&app, "media_set", json!({"op": "bin_move", "ids": [mid(ids[0])], "bin": bin})).unwrap();
        let found = |q: &str| call(&app, "media_get", json!({"text": q})).unwrap()["items"].as_array().unwrap().iter().any(|m| m["id"] == mid(ids[0]));
        assert!(found(&name));
        call(&app, "media_set", json!({"op": "bin_set", "bin": bin, "enabled": false})).unwrap();
        assert!(!found(&name));
        // it is still there and in its bin
        assert!(call(&app, "media_get", json!({"bin": bin})).unwrap()["total"].as_u64() == Some(1));
        call(&app, "param_set", json!({"target": bin, "values": {"enabled": true}})).unwrap();
        assert!(found(&name));
    }
    #[test]
    fn manual_order() {
        let app = app();
        let order = || {
            let p = app.project();
            let mut v: Vec<(f64, Id)> = p.media.values().map(|m| (m.place(), m.id)).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v.into_iter().map(|x| x.1).collect::<Vec<_>>()
        };
        let v = order();
        assert!(v.len() >= 2, "{v:?}");
        call(&app, "media_set", json!({"op": "order", "ids": [mid(v[0])], "by": 1})).unwrap();
        assert_eq!((order()[0], order()[1]), (v[1], v[0]));
        call(&app, "media_set", json!({"op": "order", "ids": [mid(v[0])], "before": mid(v[1])})).unwrap();
        assert_eq!(order(), v);
        // again and again between the same neighbours
        for _ in 0..80 {
            call(&app, "media_set", json!({"op": "order", "ids": [mid(v[1])], "before": mid(v[0])})).unwrap();
            call(&app, "media_set", json!({"op": "order", "ids": [mid(v[0])], "before": mid(v[1])})).unwrap();
        }
        assert_eq!(order(), v);
        call(&app, "media_set", json!({"op": "order", "ids": [mid(v[0])], "by": 99})).unwrap();
        assert_eq!(order().last(), Some(&v[0]));
        assert!(call(&app, "media_set", json!({"op": "order", "ids": [mid(v[0])]})).is_err());
    }
    #[test]
    fn transform_of_media_beats_the_camera_rule() {
        let app = app();
        let id = *app.project().media.keys().next().unwrap();
        call(&app, "color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "bypass"})).unwrap();
        let mode = |app: &App| app.project().resolve_pipeline(None, app.project().media.get(&id).map(|m| &**m)).mode;
        assert_eq!(mode(&app), PipelineMode::Bypass);
        call(&app, "media_set", json!({"op": "transform", "ids": [mid(id)], "lut": "builtin:nlog_to_rec709"})).unwrap();
        assert_eq!(mode(&app), PipelineMode::Lut);
        call(&app, "media_set", json!({"op": "transform", "ids": [mid(id)], "mode": "inherit"})).unwrap();
        assert_eq!(mode(&app), PipelineMode::Bypass);
    }
    #[test]
    fn browse_suggests_luts() {
        let app = app();
        let id = *app.project().media.keys().next().unwrap();
        let v = call(&app, "media_browse", json!({"op": "suggest", "ids": [mid(id)]})).unwrap();
        let cam = &v["cameras"][0];
        assert_eq!(cam["space"], "nlog");
        assert!(cam["luts"].as_array().unwrap().iter().any(|l| l["lut"] == "builtin:nlog_to_rec709"), "{v}");
        assert!(call(&app, "media_browse", json!({"op": "volumes"})).unwrap()["volumes"].as_array().is_some_and(|v| !v.is_empty()));
    }
    #[test]
    fn ingest_copies_and_imports() {
        let d = std::env::temp_dir().join(format!("pounce-cmd-ingest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("card")).unwrap();
        // a valid one-second WAV
        let mut w: Vec<u8> = b"RIFF\x24\x7d\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80\x3e\x00\x00\x00\x7d\x00\x00\x02\x00\x10\x00data\x00\x7d\x00\x00".to_vec();
        w.extend(std::iter::repeat_n(0u8, 32000));
        std::fs::write(d.join("card/a.wav"), &w).unwrap();
        let app = app();
        let v = call(&app, "media_ingest", json!({"paths": [d.join("card/a.wav")], "to": d.join("out"), "name": "A", "verify": "md5"})).unwrap();
        assert_eq!((v["copied"].as_u64(), v["imported"].as_array().map(Vec::len)), (Some(1), Some(1)), "{v}");
        assert!(d.join("out/A/a.wav").exists());
        assert!(app.project().media.values().any(|m| m.path.ends_with("out/A/a.wav")));
    }
}
