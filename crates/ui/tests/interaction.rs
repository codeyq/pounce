//! Pointer, keyboard, focus and layers through the same passes the window uses.
use pn_ui::core::{Event, Headless, Key, Mods, MouseButton};
use pn_ui::prelude::*;

fn step(h: &mut Headless, f: &mut dyn FnMut(&mut Ui)) {
    h.step(1.0 / 120.0, f);
}
#[test]
fn topmost_layer_takes_the_press() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let (mut under, mut over, mut open) = (0, 0, false);
    let mut f = |ui: &mut Ui| {
        let b = Button::new("Under").at(rect(20.0, 20.0, 200.0, 100.0)).show(ui);
        under += b.clicked as i32;
        let pop = b.id.child("pop");
        if !open {
            open = true;
            ui.open_popup(pop, b.id);
        }
        ui.popup(pop, &PopupOpts::new(rect(20.0, 20.0, 10.0, 10.0), 160.0).side(Side::Over), |ui| {
            over += Button::new("Over").show(ui).clicked as i32;
        });
    };
    h.settle(0.5, &mut f);
    h.run("click Over", &mut f).unwrap();
    // A press outside of the popover closes it and does not fall through a menu, but plain popovers do not swallow it.
    h.run("down 200 110\nup 200 110", &mut f).unwrap();
    assert_eq!((under, over), (1, 1));
}
#[test]
fn overlapping_widgets_later_wins_and_clips_apply() {
    let mut h = Headless::new(300.0, 200.0, 1.0);
    let (mut a, mut b) = (0, 0);
    let mut f = |ui: &mut Ui| {
        let ida = ui.make_id("a");
        a += ui.interact(rect(0.0, 0.0, 100.0, 100.0), ida, Sense::CLICK).clicked as i32;
        ui.draw.push_clip(rect(0.0, 0.0, 50.0, 100.0));
        let idb = ui.make_id("b");
        b += ui.interact(rect(0.0, 0.0, 100.0, 100.0), idb, Sense::CLICK).clicked as i32;
        ui.draw.pop_clip();
    };
    step(&mut h, &mut f);
    h.run("down 20 20\nup 20 20\ndown 80 20\nup 80 20", &mut f).unwrap();
    assert_eq!((a, b), (1, 1));
}
#[test]
fn drag_starts_after_three_points_and_escape_restores() {
    const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
    let mut h = Headless::new(500.0, 120.0, 1.0);
    let mut v = 0.5f32;
    let mut log = vec![];
    let mut f = |ui: &mut Ui| {
        let r = ui.param(&D, &mut v);
        if r.changed || r.ended || r.cancelled {
            log.push((v, r.began, r.ended, r.cancelled));
        }
    };
    step(&mut h, &mut f);
    let n = h.tree().find("gain/slider").unwrap().rect;
    let (x, y) = (n.x + n.w * 0.2, n.cy());
    // A press far from the thumb changes nothing, nor do two points of travel.
    h.run(&format!("down {x} {y}\nmouse {} {y}\nup {} {y}", x + 2.0, x + 2.0), &mut f).unwrap();
    h.run(&format!("down {x} {y}\nmouse {} {y}\nmouse {} {y}", x + 5.0, x + 45.0), &mut f).unwrap();
    h.key("esc");
    step(&mut h, &mut f);
    h.run(&format!("up {} {y}", x + 45.0), &mut f).unwrap();
    step(&mut h, &mut f);
    drop(f);
    assert!(log[0].1 && !log[0].2 && log[0].0 > 0.5, "{log:?}");
    let last = log.last().unwrap();
    assert!(last.3 && last.0 == 0.5, "{log:?}");
    assert_eq!(v, 0.5);
}
#[test]
fn number_scrub_math() {
    const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 400.0);
    let mut h = Headless::new(500.0, 120.0, 1.0);
    let mut v = 100.0f32;
    let mut f = |ui: &mut Ui| {
        ui.param(&D, &mut v);
    };
    step(&mut h, &mut f);
    // Full range over 400 points: one per point, after the 3 + 1 points that make it a drag.
    h.run("drag gain/value 50 0 25", &mut f).unwrap();
    drop(f);
    assert!((v - 148.0).abs() <= 2.0, "{v}");
    let start = v;
    let mut f = |ui: &mut Ui| {
        ui.param(&D, &mut v);
    };
    h.run("mods shift\ndrag gain/value 100 0 50\nmods", &mut f).unwrap();
    drop(f);
    assert!((v - start - 9.8).abs() <= 0.6, "{}", v - start);
    let mut f = |ui: &mut Ui| {
        ui.param(&D, &mut v);
    };
    h.run("mods cmd\ndrag gain/value 40 0 20\nmods", &mut f).unwrap();
    drop(f);
    assert_eq!(v % 20.0, 0.0, "stepped drags land on round values: {v}");
}
/// A click types a number, what is out of range is refused, and a double-click puts it back (G-31, G-43). (The name is older than that: the evidence of
/// `docs/qa` names it.)
#[test]
fn double_click_types_and_out_of_range_is_refused() {
    const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 10.0);
    let mut h = Headless::new(500.0, 120.0, 1.0);
    let mut v = 2.0f32;
    let mut f = |ui: &mut Ui| {
        ui.param(&D, &mut v);
    };
    step(&mut h, &mut f);
    h.run("click gain/value\ntype 1+2\nkey enter", &mut f).unwrap();
    drop(f);
    assert_eq!(v, 3.0);
    let mut f = |ui: &mut Ui| {
        ui.param(&D, &mut v);
    };
    h.run("click gain/value\ntype 99\nkey enter", &mut f).unwrap();
    let still = h.ui.is_editing(h.focus());
    h.run("key esc", &mut f).unwrap();
    // a double-click on the number puts it back, and nothing is typed (G-31)
    h.run("wait 1\ndblclick gain/value\nwait 0.1", &mut f).unwrap();
    let typing = h.ui.is_editing(h.focus());
    drop(f);
    assert!(still, "refused input stays open");
    assert_eq!((v, typing), (D.def[0], false));
}
#[test]
fn subject_verbs_reach_the_parameter() {
    const A: ParamDesc = ParamDesc::float("a", "A").range(0.0, 10.0).def(1.0).decimals(1);
    const B: ParamDesc = ParamDesc::float("b", "B").range(0.0, 10.0).def(5.0).decimals(1);
    let mut h = Headless::new(500.0, 120.0, 1.0);
    let (mut a, mut b) = (3.0f32, 7.0f32);
    let mut f = |ui: &mut Ui| {
        ui.param(&A, &mut a);
        ui.param(&B, &mut b);
    };
    step(&mut h, &mut f);
    h.run("click a/slider\nkey r", &mut f).unwrap();
    assert!(h.tree().find("a").unwrap().flags.has(Flags::SELECTED));
    // Tab goes to the next parameter, copy and paste act on the subject.
    h.run("key cmd+c\nkey tab\nkey cmd+v", &mut f).unwrap();
    h.run("key ]", &mut f).unwrap();
    drop(f);
    assert_eq!(a, 1.0);
    assert!((b - 2.0).abs() < 0.01, "{b}");
}
#[test]
fn focus_traversal_and_escape_order() {
    let mut h = Headless::new(500.0, 300.0, 1.0);
    let (mut x, mut y, mut on) = (String::from("one"), String::from("two"), false);
    let mut f = |ui: &mut Ui| {
        TextField::new("First").show(ui, &mut x);
        Toggle::new("Switch").show(ui, &mut on);
        TextField::new("Second").show(ui, &mut y);
    };
    step(&mut h, &mut f);
    h.run("click First\nkey tab", &mut f).unwrap();
    assert!(h.focus().is_none(), "Tab gives the keyboard back to the commands");
    h.platform().full_keyboard = true;
    h.run("click First\nkey tab", &mut f).unwrap();
    let focus = h.focus();
    assert_eq!(h.tree().by_id(focus).unwrap().label, "Switch");
    h.run("key space", &mut f).unwrap();
    h.run("click First\nkey cmd+a\ntype changed\nkey esc", &mut f).unwrap();
    drop(f);
    assert!(on);
    assert_eq!(x, "one", "Escape leaves text editing without committing");
    assert!(h.focus().is_none());
}
/// Tab walks through a popover and stays in it, and it never ends in a field of the page.
#[test]
fn tab_stays_where_it_belongs() {
    let mut h = Headless::new(600.0, 400.0, 1.0);
    let (mut page, mut name, mut on, mut cut) = (String::new(), String::from("A001"), false, 0);
    let mut tc = 0i64;
    let mut f = |ui: &mut Ui| {
        ui.cmds.register(&[cmd("cut.split", "Split", "分割").key("b")]);
        cut += ui.command("cut.split") as i32;
        Timecode::new("Timecode", TimeBase::new(pn_base::FrameRate::new(24, 1))).show(ui, &mut tc);
        TextField::new("Page").show(ui, &mut page);
        let o = Button::new("Open").show(ui);
        let id = o.id.child("pop");
        if o.clicked {
            ui.toggle_popup(id, o.id);
        }
        ui.popup(id, &PopupOpts::new(o.rect, 200.0), |ui| {
            TextField::new("Name").show(ui, &mut name);
            Toggle::new("Flag").show(ui, &mut on);
        });
    };
    step(&mut h, &mut f);
    // a name that was typed: Tab ends it, the next letter is a command
    h.run("click Page\ntype x\nkey tab\nkey b", &mut f).unwrap();
    assert!(h.focus().is_none());
    h.run("click Open\nwait 0.2", &mut f).unwrap();
    let mut seen = vec![];
    for _ in 0..4 {
        h.run("key tab", &mut f).unwrap();
        let id = h.focus();
        seen.push(h.tree().by_id(id).map(|n| n.label.clone()).unwrap_or_default());
    }
    assert_eq!(seen, ["Name", "Flag", "Name", "Flag"]);
    h.run("key esc\nwait 0.2\nkey b", &mut f).unwrap();
    drop(f);
    assert_eq!((cut, page.as_str()), (2, "x"));
}
#[test]
fn tab_while_typing_takes_the_subject_along() {
    const P: ParamDesc = ParamDesc::vec2("pos", "Position").unit("px");
    const M: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 10.0);
    const FLAG: ParamDesc = ParamDesc::bool("flip", "Flip");
    const ZOOM: ParamDesc = ParamDesc::float("zoom", "Zoom").range(0.0, 10.0);
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let (mut p, mut g, mut flip, mut zoom) = ([0.0f32; 4], 0.0f32, 0.0f32, 1.0f32);
    let mut f = |ui: &mut Ui| {
        // a setting of the interface is not a parameter of the clip
        ui.param(&ZOOM, &mut zoom);
        let set = |acts: Vec<ParamAct>, v: &mut [f32; 4]| {
            for a in acts {
                if let ParamAct::Set { v: n, .. } = a {
                    *v = n;
                }
            }
        };
        let a = ui.param_row(&P, &ParamVal { v: p, addr: "clip:1.pos", ..Default::default() });
        set(a, &mut p);
        let mut v = [flip, 0.0, 0.0, 0.0];
        let a = ui.param_row(&FLAG, &ParamVal { v, addr: "clip:1.flip", ..Default::default() });
        set(a, &mut v);
        flip = v[0];
        let mut v = [g, 0.0, 0.0, 0.0];
        let a = ui.param_row(&M, &ParamVal { v, addr: "clip:1.gain", ..Default::default() });
        set(a, &mut v);
        g = v[0];
        ui.relayout();
    };
    step(&mut h, &mut f);
    h.ui.set_subject("clip:1");
    h.run("key tab", &mut f).unwrap();
    assert_eq!(h.ui.subject(), "clip:1.pos", "from a clip to its first parameter");
    h.run("key enter\nkey cmd+a\ntype 12\nkey tab\nkey cmd+a\ntype 34\nkey tab", &mut f).unwrap();
    assert_eq!((h.ui.subject(), h.focus().is_none()), ("clip:1.flip", true));
    h.run("key tab\nkey enter\nkey cmd+a\ntype 5\nkey shift+tab", &mut f).unwrap();
    assert_eq!(h.ui.subject(), "clip:1.flip");
    h.run("key shift+tab\nwait 0.1", &mut f).unwrap();
    assert_eq!(h.ui.subject(), "clip:1.pos");
    drop(f);
    assert_eq!((p[0], p[1], g), (12.0, 34.0, 5.0));
}
#[test]
fn keys_can_be_held_by_a_script() {
    let mut h = Headless::new(400.0, 200.0, 1.0);
    let mut log = vec![];
    let mut f = |ui: &mut Ui| {
        ui.cmds.register(&[cmd("cut.split", "Split", "分割").key("b").hold(), cmd("play.toggle", "Play", "播放").key("space").eager()]);
        for c in ["cut.split", "play.toggle"] {
            if let Some(p) = ui.command_phase(c) {
                log.push(format!("{c} {p:?}"));
            }
        }
        if Button::new("Go").show(ui).clicked {
            log.push(format!("click {} {}", ui.quasimode("cut.split"), ui.input.mods.shift()));
        }
    };
    step(&mut h, &mut f);
    h.run("keydown b\nwait 0.4\nclick Go\nkeyup b", &mut f).unwrap();
    h.run("keydown b\nkeyup b", &mut f).unwrap();
    h.run("keydown shift\nclick Go\nkeyup shift\nclick Go", &mut f).unwrap();
    h.run("keydown space\nwait 0.5\nkeyup space", &mut f).unwrap();
    assert!(h.run("keydown nothing", &mut f).is_err());
    drop(f);
    assert_eq!(
        log,
        [
            "cut.split Begin",
            "click true false",
            "cut.split End",
            "cut.split Begin",
            "cut.split Tap",
            "click false true",
            "click false false",
            "play.toggle Press",
            "play.toggle Revert"
        ]
    );
}
/// What a button opened is never covered by the button's own tooltip.
#[test]
fn tooltips_wait_until_the_pointer_has_left() {
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut f = |ui: &mut Ui| {
        let o = IconButton::new("more", "More").tip("What it does").show(ui);
        ui.menu_button(&o, || Menu::new().item("a", "First"));
        Button::new("Other").show(ui);
    };
    let tip = |h: &Headless| h.tree().nodes.iter().any(|n| n.role == Role::Tooltip);
    step(&mut h, &mut f);
    h.run("hover More\nwait 0.8", &mut f).unwrap();
    assert!(tip(&h), "shown after the delay");
    h.run("click More\nwait 2", &mut f).unwrap();
    assert!(!tip(&h), "not over the menu");
    h.run("key esc\nwait 2", &mut f).unwrap();
    assert!(!tip(&h), "not while the pointer stays");
    h.run("hover Other\nwait 1\nhover More\nwait 1", &mut f).unwrap();
    assert!(tip(&h), "again after leaving");
}
#[test]
fn escape_closes_the_popover_before_text_editing() {
    let mut h = Headless::new(500.0, 300.0, 1.0);
    let mut s = String::from("text");
    let mut f = |ui: &mut Ui| {
        TextField::new("Field").show(ui, &mut s);
        let o = Button::new("Open").show(ui);
        let id = o.id.child("pop");
        if o.clicked {
            ui.toggle_popup(id, o.id);
        }
        ui.popup(id, &PopupOpts::new(o.rect, 120.0), |ui| {
            ui.label("inside");
        });
    };
    step(&mut h, &mut f);
    h.run("click Open\nwait 0.2\nclick Field", &mut f).unwrap();
    // Pressing the field closed the popover; open it again while the field has focus.
    let id = h.tree().find("Open").unwrap().id.child("pop");
    h.ui.open_popup(id, Id::NONE);
    step(&mut h, &mut f);
    h.run("key esc", &mut f).unwrap();
    assert!(!h.ui.popup_open(id) && !h.focus().is_none(), "first Escape: popover");
    h.run("key esc", &mut f).unwrap();
    assert!(h.focus().is_none(), "second Escape: text");
}
#[test]
fn unavailable_controls_explain_themselves() {
    let mut h = Headless::new(400.0, 100.0, 1.0);
    let mut n = 0;
    let mut f = |ui: &mut Ui| {
        n += Button::new("Export").unavailable(Some("No timeline is open")).show(ui).clicked as i32;
    };
    step(&mut h, &mut f);
    h.run("click Export\nhover Export\nwait 0.6", &mut f).unwrap();
    let tip = h.tree().nodes.iter().find(|n| n.role == Role::Tooltip).map(|n| n.label.clone());
    assert!(h.ui.hint().contains("No timeline is open") || tip.is_some_and(|t| t.contains("No timeline")), "{}", h.ui.hint());
    assert_eq!(h.tree().find("Export").unwrap().reason, "No timeline is open");
    drop(f);
    assert_eq!(n, 0);
}
#[test]
fn eager_and_hold_commands() {
    let mut h = Headless::new(300.0, 200.0, 1.0);
    h.ui.cmds.register(&[cmd("play.toggle", "Play", "播放").key("space").eager(), cmd("cut.split", "Split", "分割").key("b").hold()]);
    let mut log: Vec<(String, CmdPhase)> = vec![];
    let mut v = View::default();
    let mut f = |ui: &mut Ui| {
        ui.canvas("c", rect(0.0, 0.0, 300.0, 200.0), &mut v, &NavOpts::default());
        if let Some(c) = ui.any_command() {
            log.push(c);
        }
    };
    step(&mut h, &mut f);
    let key = |h: &mut Headless, k: Key, down: bool| {
        h.event(if down { Event::Key { key: k, mods: Mods::NONE, repeat: false } } else { Event::KeyUp { key: k, mods: Mods::NONE } });
    };
    // Tap: acts on press.
    key(&mut h, Key::Space, true);
    step(&mut h, &mut f);
    key(&mut h, Key::Space, false);
    step(&mut h, &mut f);
    // Held and dragged: it pans and the action is taken back.
    key(&mut h, Key::Space, true);
    step(&mut h, &mut f);
    h.mouse_move(100.0, 100.0);
    step(&mut h, &mut f);
    h.mouse_down(100.0, 100.0);
    step(&mut h, &mut f);
    h.mouse_move(140.0, 110.0);
    step(&mut h, &mut f);
    h.mouse_up(140.0, 110.0);
    key(&mut h, Key::Space, false);
    step(&mut h, &mut f);
    // Quasimode: tap, then hold.
    key(&mut h, Key::Char('b'), true);
    step(&mut h, &mut f);
    key(&mut h, Key::Char('b'), false);
    step(&mut h, &mut f);
    key(&mut h, Key::Char('b'), true);
    step(&mut h, &mut f);
    h.step(0.4, &mut f);
    key(&mut h, Key::Char('b'), false);
    step(&mut h, &mut f);
    step(&mut h, &mut f);
    drop(f);
    let got: Vec<(&str, CmdPhase)> = log.iter().map(|l| (l.0.as_str(), l.1)).collect();
    use CmdPhase::*;
    assert_eq!(
        got,
        [
            ("play.toggle", Press),
            ("play.toggle", Press),
            ("play.toggle", Revert),
            ("cut.split", Begin),
            ("cut.split", Tap),
            ("cut.split", Begin),
            ("cut.split", End)
        ]
    );
    assert_eq!((v.x, v.y), (-40.0, -10.0));
}
#[test]
fn scroll_never_changes_values_and_goes_to_the_area() {
    const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
    let mut h = Headless::new(300.0, 120.0, 1.0);
    let mut v = [0.5f32; 20];
    let mut f = |ui: &mut Ui| {
        let a = ui.avail();
        ScrollArea::vertical("list").show(ui, a, |ui| {
            for (i, x) in v.iter_mut().enumerate() {
                ui.scope(i, |ui| ui.param(&D, x));
            }
        });
    };
    h.settle(0.3, &mut f);
    let y0 = h.tree().find("0/gain").unwrap().rect.y;
    h.run("scroll 0/gain/value 0 -60", &mut f).unwrap();
    let y1 = h.tree().find("0/gain").unwrap().rect.y;
    drop(f);
    assert!(v.iter().all(|x| *x == 0.5));
    assert!((y0 - y1 - 60.0).abs() < 0.6, "{y0} {y1}");
}
#[test]
fn context_menu_of_a_parameter_has_every_verb() {
    const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
    let mut h = Headless::new(500.0, 600.0, 1.0);
    let mut v = 0.2;
    let mut f = |ui: &mut Ui| {
        ui.param(&D, &mut v);
    };
    step(&mut h, &mut f);
    h.run("rclick gain/slider\nwait 0.3", &mut f).unwrap();
    let verbs: Vec<String> =
        h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem && n.command.starts_with("object.")).map(|n| n.command.clone()).collect();
    // in their order, without the two that no parameter has
    let want: Vec<&str> = pn_ui::core::grammar::VERBS.iter().copied().filter(|v| !matches!(*v, "object.removeClose" | "object.pasteOnto")).collect();
    let have: Vec<&str> = verbs.iter().map(String::as_str).filter(|v| pn_ui::core::grammar::VERBS.contains(v)).collect();
    assert_eq!(have, want);
    let before = h.consistency_audit(&mut f);
    assert!(!before.iter().any(|v| v.rule == "G-24" || v.rule == "G-73"), "{before:?}");
}
#[test]
fn captured_scrub_hides_the_cursor() {
    const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
    let mut h = Headless::new(500.0, 120.0, 1.0);
    let mut v = 0.5f32;
    let mut f = |ui: &mut Ui| {
        ui.param(&D, &mut v);
    };
    step(&mut h, &mut f);
    let n = h.tree().find("gain/value").unwrap().rect;
    h.mouse_move(n.cx(), n.cy());
    step(&mut h, &mut f);
    h.mouse_down(n.cx(), n.cy());
    step(&mut h, &mut f);
    for i in 1..6 {
        h.event(Event::MouseMove { pos: n.center(), delta: vec2(4.0 * i as f32, 0.0) });
        step(&mut h, &mut f);
    }
    assert!(h.ui.out.capture);
    h.event(Event::MouseUp { pos: n.center(), button: MouseButton::Left });
    step(&mut h, &mut f);
    assert!(!h.ui.out.capture);
    drop(f);
    assert!(v > 0.5);
}
#[test]
fn parts_of_a_parameter_act_as_one() {
    let d = ParamDesc::float("volume", "Volume").range(-60.0, 12.0).def(0.0).unit("dB");
    let mut h = Headless::new(400.0, 300.0, 1.0);
    let mut v = 0.0f32;
    let mut f = |ui: &mut Ui| {
        let val = ParamVal { v: [v, 0.0, 0.0, 0.0], addr: "track:1.volume", ..Default::default() };
        let acts = ui.param_frame(rect(10.0, 10.0, 80.0, 220.0), &d, &val, |ui, c| {
            ui.param_fader(rect(20.0, 10.0, 24.0, 180.0), &d, &val, c);
            ui.param_number(rect(10.0, 200.0, 60.0, 22.0), &d, &val, c, N11, Align::Left);
        });
        for a in acts {
            if let ParamAct::Set { v: n, .. } = a {
                v = n[0];
                ui.relayout();
            }
        }
    };
    h.settle(0.1, &mut f);
    h.run("set volume/value -6", &mut f).unwrap();
    h.run("wait 0.2", &mut f).unwrap();
    assert!(h.dump().contains("−6.0 dB"), "{}", h.dump());
    h.run("drag volume/slider 0 -20", &mut f).unwrap();
    drop(f);
    assert!(v > -6.0 && v < 12.0, "{v}");
}

