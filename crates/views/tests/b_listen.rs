//! The microphone and agents, in the window: the person is asked by the agent's name, the answer holds for this agent until Pounce quits, what the agent
//! does by operating the interface is no way round it, and while it records the window says who does, and stops it. The input is a stand-in: no test opens
//! a device.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::agent::{Class, Request};
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

const WHO: &str = "agent:x";
struct T {
    sh: Shell,
    hl: Headless,
    paint: pn_ui::render::Renderer,
    mic: Arc<pn_audio::record::Fake>,
    feed: Option<std::thread::JoinHandle<()>>,
    end: Arc<AtomicBool>,
    _home: Home,
}
fn start() -> Value {
    json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})
}
impl T {
    fn new(lang: Lang) -> T {
        let home = Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        pn_views::strings::register();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        let mic = pn_audio::record::Fake::new(1, 48000.0);
        app.engine.voice.set_fake(Some(mic.clone()));
        let by = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap();
        by("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
        by("track", json!({"op": "add", "kind": "audio"}));
        // (the person's: one of somebody else needs their right as well)
        app.call(&Ctx { actor: "person", ..Ctx::none() }, "macro", json!({"op": "set", "name": "voice", "steps": [{"tool": "audio_record", "args": start()}]})).unwrap();
        let sh = Shell::new(app.clone());
        *app.ui.write() = Some(sh.host.clone());
        pn_views::agent::install(&app, &sh.s.agent);
        let end = Arc::new(AtomicBool::new(false));
        let (m, e) = (mic.clone(), end.clone());
        let feed = std::thread::spawn(move || {
            while !e.load(Acquire) {
                m.push(&[0.1; 480], pn_audio::record::Recorder::now());
                std::thread::sleep(Duration::from_millis(10))
            }
        });
        let mut t = T { sh, hl: Headless::new(1728.0, 1117.0, 1.0), paint: pn_ui::render::Renderer::new().unwrap(), mic, feed: Some(feed), end, _home: home };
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
        }
    }
    fn until(&mut self, what: &str, f: impl Fn(&T) -> bool) {
        let t0 = Instant::now();
        while !f(self) {
            assert!(t0.elapsed().as_secs() < 60, "{what} did not happen\n{}", self.hl.dump());
            self.frames(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn hears(&self) -> bool {
        self.mic.open()
    }
    /// Nothing is recorded, and nothing begins to be.
    fn deaf(&mut self, what: &str) {
        for _ in 0..20 {
            self.frames(1);
            std::thread::sleep(Duration::from_millis(5));
            assert!(!self.hears(), "{what} opened the input");
        }
    }
    /// The agent's hand is not in the window any more.
    fn rest(&mut self) {
        std::thread::sleep(Duration::from_millis(450));
        self.frames(2);
        assert!(!self.sh.s.driven);
    }
    fn stop(&mut self) {
        self.sh.s.app.engine.voice.cancel().unwrap();
        self.rest()
    }
    /// A call of an agent while the window goes on. What is asked is answered by `say` (about the microphone; operating the interface is agreed to), and returned.
    fn call(&mut self, who: &'static str, tool: &'static str, a: Value, say: bool) -> (std::result::Result<Value, String>, Vec<Request>) {
        let app = self.sh.s.app.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let h = sys::spawn("agent", sys::Qos::UserInitiated, move || _ = tx.send(app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))));
        let (t0, mut asked) = (Instant::now(), vec![]);
        while !h.is_finished() {
            assert!(t0.elapsed().as_secs() < 60, "no answer");
            self.frames(1);
            for q in self.sh.s.agent.waiting() {
                self.sh.s.agent.answer(q.id, say || q.class != Class::Record, q.class == Class::Interface);
                asked.push(q)
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        h.join().unwrap();
        (rx.recv().unwrap(), asked.into_iter().filter(|q| q.class != Class::Interface).collect())
    }
    fn press(&mut self, label: &str) {
        let n = self.hl.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button && n.path.contains("microphone") && !n.visible.is_empty());
        let p = n.unwrap_or_else(|| panic!("no button {label}\n{}", self.hl.dump())).path.clone();
        let T { sh, hl, .. } = self;
        hl.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.frames(2)
    }
    fn says(&self, text: &str) -> bool {
        self.hl.tree().nodes.iter().any(|n| n.label == text && !n.visible.is_empty())
    }
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = self.sh.s.app.engine.voice.cancel();
        self.end.store(true, Release);
        let _ = self.feed.take().unwrap().join();
        *self.sh.s.app.ui.write() = None;
    }
}
fn ways() -> Vec<(&'static str, Value)> {
    vec![
        ("audio_record", start()),
        ("audio_record", json!({"op": "Start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})),
        ("command_run", json!({"id": "audio_record", "args": start()})),
        ("macro", json!({"op": "run", "name": "voice"})),
        // the button of the window, by its command
        ("command_run", json!({"id": "audio.record"})),
        ("ui_control", json!({"op": "command", "id": "audio.record"})),
        ("command_run", json!({"id": "ui_control", "args": {"op": "command", "id": "audio.record"}})),
    ]
}
/// Every way in: asked by the agent's name, whatever the rights say; a no opens nothing and is the answer to every later call; another agent is asked anew.
#[test]
fn the_person_is_asked_once_for_each_agent() {
    for rights in [0, 1] {
        let mut t = T::new(Lang::En);
        t.sh.s.prefs.agent_rights = rights;
        t.frames(2);
        t.sh.s.app.call(&Ctx::none(), "audio_record", json!({"op": "arm", "track": "A1"})).unwrap();
        t.frames(5);
        for (i, (tool, a)) in ways().into_iter().enumerate() {
            let (r, asked) = t.call(WHO, tool, a.clone(), false);
            let e = r.expect_err("done unasked");
            t.deaf(&format!("{tool} {a}"));
            if i == 0 {
                let [q] = &asked[..] else { panic!("{asked:?}") };
                assert!(q.class == Class::Record && q.client == "x" && !q.once && q.what.contains("Pounce records the microphone"), "{q:?}");
                assert!(e.contains("refused by the person"), "{e}");
            } else {
                assert!(asked.is_empty() && e.contains("refused the microphone to x until Pounce quits"), "{tool} {a}: {e} {asked:?}");
            }
        }
        // macOS is not asked for the microphone either
        assert!(t.call(WHO, "audio_record", json!({"op": "allow"}), true).0.is_err());
        for (i, (tool, a)) in ways().into_iter().enumerate() {
            let (r, asked) = t.call("agent:y", tool, a.clone(), true);
            r.unwrap_or_else(|e| panic!("{tool} {a}: {e}"));
            t.until("the recording", |t| t.hears());
            assert_eq!((asked.len(), t.sh.s.app.engine.voice.agent().as_str()), (usize::from(i == 0), "y"), "{tool} {a}: {asked:?}");
            t.stop();
        }
        assert!(t.call(WHO, "audio_record", start(), true).0.is_err(), "the answer is of one agent");
        t.deaf("another one's answer");
    }
}
/// The hand of an agent in the window: a key, and the button on the strip of the track. It reaches the microphone with the answer, and not without.
#[test]
fn the_hand_in_the_window_has_no_more_rights() {
    let mut t = T::new(Lang::En);
    t.sh.s.app.call(&Ctx::none(), "audio_record", json!({"op": "arm", "track": "A1"})).unwrap();
    t.frames(5);
    let hand = |t: &mut T| t.call(WHO, "ui_control", json!({"op": "script", "value": "key ctrl+cmd+r\nwait 0.2"}), false);
    let (r, asked) = hand(&mut t);
    let e = r.expect_err("an answer like a success");
    assert!(e.contains("by operating the interface") && asked.is_empty(), "{e}");
    t.deaf("a key");
    t.rest();
    // what the window calls for it is refused as well
    t.sh.s.app.activity.set_driver(WHO);
    let e = format!("{:#}", t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "audio_record", start()).err().unwrap());
    assert!(e.contains("by operating the interface"), "{e}");
    // also when its work begins after the hand has gone, and only then
    t.sh.s.app.activity.set_driver("");
    let late = |who: &str| t.sh.s.app.activity.for_driver(who.into(), || t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "audio_record", start()).map(drop));
    assert!(late(WHO).is_err());
    t.sh.s.app.activity.set_driver(WHO);
    late("").unwrap();
    assert_eq!(t.sh.s.app.engine.voice.agent(), "");
    t.sh.s.app.activity.set_driver("");
    t.stop();
    // with the answer
    t.sh.s.agent.hear("x", true);
    hand(&mut t).0.unwrap();
    t.until("the recording", |t| t.hears());
    assert_eq!(t.sh.s.app.engine.voice.agent(), "x");
    // it does not give itself the answer back
    t.stop();
    t.sh.s.agent.hear("x", false);
    t.hl.ui.run("agent.panel");
    t.frames(5);
    let n = t.hl.tree().nodes.iter().find(|n| n.path.contains("microphone") && n.role == Role::Button).unwrap().path.clone();
    let (r, _) = t.call(WHO, "ui_control", json!({"op": "act", "gesture": "click", "path": n}), false);
    assert!(r.is_err_and(|e| e.contains("not an agent's gestures")) && t.sh.s.agent.heard() == [("x".to_string(), false)]);
}
/// The window says who records; Stop ends it and keeps what was heard; the answer can be changed there, and the setting refuses it to all.
#[test]
fn the_window_says_who_records_and_stops_it() {
    for (lang, chip, says, may, not, words) in [
        (Lang::En, "Recording", "x records the microphone", "x may record the microphone until Pounce quits", "x may not record the microphone", ["Stop", "Deny", "Allow for session"]),
        (Lang::Zh, "录音中", "x 正在用麦克风录音", "x 可以用麦克风录音，直到退出 Pounce", "x 不能用麦克风录音", ["停止", "拒绝", "允许本次会话"]),
    ] {
        let mut t = T::new(lang);
        let look = |t: &T| pn_views::agent::chip(&t.sh.s, t.hl.ui.theme);
        assert_ne!(look(&t).text, chip);
        t.call(WHO, "audio_record", start(), true).0.unwrap();
        t.until("the recording", |t| t.hears());
        assert!(look(&t).text == chip && look(&t).tip == says, "{}", look(&t).tip);
        t.hl.ui.run("agent.panel");
        t.frames(5);
        assert!(t.says(says), "{}", t.hl.dump());
        std::thread::sleep(Duration::from_millis(300));
        t.press(words[0]);
        t.until("the end", |t| !t.hears() && !t.sh.s.app.engine.voice.busy());
        assert_eq!(t.sh.s.app.project().active().unwrap().audio[0].clips.len(), 1, "what was recorded is kept");
        t.frames(3);
        assert!(t.says(may) && look(&t).text != chip);
        // another answer
        t.press(words[1]);
        assert!(t.says(not) && t.call(WHO, "audio_record", start(), true).0.is_err());
        t.press(words[2]);
        assert!(t.says(may));
        t.call(WHO, "audio_record", start(), false).0.unwrap();
        t.until("the recording", |t| t.hears());
        // the setting: it ends, nobody is asked, and whoever was allowed is asked about again afterwards
        t.sh.s.prefs.agent_record = 1;
        t.until("the end", |t| !t.hears() && !t.sh.s.app.engine.voice.busy());
        let (r, asked) = t.call(WHO, "audio_record", start(), true);
        assert!(r.unwrap_err().contains("does not allow agents") && asked.is_empty());
        t.sh.s.prefs.agent_record = 0;
        t.frames(2);
        assert_eq!(t.call(WHO, "audio_record", start(), true).1.len(), 1);
        t.until("the recording", |t| t.hears());
        // agents are let out: what they record ends
        t.sh.s.prefs.agent = false;
        t.until("the end", |t| !t.hears() && !t.sh.s.app.engine.voice.busy());
    }
}
/// The person presses Record and is asked nothing.
#[test]
fn a_person_is_asked_nothing() {
    let mut t = T::new(Lang::En);
    t.sh.s.prefs.agent_rights = 2;
    t.sh.s.prefs.agent_record = 1;
    t.sh.s.app.call(&Ctx::none(), "audio_record", json!({"op": "arm", "track": "A1"})).unwrap();
    t.frames(5);
    t.hl.ui.run("audio.record");
    t.until("the recording", |t| t.hears());
    t.frames(10);
    assert!(t.hears() && t.sh.s.agent.waiting().is_empty() && t.sh.s.app.engine.voice.agent().is_empty());
    assert_ne!(pn_views::agent::chip(&t.sh.s, t.hl.ui.theme).text, "Recording");
}
