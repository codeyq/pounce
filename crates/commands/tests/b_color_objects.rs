//! color-object-mask by commands, on drawn people whose places are known: found by its name, followed, mended by hand, refined, and rendered as a matte.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
mod common;
use common::*;
use people::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;

const W: u32 = 640;
const H: u32 = 360;
const N: usize = 12;
fn cast(i: usize) -> [Place; 2] {
    [Place { who: Person::cast(0), head: [0.28 + 0.006 * i as f32, 0.40], size: 0.14 }, Place { who: Person::cast(1), head: [0.72 - 0.005 * i as f32, 0.43], size: 0.14 }]
}
fn filmed() -> Option<PathBuf> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/objects");
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.canonicalize().ok()?.join("two.mp4");
    if out.is_file() {
        return Some(out);
    }
    let tmp = out.with_file_name(format!("two-{}.mp4", std::process::id()));
    let c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "10", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .stdin(std::process::Stdio::piped())
        .spawn();
    let Ok(mut c) = c else {
        pn_base::skips::missing("ffmpeg");
        return None;
    };
    let mut pipe = c.stdin.take()?;
    for i in 0..N {
        pipe.write_all(&portrait(W, H, &cast(i), 1.0).bgra).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(())?;
    std::fs::rename(&tmp, &out).ok()?;
    Some(out)
}
struct F {
    k: Kit,
    c: Id,
    n: Id,
    _home: Home,
}
fn made(name: &str) -> Option<F> {
    let file = filmed()?;
    let _home = Home::new();
    set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/objects/cache")));
    let k = empty(name);
    let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("timeline", json!({"op": "from_media", "name": "T", "media": [m]}));
    let c = k.p().active().unwrap().video[0].clips[0].id;
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}))["node"].as_u64().unwrap();
    Some(F { k, c, n, _home })
}
impl F {
    fn node(&self) -> String {
        format!("node:{}/{}", self.c, self.n)
    }
    fn window(&self) -> Window {
        self.k.p().active().unwrap().clip(self.c).unwrap().grade.as_ref().unwrap().node(self.n).unwrap().windows[0].clone()
    }
    fn key(&self, i: usize) -> Vec<f32> {
        let q = self.k.app.engine.active().unwrap();
        let o = pn_render::RenderOpts { key: Some((self.c, self.n)), ..pn_render::RenderOpts::new(W, H) };
        self.k.app.engine.render_frame(&q, q.rate.from_frame(i as i64), &o).unwrap().px.iter().map(|p| p[0]).collect()
    }
}
/// Where somebody is drawn.
fn truth(who: &[Place]) -> Vec<bool> {
    let (a, b) = (portrait(W, H, who, 1.0), portrait(W, H, &[], 1.0));
    let was: Vec<bool> = a.bgra.chunks(4).zip(b.bgra.chunks(4)).map(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 2)).collect();
    // (a pixel of somebody that has the colour of the backdrop lies among others of them)
    (0..was.len()).map(|i| {
        let (x, y) = (i % W as usize, i / W as usize);
        was[i] || x > 0 && y > 0 && x + 1 < W as usize && y + 1 < H as usize && (0..9).filter(|k| was[(y + k / 3 - 1) * W as usize + x + k % 3 - 1]).count() >= 6
    }).collect()
}
fn iou(k: &[f32], t: &[bool]) -> f64 {
    let (mut i, mut u) = (0.0, 0.0);
    for (k, t) in k.iter().zip(t) {
        let t = *t as u8 as f64;
        i += t.min(*k as f64);
        u += t.max(*k as f64);
    }
    i / u
}
/// By their name, and one by a click: the key of the node is where they are, 0.90 of what both cover and more, in every frame, and does not flicker.
#[test]
fn what_is_named_is_found_and_stays_found() {
    let Some(f) = made("objects-named") else { return };
    let clip = format!("clip:{}", f.c);
    for (name, how, who) in [("text", json!({"text": "people"}), vec![0usize, 1]), ("click", json!({"point": [0.72, 0.43]}), vec![1]), ("人物", json!({"text": "人物"}), vec![0, 1])] {
        let mut a = json!({"op": "object", "clip": clip, "target": f.node(), "at": "0f"});
        a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
        let o = f.k.ok("mask", a);
        assert_eq!(o["windows"].as_array().unwrap().len(), who.len(), "{name}: {o}");
        let (mut low, mut step, mut before) = (1.0f64, 0.0f64, None);
        for i in 0..N {
            let c = cast(i);
            let t = truth(&who.iter().map(|k| c[*k]).collect::<Vec<_>>());
            let k = f.key(i);
            low = low.min(iou(&k, &t));
            let share = k.iter().sum::<f32>() as f64 / t.iter().filter(|x| **x).count() as f64;
            if let Some(b) = before {
                step = step.max((share - b as f64).abs())
            }
            before = Some(share);
        }
        println!("{name}: {low:.4} and more, the share changes by {step:.4} at most");
        assert!(low >= 0.90 && step <= 0.02, "{name}: {low} {step}");
        f.k.app.engine.doc.undo();
    }
    // what is not there is said, with what is
    let e = f.k.no("mask", json!({"op": "object", "clip": clip, "text": "bicycle", "at": "0f"}));
    assert!(e.contains("is called 'bicycle'") && e.contains("person"), "{e}");
    // the window of a group is of everybody in each of its clips: a name is not passed over
    let g = f.k.ok("grade_group", json!({"op": "add", "clips": [clip], "name": "G"}))["group"].as_str().unwrap().to_string();
    let e = f.k.no("mask", json!({"op": "object", "target": g, "text": "person"}));
    assert!(e.contains("text") && e.contains("one clip"), "{e}");
    f.k.app.engine.doc.undo();
    let e = f.k.no("mask", json!({"op": "object", "clip": clip, "text": " ", "at": "0f"}));
    assert!(e.contains("text"), "{e}");
    let e = f.k.no("mask", json!({"op": "object", "clip": clip, "text": "person", "point": [0.5, 0.5]}));
    assert!(e.contains("text"), "{e}");
}
/// Mended by hand: one step, taken back, saved, in one frame or in many; only of outlines of one clip.
#[test]
fn a_mask_is_mended_and_refined() {
    let Some(f) = made("objects-paint") else { return };
    let clip = format!("clip:{}", f.c);
    let w = f.k.ok("mask", json!({"op": "object", "clip": clip, "point": [0.28, 0.40], "target": f.node(), "at": "0f"}))["window"].as_str().unwrap().to_string();
    let was = f.key(4);
    let at = |x: f32, y: f32| (y * H as f32) as usize * W as usize + (x * W as f32) as usize;
    let head = cast(4)[0].head;
    assert!(was[at(head[0], head[1])] > 0.95 && was[at(0.5, 0.1)] < 0.05);
    let n = f.k.app.engine.doc.position().0;
    let o = f.k.ok("mask", json!({"op": "paint", "target": w, "points": [[0.45, 0.1], [0.55, 0.1]], "radius": 0.04, "at": "4f"}));
    assert_eq!((f.k.app.engine.doc.position().0, o["strokes"].as_u64()), (n + 1, Some(1)));
    f.k.ok("mask", json!({"op": "paint", "target": w, "points": [head], "erase": true, "soft": 0, "at": "4f"}));
    let k = f.key(4);
    assert!(k[at(0.5, 0.1)] > 0.95 && k[at(head[0], head[1])] < 0.05);
    assert!(f.key(5)[at(0.5, 0.1)] < 0.05, "in one frame alone");
    f.k.ok("mask", json!({"op": "paint", "target": w, "points": [[0.5, 0.1]], "from": "0f", "to": "8f", "at": "4f"}));
    assert_eq!((f.window().paint[2].first, f.window().paint[2].last, f.window().paint[2].frame), (0, 7, 4));
    let p: Project = serde_json::from_value(serde_json::to_value(&*f.k.p()).unwrap()).unwrap();
    assert_eq!(p.active().unwrap().clip(f.c).unwrap().grade, f.k.p().active().unwrap().clip(f.c).unwrap().grade);
    // those of a frame, and all of them
    f.k.ok("mask", json!({"op": "paint", "target": w, "points": [[0.6, 0.1]], "at": "2f"}));
    let o = f.k.ok("mask", json!({"op": "paint_clear", "target": w, "at": "4f"}));
    assert_eq!((o["removed"].as_u64(), f.window().paint.len(), f.window().paint[0].frame), (Some(3), 1, 2));
    f.k.app.engine.doc.undo();
    assert_eq!(f.window().paint.len(), 4);
    f.k.ok("mask", json!({"op": "paint_clear", "target": w}));
    assert_eq!(f.key(4), was);
    let e = f.k.no("mask", json!({"op": "paint_clear", "target": w}));
    assert!(e.contains("no strokes"), "{e}");
    // refined as the key of a qualifier is, and keyed
    let area = |k: &[f32]| k.iter().sum::<f32>();
    f.k.ok("param_set", json!({"target": w, "values": {"matte_grow": 5}}));
    assert!(area(&f.key(4)) > area(&was) * 1.05);
    f.k.ok("keyframe", json!({"op": "add", "target": w, "param": "matte_grow", "at": "0f", "value": 0}));
    f.k.ok("keyframe", json!({"op": "add", "target": w, "param": "matte_grow", "at": "8f", "value": 10}));
    assert!(area(&f.key(8)) > area(&f.key(4)) && area(&f.key(4)) > area(&f.key(1)));
    for (a, why) in [
        (json!({"op": "paint", "target": w}), "points"),
        (json!({"op": "paint", "target": w, "points": [[0.5, 0.5]], "radius": 4}), "radius"),
        (json!({"op": "paint", "target": f.node(), "points": [[0.5, 0.5]]}), "not a window"),
        (json!({"op": "paint", "target": "window:999", "points": [[0.5, 0.5]]}), "999"),
    ] {
        let e = f.k.no("mask", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    let c = f.k.ok("grade_node", json!({"op": "window_add", "node": f.node(), "shape": "circle"}))["window"].as_str().unwrap().to_string();
    let e = f.k.no("mask", json!({"op": "paint", "target": c, "points": [[0.5, 0.5]]}));
    assert!(e.contains("is no outline"), "{e}");
    let e = f.k.no("param_set", json!({"target": c, "values": {"matte_grow": 5}}));
    assert!(e.contains("of the mask of an outline"), "{e}");
}
/// The key of a node is rendered as a picture: a still and a movie, what is seen in the viewer with the key shown; by a job too, and refused where there is none.
#[test]
fn a_matte_is_rendered() {
    let Some(f) = made("objects-render") else { return };
    let clip = format!("clip:{}", f.c);
    let w = f.k.ok("mask", json!({"op": "object", "clip": clip, "text": "person", "target": f.node(), "at": "0f"}))["window"].as_str().unwrap().to_string();
    let path = f.k.dir.join("matte.png");
    let render = |p: &PathBuf, set: Value| {
        let mut all = json!({"kind": "still", "image_format": "png16"});
        all.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
        let j = f.k.ok("render", json!({"op": "add", "path": p, "from": "4f", "to": "5f", "settings": all, "overwrite": true}))["job"].clone();
        loop {
            let r = f.k.ok("job", json!({"op": "wait", "job": j, "timeout": 25}));
            if !matches!(r["state"].as_str(), Some("queued" | "running")) {
                assert_eq!(r["state"], "done", "{r}");
                break;
            }
        }
    };
    for of in [f.node(), w.clone()] {
        render(&path, json!({"matte_of": of}));
        let img = pn_media::load_image(&path).unwrap();
        let k = f.key(4);
        let off = img.px.iter().zip(&k).map(|(a, b)| (a[0] - b).abs().max((a[1] - b).abs())).fold(0.0, f32::max);
        assert!(off < 0.02, "{of}: {off}");
        let t = truth(&cast(4));
        assert!(iou(&img.px.iter().map(|p| p[0]).collect::<Vec<_>>(), &t) >= 0.90);
    }
    // the picture, without it
    render(&path, json!({"matte_of": "none"}));
    let img = pn_media::load_image(&path).unwrap();
    assert!(img.px.iter().any(|p| (p[0] - p[2]).abs() > 0.05), "the picture has colours");
    // a job of the queue that has it, as it is told
    f.k.ok("param_set", json!({"target": "job:0", "values": {"matte_of": f.node()}}));
    assert_eq!(f.k.ok("param_get", json!({"target": "job:0"}))["values"]["matte_of"], f.node());
    for (v, why) in [(json!("node:999/1"), "is not a node of"), (json!("clip:1"), "is not a node of"), (json!(3), "matte_of")] {
        let e = f.k.no("render", json!({"op": "add", "path": path, "settings": {"kind": "still", "image_format": "png16", "matte_of": v}, "overwrite": true}));
        assert!(e.contains(why), "{v}: {e}");
        let e = f.k.no("param_set", json!({"target": "job:0", "values": {"matte_of": v}}));
        assert!(e.contains(why), "{v}: {e}");
    }
    let e = f.k.no("render", json!({"op": "add", "path": f.k.dir.join("each.mov"), "settings": {"matte_of": f.node(), "mode": "individual"}, "overwrite": true}));
    assert!(e.contains("one file"), "{e}");
    let e = f.k.no("render", json!({"op": "add", "path": f.k.dir.join("a.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "matte_of": f.node()}, "overwrite": true}));
    assert!(e.contains("no picture"), "{e}");
    // a node that is gone is not rendered as if it were the picture
    let j = f.k.ok("render", json!({"op": "add", "path": f.k.dir.join("later.png"), "from": "4f", "to": "5f", "start": false, "settings": {"kind": "still", "image_format": "png16", "matte_of": f.node()}}))["job"].clone();
    f.k.ok("grade_node", json!({"op": "remove", "clip": clip, "node": f.n}));
    let told = f.k.ok("param_get", json!({"target": j, "params": ["matte_of"], "all": true}))["params"][0]["value"].clone();
    assert!(told.as_str().unwrap().ends_with("(gone)"), "{told}");
    let c = f.k.ok("render", json!({"op": "check", "job": j}));
    assert!(c.to_string().contains("is not a node of"), "{c:#}");
    let e = f.k.no("render", json!({"op": "start", "job": j}));
    assert!(e.contains("is not a node of"), "{e}");
    assert!(!f.k.dir.join("later.png").exists());
}
