//! edit-select-nearest: edit points and clips chosen by direction, as a table of what is asked and what is chosen.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate { num: 25, den: 1 };
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// Frames of the clips; the number of a clip is its id.
/// S1:             51 [30, 70)
/// V4 (locked): 61 [7, 153)
/// V3: nothing
/// V2:             21 [20, 60)                  22 [100, 140)
/// V1 (target): 11 [0, 50)  12 [50, 100)            13 [120, 160)
/// A1 (target): 31 [0, 50)  32 [50, 100)               33 [125, 160)
/// A2:           41 [10, 160)
fn stage() -> (Arc<App>, Project) {
    let mut p = Project { next_id: 1000, ..Default::default() };
    let clip = |id: Id, a: i64, b: i64, link: Id, kind: ClipKind| Arc::new(Clip { id, kind, generator: "solid".into(), start: f(a), dur: f(b - a), link, ..Default::default() });
    let g = ClipKind::Generator;
    let track = |id: Id, kind: TrackKind, target: bool, clips: Vec<Arc<Clip>>| Arc::new(Track { id, kind, target, clips, ..Default::default() });
    let (v, a, t) = (TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle);
    let tone = |id, x, y, l| {
        let mut c = clip(id, x, y, l, g);
        Arc::make_mut(&mut c).generator = "tone".into();
        c
    };
    let mut locked = track(94, v, true, vec![clip(61, 7, 153, 0, g)]);
    Arc::make_mut(&mut locked).locked = true;
    let q = Sequence {
        name: "T".into(),
        rate: R,
        video: vec![
            track(91, v, true, vec![clip(11, 0, 50, 501, g), clip(12, 50, 100, 502, g), clip(13, 120, 160, 503, g)]),
            track(92, v, false, vec![clip(21, 20, 60, 0, g), clip(22, 100, 140, 0, g)]),
            track(93, v, false, vec![]),
            locked,
        ],
        audio: vec![
            track(81, a, true, vec![tone(31, 0, 50, 501), tone(32, 50, 100, 502), tone(33, 125, 160, 503)]),
            track(82, a, false, vec![tone(41, 10, 160, 0)]),
        ],
        subs: vec![track(71, t, false, vec![clip(51, 30, 70, 0, ClipKind::Title)])],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    let app = App::new(Engine::new());
    app.engine.doc.reset(p.clone());
    (app, p)
}
/// "11t 12h": the end of clip 11 and the start of clip 12.
fn edges(v: &Value) -> String {
    let one = |e: &Value| format!("{}{}", &e["clip"].as_str().unwrap()[5..], &e["edge"].as_str().unwrap()[..1]);
    v["edits"].as_array().unwrap_or_else(|| panic!("{v}")).iter().map(one).collect::<Vec<_>>().join(" ")
}
fn of(s: &str) -> Value {
    let one = |e: &str| json!({"clip": format!("clip:{}", &e[..e.len() - 1]), "edge": if e.ends_with('h') { "head" } else { "tail" }});
    Value::Array(s.split(' ').map(one).collect())
}
#[test]
fn edits_are_chosen_by_direction() {
    let (app, p) = stage();
    let ask = |a: Value| app.call(&Ctx::none(), "select", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
    let near = |at: i64| json!({"nearest": "edit", "at": format!("{at}f")});
    let from = |s: &str| json!({"edits": of(s)});
    let rows: Vec<(Value, &str, &str)> = vec![
        // the nearest: a cut before an open end; pictures before sound; locked tracks and those that are no targets are none
        (near(48), "", "11t 12h"),
        (near(0), "", "11h"),
        (near(6), "", "11h"),
        (near(95), "", "12t"),
        (near(110), "", "12t"),
        (near(123), "", "33h"),
        (near(160), "", "13t"),
        (near(24), "", "11h"),
        (near(25), "", "11t 12h"),
        (near(26), "", "11t 12h"),
        // the side
        (near(58), "kind in", "12h"),
        (near(58), "kind out", "11t"),
        (near(58), "kind both", "11t 12h"),
        // picture and sound
        (near(58), "av audio", "31t 32h"),
        (near(58), "av video", "11t 12h"),
        (near(58), "av both", "11t 12h 31t 32h"),
        (near(123), "av both", "33h"),
        (near(50), "kind in av both", "12h 32h"),
        (near(50), "kind out av audio", "31t"),
        // across edits
        (from("11t 12h"), "dir right", "12t"),
        (from("11t 12h"), "dir left", "11h"),
        (from("11h"), "dir left", "11h"),
        (from("13t"), "dir right", "13t"),
        (from("12t"), "dir right", "13h"),
        (from("12t"), "dir left", "11t 12h"),
        (from("12h"), "dir left", "11h"),
        (from("21h 22h"), "dir right", "21t 22t"),
        // across tracks: what is there at that time, else the nearest; empty and locked tracks are passed over
        (from("11t 12h"), "dir up", "21t"),
        (from("11t 12h"), "dir down", "31t 32h"),
        (from("11t"), "dir down", "31t"),
        (from("12h"), "dir down", "32h"),
        (from("21t"), "dir up", "51t"),
        (from("51h"), "dir up", "51h"),
        (from("33h"), "dir down", "41t"),
        (from("41h"), "dir down", "41h"),
        (from("31t 32h"), "dir up", "11t 12h"),
        // several at once, and one after the other: first the direction, then the side, then picture and sound
        (from("11t 12h 31t 32h"), "dir right", "12t 32t"),
        (from("11t 31t"), "kind in", "12h 32h"),
        (from("11t"), "kind both", "11t 12h"),
        (from("11h"), "kind out", "11h"),
        (from("11h"), "dir right kind out av both", "11t 31t"),
        (near(48), "dir up", "21t"),
        (near(48), "dir right av audio", "32t"),
    ];
    assert!(rows.len() >= 30);
    for (start, more, want) in &rows {
        let mut a = start.clone();
        let words: Vec<&str> = more.split_whitespace().collect();
        for w in words.chunks(2) {
            a[w[0]] = json!(w[1]);
        }
        let o = ask(a.clone());
        let mut got: Vec<String> = edges(&o).split(' ').map(str::to_string).collect();
        got.sort();
        let mut w: Vec<&str> = want.split(' ').collect();
        w.sort();
        assert_eq!(got, w, "{a}: {o}");
        // the edit points that they are of
        let points = o["points"].as_array().unwrap();
        let sides: Vec<String> = points.iter().flat_map(|p| [p["left"].as_str(), p["right"].as_str()]).flatten().map(str::to_string).collect();
        assert!(o["edits"].as_array().unwrap().iter().all(|e| sides.contains(&e["clip"].as_str().unwrap().to_string())), "{o}");
    }
    // without a time: at the playhead
    let o = ask(json!({"nearest": "edit"}));
    assert_eq!(edges(&o), "11h");
    app.engine.playback.seek(f(97), false);
    assert_eq!(edges(&ask(json!({"nearest": "edit"}))), "12t");
    // without targets every track counts, but those that are locked
    let mut q = p.clone();
    for t in q.seq_mut(p.active_sequence).unwrap().tracks_mut() {
        Arc::make_mut(t).target = false;
    }
    app.engine.doc.reset(q);
    let before = app.project();
    assert_eq!((edges(&ask(near(19))), edges(&ask(near(69)))), ("21h".into(), "51t".into()));
    assert!(*app.project() == *before, "nothing is changed");
}
#[test]
fn clips_are_chosen_by_direction() {
    let (app, _) = stage();
    let ask = |a: Value| app.call(&Ctx::none(), "select", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
    let near = |at: i64| json!({"nearest": "clip", "at": format!("{at}f")});
    let from = |s: &str| json!({"clips": s.split(' ').map(|c| format!("clip:{c}")).collect::<Vec<_>>()});
    let rows: Vec<(Value, &str, &str)> = vec![
        (near(48), "", "11"),
        (near(50), "", "12"),
        (near(110), "", "13"),
        (near(109), "", "12"),
        (near(160), "", "13"),
        (from("11"), "right", "12"),
        (from("11"), "left", "11"),
        (from("12"), "right", "13"),
        (from("13"), "right", "13"),
        (from("12"), "up", "21"),
        (from("13"), "up", "22"),
        (from("13"), "down", "33"),
        (from("22"), "down", "13"),
        (from("41"), "up", "32"),
        (from("51"), "up", "51"),
        (from("21"), "up", "51"),
        (from("11 12"), "right", "12 13"),
        (from("12 13"), "right", "13"),
        (near(48), "up", "21"),
    ];
    for (start, dir, want) in &rows {
        let mut a = start.clone();
        if !dir.is_empty() {
            a["dir"] = json!(dir);
        }
        let o = ask(a.clone());
        let got: Vec<String> = o["chosen"].as_array().unwrap_or_else(|| panic!("{o}")).iter().map(|c| c.as_str().unwrap()[5..].to_string()).collect();
        assert_eq!(got.join(" "), *want, "{a}: {o}");
        assert_eq!(o["clips"].as_array().map(Vec::len), Some(got.len()), "a line of each: {o}");
    }
}
#[test]
fn what_cannot_be_chosen_is_refused() {
    let (app, _) = stage();
    let no = |a: Value, why: &str| match app.call(&Ctx::none(), "select", a.clone()) {
        Err(e) => assert!(format!("{e:#}").contains(why), "{a}: {e:#}"),
        Ok(o) => panic!("{a}: {}", o.json),
    };
    no(json!({}), "clips");
    no(json!({"dir": "up"}), "nearest");
    no(json!({"nearest": "edit", "edits": of("11t")}), "one of");
    no(json!({"nearest": "gap"}), "nearest");
    no(json!({"nearest": "edit", "at": "161f"}), "beyond the end");
    no(json!({"nearest": "edit", "dir": "north"}), "dir");
    no(json!({"nearest": "edit", "kind": "roll"}), "kind");
    no(json!({"nearest": "edit", "av": "picture"}), "av");
    no(json!({"nearest": "clip", "kind": "in"}), "edits");
    no(json!({"clips": ["clip:11"], "dir": "left", "av": "audio"}), "edits");
    no(json!({"edits": of("99t")}), "99");
    no(json!({"edits": []}), "edits");
    no(json!({"edits": [{"clip": "clip:11", "edge": "middle"}]}), "edge");
    let e = App::new(Engine::new());
    e.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "E", "rate": "25"})).unwrap();
    let r = e.call(&Ctx::none(), "select", json!({"nearest": "edit"}));
    assert!(r.is_err_and(|e| format!("{e:#}").contains("no edit")));
    let r = e.call(&Ctx::none(), "select", json!({"nearest": "clip"}));
    assert!(r.is_err_and(|e| format!("{e:#}").contains("no clip")));
}
/// edit-select: everything from a time on, or back from it, on one track, some or all that are not locked, with what lies there: the exact clips; by a range to the
/// end or from the beginning.
#[test]
fn everything_from_a_time_on() {
    let (app, _) = stage();
    let get = |a: Value| app.call(&Ctx::none(), "select", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
    for (a, want) in [
        (json!({"from": "60f", "to": "end", "tracks": ["V1"]}), vec![12, 13]),
        (json!({"from": "50f", "to": "end", "tracks": ["V1"]}), vec![12, 13]),
        (json!({"from": "49f", "to": "end", "tracks": ["V1"]}), vec![11, 12, 13]),
        (json!({"from": 0, "to": "60f", "tracks": ["V1"]}), vec![11, 12]),
        (json!({"from": 0, "to": "50f", "tracks": ["V1"]}), vec![11]),
        (json!({"from": 0, "to": "51f", "tracks": ["V1", "A2"]}), vec![11, 12, 41]),
        (json!({"from": "110f", "to": "end", "tracks": ["V2", "V1"]}), vec![13, 22]),
        // all that are not locked: V4 is
        (json!({"from": "70f", "to": "end"}), vec![12, 13, 22, 32, 33, 41]),
        (json!({"from": 0, "to": "30f"}), vec![11, 21, 31, 41]),
        (json!({"from": "0f", "to": "end"}), vec![11, 12, 13, 21, 22, 31, 32, 33, 41, 51]),
        // a locked one that is named
        (json!({"from": "150f", "to": "end", "tracks": ["V4"]}), vec![61]),
        (json!({"from": "155f", "to": "end", "tracks": ["V2"]}), vec![]),
    ] {
        let o = get(a.clone());
        let mut v: Vec<Id> = o["clips"].as_array().unwrap().iter().map(|c| c.as_str().unwrap()[5..].parse().unwrap()).collect();
        v.sort();
        assert_eq!(v, want, "{a}");
        assert_eq!((o["count"].as_u64(), o["range"].as_array().map(Vec::len)), (Some(want.len() as u64), Some(want.len())));
    }
    for (a, says) in [(json!({"tracks": ["V1"]}), "a range needs 'from'"), (json!({"from": "60f"}), "a range needs 'to'"), (json!({"from": "60f", "to": "50f"}), "'to' must be after"), (json!({"from": 0, "to": "0f"}), "is not behind the beginning")] {
        let e = app.call(&Ctx::none(), "select", a.clone()).err().map(|e| format!("{e:#}")).unwrap_or_default();
        assert!(e.contains(says), "{a}: {e}");
    }
}
