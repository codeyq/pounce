//! Generic animatable parameters. Every tweakable thing in Pounce (clip transform, grade node, effect, transition, title,
//! generator, audio strip) is described by a static `ParamSchema`; values are stored sparsely by id in a `ParamSet`.
//! Inspector UI, MCP tools, project file and renderer are all driven by the same tables.
use crate::watch::{Why, number, strange_at};
use pn_base::*;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ParamType {
    Float,
    Int,
    Bool,
    Choice,
    Angle,
    Color,
    Vec2,
    Vec3,
    Vec4,
    Str,
}
impl ParamType {
    pub fn comps(self) -> usize {
        match self {
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Vec4 | Self::Color => 4,
            Self::Str => 0,
            _ => 1,
        }
    }
    /// Discrete types never interpolate.
    pub fn discrete(self) -> bool {
        matches!(self, Self::Int | Self::Bool | Self::Choice | Self::Str)
    }
}

/// Color values are display-style sRGB-encoded RGBA 0..1 as shown in a swatch (the renderer converts).
#[derive(Clone, Debug)]
pub struct ParamDef {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub ty: ParamType,
    pub def: [f32; 4],
    /// Hard limits (values are clamped).
    pub min: f32,
    pub max: f32,
    /// Slider range.
    pub smin: f32,
    pub smax: f32,
    pub unit: &'static str,
    /// Choice ids; the stored value is the index (append-only!).
    pub choices: &'static [&'static str],
    pub group: &'static str,
    /// Not set = automatic: the application finds the value (for `def`: what that is on a picture for a display). A value that is set is stored and
    /// stays, also when it equals `def`.
    pub auto: bool,
}
impl ParamDef {
    /// This parameter is automatic unless it is set.
    pub const fn auto(mut self) -> ParamDef {
        self.auto = true;
        self
    }
}
#[derive(Debug)]
pub struct ParamSchema {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub category: &'static str,
    pub defs: &'static [ParamDef],
    /// Schema-specific flags, see schemas.rs (`fx_flags`).
    pub flags: u32,
}
impl ParamSchema {
    /// A value that equals the default of the table is a value all the same: without one the parameter is automatic, or (published by a composition) what its node
    /// has, which is not the default of the table.
    pub fn says_itself(&self, d: &ParamDef) -> bool {
        d.auto || self.id == "published"
    }
    pub fn find(&self, id: &str) -> Option<usize> {
        self.defs.iter().position(|d| d.id == id)
    }
    pub fn def(&self, id: &str) -> Option<&'static ParamDef> {
        self.defs.iter().find(|d| d.id == id)
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Interp {
    #[default]
    Linear,
    Hold,
    Bezier,
    /// Free handles per component (`curves`).
    Spline,
    /// A curve in space, followed by length (`curves`).
    Path,
    /// Falls on the value and bounces off it; `ease[0]` is the side (`CourseSide`).
    Bounce,
    /// Swings about the value like something elastic that was let go of; `ease[0]` is the side.
    Elastic,
    /// Comes to rest at the value like a weight on a spring; `ease[0]` is the side.
    Spring,
}
impl Interp {
    /// A course of its own from one value to the next, with a side instead of handles.
    pub fn is_course(self) -> bool {
        matches!(self, Interp::Bounce | Interp::Elastic | Interp::Spring)
    }
    /// Handles of its own in value units.
    pub fn is_free(self) -> bool {
        matches!(self, Interp::Spline | Interp::Path)
    }
}
/// At which end of its segment a course is felt.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CourseSide {
    /// Where it arrives.
    #[default]
    Out,
    /// Where it leaves.
    In,
    Both,
}
impl CourseSide {
    pub fn of(ease: &[f32; 4]) -> CourseSide {
        match ease[0].round() as i32 {
            1 => CourseSide::In,
            2 => CourseSide::Both,
            _ => CourseSide::Out,
        }
    }
    pub fn ease(self) -> [f32; 4] {
        [self as u8 as f32, 0.0, 0.0, 0.0]
    }
    /// Played the other way round.
    fn turned(self) -> CourseSide {
        match self {
            CourseSide::Out => CourseSide::In,
            CourseSide::In => CourseSide::Out,
            CourseSide::Both => CourseSide::Both,
        }
    }
}
/// What a parameter does outside of its keyframes, on one side of them.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Again {
    /// It stays where it is.
    #[default]
    Stay,
    /// It begins anew.
    Loop,
    /// It goes back and forth.
    PingPong,
    /// It begins anew from where it has come to.
    Relative,
}
impl Again {
    pub fn of(word: &str) -> Option<Again> {
        Some(match word {
            "stay" => Again::Stay,
            "loop" => Again::Loop,
            "ping_pong" => Again::PingPong,
            "relative" => Again::Relative,
            _ => return None,
        })
    }
}
crate::foreign::lenient!(Interp);
/// Before the first keyframe and after the last one.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Hash)]
pub struct Around {
    #[serde(skip_serializing_if = "stays")]
    pub before: Again,
    #[serde(skip_serializing_if = "stays")]
    pub after: Again,
}
fn stays(a: &Again) -> bool {
    *a == Again::Stay
}
impl Around {
    pub const STAY: Around = Around { before: Again::Stay, after: Again::Stay };
    pub fn stays(&self) -> bool {
        *self == Around::STAY
    }
}

/// `interp` and the bezier handles describe the segment AFTER this key (CSS cubic-bezier style, normalized to the segment).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Keyframe {
    /// Clip-local content time (see `Clip::local_time`), or sequence time for tracks.
    pub t: Time,
    pub v: [f32; 4],
    pub interp: Interp,
    pub ease: [f32; 4],
    /// Disabled (`D`): interpolation skips it.
    pub off: bool,
    /// Spline, Path: the inner control points of the segment, as offsets from this key's value and from the next one's.
    pub h: [[f32; 4]; 2],
}
pub const EASE_DEFAULT: [f32; 4] = [0.42, 0.0, 0.58, 1.0];
impl Keyframe {
    pub fn new(t: Time, v: f32) -> Self {
        Keyframe::vec(t, [v, 0.0, 0.0, 0.0])
    }
    pub fn vec(t: Time, v: [f32; 4]) -> Self {
        Keyframe { t, v, interp: Interp::Linear, ease: EASE_DEFAULT, off: false, h: [[0.0; 4]; 2] }
    }
    pub fn with(mut self, i: Interp) -> Self {
        self.interp = i;
        self
    }
}

/// y(x) of the cubic bezier (0,0) (x1,y1) (x2,y2) (1,1).
pub fn bezier_ease(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    crate::curves::eased([x1, y1, x2, y2], x as f64) as f32
}
/// Keys must be sorted by t. `discrete` holds values.
pub fn eval_keys(k: &[Keyframe], t: Time, discrete: bool) -> [f32; 4] {
    let Some(first) = k.first() else { return [0.0; 4] };
    let i = k.partition_point(|x| x.t <= t);
    let (a, b) = match (k[..i].iter().rev().find(|x| !x.off), k[i..].iter().find(|x| !x.off)) {
        (Some(a), Some(b)) => (a, b),
        (Some(x), None) | (None, Some(x)) => return x.v,
        // every key is disabled: the first one stands for the value
        (None, None) => return first.v,
    };
    if discrete || a.interp == Interp::Hold {
        return a.v;
    }
    if matches!(a.interp, Interp::Spline | Interp::Path) {
        return crate::curves::segment(a, b, (t.0 - a.t.0) as f64 / (b.t.0 - a.t.0) as f64);
    }
    let mut x = (t.0 - a.t.0) as f64 as f32 / (b.t.0 - a.t.0) as f64 as f32;
    if a.interp == Interp::Bezier {
        // curves stand upright in places: there the least in time is much in value
        x = crate::curves::eased(a.ease, (t.0 - a.t.0) as f64 / (b.t.0 - a.t.0) as f64) as f32
    } else if a.interp.is_course() {
        x = crate::curves::course(a.interp, CourseSide::of(&a.ease), (t.0 - a.t.0) as f64 / (b.t.0 - a.t.0) as f64) as f32
    }
    std::array::from_fn(|c| a.v[c] + (b.v[c] - a.v[c]) * x)
}
/// `eval_keys` with what the parameter does outside of them. Every keyframe is met at its own time: what is repeated after the last one begins
/// behind the first one, and before the first one it ends short of the last one.
pub fn eval_around(k: &[Keyframe], around: Around, t: Time, discrete: bool) -> [f32; 4] {
    if around.stays() {
        return eval_keys(k, t, discrete);
    }
    let (Some(first), Some(last)) = (k.iter().find(|x| !x.off), k.iter().rev().find(|x| !x.off)) else { return eval_keys(k, t, discrete) };
    let span = last.t.0 - first.t.0;
    let (how, n) = match () {
        _ if span <= 0 => return eval_keys(k, t, discrete),
        _ if t < first.t => (around.before, (t.0 - first.t.0).div_euclid(span)),
        _ if t > last.t => (around.after, (t.0 - first.t.0 - 1).div_euclid(span)),
        _ => return eval_keys(k, t, discrete),
    };
    // the same place inside of them
    let u = Time(t.0 - n * span);
    match how {
        Again::Stay => eval_keys(k, t, discrete),
        Again::Loop => eval_keys(k, u, discrete),
        Again::PingPong => eval_keys(k, if n % 2 == 0 { u } else { Time(first.t.0 + last.t.0 - u.0) }, discrete),
        Again::Relative => {
            let v = eval_keys(k, u, discrete);
            std::array::from_fn(|c| (v[c] as f64 + n as f64 * (last.v[c] as f64 - first.v[c] as f64)) as f32)
        }
    }
}

