//! key-curves, the split of the axes: every axis of a vector has keyframes of its own (times, values, ways between them), as a parameter by its name; what is done to
//! one changes no other; everything that moves keyframes moves them too; a file keeps them, and an earlier version reads what is nearest.
use pn_base::*;
use pn_model::params::{Keyframe, axis_of, axis_schema, eval_keys};
use pn_model::*;
use serde_json::json;

const S: i64 = FLICKS;
fn at(i: i64) -> Time {
    Time(S * i / 250)
}
/// A thousand times, before the first key and behind the last one too.
fn times() -> impl Iterator<Item = Time> {
    (-100..900).map(at)
}
fn key(t: f64, v: [f32; 2], i: Interp) -> Keyframe {
    let mut k = Keyframe { t: Time::from_secs(t), v: [v[0], v[1], 0.0, 0.0], ..Keyframe::new(Time::ZERO, 0.0) }.with(i);
    if i == Interp::Bezier {
        k.ease = [0.6, -0.2, 0.3, 1.3]
    }
    if i == Interp::Spline {
        (k.ease, k.h) = ([0.2, 0.0, 0.7, 1.0], [[40.0, -10.0, 0.0, 0.0], [-25.0, 30.0, 0.0, 0.0]])
    }
    k
}
fn moved() -> ParamSet {
    let mut p = ParamSet::default();
    let ks = [(0.0, [0.0, 0.0], Interp::Linear), (0.5, [100.0, -40.0], Interp::Bezier), (1.0, [60.0, 80.0], Interp::Spline), (1.6, [-30.0, 20.0], Interp::Hold), (2.1, [10.0, 10.0], Interp::Bounce), (3.0, [200.0, 120.0], Interp::Linear)];
    p.set_keys(schemas::clip_video(), "position", ks.into_iter().map(|(t, v, i)| key(t, v, i)).collect()).unwrap();
    p
}
fn pos(p: &ParamSet, t: Time) -> [f32; 2] {
    let v = p.value(schemas::clip_video(), "position", t);
    [v[0], v[1]]
}
fn same(a: &ParamSet, b: &ParamSet, what: &str) {
    for t in times() {
        let (x, y) = (pos(a, t), pos(b, t));
        assert!((0..2).all(|c| (x[c] - y[c]).abs() < 2e-3), "{what} at {}: {x:?} {y:?}", t.secs());
    }
}
fn edit(p: &mut ParamSet, id: &str, f: impl Fn(&mut ParamSet, &'static ParamSchema)) {
    let s = schemas::clip_video();
    let (i, c) = axis_of(s, id).unwrap();
    let (mut one, table) = p.axis(s, i, c).unwrap();
    f(&mut one, table);
    p.put_axis(s, i, c, &one).unwrap();
}
#[test]
fn separating_changes_nothing_and_every_axis_is_its_own() {
    let s = schemas::clip_video();
    let whole = moved();
    let mut p = whole.clone();
    p.separate(s, "position").unwrap();
    assert!(p.split("position") && p.animated("position"));
    for t in times() {
        assert_eq!(pos(&p, t), pos(&whole, t), "at {}", t.secs());
    }
    // the whole still has all the times
    let t = |p: &ParamSet| p.keys("position").unwrap().iter().map(|k| k.t).collect::<Vec<_>>();
    assert_eq!(t(&p), t(&whole));
    // one key of y moves, one goes, one comes, its way changes: x is as it was, to the bit
    let x = |p: &ParamSet, t: Time| pos(p, t)[0];
    let before: Vec<f32> = times().map(|t| x(&p, t)).collect();
    edit(&mut p, "position_y", |one, table| {
        assert!(one.remove_key("position_y", Time::from_secs(0.5), Time(1)));
        one.add_key(table, "position_y", Keyframe::new(Time::from_secs(0.8), -300.0)).unwrap();
        let mut k = one.keys("position_y").unwrap().to_vec();
        k[1].interp = Interp::Hold;
        one.set_keys(table, "position_y", k).unwrap();
    });
    let after: Vec<f32> = times().map(|t| x(&p, t)).collect();
    assert_eq!(before, after);
    assert_eq!(pos(&p, Time::from_secs(0.9))[1], -300.0, "held");
    let own = |p: &ParamSet, c: usize| p.axes("position").unwrap()[c].iter().map(|k| k.t.secs()).collect::<Vec<_>>();
    assert_eq!((own(&p, 0), own(&p, 1)), (vec![0.0, 0.5, 1.0, 1.6, 2.1, 3.0], vec![0.0, 0.8, 1.0, 1.6, 2.1, 3.0]));
    // what reads the parameter as a whole has both, with the values there
    assert_eq!(t(&p).len(), 7);
    for k in p.keys("position").unwrap().iter() {
        assert_eq!([k.v[0], k.v[1]], pos(&p, k.t));
    }
    // as a parameter of its own each axis is evaluated as the whole is
    for (c, id) in ["position_x", "position_y"].into_iter().enumerate() {
        let (i, n) = axis_of(s, id).unwrap();
        let (one, table) = p.axis(s, i, n).unwrap();
        assert_eq!((n, table.defs.len(), table.defs[0].id), (c, 1, id));
        for t in times() {
            assert_eq!(one.f(table, 0, t), pos(&p, t)[c]);
        }
    }
    // an axis whose keyframes are all gone stands at its last one
    edit(&mut p, "position_x", |one, _| {
        for t in [0.0, 0.5, 1.0, 1.6, 2.1, 3.0] {
            one.remove_key("position_x", Time::from_secs(t), Time(1));
        }
    });
    assert!(times().all(|t| x(&p, t) == 200.0) && p.split("position"));
    edit(&mut p, "position_y", |one, table| one.clear_keys(table, "position_y", Time::from_secs(0.9)));
    assert!(!p.split("position") && !p.animated("position") && pos(&p, Time::ZERO) == [200.0, -300.0], "nothing moves: a value");
}
#[test]
fn places_are_keyed_on_all_axes_and_parts_on_theirs() {
    let s = schemas::clip_video();
    let mut p = moved();
    p.separate(s, "position").unwrap();
    let n = |p: &ParamSet| p.axes("position").unwrap().iter().map(Vec::len).collect::<Vec<_>>();
    assert_eq!(n(&p), [6, 6]);
    p.set_json(s, "position", &json!([7, 9]), Some(Time::from_secs(2.5))).unwrap();
    assert_eq!((n(&p), pos(&p, Time::from_secs(2.5))), (vec![7, 7], [7.0, 9.0]));
    let y = pos(&p, Time::from_secs(2.7))[1];
    p.set_json(s, "position", &json!([55, null]), Some(Time::from_secs(2.7))).unwrap();
    assert_eq!((n(&p), pos(&p, Time::from_secs(2.7))), (vec![8, 7], [55.0, y]), "the other one has no key there");
    // a key that is there takes the value and keeps how it goes on
    p.set_json(s, "position", &json!([11, 12]), Some(Time::from_secs(1.0))).unwrap();
    assert_eq!((n(&p), p.axes("position").unwrap()[0][2].interp), (vec![8, 7], Interp::Spline));
    // a keyframe of the whole is one of every axis
    p.add_key(s, "position", Keyframe::vec(Time::from_secs(2.9), [21.0, 22.0, 0.0, 0.0])).unwrap();
    assert_eq!((n(&p), pos(&p, Time::from_secs(2.9))), (vec![9, 8], [21.0, 22.0]));
    // a whole list, a value and nothing at all take the axes away
    for v in [json!({"keys": [{"t": 0, "v": [1, 2]}]}), json!([3, 4]), json!(null)] {
        let mut q = p.clone();
        q.set_json(s, "position", &v, None).unwrap();
        assert!(!q.split("position"), "{v}");
    }
    // of one number, of a path and of nothing there are none
    let mut q = ParamSet::default();
    q.add_key(s, "opacity", Keyframe::new(Time::ZERO, 50.0)).unwrap();
    assert!(q.separate(s, "opacity").unwrap_err().to_string().contains("one number"));
    assert!(q.separate(s, "position").unwrap_err().to_string().contains("no keyframes"));
    let mut q = moved();
    let mut k = q.keys("position").unwrap().to_vec();
    k[0].interp = Interp::Path;
    q.set_keys(s, "position", k).unwrap();
    assert!(q.separate(s, "position").unwrap_err().to_string().contains("path"));
}
#[test]
fn what_moves_keyframes_moves_those_of_the_axes() {
    let s = schemas::clip_video();
    let whole = moved();
    let mut p = whole.clone();
    p.separate(s, "position").unwrap();
    type Change = (&'static str, fn(&mut ParamSet));
    let all: [Change; 5] = [
        ("shifted", |p| p.map_key_times(|t| t + Time::from_secs(0.3))),
        ("twice as fast", |p| p.retime_keys(|t| Time(t.0 / 2), false)),
        ("backwards", |p| p.retime_keys(|t| Time::from_secs(3.0) - t, true)),
        ("at another size", |p| drop(p.map_values(schemas::clip_video(), "position", Time::ZERO, &|_, v| [v[0] * 0.5, v[1] * 2.0, 0.0, 0.0]))),
        ("repeated", |p| p.set_around(schemas::clip_video(), "position", pn_model::params::Around { before: Again::Stay, after: Again::PingPong }).unwrap()),
    ];
    for (what, f) in all {
        let (mut a, mut b) = (whole.clone(), p.clone());
        f(&mut a);
        f(&mut b);
        assert!(b.split("position"));
        same(&a, &b, what);
        // the list of the whole is at the same times
        assert_eq!(a.keys("position").unwrap().len(), b.keys("position").unwrap().len(), "{what}");
    }
}
#[test]
fn a_file_keeps_them_and_an_earlier_version_reads_the_nearest() {
    let s = schemas::clip_video();
    let mut p = moved();
    p.separate(s, "position").unwrap();
    edit(&mut p, "position_x", |one, table| one.add_key(table, "position_x", Keyframe::new(Time::from_secs(0.2), -70.0)).unwrap());
    edit(&mut p, "position_y", |one, table| one.clear_keys(table, "position_y", Time::from_secs(1.0)));
    let text = serde_json::to_value(&p).unwrap();
    assert_eq!(text["position"]["axes"].as_array().map(Vec::len), Some(2), "{text}");
    assert!(text["position"]["axes"][1].is_number(), "{text}");
    let back: ParamSet = serde_json::from_value(text.clone()).unwrap();
    assert_eq!(back, p);
    for t in times() {
        assert_eq!(pos(&back, t), pos(&p, t));
    }
    // what an earlier version reads: the values at every keyframe of both
    let mut old = text.clone();
    old["position"].as_object_mut().unwrap().remove("axes");
    let old: ParamSet = serde_json::from_value(old).unwrap();
    assert!(!old.split("position"));
    for k in p.keys("position").unwrap().iter() {
        assert_eq!(pos(&old, k.t), pos(&p, k.t));
    }
    // a parameter without axes of its own stands in the file as ever
    assert!(serde_json::to_value(moved()).unwrap()["position"].get("axes").is_none());
    // damaged: the keyframes of the whole
    for bad in [json!([1]), json!("x"), json!([[[5, 1], [3, 2]], 0]), json!([[[0, [1, 2]]], 0])] {
        let mut t = text.clone();
        t["position"]["axes"] = bad.clone();
        let q: ParamSet = serde_json::from_value(t).unwrap();
        assert!(!q.split("position") && q.animated("position"), "{bad}");
    }
    // as agents see it and give it back
    let view = p.to_view(s, None);
    let mut q = ParamSet::default();
    q.set_json(s, "position", &view["position"], None).unwrap();
    assert_eq!(q, p, "{view}");
    assert_eq!(view["position"]["axis_names"], json!(["x", "y"]));
}
#[test]
fn united_they_do_what_they_did_where_that_is_one_way() {
    let s = schemas::clip_video();
    let whole = moved();
    let mut p = whole.clone();
    p.separate(s, "position").unwrap();
    assert_eq!(p.unite(s, "position").unwrap(), 0);
    assert_eq!(p, whole, "nothing was done in between");
    // a straight axis with more keys than the other: straight
    let mut p = ParamSet::default();
    p.set_keys(s, "position", vec![key(0.0, [0.0, 0.0], Interp::Linear), key(2.0, [100.0, 60.0], Interp::Linear)]).unwrap();
    p.separate(s, "position").unwrap();
    edit(&mut p, "position_x", |one, table| one.add_key(table, "position_x", Keyframe::new(Time::from_secs(0.5), 90.0)).unwrap());
    let was = p.clone();
    assert_eq!(p.unite(s, "position").unwrap(), 0);
    assert_eq!((p.keys("position").unwrap().len(), p.split("position")), (3, false));
    same(&was, &p, "linear");
    // two ways between the same times: straight, and that is said
    let mut p = was.clone();
    edit(&mut p, "position_y", |one, table| {
        let mut k = one.keys("position_y").unwrap().to_vec();
        k[0] = k[0].with(Interp::Bounce);
        one.set_keys(table, "position_y", k).unwrap()
    });
    let was = p.clone();
    assert!(p.unite(s, "position").unwrap() > 0);
    for k in was.keys("position").unwrap().iter() {
        assert_eq!(pos(&p, k.t), pos(&was, k.t), "the keyframes themselves");
    }
    assert!(p.unite(s, "position").unwrap_err().to_string().contains("no keyframes of their own"));
}
/// Names of axes of every vector of every table: one parameter has one name, none is another parameter, and the table of one says what the axis is.
#[test]
fn every_vector_has_axes_by_name() {
    let mut n = 0;
    let own = [schemas::clip_video(), schemas::node(), schemas::window(), schemas::title(), schemas::track_audio()];
    for s in own.into_iter().chain(schemas::VIDEO_FX).chain(schemas::GENERATORS).chain(schemas::TRANSITIONS) {
        for (i, d) in s.defs.iter().enumerate() {
            for c in 0..d.ty.comps().max(1) {
                if d.ty.comps() < 2 {
                    assert_eq!(axis_of(s, &format!("{}_x", d.id)).filter(|x| x.0 == i), None);
                    continue;
                }
                let one = &axis_schema(s, i, c).defs[0];
                if s.find(one.id).is_some() {
                    continue;
                }
                assert_eq!(axis_of(s, one.id), Some((i, c)), "{} {}", s.id, one.id);
                assert_eq!((one.def[0], one.min, one.max, one.unit, one.group), (d.def[c], d.min, d.max, d.unit, d.group));
                assert!(std::ptr::eq(axis_schema(s, i, c), axis_schema(s, i, c)));
                n += 1;
            }
        }
    }
    assert!(n > 150, "{n}");
    let _ = eval_keys;
}

/// Axes with times and ways of their own.
fn own() -> ParamSet {
    let mut p = moved();
    p.separate(schemas::clip_video(), "position").unwrap();
    edit(&mut p, "position_y", |one, table| {
        let mut k = one.keys("position_y").unwrap().to_vec();
        k.iter_mut().for_each(|k| k.t = Time(k.t.0 * 4 / 5 + at(20).0));
        k[0] = k[0].with(Interp::Bounce);
        k[2] = k[2].with(Interp::Linear);
        one.set_keys(table, "position_y", k).unwrap()
    });
    p
}
/// What looks at the parameter as a whole cannot give it back as if it were all of it: not to the parameter, not to another one, not one keyframe of it, and not as a
/// curve. Nothing is changed by the attempt.
#[test]
fn a_look_at_the_axes_cannot_be_stored() {
    let s = schemas::clip_video();
    let p = own();
    let look = p.keys("position").unwrap().to_vec();
    assert!(look.iter().all(|k| k.gathered) && p.axes("position").unwrap().iter().flatten().all(|k| !k.gathered));
    let shifted: Vec<Keyframe> = look.iter().map(|k| Keyframe { t: k.t + at(10), ..*k }).collect();
    let plain = vec![key(0.0, [1.0, 2.0], Interp::Linear), key(1.0, [3.0, 4.0], Interp::Linear)];
    for (what, f) in [
        ("the whole list", &(|q: &mut ParamSet| q.set_keys(s, "position", plain.clone())) as &dyn Fn(&mut ParamSet) -> pn_base::Result<()>),
        ("the look", &|q: &mut ParamSet| q.set_keys(s, "position", shifted.clone())),
        ("the look, in place of all of it", &|q: &mut ParamSet| q.replace_keys(s, "position", shifted.clone())),
        ("one of it", &|q: &mut ParamSet| q.add_key(s, "position", look[1])),
        ("none", &|q: &mut ParamSet| q.set_keys(s, "position", vec![])),
        ("each list by the look", &|q: &mut ParamSet| q.change_keys(s, "position", |_, _| Ok(look.clone())).map(drop)),
    ] {
        let mut q = p.clone();
        assert!(f(&mut q).is_err(), "{what}");
        assert_eq!(q, p, "{what}");
    }
    // in another set it is refused too
    let mut q = ParamSet::default();
    assert!(q.set_keys(s, "position", look.clone()).is_err() && q.add_key(s, "position", look[0]).is_err() && q.is_empty());
    // on purpose it goes
    let mut q = p.clone();
    q.replace_keys(s, "position", plain.clone()).unwrap();
    assert!(!q.split("position") && pos(&q, Time::from_secs(0.5)) == [2.0, 3.0]);
    // (in the program it is the straight line between them: every test that does it stops)
    if cfg!(debug_assertions) {
        let between = std::panic::catch_unwind(|| eval_keys(&look, look[0].t + Time(1), false));
        assert!(between.is_err(), "a curve was made of it");
        assert!(std::panic::catch_unwind(|| pn_model::params::keys_view(s.def("position").unwrap(), &look, pn_model::params::Around::STAY)).is_err());
    }
    assert_eq!(eval_keys(&look, look[2].t, false), look[2].v, "at its times it is what is there");
    // a file whose axes are damaged has the keyframes of the whole, which are some
    let mut t = serde_json::to_value(&p).unwrap();
    t["position"]["axes"] = json!("x");
    let q: ParamSet = serde_json::from_value(t).unwrap();
    assert!(q.keys("position").unwrap().iter().all(|k| !k.gathered));
    // united they are keyframes like any
    let mut q = p.clone();
    q.unite(s, "position").unwrap();
    assert!(q.keys("position").unwrap().iter().all(|k| !k.gathered));
}
#[test]
fn every_list_is_changed_by_itself() {
    let s = schemas::clip_video();
    let mut p = own();
    let was = p.clone();
    // nothing: nothing
    assert!(p.change_keys(s, "position", |_, l| Ok(l.to_vec())).unwrap() && p == was);
    assert!(!p.change_keys(s, "zoom", |_, l| Ok(l.to_vec())).unwrap() && p == was, "no keyframes");
    assert!(p.change_keys(s, "nothing", |_, l| Ok(l.to_vec())).is_err());
    // each has its own, as numbers
    let mut seen = vec![];
    p.change_keys(s, "position", |c, l| {
        seen.push((c, l.len()));
        assert!(l.iter().all(|k| k.v[1..] == [0.0; 3] && k.h.iter().all(|h| h[1..] == [0.0; 3])));
        Ok(l.iter().map(|k| Keyframe { t: k.t + at(25), ..*k }).collect())
    })
    .unwrap();
    assert_eq!(seen, [(Some(0), 6), (Some(1), 6)]);
    for t in times() {
        assert_eq!(pos(&p, t + at(25)), pos(&was, t));
    }
    // an error half way changes nothing
    let was = p.clone();
    assert!(p.change_keys(s, "position", |c, l| if c == Some(1) { pn_base::bail!("no") } else { Ok(l[1..].to_vec()) }).is_err());
    assert_eq!(p, was);
    // out of its limits: brought into them; two at one time: the later one
    p.change_keys(s, "position", |_, l| Ok(vec![Keyframe { v: [1e9, 0.0, 0.0, 0.0], ..l[0] }, Keyframe { v: [5.0, 0.0, 0.0, 0.0], t: l[1].t, ..l[2] }, l[1]])).unwrap();
    let max = s.def("position").unwrap().max;
    assert_eq!(p.axes("position").unwrap().iter().map(|l| (l.len(), l[0].v[0])).collect::<Vec<_>>(), [(2, max), (2, max)]);
    // an axis without any stands at its first one; both: a value
    let mut q = was.clone();
    q.map_values(s, "position", Time::ZERO, &|_, v| [v[0] + 33.0, v[1], 0.0, 0.0]);
    q.change_keys(s, "position", |c, l| Ok(if c == Some(0) { vec![] } else { l.to_vec() })).unwrap();
    assert!(q.split("position") && times().all(|t| pos(&q, t)[0] == 33.0 && pos(&q, t)[1] == pos(&was, t)[1]));
    q.change_keys(s, "position", |_, _| Ok(vec![])).unwrap();
    assert!(!q.animated("position") && !q.split("position"));
    // one list: the same by the same
    let mut q = moved();
    q.change_keys(s, "position", |c, l| {
        assert_eq!(c, None);
        Ok(l.iter().map(|k| Keyframe { t: k.t + at(25), ..*k }).collect())
    })
    .unwrap();
    for t in times() {
        assert_eq!(pos(&q, t + at(25)), pos(&moved(), t));
    }
}
#[test]
fn new_keyframes_in_a_stretch_leave_the_rest_of_every_axis() {
    let s = schemas::clip_video();
    let (a, b) = (at(150), at(300));
    let new = [key(0.6, [7.0, -7.0], Interp::Linear), key(1.2, [9.0, -9.0], Interp::Hold)];
    for which in [[true; 4], [true, false, false, false], [false, true, false, false]] {
        let mut p = own();
        let was = p.clone();
        p.put_between(s, "position", (a, b), &new, which).unwrap();
        assert!(p.split("position"));
        for c in 0..2 {
            let of = |p: &ParamSet| p.axes("position").unwrap()[c].clone();
            if !which[c] {
                assert_eq!(of(&p), of(&was));
                continue;
            }
            let (now, old) = (of(&p), of(&was));
            let out = |l: &[Keyframe]| l.iter().filter(|k| k.t < a || k.t > b).copied().collect::<Vec<_>>();
            assert_eq!(out(&now), out(&old), "with their ways");
            assert_eq!(now.iter().filter(|k| k.t >= a && k.t <= b).map(|k| (k.v[0], k.interp)).collect::<Vec<_>>(), [(new[0].v[c], Interp::Linear), (new[1].v[c], Interp::Hold)]);
            // before the last keyframe in front of the stretch nothing changed
            let last = old.iter().filter(|k| k.t < a).last().unwrap().t;
            assert!(times().filter(|t| *t <= last).all(|t| pos(&p, t)[c] == pos(&was, t)[c]));
        }
        // a recorded move is put there the same way
        let mut q = was.clone();
        let hand: Vec<(Time, [f32; 4])> = (0..=60).map(|i| (a + Time((b - a).0 * i / 60), [(i as f32 * 0.2).sin() * 50.0, i as f32, 0.0, 0.0])).collect();
        pn_model::recorded::write(&mut q, s, "position", &hand, 0.1, which).unwrap();
        for c in 0..2 {
            let off = hand.iter().map(|(t, v)| (pos(&q, *t)[c] - v[c]).abs()).fold(0.0f32, f32::max);
            assert_eq!(off < 0.11, which[c], "{c}: {off}");
            assert!(which[c] || q.axes("position").unwrap()[c] == was.axes("position").unwrap()[c]);
        }
    }
    // one list, as ever
    let mut p = moved();
    p.put_between(s, "position", (a, b), &new, [true; 4]).unwrap();
    assert_eq!(p.keys("position").unwrap().iter().map(|k| k.v[0]).collect::<Vec<_>>(), [0.0, 100.0, 7.0, 9.0, -30.0, 10.0, 200.0]);
    // automation that is taken out of a stretch
    let mut p = own();
    let was = p.clone();
    assert!(pn_model::automation::clear(&mut p, s, "position", a, b).unwrap() > 0 && p.split("position"));
    for (n, o) in p.axes("position").unwrap().iter().zip(was.axes("position").unwrap().iter()) {
        assert_eq!(*n, o.iter().filter(|k| k.t < a || k.t >= b).copied().collect::<Vec<_>>());
    }
}
/// One list that does what the axes did, everywhere and not only at their keyframes; and a change that mixes the axes is done to that.
#[test]
fn one_list_can_do_what_the_axes_did() {
    let s = schemas::clip_video();
    let close = |a: &dyn Fn(Time) -> [f32; 2], b: &ParamSet, what: &str| {
        // (a moment of a jump may be on either side)
        let off: Vec<f32> = times().map(|t| (0..2).map(|c| (a(t)[c] - pos(b, t)[c]).abs()).fold(0.0, f32::max)).filter(|d| *d > 1.0).collect();
        assert!(off.is_empty(), "{what}: {off:?}");
    };
    let p = own();
    let mut q = p.clone();
    q.unite_close(s, "position").unwrap();
    assert!(!q.split("position") && q.keys("position").unwrap().len() < 700);
    close(&|t| pos(&p, t), &q, "united");
    let mut straight = p.clone();
    assert!(straight.unite(s, "position").unwrap() > 0);
    let worst = times().map(|t| (pos(&p, t)[0] - pos(&straight, t)[0]).abs()).fold(0.0f32, f32::max);
    assert!(worst > 5.0, "it would not have shown: {worst}");
    // every axis of all of them
    let mut q = p.clone();
    q.map_values(s, "position", Time::ZERO, &|_, v| [v[1] * 0.5, v[0] + 3.0, 0.0, 0.0]);
    close(&|t| { let v = pos(&p, t); [v[1] * 0.5, v[0] + 3.0] }, &q, "exchanged");
    // each of itself: it keeps its own
    let mut q = p.clone();
    q.map_values(s, "position", Time::ZERO, &|_, v| [v[0] * 0.5, v[1] + 3.0, 0.0, 0.0]);
    assert!(q.split("position"));
    for t in times() {
        let (v, w) = (pos(&p, t), pos(&q, t));
        assert!((v[0] * 0.5 - w[0]).abs() < 1e-3 && (v[1] + 3.0 - w[1]).abs() < 1e-3, "{v:?} {w:?}");
    }
    // all of it into another set: as it was there, off too
    let mut r = ParamSet::default();
    r.set_keys(s, "position", vec![key(0.0, [5.0, 5.0], Interp::Linear)]).unwrap();
    r.take("position", &p);
    assert_eq!(r.find("position"), p.find("position"));
    let mut off = p.clone();
    off.set_off(s, "position", true).unwrap();
    r.take("position", &off);
    assert!(r.is_off("position") && r.split("position"));
    r.take("position", &ParamSet::default());
    assert!(r.is_empty() && !r.is_off("position"));
}
/// The direction in which a place goes, of axes of their own: as it goes from one moment to the next; where it stands, as it came.
#[test]
fn the_direction_is_that_of_the_axes() {
    let s = schemas::clip_video();
    let mut p = own();
    p.set_f(s, "orient", 1.0).unwrap();
    let mut n = 0;
    for t in (30..700).map(at) {
        let (a, b) = (pos(&p, t - Time(FLICKS / 1000)), pos(&p, t + Time(FLICKS / 1000)));
        let d = [b[0] - a[0], b[1] - a[1]];
        // (at a jump and at rest there is none)
        if d[0].hypot(d[1]) < 0.02 || d[0].hypot(d[1]) > 20.0 {
            continue;
        }
        let off = (pn_model::curves::turn_along(&p, t) - d[1].atan2(d[0]).to_degrees() + 540.0).rem_euclid(360.0) - 180.0;
        assert!(off.abs() < 6.0, "{}: {off}", t.secs());
        n += 1
    }
    assert!(n > 400, "{n}");
    // separated and nothing else: as before
    let mut q = moved();
    q.set_f(s, "orient", 1.0).unwrap();
    let mut r = q.clone();
    r.separate(s, "position").unwrap();
    for t in times() {
        assert!((pn_model::curves::turn_along(&q, t) - pn_model::curves::turn_along(&r, t)).abs() < 1e-3);
    }
}

/// Axes of any kind, with keyframes that are off, with some that all have: one list does what they did at any time.
#[test]
fn any_axes_become_one_list() {
    let s = schemas::clip_video();
    let mut seed = 7u64;
    let mut r = move |n: u32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as u32 % n
    };
    let kinds = [Interp::Linear, Interp::Hold, Interp::Bezier, Interp::Spline, Interp::Bounce, Interp::Elastic, Interp::Spring];
    let mut most = 0;
    for n in 0..400 {
        let mut p = ParamSet::default();
        let list: Vec<Keyframe> = (0..2 + r(4)).map(|i| key(i as f64 * 0.6, [r(200) as f32, r(200) as f32], kinds[r(7) as usize])).collect();
        p.set_keys(s, "position", list).unwrap();
        p.separate(s, "position").unwrap();
        p.change_keys(s, "position", |c, l| {
            let mut l = l.to_vec();
            for k in &mut l {
                if r(3) == 0 {
                    k.t += at(r(60) as i64)
                }
                if r(4) == 0 {
                    k.interp = kinds[r(7) as usize]
                }
                k.off = r(6) == 0
            }
            if r(12) == 0 && c == Some(1) {
                l.clear()
            }
            Ok(l)
        })
        .unwrap();
        if !p.split("position") {
            continue;
        }
        let mut q = p.clone();
        q.unite_close(s, "position").unwrap();
        assert!(!q.split("position"));
        // (what is held jumps at one flick)
        let jumps: Vec<Time> = p.keys("position").unwrap().iter().map(|k| k.t).collect();
        for t in times().filter(|t| !jumps.iter().any(|j| (*t - *j).abs() <= Time(2))) {
            let (a, b) = (pos(&p, t), pos(&q, t));
            let off = (0..2).map(|c| (a[c] - b[c]).abs()).fold(0.0f32, f32::max);
            assert!(off < 1.0, "{n} at {}: {a:?} {b:?}\n{:#?}", t.secs(), p.axes("position"));
        }
        most = most.max(q.keys("position").unwrap().len());
    }
    assert!(most > 20, "{most}");
}
