//! A recording ends in more ways than by its own Stop: a voice is spoken over a film that plays, so it ends where that stands still or goes elsewhere; and what is
//! recorded comes into the project that was open when it began. Whoever may not end a recording (`doors::ends`) does none of that while it goes on.
//! (Every place of the commands that moves what plays is in tests/b_mend39.rs, with what it is here.)
use crate::*;
use std::time::{Duration, Instant};

/// Another project takes the place of the open one.
const LEAVES: &[(&str, &[&str])] = &[("project", &["new", "open", "close", "activate", "recover", "revert"]), ("recipe", &["setup"])];
/// What plays stops, begins, goes elsewhere, or another timeline is shown. An operation of the window may be any of that.
const MOVES: &[(&str, &[&str])] = &[
    ("ui_control", &["play", "pause", "seek", "step", "command", "menu", "act", "gesture", "script", "stack", "page"]),
    ("command_run", &[""]),
    ("playback", &["range", "around", "again", "loop", "stop", "check"]),
    ("marker", &["next", "prev"]),
    ("match_frame", &["source", "timeline", "elsewhere", "uses"]),
    ("timeline", &["create", "from_media", "activate"]),
    ("timeline_build", &["media", "handles"]),
    ("assemble", &["montage", "rough_cut", "highlights", "apply"]),
    ("recipe", &["run"]),
    ("snapshot", &["restore"]),
    ("project", &["restore"]),
    // (one thing at a time is heard)
    ("sound_library", &["audition"]),
    // (it follows what comes in)
    ("device", &["timecode"]),
];
fn has(l: &[(&str, &[&str])], tool: &str, op: &str) -> bool {
    l.iter().any(|x| x.0 == tool && x.1.contains(&op))
}
/// This call puts another project in the place of the open one.
pub fn leaves(tool: &str, a: &Value) -> bool {
    has(LEAVES, tool, a["op"].as_str().unwrap_or(""))
}
/// This call moves or stops what plays, or may.
pub fn moves(tool: &str, a: &Value) -> bool {
    let may = match tool {
        "command_run" => a["id"].as_str().is_some_and(|i| i.contains('.')),
        "match_frame" => a["show"] == true,
        // (photos are a timeline of their own: what is not another page, by its id or its name, may be that one)
        "ui_control" if a["op"] == "page" => !a["name"].as_str().is_some_and(|n| ["media", "cut", "quick", "edit", "compose", "comp", "color", "colour", "audio", "deliver"].contains(&&*n.to_lowercase())),
        "timeline_build" => a["activate"] != false,
        _ => true,
    };
    may && has(MOVES, tool, a["op"].as_str().unwrap_or("")) || leaves(tool, a)
}
/// Refused while somebody records whose recording would end by it.
pub(crate) fn admit(app: &App, c: &Ctx, tool: &str, a: &Value) -> Result<()> {
    let (voice, capture) = (&app.engine.voice, &app.engine.capture);
    if voice.busy() && moves(tool, a) {
        doors::ends_recording(app, c, &voice.agent())?
    }
    if capture.busy() && leaves(tool, a) {
        doors::ends_recording(app, c, "")?
    }
    Ok(())
}
/// The same of a word of the transport that somebody (`by`) has put on a control.
pub(crate) fn control(app: &App, by: &str, word: &str) -> Result<()> {
    if !app.engine.voice.busy() || !matches!(word, "play" | "stop" | "play_stop" | "rewind" | "forward" | "to_start" | "to_end" | "jog" | "shuttle") {
        return Ok(());
    }
    let who = doors::in_name(app, by, "controls");
    app.activity.set_up("control", &who, || admit(app, &Ctx { actor: "person", ..Ctx::none() }, "ui_control", &json!({"op": "pause"})))
}
/// Another project takes the place of the open one: a voice is spoken over this one, and ends as Stop ends it while that is still here. A disk that does not answer is not waited for.
/// (A screen or a camera goes on until somebody ends it: what is worked in meanwhile may be what is shown.)
pub(crate) fn end(app: &App) {
    let voice = &app.engine.voice;
    if voice.busy() {
        voice.let_go()
    }
    let t = Instant::now();
    while voice.busy() && t.elapsed() < pn_engine::RECORDED {
        std::thread::sleep(Duration::from_millis(5))
    }
}
