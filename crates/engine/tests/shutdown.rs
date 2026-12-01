//! Whatever is still rendering when the process ends is cancelled first, also when the engine that started it is gone already. One test in a
//! process of its own: it ends every engine there is.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Kind};
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn a_render_outlives_its_engine_but_not_the_shutdown() {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 100_000, ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    let dir = std::env::temp_dir().join(format!("pn-shutdown-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // sound only: nothing here goes near the hardware encoder
    let id = e.exporter.add(0, dir.join("a.wav").to_str().unwrap(), ExportSettings { kind: Kind::AudioOnly, ..Default::default() }, None).unwrap();
    let (x, end) = (e.exporter.clone(), Instant::now() + Duration::from_secs(20));
    while !x.list().iter().any(|j| j.id == id && j.state == JobState::Running && j.progress > 0.0) {
        assert!(Instant::now() < end, "{:?}", x.list().iter().map(|j| (j.state, j.error.clone())).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(5));
    }
    let seen = Arc::downgrade(&x);
    drop((e, x));
    let t0 = Instant::now();
    pn_engine::shutdown_all(false);
    assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", t0.elapsed());
    // the render thread has left the job; it lets the exporter go right after
    while seen.strong_count() > 0 {
        assert!(t0.elapsed() < Duration::from_secs(10), "the render thread is still there");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing is left beside the place of the file");
    std::fs::remove_dir_all(&dir).unwrap();
}