#[test]
fn proportions_survive_the_keyboard_and_mixed_values_have_room() {
    const Z: ParamDesc = ParamDesc::vec2("scale", "Scale").unit("%").range(0.0, 400.0).def4([100.0, 100.0, 0.0, 0.0]).ratio();
    const O: ParamDesc = ParamDesc::float("opacity", "Opacity").range(0.0, 100.0).def(100.0).unit("%");
    let mut h = Headless::new(400.0, 200.0, 1.0);
    let (mut z, mut deltas) = ([100.0f32, 50.0, 0.0, 0.0], vec![]);
    let mut f = |ui: &mut Ui| {
        for a in ui.param_row(&Z, &ParamVal { v: z, addr: "clip:1.scale", ratio: true, ..Default::default() }) {
            if let ParamAct::Set { v, .. } = a {
                z = v;
                ui.relayout();
            }
        }
        let v = ParamVal { v: [100.0, 0.0, 0.0, 0.0], lo: 20.0, hi: 100.0, mixed: true, addr: "clip:1.opacity", ..Default::default() };
        for a in ui.param_row(&O, &v) {
            if let ParamAct::Set { delta: Some(d), .. } = a {
                deltas.push(d[0]);
            }
        }
    };
    step(&mut h, &mut f);
    h.ui.set_subject("clip:1.scale");
    h.run("key ]\nkey ]", &mut f).unwrap();
    h.run("drag opacity/value 40 0", &mut f).unwrap();
    drop(f);
    assert!(z[0] > 100.0 && (z[1] / z[0] - 0.5).abs() < 1e-3, "{z:?}");
    assert!(deltas.iter().any(|d| *d > 1.0), "one at its limit does not hold the others: {deltas:?}");
}
/// What has the keyboard goes away: Tab goes on from where it was, forwards and backwards, past others that went with it, round from the last one; out of a group to
/// the next stop, as Tab leaves it. A press somewhere else, or the keyboard taken away or given, begins anew.
#[test]
fn tab_goes_on_from_what_went_away() {
    let mut h = Headless::new(500.0, 400.0, 1.0);
    h.platform().full_keyboard = true;
    let all = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"];
    let gone = std::cell::RefCell::new(Vec::<&str>::new());
    let mut f = |ui: &mut Ui| {
        for n in all {
            if !gone.borrow().contains(&n) {
                Button::new(n).show(ui);
            }
        }
        for (i, n) in ["Row 1", "Row 2", "Row 3"].into_iter().enumerate() {
            if !gone.borrow().contains(&n) {
                let r = rect(20.0, 260.0 + 24.0 * i as f32, 200.0, 24.0);
                let id = ui.make_id(("row", i));
                ui.press_row("rows", r, id);
                ui.node(id, "row", r, Role::Row, n, |_| {});
            }
        }
    };
    let mut step = |h: &mut Headless, what: &str| h.run(what, &mut f).unwrap();
    step(&mut h, "wait 0.1");
    let at = |h: &Headless| h.tree().by_id(h.focus()).map(|n| n.label.clone()).unwrap_or_default();
    // the keyboard on one, then these go: what a key comes to
    for (on, go, key, want) in [
        ("Beta", &["Beta"][..], "tab", "Gamma"),
        ("Beta", &["Beta"], "shift+tab", "Alpha"),
        ("Beta", &["Beta", "Gamma", "Delta"], "tab", "Epsilon"),
        ("Delta", &["Gamma", "Delta"], "shift+tab", "Beta"),
        ("Alpha", &["Alpha"], "tab", "Beta"),
        ("Alpha", &["Alpha"], "shift+tab", "Row 1"),
        ("Row 2", &["Row 2"], "tab", "Alpha"),
        ("Row 2", &["Row 2"], "shift+tab", "Epsilon"),
        ("Row 2", &["Row 2", "Alpha", "Beta", "Gamma", "Delta", "Epsilon"], "tab", "Row 1"),
        ("Epsilon", &["Epsilon"], "tab", "Row 1"),
        ("Row 2", &["Row 1", "Row 2", "Row 3"], "tab", "Alpha"),
        ("Row 2", &["Row 1", "Row 2", "Row 3"], "shift+tab", "Epsilon"),
    ] {
        gone.borrow_mut().clear();
        step(&mut h, "wait 0.1");
        let id = h.tree().nodes.iter().find(|n| n.label == on).unwrap().id;
        h.ui.set_focus(id, true);
        step(&mut h, "wait 0.1");
        assert_eq!(at(&h), on);
        gone.borrow_mut().extend(go);
        step(&mut h, "wait 0.2");
        assert!(h.focus().is_none(), "it went away");
        step(&mut h, &format!("key {key}"));
        assert_eq!(at(&h), want, "{on} and {go:?} went, {key}");
    }
    for pressed in [true, false] {
        gone.borrow_mut().clear();
        step(&mut h, "wait 0.1");
        let id = h.tree().nodes.iter().find(|n| n.label == "Delta").unwrap().id;
        h.ui.set_focus(id, true);
        step(&mut h, "wait 0.1");
        gone.borrow_mut().push("Delta");
        step(&mut h, "wait 0.2");
        if pressed {
            step(&mut h, "down 480 390\nup 480 390");
        } else {
            h.ui.set_focus(pn_ui::core::Id::NONE, false);
        }
        step(&mut h, "key tab");
        assert_eq!(at(&h), "Alpha", "pressed {pressed}");
    }
}
