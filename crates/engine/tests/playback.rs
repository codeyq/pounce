//! Transport of `Playback` with a clock that the test turns by hand: ranges, seamless loops, jumps while playing, skimming, positions between
//! frames. Nothing here depends on how fast the machine is.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::frames::FrameServer;
use pn_engine::playback::*;
use pn_model::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(24, 1);
fn at(f: i64) -> Time {
    R.from_frame(f)
}
/// Middle of a frame.
fn mid(f: i64) -> Time {
    at(f) + R.frame_dur() / 2
}
#[derive(Default)]
struct Hand {
    t: Mutex<Time>,
    on: Mutex<bool>,
    looped: Mutex<Option<(Time, Time)>>,
    starts: AtomicU32,
    seeks: AtomicU32,
    stops: AtomicU32,
    rested: Mutex<Vec<(Time, f64)>>,
}
impl MasterClock for Hand {
    fn rested(&self, _: &ProjectRef, _: &SequenceRef, t: Time, speed: f64, _: &(dyn Fn(&std::path::Path) -> bool + Sync)) {
        self.rested.lock().push((t, speed))
    }
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, _: f64) {
        *self.t.lock() = t;
        *self.on.lock() = true;
        self.starts.fetch_add(1, SeqCst);
    }
    fn stop(&self) {
        *self.on.lock() = false;
        self.stops.fetch_add(1, SeqCst);
    }
    fn seek(&self, t: Time) {
        *self.t.lock() = t;
        self.seeks.fetch_add(1, SeqCst);
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        self.on.lock().then(|| *self.t.lock())
    }
    fn project_changed(&self, _: &ProjectRef) {}
    fn set_loop(&self, r: Option<(Time, Time)>) {
        *self.looped.lock() = r;
    }
}
/// 100 frames of a generator; in 10, out 16.
fn rig(marks: bool) -> (Arc<Document>, Arc<Playback>, Arc<Hand>) {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: at(100), name: "g".into(), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let s = Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], mark_in: marks.then(|| at(10)), mark_out: marks.then(|| at(16)), ..Default::default() };
    p.add_sequence(s);
    let doc = Arc::new(Document::new(p));
    let pb = Playback::new(doc.clone(), Arc::new(FrameServer::default()));
    let hand = Arc::new(Hand::default());
    pb.set_clock(hand.clone());
    pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
    (doc, pb, hand)
}
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[track_caller]
fn shows(pb: &Arc<Playback>, f: i64) {
    let mut last = None;
    let t = Instant::now();
    loop {
        last = pb.current().map(|x| x.frame).or(last);
        if last == Some(f) {
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "frame {f} never came, showing {last:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}
/// Let the clock reach `f` and expect that frame, with the next ones waiting so that none is late.
#[track_caller]
fn tick(pb: &Arc<Playback>, hand: &Hand, f: i64) {
    until("frames ahead", || pb.stats().ahead >= 2);
    *hand.t.lock() = mid(f);
    shows(pb, f);
}

#[test]
fn a_loop_wraps_without_a_jump() {
    let (_, pb, hand) = rig(true);
    pb.set_loop(true);
    pb.seek(at(12), false);
    shows(&pb, 12);
    pb.play(1.0);
    assert_eq!(*hand.looped.lock(), Some((at(10), at(16))));
    for f in [12, 13, 14, 15, 10, 11, 12, 13, 14, 15, 10, 11, 12] {
        tick(&pb, &hand, f);
    }
    assert_eq!(pb.stats().dropped, 0);
    assert_eq!((hand.starts.load(SeqCst), hand.seeks.load(SeqCst)), (1, 0), "no restart of the sound at the loop's end");
    pb.pause();
    assert_eq!(pb.position(), at(12));
}
/// Five loops: the playhead is seen on every frame of the range, in order, and the sound is never started again.
#[test]
fn five_loops_show_every_frame_in_order() {
    let (_, pb, hand) = rig(true);
    pb.set_loop(true);
    pb.seek(at(10), false);
    shows(&pb, 10);
    pb.play(1.0);
    let mut trace = vec![10];
    for n in 1..5 * 6 + 1 {
        let f = 10 + n % 6;
        tick(&pb, &hand, f);
        trace.push(R.to_frame(pb.position()));
    }
    assert_eq!(trace, (0..31).map(|n| 10 + n % 6).collect::<Vec<_>>());
    assert_eq!((pb.stats().dropped, hand.starts.load(SeqCst), hand.seeks.load(SeqCst)), (0, 1, 0));
}
/// While a loop runs the timeline is edited: it goes on with what is there now, and ends with the marks that are there now.
#[test]
fn a_loop_goes_on_while_the_timeline_is_edited() {
    let (doc, pb, hand) = rig(true);
    pb.set_loop(true);
    pb.seek(at(10), false);
    shows(&pb, 10);
    pb.play(1.0);
    for f in [11, 12] {
        tick(&pb, &hand, f);
    }
    let seq = doc.snapshot().active_sequence.max(doc.snapshot().sequences.keys().next().copied().unwrap_or(0));
    // what is played is changed: another colour from here on
    doc.edit("colour", "", |p| {
        let c = p.seq(seq).unwrap().video[0].clips[0].id;
        p.clip_mut(seq, c)?.video.set_f(schemas::clip_video(), "opacity", 50.0)
    })
    .unwrap();
    for f in [13, 14, 15, 10, 11] {
        tick(&pb, &hand, f);
    }
    assert!(pb.is_playing() && pb.state().looping);
    // the range gets shorter
    doc.edit("marks", "", |p| {
        p.seq_mut(seq)?.mark_out = Some(at(13));
        Ok(())
    })
    .unwrap();
    until("the new range", || *hand.looped.lock() == Some((at(10), at(13))));
    for f in [12, 10, 11, 12, 10] {
        tick(&pb, &hand, f);
    }
    assert!(pb.is_playing());
}
/// Where the parts of a move are chosen the clip lies as it does before it is moved, at any time of it; nothing of the project changes.
#[test]
fn the_whole_picture_of_a_clip_that_moves() {
    let mut p = Project::default();
    let still = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: at(100), name: "g".into(), ..Default::default() };
    let mut c = still.clone();
    let sc = schemas::clip_video();
    c.video.set_keys(sc, "position", vec![Keyframe::vec(at(0), [0.0; 4]), Keyframe::vec(at(99), [40.0, -20.0, 0.0, 0.0])]).unwrap();
    c.video.set_keys(sc, "zoom", vec![Keyframe::vec(at(0), [1.0, 1.0, 0.0, 0.0]), Keyframe::vec(at(99), [2.0, 2.0, 0.0, 0.0])]).unwrap();
    let t = Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c.clone())], ..Default::default() });
    let s = p.add_sequence(Sequence { rate: R, width: 128, height: 72, video: vec![t], ..Default::default() });
    p.active_sequence = s;
    let doc = Arc::new(Document::new(p.clone()));
    let pb = Playback::new(doc.clone(), Arc::new(FrameServer::default()));
    let before = doc.snapshot();
    let shown = |whole: Option<Id>| {
        pb.set_view(ViewSettings { w: 128, h: 72, quality: pn_render::Quality::High, whole, ..ViewSettings::default() });
        pb.seek(at(60), false);
        let t = Instant::now();
        loop {
            if let Some(f) = pb.current().filter(|f| f.frame == 60 && f.complete) {
                std::thread::sleep(Duration::from_millis(120));
                if pb.current().is_some_and(|g| g.serial == f.serial) {
                    return pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap().px;
                }
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{:?}", pb.error());
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let rendered = |c: &Clip| {
        let mut q = p.clone();
        q.seq_mut(s).unwrap().video = vec![Arc::new(Track { id: 1, clips: vec![Arc::new(c.clone())], ..Default::default() })];
        let q = Arc::new(q);
        let o = pn_render::RenderOpts { quality: pn_render::Quality::High, live: true, ..pn_render::RenderOpts::new(128, 72) };
        let plan = pn_render::Plan::build(&q, q.seq(s).unwrap(), at(60), &o);
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &|_: &pn_render::Need| None).unwrap().0.px
    };
    let off = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |i| (x[i] - y[i]).abs())).fold(0.0f32, f32::max);
    let (moved, whole) = (rendered(&c), rendered(&still));
    assert!(off(&moved, &whole) > 0.1, "the move is seen");
    assert!(off(&shown(None), &moved) < 2e-3);
    assert!(off(&shown(Some(c.id)), &whole) < 2e-3);
    // another clip's parts leave this one alone, and it comes back
    assert!(off(&shown(Some(987_654)), &moved) < 2e-3);
    assert!(off(&shown(None), &moved) < 2e-3);
    assert!(*doc.snapshot() == *before);
}
/// Without grades, without effects, without both: each is the picture that is rendered without them, and the other way round it is not.
#[test]
fn bypass_takes_away_grades_and_effects_separately() {
    let mut p = Project::default();
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: at(100), name: "g".into(), ..Default::default() };
    let mut n = Node { id: p.new_id(), ..Default::default() };
    n.params.set_f(schemas::node(), "exposure", -1.5).unwrap();
    c.grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
    c.fx = vec![Effect::new(p.new_id(), "gaussian_blur")];
    let plain = Clip { grade: None, fx: vec![], ..c.clone() };
    let track = |p: &mut Project, c: Clip| Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() });
    let t = track(&mut p, c.clone());
    let s = p.add_sequence(Sequence { rate: R, width: 128, height: 72, video: vec![t], ..Default::default() });
    p.active_sequence = s;
    let doc = Arc::new(Document::new(p.clone()));
    let pb = Playback::new(doc, Arc::new(FrameServer::default()));
    pb.set_view(ViewSettings { w: 128, h: 72, quality: pn_render::Quality::High, ..ViewSettings::default() });
    let shown = |grades: bool, fx: bool| {
        pb.set_bypass(grades, fx, false);
        pb.seek(at(3), false);
        let t = Instant::now();
        loop {
            if let Some(f) = pb.current().filter(|f| f.frame == 3 && f.complete) {
                std::thread::sleep(Duration::from_millis(120));
                if pb.current().is_some_and(|g| g.serial == f.serial) {
                    return pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap().px;
                }
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{:?}", pb.error());
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let rendered = |c: Clip| {
        let mut q = p.clone();
        q.seq_mut(s).unwrap().video = vec![Arc::new(Track { id: 1, clips: vec![Arc::new(c)], ..Default::default() })];
        let q = Arc::new(q);
        let o = pn_render::RenderOpts { quality: pn_render::Quality::High, live: true, ..pn_render::RenderOpts::new(128, 72) };
        let plan = pn_render::Plan::build(&q, q.seq(s).unwrap(), at(3), &o);
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &|_: &pn_render::Need| None).unwrap().0.px
    };
    let off = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |i| (x[i] - y[i]).abs())).fold(0.0f32, f32::max);
    let want = [rendered(c.clone()), rendered(Clip { grade: None, ..c.clone() }), rendered(Clip { fx: vec![], ..c.clone() }), rendered(plain)];
    let got = [shown(false, false), shown(true, false), shown(false, true), shown(true, true)];
    for (i, g) in got.iter().enumerate() {
        for (k, w) in want.iter().enumerate() {
            let d = off(g, w);
            assert!((d < 2e-3) == (i == k), "picture {i} against {k}: {d}");
        }
    }
    assert!(shown(false, false) == got[0], "and back");
}
/// The compositions that a clip has as effects are left out alone, its other effects and its grade stay; the bypass of effects takes both.
#[test]
fn bypass_takes_away_compositions_alone() {
    let mut p = Project::default();
    // a composition whose picture is a plane, half over what comes in
    let comp = edit::new_comp(&mut p, "C");
    let plane = edit::add_comp_node(&mut p, comp, &edit::NewNode { kind: "color".into(), ..Default::default() }).unwrap();
    edit::connect_comp_nodes(&mut p, comp, plane, 0, 0).unwrap();
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: at(100), name: "g".into(), ..Default::default() };
    c.fx = vec![Effect::new(p.new_id(), "gaussian_blur"), Effect { comp, ..Effect::new(p.new_id(), "comp") }];
    let t = Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c.clone())], ..Default::default() });
    let s = p.add_sequence(Sequence { rate: R, width: 128, height: 72, video: vec![t], ..Default::default() });
    p.active_sequence = s;
    let pb = Playback::new(Arc::new(Document::new(p.clone())), Arc::new(FrameServer::default()));
    pb.set_view(ViewSettings { w: 128, h: 72, quality: pn_render::Quality::High, ..ViewSettings::default() });
    let shown = |fx: bool, comps: bool| {
        pb.set_bypass(false, fx, comps);
        pb.seek(at(3), false);
        let t = Instant::now();
        loop {
            if let Some(f) = pb.current().filter(|f| f.frame == 3 && f.complete) {
                std::thread::sleep(Duration::from_millis(120));
                if pb.current().is_some_and(|g| g.serial == f.serial) {
                    return pn_render::output::read_image(&pn_gpu::gpu().main, &f.tex, &f.out_space).unwrap().px;
                }
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{:?}", pb.error());
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let rendered = |fx: Vec<Effect>| {
        let mut q = p.clone();
        q.seq_mut(s).unwrap().video = vec![Arc::new(Track { id: 1, clips: vec![Arc::new(Clip { fx, ..c.clone() })], ..Default::default() })];
        let q = Arc::new(q);
        let o = pn_render::RenderOpts { quality: pn_render::Quality::High, live: true, ..pn_render::RenderOpts::new(128, 72) };
        let plan = pn_render::Plan::build(&q, q.seq(s).unwrap(), at(3), &o);
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &|_: &pn_render::Need| None).unwrap().0.px
    };
    let off = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |i| (x[i] - y[i]).abs())).fold(0.0f32, f32::max);
    let want = [rendered(c.fx.clone()), rendered(c.fx[..1].to_vec()), rendered(vec![])];
    let got = [shown(false, false), shown(false, true), shown(true, false)];
    for (i, g) in got.iter().enumerate() {
        for (k, w) in want.iter().enumerate() {
            let d = off(g, w);
            assert!((d < 2e-3) == (i == k), "picture {i} against {k}: {d}");
        }
    }
    assert!(off(&shown(true, true), &want[2]) < 2e-3 && shown(false, false) == got[0], "and back");
}
/// Sound while stepping can be switched off; jumps are never heard.
#[test]
fn scrubbing_can_be_silent() {
    struct Heard(Mutex<Vec<Time>>);
    impl MasterClock for Heard {
        fn start(&self, _: &SequenceRef, _: &ProjectRef, _: Time, _: f64) {}
        fn stop(&self) {}
        fn seek(&self, _: Time) {}
        fn scrub(&self, _: &ProjectRef, _: &SequenceRef, t: Time) {
            self.0.lock().push(t)
        }
        fn position(&self) -> Option<Time> {
            None
        }
        fn project_changed(&self, _: &ProjectRef) {}
    }
    let (_, pb, _) = rig(false);
    let h = Arc::new(Heard(Mutex::new(vec![])));
    pb.set_clock(h.clone());
    pb.seek(at(20), false);
    for n in [1, 1, -1, 5] {
        pb.step_frames(n);
    }
    assert_eq!(*h.0.lock(), [at(21), at(22), at(21), at(26)]);
    assert!(pb.scrubs());
    pb.set_scrub(false);
    pb.step_frames(1);
    pb.seek_fine(at(40) + Time(5), true);
    assert_eq!(h.0.lock().len(), 4);
    assert_eq!(pb.position(), at(40) + Time(5));
    pb.set_scrub(true);
    pb.step_frames(1);
    assert_eq!(h.0.lock().len(), 5);
}
#[test]
fn a_loop_is_entered_from_before_and_not_left() {
    let (_, pb, hand) = rig(true);
    pb.set_loop(true);
    pb.seek(at(8), false);
    shows(&pb, 8);
    pb.play(1.0);
    for f in [8, 9, 10, 11, 12, 13, 14, 15, 10] {
        tick(&pb, &hand, f);
    }
    // behind the end: from the start of the loop
    pb.pause();
    pb.seek(at(40), false);
    pb.play(1.0);
    assert_eq!(*hand.t.lock(), at(10));
    pb.pause();
    // backwards
    pb.seek(at(11), false);
    shows(&pb, 11);
    pb.play(-1.0);
    for f in [11, 10, 15, 14, 13, 12, 11, 10, 15] {
        tick(&pb, &hand, f);
    }
}
#[test]
fn clocks_that_run_on_are_wrapped() {
    let (_, pb, hand) = rig(true);
    pb.set_loop(true);
    pb.seek(at(14), false);
    shows(&pb, 14);
    pb.play(1.0);
    until("frames ahead", || pb.stats().ahead >= 2);
    *hand.t.lock() = mid(16);
    assert_eq!(R.to_frame(pb.position()), 10);
    *hand.t.lock() = mid(16 + 6 + 3);
    assert_eq!(R.to_frame(pb.position()), 13);
    shows(&pb, 13);
}
#[test]
fn switching_the_loop_while_playing_goes_on_from_here() {
    let (doc, pb, hand) = rig(true);
    pb.seek(at(12), false);
    shows(&pb, 12);
    pb.play(1.0);
    assert_eq!(*hand.looped.lock(), None);
    tick(&pb, &hand, 13);
    pb.set_loop(true);
    until("the loop is taken up", || hand.looped.lock().is_some());
    until("the sound follows", || hand.starts.load(SeqCst) == 2);
    assert_eq!(*hand.t.lock(), mid(13), "the position does not change");
    tick(&pb, &hand, 14);
    // the marks move: the loop follows them
    doc.edit("marks", "", |p| {
        let id = p.active_sequence;
        p.seq_mut(id)?.mark_out = Some(at(20));
        Ok(())
    })
    .unwrap();
    until("the longer loop", || *hand.looped.lock() == Some((at(10), at(20))));
    for f in [15, 16, 17, 18, 19, 10] {
        tick(&pb, &hand, f);
    }
    pb.set_loop(false);
    until("no loop", || hand.looped.lock().is_none());
    tick(&pb, &hand, 11);
    for f in 12..22 {
        tick(&pb, &hand, f);
    }
}
#[test]
fn a_range_stops_on_its_last_frame() {
    let (_, pb, hand) = rig(false);
    pb.seek(at(3), false);
    pb.play_range(at(20), at(25), 1.0);
    assert_eq!(pb.range(), Some((at(20), at(25))));
    for f in 20..25 {
        *hand.t.lock() = mid(f);
        shows(&pb, f);
    }
    *hand.t.lock() = at(25);
    until("stopped", || !pb.is_playing());
    until("on the last frame", || pb.position() == at(24));
    shows(&pb, 24);
    assert_eq!(pb.range(), None);
    // backwards it starts on the last frame and stops on the first
    pb.play_range(at(20), at(25), -1.0);
    assert_eq!(*hand.t.lock(), at(24));
    *hand.t.lock() = at(20) - Time(1);
    until("stopped", || !pb.is_playing());
    until("on the first frame", || pb.position() == at(20));
    // repeated with looping
    pb.set_loop(true);
    pb.play_range(at(20), at(25), 1.0);
    assert_eq!(*hand.looped.lock(), Some((at(20), at(25))));
    shows(&pb, 20);
    for f in [21, 22, 23, 24, 20, 21] {
        tick(&pb, &hand, f);
    }
}
#[test]
fn the_end_of_the_timeline_stops() {
    let (_, pb, hand) = rig(false);
    pb.seek(at(97), false);
    shows(&pb, 97);
    pb.play(1.0);
    for f in [98, 99] {
        *hand.t.lock() = mid(f);
        shows(&pb, f);
    }
    *hand.t.lock() = at(100);
    until("stopped", || !pb.is_playing());
    until("on the last frame", || pb.position() == at(99));
}
#[test]
fn jumps_while_playing_show_the_new_place() {
    let (_, pb, hand) = rig(false);
    pb.play(1.0);
    shows(&pb, 0);
    let mut x = 7i64;
    for _ in 0..60 {
        x = (x * 37 + 11) % 95;
        pb.seek(at(x), false);
        assert_eq!(*hand.t.lock(), at(x));
        // frames made for the old place must not block the queue
        shows(&pb, x);
        *hand.t.lock() = mid(x + 1);
        shows(&pb, x + 1);
    }
}
#[test]
fn skimming_shows_another_frame_and_keeps_the_position() {
    let (_, pb, _) = rig(false);
    pb.seek(at(3), false);
    shows(&pb, 3);
    pb.peek(Some(at(50)));
    shows(&pb, 50);
    assert_eq!((pb.position(), pb.peeked()), (at(3), Some(at(50))));
    pb.peek(None);
    shows(&pb, 3);
}
#[test]
fn positions_between_frames() {
    let (_, pb, _) = rig(false);
    let t = at(5) + R.frame_dur() / 10 * 3;
    pb.seek_fine(t, false);
    assert_eq!(pb.position(), t);
    shows(&pb, 5);
    pb.step_frames(1);
    assert_eq!(pb.position(), at(6));
    pb.seek(t, false);
    assert_eq!(pb.position(), at(5));
}
#[test]
fn another_timeline_stops_the_sound() {
    let (doc, pb, hand) = rig(false);
    pb.play(1.0);
    shows(&pb, 0);
    let id = doc
        .edit("timeline", "", |p| {
            let s = Sequence { rate: R, width: 64, height: 36, name: "other".into(), ..Default::default() };
            Ok(p.add_sequence(s))
        })
        .unwrap();
    pb.set_sequence(id);
    assert!(!pb.is_playing());
    assert_eq!(hand.stops.load(SeqCst), 1);
}

