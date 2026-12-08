//! What macOS has to give is asked for in the window (`pn_views::permit`): speech recognition, and a language of it that is not on this Mac. The Mac is a stand-in: no
//! test reads a permission of this one, asks for one or listens to anything.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_speech::{Access, Ctl, Heard, Language, Recogniser, State};
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::agent::Class;
use pn_views::objects::Obj;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
type Done = Box<dyn Fn(Access) + Send>;
/// A Mac: what its owner has decided about speech recognition, and which languages are on it.
struct Mac {
    name: String,
    access: parking_lot::Mutex<Access>,
    here: Vec<&'static str>,
    /// How often macOS was told to ask, and who waits for what the person says to it.
    asked: AtomicUsize,
    open: parking_lot::Mutex<Option<Done>>,
    listened: AtomicUsize,
}
impl Mac {
    fn new(access: Access, here: &[&'static str]) -> Arc<Mac> {
        static N: AtomicUsize = AtomicUsize::new(0);
        let name = format!("script-mac-{}-{}", std::process::id(), N.fetch_add(1, Relaxed));
        let m = Arc::new(Mac { name, access: parking_lot::Mutex::new(access), here: here.to_vec(), asked: AtomicUsize::new(0), open: Default::default(), listened: AtomicUsize::new(0) });
        pn_speech::use_recogniser(m.clone());
        m
    }
    /// The person answers macOS's own question.
    fn says(&self, a: Access) {
        let done = self.open.lock().take().expect("macOS asks");
        *self.access.lock() = a;
        done(a)
    }
    fn asked(&self) -> usize {
        self.asked.load(SeqCst)
    }
}
impl Recogniser for Mac {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn state(&self, l: &Language) -> State {
        match *self.access.lock() {
            Access::NotAsked => State::NotAsked,
            Access::Refused => State::Refused,
            Access::Restricted => State::Restricted,
            Access::Allowed => self.installed(l),
        }
    }
    fn installed(&self, l: &Language) -> State {
        if self.here.contains(&l.id.as_str()) { State::Ready } else { State::NotInstalled }
    }
    fn languages(&self) -> Vec<Language> {
        ["zh-Hans", "en", "ja"].iter().filter_map(|l| Language::find(l)).collect()
    }
    fn recognise(&self, r: &pn_speech::Request, _: &Ctl) -> Result<Vec<Heard>> {
        assert_eq!(*self.access.lock(), Access::Allowed, "it listened unasked");
        self.listened.fetch_add(1, SeqCst);
        Ok(vec![Heard { start: r.start + 0.2, end: r.start + 0.6, text: "word".into(), confidence: 0.9 }])
    }
    fn access(&self) -> Access {
        *self.access.lock()
    }
    fn ask(&self, done: Done) -> Result<()> {
        self.asked.fetch_add(1, SeqCst);
        *self.open.lock() = Some(done);
        Ok(())
    }
}
struct Call {
    h: std::thread::JoinHandle<()>,
    rx: std::sync::mpsc::Receiver<std::result::Result<Value, String>>,
    stop: Arc<AtomicBool>,
}
struct T {
    sh: Shell,
    hl: Headless,
    paint: pn_ui::render::Renderer,
    media: Id,
    dir: std::path::PathBuf,
    _home: Home,
}
impl T {
    fn new(lang: Lang) -> T {
        let home = Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        pn_views::strings::register();
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("pounce-b-ask-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("Interview.wav");
        pn_audio::offline::write_wav(&wav, 48000, 1, 16, &pn_speech::script::voice(4.0, &[(0.5, 3.0)], 48000)).unwrap();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        let by = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap();
        by("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
        by("media_import", json!({"paths": [wav]}));
        let media = app.project().media.values().next().unwrap().id;
        let sh = Shell::new(app.clone());
        *app.ui.write() = Some(sh.host.clone());
        pn_views::agent::install(&app, &sh.s.agent);
        let mut t = T { sh, hl: Headless::new(1440.0, 900.0, 1.0), paint: pn_ui::render::Renderer::new().unwrap(), media, dir, _home: home };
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
            // (what operating the window needs is agreed to; nothing else is)
            for q in self.sh.s.agent.waiting().iter().filter(|q| q.class == Class::Interface) {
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
    fn begin(&self, actor: &'static str, tool: &'static str, a: Value) -> Call {
        let (app, (tx, rx), stop) = (self.sh.s.app.clone(), std::sync::mpsc::channel(), Arc::new(AtomicBool::new(false)));
        let end = stop.clone();
        let h = sys::spawn("agent", sys::Qos::UserInitiated, move || _ = tx.send(app.call(&Ctx { actor, cancelled: &|| end.load(SeqCst), ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))));
        Call { h, rx, stop }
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
    /// It has come and can be answered.
    #[track_caller]
    fn asked(&mut self) -> (String, String) {
        self.until("the question", |t| t.question().is_some());
        self.frames(45);
        self.question().unwrap()
    }
    #[track_caller]
    fn press(&mut self, label: &str) {
        let n = self.hl.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button && n.path.contains("permit"));
        let p = n.unwrap_or_else(|| panic!("no button {label}\n{}", self.hl.dump())).path.clone();
        let T { sh, hl, .. } = self;
        hl.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.frames(2)
    }
    fn key(&mut self, k: &str) {
        let T { sh, hl, .. } = self;
        hl.run(&format!("key {k}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.frames(2)
    }
    fn opened(&mut self) -> Vec<String> {
        self.hl.platform().log.iter().filter_map(|l| l.strip_prefix("open_url ").map(str::to_string)).collect()
    }
    fn heard(&self) -> bool {
        self.sh.s.app.project().media[&self.media].heard().next().is_some()
    }
}
impl Drop for T {
    fn drop(&mut self) {
        *self.sh.s.app.ui.write() = None;
        let _ = std::fs::remove_file(self.dir.join("Interview.wav"));
        let _ = std::fs::remove_dir(&self.dir);
    }
}
const WHO: &str = "agent:Claude";
fn code(e: &str) -> String {
    pn_commands::errors::told("transcribe", e)["code"].as_str().unwrap().to_string()
}
/// (1, 3) An agent needs it: the window asks at once, with who wants what for; macOS asks when the person has said Allow, and not before; the call waits for both and then does it.
#[test]
fn an_agent_needs_it_and_the_person_is_asked() {
    let _g = ONE.lock();
    for (lang, title, parts, allow) in [
        (Lang::En, "Allow speech recognition?", ["Claude wants to turn “Interview.wav” into text", "only on this Mac", "macOS asks once more"], "Allow"),
        (Lang::Zh, "允许语音识别？", ["Claude 想把“Interview.wav”转成文字，需要语音识别权限", "声音只在这台 Mac 上处理", "macOS 会再确认一次"], "允许"),
    ] {
        let mac = Mac::new(Access::NotAsked, &["en"]);
        let mut t = T::new(lang);
        let c = t.transcribe(WHO, "en");
        let (head, body) = t.asked();
        assert_eq!(head, title);
        assert!(parts.iter().all(|p| body.contains(p)), "{body}");
        assert!(mac.asked() == 0 && !c.h.is_finished(), "asked before the person said so");
        t.press(allow);
        assert!(mac.asked() == 1 && t.question().is_none() && !c.h.is_finished(), "{}", mac.asked());
        // (a second call meanwhile: macOS is asking already)
        let more = t.transcribe("agent:other", "en");
        t.frames(30);
        assert!(mac.asked() == 1 && t.question().is_none() && !more.h.is_finished());
        mac.says(Access::Allowed);
        assert_eq!(t.end(c).unwrap()["transcripts"][0]["words"], 1);
        t.end(more).unwrap();
        assert!(t.heard() && mac.listened.load(SeqCst) > 0);
        // given once, nothing is asked any more
        let c = t.transcribe("agent:other", "en");
        t.end(c).unwrap();
        assert!(mac.asked() == 1 && t.question().is_none());
    }
}
/// (1) The answer that is lit, and Return and Escape, are Not now; it is remembered until Pounce quits, for every agent, and each is told that the person was asked. The person's
/// own press asks again.
#[test]
fn not_now_is_remembered() {
    let _g = ONE.lock();
    for key in ["enter", "escape"] {
        let mac = Mac::new(Access::NotAsked, &["en"]);
        let mut t = T::new(Lang::En);
        let (a, b) = (t.transcribe(WHO, "en"), t.transcribe("agent:other", "en"));
        t.asked();
        assert_eq!(t.sh.s.agent.waiting().len(), 1, "one question for both");
        t.key(key);
        for c in [a, b] {
            let e = t.end(c).unwrap_err();
            assert!(e.contains("the person at this Mac was asked for speech recognition and said not now") && code(&e) == "not_allowed", "{e}");
        }
        for who in [WHO, "agent:third"] {
            let c = t.transcribe(who, "auto");
            let e = t.end(c).unwrap_err();
            assert!(e.contains("was asked") && t.question().is_none(), "{e}");
        }
        let said = t.sh.s.notices.len();
        for _ in 0..2 {
            t.sh.s.click(Obj::Media(t.media), None);
            t.frames(3);
            t.hl.ui.run("transcript.create");
            let (_, body) = t.asked();
            assert!(body.starts_with("Turning “Interview.wav” into text needs"), "{body}");
            t.press("Not now");
            t.frames(20);
        }
        assert!(t.sh.s.notices.len() == said && mac.asked() == 0 && !t.heard(), "their own no is not told to them");
    }
}
/// A question that has just come is not answered by a key that was meant for something else.
#[test]
fn a_key_that_was_on_its_way_answers_nothing() {
    let _g = ONE.lock();
    Mac::new(Access::NotAsked, &["en"]);
    let mut t = T::new(Lang::En);
    let c = t.transcribe(WHO, "en");
    t.until("the question", |t| t.question().is_some());
    t.key("enter");
    assert!(t.question().is_some() && !c.h.is_finished());
    t.asked();
    t.key("enter");
    assert!(t.end(c).is_err());
}
/// (1) macOS has refused it before: the question says so and opens the place where it is changed; macOS is not asked.
#[test]
fn refused_before() {
    let _g = ONE.lock();
    for (access, word) in [(Access::Refused, "It was refused before"), (Access::Restricted, "Screen Time, forbids it")] {
        let mac = Mac::new(access, &["en"]);
        let mut t = T::new(Lang::En);
        let c = t.transcribe(WHO, "en");
        let (head, body) = t.asked();
        assert!(head == "Speech recognition is off for Pounce" && body.contains(word) && body.contains("Claude wants"), "{head} {body}");
        assert!(t.opened().is_empty());
        // (it waits for them to come back from there: tests/b_hearing.rs)
        t.sh.s.agent.permits.hurry(Duration::from_millis(1500));
        t.press("Open System Settings");
        let e = t.end(c).unwrap_err();
        assert!(e.contains("was asked") && e.contains("has opened System Settings") && code(&e) == "not_allowed", "{e}");
        assert_eq!(t.opened(), ["x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_SpeechRecognition"]);
        // asked once
        let c = t.transcribe(WHO, "en");
        assert!(t.end(c).is_err() && t.question().is_none() && mac.asked() == 0);
    }
    // refused in macOS's own question: the person is not asked again a moment later
    let mac = Mac::new(Access::NotAsked, &["en"]);
    let mut t = T::new(Lang::En);
    let c = t.transcribe(WHO, "en");
    t.asked();
    t.press("Allow");
    mac.says(Access::Refused);
    let e = t.end(c).unwrap_err();
    assert!(e.contains("was asked just now") && t.question().is_none(), "{e}");
    let c = t.transcribe(WHO, "en");
    let e = t.end(c).unwrap_err();
    assert!(e.contains("macOS does not allow it") && t.question().is_none() && mac.asked() == 1, "{e}");
}
/// (2) The language is not on this Mac: which, how it is got, and which are there instead; after the permission, where that is missing too.
#[test]
fn a_language_that_is_not_there() {
    let _g = ONE.lock();
    for (lang, head, parts, open) in [
        (Lang::En, "Chinese (Simplified) is not on this Mac", ["Claude wants to turn “Interview.wav” into text in Chinese (Simplified)", "System Settings › Keyboard › Dictation", "Installed, and could be used instead: English."], "Open System Settings"),
        (Lang::Zh, "本机没有安装简体中文", ["Claude 想把“Interview.wav”按简体中文转成文字", "系统设置 › 键盘 › 听写", "可以改用的语言：英语。"], "打开系统设置"),
    ] {
        let mac = Mac::new(Access::NotAsked, &["en"]);
        let mut t = T::new(lang);
        let c = t.transcribe(WHO, "zh-Hans");
        t.asked();
        t.press(if lang == Lang::En { "Allow" } else { "允许" });
        mac.says(Access::Allowed);
        let (h, body) = t.asked();
        assert!(h == head && parts.iter().all(|p| body.contains(p)), "{h}: {body}");
        t.sh.s.agent.permits.hurry(Duration::from_millis(1500));
        t.press(open);
        let e = t.end(c).unwrap_err();
        assert!(e.contains("zh-Hans") && e.contains("language=en would do now") && e.contains("was asked"), "{e}");
        assert_eq!(t.opened(), ["x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Dictation"]);
        // asked once; another language is another question, and the one that is there needs none
        let c = t.transcribe(WHO, "zh-Hans");
        assert!(t.end(c).is_err() && t.question().is_none());
        let c = t.transcribe(WHO, "ja");
        t.asked();
        t.key("escape");
        assert!(t.end(c).unwrap_err().contains("said not now"));
        let c = t.transcribe(WHO, "en");
        t.end(c).unwrap();
        assert_eq!(mac.asked(), 1);
    }
}
/// (3) Nobody answers for the person: an agent cannot press the question, close it, or have macOS ask by another way.
#[test]
fn an_agent_does_not_answer() {
    let _g = ONE.lock();
    let mac = Mac::new(Access::NotAsked, &["en"]);
    let mut t = T::new(Lang::En);
    let c = t.transcribe(WHO, "en");
    t.asked();
    let path = t.hl.tree().nodes.iter().find(|n| n.label == "Allow" && n.role == Role::Button).unwrap().path.clone();
    for a in [
        json!({"op": "act", "gesture": "click", "path": path}),
        json!({"op": "script", "value": format!("click {path}")}),
        json!({"op": "script", "value": "key enter"}),
        json!({"op": "script", "value": "key escape"}),
    ] {
        let x = t.begin(WHO, "ui_control", a.clone());
        let e = t.end(x).expect_err("an answer like a success");
        assert!(e.contains("a question is open"), "{a}: {e}");
        assert!(t.question().is_some() && mac.asked() == 0 && !c.h.is_finished(), "{a}");
    }
    let x = t.begin(WHO, "transcript", json!({"op": "allow"}));
    assert!(t.end(x).unwrap_err().contains("only a person at this Mac"));
    c.stop.store(true, SeqCst);
    assert!(t.end(c).unwrap_err().contains("cancelled"));
    t.frames(3);
    assert!(t.question().is_none(), "nobody wants it any more");
    // nor by the command of the window
    for (tool, a) in [("command_run", json!({"id": "transcript.allow"})), ("ui_control", json!({"op": "command", "id": "transcript.allow"}))] {
        let x = t.begin(WHO, tool, a);
        let r = t.end(x);
        assert!(r.is_err() && mac.asked() == 0, "{tool}: {r:?}");
    }
}
/// (3) Where a call cannot wait it says that the person is being asked, as a code of its own, and can be called again.
#[test]
fn being_asked_is_an_answer() {
    let _g = ONE.lock();
    let mac = Mac::new(Access::NotAsked, &["en"]);
    let mut t = T::new(Lang::En);
    let c = t.begin(WHO, "batch", json!({"ops": [{"tool": "transcribe", "args": {"op": "create", "ids": [format!("media:{}", t.media)], "language": "en"}}]}));
    let e = t.end(c).unwrap_err();
    assert!(e.contains("is being asked for speech recognition") && code(&e) == "being_asked", "{e}");
    t.asked();
    t.press("Allow");
    mac.says(Access::Allowed);
    let c = t.transcribe(WHO, "en");
    t.end(c).unwrap();
    assert_eq!(mac.asked(), 1);
}
/// The person's own press on Transcribe asks, waits and goes on; who lets agents ask for nothing is asked by themselves alone.
#[test]
fn the_person_begins_it() {
    let _g = ONE.lock();
    let mac = Mac::new(Access::NotAsked, &["en"]);
    let mut t = T::new(Lang::En);
    t.sh.s.prefs.agent_rights = 2;
    t.frames(2);
    let c = t.transcribe(WHO, "en");
    let e = t.end(c).unwrap_err();
    assert!(e.contains("does not allow agents") && t.question().is_none(), "{e}");
    t.sh.s.click(Obj::Media(t.media), None);
    t.frames(3);
    t.hl.ui.run("transcript.create");
    let (_, body) = t.asked();
    assert!(body.starts_with("Turning “Interview.wav” into text needs speech recognition."), "{body}");
    t.press("Allow");
    assert_eq!(mac.asked(), 1);
    mac.says(Access::Allowed);
    t.until("the transcript", T::heard);
}
/// Nothing is asked for when nothing needs it: not at the start, not by looking at the panel, not by an agent that asks what there is.
#[test]
fn nothing_asks_before_something_needs_it() {
    let _g = ONE.lock();
    let mac = Mac::new(Access::NotAsked, &["en"]);
    let mut t = T::new(Lang::En);
    t.sh.s.page = pn_views::session::Page::Edit;
    t.frames(5);
    t.hl.ui.post(pn_views::browser::ShowTab("transcript"));
    t.until("the panel says what is missing", |t| t.hl.tree().nodes.iter().any(|n| n.label == "Speech recognition has not been allowed yet"));
    t.frames(30);
    let c = t.begin(WHO, "transcript", json!({"op": "languages"}));
    let o = t.end(c).unwrap();
    assert_eq!(o["permission"], "not_asked");
    assert!(o["languages"][0]["say"].as_str().unwrap().contains("transcribe(op=create) asks the person"), "{o}");
    t.frames(30);
    assert!(mac.asked() == 0 && t.question().is_none() && t.sh.s.agent.waiting().is_empty());
}
/// In the panel Agent it stands among what else is asked, and not twice.
#[test]
fn the_panel_of_agents_has_it() {
    let _g = ONE.lock();
    let mac = Mac::new(Access::NotAsked, &["en"]);
    let mut t = T::new(Lang::En);
    t.hl.ui.run("agent.panel");
    t.frames(5);
    let c = t.transcribe(WHO, "en");
    t.until("the card", |t| t.hl.tree().nodes.iter().any(|n| n.label == "Allow speech recognition?" && n.role == Role::Text));
    assert!(t.question().is_none());
    assert!(t.hl.tree().nodes.iter().any(|n| n.role == Role::Text && n.label.contains("Claude wants to turn “Interview.wav” into text")), "{}", t.hl.dump());
    t.press("Allow");
    mac.says(Access::Allowed);
    t.end(c).unwrap();
}
/// Pictures for people: POUNCE_ASK_PICTURES names the folder.
#[test]
fn pictures() {
    let _g = ONE.lock();
    let Some(dir) = std::env::var_os("POUNCE_ASK_PICTURES").map(std::path::PathBuf::from) else { return };
    for (lang, name, access, language) in [(Lang::Zh, "zh-permission.png", Access::NotAsked, "en"), (Lang::En, "en-permission.png", Access::NotAsked, "en"), (Lang::Zh, "zh-language.png", Access::Allowed, "zh-Hans"), (Lang::De, "de-language.png", Access::Allowed, "zh-Hans")] {
        Mac::new(access, &["en", "ja"]);
        let mut t = T::new(lang);
        let c = t.transcribe(WHO, language);
        t.asked();
        t.hl.save_png(dir.join(name)).unwrap();
        t.key("escape");
        let _ = t.end(c);
    }
}
