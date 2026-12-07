//! The assistant needs speech recognition: it is asked for in its column, like everything else that it asks for (the rig of chat.rs). The Mac is a stand-in.
use super::*;
use std::sync::Mutex;
use pn_speech::{Access, Heard, Language, Recogniser, State};

struct Mac(Mutex<Access>);
impl Recogniser for Mac {
    fn name(&self) -> String {
        format!("script-column-{}", std::process::id())
    }
    fn state(&self, l: &Language) -> State {
        match *self.0.lock().unwrap() {
            Access::Allowed if l.id == "en" => State::Ready,
            Access::Allowed => State::NotInstalled,
            _ => State::NotAsked,
        }
    }
    fn languages(&self) -> Vec<Language> {
        Language::find("en").into_iter().collect()
    }
    fn recognise(&self, r: &pn_speech::Request, _: &pn_speech::Ctl) -> Result<Vec<Heard>> {
        Ok(vec![Heard { start: r.start + 0.1, end: r.start + 0.4, text: "word".into(), confidence: 0.9 }])
    }
    fn access(&self) -> Access {
        *self.0.lock().unwrap()
    }
    /// (the person says yes to macOS at once)
    fn ask(&self, done: Box<dyn Fn(Access) + Send>) -> Result<()> {
        *self.0.lock().unwrap() = Access::Allowed;
        done(Access::Allowed);
        Ok(())
    }
}
#[test]
fn the_assistant_asks_in_its_column() {
    let mac = Arc::new(Mac(Mutex::new(Access::NotAsked)));
    pn_speech::use_recogniser(mac.clone());
    let mut r = Rig::agreed(json!({}));
    let f = r.files.join("Interview.wav");
    pn_audio::offline::write_wav(&f, 48_000, 1, 16, &pn_speech::script::voice(3.0, &[(0.5, 2.5)], 48_000)).unwrap();
    r.person("media_import", json!({"paths": [f]}));
    let id = r.app.project().media.values().next().unwrap().id;
    r.script(json!({"turns": [[{"call": "command_run", "args": {"id": "transcribe", "args": {"op": "create", "ids": [format!("media:{id}")], "language": "en"}}}, {"say": "Done."}]]}));
    r.say("What is said in it?");
    r.until("it asks", |r| r.sees("Allow speech recognition?"));
    assert!(r.sees("Assistant wants to turn “Interview.wav” into text"), "{:?}", r.words());
    // in the column and nowhere else
    assert!(!r.h.tree().nodes.iter().any(|n| n.role == Role::Dialog && n.path.contains("permit")), "{}", r.h.dump());
    // the hand of an agent presses nothing
    let p = r.path("Allow").unwrap();
    let e = r.call_now("agent:robot", "ui_control", json!({"op": "act", "gesture": "click", "path": p}));
    assert!(e.as_ref().is_err_and(|e| e.contains("a question is open")) && *mac.0.lock().unwrap() == Access::NotAsked, "{e:?}");
    r.until("its hand is gone", |r| !r.sh.host.driven());
    r.press("Allow");
    r.until("it is transcribed", |r| r.app.project().media[&id].heard().next().is_some());
    r.idle();
    assert!(!r.sees("Allow speech recognition?"));
    // the column is closed: in the middle of the window
    r.h.ui.run("panel.assistant");
    r.settle();
    let app = r.app.clone();
    let call = sys::spawn("test.asks", sys::Qos::UserInitiated, move || {
        let _ = app.call(&Ctx { actor: chat::ACTOR, ..Ctx::none() }, "transcribe", json!({"op": "create", "ids": [format!("media:{id}")], "language": "ja"}));
    });
    r.until("the question", |r| r.h.tree().nodes.iter().any(|n| n.role == Role::Dialog && n.path.contains("permit")) || call.is_finished());
    assert!(!call.is_finished(), "nobody was asked");
    for _ in 0..45 {
        r.step()
    }
    r.run("key escape");
    r.until("it was refused", |_| call.is_finished());
}
