//! The person leaves while they record: quits, closes the project or opens another one. What was recorded is in the project and on the disk before that. And a key of a desk that runs a
//! command of the window. Stand-ins of a microphone, a screen and a desk; no device of this Mac is opened. Every wait has a limit.
#![allow(dead_code)]
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::takes::Phase;
use pn_model::schemas;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    /// With the number of this process in its name.
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(dir: &Path) -> Rig {
        std::fs::create_dir_all(dir).unwrap();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        call("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "30"}, "mode": "append"}));
        call("track", json!({"op": "add", "kind": "audio"}));
        let f = dir.join("0.png");
        let px = (0..24 * 16).map(|k| [0.3 + 0.01 * (k % 24) as f32, 0.4, 0.5, 1.0]).collect();
        pn_media::save_image(&f, &pn_media::Image { w: 24, h: 16, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        let m = call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        call("photo", json!({"op": "album", "name": "Trip", "ids": [m]}));
        call("timeline", json!({"op": "activate", "timeline": "Main"}));
        call("project", json!({"op": "save_as", "path": dir.join("film.pounce")}));
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, dir: dir.into(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(60));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}");
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("m43-window-{name}-{}", std::process::id()))
}
struct Goes(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
impl Goes {
    fn on(mut f: impl FnMut() + Send + 'static) -> Goes {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        Goes(stop, Some(std::thread::spawn(move || while !s.load(Acquire) { f() })))
    }
}
impl Drop for Goes {
    fn drop(&mut self) {
        self.0.store(true, Release);
        let _ = self.1.take().map(|h| h.join());
    }
}
fn speaks(app: &Arc<App>) -> Goes {
    app.engine.sound.set_silent();
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    app.engine.voice.set_fake(Some(mic.clone()));
    let (t0, mut n) = (pn_audio::device::host_time_ns(), 0u64);
    Goes::on(move || {
        let due = t0 + n * 1_000_000_000 / 48_000;
        if due + 10_000_000 > pn_audio::device::host_time_ns() {
            return std::thread::sleep(Duration::from_millis(2));
        }
        mic.push(&[0.01; 480], due);
        n += 480
    })
}
fn begin(r: &mut Rig) {
    let app = r.sh.s.app.clone();
    app.call(&Ctx { actor: "person", ..Ctx::none() }, "audio_record", json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})).unwrap();
    r.until("it records", |r| r.sh.s.app.engine.voice.status().phase == Phase::Recording && r.sh.s.app.engine.playback.is_playing());
    r.run(700);
}
impl Rig {
    fn run(&mut self, ms: u64) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(ms) {
            self.step();
            std::thread::sleep(Duration::from_millis(10))
        }
    }
    /// An agent calls; whatever the person is asked they allow.
    fn agent(&mut self, tool: &'static str, a: Value) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        let call = std::thread::spawn(move || app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}")));
        let t = Instant::now();
        while !call.is_finished() {
            assert!(t.elapsed() < Duration::from_secs(40), "{tool} does not come back");
            for q in self.sh.s.agent.waiting() {
                self.sh.s.agent.answer(q.id, true, false)
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5))
        }
        call.join().unwrap()
    }
}
impl Rig {
    fn quit(&mut self) -> bool {
        let Rig { sh, h, .. } = self;
        pn_views::leave::may_quit(&mut sh.s, &mut h.ui)
    }
    fn quits(&mut self) {
        self.until("it quits", |r| r.h.platform().log.iter().any(|l| l == "quit"))
    }
    /// A voice or a screen is recorded for two seconds.
    fn record(&mut self, what: &str) -> Vec<Goes> {
        use pn_engine::capture::{FakeEye, Fakes};
        let app = self.sh.s.app.clone();
        let mut l = vec![speaks(&app)];
        if what == "voice" {
            begin(self);
            return l;
        }
        let eye = FakeEye::new("display:1", 64, 36);
        app.engine.capture.set_fakes(Some(Fakes { eyes: vec![eye.clone()], microphone: None, system: None }));
        app.doors.set(&[Door::Capture]);
        l.push(Goes::on(move || {
            let mut b = pn_media::PixelBuffer::new(64, 36, pn_gpu::fourcc(b"420v")).unwrap();
            b.map_write(0, |p, _| p.fill(90)).unwrap();
            b.map_write(1, |p, _| p.fill(128)).unwrap();
            eye.push(&b.freeze(), pn_audio::device::host_time_ns());
            std::thread::sleep(Duration::from_millis(30))
        }));
        app.call(&Ctx { actor: "person", ..Ctx::none() }, "capture", json!({"op": "record", "sources": ["display:1"], "codec": "av1", "rate": 25, "name": "x"})).unwrap();
        self.until("it records", |r| r.sh.s.app.engine.capture.status().phase == pn_engine::capture::Phase::Recording);
        self.run(2000);
        l
    }
}
/// Seconds of what was recorded, as the project says that lies at `file` and as another session opens it.
fn recorded(file: &Path) -> Vec<f64> {
    let copy = file.with_file_name("copy.pounce");
    std::fs::copy(file, &copy).unwrap();
    let b = App::new(Engine::new());
    b.call(&Ctx::none(), "project", json!({"op": "open", "path": copy})).unwrap();
    let p = b.project();
    p.media.values().filter(|m| !m.info.is_still() && Path::new(&m.path).exists()).map(|m| m.info.duration.secs()).collect()
}
/// Cmd+Q, the menu, the last window and the end of the session ask the same (`may_quit`): the recording ends as with Stop, it is in the project and that is in its file, and then it quits.
#[test]
fn quitting_ends_a_recording_as_stop_does() {
    for what in ["voice", "screen"] {
        let d = folder(what);
        let mut r = Rig::new(&d);
        let _g = r.record(what);
        assert!(!r.quit(), "{what}: first it ends");
        assert!(!r.quit(), "{what}: asked twice, done once");
        r.quits();
        let l = recorded(&d.join("film.pounce"));
        assert!(!r.sh.s.app.engine.recording() && l.len() == 1 && l[0] > 0.6, "{what}: {l:?}");
        assert!(r.sh.s.win.ask.is_empty(), "nobody is asked anything");
    }
}
/// A project that has no file yet: what was recorded is a change like others, and the person is asked whether it is saved.
#[test]
fn quitting_with_a_recording_in_a_project_without_a_file() {
    let mut r = Rig::new(&folder("none"));
    let app = r.sh.s.app.clone();
    app.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "new", "name": "Untitled"})).unwrap();
    for (tool, a) in [("timeline", json!({"op": "create", "name": "Main", "rate": "25"})), ("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "30"}, "mode": "append"})), ("track", json!({"op": "add", "kind": "audio"}))] {
        app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap();
    }
    r.settle();
    let _g = r.record("voice");
    assert!(!r.quit());
    r.until("the person is asked", |r| !r.sh.s.win.ask.is_empty());
    assert!(!app.engine.recording() && app.project().media.len() == 1, "with what was recorded");
    r.run(300);
    assert!(!r.h.platform().log.iter().any(|l| l == "quit"));
}
/// The same of a voice when the person closes the project, begins another one or opens one. A screen that is recorded goes on.
#[test]
fn leaving_the_project_ends_a_recording_as_stop_does() {
    use pn_views::leave::{To, go};
    for (what, to) in [("voice", To::Close), ("voice", To::New), ("voice", To::Open(PathBuf::new())), ("voice", To::Beside(PathBuf::new()))] {
        let d = folder(&format!("{what}-{}", format!("{to:?}").chars().take_while(|c| c.is_alphabetic()).collect::<String>()));
        let mut r = Rig::new(&d);
        let other = d.join("other.pounce");
        std::fs::copy(d.join("film.pounce"), &other).unwrap();
        let to = match to {
            To::Open(_) => To::Open(other),
            To::Beside(_) => To::Beside(other),
            t => t,
        };
        let was = r.sh.s.app.engine.doc.opened();
        r.sh.s.prefs.autosave = true;
        let _g = r.record(what);
        let Rig { sh, h, .. } = &mut r;
        go(&mut sh.s, &mut h.ui, to.clone());
        r.until("another one is open", |r| r.sh.s.app.engine.doc.opened() != was);
        let l = recorded(&d.join("film.pounce"));
        assert!(!r.sh.s.app.engine.recording() && l.len() == 1 && l[0] > 0.6, "{what}, {to:?}: {l:?}");
    }
}
/// What does not come to its end holds up nothing: after the limit it quits, and what is on the disk can be opened. (Whoever is told of the take does not come back for a while, or
/// nobody waits at all.)
#[test]
fn a_recording_that_does_not_end_holds_up_nothing() {
    for (name, limit) in [("hangs", Duration::from_millis(600)), ("late", Duration::ZERO)] {
        let d = folder(name);
        let mut r = Rig::new(&d);
        let app = r.sh.s.app.clone();
        let _g = r.record("voice");
        r.run(1200);
        let free = Arc::new(AtomicBool::new(name == "late"));
        let f = free.clone();
        app.engine.doc.listen(move |_, _| {
            let t = Instant::now();
            while std::thread::current().name() == Some("voice-over") && !f.load(Acquire) && t.elapsed() < Duration::from_secs(40) {
                std::thread::sleep(Duration::from_millis(10))
            }
        });
        r.sh.s.win.leave.limit = Some(limit);
        assert!(!r.quit());
        let t = Instant::now();
        while !r.h.platform().log.iter().any(|l| l == "quit") && t.elapsed() < Duration::from_secs(10) {
            r.step();
            std::thread::sleep(Duration::from_millis(10))
        }
        let (long, hung) = (t.elapsed(), app.engine.recording());
        free.store(true, Release);
        assert!(long < Duration::from_secs(8) && (hung || name == "late"), "{name}: {long:?}, {hung}");
        let f = std::fs::read_dir(d.join("Voice")).unwrap().flatten().next().expect("the file is there").path();
        // (as the end of the process leaves it)
        let copy = d.join("left.wav");
        std::fs::copy(f, &copy).unwrap();
        let o = App::new(Engine::new()).call(&Ctx::none(), "media_import", json!({"paths": [copy]})).unwrap().json;
        assert!(o["imported"].as_array().is_some_and(|v| v.len() == 1), "{name}: {o}");
    }
}
/// A key of the person's desk for which an assistant has said that it runs the window's Stop.
#[test]
fn a_key_that_runs_a_command_of_the_window() {
    use pn_commands::control::{Event, Raw};
    let mut r = Rig::new(&folder("key"));
    let app = r.sh.s.app.clone();
    let _g = r.record("voice");
    app.doors.set(&[Door::Surfaces]);
    app.control.feed(Event::now("midi:K", Raw::Came));
    r.run(50);
    r.agent("device", json!({"op": "midi_map", "control": "note/3/7", "command": "play.stop"})).unwrap();
    assert!(r.agent("command_run", json!({"id": "play.stop"})).is_err_and(|e| e.contains("theirs to end")), "the assistant itself does not");
    assert!(app.engine.voice.busy());
    app.control.feed(Event::now("midi:K", Raw::Midi(vec![0x92, 7, 127])));
    let t = Instant::now();
    while app.engine.voice.busy() {
        assert!(t.elapsed() < Duration::from_secs(20), "the person is held back: {:?}", app.call(&Ctx::none(), "device", json!({"op": "state"})).unwrap().json["problems"]);
        for q in r.sh.s.agent.waiting() {
            r.sh.s.agent.answer(q.id, true, false)
        }
        r.step();
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!(app.project().media.values().any(|m| !m.info.is_still()), "and it is kept");
}
