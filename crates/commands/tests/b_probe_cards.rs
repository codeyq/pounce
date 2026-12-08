//! hw-capture and color-live with a capture card: its inputs come through a plug-in (include/pounce_card.h), here one of a card that is none (media/tests/card/sim.c), in a helper process; they
//! are recorded and graded live as cameras are, the deck behind one is driven, and a list of places of its tape is recorded frame for frame. The helper is this test program (`helper`). No device
//! of this Mac is opened; nothing is encoded by hardware (AV1 in software).
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::capture::Fakes;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
#[path = "../../media/tests/card/built.rs"]
mod built;

/// Hosts the plug-ins when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
const SDI: &str = "camera:card:Sim/0";
const HDMI: &str = "camera:card:Sim/1";
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _one: std::sync::MutexGuard<'static, ()>,
    _home: Home,
}
fn kit(name: &str) -> Kit {
    // (an input is opened once in a process: one test at a time)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1")]);
    let _home = Home::new();
    built::put();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-probe-cards-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film.pounce")})).unwrap();
    app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]})).unwrap();
    // (nothing of this Mac: no cameras, no microphone)
    app.engine.capture.set_fakes(Some(Fakes::default()));
    app.doors.set(&[Door::Capture]);
    let k = Kit { app, dir, _one, _home };
    built::FILES.iter().for_each(|f| drop(k.ok(json!({"op": "cards", "action": "allow", "id": f}))));
    k
}
impl Kit {
    fn by(&self, who: &str, a: Value) -> std::result::Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: who, ..Ctx::none() }, "capture", a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, a: Value) -> Value {
        self.by("person", a.clone()).unwrap_or_else(|e| panic!("{a}: {e}"))
    }
    #[track_caller]
    fn until(&self, what: &str, f: impl Fn(&Kit) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !f(self) {
            assert!(Instant::now() < end, "never happened: {what}: {:?}", ["batch", "deck", "live_grade", "state"].map(|o| self.by("person", json!({"op": o}))));
            std::thread::sleep(Duration::from_millis(20))
        }
    }
}
impl Drop for Kit {
    fn drop(&mut self) {
        self.app.engine.decks.end();
        self.app.engine.live_in.stop();
        let _ = self.app.engine.capture.cancel();
    }
}
/// The numbers that the pictures of a movie say.
fn numbers(path: &str) -> Vec<i64> {
    let v = pn_media::open_video(Path::new(path), 0, Default::default()).unwrap();
    (0..v.frame_count())
        .map(|i| {
            let f = v.get(i).unwrap();
            let wide = f.pb.format().to_be_bytes() != *b"420v" && f.pb.format().to_be_bytes() != *b"420f";
            f.pb.map_read(0, |d, row| (0..24).fold(0i64, |n, b| {
                let x = b * 8 + 4;
                let y = if wide { d[60 * row + x * 2 + 1] } else { d[60 * row + x] };
                n | ((y > 128) as i64) << b
            })).unwrap()
        })
        .collect()
}
/// macOS as far as cameras go: the person has not allowed them.
struct Refused;
impl pn_commands::permit::Mac for Refused {
    fn access(&self, _: pn_commands::permit::Thing) -> pn_speech::Access {
        pn_speech::Access::Refused
    }
    fn can_ask(&self, _: pn_commands::permit::Thing) -> std::result::Result<(), &'static str> {
        Ok(())
    }
    fn ask(&self, _: pn_commands::permit::Thing, _: Box<dyn Fn() + Send + Sync>) {
        panic!("nobody is asked twice")
    }
    fn reads(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
}
/// Nothing is loaded before the person says so; then the inputs are sources like cameras.
#[test]
fn the_person_looks_for_cards() {
    let k = kit("look");
    let o = k.by("agent:t", json!({"op": "cards"})).unwrap();
    assert_eq!(o["plugins"], json!(built::FILES.map(|f| json!({"file": f, "allowed": true}))), "{o}");
    let e = k.by("agent:t", json!({"op": "cards", "action": "look"})).unwrap_err();
    assert!(e.contains("only the person"), "{e}");
    k.app.doors.set(&[]);
    assert!(k.by("person", json!({"op": "cards", "action": "look"})).is_err());
    k.app.doors.set(&[Door::Capture]);
    // the permission of macOS is asked for before anything is opened
    let mac = std::mem::replace(&mut *k.app.mac.write(), Arc::new(Refused));
    for a in [json!({"op": "cards", "action": "look"}), json!({"op": "deck", "action": "play", "source": SDI}), json!({"op": "batch", "action": "start", "source": SDI, "list": [{"in": "00:00:01:00", "out": "00:00:02:00"}]})] {
        let e = k.by("person", a.clone()).unwrap_err();
        assert!(e.contains("may not use the camera"), "{a}: {e}")
    }
    *k.app.mac.write() = mac;
    let o = k.ok(json!({"op": "cards", "action": "look"}));
    assert_eq!((&o["inputs"][0], o["inputs"].as_array().map(Vec::len), o["problems"].as_array().map(Vec::len)), (&json!({"id": SDI, "name": "Sim SDI", "deck": true}), Some(5), Some(3)), "{o}");
    let d = k.ok(json!({"op": "devices"}));
    let c = d["cameras"].as_array().unwrap().iter().find(|c| c["id"] == HDMI).unwrap_or_else(|| panic!("{d}"));
    assert_eq!((&c["name"], &c["external"], &c["formats"][0]["width"]), (&json!("Sim HDMI"), &json!(true), &json!(320)));
}
/// As for the outputs (b_raw7_video_out): a library of another maker is run when the person has allowed exactly that file, and by nobody else's word.
#[test]
fn a_plug_in_is_run_when_the_person_allowed_exactly_that_file() {
    let k = kit("allow");
    let may = |k: &Kit, who: &str, yes: bool| k.by(who, json!({"op": "cards", "action": if yes { "allow" } else { "refuse" }, "id": "Sim.dylib"}));
    let inputs = |k: &Kit| k.ok(json!({"op": "cards", "action": "look"}))["inputs"].as_array().unwrap().len();
    let allowed = |k: &Kit| k.ok(json!({"op": "cards"}))["plugins"].as_array().unwrap().iter().find(|p| p["file"] == "Sim.dylib").unwrap()["allowed"] == true;
    may(&k, "person", false).unwrap();
    assert!(!allowed(&k) && inputs(&k) == 0);
    let e = may(&k, "agent:t", true).unwrap_err();
    assert!(e.contains("only the person at this Mac") && !allowed(&k) && inputs(&k) == 0, "{e}");
    assert!(may(&k, "agent:t", false).unwrap_err().contains("only the person at this Mac"));
    may(&k, "person", true).unwrap();
    assert!(allowed(&k) && inputs(&k) == 5);
    // what is on ends when it is refused, and its inputs are known no more
    k.ok(json!({"op": "live_grade", "action": "start", "source": HDMI}));
    k.ok(json!({"op": "deck", "action": "play", "source": SDI}));
    may(&k, "person", false).unwrap();
    assert!(k.ok(json!({"op": "live_grade"}))["on"] == false && k.ok(json!({"op": "deck"}))["open"] == false && pn_media::card::known().is_empty());
    let e = k.by("person", json!({"op": "live_grade", "action": "start", "source": HDMI})).unwrap_err();
    assert!(e.contains("looked for first"), "{e}");
    // another file in its place is another one: neither looked into, nor opened by who knew its inputs
    may(&k, "person", true).unwrap();
    assert_eq!(inputs(&k), 5);
    let f = pn_media::card::folder().join("Sim.dylib");
    let mut b = std::fs::read(&f).unwrap();
    b.push(0);
    std::fs::write(&f, &b).unwrap();
    assert!(!allowed(&k));
    let e = k.by("person", json!({"op": "live_grade", "action": "start", "source": HDMI})).unwrap_err();
    assert!(e.contains("is another file now"), "{e}");
    assert_eq!(inputs(&k), 0);
    let e = k.by("person", json!({"op": "cards", "action": "allow", "id": "Nothing"})).unwrap_err();
    assert!(e.contains("there is no plug-in 'Nothing'"), "{e}");
}
#[test]
fn a_card_is_recorded_and_graded_live() {
    let k = kit("record");
    k.ok(json!({"op": "cards", "action": "look"}));
    assert!(k.by("agent:t", json!({"op": "record", "sources": [HDMI]})).unwrap_err().contains("only the person"));
    k.ok(json!({"op": "record", "sources": [HDMI], "rate": 25, "format": "320x180", "codec": "av1", "name": "Card"}));
    k.until("it records", |k| k.ok(json!({"op": "state"}))["phase"] == "recording");
    std::thread::sleep(Duration::from_millis(1500));
    let o = k.ok(json!({"op": "stop"}));
    let n = numbers(o["made"][0]["path"].as_str().unwrap());
    assert!(n.len() > 25 && n.windows(2).all(|w| (0..=2).contains(&(w[1] - w[0]))) && n.windows(2).filter(|w| w[1] - w[0] == 1).count() * 10 > n.len() * 8, "{n:?}");
    // live: what the card gives is the clip of a timeline, and a snapshot of it has the same grade
    let o = k.ok(json!({"op": "live_grade", "action": "start", "source": HDMI}));
    assert_eq!((&o["on"], &o["timeline"]), (&json!(true), &json!("Live grade")), "{o}");
    let clip = o["clip"].as_str().unwrap().to_string();
    k.until("pictures", |k| k.ok(json!({"op": "live_grade"}))["pictures"].as_u64().unwrap() > 10);
    let shown = |id: &str| {
        let p = k.app.project();
        let s = p.sequences.values().find(|s| s.name == "Live grade").unwrap();
        let c = s.clip(id[5..].parse().unwrap()).unwrap();
        k.app.engine.render_frame(s, c.start + Time::SECOND, &pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(320, 180) }).unwrap()
    };
    // the colours of the card: in the middle of its ramp Y 126, Cb 100, Cr 160, which BT.709 makes these
    let at = |m: &pn_media::Image| m.px[90 * 320 + 256];
    let plain = at(&shown(&clip));
    assert!((0..3).all(|i| (plain[i] - [0.728, 0.459, 0.270][i]).abs() < 0.02), "{plain:?}");
    k.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "grade", json!({"op": "cdl_set", "clip": clip, "slope": [0.9, 1.0, 1.0], "offset": [0.0, 0.0, 0.0], "power": [1.0, 1.0, 1.0], "sat": 1.0})).unwrap();
    k.ok(json!({"op": "live_grade", "action": "freeze"}));
    let snap = k.ok(json!({"op": "live_grade", "action": "snapshot"}))["snapshot"].as_str().unwrap().to_string();
    let (a, b) = (shown(&clip), shown(&snap));
    let off = a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|i| (x[i] - y[i]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(off == 0.0 && at(&a)[0] < plain[0] - 0.05, "the snapshot is the live grade: {off} apart, {:?} of {plain:?}", at(&a));
    k.ok(json!({"op": "live_grade", "action": "stop"}));
    // a card whose signal ends says so; one that crashes too, and Pounce goes on
    for (id, says) in [("camera:card:Sim/4", "no signal"), ("camera:card:Sim/2", "crashed")] {
        k.ok(json!({"op": "live_grade", "action": "start", "source": id}));
        k.until("it ended", |k| k.ok(json!({"op": "live_grade"}))["error"].as_str().is_some_and(|e| e.contains(says)));
        k.ok(json!({"op": "live_grade", "action": "stop"}));
        k.ok(json!({"op": "record", "sources": [id], "rate": 25, "codec": "av1"}));
        k.until("it ended by itself", |k| k.ok(json!({"op": "state"}))["phase"] == "idle");
        let o = k.ok(json!({"op": "state"}));
        assert!(o["error"].as_str().unwrap_or("").contains(says), "{o}");
    }
}
#[test]
fn the_deck_is_driven() {
    let k = kit("deck");
    k.ok(json!({"op": "cards", "action": "look"}));
    assert_eq!(k.ok(json!({"op": "deck"})), json!({"open": false}));
    let e = k.by("agent:t", json!({"op": "deck", "action": "play", "source": SDI})).unwrap_err();
    assert!(e.contains("only the person"), "{e}");
    k.ok(json!({"op": "deck", "action": "cue", "source": SDI, "timecode": "01:00:10:00"}));
    k.until("it is there", |k| { let o = k.by("agent:t", json!({"op": "deck"})).unwrap(); o["does"] == "stop" && o["timecode"] == "01:00:10:00" });
    let o = k.ok(json!({"op": "deck", "action": "play", "source": SDI}));
    assert_eq!((&o["does"], &o["open"], &o["source"]), (&json!("play"), &json!(true), &json!(SDI)));
    k.until("it plays", |k| k.ok(json!({"op": "deck"}))["timecode"].as_str().unwrap() > "01:00:10:10");
    for a in ["rewind", "forward", "record", "stop"] {
        assert_eq!(k.ok(json!({"op": "deck", "action": a, "source": SDI}))["does"], a);
    }
    for (a, says) in [(json!({"op": "deck", "action": "play", "source": HDMI}), "no deck"), (json!({"op": "deck", "action": "cue", "source": SDI, "timecode": "x"}), "no time code"), (json!({"op": "deck", "action": "cue", "source": SDI, "timecode": "23:00:00:00"}), "an hour and a half"), (json!({"op": "deck", "action": "play", "source": "camera:x"}), "no input of a capture card")] {
        let e = k.by("person", a.clone()).unwrap_err();
        assert!(e.contains(says), "{a}: {e}");
    }
    // it is said where what is open is said, and the switch closes it
    assert!(k.app.engine.decks.is_open());
    k.app.doors.set(&[]);
    k.until("it is closed", |k| !k.app.engine.decks.is_open());
}
/// A list of places of the tape: each is cued up, played and recorded, every frame of it and no other, with its time code and its reel.
#[test]
fn a_batch_is_recorded_frame_for_frame() {
    let k = kit("batch");
    k.ok(json!({"op": "cards", "action": "look"}));
    let list = json!([{"name": "Wide", "reel": "A001", "in": "01:00:04:00", "out": "01:00:05:05"}, {"name": "Close", "reel": "A001", "in": "01:00:01:10", "out": "01:00:02:00"}, {"name": "Beyond", "in": "02:30:00:00", "out": "02:30:01:00"}]);
    let e = k.by("agent:t", json!({"op": "batch", "action": "start", "source": SDI, "list": list})).unwrap_err();
    assert!(e.contains("only the person"), "{e}");
    let o = k.ok(json!({"op": "batch", "action": "start", "source": SDI, "list": list, "preroll": 1, "codec": "av1"}));
    assert_eq!((&o["on"], &o["of"]), (&json!(true), &json!(3)));
    assert!(k.by("person", json!({"op": "deck", "action": "play", "source": SDI})).unwrap_err().contains("a batch has the deck"));
    k.until("the batch is done", |k| k.ok(json!({"op": "batch"}))["on"] == false);
    let o = k.ok(json!({"op": "batch"}));
    let done = o["done"].as_array().unwrap();
    let names: Vec<_> = done.iter().map(|d| (d["name"].as_str().unwrap(), d["in"].as_str().unwrap(), d["out"].as_str().unwrap())).collect();
    assert_eq!(names, [("Wide", "01:00:04:00", "01:00:05:05"), ("Close", "01:00:01:10", "01:00:02:00"), ("Beyond", "02:30:00:00", "02:30:01:00")], "{o}");
    for (d, from, to) in [(&done[0], 90_100i64, 90_130i64), (&done[1], 90_035, 90_050)] {
        let path = d["path"].as_str().unwrap_or_else(|| panic!("{d}"));
        assert_eq!(numbers(path), (from..to).collect::<Vec<_>>(), "every frame of it, in order, and no other");
        assert_eq!(d["repeated"], 0);
        let m = k.app.project().media.values().find(|m| m.path == path).unwrap().clone();
        assert_eq!((m.info.start_tc, &*m.info.reel, m.info.video[0].rate), (Some(from), "A001", FrameRate::new(25, 1)));
    }
    // what the tape does not have is said, and the others are there
    assert!(done[2]["error"].as_str().unwrap().contains("an hour and a half"), "{o}");
    // a list in a file, with handles; it is ended in the middle
    let f = k.dir.join("log.csv");
    std::fs::write(&f, "Name,In,Out,Reel\nOne,01:00:03:00,01:00:03:10,B002\nTwo,01:00:06:00,01:00:30:00,B002\n").unwrap();
    k.ok(json!({"op": "batch", "action": "start", "source": SDI, "path": f, "preroll": 1, "handles": 5, "codec": "av1"}));
    k.until("the second is recorded", |k| { let o = k.ok(json!({"op": "batch"})); o["number"] == 2 && o["does"] == "recording" });
    k.ok(json!({"op": "batch", "action": "stop"}));
    k.until("it ended", |k| k.ok(json!({"op": "batch"}))["on"] == false);
    let o = k.ok(json!({"op": "batch"}));
    assert_eq!(numbers(o["done"][0]["path"].as_str().unwrap()), (90_070..90_090).collect::<Vec<_>>());
    assert_eq!(o["done"][1]["error"], "stopped", "{o}");
    for (a, says) in [(json!({"list": []}), "empty list"), (json!({}), "list"), (json!({"list": [{"in": "01:00:02:00", "out": "01:00:01:00"}]}), "ends before it begins"), (json!({"list": [{"in": "x", "out": "y"}]}), "no time code"), (json!({"list": list, "preroll": 90}), "preroll")] {
        let mut x = json!({"op": "batch", "action": "start", "source": SDI});
        a.as_object().unwrap().iter().for_each(|(k, v)| x[k] = v.clone());
        let e = k.by("person", x).unwrap_err();
        assert!(e.contains(says), "{a}: {e}");
    }
    assert!(k.by("person", json!({"op": "batch", "action": "start", "source": HDMI, "list": list})).unwrap_err().contains("no deck"));
}
