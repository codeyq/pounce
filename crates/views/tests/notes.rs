//! A damaged project in the window (I-5, G-85, G-86): what was repaired is said once, listed with the objects, and the project counts as changed
//! with the reason; a refused file says the object, the field and the reason, and leads to its older states.
use pn_base::{Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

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
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    /// A project "Trip" with two timelines of three clips, saved twice; the window shows an empty project.
    fn new(name: &str, lang: Lang) -> (Rig, PathBuf) {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-notes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.canonicalize().unwrap().join("Trip.pounce");
        let app = App::new(Engine::new());
        for t in ["Rough", "Main"] {
            call(&app, "timeline", json!({"op": "create", "name": t, "rate": "25"}));
            for _ in 0..3 {
                let g = json!({"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"});
                call(&app, "place", json!({"source": g, "mode": "append"}));
            }
        }
        app.engine.doc.save(Some(&file)).unwrap();
        call(&app, "marker", json!({"op": "add", "at": "1s", "name": "later"}));
        app.engine.doc.save(None).unwrap();
        call(&app, "project", json!({"op": "new", "name": "empty", "discard": true}));
        call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        app.engine.doc.save(Some(&dir.join("empty.pounce"))).unwrap();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir, _home };
        r.settle();
        (r, file)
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
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn until(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        for _ in 0..400 {
            if f(self) {
                return;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}: {}", self.h.tree().dump());
    }
    /// Opens a file; true when it is open.
    fn open(&mut self, f: &Path) -> bool {
        let (opened, said) = (self.sh.s.app.engine.doc.opened(), self.sh.s.notices.len());
        let Rig { sh, h, .. } = self;
        pn_views::verbs::document::open(&mut sh.s, &mut h.ui, f.to_path_buf());
        let now = |r: &Rig| r.sh.s.app.engine.doc.opened() > opened;
        self.until("open", |r| (now(r) || r.sh.s.notices.len() > said) && !r.sh.s.files.busy());
        self.settle();
        now(self)
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn toast(&self) -> String {
        self.said().pop().unwrap_or_default()
    }
    /// Rows of the list, as they read.
    fn rows(&self) -> Vec<String> {
        self.h.tree().nodes.iter().filter(|n| n.path.contains("popup") && n.path.contains("row")).map(|n| n.label.to_string()).collect()
    }
    fn seen(&self, text: &str) -> bool {
        self.h.tree().dump().contains(text)
    }
    /// Everything in the project's folder but the lock, which is a pulse.
    fn disk(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn all(d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    all(&p, out)
                } else if !p.to_string_lossy().ends_with(".lock") {
                    out.insert(p.clone(), std::fs::read(&p).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        all(&self.dir, &mut out);
        out
    }
    /// The file is refused; its newest older state opens in its place. The damaged bytes.
    fn open_older(&mut self, f: &Path) -> Vec<u8> {
        damage(f, "Main", 1, |c| c["speed"] = json!("fast"));
        let bad = std::fs::read(f).unwrap();
        assert!(!self.open(f));
        self.cmd("notes.refused");
        let opened = self.sh.s.app.engine.doc.opened();
        self.run("click 打开");
        self.until("opened", |r| r.sh.s.app.engine.doc.opened() > opened && r.sh.s.open && !r.sh.s.files.busy());
        self.settle();
        assert_eq!(self.sh.s.app.engine.doc.untouched(), Some(pn_model::Unsaved::Older));
        bad
    }
    fn change(&mut self) {
        call(&self.sh.s.app, "marker", json!({"op": "add", "at": "3s", "name": "mine"}));
        self.step();
    }
    fn locked(&self, on: bool) {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(if on { 0o555 } else { 0o755 });
        std::fs::set_permissions(&self.dir, mode).unwrap();
    }
    fn quits(&mut self) -> bool {
        let Rig { sh, h, .. } = self;
        pn_views::leave::may_quit(&mut sh.s, &mut h.ui)
    }
    fn has_quit(&mut self) -> bool {
        self.h.platform().log.iter().any(|l| l == "quit")
    }
    fn mended(&self) -> bool {
        self.sh.s.app.engine.doc.untouched() == Some(pn_model::Unsaved::Repaired)
    }
}
/// Changes a clip of a timeline in a file.
fn damage(f: &Path, timeline: &str, clip: usize, change: impl FnOnce(&mut Value)) -> Id {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    let q = v["sequences"].as_object().unwrap().iter().find(|q| q.1["name"] == timeline).unwrap().0.clone();
    let c = &mut v["sequences"][q.as_str()]["video"][0]["clips"][clip];
    let id = c["id"].as_u64().unwrap();
    change(c);
    std::fs::write(f, v.to_string()).unwrap();
    id
}

#[test]
fn a_damaged_project_opens_says_so_once_and_lists_it() {
    let (mut r, f) = Rig::new("list", Lang::Zh);
    damage(&f, "Main", 1, |c| c["speed"] = json!(0.0));
    let rough = damage(&f, "Rough", 2, |c| (c["name"], c["video"]) = (json!("沙丘"), json!({"rotation": 1e20})));
    assert!(r.open(&f));
    assert_eq!(r.toast(), "打开时修复了 2 处");
    r.run("click 查看");
    let rows = r.rows();
    assert_eq!(rows.len(), 2, "{rows:?}\n{}", r.h.tree().dump());
    assert!(rows.iter().any(|x| x.contains("速度原为 0，现为 100 %")), "{rows:?}");
    let dune = rows.iter().find(|x| x.starts_with("沙丘 · 旋转原为")).unwrap_or_else(|| panic!("{rows:?}")).clone();
    assert!(rows.iter().all(|x| !x.contains("clip") && !x.contains("track") && !x.contains("was")), "words, no addresses: {rows:?}");
    // the name leads to the object, on another timeline too, and the list stays for the next one
    r.run(&format!("click {dune}"));
    assert_eq!(r.sh.s.seq().unwrap().name, "Rough");
    assert_eq!(r.sh.s.subjects(), [Obj::Clip(rough)]);
    let t = r.sh.s.playback().position();
    assert!(t >= Time::from_secs(4.0) && t < Time::from_secs(6.0), "{t:?}");
    assert_eq!(r.rows().len(), 2, "the list is still there");
    // said once, whatever else happens
    for _ in 0..3 {
        r.cmd("edit.undo");
        r.cmd("edit.redo");
    }
    assert_eq!(r.said().iter().filter(|x| x.contains("修复")).count(), 1, "{:?}", r.said());
}
#[test]
fn a_repaired_project_is_unsaved_with_the_reason() {
    let (mut r, f) = Rig::new("unsaved", Lang::Zh);
    damage(&f, "Main", 0, |c| c["speed"] = json!(0.0));
    let bytes = std::fs::read(&f).unwrap();
    assert!(r.open(&f));
    assert!(r.mended() && r.sh.s.files.unsaved());
    let state = r.h.tree().find("top/unsaved").unwrap_or_else(|| panic!("{}", r.h.tree().dump())).clone();
    assert!(state.label == "已修复，尚未存储" && state.value.contains("修复了 1 处"), "{state:?}");
    r.run("click top/unsaved");
    assert!(r.seen("文件本身没有更改"), "{}", r.h.tree().dump());
    r.run("key escape");
    // the autosave leaves the file alone until somebody changes something
    let t = std::time::Instant::now();
    while t.elapsed() < Duration::from_millis(400) {
        assert_eq!(r.sh.s.files.tick(false, true, 0.05), None);
        r.step();
    }
    assert!(std::fs::read(&f).unwrap() == bytes && r.sh.s.files.unsaved(), "opening writes nothing");
    r.cmd("project.save");
    // saved, and nothing is being written any more (the restore point and the steps follow the save): the badge stays until then
    r.until("saved", |r| !r.sh.s.files.unsaved() && !r.sh.s.files.busy() && r.h.tree().find("top/unsaved").is_none());
    r.settle();
    assert!(!r.mended() && r.h.tree().find("top/unsaved").is_none());
    assert_eq!(std::fs::read(f.with_file_name(".Trip.pounce.saves/1.pounce")).unwrap(), bytes, "what it was is kept");
    // still to be read: the command, and the project's information
    r.cmd("notes.show");
    assert!(r.rows().len() == 1 && r.seen("修复已存储"), "{}", r.h.tree().dump());
    r.run("key escape");
    r.sh.s.click(Obj::Project, None);
    pn_views::layout::show(&mut r.h.ui, Page::Edit, pn_views::layout::PanelId::Inspector);
    r.settle();
    r.run("click edit/inspector/body/scroll/notes.show");
    assert_eq!(r.rows().len(), 1);
    r.run("key escape");
    // repaired and saved: opens without a word
    let n = r.said().len();
    assert!(r.open(&f));
    assert!(r.said().len() == n && !r.sh.s.files.unsaved(), "{:?}", r.said());
    r.cmd("notes.show");
    assert!(r.rows().is_empty());
}
#[test]
fn a_change_after_the_repair_is_saved_like_every_change() {
    let (mut r, f) = Rig::new("change", Lang::En);
    damage(&f, "Main", 0, |c| c["speed"] = json!(0.0));
    let bytes = std::fs::read(&f).unwrap();
    assert!(r.open(&f));
    assert_eq!(r.toast(), "One thing was repaired on opening");
    call(&r.sh.s.app, "marker", json!({"op": "add", "at": "3s", "name": "mine"}));
    assert!(!r.mended());
    r.step();
    r.run("click top/unsaved");
    let d = r.h.tree().dump();
    assert!(d.contains("The file itself is unchanged") && d.contains("Unsaved changes"), "both: {d}");
    r.run("click Show");
    assert!(r.rows().len() == 1 && r.seen("The file itself is unchanged"));
    r.run("key escape");
    r.until("saved", |r| {
        r.sh.s.files.tick(false, true, 0.05);
        !r.sh.s.files.unsaved()
    });
    assert_eq!(std::fs::read(f.with_file_name(".Trip.pounce.saves/1.pounce")).unwrap(), bytes);
    assert!(pn_model::serialize::load_project(&f).unwrap().foreign.notes.is_empty());
}
#[test]
fn leaving_a_repaired_project_saves_it_and_never_holds_one_up() {
    let (mut r, f) = Rig::new("leave", Lang::Zh);
    damage(&f, "Main", 0, |c| c["speed"] = json!(0.0));
    assert!(r.open(&f));
    let opened = r.sh.s.app.engine.doc.opened();
    r.run("key cmd+n");
    r.until("left", |r| r.sh.s.app.engine.doc.opened() > opened);
    r.settle();
    assert_eq!(r.toast(), "Trip 已存储");
    assert!(pn_model::serialize::load_project(&f).unwrap().foreign.notes.is_empty());
    // where nothing can be written nothing is asked either: the same repairs are made at the next opening
    damage(&f, "Main", 0, |c| c["speed"] = json!(0.0));
    assert!(r.open(&f));
    let backups = f.with_file_name(".Trip.pounce.saves");
    let folder = f.parent().unwrap();
    let mode = |m: u32| std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(m)).unwrap();
    mode(0o555);
    let opened = r.sh.s.app.engine.doc.opened();
    r.run("key cmd+n");
    r.until("left", |r| r.sh.s.app.engine.doc.opened() > opened || !r.sh.s.win.ask.is_empty());
    mode(0o755);
    assert!(r.sh.s.win.ask.is_empty() && r.sh.s.app.engine.doc.opened() > opened, "{:?}", r.said());
    assert!(backups.exists());
}
#[test]
fn what_has_no_effect_is_a_remark() {
    let (mut r, f) = Rig::new("remark", Lang::Zh);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["something_new"] = json!(1);
    std::fs::write(&f, v.to_string()).unwrap();
    assert!(r.open(&f));
    assert_eq!(r.toast(), "此项目有 1 条说明");
    assert!(!r.sh.s.files.unsaved() && !r.mended());
    r.run("click 查看");
    assert!(r.rows().len() == 1 && r.rows()[0].contains("此版本不认识"), "{:?}", r.rows());
}
/// Tracks that were cut out of a file are a loss that nobody sees by itself.
#[test]
fn tracks_that_are_not_there_are_said() {
    let (mut r, f) = Rig::new("gone", Lang::Zh);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["sequences"].as_object_mut().unwrap().values_mut().find(|q| q["name"] == "Main").unwrap().as_object_mut().unwrap().remove("video").unwrap();
    std::fs::write(&f, v.to_string()).unwrap();
    assert!(r.open(&f));
    assert_eq!(r.toast(), "打开时修复了 1 处");
    r.run("click 查看");
    assert!(r.rows().len() == 1 && r.rows()[0].contains("Main") && r.rows()[0].contains("画面轨道不在文件里"), "{:?}", r.rows());
    assert!(r.mended());
}
/// R-3: a name of a colour space that is not known is said, and what is shown in its place stands in the viewer.
#[test]
fn a_colour_space_that_is_not_known_is_a_remark_and_a_badge() {
    let (mut r, f) = Rig::new("colour", Lang::Zh);
    assert!(!r.seen("未知色彩空间"));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["color"]["output"] = json!("pq-2031");
    std::fs::write(&f, v.to_string()).unwrap();
    assert!(r.open(&f));
    assert_eq!(r.toast(), "此项目有 1 条说明");
    assert!(!r.sh.s.files.unsaved() && !r.mended());
    assert!(r.seen("未知色彩空间“pq-2031”：按 Rec.709 Gamma 2.4"), "{}", r.h.tree().dump());
    r.run("click 查看");
    assert!(r.rows().len() == 1 && r.rows()[0].contains("输出色彩空间“pq-2031”不认识，按 Rec.709 Gamma 2.4 显示"), "{:?}", r.rows());
    // a known one ends it
    call(&r.sh.s.app, "color_manage", json!({"op": "set", "values": {"output": "pq"}}));
    r.settle();
    assert!(!r.seen("未知色彩空间"));
}
#[test]
fn a_refused_file_says_what_and_leads_out() {
    let (mut r, f) = Rig::new("refused", Lang::Zh);
    damage(&f, "Main", 1, |c| (c["name"], c["speed"]) = (json!("山脊"), json!("fast")));
    let bad = std::fs::read(&f).unwrap();
    assert!(!r.open(&f), "what was open stays");
    assert_eq!(r.sh.s.app.project().name, "empty");
    assert_eq!(r.toast(), "无法打开 Trip.pounce：山脊 · 速度 · 应为数字，文件里是文字“fast”");
    r.run("click 更早的版本");
    assert!(r.rows().len() == 1 && r.rows()[0].starts_with("山脊 · 速度"), "{:?}", r.rows());
    let points = r.h.tree().nodes.iter().filter(|n| n.path.contains("point")).count();
    assert!(points >= 1, "{}", r.h.tree().dump());
    let opened = r.sh.s.app.engine.doc.opened();
    r.run("click 打开");
    r.until("opened", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
    r.settle();
    let p = r.sh.s.app.project();
    assert!(p.path == f.to_string_lossy() && p.sequences.len() == 2, "{}", p.path);
    assert!(r.sh.s.files.unsaved() && !r.mended() && std::fs::read(&f).unwrap() == bad);
    r.cmd("project.save");
    r.until("saved", |r| !r.sh.s.files.unsaved());
    assert_eq!(std::fs::read(f.with_file_name(".Trip.pounce.saves/1.pounce")).unwrap(), bad, "the refused file is kept");
    assert!(pn_model::serialize::load_project(&f).is_ok());
}
#[test]
fn a_refusal_is_told_while_no_project_is_open() {
    let (mut r, f) = Rig::new("start", Lang::En);
    let opened = r.sh.s.app.engine.doc.opened();
    r.cmd("project.close");
    r.until("closed", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.open);
    let text = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, &text[..text.len() / 2]).unwrap();
    assert!(!r.open(&f) && !r.sh.s.open);
    assert_eq!(r.toast(), "Trip.pounce cannot be opened: The file is not complete");
    r.run("click Older states");
    assert!(r.seen("The file is not complete") && r.h.tree().nodes.iter().any(|n| n.path.contains("point")), "{}", r.h.tree().dump());
    let opened = r.sh.s.app.engine.doc.opened();
    r.run("click Open");
    r.until("opened", |r| r.sh.s.app.engine.doc.opened() > opened && r.sh.s.open);
    r.cmd("project.save");
    r.until("saved", |r| !r.sh.s.files.unsaved());
    // nothing else there is of it: the reason all the same
    let alone = r.dir.join("alone.pounce");
    std::fs::write(&alone, "{").unwrap();
    assert!(!r.open(&alone));
    r.run("click Show");
    assert!(r.seen("no older states"), "{}", r.h.tree().dump());
}

/// Opening to look never writes over the place.
#[test]
fn an_older_version_is_written_when_it_is_changed() {
    let (mut r, f) = Rig::new("look", Lang::Zh);
    r.sh.s.files.journal = true;
    let bad = r.open_older(&f);
    let state = r.h.tree().find("top/unsaved").unwrap().clone();
    assert!(state.label == "更早的版本，尚未存储" && state.value == "从更早的版本打开", "{state:?}");
    r.run("click top/unsaved");
    assert!(r.seen("文件没有更改"), "{}", r.h.tree().dump());
    r.run("key escape");
    let before = r.disk();
    let journal = pn_commands::versions::home(&r.sh.s.app.project()).join("journal.pounce");
    let t = std::time::Instant::now();
    while t.elapsed() < Duration::from_millis(600) {
        assert_eq!(r.sh.s.files.tick(false, true, 0.05), None);
        r.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(r.disk() == before && !journal.exists() && r.sh.s.files.unsaved(), "not a byte");
    // taken back before its time has come, a change is none
    r.change();
    r.cmd("edit.undo");
    assert_eq!(r.sh.s.files.tick(false, true, 0.0), None);
    assert!(r.disk() == before);
    // changed, it is saved like every project
    r.change();
    r.until("saved", |r| {
        r.sh.s.files.tick(false, true, 0.05);
        !r.sh.s.files.unsaved() && !r.sh.s.files.busy()
    });
    r.settle();
    assert_eq!(std::fs::read(f.with_file_name(".Trip.pounce.saves/1.pounce")).unwrap(), bad, "the damaged file is in the backups");
    assert!(pn_model::serialize::load_project(&f).is_ok() && r.h.tree().find("top/unsaved").is_none());
}
#[test]
fn an_older_version_that_was_only_looked_at_is_left_without_a_trace() {
    let (mut r, f) = Rig::new("trace", Lang::Zh);
    r.open_older(&f);
    let before = r.disk();
    let opened = r.sh.s.app.engine.doc.opened();
    for end in ["escape", "不存储"] {
        r.run("key cmd+n");
        let a = r.sh.s.win.ask.front().expect("asked");
        assert!(a.body == "从更早的版本打开，文件没有更改" && a.safe == "存储为…" && a.proceed == "不存储", "{} {}", a.body, a.safe);
        match end {
            "escape" => {
                r.run("key escape");
                assert!(r.sh.s.win.ask.is_empty() && r.sh.s.app.engine.doc.opened() == opened);
            }
            _ => r.run("click 不存储"),
        }
    }
    r.until("left", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
    assert!(r.disk() == before, "not a byte");
    // or it goes to a place of its own
    r.open_older(&f);
    let mut before = r.disk();
    let (opened, to) = (r.sh.s.app.engine.doc.opened(), r.dir.join("Older.pounce"));
    r.h.platform().save_answers.push_back(Some(to.clone()));
    r.run("key cmd+n");
    r.run("key enter");
    r.until("saved and left", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
    before.insert(to.clone(), std::fs::read(&to).unwrap());
    assert!(r.disk() == before && pn_model::serialize::load_project(&to).unwrap().sequences.len() == 2);
}
#[test]
fn quitting_an_older_version_writes_nothing() {
    let (mut r, f) = Rig::new("quit-older", Lang::Zh);
    r.open_older(&f);
    let before = r.disk();
    assert!(!r.quits(), "it asks");
    r.settle();
    assert!(r.sh.s.win.ask.front().is_some_and(|a| a.body.contains("更早的版本")) && !r.has_quit());
    r.run("click 不存储");
    r.until("quit", |r| r.has_quit());
    // the last call of the system
    r.sh.s.real = true;
    let Rig { sh, h, .. } = &mut r;
    assert!(sh.s.prefs.autosave);
    sh.quit(&mut h.ui);
    assert!(r.disk() == before, "not a byte");
}
/// A volume that is gone and does not say so: whoever asks it waits for ever. Quitting does not.
#[test]
fn quitting_waits_no_longer_than_a_write_takes() {
    let (mut r, f) = Rig::new("quit-gone", Lang::Zh);
    assert!(r.open(&f));
    r.change();
    let lock = f.with_file_name(".Trip.pounce.lock");
    let _ = std::fs::remove_file(&lock);
    assert!(std::process::Command::new("/usr/bin/mkfifo").arg(&lock).status().unwrap().success());
    r.sh.s.win.leave.limit = Some(Duration::ZERO);
    assert!(!r.quits(), "it is written first");
    r.until("quit", |r| r.has_quit());
    assert!(r.sh.s.files.busy(), "nothing has answered");
    // who reads it is let go of (and nobody waits for a reader that there is not)
    let _ = std::fs::OpenOptions::new().read(true).write(true).open(&lock);
}
#[test]
fn quitting_with_a_write_error() {
    // nothing but repairs: the same ones are made at the next opening, so nobody is held up
    let (mut r, f) = Rig::new("quit-repaired", Lang::Zh);
    damage(&f, "Main", 0, |c| c["speed"] = json!(0.0));
    assert!(r.open(&f) && r.mended());
    let before = r.disk();
    r.locked(true);
    assert!(!r.quits(), "it is written first");
    r.until("quit", |r| r.has_quit() || !r.sh.s.win.ask.is_empty());
    let asked = r.sh.s.win.ask.len();
    r.locked(false);
    assert!(asked == 0 && r.has_quit() && r.disk() == before, "{:?}", r.said());
    // what somebody changed is not left behind
    let (mut r, f) = Rig::new("quit-changed", Lang::Zh);
    damage(&f, "Main", 0, |c| c["speed"] = json!(0.0));
    assert!(r.open(&f));
    r.change();
    let before = r.disk();
    r.locked(true);
    assert!(!r.quits());
    r.until("refused", |r| r.sh.s.files.error().is_some());
    r.settle();
    assert!(!r.has_quit(), "held");
    // asked the second time: another place, or not at all
    assert!(!r.quits());
    r.settle();
    assert!(r.sh.s.win.ask.front().is_some_and(|a| a.body.contains("无法写入")), "{:?}", r.sh.s.win.ask.front().map(|a| a.body.clone()));
    r.run("click 不存储");
    r.until("quit", |r| r.has_quit());
    r.locked(false);
    assert!(r.disk() == before);
    // and where it can be written it is
    let (mut r, f) = Rig::new("quit-saved", Lang::Zh);
    damage(&f, "Main", 0, |c| c["speed"] = json!(0.0));
    assert!(r.open(&f));
    assert!(!r.quits());
    r.until("quit", |r| r.has_quit());
    assert!(pn_model::serialize::load_project(&f).unwrap().foreign.notes.is_empty());
}

// ------------------------------------------------------------------ documents of other applications
/// Three clips without their recording, an audition of which one is read, an effect that nobody knows.
fn document(dir: &Path) -> PathBuf {
    let lost = |i: u32| format!("<asset-clip ref=\"gone\" name=\"shot {i}\" offset=\"{i}s\" duration=\"1s\"/>");
    let title = |at: u32, name: &str| format!("<title offset=\"{at}s\" duration=\"1s\" name=\"{name}\"/>");
    let spine = format!("{}{}{}{}<audition offset=\"4s\">{}{}</audition>", title(0, "one"), lost(1), lost(2), lost(3), title(4, "kept"), title(4, "other"));
    let text = format!("<?xml version=\"1.0\"?><fcpxml version=\"1.10\"><resources><format id=\"f\" frameDuration=\"1/25s\" width=\"64\" height=\"64\"/></resources><project name=\"P\"><sequence format=\"f\" duration=\"5s\"><spine>{spine}</spine></sequence></project></fcpxml>");
    let f = dir.join("Cut.fcpxml");
    std::fs::write(&f, text).unwrap();
    f
}
fn import(r: &mut Rig, f: &Path) {
    let n = r.sh.s.app.project().sequences.len();
    let said = r.said().len();
    let Rig { sh, h, .. } = r;
    pn_views::verbs::media::import(&mut sh.s, &mut h.ui, vec![f.to_string_lossy().into_owned()], 0);
    r.until("the timeline is there", |r| r.sh.s.app.project().sequences.len() > n);
    for _ in 0..40 {
        r.step();
        if r.said().len() > said {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    r.settle();
}
#[test]
fn what_an_import_leaves_out_is_said_and_listed() {
    for (lang, toast, show, lost, other) in [
        (Lang::En, "Cut.fcpxml: 4 differences from the file", "Show", "Left out · a clip whose asset is missing", "Left out · alternatives of an audition"),
        (Lang::Zh, "Cut.fcpxml：与文件有 4 处不同", "查看", "未导入 · 找不到素材的片段", "未导入 · 试演片段的其他选择"),
    ] {
        let (mut r, _) = Rig::new(&format!("import{}", lang as u8), lang);
        let f = document(&r.dir);
        import(&mut r, &f);
        assert_eq!(r.toast(), toast);
        r.run(&format!("click {show}"));
        let rows = r.rows();
        assert!(rows.len() == 2 && rows.contains(&lost.to_string()) && rows.contains(&other.to_string()), "{rows:?}\n{}", r.h.tree().dump());
        // how often, and where first
        assert!(r.seen("3×") && r.seen("shot 1"), "{}", r.h.tree().dump());
        r.run("key escape");
        // again whenever it is wanted, until the next one
        r.cmd("notes.read");
        assert_eq!(r.rows().len(), 2);
    }
    set_thread_lang(None);
}
/// What is read as it is is not spoken of.
#[test]
fn an_import_that_is_whole_says_nothing() {
    let (mut r, _) = Rig::new("whole", Lang::En);
    let f = document(&r.dir);
    let text = std::fs::read_to_string(&f).unwrap();
    let whole = text.split("<asset-clip").next().unwrap().to_string() + "</spine></sequence></project></fcpxml>";
    std::fs::write(&f, whole).unwrap();
    let n = r.said().len();
    import(&mut r, &f);
    assert_eq!(r.said().len(), n, "{:?}", r.said());
}
/// The timeline as a list that knows cuts alone: three generators, two effects (one of them hides what is under it) and a fade.
#[test]
fn what_an_export_leaves_out_is_said_and_listed() {
    for (lang, toast, show, effects, about) in [
        (Lang::En, "Main.edl: 6 differences from the timeline", "Show", "Left out · video effects", "The timeline itself is unchanged."),
        (Lang::Zh, "Main.edl：与时间线有 6 处不同", "查看", "未写出 · 视频效果", "时间线本身没有更改。"),
    ] {
        let (mut r, f) = Rig::new(&format!("export{}", lang as u8), lang);
        assert!(r.open(&f));
        let q = r.sh.s.app.project().sequences.values().find(|q| q.name == "Main").unwrap().clone();
        call(&r.sh.s.app, "timeline", json!({"op": "activate", "timeline": format!("timeline:{}", q.id)}));
        let clip = format!("clip:{}", q.video[0].clips[0].id);
        let path = r.dir.join("Main.edl");
        let mut save = |r: &mut Rig, n: usize| {
            let _ = std::fs::remove_file(&path);
            r.h.platform().save_answers.push_back(Some(path.clone()));
            r.h.ui.run("timeline.save");
            r.until("the file", |r| path.is_file() && (n == 0 || r.said().len() >= n));
            r.settle();
        };
        call(&r.sh.s.app, "fx", json!({"op": "add", "clips": [clip], "type": "gaussian_blur"}));
        call(&r.sh.s.app, "fx", json!({"op": "add", "clips": [clip], "type": "sharpen"}));
        call(&r.sh.s.app, "fade", json!({"op": "set", "clips": [clip], "in": "5f"}));
        let n = r.said().len() + 1;
        save(&mut r, n);
        r.run(&format!("click {show}"));
        let rows = r.rows();
        assert_eq!(r.toast(), toast, "{:?} {rows:?}", r.said());
        assert!(rows.len() == 4 && rows.contains(&effects.to_string()) && r.seen("3×") && r.seen(about), "{rows:?}\n{}", r.h.tree().dump());
        r.run("key escape");
        r.cmd("notes.read");
        assert_eq!(r.rows().len(), 4);
    }
    set_thread_lang(None);
}
/// A LUT and a CDL of a grade say it too; a list that has everything says nothing.
#[test]
fn what_a_grade_as_a_file_leaves_out_is_said() {
    let (mut r, f) = Rig::new("gradefile", Lang::En);
    assert!(r.open(&f));
    let q = r.sh.s.app.project().active().unwrap().clone();
    let clip = q.video[0].clips[0].id;
    call(&r.sh.s.app, "grade", json!({"op": "cdl_set", "clips": [format!("clip:{clip}")], "slope": [1.1, 1.0, 1.0], "offset": [0.0, 0.0, 0.0], "power": [1.0, 1.0, 1.0], "sat": 1.0}));
    let o = call(&r.sh.s.app, "grade", json!({"op": "get", "clips": [format!("clip:{clip}")]}));
    let node = format!("node:{clip}/{}", o["grades"][0]["nodes"][0]["id"]);
    r.sh.s.page = Page::Color;
    r.sh.s.click(Obj::Clip(clip), None);
    r.settle();
    let path = r.dir.join("a.cdl");
    r.h.platform().save_answers.push_back(Some(path.clone()));
    r.cmd("grade.saveCdl");
    r.until("the file", |_| path.is_file());
    r.settle();
    assert!(r.toast().contains("a.cdl") && !r.toast().contains("differences"), "{:?}", r.said());
    call(&r.sh.s.app, "param_set", json!({"target": node, "values": {"exposure": 0.5, "contrast": 1.2}}));
    r.settle();
    std::fs::remove_file(&path).unwrap();
    r.h.platform().save_answers.push_back(Some(path.clone()));
    r.cmd("grade.saveCdl");
    r.until("the file", |_| path.is_file());
    r.settle();
    assert_eq!(r.toast(), "a.cdl: 2 differences from the grade");
    r.run("click Show");
    assert!(r.rows().iter().any(|x| x == "Left out · grading control 'Exposure'"), "{:?}", r.rows());
}
/// A bin of another project: what stays there is said as it is of other files.
#[test]
fn what_a_bin_leaves_behind_is_said() {
    for (lang, toast, show, row) in [
        (Lang::En, "Day.pouncebin: one difference from the file", "Show", "Left out · its colour settings (those of this project apply)"),
        (Lang::Zh, "Day.pouncebin：与文件有 1 处不同", "查看", "未导入 · 其色彩设置（使用本项目的设置）"),
    ] {
        let (mut r, f) = Rig::new(&format!("bin{}", lang as u8), lang);
        assert!(r.open(&f));
        let path = r.dir.join("Day.pouncebin");
        call(&r.sh.s.app, "media_set", json!({"op": "bin_create", "name": "Day"}));
        call(&r.sh.s.app, "bin_file", json!({"op": "export", "bin": "Day", "path": path}));
        r.settle();
        let n = r.said().len();
        for other in [false, true] {
            if other {
                call(&r.sh.s.app, "color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
                r.settle();
            }
            let bins = r.sh.s.app.project().bins.len();
            let Rig { sh, h, .. } = &mut r;
            pn_views::verbs::media::import(&mut sh.s, &mut h.ui, vec![path.to_string_lossy().into_owned()], 0);
            r.until("the bin", |r| r.sh.s.app.project().bins.len() > bins && (!other || r.said().len() > n));
            r.settle();
            if !other {
                assert_eq!(r.said().len(), n, "{:?}", r.said());
            }
        }
        assert_eq!(r.toast(), toast, "{:?}", r.said());
        r.run(&format!("click {show}"));
        assert_eq!(r.rows(), [row]);
    }
    set_thread_lang(None);
}
/// S7 of V-6, round 8: a folder that was copied with its media works with its own copy of them. Said once, with the names, and nothing is changed.
#[test]
fn media_of_a_copied_folder_is_said_once() {
    for (lang, row, other) in [(Lang::En, "Media taken from beside the project", "another recording of that name lies beside"), (Lang::Zh, "1 个媒体取自项目旁边", "项目旁边的同名文件是另一段素材")] {
        let (mut r, _) = Rig::new(&format!("copied-{lang:?}"), lang);
        let d = r.dir.canonicalize().unwrap();
        let wav = |p: &Path, level: f32| pn_media::write_wav(p, 48000, 1, 16, &(0..48000).map(|i| (i as f32 * 0.06).sin() * level).collect::<Vec<_>>()).unwrap();
        for x in ["a", "b"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        wav(&d.join("a/one.wav"), 0.5);
        wav(&d.join("a/two.wav"), 0.25);
        let app = r.sh.s.app.clone();
        call(&app, "project", json!({"op": "new", "name": "Trip", "discard": true}));
        call(&app, "media_import", json!({"paths": [d.join("a/one.wav"), d.join("a/two.wav")]}));
        app.engine.doc.save(Some(&d.join("a/Trip.pounce"))).unwrap();
        for f in ["one.wav", "Trip.pounce"] {
            std::fs::copy(d.join("a").join(f), d.join("b").join(f)).unwrap();
        }
        wav(&d.join("b/two.wav"), 0.1);
        let before = r.said().len();
        assert!(r.open(&d.join("b/Trip.pounce")));
        let toasts: Vec<String> = r.said()[before..].to_vec();
        assert_eq!(toasts.len(), 1, "{toasts:?}");
        assert!(r.sh.s.f.p.media.values().any(|m| Path::new(&m.path) == d.join("b/one.wav")) && !app.engine.doc.dirty());
        r.cmd("notes.show");
        let rows = r.rows().join("\n");
        assert!(rows.contains(row) && rows.contains("one.wav") && rows.contains(other) && rows.contains("two.wav"), "{rows}");
        assert!(lang == Lang::En || !rows.contains("media"), "{rows}");
        r.run("key escape");
        // not again with every change, and not in its old folder
        let before = r.said().len();
        call(&app, "timeline", json!({"op": "create", "name": "x", "rate": "25"}));
        r.settle();
        assert_eq!(r.said()[before..].iter().filter(|t| toasts.contains(t)).count(), 0, "{:?}", r.said());
        app.engine.doc.save(None).unwrap();
        let before = r.said().len();
        assert!(r.open(&d.join("a/Trip.pounce")));
        assert_eq!(r.said()[before..].iter().filter(|t| toasts.contains(t)).count(), 0, "{:?}", r.said());
    }
}
