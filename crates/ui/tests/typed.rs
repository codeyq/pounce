//! What is typed into a field that takes only some values (G-43, C-08, C-11, C-52): numbers, percentages, timecodes, colours. A value that
//! does not do stays with Return, and the field says what does, below it, wherever the pointer is; Esc gives the old value back. It holds
//! nothing: a press elsewhere, Tab, a key and a command act, the old value stands, and a toast offers the text again. A value that does is
//! taken over before the press means anything.
use pn_base::FrameRate;
use pn_ui::core::{Event, Headless, MouseButton};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::*;

#[derive(Copy, Clone, Debug, PartialEq)]
enum Field {
    Float,
    Percent,
    Int,
    Angle,
    Vec2,
    Boxed,
    Timecode,
    Hex,
}
const FIELDS: [Field; 8] = [Field::Float, Field::Percent, Field::Int, Field::Angle, Field::Vec2, Field::Boxed, Field::Timecode, Field::Hex];
struct App {
    h: Headless,
    field: Field,
    v: [f32; 4],
    frame: i64,
    color: Color,
    /// Object the field shows.
    object: usize,
    /// What was set, and for which object.
    log: Vec<(usize, String)>,
    pressed: usize,
    commands: usize,
    /// Commands that are run although the text is refused.
    saved: usize,
    other: String,
    /// What somebody else does in the next pass.
    poke: Option<&'static str>,
}
const BASE: TimeBase = TimeBase { rate: FrameRate { num: 60000, den: 1001 }, drop: true, start: 0 };
impl App {
    fn new(field: Field) -> App {
        let mut a = App {
            h: Headless::new(500.0, 400.0, 1.0),
            field,
            v: [2.0, 3.0, 0.0, 0.0],
            frame: 100,
            color: Color::hex(0x336699),
            object: 1,
            log: vec![],
            pressed: 0,
            commands: 0,
            saved: 0,
            other: String::new(),
            poke: None,
        };
        a.run("wait 0.2");
        a
    }
    fn path(&self) -> &'static str {
        match self.field {
            Field::Timecode => "tc",
            Field::Hex => "color/hex",
            Field::Vec2 => "x/Y",
            _ => "x/value",
        }
    }
    fn bad(&self) -> &'static str {
        match self.field {
            Field::Timecode => "99:99:99;99",
            Field::Hex => "12345",
            Field::Angle => "99999",
            _ => "250",
        }
    }
    fn good(&self) -> (&'static str, &'static str) {
        match self.field {
            Field::Timecode => ("00:00:02;00", "120"),
            Field::Hex => ("112233", "112233"),
            Field::Vec2 => ("7", "[2.0, 7.0]"),
            _ => ("7", "7"),
        }
    }
    fn run(&mut self, script: &str) {
        let App { h, field, v, frame, color, object, log, pressed, commands, saved, other, poke } = self;
        let mut f = |ui: &mut Ui| {
            if ui.cmds.get("app.other").is_none() {
                ui.cmds.register(&[
                    cmd("app.other", "Other", "其他").key("cmd+9"),
                    cmd("app.plain", "Plain", "普通").key("k"),
                    cmd("app.save", "Save", "存储").key("cmd+s"),
                    cmd("edit.undo", "Undo", "撤销").key("cmd+z"),
                ]);
            }
            ui.protect(&["app.save", "edit.undo"]);
            if let Some(c) = poke.take() {
                ui.run(c);
            }
            for c in ["app.save", "edit.undo"] {
                *saved += ui.command(c) as usize;
            }
            for c in ["app.other", "app.plain"] {
                *commands += ui.command(c) as usize;
            }
            // what stands before the field in the window acts on a press in the same pass
            let id = ui.make_id("list");
            if ui.interact(rect(0.0, 200.0, 500.0, 100.0), id, Sense::CLICK).pressed {
                *pressed += 1;
                *object += 1;
            }
            let was = *object;
            let addr = format!("clip:{was}.x");
            let at = rect(20.0, 20.0, 260.0, 24.0);
            let d = match *field {
                Field::Percent => ParamDesc { unit: "%", ..ParamDesc::float("x", "X").range(0.0, 100.0) },
                Field::Int => ParamDesc::int("x", "X").range(0.0, 10.0),
                Field::Angle => ParamDesc::angle("x", "X"),
                Field::Vec2 => ParamDesc { comp_names: &["X", "Y"], ..ParamDesc::vec2("x", "X").range(-10.0, 10.0) },
                _ => ParamDesc::float("x", "X").range(0.0, 10.0),
            };
            match *field {
                Field::Timecode => {
                    if Timecode::new(Caption::keyed("tc", "Timecode"), BASE).at(at).show(ui, frame).changed {
                        log.push((was, frame.to_string()));
                    }
                }
                Field::Hex => {
                    let d = ParamDesc::color("color", "Colour");
                    let val = ParamVal { addr: &addr, ..ParamVal::new(color.to_array()) };
                    for a in ui.param_at(at, &d, &val, ParamLook::Row) {
                        if let ParamAct::Set { v, .. } = a {
                            *color = Color::from_array(v);
                            log.push((was, color.to_hex()));
                        }
                    }
                }
                _ => {
                    let val = ParamVal { addr: &addr, ..ParamVal::new(*v) };
                    for a in ui.param_at(at, &d, &val, if *field == Field::Boxed { ParamLook::Strip } else { ParamLook::Row }) {
                        if let ParamAct::Set { v: n, comps, .. } = a {
                            for i in 0..4 {
                                if comps & (1 << i) != 0 {
                                    v[i] = n[i];
                                }
                            }
                            log.push((was, if d.kind == ParamKind::Vec2 { format!("{:?}", &v[..2]) } else { format!("{}", v[0]) }));
                        }
                    }
                }
            }
            Button::cmd("app.save").at(rect(300.0, 330.0, 80.0, 22.0)).show(ui);
            Button::cmd("app.other").at(rect(400.0, 330.0, 80.0, 22.0)).show(ui);
            TextField::new(Caption::keyed("other", "Other")).at(rect(20.0, 330.0, 200.0, 22.0)).show(ui, other);
        };
        h.run(script, &mut f).unwrap_or_else(|e| panic!("{field:?}: {e:#}\n{}", h.dump()));
    }
    fn open(&mut self, text: &str) {
        let (p, how) = (self.path(), self.how());
        self.run(&format!("{how} {p}\nwait 0.1\nkey cmd+a\ntype {text}"));
    }
    /// What opens it for typing: a click on a number (a double-click puts it back, G-31); a time and a text open by a double-click too.
    fn how(&self) -> &'static str {
        match self.field {
            Field::Timecode | Field::Hex => "dblclick",
            _ => "click",
        }
    }
    /// What the field says below itself.
    fn note(&self) -> Option<Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("/refused") || n.path == "refused").cloned()
    }
    fn toast(&self) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Toast).map(|n| n.label.clone())
    }
    fn editing(&self) -> Option<String> {
        self.h.ui.edited_text().map(str::to_string)
    }
    #[track_caller]
    fn refused(&self, what: &str) {
        let what = format!("{:?}, {what}", self.field);
        let n = self.note().unwrap_or_else(|| panic!("{what}: says nothing\n{}", self.h.dump()));
        assert_eq!(self.editing().as_deref(), Some(self.bad()), "{what}: the text stays and has the focus");
        assert!(self.log.is_empty(), "{what}: {:?}", self.log);
        // below the field, on the left, inside the window
        let f = self.h.tree().find(self.path()).unwrap().rect;
        assert!(n.rect.y >= f.b() && n.rect.y - f.b() <= 8.0 && n.rect.x < f.r() && n.rect.r() <= 496.0, "{what}: {:?} {f:?}", n.rect);
        assert!(!self.h.tree().nodes.iter().any(|n| n.role == Role::Tooltip), "{what}: a note, no tooltip");
    }
}
/// Return with a value that does not do: it stays, the field says what does and that Esc gives the old value back.
#[test]
fn a_refused_value_stays_and_says_why() {
    for (lang, word, esc) in [(Lang::En, "Allowed:", "Esc gives the old value back"), (Lang::Zh, "允许范围：", "Esc 恢复原值")] {
        set_thread_lang(Some(lang));
        for field in FIELDS {
            // where the pointer is does not matter
            for away in [false, true] {
                let mut a = App::new(field);
                let bad = a.bad();
                a.open(bad);
                if away {
                    a.run("mouse 480 390\nwait 0.1");
                }
                a.run("key enter");
                a.refused(&format!("Return, away {away}, at once"));
                let says = a.note().unwrap().label;
                assert!(says.contains(if field == Field::Hex { "RRGGBB" } else { word }) && says.contains(esc), "{field:?}: {says}");
                if !away {
                    assert!(a.h.ui.hint().contains(esc), "{field:?}: the hint line, {}", a.h.ui.hint());
                }
                a.run("wait 1.5");
                a.refused(&format!("Return, away {away}, later"));
                a.run("key enter\nkey enter");
                a.refused("Return again and again");
                // Esc gives the old value back
                a.run("key esc\nwait 0.2");
                assert!(a.note().is_none() && a.editing().is_none() && a.log.is_empty(), "{field:?}: {:?}", a.log);
                assert_eq!((a.v, a.frame, a.color), ([2.0, 3.0, 0.0, 0.0], 100, Color::hex(0x336699)));
                assert!(a.toast().is_none(), "{field:?}: nothing to offer after Esc");
                a.run("down 250 250\nup 250 250");
                assert_eq!(a.pressed, 1);
            }
        }
    }
    set_thread_lang(Some(Lang::En));
}
/// It holds nothing: a press, a key and a command elsewhere act; the old value stands, and a toast says what was not taken and offers it again.
#[test]
fn a_refused_value_is_left_like_any_other() {
    for (lang, again, word) in [(Lang::En, "Type again", "Allowed:"), (Lang::Zh, "重新输入", "允许范围：")] {
        set_thread_lang(Some(lang));
        for field in FIELDS {
            for returned in [false, true] {
                for (end, pressed, commands) in [
                    ("down 250 250\nup 250 250", 1, 0),
                    ("command app.other", 0, 1),
                    ("key cmd+9", 0, 1),
                    ("click app.other", 0, 1),
                    ("down 60 340\nup 60 340", 0, 0),
                    ("key tab", 0, 0),
                    ("key shift+tab", 0, 0),
                ] {
                    let name = format!("{field:?}, {end}, after Return {returned}");
                    let mut a = App::new(field);
                    let bad = a.bad();
                    a.open(bad);
                    if returned {
                        a.run("key enter");
                    }
                    a.run(end);
                    a.run("wait 0.2");
                    assert_eq!((a.pressed, a.commands), (pressed, commands), "{name}: it acts");
                    assert!(a.note().is_none() && a.editing().as_deref() != Some(bad) && a.log.is_empty(), "{name}: {:?} {:?}", a.editing(), a.log);
                    assert_eq!((a.v, a.frame, a.color), ([2.0, 3.0, 0.0, 0.0], 100, Color::hex(0x336699)), "{name}: the old value stands");
                    let t = a.toast().unwrap_or_else(|| panic!("{name}: says nothing"));
                    assert!(t.contains(bad) && t.contains(if field == Field::Hex { "RRGGBB" } else { word }), "{name}: {t}");
                    // it stays until the next one
                    a.run("wait 15");
                    assert_eq!(a.toast().as_deref(), Some(&t[..]), "{name}");
                    // again: the field is open with the text, the caret at its end
                    a.object = 1;
                    let b = a.h.tree().nodes.iter().find(|n| n.label == again).unwrap_or_else(|| panic!("{name}: no action")).path.clone();
                    a.run(&format!("click {b}\nwait 0.2"));
                    a.refused(&format!("{end}, again"));
                    assert!(a.toast().is_none(), "{name}: {:?}", a.toast());
                    let last = bad.chars().last().unwrap();
                    a.run("type 55");
                    assert_eq!(a.editing(), Some(format!("{bad}55")), "{name}: the caret is at the end ({last})");
                    // left once more, and another toast takes the offer
                    a.run("key cmd+9\nwait 0.1");
                    assert!(a.toast().is_some_and(|t| t.contains(&format!("{bad}55"))), "{name}: {:?}", a.toast());
                    a.h.ui.toast(Toast::new(ToastKind::Info, "other"));
                    a.run("wait 0.1");
                    assert_eq!(a.toast().as_deref(), Some("other"), "{name}");
                    a.run("command field.again\nwait 0.2");
                    assert!(a.editing().as_deref() != Some(&format!("{bad}55")), "{name}");
                }
            }
        }
    }
    set_thread_lang(Some(Lang::En));
}
#[test]
fn a_correction_is_taken_and_the_note_goes() {
    for field in FIELDS {
        let mut a = App::new(field);
        let (bad, (good, set)) = (a.bad(), a.good());
        a.open(bad);
        a.run("key enter");
        a.refused("Return");
        a.run(&format!("key cmd+a\ntype {good}"));
        assert!(a.note().is_some_and(|n| !n.flags.has(Flags::SELECTED)), "{field:?}: what does stays to be read while it is corrected");
        a.run("key enter\nwait 0.1");
        assert_eq!(a.log, [(1, set.to_string())], "{field:?}");
        assert!(a.note().is_none() && a.editing().is_none(), "{field:?}");
    }
}
/// What does is taken over for what it was typed for, before the press or the command that ends it means anything.
#[test]
fn a_press_or_a_command_takes_the_text_over_first() {
    for field in FIELDS {
        for end in ["key enter", "key tab", "down 250 250\nup 250 250", "command app.other", "key cmd+9", "down 60 340\nup 60 340"] {
            let mut a = App::new(field);
            let (good, set) = a.good();
            a.open(good);
            a.run(end);
            a.run("wait 0.2");
            assert_eq!(a.log, [(1, set.to_string())], "{field:?}, {end}");
            let (p, c) = ((end.contains("250")) as usize, end.contains("app.other") as usize + end.contains("cmd+9") as usize);
            assert_eq!((a.pressed, a.commands), (p, c), "{field:?}, {end}: the press or the command is one");
            assert!(a.note().is_none());
        }
    }
}
/// A press inside the field sets the caret; plain keys are text; the field is not ended by its own pass.
#[test]
fn a_press_in_the_field_is_the_fields() {
    for field in FIELDS {
        let mut a = App::new(field);
        let bad = a.bad();
        a.open(bad);
        let p = a.path();
        a.run(&format!("click {p}\nwait 0.6\nclick {p}\nkey right"));
        assert_eq!(a.editing().as_deref(), Some(bad), "{field:?}");
        a.run("key k");
        assert_eq!(a.commands, 0);
        a.run("key enter");
        a.run(&format!("click {p}\nwait 0.6"));
        assert_eq!(a.editing().as_deref(), Some(bad), "{field:?}: also after it was refused");
    }
}
/// Nothing typed: a press elsewhere is a press elsewhere.
#[test]
fn an_unchanged_field_closes_without_a_word() {
    for field in FIELDS {
        let mut a = App::new(field);
        let (p, how) = (a.path(), a.how());
        a.run(&format!("{how} {p}\nwait 0.1\ndown 250 250\nup 250 250\nwait 0.1"));
        assert!(a.log.is_empty() && a.pressed == 1 && a.note().is_none() && a.editing().is_none(), "{field:?}: {:?}", a.log);
    }
}
#[test]
fn what_is_no_number_says_so() {
    for (text, field) in [
        ("abc", Field::Float),
        ("=1 2", Field::Float),
        ("@clip:1.opacity", Field::Float),
        ("=100*3", Field::Float),
        ("1/0", Field::Float),
        ("", Field::Timecode),
        ("x", Field::Timecode),
    ] {
        let mut a = App::new(field);
        let (p, how) = (a.path(), a.how());
        a.run(&format!("{how} {p}\nwait 0.1\nkey cmd+a"));
        if text.is_empty() {
            a.run("key backspace\nkey enter");
            // nothing is no time, and no reason to keep the field open
            assert!(a.log.is_empty());
            continue;
        }
        a.run(&format!("type {text}\nkey enter\nwait 0.3"));
        assert_eq!(a.editing().as_deref(), Some(text));
        assert!(a.note().is_some() && a.log.is_empty(), "{text}: {:?}", a.log);
    }
}
/// A formula that names something is for the application to read, which says what it cannot: the field lets go of it, and sets nothing itself.
#[test]
fn a_formula_is_handed_on() {
    for text in ["=abc", "=time*2", "=@clip:1.opacity"] {
        let mut a = App::new(Field::Float);
        let p = a.path();
        a.run(&format!("click {p}\nwait 0.1\nkey cmd+a\ntype {text}\nkey enter\nwait 0.3"));
        assert!(a.editing().is_none() && a.note().is_none(), "{text}: {:?}", a.note());
        assert_eq!(a.v[0], 2.0, "{text}");
    }
}
/// Hours to 23, minutes and seconds to 59, frames below the rate; digits that fill from the right are counted on.
#[test]
fn timecodes_of_a_day() {
    let ok = [("23:59:59;59", 5_178_815 + 605), ("00:00:59;59", 3599), ("9999", 99 * 60 + 99), ("+10", 110), ("120f", 120), ("2s", 120)];
    let _ = ok;
    for t in [
        "24:00:00;00",
        "00:60:00;00",
        "00:00:60;00",
        "00:00:00;60",
        "99:99:99;99",
        "99999999",
        "+24:00:00;00",
        "00:00:00:99",
        "-00:00:99;00",
    ] {
        let mut a = App::new(Field::Timecode);
        a.run(&format!("dblclick tc\nwait 0.1\nkey cmd+a\ntype {t}\nkey enter\nwait 0.1"));
        let n = a.note().unwrap_or_else(|| panic!("{t}: {}", a.frame));
        assert!(n.label.contains("00:00:00;00 – 23:59:59;59"), "{t}: {}", n.label);
        assert_eq!((a.frame, a.editing().as_deref()), (100, Some(t)));
    }
    for (t, f) in [("00:00:59;59", 3599), ("23:59:59;59", -1), ("9999", 99 * 60 + 99), ("+10", 110), ("120f", 120), ("00:01:00;04", 3600)] {
        let mut a = App::new(Field::Timecode);
        a.run(&format!("dblclick tc\nwait 0.1\nkey cmd+a\ntype {t}\nkey enter\nwait 0.1"));
        assert!(a.note().is_none(), "{t}: {}", a.note().unwrap().label);
        assert!(a.frame == f || f < 0 && a.frame > 5_000_000, "{t}: {}", a.frame);
    }
}
/// A text that is full says that the rest was left out; nothing else changes.
#[test]
fn a_full_text_says_so() {
    pn_ui::text::edit::set_text_limits(20, 40);
    let mut h = Headless::new(400.0, 200.0, 1.0);
    let mut s = String::new();
    let mut f = |ui: &mut Ui| {
        TextField::new(Caption::keyed("name", "Name")).at(rect(20.0, 20.0, 200.0, 22.0)).show(ui, &mut s);
    };
    h.run("wait 0.1\nclick name\ntype 0123456789", &mut f).unwrap();
    let note = |h: &Headless| h.tree().nodes.iter().find(|n| n.path.ends_with("refused")).map(|n| n.label.clone());
    assert_eq!(note(&h), None);
    h.run("type 0123456789abc", &mut f).unwrap();
    assert!(note(&h).is_some_and(|t| t.contains("left out")), "{:?}", note(&h));
    h.run("mouse 390 190\nwait 1", &mut f).unwrap();
    assert!(note(&h).is_some(), "stays until something else is typed");
    h.run("key backspace", &mut f).unwrap();
    assert_eq!(note(&h), None);
    h.event(Event::MouseDown { pos: pn_base::vec2(390.0, 190.0), button: MouseButton::Left, clicks: 1 });
    h.run("up 390 190\nwait 0.1", &mut f).unwrap();
    drop(f);
    assert_eq!(s, "0123456789012345678");
    pn_ui::text::edit::set_text_limits(usize::MAX, usize::MAX);
}
/// Every component opens by its own click, also where two have the same short name (a Chinese range with a soft end on both sides).
#[test]
fn components_with_the_same_name() {
    for (path, want) in
        [("x/低", [7.0, 2.0, 3.0, 4.0]), ("x/高", [1.0, 7.0, 3.0, 4.0]), ("x/柔", [1.0, 2.0, 7.0, 4.0]), ("x/柔~2", [1.0, 2.0, 3.0, 7.0])]
    {
        let mut h = Headless::new(500.0, 200.0, 1.0);
        let d = ParamDesc { comp_names: &["低", "高", "柔", "柔"], ..ParamDesc::vec4("x", "X").range(0.0, 10.0) };
        let mut v = [1.0f32, 2.0, 3.0, 4.0];
        let mut f = |ui: &mut Ui| {
            for a in ui.param_at(rect(20.0, 20.0, 300.0, 48.0), &d, &ParamVal { addr: "clip:1.x", ..ParamVal::new(v) }, ParamLook::Row) {
                if let ParamAct::Set { v: n, comps, .. } = a {
                    (0..4).filter(|i| comps & (1 << i) != 0).for_each(|i| v[i] = n[i]);
                }
            }
        };
        h.run(&format!("wait 0.1\nclick {path}\nwait 0.1\nkey cmd+a\ntype 7\nkey enter\nwait 0.1"), &mut f).unwrap();
        drop(f);
        assert_eq!(v, want, "{path}");
    }
}
/// What protects the work runs beside a field whose text is refused, by key, menu, button and from elsewhere, and the field stays open.
#[test]
fn saving_and_undo_run_beside_a_refused_text() {
    for field in FIELDS {
        for end in ["key cmd+s", "command app.save", "click app.save", "command edit.undo"] {
            let mut a = App::new(field);
            let bad = a.bad();
            a.open(bad);
            a.run("key enter");
            for n in 1..=3 {
                a.run(end);
                a.run("mouse 490 5\nwait 0.2");
                assert_eq!((a.saved, a.commands), (n, 0), "{field:?}, {end}");
                a.refused(end);
                assert!(a.toast().is_none(), "{field:?}, {end}");
            }
            a.run("key esc\nwait 0.1");
            assert!(a.note().is_none() && a.log.is_empty());
        }
        // a value that does is taken over first, and is in what is saved
        let mut a = App::new(field);
        let (good, set) = a.good();
        a.open(good);
        a.run("key cmd+s\nwait 0.1");
        assert_eq!((a.saved, &a.log[..]), (1, &[(1, set.to_string())][..]), "{field:?}");
    }
}
/// Undo with a refused text: first what was typed, then, with nothing left, the project's.
#[test]
fn undo_in_a_refused_text() {
    let mut a = App::new(Field::Float);
    a.open("250");
    a.run("key enter");
    for _ in 0..6 {
        a.run("key cmd+z");
    }
    assert!(a.saved >= 1 && a.h.ui.edited_text().is_some() && a.log.is_empty(), "{} {:?}", a.saved, a.log);
}
/// A command that no event brought: the text comes first; one that is refused is left, and offered again.
#[test]
fn a_command_from_elsewhere_waits() {
    for field in FIELDS {
        let mut a = App::new(field);
        let (good, set) = a.good();
        a.open(good);
        a.poke = Some("app.other");
        a.run("wait 0.2");
        assert_eq!((a.commands, &a.log[..]), (1, &[(1, set.to_string())][..]), "{field:?}");
        let mut a = App::new(field);
        let bad = a.bad();
        a.open(bad);
        a.poke = Some("app.other");
        a.run("wait 0.2");
        assert_eq!((a.commands, a.editing(), a.log.len()), (1, None, 0), "{field:?}");
        assert!(a.toast().is_some_and(|t| t.contains(bad)), "{field:?}: {:?}", a.toast());
        a.run("command field.again\nwait 0.2");
        a.refused("again");
        a.poke = Some("app.save");
        a.run("wait 0.2");
        assert_eq!(a.saved, 1, "{field:?}");
        a.refused("saving from elsewhere");
    }
}
/// Texts that are somebody's own until they end: a press elsewhere ends them first; a press in the popover that they close is nothing else;
/// one that a command refuses comes back.
#[test]
fn texts_end_before_the_press() {
    let mut h = Headless::new(500.0, 400.0, 1.0);
    let (mut object, mut text, mut log, mut under) = (1usize, String::from("name"), vec![], 0);
    let (mut open, mut refuse) = (true, true);
    let mut f = |ui: &mut Ui| {
        let id = ui.make_id("list");
        if ui.interact(rect(0.0, 0.0, 500.0, 400.0), id, Sense::CLICK).pressed {
            under += 1;
            object += 1;
        }
        let pid = ui.make_id("pop");
        if std::mem::take(&mut open) {
            ui.open_popup(pid, Id::NONE);
            let fid = Id::NONE;
            let _ = fid;
        }
        let was = object;
        let mut end = false;
        ui.popup(pid, &PopupOpts::new(rect(100.0, 100.0, 10.0, 10.0), 200.0).height(120.0), |ui| {
            let o = TextField::new(Caption::keyed("name", "Name")).fill().held().show(ui, &mut text);
            if o.ended {
                if std::mem::take(&mut refuse) {
                    assert!(ui.typed_refused("no such name"));
                } else {
                    log.push((was, text.clone()));
                    end = true;
                }
            }
        });
        if end {
            ui.close_popup(pid);
        }
    };
    h.run("wait 0.2\nclick name\nkey cmd+a\ntype abc\nkey enter\nwait 0.1", &mut f).unwrap();
    // refused once: it is there again
    assert_eq!(h.ui.edited_text(), Some("abc"));
    let note = |h: &Headless| h.tree().nodes.iter().find(|n| n.path.ends_with("refused")).map(|n| n.label.clone());
    assert_eq!(note(&h).as_deref(), Some("no such name · Esc gives the old value back"));
    h.run("key right\ntype d", &mut f).unwrap();
    assert_eq!(note(&h), None);
    // in the popover, beside the field: it ends, the popover closes, nothing beneath is pressed
    h.run("down 150 200\nup 150 200\nwait 0.2", &mut f).unwrap();
    drop(f);
    assert_eq!((log, under, object), (vec![(1, "abcd".to_string())], 0, 1));
    // elsewhere: for the object it was typed for, then the press
    let mut h = Headless::new(500.0, 400.0, 1.0);
    let (mut object, mut text, mut log) = (1usize, String::from("name"), vec![]);
    let mut f = |ui: &mut Ui| {
        let id = ui.make_id("list");
        if ui.interact(rect(0.0, 200.0, 500.0, 200.0), id, Sense::CLICK).pressed {
            object += 1;
        }
        if TextField::new(Caption::keyed("name", "Name")).at(rect(20.0, 20.0, 200.0, 22.0)).show(ui, &mut text).ended {
            log.push((object, text.clone()));
        }
    };
    h.run("wait 0.1\nclick name\nkey cmd+a\ntype abc\ndown 50 300\nup 50 300\nwait 0.1", &mut f).unwrap();
    drop(f);
    assert_eq!((log, object), (vec![(1, "abc".to_string())], 2));
}
