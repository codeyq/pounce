//! Connecting an assistant with the pointer, in a home of the test (mcp-setup): what is here is listed, what will be written is seen before it is written, an
//! agent that operates the interface presses these buttons in vain, and a connection that does not work is said.
use pn_commands::App;
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    home: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new(lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let home = _home.path().join("Assistants");
        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        std::fs::write(home.join(".cursor/mcp.json"), "{\"mcpServers\": {\"mine\": {\"command\": \"m\"}}}").unwrap();
        std::fs::create_dir_all(home.join(".codeium/windsurf")).unwrap();
        std::fs::write(home.join(".codeium/windsurf/mcp_config.json"), "// remarks\n{}").unwrap();
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(App::new(Engine::new())), h, home, _home };
        r.sh.s.page = Page::Edit;
        r.step(4);
        r.sh.s.win.pop = Some(pn_views::win::Pop::Agent);
        r.step(4);
        assert!(r.h.dump().contains("agent.connect"), "{}", r.h.dump());
        r.until("the list", |r| r.h.dump().contains("assistants/cursor/state"));
        r
    }
    fn step(&mut self, n: usize) {
        let Rig { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", h.dump())
        }
        self.step(4);
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(40) {
            self.step(1);
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not come:\n{}", self.h.dump());
    }
    fn at(&self, end: &str) -> Option<pn_ui::prelude::Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("assistants/{end}"))).cloned()
    }
    fn press(&mut self, end: &str) {
        let p = self.at(end).unwrap_or_else(|| panic!("no {end}:\n{}", self.h.dump())).path;
        self.run(&format!("click {p}"));
    }
    fn file(&self) -> String {
        std::fs::read_to_string(self.home.join(".cursor/mcp.json")).unwrap()
    }
}
#[test]
fn an_assistant_is_connected_with_the_pointer() {
    let mut r = Rig::new(Lang::En);
    let before = r.file();
    assert_eq!(r.at("cursor/state").unwrap().value, "Not connected");
    // what is not here is not offered; what cannot be read has no button
    assert!(r.at("gemini/state").is_none());
    assert!(r.at("windsurf/state").unwrap().value.contains("not understood") && r.at("windsurf/switch").is_none());
    // what agents may do stands below them, as it is set
    assert!(r.at("permissions").unwrap().value == "Ask" && r.at("permissions").unwrap().label.contains("replacing files"));
    let mut p = r.sh.s.prefs.clone();
    p.agent_rights = 2;
    r.sh.s.set_prefs(p);
    r.step(3);
    assert_eq!(r.at("permissions").unwrap().value, "Refuse");
    // first what will be written, and where; nothing yet
    r.press("cursor/switch");
    assert!(r.at("cursor/where").unwrap().label.contains(".cursor/mcp.json") && r.at("cursor/writes").unwrap().value.contains("\"mcp\""), "{}", r.h.dump());
    assert_eq!(r.file(), before);
    r.press("cursor/cancel");
    assert!(r.at("cursor/agree").is_none() && r.file() == before);
    r.press("cursor/switch");
    // the person does
    r.press("cursor/agree");
    assert!(r.file().contains("pounce") && r.file().contains("\"mine\""), "{}", r.file());
    assert!(r.sh.s.notices.last().is_some_and(|n| n.text.contains("Cursor knows Pounce")), "{:?}", r.sh.s.notices.last().map(|n| n.text.clone()));
    r.until("it connected", |r| r.at("cursor/state").is_some_and(|n| n.value == "Connected"));
    // tried: the program that the entry names is this test, which is no server; that is said
    r.press("cursor/test");
    r.until("what came of it", |r| r.at("cursor/state").is_some_and(|n| n.value != "Trying" && n.value != "Connected"));
    let said = r.at("cursor/state").unwrap().value;
    assert!(!said.starts_with("Answers"), "{said}");
    // taken out again, after a question as well
    r.press("cursor/switch");
    assert!(r.file().contains("pounce") && r.at("cursor/writes").is_none());
    r.press("cursor/agree");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&r.file()).unwrap(), serde_json::from_str::<serde_json::Value>(&before).unwrap());
    r.until("it gone", |r| r.at("cursor/state").is_some_and(|n| n.value == "Not connected"));
    // the permissions lead to their setting
    r.press("rights");
    assert!(r.at("permissions").is_none() && r.sh.s.sub.iter().any(|o| *o == pn_views::objects::Obj::Param("app.agent_rights".into())), "{:?}", r.sh.s.sub);
}
/// An agent that may operate the interface presses the buttons: nothing is written, and it is told; by its command neither.
#[test]
fn an_agents_gesture_connects_nobody() {
    use pn_commands::Ctx;
    use serde_json::json;
    let mut r = Rig::new(Lang::Zh);
    let before = r.file();
    assert_eq!(r.at("cursor/state").unwrap().value, "未连接");
    let app = r.sh.s.app.clone();
    *app.ui.write() = Some(r.sh.host.clone());
    pn_views::prefs::install(&app);
    let mut p = r.sh.s.prefs.clone();
    p.agent_rights = 1;
    r.sh.s.set_prefs(p);
    let desk = r.sh.s.agent.clone();
    desk.set_rights(1);
    pn_views::agent::install(&app, &desk);
    let mut paint = pn_ui::render::Renderer::new().unwrap();
    // the person has asked already, for the second press
    for (button, asked) in [("cursor/switch", false), ("cursor/agree", true)] {
        if asked {
            r.press("cursor/switch");
        }
        let path = r.at(button).unwrap_or_else(|| panic!("no {button}:\n{}", r.h.dump())).path;
        let a = app.clone();
        let agent = std::thread::spawn(move || a.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "ui_control", json!({"op": "script", "value": format!("click {path}\nwait 0.2")})).map(|o| o.json).map_err(|e| format!("{e:#}")));
        let t0 = Instant::now();
        while !agent.is_finished() {
            assert!(t0.elapsed() < Duration::from_secs(60), "no answer");
            let host = r.sh.host.clone();
            for e in host.replay(&mut r.h.ui) {
                r.h.event(e);
            }
            r.step(1);
            host.after(&mut r.h.ui, &mut paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        let said = agent.join().unwrap();
        assert!(said.as_ref().err().is_some_and(|e| e.contains("本机用户") || e.contains("person at this Mac")), "{button}: {said:?}");
        std::thread::sleep(Duration::from_millis(450));
        r.step(4);
        assert_eq!((r.file() == before, r.at("cursor/agree").is_some()), (true, asked), "{button}:\n{}", r.h.dump());
    }
    r.press("cursor/agree");
    assert!(r.file().contains("pounce"), "the person does");
    *app.ui.write() = None;
}
