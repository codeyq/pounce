//! ui-workspaces: panels in windows of their own, pages that are not shown, layouts that come with Pounce and those that are kept, by hand and by agents; what is
//! loaded is, to the pixel, what was kept.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::Display;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Role, Ui};
use pn_views::layout::{self, PanelId};
use pn_views::{Page, Shell, workspaces};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    sh: Shell,
    h: Headless,
    _home: Home,
}
fn two() -> Vec<Display> {
    let d = |id, main, w, h, scale| Display { id, name: format!("Display {id}"), size: vec2(w, h), scale, main, hz: 60.0, headroom: 1.0, now: 1.0, reference: 0.0 };
    vec![d(1, true, 1728.0, 1117.0, 2.0), d(2, false, 1280.0, 720.0, 1.0)]
}
/// The same picture; where it is not.
#[track_caller]
fn same(a: &[u8], b: &[u8], w: u32, what: &str) {
    let mut r = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for (i, (x, y)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate().filter(|(_, (x, y))| x != y) {
        let _ = (x, y);
        let (px, py) = ((i as u32 % w) as i32, (i as u32 / w) as i32);
        r = [r[0].min(px), r[1].min(py), r[2].max(px), r[3].max(py)];
    }
    assert!(r[0] == i32::MAX && a.len() == b.len(), "{what}: not the same in {r:?}");
}
impl Rig {
    fn new() -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = Home::new();
        let mut p = Project::default();
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: R.from_frame(1000), ..Default::default() };
        c.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.5, 0.5, 0.5, 1.0], None).unwrap();
        let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
        p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.engine.sound.set_silent();
        *sh.s.app.ui.write() = Some(sh.host.clone());
        let mut h = Headless::new(1728.0, 1077.0, 1.0);
        h.platform().inset = 84.0;
        h.platform().displays = two();
        let mut r = Rig { sh, h, _home };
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
    fn windows(&mut self) -> Vec<String> {
        self.h.platform().windows.iter().map(|w| w.key.clone()).collect()
    }
    /// Panels that are in the main window, by name.
    fn panels(&self) -> Vec<&'static str> {
        layout::ALL.iter().filter(|p| layout::shown(&self.h.ui, self.sh.s.page, **p)).map(|p| p.id()).collect()
    }
    /// What stands in the page bar.
    fn pages(&self) -> Vec<String> {
        let mut v: Vec<(f32, String)> = self.h.tree().nodes.iter().filter(|n| n.role == Role::Tab && n.path.starts_with("bottom/page.")).map(|n| (n.rect.x, n.path.trim_start_matches("bottom/page.").to_string())).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|x| x.1).collect()
    }
    /// As an agent has it done.
    fn agent(&mut self, a: Value) -> Result<Value, String> {
        let Rig { sh, h, .. } = self;
        let app = sh.s.app.clone();
        let t = std::thread::spawn(move || app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "ui_control", a).map(|o| o.json).map_err(|e| format!("{e:#}")));
        let since = Instant::now();
        while !t.is_finished() {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(2));
            assert!(since.elapsed() < Duration::from_secs(60), "the agent waits");
        }
        let r = t.join().unwrap();
        self.settle();
        r
    }
    /// The whole interface, without the clocks and counters of its two bars.
    fn picture(&mut self) -> Vec<u8> {
        // what was said is closed
        while let Some(x) = self.h.tree().nodes.iter().find(|n| n.path.contains("toast.") && n.path.ends_with("/close")).map(|n| n.path.clone()) {
            self.run(&format!("click {x}"));
        }
        self.run("mouse 864 2");
        for _ in 0..40 {
            self.step();
        }
        let _ = self.h.pixels().unwrap();
        let px = self.h.pixels().unwrap();
        let (w, h) = self.h.pixel_size();
        px[(w * 40 * 4) as usize..(w * (h - 32) * 4) as usize].to_vec()
    }
}
/// A panel gets a window from the menu of its header, leaves the pages that showed it and their room to what is beside it; closed, or with the button in it, it
/// is back on exactly those pages; its command brings it back too.
#[test]
fn a_panel_has_a_window_of_its_own() {
    let mut r = Rig::new();
    let before = r.panels();
    assert!(before.contains(&"inspector"), "{before:?}");
    let usual = r.picture();
    for close in ["its button", "the window", "the command", "the layout"] {
        let head = r.h.tree().nodes.iter().find(|n| n.path == "edit/meters/panel" && n.role == Role::Panel).map(|n| n.rect).unwrap_or_else(|| panic!("{}", r.h.dump()));
        // the right press on the header
        let at = vec2(head.x + head.w * 0.5, head.y + 10.0);
        for e in [pn_ui::core::Event::MouseMove { pos: at, delta: vec2(1.0, 0.0) }, pn_ui::core::Event::MouseDown { pos: at, button: pn_ui::core::MouseButton::Right, clicks: 1 }, pn_ui::core::Event::MouseUp { pos: at, button: pn_ui::core::MouseButton::Right }] {
            r.h.event(e);
            r.step();
        }
        r.settle();
        let item = r.h.tree().nodes.iter().find(|n| n.label == "In a window of its own").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{close}: no entry\n{}", r.h.dump()));
        r.run(&format!("click {item}"));
        assert_eq!(r.windows(), ["float.meters"], "{close}");
        assert!(!r.panels().contains(&"meters"), "{close}: {:?}", r.panels());
        match close {
            "its button" => {
                let b = r.h.tree().nodes.iter().find(|n| n.path.starts_with("float.meters/") && n.label == "Back into the page").map(|n| n.path.clone()).unwrap();
                r.run(&format!("click {b}"))
            }
            "the window" => {
                r.h.platform().windows[0].close = true;
                r.settle()
            }
            "the command" => r.run("command panel.meters"),
            _ => r.run("command layout.reset"),
        }
        assert!(r.windows().is_empty() && r.panels() == before, "{close}: {:?} {:?}", r.windows(), r.panels());
    }
    // one that several pages show: none of them has it, all of them have it again
    let there = |r: &Rig| Page::Media.id().len() > 0 && [Page::Media, Page::Edit, Page::Audio].iter().all(|p| layout::shown(&r.h.ui, *p, PanelId::Inspector));
    assert!(there(&r));
    r.agent(json!({"op": "set_view", "values": {"float.inspector": true}})).unwrap();
    assert_eq!(r.windows(), ["float.inspector"]);
    assert!([Page::Media, Page::Edit, Page::Audio].iter().all(|p| !layout::shown(&r.h.ui, *p, PanelId::Inspector)));
    assert_eq!(r.agent(json!({"op": "state"})).unwrap()["floating"], json!(["inspector"]));
    r.agent(json!({"op": "set_view", "values": {"float.inspector": false}})).unwrap();
    assert!(there(&r) && r.windows().is_empty());
    same(&usual, &r.picture(), r.h.pixel_size().0, "as it was before");
    // each that may have one shows itself in it
    for p in layout::FLOATS {
        layout::float(&mut r.h.ui, p, true);
        r.settle();
        assert_eq!(r.windows(), [format!("float.{}", p.id())]);
        assert!(r.h.tree().nodes.iter().filter(|n| n.path.starts_with(&format!("float.{}/", p.id()))).count() > 2, "{p:?} is empty:\n{}", r.h.dump());
        layout::float(&mut r.h.ui, p, false);
        r.settle();
    }
    assert!(r.windows().is_empty());
    // what is of the viewer and the timeline has none
    layout::float(&mut r.h.ui, PanelId::Timeline, true);
    r.settle();
    assert!(r.windows().is_empty());
}
/// Pages are taken out of the bar and put back, by the command, by the menu of the bar and by agents; one stays; a hidden page that is opened is in the bar while
/// it is open.
#[test]
fn pages_are_hidden_and_shown() {
    let mut r = Rig::new();
    let all = ["media", "edit", "color", "audio", "deliver", "photo"];
    assert_eq!(r.pages(), all);
    // those for some are asked for, and stay
    assert!(r.h.ui.cmds.reason("page.showAll").is_none());
    r.run("command page.cut");
    r.run("command page.compose");
    let every = ["media", "cut", "edit", "compose", "color", "audio", "deliver", "photo"];
    assert_eq!(r.pages(), every);
    assert!(r.h.ui.cmds.reason("page.showAll").is_some());
    r.run("command page.hide");
    assert_eq!(r.sh.s.page, Page::Cut, "the one before");
    r.run("command page.hide");
    r.run("command page.media");
    assert_eq!(r.pages(), all);
    r.sh.s.page = Page::Audio;
    r.settle();
    r.run("command page.hide");
    assert_eq!(r.pages(), ["media", "edit", "color", "deliver", "photo"]);
    assert_ne!(r.sh.s.page, Page::Audio);
    // its key opens it, and it is there while it is open
    r.run("command page.audio");
    assert_eq!((r.sh.s.page, r.pages().len()), (Page::Audio, 6));
    r.run("command page.edit");
    assert_eq!(r.pages(), ["media", "edit", "color", "deliver", "photo"]);
    // the menu of the bar
    let at = r.h.tree().find("bottom/page.edit").unwrap().rect.center();
    let menu = |r: &mut Rig, label: &str| {
        for e in [pn_ui::core::Event::MouseMove { pos: at, delta: vec2(1.0, 0.0) }, pn_ui::core::Event::MouseDown { pos: at, button: pn_ui::core::MouseButton::Right, clicks: 1 }, pn_ui::core::Event::MouseUp { pos: at, button: pn_ui::core::MouseButton::Right }] {
            r.h.event(e);
            r.step();
        }
        r.settle();
        let n = r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label == label).cloned().unwrap_or_else(|| panic!("no {label}\n{}", r.h.dump()));
        r.run(&format!("click {}", n.path));
        n.flags.has(Flags::CHECKED)
    };
    assert!(!menu(&mut r, "Audio"), "it says that it is hidden");
    assert_eq!(r.pages(), all);
    assert!(menu(&mut r, "Media"));
    assert_eq!(r.pages(), ["edit", "color", "audio", "deliver", "photo"]);
    for p in ["color", "audio", "deliver", "photo"] {
        r.agent(json!({"op": "set_view", "values": {format!("page.{p}"): false}})).unwrap();
    }
    assert_eq!(r.pages(), ["edit"]);
    let e = r.agent(json!({"op": "set_view", "values": {"page.edit": false}})).unwrap_err();
    assert!(e.contains("One page stays") && r.h.ui.cmds.reason("page.hide").is_some(), "{e}");
    assert_eq!(r.agent(json!({"op": "state"})).unwrap()["pages"], json!(["edit"]));
    r.run("command page.showAll");
    assert_eq!(r.pages(), every);
}
/// What is kept is, after everything else and after a new start, loaded as it was, to the pixel: splitters, panels, tabs, panels with windows, hidden pages and the
/// second window; one press takes it back.
#[test]
fn a_workspace_is_loaded_as_it_was_kept() {
    let mut r = Rig::new();
    r.run("command panel.mixer");
    r.run("command panel.browser");
    r.run("command view.quickStrip");
    for (k, v) in [("float.scopes", true), ("page.audio", false)] {
        r.agent(json!({"op": "set_view", "values": {k: v}})).unwrap();
    }
    let s = r.h.tree().nodes.iter().find(|n| n.role == Role::Splitter && n.path.contains("edit.rows")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("drag {s} 0 -60 6"));
    r.run("command window.second");
    let (mine, panels, pages, mut windows) = (r.picture(), r.panels(), r.pages(), r.windows());
    windows.sort();
    assert_eq!(windows, ["float.scopes", "second"]);
    r.agent(json!({"op": "set_view", "values": {"workspace.save": "Mine"}})).unwrap();
    assert_eq!(r.agent(json!({"op": "state"})).unwrap()["workspaces"]["used"], "Mine");
    // everything as delivered, all windows gone
    r.agent(json!({"op": "set_view", "values": {"workspace": "usual"}})).unwrap();
    assert!(r.windows().is_empty() && r.pages().len() == 6 && r.panels() != panels, "{:?} {:?}", r.windows(), r.panels());
    let other = r.picture();
    assert!(other != mine);
    // a new start
    let text = r.h.ui.persist.save();
    r.h.ui.persist = pn_ui::core::Persist::load(&text);
    r.agent(json!({"op": "set_view", "values": {"workspace": "Mine"}})).unwrap();
    let mut now = r.windows();
    now.sort();
    assert_eq!((r.panels(), r.pages(), now), (panels.clone(), pages, windows));
    same(&mine, &r.picture(), r.h.pixel_size().0, "to the pixel");
    r.run("command workspace.back");
    assert!(r.windows().is_empty());
    same(&other, &r.picture(), r.h.pixel_size().0, "and back");
    let e = r.agent(json!({"op": "set_view", "values": {"workspace": "Nobody's"}})).unwrap_err();
    assert!(e.contains("Mine") && e.contains("fast_cut"), "{e}");
    r.agent(json!({"op": "set_view", "values": {"workspace.remove": "Mine"}})).unwrap();
    assert!(workspaces::names(&r.h.ui).is_empty());
    r.run("command workspace.back");
    assert_eq!(workspaces::names(&r.h.ui), ["Mine"]);
}
/// The layout for fast cutting: Edit, the whole film above the part that is worked on, the quick strip, the Inspector's room for the picture.
#[test]
fn the_layout_for_fast_cutting() {
    let mut r = Rig::new();
    r.sh.s.page = Page::Color;
    r.settle();
    let before = r.h.ui.persist.save();
    r.run("command layout.fastCut");
    assert_eq!(r.sh.s.page, Page::Edit);
    let p = r.panels();
    assert!(p.contains(&"browser") && p.contains(&"viewer") && p.contains(&"timeline") && !p.contains(&"inspector"), "{p:?}");
    let t = r.h.tree();
    let of = |end: &str| t.nodes.iter().find(|n| n.path.ends_with(end) && !n.visible.is_empty()).map(|n| n.rect);
    let (over, strip) = (of("overview").expect("the overview"), of("quick/group").expect("the quick strip"));
    let tracks = t.nodes.iter().filter(|n| n.path.contains("edit/timeline") && n.role == Role::Ruler && !n.path.ends_with("overview")).map(|n| n.rect).next().expect("the ruler");
    // the overview has the whole film, the ruler a part of it as wide
    assert!((over.w - tracks.w).abs() < 220.0 && strip.y < tracks.y, "{over:?} {strip:?} {tracks:?}");
    r.run("command workspace.back");
    assert_eq!(r.h.ui.persist.save(), before);
}
/// Compact: letters as large as they were, less around them, so that more is seen (8.3).
#[test]
fn density_is_of_what_is_around_the_letters() {
    use pn_ui::theme::{N13, T11, T15};
    let mut r = Rig::new();
    let seen = |r: &mut Rig| -> (Vec<f32>, f32, usize) {
        let k = r.h.ui.opts.scale;
        let letters = [("Interface size 敏", T11), ("00:12:34:05", N13), ("Pounce", T15)].map(|(s, f)| r.h.ui.draw.text.width(s, f) * k).to_vec();
        let rows: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Group && n.path.contains("inspector") && n.addr.starts_with("clip:") && n.addr.contains('.') && n.visible.h > n.rect.h - 1.0).map(|n| n.rect).collect();
        let row = rows.iter().map(|r| r.h).fold(f32::MAX, f32::min) * k;
        (letters, row, rows.len())
    };
    let usual = seen(&mut r);
    assert!(usual.2 > 6, "{usual:?}");
    let picture = r.picture();
    r.agent(json!({"op": "set_view", "values": {"app.density": "compact"}})).unwrap();
    let compact = seen(&mut r);
    for (a, b) in usual.0.iter().zip(&compact.0) {
        assert!((a - b).abs() < 0.02 * a, "letters: {usual:?} {compact:?}");
    }
    assert!((compact.1 / usual.1 - 0.9).abs() < 0.01, "rows: {usual:?} {compact:?}");
    assert!(compact.2 as f32 >= 1.08 * usual.2 as f32, "more of them: {usual:?} {compact:?}");
    assert!(r.picture() != picture);
    // the interface size is of both
    r.agent(json!({"op": "set_view", "values": {"app.ui_scale": "110"}})).unwrap();
    let large = seen(&mut r);
    for (a, b) in usual.0.iter().zip(&large.0) {
        assert!((b / a - 1.1).abs() < 0.03, "letters: {usual:?} {large:?}");
    }
    assert!((large.1 / usual.1 - 0.99).abs() < 0.01, "rows: {usual:?} {large:?}");
    r.agent(json!({"op": "set_view", "values": {"app.ui_scale": "100", "app.density": "usual"}})).unwrap();
    assert_eq!(seen(&mut r), usual);
}
