//! Operations that were read for what they use (uses.rs): arguments that cannot be meant together, that have no effect with the others, values that
//! would be taken for something else. Refused by name, and nothing changes. The editing tools of every day.
#[macro_use]
mod reads2;
use reads2::*;
use serde_json::{Value, json};

#[test]
fn crop_fade_and_duration() {
    let f = film("crop");
    let (a, mut bad) = (&f.app, Wrong::default());
    bad.no(a, "crop", json!({"op": "set", "clips": [f.v]}), &["needs", "left", "soft"]);
    // a time that the clip does not have: not brought into it without a word
    bad.no(a, "crop", json!({"op": "get", "clips": [f.v], "at": 5}), &["not inside"]);
    bad.no(a, "crop", json!({"op": "set", "clips": [f.v], "left": 3, "at": 5}), &["not inside"]);
    bad.no(a, "crop", json!({"op": "aspect", "clips": [f.v], "ratio": "1:1", "at": 5}), &["not inside"]);
    bad.no(a, "crop", json!({"op": "aspect", "clips": [f.v], "ratio": "1:1", "soft": 3}), &["does not take soft", "op=set"]);
    bad.no(a, "crop", json!({"op": "reset", "clips": [f.v], "stays": true}), &["does not take stays"]);
    bad.no(a, "fade", json!({"op": "set", "clips": [f.v]}), &["needs", "in", "out", "curve"]);
    bad.no(a, "fade", json!({"op": "clear", "clips": [f.v], "curve": "linear"}), &["does not take curve"]);
    bad.no(a, "fade", json!({"op": "set", "clips": [f.v], "in": "5f", "curve": "linear", "curve_in": "linear"}), &["curve_in"]);
    bad.no(a, "fade", json!({"op": "set", "clips": [f.s], "in": "5f", "curve": "linear", "curve_in": "linear"}), &["curve", "curve_in", "not both"]);
    bad.no(a, "duration", json!({"op": "set", "clips": [f.v], "length": "2s", "ripple": false, "ripple_tracks": "same"}), &["ripple_tracks", "ripple=false"]);
    // no room and no ripple: by what there is, not by a clip that is cut
    bad.no(a, "duration", json!({"op": "set", "clips": [f.v], "length": "9s", "ripple": false}), &["the next clip is there"]);
    bad.end()
}
#[test]
fn gaps_nudges_and_moves() {
    let f = film("gap");
    let (a, mut bad) = (&f.app, Wrong::default());
    let gap = json!(["V1@5s"]);
    bad.no(a, "gap", json!({"op": "trim", "gaps": gap, "edge": "tail", "delta": "2f", "linked": false}), &["linked", "ripple=false"]);
    bad.no(a, "gap", json!({"op": "trim", "gaps": gap, "edge": "tail", "delta": "2f", "ripple": false, "ripple_tracks": "same"}), &["ripple_tracks", "ripple=false"]);
    bad.no(a, "gap", json!({"op": "list", "from": 5, "to": 3}), &["'to' must be after 'from'"]);
    bad.no(a, "gap", json!({"op": "list", "longer": "3s", "shorter": "1s"}), &["longer", "shorter"]);
    bad.no(a, "gap", json!({"op": "fill", "gaps": gap, "source": {"media": f.still, "inn": 1}}), &["inn"]);
    bad.no(a, "nudge", json!({"op": "clips", "clips": [f.w], "by": "1f", "step": "5f"}), &["step", "steps"]);
    bad.no(a, "nudge", json!({"op": "clips", "clips": [f.w], "by": "1f", "ripple_tracks": "same"}), &["does not take ripple_tracks"]);
    bad.no(a, "nudge", json!({"op": "cuts", "cuts": [format!("{}.head", f.w)], "by": "1f", "how": "trim", "ripple_tracks": "same"}), &["ripple_tracks", "how=ripple"]);
    bad.no(a, "nudge", json!({"op": "sound", "clips": [f.s], "by": "1f", "linked": true}), &["does not take linked"]);
    bad.no(a, "pan_zoom", json!({"op": "set", "clips": [f.v], "start": {"zoom": 1}, "end": {"zoom": 1.5}, "amount": 2}), &["amount", "preset"]);
    bad.no(a, "pan_zoom", json!({"op": "set", "clips": [f.v], "preset": "zoom_in", "lock": false}), &["lock", "start"]);
    bad.no(a, "pan_zoom", json!({"op": "set", "clips": [f.v], "start": {"zoom": 1.2, "x": 3}, "end": {"zoom": 1.5}}), &["zoom", "x"]);
    bad.no(a, "pan_zoom", json!({"op": "set", "clips": [f.v], "start": {"w": 100, "cx": 0.2}, "end": {"zoom": 1.5}}), &["cx", "zoom"]);
    bad.no(a, "pan_zoom", json!({"op": "swap", "clips": [f.v], "ease": "linear"}), &["does not take ease"]);
    bad.end()
}
#[test]
fn sources_and_places() {
    let f = film("match");
    let (a, mut bad) = (&f.app, Wrong::default());
    bad.no(a, "match_frame", json!({"op": "source", "clip": f.v, "track": "V2"}), &["clip", "track", "not both"]);
    bad.no(a, "match_frame", json!({"op": "uses", "clip": f.v, "media": f.other}), &["clip", "media", "not both"]);
    for n in [0, -1] {
        bad.no(a, "match_frame", json!({"op": "uses", "media": f.still, "limit": n}), &["limit"]);
        bad.no(a, "media_table", json!({"op": "rows", "limit": n}), &["limit"]);
        bad.no(a, "timeline_compare", json!({"a": "one", "b": "two", "limit": n}), &["limit"]);
    }
    bad.no(a, "media_table", json!({"op": "rows", "offset": -1}), &["offset"]);
    // every condition counts
    let r = ok(a, "media_table", json!({"op": "rows", "ids": [f.still, f.tone], "text": "kind:audio"}));
    is!(bad, "ids and text", r["total"].as_u64(), Some(1));
    // a cell without its value is a slip, not an empty cell
    ok(a, "media_table", json!({"op": "set", "cells": [{"id": f.still, "column": "scene", "value": "12"}]}));
    bad.no(a, "media_table", json!({"op": "set", "cells": [{"id": f.still, "column": "scene"}]}), &["value"]);
    bad.no(a, "media_table", json!({"op": "set", "cells": [{"id": f.still, "column": "scene", "value": "1", "val": 2}]}), &["val"]);
    ok(a, "media_table", json!({"op": "set", "cells": [{"id": f.still, "column": "scene", "value": ""}]}));
    ok(a, "timeline", json!({"op": "duplicate", "name": "two"}));
    bad.no(a, "timeline_compare", json!({"a": "one", "b": "two", "tracks": ["V9"]}), &["V9"]);
    let at = |x: Value| json!({"op": "clip", "clip": f.v, "source": f.other}).as_object().unwrap().iter().chain(x.as_object().unwrap()).map(|(k, v)| (k.clone(), v.clone())).collect::<serde_json::Map<_, _>>();
    for x in [json!({"at": 1}), json!({"source_at": 0}), json!({"align": "tail", "at": 1}), json!({"align": "fit", "source_at": 0})] {
        bad.no(a, "replace", Value::Object(at(x)), &["align=playhead"]);
    }
    bad.no(a, "replace", json!({"op": "clip", "clip": f.v, "source": {"media": f.other, "inn": 1}}), &["inn"]);
    bad.no(a, "replace", json!({"op": "media", "media": f.still, "with": f.other, "align": "fit"}), &["does not take align"]);
    bad.end()
}
#[test]
fn stills_and_timelines_from_media() {
    let f = film("build");
    let (a, mut bad) = (&f.app, Wrong::default());
    let d = f.dir.join("out");
    ok(a, "marker", json!({"op": "add", "at": 1, "name": "m"}));
    for x in [json!({"as": "markers", "clips": [f.v]}), json!({"as": "markers", "at": ["1"]}), json!({"as": "times", "at": ["1"], "color": "pink"}), json!({"as": "clips", "clips": [f.v], "from": 1}), json!({"clips": [f.v]}), json!({"as": "times", "at": ["1"], "which": "last"})] {
        let mut x = x;
        x["op"] = json!("plan");
        bad.no(a, "still_export", x, &["as="]);
    }
    bad.no(a, "still_export", json!({"op": "plan", "as": "times", "at": ["1"], "size": [64, 36]}), &["does not take size"]);
    bad.no(a, "still_export", json!({"op": "times", "folder": d, "at": ["1"], "quality": 0.5}), &["quality", "jpg"]);
    bad.no(a, "still_export", json!({"op": "markers", "folder": d, "from": 3, "to": 2}), &["'to' must be after 'from'"]);
    bad.no(a, "still_export", json!({"op": "times", "folder": d, "at": ["1"], "name": "{nix}"}), &["nix"]);
    if d.exists() {
        bad.0.push("a refusal made the folder".into())
    }
    for x in [
        json!({"media": [f.still], "bin": "nix"}),
        json!({"media": [f.still], "text": "kind:still"}),
    ] {
        let mut x = x;
        x["op"] = json!("media");
        bad.no(a, "timeline_build", x, &["media", "not both"]);
    }
    for (x, w) in [
        (json!({"transition_length": "5f"}), &["transition_length", "transition"][..]),
        (json!({"gap": "-5f"}), &["gap"]),
        (json!({"trim_ends": "-5f"}), &["trim_ends"]),
        (json!({"handles": "-5f"}), &["handles"]),
        (json!({"video": false, "audio": false}), &["video", "audio"]),
        (json!({"transition": "nix"}), &["nix"]),
        (json!({"rate": "nix"}), &["nix"]),
    ] {
        let mut x = x;
        (x["op"], x["media"]) = (json!("media"), json!([f.still, f.other]));
        bad.no(a, "timeline_build", x, w);
    }
    bad.no(a, "timeline_build", json!({"op": "handles", "handles": "-5f"}), &["handles"]);
    bad.no(a, "timeline_build", json!({"op": "handles", "handles": "5f", "gap": "-5f"}), &["gap"]);
    bad.no(a, "media_analyze", json!({"op": "palette", "at": 1, "dur": "2s"}), &["dur", "add"]);
    bad.no(a, "speed", json!({"op": "ramp", "clip": f.s, "segments": [{"part": 0.5, "percent": 50, "speed": 2}, {"part": 0.5, "percent": 100}]}), &["speed"]);
    bad.no(a, "speed", json!({"op": "fit", "clips": [f.s], "ripple": true}), &["does not take ripple"]);
    bad.no(a, "playback", json!({"op": "loop"}), &["on"]);
    bad.no(a, "playback", json!({"op": "range", "from": 3, "to": 1}), &["after 'from'"]);
    bad.end()
}
