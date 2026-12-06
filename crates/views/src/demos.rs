//! What the commands that cut and place do, shown in their tooltips (ui-help): three clips of 30 frames and a playhead, before and after. The places are those
//! that the commands come to (`tests/demos.rs` runs each of them).
use pn_ui::core::{Demo, DemoBox, DemoKind, DemoPicture};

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
    Demo { picture: None, rows: 1, len: 120.0, head: Some(head), range: None, boxes }
}
const fn other(kind: DemoKind, before: [f32; 2], after: [f32; 2]) -> DemoBox {
    DemoBox { name: "", row: 0, before, after, kind, shows: None }
}
/// Without a playhead.
const fn made(boxes: &'static [DemoBox]) -> Demo {
    Demo { picture: None, rows: 1, len: 120.0, head: None, range: None, boxes }
}
/// Two tracks.
const fn two(head: f32, boxes: &'static [DemoBox]) -> Demo {
    Demo { picture: None, rows: 2, len: 120.0, head: Some(head), range: None, boxes }
}
/// From 40 to 70.
const fn marked(boxes: &'static [DemoBox]) -> Demo {
    Demo { picture: None, rows: 1, len: 120.0, head: Some(45.0), range: Some([40.0, 70.0]), boxes }
}
const fn picture(before: DemoPicture, after: DemoPicture) -> Demo {
    Demo { picture: Some([before, after]), rows: 0, len: 1.0, head: None, range: None, boxes: &[] }
}
const fn low(b: DemoBox) -> DemoBox {
    DemoBox { row: 1, ..b }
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
    "place.onTop": Demo { picture: None, rows: 2, len: 120.0, head: Some(45.0), range: None, boxes: &[DemoBox { row: 1, ..A }, DemoBox { row: 1, ..rest("B", B) }, DemoBox { row: 1, ..rest("C", C) }, source(0, [45.0, 45.0], [45.0, 69.0])] };
    "place.nearest": one(50.0, &[A, rest("B", B), source(0, [60.0, 60.0], [60.0, 84.0]), clip("C", C, [84.0, 114.0])]);
    "place.replace": one(45.0, &[A, clip("B", B, [30.0, 30.0]), source(0, [30.0, 30.0], B), rest("C", C)]);
    "place.rippleOverwrite": one(45.0, &[A, clip("B", B, [30.0, 30.0]), source(0, [30.0, 30.0], [30.0, 54.0]), clip("C", C, [54.0, 84.0])]);
    "cut.splitAll": two(45.0, &[clip("A", [10.0, 45.0], [10.0, 45.0]), clip("A", [45.0, 80.0], [45.0, 80.0]), low(clip("B", [0.0, 45.0], [0.0, 45.0])), low(clip("B", [45.0, 90.0], [45.0, 90.0]))]);
    "gap.closeAll": one(45.0, &[rest("A", [0.0, 20.0]), clip("B", [35.0, 60.0], [20.0, 45.0]), clip("C", [75.0, 100.0], [45.0, 70.0])]);
    "gap.insert": one(45.0, &[A, rest("B", B), clip("C", C, [85.0, 115.0])]);
    "clip.swapPrevious": one(45.0, &[clip("A", [0.0, 30.0], B), clip("B", B, [0.0, 30.0]), rest("C", C)]);
    "object.remove": one(45.0, &[A, clip("B", B, [30.0, 30.0]), rest("C", C)]);
    "object.removeClose": one(45.0, &[A, clip("B", B, [30.0, 30.0]), clip("C", C, B)]);
    "object.duplicate": one(45.0, &[A, rest("B", B), clip("B", [60.0, 60.0], C), clip("C", C, [90.0, 120.0])]);
    "object.nudgeForwardStepped": one(45.0, &[A, clip("B", B, [45.0, 75.0]), clip("C", C, [75.0, 90.0])]);
    "clip.fitFill": one(45.0, &[rest("A", [0.0, 20.0]), clip("B", [35.0, 60.0], [35.0, 75.0]), rest("C", [75.0, 100.0])]);
    "range.remove": marked(&[A, clip("B", B, [30.0, 40.0]), clip("C", C, [70.0, 90.0])]);
    "range.removeClose": marked(&[A, clip("B", B, [30.0, 40.0]), clip("C", C, [40.0, 60.0])]);
    "fade.in": one(45.0, &[A, rest("B", B), rest("C", C), other(DemoKind::Fade, [30.0, 30.0], [30.0, 45.0])]);
    "fade.out": one(45.0, &[A, rest("B", B), rest("C", C), other(DemoKind::Fade, [60.0, 60.0], [45.0, 60.0])]);
    "title.add": two(45.0, &[low(A), low(rest("B", B)), low(rest("C", C)), DemoBox { name: "T", ..source(0, [45.0, 45.0], [45.0, 170.0]) }]);
    "transition.addAll": one(45.0, &[A, rest("B", B), rest("C", C), other(DemoKind::Transition, [30.0, 30.0], [17.5, 42.5]), other(DemoKind::Transition, [60.0, 60.0], [47.5, 72.5])]);
    "clip.flipH": picture(DemoPicture::WHOLE, DemoPicture { size: [-1.0, 1.0], ..DemoPicture::WHOLE });
    "clip.flipV": picture(DemoPicture::WHOLE, DemoPicture { size: [1.0, -1.0], ..DemoPicture::WHOLE });
    "transition.add": one(60.0, &[A, rest("B", B), rest("C", C), DemoBox { name: "", row: 0, before: [60.0, 60.0], after: [47.5, 72.5], kind: DemoKind::Transition, shows: None }]);
}
/// What the steps of the guide come to that no such command does (`guide.rs`).
static IMPORT: Demo = made(&[source(0, [0.0, 0.0], [0.0, 34.0]), source(0, [36.0, 36.0], [36.0, 70.0]), source(0, [72.0, 72.0], [72.0, 106.0])]);
static GRADE: Demo = picture(DemoPicture { light: 0.35, ..DemoPicture::WHOLE }, DemoPicture::WHOLE);
static DELIVER: Demo = made(&[clip("A", [0.0, 30.0], [0.0, 0.0]), clip("B", B, [0.0, 0.0]), clip("C", C, [0.0, 0.0]), DemoBox { name: "MP4", ..source(0, [0.0, 0.0], [0.0, 90.0]) }]);
/// Photos, each a picture of its own: four come into an album; one is set upright and made lighter; those of a catalogue come with their albums.
const fn photo(row: u8, at: f32) -> DemoBox {
    DemoBox { name: "", ..source(row, [at, at], [at, at + 26.0]) }
}
static ALBUM: Demo = made(&[photo(0, 0.0), photo(0, 28.0), photo(0, 56.0), photo(0, 84.0)]);
static DEVELOP: Demo = picture(DemoPicture { light: 0.6, turn: 4.0, ..DemoPicture::WHOLE }, DemoPicture { size: [1.08, 1.08], ..DemoPicture::WHOLE });
static CATALOGUE: Demo = Demo { rows: 2, ..made(&[photo(0, 0.0), photo(0, 28.0), photo(0, 56.0), photo(1, 0.0), photo(1, 28.0)]) };
pub fn step(id: &str) -> Option<&'static Demo> {
    match id {
        "import" => Some(&IMPORT),
        "grade" => Some(&GRADE),
        "deliver" => Some(&DELIVER),
        "album" => Some(&ALBUM),
        "develop" => Some(&DEVELOP),
        "lightroom" => Some(&CATALOGUE),
        "sound" => of("fade.in"),
        _ => None,
    }
}
pub fn of(id: &str) -> Option<&'static Demo> {
    ALL.iter().find(|d| d.0 == id).map(|d| &d.1)
}
