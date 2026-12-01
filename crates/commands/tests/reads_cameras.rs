//! Operations that were read for what they use (uses.rs), as in reads_edit.rs: the render cache, work in the background, recordings on one clock, angles,
//! takes.
#[macro_use]
mod reads2;

use reads2::*;
use serde_json::{Value, json};

#[test]
fn the_cache_and_what_works_in_the_background() {
    let f = film("cache");
    let (a, mut bad) = (&f.app, Wrong::default());
    bad.no(a, "cache", json!({"op": "set"}), &["needs", "mode", "folder"]);
    bad.no(a, "cache", json!({"op": "mark", "clips": [f.v], "from": 1}), &["clips, or from and to"]);
    bad.no(a, "cache", json!({"op": "mark", "from": 3, "to": 1}), &["'to' must be after 'from'"]);
    // what is thrown away is what was said, not everything
    bad.no(a, "cache", json!({"op": "clear", "from": 1, "to": 2}), &["what=range"]);
    bad.no(a, "cache", json!({"op": "clear", "days": 3}), &["what=unused"]);
    bad.no(a, "cache", json!({"op": "clear", "project": "x"}), &["what=project"]);
    bad.no(a, "cache", json!({"op": "clear", "what": "all", "clips": [f.v]}), &["what=range"]);
    bad.no(a, "cache", json!({"op": "clear", "what": "range"}), &["needs from, to, clips or of"]);
    for n in [0, -3] {
        bad.no(a, "cache", json!({"op": "verify", "from": 1, "to": 2, "samples": n}), &["samples"]);
    }
    let r = ok(a, "cache", json!({"op": "mark", "from": 5, "to": 99}));
    is!(bad, "an end behind the end is told", r["clamped"].as_array().map(Vec::len), Some(1));
    bad.no(a, "tasks", json!({"op": "pause", "id": "task:1", "all": true}), &["id or all"]);
    bad.no(a, "tasks", json!({"op": "pause"}), &["id", "all"]);
    bad.no(a, "tasks", json!({"op": "cancel", "id": "job:1", "all": true}), &["does not take all"]);
    bad.no(a, "render_in_place", json!({"op": "start", "clips": [f.v], "handles": -2, "to": f.dir}), &["handles"]);
    bad.no(a, "render_in_place", json!({"op": "revert", "clips": [f.v], "codec": "prores422"}), &["does not take codec"]);
    bad.no(a, "media_proxy", json!({"op": "remove"}), &["ids"]);
    bad.no(a, "media_proxy", json!({"op": "relink", "folder": f.dir, "path": f.dir}), &["does not take path"]);
    bad.end()
}
#[test]
fn recordings_on_one_clock() {
    let f = film("sync");
    let (a, mut bad) = (&f.app, Wrong::default());
    let ids = json!([f.still, f.tone]);
    for (tool, op, list) in [("media_sync", "find", "ids"), ("multicam", "create", "media")] {
        let call = |x: Value| {
            let mut x = x;
            (x["op"], x[list]) = (json!(op), ids.clone());
            x
        };
        bad.no(a, tool, call(json!({"method": "start", "offsets": [0, 1]})), &["offsets", "method=offset"]);
        bad.no(a, tool, call(json!({"offsets": [0, 1]})), &["offsets", "method=offset"]);
        bad.no(a, tool, call(json!({"method": "offset"})), &["offsets"]);
        bad.no(a, tool, call(json!({"method": "timecode", "distances": [0, 1]})), &["distances", "sound"]);
        bad.no(a, tool, call(json!({"method": "start", "max_offset": 3})), &["max_offset", "sound"]);
        bad.no(a, tool, call(json!({"method": "in", "least": 0.2})), &["least", "sound"]);
        // a reference that has no place is not another one
        bad.no(a, tool, call(json!({"method": "in", "reference": f.tone})), &[&f.tone, "in point"]);
    }
    bad.no(a, "media_sync", json!({"op": "list", "ids": ["media:99999"]}), &["99999"]);
    bad.no(a, "media_sync", json!({"op": "detach", "ids": [f.still]}), &["no external sound"]);
    bad.no(a, "media_sync", json!({"op": "nudge", "ids": [f.still], "by": "5ms"}), &["no external sound"]);
    bad.no(a, "media_sync", json!({"op": "attach", "ids": [f.still], "sounds": [f.tone], "method": "start", "mode": "slip"}), &["replace or append"]);
    ok(a, "media_sync", json!({"op": "attach", "ids": [f.still], "sounds": [f.tone], "method": "start"}));
    bad.no(a, "media_sync", json!({"op": "nudge", "ids": [f.still], "sounds": [f.other], "by": "5ms"}), &[f.other.trim_start_matches("media:")]);
    bad.no(a, "media_sync", json!({"op": "detach", "ids": [f.still], "sounds": [f.other]}), &[f.other.trim_start_matches("media:")]);
    bad.end()
}
#[test]
fn angles() {
    let f = film("angles");
    let (a, mut bad) = (&f.app, Wrong::default());
    let pair = json!([f.still, f.other]);
    bad.no(a, "multicam", json!({"op": "create", "media": pair, "angles": [{"name": "a", "media": [f.tone]}], "method": "start"}), &["media, or angles"]);
    bad.no(a, "multicam", json!({"op": "create", "angles": [{"name": "a", "media": [f.still, "nix"]}, {"name": "b", "media": [f.other]}], "method": "start"}), &["nix"]);
    bad.no(a, "multicam", json!({"op": "create", "angles": [{"name": "a", "media": [f.still], "medium": 1}, {"media": [f.other]}], "method": "start"}), &["medium"]);
    bad.no(a, "multicam", json!({"op": "create", "media": pair, "method": "start", "sound_angle": 9}), &["no angle 9"]);
    bad.no(a, "multicam", json!({"op": "auto_group", "min": 0}), &["min"]);
    let o = ok(a, "multicam", json!({"op": "create", "media": pair, "method": "start", "name": "Cams", "place": true}));
    let (tl, clip) = (o["timeline"].as_str().unwrap().to_string(), o["placed"]["video"][0].as_str().unwrap().to_string());
    bad.no(a, "multicam", json!({"op": "info", "clip": clip, "multicam": tl}), &["clip or multicam"]);
    bad.no(a, "multicam", json!({"op": "switch", "clip": clip, "cuts": [{"at": "clip:x", "angle": 1}], "angle": 1}), &["cuts, or at and angle"]);
    bad.no(a, "multicam", json!({"op": "switch", "clip": clip, "cuts": [{"at": 9, "angle": 1, "cut": true}]}), &["'cut'"]);
    bad.no(a, "multicam", json!({"op": "switch", "clip": clip, "at": 500, "angle": 1}), &["not inside"]);
    bad.no(a, "multicam", json!({"op": "audio", "clip": clip, "mode": "mix", "sound": "mix"}), &["mode or sound"]);
    bad.no(a, "multicam", json!({"op": "audio", "clip": clip, "clips": [clip], "mode": "mix"}), &["clip or clips"]);
    bad.no(a, "multicam", json!({"op": "flatten", "clip": clip, "clips": [clip]}), &["clip or clips"]);
    bad.no(a, "multicam", json!({"op": "auto_switch", "clip": clip, "rules": {"min_shots": 3}}), &["min_shots"]);
    bad.no(a, "multicam", json!({"op": "grade", "clips": [f.v], "per": "angle"}), &["multicam"]);
    // every multicam clip that was named is joined, not those of the first
    let o = ok(a, "multicam", json!({"op": "create", "media": pair, "method": "start", "name": "More", "place": true}));
    let more = o["placed"]["video"][0].as_str().unwrap().to_string();
    let cut = |c: &str| {
        let s = a.project().active().unwrap().clone();
        let k = s.clip(pn_commands::parse_id(c).unwrap()).unwrap().clone();
        let at = s.rate.to_frame(k.start) + 10;
        ok(a, "edit", json!({"op": "split", "clips": [c], "at": format!("{at}f")}));
    };
    let n = || a.project().active().unwrap().tracks().map(|t| t.clips.len()).sum::<usize>();
    let before = n();
    cut(&clip);
    cut(&more);
    ok(a, "multicam", json!({"op": "join", "clips": [clip, more]}));
    is!(bad, "clips after the join", n(), before);
    bad.end()
}
#[test]
fn takes_and_trimming_while_it_plays() {
    let f = film("takes");
    let (a, mut bad) = (&f.app, Wrong::default());
    let two = json!([f.v, f.w]);
    ok(a, "take", json!({"op": "add", "clip": f.v, "media": [f.other]}));
    ok(a, "take", json!({"op": "add", "clip": f.w, "media": [f.still]}));
    bad.no(a, "take", json!({"op": "list", "clip": f.v, "clips": two}), &["clip or clips"]);
    // one clip, not the first of several
    for x in [json!({"op": "add", "media": [f.still]}), json!({"op": "select", "take": 1}), json!({"op": "rate", "rating": 3}), json!({"op": "remove", "take": 1})] {
        let mut x = x;
        x["clips"] = two.clone();
        bad.no(a, "take", x, &["one clip"]);
    }
    bad.no(a, "take", json!({"op": "select", "clip": f.v, "take": 1, "ripple_tracks": "same"}), &["ripple_tracks", "length=ripple"]);
    for x in [json!({"op": "select", "take": 7}), json!({"op": "rate", "take": 7, "rating": 2}), json!({"op": "remove", "take": 7})] {
        let mut x = x;
        x["clip"] = json!(f.v);
        bad.no(a, "take", x, &["7"]);
    }
    bad.no(a, "take", json!({"op": "rate", "clip": f.v, "rating": 9}), &["rating"]);
    bad.no(a, "take", json!({"op": "add", "clip": f.s, "media": [f.tone], "in": "3s", "out": "1s"}), &["in"]);
    bad.no(a, "take", json!({"op": "add", "clip": f.s, "media": [f.tone], "in": "99s"}), &["1:39"]);
    let d = |x: Value| {
        let mut x = x;
        x["op"] = json!("dynamic");
        x
    };
    bad.no(a, "trim", d(json!({"clip": f.v, "delta": "2f"})), &["edge"]);
    bad.no(a, "trim", d(json!({"clip": f.v, "edge": "tail", "edits": [{"clip": f.v, "edge": "tail"}], "delta": "2f"})), &["edits"]);
    bad.no(a, "trim", d(json!({"edits": [{"clip": f.v, "edge": "end"}], "delta": "2f"})), &["end", "head, tail"]);
    bad.no(a, "trim", d(json!({"edits": [{"clip": f.v}], "delta": "2f"})), &["edge"]);
    bad.no(a, "trim", d(json!({"clip": f.v, "edge": "tail", "delta": "2f", "to": 3})), &["to", "delta", "one of"]);
    bad.no(a, "trim", d(json!({"clip": f.v, "edge": "tail", "delta": "2f", "rate": 2, "seconds": 1})), &["one of"]);
    bad.no(a, "trim", d(json!({"clip": f.v, "edge": "tail", "rate": 2})), &["seconds"]);
    bad.no(a, "trim", d(json!({"clip": f.v, "edge": "tail", "delta": "2f", "mode": "roll", "ripple_tracks": "same"})), &["ripple_tracks", "mode=ripple"]);

    bad.end()
}
