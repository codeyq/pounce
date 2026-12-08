//! b-face7 (ui-input): what has a number to type is typed by a double click; what has none (sizes and places of the view) goes back to what it came with.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::{Headless, Lang, Node, Role, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    /// Three generated clips with a title over them, on a page.
    fn new(page: Page) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        let call = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "T", "rate": "25", "size": [320, 180], "discard": true}));
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180], "video_tracks": 2, "audio_tracks": 2}));
        for g in ["smpte_bars", "gradient", "solid"] {
            call("place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}));
        }
        call("title", json!({"op": "add", "text": "x", "at": 0, "dur": 2}));
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..6 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn nodes(&self, f: impl Fn(&Node) -> bool) -> Vec<Node> {
        self.h.tree().nodes.iter().filter(|n| f(n) && n.visible.w > 0.2 && n.visible.h > 0.2).cloned().collect()
    }
    fn at(&self, path: &str) -> Node {
        self.h.tree().find(path).unwrap_or_else(|| panic!("{path}\n{}", self.h.dump())).clone()
    }
    fn pull(&mut self, path: &str, d: Vec2) {
        self.run(&format!("drag {path} {} {} 6\nwait 0.6", d.x, d.y));
    }
    fn twice(&mut self, path: &str) {
        self.run(&format!("dblclick {path}\nwait 0.6"));
    }
}
/// Every divider and grip of sizes, on every page: pulled, and back by a double click. (One that cannot be pulled anywhere there is not counted.)
#[test]
fn every_divider_goes_back() {
    let (mut pulled, mut bad) = (vec![], vec![]);
    for page in [Page::Media, Page::Edit, Page::Color, Page::Audio, Page::Deliver] {
        let mut r = Rig::new(page);
        let all: Vec<String> = r.nodes(|n| n.role == Role::Splitter).into_iter().map(|n| n.path).collect();
        assert!(!all.is_empty(), "{page:?}");
        for p in all {
            let was = r.at(&p).rect;
            for d in [vec2(-40.0, -40.0), vec2(40.0, 40.0)] {
                r.pull(&p, d);
                let now = r.at(&p).rect;
                if (now.x - was.x).abs() < 4.0 && (now.y - was.y).abs() < 4.0 && (now.w - was.w).abs() < 4.0 {
                    continue;
                }
                pulled.push(p.clone());
                r.twice(&p);
                let back = r.at(&p).rect;
                if (back.x - was.x).abs() > 1.0 || (back.y - was.y).abs() > 1.0 {
                    bad.push(format!("{page:?} {p}: {was:?} {now:?} {back:?}"));
                    break;
                }
            }
        }
    }
    pulled.dedup();
    assert!(bad.is_empty() && pulled.len() > 12, "{pulled:#?}\n{}", bad.join("\n"));
    for part in ["divider", "headers", "height", "split."] {
        assert!(pulled.iter().any(|p| p.contains(part)), "{part}: {pulled:#?}");
    }
}
/// The zoom of the timeline goes back to where everything is seen, also by the ends of the overview; the size of cards and the width of a column to what they came with.
#[test]
fn what_is_seen_goes_back() {
    let mut r = Rig::new(Page::Edit);
    let scale = |r: &Rig| (r.sh.s.tl.scale, r.sh.s.tl.origin);
    let zoom = r.nodes(|n| n.role == Role::Slider && n.path.ends_with("/zoom"))[0].path.clone();
    r.twice(&zoom);
    let all = scale(&r);
    r.pull(&zoom, vec2(30.0, 0.0));
    let near = scale(&r);
    assert!(near.0 > all.0 * 1.5, "{near:?} {all:?}");
    let end = r.nodes(|n| n.role == Role::Splitter && n.path.ends_with("/end"));
    if let Some(e) = end.first() {
        r.twice(&e.path.clone());
        assert!(scale(&r).0 < near.0 * 0.8, "the end of the overview: {:?}", scale(&r));
    }
    r.twice(&zoom);
    assert_eq!(scale(&r), all);
    let mut r = Rig::new(Page::Media);
    let size = r.nodes(|n| n.role == Role::Slider && n.path.ends_with("/size"));
    assert!(!size.is_empty(), "{}", r.h.dump());
    let (p, was) = (size[0].path.clone(), size[0].value.clone());
    r.pull(&p, vec2(14.0, 0.0));
    assert_ne!(r.at(&p).value, was);
    r.twice(&p);
    assert_eq!(r.at(&p).value, was);
}
/// The line of a comparison: to the middle of the picture.
#[test]
fn the_line_of_a_comparison_goes_back() {
    let mut r = Rig::new(Page::Color);
    r.sh.s.viewer.set_wipe(pn_views::viewer::Wipe::Vertical);
    r.run("command viewer.compare\nwait 0.3");
    let line = |r: &Rig| (r.sh.s.viewer.line.x, r.sh.s.viewer.line.y);
    assert_eq!(line(&r), (0.5, 0.5));
    let grip = r.nodes(|n| n.path.ends_with("wipe/grip"));
    assert!(!grip.is_empty(), "{}", r.h.dump());
    let p = grip[0].path.clone();
    r.pull(&p, vec2(90.0, 0.0));
    assert!(line(&r).0 > 0.55, "{:?}", line(&r));
    r.twice(&p);
    assert_eq!(line(&r), (0.5, 0.5));
}
/// A value that has a number is typed by a double click, wherever on it that is, and is not reset by it; the dot beside it does that.
#[test]
fn a_value_is_typed() {
    let mut r = Rig::new(Page::Edit);
    let c = r.sh.s.app.project().active().unwrap().video[0].clips[0].id;
    r.sh.s.click(pn_views::Obj::Clip(c), None);
    r.settle();
    let row = r.nodes(|n| n.role == Role::Group && n.reset && n.addr == format!("clip:{c}.opacity"))[0].path.clone();
    let slider = r.nodes(|n| n.role == Role::Slider && n.path.starts_with(&row))[0].path.clone();
    let now = |r: &Rig| r.sh.s.app.project().active().unwrap().clip(c).unwrap().video.float(pn_model::schemas::clip_video(), "opacity", Time::ZERO);
    r.run(&format!("dblclick {slider}\nkey cmd+a\ntype 40\nkey enter"));
    assert_eq!(now(&r), 40.0);
    r.run(&format!("dblclick {slider}\nkey escape"));
    assert_eq!(now(&r), 40.0, "not reset");
    r.run(&format!("click {row}/modified"));
    assert_eq!(now(&r), 100.0);
}
