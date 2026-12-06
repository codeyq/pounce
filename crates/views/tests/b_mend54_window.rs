#![allow(dead_code)]
//! b-mend54: Settings › Connections lists the jobs of the shared folder that this Mac renders for, with their state; one that a file of more than one
//! name stopped has Allow beside it, which the person's hand alone presses. A paste of what 0.4 copied says so in the window. Headless window; no other
//! Mac renders (the failures are written as another Mac writes them), nothing is encoded.
use pn_base::sys;
use pn_commands::{App, Ctx, Out};
use pn_engine::{Engine, farm};
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new(lang: Lang) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [64, 36]})).unwrap();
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
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while !f(self) {
            assert!(std::time::Instant::now() < end, "{what}: {}", self.h.dump());
            self.settle();
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn find(&self, end: &str) -> Option<Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).cloned()
    }
    /// Scrolls the inspector until the element is seen whole: its path.
    fn reveal(&mut self, end: &str) -> String {
        for _ in 0..200 {
            let n = self.find(end).unwrap_or_else(|| panic!("no {end}: {}", self.h.dump()));
            if n.visible.h > n.rect.h - 1.0 {
                break;
            }
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self.h.tree().nodes.iter().find(|x| x.path.ends_with("inspector/body/scroll")).map(|x| x.path.clone()).unwrap_or_else(|| "edit/inspector/body/scroll".into());
            let Rig { sh, h, .. } = self;
            h.run(&format!("scroll {scroll} 0 {dy}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        }
        self.settle();
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end) && !n.visible.is_empty()).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{end} is not shown: {}", self.h.dump()))
    }
    fn press(&mut self, end: &str) {
        let path = self.reveal(end);
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {path}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle()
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
    fn toasts(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}

/// A job of the shared folder that a file of two names stopped on another Mac is listed with its state and Allow; an agent that operates the window
/// presses it in vain; the person's press allows it for this Mac and tries it again.
#[test]
fn a_job_that_a_second_name_stopped_is_allowed_in_the_window_by_the_person() {
    let mut r = Rig::new(Lang::En);
    let dir = std::env::temp_dir().join(format!("b54-farm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let person = |r: &Rig, tool: &str, a: Value| r.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    person(&r, "place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 1}, "mode": "append"}));
    let j = person(&r, "render", json!({"op": "add", "path": dir.join("film.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let id = person(&r, "deliver", json!({"op": "dispatch", "job": j, "folder": dir}))["id"].as_str().unwrap().to_string();
    // what another Mac writes when a file of the job has a second name, three times
    let d = dir.join("Pounce renders/jobs").join(&id);
    for n in 0..farm::TRIES {
        let o = json!({"node": "Studio", "error": format!("{}/foot/still.png {}[{id}])", dir.display(), farm::MANY)});
        std::fs::write(d.join(format!("failed-{n}.json")), o.to_string()).unwrap();
    }
    // (and an agent may operate the window)
    let mut p = r.sh.s.prefs.clone();
    (p.render_nodes, p.render_folder, p.agent_rights) = (true, dir.to_string_lossy().into(), 1);
    r.sh.s.set_prefs(p);
    r.sh.s.agent.set_rights(1);
    r.h.ui.persist.set_bool("section/app/farm", true);
    r.h.ui.run("connections.show");
    let allow = format!("{id}/allow");
    r.until("the job is listed as failed, with Allow", |r| r.find(&allow).is_some() && r.h.tree().nodes.iter().any(|n| n.value.contains("Failed")));
    assert!(r.h.tree().nodes.iter().any(|n| n.label.contains("more than one name")), "why it is not read: {}", r.h.dump());
    // an agent's hand in the window allows nothing
    let path = r.reveal(&allow);
    let o = r.call("agent:t", "ui_control", json!({"op": "script", "value": format!("click {path}\nwait 0.3")})).map(|x| x.json);
    for _ in 0..20 {
        r.settle()
    }
    assert!(o.is_ok(), "{o:?}");
    assert!(matches!(farm::jobs(&dir)[0].state, farm::State::Failed(_)), "an agent pressed Allow: {o:?}");
    // the person's does, and the job is tried again (after the agent's hand, which lasts 400 ms after its last gesture)
    std::thread::sleep(Duration::from_millis(600));
    r.settle();
    r.press(&allow);
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while !matches!(farm::jobs(&dir)[0].state, farm::State::Waiting) {
        assert!(std::time::Instant::now() < end, "not tried again; said: {:?}", r.toasts());
        r.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
/// The shared folder is off: the section says how to see its jobs, in both languages.
#[test]
fn without_a_shared_folder_the_section_says_how_to_see_its_jobs() {
    for (lang, said) in [(Lang::En, "choose its shared folder"), (Lang::Zh, "选择共享文件夹")] {
        let mut r = Rig::new(lang);
        r.h.ui.persist.set_bool("section/app/farm", true);
        r.h.ui.run("connections.show");
        r.until("the section says it", |r| r.h.tree().nodes.iter().any(|n| n.label.contains(said)));
    }
}
/// Clips that 0.4 copied are pasted with a notice in the window's words; those that 0.5 copied without one.
#[test]
fn a_paste_of_what_04_copied_says_so_in_the_window() {
    for (lang, said) in [(Lang::En, "Copied in Pounce 0.4"), (Lang::Zh, "复制自 Pounce 0.4")] {
        let mut r = Rig::new(lang);
        let app = r.sh.s.app.clone();
        app.call(&Ctx { actor: "person", ..Ctx::none() }, "place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 1}, "mode": "append"})).unwrap();
        let c = app.project().active().unwrap().video[0].clips[0].id;
        app.call(&Ctx { actor: "person", ..Ctx::none() }, "edit", json!({"op": "copy", "clips": [format!("clip:{c}")]})).unwrap();
        r.settle();
        let paste = |r: &mut Rig| {
            let Rig { sh, h, .. } = r;
            sh.s.run(&mut h.ui, "edit", json!({"op": "paste", "at": "5"})).expect("pasted");
        };
        paste(&mut r);
        assert!(!r.toasts().iter().any(|t| t.contains(said)), "{:?}", r.toasts());
        let mut v = app.clipboard();
        v.as_object_mut().unwrap().remove("minor");
        app.set_clipboard(v);
        paste(&mut r);
        assert!(r.toasts().iter().any(|t| t.contains(said)), "{:?}", r.toasts());
    }
}
/// Lines of a job's log that the engine writes, and warnings of a render, are said in the window's language.
#[test]
fn lines_of_a_jobs_log_are_in_the_windows_language() {
    use pn_engine::job_log::{Line, What};
    pn_views::strings::register();
    let line = |what: What, text: &str| Line { at: 0, what, text: text.into() };
    for (lang, done, after, waits) in [
        (Lang::Zh, "帧，用时", "完成 3/10 帧后", "正在等待"),
        (Lang::En, "frames in", "After 3 of 10 frames", "waits for a decoder"),
    ] {
        pn_ui::i18n::set_thread_lang(Some(lang));
        assert!(pn_views::queue::log_said(&line(What::Done, "/Movies/a.mp4 · 250 frames in 4.2 s (59.5 fps) · 12 MB")).contains(done));
        assert_eq!(pn_views::queue::log_said(&line(What::Cancelled, "after 3 of 10 frames")), after);
        assert!(pn_views::queue::log_said(&line(What::Waits, "frame 12: waits for a decoder for a.mov")).contains(waits));
    }
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let w = pn_views::queue::warning_said("not taken over: proxies are used");
    assert!(w.contains("使用了代理"), "{w}");
}
