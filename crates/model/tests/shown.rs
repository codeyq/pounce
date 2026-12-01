//! What a clip shows at a moment  A-7, A-11 and design 3).
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
/// Frames at these times, the last one lasting as long as the one before.
struct Stamps(Vec<Time>);
impl FrameTimes for Stamps {
    fn count(&self) -> i64 {
        self.0.len() as i64
    }
    fn at(&self, t: Time) -> i64 {
        self.0.partition_point(|x| *x <= t) as i64 - 1
    }
    fn start(&self, i: i64) -> Time {
        self.0.get(i as usize).copied().unwrap_or(self.0[self.0.len() - 1] + (self.0[1] - self.0[0]))
    }
}

#[test]
fn nested_timelines_hold_their_first_and_last_frame() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 100, 160);
    let (inner, c) = make_compound(&mut g.p, g.s, &[v, a], "C").unwrap();
    let n = g.p.sequences[&inner].frames();
    assert_eq!(n, Even { rate: R24, count: 60 });
    let c = g.c(c).clone();
    let at = |k: i64| g.p.shown(&c, TrackKind::Video, f(k));
    assert_eq!((at(-12).held, at(-12).frame(&n)), (Held::Before, 0));
    assert_eq!((at(0).held, at(0).frame(&n), at(59).held, at(59).frame(&n)), (Held::No, 0, Held::No, 59));
    assert_eq!((at(60).held, at(60).frame(&n), at(90).frame(&n)), (Held::After, 59, 59));
    // inside the source at every moment a transition can ask for
    for k in -30..120 {
        assert!((0..60).contains(&at(k).frame(&n)) && at(k).t.0 >= 0 && at(k).t < f(60), "{k}")
    }
}
#[test]
fn picture_holds_and_sound_falls_silent_at_the_ends_of_media() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 0, 1000);
    let (v, a) = (g.c(v).clone(), g.c(a).clone());
    let n = Even { rate: R24, count: 1000 };
    for (k, held) in [(-5, Held::Before), (0, Held::No), (999, Held::No), (1000, Held::After), (1500, Held::After)] {
        for (c, kind) in [(&v, TrackKind::Video), (&a, TrackKind::Audio)] {
            let s = g.p.shown(c, kind, f(k));
            assert_eq!((s.held, s.frame(&n)), (held, k.clamp(0, 999)), "{k}");
        }
    }
    // titles and stills have no ends
    let s = still(&mut g.p);
    let c = Clip { kind: ClipKind::Media, media: s, dur: f(10), ..Default::default() };
    assert_eq!((g.p.shown(&c, TrackKind::Video, f(900)).held, g.p.shown(&c, TrackKind::Video, f(900)).speed), (Held::No, 0.0));
    let t = Clip { kind: ClipKind::Title, dur: f(10), ..Default::default() };
    assert_eq!(g.p.shown(&t, TrackKind::Video, f(900)).held, Held::No);
}
#[test]
fn the_weight_comes_from_the_frames_own_times() {
    // every 1/30 s with one frame missing: the average rate says something else everywhere
    let stamps = Stamps((0..200).filter(|i| *i != 50).map(|i| Time(FLICKS / 30 * i)).collect());
    let exact = |i: i64| Shown { t: stamps.start(i), held: Held::No, speed: 0.5 };
    for i in 0..198 {
        assert_eq!(exact(i).mix(&stamps), Mix { frame: i, other: i + 1, weight: 0.0 }, "{i}");
        let half = Shown { t: stamps.start(i) + Time((stamps.start(i + 1) - stamps.start(i)).0 / 2), ..exact(i) };
        assert!((half.mix(&stamps).weight - 0.5).abs() < 1e-6);
    }
    // the gap: half way through the long frame, and the last frame has nothing to blend with
    assert_eq!(Shown { t: Time(FLICKS / 30 * 50), ..exact(0) }.mix(&stamps), Mix { frame: 49, other: 50, weight: 0.5 });
    assert_eq!(exact(198).mix(&stamps), Mix { frame: 198, other: 198, weight: 0.0 });
    for (s, held) in [(0.0, Held::No), (1.0, Held::After), (1.0, Held::Before)] {
        let m = Shown { t: Time(FLICKS / 60), held, speed: s }.mix(&stamps);
        assert_eq!((m.weight, m.frame), (0.0, 0));
    }
    assert_eq!((exact(3).near(&stamps, -3), exact(3).near(&stamps, -4), exact(198).near(&stamps, 1)), (Some(0), None, None));
}
#[test]
fn slow_motion_runs_backwards_as_it_runs_forwards() {
    for (speed, rate) in [(0.5, R24), (0.25, R24), (0.3333333333333333, FrameRate::new(25, 1)), (0.4, FrameRate::new(30000, 1001))] {
        let mut g = Rig::new(rate);
        let (v, _) = g.put(0, 100, 200);
        set_speed(&mut g.p, g.s, v, speed, false, true, false, true).unwrap();
        let mut r = g.p.clone();
        set_speed(&mut r, g.s, v, speed, true, true, false, true).unwrap();
        let n = Even { rate, count: 1000 };
        let (c, d) = (g.c(v).clone(), r.sequences[&g.s].clip(v).unwrap().clone());
        let frames = rate.to_frame(c.dur);
        // the picture at k forwards is the one at the mirrored moment backwards
        let place = |m: Mix| m.frame as f64 + (m.other - m.frame) as f64 * m.weight;
        for k in 1..frames {
            let a = place(g.p.shown(&c, TrackKind::Video, rate.from_frame(k)).mix(&n));
            // the first instant of a mirrored frame is the end of the original one
            let b = place(r.shown(&d, TrackKind::Video, rate.from_frame(frames - k)).mix(&n)) + 1.0;
            assert!((a - b).abs() < 1e-3, "{speed} {rate} frame {k}: {a} {b}");
        }
    }
}
