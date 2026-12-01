//! Subtitles, titles and transitions, read one by one.
mod reads;
use reads::*;

fn subs(app: &App) -> Vec<String> {
    app.project().active().unwrap().subs.iter().flat_map(|t| t.clips.iter().map(|c| format!("clip:{}", c.id))).collect()
}
fn texts(app: &App) -> Vec<String> {
    app.project().active().unwrap().subs.iter().flat_map(|t| t.clips.iter().map(|c| c.gen_params.text("text").to_string())).collect()
}
#[test]
fn subtitles() {
    let f = film("subs");
    let (app, mut bad) = (&f.app, Wrong::default());
    ok(app, "subtitle", json!({"op": "add", "text": "two words here", "at": 2, "dur": 1}));
    let s = subs(app);
    let out = f.dir.join("x.srt");
    for (a, w) in [
        // every subtitle of the timeline would have this text
        (json!({"op": "set", "text": "x"}), "clips"),
        (json!({"op": "set", "clips": [s[0]], "track": "S1", "text": "x"}), "track"),
        (json!({"op": "set", "clips": [f.title], "text": "x"}), "subtitle"),
        (json!({"op": "set", "clips": [s[0]]}), "text"),
        (json!({"op": "set", "clips": [s[0]], "start": 3, "end": 2}), "end"),
        (json!({"op": "split", "clips": s}), "one subtitle"),
        (json!({"op": "split", "clips": [s[1]], "index": 99}), "99"),
        (json!({"op": "split", "clips": [s[1]], "index": -1}), "-1"),
        (json!({"op": "split", "clips": [s[1]], "at": "0.1s"}), "outside"),
        (json!({"op": "split", "clips": [s[1]], "text": "x"}), "text"),
        (json!({"op": "merge", "clips": [s[0]]}), "two or more"),
        (json!({"op": "merge", "clips": s, "track": "S1"}), "track"),
        (json!({"op": "shift", "clips": [s[0]], "track": "S1", "by": "1s"}), "not both"),
        (json!({"op": "shift", "clips": [s[0]]}), "by"),
        (json!({"op": "shift", "clips": [s[0]], "by": "-9s"}), "before the timeline"),
        (json!({"op": "shift", "track": "V1", "by": "1s"}), "subtitle track"),
        (json!({"op": "snap", "track": "S1", "to": "nix"}), "nix"),
        (json!({"op": "snap", "track": "S1", "to": "speech", "within": 1}), "within"),
        (json!({"op": "snap", "track": "S1", "within": 99}), "within"),
        (json!({"op": "words", "track": "S1"}), "transcript"),
        (json!({"op": "words"}), "transcript"),
        (json!({"op": "clip_style", "clips": [s[0]]}), "values"),
        (json!({"op": "clip_style", "clips": [s[0]], "values": {}}), "values"),
        (json!({"op": "clip_style", "clips": [s[0]], "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "clip_style", "clips": [s[0]], "values": {"text": "x"}}), "text"),
        (json!({"op": "clip_style", "values": {"size": 30}}), "clips"),
        (json!({"op": "style", "track": "S1", "values": {}}), "values"),
        (json!({"op": "style", "track": "V1", "values": {"size": 30}}), "subtitle track"),
        (json!({"op": "language", "track": "S1", "language": "nix"}), "nix"),
        (json!({"op": "language", "track": "S9", "language": "en"}), "S9"),
        (json!({"op": "replace", "find": "nix", "with": "x", "clips": [s[0]], "track": "S1"}), "not both"),
        (json!({"op": "replace", "find": "", "with": "x"}), "find"),
        (json!({"op": "replace", "find": "two"}), "with"),
        (json!({"op": "replace", "find": "(", "with": "x", "regex": true}), "("),
        (json!({"op": "replace", "find": "two", "with": "x", "clips": [f.title]}), "subtitle"),
        (json!({"op": "pair", "track": "S1"}), "with"),
        (json!({"op": "pair", "track": "S1", "with": "S1"}), "same track"),
        (json!({"op": "pair", "track": "S1", "with": "S9"}), "S9"),
        (json!({"op": "pair", "track": "S1", "texts": ["one"]}), "2 subtitles"),
        (json!({"op": "unpair", "track": "S1"}), "no pair"),
        (json!({"op": "unpair", "track": "S1", "language": "en"}), "language"),
        (json!({"op": "check", "track": "S1", "rules": {"nothing": 1}}), "nothing"),
        (json!({"op": "check", "track": "S1", "rules": {"max_cps": -4}}), "max_cps"),
        (json!({"op": "check", "clips": [s[0]]}), "clips"),
        (json!({"op": "fix", "track": "S9"}), "S9"),
        (json!({"op": "from_speech"}), "transcript"),
        (json!({"op": "export", "path": f.dir.join("x.nix")}), "nix"),
        (json!({"op": "export", "path": out, "tracks": ["V1"]}), "subtitle track"),
        (json!({"op": "export", "path": out, "tracks": ["S1"], "track": "S1"}), "not both"),
        (json!({"op": "export", "path": out, "merged": true}), "merged"),
    ] {
        bad.no(app, "subtitle", a, &[w]);
    }
    bad.check(texts(app) == ["one", "two words here"], format!("{:?}", texts(app)));
    // one of several that is no subtitle is said
    bad.says(app, "subtitle", json!({"op": "set", "clips": [s[0], f.title], "text": "one"}), &["warnings", &f.title]);
    for a in [
        json!({"op": "split", "clips": [s[1]], "index": 4}),
        json!({"op": "shift", "track": "S1", "by": "4f"}),
        json!({"op": "clip_style", "clips": [s[0]], "values": {"size": 30}}),
        json!({"op": "style", "track": "S1", "values": {"size": 40}}),
        json!({"op": "language", "track": "S1", "language": "en"}),
        json!({"op": "replace", "find": "one", "with": "1"}),
        json!({"op": "fix", "track": "S1"}),
    ] {
        bad.rehearsed(app, "subtitle", a);
    }
    // two subtitle tracks: which is meant is asked, where not all of them can be
    let n = subs(app).len();
    bad.rehearsed(app, "subtitle", json!({"op": "pair", "track": "S1", "texts": (0..n).map(|i| format!("x{i}")).collect::<Vec<_>>(), "language": "en"}));
    for (a, w) in [
        (json!({"op": "style", "values": {"size": 20}}), "S2"),
        (json!({"op": "language", "language": "zh-Hans"}), "S2"),
        (json!({"op": "shift", "by": "1s"}), "S2"),
        (json!({"op": "snap"}), "S2"),
        (json!({"op": "words"}), "S2"),
    ] {
        bad.no(app, "subtitle", a, &[w]);
    }
    // what is taken away is said with "": a language too
    bad.rehearsed(app, "subtitle", json!({"op": "language", "track": "S2", "language": ""}));
    ok(app, "subtitle", json!({"op": "language", "track": "S1", "language": "en"}));
    ok(app, "subtitle", json!({"op": "language", "track": "S2", "language": "en"}));
    // two files, not one over the other
    let r = bad.says(app, "subtitle", json!({"op": "export", "path": out, "tracks": ["S1", "S2"]}), &["files"]);
    let files: std::collections::BTreeSet<String> = r["files"].as_array().into_iter().flatten().map(|f| f["path"].to_string()).collect();
    bad.check(files.len() == 2, format!("two tracks of one language: {files:?}"));
    bad.no(app, "subtitle", json!({"op": "export", "path": out, "tracks": ["S1", "S1"]}), &["twice"]);
    // blanks are text too, where text is looked for
    ok(app, "subtitle", json!({"op": "add", "text": "a  b", "at": 8, "dur": 1, "track": "S1"}));
    bad.says(app, "subtitle", json!({"op": "replace", "find": "  ", "with": " "}), &["\"count\":1"]);
    bad.end()
}
#[test]
fn titles() {
    let f = film("titles");
    let (app, mut bad) = (&f.app, Wrong::default());
    let t = f.title.clone();
    ok(app, "title", json!({"op": "set", "clips": [t], "text": "Hello big world\nsecond"}));
    let two = ok(app, "title", json!({"op": "add", "text": "other", "at": 3, "dur": 1, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    let media = app.project().media.values().find(|m| m.info.has_video()).unwrap().id;
    let sound = app.project().media.values().find(|m| !m.info.has_video()).unwrap().id;
    for (a, w) in [
        (json!({"op": "get", "clips": [f.v]}), "not a title"),
        (json!({"op": "get", "text": "x"}), "text"),
        (json!({"op": "check", "clips": [f.s]}), "not a title"),
        (json!({"op": "animations", "clips": [t]}), "clips"),
        (json!({"op": "style", "values": {"color": "#ff0000"}}), "clips"),
        (json!({"op": "style", "clips": [t]}), "values"),
        (json!({"op": "style", "clips": [t], "values": {}}), "values"),
        (json!({"op": "style", "clips": [t], "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "find": "nix"}), "nix"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "find": "big", "nth": 4}), "nth"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "find": "big", "nth": -1}), "nth"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "nth": 1}), "find"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "whole": true}), "find"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "line": 9}), "line"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "line": -1}), "line"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "word": -1}), "word"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "word": 99}), "word"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "chars": [5, 99]}), "99"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "chars": [5]}), "chars"),
        (json!({"op": "style", "clips": [t], "values": {"weight": 700}, "line": 1, "word": 1}), "one of"),
        (json!({"op": "ruby", "clips": [t]}), "reading"),
        (json!({"op": "ruby", "clips": [t], "kind": "nix"}), "nix"),
        (json!({"op": "ruby", "clips": [t], "values": {"size": 1}}), "values"),
        (json!({"op": "replace", "find": "big", "with": "x", "clips": [t], "track": "V2"}), "not both"),
        (json!({"op": "replace", "find": "big", "with": "x", "clips": [f.v]}), "title"),
        (json!({"op": "fit"}), "clips"),
        (json!({"op": "fit", "clips": [t], "lines": -1}), "lines"),
        (json!({"op": "fit", "clips": [t], "width": 9}), "width"),
        (json!({"op": "fit", "clips": [t], "size": 9}), "size"),
        (json!({"op": "watermark"}), "text or media"),
        (json!({"op": "watermark", "text": "x", "media": format!("media:{media}")}), "one of them"),
        (json!({"op": "watermark", "media": "media:99999"}), "99999"),
        (json!({"op": "watermark", "media": format!("media:{sound}")}), "no picture"),
        (json!({"op": "watermark", "text": "x", "opacity": 900}), "opacity"),
        (json!({"op": "watermark", "text": "x", "position": "nix"}), "nix"),
        (json!({"op": "watermark", "text": "x", "from": 3, "to": 1}), "from"),
        (json!({"op": "watermark", "text": "x", "from": "9999"}), "02:46:39"),
        (json!({"op": "watermark", "remove": true}), "no watermark"),
        (json!({"op": "watermark", "remove": true, "text": "x"}), "remove"),
        (json!({"op": "template_save", "name": "x"}), "clip"),
        (json!({"op": "template_save", "clip": f.v, "name": "x"}), "no title"),
        (json!({"op": "template_save", "clips": [t, two], "name": "x"}), "one"),
        (json!({"op": "template_save", "clip": t, "clips": [two], "name": "x"}), "not both"),
        (json!({"op": "template_save", "clip": t, "name": "x", "intro": "1s"}), "intro"),
        (json!({"op": "template_save", "clip": t, "name": "a/b"}), "a/b"),
        (json!({"op": "template_save", "clip": t, "name": "x", "media": {"1": "media:1"}}), "media"),
        (json!({"op": "template_apply", "name": "nix"}), "nix"),
        (json!({"op": "template_list", "name": "nix"}), "name"),
    ] {
        bad.no(app, "title", a, &[w]);
    }
    ok(app, "title", json!({"op": "template_save", "clip": t, "name": "mine"}));
    let file = f.dir.join("mine.pouncetemplate");
    ok(app, "title", json!({"op": "template_save", "clip": t, "name": "mine", "path": file}));
    for (a, w) in [
        (json!({"op": "template_save", "clip": two, "name": "mine"}), "overwrite"),
        (json!({"op": "template_save", "clip": two, "name": "mine", "path": file}), "overwrite"),
        (json!({"op": "template_apply", "name": "mine", "path": file}), "not both"),
        (json!({"op": "template_apply", "name": "mine", "media": {"1": format!("media:{media}")}}), "media"),
        (json!({"op": "template_apply", "name": "mine", "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "template_apply", "name": "mine", "track": "A1"}), "A1"),
        (json!({"op": "template_apply", "name": "mine", "dur": "0"}), "dur"),
        (json!({"op": "template_apply", "name": "mine", "at": "marker:nix"}), "nix"),
    ] {
        bad.no(app, "title", a, &[w]);
    }
    for a in [
        json!({"op": "style", "clips": [t], "values": {"weight": 800}, "word": 2}),
        json!({"op": "replace", "find": "big", "with": "small"}),
        json!({"op": "fit", "clips": [t], "lines": 2, "width": 0.5}),
        json!({"op": "watermark", "text": "c", "opacity": 30}),
        json!({"op": "watermark", "remove": true}),
        json!({"op": "template_apply", "name": "mine", "at": 9, "dur": 1}),
    ] {
        bad.rehearsed(app, "title", a);
    }
    bad.end()
}
#[test]
fn transitions() {
    let f = film("transitions");
    let (app, mut bad) = (&f.app, Wrong::default());
    let still = app.project().media.values().find(|m| m.info.has_video()).unwrap().id;
    let mut v = vec![f.v.clone()];
    for i in 1..4 {
        v.push(ok(app, "place", json!({"source": {"media": format!("media:{still}"), "duration": 2}, "mode": "overwrite", "at": 2 + 2 * i, "track": "V1"}))["video"][0].as_str().unwrap().to_string());
    }
    let cut = |i: usize| format!("{}.head", v[i]);
    let tr = |i: usize| format!("transition:{}.head", &v[i][5..]);
    ok(app, "transition", json!({"op": "set", "edits": [cut(1)], "type": "wipe", "dur": "10f"}));
    for (a, w) in [
        (json!({"op": "toggle"}), "clips"),
        (json!({"op": "toggle", "edits": ["clip:99999.head"]}), "99999"),
        (json!({"op": "toggle", "edits": [cut(1)], "to": "nix"}), "nix"),
        (json!({"op": "toggle", "edits": [cut(1)], "to": "cut", "type": "wipe"}), "to=cut"),
        (json!({"op": "toggle", "edits": [cut(1)], "to": "cut", "dur": "4f"}), "to=cut"),
        (json!({"op": "toggle", "edits": [cut(1)], "track": "V1"}), "track"),
        (json!({"op": "toggle", "edits": [cut(1)], "clips": [v[2]]}), "not both"),
        (json!({"op": "replace", "type": "push"}), "where"),
        (json!({"op": "replace", "edits": [cut(1)]}), "type"),
        (json!({"op": "replace", "edits": [cut(1)], "type": "nix"}), "nix"),
        (json!({"op": "replace", "edits": [cut(1)], "type": "push", "with_type": "nix"}), "nix"),
        (json!({"op": "replace", "edits": [cut(1)], "type": "push", "with_type": "cross_dissolve"}), "cross_dissolve"),
        (json!({"op": "replace", "edits": [cut(1)], "type": "push", "everywhere": true}), "everywhere"),
        (json!({"op": "replace", "track": "V1", "type": "push", "everywhere": true}), "everywhere"),
        (json!({"op": "replace", "track": "V1", "edits": [cut(1)], "type": "push"}), "track"),
        (json!({"op": "replace", "edits": [cut(1)], "type": "audio_fade"}), "no transition"),
        (json!({"op": "copy", "edits": [cut(2)]}), "from"),
        (json!({"op": "copy", "from": tr(2), "edits": [cut(3)]}), "no transition"),
        (json!({"op": "copy", "from": "transition:99999.head", "edits": [cut(3)]}), "99999"),
        (json!({"op": "copy", "from": tr(1), "edits": [cut(1)]}), "where"),
        (json!({"op": "copy", "from": tr(1), "edits": [format!("{}.head", f.s)]}), "sound"),
        (json!({"op": "find", "type": "nix"}), "nix"),
        (json!({"op": "find", "track": "V9"}), "V9"),
        (json!({"op": "find", "from": "9999"}), "02:46:39"),
        (json!({"op": "find", "from": 3, "until": 1}), "from"),
        (json!({"op": "find", "dur": "4f"}), "dur"),
        (json!({"op": "check", "edits": ["clip:99999.head"]}), "99999"),
        (json!({"op": "check", "edits": [cut(1)], "type": "wipe"}), "type"),
        (json!({"op": "default", "type": "nix"}), "nix"),
        (json!({"op": "default", "type": "audio_fade"}), "audio_fade"),
        (json!({"op": "default", "type": "wipe", "sound": true}), "wipe"),
        (json!({"op": "default", "reset": true, "type": "wipe"}), "reset"),
        (json!({"op": "default", "dur": "0"}), "positive length"),
        (json!({"op": "default", "type": "wipe", "values": {"nothing": 1}}), "nothing"),
        (json!({"op": "preset_save", "name": "x"}), "from"),
        (json!({"op": "preset_save", "from": tr(2), "name": "x"}), "no transition"),
        (json!({"op": "preset_apply", "edits": [cut(2)]}), "preset"),
        (json!({"op": "preset_apply", "edits": [cut(2)], "preset": "own:99999"}), "99999"),
        (json!({"op": "preset_apply", "edits": [cut(2)], "preset": "own:99999", "type": "wipe"}), "type"),
    ] {
        bad.no(app, "transition", a, &[w]);
    }
    for a in [
        json!({"op": "toggle", "edits": [cut(2)], "to": "dissolve", "dur": "8f"}),
        json!({"op": "replace", "edits": [cut(1)], "type": "push"}),
        json!({"op": "copy", "from": tr(1), "edits": [cut(3)]}),
    ] {
        bad.rehearsed(app, "transition", a);
    }
    bad.end()
}
