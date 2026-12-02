//! clip-speed-ramp, clip-speed-curve: the mapping of a ramp is its curve of four points, its speed over time is what was asked for, a smoothed point has
//! no corner, a stretch keeps what it shows. The references are written apart: a cubic by bisection, integrals by sums.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::{ramps, set_remap};
use pn_model::*;

/// y of the curve (0, 0) (x1, y1) (x2, y2) (1, 1) at x, by halving.
fn cubic(e: [f32; 4], x: f64) -> f64 {
    let of = |a: f64, b: f64, u: f64| 3.0 * (1.0 - u).powi(2) * u * a + 3.0 * (1.0 - u) * u * u * b + u.powi(3);
    let e = e.map(f64::from);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..200 {
        let m = (lo + hi) / 2.0;
        if of(e[0], e[2], m) < x { lo = m } else { hi = m }
    }
    of(e[1], e[3], (lo + hi) / 2.0)
}
fn clip(points: Vec<RemapPoint>) -> Clip {
    Clip { dur: points.last().unwrap().t, remap: points, ..Default::default() }
}
fn s(x: f64) -> Time {
    Time::from_secs(x)
}
#[test]
fn the_mapping_is_the_curve_at_a_thousand_places_and_goes_one_way() {
    for ease in [[0.42, 0.0, 0.58, 1.0], [0.9, 0.1, 0.2, 0.7], [0.0, 1.0, 0.0, 1.0], [1.0, 0.0, 1.0, 0.0], [0.05, 0.6, 0.4, 0.4], [1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0]] {
        for (a, b) in [(3.0, 11.0), (11.0, 3.0)] {
            let c = clip(vec![RemapPoint { interp: Interp::Bezier, ease, ..RemapPoint::new(Time::ZERO, s(a)) }, RemapPoint::new(s(4.0), s(b))]);
            let at: Vec<f64> = (0..1000).map(|i| c.source_time(Time(s(4.0).0 * i / 1000)).secs()).collect();
            for (i, v) in at.iter().enumerate() {
                let want = a + (b - a) * cubic(ease, i as f64 / 1000.0);
                // where the curve stands upright a flick of time is much of the source
                assert!((v - want).abs() < 2e-6, "{ease:?} {a} to {b} at {i}: {v} instead of {want}");
            }
            assert!(at.windows(2).all(|w| if b > a { w[1] >= w[0] } else { w[1] <= w[0] }), "{ease:?}: the source goes one way");
            let (lo, hi) = c.source_range();
            assert!((at[0] - a).abs() < 1e-8 && lo.secs() > 3.0 - 1e-6 && lo.secs() < 3.1 && hi.secs() < 11.0 + 1e-6 && hi.secs() > 10.9, "{ease:?} {lo:?} {hi:?}");
        }
    }
    // a curve that would turn back inside of a stretch is none
    for ease in [[0.4, -0.1, 0.6, 1.0], [0.4, 0.0, 0.6, 1.2], [-0.1, 0.0, 0.6, 1.0], [f32::NAN, 0.0, 0.5, 1.0]] {
        let mut g = Rig::new(R24);
        let (v, _) = g.put(0, 100, 200);
        let f = |n| R24.from_frame(n);
        let p = vec![RemapPoint { interp: Interp::Bezier, ease, ..RemapPoint::new(f(0), f(100)) }, RemapPoint::new(f(100), f(200))];
        let was = g.p.clone();
        assert!(set_remap(&mut g.p, g.s, v, p, false).is_err(), "{ease:?}");
        assert!(g.p == was);
    }
}
#[test]
fn a_speed_over_time_is_its_integral() {
    let keys = |k: &[(f64, f64)]| k.iter().map(|(t, v)| (s(*t), *v)).collect::<Vec<_>>();
    for (name, k) in [
        ("even", keys(&[(0.0, 1.0), (4.0, 1.0)])),
        ("rising", keys(&[(0.0, 0.5), (4.0, 3.0)])),
        ("from rest", keys(&[(0.0, 0.0), (2.0, 4.0), (3.0, 0.0), (5.0, 0.0)])),
        ("a step", keys(&[(0.0, 1.0), (2.0, 1.0), (2.0, 4.0), (3.0, 4.0)])),
        ("back and forth", keys(&[(0.0, 2.0), (3.0, -1.0), (4.0, -1.0), (6.0, 1.5)])),
        ("a turn at once", keys(&[(0.0, 1.0), (2.0, 1.0), (2.0, -2.0), (2.5, -2.0)])),
        ("many", (0..40).map(|i| (s(i as f64 * 0.1), 1.0 + (i as f64 * 0.7).sin() * 0.9)).collect()),
    ] {
        let c = clip(ramps::of_speeds(&k, s(10.0)));
        assert!(c.remap.windows(2).all(|w| w[0].t < w[1].t), "{name} {:?}", c.remap);
        // the speed of the keys alone
        let v = |t: f64| {
            let i = k.partition_point(|x| x.0.secs() <= t).clamp(1, k.len() - 1);
            let (a, b) = (k[i - 1], k[i]);
            if b.0 == a.0 { b.1 } else { a.1 + (b.1 - a.1) * (t - a.0.secs()) / (b.0 - a.0).secs() }
        };
        // (trapezia between the places where the speed has no corner are exact)
        let end = k[k.len() - 1].0.secs();
        let mut sum = 10.0;
        let mut places: Vec<f64> = (0..=1000).map(|i| end * i as f64 / 1000.0).chain(k.iter().map(|x| x.0.secs())).collect();
        places.sort_by(f64::total_cmp);
        places.dedup();
        for w in places.windows(2) {
            let h = (w[1] - w[0]) * 1e-7;
            sum += (v(w[0] + h) + v(w[1] - h)) / 2.0 * (w[1] - w[0]);
            let got = c.source_time(s(w[1]).min(c.dur - Time(1))).secs();
            assert!((got - sum).abs() < 3e-6, "{name} at {}: {got} instead of {sum}", w[1]);
        }
        // as a speed at every place that is no step
        for i in 1..1000 {
            let t = end * i as f64 / 1000.0;
            if k.iter().any(|x| (x.0.secs() - t).abs() < 2e-3) {
                continue;
            }
            let d = 1e-3;
            let got = (c.source_time(s(t + d)) - c.source_time(s(t - d))).secs() / (2.0 * d);
            assert!((got - v(t)).abs() < 2e-3, "{name} at {t}: {got} instead of {}", v(t));
        }
        // where it stands still it is one picture
        if name == "from rest" {
            assert!((c.source_time(s(3.2)) - c.source_time(s(4.8))).abs() <= Time(1));
        }
    }
}
#[test]
fn a_smoothed_point_has_no_corner_and_nothing_turns_back() {
    let raw = [(0.0, 5.0), (1.0, 6.0), (2.0, 10.0), (4.0, 10.5), (5.0, 9.0), (7.0, 12.0)];
    let p: Vec<RemapPoint> = raw.iter().map(|(t, x)| RemapPoint::new(s(*t), s(*x))).collect();
    let q = ramps::smoothed(&p, None);
    assert!(p.iter().zip(&q).all(|(a, b)| (a.t, a.src) == (b.t, b.src)), "the points stay");
    let c = clip(q.clone());
    let v = |t: f64, side: f64| (c.source_time(s(t + side * 2e-4)) - c.source_time(s(t + side * 1e-4))).secs() / (side * 1e-4);
    for i in 1..raw.len() - 1 {
        let (a, b) = (v(raw[i].0, -1.0), v(raw[i].0, 1.0));
        assert!((a - b).abs() < 0.02, "point {i}: {a} before it, {b} behind it");
        let m = |k: usize| (raw[k + 1].1 - raw[k].1) / (raw[k + 1].0 - raw[k].0);
        let (x, y) = (m(i - 1), m(i));
        if x * y <= 0.0 {
            assert!(a.abs() < 0.02, "point {i} turns: {a}");
        } else {
            assert!(a > x.min(y) - 1e-3 && a < x.max(y) + 1e-3, "point {i}: {a} is not between {x} and {y}");
        }
        let (f, e) = ramps::speeds_at(&q, i);
        assert!((f.unwrap() - b).abs() < 0.02 && (e.unwrap() - a).abs() < 0.02, "what is said of it: {f:?} {e:?}");
    }
    for w in raw.windows(2) {
        let at: Vec<Time> = (0..200).map(|i| c.source_time(s(w[0].0 + (w[1].0 - w[0].0) * i as f64 / 200.0))).collect();
        assert!(at.windows(2).all(|x| if w[1].1 > w[0].1 { x[1] >= x[0] } else { x[1] <= x[0] }), "{w:?}");
    }
    // the ends keep the speed of their stretch, and one point alone leaves the others
    assert!((v(1e-3, 1.0) - 1.0).abs() < 0.02, "{}", v(1e-3, 1.0));
    let one = ramps::smoothed(&p, Some(&[2]));
    assert!(one[0] == p[0] && one[3] == p[3] && one[4] == p[4] && one[1].interp == Interp::Bezier && one[2].interp == Interp::Bezier);
    // what stands still by choice stays so
    let mut held = p.clone();
    held[1].interp = Interp::Hold;
    let h = ramps::smoothed(&held, None);
    assert!(h[0] == p[0] && h[1] == held[1] && h[2].ease[0] == h[2].ease[1], "{h:?}");
}
#[test]
fn a_stretch_at_another_speed_shows_what_it_shows() {
    let p: Vec<RemapPoint> = [(0.0, 0.0), (2.0, 2.0), (3.0, 4.0), (5.0, 3.0)].iter().map(|(t, x)| RemapPoint::new(s(*t), s(*x))).collect();
    let q = ramps::stretch_at(&p, 1, 0.5);
    let want = [(0.0, 0.0), (2.0, 2.0), (6.0, 4.0), (8.0, 3.0)].map(|(t, x)| RemapPoint::new(s(t), s(x)));
    assert!(q.iter().zip(&want).all(|(a, b)| (a.t - b.t).abs() <= Time(1) && a.src == b.src), "{q:?}");
    // one that runs back goes on doing so
    let q = ramps::stretch_at(&p, 2, 2.0);
    assert!((q[3].t - s(3.5)).abs() <= Time(1) && q[3].src == s(3.0));
    assert_eq!(ramps::stretch_at(&p, 3, 2.0), p, "there is no stretch behind the last point");
}
/// What no curve has is mended when a file is opened, and said.
#[test]
fn an_impossible_curve_in_a_file_is_mended() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    let f = |n| R24.from_frame(n);
    let ease = [0.9, 0.1, 0.2, 0.7];
    let p = vec![RemapPoint { interp: Interp::Bezier, ease, ..RemapPoint::new(f(0), f(100)) }, RemapPoint::new(f(100), f(200))];
    set_remap(&mut g.p, g.s, v, p, false).unwrap();
    let json = serde_json::to_value(&g.p).unwrap();
    let back: Project = serde_json::from_value(json.clone()).unwrap();
    let remap = |p: &Project| p.seq(g.s).unwrap().clip(v).unwrap().remap.clone();
    assert_eq!(remap(&back)[0].ease, ease, "it is kept");
    let written = serde_json::to_value(remap(&g.p)).unwrap();
    assert!(written[0]["ease"].is_array() && written[1].get("ease").is_none(), "what is usual is not written: {written}");
    let mut bad = back;
    bad.clip_mut(g.s, v).unwrap().remap[0].ease = [0.5, 7.0, 0.5, 1.0];
    assert!(pn_model::validate::validate(&bad).iter().any(|e| e.to_string().contains("curve of a speed ramp")));
    let notes = pn_model::load::settle(&mut bad, true).unwrap();
    assert_eq!(remap(&bad)[0].ease, EASE_DEFAULT, "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("curves of its speed ramp")), "{notes:?}");
}
/// What is written as a curve is read as the same speeds; a curve of another kind is none of speeds.
#[test]
fn the_speeds_of_a_ramp_come_back() {
    for k in [vec![(0.0, 1.0), (2.0, 3.0), (4.0, 3.0), (5.0, 0.5)], vec![(0.0, 1.0), (2.0, 1.0), (2.0, 4.0), (3.0, 0.0), (4.0, 2.0)], vec![(0.0, 2.0), (3.0, -1.0), (4.0, -1.0)]] {
        let keys: Vec<(Time, f64)> = k.iter().map(|(t, v)| (s(*t), *v)).collect();
        let p = ramps::of_speeds(&keys, s(1.0));
        let v = ramps::speeds(&p).unwrap();
        for x in &keys {
            assert!(v.iter().any(|q| (q.t - x.0).abs() <= Time(2) && ((q.before - x.1).abs() < 1e-5 || (q.behind - x.1).abs() < 1e-5)), "{x:?} of {k:?}: {v:?}");
        }
        assert_eq!(v.iter().map(|q| q.t).collect::<Vec<_>>(), p.iter().map(|q| q.t).collect::<Vec<_>>());
        let again = ramps::of_speeds(&ramps::keys(&v), s(1.0));
        assert!(again.len() == p.len() && again.iter().zip(&p).all(|(a, b)| (a.t - b.t).abs() <= Time(1) && (a.src - b.src).abs() < Time(4000)), "{again:?} {p:?}");
        let end = keys[keys.len() - 1].0;
        for i in 0..100 {
            let t = Time(end.0 * i / 100 + 1000);
            let n = keys.partition_point(|x| x.0 <= t).clamp(1, keys.len() - 1);
            let (a, b) = (keys[n - 1], keys[n]);
            let want = a.1 + (b.1 - a.1) * (t - a.0).secs() / (b.0 - a.0).secs();
            assert!((ramps::pace(&v, t) - want).abs() < 1e-4, "{t:?}: {} {want}", ramps::pace(&v, t));
        }
    }
    let eased = [RemapPoint { interp: Interp::Bezier, ..RemapPoint::new(s(0.0), s(0.0)) }, RemapPoint::new(s(1.0), s(1.0))];
    assert_eq!(ramps::speeds(&eased), None);
    let held = [RemapPoint { interp: Interp::Hold, ..RemapPoint::new(s(0.0), s(0.0)) }, RemapPoint::new(s(1.0), s(1.0))];
    assert_eq!(ramps::speeds(&held), None);
}
