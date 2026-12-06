//! Recording the screen, cameras, microphones and the sound of the system (hw-screen-capture), from sources that are none: nothing of this Mac is recorded.
use pn_audio::device::host_time_ns;
use pn_audio::record::Fake;
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::capture::{FakeEye, Fakes};
use pn_media::PixelBuffer;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    screen: Arc<FakeEye>,
    camera: Arc<FakeEye>,
    mic: Arc<Fake>,
    system: Arc<Fake>,
    _home: Home,
}
const W: u32 = 320;
const H: u32 = 180;
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("capture-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film.pounce")})).unwrap();
    app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Cut", "rate": "60", "size": [W, H]})).unwrap();
    let k = Kit { app, dir, screen: FakeEye::new("display:1", W, H), camera: FakeEye::new("camera:front", W, H), mic: Fake::new(1, 44100.0), system: Fake::new(2, 48000.0), _home: home };
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![k.screen.clone(), k.camera.clone()], microphone: Some(k.mic.clone()), system: Some(k.system.clone()) }));
    k.app.doors.set(&[Door::Capture]);
    k
}
impl Kit {
    fn by(&self, actor: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, "capture", a).map(|o| o.json)
    }
    fn ok(&self, a: Value) -> Value {
        self.by("person", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn no(&self, a: Value) -> String {
        format!("{:#}", self.by("person", a.clone()).err().unwrap_or_else(|| panic!("{a} went through")))
    }
    fn until(&self, what: &str, f: impl Fn(&Kit) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}: {}", self.ok(json!({"op": "state"})));
            std::thread::sleep(Duration::from_millis(5))
        }
    }
}
fn id_of(v: &Value) -> Option<Id> {
    v.as_str()?.split_once(':')?.1.parse().ok()
}
fn flat(luma: u8) -> PixelBuffer {
    let mut b = PixelBuffer::new(W, H, pn_gpu::fourcc(b"420v")).unwrap();
    b.map_write(0, |p, _| p.fill(luma)).unwrap();
    b.map_write(1, |p, _| p.fill(128)).unwrap();
    b.freeze()
}
/// What happens in the room: a light and a click, at the same moment, now and then; seen and heard by all, each by its own clock and some of them late.
struct Room {
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
    from: u64,
    /// Host times of the pictures (of the screen, of the camera) in which the light is on for the first time.
    seen: Arc<parking_lot::Mutex<[Vec<u64>; 2]>>,
    /// How much later than it should a picture was shown (a machine that has other things to do), ns.
    held_up: Arc<AtomicU64>,
}
/// The light is on for 120 ms, every 700 ms, from 300 ms on.
fn lit(ns: i128) -> bool {
    ns >= 300_000_000 && (ns - 300_000_000) % 700_000_000 < 120_000_000
}
impl Room {
    fn open(k: &Kit) -> Room {
        let from = host_time_ns();
        let stop = Arc::new(AtomicBool::new(false));
        let held_up = Arc::new(AtomicU64::new(0));
        let mut threads = vec![];
        // 60 and 24 pictures a second, 35 and 140 ms late
        let seen: Arc<parking_lot::Mutex<[Vec<u64>; 2]>> = Arc::default();
        for (which, (eye, rate, late)) in [(k.screen.clone(), 60.0, 35u64), (k.camera.clone(), 24.0, 140)].into_iter().enumerate() {
            let (stop, seen, held_up) = (stop.clone(), seen.clone(), held_up.clone());
            threads.push(std::thread::spawn(move || {
                let (dark, light) = (flat(16), flat(235));
                let mut n = 0u64;
                let mut was = false;
                let mut way: std::collections::VecDeque<(u64, bool)> = Default::default();
                while !stop.load(Ordering::Relaxed) {
                    let now = host_time_ns();
                    let t = from + (n as f64 / rate * 1e9) as u64;
                    if now >= t {
                        // (a picture is now and then not there)
                        if n % 17 != 5 {
                            let on = lit(t as i128 - from as i128);
                            if on && !was {
                                seen.lock()[which].push(t)
                            }
                            was = on;
                            way.push_back((t, on))
                        }
                        n += 1
                    }
                    while way.front().is_some_and(|w| now >= w.0 + late * 1_000_000) {
                        let (t, on) = way.pop_front().unwrap();
                        held_up.fetch_max(host_time_ns().saturating_sub(t), Ordering::Relaxed);
                        eye.push(if on { &light } else { &dark }, t)
                    }
                    std::thread::sleep(Duration::from_millis(1))
                }
            }));
        }
        for (f, late) in [(k.mic.clone(), 12u64), (k.system.clone(), 25)] {
            let stop = stop.clone();
            threads.push(std::thread::spawn(move || {
                let (rate, ch) = (f.rate, f.channels as usize);
                let block = (rate / 100.0) as u64;
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let at = |k: u64| from + (k as f64 / rate * 1e9) as u64;
                    if host_time_ns() >= at(n + block) + late * 1_000_000 {
                        // a tone while the light is on
                        let x: Vec<f32> = (0..block).flat_map(|i| {
                            let on = lit(at(n + i) as i128 - from as i128);
                            std::iter::repeat_n(if on { 0.5 } else { 0.0 }, ch)
                        }).collect();
                        f.push(&x, at(n));
                        n += block
                    }
                    std::thread::sleep(Duration::from_millis(2))
                }
            }));
        }
        Room { stop, threads, from, seen, held_up }
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.threads.drain(..).for_each(|t| _ = t.join());
    }
}
/// Times (seconds of the timeline) at which the light goes on, as a clip of the timeline shows it.
fn lights(k: &Kit, clip: Id) -> Vec<f64> {
    let q = k.app.project().active().unwrap().clone();
    let c = q.clip(clip).unwrap().clone();
    let m = k.app.project().media_item(c.media).unwrap().clone();
    // the movie's own frames
    let n = q.rate.to_frame_round(c.dur);
    let label = q.find(clip).map(|f| q.track_label(f.0.id)).unwrap();
    // this track alone
    for t in &q.video {
        k.app.call(&Ctx::none(), "track", json!({"op": "set", "track": q.track_label(t.id), "values": {"hidden": q.track_label(t.id) != label}})).unwrap();
    }
    let mut out = vec![];
    let mut was = true;
    for f in 0..n {
        let o = k.app.call(&Ctx::none(), "frame_get", json!({"op": "pixel", "at": [format!("{}f", q.rate.to_frame_round(c.start) + f)], "xy": [W / 2, H / 2]})).unwrap().json;
        let v = first_number(&o);
        let on = v > 0.4;
        if on && !was {
            out.push(q.rate.from_frame(q.rate.to_frame_round(c.start) + f).secs())
        }
        was = on
    }
    let _ = m;
    out
}
fn first_number(o: &Value) -> f64 {
    o["pixels"][0]["rgb"][0].as_f64().or(o["rgb"][0].as_f64()).unwrap_or_else(|| panic!("{o}"))
}
/// The same of the sound of a clip.
fn clicks(k: &Kit, clip: Id) -> Vec<f64> {
    let q = k.app.project().active().unwrap().clone();
    let c = q.clip(clip).unwrap().clone();
    let m = k.app.project().media_item(c.media).unwrap().clone();
    let b = std::fs::read(&m.path).unwrap();
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    let fmt = b.windows(4).position(|w| w == b"fmt ").unwrap() + 8;
    let ch = u16::from_le_bytes([b[fmt + 2], b[fmt + 3]]) as usize;
    let rate = u32::from_le_bytes(b[fmt + 4..fmt + 8].try_into().unwrap()) as f64;
    let x: Vec<f32> = b[at..].chunks_exact(4 * ch).map(|s| f32::from_le_bytes(s[..4].try_into().unwrap())).collect();
    let mut out = vec![];
    let mut was = true;
    for (i, v) in x.iter().enumerate() {
        let on = *v > 0.25;
        let t = i as f64 / rate - c.src_in.secs();
        if on && !was && t >= 0.0 && t < c.dur.secs() {
            out.push(c.start.secs() + t)
        }
        was = on
    }
    out
}
/// Screen, camera, microphone and the sound of the system, each by its own clock and some of them late: on the timeline the light and the click are together
/// within 20 ms, all along; one undo step, and the files stay.
#[test]
fn recorded_in_sync() {
    in_sync("av1")
}
/// The same with the codec that a person gets.
#[test]
#[ignore = "uses the hardware encoder"]
fn recorded_in_sync_by_the_encoder() {
    in_sync("hevc")
}
/// (A machine that holds a picture up for half a second says nothing about it: once more.)
fn in_sync(codec: &str) {
    assert!((0..6).any(|n| try_in_sync(&format!("sync-{codec}-{n}"), codec)), "this machine has too much else to do")
}
fn try_in_sync(name: &str, codec: &str) -> bool {
    let k = kit(name);
    let room = Room::open(&k);
    let _ = room.from;
    k.ok(json!({"op": "record", "sources": ["display:1", "camera:front", "microphone", "system"], "to": "timeline", "at": "0", "rate": 60, "codec": codec, "name": "Lesson"}));
    k.until("it records", |k| k.ok(json!({"op": "state"}))["phase"] == "recording");
    assert!(k.app.doors.now().iter().any(|d| d.0 == Door::Capture && d.1 == "recording"), "the window says so");
    std::thread::sleep(Duration::from_millis(3200));
    let before = k.app.engine.doc.history().len();
    let o = k.ok(json!({"op": "stop"}));
    let (from, seen, held_up) = (room.from, room.seen.lock().clone(), room.held_up.load(Ordering::Relaxed));
    drop(room);
    if held_up > 450_000_000 {
        println!("held up for {} ms", held_up / 1_000_000);
        return false;
    }
    assert_eq!(o["phase"], "idle");
    let made = o["made"].as_array().unwrap().clone();
    assert_eq!(made.len(), 4, "{o}");
    assert_eq!(k.app.engine.doc.history().len(), before + 1, "one step");
    let clip = |s: &str| id_of(&made.iter().find(|m| m["source"] == s).unwrap()["clip"]).unwrap();
    let (screen, camera) = (lights(&k, clip("display:1")), lights(&k, clip("camera:front")));
    let (mic, system) = (clicks(&k, clip("microphone")), clicks(&k, clip("system")));
    assert!(screen.len() >= 3 && camera.len() >= 3 && mic.len() >= 3 && system.len() >= 3, "{screen:?} {camera:?} {mic:?} {system:?}");
    let near = |a: &[f64], b: &[f64], most: f64, what: &str| {
        let mut n = 0;
        for x in a {
            let Some(d) = b.iter().map(|y| x - y).min_by(|p, q| p.abs().total_cmp(&q.abs())).filter(|d| d.abs() < 0.2) else { continue };
            assert!(d.abs() <= most, "{what}: {:.1} ms, {a:?} {b:?}", d * 1e3);
            n += 1
        }
        assert!(n >= 3, "{what}: {a:?} {b:?}")
    };
    near(&mic, &system, 0.001, "microphone and system");
    // a picture shows the light when it was taken, a little after it went on: against the sound it lies where it was taken, to half a frame of the timeline
    for (which, (name, lights)) in [("screen", &screen), ("camera", &camera)].into_iter().enumerate() {
        let late: Vec<f64> = seen[which].iter().map(|t| ((*t - from) as f64 * 1e-9 - 0.3).rem_euclid(0.7)).collect();
        for (other, sounds) in [("system", &system), ("microphone", &mic)] {
            // (the n-th click, and how far behind it the light is)
            let pairs: Vec<(usize, f64)> = lights.iter().filter_map(|x| sounds.iter().enumerate().map(|(j, y)| (j, x - y)).min_by(|p, q| p.1.abs().total_cmp(&q.1.abs())).filter(|p| p.1.abs() < 0.2)).collect();
            assert!(pairs.len() >= 3, "{name}: {lights:?} {sounds:?}");
            // so many lights were before it began
            let worst = |c: usize| pairs.iter().map(|(j, d)| late.get(j + c).map_or(1.0, |l| (d - l).abs())).fold(0.0, f64::max);
            let off = (0..4).map(worst).fold(1.0, f64::min);
            assert!(off <= 0.020, "{name} and {other}: {:.1} ms ({pairs:?} of {late:?})", off * 1e3);
        }
    }
    // what they have in common is kept with them; they lie in a bin of their own, and their files beside the project
    let p = k.app.project();
    let of: Vec<_> = p.media.values().filter(|m| m.info.meta.contains_key("capture.group")).collect();
    assert_eq!(of.len(), 4);
    assert!(of.iter().all(|m| m.info.meta["capture.group"] == of[0].info.meta["capture.group"] && m.path.starts_with(&*k.dir.join("Recordings").to_string_lossy())));
    assert!(p.bins.iter().any(|b| b.name == "Recordings" && of.iter().all(|m| m.bin == b.id)));
    let q = p.active().unwrap();
    let links: std::collections::HashSet<Id> = made.iter().map(|m| q.clip(id_of(&m["clip"]).unwrap()).unwrap().link).collect();
    assert!(links.len() == 1 && !links.contains(&0), "they are linked");
    let files: Vec<PathBuf> = of.iter().map(|m| PathBuf::from(&m.path)).collect();
    while k.app.engine.doc.history().len() > 0 && k.app.project().media.values().any(|m| m.info.meta.contains_key("capture.group")) {
        assert!(k.app.engine.doc.undo())
    }
    assert!(files.iter().all(|f| f.exists()), "undo takes nothing from the disk");
    true
}
/// Into the bin alone; a source that stops giving pictures is shown again and said; cancelled nothing stays; a name is never taken.
#[test]
fn into_the_bin_or_not_at_all() {
    let k = kit("bin");
    let room = Room::open(&k);
    let go = |sources: Value| {
        k.ok(json!({"op": "record", "sources": sources, "codec": "av1", "name": "Take/1"}));
        k.until("it records", |k| k.ok(json!({"op": "state"}))["phase"] == "recording");
        std::thread::sleep(Duration::from_millis(900));
    };
    go(json!(["display:1"]));
    assert!(k.no(json!({"op": "record", "sources": ["microphone"]})).contains("recorded already"));
    let o = k.ok(json!({"op": "stop"}));
    assert!(o["made"][0]["clip"].is_null() && o["made"][0]["seconds"].as_f64().unwrap() > 0.6, "{o}");
    let first = o["made"][0]["path"].as_str().unwrap().to_string();
    assert!(first.ends_with("Take-1 01 Screen.mp4"), "{first}");
    assert_eq!(k.app.project().active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>(), 0);
    go(json!(["display:1", "system"]));
    let files = || std::fs::read_dir(k.dir.join("Recordings")).unwrap().count();
    k.ok(json!({"op": "cancel"}));
    assert_eq!(files(), 1, "what was cancelled is gone");
    assert_eq!(k.app.project().media.len(), 1);
    drop(room);
    // no picture comes
    k.ok(json!({"op": "record", "sources": ["display:1"], "codec": "av1"}));
    k.until("it gives up", |k| k.ok(json!({"op": "state"}))["phase"] == "idle");
    assert!(k.ok(json!({"op": "state"}))["error"].as_str().unwrap().contains("no picture came from display:1"));
    assert_eq!(files(), 1);
    // one picture, and then none: it is shown again
    k.ok(json!({"op": "record", "sources": ["display:1"], "codec": "av1"}));
    k.until("somebody looks", |k| k.screen.open());
    k.screen.push(&flat(180), host_time_ns());
    k.until("it records", |k| k.ok(json!({"op": "state"}))["phase"] == "recording");
    std::thread::sleep(Duration::from_millis(1200));
    let o = k.ok(json!({"op": "stop"}));
    assert!(o["made"][0]["seconds"].as_f64().unwrap() > 0.8 && o["sources"][0]["repeated"].as_u64().unwrap() > 10, "{o}");
    assert!(!k.screen.open(), "nobody looks any more");
    // two of one kind have files of their own
    let second = FakeEye::new("display:2", W, H);
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![k.screen.clone(), second.clone()], microphone: Some(k.mic.clone()), system: None }));
    let room = Room::open(&k);
    k.ok(json!({"op": "record", "sources": ["display:1", "display:2"], "codec": "av1"}));
    k.until("somebody looks", |k| k.screen.open() && second.open());
    for _ in 0..40 {
        second.push(&flat(90), host_time_ns());
        std::thread::sleep(Duration::from_millis(20));
    }
    let o = k.ok(json!({"op": "stop"}));
    let made: std::collections::HashSet<&str> = o["made"].as_array().unwrap().iter().filter_map(|m| m["path"].as_str()).collect();
    assert!(made.len() == 2 && made.iter().all(|p| std::path::Path::new(p).exists()), "{o}");
    drop(room);
    // one of them is not there: nothing is left of the others
    let n = files();
    k.ok(json!({"op": "record", "sources": ["microphone", "camera:gone"], "codec": "av1"}));
    k.until("it gives up", |k| k.ok(json!({"op": "state"}))["phase"] == "idle");
    assert!(k.ok(json!({"op": "state"}))["error"].as_str().unwrap().contains("is not there"));
    assert_eq!(files(), n);
    // sound alone
    let room = Room::open(&k);
    go(json!(["microphone"]));
    let o = k.ok(json!({"op": "stop"}));
    assert!(o["made"].as_array().unwrap().len() == 1 && o["made"][0]["path"].as_str().unwrap().ends_with(".wav"));
    drop(room);
}
/// Switched off while it goes on: it ends, what there is is kept, and the window says nothing any more.
#[test]
fn switched_off_it_ends() {
    let k = kit("off");
    let room = Room::open(&k);
    k.ok(json!({"op": "record", "sources": ["display:1"], "codec": "av1"}));
    k.until("it records", |k| k.ok(json!({"op": "state"}))["phase"] == "recording");
    std::thread::sleep(Duration::from_millis(700));
    k.app.doors.set(&[]);
    k.until("it ends", |k| k.ok(json!({"op": "state"}))["phase"] == "idle");
    k.until("it is kept", |k| k.app.project().media.len() == 1);
    assert!(k.app.doors.now().is_empty() && !k.screen.open());
    drop(room);
}
/// Off by itself; begun by the person alone; nothing of this Mac is opened here.
#[test]
fn nobody_else_begins_one() {
    let k = kit("who");
    k.app.doors.set(&[]);
    let rec = json!({"op": "record", "sources": ["display:1"], "codec": "av1"});
    assert!(k.no(rec.clone()).contains("off on this Mac"));
    assert!(k.no(json!({"op": "allow", "what": "camera"})).contains("off on this Mac"));
    k.app.doors.set(&[Door::Capture]);
    for who in ["agent:robot", "cli"] {
        let e = format!("{:#}", k.by(who, rec.clone()).unwrap_err());
        assert!(e.contains("only the person"), "{who}: {e}");
        let c = Ctx { actor: who, ..Ctx::none() };
        assert!(k.app.call(&c, "command_run", json!({"id": "capture", "args": rec})).is_err());
    }
    k.app.activity.set_driver("agent:robot");
    assert!(k.no(rec.clone()).contains("only the person"), "the hand of an agent in the window");
    k.app.activity.set_driver("");
    assert!(!k.screen.open() && k.ok(json!({"op": "state"}))["phase"] == "idle");
    for (a, words) in [
        (json!({"op": "record", "sources": []}), "empty"),
        (json!({"op": "record"}), "nothing is chosen"),
        (json!({"op": "record", "sources": ["screen"]}), "no source"),
        (json!({"op": "record", "sources": ["display:1", "display:1"]}), "only once"),
        (json!({"op": "record", "sources": ["display:1"], "rate": 24}), "20 ms"),
        (json!({"op": "stop"}), "is being recorded"),
        (json!({"op": "cancel"}), "is being recorded"),
    ] {
        let e = k.no(a);
        assert!(e.contains(words), "{e}");
    }
    let o = k.ok(json!({"op": "record", "sources": ["display:1"], "dry_run": true}));
    assert!(o["dry_run"] == true && !k.app.engine.capture.busy());
    let d = k.ok(json!({"op": "devices"}));
    // (of microphones the stand-in alone, which live_grade action=hear opens)
    let mics: Vec<&Value> = d["microphones"].as_array().unwrap().iter().map(|m| &m["uid"]).collect();
    assert!(d["screens"].as_array().unwrap().len() == 1 && d["cameras"].as_array().unwrap().len() == 1 && mics == [&json!("stand-in")], "{d}");
    // without those that are none, where devices are not used (POUNCE_AUDIO=null): nothing is listed, opened or asked for
    k.app.engine.capture.set_fakes(None);
    k.app.engine.sound.set_silent();
    let d = k.ok(json!({"op": "devices"}));
    assert!(d["screens"] == json!([]) && d["windows"] == json!([]) && d["cameras"] == json!([]) && d["microphones"] == json!([]), "{d}");
    assert!(k.no(rec).contains("POUNCE_AUDIO=null"));
    assert!(k.no(json!({"op": "allow", "what": "camera"})).contains("POUNCE_AUDIO=null"));
}
/// The clock of a microphone is its own: what it records stays beside what else was recorded, all along. (Here it runs apart by 2500 millionths for ten seconds:
/// what 50 do in eight minutes.)
#[test]
fn a_microphone_whose_clock_runs_apart_stays_in_sync() {
    let k = kit("apart");
    let from = host_time_ns();
    let stop = Arc::new(AtomicBool::new(false));
    let room: Vec<_> = [(k.mic.clone(), 1.0025), (k.system.clone(), 1.0)]
        .into_iter()
        .map(|(f, fast)| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let (rate, ch, mut n) = (f.rate * fast, f.channels as usize, 0u64);
                let block = (f.rate / 100.0) as u64;
                let at = |k: u64| from + (k as f64 / rate * 1e9) as u64;
                while !stop.load(Ordering::Relaxed) {
                    if host_time_ns() >= at(n + block) {
                        let x: Vec<f32> = (0..block).flat_map(|i| std::iter::repeat_n(if lit(at(n + i) as i128 - from as i128) { 0.5 } else { 0.0 }, ch)).collect();
                        f.push(&x, at(n));
                        n += block
                    } else {
                        std::thread::sleep(Duration::from_millis(2))
                    }
                }
            })
        })
        .collect();
    k.ok(json!({"op": "record", "sources": ["microphone", "system"], "to": "timeline", "at": "0", "name": "Lesson"}));
    k.until("it records", |k| k.ok(json!({"op": "state"}))["phase"] == "recording");
    std::thread::sleep(Duration::from_secs(10));
    let o = k.ok(json!({"op": "stop"}));
    stop.store(true, Ordering::Relaxed);
    room.into_iter().for_each(|t| t.join().unwrap());
    let clip = |s: &str| id_of(&o["made"].as_array().unwrap().iter().find(|m| m["source"] == s).unwrap()["clip"]).unwrap();
    let (mic, system) = (clicks(&k, clip("microphone")), clicks(&k, clip("system")));
    let apart: Vec<f64> = system.iter().filter_map(|x| mic.iter().map(|y| (y - x) * 1e3).min_by(|a, b| a.abs().total_cmp(&b.abs()))).filter(|d| d.abs() < 200.0).map(|d| (d * 10.0).round() / 10.0).collect();
    assert!(apart.len() > 8 && apart.iter().all(|d| d.abs() <= 20.0), "milliseconds between the microphone and the sound of the system, from the beginning to the end: {apart:?}");
}
/// A recording for the timeline lies where it was asked to, and where nothing was said at the playhead.
#[test]
fn a_recording_lies_where_it_was_asked_to() {
    let k = kit("where");
    let room = Room::open(&k);
    k.app.call(&Ctx::none(), "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "20s"}, "mode": "append"})).unwrap();
    for (at, want) in [(Some("3s"), 3.0), (None, 8.0)] {
        k.app.engine.playback.seek(Time::from_secs(8.0), false);
        let mut a = json!({"op": "record", "sources": ["system"], "to": "timeline"});
        if let Some(t) = at {
            a["at"] = json!(t)
        }
        k.ok(a);
        k.until("it records", |k| k.ok(json!({"op": "state"}))["phase"] == "recording");
        std::thread::sleep(Duration::from_millis(500));
        let o = k.ok(json!({"op": "stop"}));
        let c = k.app.project().active().unwrap().clip(id_of(&o["made"][0]["clip"]).unwrap()).unwrap().clone();
        assert!((c.start.secs() - want).abs() < 0.05, "asked for {at:?}, lies at {}", c.start.secs());
    }
    drop(room);
}
