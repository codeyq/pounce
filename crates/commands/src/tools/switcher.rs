//! The recording of a live switcher as a multicam edit (fast-switcher-project): `interchange op=import kind=switcher path` takes the folder that a
//! switcher wrote, or a list of its cuts in it. What switcher makers publish of it:
//!  * Blackmagic ATEM (ISO models): a folder with the program, `Video ISO Files` with a movie of every input ("<name> CAM 1 01.mp4", split
//!    into 02, 03 ... when it is long) and `Audio Source Files`; the cuts of the program are in a DaVinci Resolve project (.drp), which is
//!    not published and is not read: the switches are then made from a list beside it, or by hand.
//!  * Ross (Carbonite, Acuity "Live EDL"), RØDECaster Video and others: the program's cuts as a CMX 3600 EDL (RØDECaster also as an
//!    OpenTimelineIO file), beside recordings of the inputs.
//!
//! Every input is an angle, in the order of the switcher's input numbers (CAM 1, CAM 2, ..., ISO 3, Input 4), then the sound sources, then the
//! program; the files themselves are the media (they are linked, not copied). They are put on one clock by their timecode, else by what they heard,
//! else by their beginnings (a switcher starts all of them at once: `clocks`). A list of cuts (EDL, OpenTimelineIO, FCPXML, Final Cut 7 XML) becomes
//! the switches of a multicam clip on a new timeline: an event's source is matched to an input by its file, its reel or clip name, or its input number.
//! A CMX list says no frame rate: it counts as the recordings do (`rate` says another one); one on a clock of its own begins with the recordings
//! (`offset` moves its cuts); both are told. Where the program went from one input to the other over a mix or a wipe, there is a transition. All of it is one step of undo. `originals` (folders or files of the cameras' own cards) links what the
//! cameras recorded themselves to their angles, by timecode, sound and pictures (`multicam op=originals`); `multicam op=use_originals` then shows them
//! instead of the ISO recordings.
use super::*;
use pn_interchange as ix;
use std::path::{Path, PathBuf};
mod clocks;

const MOVIES: [&str; 5] = ["mp4", "mov", "mxf", "m4v", "braw"];
const SOUNDS: [&str; 5] = ["wav", "aif", "aiff", "bwf", "m4a"];
const LISTS: [&str; 5] = ["edl", "otio", "fcpxml", "xml", "otioz"];

