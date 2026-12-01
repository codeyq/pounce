//! Cases of the third interaction review as scripts, by their numbers.
use pn_base::{FrameRate, Id};
use pn_commands::versions::{self, Point};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{MediaItem, VideoStream};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::layout::{self, PanelId};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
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
    /// Three clips of a recording of 10 s on a timeline of 25 fps, saved as Trip.pounce.
    fn new(name: &str, lang: Lang) -> (Rig, PathBuf) {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-i3-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = App::new(Engine::new());
        let m = app
            .engine
            .doc
            .edit("media", "", |p| {
                let mut m = MediaItem { name: "C0001.MP4".into(), ..Default::default() };
                let rate = FrameRate::new(25, 1);
                m.info.video = vec![VideoStream {
                    codec: "hevc".into(),
                    rate,
                    width: 1920,
                    height: 1080,
                    frames: 250,
                    duration: rate.from_frame(250),
                    ..Default::default()
                }];
                m.info.duration = rate.from_frame(250);
                Ok(p.add_media(m))
            })
            .unwrap();
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..3 {
            call(&app, "place", json!({"source": format!("media:{m}"), "mode": "append"}));
        }
        let file = dir.join("Trip.pounce");
        app.engine.doc.save(Some(&file)).unwrap();
        (Rig::of(app, dir, _home), file)
    }
    fn of(app: std::sync::Arc<App>, dir: PathBuf, _home: pn_base::Home) -> Rig {
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir, _home };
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
    /// Lines one after the other, with nothing between them.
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
        panic!("{what}: {:?}\n{}", self.said(), self.h.tree().dump());
    }
    fn clips(&self) -> Vec<Id> {
        self.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.id).collect()
    }
    /// Speed in percent.
    fn speed(&self, i: usize) -> f64 {
        let v = self.clips();
        (self.sh.s.seq().unwrap().clip(v[i]).unwrap().speed * 1000.0).round() / 10.0
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn toast(&self) -> String {
        self.said().pop().unwrap_or_default()
    }
    /// Messages on screen.
    fn toasts(&self) -> Vec<String> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::Toast).map(|n| n.label.clone()).collect()
    }
    fn seen(&self, text: &str) -> bool {
        self.h.tree().dump().contains(text)
    }
    fn hint(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_else(|| self.h.ui.hint().to_string())
    }
    fn change(&mut self) {
        call(&self.sh.s.app, "marker", json!({"op": "add", "at": "3s", "name": "mine"}));
        self.settle();
    }
    fn locked(&self, on: bool) {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(if on { 0o555 } else { 0o755 });
        std::fs::set_permissions(&self.dir, mode).unwrap();
    }
    /// A restore point of the project with something wrong in its first clip.
    fn point(&self, name: &str, change: impl FnOnce(&mut Value)) -> Point {
        let mut v: Value = serde_json::from_str(&pn_model::serialize::project_bytes(&self.sh.s.app.project(), None).unwrap()).unwrap();
        change(&mut v);
        // among its backups, where its versions are
        let p = self.sh.s.app.project();
        let dir = pn_model::serialize::saves_of(std::path::Path::new(&p.path));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, v.to_string()).unwrap();
        Point { id: "backup:1".into(), at: versions::modified(&path).unwrap(), bytes: 1, path }
    }
    fn restore(&mut self, p: &Point) {
        let Rig { sh, h, .. } = self;
        pn_views::notes::restore(&mut sh.s, &mut h.ui, p, true);
        self.settle();
    }
}
fn clip(v: &mut Value) -> &mut Value {
    let q = v["sequences"].as_object().unwrap().keys().next().unwrap().clone();
    &mut v["sequences"][q.as_str()]["video"][0]["clips"][0]
}