/// Keys under a monotonic map of time. A key is a knot with the value reached from the left and the one that goes on to the right; they
/// differ after a held segment, and in two keys one flick apart (how a jump between moving values is written).
fn retime(keys: &[Keyframe], f: &dyn Fn(Time) -> Time, mirror: bool, discrete: bool) -> Vec<Keyframe> {
    #[derive(Clone)]
    struct Knot {
        left: [f32; 4],
        k: Keyframe,
    }
    // when every key is disabled the first one stands for the value: there is nothing to play backwards
    if mirror && keys.iter().all(|k| k.off) {
        return keys.to_vec();
    }
    let mut knots: Vec<Knot> = vec![];
    for k in keys {
        match knots.last_mut() {
            Some(l) if !k.off && !l.k.off && k.t - l.k.t == Time(1) && l.k.interp == Interp::Hold => l.k = *k,
            _ => {
                let held = knots.iter().rev().find(|l| !l.k.off).filter(|l| discrete || l.k.interp == Interp::Hold);
                let left = held.filter(|_| !k.off).map_or(k.v, |l| l.k.v);
                knots.push(Knot { left, k: *k });
            }
        }
    }
    if mirror {
        // the segment before a knot becomes the one after it, its shape read the other way round
        let before: Vec<(Interp, [f32; 4], [[f32; 4]; 2])> = (0..knots.len())
            .map(|i| {
                let l = if knots[i].k.off { i.checked_sub(1) } else { (0..i).rev().find(|j| !knots[*j].k.off) };
                l.map_or((Interp::Linear, EASE_DEFAULT, [[0.0; 4]; 2]), |l| (knots[l].k.interp, knots[l].k.ease, knots[l].k.h))
            })
            .collect();
        for (n, (interp, e, h)) in knots.iter_mut().zip(before) {
            std::mem::swap(&mut n.left, &mut n.k.v);
            n.k.h = [h[1], h[0]];
            let ease = match interp {
                Interp::Linear | Interp::Hold => EASE_DEFAULT,
                i if i.is_course() => CourseSide::of(&e).turned().ease(),
                _ => [1.0 - e[2], 1.0 - e[3], 1.0 - e[0], 1.0 - e[1]],
            };
            (n.k.interp, n.k.ease) = (interp, ease);
        }
        knots.reverse();
    }
    let mut out: Vec<Keyframe> = Vec::with_capacity(knots.len() + 1);
    for (i, n) in knots.iter().enumerate() {
        let t = f(n.k.t);
        // a moving (or no) segment ends in the left value: it needs a key of its own when the value then jumps
        let into_hold = knots[..i].iter().rev().find(|l| !l.k.off).is_some_and(|l| discrete || l.k.interp == Interp::Hold);
        if n.left != n.k.v && !n.k.off && !into_hold {
            out.push(Keyframe { interp: Interp::Hold, ..Keyframe::vec(t - Time(1), n.left) })
        }
        out.push(Keyframe { t, ..n.k });
    }
    out.dedup_by(|b, a| a.t >= b.t);
    out
}
#[derive(Clone, Debug, PartialEq)]
pub struct ParamValue {
    pub id: Arc<str>,
    pub comps: u8,
    pub v: [f32; 4],
    pub keys: Option<Arc<Vec<Keyframe>>>,
    /// What it does outside of its keyframes.
    pub around: Around,
    pub text: Option<Arc<str>>,
}
impl ParamValue {
    /// The value at a time as its keyframes say.
    pub fn at(&self, t: Time, discrete: bool) -> [f32; 4] {
        match &self.keys {
            Some(k) if !k.is_empty() => eval_around(k, self.around, t, discrete),
            _ => self.v,
        }
    }
}

/// Sparse set of non-default values, sorted by id. Cheap to clone. Unknown ids survive load/save.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamSet {
    vals: Vec<ParamValue>,
    /// Disabled parameters, sorted: the value is kept, the default is used.
    off: Vec<Arc<str>>,
    /// Parameters whose value is made by an expression (`links`).
    pub(crate) links: crate::links::Links,
}

impl ParamSet {
    pub fn is_empty(&self) -> bool {
        self.vals.is_empty() && self.links.is_none()
    }
    pub fn iter(&self) -> impl Iterator<Item = &ParamValue> {
        self.vals.iter()
    }
    fn pos(&self, id: &str) -> std::result::Result<usize, usize> {
        self.vals.binary_search_by(|v| (*v.id).cmp(id))
    }
    pub fn find(&self, id: &str) -> Option<&ParamValue> {
        self.pos(id).ok().map(|i| &self.vals[i])
    }
    /// Disabled (`D`): evaluates to its default.
    pub fn is_off(&self, id: &str) -> bool {
        !self.off.is_empty() && self.off.binary_search_by(|o| (**o).cmp(id)).is_ok()
    }

