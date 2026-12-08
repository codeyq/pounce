//! OpenFX plug-ins as commands (fx-openfx): found in the folders, added as effects whose parameters are Pounce's (set, keyed, undone), rendered
//! in the picture; a crash leaves the picture as it was, says why and blocks the plug-in; the overlay is drawn and the pen sets parameters in one
//! step of undo. The helper is this test program (`helper`); the plug-ins are those of crates/media/tests/ofx/plugins.m.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

#[path = "../../media/tests/ofx/bundle.rs"]
mod built;

/// Hosts the plug-ins when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
fn by(app: &Arc<App>, who: &str, tool: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json)
}
#[track_caller]
fn ok(app: &Arc<App>, tool: &str, a: Value) -> Value {
    by(app, "agent:t", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
#[track_caller]
fn no(app: &Arc<App>, tool: &str, a: Value, why: &str) {
    match by(app, "agent:t", tool, a.clone()) {
        Ok(o) => panic!("{tool} {a} was accepted: {o}"),
        Err(e) => assert!(format!("{e:#}").contains(why), "{tool} {a}: {e:#}"),
    }
}
/// What the plug-in `hears` heard, in the order in which it did.
fn heard_file() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ofx-heard-{}", std::process::id()))
}
/// What is blocked is blocked for the whole process: a test that has a plug-in blocked, by hand or by a crash, runs while no other one does.
static BLOCKS: std::sync::RwLock<()> = std::sync::RwLock::new(());
type Turn = std::sync::RwLockReadGuard<'static, ()>;
/// A timeline of 64×64 with a clip of bars, and the folder of the test plug-ins.
fn film() -> ((Home, Turn), Arc<App>, String) {
    let turn = BLOCKS.read().unwrap_or_else(|e| e.into_inner());
    let (home, app, clip) = film_of();
    ((home, turn), app, clip)
}
/// The same for a test in which something is blocked.
fn film_alone() -> ((Home, std::sync::RwLockWriteGuard<'static, ()>), Arc<App>, String) {
    let turn = BLOCKS.write().unwrap_or_else(|e| e.into_inner());
    let (home, app, clip) = film_of();
    ((home, turn), app, clip)
}
fn film_of() -> (Home, Arc<App>, String) {
    let exe = std::env::current_exe().unwrap();
    pn_media::ofx::set_helper(exe, &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1"), ("POUNCE_TEST_HEARD", heard_file().to_str().unwrap())]);
    let home = Home::new();
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let o = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 4}, "mode": "append"}));
    let clip = o["video"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    by(&app, "person", "openfx", json!({"op": "folders", "folders": [built::bundle().parent().unwrap()]})).unwrap();
    (home, app, clip)
}
fn pixel(app: &Arc<App>, at: f64, xy: [u32; 2]) -> ([f64; 3], Value) {
    let o = ok(app, "frame_get", json!({"op": "pixel", "at": at, "xy": xy}));
    fn walk(v: &Value) -> Option<[f64; 3]> {
        let f = |v: &Value| v.as_array().filter(|l| l.len() >= 3 && l.iter().all(Value::is_number)).map(|l| [0, 1, 2].map(|i| l[i].as_f64().unwrap()));
        f(v).or_else(|| match v {
            Value::Object(o) => o.get("rgb").and_then(f).or_else(|| o.values().find_map(walk)),
            Value::Array(l) => l.iter().find_map(walk),
            _ => None,
        })
    }
    (walk(o.get("pixels").unwrap_or(&o)).unwrap_or_else(|| panic!("{o}")), o)
}
fn near(a: [f64; 3], b: [f64; 3], d: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= d)
}
fn add(app: &Arc<App>, clip: &str, id: &str) -> String {
    let o = ok(app, "fx", json!({"op": "add", "target": clip, "type": format!("ofx:app.pounce.test.{id}")}));
    o["fx"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string()
}

#[test]
fn a_plug_in_is_an_effect_like_any_other() {
    let (_h, app, clip) = film();
    let l = ok(&app, "openfx", json!({"op": "list", "text": "pounce"}));
    let inv = l["plugins"].as_array().unwrap().iter().find(|p| p["id"] == "app.pounce.test.invert").cloned().unwrap_or_else(|| panic!("{l}"));
    assert_eq!((inv["usable"].as_bool(), inv["metal"].as_bool(), inv["effect"].as_str()), (Some(true), Some(true), Some("ofx:app.pounce.test.invert")), "{inv}");
    let (before, _) = pixel(&app, 1.0, [4, 32]);
    let fx = add(&app, &clip, "invert");
    // its table is that of any effect
    let listed = ok(&app, "fx", json!({"op": "list", "text": "invert"}));
    assert!(listed["openfx"].as_array().is_some_and(|l| l.iter().any(|x| x["type"] == "ofx:app.pounce.test.invert" && x["params"] == 2)), "{listed}");
    // and among the effects of every list (the browser, the inspector, nodes)
    let all = ok(&app, "schema_get", json!({"kind": "effects"}));
    assert!(all["video"].to_string().contains("ofx:app.pounce.test.invert"), "{all}");
    let (inverted, _) = pixel(&app, 1.0, [4, 32]);
    assert!(!near(inverted, before, 0.05), "{inverted:?} {before:?}");
    // nothing done is the picture as it was: the conversions there and back are exact
    ok(&app, "param_set", json!({"target": fx, "values": {"amount": 0}}));
    let (same, _) = pixel(&app, 1.0, [4, 32]);
    assert!(near(same, before, 0.004), "{same:?} {before:?}");
    // undone in one step
    ok(&app, "history", json!({"op": "undo"}));
    assert!(near(pixel(&app, 1.0, [4, 32]).0, inverted, 0.004));
    // keyed: none at the first frame, all at the last
    ok(&app, "param_set", json!({"target": fx, "values": {"amount": {"keys": [{"t": 0, "v": 0}, {"t": 2, "v": 1}]}}}));
    assert!(near(pixel(&app, 0.0, [4, 32]).0, before, 0.004));
    assert!(near(pixel(&app, 2.0, [4, 32]).0, inverted, 0.004));
    let o = ok(&app, "openfx", json!({"op": "state", "fx": fx}));
    assert!(o["helper"].as_u64().is_some_and(|p| p > 0), "{o}");
}
/// A folder of this test inside of the build folder.
fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ofx-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn values(app: &Arc<App>, clip: &str) -> Value {
    ok(app, "fx", json!({"op": "list", "target": clip}))["effects"][0]["video"][0]["values"].clone()
}
/// Waits for what comes by itself, ten seconds at the most.
#[track_caller]
fn comes(what: &str, mut is: impl FnMut() -> bool) {
    let t = std::time::Instant::now();
    while !is() {
        assert!(t.elapsed() < std::time::Duration::from_secs(10), "{what}");
        std::thread::sleep(std::time::Duration::from_millis(10))
    }
}
/// A still that is saved has the effect, also one inside of a compound; where the plug-in may not run nothing is saved, and the plug-in is named.
#[test]
fn a_still_has_its_effect_or_is_not_saved() {
    let (_h, app, clip) = film_alone();
    let dir = scratch("still");
    let save = |name: &str, more: Value| {
        let mut a = json!({"op": "frame", "at": ["1s"], "path": dir.join(name)});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        by(&app, "agent:t", "frame_save", a)
    };
    let red = |name: &str| pn_media::load_image(&dir.join(name)).unwrap().px[32 * 64 + 4][0];
    save("without.png", json!({})).unwrap();
    add(&app, &clip, "copy");
    let fx = add(&app, &clip, "invert");
    save("with.png", json!({})).unwrap();
    assert!((red("with.png") - red("without.png")).abs() > 0.2, "{} {}", red("with.png"), red("without.png"));
    ok(&app, "openfx", json!({"op": "block", "id": "app.pounce.test.copy"}));
    let refused = |r: Result<Value>, name: &str| {
        let e = format!("{:#}", r.err().unwrap_or_else(|| panic!("{name} was saved")));
        assert!(e.contains("app.pounce.test.copy is blocked") && !dir.join(name).exists(), "{name}: {e}")
    };
    refused(save("blocked.png", json!({})), "blocked.png");
    refused(save("sheet.png", json!({"op": "grid", "at": ["0s", "1s"]})), "sheet.png");
    refused(save("sheet.pdf", json!({"op": "contact_sheet", "count": 2, "at": null})), "sheet.pdf");
    refused(by(&app, "agent:t", "still", json!({"op": "grab", "clip": clip})), "grab");
    // inside of a compound as well
    ok(&app, "compound", json!({"op": "create", "clips": [clip], "name": "Inside"}));
    refused(save("inside.png", json!({})), "inside.png");
    // it is shown all the same, and says so
    let o = ok(&app, "frame_get", json!({"op": "frame", "at": ["1s"]}));
    assert!(o["warnings"].to_string().contains("app.pounce.test.copy is blocked"), "{o}");
    ok(&app, "openfx", json!({"op": "allow", "id": "app.pounce.test.copy"}));
    save("inside.png", json!({})).unwrap();
    assert!((red("inside.png") - red("with.png")).abs() < 0.01, "{fx}");
    std::fs::remove_dir_all(&dir).unwrap();
}
/// A plug-in hears of every change of its parameters. What it sets in answer is in the same step of undo, and after an undo everything is as the project has it.
#[test]
fn a_plug_in_hears_of_every_change_and_answers_in_the_same_step() {
    let (_h, app, clip) = film();
    let fx = add(&app, &clip, "hears");
    let heard = || std::fs::read_to_string(heard_file()).unwrap_or_default();
    // what it heard last of either
    let knows = || {
        let h = heard();
        let of = |n: char| h.split_whitespace().rev().find(|w| w.starts_with(n)).map(|w| w[2..].parse::<f64>().unwrap());
        (of('a'), of('b'))
    };
    pixel(&app, 1.0, [4, 32]);
    assert_eq!(heard(), "");
    // an agent's edit: the answer is there when the call is
    let o = ok(&app, "param_set", json!({"target": fx, "values": {"a": 3}}));
    assert_eq!(values(&app, &clip), json!({"a": 3, "b": 6}), "{o}");
    assert_eq!(heard(), "aU3 bP6 ");
    ok(&app, "history", json!({"op": "undo"}));
    assert_eq!(values(&app, &clip), json!({}));
    // (nothing is drawn, and it is heard of)
    comes("an undo is heard of", || knows() == (Some(0.0), Some(0.0)));
    assert_eq!(values(&app, &clip), json!({}), "an undo has no answer");
    let o = ok(&app, "history", json!({"op": "redo"}));
    assert_eq!(values(&app, &clip), json!({"a": 3, "b": 6}), "{o}");
    comes("a redo is heard of", || knows() == (Some(3.0), Some(6.0)));
    // a person's edit is seen at once, the answer follows into its step
    by(&app, "person", "param_set", json!({"target": fx, "values": {"a": 5}})).unwrap();
    comes("the answer to a person's edit", || values(&app, &clip) == json!({"a": 5, "b": 10}));
    by(&app, "person", "history", json!({"op": "undo"})).unwrap();
    assert_eq!(values(&app, &clip), json!({"a": 3, "b": 6}));
    // a drag in the Inspector: one step, with the answer to its end, also while pictures are drawn
    app.engine.doc.gesture_begin("Drag");
    for v in [10, 11, 12] {
        app.gesture_call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": fx, "values": {"a": v}})).unwrap();
        pixel(&app, 1.0, [4, 32]);
    }
    app.engine.doc.gesture_commit();
    comes("the answer to a drag", || values(&app, &clip) == json!({"a": 12, "b": 24}));
    comes("it knows what came of it", || knows() == (Some(12.0), Some(24.0)));
    by(&app, "person", "history", json!({"op": "undo"})).unwrap();
    assert_eq!(values(&app, &clip), json!({"a": 3, "b": 6}));
    // several steps of one command, a command that fails, a rehearsal
    ok(&app, "param_set", json!({"target": fx, "values": {"a": 7}, "dry_run": true}));
    assert_eq!(values(&app, &clip), json!({"a": 3, "b": 6}));
    ok(&app, "param_set", json!({"target": fx, "values": {"a": 1, "b": 9}}));
    assert_eq!(values(&app, &clip), json!({"a": 1, "b": 9}), "what the edit says stands");
    std::fs::remove_file(heard_file()).unwrap();
    let o = ok(&app, "openfx", json!({"op": "press", "fx": fx, "param": "zero"}));
    assert_eq!((values(&app, &clip), o["set"].as_array().map(Vec::len)), (json!({}), Some(2)), "{o}");
}
/// Plug-ins that work on whole numbers of 8 and 16 bits.
#[test]
fn whole_numbers_are_effects_too() {
    let (_h, app, clip) = film();
    let before = pixel(&app, 1.0, [4, 32]).0;
    let (top, bottom) = (pixel(&app, 1.0, [4, 4]).0, pixel(&app, 1.0, [4, 60]).0);
    for (id, step) in [("bytes", 0.006), ("shorts", 0.0015)] {
        let a = add(&app, &clip, id);
        let once = pixel(&app, 1.0, [4, 32]).0;
        assert!(!near(once, before, 0.05), "{id} {once:?}");
        // turned over twice it is what it was, as far as its numbers go
        let b = add(&app, &clip, id);
        for (xy, was) in [([4, 32], before), ([4, 4], top), ([4, 60], bottom)] {
            let twice = pixel(&app, 1.0, xy).0;
            assert!(near(twice, was, step), "{id} {twice:?} {was:?}")
        }
        ok(&app, "fx", json!({"op": "remove", "fxs": [a, b]}));
    }
}
/// A generator of a plug-in is a clip like those of Pounce, a transition stands on a cut; what may not run is named by the check before a render.
#[test]
fn generators_and_transitions_of_plug_ins() {
    let (_h, app, clip) = film_alone();
    let o = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "ofx:app.pounce.test.makes", "duration": 4}, "mode": "append"}));
    let made = o["video"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    assert!(near(pixel(&app, 5.0, [32, 32]).0, [0.5, 0.25, 0.125], 0.01), "{:?}", pixel(&app, 5.0, [32, 32]));
    ok(&app, "param_set", json!({"target": made.replace("clip", "generator"), "values": {"colour": [0.1, 0.6, 0.2, 1.0]}}));
    assert!(near(pixel(&app, 5.0, [32, 32]).0, [0.1, 0.6, 0.2], 0.01), "{:?}", pixel(&app, 5.0, [32, 32]));
    // its button
    ok(&app, "openfx", json!({"op": "press", "fx": made.replace("clip", "generator"), "param": "grey"}));
    assert!(near(pixel(&app, 5.0, [32, 32]).0, [0.5, 0.5, 0.5], 0.01), "{:?}", pixel(&app, 5.0, [32, 32]));
    ok(&app, "history", json!({"op": "undo"}));
    assert!(near(pixel(&app, 5.0, [32, 32]).0, [0.1, 0.6, 0.2], 0.01), "{:?}", pixel(&app, 5.0, [32, 32]));
    // among the generators and transitions of every list
    let l = ok(&app, "schema_get", json!({"kind": "generators"})).to_string();
    assert!(l.contains("ofx:app.pounce.test.makes") && !l.contains("ofx:app.pounce.test.wipe"), "{l}");
    let l = ok(&app, "transition", json!({"op": "list", "text": "wipe"})).to_string();
    assert!(l.contains("ofx:app.pounce.test.wipe"), "{l}");
    // from the bars to the colour, from left to right: half way at the cut
    let cut = format!("{made}.head");
    ok(&app, "transition", json!({"op": "set", "edits": [cut], "type": "ofx:app.pounce.test.wipe", "dur": "20f", "values": {"ease": "linear"}}));
    let bars = pixel(&app, 1.0, [60, 32]).0;
    let (left, right) = (pixel(&app, 4.0, [4, 32]).0, pixel(&app, 4.0, [60, 32]).0);
    assert!(near(left, [0.1, 0.6, 0.2], 0.01) && near(right, bars, 0.01), "{left:?} {right:?} {bars:?}");
    ok(&app, "param_set", json!({"target": made.replace("clip", "transition") + ".head", "values": {"reverse": true}}));
    let (left, right) = (pixel(&app, 4.0, [4, 32]).0, pixel(&app, 4.0, [60, 32]).0);
    assert!(near(right, [0.1, 0.6, 0.2], 0.01) && !near(left, [0.1, 0.6, 0.2], 0.1), "{left:?} {right:?}");
    // the kind of either is changed as that of any other
    ok(&app, "param_set", json!({"target": made, "values": {"generator": "solid"}}));
    ok(&app, "param_set", json!({"target": made, "values": {"generator": "ofx:app.pounce.test.makes"}}));
    let _ = clip;
    // the quick check before a render names what may not run, where the render shows it
    let check = |from: &str, to: &str| {
        let j = ok(&app, "render", json!({"op": "add", "start": false, "path": scratch("check").join("s.png"), "from": from, "to": to, "settings": {"kind": "image_sequence", "image_format": "png8"}}));
        ok(&app, "render", json!({"op": "check", "job": j["job"]})).to_string()
    };
    assert!(!check("0f", "199f").contains("app.pounce.test."), "{}", check("0f", "199f"));
    for id in ["makes", "wipe"] {
        ok(&app, "openfx", json!({"op": "block", "id": format!("app.pounce.test.{id}"), "why": "by hand"}));
    }
    let c = check("0f", "199f");
    assert!(c.contains("the plug-in app.pounce.test.makes is blocked: by hand") && c.contains("the plug-in app.pounce.test.wipe is blocked") && c.contains("\"ok\":false"), "{c}");
    // a transition that may not run is a dissolve, and says so
    let o = pixel(&app, 4.0, [4, 32]).1;
    assert!(o["warnings"].to_string().contains("app.pounce.test.wipe is blocked"), "{o}");
    for id in ["makes", "wipe"] {
        ok(&app, "openfx", json!({"op": "allow", "id": format!("app.pounce.test.{id}")}));
    }
    // one that is not on this Mac is named too
    let mut p = (*app.engine.doc.snapshot()).clone();
    let sid = p.active_sequence;
    let id: u64 = clip.trim_start_matches("clip:").parse().unwrap();
    let fx = p.new_id();
    p.clip_mut(sid, id).unwrap().fx.push(pn_model::Effect::new(fx, "ofx:org.elsewhere.glow"));
    app.engine.doc.reset(p);
    let c = check("0f", "50f");
    assert!(c.contains("the plug-in org.elsewhere.glow is not on this Mac"), "{c}");
    assert!(!check("110f", "199f").contains("org.elsewhere.glow"), "a part without it is rendered");
    std::fs::remove_dir_all(scratch("check")).unwrap();
}
/// A filter with a second picture: a medium of the project, beside the picture of its clip.
#[test]
fn a_filter_takes_a_second_picture() {
    let (_h, app, clip) = film();
    let dir = scratch("second");
    // the left half is white, the right half is half
    let px = (0..64 * 64).map(|i| if i % 64 < 32 { [1.0; 4] } else { [0.5, 0.5, 0.5, 1.0] }).collect();
    pn_media::save_image(&dir.join("half.png"), &pn_media::Image { w: 64, h: 64, px, color_space: "rec709".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let m = ok(&app, "media_import", json!({"paths": [dir.join("half.png")]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let (a, b) = (pixel(&app, 1.0, [4, 32]).0, pixel(&app, 1.0, [60, 32]).0);
    let fx = add(&app, &clip, "second");
    // without one it is not drawn, and says what it needs
    let (same, o) = pixel(&app, 1.0, [4, 32]);
    assert!(near(same, a, 0.004) && o["warnings"].to_string().contains("no second picture here (Matte)"), "{o}");
    no(&app, "frame_save", json!({"op": "frame", "at": ["1s"], "path": dir.join("s.png")}), "no second picture");
    for (said, why) in [("media:99999", "not in this project"), ("/Users/x/y.png", "is no media item")] {
        no(&app, "param_set", json!({"target": fx, "values": {"media": said}}), why)
    }
    ok(&app, "param_set", json!({"target": fx, "values": {"media": m}}));
    let (l, o) = pixel(&app, 1.0, [4, 32]);
    let r = pixel(&app, 1.0, [60, 32]).0;
    assert!(near(l, a, 0.01) && near(r, b.map(|v| v * 0.5), 0.01), "{l:?} {a:?} {r:?} {b:?} {o}");
    // it counts as used
    no(&app, "media_set", json!({"op": "remove", "ids": [m]}), "used");
    std::fs::remove_dir_all(&dir).unwrap();
}
#[test]
fn a_crash_leaves_the_picture_says_why_and_blocks() {
    let (_h, app, clip) = film_alone();
    let (before, _) = pixel(&app, 1.0, [4, 32]);
    add(&app, &clip, "crash");
    let (after, o) = pixel(&app, 1.0, [4, 32]);
    assert!(near(after, before, 0.004), "{after:?} {before:?}");
    let w = o["warnings"].to_string();
    assert!(w.contains("crashed") && w.contains("blocked"), "{o}");
    let s = ok(&app, "openfx", json!({"op": "state"}));
    assert!(s["blocked"].as_array().unwrap().iter().any(|b| b["id"] == "app.pounce.test.crash"), "{s}");
    no(&app, "fx", json!({"op": "add", "target": clip, "type": "ofx:app.pounce.test.crash"}), "is blocked");
    ok(&app, "openfx", json!({"op": "allow", "id": "ofx:app.pounce.test.crash"}));
    no(&app, "openfx", json!({"op": "allow", "id": "ofx:app.pounce.test.crash"}), "not blocked");
}
#[test]
fn the_overlay_is_drawn_and_the_pen_sets_in_one_step() {
    let (_h, app, clip) = film();
    let fx = add(&app, &clip, "overlay");
    let o = ok(&app, "openfx", json!({"op": "overlay", "fx": fx}));
    // the cross at (16, 16) of OpenFX is at (16, 48) of the frame, which counts from the top
    assert_eq!(o["prims"][0]["points"], json!([[12.0, 48.0], [20.0, 48.0], [16.0, 52.0], [16.0, 44.0]]), "{o}");
    let pen = |phase: &str, xy: [f64; 2]| by(&app, "person", "openfx", json!({"op": "pen", "fx": fx, "phase": phase, "xy": xy})).unwrap();
    assert_eq!(pen("down", [16.0, 47.0])["taken"], true);
    pen("move", [24.0, 40.0]);
    let up = pen("up", [30.0, 20.0]);
    assert_eq!(up["set"], json!(["centre"]), "{up}");
    let v = ok(&app, "fx", json!({"op": "list", "target": clip}));
    assert_eq!(v["effects"][0]["video"][0]["values"]["centre"], json!([30, 44]), "{v}");
    // a person's stroke is one step
    by(&app, "person", "history", json!({"op": "undo"})).unwrap();
    let v = ok(&app, "fx", json!({"op": "list", "target": clip}));
    // (back at its default, which the list leaves out)
    assert_eq!(v["effects"][0]["video"][0]["values"], json!({}), "{v}");
    no(&app, "openfx", json!({"op": "pen", "fx": fx, "phase": "sideways", "xy": [1, 1]}), "Use one of: down, move, up");
    // its button puts the cross back
    by(&app, "person", "openfx", json!({"op": "pen", "fx": fx, "phase": "down", "xy": [16.0, 48.0]})).unwrap();
    by(&app, "person", "openfx", json!({"op": "pen", "fx": fx, "phase": "up", "xy": [40.0, 40.0]})).unwrap();
    let v = ok(&app, "fx", json!({"op": "list", "target": clip}));
    assert_eq!(v["effects"][0]["video"][0]["values"]["centre"], json!([40, 24]), "{v}");
    let o = ok(&app, "openfx", json!({"op": "press", "fx": fx, "param": "home"}));
    assert_eq!(o["set"], json!(["centre"]), "{o}");
    let v = ok(&app, "fx", json!({"op": "list", "target": clip}));
    assert_eq!(v["effects"][0]["video"][0]["values"], json!({}), "{v}");
    no(&app, "openfx", json!({"op": "press", "fx": fx, "param": "size"}), "its buttons: home");
}
#[test]
fn what_cannot_be_is_said() {
    let (_h, app, clip) = film();
    no(&app, "fx", json!({"op": "add", "target": clip, "type": "ofx:app.pounce.test.nothing"}), "no OpenFX plug-in app.pounce.test.nothing");
    no(&app, "fx", json!({"op": "add", "target": clip, "type": "ofx:app.pounce.test.third"}), "third picture (Shadow)");
    no(&app, "fx", json!({"op": "add", "target": clip, "type": "ofx:app.pounce.test.paints"}), "it says OfxImageEffectContextPaint");
    no(&app, "fx", json!({"op": "add", "target": clip, "type": "ofx:app.pounce.test.makes"}), "it is no filter, it is a generator");
    no(&app, "transition", json!({"op": "set", "edits": [format!("{clip}.head")], "type": "ofx:app.pounce.test.makes"}), "it is no transition, it is a generator");
    no(&app, "place", json!({"source": {"kind": "generator", "generator": "ofx:app.pounce.test.invert", "duration": 4}, "mode": "append"}), "it is no generator, it is a filter");
    let fx = add(&app, &clip, "invert");
    no(&app, "openfx", json!({"op": "overlay", "fx": fx}), "draws nothing over the viewer");
    no(&app, "openfx", json!({"op": "folders", "folders": ["relative/path"]}), "no absolute path");
    // what is not there is named
    no(&app, "openfx", json!({"op": "overlay", "fx": "fx:99999"}), "fx:99999");
    no(&app, "openfx", json!({"op": "look", "id": "ofx:nothing.at.all"}), "nothing.at.all");
    no(&app, "openfx", json!({"op": "allow", "id": "ofx:nothing.at.all"}), "nothing.at.all");
}
#[test]
fn the_plug_in_works_in_the_space_it_asked_for() {
    let (_h, app, clip) = film();
    // mid grey as a swatch says it (sRGB), after the bars
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4, "params": {"color": [0.46135, 0.46135, 0.46135, 1.0]}}, "mode": "append"}));
    let (grey, _) = pixel(&app, 5.0, [32, 32]);
    let (before, _) = pixel(&app, 1.0, [4, 60]);
    let fx = add(&app, &clip, "colour");
    // there in ACEScct and back: nothing changed
    let (same, o) = pixel(&app, 1.0, [4, 60]);
    assert!(near(same, before, 0.004), "{same:?} {before:?} {o}");
    // 0.4135884 of ACEScct is 0.18 of light: what is shown is mid grey
    ok(&app, "param_set", json!({"target": fx, "values": {"mode": "grey"}}));
    let (mid, _) = pixel(&app, 1.0, [4, 60]);
    assert!(near(mid, grey, 0.006), "{mid:?} {grey:?}");
    let s = ok(&app, "openfx", json!({"op": "state", "fx": fx}));
    assert_eq!(s["plugin"]["colour_management"], true, "{s}");
}
/// What a plug-in that copies costs in a frame of 4K (Metal), measured as frame_get renders it, against the same frame with the effect off; the
/// two are taken by turns, each at another frame. Run by hand: `--ignored --nocapture`, the load beside it.
#[test]
#[ignore]
fn a_pass_through_at_4k_costs() {
    let (_h, app, _) = film();
    ok(&app, "timeline", json!({"op": "create", "name": "4K", "rate": "25", "size": [3840, 2160]}));
    let o = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 8}, "mode": "append"}));
    let clip = o["video"][0].as_str().unwrap().to_string();
    let fx = add(&app, &clip, "copy");
    let mut t = [vec![], vec![]];
    for n in 0..12 {
        for (k, op) in ["enable", "disable"].iter().enumerate() {
            ok(&app, "fx", json!({"op": op, "fx": fx}));
            let at = 0.04 * (2 * n + k) as f64 + 0.5;
            let s = std::time::Instant::now();
            pixel(&app, at, [100, 100]);
            if n > 1 {
                t[k].push(s.elapsed().as_secs_f64() * 1000.0)
            }
        }
    }
    let load = std::process::Command::new("uptime").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    for (k, name) in ["with the plug-in", "without it"].iter().enumerate() {
        let mut v = t[k].clone();
        v.sort_by(f64::total_cmp);
        eprintln!("4K frame {name}: median {:.1} ms, min {:.1}, max {:.1} ({load})", v[v.len() / 2], v[0], v[v.len() - 1]);
    }
}
/// What a picture is called by the caches changes with whether its plug-in may run: one that was kept without the effect is not shown when it is allowed again.
#[test]
fn what_is_kept_follows_the_block() {
    let (_h, app, clip) = film_alone();
    let before = pixel(&app, 1.0, [0, 63]).0;
    add(&app, &clip, "params");
    let name = |app: &Arc<App>| {
        let q = app.engine.active().unwrap();
        let p = app.engine.doc.snapshot();
        format!("{:?}", pn_render::Plan::build(&p, &q, Time::from_secs(1.0), &pn_render::RenderOpts::new(64, 64)).identity().ok())
    };
    let (drawn, runs) = (pixel(&app, 1.0, [0, 63]).0, name(&app));
    ok(&app, "openfx", json!({"op": "block", "id": "app.pounce.test.params", "why": "by hand"}));
    let (shown, blocked) = (pixel(&app, 1.0, [0, 63]).0, name(&app));
    ok(&app, "openfx", json!({"op": "allow", "id": "app.pounce.test.params"}));
    let (again, allowed) = (pixel(&app, 1.0, [0, 63]).0, name(&app));
    assert!(near(shown, before, 0.004) && near(again, drawn, 0.004) && !near(drawn, before, 0.05), "{before:?} {drawn:?} {shown:?} {again:?}");
    assert!(runs != "None" && runs != blocked && runs == allowed, "{runs}\n{blocked}\n{allowed}");
}
/// A film is not delivered without an effect that it has: a render whose plug-in crashes, or is blocked, fails and names it.
#[test]
fn a_render_does_not_leave_a_plug_in_out() {
    let (_h, app, clip) = film_alone();
    pn_media::ofx::allow("app.pounce.test.crash");
    add(&app, &clip, "crash");
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ofx-render-{}", std::process::id()));
    let render = |name: &str| -> String {
        let to = out.join(name).join("s.png");
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        // (pictures one by one: no encoder)
        match by(&app, "agent:t", "render", json!({"op": "add", "path": to, "from": "3f", "to": "6f", "settings": {"kind": "image_sequence", "image_format": "png8"}})) {
            Err(e) => format!("refused: {e:#}"),
            Ok(j) => ok(&app, "job", json!({"op": "wait", "job": j["job"], "timeout": 25})).to_string(),
        }
    };
    // it crashes in the middle of the render
    let crashed = render("crashes");
    assert!(!crashed.contains("\"state\":\"done\"") && crashed.contains("app.pounce.test.crash"), "{crashed}");
    // and is blocked from then on
    let blocked = render("blocked");
    assert!(!blocked.contains("\"state\":\"done\"") && blocked.contains("app.pounce.test.crash"), "{blocked}");
    // the check before a render names it
    let check = ok(&app, "render", json!({"op": "check", "job": "job:0"})).to_string();
    assert!(check.contains("the plug-in app.pounce.test.crash is blocked"), "{check}");
    std::fs::remove_dir_all(&out).unwrap();
    pn_media::ofx::allow("app.pounce.test.crash");
}
