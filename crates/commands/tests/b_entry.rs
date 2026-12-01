//! Numbers for moves, slips, trims and lengths as commands take them: frames, seconds and timecodes, further and back, at whole, pulled-down and
//! drop-frame rates.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

type Rate = (i32, i32, bool);
const P25: Rate = (25, 1, false);
const N24: Rate = (24000, 1001, false);
const DF: Rate = (30000, 1001, true);
const DF60: Rate = (60000, 1001, true);
/// V1: 11 [1000, 2000) from source frame 3000, 12 [2000, 3000) from 3000, a hole.
fn project(r: Rate) -> Project {
    let rate = FrameRate::new(r.0, r.1);
    let f = |n: i64| rate.from_frame(n);
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    let info = MediaInfo { duration: f(20000), video: vec![VideoStream { rate, duration: f(20000), width: 1920, height: 1080, frames: 20000, ..Default::default() }], ..Default::default() };
    p.media.insert(7, Arc::new(MediaItem { id: 7, name: "A.mov".into(), path: "/nowhere/A.mov".into(), info, offline: true, ..Default::default() }));
    let clip = |id: Id, at: i64| Arc::new(Clip { id, media: 7, name: format!("c{id}"), start: f(at), dur: f(1000), src_in: f(3000), ..Default::default() });
    let s = Sequence { name: "T".into(), width: 1920, height: 1080, rate, drop_frame: r.2, video: vec![Arc::new(Track { id: 1, kind: TrackKind::Video, clips: vec![clip(11, 1000), clip(12, 2000)], ..Default::default() })], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    p
}
/// What a number means: so many frames.
#[test]
fn a_number_is_as_many_frames_as_it_says() {
    let rows: &[(Rate, &str, i64)] = &[
        (P25, "12f", 12),
        (P25, "+12f", 12),
        (P25, "-12f", -12),
        (P25, "2s", 50),
        (P25, "-1.2s", -30),
        (P25, "1.5", 38),
        (P25, "-0.2", -5),
        (P25, "480ms", 12),
        (P25, "00:00:01:05", 30),
        (P25, "+00:00:01:05", 30),
        (P25, "-00:00:01:05", -30),
        (P25, "00:00:10:00", 250),
        (N24, "2s", 48),
        (N24, "00:00:01:00", 24),
        (N24, "-00:00:02:12", -60),
        (N24, "-7f", -7),
        (DF, "00:00:01;00", 30),
        (DF, "-00:00:01;00", -30),
        (DF, "00:00:59;29", 1799),
        (DF, "-00:00:10;10", -310),
        (DF, "-2s", -60),
        (DF, "17f", 17),
        (DF60, "00:00:01;00", 60),
        (DF60, "-00:00:05;30", -330),
        (DF60, "1s", 60),
    ];
    let ways: &[(&str, &str, &dyn Fn(&str) -> Value)] = &[
        ("move", "edit", &|d| json!({"op": "move", "clips": ["clip:12"], "dt": d})),
        ("nudge", "edit", &|d| json!({"op": "nudge", "clips": ["clip:12"], "dt": d})),
        ("slip", "trim", &|d| json!({"op": "slip", "clip": "clip:12", "delta": d})),
        ("roll", "trim", &|d| json!({"op": "roll", "edits": [{"clip": "clip:12", "edge": "head"}], "delta": d})),
        ("ripple", "trim", &|d| json!({"op": "ripple", "edits": [{"clip": "clip:12", "edge": "head"}], "delta": d})),
        ("resize", "trim", &|d| json!({"op": "resize", "edits": [{"clip": "clip:12", "edge": "tail"}], "delta": d})),
        ("length", "duration", &|d| json!({"op": "set", "clips": ["clip:12"], "by": d, "ripple": false})),
    ];
    let mut seen = 0;
    for (rate, text, want) in rows {
        let r = FrameRate::new(rate.0, rate.1);
        for (way, tool, args) in ways {
            let app = App::new(Engine::with(Document::new(project(*rate))));
            let held = app.project();
            app.call(&Ctx::none(), tool, args(text)).unwrap_or_else(|e| panic!("{rate:?} {way} {text}: {e:#}"));
            let p = app.project();
            let q = p.active().unwrap();
            let c = q.clip(12).unwrap();
            let (a, n, s) = (r.to_frame_round(c.start), r.to_frame_round(c.dur), r.to_frame_round(c.src_in));
            let expect = match *way {
                "move" | "nudge" => (2000 + want, 1000, 3000),
                "slip" => (2000, 1000, 3000 + want),
                "roll" => (2000 + want, 1000 - want, 3000 + want),
                "ripple" => (2000, 1000 - want, 3000 + want),
                _ => (2000, 1000 + want, 3000),
            };
            if *way == "ripple" && want.abs() >= 1000 || *way == "roll" && want.abs() >= 1000 || matches!(*way, "resize" | "length") && *want <= -1000 {
                continue;
            }
            assert_eq!((a, n, s), expect, "{rate:?} {way} {text}");
            assert!(validate::validate(&p).is_empty());
            if *p != *held {
                app.call(&Ctx::none(), "history", json!({"op": "undo"})).unwrap();
                assert_eq!(*app.project(), *held, "{way} {text}: one step");
            }
            seen += 1;
        }
    }
    assert!(rows.len() >= 25 && seen > 160, "{seen}");
    // what can be read in two ways, or not at all, is refused and changes nothing
    for text in ["1:05", "-1:05", "soon", "12 frames of it", "", "1:2:3:4:5", "00:00:01:99"] {
        for (way, tool, args) in ways {
            let app = App::new(Engine::with(Document::new(project(P25))));
            let held = app.project();
            assert!(app.call(&Ctx::none(), tool, args(text)).is_err(), "{way} {text}");
            assert_eq!(*app.project(), *held, "{way} {text}");
        }
    }
}
