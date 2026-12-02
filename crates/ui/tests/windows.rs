//! Further windows: one interface, several places.
use pn_ui::core::{Event, Headless, MouseButton};
use pn_ui::prelude::*;

fn display(id: u32, main: bool, w: f32, h: f32, scale: f32, headroom: f32) -> Display {
    Display { id, name: format!("Display {id}"), size: vec2(w, h), scale, main, hz: 60.0, headroom, now: headroom, reference: 0.0 }
}
fn two_displays() -> Headless {
    let mut h = Headless::new(400.0, 300.0, 2.0);
    h.platform().displays = vec![display(1, true, 1728.0, 1117.0, 2.0, 1.0), display(2, false, 640.0, 360.0, 1.0, 4.0)];
    h
}
#[test]
fn a_window_is_part_of_the_same_tree() {
    let mut h = two_displays();
    let (mut here, mut there, mut open) = (0, 0, true);
    let o = WindowOpts { title: "Second".into(), size: vec2(500.0, 320.0), ..Default::default() };
    let mut f = |ui: &mut Ui| {
        // the same place in both windows
        here += Button::new("Go").at(rect(20.0, 20.0, 80.0, 22.0)).show(ui).clicked as i32;
        if open {
            let w = ui.window("second", &o, |ui| {
                assert_eq!(ui.screen(), rect(0.0, 0.0, 500.0, 320.0));
                there += Button::new("Go").at(rect(20.0, 20.0, 80.0, 22.0)).show(ui).clicked as i32;
            });
            open = !w.closed;
        }
    };
    h.settle(0.2, &mut f);
    let id = h.ui.window_named("second").unwrap();
    assert_eq!(h.ui.windows(), [id]);
    assert_eq!(h.tree().find("second/Go").unwrap().win, id);
    h.run("click second/Go\nclick second/Go\nclick #0\n", &mut f).unwrap_err();
    // a raw press goes where the pointer is
    h.run("down 60 30\nup 60 30\nwindow main\nmouse 60 30\ndown 60 30\nup 60 30", &mut f).unwrap();
    // the pointer in the main window is not over anything of the other one
    h.platform().windows[0].close = true;
    h.run("wait 0.1", &mut f).unwrap();
    drop(f);
    assert_eq!((here, there, open), (1, 3, false));
    let log = h.platform().log.clone();
    assert!(log.contains(&"open second".to_string()) && log.contains(&"close second".to_string()), "{log:?}");
    assert!(h.ui.windows().is_empty() && h.platform().windows.is_empty());
}
#[test]
fn hover_tooltips_and_popovers_stay_in_their_window() {
    let mut h = two_displays();
    let o = WindowOpts { size: vec2(300.0, 200.0), ..Default::default() };
    let mut f = |ui: &mut Ui| {
        IconButton::new("play", "Main").at(rect(260.0, 170.0, 22.0, 22.0)).show(ui);
        ui.window("w", &o, |ui| {
            let b = IconButton::new("stop", "Other").at(rect(260.0, 170.0, 22.0, 22.0)).show(ui);
            ui.menu_button(&b, || Menu::new().item("a", "First").item("b", "Second"));
        });
    };
    h.settle(0.2, &mut f);
    let id = h.ui.window_named("w").unwrap();
    h.run("hover w/Other\nwait 0.8", &mut f).unwrap();
    let tips: Vec<(WindowId, String)> =
        h.tree().nodes.iter().filter(|n| n.role == Role::Tooltip).map(|n| (n.win, n.label.clone())).collect();
    assert_eq!(tips, [(id, "Other".to_string())]);
    assert!(h.tree().find("Other").unwrap().flags.has(Flags::HOVERED) && !h.tree().find("Main").unwrap().flags.has(Flags::HOVERED));
    h.run("click w/Other\nwait 0.3", &mut f).unwrap();
    let item = h.tree().find("First").unwrap();
    assert_eq!(item.win, id);
    assert!(item.rect.r() <= 300.0 && item.rect.b() <= 200.0, "inside its window: {:?}", item.rect);
    // a press in the main window closes it
    h.run("window main\nmouse 20 20\ndown 20 20\nup 20 20\nwait 0.2", &mut f).unwrap();
    assert!(h.tree().find("First").is_none());
}
#[test]
fn drags_text_and_questions_cross_windows() {
    let mut h = two_displays();
    let o = WindowOpts { size: vec2(300.0, 200.0), ..Default::default() };
    let (mut got, mut name, mut asked, mut pressed) = (None, String::from("A"), false, 0);
    let mut f = |ui: &mut Ui| {
        let r = rect(20.0, 20.0, 80.0, 30.0);
        let id = ui.make_id("source");
        let s = ui.interact(r, id, Sense::DRAG);
        ui.drag_source(&s, || 7i32, |ui, p| ui.drag_ghost(p, "film", "Clip", 1));
        if asked {
            Question::new("q", "Replace?", "It is lost.", "Cancel", "Replace").show(ui);
        }
        ui.window("w", &o, |ui| {
            let t = rect(100.0, 100.0, 100.0, 60.0);
            ui.draw.rect(t, ui.theme.bg_well);
            if let Some(d) = ui.drop_target::<i32>(t, |_| true) {
                if d.dropped {
                    got = Some((*d.payload, d.pos));
                }
            }
            TextField::new("Name").at(rect(10.0, 10.0, 120.0, 22.0)).show(ui, &mut name);
            pressed += Button::new("Press").at(rect(10.0, 40.0, 60.0, 22.0)).show(ui).clicked as i32;
        });
        asked = pressed > 0;
    };
    h.settle(0.2, &mut f);
    let w = h.ui.window_named("w").unwrap();
    // the host follows the pointer into the other window while something is dragged
    h.run("down 60 35\nmouse 70 45\nmouse 90 60", &mut f).unwrap();
    assert!(h.ui.out.dragging);
    h.event(Event::Window(w));
    h.event(Event::MouseMove { pos: vec2(150.0, 130.0), delta: vec2(0.0, 0.0) });
    h.step(0.02, &mut f);
    h.event(Event::MouseUp { pos: vec2(150.0, 130.0), button: MouseButton::Left });
    h.step(0.02, &mut f);
    h.run("click w/Name\nkey cmd+a\ntype B", &mut f).unwrap();
    assert_eq!(h.ui.out.ime_window, w);
    h.run("key enter\nclick w/Press\nwait 0.3", &mut f).unwrap();
    // a question of the main window blocks the other one too
    h.run("click w/Press\nwait 0.1", &mut f).unwrap();
    drop(f);
    assert_eq!(got.map(|g| (g.0, g.1.x)), Some((7, 150.0)));
    assert_eq!((name.as_str(), pressed), ("B", 1));
}
#[test]
fn every_window_has_the_scale_and_range_of_its_display() {
    let mut h = two_displays();
    let o = WindowOpts { kind: WindowKind::Display(2), ..Default::default() };
    let mut seen = (0.0, 0.0);
    let mut f = |ui: &mut Ui| {
        let s = ui.screen();
        ui.draw.rect(s, Color::hex(0x202020));
        seen.0 = ui.plat.headroom();
        ui.window("clean", &o, |ui| {
            let s = ui.screen();
            ui.draw.rect(s, Color::hex(0x804020));
            ui.draw.hline(0.0, 10.3, 640.0, Color::WHITE);
            ui.plat.set_edr(true);
            seen.1 = ui.plat.headroom();
        });
    };
    h.settle(0.2, &mut f);
    drop(f);
    assert_eq!(seen, (1.0, 4.0), "only the window that shows HDR pictures leaves SDR");
    let (w, hh, px) = h.window_pixels("clean").unwrap();
    assert_eq!((w, hh), (640, 360));
    let at = |x: usize, y: usize| [px[(y * 640 + x) * 4], px[(y * 640 + x) * 4 + 1], px[(y * 640 + x) * 4 + 2]];
    assert_eq!(at(5, 5), [0x80, 0x40, 0x20]);
    assert_eq!((at(5, 9), at(5, 10), at(5, 11)), ([0x80, 0x40, 0x20], [255, 255, 255], [0x80, 0x40, 0x20]), "one device pixel");
    assert_eq!(h.pixel_size(), (800, 600));
    assert_eq!(h.pixels().unwrap()[0], 0x20, "the main window keeps its own picture");
}
