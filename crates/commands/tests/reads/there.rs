//! The part of the sweep for what is not there (nothing_there.rs) that belongs to the tools that were read one by one: objects for the stage, calls,
//! and what is not there for arguments that the general table does not know.
use super::*;

/// More objects on the stage.
pub fn stage(app: &App, n: &mut BTreeMap<&'static str, String>) {
    let ok = |t: &str, a: Value| run(app, t, a.clone()).unwrap_or_else(|e| panic!("stage: {t} {a}: {e:#}"));
    let text = |v: &Value| v.as_str().unwrap_or_else(|| panic!("{v}")).to_string();
    n.insert("bus", text(&ok("audio_bus", json!({"op": "add", "name": "Music", "sources": ["A2"]}))["bus"]));
    n.insert("beds", text(&ok("audio_bus", json!({"op": "link", "name": "Beds", "sources": ["A1", "A2"]}))["link"]));
    n.insert("faders", text(&ok("audio_bus", json!({"op": "group", "name": "Voices", "sources": ["A1"]}))["group"]));
    let comp = text(&ok("comp", json!({"op": "create", "name": "Graph"}))["comp"]);
    for (k, kind) in [("solid_node", "gen.solid"), ("grade_comp", "grade"), ("outline_node", "mask.path"), ("boxed", "gen.solid")] {
        n.insert(k, text(&ok("comp", json!({"op": "add", "comp": comp, "kind": kind}))["node"]));
    }
    ok("comp", json!({"op": "connect", "comp": comp, "from": n["solid_node"], "to": n["grade_comp"]}));
    ok("comp", json!({"op": "connect", "comp": comp, "from": n["grade_comp"], "to": 0}));
    n.insert("comp_shape", ok("comp", json!({"op": "shape_add", "comp": comp, "node": n["outline_node"], "shape": "ellipse"}))["shape"].to_string());
    n.insert("comp_group", text(&ok("comp", json!({"op": "group", "comp": comp, "nodes": [n["boxed"]]}))["node"]));
    ok("comp", json!({"op": "effect", "clip": n["pic"], "comp": comp}));
    let of_pic = app.project().active().unwrap().clip(pn_commands::parse_id(&n["pic"]).unwrap()).unwrap().fx.iter().find(|f| f.comp != 0).unwrap().id;
    n.insert("comp_fx", format!("fx:{of_pic}"));
    n.insert("comp", comp);
    n.insert("fx_shape", ok("mask", json!({"op": "add", "target": n["fx"], "shape": "ellipse"}))["shape"].to_string());
    let spoken = pn_commands::parse_id(&n["sound"]).unwrap();
    app.engine
        .doc
        .edit("transcript", "", |p| {
            let word = |a: f64, b: f64, t: &str| pn_model::transcript::Word { start: Time::from_secs(a), end: Time::from_secs(b), text: t.into(), confidence: 1.0, ..Default::default() };
            let t = pn_model::transcript::Transcript { language: "en".into(), source: "script".into(), words: vec![word(1.2, 1.6, "one"), word(1.9, 2.3, "two"), word(2.8, 3.2, "three.")], ..Default::default() };
            Arc::make_mut(p.media.get_mut(&spoken).unwrap()).transcripts.push(Arc::new(t));
            Ok(())
        })
        .unwrap();
    n.insert("noise", text(&ok("fx", json!({"op": "add", "target": n["sound_clip"], "type": "noise_reduction"}))["fx"][0]));
}
pub fn calls(s: &Stage) -> Vec<(&'static str, Value)> {
    let g = |k: &str| s.n(k);
    let mut v: Vec<(&'static str, Value)> = vec![];
    let mut add = |t: &'static str, l: Vec<Value>| v.extend(l.into_iter().map(|a| (t, a)));
    let wav = s.dir.join("voice.wav");
    add(
        "audio_automation",
        vec![
            json!({"op": "list", "target": "track:A1"}),
            json!({"op": "mode", "targets": ["track:A1"], "mode": "touch"}),
            json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[0, -3], [1, 0]]}),
            json!({"op": "draw", "target": "track:A1", "param": "volume", "from": "0s", "to": "2s", "v0": -6, "v1": 0}),
        ],
    );
    add(
        "audio_bus",
        vec![
            json!({"op": "add", "sources": ["A1"]}),
            json!({"op": "set", "bus": g("bus"), "values": {"solo": true}}),
            json!({"op": "set", "group": g("faders"), "values": {"solo": true}}),
            json!({"op": "move", "bus": g("bus"), "index": 0}),
            json!({"op": "route", "source": "A1", "to": g("bus")}),
            json!({"op": "send", "source": "A1", "to": g("bus")}),
            json!({"op": "group", "source": "A2", "group": g("faders")}),
            json!({"op": "group_remove", "group": g("faders")}),
            json!({"op": "coalesce", "group": g("faders")}),
            json!({"op": "link", "sources": ["A1", "A2"]}),
            json!({"op": "link", "link": g("beds"), "on": false}),
            json!({"op": "unlink", "link": g("beds"), "source": "A1"}),
            json!({"op": "remove", "bus": g("bus")}),
        ],
    );
    add("audio_process", vec![json!({"op": "learn_noise", "fx": g("noise"), "from": "0.5s", "to": "1.5s"})]);
    add("audio_record", vec![json!({"op": "prompt", "at": "1s"}), json!({"op": "takes", "track": "A1"}), json!({"op": "takes", "clip": g("sound_clip")}), json!({"op": "layers", "track": "A1"}), json!({"op": "arm", "tracks": ["A1"]})]);
    add("audio_units", vec![json!({"op": "state", "fx": g("noise")})]);
    let (c, solid, graded, outline) = (g("comp"), g("solid_node"), g("grade_comp"), g("outline_node"));
    add(
        "comp",
        vec![
            json!({"op": "get", "comp": c}),
            json!({"op": "get", "clip": g("pic"), "fx": g("comp_fx")}),
            json!({"op": "create", "clips": [g("clip")]}),
            json!({"op": "create", "name": "kept", "bin": g("bin")}),
            json!({"op": "effect", "clip": g("clip"), "comp": c}),
            json!({"op": "effect", "clips": [g("clip")]}),
            json!({"op": "unique", "clip": g("pic"), "fx": g("comp_fx")}),
            json!({"op": "add", "comp": c, "kind": "transform", "after": solid}),
            json!({"op": "add", "comp": c, "kind": "transform", "to": graded}),
            json!({"op": "add", "comp": c, "kind": "transform", "group": g("comp_group")}),
            json!({"op": "add", "comp": c, "kind": "media", "media": g("still_media")}),
            json!({"op": "add", "comp": c, "kind": "timeline", "source": g("other")}),
            json!({"op": "remove", "comp": c, "nodes": [graded]}),
            json!({"op": "connect", "comp": c, "from": solid, "to": graded}),
            json!({"op": "disconnect", "comp": c, "to": graded}),
            json!({"op": "set", "comp": c, "node": solid, "values": {"label": "x"}}),
            json!({"op": "copy", "comp": c, "nodes": [solid]}),
            json!({"op": "duplicate", "comp": c, "nodes": [solid], "group": g("comp_group")}),
            json!({"op": "shape_set", "comp": c, "node": outline, "shape": g("comp_shape"), "points": [[0, 0], [1, 0], [1, 1], [0, 1]], "key": true, "at": "4.5s"}),
            json!({"op": "ungroup", "comp": c, "node": g("comp_group")}),
        ],
    );
    add("generator", vec![json!({"op": "add", "type": "shape", "at": "1s", "track": "V2"}), json!({"op": "add", "type": "callout.magnifier", "clip": g("clip")})]);
    let opacity = format!("{}.opacity", g("pic"));
    add(
        "link",
        vec![json!({"op": "list", "target": g("pic")}), json!({"op": "check", "target": opacity, "expression": "1", "at": "4.5s"}), json!({"op": "set", "target": opacity, "expression": "1", "at": "4.5s"})],
    );
    add(
        "mask",
        vec![
            json!({"op": "get", "target": g("fx")}),
            json!({"op": "set", "target": g("fx"), "shape": g("fx_shape"), "points": [[0, 0], [1, 0], [1, 1], [0, 1]], "key": true, "at": "1s"}),
            json!({"op": "place", "target": g("fx"), "values": {"track_scale": 1.5}, "key": true, "at": "1s"}),
        ],
    );
    add("sound_library", vec![json!({"op": "audition", "path": wav, "from": 1}), json!({"op": "add", "path": wav, "at": "20s", "track": "A2"})]);
    v.extend(texts(s));
    v.extend(rest(s));
    v
}
fn rest(s: &Stage) -> Vec<(&'static str, Value)> {
    let g = |k: &str| s.n(k);
    let mut v: Vec<(&'static str, Value)> = vec![];
    let mut add = |t: &'static str, l: Vec<Value>| v.extend(l.into_iter().map(|a| (t, a)));
    let words = g("sound");
    add(
        "transcript",
        vec![
            json!({"op": "get", "ids": [words]}),
            json!({"op": "get", "id": words, "from": 1, "to": 2}),
            json!({"op": "get", "from": "0.5s", "to": "1.5s"}),
            json!({"op": "search", "query": "two", "ids": [words]}),
            json!({"op": "set", "id": words, "words": [0, 0], "text": "x"}),
            json!({"op": "remove", "ids": [words]}),
            json!({"op": "move", "words": [0, 0], "before": 2}),
            json!({"op": "place", "id": words, "from": 1, "to": 2, "at": "20s"}),
            json!({"op": "fillers", "clips": [g("sound_clip")], "more": ["one"]}),
            json!({"op": "pauses", "clips": [g("sound_clip")]}),
            json!({"op": "assemble", "spans": [{"id": words, "words": [0, 1]}], "name": "x"}),
        ],
    );
    add("qc", vec![json!({"op": "visual", "from": "0.5s", "to": "1s", "images": false}), json!({"op": "visual", "clips": [g("pic")], "images": false}), json!({"op": "scan", "from": "0.5s", "to": "1s"})]);
    add("privacy", vec![json!({"op": "list", "clips": [g("pic")]})]);
    add("assemble", vec![json!({"op": "judge", "timeline": g("timeline"), "render": false})]);
    let png = s.dir.join("out").join("out.png");
    add("frame_save", vec![json!({"op": "media", "ids": [g("still_media")], "path": png})]);
    add("grade", vec![json!({"op": "pick_grey", "clip": g("pic"), "xy": [0.5, 0.5], "at": "4.5s"})]);
    add("frame_get", vec![json!({"op": "pixel", "at": ["1s"], "xy": [1, 1]}), json!({"op": "pixel", "clip": g("pic"), "xy": [1, 1]}), json!({"op": "pixel", "ids": [g("still_media")], "xy": [1, 1]})]);
    v
}
fn texts(s: &Stage) -> Vec<(&'static str, Value)> {
    let g = |k: &str| s.n(k);
    let mut v: Vec<(&'static str, Value)> = vec![];
    let mut add = |t: &'static str, l: Vec<Value>| v.extend(l.into_iter().map(|a| (t, a)));
    let edit = format!("{}.head", g("clip2"));
    add(
        "subtitle",
        vec![
            json!({"op": "from_speech", "from": "0.5s", "to": "2.5s", "clips": [g("sound_clip")]}),
            json!({"op": "split", "clip": g("sub"), "index": 1}),
            json!({"op": "shift", "clips": [g("sub")], "by": "2f"}),
            json!({"op": "snap", "track": "S1"}),
            json!({"op": "words", "track": "S1"}),
            json!({"op": "clip_style", "clips": [g("sub")], "values": {"size": 30}}),
            json!({"op": "check", "track": "S1"}),
            json!({"op": "export", "path": s.dir.join("out").join("x.srt"), "tracks": ["S1"]}),
            json!({"op": "replace", "find": "one", "with": "1", "clips": [g("sub")]}),
            json!({"op": "replace", "find": "one", "with": "1", "track": "S1"}),
            json!({"op": "spell", "clips": [g("sub")]}),
            json!({"op": "spell", "track": "S1"}),
            json!({"op": "translate", "language": "zh", "clips": [g("sub")], "texts": ["一"]}),
            json!({"op": "translate", "language": "zh", "track": "S1"}),
            json!({"op": "fix", "track": "S1"}),
        ],
    );
    add(
        "title",
        vec![
            json!({"op": "get", "clips": [g("title")]}),
            json!({"op": "style", "clips": [g("title")], "values": {"weight": 700}, "word": 1}),
            json!({"op": "check", "clips": [g("title")]}),
            json!({"op": "fit", "clips": [g("title")], "lines": 1}),
            json!({"op": "watermark", "media": g("still_media"), "from": "1s", "to": "2s"}),
            json!({"op": "watermark", "text": "c", "from": "1s", "to": "2s"}),
        ],
    );
    add(
        "transition",
        vec![
            json!({"op": "toggle", "clips": [g("clip2")], "to": "dissolve"}),
            json!({"op": "replace", "clips": [g("clip2")], "type": "push"}),
            json!({"op": "copy", "from": format!("transition:{edit}").replace("clip:", ""), "clips": [g("pic")]}),
            json!({"op": "find", "track": "V1", "from": "1s", "until": "5s"}),
            json!({"op": "check", "clips": [g("clip2")]}),
        ],
    );
    v
}
/// The refusal is what is asked for; the call itself needs a device, a plug-in or long work.
pub fn only_wrong(s: &Stage) -> Vec<(&'static str, Value)> {
    let g = |k: &str| s.n(k);
    let mut v: Vec<(&'static str, Value)> = vec![];
    let mut add = |t: &'static str, l: Vec<Value>| v.extend(l.into_iter().map(|a| (t, a)));
    add("audio_record", vec![json!({"op": "start", "track": "A1", "at": "1s"}), json!({"op": "use", "clip": g("sound_clip"), "media": g("sound")})]);
    add("title", vec![json!({"op": "template_save", "clip": g("title"), "name": "sweep"})]);
    add("transcribe", vec![json!({"op": "create", "ids": [g("sound")]}), json!({"op": "create", "clips": [g("sound_clip")]})]);
    add("assemble", vec![json!({"op": "shots", "ids": [g("sound")]}), json!({"op": "music", "ids": [g("sound")]})]);
    add("history", vec![json!({"op": "revert", "index": 0}), json!({"op": "log", "before": 5})]);
    add("recipe", vec![json!({"op": "get", "id": "mine"}), json!({"op": "from_log", "id": "x", "from": 1}), json!({"op": "run", "id": "mine"}), json!({"op": "remove", "id": "mine"})]);
    add("media_search", vec![json!({"query": "x", "ids": [g("sound")]})]);
    if s.moving {
        add("stabilize", vec![json!({"op": "reframe", "clips": [g("shot")], "point": [0.5, 0.5], "at": "7s", "max_zoom": 1.5})]);
        add("privacy", vec![json!({"op": "find", "clips": [g("shot")]}), json!({"op": "check", "clips": [g("shot")]})]);
    }
    add("audio_units", vec![json!({"op": "look", "id": "aufx:lpas:appl"}), json!({"op": "presets", "id": "aufx:lpas:appl"}), json!({"op": "preset", "fx": g("noise"), "number": 0})]);
    v
}
/// What is not there, where the general table has something else. None: as in the table.
pub fn absent(tool: &str, a: &Value, key: &str) -> Option<Vec<(Value, &'static str)>> {
    let v = &a[key];
    Some(match (tool, key) {
        ("audio_automation", "targets") => vec![(json!(["track:A99"]), "A99"), (json!([v[0], "track:A99"]), "A99"), (json!([]), "targets")],
        ("audio_bus", "source") => vec![(json!("A99"), "A99"), (json!("B99"), "B99"), (json!("V1"), "V1")],
        ("audio_bus", "sources") => vec![(json!(["A99"]), "A99"), (json!([v[0], "A99"]), "A99"), (json!([]), "sources")],
        ("audio_bus", "to") => vec![(json!("B99"), "B99"), (json!("bus:99999"), "99999"), (json!("nix"), "nix")],
        ("audio_bus", "bus") => vec![(json!("B99"), "B99"), (json!("bus:99999"), "99999"), (json!("nix"), "nix")],
        ("audio_bus", "group") => vec![(json!("group:99999"), "99999"), (json!("nix"), "nix")],
        ("audio_bus", "link") => vec![(json!("link:99999"), "99999"), (json!("nix"), "nix")],
        ("audio_record" | "sound_library", "track") => vec![(json!("A99"), "A99"), (json!("track:99999"), "99999")],
        ("audio_record", "tracks") => vec![(json!(["A99"]), "A99"), (json!([v[0], "A99"]), "A99"), (json!([]), "tracks")],
        ("audio_record", "media") => vec![(json!("media:99999"), "99999")],
        ("audio_units", "id") => vec![(json!("aufx:99999:none"), "99999")],
        ("transcript", "from" | "to") if a.get("id").is_some() => vec![(json!("99"), "99"), (json!("-5"), "-5"), (json!("soon"), "soon")],
        ("transcript", "before") => vec![(json!(99), "99"), (json!("nix"), "nix")],
        ("transcript", "id") => vec![(json!("media:99999"), "99999")],
        ("transcribe", "reference") => vec![],
        ("recipe", "id") if a["op"] == "from_log" => vec![],
        ("recipe", "id") => vec![(json!("nix"), "nix")],
        ("recipe", "from") => vec![(json!(999999), "999999"), (json!(-5), "-5")],
        ("history", "before") => vec![(json!(-5), "-5")],
        ("history", "index") if a["op"] == "revert" => vec![(json!(99999), "99999"), (json!(-5), "-5")],
        ("subtitle", "to") if a["op"] == "snap" => vec![(json!("nix"), "nix")],
        ("title", "media") => vec![(json!("media:99999"), "99999")],
        ("transition", "to") => vec![(json!("nix"), "nix")],
        ("transition", "from") if a["op"] == "copy" => vec![(json!("transition:99999.head"), "99999"), (json!("nix"), "nix")],
        // an address without its parameter names the object
        ("link", "target") => vec![(json!("clip:99999.opacity"), "99999"), (json!("clip:99999"), "99999")],
        ("mask", "target") if v.as_str().is_some_and(|t| t.starts_with("fx:")) => vec![(json!("fx:99999"), "99999")],
        ("mask" | "comp", "key") => vec![],
        ("comp", "comp") => vec![(json!("comp:99999"), "99999"), (json!("nix"), "nix")],
        ("comp", "node" | "from" | "to" | "after" | "group") => vec![(json!("99999"), "99999"), (json!("comp:99999/1"), "99999"), (json!(format!("{}/99999", a["comp"].as_str().unwrap_or(""))), "99999")],
        ("comp", "nodes") => vec![(json!(["99999"]), "99999"), (json!([v[0], "99999"]), "99999"), (json!(["comp:99999/1"]), "99999"), (json!([]), "nodes")],
        ("comp", "media") => vec![(json!("media:99999"), "99999")],
        ("comp", "source") => vec![(json!("timeline:99999"), "99999")],
        ("comp", "at") => vec![(json!("9999"), "9999"), (json!("marker:nix"), "nix"), (json!("soon"), "soon")],
        ("sound_library", "from") => vec![(json!(99), "99"), (json!(-5), "-5")],
        _ => return None,
    })
}
/// As `MEANT` there: outside of everything is what is meant.
pub const MEANT: &[(&str, &str, &str)] = &[("audio_record", "start", "at"), ("audio_record", "prompt", "at"), ("sound_library", "add", "at"), ("generator", "add", "at"), ("transcript", "place", "at")];
/// As `TOLD` there.
pub const TOLD: &[(&str, &str, &str)] = &[];
