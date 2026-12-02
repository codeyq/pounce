//! Outlines of effects that move, and what tracks them, are of the picture that they lie on: at another speed, backwards, in a freeze and on another clip they are
//! where they were on it.
use pn_base::*;
use pn_model::vector::{VPoint, VShape, VState};
use pn_model::*;
use std::sync::Arc;

const R: FrameRate = FrameRate { num: 25, den: 1 };
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn outline(x: f32) -> Vec<VPoint> {
    vec![VPoint::corner(x, 0.1), VPoint::corner(x + 0.1, 0.1), VPoint::corner(x, 0.2)]
}
/// Clip 30 [50..150) of V1 with an effect whose outline goes from 0.1 to 0.5, stands, jumps to 0.8, and which is tracked besides; clip 31 [200..300).
fn project() -> Project {
    let mut p = Project { next_id: 500, ..Default::default() };
    let v = VideoStream { width: 64, height: 64, rate: R, frames: 1500, duration: Time::SECOND * 60, ..Default::default() };
    p.add_media(MediaItem { id: 7, info: MediaInfo { duration: Time::SECOND * 60, video: vec![v], ..Default::default() }, ..Default::default() });
    let mut e = Effect::new(90, "gaussian_blur");
    let at = |n: i64, x: f32, interp| VState { t: f(n), interp, points: outline(x), expand: x * 10.0 };
    e.masks.push(Arc::new(VShape { id: 91, states: vec![at(10, 0.1, Interp::Linear), at(40, 0.5, Interp::Hold), at(60, 0.8, Interp::Linear), at(80, 0.2, Interp::Linear)], ..Default::default() }));
    let keys = vec![Keyframe::new(f(0), 0.0), Keyframe::new(f(100), 90.0)];
    e.mask_params.set_keys(schemas::window(), "rotation", keys).unwrap();
    let c = Clip { id: 30, media: 7, start: f(50), dur: f(100), src_in: f(500), fx: vec![e], ..Default::default() };
    let d = Clip { id: 31, media: 7, start: f(200), dur: f(100), src_in: f(500), key_origin: f(1000), ..Default::default() };
    let t = Track { id: 20, clips: vec![Arc::new(c), Arc::new(d)], ..Default::default() };
    p.sequences.insert(5, Arc::new(Sequence { id: 5, rate: R, width: 64, height: 64, video: vec![Arc::new(t)], ..Default::default() }));
    p
}
fn clip(p: &Project, id: Id) -> Arc<Clip> {
    p.seq(5).unwrap().clip(id).unwrap().clone()
}
/// Of the moment of the source: the outline, how wide it is, the rotation.
fn of(c: &Clip, t: Time) -> (Vec<VPoint>, f32, f32) {
    let l = c.local_time(t);
    let e = &c.fx[0];
    (e.masks[0].at(l), e.masks[0].expand_at(l), e.mask_params.float(schemas::window(), "rotation", l))
}
#[track_caller]
fn near(a: &(Vec<VPoint>, f32, f32), b: &(Vec<VPoint>, f32, f32), what: &str) {
    let x = |v: &(Vec<VPoint>, f32, f32)| v.0[0].p[0];
    assert!((x(a) - x(b)).abs() < 2e-3 && (a.1 - b.1).abs() < 2e-2 && (a.2 - b.2).abs() < 0.2, "{what}: {} {} {} and {} {} {}", x(a), a.1, a.2, x(b), b.1, b.2);
}
/// Every frame of the source that both show has the same outline on it.
#[track_caller]
fn same_content(was: &Clip, now: &Clip, what: &str) {
    let mut n = 0;
    for k in 0..R.to_frame(now.dur) {
        let t = now.start + f(k) + Time(FLICKS / 50);
        let src = now.source_time(t);
        let Some(at) = was.moments(src).first().copied() else { continue };
        near(&of(now, t), &of(was, at), &format!("{what}, frame {k}"));
        n += 1;
    }
    assert!(n > 20, "{what}: {n}");
}
#[test]
fn outlines_stay_on_the_picture() {
    for (speed, back) in [(2.0, false), (0.5, false), (1.0, true), (1.6, true)] {
        let mut p = project();
        let was = clip(&p, 30);
        edit::set_speed(&mut p, 5, 30, speed, back, true, false, true).unwrap();
        same_content(&was, &clip(&p, 30), &format!("{speed} {back}"));
        // and back again
        edit::set_speed(&mut p, 5, 30, 1.0, false, true, false, true).unwrap();
        same_content(&was, &clip(&p, 30), &format!("{speed} {back} and back"));
        let bad = pn_model::validate::validate(&p);
        assert!(bad.is_empty(), "{bad:?}");
    }
}
/// What stands still has its outline standing still, as it is on that frame.
#[test]
fn a_freeze_has_an_outline_that_stands_still() {
    let mut p = project();
    let was = clip(&p, 30);
    let id = edit::insert_freeze(&mut p, 5, 30, f(75), f(30)).unwrap();
    let c = clip(&p, id);
    let want = of(&was, f(75));
    for k in [0, 10, 29] {
        near(&of(&c, c.start + f(k)), &want, &format!("{k}"));
    }
    // what goes on behind it goes on
    let right = p.seq(5).unwrap().track(20).unwrap().clips.iter().find(|c| c.start == f(105)).unwrap().clone();
    near(&of(&right, f(110)), &of(&was, f(80)), "behind");
}
/// On another clip it counts from its head, as the keyframes beside it do.
#[test]
fn copied_effects_take_their_outlines_along() {
    let mut p = project();
    let was = clip(&p, 30);
    let payload = edit::copy_clips(&p, 5, &[30]).unwrap();
    edit::paste_attributes(&mut p, 5, &payload, &[31], &edit::PasteAttrs { fx: true, ..Default::default() }).unwrap();
    let c = clip(&p, 31);
    for k in 0..100 {
        near(&of(&c, f(200 + k)), &of(&was, f(50 + k)), &format!("{k}"));
    }
}
/// Two parts whose outlines are keyed and go on elsewhere are no one clip.
#[test]
fn parts_with_keyed_outlines_are_told_apart() {
    let mut p = project();
    p.clip_mut(5, 30).unwrap().fx[0].mask_params = ParamSet::default();
    let right = edit::split_clip(&mut p, 5, 30, f(90), true).unwrap();
    let mut q = p.clone();
    edit::join_through(&mut q, 5, 30).unwrap();
    assert_eq!(clip(&q, 30).dur, f(100));
    // with its keyframes elsewhere
    p.clip_mut(5, right).unwrap().key_origin += f(7);
    let e = edit::join_through(&mut p, 5, 30).unwrap_err();
    assert!(format!("{e:#}").contains("different settings"), "{e:#}");
}
/// A clip whose keyframes go with its edges, or by its length, takes its outlines along: where the rotation of the tracking is, the outline is.
#[test]
fn outlines_go_with_edges_and_lengths_as_keyframes_do() {
    for how in [KeysGo::Edges, KeysGo::Stretch] {
        let mut p = project();
        {
            let c = p.clip_mut(5, 30).unwrap();
            c.keys_go = how;
            // (an outline and a tracking that say the same: ten degrees for each tenth)
            let at = |n: i64, x: f32| VState { t: f(n), interp: Interp::Linear, points: outline(x), ..Default::default() };
            c.fx[0].masks[0] = Arc::new(VShape { id: 91, states: vec![at(10, 0.1), at(30, 0.3), at(90, 0.9)], ..Default::default() });
            c.fx[0].mask_params.set_keys(schemas::window(), "rotation", vec![Keyframe::new(f(10), 10.0), Keyframe::new(f(30), 30.0), Keyframe::new(f(90), 90.0)]).unwrap();
        }
        let was = clip(&p, 30);
        for (head, by) in [(false, -20), (true, 10), (false, 30), (true, -10), (false, -10)] {
            edit::trim_set(&mut p, 5, &[(30, head)], edit::TrimBy::Edge, f(by), true).unwrap();
            let c = clip(&p, 30);
            for k in 0..R.to_frame(c.dur) {
                let (o, _, deg) = of(&c, c.start + f(k));
                assert!((o[0].p[0] * 100.0 - deg).abs() < 0.2, "{how:?} {head} {by}, frame {k}: {} and {deg}", o[0].p[0]);
            }
        }
        let c = clip(&p, 30);
        assert_eq!(c.dur, was.dur);
        for k in 0..100 {
            near(&of(&c, f(50 + k)), &of(&was, f(50 + k)), &format!("{how:?}, {k}"));
        }
    }
}
/// An outline that alone has keyframes is looked at as they are: shorter than what its states need on both sides, the clip has them by its length.
#[test]
fn outlines_alone_share_what_there_is() {
    let short = |tracked: bool| {
        let mut p = project();
        let c = p.clip_mut(5, 30).unwrap();
        c.keys_go = KeysGo::Edges;
        let at = |n: i64, x: f32| VState { t: f(n), interp: Interp::Linear, points: outline(x), ..Default::default() };
        c.fx[0].masks[0] = Arc::new(VShape { id: 91, states: vec![at(10, 0.1), at(30, 0.3), at(90, 0.9)], ..Default::default() });
        c.fx[0].mask_params = ParamSet::default();
        if tracked {
            c.fx[0].mask_params.set_keys(schemas::window(), "rotation", vec![Keyframe::new(f(10), 10.0), Keyframe::new(f(30), 30.0), Keyframe::new(f(90), 90.0)]).unwrap();
        }
        edit::trim_set(&mut p, 5, &[(30, false)], edit::TrimBy::Edge, -f(70), true).unwrap();
        let c = clip(&p, 30);
        c.fx[0].masks[0].states.iter().map(|s| s.t).collect::<Vec<_>>()
    };
    let alone = short(false);
    assert_eq!(alone, [f(3), f(9), f(27)]);
    assert_eq!(alone, short(true));
}
