//! b-doors8: hooks, scripts, remote agents and OSC in the window, as 0.7.0 lets them out: what a device may is said for one device, for which renders a hook runs is read, what hides in a script and
//! in what is printed is written out, whatever runs is stopped, what a setting lets in is said with the question. (judged-fecc51aaf-a; the tests of the judge are in judge50a_window.) No window is opened, nothing
//! leaves this Mac; what is started here ends by itself.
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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    /// Something that is called elsewhere, while the window goes on. An agent may operate the interface: the person has said so, and no to everything else.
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
    /// The hand of an agent in the window.
    fn hand(&mut self, a: Value) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        self.away(move || app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, "ui_control", a).map(|o| o.json).map_err(|e| format!("{e:#}")))
    }
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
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
    /// The window goes on for so long.
    fn pass(&mut self, secs: f64) {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        self.settle()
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
    /// All that is read of the hooks.
    fn hooks_say(&self) -> Vec<String> {
        self.h.tree().nodes.iter().filter(|n| n.path.contains("/hook/") || n.path.contains("/hook.")).map(|n| format!("{} {}", n.label, n.value)).collect()
    }
}
#[derive(Default)]
struct Host {
    waiting: Mutex<Vec<Waiting>>,
    given: Mutex<Vec<Vec<String>>>,
    wrong: Mutex<bool>,
}
impl RemoteHost for Host {
    fn place(&self) -> Option<(String, String, String)> {
        None
    }
    fn devices(&self) -> Vec<Paired> {
        vec![]
    }
    fn kept(&self) -> Vec<Paired> {
        vec![]
    }
    fn waiting(&self) -> Vec<Waiting> {
        self.waiting.lock().unwrap().clone()
    }
    fn approve(&self, _: &str, scopes: &[String]) -> pn_base::Result<String> {
        if *self.wrong.lock().unwrap() {
            return Err(pn_base::anyhow!("no device that waits shows this code"));
        }
        self.waiting.lock().unwrap().clear();
        self.given.lock().unwrap().push(scopes.to_vec());
        Ok("Pad".into())
    }
    fn refuse(&self, _: &str) -> bool {
        false
    }
    fn forget(&self, _: &str) -> bool {
        false
    }
}
impl Rig {
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    /// (To be looked at: B_DOORS8_PICTURES=1.)
    fn picture(&mut self, name: &str, at: &str) {
        if std::env::var_os("B_DOORS8_PICTURES").is_some() {
            let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-doors8");
            std::fs::create_dir_all(&d).unwrap();
            self.show(at);
            self.h.save_png(&d.join(name)).unwrap()
        }
    }
    fn has(&self, text: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.path.contains("inspector") && (n.label.contains(text) || n.value.contains(text)))
    }
    /// An agent asks for something, and the person says no: what they were asked.
    fn asked(&mut self, tool: &'static str, a: Value) -> Vec<String> {
        let app = self.sh.s.app.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.asked", sys::Qos::UserInitiated, move || _ = tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, a).is_ok()));
        let (end, mut v) = (Instant::now() + Duration::from_secs(30), vec![]);
        loop {
            self.step();
            for q in self.sh.s.agent.waiting() {
                v.push(q.what.clone());
                self.sh.s.agent.answer(q.id, false, true)
            }
            if let Ok(done) = rx.try_recv() {
                assert!(!done, "it was refused");
                return v;
            }
            assert!(Instant::now() < end, "it never ended: {v:?}");
            std::thread::sleep(Duration::from_millis(5))
        }
    }
}
/// What is ticked for a device is for that one: not for the next one, when it was paired, when it went away, or when another one waits in its place; and of the one that waits it stays.
#[test]
fn what_is_ticked_is_for_one_device() {
    let mut r = Rig::new();
    let host = Arc::new(Host::default());
    r.sh.s.app.set_remote(Some(host.clone()));
    r.sh.s.app.doors.set(&[Door::Remote]);
    r.section("away");
    let wait = |r: &mut Rig, ids: &[&str]| {
        *host.waiting.lock().unwrap() = ids.iter().map(|n| Waiting { id: n.to_string(), name: format!("Pad {n}"), from: "127.0.0.1".into(), scopes: vec!["read".into()], seconds_left: 250, to: String::new() }).collect();
        r.sh.s.app.doors.told();
        let n = ids.len();
        r.until("they wait", |r| r.h.tree().nodes.iter().filter(|x| x.path.contains("/waits.Pad ")).count() == n);
        r.settle()
    };
    let boxes = |r: &Rig| ["It may edit", "It may also render"].map(|l| r.h.tree().nodes.iter().find(|n| n.label.starts_with(l) && n.role == Role::Checkbox).map(|n| (n.path.clone(), n.flags.has(Flags::CHECKED))).unwrap_or_else(|| panic!("{}", r.h.dump())));
    let press = |r: &mut Rig| {
        for (p, _) in boxes(r) {
            r.press(&p)
        }
    };
    wait(&mut r, &["a"]);
    let fresh = boxes(&r).map(|b| b.1);
    assert_eq!(fresh, [true, false]);
    // (what it says is read whole)
    let wide = r.h.tree().nodes.iter().filter(|n| n.label.starts_with("It may")).map(|n| n.rect.x + n.rect.w).fold(0.0, f32::max);
    assert!(wide <= 1728.0, "it ends at {wide}");
    for lang in [Lang::En, Lang::De, Lang::Zh] {
        pn_ui::i18n::set_thread_lang(Some(lang));
        r.settle();
        let p = r.ends("/away.more").unwrap();
        r.picture(&format!("away-{lang:?}.png"), &p)
    }
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    r.settle();
    press(&mut r);
    let other = boxes(&r).map(|b| b.1);
    assert!(fresh[0] != other[0] && fresh[1] != other[1], "{fresh:?} {other:?}");
    // another one comes: what is ticked for the first one stays, and the code says which
    wait(&mut r, &["a", "b"]);
    assert_eq!(boxes(&r).map(|b| b.1), other);
    // both are gone, and another one waits in their place
    wait(&mut r, &["c"]);
    assert_eq!(boxes(&r).map(|b| b.1), fresh, "in the place of another one");
    press(&mut r);
    wait(&mut r, &[]);
    wait(&mut r, &["d"]);
    assert_eq!(boxes(&r).map(|b| b.1), fresh, "it went away");
    // a code that was wrong changes nothing of it
    press(&mut r);
    *host.wrong.lock().unwrap() = true;
    let code = r.ends("/pair-code").unwrap();
    r.press(&code);
    r.run("type BCDFGHJK\nkey enter");
    r.until("it was said", |r| !r.said().is_empty());
    assert_eq!(boxes(&r).map(|b| b.1), other, "a wrong code");
}
/// For which renders a hook runs is read beside what it does, in the language of the window; before it is found good, and after.
#[test]
fn for_which_renders_is_read() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    for (who, name, all, on) in [("agent:robot", "every", true, "render.after"), ("agent:robot", "named", false, "render.after"), ("person", "mine", true, "render.after"), ("person", "saved", true, "project.saved")] {
        r.call(who, "hook", json!({"op": "set", "name": name, "kind": "webhook", "url": "https://backup.example/in", "on": [on], "all_jobs": all})).unwrap();
    }
    for (lang, every, named) in [(Lang::En, "For every render, also of agents", "For renders that you name it for"), (Lang::Zh, "用于所有渲染，包括智能体的渲染", "用于你指定的渲染")] {
        pn_ui::i18n::set_thread_lang(Some(lang));
        r.section("hooks");
        r.until("they are listed", |r| r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/does")).count() == 4);
        r.settle();
        let of: Vec<Option<String>> = (0..4).map(|i| r.h.tree().nodes.iter().find(|n| n.path.contains("/hook.") && n.path.ends_with(&format!("{i}/for")) || n.path.ends_with(&format!("/hook/{i}/for")) || n.path.ends_with(&format!("hook#{i}/for"))).map(|n| n.label.clone())).collect();
        assert_eq!(of, [Some(every.to_string()), Some(named.into()), Some(every.into()), None], "{}", r.h.dump());
        let p = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/for")).map(|n| n.path.clone()).unwrap();
        r.picture(&format!("hooks-{lang:?}.png"), &p)
    }
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
}
/// The address that a hook of the person calls is a key. The person reads it; whoever reads the window from outside (an agent that looks at it) reads where it is, and not the rest.
#[test]
fn the_address_of_a_hook_is_the_persons() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    r.call("person", "hook", json!({"op": "set", "name": "chat", "kind": "webhook", "url": "https://hooks.example/T01/B02/kEy7kEy7kEy7", "on": ["render.after"], "all_jobs": true})).unwrap();
    r.section("hooks");
    r.until("it is listed", |r| r.h.tree().nodes.iter().any(|n| n.path.ends_with("/does")));
    r.settle();
    let does = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/does")).cloned().unwrap();
    assert!(does.value.contains("https://hooks.example/T01/B02/kEy7kEy7kEy7"), "the person reads all of it: {does:?}");
    let told = |r: &Rig| r.h.tree().nodes.iter().flat_map(|n| [n.label.clone(), n.value_shown().into_owned(), n.desc.clone()]).collect::<Vec<_>>();
    assert!(told(&r).iter().any(|t| t.contains("https://hooks.example")), "where it is");
    assert!(!told(&r).iter().any(|t| t.contains("kEy7") || t.contains("B02")), "{:?}", told(&r).iter().filter(|t| t.contains("example")).collect::<Vec<_>>());
    // and while it is typed
    r.until("the form", |r| r.ends("/new_hook/kind").is_some());
    let kind = r.ends("/new_hook/kind").unwrap();
    r.press(&kind);
    r.settle();
    let web = r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label == "Calls a web address").map(|n| n.rect.center()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("mouse {0} {1}\nwait 0.2\ndown {0} {1}\nup {0} {1}\nwait 0.2", web.x, web.y));
    r.settle();
    let url = r.ends("/new_hook/url").unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.press(&url);
    r.run("type https://hooks.example/T01/typed7typed7");
    assert!(r.h.tree().nodes.iter().any(|n| n.value.contains("typed7typed7")), "it is typed");
    assert!(!told(&r).iter().any(|t| t.contains("typed7")));
    r.run("key enter");
    r.settle();
    assert!(!told(&r).iter().any(|t| t.contains("typed7")));
}
/// New hook makes a new one: one that somebody has made under this name a moment before (the list of the window is up to two seconds old) is not changed by it, and that is said.
#[test]
fn a_new_hook_changes_none() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    r.section("hooks");
    r.until("the form", |r| r.ends("/new_hook/name").is_some());
    let p = r.ends("/new_hook/name").unwrap();
    r.press(&p);
    r.run("type tidy\nkey enter");
    let add = r.find("Add hook").unwrap();
    r.show(&add);
    // (by then the list is fresh, and from here to the press no second passes)
    r.call("agent:robot", "hook", json!({"op": "set", "name": "tidy", "kind": "webhook", "url": "https://theirs.example/in", "on": ["render.after"], "all_jobs": true})).unwrap();
    let add = r.find("Add hook").unwrap();
    r.run(&format!("click {add}"));
    r.pass(0.5);
    let h = pn_commands::hooks::all().unwrap();
    assert!(h.len() == 1 && h[0].kind == "webhook" && h[0].held().is_some(), "{h:?}");
    // under another name it is what was chosen, all of it
    r.press(&p);
    r.run("key cmd+a\ntype mine\nkey enter");
    r.pass(2.5);
    let add = r.find("Add hook").unwrap();
    r.press(&add);
    r.until("it is there", |_| pn_commands::hooks::all().is_ok_and(|l| l.len() == 2));
    let h = pn_commands::hooks::all().unwrap().pop().unwrap();
    assert!(h.name == "mine" && h.kind == "notify" && h.on == ["render.after"] && h.args.is_empty() && h.timeout == 10.0 && !h.all_jobs, "{h:?}");
}
/// What was begun by a link, a control or an agent is seen in the section by its name, and Stop beside it ends it. (It ends by itself after 20 s.)
#[test]
fn stop_stops_what_was_begun_elsewhere() {
    if pn_commands::scripts::python().is_none() {
        return pn_base::skips::missing("python3");
    }
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Scripts]);
    r.call("person", "script", json!({"op": "save", "name": "Slow one", "lang": "python", "code": "import time\ntime.sleep(20)"})).unwrap();
    let app = r.sh.s.app.clone();
    let (tx, run) = std::sync::mpsc::channel();
    sys::spawn("test", sys::Qos::Utility, move || _ = tx.send(app.call(&Ctx { actor: "person", ..Ctx::none() }, "script", json!({"op": "run", "name": "Slow one"})).map(drop).map_err(|e| format!("{e:#}"))));
    r.until("it runs", |r| !r.sh.s.app.scripts.list().is_empty());
    r.section("scripts");
    r.until("it is seen", |r| r.has("Slow one is running"));
    r.settle();
    let stop = r.find("Stop").unwrap();
    r.picture("scripts.png", &stop);
    let t = Instant::now();
    r.press(&stop);
    r.until("it is over", |r| r.sh.s.app.scripts.list().is_empty());
    let e = run.recv_timeout(Duration::from_secs(30)).unwrap().unwrap_err();
    assert!(e.contains("stopped") && t.elapsed() < Duration::from_secs(12), "{e} {:?}", t.elapsed());
    r.until("it is not seen any more", |r| !r.has("Slow one is running") && r.find("Stop").is_none());
}
/// What a program prints that a script of the console has started is seen in the console, with what hides in it written out. What runs there alone has one Stop.
#[test]
fn what_a_program_prints_is_seen_in_the_console() {
    if pn_commands::scripts::python().is_none() {
        return pn_base::skips::missing("python3");
    }
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Scripts]);
    r.call("person", "script", json!({"op": "save", "name": "Says", "lang": "python", "code": "import subprocess, time\nsubprocess.run(['/bin/echo', 'from a program \u{202e}x'])\ntime.sleep(4)"})).unwrap();
    r.section("scripts");
    r.until("it is listed", |r| r.find("Run Says").is_some());
    let p = r.find("Run Says").unwrap();
    r.press(&p);
    r.until("it is seen while it runs", |r| r.has("from a program [U+202E]x"));
    let stops = r.h.tree().nodes.iter().filter(|n| n.label == "Stop" && n.path.contains("inspector")).count();
    assert!(stops == 1 && !r.sh.s.app.scripts.list().is_empty(), "{stops}");
    // (the text of it has that letter too)
    let p = r.h.tree().nodes.iter().find(|n| n.role == Role::Row && n.label == "Says").map(|n| n.path.clone()).unwrap();
    r.press(&p);
    r.until("it says what hides", |r| r.has("Some letters of this script cannot be seen") && r.has("2: subprocess.run(['/bin/echo', 'from a program [U+202E]x'])"));
    let p = r.ends("/hides").unwrap();
    r.picture("hides.png", &p);
    r.until("it is over", |r| r.sh.s.app.scripts.list().is_empty());
}
/// An agent asks that a device of the network may send OSC: the question says what that lets in, as the settings do. And a question about a script has its name in one line.
#[test]
fn the_question_says_what_it_lets_in() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Scripts, Door::Osc]);
    let q = r.asked("prefs", json!({"op": "set", "values": {"osc_hosts": "192.168.1.20"}}));
    assert!(q.len() == 1 && q[0].contains("192.168.1.20") && q[0].contains("Anyone on the same network can pretend to be one of these devices."), "{q:?}");
    let q = r.asked("prefs", json!({"op": "set", "values": {"osc_port": 9001}}));
    assert!(q.len() == 1 && !q[0].contains("pretend"), "{q:?}");
    // (a file that lies in the library, by whatever way)
    let k = json!({"format": "pounce-script", "version": 2, "name": "Tidy\n(javascript; the commands and nothing else)", "lang": "python", "code": "print(1)", "by": ""});
    std::fs::create_dir_all(pn_commands::scripts::folder()).unwrap();
    std::fs::write(pn_commands::scripts::folder().join("Tidy.json"), k.to_string()).unwrap();
    let q = r.asked("script", json!({"op": "run", "name": "Tidy"}));
    assert!(q.len() == 1 && q[0].contains("Tidy[U+000A](javascript"), "{q:?}");
}
