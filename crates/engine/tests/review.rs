//! play-speeds: fast review, and another speed while it plays, with a clock that goes as fast as it is told (a place of the timeline at a time, exactly) and
//! that the test turns by hand. Nothing here depends on how fast the machine is.
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::frames::FrameServer;
use pn_engine::playback::*;
use pn_engine::review::{speed_of, stretches};
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(24, 1);
#[derive(Default)]
struct State {
    t: f64,
    on: bool,
    speed: f64,
    wish: Option<(f64, f64)>,
    /// (what, speed, place)
    said: Vec<(&'static str, f64, f64)>,
    /// Where the speed changed: (place, new speed).
    changed: Vec<(f64, f64)>,
    /// How often what is heard is not yet as fast as it should be.
    late: u32,
    looped: Option<(Time, Time)>,
}
#[derive(Default)]
struct Hand(Mutex<State>);
impl Hand {
    /// So much time passes; what was wished for happens exactly where it was wished.
    fn pass(&self, mut secs: f64) {
        let mut s = self.0.lock();
        while secs > 0.0 {
            match s.wish {
                Some((v, at)) if s.t <= at && s.t + s.speed * secs >= at => {
                    secs -= (at - s.t) / s.speed;
                    (s.t, s.speed, s.wish) = (at, v, None);
                    let x = (s.t, s.speed);
                    s.changed.push(x)
                }
                _ => {
                    s.t += s.speed * secs;
                    secs = 0.0
                }
            }
            if let Some((a, b)) = s.looped.map(|l| (l.0.secs(), l.1.secs())).filter(|l| s.t >= l.1) {
                s.t = a + (s.t - b)
            }
        }
    }
    fn count(&self, what: &str) -> usize {
        self.0.lock().said.iter().filter(|x| x.0 == what).count()
    }
}
impl MasterClock for Hand {
    fn start(&self, _: &SequenceRef, _: &ProjectRef, t: Time, speed: f64) {
        let mut s = self.0.lock();
        (s.t, s.on, s.speed, s.wish) = (t.secs(), true, speed, None);
        s.said.push(("start", speed, t.secs()))
    }
    fn stop(&self) {
        let mut s = self.0.lock();
        (s.on, s.wish) = (false, None);
        s.said.push(("stop", 0.0, 0.0))
    }
    fn seek(&self, t: Time) {
        let mut s = self.0.lock();
        (s.t, s.wish) = (t.secs(), None);
        let v = s.speed;
        s.said.push(("seek", v, t.secs()))
    }
    fn scrub(&self, _: &ProjectRef, _: &SequenceRef, _: Time) {}
    fn position(&self) -> Option<Time> {
        let s = self.0.lock();
        s.on.then(|| Time::from_secs(s.t))
    }
    fn project_changed(&self, _: &ProjectRef) {}
    fn set_loop(&self, r: Option<(Time, Time)>) {
        self.0.lock().looped = r
    }
    fn set_speed(&self, v: f64, at: Time) {
        let mut s = self.0.lock();
        if at.secs() <= s.t && s.looped.is_none() {
            (s.speed, s.wish) = (v, None);
            let x = (s.t, v);
            s.changed.push(x)
        } else {
            s.wish = Some((v, at.secs()))
        }
        s.said.push(("speed", v, at.secs()))
    }
    fn speed_is(&self, v: f64) -> bool {
        let mut s = self.0.lock();
        let t = s.t;
        s.said.push(("is", v, t));
        if s.late > 0 {
            s.late -= 1;
            return false;
        }
        // (a seek goes on as fast as it was told)
        s.speed = v;
        true
    }
}
/// Generators of so many seconds, one behind the other.
fn rig(secs: &[f64]) -> (Arc<Document>, Arc<Playback>, Arc<Hand>) {
    let mut p = Project::default();
    let mut at = Time::ZERO;
    let clips = secs
        .iter()
        .map(|d| {
            let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: at, dur: Time::from_secs(*d), ..Default::default() };
            at = c.end();
            Arc::new(c)
        })
        .collect();
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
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
        std::thread::sleep(Duration::from_micros(300));
    }
}
/// The player has seen where the clock stands: it is as fast as it should be there, and what comes next has been asked for.
#[track_caller]
fn settled(pb: &Arc<Playback>, hand: &Hand, secs: &[f64]) {
    let t = hand.0.lock().t;
    let (mut i, mut end) = (0, secs[0]);
    while t >= end && i + 1 < secs.len() {
        i += 1;
        end += secs[i]
    }
    let v = |i: usize| speed_of(Time::from_secs(secs[i]));
    until("the speed of this part", || pb.state().speed == v(i));
    if i + 1 < secs.len() && v(i + 1) != v(i) {
        until("the next one is asked for", || hand.0.lock().wish.is_some_and(|w| w.0 == v(i + 1) && (w.1 - end).abs() < 1e-6));
    }
}
#[test]
fn longer_clips_are_skimmed_faster() {
    let secs = [2.0, 12.0, 3.0, 40.0, 1.0];
    let (_, pb, hand) = rig(&secs);
    pb.play_review();
    assert!(pb.state().review && pb.state().playing);
    let mut time = 0.0;
    let mut seen = [0.0f64; 5];
    let mut parts = vec![0.0];
    secs.iter().for_each(|s| parts.push(parts.last().unwrap() + s));
    while hand.0.lock().t < 57.9 {
        settled(&pb, &hand, &secs);
        let t = hand.0.lock().t;
        hand.pass(0.05);
        seen[parts.iter().rposition(|p| *p <= t).unwrap().min(4)] += 0.05;
        time += 0.05;
    }
    // one that is 13 times as long takes not 13 times as long, a short one as long as it is
    let want = secs.map(|s| s / speed_of(Time::from_secs(s)));
    for (i, s) in seen.iter().enumerate().take(4) {
        assert!((s - want[i]).abs() < 0.11, "{i}: {s} s, {want:?}");
    }
    assert!((time - want.iter().sum::<f64>()).abs() < 0.3 && time < 22.0, "{time} of {want:?}");
    // every change exactly at its cut
    let changed = hand.0.lock().changed.clone();
    let cuts: Vec<f64> = changed.iter().map(|c| (c.0 * 1e6).round() / 1e6).collect();
    assert_eq!(cuts, [2.0, 14.0, 17.0, 57.0], "{changed:?}");
    assert_eq!((hand.count("start"), hand.count("seek")), (1, 0), "without a gap");
    // to the end, and it is over
    hand.pass(5.0);
    until("stopped", || !pb.is_playing());
    until("on the last frame", || pb.position() == R.from_frame(58 * 24 - 1));
    assert!(!pb.state().review);
    // played as always it is as always
    pb.seek(Time::from_secs(20.0), false);
    pb.play(1.0);
    assert!(!pb.state().review && pb.state().speed == 1.0);
    hand.pass(1.0);
    std::thread::sleep(Duration::from_millis(30));
    assert!(pb.state().speed == 1.0 && hand.0.lock().wish.is_none());
}
#[test]
fn it_goes_on_after_a_jump_an_edit_and_round_a_loop() {
    let secs = [2.0, 12.0, 3.0, 40.0, 1.0];
    let (doc, pb, hand) = rig(&secs);
    pb.seek(Time::from_secs(5.0), false);
    pb.play_review();
    let v = secs.map(|s| speed_of(Time::from_secs(s)));
    // (the player may already have asked for more by now: what was said at the start is looked for, not what was said last)
    let start = hand.0.lock().said.iter().rev().find(|x| x.0 == "start").map(|x| x.1);
    assert_eq!(start, Some(v[1]), "it begins as fast as the clip it begins in");
    settled(&pb, &hand, &secs);
    // a jump: as fast as it is there, and then the next cut
    pb.seek(Time::from_secs(30.0), false);
    assert_eq!(hand.0.lock().said.iter().rev().find(|x| x.0 == "seek").map(|x| x.1), Some(v[3]));
    settled(&pb, &hand, &secs);
    assert!(pb.state().review);
    // the clip it is in becomes shorter: both are planned anew, what was asked for is not to come
    let cut = doc.snapshot().active().unwrap().video[0].clips[3].id;
    doc.edit("shorter", "", |p| {
        let id = p.active_sequence;
        let t = Arc::make_mut(&mut p.seq_mut(id)?.video[0]);
        let i = t.clips.iter().position(|c| c.id == cut).unwrap();
        Arc::make_mut(&mut t.clips[i]).dur = Time::from_secs(18.0);
        let end = t.clips[i].end();
        Arc::make_mut(&mut t.clips[i + 1]).start = end;
        Ok(())
    })
    .unwrap();
    settled(&pb, &hand, &[2.0, 12.0, 3.0, 18.0, 1.0]);
    // the last cut goes: no change is to come any more
    doc.edit("one", "", |p| {
        let id = p.active_sequence;
        let t = Arc::make_mut(&mut p.seq_mut(id)?.video[0]);
        t.clips.pop();
        Ok(())
    })
    .unwrap();
    until("what was asked for is taken back", || hand.0.lock().wish.is_none());
    assert_eq!(pb.state().speed, speed_of(Time::from_secs(18.0)));
    // round a loop: at its end the speed of its start is asked for, at its start
    let (_, pb, hand) = rig(&secs);
    pb.set_loop(true);
    pb.seek(Time::from_secs(57.2), false);
    pb.play_review();
    until("the start of the loop", || hand.0.lock().wish == Some((v[0], 0.0)) || v[0] == v[4]);
    pb.seek(Time::from_secs(50.0), false);
    until("the last cut", || hand.0.lock().wish.is_some_and(|w| w.0 == 1.0 && w.1 == 57.0));
    let (_, pb, hand) = rig(&[2.0, 12.0]);
    pb.set_loop(true);
    pb.seek(Time::from_secs(5.0), false);
    pb.play_review();
    until("the start of the loop", || hand.0.lock().wish == Some((1.0, 0.0)));
    // the sound is not yet as fast as it should be: the next change waits for it
    let (_, pb, hand) = rig(&secs);
    hand.0.lock().late = 5;
    pb.play_review();
    until("it is asked again and again", || hand.0.lock().late == 0);
    settled(&pb, &hand, &secs);
    let said = hand.0.lock().said.clone();
    let first = said.iter().position(|x| x.0 == "speed").unwrap();
    assert!(said[..first].iter().filter(|x| x.0 == "is").count() >= 6, "{said:?}");
}
#[test]
fn another_speed_without_a_gap() {
    let (_, pb, hand) = rig(&[20.0]);
    // what rests stays at rest
    pb.set_speed(2.0);
    assert!(!pb.is_playing() && hand.0.lock().said.iter().all(|x| x.0 != "speed"));
    pb.play(1.0);
    hand.pass(1.0);
    for v in [0.25, 0.5, 1.5, 2.0, 4.0] {
        let t = hand.0.lock().t;
        pb.set_speed(v);
        assert!(pb.state().speed == v && (pb.position().secs() - t).abs() < 1e-6, "{v}");
        hand.pass(0.5);
        assert!((pb.position().secs() - t - 0.5 * v).abs() < 1e-6, "{v}");
    }
    assert_eq!((hand.count("start"), hand.count("seek"), hand.count("stop")), (1, 0, 0));
    // the direction stays
    pb.play(-1.0);
    pb.set_speed(2.0);
    assert_eq!(pb.state().speed, -2.0);
    // what makes no sense does nothing
    for v in [0.0, f64::NAN, f64::INFINITY] {
        pb.set_speed(v);
        assert_eq!(pb.state().speed, -2.0);
    }
    // a fast review ends by it
    pb.play_review();
    pb.set_speed(2.0);
    assert!(!pb.state().review && pb.state().speed == 2.0);
    pb.pause();
}
/// Without sound the wall clock runs: the place does not jump when the speed changes.
#[test]
fn the_wall_clock_does_not_jump() {
    let (doc, ..) = rig(&[600.0]);
    let pb = Playback::new(doc, Arc::new(FrameServer::default()));
    pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
    pb.play(1.0);
    for v in [4.0, 0.25, 16.0, 1.0] {
        let before = pb.state().speed;
        std::thread::sleep(Duration::from_millis(20));
        // (the time is taken first: what passes between the two is the clock's as well)
        let t = Instant::now();
        let a = pb.position();
        pb.set_speed(v);
        let b = pb.position();
        let most = t.elapsed().as_secs_f64() * v.max(before) + 1e-6;
        assert!(b >= a && (b - a).secs() <= most, "{v}: from {a:?} to {b:?}, {most}");
        std::thread::sleep(Duration::from_millis(20));
        assert!(pb.position() > b);
    }
    assert!(stretches(&pb.sequence().unwrap()).len() == 1);
    pb.pause();
}
/// play-transport: every speed of the shuttle, both ways, is what the clock is told, exactly, and the playhead is where that clock stands.
#[test]
fn the_shuttle_is_as_fast_as_it_says() {
    let (_, pb, hand) = rig(&[400.0]);
    for v in [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0].into_iter().flat_map(|v| [v, -v]) {
        pb.seek(Time::from_secs(200.0), false);
        pb.play(v);
        let st = pb.state();
        assert!(st.playing && st.speed == v, "{v}: {}", st.speed);
        assert_eq!(hand.0.lock().said.iter().rev().find(|x| x.0 == "start").copied(), Some(("start", v, 200.0)), "what the clock is told");
        for (dt, at) in [(0.0, 0.0), (0.5, 0.5), (1.25, 1.75), (2.0, 3.75)] {
            hand.pass(dt);
            assert!((pb.position().secs() - (200.0 + v * at)).abs() < 1e-6, "{v} after {at} s: {}", pb.position().secs());
        }
        pb.pause();
        assert!(!pb.is_playing());
    }
}
/// play-transport: played again it begins where it did the last time, as it did; stopped with its return the playhead is there. Both are of the timeline that was
/// played, and say when there was nothing.
#[test]
fn it_is_played_again_and_the_playhead_returns() {
    let (doc, pb, hand) = rig(&[60.0, 40.0]);
    let at = |pb: &Arc<Playback>| pb.position().secs();
    let t = Time::from_secs;
    assert!(pb.began().is_none() && !pb.again() && !pb.back() && !pb.is_playing() && at(&pb) == 0.0, "nothing was played");
    pb.seek(t(10.0), false);
    pb.play(1.0);
    hand.pass(3.0);
    assert!((at(&pb) - 13.0).abs() < 1e-6 && pb.began() == Some(t(10.0)));
    assert!(pb.back() && !pb.is_playing() && pb.position() == t(10.0), "it returns");
    assert!(pb.back() && pb.position() == t(10.0), "also when it does not play");
    // again, while it plays, after it was stopped, from elsewhere
    for k in 0..3 {
        assert!(pb.again() && pb.state().playing && pb.state().speed == 1.0 && at(&pb) == 10.0, "{k}: {}", at(&pb));
        hand.pass(2.0);
        assert!((at(&pb) - 12.0).abs() < 1e-6);
        if k > 0 {
            pb.pause();
            pb.seek(t(50.0), false);
        }
    }
    assert_eq!(pb.began(), Some(t(10.0)), "a seek begins nothing");
    // another speed on the way is not how it was asked for
    pb.seek(t(30.0), false);
    pb.play(-2.0);
    pb.set_speed(8.0);
    hand.pass(1.0);
    assert!((at(&pb) - 22.0).abs() < 1e-6);
    assert!(pb.again() && pb.state().speed == -2.0 && at(&pb) == 30.0);
    // a stretch: the same stretch at its speed, from its beginning
    pb.play_range(t(20.0), t(25.0), 0.5);
    hand.pass(4.0);
    assert!((at(&pb) - 22.0).abs() < 1e-6);
    pb.pause();
    pb.seek(t(90.0), false);
    assert!(pb.again() && pb.range() == Some((t(20.0), t(25.0))) && pb.state().speed == 0.5 && at(&pb) == 20.0);
    // backwards from its last frame
    pb.play_range(t(20.0), t(25.0), -1.0);
    hand.pass(1.0);
    assert!(pb.back() && pb.position() == t(25.0) - R.frame_dur() && pb.range().is_none());
    // a fast review
    pb.seek(t(5.0), false);
    pb.play_review();
    hand.pass(1.0);
    pb.pause();
    assert!(pb.again() && pb.state().review && at(&pb) == 5.0);
    pb.pause();
    // what was shortened meanwhile: its last picture
    let id = pb.sequence().unwrap().id;
    pb.seek(t(90.0), false);
    pb.play(1.0);
    pb.pause();
    let clip = pb.sequence().unwrap().video[0].clips[1].id;
    doc.edit("cut", "", |p| edit::remove_clips(p, id, &[clip], false, false)).unwrap();
    assert!(pb.back() && pb.position() == t(60.0) - R.frame_dur(), "{}", at(&pb));
    // another timeline has not been played
    let other = doc.edit("other", "", |p| Ok(p.add_sequence(Sequence { rate: R, ..Default::default() }))).unwrap();
    pb.set_sequence(other);
    assert!(pb.began().is_none() && !pb.again() && !pb.back());
    pb.set_sequence(id);
    assert!(pb.began().is_some() && pb.again());
    pb.pause();
}
