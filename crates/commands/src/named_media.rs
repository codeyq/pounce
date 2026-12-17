//! Which media an edit of an agent uses, by what its call names: those are looked at on the disk before it begins (`App::call`), all the others beside it.
//! None: that cannot be said of the call alone (it asks, it chooses by a condition, it is no plain edit): everything is looked at first.
use crate::*;
use std::collections::BTreeSet;

/// Edits of timelines, bins and the project whose calls name what they use. (What renders, measures, reads a file or answers a question is none of them.)
const EDITS: &[&str] = &[
    "compound", "edit", "fade", "flag", "fx", "grade", "grade_group", "keyframe", "keywords", "link", "marker", "media_set", "param_set", "place", "project_settings", "replace", "review", "snapshot", "speed", "subtitle",
    "take", "timeline", "title", "track", "transition", "trim",
];
/// Operations of theirs that answer a question, or look at pictures and sound.
const NOT: &[&str] = &["list", "get", "info", "compare", "restore", "branch", "match", "auto", "measure", "analyze", "presets", "from_media"];
/// Operations of compositions that change the graph, or whose it is. (Others bring files, render, measure or answer.)
const COMP: &[&str] = &["create", "effect", "unique", "reset", "delete", "add", "remove", "connect", "disconnect", "insert", "set", "move", "group", "ungroup", "publish", "unpublish", "duplicate"];
/// Operations of `lut` that put one on clips or take it off. (Others read files, render a table or answer.)
const LUT: &[&str] = &["apply", "look", "clear"];
/// What somebody wrote, and names nothing.
const WORDS: &[&str] = &["name", "names", "text", "note", "label", "expression", "type", "op", "values", "value", "color", "colors", "param", "style", "reason"];

pub(crate) fn of(app: &App, tool: &str, args: &Value) -> Option<Vec<Id>> {
    let mut out = BTreeSet::new();
    calls(app, &app.project(), tool, args, &mut out, 0)?;
    Some(out.into_iter().collect())
}
fn calls(app: &App, p: &Project, tool: &str, args: &Value, out: &mut BTreeSet<Id>, depth: usize) -> Option<()> {
    if depth > 3 {
        return None;
    }
    match tool {
        "command_run" => return calls(app, p, args["id"].as_str()?, &args["args"], out, depth + 1),
        "batch" => return args["ops"].as_array()?.iter().try_for_each(|o| calls(app, p, o["tool"].as_str()?, &o["args"], out, depth + 1)),
        _ => {}
    }
    let some = |of: &str, ops: &[&str]| tool == of && args["op"].as_str().is_some_and(|o| ops.contains(&o));
    if !(some("comp", COMP) || some("lut", LUT) || EDITS.contains(&tool)) || args["op"].as_str().is_some_and(|o| NOT.contains(&o)) {
        return None;
    }
    walk(p, args, out)
}
fn walk(p: &Project, v: &Value, out: &mut BTreeSet<Id>) -> Option<()> {
    match v {
        Value::Object(m) => m.iter().filter(|(k, _)| !WORDS.contains(&k.as_str())).try_for_each(|(_, v)| walk(p, v, out)),
        Value::Array(l) => l.iter().try_for_each(|v| walk(p, v, out)),
        Value::String(s) => named(p, s, out),
        _ => Some(()),
    }
}
fn named(p: &Project, s: &str, out: &mut BTreeSet<Id>) -> Option<()> {
    let s = s.trim();
    let Some((kind, rest)) = s.split_once(':').filter(|x| x.0.chars().all(|c| c.is_ascii_alphabetic())) else {
        // (a time, a track by its label, a mode; what chooses by a condition has words and spaces)
        return (!s.contains([' ', '*']) && !matches!(s, "selected" | "selection" | "all" | "current" | "first" | "last")).then_some(());
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let end = &rest[digits.len()..];
    // ("clip:12 or clip:13", "clip:12.start")
    if end.contains(' ') {
        return None;
    }
    let id = digits.parse::<Id>().ok();
    match kind {
        "media" => _ = out.insert(id?),
        "clip" | "node" => {
            let id = id?;
            // (one that is not in the open timeline is looked for by the edit: everything is looked at first then)
            let c = p.active()?.clip(id)?;
            out.extend(c.all_media().filter(|m| *m != 0))
        }
        "track" | "timeline" | "group" | "bin" | "comp" | "marker" | "generator" | "still" | "builtin" | "link" | "score" | "bus" | "job" => {}
        _ => return None,
    }
    Some(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_edit_names_what_it_uses() {
        let app = App::new(Engine::new());
        let c = |t: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, t, a).unwrap().json;
        c("timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        let (clip, media) = app
            .engine
            .doc
            .edit("", "", |p| {
                let m = p.add_media(MediaItem { name: "m".into(), path: "/no/such/disk/m.mov".into(), ..Default::default() });
                let id = p.new_id();
                let s = p.active_sequence;
                let t = p.new_id();
                p.seq_mut(s)?.video.push(Arc::new(Track { id: t, clips: vec![Arc::new(Clip { id, media: m, dur: Time::SECOND, ..Default::default() })], ..Default::default() }));
                Ok((id, m))
            })
            .unwrap();
        let of = |t: &str, a: Value| of(&app, t, &a);
        assert_eq!(of("marker", json!({"op": "add", "at": "3f", "name": "all the rest"})), Some(vec![]));
        assert_eq!(of("edit", json!({"op": "delete", "clips": [format!("clip:{clip}")]})), Some(vec![media]));
        assert_eq!(of("place", json!({"source": {"media": format!("media:{media}"), "in": "0f"}, "track": "V1"})), Some(vec![media]));
        assert_eq!(of("command_run", json!({"id": "fade", "args": {"op": "set", "clips": [format!("clip:{clip}")]}})), Some(vec![media]));
        assert_eq!(of("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add"}}, {"tool": "trim", "args": {"clip": format!("clip:{clip}")}}]})), Some(vec![media]));
        assert_eq!(of("comp", json!({"op": "effect", "clip": format!("clip:{clip}")})), Some(vec![media]));
        assert_eq!(of("lut", json!({"op": "apply", "clips": [format!("clip:{clip}")], "lut": "builtin:teal_orange"})), Some(vec![media]));
        assert_eq!(of("project_settings", json!({"op": "set", "values": {"timeline_size": [1280, 720]}})), Some(vec![]));
        // a question, a choice by a condition, a clip that is not here, something that is no plain edit
        for (t, a) in [
            ("marker", json!({"op": "list"})),
            ("project_get", json!({})),
            ("edit", json!({"op": "delete", "clips": ["track:V1 and from:2.0"]})),
            ("edit", json!({"op": "delete", "clips": ["V1 and not offline"]})),
            ("edit", json!({"op": "delete", "clips": ["selected"]})),
            ("comp", json!({"op": "import_3d", "path": "/x.usdz"})),
            ("lut", json!({"op": "export", "clip": format!("clip:{clip}"), "path": "/x.cube"})),
            ("project_settings", json!({"op": "get"})),
            ("edit", json!({"op": "delete", "clips": ["clip:999999"]})),
            ("render", json!({"op": "add", "path": "/x.mov"})),
            ("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add"}}, {"tool": "media_import", "args": {"paths": ["/x"]}}]})),
        ] {
            assert_eq!(of(t, a.clone()), None, "{t} {a}");
        }
    }
}
