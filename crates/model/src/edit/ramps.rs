//! Points of a speed ramp as a person thinks of them: the speed of a stretch, the speed over time, a speed without a corner.
use crate::{Interp, RemapPoint};
use pn_base::Time;

/// Where the inner points of a curve lie in time whose speed changes evenly.
const THIRD: f32 = 1.0 / 3.0;

fn mean(a: &RemapPoint, b: &RemapPoint) -> f64 {
    (b.src - a.src).0 as f64 / (b.t - a.t).0.max(1) as f64
}
/// The stretch between two points, given the speeds at its ends as shares of its mean speed (0 to 3: what a curve of four points can do and go one way).
fn course(begins: f64, ends: f64) -> [f32; 4] {
    // (without the sign of a nought)
    let y = |x: f64| x.clamp(0.0, 1.0) as f32 + 0.0;
    [THIRD, y(begins / 3.0), 1.0 - THIRD, y(1.0 - ends / 3.0)]
}
/// The speed right behind point `i`, and right before it (none outside of the points).
pub fn speeds_at(p: &[RemapPoint], i: usize) -> (Option<f64>, Option<f64>) {
    // an inner point that lies on the outer one leaves the direction to the other one
    let end = |m: f64, dx: f64, dy: f64, over: (f64, f64)| match () {
        _ if dx > 1e-6 => m * dy / dx,
        _ if dy > 1e-6 => m.signum() * f64::INFINITY,
        _ if over.0 > 1e-6 => m * over.1 / over.0,
        _ => m,
    };
    let of = |a: &RemapPoint, b: &RemapPoint, tail: bool| {
        let m = mean(a, b);
        let e = a.ease.map(f64::from);
        match (a.interp, tail) {
            (Interp::Hold, _) => 0.0,
            (Interp::Linear, _) => m,
            (_, false) => end(m, e[0], e[1], (e[2], e[3])),
            (_, true) => end(m, 1.0 - e[2], 1.0 - e[3], (1.0 - e[0], 1.0 - e[1])),
        }
    };
    let behind = p.get(i).zip(p.get(i + 1)).map(|(a, b)| of(a, b, false));
    let before = i.checked_sub(1).and_then(|k| p.get(k).zip(p.get(i))).map(|(a, b)| of(a, b, true));
    (behind, before)
}
/// How many times as long the stretch behind point `i` is at another speed (above 0; its direction stays).
pub fn longer(p: &[RemapPoint], i: usize, speed: f64) -> f64 {
    p.get(i).zip(p.get(i + 1)).map_or(1.0, |(a, b)| (b.src - a.src).abs().mul_f64(1.0 / speed).max(Time(1)).0 as f64 / (b.t - a.t).0.max(1) as f64)
}
/// The stretch behind point `i` becomes `k` times as long: it shows what it shows, the stretches beside it keep their speed. `shown`: from where to where of the ramp
/// is seen; what is seen first stays where it is, also where the stretch began before it. Returns how much longer what is seen becomes, too.
pub fn stretched(p: &[RemapPoint], i: usize, k: f64, shown: (Time, Time)) -> (Vec<RemapPoint>, Time) {
    let Some((a, b)) = p.get(i).zip(p.get(i + 1)) else { return (p.to_vec(), Time::ZERO) };
    let more = |from: Time, to: Time| if to > from { (to - from).mul_f64(k) - (to - from) } else { Time::ZERO };
    let head = shown.0.clamp(a.t, b.t);
    let (before, behind) = (more(a.t, head), more(head, b.t));
    let out = p.iter().enumerate().map(|(n, x)| RemapPoint { t: if n > i { x.t + behind } else { x.t - before }, ..*x }).collect();
    (out, more(head, shown.1.min(b.t)))
}
/// The stretch behind point `i` at another speed (above 0; its direction stays): it shows what it shows, the stretches behind it keep their speed.
pub fn stretch_at(p: &[RemapPoint], i: usize, speed: f64) -> Vec<RemapPoint> {
    let (first, last) = (p.first().map_or(Time::ZERO, |x| x.t), p.last().map_or(Time::ZERO, |x| x.t));
    stretched(p, i, longer(p, i, speed), (first, last)).0
}
/// The keys of a speed over time from `from` to `to` alone.
pub fn within(keys: &[(Time, f64)], from: Time, to: Time) -> Vec<(Time, f64)> {
    let at = |t: Time, first: bool| {
        // (of two at one time the one on the side of what is kept)
        let i = if first { keys.partition_point(|k| k.0 <= t) } else { keys.partition_point(|k| k.0 < t) };
        match (i.checked_sub(1).map(|n| keys[n]), keys.get(i)) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (t - a.0).0 as f64 / (b.0 - a.0).0.max(1) as f64,
            (Some(a), None) => a.1,
            (None, Some(b)) => b.1,
            _ => 1.0,
        }
    };
    let mut out: Vec<(Time, f64)> = keys.iter().copied().filter(|k| k.0 > from && k.0 < to).collect();
    if keys.first().is_some_and(|k| k.0 <= from) {
        out.insert(0, (from, at(from, true)))
    }
    if keys.last().is_some_and(|k| k.0 >= to) {
        out.push((to, at(to, false)))
    }
    out
}
/// Points of a speed over time that goes evenly from one key to the next: its integral, from `src` on; two keys at one time are a step. A speed of nought stands still, a negative one
/// goes back; where the direction changes between two keys a point is added, so that every stretch goes one way.
pub fn of_speeds(keys: &[(Time, f64)], src: Time) -> Vec<RemapPoint> {
    let mut all: Vec<(Time, f64)> = vec![];
    for (i, k) in keys.iter().enumerate() {
        if let Some(l) = i.checked_sub(1).map(|n| keys[n]).filter(|l| l.1 * k.1 < 0.0) {
            let turn = l.0 + (k.0 - l.0).mul_f64(l.1 / (l.1 - k.1));
            if turn > l.0 && turn < k.0 {
                all.push((turn, 0.0))
            }
        }
        all.push(*k)
    }
    // the sum is exact, only what is written is rounded
    let mut at = 0.0;
    let mut out: Vec<RemapPoint> = Vec::with_capacity(all.len());
    for (i, k) in all.iter().enumerate() {
        if let Some(l) = i.checked_sub(1).map(|n| all[n]) {
            at += (k.0 - l.0).0 as f64 * (l.1 + k.1) / 2.0;
        }
        // two keys at one time are a step: the second one begins what follows
        if all.get(i + 1).is_some_and(|n| n.0 == k.0) {
            continue;
        }
        let next = all.get(i + 1).filter(|n| (n.1 - k.1).abs() > 1e-9);
        let m = next.map_or(0.0, |n| (k.1 + n.1) / 2.0);
        let (interp, ease) = if m == 0.0 { (Interp::Linear, crate::EASE_DEFAULT) } else { (Interp::Bezier, course(k.1 / m, next.map_or(m, |n| n.1) / m)) };
        out.push(RemapPoint { t: k.0, src: src + Time(at.round() as i64), interp, ease });
    }
    out
}
/// The points as they are, the speed without a corner at those of `which` (all inner ones: `None`): on both sides of one it is the harmonic mean of
/// the stretches beside it, weighted by their lengths, and at one where the direction changes it is nought; so no stretch turns back.
pub fn smoothed(p: &[RemapPoint], which: Option<&[usize]>) -> Vec<RemapPoint> {
    let mut out = p.to_vec();
    let n = p.len();
    let held = |i: usize| p[i].interp == Interp::Hold;
    for i in 1..n.saturating_sub(1) {
        if which.is_some_and(|w| !w.contains(&i)) || held(i - 1) || held(i) {
            continue;
        }
        let (a, b) = (mean(&p[i - 1], &p[i]), mean(&p[i], &p[i + 1]));
        let (da, db) = ((p[i].t - p[i - 1].t).0 as f64, (p[i + 1].t - p[i].t).0 as f64);
        let (wa, wb) = (da + 2.0 * db, 2.0 * da + db);
        let v = if a * b <= 0.0 { 0.0 } else { (wa + wb) / (wa / a + wb / b) };
        // a straight stretch keeps its mean speed at its other end
        for (k, tail, m) in [(i - 1, true, a), (i, false, b)] {
            if m == 0.0 {
                continue;
            }
            if out[k].interp == Interp::Linear {
                (out[k].interp, out[k].ease) = (Interp::Bezier, course(1.0, 1.0));
            }
            let c = course(v / m, v / m);
            let e = &mut out[k].ease;
            if tail { (e[2], e[3]) = (c[2], c[3]) } else { (e[0], e[1]) = (c[0], c[1]) }
        }
    }
    out
}
/// The speed at a point of a ramp: where the stretch before it ends and where the one behind it begins (the same where there is no corner).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pace {
    pub t: Time,
    pub before: f64,
    pub behind: f64,
}
/// The speeds of a ramp whose speed goes evenly from point to point (what `of_speeds` makes); none of another one.
pub fn speeds(p: &[RemapPoint]) -> Option<Vec<Pace>> {
    let of = |a: &RemapPoint, b: &RemapPoint| {
        let m = mean(a, b);
        match a.interp {
            Interp::Linear => Some((m, m)),
            Interp::Bezier => {
                let e = a.ease.map(f64::from);
                let (v, w) = (m * 3.0 * e[1], m * 3.0 * (1.0 - e[3]));
                let thirds = (e[0] - 1.0 / 3.0).abs() < 1e-4 && (e[2] - 2.0 / 3.0).abs() < 1e-4;
                (thirds && ((v + w) / 2.0 - m).abs() < 1e-4 * (1.0 + m.abs())).then_some((v, w))
            }
            _ => None,
        }
    };
    let each: Vec<(f64, f64)> = p.windows(2).map(|w| of(&w[0], &w[1])).collect::<Option<_>>()?;
    let first = each.first()?.0;
    let mut out: Vec<Pace> = vec![Pace { t: p[0].t, before: first, behind: first }];
    for (i, e) in each.iter().enumerate() {
        let behind = each.get(i + 1).map_or(e.1, |n| n.0);
        // (written as 32 bits)
        let one = (behind - e.1).abs() < 1e-5 * (1.0 + e.1.abs());
        out.push(Pace { t: p[i + 1].t, before: if one { behind } else { e.1 }, behind });
    }
    Some(out)
}
/// The keys of these speeds, two where one is a step.
pub fn keys(v: &[Pace]) -> Vec<(Time, f64)> {
    let mut out = vec![];
    for (i, p) in v.iter().enumerate() {
        if i > 0 {
            out.push((p.t, p.before))
        }
        if i + 1 < v.len() && (i == 0 || p.behind != p.before) {
            out.push((p.t, p.behind))
        }
    }
    out
}
/// The speed at a time, as it is seen outside of the points: at the ends.
pub fn pace(v: &[Pace], t: Time) -> f64 {
    let i = v.partition_point(|p| p.t <= t);
    match (i.checked_sub(1).map(|k| v[k]), v.get(i)) {
        (Some(a), Some(b)) => a.behind + (b.before - a.behind) * (t - a.t).0 as f64 / (b.t - a.t).0.max(1) as f64,
        (Some(a), None) => a.before,
        (None, Some(b)) => b.behind,
        _ => 1.0,
    }
}
