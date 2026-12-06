//! Depth in the window (fx-depth-map): an effect that goes by it has a button that guesses it, the list of windows has one of depth; what is seen in the
//! viewer changes when it is there, nothing of the project does.
use looked::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_views::{Edge, Obj};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

mod looked;

const W: u32 = 320;
const H: u32 = 180;
fn call(t: &T, tool: &str, a: Value) -> Value {
    t.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// A take in which a card in front moves faster than the wall behind it.
fn take(t: &mut T, name: &str) -> (std::path::PathBuf, Id) {
    let dir = std::env::temp_dir().join(format!("pn-views-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tex = |x: f32, y: f32| 0.35 + 0.2 * (x * 0.31).sin() * (y * 0.27).cos() + 0.15 * (x * 0.083 + y * 0.11).sin();
    for i in 0..16 {
        let px = (0..W * H).map(|k| {
            let (x, y) = ((k % W) as f32, (k / W) as f32);
            let (a, b) = (x + 3.0 * i as f32, x + 0.6 * i as f32);
            if (a - 185.0).abs() < 50.0 && (y - 80.0).abs() < 48.0 { let v = tex(a, y + 40.0); [v * 1.3, v * 0.8, v * 0.5, 1.0] } else { let v = tex(b * 0.8 + 70.0, y * 0.8); [v * 0.6, v * 0.8, v, 1.0] }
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
        assert!(hang.elapsed() < Duration::from_secs(90), "{what}")
    }
}
fn made(t: &T, c: Id) -> bool {
    place(t, c).is_file()
}
fn place(t: &T, c: Id) -> std::path::PathBuf {
    let p = t.sh.s.app.engine.doc.snapshot();
    let k = p.active().unwrap().clip(c).unwrap().clone();
    let m = p.media.get(&k.media).unwrap();
    let o = Outline { of: OutlineOf::Depth, first: 0, last: -1, size: 256, ..Default::default() };
    pn_render::mattes::place(&pn_render::mattes::piece(&o, 0), m, k.stream)
}
#[test]
fn an_effect_that_goes_by_depth_has_it_guessed() {
    let mut t = T::with(1600.0, |_, _| {});
    let (dir, c) = take(&mut t, "depth");
    // (the same pictures were guessed by another run)
    let _ = std::fs::remove_file(place(&t, c));
    for (kind, v, there) in [("gaussian_blur", json!({}), false), ("lens_blur", json!({}), false), ("focus", json!({}), true), ("haze", json!({}), true), ("lens_blur", json!({"focus": "depth"}), true), ("depth", json!({}), true)] {
        let f: Id = call(&t, "fx", json!({"op": "add", "target": format!("clip:{c}"), "type": kind, "values": v}))["fx"][0].as_str().unwrap()[3..].parse().unwrap();
        t.sh.s.place_playhead(Time::from_secs(0.2), false);
        t.select(Obj::Clip(c));
        t.frames(3);
        for k in pn_views::inspector::grid::known(&mut t.hl.ui) {
            t.hl.ui.persist.set_bool(&format!("section/{k}"), true)
        }
        t.frames(3);
        let button = |t: &T| t.hl.tree().nodes.iter().find(|n| n.label.starts_with("Guess the depth")).map(|n| n.path.clone());
        assert_eq!(button(&t).is_some(), there, "{kind} {v}");
        if kind != "depth" {
            call(&t, "fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
            continue;
        }
        assert!(!made(&t, c));
        let before = t.picture();
        let steps = t.sh.s.app.engine.doc.history().len();
        let path = button(&t).unwrap();
        t.reveal(&path);
        t.go(&format!("click {path}"));
        until(&mut t, "it is guessed", |t| made(t, c));
        // the viewer shows the map as soon as it is there
        until(&mut t, "it is seen", |t| points(&before, &t.picture(), 8) > 10_000);
        assert_eq!(t.sh.s.app.engine.doc.history().len(), steps, "no step of the project");
    }
    // a window of depth, from the menu: one step
    call(&t, "grade_node", json!({"op": "add", "clip": format!("clip:{c}")}));
    t.frames(4);
    let windows = |t: &T| t.sh.s.app.engine.doc.snapshot().active().unwrap().clip(c).unwrap().grade.iter().flat_map(|g| &g.nodes).flat_map(|n| n.windows.clone()).collect::<Vec<_>>();
    let steps = t.sh.s.app.engine.doc.history().len();
    let T { sh, hl, .. } = &mut t;
    hl.step(1.0 / 60.0, &mut |ui| {
        sh.ui(ui);
        assert!(pn_views::verbs::run(&mut sh.s, ui, "window.depth", pn_ui::prelude::CmdPhase::Press));
    });
    until(&mut t, "there is a window", |t| windows(t).len() == 1);
    assert_eq!(windows(&t)[0].outline.as_ref().unwrap().of, OutlineOf::Depth);
    assert_eq!(t.sh.s.app.engine.doc.history().len(), steps + 1);
    let _ = std::fs::remove_dir_all(dir);
}
/// The wipe by what passes, of the edit that is selected (trans-matte): not possible it says why; the picture is made behind the window, and is one step.
#[test]
fn what_passes_wipes_the_selected_edit() {
    let mut t = T::with(900.0, |_, _| {});
    let (dir, c) = take(&mut t, "wipe");
    let after = |t: &T, c: Id, kind: &str| {
        let end = t.sh.s.app.engine.doc.snapshot().active().unwrap().clip(c).unwrap().end();
        call(t, "place", json!({"source": {"kind": "generator", "generator": kind, "duration": "1"}, "mode": "overwrite", "track": "V1", "at": end.secs().to_string()}))["video"][0].as_str().unwrap()[5..].parse::<Id>().unwrap()
    };
    let next = after(&t, c, "solid");
    let last = after(&t, next, "smpte_bars");
    let reason = |t: &mut T, o: Obj| {
        t.select(o);
        t.frames(3);
        t.hl.ui.cmds.reason("transition.wipe").map(str::to_string)
    };
    let edit = Obj::Transition(next, Edge::Head);
    assert!(reason(&mut t, Obj::Clip(c)).is_some());
    call(&t, "transition", json!({"op": "set", "edits": [format!("clip:{next}.head"), format!("clip:{last}.head")], "type": "cross_dissolve", "dur": "10f", "align": "end"}));
    // it has no place yet; what is before the other one is no recording
    let why = reason(&mut t, edit.clone()).unwrap();
    assert!(why.contains("Save the project first"), "{why}");
    assert!(!reason(&mut t, Obj::Transition(last, Edge::Head)).unwrap().contains("Save the project first"));
    call(&t, "project", json!({"op": "save_as", "path": dir.join("a.pounce")}));
    assert_eq!(reason(&mut t, edit.clone()), None);
    // the mask of the card, as the segmentation would keep it: whether the system knows it for a thing is none of ours
    let p = t.sh.s.app.engine.doc.snapshot();
    let k = p.active().unwrap().clip(c).unwrap().clone();
    let m = p.media.get(&k.media).unwrap().clone();
    let o = Outline { of: OutlineOf::Objects, at: None, frame: 0, first: 6, last: 15, size: 640, quad: None, ..Default::default() };
    let file = pn_vision::mask::file(m.pictured(), k.stream, &o);
    let mut track = pn_vision::mask::MaskTrack::new(m.pictured(), k.stream, pn_vision::mask::Subject::Objects, 1, 6, W, H);
    (6..16).for_each(|i| track.push(&pn_vision::mask::Mask { w: W, h: H, v: (0..W * H).map(|k| if (((k % W) as f32) - 185.0 + 3.0 * i as f32).abs() < 50.0 { 255 } else { 0 }).collect() }));
    track.keep(&o).unwrap();
    let steps = t.sh.s.app.engine.doc.history().len();
    t.select(edit);
    t.frames(3);
    let T { sh, hl, .. } = &mut t;
    hl.step(1.0 / 60.0, &mut |ui| {
        sh.ui(ui);
        assert!(pn_views::verbs::run(&mut sh.s, ui, "transition.wipe", pn_ui::prelude::CmdPhase::Press));
    });
    let head = |t: &T| t.sh.s.app.engine.doc.snapshot().active().unwrap().clip(next).unwrap().head.clone().unwrap();
    until(&mut t, "it is made", |t| head(t).kind == "matte_wipe");
    let h = t.sh.s.app.engine.doc.history();
    assert_eq!((h.len(), h.last().unwrap().actor.as_str()), (steps + 1, "person"));
    assert!(h.last().unwrap().label.contains("Wipe by what passes"), "{:?}", h.last().unwrap().label);
    assert!(head(&t).params.text("media").starts_with("media:") && dir.join("Wipes").is_dir());
    let _ = std::fs::remove_file(file);
    let _ = std::fs::remove_dir_all(dir);
}
