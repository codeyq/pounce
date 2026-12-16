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
use std::sync::{Arc, OnceLock};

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
    /// A look at axes that have keyframes of their own (`ParamSet::keys` of such a parameter): it says when, and what is there; not how it goes on. It cannot be
    /// stored and nothing can be asked between two of them.
    pub gathered: bool,
}
pub const EASE_DEFAULT: [f32; 4] = [0.42, 0.0, 0.58, 1.0];
impl Keyframe {
    pub fn new(t: Time, v: f32) -> Self {
        Keyframe::vec(t, [v, 0.0, 0.0, 0.0])
    }
    pub fn vec(t: Time, v: [f32; 4]) -> Self {
        Keyframe { t, v, interp: Interp::Linear, ease: EASE_DEFAULT, off: false, h: [[0.0; 4]; 2], gathered: false }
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
    debug_assert!(!(a.gathered && b.gathered && t > a.t), "between two keyframes of a parameter whose axes have their own: ask the parameter (ParamValue::at), or every axis");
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
/// Keyframes between two moments the other way round, in the same stretch of time: every key keeps its value, what lies between two of them its shape (read
/// the other way round; a held value is that of the key before it, as ever). Those outside stay, and so does what the last of them leads into. Done twice
/// it is what it was.
pub fn mirrored(keys: &[Keyframe], a: Time, b: Time) -> Vec<Keyframe> {
    let inside: Vec<Keyframe> = keys.iter().filter(|k| k.t >= a && k.t <= b).copied().collect();
    let Some((first, last)) = inside.first().map(|k| k.t).zip(inside.last().copied()) else { return keys.to_vec() };
    // the segment that ends in a key: of the key before it that counts
    let before = |i: usize| if inside[i].off { i.checked_sub(1) } else { (0..i).rev().find(|j| !inside[*j].off) };
    let mut new: Vec<Keyframe> = (0..inside.len())
        .rev()
        .map(|i| {
            let mut k = Keyframe { t: first + last.t - inside[i].t, ..inside[i] };
            if let Some(l) = before(i).map(|l| inside[l]) {
                let e = l.ease;
                k.interp = l.interp;
                k.h = [l.h[1], l.h[0]];
                k.ease = match l.interp {
                    Interp::Linear | Interp::Hold => EASE_DEFAULT,
                    i if i.is_course() => CourseSide::of(&e).turned().ease(),
                    _ => [1.0 - e[2], 1.0 - e[3], 1.0 - e[0], 1.0 - e[1]],
                }
            }
            k
        })
        .collect();
    if let Some(l) = new.last_mut() {
        (l.interp, l.ease, l.h) = (last.interp, last.ease, last.h)
    }
    let mut out: Vec<Keyframe> = keys.iter().filter(|k| k.t < a || k.t > b).copied().chain(new).collect();
    out.sort_by_key(|k| k.t);
    out
}
#[derive(Clone, Debug, PartialEq)]
pub struct ParamValue {
    pub id: Arc<str>,
    pub comps: u8,
    pub v: [f32; 4],
    /// Keyframes; where every axis has its own (`axes`): all times of them with the values there, for those who look at the parameter as a whole.
    pub keys: Option<Arc<Vec<Keyframe>>>,
    /// What it does outside of its keyframes.
    pub around: Around,
    pub text: Option<Arc<str>>,
    /// Keyframes of every axis by itself, each a number (`v[0]`); an axis without any has its number in `v`.
    pub axes: Option<Arc<Vec<Vec<Keyframe>>>>,
}
impl ParamValue {
    /// The value at a time as its keyframes say.
    pub fn at(&self, t: Time, discrete: bool) -> [f32; 4] {
        if let Some(a) = &self.axes {
            return self.at_axes(a, t, discrete);
        }
        match &self.keys {
            Some(k) if !k.is_empty() => eval_around(k, self.around, t, discrete),
            _ => self.v,
        }
    }
    #[cold]
    fn at_axes(&self, axes: &[Vec<Keyframe>], t: Time, discrete: bool) -> [f32; 4] {
        std::array::from_fn(|c| match axes.get(c) {
            Some(k) if !k.is_empty() => eval_around(k, self.around, t, discrete)[0],
            _ => self.v[c],
        })
    }
    /// What is read as a whole follows what the axes have. Without a keyframe on any of them it stands still.
    pub(crate) fn gather(&mut self) {
        let Some(a) = self.axes.clone() else { return };
        let mut t: Vec<Time> = a.iter().flatten().map(|k| k.t).collect();
        t.sort_unstable();
        t.dedup();
        if t.is_empty() {
            (self.axes, self.keys, self.around) = (None, None, Around::STAY);
            return;
        }
        // (what has keyframes has no number beside them)
        a.iter().enumerate().filter(|(_, l)| !l.is_empty()).for_each(|(c, _)| self.v[c] = 0.0);
        let all = t.iter().map(|t| {
            // off when every axis that has it has it off
            let here: Vec<&Keyframe> = a.iter().flatten().filter(|k| k.t == *t).collect();
            Keyframe { off: here.iter().all(|k| k.off), gathered: true, ..Keyframe::vec(*t, self.at_axes(&a, *t, false)) }
        });
        self.keys = Some(Arc::new(all.collect()))
    }
    /// Changes every list of keyframes it has.
    fn each_list(&mut self, mut f: impl FnMut(&mut Vec<Keyframe>)) {
        match self.axes.as_mut() {
            Some(a) => {
                Arc::make_mut(a).iter_mut().for_each(f);
                self.gather()
            }
            None => {
                if let Some(k) = self.keys.as_mut() {
                    f(Arc::make_mut(k))
                }
            }
        }
    }
}
/// A key in its place in a list; one that is there at that time takes the value and is enabled, and keeps how it goes on. A new one on a free curve or a path leaves
/// the shape on both sides.
fn put_key(keys: &mut Vec<Keyframe>, k: Keyframe) {
    match keys.binary_search_by(|x| x.t.cmp(&k.t)) {
        Ok(i) => (keys[i].v, keys[i].off) = (k.v, k.off),
        Err(i) => {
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
}
/// One axis of a key, as a key of a number.
pub fn of_axis(k: &Keyframe, c: usize) -> Keyframe {
    let one = |v: [f32; 4]| [v[c], 0.0, 0.0, 0.0];
    Keyframe { v: one(k.v), h: k.h.map(one), ..*k }
}
/// The name of an axis of a parameter as a parameter of its own: "position_x" of "position", where nothing else is called that.
pub fn axis_of(s: &ParamSchema, id: &str) -> Option<(usize, usize)> {
    if s.find(id).is_some() {
        return None;
    }
    let (of, name) = id.rsplit_once('_')?;
    // (names of two words: "soft_low")
    let two = of.rsplit_once('_').map(|(o, n)| (o, &id[o.len() + 1..], n));
    let find = |of: &str, name: &str| {
        let i = s.find(of)?;
        Some((i, axis_names(s.id, &s.defs[i]).iter().position(|n| *n == name)?))
    };
    find(of, name).or_else(|| two.and_then(|(o, n, _)| find(o, n)))
}
/// What the components of a vector are called.
pub fn axis_names(schema: &str, d: &ParamDef) -> &'static [&'static str] {
    match (schema, d.id) {
        _ if d.ty.comps() < 2 => &[],
        (_, "crop") | ("window", "softness") => &["left", "right", "top", "bottom"],
        (_, "size" | "region_size") if d.ty == ParamType::Vec2 => &["w", "h"],
        ("node", "qual_hue") | ("beauty", "hue") => &["center", "width", "soft"],
        ("node", "qual_clean") => &["noise", "black", "white", "blur"],
        ("node", "curve_mix") => &["y", "r", "g", "b"],
        ("node", i) if i.starts_with("qual_") => &["low", "high", "soft_low", "soft_high"],
        ("node", "hdr_ranges") => &["black", "dark", "shadow", "falloff"],
        ("node", "hdr_ranges2") => &["light", "high", "specular", "unused"],
        ("node", i) if i.starts_with("hdr_") => &["x", "y", "exposure", "saturation"],
        ("node", i) if i.starts_with("mix_") || i.ends_with("_rgb") => &["r", "g", "b"],
        ("gamut_compress", _) => &["cyan", "magenta", "yellow"],
        _ if d.ty == ParamType::Color => &["r", "g", "b", "a"],
        _ if d.ty == ParamType::Vec4 => &["r", "g", "b", "master"],
        _ if d.ty == ParamType::Vec2 => &["x", "y"],
        _ => &["x", "y", "z"],
    }
}
/// An axis as a parameter of its own, in a table of one: made once for every parameter and axis that somebody looks at.
pub fn axis_schema(s: &ParamSchema, i: usize, c: usize) -> &'static ParamSchema {
    static MADE: std::sync::Mutex<Vec<((usize, usize), &'static ParamSchema)>> = std::sync::Mutex::new(Vec::new());
    let d = &s.defs[i];
    let key = (d as *const ParamDef as usize, c);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = made.iter().find(|x| x.0 == key) {
        return x.1;
    }
    let name = axis_names(s.id, d).get(c).copied().unwrap_or("x");
    let leak = |t: String| -> &'static str { Box::leak(t.into_boxed_str()) };
    let shown = match name {
        "x" | "y" | "z" | "w" | "h" | "r" | "g" | "b" | "a" => name.to_uppercase(),
        n => n.replace('_', " "),
    };
    let def = ParamDef {
        id: leak(format!("{}_{name}", d.id)),
        en: leak(format!("{} {shown}", d.en)),
        zh: leak(format!("{} {shown}", d.zh)),
        ty: ParamType::Float,
        def: [d.def[c], 0.0, 0.0, 0.0],
        choices: &[],
        auto: false,
        ..d.clone()
    };
    let one: &'static ParamSchema = Box::leak(Box::new(ParamSchema { id: s.id, en: s.en, zh: s.zh, category: s.category, defs: Box::leak(vec![def].into_boxed_slice()), flags: s.flags }));
    made.push((key, one));
    one
}

/// The id of a parameter, as one object for all that have it: a timeline holds tens of thousands.
pub(crate) fn name(id: &str) -> Arc<str> {
    use crate::schemas::*;
    static KNOWN: OnceLock<crate::ids::HashMap<&'static str, Arc<str>>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let own = [clip_video(), clip_audio(), track_audio(), node(), window(), layer(), transform_node(), title(), job()];
        let lists = [VIDEO_FX, TRANSITIONS, GENERATORS, AUDIO_FX].into_iter().flatten();
        own.into_iter().chain(lists).flat_map(|s| s.defs).map(|d| (d.id, d.id.into())).collect()
    });
    known.get(id).cloned().unwrap_or_else(|| id.into())
}
/// Sparse set of non-default values, sorted by id. Cheap to clone. Unknown ids survive load/save.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamSet {
    vals: Vec<ParamValue>,
    /// Disabled parameters, sorted: the value is kept, the default is used.
    off: Offs,
    /// Parameters whose value is made by an expression (`links`).
    pub(crate) links: crate::links::Links,
}

