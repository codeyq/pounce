//! Free curves and motion paths: segments of keyframes whose inner control points are stored in value units (`Keyframe::h`).
//!
//! `Spline`: per component the cubic `v, v + h[0], next + h[1], next`, against time with the handles `ease[0]`, `ease[2]` (shares of the segment).
//! `Path`: the same four points are a curve in space; `ease` is the progress along it, by length.
use crate::params::*;
use pn_base::*;

/// The parameter at which the cubic (0, x1, x2, 1) has the value x.
pub fn solve_x(x1: f64, x2: f64, x: f64) -> f64 {
    let (x1, x2, x) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0), x.clamp(0.0, 1.0));
    let f = |t: f64| ((1.0 - 3.0 * x2 + 3.0 * x1) * t + (3.0 * x2 - 6.0 * x1)) * t * t + 3.0 * x1 * t;
    let (mut lo, mut hi, mut t) = (0.0, 1.0, x);
    for _ in 0..60 {
        let e = f(t) - x;
        if e.abs() < 1e-13 {
            break;
        }
        if e < 0.0 {
            lo = t
        } else {
            hi = t
        }
        let d = 3.0 * (1.0 - 3.0 * x2 + 3.0 * x1) * t * t + 2.0 * (3.0 * x2 - 6.0 * x1) * t + 3.0 * x1;
        let n = t - e / d;
        t = if d.abs() > 1e-9 && n > lo && n < hi { n } else { (lo + hi) * 0.5 };
    }
    t
}
type V = [f64; 4];
fn points(a: &Keyframe, b: &Keyframe) -> [V; 4] {
    let f = |v: [f32; 4]| v.map(f64::from);
    let add = |v: [f32; 4], h: [f32; 4]| std::array::from_fn(|c| v[c] as f64 + h[c] as f64);
    [f(a.v), add(a.v, a.h[0]), add(b.v, a.h[1]), f(b.v)]
}
fn cubic(p: &[V; 4], s: f64) -> V {
    let r = 1.0 - s;
    let w = [r * r * r, 3.0 * r * r * s, 3.0 * r * s * s, s * s * s];
    std::array::from_fn(|c| (0..4).map(|i| p[i][c] * w[i]).sum())
}
fn speed(p: &[V; 4], s: f64) -> f64 {
    let r = 1.0 - s;
    let w = [3.0 * r * r, 6.0 * r * s, 3.0 * s * s];
    (0..4).map(|c| (0..3).map(|i| (p[i + 1][c] - p[i][c]) * w[i]).sum::<f64>()).map(|x| x * x).sum::<f64>().sqrt()
}
/// Length of a part of the curve.
fn length(p: &[V; 4], a: f64, b: f64) -> f64 {
    const X: [f64; 5] = [0.0, 0.538_469_310_105_683, -0.538_469_310_105_683, 0.906_179_845_938_664, -0.906_179_845_938_664];
    const W: [f64; 5] = [0.568_888_888_888_889, 0.478_628_670_499_366, 0.478_628_670_499_366, 0.236_926_885_056_189, 0.236_926_885_056_189];
    let (m, h) = ((a + b) * 0.5, (b - a) * 0.5);
    (0..5).map(|i| W[i] * speed(p, m + h * X[i])).sum::<f64>() * h
}
/// The parameter at the share `u` of the length.
fn at_length(p: &[V; 4], u: f64) -> f64 {
    const N: usize = 16;
    let part = |i: usize| length(p, i as f64 / N as f64, (i + 1) as f64 / N as f64);
    let parts: [f64; N] = std::array::from_fn(part);
    let total: f64 = parts.iter().sum();
    if total <= 0.0 || u <= 0.0 || u >= 1.0 {
        return u.clamp(0.0, 1.0);
    }
    let mut left = total * u;
    let mut i = 0;
    while i + 1 < N && left > parts[i] {
        left -= parts[i];
        i += 1
    }
    let a = i as f64 / N as f64;
    let (mut lo, mut hi) = (a, (i + 1) as f64 / N as f64);
    let mut s = if parts[i] > 0.0 { a + (hi - a) * (left / parts[i]) } else { a };
    for _ in 0..30 {
        let e = length(p, a, s) - left;
        if e.abs() < total * 1e-12 {
            break;
        }
        if e < 0.0 {
            lo = s
        } else {
            hi = s
        }
        let d = speed(p, s);
        let n = s - e / d.max(1e-300);
        s = if n > lo && n < hi { n } else { (lo + hi) * 0.5 }
    }
    s
}
/// The value at the share `x` of the time from `a` to `b`, of segments that are `Spline` or `Path`.
pub(crate) fn segment(a: &Keyframe, b: &Keyframe, x: f64) -> [f32; 4] {
    let p = points(a, b);
    let s = match a.interp {
        Interp::Path => {
            let u = if a.ease[..2] == a.ease[2..] && a.ease[0] == a.ease[1] { x } else { eased(a.ease, x) };
            // easing past an end goes on along the line there
            if !(0.0..=1.0).contains(&u) {
                let (e, n) = if u < 0.0 { (p[0], 0.0) } else { (p[3], 1.0) };
                let k = (u - n) * length(&p, 0.0, 1.0);
                let q = cubic(&p, if n == 0.0 { 1e-4 } else { 1.0 - 1e-4 });
                let d: V = std::array::from_fn(|c| if n == 0.0 { q[c] - e[c] } else { e[c] - q[c] });
                let l = d.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-300);
                return std::array::from_fn(|c| (e[c] + d[c] / l * k) as f32);
            }
            at_length(&p, u)
        }
        _ => solve_x(a.ease[0] as f64, a.ease[2] as f64, x),
    };
    cubic(&p, s).map(|x| x as f32)
}
/// y(x) of the cubic (0, 0), two handles, (1, 1).
pub(crate) fn eased(e: [f32; 4], x: f64) -> f64 {
    let s = solve_x(e[0] as f64, e[2] as f64, x);
    let (y1, y2) = (e[1] as f64, e[3] as f64);
    ((1.0 - 3.0 * y2 + 3.0 * y1) * s + (3.0 * y2 - 6.0 * y1)) * s * s + 3.0 * y1 * s
}
/// The steepest place of y(x) of such a cubic that rises all the way.
pub fn steepest(e: [f32; 4]) -> f64 {
    let e = e.map(f64::from);
    let d = |a: f64, b: f64, u: f64| 3.0 * (a * (1.0 - u) * (1.0 - u) + 2.0 * (b - a) * u * (1.0 - u) + (1.0 - b) * u * u);
    (0..=64).map(|i| i as f64 / 64.0).map(|u| d(e[1], e[3], u) / d(e[0], e[2], u).max(1e-4)).fold(1.0, f64::max)
}
/// y(x) of a course that has no handles: 0 at 0, 1 at 1.
pub(crate) fn course(i: Interp, side: CourseSide, x: f64) -> f64 {
    use std::f64::consts::PI;
    let out = |x: f64| -> f64 {
        // (what decays is not quite at rest at the end: the rest of it is taken off evenly)
        let settled = |f: &dyn Fn(f64) -> f64| f(x) + x * (1.0 - f(1.0));
        match i {
            Interp::Bounce => {
                // three bounces of a quarter, a sixteenth and a sixty-fourth of the height
                const N: f64 = 7.5625;
                let (c, up) = match x * 2.75 {
                    s if s < 1.0 => (0.0, 0.0),
                    s if s < 2.0 => (1.5, 0.75),
                    s if s < 2.5 => (2.25, 0.9375),
                    _ => (2.625, 0.984375),
                };
                N * (x - c / 2.75).powi(2) + up
            }
            Interp::Elastic => settled(&|x| 1.0 - (-10.0 * x).exp2() * (x * 20.0 * PI / 3.0).cos()),
            _ => settled(&|x| 1.0 - (-7.0 * x).exp() * ((4.0 * PI * x).cos() + 7.0 / (4.0 * PI) * (4.0 * PI * x).sin())),
        }
    };
    match side {
        _ if x <= 0.0 => 0.0,
        _ if x >= 1.0 => 1.0,
        CourseSide::Out => out(x),
        CourseSide::In => 1.0 - out(1.0 - x),
        CourseSide::Both if x < 0.5 => 0.5 - 0.5 * out(1.0 - 2.0 * x),
        CourseSide::Both => 0.5 + 0.5 * out(2.0 * x - 1.0),
    }
}
/// Eases by name.
pub const PRESETS: [&str; 17] = [
    "linear", "hold", "ease_in", "ease_out", "ease_in_out", "back_in", "back_out", "back_in_out", "bounce_in", "bounce_out", "bounce_in_out", "elastic_in",
    "elastic_out", "elastic_in_out", "spring_in", "spring_out", "spring_in_out",
];
pub fn preset(name: &str) -> Option<(Interp, [f32; 4])> {
    let bezier = |e: [f32; 4]| (Interp::Bezier, e);
    Some(match name {
        "linear" => (Interp::Linear, EASE_DEFAULT),
        "hold" => (Interp::Hold, EASE_DEFAULT),
        "ease_in" => bezier([0.42, 0.0, 1.0, 1.0]),
        "ease_out" => bezier([0.0, 0.0, 0.58, 1.0]),
        "ease_in_out" => bezier([0.42, 0.0, 0.58, 1.0]),
        // a tenth of the way past the value: the cubic 2.70158 x³ - 1.70158 x²
        "back_in" => bezier([1.0 / 3.0, 0.0, 2.0 / 3.0, -0.567_193]),
        "back_out" => bezier([1.0 / 3.0, 1.567_193, 2.0 / 3.0, 1.0]),
        "back_in_out" => bezier([0.68, -0.6, 0.32, 1.6]),
        _ => {
            let (kind, side) = name.split_once('_')?;
            let i = match kind {
                "bounce" => Interp::Bounce,
                "elastic" => Interp::Elastic,
                "spring" => Interp::Spring,
                _ => return None,
            };
            let side = match side {
                "in" => CourseSide::In,
                "out" => CourseSide::Out,
                "in_out" => CourseSide::Both,
                _ => return None,
            };
            (i, side.ease())
        }
    })
}
/// The name of a course.
pub fn preset_of(i: Interp, side: CourseSide) -> Option<&'static str> {
    let e = side.ease();
    PRESETS.into_iter().find(|n| i.is_course() && preset(n) == Some((i, e)))
}
/// The segment after `a`, as an equal one with free handles.
pub fn freed(a: &Keyframe, b: &Keyframe) -> Keyframe {
    let d: [f32; 4] = std::array::from_fn(|c| b.v[c] - a.v[c]);
    let third = 1.0 / 3.0;
    match a.interp {
        Interp::Bezier => Keyframe { interp: Interp::Spline, h: [d.map(|x| x * a.ease[1]), d.map(|x| x * (a.ease[3] - 1.0))], ..*a },
        Interp::Linear => Keyframe {
            interp: Interp::Spline,
            ease: [third, third, 1.0 - third, 1.0 - third],
            h: [d.map(|x| x * third), d.map(|x| -x * third)],
            ..*a
        },
        _ => *a,
    }
}
/// A key at `t` that changes nothing: (the key before with its shorter segment, the new one). None: there is nothing to split.
pub fn split(a: &Keyframe, b: &Keyframe, t: Time) -> Option<(Keyframe, Keyframe)> {
    if t <= a.t || t >= b.t {
        return None;
    }
    let x = (t - a.t).0 as f64 / (b.t - a.t).0 as f64;
    if a.interp == Interp::Hold {
        return Some((*a, Keyframe { t, off: false, ..*a }));
    }
    if a.interp == Interp::Linear {
        let v = std::array::from_fn(|c| (a.v[c] as f64 + (b.v[c] - a.v[c]) as f64 * x) as f32);
        return Some((*a, Keyframe { t, v, off: false, ..*a }));
    }
    let f = freed(a, b);
    let mix = |p: f64, q: f64, k: f64| p + (q - p) * k;
    // de Casteljau of one coordinate: the inner points of both halves and the middle
    let cut = |p: [f64; 4], s: f64| {
        let (p01, p12, p23) = (mix(p[0], p[1], s), mix(p[1], p[2], s), mix(p[2], p[3], s));
        let (q0, q1) = (mix(p01, p12, s), mix(p12, p23, s));
        (p01, q0, mix(q0, q1, s), q1, p23)
    };
    let e = f.ease.map(f64::from);
    let (st, ease_l, ease_r) = {
        let st = solve_x(e[0], e[2], x);
        let (l1, l2, _, r1, r2) = cut([0.0, e[0], e[2], 1.0], st);
        let (lo, hi) = (|v: f64| (v / x).clamp(0.0, 1.0) as f32, |v: f64| ((v - x) / (1.0 - x)).clamp(0.0, 1.0) as f32);
        if a.interp != Interp::Path {
            (st, [lo(l1), 0.0, lo(l2), 1.0], [hi(r1), 0.0, hi(r2), 1.0])
        } else {
            // progress is cut like time
            let (m1, m2, u, n1, n2) = cut([0.0, e[1], e[3], 1.0], st);
            let (ul, ur) = (|v: f64| (v / u.max(1e-9)) as f32, |v: f64| ((v - u) / (1.0 - u).max(1e-9)) as f32);
            (at_length(&points(&f, b), u), [lo(l1), ul(m1), lo(l2), ul(m2)], [hi(r1), ur(n1), hi(r2), ur(n2)])
        }
    };
    let p = points(&f, b);
    let (mut h_l, mut h_r, mut v) = ([[0f32; 4]; 2], [[0f32; 4]; 2], [0f32; 4]);
    for c in 0..4 {
        let (l1, l2, m, r1, r2) = cut([p[0][c], p[1][c], p[2][c], p[3][c]], st);
        v[c] = m as f32;
        (h_l[0][c], h_l[1][c]) = ((l1 - p[0][c]) as f32, (l2 - m) as f32);
        (h_r[0][c], h_r[1][c]) = ((r1 - m) as f32, (r2 - p[3][c]) as f32);
    }
    Some((Keyframe { ease: ease_l, h: h_l, ..f }, Keyframe { t, v, ease: ease_r, h: h_r, off: false, ..f }))
}
/// Smooth handles for the keys in `which`: every segment at them becomes a spline (a path where `path`) whose tangent at a key runs between its
/// neighbours. Extremes stay extremes.
pub fn smooth(keys: &mut [Keyframe], which: impl Fn(usize) -> bool, path: bool) {
    let n = keys.len();
    if n < 2 {
        return;
    }
    let old = keys.to_vec();
    // slope of component c at key i, per flick
    let slope = |i: usize, c: usize| -> f64 {
        let d = |a: usize, b: usize| (old[b].v[c] - old[a].v[c]) as f64 / (old[b].t - old[a].t).0.max(1) as f64;
        if i == 0 || i + 1 == n {
            return 0.0;
        }
        let (l, r) = (d(i - 1, i), d(i, i + 1));
        if l * r <= 0.0 {
            return 0.0;
        }
        // monotone: at most three times the smaller slope
        let m = d(i - 1, i + 1);
        m.signum() * m.abs().min(3.0 * l.abs()).min(3.0 * r.abs())
    };
    // of a path: the direction at a key, and how long its handles are beside a neighbour
    let dist = |a: usize, b: usize| (0..4).map(|c| ((old[b].v[c] - old[a].v[c]) as f64).powi(2)).sum::<f64>().sqrt();
    let arm = |i: usize, to: usize| -> [f32; 4] {
        let (a, b) = if i == 0 || i + 1 == n { (i.min(to), i.max(to)) } else { (i - 1, i + 1) };
        let k = dist(i, to) / 3.0 / dist(a, b).max(1e-12) * if to > i { 1.0 } else { -1.0 };
        std::array::from_fn(|c| ((old[b].v[c] - old[a].v[c]) as f64 * k) as f32)
    };
    for i in 0..n - 1 {
        if !(which(i) || which(i + 1)) || old[i].interp == Interp::Hold {
            continue;
        }
        let (mut a, b) = (old[i], old[i + 1]);
        if a.interp.is_course() {
            // what springs has no tangents: it goes straight
            (a.interp, a.ease) = (Interp::Linear, EASE_DEFAULT)
        }
        let span = (b.t - a.t).0 as f64 / 3.0;
        let mut k = freed(&a, &b);
        if k.interp != Interp::Spline && k.interp != Interp::Path {
            continue;
        }
        if path {
            (k.interp, k.ease) = (Interp::Path, EASE_LINEAR)
        }
        if which(i) {
            k.h[0] = if path { arm(i, i + 1) } else { std::array::from_fn(|c| (slope(i, c) * span) as f32) };
            k.ease[0] = if path { k.ease[0] } else { 1.0 / 3.0 };
        }
        if which(i + 1) {
            k.h[1] = if path { arm(i + 1, i) } else { std::array::from_fn(|c| (-slope(i + 1, c) * span) as f32) };
            k.ease[2] = if path { k.ease[2] } else { 2.0 / 3.0 };
        }
        keys[i] = k;
    }
}
/// Progress equal to time.
pub const EASE_LINEAR: [f32; 4] = [1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0];
/// The direction of motion of a position at `t` (first two components); where it stands still, the one it came with or will leave with.
pub fn direction(keys: &[Keyframe], around: Around, t: Time) -> Option<[f32; 2]> {
    let on: Vec<Time> = keys.iter().filter(|k| !k.off).map(|k| k.t).collect();
    way(&on, &|t| eval_around(keys, around, t, false), t)
}
/// The direction of motion of a parameter that is a place, whether its axes have keyframes of their own or not.
pub fn direction_of(p: &ParamSet, id: &str, t: Time) -> Option<[f32; 2]> {
    let v = p.find(id)?;
    let Some(axes) = &v.axes else { return direction(v.keys.as_ref()?, v.around, t) };
    let mut on: Vec<Time> = axes.iter().take(2).flatten().filter(|k| !k.off).map(|k| k.t).collect();
    on.sort_unstable();
    on.dedup();
    way(&on, &|t| v.at(t, false), t)
}
/// The direction in which `at` goes, which moves between these times.
fn way(on: &[Time], at: &dyn Fn(Time) -> [f32; 4], t: Time) -> Option<[f32; 2]> {
    let (first, last) = (*on.first()?, *on.last()?);
    if first == last {
        return None;
    }
    let step = |t: Time| -> Option<[f32; 2]> {
        let d = Time((last - first).0 / 4000 + 1).max(Time(FLICKS / 2000));
        let (a, b) = (at(t - d), at(t + d));
        let v = [b[0] - a[0], b[1] - a[1]];
        let l = v[0].hypot(v[1]);
        (l > 1e-7).then(|| [v[0] / l, v[1] / l])
    };
    step(t).or_else(|| {
        // inside of the nearest earlier segment that moves, else the nearest later one
        let inner = |w: &[Time]| step(w[0] + Time((w[1] - w[0]).0 * 999 / 1000));
        let outer = |w: &[Time]| step(w[0] + Time((w[1] - w[0]).0 / 1000));
        on.windows(2).rev().filter(|w| w[1] <= t).find_map(inner).or_else(|| on.windows(2).filter(|w| w[1] > t).find_map(outer))
    })
}
/// How far a picture is turned along the path of its position, in degrees clockwise: nothing where it does not move.
pub fn turn_along(p: &ParamSet, t: Time) -> f32 {
    let s = crate::schemas::clip_video();
    if !p.b(s, crate::schemas::cv::ORIENT, t) || p.is_off("position") {
        return 0.0;
    }
    direction_of(p, "position", t).map_or(0.0, |d| d[1].atan2(d[0]).to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: f64) -> Time {
        Time::from_secs(s)
    }
    fn key(s: f64, v: [f32; 2], i: Interp) -> Keyframe {
        Keyframe { interp: i, ..Keyframe::vec(t(s), [v[0], v[1], 0.0, 0.0]) }
    }
    #[test]
    fn a_spline_is_a_cubic_per_component() {
        let a = Keyframe {
            h: [[5.0, 0.0, 0., 0.], [5.0, 0.0, 0., 0.]],
            ease: [1.0 / 3.0, 0., 2.0 / 3.0, 1.],
            ..key(0.0, [1.0, 2.0], Interp::Spline)
        };
        let k = [a, key(3.0, [1.0, 8.0], Interp::Linear)];
        // equal ends, free handles between them: 1 + 3·5·s(1−s)
        for i in 0..=30 {
            let s = i as f64 / 30.0;
            let v = eval_keys(&k, t(3.0 * s), false);
            let want = 1.0 + 15.0 * s * (1.0 - s);
            assert!((v[0] as f64 - want).abs() < 2e-5, "{s}: {} want {want}", v[0]);
            let y = 2.0 * (1.0 - s).powi(3) + 2.0 * 3.0 * (1.0 - s).powi(2) * s + 8.0 * 3.0 * (1.0 - s) * s * s + 8.0 * s.powi(3);
            assert!((v[1] as f64 - y).abs() < 2e-5);
        }
    }
    #[test]
    fn a_path_is_followed_at_an_even_speed() {
        // a quarter circle as a cubic, very uneven in its own parameter after the handles are pulled
        let a = Keyframe { h: [[0.0, 300.0, 0., 0.], [-20.0, 0.0, 0., 0.]], ease: EASE_LINEAR, ..key(0.0, [0.0, 0.0], Interp::Path) };
        let k = [a, key(1.0, [100.0, 100.0], Interp::Linear)];
        let n = 400;
        let at = |i: i32| eval_keys(&k, t(i as f64 / n as f64), false);
        let steps: Vec<f64> = (0..n).map(|i| (at(i + 1)[0] - at(i)[0]).hypot(at(i + 1)[1] - at(i)[1]) as f64).collect();
        let mean = steps.iter().sum::<f64>() / n as f64;
        assert!(
            steps.iter().all(|s| (s / mean - 1.0).abs() < 0.02),
            "{:?}",
            steps.iter().cloned().fold((9e9, 0.0), |a: (f64, f64), b| (a.0.min(b), a.1.max(b)))
        );
        // the positions are those of the curve
        let p = points(&k[0], &k[1]);
        for i in 0..=20 {
            let v = at(i * n / 20);
            let near = (0..=40_000)
                .map(|j| cubic(&p, j as f64 / 40_000.0))
                .map(|q| (q[0] - v[0] as f64).hypot(q[1] - v[1] as f64))
                .fold(9e9, f64::min);
            assert!(near < 0.02, "{near}");
        }
        let d = direction(&k, Around::STAY, t(0.0)).unwrap();
        assert!(d[0].abs() < 0.01 && d[1] > 0.99, "{d:?}");
        let e = direction(&k, Around::STAY, t(5.0)).unwrap();
        assert!(e[0] > 0.99, "held after the end: {e:?}");
    }
    #[test]
    fn splitting_changes_nothing() {
        let shapes = [Interp::Linear, Interp::Hold, Interp::Bezier, Interp::Spline, Interp::Path];
        let mut s = 99u64;
        let mut r = || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 40) as f32 / (1u64 << 24) as f32
        };
        for n in 0..300 {
            let i = shapes[n % shapes.len()];
            let mut a = key(1.0, [r() * 100.0, r() * 100.0], i);
            if i != Interp::Linear && i != Interp::Hold {
                a.ease = [r() * 0.8, r() * 1.2 - 0.1, 0.2 + r() * 0.8, r() * 1.2 - 0.1]
            }
            if i == Interp::Path {
                a.ease = [r() * 0.8, r(), 0.2 + r() * 0.8, r()]
            }
            if matches!(i, Interp::Spline | Interp::Path) {
                a.h = std::array::from_fn(|_| [r() * 80.0 - 40.0, r() * 80.0 - 40.0, 0.0, 0.0])
            }
            let b = key(1.0 + 0.2 + r() as f64 * 5.0, [r() * 100.0, r() * 100.0], Interp::Linear);
            let m = a.t + (b.t - a.t).mul_f64(0.05 + 0.9 * r() as f64);
            let (l, c) = split(&a, &b, m).unwrap();
            let (one, two) = ([a, b], [l, c, b]);
            for k in 0..=60 {
                let x = a.t + Time((b.t - a.t).0 * k / 60);
                let (p, q) = (eval_keys(&one, x, false), eval_keys(&two, x, false));
                for c in 0..2 {
                    assert!((p[c] - q[c]).abs() < 0.02, "{i:?} {n} at {k}: {p:?} {q:?}");
                }
            }
        }
    }
    #[test]
    fn smooth_handles() {
        let mut k = vec![
            key(0.0, [0.0, 0.0], Interp::Linear),
            key(1.0, [10.0, 0.0], Interp::Linear),
            key(2.0, [0.0, 0.0], Interp::Linear),
            key(3.0, [5.0, 0.0], Interp::Linear),
        ];
        smooth(&mut k, |_| true, false);
        assert!(k[..3].iter().all(|x| x.interp == Interp::Spline));
        // nowhere beyond the keys: extremes stay extremes
        for i in 0..=300 {
            let v = eval_keys(&k, t(i as f64 / 100.0), false)[0];
            assert!((-0.001..=10.001).contains(&v), "{i}: {v}");
        }
    }
}
