//! color-live: a simulated input (a camera that is none) is graded as a clip; it is held; a snapshot on the timeline with the same grade is the picture of
//! the live grade; the grade goes out as a LUT; its sound is heard. Nothing of this Mac is opened.
use pn_audio::record::Fake;
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::capture::{FakeEye, Fakes};
use pn_media::PixelBuffer;
use pn_model::Clip;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const W: u32 = 320;
const H: u32 = 180;
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    eye: Arc<FakeEye>,
    mic: Arc<Fake>,
    go: Arc<AtomicBool>,
    n: Arc<AtomicU64>,
    _home: Home,
}
/// A picture with a ramp, colours and a mark that moves: its number says where.
fn picture(n: u64) -> PixelBuffer {
    let mut b = PixelBuffer::new(W, H, pn_gpu::fourcc(b"420v")).unwrap();
    b.map_write(0, |p, row| {
        for y in 0..H as usize {
            for x in 0..W as usize {
                p[y * row + x] = if (x as u64 + 4 * n) % W as u64 / 8 == 0 { 230 } else { (20 + x * 200 / W as usize) as u8 }
            }
        }
    })
    .unwrap();
    b.map_write(1, |p, row| {
        for y in 0..H as usize / 2 {
            for x in 0..W as usize / 2 {
                (p[y * row + 2 * x], p[y * row + 2 * x + 1]) = ((90 + y) as u8, (160 - x / 2) as u8)
            }
        }
    })
    .unwrap();
    b.freeze()
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("live-grade-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film.pounce")})).unwrap();
    app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [W, H]})).unwrap();
    let k = Kit { app, dir, eye: FakeEye::new("camera:stick", W, H), mic: Fake::new(2, 48000.0), go: Arc::new(AtomicBool::new(true)), n: Arc::default(), _home: home };
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![k.eye.clone()], microphone: Some(k.mic.clone()), system: None }));
    k.app.doors.set(&[Door::Capture]);
    // the input: thirty pictures a second, each another
    let (eye, go, n) = (k.eye.clone(), k.go.clone(), k.n.clone());
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(60);
        while go.load(Ordering::Acquire) && Instant::now() < end {
            let i = n.fetch_add(1, Ordering::AcqRel);
            eye.push(&picture(i), pn_audio::device::host_time_ns());
            std::thread::sleep(Duration::from_millis(33))
        }
    });
    k
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.go.store(false, Ordering::Release);
        self.app.engine.live_in.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    fn by(&self, actor: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, "capture", a).map(|o| o.json)
    }
    fn live(&self, a: Value) -> Value {
        let mut a = a;
        a["op"] = json!("live_grade");
        self.by("person", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn frame(&self, clip: &str) -> pn_media::Image {
        let p = self.app.project();
        let seq = p.seq(p.active_sequence).unwrap().clone();
        let id: Id = clip.split(':').nth(1).unwrap().parse().unwrap();
        let c = seq.clip(id).unwrap();
        self.app.engine.render_frame(&seq, c.start + Time::SECOND, &RenderOpts { exact: true, ..RenderOpts::new(W, H) }).unwrap()
    }
}
fn most(a: &pn_media::Image, b: &pn_media::Image) -> f32 {
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
#[test]
fn a_snapshot_is_the_live_grade() {
    let k = kit("snap");
    let e = format!("{:#}", k.by("agent:x", json!({"op": "live_grade", "action": "start", "source": "camera:stick"})).unwrap_err());
    assert!(e.contains("only the person"), "{e}");
    let e = format!("{:#}", k.by("person", json!({"op": "live_grade", "action": "start", "source": "camera:gone"})).unwrap_err());
    assert!(e.contains("camera:gone is not there"), "{e}");
    assert_eq!(k.live(json!({}))["on"], false, "nothing was begun");
    let s = k.live(json!({"action": "start", "source": "camera:stick"}));
    let clip = s["clip"].as_str().unwrap().to_string();
    assert_eq!(s["timeline"], "Live grade");
    // graded as any clip
    k.app.call(&Ctx { actor: "person", ..Ctx::none() }, "grade", json!({"op": "cdl_set", "clip": clip, "slope": [1.3, 1.0, 0.7], "offset": [0.02, 0.0, -0.01], "power": [0.9, 1.0, 1.1], "sat": 1.2})).unwrap();
    // the input is seen: two looks a little apart are two pictures
    let a = k.frame(&clip);
    std::thread::sleep(Duration::from_millis(150));
    let b = k.frame(&clip);
    assert!(most(&a, &b) > 0.1, "the picture of the input moves");
    // held
    k.live(json!({"action": "freeze"}));
    std::thread::sleep(Duration::from_millis(100));
    let held = k.frame(&clip);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(most(&held, &k.frame(&clip)), 0.0, "a frozen input stands still");
    let s = k.live(json!({"action": "snapshot"}));
    let snap = s["snapshot"].as_str().unwrap().to_string();
    let p = k.app.project();
    let seq = p.seq(p.active_sequence).unwrap();
    let (l, x) = (seq.clip(clip[5..].parse().unwrap()).unwrap(), seq.clip(snap[5..].parse().unwrap()).unwrap());
    let settings = |c: &Clip| c.grade.as_ref().map(|g| g.nodes.iter().map(|n| (n.kind.clone(), n.params.clone())).collect::<Vec<_>>());
    assert!(x.start >= l.start + l.dur && settings(x) == settings(l) && settings(l).is_some(), "on the timeline, after it, with the same grade");
    let d = most(&held, &k.frame(&snap));
    eprintln!("the snapshot differs from the live grade by {d:.6} at most");
    assert_eq!(d, 0.0, "snapshot grade equals live grade");
    // one step of undo takes the snapshot back
    k.app.call(&Ctx::none(), "history", json!({"op": "undo"})).unwrap();
    assert!(k.app.project().seq(seq.id).unwrap().clip(x.id).is_none());
    // what goes on comes again
    k.live(json!({"action": "freeze", "on": false}));
    std::thread::sleep(Duration::from_millis(150));
    assert!(most(&held, &k.frame(&clip)) > 0.1);
    // the grade as a LUT for a monitor
    let lut = k.dir.join("live.cube");
    k.live(json!({"action": "lut", "path": lut}));
    let text = std::fs::read_to_string(&lut).unwrap();
    assert!(text.contains("LUT_3D_SIZE") && text.lines().count() > 1000, "{}", &text[..200.min(text.len())]);
    // ended: the clip shows its first moment
    k.live(json!({"action": "stop"}));
    assert_eq!(k.live(json!({}))["on"], false);
    let poster = k.frame(&clip);
    assert!(most(&poster, &held) > 0.0 && poster.px.iter().any(|p| p[0] > 0.05));
}
#[test]
fn its_sound_is_heard() {
    let k = kit("sound");
    k.live(json!({"action": "start", "source": "camera:stick"}));
    assert!(!k.mic.open());
    let e = format!("{:#}", k.by("agent:x", json!({"op": "live_grade", "action": "hear"})).unwrap_err());
    assert!(e.contains("only the person"), "{e}");
    // (the input that the person names: none is opened unnamed, b_mend50_live)
    let s = k.live(json!({"action": "hear", "device": "stand-in"}));
    assert_eq!(s["heard"], true);
    let p = k.app.engine.sound.player().unwrap();
    assert!(k.mic.open() && p.listen().input() > 0.0, "the input is in what is heard");
    k.live(json!({"action": "hear", "on": false}));
    assert!(!k.mic.open() && p.listen().input() == 0.0);
    k.live(json!({"action": "hear", "device": "stand-in"}));
    k.live(json!({"action": "stop"}));
    assert!(!k.mic.open() && p.listen().input() == 0.0, "it ends with it");
}
/// What the render keeps (the cache of the viewer) is named by the files that a picture is made of, and kept only when they have rested: the clip of a live
/// input never rests, and is another picture every time.
#[test]
fn the_render_keeps_nothing_of_it() {
    let k = kit("kept");
    let s = k.live(json!({"action": "start", "source": "camera:stick"}));
    let id: i64 = s["clip"].as_str().unwrap()[5..].parse().unwrap();
    let p = k.app.project();
    let seq = p.seq(p.active_sequence).unwrap().clone();
    let at = seq.clip(id as _).unwrap().start + Time::SECOND;
    let name = || pn_render::Plan::build(&k.app.project(), &seq, at, &RenderOpts::new(W, H)).identity();
    // (longer than a file takes to rest)
    std::thread::sleep(Duration::from_secs(3));
    let a = name().expect("a live picture has a name");
    std::thread::sleep(Duration::from_millis(150));
    let b = name().unwrap();
    assert!(!a.rested && !b.rested && a.key != b.key, "{a:?} {b:?}");
    k.live(json!({"action": "stop"}));
    // (a file rests from when it was first looked at)
    let _ = name();
    std::thread::sleep(Duration::from_secs(3));
    let (c, d) = (name().unwrap(), name().unwrap());
    assert!(c.rested && c.key == d.key, "ended, it is its file again: {c:?}");
}
/// The picture that was being made ready when it was held does not come after that: what a snapshot keeps is what is seen.
#[test]
fn no_picture_comes_after_it_is_held() {
    let k = kit("held");
    k.live(json!({"action": "start", "source": "camera:stick"}));
    // (pictures without a pause: one is always being made ready)
    let (eye, go) = (k.eye.clone(), k.go.clone());
    std::thread::spawn(move || {
        while go.load(Ordering::Acquire) {
            eye.push(&picture(0), pn_audio::device::host_time_ns())
        }
    });
    let live = &k.app.engine.live_in;
    let pictures = || live.status().unwrap().pictures;
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(20));
        live.freeze(true).unwrap();
        let n = pictures();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(pictures(), n);
        live.freeze(false).unwrap()
    }
}
