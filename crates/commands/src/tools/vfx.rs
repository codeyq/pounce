//! Shots that leave for visual effects and come back (xchg-vfx-pulls): names for shots, plates with handles and a slate as timelines of their own, the count
//! sheet, and returned versions as takes of the clips they belong to. A plate is a timeline with the name of its shot: what it holds says where a returned
//! picture stands, also when the clip was trimmed meanwhile.
use super::*;
use pn_engine::carry::needs;
use pn_interchange::report::{Table, col, num};
use pn_interchange::report::lists::source_tc;
use pn_model::edit as ed;
use pn_model::edit::{SourceSpec, TakeLength};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

const BIN: &str = "VFX";
pub(super) fn tools() -> Vec<ToolDef> {
    vec![D {
        name: "vfx", title: "VFX pulls", zh: "VFX 抽片", core: false, ro: false, destr: false, idem: false, ops: &["name", "pull", "return", "list"],
        desc: "Shots for visual effects. op=name(clips, pattern=\"SH####\", start=10, step=10, again=false) names shots in the order of the cut; # are digits, {scene} {reel} {camera} what the recording says, {timeline} {project}; a clip that has such a name keeps it, one that came between gets a number between ; pull(clips, handles=8, slate=true, name?, folder?, settings?) makes a plate of every clip, a timeline named like the shot with the frames of its recording that the clip uses and up to so many before and after, at the size and rate of the recording, without grade and effects, behind one frame of slate, and one timeline with all of them in a row; the answer has the render call that writes them, one file for each shot, into folder (settings as of render, default ProRes 4444) ; return(paths, clips?, dry) finds in files and folders what came back: SH010_v003.mov, sh010-comp-v3.1001.exr; the highest version of every shot becomes a take of its clip and is shown, frame for frame where the plate stood, with the grade, effects and speed of the clip; what has another rate or length, belongs to no shot or is there twice is told and not placed ; list(clips?) shots with their plates and versions. The count sheet is report(list=vfx).",
        schema: || obj(json!({"clips": clips_s(), "pattern": st("Name with #### for the number."), "start": int("First number."), "step": int("From shot to shot."), "again": boolean("Also clips that have such a name."), "handles": int("Frames before and after (default 8)."), "slate": boolean("One frame of slate before every plate (default true)."), "name": st("Name of the timeline with all plates."), "folder": st("Where the plates are to go when they are rendered."), "settings": free("Export settings of the plates."), "paths": strs("Files and folders that came back."), "dry": boolean("return: only say what would be done."), "overwrite": boolean("Replace existing files."), "timeline": tl_s()})),
        run,
    }.into()]
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "name" => name(app, a),
        "pull" => pull(app, a),
        "return" => back(app, c, a),
        _ => list(app, a),
    }
}
/// Picture clips of recordings, in the order of the cut.
fn shots(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<Id>> {
    let want: Option<Vec<Id>> = if a.get("clips").is_some() { Some(a.need_clips("clips", app, seq)?) } else { None };
    let mut v: Vec<&ClipRef> = seq.video.iter().flat_map(|t| &t.clips).filter(|c| want.as_ref().is_none_or(|w| w.contains(&c.id))).filter(|c| c.enabled && c.kind == ClipKind::Media && c.media != 0).collect();
    ensure!(!v.is_empty(), "there are no picture clips of recordings here; shots are such clips");
    if let Some(w) = &want {
        for id in w {
            let Some((t, _, k)) = seq.find(*id) else { continue };
            ensure!(t.kind != TrackKind::Video || v.iter().any(|c| c.id == *id), "{} is no shot: it is {}", cid(*id), match k.kind {
                ClipKind::Media => "disabled",
                _ => "no clip of a recording; make a render of it first (render_in_place)",
            });
        }
    }
    v.sort_by_key(|c| (c.start, c.id));
    Ok(v.iter().map(|c| c.id).collect())
}
fn same(a: &str, b: &str) -> bool {
    sys::nfc(a).to_lowercase() == sys::nfc(b).to_lowercase()
}

// ------------------------------------------------------------------ names
/// A pattern as what stands before the number, its digits, and what stands behind it.
fn parts(pattern: &str) -> Result<(String, usize, String)> {
    let i = pattern.find('#').context("the pattern needs the place of the number: SH####")?;
    let n = pattern[i..].chars().take_while(|c| *c == '#').count();
    let (before, after) = (&pattern[..i], &pattern[i + n..]);
    ensure!(!after.contains('#'), "the pattern has one number, its digits side by side");
    ensure!(n <= 8, "a number has at most 8 digits");
    Ok((before.into(), n, after.into()))
}
fn number(name: &str, (before, digits, after): &(String, usize, String)) -> Option<i64> {
    let (n, b, e) = (sys::nfc(name).to_lowercase(), sys::nfc(before).to_lowercase(), sys::nfc(after).to_lowercase());
    let d = n.strip_prefix(&b)?.strip_suffix(&e)?;
    (d.len() >= *digits && d.bytes().all(|b| b.is_ascii_digit())).then(|| d.parse().ok()).flatten()
}
fn name(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let ids = shots(app, a, &seq)?;
    let pattern = a.str("pattern").unwrap_or("SH####");
    let again = a.bool("again") == Some(true);
    let (start, step) = (a.i64("start").unwrap_or(10), a.i64("step").unwrap_or(10));
    ensure!(start >= 0 && (1..=100_000).contains(&step), "start is 0 or more, step 1 or more");
    for w in words(pattern) {
        ensure!(["scene", "reel", "camera", "timeline", "project"].contains(&w.as_str()), "there is no word {{{w}}} in a shot name; words: scene, reel, camera, timeline, project");
    }
    let filled = |c: &Clip| -> Result<(String, usize, String)> {
        let m = p.media.get(&c.media);
        let mut x = pattern.replace("{timeline}", &seq.name).replace("{project}", &p.name);
        for w in ["scene", "reel", "camera"] {
            x = x.replace(&format!("{{{w}}}"), m.map_or("", |m| pn_engine::naming::said(m, w)));
        }
        ensure!(!x.chars().any(|c| matches!(c, '/' | ':' | '\\') || c.is_control()), "'{x}' cannot be a shot name: it becomes the name of a file");
        parts(&x)
    };
    // clips of the same beginning are counted together, in the order of the cut
    let mut groups: BTreeMap<(String, usize, String), Vec<(Id, Option<i64>)>> = BTreeMap::new();
    for id in &ids {
        let c = seq.clip(*id).context("the clip is gone")?;
        let k = filled(c)?;
        let had = number(&c.name, &k).filter(|_| !again);
        groups.entry(k).or_default().push((*id, had));
    }
    let mut out: Vec<(Id, String)> = vec![];
    for (k, list) in &groups {
        let text = |n: i64| format!("{}{n:0w$}{}", k.0, k.2, w = k.1);
        let mut taken: HashSet<i64> = list.iter().filter_map(|x| x.1).collect();
        // (names of shots of the same timeline that were not asked about are taken too)
        taken.extend(seq.video.iter().flat_map(|t| &t.clips).filter(|c| !ids.contains(&c.id)).filter_map(|c| number(&c.name, k)));
        let mut last: Option<i64> = None;
        for (i, (id, had)) in list.iter().enumerate() {
            let n = match had {
                Some(n) => *n,
                None => {
                    let next = list[i..].iter().find_map(|x| x.1);
                    let gap = list[i..].iter().take_while(|x| x.1.is_none()).count() as i64;
                    let n = match (last, next) {
                        (None, None) => start,
                        (Some(l), None) => (l / step + 1) * step,
                        (l, Some(x)) => {
                            let l = l.unwrap_or(-1);
                            ensure!(x - l > gap, "there is no number left between {} and {} for {gap} new shots; again=true numbers all of them anew", text(l.max(0)), text(x));
                            l + (x - l) / (gap + 1)
                        }
                    };
                    let mut n = n;
                    while taken.contains(&n) && next.is_none_or(|x| n + 1 < x) {
                        n += 1
                    }
                    ensure!(!taken.contains(&n), "there is no number left near {}; again=true numbers all of them anew", text(n));
                    taken.insert(n);
                    n
                }
            };
            last = Some(n);
            out.push((*id, text(n)));
        }
    }
    let sid = seq.id;
    let changed: Vec<(Id, String)> = out.iter().filter(|(id, n)| seq.clip(*id).is_some_and(|c| c.name != *n)).cloned().collect();
    let (_, info) = app.mutate(a, "Name shots", |p| {
        for (id, n) in &changed {
            p.clip_mut(sid, *id)?.name = n.clone();
        }
        Ok(())
    })?;
    let order: Vec<Value> = ids.iter().filter_map(|i| out.iter().find(|x| x.0 == *i)).map(|(i, n)| json!({"clip": cid(*i), "shot": n})).collect();
    Ok(with(info, json!({"shots": order, "named": changed.len()})).into())
}
/// Words in braces.
fn words(t: &str) -> Vec<String> {
    t.split('{').skip(1).filter_map(|x| x.split_once('}')).map(|x| x.0.to_string()).collect()
}

// ------------------------------------------------------------------ plates
/// What a plate holds: the recording from `from` on, so many frames of it, behind a slate or not; `before` and `after` are its handles.
struct Plate {
    media: Id,
    rate: FrameRate,
    from: Time,
    frames: i64,
    slate: i64,
}
/// The plate of a shot that is in the project: a timeline with its name that holds one recording, alone or behind a slate.
fn plate_of(p: &Project, shot: &str, media: &HashSet<Id>) -> Option<(Id, Plate)> {
    let mut v: Vec<(Id, Plate)> = p
        .sequences
        .values()
        .filter(|s| same(&s.name, shot))
        .filter_map(|s| {
            let t = s.video.iter().find(|t| t.clips.iter().any(|c| c.kind == ClipKind::Media))?;
            let c = t.clips.iter().find(|c| c.kind == ClipKind::Media && media.contains(&c.media))?;
            (t.clips.iter().all(|x| x.id == c.id || x.kind == ClipKind::Title)).then(|| {
                let f = |t: Time| s.rate.to_frame_round(t);
                (s.id, Plate { media: c.media, rate: s.rate, from: c.src_in, frames: f(c.dur), slate: f(c.start) })
            })
        })
        .collect();
    // (of two the one that was made last)
    v.sort_by_key(|x| x.0);
    v.pop()
}
/// Frames of the recording that a clip uses, with handles: (its first frame, number, before, after).
fn reach(c: &Clip, m: &MediaItem, rate: FrameRate, handles: i64) -> Option<(i64, i64, i64, i64)> {
    let (a, b) = c.source_range();
    let (a, b) = (rate.to_frame(a.max(Time::ZERO)), rate.to_frame((b - Time(1)).max(a.max(Time::ZERO))) + 1);
    let end = rate.to_frame_round(needs::length(m)).max(b);
    let (lo, hi) = ((a - handles).max(0), (b + handles).min(end));
    (b > a).then_some((lo, hi - lo, a - lo, hi - b))
}
fn pull(app: &App, a: &Args) -> Result<Out> {
    pull_and(app, a, "VFX pull", &|_| Ok(()))
}
/// The plates, and in the same step of the history what `also` does.
fn pull_and(app: &App, a: &Args, label: &str, also: &dyn Fn(&mut Project) -> Result<()>) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let ids = shots(app, a, &seq)?;
    let handles = a.i64("handles").unwrap_or(8);
    ensure!((0..=1000).contains(&handles), "handles are 0 to 1000 frames");
    let slate = a.bool("slate").unwrap_or(true);
    let mut seen: BTreeMap<String, Id> = BTreeMap::new();
    let mut made: Vec<(Id, Sequence, Value)> = vec![];
    for id in &ids {
        let k = seq.clip(*id).context("the clip is gone")?;
        // what the clip is of, also when a returned version is shown
        let first = k.takes.first().filter(|t| t.media != k.media && k.takes.len() > 1);
        let media = first.map_or(k.media, |t| t.media);
        let m = p.media.get(&media).context("its recording is gone")?;
        let mut of = (**k).clone();
        if first.is_some() {
            let (_, pl) = plate_of(&p, &k.name, &HashSet::from([media])).with_context(|| format!("'{}' shows a version that came back and has no plate any more: choose its recording (take op=select, take 0) first", k.name))?;
            of.src_in = k.src_in - pl.rate.from_frame(pl.slate) + pl.from;
        }
        ensure!(!m.offline, "'{}' is of {}, which is not there", k.name, m.name);
        ensure!(!m.info.is_still(), "'{}' is a still picture: it needs no plate", k.name);
        let n = k.name.trim();
        ensure!(!n.is_empty() && !n.chars().any(|c| matches!(c, '/' | ':' | '\\') || c.is_control()), "'{}' cannot be the name of a plate: vfx op=name names shots", k.name);
        if let Some(o) = seen.insert(sys::nfc(n).to_lowercase(), *id) {
            bail!("{} and {} are both called '{n}': every shot needs a name of its own (vfx op=name)", cid(o), cid(*id));
        }
        let v = m.info.video.get(k.stream as usize).or(m.info.video.first()).with_context(|| format!("{} has no picture", m.name))?;
        let rate = if v.rate.fps() > 0.0 { v.rate } else { seq.rate };
        let (lo, frames, before, after) = reach(&of, m, rate, handles).with_context(|| format!("'{n}' uses no frame"))?;
        let at = rate.from_frame(slate as i64);
        let body = Clip { kind: ClipKind::Media, media, stream: k.stream, input: k.input.clone(), name: n.into(), start: at, dur: rate.from_frame(frames), src_in: rate.from_frame(lo), ..Default::default() };
        let mut clips = vec![];
        if slate {
            let tc = |f: i64| source_tc(m, rate.from_frame(f));
            let text = format!("{n}\n{}  ·  {}\n{} - {}\n{} + {} + {}  ·  {}", p.name, m.name, tc(lo), tc(lo + frames - 1), before, frames - before - after, after, rate);
            let mut t = Clip { kind: ClipKind::Title, generator: "basic".into(), name: "Slate".into(), start: Time::ZERO, dur: rate.from_frame(1), ..Default::default() };
            t.gen_params.set_json(schemas::title(), "text", &json!(text), None)?;
            clips.push(t);
        }
        clips.push(body);
        let mut q = Sequence { name: n.into(), rate, width: v.width & !1, height: v.height & !1, sample_rate: seq.sample_rate, output: seq.output.clone(), ..Default::default() };
        if let Some(tc) = m.info.start_tc {
            let of = m.info.tc_rate.unwrap_or(rate);
            q.start_tc = (rate.snap(of.from_frame(tc)) + rate.from_frame(lo) - at).max(Time::ZERO);
            q.drop_frame = m.info.drop_frame && rate == of;
        }
        q.video = vec![Arc::new(Track { kind: TrackKind::Video, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() })];
        let row = json!({"clip": cid(*id), "shot": n, "media": mid(media), "frames": frames + slate as i64, "slate": slate as i64, "handles": [before, after], "cut": [slate as i64 + before, slate as i64 + frames - after - 1], "source": [source_tc(m, rate.from_frame(lo)), source_tc(m, rate.from_frame(lo + frames - 1))]});
        made.push((*id, q, row));
    }
    let bare: Vec<String> = ids.iter().filter(|i| seq.clip(**i).is_some_and(|c| pn_model::looked::covered(c))).map(|i| cid(*i)).collect();
    if !bare.is_empty() {
        crate::value::warn(format!("people, plates or screens are covered in {}: plates are the recordings as they are, without covers, and what they hide is seen in them", bare.join(", ")))
    }
    let all = match a.str("name") {
        Some(n) => n.to_string(),
        None => (1..).map(|i| format!("VFX pull {i}")).find(|n| !p.sequences.glances().any(|s| same(&s.name, n))).unwrap_or_default(),
    };
    let ((id, plates), info) = app.mutate(a, label, |p| {
        also(p)?;
        let bin = bin(p);
        let mut plates = vec![];
        for (_, q, _) in &made {
            let mut q = q.clone();
            q.bin = bin;
            for t in &mut q.video {
                let t = Arc::make_mut(t);
                t.id = p.new_id();
                for c in &mut t.clips {
                    Arc::make_mut(c).id = p.new_id();
                }
            }
            plates.push(p.add_sequence(q));
        }
        let mut row = Sequence { name: all.clone(), rate: seq.rate, width: seq.width, height: seq.height, sample_rate: seq.sample_rate, output: seq.output.clone(), sphere: seq.sphere, stereo: seq.stereo, bin, ..Default::default() };
        let (mut at, mut clips) = (Time::ZERO, vec![]);
        for (s, (_, q, _)) in plates.iter().zip(&made) {
            // whole, also where its rate is another one: up to the next frame
            let down = seq.rate.snap_down(q.duration());
            let dur = if down == q.duration() { down } else { down + seq.rate.frame_dur() };
            clips.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Compound, sequence: *s, name: q.name.clone(), start: at, dur, ..Default::default() }));
            at += dur;
        }
        row.video = vec![Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() })];
        Ok((p.add_sequence(row), plates))
    })?;
    let rows: Vec<Value> = made
        .iter()
        .zip(&plates)
        .map(|((_, _, r), s)| {
            let mut r = r.clone();
            r["plate"] = json!(format!("timeline:{s}"));
            r
        })
        .collect();
    let mut o = with(info, json!({"timeline": format!("timeline:{id}"), "name": all, "shots": rows}));
    let mut settings = json!({"kind": "movie", "codec": "prores4444", "audio": "none"});
    if let Some(m) = a.get("settings").and_then(Value::as_object) {
        m.iter().for_each(|(k, v)| settings[k] = v.clone());
    }
    for (k, v) in [("mode", json!("individual")), ("source_size", json!(true)), ("handles", json!(0))] {
        settings[k] = v;
    }
    let ext = match settings["kind"].as_str() {
        Some("image_sequence") => settings["image_format"].as_str().map_or("png", |f| match f {
            f if f.starts_with("png") => "png",
            f if f.starts_with("tiff") => "tif",
            f if f.starts_with("dpx") => "dpx",
            "jpeg" => "jpg",
            "cineon" => "cin",
            "htj2k" => "j2c",
            f => f,
        }).to_string(),
        _ => "mov".into(),
    };
    // (the plates are made here; what writes them is the render queue, with this call as it is)
    let mut call = json!({"op": "add", "timeline": format!("timeline:{id}"), "settings": settings});
    call["path"] = match a.str("folder") {
        Some(f) => json!(abs_path(f).join(format!("{{clip}}.{ext}"))),
        None => json!(format!("<folder>/{{clip}}.{ext}")),
    };
    if let Some(v) = a.get("overwrite") {
        call["overwrite"] = v.clone()
    }
    o["render"] = json!({"tool": "render", "args": call});
    Ok(o.into())
}
fn bin(p: &mut Project) -> Id {
    if let Some(b) = p.bins.iter().find(|b| b.name == BIN && b.query.is_empty() && !b.trash) {
        return b.id;
    }
    let id = p.new_id();
    p.bins.push(Bin { id, name: BIN.into(), ..Default::default() });
    id
}

