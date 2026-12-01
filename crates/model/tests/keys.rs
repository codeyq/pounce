//! key-basic, key-interp: what a parameter is between its keyframes, at a thousand times, against the formulas. The reference never solves an
//! equation: points of a Bézier are walked along its own parameter, which is how CSS Easing Functions 1, 2.2 defines `cubic-bezier()`.
use pn_base::*;
use pn_model::schemas::*;
use pn_model::*;

const N: usize = 1000;
/// Segments begin at an odd place and are 7 and a bit seconds long: no sample is a round number.
const A: Time = Time(123_456_789);
const D: i64 = 5_000_000_123;
/// What values are computed with, as a share of them: three roundings of a 24-bit number.
const FINE: f64 = 2e-7;
/// What the time of a point of a curve is known to, as a share of the segment: it is rounded to the units of time (half of one is 1e-10 of it here), and the curve is
/// solved to 1e-13.
const SHARP: f64 = 2e-10;

fn cubic(p: [f64; 4], t: f64) -> f64 {
    let r = 1.0 - t;
    p[0] * r * r * r + 3.0 * p[1] * r * r * t + 3.0 * p[2] * r * t * t + p[3] * t * t * t
}
/// Parameters of the points of a curve that lie `SHARP` of the time before and after the one at `t`.
fn around(x: [f64; 4], t: f64) -> (f64, f64) {
    let find = |want: f64| {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..100 {
            let m = (lo + hi) / 2.0;
            if cubic(x, m) < want { lo = m } else { hi = m }
        }
        (lo + hi) / 2.0
    };
    (find(cubic(x, t) - SHARP), find(cubic(x, t) + SHARP))
}
/// The largest distance of `got` at the times of a curve from its values, as a share of `range`; times are exact to `SHARP` of the segment.
fn furthest(x: [f64; 4], y: [f64; 4], range: f64, got: impl Fn(Time) -> f64) -> (f64, f64) {
    let mut worst = (0.0f64, 0.0);
    for i in 0..=N {
        let t = i as f64 / N as f64;
        let at = Time(A.0 + (cubic(x, t) * D as f64).round() as i64);
        let v = got(at);
        let (a, b) = around(x, t);
        let near = (0..=32).map(|k| cubic(y, a + (b - a) * k as f64 / 32.0));
        let (lo, hi) = near.fold((cubic(y, t), cubic(y, t)), |(l, h), v| (l.min(v), h.max(v)));
        let off = (lo - v).max(v - hi).max(0.0) / range;
        if off > worst.0 {
            worst = (off, cubic(x, t))
        }
    }
    worst
}
/// The keywords of CSS, and curves that are hard: handles at the ends, beyond the values, upright.
const EASE: [(&str, [f32; 4]); 14] = [
    ("linear", [0.0, 0.0, 1.0, 1.0]),
    ("ease", [0.25, 0.1, 0.25, 1.0]),
    ("ease-in", [0.42, 0.0, 1.0, 1.0]),
    ("ease-out", [0.0, 0.0, 0.58, 1.0]),
    ("ease-in-out", [0.42, 0.0, 0.58, 1.0]),
    ("in quint", [0.64, 0.0, 0.78, 0.0]),
    ("out expo", [0.16, 1.0, 0.3, 1.0]),
    ("in out back", [0.68, -0.6, 0.32, 1.6]),
    ("out back", [0.34, 1.56, 0.64, 1.0]),
    ("a step in the middle", [1.0, 0.0, 0.0, 1.0]),
    ("upright at both ends", [0.0, 1.0, 1.0, 0.0]),
    ("upright at the start", [0.0, 1.0, 0.0, 1.0]),
    ("level, then upright", [1.0, 0.0, 1.0, 0.0]),
    ("far over", [0.2, 6.0, 0.8, -5.0]),
];
#[test]
fn a_bezier_is_what_css_says_at_a_thousand_times() {
    for (name, e) in EASE {
        let k = [Keyframe { ease: e, ..Keyframe::new(A, 0.0) }.with(Interp::Bezier), Keyframe::new(A + Time(D), 1.0)];
        let [x1, y1, x2, y2] = e.map(f64::from);
        let (off, at) = furthest([0.0, x1, x2, 1.0], [0.0, y1, y2, 1.0], 1.0, |t| eval_keys(&k, t, false)[0] as f64);
        println!("{name}: {off:.2e} of the range at {at}");
        assert!(off <= 1e-6, "{name}: {off:.2e} of the range at {at}");
        assert_eq!((eval_keys(&k, A, false)[0], eval_keys(&k, A + Time(D), false)[0]), (0.0, 1.0));
    }
    // values that are written down elsewhere: the example of the package bezier-easing, and that a curve whose handles are at thirds of the time is
    // the polynomial of its values
    assert!((bezier_ease(0.0, 0.0, 1.0, 0.5, 0.5) - 0.3125).abs() < 1e-6);
    for i in 0..=N {
        let x = i as f64 / N as f64;
        let got = bezier_ease(1.0 / 3.0, 0.8, 2.0 / 3.0, -0.4, x as f32) as f64;
        assert!((got - cubic([0.0, 0.8, -0.4, 1.0], x)).abs() < 2e-6, "{x}: {got}");
    }
}
#[test]
fn lines_and_steps_at_a_thousand_times() {
    // numbers of the sizes that parameters have
    for (a, b) in [(0.0f32, 1.0f32), (100.0, -100.0), (-3840.0, 2160.0), (1e-3, 2e-3), (40.0, 40.0)] {
        let keys = |i| [Keyframe::new(A, a).with(i), Keyframe::new(A + Time(D), b)];
        let (line, step) = (keys(Interp::Linear), keys(Interp::Hold));
        for i in 0..N {
            let t = Time(A.0 + D * i as i64 / N as i64);
            let x = (t.0 - A.0) as f64 / D as f64;
            let want = a as f64 + (b as f64 - a as f64) * x;
            let got = eval_keys(&line, t, false)[0] as f64;
            assert!((got - want).abs() <= FINE * (a.abs().max(b.abs()) as f64 + (b - a).abs() as f64), "{a} to {b} at {x}: {got}, not {want}");
            assert_eq!(eval_keys(&step, t, false)[0], a, "at {x}");
            assert_eq!(eval_keys(&line, t, true)[0], a, "a value that has steps");
        }
        for k in [line, step] {
            assert_eq!((eval_keys(&k, A - Time(1), false)[0], eval_keys(&k, A + Time(D), false)[0], eval_keys(&k, Time(i64::MAX), false)[0]), (a, b, b));
        }
    }
}
/// Every segment has its own shape: eight keys, a shape after each, and their neighbours do not matter.
#[test]
fn each_segment_is_its_own() {
    let shapes: [(Interp, [f32; 4]); 7] =
        [(Interp::Linear, EASE[7].1), (Interp::Bezier, EASE[2].1), (Interp::Hold, EASE[2].1), (Interp::Bezier, EASE[3].1), (Interp::Bezier, EASE[4].1), (Interp::Linear, EASE_DEFAULT), (Interp::Bezier, EASE[8].1)];
    let at = |i: usize| Time(A.0 + D * i as i64 + 977 * (i * i) as i64);
    let value = |i: usize| ((i * 37) % 11) as f32 * 10.0 - 40.0;
    let keys: Vec<Keyframe> = (0..8)
        .map(|i| {
            let (interp, ease) = shapes.get(i).copied().unwrap_or((Interp::Linear, EASE_DEFAULT));
            Keyframe { interp, ease, ..Keyframe::new(at(i), value(i)) }
        })
        .collect();
    for (i, (interp, e)) in shapes.into_iter().enumerate() {
        let len = (at(i + 1) - at(i)).0 as f64;
        for n in 0..N {
            let p = n as f64 / N as f64;
            let [x1, y1, x2, y2] = e.map(f64::from);
            let (x, y) = match interp {
                Interp::Linear => (p, p),
                Interp::Hold => (p, 0.0),
                _ => (cubic([0.0, x1, x2, 1.0], p), cubic([0.0, y1, y2, 1.0], p)),
            };
            let t = Time(at(i).0 + (x * len) as i64);
            let got = eval_keys(&keys, t, false)[0] as f64;
            let want = value(i) as f64 + (value(i + 1) - value(i)) as f64 * y;
            assert!((got - want).abs() < 1e-3, "segment {i} at {x}: {got}, not {want}");
        }
    }
}
/// Free handles: each component goes through its own cubic, against the time of the two handles.
#[test]
fn free_handles_at_a_thousand_times() {
    let (a, b) = ([100.0f32, -20.0, 3.0, 0.25], [400.0f32, 20.0, 3.0, 0.75]);
    let h = [[300.0f32, 10.0, 1.0, -2.0], [-50.0f32, 90.0, 1.0, 0.0]];
    for (x1, x2) in [(1.0 / 3.0, 2.0 / 3.0), (0.1, 0.4), (1.0, 0.0), (0.0, 1.0), (0.9, 0.95)] {
        let k = [Keyframe { interp: Interp::Spline, ease: [x1, 0.0, x2, 0.0], h, ..Keyframe::vec(A, a) }, Keyframe::vec(A + Time(D), b)];
        for c in 0..4 {
            let y = [a[c] as f64, (a[c] + h[0][c]) as f64, (b[c] + h[1][c]) as f64, b[c] as f64];
            let range = y.iter().fold(f64::MIN, |m, v| m.max(*v)) - y.iter().fold(f64::MAX, |m, v| m.min(*v));
            let (off, at) = furthest([0.0, x1 as f64, x2 as f64, 1.0], y, range, |t| eval_keys(&k, t, false)[c] as f64);
            assert!(off <= 1e-6, "{x1} {x2}, component {c}: {off:.2e} at {at}");
        }
    }
}
/// A path: the place at a share of the time is at that share of its length. The length is added up from a hundred thousand lines.
#[test]
fn along_a_path_at_a_thousand_times() {
    let (a, b) = ([0.0f32, 0.0, 0.0, 0.0], [600.0f32, 100.0, 0.0, 0.0]);
    let h = [[200.0f32, 500.0, 0.0, 0.0], [-100.0f32, -700.0, 0.0, 0.0]];
    const M: usize = 100_000;
    let place = |t: f64| -> [f64; 2] { std::array::from_fn(|c| cubic([a[c] as f64, (a[c] + h[0][c]) as f64, (b[c] + h[1][c]) as f64, b[c] as f64], t)) };
    let mut length = vec![0.0];
    for i in 1..=M {
        let (p, q) = (place((i - 1) as f64 / M as f64), place(i as f64 / M as f64));
        length.push(length[i - 1] + (p[0] - q[0]).hypot(p[1] - q[1]))
    }
    for e in [[0.0f32, 0.0, 0.0, 0.0], EASE[2].1, EASE[4].1] {
        let even = e == [0.0; 4];
        let k = [Keyframe { interp: Interp::Path, ease: e, h, ..Keyframe::vec(A, a) }, Keyframe::vec(A + Time(D), b)];
        let [x1, y1, x2, y2] = e.map(f64::from);
        for i in 0..=N {
            let p = i as f64 / N as f64;
            let (x, y) = if even { (p, p) } else { (cubic([0.0, x1, x2, 1.0], p), cubic([0.0, y1, y2, 1.0], p)) };
            let got = eval_keys(&k, Time(A.0 + (x * D as f64).round() as i64), false);
            let want = place(length.partition_point(|l| *l < y * length[M]).min(M) as f64 / M as f64);
            let off = (got[0] as f64 - want[0]).hypot(got[1] as f64 - want[1]);
            assert!(off < length[M] * 1e-4, "{e:?} at {x}: {got:?}, not {want:?}");
        }
    }
}
fn schemas() -> Vec<&'static ParamSchema> {
    let mut v: Vec<&'static ParamSchema> = vec![clip_video(), clip_audio(), track_audio(), node(), window(), layer(), transform_node(), title(), send(), vca()];
    for l in [VIDEO_FX, TRANSITIONS, GENERATORS, AUDIO_FX] {
        v.extend(l)
    }
    v
}
/// Three values of a parameter inside its limits, every component its own.
fn three(d: &ParamDef) -> [[f32; 4]; 3] {
    let n = d.ty.comps();
    let (lo, hi) = (d.smin.max(d.min), d.smax.min(d.max));
    std::array::from_fn(|i| {
        std::array::from_fn(|c| {
            let x = [0.2, 0.9, 0.4][i] + [0.0, -0.1, 0.05, 0.1][c];
            match d.ty {
                _ if c >= n => 0.0,
                ParamType::Bool => (i % 2) as f32,
                ParamType::Choice => (i % d.choices.len()) as f32,
                ParamType::Int => (lo + (hi - lo) * x).round(),
                _ => lo + (hi - lo) * x,
            }
        })
    })
}
/// key-basic: keys are made, moved and taken away on every number, colour and place there is, and between them each component is what the line between
/// its two values says; what has steps holds.
#[test]
fn every_parameter_is_between_its_keys() {
    let (mut moving, mut held, mut texts) = (0, 0, 0);
    for s in schemas() {
        for d in s.defs {
            let at = format!("{}.{}", s.id, d.id);
            let mut p = ParamSet::default();
            if d.ty == ParamType::Str {
                assert!(p.add_key(s, d.id, Keyframe::new(A, 0.0)).is_err(), "{at}");
                texts += 1;
                continue;
            }
            let v = three(d);
            let t = [A, A + Time(D), A + Time(2 * D)];
            // in any order
            for i in [1, 0, 2] {
                p.add_key(s, d.id, Keyframe::vec(t[i], v[i])).unwrap()
            }
            assert_eq!(p.keys(d.id).unwrap().iter().map(|k| (k.t, k.v)).collect::<Vec<_>>(), [(t[0], v[0]), (t[1], v[1]), (t[2], v[2])], "{at}");
            let formula = |p: &ParamSet, from: usize, to: usize, (a, b): (Time, Time)| {
                for i in 0..N {
                    let x = i as f64 / N as f64;
                    let time = Time(a.0 + ((b - a).0 as f64 * x) as i64);
                    let got = p.value(s, d.id, time);
                    let x = (time - a).0 as f64 / (b - a).0 as f64;
                    for c in 0..d.ty.comps() {
                        let (u, w) = (v[from][c] as f64, v[to][c] as f64);
                        let want = if d.ty.discrete() { u } else { u + (w - u) * x };
                        let fine = FINE * (u.abs().max(w.abs()) + (w - u).abs());
                        assert!((got[c] as f64 - want).abs() <= fine, "{at}[{c}] at {x}: {}, not {want}", got[c]);
                    }
                }
            };
            formula(&p, 0, 1, (t[0], t[1]));
            formula(&p, 1, 2, (t[1], t[2]));
            assert_eq!((p.value(s, d.id, Time::ZERO), p.value(s, d.id, t[2] + Time(D))), (v[0], v[2]), "{at}: before the first and behind the last");
            // the one in the middle moves behind the last: the order is another, the values go with it
            let mut k = p.keys(d.id).unwrap().to_vec();
            k[1].t = t[2] + Time(D);
            p.set_keys(s, d.id, k).unwrap();
            formula(&p, 0, 2, (t[0], t[2]));
            formula(&p, 2, 1, (t[2], t[2] + Time(D)));
            // and is taken away
            assert!(p.remove_key(d.id, t[2] + Time(D), Time::ZERO) && !p.remove_key(d.id, t[1], Time::ZERO), "{at}");
            formula(&p, 0, 2, (t[0], t[2]));
            assert_eq!(p.value(s, d.id, t[2] + Time(D)), v[2], "{at}");
            assert!(p.remove_key(d.id, t[0], Time::ZERO) && p.remove_key(d.id, t[2], Time::ZERO));
            assert!(!p.animated(d.id) && p.value(s, d.id, A) == v[2], "{at}: the last value stays");
            if d.ty.discrete() { held += 1 } else { moving += 1 }
        }
    }
    println!("{moving} that move, {held} that hold, {texts} texts");
    assert_eq!(moving + held + texts, schemas().iter().map(|s| s.defs.len()).sum::<usize>());
}

