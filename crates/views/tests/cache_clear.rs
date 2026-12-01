//! Clearing the cache in the interface: what goes and where is asked first, only what Pounce made goes, and an agent that operates the interface, or
//! the command line, does not reach it without the right. The cache is one of the test's own, in a folder for temporary files.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::agent::Class;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const H: &str = "0123456789abcdef";
struct T {
    sh: Shell,
    hl: Headless,
    paint: pn_ui::render::Renderer,
    cache: PathBuf,
    made: PathBuf,
    /// What nobody but the person may remove.
    theirs: Vec<PathBuf>,
    _home: Home,
    _one: MutexGuard<'static, ()>,
}
fn put(p: PathBuf, n: usize) -> PathBuf {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, vec![7u8; n]).unwrap();
    p
}
impl T {
    fn new(lang: Lang) -> T {
        // one cache for the process
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("pounce-cache-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // SAFETY: no other thread of this process reads the environment at this moment (one test at a time).
        unsafe { std::env::set_var("POUNCE_HOME", root.canonicalize().unwrap()) };
        let home = Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        let cache = cache_dir();
        assert!(cache.starts_with(root.canonicalize().unwrap()), "{}", cache.display());
        let made = put(cache.join(format!("audio/{H}.f32")), 3_000_000);
        let theirs = ["film.mov".to_string(), "audio/take 1.wav".into(), "pictures/1.jpg".into(), format!("proxies/{H}-1080.mov")].map(|n| put(cache.join(n), 2_000_000)).into();
        let app = App::new(Engine::with(Document::new(Project::default())));
        app.engine.sound.set_silent();
        let sh = Shell::new(app);
        let hl = Headless::new(1728.0, 1117.0, 1.0);
        let mut t = T { sh, hl, paint: pn_ui::render::Renderer::new().unwrap(), cache, made, theirs, _home: home, _one: one };
        t.frames(4);
        t
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.hl.ui) {
                self.hl.event(e);
            }
            let T { sh, hl, .. } = self;
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.hl.ui, &mut self.paint);
        }
    }
    fn until(&mut self, what: &str, f: impl Fn(&T) -> bool) {
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_secs() < 60 {
            if f(self) {
                return;
            }
            self.frames(1);
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not happen; said: {:?}\n{}", self.said(), self.hl.dump());
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn button(&self, label: &str) -> Option<String> {
        self.hl.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button && !n.visible.is_empty()).map(|n| n.path.clone())
    }
    fn press(&mut self, label: &str) {
        let p = self.button(label).unwrap_or_else(|| panic!("no button {label}\n{}", self.hl.dump()));
        let T { sh, hl, .. } = self;
        hl.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    }
    fn whole(&self) -> bool {
        self.made.exists() && self.theirs.iter().all(|p| p.exists())
    }
    fn question(&self) -> Option<(String, String)> {
        self.sh.s.win.ask.front().map(|a| (a.title.clone(), a.body.clone()))
    }
    /// A call of somebody else while the window goes on; `during` looks at every frame.
    fn call(&mut self, actor: &'static str, tool: &'static str, a: Value, mut during: impl FnMut(&mut T)) -> std::result::Result<Value, String> {
        let app = self.sh.s.app.clone();
        let h = std::thread::spawn(move || app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}")));
        let t0 = std::time::Instant::now();
        while !h.is_finished() {
            assert!(t0.elapsed().as_secs() < 60, "no answer");
            self.frames(1);
            during(self);
            std::thread::sleep(Duration::from_millis(2));
        }
        h.join().unwrap()
    }
    fn window(&self) {
        *self.sh.s.app.ui.write() = Some(self.sh.host.clone());
        pn_views::agent::install(&self.sh.s.app, &self.sh.s.agent);
    }
}
impl Drop for T {
    fn drop(&mut self) {
        *self.sh.s.app.ui.write() = None;
        let _ = std::fs::remove_dir_all(&self.cache);
    }
}
fn is_there(p: &Path) -> bool {
    p.exists()
}
#[test]
fn it_is_asked_with_what_and_where() {
    for (lang, cancel, clear) in [(Lang::En, "Cancel", "Clear"), (Lang::Zh, "取消", "清除")] {
        let mut t = T::new(lang);
        t.hl.ui.run("cache.clear");
        t.until("the question", |t| t.question().is_some());
        let (title, body) = t.question().unwrap();
        assert!(title.contains(&*t.cache.to_string_lossy()), "{title}");
        // what Pounce made there and can make again; the proxy stays
        assert!(body.contains("3.0 MB") || body.contains("3 MB"), "{body}");
        assert!(body.contains("2.0 MB") || body.contains("2 MB"), "{body}");
        t.frames(3);
        assert!(t.whole());
        t.press(cancel);
        t.frames(20);
        assert!(t.whole() && t.question().is_none() && t.said().is_empty(), "{:?}", t.said());
        t.hl.ui.run("cache.clear");
        t.until("the question", |t| t.question().is_some());
        t.frames(3);
        t.press(clear);
        t.until("an answer", |t| !t.said().is_empty());
        assert!(!is_there(&t.made));
        assert!(t.theirs.iter().all(|p| is_there(p)));
        let said = t.said().join("");
        assert!(said.contains("MB") && said.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) == (lang == Lang::Zh), "{said}");
    }
}
/// A marker that belongs to another folder: nothing is asked, nothing goes, and it is said why.
#[test]
fn a_folder_that_is_not_known_to_be_its_own_is_left_alone() {
    for (lang, why) in [(Lang::En, "belongs to another folder"), (Lang::Zh, "属于另一个文件夹")] {
        let mut t = T::new(lang);
        set_cache_dir(Some(t.cache.join("../copied")));
        let own = cache_dir();
        let made = put(own.join(format!("audio/{H}.f32")), 10);
        std::fs::write(own.join(cache::MARKER), "app: app.pounce.editor\nfolder: 1-2.3\nplace: 0\n").unwrap();
        t.hl.ui.run("cache.clear");
        t.until("an answer", |t| !t.said().is_empty());
        set_cache_dir(None);
        assert!(t.question().is_none() && t.whole() && made.exists());
        let said = t.said().join("");
        assert!(said.contains(why) && said.contains(&*own.to_string_lossy()), "{said}");
    }
}
/// An agent that operates the interface, without the right: its command, the question that the person has open, and the command line.
#[test]
fn nobody_else_reaches_it() {
    let mut t = T::new(Lang::En);
    // without a window there is none
    for actor in ["agent:test", "cli"] {
        let e = t.call(actor, "command_run", json!({"id": "cache.clear"}), |_| {}).unwrap_err();
        assert!(e.contains("window"), "{e}");
    }
    t.window();
    // the person is asked with the size and the folder, and says no
    let (mut asked, cache) = (vec![], t.cache.to_string_lossy().into_owned());
    let e = t.call("agent:test", "command_run", json!({"id": "cache.clear"}), |t| {
        for q in t.sh.s.agent.waiting() {
            asked.push((q.class, q.what.clone()));
            // (operating the interface is agreed to)
            t.sh.s.agent.answer(q.id, q.class == Class::Interface, false);
        }
    });
    assert!(e.is_err(), "{e:?}");
    let q = asked.iter().find(|q| q.0 == Class::Files).expect("asked for files");
    assert!(q.1.contains(&cache) && q.1.contains("MB"), "{}", q.1);
    t.frames(20);
    assert!(t.whole() && t.question().is_none());
    // by its own command no question of the window appears; the right to operate the interface is not enough
    t.call("agent:test", "ui_control", json!({"op": "script", "value": "wait 0.01"}), |t| t.sh.s.agent.waiting().iter().for_each(|q| t.sh.s.agent.answer(q.id, true, true))).unwrap();
    std::thread::sleep(Duration::from_millis(450));
    t.frames(2);
    // the person has the question open, and an agent presses its button
    t.hl.ui.run("cache.clear");
    t.until("the question", |t| t.question().is_some());
    t.frames(3);
    let path = t.button("Clear").unwrap();
    let r = t.call("agent:test", "ui_control", json!({"op": "act", "gesture": "click", "path": path}), |t| assert!(t.sh.s.agent.waiting().is_empty()));
    let e = r.expect_err("an answer like a success");
    assert!(e.contains("by operating the interface"), "{e}");
    t.frames(20);
    assert!(t.whole());
    std::thread::sleep(Duration::from_millis(450));
    t.frames(2);
    // the command line
    t.sh.s.win.ask.clear();
    let e = t.call("cli", "command_run", json!({"id": "cache.clear"}), |_| {});
    t.frames(20);
    assert!(t.whole() && t.question().is_none(), "{e:?}");
    assert!(e.as_ref().is_err_and(|e| e.contains("command line")) || t.said().iter().any(|x| x.contains("command line")), "{e:?} {:?}", t.said());
}
/// The person agreed to what the agent's call asked: it runs, without a second question.
#[test]
fn an_agent_with_the_right_clears() {
    let mut t = T::new(Lang::En);
    t.window();
    t.call("agent:test", "command_run", json!({"id": "cache.clear"}), |t| t.sh.s.agent.waiting().iter().for_each(|q| t.sh.s.agent.answer(q.id, true, false))).unwrap();
    t.until("an answer", |t| !t.said().is_empty());
    assert!(t.question().is_none() && !is_there(&t.made), "{:?}", t.said());
    assert!(t.theirs.iter().all(|p| is_there(p)));
}
/// A place that was chosen before: the note says where old files may lie, in both languages, once.
#[test]
fn a_chosen_place_gets_a_note() {
    for (lang, word) in [(Lang::En, "does not touch them any more"), (Lang::Zh, "不再改动")] {
        let mut t = T::new(lang);
        let chosen = t.cache.join("../movies").join(format!("{lang:?}"));
        let old = put(chosen.join("audio/take.wav"), 10);
        set_cache_dir(Some(chosen.clone()));
        let own = cache_dir();
        assert_eq!(own, chosen.join(cache::FOLDER));
        for _ in 0..3 {
            pn_views::verbs::view::cache_note(&mut t.sh.s, &mut t.hl.ui);
            t.frames(1);
        }
        let said = t.said();
        assert!(said.len() == 1 && said[0].contains(word) && said[0].contains(&*own.to_string_lossy()) && said[0].contains(&*chosen.to_string_lossy()), "{said:?}");
        set_cache_dir(None);
        assert!(old.exists());
    }
}
