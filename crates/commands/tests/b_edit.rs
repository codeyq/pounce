//! Items of the cutting room by command: what stays where it is (edit-position-lock).
mod common;
use common::{Kit, empty};
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// A timeline of generators with numbers (25 fps): V1 0-50 50-100 150-200, V2 0-30.
fn cut(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    put(&k, "V1", 0, 50);
    put(&k, "V1", 50, 50);
    put(&k, "V1", 150, 50);
    put(&k, "V2", 0, 30);
    k
}
fn put(k: &Kit, track: &str, at: i64, n: i64) -> Id {
    let o = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": format!("{n}f")}, "mode": "overwrite", "at": format!("{at}f"), "track": track}));
    o["video"][0].as_str().and_then(|x| x.trim_start_matches("clip:").parse().ok()).or(o["video"][0].as_u64()).unwrap_or_else(|| panic!("{o}"))
}
fn seq(k: &Kit) -> SequenceRef {
    k.p().active().unwrap().clone()
}
fn on(k: &Kit, track: usize) -> Vec<ClipRef> {
    seq(k).video[track].clips.clone()
}
fn addr(c: &Clip) -> String {
    format!("clip:{}", c.id)
}
fn refused(k: &Kit, tool: &str, a: Value) -> String {
    let (was, rev) = (k.p(), k.app.engine.doc.revision());
    let e = k.no(tool, a.clone());
    assert!(std::sync::Arc::ptr_eq(&was, &k.p()) || *was == *k.p(), "{tool} {a} changed something");
    assert_eq!(rev, k.app.engine.doc.revision(), "{tool} {a}");
    e
}
#[test]
fn places_that_are_locked() {
    let k = cut("places");
    let v1: Vec<String> = on(&k, 0).iter().map(|c| addr(c)).collect();
    let v2 = addr(&on(&k, 1)[0]);
    let tries = || {
        vec![
            ("edit", json!({"op": "move", "clips": [v1[2]], "dt": "5f"})),
            ("edit", json!({"op": "nudge", "clips": [v1[2]], "dt": "1f"})),
            ("edit", json!({"op": "delete", "clips": [v1[0]]})),
            ("edit", json!({"op": "ripple_delete", "clips": [v1[0]]})),
            ("edit", json!({"op": "split", "at": "25f", "tracks": ["V1"]})),
            ("edit", json!({"op": "lift", "from": "10f", "to": "20f", "tracks": ["V1"]})),
            ("edit", json!({"op": "extract", "from": "10f", "to": "20f", "tracks": ["V1"]})),
            ("edit", json!({"op": "swap", "clips": [v1[0], v1[1]]})),
            ("edit", json!({"op": "close_gap", "track": "V1", "at": "120f"})),
            ("edit", json!({"op": "freeze", "clips": [v1[0]], "at": "10f", "dur": "5f"})),
            ("trim", json!({"op": "resize", "clip": v1[0], "edge": "tail", "delta": "-5f"})),
            ("trim", json!({"op": "ripple", "clip": v1[0], "edge": "tail", "delta": "-5f"})),
            ("trim", json!({"op": "roll", "clip": v1[0], "edge": "tail", "delta": "-5f"})),
            ("trim", json!({"op": "slide", "clip": v1[1], "delta": "-5f"})),
            ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "10f"}, "mode": "insert", "at": "10f", "track": "V1"})),
            ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "10f"}, "mode": "overwrite", "at": "110f", "track": "V1"})),
            ("compound", json!({"op": "create", "clips": [v1[0], v1[1]], "name": "c"})),
            ("track", json!({"op": "remove", "track": "V1"})),
            ("speed", json!({"op": "set", "clip": v1[0], "speed": 2.0})),
        ]
    };
    // of one track, by `track`; of the timeline, as a parameter of it
    for all in [false, true] {
        match all {
            false => k.ok("track", json!({"op": "set", "track": "V1", "values": {"position_lock": true}})),
            true => k.ok("param_set", json!({"target": format!("timeline:{}", seq(&k).id), "values": {"position_lock": true}})),
        };
        let call = if all { "param_set" } else { "track(op=set, track=V1, values={\"position_lock\":false})" };
        for (tool, a) in tries() {
            // (a generator has no speed)
            if tool == "speed" {
                refused(&k, tool, a);
                continue;
            }
            let e = refused(&k, tool, a.clone());
            assert!(e.contains("locked in place") && e.contains(call), "{tool} {a}: {e}");
            assert_eq!(pn_commands::errors::kind(&e).id, "locked", "{e}");
        }
        // another track goes on unless all of them stay
        let a = json!({"op": "move", "clips": [v2], "dt": "40f"});
        if all {
            refused(&k, "edit", a);
            // (frames of another length: a clip of 30 of them would become longer or shorter)
            refused(&k, "timeline", json!({"op": "settings", "values": {"rate": "24"}}));
        } else {
            k.ok("edit", a.clone());
            k.ok("history", json!({"op": "undo"}));
        }
        // what is no place
        k.ok("param_set", json!({"target": v1[0], "values": {"opacity": 40, "fade_in": "5f"}}));
        k.ok("transition", json!({"op": "set", "clips": [v1[1]], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
        k.ok("fx", json!({"op": "add", "target": v1[0], "type": "gaussian_blur"}));
        k.ok("grade_node", json!({"op": "add", "clip": v1[0]}));
        k.ok("edit", json!({"op": "disable", "clips": [v1[0]]}));
        k.ok("edit", json!({"op": "rename", "clips": [v1[0]], "name": "x"}));
        k.ok("edit", json!({"op": "enable", "clips": [v1[0]]}));
        k.ok("track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
        k.ok("track", json!({"op": "set", "track": "V1", "values": {"muted": false}}));
        // it is told, and a ripple elsewhere says that the track stayed
        let t = k.ok("timeline_get", json!({}));
        match all {
            true => assert_eq!(t["position_lock"], true),
            false => assert_eq!(t["tracks"].as_array().unwrap().iter().find(|x| x["track"] == "V1").unwrap()["position_lock"], true, "{t}"),
        }
        if !all {
            let o = k.ok("trim", json!({"op": "ripple", "clip": v2, "edge": "tail", "delta": "-5f"}));
            assert!(o["ripple"]["stayed"].to_string().contains("V1"), "{o}");
            k.ok("history", json!({"op": "undo"}));
            k.ok("track", json!({"op": "set", "track": "V1", "values": {"position_lock": false}}));
        } else {
            k.ok("param_set", json!({"target": format!("timeline:{}", seq(&k).id), "values": {"position_lock": false}}));
        }
    }
    k.ok("edit", json!({"op": "move", "clips": [v1[2]], "dt": "5f"}));
    // (the other way to the same flag)
    k.ok("param_set", json!({"target": "track:V2", "values": {"position_lock": true}}));
    assert!(seq(&k).video[1].position_lock);
    assert_eq!(k.ok("param_get", json!({"target": "track:V2", "params": ["position_lock"]}))["params"][0]["value"], true);
}
/// edit-cleanup-tracks: frames of a cut with titles, a half transparent picture, an adjustment, a dissolve and a hidden track, before and after every kind
/// of order; the same bytes.
#[test]
fn tracks_in_order_show_the_same_frames() {
    let k = empty("tidy");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 6, "audio_tracks": 2}));
    let solid = |track: &str, at: i64, n: i64, color: &str| {
        let id = put(&k, track, at, n);
        k.ok("param_set", json!({"target": format!("generator:{id}"), "values": {"color": color}}));
        id
    };
    let place = |src: Value, track: &str, at: i64| -> Id {
        let o = k.ok("place", json!({"source": src, "mode": "overwrite", "at": format!("{at}f"), "track": track}));
        o["video"][0].as_str().and_then(|x| x.trim_start_matches("clip:").parse().ok()).unwrap_or_else(|| panic!("{o}"))
    };
    solid("V1", 0, 40, "#802020");
    solid("V1", 40, 40, "#208020");
    let x = solid("V2", 20, 40, "#202080");
    k.ok("param_set", json!({"target": format!("clip:{x}"), "values": {"opacity": 50}}));
    place(json!({"kind": "adjustment", "duration": "30f"}), "V3", 30);
    let y = addr(&seq(&k).video[2].clips[0]);
    k.ok("fx", json!({"op": "add", "target": y, "type": "invert"}));
    place(json!({"kind": "title", "text": "AB", "duration": "25f"}), "V4", 10);
    solid("V4", 70, 20, "#a0a000");
    let a = solid("V5", 90, 20, "#00a0a0");
    let b = solid("V5", 110, 20, "#a000a0");
    k.ok("transition", json!({"op": "set", "clips": [format!("clip:{b}")], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    solid("V6", 0, 130, "#ffffff");
    k.ok("track", json!({"op": "set", "track": "V6", "values": {"muted": true}}));
    let at: Vec<i64> = (0..130).step_by(3).chain([39, 40, 109, 110]).collect();
    let before = k.pictures(&at);
    assert!(before.windows(2).filter(|w| w[0] != w[1]).count() > 10, "the cut has something to show");
    let was = seq(&k);
    let mut tried = 0;
    for how in [json!({"arrange": "lowest"}), json!({"arrange": "compact"}), json!({"arrange": "by_type"}), json!({})] {
        let mut args = json!({"op": "cleanup"});
        args.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
        let o = k.ok("timeline", args);
        let now = seq(&k);
        for (i, (x, y)) in before.iter().zip(k.pictures(&at)).enumerate() {
            assert!(*x == y, "{how}: frame {} is another one", at[i]);
        }
        let moved = o["moved"].as_array().unwrap().len();
        assert!(how.get("arrange").is_none() == (moved == 0), "{how}: {o}");
        // a hidden picture stays where it is, the dissolve goes as one
        let on = |c: Id| now.find(c).unwrap().0.id;
        assert_eq!(on(a), on(b), "{how}");
        assert!(now.video.iter().any(|t| t.muted && t.clips.len() == 1), "{how}");
        tried += (moved > 0) as usize;
        // an empty track of sound goes as well, one stays
        assert!(o["removed"].as_array().unwrap().iter().any(|l| l == "A2") && now.audio.len() == 1, "{how}: {o}");
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(*seq(&k), *was, "{how}: one step takes it back");
    }
    assert_eq!(tried, 3);
    // only some clips, and none of the empty tracks
    let top = format!("clip:{}", seq(&k).video[3].clips[1].id);
    let o = k.ok("timeline", json!({"op": "cleanup", "arrange": "lowest", "clips": [top], "remove_empty": false}));
    assert_eq!((o["moved"].clone(), o["removed"].as_array().unwrap().len()), (json!([top]), 0), "{o}");
    assert!(refused(&k, "timeline", json!({"op": "cleanup", "clips": [top]})).contains("arrange is required"));
}
/// edit-compare: a copy that went on is compared, differences are taken over one by one and all together; a snapshot is compared too.
#[test]
fn changes_are_taken_over() {
    let k = cut("merge");
    k.ok("snapshot", json!({"op": "add", "name": "first"}));
    let a = format!("timeline:{}", seq(&k).id);
    let b = k.ok("timeline", json!({"op": "duplicate", "name": "v2"}))["timeline"].as_str().unwrap().to_string();
    k.ok("timeline", json!({"op": "activate", "timeline": b}));
    let v: Vec<String> = on(&k, 0).iter().map(|c| addr(c)).collect();
    k.ok("trim", json!({"op": "resize", "clip": v[0], "edge": "tail", "delta": "-10f"}));
    k.ok("param_set", json!({"target": v[1], "values": {"opacity": 40}}));
    k.ok("edit", json!({"op": "delete", "clips": [v[2]]}));
    put(&k, "V2", 200, 25);
    k.ok("marker", json!({"op": "add", "at": "30f", "name": "here"}));
    k.ok("timeline", json!({"op": "activate", "timeline": a}));
    let was = seq(&k);
    let o = k.ok("timeline_compare", json!({"a": a, "b": b}));
    let keys: Vec<String> = o["rows"].as_array().unwrap().iter().chain(o["others"].as_array().unwrap()).map(|r| r["key"].as_str().unwrap().to_string()).collect();
    assert_eq!((keys.len(), o["others"].as_array().unwrap().len()), (5, 1), "{o}");
    let key = |w: &str| o["rows"].as_array().unwrap().iter().find(|r| r["change"].as_array().unwrap().iter().any(|x| x == w)).unwrap()["key"].as_str().unwrap().to_string();
    // one of them
    let r = k.ok("timeline", json!({"op": "merge", "from": b, "changes": [key("trimmed")]}));
    assert_eq!(r["taken_over"], json!([key("trimmed")]));
    assert_eq!((on(&k, 0)[0].dur, on(&k, 0)[1].clone(), on(&k, 0).len()), (seq(&k).rate.from_frame(40), was.video[0].clips[1].clone(), 3));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*seq(&k), *was);
    // what is not there is said, and nothing happens
    let e = refused(&k, "timeline", json!({"op": "merge", "from": b, "changes": ["clip:99999"]}));
    assert!(e.contains("there is no change 'clip:99999'"), "{e}");
    let e = refused(&k, "timeline", json!({"op": "merge"}));
    assert!(e.contains("from is required"), "{e}");
    // all of them
    k.ok("timeline", json!({"op": "merge", "from": b}));
    let left = k.ok("timeline_compare", json!({"a": a, "b": b}));
    assert_eq!((left["rows"].as_array().unwrap().len(), left["others"].as_array().unwrap().len()), (0, 0), "{left}");
    assert_eq!(seq(&k).markers.len(), 1);
    // and back, from the snapshot: the clips have the ids that they had
    let state = format!("{a}@snapshot:first");
    let o = k.ok("timeline_compare", json!({"a": a, "b": state}));
    assert_eq!(o["rows"].as_array().unwrap().len(), 4, "{o}");
    k.ok("timeline", json!({"op": "merge", "from": state}));
    let ids = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).map(|c| (c.start, c.dur, c.id)).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids(&seq(&k)), ids(&was));
    assert!(refused(&k, "timeline", json!({"op": "merge", "from": a})).contains("as it is now"));
    // a backup on disk
    let file = k.dir.join("old.pounce");
    k.ok("project", json!({"op": "save_copy", "path": file}));
    k.ok("edit", json!({"op": "delete", "clips": [addr(&on(&k, 0)[0])]}));
    let state = format!("{a}@{}", file.display());
    k.ok("timeline", json!({"op": "merge", "from": state}));
    assert_eq!(ids(&seq(&k)), ids(&was));
}
/// edit-roles: clips have roles, by name or by their track; selectors find them, a render with roles holds them alone, stems are by them.
#[test]
fn roles_are_found_rendered_and_written() {
    let k = cut("roles");
    let v: Vec<String> = on(&k, 0).iter().map(|c| addr(c)).collect();
    let top = addr(&on(&k, 1)[0]);
    let color = |c: &str, x: &str| k.ok("param_set", json!({"target": format!("generator:{}", c.trim_start_matches("clip:")), "values": {"color": x}}));
    color(&v[0], "#ff0000");
    color(&v[1], "#00ff00");
    color(&top, "#0000ff");
    k.ok("edit", json!({"op": "set", "clips": [v[0]], "role": "Dialogue"}));
    k.ok("edit", json!({"op": "set", "clips": [top], "role": "b-roll"}));
    k.ok("edit", json!({"op": "set", "clips": [v[1]], "role": "Interview two"}));
    assert_eq!([&on(&k, 0)[0], &on(&k, 0)[1], &on(&k, 1)[0]].map(|c| c.role.clone()), ["dialogue", "Interview two", "broll"].map(String::from));
    let find = |s: &str| k.ok("select", json!({"clips": [s]}))["clips"].as_array().unwrap().iter().map(|c| c.as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join(" ");
    for (s, want) in [("role:dialogue", &v[0]), ("role:b-roll", &top), ("role:\"interview two\"", &v[1])] {
        assert!(find(s).contains(want.as_str()), "{s}: {}", find(s));
    }
    // the same by param_set, and taken away
    k.ok("param_set", json!({"target": v[2], "values": {"role": "Effects"}}));
    assert_eq!(on(&k, 0)[2].role, "sfx");
    k.ok("edit", json!({"op": "set", "clips": [v[2]], "role": "none"}));
    assert_eq!(on(&k, 0)[2].role, "");
    assert!(refused(&k, "edit", json!({"op": "set", "clips": [v[2]], "role": "a, b"})).contains("comma"));
    // a title is one of the titles without being told
    let t = k.ok("place", json!({"source": {"kind": "title", "text": "X", "duration": "20f"}, "mode": "overwrite", "at": "160f", "track": "V2"}));
    assert!(find("role:titles").contains(t["video"][0].as_str().unwrap()), "{}", find("role:titles"));
    // alone: at frame 10 the blue one lies over the red one; at 60 the green one alone
    let s = seq(&k);
    let p = k.p();
    let shown = |roles: &[&str], f: i64| -> [f32; 3] {
        let one = std::sync::Arc::new(pn_model::roles::only(&p, &s, &roles.iter().map(|r| r.to_string()).collect::<Vec<_>>()));
        pn_gpu::autorelease(|| {
            let i = k.app.engine.render_frame(&one, one.rate.from_frame(f), &pn_render::RenderOpts::new(64, 36)).unwrap();
            let c = i.px[(18 * 64 + 4) as usize];
            [c[0], c[1], c[2]]
        })
    };
    let lit = |c: [f32; 3]| c.map(|x| x > 0.2);
    assert_eq!(lit(shown(&["dialogue", "broll", "Interview two"], 10)), [false, false, true]);
    assert_eq!(lit(shown(&["dialogue"], 10)), [true, false, false], "what lies over it is not seen");
    assert_eq!(lit(shown(&["broll"], 60)), [false, false, false]);
    assert_eq!(lit(shown(&["interview two"], 60)), [false, true, false]);
    assert_eq!(lit(shown(&["other"], 10)), [false, false, false]);
    // a job with roles: what is no role there is said before it is rendered
    let e = refused(&k, "render", json!({"op": "validate", "path": k.dir.join("x.png"), "settings": {"kind": "image_sequence", "roles": "nobody"}}));
    assert!(e.contains("none of the clips of 'Cut' has the role 'nobody'"), "{e}");
    let e = refused(&k, "render", json!({"op": "add", "path": k.dir.join("x.png"), "settings": {"kind": "image_sequence", "roles": "nobody"}}));
    assert!(e.contains("none of the clips of 'Cut' has the role 'nobody'"), "{e}");
    k.ok("render", json!({"op": "validate", "path": k.dir.join("x.png"), "settings": {"kind": "image_sequence", "roles": "dialogue, broll"}}));
    // and in a file
    let file = k.dir.join("r.png");
    let o = k.ok("render", json!({"op": "add", "path": file, "from": "10f", "to": "11f", "settings": {"kind": "image_sequence", "roles": "dialogue"}}));
    let job = o["job"].clone();
    let done = (0..40).any(|_| k.ok("job", json!({"op": "wait", "job": job, "timeout": 5}))["state"] == "done");
    assert!(done, "{}", k.ok("job", json!({"op": "get", "job": job})));
    let made = std::fs::read_dir(&k.dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "png")).unwrap();
    let i = pn_media::load_image(&made).unwrap();
    let c = i.px[18 * 64 + 4];
    assert!(c[0] > 0.2 && c[2] < 0.1, "the red one and not the blue one over it: {c:?}");
}
/// A picture of the render queue of one frame.
fn still(k: &Kit, frame: i64, set: Value) -> pn_media::Image {
    let to = k.dir.join("f.png");
    let mut s = json!({"kind": "still", "image_format": "png8"});
    s.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
    let j = k.ok("render", json!({"op": "add", "path": to, "overwrite": true, "from": format!("{frame}f"), "to": format!("{}f", frame + 1), "settings": s}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r["state"], "done", "{r}");
    pn_media::load_image(&to).unwrap()
}
/// edit-annotations: shapes of every kind are on a marker, stay in the file, and are drawn into a render: the same parts of the frame at two sizes.
#[test]
fn what_is_drawn_on_a_marker_is_kept_and_burned_in() {
    let k = empty("annotate");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360]}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [640, 360], "video_tracks": 1, "audio_tracks": 1}));
    let c = put(&k, "V1", 0, 50);
    k.ok("param_set", json!({"target": format!("generator:{c}"), "values": {"color": "#000000"}}));
    let m = k.ok("marker", json!({"op": "add", "at": "10f", "name": "look"}))["id"].clone();
    let shapes = json!([
        {"kind": "arrow", "points": [[0.1, 0.2], [0.4, 0.2]], "color": "#ff0000", "width": 20},
        {"kind": "line", "points": [[0.6, 0.1], [0.6, 0.5]], "color": "#00ff00", "width": 20},
        {"kind": "ellipse", "points": [[0.1, 0.6], [0.3, 0.9]], "color": "#0000ff", "width": 20},
        {"kind": "rectangle", "points": [[0.4, 0.6], [0.6, 0.9]], "color": "#ffff00", "width": 20},
        {"kind": "stroke", "points": [[0.7, 0.7], [0.8, 0.8], [0.9, 0.7]], "color": "#ff00ff", "width": 30},
    ]);
    let o = k.ok("marker", json!({"op": "annotate", "id": m, "shapes": shapes}));
    assert_eq!(o["shapes"], 5, "{o}");
    // (points that are as they were, the second time added to)
    k.ok("marker", json!({"op": "annotate", "id": m, "shapes": [shapes[0]], "keep": true}));
    assert_eq!(seq(&k).markers[0].shapes.len(), 6);
    k.ok("history", json!({"op": "undo"}));
    let kept = seq(&k).markers[0].shapes.clone();
    let file = k.dir.join("a.pounce");
    k.ok("project", json!({"op": "save_as", "path": file}));
    let back: Project = pn_model::serialize::load_project(&file).unwrap();
    assert_eq!(back.active().unwrap().markers[0].shapes, kept);
    assert_eq!(kept.iter().map(|s| s.kind.id()).collect::<Vec<_>>(), ["arrow", "line", "ellipse", "rectangle", "stroke"]);
    // what is no drawing is refused with what it lacks
    for (bad, why) in [
        (json!([{"kind": "spiral", "points": [[0, 0], [1, 1]]}]), "spiral"),
        (json!([{"kind": "line", "points": [[0.1, 0.1]]}]), "points"),
        (json!((0..300).map(|_| json!({"kind": "line", "points": [[0.1, 0.1], [0.2, 0.2]]})).collect::<Vec<_>>()), "at most"),
    ] {
        let e = refused(&k, "marker", json!({"op": "annotate", "id": m, "shapes": bad}));
        assert!(e.contains(why), "{e}");
    }
    // in pictures of two sizes: the same places have the same colours
    let at = [([0.25, 0.2], [true, false, false]), ([0.6, 0.3], [false, true, false]), ([0.1, 0.75], [false, false, true]), ([0.2, 0.6], [false, false, true]), ([0.4, 0.75], [true, true, false]), ([0.5, 0.9], [true, true, false]), ([0.75, 0.75], [true, false, true])];
    let none = [[0.2, 0.75], [0.5, 0.75], [0.25, 0.1], [0.8, 0.5], [0.95, 0.05]];
    let mut found = vec![];
    for scale in [1u32, 2] {
        let i = still(&k, 10, json!({"burn_annotations": true, "width": 640 * scale, "height": 360 * scale}));
        assert_eq!((i.w, i.h), (640 * scale, 360 * scale));
        let px = |p: [f64; 2]| {
            let c = i.px[((p[1] * i.h as f64) as u32 * i.w + (p[0] * i.w as f64) as u32) as usize];
            [c[0] > 0.5, c[1] > 0.5, c[2] > 0.5]
        };
        for (p, want) in at {
            assert_eq!(px(p), want, "{p:?} at {} x {}", i.w, i.h);
        }
        none.iter().for_each(|p| assert_eq!(px(*p), [false; 3], "{p:?}"));
        // how much of the picture is drawn over
        found.push(i.px.iter().filter(|c| c[0] + c[1] + c[2] > 0.5).count() as f64 / i.px.len() as f64);
    }
    assert!((found[0] / found[1] - 1.0).abs() < 0.04, "as wide in parts of the frame: {found:?}");
    // neither on another frame nor without being asked for
    for (f, set) in [(11, json!({"burn_annotations": true})), (10, json!({}))] {
        assert!(still(&k, f, set).px.iter().all(|c| c[0] + c[1] + c[2] < 0.1), "{f}");
    }
    k.ok("marker", json!({"op": "annotate", "id": m, "shapes": []}));
    assert!(seq(&k).markers[0].shapes.is_empty());
}
/// fast-pace-check: the flagged set is what the limits say, of a timeline whose shots are known.
#[test]
fn the_pace_of_a_cut_is_checked() {
    let k = empty("pace");
    let rate = FrameRate::new(25, 1);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let info = MediaInfo { duration: rate.from_frame(5000), video: vec![VideoStream { codec: "h264".into(), rate, duration: rate.from_frame(5000), width: 640, height: 360, frames: 5000, par: 1.0, ..Default::default() }], ..Default::default() };
    let m = p.add_media(MediaItem { name: "one.mov".into(), path: "/nowhere/one.mov".into(), info: info.clone(), offline: true, ..Default::default() });
    let n = p.add_media(MediaItem { name: "two.mov".into(), path: "/nowhere/two.mov".into(), info, offline: true, ..Default::default() });
    // at, length, medium, in: long, plain, short, jump (the same recording a little later), another, and one that was seen before
    let list = [(0, 300, m, 0), (300, 50, n, 0), (350, 6, m, 400), (356, 60, n, 100), (416, 60, n, 175), (476, 50, m, 1000), (526, 50, n, 1000), (576, 40, m, 1010)];
    let clips: Vec<ClipRef> = list.iter().map(|(at, d, m, i)| std::sync::Arc::new(Clip { id: p.new_id(), media: *m, name: "c".into(), start: rate.from_frame(*at), dur: rate.from_frame(*d), src_in: rate.from_frame(*i), ..Default::default() })).collect();
    let ids: Vec<String> = clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    let t = std::sync::Arc::new(Track { id: p.new_id(), clips, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate, width: 640, height: 360, video: vec![t], ..Default::default() });
    k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
    let flagged = |a: Value| -> Vec<(String, String)> {
        let o = k.ok("qc", a);
        let mut v: Vec<(String, String)> = o["flagged"].as_array().unwrap().iter().map(|f| (f["what"].as_str().unwrap().to_string(), f["clips"][0].as_str().unwrap_or("").to_string())).collect();
        v.sort();
        v
    };
    let want = |l: &[(&str, usize)]| { let mut v: Vec<(String, String)> = l.iter().map(|(w, i)| (w.to_string(), ids[*i].clone())).collect(); v.sort(); v };
    assert_eq!(flagged(json!({"op": "pace", "long": "10s", "short": "8f"})), want(&[("long", 0), ("short", 2), ("jump_cut", 4), ("repeated", 5), ("repeated", 7)]));
    // other limits, another set
    assert_eq!(flagged(json!({"op": "pace", "long": "2.2s", "short": "45f"})), want(&[("long", 0), ("long", 3), ("long", 4), ("short", 2), ("short", 7), ("jump_cut", 4), ("repeated", 5), ("repeated", 7)]));
    // exactly the limit is neither
    assert!(!flagged(json!({"op": "pace", "long": "12s", "short": "6f"})).iter().any(|f| f.0 == "long" || f.0 == "short"));
    // a part of it
    assert_eq!(flagged(json!({"op": "pace", "from": "340f", "to": "380f"})), want(&[("short", 2)]));
    let o = k.ok("qc", json!({"op": "pace"}));
    assert_eq!((o["shots"].as_i64(), o["counts"]["repeated"].as_i64()), (Some(8), Some(2)), "{o}");
    assert!(refused(&k, "qc", json!({"op": "pace", "long": "10f", "short": "20f"})).contains("would be both"));
}
/// media-metadata-custom: fields with kinds, written to several items, survive a save, choose a smart bin, stand in a name and refuse what they are not.
#[test]
fn fields_of_ones_own_have_kinds() {
    let k = empty("fields");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    let m: Vec<String> = ["a", "b", "c"]
        .iter()
        .map(|n| {
            let f = k.dir.join(format!("{n}.png"));
            pn_media::save_image(&f, &pn_media::Image { w: 64, h: 36, px: vec![[0.1, 0.2, 0.3, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
        })
        .collect();
    for (n, kind, choices) in [("unit", "choice", json!(["Main", "Second"])), ("shoot_day", "date", json!([])), ("lens_mm", "number", json!([])), ("checked", "checkbox", json!([])), ("remark", "text", json!([]))] {
        let mut a = json!({"op": "define", "name": n, "kind": kind});
        if choices != json!([]) {
            a["choices"] = choices;
        }
        k.ok("media_table", a);
    }
    k.ok("media_set", json!({"op": "set", "ids": [m[0], m[1]], "values": {"custom": {"unit": "main", "shoot_day": "2026/9/3", "lens_mm": 85, "checked": true, "remark": " good "}}}));
    k.ok("media_set", json!({"op": "set", "ids": [m[2]], "values": {"custom": {"unit": "Second"}}}));
    let field = |p: &Project, i: usize, f: &str| p.media[&m[i].trim_start_matches("media:").parse::<Id>().unwrap()].fields.get(f).cloned().unwrap_or_default();
    let all = |p: &Project, i: usize| ["unit", "shoot_day", "lens_mm", "checked", "remark"].map(|f| field(p, i, f));
    let want = ["Main", "2026-09-03", "85", "yes", "good"].map(String::from);
    assert_eq!((all(&k.p(), 0), all(&k.p(), 1)), (want.clone(), want.clone()), "both in one step, each as its kind is");
    // what does not fit is refused, with what it is
    for (f, v, why) in [("unit", json!("Third"), "one of Main, Second"), ("shoot_day", json!("2026-02-30"), "is a date"), ("lens_mm", json!("wide"), "is a number"), ("checked", json!("perhaps"), "yes or no"), ("nothing", json!("x"), "no field 'nothing'")] {
        let e = refused(&k, "media_set", json!({"op": "set", "ids": [m[0]], "values": {"custom": {f: v}}}));
        assert!(e.contains(why), "{f}: {e}");
        if f != "nothing" {
            let e = refused(&k, "media_table", json!({"op": "set", "cells": [{"id": m[0], "column": format!("field:{f}"), "value": v}]}));
            assert!(e.contains(why), "{f}: {e}");
        }
    }
    // nor can a field become what its values are not
    assert!(refused(&k, "media_table", json!({"op": "define", "name": "remark", "kind": "number"})).contains("'good'"));
    assert!(refused(&k, "media_table", json!({"op": "define", "name": "two words", "kind": "text"})).contains("letters"));
    assert!(refused(&k, "media_table", json!({"op": "define", "name": "x", "kind": "choice"})).contains("needs choices"));
    // a smart bin by it
    k.ok("media_set", json!({"op": "bin_create", "name": "Main unit", "query": "field:unit=Main"}));
    let hits = k.ok("media_get", json!({"text": "unit:main"}))["items"].as_array().map(|l| l.len());
    let b = k.p().bins.iter().find(|b| b.name == "Main unit").map(|b| b.id).unwrap();
    let o = k.ok("media_get", json!({"bin": format!("bin:{b}")}));
    assert_eq!(o["items"].as_array().map(|l| l.len()), Some(2), "{o}, {hits:?}");
    // a name
    k.ok("place", json!({"source": {"media": m[0], "duration": "20f"}, "mode": "append"}));
    let c = addr(&on(&k, 0)[0]);
    let o = k.ok("variables", json!({"op": "expand", "template": "{unit}_{shoot_day}_{lens_mm}", "clips": [c]}));
    assert!(o.to_string().contains("Main_2026-09-03_85"), "{o}");
    // and the file
    let file = k.dir.join("a.pounce");
    k.ok("project", json!({"op": "save_as", "path": file}));
    let back: Project = pn_model::serialize::load_project(&file).unwrap();
    assert_eq!((all(&back, 0), back.media_fields.clone()), (want, k.p().media_fields.clone()));
    assert_eq!(back.media_fields.iter().map(|f| f.kind.id()).collect::<Vec<_>>(), ["choice", "date", "number", "checkbox", "text"]);
    // taken away: what is written stays, as text
    k.ok("media_table", json!({"op": "undefine", "name": "lens_mm"}));
    assert_eq!((k.p().media_fields.len(), field(&k.p(), 0, "lens_mm")), (4, "85".to_string()));
    let o = k.ok("media_table", json!({"op": "fields"}));
    assert_eq!((o["fields"].as_array().unwrap().len(), o["without_kind"].clone()), (4, json!(["lens_mm"])), "{o}");
}
/// media-metadata-csv: what is written out, changed elsewhere and read in again changes the changed cells and no other; rows that match nothing are told.
#[test]
fn a_list_of_metadata_goes_out_and_comes_back() {
    let k = empty("csv");
    let rate = FrameRate::new(25, 1);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    for (i, n) in ["A001.mov", "A002.mov", "B001.mov"].iter().enumerate() {
        let d = rate.from_frame(100);
        let info = MediaInfo { duration: d, start_tc: Some(90_000 + 1000 * i as i64), tc_rate: Some(rate), video: vec![VideoStream { codec: "h264".into(), rate, duration: d, width: 640, height: 360, frames: 100, par: 1.0, ..Default::default() }], ..Default::default() };
        let mut m = MediaItem { name: format!("Shot {i}"), path: format!("/nowhere/{n}"), info, offline: true, notes: "said, \"so\"\nand so".into(), ..Default::default() };
        m.fields.insert("unit".into(), "Main".into());
        p.add_media(m);
    }
    k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
    let file = k.dir.join("m.csv");
    let o = k.ok("media_table", json!({"op": "export", "path": file, "columns": ["scene", "notes", "field:unit"]}));
    assert_eq!((o["rows"].as_i64(), o["columns"].clone()), (Some(3), json!(["file", "name", "timecode", "reel", "scene", "notes", "field:unit"])), "{o}");
    let mut rows = common::csv(std::fs::read_to_string(&file).unwrap().trim_start_matches('\u{feff}'));
    assert_eq!((rows[1][0].as_str(), rows[2][2].as_str(), rows[1][5].as_str()), ("A001.mov", "01:00:40:00", "said, \"so\"\nand so"));
    // as it was written it changes nothing
    let o = k.ok("media_table", json!({"op": "import", "path": file, "dry_run": true}));
    assert_eq!((o["changes"].as_array().unwrap().len(), o["rows_found"].as_i64()), (0, Some(3)), "{o}");
    // one cell edited, one emptied, one row of something else
    rows[1][4] = "12A".into();
    rows[3][6] = String::new();
    rows.push(vec!["C009.mov".into(), "x".into(), String::new(), String::new(), "9".into()]);
    let cell = |x: &String| if x.contains([',', '"', '\n']) { format!("\"{}\"", x.replace('"', "\"\"")) } else { x.clone() };
    std::fs::write(&file, rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join(",") + "\n").collect::<String>()).unwrap();
    let was = k.p();
    let o = k.ok("media_table", json!({"op": "import", "path": file, "dry_run": true}));
    assert!(*was == *k.p(), "the preview writes nothing");
    let what: Vec<(Value, Value, Value)> = o["changes"].as_array().unwrap().iter().map(|c| (c["column"].clone(), c["from"].clone(), c["to"].clone())).collect();
    assert_eq!(what, [(json!("scene"), json!(""), json!("12A")), (json!("field:unit"), json!("Main"), json!(""))], "{o}");
    assert_eq!((o["unmatched"].as_array().unwrap().len(), o["unmatched"][0]["by"]["file"].clone()), (1, json!("C009.mov")), "{o}");
    let o = k.ok("media_table", json!({"op": "import", "path": file}));
    assert_eq!(o["changes"].as_array().unwrap().len(), 2, "{o}");
    // (the items are as they were but for these two cells)
    let mut want = (*was).clone();
    let ids: Vec<Id> = was.media.keys().copied().collect();
    let items = want.media.clone();
    for (i, id) in ids.iter().enumerate() {
        let mut m = (*items[id]).clone();
        if i == 0 { m.info.meta.insert("scene".into(), "12A".into()); }
        if i == 2 { m.fields.remove("unit"); }
        let now = &k.p().media[id];
        if i == 0 {
            let o = k.ok("media_table", json!({"op": "rows", "columns": ["scene", "notes", "field:unit"], "sort": "name"}));
            assert_eq!(o["rows"][0][1], "12A", "{o}");
            m.info.meta = now.info.meta.clone();
            m.fields = now.fields.clone();
            assert_eq!(now.fields.get("unit").map(|s| s.as_str()), Some("Main"));
        }
        assert_eq!((&m.name, &m.notes, &m.path, m.label, &m.keywords, &m.fields), (&now.name, &now.notes, &now.path, now.label, &now.keywords, &now.fields), "{i}");
    }
    k.ok("history", json!({"op": "undo"}));
    assert!(*k.p() == *was, "one step");
    // by each of the four, and by two together
    for (by, head, row) in [("name", "name,scene", "Shot 1,7"), ("timecode", "timecode,scene", "01:00:40:00,7"), ("file", "File name,Scene", "A002.mov,7")] {
        std::fs::write(&file, format!("{head}\n{row}\n")).unwrap();
        let o = k.ok("media_table", json!({"op": "import", "path": file, "dry_run": true}));
        assert_eq!((o["matched_by"].clone(), o["changes"][0]["id"].clone()), (json!([by]), json!(format!("media:{}", ids[1]))), "{o}");
    }
    k.ok("media_table", json!({"op": "set", "cells": [{"id": format!("media:{}", ids[2]), "column": "reel", "value": "R3"}]}));
    std::fs::write(&file, "reel,name,scene\nR3,Shot 2,8\nR3,Shot 1,9\n").unwrap();
    let o = k.ok("media_table", json!({"op": "import", "path": file, "match": ["reel", "name"], "dry_run": true}));
    assert_eq!((o["changes"].as_array().unwrap().len(), o["unmatched"].as_array().unwrap().len(), o["changes"][0]["to"].clone()), (1, 1, json!("8")), "{o}");
    // several items of one name: neither is written
    k.ok("media_table", json!({"op": "set", "cells": [{"id": format!("media:{}", ids[0]), "column": "name", "value": "Shot 1"}]}));
    std::fs::write(&file, "name,scene\nShot 1,9\n").unwrap();
    let o = k.ok("media_table", json!({"op": "import", "path": file, "dry_run": true}));
    assert_eq!((o["changes"].as_array().unwrap().len(), o["ambiguous"][0]["items"].as_array().unwrap().len()), (0, 2), "{o}");
    // a list without a column to find rows by
    std::fs::write(&file, "scene\n9\n").unwrap();
    assert!(refused(&k, "media_table", json!({"op": "import", "path": file})).contains("no column by which"));
}
/// key-retime: the choice is of a clip, is kept, and is what a trim and a speed do.
#[test]
fn keyframes_go_as_they_are_told() {
    for (mode, trimmed) in [("content", [0, 20]), ("edges", [10, 20]), ("stretch", [8, 24])] {
        let k = empty(&format!("policy-{mode}"));
        k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
        k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 1, "audio_tracks": 1}));
        let c = put(&k, "V1", 0, 50);
        let a = format!("clip:{c}");
        for (at, v) in [("10f", 20), ("30f", 80)] {
            k.ok("keyframe", json!({"op": "add", "target": a, "param": "opacity", "at": at, "value": v}));
        }
        let o = k.ok("keyframe", json!({"op": "policy", "target": a, "mode": mode}));
        assert_eq!(o["mode"], mode);
        assert_eq!(k.ok("param_get", json!({"target": a, "params": ["keys_go"]})).to_string().contains(mode), true);
        let keys = || -> Vec<i64> {
            let s = seq(&k);
            let c = s.clip(c).unwrap();
            c.video.keys("opacity").unwrap().iter().map(|x| s.rate.to_frame_round(x.t - c.key_origin)).collect()
        };
        assert_eq!(keys(), [10, 30]);
        k.ok("trim", json!({"op": "resize", "clip": a, "edge": "head", "delta": "10f"}));
        // (their time is that of the clip: behind the new head, content stands 10 frames earlier)
        assert_eq!(keys(), trimmed, "{mode}");
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(keys(), [10, 30]);
        let file = k.dir.join("a.pounce");
        k.ok("project", json!({"op": "save_as", "path": file}));
        let back: Project = pn_model::serialize::load_project(&file).unwrap();
        assert_eq!(serde_json::to_value(back.active().unwrap().clip(c).unwrap().keys_go).unwrap(), json!(mode));
        assert!(refused(&k, "keyframe", json!({"op": "policy", "target": a, "mode": "sideways"})).contains("mode"));
        assert!(refused(&k, "keyframe", json!({"op": "policy", "target": a})).contains("mode is required"));
    }
}
/// play-guides-rulers: guides are of the timeline, survive a save, and are refused where they cannot be.
#[test]
fn guides_are_kept_with_the_timeline() {
    let k = cut("guides");
    let list = json!([{"upright": true, "at": 0.25}, {"upright": false, "at": 0.9, "color": "green", "locked": true}]);
    k.ok("timeline", json!({"op": "guides", "guides": list}));
    let g = seq(&k).guides.clone();
    assert_eq!((g.len(), g[0].upright, g[0].at, g[1].color, g[1].locked), (2, true, 0.25, LabelColor::Green, true));
    assert_eq!(k.ok("timeline", json!({"op": "guides"}))["guides"].as_array().unwrap().len(), 2);
    let file = k.dir.join("a.pounce");
    k.ok("project", json!({"op": "save_as", "path": file}));
    assert_eq!(pn_model::serialize::load_project(&file).unwrap().active().unwrap().guides, g);
    assert!(refused(&k, "timeline", json!({"op": "guides", "guides": [{"at": 7.0}]})).contains("part of the frame"));
    assert!(refused(&k, "timeline", json!({"op": "guides", "guides": (0..300).map(|i| json!({"at": i as f64 / 300.0})).collect::<Vec<_>>()})).contains("at most"));
    assert!(refused(&k, "timeline", json!({"op": "guides", "guides": "left"})).contains("guides"));
    k.ok("timeline", json!({"op": "guides", "guides": []}));
    assert!(seq(&k).guides.is_empty());
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(seq(&k).guides, g);
}
/// fast-timecode-overlay: every frame of what is placed lies on the frame that was recorded at the same time, over cuts and gaps, at other starts and other rates of file.
#[test]
fn what_was_recorded_at_the_same_time_lies_over_it() {
    let k = empty("code");
    let rate = FrameRate::new(25, 1);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let mut item = |name: &str, rate: FrameRate, start: i64, n: i64, code: bool| {
        let d = rate.from_frame(n);
        let info = MediaInfo { duration: d, start_tc: code.then_some(start), tc_rate: Some(rate), video: vec![VideoStream { codec: "h264".into(), rate, duration: d, width: 640, height: 360, frames: n, par: 1.0, ..Default::default() }], ..Default::default() };
        p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
    };
    // 10:00:00:00, 4000 frames; the other camera began 10 s later, at 50 fps; one of another hour; one without a timecode
    let (a, b, c, d) = (item("a.mov", rate, 900_000, 4000, true), item("b.mov", FrameRate::new(50, 1), 1_800_500, 4000, true), item("c.mov", rate, 1_000_000, 500, true), item("d.mov", rate, 0, 500, false));
    let mut clips = vec![];
    // 0-100 of a from 200; 100-200 goes on; a gap; 260-360 of a from 900; 360-400 of c
    for (at, n, m, i) in [(0, 100, a, 200), (100, 100, a, 300), (260, 100, a, 900), (360, 40, c, 0)] {
        clips.push(std::sync::Arc::new(Clip { id: p.new_id(), media: m, name: "x".into(), start: rate.from_frame(at), dur: rate.from_frame(n), src_in: rate.from_frame(i), ..Default::default() }));
    }
    let ids: Vec<String> = clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    let t = std::sync::Arc::new(Track { id: p.new_id(), clips, ..Default::default() });
    let au = std::sync::Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate, width: 640, height: 360, video: vec![t], audio: vec![au], ..Default::default() });
    k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
    let was = seq(&k);
    // all of it: b has 10:00:10:00 to 10:01:30:00, that is a 250 to 2250: over 50-200 and 260-360
    let o = k.ok("place", json!({"mode": "timecode_overlay", "source": {"media": format!("media:{b}")}}));
    let s = seq(&k);
    let f = |t: Time| s.rate.to_frame_round(t);
    let spans: Vec<(i64, i64)> = s.video[1].clips.iter().map(|c| (f(c.start), f(c.end()))).collect();
    assert_eq!(spans, [(50, 200), (260, 360)], "{o}");
    assert!(s.video[0].clips == was.video[0].clips && s.audio.iter().all(|t| t.clips.is_empty()), "what is there stays, and no sound comes");
    // to the instant: at every frame both were recorded at the same time
    let clock = |m: Id, t: Time| { let x = &p.media[&m]; x.info.tc_rate.unwrap().from_frame(x.info.start_tc.unwrap()) + t };
    for n in (50..200).chain(260..360) {
        let t = s.rate.from_frame(n);
        let (under, over) = (s.video[0].at(t).unwrap().1, s.video[1].at(t).unwrap().1);
        assert_eq!(clock(under.media, under.source_time(t)), clock(over.media, over.source_time(t)), "{n}");
    }
    assert_eq!(o["placed"][0]["over"], json!([ids[0], ids[1]]), "{o}");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*seq(&k), *was, "one step");
    // a part of it, by its marks
    let o = k.ok("place", json!({"mode": "timecode_overlay", "source": {"media": format!("media:{b}"), "in": "1s", "out": "2s"}}));
    assert_eq!((o["placed"].as_array().unwrap().len(), o["placed"][0]["from"]["f"].as_i64().or(o["placed"][0]["from"]["frame"].as_i64())), (1, Some(75)), "{o}");
    k.ok("history", json!({"op": "undo"}));
    // two cameras over each other: the second one on the track above the first
    let no = |m: Id| refused(&k, "place", json!({"mode": "timecode_overlay", "source": {"media": format!("media:{m}")}}));
    assert!(no(d).contains("no timecode"), "{}", no(d));
    let alone = k.p().media[&c].id;
    k.ok("edit", json!({"op": "delete", "clips": [ids[3]]}));
    assert!(no(alone).contains("was recorded at the time"), "{}", no(alone));
    assert!(refused(&k, "place", json!({"mode": "timecode_overlay", "source": {"kind": "title", "text": "x"}})).contains("only a recording"));
}
/// media-watch-folder, by command: a folder is watched, told and left; a film that comes is in the bin that was named, and a proxy of it is queued where that was asked for
/// (nothing is rendered here). What comes in pieces: engine/tests/b_watched.rs.
#[test]
fn a_folder_is_watched() {
    use std::time::{Duration, Instant};
    let k = empty("watch");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    let bin = k.ok("media_set", json!({"op": "bin_create", "name": "Dailies"}))["bin"].clone();
    let dir = k.dir.join("in");
    std::fs::create_dir_all(&dir).unwrap();
    k.app.engine.exporter.close();
    assert!(k.no("media_proxy", json!({"op": "watch", "folder": dir})).contains("is not watched"));
    k.ok("media_import", json!({"watch": dir, "bin": bin}));
    k.ok("media_proxy", json!({"op": "watch", "folder": dir, "dry_run": true}));
    assert!(!k.app.engine.watched.folders()[0].proxy, "a rehearsal changes nothing");
    k.ok("media_proxy", json!({"op": "watch", "folder": dir}));
    // (watched anew it is as it was)
    let o = k.ok("media_import", json!({"watch": dir, "bin": bin}));
    assert_eq!((o["watched"].as_array().unwrap().len(), o["watched"][0]["proxy"].clone()), (1, json!(true)), "{o}");
    for (a, why) in [
        (json!({"watch": dir, "paths": [dir]}), "give one of them"),
        (json!({"watch": dir.join("nowhere")}), "is no folder"),
        (json!({"watch": dir.join("nowhere"), "stop": true}), "is not watched"),
        (json!({"paths": [dir], "stop": true}), "is for watch"),
        (json!({"bins": false}), "paths is required"),
    ] {
        let e = refused(&k, "media_import", a);
        assert!(e.contains(why), "{e}");
    }
    if let Some(m) = common::movie() {
        std::fs::copy(&m, dir.join("a.mov")).unwrap();
        // (it looks by itself, every half second: seen, and two seconds later whole)
        let t = Instant::now();
        while k.p().media.is_empty() && t.elapsed() < Duration::from_secs(90) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let p = k.p();
        let m = p.media.values().next().expect("it came");
        assert_eq!((m.name.as_str(), json!(m.bin)), ("a.mov", bin.clone()));
        let t = Instant::now();
        while k.app.engine.exporter.list().is_empty() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(k.app.engine.exporter.list().len(), 1, "a proxy is queued");
    }
    let o = k.ok("media_import", json!({"watch": dir, "stop": true}));
    assert!(o["watched"].as_array().unwrap().is_empty());
}
/// fast-synced-angles: the list is what the timecodes overlap, at every moment; one of them lies over what is there from that moment on, in time to the instant.
#[test]
fn what_was_recorded_at_a_moment_is_an_angle() {
    let k = empty("angles");
    let rate = FrameRate::new(25, 1);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let mut item = |name: &str, rate: FrameRate, start: i64, n: i64| {
        let d = rate.from_frame(n);
        let info = MediaInfo { duration: d, start_tc: Some(start), tc_rate: Some(rate), video: vec![VideoStream { codec: "h264".into(), rate, duration: d, width: 640, height: 360, frames: n, par: 1.0, ..Default::default() }], ..Default::default() };
        p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
    };
    // ten recordings that begin and end here and there, at 25 and 50 fps; the first one is cut
    let mut all = vec![item("a.mov", rate, 900_000, 2000)];
    for i in 0..9i64 {
        let fast = i % 2 == 0;
        let (from, n) = (900_000 + 170 * i - 300, 200 + 130 * i);
        all.push(if fast { item(&format!("cam {i}.mov"), FrameRate::new(50, 1), from * 2, n * 2) } else { item(&format!("cam {i}.mov"), rate, from, n) });
    }
    let c = std::sync::Arc::new(Clip { id: p.new_id(), media: all[0], name: "x".into(), start: rate.from_frame(100), dur: rate.from_frame(1200), src_in: rate.from_frame(50), ..Default::default() });
    let cut = format!("clip:{}", c.id);
    let t = std::sync::Arc::new(Track { id: p.new_id(), clips: vec![c], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate, width: 640, height: 360, video: vec![t], ..Default::default() });
    k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
    // by hand: who covers the clock of the frame
    let span = |m: Id| { let x = &p.media[&m].info; let from = x.tc_rate.unwrap().from_frame(x.start_tc.unwrap()); (from, from + x.duration) };
    let mut lists = std::collections::BTreeSet::new();
    for f in (100..1300).step_by(37) {
        let clock = rate.from_frame(900_000 + 50 + f - 100);
        let want: std::collections::BTreeSet<String> = all.iter().filter(|m| span(**m).0 <= clock && clock < span(**m).1).map(|m| format!("media:{m}")).collect();
        let o = k.ok("media_sync", json!({"op": "angles", "at": format!("{f}f")}));
        let got: std::collections::BTreeSet<String> = o["angles"].as_array().unwrap().iter().map(|x| x["media"].as_str().unwrap().to_string()).collect();
        assert_eq!(got, want, "{f}");
        for x in o["angles"].as_array().unwrap() {
            let m: Id = x["media"].as_str().unwrap().trim_start_matches("media:").parse().unwrap();
            assert!((x["source_s"].as_f64().unwrap() - (clock - span(m).0).secs()).abs() < 1e-5, "{f}: {x}");
            assert_eq!(x["shown"], json!(m == all[0]), "{f}: {x}");
        }
        lists.insert(want);
    }
    assert!(lists.len() > 8, "the list changes with the playhead: {}", lists.len());
    // where nothing lies there is none
    assert!(k.ok("media_sync", json!({"op": "angles", "at": "20f"}))["angles"].as_array().unwrap().is_empty());
    // one of them from a moment on: every frame in time, as long as both go on
    let was = seq(&k);
    let o = k.ok("media_sync", json!({"op": "angles", "at": "400f"}));
    let other = o["angles"].as_array().unwrap().iter().find(|x| x["shown"] == false).unwrap()["media"].as_str().unwrap().to_string();
    let m: Id = other.trim_start_matches("media:").parse().unwrap();
    k.ok("place", json!({"mode": "synced_angle", "angle": other, "at": "400f"}));
    let s = seq(&k);
    let x = s.video[1].clips[0].clone();
    let until = rate.to_frame_round(span(m).1) - 900_050 + 100;
    assert_eq!((rate.to_frame_round(x.start), rate.to_frame_round(x.end()), x.media), (400, until.min(1300), m));
    for f in 400..until.min(1300) {
        let t = rate.from_frame(f);
        let under = s.video[0].at(t).unwrap().1;
        assert_eq!(span(all[0]).0 + under.source_time(t), span(m).0 + x.source_time(t), "{f}");
    }
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*seq(&k), *was, "one step");
    k.ok("place", json!({"mode": "synced_angle", "angle": other, "at": "400f", "duration": "30f"}));
    assert_eq!(rate.to_frame_round(seq(&k).video[1].clips[0].dur), 30);
    k.ok("history", json!({"op": "undo"}));
    // who was not there is not laid
    let late = format!("media:{}", all[9]);
    let e = refused(&k, "place", json!({"mode": "synced_angle", "angle": late, "at": "110f"}));
    assert!(e.contains("was not recorded at the time") && e.contains("a.mov"), "{e}");
    assert!(refused(&k, "place", json!({"mode": "overwrite", "angle": late, "source": {"media": late}})).contains("synced_angle"));
    let _ = cut;
}
/// A clip says where something is placed, as `at` does with its name; what replaces it goes to its track.
#[test]
fn a_clip_says_where_it_is_placed() {
    let k = empty("b-edit-place-clip");
    k.ok("timeline", json!({"op": "create", "name": "P", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    let g = |d: &str| json!({"kind": "generator", "generator": "solid", "duration": d});
    let one = k.ok("place", json!({"source": g("2s"), "mode": "append", "track": "V1"}))["video"][0].clone();
    let two = k.ok("place", json!({"source": g("2s"), "mode": "append", "track": "V2"}))["video"][0].clone();
    // it is replaced where it is, on its own track; another length of the source changes nothing
    let o = k.ok("place", json!({"source": {"kind": "generator", "generator": "grid", "duration": "2s"}, "mode": "replace", "clip": two}));
    let new = o["video"][0].as_str().unwrap().to_string();
    let c = seq(&k).clip(new.trim_start_matches("clip:").parse().unwrap()).unwrap().clone();
    assert_eq!((c.start, c.dur), (Time::ZERO, Time::from_secs(2.0)));
    assert!(seq(&k).video[1].clips.iter().any(|x| x.id == c.id) && seq(&k).video[0].clips.len() == 1, "{o}");
    // with the other modes it is the time alone
    let o = k.ok("place", json!({"source": g("1s"), "mode": "overwrite", "track": "V1", "clip": one}));
    let n: Id = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
    assert_eq!(seq(&k).clip(n).unwrap().start, Time::ZERO);
    // two places at once are refused
    let e = k.no("place", json!({"source": g("1s"), "mode": "overwrite", "track": "V1", "clip": one, "at": "1s"}));
    assert!(e.contains("give one of them"), "{e}");
}
