//! Who is in a clip, in front of the rest: `mask op=cut_out`, `title op=behind`, `pan_zoom op=depth`. (Pictures of NASA, in the public domain.)
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;

fn kit(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [960, 540]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [960, 540]}));
    k
}
fn photo(k: &Kit, name: &str, at: &str) -> String {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/people").join(name);
    k.ok("media_import", json!({"paths": [f]}));
    k.ok("place", json!({"source": name, "mode": "on_top", "at": at, "duration": "4s"}))["video"][0].as_str().unwrap().into()
}
fn id(v: &Value) -> Id {
    v.as_str().unwrap().trim_start_matches("clip:").parse().unwrap()
}
/// Red, green and blue of every place.
fn picture(k: &Kit, t: f64) -> Vec<[f32; 3]> {
    let q = k.app.engine.active().unwrap();
    let o = pn_render::RenderOpts { output: Some("srgb".into()), ..pn_render::RenderOpts::new(480, 270) };
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(t), &o).unwrap());
    i.px.iter().map(|p| [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])]).collect()
}
fn unlike(a: &[[f32; 3]], b: &[[f32; 3]]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (0..3).map(|i| (x[i] - y[i]).abs() as f64).sum::<f64>() / 3.0).sum::<f64>() / a.len() as f64
}
fn face(k: &Kit, t: f64) -> f32 {
    let rgb: Vec<u8> = picture(k, t).iter().flatten().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect();
    let v = pn_vision::apple::faces(&pn_vision::frames::Picture::from_rgb(480, 270, &rgb), false, false).unwrap();
    v.iter().map(|f| f.bounds.h).fold(0.0, f32::max)
}
fn track(k: &Kit, clip: Id) -> usize {
    k.p().active().unwrap().video.iter().position(|t| t.index_of(clip).is_some()).unwrap()
}
#[test]
fn a_photo_has_depth() {
    let k = kit("front-depth");
    let c = photo(&k, "cupola_alneyadi.jpg", "0s");
    k.ok("param_set", json!({"target": c, "values": {"fit": "fill"}}));
    let (plain, small) = (picture(&k, 0.0), face(&k, 0.0));
    let was = k.p();
    let o = k.ok("pan_zoom", json!({"op": "depth", "clips": [c]}));
    assert_eq!(o["made"][0]["subject"], "people", "{o}");
    let (p, front) = (k.p(), id(&o["made"][0]["front"]));
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let (a, b) = (p.active().unwrap().clip(id(&json!(c))).unwrap().clone(), p.active().unwrap().clip(front).unwrap().clone());
    assert!((a.start, a.dur) == (b.start, b.dur) && track(&k, front) == track(&k, a.id) + 1);
    // it begins as the photo that it is, and who is in it comes nearer faster than the rest
    let first = unlike(&picture(&k, 0.0), &plain);
    assert!(first < 0.012, "{first}");
    let grown = face(&k, 3.9) / small;
    assert!(grown > 1.1 && grown < 1.25, "{grown}");
    let zoom = |c: &Clip| c.video.value(schemas::clip_video(), "zoom", c.local_time(Time::from_secs(3.96)))[0];
    assert!((zoom(&a) - 1.06).abs() < 0.01 && (zoom(&b) - 1.166).abs() < 0.01, "{} {}", zoom(&a), zoom(&b));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap(), was.active().unwrap());
    // the other moves; out of a frame of another shape nothing black is seen
    let tall = photo(&k, "suit.jpg", "4s");
    let o = k.ok("pan_zoom", json!({"op": "depth", "clips": [c, tall], "preset": "pan_left"}));
    assert_eq!(o["made"].as_array().unwrap().len(), 2, "{o}");
    for t in [4.0, 6.0, 7.9] {
        let v = picture(&k, t);
        let edge = (0..270).flat_map(|y| [y * 480, y * 480 + 479]).filter(|i| v[*i].iter().all(|x| *x < 0.004)).count();
        assert!(edge < 40, "{edge} at {t}");
    }
    // what is none
    let m = movie().map(|f| k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone());
    let g = k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "3s"}, "mode": "append"}))["video"][0].clone();
    assert!(k.no("pan_zoom", json!({"op": "depth", "clips": [g]})).contains("is no photo"));
    if let Some(m) = m {
        let x = k.ok("place", json!({"source": m, "mode": "append"}))["video"][0].clone();
        assert!(k.no("pan_zoom", json!({"op": "depth", "clips": [x]})).contains("is no photo"));
    }
    for (a, want) in [(json!({"amount": 3}), "from 1.02"), (json!({"preset": "pan_up"}), "one of zoom_in")] {
        let mut x = json!({"op": "depth", "clips": [c]});
        x.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        let e = k.no("pan_zoom", x);
        assert!(e.contains(want), "{e}");
    }
}
#[test]
fn words_are_behind_somebody() {
    let k = kit("front-behind");
    let c = photo(&k, "cupola_alneyadi.jpg", "0s");
    let plain = picture(&k, 2.0);
    // something lies on the next track already, at another time
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s"}, "mode": "overwrite", "at": "6s", "track": "V2"}));
    let was = k.p();
    let o = k.ok("title", json!({"op": "behind", "text": "EXPLORER", "at": "1s", "dur": "2s", "values": {"color": "#ff0000"}}));
    let (p, t, f) = (k.p(), id(&o["title"]), id(&o["front"]));
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let s = p.active().unwrap();
    assert!(track(&k, id(&json!(c))) < track(&k, t) && track(&k, t) < track(&k, f), "{o}");
    for x in [t, f] {
        assert_eq!((s.clip(x).unwrap().start.secs(), s.clip(x).unwrap().end().secs()), (1.0, 3.0));
    }
    // red where they are seen; in somebody's face nothing is changed
    let v = picture(&k, 2.0);
    let red = |v: &[[f32; 3]]| v.iter().filter(|x| x[0] > 0.8 && x[1] < 0.2 && x[2] < 0.2).count();
    assert!(red(&v) > 2500 && red(&plain) < 50, "{} {}", red(&v), red(&plain));
    let rgb: Vec<u8> = plain.iter().flatten().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect();
    let b = pn_vision::apple::faces(&pn_vision::frames::Picture::from_rgb(480, 270, &rgb), false, false).unwrap()[0].bounds;
    let inside = |v: &[[f32; 3]]| -> Vec<[f32; 3]> { (0..270 * 480).filter(|i| { let (x, y) = ((i % 480) as f32 / 480.0, (i / 480) as f32 / 270.0); x > b.x + b.w * 0.2 && x < b.x + b.w * 0.8 && y > b.y + b.h * 0.2 && y < b.y + b.h * 0.8 }).map(|i| v[i]).collect() };
    assert!(unlike(&inside(&v), &inside(&plain)) < 0.01, "{}", unlike(&inside(&v), &inside(&plain)));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap(), was.active().unwrap());
    // all of a short clip
    k.ok("playback", json!({"op": "stop"}));
    let o = k.ok("title", json!({"op": "behind", "text": "你好", "clip": c}));
    let p = k.p();
    let x = p.active().unwrap().clip(id(&o["title"])).unwrap();
    assert_eq!((x.start.secs(), x.dur.secs(), x.gen_params.text("text")), (0.0, 4.0, "你好"));
    for (a, want) in [(json!({"text": " "}), "the words"), (json!({"text": "A", "at": "20s"}), "no recording"), (json!({"text": "A", "clip": c, "at": "9s"}), "is not in"), (json!({"text": "A", "clip": c, "dur": "2f"}), "half a second")] {
        let mut x = json!({"op": "behind"});
        x.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        let e = k.no("title", x);
        assert!(e.contains(want), "{want}: {e}");
    }
}
#[test]
fn somebody_is_cut_out() {
    let k = kit("front-cut");
    let c = photo(&k, "cupola_alneyadi.jpg", "0s");
    let plain = picture(&k, 1.0);
    // over nothing: a copy, and all looks as it did
    let o = k.ok("mask", json!({"op": "cut_out", "clip": c}));
    assert!(o["of"] == c && o["clip"] != c && o["subject"] == "people", "{o}");
    let same = unlike(&picture(&k, 1.0), &plain);
    assert!(track(&k, id(&o["clip"])) == track(&k, id(&json!(c))) + 1 && same < 0.01, "{} {same}", track(&k, id(&o["clip"])));
    // what is laid between is behind them
    k.ok("history", json!({"op": "undo"}));
    k.ok("edit", json!({"op": "delete", "clips": [c]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s", "params": {"color": "#00ff00"}}, "mode": "overwrite", "at": 0, "track": "V1"}));
    let c = photo(&k, "cupola_alneyadi.jpg", "0s");
    let o = k.ok("mask", json!({"op": "cut_out", "clip": c}));
    assert!(o["of"] == c && o["clip"] == c, "{o}");
    let v = picture(&k, 1.0);
    let green = v.iter().filter(|x| x[1] > 0.9 && x[0] < 0.1 && x[2] < 0.1).count() as f64 / v.len() as f64;
    assert!(green > 0.45 && green < 0.9 && face(&k, 1.0) > 0.1, "{green}");
    // as a sticker: white around it
    k.ok("history", json!({"op": "undo"}));
    k.ok("mask", json!({"op": "cut_out", "clip": c, "edge": 14}));
    let w = picture(&k, 1.0);
    let white = |v: &[[f32; 3]]| v.iter().filter(|x| x.iter().all(|c| *c > 0.97)).count();
    assert!(white(&w) > white(&v) + 600, "{} {}", white(&w), white(&v));
    assert_eq!(k.p().active().unwrap().clip(id(&json!(c))).unwrap().fx.iter().map(|f| f.kind.to_string()).collect::<Vec<_>>(), ["border", "drop_shadow"]);
    // nobody is in it
    let g = k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "3s"}, "mode": "append"}))["video"][0].clone();
    assert!(k.no("mask", json!({"op": "cut_out", "clip": g})).contains("is no recording and no photo"));
    let flat = k.dir.join("flat.png");
    let px = (0..320 * 180).map(|_| [0.5f32, 0.5, 0.5, 1.0]).collect();
    std::fs::write(&flat, pn_media::encode_image(&pn_media::Image { w: 320, h: 180, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = k.ok("media_import", json!({"paths": [flat]}))["imported"][0]["id"].clone();
    let x = k.ok("place", json!({"source": m, "mode": "append", "duration": "2s"}))["video"][0].clone();
    let was = k.p();
    let e = k.no("mask", json!({"op": "cut_out", "clip": x}));
    assert!(e.contains("nobody and nothing stands out"), "{e}");
    assert_eq!(k.p().active().unwrap(), was.active().unwrap());
}
