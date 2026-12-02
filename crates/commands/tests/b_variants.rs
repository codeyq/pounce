//! One timeline, many files (out-variants): shapes, resolutions, lengths and languages at once, each in its own file, each what it is to be. Pictures and
//! sound; movies that are verified need the encoder: `formats_movies::variants_are_verified`.
mod common;
use common::*;
use pn_base::*;
use serde_json::{Value, json};
use std::path::Path;

fn read(f: &Path, lang: &str) -> String {
    let i = pn_media::load_image(f).unwrap();
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    pn_vision::apple::text(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), &[lang], true, None).unwrap().iter().map(|l| l.text.clone()).collect::<Vec<_>>().join(" | ")
}
fn all(k: &Kit, o: &Value) -> Vec<(String, std::path::PathBuf, String)> {
    o["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| {
            let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
            assert_eq!(r["state"], "done", "{r}");
            (j["name"].as_str().unwrap().to_string(), j["path"].as_str().unwrap().into(), j["job"].as_str().unwrap().to_string())
        })
        .collect()
}
#[test]
fn every_variant_is_a_file_of_its_own() {
    let k = empty("b-variants");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720], "video_tracks": 2, "audio_tracks": 1}));
    for (i, g) in ["solid", "gradient", "grid", "ramp"].iter().enumerate() {
        k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": format!("{}f", 75 + 10 * i), "name": format!("S{i}")}, "mode": "append"}));
    }
    let wav = k.dir.join("tone.wav");
    let s: Vec<f32> = (0..15 * 48_000).flat_map(|n| [((n as f64 / 48_000.0 * (300.0 + n as f64 / 2400.0)) * std::f64::consts::TAU).sin() as f32 * 0.2; 2]).collect();
    pn_audio::offline::write_wav(&wav, 48_000, 2, 24, &s).unwrap();
    let m = k.ok("media_import", json!({"paths": [wav]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": m, "in": 0, "out": 14.4}, "mode": "overwrite", "audio_track": "A1", "at": 0}));
    for (n, (name, text)) in [("Subtitles zh", "你好世界"), ("Subtitles en", "Hello world")].into_iter().enumerate() {
        k.ok("track", json!({"op": "add", "kind": "subtitle", "name": name}));
        k.ok("subtitle", json!({"op": "add", "track": format!("S{}", n + 1), "at": "0", "dur": "3", "text": text}));
    }
    let length = k.app.project().active().unwrap().duration().secs();
    // a shape, a resolution, a length, languages
    let mut want = vec![];
    for (args, size, secs, says, not) in [
        (json!({"shape": "9:16", "language": "en", "name": "Vertical EN"}), (720u32, 1280u32), length, "Hello", "你好"),
        (json!({"shape": "1:1", "language": "zh", "name": "Square ZH"}), (720, 720), length, "你好", "Hello"),
        (json!({"secs": 6, "language": "en", "name": "Short EN"}), (1280, 720), 6.0, "Hello", "你好"),
        (json!({"size": [640, 360], "language": "zh", "name": "Small ZH"}), (640, 360), length, "你好", "Hello"),
    ] {
        let mut a = args.clone();
        a["op"] = json!("create");
        a["reframe"] = json!(true);
        k.ok("variant", a);
        want.push((args["name"].as_str().unwrap().to_string(), size, secs, says, not));
    }
    // the size of a variant is what it says, the folder has a file for each and nothing else
    let out = k.dir.join("out");
    let o = k.ok("variant", json!({"op": "render", "folder": out, "settings": {"kind": "still", "image_format": "png16"}}));
    let made = all(&k, &o);
    assert_eq!(made.len(), 4, "{o}");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 4);
    for (name, size, _, says, not) in &want {
        let f = &made.iter().find(|x| x.0 == *name).unwrap_or_else(|| panic!("no {name}: {made:?}")).1;
        assert_eq!(f.extension().unwrap(), "png");
        let i = pn_media::probe(f).unwrap();
        assert_eq!((i.video[0].width, i.video[0].height), *size, "{name}");
        // its captions, in its language alone
        let t = read(f, if *says == "你好" { "zh-Hans" } else { "en-US" });
        assert!(t.contains(says) && !t.contains(not), "{name}: {t}");
    }
    // as long as it was made to be, verified against its job
    let sound = k.dir.join("sound");
    let o = k.ok("variant", json!({"op": "render", "folder": sound, "settings": {"kind": "audio_only", "audio": "pcm24"}}));
    for (name, f, job) in all(&k, &o) {
        assert_eq!(f.extension().unwrap(), "wav");
        let w = want.iter().find(|w| w.0 == name).unwrap();
        let d = pn_media::probe(&f).unwrap().duration.secs();
        assert!((d - w.2).abs() <= 0.5 && (w.2 == length) == ((d - length).abs() < 0.05), "{name}: {d} s for {}", w.2);
        let v = k.ok("qc", json!({"op": "verify", "path": f, "job": job}));
        assert_eq!(v["pass"], true, "{name}: {v}");
    }
    // pictures that move
    let o = k.ok("variant", json!({"op": "render", "folder": k.dir.join("gif"), "settings": {"kind": "animation", "animation": "gif", "rate": "5"}}));
    for (name, f, _) in all(&k, &o) {
        let w = want.iter().find(|w| w.0 == name).unwrap();
        let i = pn_media::probe(&f).unwrap();
        assert_eq!((f.extension().unwrap().to_str(), i.video[0].width, i.video[0].height), (Some("gif"), w.1.0, w.1.1), "{name}");
        assert!((i.duration.secs() - w.2).abs() < 0.7, "{name}: {}", i.duration.secs());
    }
    // a variant that is behind its master is not delivered as if it were not
    k.ok("marker", json!({"op": "add", "at": "1", "name": "m"}));
    k.ok("param_set", json!({"target": format!("clip:{}", k.app.project().active().unwrap().video[0].clips[0].id), "values": {"opacity": 50}}));
    assert!(k.no("variant", json!({"op": "render", "folder": k.dir.join("late"), "settings": {"kind": "still", "image_format": "png16"}})).contains("behind"));
    let _ = Time::ZERO;
}

/// A variant of a timeline that has effects on its tracks, buses, its whole picture and its mix, an outline in one of them and a window in its grade: it is made, has
/// ids of its own, keeps them when it follows again, and the master's are the master's. The sizing of the picture comes along in the same shape alone, and it is said.
#[test]
fn effects_of_tracks_and_of_the_whole_come_along() {
    let k = empty("b-variants-fx");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720], "video_tracks": 1, "audio_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "3s"}, "mode": "append"}));
    let master = k.app.project().active().unwrap().id;
    let t = format!("timeline:{master}");
    let fx = k.ok("fx", json!({"op": "add", "target": "track:V1", "type": "gaussian_blur"}))["fx"][0].as_str().unwrap().to_string();
    k.ok("mask", json!({"op": "add", "target": fx, "shape": "ellipse"}));
    k.ok("fx", json!({"op": "add", "target": "track:A1", "type": "compressor"}));
    k.ok("audio_bus", json!({"op": "add", "name": "Voices"}));
    k.ok("fx", json!({"op": "add", "target": "timeline", "type": "vignette"}));
    k.ok("fx", json!({"op": "add", "target": "master", "type": "limiter"}));
    let n = k.ok("grade_node", json!({"op": "add", "clip": t, "kind": "corrector"}))["node"].clone();
    k.ok("grade_node", json!({"op": "window_add", "clip": t, "node": n, "shape": "circle"}));
    k.ok("param_set", json!({"target": t, "values": {"sizing": {"position": [64, -32], "blanking": [0, 0, 92, 92]}}}));
    let ids = |p: &pn_model::Project, s: Id| -> Vec<Id> {
        let s = p.seq(s).unwrap();
        let fx = s.tracks().flat_map(|t| t.fx.iter().chain(&t.afx)).chain(&s.fx).chain(&s.master_fx);
        let of = fx.flat_map(|e| std::iter::once(e.id).chain(e.masks.iter().map(|m| m.id)));
        of.chain(s.grade.iter().flat_map(|g| g.nodes.iter().flat_map(|n| n.windows.iter().map(|w| w.id)))).collect()
    };
    let was = ids(&k.app.project(), master);
    assert_eq!(was.len(), 6, "{was:?}");
    for (args, sized) in [(json!({"size": [640, 360], "name": "Small"}), true), (json!({"shape": "9:16", "name": "Tall"}), false)] {
        let mut a = args.clone();
        a["op"] = json!("create");
        a["timeline"] = json!(t);
        let o = k.ok("variant", a);
        let p = k.app.project();
        let s = p.sequences.values().find(|s| s.name == args["name"].as_str().unwrap()).unwrap().clone();
        let own = ids(&p, s.id);
        assert_eq!(own.len(), was.len(), "{args}");
        assert!(own.iter().all(|i| !was.contains(i)), "ids of its own: {own:?} {was:?}");
        assert_eq!(ids(&p, master), was);
        let sc = pn_model::schemas::output_sizing();
        let at = |id: &str| s.sizing.value(sc, id, Time::ZERO);
        if sized {
            assert_eq!((at("position")[..2].to_vec(), at("blanking")), (vec![32.0, -16.0], [0.0, 0.0, 46.0, 46.0]));
        } else {
            assert!(s.sizing == Default::default() && o.to_string().contains("did not come along"), "{o}");
        }
        // it follows again: the same ids
        k.ok("fx", json!({"op": "add", "target": "track:V1", "type": "sharpen", "timeline": t}));
        k.ok("variant", json!({"op": "update", "timeline": format!("timeline:{}", s.id)}));
        let again = ids(&k.app.project(), s.id);
        assert!(again.len() == own.len() + 1 && own.iter().all(|i| again.contains(i)), "{own:?} {again:?}");
        k.ok("history", json!({"op": "undo"}));
        k.ok("history", json!({"op": "undo"}));
    }
}

