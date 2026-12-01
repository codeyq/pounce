//! play-frame-cache: the second pass of a loop decodes nothing, counted. In a process of its own: decodes are counted for the process. Nothing is
//! encoded; the footage is a long-GOP clip of the kit, and decoded frames have hardly any room, so that only kept pictures can save decoding.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::Engine;
use pn_engine::cache::*;
use pn_engine::playback::*;
use pn_media::cache as decoded;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
const LOOP: std::ops::Range<i64> = 60..96;
fn at(f: i64) -> Time {
    R.from_frame(f)
}
#[derive(Default)]
struct Hand(Mutex<(Time, bool)>);
impl MasterClock for Hand {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, _: f64) {
        *self.0.lock() = (t, true);
    }
    fn stop(&self) {
        self.0.lock().1 = false;
    }
    fn seek(&self, t: Time) {
        self.0.lock().0 = t;
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        let g = self.0.lock();
        g.1.then_some(g.0)
    }
    fn project_changed(&self, _: &ProjectRef) {}
}
/// What is waited for happens; only a test that hangs ends by time.
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(120), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn footage() -> Option<PathBuf> {
    let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-25.mp4");
    f.is_file().then_some(f)
}
fn engine(f: &std::path::Path, cut: bool) -> Arc<Engine> {
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let mut m = pn_engine::import::item(f).unwrap();
    m.id = p.new_id();
    let media = m.id;
    p.media.insert(media, Arc::new(m));
    // without a cut the start of the loop belongs to the clip that plays at its end; with one it is another clip that begins
    let at_cut = LOOP.start + 18;
    let mut clips = vec![Arc::new(Clip { id: p.new_id(), media, dur: at(if cut { at_cut } else { 200 }), ..Default::default() })];
    if cut {
        let b = Clip { id: p.new_id(), media, start: at(at_cut), src_in: at(at_cut + 40), dur: at(80), ..Default::default() };
        clips.push(Arc::new(b));
    }
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: R, width: 320, height: 180, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.background.pretend(Some((0, false, false)));
    // memory alone: nothing is rendered ahead, nothing on disk
    e.cache.pretend(|s| *s = Settings { mode: Mode::Off, ..Default::default() });
    e
}
/// One test: decodes are counted for the process.
#[test]
fn the_second_pass_of_a_loop_decodes_nothing() {
    let Some(f) = footage() else {
        eprintln!("no footage: media/kit/Patterns/counter-25.mp4");
        return;
    };
    // about six frames of it
    decoded::set_budget(6 * 1920 * 1080 * 3 / 2);
    for cut in [false, true] {
        loops(&f, cut)
    }
}
fn loops(f: &std::path::Path, cut: bool) {
    let e = engine(f, cut);
    let hand = Arc::new(Hand::default());
    let pb = &e.playback;
    pb.set_clock(hand.clone());
    pb.set_view(ViewSettings { w: 320, h: 180, ..ViewSettings::default() });
    let (p, s) = (e.project(), e.active().unwrap());
    until("the files have rested", || {
        pn_render::Plan::build(&p, &s, at(LOOP.start), &pn_render::RenderOpts::new(64, 36)).identity().is_ok_and(|i| i.rested)
    });
    pb.play_range(at(LOOP.start), at(LOOP.end), 1.0);
    pb.set_loop(true);
    let show = |f: i64| -> Arc<ViewerFrame> {
        hand.0.lock().0 = at(f) + R.frame_dur() / 2;
        let mut got = None;
        until(&format!("frame {f} is shown"), || {
            got = pb.current().filter(|x| x.frame == f && x.complete);
            got.is_some()
        });
        got.unwrap()
    };
    let n = (LOOP.end - LOOP.start) as usize;
    let before = decoded::stats().decoded;
    // the first pass: a frame is done with when its picture is kept
    for (i, f) in LOOP.enumerate() {
        show(f);
        until(&format!("picture {f} is kept"), || e.cache.ram.len() > i);
    }
    until("all are kept", || e.cache.ram.len() >= n);
    let first = decoded::stats().decoded - before;
    assert!(first >= n as u64, "{first} frames were decoded for {n}: the first pass has to decode them");
    // the second, and a third, from the first frame to the last
    let passes: Vec<(u64, usize, u64)> = (0..2)
        .map(|_| {
            // nothing decoded is left over: whatever is announced has to be decoded, and is counted
            decoded::clear();
            let (d, drawn) = (decoded::stats().decoded, pb.stats().rendered);
            let kept = LOOP.filter(|f| show(*f).kept == Some(From::Memory)).count();
            (decoded::stats().decoded - d, kept, pb.stats().rendered - drawn)
        })
        .collect();
    eprintln!("cut {cut}: pass one decoded {first} for {n} frames; passes two and three (decoded, from memory, drawn): {passes:?}");
    assert_eq!(passes, [(0, n, 0), (0, n, 0)], "cut {cut}: (decoded, from memory, drawn) of the passes two and three");
    e.shutdown(false);
}
