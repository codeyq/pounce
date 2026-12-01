//! Speech, stories, and single operations of other tools, read one by one.
mod reads;
use pn_base::Time;
use reads::*;
use std::sync::Arc;

/// The film, with words on its tone: "one two three four".
fn spoken(n: &str) -> (Film, String) {
    let f = film(n);
    let id = f.app.project().media.values().find(|m| !m.info.has_video()).unwrap().id;
    f.app
        .engine
        .doc
        .edit("transcript", "", |p| {
            let word = |a: f64, t: &str| pn_model::transcript::Word { start: Time::from_secs(a), end: Time::from_secs(a + 0.4), text: t.into(), confidence: 1.0, ..Default::default() };
            let words = vec![word(0.2, "one"), word(1.0, "two"), word(1.8, "three"), word(2.6, "four.")];
            let t = pn_model::transcript::Transcript { language: "en".into(), source: "script".into(), words, ..Default::default() };
            Arc::make_mut(p.media.get_mut(&id).unwrap()).transcripts.push(Arc::new(t));
            Ok(())
        })
        .unwrap();
    (f, format!("media:{id}"))
}
#[test]
fn words() {
    let (f, m) = spoken("words");
    let (app, mut bad) = (&f.app, Wrong::default());
    let still = format!("media:{}", app.project().media.values().find(|m| m.info.has_video()).unwrap().id);
    let srt = f.dir.join("x.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhello there\n").unwrap();
    for (a, w) in [
        (json!({"op": "languages", "ids": [m]}), "ids"),
        (json!({"op": "get", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "get", "ids": [still]}), "no transcript"),
        (json!({"op": "get", "ids": [m], "stream": 7}), "stream 7"),
        (json!({"op": "get", "ids": [m], "stream": -1}), "stream"),
        (json!({"op": "get", "ids": [m], "words": [0, 1], "from": "1"}), "not both"),
        (json!({"op": "get", "ids": [m], "words": [0, 99]}), "99"),
        (json!({"op": "get", "ids": [m], "words": [2, 1]}), "after"),
        (json!({"op": "get", "ids": [m], "from": "99"}), "99"),
        (json!({"op": "get", "from": "9999"}), "02:46:39"),
        (json!({"op": "get", "query": "x"}), "query"),
        (json!({"op": "search", "query": "two", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "search", "query": "two", "ids": [m], "in": "timeline"}), "ids"),
        (json!({"op": "search", "query": "two", "in": "media", "mark": true}), "mark"),
        (json!({"op": "search", "query": "..."}), "letters"),
        (json!({"op": "search"}), "query"),
        // all words of the recording would be these
        (json!({"op": "set", "id": m, "text": "x"}), "words"),
        (json!({"op": "set", "id": m, "words": [0, 99], "text": "x"}), "99"),
        (json!({"op": "set", "id": m, "words": [[0, 0], [2, 2]], "text": "x"}), "one range"),
        (json!({"op": "import", "id": m}), "path or items"),
        (json!({"op": "import", "id": m, "path": srt, "items": [{"text": "x", "start": 0, "end": 1}]}), "not both"),
        (json!({"op": "import", "id": m, "items": [{"text": "x", "start": 2, "end": 1}]}), "end"),
        (json!({"op": "import", "id": m, "items": [{"text": "x", "start": 90, "end": 91}]}), "90"),
        (json!({"op": "import", "id": m, "items": [{"text": "x", "start": 0, "end": 1}], "stream": 5}), "stream 5"),
        (json!({"op": "import", "id": m, "items": [{"text": "x", "start": 0, "end": 1}], "stream": -1}), "stream"),
        (json!({"op": "import", "id": m, "path": srt, "language": "nix"}), "nix"),
        (json!({"op": "import", "id": still, "path": srt}), "stream 0"),
        (json!({"op": "speaker", "id": m, "speaker": 1}), "nothing to change"),
        (json!({"op": "speaker", "id": m, "speaker": 1, "name": "Ann"}), "speaker 1"),
        (json!({"op": "speaker", "id": m, "speaker": 1, "words": [0, 1], "into": 2}), "not both"),
        (json!({"op": "speaker", "id": m, "speaker": 1, "words": [0, 1], "color": "nix"}), "nix"),
        (json!({"op": "remove", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "remove", "ids": [m], "stream": 7}), "7"),
        (json!({"op": "delete"}), "words"),
        (json!({"op": "delete", "words": [0, 0], "text": "two"}), "not both"),
        (json!({"op": "delete", "words": [0, 0], "all": true}), "all"),
        (json!({"op": "delete", "text": "nix"}), "nix"),
        (json!({"op": "delete", "text": ""}), "text"),
        (json!({"op": "delete", "words": [0, 9]}), "9"),
        (json!({"op": "move", "words": [0, 0]}), "before"),
        (json!({"op": "move", "words": [0, 0], "before": 99}), "before"),
        (json!({"op": "move", "words": [0, 0], "before": 0}), "already"),
        (json!({"op": "place", "id": m}), "words"),
        (json!({"op": "place", "id": m, "words": [0, 1], "from": 0, "to": 1}), "not both"),
        (json!({"op": "place", "id": m, "from": 0, "to": 1, "handles": 0.5}), "handles"),
        (json!({"op": "place", "id": m, "words": [0, 1], "mode": "append", "at": 1}), "at"),
        (json!({"op": "place", "id": m, "from": "-3", "to": 1}), "-3"),
        (json!({"op": "place", "id": m, "from": "77", "to": "99"}), "77"),
        (json!({"op": "fillers", "action": "preview", "ripple_tracks": ["A1"]}), "ripple_tracks"),
        (json!({"op": "fillers", "clips": [f.title]}), "nobody"),
        (json!({"op": "pauses", "longest": 0}), "longest"),
        (json!({"op": "pauses", "more": ["x"]}), "more"),
        (json!({"op": "assemble"}), "spans, text or path"),
        (json!({"op": "assemble", "text": "one two", "path": srt}), "not both"),
        (json!({"op": "assemble", "text": "", "name": "x"}), "text"),
        (json!({"op": "assemble", "spans": [{"id": "media:99999", "from": 0, "to": 1}]}), "99999"),
        (json!({"op": "assemble", "spans": [{"id": m, "from": 0, "to": 1}], "text": "one"}), "not both"),
        (json!({"op": "assemble", "spans": [{"id": m, "from": 0, "to": 1}], "timeline": "one", "name": "x"}), "name"),
        (json!({"op": "assemble", "spans": [{"id": m, "from": -4, "to": 1}]}), "-4"),
    ] {
        bad.no(app, "transcript", a, &[w]);
    }
    bad.says(app, "transcript", json!({"op": "place", "id": m, "from": "1", "to": "99", "mode": "append", "dry_run": true}), &["clamped"]);
    for a in [
        json!({"op": "set", "id": m, "words": [1, 1], "text": "zwei"}),
        json!({"op": "speaker", "id": m, "speaker": 1, "words": [0, 1], "name": "Ann"}),
        json!({"op": "delete", "words": [1, 1]}),
        json!({"op": "place", "id": m, "words": [0, 0], "mode": "append"}),
        json!({"op": "pauses", "longest": 0.2, "keep": 0.05, "action": "delete"}),
        json!({"op": "import", "id": m, "items": [{"text": "hello there", "start": 0, "end": 1}]}),
        // words can be taken out of a transcript
        json!({"op": "set", "id": m, "words": [0, 0], "text": ""}),
        json!({"op": "remove", "ids": [m]}),
        json!({"op": "assemble", "spans": [{"id": m, "from": 0, "to": 1}], "name": "rough"}),
    ] {
        bad.rehearsed(app, "transcript", a);
    }
    for (a, w) in [
        (json!({"op": "create"}), "ids"),
        (json!({"op": "create", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "create", "ids": [still]}), "no sound"),
        (json!({"op": "create", "ids": [m], "stream": 4}), "stream 4"),
        (json!({"op": "create", "ids": [m], "stream": -1}), "stream"),
        (json!({"op": "create", "ids": [m], "language": "nix"}), "nix"),
        (json!({"op": "create", "ids": [m], "count": 2}), "count"),
        (json!({"op": "create", "clips": [f.title], "timeline": "one"}), "recording"),
        (json!({"op": "speakers", "ids": [m], "language": "en"}), "language"),
        (json!({"op": "speakers", "ids": [m], "count": 0}), "count"),
        (json!({"op": "speakers", "ids": [m], "count": -3}), "count"),
    ] {
        bad.no(app, "transcribe", a, &[w]);
    }
    bad.end()
}
#[test]
fn stories() {
    let (f, m) = spoken("stories");
    let (app, mut bad) = (&f.app, Wrong::default());
    for (a, w) in [
        (json!({"op": "shots", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "shots", "seed": 4}), "seed"),
        (json!({"op": "music", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "music", "ids": [m], "music": m}), "not both"),
        (json!({"op": "music"}), "music"),
        (json!({"op": "montage", "music": "media:99999"}), "99999"),
        (json!({"op": "montage", "music": m, "brief": "x"}), "brief"),
        
        (json!({"op": "montage", "music": m, "secs": -4}), "secs"),
        (json!({"op": "montage", "music": m, "size": [0, 10]}), "size"),
        (json!({"op": "montage", "music": m, "rate": "nix"}), "rate"),
        
        (json!({"op": "rough_cut", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "rough_cut", "pace": 2}), "pace"),
        (json!({"op": "rough_cut", "lines": [{"media": "media:99999", "start": 0, "end": 1, "text": "x"}]}), "99999"),
        (json!({"op": "highlights", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "highlights", "music": m}), "music"),
        (json!({"op": "plan", "plan": "plan:99999"}), "99999"),
        (json!({"op": "plan"}), "plan"),
        (json!({"op": "apply", "plan": "plan:99999"}), "99999"),
        (json!({"op": "apply"}), "plan"),
        (json!({"op": "judge", "ids": [m]}), "ids"),
        (json!({"op": "judge", "music": "media:99999"}), "99999"),
        (json!({"op": "judge", "limits": {"nothing": 1}}), "nothing"),
    ] {
        bad.no(app, "assemble", a, &[w]);
    }
    for (a, w) in [
        (json!({"op": "list", "since": 1}), "since"),
        (json!({"op": "changes"}), "since"),
        (json!({"op": "changes", "since": -1}), "since"),
        (json!({"op": "changes", "since": 99999}), "99999"),
        (json!({"op": "lease"}), "objects"),
        (json!({"op": "lease", "objects": []}), "objects"),
        (json!({"op": "lease", "objects": ["clip:99999"]}), "99999"),
        (json!({"op": "lease", "objects": ["track:V99"]}), "V99"),
        (json!({"op": "lease", "objects": ["timeline:99999"]}), "99999"),
        (json!({"op": "lease", "objects": [f.v], "seconds": -4}), "seconds"),
        (json!({"op": "lease", "objects": [f.v], "lease": 3}), "lease"),
        (json!({"op": "release", "lease": 99999}), "99999"),
        (json!({"op": "release", "lease": -1}), "lease"),
        (json!({"op": "release", "objects": [f.v]}), "objects"),
    ] {
        bad.no(app, "collab", a, &[w]);
    }
    for (a, w) in [
        (json!({"op": "visual", "clips": ["clip:99999"]}), "99999"),
        (json!({"op": "visual", "from": "9999"}), "02:46:39"),
        (json!({"op": "visual", "from": 3, "to": 1}), "'from'"),
        (json!({"op": "visual", "limits": {"nothing": 1}}), "nothing"),
        (json!({"op": "visual", "since_rev": -1}), "since_rev"),
        (json!({"op": "visual", "since_rev": 999999}), "999999"),
    ] {
        bad.no(app, "qc", a, &[w]);
    }
    for (a, w) in [
        (json!({"op": "create"}), "shape"),
        (json!({"op": "create", "shape": "nix"}), "nix"),
        (json!({"op": "create", "shape": "9:16", "size": [90, 160]}), "not both"),
        (json!({"op": "create", "shape": "9:16", "secs": -3}), "secs"),
        (json!({"op": "create", "shape": "9:16", "folder": "/x"}), "folder"),
        (json!({"op": "list", "shape": "9:16"}), "shape"),
        (json!({"op": "update"}), "variant"),
        (json!({"op": "update", "timeline": "timeline:99999"}), "99999"),
        (json!({"op": "detach"}), "follows no other"),
        (json!({"op": "render"}), "variant"),
        (json!({"op": "render", "folder": f.dir, "shape": "9:16"}), "shape"),
    ] {
        bad.no(app, "variant", a, &[w]);
    }
    bad.rehearsed(app, "variant", json!({"op": "create", "shape": "9:16", "reframe": false, "name": "tall"}));
    for (a, w) in [
        (json!({"op": "find"}), "clips"),
        (json!({"op": "find", "clips": ["clip:99999"]}), "99999"),
        (json!({"op": "find", "clips": [f.v], "kinds": ["nix"]}), "nix"),
        (json!({"op": "find", "clips": [f.v], "style": "blur"}), "style"),
        (json!({"op": "find", "clips": [f.s]}), "A1"),
        (json!({"op": "apply", "review": "review:99999"}), "99999"),
        (json!({"op": "apply"}), "review"),
        (json!({"op": "check", "clips": [f.v], "step": 0}), "step"),
        (json!({"op": "remove", "clips": [f.v]}), "nothing is covered"),
        (json!({"op": "remove"}), "clips"),
        (json!({"op": "list", "clips": ["clip:99999"]}), "99999"),
    ] {
        bad.no(app, "privacy", a, &[w]);
    }
    let r = json!({"recipe": 1, "id": "mine", "version": "1.0", "name": {"en": "m", "zh": "m"}, "about": {"en": "m", "zh": "m"}, "params": [], "steps": [{"id": "a", "tool": "marker", "args": {"op": "add", "at": "1s", "name": "from recipe"}}]});
    // (a person wrote it: it is reviewed, and runs as it is rehearsed)
    app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "recipe", json!({"op": "save", "recipe": r})).unwrap();
    for (a, w) in [
        (json!({"op": "list", "id": "mine"}), "id"),
        (json!({"op": "get", "id": "nix"}), "nix"),
        (json!({"op": "check"}), "recipe"),
        (json!({"op": "run", "id": "nix"}), "nix"),
        (json!({"op": "run", "id": "mine", "params": {"nothing": 1}}), "nothing"),
        (json!({"op": "run", "id": "mine", "run": "run:1"}), "run"),
        (json!({"op": "start", "id": "mine", "params": {"nothing": 1}}), "nothing"),
        (json!({"op": "next", "run": "run:99999"}), "99999"),
        (json!({"op": "stop", "run": "run:99999"}), "99999"),
        (json!({"op": "save", "recipe": r}), "overwrite"),
        (json!({"op": "save", "recipe": r, "id": "x"}), "id"),
        (json!({"op": "from_log", "id": "x", "from": 9, "until": 1}), "between 9 and 1"),
        (json!({"op": "from_log", "id": "x", "from": 999999}), "999999"),
        (json!({"op": "from_log", "id": "x", "from": -4}), "from"),
        (json!({"op": "review", "id": "nix"}), "nix"),
        (json!({"op": "import", "path": f.dir.join("nix.json")}), "nix.json"),
        (json!({"op": "export", "id": "nix", "path": f.dir.join("y.json")}), "nix"),
        (json!({"op": "remove", "id": "nix"}), "nix"),
        (json!({"op": "eval", "suite": "nix"}), "nix"),
        (json!({"op": "eval", "task": "nix"}), "nix"),
        (json!({"op": "setup", "task": "nix"}), "nix"),
        (json!({"op": "score", "task": "nix"}), "nix"),
        (json!({"op": "tasks", "task": "nix"}), "task"),
    ] {
        bad.no(app, "recipe", a, &[w]);
    }
    bad.rehearsed(app, "recipe", json!({"op": "run", "id": "mine"}));
    let out = f.dir.join("mine.json");
    ok(app, "recipe", json!({"op": "export", "id": "mine", "path": out}));
    std::fs::write(&out, "{}").unwrap();
    bad.no(app, "recipe", json!({"op": "export", "id": "mine", "path": out}), &["overwrite"]);
    bad.rehearsed(app, "recipe", json!({"op": "remove", "id": "mine"}));
    bad.end()
}
#[test]
fn single_operations() {
    let (f, m) = spoken("single");
    let (app, mut bad) = (&f.app, Wrong::default());
    let still = format!("media:{}", app.project().media.values().find(|m| m.info.has_video()).unwrap().id);
    for (a, w) in [
        (json!({"op": "pick_white", "clip": f.v}), "xy"),
        (json!({"op": "pick_white", "clip": f.v, "xy": [2, 0]}), "xy"),
        (json!({"op": "pick_white", "clip": f.v, "xy": [0.5]}), "xy"),
        (json!({"op": "pick_white", "clip": f.s, "xy": [0.5, 0.5]}), "sound"),
        (json!({"op": "pick_white", "clip": f.v, "xy": [0.5, 0.5], "at": "9999"}), "02:46:39"),
        (json!({"op": "pick_white", "clip": f.v, "xy": [0.5, 0.5], "node": "999"}), "999"),
        (json!({"op": "pick_white", "clip": f.title, "node": format!("node:{}/1", &f.v[5..]), "xy": [0.5, 0.5]}), "leave the clip out"),
        (json!({"op": "pick_grey", "clip": f.v, "xy": [0.5, 0.5], "keep": true}), "keep"),
        (json!({"op": "pick_black", "clip": f.v, "xy": [0.5, 0.5], "strength": 1}), "strength"),
    ] {
        bad.no(app, "grade", a, &[w]);
    }
    for o in ["pick_white", "pick_grey", "pick_black"] {
        bad.rehearsed(app, "grade", json!({"op": o, "clip": f.v, "xy": [0.25, 0.5]}));
    }
    for (a, w) in [
        (json!({"op": "pixel", "at": ["1s"]}), "xy"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [999, 1]}), "999"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [-1, 1]}), "-1"),
        (json!({"op": "pixel", "at": ["9999"], "xy": [1, 1]}), "02:46:39"),
        (json!({"op": "pixel", "at": ["1s", "2s"], "xy": [1, 1]}), "one"),
        (json!({"op": "pixel", "at": ["1s"], "clip": f.v, "xy": [1, 1]}), "not both"),
        (json!({"op": "pixel", "ids": [still], "clip": f.v, "xy": [1, 1]}), "not both"),
        (json!({"op": "pixel", "ids": [still, still], "xy": [1, 1]}), "one"),
        (json!({"op": "pixel", "ids": [m], "xy": [1, 1]}), "no video"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [1, 1], "radius": 99}), "radius"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [1, 1], "width": 99}), "width"),
        (json!({"op": "clip", "clip": f.v, "from": "1s"}), "not both"),
        (json!({"op": "clip", "clip": "clip:99999"}), "99999"),
        (json!({"op": "clip", "from": "9999"}), "02:46:39"),
        (json!({"op": "clip", "from": "2s", "to": "1s"}), "from"),
        (json!({"op": "clip", "clip": f.v, "max_tokens": -1}), "max_tokens"),
        (json!({"op": "clip", "clip": f.v, "fps": -1}), "fps"),
        (json!({"op": "clip", "clip": f.v, "as": "strip", "max_bytes": 100000}), "max_bytes"),
        (json!({"op": "clip", "clip": f.v, "as": "strip", "embed": true}), "embed"),
        (json!({"op": "clip", "clip": f.v, "xy": [1, 1]}), "xy"),
    ] {
        bad.no(app, "frame_get", a, &[w]);
    }
    // (the settings themselves are of the application: what does not need them)
    for (a, w) in [
        (json!({"op": "presets", "name": "x"}), "name"),
        (json!({"op": "preset_save", "name": "x", "keys": ["language"]}), "keys"),
        (json!({"op": "import", "path": f.dir.join("nix.pouncesettings"), "overwrite": true}), "overwrite"),
        (json!({"op": "export", "path": f.dir.join("a.pouncesettings"), "keep": true}), "keep"),
    ] {
        bad.no(app, "prefs", a, &[w]);
    }
    let json_file = f.dir.join("theirs.json");
    std::fs::write(&json_file, "what a person wrote").unwrap();
    for (a, w) in [
        (json!({"op": "list", "report": "x"}), "report"),
        (json!({"op": "get"}), "report"),
        (json!({"op": "get", "report": "nix"}), "nix"),
        (json!({"op": "get", "report": "nix", "section": "machine"}), ""),
        (json!({"op": "get", "section": "nix"}), "nix"),
        (json!({"op": "save"}), "path"),
        (json!({"op": "save", "path": json_file}), "overwrite"),
        (json!({"op": "save", "path": f.dir.join("b.json"), "bundle": "nix"}), "nix"),
        (json!({"op": "save", "path": f.dir.join("b.json"), "sections": ["nix"]}), "nix"),
        (json!({"op": "save", "path": f.dir.join("b.json"), "section": "machine"}), "section"),
    ] {
        bad.no(app, "diagnostics", a, if w.is_empty() { &[] } else { std::slice::from_ref(&w) });
    }
    bad.check(std::fs::read(&json_file).unwrap() == b"what a person wrote", "the file of a person".into());
    for (a, w) in [
        (json!({"op": "log", "limit": -1}), "limit"),
        (json!({"op": "log", "before": -1}), "before"),
        (json!({"op": "log", "tool": "nix"}), "nix"),
        (json!({"op": "log", "count": 1}), "count"),
        (json!({"op": "revert"}), "index"),
        (json!({"op": "revert", "index": 99999}), "99999"),
        (json!({"op": "revert", "index": -1}), "-1"),
        (json!({"op": "revert", "index": 1, "actor": "cli"}), "actor"),
        (json!({"op": "export_log"}), "path"),
        (json!({"op": "export_log", "path": json_file}), ""),
    ] {
        bad.no(app, "history", a, if w.is_empty() { &[] } else { std::slice::from_ref(&w) });
    }
    bad.check(std::fs::read(&json_file).unwrap() == b"what a person wrote", "the file of a person".into());
    for (a, w) in [
        (json!({"op": "bin_auto", "kinds": ["nix"]}), "nix"),
        (json!({"op": "bin_auto", "ids": [still]}), "ids"),
    ] {
        bad.no(app, "media_set", a, &[w]);
    }
    for (a, w) in [
        (json!({"op": "menu", "objects": ["clip:99999"]}), ""),
        (json!({"op": "menu", "name": "edit"}), "name"),
        (json!({"op": "gesture", "name": "edit"}), "name"),
        (json!({"op": "gesture"}), "window"),
        (json!({"op": "scopes", "path": "x"}), "path"),
    ] {
        bad.no(app, "ui_control", a, if w.is_empty() { &[] } else { std::slice::from_ref(&w) });
    }
    bad.end()
}