/// Rate of the timeline that is played.
fn rate(doc: &Document, r: FrameRate) {
    doc.edit("rate", "", |p| {
        let id = p.active_sequence;
        p.seq_mut(id)?.rate = r;
        Ok(())
    })
    .unwrap();
}
#[test]
fn another_rate_while_playing_keeps_picture_and_sound_together() {
    let (doc, pb, hand) = rig(false);
    pb.play(1.0);
    shows(&pb, 0);
    *hand.t.lock() = mid(24);
    shows(&pb, 24);
    // 24 → 48: one second and a half frame is frame 49 now
    let fast = FrameRate::new(48, 1);
    rate(&doc, fast);
    shows(&pb, 49);
    assert_eq!(pb.current().unwrap().t, fast.from_frame(49));
    until("the sound is told", || hand.starts.load(SeqCst) == 2);
    assert!((pb.position() - mid(24)).0.abs() <= fast.frame_dur().0, "the position does not change");
    for s in [1.5, 2.0, 2.25] {
        *hand.t.lock() = Time::from_secs(s) + fast.frame_dur() / 2;
        shows(&pb, (s * 48.0) as i64);
        assert_eq!(pb.current().unwrap().t, Time::from_secs(s));
    }
    // and back, by undo
    assert!(doc.undo());
    until("the sound is told again", || hand.starts.load(SeqCst) == 3);
    shows(&pb, 54);
    *hand.t.lock() = mid(60);
    shows(&pb, 60);
    assert_eq!(pb.current().unwrap().t, at(60));
    // in a loop as well
    pb.set_loop(true);
    until("the loop", || hand.starts.load(SeqCst) == 4);
    let n = hand.starts.load(SeqCst);
    rate(&doc, fast);
    until("the loop at the new rate", || hand.starts.load(SeqCst) > n && *hand.looped.lock() == Some((Time::ZERO, at(100))));
    *hand.t.lock() = Time::from_secs(3.0) + fast.frame_dur() / 2;
    shows(&pb, 144);
}
#[test]
fn another_timeline_shown_while_playing_is_played() {
    let (_, pb, hand) = rig(false);
    pb.play(1.0);
    shows(&pb, 0);
    *hand.t.lock() = mid(24);
    shows(&pb, 24);
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::from_secs(8.0), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let r = FrameRate::new(60, 1);
    let seq = p.add_sequence(Sequence { rate: r, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    pb.set_program(Some(Program { project: Arc::new(p), seq }));
    until("the sound plays it", || hand.starts.load(SeqCst) == 2);
    *hand.t.lock() = Time::from_secs(2.0) + r.frame_dur() / 2;
    shows(&pb, 120);
    assert_eq!(pb.current().unwrap().seq, seq);
    pb.set_program(None);
    until("and the first one again", || hand.starts.load(SeqCst) == 3);
    *hand.t.lock() = mid(50);
    shows(&pb, 50);
}
#[test]
fn a_renderer_that_fails_waits_and_says_why() {
    let (_, pb, hand) = rig(false);
    pb.play(1.0);
    shows(&pb, 0);
    let wakes = Arc::new(AtomicU32::new(0));
    let w = wakes.clone();
    pb.on_frame(move || {
        w.fetch_add(1, SeqCst);
    });
    // nothing can be drawn into this
    let good = pb.view();
    pb.set_view(ViewSettings { fmt: pn_gpu::Fmt::RGBA8Uint, ..good.clone() });
    until("said", || {
        pb.current();
        pb.error().is_some()
    });
    wakes.store(0, SeqCst);
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1000) {
        // playing goes on
        *hand.t.lock() = at(1) + Time::from_secs(t.elapsed().as_secs_f64() * 0.5);
        pb.current();
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(wakes.load(SeqCst) <= 12, "{} wakes in a second", wakes.load(SeqCst));
    pb.set_view(good);
    until("pictures again", || {
        pb.current();
        pb.error().is_none()
    });
    *hand.t.lock() = mid(60);
    shows(&pb, 60);
    // paused as well
    pb.pause();
    pb.set_view(ViewSettings { fmt: pn_gpu::Fmt::RGBA8Uint, ..pb.view() });
    until("said", || pb.error().is_some());
    wakes.store(0, SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    assert!(wakes.load(SeqCst) <= 2);
}
#[test]
fn a_panic_while_a_picture_is_made_is_said_and_playing_goes_on() {
    let (_, pb, hand) = rig(false);
    pb.play(1.0);
    shows(&pb, 0);
    let panics = Arc::new(AtomicU32::new(0));
    let n = panics.clone();
    // called by the thread that makes the pictures
    pb.on_frame(move || {
        if n.fetch_add(1, SeqCst) < 2 {
            panic!("a broken clip")
        }
    });
    until("said", || {
        pb.current();
        pb.error().is_some_and(|e| e.contains("a broken clip"))
    });
    until("pictures again", || {
        let t = *hand.t.lock();
        *hand.t.lock() = (t + Time(R.frame_dur().0 / 4)).min(mid(40));
        pb.current();
        panics.load(SeqCst) > 3 && pb.error().is_none()
    });
    *hand.t.lock() = mid(60);
    shows(&pb, 60);
    // paused as well
    pb.pause();
    panics.store(1, SeqCst);
    pb.seek(at(20), false);
    until("the next one", || panics.load(SeqCst) >= 2);
    pb.seek(at(30), false);
    shows(&pb, 30);
}
#[test]
fn opening_another_project_stops_both_sides() {
    let (doc, pb, hand) = rig(true);
    pb.set_loop(true);
    pb.seek(at(12), false);
    pb.play(1.0);
    shows(&pb, 12);
    // a media item on the source side, playing
    let source = Playback::new(doc.clone(), Arc::new(FrameServer::default()));
    let p0 = doc.snapshot();
    source.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
    source.set_program(Some(Program { project: p0.clone(), seq: p0.active_sequence }));
    source.play(1.0);
    until("the source plays", || source.current().is_some());
    let mut p = Project::default();
    let seq = p.add_sequence(Sequence { rate: FrameRate::new(30, 1), width: 64, height: 36, ..Default::default() });
    doc.reset(p);
    for x in [&pb, &source] {
        assert!(!x.is_playing());
        assert_eq!((x.position(), x.range(), x.peeked()), (Time::ZERO, None, None));
        assert!(x.program().is_none());
    }
    assert!(hand.stops.load(SeqCst) >= 1);
    // what is shown now is the new one
    until("its first picture", || pb.current().is_some_and(|c| c.seq == seq && c.frame == 0));
    // an edit is no new project
    pb.seek(Time::from_secs(1.0), false);
    rate(&doc, FrameRate::new(25, 1));
    assert_eq!(pb.position(), Time::from_secs(1.0));
}
#[test]
fn the_sound_is_told_where_the_playhead_rests() {
    let (_, pb, hand) = rig(false);
    for f in 10..40 {
        pb.seek(at(f), true);
        std::thread::sleep(Duration::from_millis(5));
    }
    until("it rests", || !hand.rested.lock().is_empty());
    assert_eq!(hand.rested.lock()[0], (at(39), 1.0), "not where it was dragged through");
    pb.play(1.0);
    shows(&pb, 39);
    let n = hand.rested.lock().len();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(hand.rested.lock().len(), n, "not while it plays");
}
#[test]
fn save_as_changes_nothing_that_plays() {
    let (doc, pb, hand) = rig(false);
    // a media item on the source side
    let source = Playback::new(doc.clone(), Arc::new(FrameServer::default()));
    let p0 = doc.snapshot();
    source.set_program(Some(Program { project: p0.clone(), seq: p0.active_sequence }));
    pb.seek(at(40), false);
    pb.play(1.0);
    shows(&pb, 40);
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("save-as-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ids = vec![doc.uuid()];
    for name in ["a", "b"] {
        doc.save(Some(&dir.join(format!("{name}.pounce")))).unwrap();
        ids.push(doc.uuid());
        // what plays, plays on from where it is
        assert!(pb.is_playing() && pb.position() >= at(40), "{name}");
        assert!(source.program().is_some());
        assert_eq!(hand.stops.load(SeqCst), 0);
    }
    assert_ne!(ids[1], ids[2], "another file is another project for everything on disk");
    *hand.t.lock() = mid(44);
    shows(&pb, 44);
    let _ = std::fs::remove_dir_all(dir);
}
/// `f` on a thread of its own: a deadlock fails the test instead of holding it up for ever.
#[track_caller]
fn within(secs: u64, what: &str, f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    let t = std::thread::spawn(move || {
        f();
        let _ = tx.send(());
    });
    match rx.recv_timeout(Duration::from_secs(secs)) {
        Ok(()) => t.join().unwrap(),
        // a panic of its own is shown by the thread
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("{what}: failed"),
        Err(_) => panic!("{what}: hangs"),
    }
}
/// Lets another thread ask everything of the playback during every call.
#[derive(Default)]
struct Nosy {
    pb: Mutex<std::sync::Weak<Playback>>,
    me: Mutex<std::sync::Weak<Nosy>>,
    t: Mutex<Time>,
    asked: Mutex<std::collections::BTreeMap<&'static str, u32>>,
    stuck: Mutex<Vec<&'static str>>,
}
impl Nosy {
    fn ask(&self, what: &'static str) {
        let (Some(pb), Some(me)) = (self.pb.lock().upgrade(), self.me.lock().upgrade()) else { return };
        *self.asked.lock().entry(what).or_default() += 1;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            pb.set_clock(me);
            // the position is asked for with the state of the transport locked
            if what != "position" {
                let _ = (pb.state(), pb.position(), pb.is_playing(), pb.range(), pb.peeked(), pb.view(), pb.error());
                let _ = (pb.stats(), pb.current(), pb.program(), pb.project(), pb.sequence());
                // (a picture that is told of by asking for another one never rests)
                if what != "wake" {
                    pb.invalidate();
                }
            }
            let _ = tx.send(());
        });
        if rx.recv_timeout(Duration::from_secs(5)).is_err() {
            self.stuck.lock().push(what)
        }
    }
}
impl MasterClock for Nosy {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, _: f64) {
        *self.t.lock() = t;
        self.ask("start")
    }
    fn stop(&self) {
        self.ask("stop")
    }
    fn seek(&self, t: Time) {
        *self.t.lock() = t;
        self.ask("seek")
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {
        self.ask("scrub")
    }
    fn position(&self) -> Option<Time> {
        if self.asked.lock().get("position").is_none_or(|n| *n < 3) {
            self.ask("position")
        }
        Some(*self.t.lock())
    }
    fn project_changed(&self, _: &ProjectRef) {
        self.ask("project_changed")
    }
    fn set_loop(&self, _: Option<(Time, Time)>) {
        self.ask("set_loop")
    }
    fn rested(&self, _: &ProjectRef, _: &SequenceRef, _: Time, _: f64, _: &(dyn Fn(&std::path::Path) -> bool + Sync)) {
        self.ask("rested")
    }
}
#[test]
fn nothing_is_locked_while_the_clock_is_called() {
    within(60, "the transport", || {
        let (doc, pb, _) = rig(true);
        let clock = Arc::new(Nosy::default());
        (*clock.pb.lock(), *clock.me.lock()) = (Arc::downgrade(&pb), Arc::downgrade(&clock));
        pb.set_clock(clock.clone());
        let c = clock.clone();
        pb.on_frame(move || c.ask("wake"));
        let first = doc.snapshot().active_sequence;
        pb.play(1.0);
        shows(&pb, 0);
        pb.seek(at(40), false);
        shows(&pb, 40);
        // by the render thread
        pb.set_loop(true);
        until("the loop", || clock.asked.lock().get("start").is_some_and(|n| *n >= 2));
        // the rate changes while it plays
        rate(&doc, FrameRate::new(30, 1));
        until("the rate", || clock.asked.lock().get("start").is_some_and(|n| *n >= 3));
        pb.play_range(at(2), at(8), -1.0);
        let mut other = 0;
        doc.edit("second", "", |p| {
            other = p.add_sequence(Sequence { rate: R, width: 64, height: 36, ..Default::default() });
            Ok(())
        })
        .unwrap();
        pb.set_sequence(other);
        pb.set_sequence(first);
        pb.set_loop(false);
        pb.toggle();
        pb.toggle();
        pb.seek(at(5), true);
        pb.step_frames(3);
        until("a rest", || clock.asked.lock().contains_key("rested"));
        pb.play(2.0);
        doc.reset(Project::default());
        assert!(!pb.is_playing());
        let asked = clock.asked.lock().clone();
        for what in ["start", "stop", "seek", "scrub", "position", "project_changed", "set_loop", "rested", "wake"] {
            assert!(asked.contains_key(what), "{what} was not called: {asked:?}");
        }
        assert!(clock.stuck.lock().is_empty(), "locked during {:?}", clock.stuck.lock());
    });
}
/// Somebody pauses while the sound starts (the other side, which starts at the same moment).
#[derive(Default)]
struct Interrupted {
    pb: Mutex<std::sync::Weak<Playback>>,
    on: Mutex<bool>,
    pauses: AtomicU32,
}
impl MasterClock for Interrupted {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, _: Time, _: f64) {
        if self.pauses.load(SeqCst) > 0 {
            self.pauses.fetch_sub(1, SeqCst);
            let pb = self.pb.lock().upgrade().unwrap();
            std::thread::spawn(move || pb.pause()).join().unwrap();
        }
        *self.on.lock() = true;
    }
    fn stop(&self) {
        *self.on.lock() = false
    }
    fn seek(&self, _: Time) {}
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        None
    }
    fn project_changed(&self, _: &ProjectRef) {}
}
#[test]
fn a_pause_while_the_sound_starts_leaves_no_sound_without_a_picture() {
    within(60, "the transport", || {
        let (_, pb, _) = rig(false);
        let clock = Arc::new(Interrupted::default());
        *clock.pb.lock() = Arc::downgrade(&pb);
        pb.set_clock(clock.clone());
        clock.pauses.store(1, SeqCst);
        pb.play(1.0);
        assert!(!pb.is_playing() && !*clock.on.lock(), "paused and silent");
        // undisturbed it plays
        pb.play(1.0);
        assert!(pb.is_playing() && *clock.on.lock());
        // the render thread starts it again when the loop changes
        clock.pauses.store(1, SeqCst);
        pb.set_loop(true);
        until("paused", || !pb.is_playing());
        until("silent", || clock.pauses.load(SeqCst) == 0 && !*clock.on.lock());
    });
}
/// The engine with a silent sound and a timeline of `frames`.
fn engine(frames: i64) -> Arc<pn_engine::Engine> {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: at(frames), name: "g".into(), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], mark_in: Some(at(10)), mark_out: Some(at(40)), ..Default::default() });
    let e = pn_engine::Engine::with(Document::new(p));
    e.sound.set_silent();
    for pb in [&e.playback, &e.source] {
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
    }
    e
}
#[test]
fn both_sides_driven_by_many_threads_never_hang() {
    within(60, "the transport", || {
        let e = engine(2000);
        let p0 = e.doc.snapshot();
        let threads: Vec<_> = (0..8u64)
            .map(|k| {
                let (e, p0) = (e.clone(), p0.clone());
                std::thread::spawn(move || {
                    let mut x = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(k + 1);
                    for _ in 0..500 {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        let (a, b) = if x & 1 == 0 { (&e.playback, &e.source) } else { (&e.source, &e.playback) };
                        let t = at((x >> 32) as i64 % 2000);
                        match (x >> 8) % 24 {
                            0 | 1 => a.play(1.0),
                            2 => a.play(-2.0),
                            3 | 4 => a.pause(),
                            5 => a.toggle(),
                            6 => a.seek(t, true),
                            7 => a.seek(t, false),
                            8 => a.seek_fine(t, true),
                            9 => a.peek((x & 2 == 0).then_some(t)),
                            10 => a.set_loop(x & 2 == 0),
                            11 => a.play_range(t, t + at(20), 1.0),
                            12 => a.step_frames(1),
                            13 => a.set_program((x & 2 == 0).then(|| Program { project: p0.clone(), seq: p0.active_sequence })),
                            14 => a.set_sequence(if x & 2 == 0 { p0.active_sequence } else { 0 }),
                            15 => drop((a.current(), b.current())),
                            16 => {
                            let _ = (a.stats(), b.state());
                        }
                            17 => a.reset_stats(),
                            18 => drop((a.sequence(), a.program(), b.project(), a.range(), a.error())),
                            19 => e.doc.edit("rate", "", |p| {
                                let id = p.active_sequence;
                                p.seq_mut(id)?.mark_out = Some(at(30 + (x >> 40) as i64 % 30));
                                Ok(())
                            }).unwrap(),
                            20 => drop(e.doc.undo()),
                            21 => a.set_view(ViewSettings { w: 64 + (x >> 50) as u32 % 2 * 16, h: 36, ..a.view() }),
                            22 => a.invalidate(),
                            _ => drop((a.position(), b.is_playing(), b.peeked())),
                        }
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        // and it still works; what plays goes on past the frame that is waited for
        e.source.pause();
        e.playback.pause();
        e.playback.set_loop(false);
        e.playback.set_program(None);
        e.playback.set_sequence(p0.active_sequence);
        e.playback.peek(None);
        e.playback.seek(at(100), false);
        shows(&e.playback, 100);
        e.playback.play(1.0);
        until("it plays", || e.playback.current().is_some_and(|f| f.frame > 100));
    });
}
#[test]
fn both_sides_started_at_once_leave_no_sound_without_a_picture() {
    within(60, "the transport", || {
        let e = engine(2000);
        e.playback.play(1.0);
        e.playback.pause();
        let pl = e.sound.opened().expect("the silent clock").clone();
        for round in 0..150 {
            let gate = Arc::new(std::sync::Barrier::new(2));
            let both: Vec<_> = [e.playback.clone(), e.source.clone()]
                .into_iter()
                .map(|p| {
                    let gate = gate.clone();
                    std::thread::spawn(move || {
                        gate.wait();
                        p.play(1.0)
                    })
                })
                .collect();
            for t in both {
                t.join().unwrap();
            }
            let on = [e.playback.is_playing(), e.source.is_playing()];
            assert!(on != [true, true], "{round}: one side is heard at a time");
            if on == [false, false] {
                until("silence", || !pl.is_playing());
            }
            e.playback.pause();
            e.source.pause();
        }
    });
}
#[test]
fn a_title_is_made_before_its_first_frame() {
    let (doc, pb, hand) = rig(false);
    doc.edit("title", "", |p| {
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, start: at(24), dur: at(40), ..Default::default() };
        c.gen_params.set_text("text", "Sayram Lake");
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.active_sequence;
        p.seq_mut(id)?.video.push(Arc::new(t));
        Ok(())
    })
    .unwrap();
    let count = |s: &'static str| perf::stat(s).snapshot().count;
    pb.play(1.0);
    for f in 1..=14 {
        tick(&pb, &hand, f);
    }
    until("the title made ahead", || count("titles.prewarm") > 0);
    assert_eq!(count("titles.render"), 0, "no frame of it was drawn");
    let laid_out = count("titles.layout");
    for f in 15..=26 {
        tick(&pb, &hand, f);
    }
    assert!(count("titles.render") > 0);
    assert_eq!(count("titles.layout"), laid_out, "its first frame finds it laid out");
    pb.pause();
}
