//! Timelines whose pixels are not square (core-pixel-aspect): the shape is set, inherited, read back and refused with its reason; a circle is a circle where it
//! is seen, and in the pixels that are delivered it is that circle squeezed by them.
mod common;
use common::*;
use pn_base::*;
use pn_engine::export::ExportSettings;
use pn_engine::framing::Framing;
use pn_render::{Plan, Quality, RenderOpts};
use serde_json::{Value, json};

/// (how it is said, columns that are stored, rows, width as it is seen, the ratio)
const SHAPES: [(&str, u32, u32, u32, (u32, u32)); 9] = [
    ("4:3", 1440, 1080, 1920, (4, 3)),
    ("1.3333", 960, 720, 1280, (4, 3)),
    ("anamorphic_2", 1920, 1080, 3840, (2, 1)),
    ("3:2", 1280, 720, 1920, (3, 2)),
    ("pal_wide", 720, 576, 1024, (64, 45)),
    ("ntsc_wide", 720, 480, 854, (32, 27)),
    ("8:9", 720, 480, 640, (8, 9)),
    ("1:2", 1920, 1080, 960, (1, 2)),
    ("1.85", 1000, 1080, 1850, (37, 20)),
];
fn settings(k: &Kit) -> Value {
    k.ok("project_settings", json!({"op": "get"}))
}
/// A white disc of 250 points radius on black, in the middle.
fn disc(k: &Kit) -> String {
    let f = k.dir.join("disc.png");
    let px = |n: usize| if ((n % 540) as f32 - 269.5).hypot((n / 540) as f32 - 269.5) < 250.0 { [1.0, 1.0, 1.0, 1.0] } else { [0.0, 0.0, 0.0, 1.0] };
    pn_media::save_image(&f, &pn_media::Image { w: 540, h: 540, px: (0..540 * 540).map(px).collect(), color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
/// Width and height of what is bright along the middle row and column, to a part of a pixel, and where it is.
fn bright(i: &pn_media::Image) -> (f64, f64, [f64; 4]) {
    let at = |x: u32, y: u32| i.px[(y * i.w + x) as usize][1] as f64;
    let span = |n: u32, v: &dyn Fn(u32) -> f64| -> (f64, f64) {
        let first = (1..n).find(|k| v(*k) > 0.5).unwrap();
        let last = (0..n - 1).rev().find(|k| v(*k) > 0.5).unwrap();
        let a = first as f64 - (v(first) - 0.5) / (v(first) - v(first - 1));
        let b = last as f64 + (v(last) - 0.5) / (v(last) - v(last + 1));
        (a + 0.5, b + 0.5)
    };
    let (x, y) = (span(i.w, &|x| at(x, i.h / 2)), span(i.h, &|y| at(i.w / 2, y)));
    (x.1 - x.0, y.1 - y.0, [x.0, y.0, x.1, y.1])
}
#[test]
fn it_is_set_inherited_and_read_back() {
    let k = empty("pixel-aspect-set");
    for (i, (said, w, h, seen, ratio)) in SHAPES.into_iter().enumerate() {
        let name = format!("{}:{}", ratio.0, ratio.1);
        let before = serde_json::to_string(&*k.app.project()).unwrap();
        k.ok("project_settings", json!({"op": "set", "values": {"pixel_aspect": said, "size": [w, h]}}));
        let s = settings(&k);
        assert_eq!((&s["pixel_aspect"], &s["size"]), (&json!(name), &json!([w, h])), "{said}");
        // (one step, and it is taken back to the byte)
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(serde_json::to_string(&*k.app.project()).unwrap(), before, "{said}: undone");
        k.ok("history", json!({"op": "redo"}));
        // a new timeline has it, whatever else it is made with
        for (args, columns, rows) in [(json!({"op": "create", "name": format!("A{i}")}), w, h), (json!({"op": "create", "name": format!("B{i}"), "rate": "25"}), w, h), (json!({"op": "create", "name": format!("C{i}"), "size": [w, h * 2]}), w, h * 2)] {
            k.ok("timeline", args);
            let q = k.app.engine.active().unwrap();
            assert_eq!((q.stored(), q.pixel_aspect(), q.width, q.height), ((columns, rows), ratio, seen, rows), "{said}");
            let g = k.ok("timeline_get", json!({}));
            assert_eq!((&g["size"], &g["pixel_aspect"], &g["seen"]), (&json!([columns, rows]), &json!(name), &json!([seen, rows])), "{said}");
        }
        assert_eq!(settings(&k)["timeline"]["pixel_aspect"], name);
        // in the words of every object
        let of = k.ok("param_get", json!({"target": "project", "params": ["pixel_aspect", "size"]})).to_string();
        assert!(of.contains(&format!("{}", (ratio.0 as f32 / ratio.1 as f32 * 100.0).floor() / 100.0)) && of.contains(&format!("{w}")), "{said}: {of}");
    }
    // saved and opened again
    let f = scratch("pixel-aspect").join("p.pounce");
    pn_model::serialize::save_project(&k.app.project(), &f).unwrap();
    let p = pn_model::serialize::load_project(&f).unwrap();
    assert_eq!((p.default_pixels, p.default_w), (k.app.project().default_pixels, 1850));
    for q in k.app.project().sequences.values() {
        assert_eq!((p.sequences[&q.id].pixels, p.sequences[&q.id].width), (q.pixels, q.width), "{}", q.name);
    }
    // square again: nothing of it is in the file
    k.ok("project_settings", json!({"op": "set", "values": {"pixel_aspect": "square", "size": [1920, 1080]}}));
    assert!(k.app.project().default_pixels.is_none() && settings(&k)["pixel_aspect"] == "1:1");
    k.ok("timeline", json!({"op": "create", "name": "Square"}));
    assert!(k.app.engine.active().unwrap().pixels.is_none());
}
#[test]
fn what_is_no_shape_of_a_pixel_is_refused_with_its_reason() {
    let k = empty("pixel-aspect-bad");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    let before = serde_json::to_string(&*k.app.project()).unwrap();
    for (v, why) in [
        (json!(0), "0.25 to 4"),
        (json!(-1), "0.25 to 4"),
        (json!(5), "0.25 to 4"),
        (json!("1:5"), "0.25 to 4"),
        (json!("0:1"), "above 0"),
        (json!("4:0"), "above 0"),
        (json!("wide"), "hd_anamorphic"),
        (json!(""), "width:height"),
        (json!([4, 3]), "width:height"),
        (json!(true), "width:height"),
    ] {
        for key in ["pixel_aspect", "timeline_pixel_aspect"] {
            let e = k.no("project_settings", json!({"op": "set", "values": {key: v}}));
            assert!(e.contains(why) && e.contains("pixel_aspect"), "{key} {v}: {e}");
        }
    }
    // a frame that would be wider than any as it is seen
    let e = k.no("project_settings", json!({"op": "set", "values": {"timeline_pixel_aspect": "4:1", "timeline_size": [16384, 1080]}}));
    assert!(e.contains("as they are seen"), "{e}");
    assert_eq!(serde_json::to_string(&*k.app.project()).unwrap(), before, "nothing changed");
}
/// The shape of a timeline that has clips: what lies in it stays where it is seen, and size and shape together are one change of the frame.
#[test]
fn what_is_in_a_timeline_stays_where_it_is_seen() {
    let k = empty("pixel-aspect-change");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    let m = disc(&k);
    let c = k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    k.ok("param_set", json!({"target": c, "values": {"position": [100.0, -50.0], "zoom": 1.5}}));
    let before = k.app.engine.active().unwrap();
    // the same frame, stored in 1440 columns: not a byte of its clips changes
    k.ok("project_settings", json!({"op": "set", "values": {"timeline_size": [1440, 1080], "timeline_pixel_aspect": "4:3"}}));
    let q = k.app.engine.active().unwrap();
    assert_eq!((q.width, q.height, q.stored(), q.pixel_aspect()), (1920, 1080, (1440, 1080), (4, 3)));
    assert_eq!(serde_json::to_value(&q.video).unwrap(), serde_json::to_value(&before.video).unwrap());
    // the shape alone: as many columns, seen wider
    k.ok("timeline", json!({"op": "settings", "values": {"pixel_aspect": 2}}));
    let q = k.app.engine.active().unwrap();
    assert_eq!((q.width, q.stored(), q.pixel_aspect()), (2880, (1440, 1080), (2, 1)));
    // the size alone: in pixels of this shape
    k.ok("project_settings", json!({"op": "set", "values": {"timeline_size": [960, 1080]}}));
    let q = k.app.engine.active().unwrap();
    assert_eq!((q.width, q.stored(), q.pixel_aspect()), (1920, (960, 1080), (2, 1)));
    // another size as it is seen, by something that knows nothing of pixels: they are square again
    let id = q.id;
    k.app.engine.doc.edit("size", "", |p| pn_model::edit::resize(p, id, 1000, 1080)).unwrap();
    let q = k.app.engine.active().unwrap();
    assert_eq!((q.width, q.pixels), (1000, None));
    assert!(k.app.engine.doc.undo());
    assert_eq!(k.app.engine.active().unwrap().pixel_aspect(), (2, 1));
    k.ok("timeline", json!({"op": "settings", "values": {"pixel_aspect": 1}}));
    let q = k.app.engine.active().unwrap();
    assert_eq!((q.width, q.pixels), (960, None));
}
/// A circle is a circle in the viewer's picture, in a frame that is saved and in a still, to a pixel; in the pixels of a delivery it is as much narrower as they
/// are wider, and the file says so.
#[test]
fn a_circle_is_a_circle() {
    for (n, (said, w, h, seen, ratio)) in SHAPES.into_iter().enumerate() {
        let k = empty(&format!("pixel-aspect-circle-{n}"));
        k.ok("project_settings", json!({"op": "set", "values": {"pixel_aspect": said, "size": [w, h]}}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        let m = disc(&k);
        k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}));
        let (p, q) = (k.app.project(), k.app.engine.active().unwrap());
        // as it is seen
        let plan = Plan::build(&p, &q, Time::from_secs(0.4), &RenderOpts { quality: Quality::High, ..RenderOpts::new(q.width, q.height) });
        let i = pn_gpu::autorelease(|| k.app.engine.picture(&plan).unwrap().image);
        let (bw, bh, b) = bright(&i);
        assert_eq!((i.w, i.h), (seen, h), "{said}");
        assert!((bw - bh).abs() <= 1.0 && bh > h as f64 * 0.4, "{said}: {bw} by {bh} in the viewer");
        assert!((b[0] + b[2] - seen as f64).abs() <= 2.0 && (b[1] + b[3] - h as f64).abs() <= 2.0, "{said}: in the middle: {b:?} of {seen}x{h}");
        // a frame that is saved: in square pixels, as large as it is seen
        let f = k.dir.join("frame.png");
        k.ok("frame_save", json!({"op": "frame", "path": f, "at": "10f"}));
        let i = pn_media::load_image(&f).unwrap();
        let (fw, fh, _) = bright(&i);
        assert!((i.w, i.h) == (seen, h) && (fw - fh).abs() <= 1.0, "{said}: {}x{}, {fw} by {fh} in a saved frame", i.w, i.h);
        // what is delivered: the stored pixels, and a circle where they are as wide as they are
        let s: ExportSettings = serde_json::from_value(json!({})).unwrap();
        assert_eq!((s.frame_size(&q), s.par_of(&q)), ((w, h), ratio), "{said}");
        let (fp, fq) = Framing::new(&p, &q, &s, w, h).at(Time::from_secs(0.4));
        let plan = Plan::build(&fp, &fq, Time::from_secs(0.4), &RenderOpts { quality: Quality::High, ..RenderOpts::new(w, h) });
        let i = pn_gpu::autorelease(|| k.app.engine.picture(&plan).unwrap().image);
        let (dw, dh, b) = bright(&i);
        let r = ratio.0 as f64 / ratio.1 as f64;
        assert!((i.w, i.h) == (w, h) && (dw - dh / r).abs() <= 1.0 && (dw * r - dh).abs() <= r.max(1.0), "{said}: {dw} by {dh} in {w}x{h}");
        assert!((b[0] + b[2] - w as f64).abs() <= 2.0, "{said}: in the middle: {b:?}");
        // a job that says the shape itself is as it says; pictures have square pixels, as large as it is seen
        let own: ExportSettings = serde_json::from_value(json!({"pixel_aspect": 1.0})).unwrap();
        assert_eq!((own.frame_size(&q), own.par_of(&q)), ((seen, h), (1, 1)), "{said}");
        let still: ExportSettings = serde_json::from_value(json!({"kind": "image_sequence"})).unwrap();
        assert_eq!((still.frame_size(&q), still.par_of(&q)), ((seen, h), (1, 1)), "{said}");
        assert!(!still.problems(&q, "png").iter().any(|p| p.contains("pixel_aspect")), "{said}");
    }
}
/// The same in files (run where the hardware encoder may be used): ProRes of three shapes, probed and read back.
#[test]
#[ignore = "encodes"]
fn the_file_says_the_shape() {
    for (n, (said, w, h, seen, ratio)) in [SHAPES[0], SHAPES[4], SHAPES[2]].into_iter().enumerate() {
        let k = empty(&format!("pixel-aspect-file-{n}"));
        k.ok("project_settings", json!({"op": "set", "values": {"pixel_aspect": said, "size": [w, h]}}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        let m = disc(&k);
        k.ok("place", json!({"source": {"media": m, "duration": "8f"}, "mode": "append"}));
        let f = k.dir.join("out.mov");
        let j = k.ok("render", json!({"op": "add", "start": true, "path": f, "settings": {"codec": "prores422"}}));
        let id = pn_commands::id_of(&j["job"]).unwrap();
        let ex = k.app.engine.exporter.clone();
        while ex.status(id).is_some_and(|s| matches!(s.state, pn_model::JobState::Queued | pn_model::JobState::Running)) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let i = pn_media::probe(&f).unwrap();
        let v = &i.video[0];
        assert_eq!((v.coded_w, v.coded_h), (w, h), "{said}");
        assert!((v.par - ratio.0 as f64 / ratio.1 as f64).abs() < 1e-3 && v.width.abs_diff(seen) <= 2, "{said}: {} {}x{}", v.par, v.width, v.height);
        let (tw, th, px) = pn_media::thumbnail(&f, 0, Time::ZERO, seen, h, true).unwrap();
        let on: Vec<(u32, u32)> = (0..tw * th).filter(|n| px[*n as usize * 4 + 1] > 128).map(|n| (n % tw, n / tw)).collect();
        let (bw, bh) = (on.iter().map(|p| p.0).max().unwrap() - on.iter().map(|p| p.0).min().unwrap(), on.iter().map(|p| p.1).max().unwrap() - on.iter().map(|p| p.1).min().unwrap());
        assert!(bw.abs_diff(bh) <= 2, "{said}: {bw} by {bh}");
    }
}
