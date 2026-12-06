#![allow(unused_imports, dead_code)]
//! b-mend55: the recovery code of a locked project typed in the window (judge 43a's fault 9): a wrong one says why and another can be typed, and an
//! agent's hand types none. Headless window; nothing listens beyond 127.0.0.1, no device is opened, keys of locked projects stay in this process
//! (`keep_keys_here`).
use pn_base::sys;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_ui::core::Platform;
use pn_ui::prelude::*;
use pn_ui::core::Role;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]})).unwrap();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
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
    /// A call from elsewhere while the window goes on.
    fn call(&mut self, actor: &'static str, tool: &'static str, a: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = sys::spawn("test.asks", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map_err(|e| format!("{e:#}")));
        });
        let end = std::time::Instant::now() + Duration::from_secs(60);
        while !call.is_finished() {
            assert!(std::time::Instant::now() < end, "{tool} did not answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.step();
        call.join().unwrap();
        answer.recv().unwrap()
    }
    fn tree_of_agent(&mut self) -> String {
        self.call("agent:claude", "ui_snapshot", json!({"kind": "tree"})).expect("an agent may read the window").json.to_string()
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.live.stop(None);
    }
}

/// A project locked in the window, on "another Mac" (its key forgotten): the window asks for the recovery code. An agent that operates the window types
/// the code into the field: nothing is opened, and the field is as it was. The person types a code that is none, and one of another project: each says
/// why in the window's words, and the field is there again. The person types the right one: it is opened.
#[test]
fn a_wrong_recovery_code_says_why_and_only_the_person_types_one() {
    pn_model::sealed::keep_keys_here();
    let mut r = Rig::new();
    r.sh.s.prefs.agent = true;
    // (the person lets agents act in the window without asking: that is no word about the code)
    r.sh.s.prefs.agent_rights = 1;
    let dir = std::env::temp_dir().join(format!("b55-seal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // a real recovery code, of another key
    let (_, other) = pn_model::sealed::new_key("other").unwrap();
    r.call("person", "project", json!({"op": "save_as", "path": dir.join("film.pounce")})).unwrap();
    r.h.ui.run("project.seal");
    r.settle();
    let id = r.sh.s.app.project().sealed.clone().expect("locked in the window");
    let code = pn_model::sealed::recovery(&id).unwrap();
    assert_ne!(code, other);
    let Rig { sh, h, .. } = &mut r;
    h.run("key enter", &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.settle();
    let there = dir.join("on another mac.pounce");
    std::fs::copy(dir.join("film.pounce"), &there).unwrap();
    pn_model::sealed::forget_keys();
    r.h.platform().open_answers.push_back(vec![there.clone()]);
    r.h.ui.run("project.open");
    r.settle();
    let opened = |r: &Rig| r.sh.s.app.project().path == there.to_string_lossy();
    let field = |r: &Rig| r.h.tree().nodes.iter().find(|n| matches!(n.role, Role::Field) && n.path.contains("recovery-code") && !n.visible.is_empty()).map(|n| n.path.clone());
    let f = field(&r).unwrap_or_else(|| panic!("no field for the code: {}", r.h.dump()));
    // an agent's hand
    let done = r.call("agent:claude", "ui_control", json!({"op": "act", "path": f, "gesture": "set", "value": code})).map(|o| o.json.to_string());
    r.settle();
    eprintln!("the agent's hand: {done:?}");
    assert!(!opened(&r), "an agent's hand typed the recovery code into the window and opened the project ({done:?})");
    let f = field(&r).unwrap_or_else(|| panic!("the field is gone after the agent's hand: {}", r.h.dump()));
    let value = r.h.tree().nodes.iter().find(|n| n.path == f).map(|n| n.value.clone()).unwrap_or_default();
    assert!(value.is_empty(), "what the agent's hand typed stays in the field: {value:?}");
    // the person's wrong codes: they click into the field, which ends what the agent's hand left (`Ui::hand_ends`; a key within 400 ms of an agent's
    // gesture counts as the agent's: `Host::driven`)
    std::thread::sleep(Duration::from_millis(500));
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("click {f}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.settle();
    for (wrong, says) in [("not-a-code", "This is no recovery code"), (other.as_str(), "This recovery code is not that of")] {
        let Rig { sh, h, .. } = &mut r;
        h.run(&format!("set {f} {wrong}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        r.settle();
        let dump = r.h.dump();
        // (what is over the window: popups, questions, notices)
        let over: Vec<&str> = dump.lines().filter(|l| ["popup", "toast", "dialog", "alert", "notice"].iter().any(|w| l.contains(w))).collect();
        assert!(!opened(&r), "opened with a wrong code");
        assert!(dump.contains(says), "a wrong code does not say why ({says}):\n{}", over.join("\n"));
        assert!(field(&r).is_some(), "after a wrong code there is no field to type another one:\n{}", over.join("\n"));
    }
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("set {f} {code}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.settle();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(opened(&r), "the right code after wrong ones: {}", r.h.dump().chars().take(3000).collect::<String>());
}
