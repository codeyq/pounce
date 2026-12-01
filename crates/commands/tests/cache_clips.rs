//! play-render-cache, per clip: what is marked, rendered, thrown away and compared for clips is the time from the first to the last of them, and nothing else.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
#[test]
fn what_is_kept_for_clips() {
    let _home = pn_base::Home::new();
    let mut p = Project { uuid: new_uuid(), next_id: 100, ..Default::default() };
    let clip = |id: Id, a: i64, n: i64| Arc::new(Clip { id, kind: ClipKind::Generator, generator: "smpte_bars".into(), start: R.from_frame(a), dur: R.from_frame(n), ..Default::default() });
    let t = Track { id: 50, clips: vec![clip(51, 0, 20), clip(52, 20, 25), clip(53, 60, 20)], ..Default::default() };
    let over = Track { id: 60, clips: vec![clip(61, 10, 5)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { width: 64, height: 36, rate: R, video: vec![Arc::new(t), Arc::new(over)], ..Default::default() });
    let a = App::new(Engine::with(Document::new(p)));
    let run = |v: Value| a.call(&Ctx { actor: "cli", ..Ctx::none() }, "cache", v.clone()).map(|o| o.json).map_err(|e| format!("{e:#}"));
    let ok = |v: Value| run(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
    let dir = std::env::temp_dir().join(format!("pn-cache-clips-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    a.engine.cache.pretend(|s| s.mode = pn_engine::cache::Mode::Off);
    ok(json!({"op": "set", "mode": "manual", "scale": "full", "folder": dir}));
    // (frames) of every stretch that is kept, and of those that are marked
    let kept = || -> Vec<(i64, i64)> {
        let s = ok(json!({"op": "status"}));
        let f = |x: &Value| { let t = x.as_str().unwrap(); R.parse_timecode(t).unwrap().0 };
        let mut v: Vec<(i64, i64)> = vec![];
        for x in s["frames"]["spans"].as_array().unwrap().iter().filter(|x| x["state"] == "kept") {
            let (a, b) = (f(&x["from"]), f(&x["to"]));
            match v.last_mut() {
                Some(l) if l.1 == a => l.1 = b,
                _ => v.push((a, b)),
            }
        }
        v
    };
    let marked = |v: Value| -> Vec<(i64, i64)> { v["marked"].as_array().unwrap().iter().map(|r| (r[0].as_i64().unwrap(), r[1].as_i64().unwrap())).collect() };
    for (clips, want) in [(json!(["clip:52"]), (20i64, 45i64)), (json!(["clip:61"]), (10, 15)), (json!(["clip:53", "clip:51"]), (0, 80)), (json!(["clip:53", "clip:52"]), (20, 80))] {
        let n = want.1 - want.0;
        assert_eq!(marked(ok(json!({"op": "mark", "clips": clips}))), [want], "{clips}: from the first to the last of them");
        assert!(marked(ok(json!({"op": "unmark", "clips": clips}))).is_empty(), "{clips}");
        let r = ok(json!({"op": "render", "clips": clips}));
        assert_eq!((r["rendered"].as_i64().unwrap() + r["were_there"].as_i64().unwrap(), r["left"].as_i64(), r["failed"].as_i64()), (n, Some(0), Some(0)), "{clips}: {r}");
        assert_eq!(kept(), [want], "{clips}: these pictures are kept, and no other ones");
        let v = ok(json!({"op": "verify", "clips": clips, "samples": 200}));
        assert_eq!((v["compared"].as_i64(), v["equal"].as_i64()), (Some(n), Some(n)), "{clips}: {v}");
        ok(json!({"op": "unmark", "clips": clips}));
        let c = ok(json!({"op": "clear", "what": "range", "clips": clips}));
        assert!(c["removed"].as_i64().unwrap() > 0 && kept().is_empty(), "{clips}: {c}");
    }
    // some of them are thrown away: the others stay
    ok(json!({"op": "render", "clips": ["clip:51", "clip:52"]}));
    assert_eq!(kept(), [(0, 45)]);
    ok(json!({"op": "unmark", "clips": ["clip:61"]}));
    ok(json!({"op": "clear", "what": "range", "clips": ["clip:61"]}));
    assert_eq!(kept(), [(0, 10), (15, 45)]);
    assert!(run(json!({"op": "render", "clips": ["clip:99"]})).unwrap_err().contains("clip:99"));
    let _ = std::fs::remove_dir_all(&dir);
}
/// play-render-cache, per effect, node and track: where they are, stretch by stretch; what touches is one.
#[test]
fn what_is_kept_for_effects_nodes_and_tracks() {
    let _home = pn_base::Home::new();
    let mut p = Project { uuid: new_uuid(), next_id: 100, ..Default::default() };
    let clip = |id: Id, a: i64, n: i64| Arc::new(Clip { id, kind: ClipKind::Generator, generator: "smpte_bars".into(), start: R.from_frame(a), dur: R.from_frame(n), ..Default::default() });
    let mut two = Clip::clone(&clip(53, 60, 20));
    two.fx = vec![Effect::new(90, "gaussian_blur")];
    let grade = |id: Id| Some(Arc::new(Grade { output: id, nodes: vec![Node { id, ..Default::default() }], ..Default::default() }));
    two.grade = grade(91);
    let mut grouped = Clip::clone(&clip(62, 40, 6));
    grouped.group = 70;
    let mut other = Clip::clone(&clip(54, 90, 4));
    other.group = 70;
    p.groups.push(GradeGroup { id: 70, name: "G".into(), pre: grade(71), ..Default::default() });
    let t = Track { id: 50, clips: vec![clip(51, 0, 20), clip(52, 20, 25), Arc::new(two), Arc::new(other)], ..Default::default() };
    let over = Track { id: 60, clips: vec![clip(61, 10, 5), Arc::new(grouped)], ..Default::default() };
    let tone = Clip { id: 65, kind: ClipKind::Generator, generator: "tone".into(), dur: R.from_frame(20), ..Default::default() };
    let sound = Track { id: 64, kind: TrackKind::Audio, clips: vec![Arc::new(tone)], ..Default::default() };
    let sid = p.add_sequence(Sequence { width: 64, height: 36, rate: R, video: vec![Arc::new(t), Arc::new(over)], audio: vec![Arc::new(sound)], grade: grade(95), ..Default::default() });
    p.active_sequence = sid;
    let a = App::new(Engine::with(Document::new(p)));
    let run = |v: Value| a.call(&Ctx { actor: "cli", ..Ctx::none() }, "cache", v.clone()).map(|o| o.json).map_err(|e| format!("{e:#}"));
    let ok = |v: Value| run(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
    let dir = std::env::temp_dir().join(format!("pn-cache-of-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    a.engine.cache.pretend(|s| s.mode = pn_engine::cache::Mode::Off);
    ok(json!({"op": "set", "mode": "manual", "scale": "full", "folder": dir}));
    let marked = |v: &Value| -> Vec<(i64, i64)> { v["marked"].as_array().unwrap().iter().map(|r| (r[0].as_i64().unwrap(), r[1].as_i64().unwrap())).collect() };
    for (of, want) in [
        (json!(["fx:90"]), vec![(60i64, 80i64)]),
        (json!(["node:53/91"]), vec![(60, 80)]),
        (json!(["node:70/71"]), vec![(40, 46), (90, 94)]),
        (json!([format!("node:{sid}/95")]), vec![(0, 94)]),
        (json!(["track:V1"]), vec![(0, 45), (60, 80), (90, 94)]),
        (json!(["track:V2"]), vec![(10, 15), (40, 46)]),
        (json!(["track:V2", "clip:52"]), vec![(10, 15), (20, 46)]),
        (json!(["fx:90", "node:53/91", "clip:53"]), vec![(60, 80)]),
    ] {
        let n: i64 = want.iter().map(|r| r.1 - r.0).sum();
        assert_eq!(marked(&ok(json!({"op": "mark", "of": of}))), want, "{of}");
        assert!(marked(&ok(json!({"op": "unmark", "of": of}))).is_empty(), "{of}");
        let r = ok(json!({"op": "render", "of": of}));
        assert_eq!((r["rendered"].as_i64().unwrap() + r["were_there"].as_i64().unwrap(), r["left"].as_i64(), r["failed"].as_i64()), (n, Some(0), Some(0)), "{of}: {r}");
        assert_eq!(ok(json!({"op": "status"}))["frames"]["kept"].as_i64(), Some(n), "{of}");
        let v = ok(json!({"op": "verify", "of": of, "samples": 500}));
        assert!(v["compared"] == v["equal"] && v["compared"].as_i64().unwrap() >= n.min(20), "{of}: {v}");
        assert!(ok(json!({"op": "measure", "of": of}))["fps"].as_f64().unwrap() > 0.0);
        ok(json!({"op": "unmark", "of": of}));
        ok(json!({"op": "clear", "what": "range", "of": of}));
        assert_eq!(ok(json!({"op": "status"}))["frames"]["kept"].as_i64(), Some(0), "{of}");
    }
    for (v, says) in [
        (json!({"op": "mark", "of": ["track:A1"]}), "no pictures"),
        (json!({"op": "mark", "of": ["fx:99"]}), "99"),
        (json!({"op": "mark", "of": ["media:1"]}), "media:1"),
        (json!({"op": "mark", "of": ["marker:1"]}), "marker:1"),
        (json!({"op": "render", "of": ["track:V1"], "from": "0"}), "one of them"),
        (json!({"op": "render", "of": ["track:V1"], "clips": ["clip:51"]}), "one of them"),
    ] {
        let e = run(v.clone()).unwrap_err();
        assert!(e.contains(says), "{v}: {e}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
