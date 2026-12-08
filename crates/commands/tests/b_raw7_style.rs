//! fx-artistic, "model-based style transfer with temporal stability": the effect `style_transfer` with models of the person's own (Core ML, .mlmodel). The models are written here, number by
//! number (Core ML specification, coremltools' Model.proto and NeuralNetwork.proto): one that gives each colour to another channel, whose work is known, and one that makes much of every
//! grain, whose pictures flicker by themselves. Flicker is what changes from one frame to the next where the film shows the same.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

#[path = "common/style_model.rs"]
mod style_model;
use style_model::*;

const W: usize = 256;
const H: usize = 144;
type Px = Vec<[f32; 4]>;
// ------------------------------------------------------------------ films
fn noise(x: usize, y: usize, t: usize) -> f32 {
    let h = hash64(&[(x as u32).to_le_bytes(), (y as u32).to_le_bytes(), (t as u32).to_le_bytes()].concat(), 7);
    (h >> 40) as f32 / (1u64 << 24) as f32 - 0.5
}
/// Something to see: soft shapes and a fine pattern, at a place that moves.
fn scene(x: f32, y: f32) -> [f32; 3] {
    let s = |a: f32, b: f32, p: f32| 0.5 + 0.5 * (x * a + y * b + p).sin();
    let fine = 0.06 * ((x * 0.9).sin() * (y * 0.8).cos());
    [0.25 + 0.5 * s(0.05, 0.02, 0.0) + fine, 0.25 + 0.45 * s(-0.03, 0.06, 1.0) + fine, 0.3 + 0.4 * s(0.02, -0.05, 2.0) + fine]
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clip: String,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        // (the folder that it made, by its name)
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// A movie of `frames` frames (a software encoder), every pixel by `px(x, y, frame)`, and a clip of all of it, in a project that gives pictures as they are.
    fn film(name: &str, frames: usize, px: impl Fn(usize, usize, usize) -> [f32; 3]) -> Option<Rig> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_raw7_style/{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.mp4");
        let args = ["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "256x144", "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-qp", "4", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"];
        let Ok(mut child) = Command::new("ffmpeg").args(args).arg(&file).stdin(Stdio::piped()).spawn() else {
            pn_base::skips::missing("ffmpeg");
            let _ = std::fs::remove_dir(&dir);
            return None;
        };
        let mut pipe = child.stdin.take().unwrap();
        for t in 0..frames {
            let v: Vec<u8> = (0..W * H).flat_map(|i| px(i % W, i / W, t).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
            pipe.write_all(&v).unwrap()
        }
        drop(pipe);
        assert!(child.wait().unwrap().success());
        let _home = Home::new();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: W as u32, height: H as u32, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clip: String::new(), _home };
        let m = r.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
        r.clip = r.ok("place", json!({"source": {"media": m, "duration": format!("{frames}f")}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        Some(r)
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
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
    fn file(&self, name: &str, b: &[u8]) -> PathBuf {
        let f = self.dir.join(name);
        std::fs::write(&f, b).unwrap();
        f
    }
    /// The model comes to this Mac, and the effect onto the clip.
    fn style(&self, name: &str, b: &[u8], v: Value) -> String {
        self.ok("model", json!({"op": "install", "path": self.file(name, b)}));
        self.ok("fx", json!({"op": "add", "target": self.clip, "type": "style_transfer", "values": v}))["fx"][0].as_str().unwrap().to_string()
    }
    fn set(&self, f: &str, v: Value) {
        self.ok("param_set", json!({"target": f, "values": v}));
    }
    fn frame(&self, i: i64) -> (Px, Vec<String>) {
        let q = self.app.engine.doc.snapshot().active().unwrap().clone();
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
        let (f, info) = pn_gpu::autorelease(|| self.app.engine.render_frame_info(&q, FrameRate::new(25, 1).from_frame(i), &o)).unwrap();
        (f.px, info.warnings)
    }
    fn picture(&self, i: i64) -> Px {
        let (p, w) = self.frame(i);
        assert!(w.is_empty(), "{w:?}");
        p
    }
}
/// The mean difference of two pictures, the second looked at `dx` pixels further to the right, without a border.
fn differ(a: &Px, b: &Px, dx: usize) -> f32 {
    let (mut s, mut k) = (0.0, 0);
    for y in 8..H - 8 {
        for x in 8..W - 8 - dx - 16 {
            for c in 0..3 {
                s += (a[y * W + x][c] - b[y * W + x + dx][c]).abs();
                k += 1
            }
        }
    }
    s / k as f32
}
#[test]
fn the_picture_is_what_the_model_makes_of_it() {
    let Some(r) = Rig::film("golden", 8, |x, y, _| scene(x as f32, y as f32)) else { return };
    let was = r.picture(3);
    let f = r.style("Turned.mlmodel", &turned(W, H), json!({"stability": 0}));
    let want: Px = was.iter().map(|c| [c[1], c[2], c[0], 1.0]).collect();
    let now = r.picture(3);
    let worst = now.iter().zip(&want).flat_map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs())).fold(0.0f32, f32::max);
    // (the model sees bytes)
    assert!(differ(&now, &want, 0) < 0.003 && worst < 0.02, "{} {worst}", differ(&now, &want, 0));
    // half of it
    r.set(&f, json!({"mix": 50}));
    let half: Px = was.iter().zip(&now).map(|(a, b)| std::array::from_fn(|c| 0.5 * (a[c] + b[c]))).collect();
    assert!(differ(&r.picture(3), &half, 0) < 0.002);
    // its own colours, as bright as the style is
    r.set(&f, json!({"mix": 100, "keep_colors": true}));
    let kept = r.picture(3);
    let hue = |c: &[f32; 4]| [c[0] - c[1], c[1] - c[2]];
    let off = kept.iter().zip(&was).map(|(a, b)| (hue(a)[0] - hue(b)[0]).abs() + (hue(a)[1] - hue(b)[1]).abs()).sum::<f32>() / was.len() as f32;
    let luma = |c: &[f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let bright = kept.iter().zip(&now).map(|(a, b)| (luma(a) - luma(b)).abs()).sum::<f32>() / was.len() as f32;
    assert!(off < 0.05 && bright < 0.02 && differ(&kept, &now, 0) > 0.05, "{off} {bright}");
    // with the frames beside it, where nothing moves: the same
    r.set(&f, json!({"keep_colors": false, "stability": 100}));
    assert!(differ(&r.picture(3), &want, 0) < 0.004);
}
/// A model of another shape than the picture sees all of it, undistorted, and what it makes lies where it was.
#[test]
fn a_model_of_another_shape() {
    let spot = |x: usize, y: usize| if (x as i32 - 200).pow(2) + (y as i32 - 40).pow(2) < 100 { 0.6 } else { 0.0 };
    let Some(r) = Rig::film("shape", 4, |x, y, _| { let c = scene(x as f32 * 0.5, y as f32 * 0.5); [0.05 * c[0], 0.05 * c[1] + spot(x, y), 0.05 * c[2]] }) else { return };
    let was = r.picture(1);
    for (w, h) in [(192, 192), (320, 128)] {
        let f = r.style(&format!("Turned {w}.mlmodel"), &turned(w, h), json!({"stability": 0}));
        r.ok("model", json!({"op": "use", "id": format!("style.turned-{w}")}));
        let now = r.picture(1);
        let want: Px = was.iter().map(|c| [c[1], c[2], c[0], 1.0]).collect();
        assert!(differ(&now, &want, 0) < 0.012, "{w}x{h}: {}", differ(&now, &want, 0));
        // the middle of the spot, which is in red now
        let middle = |p: &Px, c: usize| {
            let (mut sx, mut sy, mut s) = (0.0, 0.0, 0.0);
            for y in 20..60 {
                for x in 180..220 {
                    let v = (p[y * W + x][c] - 0.45).max(0.0);
                    (sx, sy, s) = (sx + x as f32 * v, sy + y as f32 * v, s + v)
                }
            }
            [sx / s, sy / s]
        };
        let (a, b) = (middle(&was, 1), middle(&now, 0));
        assert!((a[0] - b[0]).abs() < 0.3 && (a[1] - b[1]).abs() < 0.3, "{w}x{h}: {a:?} {b:?}");
        r.ok("fx", json!({"op": "remove", "fx": f}));
    }
    // as far across as down: a spot that a model makes soft is round
    for (w, h) in [(192, 192), (320, 128)] {
        let f = r.style(&format!("Soft {w}.mlmodel"), &soft(w, h), json!({"stability": 0}));
        r.ok("model", json!({"op": "use", "id": format!("style.soft-{w}")}));
        let now = r.picture(1);
        let (mut xx, mut yy) = (0.0, 0.0);
        for y in 10..70 {
            for x in 170..230 {
                let v = (now[y * W + x][1] - 0.1).max(0.0);
                (xx, yy) = (xx + v * (x as f32 - 200.0).powi(2), yy + v * (y as f32 - 40.0).powi(2))
            }
        }
        assert!((xx / yy - 1.0).abs() < 0.08 && xx > 100.0, "{w}x{h}: {xx} {yy}");
        r.ok("fx", json!({"op": "remove", "fx": f}));
    }
}
/// Flicker is bound: of a grain that the model makes much of, at most 0.4 of it is left, standing and moving.
#[test]
fn a_steady_style_flickers_less() {
    for (name, dx) in [("stands", 0), ("moves", 3)] {
        let Some(r) = Rig::film(name, 12, |x, y, t| { let c = scene((x + W - t * dx) as f32, y as f32); c.map(|v| v + 0.06 * noise(x, y, t)) }) else { return };
        let f = r.style("Harsh.mlmodel", &harsh(W, H), json!({"stability": 0}));
        let of = |s: i32| {
            r.set(&f, json!({"stability": s}));
            let p: Vec<Px> = (4..7).map(|i| r.picture(i)).collect();
            0.5 * (differ(&p[0], &p[1], dx) + differ(&p[1], &p[2], dx))
        };
        let (bare, some, most) = (of(0), of(60), of(100));
        println!("{name}: {bare}, {some}, {most}");
        assert!(bare > 0.03, "{name}: it flickers by {bare} by itself");
        assert!(most < 0.4 * bare && most <= some && some < 0.5 * bare, "{name}: {bare}, {some}, {most}");
    }
}
/// What is steady stays sharp: where a film without grain moves, the frames beside it are taken from where they show the same; and over a cut nothing is taken.
#[test]
fn what_moves_is_not_smeared() {
    let Some(r) = Rig::film("sharp", 14, |x, y, t| scene((x + W - t * 5) as f32, y as f32 + if t >= 8 { 4000.0 } else { 0.0 }).map(|v| if t >= 8 { 1.0 - v } else { v })) else { return };
    let f = r.style("Turned.mlmodel", &turned(W, H), json!({"stability": 0}));
    let bare: Vec<Px> = [4, 7, 8].map(|i| r.picture(i)).into();
    r.set(&f, json!({"stability": 100}));
    for (i, was) in [4, 7, 8].into_iter().zip(&bare) {
        let d = differ(&r.picture(i), was, 0);
        println!("frame {i}: {d}");
        assert!(d < 0.008, "frame {i}: {d}");
    }
}
#[test]
fn it_is_asked_for_and_taken() {
    let Some(r) = Rig::film("asked", 4, |x, y, _| scene(x as f32, y as f32)) else { return };
    let add = json!({"op": "add", "target": r.clip, "type": "style_transfer"});
    assert!(r.no("fx", add.clone()).contains("there is no model for style transfer on this Mac"));
    // what is no style
    for (name, b, why) in [
        ("none.mlmodel", b"hello".to_vec(), "no model of Core ML"),
        ("flat.mlmodel", [n(1, 1), b(2, &[b(1, &image("image", 256, 256)), b(10, &[b(1, b"label"), b(3, &b(3, &[]))].concat())].concat())].concat(), "no style"),
        ("wants.mlmodel", [n(1, 1), b(2, &[b(1, &image("image", 256, 256)), b(1, &[b(1, b"age"), b(3, &b(2, &[]))].concat()), b(10, &image("o", 256, 256))].concat())].concat(), "wants 'age' besides a picture"),
        ("other.mlmodel", [n(1, 1), b(2, &[b(1, &image("image", 256, 256)), b(10, &image("o", 512, 256))].concat())].concat(), "a style keeps the size"),
        ("small.mlmodel", turned(16, 16), "64 to 2048 pixels"),
    ] {
        let e = r.no("model", json!({"op": "install", "path": r.file(name, &b)}));
        assert!(e.contains(why), "{name}: {e}");
    }
    let was = r.picture(1);
    let o = r.ok("model", json!({"op": "install", "path": r.file("My Painting.mlmodel", &turned(W, H))}));
    assert_eq!((&o["installed"]["id"], &o["installed"]["by"], &o["installed"]["licence"]), (&json!("style.my-painting"), &json!("Somebody"), &json!("Anybody may use it for anything.")), "{o}");
    r.ok("model", json!({"op": "install", "path": r.file("Another.mlmodel", &harsh(W, H))}));
    // the first by id, in the same step; what it is called in the credentials
    let before = r.app.engine.doc.history().len();
    let o = r.ok("fx", add);
    assert_eq!((&o["network"]["uses"], &o["network"]["others"]), (&json!("style.another"), &json!(["style.my-painting"])), "{o}");
    assert_eq!(r.app.engine.doc.history().len(), before + 1);
    let harsh = r.picture(1);
    r.ok("model", json!({"op": "use", "id": "style.my-painting"}));
    let turned = r.picture(1);
    assert!(differ(&harsh, &was, 0) > 0.05 && differ(&turned, &was, 0) > 0.05 && differ(&turned, &harsh, 0) > 0.05);
    let c = r.ok("deliver", json!({"op": "credentials"})).to_string();
    assert!(c.contains("My Painting (style transfer)") && c.contains("style"), "{c}");
    // gone from this Mac: the picture as it was, and what is missing
    r.ok("model", json!({"op": "remove", "id": "style.my-painting"}));
    let (p, w) = r.frame(1);
    assert!(differ(&p, &was, 0) == 0.0 && w.iter().any(|w| w.contains("My Painting for style transfer cannot be used")), "{w:?}");
    // and back, one step at a time
    r.ok("history", json!({"op": "undo"}));
    r.ok("history", json!({"op": "undo"}));
    assert!(r.app.project().networks.is_empty() && r.picture(1) == was);
}
/// A model that another program damaged fails with words, and takes nothing with it.
#[test]
fn a_model_that_core_ml_does_not_take() {
    let Some(r) = Rig::film("bad", 3, |x, y, _| scene(x as f32, y as f32)) else { return };
    let was = r.picture(1);
    let mut m = turned(W, H);
    let at = m.len() - 60;
    m.truncate(at);
    // (its description is whole, its layers are not)
    let whole = turned(W, H);
    let desc = whole.windows(2).position(|w| w == [0xa2, 0x1f]).unwrap_or(0);
    let broken = [&whole[..desc], &b(500, &b(1, b"\x0a\x03one"))[..]].concat();
    r.style("Broken.mlmodel", &broken, json!({}));
    let (p, w) = r.frame(1);
    assert!(p == was && w.iter().any(|w| w.contains("cannot be used")), "{w:?}");
}