// ------------------------------------------------------------------ what comes back
/// The shot that a name belongs to, and its version: the longest name of a shot that it begins with, and the last number behind a v.
fn version(stem: &str, shots: &[String]) -> Option<(usize, u32)> {
    let s = sys::nfc(stem).to_lowercase();
    let (i, rest) = shots
        .iter()
        .enumerate()
        .filter_map(|(i, n)| Some((i, n, s.strip_prefix(&sys::nfc(n).to_lowercase())?)))
        .filter(|(_, _, r)| !r.starts_with(|c: char| c.is_alphanumeric()) || r.starts_with('v') && r[1..].starts_with(|c: char| c.is_ascii_digit()))
        .max_by_key(|(_, n, _)| n.chars().count())
        .map(|(i, _, r)| (i, r.to_string()))?;
    let b: Vec<char> = rest.chars().collect();
    let mut v = 0;
    for k in 0..b.len() {
        let starts = b[k] == 'v' && (k == 0 || !b[k - 1].is_alphanumeric());
        if starts {
            let d: String = b[k + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
            let end = k + 1 + d.len();
            if !d.is_empty() && d.len() < 9 && b.get(end).is_none_or(|c| !c.is_alphanumeric()) {
                v = d.parse().unwrap_or(0)
            }
        }
    }
    Some((i, v))
}
fn stem(f: &Path) -> String {
    let n = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (frames of a sequence have their number behind the first dot)
    n.split('.').next().unwrap_or("").to_string()
}
fn back(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let sid = seq.id;
    let ids = shots(app, a, &seq)?;
    let paths = a.strings("paths");
    ensure!(!paths.is_empty(), "paths are required: the files or folders that came back");
    let names: Vec<String> = ids.iter().map(|i| seq.clip(*i).map_or(String::new(), |c| c.name.trim().to_string())).collect();
    for (i, n) in names.iter().enumerate() {
        ensure!(!names[..i].iter().any(|m| same(m, n)), "two shots are called '{n}': every shot needs a name of its own (vfx op=name), or say which clips are meant");
    }
    let (files, missed) = pn_engine::import::expand_all(&paths, &|| (c.cancelled)());
    ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
    let mut told: Vec<Value> = missed.iter().map(|m| json!({"file": m.0, "why": m.1})).collect();
    // numbered pictures are a sequence each
    let named: HashSet<PathBuf> = paths.iter().map(|p| abs_path(p)).collect();
    let taken = pn_engine::lapse::gather(files, &named, pn_engine::lapse::Numbers { runs: Numbered::Run, ..Default::default() });
    // by shot: versions with their files
    let mut came: BTreeMap<usize, Vec<(u32, PathBuf, Decode)>> = BTreeMap::new();
    for (f, d) in taken.take {
        match version(&stem(&f), &names) {
            Some((i, v)) => came.entry(i).or_default().push((v, f, d)),
            None => told.push(json!({"file": f, "why": "its name begins with the name of no shot"})),
        }
    }
    struct Placed {
        clip: Id,
        version: u32,
        item: MediaItem,
        src_in: Time,
        speed: f64,
        frame: Time,
        was: Option<Id>,
    }
    let (mut placed, mut rows) = (vec![], vec![]);
    for (i, mut v) in came {
        let k = seq.clip(ids[i]).context("the clip is gone")?;
        v.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let Some((best, f, how)) = v.last().cloned() else { continue };
        let top: Vec<&PathBuf> = v.iter().filter(|x| x.0 == best).map(|x| &x.1).collect();
        let row = |what: &str, f: &Path| json!({"shot": names[i], "clip": cid(ids[i]), "version": best, "file": f, "state": what});
        let mut no = |f: &Path, why: String| rows.push(with(row("not placed", f), json!({"why": why})));
        if top.len() > 1 {
            no(top[0], format!("version {best} is there {} times: {}", top.len(), top.iter().map(|f| f.file_name().unwrap_or_default().to_string_lossy()).collect::<Vec<_>>().join(", ")));
            continue;
        }
        // the recordings that the clip has had
        let mine: HashSet<Id> = k.all_media().collect();
        let Some((_, pl)) = plate_of(&p, &names[i], &mine) else {
            no(&f, "the shot has no plate in this project: vfx op=pull makes it".into());
            continue;
        };
        if !k.remap.is_empty() || k.reverse || k.freeze {
            no(&f, "its clip has a speed ramp, plays backwards or stands still: place the version by hand".into());
            continue;
        }
        // (pictures have the rate that they are given: that of their plate)
        let pictures = matches!(how.pictures, Pictures::Run { .. });
        let item = match pn_engine::import::item_as(&f, Decode { rate: if pictures { Some(pl.rate) } else { how.rate }, ..how }) {
            Ok(m) => m,
            Err(e) => {
                no(&f, format!("{e:#}"));
                continue;
            }
        };
        let Some(vid) = item.info.video.first().cloned() else {
            no(&f, "it has no picture".into());
            continue;
        };
        let whole = pl.frames + pl.slate;
        let n = pl.rate.to_frame_round(needs::length(&item));
        if vid.rate != pl.rate {
            no(&f, format!("it has {} frames a second, its plate {}", vid.rate, pl.rate));
            continue;
        }
        if n != whole && n != pl.frames {
            no(&f, format!("it has {n} frames, its plate {whole}{}", if pl.slate > 0 { format!(" ({} without the slate)", pl.frames) } else { String::new() }));
            continue;
        }
        let slate = if n == whole { pl.slate } else { 0 };
        // where the clip stands in the recording of the plate: as it is, or as the version that it shows says
        let shown = p.media.get(&k.media);
        let at = if k.media == pl.media {
            k.src_in
        } else {
            let len = shown.map_or(0, |m| pl.rate.to_frame_round(needs::length(m)));
            let s = if len == whole { pl.slate } else { 0 };
            k.src_in - pl.rate.from_frame(s) + pl.from
        };
        let src_in = at - pl.from + pl.rate.from_frame(slate);
        // (a clip may begin between two frames of its source; what is off by rounding is not between)
        let (span, slop) = (k.dur.mul_f64(k.speed.abs()), Time(64));
        let (first, last) = (pl.rate.to_frame(src_in + slop), pl.rate.to_frame(src_in + span - slop));
        if first < slate || last >= n {
            no(&f, format!("the clip was trimmed beyond the handles of its plate: it needs frames {} to {} of {n}", first, last + 1));
            continue;
        }
        let was = p.media.values().find(|m| m.path == item.path && m.decode.pictures == item.decode.pictures).map(|m| m.id);
        if was.is_some_and(|w| k.all_media().any(|x| x == w)) {
            rows.push(row(if was == Some(k.media) { "shown already" } else { "there already" }, &f));
            continue;
        }
        for (v, f, _) in v.iter().filter(|x| x.0 < best) {
            rows.push(json!({"shot": names[i], "clip": cid(ids[i]), "version": v, "file": f, "state": "older"}));
        }
        rows.push(row("placed", &f));
        placed.push(Placed { clip: ids[i], version: best, item, src_in, speed: k.speed, frame: pl.rate.frame_dur(), was });
    }
    for (i, n) in names.iter().enumerate() {
        if !rows.iter().any(|r| r["clip"] == json!(cid(ids[i]))) && plate_of(&p, n, &seq.clip(ids[i]).map(|c| c.all_media().collect()).unwrap_or_default()).is_some() {
            rows.push(json!({"shot": n, "clip": cid(ids[i]), "state": "nothing came back"}));
        }
    }
    let count = placed.len();
    let mut o = json!({"placed": count, "shots": rows, "others": told});
    if a.bool("dry") == Some(true) || count == 0 {
        o["nothing_was_changed"] = json!(true);
        return Ok(o.into());
    }
    let (_, info) = app.mutate(a, "VFX versions", |p| {
        let bin = bin(p);
        for x in placed {
            let id = match x.was {
                Some(id) => id,
                None => {
                    let mut m = x.item;
                    (m.id, m.bin) = (0, bin);
                    p.add_media(m)
                }
            };
            let k = p.seq(sid).and_then(|s| s.clip(x.clip)).context("the clip is gone")?.clone();
            let span = k.dur.mul_f64(k.speed.abs());
            let src = SourceSpec { media: id, src_in: Some(x.src_in), src_out: Some(x.src_in + span), speed: x.speed, name: Some(k.name.clone()), want_audio: false, ..Default::default() };
            let n = ed::add_take(p, sid, x.clip, &src, false)?;
            ed::rate_take(p, sid, x.clip, n, None, Some(&format!("v{:03}", x.version)))?;
            ed::select_take(p, sid, x.clip, n, TakeLength::Keep)?;
            // it begins where the recording did, also between two frames (as a placed source it has begun on one)
            let c = p.clip_mut(sid, x.clip)?;
            if c.speed == x.speed && (c.src_in - x.src_in).0.abs() < x.frame.0 {
                c.src_in = x.src_in
            }
        }
        Ok(())
    })?;
    Ok(with(info, o).into())
}

// ------------------------------------------------------------------ what there is
fn versions(k: &Clip) -> Vec<(u32, Id, bool)> {
    let one = |(i, t): (usize, &Take)| {
        let live = i == k.take as usize;
        let n = t.note.strip_prefix('v').and_then(|n| n.parse().ok())?;
        Some((n, if live { k.media } else { t.media }, live))
    };
    k.takes.iter().enumerate().filter_map(one).collect()
}
fn list(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let rows: Vec<Value> = shots(app, a, &seq)?
        .iter()
        .filter_map(|i| seq.clip(*i))
        .map(|k| {
            let pl = plate_of(&p, k.name.trim(), &k.all_media().collect());
            let v = versions(k);
            json!({"clip": cid(k.id), "shot": k.name, "at": time_json(&seq, k.start), "plate": pl.as_ref().map(|x| format!("timeline:{}", x.0)), "plate_frames": pl.as_ref().map(|x| x.1.frames + x.1.slate), "versions": v.iter().map(|x| x.0).collect::<Vec<_>>(), "shown": v.iter().find(|x| x.2).map(|x| x.0)})
        })
        .collect();
    Ok(json!({"shots": rows}).into())
}
/// The count sheet (`report list=vfx`): a line for every shot that has a plate, with the times of the middle of its cut.
pub(super) fn sheet(p: &Project, s: &Sequence) -> (Table, Vec<Time>) {
    let tc = |t: Time| s.rate.timecode(s.rate.to_frame_round(t + s.start_tc), s.drop_frame);
    let mut t = Table { title: format!("{} · VFX", s.name), about: vec![format!("{} · {} × {} · {} fps", p.name, s.width, s.height, s.rate)], ..Default::default() };
    t.columns = vec![
        num("n", "No.", "序号", 5), col("shot", "Shot", "镜头", 14), num("in", "Record in", "记录入点", 11), num("out", "Record out", "记录出点", 11), num("cut", "Cut frames", "剪辑帧数", 9), col("file", "Recording", "素材", 22),
        num("src_in", "Plate in", "抽片入点", 11), num("src_out", "Plate out", "抽片出点", 11), num("frames", "Plate frames", "抽片帧数", 9), num("slate", "Slate", "场记帧", 6), num("before", "Handle before", "前余量", 8), num("after", "Handle after", "后余量", 8),
        num("first", "Cut begins at", "剪辑起帧", 8), num("last", "Cut ends at", "剪辑止帧", 8), num("rate", "Rate", "帧率", 7), num("size", "Size", "尺寸", 10), num("speed", "Speed %", "速度 %", 8), num("version", "Version", "版本", 8), col("note", "Note", "备注", 24),
    ];
    let mut clips: Vec<&ClipRef> = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.enabled && c.kind == ClipKind::Media).collect();
    clips.sort_by_key(|c| (c.start, c.id));
    let mut at = vec![];
    for k in clips {
        let Some((q, pl)) = plate_of(p, k.name.trim(), &k.all_media().collect()) else { continue };
        let Some(m) = p.media.get(&pl.media) else { continue };
        let src = if k.media == pl.media { k.src_in } else { k.src_in - pl.rate.from_frame(pl.slate) + pl.from };
        let used = pl.rate.to_frame(k.dur.mul_f64(k.speed.abs()) - Time(1)) + 1;
        let before = pl.rate.to_frame_round(src - pl.from);
        let first = pl.slate + before;
        let v = versions(k).iter().find(|x| x.2).map_or(String::new(), |x| format!("v{:03}", x.0));
        let size = p.seq(q).map_or(String::new(), |q| format!("{}x{}", q.width, q.height));
        t.rows.push(vec![
            (t.rows.len() + 1).to_string(), k.name.clone(), tc(k.start), tc(k.end()), s.rate.to_frame_round(k.dur).to_string(), m.name.clone(),
            source_tc(m, pl.from), source_tc(m, pl.from + pl.rate.from_frame(pl.frames - 1)), (pl.frames + pl.slate).to_string(), pl.slate.to_string(), before.to_string(), (pl.frames - before - used).to_string(),
            first.to_string(), (first + used - 1).to_string(), pl.rate.to_string(), size, format!("{}", (k.speed * 10000.0).round() / 100.0), v, k.note.clone(),
        ]);
        at.push(k.start + s.rate.from_frame(s.rate.to_frame(k.dur) / 2));
    }
    (t, at)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_by_their_names() {
        let shots: Vec<String> = ["SH010", "SH0100", "SH010A", "沙漠_020", "SH020_B", "SH020"].map(String::from).to_vec();
        for (file, want) in [
            ("SH010_v001", Some((0, 1))),
            ("sh010-comp-v12", Some((0, 12))),
            ("SH010v3", Some((0, 3))),
            ("SH010", Some((0, 0))),
            ("SH0100_v002", Some((1, 2))),
            ("SH010A_v007_final", Some((2, 7))),
            ("SH0101_v001", None),
            ("SH010_v2_v010", Some((0, 10))),
            ("SH010_cov1d", Some((0, 0))),
            ("XSH010_v001", None),
            ("沙漠_020_V004", Some((3, 4))),
            ("SH020_B_v03", Some((4, 3))),
            ("SH020_v03", Some((5, 3))),
        ] {
            assert_eq!(version(file, &shots), want, "{file}");
        }
    }
    #[test]
    fn numbers_in_names() {
        let p = parts("A_SH####x").unwrap();
        assert_eq!(p, ("A_SH".into(), 4, "x".into()));
        for (n, want) in [("A_SH0010x", Some(10)), ("a_sh00010X", Some(10)), ("A_SH010x", None), ("A_SH0010", None), ("A_SH001ax", None)] {
            assert_eq!(number(n, &p), want, "{n}");
        }
        assert!(parts("SH").is_err() && parts("S#H#").is_err() && parts("#########").is_err());
    }
}

