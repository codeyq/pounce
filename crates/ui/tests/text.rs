//! Text editing with the input method.
use pn_ui::core::{Event, Headless, ImeEvent, Key, Mods};
use pn_ui::prelude::*;

fn field(text: &str) -> (Headless, String) {
    let mut h = Headless::new(400.0, 100.0, 1.0);
    let mut s = text.to_string();
    h.step(0.0, &mut |ui| {
        TextField::new("Name").show(ui, &mut s);
    });
    (h, s)
}
fn run(h: &mut Headless, s: &mut String, script: &str) {
    let mut f = |ui: &mut Ui| {
        TextField::new("Name").show(ui, s);
    };
    h.run(script, &mut f).unwrap();
}
fn ev(h: &mut Headless, s: &mut String, e: Event) {
    h.event(e);
    h.step(1.0 / 120.0, &mut |ui| {
        TextField::new("Name").show(ui, s);
    });
}
#[test]
fn pinyin_composition() {
    let (mut h, mut s) = field("");
    run(&mut h, &mut s, "click Name");
    for (t, sel) in [("n", 1), ("ni", 2), ("ni h", 4), ("ni hao", 6)] {
        ev(&mut h, &mut s, Event::Ime(ImeEvent::Marked { text: t.into(), sel: sel..sel, replace: None }));
    }
    let ime = h.ui.out.ime.clone().expect("editor tells the input method where it is");
    assert_eq!(ime.marked, Some(0..6));
    assert_eq!(ime.text, "ni hao");
    ev(&mut h, &mut s, Event::Ime(ImeEvent::Commit { text: "你好".into(), replace: None }));
    assert_eq!(s, "你好");
    // Plain typing continues after the commit; the caret moves by graphemes.
    run(&mut h, &mut s, "type 世界\nkey left\nkey backspace\ntype 🐈‍⬛\nkey left\nkey left");
    assert_eq!(s, "你好🐈‍⬛界");
    let ime = h.ui.out.ime.clone().unwrap();
    assert_eq!(ime.sel, 3..3);
}
#[test]
fn escape_cancels_the_composition_first() {
    let (mut h, mut s) = field("abc");
    run(&mut h, &mut s, "click Name\nkey cmd+right");
    ev(&mut h, &mut s, Event::Ime(ImeEvent::Marked { text: "zh".into(), sel: 2..2, replace: None }));
    ev(&mut h, &mut s, Event::Key { key: Key::Escape, mods: Mods::NONE, repeat: false });
    assert_eq!(s, "abc");
    assert!(!h.focus().is_none(), "still editing");
    ev(&mut h, &mut s, Event::Key { key: Key::Escape, mods: Mods::NONE, repeat: false });
    assert!(h.focus().is_none());
}
#[test]
fn dead_key_and_replacement() {
    let (mut h, mut s) = field("cafe");
    run(&mut h, &mut s, "click Name\nkey cmd+right");
    // Press-and-hold: the e is replaced.
    ev(&mut h, &mut s, Event::Ime(ImeEvent::Commit { text: "é".into(), replace: Some(3..4) }));
    assert_eq!(s, "café");
    ev(&mut h, &mut s, Event::Ime(ImeEvent::Marked { text: "´".into(), sel: 2..2, replace: None }));
    ev(&mut h, &mut s, Event::Ime(ImeEvent::Commit { text: "ú".into(), replace: None }));
    assert_eq!(s, "caféú");
}
#[test]
fn editing_commands() {
    let (mut h, mut s) = field("one two three");
    run(&mut h, &mut s, "click Name\nkey cmd+right\nkey alt+backspace");
    assert_eq!(s, "one two ");
    run(&mut h, &mut s, "key cmd+z\nkey cmd+left\nkey shift+alt+right\nkey cmd+x");
    assert_eq!(s, " two three");
    run(&mut h, &mut s, "key cmd+right\nkey cmd+v");
    assert_eq!(s, " two threeone");
    run(&mut h, &mut s, "key cmd+a\ntype x\nkey enter");
    assert_eq!(s, "x");
    assert!(h.focus().is_none(), "Enter commits");
    run(&mut h, &mut s, "dblclick Name\ntype y");
    assert_eq!(s, "y");
}
#[test]
fn letters_are_text_while_typing_and_commands_otherwise() {
    let mut h = Headless::new(400.0, 100.0, 1.0);
    h.ui.cmds.register(&[cmd("toggle.snap", "Snapping", "吸附").key("n")]);
    let (mut s, mut n) = (String::new(), 0);
    let mut f = |ui: &mut Ui| {
        TextField::new("Name").show(ui, &mut s);
        n += ui.command("toggle.snap") as i32;
    };
    h.step(0.0, &mut f);
    h.run("key n\nclick Name", &mut f).unwrap();
    h.event(Event::Key { key: Key::Char('n'), mods: Mods::NONE, repeat: false }).event(Event::Text("n".into()));
    h.step(0.01, &mut f);
    h.run("key esc\nkey n", &mut f).unwrap();
    drop(f);
    assert_eq!(n, 2);
}
#[test]
fn multiline_wraps_and_moves_by_lines() {
    let mut h = Headless::new(160.0, 200.0, 1.0);
    let mut s = String::from("一二三四五六七八九十一二三四五六七八九十");
    let mut f = |ui: &mut Ui| {
        TextField::new("Notes").multiline(2.0, 6.0).show(ui, &mut s);
    };
    h.step(0.0, &mut f);
    h.run("click Notes\nkey cmd+up\nkey down", &mut f).unwrap();
    let at = h.ui.out.ime.clone().unwrap().sel.start;
    assert!(at > 0 && at.is_multiple_of(3), "{at}");
    h.run("type \\n", &mut f).unwrap();
}
#[test]
fn text_that_is_kept_survives_escape() {
    for key in ["esc", "cmd+enter"] {
        let mut h = Headless::new(160.0, 200.0, 1.0);
        let mut s = String::from("Night");
        let mut f = |ui: &mut Ui| {
            TextField::new("Notes").multiline(2.0, 6.0).keep().show(ui, &mut s);
        };
        h.step(0.0, &mut f);
        h.run(&format!("click Notes\nkey cmd+down\ntype  01\nkey enter\ntype b\nkey {key}"), &mut f).unwrap();
        assert!(!h.ui.editing_text(), "{key} leaves");
        drop(f);
        assert!(s.contains("01") && s.contains("\nb"), "{key}: {s:?}");
    }
}
#[test]
fn combo_takes_text_and_choices() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut s = String::from("24");
    let items = [Choice::new("a", "23.976"), Choice::new("b", "25")];
    let mut f = |ui: &mut Ui| {
        ComboField::new("Rate", &items).show(ui, &mut s);
    };
    h.settle(0.1, &mut f);
    h.run("click Rate.menu/choices\nwait 0.2\nclick 25", &mut f).unwrap();
    drop(f);
    assert_eq!(s, "25");
    let mut f = |ui: &mut Ui| {
        ComboField::new("Rate", &items).show(ui, &mut s);
    };
    h.run("click Rate\nkey cmd+a\ntype 48\nkey enter", &mut f).unwrap();
    drop(f);
    assert_eq!(s, "48");
}
