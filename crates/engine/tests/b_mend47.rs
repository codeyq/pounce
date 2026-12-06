//! b-mend47, `play-background-tasks`: "queue transcodes, caches, analysis and exports at low priority; pause on foreground activity". Renders of the queue
//! (exports, transcodes, the work of photos) stand still between two pictures while somebody plays or records, say what they wait for, begin nothing
//! meanwhile, go on when it ends or when the person lets them (resume), and run at the priority of work that nobody waits for at that moment. Image
//! sequences and work of the caller: no encoder, no device.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::Engine;
use pn_engine::background::{State, Why};
use pn_engine::cache::{Mode, Settings};
use pn_engine::export::{ExportSettings, Kind, WorkDone};
use pn_engine::playback::*;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
static ONE: Mutex<()> = Mutex::new(());
/// A clock of playback that is moved by hand: playing is a state, no sound.
#[derive(Default)]
struct Hand {
    t: Mutex<Time>,
    on: Mutex<bool>,
}
impl MasterClock for Hand {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, _: f64) {
        *self.t.lock() = t;
        *self.on.lock() = true;
    }
    fn stop(&self) {
        *self.on.lock() = false;
    }
    fn seek(&self, t: Time) {
        *self.t.lock() = t;
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        self.on.lock().then(|| *self.t.lock())
    }
    fn project_changed(&self, _: &ProjectRef) {}
}
/// A folder of this test's own, made new.
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-bm47-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// A timeline of noise, `frames` long, and a job of the queue (job:7) for it.
fn engine(frames: i64) -> Arc<Engine> {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "noise".into(), dur: R.from_frame(frames), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: R, width: 320, height: 180, video: vec![Arc::new(t)], ..Default::default() });
    p.queue = vec![RenderJob { id: 7, ..Default::default() }];
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    e.background.pretend(Some((0, false, false)));
    e.cache.pretend(|s| *s = Settings { mode: Mode::Off, ..Default::default() });
    e.playback.set_clock(Arc::new(Hand::default()));
    e.playback.set_view(ViewSettings { w: 160, h: 90, ..ViewSettings::default() });
    e
}
#[track_caller]
fn until(what: &str, limit: f64, f: &dyn Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs_f64(limit), "{what}: not within {limit} s");
        std::thread::sleep(Duration::from_millis(5))
    }
}
fn end(e: &Arc<Engine>, j: Id) {
    e.playback.pause();
    e.exporter.cancel(j);
    let t = Instant::now();
    while e.exporter.status(j).is_some_and(|s| s.live()) && t.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(10))
    }
    e.shutdown(false)
}
fn sequence(e: &Arc<Engine>, d: &std::path::Path) -> Id {
    let s = e.active().unwrap().id;
    e.exporter.add(s, &d.join("x").to_string_lossy(), ExportSettings { kind: Kind::ImageSequence, ..Default::default() }, None).unwrap()
}

