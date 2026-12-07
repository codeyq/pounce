//! Recording the screen, windows, cameras, microphones and the sound of the system as a command.
use super::*;
use crate::doors::Door;
use pn_engine::capture::{self, Phase, Plan};
use pn_media::VideoCodec;
use pn_media::capture as eye;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "capture", title: "Screen and camera recording", zh: "录屏与摄像头录制", core: false, ro: false, destr: false, idem: false, ops: &["state", "devices", "allow", "record", "stop", "cancel", "live_grade", "tape_out"],
            desc: "Records the screen, a window, cameras, a microphone and the sound of the system at once, each into a file of its own, in sync to the sample and to half a frame, into the bin Recordings or onto the timeline. Off until the person at this Mac has switched it on (Settings > Connections: capture); only the person begins a recording, never an agent. op=state (phase, seconds, frames, what came of the last one) ; devices what there is, and what macOS allows (nothing is opened, nobody is asked; windows are listed where the screen may be recorded) ; allow(what=screen|camera|microphone) the person is asked by macOS ; record(sources=[\"display:1\", \"window:12\", \"camera:...\", \"microphone\" or \"microphone:<device>\", \"system\"], to=bin|timeline, at=playhead, rate=30 (25, 29.97, 30, 50, 59.94, 60; cameras and capture sticks alone also 23.976, 24), format=1920x1080 (of cameras and sticks: op=devices lists their sizes and rates), timecode=clock (the time of day: drop frame at 29.97 and 59.94)|01:00:00:00 (of the first frame; 01:00:00;00 drop frame), codec=hevc|h264, name) ; stop ends it and takes it into the project: one undo step, the files stay ; cancel nothing of it is kept. Up to four pictures at once. The files lie beside the project in Recordings. live_grade(action=start, source=camera:<id>) a camera or a capture stick is the clip of a timeline Live grade as long as it goes on, graded like any clip; action=freeze(on) holds the picture ; snapshot puts a still of the moment on that timeline with the same grade ; lut(path) writes the grade of the clip as a LUT ; hear(device) the input that is named is heard (none is opened unnamed), on=false no more ; stop ends it, also when its timeline was undone ; state. Only the person begins it. tape_out says what takes the place of a tape, which is not recorded.",
            schema: || obj(json!({"sources": strs("What is recorded."), "to": en(&["bin", "timeline"], "Where it goes."), "at": time_s(), "rate": num("Frames per second."), "codec": en(&["hevc", "h264", "av1"], "Codec of the pictures."), "name": st("Name of the files."), "format": st("Of cameras and capture sticks: width x height, one that op=devices lists."), "timecode": st("clock (time of day), or the time code of the first frame."), "what": en(&["screen", "camera", "microphone"], "allow."), "timeline": tl_s(), "action": en(&["start", "freeze", "snapshot", "lut", "hear", "stop", "state"], "live_grade: what is done (default state)."), "source": st("live_grade: camera:<id>."), "on": boolean("live_grade freeze, hear: on or off."), "device": st("live_grade hear: the input device that is heard (audio_record op=devices); none without it."), "path": st("live_grade lut: the file (.cube)."), "overwrite": boolean("Replace a file that is there.")})), run }.into(),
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
                "allowed": {"screen": fake || !cap.silent() && eye::may_see_screen(), "camera": if fake { json!("granted") } else { json!(eye::camera_permission()) }, "microphone": if fake { json!("granted") } else { json!(pn_audio::device::input::permission()) }}
            })
        }
        "allow" => {
            app.through(Door::Capture)?;
            ensure!(crate::doors::person(app, c), "macOS asks the person who sits at this Mac: in the window");
            ensure!(!cap.silent(), "recording is off here: devices are not used (POUNCE_AUDIO=null)");
            match a.need("what")? {
                "screen" => json!({"screen": eye::ask_for_screen(), "note": "macOS asks; after a yes in System Settings the application has to be opened again"}),
                "camera" => {
                    eye::ask_for_camera();
                    json!({"camera": eye::camera_permission()})
                }
                _ => {
                    pn_audio::device::input::request_permission(|_| {});
                    json!({"microphone": pn_audio::device::input::permission()})
                }
            }
        }
        "record" => {
            app.through(Door::Capture)?;
            ensure!(crate::doors::person(app, c), "only the person at this Mac begins a recording, in the window; an agent or a program cannot, nor ask for it. Nothing was recorded");
            let mut plan = Plan { pictures: vec![], microphone: None, system: false, rate: rate(a.f64("rate").unwrap_or(30.0), &eye::RATES)?, codec: VideoCodec::Hevc, dir: super::record::sound_dir(app, "Recordings"), name: a.str("name").unwrap_or("Recording").trim().to_string(), at: None, format: None, timecode: None, drop_frame: false };
            plan.codec = match a.str("codec").unwrap_or("hevc") {
                "h264" => VideoCodec::H264,
                "av1" => VideoCodec::Av1,
                _ => VideoCodec::Hevc,
            };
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
        "live_grade" => super::live_grade::run(app, c, a)?,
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
