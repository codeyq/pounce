//! b-doors7: what is to be let out, in the window (`doors::with_all`): what a switch says in every language, what was on before it was held back, a hook that the person makes, where a
//! key goes, what is asked before something is replaced. (judged-915bff66d-c; the tests of the judge are in judge49c_window.) No window is opened, nothing leaves this Mac.
#![allow(dead_code)]
use pn_base::sys;
use pn_commands::doors::Door;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-doors7-window-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    /// Something that is called elsewhere, while the window goes on. An agent may operate the interface: the person has said so.
    fn away<R: Send + 'static>(&mut self, f: impl FnOnce() -> R + Send + 'static) -> R {
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.away", sys::Qos::UserInitiated, move || _ = tx.send(f()));
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            for q in self.sh.s.agent.waiting() {
                self.sh.s.agent.answer(q.id, q.class == pn_views::agent::Class::Interface, true)
            }
            if let Ok(o) = rx.try_recv() {
                return o;
            }
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(4))
        }
    }
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        pn_commands::doors::with_all();
        let app = App::new(Engine::new());
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25"})).unwrap();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        r.sh.host.set_limit(Duration::from_secs(60));
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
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
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}\n{}", self.h.dump());
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle()
    }
    /// Scrolls until it is seen whole.
    fn show(&mut self, path: &str) {
        for _ in 0..400 {
            let Some(n) = self.h.tree().nodes.iter().find(|n| n.path == path).cloned() else { panic!("no {path}") };
            if n.visible.h > n.rect.h - 1.0 {
                break;
            }
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self.h.tree().nodes.iter().find(|x| x.path.ends_with("inspector/body/scroll")).map(|x| x.path.clone()).unwrap_or_else(|| "edit/inspector/body/scroll".into());
            self.run(&format!("scroll {scroll} 0 {dy}"));
        }
        self.settle()
    }
    fn section(&mut self, name: &str) {
        self.h.ui.persist.set_bool(&format!("section/app/{name}"), true);
        self.h.ui.run("connections.show");
        self.settle()
    }
    fn call(&self, actor: &'static str, tool: &str, a: Value) -> Result<Out, String> {
        self.sh.s.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map_err(|e| format!("{e:#}"))
    }
}
impl Rig {
    fn find(&self, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.path.contains("inspector")).map(|n| n.path.clone())
    }
    fn press(&mut self, path: &str) {
        self.show(path);
        self.run(&format!("click {path}"))
    }
    fn ends(&self, end: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.path.clone())
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}
/// Every switch under Connections says what it lets in, in the language that is shown, and the sentence is seen under its row.
#[test]
fn every_switch_says_it_in_every_language() {
    pn_commands::doors::with_all();
    let ids: Vec<&str> = pn_commands::doors::ALL.iter().map(|d| d.id()).chain(["osc_hosts"]).collect();
    let en: Vec<&str> = ids.iter().map(|i| { pn_ui::i18n::set_thread_lang(Some(Lang::En)); pn_views::prefs::lets(i) }).collect();
    for l in Lang::ALL {
        pn_ui::i18n::set_thread_lang(Some(l));
        for (i, e) in ids.iter().zip(&en) {
            let t = pn_views::prefs::lets(i);
            assert!(!t.is_empty() && (l == Lang::En || t != *e), "{i} in {l:?}: {t}");
        }
    }
    let mut r = Rig::new();
    let Rig { sh, h, .. } = &mut r;
    pn_views::bars::show_setting(&mut sh.s, &mut h.ui, "osc");
    r.settle();
    for (i, e) in ids.iter().zip(&en) {
        let row = r.ends(&format!("group.connections/{i}")).unwrap_or_else(|| panic!("no row of {i}"));
        let of = |p: &str| r.h.tree().nodes.iter().find(|n| n.path == p).map(|n| n.rect).unwrap();
        let note = r.h.tree().nodes.iter().find(|n| n.role == Role::Text && n.label == *e).unwrap_or_else(|| panic!("{i}: its sentence is not seen")).rect;
        let row = of(&row);
        assert!(note.y >= row.b() - 1.0 && note.y < row.b() + 8.0 && note.r() <= row.r(), "{i}: {note:?} under {row:?}");
    }
}
/// What somebody had on before it was held back: it opens nothing, it stays in the file as it was, and what the person switches on now is on when Pounce starts again.
#[test]
fn what_was_on_before_stays_in_the_file() {
    let _home = pn_base::Home::new();
    pn_commands::doors::with_all();
    let f = pn_views::prefs::Prefs::path();
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, json!({"osc": true, "osc_hosts": "192.168.1.66", "scripts": true, "hooks": true, "mcp_remote": true}).to_string()).unwrap();
    let mut p = pn_views::prefs::Prefs::load();
    assert_eq!((p.doors(), p.osc_hosts.as_str()), (vec![Door::Osc], ""));
    for (k, v) in [("scripts", json!(true)), ("panels", json!(true)), ("osc_hosts", json!("192.168.1.20"))] {
        p.set(k, &v).unwrap();
    }
    std::fs::write(&f, p.bytes()).unwrap();
    let now: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    assert!(now["scripts"] == true && now["hooks"] == true && now["osc_hosts"] == "192.168.1.66", "what was there is there: {now}");
    let p = pn_views::prefs::Prefs::load();
    assert_eq!((p.doors(), p.osc_hosts.as_str()), (vec![Door::Osc, Door::Scripts, Door::Panels], "192.168.1.20"));
    // an address that is never heard is refused where it is typed
    let mut q = p.clone();
    assert!(q.set("osc_hosts", &json!("0.0.0.0")).unwrap_err().contains("nothing is ever heard") && q == p);
}
/// The person makes a hook with their hands; one of a name that is taken is refused where it is typed. What an agent has typed there is gone with the person's hand.
#[test]
fn a_hook_is_made_by_hand() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    r.section("hooks");
    r.until("the form", |r| r.find("Add hook").is_some());
    let add = r.find("Add hook").unwrap();
    r.press(&add);
    assert!(pn_commands::hooks::all().unwrap().is_empty(), "it has no name yet");
    let name = r.ends("/new_hook/name").unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.press(&name);
    r.run("type Tell me\nkey enter");
    let add = r.find("Add hook").unwrap();
    r.press(&add);
    r.until("it is there", |_| pn_commands::hooks::all().unwrap().len() == 1);
    let h = pn_commands::hooks::all().unwrap().remove(0);
    assert!(h.name == "Tell me" && h.kind == "notify" && h.on == ["render.after"] && h.by == "person" && h.held().is_none(), "{h:?}");
    r.until("it is listed", |r| r.find("Remove Tell me").is_some());
    // again
    let name = r.ends("/new_hook/name").unwrap();
    r.press(&name);
    r.run("type Tell me\nkey enter");
    let add = r.find("Add hook").unwrap();
    r.press(&add);
    r.settle();
    assert_eq!(pn_commands::hooks::all().unwrap().len(), 1);
    let n = r.h.tree().nodes.iter().find(|n| n.path == add).cloned().unwrap();
    assert!(n.reason == "There is a hook of this name", "{n:?}");
    // one that runs a program, which the person chooses
    let f = scratch().join("after.sh");
    std::fs::write(&f, "#!/bin/sh\n").unwrap();
    let kind = r.ends("/new_hook/kind").unwrap();
    r.press(&kind);
    let item = r.h.tree().nodes.iter().find(|n| n.label == "Runs a program" && n.path != kind).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {item}"));
    let name = r.ends("/new_hook/name").unwrap();
    r.press(&name);
    r.run("key cmd+a\ntype After\nkey enter");
    let reason = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.label == "Add hook").map(|n| n.reason.clone()).unwrap();
    assert_eq!(reason(&r), "Choose the program that it runs");
    r.h.platform().open_answers.push_back(vec![f.clone()]);
    let choose = r.ends("/new_hook/choose").unwrap();
    r.press(&choose);
    r.until("it is chosen", |r| reason(r).is_empty());
    let add = r.find("Add hook").unwrap();
    r.press(&add);
    r.until("it is there too", |_| pn_commands::hooks::all().unwrap().len() == 2);
    let h = pn_commands::hooks::all().unwrap().pop().unwrap();
    assert!(h.name == "After" && h.kind == "script" && Path::new(&h.path) == f && h.held().is_none(), "{h:?}");
}
/// Jobs that lie on the clipboard are anybody's: the hooks that they name do not come with them.
#[test]
fn what_is_pasted_names_no_hook() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    r.call("person", "place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"})).unwrap();
    r.sh.s.page = Page::Deliver;
    r.settle();
    r.sh.s.app.set_clipboard(json!({"pounce": "jobs", "jobs": [{"name": "J", "preset": "", "values": {"kind": "audio_only", "audio": "pcm24", "hooks": "publish"}}]}));
    r.sh.s.sel.replace(pn_views::objects::Obj::Job(0));
    let Rig { sh, h, .. } = &mut r;
    pn_views::queue::verb(&mut sh.s, &mut h.ui, "object.paste");
    r.settle();
    let p = r.sh.s.app.project();
    assert_eq!(p.queue.len(), 1);
    assert_eq!(p.queue[0].params.text("hooks"), "");
}
#[derive(Default)]
struct Host {
    waiting: Mutex<Vec<Waiting>>,
    kept: Mutex<Vec<Paired>>,
}
impl RemoteHost for Host {
    fn place(&self) -> Option<(String, String, String)> {
        None
    }
    fn devices(&self) -> Vec<Paired> {
        vec![]
    }
    fn kept(&self) -> Vec<Paired> {
        self.kept.lock().unwrap().clone()
    }
    fn waiting(&self) -> Vec<Waiting> {
        self.waiting.lock().unwrap().clone()
    }
    fn approve(&self, _: &str, _: &[String]) -> pn_base::Result<String> {
        pn_base::bail!("no")
    }
    fn refuse(&self, id: &str) -> bool {
        let mut w = self.waiting.lock().unwrap();
        let n = w.len();
        w.retain(|x| x.id != id);
        w.len() < n
    }
    fn forget(&self, id: &str) -> bool {
        let mut k = self.kept.lock().unwrap();
        let n = k.len();
        k.retain(|d| d.id != id);
        k.len() < n
    }
}
/// Where the key goes stands where the code is typed; however many ask, the person is told once and refuses all with one press. With remote agents off, what is paired is seen and taken off.
#[test]
fn who_asks_is_read_and_who_is_paired_is_taken_off() {
    let mut r = Rig::new();
    let host = Arc::new(Host::default());
    r.sh.s.app.set_remote(Some(host.clone()));
    host.kept.lock().unwrap().push(Paired { id: "1".into(), name: "remote Pad".into(), scopes: vec!["read".into()], ..Default::default() });
    // off
    r.section("away");
    r.until("what is paired is seen", |r| r.find("Remove Pad").is_some());
    let p = r.find("Remove Pad").unwrap();
    r.press(&p);
    r.until("it is taken off", |_| host.kept.lock().unwrap().is_empty());
    // on
    r.sh.s.app.doors.set(&[Door::Remote]);
    for (i, to) in [("a", "collector.example"), ("b", "")] {
        host.waiting.lock().unwrap().push(Waiting { id: i.into(), name: format!("Claude {i}"), from: "127.0.0.1".into(), scopes: vec!["read".into()], seconds_left: 250, to: to.into() });
        r.sh.s.app.doors.told();
        r.until("it is listed", |r| r.h.tree().nodes.iter().any(|n| n.role == Role::Row && n.label.contains(&format!("Claude {i}"))));
    }
    let rows: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Row && n.label.contains("Claude")).map(|n| n.label.clone()).collect();
    assert!(rows[0].contains("collector.example") && rows[0].contains("The key is sent there") && rows[1] == "Claude b (127.0.0.1) waits: type its code", "{rows:?}");
    assert_eq!(r.said().iter().filter(|t| t.contains("waits")).count(), 1, "{:?}", r.said());
    let p = r.find("Refuse all").unwrap();
    r.press(&p);
    r.until("all are refused", |_| host.waiting.lock().unwrap().is_empty());
}
/// An example is put into the console with a press; what is kept under a name that is taken is replaced when the person says so, and not before.
#[test]
fn a_script_is_replaced_when_the_person_says_so() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Scripts]);
    r.call("person", "script", json!({"op": "save", "name": "Mine", "lang": "javascript", "code": "1"})).unwrap();
    r.section("scripts");
    let (name, lang, code) = pn_commands::scripts::EXAMPLES[2];
    r.until("the examples", |r| r.find(name).is_some());
    let p = r.find(name).unwrap();
    r.press(&p);
    let line = code.lines().next().unwrap().to_string();
    r.until("it is in the console", |r| r.h.tree().nodes.iter().any(|n| n.path.ends_with("/code") && n.value.contains(&line)));
    let field = r.ends("/script-name").unwrap();
    r.press(&field);
    r.run("key cmd+a\ntype Mine\nkey enter");
    r.until("it is asked", |r| r.sh.s.win.ask.iter().any(|a| a.title == "Replace the script Mine?") || r.h.tree().nodes.iter().any(|n| n.label == "Replace the script Mine?"));
    assert_eq!(pn_commands::scripts::load("Mine").unwrap().code, "1");
    r.run("click script/Replace");
    r.until("it is replaced", |_| pn_commands::scripts::load("Mine").is_ok_and(|k| k.code == code && k.lang == lang.id()));
}
/// Learning: a desk first, by the next press OSC where both are on, then it is over. (Nothing of this Mac is opened.)
#[test]
fn a_desk_is_taught_first_and_osc_when_it_is_asked_for() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Surfaces, Door::Osc]);
    r.settle();
    for want in [Some(false), Some(true), None] {
        r.h.ui.choose_subject("master.volume");
        r.settle();
        r.h.ui.run("surface.learn");
        r.settle();
        assert_eq!(r.sh.s.app.control.learns_osc(), want);
    }
    r.sh.s.app.doors.set(&[Door::Osc]);
    for want in [Some(true), None] {
        r.h.ui.choose_subject("master.volume");
        r.settle();
        r.h.ui.run("surface.learn");
        r.settle();
        assert_eq!(r.sh.s.app.control.learns_osc(), want);
    }
}
/// What a panel may do is read before it is there, and afterwards in the settings, from where it is taken away; who says no has none.
#[test]
fn what_a_panel_may_do_is_read_before_and_after() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Panels]);
    r.settle();
    let d = scratch().join("marks");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("pounce-panel.json"), json!({"name": "Marks", "entry": "index.html", "permissions": {"tools": ["marker"], "scopes": ["read", "edit"]}}).to_string()).unwrap();
    std::fs::write(d.join("index.html"), "<!doctype html>").unwrap();
    let there = |r: &Rig| r.call("person", "script", json!({"op": "panels"})).unwrap().json["panels"].as_array().unwrap().len();
    for yes in [false, true] {
        let Rig { sh, h, .. } = &mut r;
        pn_views::extensions::chosen(&mut sh.s, &mut h.ui, &d);
        let a = sh.s.win.ask.back().expect("the question");
        assert!(a.title == "Install the panel Marks?" && a.body.contains("see the project; change the project") && a.body.contains("Commands: marker"), "{} {}", a.title, a.body);
        r.settle();
        assert_eq!(there(&r), 0);
        r.run(if yes { "click extension/Install" } else { "key escape" });
        r.settle();
        assert_eq!(there(&r), yes as usize);
    }
    let app = r.sh.s.app.clone();
    pn_commands::panels::open_ones(&app).iter().for_each(|n| pn_commands::panels::close(&app, n));
    r.section("extensions");
    r.until("it is listed with what it may do", |r| r.h.tree().nodes.iter().any(|n| n.role == Role::Text && n.label.contains("change the project")) && r.find("Remove Marks").is_some());
    let p = r.find("Remove Marks").unwrap();
    r.press(&p);
    r.until("it is taken away", |r| there(r) == 0);
}
