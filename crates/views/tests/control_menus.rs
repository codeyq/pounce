//! A right press on any control opens a menu, and nothing else (ui-input, G-24): that of the object, of the parameter, or of the control itself, with its
//! command, and the reason where it cannot be used.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::{Obj, PAGES, Page, Shell};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

const W: f32 = 1728.0;
const H: f32 = 1117.0;
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    /// Generated clips, a title, sound with a gate and a compressor, a second track, an effect, a grade, a marker.
    fn new(lang: Lang) -> Rig {
        Rig::sized(lang, W, H)
    }
    fn sized(lang: Lang, w: f32, height: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        let mut clips = vec![];
        for _ in 0..3 {
            clips.push(call("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "2"}, "mode": "append"}))["video"][0].clone());
        }
        call("title", json!({"op": "add", "text": "Title", "at": 0, "dur": "2"}));
        call("track", json!({"op": "add", "kind": "audio"}));
        call("param_set", json!({"target": "track:A1", "values": {"gate_on": true, "comp_on": true}}));
        call("fx", json!({"op": "add", "clips": [clips[0]], "type": "gaussian_blur"}));
        call("grade_node", json!({"op": "add", "clip": clips[0], "kind": "corrector"}));
        call("marker", json!({"op": "add", "at": "1s", "name": "m"}));
        let mut h = Headless::new(w, height, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, _home };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    fn page(&mut self, p: Page) {
        self.h.ui.run(&format!("page.{}", p.id()));
        self.settle();
    }
    /// Every section of the inspector is open.
    fn open(&mut self) {
        for _ in 0..3 {
            for k in pn_views::inspector::grid::known(&mut self.h.ui) {
                self.h.ui.persist.set_bool(&format!("section/{k}"), true);
            }
            self.step();
        }
    }
    fn choose(&mut self, o: &Option<Obj>) {
        match o {
            Some(o) => self.sh.s.click(o.clone(), None),
            None => {
                self.sh.s.sel.clear();
                self.sh.s.sub.clear()
            }
        }
        self.settle();
    }
    /// What is worked on, one after the other, by what it is called.
    fn subjects(&self) -> Vec<(&'static str, Option<Obj>)> {
        let q = self.sh.s.seq().unwrap();
        vec![
            ("nothing", None),
            ("a clip", Some(Obj::Clip(q.video[0].clips[0].id))),
            ("a title", q.video.last().unwrap().clips.first().map(|c| Obj::Clip(c.id))),
            ("a track", Some(Obj::Track(q.video[0].id))),
            ("a sound track", Some(Obj::Track(q.audio[0].id))),
            ("a marker", q.markers.first().map(|m| Obj::Marker(m.id))),
            ("the timeline", Some(Obj::Timeline(q.id))),
            ("the project", Some(Obj::Project)),
            ("the application", Some(Obj::App)),
        ]
    }
    fn press(&mut self, at: Vec2, b: MouseButton) {
        self.run(&format!("mouse {} {}", at.x, at.y));
        self.h.event(Event::MouseDown { pos: at, button: b, clicks: 1 });
        self.step();
        self.h.event(Event::MouseUp { pos: at, button: b });
        self.step();
    }
    /// Entries of the menu that is open: (id, what it says, why not).
    fn menu(&self) -> Vec<(String, String, String)> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem).map(|n| (n.path.rsplit('/').next().unwrap().to_string(), n.label.clone(), n.reason.clone())).collect()
    }
    fn close(&mut self) {
        for _ in 0..4 {
            if !self.h.ui.any_popup() {
                return;
            }
            self.run("key escape");
            self.step();
        }
    }
    fn find(&self, path: &str) -> Node {
        self.h.tree().nodes.iter().find(|n| n.path == path || n.path.ends_with(path)).cloned().unwrap_or_else(|| panic!("{path} is not there: {:?}", self.h.tree().nodes.iter().map(|n| &n.path).filter(|p| p.contains(path.rsplit('/').next().unwrap())).collect::<Vec<_>>()))
    }
}
/// What a hand acts on.
fn acts(r: Role) -> bool {
    use Role::*;
    matches!(
        r,
        Button | Toggle | Checkbox | Radio | Switch | Slider | Knob | Fader | Meter | Field | TextArea | Number | Timecode | Dropdown | Tab | Row | TreeItem | Header | GridItem | Splitter | Color | Wheel | Curve | Canvas | Node | Key | Ruler
    )
}
#[test]
fn every_control_has_a_menu() {
    let mut r = Rig::new(Lang::En);
    let mut tried: BTreeMap<String, (bool, String)> = BTreeMap::new();
    let (mut none, mut changed) = (vec![], vec![]);
    for page in PAGES {
        r.page(page);
        let subjects: Vec<_> = r.subjects().into_iter().filter(|x| page == Page::Edit || x.0 == "a clip" || page == Page::Audio && x.0 == "a sound track").collect();
        for (what, o) in subjects {
            r.choose(&o);
            r.open();
            let mut seen = BTreeSet::new();
            loop {
                // (each kind of control once: what differs in a number alone is the same control of another thing)
                let next = r.h.tree().nodes.iter().find_map(|n| {
                    let kind: String = format!("{page:?} {}", n.path.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect::<String>());
                    let v = n.visible;
                    (acts(n.role) && v.w > 4.0 && v.h > 4.0 && v.x >= 0.0 && v.r() <= W && !seen.contains(&kind)).then(|| (kind, n.clone()))
                });
                let Some((kind, n)) = next else { break };
                seen.insert(kind.clone());
                if tried.contains_key(&kind) {
                    continue;
                }
                let (before, sel) = (r.sh.s.app.engine.doc.revision(), r.sh.s.sel.to_vec());
                // (a place of it where nothing else lies)
                let p = n.visible.center();
                r.press(p, MouseButton::Right);
                let has = !r.menu().is_empty();
                // a right press on something that another thing covers there is one on that other thing
                if !has {
                    none.push(format!("{what}: {kind} ({:?} '{}')", n.role, n.label));
                }
                if r.sh.s.app.engine.doc.revision() != before {
                    changed.push(kind.clone());
                }
                tried.insert(kind, (has, n.label.clone()));
                r.close();
                if r.sh.s.sel.to_vec() != sel || r.sh.s.page != page {
                    r.sh.s.page = page;
                    r.choose(&o);
                }
            }
        }
    }
    println!("{} controls", tried.len());
    assert!(changed.is_empty(), "a right press changed something: {changed:#?}");
    assert!(none.is_empty(), "{} of {} have no menu:\n{}", none.len(), tried.len(), none.join("\n"));
    assert!(tried.len() > 500, "{}", tried.len());
    pn_ui::i18n::set_thread_lang(None);
}
/// The handles in the graphs of gate and compressor have the menu of their parameter.
#[test]
fn handles_of_graphs_are_their_parameters() {
    let mut r = Rig::sized(Lang::En, 4400.0, 4200.0);
    r.page(Page::Audio);
    let t = r.subjects().into_iter().find(|x| x.0 == "a sound track").unwrap().1;
    r.choose(&t);
    r.open();
    let mut seen = vec![];
    for id in ["comp_threshold", "comp_ratio", "gate_range", "gate_threshold"] {
        let all: Vec<Node> = r.h.tree().nodes.iter().filter(|n| n.addr.ends_with(&format!(".{id}")) && n.visible.w > 4.0 && n.visible.h > 4.0).cloned().collect();
        for n in all {
            // the handle is small: a row of the parameter is wide
            r.press(n.visible.center(), MouseButton::Right);
            let m = r.menu();
            assert!(m.iter().any(|x| x.0 == "object.reset") && m.iter().any(|x| x.0 == "keyframe.set"), "{} at {:?}: {m:?}", n.path, n.rect);
            seen.push((id, n.rect.w < 20.0));
            r.close();
        }
    }
    // the line of the threshold, away from its handle, is the same parameter
    let h = r.h.tree().nodes.iter().find(|n| n.addr.ends_with(".comp_threshold") && n.rect.w < 20.0 && n.visible.h > 4.0).map(|n| n.visible.center()).unwrap();
    r.press(vec2(h.x, h.y - 90.0), MouseButton::Right);
    let m = r.menu();
    assert!(m.iter().any(|x| x.0 == "object.reset") && m.iter().any(|x| x.0 == "keyframe.set"), "the line: {m:?}");
    r.close();
    assert!(seen.iter().filter(|s| s.1).count() >= 3, "handles were pressed: {seen:?}");
    pn_ui::i18n::set_thread_lang(None);
}
/// What the menu of a control offers does what it says.
#[test]
fn what_the_menu_of_a_control_does() {
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang);
        // a button that runs a command has that command in its menu, under its name
        let n = r.find("edit/viewer/transport/play.toggle");
        r.press(n.visible.center(), MouseButton::Right);
        let m = r.menu();
        assert!(m.iter().any(|x| x.0 == "play.toggle") && m.iter().any(|x| x.0 == "control.address") && m.iter().any(|x| x.0 == "app.palette"), "{lang:?}: {m:?}");
        r.run("key escape");
        r.step();
        // one without a command is pressed from it
        let n = r.find("top/panels");
        r.press(n.visible.center(), MouseButton::Right);
        let m = r.menu();
        let press = m.iter().find(|x| x.0 == "control.press").unwrap_or_else(|| panic!("{lang:?}: {m:?}"));
        assert_eq!(press.1, if lang == Lang::En { "Press" } else { "按下" });
        let at = r.find("control.press").visible.center();
        r.press(at, MouseButton::Left);
        r.step();
        assert!(r.h.ui.any_popup() && r.find("top/panels").path == n.path && r.menu().iter().all(|x| x.0 != "control.press"), "{lang:?}: it was pressed: {:?}", r.menu());
        r.close();
        // its address is the one that an agent presses it by
        r.press(n.visible.center(), MouseButton::Right);
        let at = r.find("control.address").visible.center();
        r.press(at, MouseButton::Left);
        r.step();
        assert_eq!(pn_ui::core::platform::Platform::clipboard_text(r.h.platform()).as_deref(), Some(n.path.as_str()));
        // one that cannot be used says why
        let off = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.flags.has(Flags::UNAVAILABLE) && !n.reason.is_empty() && n.visible.w > 8.0 && n.visible.h > 8.0 && !n.path.contains("inspector")).cloned();
        if let Some(n) = off {
            r.press(n.visible.center(), MouseButton::Right);
            let m = r.menu();
            assert!(m.iter().any(|x| x.2 == n.reason), "{lang:?}: {} says {m:?}, not {}", n.path, n.reason);
            r.close();
        }
        // a field: all of it is copied, cut and put back
        let n = r.find("edit/browser/pool/search");
        r.run(&format!("click {}\ntype boats", n.path));
        for (what, left) in [("control.selection.all", "boats"), ("control.object.cut", ""), ("control.object.paste", "boats")] {
            let n = r.find("edit/browser/pool/search");
            r.press(n.visible.center(), MouseButton::Right);
            let at = r.find(what).visible.center();
            r.press(at, MouseButton::Left);
            r.step();
            r.step();
            assert_eq!(r.find("edit/browser/pool/search").value, left, "{lang:?}: {what}");
        }
    }
    pn_ui::i18n::set_thread_lang(None);
}