/// key-ease-presets: the eases by name against a table (of the formulas of easing functions, the spring by integrating its motion; what is not
/// at rest at the end is taken off evenly) at tenths of their segment, for every component and whichever way the values go.
#[test]
fn eases_by_name_are_their_table() {
    const TABLE: [(&str, [f64; 9]); 16] = [
        ("linear", [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9]),
        ("ease_in", [0.01703, 0.06228, 0.12958, 0.21486, 0.31536, 0.42912, 0.55481, 0.69163, 0.83943]),
        ("ease_out", [0.16057, 0.30837, 0.44519, 0.57088, 0.68464, 0.78514, 0.87042, 0.93772, 0.98297]),
        ("ease_in_out", [0.01972, 0.08166, 0.18740, 0.33188, 0.50000, 0.66812, 0.81260, 0.91834, 0.98028]),
        ("back_in", [-0.01431, -0.04645, -0.08020, -0.09935, -0.08770, -0.02903, 0.09287, 0.29420, 0.59117]),
        ("back_out", [0.40883, 0.70580, 0.90713, 1.02903, 1.08770, 1.09935, 1.08020, 1.04645, 1.01431]),
        ("back_in_out", [-0.07282, -0.10461, -0.06866, 0.09669, 0.50000, 0.90331, 1.06866, 1.10461, 1.07282]),
        ("bounce_in", [0.01188, 0.06000, 0.06937, 0.22750, 0.23438, 0.09000, 0.31937, 0.69750, 0.92438]),
        ("bounce_out", [0.07563, 0.30250, 0.68062, 0.91000, 0.76562, 0.77250, 0.93063, 0.94000, 0.98812]),
        ("bounce_in_out", [0.03000, 0.11375, 0.04500, 0.34875, 0.50000, 0.65125, 0.95500, 0.88625, 0.97000]),
        ("elastic_in", [0.00239, -0.00156, -0.00356, 0.01592, -0.01538, -0.03105, 0.12515, -0.12490, -0.24995]),
        ("elastic_out", [1.24995, 1.12490, 0.87485, 1.03105, 1.01538, 0.98408, 1.00356, 1.00156, 0.99761]),
        ("elastic_in_out", [-0.00078, 0.00796, -0.01553, -0.06245, 0.50000, 1.06245, 1.01553, 0.99204, 1.00078]),
        ("spring_in", [-0.00123, -0.00493, -0.00422, 0.01203, 0.02974, -0.01379, -0.13944, -0.11894, 0.41644]),
        ("spring_out", [0.58356, 1.11894, 1.13944, 1.01379, 0.97026, 0.98797, 1.00422, 1.00493, 1.00123]),
        ("spring_in_out", [-0.00247, 0.00602, -0.00689, -0.05947, 0.50000, 1.05947, 1.00689, 0.99398, 1.00247]),
    ];
    let mut names: Vec<&str> = TABLE.iter().map(|x| x.0).chain(["hold"]).collect();
    names.sort_unstable();
    let mut all = curves::PRESETS.to_vec();
    all.sort_unstable();
    assert_eq!(names, all, "every ease has its row");
    for n in names {
        let (interp, ease) = curves::preset(n).unwrap();
        let (a, b) = ([10.0f32, -3.0, 0.0, 7.0], [20.0f32, -5.0, 1.0, 7.0]);
        let keys = [Keyframe { interp, ease, ..Keyframe::vec(A, a) }, Keyframe::vec(A + Time(D), b)];
        let at = |x: f64| eval_keys(&keys, A + Time((x * D as f64).round() as i64), false);
        assert_eq!((at(0.0), at(1.0)), (a, b), "{n}: the keys are met");
        for i in 1..10 {
            let want = match TABLE.iter().find(|x| x.0 == n) {
                Some(x) => x.1[i - 1],
                None => 0.0,
            };
            for c in 0..4 {
                let w = a[c] as f64 + (b[c] - a[c]) as f64 * want;
                assert!((at(i as f64 / 10.0)[c] as f64 - w).abs() <= 1.1e-5 * (b[c] - a[c]).abs() as f64 + 1e-5, "{n} {i} {c}: {} for {w}", at(i as f64 / 10.0)[c]);
            }
        }
        // it begins and ends without a step (a hold ends in one)
        if n != "hold" {
            assert!((at(1e-5)[0] - a[0]).abs() < 0.02 && (at(1.0 - 1e-5)[0] - b[0]).abs() < 0.02, "{n}");
        }
        // backwards it is the same course, read from its end
        if n != "hold" {
            let s = clip_video();
            let mut p = ParamSet::default();
            p.set_keys(s, "zoom", keys.iter().map(|k| Keyframe { v: [k.v[0], k.v[1].abs(), 0.0, 0.0], ..*k }).collect()).unwrap();
            let there: Vec<[f32; 4]> = (0..=40).map(|i| p.value(s, "zoom", A + Time(D * i / 40))).collect();
            p.retime_keys(|t| A + Time(D) - (t - A), true);
            for (i, w) in there.iter().enumerate() {
                let v = p.value(s, "zoom", A + Time(D) - Time(D * i as i64 / 40));
                assert!((0..2).all(|c| (v[c] - w[c]).abs() < 2e-4 * (1.0 + w[c].abs())), "{n} backwards at {i}: {v:?} for {w:?}");
            }
        }
    }
    assert_eq!(curves::preset("bounce"), None);
}
/// key-ease-presets: what a parameter does outside of its keyframes, against the definition: every frame of three lengths of them on both sides.
#[test]
fn keyframes_repeat_outside_of_their_range() {
    let s = clip_video();
    let f = |n: i64| Time(n * FLICKS / 25);
    let key = |t: i64, v: f32, i: Interp| Keyframe { interp: i, ..Keyframe::vec(f(t), [v, v * 2.0, 0.0, 0.0]) };
    // not from zero, and it does not come back to where it began; the one in the middle holds
    let keys = vec![key(10, 1.0, Interp::Bezier), key(17, 4.0, Interp::Hold), key(22, 2.0, Interp::Linear), key(30, 3.0, Interp::Linear)];
    let plain = |t: i64| eval_keys(&keys, f(t), false);
    let (first, last, span) = (10i64, 30i64, 20i64);
    for (before, after) in [
        (Again::Loop, Again::Loop), (Again::PingPong, Again::PingPong), (Again::Relative, Again::Relative), (Again::Stay, Again::Loop), (Again::Loop, Again::Stay),
        (Again::PingPong, Again::Relative), (Again::Stay, Again::Stay),
    ] {
        let mut p = ParamSet::default();
        p.set_keys(s, "position", keys.clone()).unwrap();
        p.set_around(s, "position", Around { before, after }).unwrap();
        for t in first - 3 * span..=last + 3 * span {
            let got = p.value(s, "position", f(t));
            let how = if t < first { before } else if t > last { after } else { Again::Stay };
            // how often the length of them fits in between, walked and not divided
            let (mut u, mut n) = (t, 0i64);
            while u < first {
                (u, n) = (u + span, n - 1)
            }
            while u > last {
                (u, n) = (u - span, n + 1)
            }
            let want: [f32; 4] = match how {
                Again::Stay => plain(t),
                Again::Loop => plain(u),
                Again::PingPong if n.rem_euclid(2) == 1 => plain(first + last - u),
                Again::PingPong => plain(u),
                Again::Relative => std::array::from_fn(|c| plain(u)[c] + n as f32 * (plain(last)[c] - plain(first)[c])),
            };
            assert!((0..2).all(|c| (got[c] - want[c]).abs() < 1e-4), "{before:?} {after:?} frame {t}: {got:?} for {want:?}");
        }
        // a project keeps it, and so does the value that is shown and given back
        let file = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<ParamSet>(&file).unwrap(), p, "{file}");
        let mut again = ParamSet::default();
        again.set_json(s, "position", &p.to_view(s, None)["position"], None).unwrap();
        assert_eq!(again, p, "{}", p.to_view(s, None));
        // backwards: what came after comes before
        let mut back = p.clone();
        back.retime_keys(|t| f(40) - t, true);
        for t in first - 2 * span..=last + 2 * span {
            // (a hold is held from its other end when it is read backwards: frames where a value jumps are not compared)
            if [17, 22].iter().any(|k| (t - k).rem_euclid(20) == 0 || (40 - t - k).rem_euclid(20) == 0) || (t - 10).rem_euclid(20) == 0 {
                continue;
            }
            let (a, b) = (p.value(s, "position", f(t)), back.value(s, "position", f(40 - t)));
            assert!((a[0] - b[0]).abs() < 1e-3, "{before:?} {after:?} backwards, frame {t}: {a:?} {b:?}");
        }
        assert_eq!(back.around("position"), Around { before: after, after: before });
    }
    // steps have nowhere to go on from; one keyframe has nothing to repeat; without keyframes there is nothing that repeats
    let mut p = ParamSet::default();
    p.set_keys(s, "flip_h", vec![Keyframe::new(f(0), 0.0), Keyframe::new(f(5), 1.0), Keyframe::new(f(10), 1.0)]).unwrap();
    assert!(p.set_around(s, "flip_h", Around { before: Again::Stay, after: Again::Relative }).is_err());
    p.set_around(s, "flip_h", Around { before: Again::Loop, after: Again::Loop }).unwrap();
    let v: Vec<bool> = (10..21).map(|t| p.value(s, "flip_h", f(t))[0] > 0.5).collect();
    assert_eq!(v, [true, false, false, false, false, true, true, true, true, true, true]);
    for t in [f(5), f(10), f(0)] {
        assert!(p.remove_key("flip_h", t, Time::ZERO));
    }
    assert!(p.around("flip_h").stays() && p.set_around(s, "flip_h", Around { before: Again::Loop, after: Again::Loop }).is_ok() && p.around("flip_h").stays());
    p.set_keys(s, "opacity", vec![Keyframe::new(f(0), 10.0), Keyframe::new(f(5), 20.0)]).unwrap();
    p.set_around(s, "opacity", Around { before: Again::Loop, after: Again::Loop }).unwrap();
    // a disabled key is none of their ends
    p.set_keys(s, "opacity", vec![Keyframe::new(f(0), 10.0), Keyframe::new(f(5), 20.0), Keyframe { off: true, ..Keyframe::new(f(50), 90.0) }]).unwrap();
    assert_eq!((p.value(s, "opacity", f(7))[0], p.value(s, "opacity", f(60))[0]), (14.0, 20.0));
    // a value that stands has nothing to repeat
    p.set(s, "opacity", [50.0, 0.0, 0.0, 0.0], None).unwrap();
    assert!(p.around("opacity").stays());
    // what a newer Pounce might write is not understood, and is not lost silently
    let v: ParamSet = serde_json::from_str(r#"{"opacity": {"k": [[0, 10], [100, 20]], "loop": {"after": "loop"}}}"#).unwrap();
    assert_eq!(v.around("opacity"), Around { before: Again::Stay, after: Again::Loop });
}
