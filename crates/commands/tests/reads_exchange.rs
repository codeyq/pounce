//! Operations that were read for what they use (uses.rs), as in reads_edit.rs: lists and reports, packages, snapshots, words, what is kept for every
//! project, and what files say.
#[macro_use]
mod reads2;
use reads2::*;
use serde_json::{Value, json};

fn with(op: &str, x: Value) -> Value {
    let mut x = x;
    x["op"] = json!(op);
    x
}
#[test]
fn lists_and_reports() {
    let f = film("lists");
    let (a, mut bad) = (&f.app, Wrong::default());
    let file = |n: &str| f.dir.join(n);
    bad.no(a, "timeline_index", json!({"op": "events", "from": 99}), &["is not before the end"]);
    bad.no(a, "timeline_index", json!({"op": "markers", "tracks": ["V1"]}), &["does not take tracks"]);
    bad.no(a, "timeline_index", json!({"op": "events", "offset": -1}), &["offset"]);
    let r = ok(a, "timeline_index", json!({"op": "events", "to": 99}));
    is!(bad, "an end behind the end is told", r["clamped"].as_array().map(Vec::len), Some(1));
    let w = |list: &str, n: &str, x: Value| {
        let mut x = with("write", x);
        (x["list"], x["path"]) = (json!(list), json!(file(n)));
        x
    };
    for (x, words) in [
        (w("media", "a.csv", json!({"text": "kind:audio"})), &["text", "events"][..]),
        (w("effects", "a.csv", json!({"from": 1})), &["from", "events"]),
        (w("markers", "a.csv", json!({"tracks": ["V1"]})), &["tracks", "list=events"]),
        (w("events", "a.csv", json!({"color": "pink"})), &["color", "list=markers"]),
        (w("events", "a.csv", json!({"what": "used"})), &["what", "list=media"]),
        (w("events", "a.csv", json!({"music_tracks": ["A1"]})), &["music_tracks", "list=music"]),
        (w("effects", "a.html", json!({"stills": true})), &["stills"]),
        (w("events", "a.html", json!({"encoding": "utf16le"})), &["encoding", ".csv"]),
        (w("events", "a.csv", json!({"from": 5, "to": 1})), &["'to' must be after 'from'"]),
        (w("music", "a.csv", json!({"music_tracks": ["A9"]})), &["A9"]),
        (w("events", "a.csv", json!({"columns": ["nix"]})), &["nix"]),
    ] {
        bad.no(a, "report", x, words);
    }
    is!(bad, "a refusal wrote a file", std::fs::read_dir(&f.dir).unwrap().count(), 1);
    bad.no(a, "conform", json!({"op": "report", "bin": "bin:99999"}), &["99999"]);
    bad.no(a, "conform", json!({"op": "run", "bin": "bin:99999"}), &["99999"]);
    bad.no(a, "conform", json!({"op": "report", "overwrite": true}), &["overwrite", "path"]);
    bad.no(a, "conform", json!({"op": "run", "path": file("x.csv")}), &["does not take path"]);
    // all of the lists or none: the second of several is there
    std::fs::write(file("cut.edl"), "a person's").unwrap();
    bad.no(a, "conform", json!({"op": "edl", "kind": "preconformed", "path": file("cut.edl")}), &["cut.edl"]);
    bad.no(a, "light_report", json!({"step": 0}), &["step"]);
    bad.no(a, "light_report", json!({"from": 5, "to": 1}), &["'to' must be after 'from'"]);
    bad.no(a, "help", json!({"op": "get", "id": "command:trim", "text": "x"}), &["does not take text"]);
    bad.end()
}
#[test]
fn media_of_the_pool() {
    let f = film("pool");
    let (a, mut bad) = (&f.app, Wrong::default());
    // every condition counts
    let r = ok(a, "media_get", json!({"ids": [f.still, f.tone], "kind": "audio"}));
    is!(bad, "ids and kind", r["total"].as_u64(), Some(1));
    bad.no(a, "media_get", json!({"at": 1}), &["as=tape"]);
    bad.no(a, "media_get", json!({"ids": [f.still], "as": "tape", "fields": ["meta"]}), &["as=tape"]);
    bad.no(a, "media_manage", json!({"op": "plan", "ids": [f.still], "timelines": ["one"]}), &["ids or timelines"]);
    for op in ["plan", "copy", "transcode"] {
        bad.no(a, "media_manage", with(op, json!({"handles": "-5f"})), &["handles"]);
    }
    bad.no(a, "media_manage", json!({"op": "plan", "timelines": ["nix"]}), &["nix"]);
    bad.no(a, "media_manage", json!({"op": "extract_audio", "ids": [f.tone, "media:99999"], "to": f.dir.join("wavs")}), &["99999"]);
    is!(bad, "a refusal extracted a sound", std::fs::read_dir(f.dir.join("wavs")).map_or(0, |d| d.count()), 0);
    bad.no(a, "media_manage", json!({"op": "copy", "ids": [f.tone], "to": f.dir.join("c"), "codec": "prores422"}), &["does not take codec"]);
    bad.no(a, "media_subclip", json!({"op": "create", "id": f.tone, "clip": f.s}), &["id or clip"]);
    bad.no(a, "media_subclip", json!({"op": "set", "ids": [f.tone]}), &["needs in or out"]);
    bad.no(a, "media_subclip", json!({"op": "create", "id": f.tone, "in": "-2s", "out": "3s"}), &["in"]);
    bad.no(a, "media_usage", json!({"op": "remove", "what": "unused", "ids": [f.still]}), &["what or ids"]);
    bad.no(a, "media_usage", json!({"op": "unite", "ids": [f.still, f.other]}), &["not the same recording"]);
    bad.no(a, "media_text", json!({"op": "subtitles", "id": f.still, "clip": f.v, "offset": 1}), &["clip or offset"]);
    bad.no(a, "media_text", json!({"op": "subtitles", "id": f.still, "clip": "clip:99999"}), &["99999"]);
    bad.end()
}
#[test]
fn words_and_what_is_kept_for_every_project() {
    let f = film("words");
    let (a, mut bad) = (&f.app, Wrong::default());
    bad.no(a, "variables", json!({"op": "expand", "template": "{index}", "clips": [f.v], "ids": [f.still]}), &["clips or ids"]);
    bad.no(a, "variables", json!({"op": "expand", "template": "{index}", "start": 4}), &["start", "clips or ids"]);
    bad.no(a, "variables", json!({"op": "rename", "template": "x", "clips": [f.v], "ids": [f.still]}), &["clips or ids"]);
    bad.no(a, "variables", json!({"op": "titles", "template": "x", "clips": [f.v]}), &["no titles"]);
    bad.no(a, "variables", json!({"op": "set", "name": "tc", "value": "x"}), &["word of Pounce"]);
    // what is not in the dictionary is not taken out of it, nor called something else
    bad.no(a, "keywords", json!({"op": "remove", "names": ["nix"]}), &["nix"]);
    bad.no(a, "keywords", json!({"op": "rename", "name": "nix", "to": "sea"}), &["nix"]);
    bad.no(a, "keywords", json!({"op": "apply", "ids": [f.still], "off": ["nix"]}), &["nix"]);
    ok(a, "keywords", json!({"op": "add", "names": ["sea"]}));
    ok(a, "keywords", json!({"op": "apply", "ids": [f.still], "names": ["sea", "sun"]}));
    ok(a, "keywords", json!({"op": "apply", "ids": [f.still], "off": ["sun"]}));
    ok(a, "keywords", json!({"op": "rename", "name": "sea", "to": "ocean"}));
    ok(a, "keywords", json!({"op": "remove", "names": ["ocean", "sun"]}));
    bad.no(a, "macro", json!({"op": "set", "name": "m"}), &["needs steps"]);
    ok(a, "macro", json!({"op": "set", "name": "m", "steps": [{"tool": "marker", "args": {"op": "add", "at": 1, "name": "x"}}]}));
    bad.no(a, "macro", json!({"op": "set", "name": "m", "steps": [{"tool": "marker", "arg": {"op": "add"}}]}), &["arg"]);
    bad.no(a, "macro", json!({"op": "set", "name": "m", "params": [{"name": "p", "defualt": 1}]}), &["defualt"]);
    bad.no(a, "macro", json!({"op": "set", "name": "m2", "steps": [{"tool": "nix", "args": {}}]}), &["nix"]);
    bad.no(a, "macro", json!({"op": "run", "name": "m", "values": {"nix": 1}}), &["nix"]);
    bad.no(a, "macro", json!({"op": "rename", "name": "nix", "to": "y"}), &["nix"]);
    for (x, w) in [(json!({"from": "relative", "to": "/x"}), "absolute"), (json!({"from": "/x", "to": "relative"}), "absolute"), (json!({"from": "/", "to": "/x"}), "/"), (json!({"from": "/x/y", "to": "/x/y"}), "same")] {
        bad.no(a, "media_location", with("map", x), &[w]);
    }
    bad.no(a, "media_location", json!({"op": "set", "values": {"nix": "x"}}), &["nix"]);
    bad.no(a, "media_location", json!({"op": "set", "values": {"media": 3}}), &["media"]);
    // a preset of the person is not another one without a word
    ok(a, "project_template", json!({"op": "preset_save", "name": "mine"}));
    bad.no(a, "project_template", json!({"op": "preset_save", "name": "mine"}), &["already", "overwrite"]);
    ok(a, "project_template", json!({"op": "preset_save", "name": "mine", "overwrite": true}));
    bad.no(a, "project_template", json!({"op": "new", "template": "nix", "overwrite": true}), &["overwrite", "path"]);
    bad.no(a, "project_template", json!({"op": "remove", "template": "a", "name": "b"}), &["template or name"]);
    bad.no(a, "project_template", json!({"op": "preset_default", "name": "nix"}), &["nix"]);
    bad.no(a, "shared_bin", json!({"op": "use", "bin": "nix"}), &["nix"]);
    ok(a, "shared_bin", json!({"op": "create", "bin": "music"}));
    ok(a, "shared_bin", json!({"op": "add", "bin": "music", "ids": [f.tone]}));
    bad.no(a, "shared_bin", json!({"op": "remove", "bin": "music", "items": ["nix"]}), &["nix"]);
    bad.no(a, "shared_bin", json!({"op": "use", "bin": "music", "items": ["0"]}), &["0"]);
    bad.no(a, "render_preset", json!({"op": "export", "id": "hevc_4k", "ids": ["hevc_4k"], "path": f.dir.join("p.json")}), &["id or ids"]);
    bad.no(a, "render_preset", json!({"op": "export", "id": "x", "path": f.dir.join("p.json"), "folder": f.dir}), &["path", "folder", "not both"]);
    ok(a, "render_preset", json!({"op": "save", "name": "p", "job": "job:0", "note": "n"}));
    let id = ok(a, "render_preset", json!({"op": "list"}))["presets"].as_array().unwrap().iter().find(|x| x["name"] == "p").unwrap()["id"].clone();
    bad.no(a, "render_preset", json!({"op": "update", "id": id}), &["needs job"]);
    bad.no(a, "render_preset", json!({"op": "save", "name": "p", "job": "job:0"}), &["p"]);
    bad.no(a, "render_preset", json!({"op": "update", "id": id, "name": "q", "values": {"nix": 1}}), &["nix"]);
    assert!(ok(a, "render_preset", json!({"op": "list"})).to_string().contains("\"name\":\"p\""), "a refused change changes nothing");
    // a note is taken away as it was given
    let p = ok(a, "render_preset", json!({"op": "update", "id": id, "note": ""}));
    is!(bad, "the note is gone", p["note"].is_null(), true);
    bad.end()
}
#[test]
fn projects_on_disk() {
    let f = film("disk");
    let (a, mut bad) = (&f.app, Wrong::default());
    ok(a, "project", json!({"op": "save_as", "path": f.dir.join("film.pounce")}));
    bad.no(a, "project_check", json!({"op": "repair", "kinds": ["nix"]}), &["nix", "structure"]);
    bad.no(a, "project_check", json!({"op": "repair", "path": f.dir.join("film.pounce")}), &["does not take path"]);
    bad.no(a, "project_manager", json!({"op": "library_remove", "name": "a", "library": "b"}), &["name or library"]);
    bad.no(a, "project_manager", json!({"op": "info", "path": f.dir.join("nix.pounce")}), &["nix.pounce"]);
    let (pkg, to) = (f.dir.join("p.pouncepkg"), f.dir.join("back"));
    for (op, x, w) in [
        ("write", json!({"path": pkg, "handles": "5f"}), "does not take handles"),
        ("handoff", json!({"path": pkg, "media": "originals"}), "does not take media"),
        ("write", json!({"path": pkg, "timelines": ["nix"]}), "nix"),
        ("archive", json!({"path": f.dir.join("arch"), "handles": "-5f"}), "handles"),
        ("archive", json!({"path": f.dir.join("arch"), "overwrite": true}), "does not take overwrite"),
        ("restore", json!({"path": pkg, "to": to, "open": false, "search": [f.dir]}), "open=false"),
        ("restore", json!({"path": pkg, "to": to, "open": false, "discard": true}), "open=false"),
    ] {
        bad.no(a, "project_package", with(op, x), &[w]);
    }
    is!(bad, "a refusal wrote something", [pkg.exists(), f.dir.join("arch").exists(), to.exists()], [false; 3]);
    ok(a, "snapshot", json!({"op": "add", "name": "s", "note": "n"}));
    bad.no(a, "snapshot", json!({"op": "set", "id": "s"}), &["needs name or note"]);
    ok(a, "snapshot", json!({"op": "set", "id": "s", "note": ""}));
    bad.no(a, "snapshot", json!({"op": "compare", "id": "s", "with": "nix"}), &["nix"]);
    let c = ok(a, "review", json!({"op": "add", "at": 1, "text": "x"}))["id"].clone();
    bad.no(a, "review", json!({"op": "to_markers", "ids": [c, "comment:nix"]}), &["nix"]);
    bad.no(a, "review", json!({"op": "set", "id": c}), &["needs text"]);
    bad.no(a, "review", json!({"op": "add", "at": 1, "text": "x", "dur": "-5f"}), &["dur"]);
    bad.no(a, "review", json!({"op": "set", "id": c, "dur": "-5f"}), &["dur"]);
    bad.no(a, "review", json!({"op": "add", "at": 1, "text": "x", "shapes": [{"kind": "nix", "points": [[0, 0]]}]}), &["nix"]);
    bad.no(a, "review", json!({"op": "publish", "path": f.dir.join("p.html"), "movie": [f.dir.join("in/tone.wav")], "height": 360}), &["height", "movie"]);
    bad.no(a, "timeline_backup", json!({"op": "restore", "path": f.dir.join("film.pounce")}), &["no backup"]);
    bad.end()
}
