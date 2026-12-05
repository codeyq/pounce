//! What the person is asked, in the window: every file by its name and what will happen to it, in their language; and what their answer is for. Nothing of this Mac is opened.
#![allow(dead_code)]
use pn_base::sys;
use pn_commands::control::{Event as Came, Raw, osc};
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::schemas;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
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

/// A folder of this test, and files of the person in it.
fn folder(name: &str) -> PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend34-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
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

fn text(r: &mut Rig, tool: &'static str, a: Value) -> String {
    let seen = Arc::new(parking_lot::Mutex::new(String::new()));
    let s2 = seen.clone();
    let _ = r.asked(tool, a, move |_, q| *s2.lock() = q.what.clone(), false);
    let s = seen.lock().clone();
    s
}
/// What will happen to which file, whole, however many there are.
#[test]
fn the_question_says_what_happens_to_which_file() {
    let mut r = Rig::new();
    let d = folder("says");
    let f = d.join("notes.js");
    std::fs::write(&f, "keep").unwrap();
    let p = d.join("Wedding.pounce");
    pn_model::Document::new(pn_model::Project { name: "Wedding".into(), ..Default::default() }).save(Some(&p)).unwrap();
    let wav: Vec<PathBuf> = (0..30).map(|i| d.join(format!("day/a recording of the day {i}.wav"))).collect();
    std::fs::create_dir_all(d.join("day")).unwrap();
    wav.iter().for_each(|f| _ = pn_audio::offline::write_wav(f, 48000, 1, 16, &vec![0.1; 480]).unwrap());
    r.call("person", "media_import", json!({"paths": wav})).unwrap();
    let ids: Vec<String> = r.sh.s.app.project().media.keys().map(|i| format!("media:{i}")).collect();
    let away = d.join("away");
    std::fs::create_dir_all(&away).unwrap();
    r.call("person", "script", json!({"op": "save", "name": "Mine", "lang": "javascript", "code": "1"})).unwrap();
    let client = json!({"op": "client", "lang": "javascript", "path": f, "overwrite": true});
    for (tool, a, says) in [
        ("script", client.clone(), format!("Replaces {} (1 KB)", f.display())),
        ("command_run", json!({"id": "script", "args": client}), format!("Replaces {} (1 KB)", f.display())),
        ("project_manager", json!({"op": "trash", "path": p}), format!("Puts {} into the Trash", p.display())),
        ("project_manager", json!({"op": "rename", "path": p, "name": "Other"}), format!("Renames {} to Other", p.display())),
        ("project_manager", json!({"op": "move", "path": p, "to": away}), format!("Moves {} to {}", p.display(), away.display())),
        ("media_release", json!({"volume": "/Volumes/No such disk", "eject": true}), "Ejects the disk /Volumes/No such disk".into()),
        ("script", json!({"op": "remove", "name": "Mine"}), "Renames or removes your script Mine".into()),
    ] {
        let q = text(&mut r, tool, a);
        assert_eq!(q, says, "{tool}");
    }
    let q = text(&mut r, "media_manage", json!({"op": "move", "ids": ids, "to": away}));
    assert!(q.lines().count() == 30 && wav.iter().all(|f| q.contains(&*f.to_string_lossy())), "{q}");
    assert!(wav.iter().all(|f| f.exists()) && p.exists());
}
/// The answer is not "for the session" where a file is named: the next file is another one.
#[test]
fn a_yes_to_a_file_is_for_this_file() {
    let mut r = Rig::new();
    let d = folder("once");
    let files = ["a", "b"].map(|n| d.join(format!("{n}.pounce")));
    files.iter().for_each(|f| drop(pn_model::Document::new(pn_model::Project { name: "x".into(), ..Default::default() }).save(Some(f)).unwrap()));
    let app = r.sh.s.app.clone();
    for f in &files {
        let (f, app) = (f.clone(), app.clone());
        let rx = {
            let (tx, rx) = std::sync::mpsc::channel();
            sys::spawn("test.agent", sys::Qos::UserInitiated, move || _ = tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, "project_manager", json!({"op": "trash", "path": f})).map(drop).map_err(|e| format!("{e:#}"))));
            rx
        };
        r.until("the person is asked", |r| !r.sh.s.agent.waiting().is_empty());
        let q = r.sh.s.agent.waiting()[0].clone();
        assert!(q.once, "{q:?}");
        r.sh.s.agent.answer(q.id, true, true);
        rx.recv_timeout(Duration::from_secs(60)).unwrap().unwrap();
    }
    assert!(files.iter().all(|f| !f.exists()));
}
/// What is wrapped is said as what it is, each part of it; and a yes to one project is none to the next that the same script opens.
#[test]
fn every_project_is_named() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Scripts]);
    let d = folder("projects");
    let [a, b] = ["one", "two"].map(|n| d.join(format!("{n}.pounce")));
    for f in [&a, &b] {
        pn_model::Document::new(pn_model::Project { name: "x".into(), uuid: pn_model::new_uuid(), ..Default::default() }).save(Some(f)).unwrap();
    }
    let open = |f: &PathBuf| json!({"tool": "project", "args": {"op": "open", "path": f, "discard": true}});
    r.call("agent:robot", "macro", json!({"op": "set", "name": "Both", "steps": [open(&a), open(&b)]})).unwrap();
    let says = |f: &PathBuf| format!("Opens {} in the place of this project", f.display());
    let q = text(&mut r, "macro", json!({"op": "run", "name": "Both"}));
    assert_eq!(q, format!("{}\n{}", says(&a), says(&b)));
    if pn_commands::scripts::python().is_none() {
        return;
    }
    let code = format!("for f in {:?}: pounce.project.open(path=f, discard=True)", [&a, &b].map(|f| f.display().to_string()));
    let rx = r.robot("script", json!({"op": "run", "lang": "python", "code": code}));
    let (end, mut asked) = (Instant::now() + Duration::from_secs(60), vec![]);
    let o = loop {
        r.step();
        for q in r.sh.s.agent.waiting() {
            // (yes to the script and to the first of them)
            r.sh.s.agent.answer(q.id, q.what != says(&b), false);
            asked.push(q.what);
        }
        if let Ok(o) = rx.try_recv() {
            break o;
        }
        assert!(Instant::now() < end, "{asked:?}");
        std::thread::sleep(Duration::from_millis(5))
    };
    assert!(o.is_err() && asked.len() == 3 && asked[1..] == [says(&a), says(&b)], "{asked:?} {o:?}");
    assert_eq!(r.sh.s.app.engine.doc.path(), Some(a));
}
/// A yes to one disk is none to the next, and none to the cache; what cannot be named is not asked about.
#[test]
fn what_is_lent_is_the_thing() {
    let mut r = Rig::new();
    r.sh.s.agent.set_rights(0);
    let hand = |r: &Rig, v: &str| {
        let app = r.sh.s.app.clone();
        app.activity.for_driver("agent:robot".into(), || app.call(&Ctx { actor: "person", ..Ctx::none() }, "media_release", json!({"volume": v, "eject": true})).map(drop).map_err(|e| format!("{e:#}")))
    };
    let (one, other) = ("/Volumes/No disk A", "/Volumes/No disk B");
    assert!(hand(&r, one).unwrap_err().contains("by operating the interface"));
    // (operating the interface is agreed to for the session)
    let press = |v: &str| json!({"op": "act", "gesture": "click", "path": format!("media/locations/places/rows/{}/eject", v.replace('/', "∕"))});
    let app = r.sh.s.app.clone();
    let a = press(one);
    let (tx, rx) = std::sync::mpsc::channel();
    sys::spawn("test.agent", sys::Qos::UserInitiated, move || _ = tx.send(app.admit(&Ctx { actor: "agent:robot", ..Ctx::none() }, "ui_control", &a).map_err(|e| format!("{e:#}"))));
    let (end, mut asked) = (Instant::now() + Duration::from_secs(30), vec![]);
    let o = loop {
        assert!(Instant::now() < end, "{asked:?}");
        for q in r.sh.s.agent.waiting() {
            asked.push(q.what.clone());
            r.sh.s.agent.answer(q.id, true, true)
        }
        if let Ok(o) = rx.try_recv() {
            break o;
        }
        std::thread::sleep(Duration::from_millis(2))
    };
    assert!(o.is_ok() && asked.iter().any(|q| q == &format!("Ejects the disk {one}")), "{o:?} {asked:?}");
    assert!(!hand(&r, one).unwrap_err().contains("by operating the interface"), "it was let do that");
    assert!(hand(&r, other).unwrap_err().contains("by operating the interface"));
    assert!(!r.sh.s.agent.holds("robot", pn_views::agent::Class::Files, "cache.clear"));
    // a script that says "eject" somewhere: of which disk?
    let e = r.call("agent:robot", "ui_control", json!({"op": "script", "value": "click rows/somewhere/eject"})).err().unwrap();
    assert!(e.contains("cannot be told from the call") && r.sh.s.agent.waiting().is_empty(), "{e}");
}
/// A macro of before 0.4: the person is asked once whether it is theirs, with all that it does, when it does more than such a thing may.
#[test]
fn a_macro_of_before_is_made_theirs_once() {
    let mut r = Rig::new();
    let clip = r.sh.s.app.project().active().unwrap().video[0].clips[0].id;
    r.call("person", "macro", json!({"op": "set", "name": "Tidy", "steps": [{"tool": "edit", "args": {"op": "delete", "clips": [format!("clip:{clip}")]}}]})).unwrap();
    let f = pn_base::support_dir().join("Macros/Tidy.json");
    let mut m: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    m.as_object_mut().unwrap().shift_remove("by");
    std::fs::write(&f, m.to_string()).unwrap();
    r.h.ui.persist.set("macros/slot.1", "Tidy");
    r.settle();
    r.h.ui.run("macro.run1");
    r.until("the person is asked", |r| !r.sh.s.win.ask.is_empty());
    r.settle();
    let b = r.sh.s.win.ask[0].body.clone();
    assert!(b.contains("Nobody knows who made it") && b.contains(&format!("clip:{clip}")), "{b}");
    let there = |r: &Rig| r.sh.s.app.project().active().unwrap().clip(clip).is_some();
    assert!(there(&r));
    let p = r.button("It is mine").unwrap();
    r.run(&format!("click {p}"));
    r.until("it ran", |r| !there(r));
    // and never again
    r.h.ui.run("edit.undo");
    r.settle();
    assert!(there(&r));
    r.h.ui.run("macro.run1");
    r.until("it ran", |r| { assert!(r.sh.s.win.ask.is_empty()); !there(r) });
}
/// Render all: a file that came after the question is asked about, and is not replaced by the yes to the others.
#[test]
fn a_queue_asks_again_about_what_came_since() {
    let mut r = Rig::new();
    let d = folder("since");
    let files = ["draft.wav", "thesis.wav"].map(|f| d.join(f));
    let ids: Vec<u64> = files.iter().map(|f| {
        let o = r.call("person", "render", json!({"op": "add", "path": f, "settings": {"kind": "audio_only", "audio": "pcm24"}, "start": false})).unwrap().json;
        o["job"].as_str().unwrap()[4..].parse().unwrap()
    }).collect();
    std::fs::write(&files[0], "keep").unwrap();
    r.sh.s.page = Page::Deliver;
    r.settle();
    let Rig { sh, h, .. } = &mut r;
    pn_views::queue::start(&mut sh.s, &mut h.ui, ids);
    r.settle();
    let asked = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.role == Role::Dialog).map(|n| n.label.clone()).unwrap_or_default();
    assert_eq!(asked(&r), "draft.wav exists already");
    std::fs::write(&files[1], "keep").unwrap();
    let press = |r: &mut Rig| { let b = r.button("Replace").unwrap(); r.run(&format!("click {b}")); r.settle() };
    press(&mut r);
    assert_eq!(asked(&r), "Each of these exists already: draft.wav, thesis.wav");
    assert!(files.iter().all(|f| std::fs::read(f).unwrap() == b"keep"));
    press(&mut r);
    let end = Instant::now() + Duration::from_secs(30);
    while files.iter().any(|f| std::fs::read(f).is_ok_and(|b| b == b"keep")) {
        assert!(Instant::now() < end, "they were named, and said yes to: {:?}", r.said());
        r.step();
        std::thread::sleep(Duration::from_millis(10))
    }
}
/// However many files a queue replaces, all of them are in the question, and its buttons are in the window.
#[test]
fn a_question_about_many_files_is_seen_whole() {
    let mut r = Rig::new();
    let d = folder("many");
    let files: Vec<PathBuf> = (0..90).map(|i| d.join(format!("take {i} of the day.wav"))).collect();
    let ids: Vec<u64> = files.iter().map(|f| {
        let o = r.call("cli", "render", json!({"op": "add", "path": f, "settings": {"kind": "audio_only", "audio": "pcm24"}, "start": false})).unwrap().json;
        std::fs::write(f, "keep").unwrap();
        o["job"].as_str().unwrap()[4..].parse().unwrap()
    }).collect();
    let Rig { sh, h, .. } = &mut r;
    pn_views::queue::start(&mut sh.s, &mut h.ui, ids);
    r.settle();
    let q = r.h.tree().nodes.iter().find(|n| n.role == Role::Dialog).cloned().unwrap();
    assert_eq!(q.label, "90 files exist already");
    assert!(files.iter().all(|f| q.value.contains(&*f.to_string_lossy())), "{}", q.value);
    let b = r.h.tree().nodes.iter().find(|n| n.label == "Replace").cloned().unwrap();
    assert!(q.rect.y >= 0.0 && q.rect.y + q.rect.h <= 1400.0 && b.visible.h > 10.0, "{:?} {:?}", q.rect, b.visible);
    r.run("key escape");
    r.settle();
    assert!(r.h.tree().nodes.iter().all(|n| n.role != Role::Dialog));
}
/// A folder that agents have not been given: it is named, and "for the session" is for this folder and this agent alone, not for one in it or beside it.
#[test]
fn a_folder_is_given_for_the_session_alone() {
    let mut r = Rig::new();
    r.sh.s.app.with_cargo.store(false, std::sync::atomic::Ordering::Relaxed);
    let d = folder("given");
    for n in ["A/in", "B"] {
        std::fs::create_dir_all(d.join(n)).unwrap();
    }
    let write = |r: &mut Rig, who: &'static str, f: &str| -> (bool, Vec<String>) {
        let app = r.sh.s.app.clone();
        let a = json!({"op": "client", "lang": "javascript", "path": d.join(f)});
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.agent", sys::Qos::UserInitiated, move || _ = tx.send(app.call(&Ctx { actor: who, ..Ctx::none() }, "script", a).is_ok()));
        let (end, mut asked) = (Instant::now() + Duration::from_secs(30), vec![]);
        loop {
            r.step();
            for q in r.sh.s.agent.waiting() {
                assert!(q.class == pn_views::agent::Class::Place && !q.once, "{q:?}");
                // (yes to A for the session, no to everything else)
                let yes = q.what == says("A", &d);
                r.sh.s.agent.answer(q.id, yes, yes);
                asked.push(q.what)
            }
            if let Ok(o) = rx.try_recv() {
                return (o, asked);
            }
            assert!(Instant::now() < end, "{asked:?}");
            std::thread::sleep(Duration::from_millis(3))
        }
    };
    fn says(n: &str, d: &std::path::Path) -> String {
        format!("new files in {}, which agents have not been given", d.join(n).display())
    }
    assert_eq!(write(&mut r, "agent:robot", "A/one.js"), (true, vec![says("A", &d)]));
    assert_eq!(write(&mut r, "agent:robot", "A/two.js"), (true, vec![]), "it was given for the session");
    assert_eq!(write(&mut r, "agent:robot", "B/one.js"), (false, vec![says("B", &d)]));
    assert_eq!(write(&mut r, "agent:robot", "A/in/one.js"), (false, vec![says("A/in", &d)]));
    assert_eq!(write(&mut r, "agent:boss", "A/three.js"), (true, vec![says("A", &d)]), "another agent is asked about for itself");
    r.sh.s.agent.forget("robot");
    assert_eq!(write(&mut r, "agent:robot", "A/four.js").1, [says("A", &d)]);
}
/// Who asks is said in words: a file by the name of what was in it.
#[test]
fn who_asks_is_said_in_words() {
    use pn_views::agent::who;
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    pn_views::strings::register();
    let h = "0".repeat(64);
    assert_eq!(who("robot"), "robot");
    assert_eq!(who(&format!("imported Levels ({h})")), "Levels, which came in a file,");
    assert_eq!(who(&format!("imported unknown maker of Tidy ({h})")), "Tidy, made by somebody who is not known,");
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    assert_eq!(who(&format!("imported Levels ({h})")), "来自文件的“Levels”");
}
