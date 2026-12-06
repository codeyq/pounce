//! Mends of the live part (judged-1ed35d8b9-r, 13 to 19) beside the judge's own tests: an input is heard only when the person names it, and the switch closes
//! it with the camera; what goes through the switch is said and unsaid; time code that a rate does not have; the clock at every rate; a new code of one stream
//! leaves the other. Cameras, sticks and microphones are stand-ins (`FakeEye`, `record::Fake`); nothing listens beyond 127.0.0.1.
use pn_audio::record::Fake;
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::capture::{FakeEye, Fakes};
use pn_media::PixelBuffer;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const W: u32 = 320;
const H: u32 = 180;
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    eye: Arc<FakeEye>,
    mic: Arc<Fake>,
    go: Arc<AtomicBool>,
    _home: Home,
}
fn picture(n: u64) -> PixelBuffer {
    let mut b = PixelBuffer::new(W, H, pn_gpu::fourcc(b"420v")).unwrap();
    b.map_write(0, |p, _| p.fill(16 + (n % 200) as u8)).unwrap();
    b.map_write(1, |p, _| p.fill(128)).unwrap();
    b.freeze()
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend50-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film.pounce")})).unwrap();
    app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [W, H]})).unwrap();
    let eye = FakeEye::stick("camera:stick", vec![pn_media::capture::Format { width: W, height: H, rates: vec![25.0, 29.97, 30.0] }]);
    let k = Kit { app, dir, eye, mic: Fake::new(2, 48000.0), go: Arc::new(AtomicBool::new(true)), _home: home };
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![k.eye.clone()], microphone: Some(k.mic.clone()), system: None }));
    k.app.doors.set(&[Door::Capture]);
    let (eye, go) = (k.eye.clone(), k.go.clone());
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(90);
        let mut n = 0;
        while go.load(Ordering::Acquire) && Instant::now() < end {
            eye.push(&picture(n), pn_audio::device::host_time_ns());
            n += 1;
            std::thread::sleep(Duration::from_millis(33))
        }
    });
    k
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.go.store(false, Ordering::Release);
        self.app.engine.live_in.stop();
        self.app.engine.live.stop(None);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    fn by(&self, actor: &str, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    fn live(&self, a: Value) -> Result<Value> {
        let mut a = a;
        a["op"] = json!("live_grade");
        self.by("person", "capture", a)
    }
    fn wait(&self, f: impl Fn() -> bool, secs: u64) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while !f() {
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        true
    }
    fn said(&self) -> String {
        self.app.doors.now().into_iter().find(|d| d.0 == Door::Capture).map(|d| d.1).unwrap_or_default()
    }
}