#[test]
fn p5_the_speed_key_takes_what_is_typed() {
    let (mut r, _) = Rig::new("speed", Lang::Zh);
    let v = r.clips();
    let pick = |r: &mut Rig, i: usize| {
        r.sh.s.click(Obj::Clip(v[i]), None);
        r.settle();
    };
    // nothing between the key and the digits
    pick(&mut r, 0);
    r.run("key cmd+r\ntype 50\nkey enter");
    assert_eq!(r.speed(0), 50.0, "{} {:?}", r.hint(), r.said());
    assert!(!r.hint().contains("没有可做的"), "{}", r.hint());
    // again, although it is the subject already
    r.run("key cmd+r\ntype 80\nkey enter");
    assert_eq!(r.speed(0), 80.0);
    // Esc leaves it
    r.run("key cmd+r\ntype 20\nkey escape");
    assert_eq!(r.speed(0), 80.0);
    // another tab, a search, a closed section, a hidden Inspector
    pick(&mut r, 1);
    r.run("click edit/inspector/tabs/nodes");
    r.run("key cmd+r\ntype 50\nkey enter");
    assert_eq!(r.speed(1), 50.0, "{}", r.h.tree().dump());
    r.run("click edit/inspector/tools/inspector.modified");
    r.run("key cmd+r\ntype 60\nkey enter");
    assert_eq!(r.speed(1), 60.0);
    r.h.ui.persist.set_bool("section/clip/speed", false);
    r.settle();
    r.run("key cmd+r\ntype 70\nkey enter");
    assert_eq!(r.speed(1), 70.0, "{}", r.h.tree().dump());
    layout::hide(&mut r.h.ui, Page::Edit, PanelId::Inspector);
    r.settle();
    r.run("key cmd+r\ntype 75\nkey enter");
    assert_eq!(r.speed(1), 75.0);
    // pages whose Inspector does not show a clip's speed
    for (p, n) in [(Page::Color, 40.0), (Page::Audio, 30.0)] {
        r.cmd(&format!("page.{}", p.id()));
        pick(&mut r, 2);
        r.run(&format!("key cmd+r\ntype {n}\nkey enter"));
        assert_eq!(r.speed(2), n, "{p:?} {}", r.hint());
    }
    // what cannot have one says why
    r.cmd("page.edit");
    r.sh.s.sel.clear();
    call(&r.sh.s.app, "edit", json!({"op": "delete", "clips": "all"}));
    r.settle();
    r.run("key cmd+r");
    assert!(!r.hint().is_empty() && r.h.ui.cmds.reason("clip.speed").is_some());
}
#[test]
fn p6_what_is_said_of_repairs_is_true() {
    let (mut r, f) = Rig::new("restore", Lang::Zh);
    let bytes = std::fs::read(&f).unwrap();
    let p = r.point("old.pounce", |v| clip(v)["speed"] = json!(0.0));
    r.restore(&p);
    assert_eq!(r.toasts(), ["打开时修复了 1 处"]);
    r.cmd("notes.show");
    assert!(r.seen("修复还没有写入文件") && !r.seen("修复已存储") && r.sh.s.files.unsaved(), "{}", r.h.tree().dump());
    assert_eq!(std::fs::read(&f).unwrap(), bytes);
    r.run("key escape");
    // taken back, it is not said any more
    r.cmd("edit.undo");
    assert!(!r.toasts().iter().any(|t| t.contains("修复")), "{:?}", r.toasts());
    r.cmd("edit.redo");
    r.cmd("project.save");
    r.until("saved", |r| !r.sh.s.files.unsaved());
    r.cmd("notes.show");
    assert!(r.seen("修复已存储"));
}
#[test]
fn p10_a_version_that_cannot_be_restored_says_why() {
    let (mut r, _) = Rig::new("point", Lang::Zh);
    let steps = r.sh.s.app.engine.doc.history().len();
    let p = r.point("rate.pounce", |v| {
        let q = v["sequences"].as_object().unwrap().keys().next().unwrap().clone();
        v["sequences"][q.as_str()]["rate"] = json!("777/1")
    });
    let when = pn_base::sys::local_time(p.at as i64);
    r.restore(&p);
    assert!(r.toast().starts_with(&format!("{when} 的版本无法恢复：Main · 帧率为")) && r.toast().contains("请换一个版本"), "{}", r.toast());
    let p = r.point("type.pounce", |v| clip(v)["speed"] = json!("fast"));
    r.restore(&p);
    assert!(r.toast().contains("C0001.MP4 · 速度 · 应为数字"), "{}", r.toast());
    let p = r.point("cut.pounce", |_| {});
    let text = std::fs::read_to_string(&p.path).unwrap();
    std::fs::write(&p.path, &text[..text.len() / 2]).unwrap();
    r.restore(&p);
    assert!(r.toast().contains("文件不完整"), "{}", r.toast());
    let p = r.point("newer.pounce", |v| v["version"] = json!(9));
    r.restore(&p);
    assert!(r.toast().contains("由较新版本创建"), "{}", r.toast());
    assert_eq!(r.sh.s.app.engine.doc.history().len(), steps, "nothing was done");
    set_thread_lang(Some(Lang::En));
    let p = r.point("type.pounce", |v| clip(v)["speed"] = json!("fast"));
    r.restore(&p);
    assert!(r.toast().contains("cannot be restored: C0001.MP4 · Speed · text “fast” instead of a number"), "{}", r.toast());
}
#[test]
fn p12_removing_a_look_is_undone() {
    let (mut r, _) = Rig::new("look", Lang::Zh);
    let look = |name: &str| Obj::Lut(format!("builtin:{name}").into());
    let hidden = |name: &str| pn_engine::library::shelf().item(&format!("lut:builtin:{name}")).is_some_and(|i| i.hidden);
    let remove = |r: &mut Rig, name: &'static str| {
        let n = r.said().len();
        r.sh.s.click(look(name), None);
        r.settle();
        r.cmd("object.remove");
        r.until("removed", |r| r.said().len() > n);
        assert!(hidden(name));
    };
    r.cmd("page.edit");
    remove(&mut r, "teal_orange");
    assert!(r.toasts().iter().any(|t| t.contains("已移出风格库")), "{:?}", r.toasts());
    let steps = r.sh.s.app.engine.doc.history().len();
    r.run("key cmd+z");
    assert!(!hidden("teal_orange"), "⌘Z takes it back: {} {:?}", r.hint(), r.said());
    assert_eq!(r.sh.s.app.engine.doc.history().len(), steps);
    r.run("key shift+cmd+z");
    assert!(hidden("teal_orange"), "and ⇧⌘Z makes it again");
    // in the order in which things were done
    r.change();
    remove(&mut r, "bleach_bypass");
    r.change();
    let markers = |r: &Rig| r.sh.s.seq().unwrap().markers.len();
    assert_eq!(markers(&r), 2);
    r.run("key cmd+z");
    assert_eq!((markers(&r), hidden("bleach_bypass")), (1, true));
    r.run("key cmd+z");
    assert_eq!((markers(&r), hidden("bleach_bypass"), hidden("teal_orange")), (1, false, true));
    r.run("key cmd+z");
    assert_eq!((markers(&r), hidden("teal_orange")), (0, true));
    r.run("key cmd+z");
    assert_eq!((markers(&r), hidden("teal_orange")), (0, false));
    // the toast does it, too, whatever was done since
    remove(&mut r, "teal_orange");
    r.change();
    r.cmd("library.undo");
    assert!(!hidden("teal_orange") && markers(&r) == 1);
}
#[test]
fn s6_names_instead_of_identifiers() {
    let (mut r, _) = Rig::new("names", Lang::Zh);
    let v = r.clips();
    // a point of an outline
    r.cmd("page.color");
    r.sh.s.click(Obj::Clip(v[0]), None);
    r.settle();
    r.cmd("window.add");
    let o = call(&r.sh.s.app, "grade_node", json!({"op": "window_add", "clip": format!("clip:{}", v[0]), "shape": "polygon"}));
    r.settle();
    let g = r.sh.s.seq().unwrap().clip(v[0]).unwrap().grade.clone().unwrap_or_else(|| panic!("{o}"));
    let w = g.nodes.iter().flat_map(|n| &n.windows).next().unwrap().id;
    r.sh.s.set_sub(Obj::Point(format!("window:{w}").into(), 1));
    r.settle();
    let d = r.h.tree().dump();
    assert!(!d.contains("WINDOW:"), "{d}");
    // a look while it is renamed; a copy of it
    r.cmd("page.edit");
    r.run("click edit/browser/tabs/looks");
    r.sh.s.click(Obj::Lut("builtin:teal_orange".into()), None);
    r.settle();
    r.cmd("object.edit");
    assert!(r.hint() != "name", "{}", r.hint());
    r.run("key escape");
    r.cmd("object.copy");
    r.cmd("object.paste");
    r.until("copied", |r| matches!(r.sh.s.sel.iter().next(), Some(Obj::Lut(p)) if !p.starts_with("builtin:")));
    let o = r.sh.s.sel.iter().next().unwrap().clone();
    assert!(r.sh.s.name(&o).contains("青橙"), "{}", r.sh.s.name(&o));
}
#[test]
fn s8_reasons_of_the_system_in_chinese() {
    let (mut r, f) = Rig::new("reason", Lang::Zh);
    r.change();
    r.locked(true);
    r.cmd("project.save");
    r.until("failed", |r| r.sh.s.files.error().is_some());
    r.settle();
    let banner = r.h.tree().find("project/banner").unwrap_or_else(|| panic!("{}", r.h.tree().dump())).label.clone();
    assert_eq!(banner, format!("无法存储到 {}：没有权限", f.display()));
    // 9: what helps is the first choice, and the question stays until something is chosen
    let opened = r.sh.s.app.engine.doc.opened();
    r.run("key cmd+n");
    let a = r.sh.s.win.ask.front().expect("asked");
    assert!(a.safe == "存储为…" && a.body == format!("无法写入 {}：没有权限", f.display()), "{} {}", a.safe, a.body);
    r.run("key escape");
    assert_eq!(r.sh.s.app.engine.doc.opened(), opened);
    // back at its file there is nothing to write
    r.cmd("edit.undo");
    assert!(!r.sh.s.files.unsaved() && r.h.tree().find("project/banner").is_none(), "{}", r.h.tree().dump());
    r.locked(false);
}
#[test]
fn s10_a_project_has_one_name() {
    let (mut r, f) = Rig::new("name", Lang::Zh);
    let other = f.with_file_name("v.pounce");
    std::fs::rename(&f, &other).unwrap();
    let opened = r.sh.s.app.engine.doc.opened();
    let Rig { sh, h, .. } = &mut r;
    pn_views::verbs::document::open(&mut sh.s, &mut h.ui, other);
    r.until("open", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
    r.settle();
    r.change();
    let shown = r.h.tree().find("top/project").unwrap().label.clone();
    let opened = r.sh.s.app.engine.doc.opened();
    r.run("key cmd+n");
    r.until("left", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
    r.settle();
    assert_eq!(r.toast(), format!("{shown} 已存储"));
}
#[test]
fn s11_what_was_undone_is_not_said_any_more() {
    let (mut r, _) = Rig::new("stale", Lang::Zh);
    call(&r.sh.s.app, "timeline", json!({"op": "create", "name": "Second", "rate": "25"}));
    r.settle();
    let first = *r.sh.s.app.project().sequences.keys().next().unwrap();
    r.sh.s.click(Obj::Timeline(first), None);
    r.settle();
    r.cmd("object.remove");
    assert_eq!(r.toasts(), ["移除 · Main"], "{:?}", r.said());
    r.cmd("edit.undo");
    assert!(!r.toasts().iter().any(|t| t == "移除 · Main"), "{:?}", r.toasts());
}
#[test]
fn a_project_that_is_ahead_of_its_file_is_unsaved_from_the_start() {
    let (a, f) = Rig::new("ahead", Lang::Zh);
    let app = App::new(Engine::new());
    // what a crash left, after its file could not be written
    app.engine.doc.switch(pn_model::Ready::ahead(pn_model::serialize::load_project(&f).unwrap()));
    let mut r = Rig::of(app, a.dir.join("none"), pn_base::Home::new());
    assert!(r.sh.s.files.unsaved() && r.h.tree().find("top/unsaved").is_some(), "{}", r.h.tree().dump());
    assert!(r.sh.s.files.tick(false, true, 30.0).is_some(), "it is going to be written");
    // one that is as its file is not
    let app = App::new(Engine::new());
    app.engine.doc.open(&f).unwrap();
    let r = Rig::of(app, a.dir.join("none"), pn_base::Home::new());
    assert!(!r.sh.s.files.unsaved());
}
