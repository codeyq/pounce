//! The sampler of foley as a command (aud-adr): which sound a key plays, switching it on for a track, striking a key.
use super::*;
use crate::doors::Door;
use pn_engine::foley;

fn status(app: &App, seq: &Sequence) -> Value {
    let s = app.engine.foley.status();
    let track = seq.track(s.track).map(|_| seq.track_label(s.track));
    json!({"on": s.on, "device": if s.device.is_empty() { json!("any") } else { json!(s.device) }, "track": track, "played": s.played, "heard": s.heard, "keys_without_sound": s.silent, "this_pass": s.pass, "laid": s.laid.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "error": s.error})
}
pub(super) fn pads(app: &App, seq: &Sequence) -> Value {
    let p = app.project();
    let list: Vec<Value> = foley::pads(&p).iter().map(|x| json!({"note": x.note, "media": mid(x.media), "name": x.name, "group": x.group, "seconds": x.len.secs()})).collect();
    json!({"pads": list, "sampler": status(app, seq)})
}
pub(super) fn run(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let f = &app.engine.foley;
    match a.op() {
        "pads" => Ok(pads(app, seq).into()),
        "pad" => {
            let media = a.id("media")?;
            let remove = a.bool("remove") == Some(true);
            ensure!(remove != a.get("note").is_some(), "note is required (0 to 127), or remove=true");
            ensure!(!remove || a.get("group").is_none(), "group is of a key that plays");
            let note = a.u32("note").map(|n| n as u8);
            let group = a.u32("group").unwrap_or(0) as u8;
            let label = if remove { "Remove pad" } else { "Pad" };
            let ((), info) = app.mutate(a, label, |p| foley::set_pad(p, media, note, group))?;
            Ok(with(info, pads(app, seq)).into())
        }
        "foley" => {
            match a.bool("on") {
                Some(true) => {
                    let device = a.str("device").unwrap_or("").trim().trim_start_matches("midi:").to_string();
                    if !device.is_empty() {
                        app.through(Door::Surfaces)?;
                    }
                    let track = match a.track("track", seq)? {
                        Some(t) => t,
                        None => app.engine.voice.armed().iter().map(|x| x.track).find(|t| seq.audio.iter().any(|x| x.id == *t)).context("track is required (A1), or arm one (op=arm)")?,
                    };
                    f.start(seq.id, track, &device)?;
                }
                Some(false) => {
                    f.stop()?;
                }
                None => ensure!(a.get("track").is_none() && a.get("device").is_none(), "on is required with track or device: true or false"),
            }
            let mut o = status(app, seq);
            if o["on"] == true && !app.doors.open(Door::Surfaces) {
                o["note"] = json!("MIDI devices are off on this Mac (Settings > Connections, control_surfaces): until the person switches them on, keys come only from hit")
            }
            Ok(o.into())
        }
        _ => {
            ensure!(f.is_on(), "the sampler is off: audio_record op=foley(on=true, track) switches it on");
            let note = a.u32("note").context("note is required (0 to 127)")? as u8;
            let velocity = a.u32("velocity").unwrap_or(100) as u8;
            let hit = f.strike(note, velocity, pn_audio::device::host_time_ns()).with_context(|| format!("key {note} plays no sound; audio_record op=pad(media, note) gives it one"))?;
            Ok(json!({"note": note, "velocity": velocity, "media": mid(hit.media), "at": time_json(seq, hit.at), "laid_when_it_stops": app.engine.playback.is_playing()}).into())
        }
    }
}
