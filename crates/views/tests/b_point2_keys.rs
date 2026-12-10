//! b-point2 (C-59): what is typed while the card is open is the card's, whatever lies below it. Over everything in the program that takes keys: every sort of menu of every page, every list,
//! every field, the palette, the question, popovers and sheets, what is drawn or picked in the picture, the players' keys, the page without a project; and the replay, where there is no card.
//! Before and after the typing the whole window is the same, but for the card. (By construction: ui/tests/b_point2_card.rs.)
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::{Obj, PAGES, Page, Shell};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
    /// How many of each were looked at, and what was found.
    done: BTreeMap<&'static str, usize>,
    bad: Vec<String>,
    _home: pn_base::Home,
}
impl Rig {
    fn bare(lang: Lang) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let mut h = Headless::new(1440.0, 900.0, 1.0);
        h.platform().inset = 84.0;
        Rig { sh: Shell::new(app.clone()), app, h, done: BTreeMap::new(), bad: vec![], _home }
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// Three shots, a title, captions, sound, an effect, a grade with a mask, a marker.
    fn new(lang: Lang) -> Rig {
        let mut r = Rig::bare(lang);
        r.call("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360]}));
        for _ in 0..3 {
            r.call("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "2"}, "mode": "append"}));
        }
        r.call("title", json!({"op": "add", "text": "Title", "at": 2.2, "dur": "1"}));
        r.call("subtitle", json!({"op": "add", "text": "Words", "at": 0.4, "dur": 1.2}));
        r.call("track", json!({"op": "add", "kind": "audio"}));
        let c = r.clip(0);
        r.call("fx", json!({"op": "add", "clips": [format!("clip:{c}")], "type": "gaussian_blur"}));
        r.call("grade_node", json!({"op": "add", "clip": format!("clip:{c}"), "kind": "corrector"}));
        r.call("marker", json!({"op": "add", "at": "1s", "name": "m"}));
        r.sh.s.page = Page::Edit;
        r.settle();
        r.again(Page::Edit);
        r
    }
    fn clip(&self, i: usize) -> u64 {
        self.app.project().active().unwrap().video[0].clips[i].id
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
            std::thread::sleep(Duration::from_millis(2));
        }
        let Rig { sh, h, .. } = self;
        h.settle(0.4, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn mods(&mut self, m: Mods) {
        self.h.event(Event::Mods(m));
        self.step()
    }
    fn press(&mut self, p: Vec2, button: MouseButton, clicks: u32) {
        self.h.mouse_move(p.x, p.y);
        self.step();
        for clicks in 1..=clicks {
            self.h.event(Event::MouseDown { pos: p, button, clicks });
            self.step();
            self.h.event(Event::MouseUp { pos: p, button });
            self.step()
        }
        self.step()
    }
    /// ⌥⌘ is held, and it is pressed.
    fn point(&mut self, p: Vec2) {
        self.h.mouse_move(p.x - 10.0, p.y);
        self.step();
        self.mods(Mods::ALT | Mods::CMD);
        self.h.mouse_move(p.x, p.y);
        self.step();
        for _ in 0..4 {
            self.step_by(0.08)
        }
        self.press(p, MouseButton::Left, 1);
        self.mods(Mods::NONE);
        self.settle()
    }
    /// A key, and what it types, as a keyboard does it.
    fn key(&mut self, key: Key, mods: Mods) {
        self.h.event(Event::Key { key, mods, repeat: false });
        match key {
            Key::Char(c) if !mods.cmd() && !mods.ctrl() => _ = self.h.text(&c.to_string()),
            Key::Space if mods.is_empty() => _ = self.h.text(" "),
            _ => {}
        }
        self.step();
        self.h.event(Event::KeyUp { key, mods: Mods::NONE });
        self.step()
    }
    fn typed(&mut self, s: &str) {
        for c in s.chars() {
            self.key(if c == ' ' { Key::Space } else { Key::Char(c) }, Mods::NONE)
        }
    }
    fn nodes(&self, f: impl Fn(&Node) -> bool) -> Vec<Node> {
        self.h.tree().nodes.iter().filter(|n| n.visible.w > 6.0 && n.visible.h > 6.0 && n.win == WindowId::MAIN && f(n)).cloned().collect()
    }
    fn rows(&self) -> Vec<Node> {
        self.nodes(|n| n.role == Role::MenuItem && !n.path.starts_with("point/"))
    }
    fn history(&self) -> (usize, u64) {
        (self.app.engine.doc.position().0, self.app.engine.doc.revision())
    }
    /// Everything in the window but the card, and all that the window knows.
    fn state(&self) -> Vec<String> {
        // (what moves by itself: the room on the disk, fonts that are being read, the hint line, that the picture is a draft; what is out of sight is built or not)
        let own = |n: &&Node| n.visible.w > 0.0 && n.visible.h > 0.0 && !["point", "bottom/", "cinema/"].iter().any(|p| n.path.starts_with(p)) && !["locations/places/", "font/popup/"].iter().any(|p| n.path.contains(p)) && !n.path.ends_with("viewer/draft") && !matches!(n.role, Role::Toast | Role::Meter | Role::Tooltip | Role::Progress);
        let mut v: Vec<String> = self.h.tree().nodes.iter().filter(own).map(|n| format!("{} | {} | {}", n.path, n.label, n.value)).collect();
        let mut w = pn_views::host::state(&self.sh.s, &self.h.ui);
        for k in ["pointed", "hint", "preview", "focus", "editing", "toasts"] {
            w.as_object_mut().unwrap().remove(k);
        }
        v.push(format!("{:?} {:?} {:?} {w}", self.history(), self.sh.s.sub.to_vec(), self.sh.s.viewer.pen));
        v
    }
    /// The card is opened here, over whatever is open now; then everything is typed. What does not stay as it is, is said.
    fn check(&mut self, sort: &'static str, what: &str, at: Vec2, all: bool) {
        self.point(at);
        if !self.sh.s.win.point.open {
            self.bad.push(format!("{sort}, {what}: no card"));
            return;
        }
        *self.done.entry(sort).or_default() += 1;
        let was = self.state();
        let tell = |r: &mut Rig, key: &str| {
            let now = r.state();
            if now == was && r.sh.s.win.point.open {
                return true;
            }
            let (a, b): (BTreeSet<_>, BTreeSet<_>) = (was.iter().collect(), now.iter().collect());
            let say = |sign: &str, x: &&&String| format!("{sign} {}", x.chars().take(160).collect::<String>());
            let differ: Vec<_> = a.difference(&b).take(4).map(|x| say("-", &x)).chain(b.difference(&a).take(4).map(|x| say("+", &x))).collect();
            r.bad.push(format!("{sort}, {what}: {key}: the card is {}; {differ:#?}", if r.sh.s.win.point.open { "open" } else { "closed" }));
            false
        };
        let lets = |r: &mut Rig, key, mods| r.h.ui.cmds.lookup(Shortcut { mods, key }).is_some_and(|d| pn_views::point::card::LETS.contains(&d.id));
        self.typed("remove it");
        let text = self.sh.s.win.point.text.clone();
        if text != "remove it" {
            self.bad.push(format!("{sort}, {what}: in the card stands {text:?}"))
        }
        if !tell(self, "letters and spaces") {
            return;
        }
        let keys = [Key::Left, Key::Right, Key::Up, Key::Down, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Backspace, Key::Delete, Key::F(5)];
        let cmds = [Key::Char('d'), Key::Char('b'), Key::Char('x'), Key::Char('v'), Key::Char('z'), Key::Char('k'), Key::Backspace, Key::Char('.')];
        let mut v: Vec<(Key, Mods)> = keys.map(|k| (k, Mods::NONE)).into_iter().chain(cmds.map(|k| (k, Mods::CMD))).chain([(Key::Tab, Mods::NONE), (Key::Tab, Mods::SHIFT)]).collect();
        if all {
            let chars = "abcdefghijklmnopqrstuvwxyz0123456789[];',./-=".chars().map(Key::Char);
            let all: Vec<Key> = chars.chain(keys).chain([Key::Space]).chain((1..=12).map(Key::F)).collect();
            for m in [Mods::NONE, Mods::SHIFT, Mods::ALT, Mods::CTRL, Mods::CMD, Mods::SHIFT | Mods::CMD, Mods::ALT | Mods::CMD, Mods::CTRL | Mods::CMD] {
                v.extend(all.iter().map(|k| (*k, m)))
            }
            v.push((Key::Enter, Mods::CMD));
            v.push((Key::Enter, Mods::SHIFT))
        }
        for (key, mods) in v {
            if lets(self, key, mods) {
                continue;
            }
            // (with something written: an arrow in an empty field means a larger thing)
            if self.sh.s.win.point.text.len() < 3 {
                self.typed("words");
            }
            self.key(key, mods);
            if mods.has(Mods::ALT | Mods::CMD) {
                self.mods(Mods::NONE)
            }
            if all && !tell(self, &format!("{mods:?} {key:?}")) {
                return;
            }
        }
        if !tell(self, "the other keys") {
            return;
        }
        // Return asks; nobody else is asked, and nothing is run
        let kept = |r: &Rig| (r.history(), r.sh.s.page, r.nodes(|n| n.role == Role::Dialog).iter().map(|n| n.label.clone()).collect::<Vec<_>>(), format!("{:?}", r.sh.s.viewer.pen));
        let was = kept(self);
        self.key(Key::Enter, Mods::NONE);
        self.settle();
        let now = kept(self);
        if now != was {
            self.bad.push(format!("{sort}, {what}: Return: {was:?} {now:?}"))
        }
    }
    /// Everything is closed, as it was: the first clip is chosen.
    fn again(&mut self, page: Page) {
        for _ in 0..8 {
            if !(self.sh.s.win.point.open || self.h.ui.any_popup() || self.h.ui.asking(false) || self.h.ui.editing_text() || self.sh.s.viewer.pen.is_some()) {
                break;
            }
            self.key(Key::Escape, Mods::NONE)
        }
        pn_views::chat::show(&mut self.h.ui, false);
        self.sh.s.win.cinema = false;
        self.h.mouse_move(720.0, 4.0);
        if self.sh.s.page != page {
            self.h.ui.run(&format!("page.{}", page.id()));
        }
        let c = self.clip(0);
        self.sh.s.click(Obj::Clip(c), None);
        self.settle()
    }
    fn viewer(&self) -> Vec2 {
        self.nodes(|n| n.path.ends_with("viewer/program") || n.path.ends_with("viewer/source")).first().map_or(vec2(700.0, 300.0), |n| n.rect.center())
    }
    #[track_caller]
    fn end(self, least: &[(&'static str, usize)]) {
        println!("{:?}", self.done);
        assert!(self.bad.is_empty(), "{}:\n{}", self.bad.len(), self.bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
        for (k, n) in least {
            assert!(self.done.get(k).copied().unwrap_or(0) >= *n, "{k}: {:?} of {n}", self.done)
        }
    }
}
fn plain(path: &str) -> String {
    path.chars().filter(|c| !c.is_ascii_digit()).collect()
}
/// One of every sort of menu that a right press opens, on every page.
#[test]
fn over_every_menu() {
    let mut r = Rig::new(Lang::En);
    let mut seen = BTreeSet::new();
    for page in PAGES {
        r.again(page);
        let mut sorts = BTreeSet::new();
        let places: Vec<Vec2> = r.nodes(|n| !matches!(n.role, Role::Window | Role::Panel)).into_iter().filter(|n| sorts.insert((format!("{:?}", n.role), n.addr.split(':').next().unwrap_or("").to_string(), n.path.split('/').take(3).collect::<Vec<_>>().join("/")))).map(|n| n.center()).collect();
        for p in places {
            r.press(p, MouseButton::Right, 1);
            r.settle();
            let rows = r.rows();
            let names: String = rows.iter().map(|n| plain(&n.label)).collect::<Vec<_>>().join(", ");
            let Some(row) = rows.get(rows.len() / 2).filter(|_| seen.insert(names.clone())) else {
                r.again(page);
                continue;
            };
            let what = format!("{} {}: {}", page.id(), rows[0].label, row.label);
            r.check("menus", &what, row.center(), false);
            r.again(page)
        }
    }
    r.end(&[("menus", 15)])
}
/// Every list that a press opens, of every page and of several things in the Inspector.
#[test]
fn over_every_list() {
    let mut r = Rig::new(Lang::En);
    let mut seen = BTreeSet::new();
    let q = r.app.project().active().unwrap().clone();
    let of = [Obj::Clip(q.video[0].clips[0].id), Obj::Clip(q.video[1].clips[0].id), Obj::Track(q.audio[0].id), Obj::Track(q.subs[0].id), Obj::Timeline(q.id), Obj::Project, Obj::App];
    for page in PAGES {
        for o in of.iter().take(if page == Page::Edit { 9 } else { 1 }) {
            r.again(page);
            r.sh.s.click(o.clone(), None);
            r.settle();
            for n in r.nodes(|n| n.role == Role::Dropdown && n.reason.is_empty()) {
                if !seen.insert(plain(&n.path)) {
                    continue;
                }
                r.press(n.center(), MouseButton::Left, 1);
                r.settle();
                if let Some(row) = r.rows().get(1).cloned() {
                    r.check("lists", &format!("{} {}", page.id(), n.path), row.center(), false)
                }
                r.again(page);
                r.sh.s.click(o.clone(), None);
                r.settle()
            }
        }
    }
    r.end(&[("lists", 20)])
}
/// Every field that takes text or a number: it was open when something else was pointed at.
#[test]
fn over_every_field() {
    let mut r = Rig::new(Lang::En);
    let mut seen = BTreeSet::new();
    for page in PAGES {
        r.again(page);
        for n in r.nodes(|n| matches!(n.role, Role::Field | Role::TextArea | Role::Number | Role::Timecode | Role::Slider | Role::Fader) && n.reason.is_empty()) {
            if !seen.insert(plain(&n.path)) {
                continue;
            }
            r.press(n.center(), MouseButton::Left, 2);
            r.settle();
            if r.h.ui.editing_text() {
                let at = r.viewer();
                r.check("fields", &format!("{} {}", page.id(), n.path), at, false)
            }
            r.again(page)
        }
    }
    r.end(&[("fields", 12)])
}
/// What a command opens, begins or plays; and the question. Here it is every key with every modifier.
#[test]
fn over_what_commands_open() {
    let cmds: &[(Page, &str)] = &[
        (Page::Edit, "app.palette"),
        (Page::Edit, "find.open"),
        (Page::Edit, "app.settings"),
        (Page::Edit, "app.shortcuts"),
        (Page::Edit, "agent.panel"),
        (Page::Edit, "clip.speed"),
        (Page::Edit, "object.edit"),
        (Page::Edit, "object.note"),
        (Page::Edit, "object.label"),
        (Page::Edit, "object.pasteOnto"),
        (Page::Edit, "clip.removeAttributes"),
        (Page::Edit, "clip.byNumber"),
        (Page::Edit, "go.timecode"),
        (Page::Edit, "menu.subject"),
        (Page::Edit, "mask.pen"),
        (Page::Edit, "annotate.stroke"),
        (Page::Edit, "range.pick"),
        (Page::Edit, "pick.color"),
        (Page::Edit, "keyframe.rows"),
        (Page::Edit, "param.expression"),
        (Page::Edit, "title.palette"),
        (Page::Edit, "title.fonts"),
        (Page::Edit, "workspace.save"),
        (Page::Edit, "timeline.settings"),
        (Page::Edit, "project.settings"),
        (Page::Edit, "project.versions"),
        (Page::Edit, "app.about"),
        (Page::Edit, "app.notices"),
        (Page::Edit, "viewer.compare"),
        (Page::Edit, "viewer.cinema"),
        (Page::Edit, "play.toggle"),
        (Page::Edit, "transition.add"),
        (Page::Color, "pick.white"),
        (Page::Color, "window.polygon"),
        (Page::Color, "window.curve"),
        (Page::Color, "node.key"),
        (Page::Audio, "panel.mixer"),
        (Page::Deliver, "job.editPreset"),
        (Page::Edit, "project.close"),
    ];
    let mut r = Rig::new(Lang::En);
    for (page, id) in cmds {
        r.again(*page);
        if id.contains("paste") || id.contains("Attributes") {
            r.h.ui.run("object.copy");
            r.settle();
            let c = r.clip(1);
            r.sh.s.click(Obj::Clip(c), None)
        }
        assert!(r.h.ui.cmds.get(id).is_some(), "there is no {id}");
        r.h.ui.run(id);
        r.settle();
        if *id == "mask.pen" {
            assert!(r.sh.s.viewer.pen.is_some(), "the pen");
            let p = r.viewer();
            for d in [vec2(-60.0, -40.0), vec2(60.0, -40.0), vec2(0.0, 50.0)] {
                r.press(p + d, MouseButton::Left, 1)
            }
            assert_eq!(r.sh.s.viewer.pen.as_ref().unwrap().pts.len(), 3)
        }
        if *id == "play.toggle" {
            // (it plays on while one types: where the playhead is, is not looked at)
            let at = r.viewer();
            r.point(at);
            r.typed("k j l k ");
            let t = r.sh.s.win.point.text.clone();
            assert!(t == "k j l k " && r.app.engine.playback.is_playing(), "{t:?}");
            *r.done.entry("commands").or_default() += 1;
            r.app.engine.playback.pause();
            continue;
        }
        // on it, where it has a place of its own
        let on = r.nodes(|n| n.role == Role::Dialog || n.path.starts_with("palette/") && n.command.contains('.') || n.role == Role::MenuItem || n.path.contains("popup") && n.role != Role::Group);
        let at = on.first().map_or(r.viewer(), |n| vec2(n.rect.cx(), n.rect.y + (n.rect.h * 0.5).min(24.0)));
        r.check("commands", id, at, matches!(*id, "app.palette" | "menu.subject" | "mask.pen" | "object.pasteOnto" | "project.close" | "app.shortcuts" | "node.key"))
    }
    r.end(&[("commands", 30)])
}
/// Without a project: Return opens nothing there.
#[test]
fn on_the_first_page() {
    let mut r = Rig::bare(Lang::En);
    r.sh.s.open = false;
    r.settle();
    r.check("start", "the first page", vec2(700.0, 300.0), true);
    assert!(!r.sh.s.open && r.sh.s.win.point.open);
    r.end(&[("start", 1)])
}
/// The replay has the window for itself: no card opens in it, and one that was open (with something written) has none of its keys.
#[test]
fn in_the_replay_there_is_no_card() {
    let mut r = Rig::new(Lang::En);
    r.app.engine.playback.seek(pn_base::Time::from_secs(1.0), false);
    r.settle();
    let at = r.viewer();
    r.point(at);
    r.typed("wait");
    pn_views::replay::show_how(&r.sh.s, "cut.split", "");
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while !(r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some() && !x.moves.is_empty()) && r.h.ui.in_world()) {
        assert!(std::time::Instant::now() < end, "no lesson");
        r.step();
        std::thread::sleep(Duration::from_millis(5))
    }
    r.settle();
    assert!(!r.h.ui.card_has_keys());
    r.point(at);
    assert!(!r.h.ui.card_has_keys() && !r.h.ui.pointing() && !r.h.tree().nodes.iter().any(|n| n.path.starts_with("point/")));
    // its keys are its own
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while r.sh.replay.is_some() || r.h.ui.in_world() {
        assert!(std::time::Instant::now() < end, "Esc leads out of it");
        r.key(Key::Escape, Mods::NONE);
        std::thread::sleep(Duration::from_millis(2))
    }
}