/// It stands still while somebody plays, and says why there where renders are listed: in its state, and in the list of work of the window.
#[test]
fn a_render_waits_while_somebody_plays_and_says_why() {
    let _one = ONE.lock();
    let e = engine(20_000);
    let d = dir("why");
    let j = sequence(&e, &d);
    let done = || e.exporter.status(j).map_or(0, |s| s.frames_done);
    until("ten pictures", 60.0, &|| done() >= 10);
    e.playback.play(1.0);
    until("it waits", 5.0, &|| e.exporter.status(j).is_some_and(|s| s.held == Some(Why::Playing)));
    let st = e.exporter.status(j).unwrap();
    assert!(st.state == JobState::Running && st.waiting.contains("plays") && !st.paused, "{st:?}");
    let line = e.background.list().into_iter().find(|i| i.id == format!("job:{j}")).unwrap();
    assert_eq!((line.state, line.why), (State::Waiting, Some(Why::Playing)));
    let a = done();
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(done(), a, "pictures were written while somebody plays");
    // it goes on of itself when playing ends
    e.playback.pause();
    until("it goes on", 10.0, &|| done() > a + 5);
    assert_eq!(e.exporter.status(j).unwrap().held, None);
    end(&e, j);
    let _ = std::fs::remove_dir_all(&d);
}
/// The person lets it go on (the line of the list of work, or `render op=resume`): it goes on while they play, and is said to.
#[test]
fn resume_lets_it_go_on_while_somebody_plays() {
    let _one = ONE.lock();
    let e = engine(20_000);
    let d = dir("resume");
    let j = sequence(&e, &d);
    let done = || e.exporter.status(j).map_or(0, |s| s.frames_done);
    until("ten pictures", 60.0, &|| done() >= 10);
    e.playback.play(1.0);
    until("it waits", 5.0, &|| e.exporter.status(j).is_some_and(|s| s.held.is_some()));
    e.background.pause(&format!("job:{j}"), false).unwrap();
    let a = done();
    until("it goes on while somebody plays", 20.0, &|| done() > a + 5);
    assert!(e.playback.is_playing());
    let st = e.exporter.status(j).unwrap();
    assert!(st.held.is_none() && st.waiting.is_empty() && !st.paused, "{st:?}");
    end(&e, j);
    let _ = std::fs::remove_dir_all(&d);
}
/// What is begun while somebody plays begins nothing (no file, no hook of the job) until it ends, and then all of it is done.
#[test]
fn nothing_begins_while_somebody_plays() {
    let _one = ONE.lock();
    let e = engine(30);
    let d = dir("begin");
    let around = Arc::new(AtomicUsize::new(0));
    let n = around.clone();
    e.exporter.set_around(Arc::new(move |_, _, _, _| {
        n.fetch_add(1, SeqCst);
    }));
    e.playback.play(1.0);
    let j = sequence(&e, &d);
    until("it waits", 10.0, &|| e.exporter.status(j).is_some_and(|s| s.held == Some(Why::Playing)));
    std::thread::sleep(Duration::from_millis(800));
    let files = || std::fs::read_dir(&d).map_or(0, |r| r.filter(|f| f.as_ref().is_ok_and(|f| f.file_name() != "w")).count());
    assert_eq!((files(), e.exporter.status(j).unwrap().frames_done), (0, 0), "something was written while somebody plays");
    e.playback.pause();
    let st = e.exporter.wait(j, Duration::from_secs(60)).unwrap();
    assert_eq!((st.state, st.frames_done, files()), (JobState::Done, 30, 30), "{st:?}");
    // work of the queue, and its hooks with it
    e.playback.play(1.0);
    let steps = Arc::new(AtomicUsize::new(0));
    let k = steps.clone();
    e.exporter
        .begin_work(7, "photos", &d.join("w"), 3, "photos", Box::new(move |_| {
            k.fetch_add(1, SeqCst);
            Ok(WorkDone::default())
        }))
        .unwrap();
    until("it waits", 10.0, &|| e.exporter.status(7).is_some_and(|s| s.held == Some(Why::Playing)));
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!((around.load(SeqCst), steps.load(SeqCst)), (0, 0), "the work of job:7 began while somebody plays");
    e.playback.pause();
    let st = e.exporter.wait(7, Duration::from_secs(60)).unwrap();
    assert_eq!((st.state, steps.load(SeqCst)), (JobState::Done, 1), "{st:?}");
    assert!(around.load(SeqCst) >= 1);
    e.shutdown(false);
    let _ = std::fs::remove_dir_all(&d);
}
/// Work of the queue that its caller does (an export of photos) runs at the priority of work that nobody waits for at that moment, and waits as well.
#[test]
fn work_of_the_queue_is_of_low_priority_and_waits_too() {
    let _one = ONE.lock();
    let e = engine(30);
    let d = dir("work");
    let (qos, steps) = (Arc::new(AtomicU8::new(99)), Arc::new(AtomicUsize::new(0)));
    let (q, n) = (qos.clone(), steps.clone());
    e.exporter
        .begin_work(7, "photos", &d, 400, "photos", Box::new(move |w| {
            q.store(sys::thread_qos() as u8, SeqCst);
            for k in 0..400 {
                if w.cancelled() {
                    bail!("cancelled")
                }
                n.store(k + 1, SeqCst);
                w.progress(k as f64 / 400.0);
                std::thread::sleep(Duration::from_millis(10))
            }
            Ok(WorkDone::default())
        }))
        .unwrap();
    until("it begins", 30.0, &|| steps.load(SeqCst) >= 5);
    assert_eq!(qos.load(SeqCst), sys::Qos::Utility as u8, "the priority of the thread that renders");
    e.playback.play(1.0);
    until("it waits", 5.0, &|| e.exporter.status(7).is_some_and(|s| s.held == Some(Why::Playing)));
    let a = steps.load(SeqCst);
    std::thread::sleep(Duration::from_millis(800));
    assert!(steps.load(SeqCst) <= a + 1, "{} steps while somebody plays", steps.load(SeqCst) - a);
    e.playback.pause();
    until("it goes on", 10.0, &|| steps.load(SeqCst) > a + 10);
    end(&e, 7);
    let _ = std::fs::remove_dir_all(&d);
}
/// A recording holds it the same way, in words of its own: a voice that is recorded into a track, through the engine's own wiring (`Engine::recording`), from
/// a stand-in of a microphone (no device). (It put a stand-in in the place of that wiring before, and stayed green when the engine no longer asked whether
/// something is recorded.)
#[test]
fn a_recording_holds_it_too() {
    let _one = ONE.lock();
    let e = engine(20_000);
    let d = dir("rec");
    // a track to record into
    let s = e.active().unwrap().id;
    let a = e.doc.edit("track", "", |p| {
        let mut q = (**p.seq(s).unwrap()).clone();
        let id = p.new_id();
        q.audio.push(Arc::new(Track { id, kind: TrackKind::Audio, ..Default::default() }));
        p.sequences.insert(s, Arc::new(q));
        Ok(id)
    });
    let a = a.unwrap();
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    e.voice.set_fake(Some(mic.clone()));
    let j = sequence(&e, &d);
    let done = || e.exporter.status(j).map_or(0, |s| s.frames_done);
    until("ten pictures", 60.0, &|| done() >= 10);
    // somebody speaks, until the end of the test
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (m, halt) = (mic.clone(), stop.clone());
    let speaks = std::thread::spawn(move || {
        let (t0, mut sent) = (Instant::now(), 0usize);
        while !halt.load(SeqCst) && t0.elapsed() < Duration::from_secs(60) {
            while sent + 480 <= (t0.elapsed().as_secs_f64() * 48000.0) as usize {
                m.push(&[0.1; 480], pn_audio::record::Recorder::now());
                sent += 480;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let plan = pn_engine::takes::Plan {
        seq: s,
        tracks: vec![pn_engine::takes::Armed { track: a, input: 0 }],
        passes: None,
        at: Time::SECOND,
        until: None,
        preroll: 0.0,
        count: 0,
        beat: 0.5,
        device: String::new(),
        monitor: false,
        dir: d.join("voice"),
        name: "VO".into(),
        by: String::new(),
        cue: None,
    };
    e.voice.start(plan).unwrap();
    until("it waits", 10.0, &|| e.exporter.status(j).is_some_and(|s| s.held.is_some()));
    let st = e.exporter.status(j).unwrap();
    let a = done();
    std::thread::sleep(Duration::from_millis(800));
    let still = done() == a;
    let _ = e.voice.cancel();
    stop.store(true, SeqCst);
    let _ = speaks.join();
    assert_eq!(st.held, Some(Why::Recording), "while a voice is recorded it says {st:?}");
    assert!(st.waiting.contains("recorded") && still, "{st:?}");
    e.playback.pause();
    until("it goes on", 10.0, &|| done() > a + 5);
    end(&e, j);
    let _ = std::fs::remove_dir_all(&d);
}
