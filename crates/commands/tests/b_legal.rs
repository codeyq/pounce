//! color-broadcast-safe through the commands: color_manage op=set values.broadcast_safe and broadcast_show, the same as parameters of the project, one step
//! of undo, what is not a range said with what is; a frame of the timeline comes out inside of the range.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn app() -> Arc<App> {
    App::new(Engine::with(Document::new(Project::default())))
}
fn run(a: &App, tool: &str, v: Value) -> pn_base::Result<Value> {
    pn_gpu::autorelease(|| a.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, v)).map(|o| o.json)
}
fn call(a: &App, tool: &str, v: Value) -> Value {
    run(a, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
}

#[test]
fn broadcast_safe_is_set_read_and_undone_in_one_step() {
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let before = a.project().color.clone();
    call(&a, "color_manage", json!({"op": "set", "values": {"broadcast_safe": "preferred", "broadcast_show": true}}));
    let c = a.project().color.clone();
    assert_eq!((c.broadcast_safe.as_str(), c.broadcast_show), ("preferred", true));
    let g = call(&a, "param_get", json!({"target": "project", "params": ["broadcast_safe", "broadcast_show"]}));
    let value = |id: &str| g["params"].as_array().unwrap().iter().find(|x| x["id"] == id).map(|x| x["value"].clone()).unwrap_or_default();
    assert_eq!((value("broadcast_safe"), value("broadcast_show")), (json!("preferred"), json!(true)), "{g}");
    call(&a, "history", json!({"op": "undo"}));
    assert_eq!(a.project().color, before, "one step");
    // the same as a parameter of the project (the Inspector)
    call(&a, "param_set", json!({"target": "project", "values": {"broadcast_safe": "nominal"}}));
    assert_eq!(a.project().color.broadcast_safe, "nominal");
    call(&a, "param_set", json!({"target": "project", "values": {"broadcast_safe": "none"}}));
    assert_eq!(a.project().color.broadcast_safe, "");
    let e = format!("{:#}", run(&a, "color_manage", json!({"op": "set", "values": {"broadcast_safe": "loud"}})).unwrap_err());
    assert!(e.contains("none|nominal|preferred"), "{e}");
    let e = format!("{:#}", run(&a, "color_manage", json!({"op": "set", "values": {"broadcast_show": "yes"}})).unwrap_err());
    assert!(e.contains("true or false"), "{e}");
}

/// A generator of bars of 100 % and a ramp beyond white on a timeline of BT.709: frame_get gives no pixel outside of 0 to 100 % with the range on.
#[test]
fn a_frame_of_the_timeline_is_legal() {
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [256, 64]}));
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "rec2020", "drt": "none"}}));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-legal").join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("chart.exr");
    let px = (0..256 * 64).map(|i| { let x = (i % 256) as f32 / 255.0; let k = i / 256 / 16; match k { 0 => [x * 1.5, x * 1.5, x * 1.5, 1.0], 1 => [x * 1.4, 0.0, 0.0, 1.0], 2 => [0.0, x * 1.2, x * 1.3, 1.0], _ => [x * 1.1, x * 0.3 - 0.2, 1.2 - x, 1.0] } }).collect();
    pn_media::save_image(&f, &pn_media::Image { w: 256, h: 64, px, color_space: "rec2020".into() }, pn_media::ImageFormat::Exr, 1.0).unwrap();
    let m = call(&a, "media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    call(&a, "media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec2020"}}));
    call(&a, "place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}));
    let shot = |a: &App| -> pn_media::Image {
        let out = dir.join(format!("f{}.exr", a.project().color.broadcast_safe));
        call(a, "frame_save", json!({"op": "frame", "at": "0.2", "path": out, "overwrite": true}));
        pn_media::load_image(&out).unwrap()
    };
    let free = shot(&a);
    assert!(free.px.iter().any(|p| p[..3].iter().any(|v| *v > 1.01 || *v < -0.01)), "the chart has something outside");
    call(&a, "color_manage", json!({"op": "set", "values": {"broadcast_safe": "nominal"}}));
    let safe = shot(&a);
    for (n, (x, y)) in free.px.iter().zip(&safe.px).enumerate() {
        assert!(y[..3].iter().all(|v| *v >= -1e-3 && *v <= 1.0 + 1e-3), "pixel {n}: {x:?} is {y:?}");
        if x[..3].iter().all(|v| *v >= 0.0 && *v <= 1.0) {
            assert!((0..3).all(|c| (x[c] - y[c]).abs() < 1e-3), "pixel {n} was inside: {x:?} is {y:?}");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
