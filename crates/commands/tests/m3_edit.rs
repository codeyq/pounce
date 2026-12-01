//! M3 as commands: markers, marks and placement, destinations and auto-select, attributes. What each sentence of the roadmap says is asserted here
//! where it could be false: edit-markers, edit-three-point, edit-track-target, edit-paste-attributes.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn footage(p: &mut Project, name: &str, frames: i64, sounds: usize) -> Id {
    let d = R.from_frame(frames);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames, par: 1.0, ..Default::default() }],
        audio: (0..sounds).map(|i| AudioStream { track: i as u32 + 1, codec: "aac".into(), sample_rate: 48000, channels: 1, duration: d, ..Default::default() }).collect(),
        ..Default::default()
    };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
/// Two video and two audio tracks; media of 80 frames with two sounds, nothing placed.
struct Kit {
    app: Arc<App>,
    m: Id,
}
fn kit() -> Kit {
    let mut p = Project::default();
    let m = footage(&mut p, "a.mov", 80, 2);
    let s = edit::new_sequence(&mut p, "T", R, 1920, 1080, 2, 2).unwrap();
    p.active_sequence = s;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, m }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match self.app.call(&Ctx::none(), tool, v.clone()) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().cloned().unwrap()
    }
    /// "V1 10-50@20 | A1 …"
    fn show(&self) -> String {
        let s = self.seq();
        let one = |c: &ClipRef| format!("{}-{}@{}{}", R.to_frame(c.start), R.to_frame(c.end()), R.to_frame(c.source_time(c.start)), if c.speed == 1.0 { String::new() } else { format!("x{:.3}", c.speed) });
        s.tracks().filter(|t| !t.clips.is_empty()).map(|t| format!("{} {}", s.track_label(t.id), t.clips.iter().map(one).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join(" | ")
    }
    fn media(&self) -> String {
        format!("media:{}", self.m)
    }
    fn undo(&self) {
        self.call("history", json!({"op": "undo"}));
    }
}
// ------------------------------------------------------------------ markers
#[test]
fn markers_of_timeline_and_clip() {
    let k = kit();
    let o = k.call("place", json!({"source": k.media(), "mode": "overwrite", "at": "10f"}));
    let clip = o["video"][0].as_str().unwrap().to_string();
    let words = json!({"name": "Anna", "note": "use this", "color": "pink", "dur": "5f", "keywords": ["laugh", " anna ", "Laugh"]});
    let with = |v: Value| {
        let mut o = words.clone();
        o.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        o
    };
    let a = k.call("marker", with(json!({"op": "add", "at": "4f"})))["id"].as_u64().unwrap();
    let b = k.call("marker", with(json!({"op": "add", "at": "30f", "clip": clip})))["id"].as_u64().unwrap();
    let list = |k: &Kit| k.call("marker", json!({"op": "list"}))["markers"].as_array().unwrap().clone();
    for (m, (id, at, of)) in list(&k).iter().zip([(a, 4, Value::Null), (b, 30, json!(clip))]) {
        assert_eq!((m["id"].as_u64(), m["at"]["f"].as_i64(), &m["clip"]), (Some(id), Some(at), &of), "{m}");
        assert_eq!((&m["name"], &m["note"], &m["color"], &m["dur"], &m["keywords"]), (&json!("Anna"), &json!("use this"), &json!("pink"), &json!(5), &json!(["laugh", "anna"])), "{m}");
    }
    // moved with its clip, not with the timeline's
    k.call("edit", json!({"op": "move", "clips": [clip], "dt": "20f"}));
    assert_eq!(list(&k).iter().map(|m| m["at"]["f"].as_i64().unwrap()).collect::<Vec<_>>(), [4, 50]);
    // edited and moved, by its tool and by parameters
    k.call("marker", json!({"op": "set", "id": format!("marker:{b}"), "at": "60f", "name": "n", "keywords": "x, y"}));
    assert_eq!(list(&k)[1]["keywords"], json!(["x", "y"]), "in place of the ones before");
    k.call("param_set", json!({"target": format!("marker:{b}"), "values": {"note": "m", "label": "teal", "keywords": "x, z"}}));
    let m = list(&k)[1].clone();
    assert_eq!((m["at"]["f"].as_i64(), &m["name"], &m["note"], &m["color"], &m["keywords"]), (Some(60), &json!("n"), &json!("m"), &json!("teal"), &json!(["x", "z"])));
    assert!(k.no("marker", json!({"op": "set", "id": b, "at": "500f"})).contains("lies in it"));
    // found by its keyword, in a list and as a time
    assert_eq!(k.call("marker", json!({"op": "list", "text": "Z"}))["markers"].as_array().unwrap().len(), 1);
    let found = k.call("timeline_index", json!({"op": "markers", "text": "z"}));
    assert_eq!((found["count"].as_u64(), &found["rows"][0]["keywords"]), (Some(1), &json!("x, z")), "{found}");
    // navigation puts the playhead on it, forwards and backwards, and says when there is none
    let at = |k: &Kit| R.to_frame_round(k.app.playhead(&k.seq()));
    k.app.engine.playback.seek(Time::ZERO, false);
    for want in [4, 60] {
        assert_eq!(k.call("marker", json!({"op": "next"}))["at"]["f"].as_i64(), Some(want));
        assert_eq!(at(&k), want);
    }
    assert!(k.no("marker", json!({"op": "next"})).contains("no marker behind"));
    assert_eq!(k.call("marker", json!({"op": "prev"}))["at"]["f"].as_i64(), Some(4));
    assert_eq!(k.call("marker", json!({"op": "next", "at": "0f", "color": "teal"}))["at"]["f"].as_i64(), Some(60));
    // deleted, one step of history
    k.call("marker", json!({"op": "remove", "id": b}));
    assert_eq!(list(&k).len(), 1);
    k.undo();
    assert_eq!(list(&k).len(), 2);
    // what a list in a file says comes back
    let dir = std::env::temp_dir().join(format!("pounce-m3-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m.csv");
    let csv = pn_interchange_text(&k, &path);
    assert!(csv.contains("\"x, z\"") || csv.contains("x, z"), "{csv}");
    std::fs::remove_dir_all(&dir).ok();
}
fn pn_interchange_text(k: &Kit, path: &std::path::Path) -> String {
    k.call("report", json!({"op": "write", "list": "markers", "path": path.to_string_lossy()}));
    std::fs::read_to_string(path).unwrap()
}
// ------------------------------------------------------------------ three and four points
/// The 16 combinations of marks, by the command, with the marks of the media item too.
#[test]
fn sixteen_combinations_by_command() {
    let table: [(&str, &str); 16] = [
        ("", "10-90@0"), ("i", "10-70@20"), ("o", "10-70@0"), ("io", "10-50@20"),
        ("I", "150-230@0"), ("Ii", "150-210@20"), ("Io", "150-210@0"), ("Iio", "150-190@20"),
        ("O", "118-198@0"), ("Oi", "138-198@20"), ("Oo", "138-198@0"), ("Oio", "158-198@20"),
        ("IO", "150-198@0"), ("IOi", "150-198@20"), ("IOo", "150-198@12"), ("IOio", ""),
    ];
    for by_item in [false, true] {
        for (marks, want) in table {
            let k = kit();
            k.app.engine.playback.seek(f(10), false);
            let mut src = json!({"media": k.media(), "video": true, "audio": false});
            for (c, key, t) in [('i', "in", "20f"), ('o', "out", "60f")] {
                if marks.contains(c) {
                    if by_item { drop(k.call("media_set", json!({"op": "mark", "ids": [k.media()], key: t}))) } else { src[key] = json!(t) }
                }
            }
            let mut range = json!({});
            for (c, key, t) in [('I', "in", "150f"), ('O', "out", "198f")] {
                if marks.contains(c) {
                    range[key] = json!(t)
                }
            }
            let args = json!({"source": src, "mode": "overwrite", "range": range});
            if want.is_empty() {
                let e = k.no("place", args);
                assert!(e.contains("four points do not agree") && e.contains("40 frames") && e.contains("48"), "{e}");
                continue;
            }
            k.call("place", args);
            assert_eq!(k.show(), format!("V1 {want}"), "{marks}");
        }
    }
}
#[test]
fn four_points_are_asked_about_or_decided() {
    let place = |four: &str| {
        let k = kit();
        let mut a = json!({"source": {"media": k.media(), "in": "20f", "out": "60f", "audio": false}, "mode": "overwrite", "range": {"in": "150f", "out": "198f"}});
        if !four.is_empty() {
            a["four_point"] = json!(four);
        }
        if four.is_empty() || four == "ask" {
            return k.no("place", a);
        }
        k.call("place", a);
        k.show()
    };
    assert!(place("").contains("four points do not agree") && place("ask").contains("four points do not agree"));
    for (four, want) in [
        ("fit", "V1 150-198@20x0.833"), ("ignore_source_in", "V1 150-198@12"), ("ignore_source_out", "V1 150-198@20"),
        ("ignore_range_in", "V1 158-198@20"), ("ignore_range_out", "V1 150-190@20"),
    ] {
        assert_eq!(place(four), want, "{four}");
    }
    let k = kit();
    assert!(k.no("place", json!({"source": {"media": k.media(), "in": "0f", "out": "20f", "duration": "10f"}, "mode": "overwrite", "at": "0f"})).contains("leave one out"));
    assert!(k.no("place", json!({"source": k.media(), "mode": "fit_to_fill", "range": {"in": "0f"}, "fill": "10f"})).contains("leave fill"));
    assert!(k.no("place", json!({"source": {"media": k.media(), "duration": "10f"}, "mode": "overwrite", "range": {"in": "0f"}})).contains("leave fill and duration"));
    assert!(k.no("place", json!({"source": k.media(), "mode": "overwrite", "range": {"inn": "0f"}})).contains("unknown mark"));
    assert!(k.no("place", json!({"source": k.media(), "mode": "overwrite", "at": "0f", "four_point": "fit"})).contains("goes with range"));
}
/// Separate marks of picture and sound: of the media item, of the call, of the timeline.
#[test]
fn sound_has_its_own_marks() {
    let k = kit();
    k.call("track", json!({"op": "target", "track": "A1", "source": "A1"}));
    k.call("media_set", json!({"op": "mark", "ids": [k.media()], "in": "20f", "out": "60f", "sound_in": "10f", "sound_out": "70f"}));
    k.call("place", json!({"source": k.media(), "mode": "overwrite", "range": {"in": "100f"}}));
    assert_eq!(k.show(), "V1 100-140@20 | A1 90-150@10", "by the marks of the item");
    k.undo();
    k.call("place", json!({"source": {"media": k.media(), "in": "20f", "out": "60f"}, "mode": "overwrite", "range": {"in": "100f", "sound_in": "95f", "sound_out": "130f"}}));
    assert_eq!(k.show(), "V1 100-140@20 | A1 95-130@15", "by those of the timeline");
    k.undo();
    k.call("place", json!({"source": {"media": k.media(), "in": "20f", "out": "60f", "sound_in": "25f"}, "mode": "overwrite", "at": "100f"}));
    assert_eq!(k.show(), "V1 100-140@20 | A1 105-140@25", "by the call");
    k.undo();
    // the timeline keeps marks of its sound, and clears them
    k.call("timeline", json!({"op": "set_range", "in": "100f", "out": "140f", "sound_in": "90f", "sound_out": "150f"}));
    let s = k.seq();
    assert_eq!((s.mark_in, s.mark_out, s.sound_in, s.sound_out), (Some(f(100)), Some(f(140)), Some(f(90)), Some(f(150))));
    assert!(k.no("timeline", json!({"op": "set_range", "sound_in": "160f"})).contains("sound_out must be after"));
    k.call("timeline", json!({"op": "set_range", "sound_in": ""}));
    assert_eq!((k.seq().sound_in, k.seq().sound_out, k.seq().mark_in), (None, Some(f(150)), Some(f(100))));
    k.call("timeline", json!({"op": "clear_range"}));
    assert_eq!((k.seq().mark_in, k.seq().sound_out), (None, None));
}
// ------------------------------------------------------------------ destinations, auto-select
/// Every track of a source lands where it was told, and nothing changes anywhere else.
#[test]
fn edits_land_on_their_destinations_only() {
    let k = kit();
    k.call("place", json!({"source": k.media(), "mode": "overwrite", "at": "0f"}));
    k.call("place", json!({"source": k.media(), "mode": "overwrite", "at": "0f", "track": "V2", "audio_track": "A1"}));
    for (t, s) in [("V2", "V1"), ("A2", "a1")] {
        k.call("track", json!({"op": "target", "track": t, "source": s}));
    }
    let o = k.call("track", json!({"op": "target", "track": "A2", "source": "A1"}));
    assert_eq!(o["destinations"], json!({"V1": "V2", "A1": "A2"}));
    let was = k.seq();
    for mode in ["overwrite", "append", "insert"] {
        let mut a = json!({"source": {"media": k.media(), "in": "0f", "out": "10f"}, "mode": mode});
        if mode != "append" {
            a["at"] = json!("200f")
        }
        k.call("place", a);
        let s = k.seq();
        for t in ["V1", "A1"] {
            let of = |s: &Sequence| s.tracks().find(|x| s.track_label(x.id) == t).unwrap().clips.clone();
            assert_eq!(of(&s), of(&was), "{mode}: {t} is nobody's destination");
        }
        for t in ["V2", "A2"] {
            let n = |s: &Sequence| s.tracks().find(|x| s.track_label(x.id) == t).unwrap().clips.len();
            assert_eq!(n(&s), n(&was) + 1, "{mode}: {t}");
        }
        k.undo();
    }
    // shown, and taken back
    let v = k.call("timeline_get", json!({}));
    let source = |v: &Value, t: &str| v["tracks"].as_array().unwrap().iter().find(|x| x["track"] == t).unwrap()["source"].clone();
    assert_eq!((source(&v, "V2"), source(&v, "A2"), source(&v, "V1")), (json!("V1"), json!("A1"), Value::Null));
    assert!(k.no("track", json!({"op": "target", "track": "A2", "source": "V1"})).contains("no sound track"));
    for t in ["V2", "A2"] {
        k.call("track", json!({"op": "target", "track": t, "source": "none"}));
    }
    assert!(k.seq().tracks().all(|t| t.source == 0));
}
/// Paste goes where auto-select lets it; a track that is named is the last word.
#[test]
fn paste_follows_auto_select() {
    let k = kit();
    let o = k.call("place", json!({"source": {"media": k.media(), "audio": false}, "mode": "overwrite", "at": "0f"}));
    k.call("edit", json!({"op": "copy", "clips": [o["video"][0]]}));
    let on = |k: &Kit, t: &str, v: bool| drop(k.call("track", json!({"op": "set", "track": t, "values": {"auto_select": v}})));
    let paste = |k: &Kit, more: Value| {
        let mut a = json!({"op": "paste", "at": "200f"});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        k.call("edit", a);
        let s = k.show();
        k.undo();
        s
    };
    assert_eq!(paste(&k, json!({})), "V1 0-80@0 200-280@0", "where it comes from");
    on(&k, "V1", false);
    assert_eq!(paste(&k, json!({})), "V1 0-80@0 | V2 200-280@0", "V1 has no auto-select");
    assert_eq!(paste(&k, json!({"dtrack": 0})), "V1 0-80@0 200-280@0", "a track that is named");
    on(&k, "V2", false);
    assert!(k.no("edit", json!({"op": "paste", "at": "200f"})).contains("no video track has auto-select"));
    // two tracks keep their order
    for t in ["V1", "V2"] {
        on(&k, t, true);
    }
    let b = k.call("place", json!({"source": {"media": k.media(), "audio": false}, "mode": "overwrite", "at": "0f", "track": "V2"}));
    k.call("track", json!({"op": "add", "kind": "video"}));
    k.call("edit", json!({"op": "copy", "clips": [o["video"][0], b["video"][0]]}));
    on(&k, "V1", false);
    assert_eq!(paste(&k, json!({})), "V1 0-80@0 | V2 0-80@0 200-280@0 | V3 200-280@0");
}
// ------------------------------------------------------------------ attributes
/// What is chosen is pasted or removed on many clips, and nothing else.
#[test]
fn chosen_attributes_only() {
    let k = kit();
    let v: Vec<String> = (0..3).map(|i| k.call("place", json!({"source": {"media": k.media(), "audio": false}, "mode": "overwrite", "at": format!("{}f", i * 100)}))["video"][0].as_str().unwrap().to_string()).collect();
    k.call("param_set", json!({"target": v[0], "values": {"opacity": 50, "rotation": 12, "crop_soft": 4, "fade_in": "6f"}}));
    k.call("keyframe", json!({"op": "add", "target": v[0], "param": "zoom", "at": "5f", "value": [2, 2]}));
    k.call("fx", json!({"op": "add", "target": v[0], "type": "glow"}));
    k.call("edit", json!({"op": "copy", "clips": [v[0]]}));
    let at = |k: &Kit, i: usize| k.seq().clip(v[i][5..].parse().unwrap()).unwrap().clone();
    let said = |k: &Kit, i: usize| {
        let c = at(k, i);
        let d = |id: &str| !c.video.is_default(id);
        (d("opacity"), d("rotation"), d("crop_soft"), d("zoom"), !c.fx.is_empty(), c.fade_in.0 > 0)
    };
    let nothing = (false, false, false, false, false, false);
    for (what, want) in [
        ("composite", (true, false, false, false, false, false)),
        ("transform", (false, true, false, true, false, false)),
        ("crop", (false, false, true, false, false, false)),
        ("effects", (false, false, false, false, true, false)),
        ("fades", (false, false, false, false, false, true)),
        ("video", (true, true, true, true, false, false)),
        ("grade", nothing),
        ("speed", nothing),
    ] {
        // (what changes nothing is no step of the history)
        let before = k.app.project();
        let back = |k: &Kit| if *k.app.project() != *before { k.undo() };
        k.call("edit", json!({"op": "paste_attributes", "clips": [v[1], v[2]], "what": [what]}));
        assert_eq!((said(&k, 1), said(&k, 2)), (want, want), "paste {what}");
        back(&k);
        let all = said(&k, 0);
        assert_eq!(all, (true, true, true, true, true, true));
        k.call("edit", json!({"op": "remove_attributes", "clips": [v[0]], "what": [what]}));
        let left = (all.0 && !want.0, all.1 && !want.1, all.2 && !want.2, all.3 && !want.3, all.4 && !want.4, all.5 && !want.5);
        assert_eq!(said(&k, 0), left, "remove {what}");
        back(&k);
        assert!(*k.app.project() == *before, "{what}: undo");
    }
    // the same of sound
    let a: Vec<String> = (0..2).map(|i| k.call("place", json!({"source": {"media": k.media(), "video": false}, "mode": "overwrite", "at": format!("{}f", i * 100)}))["audio"][0].as_str().unwrap().to_string()).collect();
    k.call("param_set", json!({"target": a[0], "values": {"volume": -6, "pitch": 2, "fade_in": "6f"}}));
    k.call("fx", json!({"op": "add", "target": a[0], "type": "eq"}));
    k.call("edit", json!({"op": "copy", "clips": [a[0]]}));
    let heard = |k: &Kit, i: usize| {
        let c = k.seq().clip(a[i][5..].parse().unwrap()).unwrap().clone();
        (!c.audio.is_default("volume"), !c.audio.is_default("pitch"), !c.afx.is_empty(), c.fade_in.0 > 0)
    };
    for (what, want) in [("volume", (true, false, false, false)), ("pitch", (false, true, false, false)), ("effects", (false, false, true, false)), ("afx", (false, false, true, false)), ("fades", (false, false, false, true)), ("audio", (true, true, false, false)), ("fx", (false, false, false, false))] {
        let before = k.app.project();
        let back = |k: &Kit| if *k.app.project() != *before { k.undo() };
        k.call("edit", json!({"op": "paste_attributes", "clips": [a[1]], "what": [what]}));
        assert_eq!(heard(&k, 1), want, "paste {what}");
        back(&k);
        k.call("edit", json!({"op": "remove_attributes", "clips": [a[0]], "what": [what]}));
        assert_eq!(heard(&k, 0), (!want.0, !want.1, !want.2, !want.3), "remove {what}");
        back(&k);
    }
    // groups of keyframes
    k.call("edit", json!({"op": "copy", "clips": [v[0]]}));
    k.call("edit", json!({"op": "paste_attributes", "clips": [v[1]], "what": ["transform"], "keyframes": "only"}));
    assert_eq!(said(&k, 1), (false, false, false, true, false, false), "only what is animated");
    k.call("edit", json!({"op": "remove_attributes", "clips": [v[1]], "what": ["transform"], "keyframes": "only"}));
    assert!(!at(&k, 1).video.any_animated() && !at(&k, 1).video.is_default("zoom"), "the value stays");
    k.call("edit", json!({"op": "paste_attributes", "clips": [v[2]], "what": ["transform"], "keyframes": "without"}));
    assert!(!at(&k, 2).video.any_animated() && !at(&k, 2).video.is_default("rotation"));
    assert!(k.no("edit", json!({"op": "paste_attributes", "clips": [v[2]], "what": ["nope"]})).contains("nope"));
    assert!(k.no("edit", json!({"op": "remove_attributes", "clips": [v[2]]})).contains("needs what"));
}

// ------------------------------------------------------------------ order, ranges, sync lock, timelines of bins
/// V1, A1, A2: 0-20, 20-50, 50-75.
fn three(k: &Kit) -> Vec<String> {
    [(0, 20, 0), (20, 30, 30), (50, 25, 50)]
        .into_iter()
        .map(|(at, len, src)| {
            let o = k.call("place", json!({"source": {"media": k.media(), "in": format!("{src}f"), "out": format!("{}f", src + len)}, "mode": "overwrite", "at": format!("{at}f")}));
            o["video"][0].as_str().unwrap().to_string()
        })
        .collect()
}
#[test]
fn neighbours_change_places() {
    let k = kit();
    let c = three(&k);
    let was = k.show();
    assert_eq!(was, "V1 0-20@0 20-50@30 50-75@50 | A1 0-20@0 20-50@30 50-75@50 | A2 0-20@0 20-50@30 50-75@50");
    k.call("transition", json!({"op": "set", "clip": c[1], "edge": "head", "type": "cross_dissolve", "dur": "4f"}));
    let head = k.seq().clip(pn_commands::id_of(&json!(c[1])).unwrap()).unwrap().head.clone();
    assert!(head.is_some());
    let steps = |k: &Kit| k.app.engine.doc.history().len();
    let n = steps(&k);
    // with the one behind it, named in any order
    for pair in [[&c[0], &c[1]], [&c[1], &c[0]]] {
        let o = k.call("edit", json!({"op": "swap", "clips": pair, "dry_run": true}));
        assert!(o["diff"].is_object() && k.show() == was, "{o}");
        let o = k.call("edit", json!({"op": "swap", "clips": pair}));
        assert_eq!(o["clips"].as_array().unwrap().len(), 2, "{o}");
        assert_eq!(k.show(), "V1 0-30@30 30-50@0 50-75@50 | A1 0-30@30 30-50@0 50-75@50 | A2 0-30@30 30-50@0 50-75@50");
        assert_eq!(k.seq().clip(pn_commands::id_of(&json!(c[1])).unwrap()).unwrap().head, head, "its transition goes along");
        assert_eq!(steps(&k), n + 1);
        k.undo();
        assert_eq!(k.show(), was);
    }
    // with the one before it; pictures alone
    k.call("edit", json!({"op": "swap", "clips": [c[2], c[1]]}));
    assert_eq!(k.show(), "V1 0-20@0 20-45@50 45-75@30 | A1 0-20@0 20-45@50 45-75@30 | A2 0-20@0 20-45@50 45-75@30");
    k.undo();
    for t in ["A1", "A2"] {
        k.call("track", json!({"op": "set", "track": t, "values": {"sync_lock": false}}));
    }
    k.call("edit", json!({"op": "swap", "clips": [c[1], c[0]], "linked": false}));
    assert_eq!(k.show(), "V1 0-30@30 30-50@0 50-75@50 | A1 0-20@0 20-50@30 50-75@50 | A2 0-20@0 20-50@30 50-75@50");
    k.undo();
    assert!(k.no("edit", json!({"op": "swap", "clips": [c[0], c[2]]})).contains("adjacent"));
    assert!(k.no("edit", json!({"op": "swap", "clips": [c[0]]})).contains("two adjacent clips"));
    // a sound that has no room
    k.call("trim", json!({"op": "roll", "clip": format!("clip:{}", k.seq().audio[0].clips[2].id), "delta": "-5f", "linked": false}));
    assert!(k.no("edit", json!({"op": "swap", "clips": [c[0], c[1]]})).contains("no room"));
}
#[test]
fn ranges_go_to_the_clipboard_and_come_back() {
    let k = kit();
    three(&k);
    for at in ["10f", "60f"] {
        k.call("edit", json!({"op": "split", "at": at}));
    }
    let was = k.show();
    assert!(k.app.clipboard().is_null());
    // not by a rehearsal, not when it is refused, not when there is nothing
    k.call("edit", json!({"op": "lift", "from": "10f", "to": "60f", "dry_run": true}));
    k.no("edit", json!({"op": "lift", "from": "60f", "to": "10f"}));
    k.no("edit", json!({"op": "lift", "from": "200f", "to": "210f"}));
    assert!(k.app.clipboard().is_null());
    k.call("edit", json!({"op": "lift", "from": "10f", "to": "60f"}));
    assert_eq!(k.show(), "V1 0-10@0 60-75@60 | A1 0-10@0 60-75@60 | A2 0-10@0 60-75@60", "a gap is left");
    k.call("edit", json!({"op": "paste", "at": "10f"}));
    assert_eq!(k.show(), was, "pasted it is as before");
    k.call("edit", json!({"op": "extract", "from": "10f", "to": "60f"}));
    assert_eq!(k.show(), "V1 0-10@0 10-25@60 | A1 0-10@0 10-25@60 | A2 0-10@0 10-25@60", "closed");
    k.call("edit", json!({"op": "paste", "at": "10f", "mode": "insert"}));
    assert_eq!(k.show(), was, "inserted it is as before");
    // on the named tracks only
    k.call("edit", json!({"op": "lift", "from": "10f", "to": "60f", "tracks": ["A1"]}));
    assert_eq!(k.app.clipboard()["clips"].as_array().unwrap().len(), 3);
    k.call("edit", json!({"op": "paste", "at": "10f"}));
    assert_eq!(k.show(), was);
}
/// Which tracks a ripple moves is a matter of sync lock alone; where things are pasted and what navigation looks at is one of auto-select alone.
#[test]
fn sync_lock_and_auto_select_have_nothing_to_do_with_each_other() {
    let ripples: [(&str, fn(&[String]) -> (&'static str, Value)); 7] = [
        ("ripple delete", |c| ("edit", json!({"op": "ripple_delete", "clips": [c[0]]}))),
        ("extract", |_| ("edit", json!({"op": "extract", "from": "5f", "to": "15f", "tracks": ["V1", "A1", "A2"]}))),
        ("insert gap", |_| ("edit", json!({"op": "insert_gap", "at": "20f", "dur": "7f"}))),
        ("insert", |_| ("place", json!({"source": "M", "mode": "insert", "at": "20f"}))),
        ("ripple trim", |c| ("trim", json!({"op": "ripple", "clip": c[0], "edge": "tail", "delta": "-5f"}))),
        ("move by insert", |c| ("edit", json!({"op": "move", "clips": [c[2]], "to": "0f", "mode": "insert"}))),
        ("swap", |c| ("edit", json!({"op": "swap", "clips": [c[1], c[2]]}))),
    ];
    let build = |sync: bool, auto: bool| {
        let k = kit();
        let c = three(&k);
        // what may follow: on V2, behind the edits and over the third clip
        k.call("place", json!({"source": {"media": k.media(), "in": "0f", "out": "10f", "audio": false}, "mode": "overwrite", "at": "55f", "track": "V2"}));
        k.call("track", json!({"op": "set", "track": "V2", "values": {"sync_lock": sync, "auto_select": auto}}));
        (k, c)
    };
    for (name, what) in ripples {
        let mut of = vec![];
        for (sync, auto) in [(true, true), (true, false), (false, true), (false, false)] {
            let (k, c) = build(sync, auto);
            let before = k.seq().video[1].clips[0].start;
            let (tool, mut args) = what(&c);
            if args["source"] == "M" {
                args["source"] = json!({"media": k.media(), "in": "0f", "out": "10f"});
            }
            k.call(tool, args);
            let moved = k.seq().video[1].clips[0].start != before;
            assert_eq!(moved, sync, "{name}: sync lock {sync}, auto-select {auto}: {}", k.show());
            of.push(k.show());
        }
        assert!(of[0] == of[1] && of[2] == of[3], "{name}: auto-select makes no difference");
    }
    // the other way round
    for sync in [true, false] {
        let (k, _) = build(sync, false);
        k.call("edit", json!({"op": "copy", "clips": [format!("clip:{}", k.seq().video[1].clips[0].id)]}));
        k.call("edit", json!({"op": "paste", "at": "100f"}));
        assert_eq!((k.seq().video[1].clips.len(), k.seq().video[0].clips.len()), (1, 4), "sync lock {sync}: pasted where auto-select is");
        let (k, _) = build(sync, true);
        k.call("edit", json!({"op": "copy", "clips": [format!("clip:{}", k.seq().video[1].clips[0].id)]}));
        k.call("edit", json!({"op": "paste", "at": "100f"}));
        assert_eq!((k.seq().video[1].clips.len(), k.seq().video[0].clips.len()), (2, 3), "sync lock {sync}");
    }
}
#[test]
fn timelines_of_bins_in_the_order_of_a_query() {
    let k = kit();
    let bin = k.call("media_set", json!({"op": "bin_create", "name": "Day 2"}))["bin"].clone();
    let mut v = vec![];
    // (name, first frame of its timecode, frames): neither the names nor the lengths nor the ids are in the order of the timecodes
    for (name, tc, n) in [("c.mov", Some(7000), 30), ("a.mov", Some(90_000), 20), ("d.mov", None, 50), ("b.mov", Some(400), 40)] {
        k.app.engine.doc.edit("media", "", |p| {
            let m = footage(p, name, n, 1);
            let x = p.media_mut(m)?;
            (x.info.start_tc, x.info.tc_rate) = (tc, tc.map(|_| R));
            v.push(m);
            Ok(())
        }).unwrap();
    }
    let ids = v.iter().map(|m| format!("media:{m}")).collect::<Vec<_>>();
    k.call("media_set", json!({"op": "bin_move", "ids": ids, "bin": bin}));
    let [c, a, d, b] = v[..] else { panic!() };
    for (order, descending, want) in [
        ("timecode", false, [b, c, a, d]),
        ("timecode", true, [a, c, b, d]),
        ("name", false, [a, b, c, d]),
        ("name", true, [d, c, b, a]),
        ("duration", false, [a, c, b, d]),
        ("duration", true, [d, b, c, a]),
    ] {
        for source in [json!({"bin": bin}), json!({"text": "bin:\"day 2\""})] {
            let mut args = json!({"op": "media", "order": order, "descending": descending, "gap": "5f"});
            args.as_object_mut().unwrap().extend(source.as_object().unwrap().clone());
            let o = k.call("timeline_build", args);
            let p = k.app.project();
            let s = p.seq(pn_commands::id_of(&o["timeline"]).unwrap()).unwrap();
            for t in [&s.video[0], &s.audio[0]] {
                assert_eq!(t.clips.iter().map(|x| x.media).collect::<Vec<_>>(), want, "{order} {descending} {source}");
                // one after the other, each whole, with the gap between them
                let mut at = 0;
                for x in &t.clips {
                    assert_eq!((R.to_frame(x.start), R.to_frame(x.dur)), (at, R.to_frame(p.media[&x.media].info.duration)), "{order}");
                    at += R.to_frame(x.dur) + 5;
                }
            }
        }
    }
    // rebuilt with handles: in the same order, with as many frames as asked for where there are some, and said where there are not
    let k = kit();
    three(&k);
    let o = k.call("timeline_build", json!({"op": "handles", "timeline": format!("timeline:{}", k.seq().id), "handles": "6f"}));
    let s = k.app.project().seq(pn_commands::id_of(&o["timeline"]).unwrap()).cloned().unwrap();
    let got: Vec<_> = s.video[0].clips.iter().map(|x| (R.to_frame(x.src_in), R.to_frame(x.dur))).collect();
    // 0-20, 30-60 and 50-75 of 80 frames
    assert_eq!(got, [(0, 26), (24, 42), (44, 36)], "{o}");
}
