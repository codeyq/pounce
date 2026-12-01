//! V-6, W7 and W5 in the window: a project file that was moved or deleted while it is open, and an edit that leaves black in what another timeline shows.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// `film.pounce` is open, saved, with three clips.
    fn new(name: &str, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-moved-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "film", "discard": true}));
        call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        for _ in 0..3 {
            call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
        }
        app.engine.doc.save(Some(&dir.join("a/film.pounce"))).unwrap();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), dir, _home };
        r.steps(8);
        r
    }
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.steps(3);
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.join(p)
    }
    fn change(&mut self, t: &str) {
        self.sh.s.app.engine.doc.edit("note", "", |p| { p.notes = t.into(); Ok(()) }).unwrap();
        self.steps(2);
    }
    /// ⌘S, and everything that follows from it.
    fn save(&mut self) {
        self.h.ui.run("project.save");
        self.steps(2);
        self.settle();
    }
    fn settle(&mut self) {
        self.sh.s.files.done().recv_timeout(Duration::from_secs(30)).expect("still writing");
        self.steps(6);
    }
    fn said(&self) -> String {
        self.sh.s.notices.iter().map(|x| format!("{x:?}\n")).collect()
    }
    fn banner(&self) -> Option<String> {
        self.h.tree().find("project/banner").map(|n| n.label.clone())
    }
    fn notes(&self, p: &str) -> String {
        serialize::load_project(&self.at(p)).unwrap().notes.to_string()
    }
}
#[test]
fn a_moved_file_is_saved_where_it_is_and_said() {
    for (lang, want) in [(Lang::En, "is the project now"), (Lang::Zh, "现在的项目文件是")] {
        let mut r = Rig::new(&format!("moved-{want}"), lang);
        std::fs::rename(r.at("a"), r.at("b")).unwrap();
        r.change("one");
        r.save();
        assert!(r.notes("b/film.pounce") == "one" && !r.at("a").exists() && r.banner().is_none(), "{:?} {} {} {}", r.banner(), r.notes("b/film.pounce"), r.at("a").exists(), r.sh.s.files.busy());
        assert!(r.said().contains(want) && r.said().contains("b/film.pounce"), "{}", r.said());
        assert_eq!(r.sh.s.f.p.path, r.at("b/film.pounce").to_string_lossy());
        // renamed to another project's name
        std::fs::rename(r.at("b/film.pounce"), r.at("b/second.pounce")).unwrap();
        r.change("two");
        r.save();
        assert!(r.notes("b/second.pounce") == "two" && !r.at("b/film.pounce").exists());
    }
}
/// V-6, N8 and N9: put aside, or with something else in its place: it is asked about, with the ways out.
#[test]
fn a_file_put_aside_is_asked_about() {
    for (lang, aside, taken, other, buttons) in [
        (Lang::En, "no project's name", "another file is in its place", "Another project", ["Save as …", "Save anyway"]),
        (Lang::Zh, "不是项目文件名", "原处是另一个文件", "另一个项目", ["存储为…", "仍然存储"]),
    ] {
        let mut r = Rig::new(&format!("aside-{aside}"), lang);
        r.change("one");
        r.save();
        std::fs::rename(r.at("a/film.pounce"), r.at("a/film.pounce.bak")).unwrap();
        r.change("two");
        r.save();
        assert!(r.banner().is_some_and(|b| b.contains(aside)) && !r.at("a/film.pounce").exists(), "{:?}", r.banner());
        r.run(&format!("click project/banner/{}", buttons[1]));
        r.settle();
        assert!(r.notes("a/film.pounce") == "two" && r.notes("a/film.pounce.bak") == "one" && r.banner().is_none(), "{:?}", r.banner());
        // a copy in its old place
        std::fs::rename(r.at("a/film.pounce"), r.at("a/film.orig.pounce")).unwrap();
        std::fs::copy(r.at("a/film.orig.pounce"), r.at("a/film.pounce")).unwrap();
        r.change("three");
        r.save();
        assert!(r.banner().is_some_and(|b| b.contains(taken)) && r.notes("a/film.orig.pounce") == "two" && r.notes("a/film.pounce") == "two", "{:?}", r.banner());
        // another project: there is no "anyway"
        let d = pn_model::Document::new(pn_model::Project { name: "Holiday".into(), ..Default::default() });
        d.save(Some(&r.at("a/holiday.pounce"))).unwrap();
        drop(d);
        std::fs::rename(r.at("a/holiday.pounce"), r.at("a/film.pounce")).unwrap();
        r.save();
        assert!(r.banner().is_some_and(|b| b.contains(other) && b.contains("Holiday")), "{:?}", r.banner());
        assert!(r.h.tree().find(&format!("project/banner/{}", buttons[1])).is_none() && r.h.tree().find(&format!("project/banner/{}", buttons[0])).is_some(), "{}", r.h.dump());
        let to = r.at("new.pounce");
        r.h.platform().save_answers.push_back(Some(to.clone()));
        r.run(&format!("click project/banner/{}", buttons[0]));
        let end = Instant::now() + Duration::from_secs(30);
        while !to.exists() || r.sh.s.files.busy() {
            assert!(Instant::now() < end, "{}", r.h.dump());
            r.steps(1);
            std::thread::sleep(Duration::from_millis(3));
        }
        r.steps(6);
        assert!(r.notes("new.pounce") == "three" && r.banner().is_none(), "{:?}", r.banner());
    }
}
#[test]
fn a_deleted_file_is_asked_about() {
    for (lang, why, buttons) in [(Lang::En, "not there any more", ["Save as …", "Save anyway"]), (Lang::Zh, "已不在原处", ["存储为…", "仍然存储"])] {
        let mut r = Rig::new(&format!("gone-{why}"), lang);
        std::fs::remove_file(r.at("a/film.pounce")).unwrap();
        r.change("one");
        r.save();
        assert!(!r.at("a/film.pounce").exists() && r.sh.s.files.unsaved());
        assert!(r.banner().is_some_and(|b| b.contains(why)), "{:?}", r.banner());
        // another place
        let to = r.at("new.pounce");
        r.h.platform().save_answers.push_back(Some(to.clone()));
        r.run(&format!("click project/banner/{}", buttons[0]));
        let end = Instant::now() + Duration::from_secs(30);
        while !to.exists() || r.sh.s.files.busy() {
            assert!(Instant::now() < end, "{}", r.h.dump());
            r.steps(1);
            std::thread::sleep(Duration::from_millis(3));
        }
        r.steps(6);
        assert!(r.notes("new.pounce") == "one" && r.banner().is_none() && !r.at("a/film.pounce").exists(), "{:?}", r.banner());
        // or its own again
        std::fs::remove_file(&to).unwrap();
        r.change("two");
        r.save();
        assert!(r.banner().is_some_and(|b| b.contains(why)) && !to.exists(), "{:?}", r.banner());
        r.run(&format!("click project/banner/{}", buttons[1]));
        r.settle();
        assert!(r.notes("new.pounce") == "two" && r.banner().is_none(), "{:?}", r.banner());
        // in the Trash
        std::fs::create_dir_all(r.at(".Trash")).unwrap();
        std::fs::rename(&to, r.at(".Trash/new.pounce")).unwrap();
        r.change("three");
        r.save();
        assert!(r.banner().is_some_and(|b| b.contains(if lang == Lang::En { "in the Trash" } else { "废纸篓" })) && r.notes(".Trash/new.pounce") == "two", "{:?}", r.banner());
    }
}
/// V-6, R4 in the window: what it saves by itself after an agent has worked in it does not turn out what the person saved, nor what was there before.
#[test]
fn what_the_person_saved_stays() {
    let mut r = Rig::new("person", Lang::En);
    r.change("mine");
    r.save();
    let saves = serialize::saves_of(&r.at("a/film.pounce"));
    for i in 0..9 {
        acting_as("agent:a", || r.sh.s.app.engine.doc.edit("note", "", |p| { p.notes = format!("agent {i}"); Ok(()) })).unwrap();
        r.steps(2);
        r.sh.s.files.save_quietly();
        r.settle();
    }
    let held = |n: &str| serialize::load_project(&saves.join(n)).unwrap().notes.to_string();
    assert_eq!((held("person.pounce").as_str(), held("before-agent.pounce").as_str(), r.notes("a/film.pounce").as_str()), ("mine", "mine", "agent 8"));
    // the person asks for it: the state before the agent is there anyway, the others go on
    r.change("again");
    r.save();
    assert!(!saves.join("before-agent.pounce").exists() && held("person.pounce") == "mine" && held("1.pounce") == "agent 8");
}
/// V-6, N1: a compound clip that would look different is not made; why is said, with the way to make it anyway.
#[test]
fn a_compound_clip_that_would_differ_is_asked_about() {
    for (lang, why, way) in [(Lang::En, "works on", "Make it anyway"), (Lang::Zh, "作用于", "仍然制作")] {
        let mut r = Rig::new(&format!("whole-{way}"), lang);
        let app = r.sh.s.app.clone();
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("track", json!({"op": "add", "kind": "video"}));
        call("place", json!({"source": {"kind": "adjustment", "duration": "2"}, "mode": "overwrite", "at": 0, "track": "V2"}));
        r.steps(4);
        let adj = r.sh.s.seq().unwrap().video[1].clips[0].id;
        r.sh.s.click(Obj::Clip(adj), None);
        r.steps(3);
        let before = app.project();
        r.h.ui.run("clip.compound");
        r.steps(6);
        assert!(app.project().sequences == before.sequences);
        let says = r.h.dump();
        assert!(says.contains(why) && says.contains(way), "{says}");
        assert!(r.h.ui.cmds.reason("clip.compoundAnyway").is_none());
        let b = r.h.tree().nodes.iter().find(|n| n.label == way).expect("the way").path.clone();
        r.run(&format!("click {b}"));
        r.steps(6);
        let q = r.sh.s.seq().unwrap();
        assert_eq!(q.video[1].clips[0].kind, ClipKind::Compound);
    }
}
/// What another timeline shows of the one that is edited is out of sight: it is said. A person is not stopped.
#[test]
fn black_in_another_timeline_is_said() {
    for (lang, want) in [(Lang::En, "“Reel” shows this timeline: 50 of 150 frames are black"), (Lang::Zh, "“Reel”用到了这个时间线：现在那里有 50 / 150 帧是黑场")] {
        let mut r = Rig::new("nest", lang);
        let app = r.sh.s.app.clone();
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        let inner = app.project().active_sequence;
        call("timeline", json!({"op": "create", "name": "Reel", "rate": "25", "size": [320, 180]}));
        call("place", json!({"source": {"kind": "compound", "timeline": format!("timeline:{inner}"), "audio": false}, "mode": "append"}));
        call("timeline", json!({"op": "activate", "timeline": format!("timeline:{inner}")}));
        r.steps(4);
        let v: Vec<_> = r.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.id).collect();
        r.sh.s.click(Obj::Clip(v[1]), None);
        r.steps(3);
        r.run("key backspace");
        assert_eq!(r.sh.s.seq().unwrap().video[0].clips.len(), 2);
        assert!(r.said().contains(want), "{}", r.said());
        // everything: told, not refused
        for id in [v[0], v[2]] {
            r.sh.s.click(Obj::Clip(id), None);
            r.steps(3);
            r.run("key backspace");
        }
        assert!(r.sh.s.seq().unwrap().video[0].clips.is_empty() && r.said().contains("150"), "{}", r.said());
    }
}
