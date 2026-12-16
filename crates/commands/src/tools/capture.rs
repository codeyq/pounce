//! Recording the screen, windows, cameras, microphones and the sound of the system as a command.
use super::*;
use crate::doors::Door;
use crate::permit::{self, Thing};
use pn_engine::capture::{self, Phase, Plan};
use pn_media::VideoCodec;
use pn_media::capture as eye;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "capture", title: "Screen and camera recording", zh: "录屏与摄像头录制", core: false, ro: false, destr: false, idem: false, ops: &["state", "devices", "allow", "record", "stop", "cancel", "live_grade", "tether", "cards", "deck", "batch", "tape_out", "mark", "replay", "scan"],
            desc: "Records the screen, a window, cameras, a microphone and the sound of the system at once, each into a file of its own, in sync to the sample and to half a frame, into the bin Recordings or onto the timeline. Off until the person at this Mac has switched it on (Settings > Connections: capture); only the person begins a recording, never an agent. op=state (phase, seconds, frames, what came of the last one) ; devices what there is, and what macOS allows (nothing is opened, nobody is asked; windows are listed where the screen may be recorded) ; allow(what=screen|camera|microphone) the person is asked by macOS ; record(sources=[\"display:1\", \"window:12\", \"camera:...\", \"microphone\" or \"microphone:<device>\", \"system\"], to=bin|timeline, at=playhead, rate=30 (25, 29.97, 30, 50, 59.94, 60; cameras and capture sticks alone also 23.976, 24), format=1920x1080 (of cameras and sticks: op=devices lists their sizes and rates), timecode=clock (the time of day: drop frame at 29.97 and 59.94)|01:00:00:00 (of the first frame; 01:00:00;00 drop frame), codec=hevc|h264, name) ; stop ends it and takes it into the project: one undo step, the files stay ; cancel nothing of it is kept. Up to four pictures at once. The files lie beside the project in Recordings. live_grade(action=start, source=camera:<id>) a camera or a capture stick is the clip of a timeline Live grade as long as it goes on, graded like any clip; action=freeze(on) holds the picture ; snapshot puts a still of the moment on that timeline with the same grade ; lut(path) writes the grade of the clip as a LUT ; hear(device) the input that is named is heard (none is opened unnamed), on=false no more ; stop ends it, also when its timeline was undone ; state. Only the person begins it. tether(action): a camera on a cable (PTP) is used from here: start(source?, folder?, album? | new_album?, name?, preset?) connects it, what it takes comes into the album as photo(op=follow) says, called as name says, with the values of preset ; state its settings with their choices (shutter, aperture, iso, compensation, white_balance, focus, program), battery, how many pictures came ; set(setting, value) ; focus(steps: near below 0, far above; without steps the camera focuses by itself) ; live(on) what it sees is in the viewer (Sony cameras in the mode PC Remote) ; shoot takes a picture ; stop. Only the person connects it, shows what it sees and takes pictures. cards: plug-ins of capture cards (pounce_card.h) in the folder Capture Cards, and their inputs, which are sources like cameras (camera:card:...) ; cards(action=look) runs those that the person at this Mac allows (action=allow, refuse; id = its file). deck(source, action=play|stop|rewind|forward|cue|record, timecode) drives the deck or camera behind an input, end lets it go, state. batch(source, list=[{name, in, out, reel}] or path to a table, an ALE or an EDL, preroll, handles, codec, action=start) cues, plays and records every place of a tape, frame for frame, into files with its timecode and reel ; tape by tape where the list names several: it waits (does=tape, reel) until the person has put in the next one and said so (action=tape) ; stop ; state. Only the person does these. tape_out says what takes the place of a tape, which is not recorded. scan(clips, steady?, sound?, track?, advance?): film that a scanner wrote as pictures (Pounce drives no scanner; without clips it says the way round): steady (default true) holds the clips still by the holes along the film (stabilize mode=perforations; the scan has to show them), sound (default: where a track is found) reads the optical track beside the holes into a sound file under each clip, linked to it, the sound `advance` frames later than where it lies on the film (default 21 with holes along both edges, 35 mm; 26 with one row, 16 mm); a track of variable area is found by itself, else track: [left, right] in shares of the width says where it is; what was read (track, film, rows of a frame, samples a second, frames without holes) is in the answer. Replays of what several cameras recorded, or are still recording (a multicam timeline of files that grow): mark(multicam?, at?, back? seconds, name?) marks a moment on their clock, without at where they have come to ; replay(multicam?, marks?: markers or times (default: all that mark made), angles?: in order, before=4, after=2 seconds around it, speed=50 %, stinger?: media:7, a movie laid over each cut, transparent where it is, else transition=push|none|..., name=Replays) makes slow-motion clips of every angle, one after the other, at the end of that timeline. Nothing goes on air.",
            schema: || obj(with(json!({"sources": strs("What is recorded."), "to": en(&["bin", "timeline"], "Where it goes."), "at": time_s(), "rate": num("Frames per second."), "codec": en(&["hevc", "h264", "av1"], "Codec of the pictures."), "name": st("Name of the files; tether: with {name}, {date}, {time}, {camera}, {counter:4}; mark: of the mark; replay: of the timeline."), "format": st("Of cameras and capture sticks: width x height, one that op=devices lists."), "timecode": st("clock (time of day), or the time code of the first frame."), "what": en(&["screen", "camera", "microphone"], "allow."), "timeline": tl_s(), "action": en(&["start", "freeze", "snapshot", "lut", "hear", "stop", "state", "set", "focus", "live", "shoot", "look", "allow", "refuse", "play", "rewind", "forward", "cue", "record", "end", "tape"], "live_grade, tether, cards, deck, batch: what is done (default state)."), "id": st("cards allow, refuse: the plug-in."), "list": objs("batch: [{name, in, out, reel}], in and out as time codes."), "preroll": num("batch: seconds that the tape plays before (default 5)."), "handles": int("batch: frames more on each side."), "source": st("live_grade: camera:<id>; deck, batch: an input of cards; tether: the name of a camera (default the one that is connected)."), "setting": en(&pn_engine::tether::SETTINGS, "tether set."), "value": st("tether set: one of its choices, as state says them."), "steps": int("tether focus: steps to what is far, below 0 to what is near; without it by itself."), "folder": st("tether: where the pictures go."), "album": st("tether: the album that they come into."), "new_album": st("tether: the name of a new one."), "preset": free("tether: values of photo(op=edit) that every picture gets, e.g. {look, exposure}."), "on": boolean("live_grade freeze, hear, tether live: on or off."), "device": st("live_grade hear: the input device that is heard (audio_record op=devices); none without it."), "path": st("live_grade lut: the file (.cube); batch: the list."), "multicam": st("mark, replay: the multicam timeline (default: the one that is open, or the only one)."), "clip": st("mark, replay: a multicam clip instead."), "back": num("mark: so many seconds before where the cameras have come to."), "marks": json!({"type": "array", "items": {"type": ["string", "number"]}, "description": "replay: marker:12, names of markers, or times."}), "angles": json!({"type": "array", "items": {"type": ["string", "integer"]}, "description": "replay: which, in order (from 0, or names; default all)."}), "before": num("replay: seconds before the moment (4)."), "after": num("replay: seconds after it (2)."), "speed": num("replay: percent (50)."), "stinger": st("replay: media:7, a movie over each cut."), "transition": st("replay: in place of a stinger (push; none)."), "overwrite": boolean("Replace a file that is there.")}), json!({"clips": clips_s(), "steady": boolean("scan: hold the film still by its holes (default true)."), "sound": boolean("scan: the optical track becomes sound (default: where one is found)."), "track": json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "scan: where the optical track lies, [left, right] in shares of the width."}), "advance": int("scan: frames by which the sound lies ahead of its picture on the film (default 21 on 35 mm, 26 on 16 mm).")}))), run }.into(),
    ]
}
/// One of `rates` (those of cameras, or of screens: `capture::RATES`), with why where it is none.
fn rate(x: f64, rates: &[(i32, i32)]) -> Result<FrameRate> {
    rates
        .iter()
        .map(|r| FrameRate::new(r.0, r.1))
        .find(|r| (r.fps() - x).abs() < 0.01)
        .with_context(|| format!("rate: {}, not {x} (a screen from 25 on: below a picture could be farther than 20 ms from its sound)", rates.iter().map(|r| FrameRate::new(r.0, r.1).to_string()).collect::<Vec<_>>().join(", ")))
}
fn codec(a: &Args) -> VideoCodec {
    match a.str("codec").unwrap_or("hevc") {
        "h264" => VideoCodec::H264,
        "av1" => VideoCodec::Av1,
        _ => VideoCodec::Hevc,
    }
}
fn status(app: &App) -> Value {
    let s = app.engine.capture.status();
    json!({"phase": s.phase, "seconds": (s.seconds * 1e3).round() / 1e3, "sources": s.sources, "made": s.made.iter().map(|m| json!({"source": m.source, "path": m.path, "media": mid(m.media), "clip": if m.clip == 0 { Value::Null } else { json!(cid(m.clip)) }, "begins_s": m.begins, "seconds": m.seconds})).collect::<Vec<_>>(), "error": s.error, "lost": s.lost, "on": app.doors.open(Door::Capture)})
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let cap = &app.engine.capture;
    let dry = app.rehearsing(a);
    Ok(match a.op() {
        "state" => status(app),
        "tape_out" => {
            let s = app.seq(a)?;
            let tc = s.rate.timecode(s.rate.to_frame_round(s.start_tc), s.drop_frame);
            bail!("tape output is not supported: Pounce drives no deck. A master in a file begins with the timecode of the timeline, {tc}: render(op=add, start=false)")
        }
        "devices" => {
            let m = capture::sources(cap);
            let mics = match cap.fakes() {
                // (the stand-in that `live_grade action=hear` opens, under the name that it takes)
                Some(f) => f.microphone.iter().map(|_| json!({"uid": "stand-in", "name": "Stand-in", "channels": 2, "rate": 48000.0, "is_default": false, "latency": 0.0})).collect(),
                None if cap.silent() => vec![],
                None => pn_audio::device::input::inputs().into_iter().filter_map(|i| serde_json::to_value(i).ok()).collect::<Vec<Value>>(),
            };
            let fake = cap.fakes().is_some();
            json!({
                "on": app.doors.open(Door::Capture), "screens": m["screens"], "windows": m["windows"], "cameras": m["cameras"], "microphones": mics, "system": true,
                "allowed": {"screen": (fake || !cap.silent()) && permit::device_permission(app, Thing::Screen, fake) == "granted", "camera": permit::device_permission(app, Thing::Camera, fake), "microphone": permit::device_permission(app, Thing::Microphone, fake)}
            })
        }
        "allow" => {
            app.through(Door::Capture)?;
            ensure!(crate::doors::person(app, c), "macOS asks the person who sits at this Mac: in the window");
            ensure!(!cap.silent(), "recording is off here: devices are not used (POUNCE_AUDIO=null)");
            let (what, t) = match a.need("what")? {
                "screen" => ("screen", Thing::Screen),
                "camera" => ("camera", Thing::Camera),
                _ => ("microphone", Thing::Microphone),
            };
            permit::device(app, c, t, cap.fakes().is_some())?;
            let mut o = json!({});
            o[what] = json!(permit::device_permission(app, t, cap.fakes().is_some()));
            o
        }
        "record" => {
            app.through(Door::Capture)?;
            ensure!(crate::doors::person(app, c), "only the person at this Mac begins a recording, in the window; an agent or a program cannot, nor ask for it. Nothing was recorded");
            let mut plan = Plan { pictures: vec![], microphone: None, system: false, rate: rate(a.f64("rate").unwrap_or(30.0), &eye::RATES)?, codec: VideoCodec::Hevc, dir: super::record::sound_dir(app, "Recordings"), name: a.str("name").unwrap_or("Recording").trim().to_string(), at: None, format: None, timecode: None, gate: None, reel: String::new(), drop_frame: false, opened: None };
            plan.codec = codec(a);
            for s in a.strings("sources") {
                match s.split_once(':').map_or((s.as_str(), ""), |x| x) {
                    ("microphone", uid) => {
                        ensure!(plan.microphone.is_none(), "one microphone at a time");
                        plan.microphone = Some(uid.into())
                    }
                    ("system", "") => plan.system = true,
                    ("display" | "window" | "camera", id) if !id.is_empty() => plan.pictures.push(s),
                    _ => bail!("'{s}' is no source: display:1, window:12, camera:<device>, microphone, microphone:<device>, system; capture(op=devices) lists them"),
                }
            }
            // (a screen is looked at as often as the rate; cameras alone give theirs, which films and television have too)
            if !(!plan.pictures.is_empty() && plan.pictures.iter().all(|p| p.starts_with("camera:"))) {
                rate(a.f64("rate").unwrap_or(30.0), &capture::RATES)?;
            }
            // a size of the stick, and the time code of the first frame
            if let Some(f) = a.str("format") {
                let (w, h) = f.split_once(['x', 'X', '×']).and_then(|(w, h)| Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))).with_context(|| format!("format: width x height (1920x1080), not {f}"))?;
                let cams: Vec<eye::Seen> = capture::sources(cap).remove("cameras").unwrap_or_default();
                for p in &plan.pictures {
                    let s = cams.iter().find(|c| c.id == *p).with_context(|| format!("{p} is not there"))?;
                    let fits = s.formats.iter().any(|x| (x.width, x.height) == (w, h) && x.rates.iter().any(|r| (r - plan.rate.fps()).abs() < 0.01));
                    ensure!(fits, "{p} gives {w} x {h} at {} not; it gives {}", plan.rate, s.formats.iter().map(|x| format!("{} x {} at {}", x.width, x.height, x.rates.iter().map(|r| format!("{r:.3}").trim_end_matches('0').trim_end_matches('.').to_string()).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; "));
                }
                plan.format = Some((w, h))
            }
            match a.str("timecode").unwrap_or("clock") {
                "clock" => {}
                t => {
                    let (at, drop) = plan.rate.parse_timecode(t).with_context(|| format!("timecode: clock, or the time code of the first frame (01:00:00:00), not {t}"))?;
                    // (01:00:00;00 is drop frame, which this rate does not have)
                    ensure!(drop || !t.contains([';', ',']), "drop-frame time code (;) is counted at 29.97 and 59.94 alone, not at {}", plan.rate);
                    // a label that this rate does not have is no other one (E-3): what it is read as is said back as it was typed, or it is refused
                    let numbers = |s: &str| -> Vec<i64> { s.split([':', ';', '.', ',']).map(|x| x.parse().unwrap_or(-1)).collect() };
                    let back = plan.rate.timecode(at, drop);
                    let typed = if t.contains([':', ';', '.', ',']) { numbers(t) } else { numbers(&format!("{:0>8}", t).as_bytes().rchunks(2).rev().map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(":")) };
                    let typed = [vec![0; 4usize.saturating_sub(typed.len())], typed].concat();
                    ensure!(
                        typed == numbers(&back) && typed.first().is_some_and(|h| *h < 24),
                        "timecode: {t} is no time code at {}: frames go to {}, seconds and minutes to 59, hours to 23{}",
                        plan.rate,
                        plan.rate.nominal() - 1,
                        if drop { ", and drop frame leaves out the first labels of every minute but each tenth" } else { "" }
                    );
                    (plan.timecode, plan.drop_frame) = (Some(at), drop)
                }
            }
            // (nobody is asked for a rehearsal, nor where nothing could be recorded)
            if !dry && !cap.silent() && !cap.busy() {
                let screen = plan.system || plan.pictures.iter().any(|p| !p.starts_with("camera:"));
                let camera = plan.pictures.iter().any(|p| p.starts_with("camera:"));
                for (t, _) in [(Thing::Screen, screen), (Thing::Camera, camera), (Thing::Microphone, plan.microphone.is_some())].into_iter().filter(|x| x.1) {
                    permit::device(app, c, t, cap.fakes().is_some())?
                }
            }
            if a.str("to") == Some("timeline") {
                let seq = app.seq(a)?;
                let at = a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq));
                plan.at = Some((seq.id, at))
            }
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("{} are recorded into {}", a.strings("sources").join(", "), plan.dir.display())}).into());
            }
            cap.start(plan)?;
            json!({"phase": cap.status().phase})
        }
        "mark" => return super::replays::mark(app, a),
        "scan" => return super::vision::film::scan(app, c, a),
        "replay" => return super::replays::build(app, a),
        "live_grade" => super::live_grade::run(app, c, a)?,
        "tether" => super::tether::run(app, c, a)?,
        "cards" => super::cards::cards(app, c, a)?,
        "deck" => super::cards::deck(app, c, a)?,
        "batch" => super::cards::batch(app, c, a, |rate| Plan { pictures: vec![], microphone: None, system: false, rate, codec: codec(a), dir: super::record::sound_dir(app, "Recordings"), name: String::new(), at: None, format: None, timecode: None, gate: None, reel: String::new(), drop_frame: rate.has_drop_frame(), opened: None })?,
        "stop" => {
            ensure!(cap.busy(), "no screen or camera is being recorded");
            crate::doors::ends_recording(app, c, "")?;
            cap.stop()?;
            let mut o = status(app);
            o["rev"] = json!(app.engine.doc.revision());
            o
        }
        _ => {
            ensure!(cap.busy(), "no screen or camera is being recorded");
            crate::doors::ends(app, c, "this recording", "")?;
            cap.cancel()?;
            json!({"phase": Phase::Idle})
        }
    }
    .into())
}
