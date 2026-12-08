//! What macOS has to give is asked for in one way, whatever it is (`pn_views::permit`): the microphone, cameras, the screen, files of folders and disks that it asks about; and
//! what was begun goes on by itself where that is safe. And the language of a recording that was found out: another one is one press. The Mac is a stand-in in everything: no
//! test reads a permission of this one, asks for one, listens to anything, or opens a device or a folder of its person.
use pn_base::*;
use pn_commands::permit::{Mac, Place, Thing};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_speech::{Access, Ctl, Heard, Language, Recogniser, State};
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::agent::Class;
use pn_views::objects::Obj;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
/// A Mac: what its person has decided about devices and folders.
struct Stand {
    access: parking_lot::Mutex<std::collections::HashMap<Thing, Access>>,
    asked: parking_lot::Mutex<Vec<Thing>>,
    open: parking_lot::Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// A folder that is a disk, and whether macOS lets Pounce read it.
    card: PathBuf,
    reads: AtomicBool,
    /// What the system says where it does not: 1 is macOS ("operation not permitted"), 13 the rights of the file ("permission denied").
    errno: std::sync::atomic::AtomicI32,
}
impl Stand {
    fn set(&self, t: Thing, a: Access) {
        self.access.lock().insert(t, a);
    }
    /// The person answers macOS's own question.
    fn says(&self, t: Thing, a: Access) {
        let done = self.open.lock().take().expect("macOS asks");
        self.set(t, a);
        done()
    }
    fn asked(&self) -> Vec<Thing> {
        self.asked.lock().clone()
    }
}
impl Mac for Stand {
    fn access(&self, t: Thing) -> Access {
        self.access.lock().get(&t).copied().unwrap_or(Access::NotAsked)
    }
    fn can_ask(&self, _: Thing) -> std::result::Result<(), &'static str> {
        Ok(())
    }
    fn ask(&self, t: Thing, done: Box<dyn Fn() + Send + Sync>) {
        self.asked.lock().push(t);
        *self.open.lock() = Some(done)
    }
    fn reads(&self, p: &Path) -> std::io::Result<()> {
        // (a file that is not there yet is nothing that could be kept)
        if p.starts_with(&self.card) && !p.exists() {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        if p.starts_with(&self.card) && !self.reads.load(SeqCst) { Err(std::io::Error::from_raw_os_error(self.errno.load(SeqCst))) } else { Ok(()) }
    }
    fn place(&self, p: &Path) -> Option<Place> {
        p.starts_with(&self.card).then(|| Place::Disk("CARD".into()))
    }
}
/// The ears of it: languages that are there, and how sure each is of what it hears.
struct Ears {
    name: String,
    here: parking_lot::Mutex<Vec<(&'static str, f32)>>,
    access: parking_lot::Mutex<Access>,
    mine: Vec<String>,
}
impl Ears {
    fn new(here: &[(&'static str, f32)], mine: &[&str]) -> Arc<Ears> {
        static N: AtomicUsize = AtomicUsize::new(0);
        let name = format!("script-hearing-{}-{}", std::process::id(), N.fetch_add(1, Relaxed));
        let e = Arc::new(Ears { name, here: parking_lot::Mutex::new(here.to_vec()), access: parking_lot::Mutex::new(Access::Allowed), mine: mine.iter().map(|s| s.to_string()).collect() });
        pn_speech::use_recogniser(e.clone());
        e
    }
}
impl Recogniser for Ears {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn state(&self, l: &Language) -> State {
        match *self.access.lock() {
            Access::Allowed => self.installed(l),
            Access::Refused => State::Refused,
            _ => State::NotAsked,
        }
    }
    fn installed(&self, l: &Language) -> State {
        if self.here.lock().iter().any(|h| h.0 == l.id) { State::Ready } else { State::NotInstalled }
    }
    fn languages(&self) -> Vec<Language> {
        ["zh-Hans", "en", "ja"].iter().filter_map(|l| Language::find(l)).collect()
    }
    fn recognise(&self, r: &pn_speech::Request, _: &Ctl) -> Result<Vec<Heard>> {
        let c = self.here.lock().iter().find(|h| h.0 == r.language.id).unwrap().1;
        let n = (r.samples.len() as f64 / r.rate as f64 / 0.4) as usize;
        let text = if r.language.wide() { "词" } else { "word" };
        Ok((0..n).map(|i| Heard { start: r.start + i as f64 * 0.4, end: r.start + i as f64 * 0.4 + 0.36, text: text.into(), confidence: c }).collect())
    }
    fn access(&self) -> Access {
        *self.access.lock()
    }
    fn preferred(&self) -> Vec<String> {
        self.mine.clone()
    }
}
struct Call {
    h: std::thread::JoinHandle<()>,
    rx: std::sync::mpsc::Receiver<std::result::Result<Value, String>>,
}
struct T {
    sh: Shell,
    hl: Headless,
    paint: pn_ui::render::Renderer,
    mac: Arc<Stand>,
    mic: Arc<pn_audio::record::Fake>,
    media: Id,
    dir: PathBuf,
    /// Files of the test, for the end of it.
    made: Vec<PathBuf>,
    _home: Home,
}
/// Sentences with a breath between them, 12 s.
fn speech() -> Vec<f32> {
    let said: Vec<(f64, f64)> = (0..4).map(|i| (0.4 + i as f64 * 2.9, 2.8 + i as f64 * 2.9)).collect();
    pn_speech::script::voice(12.0, &said, 48000)
}
impl T {
    fn new(lang: Lang) -> T {
        let home = Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        pn_views::strings::register();
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("pounce-b-hearing-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
        let card = dir.join("CARD");
        std::fs::create_dir_all(&card).unwrap();
        let (wav, lesson) = (dir.join("Lesson.wav"), card.join("Card.wav"));
        pn_audio::offline::write_wav(&wav, 48000, 1, 16, &speech()).unwrap();
        pn_audio::offline::write_wav(&lesson, 48000, 1, 16, &speech()).unwrap();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        let mic = pn_audio::record::Fake::new(1, 48000.0);
        app.engine.voice.set_fake(Some(mic.clone()));
        let mac = Arc::new(Stand { access: Default::default(), asked: Default::default(), open: Default::default(), card, reads: AtomicBool::new(true), errno: 1.into() });
        *app.mac.write() = mac.clone();
        let by = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap();
        by("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
        by("track", json!({"op": "add", "kind": "audio"}));
        by("media_import", json!({"paths": [wav]}));
        let media = app.project().media.values().next().unwrap().id;
        let sh = Shell::new(app.clone());
        *app.ui.write() = Some(sh.host.clone());
        pn_views::agent::install(&app, &sh.s.agent);
        sh.s.agent.hear("Claude", true);
        let mut t = T { sh, hl: Headless::new(1440.0, 900.0, 1.0), paint: pn_ui::render::Renderer::new().unwrap(), mac, mic, media, dir, made: vec![wav, lesson], _home: home };
        t.frames(4);
        t
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.hl.ui) {
                self.hl.event(e);
            }
            let T { sh, hl, .. } = self;
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.hl.ui, &mut self.paint);
            // (what is asked about an agent's own rights is agreed to; nothing of macOS is)
            for q in self.sh.s.agent.waiting().iter().filter(|q| q.class != Class::System) {
                self.sh.s.agent.answer(q.id, true, true)
            }
        }
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&T) -> bool) {
        let t0 = Instant::now();
        while !f(self) {
            assert!(t0.elapsed().as_secs() < 40, "{what}: did not happen\n{}", self.hl.dump());
            self.frames(1);
            std::thread::sleep(Duration::from_millis(4));
        }
        self.frames(2)
    }
    /// For a while nothing of this happens.
    #[track_caller]
    fn never(&mut self, what: &str, f: impl Fn(&T) -> bool) {
        let t0 = Instant::now();
        while t0.elapsed().as_millis() < 900 {
            self.frames(1);
            assert!(!f(self), "{what}\n{}", self.hl.dump());
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    fn begin(&self, actor: &'static str, tool: &'static str, a: Value) -> Call {
        let (app, (tx, rx)) = (self.sh.s.app.clone(), std::sync::mpsc::channel());
        let h = sys::spawn("agent", sys::Qos::UserInitiated, move || _ = tx.send(app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))));
        Call { h, rx }
    }
    fn record(&self, actor: &'static str) -> Call {
        self.begin(actor, "audio_record", json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0}))
    }
    fn transcribe(&self, actor: &'static str, language: &str) -> Call {
        self.begin(actor, "transcribe", json!({"op": "create", "ids": [format!("media:{}", self.media)], "language": language}))
    }
    #[track_caller]
    fn end(&mut self, c: Call) -> std::result::Result<Value, String> {
        self.until("the call ends", |_| c.h.is_finished());
        c.h.join().unwrap();
        c.rx.recv().unwrap()
    }
    /// Title and body of the question in the middle of the window.
    fn question(&self) -> Option<(String, String)> {
        self.hl.tree().nodes.iter().find(|n| n.role == Role::Dialog && n.path.contains("permit")).map(|n| (n.label.clone(), n.value.clone()))
    }
    #[track_caller]
    fn asked(&mut self) -> (String, String) {
        self.until("the question", |t| t.question().is_some());
        self.frames(45);
        self.question().unwrap()
    }
    #[track_caller]
    fn press_in(&mut self, part: &str, label: &str) {
        let n = self.hl.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button && n.path.contains(part));
        let p = n.unwrap_or_else(|| panic!("no button {label}\n{}", self.hl.dump())).path.clone();
        let T { sh, hl, .. } = self;
        hl.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.frames(2)
    }
    #[track_caller]
    fn press(&mut self, label: &str) {
        self.press_in("permit", label)
    }
    fn opened(&mut self) -> Vec<String> {
        self.hl.platform().log.iter().filter_map(|l| l.strip_prefix("open_url ").map(str::to_string)).collect()
    }
    fn languages(&self) -> Vec<String> {
        self.sh.s.app.project().media[&self.media].heard().map(|t| t.language.clone()).collect()
    }
    fn rolls(&self) -> bool {
        self.mic.open()
    }
    fn stop(&mut self) {
        self.sh.s.app.engine.voice.cancel().unwrap();
        self.frames(2)
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = self.sh.s.app.engine.voice.cancel();
        *self.sh.s.app.ui.write() = None;
        for f in &self.made {
            let _ = std::fs::remove_file(f);
        }
        // (only when they are empty)
        let _ = std::fs::remove_dir(self.dir.join("CARD"));
        let _ = std::fs::remove_dir(&self.dir);
    }
}
const WHO: &str = "agent:Claude";
const PRIVACY: &str = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?";
fn code(e: &str) -> String {
    pn_commands::errors::told("audio_record", e)["code"].as_str().unwrap().to_string()
}
/// An agent records: the person is asked in the window, macOS only after Allow, and then the recording begins by itself.
#[test]
fn the_microphone_for_an_agent() {
    let _g = ONE.lock();
    for (lang, title, parts, allow) in [
        (Lang::En, "Allow the microphone?", ["Claude wants to record, which needs the microphone.", "macOS asks once more"], "Allow"),
        (Lang::Zh, "允许使用麦克风？", ["Claude 想录音，需要使用麦克风。", "macOS 会再确认一次"], "允许"),
    ] {
        let mut t = T::new(lang);
        let c = t.record(WHO);
        let (head, body) = t.asked();
        assert!(head == title && parts.iter().all(|p| body.contains(p)), "{head}: {body}");
        assert!(t.mac.asked().is_empty() && !c.h.is_finished() && !t.rolls());
        t.press(allow);
        assert!(t.mac.asked() == [Thing::Microphone] && t.question().is_none() && !t.rolls());
        t.mac.clone().says(Thing::Microphone, Access::Allowed);
        t.end(c).unwrap();
        assert!(t.rolls(), "it did not go on");
        t.stop();
        // given once, nothing is asked any more
        let c = t.record(WHO);
        t.end(c).unwrap();
        assert!(t.rolls() && t.mac.asked().len() == 1);
    }
}
/// Not now: told, kept until Pounce quits. Refused before: the page of it, and nothing is recorded at a moment that nobody chose. No time to wait: a code of its own.
#[test]
fn the_microphone_is_refused() {
    let _g = ONE.lock();
    let mut t = T::new(Lang::En);
    let c = t.record(WHO);
    t.asked();
    t.press("Not now");
    let e = t.end(c).unwrap_err();
    assert!(e.contains("was asked for the microphone and said not now") && code(&e) == "not_allowed", "{e}");
    let c = t.record("agent:other");
    let e = t.end(c).unwrap_err();
    assert!(e.contains("was asked") && t.question().is_none() && t.mac.asked().is_empty() && !t.rolls(), "{e}");

    let mut t = T::new(Lang::En);
    t.mac.set(Thing::Microphone, Access::Refused);
    let c = t.record(WHO);
    let (head, body) = t.asked();
    assert!(head == "The microphone is off for Pounce" && body.contains("System Settings › Privacy & Security › Microphone"), "{head}: {body}");
    t.press("Open System Settings");
    assert_eq!(t.opened(), [format!("{PRIVACY}Privacy_Microphone")]);
    t.mac.set(Thing::Microphone, Access::Allowed);
    t.never("it recorded by itself", T::rolls);
    let e = t.end(c).unwrap_err();
    assert!(e.contains("has opened System Settings") && code(&e) == "not_allowed", "{e}");
    let c = t.record(WHO);
    t.end(c).unwrap();
    assert!(t.rolls());

    let mut t = T::new(Lang::En);
    t.sh.s.agent.permits.hurry(Duration::from_millis(300));
    let c = t.record(WHO);
    let e = t.end(c).unwrap_err();
    assert!(e.contains("is being asked for the microphone") && code(&e) == "being_asked", "{e}");
    assert!(t.question().is_some(), "the question stands");
    // macOS's own no
    t.asked();
    t.press("Allow");
    t.mac.clone().says(Thing::Microphone, Access::Refused);
    let c = t.record(WHO);
    let e = t.end(c).unwrap_err();
    assert!(e.contains("macOS does not allow it") && e.contains("› Microphone") && t.question().is_none(), "{e}");
}
/// An agent that may not record is asked about first: macOS is another matter, and comes after it.
#[test]
fn the_right_of_the_agent_comes_first() {
    let _g = ONE.lock();
    let mut t = T::new(Lang::En);
    t.sh.s.agent.hear("Claude", false);
    let c = t.record(WHO);
    let e = t.end(c).unwrap_err();
    assert!(t.question().is_none() && t.mac.asked().is_empty() && !e.contains("macOS"), "{e}");
}
/// The person's own key for recording: asked, and after macOS's yes it begins; refused before, the page opens and nothing is said twice.
#[test]
fn the_person_records() {
    let _g = ONE.lock();
    let mut t = T::new(Lang::En);
    t.sh.s.page = pn_views::session::Page::Audio;
    t.frames(3);
    t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "audio_record", json!({"op": "arm", "tracks": ["A1"]})).unwrap();
    t.until("the track is armed", |t| !t.sh.s.audio.voice.armed.is_empty());
    t.hl.ui.run("audio.record");
    let (head, body) = t.asked();
    assert!(head == "Allow the microphone?" && body.starts_with("Recording needs the microphone."), "{head}: {body}");
    t.press("Allow");
    assert!(!t.rolls());
    t.mac.clone().says(Thing::Microphone, Access::Allowed);
    t.until("it records", T::rolls);
    t.stop();
    let n = t.said().len();
    for said in ["Not now", "Open System Settings"] {
        t.mac.set(Thing::Microphone, Access::Refused);
        t.hl.ui.run("audio.record");
        t.asked();
        t.press(said);
        t.never("it records", T::rolls);
    }
    assert_eq!(t.opened(), [format!("{PRIVACY}Privacy_Microphone")]);
    assert_eq!(t.said().len(), n, "their own no is not told to them: {:?}", t.said());
}
/// Cameras, and the screen, for which macOS has only System Settings.
#[test]
fn cameras_and_the_screen() {
    let _g = ONE.lock();
    let mut t = T::new(Lang::En);
    let eye = pn_engine::capture::FakeEye::stick("camera:stick", vec![pn_media::capture::Format { width: 64, height: 36, rates: vec![25.0] }]);
    t.sh.s.app.engine.capture.set_fakes(Some(pn_engine::capture::Fakes { eyes: vec![eye.clone()], microphone: None, system: None }));
    t.sh.s.app.doors.set(&[pn_commands::doors::Door::Capture]);
    let live = json!({"op": "live_grade", "action": "start", "source": "camera:stick"});
    let c = t.begin("person", "capture", live);
    let (head, body) = t.asked();
    assert!(head == "Allow the camera?" && body.contains("This needs the camera."), "{head}: {body}");
    assert!(!eye.open());
    t.press("Allow");
    assert_eq!(t.mac.asked(), [Thing::Camera]);
    t.mac.clone().says(Thing::Camera, Access::Allowed);
    t.until("the camera is open", |_| eye.open() || c.h.is_finished());
    // (it waits for a picture)
    let mut b = pn_media::PixelBuffer::new(64, 36, pn_gpu::fourcc(b"420v")).unwrap();
    b.map_write(0, |p, _| p.fill(90)).unwrap();
    b.map_write(1, |p, _| p.fill(128)).unwrap();
    let b = b.freeze();
    let t0 = Instant::now();
    while !c.h.is_finished() && t0.elapsed().as_secs() < 30 {
        eye.push(&b, pn_audio::device::host_time_ns());
        t.frames(1);
        std::thread::sleep(Duration::from_millis(20));
    }
    t.end(c).unwrap();
    assert!(t.sh.s.app.engine.live_in.status().is_some(), "it did not go on");
    t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "capture", json!({"op": "live_grade", "action": "stop"})).unwrap();
    // the screen, and the sound of the Mac
    t.mac.set(Thing::Screen, Access::Refused);
    for sources in [json!(["display:1"]), json!(["system"])] {
        let c = t.begin("person", "capture", json!({"op": "record", "sources": sources, "codec": "av1"}));
        let (head, body) = t.asked();
        assert!(head == "Allow recording of the screen?" && body.contains("Screen & System Audio Recording, then open Pounce again"), "{head}: {body}");
        let n = t.mac.asked().len();
        t.press("Open System Settings");
        assert!(t.mac.asked().len() == n + 1 && t.opened().last() == Some(&format!("{PRIVACY}Privacy_ScreenCapture")), "macOS lists only those who have asked");
        assert!(t.end(c).unwrap_err().contains("cancelled") && !t.sh.s.app.engine.capture.busy());
    }
    // an agent records no screen, and nobody is asked because of one
    let c = t.begin(WHO, "capture", json!({"op": "record", "sources": ["display:1"]}));
    assert!(t.end(c).is_err() && t.question().is_none());
}
/// Files on a disk that macOS keeps from Pounce: whoever wants them, the person is told where it is allowed, and the import goes on by itself when it is.
#[test]
fn files_that_macos_keeps() {
    let _g = ONE.lock();
    for (lang, title, part, open) in [
        (Lang::En, "macOS does not let Pounce into the disk “CARD”", "Claude wants to use “Card.wav” there.", "Open System Settings"),
        (Lang::Zh, "macOS 不允许 Pounce 访问磁盘“CARD”", "Claude 想使用其中的“Card.wav”。", "打开系统设置"),
    ] {
        let mut t = T::new(lang);
        t.mac.reads.store(false, SeqCst);
        let f = t.made[1].clone();
        let c = t.begin(WHO, "media_import", json!({"paths": [f]}));
        let (head, body) = t.asked();
        assert!(head == title && body.contains(part) && body.contains(if lang == Lang::En { "Files & Folders" } else { "文件与文件夹" }), "{head}: {body}");
        t.press(open);
        assert_eq!(t.opened(), [format!("{PRIVACY}Privacy_FilesAndFolders")]);
        t.never("it went on without it", |t| t.sh.s.app.project().media.len() > 1);
        assert!(!c.h.is_finished());
        t.mac.reads.store(true, SeqCst);
        t.end(c).unwrap();
        assert_eq!(t.sh.s.app.project().media.len(), 2, "it did not go on");
    }
    // not now, and what is elsewhere needs nothing
    let mut t = T::new(Lang::En);
    t.mac.reads.store(false, SeqCst);
    let f = t.made[1].clone();
    let c = t.begin(WHO, "media_import", json!({"paths": [f]}));
    t.asked();
    t.press("Not now");
    let e = t.end(c).unwrap_err();
    assert!(e.contains("was asked for access to the disk 'CARD'") && e.contains("said not now"), "{e}");
    let f = t.made[0].clone();
    let c = t.begin(WHO, "media_import", json!({"paths": [f]}));
    t.end(c).unwrap();
    assert!(t.question().is_none());
    // what the rights of the file forbid is nothing that macOS could give
    let mut t = T::new(Lang::En);
    t.mac.reads.store(false, SeqCst);
    t.mac.errno.store(13, SeqCst);
    let f = t.made[1].clone();
    let c = t.begin(WHO, "media_import", json!({"paths": [f]}));
    t.end(c).unwrap();
    assert!(t.question().is_none());
    t.mac.errno.store(1, SeqCst);
    // written there
    let to = t.dir.join("CARD").join("list.csv");
    let c = t.begin("person", "report", json!({"op": "write", "list": "media", "path": to}));
    t.asked();
    t.press("Not now");
    assert!(t.end(c).unwrap_err().contains("cancelled"));
}
/// A project whose media lie there.
#[test]
fn media_of_a_project_that_macos_keeps() {
    let _g = ONE.lock();
    let mut t = T::new(Lang::En);
    let (card, file) = (t.made[1].clone(), t.dir.join("Lesson.pounce"));
    let by = |t: &T, tool: &str, a: Value| t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap();
    by(&t, "media_import", json!({"paths": [card]}));
    by(&t, "project", json!({"op": "save_as", "path": file}));
    t.made.push(file.clone());
    t.frames(4);
    assert!(t.question().is_none());
    t.mac.reads.store(false, SeqCst);
    by(&t, "project", json!({"op": "new", "discard": true}));
    t.frames(4);
    by(&t, "project", json!({"op": "open", "path": file, "discard": true}));
    let (head, body) = t.asked();
    assert!(head.contains("the disk “CARD”") && body.starts_with("“Card.wav” is there."), "{head}: {body}");
    t.press("Not now");
    t.never("it is asked again", |t| t.question().is_some());
    // (it lets go of its file, and the folder of the test can go)
    by(&t, "project", json!({"op": "new", "discard": true}));
}
/// Nothing is asked for when nothing needs it: not at the start, not by looking.
#[test]
fn nothing_asks_before_something_needs_it() {
    let _g = ONE.lock();
    let mut t = T::new(Lang::En);
    t.mac.reads.store(false, SeqCst);
    t.sh.s.app.doors.set(&[pn_commands::doors::Door::Capture]);
    t.sh.s.app.engine.capture.set_fakes(Some(Default::default()));
    t.hl.ui.persist.set_bool("section/app/capture", true);
    t.hl.ui.run("connections.show");
    t.frames(20);
    t.sh.s.page = pn_views::session::Page::Audio;
    t.frames(20);
    for (tool, a) in [("audio_record", json!({"op": "devices"})), ("audio_record", json!({"op": "state"})), ("capture", json!({"op": "devices"})), ("audio_record", json!({"op": "start", "track": "A1", "dry_run": true}))] {
        let c = t.begin(WHO, tool, a);
        t.end(c).unwrap();
    }
    t.never("somebody is asked", |t| t.question().is_some() || !t.mac.asked().is_empty());
    assert!(t.sh.s.agent.waiting().is_empty());
}
/// What the person goes to System Settings for goes on by itself when it is there: the permission, and a language that is downloaded meanwhile.
#[test]
fn it_goes_on_by_itself() {
    let _g = ONE.lock();
    for who in ["person", WHO] {
        let ears = Ears::new(&[("en", 0.9)], &[]);
        *ears.access.lock() = Access::Refused;
        let mut t = T::new(Lang::En);
        let c = t.transcribe(who, "zh-Hans");
        let (_, body) = t.asked();
        assert!(body.contains("Pounce goes on by itself as soon as it may."), "{body}");
        t.press("Open System Settings");
        t.never("it went on without it", |t| t.question().is_some());
        *ears.access.lock() = Access::Allowed;
        let (head, body) = t.asked();
        assert!(head == "Chinese (Simplified) is not on this Mac" && body.contains("Pounce goes on by itself when it is there."), "{head}: {body}");
        t.press("Open System Settings");
        t.frames(10);
        ears.here.lock().push(("zh-Hans", 0.9));
        t.end(c).unwrap();
        assert_eq!(t.languages(), ["zh-Hans"], "{who}");
    }
    // whoever asks for an answer gets one in time
    Ears::new(&[("en", 0.9)], &[]);
    let mut t = T::new(Lang::En);
    t.sh.s.agent.permits.hurry(Duration::from_millis(1500));
    let c = t.transcribe(WHO, "zh-Hans");
    t.asked();
    t.press("Open System Settings");
    let e = t.end(c).unwrap_err();
    assert!(e.contains("has opened System Settings") && e.contains("not there yet"), "{e}");
}
/// English alone is on this Mac and it is not English: the language that it probably is is asked for, and nothing is written down until it is there.
#[test]
fn what_is_not_that_language_is_not_written_down() {
    let _g = ONE.lock();
    for (lang, part) in [(Lang::En, "“Lesson.wav” does not sound like English. It is probably in Chinese (Simplified)"), (Lang::Zh, "“Lesson.wav”听起来不是英语，可能是简体中文")] {
        let ears = Ears::new(&[("en", 0.15)], &["zh-Hans-CN", "en-CN"]);
        let mut t = T::new(lang);
        let c = t.transcribe(WHO, "auto");
        let (_, body) = t.asked();
        assert!(body.contains(part), "{body}");
        t.press(if lang == Lang::En { "Open System Settings" } else { "打开系统设置" });
        t.frames(5);
        assert!(t.languages().is_empty());
        ears.here.lock().push(("zh-Hans", 0.9));
        let o = t.end(c).unwrap();
        assert_eq!((t.languages(), &o["transcripts"][0]["auto"]["by"]), (vec!["zh-Hans".to_string()], &json!("heard")), "{o}");
    }
    let mut t = T::new(Lang::En);
    Ears::new(&[("en", 0.15)], &["zh-Hans-CN"]);
    let c = t.transcribe(WHO, "auto");
    t.asked();
    t.press("Not now");
    let e = t.end(c).unwrap_err();
    assert!(e.contains("it does not sound like English") && e.contains("language=en would do now") && t.languages().is_empty(), "{e}");
    let c = t.transcribe(WHO, "en");
    t.end(c).unwrap();
    assert_eq!(t.languages(), ["en"]);
}
/// What was taken for the wrong language is one press from the other: it is listened to again, the wrong words are gone, and one undo brings them back.
#[test]
fn another_language_is_one_press() {
    let _g = ONE.lock();
    Ears::new(&[("zh-Hans", 0.4), ("en", 0.8)], &["en-US"]);
    let mut t = T::new(Lang::En);
    t.sh.s.page = pn_views::session::Page::Edit;
    t.frames(3);
    t.sh.s.click(Obj::Media(t.media), None);
    t.frames(3);
    t.hl.ui.run("transcript.create");
    t.until("it is transcribed", |t| !t.languages().is_empty());
    assert_eq!(t.languages(), ["en"]);
    t.until("it is said in which language", |t| t.said().iter().any(|n| n.contains("words transcribed · English")));
    // the recording is what the panel shows
    let seg = t.hl.tree().nodes.iter().find(|n| n.label == "Recording" && n.path.contains("show")).map(|n| n.path.clone());
    if let Some(p) = seg {
        let T { sh, hl, .. } = &mut t;
        hl.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    }
    t.until("the panel says so", |t| t.hl.tree().nodes.iter().any(|n| n.path.contains("tongue") && n.value.contains("English (automatic)")));
    t.press_in("tongue", "Use Chinese (Simplified)");
    t.until("it is listened to again", |t| t.languages() == ["zh-Hans"]);
    t.until("nothing is automatic any more", |t| !t.hl.tree().nodes.iter().any(|n| n.path.contains("tongue") && n.value.contains("automatic")));
    t.hl.ui.run("edit.undo");
    t.until("undone", |t| t.languages() == ["en"]);
    t.hl.ui.run("edit.redo");
    t.until("done again", |t| t.languages() == ["zh-Hans"]);
    // an agent's is told in the same place, and can be put away
    let c = t.transcribe(WHO, "auto");
    let o = t.end(c).unwrap();
    assert_eq!(o["transcripts"][0]["auto"]["others"], json!(["zh-Hans"]), "{o}");
    t.until("the panel says so", |t| t.hl.tree().nodes.iter().any(|n| n.path.contains("tongue") && n.value.contains("English (automatic)")));
    t.press_in("tongue", "Close");
    t.until("it is put away", |t| !t.hl.tree().nodes.iter().any(|n| n.path.contains("tongue") && n.value.contains("automatic")));
}
/// Words whose times are estimated say so where they are cut.
#[test]
fn estimated_words_say_so() {
    let _g = ONE.lock();
    let h = |a: f64, b: f64, t: &str| Heard { start: a, end: b, text: t.into(), confidence: 0.9 };
    pn_speech::use_recogniser(Arc::new(pn_speech::script::Script::new("en", vec![h(0.5, 2.5, "one two three four"), h(3.4, 4.0, "five")])));
    let mut t = T::new(Lang::En);
    t.sh.s.page = pn_views::session::Page::Edit;
    t.sh.s.app.call(&Ctx::none(), "place", json!({"source": {"media": format!("media:{}", t.media)}, "mode": "append"})).unwrap();
    let c = t.transcribe(WHO, "en");
    t.end(c).unwrap();
    t.hl.ui.post(pn_views::browser::ShowTab("transcript"));
    t.until("the words", |t| t.hl.tree().nodes.iter().any(|n| n.label == "five" && n.path.contains("/w")));
    let info = |t: &T| t.hl.tree().nodes.iter().find(|n| n.path.ends_with("/info") && n.label.contains("words")).map(|n| n.label.clone()).unwrap_or_default();
    let click = |t: &mut T, w: &str| {
        let p = t.hl.tree().nodes.iter().find(|n| n.label == w && n.role == Role::Button && n.path.contains("/w")).unwrap().path.clone();
        let T { sh, hl, .. } = t;
        hl.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        t.frames(3)
    };
    click(&mut t, "five");
    assert!(info(&t).starts_with("1 words · 0."), "{}", info(&t));
    click(&mut t, "two");
    assert!(info(&t).starts_with("1 words · about "), "{}", info(&t));
    let c = t.begin(WHO, "transcript", json!({"op": "delete", "words": [1, 1]}));
    let o = t.end(c).unwrap();
    assert!(o["estimated_cuts"] == 2 && o["say"].as_str().unwrap().contains("estimated"), "{o}");
    // what came as one is taken out whole: both ends are known
    t.hl.ui.run("edit.undo");
    t.frames(3);
    let c = t.begin(WHO, "transcript", json!({"op": "delete", "words": [0, 3]}));
    let o = t.end(c).unwrap();
    assert!(o["estimated_cuts"].is_null(), "{o}");
}
/// Pictures for people: POUNCE_HEARING_PICTURES names the folder.
#[test]
fn pictures() {
    let _g = ONE.lock();
    let Some(dir) = std::env::var_os("POUNCE_HEARING_PICTURES").map(PathBuf::from) else { return };
    for (lang, name) in [(Lang::Zh, "zh"), (Lang::En, "en"), (Lang::De, "de"), (Lang::Ja, "ja")] {
        let mut t = T::new(lang);
        let c = t.record(WHO);
        t.asked();
        t.hl.save_png(dir.join(format!("{name}-microphone.png"))).unwrap();
        let T { sh, hl, .. } = &mut t;
        hl.run("key escape", &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        let _ = t.end(c);
        t.mac.reads.store(false, SeqCst);
        let f = t.made[1].clone();
        let c = t.begin(WHO, "media_import", json!({"paths": [f]}));
        t.asked();
        t.hl.save_png(dir.join(format!("{name}-files.png"))).unwrap();
        let T { sh, hl, .. } = &mut t;
        hl.run("key escape", &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        let _ = t.end(c);
        Ears::new(&[("zh-Hans", 0.4), ("en", 0.8), ("ja", 0.1)], &["zh-Hans-CN"]);
        t.sh.s.page = pn_views::session::Page::Edit;
        t.sh.s.click(Obj::Media(t.media), None);
        t.frames(3);
        t.hl.ui.run("transcript.create");
        t.until("it is transcribed", |t| !t.languages().is_empty());
        t.sh.s.app.call(&Ctx::none(), "place", json!({"source": {"media": format!("media:{}", t.media)}, "mode": "append"})).unwrap();
        t.frames(30);
        t.hl.save_png(dir.join(format!("{name}-language.png"))).unwrap();
    }
}
