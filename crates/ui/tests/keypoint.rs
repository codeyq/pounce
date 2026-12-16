//! The pointer by keys (ui-accessibility): what a pointer does, the arrows, Space and Return do, through the same events.
use pn_ui::core::keypoint::{KEY_POINTER, STEP};
use pn_ui::prelude::*;

/// A canvas that keeps where it was pressed, clicked (and how often) and dragged to.
#[derive(Default)]
struct Seen {
    clicks: Vec<(Vec2, u32)>,
    dragged: Vec<Vec2>,
    alt: bool,
}
fn canvas(ui: &mut Ui, s: &mut Seen) {
    let id = ui.make_id("canvas");
    let o = ui.interact(rect(0.0, 0.0, 400.0, 300.0), id, Sense::CLICK | Sense::DRAG | Sense::CONTROL);
    ui.node(id, "canvas", rect(0.0, 0.0, 400.0, 300.0), Role::Canvas, "Canvas", |_| {});
    if o.clicked {
        s.clicks.push((ui.input.mouse, o.clicks));
        s.alt |= ui.input.mods.alt();
    }
    if o.dragging {
        s.dragged.push(ui.input.mouse);
    }
}
#[test]
fn the_keys_do_what_the_pointer_does() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut s = Seen::default();
    let mut f = |ui: &mut Ui| canvas(ui, &mut s);
    h.settle(0.2, &mut f);
    h.run(&format!("focus canvas\ncommand {KEY_POINTER}"), &mut f).unwrap();
    h.step(1.0 / 60.0, &mut f);
    // it begins in the middle of what has the keyboard
    let start = h.ui.key_pointer().expect("on");
    assert_eq!(start, vec2(200.0, 150.0));
    h.run("key right\nkey right\nkey shift+down\nkey enter", &mut f).unwrap();
    let at = start + vec2(2.0 * STEP, 1.0);
    assert_eq!(h.ui.key_pointer(), Some(at));
    // ⌘ goes eight steps, a held button drags, Return twice is a double click, ⌥ is with it
    h.run("keydown space\nkey cmd+left\nkey left\nkeyup space", &mut f).unwrap();
    h.run("key enter\nkey enter\nkey alt+enter", &mut f).unwrap();
    // Esc ends it, and the arrows are the window's again
    h.run("key escape\nkey left", &mut f).unwrap();
    assert!(h.ui.key_pointer().is_none());
    drop(f);
    let end = at - vec2(9.0 * STEP, 0.0);
    assert_eq!(s.clicks.first(), Some(&(at, 1)), "{:?}", s.clicks);
    assert_eq!(s.clicks.iter().filter(|c| c.0 == end).map(|c| c.1).collect::<Vec<_>>(), [1, 2, 1], "{:?}", s.clicks);
    assert!(s.alt, "⌥ Return is an ⌥-click");
    assert!(s.dragged.contains(&end) && s.dragged.iter().all(|p| p.y == at.y), "{:?}", s.dragged);
}
#[test]
fn the_hand_on_the_pointer_ends_it() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut s = Seen::default();
    let mut f = |ui: &mut Ui| canvas(ui, &mut s);
    h.settle(0.2, &mut f);
    h.run(&format!("command {KEY_POINTER}\nkey down"), &mut f).unwrap();
    assert!(h.ui.key_pointer().is_some());
    assert!(h.tree().nodes.iter().any(|n| n.path == "key-pointer"), "it is seen");
    assert!(h.ui.hint().contains("Esc"), "{}", h.ui.hint());
    h.run("mouse 20 20", &mut f).unwrap();
    assert!(h.ui.key_pointer().is_none());
    // and the command ends it too, letting go of what it held
    h.run(&format!("command {KEY_POINTER}\nkeydown space\nkey right\ncommand {KEY_POINTER}\nkey right"), &mut f).unwrap();
    assert!(h.ui.key_pointer().is_none());
    drop(f);
    assert!(!h.ui.input.any_down(), "nothing is held");
}
/// A right press where the cross is: by `POINTER_MENU`, or by ⌃ Return, the click with ⌃. The menu that it opens has the keys until it is closed, and the
/// cross waits where it is. Without the cross the command is a right press under the pointer in the hand, and says so where there is none.
#[test]
fn the_menu_of_a_place_is_opened_there() {
    use pn_ui::core::keypoint::POINTER_MENU;
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let (mut at, mut picked, mut clicks) = (vec![], vec![], 0);
    let mut f = |ui: &mut Ui| {
        let id = ui.make_id("canvas");
        let o = ui.interact(rect(0.0, 0.0, 400.0, 300.0), id, Sense::CLICK | Sense::DRAG);
        ui.node(id, "canvas", rect(0.0, 0.0, 400.0, 300.0), Role::Canvas, "Canvas", |_| {});
        clicks += o.clicked as usize;
        if o.right_clicked {
            at.push(ui.input.mouse);
        }
        if let Some(k) = ui.context_menu(&o, || Menu::new().item("one", "One").item("two", "Two")) {
            picked.push(k);
        }
    };
    h.settle(0.2, &mut f);
    // no pointer anywhere: it says so
    h.run(&format!("command {POINTER_MENU}"), &mut f).unwrap();
    assert!(!h.ui.any_popup() && h.ui.hint().contains("pointer"), "{}", h.ui.hint());
    h.run(&format!("command {KEY_POINTER}\nkey cmd+left\nkey up"), &mut f).unwrap();
    let place = h.ui.key_pointer().expect("on");
    for way in [format!("command {POINTER_MENU}"), "key ctrl+enter".into()] {
        h.run(&way, &mut f).unwrap();
        h.settle(0.2, &mut f);
        assert!(h.ui.any_popup(), "{way}: no menu");
        // the arrows and Return are the menu's, and so is Esc
        h.run("key down\nkey down\nkey enter", &mut f).unwrap();
        h.settle(0.2, &mut f);
        assert!(!h.ui.any_popup(), "{way}: Return chose nothing");
        assert_eq!(h.ui.key_pointer(), Some(place), "{way}: the cross waits where it is");
        h.run(&format!("{way}\nkey escape"), &mut f).unwrap();
        h.settle(0.2, &mut f);
        assert!(!h.ui.any_popup() && h.ui.key_pointer() == Some(place), "{way}: Esc closes the menu, not the cross");
    }
    // and then they are the pointer's again
    h.run("key right\nkey enter", &mut f).unwrap();
    assert_eq!(h.ui.key_pointer(), Some(place + vec2(STEP, 0.0)));
    h.run("key escape\nmouse 30 40", &mut f).unwrap();
    assert!(h.ui.key_pointer().is_none());
    h.run(&format!("command {POINTER_MENU}"), &mut f).unwrap();
    h.settle(0.2, &mut f);
    assert!(h.ui.any_popup(), "under the pointer in the hand");
    drop(f);
    assert_eq!(at, [place, place, place, place, vec2(30.0, 40.0)]);
    assert_eq!((picked, clicks), (vec!["two".to_string(), "two".to_string()], 1));
}
