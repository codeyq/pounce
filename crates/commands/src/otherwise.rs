//! How others say it. Somebody who knows editing, and not Pounce, calls a tool, an operation, an argument or a value by the name that other programs have for it. It is read here where the call
//! would be refused as it stands and only one thing can be meant; what it was read as is told with the answer. (The window says everything by its own name.) What can be meant in two ways is
//! refused as before, and what is no mistake of words but of measure (a zoom of 120, which is a factor) is done and told.
use crate::*;
use serde_json::Map;

type M = Map<String, Value>;

/// The tool and the arguments that are meant, where they are others than those that were given.
pub(crate) fn read(app: &App, tool: &str, v: &Value) -> Option<(String, Value)> {
    // (these hold the calls of others, which come by themselves)
    if matches!(tool, "batch" | "command_run") {
        return None;
    }
    let mut m = match v {
        Value::Object(m) => m.clone(),
        Value::Null => M::new(),
        _ => return None,
    };
    let (was, mut t) = (m.clone(), tool.to_string());
    if find(tool).is_none() {
        let (own, op) = a_tool(tool)?;
        t = own.into();
        if !op.is_empty() && !m.contains_key("op") {
            m.insert("op".into(), json!(op));
        }
    }
    an_operation(&mut t, &mut m);
    if t == "fx" && m.get("op").is_some_and(|o| o == "add") && m.get("type").or_else(|| m.get("effect")).and_then(Value::as_str).is_some_and(|k| matches!(k.to_lowercase().as_str(), "letterbox" | "cinematic_bars" | "black_bars")) {
        bars(&mut t, &mut m)
    }
    find(&t)?;
    shape(app, &mut t, &mut m);
    let d = find(&t)?;
    arguments(d, &mut m);
    values(app, &t, &mut m);
    if let Some(two) = in_two(&t, &m) {
        return Some(("batch".into(), two));
    }
    (t != tool || m != was).then(|| (t, Value::Object(m)))
}
/// Values of a clip and of its grade that are set at once: both, as one step.
fn in_two(t: &str, m: &M) -> Option<Value> {
    let id = (t == "param_set").then(|| m.get("target")?.as_str()?.strip_prefix("clip:")).flatten()?;
    let v = m.get("values")?.as_object()?;
    let (video, node) = (pn_model::schemas::clip_video(), pn_model::schemas::node());
    let of_grade = |k: &str| (node.find(k).is_some() || matches!(k, "contrast" | "saturation" | "temp" | "tint")) && video.find(k).is_none();
    let (grade, rest): (M, M) = v.clone().into_iter().partition(|(k, _)| of_grade(k));
    if grade.is_empty() || rest.is_empty() {
        return None;
    }
    let call = |target: String, values: M| {
        let mut a = m.clone();
        ["dry_run", "expect_rev", "label"].iter().for_each(|k| drop(a.shift_remove(*k)));
        a.insert("target".into(), json!(target));
        a.insert("values".into(), Value::Object(values));
        json!({"tool": "param_set", "args": a})
    };
    let mut b = M::from_iter([("ops".to_string(), json!([call(format!("clip:{id}"), rest), call(format!("node:{id}/1"), grade)]))]);
    ["dry_run", "expect_rev", "label"].into_iter().filter_map(|k| Some((k.to_string(), m.get(k)?.clone()))).for_each(|(k, x)| drop(b.insert(k, x)));
    Some(Value::Object(b))
}
/// What it was read as, in a line.
pub(crate) fn told(tool: &str, v: &Value) -> String {
    let m = v.as_object();
    let op = v["op"].as_str().map(|o| format!("op={o}")).into_iter();
    let names = m.into_iter().flat_map(|m| m.keys()).filter(|k| !matches!(k.as_str(), "op" | "timeline" | "dry_run" | "expect_rev" | "label")).cloned();
    format!("read as {tool}({})", op.chain(names).collect::<Vec<_>>().join(", "))
}
fn has(m: &M, k: &[&str]) -> bool {
    k.iter().any(|k| m.contains_key(*k))
}
fn a_tool(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name.to_lowercase().as_str() {
        "undo" => ("history", "undo"),
        "music" | "compose" | "compose_music" | "generate_music" | "make_music" | "background_music" | "bgm" => ("sound_library", "compose"),
        "redo" => ("history", "redo"),
        "split" | "razor" | "blade" => ("edit", "split"),
        "delete" => ("edit", "delete"),
        "ripple_delete" => ("edit", "ripple_delete"),
        "add_title" | "add_text" | "text" | "titles" => ("title", "add"),
        "add_subtitle" | "add_caption" => ("subtitle", "add"),
        "subtitles" | "captions" | "caption" => ("subtitle", ""),
        "add_transition" => ("transition", "add"),
        "transitions" => ("transition", ""),
        "add_effect" => ("fx", "add"),
        "effect" | "effects" => ("fx", ""),
        "add_marker" => ("marker", "add"),
        "markers" => ("marker", ""),
        "add_track" => ("track", "add"),
        "tracks" => ("track", ""),
        "timelines" | "sequence" => ("timeline", ""),
        "keyframes" => ("keyframe", ""),
        "set_speed" | "retime" => ("speed", "set"),
        "save" => ("project", "save"),
        "stabilise" | "stabilization" => ("stabilize", ""),
        "thumbnail" | "thumbnails" | "covers" | "poster" | "make_cover" | "make_thumbnail" => ("cover", ""),
        _ => return None,
    })
}
/// The operation, where none is said or the tool has none of that name.
fn an_operation(t: &mut String, m: &mut M) {
    let Some(d) = find(t).filter(|d| !d.ops.is_empty()) else { return };
    let clip = has(m, &["clip", "clips", "target"]);
    let Some(op) = m.get("op").and_then(Value::as_str).map(str::to_lowercase) else {
        if m.contains_key("op") {
            return;
        }
        let one = match d.name {
            "title" if has(m, &["text"]) => "add",
            "subtitle" if has(m, &["items", "lines", "subtitles", "captions"]) => "add_many",
            "subtitle" if has(m, &["text"]) => "add",
            "transition" if clip || has(m, &["edits", "track", "between"]) => "add",
            "marker" if has(m, &["at", "time"]) => "add",
            "fx" if has(m, &["type", "effect"]) && clip => "add",
            "speed" if clip && has(m, &["percent", "speed", "rate"]) => "set",
            "pan_zoom" if has(m, &["preset", "start"]) => "set",
            "crop" if has(m, &["left", "right", "top", "bottom"]) => "set",
            "crop" if has(m, &["ratio", "aspect"]) => "aspect",
            "stabilize" if clip => "analyze",
            "variant" if has(m, &["shape", "aspect", "ratio", "size"]) => "create",
            "cover" if has(m, &["text", "title", "headline", "at", "time", "shape", "aspect", "ratio", "style"]) => "make",
            "frame_get" if m.get("at").or_else(|| m.get("time")).is_some_and(Value::is_array) => "grid",
            "frame_get" if clip || has(m, &["at", "time"]) => "frame",
            "keyframe" if has(m, &["value", "v", "vec"]) => "add",
            "fade" if has(m, &["in", "out", "fade_in", "fade_out"]) => "set",
            "pan_zoom" if clip && has(m, &["type", "style"]) => "set",
            "lut" if has(m, &["lut", "look", "name"]) && clip => "look",
            "render" if has(m, &["path", "output", "preset"]) => "add",
            "nudge" if clip => "clips",
            "compound" if clip => "create",
            "multicam" if has(m, &["media", "angles"]) => "create",
            "multicam" if has(m, &["angle"]) => "switch",
            "history" | "job" if m.is_empty() => "list",
            "help" if has(m, &["query", "text"]) => "search",
            "project_settings" if !m.is_empty() => "set",
            "generator" if has(m, &["type", "generator"]) => "add",
            "duration" if clip => "set",
            _ => return,
        };
        m.insert("op".into(), json!(one));
        return;
    };
    if d.ops.contains(&op.as_str()) {
        return;
    }
    let first = |m: &M, l: &[&str]| l.iter().find_map(|k| m.get(*k).cloned());
    let other = match (d.name, op.as_str()) {
        ("title" | "subtitle" | "marker" | "track" | "fx" | "transition" | "keyframe", "create" | "new" | "insert" | "put") => "add",
        ("timeline" | "variant", "add" | "new" | "make") => "create",
        ("cover", "create" | "add" | "new" | "generate" | "render") => "make",
        ("cover", "suggest" | "candidates" | "best" | "list" | "pick" | "search") => "find",
        ("edit", "remove") => "delete",
        ("edit", "razor" | "blade") => "split",
        ("edit", "mute") => "disable",
        ("edit", "close_gaps") => "close_all_gaps",
        ("edit", "unmute") => "enable",
        ("crop", "letterbox") if clip => "aspect",
        ("crop", "letterbox") => {
            bars(t, m);
            return;
        }
        // (a tool of its own, which asks how)
        ("edit", "trim") => {
            *t = "trim".into();
            m.shift_remove("op");
            return;
        }
        ("render", "export" | "queue" | "create" | "new") => "add",
        ("speed", "slow") if has(m, &["percent", "speed", "rate"]) => "set",
        ("speed", "reverse") if !has(m, &["percent", "speed", "rate"]) => {
            m.insert("percent".into(), json!(-100));
            "set"
        }
        ("edit", "undo" | "redo") => {
            *t = "history".into();
            return;
        }
        // what is put into a timeline is placed
        ("edit", "insert" | "append" | "overwrite") if has(m, &["media", "source"]) => {
            *t = "place".into();
            m.shift_remove("op");
            m.insert("mode".into(), json!(op));
            return;
        }
        ("timeline", "list" | "get") => {
            *t = "project_get".into();
            *m = M::from_iter([("fields".to_string(), json!(["timelines"]))]);
            return;
        }
        ("track", "mute" | "unmute" | "solo" | "unsolo" | "lock" | "unlock") => {
            let on = !op.starts_with("un");
            let k = match op.trim_start_matches("un") {
                "mute" => "muted",
                "lock" => "locked",
                _ => "solo",
            };
            m.insert("values".into(), json!({k: on}));
            "set"
        }
        ("track", "rename") if has(m, &["name"]) => {
            let n = m.shift_remove("name");
            m.insert("values".into(), json!({"name": n}));
            "set"
        }
        // the primaries of clips are those of their first node
        ("grade", "set" | "adjust" | "primary" | "primaries") if has(m, &["values", "params"]) => {
            let l = match first(m, &["clips", "clip", "target"]) {
                Some(Value::Array(l)) => l,
                Some(x) => vec![x],
                None => return,
            };
            let nodes: Vec<Value> = l.iter().filter_map(|x| Some(json!(format!("node:{}/1", x.as_str()?.strip_prefix("clip:")?)))).collect();
            if nodes.len() != l.len() {
                return;
            }
            let v = first(m, &["values", "params"]);
            *t = "param_set".into();
            *m = M::from_iter([("targets".to_string(), json!(nodes)), ("values".to_string(), json!(v))].into_iter().chain(["timeline", "dry_run", "expect_rev", "label"].into_iter().filter_map(|k| Some((k.to_string(), m.get(k)?.clone())))));
            return;
        }
        ("audio_process", "fade_in" | "fade_out") => {
            let Some(x) = first(m, &["dur", "duration", "length", "seconds", "secs"]) else { return };
            ["dur", "duration", "length", "seconds", "secs"].iter().for_each(|k| drop(m.shift_remove(*k)));
            m.insert(if op == "fade_in" { "in" } else { "out" }.into(), x);
            *t = "fade".into();
            "set"
        }
        ("audio_process", "duck" | "ducking") => {
            let Some(x) = first(m, &["track", "target", "music"]).and_then(|x| Some(x.as_str()?.trim_start_matches("track:").to_string())) else { return };
            *t = "param_set".into();
            *m = M::from_iter([("target".to_string(), json!(format!("track:{x}"))), ("values".to_string(), json!({"duck_on": true}))]);
            return;
        }
        ("audio_process", "denoise" | "noise_reduction" | "reduce_noise" | "voice_isolation" | "isolate_voice") if clip => {
            *t = "fx".into();
            m.insert("type".into(), json!("voice_isolation"));
            m.insert("domain".into(), json!("audio"));
            "add"
        }
        ("audio_process", "auto_duck") if has(m, &["music"]) => {
            m.insert("op".into(), json!("duck"));
            return an_operation(t, m);
        }
        ("timeline", "set_active" | "switch" | "open" | "select") => "activate",
        ("fade", "in" | "out") => {
            let Some(x) = first(m, &["dur", "duration", "length", "seconds", "secs"]) else { return };
            ["dur", "duration", "length", "seconds", "secs"].iter().for_each(|k| drop(m.shift_remove(*k)));
            m.insert(op.clone(), x);
            "set"
        }
        ("multicam", "cut" | "switch_angle" | "set_angle") if has(m, &["angle"]) => "switch",
        ("audio_process", "mix") => "auto_mix",
        ("audio_process", "silence" | "cut_silence" | "trim_silence" | "delete_silence") if clip => "remove_silence",
        ("motion_track", "track" | "start" | "track_point") => {
            if !m.contains_key("points") && let Some(x) = first(m, &["point", "xy"]) {
                ["point", "xy"].iter().for_each(|k| drop(m.shift_remove(*k)));
                m.insert("points".into(), json!([x]));
            }
            if m.contains_key("points") { "point" } else { "run" }
        }
        ("speed", "smooth_slow_motion" | "slow_motion" | "slowmo") if clip && has(m, &["percent", "speed", "rate"]) => {
            m.entry("mode").or_insert(json!("optical_flow"));
            "set"
        }
        ("edit", "group" | "link_clips") => "link",
        ("edit", "ungroup" | "detach_audio" | "detach" | "separate_audio") => "unlink",
        ("edit", "nest" | "compound" | "make_compound") => {
            *t = "compound".into();
            "create"
        }
        ("edit", "flip" | "mirror") if clip => {
            let up = first(m, &["direction", "axis"]).is_some_and(|x| x.as_str().is_some_and(|x| x.to_lowercase().starts_with('v') || x == "y"));
            let of = first(m, &["clips", "clip", "target"]);
            *t = "param_set".into();
            *m = M::from_iter([(if of.as_ref().is_some_and(Value::is_array) { "targets" } else { "target" }.to_string(), json!(of)), ("values".to_string(), json!({if up { "flip_v" } else { "flip_h" }: true}))]);
            return;
        }
        ("edit", "add_adjustment_layer" | "adjustment_layer" | "add_adjustment") => {
            let (at, d) = (first(m, &["at", "start", "time"]).unwrap_or(json!(0)), first(m, &["dur", "duration", "length"]).unwrap_or(json!(5)));
            *t = "place".into();
            *m = M::from_iter([("source".to_string(), json!({"kind": "adjustment", "duration": d})), ("mode".to_string(), json!("on_top")), ("at".to_string(), at)]);
            return;
        }
        ("grade", "bypass" | "off") => "disable",
        ("grade", "curve" | "curves") => "set_curve",
        ("still", "save" | "take" | "capture") => "grab",
        ("audio_measure", "peak" | "lufs" | "level" | "levels") => "loudness",
        ("audio_process", "eq" | "equalizer" | "compress" | "compressor" | "reverb" | "limiter" | "de_ess") if clip => {
            let k = match op.as_str() {
                "eq" | "equalizer" => "eq",
                "compress" | "compressor" => "compressor",
                "de_ess" => "deesser",
                o => o,
            }
            .to_string();
            *t = "fx".into();
            m.shift_remove("preset");
            m.insert("type".into(), json!(k));
            "add"
        }
        ("stabilize", "apply" | "add" | "start" | "run") => "analyze",
        // keyframes of a parameter, all of them
        ("keyframe", "set") if has(m, &["keys", "keyframes"]) && clip => {
            let Some(p) = first(m, &["param", "property", "parameter"]).and_then(|x| x.as_str().map(str::to_string)) else { return };
            let l: Option<Vec<Value>> = first(m, &["keys", "keyframes"]).as_ref().and_then(Value::as_array).map(|l| {
                let one = |x: &Value| { let of = |k: &[&str]| k.iter().find_map(|k| x.get(*k).cloned()); Some(json!({"t": of(&["t", "time", "at"])?, "v": of(&["v", "value"])?})) };
                l.iter().filter_map(one).collect()
            });
            let (Some(l), Some(of)) = (l.filter(|l| !l.is_empty()), first(m, &["target", "clip", "clips"])) else { return };
            let of = of.as_array().and_then(|l| l.first().cloned()).unwrap_or(of);
            *t = "param_set".into();
            *m = M::from_iter([("target".to_string(), of), ("values".to_string(), json!({p: {"keys": l}}))]);
            return;
        }
        ("grade", "balance" | "auto_balance" | "white_balance" | "auto_white_balance") => "auto",
        ("grade", "apply_lut" | "lut" | "apply_look") if has(m, &["lut", "look"]) => {
            *t = "lut".into();
            "look"
        }
        ("project", "info" | "get" | "status") => {
            *t = "project_get".into();
            m.shift_remove("op");
            return;
        }
        ("render", "status" | "list" | "jobs") => {
            *t = "job".into();
            "list"
        }
        ("photo", "rate" | "star" | "stars" | "flag" | "rating" | "keyword" | "keywords") => "tag",
        ("photo", "auto_tone" | "auto_enhance" | "enhance") => "tone",
        ("photo", "develop" | "as_camera") => "auto",
        ("photo", "preview" | "export_preview" | "preview_export") => "export_look",
        ("photo", "best" | "pick_best" | "cull" | "pick") => "sharpest",
        ("photo", "geotag" | "set_location" | "gps" | "place") => "locate",
        ("photo", "undo" | "redo") => {
            *t = "history".into();
            return;
        }
        ("photo", "filter" | "search" | "find") if has(m, &["text", "query"]) => {
            if let Some(x) = m.shift_remove("query") {
                m.insert("text".into(), x);
            }
            "list"
        }
        ("photo", "copy" | "sync" | "copy_settings" | "apply") if has(m, &["from"]) && has(m, &["to", "ids"]) => {
            if let Some(x) = m.shift_remove("to") {
                m.insert("ids".into(), x);
            }
            "paste"
        }
        ("photo", "crop" | "rotate" | "straighten" | "adjust" | "set" | "filter" | "look") => {
            // what it is called is one of the values
            if let Some(x) = first(m, &[op.as_str(), "ratio", "aspect", "degrees", "angle", "value", "amount", "lut", "preset"]).filter(|_| !has(m, &["values"])) {
                [op.as_str(), "ratio", "aspect", "degrees", "angle", "value", "amount", "lut", "preset"].iter().for_each(|k| drop(m.shift_remove(*k)));
                let k = match op.as_str() {
                    "rotate" => "turn",
                    "straighten" => "straighten",
                    "filter" | "look" => "look",
                    _ => "aspect",
                };
                m.insert("values".into(), json!({k: x}));
            }
            "edit"
        }
        (_, o) => match alike(d, o) {
            Some(o) => o,
            None => return,
        },
    };
    m.insert("op".into(), json!(other));
}
/// The one operation of a tool that a word means: it is a word of it, or another word for it.
fn alike(d: &ToolDef, op: &str) -> Option<&'static str> {
    // (one of several words that is misspelt is none of them)
    if d.ops.iter().any(|o| o.contains('_') && (op.starts_with(o) || o.starts_with(op) && !o[op.len()..].starts_with('_'))) {
        return None;
    }
    let words = |x: &str| -> Vec<String> { x.split(['_', '-', ' ']).map(str::to_string).collect() };
    let (own, one) = (words(op), |f: &dyn Fn(&[String]) -> bool| { let mut l = d.ops.iter().filter(|o| f(&words(o))); match (l.next(), l.next()) { (Some(o), None) => Some(*o), _ => None } });
    // the same words the other way round
    let sorted = |v: &[String]| { let mut v = v.to_vec(); v.sort(); v };
    if own.len() > 1 && let Some(o) = one(&|o| sorted(o) == sorted(&own)) {
        return Some(o);
    }
    // another word for it
    const SAME: &[&[&str]] = &[&["add", "create", "new", "insert", "put", "make", "apply"], &["remove", "delete"], &["set", "update", "change", "modify", "adjust"], &["list", "get", "state", "find", "show", "info", "status"]];
    if let Some(o) = SAME.iter().find(|g| g.contains(&op)).and_then(|g| g.iter().find_map(|w| d.ops.iter().find(|o| *o == w))) {
        return Some(o);
    }
    // one of its words is one, or it is a word of one alone, which takes nothing away
    one(&|o| o.len() == 1 && own.contains(&o[0])).or_else(|| one(&|o| own.len() == 1 && o.contains(&own[0]) && !matches!(o[0].as_str(), "remove" | "delete" | "clear")))
}
/// Photos: which ones, how large, and their values.
fn a_photo(app: &App, op: &str, m: &mut M) {
    let all = |x: &Value| x.as_str() == Some("all") || x.as_array().is_some_and(|l| l.len() == 1 && l[0] == "all");
    if op == "album" && m.get("ids").is_some_and(all) {
        let p = app.project();
        let quiet = p.quiet_bins();
        let ids: Vec<String> = p.media.values().filter(|x| x.info.is_still() && !quiet.contains(&x.bin)).map(|x| format!("media:{}", x.id)).collect();
        m.insert("ids".into(), json!(ids));
    }
    for k in ["photos", "photo", "media", "clips", "clip", "id"] {
        if !has(m, &["ids"]) && let Some(x) = m.shift_remove(k) {
            m.insert("ids".into(), if x.is_array() { x } else { json!([x]) });
        }
    }
    // what others call a border, and the shape of it
    if op.starts_with("export") {
        for (own, all) in [("border", &["frame", "frame_style", "border_style"][..]), ("border_shape", &["aspect", "aspect_ratio", "ratio", "shape"]), ("border_words", &["border_text", "caption"])] {
            for k in all {
                if !has(m, &[own]) && m.get(*k).is_some_and(Value::is_string) && let Some(x) = m.shift_remove(*k) {
                    m.insert(own.into(), x);
                }
            }
        }
    }
    if op == "export" && !has(m, &["within"]) {
        for k in ["size", "max_size", "long_edge", "long_side", "resize", "width"] {
            if m.get(k).is_some_and(Value::is_number) && let Some(x) = m.shift_remove(k) {
                m.insert("within".into(), json!({if k == "width" { "width" } else { "long" }: x}));
            }
        }
    }
    for k in ["path", "output", "to"] {
        if op == "export" && !has(m, &["folder"]) && m.get(k).is_some_and(Value::is_string) && let Some(x) = m.shift_remove(k) {
            m.insert("folder".into(), x);
        }
    }
    if op == "mask" && !has(m, &["part"]) {
        for k in ["type", "of", "subject"] {
            if let Some(x) = m.shift_remove(k) {
                m.insert("part".into(), x);
                break;
            }
        }
    }
    if op == "export" {
        if m.get("format").is_some_and(|x| x.as_str().is_some_and(|x| x.eq_ignore_ascii_case("jpg"))) {
            m.insert("format".into(), json!("jpeg"));
        }
        // (of a hundred)
        if let Some(q) = m.get("quality").and_then(Value::as_f64).filter(|q| *q >= 10.0 && *q <= 100.0) {
            m.insert("quality".into(), json!(q / 100.0));
        }
    }
    if op == "tag" && !has(m, &["rating"]) && let Some(x) = m.shift_remove("stars") {
        m.insert("rating".into(), x);
    }
    if op == "edit" {
        // a value that stands beside them (no argument of another operation)
        let args = schemas()[0].get("photo").and_then(|s| s["properties"].as_object());
        let more: Vec<String> = m.keys().filter(|_| has(m, &["ids", "album"])).filter(|k| args.is_none_or(|a| !a.contains_key(*k))).filter(|k| !has(m, &["values"]) || pn_model::schemas::node().find(k).is_some()).cloned().collect();
        for k in more {
            if let Some(x) = m.shift_remove(&k)
                && let Some(v) = m.entry("values").or_insert_with(|| json!({})).as_object_mut()
            {
                v.entry(k).or_insert(x);
            }
        }
        if let Some(v) = m.get_mut("values").and_then(Value::as_object_mut) {
            for (other, own) in [("temperature", "temp"), ("sharpness", "sharpening"), ("sharpen", "sharpening"), ("rotate", "turn"), ("rotation", "turn"), ("bw", "black_and_white"), ("monochrome", "black_and_white"), ("lut", "look"), ("preset", "look")] {
                if !v.contains_key(own) && let Some(x) = v.shift_remove(other) {
                    v.insert(own.into(), x);
                }
            }
            // (all of it, or none)
            if let Some(on) = v.get("black_and_white").and_then(Value::as_bool) {
                v.insert("black_and_white".into(), json!(if on { 100 } else { 0 }));
            }
            // a crop of a shape
            if v.get("crop").and_then(Value::as_str).is_some_and(|x| x.contains(':') || x == "original") && !v.contains_key("aspect") && let Some(x) = v.shift_remove("crop") {
                v.insert("aspect".into(), x);
            }
        }
    }
}
/// Bars above and below the whole film.
fn bars(t: &mut String, m: &mut M) {
    let r = ["ratio", "aspect", "shape"].iter().find_map(|k| m.get(*k)).map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).unwrap_or_else(|| "2.39".into());
    let r = if r.contains(':') { r } else { format!("{r}:1") };
    let keep: Vec<(String, Value)> = ["timeline", "dry_run", "expect_rev", "label"].into_iter().filter_map(|k| Some((k.to_string(), m.get(k)?.clone()))).collect();
    *t = "sizing".into();
    *m = M::from_iter([("op".to_string(), json!("apply")), ("place".to_string(), json!("output")), ("name".to_string(), json!(r))].into_iter().chain(keep));
}
/// What is one thing here and two there.
fn shape(app: &App, t: &mut String, m: &mut M) {
    let op = m.get("op").and_then(Value::as_str).unwrap_or("").to_string();
    match (t.clone().as_str(), op.as_str()) {
        ("photo", _) => a_photo(app, &op, m),
        // music by its mood
        ("sound_library", "compose") => {
            for k in ["mood", "genre", "type", "kind"] {
                if !has(m, &["style"]) && let Some(x) = m.shift_remove(k) {
                    m.insert("style".into(), x);
                }
            }
            for k in ["duration", "dur", "length", "seconds"] {
                if !has(m, &["secs"]) && m.get(k).is_some_and(Value::is_number) && let Some(x) = m.shift_remove(k) {
                    m.insert("secs".into(), x);
                }
            }
            let style = m.get("style").and_then(Value::as_str).map(|s| s.to_lowercase().replace([' ', '-'], "_"));
            let own = style.as_deref().and_then(|s| Some(match s {
                "lo_fi" | "chill" | "relaxed" | "relaxing" | "chillhop" | "cozy" | "jazz" | "jazzy" => "lofi",
                "calm" | "soft" | "warm" | "emotional" | "romantic" | "sentimental" | "sad" | "wedding" | "gentle" => "piano",
                "happy" | "energetic" | "pop" | "fun" | "cheerful" | "bright" | "upbeat_pop" | "sport" | "sports" => "upbeat",
                "acoustic" | "folk" | "ukulele" | "vlog" | "summer" | "tropical" | "sunny" => "travel",
                "epic" | "dramatic" | "trailer" | "inspiring" | "orchestral" | "inspirational" => "cinematic",
                "atmospheric" | "dreamy" | "meditation" | "drone" | "peaceful" => "ambient",
                "electronic" | "edm" | "techno" | "synth" | "house" | "corporate" | "technology" => "tech",
                _ => return None,
            }));
            own.map(|s| m.insert("style".into(), json!(s)));
        }
        // one subtitle, and several
        ("subtitle", "add") if has(m, &["items", "lines", "subtitles", "captions"]) && !has(m, &["text"]) => drop(m.insert("op".into(), json!("add_many"))),
        // at an end of a clip, not on every cut between several
        ("transition", "add") if has(m, &["edge"]) => drop(m.insert("op".into(), json!("set"))),
        ("transition", "add") if has(m, &["between"]) && !has(m, &["clips", "edits"]) => {
            if let Some([_, b]) = m.get("between").and_then(Value::as_array).map(|l| &l[..]) {
                let cut = b.as_str().map(|b| format!("{b}.head"));
                m.shift_remove("between");
                m.insert("edits".into(), json!([cut]));
            }
        }
        ("grade", "copy") if has(m, &["from"]) && has(m, &["to", "clips"]) => {
            if let Some(x) = m.shift_remove("to") {
                m.insert("clips".into(), x);
            }
            m.insert("op".into(), json!("apply"));
        }
        // a level is a number; of no clips it is that of the film
        ("audio_process", "normalize") if m.get("target").is_some_and(Value::is_number) && !has(m, &["level"]) => {
            if let Some(x) = m.shift_remove("target") {
                m.insert("level".into(), x);
            }
            if !has(m, &["clips", "clip"]) {
                m.insert("target".into(), json!("master"));
            }
        }
        // a part of a recording is said with it
        ("place", _) if m.get("source").or_else(|| m.get("media")).is_some_and(Value::is_string) && has(m, &["duration", "dur", "in", "out"]) && m.get("mode").is_none_or(|x| x != "close_up") => {
            let mut o = M::new();
            if let Some(x) = m.shift_remove("source").or_else(|| m.shift_remove("media")) {
                o.insert("media".into(), x);
            }
            for (k, own) in [("duration", "duration"), ("dur", "duration"), ("in", "in"), ("out", "out")] {
                if let Some(x) = m.shift_remove(k) {
                    o.insert(own.into(), x);
                }
            }
            m.insert("source".into(), Value::Object(o));
            shape(app, t, m)
        }
        // at a time, and not behind the last clip: above what is there, or on the track that is named where that is free
        ("place", _) if !has(m, &["mode"]) && has(m, &["at", "start", "time"]) => {
            let at = ["at", "start", "time"].iter().find_map(|k| m.get(*k)).and_then(seconds).map(Time::from_secs);
            let p = app.project();
            let free = match (p.active(), m.get("track"), at) {
                (Some(q), Some(x), Some(at)) => args::track_of(x, q).ok().and_then(|id| q.track(id)).is_some_and(|k| k.clips.iter().all(|c| c.end() <= at)),
                // (pictures go on the lowest track, where it is free from there on)
                (q, None, at) => {
                    let seen = m.get("source").or_else(|| m.get("media")).and_then(|x| id_of(x.get("media").unwrap_or(x))).and_then(|id| p.media.get(&id)).is_some_and(|x| x.info.has_video());
                    let lowest = seen && q.zip(at).is_some_and(|(q, at)| q.video.first().is_some_and(|k| !k.locked && k.clips.iter().all(|c| c.end() <= at)) && q.audio.first().is_none_or(|k| !k.locked && k.clips.iter().all(|c| c.end() <= at)));
                    return drop(m.insert("mode".into(), json!(if lowest { "overwrite" } else { "on_top" })));
                }
                _ => false,
            };
            if free {
                m.insert("mode".into(), json!("overwrite"));
            }
        }
        ("edit", "duplicate") if has(m, &["at"]) && !has(m, &["dt"]) => {
            let p = app.project();
            let l = match m.get("clips").or_else(|| m.get("clip")) {
                Some(Value::Array(l)) => l.clone(),
                Some(x) => vec![x.clone()],
                None => return,
            };
            let first = p.active().and_then(|q| l.iter().map(|x| Some(q.clip(id_of(x)?)?.start)).collect::<Option<Vec<_>>>()?.into_iter().min());
            if let (Some(a), Some(at)) = (first, m.get("at").and_then(seconds)) {
                m.shift_remove("at");
                m.insert("dt".into(), json!(((at - a.secs()) * 1e6).round() / 1e6));
            }
        }
        // on the cut that is there
        ("transition", "add" | "set") if has(m, &["at", "time"]) && !has(m, &["clips", "clip", "edits", "track"]) => {
            let p = app.project();
            let at = m.get("at").or_else(|| m.get("time")).and_then(seconds);
            let cuts = p.active().into_iter().flat_map(|q| &q.video).flat_map(|t| t.clips.windows(2).filter(|w| w[0].end() == w[1].start).map(|w| (w[1].start.secs(), w[1].id)));
            if let Some((at, (t, id))) = at.and_then(|at| Some((at, cuts.min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))?)))
                && (t - at).abs() < 0.5
            {
                m.shift_remove("at");
                m.shift_remove("time");
                m.insert("edits".into(), json!([format!("clip:{id}.head")]));
            }
        }
        ("timeline", "create") if !has(m, &["size"]) && has(m, &["width"]) && has(m, &["height"]) => {
            let (w, h) = (m.shift_remove("width"), m.shift_remove("height"));
            m.insert("size".into(), json!([w, h]));
        }
        ("timeline", "create") if !has(m, &["size"]) && has(m, &["resolution"]) => {
            let of = m["resolution"].as_str().and_then(|s| s.split_once(['x', 'X', '×'])).and_then(|(a, b)| Some([a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?]));
            if let Some(s) = of {
                m.shift_remove("resolution");
                m.insert("size".into(), json!(s));
            }
        }
        ("fx", "add") | ("audio_measure", _) if has(m, &["track"]) && !has(m, &["target", "clips", "clip"]) => {
            if let Some(x) = m.shift_remove("track") {
                m.insert("target".into(), json!(x.as_str().map_or(x.to_string(), |s| format!("track:{}", s.trim_start_matches("track:")))));
            }
        }
        // (it tells all of them)
        ("scope_read", _) => drop(m.shift_remove("type").or_else(|| m.shift_remove("scope"))),
        ("project_settings", "set") if !has(m, &["values"]) => {
            let more: Vec<String> = m.keys().filter(|k| !matches!(k.as_str(), "op" | "timeline" | "dry_run" | "expect_rev" | "label")).cloned().collect();
            let v: M = more.into_iter().filter_map(|k| m.shift_remove(&k).map(|x| (match k.as_str() { "fps" | "frame_rate" | "framerate" => "rate".into(), "resolution" => "size".into(), _ => k }, x))).map(|(k, x)| if k == "rate" && x.is_number() { (k, json!(x.to_string())) } else { (k, x) }).collect();
            if !v.is_empty() {
                m.insert("values".into(), Value::Object(v));
            }
        }
        // a generator is placed
        ("generator", "add") if m.get("type").or_else(|| m.get("generator")).and_then(Value::as_str).is_some_and(|k| pn_model::schemas::generator(k).is_some()) => {
            let k = m.shift_remove("type").or_else(|| m.shift_remove("generator"));
            let d = m.shift_remove("dur").or_else(|| m.shift_remove("duration")).unwrap_or(json!(5));
            let mut source = json!({"kind": "generator", "generator": k, "duration": d});
            let known = k.as_ref().and_then(Value::as_str).and_then(pn_model::schemas::generator);
            let more: Vec<String> = m.keys().filter(|x| known.is_some_and(|s| s.find(x).is_some())).cloned().collect();
            let mut v: M = more.into_iter().filter_map(|x| m.shift_remove(&x).map(|y| (x, y))).collect();
            if let Some(Value::Object(o)) = m.shift_remove("values") {
                v.extend(o)
            }
            if !v.is_empty() {
                source["params"] = Value::Object(v)
            }
            m.shift_remove("op");
            *t = "place".into();
            m.insert("source".into(), source);
            shape(app, t, m)
        }
        // the level of a track is a parameter of it
        ("track", "set") if has(m, &["volume", "pan"]) && has(m, &["track"]) && !has(m, &["values"]) => {
            let v: M = ["volume", "pan"].into_iter().filter_map(|k| m.shift_remove(k).map(|x| (k.to_string(), x))).collect();
            let of = m.shift_remove("track").map(|x| x.as_str().map_or(x.to_string(), |s| format!("track:{}", s.trim_start_matches("track:"))));
            m.shift_remove("op");
            *t = "param_set".into();
            m.insert("target".into(), json!(of));
            m.insert("values".into(), Value::Object(v));
        }
        ("transition", "add" | "set") if has(m, &["from"]) && has(m, &["to"]) && !has(m, &["clips", "edits"]) && [m.get("from"), m.get("to")].iter().all(|x| x.and_then(Value::as_str).is_some_and(|x| x.starts_with("clip:"))) => {
            m.shift_remove("from");
            let b = m.shift_remove("to");
            m.insert("edits".into(), json!([format!("{}.head", b.as_ref().and_then(Value::as_str).unwrap_or(""))]));
        }
        ("frame_get", _) if m.get("size").is_some_and(Value::is_array) && !has(m, &["width"]) => {
            if let Some(x) = m.shift_remove("size") {
                m.insert("width".into(), x[0].clone());
            }
        }
        // "50%"
        ("speed", "set") if m.get("mode").is_none() && m.get("quality").and_then(Value::as_str).is_some_and(|x| matches!(x, "nearest" | "blend" | "optical_flow" | "ml")) => {
            let q = m.shift_remove("quality");
            m.insert("mode".into(), json!(q));
            shape(app, t, m)
        }
        ("title", "add") if m.get("animation").or_else(|| m.get("anim")).is_some_and(Value::is_string) => {
            let k = m.shift_remove("animation").or_else(|| m.shift_remove("anim"));
            let v = m.entry("values").or_insert(json!({}));
            if let Some(v) = v.as_object_mut() && !v.contains_key("anim_in") {
                v.insert("anim_in".into(), json!(k));
                v.entry("anim_out").or_insert(json!(k));
            }
            shape(app, t, m)
        }
        ("speed", "set") if ["speed", "rate", "factor"].iter().any(|k| m.get(*k).and_then(Value::as_str).is_some_and(|x| x.trim().ends_with('%'))) && !has(m, &["percent"]) => {
            let k = ["speed", "rate", "factor"].into_iter().find(|k| m.contains_key(*k)).unwrap_or("speed");
            if let Some(x) = m[k].as_str().and_then(|x| x.trim().trim_end_matches('%').trim().parse::<f64>().ok()) {
                m.shift_remove(k);
                m.insert("percent".into(), json!(x));
            }
        }
        ("variant" | "cover", _) => {
            for k in ["shape", "aspect", "ratio", "format", "orientation"] {
                let s = match m.get(k).and_then(Value::as_str).map(str::to_lowercase).as_deref() {
                    Some("vertical" | "portrait" | "tall") => "9:16",
                    Some("square") => "1:1",
                    Some("horizontal" | "landscape" | "wide") => "16:9",
                    _ => continue,
                };
                m.insert(k.into(), json!(s));
            }
        }
        ("timeline", "create") if !has(m, &["size"]) => {
            let k = ["aspect", "shape", "ratio"].into_iter().find(|k| m.contains_key(*k));
            let of = k.and_then(|k| m[k].as_str()).and_then(|s| s.split_once([':', 'x', '/'])).and_then(|(a, b)| Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?)));
            if let (Some(k), Some((a, b))) = (k, of.filter(|x| x.0 > 0.0 && x.1 > 0.0 && (0.2..5.0).contains(&(x.0 / x.1)))) {
                let p = app.project();
                let short = p.default_w.min(p.default_h).max(16) as f64;
                let even = |v: f64| (v / 2.0).round() as u32 * 2;
                let size = if a > b { [even(short * a / b), even(short)] } else { [even(short), even(short * b / a)] };
                m.shift_remove(k);
                m.insert("size".into(), json!(size));
            }
        }
        _ => {}
    }
}
/// (tool, or none for all; what others call it; what it is called here), beside `args::OTHER_NAMES`.
const NAMES: &[(&str, &str, &str)] = &[
    ("", "params", "values"), ("", "parameters", "values"), ("", "properties", "values"), ("", "style", "preset"), ("", "start", "at"), ("", "begin", "at"), ("", "from", "at"), ("place", "media", "source"), ("", "clip", "target"),
    ("", "clips", "targets"), ("", "clip", "targets"), ("", "seconds", "dur"), ("marker", "text", "name"), ("marker", "title", "name"), ("track", "type", "kind"), ("fx", "name", "type"), ("transition", "name", "type"), ("transition", "kind", "type"),
    ("crop", "aspect", "ratio"), ("pan_zoom", "zoom", "amount"), ("speed", "factor", "speed"), ("lut", "look", "lut"), ("lut", "name", "lut"),
    ("media_get", "type", "kind"), ("multicam", "sync", "method"), ("multicam", "sync_by", "method"), ("media_sync", "sync", "method"), ("media_sync", "by", "method"),
    ("grade_node", "type", "kind"), ("mask", "type", "shape"), ("mask", "kind", "shape"), ("grade_node", "type", "shape"), ("grade", "point", "xy"), ("grade", "at_point", "xy"), ("grade", "to", "clips"), ("history", "steps", "count"), ("help", "query", "text"),
    ("timeline_get", "detail", "format"), ("compound", "title", "name"), ("trim", "side", "edge"), ("trim", "amount", "delta"), ("trim", "by", "delta"), ("trim", "frames", "delta"), ("nudge", "frames", "by"), ("nudge", "delta", "by"), ("duration", "duration", "length"), ("duration", "dur", "length"), ("title", "content", "text"), ("title", "title", "text"),
    ("title", "caption", "text"), ("title", "template", "preset"), ("title", "type", "preset"), ("keyframe", "property", "param"), ("keyframe", "parameter", "param"), ("pan_zoom", "type", "preset"), ("pan_zoom", "style", "preset"), ("fx", "settings", "values"), ("param_set", "id", "target"),
    ("param_get", "id", "target"), ("fx", "fx", "type"), ("fx", "category", "text"), ("marker", "comment", "note"), ("marker", "description", "note"), ("timeline", "fps", "rate"), ("timeline", "frame_rate", "rate"), ("media_get", "query", "text"), ("media_get", "search", "text"),
    ("select", "query", "clips"), ("select", "selector", "clips"), ("frame_get", "times", "at"), ("grade", "to", "reference"), ("grade", "reference_clip", "reference"), ("grade", "source", "reference"), ("audio_process", "target_lufs", "level"), ("audio_process", "target_level", "level"),
    ("place", "dur", "duration"), ("place", "length", "duration"), ("variant", "format", "shape"), ("variant", "orientation", "shape"), ("cover", "format", "shape"), ("cover", "orientation", "shape"), ("cover", "aspect", "shape"), ("cover", "ratio", "shape"), ("cover", "shapes", "shape"), ("cover", "title", "text"), ("cover", "headline", "text"), ("cover", "subtitle", "small"), ("cover", "tagline", "small"), ("cover", "time", "at"), ("cover", "position", "place"), ("cover", "preset", "style"), ("render", "format", "preset"), ("fade", "fade_in", "in"), ("fade", "fade_out", "out"), ("transition", "duration", "dur"), ("transition", "style", "type"), ("fx", "style", "type"),
];
/// Seconds, where a time says them plainly.
fn seconds(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().trim_end_matches('s').trim().parse().ok())
}
fn arguments(d: &ToolDef, m: &mut M) {
    let t = d.name;
    let op = m.get("op").and_then(Value::as_str).unwrap_or("").to_string();
    let Some(props) = schemas()[0].get(t).and_then(|s| s["properties"].as_object()) else { return };
    let takes = |k: &str| props.contains_key(k) && uses::takes(t, &op, k);
    let odd: Vec<String> = m.keys().filter(|k| !takes(k) && args::other_name_of(t, &op, k).is_none()).cloned().collect();
    // (what the tool has for other operations is meant by few names only)
    let often = |k: &str| !props.contains_key(k) || matches!(k, "clip" | "clips" | "start" | "end" | "at" | "time" | "from" | "to" | "until" | "in" | "out" | "media" | "text" | "title" | "type" | "kind" | "name" | "template" | "style" | "fx" | "duration" | "dur" | "length" | "lut" | "look");
    for k in odd.iter().filter(|k| often(k)) {
        // when it ends is how long it is, where it begins is said
        if matches!(k.as_str(), "end" | "to" | "until" | "out") && !takes("to") && !takes("until") && !has(m, &["dur", "duration"]) {
            let long = ["dur", "duration"].into_iter().find(|x| takes(x));
            let from = ["at", "from", "start", "begin", "time"].iter().find_map(|x| m.get(*x)).map_or(Some(0.0), seconds);
            if let (Some(long), Some(a), Some(b)) = (long, from, seconds(&m[k]))
                && b > a
            {
                m.shift_remove(k);
                m.insert(long.into(), json!(((b - a) * 1e6).round() / 1e6));
                continue;
            }
        }
        if matches!(k.as_str(), "in" | "out") && props.contains_key(k) {
            continue;
        }
        let others = args::OTHER_NAMES.iter().filter(|x| x.0 == k).map(|x| x.1).chain(NAMES.iter().filter(|x| (x.0.is_empty() || x.0 == t) && x.1 == k).map(|x| x.2));
        // (what it can hold)
        let holds = |o: &str, x: &Value| match props[o]["type"].as_str() {
            Some("boolean") => x.is_boolean(),
            Some("number" | "integer") => x.is_number() || x.as_str().is_some_and(|x| x.trim().parse::<f64>().is_ok()),
            Some("object") => x.is_object(),
            Some("array") => !x.is_object() && !x.is_boolean() && !x.is_null(),
            Some("string") => x.is_string() || x.is_number() || x.is_array(),
            _ => true,
        };
        let Some(own) = others.into_iter().find(|o| takes(o) && !m.contains_key(*o) && holds(o, &m[k])) else { continue };
        let list = props[own]["type"] == "array";
        // a list is not one of something
        if !list && m[k].as_array().is_some_and(|l| l.len() != 1) {
            continue;
        }
        if let Some(x) = m.shift_remove(k) {
            let x = match x {
                Value::Array(mut l) if !list => l.remove(0),
                x if k == "frames" && x.is_i64() => json!(format!("{x}f")),
                x => x,
            };
            m.insert(own.into(), x);
        }
    }
    // what is set is said beside what it is of
    if t == "param_set" && !m.contains_key("values") && has(m, &["target", "targets"]) {
        let name = ["param", "parameter", "property", "name"].into_iter().find(|k| m.get(*k).is_some_and(Value::is_string) && m.contains_key("value"));
        if let Some(k) = name {
            let (n, x) = (m.shift_remove(k), m.shift_remove("value"));
            if let Some(n) = n.as_ref().and_then(Value::as_str) {
                m.insert("values".into(), json!({n: x}));
            }
        } else {
            let more: Vec<String> = m.keys().filter(|k| !takes(k) && !matches!(k.as_str(), "op" | "param" | "value")).cloned().collect();
            let v: M = more.into_iter().filter_map(|k| m.shift_remove(&k).map(|x| (k, x))).collect();
            if !v.is_empty() {
                m.insert("values".into(), Value::Object(v));
            }
        }
    }
    if t == "track" && op == "set" {
        for (other, own) in [("mute", "muted"), ("muted", "muted"), ("lock", "locked"), ("locked", "locked"), ("solo", "solo"), ("name", "name"), ("height", "height")] {
            if !takes(other) && let Some(x) = m.shift_remove(other) {
                let v = m.entry("values").or_insert_with(|| json!({}));
                if let Some(v) = v.as_object_mut() {
                    v.entry(own).or_insert(x);
                }
            }
        }
    }
    // what is one of the values
    let kind = m.get("type").or_else(|| m.get("effect")).and_then(Value::as_str).unwrap_or("").to_string();
    // (a value that it cannot have is none of them)
    let can = |s: &pn_model::ParamSchema, k: &str, x: &Value| s.def(k).is_some_and(|d| x.as_f64().is_none_or(|x| (d.min as f64..=d.max as f64).contains(&x)));
    type Of = Box<dyn Fn(&str, &Value) -> bool>;
    let into: Option<(&str, Of)> = match (t, op.as_str()) {
        ("title", "add") | ("subtitle", "style") => Some(("values", Box::new(move |k, x| can(pn_model::schemas::title(), k, x) && (k != "position" || x.is_array() || x.as_str().is_some_and(|x| place(x).is_some()))))),
        ("fx", "add") => Some(("values", Box::new(move |k, x| pn_model::schemas::video_fx(&kind).or_else(|| pn_model::schemas::audio_fx(&kind)).is_some_and(|s| can(s, k, x))))),
        ("fx", "pip" | "collage") => Some(("values", Box::new(|_, _| true))),
        ("render", "add") => {
            let all = serde_json::to_value(pn_engine::export::ExportSettings::default()).unwrap_or_default();
            Some(("settings", Box::new(move |k, _| all.get(k).is_some())))
        }
        _ => None,
    };
    if let Some((into, of)) = into {
        let more: Vec<String> = m.keys().filter(|k| !takes(k) && args::other_name_of(t, &op, k).is_none() && !args::OTHER_NAMES.iter().any(|x| x.0 == **k && takes(x.1) && !m.contains_key(x.1)) && (!props.contains_key(*k) || matches!(k.as_str(), "size" | "position" | "color")) && of(k, &m[*k])).cloned().collect();
        if t == "title" && !m.contains_key("size") && let Some(x) = m.shift_remove("font_size").or_else(|| m.shift_remove("fontsize")) {
            let v = m.entry(into).or_insert_with(|| json!({}));
            if let Some(v) = v.as_object_mut() {
                v.entry("size").or_insert(x);
            }
        }
        for k in more {
            let Some(mut x) = m.shift_remove(&k) else { continue };
            if (t, k.as_str()) == ("title", "position")
                && let Some(y) = x.as_str().and_then(place)
            {
                x = json!(y)
            }
            let v = m.entry(into).or_insert_with(|| json!({}));
            if let Some(v) = v.as_object_mut() {
                v.entry(k).or_insert(x);
            }
        }
    }
}
/// Where a title stands, in words.
fn place(s: &str) -> Option<[f64; 2]> {
    Some(match s.to_lowercase().replace(['-', ' '], "_").as_str() {
        "center" | "centre" | "middle" => [0.5, 0.5],
        "top" => [0.5, 0.12],
        "bottom" => [0.5, 0.88],
        "lower_third" => [0.5, 0.78],
        _ => return None,
    })
}
/// "Cross Dissolve" for cross_dissolve.
fn as_id(s: &str) -> String {
    s.trim().to_lowercase().replace([' ', '-'], "_")
}
fn transition(s: &str) -> Option<&'static str> {
    Some(match s.to_lowercase().replace(['-', ' '], "_").as_str() {
        "dissolve" | "crossfade" | "cross_fade" | "crossdissolve" | "fade" => "cross_dissolve",
        "fade_to_black" | "dip_to_black" | "fade_from_black" | "fade_black" => "dip_to_color",
        "whip" => "whip_pan",
        "page_curl" | "page_peel" => "page_turn",
        "circle" | "circle_wipe" | "iris_wipe" => "iris",
        _ => return None,
    })
}
fn effect(s: &str) -> Option<&'static str> {
    Some(match s.to_lowercase().replace(['-', ' '], "_").as_str() {
        "blur" => "gaussian_blur",
        "grain" | "noise" | "film_noise" => "film_grain",
        "greenscreen" | "green_screen" | "keyer" => "chroma_key",
        "mosaic" | "pixelate" => "pixelate",
        _ => return None,
    })
}
/// Labels have sixteen colours; those that others have besides are the nearest of them.
fn label(s: &str) -> Option<&'static str> {
    Some(match s.to_lowercase().as_str() {
        "red" => "orange",
        "cyan" | "sky" | "turquoise" => "teal",
        "magenta" | "fuchsia" | "rose" => "pink",
        "lavender" => "violet",
        "mint" => "lime",
        "lemon" | "gold" => "yellow",
        "sand" => "tan",
        "cream" | "white" => "beige",
        "cocoa" => "chocolate",
        _ => return None,
    })
}
/// A preset of a render by what it is for, for a film of this size.
fn preset(app: &App, s: &str) -> Option<&'static str> {
    let p = app.project();
    let (w, h) = p.active().map_or((p.default_w, p.default_h), |q| (q.width, q.height));
    let (large, tall) = (w.max(h) > 2560, h > w);
    Some(match s.to_lowercase().replace(['-', ' ', '.'], "_").as_str() {
        "youtube" => if large { "youtube_4k" } else { "youtube_1080" },
        "b站" | "bilibili" => "bilibili_4k",
        "shorts" => "youtube_shorts",
        "reels" => "instagram_reels",
        "instagram" => if tall { "instagram_reels" } else { "instagram_feed" },
        "h264" | "h_264" | "mp4" | "web" => if large { "h264_4k" } else { "h264_1080" },
        "1080" | "1080p" => "h264_1080",
        "4k" => "h264_4k",
        "hevc" | "h265" | "h_265" => "hevc_4k",
        "prores" => "prores_422",
        "master" => "master_prores",
        "vertical" => if large { "vertical_4k" } else { "vertical_1080" },
        _ => return None,
    })
}
fn values(app: &App, t: &str, m: &mut M) {
    let op = m.get("op").and_then(Value::as_str).unwrap_or("").to_string();
    let put = |m: &mut M, k: &str, v: &str| drop(m.insert(k.into(), json!(v)));
    let text = |m: &M, k: &str| m.get(k).and_then(Value::as_str).map(str::to_string);
    let ends = schemas()[0].get(t).is_some_and(|s| s["properties"]["edge"]["enum"].as_array().is_some_and(|l| l.contains(&json!("head"))));
    if let Some(e) = text(m, "edge").filter(|_| ends) {
        match e.to_lowercase().as_str() {
            "start" | "begin" | "beginning" | "left" | "in" => put(m, "edge", "head"),
            "end" | "right" | "out" => put(m, "edge", "tail"),
            _ => {}
        }
    }
    match t {
        "transition" => {
            if let Some(k) = text(m, "type").filter(|k| pn_model::schemas::transition(k).is_none()) {
                match transition(&k) {
                    Some(k) => put(m, "type", k),
                    None if pn_model::schemas::transition(&as_id(&k)).is_some() => put(m, "type", &as_id(&k)),
                    None => {}
                }
            }
        }
        "fx" if op == "add" => {
            let key = if m.contains_key("type") { "type" } else { "effect" };
            let known = |k: &String| pn_model::schemas::video_fx(k).is_some() || pn_model::schemas::audio_fx(k).is_some();
            if let Some(k) = text(m, key).filter(|k| !known(k)) {
                match effect(&k).filter(|k| pn_model::schemas::video_fx(k).is_some()) {
                    Some(k) => put(m, key, k),
                    None if known(&as_id(&k)) => put(m, key, &as_id(&k)),
                    None => {}
                }
            }
        }
        // (of photos there are other presets)
        "render" if op == "add" && !has(m, &["photos"]) => {
            if let Some(k) = text(m, "preset").filter(|k| !pn_engine::job::preset_ids().contains(k)).and_then(|k| preset(app, &k)) {
                put(m, "preset", k)
            }
        }
        "fx" if op == "pip" => {
            if let Some(v) = m.get_mut("values").and_then(Value::as_object_mut) {
                for (other, own) in [("corner", "anchor"), ("position", "anchor"), ("size", "width"), ("scale", "width")] {
                    if !v.contains_key(own) && let Some(x) = v.shift_remove(other) {
                        // (of a hundred)
                        let x = if own == "width" { x.as_f64().filter(|x| *x > 0.0 && *x < 1.0).map_or(x, |x| json!((x * 1e4).round() / 100.0)) } else { x };
                        v.insert(own.into(), x);
                    }
                }
            }
        }
        "marker" | "edit" => {
            for key in ["color", "value"] {
                if let Some(k) = text(m, key).filter(|_| t == "marker" || op == "label").as_deref().and_then(label) {
                    put(m, key, k)
                }
            }
        }
        "multicam" | "media_sync" if text(m, "method").is_some_and(|x| matches!(x.to_lowercase().as_str(), "audio" | "sound" | "waveforms")) => put(m, "method", "waveform"),
        "mask" if op == "add" => {
            let k = match text(m, "shape").map(|x| x.to_lowercase()).as_deref() {
                Some("circle" | "oval" | "round") => "ellipse",
                Some("rect" | "square" | "box") => "rectangle",
                _ => return,
            };
            put(m, "shape", k)
        }
        "grade_node" if op == "window_add" => {
            let k = match text(m, "shape").map(|x| x.to_lowercase()).as_deref() {
                Some("ellipse" | "oval" | "round" | "radial") => "circle",
                Some("rectangle" | "rect" | "square" | "box") => "linear",
                _ => return,
            };
            put(m, "shape", k)
        }
        "grade_node" if op == "add" => {
            if text(m, "kind").is_some_and(|x| matches!(x.to_lowercase().as_str(), "serial" | "node" | "primary")) {
                put(m, "kind", "corrector")
            }
        }
        "grade" if op == "set_curve" => {
            if text(m, "curve").is_none() && !m.contains_key("curve") {
                put(m, "curve", "y")
            }
            if text(m, "curve").is_some_and(|x| matches!(x.to_lowercase().as_str(), "luma" | "luminance" | "master" | "lum")) {
                put(m, "curve", "y")
            }
        }
        "param_set" => {
            let node = |x: &str| x.starts_with("node:");
            if text(m, "target").as_deref().is_some_and(node) || m.get("targets").and_then(Value::as_array).is_some_and(|l| l.iter().all(|x| x.as_str().is_some_and(node))) {
                if let Some(v) = m.get_mut("values").and_then(Value::as_object_mut) {
                    if !v.contains_key("temp") && let Some(x) = v.shift_remove("temperature") {
                        v.insert("temp".into(), x);
                    }
                    // one number of a wheel is that of its master
                    for k in ["lift", "gamma", "gain"] {
                        if v.get(k).is_some_and(Value::is_number) && let Some(x) = v.get(k).cloned() {
                            v.insert(k.into(), json!({"master": x}));
                        }
                    }
                }
                return;
            }
            let clip = text(m, "target").is_some_and(|x| x.starts_with("clip:")) || m.get("targets").and_then(Value::as_array).is_some_and(|l| l.iter().all(|x| x.as_str().is_some_and(|x| x.starts_with("clip:"))));
            if !clip {
                return;
            }
            let (video, node) = (pn_model::schemas::clip_video(), pn_model::schemas::node());
            if let Some(v) = m.get_mut("values").and_then(Value::as_object_mut) {
                for (other, own) in [("scale", "zoom"), ("rotate", "rotation"), ("pos", "position"), ("flip_horizontal", "flip_h"), ("flip_vertical", "flip_v"), ("mirror", "flip_h"), ("level", "volume"), ("blend_mode", "blend"), ("temperature", "temp")] {
                    if video.find(other).is_none() && !v.contains_key(own) && let Some(x) = v.shift_remove(other) {
                        v.insert(own.into(), x);
                    }
                }
                if v.contains_key("x") && v.contains_key("y") && !v.contains_key("position") {
                    let (x, y) = (v.shift_remove("x"), v.shift_remove("y"));
                    v.insert("position".into(), json!([x, y]));
                }
            }
            // (what only a grade has is of the first node of the clip)
            let of_grade = |k: &String| (node.find(k).is_some() || matches!(k.as_str(), "contrast" | "saturation" | "temp" | "tint")) && video.find(k).is_none();
            let graded = m.get("values").and_then(Value::as_object).map_or(0, |v| v.keys().filter(|k| of_grade(k)).count());
            let all = graded > 0 && m["values"].as_object().is_some_and(|v| v.len() == graded);
            if all {
                let at = |x: &str| x.strip_prefix("clip:").map(|i| format!("node:{i}/1"));
                if let Some(x) = text(m, "target").as_deref().and_then(at) {
                    put(m, "target", &x)
                }
                if let Some(l) = m.get_mut("targets").and_then(Value::as_array_mut) {
                    l.iter_mut().for_each(|x| if let Some(n) = x.as_str().and_then(at) { *x = json!(n) })
                }
            }
        }
        _ => {}
    }
}
/// Numbers of another measure than the one that they are in, as far as can be told: what they are is said.
pub(crate) fn measures(tool: &str, v: &Value) -> Vec<String> {
    let mut out = vec![];
    let Some(of) = (tool == "param_set").then(|| v["values"].as_object()).flatten() else { return out };
    let target = v["target"].as_str().or_else(|| v["targets"][0].as_str()).unwrap_or("");
    let numbers = |x: &Value| -> Vec<f64> {
        match x {
            Value::Array(l) => l.iter().filter_map(Value::as_f64).collect(),
            x => x.as_f64().into_iter().collect(),
        }
    };
    for (k, x) in of {
        let n = numbers(x);
        let Some(one) = n.first().copied() else { continue };
        match k.as_str() {
            "zoom" if target.starts_with("clip:") && n.iter().any(|x| x.abs() >= 8.0) => out.push(format!("zoom is a factor, 1 as it fits: {one} is {one} times as large. {} % is {}", one, one / 100.0)),
            "opacity" if target.starts_with("clip:") && n.iter().all(|x| *x > 0.0 && *x <= 1.0) => out.push(format!("opacity is in percent, 100 is all of it: {one} is hardly seen. {} % is {}", one * 100.0, one * 100.0)),
            "contrast" | "saturation" if target.starts_with("node:") && n.iter().all(|x| *x > 0.0 && *x < 3.0) => out.push(format!("{k} goes from -100 to 100, 0 as shot: {one} is hardly seen")),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> std::sync::Arc<App> {
        App::new(pn_engine::Engine::new())
    }
    /// What somebody writes at the first go is what they mean; what is right as it is stays.
    #[test]
    fn what_others_say_is_read() {
        let a = app();
        for (tool, said, own, meant) in [
            ("undo", json!({}), "history", json!({"op": "undo"})),
            ("split", json!({"at": "2s"}), "edit", json!({"at": "2s", "op": "split"})),
            ("edit", json!({"op": "delete", "clip": "clip:1"}), "edit", json!({"op": "delete", "clips": "clip:1"})),
            ("edit", json!({"op": "insert", "media": "media:1", "at": "3s"}), "place", json!({"at": "3s", "mode": "insert", "source": "media:1"})),
            ("place", json!({"source": "media:1", "start": 5}), "place", json!({"source": "media:1", "at": 5, "mode": "on_top"})),
            ("trim", json!({"op": "ripple", "clip": "clip:1", "edge": "end", "delta": -0.5}), "trim", json!({"op": "ripple", "clip": "clip:1", "edge": "tail", "delta": -0.5})),
            ("speed", json!({"clips": ["clip:1"], "percent": 50}), "speed", json!({"clips": ["clip:1"], "percent": 50, "op": "set"})),
            ("speed", json!({"op": "set", "clips": ["clip:1"], "percent": 50, "quality": "blend"}), "speed", json!({"op": "set", "clips": ["clip:1"], "percent": 50, "mode": "blend"})),
            ("speed", json!({"op": "slow_motion", "clips": ["clip:1"], "percent": 50}), "speed", json!({"op": "set", "clips": ["clip:1"], "percent": 50, "mode": "optical_flow"})),
            ("speed", json!({"op": "reverse", "clips": ["clip:1"]}), "speed", json!({"op": "set", "clips": ["clip:1"], "percent": -100})),
            ("title", json!({"text": "A", "start": 1, "end": 3}), "title", json!({"text": "A", "op": "add", "at": 1, "dur": 2.0})),
            ("title", json!({"op": "add", "text": "A", "style": "lower_third"}), "title", json!({"op": "add", "text": "A", "preset": "lower_third"})),
            ("title", json!({"op": "add", "text": "A", "size": 80, "position": "bottom"}), "title", json!({"op": "add", "text": "A", "values": {"size": 80, "position": [0.5, 0.88]}})),
            ("subtitle", json!({"op": "add", "text": "A", "start": "1s", "end": "3s"}), "subtitle", json!({"op": "add", "text": "A", "at": "1s", "dur": 2.0})),
            ("transition", json!({"op": "add", "clips": ["clip:1"], "type": "dissolve", "dur": 1}), "transition", json!({"op": "add", "clips": ["clip:1"], "type": "cross_dissolve", "dur": 1})),
            ("transition", json!({"op": "add", "between": ["clip:1", "clip:2"]}), "transition", json!({"op": "add", "edits": ["clip:2.head"]})),
            ("transition", json!({"op": "add", "clips": ["clip:1"], "edge": "end", "type": "fade_to_black"}), "transition", json!({"op": "set", "clips": ["clip:1"], "edge": "tail", "type": "dip_to_color"})),
            ("fx", json!({"op": "add", "clips": ["clip:1"], "type": "blur", "params": {"radius": 20}}), "fx", json!({"op": "add", "clips": ["clip:1"], "type": "gaussian_blur", "values": {"radius": 20}})),
            ("param_set", json!({"target": "clip:1", "values": {"scale": 0.5}}), "param_set", json!({"target": "clip:1", "values": {"zoom": 0.5}})),
            ("param_set", json!({"clip": "clip:1", "values": {"exposure": 0.3}}), "param_set", json!({"target": "node:1/1", "values": {"exposure": 0.3}})),
            ("grade", json!({"op": "set", "clips": ["clip:1"], "values": {"exposure": 0.3}}), "param_set", json!({"targets": ["node:1/1"], "values": {"exposure": 0.3}})),
            ("grade", json!({"op": "copy", "from": "clip:1", "to": ["clip:2"]}), "grade", json!({"op": "apply", "from": "clip:1", "clips": ["clip:2"]})),
            ("audio_process", json!({"op": "normalize", "target": -14}), "audio_process", json!({"op": "normalize", "level": -14, "target": "master"})),
            ("crop", json!({"op": "letterbox", "ratio": "2.39"}), "sizing", json!({"op": "apply", "place": "output", "name": "2.39:1"})),
            ("place", json!({"media": "media:1", "at": 5}), "place", json!({"source": "media:1", "at": 5, "mode": "on_top"})),
            ("audio_process", json!({"op": "duck", "track": "A2"}), "param_set", json!({"target": "track:A2", "values": {"duck_on": true}})),
            ("audio_process", json!({"op": "fade_out", "clips": ["clip:1"], "duration": 2}), "fade", json!({"op": "set", "clips": ["clip:1"], "out": 2})),
            ("marker", json!({"op": "add", "at": "5s", "text": "A", "color": "red"}), "marker", json!({"op": "add", "at": "5s", "name": "A", "color": "orange"})),
            ("track", json!({"op": "mute", "track": "A2"}), "track", json!({"op": "set", "track": "A2", "values": {"muted": true}})),
            ("timeline", json!({"op": "list"}), "project_get", json!({"fields": ["timelines"]})),
            ("variant", json!({"aspect": "1:1"}), "variant", json!({"aspect": "1:1", "op": "create"})),
            ("thumbnail", json!({"title": "Hills", "ratio": "vertical"}), "cover", json!({"op": "make", "text": "Hills", "shape": "9:16"})),
            ("render", json!({"op": "add", "path": "/x.mp4", "codec": "h264"}), "render", json!({"op": "add", "path": "/x.mp4", "settings": {"codec": "h264"}})),
        ] {
            let got = read(&a, tool, &said);
            let (t, v) = got.unwrap_or((tool.to_string(), said.clone()));
            assert_eq!((t.as_str(), serde_json::to_string(&sorted(&v)).unwrap()), (own, serde_json::to_string(&sorted(&meant)).unwrap()), "{tool} {said}");
            // and what is meant is read as it is
            assert!(matches!(read(&a, own, &meant), None), "{own} {meant}: {:?}", read(&a, own, &meant));
        }
        // (shapes of a new timeline are those of the project)
        assert_eq!(read(&a, "timeline", &json!({"op": "create", "name": "T", "aspect": "9:16"})).map(|x| x.1["size"].clone()), Some(json!([a.project().default_h, a.project().default_h as u64 * 16 / 9])));
    }
    fn sorted(v: &Value) -> std::collections::BTreeMap<String, Value> {
        v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }
    /// Every example that Pounce gives is right as it is: nothing in it is read as something else.
    #[test]
    fn what_is_right_stays() {
        let a = app();
        for (tool, text) in examples::EXAMPLES {
            let v: Value = serde_json::from_str(text).unwrap();
            assert!(read(&a, tool, &v).is_none_or(|x| x.0 == *tool && x.1 == v), "{tool} {text}: {:?}", read(&a, tool, &v))
        }
    }
    #[test]
    fn numbers_of_another_measure_are_told() {
        assert_eq!(measures("param_set", &json!({"target": "clip:1", "values": {"zoom": 120, "opacity": 0.5}})).len(), 2);
        assert_eq!(measures("param_set", &json!({"target": "node:1/1", "values": {"saturation": 1.2}})).len(), 1);
        assert!(measures("param_set", &json!({"target": "clip:1", "values": {"zoom": 1.2, "opacity": 50, "position": [100, 0]}})).is_empty());
    }
}
