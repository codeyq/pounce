//! `stabilize op=dolly`: somebody stays as large as they are while the camera comes nearer.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;
use std::path::Path;

/// The largest face of the film at a time: its height and its middle.
fn face(k: &Kit, t: f64) -> (f32, [f32; 2]) {
    let q = k.app.engine.active().unwrap();
    let o = pn_render::RenderOpts { output: Some("srgb".into()), ..pn_render::RenderOpts::new(960, 540) };
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(t), &o).unwrap());
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect();
    let v = pn_vision::apple::faces(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), false, false).unwrap();
    let b = v.iter().map(|f| f.bounds).max_by(|a, b| a.h.total_cmp(&b.h)).unwrap_or_else(|| panic!("no face at {t}"));
    (b.h, [b.x + b.w / 2.0, b.y + b.h / 2.0])
}
#[test]
fn somebody_stays_as_large_as_they_are() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/people/cupola_alneyadi.jpg");
    // it comes nearer, and moves a little
    let near = "scale=2880:-2,zoompan=z='1+0.5*on/100':d=1:x='(iw-iw/zoom)*0.75':y='(ih-ih/zoom)*0.12':s=960x540:fps=25";
    let Some(f) = fixture("dolly-near.mov", &["-loop", "1", "-framerate", "25", "-t", "4", "-i", p.to_str().unwrap(), "-vf", near, "-c:v", "prores_ks", "-profile:v", "1"]) else { return };
    let k = empty("dolly");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [960, 540]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [960, 540]}));
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c = k.ok("place", json!({"source": m, "mode": "append"}))["video"][0].clone();
    let (a, b) = (face(&k, 0.2), face(&k, 3.8));
    assert!(b.0 > a.0 * 1.3, "{a:?} {b:?}");
    let o = k.ok("stabilize", json!({"op": "dolly", "clips": [c]}));
    println!("{o}");
    assert_eq!(o["clips"][0]["camera"], "comes nearer");
    let v: Vec<(f32, [f32; 2])> = [0.2, 1.4, 2.6, 3.8].iter().map(|t| face(&k, *t)).collect();
    for x in &v {
        assert!((x.0 / b.0 - 1.0).abs() < 0.08, "{v:?} {b:?}");
        assert!((x.1[0] - b.1[0]).abs() < 0.04 && (x.1[1] - b.1[1]).abs() < 0.04, "{v:?} {b:?}");
    }
    let s = k.p();
    assert_eq!(validate::validate(&s), Vec::<String>::new());
    k.ok("history", json!({"op": "undo"}));
    assert!((face(&k, 0.2).0 / a.0 - 1.0).abs() < 0.02);
    // a camera that stands
    let still = "scale=960:540:force_original_aspect_ratio=increase,crop=960:540:(iw-ow)*0.7:0,fps=25";
    let f = fixture("dolly-still.mov", &["-loop", "1", "-framerate", "25", "-t", "3", "-i", p.to_str().unwrap(), "-vf", still, "-c:v", "prores_ks", "-profile:v", "1"]).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c = k.ok("place", json!({"source": m, "mode": "append"}))["video"][0].clone();
    let e = k.no("stabilize", json!({"op": "dolly", "clips": [c]}));
    assert!(e.contains("stays as large"), "{e}");
}
