//! Automation that was played in: thinning a recorded move to keyframes, and writing it over what was there.
use crate::params::*;
use pn_base::*;

/// A recorded move: timeline (key) times and values, in time order.
pub type Move = Vec<(Time, f32)>;

/// The fewest of these points whose connecting lines stay within `tol` of all of them.
pub fn thin(points: &[(Time, f32)], tol: f32) -> Move {
    let mut v: Move = points.iter().copied().filter(|p| p.1.is_finite()).collect();
    v.sort_by_key(|p| p.0);
    // the last word at one time counts
    v.reverse();
    v.dedup_by_key(|p| p.0);
    v.reverse();
    if v.len() < 3 {
        return v;
    }
    let mut keep = vec![false; v.len()];
    (keep[0], keep[v.len() - 1]) = (true, true);
    let mut todo = vec![(0, v.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let span = (v[b].0 - v[a].0).0.max(1) as f64;
        let line = |i: usize| v[a].1 + (v[b].1 - v[a].1) * ((v[i].0 - v[a].0).0 as f64 / span) as f32;
        let worst = (a + 1..b).map(|i| (i, (v[i].1 - line(i)).abs())).max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, _)) = worst.filter(|w| w.1 > tol) {
            keep[i] = true;
            todo.push((a, i));
            todo.push((i, b));
        }
    }
    v.into_iter().zip(keep).filter(|x| x.1).map(|x| x.0).collect()
}
/// How a recorded move meets what was there.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Merge {
    /// Time in which it goes back to the automation that follows (or the value that stood there); zero: it stays.
    pub back: Time,
    /// The move is still going on: the last value holds.
    pub held: bool,
    /// The points are changes of what is there, not values.
    pub trim: bool,
    /// Largest deviation of the keyframes from the move.
    pub tol: f32,
}
impl Default for Merge {
    fn default() -> Self {
        Merge { back: Time(FLICKS / 5), held: false, trim: false, tol: 0.05 }
    }
}
const FOREVER: Time = Time(i64::MAX / 8);
/// Writes a move over the keyframes of parameter `id`. Outside of the move (and the time to go back) the curve is what it was.
pub fn write(p: &mut ParamSet, s: &ParamSchema, id: &str, points: &[(Time, f32)], m: Merge) -> Result<()> {
    let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
    ensure!(d.ty.comps() == 1 && d.ty != ParamType::Str, "'{id}' cannot be automated by moving it");
    ensure!(!points.is_empty(), "the move has no points");
    ensure!(p.around(id).stays(), "the keyframes of {id} repeat: a move cannot be written over what they repeat");
    let old: Vec<Keyframe> = p.keys(id).map(|k| k.iter().filter(|k| !k.off).copied().collect()).unwrap_or_default();
    let stood = p.float(s, id, Time::ZERO);
    let was = |t: Time| if old.is_empty() { stood } else { eval_keys(&old, t, d.ty.discrete())[0] };
    let mut pts: Move = points.to_vec();
    pts.sort_by_key(|x| x.0);
    let (a, b) = (pts[0].0, pts[pts.len() - 1].0);
    if m.trim {
        // what is there bends between the points: look at it there too
        let delta = |t: Time| {
            let i = pts.partition_point(|x| x.0 <= t).clamp(1, pts.len());
            let (x, y) = (pts[i - 1], pts[i.min(pts.len() - 1)]);
            let f = if y.0 > x.0 { ((t - x.0).0 as f64 / (y.0 - x.0).0 as f64) as f32 } else { 0.0 };
            x.1 + (y.1 - x.1) * f.clamp(0.0, 1.0)
        };
        let step = Time(FLICKS / 60);
        let mut at: Vec<Time> = pts.iter().map(|x| x.0).chain(old.iter().map(|k| k.t).filter(|t| *t > a && *t < b)).collect();
        let mut t = a + step;
        while t < b && at.len() < 100_000 {
            at.push(t);
            t = t + step;
        }
        at.sort_unstable();
        at.dedup();
        pts = at.iter().map(|t| (*t, was(*t) + delta(*t))).collect();
    }
    pts.iter_mut().for_each(|x| x.1 = x.1.clamp(d.min, d.max));
    let new = if d.ty.discrete() { steps(&pts) } else { thin(&pts, m.tol) };
    let interp = if d.ty.discrete() { Interp::Hold } else { Interp::Linear };
    let last = new[new.len() - 1].1;
    let end = if m.held { FOREVER } else { b + m.back };
    let mut out: Vec<Keyframe> = vec![];
    // what was there up to the move
    out.extend(before(&old, a, d.ty.discrete()));
    if out.is_empty() || (was(a) - new[0].1).abs() > m.tol || d.ty.discrete() {
        out.push(Keyframe::new(a - Time(1), was(a - Time(1))).with(if d.ty.discrete() { Interp::Hold } else { Interp::Linear }));
    }
    out.extend(new.iter().map(|x| Keyframe::new(x.0, x.1).with(interp)));
    if m.held {
        // nothing behind it counts yet
    } else if m.back.0 > 0 {
        if d.ty.discrete() {
            out.push(Keyframe::new(b + Time(1), was(b + Time(1))).with(Interp::Hold));
            out.extend(after(&old, b + Time(1), true));
        } else {
            out.push(Keyframe::new(end, was(end)).with(Interp::Linear));
            out.extend(after(&old, end, false));
        }
    } else if !old.is_empty() {
        let next = old.iter().find(|k| k.t > b).map(|k| k.t);
        out.push(Keyframe::new(b + Time(1), last).with(Interp::Hold));
        if next.is_some() {
            out.extend(old.iter().filter(|k| k.t > b).copied());
        }
    }
    out.sort_by_key(|k| k.t);
    out.dedup_by(|y, x| y.t == x.t);
    p.set_keys(s, id, out)
}
/// Points at which a discrete value changes.
fn steps(p: &[(Time, f32)]) -> Move {
    let mut v: Move = vec![];
    for x in p {
        if v.last().is_none_or(|l| l.1.round() != x.1.round()) {
            v.push((x.0, x.1.round()))
        }
    }
    v
}
/// The way to the next keyframe is neither a straight line nor a step.
fn curved(k: &Keyframe) -> bool {
    !matches!(k.interp, Interp::Linear | Interp::Hold)
}
/// Keyframes that keep the curve as it is up to `t`.
pub(crate) fn before(old: &[Keyframe], t: Time, discrete: bool) -> Vec<Keyframe> {
    let mut out: Vec<Keyframe> = old.iter().filter(|k| k.t < t).copied().collect();
    let Some(k) = out.last().copied() else { return out };
    let next = old.iter().find(|k| k.t >= t);
    if let Some(n) = next.filter(|_| curved(&k) && !discrete) {
        // a curved piece is cut: its first part is drawn with lines
        let (a, b) = (k.t, (t - Time(1)).min(n.t));
        if let Some(l) = out.last_mut() {
            l.interp = Interp::Linear;
        }
        out.extend(bake(old, a, b).into_iter().skip(1));
    } else if next.is_some() && k.interp == Interp::Linear {
        out.push(Keyframe::new(t - Time(1), eval_keys(old, t - Time(1), discrete)[0]).with(Interp::Linear));
    }
    out
}
/// Keyframes that keep the curve as it is from `t` on.
pub(crate) fn after(old: &[Keyframe], t: Time, discrete: bool) -> Vec<Keyframe> {
    let rest: Vec<Keyframe> = old.iter().filter(|k| k.t > t).copied().collect();
    let (Some(k), Some(n)) = (old.iter().rev().find(|k| k.t <= t), rest.first()) else { return rest };
    if curved(k) && !discrete {
        let mut out = bake(old, t, n.t);
        out.remove(0);
        out.pop();
        out.extend(rest);
        return out;
    }
    if k.interp == Interp::Hold || discrete {
        let mut out = vec![Keyframe::new(t + Time(1), eval_keys(old, t, discrete)[0]).with(Interp::Hold)];
        out.extend(rest);
        return out;
    }
    rest
}
/// The curve between two times as straight pieces, within 0.02 of it.
fn bake(old: &[Keyframe], a: Time, b: Time) -> Vec<Keyframe> {
    let n = ((b - a).0 / (FLICKS / 100)).clamp(2, 4000);
    let pts: Move = (0..=n).map(|i| a + Time(mul_div_floor((b - a).0, i, n))).map(|t| (t, eval_keys(old, t, false)[0])).collect();
    thin(&pts, 0.02).into_iter().map(|x| Keyframe::new(x.0, x.1).with(Interp::Linear)).collect()
}
/// Takes the keyframes of [a, b) away; the curve outside stays as it is, inside it is a straight line.
pub fn clear(p: &mut ParamSet, s: &ParamSchema, id: &str, a: Time, b: Time) -> Result<usize> {
    let Some(old) = p.keys(id).cloned() else { return Ok(0) };
    let n = old.iter().filter(|k| k.t >= a && k.t < b).count();
    if n == 0 {
        return Ok(0);
    }
    ensure!(p.around(id).stays(), "the keyframes of {id} repeat: a part of them cannot be taken out of what they repeat");
    if old.len() == n {
        p.clear_keys(s, id, a);
        return Ok(n);
    }
    // (an axis that has all of its keyframes there stands still at what it has at the beginning)
    let whole = p.find(id).cloned();
    p.change_keys(s, id, |c, l| {
        let left: Vec<Keyframe> = l.iter().filter(|k| k.t < a || k.t >= b).copied().collect();
        let at = |c: usize| whole.as_ref().map_or(0.0, |v| v.at(a, false)[c]);
        Ok(match c {
            Some(c) if left.is_empty() => vec![Keyframe::new(a, at(c))],
            _ => left,
        })
    })?;
    Ok(n)
}

