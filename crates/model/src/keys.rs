//! Keyframes changed as they are: where the axes of a vector have their own, each of them keeps its own. Whoever changes keyframes does it by one of these:
//! `map_key_times` and `retime_keys` (times), `map_values` (values), `change_keys` (any list by itself), `put_between` (new ones in a stretch), `take` (from another
//! set), `joined` (two parts of a clip), `unite_close` (one list that does what the axes did). One list in the place of all there is: `replace_keys`, on purpose.
use crate::params::*;
use pn_base::*;
use std::sync::Arc;

/// As a number: what an axis is.
fn number(d: &ParamDef) -> ParamDef {
    ParamDef { ty: ParamType::Float, ..d.clone() }
}
fn named<'a>(s: &'a ParamSchema, id: &str) -> Result<&'a ParamDef> {
    s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))
}
fn outside(k: &[Keyframe], (a, b): (Time, Time)) -> impl Iterator<Item = Keyframe> + '_ {
    k.iter().filter(move |k| k.t < a || k.t > b).copied()
}
impl ParamSet {
    /// Every list of keyframes of a parameter through `f`: that of the whole (`None`), or that of each axis which has some (its number; a keyframe of it is a number,
    /// `v[0]`). A list that becomes empty leaves the value of its first keyframe. False: there are no keyframes.
    pub fn change_keys(&mut self, s: &ParamSchema, id: &str, mut f: impl FnMut(Option<usize>, &[Keyframe]) -> Result<Vec<Keyframe>>) -> Result<bool> {
        let d = named(s, id)?;
        let mut done = Applied::default();
        let Some(p) = self.held(id).filter(|p| p.keys.as_ref().is_some_and(|k| !k.is_empty())) else { return Ok(false) };
        match p.axes.clone() {
            None => {
                let old = p.keys.clone().unwrap_or_default();
                let mut new = f(None, &old)?;
                clean_keys(d, &mut new, &mut done)?;
                if new.is_empty() {
                    (p.v, p.keys, p.around) = (old[0].v, None, Around::STAY)
                } else {
                    p.keys = Some(Arc::new(new))
                }
            }
            Some(a) => {
                let (one, mut lists, mut v) = (number(d), Vec::clone(&a), p.v);
                for (c, l) in lists.iter_mut().enumerate().filter(|x| !x.1.is_empty()) {
                    let mut new = f(Some(c), l)?;
                    clean_keys(&one, &mut new, &mut done)?;
                    if new.is_empty() {
                        v[c] = l[0].v[0]
                    }
                    *l = new
                }
                (p.axes, p.v) = (Some(Arc::new(lists)), v);
                p.gather()
            }
        }
        done.log();
        Ok(true)
    }
    /// Keyframes (of the whole) in the place of those from `a` to `b`, both included; before and behind that there is what there was. Where the axes have their own
    /// only those get them that are named (`which`), and each keeps its own around them.
    pub fn put_between(&mut self, s: &ParamSchema, id: &str, (a, b): (Time, Time), new: &[Keyframe], which: [bool; 4]) -> Result<()> {
        let d = named(s, id)?;
        if !self.split(id) {
            let old = self.keys(id).cloned().unwrap_or_default();
            return self.set_keys(s, id, outside(&old, (a, b)).chain(new.iter().copied()).collect());
        }
        let mut done = Applied::default();
        if let Some(p) = self.held(id) {
            let (one, mut lists) = (number(d), p.axes.as_deref().cloned().unwrap_or_default());
            for (c, l) in lists.iter_mut().enumerate().filter(|x| which[x.0]) {
                let mut all: Vec<Keyframe> = outside(l, (a, b)).chain(new.iter().map(|k| of_axis(k, c))).collect();
                clean_keys(&one, &mut all, &mut done)?;
                *l = all
            }
            p.axes = Some(Arc::new(lists));
            p.gather()
        }
        done.log();
        Ok(())
    }
    /// Keyframes of one axis (numbers, `v[0]`), as files of other programs have them one after the other. Where all axes that move do so at the same times in the same
    /// way it is one list of the whole; else every axis has its own.
    pub fn put_axis_list(&mut self, s: &ParamSchema, id: &str, c: usize, mut list: Vec<Keyframe>) -> Result<()> {
        let d = named(s, id)?;
        let n = d.ty.comps();
        if n < 2 {
            return self.set_keys(s, id, list);
        }
        ensure!(c < n, "{id} has {n} axes");
        let mut done = Applied::default();
        clean_keys(&number(d), &mut list, &mut done)?;
        let was = self.find(id).cloned();
        let v = was.as_ref().map_or(d.def, |p| p.v);
        let mut lists: Vec<Vec<Keyframe>> = match was.as_ref().map(|p| (p.axes.as_deref(), p.keys.as_deref())) {
            Some((Some(a), _)) => a.clone(),
            Some((_, Some(k))) if !k.is_empty() => {
                ensure!(!k.iter().any(|k| k.interp == Interp::Path), "{id} follows a path, which is one curve for all of its axes");
                (0..n).map(|c| k.iter().map(|k| of_axis(k, c)).collect()).collect()
            }
            _ => vec![vec![]; n],
        };
        lists[c] = list;
        let still = |l: &[Keyframe]| l.iter().all(|k| k.v[0] == l[0].v[0] && k.h == [[0.0; 4]; 2]);
        let way = |l: &[Keyframe]| l.iter().map(|k| (k.t, k.interp, k.ease.map(f32::to_bits), k.off)).collect::<Vec<_>>();
        let Some(lead) = lists.iter().find(|l| !still(l)).or(lists.iter().find(|l| !l.is_empty())).cloned() else { return Ok(()) };
        if lists.iter().all(|l| still(l) || way(l) == way(&lead)) {
            let at = |c: usize, j: usize| if still(&lists[c]) { lists[c].first().map_or(v[c], |k| k.v[0]) } else { lists[c][j].v[0] };
            let h = |c: usize, j: usize, e: usize| if still(&lists[c]) { 0.0 } else { lists[c][j].h[e][0] };
            let all = lead.iter().enumerate().map(|(j, k)| Keyframe {
                v: std::array::from_fn(|c| if c < n { at(c, j) } else { 0.0 }),
                h: std::array::from_fn(|e| std::array::from_fn(|c| if c < n { h(c, j, e) } else { 0.0 })),
                ..*k
            });
            let all = all.collect();
            return self.replace_keys(s, id, all);
        }
        let mut p = ParamValue { id: id.into(), comps: n as u8, v, keys: None, around: was.map_or(Around::STAY, |p| p.around), text: None, axes: Some(Arc::new(lists)) };
        p.gather();
        self.adopt_value(id, Some(&p));
        done.log();
        Ok(())
    }
    /// One axis at a number, as `put_axis_list`: the others keep their keyframes.
    pub fn put_axis_still(&mut self, s: &ParamSchema, id: &str, c: usize, v: f32) -> Result<()> {
        let t = self.keys(id).and_then(|k| k.first()).map_or(Time::ZERO, |k| k.t);
        self.put_axis_list(s, id, c, vec![Keyframe::new(t, v)])
    }
    /// A change of values makes one axis of what others have, so that no axis can keep its own times.
    pub(crate) fn mixes(&self, id: &str, n: usize, f: &dyn Fn(Time, [f32; 4]) -> [f32; 4]) -> bool {
        let (Some(p), Some(keys)) = (self.find(id), self.keys(id)) else { return false };
        keys.iter().take(8).any(|k| {
            let v = p.at(k.t, false);
            let was = f(k.t, v);
            (0..n).any(|o| {
                let mut w = v;
                w[o] += 0.01 + v[o].abs() * 0.01;
                let is = f(k.t, w);
                (0..n).any(|c| c != o && is[c] != was[c])
            })
        })
    }
    /// `unite`, and where it goes straight because the axes do not go the same way, keyframes on lines that are close to what they do. Nobody sees the difference.
    pub fn unite_close(&mut self, s: &ParamSchema, id: &str) -> Result<()> {
        let d = named(s, id)?;
        let Some(was) = self.find(id).cloned() else { return Ok(()) };
        let straight = self.unite_at(s, id)?;
        let Some(p) = self.held(id) else { return Ok(()) };
        let keys = p.keys.as_deref().cloned().unwrap_or_default();
        let tol = ((d.smax - d.smin).abs() * 1e-5).max(1e-6);
        let mut out = vec![];
        for (j, k) in keys.iter().enumerate() {
            out.push(*k);
            let Some(next) = keys.get(j + 1).filter(|_| straight.contains(&j)) else { continue };
            let span = (next.t - k.t).0;
            const N: i64 = 512;
            // (up to the moment before the next one: what is held jumps there)
            let times = (0..=N).map(|i| if i == N { next.t - Time(1) } else { k.t + Time(mul_div_floor(span, i, N)) });
            let seen: Vec<(Time, [f32; 4])> = times.filter(|t| *t > k.t).map(|t| (t, was.at(t, false))).collect();
            let all: Vec<(Time, [f32; 4])> = std::iter::once((k.t, k.v)).chain(seen).collect();
            let before = |t: Time| t == next.t - Time(1);
            // (a jump is two keyframes one flick apart, the first of them held; without one the next keyframe is the end of the line)
            let jumps = all.last().is_some_and(|l| (0..d.ty.comps()).any(|c| (l.1[c] - next.v[c]).abs() > tol * 10.0));
            let lines = crate::recorded::thin(&all, tol).into_iter().skip(1).filter(|(t, _)| jumps || !before(*t));
            out.extend(lines.map(|(t, v)| Keyframe::vec(t, v).with(if before(t) { Interp::Hold } else { Interp::Linear })))
        }
        p.keys = Some(Arc::new(out));
        Ok(())
    }
    /// One set for two parts of a clip that touch at `cut` (time of the clip): before it what `self` does, from it on what `r` does. Every parameter that is
    /// not the same in both gets the keyframes of each on its own side, every axis its own where axes have their own. None: no keyframes do that, or what differs are
    /// not keyframes. `a` to `b`: what is shown of the two, looked at every `step`.
    pub(crate) fn joined(&self, r: &ParamSet, s: Option<&ParamSchema>, (a, cut, b): (Time, Time, Time), step: Time) -> Option<ParamSet> {
        if self == r {
            return Some(self.clone());
        }
        if !self.same_switches(r) {
            return None;
        }
        let mut out = self.clone();
        let ids: Vec<Arc<str>> = self.iter().chain(r.iter()).filter(|v| self.find(&v.id) != r.find(&v.id)).map(|v| v.id.clone()).collect();
        for id in ids {
            let d = &s?.defs[s?.find(&id)?];
            let (x, y) = (self.find(&id), r.find(&id));
            // (texts are settings)
            if [x, y].iter().flatten().any(|v| v.text.is_some()) {
                return None;
            }
            let n = d.ty.comps().max(1);
            let around = [x, y].into_iter().flatten().find(|v| v.keys.as_ref().is_some_and(|k| !k.is_empty())).map_or(Around::STAY, |v| v.around);
            let parts = Parts { span: (a, cut, b), step, around, discrete: d.ty.discrete() };
            let mut v = x.or(y)?.clone();
            if [x, y].iter().flatten().all(|v| v.axes.is_none()) {
                let of = |v: Option<&ParamValue>| Part { keys: v.and_then(|v| v.keys.as_deref().cloned()).unwrap_or_default(), v: v.map_or(d.def, |v| v.v), around: v.map_or(Around::STAY, |v| v.around) };
                // (values that are simply different are settings)
                // (an animated parameter has no static value)
                (v.v, v.keys, v.around) = ([0.0; 4], Some(Arc::new(parts.one(&of(x), &of(y), n).filter(|k| !k.is_empty())?)), around)
            } else {
                let of = |v: Option<&ParamValue>, c: usize| {
                    let Some(p) = v else { return Part { keys: vec![], v: [d.def[c], 0.0, 0.0, 0.0], around: Around::STAY } };
                    let keys = match &p.axes {
                        Some(l) => l.get(c).cloned().unwrap_or_default(),
                        None => p.keys.iter().flat_map(|k| k.iter()).map(|k| of_axis(k, c)).collect(),
                    };
                    Part { keys, v: [p.v[c], 0.0, 0.0, 0.0], around: p.around }
                };
                // (a path is one curve for all axes)
                if [x, y].iter().flatten().any(|v| v.axes.is_none() && v.keys.iter().flat_map(|k| k.iter()).any(|k| k.interp == Interp::Path)) {
                    return None;
                }
                let lists: Vec<Vec<Keyframe>> = (0..n).map(|c| parts.one(&of(x, c), &of(y, c), 1)).collect::<Option<_>>()?;
                v.v = std::array::from_fn(|c| if c < n { of(x, c).v[0] } else { 0.0 });
                (v.axes, v.around) = (Some(Arc::new(lists)), around);
                v.gather();
                v.keys.as_ref()?;
            }
            out.adopt_value(&id, Some(&v));
            if self.is_off(&id) {
                out.set_off(s?, &id, true).ok()?
            }
        }
        Some(out)
    }
}
/// One of two parts of a clip: what it has of a list.
struct Part {
    keys: Vec<Keyframe>,
    v: [f32; 4],
    around: Around,
}
impl Part {
    fn at(&self, t: Time, discrete: bool) -> [f32; 4] {
        if self.keys.is_empty() { self.v } else { eval_around(&self.keys, self.around, t, discrete) }
    }
}
struct Parts {
    span: (Time, Time, Time),
    step: Time,
    around: Around,
    discrete: bool,
}
impl Parts {
    /// The keyframes of both, each on its own side of the cut (none: it stands still in both). None: they do not do what the two do.
    fn one(&self, x: &Part, y: &Part, n: usize) -> Option<Vec<Keyframe>> {
        let (a, cut, b) = self.span;
        if x.keys.is_empty() && y.keys.is_empty() {
            return (x.v[..n] == y.v[..n]).then(Vec::new);
        }
        let all: Vec<Keyframe> = x.keys.iter().filter(|k| k.t < cut).chain(y.keys.iter().filter(|k| k.t >= cut)).copied().collect();
        if all.is_empty() {
            return None;
        }
        let same = |t: Time, own: &Part| {
            let (m, own) = (eval_around(&all, self.around, t, self.discrete), own.at(t, self.discrete));
            (0..n).all(|c| (m[c] - own[c]).abs() <= 1e-4 * own[c].abs().max(1.0))
        };
        let side = |t: Time| if t < cut { x } else { y };
        let mut t = a;
        while t < b {
            if !same(t, side(t)) {
                return None;
            }
            t += self.step;
        }
        // the keyframes themselves and the two sides of the seam
        let seam = same(cut - Time(1), x) && same(cut, y);
        (seam && all.iter().filter(|k| k.t >= a && k.t < b).all(|k| same(k.t, side(k.t)))).then_some(all)
    }
}
