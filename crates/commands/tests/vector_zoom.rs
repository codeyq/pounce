//! A vector graphic on a timeline has edges as sharp at eight times its size as at once, SVG and PDF, without a word about resolution (fmt-vector-import; by QA).
mod common;
use common::*;
use pn_base::*;
use serde_json::{Value, json};

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080" viewBox="0 0 1920 1080"><polygon points="0,0 960,0 1010,1080 0,1080" fill="#ffffff"/></svg>"##;
/// The same as a page.
fn pdf() -> Vec<u8> {
    let mut o = b"%PDF-1.4\n".to_vec();
    let mut at = vec![];
    let s = "1 1 1 rg 0 1080 m 960 1080 l 1010 0 l 0 0 l f";
    for body in ["<< /Type /Catalog /Pages 2 0 R >>".into(), "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 1920 1080] /Contents 4 0 R /Resources << >> >>".into(), format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len())] {
        at.push(o.len());
        o.extend(format!("{} 0 obj\n{body}\nendobj\n", at.len()).bytes());
    }
    let x = o.len();
    o.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    at.iter().for_each(|a| o.extend(format!("{a:010} 00000 n \n").bytes()));
    o.extend(format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", at.len() + 1).bytes());
    o
}
struct V {
    k: Kit,
    clip: String,
}
impl V {
    fn new(name: &str, file: &str, d: &[u8]) -> V {
        let k = empty(name);
        let f = k.dir.join(file);
        std::fs::write(&f, d).unwrap();
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
        let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        let clip = k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "overwrite", "at": "0"}))["video"][0].as_str().unwrap().to_string();
        V { k, clip }
    }
    fn set(&self, v: Value) {
        self.k.ok("param_set", json!({"target": self.clip, "values": v}));
    }
    fn at(&self, t: Time, w: u32, h: u32) -> pn_media::Image {
        let q = self.k.app.engine.active().unwrap();
        let o = pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(w, h) };
        pn_gpu::autorelease(|| self.k.app.engine.render_frame(&q, t, &o).unwrap())
    }
    /// Pixels of the middle row that are neither white nor black.
    fn soft(&self, t: Time) -> f64 {
        let q = self.k.app.engine.active().unwrap();
        let i = self.at(t, q.width, q.height);
        let row = &i.px[(i.h / 2 * i.w) as usize..((i.h / 2 + 1) * i.w) as usize];
        assert!(row.iter().any(|p| p[1] > 0.9) && row.iter().any(|p| p[1] < 0.1), "the edge is in the picture");
        row.iter().filter(|p| p[1] > 0.1 && p[1] < 0.9).count() as f64
    }
}
/// Where the edge lies in the middle row of a frame at a zoom, and where it should: a fraction of a pixel.
fn edge(i: &pn_media::Image, z: f64) -> (f64, f64) {
    let y = i.h / 2;
    let got = i.px[(y * i.w) as usize..((y + 1) * i.w) as usize].iter().map(|p| p[1] as f64).sum::<f64>();
    (got, 960.0 + 50.0 * (540.0 + 0.5 / z) / 1080.0 * z)
}
#[test]
fn edges_are_as_sharp_at_every_zoom() {
    for (file, d) in [("logo.svg", SVG.as_bytes().to_vec()), ("logo.pdf", pdf()), ("logo.ai", pdf())] {
        let v = V::new("judge-vector", file, &d);
        let got: Vec<(f64, f64)> = [1.0, 2.0, 3.0, 4.0, 5.5, 8.0, 20.0, 30.0]
            .map(|z| {
                v.set(json!({"zoom": z}));
                let (got, want) = edge(&v.at(Time::ZERO, 1920, 1080), z);
                // (the system draws the edge of this SVG 0.08 units to the right, at every size)
                assert!((got - want).abs() < if file == "logo.svg" { 0.5 + 0.09 * z } else { 0.5 }, "{file} at {z}: the edge lies at {got}, not at {want}");
                (z, v.soft(Time::ZERO))
            })
            .to_vec();
        eprintln!("{file}: {got:?}");
        assert!(got.iter().all(|x| x.1 <= got[0].1 + 1.0), "{file}: pixels of the edge that are neither, by zoom: {got:?}");
    }
}
/// Turned, tilted, flipped, moved by keyframes, inside of a composition behind transforms, on a smaller timeline: as sharp, and where it was.
#[test]
fn sharp_wherever_it_lies() {
    let v = V::new("judge-vector-2", "logo.svg", SVG.as_bytes());
    // a step of one pixel of the base is 8 here: where the edge lies is told by what is drawn at eight times the size of a timeline
    let mean = |i: &pn_media::Image| i.px.iter().map(|p| p[1] as f64).sum::<f64>() / i.px.len() as f64;
    for (what, set) in [
        ("turned", json!({"zoom": 8, "rotation": 33})),
        ("turned, and so large that no texture holds it", json!({"zoom": 30, "rotation": 20})),
        ("turned round", json!({"zoom": 8, "rotation": 90, "position": [120, -40]})),
        ("tilted", json!({"zoom": 6, "yaw": 20, "pitch": 8})),
        ("flipped", json!({"zoom": 7, "flip_h": true, "position": [-200, 300]})),
        ("uneven", json!({"zoom": [8, 2], "position": [300, 0]})),
        ("moved far", json!({"zoom": 8, "position": [100, 3000]})),
    ] {
        v.set(json!({"zoom": 1, "rotation": 0, "yaw": 0, "pitch": 0, "flip_h": false, "position": [0, 0]}));
        v.set(set);
        let i = v.at(Time::ZERO, 1920, 1080);
        // the same clip, drawn from what is there without its being seen so large: reduced from a small frame
        let small = v.at(Time::ZERO, 240, 136);
        let (a, b) = (mean(&i), mean(&small));
        assert!((a - b).abs() < 0.01, "{what}: {a} at 1920, {b} at 240");
        // pixels that are neither: along the edge, about one for every pixel of its length
        let soft = i.px.iter().filter(|p| p[1] > 0.1 && p[1] < 0.9).count();
        eprintln!("{what}: {soft} soft pixels, mean {a:.4} {b:.4}");
        assert!(soft < 2 * (1920 + 1080), "{what}: {soft} soft pixels");
        assert!(a > 0.05 && a < 0.95, "{what}: the edge is in the picture");
    }
    v.set(json!({"zoom": 1, "rotation": 0, "yaw": 0, "pitch": 0, "flip_h": false, "position": [0, 0]}));
    let base = v.soft(Time::ZERO);
    for (at, z) in [("0s", 1.0), ("1.9s", 9.0)] {
        v.k.ok("keyframe", json!({"op": "add", "target": v.clip, "param": "zoom", "at": at, "value": z}));
    }
    for f in [0, 10, 23, 24, 25, 36, 47] {
        let s = v.soft(FrameRate::new(25, 1).from_frame(f));
        assert!(s <= base + 1.0, "frame {f} of a move in: {s} soft");
    }
}
/// A composition: the loader of a vector graphic behind transforms.
#[test]
fn sharp_in_a_composition() {
    let v = V::new("judge-vector-3", "logo.svg", SVG.as_bytes());
    let base = v.soft(Time::ZERO);
    let o = v.k.ok("comp", json!({"op": "create", "clips": [v.clip]}));
    let comp = o["comp"].as_str().unwrap().to_string();
    let g = v.k.ok("comp", json!({"op": "get", "comp": comp}));
    let load = g["nodes"][0]["node"].as_str().or(g["nodes"][0]["id"].as_str()).map(str::to_string).unwrap_or_else(|| g["nodes"][0]["id"].to_string());
    let t = v.k.ok("comp", json!({"op": "add", "comp": comp, "kind": "transform", "after": load}))["node"].as_str().unwrap().to_string();
    for z in [1.0, 4.0, 8.0] {
        v.k.ok("param_set", json!({"target": t, "values": {"scale": [z, z]}}));
        let s = v.soft(Time::ZERO);
        eprintln!("{z}: {s}");
        assert!(s <= base + 1.0, "at {z} in a composition: {s} soft, {base} at once");
    }
}
/// A file waits for it.
#[test]
fn sharp_in_a_file() {
    let v = V::new("judge-vector-5", "logo.svg", SVG.as_bytes());
    v.set(json!({"zoom": 8}));
    v.k.ok("trim", json!({"op": "resize", "clip": v.clip, "edge": "tail", "delta": "-48f"}));
    let d = v.k.dir.join("out");
    std::fs::create_dir_all(&d).unwrap();
    let j = v.k.ok("render", json!({"op": "add", "path": d.join("f.png"), "settings": {"kind": "image_sequence"}}));
    let r = v.k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 60}));
    assert_eq!(r["state"], "done", "{r}");
    let files: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|f| f.path()).collect();
    assert_eq!(files.len(), 2, "{files:?}");
    for f in files {
        let i = pn_media::load_image(&f).unwrap();
        let (got, want) = edge(&i, 8.0);
        let soft = i.px[(540 * i.w) as usize..(541 * i.w) as usize].iter().filter(|p| p[1] > 0.1 && p[1] < 0.9).count();
        assert!((got - want).abs() < 0.5 + 0.09 * 8.0 && soft <= 2, "{}: {soft} soft, at {got} for {want}", f.display());
    }
}
/// The player does not wait for it: what is there shows, then the sharper picture; what is not played waits. What cannot be drawn so large is told, and
/// the part that is drawn is about as large as the frame.
#[test]
fn the_player_does_not_wait() {
    use pn_engine::frames::FrameServer;
    let v = V::new("judge-vector-4", "logo.svg", SVG.as_bytes());
    v.set(json!({"zoom": 8}));
    let (p, q) = (v.k.app.project(), v.k.app.engine.active().unwrap());
    let fs = FrameServer::default();
    let plan = |live: bool| {
        let quality = if live { pn_render::Quality::Draft } else { pn_render::Quality::High };
        pn_render::Plan::build(&p, &q, Time::ZERO, &pn_render::RenderOpts { live, quality, ..pn_render::RenderOpts::new(1920, 1080) })
    };
    let sharp = |fs: &FrameServer, plan: &pn_render::Plan| {
        let set = fs.collect(plan);
        assert!(set.faults.is_empty() && pn_render::Frames::frame(&fs.lookup(&set), plan.all_needs()[0]).is_some(), "what is there shows");
        pn_render::Frames::frame(&fs.lookup(&set), plan.all_wishes()[0])
    };
    let live = plan(true);
    assert!(live.hurried() && live.all_wishes().len() == 1 && live.all_needs().len() == 1);
    assert!(sharp(&fs, &live).is_none());
    let t = std::time::Instant::now();
    let f = loop {
        if let Some(f) = sharp(&fs, &live) {
            break f;
        }
        assert!(t.elapsed().as_secs() < 60, "the sharper picture never came");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let (w, h) = (f.planes[0].width(), f.planes[0].height());
    eprintln!("{w} x {h} of {:?}", f.crop);
    assert!(f.crop[2] >= 8.0 * 1920.0 && w < 3 * 1920 && h < 3 * 1080, "{w} x {h} of {:?}", f.crop);
    // a picture that is not played has it at once
    let fs = FrameServer::default();
    let still = plan(false);
    assert!(!still.hurried() && sharp(&fs, &still).is_some());
    // as large as it can be drawn, and said
    let huge = pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(1920, 1080) };
    let said = |z: f64, distort: f64| {
        v.set(json!({"zoom": z, "distort": distort}));
        let q = v.k.app.engine.active().unwrap();
        let (_, i) = pn_gpu::autorelease(|| v.k.app.engine.render_frame_info(&q, Time::ZERO, &huge).unwrap());
        i.warnings
    };
    assert!(said(8.0, 0.0).is_empty());
    // a lens bends all of it into the frame: all of it would have to be drawn
    let w = said(8.0, 0.2);
    assert!(w.len() == 1 && w[0].contains("seen larger than it can be drawn"), "{w:?}");
}
