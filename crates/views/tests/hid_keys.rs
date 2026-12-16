//! Keys as controls in the window (hw-hid): a key that a profile has on the page that is shown does what the profile says, on another page what the keymap
//! says, nothing while a field is typed into; held, it is one step of undo; the keyboard overview and the settings say whose it is. No device is opened: these
//! are keys that the window is given.
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::{Event, Key, Mods, Role};
use pn_ui::prelude::*;
use pn_views::keyboard::Overlay;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        pn_commands::doors::with_all();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        call("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "4"}, "mode": "append"}));
        call("track", json!({"op": "add", "kind": "audio"}));
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(60));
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
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}");
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    /// A call from elsewhere while the window goes on.
    fn call(&mut self, actor: &'static str, a: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = pn_base::sys::spawn("test.asks", pn_base::sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor, ..Ctx::none() }, "device", a).map_err(|e| format!("{e:#}")));
        });
        while !call.is_finished() {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.step();
        call.join().unwrap();
        answer.recv().unwrap()
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.sh.s.app.project().sequences.values().map(|s| s.name.clone()).collect();
        v.sort();
        v
    }
    fn markers(&self) -> usize {
        self.sh.s.app.project().active().map_or(0, |s| s.markers.len())
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
}
/// The person's key goes before the keymap on the page of its profile; on another page, and while a field is typed into, it does nothing of the profile's.
#[test]
fn a_key_of_a_profile_on_its_page() {
    let mut r = Rig::new();
    let o = r.call("person", json!({"op": "hid_map", "control": "hid:keys/m", "command": "timeline", "args": {"op": "create", "name": "By M"}, "profile": "Pad", "page": "edit"})).unwrap();
    assert_eq!(o.json["instead_of"], "marker.add", "the window told the commands its keymap: {}", o.json);
    r.call("person", json!({"op": "hid_map", "control": "hid:keys/f13", "command": "timeline", "args": {"op": "create", "name": "By F13"}, "profile": "Pad"})).unwrap();
    r.settle();
    r.run("key m");
    r.until("M does what the profile says", |r| r.names().contains(&"By M".to_string()));
    r.settle();
    assert_eq!(r.markers(), 0, "and not what the keymap says");
    // another page: the keymap's command
    r.sh.s.page = Page::Color;
    r.settle();
    r.run("key m");
    r.until("M adds a marker", |r| r.markers() == 1);
    assert_eq!(r.names().iter().filter(|n| *n == "By M").count(), 1);
    r.sh.s.page = Page::Edit;
    r.settle();
    // a field that is typed into keeps its keys: F13 does nothing then
    let field =
        r.h.tree()
            .nodes
            .iter()
            .find(|n| n.role == Role::Field && n.visible.h > 4.0 && (n.label.contains("Search") || n.path.contains("search")))
            .map(|n| n.path.clone())
            .unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {field}\ntype ab"));
    assert!(r.h.ui.editing_text(), "{field}");
    r.run("key f13");
    r.settle();
    assert!(r.h.ui.editing_text() && !r.names().contains(&"By F13".to_string()), "{:?}", r.names());
    // (the first Esc takes back what was typed, the second leaves the field)
    r.run("key esc\nkey esc\nwait 0.2");
    r.settle();
    assert!(!r.h.ui.editing_text());
    r.run("key f13");
    r.until("F13 does what the profile says", |r| r.names().contains(&"By F13".to_string()));
    // an agent takes no key that has a command, and is told which
    r.sh.s.prefs.agent_rights = 1;
    r.settle();
    let e = r
        .call("agent:robot", json!({"op": "hid_map", "control": "hid:keys/shift+m", "command": "play", "profile": "Robot"}))
        .err()
        .unwrap();
    assert!(e.contains("shift+m is the shortcut of Next marker (marker.next"), "{e}");
}
/// A key that steps a parameter: held, it steps on, and the whole of it is one step of undo.
#[test]
fn a_held_key_is_one_step() {
    let mut r = Rig::new();
    r.call("person", json!({"op": "hid_map", "control": "hid:keys/f15", "param": "track:A1.pan", "mode": "relative", "step": 0.05}))
        .unwrap();
    r.settle();
    let pan = |r: &Rig| r.sh.s.app.project().active().unwrap().audio[0].audio.float(schemas::track_audio(), "pan", pn_base::Time::ZERO);
    let n = r.steps();
    for repeat in [false, true, true] {
        r.h.event(Event::Key { key: Key::F(15), mods: Mods::NONE, repeat });
        r.step();
        std::thread::sleep(Duration::from_millis(30));
    }
    r.h.event(Event::KeyUp { key: Key::F(15), mods: Mods::NONE });
    r.until("it is moved", |r| (pan(r) - 30.0).abs() < 0.01);
    r.until("the hand rests", |r| !r.sh.s.dragging());
    r.settle();
    assert_eq!(r.steps(), n + 1, "one step");
    r.run("key cmd+z");
    r.settle();
    assert_eq!(pan(&r), 0.0);
}
/// The keyboard overview shows the key as the profile's, and the settings list it with what it is had instead of.
#[test]
fn a_key_of_a_profile_is_shown_as_its() {
    let mut r = Rig::new();
    r.call("person", json!({"op": "hid_map", "control": "hid:keys/m", "command": "play", "profile": "Pad", "page": "edit"})).unwrap();
    r.settle();
    r.sh.s.win.keys = Overlay::Kept;
    r.settle();
    let label = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|n| n.path == format!("key.{k}")).map(|n| n.label.clone());
    assert_eq!(label(&r, "m").as_deref(), Some("play, a key of the profile Pad"), "{}", r.h.dump());
    assert!(label(&r, "c").is_some_and(|l| !l.contains("profile")));
    r.sh.s.page = Page::Color;
    r.settle();
    assert_eq!(label(&r, "m").as_deref(), Some("Add marker"), "on another page the keymap's");
    r.sh.s.win.keys = Overlay::Off;
    r.sh.s.page = Page::Edit;
    r.h.ui.persist.set_bool("section/app/surfaces", true);
    r.h.ui.run("connections.show");
    r.settle();
    let row =
        r.h.tree()
            .nodes
            .iter()
            .find(|n| n.label == "hid:keys/m" && n.role == Role::Row)
            .map(|n| n.value.clone())
            .unwrap_or_else(|| panic!("{}", r.h.dump()));
    assert_eq!(row, "Key M → play · edit · instead of Add marker");
}
/// On the page where the person's profile has a key, menus and tooltips do not show it beside the command that the keymap gives it (the menu bar has no key
/// equivalent there either: `pn_ui` shell::menu); on another page they show it as before.
#[test]
fn a_key_of_a_profile_is_no_shortcut_on_its_page() {
    let mut r = Rig::new();
    // a button of a command with one key, a letter, that is on both pages
    let buttons = |r: &Rig| -> Vec<String> {
        let one = |c: &str| matches!(r.h.ui.cmds.shortcuts(c), [s] if s.mods.is_empty() && matches!(s.key, Key::Char(k) if k.is_ascii_alphabetic()));
        r.h.tree().nodes.iter().filter(|n| n.role == Role::Button && n.icon_only && n.visible.w > 4.0 && n.visible.h > 4.0 && one(&n.command)).map(|n| n.command.clone()).collect()
    };
    let edit = buttons(&r);
    r.sh.s.page = Page::Color;
    r.settle();
    let color = buttons(&r);
    let c = edit.iter().find(|c| color.contains(c)).cloned().unwrap_or_else(|| panic!("{edit:?} {color:?}"));
    let key = r.h.ui.cmds.shortcut(&c).unwrap();
    let control = format!("hid:keys/{}", pn_views::keyboard::key_text(&key));
    r.call("person", json!({"op": "hid_map", "control": control, "command": "play", "profile": "Pad", "page": "edit"})).unwrap();
    // what a button tells, what its tooltip draws, what a menu with the command tells and draws
    let shown = |r: &mut Rig| -> (String, String, String, String) {
        let b = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.command == c && n.visible.w > 4.0).cloned().unwrap_or_else(|| panic!("{c}: {}", r.h.dump()));
        let m = b.visible.center();
        r.h.mouse_move(m.x, m.y);
        for _ in 0..60 {
            r.step();
        }
        let Rig { sh, h, .. } = r;
        let drawn = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui));
        let tip = h.tree().nodes.iter().find(|n| n.role == Role::Tooltip).map(|n| n.rect).expect("a tooltip");
        let tip: Vec<String> = drawn.iter().filter(|d| tip.contains(d.rect.center())).map(|d| d.text.clone()).collect();
        h.mouse_move(2.0, 2.0);
        let id = Id::NONE.child("test of menus");
        let mut first = true;
        let ids = [c.as_str()];
        let mut f = |ui: &mut Ui| {
            sh.ui(ui);
            if std::mem::take(&mut first) {
                ui.open_context_menu(id);
            }
            ui.context_menu_at(id, || Menu::new().cmds(&ids));
        };
        for _ in 0..12 {
            h.step(1.0 / 60.0, &mut f);
        }
        let drawn = h.texts_drawn(&mut f);
        let item = h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.command == c).cloned().unwrap_or_else(|| panic!("{c}: {}", h.dump()));
        let row: Vec<String> = drawn.iter().filter(|d| item.rect.contains(d.rect.center())).map(|d| d.text.clone()).collect();
        h.ui.close_popups();
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        (b.shortcut.clone(), tip.join(" | "), item.shortcut.clone(), row.join(" | "))
    };
    let k = key.label();
    let has = |s: &str| s.split(" | ").any(|t| t == k);
    r.settle();
    let (button, tip, item, row) = shown(&mut r);
    assert!(button == k && has(&tip) && item == k && has(&row), "{c} on Color, as before: '{button}' '{tip}' '{item}' '{row}'");
    r.sh.s.page = Page::Edit;
    r.settle();
    let (button, tip, item, row) = shown(&mut r);
    assert!(button.is_empty() && !has(&tip) && item.is_empty() && !has(&row), "{c} on Edit, where it is the profile's {k}: '{button}' '{tip}' '{item}' '{row}'");
}
