//! What the person ticks is theirs: the rights of a device that is paired are those that their own hand has chosen, whatever an agent ticked before
//! (judged-eb44a8e0e-j 4, b-mend38 `Outside::by_hand`). Nothing of this Mac is opened.
#![allow(dead_code)]
use pn_base::sys;
use pn_commands::control::{Event as Came, Raw, osc};
use pn_commands::doors::Door;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::schemas;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..3 {
            call("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}));
        }
        call("track", json!({"op": "add", "kind": "audio"}));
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
        let end = Instant::now() + Duration::from_secs(30);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}");
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    /// A call from elsewhere while the window goes on.
    fn call(&mut self, actor: &'static str, tool: &'static str, a: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        // (in the home of this test)
        let (tx, answer) = std::sync::mpsc::channel();
        let call = sys::spawn("test.asks", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map_err(|e| format!("{e:#}")));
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
        self.step();
        call.join().unwrap();
        answer.recv().unwrap()
    }
    fn node(&self, end: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.path.clone())
    }
    /// The sections of the application's Inspector, and one of them in view.
    fn section(&mut self, name: &str) {
        self.h.ui.persist.set_bool(&format!("section/app/{name}"), true);
        self.h.ui.run("connections.show");
        self.settle()
    }
    fn find(&self, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.path.contains("inspector")).map(|n| n.path.clone())
    }
    /// Scrolls until it is seen whole, then clicks it.
    fn press(&mut self, path: &str) {
        self.show(path);
        self.run(&format!("click {path}"));
        self.settle()
    }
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
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}
impl Rig {
    fn osc(&mut self, address: &str) {
        let m = osc::Message { address: address.into(), args: vec![osc::Arg::F(1.0)] };
        self.sh.s.app.control.feed(Came::now("osc", Raw::Osc(m, None)));
        self.settle();
        self.settle()
    }
    fn marks(&self) -> usize {
        self.sh.s.app.project().active().unwrap().markers.len()
    }
    fn button(&self, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button).map(|n| n.path.clone())
    }
    /// A call of an agent, which waits for the person; the question that comes of it, answered; what came of the call.
    fn asked(&mut self, tool: &'static str, a: Value, look: impl Fn(&mut Rig, &pn_views::agent::Request), yes: bool) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        self.waits(look, yes, move || app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}")))
    }
    fn waits<R: Send + 'static>(&mut self, look: impl Fn(&mut Rig, &pn_views::agent::Request), yes: bool, f: impl FnOnce() -> R + Send + 'static) -> R {
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.agent", sys::Qos::UserInitiated, move || _ = tx.send(f()));
        self.until("the person is asked", |r| !r.sh.s.agent.waiting().is_empty());
        let q = self.sh.s.agent.waiting()[0].clone();
        look(self, &q);
        self.sh.s.agent.answer(q.id, yes, false);
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            self.step();
            if let Ok(o) = rx.try_recv() {
                return o;
            }
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(5))
        }
    }
}

type Answer = std::sync::mpsc::Receiver<Result<Value, String>>;
impl Rig {
    fn robot(&self, tool: &'static str, a: Value) -> Answer {
        let app = self.sh.s.app.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.robot", sys::Qos::UserInitiated, move || _ = tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))));
        rx
    }
    /// Until it has ended. Questions meanwhile are said no to; how many there were.
    fn end(&mut self, rx: &Answer) -> (Result<Value, String>, Vec<String>) {
        let end = Instant::now() + Duration::from_secs(60);
        let mut asked = vec![];
        loop {
            self.step();
            for q in self.sh.s.agent.waiting() {
                asked.push(q.what.clone());
                self.sh.s.agent.answer(q.id, false, false)
            }
            if let Ok(o) = rx.try_recv() {
                return (o, asked);
            }
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(5))
        }
    }
    /// The agent asks, and nobody answers until it has been told to come back. What was asked.
    fn unanswered(&mut self, tool: &'static str, a: Value) -> pn_views::agent::Request {
        let rx = self.robot(tool, a);
        self.until("the person is asked", |r| !r.sh.s.agent.waiting().is_empty());
        let end = Instant::now() + Duration::from_secs(60);
        let o = loop {
            self.step();
            if let Ok(o) = rx.try_recv() {
                break o;
            }
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(20))
        };
        assert!(o.as_ref().is_err_and(|e| e.contains("has not answered yet")), "{o:?}");
        self.sh.s.agent.waiting()[0].clone()
    }
}


