//! What the commands that cut and place do, shown in their tooltips (ui-help): three clips of 30 frames and a playhead, before and after. The places are those
//! that the commands come to (`tests/demos.rs` runs each of them).
use pn_ui::core::{Demo, DemoBox, DemoKind};

const fn clip(name: &'static str, before: [f32; 2], after: [f32; 2]) -> DemoBox {
    DemoBox { name, row: 0, before, after, kind: DemoKind::Clip, shows: None }
}
/// It stays.
const fn rest(name: &'static str, at: [f32; 2]) -> DemoBox {
    clip(name, at, at)
}
const fn source(row: u8, before: [f32; 2], after: [f32; 2]) -> DemoBox {
    DemoBox { name: "S", row, before, after, kind: DemoKind::Source, shows: None }
}
const fn one(head: f32, boxes: &'static [DemoBox]) -> Demo {
    Demo { rows: 1, len: 120.0, head: Some(head), boxes }
}
const A: DemoBox = rest("A", [0.0, 30.0]);
const B: [f32; 2] = [30.0, 60.0];
const C: [f32; 2] = [60.0, 90.0];
macro_rules! demos { ($($id:literal: $d:expr;)*) => { pub static ALL: &[(&str, Demo)] = &[$(($id, $d)),*]; } }
demos! {
    "cut.split": one(45.0, &[A, clip("B", [30.0, 45.0], [30.0, 45.0]), clip("B", [45.0, 60.0], [45.0, 60.0]), rest("C", C)]);
    "trim.head": one(45.0, &[A, clip("B", B, [30.0, 45.0]), clip("C", C, [45.0, 75.0])]);
    "trim.tail": one(45.0, &[A, clip("B", B, [30.0, 45.0]), clip("C", C, [45.0, 75.0])]);
    "trim.headOpen": one(45.0, &[A, clip("B", B, [45.0, 60.0]), rest("C", C)]);
    "trim.tailOpen": one(45.0, &[A, clip("B", B, [30.0, 45.0]), rest("C", C)]);
    "trim.extend": one(70.0, &[A, clip("B", B, [30.0, 70.0]), clip("C", C, [70.0, 90.0])]);
    "trim.extendRipple": one(70.0, &[A, rest("B", B), clip("C", C, [60.0, 80.0])]);
    "trim.extendOpen": one(70.0, &[A, rest("B", B), clip("C", C, [70.0, 90.0])]);
    "trim.ripple": one(72.0, &[A, clip("B", B, [30.0, 72.0]), clip("C", C, [72.0, 102.0])]);
    "trim.slip": one(45.0, &[A, DemoBox { name: "B", row: 0, before: B, after: B, kind: DemoKind::Clip, shows: Some([52.0, 40.0]) }, rest("C", C)]);
    "trim.slide": one(45.0, &[clip("A", [0.0, 30.0], [0.0, 42.0]), clip("B", B, [42.0, 72.0]), clip("C", C, [72.0, 90.0])]);
    "gap.close": one(40.0, &[A, clip("B", [45.0, 75.0], B), clip("C", [75.0, 105.0], C)]);
    "clip.swap": one(45.0, &[A, clip("B", B, [60.0, 90.0]), clip("C", C, [30.0, 60.0])]);
    "place.insert": one(45.0, &[A, clip("B", [30.0, 45.0], [30.0, 45.0]), source(0, [45.0, 45.0], [45.0, 69.0]), clip("B", [45.0, 60.0], [69.0, 84.0]), clip("C", C, [84.0, 114.0])]);
    "place.overwrite": one(45.0, &[A, clip("B", B, [30.0, 45.0]), source(0, [45.0, 45.0], [45.0, 69.0]), clip("C", C, [69.0, 90.0])]);
    "place.append": one(45.0, &[A, rest("B", B), rest("C", C), source(0, [90.0, 90.0], [90.0, 114.0])]);
    "place.onTop": Demo { rows: 2, len: 120.0, head: Some(45.0), boxes: &[DemoBox { row: 1, ..A }, DemoBox { row: 1, ..rest("B", B) }, DemoBox { row: 1, ..rest("C", C) }, source(0, [45.0, 45.0], [45.0, 69.0])] };
    "place.nearest": one(50.0, &[A, rest("B", B), source(0, [60.0, 60.0], [60.0, 84.0]), clip("C", C, [84.0, 114.0])]);
    "transition.add": one(60.0, &[A, rest("B", B), rest("C", C), DemoBox { name: "", row: 0, before: [60.0, 60.0], after: [47.5, 72.5], kind: DemoKind::Transition, shows: None }]);
}
pub fn of(id: &str) -> Option<&'static Demo> {
    ALL.iter().find(|d| d.0 == id).map(|d| &d.1)
}