/// What a person does to a variant beside its clips stays when it follows, and what the master changes elsewhere comes along: the whole picture, the grade, tracks, the
/// mixer, a bus of its own. Both at the same value: the person's stands, and it is said. A variant that was made before this was remembered loses nothing either.
#[test]
fn what_is_done_by_hand_beside_clips_stays() {
    for old in [false, true] {
        let k = empty("b-variants-hand");
        k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720], "video_tracks": 2, "audio_tracks": 2}));
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "3s"}, "mode": "append"}));
        let master = k.app.project().active().unwrap().id;
        let mt = format!("timeline:{master}");
        k.ok("fx", json!({"op": "add", "target": "track:V1", "type": "gaussian_blur"}));
        k.ok("fx", json!({"op": "add", "target": "timeline", "type": "vignette"}));
        k.ok("grade_node", json!({"op": "add", "clip": mt, "kind": "corrector"}));
        k.ok("audio_bus", json!({"op": "add", "name": "Voices"}));
        k.ok("variant", json!({"op": "create", "shape": "1:1", "name": "Square", "timeline": mt}));
        let v = k.app.project().sequences.values().find(|s| s.name == "Square").unwrap().id;
        let t = format!("timeline:{v}");
        let s = || k.app.project().seq(v).unwrap().clone();
        let (blur, vignette) = (s().video[0].fx[0].id, s().fx[0].id);
        // by hand: a value of both effects, an effect of its own, a node, the sound of a track, a track with a bus of its own
        k.ok("timeline", json!({"op": "activate", "timeline": t}));
        k.ok("param_set", json!({"target": format!("fx:{vignette}"), "timeline": t, "values": {"amount": 77}}));
        k.ok("param_set", json!({"target": format!("fx:{blur}"), "timeline": t, "values": {"radius": 3.5}}));
        k.ok("fx", json!({"op": "add", "target": t, "type": "sharpen", "timeline": t}));
        k.ok("grade_node", json!({"op": "add", "clip": t, "kind": "corrector", "timeline": t}));
        k.ok("param_set", json!({"target": "track:A1", "timeline": t, "values": {"volume": -7.5}}));
        k.ok("track", json!({"op": "add", "kind": "audio", "name": "Mine", "timeline": t}));
        let bus = k.ok("audio_bus", json!({"op": "add", "name": "Own", "timeline": t}));
        let bus = bus["bus"].as_str().or(bus["id"].as_str()).unwrap_or_else(|| panic!("{bus}")).to_string();
        let mine = s().audio.iter().find(|t| t.name == "Mine").unwrap().id;
        k.ok("audio_bus", json!({"op": "route", "sources": [format!("track:{mine}")], "to": bus, "timeline": t}));
        let hand = s();
        if old {
            let f = k.dir.join("old.pounce");
            k.ok("project", json!({"op": "save_as", "path": f}));
            let mut p = pn_model::serialize::load_project(&f).unwrap();
            assert!(std::sync::Arc::make_mut(&mut p.story).variants.get_mut(&v).unwrap().laid.take().is_some(), "what was given is in the file");
            pn_model::serialize::save_project(&p, &f).unwrap();
            k.ok("project", json!({"op": "open", "path": f, "discard": true}));
        }
        // the master changes: something else, then what was changed here too, then a new effect and a track
        k.ok("timeline", json!({"op": "activate", "timeline": mt}));
        k.ok("marker", json!({"op": "add", "at": "1", "name": "m", "timeline": mt}));
        let o = k.ok("variant", json!({"op": "update", "timeline": t}));
        let bare = |s: &pn_model::Sequence| pn_model::Sequence { markers: vec![], ..(*s).clone() };
        assert!(bare(&s()) == bare(&hand), "old {old}: {o}");
        if !old {
            assert!(o["updated"].to_string().contains("was changed here"), "{o}");
        }
        let fx = k.app.project().seq(master).unwrap().fx[0].id;
        k.ok("param_set", json!({"target": format!("fx:{fx}"), "timeline": mt, "values": {"amount": 20, "feather": 33}}));
        k.ok("param_set", json!({"target": "track:A2", "timeline": mt, "values": {"volume": -3}}));
        k.ok("track", json!({"op": "add", "kind": "video", "name": "More", "timeline": mt}));
        let o = k.ok("variant", json!({"op": "update", "timeline": t}));
        let now = s();
        let sc = pn_model::schemas::video_fx("vignette").unwrap();
        let at = |id: &str| now.fx.iter().find(|e| e.id == vignette).unwrap().params.value(sc, id, Time::ZERO)[0];
        assert_eq!((at("amount"), now.fx.len(), now.grade.clone()), (77.0, 2, hand.grade.clone()), "old {old}: {o}");
        assert!(now.video.iter().any(|t| t.name == "More"));
        let a = |i: usize| now.audio[i].audio.float(pn_model::schemas::track_audio(), "volume", Time::ZERO);
        assert_eq!((a(0), a(1)), (-7.5, -3.0), "old {old}");
        assert_eq!(now.audio.iter().find(|t| t.id == mine).unwrap().feed, hand.audio.iter().find(|t| t.id == mine).unwrap().feed, "its own track goes to its own bus");
        assert_eq!(at("feather"), 33.0, "what was not changed here comes along");
        assert!(o["updated"].to_string().contains("what was set here was kept"), "{o}");
    }
}

