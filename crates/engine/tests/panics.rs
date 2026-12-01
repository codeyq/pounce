//! A panic in the renderer, in the middle of an encoder: the picture is missing, the reason is said, the next one is made.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::frames::FrameServer;
use pn_engine::playback::*;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Faults are armed for the whole process.
static TURN: Mutex<()> = Mutex::new(());
const R: FrameRate = FrameRate::new(24, 1);
fn rig() -> Arc<Playback> {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: R.from_frame(5000), name: "g".into(), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    let pb = Playback::new(Arc::new(Document::new(p)), Arc::new(FrameServer::default()));
    pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
    pb
}
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn shows(pb: &Arc<Playback>, f: i64) -> bool {
    pb.current().is_some_and(|c| c.frame == f)
}
#[test]
fn a_still_picture_after_a_panic() {
    let _turn = TURN.lock();
    let pb = rig();
    until("the first picture", || shows(&pb, 0));
    fault::arm("render.pass", 1);
    pb.seek(R.from_frame(10), false);
    until("it is said", || pb.error().is_some_and(|e| e.contains("internal error") && e.contains("render.pass")));
    assert!(shows(&pb, 0), "the old picture stays");
    // it is not tried again and again
    fault::arm("render.pass", 1);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(fault::left("render.pass"), 1);
    fault::arm("render.pass", 0);
    pb.seek(R.from_frame(11), false);
    until("the next picture", || shows(&pb, 11));
    assert!(pb.error().is_none());
}
#[test]
fn playing_goes_on_after_many_panics() {
    let _turn = TURN.lock();
    let pb = rig();
    pb.play(1.0);
    until("it plays", || pb.current().is_some_and(|c| c.frame > 2));
    for n in 0..8 {
        fault::arm("render.pass", 1);
        until("a panic", || {
            pb.current();
            fault::left("render.pass") == 0
        });
        let from = pb.current().map_or(0, |c| c.frame);
        until("pictures again", || pb.current().is_some_and(|c| c.frame > from) && pb.error().is_none());
        assert!(pb.is_playing(), "{n}");
    }
    pb.pause();
}
