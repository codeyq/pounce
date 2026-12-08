//! Voice recording: devices, permission, count-in, punch, takes, prompter.
use super::*;
use crate::permit::{self, Thing};
use pn_audio::device::input::inputs;
use pn_engine::takes;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "audio_record", title: "Record voice", zh: "录制配音", core: false, ro: false, destr: false, idem: false, ops: &["state", "devices", "allow", "arm", "start", "stop", "cancel", "takes", "use", "layers", "layer", "audition", "promote", "script", "prompt", "cues", "cues_from", "pads", "pad", "foley", "hit"],
            desc: "Records a microphone to the timeline while it plays. op=state (phase, level, seconds, last take, permission, streamer_s: how long the streamer crosses the picture before the punch in) ; devices ; allow asks the person at the Mac for the microphone, as start does where macOS has not given it ; start(track, at=in mark or playhead, until=out mark, preroll=3, count=3, beat=1, device?, monitor=false, name?) rolls from preroll seconds before `at` with `count` beeps `beat` seconds apart, records, and stops at `until` or with stop ; arm(tracks, inputs? channel of the input for each, from 1; without: the first track gets the first channel and so on; tracks=none lets all of them go) which tracks the next recording is for ; start with tracks, or with those that are armed, records them all at once from one input ; start(loop=true, passes?) plays the marked range again and again: every pass becomes a layer of each track, the newest whole one is what its track has ; layers(track) ; layer(track, of=A1|none, name?) makes a track a layer of another one, with of alone a new layer ; audition(track, layer | none) only the listener hears a layer instead of its track, through the strip of the track ; promote(layer, from, to, crossfade=1f) what a layer has there takes the place of what its track has, with crossfades where something joins ; stop waits until the take is on the timeline (one undo step; the pre-roll is kept as a handle; a place taken by other clips is not overwritten, the take gets a track of its own; earlier takes of the same place are) ; cancel keeps nothing ; takes(track or clip) lists all takes ; use(clip, media) puts another take under a clip ; script(text?) sets or reads the prompter text, one line each, optionally \"[00:00:05:00] line\" ; prompt(at?) the line to speak now and the next ones (the subtitles when there is no script). ADR: a cue is a marker (marker role=cue, character); cues(character?) lists them in order with their takes, how these were rated (media_set rating) and which is used ; cues_from(track: S1) makes a cue of every subtitle (\"ANNA: line\" names who speaks) ; start(marker: a cue) records over its range with three beeps a second apart and a streamer before it (count, beat, preroll as asked) ; a list of cues is a marker list with a column Character (interchange op=export format=marker_csv, op=import). monitor lets the performer hear the input; it is refused on loudspeakers and cut when it feeds back. Sampler of foley: pad(media, note 0-127, group 1-16 = choke group; remove=true) a sound of the pool that a key plays ; pads lists them ; foley(on=true, track=armed one, device=any MIDI device) keys play their sounds at once, as loud as struck (velocity 127 = as it is), and while the timeline plays what is played is laid on the track where it was heard (sounds at once on tracks under it), one undo step when it stops; a sound of a choke group ends the one of its group that sounds ; foley(on=false) ; hit(note, velocity=100) strikes a key.",
            schema: || obj(json!({"track": st("Audio track (A1); cues_from: a track of subtitles (S1)."), "marker": st("start: the cue to record (marker:12)."), "character": st("cues: only those of who speaks."), "tracks": strs("arm, start: several audio tracks."), "inputs": ints("arm, start: channel of the input for each, from 1; 0 = all of them."), "loop": boolean("start: the marked range again and again, into layers."), "passes": int("start: of a loop, 0 = until it is stopped."), "layer": st("A track that is a layer (A3)."), "of": st("layer: the track that it belongs to, or none."), "from": time_s(), "to": time_s(), "crossfade": dur_s("promote: at both ends (default 1 frame; \"0\" = none)."), "at": time_s(), "until": time_s(), "preroll": num("Seconds that play before the punch in."), "count": int("Beeps of the count-in."), "beat": num("Seconds between beeps."), "device": st("Identifier of the input device (op=devices); default: the system's. foley: the MIDI device whose keys play; default any."), "monitor": boolean("The input is heard while recording."), "name": st("Name of the takes."), "clip": st("Clip with a take."), "media": st("Take to use: media:7; pad: the sound."), "note": int("pad, hit: key, 0 to 127."), "group": int("pad: choke group 1 to 16, 0 none."), "velocity": int("hit: 1 to 127 (default 100)."), "remove": boolean("pad: the sound plays no key any more."), "on": boolean("foley: switch the sampler on or off."), "text": st("Prompter text; \"\" clears it."), "timeline": tl_s()})), run: record }.into(),
    ]
}
pub(crate) fn sound_dir(app: &App, sub: &str) -> std::path::PathBuf {
    let p = app.project();
    let dir = std::path::Path::new(&p.path).parent().filter(|_| !p.path.is_empty()).map(|d| d.to_path_buf());
    dir.unwrap_or_else(|| pn_base::support_dir().join("Sound")).join(sub)
}
fn take_json(seq: &Sequence, t: &takes::Take) -> Value {
    json!({"media": mid(t.media), "clip": cid(t.clip), "track": seq.track_label(t.track), "take": t.number, "path": t.path, "start": time_json(seq, t.start), "duration_s": t.dur.secs(), "layer": if t.layer == 0 { Value::Null } else { json!(seq.track_label(t.layer)) }, "pass": t.pass, "handle_s": (t.start - t.file_start).secs(), "lost_frames": t.lost_frames, "clipped_buffers": t.clipped})
}
/// The tracks of a call, each with its channel of the input.
fn armed(a: &Args, seq: &Sequence) -> Result<Vec<takes::Armed>> {
    if a.str("tracks") == Some("none") || a.strings("tracks") == ["none"] {
        return Ok(vec![]);
    }
    let several = a.get("tracks").is_some();
    let mut ids = a.tracks("tracks", seq)?;
    ids.extend(a.track("track", seq)?);
    for id in &ids {
        ensure!(seq.audio.iter().any(|t| t.id == *id), "{} is no audio track", seq.track_label(*id));
    }
    let inputs: Option<Vec<u32>> = a.get("inputs").and_then(|v| v.as_array()).map(|v| v.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect());
    if let Some(i) = &inputs {
        ensure!(i.len() == ids.len(), "inputs has {} channels for {} tracks", i.len(), ids.len());
    }
    // (one track alone gets the input as it is)
    Ok(ids.iter().enumerate().map(|(k, id)| takes::Armed { track: *id, input: inputs.as_ref().map_or(if several && ids.len() > 1 { k as u32 + 1 } else { 0 }, |i| i[k]) }).collect())
}
fn armed_json(seq: &Sequence, v: &[takes::Armed]) -> Value {
    json!(v.iter().filter(|x| seq.track(x.track).is_some()).map(|x| json!({"track": seq.track_label(x.track), "input": if x.input == 0 { json!("all") } else { json!(x.input) }})).collect::<Vec<_>>())
}
fn names(seq: &Sequence, track: Id) -> String {
    let v: Vec<String> = seq.layers(track).map(|t| seq.track_label(t.id)).collect();
    if v.is_empty() { "none".into() } else { v.join(", ") }
}
fn layers_json(app: &App, seq: &Sequence, track: Id) -> Value {
    let heard = app.engine.sound.opened().map(|p| p.auditions()).unwrap_or_default();
    json!(seq.layers(track).map(|t| json!({"layer": seq.track_label(t.id), "id": t.id, "name": t.name, "clips": t.clips.len(), "auditioned": heard.contains(&(track, t.id))})).collect::<Vec<_>>())
}
/// What macOS says about the microphone.
fn permission(app: &App) -> &'static str {
    permit::device_permission(app, Thing::Microphone, app.engine.voice.fake().is_some())
}
/// The microphone may be used, or the person is asked for it. (Where devices are not used at all, that is said when one would be opened.)
pub(super) fn microphone(app: &App, c: &Ctx) -> Result<()> {
    let fake = app.engine.voice.fake().is_some();
    if fake || !app.engine.sound.is_silent() { permit::device(app, c, Thing::Microphone, fake) } else { Ok(()) }
}
fn record(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let v = &app.engine.voice;
    match a.op() {
        "devices" => return Ok(json!({"inputs": inputs(), "permission": permission(app)}).into()),
        "allow" => {
            microphone(app, c)?;
            return Ok(json!({"permission": permission(app), "note": match permission(app) {
                "granted" => "the microphone may be used",
                "not_the_app" => "only the application can ask and record; this program cannot",
                _ => "the person at this Mac is asked when something is recorded",
            }})
            .into());
        }
        "cancel" => {
            if v.busy() {
                crate::doors::ends(app, c, "this recording", &v.agent())?
            }
            v.cancel()?;
            return Ok(json!({"phase": "idle"}).into());
        }
        _ => {}
    }
    let seq = app.seq(a)?;
    match a.op() {
        "state" => {
            let s = v.status();
            Ok(json!({"phase": s.phase, "input": s.input, "to_go_s": s.to_go, "beats_left": s.beats_left, "streamer_s": s.lead, "monitoring": s.monitoring, "feedback_cut": s.feedback_cut, "last": s.last.as_ref().map(|t| take_json(&seq, t)), "error": s.error, "armed": armed_json(&seq, &v.armed()), "passes": s.passes, "auditions": app.engine.sound.opened().map(|p| p.auditions()).unwrap_or_default().iter().filter(|x| seq.track(x.1).is_some()).map(|x| json!({"track": seq.track_label(x.0), "layer": seq.track_label(x.1)})).collect::<Vec<_>>(), "permission": permission(app), "monitor_problem": v.monitor_problem()}).into())
        }
        "arm" => {
            ensure!(a.get("tracks").is_some() || a.get("track").is_some(), "tracks is required (A1, A2, or none)");
            v.arm(armed(a, &seq)?);
            Ok(json!({"armed": armed_json(&seq, &v.armed())}).into())
        }
        "cues" => super::adr::cues(app, a, &seq),
        "pads" | "pad" | "foley" | "hit" => super::foley::run(app, a, &seq),
        "cues_from" => super::adr::from_subtitles(app, a, &seq),
        "start" => {
            // a cue of ADR: its range
            let cue = a.opt_id("marker")?.map(|id| super::adr::cue(&seq, id).cloned()).transpose()?;
            let tracks = match a.get("tracks").is_some() || a.get("track").is_some() {
                true => armed(a, &seq)?,
                false => v.armed().into_iter().filter(|x| seq.audio.iter().any(|t| t.id == x.track)).collect(),
            };
            ensure!(!tracks.is_empty(), "track is required (A1), or tracks, or arm some first (op=arm)");
            ensure!(!v.busy(), "a recording is running");
            microphone(app, c)?;
            // (it may have changed while somebody was asked)
            let seq = app.seq(a)?;
            let again = a.bool("loop") == Some(true);
            ensure!(again || a.get("passes").is_none(), "passes is of a loop (loop=true)");
            ensure!(cue.is_none() || a.get("at").is_none() && a.get("until").is_none(), "a cue has its own range: marker, or at and until");
            let at = a.time("at", app, &seq)?.or(cue.as_ref().map(|m| m.t)).or(seq.mark_in).unwrap_or_else(|| app.playhead(&seq));
            let until = match &cue {
                Some(m) => (m.dur.0 > 0).then(|| m.t + m.dur),
                None => a.time("until", app, &seq)?.or(seq.mark_out.filter(|o| seq.mark_in.is_some() && *o > at)),
            };
            let named = cue.as_ref().map(|m| format!("{} {}", m.cue.as_ref().map_or("", |c| c.character.as_str()), m.name).trim().to_string()).filter(|n| !n.is_empty());
            let name = a.str("name").map(String::from).or(named).unwrap_or_else(|| "Voice".to_string());
            let plan = takes::Plan {
                seq: seq.id,
                tracks,
                passes: again.then(|| a.u32("passes").unwrap_or(0)),
                at,
                until,
                // (three beeps a second apart, the last a second before the line, as cues of ADR have them)
                preroll: a.f64("preroll").unwrap_or(3.0),
                count: a.u32("count").unwrap_or(3),
                beat: a.f64("beat").unwrap_or(1.0),
                device: a.str("device").unwrap_or("").into(),
                monitor: a.bool("monitor").unwrap_or(false),
                dir: sound_dir(app, "Voice"),
                name,
                by: crate::doors::maker(app, c).strip_prefix("agent:").unwrap_or("").into(),
                cue: cue.as_ref().map(|m| m.id),
            };
            v.start(plan)?;
            let mut o = json!({"phase": v.status().phase, "at": time_json(&seq, at), "until": until.map(|u| time_json(&seq, u))});
            if let Some(m) = &cue {
                (o["cue"], o["line"]) = (json!(format!("marker:{}", m.id)), json!(m.note))
            }
            Ok(o.into())
        }
        "stop" => {
            if v.busy() {
                crate::doors::ends_recording(app, c, &v.agent())?
            }
            let t = v.stop()?;
            let seq = app.seq(a)?;
            let mut o = json!({"phase": "idle", "take": t.as_ref().map(|t| take_json(&seq, t)), "rev": app.engine.doc.revision()});
            let all = v.status().all;
            if all.len() > 1 {
                o["takes"] = json!(all.iter().map(|t| take_json(&seq, t)).collect::<Vec<_>>())
            }
            Ok(o.into())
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
        "layers" => {
            let track = a.track("track", &seq)?.context("track is required (A1)")?;
            Ok(json!({"track": seq.track_label(track), "layers": layers_json(app, &seq, track)}).into())
        }
        "layer" => {
            let of = match a.str("of") {
                None => bail!("of is required: the track that it is a layer of (A1), or none"),
                Some("none") => 0,
                Some(_) => a.track("of", &seq)?.context("of")?,
            };
            let track = a.track("track", &seq)?;
            ensure!(track.is_some() || of != 0, "track is required (A3): the layer that becomes a track of its own");
            let (id, info) = app.mutate(a, "Layer", |p| match track {
                Some(t) => {
                    pn_model::edit::layers::set_layer(p, seq.id, t, of)?;
                    if let Some(n) = a.str("name") {
                        p.track_mut(seq.id, t)?.name = n.into()
                    }
                    Ok(t)
                }
                None => pn_model::edit::layers::add_layer(p, seq.id, of, a.str("name").unwrap_or("")),
            })?;
            let now = app.seq(a)?;
            Ok(with(info, json!({"track": now.track_label(id), "id": id})).into())
        }
        "audition" => {
            let track = a.track("track", &seq)?.context("track is required (A1)")?;
            let layer = match a.need("layer")? {
                "none" => None,
                _ => Some(a.track("layer", &seq)?.context("layer")?),
            };
            if let Some(l) = layer {
                ensure!(seq.layers(track).any(|t| t.id == l), "{} is no layer of {}. Layers: {}", seq.track_label(l), seq.track_label(track), names(&seq, track));
            }
            let Some(pl) = app.engine.sound.player() else { bail!("there is no audio output") };
            let mut now = pl.auditions();
            now.retain(|x| x.0 != track);
            now.extend(layer.map(|l| (track, l)));
            pl.audition(now);
            Ok(json!({"track": seq.track_label(track), "layers": layers_json(app, &seq, track)}).into())
        }
        "promote" => {
            let layer = a.track("layer", &seq)?.context("layer is required (A3)")?;
            let of = seq.track(layer).map_or(0, |t| t.feed.layer_of);
            ensure!(of != 0, "{} is no layer; audio_record op=layer makes one", seq.track_label(layer));
            let (f, t) = crate::there::range(app, a, &seq)?;
            let (from, to) = (f.or(seq.mark_in).context("from is required")?, t.or(seq.mark_out).context("to is required")?);
            let fade = a.dur("crossfade", seq.rate)?.unwrap_or(seq.rate.frame_dur());
            let (r, info) = app.mutate(a, "Promote layer", |p| pn_model::edit::layers::promote(p, seq.id, layer, from, to, fade))?;
            Ok(with(info, json!({"track": seq.track_label(of), "clips": r.0.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "notes": r.1})).into())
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