/// A timeline that gets another shape: what lies over its tracks and its whole picture goes where the same effects of an adjustment clip go.
#[test]
fn effects_of_tracks_follow_the_shape() {
    let k = empty("b-variants-shape");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720], "video_tracks": 1}));
    let clip = k.ok("place", json!({"source": {"kind": "adjustment", "duration": "3s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    for (kind, values) in [("gaussian_blur", json!({"radius": 24})), ("vignette", json!({"center": [0.3, 0.2]})), ("drop_shadow", json!({})), ("zoom_blur", json!({}))] {
        for at in [clip.as_str(), "track:V1", "timeline"] {
            let f = k.ok("fx", json!({"op": "add", "target": at, "type": kind}))["fx"][0].clone();
            if values != json!({}) {
                k.ok("param_set", json!({"target": f, "values": values}));
            }
            if kind == "gaussian_blur" {
                k.ok("mask", json!({"op": "add", "target": f, "shape": "ellipse"}));
            }
        }
    }
    let three = || {
        let s = k.app.project().active().unwrap().clone();
        let of = |l: &[pn_model::Effect]| l.iter().map(|e| (e.kind.clone(), e.params.clone(), e.masks.iter().map(|m| m.states.clone()).collect::<Vec<_>>())).collect::<Vec<_>>();
        [of(&s.video[0].clips[0].fx), of(&s.video[0].fx), of(&s.fx)]
    };
    let was = three();
    assert!(was[0] == was[1] && was[0] == was[2], "{was:?}");
    k.ok("timeline", json!({"op": "settings", "values": {"size": [720, 1280]}}));
    let now = three();
    assert!(now[0] != was[0] && now[0][1] != was[0][1] && now[0][0].2 != was[0][0].2, "what is told of an adjustment clip changes: {now:?}");
    assert!(now[1] == now[0] && now[2] == now[0], "{now:?}");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(three(), was);
}