impl Rig {
    /// The agent may operate the interface for this session (the person has said so), and does this.
    fn hand(&mut self, a: Value) -> Result<Value, String> {
        let rx = self.robot("ui_control", a);
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            for q in self.sh.s.agent.waiting() {
                if q.class == pn_views::agent::Class::Interface {
                    self.sh.s.agent.answer(q.id, true, true)
                }
            }
            if let Ok(o) = rx.try_recv() {
                return o;
            }
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(4))
        }
    }
    /// Nobody does anything for a second: what comes then is the person's hand.
    fn pause(&mut self) {
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end {
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!self.sh.s.driven)
    }
    fn names(&self) -> Vec<String> {
        self.sh.s.app.project().active().unwrap().markers.iter().map(|m| m.name.to_string()).collect()
    }
}
#[derive(Default)]
struct Host {
    waiting: Mutex<Vec<Waiting>>,
    paired: Mutex<Vec<Paired>>,
}
impl RemoteHost for Host {
    fn place(&self) -> Option<(String, String, String)> {
        Some(("https://studio.local:7822/mcp".into(), "AA:BB".into(), "/x/certificate.pem".into()))
    }
    fn devices(&self) -> Vec<Paired> {
        self.paired.lock().unwrap().clone()
    }
    fn waiting(&self) -> Vec<Waiting> {
        self.waiting.lock().unwrap().clone()
    }
    fn approve(&self, code: &str, scopes: &[String]) -> pn_base::Result<String> {
        pn_base::ensure!(code == "BCDF-GHJK", "no device that waits shows this code");
        let w = self.waiting.lock().unwrap().remove(0);
        self.paired.lock().unwrap().push(Paired { id: "1".into(), name: format!("remote {}", w.name), scopes: scopes.to_vec(), ..Default::default() });
        Ok(w.name)
    }
    fn refuse(&self, _: &str) -> bool {
        false
    }
    fn forget(&self, _: &str) -> bool {
        false
    }
}
/// An agent that may operate the interface ticks "It may also render" for a device that waits. The person then types the code that their device shows, and presses
/// Return: the device may do what the person left ticked, and nothing that the agent ticked.
#[test]
fn the_rights_of_a_device_are_what_the_person_ticked() {
    let mut r = Rig::new();
    let host = Arc::new(Host::default());
    r.sh.s.app.set_remote(Some(host.clone()));
    r.sh.s.app.doors.set(&[Door::Remote]);
    r.settle();
    host.waiting.lock().unwrap().push(Waiting { id: "q".into(), name: "Studio".into(), from: "192.168.1.66".into(), scopes: vec!["read".into()], seconds_left: 250, ..Default::default() });
    r.sh.s.app.doors.told();
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("Studio")));
    r.section("away");
    let more = r.h.tree().nodes.iter().find(|n| n.label.starts_with("It may also render") && n.role == Role::Checkbox).map(|n| n.path.clone()).unwrap();
    let field = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/pair-code")).map(|n| n.path.clone()).unwrap();
    r.show(&more);
    let a = r.hand(json!({"op": "act", "path": more, "gesture": "click"}));
    r.pause();
    let ticked = r.h.tree().nodes.iter().find(|n| n.path == more).map(|n| n.value.clone());
    // (the first press of the person ends what the agent left; the second is in the field)
    r.press(&field);
    r.press(&field);
    r.run("type BCDF-GHJK\nkey enter");
    r.pause();
    let p: Vec<_> = host.paired.lock().unwrap().iter().map(|p| (p.name.clone(), p.scopes.clone())).collect();
    // (what "It may edit" says is the person's, as they left it)
    let theirs = p.len() == 1 && p[0].0 == "remote Studio" && p[0].1.iter().all(|x| x == "read" || x == "edit");
    assert!(theirs, "the person paired the device with {p:?}; ticked by the agent: {ticked:?} ({:?})", a.is_ok());
}
