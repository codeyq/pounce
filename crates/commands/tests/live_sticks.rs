//! hw-capture: a capture stick (UVC) is a source with its sizes and rates; a recording of it has its rate, its size and a time code. The stick is none: nothing
//! of this Mac is opened, and AV1 is coded on the processor.
use pn_audio::record::Fake;
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::capture::{FakeEye, Fakes};
use pn_media::PixelBuffer;
use pn_media::capture::Format;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    go: Arc<AtomicBool>,
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.go.store(false, Ordering::Release);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn picture(w: u32, h: u32, n: u64) -> PixelBuffer {
    let mut b = PixelBuffer::new(w, h, pn_gpu::fourcc(b"420v")).unwrap();
    b.map_write(0, |p, _| p.fill(16 + (n % 200) as u8)).unwrap();
    b.map_write(1, |p, _| p.fill(128)).unwrap();
    b.freeze()
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("sticks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film.pounce")})).unwrap();
    let all = vec![23.976, 24.0, 25.0, 29.97, 30.0, 50.0, 59.94, 60.0];
    let stick = FakeEye::stick("camera:stick", vec![Format { width: 1280, height: 720, rates: all }, Format { width: 320, height: 180, rates: vec![24.0, 25.0] }]);
    let screen = FakeEye::new("display:1", 320, 180);
    app.engine.capture.set_fakes(Some(Fakes { eyes: vec![stick.clone(), screen], microphone: Some(Fake::new(2, 48000.0)), system: None }));
    app.doors.set(&[Door::Capture]);
    let go = Arc::new(AtomicBool::new(true));
    let g = go.clone();
    // the stick gives 24 pictures a second
    std::thread::spawn(move || {
        let (t0, end) = (Instant::now(), Instant::now() + Duration::from_secs(60));
        let mut n = 0;
        while g.load(Ordering::Acquire) && Instant::now() < end {
            stick.push(&picture(320, 180, n), pn_audio::device::host_time_ns());
            n += 1;
            std::thread::sleep((t0 + Duration::from_micros(n * 41_667)).saturating_duration_since(Instant::now()))
        }
    });
    Kit { app, dir, go, _home: home }
}
impl Kit {
    fn call(&self, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, "capture", a).map(|o| o.json)
    }
}
#[test]
fn a_stick_with_its_sizes_and_rates() {
    let k = kit("list");
    let d = k.call(json!({"op": "devices"})).unwrap();
    let c = d["cameras"].as_array().unwrap().iter().find(|c| c["id"] == "camera:stick").unwrap().clone();
    assert_eq!(c["external"], true);
    assert_eq!(c["formats"][0]["width"], 1280);
    assert_eq!(c["formats"][1]["rates"], json!([24.0, 25.0]));
    for (a, why) in [
        (json!({"op": "record", "sources": ["camera:stick"], "rate": 24, "format": "640x480", "codec": "av1"}), "gives 1280 x 720 at"),
        (json!({"op": "record", "sources": ["camera:stick"], "rate": 30, "format": "320x180", "codec": "av1"}), "320 x 180 at 24, 25"),
        (json!({"op": "record", "sources": ["display:1"], "rate": 24, "codec": "av1"}), "25"),
        (json!({"op": "record", "sources": ["camera:stick"], "rate": 24, "timecode": "noon", "codec": "av1"}), "01:00:00:00"),
        (json!({"op": "record", "sources": ["camera:stick", "display:1"], "rate": 25, "format": "320x180", "codec": "av1"}), "display:1 is not there"),
    ] {
        let e = format!("{:#}", k.call(a.clone()).unwrap_err());
        assert!(e.contains(why), "{a}: {e}");
    }
}
#[test]
fn recorded_at_its_rate_with_a_time_code() {
    let k = kit("record");
    k.call(json!({"op": "record", "sources": ["camera:stick", "microphone"], "rate": 24, "format": "320x180", "timecode": "01:00:00:00", "codec": "av1", "name": "Stick"})).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while k.call(json!({"op": "state"})).unwrap()["phase"] != "recording" && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10))
    }
    std::thread::sleep(Duration::from_millis(2000));
    let o = k.call(json!({"op": "stop"})).unwrap();
    let made = o["made"].as_array().unwrap().iter().find(|m| m["source"] == "camera:stick").unwrap().clone();
    let path = made["path"].as_str().unwrap();
    let m = pn_engine::import::item(std::path::Path::new(path)).unwrap();
    let v = &m.info.video[0];
    eprintln!("{path}: {} x {} at {}, {} frames, time code {:?}", v.width, v.height, v.rate, v.frames, m.info.start_tc);
    assert_eq!((v.width, v.height, v.rate), (320, 180, FrameRate::new(24, 1)));
    assert!((40..=60).contains(&v.frames), "{} frames in about two seconds", v.frames);
    assert_eq!(m.info.start_tc, Some(86_400), "01:00:00:00 at 24 frames a second");
}