    /// One set for two parts of a clip that touch at `cut` (time of the clip): before it what `self` does, from it on what `r` does. Every parameter that is
    /// not the same in both gets the keyframes of each on its own side. None: no keyframes do that, or what differs are not keyframes. `a` to `b`: what is
    /// shown of the two, looked at every `step`.
    pub(crate) fn joined(&self, r: &ParamSet, s: Option<&ParamSchema>, (a, cut, b): (Time, Time, Time), step: Time) -> Option<ParamSet> {
        if self == r {
            return Some(self.clone());
        }
        if self.off != r.off || self.links != r.links {
            return None;
        }
        let mut out = self.clone();
        let ids: Vec<Arc<str>> = self.vals.iter().chain(&r.vals).filter(|v| self.find(&v.id) != r.find(&v.id)).map(|v| v.id.clone()).collect();
        for id in ids {
            let d = &s?.defs[s?.find(&id)?];
            let (x, y) = (self.find(&id), r.find(&id));
            let keys = |v: Option<&ParamValue>| v.and_then(|v| v.keys.clone()).filter(|k| !k.is_empty());
            let (kx, ky) = (keys(x), keys(y));
            // (texts, and values that are simply different, are settings)
            if [x, y].iter().flatten().any(|v| v.text.is_some()) || kx.is_none() && ky.is_none() {
                return None;
            }
            let at = |k: &Option<Arc<Vec<Keyframe>>>, v: Option<&ParamValue>, t: Time| match k {
                Some(k) => eval_around(k, v.map_or(Around::STAY, |v| v.around), t, d.ty.discrete()),
                None => v.map_or(d.def, |v| v.v),
            };
            let all: Vec<Keyframe> = kx.iter().flat_map(|k| k.iter()).filter(|k| k.t < cut).chain(ky.iter().flat_map(|k| k.iter()).filter(|k| k.t >= cut)).copied().collect();
            if all.is_empty() {
                return None;
            }
            let n = d.ty.comps().max(1);
            let around = [(x, &kx), (y, &ky)].into_iter().find(|(_, k)| k.is_some()).and_then(|(v, _)| v).map_or(Around::STAY, |v| v.around);
            let same = |t: Time, own: [f32; 4]| {
                let m = eval_around(&all, around, t, d.ty.discrete());
                (0..n).all(|c| (m[c] - own[c]).abs() <= 1e-4 * own[c].abs().max(1.0))
            };
            let mut t = a;
            while t < b {
                if !same(t, if t < cut { at(&kx, x, t) } else { at(&ky, y, t) }) {
                    return None;
                }
                t += step;
            }
            // the keyframes themselves and the two sides of the seam
            let before = cut - Time(1);
            if !same(before, at(&kx, x, before)) || !all.iter().filter(|k| k.t >= a && k.t < b).all(|k| same(k.t, if k.t < cut { at(&kx, x, k.t) } else { at(&ky, y, k.t) })) || !same(cut, at(&ky, y, cut)) {
                return None;
            }
            let mut v = x.or(y)?.clone();
            (v.keys, v.around) = (Some(Arc::new(all)), around);
            match out.pos(&id) {
                Ok(i) => out.vals[i] = v,
                Err(i) => out.vals.insert(i, v),
            }
        }
        Some(out)
    }
    /// Puts values that were read right (`load`): `fix` is told the rule, the parameter and what is done, and says whether to do it. Without
    /// a schema only what holds for every parameter is checked.
    pub(crate) fn settle(&mut self, s: Option<&ParamSchema>, fix: &mut dyn FnMut(&'static str, &str, String) -> bool) {
        const MAX_T: Time = Time(i64::MAX / 4);
        use crate::limits::TEXT;
        let mut gone: Vec<Arc<str>> = vec![];
        for p in &mut self.vals {
            let id: &str = &p.id;
            if p.text.as_ref().is_some_and(|t| t.len() > TEXT)
                && fix("text", id, format!("was longer than {TEXT} bytes, the rest is cut off"))
            {
                let t = p.text.take().unwrap_or_default();
                let mut to = TEXT;
                while !t.is_char_boundary(to) {
                    to -= 1;
                }
                p.text = Some(t[..to].into());
            }
            let odd = |k: &Keyframe| k.t.abs() > MAX_T;
            if p.keys.as_ref().is_some_and(|k| k.iter().any(odd))
                && fix("param.keys", id, "had keyframes at impossible times, they are gone".into())
            {
                let k = p.keys.as_mut().map(Arc::make_mut).map(|k| {
                    let first = k.first().copied();
                    k.retain(|k| !odd(k));
                    (k.is_empty(), first)
                });
                if let Some((true, first)) = k {
                    (p.keys, p.around) = (None, Around::STAY);
                    p.v = first.map_or(p.v, |k| k.v);
                }
            }
            let Some(d) = s.and_then(|s| s.def(id)) else { continue };
            if (d.ty == ParamType::Str) != p.text.is_some() || d.ty == ParamType::Str && p.keys.is_some() {
                if fix("param.form", id, "held another kind of value, it has its default".into()) {
                    gone.push(p.id.clone());
                }
                continue;
            }
            if d.ty == ParamType::Str {
                continue;
            }
            if p.comps as usize > d.ty.comps() && fix("param.form", id, format!("had {} numbers, it has {}", p.comps, d.ty.comps())) {
                p.comps = d.ty.comps() as u8;
                p.v[d.ty.comps()..].fill(0.0);
                if let Some(k) = &mut p.keys {
                    Arc::make_mut(k).iter_mut().for_each(|k| k.v[d.ty.comps()..].fill(0.0));
                }
            }
            // of a vector that is too short the others are the neutral ones, not zero
            let (have, want) = (p.comps as usize, d.ty.comps());
            if have < want && fix("param.form", id, format!("had {have} numbers, it has {want}: the others are the usual ones")) {
                p.comps = want as u8;
                p.v[have..want].copy_from_slice(&d.def[have..want]);
                if let Some(k) = &mut p.keys {
                    Arc::make_mut(k).iter_mut().for_each(|k| k.v[have..want].copy_from_slice(&d.def[have..want]));
                }
            }
            let n = p.comps.clamp(1, 4) as usize;
            let settle = |v: &mut [f32; 4]| {
                let was = *v;
                for x in &mut v[..n] {
                    *x = match d.ty {
                        _ if !x.is_finite() => d.def[0],
                        ParamType::Choice if x.fract() != 0.0 || !(d.min..=d.max).contains(x) => d.def[0],
                        ParamType::Bool if *x != 0.0 && *x != 1.0 => (*x > 0.5) as u8 as f32,
                        ParamType::Int => x.round().clamp(d.min, d.max),
                        _ => x.clamp(d.min, d.max),
                    }
                }
                was != *v
            };
            let mut v = p.v;
            if p.keys.is_none()
                && settle(&mut v)
                && fix(
                    "param.value",
                    id,
                    format!("was {}, it is {} (limits {} to {})", say(&p.v[..n]), say(&v[..n]), num(d.min), num(d.max)),
                )
            {
                p.v = v;
            }
            if p.keys.as_ref().is_some_and(|k| k.iter().any(|k| settle(&mut { k.v })))
                && fix("param.value", id, format!("had keyframes outside its limits ({} to {})", num(d.min), num(d.max)))
                && let Some(k) = &mut p.keys
            {
                Arc::make_mut(k).iter_mut().for_each(|k| _ = settle(&mut k.v));
            }
        }
        if !gone.is_empty() {
            self.vals.retain(|p| !gone.contains(&p.id));
            self.off.retain(|o| !gone.contains(o));
        }
    }

    // ---- reads: by schema index (renderer) — fall back to schema defaults
    pub fn get(&self, s: &ParamSchema, idx: usize, t: Time) -> [f32; 4] {
        let d = &s.defs[idx];
        let mut o = match self.find(d.id) {
            None => return d.def,
            Some(_) if self.is_off(d.id) => return d.def,
            Some(v) => v.at(t, d.ty.discrete()),
        };
        for x in o.iter_mut().take(d.ty.comps()) {
            *x = if x.is_finite() { x.clamp(d.min, d.max) } else { d.def[0] }
        }
        // one rule for whole numbers, also for files written by hand: every reader sees the same choice
        if d.ty.discrete() {
            o[0] = o[0].round()
        }
        o
    }
    pub fn f(&self, s: &ParamSchema, idx: usize, t: Time) -> f32 {
        self.get(s, idx, t)[0]
    }
    pub fn b(&self, s: &ParamSchema, idx: usize, t: Time) -> bool {
        self.f(s, idx, t) > 0.5
    }
    pub fn i(&self, s: &ParamSchema, idx: usize, t: Time) -> i32 {
        self.f(s, idx, t).round() as i32
    }
    pub fn v2(&self, s: &ParamSchema, idx: usize, t: Time) -> Vec2 {
        let v = self.get(s, idx, t);
        vec2(v[0], v[1])
    }
    pub fn str(&self, s: &ParamSchema, idx: usize) -> &str {
        self.text(s.defs[idx].id)
    }
    // ---- reads: by id
    pub fn text(&self, id: &str) -> &str {
        if self.is_off(id) {
            return "";
        }
        self.find(id).and_then(|v| v.text.as_deref()).unwrap_or("")
    }
    /// A number that is stored, whatever a schema says of it (files of earlier versions).
    pub(crate) fn number(&self, id: &str) -> Option<f32> {
        let p = self.find(id).filter(|p| p.text.is_none())?;
        Some(p.keys.as_ref().and_then(|k| k.first()).map_or(p.v[0], |k| k.v[0]))
    }
    pub fn value(&self, s: &ParamSchema, id: &str, t: Time) -> [f32; 4] {
        s.find(id).map(|i| self.get(s, i, t)).unwrap_or_default()
    }
    pub fn float(&self, s: &ParamSchema, id: &str, t: Time) -> f32 {
        self.value(s, id, t)[0]
    }
    pub fn keys(&self, id: &str) -> Option<&Arc<Vec<Keyframe>>> {
        self.find(id).and_then(|v| v.keys.as_ref())
    }
    pub fn animated(&self, id: &str) -> bool {
        self.keys(id).is_some_and(|k| !k.is_empty())
    }
    pub fn any_animated(&self) -> bool {
        self.links.is_some() || self.vals.iter().any(|v| v.keys.as_ref().is_some_and(|k| !k.is_empty()))
    }
    pub fn is_default(&self, id: &str) -> bool {
        self.pos(id).is_err() && self.link(id).is_none()
    }

    // ---- writes
    fn slot(&mut self, id: &str, comps: usize, init: [f32; 4]) -> &mut ParamValue {
        let i = match self.pos(id) {
            Ok(i) => i,
            Err(i) => {
                self.vals.insert(i, ParamValue { id: id.into(), comps: comps as u8, v: init, keys: None, around: Around::STAY, text: None });
                i
            }
        };
        &mut self.vals[i]
    }
    /// Static value, or add/update a key at `key_time` when the param is already animated and a key time is given. Says what it changed
    /// about the value (limits, whole numbers).
    pub fn apply(&mut self, s: &ParamSchema, id: &str, v: [f32; 4], key_time: Option<Time>) -> Result<Applied> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        let mut done = Applied::default();
        let v = conform(d, v, &mut done)?;
        if let (Some(t), true) = (key_time, self.animated(id)) {
            self.apply_key(s, id, Keyframe::vec(t, v))?;
            return Ok(done);
        }
        // (an automatic parameter is set to what it happens to be: that is a value, not nothing)
        if v[..d.ty.comps()] == d.def[..d.ty.comps()] && !self.animated(id) && !self.is_off(id) && !s.says_itself(d) {
            self.reset(id);
            return Ok(done);
        }
        let p = self.slot(id, d.ty.comps(), v);
        (p.comps, p.v, p.keys, p.around) = (d.ty.comps() as u8, v, None, Around::STAY);
        Ok(done)
    }
    /// What the parameter does outside of its keyframes.
    pub fn set_around(&mut self, s: &ParamSchema, id: &str, around: Around) -> Result<()> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        let relative = [around.before, around.after].contains(&Again::Relative);
        ensure!(!relative || !d.ty.discrete(), "{id} has steps: it has nowhere to go on from");
        if let Ok(i) = self.pos(id)
            && self.vals[i].keys.as_ref().is_some_and(|k| !k.is_empty())
        {
            self.vals[i].around = around
        }
        Ok(())
    }
    pub fn around(&self, id: &str) -> Around {
        self.find(id).map_or(Around::STAY, |v| v.around)
    }
    /// `apply` and its relatives for callers that stay inside the limits anyway: what had to be changed is only logged.
    pub fn set(&mut self, s: &ParamSchema, id: &str, v: [f32; 4], key_time: Option<Time>) -> Result<()> {
        self.apply(s, id, v, key_time).map(Applied::log)
    }
    pub fn set_f(&mut self, s: &ParamSchema, id: &str, v: f32) -> Result<()> {
        self.set(s, id, [v, 0.0, 0.0, 0.0], None)
    }
    pub fn add_key(&mut self, s: &ParamSchema, id: &str, k: Keyframe) -> Result<()> {
        self.apply_key(s, id, k).map(Applied::log)
    }
    pub fn set_keys(&mut self, s: &ParamSchema, id: &str, keys: Vec<Keyframe>) -> Result<()> {
        self.apply_keys(s, id, keys).map(Applied::log)
    }
    pub fn set_json(&mut self, s: &ParamSchema, id: &str, v: &Value, key_time: Option<Time>) -> Result<()> {
        self.apply_json(s, id, v, key_time).map(Applied::log)
    }
    pub fn set_text(&mut self, id: &str, text: &str) {
        if text.is_empty() {
            self.reset(id);
            return;
        }
        let p = self.slot(id, 0, [0.0; 4]);
        (p.comps, p.v, p.keys, p.around, p.text) = (0, [0.0; 4], None, Around::STAY, Some(text.into()));
    }
    pub(crate) fn adopt_value(&mut self, id: &str, v: Option<&ParamValue>) {
        self.off.retain(|o| **o != *id);
        match (self.pos(id), v) {
            (Ok(i), Some(v)) => self.vals[i] = ParamValue { id: id.into(), ..v.clone() },
            (Err(i), Some(v)) => self.vals.insert(i, ParamValue { id: id.into(), ..v.clone() }),
            (Ok(i), None) => {
                self.vals.remove(i);
            }
            (Err(_), None) => {}
        }
    }
    /// Back to default, drops keys and link; enabled.
    pub fn reset(&mut self, id: &str) {
        self.unlink(id);
        if let Ok(i) = self.pos(id) {
            self.vals.remove(i);
        }
        self.off.retain(|o| **o != *id);
    }
    /// Two parameters of one kind exchange what they hold: value, keyframes, what is outside of those, whether they are off.
    pub fn exchange(&mut self, s: &ParamSchema, a: &str, b: &str) -> Result<()> {
        let def = |id: &str| s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id));
        let (x, y) = (def(a)?, def(b)?);
        ensure!(x.ty == y.ty && x.ty != ParamType::Str && a != b, "{a} and {b} cannot be exchanged");
        if let Some(id) = [a, b].into_iter().find(|id| self.link(id).is_some()) {
            bail!("{id} is made by an expression: take that away first")
        }
        let off = [self.is_off(a), self.is_off(b)];
        let mut take = |d: &'static ParamDef| match self.pos(d.id) {
            Ok(i) => self.vals.remove(i),
            Err(_) => ParamValue { id: d.id.into(), comps: d.ty.comps() as u8, v: d.def, keys: None, around: Around::STAY, text: None },
        };
        let (mut p, mut q) = (take(x), take(y));
        std::mem::swap(&mut p.id, &mut q.id);
        self.off.retain(|o| **o != *a && **o != *b);
        for (v, d, off) in [(q, x, off[1]), (p, y, off[0])] {
            let n = d.ty.comps();
            // (a default needs no entry)
            if !off && v.keys.is_none() && v.v[..n] == d.def[..n] {
                continue;
            }
            if off && let Err(i) = self.off.binary_search_by(|o| (**o).cmp(d.id)) {
                self.off.insert(i, d.id.into());
            }
            if let Err(i) = self.pos(d.id) {
                self.vals.insert(i, v);
            }
        }
        Ok(())
    }
    /// Take a parameter out of the result (its default is used) or back in. The value, keyframes included, is kept.
    pub fn set_off(&mut self, s: &ParamSchema, id: &str, off: bool) -> Result<()> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        match (self.off.binary_search_by(|o| (**o).cmp(id)), off) {
            (Err(i), true) if d.ty != ParamType::Str || self.pos(id).is_ok() => {
                self.slot(id, d.ty.comps(), d.def);
                self.off.insert(i, id.into());
            }
            (Ok(i), false) => {
                self.off.remove(i);
                // a default needs no entry
                let n = d.ty.comps();
                if n > 0 && !s.says_itself(d) && !self.animated(id) && self.find(id).is_some_and(|p| p.v[..n] == d.def[..n]) {
                    self.reset(id)
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// Adds or replaces the key at k.t (keeps the interpolation of a replaced key, and enables it); makes the param animated.
    pub fn apply_key(&mut self, s: &ParamSchema, id: &str, k: Keyframe) -> Result<Applied> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        ensure!(d.ty != ParamType::Str, "{id} cannot be animated");
        let mut done = Applied::default();
        let k = clean_key(d, k, &mut done)?;
        let p = self.slot(id, d.ty.comps(), d.def);
        // an animated parameter has no static value: what is saved is all there is
        (p.comps, p.v) = (d.ty.comps() as u8, [0.0; 4]);
        let keys = Arc::make_mut(p.keys.get_or_insert_with(Default::default));
        match keys.binary_search_by(|x| x.t.cmp(&k.t)) {
            Ok(i) => (keys[i].v, keys[i].off) = (k.v, k.off),
            Err(i) => {
                // a new key on a free curve or a path leaves the shape on both sides
                let cut = match (i.checked_sub(1).map(|j| keys[j]), keys.get(i)) {
                    (Some(a), Some(b)) if matches!(a.interp, Interp::Spline | Interp::Path) => crate::curves::split(&a, b, k.t),
                    _ => None,
                };
                match cut {
                    Some((l, c)) => {
                        keys[i - 1] = l;
                        keys.insert(i, Keyframe { v: k.v, off: k.off, ..c })
                    }
                    None => keys.insert(i, k),
                }
            }
        }
        Ok(done)
    }
    /// Removing the last key leaves its value as the static value. Returns false when there is no key within tol of t.
    pub fn remove_key(&mut self, id: &str, t: Time, tol: Time) -> bool {
        let Ok(i) = self.pos(id) else { return false };
        let p = &mut self.vals[i];
        let Some(keys) = p.keys.as_mut() else { return false };
        let Some(n) = keys.iter().enumerate().filter(|(_, k)| (k.t - t).abs() <= tol).min_by_key(|(_, k)| (k.t - t).abs()).map(|(n, _)| n)
        else {
            return false;
        };
        let k = Arc::make_mut(keys).remove(n);
        if keys.is_empty() {
            p.v = k.v;
            (p.keys, p.around) = (None, Around::STAY)
        }
        true
    }
    /// Sorts, clamps and dedups. An empty list clears animation (static value = default).
    pub fn apply_keys(&mut self, s: &ParamSchema, id: &str, mut keys: Vec<Keyframe>) -> Result<Applied> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        ensure!(d.ty != ParamType::Str, "{id} cannot be animated");
        let mut done = Applied::default();
        if keys.is_empty() {
            self.reset(id);
            return Ok(done);
        }
        for k in &mut keys {
            *k = clean_key(d, *k, &mut done)?
        }
        keys.sort_by_key(|k| k.t);
        keys.dedup_by(|b, a| {
            if a.t == b.t {
                *a = *b;
                true
            } else {
                false
            }
        });
        let p = self.slot(id, d.ty.comps(), d.def);
        (p.comps, p.v, p.keys) = (d.ty.comps() as u8, [0.0; 4], Some(Arc::new(keys)));
        Ok(done)
    }
    /// Other keyframes in the place of those of a parameter that has some (what it does around them stays).
    pub(crate) fn replace_keys(&mut self, id: &str, keys: Vec<Keyframe>) {
        if let Ok(i) = self.pos(id) {
            self.vals[i].keys = Some(Arc::new(keys))
        }
    }
    pub fn clear_keys(&mut self, s: &ParamSchema, id: &str, keep_value_at: Time) {
        let Some(i) = s.find(id) else { return };
        let (v, n, def) = (self.get(s, i, keep_value_at), s.defs[i].ty.comps(), s.defs[i].def);
        if let Ok(p) = self.pos(id) {
            if v[..n] == def[..n] && !self.is_off(id) && !s.defs[i].auto {
                self.vals.remove(p);
                return;
            }
            (self.vals[p].keys, self.vals[p].around) = (None, Around::STAY);
            self.vals[p].v = std::array::from_fn(|c| if c < n { v[c] } else { 0.0 });
        }
    }
    /// Every value of a parameter through `f`: its keys, disabled ones too, else the one that it has (its default, if none is set; asked at `at`).
    /// True: one of them is beyond the limits and was put on the nearest.
    pub(crate) fn map_values(&mut self, s: &ParamSchema, id: &str, at: Time, f: &dyn Fn(Time, [f32; 4]) -> [f32; 4]) -> bool {
        let Some(d) = s.def(id).filter(|d| d.ty.comps() > 0) else { return false };
        let n = d.ty.comps();
        let beyond = std::cell::Cell::new(false);
        let to = |t: Time, v: [f32; 4]| {
            let w = f(t, v);
            std::array::from_fn(|c| {
                let x = if c < n { w[c].clamp(d.min, d.max) } else { 0.0 };
                // (a number that cannot be told from the limit is on it)
                beyond.set(beyond.get() || c < n && (x - w[c]).abs() > 1e-3 * w[c].abs().max(1.0));
                if x.is_finite() { x } else { v[c] }
            })
        };
        match self.pos(id) {
            Ok(i) if self.vals[i].text.is_none() => {
                let p = &mut self.vals[i];
                match p.keys.as_mut() {
                    Some(k) => {
                        let k = Arc::make_mut(k);
                        // the handles of a free curve and of a path are distances from the values at its ends: they go along
                        let was = k.clone();
                        let raw = |t: Time, v: [f32; 4], h: [f32; 4]| {
                            let (a, b) = (f(t, v), f(t, std::array::from_fn(|c| v[c] + h[c])));
                            std::array::from_fn(|c| if c < n && (b[c] - a[c]).is_finite() { b[c] - a[c] } else { 0.0 })
                        };
                        for (i, x) in k.iter_mut().enumerate() {
                            x.v = to(x.t, x.v);
                            if matches!(x.interp, Interp::Spline | Interp::Path) {
                                let end = was[i + 1..].iter().find(|y| !y.off).unwrap_or(&was[i]);
                                x.h = [raw(was[i].t, was[i].v, was[i].h[0]), raw(end.t, end.v, was[i].h[1])]
                            }
                        }
                    }
                    None => p.v = to(at, p.v),
                }
                if p.keys.is_none() && p.v[..n] == d.def[..n] && !s.says_itself(d) && !self.is_off(id) {
                    self.vals.remove(i);
                }
            }
            Ok(_) => {}
            Err(_) if d.auto => {}
            Err(_) => {
                let v = to(at, d.def);
                if v[..n] != d.def[..n] {
                    self.slot(id, n, v);
                }
            }
        }
        beyond.get()
    }
    /// t' = origin + (t - origin) * factor + shift for every key (retime, paste).
    pub fn map_key_times(&mut self, f: impl Fn(Time) -> Time) {
        for p in &mut self.vals {
            if let Some(k) = p.keys.as_mut() {
                for x in Arc::make_mut(k) {
                    x.t = f(x.t)
                }
            }
        }
    }
    /// map_key_times for any monotonic map; `mirror` = it runs backwards: the animation plays the other way round, held values included.
    pub fn retime_keys(&mut self, f: impl Fn(Time) -> Time, mirror: bool) {
        self.retime_keys_in(None, f, mirror)
    }
    /// The same, knowing which parameters are discrete (they hold whatever their keys say).
    pub fn retime_keys_in(&mut self, s: Option<&ParamSchema>, f: impl Fn(Time) -> Time, mirror: bool) {
        for p in &mut self.vals {
            let discrete = s.and_then(|s| s.def(&p.id)).is_some_and(|d| d.ty.discrete());
            if let Some(k) = p.keys.as_mut() {
                *k = Arc::new(retime(k, &f, mirror, discrete));
                if mirror {
                    p.around = Around { before: p.around.after, after: p.around.before }
                }
            }
        }
    }
    pub fn merge(&mut self, o: &ParamSet) {
        self.merge_links(o);
        for v in &o.vals {
            match self.pos(&v.id) {
                Ok(i) => self.vals[i] = v.clone(),
                Err(i) => self.vals.insert(i, v.clone()),
            }
            match (self.off.binary_search(&v.id), o.is_off(&v.id)) {
                (Ok(i), false) => {
                    self.off.remove(i);
                }
                (Err(i), true) => self.off.insert(i, v.id.clone()),
                _ => {}
            }
        }
    }

    // ---- schema-aware JSON for MCP/UI: numbers, bools, choice ids, "#rrggbb[aa]", arrays, {"keys":[{"t":sec,"v":..,"interp":..}]}
    pub fn apply_json(&mut self, s: &ParamSchema, id: &str, v: &Value, key_time: Option<Time>) -> Result<Applied> {
        let d = s.def(id).with_context(|| {
            format!("unknown parameter '{id}' in {}. Valid: {}", s.id, s.defs.iter().map(|d| d.id).collect::<Vec<_>>().join(", "))
        })?;
        if v.is_null() {
            self.reset(id);
            return Ok(Applied::default());
        }
        if let Some(l) = v.get("link") {
            return self.apply_link(s, id, l, v.get("value"), key_time);
        }
        if let Some(on) = v.get("enabled").and_then(Value::as_bool) {
            let done = v.get("value").map(|x| self.apply_json(s, id, x, key_time)).transpose()?.unwrap_or_default();
            self.set_off(s, id, !on)?;
            return Ok(done);
        }
        if d.ty == ParamType::Str {
            self.set_text(id, v.as_str().with_context(|| format!("{id}: expected a string"))?);
            return Ok(Applied::default());
        }
        if let Some(ks) = v.get("keys").and_then(Value::as_array) {
            if let Some((x, _)) = v.as_object().and_then(|o| o.iter().find(|(x, _)| !["keys", "loop", "now"].contains(&x.as_str()))) {
                bail!("{id}: keyframes have keys and loop, not '{x}'")
            }
            let mut keys = Vec::with_capacity(ks.len());
            for k in ks {
                let t = k.get("t").and_then(Value::as_f64).with_context(|| format!("{id}: key needs 't' (seconds)"))?;
                let most = crate::limits::KEY.secs();
                ensure!(t.abs() <= most, "{id}: a key at {t} s is out of range: -{most} to {most} s are possible");
                let mut kf = Keyframe::vec(Time::from_secs(t), parse_value(d, k.get("v").unwrap_or(&Value::Null))?);
                if let Some(i) = k.get("interp") {
                    kf.interp = serde_json::from_value(i.clone()).with_context(|| format!("{id}: interp must be linear|hold|bezier"))?
                }
                if let Some(e) = k.get("ease").filter(|e| !e.is_null()) {
                    kf.ease = parse_ease(e).with_context(|| id.to_string())?;
                    if !kf.interp.is_free() {
                        kf.interp = Interp::Bezier
                    }
                }
                if let Some(p) = k.get("preset").filter(|e| !e.is_null()) {
                    (kf.interp, kf.ease) = p.as_str().and_then(crate::curves::preset).with_context(|| format!("{id}: preset is one of {}, not {p}", crate::curves::PRESETS.join("|")))?
                }
                if let Some(h) = k.get("handles").and_then(Value::as_array) {
                    kf.h = handles_json(d, h)?;
                    if kf.interp != Interp::Path {
                        kf.interp = Interp::Spline
                    }
                }
                if let Some(on) = k.get("enabled").filter(|e| !e.is_null()) {
                    kf.off = !on.as_bool().with_context(|| format!("{id}: enabled is true or false, not {on}"))?
                }
                if let Some((x, _)) = k.as_object().and_then(|o| o.iter().find(|(x, _)| !["t", "v", "interp", "ease", "preset", "handles", "enabled", "at"].contains(&x.as_str()))) {
                    bail!("{id}: a key has t, v, interp, ease, preset, handles and enabled, not '{x}'")
                }
                keys.push(kf);
            }
            let around = v.get("loop").filter(|l| !l.is_null()).map(parse_around).transpose().with_context(|| id.to_string())?.unwrap_or_default();
            let mut next = self.clone();
            let done = next.apply_keys(s, id, keys)?;
            next.set_around(s, id, around)?;
            *self = next;
            return Ok(done);
        }
        // null components stay as they are
        let part = v.as_array().filter(|a| a.iter().any(Value::is_null)).map(|a| {
            let cur = self.get(s, s.find(id).unwrap_or(0), key_time.unwrap_or_default());
            Value::Array(
                (0..d.ty.comps().max(a.len()))
                    .map(|i| a.get(i).filter(|x| !x.is_null()).cloned().unwrap_or_else(|| num(cur[i.min(3)])))
                    .collect(),
            )
        });
        self.apply(s, id, parse_value(d, part.as_ref().unwrap_or(v))?, key_time)
    }
    /// Sparse schema-aware view (choice ids instead of indices, seconds instead of flicks). `t` evaluates animated params too.
    pub fn to_view(&self, s: &ParamSchema, t: Option<Time>) -> Value {
        let mut m = serde_json::Map::new();
        for p in &self.vals {
            let Some(d) = s.def(&p.id) else { continue };
            let v = if d.ty == ParamType::Str {
                json!(p.text.as_deref().unwrap_or(""))
            } else if let Some(k) = p.keys.as_ref().filter(|k| !k.is_empty()) {
                let mut o = keys_view(d, k, p.around);
                if let Some(t) = t {
                    o["now"] = value_json(d, &p.at(t, d.ty.discrete()))
                }
                o
            } else {
                value_json(d, &p.v)
            };
            let mut v = if self.is_off(&p.id) { json!({"enabled": false, "value": v}) } else { v };
            if let Some(l) = self.link(&p.id) {
                v = json!({"link": &*l.text, "value": v})
            }
            m.insert(d.id.into(), v);
        }
        self.links_without_values(|id, l| {
            if let Some(d) = s.def(id) {
                m.insert(d.id.into(), json!({"link": &*l.text}));
            }
        });
        Value::Object(m)
    }
}
/// Keyframes as a value is given and shown: everything that they are.
pub fn keys_view(d: &ParamDef, k: &[Keyframe], around: Around) -> Value {
    let view = |k: &Keyframe| {
        let mut o = json!({"t": k.t.secs(), "v": value_json(d, &k.v)});
        if k.interp != Interp::Linear {
            o["interp"] = json!(k.interp)
        }
        if k.interp.is_course() {
            o["preset"] = json!(crate::curves::preset_of(k.interp, CourseSide::of(&k.ease)))
        } else if !matches!(k.interp, Interp::Linear | Interp::Hold) {
            o["ease"] = json!(k.ease)
        }
        if k.interp.is_free() {
            o["handles"] = json!(k.h.map(|h| h[..d.ty.comps()].iter().map(|x| num(*x)).collect::<Vec<_>>()))
        }
        if k.off {
            o["enabled"] = json!(false)
        }
        o
    };
    let mut o = json!({"keys": k.iter().map(view).collect::<Vec<Value>>()});
    if !around.stays() {
        o["loop"] = json!(around)
    }
    o
}
/// What a write changed about the value it was given, one sentence each; empty = stored exactly as asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    pub notes: Vec<String>,
}
impl Applied {
    pub fn exact(&self) -> bool {
        self.notes.is_empty()
    }
    fn log(self) {
        for n in &self.notes {
            logd!("params", "{n}")
        }
    }
}
/// The value as it is stored: inside the limits, whole numbers for Int (both noted), unused components zero. Choices and switches have no
/// "nearest" one: anything but a valid one is an error.
fn conform(d: &ParamDef, mut v: [f32; 4], done: &mut Applied) -> Result<[f32; 4]> {
    let n = d.ty.comps();
    for x in &mut v[..n] {
        ensure!(x.is_finite(), "{}: not a finite number", d.id);
        let asked = *x;
        match d.ty {
            ParamType::Choice => ensure!(
                x.fract() == 0.0 && (d.min..=d.max).contains(x),
                "{}: {asked} is not one of {} (0 to {})",
                d.id,
                d.choices.join("|"),
                d.max
            ),
            ParamType::Bool => ensure!(*x == 0.0 || *x == 1.0, "{}: {asked} is neither off (0) nor on (1)", d.id),
            ParamType::Int => *x = x.round().clamp(d.min, d.max),
            _ => *x = x.clamp(d.min, d.max),
        }
        if *x != asked {
            let why = if (d.min..=d.max).contains(&asked) {
                "only whole numbers".into()
            } else {
                format!("limits {} to {}{}{}", num(d.min), num(d.max), if d.unit.is_empty() { "" } else { " " }, d.unit)
            };
            done.notes.push(format!("{}: {} was stored for {} ({why})", d.id, num(*x), num(asked)));
        }
    }
    v[n..].fill(0.0);
    Ok(v)
}
/// Clamped, unused components zero, no easing without a bezier: exactly what the file format keeps.
fn clean_key(d: &ParamDef, mut k: Keyframe, done: &mut Applied) -> Result<Keyframe> {
    k.v = conform(d, k.v, done)?;
    if matches!(k.interp, Interp::Linear | Interp::Hold) || k.ease.iter().any(|e| !e.is_finite()) {
        k.ease = EASE_DEFAULT
    }
    if k.interp.is_course() {
        k.ease = CourseSide::of(&k.ease).ease()
    }
    if !matches!(k.interp, Interp::Spline | Interp::Path) || k.h.iter().flatten().any(|x| !x.is_finite()) {
        k.h = [[0.0; 4]; 2]
    }
    k.h.iter_mut().for_each(|h| h[d.ty.comps()..].fill(0.0));
    Ok(k)
}
/// The two handles of a segment, offsets in value units.
fn handles_json(d: &ParamDef, h: &[Value]) -> Result<[[f32; 4]; 2]> {
    ensure!(h.len() == 2, "{}: handles are two offsets: from this key and from the next", d.id);
    let mut o = [[0.0; 4]; 2];
    for (o, x) in o.iter_mut().zip(h) {
        match x {
            Value::Array(a) => {
                ensure!(a.len() <= d.ty.comps(), "{}: a handle has up to {} numbers", d.id, d.ty.comps());
                for (o, x) in o.iter_mut().zip(a) {
                    *o = x.as_f64().with_context(|| format!("{}: handles are numbers", d.id))? as f32
                }
            }
            x => o[0] = x.as_f64().with_context(|| format!("{}: handles are numbers", d.id))? as f32,
        }
    }
    Ok(o)
}
/// A size in two directions (zoom, scale, also published under another name): one number is both.
fn is_factor(d: &ParamDef) -> bool {
    d.ty == ParamType::Vec2 && d.def[..2] == [1.0, 1.0]
}
/// What a parameter does outside of its keyframes: one word for both sides, or {before, after}.
fn parse_around(v: &Value) -> Result<Around> {
    let word = |v: &Value| v.as_str().and_then(Again::of).with_context(|| format!("loop is stay, loop, ping_pong or relative, not {v}"));
    Ok(match v {
        Value::Object(o) => {
            ensure!(o.keys().all(|k| k == "before" || k == "after"), "loop is one word or {{before, after}}, not {v}");
            let side = |k: &str| o.get(k).map(word).transpose().map(Option::unwrap_or_default);
            Around { before: side("before")?, after: side("after")? }
        }
        v => word(v).map(|a| Around { before: a, after: a })?,
    })
}
/// The handles of a bezier segment: x1, y1, x2, y2.
pub fn parse_ease(v: &Value) -> Result<[f32; 4]> {
    let n: Vec<f32> = v.as_array().into_iter().flatten().filter_map(|x| Some(x.as_f64()? as f32)).collect();
    let whole = v.as_array().is_some_and(|a| a.len() == n.len());
    n.try_into().ok().filter(|_| whole).with_context(|| format!("ease is four numbers, [x1, y1, x2, y2], not {v}"))
}
/// What a value of this parameter looks like.
pub fn form(d: &ParamDef) -> String {
    let unit = if d.unit.is_empty() { String::new() } else { format!(" {}", d.unit) };
    match d.ty {
        ParamType::Bool => "true or false".into(),
        ParamType::Choice => format!("one of {}", d.choices.join("|")),
        ParamType::Str => "a text".into(),
        ParamType::Color => "\"#rrggbb\" or [r, g, b, a]".into(),
        t if t.comps() > 1 => format!("{} numbers from {} to {}{unit}", t.comps(), num(d.min), num(d.max)),
        ParamType::Int => format!("a whole number from {} to {}{unit}", num(d.min), num(d.max)),
        _ => format!("a number from {} to {}{unit}", num(d.min), num(d.max)),
    }
}
pub fn parse_value(d: &ParamDef, v: &Value) -> Result<[f32; 4]> {
    let mut o = d.def;
    let wrong = || anyhow!("{}: expected {}, not {v}", d.id, form(d));
    match (d.ty, v) {
        (ParamType::Choice, Value::String(s)) => {
            o[0] = d
                .choices
                .iter()
                .position(|c| c.eq_ignore_ascii_case(s))
                .with_context(|| format!("{}: '{s}' is not one of {}", d.id, d.choices.join("|")))? as f32
        }
        (ParamType::Bool, Value::Bool(b)) => o[0] = *b as u8 as f32,
        (ParamType::Color, Value::String(s)) => {
            let h = s.trim_start_matches('#');
            ensure!(h.is_ascii() && (h.len() == 6 || h.len() == 8), "{}: expected #rrggbb or #rrggbbaa", d.id);
            o[3] = 1.0;
            for i in 0..h.len() / 2 {
                o[i] = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).with_context(|| format!("{}: bad color", d.id))? as f32 / 255.0
            }
        }
        (ParamType::Choice | ParamType::Bool | ParamType::Str, Value::Array(_)) => return Err(wrong()),
        (_, Value::Array(a)) => {
            ensure!(!a.is_empty() && a.len() <= d.ty.comps().max(1), "{}: expected {}, not {} of them", d.id, form(d), a.len());
            if d.ty == ParamType::Color {
                o[3] = 1.0
            }
            for (i, x) in a.iter().enumerate() {
                o[i] = match x {
                    Value::String(s) if numeric(d) => parse_number(d, s)?,
                    x => x.as_f64().with_context(|| format!("{}: expected {}, not {x}", d.id, form(d)))? as f32,
                }
            }
        }
        (_, Value::Number(n)) => {
            let f = n.as_f64().unwrap_or(0.0) as f32;
            if is_factor(d) || d.ty.comps() == 1 {
                o = [f, f, 0.0, 0.0];
                if d.ty.comps() == 1 {
                    o[1] = 0.0
                }
            } else {
                o[0] = f
            }
        }
        (ParamType::Float | ParamType::Int | ParamType::Angle, Value::String(s)) => o[0] = parse_number(d, s)?,
        (ParamType::Vec2, Value::String(s)) if is_factor(d) => o = [parse_number(d, s)?, parse_number(d, s)?, 0.0, 0.0],
        _ => return Err(wrong()),
    }
    Ok(o)
}
fn numeric(d: &ParamDef) -> bool {
    !matches!(d.ty, ParamType::Choice | ParamType::Bool | ParamType::Str | ParamType::Color)
}
/// Percent of it mean something: a factor (1 is as it is) or a share (0 to 1), without a unit of its own. Not of decibels, stops, degrees, counts.
pub fn takes_percent(d: &ParamDef) -> bool {
    // (the width of a band and a count of lines begin at 1 as well)
    numeric(d) && d.ty != ParamType::Int && !d.id.ends_with("_q") && d.id != "freq" && (d.unit == "×" || d.unit.is_empty() && (d.def[0] == 1.0 || d.min >= -1.0 && d.max <= 1.0))
}
/// Units in which its numbers can be written, in words.
pub fn units(d: &ParamDef) -> String {
    let own = d.unit.split('@').next().unwrap_or("");
    match (own, takes_percent(d)) {
        ("", true) => "a plain number (1 is 100 %) or %".into(),
        ("", false) => "a plain number, without a unit".into(),
        (u, true) => format!("a plain number, {u} or %"),
        (u, false) => format!("a plain number or {u}"),
    }
}
/// A number as people write it: "−6 dB", "45°", "12 px"; percent of a factor ("150 %" of a zoom is 1.5). A unit that is not its own is refused.
fn parse_number(d: &ParamDef, s: &str) -> Result<f32> {
    let t = s.trim().replace('−', "-");
    if let Ok(x) = t.parse() {
        return Ok(x);
    }
    let end = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))).unwrap_or(t.len());
    let x: f32 = match t[..end].parse() {
        Ok(x) => x,
        // not what the parser says of the rest
        Err(_) => bail!("{}: expected a number, not '{s}'", d.id),
    };
    let (unit, own) = (t[end..].trim(), d.unit.split('@').next().unwrap_or(""));
    if unit == "%" && own != "%" && takes_percent(d) {
        return Ok(x / 100.0);
    }
    let same = unit.to_lowercase() == own.to_lowercase() || match own {
        "°" => matches!(unit, "deg" | "degrees" | "º"),
        "×" => unit == "x",
        "" => takes_percent(d) && d.def[0] == 1.0 && matches!(unit, "x" | "×"),
        _ => false,
    };
    ensure!(same, "{}: '{unit}' is not its unit: it takes {}", d.id, units(d));
    Ok(x)
}
/// Shortest decimal that round-trips the f32.
pub fn num(f: f32) -> Value {
    if f.fract() == 0.0 && f.abs() < 1e7 { json!(f as i64) } else { f.to_string().parse::<f64>().map(|d| json!(d)).unwrap_or(Value::Null) }
}
pub fn value_json(d: &ParamDef, v: &[f32; 4]) -> Value {
    match d.ty {
        ParamType::Bool => json!(v[0] > 0.5),
        ParamType::Choice => d.choices.get(v[0].max(0.0).round() as usize).map(|c| json!(c)).unwrap_or(num(v[0])),
        t if t.comps() > 1 => Value::Array(v[..t.comps()].iter().map(|x| num(*x)).collect()),
        _ => num(v[0]),
    }
}

