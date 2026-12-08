//! Outputs of video cards as a command (hw-video-io): what is there, the viewer on one of them. A plug-in is code of another maker: only the person allows it.
use super::*;
use pn_engine::video_out::{self, Device};

fn shown(d: &Device) -> Value {
    let hdr: Vec<&str> = [("pq", d.pq), ("hlg", d.hlg)].into_iter().filter(|x| x.1).map(|x| x.0).collect();
    json!({"id": d.key(), "name": d.name, "formats": d.modes.iter().map(|m| m.name()).collect::<Vec<_>>(), "sound_channels": d.channels, "hdr": hdr})
}
/// The device that is meant.
fn found<'a>(all: &'a [Device], id: &str, not: &[(String, String)]) -> Result<&'a Device> {
    if let Some((file, why)) = not.first().filter(|_| all.is_empty()) {
        bail!("no video output: {file}: {why}")
    }
    let names = || all.iter().map(Device::key).collect::<Vec<_>>().join(", ");
    ensure!(!all.is_empty(), "there is no video output here: one needs a plug-in for its card in {}, which the person at this Mac allows in Settings, Connections", with_tilde(&video_out::folder().to_string_lossy()));
    match all {
        [one] if id.is_empty() => Ok(one),
        _ => all.iter().find(|d| d.key() == id || d.name == id).with_context(|| format!("there is no video output '{id}'; there are: {}", names())),
    }
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let out = &app.engine.video_out;
    let id = a.str("id").unwrap_or("").trim();
    let action = a.str("action").unwrap_or(if id.is_empty() { "state" } else { "start" });
    ensure!(action == "start" || a.get("format").is_none() && a.get("levels").is_none(), "format and levels are of action=start");
    let mut known = None;
    match action {
        "state" => {}
        "start" => {
            let (all, not) = video_out::devices();
            let d = found(&all, id, &not)?;
            let mode = video_out::choose(d, app.engine.playback.sequence().as_deref(), a.str("format").unwrap_or(""))?;
            out.start(d, mode, a.str("levels") == Some("full"))?;
            known = Some((all, not))
        }
        "stop" => _ = out.stop(),
        "allow" | "refuse" => {
            ensure!(crate::doors::person(app, c), "only the person at this Mac says which plug-in of a video card is run: in the settings. Nothing was done");
            ensure!(!id.is_empty(), "id is required: the file of the plug-in");
            let p = video_out::allow(id, action == "allow")?;
            if !p.allowed && out.status().is_some_and(|s| s.device.split('/').next() == Some(pn_media::allowed::name(&p.file))) {
                out.stop();
            }
            ensure!(action == "refuse" || p.allowed, "{} cannot be allowed: {}", p.file, p.why)
        }
        x => bail!("action of video_out: state, start, stop, allow or refuse, not '{x}'"),
    }
    let on = out.status();
    let mut o = json!({"on": on, "folder": with_tilde(&video_out::folder().to_string_lossy()), "plugins": video_out::plugins()});
    // (the card that is in use is not asked what else it is)
    if on.is_none() || known.is_some() {
        let (all, not) = known.unwrap_or_else(video_out::devices);
        o["devices"] = json!(all.iter().map(shown).collect::<Vec<_>>());
        if !not.is_empty() {
            o["problems"] = json!(not.iter().map(|(f, why)| json!({"plugin": f, "problem": why})).collect::<Vec<_>>())
        }
    }
    Ok(o)
}
