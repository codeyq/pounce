//! What is found and mended by the window: the buttons of the effects that go by what is found in a recording, stamps and corners by clicks in the viewer, a graphic
//! that is dropped, the sky as a window of a grade, the settings of larger pictures.
use looked::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_views::Obj;
use pn_views::desk::pick::{Aim, Place};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

mod looked;

const W: u32 = 480;
const H: u32 = 270;
fn call(t: &T, tool: &str, a: Value) -> Value {
    t.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// A take of a sky over a land with a texture that moves; frame 3 has a mark.
fn take(t: &mut T, name: &str) -> (std::path::PathBuf, Id) {
    let dir = std::env::temp_dir().join(format!("pn-views-v3-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..10 {
        let px = (0..W * H).map(|k| {
            let (x, y) = ((k % W) as f32, (k / W) as f32);
            let a = x + 2.0 * i as f32;
            if i == 3 && (x - 240.0).hypot(y - 200.0) < 8.0 {
                return [1.0, 0.0, 1.0, 1.0];
            }
            if y < 110.0 + 12.0 * (a * 0.03).sin() {
                return [0.35, 0.55, 0.9, 1.0];
            }
            let v = 0.3 + 0.12 * (a * 0.41).sin() * (y * 0.37).cos() + 0.1 * (a * 0.113 + y * 0.17).sin() + 0.05 * (a * 0.9).sin();
            [v * 0.8, v, v * 0.5, 1.0]
        });
        let img = pn_media::Image { w: W, h: H, px: px.collect(), color_space: "srgb".into() };
        pn_media::save_image(&dir.join(format!("s_{i:04}.png")), &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    let m = call(t, "media_import", json!({"paths": [dir.join("s_0000.png")], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].clone();
    let c = call(t, "place", json!({"source": {"media": m}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    t.frames(4);
    (dir, c)
}
fn until(t: &mut T, what: &str, mut f: impl FnMut(&mut T) -> bool) {
    let hang = Instant::now();
    while !f(t) {
        t.frames(2);
        std::thread::sleep(Duration::from_millis(10));
        assert!(hang.elapsed() < Duration::from_secs(120), "{what}")
    }
}
fn clip(t: &T, c: Id) -> ClipRef {
    t.sh.s.app.engine.doc.snapshot().active().unwrap().clip(c).unwrap().clone()
}
fn steps(t: &T) -> usize {
    t.sh.s.app.engine.doc.history().len()
}
fn button(t: &T, words: &str) -> Option<String> {
    t.hl.tree().nodes.iter().find(|n| n.label.starts_with(words)).map(|n| n.path.clone())
}
/// An effect on the clip, its section of the Inspector open.
fn with(t: &mut T, c: Id, kind: &str, v: Value) -> Id {
    call(t, "fx", json!({"op": "clear", "target": format!("clip:{c}")}));
    let f: Id = call(t, "fx", json!({"op": "add", "target": format!("clip:{c}"), "type": kind, "values": v}))["fx"][0].as_str().unwrap()[3..].parse().unwrap();
    t.sh.s.place_playhead(Time::from_secs(0.12), false);
    t.select(Obj::Clip(c));
    t.frames(3);
    for k in pn_views::inspector::grid::known(&mut t.hl.ui) {
        t.hl.ui.persist.set_bool(&format!("section/{k}"), true)
    }
    t.frames(3);
    f
}
fn press(t: &mut T, words: &str) {
    let path = button(t, words).unwrap_or_else(|| panic!("no button '{words}'"));
    t.reveal(&path);
    t.go(&format!("click {path}"));
}
/// Every effect that wants something found has the button for it, and no other one has.
#[test]
fn what_is_wanted_has_its_button() {
    let mut t = T::with(1600.0, |_, _| {});
    let (dir, c) = take(&mut t, "buttons");
    let all = ["Find the sky", "Find the faces", "Guess the form", "Find them", "Find dead pixels", "Stamp marks", "Follow a surface", "Replace this frame"];
    for (kind, v, words) in [
        ("sky", json!({}), Some("Find the sky")),
        ("face", json!({}), Some("Find the faces")),
        ("relight", json!({}), Some("Guess the form")),
        ("remove", json!({}), None),
        ("remove", json!({"what": "people"}), Some("Find them")),
        ("dead_pixels", json!({}), Some("Find dead pixels")),
        ("dust", json!({}), Some("Stamp marks")),
        ("surface", json!({}), Some("Follow a surface")),
        ("repair_frame", json!({}), Some("Replace this frame")),
        ("patch", json!({}), None),
    ] {
        with(&mut t, c, kind, v);
        for w in all {
            assert_eq!(button(&t, w).is_some(), words == Some(w), "{kind}: {w}");
        }
    }
    // the sky is found behind the window: the picture changes, nothing of the project does
    let p = t.sh.s.app.engine.doc.snapshot();
    let k = clip(&t, c);
    let file = pn_render::mattes::place(&pn_render::mattes::piece(&pn_vision::mask::sky(), 0), p.media.get(&k.media).unwrap(), k.stream);
    let _ = std::fs::remove_file(&file);
    with(&mut t, c, "sky", json!({"top": [1, 0, 0, 1], "horizon": [1, 0, 0, 1], "clouds": 0, "relight": 0}));
    let (n, before) = (steps(&t), t.picture());
    press(&mut t, "Find the sky");
    until(&mut t, "it is found", |_| file.is_file());
    until(&mut t, "it is seen", |t| points(&before, &t.picture(), 8) > 3000);
    assert_eq!(steps(&t), n);
    // a frame is replaced: one step
    with(&mut t, c, "repair_frame", json!({}));
    let n = steps(&t);
    press(&mut t, "Replace this frame");
    t.frames(3);
    assert!(steps(&t) == n + 1 && clip(&t, c).fx[0].params.any_animated());
    let _ = std::fs::remove_dir_all(dir);
}
/// Marks are clicked away in the viewer, a click with Shift takes a stamp back; each one step; Esc ends it.
#[test]
fn marks_are_stamped_by_clicks() {
    let mut t = T::with(1600.0, |_, _| {});
    let (dir, c) = take(&mut t, "stamp");
    let f = with(&mut t, c, "dust", json!({"find": false}));
    press(&mut t, "Stamp marks");
    assert_eq!(t.sh.s.pick.aim, Some(Aim::Stamp(f)));
    let n = steps(&t);
    let click = |t: &mut T, at: [f32; 2], shift: bool| {
        t.sh.s.pick.place = Some(Place { aim: Aim::Stamp(f), at: pn_ui::prelude::vec2(at[0], at[1]), shift });
        t.frames(2)
    };
    click(&mut t, [0.5, 200.0 / 270.0], false);
    assert_eq!(steps(&t), n + 1);
    let stamps = |t: &T| serde_json::from_str::<Vec<Vec<f64>>>(clip(t, c).fx[0].params.text("stamps")).unwrap_or_default();
    assert!(stamps(&t).len() == 1 && stamps(&t)[0][0] == 3.0, "{:?}", stamps(&t));
    // it is still there for the next one
    assert_eq!(t.sh.s.pick.aim, Some(Aim::Stamp(f)));
    click(&mut t, [0.2, 0.8], false);
    click(&mut t, [0.5, 200.0 / 270.0], true);
    assert!(stamps(&t).len() == 1 && steps(&t) == n + 3 && (stamps(&t)[0][1] - 0.2).abs() < 0.01, "{:?}", stamps(&t));
    // another clip, another moment: nothing is stamped
    t.sh.s.place_playhead(Time::from_secs(30.0), false);
    t.frames(3);
    assert_eq!(t.sh.s.pick.aim, None);
    let _ = std::fs::remove_dir_all(dir);
}
/// Four corners are clicked, the surface is followed behind the window, a medium that is dropped lies on it.
#[test]
fn a_surface_is_followed_by_its_corners() {
    let mut t = T::with(1600.0, |_, _| {});
    let (dir, c) = take(&mut t, "surface");
    let f = with(&mut t, c, "surface", json!({}));
    press(&mut t, "Follow a surface");
    assert_eq!(t.sh.s.pick.aim, Some(Aim::Corner(f)));
    let n = steps(&t);
    for p in [[0.2, 0.55], [0.8, 0.55], [0.8, 0.95], [0.2, 0.95]] {
        assert_eq!(clip(&t, c).fx[0].params.text("track"), "");
        t.sh.s.pick.place = Some(Place { aim: Aim::Corner(f), at: pn_ui::prelude::vec2(p[0], p[1]), shift: false });
        t.frames(2);
    }
    assert_eq!(t.sh.s.pick.aim, None);
    until(&mut t, "it is followed", |t| !clip(t, c).fx[0].params.text("track").is_empty());
    assert_eq!(steps(&t), n + 1);
    let o: Outline = serde_json::from_str(clip(&t, c).fx[0].params.text("track")).unwrap();
    assert!(o.of == OutlineOf::Surface && (o.first, o.last) == (0, 9), "{o:?}");
    // what lies on it, by command as the drop does it: seen
    let before = t.picture();
    let img = pn_media::Image { w: 64, h: 64, px: vec![[1.0, 0.0, 0.0, 1.0]; 64 * 64], color_space: "srgb".into() };
    pn_media::save_image(&dir.join("g.png"), &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = call(&t, "media_import", json!({"paths": [dir.join("g.png")]}))["imported"][0]["id"].clone();
    call(&t, "fx", json!({"op": "graphic", "fx": format!("fx:{f}"), "source": m}));
    until(&mut t, "it is seen", |t| points(&before, &t.picture(), 8) > 3000);
    // Esc while corners are clicked gives them up
    press(&mut t, "Follow a surface");
    t.sh.s.pick.place = Some(Place { aim: Aim::Corner(f), at: pn_ui::prelude::vec2(0.5, 0.5), shift: false });
    t.frames(2);
    assert_eq!(t.sh.s.pick.stroke.len(), 1);
    press(&mut t, "Follow a surface");
    press(&mut t, "Follow a surface");
    assert!(t.sh.s.pick.stroke.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
/// The sky as a window of a grade, from the menu of windows; the settings of larger pictures in the Inspector of footage, and of nothing else.
#[test]
fn the_sky_is_a_window_and_pictures_are_enlarged() {
    let mut t = T::with(1600.0, |_, _| {});
    let (dir, c) = take(&mut t, "window");
    call(&t, "grade_node", json!({"op": "add", "clip": format!("clip:{c}")}));
    t.select(Obj::Clip(c));
    t.sh.s.place_playhead(Time::from_secs(0.12), false);
    t.frames(4);
    let windows = |t: &T| clip(t, c).grade.iter().flat_map(|g| &g.nodes).flat_map(|n| n.windows.clone()).collect::<Vec<_>>();
    let n = steps(&t);
    let T { sh, hl, .. } = &mut t;
    hl.step(1.0 / 60.0, &mut |ui| {
        sh.ui(ui);
        assert!(pn_views::verbs::run(&mut sh.s, ui, "window.sky", pn_ui::prelude::CmdPhase::Press));
    });
    until(&mut t, "there is a window", |t| windows(t).len() == 1);
    assert_eq!(windows(&t)[0].outline.as_ref().unwrap().of, OutlineOf::Sky);
    assert_eq!(steps(&t), n + 1);
    for k in pn_views::inspector::grid::known(&mut t.hl.ui) {
        t.hl.ui.persist.set_bool(&format!("section/{k}"), true)
    }
    t.frames(4);
    assert!(button(&t, "Upscale").is_some());
    let title: Id = call(&t, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "overwrite", "track": "V1", "at": "20"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    t.select(Obj::Clip(title));
    t.frames(4);
    assert!(button(&t, "Upscale By").is_none());
    let e = t.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("clip:{title}"), "values": {"upscale": "2x"}})).err().map(|e| format!("{e:#}")).unwrap_or_default();
    assert!(e.contains("recorded"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}
