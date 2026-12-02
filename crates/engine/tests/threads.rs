//! An engine that is dropped ends its threads: none of them waits for something that nobody will say any more, or keeps the engine's parts until it looks again.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::playback::ViewSettings;
use pn_model::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const N: usize = 200;
/// The threads of the process are counted.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static M: std::sync::Mutex<()> = std::sync::Mutex::new(());
    M.lock().unwrap_or_else(|e| e.into_inner())
}
fn project() -> Project {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "noise".into(), dur: Time::SECOND * 10, ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    p
}
/// As a sweep of the commands makes thousands of them: with a viewer that shows the timeline.
fn engine() -> Arc<Engine> {
    let p = project();
    let id = p.active_sequence;
    let e = Engine::with(Document::new(p));
    e.exporter.close();
    e.playback.set_sequence(id);
    e.playback.set_view(ViewSettings { w: 64, h: 36, ..Default::default() });
    e.playback.seek(Time::SECOND, false);
    e
}
fn until(what: &str, secs: u64, mut is: impl FnMut() -> bool) -> Duration {
    let t0 = Instant::now();
    while !is() {
        assert!(t0.elapsed() < Duration::from_secs(secs), "{what}; threads: {:?}", threads());
        std::thread::sleep(Duration::from_millis(5));
    }
    t0.elapsed()
}
fn at_rest(e: &Engine) {
    until("it does not come to rest", 120, || e.playback.settled());
}
/// Threads of engines (a process has others: of the tests, of the GPU, of what is compiled in the background).
fn threads() -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    let ours = ["pounce.playback", "pounce.ahead", "pounce.keep", "pounce.cache", "pounce.pace", "pounce.thumb", "pounce.export", "pounce.angles", "pounce.media", "pounce.undo", "pn.media.decode", "audio-"];
    for n in sys::thread_names().into_iter().filter(|n| ours.iter().any(|o| n.starts_with(o))) {
        *m.entry(n).or_default() += 1;
    }
    m
}
fn count() -> usize {
    threads().values().sum()
}
/// 200 engines, dropped one by one while their first picture is made, and all at once when they rest: their threads are gone when they are, not when the last of them
/// looks again by itself (which took ten seconds, with the document and the pictures of every engine).
#[test]
fn the_threads_of_engines_go_with_them() {
    let _a = alone();
    let e = engine();
    at_rest(&e);
    drop(e);
    let before = until("the first engine", 60, || count() == 0);
    (0..N).for_each(|_| drop(engine()));
    let one = until("engines that were dropped at once", 8, || count() == 0);
    let all: Vec<_> = (0..N).map(|_| engine()).collect();
    all.iter().for_each(|e| at_rest(e));
    // (what is kept of what was shown, and what is read ahead of it, begins a moment later)
    until("their threads", 120, || threads().get("pounce.ahead") == Some(&N));
    let alive = threads();
    let parts: Vec<_> = all.iter().map(|e| (Arc::downgrade(&e.playback), Arc::downgrade(&e.doc), Arc::downgrade(&e.cache), Arc::downgrade(&e.frames))).collect();
    drop(all);
    let held = || parts.iter().filter(|p| p.0.strong_count() + p.1.strong_count() + p.2.strong_count() + p.3.strong_count() > 0).count();
    let gone = until("engines that were at rest", 8, || count() == 0 && held() == 0);
    println!("THREADS the first engine's gone after {before:?}, {N} dropped at once after {one:?}; {alive:?} of {N} at rest gone after {gone:?}");
}
/// Whoever waits has nothing of an engine meanwhile. (The same without a clock: an engine at rest has no more owners of its parts than one that never began.)
#[test]
fn threads_that_wait_hold_nothing() {
    let _a = alone();
    let owners = |e: &Engine| [Arc::strong_count(&e.cache), Arc::strong_count(&e.frames), Arc::strong_count(&e.doc)];
    let p = project();
    let fresh = Engine::with(Document::new(p));
    let want = owners(&fresh);
    let e = engine();
    at_rest(&e);
    until("the threads of the cache", 120, || threads().get("pounce.ahead") == Some(&1));
    // (its player has a thread with which it is one more owner while it looks)
    let mut seen = owners(&e);
    let t0 = Instant::now();
    while seen != want && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
        seen = owners(&e);
    }
    assert_eq!(seen, want, "owners of the cache, the frames and the document: {:?}", threads());
}
/// While the GPU has other things to do than to draw them: players of engines that are gone do not stand in line for it. (Those that did were held in Metal, 12,288 threads
/// of a sweep of the commands in the end.) The system takes the GPU away from what holds it after some seconds: what was slower than that is tried again.
#[test]
fn players_that_are_over_do_not_wait_for_the_gpu() {
    let _a = alone();
    let players = || threads().get("pounce.playback").copied().unwrap_or(0);
    let q = &pn_gpu::gpu().main;
    for _ in 0..8 {
        until("players of others", 60, || players() == 0);
        let hold = q.hold().unwrap();
        let held = q.cmd("held").commit();
        let all: Vec<_> = (0..N).map(|_| engine()).collect();
        until("they begin", 120, || players() == N);
        std::thread::sleep(Duration::from_millis(300));
        drop(all);
        let gone = until("players of engines that are gone", 60, || players() == 0);
        let in_time = !held.is_done();
        drop(hold);
        let _ = held.wait();
        if in_time {
            return println!("THREADS players gone after {gone:?}, while the GPU did nothing");
        }
    }
    panic!("the players were gone when the GPU went on");
}
