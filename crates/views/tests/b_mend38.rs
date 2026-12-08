//! What an agent leaves in the window ends with the person's hand, and their own does not; no agent presses where the person is asked; the interface has no switch for
//! what this version does not have. Nothing of this Mac is opened.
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

impl Rig {
    fn field(&mut self, id: &str) -> String {
        let Rig { sh, h, .. } = self;
        pn_views::bars::show_setting(&mut sh.s, &mut h.ui, id);
        self.settle();
        let label = pn_views::prefs::find(id).unwrap().name();
        self.h.tree().nodes.iter().find(|n| n.label == label && (n.role == Role::Field)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no field {id}"))
    }
    fn typed(&self) -> String {
        self.h.ui.edited_text().unwrap_or("").to_string()
    }
}
/// The person types; an agent does something elsewhere meanwhile: what they have typed is theirs, and they go on typing.
#[test]
fn what_the_person_types_stays() {
    let mut r = Rig::new();
    let f = r.field("cache_dir");
    r.show(&f);
    r.run(&format!("click {f}"));
    r.run("type /tmp/one");
    assert!(r.typed().ends_with("/tmp/one"), "{}", r.typed());
    // (the agent may operate the interface, and the person has the field)
    let o = r.hand(json!({"op": "act", "path": "edit/browser/pool/search", "gesture": "hover"}));
    r.pause();
    r.run("type two");
    assert!(r.typed().ends_with("/tmp/onetwo"), "{:?} {o:?}", r.typed());
    r.run("key esc");
    r.settle();
    assert!(r.sh.s.prefs.cache_dir.is_empty());
}
/// What an agent types and enters itself, in a field that is nobody's to decide, is there; what it only types is gone with the person's next key, and so is the keyboard.
#[test]
fn what_an_agent_enters_is_entered() {
    let mut r = Rig::new();
    let f = "edit/browser/pool/search";
    let holds = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path == f).map(|n| n.value.clone()).unwrap_or_default();
    for (enter, want) in [(false, ""), (true, "osc")] {
        r.hand(json!({"op": "act", "path": f, "gesture": "type", "value": "osc"})).unwrap();
        assert_eq!(holds(&r), "osc");
        if enter {
            r.hand(json!({"op": "act", "gesture": "key", "value": "enter"})).unwrap();
        }
        r.pause();
        r.run("key f9");
        r.pause();
        assert_eq!(holds(&r), want, "entered: {enter}");
        assert!(r.h.ui.focus().is_none(), "the keyboard is on nothing that an agent has put it onto");
    }
}
/// A menu that an agent has opened is closed by the person's next key, and their key is not for it.
#[test]
fn a_menu_of_an_agent_takes_no_key() {
    let mut r = Rig::new();
    let clip = r.h.tree().nodes.iter().find(|n| n.addr.starts_with("clip:") && n.path.contains("timeline") && n.visible.w > 20.0 && n.visible.h > 10.0).map(|n| n.path.clone()).expect("a clip");
    let o = r.hand(json!({"op": "act", "path": clip, "gesture": "right_click"}));
    r.pause();
    assert!(r.h.ui.any_popup(), "{o:?}");
    let _ = r.hand(json!({"op": "act", "gesture": "key", "value": "down"}));
    r.pause();
    let rev = r.sh.s.app.engine.doc.revision();
    r.run("key enter");
    r.pause();
    assert!(!r.h.ui.any_popup() && r.sh.s.app.engine.doc.revision() == rev, "the person has pressed Return, and something in a menu of an agent was done");
}
/// While the person is asked something in the window, nobody else presses there, and says so.
#[test]
fn no_agent_presses_where_the_person_is_asked() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Links]);
    r.hand(json!({"op": "seek", "at": "0"})).unwrap();
    let clip = r.h.tree().nodes.iter().find(|n| n.addr.starts_with("clip:") && n.path.contains("timeline") && n.visible.w > 20.0).map(|n| n.path.clone()).unwrap();
    let Rig { sh, h, .. } = &mut r;
    pn_views::outside::link(&mut sh.s, &mut h.ui, "pounce://intent/add_marker?name=x");
    r.settle();
    for a in [json!({"op": "act", "path": clip, "gesture": "click"}), json!({"op": "script", "value": "wait 0.1\nkey enter"}), json!({"op": "command", "id": "view.maximize"})] {
        let e = r.hand(a.clone()).unwrap_err();
        assert!(e.contains("a question is open in the window"), "{a}: {e}");
    }
    assert_eq!(r.sh.s.win.ask.len(), 1);
    // the person answers, and it goes on
    r.run("key esc");
    r.pause();
    assert!(r.names().is_empty() && r.sh.s.win.ask.is_empty());
    r.hand(json!({"op": "act", "path": clip, "gesture": "click"})).unwrap();
}
/// After two noes the same thing is not asked about; another thing is, and the person can say that it may be asked about again.
#[test]
fn a_no_can_be_taken_back() {
    let mut r = Rig::new();
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend38-no-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for n in ["a.srt", "b.srt"] {
        std::fs::write(d.join(n), "the person's").unwrap();
    }
    r.call("person", "subtitle", json!({"op": "add", "text": "t", "at": 0, "dur": 1})).unwrap();
    let go = |r: &mut Rig, n: &str| { let rx = r.robot("subtitle", json!({"op": "export_srt", "path": d.join(n), "overwrite": true})); let (o, asked) = r.end(&rx); (o.unwrap_err(), asked.len()) };
    let n: Vec<usize> = (0..4).map(|_| go(&mut r, "a.srt").1).collect();
    assert_eq!(n, [1, 1, 0, 0]);
    let (e, asked) = go(&mut r, "a.srt");
    assert!(asked == 0 && e.contains("has refused this"), "{e}");
    assert_eq!(go(&mut r, "b.srt").1, 1, "another file is another thing");
    let (who, what) = r.sh.s.agent.refused()[0].clone();
    r.sh.s.agent.may_ask(&who, &what);
    assert_eq!(go(&mut r, "a.srt").1, 1);
}
/// A link that was answered makes room for the next one; after two noes there is a rest.
#[test]
fn links_are_asked_about_one_by_one() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Links]);
    let link = |r: &mut Rig, n: &str| { let Rig { sh, h, .. } = r; pn_views::outside::link(&mut sh.s, &mut h.ui, &format!("pounce://intent/add_marker?name={n}")); r.settle() };
    for n in ["a", "b", "c"] {
        link(&mut r, n)
    }
    assert!(r.sh.s.win.ask.len() == 1 && r.said().iter().filter(|t| t.contains("Another link")).count() == 1, "{:?}", r.said());
    let b = r.button("Allow").unwrap();
    r.run(&format!("click {b}"));
    r.until("it is done", |r| r.names() == ["a"]);
    link(&mut r, "d");
    assert_eq!(r.sh.s.win.ask.len(), 1);
    for n in ["e", "f"] {
        r.run("key esc");
        r.settle();
        link(&mut r, n);
    }
    assert!(r.sh.s.win.ask.is_empty() && r.names() == ["a"], "after two noes there is a rest");
}
/// The interface has no switch and no section for what this version does not have; who had it on is told that it is kept.
#[test]
fn there_is_no_switch_for_what_is_not_there() {
    let mut r = Rig::new();
    let Rig { sh, h, .. } = &mut r;
    pn_views::bars::show_setting(&mut sh.s, &mut h.ui, "osc");
    r.settle();
    let labels = |r: &Rig| r.h.tree().nodes.iter().map(|n| n.label.clone()).collect::<Vec<_>>();
    let l = labels(&r);
    assert!(l.iter().any(|x| x == "OSC") && l.iter().any(|x| x == "Links and AppleScript"), "{l:?}");
    for there in ["Scripts", "Hooks", "Remote agents", "Devices of the network that may send OSC", "Port for remote agents"] {
        assert!(l.iter().any(|x| x == there), "{there}");
    }
    for gone in ["Extensions", "Not in this version"] {
        assert!(!l.iter().any(|x| x == gone), "{gone}");
    }
    // each of them off
    assert!(r.sh.s.prefs.doors().is_empty());
    // not by the commands either
    let v = r.call("person", "prefs", json!({"op": "get"})).unwrap().json.to_string();
    assert!(v.contains("\"osc\"") && v.contains("\"scripts\"") && !v.contains("\"panels\""));
    for k in ["panels", "app.panels"] {
        let e = r.call("person", "prefs", json!({"op": "set", "values": {k: "1"}})).err().unwrap_or_default();
        assert!(e.contains("not in this version"), "{k}: {e}");
    }
    // somebody who had panels on
    r.sh.s.prefs.panels = true;
    r.sh.s.prefs.apply_limits(&r.sh.s.app);
    r.h.ui.persist.set_bool("section/app/held", true);
    r.settle();
    assert!(!r.sh.s.app.doors.open(Door::Panels));
    let l = labels(&r);
    assert!(l.iter().any(|x| x == "Not in this version") && l.iter().any(|x| x.starts_with("Extensions: what you have is kept")), "{l:?}");
}
/// The photo library of the system is the person's (b-prep): an agent that operates the interface with their leave does not open it, and is told so; they do.
#[test]
fn the_photo_library_is_the_persons() {
    let mut r = Rig::new();
    let asked = |r: &mut Rig| r.h.platform().log.iter().filter(|l| *l == "pick_photos").count();
    let o = r.hand(json!({"op": "command", "id": "media.photos"}));
    assert!(format!("{o:?}").contains("photo library is the person's"), "{o:?}");
    assert_eq!(asked(&mut r), 0);
    r.pause();
    r.h.ui.run("media.photos");
    r.settle();
    assert_eq!(asked(&mut r), 1);
}
