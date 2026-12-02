//! What a cut divided is one for the transitions and fades that reach over it. Commands that make one of the parts something else, and those that take one fade
//! away, leave a project that opens: they were refused ("would corrupt the project", "fades fit into their clip").
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use serde_json::json;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn film(p: &mut Project, name: &str) -> Id {
    let video = vec![VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate: R, frames: 1000, duration: f(1000), ..Default::default() }];
    let info = MediaInfo { duration: f(1000), video, ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}").into(), info, ..Default::default() })
}
fn wipe(n: i64) -> Option<Transition> {
    Some(Transition { kind: "cross_dissolve".into(), dur: f(n), align: 0.0, ..Default::default() })
}
/// A clip of 100 frames, cut at 10, with a transition of 60 at its beginning.
fn parts(p: &mut Project, src: &SourceSpec) -> (Id, Id, Id) {
    let s = new_sequence(p, "T", R, 1920, 1080, 1, 1).unwrap();
    p.active_sequence = s;
    place(p, s, src, PlaceMode::Append, Time::ZERO, None, None, Some(f(100))).unwrap();
    let a = p.sequences[&s].video[0].clips[0].id;
    let b = split_clip(p, s, a, f(10), false).unwrap();
    set_transition(p, s, a, true, wipe(60)).unwrap();
    assert_eq!(p.sequences[&s].clip(a).unwrap().head.as_ref().unwrap().dur, f(60));
    (s, a, b)
}
fn sound(k: &Kit, s: Id, a: Id, want: i64) {
    let p = k.p();
    assert_eq!(pn_model::validate::validate(&p), Vec::<String>::new());
    assert_eq!(p.sequences[&s].clip(a).unwrap().head.as_ref().unwrap().dur, f(want));
}
#[test]
fn a_part_of_another_angle_and_of_another_recording() {
    let k = empty("parts_of_a_clip");
    let mut p = Project::default();
    let (m, n) = (film(&mut p, "a.mov"), film(&mut p, "b.mov"));
    let cam = make_multicam(&mut p, &[m, n], &[Time::ZERO, Time::ZERO], "cam", R).unwrap();
    let (s, a, b) = parts(&mut p, &SourceSpec { kind: ClipKind::Multicam, sequence: cam, want_audio: false, ..Default::default() });
    k.app.engine.doc.reset(p);
    k.ok("param_set", json!({"target": format!("clip:{b}"), "values": {"angle": 1}}));
    sound(&k, s, a, 10);
    assert_eq!(k.p().sequences[&s].clip(b).unwrap().angle, 1);

    let mut p = Project::default();
    let (m, n) = (film(&mut p, "a.mov"), film(&mut p, "b.mov"));
    let (s, a, b) = parts(&mut p, &SourceSpec { media: m, want_audio: false, ..Default::default() });
    k.app.engine.doc.reset(p);
    k.ok("conform", json!({"op": "link", "clip": format!("clip:{b}"), "media": format!("media:{n}"), "by": "start"}));
    sound(&k, s, a, 10);
    assert_eq!(k.p().sequences[&s].clip(b).unwrap().media, n);
}
#[test]
fn a_fade_that_is_cleared_where_a_cut_fell_into_the_other() {
    let k = empty("parts_fades");
    let mut p = Project::default();
    let m = film(&mut p, "a.mov");
    let s = new_sequence(&mut p, "T", R, 1920, 1080, 1, 1).unwrap();
    p.active_sequence = s;
    place(&mut p, s, &SourceSpec { media: m, want_audio: false, ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, Some(f(36))).unwrap();
    let a = p.sequences[&s].video[0].clips[0].id;
    k.app.engine.doc.reset(p);
    let clip = |id: Id| k.p().sequences[&s].clip(id).unwrap().clone();
    k.ok("fade", json!({"op": "set", "clips": [format!("clip:{a}")], "in": "14f", "out": "5f"}));
    k.ok("edit", json!({"op": "split", "at": f(11).secs()}));
    let b = k.p().sequences[&s].video[0].clips[1].id;
    k.ok("trim", json!({"op": "resize", "clip": format!("clip:{b}"), "edge": "tail", "delta": "-19f"}));
    assert_eq!((clip(b).fade_in, clip(b).fade_out, clip(b).dur), (f(1), f(5), f(6)));
    k.ok("fade", json!({"op": "clear", "clips": [format!("clip:{b}")], "edge": "out"}));
    assert_eq!((clip(b).fade_in, clip(b).fade_out), (f(3), Time::ZERO));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!((clip(b).fade_in, clip(b).fade_out), (f(1), f(5)));
    // by the parameter
    k.ok("param_set", json!({"target": format!("clip:{b}"), "values": {"fade_out": 0}}));
    assert_eq!((clip(b).fade_in, clip(b).fade_out), (f(3), Time::ZERO));
}
