//! `app_info topic=health`: what is wrong with this Mac right now (`pn_engine::health`), each with a command that helps.
use super::*;
use pn_engine::health::Fault;

/// What helps against a fault. The window offers the same.
pub fn helps(f: Fault) -> (&'static str, Value, &'static str) {
    let less = ("tasks", json!({"op": "pause", "all": true}), "nothing of the background work takes memory or decoders while it is paused (op=resume, all=true)");
    match f {
        Fault::Gpu => ("playback", json!({"op": "draw_again"}), "everything on the GPU is made anew once more; when it draws nothing then, save and start the Mac again"),
        Fault::GpuMemory | Fault::Memory | Fault::Decoder => less,
        Fault::Disk => ("cache", json!({"op": "clear", "what": "unused"}), "kept pictures that were not used lately go from the disk; or make room on it"),
        Fault::Volume => ("media_relink", json!({"op": "list"}), "connect the volume again, or say where the files are now"),
        Fault::Sound => ("prefs", json!({"op": "set", "values": {"audio_device": ""}}), "the sound goes to the output that the system uses"),
        Fault::Unkept => ("project", json!({"op": "save"}), "what is not saved goes into the file of the project"),
    }
}
/// The volume that is gone is that of the project's own file.
pub fn holds(app: &App, l: &pn_engine::health::Line) -> bool {
    l.fault == Fault::Volume && app.engine.doc.path().is_some_and(|p| p.starts_with(&l.what))
}
pub(super) fn health(app: &App) -> Value {
    let h = &app.engine.health;
    h.film(&app.engine.doc);
    let ago = |t: std::time::SystemTime| t.elapsed().map_or(0.0, |d| (d.as_secs_f64() * 10.0).round() / 10.0);
    let lines: Vec<Value> = h
        .list()
        .into_iter()
        .map(|l| {
            let (tool, args, what) = match holds(app, &l) {
                true => ("project", json!({"op": "save"}), "connect the volume again and save, or save the project elsewhere (path)"),
                false => helps(l.fault),
            };
            json!({"fault": l.fault, "of": l.what, "why": l.why, "since_s": ago(l.since), "helps": {"tool": tool, "args": args, "what": what}})
        })
        .collect();
    let over: Vec<Value> = h.past().into_iter().rev().map(|p| json!({"fault": p.fault, "of": p.what, "since_s": ago(p.since), "over_s": ago(p.until)})).collect();
    json!({"state": if lines.is_empty() { "well" } else { "trouble" }, "now": lines, "over": over, "note": "now: what is wrong with this Mac, each with a command that helps; over: what was, the last one first. Damaged or missing files are those of the media: media_get, project_check"})
}
/// `playback op=draw_again`.
pub(super) fn draw_again() -> Result<Value> {
    match pn_gpu::lost::ask(&|| false) {
        pn_gpu::lost::State::Well => Ok(json!({"gpu": "well", "made_anew": pn_gpu::lost::lives()})),
        _ => bail!("the GPU draws nothing, also after everything on it was made anew. What is not saved is kept; save the project and start the Mac again"),
    }
}
