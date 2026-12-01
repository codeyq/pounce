//! ui-diagnostics in the window: everything that is going to be in the file is read first, and the file is what was read.
use pn_base::diag;
use pn_commands::diagnostics::SECTIONS;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn crash(home: &Path) {
    let dir = home.join("DiagnosticReports");
    std::fs::create_dir_all(&dir).unwrap();
    let head = json!({"timestamp": "2026-11-26 08:30:00.00 +0100", "app_version": "0.1.0"});
    let body = json!({"exception": {"type": "EXC_BAD_ACCESS", "signal": "SIGSEGV"}, "faultingThread": 0, "modelCode": "Mac16,5", "procPath": "/Users/anna/Pounce",
        "threads": [{"name": "pounce.render", "frames": [{"imageIndex": 0, "symbol": "pn_render::draw", "symbolLocation": 1}]}], "usedImages": [{"name": "pounce", "path": "/Users/anna/Pounce"}]});
    std::fs::write(dir.join("pounce-2026-11-26-083000.ips"), format!("{head}\n{body}")).unwrap();
}
impl Rig {
    fn new(name: &str, lang: Lang, prepare: impl FnOnce(&Path)) -> Rig {
        set_thread_lang(Some(lang));
        let home = pn_base::Home::new();
        prepare(home.path());
        let dir = std::env::temp_dir().join(format!("pounce-diag-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::new(Engine::new());
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Hochzeit Anna", "rate": "25"})).unwrap();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir: dir.canonicalize().unwrap(), home };
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.tree().dump()));
        self.settle();
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        for _ in 0..600 {
            if f(self) {
                return;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}: {}", self.h.tree().dump());
    }
    /// The popover with what was read.
    fn open(&mut self) {
        self.h.ui.run("app.diagnostics");
        self.until("read", |r| r.part("app").is_some());
        self.settle();
    }
    /// A row or a switch of the list.
    fn part(&self, id: &str) -> Option<String> {
        self.h
            .tree()
            .nodes
            .iter()
            .find(|n| n.path.starts_with("popup/parts/") && n.path.ends_with(&format!("/{id}")))
            .map(|n| n.path.clone())
    }
    #[track_caller]
    fn press(&mut self, id: &str) {
        let p = self.part(id).unwrap_or_else(|| panic!("{id}: {}", self.h.tree().dump()));
        self.run(&format!("click {p}"));
    }
    /// The lines of the text that is shown, as many as fit.
    fn text(&self) -> String {
        let mut v: Vec<_> =
            self.h.tree().nodes.iter().filter(|n| n.path.contains("popup") && n.role == Role::Text && n.path.contains("line")).collect();
        v.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
        v.iter().map(|n| n.label.as_str()).collect::<Vec<_>>().join("\n")
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}

#[test]
fn what_is_saved_was_read_before() {
    let mut r = Rig::new("save", Lang::Zh, crash);
    r.open();
    let d = r.h.tree().dump();
    assert!(d.contains("不会发送到任何地方"), "{d}");
    for s in SECTIONS {
        assert!(r.part(s).is_some(), "{s}: {d}");
    }
    // a report comes first, every part can be read
    assert!(r.text().contains("EXC_BAD_ACCESS") && r.text().contains("pn_render::draw"), "{}", r.text());
    r.press("system");
    assert!(r.text().contains("\"macos\"") && r.text().contains("\"memory_bytes\""), "{}", r.text());
    r.press("project");
    assert!(r.text().contains("\"timelines\": 1") && !r.text().contains("Hochzeit"), "{}", r.text());
    // without the log; saved to a place that the person chooses
    let f = r.dir.join("help.json");
    r.press("in.log");
    r.h.platform().save_answers.push_back(Some(f.clone()));
    r.run("click 存储文件…");
    r.until("saved", |r| r.said().last().is_some_and(|t| t.contains("诊断文件已存储：help.json")));
    let text = std::fs::read_to_string(&f).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 2 + SECTIONS.len() - 1, "{keys:?}");
    assert!(v["log"].is_null() && v["reports"][0]["exception"] == "EXC_BAD_ACCESS");
    for s in ["anna", "Anna", "Hochzeit", "/Users", &r.home.path().to_string_lossy()] {
        assert!(!text.contains(s), "{s}: {text}");
    }
    assert_eq!(std::fs::read_dir(&r.dir).unwrap().count(), 1, "one file and nothing else");
    // not saved: nothing happened
    r.h.platform().save_answers.push_back(None);
    let n = r.said().len();
    r.run("click 存储文件…");
    assert!(r.said().len() == n && std::fs::read_dir(&r.dir).unwrap().count() == 1);
    // where nothing can be written the reason is said
    let no = r.dir.join("no");
    std::fs::create_dir_all(&no).unwrap();
    std::fs::set_permissions(&no, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
    r.h.platform().save_answers.push_back(Some(no.join("x.json")));
    r.run("click 存储文件…");
    r.until("refused", |r| r.said().last().is_some_and(|t| t.contains("没有权限")));
    std::fs::set_permissions(&no, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}
/// Everything taken out of the file leaves nothing to save: it is said, nobody is asked for a place, and no file is made (it was one with everything once).
#[test]
fn a_file_of_no_part_is_not_saved() {
    let mut r = Rig::new("nothing", Lang::Zh, crash);
    r.open();
    for s in SECTIONS {
        assert!(!r.h.dump().contains("没有选择任何部分"), "{s}");
        r.press(&format!("in.{s}"));
    }
    assert!(r.h.dump().contains("没有选择任何部分"), "{}", r.h.dump());
    let f = r.dir.join("nothing.json");
    r.h.platform().save_answers.push_back(Some(f.clone()));
    let n = r.said().len();
    let p = r.h.tree().nodes.iter().find(|n| n.label == "存储文件…").unwrap_or_else(|| panic!("{}", r.h.dump())).rect.center();
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\nwait 0.3", p.x, p.y));
    assert!(!f.exists() && r.said().len() == n && r.h.platform().save_answers.len() == 1, "{:?}", r.said());
    // whoever asks for it by the command
    let b = pn_commands::diagnostics::bundle(&r.sh.s.app).id.clone();
    for actor in ["person", "agent:t", "cli"] {
        let a = serde_json::json!({"op": "save", "path": f, "bundle": b, "sections": []});
        let e = r.sh.s.app.call(&pn_commands::Ctx { actor, ..pn_commands::Ctx::none() }, "diagnostics", a).map(|o| o.json).unwrap_err();
        assert!(format!("{e:#}").contains("'sections' is an empty list") && !f.exists(), "{actor}: {e:#}");
    }
    // one part again: it can be saved, and holds that part alone
    r.press("in.app");
    r.run("click 存储文件…");
    r.until("saved", |r| r.said().last().is_some_and(|t| t.contains("诊断文件已存储")));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(v.as_object().unwrap().len(), 3, "{v}");
}
#[test]
fn every_line_of_the_file_can_be_seen_before() {
    let mut r = Rig::new("lines", Lang::En, |h| {
        crash(h);
        for i in 0..40 {
            pn_base::logw!("files", "{} steps of earlier sessions", i);
        }
    });
    r.open();
    let b = pn_commands::diagnostics::bundle(&r.sh.s.app);
    // the text of a part is that of the file: scrolled through, every line of it was on screen
    for s in ["app", "settings", "reports"] {
        r.press(s);
        let want = b.sections.iter().find(|x| x.id == s).unwrap().text();
        let mut seen = r.text();
        for _ in 0..80 {
            let n = r.h.tree().nodes.iter().find(|n| n.path.contains("line") && n.path.contains("popup")).map(|n| n.path.clone()).unwrap();
            r.run(&format!("scroll {n} 0 -200"));
            seen += "\n";
            seen += &r.text();
        }
        for l in want.lines().filter(|l| l.len() < 70 && !l.contains("uptime") && !l.contains("bytes")) {
            assert!(seen.lines().any(|x| x == l), "{s}: '{l}' was never shown");
        }
    }
}
#[test]
fn a_crash_is_said_once() {
    let mut r = Rig::new("crash", Lang::Zh, crash);
    assert!(r.said().is_empty(), "tests and headless windows look for nothing");
    // the application: at its first start after the crash
    let said = |r: &Rig| r.said().iter().filter(|t| *t == "上次 Pounce 意外退出").count();
    let mut again = |r: &mut Rig, persist: String| {
        let mut sh = Shell::new(App::new(Engine::new()));
        sh.s.real = true;
        r.sh = sh;
        // what the window kept is there before its first pass
        r.h.ui.persist = pn_ui::prelude::Persist::load(&persist);
        for _ in 0..120 {
            r.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        r.h.ui.persist.save()
    };
    let kept = again(&mut r, String::new());
    assert_eq!(said(&r), 1, "{:?}", r.said());
    // and not at the one after it
    again(&mut r, kept);
    assert_eq!(said(&r), 0, "{:?}", r.said());
    assert!(diag::system_report_dir().starts_with(r.home.path()));
}
#[test]
fn the_log_is_local_and_found() {
    let mut r = Rig::new("log", Lang::Zh, |_| pn_base::logw!("proof", "a line of the log {}", 42));
    let file = diag::log_dir().join("pounce.log");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.lines().any(|l| l.contains("WRN [proof] a line of the log 42")), "it is written to the file on this Mac");
    r.h.ui.run("app.log");
    r.settle();
    assert!(r.h.platform().log.iter().any(|l| l.contains("pounce.log")), "{:?}", r.h.platform().log);
}
