//! ui-touch, from synthetic touches: what fingers and pens do on a display that feels them, and that nothing is another without them.
use pn_ui::core::touch::{FINGER, HOLD};
use pn_ui::core::{Event, Headless, TouchPhase};
use pn_ui::prelude::*;

/// A canvas, a small button alone and two beside each other, a slider, and a list of rows that can be dragged.
#[derive(Default)]
struct Page {
    v: View,
    pressed: [u32; 3],
    doubles: u32,
    menus: u32,
    gain: f32,
    scrolled: f32,
    dragged: f32,
    canvas: Vec2,
    swipes: Vec<f32>,
    pen: Vec<f32>,
}
const SMALL: [Rect; 3] = [rect(60.0, 220.0, 16.0, 16.0), rect(200.0, 220.0, 16.0, 16.0), rect(222.0, 220.0, 16.0, 16.0)];
impl Page {
    fn ui(&mut self, ui: &mut Ui) {
        const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
        let area = rect(0.0, 0.0, 400.0, 200.0);
        ui.canvas("view", area, &mut self.v, &NavOpts { min: (0.1, 0.1), max: (50.0, 50.0), fit: Some(rect(0.0, 0.0, 900.0, 300.0)), ..Default::default() });
        let id = ui.make_id("stroke");
        let o = ui.interact(area, id, Sense::CLICK | Sense::DRAG);
        ui.node(id, "area", area, Role::Custom, "area", |_| {});
        if o.dragging {
            self.canvas = self.canvas + o.delta;
            self.pen.extend(ui.input.pen());
        }
        for (i, r) in SMALL.into_iter().enumerate() {
            let id = ui.make_id(("small", i));
            let o = ui.interact(r, id, Sense::CLICK);
            ui.node(id, ("small", i), r, Role::Button, "small", |_| {});
            self.pressed[i] += o.clicked as u32;
            self.doubles += o.double_clicked as u32;
            self.menus += o.right_clicked as u32;
        }
        ui.column(rect(0.0, 260.0, 400.0, 40.0), |ui| _ = ui.param(&D, &mut self.gain));
        let list = rect(0.0, 320.0, 400.0, 180.0);
        let mut at = 0.0;
        ScrollArea::vertical("list").show(ui, list, |ui| {
            for i in 0..80 {
                let r = ui.alloc_fill(24.0);
                if i == 0 {
                    at = r.y
                }
                let id = ui.make_id(("row", i));
                let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
                if o.dragging {
                    self.dragged += o.delta.y
                }
            }
        });
        ui.node(Id::new("list"), "list", list, Role::List, "list", |_| {});
        self.scrolled = list.y - at;
        if let Some(d) = ui.take_swipe() {
            self.swipes.push(d.x)
        }
    }
}
struct Rig(Headless, Page);
impl Rig {
    fn new() -> Rig {
        let mut r = Rig(Headless::new(400.0, 500.0, 1.0), Page { gain: 0.5, ..Default::default() });
        r.wait(0.1);
        r
    }
    fn wait(&mut self, s: f32) {
        let Rig(h, p) = self;
        for _ in 0..(s * 60.0).ceil() as usize {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| p.ui(ui))
        }
    }
    fn touch(&mut self, id: u64, x: f32, y: f32, phase: TouchPhase) {
        self.pen(id, x, y, phase, None)
    }
    fn pen(&mut self, id: u64, x: f32, y: f32, phase: TouchPhase, pressure: Option<f32>) {
        self.0.event(Event::Touch { id, pos: vec2(x, y), phase, pressure });
        let Rig(h, p) = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| p.ui(ui))
    }
    fn tap(&mut self, x: f32, y: f32) {
        self.touch(1, x, y, TouchPhase::Began);
        self.touch(1, x, y, TouchPhase::Ended);
        self.wait(0.05)
    }
    fn drag(&mut self, from: (f32, f32), by: (f32, f32), hold: f32) {
        self.touch(1, from.0, from.1, TouchPhase::Began);
        self.wait(hold);
        for i in 1..=10 {
            let k = i as f32 / 10.0;
            self.touch(1, from.0 + by.0 * k, from.1 + by.1 * k, TouchPhase::Moved)
        }
        // it stands before it goes up
        self.wait(0.1);
        for _ in 0..6 {
            self.touch(1, from.0 + by.0, from.1 + by.1, TouchPhase::Moved)
        }
        self.touch(1, from.0 + by.0, from.1 + by.1, TouchPhase::Ended);
        self.wait(0.05)
    }
    fn script(&mut self, s: &str) {
        let Rig(h, p) = self;
        h.run(s, &mut |ui: &mut Ui| p.ui(ui)).unwrap();
        self.wait(0.05)
    }
}
/// A finger has 44 points: a control of 16 is pressed from anywhere in them where no other is nearer; between two the nearer one is it. Farther away nothing is.
#[test]
fn a_finger_finds_what_is_small() {
    let mut r = Rig::new();
    let c = SMALL[0].center();
    let reach = FINGER * 0.5 - 1.0;
    for (i, (dx, dy)) in [(0.0, 0.0), (reach, 0.0), (-reach, 0.0), (0.0, reach), (reach, reach)].into_iter().enumerate() {
        r.wait(0.5);
        r.tap(c.x + dx, c.y + dy);
        assert_eq!(r.1.pressed[0], i as u32 + 1, "{dx} {dy} beside its middle");
    }
    r.wait(0.5);
    r.tap(c.x + FINGER, c.y);
    assert_eq!(r.1.pressed, [5, 0, 0]);
    // 22 points from each other: each has its half of what is between
    for (i, x) in [(1, 218.0), (2, 220.5), (1, 190.0), (2, 250.0)] {
        r.wait(0.5);
        let was = r.1.pressed;
        r.tap(x, 240.0);
        assert_eq!(r.1.pressed[i], was[i] + 1, "at {x}: {:?}", r.1.pressed);
    }
    // a pointer has to be on it, as ever
    r.0.run("down 90 228\nup 90 228", &mut |_: &mut Ui| {}).unwrap();
    let mut r = Rig::new();
    r.script("down 80 228\nup 80 228");
    assert_eq!(r.1.pressed, [0; 3]);
}
/// Tap, tap twice, hold.
#[test]
fn one_finger_clicks_twice_and_asks_for_the_menu() {
    let mut r = Rig::new();
    let c = SMALL[0].center();
    r.tap(c.x, c.y);
    r.tap(c.x, c.y);
    assert_eq!((r.1.pressed[0], r.1.doubles, r.1.menus), (2, 1, 0));
    r.wait(0.5);
    r.touch(1, c.x, c.y, TouchPhase::Began);
    r.wait(HOLD as f32 + 0.1);
    r.touch(1, c.x, c.y, TouchPhase::Ended);
    r.wait(0.05);
    assert_eq!((r.1.pressed[0], r.1.menus), (2, 1));
}
/// One finger drags what is there: on a canvas, on the value of a slider. In a list it scrolls, rolls on when it is let go in motion, and drags a row after it has held.
#[test]
fn one_finger_drags_or_scrolls() {
    let mut r = Rig::new();
    r.drag((200.0, 100.0), (60.0, 0.0), 0.0);
    assert!((r.1.canvas.x - 60.0).abs() < 1.0 && r.1.v == View::default(), "{:?} {:?}", r.1.canvas, r.1.v);
    let s = r.0.tree().find("gain/slider").unwrap().rect;
    r.drag((s.cx(), s.cy()), (s.w * 0.3, 0.0), 0.0);
    assert!(r.1.gain > 0.6, "{}", r.1.gain);
    r.drag((100.0, 450.0), (0.0, -80.0), 0.0);
    assert!((r.1.scrolled - 80.0).abs() < 2.0 && r.1.dragged == 0.0, "{} {}", r.1.scrolled, r.1.dragged);
    r.drag((100.0, 450.0), (0.0, -40.0), HOLD as f32 + 0.1);
    assert!((r.1.scrolled - 80.0).abs() < 2.0 && (r.1.dragged + 40.0).abs() < 2.0, "held, it drags: {} {}", r.1.scrolled, r.1.dragged);
    // thrown
    r.touch(1, 100.0, 480.0, TouchPhase::Began);
    for i in 1..=8 {
        r.touch(1, 100.0, 480.0 - i as f32 * 15.0, TouchPhase::Moved)
    }
    r.touch(1, 100.0, 360.0, TouchPhase::Ended);
    let at = r.1.scrolled;
    r.wait(1.5);
    assert!(r.1.scrolled > at + 60.0, "it rolls on: {at} {}", r.1.scrolled);
    let still = r.1.scrolled;
    r.wait(0.5);
    assert!((r.1.scrolled - still).abs() < 1.0, "and comes to rest");
}
/// Two fingers move and grow what is under them, about their middle; two taps of two fit it; three go back and forward.
#[test]
fn two_and_three_fingers() {
    let mut r = Rig::new();
    r.script("touch area scroll -50 0");
    assert!((r.1.v.x - 50.0 / r.1.v.zx).abs() < 2.0 && r.1.canvas.x == 0.0 && r.1.v.zx == View::default().zx, "{:?}", r.1.v);
    let z = r.1.v.zx;
    r.script("touch area pinch 0.5");
    assert!((r.1.v.zx / z - 1.5).abs() < 0.1, "{} {}", r.1.v.zx, z);
    r.script("touch area swipe left\ntouch area swipe right");
    assert_eq!(r.1.swipes, [1.0, -1.0]);
    let was = r.1.v;
    for _ in 0..2 {
        r.touch(1, 180.0, 100.0, TouchPhase::Began);
        r.touch(2, 220.0, 100.0, TouchPhase::Began);
        r.touch(1, 180.0, 100.0, TouchPhase::Ended);
        r.touch(2, 220.0, 100.0, TouchPhase::Ended);
    }
    r.wait(0.5);
    assert!(r.1.v != was, "a double tap with two fingers fits");
}
/// A pen draws at once, where it is, as hard as it is pressed; a finger has no pressure. What the system takes away is taken back.
#[test]
fn a_pen_has_its_pressure() {
    let mut r = Rig::new();
    r.script("touch area pen 80 0 0.2 1");
    let p = &r.1.pen;
    assert!(p.len() > 8 && p[0] < 0.35 && *p.last().unwrap() > 0.9 && p.windows(2).all(|w| w[1] >= w[0]), "{p:?}");
    assert_eq!(r.0.ui.input.pen(), None, "it is up");
    r.1.pen.clear();
    r.drag((200.0, 100.0), (60.0, 0.0), 0.0);
    assert!(r.1.pen.is_empty());
    // as the trackpad presses: no pen
    r.script("force area");
    assert_eq!(r.0.ui.input.pen(), None);
    r.touch(1, 200.0, 100.0, TouchPhase::Began);
    r.touch(1, 260.0, 100.0, TouchPhase::Moved);
    assert!(r.0.ui.input.any_down());
    r.touch(1, 260.0, 100.0, TouchPhase::Cancelled);
    r.wait(0.1);
    assert!(!r.0.ui.input.any_down());
}
