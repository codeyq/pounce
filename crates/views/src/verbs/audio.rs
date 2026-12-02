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
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    let mine = id.starts_with("audio.") || id.starts_with("bus.") || id.starts_with("job.") || id.starts_with("quick.");
    if !mine && id != "media.show" {
        return false;
    }
    if !acts(phase) {
        return mine;
    }
    if crate::render_presets::run(s, ui, id) {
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
        "job.quick" => {
            if let Some(id) = queue::add(s, ui) {
                queue::start(s, ui, vec![id]);
            }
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
