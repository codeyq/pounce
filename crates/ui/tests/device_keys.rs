//! Keys that profiles of controls have on a page (hw-hid): the person's go before the keymap, another's only where the keymap has nothing, a field that is
//! typed into keeps its keys, a held key is one press unless it repeats, and its release is told.
use pn_ui::core::{DeviceKey, Event, Headless, Id, Key, Mods, Role};
use pn_ui::prelude::*;
use std::cell::Cell;

fn step(h: &mut Headless, f: &mut dyn FnMut(&mut Ui)) {
    h.step(1.0 / 120.0, f);
}
fn key(s: &str, own: bool, repeat: bool) -> DeviceKey {
    DeviceKey { key: Shortcut::parse(s).unwrap(), own, repeat, does: "play".into(), profile: "Pad".into() }
}
#[test]
fn keys_of_profiles_come_before_the_keymap_and_after_fields() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let (cut, marker, typing) = (Cell::new(0), Cell::new(0), Cell::new(false));
    let text = std::cell::RefCell::new(String::new());
    let mut f = |ui: &mut Ui| {
        ui.cmds.register(&[cmd("cut.split", "Split", "分割").key("f13"), cmd("marker.add", "Add marker", "添加标记").key("m")]);
        cut.set(cut.get() + ui.command("cut.split") as i32);
        marker.set(marker.get() + ui.command("marker.add") as i32);
        if typing.get() {
            TextField::new("Name").show(ui, &mut text.borrow_mut());
        }
    };
    step(&mut h, &mut f);
    // the person's key comes first; an agent's key on a key with a command is not had
    h.ui.set_device_keys(vec![key("f13", true, false), key("m", false, false), key("ctrl+alt+1", false, false)]);
    h.run("key f13\nkey m\nkey ctrl+alt+1", &mut f).unwrap();
    let got = h.ui.take_device_keys();
    let s = |k: &str| Shortcut::parse(k).unwrap();
    assert_eq!(got, [(s("f13"), true), (s("f13"), false), (s("ctrl+alt+1"), true), (s("ctrl+alt+1"), false)]);
    assert_eq!((cut.get(), marker.get()), (0, 1), "the keymap has m, and the person F13");
    assert!(h.ui.device_key(s("f13")).is_some() && h.ui.device_key(s("m")).is_none());
    // on a page where the profile has nothing, the keymap's command stands
    h.ui.set_device_keys(vec![]);
    h.run("key f13", &mut f).unwrap();
    assert_eq!(cut.get(), 1);
    assert!(h.ui.take_device_keys().is_empty());
    // what is typed into a field is its own
    h.ui.set_device_keys(vec![key("f13", true, false), key("x", true, false)]);
    typing.set(true);
    step(&mut h, &mut f);
    h.run("click Name\ntype ab\nkey x\nkey f13", &mut f).unwrap();
    assert!(h.ui.editing_text(), "the field is typed into as before");
    let got = h.ui.take_device_keys();
    assert!(got.is_empty(), "nothing while a field is typed into: {got:?} {:?}", h.focus());
    typing.set(false);
    h.run("key esc\nwait 0.2", &mut f).unwrap();
    step(&mut h, &mut f);
    // held: one press, or steps where it repeats
    h.ui.set_device_keys(vec![key("f13", true, false), key("f14", true, true)]);
    for k in [Key::F(13), Key::F(14)] {
        h.event(Event::Key { key: k, mods: Mods::NONE, repeat: false });
        step(&mut h, &mut f);
        for _ in 0..3 {
            h.event(Event::Key { key: k, mods: Mods::NONE, repeat: true });
            step(&mut h, &mut f);
        }
        h.event(Event::KeyUp { key: k, mods: Mods::NONE });
        step(&mut h, &mut f);
    }
    let got = h.ui.take_device_keys();
    let f14 = got.iter().filter(|x| x.0 == s("f14") && x.1).count();
    assert_eq!((got.iter().filter(|x| x.0 == s("f13")).count(), f14), (2, 4), "{got:?}");
    assert_eq!(got.last(), Some(&(s("f14"), false)));
    assert_eq!((cut.get(), text.borrow().as_str()), (1, "ab"), "nor did the keymap have F13 while it was typed");
}
/// What an agent's hand presses in the window is the shortcut that it is, and runs in its name: no profile of the person's runs by it.
#[test]
fn an_agents_key_is_no_key_of_a_profile() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut cut = 0;
    let mut f = |ui: &mut Ui| {
        ui.cmds.register(&[cmd("cut.split", "Split", "分割").key("f13")]);
        cut += ui.command("cut.split") as i32;
    };
    step(&mut h, &mut f);
    h.ui.set_device_keys(vec![key("f13", true, false)]);
    h.event(Event::By(7));
    h.run("key f13", &mut f).unwrap();
    h.event(Event::By(0));
    step(&mut h, &mut f);
    drop(f);
    assert!(h.ui.take_device_keys().is_empty());
    assert_eq!(cut, 1);
}
/// Where the person's profile has a key, menus and tooltips do not show it beside the command (the next key of the command where it has one); on another
/// page they show it as before.
#[test]
fn a_key_of_a_profile_is_not_shown_beside_its_command() {
    let mut h = Headless::new(500.0, 400.0, 1.0);
    let menu = Id::NONE.child("menu");
    let open = Cell::new(true);
    let mut f = |ui: &mut Ui| {
        ui.cmds.register(&[cmd("marker.add", "Add marker", "添加标记").key("m"), cmd("place.insert", "Insert", "插入").key(",, f9")]);
        Button::cmd("marker.add").show(ui);
        if open.replace(false) {
            ui.open_context_menu(menu);
        }
        ui.context_menu_at(menu, || Menu::new().cmds(&["marker.add", "place.insert"]));
    };
    let mut told = |h: &mut Headless, f: &mut dyn FnMut(&mut Ui)| {
        for _ in 0..6 {
            step(h, f);
        }
        let of = |role: Role, c: &str| h.tree().nodes.iter().find(|n| n.role == role && n.command == c).map(|n| n.shortcut.clone()).unwrap_or_else(|| panic!("{c}: {}", h.dump()));
        (of(Role::Button, "marker.add"), of(Role::MenuItem, "marker.add"), of(Role::MenuItem, "place.insert"))
    };
    let own = |k: &str| DeviceKey { key: Shortcut::parse(k).unwrap(), own: true, repeat: false, does: "play".into(), profile: "Pad".into() };
    let (m, f9) = ("M".to_string(), "F9".to_string());
    assert_eq!(told(&mut h, &mut f), (m.clone(), m.clone(), ",".to_string()));
    h.ui.set_device_keys(vec![own("m"), own(",")]);
    assert_eq!(told(&mut h, &mut f), (String::new(), String::new(), f9), "on the page of the profile");
    h.ui.set_device_keys(vec![]);
    assert_eq!(told(&mut h, &mut f), (m.clone(), m, ",".to_string()), "on another page");
}
