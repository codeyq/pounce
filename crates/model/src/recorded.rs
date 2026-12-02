//! A move of a parameter that was recorded while it played (key-auto): the fewest keyframes whose lines stay within a tolerance of every value that was seen.
use crate::params::*;
use pn_base::*;

/// How far from what was seen a keyframe line may be, as long as nobody says otherwise: half a pixel, a tenth of a degree, a thousandth of the slider.
pub fn tolerance(d: &ParamDef) -> f32 {
    match d.unit {
        "px" => 0.5,
        "°" | "deg" => 0.1,
        _ => ((d.smax - d.smin).abs() * 1e-3).max(1e-6),
    }
}
/// In time order, the last word at one time.
fn ordered(points: &[(Time, [f32; 4])]) -> Vec<(Time, [f32; 4])> {
    let mut v: Vec<_> = points.iter().copied().filter(|p| p.1.iter().all(|x| x.is_finite())).collect();
    v.sort_by_key(|p| p.0);
    v.reverse();
    v.dedup_by_key(|p| p.0);
    v.reverse();
    v
}
/// The fewest of these points whose connecting lines stay within `tol` of all of them, in every component.
pub fn thin(points: &[(Time, [f32; 4])], tol: f32) -> Vec<(Time, [f32; 4])> {
    let v = ordered(points);
    if v.len() < 3 {
        return v;
    }
    let mut keep = vec![false; v.len()];
    (keep[0], keep[v.len() - 1]) = (true, true);
    let mut todo = vec![(0, v.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let span = (v[b].0 - v[a].0).0.max(1) as f64;
        let off = |i: usize| {
            let f = (v[i].0 - v[a].0).0 as f64 / span;
            (0..4).map(|k| (v[i].1[k] as f64 - (v[a].1[k] as f64 + (v[b].1[k] as f64 - v[a].1[k] as f64) * f)).abs()).fold(0.0, f64::max)
        };
        // (a little less than is allowed: what is stored are floats)
        if let Some((i, _)) = (a + 1..b).map(|i| (i, off(i))).max_by(|x, y| x.1.total_cmp(&y.1)).filter(|w| w.1 > tol as f64 * 0.98) {
            keep[i] = true;
            todo.push((a, i));
            todo.push((i, b));
        }
    }
    v.into_iter().zip(keep).filter(|x| x.1).map(|x| x.0).collect()
}
/// Writes a recorded move over the keyframes of a parameter: those between its first and last point go, the others stay. Of one whose axes have keyframes of their own
/// those axes have the move that are named (`which`). Returns how many keyframes the move has.
pub fn write(p: &mut ParamSet, s: &ParamSchema, id: &str, points: &[(Time, [f32; 4])], tol: f32, which: [bool; 4]) -> Result<usize> {
    let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
    ensure!(d.ty != ParamType::Str, "{id} is a text: it has no moves that could be recorded");
    ensure!(p.around(id).stays(), "the keyframes of {id} repeat: a move cannot be written over what they repeat");
    ensure!(!p.is_off(id), "{id} is off: switch it on first");
    ensure!(tol > 0.0 && tol.is_finite(), "tolerance: more than 0");
    let mut pts = ordered(points);
    ensure!(!pts.is_empty(), "the move has no points");
    let n = d.ty.comps();
    pts.iter_mut().for_each(|x| x.1 = std::array::from_fn(|k| if k < n { x.1[k].clamp(d.min, d.max) } else { 0.0 }));
    let (a, b) = (pts[0].0, pts[pts.len() - 1].0);
    let hold = d.ty.discrete();
    let new = if hold {
        let mut v: Vec<(Time, [f32; 4])> = vec![];
        for x in &pts {
            let y = x.1.map(f32::round);
            if v.last().is_none_or(|l| l.1 != y) {
                v.push((x.0, y))
            }
        }
        v
    } else {
        thin(&pts, tol)
    };
    let keys: Vec<Keyframe> = new.iter().map(|x| Keyframe::vec(x.0, x.1).with(if hold { Interp::Hold } else { Interp::Linear })).collect();
    p.put_between(s, id, (a, b), &keys, which)?;
    Ok(new.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas;
    fn ms(x: i64) -> Time {
        Time(FLICKS / 1000 * x)
    }
    /// A hand that moves, 60 times a second: the trace is played back within the tolerance, in every component, by a fraction of the points; before and after
    /// it the keyframes are what they were.
    #[test]
    fn a_trace_is_played_back_within_its_tolerance_by_few_keys() {
        let hand = |t: f64, k: usize| ((t * (1.1 + 0.6 * k as f64)).sin() * 0.4 + (t * 5.0 + k as f64).cos() * 0.05) as f32;
        let at = |i: i64| ms(1000) + Time(FLICKS / 60 * i);
        for (s, id, n) in [(schemas::node(), "exposure", 1), (schemas::clip_video(), "position", 2), (schemas::node(), "gain", 4), (schemas::clip_video(), "rotation", 1), (schemas::window(), "center", 2)] {
            let d = s.def(id).unwrap();
            // (as far as a hand goes in eight seconds: a picture across its whole range would be as many keys as points)
            let k = ((d.smax - d.smin) * 0.5).min(60.0);
            let m: Vec<(Time, [f32; 4])> = (0..=480).map(|i| (at(i), std::array::from_fn(|c| if c < n { (d.smin + d.smax) * 0.5 * (k < 60.0) as u8 as f32 + k * hand(at(i).secs(), c) } else { 0.0 }))).collect();
            for tol in [tolerance(d), k * 0.02] {
                let mut p = ParamSet::default();
                p.set_keys(s, id, vec![Keyframe::vec(ms(0), d.def), Keyframe::vec(ms(5000), d.def), Keyframe::vec(ms(20000), [d.max; 4])]).unwrap();
                let wrote = write(&mut p, s, id, &m, tol, [true; 4]).unwrap();
                let worst = m.iter().flat_map(|(t, v)| { let got = p.value(s, id, *t); (0..n).map(move |c| (got[c] - v[c].clamp(d.min, d.max)).abs()) }).fold(0.0, f32::max);
                assert!(worst <= tol, "{id}: {worst} of {tol}");
                let keys = p.keys(id).unwrap();
                assert!(wrote < m.len() / 2 && keys.len() == wrote + 2, "{id}: {wrote} keys of {} points at {tol}", m.len());
                assert!(keys[0].t == ms(0) && keys.last().unwrap().t == ms(20000), "{id}: what is beside it stays");
            }
            // ten times as far off, far fewer
            let count = |tol: f32| thin(&m, tol).len();
            assert!(count(k * 0.04) * 2 < count(k * 0.002), "{id}");
        }
    }
    #[test]
    fn switches_are_steps_and_a_still_hand_is_one_key() {
        let s = schemas::node();
        let mut p = ParamSet::default();
        let on: Vec<(Time, [f32; 4])> = (0..60).map(|i| (ms(i * 20), [(i / 20 % 2) as f32, 0.0, 0.0, 0.0])).collect();
        assert_eq!(write(&mut p, s, "key_invert", &on, 0.1, [true; 4]).unwrap(), 3);
        assert!(on.iter().all(|(t, v)| p.value(s, "key_invert", *t)[0] == v[0]));
        let still: Vec<(Time, [f32; 4])> = (0..60).map(|i| (ms(i * 20), [0.5, 0.0, 0.0, 0.0])).collect();
        assert_eq!(write(&mut p, s, "exposure", &still, 0.01, [true; 4]).unwrap(), 2);
        // what it cannot be
        assert!(write(&mut p, s, "exposure", &[], 0.01, [true; 4]).is_err() && write(&mut p, s, "exposure", &still, 0.0, [true; 4]).is_err() && write(&mut p, s, "nothing", &still, 0.01, [true; 4]).is_err());
        // beyond the limits of a parameter it stops there
        write(&mut p, s, "exposure", &[(ms(0), [1e9, 0.0, 0.0, 0.0]), (ms(10), [-1e9, 0.0, 0.0, 0.0])], 0.01, [true; 4]).unwrap();
        assert!((s.def("exposure").unwrap().max, s.def("exposure").unwrap().min) == (p.value(s, "exposure", ms(0))[0], p.value(s, "exposure", ms(10))[0]));
    }
}
