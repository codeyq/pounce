//! G-96: a timeline whose rate and size nobody chose takes them from the first footage that is placed, also the second and the third timeline.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn call(app: &App, tool: &str, a: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()))
        .unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
        .json
}
/// Two recordings (59.94 and 23.976), a still; a first timeline of 59.94 with a clip.
fn app() -> (Arc<App>, [Id; 3]) {
    let app = App::new(Engine::new());
    let ids = app
        .engine
        .doc
        .edit("media", "", |p| {
            let mut add = |name: &str, rate: FrameRate, (w, h): (u32, u32), still: bool| {
                let mut m = MediaItem { name: name.into(), ..Default::default() };
                let frames = if still { 1 } else { 240 };
                let codec = if still { "image" } else { "hevc" }.into();
                let video =
                    VideoStream { codec, rate, width: w, height: h, frames, duration: rate.from_frame(frames), ..Default::default() };
                m.info.duration = video.duration;
                m.info.video = vec![video];
                p.add_media(m)
            };
            let ids = [
                add("a", FrameRate::new(60000, 1001), (3840, 2160), false),
                add("b", FrameRate::new(24000, 1001), (1920, 1080), false),
                add("c", FrameRate::new(25, 1), (800, 600), true),
            ];
            (p.default_rate, p.default_w, p.default_h) = (FrameRate::new(60000, 1001), 3840, 2160);
            Ok(ids)
        })
        .unwrap();
    place(&app, ids[0], "append");
    (app, ids)
}
fn place(app: &App, m: Id, mode: &str) -> Value {
    let mut a = json!({"source": format!("media:{m}"), "mode": mode});
    if mode != "append" {
        a["at"] = json!("0s")
    }
    call(app, "place", a)
}
fn format(app: &App) -> (String, u32, u32, bool) {
    let s = app.project().active().unwrap().clone();
    (s.rate.to_string(), s.width, s.height, s.drop_frame)
}

#[test]
fn a_second_timeline_takes_the_rate_of_its_first_clip() {
    let (app, [_, b, still]) = app();
    assert_eq!(format(&app), ("59.94".into(), 3840, 2160, true));
    for mode in ["append", "insert", "overwrite"] {
        call(&app, "timeline", json!({"op": "create", "name": mode}));
        assert_eq!(format(&app), ("59.94".into(), 3840, 2160, true), "the default until something is in it");
        let steps = app.engine.doc.history().len();
        place(&app, b, mode);
        assert_eq!(format(&app), ("23.976".into(), 1920, 1080, false), "{mode}");
        let p = app.project();
        let c = p.active().unwrap().video.iter().flat_map(|t| &t.clips).next().unwrap().clone();
        assert!(c.start == Time::ZERO && c.dur == FrameRate::new(24000, 1001).from_frame(240), "{:?}", (c.start, c.dur));
        assert!(validate::validate(&p).is_empty());
        assert_eq!(app.engine.doc.history().len(), steps + 1, "one step");
        call(&app, "history", json!({"op": "undo"}));
        assert_eq!(format(&app), ("59.94".into(), 3840, 2160, true));
        call(&app, "history", json!({"op": "redo"}));
        // it was decided
        let seq = app.project().active_sequence;
        call(&app, "edit", json!({"op": "delete", "clips": "all"}));
        place(&app, still, "append");
        assert_eq!((format(&app).0, app.project().active_sequence), ("23.976".into(), seq));
    }
}
#[test]
fn what_was_chosen_stays() {
    let (app, [a, b, still]) = app();
    // with words
    call(&app, "timeline", json!({"op": "create", "name": "r", "rate": "59.94"}));
    place(&app, b, "append");
    assert_eq!(format(&app).0, "59.94");
    // afterwards
    for set in [json!({"timeline_rate": "59.94"}), json!({"timeline_size": [3840, 2160]})] {
        call(&app, "timeline", json!({"op": "create", "name": "s"}));
        call(&app, "project_settings", json!({"op": "set", "values": set}));
        place(&app, b, "append");
        assert_eq!(format(&app), ("59.94".into(), 3840, 2160, true), "{set}");
    }
    for v in [json!({"rate": "59.94"}), json!({"size": [3840, 2160]})] {
        call(&app, "timeline", json!({"op": "create", "name": "p"}));
        let id = app.project().active_sequence;
        call(&app, "param_set", json!({"target": format!("timeline:{id}"), "values": v}));
        place(&app, b, "append");
        assert_eq!(format(&app), ("59.94".into(), 3840, 2160, true), "{v}");
    }
    // something that has no rate of its own decides nothing; what is in it stays
    call(&app, "timeline", json!({"op": "create", "name": "t"}));
    place(&app, still, "append");
    place(&app, b, "append");
    assert_eq!(format(&app).0, "59.94");
    // the rate of new timelines was chosen for the project
    call(&app, "project_settings", json!({"op": "set", "values": {"rate": "30"}}));
    call(&app, "timeline", json!({"op": "create", "name": "u"}));
    place(&app, a, "append");
    assert_eq!(format(&app).0, "30");
}
#[test]
fn it_is_remembered_in_the_file() {
    let (app, [_, b, _]) = app();
    call(&app, "timeline", json!({"op": "create", "name": "u"}));
    let text = serialize::project_bytes(&app.project(), None).unwrap();
    let p = serialize::project_from_str(&text, None).unwrap();
    assert!(p.active().unwrap().auto && p.foreign.notes.is_empty());
    app.engine.doc.reset(p);
    place(&app, b, "append");
    assert_eq!(format(&app).0, "23.976");
    assert!(!serialize::project_bytes(&app.project(), None).unwrap().contains("\"auto\""));
}
