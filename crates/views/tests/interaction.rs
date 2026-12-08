//! Cases of  as scripts, by their numbers.
use pn_base::{Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::layout::PanelId;
use pn_views::{Kind, Obj, Page, Shell};
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn generator() -> Value {
    json!({"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"})
}
impl Rig {
    /// Three generated clips of 2 s on a 25 fps timeline, Chinese.
    fn new() -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..3 {
            call(&app, "place", json!({"source": generator(), "mode": "append"}));
        }
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, _home };
        r.settle();
        r.sh.s.sel.clear();
        r.sh.s.sub.clear();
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
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
    }
    /// A press of a key, as it comes from the keyboard.
    fn key(&mut self, k: &str) {
        self.run(&format!("key {k}"));
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn page(&mut self, p: Page) {
        self.cmd(&format!("page.{}", p.id()));
        assert_eq!(self.sh.s.page, p);
    }
    fn clips(&self) -> Vec<Id> {
        self.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.id).collect()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
    fn last(&self) -> String {
        pn_views::history::step_name(self.sh.s.app.engine.doc.history().last().unwrap())
    }
    /// What the hint line says.
    fn said(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
    fn toast(&self) -> String {
        self.sh.s.notices.last().map(|n| n.text.clone()).unwrap_or_default()
    }
    /// A press on a clip, wherever the page shows it.
    fn click_first(&mut self, id: Id) {
        self.sh.s.click(Obj::Clip(id), None);
        self.settle();
    }
    fn click_clip(&mut self, id: Id) {
        self.run(&format!("click edit/timeline/tracks/clip.{id}"));
    }
}
fn param(id: Id) -> Obj {
    Obj::Param(format!("clip:{id}.opacity").into())
}

#[test]
fn p01_a_press_on_a_clip_selects_the_clip() {
    let mut r = Rig::new();
    let v = r.clips();
    r.click_clip(v[0]);
    assert_eq!(r.sh.s.subjects(), [Obj::Clip(v[0])]);
    // a parameter is worked on, then another clip, then the first again
    r.sh.s.set_sub(param(v[0]));
    r.settle();
    r.click_clip(v[2]);
    r.click_clip(v[0]);
    assert_eq!(r.sh.s.subjects(), [Obj::Clip(v[0])], "the press means the clip");
    // also when it is selected already
    r.sh.s.set_sub(param(v[0]));
    r.settle();
    r.click_clip(v[0]);
    assert_eq!(r.sh.s.subjects(), [Obj::Clip(v[0])]);
    r.key("backspace");
    assert_eq!(r.clips().len(), 2, "{}", r.said());
}
#[test]
fn p01_memory_serves_arrows_and_the_playhead() {
    let mut r = Rig::new();
    let v = r.clips();
    r.click_clip(v[0]);
    r.sh.s.set_sub(param(v[0]));
    r.settle();
    r.sh.s.revisit(Obj::Clip(v[1]), None);
    r.sh.s.revisit(Obj::Clip(v[0]), None);
    assert_eq!(r.sh.s.subjects(), [param(v[0])], "↑ ↓ and Shots come back to the part");
    // a wheel on Color does not disarm ⌫ on Edit
    r.page(Page::Color);
    r.run("drag color/inspector/gain/puck 30 -20");
    assert!(matches!(r.sh.s.subjects()[..], [Obj::Param(_)]));
    r.page(Page::Edit);
    r.click_clip(v[0]);
    r.key("d");
    assert!(!r.sh.s.seq().unwrap().clip(v[0]).unwrap().enabled, "{}", r.said());
}
#[test]
fn p01_a_trim_ends_with_the_clip() {
    let mut r = Rig::new();
    let v = r.clips();
    let c = r.h.tree().find(&format!("edit/timeline/tracks/clip.{}", v[2])).unwrap().rect;
    let (x, y) = (c.r() - 2.0, c.cy());
    r.h.mouse_move(x, y);
    r.step();
    r.h.mouse_down(x, y);
    r.step();
    for i in 1..=6 {
        r.h.mouse_move(x - 10.0 * i as f32, y);
        r.step();
    }
    r.h.mouse_up(x - 60.0, y);
    r.settle();
    let d = r.sh.s.seq().unwrap().clip(v[2]).unwrap().dur;
    assert!(d < Time::from_secs(2.0), "trimmed: {d:?}");
    assert_eq!(r.sh.s.subjects(), [Obj::Clip(v[2])]);
    r.key("backspace");
    assert_eq!(r.clips().len(), 2);
}
#[test]
fn p07_esc_ends_with_nothing() {
    let mut r = Rig::new();
    r.page(Page::Color);
    assert!(r.sh.s.sel.is_empty());
    r.run("drag color/inspector/gain/puck 30 -20");
    let n = r.steps();
    for _ in 0..4 {
        r.key("escape");
    }
    assert!(r.sh.s.sub.is_empty() && r.sh.s.sel.is_empty(), "{:?}", r.sh.s.subjects());
    r.key("backspace");
    assert_eq!(r.steps(), n, "⌫ leaves the grade alone");
    assert!(!r.said().is_empty(), "and says why");
}
#[test]
fn p07_backspace_needs_a_press() {
    let mut r = Rig::new();
    let v = r.clips();
    // the playhead makes the clip under it current
    r.sh.s.place_playhead(Time::from_secs(3.0), false);
    r.settle();
    assert_eq!(r.sh.s.ids(Kind::Clip), [v[1]]);
    for k in ["backspace", "shift+backspace", "cmd+x"] {
        r.key(k);
        assert_eq!(r.clips().len(), 3, "{k}");
        assert!(r.said().contains("播放头"), "{k}: {}", r.said());
    }
    // everything else still means the target
    r.key("d");
    assert!(!r.sh.s.seq().unwrap().clip(v[1]).unwrap().enabled);
    r.click_clip(v[1]);
    r.key("backspace");
    assert_eq!(r.clips().len(), 2);
}
#[test]
fn p08_one_target_rule() {
    let mut r = Rig::new();
    let v = r.clips();
    let track = r.sh.s.seq().unwrap().audio[0].id;
    // nothing selected: the clip under the playhead, for every command
    assert_eq!(r.sh.s.target_clip().unwrap().id, v[0]);
    assert_eq!(r.sh.s.target_clips()[0].id, v[0]);
    // something else selected: no clip at all
    r.sh.s.click(Obj::Track(track), None);
    r.settle();
    assert!(r.sh.s.target_clip().is_none() && r.sh.s.target_clips().is_empty());
    let n = r.steps();
    r.page(Page::Audio);
    r.key("alt+n");
    assert_eq!(r.steps(), n, "no node on a clip that is not the target");
    assert!(!r.said().is_empty());
    // an edit point: its clip
    r.sh.s.click(Obj::Cut(v[1], pn_views::Edge::Head), None);
    assert_eq!(r.sh.s.target_clips().iter().map(|c| c.id).collect::<Vec<_>>(), [v[1]]);
    assert_eq!(r.sh.s.target_clip().unwrap().id, v[1]);
}
#[test]
fn p08_results_off_the_page_are_announced() {
    let mut r = Rig::new();
    r.page(Page::Media);
    let n = r.sh.s.notices.len();
    r.key("m");
    assert_eq!(r.sh.s.notices.len(), n + 1, "{}", r.toast());
    assert!(r.toast().contains("标记"), "{}", r.toast());
    r.h.ui.run("result.show");
    r.settle();
    assert_eq!(r.sh.s.page, Page::Edit);
    // in sight: nothing is announced
    let n = r.sh.s.notices.len();
    let v = r.clips();
    r.click_clip(v[1]);
    r.key("d");
    assert_eq!(r.sh.s.notices.len(), n);
    r.key("d");
    // a node that no panel of the page shows
    r.page(Page::Deliver);
    r.sh.s.sel.clear();
    r.sh.s.sub.clear();
    r.settle();
    r.key("alt+n");
    assert!(r.toast().contains("节点"), "{} {}", r.toast(), r.said());
    r.h.ui.run("result.show");
    r.settle();
    assert_eq!(r.sh.s.page, Page::Color);
}
#[test]
fn p23_several_targets_are_counted_in_the_hint_line() {
    let mut r = Rig::new();
    let v = r.clips();
    for c in &v {
        r.sh.s.sel.add(Obj::Clip(*c));
    }
    r.sh.s.hold();
    r.settle();
    assert_eq!(r.h.tree().find("bottom/hint").unwrap().label, "3 个片段");
    r.sh.s.click(Obj::Clip(v[0]), None);
    r.settle();
    assert!(!r.h.tree().find("bottom/hint").unwrap().label.contains("个"));
}
#[test]
fn p29_no_key_is_silent() {
    // every key of the registry, in five situations: something happens or the hint line says why not
    let mut silent = vec![];
    for (name, f) in [
        ("nothing", (|_: &mut Rig| {}) as fn(&mut Rig)),
        ("clip", |r| {
            let v = r.clips();
            r.sh.s.click(Obj::Clip(v[0]), None);
        }),
        ("parameter", |r| {
            let v = r.clips();
            r.sh.s.click(Obj::Clip(v[0]), None);
            r.sh.s.set_sub(param(v[0]));
        }),
        ("track", |r| {
            let t = r.sh.s.seq().unwrap().audio[0].id;
            r.sh.s.click(Obj::Track(t), None);
        }),
        ("edit point", |r| {
            let v = r.clips();
            r.sh.s.click(Obj::Cut(v[1], pn_views::Edge::Head), None);
        }),
    ] {
        for k in [
            "b",
            "e",
            "a",
            "f",
            "x",
            "shift+a",
            "cmd+r",
            "backspace",
            "shift+backspace",
            "cmd+v",
            "alt+cmd+v",
            "cmd+d",
            "r",
            "d",
            "s",
            "q",
            "w",
            "cmd+t",
            "g",
            "v",
            ";",
            ",",
            ".",
            "\\",
            "[",
            "]",
        ] {
            let mut r = Rig::new();
            f(&mut r);
            r.settle();
            let view = |r: &Rig| {
                let s = &r.sh.s;
                (
                    r.steps(),
                    s.app.engine.doc.position(),
                    s.sel.to_vec(),
                    s.sub.to_vec(),
                    s.notices.len(),
                    r.h.ui.said().map(|s| s.1),
                    r.h.ui.any_popup(),
                    s.playback().position(),
                    s.solo.len(),
                    s.tasks.list().len(),
                    s.app.clipboard().to_string(),
                    r.h.ui.cmds.is_on("viewer.compare"),
                )
            };
            let before = view(&r);
            r.key(k);
            // pinning shows in the row
            if view(&r) == before && (k, name) != ("cmd+d", "parameter") {
                silent.push(format!("{k} with {name}"));
            }
        }
    }
    assert!(silent.is_empty(), "{silent:#?}");
}
/// A scratch folder of this test.
fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pounce-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
impl Rig {
    /// Until the files thread has answered.
    fn until(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        for _ in 0..400 {
            if f(self) {
                return;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}");
    }
    fn saved_to(&mut self, p: &std::path::Path) {
        self.sh.s.app.engine.doc.save(Some(p)).unwrap();
        self.settle();
    }
    fn asked(&self) -> Option<String> {
        self.sh.s.win.ask.front().map(|a| a.title.clone())
    }
}
fn clips_in(file: &std::path::Path) -> usize {
    let p = pn_model::serialize::load_project(file).unwrap();
    p.active().map_or(0, |q| q.video[0].clips.len())
}
#[test]
fn p05_leaving_saves_and_says_so() {
    let d = dir("leave");
    let mut r = Rig::new();
    let file = d.join("Trip.pounce");
    r.saved_to(&file);
    for (n, leave) in ["cmd+n", "shift+cmd+w"].into_iter().enumerate() {
        let opened = r.sh.s.app.engine.doc.opened();
        call(&r.sh.s.app, "place", json!({"source": generator(), "mode": "append"}));
        r.key(leave);
        r.until(leave, |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
        r.settle();
        assert_eq!(clips_in(&file), 4 + n, "{leave}");
        assert_eq!(r.toast(), "Trip 已存储");
        assert_eq!(r.asked(), None);
        assert_eq!(r.sh.s.open, leave == "cmd+n");
        assert!(r.sh.s.app.project().path.is_empty() && !r.sh.s.files.unsaved());
        // back, by opening it
        let opened = r.sh.s.app.engine.doc.opened();
        let Rig { sh, h, .. } = &mut r;
        pn_views::verbs::document::open(&mut sh.s, &mut h.ui, file.clone());
        r.until("open", |r| r.sh.s.app.engine.doc.opened() > opened && r.sh.s.open && r.sh.s.seq().is_some());
        r.settle();
    }
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn p05_without_a_file_it_asks() {
    let d = dir("ask");
    let mut r = Rig::new();
    let opened = r.sh.s.app.engine.doc.opened();
    // 取消: nothing happened
    r.key("cmd+n");
    assert!(r.asked().is_some_and(|t| t.contains("存储")), "{:?}", r.asked());
    r.key("escape");
    assert_eq!((r.asked(), r.sh.s.app.engine.doc.opened(), r.clips().len()), (None, opened, 3));
    // 存储: the system asks where
    let file = d.join("Named.pounce");
    r.h.platform().save_answers.push_back(Some(file.clone()));
    r.key("cmd+n");
    r.key("enter");
    r.until("saved and left", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
    assert_eq!(clips_in(&file), 3);
    // nothing in it: nothing to ask
    r.settle();
    let opened = r.sh.s.app.engine.doc.opened();
    r.key("cmd+n");
    r.until("left", |r| r.sh.s.app.engine.doc.opened() > opened);
    assert_eq!(r.asked(), None);
    // 不存储
    r.settle();
    call(&r.sh.s.app, "timeline", json!({"op": "create", "name": "X", "rate": "25"}));
    r.settle();
    let opened = r.sh.s.app.engine.doc.opened();
    r.key("cmd+n");
    assert!(r.asked().is_some());
    r.run("click 不存储");
    r.until("left", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
    assert!(r.sh.s.app.project().sequences.is_empty());
    let _ = std::fs::remove_dir_all(d);
}
/// ⇧⌘S: a second file with what is here now; the project stays with its file, and what was not saved stays so. The same by the command.
#[test]
fn p05_a_copy_is_a_second_file() {
    let d = dir("copy");
    let mut r = Rig::new();
    let file = d.join("Trip.pounce");
    r.saved_to(&file);
    call(&r.sh.s.app, "place", json!({"source": generator(), "mode": "append"}));
    let (opened, steps) = (r.sh.s.app.engine.doc.opened(), r.steps());
    // the panel was left: no file
    r.h.platform().save_answers.push_back(None);
    r.key("shift+cmd+s");
    let copy = d.join("Second.pounce");
    r.h.platform().save_answers.push_back(Some(copy.clone()));
    r.key("shift+cmd+s");
    r.until("the copy", |r| copy.exists() && !r.sh.s.files.busy());
    r.settle();
    assert_eq!((clips_in(&copy), clips_in(&file)), (4, 3), "the copy has what is here, the project is not saved by it");
    assert_eq!(std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().extension().is_some_and(|x| x == "pounce")).count(), 2);
    let p = r.sh.s.app.project();
    assert_eq!((std::path::Path::new(&p.path), r.sh.s.app.engine.doc.opened(), r.steps()), (file.as_path(), opened, steps));
    assert!(r.sh.s.files.unsaved() && r.toast().contains("Second"), "{}", r.toast());
    // by the command the same file but for who it is
    let by = d.join("By command.pounce");
    call(&r.sh.s.app, "project", json!({"op": "save_copy", "path": by}));
    let [a, b] = [&copy, &by].map(|f| pn_model::serialize::load_project(f).unwrap());
    assert!(a.uuid != p.uuid && b.uuid != p.uuid && a.uuid != b.uuid, "a copy is a film of its own");
    assert_eq!((a.sequences.len(), &a.name, clips_in(&by)), (b.sequences.len(), &b.name, 4));
    assert_eq!((a.sequences.values().collect::<Vec<_>>(), &a.media), (b.sequences.values().collect::<Vec<_>>(), &b.media));
    let _ = std::fs::remove_dir_all(d);
}
/// Closing work without a file asks: stay, save and close, or close without it.
#[test]
fn p05_closing_without_a_file_asks() {
    let d = dir("close");
    let mut r = Rig::new();
    let opened = r.sh.s.app.engine.doc.opened();
    r.key("shift+cmd+w");
    assert!(r.asked().is_some_and(|t| t.contains("存储")), "{:?}", r.asked());
    r.key("escape");
    assert_eq!((r.asked(), r.sh.s.open, r.sh.s.app.engine.doc.opened(), r.clips().len()), (None, true, opened, 3));
    // the panel of the system was left: it stays open
    r.h.platform().save_answers.push_back(None);
    r.key("shift+cmd+w");
    r.key("enter");
    r.settle();
    assert_eq!((r.sh.s.open, r.sh.s.app.engine.doc.opened(), r.clips().len()), (true, opened, 3));
    let file = d.join("Closed.pounce");
    r.h.platform().save_answers.push_back(Some(file.clone()));
    r.key("shift+cmd+w");
    r.key("enter");
    r.until("saved and closed", |r| !r.sh.s.open && !r.sh.s.files.busy());
    assert!(clips_in(&file) == 3 && r.sh.s.app.project().sequences.is_empty());
    // without it
    let mut r = Rig::new();
    r.key("shift+cmd+w");
    assert!(r.asked().is_some());
    r.run("click 不存储");
    r.until("closed", |r| !r.sh.s.open && !r.sh.s.files.busy());
    assert_eq!((r.sh.s.app.project().sequences.len(), std::fs::read_dir(&d).unwrap().count()), (0, 1));
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn p05_what_cannot_be_written_stays_open() {
    let d = dir("stays");
    let mut r = Rig::new();
    let file = d.join("in/Trip.pounce");
    std::fs::create_dir_all(d.join("in")).unwrap();
    r.saved_to(&file);
    // the folder is replaced by a file
    std::fs::remove_dir_all(d.join("in")).unwrap();
    std::fs::write(d.join("in"), "x").unwrap();
    call(&r.sh.s.app, "place", json!({"source": generator(), "mode": "append"}));
    r.settle();
    r.key("cmd+n");
    r.until("failed", |r| r.sh.s.files.error().is_some() && !r.sh.s.files.busy());
    r.settle();
    assert_eq!(r.clips().len(), 4, "still here");
    assert!(r.h.tree().find("project/banner").is_some(), "the banner");
    // now it asks, because the file is no place any more
    r.key("cmd+n");
    assert!(r.asked().is_some());
    r.key("escape");
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn p05_a_copy_keeps_its_own_autosave() {
    let d = dir("copies");
    let mut r = Rig::new();
    let (a, b) = (d.join("a.pounce"), d.join("b.pounce"));
    r.saved_to(&a);
    std::fs::copy(&a, &b).unwrap();
    let auto = |f: &std::path::Path| {
        let doc = pn_model::Document::default();
        doc.open(f).unwrap();
        doc.edit("x", "", |p| {
            p.name = "other".into();
            Ok(())
        })
        .unwrap();
        doc.autosave().unwrap().unwrap()
    };
    let (x, y) = (auto(&a), auto(&b));
    assert_ne!(x, y);
    for f in [x, y] {
        let _ = std::fs::remove_file(f);
    }
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn quitting_waits_behind_the_window() {
    let d = dir("quit");
    let mut r = Rig::new();
    let file = d.join("Q.pounce");
    r.saved_to(&file);
    call(&r.sh.s.app, "place", json!({"source": generator(), "mode": "append"}));
    r.settle();
    let Rig { sh, h, .. } = &mut r;
    assert!(!pn_views::leave::may_quit(&mut sh.s, &mut h.ui), "the project is written first");
    assert!(!pn_views::leave::may_quit(&mut sh.s, &mut h.ui), "asked twice, done once");
    r.until("quit", |r| r.h.platform().log.iter().any(|l| l == "quit"));
    assert_eq!(r.h.platform().log.iter().filter(|l| *l == "quit").count(), 1);
    assert_eq!(clips_in(&file), 4);
    // without changes it goes at once
    let mut r = Rig::new();
    r.saved_to(&d.join("R.pounce"));
    let Rig { sh, h, .. } = &mut r;
    assert!(pn_views::leave::may_quit(&mut sh.s, &mut h.ui));
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn quitting_keeps_the_answer() {
    let mut r = Rig::new();
    let Rig { sh, h, .. } = &mut r;
    assert!(!pn_views::leave::may_quit(&mut sh.s, &mut h.ui));
    assert!(!pn_views::leave::may_quit(&mut sh.s, &mut h.ui));
    assert_eq!(r.sh.s.win.ask.len(), 1, "one question");
    r.settle();
    r.run("click 不存储");
    r.until("quit", |r| r.h.platform().log.iter().any(|l| l == "quit"));
    assert!(r.sh.s.win.ask.is_empty(), "not asked again");
}
#[test]
fn p17_names_of_steps() {
    let mut r = Rig::new();
    assert!(r.sh.s.app.engine.doc.history().first().is_some_and(|e| pn_views::history::step_name(e) == "新建项目"));
    let v = r.clips();
    r.key("i");
    assert_eq!(r.last(), "入点 · Main");
    r.key("o");
    assert_eq!(r.last(), "出点 · Main");
    // renaming is called renaming
    r.click_clip(v[0]);
    assert_eq!(r.h.ui.cmds.label("object.edit"), "重命名");
    r.sh.s.set_sub(param(v[0]));
    r.settle();
    assert_eq!(r.h.ui.cmds.label("object.edit"), "编辑值");
    // a track that is silent has one name for it
    let t = r.sh.s.seq().unwrap().audio[0].id;
    r.sh.s.click(Obj::Track(t), None);
    r.settle();
    r.key("d");
    assert_eq!(r.last(), "静音 · A1");
    r.key("d");
    assert_eq!(r.last(), "取消静音 · A1");
    // what comes from the library has a verb
    let name = pn_views::verbs::object::put(&Obj::Preset("fx:mosaic".into()));
    assert_eq!(name, "添加特效");
    r.click_clip(v[0]);
    r.cmd("job.add");
    assert!(r.last().starts_with("加入队列"), "{}", r.last());
}
/// A step that an agent made has the English name of its command: undo and redo in the menu say it in the language of the window, as the history does.
#[test]
fn p17_undo_is_named_in_the_language_of_the_window() {
    let mut r = Rig::new();
    let agent = Ctx { actor: "agent:t", ..Ctx::none() };
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("p17-{}", std::process::id()));
    r.sh.s.app.clone().call(&agent, "render", json!({"op": "add", "start": false, "path": dir.join("a.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}})).unwrap();
    r.settle();
    let label = |r: &Rig, id: &str| r.h.ui.cmds.label(id).to_string();
    assert_eq!((r.sh.s.app.engine.doc.undo_label().as_deref(), label(&r, "edit.undo").as_str()), (Some("Add to queue"), "撤销 加入队列"));
    r.key("cmd+z");
    assert_eq!(label(&r, "edit.redo"), "重做 加入队列");
}
/// Names in an open menu.
fn menu(r: &Rig) -> Vec<String> {
    r.h.tree().nodes.iter().filter(|n| n.role == pn_ui::prelude::Role::MenuItem).map(|n| n.label.clone()).collect()
}
#[test]
fn p27_one_clip_one_menu() {
    let mut r = Rig::new();
    let v = r.clips();
    r.run(&format!("rclick edit/timeline/tracks/clip.{}", v[1]));
    let a = menu(&r);
    r.key("escape");
    r.page(Page::Color);
    let a1 = format!("clip:{}", v[1]);
    let cell = r.h.tree().nodes.iter().find(|n| n.path.contains("shots") && n.addr == a1).map(|n| n.path.clone()).unwrap();
    r.run(&format!("rclick {cell}"));
    let b = menu(&r);
    assert!(a.len() > 15, "{a:?}");
    assert_eq!(a, b);
    assert!(a.iter().any(|x| x == "重命名"), "{a:?}");
    // it fits a small window: in the smallest that the main window is made (1180 × 720) every row is seen whole, without scrolling
    r.key("escape");
    r.h.resize(1180.0, 720.0, 1.0);
    r.page(Page::Edit);
    r.settle();
    r.run(&format!("rclick edit/timeline/tracks/clip.{}", v[1]));
    let rows: Vec<_> = r.h.tree().nodes.iter().filter(|n| n.role == pn_ui::prelude::Role::MenuItem).cloned().collect();
    assert_eq!(rows.iter().map(|n| n.label.clone()).collect::<Vec<_>>(), a, "the same menu");
    let cut: Vec<_> = rows.iter().filter(|n| n.visible.h < n.rect.h - 0.5 || n.visible.y < 0.0 || n.visible.b() > 720.0).map(|n| (n.label.clone(), n.rect, n.visible)).collect();
    assert!(cut.is_empty(), "{} rows, cut: {cut:?}", rows.len());
}
#[test]
fn p28_a_reason_is_complete() {
    let mut r = Rig::new();
    let v = r.clips();
    r.click_clip(v[0]);
    r.key("s");
    assert_eq!(r.sh.s.solo, [Obj::Clip(v[0])], "a clip can be soloed");
    r.key("s");
    // an edit point cannot, and the reason names it
    r.sh.s.click(Obj::Cut(v[1], pn_views::Edge::Head), None);
    r.settle();
    r.key("s");
    assert!(r.said().ends_with(Kind::Cut.name()), "{}", r.said());
}
#[test]
fn p34_the_palette_finds_addresses_and_pages() {
    let mut r = Rig::new();
    let v = r.clips();
    let first = |r: &mut Rig, q: &str| {
        r.key("cmd+k");
        r.run(&format!("type {q}"));
        let l =
            r.h.tree()
                .nodes
                .iter()
                .find(|n| n.path.contains("palette") && (n.role == pn_ui::prelude::Role::MenuItem || n.path.ends_with("none")))
                .map(|n| (n.path.clone(), n.label.clone()));
        r.key("escape");
        l.unwrap_or_default()
    };
    r.sh.s.sel.clear();
    r.settle();
    let a = format!("clip:{}.opacity", v[2]);
    let (path, name) = first(&mut r, &a);
    assert!(path.contains(&a) && name.starts_with("不透明度"), "{path} {name}");
    let a = format!("clip:{}.opacity", v[0]);
    assert!(first(&mut r, &a).0.contains(&a));
    assert!(first(&mut r, "color page").0.ends_with("page.color"));
    let (_, none) = first(&mut r, "zzzqqqxx");
    assert!(none.contains("没有找到"), "{none}");
    assert!(first(&mut r, "不透明度 50").1.contains("50"));
}
#[test]
fn p45_no_button_that_cannot_be_used() {
    let r = Rig::new();
    let there = r.h.tree().nodes.iter().any(|n| n.path.starts_with("top") && n.command == "window.second");
    assert_eq!(there, r.h.ui.cmds.reason("window.second").is_none());
}
/// 7 on Color: a clip that is the target only because the playhead is on it.
#[test]
fn p07_a_following_clip_stays_on_every_page() {
    for page in [Page::Edit, Page::Color, Page::Audio] {
        let mut r = Rig::new();
        r.page(page);
        let v = r.clips();
        r.click_first(v[0]);
        r.sh.s.place_playhead(Time::SECOND * 3, false);
        r.settle();
        assert_eq!(r.sh.s.ids(Kind::Clip), [v[1]], "{page:?}: the selection follows");
        assert!(r.sh.s.follows(), "{page:?}");
        let n = r.steps();
        for k in ["backspace", "shift+backspace", "cmd+x"] {
            r.key(k);
            assert_eq!(r.steps(), n, "{page:?} {k}");
            assert!(r.said().contains("先点按"), "{page:?} {k}: {}", r.said());
        }
        // copied it is: its clip
        r.key("cmd+c");
        assert!(!r.sh.s.app.clipboard().is_null(), "{page:?}");
        r.click_first(v[1]);
        assert!(!r.sh.s.follows());
        r.key("backspace");
        assert_eq!(r.steps(), n + 1, "{page:?}: pressed, it is removed");
    }
}
#[test]
fn p22_a_new_timeline_closes_its_popover_and_asks_for_the_name() {
    let mut r = Rig::new();
    r.h.ui.run("timeline.open");
    r.settle();
    assert!(r.h.ui.any_popup());
    r.h.ui.run("timeline.new");
    r.settle();
    assert!(!r.h.ui.any_popup());
    assert_eq!(r.sh.s.sel.lead.clone().map(|o| o.kind()), Some(Kind::Timeline));
    r.run("type Second cut");
    r.key("enter");
    assert_eq!(r.sh.s.seq().unwrap().name, "Second cut");
}
#[test]
fn p_maximised_panel_is_left_last() {
    let mut r = Rig::new();
    let v = r.clips();
    r.click_clip(v[0]);
    r.sh.s.win.max = Some(PanelId::Timeline);
    r.settle();
    r.key("escape");
    assert!(r.sh.s.sel.is_empty() && r.sh.s.win.max.is_some());
    r.key("escape");
    assert!(r.sh.s.win.max.is_none());
}
#[test]
fn p42_removing_the_timeline_says_so() {
    let mut r = Rig::new();
    let q = r.sh.s.seq().unwrap().id;
    r.sh.s.click(Obj::Timeline(q), None);
    r.settle();
    r.key("backspace");
    assert!(r.toast().starts_with("移除 · Main"), "{} / {} / {}", r.toast(), r.said(), r.last());
    r.h.ui.run("edit.undo");
    r.settle();
    assert_eq!(r.sh.s.seq().map(|s| s.id), Some(q));
}
#[test]
fn conditions_are_said_once() {
    let mut r = Rig::new();
    let Rig { sh, h, .. } = &mut r;
    let dev = |n: &str| Some((n.to_string(), format!("uid-{n}")));
    let n = sh.s.notices.len();
    pn_views::health::device(&mut sh.s, &mut h.ui, dev("Studio"), |_| true);
    // another one was chosen
    pn_views::health::device(&mut sh.s, &mut h.ui, dev("Desk"), |_| true);
    assert_eq!(sh.s.notices.len(), n);
    // pulled out
    pn_views::health::device(&mut sh.s, &mut h.ui, dev("Studio"), |_| false);
    assert_eq!(sh.s.notices.last().unwrap().text, "音频设备已断开，已切换到 Studio");
    pn_views::health::device(&mut sh.s, &mut h.ui, None, |_| false);
    assert!(sh.s.notices.last().unwrap().text.contains("没有声音"));
    let n = sh.s.notices.len();
    for _ in 0..8 {
        pn_views::health::memory(&mut sh.s, &mut h.ui, 99, 100);
    }
    assert_eq!(sh.s.notices.len(), n + 1);
    assert!(sh.s.notices.last().unwrap().text.contains("显存不足"));
    assert_eq!(sh.s.viewer.resolution, pn_views::viewer::state::Resolution::Half);
}
/// What is wrong with this Mac (plat-resilience): said once, in the bottom bar as long as it is there, with one click that helps; what is over by itself in a moment is no
/// message. Agents read the same list.
#[test]
fn what_is_wrong_with_this_mac_is_seen_and_helped() {
    use pn_engine::health::Fault;
    let mut r = Rig::new();
    let h = r.sh.s.app.engine.health.clone();
    let sign = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("bottom/health")).map(|n| n.value.clone());
    assert_eq!(sign(&r), None, "nothing is shown while nothing is wrong");
    let n = r.sh.s.notices.len();
    // passing
    h.tell(Fault::Decoder, "A001.mov", "busy");
    r.settle();
    assert_eq!((r.sh.s.notices.len(), sign(&r).unwrap().as_str()), (n, "A001.mov 正在等待解码器"));
    h.over(Fault::Decoder, None);
    r.settle();
    assert_eq!((r.sh.s.notices.len(), sign(&r)), (n, None));
    // one that stays
    h.tell(Fault::Gpu, "", "x");
    r.settle();
    // (the list changes while the first one is still in it)
    h.tell(Fault::Volume, "/Volumes/NO SUCH CARD", "x");
    for _ in 0..3 {
        r.settle();
    }
    let said: Vec<String> = r.sh.s.notices[n..].iter().map(|t| t.text.clone()).collect();
    assert_eq!(said, ["显卡不再绘制画面，你的工作已保留", "NO SUCH CARD 已断开"], "each once");
    let o = call(&r.sh.s.app, "app_info", json!({"topic": "health"}));
    assert_eq!(o["now"].as_array().unwrap().iter().map(|l| l["fault"].as_str().unwrap()).collect::<Vec<_>>(), ["gpu", "volume"], "{o}");
    h.over(Fault::Gpu, None);
    h.over(Fault::Volume, None);
    // the click that helps
    h.tell(Fault::GpuMemory, "", "x");
    r.run("command health.show");
    r.settle();
    let b = r.h.tree().nodes.iter().find(|n| n.label == "暂停后台任务").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert!(!r.sh.s.app.engine.background.all_paused());
    r.run(&format!("click {b}"));
    r.settle();
    assert!(r.sh.s.app.engine.background.all_paused());
    h.over(Fault::GpuMemory, None);
    r.key("escape");
    r.settle();
    assert_eq!(sign(&r), None);
}
