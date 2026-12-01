//! What the player says of itself is what was seen: with a clock and a source in the hand of the test, frames are lost on purpose in every way there
//! is, and each is counted. Counts, not times: nothing here depends on how fast the machine is.
use crate::frames::FrameServer;
use crate::playback::*;
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::GpuTiming;
use pn_media::*;
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(24, 1);
const FRAMES: i64 = 400;
/// The grey of the picture of frame `i` (8 bit), never the one of the frame before it.
fn grey(i: i64) -> u8 {
    (20 + (i * 37) % 200) as u8
}
#[derive(Default)]
struct Hand {
    t: Mutex<Time>,
    on: AtomicBool,
}
impl MasterClock for Hand {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, _: f64) {
        *self.t.lock() = t;
        self.on.store(true, SeqCst)
    }
    fn stop(&self) {
        self.on.store(false, SeqCst)
    }
    fn seek(&self, t: Time) {
        *self.t.lock() = t
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        self.on.load(SeqCst).then(|| *self.t.lock())
    }
    fn project_changed(&self, _: &ProjectRef) {}
}
/// A file whose frames are plain greys, and which can be slow.
struct Source {
    info: VideoStream,
    made: Mutex<HashMap<i64, FrameRef>>,
    /// Frames from here on are late: not there in time.
    late_from: AtomicI64,
    late_to: AtomicI64,
    /// This frame is not given out until it is another one (0: none), and whether somebody waits for it.
    held: AtomicI64,
    waits: AtomicBool,
}
impl Source {
    fn frame(&self, i: i64) -> FrameRef {
        self.made
            .lock()
            .entry(i)
            .or_insert_with(|| {
                let mut pb = PixelBuffer::new(64, 36, pn_gpu::fourcc(b"BGRA")).unwrap();
                pb.map_write(0, |b, _| b.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[grey(i), grey(i), grey(i), 255]))).unwrap();
                let pb = pb.freeze();
                let planes = vec![pb.texture(0, pn_gpu::Fmt::BGRA8Unorm).unwrap()];
                let color = FrameColor { matrix: 0, full_range: true, siting: 1, ..Default::default() };
                Arc::new(VideoFrame {
                    pb,
                    index: i,
                    pts: R.from_frame(i),
                    dur: R.frame_dur(),
                    crop: [0.0, 0.0, 64.0, 36.0],
                    layout: Layout::Rgba,
                    color,
                    planes,
                    concealed: false,
                })
            })
            .clone()
    }
}
impl VideoSource for Source {
    fn info(&self) -> &VideoStream {
        &self.info
    }
    fn frame_count(&self) -> i64 {
        FRAMES
    }
    fn frame_at(&self, t: Time) -> i64 {
        R.to_frame(t).clamp(0, FRAMES - 1)
    }
    fn frame_pts(&self, i: i64) -> Time {
        R.from_frame(i)
    }
    fn try_get(&self, _: i64) -> Option<FrameRef> {
        None
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        if (self.late_from.load(SeqCst)..self.late_to.load(SeqCst)).contains(&i) {
            return Err(MediaError::new(Fault::Late, "no answer in time").into());
        }
        while i > 0 && self.held.load(SeqCst) == i {
            self.waits.store(true, SeqCst);
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(self.frame(i))
    }
    fn request(&self, i: i64, _: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        done(self.get(i))
    }
    fn hint(&self, _: u64, _: i64, _: i32, _: u32, _: u32) {}
    fn is_hardware(&self) -> bool {
        false
    }
}
/// How drawings end is in the hand of the test: they wait here while it is closed.
#[derive(Default)]
struct Gate {
    closed: AtomicBool,
    /// Drawings that have ended.
    ended: AtomicU64,
    #[allow(clippy::type_complexity)]
    waiting: Mutex<Vec<(GpuTiming, Box<dyn FnOnce(GpuTiming) + Send>)>>,
}
impl Gate {
    fn open(&self) {
        self.closed.store(false, SeqCst);
        let v = std::mem::take(&mut *self.waiting.lock());
        v.into_iter().for_each(|(g, then)| self.end(g, then))
    }
    fn end(&self, g: GpuTiming, then: Box<dyn FnOnce(GpuTiming) + Send>) {
        then(g);
        self.ended.fetch_add(1, SeqCst);
    }
    fn has(&self) -> usize {
        self.waiting.lock().len()
    }
    /// The one that has waited longest ends.
    fn let_in(&self) {
        let (g, then) = self.waiting.lock().remove(0);
        self.end(g, then)
    }
}
struct Rig {
    doc: Arc<Document>,
    pb: Arc<Playback>,
    hand: Arc<Hand>,
    src: Arc<Source>,
    gate: Arc<Gate>,
}
fn rig() -> Rig {
    let info = VideoStream {
        width: 64,
        height: 36,
        coded_w: 64,
        coded_h: 36,
        par: 1.0,
        rate: R,
        frames: FRAMES,
        duration: R.from_frame(FRAMES),
        bit_depth: 8,
        ..Default::default()
    };
    let src = Arc::new(Source { info: info.clone(), made: Default::default(), late_from: 0.into(), late_to: 0.into(), held: 0.into(), waits: false.into() });
    let fs = Arc::new(FrameServer::default());
    fs.put("/greys", src.clone());
    let mut p = Project::default();
    let media = p.new_id();
    let mut m = MediaItem { id: media, path: "/greys".into(), ..Default::default() };
    m.info.video = vec![info];
    m.info.duration = R.from_frame(FRAMES);
    p.media.insert(media, Arc::new(m));
    let c = Clip { id: p.new_id(), media, dur: R.from_frame(FRAMES), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    let doc = Arc::new(Document::new(p));
    let pb = Playback::new(doc.clone(), fs);
    let (hand, gate) = (Arc::new(Hand::default()), Arc::new(Gate::default()));
    pb.set_clock(hand.clone());
    let g = gate.clone();
    pb.set_arrival(move |t, then| if g.closed.load(SeqCst) { g.waiting.lock().push((t, then)) } else { g.end(t, then) });
    pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
    // a busy machine may keep the test from asking for long
    pb.set_away(Duration::from_secs(3600));
    Rig { doc, pb, hand, src, gate }
}
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
impl Rig {
    fn turn(&self, f: i64) {
        *self.hand.t.lock() = R.from_frame(f) + R.frame_dur() / 2
    }
    #[track_caller]
    fn shows(&self, f: i64) {
        until(&format!("frame {f}"), || self.pb.current().is_some_and(|c| c.frame == f))
    }
    /// From rest at frame 0, with pictures waiting.
    #[track_caller]
    fn play(&self) {
        self.shows(0);
        until("the first is drawn", || self.gate.ended.load(SeqCst) >= self.pb.stats().rendered);
        self.gate.ended.store(0, SeqCst);
        self.pb.reset_stats();
        self.pb.play(1.0);
        self.shows(0);
        self.ready()
    }
    #[track_caller]
    fn ready(&self) {
        // all there is room for, and drawn
        until("pictures ahead", || {
            let s = self.pb.stats();
            s.ahead >= 5 && s.rendered == self.gate.ended.load(SeqCst)
        })
    }
    /// The clock goes on frame by frame, and each is there in time.
    #[track_caller]
    fn on_time(&self, frames: std::ops::RangeInclusive<i64>) {
        for f in frames {
            self.ready();
            self.turn(f);
            self.shows(f);
        }
    }
    /// Shown, dropped.
    fn counts(&self) -> (u64, u64) {
        let s = self.pb.stats();
        (s.shown, s.dropped)
    }
}
#[test]
fn pictures_on_time_are_all_shown() {
    let r = rig();
    r.play();
    r.on_time(1..=40);
    assert_eq!(r.counts(), (40, 0));
    r.pb.pause();
}
/// Drawn, but not shown because their time had passed.
#[test]
fn pictures_that_are_drawn_too_late_are_counted() {
    let r = rig();
    r.play();
    r.on_time(1..=3);
    // 4, 5 and 6 wait; the display asks again when 6 is due
    r.ready();
    r.turn(6);
    r.shows(6);
    assert_eq!(r.counts(), (4, 2), "1, 2, 3 and 6 were shown, 4 and 5 not");
    r.on_time(7..=10);
    assert_eq!(r.counts(), (8, 2));
    r.pb.pause();
}
/// Never drawn: the player is behind and goes on from the playhead. They are counted while it happens, and once.
#[test]
fn pictures_that_were_never_drawn_are_counted() {
    let r = rig();
    r.play();
    r.on_time(1..=3);
    r.gate.closed.store(true, SeqCst);
    // those that were drawn before are used up, then the GPU finishes nothing while the clock runs over 100 frames
    until("the GPU is busy", || {
        r.turn(8);
        r.pb.current();
        r.gate.has() == 3
    });
    for f in 9..=108 {
        r.turn(f);
        r.pb.current();
    }
    let before = r.pb.current().unwrap().frame;
    assert!(before <= 8, "{before} is shown although nothing was finished");
    let (shown, dropped) = r.counts();
    assert_eq!(shown + dropped, 107, "each of 1 to 107 is over, 108 may still come");
    r.gate.open();
    until("it goes on", || r.pb.current().is_some_and(|c| c.frame >= 108));
    let now = r.pb.current().unwrap().frame;
    let (shown, dropped) = r.counts();
    assert_eq!(shown + dropped, now as u64, "each of 1 to {now} is accounted for");
    assert!(dropped >= 95, "{dropped} dropped");
    r.on_time(now + 1..=now + 5);
    assert_eq!(r.counts(), (shown + 5, dropped), "and no more");
    r.pb.pause();
}
/// An edit cuts the queue behind the next two pictures. One that was being made at that moment does not stand behind the gap: what was cut is made
/// again, and every frame is seen.
#[test]
fn an_edit_while_a_picture_is_made_loses_none() {
    let r = rig();
    r.play();
    // 1 to 5 wait; with 1 and 2 used up the player makes 6 and 7, and 7 does not come yet
    r.src.held.store(7, SeqCst);
    r.on_time(1..=1);
    r.turn(2);
    r.shows(2);
    until("7 is being made", || r.src.waits.load(SeqCst));
    assert_eq!(r.pb.stats().ahead, 4, "3 to 6 wait");
    r.doc
        .edit("another name", "", |p| {
            p.name = "another name".into();
            Ok(())
        })
        .unwrap();
    assert_eq!(r.pb.stats().ahead, 2, "3 and 4 are left");
    r.src.held.store(0, SeqCst);
    for f in 3..=20 {
        // pictures wait and are drawn: the one that is due is there
        r.ready();
        r.turn(f);
        assert_eq!(r.pb.current().unwrap().frame, f);
    }
    assert_eq!(r.counts(), (20, 0));
    r.pb.pause();
}
/// A timeline that cannot be drawn in time: a picture is finished in every third frame. Two of three are dropped, none of them was ever drawn.
#[test]
fn an_overloaded_timeline_says_what_it_loses() {
    let r = rig();
    r.play();
    r.on_time(1..=3);
    let from = r.counts();
    r.gate.closed.store(true, SeqCst);
    let (mut seen, mut last) = (vec![], 3);
    for f in 4..=303 {
        r.turn(f);
        let mut look = || {
            let now = r.pb.current().unwrap().frame;
            if *seen.last().unwrap_or(&3) != now {
                seen.push(now)
            }
        };
        look();
        if f % 3 == 0 {
            until("a drawing", || r.gate.has() > 0);
            r.gate.let_in();
        }
        look();
        last = f;
    }
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "the picture goes back: {seen:?}");
    let (shown, dropped) = (r.counts().0 - from.0, r.counts().1 - from.1);
    assert_eq!(shown, seen.len() as u64, "what is said to be shown is what was seen");
    let end = *seen.last().unwrap();
    // what is due after the last picture: over, but for the frame of this moment
    assert_eq!(shown + dropped, (end - 3) as u64 + (last - end - 1).max(0) as u64);
    assert!((90..=110).contains(&shown) && dropped >= 180, "{shown} shown, {dropped} dropped of 300");
    r.gate.open();
    r.pb.pause();
}
/// The source does not answer in time: the picture before stands in. That is no new picture, and the frame rate does not count it.
#[test]
fn pictures_whose_source_is_late_are_counted() {
    let r = rig();
    (r.src.late_from.store(11, SeqCst), r.src.late_to.store(19, SeqCst));
    r.play();
    r.on_time(1..=10);
    assert_eq!(r.counts(), (10, 0));
    r.on_time(11..=18);
    assert!(!r.pb.current().unwrap().complete, "the picture of frame 10 stands in");
    assert_eq!(r.counts(), (10, 8), "eight that were late, none that is called shown");
    r.on_time(19..=25);
    assert_eq!(r.counts(), (17, 8));
    r.pb.pause();
}
/// Twice the speed and backwards: every second frame is due.
#[test]
fn what_is_due_depends_on_the_speed() {
    let r = rig();
    r.shows(0);
    r.pb.seek(R.from_frame(200), false);
    r.shows(200);
    until("it is drawn", || r.gate.ended.load(SeqCst) >= r.pb.stats().rendered);
    r.gate.ended.store(0, SeqCst);
    r.pb.reset_stats();
    r.pb.play(-2.0);
    for f in [198, 196, 194] {
        r.ready();
        r.turn(f);
        r.shows(f);
    }
    assert_eq!(r.counts(), (3, 0));
    // 192 and 190 are left out
    r.ready();
    r.turn(188);
    r.shows(188);
    assert_eq!(r.counts(), (4, 2));
    r.pb.pause();
}
/// What a seek takes is no loss, and what happens after the end is none.
#[test]
fn a_seek_and_the_end_drop_nothing() {
    let r = rig();
    r.play();
    r.on_time(1..=5);
    r.pb.seek(R.from_frame(FRAMES - 12), false);
    r.shows(FRAMES - 12);
    r.on_time(FRAMES - 11..=FRAMES - 6);
    for f in FRAMES - 5..FRAMES {
        r.turn(f);
        r.shows(f);
    }
    assert_eq!(r.counts().1, 0);
    // the clock runs on; the player stops at its last frame
    for f in FRAMES..FRAMES + 40 {
        r.turn(f);
        r.pb.current();
    }
    until("it stops", || !r.pb.is_playing());
    assert_eq!(r.counts().1, 0);
}
