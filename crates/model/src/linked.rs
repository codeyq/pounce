//! Strips whose controls move together (`Sequence::linked`): what is changed at one of them is changed at the others by as much. Numbers keep their distance (a
//! frequency its ratio), switches and choices become the same. It is an edit of every strip, not a hidden hand: the faders show what is heard.
use crate::automation::{Curve, combine};
use crate::mixing::AutoMode;
use crate::model::*;
use crate::params::{ParamDef, ParamSet, ParamType};
use crate::schemas;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Linked {
    pub id: Id,
    pub name: String,
    /// Each moves alone for now.
    #[serde(skip_serializing_if = "dflt")] pub off: bool,
    /// Tracks and buses.
    pub members: Vec<Id>,
    /// Parameters of a strip, words of `GROUPS` and `STATES`.
    pub params: Vec<String>,
    /// How often one of them was moved by itself (`alone`).
    #[serde(skip_serializing_if = "dflt")] pub still: u32,
}
/// Groups of parameters of a strip that are linked as one.
pub const GROUPS: [&str; 6] = ["eq", "gate", "compressor", "limiter", "duck", "surround"];
/// What a strip has besides its parameters.
pub const STATES: [&str; 3] = ["muted", "solo", "automation"];
/// What a link has when nothing is said.
pub const USUAL: [&str; 4] = ["volume", "mute", "muted", "solo"];

