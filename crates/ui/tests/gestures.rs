//! ui-gestures in the toolkit, from synthetic events: pinch, scroll with its momentum, swipe, force click, double tap.
use pn_ui::core::{Event, Headless, MouseButton, Phase};
use pn_ui::prelude::*;

/// Two canvases beside each other, and a list that scrolls below them.
struct Two {
    v: [View; 2],
    o: NavOpts,
    scrolled: f32,
    pressed: [u32; 3],
    swipes: Vec<f32>,
}
impl Two {
    fn new(o: NavOpts) -> Two {
        Two { v: [View::default(); 2], o, scrolled: 0.0, pressed: [0; 3], swipes: vec![] }
    }
    fn ui(&mut self, ui: &mut Ui) {
        let full = ui.screen();
        for i in 0..2 {
            let r = rect(i as f32 * 200.0, 0.0, 200.0, 200.0);
            let o = self.o;
            ui.push_scope_id(Id::new(("canvas", i)), ["left", "right"][i]);
            ui.canvas("view", r, &mut self.v[i], &o);
            ui.node(Id::new(("node", i)), "area", r, Role::Custom, ["left", "right"][i], |_| {});
            ui.pop_scope();
        }
        let r = rect(0.0, 200.0, full.w, 60.0);
        let id = ui.make_id("button");
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        ui.node(id, "button", r, Role::Button, "button", |_| {});
        self.pressed[0] += o.clicked as u32;
        self.pressed[1] += o.drag_started as u32;
        if ui.force_press() {
            self.pressed[2] += 1;
            ui.end_press();
        }
        if let Some(d) = ui.take_swipe() {
            self.swipes.push(d.x);
        }
        let list = rect(0.0, 260.0, full.w, full.h - 260.0);
        let mut at = 0.0;
        ScrollArea::vertical("list").show(ui, list, |ui| {
            at = ui.alloc_fill(2000.0).y;
        });
        self.scrolled = list.y - at;
    }
}
fn rig(o: NavOpts) -> (Headless, Two) {
    let (mut h, mut t) = (Headless::new(400.0, 400.0, 1.0), Two::new(o));
    h.settle(0.1, &mut |ui: &mut Ui| t.ui(ui));
    (h, t)
}
fn run(h: &mut Headless, t: &mut Two, script: &str) {
    h.run(script, &mut |ui: &mut Ui| t.ui(ui)).unwrap();
    // without animation
    h.step(0.0, &mut |ui: &mut Ui| t.ui(ui));
}
fn send(h: &mut Headless, t: &mut Two, events: Vec<Event>) {
    events.into_iter().for_each(|e| _ = h.event(e));
    h.step(1.0 / 120.0, &mut |ui: &mut Ui| t.ui(ui));
}
fn scroll(p: Vec2, d: (f32, f32), phase: Phase) -> Event {
    Event::Scroll { pos: p, delta: vec2(d.0, d.1), precise: true, phase }
}
const L: Vec2 = Vec2 { x: 100.0, y: 100.0 };
const R: Vec2 = Vec2 { x: 300.0, y: 100.0 };

