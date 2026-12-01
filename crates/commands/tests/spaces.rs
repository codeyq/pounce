//! Curves whose maker has published no formula: named, never invented, and shown through the maker's LUT.
use pn_base::Time;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_render::{Plan, Quality, RenderOpts, render_image};
use serde_json::{Value, json};

fn call(app: &App, tool: &str, a: Value) -> Result<Value, String> {
    app.call(&Ctx::none(), tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
#[test]
fn a_curve_without_a_formula_says_so_and_goes_through_its_lut() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/spaces");
    std::fs::create_dir_all(&dir).unwrap();
    // what a camera recorded, whatever its curve
    let (w, h) = (64u32, 36u32);
    let px = (0..w * h).map(|i| [(i % w) as f32 / 63.0, (i / w) as f32 / 35.0, 0.4, 1.0]).collect();
    let (pic, cube) = (dir.join("camera.png"), dir.join("Vivo Log to Rec709.cube"));
    pn_media::save_image(&pic, &Image { w, h, px, color_space: "rec709".into() }, ImageFormat::Png16, 1.0).unwrap();
    let lut = pn_color::Lut::from_fn(17, "vivo", |c| [1.0 - c[0] * 0.8, c[1] * 0.5 + 0.2, (c[0] + c[2]) * 0.5]);
    std::fs::write(&cube, lut.to_cube()).unwrap();
    let app = App::new(Engine::new());
    let ok = |tool: &str, a: Value| call(&app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"));
    ok("media_import", json!({"paths": [pic]}));
    let media = *app.engine.doc.snapshot().media.iter().next().unwrap().0;
    let list = ok("color_manage", json!({"op": "spaces"}));
    let ids: Vec<&str> = list["without_formula"].as_array().unwrap().iter().map(|u| u["id"].as_str().unwrap()).collect();
    assert!(["vivolog", "zlog2", "bmdfilm4", "bmdfilm6", "omlog400"].iter().all(|x| ids.contains(x)), "{ids:?}");
    assert!(list["without_formula"].as_array().unwrap().iter().all(|u| u["why"].as_str().is_some_and(|w| w.len() > 20)));
    assert!(list["spaces"].as_array().unwrap().iter().all(|s| !ids.contains(&s["id"].as_str().unwrap())), "no formula was invented");
    // every way to name it says why it is not there and what to do, and changes nothing
    let before = app.engine.doc.position();
    for (tool, a) in [
        ("color_manage", json!({"op": "input", "ids": [format!("media:{media}")], "space": "vivo Log"})),
        ("color_manage", json!({"op": "input", "ids": [format!("media:{media}")], "space": "Z-Log2"})),
        ("color_manage", json!({"op": "rule_set", "match": "Blackmagic Film Gen 4", "mode": "managed"})),
        ("param_set", json!({"target": format!("media:{media}"), "values": {"color_space": "vivolog"}})),
        ("color_manage", json!({"op": "set", "values": {"working": "zlog2"}})),
    ] {
        let e = call(&app, tool, a.clone()).expect_err(&a.to_string());
        assert!(e.contains("has no published formula") && e.contains("none is invented") && e.contains("lut_input=native"), "{a}: {e}");
    }
    assert!(
        call(&app, "color_manage", json!({"op": "input", "ids": [format!("media:{media}")], "space": "nolog9"}))
            .unwrap_err()
            .contains("unknown color space")
    );
    assert_eq!(app.engine.doc.position(), before);
    // what it says to do does it: the codes of the camera, through the maker's LUT, exactly
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h]}));
    ok("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "1"}}));
    let clip = app.engine.doc.snapshot().active().unwrap().video[0].clips[0].id;
    ok("color_manage", json!({"op": "input", "ids": [format!("media:{media}")], "range": "full"}));
    ok("grade", json!({"op": "pipeline", "clips": [format!("clip:{clip}")], "mode": "lut", "lut": cube, "lut_input": "native"}));
    let p = app.engine.doc.snapshot();
    let s = p.active().unwrap().clone();
    let plan = Plan::build(&p, &s, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(w, h) });
    let set = app.engine.frames.collect(&plan);
    let img = render_image(&pn_gpu::gpu().background, &plan, &app.engine.frames.lookup(&set)).unwrap().0;
    for (x, y) in [(5u32, 5u32), (20, 30), (40, 10), (60, 20)] {
        let want = lut.sample([x as f32 / 63.0, y as f32 / 35.0, 0.4]);
        let got = img.px[(y * w + x) as usize];
        assert!((0..3).all(|c| (got[c] - want[c]).abs() < 0.004), "{x},{y}: {got:?} for {want:?}");
    }
    // the same for a camera, by name of the file: the LUT is not taken for one of another curve
    ok("grade", json!({"op": "pipeline", "clips": [format!("clip:{clip}")], "mode": "lut", "lut": cube, "lut_input": "auto"}));
    let p = app.engine.doc.snapshot();
    let pl = &p.active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().pipeline;
    let (_, guessed) = pn_render::lut_input_space(pl, pn_color::space("rec709"));
    assert!(!guessed, "a LUT for a curve without a formula takes the camera as it is");
}