/// The input that is heard is one that the person names (`device`), or none: never the system's microphone because nothing was named.
#[test]
fn no_input_is_opened_that_was_not_named() {
    let k = kit("named");
    k.live(json!({"action": "start", "source": "camera:stick"})).unwrap();
    let e = format!("{:#}", k.live(json!({"action": "hear"})).unwrap_err());
    assert!(e.contains("name the input") && !k.mic.open(), "{e}; microphone open {}", k.mic.open());
    assert_eq!(k.live(json!({"action": "state"})).unwrap()["heard"], false);
    let e = format!("{:#}", k.live(json!({"action": "hear", "device": "  "})).unwrap_err());
    assert!(e.contains("name the input") && !k.mic.open(), "{e}");
    assert_eq!(k.live(json!({"action": "hear", "device": "stand-in"})).unwrap()["heard"], true);
    assert!(k.mic.open());
    k.live(json!({"action": "hear", "on": false})).unwrap();
    assert!(!k.mic.open());
}
/// Switched off, Screen and camera recording closes the camera of a live grade and the input that it hears, and the live grade is over.
#[test]
fn the_switch_off_closes_the_camera_and_the_input_of_a_live_grade() {
    let k = kit("door");
    k.live(json!({"action": "start", "source": "camera:stick"})).unwrap();
    k.live(json!({"action": "hear", "device": "stand-in"})).unwrap();
    assert!(k.eye.open() && k.mic.open());
    k.app.doors.set(&[]);
    let closed = k.wait(|| !k.eye.open() && !k.mic.open() && k.app.engine.live_in.status().is_none(), 3);
    assert!(
        closed,
        "switched off, 3 s later: camera {}, microphone {}, live grade {}",
        k.eye.open(),
        k.mic.open(),
        k.app.engine.live_in.status().is_some()
    );
    // and on again, nothing is opened by itself
    k.app.doors.set(&[Door::Capture]);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!k.eye.open() && !k.mic.open() && k.said().is_empty());
}
/// While a live grade has a camera open, the list of what is open says it; when it ends, it says it no more.
#[test]
fn a_live_grade_is_said_while_it_goes_on() {
    let k = kit("said");
    assert_eq!(k.said(), "");
    k.live(json!({"action": "start", "source": "camera:stick"})).unwrap();
    assert_eq!(k.said(), "live grade");
    k.live(json!({"action": "stop"})).unwrap();
    assert!(k.wait(|| k.said().is_empty(), 2), "after the end: {:?}", k.said());
}
/// Drop-frame time code (";") is counted at 29.97 and 59.94; at 25 it is refused and says why, instead of being taken as another code.
#[test]
fn drop_frame_where_the_rate_has_none_is_refused() {
    let k = kit("df25");
    let e = format!(
        "{:#}",
        k.by(
            "person",
            "capture",
            json!({"op": "record", "sources": ["camera:stick"], "rate": 25, "timecode": "01:00:00;00", "codec": "av1"})
        )
        .unwrap_err()
    );
    assert!(e.contains("drop-frame"), "{e}");
    assert_eq!(k.by("person", "capture", json!({"op": "state"})).unwrap()["phase"], "idle");
}
/// The time code of the time of day has the label of the clock at every rate: drop frame at 29.97 and 59.94 (SMPTE ST 12-1), so that it keeps to the clock.
#[test]
fn the_clock_is_the_label_of_the_first_frame() {
    use pn_engine::capture::clock;
    let hms = 20.0 * 3600.0 + 59.0 * 60.0 + 59.5;
    for (rate, label) in [
        (FrameRate::new(30000, 1001), "20:59:59;15"),
        (FrameRate::new(60000, 1001), "20:59:59;30"),
        (FrameRate::new(24000, 1001), "20:59:59:12"),
        (FrameRate::new(25, 1), "20:59:59:12"),
        (FrameRate::new(30, 1), "20:59:59:15"),
    ] {
        let f = clock(rate, hms).unwrap();
        assert_eq!(rate.timecode(f, rate.has_drop_frame()), label, "{rate}");
    }
    // midnight and the last frame of a day
    let df = FrameRate::new(30000, 1001);
    assert_eq!(clock(df, 0.0), Some(0));
    assert_eq!(df.timecode(clock(df, 86_399.99).unwrap(), true), "23:59:59;29");
}
/// A new code of the page leaves the passphrase of SRT, and only the person makes one.
#[test]
fn a_new_code_of_the_page_leaves_srt() {
    let k = kit("codes");
    k.app.doors.set(&[Door::Streams]);
    let pass = |k: &Kit| {
        k.by("person", "device", json!({"op": "stream_out"})).unwrap()["streams"][0]["urls"][0]
            .as_str()
            .unwrap()
            .split("passphrase=")
            .nth(1)
            .unwrap()
            .to_string()
    };
    let code =
        |k: &Kit| k.by("person", "device", json!({"op": "remote_monitor"})).unwrap()["streams"][0]["code"].as_str().unwrap().to_string();
    k.by("person", "device", json!({"op": "remote_monitor", "action": "start", "network": false})).unwrap();
    k.by("person", "device", json!({"op": "stream_out", "action": "start", "network": false})).unwrap();
    let (c, p) = (code(&k), pass(&k));
    k.by("person", "device", json!({"op": "remote_monitor", "action": "new_code"})).unwrap();
    assert!(code(&k) != c && pass(&k) == p, "the page has another code, SRT the same passphrase");
    for op in ["remote_monitor", "stream_out"] {
        let e = format!("{:#}", k.by("agent:x", "device", json!({"op": op, "action": "new_code"})).unwrap_err());
        assert!(e.contains("only the person"), "{op}: {e}");
    }
    assert_eq!(pass(&k), p);
}
