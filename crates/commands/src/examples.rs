//! Calls that work (mcp-introspect): for every tool at least one, shown by `schema_get(kind=tool)`; those of effects, transitions and generators are made
//! from their schemas. A test runs them (tests/nothing_there.rs), so what stands here is what can be called. The addresses are those that the descriptions
//! use: clip:12 and clip:13 are clips of the picture that touch nothing, clip:14 a clip with a transition, clip:15 footage, clip:21 sound, clip:31 a title,
//! clip:41 a subtitle; media:7 a picture, media:8 a recording of sound, media:10 another picture.
use pn_model::{ParamSchema, ParamType};
use serde_json::{Value, json};

/// Not run by the test, and why: it needs what a test must not touch or does not have.
pub const NOT_RUN: &[(&str, &str)] = &[
    ("ui_control", "the window"), ("ui_snapshot", "the window"), ("prefs", "the settings of the application"), ("audio_record", "a microphone"), ("media_proxy", "the encoder"), ("media_transcode", "the encoder"),
    ("render_in_place", "the encoder"), ("transcribe", "a recogniser"), ("media_search", "an index of footage"), ("motion_track", "footage that moves"), ("stabilize", "footage that moves"), ("lens", "footage with long lines"), ("mask", "footage that moves"),
    ("media_text", "a movie with subtitles"), ("assistants", "programs of this Mac"), ("audio_units", "plug-ins of this Mac"), ("openfx", "plug-ins of this Mac"), ("media_release", "a volume"), ("privacy", "footage with people"), ("variant", "footage that moves"), ("audio_monitor", "a sound device"),
];
/// Operations that open a microphone, a camera, the screen, a loudspeaker or another device of this Mac, look for one or ask the person for one ("" = all of a
/// tool). **No test calls them in passing, not even to see them refused**: a test that walks over the operations of the tools takes them from `walk`, or asks
/// `walkable` or `opens` (`every_walk_leaves_devices_alone`). (Beside it nothing that Cargo starts is given a device: `pn_base::person::devices`.)
pub const OPENS: &[(&str, &[&str])] = &[
    ("audio_record", &[""]),
    ("capture", &[""]),
    ("device", &[""]),
    ("audio_monitor", &["signal", "set"]),
    ("transcribe", &[""]),
    ("audio_process", &["tts"]),
    ("sound_library", &["audition", "stop"]),
];
/// Operations that play or wait, are the hand of a person in the window, run what somebody wrote, or reach other programs, plug-ins and disks of this Mac: nothing
/// for a walk either.
pub const WAITS: &[(&str, &[&str])] = &[
    ("playback", &[""]),
    ("transcript", &[""]),
    ("ui_control", &[""]),
    ("ui_snapshot", &[""]),
    ("collab", &["follow"]),
    ("job", &[""]),
    ("assistants", &[""]),
    // (it starts the Claude Code of the person, on their plan)
    ("chat", &[""]),
    ("audio_units", &[""]),
    ("openfx", &[""]),
    ("media_release", &[""]),
    ("hook", &["test"]),
    ("script", &["run", "intent"]),
    ("macro", &["run"]),
    ("recipe", &["run", "start", "next"]),
];
/// A call opens a device of this Mac (`OPENS`), whatever it is wrapped in.
pub fn opens(tool: &str, args: &Value) -> bool {
    within(OPENS, tool, args)
}
fn within(list: &[(&str, &[&str])], tool: &str, args: &Value) -> bool {
    let op = args["op"].as_str().unwrap_or("");
    match tool {
        "batch" => args["ops"].as_array().into_iter().flatten().any(|o| within(list, o["tool"].as_str().unwrap_or(""), &o["args"])),
        // (a command of the interface can be any of them)
        "command_run" => args["id"].as_str().is_some_and(|i| crate::find(i).is_none() || within(list, i, &args["args"])),
        _ => list.iter().any(|(t, ops)| *t == tool && ops.iter().any(|o| o.is_empty() || *o == op)),
    }
}
/// A test that walks over operations may call this one.
pub fn walkable(tool: &str, args: &Value) -> bool {
    !opens(tool, args) && !within(WAITS, tool, args) && !["discover", "wait", "listen"].contains(&args["op"].as_str().unwrap_or(""))
}
/// Every example, and every operation of every tool, that a test may call in passing.
pub fn walk() -> Vec<(String, Value)> {
    let mut all: Vec<(String, Value)> = EXAMPLES.iter().filter_map(|(t, a)| Some((t.to_string(), serde_json::from_str(a).ok()?))).collect();
    for t in crate::tools::all() {
        all.extend(t.ops.iter().map(|o| (t.name.to_string(), json!({"op": o}))));
        if t.ops.is_empty() {
            all.push((t.name.to_string(), json!({})))
        }
    }
    all.retain(|(t, a)| walkable(t, a));
    all
}
/// (tool, arguments)
pub const EXAMPLES: &[(&str, &str)] = &[
    ("app_info", r#"{"topic": "time"}"#),
    ("schema_get", r#"{"kind": "effect", "id": "gaussian_blur"}"#),
    ("schema_get", r#"{"kind": "errors"}"#),
    ("project_get", r#"{"fields": ["project", "timelines"]}"#),
    ("project", r#"{"op": "validate"}"#),
    ("project", r#"{"op": "save_copy", "path": "/Volumes/Work/film copy.pounce"}"#),
    ("project_settings", r#"{"op": "set", "values": {"rate": "25", "notes": "second cut"}}"#),
    ("history", r#"{"op": "list", "limit": 5}"#),
    ("prefs", r#"{"op": "set", "values": {"language": "zh"}}"#),
    ("timeline", r#"{"op": "guides", "guides": [{"upright": true, "at": 0.25}, {"at": 0.9, "color": "green", "locked": true}]}"#),
    ("timeline", r#"{"op": "create", "name": "Trailer", "rate": "25", "size": [1920, 1080]}"#),
    ("timeline", r#"{"op": "set_range", "in": "1s", "out": "3s"}"#),
    ("keyframe", r#"{"op": "policy", "target": "clip:12", "mode": "edges"}"#),
    ("marker", r#"{"op": "add", "at": "2s", "name": "sky", "shapes": [{"kind": "arrow", "points": [[0.3, 0.6], [0.5, 0.4]]}]}"#),
    ("edit", r#"{"op": "set", "clips": ["clip:12"], "role": "music"}"#),
    ("timeline", r#"{"op": "cleanup", "arrange": "lowest"}"#),
    ("timeline", r#"{"op": "merge", "from": "timeline:4"}"#),
    ("timeline_get", r#"{"from": "1s", "to": "3s", "tracks": ["V1"]}"#),
    ("timeline_build", r#"{"op": "media", "media": ["media:7", "media:10"]}"#),
    ("timeline_compare", r#"{"a": "timeline:4", "b": "timeline:3"}"#),
    ("timeline_index", r#"{"op": "events", "tracks": ["V1"]}"#),
    ("timeline_backup", r#"{"op": "keep"}"#),
    ("select", r#"{"clips": ["track:V1"]}"#),
    ("place", r#"{"source": {"media": "media:7", "duration": "1s"}, "mode": "overwrite", "at": "1s", "track": "V1"}"#),
    ("place", r#"{"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}"#),
    ("place", r#"{"mode": "close_up", "at": "1s", "point": [0.5, 0.4], "duration": "1s"}"#),
    ("edit", r#"{"op": "split", "at": "1s", "clips": ["clip:12"]}"#),
    ("edit", r#"{"op": "duplicate", "clips": ["clip:12"], "dt": "10s", "dtrack": 1, "mode": "overwrite"}"#),
    ("trim", r#"{"op": "resize", "clip": "clip:14", "edge": "tail", "delta": "-5f"}"#),
    ("track", r#"{"op": "set", "track": "V1", "values": {"name": "Pictures", "label": "green"}}"#),
    ("marker", r#"{"op": "add", "at": "1s", "name": "look here", "color": "green", "keywords": ["check"]}"#),
    ("speed", r#"{"op": "set", "clips": ["clip:15"], "percent": 50}"#),
    ("sizing", r#"{"op": "apply", "place": "output", "name": "2.39:1"}"#),
    ("immersive", r#"{"op": "get", "clips": ["clip:12"]}"#),
    ("photo", r#"{"op": "list", "text": "rating:>=3", "limit": 20}"#),
    ("deliver", r#"{"op": "credentials"}"#),
    ("lens", r#"{"op": "analyze", "clips": ["clip:12"], "at": "2s"}"#),
    ("compound", r#"{"op": "create", "clips": ["clip:12"], "name": "Opening"}"#),
    ("param_get", r#"{"target": "clip:12", "params": ["opacity", "position"]}"#),
    ("param_set", r#"{"target": "clip:12", "values": {"opacity": 80, "position": [100, 0]}}"#),
    ("param_set", r#"{"targets": ["clip:12", "clip:13"], "values": {"zoom": {"mul": 1.1}}}"#),
    ("keyframe", r#"{"op": "modifier", "target": "clip:12", "param": "position", "type": "shake", "params": {"amount": 6, "speed": 5, "seed": 2}}"#),
    ("keyframe", r#"{"op": "expression", "target": "clip:12", "param": "opacity", "expr": "50 + 50 * sin(time * 2)"}"#),
    ("keyframe", r#"{"op": "add", "target": "clip:12", "param": "opacity", "at": "20f", "value": 50}"#),
    ("fx", r#"{"op": "add", "clips": ["clip:13"], "type": "sharpen"}"#),
    ("transition", r#"{"op": "set", "clips": ["clip:14"], "edge": "head", "type": "cross_dissolve", "dur": "8f"}"#),
    ("title", r#"{"op": "add", "text": "Chapter one", "at": "4s", "dur": "1s", "track": "V2"}"#),
    ("title", r#"{"op": "set", "clips": ["clip:31"], "text": "Chapter two"}"#),
    ("title", r#"{"op": "from_clips", "clips": ["clip:15"], "mapping": {"text": "{clip}"}, "preset": "basic"}"#),
    ("subtitle", r#"{"op": "add", "text": "Good evening.", "at": "4s", "dur": "1s"}"#),
    ("generator", r#"{"op": "add", "type": "shape", "at": "1s", "track": "V2"}"#),
    ("grade", r#"{"op": "set_curve", "clip": "clip:12", "curve": "rgb", "points": [[0, 0], [0.4, 0.6], [1, 1]]}"#),
    ("grade", r#"{"op": "copy", "clip": "clip:12"}"#),
    ("grade_node", r#"{"op": "window_add", "clip": "clip:12", "node": "node:12/1", "shape": "circle"}"#),
    ("grade_version", r#"{"op": "add", "clips": ["clip:12"]}"#),
    ("grade_group", r#"{"op": "add", "clips": ["clip:12"], "name": "Night"}"#),
    ("still", r#"{"op": "grab", "clip": "clip:12"}"#),
    ("still_export", r#"{"op": "plan", "as": "clips", "clips": ["clip:12"]}"#),
    ("lut", r#"{"op": "apply", "clips": ["clip:12"], "lut": "builtin:teal_orange"}"#),
    ("color_manage", r#"{"op": "input", "ids": ["media:7"], "space": "display-p3"}"#),
    ("scope_read", r#"{"clips": ["clip:12"]}"#),
    ("frame_get", r#"{"op": "frame", "at": ["1s"], "width": 640}"#),
    ("frame_get", r#"{"op": "before_after", "clip": "clip:12"}"#),
    ("frame_save", r#"{"op": "frame", "at": ["1s"], "path": "/Volumes/Work/out/frame.png"}"#),
    ("frame_sheet", r#"{"op": "compare", "clip": "clip:12", "with": "neighbours"}"#),
    ("frame_compare", r#"{"a": "1s", "b": "3s"}"#),
    ("light_report", r#"{"from": "1s", "to": "3s", "step": 25}"#),
    ("comp", r#"{"op": "get", "comp": "comp:3"}"#),
    ("mask", r#"{"op": "object", "clip": "clip:15", "subject": "people"}"#),
    ("motion_track", r#"{"op": "run", "target": "window:9", "model": "region"}"#),
    ("stabilize", r#"{"op": "analyze", "clips": ["clip:15"], "smooth": 60}"#),
    ("privacy", r#"{"op": "find", "clips": ["clip:15"], "kinds": ["faces", "screens"]}"#),
    ("crop", r#"{"op": "aspect", "clips": ["clip:12"], "ratio": "1:1"}"#),
    ("pan_zoom", r#"{"op": "set", "clips": ["clip:14"], "preset": "zoom_in"}"#),
    ("fade", r#"{"op": "set", "clips": ["clip:12"], "in": "5f"}"#),
    ("duration", r#"{"op": "set", "clips": ["clip:13"], "by": "-5f"}"#),
    ("nudge", r#"{"op": "clips", "clips": ["clip:17"], "by": "2f"}"#),
    ("gap", r#"{"op": "list", "tracks": ["V2"]}"#),
    ("replace", r#"{"op": "clip", "clip": "clip:14", "source": {"media": "media:7"}}"#),
    ("match_frame", r#"{"op": "source", "clip": "clip:14", "at": "4.5s"}"#),
    ("take", r#"{"op": "add", "clip": "clip:14", "media": ["media:10"]}"#),
    ("multicam", r#"{"op": "create", "media": ["media:7", "media:10"], "method": "start", "name": "Stage"}"#),
    ("link", r#"{"op": "set", "target": "clip:14.opacity", "expression": "50 + 10"}"#),
    ("flag", r#"{"op": "add", "clips": ["clip:12"], "colors": ["pink"]}"#),
    ("playback", r#"{"op": "range", "from": "1s", "to": "3s"}"#),
    ("media_import", r#"{"paths": ["/Volumes/Work/still.png"], "as_sequence": false}"#),
    ("media_ingest", r#"{"paths": ["/Volumes/Work/still.png"], "to": "/Volumes/Work/out"}"#),
    ("media_get", r#"{"text": "rating:>=3"}"#),
    ("media_set", r#"{"op": "set", "ids": ["media:7"], "values": {"rating": 4, "keywords": ["sea"]}}"#),
    ("media_set", r#"{"op": "mark", "ids": ["media:8"], "in": "1s", "out": "2s"}"#),
    ("media_table", r#"{"op": "define", "name": "shoot_day", "kind": "choice", "choices": ["1", "2"]}"#),
    ("media_table", r#"{"op": "rows", "columns": ["name", "duration"]}"#),
    ("media_subclip", r#"{"op": "create", "id": "media:8", "in": "1s", "out": "2s", "name": "The answer"}"#),
    ("media_usage", r#"{"op": "list", "ids": ["media:7"]}"#),
    ("media_relink", r#"{"op": "suggest", "folders": ["/Volumes/Work"]}"#),
    ("media_browse", r#"{"op": "list", "path": "/Volumes/Work"}"#),
    ("media_analyze", r#"{"op": "sound", "ids": ["media:8"]}"#),
    ("media_search", r#"{"query": "mountain lake, golden"}"#),
    ("media_sync", r#"{"op": "angles", "at": "1s"}"#),
    ("media_sync", r#"{"op": "find", "ids": ["media:7", "media:8"], "method": "start", "reference": "media:8"}"#),
    ("media_proxy", r#"{"op": "generate", "ids": ["media:7"], "height": 720}"#),
    ("media_transcode", r#"{"op": "start", "ids": ["media:7"], "codec": "prores422"}"#),
    ("media_release", r#"{"ids": ["media:7"]}"#),
    ("media_location", r#"{"op": "get"}"#),
    ("media_manage", r#"{"op": "plan", "ids": ["media:7"]}"#),
    ("media_text", r#"{"op": "list", "id": "media:9"}"#),
    ("keywords", r#"{"op": "apply", "ids": ["media:7"], "names": ["sea"]}"#),
    ("shared_bin", r#"{"op": "create", "bin": "Music"}"#),
    ("bin_file", r#"{"op": "export", "bin": "bin:4", "path": "/Volumes/Work/out/Day 1.pouncebin"}"#),
    ("conform", r#"{"op": "report", "which": "all"}"#),
    ("vfx", r#"{"op": "list"}"#),
    ("interchange", r#"{"op": "export", "path": "/Volumes/Work/out/cut.edl", "track": "V1"}"#),
    ("render", r#"{"op": "add", "path": "/Volumes/Work/out/film.mov", "start": false}"#),
    ("render_preset", r#"{"op": "apply", "id": "hevc_4k", "job": "job:2"}"#),
    ("render_in_place", r#"{"op": "start", "clips": ["clip:12"], "codec": "prores422"}"#),
    ("job", r#"{"op": "get", "job": "job:2"}"#),
    ("tasks", r#"{"op": "list"}"#),
    ("cache", r#"{"op": "mark", "from": "1s", "to": "3s"}"#),
    ("perf_stats", r#"{}"#),
    ("audio_measure", r#"{"op": "loudness", "from": "1s", "to": "3s"}"#),
    ("audio_process", r#"{"op": "normalize", "clips": ["clip:21"]}"#),
    ("audio_automation", r#"{"op": "write", "target": "track:A1", "param": "volume", "points": [[0, 0], [2, -6]]}"#),
    ("audio_bus", r#"{"op": "add", "name": "Dialogue", "sources": ["A1"]}"#),
    ("audio_monitor", r#"{"op": "set", "mode": "mono"}"#),
    ("audio_record", r#"{"op": "start", "track": "A1", "at": "1s"}"#),
    ("audio_units", r#"{"op": "list", "text": "reverb"}"#),
    ("openfx", r#"{"op": "list", "text": "blur"}"#),
    ("model", r#"{"op": "list"}"#),
    ("sound_library", r#"{"op": "search", "text": "door"}"#),
    ("transcribe", r#"{"op": "create", "ids": ["media:8"], "language": "auto"}"#),
    ("transcript", r#"{"op": "get", "ids": ["media:8"]}"#),
    ("qc", r#"{"op": "pace", "long": "6s", "short": "10f"}"#),
    ("qc", r#"{"op": "visual", "from": "0.5s", "to": "1s", "images": false}"#),
    ("review", r#"{"op": "add", "at": "1s", "text": "too long"}"#),
    ("report", r#"{"op": "write", "list": "events", "path": "/Volumes/Work/out/events.csv"}"#),
    ("snapshot", r#"{"op": "add", "name": "after the first cut"}"#),
    ("diff", r#"{"op": "compare", "a": "snapshot:before", "as": "json"}"#),
    ("variables", r#"{"op": "set", "name": "client", "value": "Sea"}"#),
    ("variant", r#"{"op": "create", "shape": "9:16"}"#),
    ("cover", r#"{"op": "make", "at": "1s", "text": "Three days in the hills", "shape": ["16:9", "3:4"]}"#),
    ("assemble", r#"{"op": "judge", "render": false}"#),
    ("recipe", r#"{"op": "get", "id": "beat_montage"}"#),
    ("macro", r#"{"op": "set", "name": "Quiet", "steps": [{"tool": "param_set", "args": {"target": "track:A1", "values": {"volume": -6}}}]}"#),
    ("batch", r#"{"ops": [{"tool": "edit", "args": {"op": "split", "at": "1s"}}, {"tool": "marker", "args": {"op": "add", "at": "1s"}}]}"#),
    ("command_run", r#"{"id": "param_set", "args": {"target": "clip:12", "values": {"rotation": 7}}}"#),
    ("collab", r#"{"op": "lease", "objects": ["clip:12"], "note": "grading"}"#),
    ("library", r#"{"op": "list", "kind": "lut"}"#),
    ("project_package", r#"{"op": "contents"}"#),
    ("project_check", r#"{"op": "report"}"#),
    ("project_manager", r#"{"op": "library_list"}"#),
    ("project_template", r#"{"op": "list"}"#),
    ("assistants", r#"{"op": "list"}"#),
    ("chat", r#"{"op": "state"}"#),
    ("device", r#"{"op": "list"}"#),
    ("hook", r#"{"op": "list"}"#),
    ("script", r#"{"op": "examples"}"#),
    ("remote", r#"{"op": "state"}"#),
    ("capture", r#"{"op": "state"}"#),
    ("diagnostics", r#"{"op": "list"}"#),
    ("help", r#"{"op": "get", "id": "command:trim"}"#),
    ("ui_control", r#"{"op": "page", "name": "color"}"#),
    ("ui_snapshot", r#"{"kind": "image", "panel": "viewer"}"#),
];
/// Of a tool.
pub fn of(tool: &str) -> Vec<Value> {
    EXAMPLES.iter().filter(|x| x.0 == tool).map(|x| json!({"tool": tool, "args": serde_json::from_str::<Value>(x.1).unwrap_or_default()})).collect()
}
/// A value that is not the one it has: two of them make an example say something.
fn other(d: &pn_model::ParamDef) -> Option<Value> {
    let n = |x: f32| json!(((x as f64) * 1000.0).round() / 1000.0);
    Some(match d.ty {
        ParamType::Bool => json!(d.def[0] < 0.5),
        ParamType::Choice => json!(d.choices.iter().enumerate().find(|(i, c)| *i as f32 != d.def[0] && !c.is_empty())?.1),
        ParamType::Int => json!((d.smin + (d.smax - d.smin) * 0.75).round() as i64),
        ParamType::Float => n(d.smin + (d.smax - d.smin) * 0.75),
        _ => return None,
    })
}
/// Of an effect, a transition or a generator: how it is put there, with two of its values.
pub fn of_schema(kind: &str, domain: &str, s: &'static ParamSchema) -> Value {
    let values: serde_json::Map<String, Value> = s.defs.iter().filter_map(|d| Some((d.id.to_string(), other(d)?))).take(2).collect();
    match kind {
        "effect" if domain == "audio" => json!({"tool": "fx", "args": {"op": "add", "target": "track:A1", "type": s.id, "domain": "audio", "values": values}}),
        "effect" => json!({"tool": "fx", "args": {"op": "add", "clips": ["clip:12"], "type": s.id, "values": values}}),
        "transition" if s.id.starts_with("audio_") => json!({"tool": "transition", "args": {"op": "set", "clips": ["clip:21"], "edge": "head", "type": s.id, "dur": "8f", "values": values}}),
        "transition" => json!({"tool": "transition", "args": {"op": "set", "clips": ["clip:14"], "edge": "head", "type": s.id, "dur": "8f", "values": values}}),
        "generator" if s.id != "shape" && !s.id.starts_with("callout.") => json!({"tool": "place", "args": {"source": {"kind": "generator", "generator": s.id, "duration": "2s"}, "mode": "append"}}),
        _ => json!({"tool": "generator", "args": {"op": "add", "type": s.id, "at": "1s", "dur": "2s", "track": "V2", "values": values}}),
    }
}

#[cfg(test)]
mod walks {
    use super::*;
    /// The list names what there is; whatever the person's word to listen or to look is needed for is on it; and every test that walks over the operations of the
    /// tools asks it.
    #[test]
    fn every_walk_leaves_devices_alone() {
        for (t, ops) in OPENS.iter().chain(WAITS) {
            let d = crate::find(t).unwrap_or_else(|| panic!("{t}: there is no such tool"));
            ops.iter().filter(|o| !o.is_empty()).for_each(|o| assert!(d.ops.contains(o), "{t} has no {o}"));
        }
        for t in ["audio_record", "capture", "device"] {
            assert!(crate::find(t).unwrap().ops.iter().all(|o| !walkable(t, &json!({"op": o}))), "{t}");
        }
        assert!(!walkable("batch", &json!({"ops": [{"tool": "audio_record", "args": {"op": "start"}}]})) && !walkable("command_run", &json!({"id": "capture", "args": {"op": "record"}})) && !walkable("command_run", &json!({"id": "audio.record"})));
        let all = walk();
        assert!(all.len() > 300 && all.iter().all(|(t, a)| walkable(t, a)), "{}", all.len());
        // (they look at the tools, and call what they name themselves)
        const LOOK: &[&str] = &["b_doors", "b_replay_places", "b_faults", "b_mend39", "b_mend52", "b_mend57", "b_mend61_made", "b_one", "b_outside", "b_scripts", "group_graphs", "introspect", "judge42b_one", "judged6", "media_faults", "members", "nothing_there"];
        let mut bad = vec![];
        for c in ["commands", "views", "mcp", "pounce"] {
            let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(c).join("tests");
            for f in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "rs")) {
                let text = std::fs::read_to_string(&f).unwrap_or_default();
                let name = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                if text.contains("tools::all()") && !["examples::walk", "examples::opens"].iter().any(|w| text.contains(w)) && !LOOK.contains(&name.as_str()) {
                    bad.push(f.display().to_string())
                }
            }
        }
        assert!(bad.is_empty(), "they walk over the operations of the tools and do not ask examples::walkable or opens (or take examples::walk), so that they call what opens a microphone, a camera, the screen or a device:\n{}", bad.join("\n"));
    }
}
