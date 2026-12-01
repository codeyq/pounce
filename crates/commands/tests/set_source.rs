//! `trim op=set_source` as the third agent used it  X1): the clip shows exactly the part that is asked for, or says why not.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit { app: Arc<App>, v: Id, s: Id, after: Id }
/// 25 fps; a clip of 0.2 to 4.8 s of a medium of 5 s with its sound, and one behind it.
fn kit(speed: f64, reverse: bool) -> Kit {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let dur = Time::SECOND * 5;
    let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 125, duration: dur, par: 1.0, ..Default::default() };
    let audio = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
    let media = p.add_media(MediaItem { name: "C0014.MP4".into(), path: "/m".into(), offline: true, info: MediaInfo { duration: dur, video: vec![video], audio: vec![audio], ..Default::default() }, ..Default::default() });
    let q = edit::new_sequence(&mut p, "one", r, 64, 64, 1, 1).unwrap();
    p.active_sequence = q;
    let put = |p: &mut Project, a: f64, b: f64| {
        let src = edit::SourceSpec { media, src_in: Some(Time::from_secs(a)), src_out: Some(Time::from_secs(b)), speed: if reverse { -speed } else { speed }, ..Default::default() };
        edit::place(p, q, &src, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap()
    };
    let a = put(&mut p, 0.2, 4.8);
    let b = put(&mut p, 1.0, 2.0);
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, v: a.video[0], s: a.audio[0], after: b.video[0] }
}
impl Kit {
    fn ask(&self, a: Value) -> std::result::Result<Value, String> {
        let mut a = a;
        (a["op"], a["clip"]) = (json!("set_source"), json!(format!("clip:{}", self.v)));
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "trim", a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    fn range(&self, id: Id) -> (f64, f64) {
        let p = self.app.project();
        let (a, b) = p.active().unwrap().clip(id).unwrap().source_range();
        ((a.secs() * 1000.0).round() / 1000.0, (b.secs() * 1000.0).round() / 1000.0)
    }
    fn at(&self, id: Id) -> f64 { self.app.project().active().unwrap().clip(id).unwrap().start.secs() }
}
#[test]
fn the_part_that_is_asked_for() {
    for (lo, hi) in [(0.0, 2.0), (1.0, 2.0), (1.0, 4.0), (0.0, 5.0), (4.0, 5.0), (0.2, 4.8)] {
        let k = kit(1.0, false);
        let o = k.ask(json!({"in": lo, "out": hi})).unwrap();
        assert_eq!((k.range(k.v), k.range(k.s)), ((lo, hi), (lo, hi)), "{o}");
        assert_eq!((k.at(k.v), k.at(k.after)), (0.0, hi - lo), "it keeps its start, what is behind follows");
        assert_eq!((o["clamped"].clone(), o["requested_f"].clone()), (json!(false), o["applied_f"].clone()), "{o}");
        // as one step
        assert!(k.app.engine.doc.undo() == ((lo, hi) != (0.2, 4.8)) && k.range(k.v) == (0.2, 4.8) && (k.at(k.after) - 4.6).abs() < 1e-6);
    }
    // one of them, frames of the media, speed, direction
    let k = kit(1.0, false);
    k.ask(json!({"in": "25f"})).unwrap();
    assert_eq!(k.range(k.v), (1.0, 4.8));
    k.ask(json!({"out": "50f"})).unwrap();
    assert_eq!(k.range(k.v), (1.0, 2.0));
    let k = kit(2.0, false);
    k.ask(json!({"in": 1, "out": 3})).unwrap();
    assert_eq!((k.range(k.v), k.at(k.after)), ((1.0, 3.0), 1.0));
    let k = kit(1.0, true);
    k.ask(json!({"in": 0, "out": 2})).unwrap();
    assert_eq!((k.range(k.v), k.at(k.after)), ((0.0, 2.0), 2.0));
    let p = k.app.project();
    let c = p.active().unwrap().clip(k.v).unwrap().clone();
    assert!((c.source_time(c.start).secs() - 2.0).abs() < 1e-3, "a reversed clip begins at out");
}
#[test]
fn what_is_not_there_is_refused_with_the_range() {
    for (a, says) in [
        (json!({"in": -1, "out": 2}), "0 to 0:00:05.000"),
        (json!({"in": 5.5, "out": 6}), "0 to 0:00:05.000"),
        (json!({"in": 1, "out": 9}), "0:00:01.000 to 0:00:05.000"),
        (json!({"in": 3, "out": 2}), "after the in point"),
        (json!({"in": 2, "out": 2}), "after the in point"),
        (json!({}), "needs in or out"),
    ] {
        let k = kit(1.0, false);
        let before = k.app.project();
        let e = k.ask(a.clone()).unwrap_err();
        assert!(e.contains(says) && (says.starts_with("needs") || e.contains("C0014.MP4")), "{a}: {e}");
        assert!(*k.app.project() == *before, "{a}");
    }
    // a freeze frame and a ramp have no range
    let k = kit(1.0, false);
    let q = k.app.project().active_sequence;
    k.app.engine.doc.edit("freeze", "", |p| { p.clip_mut(q, k.v)?.freeze = true; Ok(()) }).unwrap();
    assert!(k.ask(json!({"in": 0, "out": 2})).unwrap_err().contains("freeze frame"));
}