/// A number over time, taken out of its parameter: keyframes, or one value.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub keys: Vec<Keyframe>,
    pub v: f32,
}
impl Curve {
    /// None: its keyframes repeat, which no list of them says.
    pub fn of(p: &ParamSet, s: &ParamSchema, id: &str) -> Option<Curve> {
        let keys: Vec<Keyframe> = p.keys(id).filter(|_| !p.is_off(id)).map(|k| k.iter().filter(|k| !k.off).copied().collect()).unwrap_or_default();
        (keys.is_empty() || p.around(id).stays()).then(|| Curve { v: p.float(s, id, Time::ZERO), keys })
    }
    pub fn at(&self, t: Time) -> f32 {
        if self.keys.is_empty() { self.v } else { eval_keys(&self.keys, t, false)[0] }
    }
    /// Lowest and highest value of its keyframes.
    pub fn range(&self) -> [f32; 2] {
        match self.keys.is_empty() {
            true => [self.v; 2],
            false => self.keys.iter().fold([f32::MAX, f32::MIN], |r, k| [r[0].min(k.v[0]), r[1].max(k.v[0])]),
        }
    }
    /// Becomes the value of a parameter; what is outside of its limits is brought into them.
    pub fn put(mut self, p: &mut ParamSet, s: &ParamSchema, d: &ParamDef) -> Result<()> {
        if self.keys.is_empty() {
            p.reset(d.id);
            return p.set_f(s, d.id, self.v.clamp(d.min, d.max));
        }
        self.keys.iter_mut().for_each(|k| k.v[0] = k.v[0].clamp(d.min, d.max));
        p.set_keys(s, d.id, self.keys)
    }
}
/// What `f` makes of several curves at every time, as keyframes. `straight`: straight pieces make straight pieces, which are exact; other ones are within 0.02.
pub fn combine(of: &[&Curve], straight: bool, f: impl Fn(&[f32]) -> f32) -> Curve {
    let at = |t: Time| f(&of.iter().map(|c| c.at(t)).collect::<Vec<_>>());
    let mut times: Vec<Time> = of.iter().flat_map(|c| c.keys.iter().map(|k| k.t)).collect();
    times.sort_unstable();
    times.dedup();
    let Some(first) = times.first() else { return Curve { keys: vec![], v: at(Time::ZERO) } };
    let mut keys: Vec<Keyframe> = vec![];
    let key = |t: Time| Keyframe::new(t, at(t));
    for w in times.windows(2) {
        let (a, b) = (w[0], w[1]);
        // the piece of every curve here
        let piece = |c: &Curve| c.keys.iter().rev().find(|k| k.t <= a).copied().filter(|k| c.keys.iter().any(|n| n.t > a) && k.t <= a);
        let pieces: Vec<Keyframe> = of.iter().filter_map(|c| piece(c)).collect();
        let moves = pieces.iter().any(|k| k.interp != Interp::Hold);
        let jumps = pieces.iter().any(|k| k.interp == Interp::Hold);
        if !moves {
            keys.push(key(a).with(Interp::Hold));
            continue;
        }
        let end = if jumps { b - Time(1) } else { b };
        if straight && !pieces.iter().any(curved) || end <= a {
            keys.push(key(a));
        } else {
            let n = ((end - a).0 / (FLICKS / 100)).clamp(2, 4000);
            let pts: Move = (0..=n).map(|i| a + Time(mul_div_floor((end - a).0, i, n))).map(|t| (t, at(t))).collect();
            let pts = thin(&pts, 0.02);
            keys.extend(pts[..pts.len() - 1].iter().map(|x| Keyframe::new(x.0, x.1)));
        }
        if jumps && end > a {
            keys.push(key(end).with(Interp::Hold));
        }
    }
    keys.push(key(times[times.len() - 1]));
    let same = keys.iter().all(|k| k.v[0] == keys[0].v[0]);
    match same {
        true => Curve { keys: vec![], v: at(*first) },
        false => Curve { keys, v: at(*first) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas;
    fn ms(x: i64) -> Time {
        Time(FLICKS / 1000 * x)
    }
    fn val(p: &ParamSet, t: Time) -> f32 {
        p.float(schemas::track_audio(), "volume", t)
    }
    /// A hand on a fader, 60 times a second.
    fn ride(a: i64, b: i64) -> Move {
        (0..=(b - a) * 60 / 1000).map(|i| ms(a) + Time(FLICKS / 60 * i)).map(|t| (t, -12.0 + 9.0 * (t.secs() * 1.7).sin() as f32 + 2.0 * (t.secs() * 5.3).cos() as f32)).collect()
    }
    #[test]
    fn a_ride_is_replayed_within_a_tenth_of_a_decibel_by_few_keys() {
        let s = schemas::track_audio();
        let mut p = ParamSet::default();
        let m = ride(1000, 9000);
        write(&mut p, s, "volume", &m, Merge::default()).unwrap();
        let worst = m.iter().map(|(t, v)| (val(&p, *t) - v).abs()).fold(0.0, f32::max);
        let n = p.keys("volume").unwrap().len();
        assert!(worst <= 0.1 && n < m.len() / 4, "{worst} {n} of {}", m.len());
        // in front of it and after it (a fifth of a second later) the fader stands where it stood
        assert!(val(&p, ms(0)) == 0.0 && val(&p, ms(999)) == 0.0 && val(&p, ms(9300)) == 0.0);
        assert!(val(&p, ms(9100)) < -1.0);
    }
    #[test]
    fn touch_keeps_what_is_around_it_and_latch_stays() {
        let s = schemas::track_audio();
        let mut p = ParamSet::default();
        let keys = vec![Keyframe::new(ms(0), -20.0), Keyframe::new(ms(4000), 0.0), Keyframe::new(ms(8000), -10.0)];
        for bez in [Interp::Linear, Interp::Bezier, Interp::Spline, Interp::Bounce, Interp::Elastic, Interp::Spring] {
            // (a free curve leaves the values at its ends)
            let free = if bez == Interp::Spline { [[9.0, 0.0, 0.0, 0.0], [5.0, 0.0, 0.0, 0.0]] } else { Default::default() };
            let keys: Vec<Keyframe> = keys.iter().map(|k| Keyframe { h: free, ease: if bez.is_course() { [2.0, 0.0, 0.0, 0.0] } else { k.ease }, ..k.with(bez) }).collect();
            p.set_keys(s, "volume", keys).unwrap();
            let before = p.clone();
            write(&mut p, s, "volume", &[(ms(5000), -30.0), (ms(6000), -30.0)], Merge::default()).unwrap();
            for t in [0, 1000, 2500, 4000, 4700, 4999, 6200, 6201, 7000, 7900, 9000] {
                assert!((val(&p, ms(t)) - val(&before, ms(t))).abs() < 0.03, "{bez:?} {t}: {} {}", val(&p, ms(t)), val(&before, ms(t)));
            }
            assert!((val(&p, ms(5500)) + 30.0).abs() < 1e-3);
            // held: everything behind is the last value for now
            let mut h = before.clone();
            write(&mut h, s, "volume", &[(ms(5000), -30.0), (ms(6000), -25.0)], Merge { held: true, ..Default::default() }).unwrap();
            assert!((val(&h, ms(60000)) + 25.0).abs() < 1e-3 && (val(&h, ms(4700)) - val(&before, ms(4700))).abs() < 0.03);
        }
        // on a fader without automation a latch stays where it was left
        let mut p = ParamSet::default();
        write(&mut p, s, "volume", &[(ms(1000), -6.0), (ms(2000), -9.0)], Merge { back: Time::ZERO, ..Default::default() }).unwrap();
        assert!(val(&p, ms(500)) == 0.0 && val(&p, ms(50000)) == -9.0);
    }
    #[test]
    fn trim_moves_what_is_there() {
        let s = schemas::track_audio();
        let mut p = ParamSet::default();
        p.set_keys(s, "volume", vec![Keyframe::new(ms(0), -20.0).with(Interp::Bezier), Keyframe::new(ms(10000), 0.0)]).unwrap();
        let before = p.clone();
        write(&mut p, s, "volume", &[(ms(2000), 3.0), (ms(8000), 3.0)], Merge { trim: true, ..Default::default() }).unwrap();
        for t in [2100, 3000, 5000, 7900] {
            assert!((val(&p, ms(t)) - val(&before, ms(t)) - 3.0).abs() < 0.1, "{t}");
        }
        assert!((val(&p, ms(1000)) - val(&before, ms(1000))).abs() < 0.03 && (val(&p, ms(9000)) - val(&before, ms(9000))).abs() < 0.03);
    }
    #[test]
    fn switches_write_steps_and_clearing_keeps_the_rest() {
        let s = schemas::track_audio();
        let mut p = ParamSet::default();
        write(&mut p, s, "eq_on", &[(ms(1000), 1.0), (ms(1500), 1.0), (ms(2000), 0.0), (ms(2500), 1.0), (ms(3000), 1.0)], Merge::default()).unwrap();
        let on = |t| p.float(s, "eq_on", ms(t)) > 0.5;
        assert!(!on(500) && on(1200) && !on(2200) && on(2700) && !on(3200));
        let mut p = ParamSet::default();
        p.set_keys(s, "volume", (0..5).map(|i| Keyframe::new(ms(i * 1000), -(i as f32))).collect()).unwrap();
        assert_eq!(clear(&mut p, s, "volume", ms(1000), ms(3000)).unwrap(), 2);
        assert!(val(&p, ms(4000)) == -4.0 && p.keys("volume").unwrap().len() == 3);
        assert_eq!(clear(&mut p, s, "volume", ms(0), ms(99000)).unwrap(), 3);
        assert!(!p.animated("volume") && write(&mut p, s, "nothing", &[(ms(0), 0.0)], Merge::default()).is_err());
    }
}