#[test]
fn a_pinch_zooms_what_is_under_the_pointer_and_keeps_its_point() {
    let (mut h, mut t) = rig(NavOpts::default());
    let area = rect(0.0, 0.0, 200.0, 200.0);
    for k in [0.25, -0.2, 0.05] {
        let before = (t.v[0].zx, t.v[0].to_world(area, L));
        run(&mut h, &mut t, &format!("pinch left/area {k}"));
        let after = t.v[0].to_world(area, L);
        assert!((t.v[0].zx / before.0 - (1.0 + k)).abs() < 1e-6, "{k}: {}", t.v[0].zx);
        assert!((after.0 - before.1.0).abs() < 1e-6 && (after.1 - before.1.1).abs() < 1e-6);
    }
    assert_eq!(t.v[1], View::default(), "the other one stays");
    // the steps of one pinch add up, and it ends at the limits
    run(&mut h, &mut t, &"pinch right/area 0.5\n".repeat(30));
    assert_eq!(t.v[1].zx, NavOpts::default().max.0);
    run(&mut h, &mut t, &"pinch right/area -0.5\n".repeat(60));
    assert_eq!(t.v[1].zx, NavOpts::default().min.0);
}
#[test]
fn a_fling_rolls_out_and_stays_where_it_began() {
    let (mut h, mut t) = rig(NavOpts::default());
    run(&mut h, &mut t, "fling left/area -40 0");
    assert!((t.v[0].x - 80.0).abs() < 0.01, "as far again: {}", t.v[0].x);
    // the fingers are off and the pointer is somewhere else: the rest belongs to the left one
    send(&mut h, &mut t, vec![scroll(L, (0.0, 0.0), Phase::Began)]);
    send(&mut h, &mut t, vec![scroll(L, (-10.0, 0.0), Phase::Changed)]);
    send(&mut h, &mut t, vec![scroll(L, (0.0, 0.0), Phase::Ended)]);
    for _ in 0..5 {
        send(&mut h, &mut t, vec![scroll(R, (-10.0, 0.0), Phase::Momentum)]);
    }
    send(&mut h, &mut t, vec![scroll(R, (0.0, 0.0), Phase::MomentumEnded)]);
    assert!((t.v[0].x - 140.0).abs() < 0.01 && t.v[1].x == 0.0, "{} {}", t.v[0].x, t.v[1].x);
    // what comes next belongs to what is under the pointer
    send(&mut h, &mut t, vec![scroll(R, (0.0, 0.0), Phase::Began)]);
    send(&mut h, &mut t, vec![scroll(R, (-7.0, 0.0), Phase::Changed)]);
    assert!((t.v[1].x - 7.0).abs() < 0.01 && (t.v[0].x - 140.0).abs() < 0.01);
}
#[test]
fn a_gesture_that_begins_while_another_never_ended_is_a_new_one() {
    let (mut h, mut t) = rig(NavOpts::default());
    // fingers off without momentum: no end is told
    for p in [Phase::Began, Phase::Changed, Phase::Ended] {
        send(&mut h, &mut t, vec![scroll(L, if p == Phase::Changed { (-10.0, 0.0) } else { (0.0, 0.0) }, p)]);
    }
    // its beginning and its first motion arrive together
    send(&mut h, &mut t, vec![scroll(R, (0.0, 0.0), Phase::Began), scroll(R, (-10.0, 0.0), Phase::Changed)]);
    assert!((t.v[0].x - 10.0).abs() < 0.01 && (t.v[1].x - 10.0).abs() < 0.01, "{} {}", t.v[0].x, t.v[1].x);
    // and the axis is decided again
    send(&mut h, &mut t, vec![scroll(R, (0.0, 0.0), Phase::Began), scroll(R, (0.0, -30.0), Phase::Changed)]);
    send(&mut h, &mut t, vec![scroll(R, (-8.0, -10.0), Phase::Changed)]);
    assert!((t.v[1].x - 10.0).abs() < 0.01 && (t.v[1].y - 40.0).abs() < 0.01, "{:?}", t.v[1]);
    // rolling out it keeps its axis
    send(&mut h, &mut t, vec![scroll(R, (0.0, 0.0), Phase::Ended)]);
    send(&mut h, &mut t, vec![scroll(R, (-30.0, -10.0), Phase::Momentum)]);
    assert!((t.v[1].x - 10.0).abs() < 0.01 && (t.v[1].y - 50.0).abs() < 0.01, "{:?}", t.v[1]);
}
#[test]
fn a_key_while_it_rolls_out_does_not_turn_it_into_a_zoom() {
    let (mut h, mut t) = rig(NavOpts::default());
    for (p, d) in [(Phase::Began, 0.0), (Phase::Changed, -10.0), (Phase::Ended, 0.0), (Phase::Momentum, -5.0)] {
        send(&mut h, &mut t, vec![scroll(L, (0.0, d), p)]);
    }
    let zoom = t.v[0].zx;
    // ⌘ for a shortcut
    send(&mut h, &mut t, vec![Event::Mods(Mods::CMD)]);
    for _ in 0..4 {
        send(&mut h, &mut t, vec![scroll(L, (0.0, -5.0), Phase::Momentum)]);
    }
    assert_eq!(t.v[0].zx, zoom);
    assert!((t.v[0].y - 35.0).abs() < 0.01, "it goes on as it began: {}", t.v[0].y);
    send(&mut h, &mut t, vec![scroll(L, (0.0, 0.0), Phase::MomentumEnded)]);
    // with ⌘ from the start it zooms, also after ⌘ is let go of
    send(&mut h, &mut t, vec![scroll(L, (0.0, 0.0), Phase::Began)]);
    send(&mut h, &mut t, vec![scroll(L, (0.0, 20.0), Phase::Changed)]);
    let (z, y) = (t.v[0].zx, t.v[0].y);
    assert!(z > zoom);
    send(&mut h, &mut t, vec![scroll(L, (0.0, 0.0), Phase::Ended), Event::Mods(Mods::NONE)]);
    send(&mut h, &mut t, vec![scroll(L, (0.0, 20.0), Phase::Momentum)]);
    assert!(t.v[0].zx > z, "{} {y}", t.v[0].zx);
}
#[test]
fn edges_stop_without_a_bounce() {
    let content = Some(rect(0.0, 0.0, 1000.0, 1000.0));
    let (mut h, mut t) = rig(NavOpts { content, pad: 0.0, ..Default::default() });
    run(&mut h, &mut t, "fling left/area -5000 0");
    assert!((t.v[0].x - 800.0).abs() < 0.01, "{}", t.v[0].x);
    run(&mut h, &mut t, "fling left/area 9000 0");
    assert!(t.v[0].x.abs() < 0.01, "{}", t.v[0].x);
    // nothing moves after it
    let x = t.v[0];
    for _ in 0..30 {
        send(&mut h, &mut t, vec![]);
    }
    assert_eq!(t.v[0], x);
    run(&mut h, &mut t, "down 5 390\nup 5 390");
    let before = t.scrolled;
    send(&mut h, &mut t, vec![scroll(vec2(200.0, 330.0), (0.0, 0.0), Phase::Began)]);
    send(&mut h, &mut t, vec![scroll(vec2(200.0, 330.0), (0.0, -60.0), Phase::Changed)]);
    send(&mut h, &mut t, vec![scroll(vec2(200.0, 330.0), (0.0, -40.0), Phase::Momentum)]);
    for _ in 0..60 {
        send(&mut h, &mut t, vec![]);
    }
    assert!((t.scrolled - before - 100.0).abs() < 1.0, "lists roll out, too: {} {before}", t.scrolled);
}
#[test]
fn a_double_tap_fits_and_goes_back() {
    let (mut h, mut t) = rig(NavOpts { fit: Some(rect(0.0, 0.0, 400.0, 400.0)), pad: 0.0, ..Default::default() });
    run(&mut h, &mut t, "pinch left/area 1\nscroll left/area -13 0");
    let before = t.v[0];
    run(&mut h, &mut t, "smartzoom left/area");
    assert!((t.v[0].zx - 0.5).abs() < 1e-6);
    run(&mut h, &mut t, "smartzoom left/area");
    assert_eq!(t.v[0], before);
    assert_eq!(t.v[1], View::default());
}
#[test]
fn a_swipe_is_told_once() {
    let (mut h, mut t) = rig(NavOpts::default());
    run(&mut h, &mut t, "swipe left/area left\nswipe right/area right\nswipe left/area up");
    assert_eq!(t.swipes, [1.0, -1.0, 0.0]);
    assert!(t.v == [View::default(); 2], "nothing scrolls");
}
#[test]
fn a_force_press_is_one_and_no_click() {
    let (mut h, mut t) = rig(NavOpts::default());
    run(&mut h, &mut t, "force button");
    assert_eq!(t.pressed, [0, 0, 1], "clicks, drags, force");
    run(&mut h, &mut t, "click button");
    assert_eq!(t.pressed, [1, 0, 1], "the next click is one");
    let p = vec2(200.0, 230.0);
    // nothing is pressed
    send(&mut h, &mut t, vec![Event::Pressure { stage: 2, pressure: 1.0 }, Event::Pressure { stage: 0, pressure: 0.0 }]);
    assert_eq!(t.pressed[2], 1);
    // while something is dragged a harder press means nothing
    run(&mut h, &mut t, "down 200 230\nmouse 220 230\nmouse 240 230");
    send(&mut h, &mut t, vec![Event::Pressure { stage: 2, pressure: 1.0 }]);
    run(&mut h, &mut t, "up 240 230");
    assert_eq!((t.pressed[1], t.pressed[2]), (1, 1));
    send(&mut h, &mut t, vec![Event::Pressure { stage: 0, pressure: 0.0 }]);
    // it stays hard: once
    send(&mut h, &mut t, vec![Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 }]);
    for k in [0.8, 0.9, 1.0] {
        send(&mut h, &mut t, vec![Event::Pressure { stage: 2, pressure: k }]);
    }
    send(&mut h, &mut t, vec![Event::MouseUp { pos: p, button: MouseButton::Left }]);
    assert_eq!(t.pressed, [1, 1, 2]);
}
