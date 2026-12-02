//! Shapes in time: what is no number (the curves of a node, the points of a window) has keyframes all the same. The shapes are kept beside the parameters, and
//! a parameter whose value is the number of one has the keys: their times, their easing and what is done with them are those of every other.
use crate::params::*;
use pn_base::*;

/// Parameter of `schemas::node()`: which of `Node::shapes`.
pub const CURVES: &str = "curve_shape";
/// Parameter of `schemas::window()`: which of `Window::shapes`.
pub const POINTS: &str = "shape";
/// Shapes of one object.
pub const MOST: usize = 4096;

/// Between which two shapes a moment is, and how far from the first. None: there are none, the one shape holds.
pub fn between(p: &ParamSet, id: &str, t: Time) -> Option<(usize, usize, f32)> {
    let v = p.find(id).filter(|_| !p.is_off(id))?;
    let at = |x: f32| x.round().max(0.0) as usize;
    let Some(keys) = v.keys.as_ref().filter(|k| !k.is_empty()) else {
        let x = v.v[0].max(0.0);
        return Some((x.floor() as usize, x.ceil() as usize, x.fract()));
    };
    let on: Vec<&Keyframe> = keys.iter().filter(|k| !k.off).collect();
    let Some(last) = on.len().checked_sub(1) else { return Some((at(keys[0].v[0]), at(keys[0].v[0]), 0.0)) };
    // the numbers of shapes say nothing about their order: how far it is from one key to the next is asked of their places
    let places: Vec<Keyframe> = on.iter().enumerate().map(|(i, k)| Keyframe { v: [i as f32, 0.0, 0.0, 0.0], h: Default::default(), ..**k }).collect();
    let x = eval_around(&places, v.around, t, false)[0];
    let inside = t >= on[0].t && t <= on[last].t;
    let i = if inside { on.partition_point(|k| k.t <= t).saturating_sub(1) } else { x.floor().max(0.0) as usize }.min(last);
    let j = (i + 1).min(last);
    Some((at(on[i].v[0]), at(on[j].v[0]), if i == j { 0.0 } else { x - i as f32 }))
}
/// A key at `t` with this shape; others keep theirs (one that two keys share is not changed). What no key has any more goes.
pub fn set_key<S: Clone>(p: &mut ParamSet, s: &ParamSchema, id: &str, shapes: &mut Vec<S>, t: Time, shape: S, hold: bool) -> Result<()> {
    ensure!(shapes.len() < MOST, "there are {MOST} shapes already");
    let had = p.keys(id).and_then(|k| k.iter().find(|k| k.t == t).copied());
    shapes.push(shape);
    let mut k = had.unwrap_or_else(|| {
        // as the key before it goes on
        let near = p.keys(id).and_then(|k| k[..k.partition_point(|x| x.t < t)].last().copied());
        Keyframe::new(t, 0.0).with(near.map_or(if hold { Interp::Hold } else { Interp::Linear }, |n| n.interp))
    });
    k.v = [(shapes.len() - 1) as f32, 0.0, 0.0, 0.0];
    p.add_key(s, id, k)?;
    tidy(p, s, id, shapes)
}
/// Shapes in the order of their keys, each once; without keys all of them go but the one that holds.
pub fn tidy<S: Clone>(p: &mut ParamSet, s: &ParamSchema, id: &str, shapes: &mut Vec<S>) -> Result<()> {
    let Some(keys) = p.keys(id).filter(|k| !k.is_empty()).cloned() else {
        if p.find(id).is_none() {
            shapes.clear()
        }
        return Ok(());
    };
    let (mut kept, mut new): (Vec<S>, Vec<Keyframe>) = (vec![], vec![]);
    for k in keys.iter() {
        let Some(x) = shapes.get(k.v[0].round().max(0.0) as usize).or(shapes.last()).cloned() else { continue };
        new.push(Keyframe { v: [kept.len() as f32, 0.0, 0.0, 0.0], ..*k });
        kept.push(x)
    }
    let around = p.around(id);
    p.set_keys(s, id, new)?;
    p.set_around(s, id, around)?;
    *shapes = kept;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas;
    #[test]
    fn places_and_not_numbers() {
        let s = schemas::window();
        let (mut p, mut shapes) = (ParamSet::default(), vec![]);
        assert_eq!(between(&p, POINTS, Time::ZERO), None);
        for (t, v) in [(2, 'c'), (0, 'a'), (1, 'b')] {
            set_key(&mut p, s, POINTS, &mut shapes, Time::SECOND * t, v, false).unwrap();
        }
        assert_eq!(shapes, ['a', 'b', 'c']);
        assert_eq!(between(&p, POINTS, Time::SECOND / 2), Some((0, 1, 0.5)));
        assert_eq!(between(&p, POINTS, Time::SECOND * 3 / 2), Some((1, 2, 0.5)));
        assert_eq!(between(&p, POINTS, Time::SECOND * 9), Some((2, 2, 0.0)));
        // one that is gone is not passed
        assert!(p.remove_key(POINTS, Time::SECOND, Time::ZERO));
        assert_eq!(between(&p, POINTS, Time::SECOND), Some((0, 2, 0.5)));
        tidy(&mut p, s, POINTS, &mut shapes).unwrap();
        assert_eq!((shapes.clone(), between(&p, POINTS, Time::SECOND)), (vec!['a', 'c'], Some((0, 1, 0.5))));
        // held, eased, and at its place again
        set_key(&mut p, s, POINTS, &mut shapes, Time::ZERO, 'x', true).unwrap();
        assert_eq!(shapes, ['x', 'c']);
        let mut k = p.keys(POINTS).unwrap().to_vec();
        k[0].interp = Interp::Hold;
        p.set_keys(s, POINTS, k).unwrap();
        assert_eq!(between(&p, POINTS, Time::SECOND), Some((0, 1, 0.0)));
        assert_eq!(between(&p, POINTS, Time::SECOND * 2), Some((1, 1, 0.0)));
    }
}
