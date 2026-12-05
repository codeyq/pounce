//! Recording the screen, windows, cameras, microphones and the sound of the system as a command.
use super::*;
use crate::doors::Door;
use pn_engine::capture::{self, Phase, Plan};
use pn_media::VideoCodec;
use pn_media::capture as eye;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "capture", title: "Screen and camera recording", zh: "录屏与摄像头录制", core: false, ro: false, destr: false, idem: false, ops: &["state", "devices", "allow", "record", "stop", "cancel"],
            desc: "Records the screen, a window, cameras, a microphone and the sound of the system at once, each into a file of its own, in sync to the sample and to half a frame, into the bin Recordings or onto the timeline. Off until the person at this Mac has switched it on (Settings > Connections: capture); only the person begins a recording, never an agent. op=state (phase, seconds, frames, what came of the last one) ; devices what there is, and what macOS allows (nothing is opened, nobody is asked; windows are listed where the screen may be recorded) ; allow(what=screen|camera|microphone) the person is asked by macOS ; record(sources=[\"display:1\", \"window:12\", \"camera:...\", \"microphone\" or \"microphone:<device>\", \"system\"], to=bin|timeline, at=playhead, rate=30 (25, 29.97, 30, 50, 59.94, 60), codec=hevc|h264, name) ; stop ends it and takes it into the project: one undo step, the files stay ; cancel nothing of it is kept. Up to four pictures at once. The files lie beside the project in Recordings.",
            schema: || obj(json!({"sources": strs("What is recorded."), "to": en(&["bin", "timeline"], "Where it goes."), "at": time_s(), "rate": num("Frames per second."), "codec": en(&["hevc", "h264", "av1"], "Codec of the pictures."), "name": st("Name of the files."), "what": en(&["screen", "camera", "microphone"], "allow."), "timeline": tl_s()})), run }.into(),
    ]
}
fn rate(x: f64) -> Result<FrameRate> {
    capture::RATES
        .iter()
        .map(|r| FrameRate::new(r.0, r.1))
        .find(|r| (r.fps() - x).abs() < 0.01)
        .with_context(|| format!("rate: {}, not {x} (below 25 a picture could be farther than 20 ms from its sound)", capture::RATES.map(|r| FrameRate::new(r.0, r.1).to_string()).join(", ")))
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
        "devices" => {
            let m = capture::sources(cap);
            let mics = if cap.silent() || cap.fakes().is_some() { vec![] } else { pn_audio::device::input::inputs() };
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
            let mut plan = Plan { pictures: vec![], microphone: None, system: false, rate: rate(a.f64("rate").unwrap_or(30.0))?, codec: VideoCodec::Hevc, dir: super::record::sound_dir(app, "Recordings"), name: a.str("name").unwrap_or("Recording").trim().to_string(), at: None };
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
        "stop" => {
            ensure!(cap.busy(), "no screen or camera is being recorded");
            crate::doors::ends(app, c, "this recording", "")?;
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