// ---- file format: {"gain":[1,1,1,1.2],"opacity":50,"text":"abc","position":{"k":[[t,[x,y]],[t,[x,y],"hold"],[t,[x,y],"bezier",[ease;4]]]}}
// disabled: {"opacity":{"off":50}} and [t,v,"linear",[],"off"] — older readers skip the former and ignore the latter
struct KeysSer<'a>(&'a [Keyframe], usize);
impl Serialize for KeysSer<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut q = s.serialize_seq(Some(self.0.len()))?;
        for k in self.0 {
            let v = if self.1 == 1 { num(k.v[0]) } else { Value::Array(k.v[..self.1].iter().map(|x| num(*x)).collect()) };
            match k.interp {
                Interp::Spline | Interp::Path => {
                    let h = k.h.map(|h| h[..self.1].iter().map(|x| num(*x)).collect::<Vec<_>>());
                    q.serialize_element(&(k.t, v, k.interp, k.ease.map(num), if k.off { "off" } else { "on" }, h))?
                }
                i if k.off => {
                    q.serialize_element(&(k.t, v, i, if i == Interp::Bezier || i.is_course() { k.ease.map(num).to_vec() } else { vec![] }, "off"))?
                }
                i @ (Interp::Bounce | Interp::Elastic | Interp::Spring) => q.serialize_element(&(k.t, v, i, k.ease.map(num)))?,
                Interp::Linear => q.serialize_element(&(k.t, v))?,
                Interp::Hold => q.serialize_element(&(k.t, v, "hold"))?,
                Interp::Bezier => q.serialize_element(&(k.t, v, "bezier", k.ease.map(num)))?,
            }
        }
        q.end()
    }
}
impl Serialize for ParamSet {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut alone = vec![];
        self.links_without_values(|id, l| alone.push((id.to_string(), l.text.clone())));
        // (a writer believes the number: none closes the object at once)
        let mut m = s.serialize_map(Some(self.vals.len() + alone.len()))?;
        for p in &self.vals {
            if let Some(l) = self.link(&p.id) {
                #[derive(Serialize)]
                struct Linked<'a> {
                    link: &'a str,
                    #[serde(skip_serializing_if = "Option::is_none")]
                    v: Option<ValueSer<'a>>,
                    #[serde(skip_serializing_if = "Option::is_none")]
                    off: Option<ValueSer<'a>>,
                }
                let off = self.is_off(&p.id);
                m.serialize_entry(&*p.id, &Linked { link: &l.text, v: (!off).then_some(ValueSer(p)), off: off.then_some(ValueSer(p)) })?
            } else if self.is_off(&p.id) {
                #[derive(Serialize)]
                struct Off<'a> {
                    off: ValueSer<'a>,
                }
                m.serialize_entry(&*p.id, &Off { off: ValueSer(p) })?
            } else {
                m.serialize_entry(&*p.id, &ValueSer(p))?
            }
        }
        for (id, l) in &alone {
            m.serialize_entry(id, &json!({"link": &**l}))?
        }
        m.end()
    }
}
struct ValueSer<'a>(&'a ParamValue);
impl Serialize for ValueSer<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let p = self.0;
        let n = p.comps.clamp(1, 4) as usize;
        #[derive(Serialize)]
        struct K<'a> {
            k: KeysSer<'a>,
            #[serde(rename = "loop", skip_serializing_if = "Around::stays")]
            around: Around,
        }
        if let Some(t) = &p.text {
            s.serialize_str(t)
        } else if let Some(k) = p.keys.as_ref().filter(|k| !k.is_empty()) {
            K { k: KeysSer(k, n), around: p.around }.serialize(s)
        } else if n == 1 {
            num(p.v[0]).serialize(s)
        } else {
            p.v[..n].iter().map(|x| num(*x)).collect::<Vec<_>>().serialize(s)
        }
    }
}
fn say(v: &[f32]) -> String {
    v.iter().map(|x| num(*x).to_string()).collect::<Vec<_>>().join(", ")
}
/// A value as it stands in a file. Numbers and texts, which are nearly all of it, are read without a tree.
enum Raw {
    Nums([f32; 4], u8),
    Text(Arc<str>),
    Other(Value),
}
impl<'de> Deserialize<'de> for Raw {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Raw, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Raw;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a parameter value")
            }
            fn visit_bool<E>(self, x: bool) -> std::result::Result<Raw, E> {
                Ok(Raw::Nums([x as u8 as f32, 0.0, 0.0, 0.0], 1))
            }
            fn visit_i64<E>(self, x: i64) -> std::result::Result<Raw, E> {
                Ok(Raw::Nums([x as f32, 0.0, 0.0, 0.0], 1))
            }
            fn visit_u64<E>(self, x: u64) -> std::result::Result<Raw, E> {
                Ok(Raw::Nums([x as f32, 0.0, 0.0, 0.0], 1))
            }
            fn visit_f64<E>(self, x: f64) -> std::result::Result<Raw, E> {
                Ok(Raw::Nums([number(x) as f32, 0.0, 0.0, 0.0], 1))
            }
            fn visit_str<E>(self, x: &str) -> std::result::Result<Raw, E> {
                Ok(Raw::Text(x.into()))
            }
            fn visit_unit<E>(self) -> std::result::Result<Raw, E> {
                Ok(Raw::Other(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> std::result::Result<Raw, A::Error> {
                let (mut v, mut n, mut whole) = ([0.0f32; 4], 0, true);
                while let Some(x) = a.next_element::<Value>()? {
                    match (x.as_f64(), v.get_mut(n)) {
                        (Some(f), Some(o)) => *o = number(f) as f32,
                        _ => whole = false,
                    }
                    n += 1;
                }
                Ok(if whole && n > 0 { Raw::Nums(v, n as u8) } else { Raw::Other(Value::Null) })
            }
            fn visit_map<A: MapAccess<'de>>(self, a: A) -> std::result::Result<Raw, A::Error> {
                Value::deserialize(MapAccessDeserializer::new(a)).map(Raw::Other)
            }
        }
        d.deserialize_any(V)
    }
}
impl Raw {
    fn of(v: &Value) -> Raw {
        match v {
            Value::Bool(b) => Raw::Nums([*b as u8 as f32, 0.0, 0.0, 0.0], 1),
            Value::Number(n) => Raw::Nums([number(n.as_f64().unwrap_or(0.0)) as f32, 0.0, 0.0, 0.0], 1),
            Value::String(t) => Raw::Text(t.as_str().into()),
            Value::Array(a) if (1..=4).contains(&a.len()) && a.iter().all(Value::is_number) => {
                let mut v = [0.0; 4];
                v.iter_mut().zip(a).for_each(|(o, x)| *o = number(x.as_f64().unwrap_or(0.0)) as f32);
                Raw::Nums(v, a.len() as u8)
            }
            v => Raw::Other(v.clone()),
        }
    }
}
/// [t, value, interp?, ease?, "off"?, handles of a spline or path]; false = with something in it that is not understood.
fn read_key(a: &[Value]) -> Option<(Keyframe, u8, bool)> {
    let t = a.first()?.as_i64()?;
    let Raw::Nums(v, n) = Raw::of(a.get(1)?) else { return None };
    let mut k = Keyframe::vec(Time(t), v);
    let word = a.get(2).map_or(Some("linear"), Value::as_str);
    k.interp = match word {
        Some("hold") => Interp::Hold,
        Some("bezier") => Interp::Bezier,
        Some("spline") => Interp::Spline,
        Some("path") => Interp::Path,
        Some("bounce") => Interp::Bounce,
        Some("elastic") => Interp::Elastic,
        Some("spring") => Interp::Spring,
        _ => Interp::Linear,
    };
    for (o, x) in k.ease.iter_mut().zip(a.get(3).and_then(Value::as_array).into_iter().flatten()) {
        *o = number(x.as_f64().unwrap_or(0.0)) as f32
    }
    k.off = a.get(4).is_some_and(|x| x == "off");
    let free = matches!(k.interp, Interp::Spline | Interp::Path);
    for (o, x) in k.h.iter_mut().zip(a.get(5).and_then(Value::as_array).into_iter().flatten().filter(|_| free)) {
        if let Raw::Nums(v, _) = Raw::of(x) {
            *o = v
        }
    }
    let ease = a.get(3).is_none_or(|e| e.as_array().is_some_and(|e| matches!(e.len(), 0 | 4) && e.iter().all(Value::is_number)));
    let clear = ease
        && match free {
            true => a.len() == 6 && (a[4] == "on" || a[4] == "off"),
            false => matches!(word, Some("hold" | "bezier" | "linear" | "bounce" | "elastic" | "spring")) && a.len() <= 5 && a.get(4).is_none_or(|x| x == "off"),
        };
    Some((k, n, clear))
}
impl<'de> Deserialize<'de> for ParamSet {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Id(Arc<str>);
        impl<'de> Deserialize<'de> for Id {
            fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Id, D::Error> {
                struct V;
                impl Visitor<'_> for V {
                    type Value = Id;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("a parameter")
                    }
                    fn visit_str<E>(self, x: &str) -> std::result::Result<Id, E> {
                        Ok(Id(x.into()))
                    }
                }
                d.deserialize_str(V)
            }
        }
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ParamSet;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("parameters")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> std::result::Result<ParamSet, A::Error> {
                let mut s = ParamSet::default();
                while let Some(Id(id)) = m.next_key()? {
                    let (mut raw, mut off) = (m.next_value::<Raw>()?, false);
                    // a link, with the own value beside it
                    let link = match &raw {
                        Raw::Other(v) => v.get("link").and_then(Value::as_str).map(|l| (l.to_string(), v.get("v").map(Raw::of), v.get("off").is_some())),
                        _ => None,
                    };
                    if let Some((text, own, disabled)) = link {
                        s.keep_link(&id, &text);
                        match own {
                            Some(x) => raw = x,
                            None if disabled => {}
                            None => continue,
                        }
                    }
                    if let Raw::Other(v) = &raw
                        && let Some(x) = v.get("off")
                    {
                        (raw, off) = (Raw::of(x), true);
                    }
                    let mut p = ParamValue { id: id.clone(), comps: 1, v: [0.0; 4], keys: None, around: Around::STAY, text: None };
                    match raw {
                        Raw::Nums(v, n) => (p.v, p.comps) = (v, n),
                        Raw::Text(t) => (p.text, p.comps) = (Some(t), 0),
                        Raw::Other(v) => {
                            let Some(ks) = v.get("k").and_then(Value::as_array) else {
                                strange_at(&id, Why::Form);
                                continue;
                            };
                            let mut keys = Vec::with_capacity(ks.len());
                            for k in ks {
                                let k = k.as_array().and_then(|a| read_key(a));
                                let (k, n, clear) = k.ok_or_else(|| A::Error::custom(format!("bad keyframe in '{id}'")))?;
                                // all of them have as many numbers
                                if !clear || !keys.is_empty() && p.comps != n {
                                    strange_at(&id, Why::Form);
                                }
                                p.comps = p.comps.max(n);
                                keys.push(k);
                            }
                            if keys.windows(2).any(|w: &[Keyframe]| w[0].t >= w[1].t) {
                                strange_at(&id, Why::Order);
                            }
                            keys.sort_by_key(|k| k.t);
                            keys.dedup_by_key(|k| k.t);
                            if keys.is_empty() {
                                continue;
                            }
                            p.keys = Some(Arc::new(keys));
                            if let Some(l) = v.get("loop") {
                                let word = |k: &str| l.get(k).map_or(Some(Again::Stay), |w| w.as_str().and_then(Again::of));
                                let (before, after) = (word("before"), word("after"));
                                if before.is_none() || after.is_none() || !l.as_object().is_some_and(|o| o.keys().all(|k| k == "before" || k == "after")) {
                                    strange_at(&id, Why::Form);
                                }
                                p.around = Around { before: before.unwrap_or_default(), after: after.unwrap_or_default() }
                            }
                        }
                    }
                    match s.pos(&id) {
                        Ok(i) => {
                            // twice in the file: that is looked at again
                            strange_at(&id, Why::Form);
                            s.vals[i] = p
                        }
                        Err(i) => s.vals.insert(i, p),
                    }
                    if off && let Err(i) = s.off.binary_search_by(|o| (**o).cmp(&*id)) {
                        s.off.insert(i, id)
                    }
                }
                Ok(s)
            }
        }
        // not as a map: what stands twice is looked for here
        d.deserialize_struct("parameters", &[], V)
    }
}
