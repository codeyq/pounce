//! Voice recording: devices, permission, count-in, punch, takes, prompter.
use super::*;
use pn_audio::device::input::{Permission, inputs, permission, request_permission};
use pn_engine::takes;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "audio_record", title: "Record voice", zh: "录制配音", core: false, ro: false, destr: false, idem: false, ops: &["state", "devices", "allow", "start", "stop", "cancel", "takes", "use", "script", "prompt"],
            desc: "Records a microphone to the timeline while it plays. op=state (phase, level, seconds, last take, permission) ; devices ; allow asks the person at the Mac for the microphone (a macOS dialogue) ; start(track, at=in mark or playhead, until=out mark, preroll=3, count=3, beat=1, device?, monitor=false, name?) rolls from preroll seconds before `at` with `count` beeps `beat` seconds apart, records, and stops at `until` or with stop ; stop waits until the take is on the timeline (one undo step; the pre-roll is kept as a handle; a place taken by other clips is not overwritten, the take gets a track of its own; earlier takes of the same place are) ; cancel keeps nothing ; takes(track or clip) lists all takes ; use(clip, media) puts another take under a clip ; script(text?) sets or reads the prompter text, one line each, optionally \"[00:00:05:00] line\" ; prompt(at?) the line to speak now and the next ones (the subtitles when there is no script). monitor lets the performer hear the input; it is refused on loudspeakers and cut when it feeds back.",
            schema: || obj(json!({"track": st("Audio track (A1)."), "at": time_s(), "until": time_s(), "preroll": num("Seconds that play before the punch in."), "count": int("Beeps of the count-in."), "beat": num("Seconds between beeps."), "device": st("Identifier of the input device (op=devices); default: the system's."), "monitor": boolean("The input is heard while recording."), "name": st("Name of the takes."), "clip": st("Clip with a take."), "media": st("Take to use: media:7."), "text": st("Prompter text; \"\" clears it."), "timeline": tl_s()})), run: record }.into(),
    ]
}
pub(crate) fn sound_dir(app: &App, sub: &str) -> std::path::PathBuf {
    let p = app.project();
    let dir = std::path::Path::new(&p.path).parent().filter(|_| !p.path.is_empty()).map(|d| d.to_path_buf());
    dir.unwrap_or_else(|| pn_base::support_dir().join("Sound")).join(sub)
}
fn take_json(seq: &Sequence, t: &takes::Take) -> Value {
    json!({"media": mid(t.media), "clip": cid(t.clip), "track": seq.track_label(t.track), "take": t.number, "path": t.path, "start": time_json(seq, t.start), "duration_s": t.dur.secs(), "handle_s": (t.start - t.file_start).secs(), "lost_frames": t.lost_frames, "clipped_buffers": t.clipped})
}
fn record(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let v = &app.engine.voice;
    match a.op() {
        "devices" => return Ok(json!({"inputs": inputs(), "permission": permission()}).into()),
        "allow" => {
            if !app.engine.sound.is_silent() {
                request_permission(|_| {});
            }
            return Ok(json!({"permission": permission(), "note": match permission() {
                Permission::Granted => "the microphone may be used",
                Permission::Denied => "refused: the person has to allow Pounce in System Settings › Privacy & Security › Microphone",
                Permission::Undetermined => "macOS asks the person now; call state to see the answer",
                Permission::NotTheApp => "only the application can ask and record; this program cannot",
            }})
            .into());
        }
        "cancel" => {
            v.cancel()?;
            return Ok(json!({"phase": "idle"}).into());
        }
        _ => {}
    }
    let seq = app.seq(a)?;
    match a.op() {
        "state" => {
            let s = v.status();
            Ok(json!({"phase": s.phase, "input": s.input, "to_go_s": s.to_go, "beats_left": s.beats_left, "monitoring": s.monitoring, "feedback_cut": s.feedback_cut, "last": s.last.as_ref().map(|t| take_json(&seq, t)), "error": s.error, "permission": permission(), "monitor_problem": v.monitor_problem()}).into())
        }
        "start" => {
            let track = a.track("track", &seq)?.context("track is required (A1)")?;
            let at = a.time("at", app, &seq)?.or(seq.mark_in).unwrap_or_else(|| app.playhead(&seq));
            let until = a.time("until", app, &seq)?.or(seq.mark_out.filter(|o| seq.mark_in.is_some() && *o > at));
            let name = a.str("name").map_or_else(|| "Voice".to_string(), String::from);
            let plan = takes::Plan {
                seq: seq.id,
                track,
                at,
                until,
                preroll: a.f64("preroll").unwrap_or(3.0),
                count: a.u32("count").unwrap_or(3),
                beat: a.f64("beat").unwrap_or(1.0),
                device: a.str("device").unwrap_or("").into(),
                monitor: a.bool("monitor").unwrap_or(false),
                dir: sound_dir(app, "Voice"),
                name,
            };
            v.start(plan)?;
            Ok(json!({"phase": v.status().phase, "at": time_json(&seq, at), "until": until.map(|u| time_json(&seq, u))}).into())
        }
        "stop" => {
            let t = v.stop()?;
            let seq = app.seq(a)?;
            Ok(json!({"phase": "idle", "take": t.as_ref().map(|t| take_json(&seq, t)), "rev": app.engine.doc.revision()}).into())
        }
        "takes" => {
            let p = app.project();
            let track = match a.str("clip") {
                Some(_) => seq.find(a.clip("clip", app, &seq)?).context("clip")?.0.id,
                None => a.track("track", &seq)?.context("give track or clip")?,
            };
            let used = |m: Id| seq.tracks().flat_map(|t| &t.clips).filter(|c| c.media == m).map(|c| cid(c.id)).collect::<Vec<_>>();
            let list: Vec<Value> = takes::takes(&p, seq.id, track).into_iter().map(|(m, n, t0)| json!({"take": n, "media": mid(m), "name": p.media_item(m).map(|x| x.name.clone()), "file_start": time_json(&seq, t0), "clips": used(m)})).collect();
            Ok(json!({"takes": list}).into())
        }
        "use" => {
            let clip = a.clip("clip", app, &seq)?;
            let media = a.id("media")?;
            let ((), info) = app.mutate(a, "Choose take", |p| takes::choose(p, seq.id, clip, media))?;
            Ok(info.into())
        }
        "script" => {
            if let Some(t) = a.str("text") {
                let ((), info) = app.mutate(a, "Prompter text", |p| {
                    p.seq_mut(seq.id)?.script = t.into();
                    Ok(())
                })?;
                return Ok(with(info, json!({"lines": takes::script(app.seq(a)?.as_ref()).len()})).into());
            }
            Ok(json!({"text": seq.script}).into())
        }
        _ => {
            let at = a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq));
            let lines = takes::script(&seq);
            let i = takes::current(&lines, at);
            let from = i.unwrap_or(0);
            let next: Vec<Value> = lines.iter().enumerate().skip(from).take(4).map(|(k, l)| json!({"text": l.text, "at": l.at.map(|t| time_json(&seq, t)), "now": Some(k) == i})).collect();
            Ok(json!({"lines": next, "of": lines.len()}).into())
        }
    }
}
