//! b-point (C-59): pointing at something and the card beside it. ⌥⌘ held, the button, the right press; what the card says by itself; several things; larger and smaller ones; places in the
//! picture; what cannot be used; that pointing changes nothing, and that only the person points. (`b_point_places.rs` goes over every place of every page; asking the assistant is
//! crates/pounce/src/tests/b_point_ask.rs.) `BP_PICTURES=folder BP_LANG=en cargo test … pictures -- --ignored` makes the pictures.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn bare(lang: Lang, w: f32, hi: f32, k: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let mut h = Headless::new(w, hi, k);
        h.platform().inset = 84.0;
        Rig { sh: Shell::new(app.clone()), app, h, _home }
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// Three generated clips, a title, a track of sound, a node.
    fn new(lang: Lang) -> Rig {
        let mut r = Rig::bare(lang, 1440.0, 900.0, 1.0);
        r.call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        let mut clips = vec![];
        for _ in 0..3 {
            clips.push(r.call("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "2"}, "mode": "append"}))["video"][0].clone());
        }
        r.call("title", json!({"op": "add", "text": "Title", "at": 0, "dur": "2"}));
        r.call("grade_node", json!({"op": "add", "clip": clips[0], "kind": "corrector"}));
        r.step();
        let q = r.sh.s.seq().unwrap().clone();
        r.sh.s.page = Page::Edit;
        r.sh.s.click(Obj::Clip(q.video[0].clips[0].id), None);
        r.settle();
        r
    }
    fn step_by(&mut self, dt: f32) {
        let Rig { sh, h, .. } = self;
        h.step(dt, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn step(&mut self) {
        self.step_by(1.0 / 60.0)
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    fn page(&mut self, p: Page) {
        self.h.ui.run(&format!("page.{}", p.id()));
        self.settle()
    }
    fn mods(&mut self, m: Mods) {
        self.h.event(Event::Mods(m));
        self.step()
    }
    /// ⌥⌘ is held for so long, over this place.
    fn hold(&mut self, p: Vec2) {
        self.h.mouse_move(p.x - 10.0, p.y);
        self.step();
        self.mods(Mods::ALT | Mods::CMD);
        self.h.mouse_move(p.x, p.y);
        self.step();
        for _ in 0..4 {
            self.step_by(0.08)
        }
    }
    fn click(&mut self, p: Vec2) {
        self.h.mouse_move(p.x, p.y);
        self.step();
        self.h.mouse_down(p.x, p.y);
        self.step();
        self.h.mouse_up(p.x, p.y);
        self.step();
        self.step()
    }
    fn right(&mut self, p: Vec2) {
        self.h.mouse_move(p.x, p.y);
        self.step();
        self.h.event(Event::MouseDown { pos: p, button: MouseButton::Right, clicks: 1 });
        self.step();
        self.h.event(Event::MouseUp { pos: p, button: MouseButton::Right });
        self.step();
        self.step()
    }
    /// It is pointed at with the keys.
    fn point(&mut self, p: Vec2) {
        self.hold(p);
        self.click(p);
        self.mods(Mods::NONE);
        self.settle()
    }
    #[track_caller]
    fn at(&self, path: &str) -> Vec2 {
        let n = self.node(path).unwrap_or_else(|| panic!("no {path}\n{}", self.h.dump()));
        n.center()
    }
    fn node(&self, path: &str) -> Option<Node> {
        self.h.tree().nodes.iter().find(|n| n.path == path || n.path.ends_with(&format!("/{path}"))).cloned()
    }
    /// What the card says: the texts of it by their keys.
    fn card(&self) -> Vec<(String, String)> {
        self.h.tree().nodes.iter().filter(|n| n.path.starts_with("point/") && n.role == Role::Text).map(|n| (n.path["point/".len()..].to_string(), n.label.clone())).collect()
    }
    fn says(&self, key: &str) -> String {
        self.card().into_iter().find(|x| x.0 == key).map(|x| x.1).unwrap_or_default()
    }
    fn open(&self) -> bool {
        self.sh.s.win.point.open
    }
    fn key(&mut self, k: &str) {
        self.h.key(k);
        self.step();
        self.step()
    }
    fn save(&mut self, name: &str) {
        let dir = std::path::PathBuf::from(std::env::var("BP_PICTURES").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        self.h.save_png(dir.join(format!("{name}.png"))).unwrap()
    }
    /// The place of the first clip on the timeline.
    fn clip(&self) -> Vec2 {
        let id = self.sh.s.seq().unwrap().video[0].clips[0].id;
        let a = format!("clip:{id}");
        self.h.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == a && n.visible.w > 4.0).unwrap_or_else(|| panic!("no clip\n{}", self.h.dump())).center()
    }
}
/// ⌥⌘ held: after a quarter of a second over something that the pointer goes over, after half of one where it rests; it is framed and named; let go, it is over.
#[test]
fn held_keys_frame_and_name() {
    let mut r = Rig::new(Lang::En);
    let at = r.at("editbar/cut.split");
    let here = |r: &Rig| r.node("point/here").map(|n| n.label);
    r.h.mouse_move(at.x, at.y);
    r.step();
    r.mods(Mods::ALT | Mods::CMD);
    for _ in 0..4 {
        r.step_by(0.1);
        assert!(!r.h.ui.pointing() && here(&r).is_none(), "a pointer that rests waits half a second");
    }
    for _ in 0..2 {
        r.step_by(0.1)
    }
    assert_eq!(here(&r).as_deref(), Some("Button · Split"));
    // the next thing under the pointer, at once
    let q = r.at("editbar/place.insert");
    r.h.mouse_move(q.x, q.y);
    r.step();
    assert_eq!(here(&r).as_deref(), Some("Button · Insert"));
    r.mods(Mods::NONE);
    assert!(here(&r).is_none() && !r.h.ui.pointing() && !r.open());
    // with the pointer under way, a quarter
    r.mods(Mods::ALT | Mods::CMD);
    r.h.mouse_move(at.x, at.y);
    r.step_by(0.1);
    assert!(here(&r).is_none());
    for _ in 0..2 {
        r.step_by(0.1)
    }
    r.step();
    assert_eq!(here(&r).as_deref(), Some("Button · Split"));
    // a window that is left ends it
    r.h.event(Event::WindowFocus(false));
    r.step();
    assert!(!r.h.ui.pointing());
}
/// A shortcut with ⌥⌘ is that shortcut, and nothing is framed meanwhile or afterwards, however slowly it is pressed with the pointer at rest; a press or a drag with them is what it always was.
#[test]
fn shortcuts_and_drags_are_as_ever() {
    let mut r = Rig::new(Lang::En);
    let at = r.at("editbar/cut.split");
    r.h.mouse_move(at.x, at.y);
    r.step();
    let shown = |r: &Rig| pn_views::layout::shown(&r.h.ui, Page::Edit, pn_views::layout::PanelId::Inspector);
    for slow in [1, 4] {
        let was = shown(&r);
        r.mods(Mods::ALT | Mods::CMD);
        for _ in 0..slow {
            r.step_by(0.1);
            assert!(r.node("point/here").is_none());
        }
        r.h.event(Event::Key { key: Key::Char('2'), mods: Mods::ALT | Mods::CMD, repeat: false });
        r.step();
        for _ in 0..10 {
            r.step_by(0.1);
            assert!(r.node("point/here").is_none() && !r.h.ui.pointing(), "until they are let go");
        }
        r.h.event(Event::KeyUp { key: Key::Char('2'), mods: Mods::ALT | Mods::CMD });
        r.step_by(0.5);
        assert!(!r.h.ui.pointing());
        r.mods(Mods::NONE);
        assert_ne!(shown(&r), was, "the panel");
    }
    // pressed at once: ⌘-click takes the clip out of the choice, as ever
    r.settle();
    let c = r.clip();
    assert_eq!(r.sh.s.sel.len(), 1);
    r.mods(Mods::ALT | Mods::CMD);
    r.click(c);
    r.mods(Mods::NONE);
    assert!(!r.open() && r.sh.s.win.point.picks.is_empty());
    // held while something is dragged: the drag goes on
    let n = r.node("body/scroll/clip∕transform/rotation/value").unwrap().center();
    r.h.mouse_move(n.x, n.y);
    r.step();
    r.h.mouse_down(n.x, n.y);
    r.step();
    r.mods(Mods::ALT | Mods::CMD);
    for k in 1..12 {
        r.h.mouse_move(n.x + 4.0 * k as f32, n.y);
        r.step_by(0.1);
        assert!(!r.h.ui.pointing())
    }
    r.h.mouse_up(n.x + 44.0, n.y);
    r.step();
    r.mods(Mods::NONE);
    assert!(!r.open());
}
/// What the card says by itself, in both languages: a value, a clip, what cannot be used and why, a panel, a spot and a rectangle of the picture.
#[test]
fn the_card_says_what_it_is() {
    for lang in [Lang::En, Lang::Zh] {
        let en = lang == Lang::En;
        let mut r = Rig::new(lang);
        let pick = |a: &'static str, b: &'static str| if en { a } else { b };
        // a value: what it does, what it is set to, its range, how it is set
        let id = r.sh.s.seq().unwrap().video[0].clips[0].id;
        r.call("param_set", json!({"target": format!("clip:{id}"), "values": {"rotation": 12}}));
        r.settle();
        let p = r.at("body/scroll/clip∕transform/rotation/value");
        r.point(p);
        assert!(r.open());
        assert_eq!((r.says("kind"), r.says("name")), (pick("Parameter", "参数").into(), pick("Rotation", "旋转").into()), "{:?}", r.card());
        assert!(!r.says("does").is_empty() && r.says("value").contains("12") && r.says("value").contains(pick("default", "默认")), "{:?}", r.card());
        assert!(r.says("how").contains(pick("double-click", "双击")), "{:?}", r.card());
        r.key("escape");
        assert!(!r.open());
        // a clip
        let p = r.clip();
        r.point(p);
        assert_eq!(r.says("kind"), pick("Clip", "片段"));
        assert!(r.says("does").contains(pick("piece of footage", "一段画面")) && r.says("value").contains("00:00:00:00"), "{:?}", r.card());
        r.key("escape");
        // what cannot be used says why, and that can be asked about
        let p = r.at("editbar/place.insert");
        r.point(p);
        assert_eq!((r.says("name"), r.says("off")), (pick("Insert", "插入").into(), r.h.ui.cmds.reason("place.insert").unwrap().to_string()), "{:?}", r.card());
        assert!(r.node("point/point.t_off").is_some() && !r.says("does").is_empty());
        // (its key as keycaps, its place in the menus)
        assert!(r.says("menu").contains(pick("Clip", "片段")), "{:?}", r.card());
        r.key("escape");
        // the picture: a spot, and what lies there is larger
        let v = r.node("viewer/program").unwrap().rect;
        r.point(vec2(v.x + v.w * 0.31, v.y + v.h * 0.4));
        assert_eq!((r.says("kind"), r.says("name")), (pick("Picture", "画面").into(), pick("This spot", "这个位置").into()));
        let t = r.sh.s.win.point.picks[0].thing().picture.unwrap();
        assert!((t[0] - 0.31).abs() < 0.01 && (t[1] - 0.4).abs() < 0.01, "{t:?}");
        r.key("escape");
        // an empty place of a panel
        let t = r.sh.s.win.rect_of(pn_views::layout::PanelId::Inspector).unwrap();
        r.point(vec2(t.cx(), t.b() - 3.0));
        let l: Vec<String> = r.sh.s.win.point.picks[0].levels.iter().map(|t| t.name.clone()).collect();
        assert!(l.iter().any(|n| n == pick("Inspector", "检查器")) && l.last().unwrap() == pick("Edit page", "剪辑页"), "{l:?}");
        r.key("escape")
    }
}
/// ↑ is a larger thing, ↓ a smaller one: while pointing, and in the card while nothing is written.
#[test]
fn larger_and_smaller() {
    let mut r = Rig::new(Lang::En);
    let p = r.clip();
    r.hold(p);
    let here = |r: &Rig| r.node("point/here").map(|n| n.label).unwrap_or_default();
    let mut seen = vec![here(&r)];
    for _ in 0..4 {
        r.h.event(Event::Key { key: Key::Up, mods: Mods::ALT | Mods::CMD, repeat: false });
        r.step();
        r.step();
        seen.push(here(&r))
    }
    assert!(seen[0].starts_with("Clip · ") && seen[1].starts_with("Track · ") && seen.contains(&"Panel · Timeline".to_string()) && seen.last().unwrap() == "Page · Edit page", "{seen:?}");
    r.h.event(Event::Key { key: Key::Down, mods: Mods::ALT | Mods::CMD, repeat: false });
    r.step();
    r.step();
    assert_eq!(here(&r), seen[seen.iter().position(|x| x == seen.last().unwrap()).unwrap() - 1]);
    // (the clips are chosen by ⌥⌘↑ otherwise)
    assert_eq!(r.sh.s.sel.len(), 1);
    // another thing begins anew
    let q = r.at("editbar/cut.split");
    r.h.mouse_move(q.x, q.y);
    r.step();
    r.step();
    assert_eq!(here(&r), "Button · Split");
    r.h.mouse_move(p.x, p.y);
    r.step();
    r.click(p);
    r.mods(Mods::NONE);
    r.settle();
    assert_eq!(r.says("kind"), "Clip");
    r.key("up");
    assert_eq!(r.says("kind"), "Track");
    r.key("down");
    assert_eq!(r.says("kind"), "Clip");
    // (what is written is moved in)
    r.h.text("x");
    r.step();
    r.key("up");
    assert_eq!(r.says("kind"), "Clip")
}
/// ⇧ adds: each has its number on the window and in the card, the numbers are written with a press, and one can be taken out.
#[test]
fn several_things() {
    let mut r = Rig::new(Lang::En);
    let (a, b) = (r.clip(), r.at("editbar/cut.split"));
    r.hold(a);
    r.click(a);
    r.mods(Mods::ALT | Mods::CMD | Mods::SHIFT);
    r.click(b);
    r.settle();
    let names: Vec<String> = r.sh.s.win.point.picks.iter().map(|p| p.thing().kind.clone()).collect();
    assert_eq!(names, ["Clip", "Button"]);
    // the same again takes it out, and again puts it in
    r.click(b);
    assert_eq!(r.sh.s.win.point.picks.len(), 1);
    r.click(b);
    r.mods(Mods::NONE);
    r.settle();
    let n: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.starts_with("point/number")).map(|n| n.label.clone()).collect();
    assert_eq!(n, ["①", "②"], "{}", r.h.dump());
    let rows: Vec<Vec2> = r.h.tree().nodes.iter().filter(|n| n.path.starts_with("point/pick") && n.path.ends_with("/row")).map(|n| n.center()).collect();
    r.click(rows[1]);
    r.h.text(" then ");
    r.step();
    r.click(rows[0]);
    r.settle();
    assert_eq!(r.sh.s.win.point.text, "② then ①");
    // the numbers stay while it is written, also when something else is pressed
    let t = r.at("viewer/transport/timecode");
    r.click(vec2(t.x, t.y - 60.0));
    r.settle();
    assert!(r.open() && r.sh.s.win.point.text == "② then ①");
    let d = r.sh.s.win.point.data();
    assert!(d.len() == 2 && d[0]["n"] == 1 && d[1]["n"] == 2 && d[1]["command"] == "cut.split", "{d:?}");
    let x = r.h.tree().nodes.iter().find(|n| n.path.starts_with("point/pick") && n.path.ends_with("remove")).unwrap().center();
    r.click(x);
    r.settle();
    assert!(r.sh.s.win.point.picks.len() == 1 && r.sh.s.win.point.data()[0]["n"] == 1);
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.starts_with("point/number")), "one needs no number")
}
/// Esc, the cross and a press elsewhere close it; with something written in it, a press elsewhere does not. A press elsewhere is what it always is.
#[test]
fn it_closes() {
    let mut r = Rig::new(Lang::En);
    let (a, b, c) = (r.clip(), r.at("editbar/marker.add"), r.at("viewer/transport/step.forward"));
    r.point(a);
    let x = r.at("point/close");
    r.click(x);
    assert!(!r.open());
    r.point(a);
    let n = r.sh.s.seq().unwrap().markers.len();
    r.click(b);
    r.settle();
    assert!(!r.open() && r.sh.s.seq().unwrap().markers.len() == n + 1, "the press was a press");
    r.point(a);
    r.h.text("wait");
    r.step();
    r.click(c);
    r.settle();
    assert!(r.open() && r.sh.s.win.point.text == "wait");
    // what is opened meanwhile is closed first
    let m = r.at("top/panels");
    r.click(m);
    assert!(r.h.ui.any_popup());
    r.key("escape");
    assert!(r.open() && !r.h.ui.any_popup());
    r.key("escape");
    assert!(!r.open() && r.sh.s.win.point.text.is_empty() && r.sh.s.win.point.picks.is_empty());
    // the next one is empty
    r.point(a);
    assert!(r.open() && r.sh.s.win.point.text.is_empty() && r.node("point/message").unwrap().value.is_empty());
    r.key("escape");
    // also when it was left while it was typed into
    r.point(a);
    r.h.text("gone");
    r.step();
    r.key("escape");
    assert!(!r.open());
    r.point(a);
    assert!(r.open() && r.sh.s.win.point.text.is_empty() && r.node("point/message").unwrap().value.is_empty(), "{:?}", r.sh.s.win.point.text);
    r.key("escape");
    // what had been chosen still is: Esc was the card's
    assert!(!r.sh.s.sel.is_empty())
}
/// The button: until something was pressed, or Esc, or itself once more.
#[test]
fn by_the_button() {
    let mut r = Rig::new(Lang::En);
    let p = r.at("editbar/cut.split");
    let clips = |r: &Rig| r.sh.s.seq().unwrap().video[0].clips.len();
    let n = clips(&r);
    r.h.ui.run("assistant.point");
    r.settle();
    r.h.mouse_move(p.x, p.y);
    r.step();
    r.step();
    assert!(r.h.ui.pointing() && r.node("point/here").is_some());
    r.click(p);
    r.settle();
    assert!(r.open() && !r.h.ui.pointing() && clips(&r) == n, "once, and nothing was split");
    r.key("escape");
    r.h.ui.run("assistant.point");
    r.settle();
    r.key("escape");
    assert!(!r.h.ui.pointing() && !r.open() && !r.sh.s.sel.is_empty(), "Esc ends it and nothing else");
    r.h.ui.run("assistant.point");
    r.settle();
    r.h.ui.run("assistant.point");
    r.settle();
    assert!(!r.h.ui.pointing());
    // ⇧ goes on
    r.h.ui.run("assistant.point");
    r.settle();
    let c = r.clip();
    r.mods(Mods::SHIFT);
    r.click(c);
    r.click(p);
    assert!(r.h.ui.pointing() && r.sh.s.win.point.picks.len() == 2);
    r.mods(Mods::NONE);
    r.key("escape");
    assert!(!r.h.ui.pointing() && r.open(), "first the pointing, then the card");
    r.key("escape");
    assert!(!r.open())
}
/// While pointing the wheel scrolls, whatever is held; nothing is hovered, previewed or explained.
#[test]
fn scrolling_works() {
    let mut r = Rig::new(Lang::En);
    let c = r.clip();
    r.hold(c);
    assert!(r.h.ui.pointing());
    let was = (r.sh.s.tl.scale, r.h.ui.persist.save());
    for _ in 0..6 {
        r.h.event(Event::Scroll { pos: c, delta: vec2(0.0, 40.0), precise: true, phase: Phase::None });
        r.step()
    }
    assert_eq!((r.sh.s.tl.scale, r.h.ui.persist.save()), was, "⌘ with the wheel would zoom, ⌥ change the height");
    let l = r.node("inspector/body/scroll").unwrap();
    let first = r.node("clip∕transform/rotation").unwrap().rect.y;
    for _ in 0..6 {
        r.h.mouse_move(l.rect.cx(), l.rect.cy());
        r.h.event(Event::Scroll { pos: l.rect.center(), delta: vec2(0.0, -30.0), precise: true, phase: Phase::None });
        r.step()
    }
    assert!(r.node("clip∕transform/rotation").unwrap().rect.y < first - 40.0, "the inspector scrolled");
    assert!(!r.h.tree().nodes.iter().any(|n| n.role == Role::Tooltip || n.flags.has(Flags::HOVERED)), "nothing is hovered");
    r.mods(Mods::NONE)
}
/// Without a project the card says what Pounce knows, and that a project is needed to ask.
#[test]
fn without_a_project() {
    let mut r = Rig::bare(Lang::En, 1440.0, 900.0, 1.0);
    r.sh.s.open = false;
    r.settle();
    let b = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.visible.w > 20.0).unwrap().center();
    r.point(b);
    assert!(r.open() && !r.says("name").is_empty(), "{}", r.h.dump());
    assert!(r.says("note").contains("Open a project"), "{:?}", r.card());
    r.h.text("hello");
    r.step();
    r.key("enter");
    assert!(r.open() && r.h.ui.hint().contains("Open a project"))
}
/// What is refused can be asked about from where it is said.
#[test]
fn a_refusal_leads_to_the_card() {
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang);
        let Rig { sh, h, .. } = &mut r;
        sh.s.refused(&mut h.ui, "edit", None, "nothing is selected");
        r.settle();
        let t = r.h.tree().nodes.iter().find(|n| n.role == Role::Toast).unwrap().clone();
        let b = r.h.tree().nodes.iter().find(|n| n.path.contains("toast") && n.path.ends_with("/comment")).unwrap_or_else(|| panic!("{}", r.h.dump())).center();
        r.click(b);
        r.settle();
        assert!(r.open() && r.says("name") == t.label, "{:?} {}", r.card(), t.label);
        assert!(r.node("point/point.t_failed").is_some());
        assert_eq!(r.sh.s.win.point.data()[0]["said"], t.label);
        r.key("escape");
        // a command that says why it does nothing, in the hint line
        r.h.ui.run("place.insert");
        r.step();
        r.step();
        let said = r.h.ui.hint().to_string();
        assert!(!said.is_empty());
        let b = r.at("hint.ask");
        r.click(b);
        r.settle();
        assert!(r.open() && r.sh.s.win.point.data()[0]["said"] == said.as_str(), "{:?} {said}", r.card())
    }
}
/// What is for the eyes of the person alone is not told: neither shown in the card nor in what goes to an agent.
#[test]
fn secrets_are_not_told() {
    let mut r = Rig::new(Lang::En);
    let (mut key, mut plain) = ("sk-VERY-SECRET".to_string(), "boats".to_string());
    let (a, b) = (rect(500.0, 120.0, 200.0, 22.0), rect(500.0, 160.0, 200.0, 22.0));
    let mut got = vec![];
    let Rig { sh, h, .. } = &mut r;
    for _ in 0..2 {
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.ui(ui);
            TextField::new(Caption::keyed("stream-key", "Stream key")).secret().at(a).show(ui, &mut key);
            TextField::new(Caption::keyed("words", "Words")).at(b).show(ui, &mut plain);
            got = [a, b].iter().map(|x| pn_views::point::what::at(&sh.s, ui, x.center(), None).into_iter().map(|t| (pn_views::point::what::data(&sh.s, ui, 1, &t), format!("{:?}", pn_views::point::what::tell(&sh.s, ui, &t)))).collect::<Vec<_>>()).collect();
        });
    }
    assert_eq!(got[0][0].0["name"], "Stream key");
    assert!(got[0].iter().all(|(d, t)| !d.to_string().contains("SECRET") && !t.contains("SECRET")), "{:?}", got[0]);
    assert!(got[1][0].0["value"] == "boats", "what is no secret is told: {:?}", got[1][0])
}
/// How it is done is shown on a copy, without any agent; what cannot be used has no lesson.
#[test]
fn how_it_is_done() {
    let mut r = Rig::new(Lang::En);
    let rev = r.app.engine.doc.revision();
    let p = r.at("editbar/place.insert");
    r.point(p);
    assert!(r.node("point/lesson").is_none(), "what is grey is not shown");
    r.key("escape");
    for path in ["body/scroll/clip∕transform/rotation/value", "editbar/cut.split"] {
        if path.ends_with("split") {
            r.app.engine.playback.seek(pn_base::Time::from_secs(1.0), false);
            r.settle()
        }
        let p = r.at(path);
        r.point(p);
        let b = r.node("point/lesson").unwrap_or_else(|| panic!("{path}: {:?}", r.card())).center();
        r.click(b);
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while !(r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some() && !x.moves.is_empty()) && r.h.ui.in_world()) {
            assert!(std::time::Instant::now() < end, "{path}: no lesson: {:?} in world {} {:?}", r.sh.replay.as_ref().map(|x| (x.inner.is_some(), x.moves.len(), x.steps.len(), x.phase)), r.h.ui.in_world(), r.h.tree().nodes.iter().filter(|n| n.role == Role::Toast).map(|n| &n.label).collect::<Vec<_>>());
            r.step();
            std::thread::sleep(Duration::from_millis(5))
        }
        for _ in 0..90 {
            r.step();
            std::thread::sleep(Duration::from_millis(2))
        }
        let x = r.sh.replay.as_ref().unwrap();
        assert!(x.moves.iter().all(|m| !m.told), "{path}: it is taught: {:?}", x.moves.iter().map(|m| &m.act).collect::<Vec<_>>());
        // (there is nobody to point for)
        assert!(!r.h.ui.pointing());
        r.key("escape");
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while r.sh.replay.is_some() || r.h.ui.in_world() {
            assert!(std::time::Instant::now() < end, "{path}: it stays");
            r.step();
            std::thread::sleep(Duration::from_millis(2))
        }
        r.settle();
        assert_eq!(r.app.engine.doc.revision(), rev, "{path}: the film is as it was")
    }
}
/// Something in a popover is pointed at: the popover stays, and Esc closes the card before it.
#[test]
fn in_a_popover() {
    let mut r = Rig::new(Lang::En);
    r.h.ui.run("agent.panel");
    r.settle();
    assert!(r.h.ui.any_popup());
    let n = r.h.tree().nodes.iter().filter(|n| n.path.contains("popup") && n.visible.w > 10.0 && n.visible.h > 8.0 && n.role == Role::Toggle || n.role == Role::Switch && n.path.contains("popup")).map(|n| n.center()).next();
    let at = n.unwrap_or_else(|| r.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.role == Role::Button && n.visible.w > 10.0).unwrap().center());
    r.point(at);
    assert!(r.open() && r.h.ui.any_popup(), "{}", r.h.dump());
    // in the card, over the popover
    r.h.text("what");
    r.step();
    let f = r.at("point/message");
    r.click(f);
    r.settle();
    assert!(r.open() && r.h.ui.any_popup() && r.sh.s.win.point.text == "what");
    r.key("escape");
    assert!(!r.open() && r.h.ui.any_popup());
    r.key("escape");
    assert!(!r.h.ui.any_popup())
}
/// Not used it costs nothing: no widget is asked what it is, and what is done in every pass is a few microseconds. The upper part of the card is there in far less than a tenth of a second.
#[test]
fn what_it_costs() {
    let mut r = Rig::new(Lang::En);
    r.h.ui.set_recording(false);
    r.h.mouse_move(720.0, 300.0);
    for _ in 0..10 {
        r.step()
    }
    assert!(r.h.tree().nodes.is_empty(), "nothing is recorded");
    let mut column = pn_views::chat::Column::default();
    let (mut spent, mut passes, mut frames) = (Duration::ZERO, 0u32, vec![]);
    for _ in 0..200 {
        let Rig { sh, h, .. } = &mut r;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.ui(ui);
            // (what is done for it in a pass, once more)
            let t = std::time::Instant::now();
            pn_views::point::frame(&mut sh.s, &mut column, ui);
            spent += t.elapsed();
            passes += 1
        });
        frames.push(r.h.cpu_ms)
    }
    frames.sort_by(f64::total_cmp);
    let each = spent.as_secs_f64() * 1e6 / passes as f64;
    println!("in each pass {each:.2} µs; a frame {:.2} ms", frames[100]);
    assert!(each < 50.0, "{each} µs");
    assert!(r.h.tree().nodes.is_empty());
    // pointing, and the card
    let p = vec2(190.0, 507.0);
    r.hold(p);
    let mut over = vec![];
    for k in 0..40 {
        r.h.mouse_move(190.0 + k as f32 * 20.0, 507.0);
        r.step();
        over.push(r.h.cpu_ms)
    }
    over.sort_by(f64::total_cmp);
    r.h.mouse_move(p.x, p.y);
    r.step();
    r.h.mouse_down(p.x, p.y);
    r.step();
    r.h.mouse_up(p.x, p.y);
    let t = std::time::Instant::now();
    r.step();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    assert!(r.open());
    r.step();
    println!("a frame while pointing {:.2} ms; from the press to the card {ms:.1} ms", over[20]);
    assert!(!r.says("name").is_empty() && ms < 100.0, "{ms} ms");
    r.mods(Mods::NONE);
    r.key("escape");
    r.step();
    r.step();
    assert!(r.h.tree().nodes.is_empty(), "and afterwards nothing again")
}
#[test]
#[ignore = "pictures"]
fn pictures() {
    let en = std::env::var("BP_LANG").is_ok_and(|l| l == "en");
    let mut r = Rig::bare(if en { Lang::En } else { Lang::Zh }, 1440.0, 900.0, 2.0);
    let coast = if en { "Coast" } else { "海岸" };
    // (the assistant is set up: a program that is never started)
    let d = r._home.path().join("Assistants/.local/bin");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("claude"), "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(d.join("claude"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    r.call("chat", json!({"op": "agree"}));
    let kit = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../media/kit"));
    r.call("timeline", json!({"op": "create", "name": coast, "rate": "25", "size": [1920, 1080]}));
    let o = r.call("media_import", json!({"paths": [kit.join("NIKON Z f/DSC_2103.MOV"), kit.join("HD/CLIP0001.MP4"), kit.join("DJI Osmo Pocket 4/DJI_20260903064512_0001_D.MP4"), kit.join("NIKON Z f/DSC_2101.MOV")]}));
    let ids: Vec<Value> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    for m in &ids {
        r.call("place", json!({"source": {"media": m, "in": 0, "duration": 3}, "mode": "append"}));
    }
    r.call("title", json!({"op": "add", "text": coast, "at": 0, "dur": "2"}));
    r.step();
    let q = r.sh.s.seq().unwrap().clone();
    let c: Vec<_> = q.video[0].clips.iter().map(|c| c.id).collect();
    r.sh.s.page = Page::Edit;
    r.app.engine.playback.seek(pn_base::Time::from_secs(4.0), false);
    r.sh.s.click(Obj::Clip(c[1]), None);
    for _ in 0..120 {
        r.step();
        std::thread::sleep(Duration::from_millis(15))
    }
    let wait = |r: &mut Rig| {
        for _ in 0..40 {
            r.step();
            std::thread::sleep(Duration::from_millis(8))
        }
    };
    // a clip
    let a = format!("clip:{}", c[1]);
    let at = r.h.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == a).unwrap().center();
    r.hold(at);
    wait(&mut r);
    r.save("1-hold");
    r.click(at);
    r.mods(Mods::NONE);
    wait(&mut r);
    r.save("2-clip");
    r.key("escape");
    // a grey button
    let at = r.at("editbar/place.insert");
    r.point(at);
    wait(&mut r);
    r.save("3-grey");
    r.key("escape");
    // a rectangle in the picture
    let v = r.node("viewer/program").unwrap().rect;
    let (from, to) = (vec2(v.x + v.w * 0.42, v.y + v.h * 0.35), vec2(v.x + v.w * 0.66, v.y + v.h * 0.72));
    r.hold(from);
    r.h.mouse_down(from.x, from.y);
    r.step();
    r.h.mouse_move(to.x, to.y);
    r.step();
    r.h.mouse_up(to.x, to.y);
    r.step();
    r.mods(Mods::NONE);
    wait(&mut r);
    r.save("4-area");
    r.key("escape");
    // two things
    let (a, b) = (format!("clip:{}", c[0]), format!("clip:{}", c[2]));
    let of = |r: &Rig, a: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("timeline") && n.addr == a).unwrap().center();
    let p = of(&r, &a);
    r.hold(p);
    r.click(p);
    r.mods(Mods::ALT | Mods::CMD | Mods::SHIFT);
    let p = of(&r, &b);
    r.click(p);
    r.mods(Mods::NONE);
    wait(&mut r);
    r.h.text(if en { "Give ① the colours of ②" } else { "把①调成②的颜色" });
    wait(&mut r);
    r.save("5-two");
    r.key("escape");
    // the menu
    let p = of(&r, &a);
    r.right(p);
    wait(&mut r);
    r.save("6-menu");
    r.key("escape");
    // a wheel
    r.sh.s.click(Obj::Clip(c[1]), None);
    r.page(Page::Color);
    for _ in 0..60 {
        r.step();
        std::thread::sleep(Duration::from_millis(10))
    }
    let at = r.h.tree().nodes.iter().find(|n| n.role == Role::Wheel && n.addr.ends_with(".gamma")).or(r.h.tree().nodes.iter().find(|n| n.role == Role::Wheel)).unwrap().center();
    r.point(at);
    wait(&mut r);
    r.save("7-wheel");
}
