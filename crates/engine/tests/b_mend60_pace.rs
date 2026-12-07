//! play-background-tasks, two applications in one process (b_mend55_others `a_proxy_is_told_…` stood still for a minute): what one of them holds back (somebody plays there, the
//! Mac was hot when it was begun) is its own work; one that has nothing to do holds nobody back; a proxy that waits says what for, whoever asked for it. Pictures and work of the
//! caller: no encoder, no device; playing is a state (a clock that is moved by hand).
use parking_lot::Mutex;
use pn_base::pace::{self, Class, Pace};
use pn_base::*;
use pn_engine::Engine;
use pn_engine::background::{Item, Why};
use pn_engine::cache::{Mode, Settings};
use pn_engine::export::{ExportSettings, Kind};
use pn_engine::playback::*;
use pn_model::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
/// One at a time: work for no engine in particular has one pace in the process, which one of them looks at.
static ONE: Mutex<()> = Mutex::new(());
#[derive(Default)]
struct Hand(Mutex<Option<Time>>);
impl MasterClock for Hand {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, _: f64) {
        *self.0.lock() = Some(t)
    }
    fn stop(&self) {
        *self.0.lock() = None
    }
    fn seek(&self, t: Time) {
        *self.0.lock() = Some(t)
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        *self.0.lock()
    }
    fn project_changed(&self, _: &ProjectRef) {}
}
fn engine() -> Arc<Engine> {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "noise".into(), dur: R.from_frame(20), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    e.cache.pretend(|s| *s = Settings { mode: Mode::Off, ..Default::default() });
    e.playback.set_clock(Arc::new(Hand::default()));
    e.playback.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
    e
}
#[track_caller]
fn until(what: &str, f: &dyn Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(20), "{what}: not within 20 s");
        std::thread::sleep(Duration::from_millis(5))
    }
}
/// Work of an engine that goes on until it is told to end, and how much of it was done.
struct Works(pn_engine::background::Task, Arc<AtomicUsize>);
fn works(e: &Engine) -> Works {
    let n = Arc::new(AtomicUsize::new(0));
    let k = n.clone();
    let t = e.background.spawn(Class::Proxies, "Proxy", move |t| {
        while t.breathe() {
            k.fetch_add(1, Relaxed);
            std::thread::sleep(Duration::from_millis(2))
        }
        Ok(())
    });
    until("it is begun", &|| n.load(Relaxed) > 0);
    Works(t, n)
}
impl Works {
    #[track_caller]
    fn goes_on(&self, what: &str) {
        let n = self.1.load(Relaxed);
        until(what, &|| self.1.load(Relaxed) > n + 20)
    }
    fn stands(&self) -> bool {
        let n = self.1.load(Relaxed);
        std::thread::sleep(Duration::from_millis(300));
        self.1.load(Relaxed) == n
    }
}
impl Drop for Works {
    fn drop(&mut self) {
        self.0.cancel()
    }
}
#[test]
fn what_one_application_holds_back_is_its_own() {
    let _one = ONE.lock();
    let (one, other) = (engine(), engine());
    let (mine, theirs) = (works(&one), works(&other));
    other.playback.play(1.0);
    assert!(other.playback.is_playing());
    until("work of the one that plays waits", &|| theirs.stands());
    mine.goes_on("work of the other one, where nobody plays");
    other.playback.pause();
    theirs.goes_on("work of the one that played");
    // something there that goes first
    let first = other.background.start(Class::Analysis, "Scenes", true);
    until("work that is wanted less waits", &|| theirs.stands());
    mine.goes_on("work of the other one, where nothing goes first");
    first.finish(Ok(()));
    theirs.goes_on("work behind what went first");
    // everything there is paused
    other.background.pause_all(true);
    until("work that is paused waits", &|| theirs.stands());
    mine.goes_on("work of the other one, which nobody paused")
}
/// An application that has nothing to do looks at the machine when it is begun (its settings are read), and not again before it has: it was hot, and stayed so.
#[test]
fn who_has_nothing_to_do_holds_nobody_back() {
    let _one = ONE.lock();
    let (one, idle) = (engine(), engine());
    idle.background.pretend(Some((3, true, true)));
    idle.background.set_on_battery(false);
    // nor those who work for no engine in particular (sound that is conformed)
    assert_eq!(Class::ALL.map(pace::get), [Pace::Free; 4]);
    let w = works(&one);
    w.goes_on("work of the other one");
    // and its own, when it has some and the machine is cool again: before anybody has looked
    let last = works(&one);
    drop((w, last));
    let own = std::thread::scope(|s| {
        let t = s.spawn(|| works(&idle));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!t.is_finished(), "its own work waits while the machine is hot");
        idle.background.pretend(Some((0, false, false)));
        t.join().unwrap()
    });
    own.goes_on("its own work on a cool machine")
}
/// A proxy is begun by nobody who waits for it (a watched folder): it waits while somebody plays, says so wherever it is listed, and goes on by itself.
#[test]
fn a_proxy_that_waits_says_what_for() {
    let _one = ONE.lock();
    let e = engine();
    let dir = std::env::temp_dir().join(format!("pn-b-mend60-pace-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    e.playback.play(1.0);
    let p = e.doc.snapshot();
    let set = ExportSettings { kind: Kind::ImageSequence, ..Default::default() };
    let j = e.exporter.add_background(p.clone(), p.active().unwrap().clone(), &dir.join("f.png"), set, true).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let st = e.exporter.status(j).unwrap();
    let line = || e.background.list().into_iter().find(|i| i.id == format!("job:{j}"));
    let said: Option<Item> = line();
    // (before anything is asserted: the test ends)
    e.playback.pause();
    let t = Instant::now();
    while e.exporter.status(j).is_some_and(|s| s.live()) && t.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(10))
    }
    let after = e.exporter.status(j).unwrap();
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((st.state, st.held, st.waiting.as_str()), (JobState::Queued, Some(Why::Playing), "waits while somebody plays"));
    assert_eq!(said.and_then(|i| i.why), Some(Why::Playing));
    assert!(after.state == JobState::Done && after.held.is_none() && after.waiting.is_empty(), "{after:?}");
}
