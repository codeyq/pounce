//! Multicam clips: making them from recordings, their angles, switching (live, by list, by who speaks), their sound and grades, flattening.
use super::sync::{Found, How, METHODS, Sync, clock_times, code, length, place_all, recorded_at};
use super::*;
use pn_audio::analysis::switch;
use pn_model::edit as ed;
use pn_model::edit::{Angle, MulticamSpec, Recording, Switch};
use std::sync::Arc;
mod gaps;
mod originals;

const SOUNDS: &[&str] = &["locked", "follow", "mix", "tracks", "adaptive"];
pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "multicam", title: "Multicam", zh: "多机位", core: false, ro: false, destr: false, idem: false,
            ops: &["create", "auto_group", "info", "set", "add_angle", "remove_angle", "resync", "switch", "auto_switch", "audio", "grade", "flatten", "join", "split_gaps", "from_timeline", "originals", "use_originals"],
            desc: "op=create(media, method: see media_sync, offsets?, name?, names=camera|file|reel|number, angles?:[{name, media:[..]}], sound=locked|follow|mix|tracks|adaptive, sound_angle?, place?=true) puts recordings on one clock and makes a multicam timeline; recordings of one camera that do not overlap share an angle; what does not match is left out and named ; auto_group(media? default all, by=overlap|camera|scene|folder|bin, min=2) finds which recordings belong together by timecode or recording date and makes a multicam clip of each group (dry_run lists the groups) ; info(timeline|clip) angles with names, recordings, drift, users ; set(timeline|clip, angle, name?, enabled?, shift? seconds, to? place) ; add_angle(timeline|clip, media, method, name?) ; remove_angle(timeline|clip, angle) ; resync(timeline|clip, method) measures again and moves the angles ; switch(clip, angle, at=playhead, cut=true, av=auto|video|audio|both) or switch(clip, cuts:[{at, angle}]) as one step: from each time on the angle is shown up to the next cut there; av=auto: the sound follows when the multicam clip says so ; auto_switch(clip, rules:{min_shot 2, max_shot 12, reaction 2.5, lead 0.2, opening 0, wide:[angles], lips true}, from?, to?) shows who speaks, by the levels of the angles' sound and (lips) by the mouths in their pictures: where a picture shows one face, the mouth that moves speaks when the microphones do not tell, and one that rests does not; of a picture with no face, several, or one that is turned away the sound alone decides, and that is said (lips in the result); dry_run returns the cuts ; audio(clip|clips, mode, angle?): locked is one angle all the time (the reference, angle), follow the angle that is seen, mix all of them together, tracks one angle with every track that it recorded on a track of its own, adaptive one angle with all recorded channels as the channels of one sound (on a track of 3 or more channels each stays by itself) ; grade(clips, per=over|replace|angle) how their own grade meets that of their angle: over (default) is made on the angle as it is graded, replace stands in its place (and starts as a copy of it), angle sets the own grade aside; both are kept ; flatten(clips) replaces them by the recordings they show ; join(timeline?, clip) removes cuts between the same angle ; split_gaps(timeline|clip, gap? seconds, default 1) makes a multicam timeline of every stretch of recordings that a gap of that length, in which no angle recorded, keeps apart: from 0, its timecode where the stretch begins, the angles that recorded in it in their order; the original stays ; from_timeline(timeline? | clip, name?) a copy of a timeline as a multicam timeline: every video track with something on it an angle, with the sound linked to its pictures; sound of no picture an angle of each track; times stay. A compound clip (clip) shows the copy of its timeline instead, at angle 0 ; originals(timeline|clip, paths, shift?) finds what the cameras recorded on their own cards (folders or files) by timecode, and to the frame by what they heard, else by how their pictures move (by; where neither tells, timecode alone: shift in seconds corrects it), and links each to the angle whose pictures it holds: a take, noted \"camera original\", of the clips of that angle where it covers them (they are cut where it begins or ends inside); not_linked says why a movie is not ; use_originals(timeline|clip, on=true) shows the camera originals in every angle that has them, as one step, or (on=false) the recordings of the switcher again. Angles count from 0, or are named.",
            schema: || obj(json!({"media": strs("media ids"), "angles": objs("Angles by hand: {name, media:[ids]}."), "method": en(METHODS, "How recordings are put on one clock (default auto)."), "offsets": nums("method=offset: seconds, in the order of media."), "marker": st("method=marker: the name of the marker that counts."), "distances": nums("Metres from each microphone to the event."), "reference": st("Media whose clock counts."), "max_offset": num("Largest offset searched, seconds."), "least": num("Least confidence (default 0.5)."), "names": en(&["camera", "file", "reel", "number"], "What angles are called."), "name": st("Name."), "sound": en(SOUNDS, "What is heard (default locked)."), "sound_angle": any("The angle that is heard."), "place": boolean("Append it to the active timeline."), "bin": st("Bin for the originals (made when missing)."), "by": en(&["overlap", "camera", "scene", "folder", "bin"], "auto_group: what keeps groups apart besides time."), "min": int("auto_group: least number of angles."), "timeline": st("Multicam timeline (info, set, ...); for clips: the timeline they are on."), "multicam": st("Multicam timeline."), "clip": st("Multicam clip."), "clips": clips_s(), "angle": any("Angle from 0, or its name."), "enabled": boolean("In the grid and the mix."), "shift": num("Seconds, positive = later."), "to": any("set: new place of the angle; auto_switch: end time."), "from": time_s(), "at": time_s(), "cut": boolean("false: the whole clip changes."), "cuts": objs("{at, angle}"), "av": en(&["auto", "video", "audio", "both"], "What changes."), "pass": st("Presses with the same word join into one undo step (live switching)."), "rules": free("Rules of auto_switch."), "mode": en(SOUNDS, "Sound."), "per": en(&["over", "replace", "angle"], "Grade."), "gap": num("split_gaps: seconds without a recording that part two multicam clips (default 1)."), "paths": strs("originals: folders or files of the cameras' own recordings."), "on": boolean("use_originals: the camera originals (default), or false: the switcher's recordings.")})), run }.into(),
    ]
}
fn any(d: &str) -> Value {
    json!({"type": ["integer", "string"], "description": d})
}
/// "timeline:3" of a multicam timeline, or the one a clip shows. The timeline the clip is on too.
pub(super) fn target(app: &App, a: &Args) -> Result<(SequenceRef, Option<(SequenceRef, ClipRef)>)> {
    let p = app.project();
    if a.get("clip").is_some() {
        let seq = app.seq(a)?;
        let id = a.clip("clip", app, &seq)?;
        let c = seq.clip(id).cloned().with_context(|| format!("no clip:{id}"))?;
        ensure!(c.is_nested(), "'{}' is not a multicam clip", c.name);
        let s = p.seq(c.sequence).filter(|s| s.multicam).with_context(|| format!("'{}' is not a multicam clip", c.name))?.clone();
        return Ok((s, Some((seq, c))));
    }
    // the one that is meant, where there is only one
    if a.get("multicam").is_none() && a.get("timeline").is_none() && let Ok(seq) = app.seq(a) {
        let at = a.time("at", app, &seq)?;
        let mut l = seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.is_nested() && p.seq(c.sequence).is_some_and(|s| s.multicam) && at.is_none_or(|t| c.start <= t && t < c.end()));
        if let (Some(c), None) = (l.next(), l.next()) {
            let s = p.seq(c.sequence).context("timeline")?.clone();
            return Ok((s, Some((seq.clone(), c.clone()))));
        }
    }
    let key = if a.get("multicam").is_some() { "multicam" } else { "timeline" };
    let v = a.get(key).context("'clip' or 'multicam' (a multicam timeline) is required")?;
    let s = match id_of(v) {
        Some(id) => p.seq(id).cloned().with_context(|| format!("no timeline:{id}"))?,
        None => p.sequences.glances().find(|s| Some(s.name.as_str()) == v.as_str()).and_then(|g| p.seq(g.id)).cloned().with_context(|| format!("no timeline named {v}"))?,
    };
    ensure!(s.multicam, "'{}' is not a multicam timeline", s.name);
    Ok((s, None))
}
pub(super) fn angle_of(v: &Value, s: &Sequence) -> Result<usize> {
    let n = ed::angles(s);
    if let Some(i) = v.as_u64().or_else(|| v.as_str().and_then(|t| t.trim().parse().ok())) {
        ensure!((i as usize) < n, "'{}' has no angle {i}: it has {n}, counted from 0", s.name);
        return Ok(i as usize);
    }
    let name = v.as_str().with_context(|| format!("{v} is not an angle: use its number from 0, or its name"))?;
    (0..n).find(|i| ed::angle_name(s, *i).eq_ignore_ascii_case(name)).with_context(|| {
        format!("'{}' has no angle '{name}'. Angles: {}", s.name, (0..n).map(|i| format!("{i} {}", ed::angle_name(s, i))).collect::<Vec<_>>().join(", "))
    })
}
fn need_angle(a: &Args, s: &Sequence) -> Result<usize> {
    angle_of(a.get("angle").context("angle is required (from 0, or its name)")?, s)
}
fn sound_mode(s: Option<&str>) -> AngleSound {
    match s {
        Some("follow") => AngleSound::Follow,
        Some("mix") => AngleSound::Mix,
        Some("tracks") => AngleSound::Tracks,
        Some("adaptive") => AngleSound::Adaptive,
        _ => AngleSound::Locked,
    }
}
fn tl(i: Id) -> String {
    format!("timeline:{i}")
}
/// What an angle is called after.
fn named(m: &MediaItem, by: &str, i: usize) -> String {
    let file = || file_stem(&m.name).to_string();
    match by {
        "file" => file(),
        "reel" if !m.info.reel.is_empty() => m.info.reel.clone(),
        "number" => format!("{}", i + 1),
        _ => match m.info.camera() {
            "" => file(),
            c => c.to_string(),
        },
    }
}
/// Who recorded it: what tells two cameras of a kind apart, as far as the file says.
fn device(m: &MediaItem) -> String {
    let k = |k: &str| m.info.meta.get(k).map(String::as_str).unwrap_or("");
    let camera = format!("{}/{}/{}", k("camera.make"), m.info.camera(), k("camera.serial"));
    if camera == "//" { String::new() } else { camera }
}
/// Recordings of one device that do not overlap become one angle, in the order of the first of each.
fn group_angles(p: &Project, found: &[Found], names: &str) -> Vec<Angle> {
    let mut out: Vec<(Angle, String, Vec<(Time, Time)>)> = vec![];
    for f in found {
        let Some(m) = p.media_item(f.media) else { continue };
        let span = (f.at, f.at + Time::from_secs(length(m).secs() / f.speed));
        let (who, r) = (device(m), Recording { media: f.media, at: f.at, speed: f.speed });
        // a frame of overlap is how files of one take are cut
        let slack = Time::SECOND / 20;
        let free = |spans: &[(Time, Time)]| spans.iter().all(|s| span.0 + slack >= s.1 || span.1 <= s.0 + slack);
        let kind = |a: &Angle| a.recordings.first().and_then(|r| p.media_item(r.media)).is_some_and(|x| x.info.has_video() == m.info.has_video());
        match out.iter_mut().find(|x| !who.is_empty() && x.1 == who && kind(&x.0) && free(&x.2)) {
            Some(x) => {
                x.0.recordings.push(r);
                x.2.push(span);
            }
            None => out.push((Angle { name: named(m, names, out.len()), recordings: vec![r] }, who, vec![span])),
        }
    }
    let mut angles: Vec<Angle> = out.into_iter().map(|x| x.0).collect();
    // pictures first: the keys 1 to 9 are for them
    angles.sort_by_key(|a| a.recordings.iter().all(|r| p.media_item(r.media).is_some_and(|m| !m.info.has_video())));
    for i in 0..angles.len() {
        let same = angles[..i].iter().filter(|x| x.name == angles[i].name || x.name.strip_suffix(|c: char| c.is_ascii_digit()).map(str::trim_end) == Some(angles[i].name.as_str())).count();
        if same > 0 {
            angles[i].name = format!("{} {}", angles[i].name, same + 1);
        }
    }
    angles
}
/// The media of an angle by hand; what names none is refused.
fn media_of_angle(v: &Value) -> Result<Vec<Id>> {
    let l = v["media"].as_array().cloned().or_else(|| v.get("media").map(|m| vec![m.clone()])).unwrap_or_default();
    Args::new(json!({"media": l}))?.ids("media", "media")
}
/// The angles of a call: by hand, or by device.
fn angles_of(a: &Args, p: &Project, s: &Sync, names: &str) -> Result<Vec<Angle>> {
    let by_hand = a.list("angles");
    if by_hand.is_empty() {
        return Ok(group_angles(p, &s.found, names));
    }
    let mut out = vec![];
    for (i, v) in by_hand.iter().enumerate() {
        let ids = media_of_angle(v)?;
        ensure!(!ids.is_empty(), "angles[{i}] needs media");
        let recordings: Vec<Recording> =
            ids.iter().filter_map(|m| s.of(*m)).map(|f| Recording { media: f.media, at: f.at, speed: f.speed }).collect();
        if recordings.is_empty() {
            continue;
        }
        let first = p.media_item(recordings[0].media).map_or(String::new(), |m| named(m, names, i));
        out.push(Angle { name: v["name"].as_str().map_or(first, str::to_string), recordings });
    }
    Ok(out)
}
fn listed_media(a: &Args) -> Result<Vec<Id>> {
    let mut ids: Vec<Id> = a.ids("media", "media")?;
    for v in a.list("angles") {
        ids.extend(media_of_angle(&v)?);
    }
    let mut seen = std::collections::HashSet::new();
    ids.retain(|i| seen.insert(*i));
    Ok(ids)
}
/// The timecode of what begins first.
fn first_code(p: &Project, s: &Sync) -> Option<(i64, FrameRate, bool)> {
    code(p.media_item(s.found.iter().min_by_key(|f| f.at)?.media)?).map(|c| c.shown())
}
fn spec(a: &Args, p: &Project, s: &Sync, name: String) -> MulticamSpec {
    MulticamSpec { name, sound: sound_mode(a.str("sound")), timecode: first_code(p, s), ..Default::default() }
}
/// Pulls every recording to 0 or later (the timeline begins with the earliest).
fn describe(p: &Project, s: &Sequence) -> Value {
    let angles: Vec<Value> = (0..ed::angles(s))
        .map(|i| {
            let list = |k: TrackKind| s.list(k).get(i).map_or(vec![], |t| t.clips.clone());
            let (v, snd) = (list(TrackKind::Video), list(TrackKind::Audio));
            let one = |c: &ClipRef| {
                let mut o = json!({"media": mid(c.media), "name": c.name, "from_s": c.start.secs(), "to_s": c.end().secs(), "at_s": ((c.start.secs() - c.src_in.secs() / c.speed) * 1e7).round() / 1e7});
                if c.speed != 1.0 {
                    o["drift_ppm"] = json!(((1.0 / c.speed - 1.0) * 1e8).round() / 100.0);
                }
                o
            };
            let users = ed::angle_users(p, s.id, i).len();
            json!({"angle": i, "name": ed::angle_name(s, i), "enabled": !s.list(TrackKind::Video).get(i).or(s.audio.get(i)).is_some_and(|t| t.muted), "picture": !v.is_empty(), "sound": !snd.is_empty(), "sound_tracks": ed::recorded_tracks(p, s, i), "recordings": if v.is_empty() { &snd } else { &v }.iter().map(one).collect::<Vec<_>>(), "shown_by": users})
        })
        .collect();
    let sound = serde_json::to_value(s.angle_sound).unwrap_or(Value::Null);
    json!({"timeline": tl(s.id), "name": s.name, "rate": s.rate.to_string(), "duration_s": s.duration().secs(), "sound": sound, "sound_angle": s.sound_angle, "angles": angles})
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "create" => create(app, c, a),
        "auto_group" => auto_group(app, c, a),
        "info" => Ok(describe(&app.project(), &target(app, a)?.0).into()),
        "set" => set(app, a),
        "add_angle" => add(app, c, a),
        "remove_angle" => {
            let (s, _) = target(app, a)?;
            let i = need_angle(a, &s)?;
            let (_, info) = app.mutate(a, "Remove angle", |p| ed::remove_angle(p, s.id, i))?;
            Ok(info.into())
        }
        "resync" => resync(app, c, a),
        "split_gaps" => gaps::split(app, a),
        "from_timeline" => gaps::from_timeline(app, a),
        "originals" => originals::link(app, c, a),
        "use_originals" => originals::use_(app, a),
        "switch" => switch_(app, a),
        "auto_switch" => auto_switch(app, c, a),
        "audio" => audio(app, a),
        "grade" => {
            let seq = app.seq(a)?;
            let v = clips_of(app, a, &seq)?;
            let how = match a.need("per")? {
                "angle" => ed::Graded::Angle,
                "replace" => ed::Graded::Replace,
                _ => ed::Graded::Over,
            };
            let (_, info) = app.mutate(a, "Grade of the angle", |p| ed::set_angle_grade(p, seq.id, &v, how))?;
            Ok(info.into())
        }
        "flatten" => {
            let seq = app.seq(a)?;
            let v = clips_of(app, a, &seq)?;
            let (r, info) = app.mutate(a, "Flatten multicam", |p| ed::flatten(p, seq.id, &v))?;
            Ok(with(info, json!({"clips": r.into_iter().map(cid).collect::<Vec<_>>()})).into())
        }
        _ => {
            let seq = app.seq(a)?;
            let v = clips_of(app, a, &seq)?;
            // of every multicam clip that was named
            let mut of: Vec<Id> = vec![];
            for c in v.iter().filter_map(|i| seq.clip(*i)) {
                ensure!(c.kind == ClipKind::Multicam, "clip:{} '{}' is not a multicam clip", c.id, c.name);
                if !of.contains(&c.sequence) {
                    of.push(c.sequence)
                }
            }
            let (n, info) = app.mutate(a, "Join angles", |p| of.iter().try_fold(0, |n, mc| Ok(n + ed::join_angles(p, seq.id, *mc)?)))?;
            Ok(with(info, json!({"joined": n})).into())
        }
    }
}
fn clips_of(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<Id>> {
    if a.get("clips").is_some() { a.need_clips("clips", app, seq) } else { Ok(vec![a.clip("clip", app, seq)?]) }
}
fn create(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let ids = listed_media(a)?;
    ensure!(!ids.is_empty(), "media is required (media:7, ...)");
    let s = place_all(app, c, &p, &ids, &How::of(a, a.opt_id("reference")?)?)?;
    let names = a.str("names").unwrap_or("camera");
    let angles = angles_of(a, &p, &s, names)?;
    ensure!(
        angles.len() > 1 || ids.len() == 1 || !a.list("angles").is_empty() && s.unmatched.is_empty(),
        "nothing to put together: {}",
        s.unmatched.iter().map(|(m, w)| format!("{} ({w})", p.media_item(*m).map_or("", |m| m.name.as_str()))).collect::<Vec<_>>().join(", ")
    );
    let name = a.str("name").map_or_else(|| p.media_item(ids[0]).map_or(String::new(), |m| file_stem(&m.name).to_string()), str::to_string);
    let mut spec = spec(a, &p, &s, name);
    if let Some(v) = a.get("sound_angle") {
        let i = v.as_u64().map(|i| i as usize).or_else(|| angles.iter().position(|x| Some(x.name.as_str()) == v.as_str()));
        spec.sound_angle = i.filter(|i| *i < angles.len()).with_context(|| format!("no angle {v}. Angles: {}", angles.iter().map(|x| x.name.clone()).collect::<Vec<_>>().join(", ")))? as u32;
    } else if let Some(i) = angles.iter().position(|x| x.recordings.iter().all(|r| p.media_item(r.media).is_some_and(|m| !m.info.has_video()))) {
        // a recorder is there to be heard
        spec.sound_angle = i as u32;
    }
    let seq = a.bool("place").unwrap_or(false).then(|| app.seq(a)).transpose()?;
    let ((id, placed), info) = app.mutate(a, "Make multicam clip", |p| {
        let id = ed::make_multicam_of(p, &angles, &spec)?;
        if let Some(b) = a.str("bin") {
            let bin = bin_of(p, b)?;
            for f in &s.found {
                p.media_mut(f.media)?.bin = bin;
            }
        }
        let placed = match &seq {
            Some(q) => {
                let src = ed::SourceSpec { kind: ClipKind::Multicam, sequence: id, ..Default::default() };
                let x = ed::place(p, q.id, &src, ed::PlaceMode::Append, Time::ZERO, None, None, None)?;
                json!({"video": x.video.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "audio": x.audio.iter().map(|i| cid(*i)).collect::<Vec<_>>()})
            }
            None => Value::Null,
        };
        Ok((id, placed))
    })?;
    let mut o = with(info, json!({"timeline": tl(id), "sync": s.json(&p)}));
    o["angles"] = json!(angles.iter().enumerate().map(|(i, x)| json!({"angle": i, "name": x.name, "media": x.recordings.iter().map(|r| mid(r.media)).collect::<Vec<_>>()})).collect::<Vec<_>>());
    if !placed.is_null() {
        o["placed"] = placed;
    }
    for (m, why) in &s.unmatched {
        warn(&mut o, Some(format!("{} was left out: {why}", p.media_item(*m).map_or("", |m| m.name.as_str()))));
    }
    Ok(o.into())
}
fn bin_of(p: &mut Project, name: &str) -> Result<Id> {
    if parse_id(name).is_some() {
        return super::media::place_of(p, &json!(name));
    }
    if let Some(b) = p.bins.iter().find(|b| b.name == name && b.query.is_empty() && !b.trash) {
        return Ok(b.id);
    }
    let id = p.new_id();
    p.bins.push(Bin { id, name: name.into(), ..Default::default() });
    Ok(id)
}
/// Media that were recorded together: what they say about themselves (scene, folder, bin) equal, and time in common with some of the others.
fn auto_group(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let mut ids: Vec<Id> = a.ids("media", "media")?;
    let quiet = p.quiet_bins();
    if ids.is_empty() {
        ids = p.media.values().filter(|m| !quiet.contains(&m.bin) && !m.info.is_still() && (m.info.has_video() || m.info.has_audio())).map(|m| m.id).collect();
    }
    let by = a.str("by").unwrap_or("overlap");
    let min = a.u32("min").unwrap_or(2) as usize;
    let items: Vec<Arc<MediaItem>> = ids.iter().map(|i| p.media_item(*i).cloned().with_context(|| format!("no media:{i}"))).collect::<Result<_>>()?;
    let key = |m: &MediaItem| match by {
        "folder" => std::path::Path::new(&m.path).parent().map_or(String::new(), |x| x.to_string_lossy().into_owned()),
        "bin" => m.bin.to_string(),
        // what was written, else what the slate or the file says
        "camera" | "scene" => m.field(by).to_string(),
        _ => String::new(),
    };
    let mut groups: Vec<Vec<Found>> = vec![];
    let mut alone: Vec<(Id, String)> = vec![];
    let mut keys: Vec<String> = items.iter().map(|m| key(m)).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        let of: Vec<&Arc<MediaItem>> = items.iter().filter(|m| key(m) == k).collect();
        if matches!(by, "scene" | "camera") && k.is_empty() {
            let why = if by == "scene" { "it says no scene" } else { "it names no camera" };
            alone.extend(of.iter().map(|m| (m.id, why.to_string())));
            continue;
        }
        // one clock: timecode where there is one, else the date of the recording; not compared with each other
        let coded: Vec<(&Arc<MediaItem>, super::sync::Code)> = of.iter().filter_map(|m| code(m).map(|c| (*m, c))).collect();
        let (t, _) = clock_times(&coded.iter().map(|x| &x.1).collect::<Vec<_>>());
        let by_code: Vec<(Found, Time)> = coded.iter().zip(t).map(|((m, _), at)| (found(m, at, "timecode", 0.9), at + length(m))).collect();
        let by_date: Vec<(Found, Time)> = of
            .iter()
            .filter(|m| code(m).is_none())
            .filter_map(|m| {
                let at = Time::from_secs(recorded_at(m)? % (86400.0 * 400.0));
                Some((found(m, at, "date", 0.4), at + length(m)))
            })
            .collect();
        alone.extend(of.iter().filter(|m| code(m).is_none() && recorded_at(m).is_none()).map(|m| (m.id, "it has neither timecode nor a date".to_string())));
        for mut list in [by_code, by_date] {
            // what overlaps, directly or through others
            list.sort_by_key(|x| (x.0.at, x.0.media));
            let mut now: Vec<Found> = vec![];
            let mut end = Time::ZERO;
            for (f, to) in list {
                if !now.is_empty() && f.at >= end {
                    groups.push(std::mem::take(&mut now));
                }
                end = if now.is_empty() { to } else { end.max(to) };
                now.push(f);
            }
            if !now.is_empty() {
                groups.push(now);
            }
        }
    }
    let names = a.str("names").unwrap_or("camera");
    let mut made: Vec<(Vec<Angle>, Vec<Found>)> = vec![];
    for g in groups {
        let first = g.iter().map(|f| f.at).min().unwrap_or_default();
        let g: Vec<Found> = g.into_iter().map(|f| Found { at: f.at - first, ..f }).collect();
        let angles = group_angles(&p, &g, names);
        if angles.len() < min {
            alone.extend(g.iter().map(|f| (f.media, "nothing else was recorded at the same time".to_string())));
            continue;
        }
        made.push((angles, g));
    }
    let name = |g: &[Found], i: usize| {
        let scene = p.media_item(g[0].media).map(|m| m.field("scene").to_string()).filter(|s| !s.is_empty());
        scene.map_or_else(|| format!("Multicam {}", i + 1), |s| format!("Scene {s}"))
    };
    let show = |angles: &[Angle]| angles.iter().map(|x| json!({"name": x.name, "media": x.recordings.iter().map(|r| mid(r.media)).collect::<Vec<_>>()})).collect::<Vec<_>>();
    let un: Vec<Value> = alone.iter().map(|(m, w)| json!({"media": mid(*m), "name": p.media_item(*m).map_or("", |m| m.name.as_str()), "why": w})).collect();
    if made.is_empty() {
        return Ok(json!({"groups": [], "ungrouped": un}).into());
    }
    let (made_ids, info) = app.mutate(a, "Make multicam clips", |p| {
        made.iter()
            .enumerate()
            .map(|(i, (angles, g))| {
                let s = Sync { found: g.clone(), ..Default::default() };
                let spec = spec(a, p, &s, name(g, i));
                ed::make_multicam_of(p, angles, &spec)
            })
            .collect::<Result<Vec<Id>>>()
    })?;
    let groups: Vec<Value> = made
        .iter()
        .zip(&made_ids)
        .enumerate()
        .map(|(i, ((angles, g), id))| json!({"timeline": tl(*id), "name": name(g, i), "method": g[0].method, "angles": show(angles)}))
        .collect();
    Ok(with(info, json!({"groups": groups, "ungrouped": un})).into())
}
fn found(m: &MediaItem, at: Time, method: &'static str, confidence: f32) -> Found {
    Found { media: m.id, at, speed: 1.0, method, confidence, evidence: Value::Null }
}
fn set(app: &App, a: &Args) -> Result<Out> {
    let (s, _) = target(app, a)?;
    let i = need_angle(a, &s)?;
    let to = a.get("to").map(|v| angle_of(v, &s)).transpose()?;
    let shift = a.f64("shift").map(Time::from_secs);
    let (name, enabled) = (a.str("name"), a.bool("enabled"));
    ensure!(to.is_some() || shift.is_some() || name.is_some() || enabled.is_some(), "nothing to set: name, enabled, shift or to");
    let (_, info) = app.mutate(a, "Edit angle", |p| {
        if let Some(n) = name {
            ed::rename_angle(p, s.id, i, n)?;
        }
        if let Some(on) = enabled {
            ed::enable_angle(p, s.id, i, on)?;
        }
        if let Some(by) = shift {
            ed::shift_angle(p, s.id, i, by)?;
        }
        if let Some(to) = to {
            ed::move_angle(p, s.id, i, to)?;
        }
        Ok(())
    })?;
    Ok(with(info, json!({"angles": describe(&app.project(), &app.project().seq(s.id).cloned().unwrap_or(s))["angles"]})).into())
}
/// The recordings of an angle with their place on the timeline's clock.
fn recordings(s: &Sequence) -> Vec<(usize, TrackKind, ClipRef, Time)> {
    let mut out = vec![];
    for i in 0..ed::angles(s) {
        for k in [TrackKind::Video, TrackKind::Audio] {
            for c in s.list(k).get(i).into_iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media) {
                out.push((i, k, c.clone(), c.start - Time::from_secs(c.src_in.secs() / c.speed)));
            }
        }
    }
    out
}
/// A recording of the timeline that a new one can be compared with: the longest one with sound.
fn anchor(p: &Project, s: &Sequence) -> Option<(Id, Time)> {
    recordings(s)
        .into_iter()
        .max_by_key(|(i, k, c, _)| (p.media_item(c.media).is_some_and(|m| m.info.has_audio()), *k == TrackKind::Audio, c.dur, std::cmp::Reverse(*i)))
        .map(|(_, _, c, at)| (c.media, at))
}
fn add(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let (s, _) = target(app, a)?;
    let ids: Vec<Id> = a.ids("media", "media")?;
    ensure!(!ids.is_empty(), "media is required");
    let how = How::of(a, None)?;
    let (base, at) = anchor(&p, &s).with_context(|| format!("'{}' has no recordings", s.name))?;
    let mut all = vec![base];
    all.extend(ids.iter().filter(|i| **i != base));
    let direct = matches!(how.method.as_str(), "offset" | "start");
    let sync = if direct { place_all(app, c, &p, &ids, &how)? } else { place_all(app, c, &p, &all, &How { reference: Some(base), ..how })? };
    let placed: Vec<Recording> = ids
        .iter()
        .filter_map(|i| sync.of(*i))
        .map(|f| Recording { media: f.media, at: if direct { f.at } else { f.at + at }, speed: f.speed })
        .collect();
    ensure!(!placed.is_empty(), "nothing matches '{}': {}", s.name, sync.unmatched.iter().map(|u| u.1.clone()).collect::<Vec<_>>().join(", "));
    let name = a.str("name").map_or_else(|| p.media_item(placed[0].media).map_or(String::new(), |m| named(m, a.str("names").unwrap_or("camera"), 0)), str::to_string);
    let (i, info) = app.mutate(a, "Add angle", |p| ed::add_angle(p, s.id, &Angle { name, recordings: placed }))?;
    Ok(with(info, json!({"angle": i, "sync": sync.json(&p)})).into())
}
fn resync(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let (s, _) = target(app, a)?;
    let rec = recordings(&s);
    let mut ids: Vec<Id> = vec![];
    rec.iter().for_each(|r| if !ids.contains(&r.2.media) { ids.push(r.2.media) });
    let reference = a.opt_id("reference")?.or(anchor(&p, &s).map(|x| x.0));
    let sync = place_all(app, c, &p, &ids, &How { reference, ..How::of(a, None)? })?;
    // the angle of the reference stays
    let zero = reference.and_then(|r| rec.iter().find(|x| x.2.media == r)).map(|x| x.3).unwrap_or_default();
    let mut moves: Vec<(usize, Time)> = vec![];
    for i in 0..ed::angles(&s) {
        let Some((_, _, c, at)) = rec.iter().find(|r| r.0 == i) else { continue };
        let Some(f) = sync.of(c.media) else { continue };
        let by = f.at + zero - *at;
        if by.abs() > Time::SECOND / 100_000 {
            moves.push((i, by));
        }
    }
    let (_, info) = app.mutate(a, "Synchronise angles", |p| {
        for (i, by) in &moves {
            ed::shift_angle(p, s.id, *i, *by)?;
        }
        Ok(())
    })?;
    Ok(with(info, json!({"moved": moves.iter().map(|(i, by)| json!({"angle": i, "by_s": by.secs()})).collect::<Vec<_>>(), "sync": sync.json(&p)})).into())
}
/// A clip that shows a multicam timeline as a whole has no angles to switch between: what makes it one is said.
pub(super) fn switchable(app: &App, seq: &Sequence, id: Id) -> Result<()> {
    if let Some(c) = seq.clip(id).filter(|c| c.kind == ClipKind::Compound) {
        ensure!(!app.project().seq(c.sequence).is_some_and(|q| q.multicam), "clip:{id} '{}' shows the multicam timeline:{} whole, as a compound: one that is placed as {{kind: multicam, timeline: timeline:{}}} can be switched", c.name, c.sequence, c.sequence);
    }
    Ok(())
}
/// `at` of a switch. Without a cut it names no place: one that is outside of the clip is a mistake.
pub(super) fn inside(app: &App, a: &Args, seq: &Sequence, id: Id, cut: bool) -> Result<Option<Time>> {
    let at = a.time("at", app, seq)?;
    if let (Some(t), false, Some(c)) = (at, cut, seq.clip(id)) {
        ensure!(c.contains(seq.rate.snap(t)), "{} is not inside clip:{id} ({} to {}); with cut=false the whole clip is switched, without at", tc(seq, t), tc(seq, c.start), tc(seq, c.end()));
    }
    Ok(at)
}
/// What is seen and heard of a multicam clip after a switch at a time (None: of the whole clip): the angles by their numbers and names, and that the sound
/// stays another one.
pub(super) fn shows(p: &Project, was: &Sequence, id: Id, t: Option<Time>) -> Value {
    let Some((s, (track, _, old))) = p.seq(was.id).zip(was.find(id)) else { return Value::Null };
    let t = t.map_or(old.start, |t| s.rate.snap(t));
    let Some(c) = s.track(track.id).and_then(|x| x.at(t)).map(|x| x.1) else { return Value::Null };
    let Some(q) = p.seq(c.sequence) else { return Value::Null };
    let one = |c: &Clip| json!({"clip": cid(c.id), "angle": c.angle, "name": ed::angle_name(q, c.angle as usize)});
    let at = |l: &[TrackRef]| l.iter().filter_map(|x| x.at(t)).map(|x| x.1).filter(|o| o.id == c.id || c.link != 0 && o.link == c.link).filter(|o| o.kind == ClipKind::Multicam && o.sequence == c.sequence).cloned().collect::<Vec<_>>();
    let (seen, heard) = (at(&s.video), at(&s.audio));
    let mut o = json!({"picture": seen.first().map(|c| one(c)), "sound": heard.iter().map(|c| one(c)).collect::<Vec<_>>()});
    if let (Some(v), Some(x), true) = (seen.first(), heard.first(), heard.len() == 1) {
        if v.angle != x.angle {
            let name = |c: &Clip| format!("angle {} '{}'", c.angle, ed::angle_name(q, c.angle as usize));
            o["note"] = json!(format!("the picture is {}, the sound stays {}: multicam(op=switch, av=both) or multicam(op=audio, mode=follow) takes it along", name(v), name(x)))
        }
    }
    o
}
fn switch_(app: &App, a: &Args) -> Result<Out> {
    let (s, on) = target(app, a)?;
    let (seq, clip) = on.context("clip is required: the multicam clip on a timeline")?;
    let cuts: Vec<(Time, u32)> = if a.get("cuts").is_some() {
        a.list("cuts")
            .iter()
            .map(|v| {
                let t = parse_time(v.get("at").context("every cut needs 'at'")?, app, &seq)?;
                Ok((t, angle_of(v.get("angle").context("every cut needs 'angle'")?, &s)? as u32))
            })
            .collect::<Result<_>>()?
    } else {
        vec![(a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq)), need_angle(a, &s)? as u32)]
    };
    let what = match a.str("av") {
        Some("video") => Switch::Picture,
        Some("audio") => Switch::Sound,
        Some("both") => Switch::Both,
        _ if s.angle_sound == AngleSound::Follow => Switch::Both,
        _ if seq.find(clip.id).is_some_and(|f| f.0.kind == TrackKind::Audio) => Switch::Sound,
        _ => Switch::Picture,
    };
    let cut = a.bool("cut").unwrap_or(true);
    switchable(app, &seq, clip.id)?;
    if a.get("cuts").is_none() {
        inside(app, a, &seq, clip.id, cut)?;
    }
    let key = a.str("pass").map(|x| format!("pass:{x}")).unwrap_or_default();
    let last = cuts.iter().map(|c| c.0).max();
    let (o, info) = app.mutate_key(a, "Switch angle", &key, |p| {
        let n = ed::switch_angles(p, seq.id, clip.id, &cuts, what, cut)?;
        // (of several the last one)
        Ok(with(json!({"changed": n}), shows(p, &seq, clip.id, if cut { last } else { None })))
    })?;
    Ok(with(info, o).into())
}
fn audio(app: &App, a: &Args) -> Result<Out> {
    let (s, on) = match a.get("clips") {
        None => target(app, a)?,
        Some(_) => {
            let seq = app.seq(a)?;
            let first = a.need_clips("clips", app, &seq)?[0];
            let c = seq.clip(first).cloned().context("clips")?;
            let s = app.project().seq(c.sequence).filter(|s| s.multicam).cloned().with_context(|| format!("'{}' is not a multicam clip", c.name))?;
            (s, Some((seq, c)))
        }
    };
    let mode = sound_mode(Some(a.str("mode").or(a.str("sound")).context("mode is required: locked, follow, mix, tracks or adaptive")?));
    let angle = a.get("angle").map(|v| angle_of(v, &s)).transpose()?.map(|i| i as u32);
    let (seq, clips) = match &on {
        None => (0, vec![]),
        Some((q, c)) if a.get("clips").is_none() => {
            // every clip of this multicam timeline that is linked with it, or is it
            (q.id, vec![c.id])
        }
        Some((q, _)) => (q.id, a.need_clips("clips", app, q)?),
    };
    let (n, info) = app.mutate(a, "Multicam sound", |p| ed::set_angle_sound(p, seq, s.id, &clips, mode, angle))?;
    Ok(with(info, json!({"changed": n})).into())
}
/// Cuts by who speaks. The sound of each angle is compared as it was recorded, faders do not count.
fn auto_switch(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let (s, on) = target(app, a)?;
    let (seq, clip) = on.context("clip is required: the multicam clip on a timeline")?;
    ensure!(seq.find(clip.id).is_some_and(|f| f.0.kind == TrackKind::Video), "name the picture of the multicam clip");
    let mut rules: switch::Rules = match a.get("rules") {
        None => Default::default(),
        Some(v) => {
            let mut v = v.clone();
            if let Some(w) = v.get("wide").cloned() {
                let l = w.as_array().cloned().unwrap_or(vec![w]);
                v["wide"] = json!(l.iter().map(|x| angle_of(x, &s)).collect::<Result<Vec<_>>>()?);
            }
            serde_json::from_value(v).context("rules: min_shot, max_shot, reaction, lead, opening (seconds), wide (angles) and lips (true: mouths are looked at)")?
        }
    };
    for (n, v, hi) in [("min_shot", rules.min_shot, 60.0), ("max_shot", rules.max_shot, 600.0), ("reaction", rules.reaction, 60.0), ("lead", rules.lead, 5.0), ("opening", rules.opening, 60.0)] {
        ensure!((0.0..=hi).contains(&v), "rules.{n} is {v}: use 0 to {hi} seconds");
    }
    // neighbours that came out of the same clip are one
    let t = seq.find(clip.id).context("clip")?.0;
    let i0 = t.index_of(clip.id).context("clip")?;
    let of = |c: &Clip| c.kind == ClipKind::Multicam && c.sequence == s.id && c.speed == 1.0 && !c.reverse && !c.freeze && c.remap.len() < 2;
    ensure!(of(&clip), "'{}' is retimed: set it to 100 % first", clip.name);
    let (mut lo, mut hi) = (i0, i0);
    let goes_on = |l: &Clip, r: &Clip| of(l) && of(r) && l.end() == r.start && (r.src_in - l.src_in - l.dur).abs() < Time(64);
    while lo > 0 && goes_on(&t.clips[lo - 1], &t.clips[lo]) {
        lo -= 1;
    }
    while hi + 1 < t.clips.len() && goes_on(&t.clips[hi], &t.clips[hi + 1]) {
        hi += 1;
    }
    let (mut from, mut to) = (t.clips[lo].start, t.clips[hi].end());
    let (x, y) = crate::there::range_in(app, a, &seq, (from, to), &format!("clip:{} {}", clip.id, clip.name))?;
    (from, to) = (x.unwrap_or(from), y.unwrap_or(to));
    ensure!(to > from, "there is nothing between from and to in '{}'", clip.name);
    let inner0 = t.clips[lo].src_in + (from - t.clips[lo].start);
    let n = ((to - from).secs() / switch::STEP).floor() as usize;
    ensure!(n >= 10, "'{}' is shorter than a second", clip.name);
    let angles = s.video.len();
    // levels of every angle that recorded sound
    let mut lv: Vec<Vec<f32>> = vec![];
    let mut whose: Vec<usize> = vec![];
    for (i, track) in s.audio.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        let listening = if rules.lips { 0.2 } else { 1.0 };
        (c.progress)(listening * i as f64 / s.audio.len().max(1) as f64, &format!("listening to {}", ed::angle_name(&s, i)));
        let mut mix = vec![-200.0f32; n];
        for x in track.clips.iter().filter(|x| x.kind == ClipKind::Media) {
            let Some(m) = p.media_item(x.media).filter(|m| m.info.has_audio()) else { continue };
            let src = super::sync::sound_of(app, m)?;
            let local = |t: f64| (inner0.secs() + t - x.start.secs()) * x.speed + x.src_in.secs();
            let got = switch::levels(&src, 48000, n, &local);
            for (k, v) in got.into_iter().enumerate() {
                let t = inner0.secs() + k as f64 * switch::STEP;
                if t >= x.start.secs() && t < x.end().secs() {
                    mix[k] = v;
                }
            }
        }
        if mix.iter().any(|v| *v > -200.0) {
            lv.push(mix);
            whose.push(i);
        }
    }
    ensure!(!lv.is_empty(), "switching by voice needs sound: no angle of '{}' has any", s.name);
    // an angle without a picture (a recorder) is heard, not shown
    let pictured = |i: usize| s.video.get(i).is_some_and(|t| !t.clips.is_empty() && !t.muted);
    let mut voices: Vec<switch::Voice> = switch::speakers(&lv)
        .into_iter()
        .map(|v| match v {
            switch::Voice::One(i) if pictured(whose[i]) => switch::Voice::One(whose[i]),
            switch::Voice::One(_) => switch::Voice::Several,
            v => v,
        })
        .collect();
    let mut seen = Value::Null;
    let mut said: Vec<String> = vec![];
    let mut faces = 0;
    if rules.lips {
        let heard = switch::speech(&lv);
        let l = mouths(&p, c, &s, inner0, &heard, &pictured)?;
        faces = l.iter().filter(|x| x.motion.iter().any(Option::is_some)).count();
        said = l.iter().filter_map(|x| x.why.as_ref().map(|w| format!("angle {} '{}': {w}; its sound alone decides", x.angle, ed::angle_name(&s, x.angle)))).collect();
        seen = l.iter().map(|x| json!({"angle": x.angle, "name": ed::angle_name(&s, x.angle), "seen_s": (x.seen * 10.0).round() / 10.0, "speaks_s": (x.motion.iter().zip(&heard).filter(|(m, h)| **h && m.is_some_and(|m| m > switch::MOVES)).count() as f64 * switch::STEP * 10.0).round() / 10.0, "not_told": x.why})).collect();
        let mut of: Vec<Vec<Option<f32>>> = vec![vec![None; n]; angles];
        l.into_iter().for_each(|x| of[x.angle] = x.motion);
        voices = switch::with_lips(&voices, &heard, &of);
    }
    ensure!(lv.len() > 1 || faces > 0, "switching by voice needs the sound of at least two angles, or faces that can be seen: '{}' has the sound of {}{}", s.name, lv.len(), said.iter().map(|x| format!("; {x}")).collect::<String>());
    // nobody named a wide shot: one whose microphone (almost) never had a voice of its own shows the room
    if a.get("rules").and_then(|r| r.get("wide")).is_none() {
        let spoken = |i: usize| voices.iter().filter(|v| **v == switch::Voice::One(i)).count();
        let most = (0..angles).map(spoken).max().unwrap_or(0);
        rules.wide = (0..angles).filter(|i| pictured(*i) && spoken(*i) * 7 < most).collect();
    }
    voices.iter_mut().filter(|v| matches!(v, switch::Voice::One(i) if rules.wide.contains(i))).for_each(|v| *v = switch::Voice::Several);
    let shows = |angle: usize, k: usize| pictured(angle) && ed::recording_at(&s, TrackKind::Video, angle, inner0 + Time::from_secs(k as f64 * switch::STEP)).is_some();
    let shots = switch::cut(&voices, angles, &rules, &shows);
    let list: Vec<(Time, u32)> = shots.iter().map(|x| (seq.rate.snap(from + Time::from_secs(x.at)).clamp(from, to - seq.rate.frame_dur()), x.angle as u32)).collect();
    let show: Vec<Value> = shots
        .iter()
        .zip(&list)
        .enumerate()
        .map(|(i, (x, (t, _)))| {
            let end = list.get(i + 1).map_or(to, |n| n.0);
            json!({"at": time_json(&seq, *t), "seconds": ((end - *t).secs() * 100.0).round() / 100.0, "angle": x.angle, "name": ed::angle_name(&s, x.angle), "why": x.why})
        })
        .collect();
    let mut seconds: std::collections::BTreeMap<usize, f64> = Default::default();
    voices.iter().for_each(|v| if let switch::Voice::One(i) = v { *seconds.entry(*i).or_default() += switch::STEP });
    let heard: Vec<Value> = seconds.iter().map(|(i, v)| json!({"angle": i, "name": ed::angle_name(&s, *i), "speaks_s": (v * 10.0).round() / 10.0})).collect();
    let what = if s.angle_sound == AngleSound::Follow { Switch::Both } else { Switch::Picture };
    let last = seq.clip(clip.id).map(|_| t.clips[hi].id).unwrap_or(clip.id);
    let end_angle = t.clips[hi].angle;
    let (changed, info) = app.mutate(a, "Switch by voice", |p| {
        // cuts inside the range go first: what is there now is replaced
        let mut all = list.clone();
        if to < t.clips[hi].end() {
            all.push((to, t.clips.iter().find(|x| x.contains(to)).map_or(end_angle, |x| x.angle)));
        }
        let mut n = 0;
        // ascending, so that every shot reaches to the next one over old cuts
        let starts: Vec<Time> = t.clips[lo..=hi].iter().map(|x| x.start).filter(|x| *x > from && *x < to).collect();
        for (k, (at, angle)) in all.iter().enumerate() {
            let until = all.get(k + 1).map_or(to, |x| x.0);
            let mut pieces: Vec<(Time, u32)> = vec![(*at, *angle)];
            if *at < to {
                pieces.extend(starts.iter().filter(|x| **x > *at && **x < until).map(|x| (*x, *angle)));
            }
            n += ed::switch_angles(p, seq.id, last, &pieces, what, true)?;
        }
        ed::join_angles(p, seq.id, s.id)?;
        Ok(n)
    })?;
    let mut o = with(info, json!({"cuts": show, "voices": heard, "wide": rules.wide, "changed": changed}));
    if !seen.is_null() {
        o["lips"] = seen
    }
    said.into_iter().for_each(|w| warn(&mut o, Some(w)));
    Ok(o.into())
}
/// The mouth of the one face that the picture of an angle shows.
struct Mouth {
    angle: usize,
    /// How much it moves at every step; None: it cannot be told.
    motion: Vec<Option<f32>>,
    /// Seconds in which one face was seen.
    seen: f64,
    /// Why nothing can be told of it.
    why: Option<String>,
}
/// Looks at the pictures of the angles where somebody speaks.
fn mouths(p: &ProjectRef, c: &Ctx, s: &Sequence, inner0: Time, heard: &[bool], pictured: &dyn Fn(usize) -> bool) -> Result<Vec<Mouth>> {
    use pn_vision::lips::{Seen, WINDOW, motion};
    let n = heard.len();
    // stretches of speech, with what is looked at around them
    let mut parts: Vec<(f64, f64)> = vec![];
    for k in (0..n).filter(|k| heard[*k]) {
        let (a, b) = ((k as f64 * switch::STEP - WINDOW).max(0.0), (k + 1) as f64 * switch::STEP + WINDOW);
        match parts.last_mut() {
            Some(x) if a <= x.1 => x.1 = b,
            _ => parts.push((a, b)),
        }
    }
    let list: Vec<usize> = (0..s.video.len()).filter(|i| pictured(*i)).collect();
    let mut out = vec![];
    for (done, angle) in list.iter().enumerate() {
        let share = 0.8 / list.len() as f64;
        let name = ed::angle_name(s, *angle);
        let (mut all, mut why): (Vec<(f64, Seen)>, Option<String>) = (vec![], None);
        for x in s.video[*angle].clips.iter().filter(|x| x.kind == ClipKind::Media) {
            ensure!(!(c.cancelled)(), "cancelled");
            let (from, to) = (x.start.secs() - inner0.secs(), x.end().secs() - inner0.secs());
            let own: Vec<(f64, f64)> = parts.iter().map(|q| (q.0.max(from), q.1.min(to))).filter(|q| q.1 > q.0).collect();
            let source = |t: f64| (inner0.secs() + t - x.start.secs()) * x.speed + x.src_in.secs();
            let Some(m) = p.media_item(x.media).filter(|_| !own.is_empty()) else { continue };
            let spans: Vec<(Time, Time)> = own.iter().map(|q| (Time::from_secs(source(q.0)), Time::from_secs(source(q.1)))).collect();
            let ctl = pn_vision::frames::Ctl { progress: &|f| (c.progress)(0.2 + share * (done as f64 + f), &format!("looking at {name}")), cancelled: &|| (c.cancelled)() };
            match super::vision::lips::seen(m, x.stream, &spans, &ctl) {
                Ok(v) => all.extend(v.into_iter().map(|(t, w)| ((t - x.src_in.secs()) / x.speed + x.start.secs() - inner0.secs(), w))),
                Err(e) => {
                    ensure!(!(c.cancelled)(), "cancelled");
                    why = Some(format!("its picture cannot be looked at ({e:#})"))
                }
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let v: Vec<Option<f32>> = (0..n).map(|k| if heard[k] { motion(&all, (k as f64 + 0.5) * switch::STEP) } else { None }).collect();
        let count = |f: &dyn Fn(&Seen) -> bool| all.iter().filter(|x| f(&x.1)).count();
        let told = v.iter().flatten().count();
        let speaks = heard.iter().filter(|h| **h).count();
        if why.is_none() && told * 2 < speaks {
            let (none, several, unclear) = (count(&|x| *x == Seen::Nobody), count(&|x| *x == Seen::Several), count(&|x| *x == Seen::Unclear));
            let most = none.max(several).max(unclear);
            why = Some(if all.is_empty() { "it has no picture where somebody speaks" } else if most == several { "its picture shows several faces that cannot be told apart" } else if most == unclear { "its face is turned away or too small to tell" } else { "its picture shows no face" }.to_string());
        }
        let step = if all.len() > 1 { parts.iter().map(|q| q.1 - q.0).sum::<f64>() / all.len() as f64 } else { 0.0 };
        out.push(Mouth { angle: *angle, motion: v, seen: count(&|x| matches!(x, Seen::One(_))) as f64 * step, why });
    }
    Ok(out)
}
