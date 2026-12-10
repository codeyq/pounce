//! Transitions as commands: putting them on cuts, changing many, handles, the default, presets; every one undone to the byte.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// The default transition is one for the person, so for all tests of this process: the one that changes it is alone.
static DEFAULT: std::sync::RwLock<()> = std::sync::RwLock::new(());
fn shared() -> std::sync::RwLockReadGuard<'static, ()> {
    DEFAULT.read().unwrap_or_else(|e| e.into_inner())
}
/// Four clips of 50 frames on V1 and their sound on A1. Media are not there: edits do not need them. The second has 4 frames after it, the third
/// 6 before it; the others have plenty.
fn kit(name: &str) -> Kit {
    let k = empty(name);
    let r = FrameRate::new(25, 1);
    let mut p = Project { name: "T".into(), ..Default::default() };
    let mut ids = vec![];
    for (i, len) in [500i64, 154, 500, 500].into_iter().enumerate() {
        let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: len, duration: r.from_frame(len), ..Default::default() };
        let a = AudioStream { track: 1, codec: "aac".into(), sample_rate: 48000, channels: 2, duration: r.from_frame(len), ..Default::default() };
        let info = MediaInfo { video: vec![v], audio: vec![a], duration: r.from_frame(len), ..Default::default() };
        ids.push(p.add_media(MediaItem { name: format!("C{i}"), path: format!("/no/C{i}.mov"), info, offline: true, ..Default::default() }));
    }
    k.app.engine.doc.reset(p);
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 64]}));
    for (m, a) in [(0, 100), (1, 100), (2, 6), (3, 100)] {
        k.ok("place", json!({"source": {"media": format!("media:{}", ids[m]), "in": format!("{a}f"), "duration": "50f"}, "mode": "append"}));
    }
    k
}
fn clips(k: &Kit, audio: bool) -> Vec<Id> {
    let p = k.p();
    let s = p.active().unwrap();
    let l = if audio { &s.audio } else { &s.video };
    l[0].clips.iter().map(|c| c.id).collect()
}
fn head(k: &Kit, c: Id) -> Option<Transition> {
    k.p().active().unwrap().clip(c).unwrap().head.clone()
}
fn frames(t: &Transition) -> i64 {
    FrameRate::new(25, 1).to_frame_round(t.dur)
}
fn edit(c: Id) -> String {
    format!("clip:{c}.head")
}
/// The command can be taken back to the byte, and done again to the byte.
fn undone(k: &Kit, tool: &str, a: Value) -> Value {
    let text = |k: &Kit| serde_json::to_string(&*k.p()).unwrap();
    let before = text(k);
    let o = k.ok(tool, a.clone());
    let after = text(k);
    assert_ne!(before, after, "{a} changed nothing");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(text(k), before, "{a}");
    k.ok("history", json!({"op": "redo"}));
    assert_eq!(text(k), after, "{a}");
    o
}
#[test]
fn put_on_cuts_and_said_where() {
    let _alone = shared();
    let k = kit("trans-add");
    let v = clips(&k, false);
    // between chosen clips, and on no other cut
    let o = undone(&k, "transition", json!({"op": "add", "clips": [format!("clip:{}", v[0]), format!("clip:{}", v[1])], "type": "wipe", "dur": "8f", "align": "end", "values": {"angle": 30, "ease": "smooth"}}));
    assert_eq!((o["count"].as_i64(), o["transitions"][0]["edit"].as_str()), (Some(1), Some(format!("transition:{}.head", v[1]).as_str())), "{o}");
    let t = head(&k, v[1]).unwrap();
    assert_eq!((t.kind.as_str(), frames(&t), t.align), ("wipe", 8, 1.0));
    // what is there stays and is named
    let o = undone(&k, "transition", json!({"op": "add", "track": "V1", "dur": "4f"}));
    assert_eq!((o["count"].as_i64(), o["skipped"].as_array().unwrap().len()), (Some(2), 1), "{o}");
    assert_eq!(head(&k, v[1]).unwrap().kind, "wipe");
    let f = k.ok("transition", json!({"op": "find", "track": "V1"}));
    assert_eq!(f["count"], 3);
    assert_eq!(k.ok("transition", json!({"op": "find", "type": "wipe"}))["count"], 1);
    // an edit named from its other side is the same edit
    let o = undone(&k, "transition", json!({"op": "toggle", "edits": [format!("clip:{}.tail", v[0])], "to": "cut"}));
    assert_eq!(o["now"], "cut");
    assert!(head(&k, v[1]).is_none());
    let o = undone(&k, "transition", json!({"op": "set", "clip": format!("clip:{}", v[0]), "edge": "tail", "type": "cross_dissolve", "dur": "6f"}));
    assert!(head(&k, v[1]).is_some_and(|t| t.kind == "cross_dissolve") && k.p().active().unwrap().clip(v[0]).unwrap().tail.is_none() && o["warnings"].is_null(), "{o}");
    // (where nothing follows it is the end)
    undone(&k, "transition", json!({"op": "set", "clip": format!("clip:{}", v[3]), "edge": "tail", "type": "cross_dissolve", "dur": "6f"}));
    assert!(k.p().active().unwrap().clip(v[3]).unwrap().tail.is_some());
    k.ok("transition", json!({"op": "remove", "edits": [format!("clip:{}.tail", v[3]), edit(v[1])]}));
    assert!(k.no("transition", json!({"op": "add", "clips": [format!("clip:{}", v[0])], "type": "dissolve_of_dreams"})).contains("cross_dissolve"));
    assert!(k.no("transition", json!({"op": "set", "edits": ["clip:1.middle"]})).contains("head"));
    assert!(k.no("transition", json!({"op": "set", "edits": [edit(v[1])], "align": 2})).contains("0 to 1") || k.no("transition", json!({"op": "set", "edits": [edit(v[1])], "align": 2})).contains("from 0"));
}
#[test]
fn toggles_between_cut_dissolve_and_smooth_cut() {
    let _alone = shared();
    let k = kit("trans-toggle");
    let v = clips(&k, false);
    let toggle = |to: Option<&str>| {
        let mut a = json!({"op": "toggle", "edits": [edit(v[1]), edit(v[3])], "dur": "6f"});
        if let Some(t) = to {
            a["to"] = json!(t);
        }
        undone(&k, "transition", a)
    };
    assert_eq!(toggle(None)["now"], "dissolve");
    assert_eq!([head(&k, v[1]).unwrap().kind, head(&k, v[3]).unwrap().kind], ["cross_dissolve", "cross_dissolve"]);
    assert_eq!(toggle(None)["now"], "smooth");
    assert_eq!((head(&k, v[1]).unwrap().kind.as_str(), frames(&head(&k, v[1]).unwrap())), ("morph_cut", 6));
    assert_eq!(toggle(None)["now"], "cut");
    assert!(head(&k, v[1]).is_none() && head(&k, v[3]).is_none());
    assert_eq!(toggle(Some("smooth"))["now"], "smooth");
    // sound knows no smooth cut: it goes between cut and crossfade
    let a = clips(&k, true);
    let e = json!({"op": "toggle", "edits": [edit(a[1])], "dur": "6f"});
    assert_eq!(undone(&k, "transition", e.clone())["now"], "dissolve");
    assert_eq!(head(&k, a[1]).unwrap().kind, "audio_fade");
    assert_eq!(undone(&k, "transition", e)["now"], "cut");
}
/// A cut of sound has one kind of transition, the crossfade, with shapes: what is asked for and is none is refused and told what there is, as on a cut of pictures, where
/// the same nonsense is refused; no such word becomes a crossfade. Lengths, alignments and values are read as on pictures; a batch that holds one of them does nothing.
#[test]
fn a_cut_of_sound_takes_what_sound_has() {
    let _alone = shared();
    let k = kit("trans-sound");
    let (v, a) = (clips(&k, false), clips(&k, true));
    let bytes = |k: &Kit| serde_json::to_string(&*k.p()).unwrap();
    let before = bytes(&k);
    for kind in ["nonsense", "wipe", "push", "cross_dissolve", "morph_cut", "dissolve", "constant_gain", "constant_power", "equal_gain", "equal_power", "linear", "s_curve", "exponential", ""] {
        for op in ["set", "add", "add_all"] {
            let e = k.no("transition", json!({"op": op, "edits": [edit(a[1])], "type": kind}));
            if kind.is_empty() {
                continue;
            }
            assert!(e.contains(kind) && e.contains("audio_fade") && e.contains("linear") && e.contains("equal_power") && e.contains("s_curve"), "{op} {kind}: {e}");
            assert_eq!(bytes(&k), before, "{op} {kind}: nothing is done");
        }
    }
    // the words that are of Premiere and Resolve say which curve they are
    assert!(k.no("transition", json!({"op": "set", "edits": [edit(a[1])], "type": "constant_power"})).contains("is the curve equal_power"));
    assert!(k.no("transition", json!({"op": "set", "edits": [edit(a[1])], "type": "equal_gain"})).contains("is the curve linear"));
    // what sound has: the crossfade in every shape
    for (i, curve) in ["linear", "equal_power", "s_curve", "exponential", "logarithmic"].iter().enumerate() {
        let o = undone(&k, "transition", json!({"op": "set", "edits": [edit(a[1])], "type": "audio_fade", "dur": "10f", "align": "start", "values": {"curve": curve}}));
        assert_eq!(o["transitions"][0]["type"], "audio_fade", "{o}");
        let t = head(&k, a[1]).unwrap();
        let f = schemas::transition("audio_fade").unwrap();
        assert_eq!((t.kind.as_str(), frames(&t), t.align, t.params.float(f, "curve", Time::ZERO) as usize), ("audio_fade", 10, 0.0, i), "{curve}");
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(bytes(&k), before, "{curve}");
    }
    // with no kind it is the crossfade, at the alignment that is asked for
    let o = undone(&k, "transition", json!({"op": "set", "edits": [edit(a[1])], "dur": "10f", "align": "end"}));
    assert_eq!((o["transitions"][0]["type"].as_str(), head(&k, a[1]).unwrap().align), (Some("audio_fade"), 1.0), "{o}");
    k.ok("history", json!({"op": "undo"}));
    // pictures and sound together: what is asked for is the picture's, the sound is crossfaded, and it says so
    let o = undone(&k, "transition", json!({"op": "set", "edits": [edit(v[1]), edit(a[1])], "type": "wipe", "dur": "10f"}));
    let types: Vec<&str> = o["transitions"].as_array().unwrap().iter().map(|t| t["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["wipe", "audio_fade"], "{o}");
    k.ok("history", json!({"op": "undo"}));
    // nonsense with a picture among them is refused as on the picture
    let e = k.no("transition", json!({"op": "set", "edits": [edit(v[1]), edit(a[1])], "type": "nonsense"}));
    assert!(e.contains("unknown transition 'nonsense'"), "{e}");
    assert_eq!(bytes(&k), before);
    // lengths and alignments: refused alike on sound and on pictures
    for (key, bad) in [
        ("dur", json!("banana")), ("dur", json!("0f")), ("dur", json!(0)), ("dur", json!(-1)), ("dur", json!("-5f")),
        ("align", json!("banana")), ("align", json!(7)), ("align", json!(-1)), ("align", json!("middle")),
    ] {
        let say = |c: Id| k.no("transition", json!({"op": "set", "edits": [edit(c)], "type": if c == a[1] { "audio_fade" } else { "cross_dissolve" }, key: bad}));
        let (p, s) = (say(v[1]), say(a[1]));
        assert_eq!(p.replace("cross_dissolve", "x"), s.replace("audio_fade", "x"), "{key} {bad}");
        assert_eq!(bytes(&k), before, "{key} {bad}");
    }
    // values: one that a crossfade does not have, and a shape that there is none of
    for (values, words) in [(json!({"softness": 5}), vec!["softness"]), (json!({"curve": "banana"}), vec!["curve"]), (json!({"duration": "soon"}), vec!["duration"]), (json!({"align": "later"}), vec!["align"])] {
        let e = k.no("transition", json!({"op": "set", "edits": [edit(a[1])], "values": values.clone()}));
        assert!(words.iter().all(|w| e.contains(w)), "{values}: {e}");
        assert_eq!(bytes(&k), before, "{values}");
    }
    // presets of pictures, the default of sound, and a batch that holds one of them
    k.ok("library", json!({"op": "save", "type": "transition:wipe", "name": "W"}));
    let key = pn_engine::library::shelf().own.iter().find(|o| o.kind == "transition").map(|o| o.key()).unwrap();
    let e = k.no("transition", json!({"op": "preset_apply", "preset": key, "edits": [edit(a[1])]}));
    assert!(e.contains("audio_fade"), "{e}");
    assert!(k.no("transition", json!({"op": "default", "sound": true, "type": "wipe"})).contains("sound"));
    let e = k.no("batch", json!({"ops": [{"tool": "transition", "args": {"op": "set", "edits": [edit(v[1])], "dur": "10f"}}, {"tool": "transition", "args": {"op": "set", "edits": [edit(a[1])], "type": "wipe"}}]}));
    assert!(e.contains("audio_fade"), "{e}");
    assert_eq!(bytes(&k), before, "a batch does all of it or nothing");
}
#[test]
fn handles_are_checked_and_respected() {
    let _alone = shared();
    let k = kit("trans-handles");
    let v = clips(&k, false);
    let e = edit(v[2]);
    let o = k.ok("transition", json!({"op": "check", "edits": [e]}));
    let o = &o["edits"][0];
    assert_eq!((&o["outgoing_after_cut"], &o["incoming_before_cut"]), (&json!(4), &json!(6)), "{o}");
    assert_eq!(o["longest"], json!({"start": 4, "center": 8, "end": 6, "anywhere": 10}));
    let put = |how: &str, dur: &str| undone(&k, "transition", json!({"op": "set", "edits": [e], "dur": dur, "handles": how}));
    let o = put("freeze", "20f");
    // an agent is told the same as a person: how many frames are missing, what stands in for them, and what mends it
    let x = &o["transitions"][0]["missing_frames"];
    assert_eq!((&o["short"], &x["before_cut"], &x["after_cut"]), (&json!(1), &json!(4), &json!(6)), "{o}");
    assert!(x["shown_instead"].as_str().unwrap().contains("held") && o["hint"].as_str().unwrap().contains("handles=fit"), "{o}");
    assert!(o["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("held")), "{o}");
    assert_eq!(frames(&head(&k, v[2]).unwrap()), 20);
    let o = put("bounce", "20f");
    assert!(o["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("backwards")), "{o}");
    let g = k.ok("param_get", json!({"target": format!("transition:{}.head", v[2])}));
    assert_eq!(g["values"]["missing"], "bounce", "{g}");
    let m = k.ok("transition", json!({"op": "find", "track": "V1"}));
    assert_eq!(m["transitions"][0]["missing_frames"], json!({"before_cut": 4, "after_cut": 6, "shown_instead": "the frames beside it are shown again backwards"}), "{m}");
    let o = put("shorten", "20f");
    assert_eq!((o["transitions"][0]["frames"].as_i64(), o["warnings"].as_array().unwrap().len()), (Some(8), 1), "{o}");
    let o = put("fit", "20f");
    let t = head(&k, v[2]).unwrap();
    assert_eq!((frames(&t), (t.align * 10.0).round()), (10, 6.0), "{o}");
    k.ok("transition", json!({"op": "remove", "edits": [e]}));
    // ten frames would begin before the media does
    let o = k.ok("transition", json!({"op": "set", "edits": [e], "dur": "20f", "handles": "skip"}));
    assert_eq!((o["count"].as_i64(), o["skipped"].as_array().unwrap().len()), (Some(0), 1), "{o}");
    assert!(head(&k, v[2]).is_none());
    let end = |k: &Kit| k.p().active().unwrap().duration();
    let was = end(&k);
    let o = put("trim", "20f");
    assert_eq!(frames(&head(&k, v[2]).unwrap()), 20, "{o}");
    assert_eq!(FrameRate::new(25, 1).to_frame_round(was - end(&k)), 10, "6 and 4 frames went into handles: {o}");
    let again = k.ok("transition", json!({"op": "check", "edits": [e]}));
    assert!(again["edits"][0]["longest"]["center"].as_i64().unwrap() >= 20);
}
#[test]
fn many_are_replaced_copied_and_removed() {
    let _alone = shared();
    let k = kit("trans-many");
    let v = clips(&k, false);
    k.ok("transition", json!({"op": "add", "track": "V1", "type": "wipe", "dur": "6f", "align": "start", "values": {"softness": 40, "ease": "ease_in"}}));
    k.ok("param_set", json!({"target": format!("transition:{}.head", v[3]), "values": {"enabled": false}}));
    let o = undone(&k, "transition", json!({"op": "replace", "type": "iris", "with_type": "wipe", "track": "V1", "values": {"shape": "star"}}));
    assert_eq!(o["count"], 3, "{o}");
    let s = schemas::transition("iris").unwrap();
    for c in &v[1..] {
        let t = head(&k, *c).unwrap();
        // length, place, easing and what both have stay
        let f = |id: &str| t.params.value(s, id, Time::ZERO)[0];
        assert_eq!((t.kind.as_str(), frames(&t), t.align, f("softness"), f("ease"), f("shape")), ("iris", 6, 0.0, 40.0, 4.0, 4.0));
    }
    assert!(head(&k, v[3]).unwrap().off, "what is off stays off");
    k.ok("transition", json!({"op": "set", "edits": [edit(v[1])], "type": "dip_to_color", "dur": "7f", "align": 0.25, "values": {"color": "#ffffff", "hold": 2}}));
    let o = undone(&k, "transition", json!({"op": "copy", "from": format!("transition:{}.head", v[1]), "clips": [format!("clip:{}", v[2]), format!("clip:{}", v[3])]}));
    assert_eq!(o["count"], 2, "{o}");
    assert_eq!(head(&k, v[2]), head(&k, v[1]));
    let a = clips(&k, true);
    assert!(k.no("transition", json!({"op": "copy", "from": format!("transition:{}.head", v[1]), "edits": [edit(a[1])]})).contains("sound"));
    assert!(k.no("transition", json!({"op": "replace", "type": "push"})).contains("where"));
    let o = undone(&k, "transition", json!({"op": "remove", "clips": ["track:V1"], "edge": "both"}));
    assert_eq!(o["removed"], 3);
    assert_eq!(k.ok("transition", json!({"op": "find"}))["count"], 0);
}
#[test]
fn default_and_presets_are_kept_for_all_projects() {
    let _alone = DEFAULT.write().unwrap_or_else(|e| e.into_inner());
    if std::env::var_os("POUNCE_HOME").is_none() {
        return;
    }
    let k = kit("trans-default");
    let v = clips(&k, false);
    let d = k.ok("transition", json!({"op": "default", "reset": true}));
    assert_eq!((d["type"].as_str(), d["dur"].as_f64(), d["as_delivered"].as_bool()), (Some("cross_dissolve"), Some(1.0), Some(true)), "{d}");
    k.ok("transition", json!({"op": "default", "type": "dip_to_color", "dur": "12f", "align": "start", "values": {"color": [1, 1, 1, 1], "ease": "s_curve"}}));
    // the preference is read by interfaces only: the same call makes the same film for everybody
    let other = kit("trans-default-2");
    let w = clips(&other, false);
    let o = other.ok("transition", json!({"op": "set", "edits": [edit(w[1])]}));
    let got = |o: &Value| (o["transitions"][0]["type"].as_str().unwrap().to_string(), o["transitions"][0]["frames"].as_i64(), o["transitions"][0]["align"].as_f64());
    assert_eq!(got(&o), ("cross_dissolve".into(), Some(25), Some(0.5)), "{o}");
    assert!(head(&other, w[1]).unwrap().params.is_empty());
    assert_eq!(o["assumed"], json!({"type": "cross_dissolve (audio_fade on sound tracks)", "dur": "1 s", "align": "center"}), "{o}");
    for (op, extra) in [("add", json!({"track": "V1"})), ("toggle", json!({"edits": [edit(w[3])], "to": "dissolve"}))] {
        let mut a = json!({"op": op});
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let o = other.ok("transition", a);
        assert_eq!(o["transitions"][0]["type"], "cross_dissolve", "{op}: {o}");
    }
    let o = other.ok("schema_get", json!({"kind": "transitions"}));
    assert_eq!(o["default"], json!({"type": "cross_dissolve", "sound": "audio_fade", "dur": "1 s", "align": "center"}));
    let d = other.ok("schema_get", json!({"kind": "tool", "id": "transition"})).to_string();
    assert!(d.contains("ALWAYS a cross dissolve") && d.contains("Without it: cross_dissolve, always"), "{d}");
    // what is said is not assumed
    let o = k.ok("transition", json!({"op": "set", "edits": [edit(v[1])], "type": "push", "dur": "5f", "align": "end"}));
    assert_eq!((got(&o), o["assumed"].is_null()), (("push".into(), Some(5), Some(1.0)), true), "{o}");
    let was = k.ok("transition", json!({"op": "default", "type": "wipe"}));
    assert_eq!(was["was"]["type"], "dip_to_color", "what it was can be put back: {was}");
    assert!(k.no("transition", json!({"op": "default", "type": "audio_fade"})).contains("pictures"));
    k.ok("transition", json!({"op": "default", "reset": true}));
    // a preset has everything: kind, length, place, easing, parameters
    k.ok("transition", json!({"op": "set", "edits": [edit(v[1])], "type": "wipe", "dur": "9f", "align": "end", "values": {"angle": 45, "ease": "custom", "ease_from": [0.7, 0.1], "ease_to": [0.2, 0.9]}}));
    let o = k.ok("transition", json!({"op": "preset_save", "from": format!("transition:{}.head", v[1]), "name": format!("Slow wipe {}", std::process::id())}));
    let key = o["key"].as_str().unwrap().to_string();
    // on disk, as it is: what another start of Pounce reads
    let disk: pn_engine::library::Shelf = serde_json::from_slice(&std::fs::read(pn_engine::library::file()).unwrap()).unwrap();
    let kept = disk.own.iter().find(|o| o.key() == key).expect("kept on disk");
    assert_eq!((kept.kind.as_str(), kept.base.as_str(), &kept.values["align"], &kept.values["duration"]), ("transition", "wipe", &json!(1.0), &json!(0.36)), "{:?}", kept.values);
    let held = |id: &str| kept.values[id].as_array().map(|a| a.iter().take(2).map(|x| (x.as_f64().unwrap() * 100.0).round() as i64).collect::<Vec<_>>());
    assert_eq!((kept.values["angle"].as_f64(), held("ease_from"), held("ease_to")), (Some(45.0), Some(vec![70, 10]), Some(vec![20, 90])), "{:?}", kept.values);
    let o = undone(&k, "transition", json!({"op": "preset_apply", "preset": key, "edits": [edit(v[2])], "handles": "freeze"}));
    assert_eq!(o["count"], 1);
    let (a, b) = (head(&k, v[1]).unwrap(), head(&k, v[2]).unwrap());
    assert_eq!((a.kind, a.dur, a.align), (b.kind, b.dur, b.align));
    let s = schemas::transition("wipe").unwrap();
    for d in s.defs {
        assert_eq!(a.params.value(s, d.id, Time::ZERO), b.params.value(s, d.id, Time::ZERO), "{}", d.id);
    }
    // a name that is taken is not written over, and what is replaced can be put back
    let name = format!("Slow wipe {}", std::process::id());
    let again = json!({"op": "preset_save", "from": format!("transition:{}.head", v[1]), "name": name});
    assert!(k.no("transition", again.clone()).contains("overwrite"));
    let mut a = again;
    a["overwrite"] = json!(true);
    let o = k.ok("transition", a);
    assert_eq!(o["replaced"], json!([key]), "{o}");
    let removed = k.ok("library", json!({"op": "list", "kind": "transition"}));
    assert!(removed["removed"].as_array().unwrap().iter().any(|x| x["key"] == json!(key)), "{removed}");
    k.ok("library", json!({"op": "remove", "keys": [o["key"]]}));
}
/// A transition with everything it can have goes through the file of the project, and its pictures stay to the bit.
#[test]
fn files_keep_everything() {
    let _alone = shared();
    let Some(k) = film("trans-file") else { return };
    let c = k.p().active().unwrap().video[0].clips[1].id;
    k.ok("transition", json!({"op": "set", "edits": [edit(c)], "type": "gradient_wipe", "dur": "12f", "align": 0.4, "handles": "bounce", "values": {"pattern": "ink", "softness": 35, "border": 8, "border_color": "#ff8800", "ease": "custom", "ease_from": [0.8, 0.0], "ease_to": [0.4, 1.0]}}));
    let t = head(&k, c).unwrap();
    let pics = k.pictures(&[46, 49, 52]);
    let path = k.dir.join("Other.pounce");
    k.ok("project", json!({"op": "save_as", "path": path}));
    let o = empty("trans-file-2");
    o.ok("project", json!({"op": "open", "path": path}));
    assert_eq!(head(&o, c).unwrap(), t);
    assert!(o.pictures(&[46, 49, 52]) == pics);
    // and through an archive, cut to what is used
    let d = k.dir.join("Archive");
    k.ok("project_package", json!({"op": "archive", "path": d, "handles": "4f"}));
    let file = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "pounce")).unwrap();
    o.ok("project", json!({"op": "open", "path": file, "discard": true}));
    assert_eq!(head(&o, c).unwrap(), t);
    assert!(o.pictures(&[46, 49, 52]) == pics, "archived");
}
/// Twelve phases of every transition between real shots of different cameras, as a timeline of twelve frames shows them; the smooth cut on a jump
/// inside one shot. Rows of pictures go to target/scratch/transitions, one PPM for eight kinds.
/// An image wipe is driven by a media item: it is checked, counted as used, kept from the trash, and left out when it is removed all the same.
#[test]
fn image_wipes_use_media_of_the_project() {
    let _alone = shared();
    let k = kit("trans-matte");
    let v = clips(&k, false);
    let r = FrameRate::new(25, 1);
    let (mut p, video) = ((*k.p()).clone(), VideoStream { width: 64, height: 64, rate: r, frames: 30, duration: r.from_frame(30), ..Default::default() });
    let info = MediaInfo { video: vec![video], duration: r.from_frame(30), ..Default::default() };
    let pic = p.add_media(MediaItem { name: "matte".into(), path: "/no/matte.mov".into(), info, offline: true, ..Default::default() });
    let song = p.add_media(MediaItem { name: "song".into(), path: "/no/song.wav".into(), offline: true, ..Default::default() });
    k.app.engine.doc.reset(p);
    let put = |m: Value| json!({"op": "set", "edits": [edit(v[1])], "type": "matte_wipe", "dur": "12f", "values": {"media": m, "softness": 25}});
    // without one it says so, and wrong ones are refused
    let o = undone(&k, "transition", json!({"op": "set", "edits": [edit(v[1])], "type": "matte_wipe", "dur": "12f"}));
    assert!(o["warnings"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("no picture yet")), "{o}");
    assert!(k.no("transition", put(json!("media:99999"))).contains("not in this project"));
    assert!(k.no("transition", put(json!(format!("media:{song}")))).contains("no picture"));
    assert!(k.no("transition", put(json!("/Users/x/matte.png"))).contains("media:7"));
    let o = undone(&k, "transition", put(json!(format!("media:{pic}"))));
    assert_eq!(o["transitions"][0]["type"], "matte_wipe", "{o}");
    assert_eq!(pn_model::transition::picture(&head(&k, v[1]).unwrap()), Some(pic));
    // used
    let got = k.ok("media_get", json!({"ids": [format!("media:{pic}")], "fields": ["usage"]}));
    assert_eq!(got["items"][0]["used_by"].as_array().map(|a| a.len()), Some(1), "{got}");
    assert!(k.no("media_set", json!({"op": "remove", "ids": [format!("media:{pic}")]})).contains("transition"));
    // a preset is for all projects and holds none of this one's media
    let key = k.ok("transition", json!({"op": "preset_save", "from": format!("transition:{}.head", v[1]), "name": format!("Matte {}", std::process::id())}))["key"].clone();
    let list = k.ok("library", json!({"op": "list", "kind": "transition"}));
    let own = list["own"].as_array().unwrap().iter().find(|o| o["key"] == key).unwrap().clone();
    assert!(!own.to_string().contains("media:") && own.to_string().contains("softness"), "{own}");
    k.ok("library", json!({"op": "remove", "keys": [key]}));
    // taken away by force: the wipe stays, without its picture
    undone(&k, "media_set", json!({"op": "remove", "ids": [format!("media:{pic}")], "force": true}));
    let t = head(&k, v[1]).unwrap();
    assert_eq!((t.kind.as_str(), pn_model::transition::picture(&t), t.params.text("media")), ("matte_wipe", None, ""));
}
#[test]
#[ignore = "contact sheets of the travel film kit"]
fn sheet_of_real_footage() {
    let _alone = shared();
    let kit = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit");
    let file = |n: &str| kit.join(n).canonicalize().ok();
    let names = ["SONY ILCE-7RM5/C0011.MP4", "DJI Osmo Pocket 4/DJI_20260903064512_0001_D.MP4", "HD/CLIP0001.MP4", "NIKON Z f/DSC_2101.MOV", "DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4", "iPhone 17 Pro/IMG_4103.MOV"];
    let paths: Vec<_> = names.iter().filter_map(|n| file(n)).collect();
    if paths.len() < names.len() {
        return;
    }
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/transitions");
    std::fs::create_dir_all(&out).unwrap();
    let k = empty("trans-sheet");
    k.ok("project", json!({"op": "new", "name": "Sheet", "rate": "24", "size": [1920, 1080]}));
    let r = k.ok("media_import", json!({"paths": paths}));
    let id: Vec<String> = r["imported"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
    let of = |n: usize| {
        let p = k.p();
        let want = paths[n].to_string_lossy().into_owned();
        id.iter().find(|i| p.media[&pn_commands::id_of(&json!(i)).unwrap()].path == want).unwrap().clone()
    };
    let kinds: Vec<&str> = schemas::TRANSITIONS.iter().map(|s| s.id).filter(|k| *k != "audio_fade").collect();
    let (w, h, pad) = (320usize, 180usize, 4usize);
    let wanted = std::env::var("KINDS").unwrap_or_default();
    let kinds: Vec<&str> = kinds.into_iter().filter(|k| wanted.is_empty() || wanted.split(',').any(|w| w == *k)).collect();
    for (n, chunk) in kinds.chunks(8).enumerate() {
        let (sw, sh) = (12 * (w + pad) + pad, chunk.len() * (h + pad) + pad);
        let mut px = vec![24u8; sw * sh * 3];
        for (row, kind) in chunk.iter().enumerate() {
            let (a, b) = if *kind == "morph_cut" { (5, 5) } else { [(0, 1), (2, 3), (4, 2), (1, 5)][(row + n) % 4] };
            k.ok("timeline", json!({"op": "create", "name": kind, "rate": "24", "size": [1920, 1080]}));
            k.ok("place", json!({"source": {"media": of(a), "in": "1", "duration": "1"}, "mode": "append"}));
            k.ok("place", json!({"source": {"media": of(b), "in": if a == b { "2.6" } else { "2" }, "duration": "1"}, "mode": "append"}));
            let v = clips(&k, false);
            let values = if *kind == "matte_wipe" { json!({"media": of(3), "softness": 12}) } else { json!({}) };
            k.ok("transition", json!({"op": "set", "edits": [edit(v[1])], "type": kind, "dur": "12f", "values": values}));
            let p = k.p();
            let s = p.active().unwrap().clone();
            for f in 0..12i64 {
                let img = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(18 + f), &pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(w as u32 * 2, h as u32 * 2) })).unwrap();
                let (x0, y0) = (pad + f as usize * (w + pad), pad + row * (h + pad));
                for y in 0..h {
                    for x in 0..w {
                        for c in 0..3 {
                            let at = |i: usize, j: usize| img.px[(y * 2 + j) * img.w as usize + x * 2 + i][c].clamp(0.0, 1.0);
                            let v = (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25;
                            px[((y0 + y) * sw + x0 + x) * 3 + c] = (v * 255.0 + 0.5) as u8;
                        }
                    }
                }
            }
        }
        let file = out.join(format!("real_{n}.ppm"));
        let mut b = format!("P6\n{sw} {sh}\n255\n").into_bytes();
        b.extend(px);
        std::fs::write(&file, b).unwrap();
        println!("{} {}", file.display(), chunk.join(" "));
    }
}
/// With handles=skip a transition is put on exactly the edits that have the media for it, on every kind of layout, and the others are named with
/// the frames that are missing (trans-batch). Where nothing is said all of them get one, and the same ones are called short.
#[test]
fn edits_without_handles_are_left_out() {
    const R: FrameRate = FrameRate::new(25, 1);
    let f = |n: i64| R.from_frame(n);
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut below = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n) as i64
    };
    let (mut with, mut without) = (0, 0);
    for _ in 0..40 {
        let mut p = Project::default();
        let d = f(400);
        let info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 400, par: 1.0, ..Default::default() }], ..Default::default() };
        let m = p.add_media(MediaItem { name: "m".into(), path: "/nowhere/m.mov".into(), info, offline: true, ..Default::default() });
        let (mut clips, mut at) = (vec![], 0);
        for _ in 0..12 {
            // a gap now and then; media to the edge, nearly to it, or far from it
            at += if below(4) == 0 { 10 } else { 0 };
            let len = 60 + below(40);
            let src = match below(4) {
                0 => 0,
                1 => 400 - len,
                2 => below(12),
                _ => 20 + below(400 - len as u64 - 40),
            };
            clips.push(std::sync::Arc::new(Clip { id: p.new_id(), media: m, name: "c".into(), start: f(at), dur: f(len), src_in: f(src), ..Default::default() }));
            at += len;
        }
        let half = 1 + below(10);
        let t = Track { id: p.new_id(), clips: clips.clone(), ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: R, width: 1920, height: 1080, video: vec![std::sync::Arc::new(t)], ..Default::default() });
        // the edits, and whether both sides have the frames
        let edits: Vec<(Id, bool)> = clips
            .windows(2)
            .filter(|w| w[0].end() == w[1].start)
            .map(|w| {
                let (left, right) = (400 - R.to_frame_round(w[0].src_in + w[0].dur), R.to_frame_round(w[1].src_in));
                (w[1].id, left >= half && right >= half)
            })
            .collect();
        let app = pn_commands::App::new(pn_engine::Engine::new());
        app.engine.doc.reset(p);
        let call = |a: Value| app.call(&pn_commands::Ctx::none(), "transition", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
        let there = || app.project().active().unwrap().video[0].clips.iter().filter(|c| c.head.is_some()).map(|c| c.id).collect::<Vec<_>>();
        let ok: Vec<Id> = edits.iter().filter(|e| e.1).map(|e| e.0).collect();
        let a = json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": format!("{}f", 2 * half), "align": "center", "handles": "skip"});
        let o = call(a.clone());
        assert_eq!(there(), ok, "{edits:?} half {half}: {o}");
        assert_eq!((o["count"].as_u64(), o["skipped"].as_array().map_or(0, Vec::len)), (Some(ok.len() as u64), edits.len() - ok.len()), "{o}");
        // the same on the cuts between chosen clips
        app.engine.doc.undo();
        if ok.is_empty() {
            assert!(there().is_empty());
        }
        let mut b = a.clone();
        b["op"] = json!("add");
        b.as_object_mut().unwrap().remove("track");
        b["clips"] = json!(clips.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>());
        let o = call(b);
        assert_eq!((there(), o["count"].as_u64()), (ok.clone(), Some(ok.len() as u64)), "{o}");
        app.engine.doc.undo();
        // without a word about them every edit has one, and as many are called short
        let mut b = a;
        b.as_object_mut().unwrap().remove("handles");
        let o = call(b);
        assert_eq!((there().len(), o["count"].as_u64(), o["short"].as_u64().unwrap_or(0)), (edits.len(), Some(edits.len() as u64), (edits.len() - ok.len()) as u64), "{o}");
        // and all of them are removed by one call
        let every: Vec<String> = edits.iter().map(|e| format!("clip:{}.head", e.0)).collect();
        call(json!({"op": "remove", "edits": every}));
        assert!(there().is_empty());
        (with, without) = (with + ok.len(), without + edits.len() - ok.len());
    }
    assert!(with > 60 && without > 60, "{with} with, {without} without");
}
