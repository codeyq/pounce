//! Nothing is shown that the GPU has not finished, or could not draw: pictures that are late, arrive in another order, or fail, in the player and
//! in renders. No picture is encoded here.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::frames::FrameServer;
use pn_engine::playback::*;
use pn_gpu::GpuTiming;
use pn_model::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// Faults are armed for the whole process.
static TURN: Mutex<()> = Mutex::new(());
const R: FrameRate = FrameRate::new(24, 1);
fn project(frames: i64) -> Project {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: R.from_frame(frames), name: "g".into(), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    p
}
type Arrived = (GpuTiming, Box<dyn FnOnce(GpuTiming) + Send>);
/// How drawings end is in the hand of the test.
#[derive(Default)]
struct Hand {
    /// They wait here while it is closed.
    closed: AtomicBool,
    waiting: Mutex<Vec<Arrived>>,
    /// So many fail next.
    fail: AtomicU32,
    /// All of them.
    ended: AtomicU32,
}
impl Hand {
    fn on(pb: &Arc<Playback>) -> Arc<Hand> {
        let h = Arc::new(Hand::default());
        let me = h.clone();
        pb.set_arrival(move |g, then| {
            me.ended.fetch_add(1, SeqCst);
            let ok = g.ok && me.fail.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_err();
            let g = GpuTiming { ok, ..g };
            if me.closed.load(SeqCst) { me.waiting.lock().push((g, then)) } else { then(g) }
        });
        h
    }
    /// The `i`th of those that wait arrives.
    fn let_in(&self, i: usize) {
        let (g, then) = self.waiting.lock().remove(i);
        then(g)
    }
    fn has(&self) -> usize {
        self.waiting.lock().len()
    }
}
fn rig(frames: i64) -> (Arc<Document>, Arc<Playback>, Arc<Hand>) {
    let doc = Arc::new(Document::new(project(frames)));
    let pb = Playback::new(doc.clone(), Arc::new(FrameServer::default()));
    let h = Hand::on(&pb);
    (doc, pb, h)
}
fn view() -> ViewSettings {
    ViewSettings { w: 64, h: 36, ..ViewSettings::default() }
}
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn frame(pb: &Arc<Playback>) -> Option<i64> {
    pb.current().map(|c| c.frame)
}
/// Nothing else is shown for a while.
#[track_caller]
fn stays(pb: &Arc<Playback>, f: Option<i64>) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(120) {
        assert_eq!(frame(pb), f);
        std::thread::sleep(Duration::from_millis(2));
    }
}
#[test]
fn the_old_picture_stays_until_the_next_is_drawn() {
    let _turn = TURN.lock();
    let (_, pb, h) = rig(500);
    let woken = Arc::new(AtomicU32::new(0));
    let w = woken.clone();
    pb.on_frame(move || drop(w.fetch_add(1, SeqCst)));
    h.closed.store(true, SeqCst);
    pb.set_view(view());
    until("the first is drawn", || h.has() == 1);
    stays(&pb, None);
    assert_eq!(woken.load(SeqCst), 0, "nobody is told of what is not there");
    h.let_in(0);
    assert_eq!((frame(&pb), woken.load(SeqCst)), (Some(0), 1));
    pb.seek(R.from_frame(10), false);
    until("the next is drawn", || h.has() == 1);
    stays(&pb, Some(0));
    h.let_in(0);
    assert_eq!((frame(&pb), woken.load(SeqCst)), (Some(10), 2));
    assert_eq!(pb.stats().errors, 0);
}
#[test]
fn what_arrives_late_never_replaces_what_is_shown() {
    let _turn = TURN.lock();
    let (doc, pb, h) = rig(500);
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    h.closed.store(true, SeqCst);
    for (n, f) in [10, 20].into_iter().enumerate() {
        pb.seek(R.from_frame(f), false);
        until("drawn", || h.has() == n + 1);
    }
    // the later one first
    h.let_in(1);
    assert_eq!(frame(&pb), Some(20));
    h.let_in(0);
    stays(&pb, Some(20));
    // another project is opened while one is on its way
    pb.seek(R.from_frame(30), false);
    until("drawn", || h.has() == 1);
    let mut p = Project::default();
    p.next_id = 1000;
    let new = p.add_sequence(Sequence { rate: R, width: 64, height: 36, ..Default::default() });
    doc.reset(p);
    assert!(pb.current().is_none());
    h.let_in(0);
    stays(&pb, None);
    h.closed.store(false, SeqCst);
    until("the new one", || {
        while h.has() > 0 {
            h.let_in(0)
        }
        pb.current().is_some_and(|c| c.seq == new)
    });
    assert_eq!(pb.stats().errors, 0);
}
#[test]
fn a_picture_that_failed_is_not_shown_said_once_and_tried_again() {
    let _turn = TURN.lock();
    let (_, pb, h) = rig(500);
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    assert!(pb.error().is_none());
    // one error: the same again, in its size; it is counted and logged, and no banner comes and goes
    h.fail.store(1, SeqCst);
    pb.seek(R.from_frame(10), false);
    until("counted", || pb.stats().errors == 1);
    assert_eq!(frame(&pb), Some(0), "the last good one stays");
    let t = Instant::now();
    until("drawn again", || {
        assert!(pb.error().is_none());
        frame(&pb) == Some(10)
    });
    assert!(t.elapsed() > Duration::from_millis(100), "not at once");
    assert_eq!(pb.current().unwrap().tex.width(), 64);
    // two errors in a row: said, and half the size
    h.fail.store(2, SeqCst);
    pb.seek(R.from_frame(20), false);
    until("said", || pb.error().is_some());
    assert_eq!(frame(&pb), Some(10));
    until("drawn smaller", || frame(&pb) == Some(20));
    assert!(pb.error().is_none());
    let c = pb.current().unwrap();
    assert_eq!((c.tex.width(), c.tex.height(), pb.stats().errors), (32, 18, 3));
    // what is wanted meanwhile is not held up for long by the waiting
    h.fail.store(1, SeqCst);
    pb.seek(R.from_frame(30), false);
    until("failed", || pb.stats().errors == 4);
    let t = Instant::now();
    let mut f = 31;
    while frame(&pb).is_none_or(|x| x < 31) {
        pb.seek(R.from_frame(f), false);
        f += 1;
        std::thread::sleep(Duration::from_millis(10));
        assert!(t.elapsed() < Duration::from_secs(20), "nothing while it is dragged");
    }
    // always: tried less and less often
    until("rest", || frame(&pb) == Some(f - 1));
    h.fail.store(u32::MAX, SeqCst);
    let (n, shown) = (pb.stats().errors, frame(&pb));
    pb.seek(R.from_frame(100), false);
    std::thread::sleep(Duration::from_millis(2500));
    let tries = pb.stats().errors - n;
    assert!((2..=6).contains(&tries), "{tries}");
    assert_eq!(frame(&pb), shown);
    assert!(pb.error().is_some_and(|e| e.contains("GPU")));
    h.fail.store(0, SeqCst);
    until("it is back", || frame(&pb) == Some(100) && pb.error().is_none());
}
/// A command buffer that really cannot be run: a picture larger than the GPU can draw.
#[test]
fn a_picture_that_is_too_large_is_drawn_smaller() {
    let _turn = TURN.lock();
    let (_, pb, _) = rig(500);
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    let first = pb.current().unwrap().serial;
    pb.set_view(ViewSettings { w: 20_000, ..view() });
    until("said", || pb.error().is_some());
    assert_eq!(pb.current().unwrap().serial, first, "the last good one stays");
    until("smaller", || pb.current().is_some_and(|c| c.serial != first));
    let c = pb.current().unwrap();
    assert_eq!((c.tex.width(), c.tex.failure(), pb.error()), (10_000, None, None));
    assert_eq!(pb.stats().errors, 2);
}
/// While the GPU is behind, the newest state is drawn when it has room, not every one in between.
#[test]
fn stills_do_not_pile_up() {
    let _turn = TURN.lock();
    let (_, pb, h) = rig(500);
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    h.closed.store(true, SeqCst);
    for f in 10..60 {
        pb.seek(R.from_frame(f), false);
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!((1..=3).contains(&h.has()), "{} at once", h.has());
    let n = h.ended.load(SeqCst);
    while frame(&pb) != Some(59) {
        until("the newest", || h.has() > 0);
        h.let_in(0);
    }
    assert!(h.ended.load(SeqCst) - n <= 3, "{} more than were wanted", h.ended.load(SeqCst) - n);
}
/// Everything fails for a while: playing is not stuck behind it.
#[test]
fn playing_goes_on_after_many_errors() {
    let _turn = TURN.lock();
    let (_, pb, h) = rig(5000);
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    pb.play(1.0);
    until("it plays", || frame(&pb) > Some(3));
    h.fail.store(u32::MAX, SeqCst);
    let (last, n) = (frame(&pb), h.ended.load(SeqCst));
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        pb.current();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(frame(&pb) <= last.map(|f| f + 8), "only what had been drawn before");
    let tries = h.ended.load(SeqCst) - n;
    assert!(tries < 20, "{tries} drawings in 1.5 s although all fail");
    assert!(pb.is_playing() && pb.error().is_some());
    h.fail.store(0, SeqCst);
    until("it goes on", || frame(&pb) > last.map(|f| f + 30));
    assert!(pb.error().is_none());
}
/// Playing: shown are only pictures that were drawn well, in order, whatever the others do.
#[test]
fn playing_shows_only_what_was_drawn() {
    let _turn = TURN.lock();
    let (_, pb, h) = rig(5000);
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    // every third drawing fails; drawings end in the order of their numbers
    let bad = Arc::new(Mutex::new(vec![]));
    let (n, next) = (bad.clone(), std::sync::atomic::AtomicU64::new(pb.current().unwrap().serial + 1));
    drop(h);
    pb.set_arrival(move |g, then| {
        let serial = next.fetch_add(1, SeqCst);
        let ok = serial % 3 != 2;
        if !ok {
            n.lock().push(serial)
        }
        then(GpuTiming { ok, ..g })
    });
    pb.play(1.0);
    let (t, mut last, mut seen) = (Instant::now(), 0, vec![]);
    while t.elapsed() < Duration::from_millis(1500) {
        if let Some(c) = pb.current() {
            assert!(c.serial >= last, "back to an older one");
            assert!(!bad.lock().contains(&c.serial), "{} failed and is shown", c.serial);
            if c.serial != last {
                seen.push(c.frame);
            }
            last = c.serial;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    pb.pause();
    let failed = bad.lock().len() as u64;
    assert!(failed >= 3 && pb.stats().errors + 1 >= failed, "{failed} {}", pb.stats().errors);
    assert!(seen.len() >= 10 && seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
}
/// While a picture that is due is only being drawn the last one stays; when a later one is there first, that one is shown, and the late one never.
#[test]
fn playing_goes_past_a_picture_that_is_late() {
    let _turn = TURN.lock();
    let (_, pb, h) = rig(5000);
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    h.closed.store(true, SeqCst);
    pb.play(1.0);
    until("three are being drawn", || h.has() == 3);
    let before = frame(&pb);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(frame(&pb), before, "their time has come, they have not");
    // the second and the third
    h.let_in(1);
    let a = frame(&pb);
    assert!(a > before, "{a:?}");
    h.let_in(1);
    let b = frame(&pb);
    assert!(b > a, "{b:?}");
    // the first, too late
    let serial = pb.current().unwrap().serial;
    let w = h.waiting.lock().remove(0);
    (w.1)(w.0);
    assert!(pb.current().unwrap().serial >= serial && frame(&pb) >= b);
    h.closed.store(false, SeqCst);
    while h.has() > 0 {
        h.let_in(0)
    }
    until("it goes on", || frame(&pb) > b.map(|f| f + 3));
    assert_eq!(pb.stats().errors, 0);
}
/// A title is drawn by commands of its own: when they fail, so has the picture that shows it.
#[test]
fn a_picture_whose_title_failed_is_not_shown() {
    let _turn = TURN.lock();
    let mut p = project(500);
    let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, start: R.from_frame(50), dur: R.from_frame(100), ..Default::default() };
    t.gen_params.set_text("text", "Failed first");
    let track = Track { id: p.new_id(), clips: vec![Arc::new(t)], ..Default::default() };
    let q = p.active_sequence;
    Arc::make_mut(p.sequences.get_mut(&q).unwrap()).video.push(Arc::new(track));
    let pb = Playback::new(Arc::new(Document::new(p)), Arc::new(FrameServer::default()));
    pb.set_view(view());
    until("the first", || frame(&pb) == Some(0));
    fault::arm("gpu.title", 1);
    pb.seek(R.from_frame(70), false);
    until("counted", || pb.stats().errors == 1);
    assert_eq!((frame(&pb), fault::left("gpu.title")), (Some(0), 0));
    until("drawn again", || frame(&pb) == Some(70));
    assert!(pb.error().is_none());
}
/// Renders wait for what they write: a picture that failed, or whose title did, is never written. What failed once is drawn again (a GPU that somebody else brought to a
/// halt fails what others have under way, once), and then the render has the same bytes as one without it; what fails again ends the render with the reason.
#[test]
fn a_render_does_not_write_a_picture_that_failed() {
    let _turn = TURN.lock();
    let dir = std::env::temp_dir().join(format!("pn-gpu-errors-{}", std::process::id()));
    let mut right: Vec<Vec<u8>> = vec![];
    // the title, the picture itself, and what is read of it; how often
    let all = [("", 0), ("gpu.title", 1), ("gpu.export", 1), ("gpu.readback", 1), ("gpu.title", 1000), ("gpu.export", 1000), ("gpu.readback", 1000)];
    for (k, (what, times)) in all.into_iter().enumerate() {
        let mut p = project(6);
        // (the same in every render; a title that was drawn is kept, so that each has another name for what is not seen)
        let mut t = Clip { id: p.new_id(), name: format!("{k}"), kind: ClipKind::Title, dur: R.from_frame(6), ..Default::default() };
        t.gen_params.set_text("text", "Render");
        let track = Track { id: p.new_id(), clips: vec![Arc::new(t)], ..Default::default() };
        let q = p.active_sequence;
        Arc::make_mut(p.sequences.get_mut(&q).unwrap()).video.push(Arc::new(track));
        let e = pn_engine::Engine::with(Document::new(p));
        pn_render::titles::purge();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        use pn_engine::export::*;
        let set = ExportSettings { kind: Kind::ImageSequence, image_format: pn_media::ImageFormat::Png8, width: 64, height: 0, audio: pn_media::AudioCodec::None, ..Default::default() };
        if !what.is_empty() {
            fault::arm(what, times);
        }
        let id = e.exporter.add(0, &dir.join("f.png").to_string_lossy(), set, None).unwrap();
        let st = e.exporter.wait(id, Duration::from_secs(60)).unwrap();
        let left = fault::left(what);
        fault::arm(what, 0);
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|x| x == "png")).collect();
        files.sort();
        let bytes: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(f).unwrap()).collect();
        match times {
            0 => {
                assert_eq!((st.state, bytes.len()), (JobState::Done, 6), "{}", st.error);
                right = bytes
            }
            1 => {
                assert_eq!(left, 0, "{what} is on the way");
                assert_eq!(st.state, JobState::Done, "{what}: {}", st.error);
                assert!(bytes == right, "{what}: another picture than without the failure");
            }
            _ => {
                assert!(left < 1000, "{what} is on the way");
                assert!(st.state == JobState::Failed && st.error.contains("GPU"), "{what}: {:?} {}", st.state, st.error);
                assert!(bytes.iter().all(|b| right.contains(b)), "{what}: a picture that failed was written");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
