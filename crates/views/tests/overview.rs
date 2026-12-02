//! The overview as a place to drop on, and the quick strip (fast-overview); the review list of scenes (media-scene-detect).
use pn_base::{FrameRate, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::*;
use pn_views::Obj;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    app: std::sync::Arc<App>,
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn new(page: Page, make: impl Fn(&App)) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        make(&app);
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, app, _home };
        r.sh.s.page = page;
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
        for _ in 0..800 {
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
    fn drag(&mut self, from: Vec2, to: Vec2, keys: Mods) {
        self.h.mouse_move(from.x, from.y);
        self.step();
        self.h.mouse_down(from.x, from.y);
        self.step();
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            self.h.mouse_move(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            self.step();
        }
        if keys != Mods::NONE {
            self.run("mods shift");
        }
        self.step();
        self.h.mouse_up(to.x, to.y);
        self.settle();
        self.run("mods");
    }
}
fn brief(p: &Project) -> Vec<(String, Vec<(Time, Time, ClipKind)>)> {
    p.active().unwrap().tracks().map(|t| (t.name.clone(), t.clips.iter().map(|c| (c.start, c.dur, c.kind)).collect())).collect()
}
/// What is dropped onto the overview is what `place` does there: at the cut that is nearest to the pointer, or with ⇧ at that very frame, one step of the
/// history that says what it was; while it is dragged nothing changes, and beside the strip nothing lands.
#[test]
fn a_drop_on_the_overview_is_the_command() {
    let make = |app: &App| {
        call(app, "timeline", json!({"op": "create", "name": "Other", "rate": "25", "size": [64, 36]}));
        call(app, "place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "25f"}}));
        call(app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [64, 36]}));
        for d in [50, 75, 125] {
            call(app, "place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": format!("{d}f")}, "mode": "append", "track": "V1"}));
        }
    };
    for (part, keys, mode) in [(0.24f32, Mods::NONE, "nearest_insert"), (0.9, Mods::NONE, "nearest_insert"), (0.24, Mods::SHIFT, "insert")] {
        let mut r = Rig::new(Page::Edit, make);
        let other = r.p().sequences.values().find(|s| s.name == "Other").unwrap().id;
        let len = 250;
        r.run("click edit/browser/pool/bins/rows/4/row");
        r.until("the card of the other timeline", |r| r.h.tree().nodes.iter().any(|n| n.label == "Other" && n.path.contains("browser/pool/grid") && !n.visible.is_empty()));
        let from = r.node(|n| n.label == "Other" && n.path.contains("browser/pool/grid"), "card of the other timeline");
        let strip = r.node(|n| n.role == Role::Ruler && n.path.ends_with("timeline/overview"), "overview");
        let to = vec2((strip.x + strip.w * part).round(), strip.cy());
        let frame = (((to.x - strip.x) / strip.w) as f64 * len as f64).round() as i64;
        let was = r.p();
        let steps = r.app.engine.doc.history().len();
        r.drag(vec2(from.cx(), from.cy()), to, keys);
        assert_eq!(r.app.engine.doc.history().len(), steps + 1, "{part} {mode}: {:?}", r.sh.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
        // the same by the command, in another project
        let b = App::new(Engine::with(Document::new((*was).clone())));
        call(&b, "place", json!({"sources": [{"kind": "compound", "timeline": format!("timeline:{other}")}], "mode": mode, "at": format!("{frame}f")}));
        assert_eq!(brief(&r.p()), brief(&b.engine.doc.snapshot()), "{part} {mode} at {frame}");
        let starts: Vec<i64> = r.p().active().unwrap().video[0].clips.iter().map(|c| FrameRate::new(25, 1).to_frame(c.start)).collect();
        let want: Vec<i64> = match (mode, frame) {
            ("insert", f) => vec![0, 50, f, f + 25, 150],
            (_, f) if f < 88 => vec![0, 50, 75, 150],
            _ => vec![0, 50, 125, 250],
        };
        assert_eq!(starts, want, "{part} {mode} at {frame}");
        assert!(r.h.tree().nodes.iter().any(|n| n.path.contains("overview")));
        r.run("command edit.undo");
        assert_eq!(brief(&r.p()), brief(&was));
    }
}
/// The quick strip is a switch; it shows the chosen clip's transform, crop, speed, stabilisation, colour and sound, what is typed there is the parameter of the
/// clip, and where there is nothing to change it says why.
#[test]
fn the_quick_strip() {
    let mut r = Rig::new(Page::Edit, |app| {
        call(app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [64, 36]}));
        call(app, "place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "50f"}, "mode": "append", "track": "V1"}));
        call(app, "place", json!({"source": {"kind": "title", "preset": "basic", "duration": "50f"}, "mode": "append", "track": "V1"}));
    });
    let there = |r: &Rig| r.h.tree().nodes.iter().any(|n| n.path.contains("quick/group") && !n.visible.is_empty());
    assert!(!there(&r));
    r.run("command view.quickStrip");
    assert!(there(&r));
    let c = r.p().active().unwrap().video[0].clips[0].id;
    r.sh.s.sel.set(vec![Obj::Clip(c)]);
    r.settle();
    let value = |r: &Rig, id: &str| {
        let p = r.p();
        let c = p.active().unwrap().clip(c).unwrap().clone();
        c.video.value(schemas::clip_video(), id, Time::ZERO)
    };
    let pick = |r: &mut Rig, n: usize| {
        let seg = r.node(|n| n.path.ends_with("quick/group"), "the groups");
        let x = r.h.tree().nodes.iter().filter(|n| n.path.contains("quick/group/")).nth(n).map(|n| n.path.clone());
        match x {
            Some(p) => r.run(&format!("click {p}")),
            None => panic!("{seg:?}\n{}", r.h.dump()),
        }
    };
    let field = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("quick/") && n.path.contains(id) && !n.visible.is_empty()).map(|n| n.path.clone());
    // every group has its parameters, and no other
    for (n, ids) in [(0, &["position", "zoom", "rotation", "opacity"][..]), (1, &["crop"]), (2, &["speed"]), (3, &["clip.stabilize"]), (4, &["grade.auto"]), (5, &[])] {
        pick(&mut r, n);
        for id in ids {
            assert!(field(&r, id).is_some(), "group {n}: {id}\n{}", r.h.dump());
        }
    }
    let why = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("quick/why")).map(|n| n.label.clone());
    assert_eq!(why(&r).as_deref(), Some("It has no sound"));
    pick(&mut r, 0);
    let p = field(&r, "rotation").unwrap();
    r.run(&format!("dblclick {p}\nkey cmd+a\ntype 12\nkey enter"));
    assert_eq!(value(&r, "rotation")[0], 12.0);
    r.run("command edit.undo");
    assert_eq!(value(&r, "rotation")[0], 0.0);
    // nothing chosen and the playhead behind everything
    r.sh.s.sel.set(vec![]);
    r.run("command go.end\ncommand step.forward");
    r.settle();
    let _ = why(&r);
    r.run("command view.quickStrip");
    assert!(!there(&r));
}
/// Four scenes are found and listed; one is left out, a press shows its place, and the subclips and the timeline are of those that were chosen. Another
/// sensitivity looks again. The list is of its recording: another one does not show it.
#[test]
fn scenes_are_looked_through() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.canonicalize().unwrap().join("four-scenes-window.mov");
    if !f.exists() {
        let tmp = f.with_file_name(format!("tmp{}-four.mov", std::process::id()));
        let mut c = std::process::Command::new("ffmpeg");
        c.args(["-v", "error", "-y"]);
        for src in ["testsrc=size=320x180:rate=25", "smptebars=size=320x180:rate=25", "mandelbrot=size=320x180:rate=25", "color=c=darkgreen:size=320x180:rate=25"] {
            c.args(["-f", "lavfi", "-t", "0.8", "-i", src]);
        }
        let ok = c.args(["-filter_complex", "[0:v][1:v][2:v][3:v]concat=n=4:v=1:a=0,format=yuv422p10le", "-threads", "4", "-c:v", "prores_ks", "-profile:v", "1"]).arg(&tmp).status().is_ok_and(|s| s.success());
        if !ok {
            return pn_base::skips::missing("ffmpeg");
        }
        std::fs::rename(&tmp, &f).unwrap();
    }
    let mut r = Rig::new(Page::Media, |app| {
        call(app, "media_import", json!({"paths": [f]}));
    });
    let m = r.p().media.values().next().unwrap().id;
    r.sh.s.sel.set(vec![Obj::Media(m)]);
    r.settle();
    assert!(r.h.ui.cmds.reason("media.sceneSubclips").is_some(), "nothing was detected yet");
    r.run("command media.scenes");
    r.until("the list", |r| r.sh.s.win.scenes.rows.len() == 3);
    r.settle();
    assert_eq!(r.sh.s.win.scenes.rows.iter().map(|x| x.frame).collect::<Vec<_>>(), [20, 40, 60]);
    assert!(r.p().media.len() == 1 && r.p().sequences.is_empty(), "looking changes nothing");
    let rows: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Row && n.path.contains("scene.")).map(|n| n.path.clone()).collect();
    assert_eq!(rows.len(), 3, "{}", r.h.dump());
    for _ in 0..20 {
        if r.h.tree().nodes.iter().any(|n| n.path == rows[2] && !n.visible.is_empty()) {
            break;
        }
        r.run("scroll media/inspector/body/scroll 0 -80");
    }
    r.run(&format!("click {}", rows[1]));
    let pos = r.app.engine.source.position();
    assert_eq!(FrameRate::new(25, 1).to_frame_round(pos), 40);
    // the second is left out
    let b = r.h.tree().nodes.iter().find(|n| n.path.contains("use.1")).map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {b}"));
    assert_eq!(r.sh.s.win.scenes.chosen().len(), 2);
    r.run("command media.sceneTimeline");
    r.until("a timeline that is cut there", |r| r.p().active().is_some_and(|q| q.video[0].clips.len() == 3));
    let starts: Vec<i64> = r.p().active().unwrap().video[0].clips.iter().map(|c| FrameRate::new(25, 1).to_frame_round(c.start)).collect();
    assert_eq!(starts, [0, 20, 60]);
    r.run("command media.sceneSubclips");
    r.until("subclips", |r| r.p().media.len() == 4);
    let mut ends: Vec<i64> = r.p().media.values().filter_map(|m| m.limit).map(|l| FrameRate::new(25, 1).to_frame_round(l[1])).collect();
    ends.sort();
    assert_eq!(ends, [20, 60, 80]);
    // another project has no list
    call(&r.app, "project", json!({"op": "new", "name": "x", "discard": true}));
    r.settle();
    assert!(r.h.ui.cmds.reason("media.sceneSubclips").is_some());
}
/// Every group of the quick strip has the parameters that it names, of a clip with picture, sound and a grade, and what is typed there is the parameter (judged on
/// fcab7fa9: the groups themselves are called `quick/group/speed` and the like, and are no parameters).
#[test]
fn the_quick_strip_has_what_it_names() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.canonicalize().unwrap().join("quick-strip.mov");
    if !f.exists() {
        let tmp = f.with_file_name(format!("tmp{}-quick.mov", std::process::id()));
        let ok = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=100", "-f", "lavfi", "-i", "sine=440:d=4:r=48000", "-threads", "4", "-c:v", "prores_ks", "-profile:v", "1", "-c:a", "pcm_s16le", "-shortest"])
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return pn_base::skips::missing("ffmpeg");
        }
        std::fs::rename(&tmp, &f).unwrap();
    }
    let mut r = Rig::new(Page::Edit, |app| {
        let m = call(app, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        call(app, "timeline", json!({"op": "from_media", "media": [m], "name": "Main"}));
    });
    let p = r.p();
    let q = p.active().unwrap();
    let (c, a) = (q.video[0].clips[0].id, q.audio[0].clips[0].id);
    call(&r.app, "grade_node", json!({"op": "add", "clip": format!("clip:{c}")}));
    r.run("command view.quickStrip");
    r.sh.s.sel.set(vec![Obj::Clip(c)]);
    r.settle();
    let field = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("quick/") && !n.path.contains("quick/group") && !n.path.contains("clip.speed") && n.path.rsplit('/').any(|x| x.contains(id)) && !n.visible.is_empty()).map(|n| n.path.clone());
    let mut missing = vec![];
    for (n, ids) in [(0, &["position", "zoom", "rotation", "opacity"][..]), (1, &["crop"]), (2, &["speed", "reverse"]), (4, &["exposure", "contrast", "saturation", "temp"]), (5, &["volume", "pan", "fade_in", "fade_out"])] {
        let x = r.h.tree().nodes.iter().filter(|n| n.path.contains("quick/group/")).nth(n).map(|n| n.path.clone()).unwrap();
        r.run(&format!("click {x}"));
        missing.extend(ids.iter().filter(|id| field(&r, id).is_none()).map(|id| format!("{}: {id}", x.rsplit('/').next().unwrap())));
    }
    assert!(missing.is_empty(), "not there: {missing:?}");
    // typed, it is the parameter
    let x = r.h.tree().nodes.iter().filter(|n| n.path.contains("quick/group/")).nth(5).map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {x}"));
    let v = field(&r, "volume").unwrap();
    r.run(&format!("dblclick {v}\nkey cmd+a\ntype -6\nkey enter"));
    assert_eq!(r.p().active().unwrap().clip(a).unwrap().audio.float(schemas::clip_audio(), "volume", Time::ZERO), -6.0);
    let x = r.h.tree().nodes.iter().filter(|n| n.path.contains("quick/group/")).nth(2).map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {x}"));
    let v = field(&r, "speed").unwrap();
    r.run(&format!("dblclick {v}\nkey cmd+a\ntype 50\nkey enter"));
    assert_eq!(r.p().active().unwrap().clip(c).unwrap().speed, 0.5);
}
