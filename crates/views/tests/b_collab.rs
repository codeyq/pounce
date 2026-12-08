//! Two timelines at the same time (edit-stacked); several open projects, read-only and back to what is saved in the window; who else has a shared film open.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Rect, Ui};
use pn_views::Obj;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    app: std::sync::Arc<App>,
    dir: PathBuf,
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn new(name: &str, make: impl Fn(&App, &PathBuf)) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/collab-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = App::new(Engine::new());
        make(&app, &dir);
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, app, dir, _home };
        *r.app.ui.write() = Some(r.sh.host.clone());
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
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", h.dump())
        }
        self.settle();
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        for _ in 0..1500 {
            if f(self) {
                return;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not happen\n{}", self.h.dump());
    }
    fn p(&self) -> ProjectRef {
        self.app.engine.doc.snapshot()
    }
    fn node(&self, f: impl Fn(&pn_ui::prelude::Node) -> bool, what: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| !n.visible.is_empty() && f(n)).map(|n| n.visible).unwrap_or_else(|| panic!("no {what}\n{}", self.h.dump()))
    }
    fn there(&self, f: impl Fn(&pn_ui::prelude::Node) -> bool) -> bool {
        self.h.tree().nodes.iter().any(|n| !n.visible.is_empty() && f(n))
    }
    fn click(&mut self, x: f32, y: f32, n: u32) {
        for clicks in 1..=n {
            self.h.mouse_move(x, y);
            self.step();
            self.h.event(pn_ui::prelude::Event::MouseDown { pos: pn_ui::prelude::vec2(x, y), button: pn_ui::prelude::MouseButton::Left, clicks });
            self.step();
            self.h.mouse_up(x, y);
            self.step();
        }
        self.settle();
    }
    fn shot(&mut self, name: &str) {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/collab");
        std::fs::create_dir_all(&d).unwrap();
        self.h.save_png(&d.join(name)).unwrap();
    }
}
fn line(p: &Project, name: &str) -> SequenceRef {
    p.sequences.values().find(|s| s.name == name).unwrap().clone()
}
fn two(app: &App, _: &PathBuf) {
    call(app, "timeline", json!({"op": "create", "name": "Selects", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    for (i, g) in ["smpte_bars", "gradient", "noise", "solid"].into_iter().enumerate() {
        let o = call(app, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "50f"}, "mode": "overwrite", "at": format!("{}f", i * 60), "track": if i == 2 { "V2" } else { "V1" }}));
        let c = o["video"][0].as_str().unwrap();
        call(app, "param_set", json!({"target": c, "values": {"opacity": 20 + 10 * i}}));
        call(app, "grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
    }
    let q = line(&app.engine.doc.snapshot(), "Selects");
    for c in q.video.iter().flat_map(|t| &t.clips) {
        let n = c.grade.as_ref().unwrap().nodes[0].id;
        call(app, "param_set", json!({"target": format!("node:{}/{n}", c.id), "values": {"exposure": 0.5}}));
    }
    call(app, "timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    call(app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "25f"}, "mode": "append"}));
}
const ID: &str = "timeline";
fn pane(n: &pn_ui::prelude::Node) -> bool {
    n.path.contains("stack") && n.path.ends_with("lanes")
}
// ------------------------------------------------------------------ edit-stacked
#[test]
fn two_timelines_are_seen_and_the_upper_one_is_cut_from() {
    let mut r = Rig::new("stack", two);
    let (top, film) = (line(&r.p(), "Selects").id, line(&r.p(), "Film").id);
    assert!(!r.there(pane), "one timeline");
    r.run("command timeline.stack");
    assert!(r.there(pane) && r.sh.s.win.stack == Some(top), "{}", r.h.dump());
    assert_eq!(r.sh.s.seq().unwrap().id, film, "the lower one is the one that is edited");
    assert_eq!(r.app.engine.source.program().map(|p| p.seq), Some(top), "it is in the source viewer");
    r.shot("stacked.png");
    // pressed: the source viewer goes there
    let a = r.node(pane, "lanes");
    let q = line(&r.p(), "Selects");
    let x = |f: f32| a.x + a.w * f / q.frame_count() as f32;
    r.click(x(80.0), a.y + 8.0, 1);
    let at = q.rate.to_frame_round(r.app.engine.source.position());
    assert!((at - 80).abs() <= 1, "{at}");
    // a clip that is pressed twice is marked
    let rows = (a.h - 18.0) / 3.0;
    let h = rows.clamp(8.0, 44.0).floor();
    let second = a.y + 18.0 + 1.5 * h;
    r.click(x(85.0), second, 2);
    let q = line(&r.p(), "Selects");
    assert_eq!((q.mark_in.map(|t| q.rate.to_frame_round(t)), q.mark_out.map(|t| q.rate.to_frame_round(t))), (Some(60), Some(110)));
    let was = line(&r.p(), "Film");
    r.run("command place.append");
    let now = line(&r.p(), "Film");
    let n: Vec<&ClipRef> = now.video.iter().flat_map(|t| &t.clips).filter(|c| was.clip(c.id).is_none()).collect();
    assert_eq!(n.len(), 1, "{:?}", now.video);
    let from = q.video[0].clips.iter().find(|c| q.rate.to_frame_round(c.start) == 60).unwrap();
    assert_eq!((n[0].generator.as_str(), n[0].kind, now.rate.to_frame_round(n[0].dur)), (from.generator.as_str(), ClipKind::Generator, 50), "the clip itself, and not the timeline in one");
    let (g, f) = (n[0].grade.as_ref().expect("its grade"), from.grade.as_ref().unwrap());
    assert_eq!((g.nodes[0].params.clone(), n[0].video.clone()), (f.nodes[0].params.clone(), from.video.clone()), "with what was done to it");
    assert_eq!(line(&r.p(), "Selects").video, q.video, "the source is as it was");
    r.run("command edit.undo");
    assert_eq!(line(&r.p(), "Film").video, was.video, "one step");
    // it follows what becomes of it, and goes with it
    call(&r.app, "timeline", json!({"op": "rename", "timeline": format!("{ID}:{top}"), "name": "Best"}));
    r.settle();
    assert!(r.there(|n| n.path.contains("stack") && n.value.contains("Best")), "{}", r.h.dump());
    r.run("command timeline.stack");
    assert!(!r.there(pane) && r.sh.s.win.stack.is_none());
}
/// For agents: which timelines, in which order; the same as the window's own.
#[test]
fn the_command_for_agents() {
    let mut r = Rig::new("stack-agent", two);
    let (top, film) = (line(&r.p(), "Selects").id, line(&r.p(), "Film").id);
    let ask = |r: &mut Rig, seqs: Value| -> pn_base::Result<Value> {
        let app = r.app.clone();
        let t = std::thread::spawn(move || app.call(&Ctx::none(), "ui_control", if seqs.is_null() { json!({"op": "stack"}) } else { json!({"op": "stack", "seqs": seqs}) }).map(|o| o.json));
        for _ in 0..2000 {
            if t.is_finished() {
                break;
            }
            r.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        t.join().unwrap()
    };
    // (the other way round: the one that is edited is activated)
    let o = ask(&mut r, json!([format!("{ID}:{film}"), format!("{ID}:{top}")])).unwrap();
    assert_eq!(o, json!({"stacked": format!("{ID}:{film}"), "edited": format!("{ID}:{top}")}));
    r.settle();
    assert!(r.there(pane) && r.sh.s.seq().unwrap().id == top && r.sh.s.win.stack == Some(film));
    for bad in [json!([format!("{ID}:{top}"), format!("{ID}:{top}")]), json!(["timeline:999"]), json!([format!("{ID}:{top}"), format!("{ID}:{film}"), format!("{ID}:{top}")]), json!("x")] {
        assert!(ask(&mut r, bad.clone()).is_err(), "{bad}");
    }
    ask(&mut r, Value::Null).unwrap();
    r.settle();
    assert!(!r.there(pane));
}
/// "golden": where the panes stand, and what is drawn in the upper one (tests/golden/stacked.txt; `POUNCE_BLESS=1` writes it).
#[test]
fn the_stack_is_drawn_as_it_was() {
    let mut r = Rig::new("stack-golden", two);
    r.run("command timeline.stack");
    let mut lines: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.contains("stack") && !n.visible.is_empty()).map(|n| { let v = n.visible; format!("{} {:.0} {:.0} {:.0} {:.0}", n.path, v.x, v.y, v.w, v.h) }).collect();
    lines.sort();
    let got = lines.join("\n") + "\n";
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/stacked.txt");
    if std::env::var("POUNCE_BLESS").is_ok() {
        std::fs::write(&file, &got).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap_or_default(), got);
}
// ------------------------------------------------------------------ core-multi-project, core-revert-readonly
fn saved(app: &App, d: &PathBuf) {
    for n in ["Two", "One"] {
        call(app, "project", json!({"op": "new", "name": n, "path": d.join(format!("{n}.pounce")), "rate": "25", "size": [64, 36]}));
        call(app, "timeline", json!({"op": "create", "name": format!("Cut of {n}"), "rate": "25", "size": [64, 36]}));
        call(app, "project", json!({"op": "save"}));
    }
}
#[test]
fn several_projects_in_the_window() {
    let mut r = Rig::new("several", saved);
    let name = |r: &Rig| r.app.engine.doc.snapshot().name.to_string();
    assert_eq!(name(&r), "One");
    assert!(!r.there(|n| n.path.ends_with("projects")), "one project");
    call(&r.app, "project_settings", json!({"op": "set", "values": {"notes": "of one"}}));
    call(&r.app, "project", json!({"op": "open", "path": r.dir.join("Two.pounce"), "beside": true}));
    r.settle();
    assert!(r.there(|n| n.path.ends_with("projects")), "{}", r.h.dump());
    r.shot("projects.png");
    assert_eq!(r.sh.s.seq().unwrap().name, "Cut of Two");
    r.run("command project.next");
    r.until("the other one", |r| name(r) == "One");
    r.settle();
    assert_eq!((r.sh.s.seq().unwrap().name.to_string(), r.p().notes.to_string()), ("Cut of One".into(), "of one".into()));
    // by the menu beside the name
    let b = r.node(|n| n.path.ends_with("projects"), "the button");
    r.click(b.cx(), b.cy(), 1);
    r.shot("projects-menu.png");
    r.run("key esc");
    // closed: the one before
    r.run("command project.close");
    r.until("the other one is worked in", |r| name(r) == "Two");
    r.settle();
    assert!(r.sh.s.open && !r.there(|n| n.path.ends_with("projects")));
}
/// Copied in the pool of one, pasted in the pool of the other: one step, selected; and back in the first it is there a second time, as ever.
#[test]
fn what_is_copied_in_one_is_pasted_in_the_other() {
    let mut r = Rig::new("pasted", saved);
    r.run("command page.media");
    let id = line(&r.p(), "Cut of One").id;
    r.sh.s.sel.replace(Obj::Timeline(id));
    r.settle();
    r.run("command object.copy");
    call(&r.app, "project", json!({"op": "open", "path": r.dir.join("Two.pounce"), "beside": true}));
    r.settle();
    let n = r.p().sequences.len();
    r.sh.s.sel.clear();
    r.run("command object.paste");
    assert_eq!(r.p().sequences.len(), n + 1);
    assert!(r.p().sequences.values().any(|s| s.name == "Cut of One"));
    r.run("command edit.undo");
    assert_eq!(r.p().sequences.len(), n);
    r.run("command project.next");
    r.until("back", |r| r.app.engine.doc.snapshot().name == "One");
    r.settle();
    r.run("command object.paste");
    assert_eq!(r.p().sequences.values().filter(|s| s.name.starts_with("Cut of One")).count(), 2);
}
#[test]
fn looked_at_and_back_to_what_is_saved() {
    let mut r = Rig::new("readonly", saved);
    let was = r.p();
    call(&r.app, "project_settings", json!({"op": "set", "values": {"notes": "edited"}}));
    r.settle();
    r.run("command project.revert");
    assert!(r.p().notes == was.notes && !r.app.engine.doc.dirty());
    call(&r.app, "project", json!({"op": "open", "path": r.dir.join("Two.pounce"), "readonly": true}));
    r.settle();
    assert!(r.there(|n| n.path.ends_with("readonly")), "a clear badge\n{}", r.h.dump());
    r.shot("readonly.png");
    let p = r.p();
    r.run("command marker.add");
    assert_eq!(*r.p(), *p);
    assert!(r.h.ui.cmds.reason("project.revert").is_some() && r.h.ui.cmds.reason("project.merge").is_some());
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    r.settle();
    r.shot("readonly-zh.png");
}
// ------------------------------------------------------------------ collab-shared-locks
#[test]
fn who_else_is_there() {
    let mut r = Rig::new("shared", saved);
    // (with Autosave what others save comes in by itself: b_others_window.rs)
    r.sh.s.prefs.autosave = false;
    r.run("command project.share");
    assert!(r.app.engine.doc.shared().is_some());
    let other = App::new(Engine::new());
    call(&other, "project", json!({"op": "open", "path": r.dir.join("One.pounce")}));
    call(&other, "collab", json!({"op": "share", "name": "Bo"}));
    let id = line(&r.p(), "Cut of One").id;
    call(&other, "collab", json!({"op": "lock", "objects": [format!("{ID}:{id}")]}));
    call(&other, "project_settings", json!({"op": "set", "values": {"notes": "by Bo"}}));
    call(&other, "project", json!({"op": "save"}));
    let b = r.node(|n| n.path.ends_with("unsaved"), "the mark");
    r.click(b.cx(), b.cy(), 1);
    r.settle();
    r.shot("shared.png");
    let t = r.h.dump();
    assert!(t.contains("Bo") && t.contains("Cut of One") && t.contains("Others have saved changes"), "{t}");
    r.run("key esc");
    r.run("command project.refresh");
    assert_eq!(r.p().notes, "by Bo");
    // nothing that they keep is changed here
    let q = line(&r.p(), "Cut of One");
    std::thread::sleep(Duration::from_millis(2600));
    r.run("command marker.add");
    assert_eq!(line(&r.p(), "Cut of One").markers, q.markers);
    r.sh.s.sel.replace(Obj::Timeline(id));
    drop(other);
    r.settle();
    r.run("command project.keepFromOthers");
    let x = r.app.engine.doc.shared().unwrap();
    assert_eq!(x.locks(&r.p()).iter().filter(|l| l.mine).count(), 1);
    r.run("command project.keepFromOthers");
    assert!(x.locks(&r.p()).is_empty());
}
