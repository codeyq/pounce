//! Types of the kernels of plug-ins, what can be called, and what a call is worth.
use std::fmt;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scalar {
    Bool,
    Int,
    Uint,
    Float,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Void,
    S(Scalar),
    V(Scalar, u8),
    /// Columns, rows; of floats.
    M(u8, u8),
    /// What a kernel reads.
    Picture,
    /// Where it is.
    Pixel,
    /// What the plug-in is set to.
    Params,
}
pub use Scalar::*;
pub const BOOL: Ty = Ty::S(Bool);
pub const INT: Ty = Ty::S(Int);
pub const FLOAT: Ty = Ty::S(Float);
impl Ty {
    /// Numbers it is made of; 0: it is no value.
    pub fn n(self) -> usize {
        match self {
            Ty::S(_) => 1,
            Ty::V(_, n) => n as usize,
            Ty::M(c, r) => c as usize * r as usize,
            _ => 0,
        }
    }
    pub fn value(self) -> bool {
        self.n() > 0
    }
    pub fn scalar(self) -> Option<Scalar> {
        match self {
            Ty::S(s) | Ty::V(s, _) => Some(s),
            Ty::M(..) => Some(Float),
            _ => None,
        }
    }
    pub fn of(s: Scalar, n: usize) -> Ty {
        if n == 1 { Ty::S(s) } else { Ty::V(s, n as u8) }
    }
    /// The same shape of other numbers.
    pub fn with(self, s: Scalar) -> Ty {
        match self {
            Ty::V(_, n) => Ty::V(s, n),
            Ty::S(_) => Ty::S(s),
            t => t,
        }
    }
    /// A type by its name in the language. `half` is counted as `float`.
    pub fn named(name: &str) -> Option<Ty> {
        Some(match name {
            "void" => Ty::Void,
            "Picture" => Ty::Picture,
            "Pixel" => Ty::Pixel,
            "Params" => Ty::Params,
            _ => {
                let (s, rest) = [("float", Float), ("half", Float), ("uint", Uint), ("int", Int), ("bool", Bool)].iter().find_map(|(w, s)| Some((*s, name.strip_prefix(w)?)))?;
                match rest.as_bytes() {
                    [] => Ty::S(s),
                    [n @ b'2'..=b'4'] => Ty::V(s, n - b'0'),
                    [c @ b'2'..=b'4', b'x', r @ b'2'..=b'4'] if s == Float => Ty::M(c - b'0', r - b'0'),
                    _ => return None,
                }
            }
        })
    }
}
impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let w = |s: Scalar| ["bool", "int", "uint", "float"][s as usize];
        match *self {
            Ty::Void => f.write_str("void"),
            Ty::S(s) => f.write_str(w(s)),
            Ty::V(s, n) => write!(f, "{}{n}", w(s)),
            Ty::M(c, r) => write!(f, "float{c}x{r}"),
            Ty::Picture => f.write_str("Picture"),
            Ty::Pixel => f.write_str("Pixel"),
            Ty::Params => f.write_str("Params"),
        }
    }
}
/// What a kernel knows of its pixel: name, type, text in the kernel, from where to where it can be.
pub const PIXEL: [(&str, Ty, &str, [f64; 2]); 8] = [
    ("uv", Ty::V(Float, 2), "w.uv", [0.0, 1.0]),
    ("position", Ty::V(Float, 2), "w.position", [0.0, 16384.0]),
    ("size", Ty::V(Float, 2), "w.size", [1.0, 16384.0]),
    ("px", FLOAT, "w.px", [1.0 / 1024.0, 16.0]),
    ("time", FLOAT, "w.time", [-1e6, 1e6]),
    ("frame", FLOAT, "w.frame", [-1e9, 1e9]),
    ("progress", FLOAT, "w.progress", [0.0, 1.0]),
    ("seed", FLOAT, "w.seed", [0.0, 4096.0]),
];
/// How a picture is read: method, what it takes, how many pictures it looks at.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// Between its pixels: at 0..1 of it; what lies outside is its edge, nothing, the picture again, the picture mirrored.
    Sample,
    Zero,
    Repeat,
    Mirror,
    /// One of its pixels; outside of it its edge.
    Exact,
    Width,
    Height,
}
pub const READS: [(&str, Read); 8] = [
    ("sample", Read::Sample),
    ("sample_zero", Read::Zero),
    ("sample_repeat", Read::Repeat),
    ("sample_mirror", Read::Mirror),
    ("read", Read::Exact),
    ("width", Read::Width),
    ("height", Read::Height),
    ("get_width", Read::Width),
];
/// Numbers by name (`metal_math`).
pub const NAMED: [(&str, f64); 8] = [
    ("M_PI_F", std::f64::consts::PI),
    ("M_PI_2_F", std::f64::consts::FRAC_PI_2),
    ("M_PI_4_F", std::f64::consts::FRAC_PI_4),
    ("M_1_PI_F", std::f64::consts::FRAC_1_PI),
    ("M_2_PI_F", std::f64::consts::FRAC_2_PI),
    ("M_SQRT2_F", std::f64::consts::SQRT_2),
    ("M_E_F", std::f64::consts::E),
    ("M_LN2_F", std::f64::consts::LN_2),
];
/// What the arguments of a function have to do with one another.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Form {
    /// Floats of one width; numbers stand for all of it. Gives the same.
    Each,
    /// The same, of ints and uints too.
    Any,
    /// Floats of one width, 2 to 4; gives one.
    One,
    /// Floats of one width, 2 to 4; gives the same.
    Whole,
    /// Bools; gives one.
    Truth,
    /// The arguments as they are written, and what it gives.
    Exact(&'static [Ty], Ty),
}
const F2: Ty = Ty::V(Float, 2);
const F3: Ty = Ty::V(Float, 3);
const F4: Ty = Ty::V(Float, 4);
const I2: Ty = Ty::V(Int, 2);
/// A function: what it is called, its arguments, their form, what it costs (operations: of each of its numbers where the form is Each or Any), what it is in the
/// kernel ("" = the same). What each costs was measured on Apple graphics processors (render/tests/b_mend12 holds it).
pub struct Fun(pub &'static str, pub usize, pub Form, pub u64, pub &'static str);
/// What a function is besides itself when it is written out, in parts (of each of its numbers where its form is Each or Any). Measured as what the compiler of Metal
/// takes of as many as there can be (render/tests/b_mend14: some seconds of a processor at most, whatever a kernel is made of).
pub fn written(name: &str) -> u64 {
    match name {
        "to_linear" | "from_linear" => 150,
        "noise3" => 50,
        "noise2" | "asin" | "acos" => 15,
        "random2" | "random3" | "rotate2" => 8,
        "sin" | "cos" | "tan" | "atan2" => 4,
        "atan" | "sinh" | "cosh" | "smoothstep" => 2,
        _ => 0,
    }
}
pub const FUNS: [Fun; 64] = [
    Fun("sin", 1, Form::Each, 18, ""),
    Fun("cos", 1, Form::Each, 18, ""),
    Fun("tan", 1, Form::Each, 24, ""),
    Fun("asin", 1, Form::Each, 32, ""),
    Fun("acos", 1, Form::Each, 38, ""),
    Fun("atan", 1, Form::Each, 22, ""),
    Fun("sinh", 1, Form::Each, 14, ""),
    Fun("cosh", 1, Form::Each, 14, ""),
    Fun("tanh", 1, Form::Each, 14, ""),
    Fun("exp", 1, Form::Each, 7, ""),
    Fun("exp2", 1, Form::Each, 7, ""),
    Fun("log", 1, Form::Each, 7, ""),
    Fun("log2", 1, Form::Each, 7, ""),
    Fun("log10", 1, Form::Each, 9, ""),
    Fun("sqrt", 1, Form::Each, 7, ""),
    Fun("rsqrt", 1, Form::Each, 7, ""),
    Fun("abs", 1, Form::Any, 2, "pk_abs"),
    Fun("fabs", 1, Form::Each, 1, ""),
    Fun("floor", 1, Form::Each, 5, ""),
    Fun("ceil", 1, Form::Each, 5, ""),
    Fun("round", 1, Form::Each, 10, ""),
    Fun("rint", 1, Form::Each, 6, ""),
    Fun("trunc", 1, Form::Each, 5, ""),
    Fun("fract", 1, Form::Each, 7, ""),
    Fun("sign", 1, Form::Each, 4, ""),
    Fun("saturate", 1, Form::Each, 2, ""),
    Fun("pow", 2, Form::Each, 22, ""),
    Fun("powr", 2, Form::Each, 14, ""),
    Fun("atan2", 2, Form::Each, 27, ""),
    Fun("fmod", 2, Form::Each, 10, ""),
    Fun("fmin", 2, Form::Each, 3, ""),
    Fun("fmax", 2, Form::Each, 3, ""),
    Fun("min", 2, Form::Any, 3, ""),
    Fun("max", 2, Form::Any, 3, ""),
    Fun("step", 2, Form::Each, 4, ""),
    Fun("clamp", 3, Form::Any, 6, "pk_clamp"),
    Fun("mix", 3, Form::Each, 4, ""),
    Fun("smoothstep", 3, Form::Each, 18, "pk_smoothstep"),
    Fun("fma", 3, Form::Each, 1, ""),
    Fun("dot", 2, Form::One, 8, ""),
    Fun("distance", 2, Form::One, 20, ""),
    Fun("distance_squared", 2, Form::One, 12, ""),
    Fun("length", 1, Form::One, 15, ""),
    Fun("length_squared", 1, Form::One, 8, ""),
    Fun("normalize", 1, Form::Whole, 24, "pk_normalize"),
    Fun("reflect", 2, Form::Whole, 18, ""),
    Fun("cross", 2, Form::Exact(&[F3, F3], F3), 14, ""),
    Fun("any", 1, Form::Truth, 2, ""),
    Fun("all", 1, Form::Truth, 2, ""),
    // of Pounce: light, colour, chance (prelude of the kernels)
    Fun("luma", 1, Form::Exact(&[F3], FLOAT), 8, "pk_luma"),
    Fun("straight", 1, Form::Exact(&[F4], F4), 26, "pk_straight"),
    Fun("premultiplied", 1, Form::Exact(&[F4], F4), 4, "pk_premultiplied"),
    Fun("to_linear", 1, Form::Exact(&[F3], F3), 120, "pk_to_linear"),
    Fun("from_linear", 1, Form::Exact(&[F3], F3), 120, "pk_from_linear"),
    Fun("to_rec709", 1, Form::Exact(&[F3], F3), 14, "pk_to_rec709"),
    Fun("from_rec709", 1, Form::Exact(&[F3], F3), 14, "pk_from_rec709"),
    Fun("noise2", 1, Form::Exact(&[F2], FLOAT), 160, "pk_noise2"),
    Fun("noise3", 1, Form::Exact(&[F3], FLOAT), 480, "pk_noise3"),
    Fun("random2", 1, Form::Exact(&[F2], FLOAT), 60, "pk_random2"),
    Fun("random3", 1, Form::Exact(&[F3], FLOAT), 60, "pk_random3"),
    Fun("rotate2", 2, Form::Exact(&[F2, FLOAT], F2), 46, "pk_rotate2"),
    Fun("to_pixel", 1, Form::Exact(&[F2], I2), 22, "pk_int"),
    Fun("white", 0, Form::Exact(&[], FLOAT), 1, "pk_white"),
    Fun("grey", 0, Form::Exact(&[], FLOAT), 1, "pk_grey"),
];
