//! Pictures whose pixels are not square (fmt-anamorphic): a circle is round on a timeline, turned and zoomed, in the viewer of the media and in what
//! is written, whether a person says the factor or the file does.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A white disc of this radius in the middle of a picture that a lens has squeezed by `k`.
fn disc(w: u32, h: u32, k: f64, r: f64) -> pn_media::Image {
    let px = (0..w * h)
        .map(|i| {
            // sixteen samples a pixel: the edge has no steps
            let (x, y) = ((i % w) as f64, (i / w) as f64);
            let n = (0..16).filter(|s| ((x + (s % 4) as f64 * 0.25 + 0.125 - w as f64 / 2.0) * k).hypot(y + (s / 4) as f64 * 0.25 + 0.125 - h as f64 / 2.0) < r).count();
            [n as f32 / 16.0, n as f32 / 16.0, n as f32 / 16.0, 1.0]
        })
        .collect();
    pn_media::Image { w, h, px, color_space: "rec709-g24".into() }
}
struct Round { r: f64, across: f64, slant: f64, at: (f64, f64) }
/// What a disc is like by its moments: its radius, how much wider than high, how much along a diagonal, its middle.
fn round(i: &pn_media::Image) -> Round {
    let (mut m, mut x1, mut y1) = (0.0f64, 0.0, 0.0);
    let light = |p: &[f32; 4]| (p[1] as f64).max(0.0).powf(2.4);
    for (k, p) in i.px.iter().enumerate() {
        let (x, y, g) = ((k as u32 % i.w) as f64 + 0.5, (k as u32 / i.w) as f64 + 0.5, light(p));
        (m, x1, y1) = (m + g, x1 + g * x, y1 + g * y);
    }
    let at = (x1 / m, y1 / m);
    let (mut xx, mut yy, mut xy) = (0.0f64, 0.0, 0.0);
    for (k, p) in i.px.iter().enumerate() {
        let (x, y, g) = ((k as u32 % i.w) as f64 + 0.5 - at.0, (k as u32 / i.w) as f64 + 0.5 - at.1, light(p));
        (xx, yy, xy) = (xx + g * x * x, yy + g * y * y, xy + g * x * y);
    }
    // the area of the disc says whether it is one: the moments of an ellipse of the same proportions do too, its radius is told
    Round { r: (m / std::f64::consts::PI).sqrt(), across: (xx / yy).sqrt(), slant: xy / (xx * yy).sqrt(), at }
}
#[track_caller]
fn is_round(i: &pn_media::Image, r: f64, at: (f64, f64), what: &str) {
    let c = round(i);
    assert!((c.across - 1.0).abs() < 0.006 && c.slant.abs() < 0.006, "{what}: {:.4} as wide as high, {:.4} along a diagonal", c.across, c.slant);
    assert!((c.r / r - 1.0).abs() < 0.012, "{what}: radius {:.2} for {r}", c.r);
    assert!((c.at.0 - at.0).hypot(c.at.1 - at.1) < 0.6, "{what}: at {:?} for {at:?}", c.at);
}
fn shown(k: &Kit) -> pn_media::Image {
    let q = k.app.engine.active().unwrap();
    let o = pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(q.width, q.height) };
    pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::ZERO, &o).unwrap())
}
/// A project that changes no colour, with a timeline of this size and a clip of the file.
fn film(k: &Kit, f: &Path, w: u32, h: u32) -> (String, String) {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let s = edit::new_sequence(&mut p, "T", FrameRate::new(25, 1), w, h, 1, 1).unwrap();
    p.active_sequence = s;
    k.app.engine.doc.reset(p);
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec709-g24"}}));
    let c = k.ok("place", json!({"source": {"media": m, "duration": "1s", "audio": false}, "mode": "overwrite", "at": "0"}))["video"][0].as_str().unwrap().to_string();
    (m, c)
}
/// Everything that shows the clip shows a circle: the timeline, turned and zoomed and moved; the media by itself; a file.
fn all(k: &Kit, m: &str, c: &str, r: f64, (w, h): (u32, u32), what: &str) {
    let mid = (w as f64 / 2.0, h as f64 / 2.0);
    let set = |v: Value| k.ok("param_set", json!({"target": c, "values": v}));
    is_round(&shown(k), r, mid, what);
    for turn in [30.0, 90.0, -45.0, 200.0] {
        set(json!({"rotation": turn}));
        is_round(&shown(k), r, mid, &format!("{what}, turned by {turn}"));
    }
    set(json!({"rotation": 57, "zoom": 0.6, "position": [40, -24]}));
    let at = (mid.0 + 40.0, mid.1 + 24.0);
    let i = shown(k);
    let up = round(&i).at;
    // (which way up is, is another test's: where it is, it is round)
    let at = if (up.1 - at.1).abs() < 2.0 { at } else { (at.0, mid.1 - 24.0) };
    is_round(&i, r * 0.6, at, &format!("{what}, zoomed, turned and moved"));
    set(json!({"rotation": 0, "zoom": 1, "position": [0, 0]}));
    // the media alone, as a viewer shows it
    let o = pn_gpu::autorelease(|| k.app.call(&pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() }, "frame_get", json!({"op": "media", "ids": [m], "width": 640})).unwrap());
    let f = k.dir.join("viewer.png");
    std::fs::write(&f, &o.images[0].bytes).unwrap();
    let mut i = pn_media::load_image(&f).unwrap();
    // (a name is written at its edge)
    let (iw, ih) = (i.w as usize, i.h as usize);
    i.px.iter_mut().enumerate().filter(|(k, _)| !(ih / 8..ih * 7 / 8).contains(&(k / iw))).for_each(|x| *x.1 = [0.0; 4]);
    let x = round(&i);
    assert!((x.across - 1.0).abs() < 0.02 && x.slant.abs() < 0.02 && x.r > 20.0, "{what}, the media: {:.4} {:.4}", x.across, x.slant);
    // a file
    let to = k.dir.join("out.png");
    let j = k.ok("render", json!({"op": "add", "path": to, "overwrite": true, "settings": {"kind": "still", "image_format": "png16"}}));
    let r2 = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r2["state"], "done", "{r2}");
    is_round(&pn_media::load_image(&to).unwrap(), r, mid, &format!("{what}, written"));
    // and in pictures of another size
    let to = k.dir.join("small.png");
    let j = k.ok("render", json!({"op": "add", "path": to, "overwrite": true, "settings": {"kind": "still", "image_format": "png16", "width": w / 2, "height": h / 2}}));
    k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    is_round(&pn_media::load_image(&to).unwrap(), r / 2.0, (mid.0 / 2.0, mid.1 / 2.0), &format!("{what}, half as large"));
}
#[test]
fn a_circle_is_round_at_every_factor() {
    let k = empty("b-anamorphic");
    for (par, exact) in [(1.33, 4.0 / 3.0), (1.5, 1.5), (1.6, 1.6), (1.8, 1.8), (2.0, 2.0)] {
        let f = k.dir.join(format!("x{par}.png"));
        let (w, h) = ((720.0 / exact) as u32 & !1, 360);
        pn_media::save_image(&f, &disc(w, h, exact, 100.0), pn_media::ImageFormat::Png16, 1.0).unwrap();
        // the timeline has the shape that the picture has when it is right
        let size = ((w as f64 * exact).round() as u32 & !1, h);
        let (m, c) = film(&k, &f, size.0, size.1);
        assert!((round(&shown(&k)).across - 1.0 / exact).abs() < 0.02, "squeezed as it is");
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"par": par}}}));
        all(&k, &m, &c, 100.0, size, &format!("{par}"));
        let v = k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.video[0].clone();
        assert!((v.width as f64 - w as f64 * exact).abs() <= 1.0 && v.height == h, "{par}: {}x{}", v.width, v.height);
        // on a timeline of another shape it keeps its own
        k.ok("param_set", json!({"target": format!("timeline:{}", k.app.project().active_sequence), "values": {"size": [400, 400]}}));
        is_round(&shown(&k), 100.0 * 400.0 / size.0 as f64, (200.0, 200.0), &format!("{par} on a square"));
    }
}
/// A movie whose file says that its pixels are not square.
fn movie(name: &str, w: u32, h: u32, sar: (u32, u32)) -> Option<PathBuf> {
    let k = sar.0 as f64 / sar.1 as f64;
    let d = scratch("b-anamorphic-raw");
    let raw = d.join(format!("{name}.rgb"));
    let i = disc(w, h, k, 100.0);
    // (the light of the edge as codes of 2.4)
    let px: Vec<u8> = i.px.iter().flat_map(|p| p[..3].iter().flat_map(|v| ((v.powf(1.0 / 2.4) * 65535.0).round() as u16).to_le_bytes()).collect::<Vec<u8>>()).collect();
    std::fs::write(&raw, px).unwrap();
    let (size, s) = (format!("{w}x{h}"), format!("setsar={}/{},setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv", sar.0, sar.1));
    let f = fixture(name, &["-f", "rawvideo", "-pix_fmt", "rgb48le", "-s", &size, "-r", "25", "-i", raw.to_str().unwrap(), "-vf", &format!("scale=out_color_matrix=bt709:out_range=tv,format=yuv422p10le,loop=loop=24:size=1,{s}"), "-c:v", "prores_ks", "-profile:v", "3"]);
    let _ = std::fs::remove_dir_all(&d);
    f
}
#[test]
fn a_circle_is_round_as_the_file_says() {
    let k = empty("b-anamorphic-file");
    for (name, w, h, sar) in [("b-par-hdv.mov", 720u32, 540u32, (4, 3)), ("b-par-pal.mov", 360, 288, (16, 15)), ("b-par-tall.mov", 640, 360, (8, 9)), ("b-par-two.mov", 480, 400, (2, 1)), ("b-par.mxf", 720, 576, (64, 45))] {
        let Some(f) = movie(name, w, h, sar) else { return };
        let size = ((w as f64 * sar.0 as f64 / sar.1 as f64).round() as u32 & !1, h);
        let (m, c) = film(&k, &f, size.0, size.1);
        all(&k, &m, &c, 100.0, size, name);
        // what a person says goes before what the file says
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"par": 1.0}}}));
        let x = round(&shown(&k)).across * sar.0 as f64 / sar.1 as f64;
        assert!((x - 1.0).abs() < 0.02, "{name}: {x}");
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"par": 0}}}));
        is_round(&shown(&k), 100.0, (size.0 as f64 / 2.0, h as f64 / 2.0), name);
    }
}