/// The parameters that a word of a link means; none: it is no such word.
pub fn means(word: &str) -> Vec<&'static ParamDef> {
    let all = || schemas::track_audio().defs.iter().filter(|d| d.ty != ParamType::Str);
    match GROUPS.contains(&word) {
        true => all().filter(|d| d.group == word).collect(),
        false => all().filter(|d| d.id == word).collect(),
    }
}
pub fn known(word: &str) -> bool {
    STATES.contains(&word) || !means(word).is_empty()
}
impl Linked {
    pub(crate) fn tidy(&mut self) {
        self.params.retain(|p| known(p));
        let mut seen = std::collections::HashSet::new();
        self.members.retain(|m| *m != 0 && seen.insert(*m));
        let mut seen = std::collections::HashSet::new();
        self.params.retain(|p| seen.insert(p.clone()));
    }
    fn states(&self) -> impl Iterator<Item = &'static str> + '_ {
        STATES.into_iter().filter(|s| self.params.iter().any(|p| p == s))
    }
    fn defs(&self) -> Vec<&'static ParamDef> {
        let mut v: Vec<&'static ParamDef> = vec![];
        for d in self.params.iter().flat_map(|p| means(p)) {
            if !v.iter().any(|x| x.id == d.id) {
                v.push(d)
            }
        }
        v
    }
}
/// The edit moves a control of these strips so that everything sounds as it did: what they are linked with stays where it is. Returns (the strip, those that stay).
pub fn alone(s: &mut Sequence, strips: &[Id], param: &str) -> Vec<(Id, Vec<Id>)> {
    let mut out: Vec<(Id, Vec<Id>)> = vec![];
    for l in s.linked.iter_mut().filter(|l| !l.off && (l.states().any(|k| k == param) || l.defs().iter().any(|d| d.id == param))) {
        let Some(one) = l.members.iter().copied().find(|m| strips.contains(m)) else { continue };
        let stay: Vec<Id> = l.members.iter().copied().filter(|m| !strips.contains(m)).collect();
        if stay.is_empty() {
            continue;
        }
        l.still = l.still.wrapping_add(1);
        match out.iter_mut().find(|o| o.0 == one) {
            Some(o) => o.1.extend(stay),
            None => out.push((one, stay)),
        }
    }
    out
}
/// Tracks of a copied timeline have other ids.
pub(crate) fn follow(s: &mut Sequence, now: &HashMap<Id, Id>) {
    s.linked.iter_mut().flat_map(|l| &mut l.members).for_each(|m| *m = now.get(m).copied().unwrap_or(*m));
    for t in s.audio.iter_mut().filter(|t| t.feed.layer_of != 0) {
        if let Some(n) = now.get(&t.feed.layer_of) {
            Arc::make_mut(t).feed.layer_of = *n
        }
    }
}
/// The value of a parameter as it counts, with what moves it.
fn same(a: &ParamSet, b: &ParamSet, d: &ParamDef) -> bool {
    let s = schemas::track_audio();
    let of = |p: &ParamSet| (p.value(s, d.id, Time::ZERO), p.keys(d.id).filter(|k| !k.is_empty()).cloned(), p.around(d.id), p.is_off(d.id));
    of(a) == of(b)
}
fn state(s: &Sequence, id: Id, k: &str) -> Option<u8> {
    let f = s.feed(id)?;
    let (muted, solo) = s.bus(id).map(|b| (b.muted, b.solo)).or_else(|| s.track(id).map(|t| (t.muted, t.solo)))?;
    Some(match k {
        "muted" => muted as u8,
        "solo" => solo as u8,
        _ => f.auto as u8,
    })
}
fn set_state(s: &mut Sequence, id: Id, k: &str, v: u8) {
    if k == "automation" {
        if let Some(f) = s.feed_mut(id) {
            f.auto = crate::mixing::AUTO_MODES.get(v as usize).copied().unwrap_or(AutoMode::Read)
        }
        return;
    }
    let put = |m: &mut bool, o: &mut bool| if k == "muted" { *m = v != 0 } else { *o = v != 0 };
    match s.bus_mut(id) {
        Some(b) => put(&mut b.muted, &mut b.solo),
        None => {
            if let Some(t) = s.track_mut(id) {
                put(&mut t.muted, &mut t.solo)
            }
        }
    }
}
/// What became of a parameter that should have moved further than it can, or could not be moved.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub seq: Id,
    pub strip: Id,
    pub param: &'static str,
    /// It is at a limit; otherwise its keyframes repeat.
    pub limit: bool,
}
/// How a parameter of another strip follows: by how much it moved, a frequency by its ratio.
fn follows(d: &'static ParamDef, was: &ParamSet, now: &ParamSet, other: &mut ParamSet) -> Option<bool> {
    let s = schemas::track_audio();
    if d.ty.discrete() {
        other.take(d.id, now);
        return Some(false);
    }
    let (a, b, c) = (Curve::of(was, s, d.id)?, Curve::of(now, s, d.id)?, Curve::of(other, s, d.id)?);
    let ratio = d.unit == "Hz";
    let r = match ratio {
        true => combine(&[&a, &b, &c], false, |v| v[2] * v[1] / v[0].max(1e-3)),
        false => combine(&[&a, &b, &c], true, |v| v[2] + (v[1] - v[0])),
    };
    let out = r.range();
    let cut = out[0] < d.min - 1e-3 || out[1] > d.max + 1e-3;
    r.put(other, s, d).ok()?;
    Some(cut)
}
/// What an edit changed at linked strips is changed at the others. (Twice does what once does.)
pub fn spread(before: &Project, p: &mut Project) -> Vec<Left> {
    let mut left = vec![];
    let loose = |s: &SequenceRef| !s.folders.is_empty() || s.audio.iter().any(|t| t.feed.layer_of != 0);
    let ids: Vec<Id> = p.sequences.changed(&before.sequences).filter(|s| loose(s) && before.sequences.get(&s.id).is_none_or(|b| !Arc::ptr_eq(b, s))).map(|s| s.id).collect();
    for id in ids {
        if let Ok(s) = p.seq_mut(id) {
            crate::mixing::settle(s)
        }
    }
    let touched = |s: &&SequenceRef| !s.linked.is_empty() && before.sequences.get(&s.id).is_some_and(|b| !Arc::ptr_eq(b, s));
    let ids: Vec<Id> = p.sequences.changed(&before.sequences).filter(touched).map(|s| s.id).collect();
    for id in ids {
        let (Some(old), Ok(s)) = (before.sequences.get(&id), p.seq_mut(id)) else { continue };
        let here: Vec<Id> = s.feeds().map(|f| f.0).collect();
        s.linked.iter_mut().for_each(|l| l.members.retain(|m| here.contains(m)));
        s.linked.retain(|l| !l.members.is_empty());
        let links = s.linked.clone();
        // a strip that followed leads those it is linked with elsewhere
        for _ in 0..links.len() {
            let mut any = false;
            for l in links.iter().filter(|l| !l.off) {
                // making a link, or joining it, moves nothing
                let Some(was) = old.linked.iter().find(|o| o.id == l.id && !o.off && o.still == l.still) else { continue };
                let members: Vec<Id> = l.members.iter().copied().filter(|m| was.members.contains(m)).collect();
                for k in l.states().filter(|k| was.params.iter().any(|p| p == k)) {
                    let moved = |s: &Sequence, m: &Id| state(old, *m, k) != state(s, *m, k);
                    let Some(v) = members.iter().find(|m| moved(s, m)).and_then(|m| state(s, *m, k)) else { continue };
                    for m in members.iter().filter(|m| state(old, **m, k) == state(s, **m, k) && state(s, **m, k) != Some(v)).copied().collect::<Vec<_>>() {
                        set_state(s, m, k, v);
                        any = true;
                    }
                }
                let meant = was.defs();
                for d in l.defs().into_iter().filter(|d| meant.iter().any(|x| x.id == d.id)) {
                    let sets = |s: &Sequence, m: Id| s.strip(m).map(|x| x.0.clone());
                    let moved = members.iter().find_map(|m| {
                        let (a, b) = (sets(old, *m)?, sets(s, *m)?);
                        (!same(&a, &b, d)).then_some((a, b))
                    });
                    let Some((a, b)) = moved else { continue };
                    for m in members.iter().copied() {
                        let (Some(o), Some(mut now)) = (sets(old, m), sets(s, m)) else { continue };
                        if !same(&o, &now, d) {
                            continue;
                        }
                        let said = follows(d, &a, &b, &mut now);
                        if said != Some(false) {
                            let x = Left { seq: id, strip: m, param: d.id, limit: said.is_some() };
                            if !left.contains(&x) {
                                left.push(x)
                            }
                        }
                        if said.is_some() && !same(&o, &now, d) {
                            if let Some(x) = s.strip_mut(m) {
                                *x.0 = now
                            }
                            any = true;
                        }
                    }
                }
            }
            if !any {
                break;
            }
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{Interp, Keyframe};
    fn project() -> Project {
        let track = |id: Id| Arc::new(Track { id, kind: TrackKind::Audio, ..Default::default() });
        let mut p = Project { next_id: 500, ..Default::default() };
        let mut s = Sequence { id: 5, audio: (10..14).map(track).collect(), ..Default::default() };
        s.buses.push(Arc::new(crate::mixing::Bus { id: 20, name: "b".into(), ..Default::default() }));
        s.linked = vec![Linked { id: 30, name: "l".into(), members: vec![10, 11, 20], params: USUAL.map(String::from).into_iter().chain(["eq".into(), "pan".into()]).collect(), ..Default::default() }];
        p.sequences.insert(5, Arc::new(s));
        p
    }
    fn vol(p: &Project, id: Id, k: &str, t: f64) -> f32 {
        p.seq(5).unwrap().strip(id).unwrap().0.float(schemas::track_audio(), k, Time::from_secs(t))
    }
    fn set(p: &mut Project, id: Id, k: &str, v: f32) {
        p.seq_mut(5).unwrap().strip_mut(id).unwrap().0.set_f(schemas::track_audio(), k, v).unwrap()
    }
    #[test]
    fn numbers_move_by_as_much_and_switches_become_the_same() {
        let mut p = project();
        set(&mut p, 11, "volume", -10.0);
        set(&mut p, 20, "eq2_freq", 400.0);
        let base = p.clone();
        set(&mut p, 10, "volume", -4.0);
        set(&mut p, 10, "eq2_freq", 2.0 * vol(&base, 10, "eq2_freq", 0.0));
        set(&mut p, 10, "eq_on", 1.0);
        p.seq_mut(5).unwrap().track_mut(11).unwrap().solo = true;
        assert!(spread(&base, &mut p).is_empty());
        assert_eq!([10, 11, 20, 12].map(|i| vol(&p, i, "volume", 0.0)), [-4.0, -14.0, -4.0, 0.0]);
        assert!((vol(&p, 20, "eq2_freq", 0.0) - 800.0).abs() < 0.01 && vol(&p, 11, "eq_on", 0.0) == 1.0 && vol(&p, 12, "eq_on", 0.0) == 0.0);
        let s = p.seq(5).unwrap();
        assert!(s.audio[0].solo && s.audio[1].solo && s.buses[0].solo && !s.audio[2].solo);
        // twice is once
        let once = p.clone();
        spread(&base, &mut p);
        assert_eq!(p, once);
        // what both were given is what they have
        let base = p.clone();
        set(&mut p, 10, "volume", -1.0);
        set(&mut p, 11, "volume", -2.0);
        spread(&base, &mut p);
        assert_eq!([10, 11, 20].map(|i| vol(&p, i, "volume", 0.0)), [-1.0, -2.0, -1.0]);
        // off: each alone
        let base = p.clone();
        p.seq_mut(5).unwrap().linked[0].off = true;
        set(&mut p, 10, "volume", -9.0);
        spread(&base, &mut p);
        assert_eq!(vol(&p, 11, "volume", 0.0), -2.0);
    }
    #[test]
    fn a_limit_is_told_and_a_new_link_moves_nothing() {
        let mut p = project();
        set(&mut p, 11, "volume", 10.0);
        let base = p.clone();
        set(&mut p, 10, "volume", 5.0);
        let l = spread(&base, &mut p);
        assert_eq!(l, vec![Left { seq: 5, strip: 11, param: "volume", limit: true }]);
        assert_eq!(vol(&p, 11, "volume", 0.0), 12.0);
        let mut p = project();
        let l = std::mem::take(&mut p.seq_mut(5).unwrap().linked);
        let base = p.clone();
        set(&mut p, 10, "volume", 5.0);
        p.seq_mut(5).unwrap().linked = l;
        spread(&base, &mut p);
        assert_eq!(vol(&p, 11, "volume", 0.0), 0.0);
        // a strip that goes leaves the link
        let base = p.clone();
        p.seq_mut(5).unwrap().audio.remove(0);
        spread(&base, &mut p);
        assert_eq!(p.seq(5).unwrap().linked[0].members, [11, 20]);
    }
    #[test]
    fn automation_moves_as_a_curve_and_chains_go_on() {
        let mut p = project();
        let ts = |x: f64| Time::from_secs(x);
        let s = schemas::track_audio();
        p.seq_mut(5).unwrap().linked.push(Linked { id: 31, members: vec![11, 13], params: vec!["volume".into()], ..Default::default() });
        p.seq_mut(5).unwrap().strip_mut(11).unwrap().0.set_keys(s, "volume", vec![Keyframe::new(ts(1.0), -20.0), Keyframe::new(ts(3.0), 0.0)]).unwrap();
        set(&mut p, 20, "volume", -6.0);
        let base = p.clone();
        p.seq_mut(5).unwrap().strip_mut(10).unwrap().0.set_keys(s, "volume", vec![Keyframe::new(ts(0.0), 0.0), Keyframe::new(ts(2.0), -8.0).with(Interp::Hold), Keyframe::new(ts(4.0), 3.0)]).unwrap();
        assert!(spread(&base, &mut p).is_empty());
        for i in 0..500 {
            let t = i as f64 * 0.01;
            let d = vol(&p, 10, "volume", t);
            for (id, was) in [(11, vol(&base, 11, "volume", t)), (20, -6.0), (13, 0.0)] {
                assert!((vol(&p, id, "volume", t) - was - d).abs() < 1e-3, "{id} at {t}: {} of {}", vol(&p, id, "volume", t), was + d);
            }
        }
    }
}
