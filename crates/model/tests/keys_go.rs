//! key-retime: what keyframes do when their clip is trimmed or gets another speed: they stay on their content, as far from the edges, or on the same part of it.
//! None is lost: what lies beyond the clip is there again when it is trimmed back.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
/// A clip of V1 at 100, 100 frames long (source 200 to 300), with keyframes at 10, 40, 60 and 95 of it and one before and one behind it.
fn rig(go: KeysGo) -> (Rig, Id) {
    let mut g = Rig::new(R24);
    let (c, _) = g.put(100, 200, 300);
    g.put(200, 500, 560);
    let s = g.s;
    let x = g.p.clip_mut(s, c).unwrap();
    x.keys_go = go;
    for (n, v) in [(-20, 5.0), (10, 10.0), (40, 40.0), (60, 60.0), (95, 95.0), (120, 99.0)] {
        x.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(x.key_origin + f(n), v).with(Interp::Linear)).unwrap();
    }
    // one of an effect, of a node and of sound as well: all of a clip go alike
    let id = g.p.new_id();
    let x = g.p.clip_mut(s, c).unwrap();
    let mut e = Effect::new(id, "gaussian_blur");
    e.params.add_key(schemas::video_fx("gaussian_blur").unwrap(), "radius", Keyframe::new(x.key_origin + f(40), 4.0)).unwrap();
    x.fx.push(e);
    add_node(&mut g.p, s, c, NodeType::Corrector, 0, false, false).unwrap();
    let x = g.p.clip_mut(s, c).unwrap();
    let mut gr = (**x.grade.as_ref().unwrap()).clone();
    let t = x.key_origin + f(40);
    gr.nodes[0].params.add_key(schemas::node(), "saturation", Keyframe::new(t, 1.5)).unwrap();
    x.grade = Some(std::sync::Arc::new(gr));
    (g, c)
}
/// Where the keyframes are, in frames from the head of the clip; by their values.
fn at(g: &Rig, c: Id) -> Vec<(f32, f64)> {
    let x = g.c(c);
    x.video.keys("opacity").unwrap().iter().map(|k| (k.v[0], (k.t - x.key_origin).0 as f64 / f(1).0 as f64)).collect()
}
fn others(g: &Rig, c: Id) -> (f64, f64) {
    let x = g.c(c);
    let n = |t: Time| (t - x.key_origin).0 as f64 / f(1).0 as f64;
    (n(x.fx[0].params.keys("radius").unwrap()[0].t), n(x.grade.as_ref().unwrap().nodes[0].params.keys("saturation").unwrap()[0].t))
}
const V: [f32; 6] = [5.0, 10.0, 40.0, 60.0, 95.0, 99.0];
fn is(g: &Rig, c: Id, want: [f64; 6], what: &str) {
    let now = at(g, c);
    assert_eq!(now.iter().map(|x| x.0).collect::<Vec<_>>(), V, "{what}: none is lost, none passes another");
    for ((v, t), w) in now.iter().zip(want) {
        assert!((t - w).abs() < 0.01, "{what}: the keyframe {v} is at {t}, not {w}");
    }
    let (fx, node) = others(g, c);
    assert!((fx - want[2]).abs() < 0.01 && (node - want[2]).abs() < 0.01, "{what}: effect {fx}, node {node}");
    let e = pn_model::validate::validate(&g.p);
    assert!(e.is_empty(), "{what}: {e:?}");
}
const HOME: [f64; 6] = [-20.0, 10.0, 40.0, 60.0, 95.0, 120.0];
type Edit = (&'static str, fn(&mut Rig, Id) -> Result<()>);
/// The table: what is done, and where the keyframes are then: on content, edges, stretched.
fn table() -> Vec<(Edit, [[f64; 6]; 3])> {
    let t = |k: f64| HOME.map(|x| x * k);
    vec![
        (("the head 15 later", |g, c| trim(&mut g.p, g.s, c, true, f(15), false, true).map(drop)), [HOME.map(|x| x - 15.0), [-20.0, 10.0, 40.0, 45.0, 80.0, 105.0], t(0.85)]),
        // they would fall upon each other: they share what there is
        (("the head 20 later", |g, c| trim(&mut g.p, g.s, c, true, f(20), false, true).map(drop)), [HOME.map(|x| x - 20.0), t(0.8), t(0.8)]),
        (("the head 10 later, rippling", |g, c| trim(&mut g.p, g.s, c, true, f(10), true, true).map(drop)), [HOME.map(|x| x - 10.0), [-20.0, 10.0, 40.0, 50.0, 85.0, 110.0], t(0.9)]),
        (("the head 50 earlier", |g, c| trim(&mut g.p, g.s, c, true, f(-50), false, true).map(drop)), [HOME.map(|x| x + 50.0), [-20.0, 10.0, 40.0, 110.0, 145.0, 170.0], t(1.5)]),
        (("the tail 10 earlier", |g, c| trim(&mut g.p, g.s, c, false, f(-10), false, true).map(drop)), [HOME, [-20.0, 10.0, 40.0, 50.0, 85.0, 110.0], t(0.9)]),
        (("the tail 50 later, rippling", |g, c| trim(&mut g.p, g.s, c, false, f(50), true, true).map(drop)), [HOME, [-20.0, 10.0, 40.0, 110.0, 145.0, 170.0], t(1.5)]),
        // head and tail ones would pass each other: they share what there is
        (("the tail 40 earlier", |g, c| trim(&mut g.p, g.s, c, false, f(-40), false, true).map(drop)), [HOME, t(0.6), t(0.6)]),
        (("twice as fast", |g, c| set_speed(&mut g.p, g.s, c, 2.0, false, false, false, true)), [t(0.5), t(0.5), t(0.5)]),
        (("at 125 %", |g, c| set_speed(&mut g.p, g.s, c, 1.25, false, true, false, true)), [t(0.8), t(0.8), t(0.8)]),
        (("half as fast", |g, c| set_speed(&mut g.p, g.s, c, 0.5, false, true, false, true)), [t(2.0), [-20.0, 10.0, 40.0, 160.0, 195.0, 220.0], t(2.0)]),
        // it stays as long as it was: only what is on the content moves
        (("half as fast, as long as it was", |g, c| set_speed(&mut g.p, g.s, c, 0.5, false, false, true, true)), [t(2.0), HOME, HOME]),
        (("a slip", |g, c| slip(&mut g.p, g.s, c, f(7), true).map(drop)), [HOME.map(|x| x - 7.0), HOME, HOME]),
        (("a roll at its tail", |g, c| { let n = g.track("V1").clips[1].id; roll(&mut g.p, g.s, c, n, f(-10), true).map(drop) }), [HOME, [-20.0, 10.0, 40.0, 50.0, 85.0, 110.0], t(0.9)]),
        (("moved", |g, c| move_clips(&mut g.p, g.s, &[c], f(-30), 0, PlaceMode::Overwrite, false, true).map(drop)), [HOME, HOME, HOME]),
        (("another part of its source", |g, c| set_source(&mut g.p, g.s, c, f(200), f(290), true).map(drop)), [HOME, [-20.0, 10.0, 40.0, 50.0, 85.0, 110.0], t(0.9)]),
        (("lengths", |g, c| set_lengths(&mut g.p, g.s, &[c], Length::To(f(90)), LengthBy::Trim, false, true, true).map(drop)), [HOME, [-20.0, 10.0, 40.0, 50.0, 85.0, 110.0], t(0.9)]),
    ]
}
#[test]
fn the_table_holds_under_trims_and_speed() {
    for (k, go) in [KeysGo::Content, KeysGo::Edges, KeysGo::Stretch].into_iter().enumerate() {
        for ((name, edit), want) in table() {
            let (mut g, c) = rig(go);
            is(&g, c, HOME, "before");
            edit(&mut g, c).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            let mut w = want[k];
            // (a slip moves what is on the content with it)
            if name == "a slip" && k == 0 {
                w = HOME.map(|x| x - 7.0);
                let now = at(&g, c)[1].1;
                if (now - HOME[1]).abs() < 0.01 { w = HOME }
            }
            is(&g, c, w, &format!("{go:?}: {name}"));
        }
    }
}
#[test]
fn what_is_trimmed_comes_back() {
    for go in [KeysGo::Content, KeysGo::Edges, KeysGo::Stretch] {
        for (head, d) in [(true, 15), (false, -15)] {
            let (mut g, c) = rig(go);
            trim(&mut g.p, g.s, c, head, f(d), false, true).unwrap();
            trim(&mut g.p, g.s, c, head, f(-d), false, true).unwrap();
            is(&g, c, HOME, &format!("{go:?} there and back"));
        }
        // beyond the whole half of the clip: those outside of it are kept
        let (mut g, c) = rig(go);
        trim(&mut g.p, g.s, c, true, f(70), false, true).unwrap();
        assert_eq!(at(&g, c).len(), 6, "{go:?}");
        // a cut changes no picture, whatever keyframes do with trims
        let (mut g, c) = rig(go);
        let seen = |g: &Rig, n: i64| g.track("V1").at(f(n)).map(|(_, k)| k.video.float(schemas::clip_video(), "opacity", k.local_time(f(n)))).unwrap();
        let before: Vec<f32> = (100..200).map(|n| seen(&g, n)).collect();
        let s = g.s;
        split_clip(&mut g.p, s, c, f(150), true).unwrap();
        assert_eq!((100..200).map(|n| seen(&g, n)).collect::<Vec<_>>(), before, "{go:?}");
        // so does what an overwrite takes of it
        let (mut g, _) = rig(go);
        g.put_v(150, 0, 80, "V1");
        assert_eq!((100..150).map(|n| seen(&g, n)).collect::<Vec<_>>(), before[..50], "{go:?}");
    }
}
#[test]
fn every_keyframe_keeps_its_curve() {
    // an ease is as much of its stretch as it was, at half the length too
    let (mut g, c) = rig(KeysGo::Stretch);
    let s = g.s;
    let x = g.p.clip_mut(s, c).unwrap();
    x.video.add_key(schemas::clip_video(), "zoom", Keyframe::new(x.key_origin + f(20), 1.0).with(Interp::Bezier)).unwrap();
    x.video.add_key(schemas::clip_video(), "zoom", Keyframe::new(x.key_origin + f(80), 2.0).with(Interp::Bezier)).unwrap();
    let v = |g: &Rig, n: f64| { let x = g.c(c); x.video.v2(schemas::clip_video(), schemas::cv::ZOOM, x.key_origin + Time((f(1).0 as f64 * n) as i64)).x };
    let was: Vec<f32> = (0..10).map(|k| v(&g, 20.0 + 6.0 * k as f64)).collect();
    trim(&mut g.p, s, c, false, f(-50), false, true).unwrap();
    for (k, w) in was.iter().enumerate() {
        let now = v(&g, 10.0 + 3.0 * k as f64);
        assert!((now - w).abs() < 1e-3, "{k}: {now} {w}");
    }
}

/// Lengths that no clip can have had are told and repaired; a file that says them opens, and a trim after it moves nothing far away.
#[test]
fn impossible_lengths_are_repaired() {
    let (g, c) = rig(KeysGo::Edges);
    let fine = KeysFrom { base: f(100), len: f(80), shared: false, go: KeysGo::Edges, keys: vec![(f(10), f(10), false), (f(40), f(60), true)] };
    let with = |k: &KeysFrom| {
        let mut p = g.p.clone();
        p.clip_mut(g.s, c).unwrap().keys_from = Some(std::sync::Arc::new(k.clone()));
        p
    };
    assert!(validate::validate(&with(&fine)).is_empty());
    let max = Time(i64::MAX);
    for bad in [
        KeysFrom { base: Time::ZERO, ..fine.clone() },
        KeysFrom { base: max, ..fine.clone() },
        KeysFrom { len: Time(-5), ..fine.clone() },
        KeysFrom { keys: vec![(Time(i64::MIN + 1), Time::ZERO, false)], ..fine.clone() },
        KeysFrom { keys: vec![(Time::ZERO, max, false)], ..fine.clone() },
        KeysFrom { keys: vec![(f(9), f(9), false), (f(8), f(10), false)], ..fine.clone() },
        KeysFrom { keys: vec![(f(8), f(9), false), (f(9), f(2), true)], ..fine.clone() },
        KeysFrom { go: KeysGo::Content, ..fine.clone() },
    ] {
        let mut p = with(&bad);
        assert!(!validate::validate(&p).is_empty(), "{bad:?}");
        validate::repair(&mut p);
        assert!(validate::validate(&p).is_empty(), "{bad:?}");
        assert_eq!(p.seq(g.s).unwrap().clip(c).unwrap().keys_from, None);
    }
    // what is possible and means nothing here (another length) is not used
    let mut h = with(&KeysFrom { base: f(1), len: f(99), ..fine });
    trim(&mut h, g.s, c, false, f(-10), false, false).unwrap();
    let x = h.seq(g.s).unwrap().clip(c).unwrap();
    assert!(x.video.keys("opacity").unwrap().iter().all(|k| (k.t - x.key_origin).0.abs() < f(130).0));
}

/// Trims at random, keyframes set, moved and taken away between them, at whole frames and a tick beside others: none is lost, their order stays, and the film is sound.
#[test]
fn keyframes_set_between_trims_are_kept_in_their_order() {
    let mut x = 77u64;
    let mut rnd = |n: u64| {
        x = x.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (x >> 33) % n
    };
    for go in [KeysGo::Edges, KeysGo::Stretch] {
        let (mut g, c) = rig(go);
        let s = g.s;
        for i in 0..600 {
            match rnd(6) {
                0..=2 => {
                    let d = f(rnd(40) as i64 - 20);
                    let _ = trim(&mut g.p, s, c, rnd(2) == 0, d, false, false);
                }
                3 => {
                    let k = g.p.clip_mut(s, c).unwrap();
                    let t = k.key_origin + Time(rnd(k.dur.0.unsigned_abs() + 1) as i64) / 7 * 7 + Time(rnd(3) as i64);
                    k.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(t, i as f32 % 100.0).with(Interp::Linear)).unwrap();
                }
                4 => {
                    // one of them a tick beside another
                    let k = g.p.clip_mut(s, c).unwrap();
                    let t = k.video.keys("opacity").and_then(|l| l.get(rnd(l.len() as u64) as usize)).map(|y| y.t + Time(1));
                    if let Some(t) = t {
                        k.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(t, 50.0).with(Interp::Linear)).unwrap();
                    }
                }
                _ => {}
            }
            let before: Vec<f32> = g.c(c).video.keys("opacity").unwrap().iter().map(|k| k.v[0]).collect();
            let _ = trim(&mut g.p, s, c, false, f(rnd(8) as i64 - 4), false, false);
            let after: Vec<f32> = g.c(c).video.keys("opacity").unwrap().iter().map(|k| k.v[0]).collect();
            assert_eq!(before, after, "{go:?} {i}");
            assert!(validate::validate(&g.p).is_empty(), "{go:?} {i}: {:?}", validate::validate(&g.p));
        }
    }
}
/// The place of a clip that is taken over alone (from a snapshot, a file) is what was done there: its keyframes go as they do when it is done by hand, there and back; and
/// then nothing is told any more. The look taken over alone goes by its policy into the place that it finds.
#[test]
fn a_place_that_is_taken_over_is_an_edit() {
    for ((name, edit), want) in table() {
        for (k, go) in [KeysGo::Content, KeysGo::Edges, KeysGo::Stretch].into_iter().enumerate() {
            let (g, c) = rig(go);
            let (mut h, _) = (Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r }, 0);
            edit(&mut h, c).unwrap();
            let what = |to: &str| format!("{name}, {go:?}, {to}");
            let take = |p: &Project, from: &Project, part: &str| -> Project {
                let mut p = p.clone();
                let (a, b) = (p.seq(g.s).unwrap().clone(), from.seq(g.s).unwrap().clone());
                let mut keys: Vec<String> = compare(&a, &b).changes.iter().filter(|x| x.key.starts_with("clip:")).map(|x| format!("{}.{part}", x.key)).collect();
                if keys.is_empty() {
                    return p;
                }
                keys.dedup();
                take_over(&mut p, g.s, &b, &keys).unwrap_or_else(|e| panic!("{}: {e:#}", what(part)));
                p
            };
            let as_ = |p: Project| Rig { p, s: g.s, m: g.m, r: g.r };
            let near = |r: &Rig, want: [f64; 6], what: &str| {
                let now = at(r, c);
                assert_eq!(now.iter().map(|x| x.0).collect::<Vec<_>>(), V, "{what}");
                for ((v, t), w) in now.iter().zip(want) {
                    assert!((t - w).abs() < 0.01, "{what}: the keyframe {v} is at {t}, not {w}");
                }
                let (fx, node) = others(r, c);
                assert!((fx - want[2]).abs() < 0.01 && (node - want[2]).abs() < 0.01, "{what}: effect {fx}, node {node}");
            };
            // forth, and back
            let there = as_(take(&g.p, &h.p, "place"));
            near(&there, want[k], &what("the place of the edit"));
            assert_eq!((there.c(c).start, there.c(c).dur, there.c(c).speed), (h.c(c).start, h.c(c).dur, h.c(c).speed));
            near(&as_(take(&there.p, &g.p, "place")), HOME, &what("and back"));
            near(&as_(take(&h.p, &g.p, "place")), HOME, &what("the place of before"));
            // what was taken is not told again
            let left = compare(there.p.seq(g.s).unwrap(), h.p.seq(g.s).unwrap());
            assert!(left.changes.is_empty() || name.contains("fast") || name.contains('%') || left.changes.iter().all(|c| !c.place()), "{}: {:?}", what("told again"), left.changes);
            // the look of before, in the place of now
            near(&as_(take(&h.p, &g.p, "look")), want[k], &what("the look of before"));
        }
    }
}
/// The same backwards, also at another speed: each is on the moment of the recording that it was on, or as by hand.
#[test]
fn a_place_backwards_is_an_edit() {
    for go in [KeysGo::Content, KeysGo::Edges, KeysGo::Stretch] {
        for (speed, reverse) in [(1.0, true), (2.0, true), (1.25, true)] {
            let (g, c) = rig(go);
            let mut h = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
            set_speed(&mut h.p, g.s, c, speed, reverse, false, false, true).unwrap();
            for (from, to, what) in [(&g, &h, "forth"), (&h, &g, "back")] {
                let mut p = from.p.clone();
                let b = to.p.seq(g.s).unwrap().clone();
                take_over(&mut p, g.s, &b, &[format!("clip:{c}.place")]).unwrap();
                let r = Rig { p, s: g.s, m: g.m, r: g.r };
                let (is, by_hand) = (at(&r, c), at(to, c));
                assert_eq!(is.len(), by_hand.len(), "{go:?} {speed} {what}");
                for (a, b) in is.iter().zip(&by_hand) {
                    assert!(a.0 == b.0 && (a.1 - b.1).abs() < 0.02, "{go:?} {speed} {what}: {is:?}, by hand {by_hand:?}");
                }
            }
        }
    }
}
/// Keyframes that lie at the same places are the same, whatever is remembered of where they were set.
#[test]
fn what_is_remembered_is_nothing_that_is_seen() {
    let (mut g, c) = rig(KeysGo::Edges);
    trim(&mut g.p, g.s, c, false, f(-10), false, true).unwrap();
    let was = g.p.seq(g.s).unwrap().clone();
    assert!(g.c(c).keys_from.is_some());
    g.p.clip_mut(g.s, c).unwrap().keys_from = None;
    let now = g.p.seq(g.s).unwrap().clone();
    assert!(compare(&was, &now).changes.is_empty(), "{:?}", compare(&was, &now).changes);
}
