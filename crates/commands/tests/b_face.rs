//! fx-beauty, "face isolation": the outline of an effect is a face that is found in the clip and followed, in rendered people whose places are known.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;

const W: u32 = 960;
const H: u32 = 540;
struct Rig {
    app: Arc<App>,
    dir: std::path::PathBuf,
    clip: String,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn at(id: usize, head: [f32; 2], size: f32) -> Place {
    Place { who: Person::cast(id), head, size }
}
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_face/{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
impl Rig {
    fn of(dir: std::path::PathBuf, file: std::path::PathBuf) -> Rig {
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clip: String::new() };
        let m = r.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
        r.clip = r.ok("place", json!({"source": {"media": m, "duration": "2"}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        r
    }
    fn still(name: &str, s: &[Place]) -> Rig {
        let dir = folder(name);
        let i = portrait(W, H, s, 1.0);
        let px = i.bgra.chunks_exact(4).map(|c| [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, 1.0]).collect();
        let f = dir.join("p.png");
        std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w: W, h: H, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        Rig::of(dir, f)
    }
    /// A movie of these people, frame by frame, made with a software encoder.
    fn movie(name: &str, n: usize, s: impl Fn(usize) -> Vec<Place>) -> Option<Rig> {
        let dir = folder(name);
        let f = dir.join("p.mp4");
        let Ok(mut child) = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "12", "-pix_fmt", "yuv420p"])
            .arg(&f)
            .stdin(Stdio::piped())
            .spawn()
        else {
            pn_base::skips::missing("ffmpeg");
            return None;
        };
        let mut pipe = child.stdin.take().unwrap();
        for i in 0..n {
            pipe.write_all(&portrait(W, H, &s(i), 1.0).bgra).unwrap()
        }
        drop(pipe);
        assert!(child.wait().unwrap().success());
        Some(Rig::of(dir, f))
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was done: {o}"),
            Err(e) => e,
        }
    }
    fn seq(&self) -> SequenceRef {
        self.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn picture(&self, t: f64) -> Vec<[f32; 4]> {
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W, H) };
        pn_gpu::autorelease(|| self.app.engine.render_frame(&self.seq(), Time::from_secs(t), &o)).unwrap().px
    }
    fn fx(&self, kind: &str, v: Value) -> String {
        self.ok("fx", json!({"op": "add", "target": self.clip, "type": kind, "values": v}))["fx"][0].as_str().unwrap().to_string()
    }
    fn effect(&self) -> Effect {
        self.seq().video[0].clips[0].fx[0].clone()
    }
}
const SMOOTH: &str = "beauty";
fn smooth() -> Value {
    json!({"amount": 100, "detail": 0, "brighten": 60})
}
fn far(a: [f32; 4], b: [f32; 4]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}
/// Of two people one face alone is worked on: the larger one, or the one that is pointed at; the other one, hands and all that has the colour of skin stay
/// as they are, to the bit.
#[test]
fn one_face_is_worked_on_and_no_other() {
    let (a, b) = (([0.27f32, 0.42f32], 0.26f32), ([0.74f32, 0.46f32], 0.2f32));
    let r = Rig::still("two", &[at(1, a.0, a.1), at(2, b.0, b.1)]);
    let bare = r.picture(1.0);
    let f = r.fx(SMOOTH, smooth());
    let full = r.picture(1.0);
    // beauty alone works on both
    let reach = |px: &[[f32; 4]], head: [f32; 2], size: f32, inner: bool| {
        let mut m = (0f32, 0);
        for y in 0..H as usize {
            for x in 0..W as usize {
                // (a face is about 1.45 heads' sizes high: the skin of it, and all that is further away than three times that)
                let d = (((x as f32 + 0.5) / W as f32 - head[0]) * W as f32 / H as f32 / (0.36 * size)).hypot(((y as f32 + 0.5) / H as f32 - head[1]) / (0.5 * size));
                let i = y * W as usize + x;
                if inner && d < 1.0 || !inner && d > 3.0 {
                    m.0 = m.0.max(far(px[i], bare[i]));
                    m.1 += (far(px[i], bare[i]) > 0.01) as u32
                }
            }
        }
        m
    };
    assert!(reach(&full, a.0, a.1, true).1 > 300 && reach(&full, b.0, b.1, true).1 > 300, "both without an outline: {:?} {:?}", reach(&full, a.0, a.1, true), reach(&full, b.0, b.1, true));
    for (point, (one, other)) in [(None, (a, b)), (Some([b.0[0], b.0[1]]), (b, a)), (Some([a.0[0], a.0[1]]), (a, b))] {
        let mut q = json!({"op": "add", "target": f, "shape": "face"});
        if let Some(p) = point {
            q["point"] = json!(p)
        }
        let o = r.ok("mask", q);
        let face: Vec<f64> = o["face"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        println!("FACE {o}");
        assert!((face[0] - one.0[0] as f64).abs() < 0.04 && o["others"] == 1, "{o}");
        let px = r.picture(1.0);
        let (worked, rest, second) = (reach(&px, one.0, one.1, true), reach(&px, one.0, one.1, false), reach(&px, other.0, other.1, true));
        println!("{point:?}: {worked:?} in it, {rest:?} away from it, {second:?} in the other one");
        assert!(worked.1 as f32 > 0.8 * reach(&full, one.0, one.1, true).1 as f32, "the face itself");
        assert!(rest.0 < 1e-3 && second.0 < 1e-3, "{rest:?} {second:?}");
        let m = r.ok("mask", json!({"op": "get", "target": f}));
        assert_eq!(m["shapes"].as_array().map(Vec::len), Some(1), "{m}");
        // a second one is refused: they move together
        assert!(r.no("mask", json!({"op": "add", "target": f, "shape": "face"})).contains("move together"));
        r.ok("mask", json!({"op": "delete", "target": f, "shape": m["shapes"][0]["id"].to_string()}));
        assert!(r.picture(1.0) == full);
    }
}
/// The face moves, comes nearer and leaves: the outline is where it is, as large as it is, and nowhere when it is gone.
#[test]
fn the_outline_stays_on_the_face() {
    // it walks to the right and grows; from frame 34 on there is nobody
    let head = |i: usize| ([0.3 + 0.010 * i as f32, 0.42 + 0.02 * (i as f32 * 0.2).sin()], 0.2 + 0.002 * i as f32);
    let Some(r) = Rig::movie("walk", 50, |i| if i < 34 { vec![at(1, head(i).0, head(i).1)] } else { vec![] }) else { return };
    // (something that is seen wherever it works)
    let f = r.fx("invert", json!({}));
    let o = r.ok("mask", json!({"op": "add", "target": f, "shape": "face"}));
    println!("FACE {o}");
    assert!((30..=36).contains(&o["seen"]["frames"].as_u64().unwrap()) && o["seen"]["of"] == 50, "{o}");
    let e = r.effect();
    let s = schemas::window();
    let face: Vec<f32> = o["face"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let mut worst = (0f32, 0f32);
    for i in 1..32 {
        let t = FrameRate::new(25, 1).from_frame(i as i64);
        let (p, k) = (e.mask_params.value(s, "track_pos", t), e.mask_params.float(s, "track_scale", t));
        let (h, size) = head(i);
        worst = (worst.0.max((face[0] + p[0] - h[0]).abs()), worst.1.max((k * face[3] / (1.45 * size) - 1.0).abs()));
    }
    println!("worst: {:.3} of the width beside the face, {:.2} of its size", worst.0, worst.1);
    assert!(worst.0 < 0.03 && worst.1 < 0.3, "{worst:?}");
    // where it grows the outline does
    let grow = e.mask_params.float(s, "track_scale", Time::from_secs(30.0 / 25.0)) / e.mask_params.float(s, "track_scale", Time::from_secs(2.0 / 25.0));
    assert!((grow / (head(30).1 / head(2).1) - 1.0).abs() < 0.12, "{grow}");
    // gone: the effect does nothing, at once and to the end; while it is there it does
    let away = |i: i64| e.mask_params.value(s, "track_pos", FrameRate::new(25, 1).from_frame(i))[0];
    assert!(away(32) < 1.0 && (35..50).all(|i| away(i) > 3.0), "{} {}", away(32), away(36));
    let there = r.picture(20.0 / 25.0);
    let gone = r.picture(44.0 / 25.0);
    let full = {
        r.ok("fx", json!({"op": "disable", "fx": f}));
        r.picture(44.0 / 25.0)
    };
    assert!(gone.iter().zip(&full).all(|(a, b)| far(*a, *b) < 1e-3));
    let plain = r.picture(20.0 / 25.0);
    let n = there.iter().zip(&plain).filter(|(a, b)| far(**a, **b) > 0.05).count();
    assert!(n > 8_000, "{n} pixels of the face");
}
/// What has no face says so, and nothing is written; tracks, timelines and groups are refused with the reason.
#[test]
fn what_has_no_face_says_so() {
    let r = Rig::still("nobody", &[]);
    let f = r.fx(SMOOTH, json!({}));
    let before = r.app.engine.doc.revision();
    let e = r.no("mask", json!({"op": "add", "target": f, "shape": "face"}));
    assert!(e.contains("no face was found") && e.contains("ellipse"), "{e}");
    assert_eq!(r.app.engine.doc.revision(), before);
    let t = r.ok("fx", json!({"op": "add", "target": "timeline", "type": SMOOTH}))["fx"][0].as_str().unwrap().to_string();
    assert!(r.no("mask", json!({"op": "add", "target": t, "shape": "face"})).contains("one clip"));
    assert!(r.no("mask", json!({"op": "add", "target": "fx:99999", "shape": "face"})).contains("fx:99999"));
    let r = Rig::still("one", &[at(1, [0.4, 0.42], 0.24)]);
    let f = r.fx(SMOOTH, json!({}));
    let e = r.no("mask", json!({"op": "add", "target": f, "shape": "face", "point": [0.9, 0.9]}));
    assert!(e.contains("no face at"), "{e}");
    // one step, taken back as one
    let n = r.app.engine.doc.history().len();
    r.ok("mask", json!({"op": "add", "target": f, "shape": "face", "invert": true}));
    assert!(r.app.engine.doc.history().len() == n + 1 && r.effect().masks[0].invert);
    assert!(r.app.engine.doc.undo());
    assert!(r.effect().masks.is_empty() && r.effect().mask_params.is_empty());
}