/// The parameters of a set that are switched off, sorted (`ParamSet::off`). Hardly any set has one, and every clip has three sets: room for them is
/// made where there is one.
#[derive(Clone, Default)]
struct Offs(Option<Box<Vec<Arc<str>>>>);
impl std::fmt::Debug for Offs {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}
impl Offs {
    fn insert(&mut self, i: usize, id: Arc<str>) {
        self.0.get_or_insert_with(Default::default).insert(i, id)
    }
    fn remove(&mut self, i: usize) {
        if let Some(l) = &mut self.0 {
            l.remove(i);
            if l.is_empty() {
                self.0 = None
            }
        }
    }
    fn retain(&mut self, f: impl FnMut(&Arc<str>) -> bool) {
        if let Some(l) = &mut self.0 {
            l.retain(f);
            if l.is_empty() {
                self.0 = None
            }
        }
    }
}
impl std::ops::Deref for Offs {
    type Target = [Arc<str>];
    fn deref(&self) -> &[Arc<str>] {
        self.0.as_deref().map_or(&[], |l| &l[..])
    }
}
impl PartialEq for Offs {
    fn eq(&self, o: &Offs) -> bool {
        **self == **o
    }
}

impl ParamSet {
    /// No more room than it needs.
    pub(crate) fn fit(&mut self) {
        if self.vals.capacity() > self.vals.len() {
            self.vals.shrink_to_fit()
        }
    }
    pub fn is_empty(&self) -> bool {
        self.vals.is_empty() && self.links.is_none()
    }
    pub fn iter(&self) -> impl Iterator<Item = &ParamValue> {
        self.vals.iter()
    }
    /// What holds a value, to be changed: whoever changes axes gathers them (`ParamValue::gather`).
    pub(crate) fn held(&mut self, id: &str) -> Option<&mut ParamValue> {
        let i = self.pos(id).ok()?;
        Some(&mut self.vals[i])
    }
    /// The same parameters are off, and the same have links.
    pub(crate) fn same_switches(&self, o: &ParamSet) -> bool {
        self.off == o.off && self.links == o.links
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

    /// Puts values that were read right (`load`): `fix` is told the rule, the parameter and what is done, and says whether to do it. Without
    /// a schema only what holds for every parameter is checked.
    pub(crate) fn settle(&mut self, s: Option<&ParamSchema>, fix: &mut dyn FnMut(&'static str, &str, String) -> bool) {
        const MAX_T: Time = Time(i64::MAX / 4);
        use crate::limits::TEXT;
        let mut gone: Vec<Arc<str>> = vec![];
        for p in &mut self.vals {
            let name = p.id.clone();
            let id: &str = &name;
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
            if let Some(a) = p.axes.clone() {
                let most = s.and_then(|s| s.def(id)).map_or(4, |d| d.ty.comps().max(1));
                // an axis too many or too few is none of its own; a time or a number that cannot be is brought where it can
                if (a.len() != most || a.iter().flatten().any(odd)) && fix("param.keys", id, "had axes that are not its own, its keyframes are those of the whole".into()) {
                    p.axes = None;
                    p.keys.iter_mut().for_each(|k| Arc::make_mut(k).iter_mut().for_each(|k| k.gathered = false));
                } else if let Some(d) = s.and_then(|s| s.def(id)) {
                    let out = |k: &Keyframe| !k.v[0].is_finite() || !(d.min..=d.max).contains(&k.v[0]);
                    if a.iter().flatten().any(out) && fix("param.value", id, format!("had keyframes outside its limits ({} to {})", num(d.min), num(d.max))) {
                        p.each_list(|l| l.iter_mut().for_each(|k| k.v[0] = if k.v[0].is_finite() { k.v[0].clamp(d.min, d.max) } else { d.def[0] }))
                    }
                }
            }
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
    /// Keyframes of the whole. Where the axes have their own (`split`) these are all the times of them with the values there, which say nothing about the ways between
    /// them (`Keyframe::gathered`): to change keyframes, `change_keys` and its relatives (`keys.rs`); to ask for a value, `value`, `get`.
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
                self.vals.insert(i, ParamValue { id: name(id), comps: comps as u8, v: init, keys: None, around: Around::STAY, text: None, axes: None });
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
        (p.comps, p.v, p.keys, p.around, p.axes) = (d.ty.comps() as u8, v, None, Around::STAY, None);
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
    /// The keyframes of a parameter that has one list of them, or none. Refused where the axes have their own: those are changed each by itself (`change_keys`,
    /// `put_between`, `map_values`, `map_key_times`), or given up on purpose (`replace_keys`).
    pub fn set_keys(&mut self, s: &ParamSchema, id: &str, keys: Vec<Keyframe>) -> Result<()> {
        self.apply_keys(s, id, keys).map(Applied::log)
    }
    /// All keyframes become these, whatever there was: one list for all axes.
    pub fn replace_keys(&mut self, s: &ParamSchema, id: &str, keys: Vec<Keyframe>) -> Result<()> {
        self.write_keys(s, id, keys).map(Applied::log)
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
        (p.comps, p.v, p.keys, p.around, p.text, p.axes) = (0, [0.0; 4], None, Around::STAY, Some(text.into()), None);
    }
    /// What another set has of a parameter: value, keyframes (those of its axes too), what is outside of them, and whether it is off. (A link names things of its place.)
    pub fn take(&mut self, id: &str, from: &ParamSet) {
        self.unlink(id);
        self.adopt_value(id, from.find(id));
        if from.is_off(id) && let Err(i) = self.off.binary_search_by(|o| (**o).cmp(id)) {
            self.off.insert(i, id.into())
        }
    }
    pub(crate) fn adopt_value(&mut self, id: &str, v: Option<&ParamValue>) {
        self.off.retain(|o| **o != *id);
        match (self.pos(id), v) {
            (Ok(i), Some(v)) => self.vals[i] = ParamValue { id: name(id), ..v.clone() },
            (Err(i), Some(v)) => self.vals.insert(i, ParamValue { id: name(id), ..v.clone() }),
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
            Err(_) => ParamValue { id: name(d.id), comps: d.ty.comps() as u8, v: d.def, keys: None, around: Around::STAY, text: None, axes: None },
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
        if let Some(a) = p.axes.as_mut() {
            // a place: every axis has it
            for (c, l) in Arc::make_mut(a).iter_mut().enumerate() {
                put_key(l, of_axis(&k, c))
            }
            p.gather();
            return Ok(done);
        }
        // an animated parameter has no static value: what is saved is all there is
        (p.comps, p.v) = (d.ty.comps() as u8, [0.0; 4]);
        put_key(Arc::make_mut(p.keys.get_or_insert_with(Default::default)), k);
        Ok(done)
    }
    /// Those axes of a value that are named (`which`), as a key at a time of a parameter whose axes have keyframes of their own.
    fn apply_axes(&mut self, d: &ParamDef, v: [f32; 4], which: [bool; 4], t: Time) -> Result<Applied> {
        let mut done = Applied::default();
        let k = clean_key(d, Keyframe::vec(t, v), &mut done)?;
        if let Ok(i) = self.pos(d.id)
            && let Some(a) = self.vals[i].axes.as_mut()
        {
            for (c, l) in Arc::make_mut(a).iter_mut().enumerate().filter(|(c, _)| which[*c]) {
                put_key(l, of_axis(&k, c))
            }
            self.vals[i].gather()
        }
        Ok(done)
    }
    /// Its axes have keyframes of their own.
    pub fn split(&self, id: &str) -> bool {
        self.find(id).is_some_and(|p| p.axes.is_some())
    }
    /// Keyframes of every axis by itself, where they have their own.
    pub fn axes(&self, id: &str) -> Option<&Arc<Vec<Vec<Keyframe>>>> {
        self.find(id)?.axes.as_ref()
    }
    /// Every axis gets keyframes of its own: those that all of them have now. Nothing about the value changes.
    pub fn separate(&mut self, s: &ParamSchema, id: &str) -> Result<()> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        let n = d.ty.comps();
        ensure!(n > 1, "{id} is one number: it has no axes");
        ensure!(self.link(id).is_none(), "{id} is made by an expression: take that away first");
        let i = self.pos(id).ok().filter(|i| self.vals[*i].keys.as_ref().is_some_and(|k| !k.is_empty())).with_context(|| format!("{id} has no keyframes"))?;
        let p = &mut self.vals[i];
        if p.axes.is_some() {
            return Ok(());
        }
        let keys = p.keys.clone().unwrap_or_default();
        ensure!(!keys.iter().any(|k| k.interp == Interp::Path), "{id} follows a path, which is one curve for all of its axes: keyframe(op=smooth) or an ease of its own first");
        p.axes = Some(Arc::new((0..n).map(|c| keys.iter().map(|k| of_axis(k, c)).collect()).collect()));
        p.gather();
        Ok(())
    }
    /// All axes have one list of keyframes again, at the times of all of them. What each did between two of these times it goes on doing where all did the same
    /// in the same time; where they did not, it goes straight. The answer: between how many it was made straight.
    pub fn unite(&mut self, s: &ParamSchema, id: &str) -> Result<usize> {
        Ok(self.unite_at(s, id)?.len())
    }
    /// The same; behind which of its keyframes it goes straight.
    pub(crate) fn unite_at(&mut self, s: &ParamSchema, id: &str) -> Result<Vec<usize>> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        let i = self.pos(id).ok().filter(|i| self.vals[*i].axes.is_some()).with_context(|| format!("the axes of {id} have no keyframes of their own"))?;
        let p = &mut self.vals[i];
        let (a, mut all) = (p.axes.clone().unwrap_or_default(), p.keys.as_deref().cloned().unwrap_or_default());
        let n = d.ty.comps();
        // keyframes that are off stay where all axes have the same keyframes; else an axis goes on without its own
        let way = |l: &[Keyframe]| l.iter().map(|k| (k.t, k.interp, k.ease.map(f32::to_bits), k.off)).collect::<Vec<_>>();
        let off = a.iter().all(|l| way(l) == way(&a[0]));
        let on = |(c, l): (usize, &Vec<Keyframe>)| match l.first() {
            None => vec![Keyframe::new(all[0].t, p.v[c])],
            Some(first) if !off && l.iter().all(|k| k.off) => vec![Keyframe::new(first.t, first.v[0])],
            _ => l.iter().filter(|k| !k.off || off).copied().collect(),
        };
        let a: Vec<Vec<Keyframe>> = a.iter().enumerate().map(on).collect();
        all.retain(|k| a.iter().flatten().any(|x| x.t == k.t));
        all.iter_mut().for_each(|k| k.off &= off);
        // what bounces or swings and was divided all the same: from which times on it is not what it was
        let mut broken: Vec<(usize, Time)> = vec![];
        // every axis with a key at every time: what is between stays what it was
        let full: Vec<Vec<Keyframe>> = a
            .iter()
            .enumerate()
            .map(|(c, l)| {
                let mut l = l.clone();
                for k in &all {
                    if l.iter().any(|x| x.t == k.t) {
                        continue;
                    }
                    let at = l.partition_point(|x| x.t < k.t);
                    match (at.checked_sub(1).map(|j| l[j]), l.get(at).copied()) {
                        (Some(x), Some(y)) => {
                            // (what bounces or swings cannot be divided)
                            let cut = crate::curves::split(&x, &y, k.t).filter(|(l, r)| {
                                // (a handle that would lie before the cut has no place behind it)
                                let reach = (y.v[0] - x.v[0]).abs() + x.h[0][0].abs() + x.h[1][0].abs();
                                (1..16).map(|i| x.t + Time((y.t - x.t).0 * i / 16)).all(|t| (eval_keys(&[x, y], t, false)[0] - eval_keys(&[*l, *r, y], t, false)[0]).abs() <= reach * 1e-3 + 1e-6)
                            });
                            let whole = cut.is_some() && !x.interp.is_course() && !broken.contains(&(c, x.t));
                            if !whole {
                                broken.extend([(c, x.t), (c, k.t)])
                            }
                            if let Some((x, new)) = cut.filter(|_| whole) {
                                l[at - 1] = x;
                                l.insert(at, new)
                            } else {
                                l.insert(at, Keyframe::vec(k.t, [k.v[c], 0.0, 0.0, 0.0]))
                            }
                        }
                        // before its first and behind its last it stands still
                        _ => {
                            if at > 0 && l[at - 1].interp.is_free() {
                                l[at - 1] = Keyframe { off: l[at - 1].off, interp: Interp::Hold, ..Keyframe::vec(l[at - 1].t, l[at - 1].v) }
                            }
                            l.insert(at, Keyframe { interp: Interp::Hold, ..Keyframe::vec(k.t, [k.v[c], 0.0, 0.0, 0.0]) })
                        }
                    }
                }
                l
            })
            .collect();
        let mut straight = vec![];
        for (j, k) in all.iter_mut().enumerate() {
            k.gathered = false;
            let here: Vec<&Keyframe> = full.iter().map(|l| &l[j]).collect();
            let first = here[0];
            // (where nothing moves any way of it is the same)
            let moves = |c: usize| full[c].get(j + 1).is_some_and(|y| y.v[0] != full[c][j].v[0] || full[c][j].h != [[0.0; 4]; 2] && full[c][j].interp.is_free());
            let lead = (0..n).find(|c| moves(*c)).map_or(first, |c| here[c]);
            let same = |x: &Keyframe| x.interp == lead.interp && x.ease == lead.ease;
            let alike = (0..n).filter(|c| moves(*c)).all(|c| same(here[c])) && !broken.iter().any(|b| b.1 == k.t);
            k.v = std::array::from_fn(|c| here.get(c).map_or(0.0, |x| x.v[0]));
            if alike {
                (k.interp, k.ease) = (lead.interp, lead.ease);
                k.h = [0, 1].map(|e| std::array::from_fn(|c| here.get(c).filter(|x| same(x)).map_or(0.0, |x| x.h[e][0])))
            } else {
                // free curves with the same shares of the time hold all that is linear, eased or free; the others go straight
                if j + 1 < full[0].len() {
                    straight.push(j)
                }
            }
        }
        (p.axes, p.keys, p.v) = (None, Some(Arc::new(all)), [0.0; 4]);
        Ok(straight)
    }
    /// Keyframes of a parameter, or of an axis by its name (`axis_of`) where the axes have their own.
    pub fn keys_of(&self, s: &ParamSchema, id: &str) -> Option<Arc<Vec<Keyframe>>> {
        if let Some(k) = self.keys(id) {
            return Some(k.clone());
        }
        let (i, c) = axis_of(s, id)?;
        self.axes(s.defs[i].id)?.get(c).filter(|l| !l.is_empty()).map(|l| Arc::new(l.clone()))
    }
    /// An axis as a parameter of its own (`axis_schema`), where the axes have their own keyframes.
    pub fn axis(&self, s: &ParamSchema, i: usize, c: usize) -> Option<(ParamSet, &'static ParamSchema)> {
        let p = self.find(s.defs[i].id)?;
        let l = p.axes.as_ref()?.get(c)?;
        let one = axis_schema(s, i, c);
        let d = &one.defs[0];
        let keys = (!l.is_empty()).then(|| Arc::new(l.clone()));
        let v = if keys.is_some() { [0.0; 4] } else { [p.v[c], 0.0, 0.0, 0.0] };
        Some((ParamSet { vals: vec![ParamValue { id: d.id.into(), comps: 1, v, keys, around: p.around, text: None, axes: None }], off: Default::default(), links: Default::default() }, one))
    }
    /// What was done to such a one.
    pub fn put_axis(&mut self, s: &ParamSchema, i: usize, c: usize, one: &ParamSet) -> Result<()> {
        let id = s.defs[i].id;
        let o = one.vals.first();
        ensure!(one.links.is_none() && one.off.is_empty(), "an axis of {id} has keyframes or a number: expressions and what is switched off are of the whole");
        let at = self.pos(id).ok().with_context(|| format!("{id} has no keyframes"))?;
        let p = &mut self.vals[at];
        if let Some(a) = p.axes.as_mut() {
            let l = Arc::make_mut(a);
            l[c] = o.and_then(|o| o.keys.as_deref().cloned()).unwrap_or_default();
            if l[c].is_empty() {
                p.v[c] = o.map_or(s.defs[i].def[c], |o| o.v[0])
            }
            if let Some(o) = o.filter(|o| o.keys.is_some()) {
                p.around = o.around
            }
        }
        p.gather();
        Ok(())
    }
    fn apply_axes_json(&mut self, s: &ParamSchema, d: &ParamDef, axes: &[Value], v: &Value) -> Result<Applied> {
        let n = d.ty.comps();
        ensure!(n > 1 && axes.len() == n, "{}: axes are {n} of them, in order: {{\"keys\": [...]}} or a number each", d.id);
        if let Some((x, _)) = v.as_object().and_then(|o| o.iter().find(|(x, _)| !["axes", "axis_names", "loop", "now"].contains(&x.as_str()))) {
            bail!("{}: axes have axes and loop, not '{x}'", d.id)
        }
        let around = v.get("loop").filter(|l| !l.is_null()).map(parse_around).transpose().with_context(|| d.id.to_string())?.unwrap_or_default();
        let i = s.find(d.id).unwrap_or(0);
        let (mut lists, mut still, mut done) = (vec![], d.def, Applied::default());
        for (c, x) in axes.iter().enumerate() {
            let one = axis_schema(s, i, c);
            let mut p = ParamSet::default();
            // (a number that is its default is a number too)
            let a = p.apply_json(one, one.defs[0].id, x, None)?;
            done.notes.extend(a.notes);
            still[c] = p.get(one, 0, Time::ZERO)[0];
            lists.push(p.keys(one.defs[0].id).map(|k| k.to_vec()).unwrap_or_default())
        }
        let p = self.slot(d.id, n, d.def);
        (p.comps, p.v, p.axes, p.around) = (n as u8, still, Some(Arc::new(lists)), around);
        p.gather();
        if p.axes.is_none() {
            // no axis moves: it is a value
            let v = p.v;
            self.apply(s, d.id, v, None)?;
        }
        Ok(done)
    }
    /// Removing the last key leaves its value as the static value. Returns false when there is no key within tol of t.
    pub fn remove_key(&mut self, id: &str, t: Time, tol: Time) -> bool {
        let Ok(i) = self.pos(id) else { return false };
        let p = &mut self.vals[i];
        if p.axes.is_some() {
            let mut gone = false;
            let mut left = p.v;
            for (c, l) in Arc::make_mut(p.axes.as_mut().expect("looked at")).iter_mut().enumerate() {
                let n = l.iter().enumerate().filter(|(_, k)| (k.t - t).abs() <= tol).min_by_key(|(_, k)| (k.t - t).abs()).map(|(n, _)| n);
                if let Some(n) = n {
                    let k = l.remove(n);
                    gone = true;
                    if l.is_empty() {
                        left[c] = k.v[0]
                    }
                }
            }
            p.v = left;
            p.gather();
            return gone;
        }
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
    /// Sorts, clamps and dedups. An empty list clears animation (static value = default). Refused where the axes have keyframes of their own (`set_keys`).
    pub fn apply_keys(&mut self, s: &ParamSchema, id: &str, keys: Vec<Keyframe>) -> Result<Applied> {
        ensure!(!self.split(id), "the axes of {id} have keyframes of their own, which one list would replace");
        self.write_keys(s, id, keys)
    }
    fn write_keys(&mut self, s: &ParamSchema, id: &str, mut keys: Vec<Keyframe>) -> Result<Applied> {
        let d = s.def(id).with_context(|| format!("unknown parameter '{id}' in {}", s.id))?;
        ensure!(d.ty != ParamType::Str, "{id} cannot be animated");
        let mut done = Applied::default();
        if keys.is_empty() {
            self.reset(id);
            return Ok(done);
        }
        clean_keys(d, &mut keys, &mut done)?;
        let p = self.slot(id, d.ty.comps(), d.def);
        (p.comps, p.v, p.keys, p.axes) = (d.ty.comps() as u8, [0.0; 4], Some(Arc::new(keys)), None);
        Ok(done)
    }
    pub fn clear_keys(&mut self, s: &ParamSchema, id: &str, keep_value_at: Time) {
        let Some(i) = s.find(id) else { return };
        let (v, n, def) = (self.get(s, i, keep_value_at), s.defs[i].ty.comps(), s.defs[i].def);
        if let Ok(p) = self.pos(id) {
            if v[..n] == def[..n] && !self.is_off(id) && !s.defs[i].auto {
                self.vals.remove(p);
                return;
            }
            (self.vals[p].keys, self.vals[p].around, self.vals[p].axes) = (None, Around::STAY, None);
            self.vals[p].v = std::array::from_fn(|c| if c < n { v[c] } else { 0.0 });
        }
    }
    /// Every value of a parameter through `f`: its keys, disabled ones too, else the one that it has (its default, if none is set; asked at `at`).
    /// True: one of them is beyond the limits and was put on the nearest. Where the axes have keyframes of their own every axis keeps its own; where `f` makes one
    /// axis of the others as well they get one list first, which does what they did (`unite_close`).
    pub fn map_values(&mut self, s: &ParamSchema, id: &str, at: Time, f: &dyn Fn(Time, [f32; 4]) -> [f32; 4]) -> bool {
        let Some(d) = s.def(id).filter(|d| d.ty.comps() > 0) else { return false };
        let n = d.ty.comps();
        if self.split(id) && self.mixes(id, n, f) && let Err(e) = self.unite_close(s, id) {
            logd!("params", "{id}: {e:#}")
        }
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
            Ok(i) if self.vals[i].axes.is_some() => {
                // every axis by itself, where the others are at that time
                let was = self.vals[i].clone();
                let p = &mut self.vals[i];
                let whole = |t: Time, c: usize, x: f32| {
                    let mut v = was.at(t, false);
                    v[c] = x;
                    v
                };
                if let Some(a) = p.axes.as_mut() {
                    for (c, l) in Arc::make_mut(a).iter_mut().enumerate() {
                        let old = l.clone();
                        let raw = |t: Time, x: f32, h: f32| {
                            let d = f(t, whole(t, c, x + h))[c] - f(t, whole(t, c, x))[c];
                            if d.is_finite() { d } else { 0.0 }
                        };
                        for (j, k) in l.iter_mut().enumerate() {
                            k.v[0] = to(k.t, whole(k.t, c, k.v[0]))[c];
                            if matches!(k.interp, Interp::Spline | Interp::Path) {
                                let end = old[j + 1..].iter().find(|y| !y.off).unwrap_or(&old[j]);
                                (k.h[0][0], k.h[1][0]) = (raw(old[j].t, old[j].v[0], old[j].h[0][0]), raw(end.t, end.v[0], old[j].h[1][0]))
                            }
                        }
                        if l.is_empty() {
                            p.v[c] = to(at, whole(at, c, was.v[c]))[c]
                        }
                    }
                }
                p.gather()
            }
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
    /// The time of every keyframe.
    pub fn each_key_time(&self, f: &mut dyn FnMut(Time)) {
        for p in &self.vals {
            p.keys.iter().flat_map(|k| k.iter()).for_each(|k| f(k.t));
            p.axes.iter().flat_map(|a| a.iter()).flatten().for_each(|k| f(k.t));
        }
    }
    /// t' = origin + (t - origin) * factor + shift for every key (retime, paste).
    pub fn map_key_times(&mut self, f: impl Fn(Time) -> Time) {
        for p in self.vals.iter_mut().filter(|p| p.keys.is_some()) {
            p.each_list(|l| l.iter_mut().for_each(|x| x.t = f(x.t)))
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
            if p.keys.is_some() {
                p.each_list(|l| *l = retime(l, &f, mirror, discrete));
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
            let t = v.as_str().with_context(|| format!("{id}: expected a string"))?;
            let t = match t.is_empty() || d.choices.is_empty() {
                true => t,
                false => crate::plugins::choice(d, t).with_context(|| format!("{id}: '{t}' is not one of {}", d.choices.join("|")))?,
            };
            self.set_text(id, t);
            return Ok(Applied::default());
        }
        if let Some(axes) = v.get("axes").and_then(Value::as_array) {
            return self.apply_axes_json(s, d, axes, v);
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
            // (all of them are given: those of the axes go, as it was asked)
            let done = next.write_keys(s, id, keys)?;
            next.set_around(s, id, around)?;
            *self = next;
            return Ok(done);
        }
        // of a parameter whose axes have keyframes of their own only those get one that are named
        if let (Some(t), Some(a), true) = (key_time, v.as_array(), self.split(id)) {
            let cur = self.get(s, s.find(id).unwrap_or(0), t);
            let which = std::array::from_fn(|c| a.get(c).is_some_and(|x| !x.is_null()));
            let all = Value::Array((0..d.ty.comps()).map(|c| a.get(c).filter(|x| !x.is_null()).cloned().unwrap_or_else(|| num(cur[c]))).collect());
            return self.apply_axes(d, parse_value(d, &all)?, which, t);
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
                let mut o = match &p.axes {
                    Some(a) => axes_view(s, d, a, p),
                    None => keys_view(d, k, p.around),
                };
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
/// Axes that have keyframes of their own: by name, each its keyframes or the number that it stands at.
fn axes_view(s: &ParamSchema, d: &ParamDef, a: &[Vec<Keyframe>], p: &ParamValue) -> Value {
    let i = s.find(d.id).unwrap_or(0);
    let of = |(c, l): (usize, &Vec<Keyframe>)| match l.is_empty() {
        true => num(p.v[c]),
        false => keys_view(&axis_schema(s, i, c).defs[0], l, Around::STAY),
    };
    let mut o = json!({"axes": a.iter().enumerate().map(of).collect::<Vec<Value>>(), "axis_names": axis_names(s.id, d)});
    if !p.around.stays() {
        o["loop"] = json!(p.around)
    }
    o
}
/// Keyframes as a value is given and shown: everything that they are.
pub fn keys_view(d: &ParamDef, k: &[Keyframe], around: Around) -> Value {
    debug_assert!(!k.iter().any(|k| k.gathered), "{}: its axes have keyframes of their own (ParamSet::to_view shows them)", d.id);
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
    pub(crate) fn log(self) {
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
/// In order of their times, each as it is kept; of two at one time the later one.
pub(crate) fn clean_keys(d: &ParamDef, keys: &mut Vec<Keyframe>, done: &mut Applied) -> Result<()> {
    for k in keys.iter_mut() {
        *k = clean_key(d, *k, done)?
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
    Ok(())
}
/// Clamped, unused components zero, no easing without a bezier: exactly what the file format keeps.
fn clean_key(d: &ParamDef, mut k: Keyframe, done: &mut Applied) -> Result<Keyframe> {
    ensure!(!k.gathered, "{}: a look at the keyframes of its axes was about to be stored as a keyframe", d.id);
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
        ParamType::Str if !d.choices.is_empty() => format!("one of {}", d.choices.join("|")),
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
    // (a shape of pixels is said as a ratio, "4:3", and is set so)
    if d.id == "pixel_aspect" && !t.starts_with(|c: char| c == '+' || c == '-') && (t.contains([':', '/']) || t.starts_with(char::is_alphabetic)) {
        return crate::pixels::parse(&t).map(|(a, b)| (a as f64 / b as f64) as f32);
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
        self.links_without_values(|id, _| alone.push(id.to_string()));
        // (a writer believes the number: none closes the object at once)
        let mut m = s.serialize_map(Some(self.vals.len() + alone.len()))?;
        for p in &self.vals {
            if let Some(l) = self.link(&p.id) {
                #[derive(Serialize)]
                struct Linked<'a> {
                    link: &'a str,
                    #[serde(skip_serializing_if = "Option::is_none")]
                    now: Option<&'a str>,
                    #[serde(skip_serializing_if = "Option::is_none")]
                    v: Option<ValueSer<'a>>,
                    #[serde(skip_serializing_if = "Option::is_none")]
                    off: Option<ValueSer<'a>>,
                }
                let off = self.is_off(&p.id);
                // (what versions before 8 read in `link`, and the expression of now beside it: `older_numbers`)
                let (link, now) = crate::older_numbers::file_form(self, &p.id, l);
                m.serialize_entry(&*p.id, &Linked { link: &link, now, v: (!off).then_some(ValueSer(p)), off: off.then_some(ValueSer(p)) })?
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
        for id in &alone {
            let Some(l) = self.link(id) else { continue };
            match crate::older_numbers::file_form(self, id, l) {
                (link, Some(now)) => m.serialize_entry(id, &json!({"link": &*link, "now": now}))?,
                (link, None) => m.serialize_entry(id, &json!({"link": &*link}))?,
            }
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
            /// Of every axis: its keyframes, or the number that it stands at (`k` is what earlier versions read).
            #[serde(skip_serializing_if = "Vec::is_empty")]
            axes: Vec<Value>,
            #[serde(rename = "loop", skip_serializing_if = "Around::stays")]
            around: Around,
        }
        if let Some(t) = &p.text {
            s.serialize_str(t)
        } else if let Some(k) = p.keys.as_ref().filter(|k| !k.is_empty()) {
            let axis = |(c, l): (usize, &Vec<Keyframe>)| if l.is_empty() { num(p.v[c]) } else { serde_json::to_value(KeysSer(l, 1)).unwrap_or_default() };
            let axes = p.axes.iter().flat_map(|a| a.iter().enumerate().map(axis)).collect();
            K { k: KeysSer(k, n), axes, around: p.around }.serialize(s)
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
/// Keyframes of every axis, or the number that it stands at. None: not understood.
fn read_axes(v: &Value, n: usize) -> Option<(Vec<Vec<Keyframe>>, [f32; 4])> {
    let a = v.as_array().filter(|a| a.len() == n && n > 1)?;
    let (mut lists, mut still) = (vec![], [0.0f32; 4]);
    for (c, x) in a.iter().enumerate() {
        let mut l = vec![];
        match x {
            Value::Number(f) => still[c] = number(f.as_f64()?) as f32,
            Value::Array(ks) => {
                for k in ks {
                    let (k, 1, true) = read_key(k.as_array()?)? else { return None };
                    l.push(k)
                }
            }
            _ => return None,
        }
        l.is_sorted_by(|a, b| a.t < b.t).then_some(())?;
        lists.push(l)
    }
    Some((lists, still))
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
                        Ok(Id(name(x)))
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
                        Raw::Other(v) => v.get("link").and_then(Value::as_str).map(|l| (l.to_string(), v.get("now").and_then(Value::as_str).map(str::to_string), v.get("v").map(Raw::of), v.get("off").is_some())),
                        _ => None,
                    };
                    if let Some((text, now, own, disabled)) = link {
                        s.keep_said(&id, crate::older_numbers::read_form(&id, &text, now.as_deref()));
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
                    let mut p = ParamValue { id: id.clone(), comps: 1, v: [0.0; 4], keys: None, around: Around::STAY, text: None, axes: None };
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
                            if let Some(a) = v.get("axes") {
                                match read_axes(a, p.comps as usize) {
                                    Some((lists, still)) => (p.axes, p.v) = (Some(Arc::new(lists)), still),
                                    None => strange_at(&id, Why::Form),
                                }
                                p.gather();
                                if p.keys.is_none() {
                                    strange_at(&id, Why::Form);
                                }
                            }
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
