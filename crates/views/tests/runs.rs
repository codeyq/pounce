//! Runs of agents and the button that takes one back (7.6, mcp-audit): nothing of anybody else goes with it. And: what is seen can be pressed.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::ProjectRef;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Node as UiNode, Role, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    /// For files of the person.
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn by(app: &App, who: &str, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    /// A generated clip on a 25 fps timeline and a marker of the person.
    fn new(name: &str) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        by(&app, "person", "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "discard": true}));
        by(&app, "person", "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
        by(&app, "person", "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "4"}, "mode": "append"}));
        by(&app, "person", "marker", json!({"op": "add", "at": "40f", "name": "mine"}));
        let dir = std::env::temp_dir().join(format!("pn-runs-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, app, dir: dir.canonicalize().unwrap(), _home };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", h.dump())
        }
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        // (other work on this Mac may take all of it for a while)
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_secs(90) {
            self.step();
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not come:\n{}", self.h.dump());
    }
    fn all(&self, f: impl Fn(&UiNode) -> bool) -> Vec<UiNode> {
        self.h.tree().nodes.iter().filter(|n| f(n)).cloned().collect()
    }
    fn state(&self) -> ProjectRef {
        self.app.engine.doc.snapshot()
    }
    /// Somebody puts a marker.
    fn marker(&self, who: &str, frame: i32) {
        by(&self.app, who, "marker", json!({"op": "add", "at": format!("{frame}f"), "name": format!("{who} {frame}")}));
    }
    /// The button of the newest run of an agent, in the list of runs.
    #[track_caller]
    fn undo_run(&mut self, client: &str) -> UiNode {
        self.run("key escape");
        self.sh.s.win.pop = Some(pn_views::win::Pop::Agent);
        self.settle();
        self.settle();
        let row = self.all(|n| n.role == Role::Row && n.label == client).first().unwrap_or_else(|| panic!("no run of {client}:\n{}", self.h.dump())).rect;
        self.all(|n| n.label == "Undo this run" && n.rect.cy() > row.y && n.rect.cy() < row.b())[0].clone()
    }
    /// It cannot be pressed, says why, and a press changes nothing.
    #[track_caller]
    fn refuses(&mut self, client: &str, why: &str) {
        let was = self.state();
        let b = self.undo_run(client);
        assert!(b.flags.has(Flags::UNAVAILABLE), "the run of {client} can be undone; it should say \"{why}\"");
        assert_eq!(b.reason, why);
        self.run(&format!("click {}", b.path));
        assert!(*self.state() == *was, "a press changed something");
    }
}
#[test]
fn a_run_is_undone_with_one_press() {
    let mut r = Rig::new("press");
    let (before, at) = (r.state(), r.app.engine.doc.position().0);
    by(&r.app, "agent:claude", "project_get", json!({}));
    for n in 1..4 {
        r.marker("agent:claude", n);
    }
    let after = r.state();
    let b = r.undo_run("claude");
    assert!(!b.flags.has(Flags::UNAVAILABLE), "{}", b.reason);
    r.run(&format!("click {}", b.path));
    assert!(*r.state() == *before && r.app.engine.doc.position().0 == at, "pressed, the project is as before the run");
    // nothing more to undo, and it says that; what the run did comes back with redo
    r.refuses("claude", "Undone already");
    for _ in 0..3 {
        r.h.ui.run("edit.redo");
        r.settle();
    }
    assert!(*r.state() == *after);
    assert!(!r.undo_run("claude").flags.has(Flags::UNAVAILABLE));
}
#[test]
fn what_came_after_a_run_is_not_taken_with_it() {
    let mut r = Rig::new("after");
    r.marker("agent:claude", 1);
    r.marker("person", 41);
    r.refuses("claude", "Changed since then; use History");
}
/// The agent went on: the person's step lies in the middle of the run.
#[test]
fn what_somebody_did_during_a_run_is_not_taken_with_it() {
    let mut r = Rig::new("between");
    r.marker("agent:claude", 1);
    r.marker("person", 41);
    r.marker("agent:claude", 2);
    r.refuses("claude", "Somebody else changed the project in between; use History");
    // neither what another agent did
    let mut r = Rig::new("between-agents");
    r.marker("agent:claude", 1);
    r.marker("agent:other", 2);
    r.marker("agent:claude", 3);
    r.refuses("claude", "Somebody else changed the project in between; use History");
}
/// A step is added after the rows were drawn and before the press: refused, nothing is taken back, and the row says why now.
#[test]
fn a_step_between_the_drawing_and_the_press_is_not_taken_back() {
    let mut r = Rig::new("race");
    r.marker("agent:claude", 1);
    let at = r.app.engine.doc.position().0;
    let b = r.undo_run("claude");
    assert!(!b.flags.has(Flags::UNAVAILABLE));
    // what the row was drawn with, and the place it goes to
    let (drawn, to) = (r.app.engine.doc.revision(), at - 1);
    r.marker("person", 41);
    let was = r.state();
    // the press comes through with what was drawn (a step that lands in the middle of the pass)
    let said = r.sh.s.notices.len();
    let Rig { sh, h, .. } = &mut r;
    let mut pressed = false;
    h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        if !std::mem::replace(&mut pressed, true) {
            sh.s.go_step(ui, to, drawn);
        }
        sh.ui(ui)
    });
    r.settle();
    assert!(*r.state() == *was, "a step of the person was taken back");
    assert_eq!(r.sh.s.notices.get(said).map(|n| n.text.as_str()), Some("The project changed meanwhile; try again"));
    // the command says the same to everybody, for each of its moves
    for op in ["jump", "undo", "redo"] {
        let e = r.app.call(&Ctx::none(), "history", if op == "jump" { json!({"op": op, "index": to, "expect_rev": drawn}) } else { json!({"op": op, "expect_rev": drawn}) }).map(|o| o.json).unwrap_err();
        assert!(format!("{e:#}").contains("project changed: expected revision") && *r.state() == *was, "{op}: {e:#}");
    }
    // pressed where it stands: the row has been drawn anew and refuses
    r.run(&format!("click {}", b.path));
    assert!(*r.state() == *was);
    r.refuses("claude", "Changed since then; use History");
}
/// The same from the outside, as it happens: somebody works while the buttons are pressed. Nothing of theirs is ever gone.
#[test]
fn what_somebody_does_at_the_moment_of_a_press_stays() {
    let mut r = Rig::new("hammer");
    let (mut undone, mut refused) = (0, 0);
    for n in 0..120 {
        r.marker("agent:claude", n);
        let b = r.undo_run("claude");
        let (app, wait) = (r.app.clone(), Duration::from_micros(((n * 7919) % 12_000) as u64));
        let other = std::thread::spawn(move || {
            std::thread::sleep(wait);
            by(&app, "person", "marker", json!({"op": "add", "at": format!("{}f", 200 + n), "name": format!("hand {n}")}));
        });
        let Rig { sh, h, .. } = &mut r;
        h.run(&format!("click {}", b.path), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        other.join().unwrap();
        r.settle();
        let names: Vec<String> = r.state().active().unwrap().markers.iter().map(|m| m.name.clone()).collect();
        assert!(names.contains(&format!("hand {n}")), "what the person did at press {n} is gone: {names:?}");
        if names.contains(&format!("agent:claude {n}")) { refused += 1 } else { undone += 1 }
    }
    println!("{undone} undone, {refused} refused");
}
/// The list of steps passes what it was drawn with as well.
#[test]
fn the_history_panel_does_not_pass_over_a_new_step() {
    let mut r = Rig::new("panel");
    for n in 1..4 {
        r.marker("person", n);
    }
    r.settle();
    r.h.ui.run("panel.history");
    r.settle();
    let row = |r: &Rig, i: usize| r.all(|n| n.addr == format!("step:{i}"))[0].clone();
    // somebody goes on between two frames: what is under the pointer is another row by then
    let mid = row(&r, 2).rect.center();
    for e in [pn_ui::prelude::Event::MouseMove { pos: mid, delta: pn_base::vec2(0.0, 0.0) }] {
        r.h.event(e);
        r.step();
    }
    r.marker("agent:claude", 9);
    let was = r.state();
    let Rig { sh, h, .. } = &mut r;
    h.event(pn_ui::prelude::Event::MouseDown { pos: mid, button: pn_ui::prelude::MouseButton::Left, clicks: 1 });
    h.event(pn_ui::prelude::Event::MouseUp { pos: mid, button: pn_ui::prelude::MouseButton::Left });
    h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    r.settle();
    assert!(*r.state() == *was, "a press on what was drawn before went somewhere else");
    // now it goes there
    let path = row(&r, 2).path;
    r.run(&format!("click {path}"));
    assert_eq!(r.app.engine.doc.position().0, 2);
}
#[test]
fn a_run_that_did_nothing_says_so() {
    let mut r = Rig::new("nothing");
    by(&r.app, "agent:reader", "project_get", json!({}));
    r.refuses("reader", "It changed nothing");
    // its own work is undone by itself
    r.marker("agent:tidy", 7);
    by(&r.app, "agent:tidy", "history", json!({"op": "undo"}));
    r.refuses("tidy", "It changed nothing");
}
#[test]
fn a_run_that_began_in_another_project_says_so() {
    let mut r = Rig::new("elsewhere");
    r.marker("agent:opener", 8);
    by(&r.app, "agent:opener", "project", json!({"op": "new", "name": "Other", "discard": true}));
    by(&r.app, "agent:opener", "timeline", json!({"op": "create", "name": "T"}));
    r.settle();
    r.refuses("opener", "It began in another project");
}
/// What cannot be read can still be pressed: selected, and its menu opens.
#[test]
fn a_file_that_cannot_be_read_takes_presses() {
    let mut r = Rig::new("file");
    std::fs::write(r.dir.join("a.dpx"), b"x").unwrap();
    r.sh.s.media.folder = r.dir.clone();
    r.h.ui.run("page.media");
    r.until("the file", |r| r.all(|n| n.role == Role::GridItem && n.label == "a.dpx").len() == 1);
    let (dir, file) = (r.dir.to_string_lossy().into_owned(), r.dir.join("a.dpx").to_string_lossy().into_owned());
    let at = r.app.engine.files.list(&dir, false).unwrap().entries[0].mark;
    r.until("that it cannot be read", |r| r.app.engine.files.info(&file, at).is_some_and(|i| i.0.is_err()));
    r.settle();
    let path = r.all(|n| n.role == Role::GridItem && n.label == "a.dpx")[0].path.clone();
    r.run(&format!("click {path}"));
    assert_eq!(r.sh.s.sel.iter().collect::<Vec<_>>(), [&pn_views::Obj::File(file.as_str().into())], "a press selects it");
    r.run(&format!("rclick {path}"));
    assert!(!r.all(|n| n.role == Role::MenuItem).is_empty(), "a right press opens its menu");
}