/// The input number that a name says: after CAM, ISO, INPUT, IN, MIC, AUX (with or without a space), else none.
fn input_of(stem: &str) -> Option<u32> {
    let up = stem.to_ascii_uppercase();
    let words: Vec<&str> = up.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    for (i, w) in words.iter().enumerate() {
        for k in ["CAM", "ISO", "INPUT", "IN", "MIC", "AUX", "SRC"] {
            if let Some(n) = w.strip_prefix(k).filter(|r| !r.is_empty()).and_then(|r| r.parse().ok()) {
                return Some(n);
            }
            if *w == k {
                if let Some(n) = words.get(i + 1).and_then(|n| n.parse().ok()) {
                    return Some(n);
                }
            }
        }
    }
    None
}
/// What an input is called: "CAM 1" of "Show CAM 1 01", else the name of the file.
fn input_name(stem: &str) -> String {
    let up = stem.to_ascii_uppercase();
    for k in ["CAM", "ISO", "INPUT", "MIC", "AUX"] {
        if let Some(i) = up.find(k) {
            if let Some(n) = input_of(&stem[i..]) {
                return format!("{} {n}", &stem[i..i + k.len()]);
            }
        }
    }
    stem.to_string()
}
/// Numbers in a name by what they count: 2 before 10.
fn counted(s: &str) -> Vec<(u64, String)> {
    let mut out = vec![];
    let mut rest = s;
    while !rest.is_empty() {
        let text = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
        let digits = rest[text..].find(|c: char| !c.is_ascii_digit()).map_or(rest.len(), |n| text + n);
        out.push((0, rest[..text].to_lowercase()));
        out.push((rest[text..digits].parse().unwrap_or(0), String::new()));
        rest = &rest[digits..]
    }
    out
}
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}
/// Files of a folder and of the folders in it, three deep; what begins with a dot is left out.
fn files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    v.sort();
    for p in v {
        if p.is_dir() {
            if depth < 3 {
                files(&p, depth + 1, out)
            }
        } else {
            out.push(p)
        }
    }
}
/// An angle that is being made: its name, the input number, and its files in order.
struct Input {
    name: String,
    number: Option<u32>,
    sound: bool,
    program: bool,
    files: Vec<PathBuf>,
}
fn inputs(dir: &Path, all: &[PathBuf]) -> Vec<Input> {
    let mut out: Vec<Input> = vec![];
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let iso = |p: &Path| p.ancestors().skip(1).take_while(|a| a.starts_with(dir) && *a != dir).any(|a| a.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_uppercase().contains("ISO")));
    for p in all {
        let x = ext(p);
        let (movie, sound) = (MOVIES.contains(&x.as_str()), SOUNDS.contains(&x.as_str()));
        if !movie && !sound {
            continue;
        }
        let s = stem(p);
        let number = input_of(&s);
        let program = movie && !iso(p) && number.is_none();
        let name = if program { "Program".to_string() } else { input_name(&s) };
        match out.iter_mut().find(|i| i.sound == sound && i.program == program && key(&i.name) == key(&name)) {
            Some(i) => i.files.push(p.clone()),
            None => out.push(Input { name, number, sound, program, files: vec![p.clone()] }),
        }
    }
    out.iter_mut().for_each(|i| i.files.sort_by_cached_key(|f| counted(&stem(f))));
    // pictures by their input number, then sound, then the program
    out.sort_by_key(|i| (i.program, i.sound, i.number.unwrap_or(u32::MAX), key(&i.name)));
    out
}
/// What a list of cuts says of these recordings.
struct Cuts {
    /// (time from the beginning of the recordings, the angle, the transition into it)
    at: Vec<(Time, usize, Option<Transition>)>,
    clock: &'static str,
    rate: FrameRate,
    /// Cuts to what is no input here.
    unknown: Vec<String>,
    said: Vec<String>,
}
/// How a list is read: by what rate the recordings count, which times of the day they begin at (each input's own clock), how long they are; and what was asked for.
struct Reads {
    counts: FrameRate,
    begins: Vec<Time>,
    length: Time,
    rate: Option<FrameRate>,
    offset: Time,
}
/// The frame numbers of the timecodes of a CMX list, each once.
fn frame_numbers(bytes: &[u8]) -> std::collections::BTreeSet<(String, i64)> {
    let text = String::from_utf8_lossy(bytes);
    let tc = |w: &str| {
        let n: Vec<&str> = w.split([':', ';', '.', ',']).collect();
        (n.len() == 4 && n.iter().all(|x| !x.is_empty() && x.len() < 4 && x.bytes().all(|b| b.is_ascii_digit()))).then(|| (w.to_string(), n[3].parse().unwrap_or(0)))
    };
    text.lines().filter(|l| !l.trim_start().starts_with('*')).flat_map(str::split_whitespace).filter_map(tc).collect()
}
fn cuts(app: &App, list: &Path, angles: &[Input], of: &Reads) -> Result<Cuts> {
    let src = ix::SourceFile::open(list)?;
    let cmx = ext(list) == "edl";
    let mut scratch = Project::clone(&app.project());
    let mut said = vec![];
    // (a list that states its rate is read at that, whatever this is)
    scratch.default_rate = of.counts;
    let mut rate = of.rate;
    // (what its events tell of it counts; of cuts at the same times in both they tell nothing)
    if cmx && of.rate.is_none() && ix::edl_counts(&src.bytes).is_none() {
        let n = frame_numbers(&src.bytes);
        let (most, full) = (n.iter().map(|x| x.1).max().unwrap_or(0), of.counts.nominal());
        if full > 30 && n.len() >= 8 && most < full / 2 {
            // timecode of 50 and 60 pictures a second often counts two of them as one
            rate = Some(FrameRate::new(of.counts.num, of.counts.den * 2));
            said.push(format!("the list counts {} frames a second, the recordings have {}: it is read at {}; rate says another one", full / 2, of.counts, rate.unwrap_or_default()))
        } else if full == 30 && n.len() >= 24 && most < 25 {
            said.push(format!("no frame of the list is above {}, the recordings have {} a second: if the list counts 25, import it again with rate=25", most, of.counts))
        }
    }
    let probe = |p: &Path| pn_media::probe(p);
    let opts = ix::ImportOptions { base_dir: Some(src.base_dir.clone()), probe: Some(&probe), rate, ..Default::default() };
    let rep = ix::import(&mut scratch, &src.bytes, &src.kind, &opts).with_context(|| format!("the cuts of {} are not readable", list.display()))?;
    let s = rep.sequences.first().and_then(|i| scratch.seq(*i)).context("the list has no timeline")?.clone();
    let v = s.video.first().context("the list has no pictures")?;
    if cmx && rate.is_none() && s.rate != of.counts {
        said.push(format!("the frames of the list do not fit the {} a second of the recordings: it is read at {}; rate says another one", of.counts, s.rate))
    }
    let mut out = vec![];
    let mut unknown = vec![];
    // the clock of the list: that of the recordings where its cuts lie over them (also behind midnight), else from their beginning. (The timeline of a CMX list begins on the hour
    // before its first event: on a clock of its own the first event is the beginning; other lists say themselves where theirs is.)
    let (first, last) = (v.clips.first().map_or(Time::ZERO, |c| c.start), v.clips.last().map_or(Time::ZERO, |c| c.start));
    let day = pn_model::edit::day_of_timecode(s.rate, s.drop_frame);
    let over = |zero: &Time| s.start_tc + of.offset + last + Time::SECOND >= *zero && s.start_tc + of.offset + first <= *zero + of.length;
    let zero = of.begins.iter().flat_map(|b| [*b, *b - day, *b + day]).find(over);
    let begins = if cmx { first } else { Time::ZERO };
    if let Some(b) = of.begins.first().filter(|_| zero.is_none()) {
        let label = |t: Time| s.rate.timecode(s.rate.to_frame_round(t), s.drop_frame);
        said.push(format!("the list has another clock ({}) than the recordings ({}): its cuts count from their beginning; offset moves them", label(s.start_tc + first), label(*b)))
    }
    for c in &v.clips {
        let m = scratch.media_item(c.media);
        let names: Vec<String> = [m.map(|m| m.name.clone()), m.map(|m| file_stem(&file_name(&m.path)).to_string()), m.map(|m| m.info.reel.clone()), Some(c.name.clone())].into_iter().flatten().filter(|n| !n.is_empty()).flat_map(|n| [file_stem(&n).to_string(), n]).collect();
        let by_file = |i: &Input| i.files.iter().any(|f| m.is_some_and(|m| Path::new(&m.path) == f.as_path()) || names.iter().any(|n| key(n) == key(&f.file_stem().unwrap_or_default().to_string_lossy())));
        let by_name = |i: &Input| names.iter().any(|n| key(n) == key(&i.name) || (!i.program && input_of(n).is_some() && input_of(n) == i.number && !i.sound));
        let at = of.offset + zero.map_or(c.start - begins, |z| s.start_tc + c.start - z);
        match angles.iter().position(by_file).or_else(|| angles.iter().position(by_name)) {
            Some(k) => out.push((at, k, c.head.clone())),
            None => unknown.push(format!("{} at {}", names.first().cloned().unwrap_or_default(), c.start.clock())),
        }
    }
    Ok(Cuts { at: out, clock: if zero.is_some() { "timecode" } else { "from the beginning" }, rate: s.rate, unknown, said })
}
/// The transitions of the program at its cuts. What could not be made is a cut, and that is said.
fn mixes(app: &App, c: &Ctx, tl: &Value, cuts: &[(Time, usize, Option<Transition>)]) -> Result<Vec<String>> {
    let id = id_of(tl).context("timeline")?;
    let mut said = vec![];
    for (t, _, x) in cuts {
        let Some(x) = x.as_ref().filter(|x| x.dur.0 > 0) else { continue };
        let s = app.project().seq(id).context("timeline")?.clone();
        let at = s.rate.snap(*t);
        let clip = s.video.first().and_then(|v| v.clips.iter().find(|k| s.rate.snap(k.start) == at));
        let made = clip.with_context(|| "it changes nothing that is seen".to_string()).and_then(|k| {
            let v = json!({"op": "set", "edits": [format!("clip:{}.head", k.id)], "type": x.kind, "dur": format!("{}f", s.rate.to_frame_round(x.dur).max(1)), "align": x.align, "timeline": tl});
            app.call(c, "transition", v)
        });
        if let Err(e) = made {
            said.push(format!("the mix at {} is a cut: {e:#}", s.rate.timecode(s.rate.to_frame_round(s.start_tc + *t), s.drop_frame)))
        }
    }
    Ok(said)
}
pub(super) fn import(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let path = abs_path(a.need("path")?);
    ensure!(path.exists(), "{} is not there", path.display());
    let dir = if path.is_dir() { path.clone() } else { path.parent().context("path has no folder")?.to_path_buf() };
    let mut all = vec![];
    files(&dir, 0, &mut all);
    let list = if path.is_file() {
        Some(path.clone())
    } else {
        all.iter().find(|p| LISTS.contains(&ext(p).as_str()) && ext(p) != "xml").or(all.iter().find(|p| ext(p) == "xml")).cloned()
    };
    let angles = inputs(&dir, &all);
    ensure!(
        angles.iter().any(|i| !i.program && !i.sound),
        "{} has no recordings of the inputs of a switcher: movies in a folder of ISO recordings (\"Video ISO Files\") or named by their input (CAM 1, ISO 2, Input 3)",
        dir.display()
    );
    ensure!(angles.len() <= pn_model::edit::MAX_ANGLES, "{} inputs: a multicam clip has at most {}", angles.len(), pn_model::edit::MAX_ANGLES);
    let name = a.str("name").map(str::to_string).unwrap_or_else(|| dir.file_name().map_or("Switcher".into(), |n| n.to_string_lossy().into_owned()));
    let rate = a.str("rate").map(|r| crate::reasons::frame_rate(r, "rate")).transpose()?;
    // what the files are, before anything changes, and where they lie on one clock
    let items: Vec<Vec<Arc<MediaItem>>> = angles.iter().map(|i| i.files.iter().map(|f| Ok(Arc::new(pn_engine::import::item(f).with_context(|| f.display().to_string())?))).collect()).collect::<Result<_>>()?;
    let laid = clocks::lay(app, &angles, &items);
    // how the recordings count: their timecode, else their pictures
    let counts = items.iter().flatten().filter_map(|m| m.info.video.first().map(|v| m.info.tc_rate.filter(|r| r.num > 0 && r.den > 0).unwrap_or(v.rate))).next().unwrap_or(app.project().default_rate);
    let offset = a.dur("offset", counts)?.unwrap_or_default();
    let (o, info) = app.batch(a, "Import switcher recording", || {
        let known: Vec<String> = app.project().media.values().map(|m| m.path.clone()).collect();
        let quiet = Args::new(json!({}))?;
        app.mutate(&quiet, "Import media", |p| {
            for m in items.iter().flatten().filter(|m| !known.contains(&m.path)) {
                p.add_media(MediaItem::clone(m));
            }
            Ok(())
        })?;
        let imp = json!(items.iter().flatten().count());
        let p = app.project();
        let id_of_path = |f: &Path| p.media.values().find(|m| Path::new(&m.path) == f).map(|m| m.id);
        let mut list_angles = vec![];
        for i in &angles {
            let ids: Vec<String> = i.files.iter().filter_map(|f| id_of_path(f)).map(mid).collect();
            ensure!(!ids.is_empty(), "{}: its files could not be imported: {}", i.name, imp);
            list_angles.push(json!({"name": i.name, "media": ids}));
        }
        let sound_angle = angles.iter().position(|i| i.sound).or(angles.iter().position(|i| i.program)).unwrap_or(0);
        let mut made = json!({"op": "create", "angles": list_angles, "method": "timecode", "name": name, "sound": "locked", "sound_angle": sound_angle});
        if laid.how != "timecode" {
            (made["method"], made["offsets"]) = (json!("offset"), json!(laid.at.iter().flatten().map(|t| t.secs()).collect::<Vec<f64>>()))
        }
        let mc = app.call(c, "multicam", made)?.json;
        let mid_ = id_of(&mc["timeline"]).context("multicam")?;
        let p = app.project();
        let m = p.seq(mid_).context("multicam")?.clone();
        let tl = app.call(c, "timeline", json!({"op": "create", "name": format!("{name} program"), "rate": m.rate.to_string(), "size": [m.width, m.height]}))?.json;
        let placed = app.call(c, "place", json!({"source": {"kind": "multicam", "timeline": mc["timeline"]}, "mode": "append"}))?.json;
        let clip = placed["video"][0].clone();
        let mut switched = vec![];
        let (mut clock, mut unknown, mut beyond, mut said, mut counted) = ("", vec![], 0, laid.said.clone(), Value::Null);
        if let Some(l) = &list {
            let mut begins = laid.begins.clone();
            // (recordings without timecode are counted from 0)
            begins.insert(0, m.start_tc);
            begins.dedup();
            let read = cuts(app, l, &angles, &Reads { counts, begins, length: m.duration(), rate, offset })?;
            (clock, unknown, counted) = (read.clock, read.unknown, json!(read.rate.to_string()));
            said.extend(read.said);
            let cut = read.at;
            // what was cut to before the recordings begin is seen from their beginning; what lies behind their end is told
            let half = Time(m.rate.frame_dur().0 / 2);
            beyond = cut.iter().filter(|x| x.0 >= m.duration()).count();
            let mut within: Vec<(Time, usize, Option<Transition>)> = cut.into_iter().filter(|x| x.0 < m.duration()).collect();
            within.sort_by_key(|x| x.0);
            let before = within.iter().filter(|x| x.0 <= half).count();
            within.drain(..before.saturating_sub(1));
            within.iter_mut().for_each(|x| x.0 = x.0.max(Time::ZERO));
            if !within.is_empty() {
                let cuts: Vec<Value> = within.iter().map(|(t, k, _)| json!({"at": format!("{}f", m.rate.to_frame_round(*t)), "angle": k})).collect();
                app.call(c, "multicam", json!({"op": "switch", "clip": clip, "cuts": cuts, "av": "video"}))?;
                said.extend(mixes(app, c, &tl["timeline"], &within)?);
                switched = within.iter().map(|(t, k, x)| {
                    let mut o = json!({"at_s": t.secs(), "angle": k, "name": angles[*k].name});
                    if let Some(x) = x {
                        o["transition"] = json!({"type": x.kind, "dur_s": x.dur.secs()})
                    }
                    o
                }).collect();
            }
        }
        // what the cameras recorded themselves, linked to their angles
        let originals = a.strings("originals");
        let linked = if originals.is_empty() { Value::Null } else { app.call(c, "multicam", json!({"op": "originals", "timeline": mc["timeline"], "paths": originals}))?.json };
        Ok(json!({"multicam": mc["timeline"], "timeline": tl["timeline"], "clip": clip, "sync": laid.how, "cuts": switched, "said": said, "list_rate": counted, "list": list.as_ref().map(|l| l.to_string_lossy().into_owned()), "clock": clock, "unknown": unknown, "beyond": beyond, "originals": linked}))
    })?;
    let mut o = with(info, o);
    for s in o.as_object_mut().and_then(|o| o.remove("said")).and_then(|s| s.as_array().cloned()).unwrap_or_default() {
        warn(&mut o, s.as_str().map(str::to_string))
    }
    o["angles"] = json!(angles.iter().enumerate().map(|(k, i)| json!({"angle": k, "name": i.name, "input": i.number, "kind": if i.program { "program" } else if i.sound { "sound" } else { "picture" }, "files": i.files})).collect::<Vec<_>>());
    if list.is_none() {
        warn(&mut o, Some(format!("{} has no list of the program's cuts (EDL, OpenTimelineIO, FCPXML): the multicam clip shows the first input; switch it by hand, or import again with the list as path", dir.display())));
    }
    if let Some(n) = o["beyond"].as_u64().filter(|n| *n > 0) {
        let text = format!("{} cut(s) of the list lie behind the end of the recordings and are left out (clock: {})", n, o["clock"].as_str().unwrap_or(""));
        warn(&mut o, Some(text));
    }
    if o["unknown"].as_array().is_some_and(|v| !v.is_empty()) {
        let text = format!("cuts to sources that are no input here are left out: {}", o["unknown"]);
        warn(&mut o, Some(text));
    }
    Ok(o.into())
}