// ------------------------------------------------------------------ a folder for a compositor elsewhere (comp-io)
/// The OpenColorIO configuration that is written beside the shots: one of those that OpenColorIO has built in (made by OpenColorIO-Config-ACES), as it is.
const OCIO: &str = "cg-config-v1.0.0_aces-v1.3_ocio-v2.1";
/// What the plates are in: ACES2065-1, the light that ACES files are exchanged in (SMPTE ST 2065-4) and that the configuration reads every file as.
const PLATES: (&str, &str) = ("aces2065-1", "ACES2065-1");
/// The first frame of a plate.
const FIRST: i64 = 1001;
/// Of `interchange op=export format=vfx`: a plate of every shot of the timeline between from and to (handles, no slate) as OpenEXR frames in ACES2065-1, its colour space named in
/// every file and in an OpenColorIO configuration beside them, a folder for the renders of each that is watched from now on (what comes into it is placed as a version of the
/// shot), and the shot in words (`<shot>.json`). The plates are timelines of the project as `pull` makes them.
pub(super) fn shot_folder(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, root: &Path) -> Result<Out> {
    let (from, to) = (a.time("from", app, seq)?, a.time("to", app, seq)?);
    let all = shots(app, a, seq)?;
    let ids: Vec<Id> = all.into_iter().filter(|id| seq.clip(*id).is_some_and(|k| from.is_none_or(|f| k.end() > f) && to.is_none_or(|t| k.start < t))).collect();
    ensure!(!ids.is_empty(), "no shot lies between from and to");
    for id in &ids {
        let n = seq.clip(*id).map_or(String::new(), |k| k.name.trim().to_string());
        ensure!(!n.is_empty(), "{} has no name: shots are named first (vfx op=name)", cid(*id));
    }
    // (nothing is made when the files could not be written)
    if a.bool("overwrite") != Some(true) {
        for id in &ids {
            let plates = root.join(seq.clip(*id).map_or(String::new(), |k| k.name.trim().to_string())).join("plate");
            ensure!(std::fs::read_dir(&plates).map_or(true, |mut d| d.next().is_none()), "plates exist in {}; overwrite=true replaces them", plates.display());
        }
    }
    // handles: a duration, in frames of every recording
    let handles = a.dur("handles", seq.rate)?;
    ensure!(!root.is_file(), "{} is a file: a shot folder is a folder", root.display());
    crate::files::may_put(app, a, &root.join("config.ocio"))?;
    let mut args = json!({"op": "pull", "clips": ids.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "slate": false, "timeline": format!("timeline:{}", seq.id), "handles": 0});
    if let Some(h) = handles {
        // (in frames of the timeline, which every recording has about as many of)
        args["handles"] = json!(seq.rate.to_frame_round(h).clamp(0, 1000))
    } else {
        args["handles"] = json!(8)
    }
    // the folder is the project's from now on (folders.shots): its renders are watched while the project is open, and when it is opened again
    let named = root.to_string_lossy().into_owned();
    let keep = |p: &mut Project| -> Result<()> {
        if !p.folders.shots.contains(&named) {
            p.folders.shots.push(named.clone())
        }
        Ok(())
    };
    let pulled = pull_and(app, &Args::new(args)?, "Shot folder", &keep)?.json;
    pn_base::ground::folder(root)?;
    let p = app.project();
    let (_, text) = pn_color::ocio::configs::named(OCIO)?;
    crate::files::put(app, a, &root.join("config.ocio"), text.as_bytes())?;
    let mut rows = vec![];
    let total: i64 = pulled["shots"].as_array().into_iter().flatten().map(|r| r["frames"].as_i64().unwrap_or(0)).sum();
    let mut done = 0;
    for r in pulled["shots"].as_array().into_iter().flatten() {
        let shot = r["shot"].as_str().unwrap_or("").to_string();
        let plate = r["plate"].as_str().and_then(|t| t.strip_prefix("timeline:")).and_then(|t| t.parse::<Id>().ok()).and_then(|i| p.seq(i).cloned()).context("the plate is gone")?;
        let frames = r["frames"].as_i64().unwrap_or(0);
        let dir = root.join(&shot);
        let (plates, renders) = (dir.join("plate"), dir.join("renders"));
        for d in [&plates, &renders] {
            pn_base::ground::folder(d)?;
        }
        let o = pn_render::RenderOpts { exact: true, quality: pn_render::Quality::High, output: Some(PLATES.0.into()), ..pn_render::RenderOpts::new(plate.width, plate.height) };
        let name = |f: i64| plates.join(format!("{shot}_plate.{:04}.exr", FIRST + f));
        for f in 0..frames {
            ensure!(!(c.cancelled)(), "cancelled after {done} of {total} frames; the plates of the project stay, the files that were written too");
            let img = pn_gpu::autorelease(|| app.engine.render_frame(&plate, plate.rate.from_frame(f), &o))?;
            let mut d = pn_media::encode_exr(&img, false, pn_media::Exr::default())?;
            if let Some((n, drop)) = pn_engine::job::start_timecode(&plate, f, plate.rate) {
                pn_media::stamp_timecode(&mut d, pn_media::ImageFormat::Exr, n, plate.rate, drop)
            }
            crate::files::put(app, a, &name(f), &d)?;
            done += 1;
            (c.progress)(done as f64 / total.max(1) as f64, &shot);
        }
        // frames of a longer plate that this one replaces are none of it: those that Pounce wrote go, others are named
        let (mut f, mut left) = (frames, vec![]);
        while name(f).is_file() {
            match crate::files::made(app, &name(f)) {
                true => std::fs::remove_file(name(f)).with_context(|| format!("cannot remove {}", name(f).display()))?,
                false => left.push(FIRST + f),
            }
            f += 1
        }
        if let (Some(a), Some(b)) = (left.first(), left.last()) {
            crate::value::warn(format!("{}: frames {a} to {b} of another plate lie behind the new one; nobody knows here who wrote them, so they stay: remove them", plates.display()))
        }
        let tc = |f: i64| pn_engine::job::start_timecode(&plate, f, plate.rate).map(|(n, drop)| plate.rate.timecode(n, drop));
        let said = json!({
            "shot": shot, "clip": r["clip"], "timeline": format!("timeline:{}", seq.id), "plate_timeline": r["plate"],
            "frames": [FIRST, FIRST + frames - 1], "handles": r["handles"], "cut": [FIRST + r["cut"][0].as_i64().unwrap_or(0), FIRST + r["cut"][1].as_i64().unwrap_or(0)],
            "rate": plate.rate.to_string(), "size": [plate.width, plate.height], "timecode": [tc(0), tc(frames - 1)],
            "plate": format!("plate/{shot}_plate.####.exr"), "colour_space": PLATES.1, "ocio": "../config.ocio", "renders": "renders/",
        });
        crate::files::put(app, a, &dir.join(format!("{shot}.json")), serde_json::to_string_pretty(&said)?.as_bytes())?;
        rows.push(json!({"shot": shot, "clip": r["clip"], "frames": frames, "plate": name(0).with_file_name(format!("{shot}_plate.####.exr")), "renders": renders}));
    }
    // what comes back is placed by itself: the renders are there now
    pn_engine::watched::shots(&app.engine, &app.project(), true);
    Ok(json!({"folder": root, "format": "vfx", "colour_space": PLATES.1, "ocio": root.join("config.ocio"), "shots": rows, "pulled": pulled["timeline"]}).into())
}
/// Something came into the renders of a shot (`shot_folder`): the newest version of it is placed, as `return` does.
pub fn came(app: &App, renders: &Path) {
    let Some(dir) = renders.parent() else { return };
    let shot = file_name(&dir.to_string_lossy()).to_string();
    let said: Option<Value> = std::fs::read(dir.join(format!("{shot}.json"))).ok().and_then(|d| serde_json::from_slice(&d).ok());
    let Some(said) = said else { return };
    let args = json!({"op": "return", "paths": [renders], "clips": [said["clip"]], "timeline": said["timeline"]});
    match Args::new(args).and_then(|a| back(app, &Ctx::none(), &a)) {
        Ok(o) => logi!("vfx", "{}: {}", renders.display(), o.json["placed"]),
        Err(e) => logw!("vfx", "{}: {e:#}", renders.display()),
    }
}
