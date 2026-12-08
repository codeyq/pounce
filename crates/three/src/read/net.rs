//! Networks of nodes that compute what a surface is made of: MaterialX Specification v1.38 (Standard Source Nodes: Procedural Nodes; Standard Operator Nodes: Math, Adjustment,
//! Compositing, Conditional and Channel Nodes) and its Supplemental Notes v1.38. Read off a file as a tree (`usd`), and asked for its value at a place of a surface. What is the
//! same everywhere is a value; what is not becomes a picture that is made of it when it is drawn (`Source::Made`).
use super::Tex;

/// Nodes of one network, and how deep they lie: a network that is used twice is there twice.
pub const NODES: usize = 4096;
pub const DEEP: usize = 48;
/// Inputs of one node.
const MOST: usize = 11;

/// A value of one to four numbers. A single number is in all four places, so that it goes with each number of another one ("a float value that will be applied to each
/// channel separately").
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Val(pub [f64; 4], pub u8);
impl Val {
    pub fn one(x: f64) -> Val {
        Val([x; 4], 1)
    }
    pub fn of(v: &[f64]) -> Val {
        match v {
            [] => Val::one(0.0),
            [x] => Val::one(*x),
            v => Val(std::array::from_fn(|i| v.get(i).copied().unwrap_or(if i == 3 { 1.0 } else { 0.0 })), v.len().min(4) as u8),
        }
    }
    pub fn list(&self) -> Vec<f64> {
        self.0[..self.1.clamp(1, 4) as usize].to_vec()
    }
    fn map(self, f: impl Fn(f64) -> f64) -> Val {
        Val(self.0.map(f), self.1)
    }
    fn with(self, o: Val, f: impl Fn(f64, f64) -> f64) -> Val {
        Val(std::array::from_fn(|i| f(self.0[i], o.0[i])), self.1.max(o.1))
    }
    fn dot(self, o: Val) -> f64 {
        (0..self.1.max(o.1) as usize).map(|i| self.0[i] * o.0[i]).sum()
    }
    fn toward(self, o: Val, k: Val) -> Val {
        Val(std::array::from_fn(|i| self.0[i] + (o.0[i] - self.0[i]) * k.0[i]), self.1.max(o.1))
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Net {
    Value(Val),
    /// A picture: how it lies, whether its numbers are codes of sRGB that are light, and how many of its numbers are taken.
    Picture { tex: Tex, light: bool, wide: u8 },
    /// Where on the surface: u and v, v upwards.
    Place,
    /// Numbers of a value, by their places.
    Take(Box<Net>, Vec<u8>),
    /// A node by its name (`KNOWN`), what comes in in the order of its inputs, and how many numbers come out.
    Node(&'static str, Vec<Net>, u8),
}
/// What stands at an input that is not given.
#[derive(Copy, Clone, Debug)]
pub enum Def {
    N(f64),
    V([f64; 3]),
    Place,
}
use Def::{N, V};
/// "the ACEScg (ap1) luma coefficients [0.2722287, 0.6740818, 0.0536895] will be used" (Adjustment Nodes, luminance)
const LUMA: Def = V([0.2722287, 0.6740818, 0.0536895]);
const PLACE: (&str, Def) = ("texcoord", Def::Place);
const IN: &[(&str, Def)] = &[("in", N(0.0))];
const ONE_TWO: &[(&str, Def)] = &[("in1", N(0.0)), ("in2", N(0.0))];
const BY: &[(&str, Def)] = &[("in1", N(0.0)), ("in2", N(1.0))];
const BLEND: &[(&str, Def)] = &[("fg", N(0.0)), ("bg", N(0.0)), ("mix", N(1.0))];
const IF: &[(&str, Def)] = &[("value1", N(1.0)), ("value2", N(0.0)), ("in1", N(0.0)), ("in2", N(0.0))];
const COMBINE: &[(&str, Def)] = &[("in1", N(0.0)), ("in2", N(0.0)), ("in3", N(0.0)), ("in4", N(0.0))];
/// The nodes that are known, their inputs and what stands where none is given, as the two documents say it (invert: MaterialX Specification v1.39, Math Nodes).
pub const KNOWN: &[(&str, &[(&str, Def)])] = &[
    ("ramplr", &[("valuel", N(0.0)), ("valuer", N(0.0)), PLACE]),
    ("ramptb", &[("valuet", N(0.0)), ("valueb", N(0.0)), PLACE]),
    ("ramp4", &[("valuetl", N(0.0)), ("valuetr", N(0.0)), ("valuebl", N(0.0)), ("valuebr", N(0.0)), PLACE]),
    ("splitlr", &[("valuel", N(0.0)), ("valuer", N(0.0)), ("center", N(0.5)), PLACE]),
    ("splittb", &[("valuet", N(0.0)), ("valueb", N(0.0)), ("center", N(0.5)), PLACE]),
    ("place2d", &[PLACE, ("pivot", N(0.0)), ("scale", N(1.0)), ("rotate", N(0.0)), ("offset", N(0.0))]),
    ("add", ONE_TWO),
    ("subtract", ONE_TWO),
    ("multiply", BY),
    ("divide", BY),
    ("modulo", BY),
    ("invert", &[("in", N(0.0)), ("amount", N(1.0))]),
    ("absval", IN),
    ("sign", IN),
    ("floor", IN),
    ("ceil", IN),
    ("round", IN),
    ("power", BY),
    ("safepower", BY),
    ("sin", IN),
    ("cos", IN),
    ("tan", IN),
    ("asin", IN),
    ("acos", IN),
    ("atan2", &[("iny", N(0.0)), ("inx", N(1.0))]),
    ("sqrt", IN),
    ("ln", &[("in", N(1.0))]),
    ("exp", IN),
    ("clamp", &[("in", N(0.0)), ("low", N(0.0)), ("high", N(1.0))]),
    ("min", ONE_TWO),
    ("max", ONE_TWO),
    ("normalize", IN),
    ("magnitude", IN),
    ("dotproduct", ONE_TWO),
    ("crossproduct", ONE_TWO),
    ("rotate2d", &[("in", N(0.0)), ("amount", N(0.0))]),
    ("remap", &[("in", N(0.0)), ("inlow", N(0.0)), ("inhigh", N(1.0)), ("outlow", N(0.0)), ("outhigh", N(1.0))]),
    ("range", &[("in", N(0.0)), ("inlow", N(0.0)), ("inhigh", N(1.0)), ("gamma", N(1.0)), ("outlow", N(0.0)), ("outhigh", N(1.0)), ("doclamp", N(0.0))]),
    ("smoothstep", &[("in", N(0.0)), ("low", N(0.0)), ("high", N(1.0))]),
    ("contrast", &[("in", N(0.0)), ("amount", N(1.0)), ("pivot", N(0.5))]),
    ("luminance", &[("in", N(0.0)), ("lumacoeffs", LUMA)]),
    ("saturate", &[("in", N(0.0)), ("amount", N(1.0)), ("lumacoeffs", LUMA)]),
    ("rgbtohsv", IN),
    ("hsvtorgb", IN),
    ("hsvadjust", &[("in", N(0.0)), ("amount", V([0.0, 1.0, 1.0]))]),
    ("premult", IN),
    ("unpremult", IN),
    ("plus", BLEND),
    ("minus", BLEND),
    ("difference", BLEND),
    ("burn", BLEND),
    ("dodge", BLEND),
    ("screen", BLEND),
    ("overlay", BLEND),
    ("disjointover", BLEND),
    ("in", BLEND),
    ("mask", BLEND),
    ("matte", BLEND),
    ("out", BLEND),
    ("over", BLEND),
    ("inside", &[("in", N(0.0)), ("mask", N(1.0))]),
    ("outside", &[("in", N(0.0)), ("mask", N(0.0))]),
    ("mix", &[("fg", N(0.0)), ("bg", N(0.0)), ("mix", N(0.0))]),
    ("ifgreater", IF),
    ("ifgreatereq", IF),
    ("ifequal", &[("value1", N(0.0)), ("value2", N(0.0)), ("in1", N(0.0)), ("in2", N(0.0))]),
    ("switch", &[("which", N(0.0)), ("in1", N(0.0)), ("in2", N(0.0)), ("in3", N(0.0)), ("in4", N(0.0)), ("in5", N(0.0)), ("in6", N(0.0)), ("in7", N(0.0)), ("in8", N(0.0)), ("in9", N(0.0)), ("in10", N(0.0))]),
    ("convert", IN),
    ("combine2", COMBINE),
    ("combine3", COMBINE),
    ("combine4", COMBINE),
];
/// The node of a nodedef ("ND_multiply_color3FA"), and how many numbers come out of it: its name is the first word, its output the last one that is a type.
pub fn node(id: &str) -> Option<(&'static str, &'static [(&'static str, Def)], u8)> {
    let mut words = id.strip_prefix("ND_")?.split('_');
    let name = words.next()?;
    let k = KNOWN.iter().find(|k| k.0 == name)?;
    let wide = words.filter_map(|w| [("color3", 3), ("color4", 4), ("vector2", 2), ("vector3", 3), ("vector4", 4), ("float", 1), ("integer", 1), ("boolean", 1)].iter().find(|t| w.starts_with(t.0))).next_back().map_or(1, |t| t.1);
    Some((k.0, k.1, wide))
}
impl Def {
    pub fn net(self) -> Net {
        match self {
            N(x) => Net::Value(Val::one(x)),
            V(v) => Net::Value(Val::of(&v)),
            Def::Place => Net::Place,
        }
    }
}
impl Net {
    /// A node of what comes in: a value where all of it is one.
    pub fn made(name: &'static str, of: Vec<Net>, wide: u8) -> Net {
        let n = Net::Node(name, of, wide);
        n.settled()
    }
    pub fn take(of: Net, places: Vec<u8>) -> Net {
        Net::Take(Box::new(of), places).settled()
    }
    fn settled(self) -> Net {
        let same = match &self {
            Net::Node(_, of, _) => of.iter().all(|n| matches!(n, Net::Value(_))),
            Net::Take(of, _) => matches!(**of, Net::Value(_)),
            _ => false,
        };
        if same { Net::Value(self.at([0.0; 2], &|_, _, _| [0.0; 4])) } else { self }
    }
    /// Every picture of it.
    pub fn pictures<'a>(&'a self, f: &mut dyn FnMut(&'a Tex, bool)) {
        match self {
            Net::Picture { tex, light, .. } => f(tex, *light),
            Net::Take(n, _) => n.pictures(f),
            Net::Node(_, of, _) => of.iter().for_each(|n| n.pictures(f)),
            _ => {}
        }
    }
    /// It asks where on the surface it is.
    pub fn placed(&self) -> bool {
        match self {
            Net::Place => true,
            Net::Take(n, _) => n.placed(),
            Net::Node(_, of, _) => of.iter().any(Net::placed),
            _ => false,
        }
    }
    /// The pictures of it lie otherwise.
    pub fn lay(&mut self, f: &dyn Fn(&mut Tex)) {
        match self {
            Net::Picture { tex, .. } => f(tex),
            Net::Take(n, _) => n.lay(f),
            Net::Node(_, of, _) => of.iter_mut().for_each(|n| n.lay(f)),
            _ => {}
        }
    }
    /// Its value at a place of the surface (u, and v upwards); `sample`: what a picture is there.
    pub fn at(&self, uv: [f64; 2], sample: &dyn Fn(&Tex, bool, [f64; 2]) -> [f64; 4]) -> Val {
        match self {
            Net::Value(v) => *v,
            Net::Place => Val([uv[0], uv[1], 0.0, 1.0], 2),
            Net::Picture { tex, light, wide } => {
                let c = sample(tex, *light, uv);
                match tex.channel {
                    0 if *wide == 1 => Val::one(c[0]),
                    0 => Val(c, *wide),
                    k => Val::one(c[(k as usize - 1).min(3)]),
                }
            }
            Net::Take(n, places) => {
                let v = n.at(uv, sample);
                Val::of(&places.iter().map(|i| v.0[(*i as usize).min(3)]).collect::<Vec<_>>())
            }
            Net::Node(name, of, wide) => {
                // (asked for every point of a picture)
                let mut v = [Val::one(0.0); MOST];
                of.iter().zip(&mut v).for_each(|(n, v)| *v = n.at(uv, sample));
                let mut o = compute(name, &v[..of.len().min(MOST)], *wide);
                // (what cannot be computed is nothing)
                o.0.iter_mut().filter(|x| !x.is_finite()).for_each(|x| *x = 0.0);
                o
            }
        }
    }
}
/// What a node makes of what comes in.
fn compute(name: &str, v: &[Val], wide: u8) -> Val {
    let a = |i: usize| v.get(i).copied().unwrap_or(Val::one(0.0));
    let n = |i: usize| a(i).0[0];
    let between = |x: f64| x.clamp(0.0, 1.0);
    match name {
        // ------------------------------------------------ Procedural Nodes
        "ramplr" => a(0).toward(a(1), Val::one(between(a(2).0[0]))),
        "ramptb" => a(1).toward(a(0), Val::one(between(a(2).0[1]))),
        "ramp4" => {
            let (x, y) = (Val::one(between(a(4).0[0])), Val::one(between(a(4).0[1])));
            a(2).toward(a(3), x).toward(a(0).toward(a(1), x), y)
        }
        "splitlr" => if a(3).0[0] < n(2) { a(0) } else { a(1) },
        "splittb" => if a(3).0[1] > n(2) { a(0) } else { a(1) },
        // ------------------------------------------------ Math Nodes
        // "this is subtracted from u,v before applying scale/rotate, then added back after"; "divide the u,v coord … by this"; "subtract this amount from the scaled/rotated …"
        "place2d" => {
            let (p, k, o) = (a(1), a(2), a(4));
            let (sn, cs) = n(3).to_radians().sin_cos();
            let (x, y) = ((a(0).0[0] - p.0[0]) / k.0[0], (a(0).0[1] - p.0[1]) / k.0[1]);
            Val([x * cs - y * sn + p.0[0] - o.0[0], x * sn + y * cs + p.0[1] - o.0[1], 0.0, 1.0], 2)
        }
        "rotate2d" => {
            let (sn, cs) = n(1).to_radians().sin_cos();
            let (x, y) = (a(0).0[0], a(0).0[1]);
            Val([x * cs - y * sn, x * sn + y * cs, 0.0, 1.0], 2)
        }
        "add" => a(0).with(a(1), |x, y| x + y),
        "subtract" => a(0).with(a(1), |x, y| x - y),
        "multiply" | "inside" => a(0).with(a(1), |x, y| x * y),
        "outside" => a(0).with(a(1), |x, y| x * (1.0 - y)),
        "divide" => a(0).with(a(1), |x, y| x / y),
        "modulo" => a(0).with(a(1), |x, y| x - y * (x / y).floor()),
        "invert" => a(0).with(a(1), |x, y| y - x),
        "absval" => a(0).map(f64::abs),
        "sign" => a(0).map(|x| if x == 0.0 { 0.0 } else { x.signum() }),
        "floor" => a(0).map(f64::floor),
        "ceil" => a(0).map(f64::ceil),
        "round" => a(0).map(|x| (x + 0.5).floor()),
        "power" => a(0).with(a(1), f64::powf),
        "safepower" => a(0).with(a(1), |x, y| if x == 0.0 { 0.0f64.powf(y) } else { x.signum() * x.abs().powf(y) }),
        "sin" => a(0).map(f64::sin),
        "cos" => a(0).map(f64::cos),
        "tan" => a(0).map(f64::tan),
        "asin" => a(0).map(f64::asin),
        "acos" => a(0).map(f64::acos),
        "atan2" => a(0).with(a(1), f64::atan2),
        "sqrt" => a(0).map(f64::sqrt),
        "ln" => a(0).map(f64::ln),
        "exp" => a(0).map(f64::exp),
        "clamp" => Val(std::array::from_fn(|i| a(0).0[i].min(a(2).0[i]).max(a(1).0[i])), a(0).1),
        "min" => a(0).with(a(1), f64::min),
        "max" => a(0).with(a(1), f64::max),
        "normalize" => {
            let l = a(0).dot(a(0)).sqrt();
            a(0).map(|x| x / l)
        }
        "magnitude" => Val::one(a(0).dot(a(0)).sqrt()),
        "dotproduct" => Val::one(a(0).dot(a(1))),
        "crossproduct" => {
            let (p, q) = (a(0).0, a(1).0);
            Val::of(&[p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]])
        }
        // ------------------------------------------------ Adjustment Nodes
        "remap" => Val(std::array::from_fn(|i| a(3).0[i] + (a(0).0[i] - a(1).0[i]) / (a(2).0[i] - a(1).0[i]) * (a(4).0[i] - a(3).0[i])), a(0).1),
        "range" => Val(
            std::array::from_fn(|i| {
                let (lo, hi) = (a(4).0[i], a(5).0[i]);
                let x = (a(0).0[i] - a(1).0[i]) / (a(2).0[i] - a(1).0[i]);
                // (an inverse exponent, of what lies below too)
                let g = a(3).0[i];
                let x = if g == 1.0 { x } else { x.signum() * x.abs().powf(1.0 / g) };
                let y = lo + x * (hi - lo);
                if n(6) != 0.0 { y.max(lo.min(hi)).min(lo.max(hi)) } else { y }
            }),
            a(0).1,
        ),
        "smoothstep" => Val(
            std::array::from_fn(|i| {
                let t = between((a(0).0[i] - a(1).0[i]) / (a(2).0[i] - a(1).0[i]));
                t * t * (3.0 - 2.0 * t)
            }),
            a(0).1,
        ),
        "contrast" => Val(std::array::from_fn(|i| (a(0).0[i] - a(2).0[i]) * a(1).0[i] + a(2).0[i]), a(0).1),
        "luminance" => grey(a(0), a(1)),
        "saturate" => colours(a(0), grey(a(0), a(2)).toward(a(0), a(1))),
        "rgbtohsv" => colours(a(0), hsv(a(0))),
        "hsvtorgb" => colours(a(0), rgb(a(0))),
        "hsvadjust" => {
            let (h, k) = (hsv(a(0)).0, a(1).0);
            colours(a(0), rgb(Val([h[0] + k[0], h[1] * k[1], h[2] * k[2], 1.0], 3)))
        }
        // ------------------------------------------------ Compositing Nodes
        "premult" => colours(a(0), a(0).map(|x| x * a(0).0[3])),
        "unpremult" => if a(0).0[3] == 0.0 { a(0) } else { colours(a(0), a(0).map(|x| x / a(0).0[3])) },
        "plus" | "minus" | "difference" | "burn" | "dodge" | "screen" | "overlay" => {
            let f: fn(f64, f64) -> f64 = match name {
                "plus" => |f, b| b + f,
                "minus" => |f, b| b - f,
                "difference" => |f, b| (b - f).abs(),
                // (where they divide by nothing: the end of their range)
                "burn" => |f, b| if f == 0.0 { 0.0 } else { 1.0 - (1.0 - b) / f },
                "dodge" => |f, b| if f == 1.0 { 0.0 } else { b / (1.0 - f) },
                "screen" => |f, b| 1.0 - (1.0 - f) * (1.0 - b),
                _ => |f, b| if f < 0.5 { 2.0 * f * b } else { 1.0 - (1.0 - f) * (1.0 - b) },
            };
            a(1).toward(a(0).with(a(1), f), Val::one(n(2)))
        }
        "disjointover" | "in" | "mask" | "matte" | "out" | "over" => {
            let (fa, ba) = (a(0).0[3], a(1).0[3]);
            let f = |c: usize| {
                let (x, y) = (a(0).0[c], a(1).0[c]);
                match name {
                    "disjointover" if c == 3 => (fa + ba).min(1.0),
                    "disjointover" if fa + ba <= 1.0 => x + y,
                    "disjointover" => x + y * (1.0 - fa) / ba,
                    "in" => x * ba,
                    "mask" => y * fa,
                    "matte" if c == 3 => fa + ba * (1.0 - fa),
                    "matte" => x * fa + y * (1.0 - fa),
                    "out" => x * (1.0 - ba),
                    _ => x + y * (1.0 - fa),
                }
            };
            a(1).toward(Val(std::array::from_fn(f), 4), Val::one(n(2)))
        }
        "mix" => a(1).toward(a(0), a(2)),
        // ------------------------------------------------ Conditional Nodes
        "ifgreater" => if n(0) > n(1) { a(2) } else { a(3) },
        "ifgreatereq" => if n(0) >= n(1) { a(2) } else { a(3) },
        "ifequal" => if n(0) == n(1) { a(2) } else { a(3) },
        "switch" => a(1 + n(0).floor().clamp(0.0, 9.0) as usize),
        // ------------------------------------------------ Channel Nodes
        "convert" => {
            let x = a(0);
            match (x.1, wide) {
                (_, 1) => Val::one(x.0[0]),
                (1, w) => Val([x.0[0]; 4], w),
                // ("set output alpha to 1.0", "append an additional channel with value 1.0")
                (have, w) => Val(std::array::from_fn(|i| if i < have as usize { x.0[i] } else { 1.0 }), w),
            }
        }
        "combine2" | "combine3" | "combine4" => {
            let all: Vec<f64> = v.iter().take(name.as_bytes()[7] as usize - b'0' as usize).flat_map(|x| x.list()).collect();
            Val::of(&all[..all.len().min(wide.max(1) as usize)])
        }
        _ => Val::one(0.0),
    }
}
/// The colours of one with the coverage of the other ("the alpha channel is left unchanged if present").
fn colours(of: Val, c: Val) -> Val {
    Val([c.0[0], c.0[1], c.0[2], of.0[3]], of.1.max(3))
}
fn grey(c: Val, k: Val) -> Val {
    let y = (0..3).map(|i| c.0[i] * k.0[i]).sum();
    colours(c, Val([y; 4], 3))
}
/// Hue, saturation and value, hue and saturation from 0 to 1.
fn hsv(c: Val) -> Val {
    let [r, g, b, _] = c.0;
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    Val([h / 6.0, if hi == 0.0 { 0.0 } else { d / hi }, hi, c.0[3]], c.1.max(3))
}
fn rgb(c: Val) -> Val {
    let (h, s, v) = (c.0[0].rem_euclid(1.0) * 6.0, c.0[1], c.0[2]);
    let f = |k: f64| {
        let x = (k + h).rem_euclid(6.0);
        v - v * s * x.min(4.0 - x).clamp(0.0, 1.0)
    };
    Val([f(5.0), f(3.0), f(1.0), c.0[3]], c.1.max(3))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn val(id: &str, of: &[&[f64]]) -> Vec<f64> {
        let (name, inputs, wide) = node(id).unwrap_or_else(|| panic!("{id}"));
        let of = (0..inputs.len()).map(|i| of.get(i).filter(|v| !v.is_empty()).map_or_else(|| inputs[i].1.net(), |v| Net::Value(Val::of(v)))).collect();
        match Net::made(name, of, wide) {
            Net::Value(v) => v.list(),
            n => panic!("{id} is no value: {n:?}"),
        }
    }
    fn near(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }
    /// Every node of `KNOWN` by a formula of its own that is written out here, as the specification says it.
    #[test]
    fn every_node_computes_what_its_specification_says() {
        let c: &[f64] = &[0.2, 0.5, 0.9];
        let d: &[f64] = &[0.4, 0.25, 0.1];
        let k = |f: &dyn Fn(f64, f64) -> f64| c.iter().zip(d).map(|(x, y)| f(*x, *y)).collect::<Vec<_>>();
        let each = |f: &dyn Fn(f64) -> f64| c.iter().map(|x| f(*x)).collect::<Vec<_>>();
        let l = 0.2722287 * 0.2 + 0.6740818 * 0.5 + 0.0536895 * 0.9;
        let mut tried = vec![];
        let mut t = |id: &str, of: &[&[f64]], want: &[f64]| {
            tried.push(node(id).unwrap().0);
            let got = val(id, of);
            assert!(near(&got, want), "{id} of {of:?}: {got:?}, not {want:?}")
        };
        t("ND_add_color3", &[c, d], &k(&|x, y| x + y));
        t("ND_add_color3FA", &[c, &[0.5]], &each(&|x| x + 0.5));
        t("ND_subtract_color3", &[c, d], &k(&|x, y| x - y));
        t("ND_multiply_color3", &[c, d], &k(&|x, y| x * y));
        t("ND_multiply_color3", &[c], c);
        t("ND_multiply_float", &[&[3.0], &[0.5]], &[1.5]);
        t("ND_divide_color3", &[c, d], &k(&|x, y| x / y));
        t("ND_divide_float", &[&[1.0], &[0.0]], &[0.0]);
        t("ND_modulo_float", &[&[-0.25], &[1.0]], &[0.75]);
        t("ND_invert_color3", &[c], &each(&|x| 1.0 - x));
        t("ND_invert_float", &[&[0.3], &[2.0]], &[1.7]);
        t("ND_absval_vector3", &[&[-1.0, 2.0, -3.0]], &[1.0, 2.0, 3.0]);
        t("ND_sign_vector3", &[&[-4.0, 0.0, 3.0]], &[-1.0, 0.0, 1.0]);
        t("ND_floor_float", &[&[-1.2]], &[-2.0]);
        t("ND_ceil_float", &[&[-1.2]], &[-1.0]);
        t("ND_round_float", &[&[2.5]], &[3.0]);
        t("ND_power_color3", &[c, d], &k(&|x, y| x.powf(y)));
        t("ND_safepower_float", &[&[-8.0], &[1.0 / 3.0]], &[-2.0]);
        t("ND_sin_float", &[&[0.5]], &[0.5f64.sin()]);
        t("ND_cos_float", &[&[0.5]], &[0.5f64.cos()]);
        t("ND_tan_float", &[&[0.5]], &[0.5f64.tan()]);
        t("ND_asin_float", &[&[0.5]], &[0.5f64.asin()]);
        t("ND_acos_float", &[&[0.5]], &[0.5f64.acos()]);
        t("ND_atan2_float", &[&[1.0], &[-1.0]], &[2.356194490192345]);
        t("ND_sqrt_float", &[&[2.25]], &[1.5]);
        t("ND_ln_float", &[], &[0.0]);
        t("ND_exp_float", &[&[1.0]], &[std::f64::consts::E]);
        t("ND_clamp_color3", &[&[-1.0, 0.5, 2.0]], &[0.0, 0.5, 1.0]);
        t("ND_clamp_color3FA", &[c, &[0.3], &[0.6]], &[0.3, 0.5, 0.6]);
        t("ND_min_color3", &[c, d], &[0.2, 0.25, 0.1]);
        t("ND_max_color3", &[c, d], &[0.4, 0.5, 0.9]);
        t("ND_normalize_vector3", &[&[3.0, 0.0, 4.0]], &[0.6, 0.0, 0.8]);
        t("ND_magnitude_vector3", &[&[3.0, 0.0, 4.0]], &[5.0]);
        t("ND_magnitude_vector2", &[&[3.0, 4.0]], &[5.0]);
        t("ND_dotproduct_vector3", &[c, d], &[0.08 + 0.125 + 0.09]);
        t("ND_crossproduct_vector3", &[&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0]], &[0.0, 0.0, 1.0]);
        t("ND_rotate2d_vector2", &[&[1.0, 0.0], &[90.0]], &[0.0, 1.0]);
        t("ND_place2d_vector2", &[&[0.5, 0.5], &[], &[2.0, 4.0], &[], &[0.1, 0.0]], &[0.15, 0.125]);
        t("ND_remap_float", &[&[0.5], &[0.0], &[2.0], &[10.0], &[20.0]], &[12.5]);
        t("ND_range_float", &[&[3.0], &[0.0], &[2.0], &[1.0], &[0.0], &[1.0], &[1.0]], &[1.0]);
        t("ND_range_float", &[&[0.5], &[0.0], &[2.0], &[2.0], &[0.0], &[1.0]], &[0.5]);
        t("ND_smoothstep_float", &[&[0.25]], &[0.15625]);
        t("ND_contrast_color3", &[c, &[2.0]], &each(&|x| (x - 0.5) * 2.0 + 0.5));
        t("ND_luminance_color3", &[c], &[l; 3]);
        t("ND_saturate_color3", &[c, &[0.5]], &each(&|x| l + (x - l) * 0.5));
        t("ND_rgbtohsv_color3", &[&[0.5, 0.25, 0.25]], &[0.0, 0.5, 0.5]);
        t("ND_hsvtorgb_color3", &[&[1.0 / 3.0, 1.0, 0.8]], &[0.0, 0.8, 0.0]);
        t("ND_hsvadjust_color3", &[&[1.0, 0.0, 0.0], &[1.0 / 3.0, 1.0, 0.5]], &[0.0, 0.5, 0.0]);
        t("ND_hsvadjust_color3", &[c], c);
        let (f, b): (&[f64], &[f64]) = (&[0.2, 0.4, 0.6, 0.5], &[0.8, 0.6, 0.4, 0.7]);
        t("ND_premult_color4", &[f], &[0.1, 0.2, 0.3, 0.5]);
        t("ND_unpremult_color4", &[f], &[0.4, 0.8, 1.2, 0.5]);
        t("ND_plus_color3", &[c, d, &[0.5]], &k(&|x, y| y + x * 0.5));
        t("ND_minus_color3", &[c, d], &k(&|x, y| y - x));
        t("ND_difference_color3", &[c, d], &k(&|x, y| (y - x).abs()));
        t("ND_burn_color3", &[c, d], &k(&|x, y| 1.0 - (1.0 - y) / x));
        t("ND_dodge_color3", &[c, d], &k(&|x, y| y / (1.0 - x)));
        t("ND_screen_color3", &[c, d], &k(&|x, y| 1.0 - (1.0 - x) * (1.0 - y)));
        t("ND_overlay_color3", &[c, d], &k(&|x, y| if x < 0.5 { 2.0 * x * y } else { 1.0 - (1.0 - x) * (1.0 - y) }));
        let merge = |g: &dyn Fn(f64, f64) -> f64| (0..4).map(|i| g(f[i], b[i])).collect::<Vec<_>>();
        t("ND_over_color4", &[f, b], &merge(&|x, y| x + y * 0.5));
        t("ND_in_color4", &[f, b], &merge(&|x, _| x * 0.7));
        t("ND_out_color4", &[f, b], &merge(&|x, _| x * 0.3));
        t("ND_mask_color4", &[f, b], &merge(&|_, y| y * 0.5));
        t("ND_matte_color4", &[f, b], &[0.2 * 0.5 + 0.8 * 0.5, 0.4 * 0.5 + 0.6 * 0.5, 0.6 * 0.5 + 0.4 * 0.5, 0.5 + 0.7 * 0.5]);
        t("ND_disjointover_color4", &[f, b], &[0.2 + 0.8 * 0.5 / 0.7, 0.4 + 0.6 * 0.5 / 0.7, 0.6 + 0.4 * 0.5 / 0.7, 1.0]);
        t("ND_inside_color3", &[c, &[0.5]], &each(&|x| x * 0.5));
        t("ND_outside_color3", &[c, &[0.25]], &each(&|x| x * 0.75));
        t("ND_mix_color3", &[c, d, &[0.25]], &k(&|x, y| x * 0.25 + y * 0.75));
        t("ND_mix_color3", &[c, d], d);
        t("ND_ifgreater_color3", &[&[2.0], &[1.0], c, d], c);
        t("ND_ifgreater_color3", &[&[1.0], &[1.0], c, d], d);
        t("ND_ifgreatereq_color3I", &[&[1.0], &[1.0], c, d], c);
        t("ND_ifequal_color3B", &[&[1.0], &[0.0], c, d], d);
        t("ND_switch_color3", &[&[1.7], c, d], d);
        t("ND_convert_float_color3", &[&[0.3]], &[0.3; 3]);
        t("ND_convert_color3_color4", &[c], &[0.2, 0.5, 0.9, 1.0]);
        t("ND_convert_color4_color3", &[f], &f[..3]);
        t("ND_convert_vector2_vector3", &[&[0.1, 0.2]], &[0.1, 0.2, 1.0]);
        t("ND_combine2_vector2", &[&[0.1], &[0.2]], &[0.1, 0.2]);
        t("ND_combine3_color3", &[&[0.1], &[0.2], &[0.3]], &[0.1, 0.2, 0.3]);
        t("ND_combine4_color4", &[&[0.1], &[0.2], &[0.3], &[0.4]], &[0.1, 0.2, 0.3, 0.4]);
        t("ND_combine2_color4CF", &[c, &[0.4]], &[0.2, 0.5, 0.9, 0.4]);
        // of a place
        let (tl, tr, bl, br): (&[f64], &[f64], &[f64], &[f64]) = (&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0], &[0.0, 0.0, 1.0], &[1.0, 1.0, 1.0]);
        let at: &[f64] = &[0.25, 0.75];
        t("ND_ramplr_color3", &[tl, tr, at], &[0.75, 0.25, 0.0]);
        t("ND_ramplr_color3", &[tl, tr, &[-3.0, 0.0]], tl);
        t("ND_ramptb_color3", &[tl, bl, at], &[0.75, 0.0, 0.25]);
        t("ND_ramp4_color3", &[tl, tr, bl, br, at], &[0.75 * 0.75 + 0.25 * 0.25, 0.25 * 0.75 + 0.25 * 0.25, 0.25]);
        t("ND_splitlr_color3", &[tl, tr, &[], at], tl);
        t("ND_splitlr_color3", &[tl, tr, &[0.2], at], tr);
        t("ND_splittb_color3", &[tl, bl, &[], at], tl);
        let left: Vec<&str> = KNOWN.iter().map(|k| k.0).filter(|k| !tried.contains(k)).collect();
        assert!(left.is_empty(), "not tried: {left:?}");
        assert!(KNOWN.iter().all(|k| k.1.len() <= MOST), "a node has more inputs than are computed");
    }
    #[test]
    fn what_is_not_known_is_none() {
        for id in ["ND_noise2d_float", "ND_fractal3d_color3", "UsdUVTexture", "ND_", "", "ND_worleynoise2d_float"] {
            assert!(node(id).is_none(), "{id}")
        }
    }
    /// Colours there and back.
    #[test]
    fn hues_come_back() {
        for i in 0..1000u32 {
            let c = Val([(i * 37 % 101) as f64 / 100.0, (i * 61 % 103) as f64 / 102.0, (i * 17 % 107) as f64 / 106.0, 1.0], 3);
            let r = rgb(hsv(c));
            assert!((0..3).all(|k| (r.0[k] - c.0[k]).abs() < 1e-9), "{c:?} {r:?}")
        }
    }
}
