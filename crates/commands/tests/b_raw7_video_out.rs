//! The output of a video card (hw-video-io, cm-monitor-lut) against a simulated driver: crates/media/tests/video_out/driver.c, a plug-in written in C as one for a card would be,
//! loaded by the helper (this program, `helper`). No device of this Mac is opened. Looked at is what the device got: 10 bits, fields, sound, what is said of the signal.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::video_out;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[path = "../../media/tests/video_out/built.rs"]
mod built;
use built::Frame;

/// Hosts the plug-in when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
/// Where the simulated device writes down what it gets.
fn dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("video-out-{}", std::process::id()))
}
/// One card, one test at a time.
static ONE: Mutex<()> = Mutex::new(());
struct Rig {
    _one: MutexGuard<'static, ()>,
    app: Arc<App>,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.app.engine.video_out.stop();
        for f in ["frames.bin", "open", "closed"] {
            let _ = std::fs::remove_file(dir().join(f));
        }
    }
}
impl Rig {
    /// A timeline of 192×108 with a generator, and the plug-in in its folder.
    fn new(rate: &str, allowed: bool) -> Rig {
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::create_dir_all(dir()).unwrap();
        pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1"), ("POUNCE_SIM_CARD", dir().to_str().unwrap())]);
        let home = Home::new();
        std::fs::create_dir_all(video_out::folder()).unwrap();
        std::fs::copy(built::driver(), video_out::folder().join("Simulated.dylib")).unwrap();
        let e = Engine::new();
        e.sound.set_silent();
        let app = App::new(e);
        let r = Rig { _one: one, app, _home: home };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": rate, "size": [192, 108]}));
        if allowed {
            r.by("person", json!({"op": "video_out", "action": "allow", "id": "Simulated.dylib"})).unwrap();
        }
        r
    }
    fn by(&self, who: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: who, ..Ctx::none() }, "device", a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()).map(|o| o.json).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn out(&self, mut a: Value) -> Value {
        a["op"] = json!("video_out");
        self.by("agent:t", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, mut a: Value) -> String {
        a["op"] = json!("video_out");
        match self.by("agent:t", a.clone()) {
            Ok(o) => panic!("{a} was accepted: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    fn place(&self, generator: &str, seconds: f64, params: Value) -> String {
        let o = self.ok("place", json!({"source": {"kind": "generator", "generator": generator, "duration": seconds}, "mode": "append"}));
        let clip = o["video"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
        if params.as_object().is_some_and(|p| !p.is_empty()) {
            self.ok("param_set", json!({"target": clip.replace("clip:", "generator:"), "values": params}));
        }
        clip
    }
    /// Frames that the device has, once there are `n`, or `good` is content with the last one.
    #[track_caller]
    fn frames(&self, what: &str, good: impl Fn(&[Frame]) -> bool) -> Vec<Frame> {
        let until = Instant::now() + Duration::from_secs(40);
        loop {
            let v = built::frames(&dir());
            if good(&v) {
                return v;
            }
            let s = self.app.engine.video_out.status();
            assert!(Instant::now() < until && s.as_ref().is_none_or(|s| s.error.is_empty()), "{what}: {} frames, {s:?}", v.len());
            std::thread::sleep(Duration::from_millis(40))
        }
    }
    fn stop(&self) {
        self.out(json!({"action": "stop"}));
    }
}
/// Codes of 10 bits of R'G'B' from 0 to 1.
fn codes(rgb: [f64; 3], kr: f64, kb: f64) -> [f64; 3] {
    let y = kr * rgb[0] + (1.0 - kr - kb) * rgb[1] + kb * rgb[2];
    [64.0 + 876.0 * y, 512.0 + 896.0 * (rgb[2] - y) / (2.0 * (1.0 - kb)), 512.0 + 896.0 * (rgb[0] - y) / (2.0 * (1.0 - kr))]
}
fn near(a: [i32; 3], b: [f64; 3], d: f64) -> bool {
    (0..3).all(|i| (a[i] as f64 - b[i]).abs() <= d)
}
/// What the command says of a pixel of the picture: codes of the output of the project.
fn pixel(r: &Rig, at: f64, xy: [u32; 2]) -> [f64; 3] {
    let o = r.ok("frame_get", json!({"op": "pixel", "at": at, "xy": xy}));
    fn walk(v: &Value) -> Option<[f64; 3]> {
        match v {
            Value::Object(o) => o.get("rgb").and_then(walk).or_else(|| o.values().find_map(walk)),
            Value::Array(l) if l.len() >= 3 && l.iter().all(Value::is_number) => Some([0, 1, 2].map(|i| l[i].as_f64().unwrap())),
            Value::Array(l) => l.iter().find_map(walk),
            _ => None,
        }
    }
    walk(o.get("pixels").unwrap_or(&o)).unwrap_or_else(|| panic!("{o}"))
}
#[test]
fn a_plug_in_is_run_when_the_person_allowed_exactly_that_file() {
    let r = Rig::new("25", false);
    r.place("smpte_bars", 4.0, json!({}));
    let s = r.out(json!({}));
    assert_eq!((&s["on"], &s["plugins"], &s["devices"]), (&Value::Null, &json!([{"file": "Simulated.dylib", "allowed": false}]), &json!([])), "{s}");
    assert!(r.no(json!({"id": "Simulated/sdi"})).contains("the person at this Mac allows in Settings"));
    assert!(r.no(json!({"action": "allow", "id": "Simulated.dylib"})).contains("only the person at this Mac"));
    let s = r.by("person", json!({"op": "video_out", "action": "allow", "id": "Simulated.dylib"})).unwrap();
    let d = &s["devices"][0];
    assert_eq!((&d["id"], &d["name"], &d["sound_channels"], &d["hdr"]), (&json!("Simulated/sdi"), &json!("Simulated SDI"), &json!(16), &json!(["pq", "hlg"])), "{s}");
    assert_eq!(d["formats"], json!(["192x108p25", "192x108p50", "192x108i50", "192x108i50", "192x108p29.97", "1080p25", "1080i50", "576i50", "192x108psf25"]));
    // another file in its place is another one
    let f = video_out::folder().join("Simulated.dylib");
    let mut b = std::fs::read(&f).unwrap();
    b.push(0);
    std::fs::write(&f, &b).unwrap();
    assert_eq!(r.out(json!({}))["plugins"][0]["allowed"], json!(false));
    assert!(r.no(json!({"id": "Simulated/sdi"})).contains("no video output here"));
    // refused again by the person: what is on ends
    r.by("person", json!({"op": "video_out", "action": "allow", "id": "Simulated"})).unwrap();
    r.out(json!({"id": "Simulated/sdi"}));
    let s = r.by("person", json!({"op": "video_out", "action": "refuse", "id": "Simulated"})).unwrap();
    assert_eq!((&s["on"], &s["plugins"][0]["allowed"]), (&Value::Null, &json!(false)));
    assert!(dir().join("closed").exists());
}
#[test]
fn the_codes_of_the_picture_are_those_of_the_wire() {
    let r = Rig::new("25", true);
    r.place("smpte_bars", 4.0, json!({}));
    let s = r.out(json!({"id": "Simulated/sdi"}));
    assert_eq!((&s["on"]["format"], &s["on"]["signal"], &s["on"]["device"], &s["on"]["sound_channels"]), (&json!("192x108p25"), &json!("sdr"), &json!("Simulated/sdi"), &json!(2)), "{s}");
    let last = |v: &[Frame]| v.last().cloned();
    let f = r.frames("bars", |v| v.len() > 5 && last(v).is_some_and(|f| f.luma(5, 20) > 100));
    let f = last(&f).unwrap();
    assert_eq!((f.primaries, f.transfer, f.matrix, f.full_range, f.light), (1, 1, 1, false, [0.0; 12]));
    // the upper bars, each in its middle: what the viewer shows, in codes of BT.709
    let mut seen = std::collections::BTreeSet::new();
    for x in (12..192).step_by(24) {
        let want = codes(pixel(&r, 0.0, [x as u32, 20]), 0.2126, 0.0722);
        let got = f.ycc(x, 20);
        assert!(near(got, want, 1.6), "{x}: {got:?}, not {want:?}");
        seen.insert(got);
    }
    assert!(seen.len() >= 7, "{seen:?}");
    // 10 bits: a ramp has far more codes than 8 bits have
    r.stop();
    assert!(dir().join("closed").exists());
    r.ok("timeline", json!({"op": "create", "name": "R", "rate": "25", "size": [192, 108]}));
    r.place("gradient", 4.0, json!({}));
    r.out(json!({"id": "Simulated/sdi", "format": "1080p25"}));
    let f = last(&r.frames("gradient", |v| v.len() > 5 && last(v).is_some_and(|f| f.y.iter().max() > f.y.iter().min().map(|m| m + 200).as_ref()))).unwrap();
    assert_eq!((f.w, f.h), (1920, 1080));
    let all: std::collections::BTreeSet<u16> = f.y.iter().copied().collect();
    let span = all.last().unwrap() - all.first().unwrap();
    assert!(all.len() as f32 > 0.9 * span as f32 && all.iter().filter(|c| *c % 4 != 0).count() as f32 > 0.6 * span as f32, "{} codes of {span}", all.len());
    // the whole range
    r.stop();
    r.out(json!({"id": "Simulated/sdi", "levels": "full", "format": "192x108p25"}));
    let g = last(&r.frames("full", |v| v.len() > 5 && last(v).is_some_and(|f| f.full_range))).unwrap();
    let ends = |f: &Frame| (*f.y.iter().min().unwrap() as f64, *f.y.iter().max().unwrap() as f64);
    let ((a, b), (c, d)) = (ends(&f), ends(&g));
    assert!((a - 64.0).abs() < 8.0 && (b - 940.0).abs() < 8.0 && (c - 4.0).abs() < 12.0 && (d - 1019.0).abs() < 12.0, "{a} {b} {c} {d}");
}
#[test]
fn hdr_is_said_to_the_display() {
    let r = Rig::new("25", true);
    r.place("smpte_bars", 4.0, json!({}));
    for (output, transfer, word) in [("pq", 16, "pq"), ("hlg", 18, "hlg"), ("p3d65-pq", 16, "pq"), ("display-p3", 1, "sdr")] {
        r.ok("color_manage", json!({"op": "set", "values": {"output": output, "peak_nits": if transfer == 1 { 100 } else { 1000 }}}));
        let s = r.out(json!({"id": "Simulated/sdi"}));
        assert_eq!(s["on"]["signal_not_told"], Value::Null);
        let f = r.frames(output, |v| v.len() > 5 && v.last().is_some_and(|f| f.transfer == transfer && f.luma(5, 20) > 100)).pop().unwrap();
        assert_eq!(r.out(json!({}))["on"]["signal"], json!(word));
        let wide = transfer != 1;
        assert_eq!((f.primaries, f.matrix), if wide { (9, 9) } else { (1, 1) }, "{output}");
        // SMPTE ST 2086 goes with PQ: P3 D65, the peak of the project
        if transfer == 16 {
            assert!((f.light[0] - 0.68).abs() < 1e-4 && (f.light[6] - 0.3127).abs() < 1e-4 && f.light[8] == 1000.0 && f.light[10] == 1000.0, "{:?}", f.light)
        } else {
            assert_eq!(f.light, [0.0; 12])
        }
        // what the project has in the space of the wire goes out as it is; another space is brought there
        let own = pixel(&r, 0.0, [56, 20]);
        let space = pn_color::space(output);
        let to = pn_render::video_out::space_of(space);
        let linear = space.gamut.to(to.gamut).apply(own.map(|v| space.tf.decode(v)));
        let there = if space == to { own } else { linear.map(|v| to.tf.encode(v.max(0.0)).clamp(0.0, 1.0)) };
        let want = if wide { codes(there, 0.2627, 0.0593) } else { codes(there, 0.2126, 0.0722) };
        assert!(near(f.ycc(56, 20), want, 2.5), "{output}: {:?}, not {want:?}", f.ycc(56, 20));
        r.stop()
    }
    // a device that cannot say it
    r.ok("color_manage", json!({"op": "set", "values": {"output": "pq", "peak_nits": 1000}}));
    r.out(json!({"id": "Simulated/plain"}));
    r.frames("plain", |v| v.len() > 8);
    let s = r.out(json!({}));
    assert_eq!((&s["on"]["signal_not_told"], &s["on"]["sound_channels"]), (&json!(true), &json!(0)), "{s}");
    assert!(built::frames(&dir()).iter().all(|f| f.sound.is_empty()));
}
#[test]
fn the_lut_of_the_output_is_seen_there_alone() {
    let r = Rig::new("25", true);
    r.place("smpte_bars", 4.0, json!({}));
    r.out(json!({"id": "Simulated/sdi"}));
    let was = r.frames("bars", |v| v.len() > 5 && v.last().is_some_and(|f| f.luma(5, 20) > 100)).pop().unwrap();
    let before = pixel(&r, 0.0, [56, 20]);
    let file = dir().join("turned.cube");
    std::fs::write(&file, "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n").unwrap();
    let lut = |who: &str, l: &str| r.ok("color_manage", json!({"op": "set", "values": {"monitor_lut": {who: l}}}));
    for who in ["viewer", "feed", "scopes"] {
        lut(who, file.to_str().unwrap());
    }
    let n = built::frames(&dir()).len();
    let f = r.frames("others", |v| v.len() > n + 10).pop().unwrap();
    assert!((0..3).all(|i| (f.ycc(56, 20)[i] - was.ycc(56, 20)[i]).abs() <= 1), "{:?} {:?}", f.ycc(56, 20), was.ycc(56, 20));
    lut("output", file.to_str().unwrap());
    let want = codes(before.map(|v| 1.0 - v), 0.2126, 0.0722);
    let f = r.frames("turned", |v| v.last().is_some_and(|f| near(f.ycc(56, 20), want, 2.5)));
    // (the picture itself is as it was)
    assert_eq!(pixel(&r, 0.0, [56, 20]), before);
    drop(f);
    lut("output", "");
    r.frames("back", |v| v.last().is_some_and(|f| (f.luma(56, 20) - was.luma(56, 20)).abs() <= 1));
    std::fs::remove_file(&file).unwrap();
}
/// A picture whose brightness says which frame it is: white, whose opacity rises by the same step with every frame.
fn rising(r: &Rig, frames: i64, fps: f64) {
    let clip = r.place("solid", frames as f64 / fps, json!({"color": [1.0, 1.0, 1.0]}));
    for (at, v) in [(0.0, 0.0), ((frames - 1) as f64 / fps, 100.0)] {
        r.ok("keyframe", json!({"op": "add", "target": clip, "param": "opacity", "at": at, "value": v}));
    }
}
#[test]
fn fields_are_two_moments_and_frames_go_out_one_after_the_other() {
    for (rate, format, device_mode) in [("50", "192x108i50", 2), ("50", "192x108i50", 3), ("25", "192x108i50", 2), ("25", "192x108p25", 0), ("25", "192x108p50", 1), ("50", "192x108p25", 0), ("25", "192x108psf25", 8)] {
        let r = Rig::new(rate, true);
        let fps: f64 = rate.parse().unwrap();
        rising(&r, 4 * fps as i64, fps);
        let what = format!("{rate} on {format} ({device_mode})");
        // (two formats have the same name: by the list)
        let (all, _) = video_out::devices();
        let d = all.iter().find(|d| d.id == "sdi").unwrap();
        let mode = [0, 1, 2, 3, 4, 5, 6, 7, 8].map(|i| d.modes.get(i).copied())[device_mode].unwrap();
        assert_eq!(mode.name(), format);
        r.app.engine.video_out.start(d, mode, false).unwrap();
        r.frames(&what, |v| v.len() > 6);
        r.app.engine.playback.play(1.0);
        let v = r.frames(&what, |v| v.last().is_some_and(|f| f.luma(96, 50) > 600 || f.luma(96, 51) > 600));
        r.app.engine.playback.pause();
        r.stop();
        // which frame each line shows
        let levels: Vec<[i32; 2]> = v.iter().map(|f| [f.luma(96, 50), f.luma(96, 51)]).collect();
        let playing: Vec<[i32; 2]> = levels.iter().copied().filter(|l| l[0] > 120 && l[0] < 560).collect();
        assert!(playing.len() > 20, "{what}: {levels:?}");
        // luma rises evenly: one frame is so many codes (measured over all of them)
        let per = |a: i32, b: i32| b - a;
        let lines: Vec<i32> = match device_mode { 2 => playing.iter().flat_map(|l| [per(l[0], l[1])]).collect(), 3 => playing.iter().map(|l| per(l[1], l[0])).collect(), _ => playing.iter().map(|l| per(l[0], l[1])).collect() };
        let two = rate == "50" && (device_mode == 2 || device_mode == 3);
        // two fields of one frame: the second is a moment later where the timeline has one; else they are the same
        let rising_lines = lines.iter().filter(|d| **d > 1).count();
        if two {
            assert!(rising_lines as f32 > 0.8 * lines.len() as f32, "{what}: {lines:?}")
        } else {
            assert!(lines.iter().filter(|d| d.abs() > 1).count() as f32 <= 0.1 * lines.len() as f32, "{what}: {lines:?}")
        }
        // and frames go on evenly: hardly one is shown twice or left out
        let steps: Vec<i32> = playing.windows(2).map(|w| w[1][0] - w[0][0]).collect();
        let mut sorted = steps.clone();
        sorted.sort();
        let (held, usual) = (if format == "192x108p50" { steps.iter().filter(|s| **s <= 1).count() } else { 0 }, sorted[sorted.len() * 3 / 4]);
        let fine = if format == "192x108p50" { (held as f32 / steps.len() as f32 - 0.5).abs() < 0.12 } else { steps.iter().filter(|s| (**s - usual).abs() <= usual / 2).count() as f32 > 0.85 * steps.len() as f32 };
        assert!(fine, "{what}: {steps:?}");
    }
}
#[test]
fn sound_and_timecode_go_along() {
    let r = Rig::new("29.97", true);
    // (one hour, drop frame)
    r.place("solid", 8.0, json!({"color": [0.5, 0.5, 0.5]}));
    r.ok("place", json!({"source": {"kind": "generator", "generator": "tone", "duration": 8}, "mode": "overwrite", "at": 0}));
    r.out(json!({"id": "Simulated/sdi", "format": "192x108p29.97"}));
    r.frames("still", |v| v.len() > 6);
    assert!(built::frames(&dir()).iter().all(|f| f.sound.iter().all(|s| *s == 0)), "nothing plays, something is heard");
    r.app.engine.playback.play(1.0);
    let v = r.frames("tone", |v| v.len() > 100);
    r.app.engine.playback.pause();
    // samples of every frame: 1601 and 1602, 8008 in five
    let n: Vec<usize> = v.iter().map(|f| f.sound.len() / f.channels).collect();
    assert!(v.iter().all(|f| f.channels == 2) && n.windows(5).all(|w| w.iter().sum::<usize>() == 8008), "{n:?}");
    // the tone is whole: from where it begins no step is larger than that of a sine of its frequency
    let all: Vec<f64> = v.iter().flat_map(|f| f.sound.chunks(2).map(|c| c[0] as f64 / i32::MAX as f64)).collect();
    let first = all.iter().position(|s| s.abs() > 0.01).expect("no sound");
    let tone = &all[first + 4800..all.len() - 1600];
    let peak = tone.iter().fold(0.0f64, |m, s| m.max(s.abs()));
    let crossings = tone.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let hz = crossings as f64 / (tone.len() as f64 / 48_000.0);
    let step = tone.windows(2).fold(0.0f64, |m, w| m.max((w[1] - w[0]).abs()));
    let most = peak * (std::f64::consts::TAU * hz / 48_000.0);
    assert!(peak > 0.05 && (900.0..1100.0).contains(&hz) && step < 1.3 * most, "{hz} Hz, peak {peak}, step {step} of {most}");
    // timecode counts with the pictures
    let tc = |f: &Frame| f.timecode[0] * 108_000 + f.timecode[1] * 1800 + f.timecode[2] * 30 + f.timecode[3];
    // (before the first picture there is none)
    let t: Vec<i32> = v.iter().filter(|f| f.timecode[0] >= 0).map(tc).collect();
    assert!(t.windows(2).all(|w| (0..=2).contains(&(w[1] - w[0]))) && t[t.len() - 1] - t[0] > 60, "{t:?}");
}
#[test]
fn a_device_that_fails_takes_nothing_with_it() {
    let r = Rig::new("25", true);
    r.place("smpte_bars", 4.0, json!({}));
    assert!(r.no(json!({"id": "Simulated/busy"})).contains("Busy: another program uses it"));
    assert!(r.no(json!({"id": "Simulated/nothing"})).contains("there is no video output 'Simulated/nothing'; there are: Simulated/sdi"));
    assert!(r.no(json!({"id": "Simulated/sdi", "format": "1080p24"})).contains("has no format '1080p24'; it has: 192x108p25"));
    assert!(r.no(json!({"action": "stop", "format": "1080p25"})).contains("of action=start"));
    for (id, why) in [("crash", "the plug-in crashed (signal 30"), ("hang", "does not answer within 2.0 s"), ("fail", "the cable was pulled out")] {
        r.out(json!({"id": format!("Simulated/{id}")}));
        let until = Instant::now() + Duration::from_secs(20);
        let said = loop {
            let s = r.out(json!({}));
            if let Some(e) = s["on"]["error"].as_str() {
                break e.to_string();
            }
            assert!(Instant::now() < until, "{id}: {s}");
            std::thread::sleep(Duration::from_millis(50))
        };
        assert!(said.contains(why), "{id}: {said}");
        // and another one goes on in its place
        r.out(json!({"id": "Simulated/sdi"}));
        r.frames("after it", |v| v.len() > 5);
        r.stop()
    }
}
