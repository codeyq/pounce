//! Audio and render queue commands (ui-spec 7.2 Audio, queue).
use super::acts;
use crate::audio::{self, loud};
use crate::objects::*;
use crate::queue;
use crate::session::Session;
use pn_base::Id;
use pn_model::JobState;
use pn_ui::i18n::trf;
use pn_ui::prelude::{CmdPhase, Ui, tr};
use serde_json::json;

/// The chosen clip that was said from a text, and keeps it.
fn said(s: &Session) -> Option<Id> {
    let ids = s.ids(Kind::Clip);
    let [id] = ids[..] else { return None };
    let c = s.clip_ref(id)?;
    s.f.p.media_item(c.media).filter(|m| c.kind == pn_model::ClipKind::Media && m.fields.get("speech_text").is_some_and(|t| !t.is_empty())).map(|_| id)
}
/// The commands that write a field mix, and what they write it as.
const FIELD_MIX: [(&str, &str, &str); 6] = [("audio.fieldAmbix", "ambix", "caf"), ("audio.field514", "5.1.4", "wav"), ("audio.field714", "7.1.4", "wav"), ("audio.objects", "objects", "wav"), ("audio.bed714", "bed 7.1.4", "wav"), ("audio.bed222", "bed 22.2", "wav")];
pub fn update(s: &mut Session, ui: &mut Ui) {
    audio::frame(s, ui);
    queue::frame(s, ui);
    let seq = s.seq().cloned();
    let timeline = if seq.is_some() { Ok(()) } else { Err(tr("audio.no_timeline").text) };
    let tracks = match &seq {
        None => timeline,
        Some(q) if q.audio.is_empty() => Err(tr("audio.no_audio_track").text),
        _ => Ok(()),
    };
    let running = audio::voice::busy(s);
    ui.cmds.enable("audio.record", if running { Ok(()) } else { audio::voice::problem(s).map_or(Ok(()), Err) });
    let cue = audio::voice::cue_here(s);
    ui.cmds.enable("audio.recordCue", if running { Err(tr("voice.running").text) } else if cue.is_none() { Err(tr("voice.no_cue").text) } else { audio::voice::problem(s).map_or(Ok(()), Err) });
    ui.cmds.set_on("audio.record", running);
    let arm = armable(s);
    ui.cmds.enable("audio.arm", if arm.is_some() { Ok(()) } else { Err(tr("audio.no_audio_track").text) });
    ui.cmds.set_on("audio.arm", !s.audio.voice.armed.is_empty());
    ui.cmds.enable("bus.add", timeline);
    ui.cmds.enable("audio.monitorMute", Ok(()));
    ui.cmds.set_on("audio.monitorMute", s.audio.monitor.mute);
    ui.cmds.enable("audio.normalize", tracks);
    ui.cmds.enable("audio.analyse", tracks);
    let heard = s.audio.loud.done.is_some() || !s.audio.loud.heard.is_empty() || s.audio.loudness.integrated > -70.0;
    ui.cmds.enable("audio.loudnessReset", if heard { Ok(()) } else { Err(tr("loud.none").text) });
    // the sound fields of the timeline, mixed into one and written (looked for again only when the project is another one: not every frame)
    let open = seq.as_ref().map_or(0, |q| q.id);
    let seen = s.audio.field_seen.as_ref().filter(|x| x.1 == open && std::ptr::eq(x.0.as_ptr(), std::sync::Arc::as_ptr(&s.f.p))).map(|x| x.2);
    let fields = match seen {
        Some(f) => f,
        None => {
            let f = seq.as_ref().is_some_and(|q| pn_audio::field_mix::heard(&s.f.p, q).0 > 0);
            s.audio.field_seen = Some((std::sync::Arc::downgrade(&s.f.p), open, f));
            f
        }
    };
    for id in FIELD_MIX.map(|x| x.0) {
        ui.cmds.enable(id, if seq.is_none() { timeline } else if fields || matches!(id, "audio.objects" | "audio.bed714" | "audio.bed222") { Ok(()) } else { Err(tr("audio.no_field").text) });
    }
    // voices: said at the playhead, said again, changed, the word of people
    ui.cmds.enable("audio.speak", if seq.is_none() { timeline.clone() } else { Ok(()) });
    ui.cmds.enable("audio.sayAgain", if said(s).is_some() { Ok(()) } else { Err(tr("audio.not_said").text) });
    for id in ["audio.changeVoice", "audio.consents"] {
        ui.cmds.enable(id, if seq.is_none() { timeline.clone() } else { Ok(()) });
    }
    if let Some((what, t)) = s.audio.field_mix.take() {
        match t.poll() {
            Some(Some(path)) => {
                let label = ui.cmds.label(FIELD_MIX.iter().find(|x| x.1 == what).map_or("audio.fieldAmbix", |x| x.0));
                let (tool, args) = if what == "objects" {
                    ("audio_bus", json!({"op": "objects", "path": path, "overwrite": true}))
                } else if let Some(layout) = what.strip_prefix("bed ") {
                    ("audio_bus", json!({"op": "objects", "layout": layout, "path": path, "overwrite": true}))
                } else {
                    ("audio_process", json!({"op": "field_mix", "as": what, "path": path, "overwrite": true}))
                };
                crate::verbs::media::background(s, ui, &label, "waveform", tool, args);
            }
            Some(None) => {}
            None => s.audio.field_mix = Some((what, t)),
        }
    }
    // jobs
    let jobs = s.selected_jobs();
    let real: Vec<Id> = jobs.iter().copied().filter(|i| *i != 0).collect();
    let state = |i: &Id| s.job_status(*i).map(|x| x.state);
    let running: Vec<Id> = s.f.p.queue.iter().map(|j| j.id).filter(|i| s.job_status(*i).is_some_and(|x| x.live())).collect();
    let paused: Vec<Id> = running.iter().copied().filter(|i| s.job_status(*i).is_some_and(|x| x.paused)).collect();
    let waiting = !queue::to_render(s).is_empty();
    let done = s.f.p.queue.iter().any(|j| state(&j.id).is_some_and(|x| !matches!(x, JobState::Queued | JobState::Running)));
    let need = |ok: bool, why: &'static str| if ok { Ok(()) } else { Err(tr(why).text) };
    ui.cmds.enable("job.quick", timeline);
    crate::render_presets::update(s, ui);
    crate::hand_over::update(s, ui);
    ui.cmds.enable("job.add", timeline);
    let one = real.iter().any(|i| s.job_status(*i).is_none_or(|x| !x.live()));
    // no job is a target by itself (G-05)
    ui.cmds.enable("job.render", if jobs.is_empty() { need(false, "queue.select_job") } else if real.is_empty() { timeline } else { need(one, "queue.running") });
    ui.cmds.enable("job.renderAll", need(waiting, "queue.no_waiting"));
    ui.cmds.enable("job.cancel", need(!running.is_empty(), "queue.none_running"));
    ui.cmds.enable("job.pause", need(running.len() > paused.len(), "queue.none_running"));
    ui.cmds.enable("job.resume", need(!paused.is_empty(), "queue.none_paused"));
    ui.cmds.enable("job.check", if jobs.is_empty() { need(false, "queue.select_job") } else { timeline });
    ui.cmds.enable("job.copyLog", if jobs.is_empty() { need(false, "queue.select_job") } else { need(real.iter().any(|i| !queue::log(s, *i).is_empty()), "queue.no_log") });
    ui.cmds.enable("job.removeDone", need(done, "queue.none_done"));
    if real.iter().any(|i| state(i) == Some(JobState::Done)) {
        ui.cmds.enable("media.show", Ok(()));
    }
    ui.cmds.enable("job.show", Ok(()));
    let unit = audio::units::chosen(s);
    ui.cmds.enable("audio.unitWindow", if unit.is_some() { Ok(()) } else { Err(tr("units.choose").text) });
    ui.cmds.set_on("audio.unitWindow", unit.is_some_and(pn_audio::au::control::shown));
}
/// Timelines that are chosen, in the order in which they are listed.
fn several(s: &Session) -> Vec<Id> {
    let chosen = s.ids(Kind::Timeline);
    s.f.p.sequences.glances().filter(|q| chosen.contains(&q.id) && !q.album).map(|q| q.id).collect()
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    let mine = id.starts_with("audio.") || id == "script.film" || id.starts_with("bus.") || id.starts_with("job.") || id.starts_with("quick.");
    if !mine && id != "media.show" {
        return false;
    }
    if !acts(phase) {
        return mine;
    }
    if crate::render_presets::run(s, ui, id) || crate::hand_over::run(s, ui, id) || crate::voices::run(s, ui, id) {
        return true;
    }
    if id == "audio.sayAgain" {
        if let Some(c) = said(s) {
            crate::voices::again(s, ui, c)
        }
        return true;
    }
    let jobs = s.selected_jobs();
    let real: Vec<Id> = jobs.iter().copied().filter(|i| *i != 0).collect();
    match id {
        "job.show" => {
            if let Some(p) = &s.jobs.told {
                ui.plat.reveal(std::path::Path::new(p))
            }
        }
        "media.show" => {
            // the last finished render when a job is the subject or nothing else is
            let chosen = real.iter().find_map(|i| s.job_status(*i)).map(|x| x.path.clone());
            let last = || s.app.engine.exporter.list().into_iter().filter(|x| x.state == JobState::Done).max_by_key(|x| x.ended).map(|x| x.path);
            let Some(p) = chosen.or_else(|| if s.sel.is_empty() { last() } else { None }) else { return false };
            ui.plat.reveal(std::path::Path::new(&p));
        }
        "audio.monitorMute" => {
            let on = !s.audio.monitor.mute;
            s.run(ui, "audio_monitor", json!({"op": "set", "mute": on}));
            s.audio.monitor.mute = s.app.engine.sound.opened().is_some_and(|p| p.listen().mute());
            // (the button is on the Audio page only)
            let what = ui.cmds.label(id);
            s.say(ui, trf(if s.audio.monitor.mute { "said.on" } else { "said.off" }, &[("what", &what)]));
        }
        "audio.record" => audio::voice::toggle(s, ui),
        "audio.recordCue" => audio::voice::record_cue(s, ui),
        "audio.fieldAmbix" | "audio.field514" | "audio.field714" | "audio.objects" | "audio.bed714" | "audio.bed222" => {
            let Some(&(_, what, ext)) = FIELD_MIX.iter().find(|x| x.0 == id) else { return true };
            let name = format!("{} {}.{ext}", s.seq().map_or("", |q| q.name.as_str()), match what {
                "ambix" => "AmbiX",
                "objects" => "ADM",
                x => x.strip_prefix("bed ").unwrap_or(x),
            });
            let panel = pn_ui::prelude::SavePanel { title: ui.cmds.label(id), name, extensions: vec![ext.into()], ..Default::default() };
            s.audio.field_mix = Some((what, ui.plat.save_panel(panel)));
        }
        "audio.unitWindow" => audio::units::toggle(s, ui),
        "audio.arm" => {
            if let Some(id) = armable(s) {
                audio::voice::arm(s, ui, id);
                let track = s.seq().map(|q| q.track_label(id)).unwrap_or_default();
                let what = format!("{} · {track}", tr("audio.arm").text);
                s.say(ui, trf(if audio::voice::armed(s, id) { "said.on" } else { "said.off" }, &[("what", &what)]));
            }
        }
        "bus.add" => {
            // the selected strips go through it
            let from: Vec<String> = s.sel.iter().filter(|o| audio::strip_id(o).is_some_and(|i| i != 0) && s.seq().is_some_and(|q| q.feed(audio::strip_id(o).unwrap_or(0)).is_some())).map(|o| s.addr(o)).collect();
            let mut a = json!({"op": "add"});
            if !from.is_empty() {
                a["sources"] = json!(from)
            }
            let r = s.run(ui, "audio_bus", a);
            if let Some(id) = r.and_then(|o| o.json["bus"].as_str()?.strip_prefix("bus:")?.parse().ok()) {
                s.sel.replace(Obj::Bus(id));
                s.held = true;
            }
        }
        "audio.normalize" => normalise(s, ui),
        "audio.analyse" => loud::analyse(s, ui),
        "audio.loudnessReset" => {
            s.audio.loud.reset();
            if let Some(p) = s.app.engine.sound.opened() {
                p.reset_loudness();
            }
            s.audio.loudness = Default::default();
            ui.repaint();
        }
        // (on the Photo page: the photos of the last time again, unless the new job is seen there, whose button adds it)
        "job.quick" | "job.add" if s.page == crate::Page::Photo && (id == "job.quick" || !crate::layout::shown(ui, s.page, crate::layout::PanelId::Queue)) && crate::photo_out::again(s, ui) => {}
        "job.quick" => {
            if let Some(id) = queue::add(s, ui) {
                queue::start(s, ui, vec![id]);
            }
        }
        // several timelines that are chosen in the Browser, each as it is (short films that were cut out of a long one)
        "job.add" if several(s).len() > 1 => {
            let list = several(s);
            let name = format!("{} · {}", ui.cmds.label(id), trf("queue.n_timelines", &[("n", &list.len().to_string())]));
            let ops: Vec<serde_json::Value> = list.iter().map(|t| json!({"tool": "render", "args": {"op": "add", "timeline": format!("timeline:{t}"), "start": false}})).collect();
            s.run(ui, "batch", json!({"ops": ops, "label": name}));
        }
        "job.add" => {
            if let Some(id) = queue::add(s, ui) {
                s.sel.replace(Obj::Job(id));
                s.held = true;
            }
        }
        "job.render" => {
            let ids = if real.is_empty() && jobs.contains(&0) { queue::add(s, ui).into_iter().collect() } else { real };
            if !ids.is_empty() {
                queue::start(s, ui, ids);
            }
        }
        "job.renderAll" => {
            let ids = queue::to_render(s);
            queue::start(s, ui, ids);
        }
        "job.cancel" | "job.pause" | "job.resume" => {
            let op = &id[4..];
            let live = |i: &Id| s.job_status(*i).is_some_and(|x| x.live() && (op == "cancel" || x.paused == (op == "resume")));
            let mut ids: Vec<Id> = real.iter().copied().filter(live).collect();
            if ids.is_empty() {
                ids = s.f.p.queue.iter().map(|j| j.id).filter(live).collect();
            }
            for i in ids {
                s.run(ui, "render", json!({"op": op, "job": format!("job:{i}")}));
            }
        }
        "job.check" => {
            if let Some(i) = jobs.first() {
                queue::check(s, ui, *i);
            }
        }
        "job.copyLog" => {
            let text: Vec<String> = real.iter().map(|i| queue::log_text(s, *i)).filter(|t| !t.is_empty()).collect();
            ui.plat.set_clipboard_text(&text.join("\n"));
        }
        "job.removeDone" => {
            s.run(ui, "render", json!({"op": "clear"}));
        }
        _ => return false,
    }
    true
}
/// The track that Arm means: the selected audio track, else the armed one, else the first that is not locked.
fn armable(s: &Session) -> Option<Id> {
    let q = s.seq()?;
    let chosen = s.ids(Kind::Track).into_iter().find(|i| q.audio.iter().any(|t| t.id == *i && !t.locked));
    chosen.or(s.audio.voice.armed.first().map(|x| x.track)).or_else(|| q.audio.iter().find(|t| !t.locked).map(|t| t.id))
}
/// Selected clips with sound to the delivery target, else the main output.
fn normalise(s: &mut Session, ui: &mut Ui) {
    let clips: Vec<String> = s.ids(Kind::Clip).iter().filter_map(|i| s.clip_ref(*i).cloned()).filter(|c| audio::section::audible(&s.f.p, c)).map(|c| format!("clip:{}", c.id)).collect();
    let (target, limit) = loud::target(s);
    if !clips.is_empty() {
        let v = json!({"op": "normalize", "clips": clips, "mode": "lufs", "level": target, "max_true_peak": limit});
        audio::section::normalise(s, ui, v);
        return;
    }
    // the whole programme is measured: in the background, applied when done
    if s.audio.loud.running() {
        return;
    }
    let (app, here) = (s.app.clone(), s.app.here());
    let name = ui.cmds.label("audio.normalize");
    let (from, to) = match s.seq() {
        Some(q) => (q.mark_in.unwrap_or_default().secs(), q.mark_out.unwrap_or(q.duration()).secs()),
        None => return,
    };
    s.audio.loud.task = Some(s.tasks.spawn(name, "normalize", ui.waker(), move |task| {
        let progress = |x: f64, _: &str| task.progress(x as f32, "");
        let cancelled = || task.cancelled();
        let c = pn_commands::Ctx { actor: "person", progress: &progress, cancelled: &cancelled };
        let a = json!({"op": "normalize", "target": "master", "mode": "lufs", "level": target, "max_true_peak": limit, "from": from, "to": to});
        app.for_project(&here, || app.call(&c, "audio_process", a))?;
        Ok(())
    }));
}
