//! Films that leave by hand (out-upload, out-dcp-kdm, out-remote): the page of a platform, a key for a cinema, a job for other Macs. The hand of an agent opens no page
//! and gives no key. The window is none, and what it would open is a list.
use pn_base::sys;
use pn_base::sys::keys::{Key, Kind as Sort, Wanted, certificate, to_pem};
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use pn_views::Obj;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Rig {
    fn new(name: &str, size: [u32; 2]) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("masters-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::new(Engine::new());
        let mut h = Headless::new(1728.0, 1100.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), dir, _home };
        r.person("timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": size}));
        r.person("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 1}, "mode": "append"}));
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(60));
        r.sh.s.page = Page::Deliver;
        r.settle();
        r
    }
    fn person(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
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
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}\n{}", self.h.dump());
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    /// What an agent does in the window.
    fn agent(&mut self, a: Value) -> Result<Out, String> {
        // (the person lets agents operate the window: what holds back is the button itself)
        self.sh.s.prefs.agent_rights = 1;
        self.settle();
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = sys::spawn("test.asks", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, "ui_control", a).map_err(|e| format!("{e:#}")));
        });
        while !call.is_finished() {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        // (its hand is gone after a while)
        for _ in 0..40 {
            self.step();
            std::thread::sleep(Duration::from_millis(15));
        }
        call.join().unwrap();
        answer.recv().unwrap()
    }
    fn find(&self, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button).map(|n| n.path.clone())
    }
    fn press(&mut self, label: &str) {
        let p = self.find(label).unwrap_or_else(|| panic!("no {label}\n{}", self.h.dump()));
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{p}: {e:#}"));
        self.settle()
    }
    fn log(&mut self, what: &str) -> Vec<String> {
        self.h.platform().log.iter().filter(|l| l.starts_with(what)).cloned().collect()
    }
    /// A job of the queue, selected.
    fn job(&mut self, name: &str, settings: Value, start: bool) -> pn_base::Id {
        let j = self.person("render", json!({"op": "add", "path": self.dir.join(name), "settings": settings, "start": start}));
        let id = j["job"].as_str().and_then(|j| j.trim_start_matches("job:").parse().ok()).unwrap_or_else(|| panic!("{j}"));
        if start {
            self.until("it is rendered", move |r| r.sh.s.job_status(id).is_some_and(|s| s.state == JobState::Done));
        }
        self.settle();
        self.sh.s.click(Obj::Job(id), None);
        self.settle();
        id
    }
    fn go(&mut self, command: &str) {
        self.h.ui.run(command);
        self.settle()
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_page_of_a_platform_is_opened_by_the_person() {
    let mut r = Rig::new("upload", [128, 72]);
    r.person("marker", json!({"op": "add", "at": 0.0, "role": "chapter", "title": "Start"}));
    r.job("film.mp4", json!({"codec": "av1", "audio": "none", "chapters": true, "metadata": [["title", "My film"], ["description", "About it."]]}), true);
    r.go("job.upload");
    assert!(r.h.dump().contains("Pounce sends nothing."), "{}", r.h.dump());
    r.press("Copy title");
    assert_eq!(r.h.platform().text.as_deref(), Some("My film"));
    r.press("Copy text and chapters");
    assert!(r.h.platform().text.as_deref().is_some_and(|t| t.starts_with("About it.")), "{:?}", r.h.platform().text);
    // the hand of an agent opens nothing, at the very place where the person's does
    let open = "Open studio.youtube.com";
    let path = r.find(open).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let o = r.agent(json!({"op": "act", "path": path, "gesture": "click"}));
    assert!(o.as_ref().is_err_and(|e| e.contains("opened by the person's own hand")) && r.log("open_url").is_empty(), "{:?}", o.map(|o| o.json));
    if r.find(open).is_none() {
        r.go("job.upload")
    }
    r.press(open);
    assert_eq!(r.log("open_url"), ["open_url https://studio.youtube.com/"]);
}
#[test]
fn a_key_is_given_by_the_person() {
    let mut r = Rig::new("key", [1998, 1080]);
    r.job("Film.dcp", json!({"package": "dcp", "encrypt": true, "audio": "pcm24", "audio_channels": "timeline", "rate": "24"}), true);
    let (k, top) = (Key::make(Sort::Rsa).unwrap(), Key::make(Sort::Rsa).unwrap());
    let n = |cn: &str| vec![("CN".to_string(), cn.to_string())];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let c = certificate(&k.public(), &Wanted { of: &n("SM.Room 1"), from: &n("maker"), valid: (now - 5 * 86400, now + 86400 * 400), authority: None, purposes: &[] }, &top).unwrap();
    let (cert, to) = (r.dir.join("room1.pem"), r.dir.join("key.xml"));
    std::fs::write(&cert, to_pem(&c, "CERTIFICATE")).unwrap();
    r.h.platform().open_answers.push_back(vec![cert]);
    r.go("job.key");
    r.until("it asks for the days", |r| r.find("Save key…").is_some());
    let path = r.find("Save key…").unwrap();
    r.h.platform().save_answers.push_back(Some(to.clone()));
    let o = r.agent(json!({"op": "act", "path": path, "gesture": "click"}));
    assert!(o.as_ref().is_err_and(|e| e.contains("given by the person's own hand")) && r.log("save_panel").is_empty() && !to.exists(), "{:?}", o.map(|o| o.json));
    r.press("Save key…");
    let all = r.dir.clone();
    r.until("the key is there", |_| to.exists());
    let o = pn_media::kdm::open(&std::fs::read_to_string(all.join("key.xml")).unwrap(), &k, now + 86400).unwrap();
    assert_eq!(o.keys.len(), 2, "pictures and sound");
}
#[test]
fn a_job_is_given_to_other_macs() {
    let mut r = Rig::new("macs", [128, 72]);
    r.job("film.mp4", json!({"codec": "av1", "audio": "none"}), false);
    let shared = r.dir.join("shared");
    std::fs::create_dir(&shared).unwrap();
    r.h.platform().open_answers.push_back(vec![shared.clone()]);
    r.go("job.otherMacs");
    r.until("it waits there", |_| pn_engine::farm::jobs(&shared).len() == 1);
    assert!(!r.dir.join("film.mp4").exists(), "nobody renders it here");
}
