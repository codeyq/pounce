//! The kernels of plug-ins: a part of the Metal shading language that is read, typed and bounded here, as the programs of custom nodes are (`pixel_code`). What
//! reaches the compiler of the graphics processor is written anew from the checked tree (`emit`): names are numbers by then. There are no pointers, no bindings
//! and no attributes; what is counted by an index is kept inside of what it counts; what is not set is nothing; a loop has an end that is known before it runs,
//! there is no recursion, and the work of a pixel has a limit.
//!
//! ```text
//! float4 soften(Pixel at, Params p, Picture source) {
//!     float4 sum = 0.0;
//!     const int r = clamp(int(p.radius * at.px), 0, 32);
//!     for (int i = -r; i <= r; i++) { sum += source.sample(at.uv + float2(i, 0) / at.size); }
//!     return sum / float(2 * r + 1);
//! }
//! ```
pub use super::types::*;
pub use crate::pixel_code::{Fault, Problem};
use std::collections::HashMap;

pub const MAX_TEXT: usize = 131_072;
const MAX_TREE: usize = 16_384;
/// Brackets in brackets that the compiler of Metal takes (256), with room for what stands around.
const MAX_BRACKETS: u32 = 64;
/// How deep a tree is, whatever is joined in it: what walks it has a stack.
const MAX_DEEP: u32 = 300;
pub const MAX_STEPS: u64 = 1024;
/// Operations of one pixel in all passes of a plug-in, and readings of pictures beside them, with loops multiplied out. One is what an addition of two floats takes.
pub const MAX_WORK: u64 = 1_000_000;
pub const MAX_READS: u64 = 2048;
/// What a kernel is when every call is written out: the compiler does that. What is written out to more than a part of its own counts as more (`written`, and the
/// matrices below): the compiler's time grows with it, of chains of matrices with its square. What cannot be foreseen (a kernel that its simplifier goes through
/// again and again) is found where it is compiled first, in a process of its own.
pub const MAX_OUT: u64 = 20_000;
const MAX_ARRAY: usize = 256;
const MAX_FUNCTIONS: usize = 256;

type Res<T> = Result<T, Problem>;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}
impl Op {
    pub fn compares(self) -> bool {
        matches!(self, Op::Lt | Op::Le | Op::Gt | Op::Ge | Op::Eq | Op::Ne)
    }
    pub fn bits(self) -> bool {
        matches!(self, Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum E {
    F(f64),
    I(i64),
    B(bool),
    Local(usize),
    Const(usize),
    Param(usize),
    Pixel(usize),
    /// `array[i]`: of locals or of constants.
    Element { of: usize, konst: bool, index: Box<Ex>, len: usize },
    Neg(Box<Ex>),
    Not(Box<Ex>),
    Inv(Box<Ex>),
    Bin(Op, Box<Ex>, Box<Ex>),
    Cond(Box<Ex>, Box<Ex>, Box<Ex>),
    /// Numbers of another kind, or one for all of a vector.
    Conv(Box<Ex>),
    Make(Vec<Ex>),
    Fun(usize, Vec<Ex>),
    Select(Box<Ex>, Box<Ex>, Box<Ex>),
    Transpose(Box<Ex>),
    Determinant(Box<Ex>),
    Call(usize, Vec<Arg>),
    Read(Read, usize, Vec<Ex>),
    Swizzle(Box<Ex>, Vec<u8>),
    /// A component of a vector, a column of a matrix, by a number.
    At(Box<Ex>, Box<Ex>),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Value(Ex),
    /// A local that the function sets, or a picture.
    Var(usize),
    /// What a kernel knows of its pixel and what the plug-in is set to: everybody has it.
    Known,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Ex {
    pub ty: Ty,
    pub e: E,
    /// From where to where each of its numbers can be; None: anywhere.
    range: Option<[f64; 2]>,
    brackets: u32,
    deep: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Index(Ex, usize),
    Swizzle(Vec<u8>),
}
/// What is set: a local, or a part of one.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub var: usize,
    pub path: Vec<Step>,
    pub ty: Ty,
}
#[derive(Clone, Debug, PartialEq)]
pub enum S {
    Let(usize, Option<Ex>),
    Array(usize, Vec<Ex>),
    Set(Place, Ex),
    If(Ex, Vec<S>, Vec<S>),
    For { var: usize, from: Ex, cmp: Op, to: Ex, step: i64, steps: u64, body: Vec<S> },
    Break,
    Continue,
    Return(Option<Ex>),
    Do(Ex),
    Block(Vec<S>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Var {
    pub name: String,
    pub ty: Ty,
    pub array: Option<usize>,
    konst: bool,
    /// What a function gives back through it.
    pub by_ref: bool,
    range: Option<[f64; 2]>,
}
/// Operations, readings of pictures, and how much is written when every call is written out.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    pub work: u64,
    pub reads: u64,
    pub out: u64,
}
/// The same of a part of a function, of which is not known yet where its locals lie: in registers, or in memory where they are more than fit there.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Part {
    work: u64,
    reads: u64,
    out: u64,
    /// Numbers of locals that are read and set.
    held: u64,
    /// Bytes of arrays that are read and set, sixteen times: those of which every pixel takes the same place are counted once.
    kept: u64,
}
impl Part {
    fn plus(self, o: Part) -> Part {
        let add = u64::saturating_add;
        Part { work: add(self.work, o.work), reads: add(self.reads, o.reads), out: add(self.out, o.out), held: add(self.held, o.held), kept: add(self.kept, o.kept) }
    }
    /// So many times at run time; written once.
    fn times(self, n: u64) -> Part {
        let by = |v: u64| v.saturating_mul(n);
        Part { work: by(self.work), reads: by(self.reads), out: self.out, held: by(self.held), kept: by(self.kept) }
    }
    /// What it takes in a function that holds so many numbers at a time, and so many bytes of arrays, in itself and in those that it calls.
    fn cost(self, numbers: u64, bytes: u64) -> Cost {
        let of = |table: &[(u64, u64)], n: u64, beyond: u64| table.iter().find(|x| n <= x.0).map_or(beyond, |x| x.1);
        let (number, byte) = (of(SPILL, numbers, 64), of(THREAD, bytes, 1200));
        let more = self.held.saturating_mul(number).saturating_add((self.kept / 16).saturating_mul(byte));
        Cost { work: self.work.saturating_add(more), reads: self.reads, out: self.out }
    }
}
// What follows was measured on Apple graphics processors (M4 Pro: one operation is a multiplication and addition of floats, 0.16 ps for a pixel of 640 x 360 that
// every core works on), in the worst of forms: every pixel another place, every number made of the one before.
/// How many numbers a function holds, and what reading or setting one of them costs beyond its operation: what does not fit into registers lies in memory.
const SPILL: &[(u64, u64)] = &[(96, 0), (128, 4), (192, 8), (256, 12), (384, 26), (512, 48)];
/// How many bytes of arrays a function holds, and what a byte costs that is read or set at a place of its own for every pixel: they lie in memory, every pixel's
/// beside the others', and what does not fit into the caches is as slow as memory is. (A place that is the same for every pixel: a sixteenth.)
const THREAD: &[(u64, u64)] = &[(64, 4), (128, 8), (256, 20), (512, 100), (1024, 260), (2048, 420), (4096, 700)];
/// A place of an array, whatever lies there; an array that is so small that it lies in registers is gone through.
fn place_in(len: usize) -> u64 {
    4 + 3 * len.min(32) as u64
}
/// Whole numbers are divided by steps; by a number that is written out there is a shorter way.
const DIVIDED: u64 = 72;
const DIVIDED_BY_NUMBER: u64 = 14;
/// What a matrix is written out to, for each of its numbers: multiplied (by a matrix, a vector), added, turned over; its determinant, by its size.
const TIMES_OUT: u64 = 4;
const PLUS_OUT: u64 = 1;
const TURNED_OUT: u64 = 3;
const DETERMINANT_OUT: [u64; 3] = [16, 48, 150];
/// A column of a matrix by a number that is not known ahead, read and set.
const COLUMN_OUT: u64 = 150;
const SET_COLUMN_OUT: u64 = 300;
/// A component of a vector by a number that is not known ahead, read and set; a column of a matrix takes twice as long.
const COMPONENT: u64 = 8;
const SET_COMPONENT: u64 = 20;
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub ret: Ty,
    /// The first locals are its arguments.
    pub args: usize,
    pub locals: Vec<Var>,
    pub body: Vec<S>,
    pub cost: Cost,
    part: Part,
    /// Numbers that it holds at a time, and bytes of arrays, with those that it calls.
    live: u64,
    bytes: u64,
    line: u32,
    column: u32,
}
impl Function {
    /// The pictures that it reads, in their order; why it cannot be a pass.
    pub fn pictures(&self) -> Result<usize, String> {
        if self.ret != Ty::V(Float, 4) {
            return Err(format!("{} gives {}, a pass gives float4", self.name, self.ret));
        }
        let mut n = 0;
        for v in &self.locals[..self.args] {
            match v.ty {
                Ty::Picture => n += 1,
                Ty::Pixel | Ty::Params => {}
                t => return Err(format!("{} takes a {t}, a pass takes a Pixel, Params and Pictures", self.name)),
            }
        }
        Ok(n)
    }
    pub fn at(&self) -> (u32, u32) {
        (self.line, self.column)
    }
}
/// Numbers of the whole program.
#[derive(Clone, Debug, PartialEq)]
pub struct Constant {
    pub name: String,
    pub ty: Ty,
    pub array: Option<usize>,
    /// All of them, one after the other.
    pub values: Vec<f64>,
}
/// A value that the plug-in is set to, as kernels see it.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: Ty,
    pub range: [f64; 2],
}
/// Sound kernels.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Program {
    pub constants: Vec<Constant>,
    pub functions: Vec<Function>,
    pub fields: Vec<Field>,
}
impl Program {
    pub fn function(&self, name: &str) -> Option<usize> {
        self.functions.iter().position(|f| f.name == name)
    }
}

// ------------------------------------------------------------------ words
#[derive(Clone, Debug, PartialEq)]
enum T {
    F(f64),
    I(i64, bool),
    Name(String),
    Sym(&'static str),
    End,
}
struct Tok {
    t: T,
    line: u32,
    col: u32,
}
const SYMS: [&str; 43] = [
    "<<=", ">>=", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "++", "--", "::", "->", "+", "-", "*", "/", "%", "(", ")", "{", "}", "[", "]", ",", ";", ".",
    "?", ":", "=", "<", ">", "!", "&",
];
const MORE: [&str; 3] = ["|", "^", "~"];
fn tokens(text: &str) -> Res<Vec<Tok>> {
    let bad = |kind, line, column, m: String| Problem { kind, line, column, message: m };
    if text.len() > MAX_TEXT {
        return Err(bad(Fault::Limit, 1, 1, format!("the kernels are longer than {MAX_TEXT} characters")));
    }
    let c: Vec<char> = text.chars().collect();
    let (mut i, mut line, mut col) = (0, 1u32, 1u32);
    let mut out = vec![];
    while i < c.len() {
        let x = c[i];
        let (l0, c0, i0) = (line, col, i);
        if x == '\n' {
            (line, col, i) = (line + 1, 1, i + 1);
            continue;
        }
        if x.is_whitespace() {
            (col, i) = (col + 1, i + 1);
            continue;
        }
        if x == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1
            }
            continue;
        }
        if x == '/' && c.get(i + 1) == Some(&'*') {
            i += 2;
            col += 2;
            loop {
                match (c.get(i), c.get(i + 1)) {
                    (Some('*'), Some('/')) => break,
                    (Some('\n'), _) => (line, col) = (line + 1, 1),
                    (Some(_), _) => col += 1,
                    (None, _) => return Err(bad(Fault::Syntax, l0, c0, "a comment has no end".into())),
                }
                i += 1
            }
            (i, col) = (i + 2, col + 2);
            continue;
        }
        if x == '#' {
            let mut s = String::new();
            while i < c.len() && c[i] != '\n' {
                s.push(c[i]);
                i += 1
            }
            let w: Vec<&str> = s.trim_start_matches('#').split_whitespace().collect();
            // (what every Metal file begins with says nothing here)
            if w.first() == Some(&"include") && matches!(w.get(1), Some(&"<metal_stdlib>" | &"<pounce>")) && w.len() == 2 {
                continue;
            }
            return Err(bad(Fault::Syntax, l0, c0, format!("#{}: there is no preprocessor; write a constant or a function", w.first().copied().unwrap_or(""))));
        }
        let t = if x.is_ascii_digit() || (x == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)) {
            number(&c, &mut i).map_err(|m| bad(Fault::Syntax, l0, c0, m))?
        } else if x.is_ascii_alphabetic() || x == '_' {
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                i += 1
            }
            T::Name(c[i0..i].iter().collect())
        } else {
            let Some(s) = SYMS.iter().chain(&MORE).find(|s| s.chars().enumerate().all(|(k, ch)| c.get(i + k) == Some(&ch))) else {
                return Err(bad(Fault::Syntax, l0, c0, format!("'{x}' is not of the language")));
            };
            i += s.len();
            T::Sym(s)
        };
        col += (i - i0) as u32;
        out.push(Tok { t, line: l0, col: c0 })
    }
    out.push(Tok { t: T::End, line, col });
    Ok(out)
}
fn number(c: &[char], i: &mut usize) -> Result<T, String> {
    let i0 = *i;
    let digits = |i: &mut usize| while *i < c.len() && c[*i].is_ascii_digit() { *i += 1 };
    if c[*i] == '0' && matches!(c.get(*i + 1), Some('x' | 'X')) {
        *i += 2;
        while *i < c.len() && c[*i].is_ascii_hexdigit() {
            *i += 1
        }
        let s: String = c[i0 + 2..*i].iter().collect();
        let v = u32::from_str_radix(&s, 16).map_err(|_| format!("'0x{s}' is no number of 32 bits"))?;
        let u = matches!(c.get(*i), Some('u' | 'U'));
        *i += u as usize;
        return if u || v > i32::MAX as u32 { Ok(T::I(v as i64, true)) } else { Ok(T::I(v as i64, false)) };
    }
    digits(i);
    let mut float = false;
    if c.get(*i) == Some(&'.') {
        float = true;
        *i += 1;
        digits(i)
    }
    if matches!(c.get(*i), Some('e' | 'E')) {
        let mut k = *i + 1;
        if matches!(c.get(k), Some('+' | '-')) {
            k += 1
        }
        if c.get(k).is_some_and(char::is_ascii_digit) {
            float = true;
            *i = k;
            digits(i)
        }
    }
    let s: String = c[i0..*i].iter().collect();
    let end = c.get(*i).copied();
    if float || matches!(end, Some('f' | 'F' | 'h' | 'H')) {
        *i += matches!(end, Some('f' | 'F' | 'h' | 'H')) as usize;
        let v: f64 = s.parse().map_err(|_| format!("'{s}' is no number"))?;
        if !v.is_finite() || v.abs() > 3e38 {
            return Err(format!("'{s}' is too large"));
        }
        return Ok(T::F(v));
    }
    let u = matches!(end, Some('u' | 'U'));
    *i += u as usize;
    let v: i64 = s.parse().map_err(|_| format!("'{s}' is too large"))?;
    if v > if u { u32::MAX as i64 } else { i32::MAX as i64 } {
        return Err(format!("'{s}' is too large"));
    }
    Ok(T::I(v, u))
}

// ------------------------------------------------------------------ what can be known of numbers
type Span = Option<[f64; 2]>;
fn span(v: [f64; 4]) -> Span {
    let (a, b) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(*x), m.1.max(*x)));
    (v.iter().all(|x| x.is_finite())).then_some([a, b])
}
fn span_of(op: Op, a: Span, b: Span, whole: bool) -> Span {
    let (a, b) = (a?, b?);
    match op {
        Op::Add => span([a[0] + b[0], a[1] + b[1], a[0] + b[0], a[1] + b[1]]),
        Op::Sub => span([a[0] - b[1], a[1] - b[0], a[0] - b[1], a[1] - b[0]]),
        Op::Mul => span([a[0] * b[0], a[0] * b[1], a[1] * b[0], a[1] * b[1]]),
        Op::Div if b[0] > 0.0 || b[1] < 0.0 => {
            let s = span([a[0] / b[0], a[0] / b[1], a[1] / b[0], a[1] / b[1]])?;
            if whole { Some([s[0].floor(), s[1].ceil()]) } else { Some(s) }
        }
        Op::Mod if b[0] > 0.0 && whole => Some([if a[0] < 0.0 { 1.0 - b[1] } else { 0.0 }, b[1] - 1.0]),
        Op::BitAnd if whole && a[0] >= 0.0 && b[0] >= 0.0 => Some([0.0, a[1].min(b[1])]),
        Op::Shr if whole && a[0] >= 0.0 && b[0] >= 0.0 && b[1] < 32.0 => Some([0.0, a[1]]),
        _ => None,
    }
}
/// Numbers of 32 bits go round at their ends.
fn fits(s: Span, t: Ty) -> Span {
    let s = s?;
    let ok = match t.scalar() {
        Some(Int) => s[0] >= i32::MIN as f64 && s[1] <= i32::MAX as f64,
        Some(Uint) => s[0] >= 0.0 && s[1] <= u32::MAX as f64,
        _ => true,
    };
    ok.then_some(s)
}
fn span_fun(name: &str, v: &[Span]) -> Span {
    let a = || v.first().copied().flatten();
    let b = || v.get(1).copied().flatten();
    match name {
        "abs" | "fabs" => a().map(|s| if s[0] >= 0.0 { s } else { [if s[1] >= 0.0 { 0.0 } else { -s[1] }, s[1].max(-s[0])] }),
        "floor" | "ceil" | "round" | "rint" | "trunc" => a().map(|s| [s[0].floor(), s[1].ceil()]),
        "saturate" | "fract" | "smoothstep" | "step" | "random2" | "random3" => Some([0.0, 1.0]),
        "sin" | "cos" | "sign" => Some([-1.0, 1.0]),
        "sqrt" => a().filter(|s| s[0] >= 0.0).map(|s| [s[0].sqrt(), s[1].sqrt()]),
        // (one of them may be anything: the other one is a limit all the same)
        "min" | "fmin" => match (a(), b()) {
            (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1])]),
            _ => None,
        },
        "max" | "fmax" => match (a(), b()) {
            (Some(a), Some(b)) => Some([a[0].max(b[0]), a[1].max(b[1])]),
            _ => None,
        },
        "clamp" => match (v.get(1).copied().flatten(), v.get(2).copied().flatten()) {
            (Some(l), Some(h)) if l[1] <= h[0] => Some(match a() {
                Some(x) => [x[0].clamp(l[0], h[1]), x[1].clamp(l[0], h[1])],
                None => [l[0], h[1]],
            }),
            _ => None,
        },
        "mix" => match (a(), b(), v.get(2).copied().flatten()) {
            (Some(a), Some(b), Some(t)) if t[0] >= 0.0 && t[1] <= 1.0 => Some([a[0].min(b[0]), a[1].max(b[1])]),
            _ => None,
        },
        _ => None,
    }
}

// ------------------------------------------------------------------ parsing
struct Parser {
    t: Vec<Tok>,
    i: usize,
    size: usize,
    nest: u32,
    p: Program,
    names: HashMap<String, usize>,
    consts: HashMap<String, usize>,
    // of the function that is being read
    locals: Vec<Var>,
    scope: Vec<(String, usize)>,
    ret: Ty,
    loops: u32,
    /// Locals that loops count with: nobody else sets them.
    counting: Vec<usize>,
    /// Locals that are the same number for every pixel.
    even: Vec<usize>,
    called: Vec<usize>,
}
const RESERVED: &[&str] = &[
    "if", "else", "for", "while", "do", "switch", "case", "default", "break", "continue", "return", "const", "constexpr", "constant", "thread", "device", "threadgroup", "kernel", "fragment", "vertex", "struct",
    "class", "enum", "union", "typedef", "using", "namespace", "template", "typename", "auto", "static", "inline", "extern", "volatile", "goto", "sizeof", "new", "delete", "this", "operator", "asm", "true", "false",
    "nullptr", "unsigned", "signed", "char", "short", "long", "double", "size_t", "access", "sampler", "texture2d",
];
impl Parser {
    fn at(&self) -> &Tok {
        &self.t[self.i.min(self.t.len() - 1)]
    }
    fn peek(&self, k: usize) -> &T {
        &self.t[(self.i + k).min(self.t.len() - 1)].t
    }
    fn problem(&self, kind: Fault, m: impl Into<String>) -> Problem {
        let t = self.at();
        Problem { kind, line: t.line, column: t.col, message: m.into() }
    }
    fn there(&self, at: usize, kind: Fault, m: impl Into<String>) -> Problem {
        let t = &self.t[at.min(self.t.len() - 1)];
        Problem { kind, line: t.line, column: t.col, message: m.into() }
    }
    fn said(&self) -> String {
        match &self.at().t {
            T::F(v) => v.to_string(),
            T::I(v, _) => v.to_string(),
            T::Name(n) => n.clone(),
            T::Sym(s) => s.to_string(),
            T::End => "the end".into(),
        }
    }
    fn is(&self, s: &str) -> bool {
        matches!(&self.at().t, T::Sym(x) if *x == s)
    }
    fn eat(&mut self, s: &str) -> bool {
        let y = self.is(s);
        self.i += y as usize;
        y
    }
    fn need(&mut self, s: &str) -> Res<()> {
        if self.eat(s) { Ok(()) } else { Err(self.problem(Fault::Syntax, format!("'{s}' is missing before '{}'", self.said()))) }
    }
    fn word(&self) -> Option<&str> {
        match &self.at().t {
            T::Name(n) => Some(n),
            _ => None,
        }
    }
    fn eat_word(&mut self, w: &str) -> bool {
        let y = self.word() == Some(w);
        self.i += y as usize;
        y
    }
    fn name(&mut self, what: &str) -> Res<String> {
        match &self.at().t {
            // (what is a value may be called as a function is: where it is called, the function is meant)
            T::Name(n) if RESERVED.contains(&n.as_str()) || Ty::named(n).is_some() || what == "a function" && FUNS.iter().any(|f| f.0 == *n) || NAMED.iter().any(|f| f.0 == *n) => {
                Err(self.problem(Fault::Name, format!("'{n}' is a word of the language, {what} has another name")))
            }
            T::Name(n) if n.len() > 64 => Err(self.problem(Fault::Limit, format!("{what} has a name of at most 64 characters"))),
            T::Name(n) => {
                let n = n.clone();
                self.i += 1;
                Ok(n)
            }
            _ => Err(self.problem(Fault::Syntax, format!("{what} has a name, not '{}'", self.said()))),
        }
    }
    fn grow(&mut self) -> Res<()> {
        self.size += 1;
        if self.size > MAX_TREE { Err(self.problem(Fault::Limit, format!("the kernels have more than {MAX_TREE} parts"))) } else { Ok(()) }
    }
    fn deeper<R>(&mut self, f: impl FnOnce(&mut Self) -> Res<R>) -> Res<R> {
        self.nest += 1;
        if self.nest > 48 {
            return Err(self.problem(Fault::Limit, "this is nested too deep: give a part of it a name"));
        }
        let r = f(self);
        self.nest -= 1;
        r
    }
    fn make(&mut self, ty: Ty, e: E, range: Span) -> Res<Ex> {
        self.grow()?;
        let (brackets, deep) = deep(&e, ty);
        if brackets > MAX_BRACKETS || deep > MAX_DEEP {
            return Err(self.problem(Fault::Limit, "this is nested too deep: give a part of it a name"));
        }
        Ok(Ex { ty, e, range: if ty.value() { fits(range, ty) } else { None }, brackets, deep })
    }
    /// As a value of that type, the way Metal takes it.
    fn coerce(&mut self, x: Ex, to: Ty, at: usize) -> Res<Ex> {
        if x.ty == to {
            return Ok(x);
        }
        let wrong = |s: &Self| Err(s.there(at, Fault::Type, format!("a {to} is wanted here, this is a {}", x.ty)));
        match (x.ty, to) {
            (Ty::S(a), Ty::S(b)) => {
                let r = match (a, b) {
                    (_, Bool) => None,
                    (Float, Int | Uint) => x.range.map(|s| [s[0].trunc(), s[1].trunc()]),
                    _ => x.range,
                };
                // (a number that is written is one of that kind)
                match (&x.e, b) {
                    (E::I(v), Float) => self.make(to, E::F(*v as f64), r),
                    (E::I(v), Uint) if *v >= 0 => self.make(to, E::I(*v), r),
                    _ => self.make(to, E::Conv(Box::new(x)), r),
                }
            }
            (Ty::S(a), Ty::V(b, _)) if a == b || (b == Float && a != Float) || (a != Float && b != Bool) => {
                let x = self.coerce(x, Ty::S(b), at)?;
                let r = x.range;
                self.make(to, E::Conv(Box::new(x)), r)
            }
            _ => wrong(self),
        }
    }
    // -------------------------------------------------------------- the whole
    fn file(&mut self) -> Res<()> {
        while self.at().t != T::End {
            if self.eat_word("using") {
                if !(self.eat_word("namespace") && self.eat_word("metal") && self.eat(";")) {
                    return Err(self.problem(Fault::Syntax, "only 'using namespace metal;' is of use here"));
                }
                continue;
            }
            match self.word() {
                Some(w @ ("kernel" | "fragment" | "vertex")) => return Err(self.problem(Fault::Syntax, format!("{w}: a pass is a function that gives a float4; its place and its pictures are its arguments"))),
                Some(w @ ("struct" | "class" | "union" | "enum" | "typedef" | "template" | "extern" | "device" | "threadgroup")) => return Err(self.problem(Fault::Syntax, format!("{w} is not of the language of plug-ins"))),
                Some("constant") => self.constant()?,
                _ => self.function()?,
            }
        }
        Ok(())
    }
    fn ty(&mut self) -> Res<Ty> {
        let at = self.i;
        let Some(w) = self.word() else { return Err(self.problem(Fault::Syntax, format!("a type is missing before '{}'", self.said()))) };
        let Some(t) = Ty::named(w) else {
            let w = w.to_string();
            let why = match w.as_str() {
                "texture2d" => "pictures are called Picture".into(),
                "sampler" => "a Picture is read by sample(uv), sample_zero, sample_repeat, sample_mirror or read(int2)".into(),
                "double" | "long" | "short" | "char" | "size_t" => format!("there is no {w}: numbers are bool, int, uint, half and float"),
                _ => format!("there is no type '{w}'"),
            };
            return Err(self.there(at, Fault::Name, why));
        };
        self.i += 1;
        if self.is("<") {
            return Err(self.problem(Fault::Syntax, "there are no templates"));
        }
        Ok(t)
    }
    fn constant(&mut self) -> Res<()> {
        self.i += 1;
        self.eat_word("const");
        let ty = self.ty()?;
        if !ty.value() {
            return Err(self.problem(Fault::Type, format!("a constant is made of numbers, not a {ty}")));
        }
        let at = self.i;
        let name = self.name("a constant")?;
        if self.names.contains_key(&name) || self.consts.contains_key(&name) {
            return Err(self.there(at, Fault::Name, format!("there is a '{name}' already")));
        }
        let array = self.array_len()?;
        self.need("=")?;
        let list = self.list(ty, array)?;
        self.need(";")?;
        let mut values = vec![];
        for x in &list {
            match self.numbers(x) {
                Some(v) => values.extend(v),
                None => return Err(self.there(at, Fault::Type, format!("'{name}' is made of numbers that are written out"))),
            }
        }
        values.resize(ty.n() * array.unwrap_or(1), 0.0);
        self.consts.insert(name.clone(), self.p.constants.len());
        self.p.constants.push(Constant { name, ty, array, values });
        Ok(())
    }
    /// `[9]` behind a name.
    fn array_len(&mut self) -> Res<Option<usize>> {
        if !self.eat("[") {
            return Ok(None);
        }
        let n = match self.at().t {
            T::I(n, _) if (1..=MAX_ARRAY as i64).contains(&n) => n as usize,
            _ => return Err(self.problem(Fault::Limit, format!("an array has a length that is written out, 1 to {MAX_ARRAY}"))),
        };
        self.i += 1;
        self.need("]")?;
        if self.is("[") {
            return Err(self.problem(Fault::Syntax, "an array has one length"));
        }
        Ok(Some(n))
    }
    /// What stands behind `=`.
    fn list(&mut self, ty: Ty, array: Option<usize>) -> Res<Vec<Ex>> {
        let Some(n) = array else {
            let at = self.i;
            let x = self.expr()?;
            return Ok(vec![self.coerce(x, ty, at)?]);
        };
        self.need("{")?;
        let mut v = vec![];
        while !self.is("}") {
            let at = self.i;
            let x = self.expr()?;
            v.push(self.coerce(x, ty, at)?);
            if v.len() > n {
                return Err(self.there(at, Fault::Arguments, format!("the array has {n} places")));
            }
            if !self.eat(",") {
                break;
            }
        }
        self.need("}")?;
        Ok(v)
    }
    /// The numbers of something that is made of numbers alone.
    fn numbers(&self, x: &Ex) -> Option<Vec<f64>> {
        let n = x.ty.n();
        Some(match &x.e {
            E::F(v) => vec![*v],
            E::I(v) => vec![*v as f64],
            E::B(b) => vec![*b as u8 as f64],
            E::Const(k) => self.p.constants.get(*k).filter(|c| c.array.is_none())?.values.clone(),
            E::Neg(a) => self.numbers(a)?.into_iter().map(|v| -v).collect(),
            E::Conv(a) => {
                let v = self.numbers(a)?;
                let f = |v: f64| match x.ty.scalar() {
                    Some(Bool) => (v != 0.0) as u8 as f64,
                    Some(Float) => v,
                    _ => v.trunc(),
                };
                if v.len() == 1 { vec![f(v[0]); n] } else { v.into_iter().map(f).collect() }
            }
            E::Make(l) => {
                let v: Vec<f64> = l.iter().map(|x| self.numbers(x)).collect::<Option<Vec<_>>>()?.into_iter().flatten().collect();
                match x.ty {
                    Ty::M(c, r) if v.len() == 1 => (0..c as usize * r as usize).map(|k| if k / r as usize == k % r as usize { v[0] } else { 0.0 }).collect(),
                    _ if v.len() == 1 => vec![v[0]; n],
                    _ if v.len() == n => v,
                    _ => return None,
                }
            }
            E::Bin(op, a, b) if a.ty == b.ty && !matches!(a.ty, Ty::M(..)) => {
                let (a, b) = (self.numbers(a)?, self.numbers(b)?);
                let whole = x.ty.scalar() != Some(Float);
                let one = |a: f64, b: f64| {
                    Some(match op {
                        Op::Add => a + b,
                        Op::Sub => a - b,
                        Op::Mul => a * b,
                        Op::Div if b != 0.0 => if whole { (a / b).trunc() } else { a / b },
                        _ => return None,
                    })
                };
                a.into_iter().zip(b).map(|(a, b)| one(a, b)).collect::<Option<Vec<_>>>()?
            }
            _ => return None,
        })
        .filter(|v| v.len() == n && v.iter().all(|v| v.is_finite() && v.abs() < 3e38))
    }
    fn function(&mut self) -> Res<()> {
        while matches!(self.word(), Some("inline" | "static")) {
            self.i += 1
        }
        let ret = self.ty()?;
        if !(ret.value() || ret == Ty::Void) {
            return Err(self.problem(Fault::Type, format!("a function gives numbers, not a {ret}")));
        }
        let at = self.i;
        let (line, column) = (self.at().line, self.at().col);
        let name = self.name("a function")?;
        if self.names.contains_key(&name) || self.consts.contains_key(&name) {
            return Err(self.there(at, Fault::Name, format!("there is a '{name}' already")));
        }
        if self.p.functions.len() >= MAX_FUNCTIONS {
            return Err(self.there(at, Fault::Limit, format!("there are at most {MAX_FUNCTIONS} functions")));
        }
        if !self.is("(") {
            return Err(self.problem(Fault::Syntax, format!("'(' is missing before '{}': what stands by itself is a function, or begins with constant", self.said())));
        }
        self.i += 1;
        (self.locals, self.scope, self.counting, self.ret, self.loops) = (vec![], vec![], vec![], ret, 0);
        (self.even, self.called) = (vec![], vec![]);
        while !self.eat(")") {
            if !self.locals.is_empty() {
                self.need(",")?
            }
            self.argument()?
        }
        if self.is("[") {
            return Err(self.problem(Fault::Syntax, "there are no attributes"));
        }
        let args = self.locals.len();
        self.need("{")?;
        let body = self.block()?;
        if ret != Ty::Void && !returns(&body) {
            return Err(self.there(at, Fault::Type, format!("{name} gives a {ret}: it ends with return")));
        }
        let part = self.cost_of(&body);
        let of = |f: fn(&Function) -> u64| self.called.iter().map(|k| f(&self.p.functions[*k])).max().unwrap_or(0);
        let own: usize = self.locals[..args].iter().map(|v| v.ty.n()).sum();
        let arrays: usize = self.locals.iter().map(|v| 4 * v.ty.n() * v.array.unwrap_or(0)).sum();
        let (live, bytes) = (own as u64 + self.live(&body) + of(|f| f.live), arrays as u64 + of(|f| f.bytes));
        let f = Function { name: name.clone(), ret, args, locals: std::mem::take(&mut self.locals), body, cost: part.cost(live, bytes), part, live, bytes, line, column };
        for (what, is, most) in [("operations", f.cost.work, MAX_WORK), ("readings of pictures", f.cost.reads, MAX_READS), ("parts when every call is written out", f.cost.out, MAX_OUT)] {
            if is > most {
                return Err(self.there(at, Fault::Limit, format!("{name} takes {is} {what}, at most {most} are possible")));
            }
        }
        self.names.insert(name, self.p.functions.len());
        self.p.functions.push(f);
        Ok(())
    }
    fn argument(&mut self) -> Res<()> {
        let mut space = None;
        while let Some(w @ ("constant" | "thread" | "const" | "device" | "threadgroup")) = self.word() {
            if matches!(w, "device" | "threadgroup") {
                return Err(self.problem(Fault::Syntax, format!("{w}: there is no memory to point at")));
            }
            if w != "const" {
                space = Some(w.to_string())
            }
            self.i += 1
        }
        let ty = self.ty()?;
        let by_ref = self.eat("&");
        if self.is("*") {
            return Err(self.problem(Fault::Syntax, "there are no pointers"));
        }
        let known = matches!(ty, Ty::Pixel | Ty::Params);
        if by_ref && !known && space.as_deref() != Some("thread") {
            return Err(self.problem(Fault::Syntax, "what a function sets is written thread float3 &x"));
        }
        if by_ref && ty == Ty::Picture {
            return Err(self.problem(Fault::Syntax, "a Picture is written without &"));
        }
        if ty == Ty::Void {
            return Err(self.problem(Fault::Type, "an argument is no void"));
        }
        let name = self.name("an argument")?;
        if self.is("[") {
            return Err(self.problem(Fault::Syntax, "an argument is no array and has no attributes"));
        }
        if self.scope.iter().any(|s| s.0 == name) {
            return Err(self.problem(Fault::Name, format!("there is a '{name}' already")));
        }
        self.scope.push((name.clone(), self.locals.len()));
        self.locals.push(Var { name, ty, array: None, konst: !ty.value(), by_ref: by_ref && !known, range: None });
        Ok(())
    }
    // -------------------------------------------------------------- statements
    fn block(&mut self) -> Res<Vec<S>> {
        self.deeper(|p| {
            let seen = p.scope.len();
            let mut v = vec![];
            while !p.eat("}") {
                if p.at().t == T::End {
                    return Err(p.problem(Fault::Syntax, "'}' is missing at the end"));
                }
                p.statement(&mut v)?
            }
            p.scope.truncate(seen);
            Ok(v)
        })
    }
    /// A block, or one statement.
    fn body(&mut self) -> Res<Vec<S>> {
        if self.eat("{") {
            return self.block();
        }
        self.deeper(|p| {
            let seen = p.scope.len();
            let mut v = vec![];
            p.statement(&mut v)?;
            p.scope.truncate(seen);
            Ok(v)
        })
    }
    fn statement(&mut self, out: &mut Vec<S>) -> Res<()> {
        self.grow()?;
        if self.eat(";") {
            return Ok(());
        }
        if self.eat("{") {
            let b = self.block()?;
            out.push(S::Block(b));
            return Ok(());
        }
        let at = self.i;
        match self.word().map(str::to_string).as_deref() {
            Some("if") => {
                self.i += 1;
                self.eat_word("constexpr");
                self.need("(")?;
                let c = self.truth()?;
                self.need(")")?;
                let a = self.body()?;
                let b = if self.eat_word("else") { self.body()? } else { vec![] };
                out.push(S::If(c, a, b))
            }
            Some("for") => {
                let s = self.repeat()?;
                out.push(s)
            }
            Some(w @ ("while" | "do" | "goto" | "switch")) => return Err(self.problem(Fault::Syntax, format!("{w}: what is repeated has an end that is known: for (int i = 0; i < 16; i++)"))),
            Some(w @ ("break" | "continue")) => {
                if self.loops == 0 {
                    return Err(self.problem(Fault::Syntax, format!("{w} stands in a loop")));
                }
                out.push(if w == "break" { S::Break } else { S::Continue });
                self.i += 1;
                self.need(";")?
            }
            Some("return") => {
                self.i += 1;
                let x = if self.is(";") {
                    if self.ret != Ty::Void {
                        return Err(self.problem(Fault::Type, format!("a {} is wanted behind return", self.ret)));
                    }
                    None
                } else {
                    if self.ret == Ty::Void {
                        return Err(self.problem(Fault::Type, "this function gives nothing"));
                    }
                    let (at, ret) = (self.i, self.ret);
                    let x = self.expr()?;
                    Some(self.coerce(x, ret, at)?)
                };
                out.push(S::Return(x));
                self.need(";")?
            }
            Some("const" | "constexpr" | "thread" | "auto") => {
                self.declare(out)?;
                self.need(";")?
            }
            Some(w) if Ty::named(w).is_some() && matches!(self.peek(1), T::Name(_) | T::Sym("*" | "&")) => {
                self.declare(out)?;
                self.need(";")?
            }
            Some(w) if RESERVED.contains(&w) => return Err(self.problem(Fault::Syntax, format!("'{w}' cannot stand here"))),
            Some(w) if matches!(self.peek(1), T::Sym("(")) => {
                let Some(k) = self.names.get(w).copied() else { return Err(self.there(at, Fault::Name, format!("'{w}' gives something that nobody takes, or is no function"))) };
                self.i += 1;
                let x = self.call(k)?;
                out.push(S::Do(x));
                self.need(";")?
            }
            _ => {
                let s = self.assign()?;
                out.push(s);
                self.need(";")?
            }
        }
        Ok(())
    }
    fn declare(&mut self, out: &mut Vec<S>) -> Res<()> {
        let mut konst = false;
        while let Some(w @ ("const" | "constexpr" | "thread")) = self.word() {
            konst |= w != "thread";
            self.i += 1
        }
        let given = if self.eat_word("auto") { None } else { Some(self.ty()?) };
        if self.is("*") || self.is("&") {
            return Err(self.problem(Fault::Syntax, "there are no pointers and no references to locals"));
        }
        if let Some(t) = given.filter(|t| !t.value()) {
            return Err(self.problem(Fault::Type, format!("a local is made of numbers, not a {t}")));
        }
        loop {
            let at = self.i;
            let name = self.name("a local")?;
            let array = self.array_len()?;
            let mut range = None;
            let (ty, s) = match (self.eat("="), given) {
                (true, None) => {
                    let x = self.expr()?;
                    if !x.ty.value() {
                        return Err(self.there(at, Fault::Type, "auto takes a value"));
                    }
                    range = x.range;
                    (x.ty, S::Let(self.locals.len(), Some(x)))
                }
                (false, None) => return Err(self.there(at, Fault::Syntax, "auto takes the type of what it is set to")),
                (true, Some(t)) => {
                    let mut l = self.list(t, array)?;
                    if array.is_some() {
                        (t, S::Array(self.locals.len(), l))
                    } else {
                        range = l[0].range;
                        (t, S::Let(self.locals.len(), l.pop()))
                    }
                }
                (false, Some(t)) if konst => return Err(self.there(at, Fault::Syntax, format!("'{name}' is const and is set nowhere: const {t} {name} = ..."))),
                (false, Some(t)) if array.is_some() => (t, S::Array(self.locals.len(), vec![])),
                (false, Some(t)) => (t, S::Let(self.locals.len(), None)),
            };
            let k = self.local(name, ty, array, konst, if konst { range } else { None }, at)?;
            if konst && matches!(&s, S::Let(_, Some(x)) if self.same(x)) {
                self.even.push(k)
            }
            out.push(s);
            if !self.eat(",") {
                return Ok(());
            }
        }
    }
    fn local(&mut self, name: String, ty: Ty, array: Option<usize>, konst: bool, range: Span, at: usize) -> Res<usize> {
        let k = self.locals.len();
        self.locals.push(Var { name: name.clone(), ty, array, konst, by_ref: false, range });
        let numbers: usize = self.locals.iter().map(|v| v.ty.n() * v.array.unwrap_or(1)).sum();
        if k > 512 || numbers > 4096 {
            return Err(self.there(at, Fault::Limit, "a function has at most 512 locals with 4096 numbers"));
        }
        self.scope.push((name, k));
        Ok(k)
    }
    fn repeat(&mut self) -> Res<S> {
        let at = self.i;
        self.i += 1;
        self.need("(")?;
        let seen = self.scope.len();
        const FORM: &str = "a loop is written for (int i = 0; i < 16; i++)";
        if !self.eat_word("int") {
            return Err(self.problem(Fault::Syntax, FORM));
        }
        let name_at = self.i;
        let name = self.name("what a loop counts with")?;
        self.need("=")?;
        let from = self.integer()?;
        self.need(";")?;
        let var = self.local(name.clone(), INT, None, true, None, name_at)?;
        if !self.eat_word(&name) {
            return Err(self.problem(Fault::Syntax, FORM));
        }
        let cmp = match &self.at().t {
            T::Sym("<") => Op::Lt,
            T::Sym("<=") => Op::Le,
            T::Sym(">") => Op::Gt,
            T::Sym(">=") => Op::Ge,
            _ => return Err(self.problem(Fault::Syntax, FORM)),
        };
        self.i += 1;
        let to = self.integer()?;
        self.need(";")?;
        let first = if self.eat("++") { Some(1) } else if self.eat("--") { Some(-1) } else { None };
        if !self.eat_word(&name) {
            return Err(self.problem(Fault::Syntax, FORM));
        }
        let step = match first {
            Some(s) => s,
            None if self.eat("++") => 1,
            None if self.eat("--") => -1,
            None => {
                let sign = if self.eat("+=") { 1 } else if self.eat("-=") { -1 } else { return Err(self.problem(Fault::Syntax, FORM)) };
                match self.at().t {
                    T::I(n, _) if (1..=65536).contains(&n) => {
                        self.i += 1;
                        sign * n
                    }
                    _ => return Err(self.problem(Fault::Syntax, "a step of a loop is a number that is written out")),
                }
            }
        };
        self.need(")")?;
        let up = matches!(cmp, Op::Lt | Op::Le);
        if up != (step > 0) {
            return Err(self.there(at, Fault::Limit, "this loop goes away from its end"));
        }
        let (Some(a), Some(b)) = (from.range, to.range) else {
            let which = if from.range.is_none() { "beginning" } else { "end" };
            return Err(self.there(at, Fault::Limit, format!("the {which} of this loop is not known: make it const and limit it, as in const int r = clamp(int(p.radius), 0, 32)")));
        };
        if a.iter().chain(&b).any(|v| v.abs() > 1e9) {
            return Err(self.there(at, Fault::Limit, "this loop counts too far"));
        }
        let far = if up { b[1] - a[0] } else { a[1] - b[0] };
        let far = far / step.unsigned_abs() as f64;
        let steps = match cmp {
            _ if far < 0.0 => 0,
            Op::Lt | Op::Gt => far.ceil() as u64,
            _ => far.floor() as u64 + 1,
        };
        if steps > MAX_STEPS {
            return Err(self.there(at, Fault::Limit, format!("this loop takes up to {steps} steps, at most {MAX_STEPS} are possible: limit its end")));
        }
        self.locals[var].range = Some([a[0].min(b[0]), a[1].max(b[1])]);
        if self.same(&from) {
            self.even.push(var)
        }
        self.counting.push(var);
        self.loops += 1;
        let body = self.body();
        self.loops -= 1;
        self.counting.pop();
        self.scope.truncate(seen);
        Ok(S::For { var, from, cmp, to, step, steps, body: body? })
    }
    fn integer(&mut self) -> Res<Ex> {
        let at = self.i;
        let x = self.expr()?;
        match x.ty {
            Ty::S(Int) => Ok(x),
            Ty::S(Uint) => self.coerce(x, INT, at),
            t => Err(self.there(at, Fault::Type, format!("a loop counts with an int, this is a {t}"))),
        }
    }
    fn assign(&mut self) -> Res<S> {
        let at = self.i;
        let first = if self.eat("++") { Some(Op::Add) } else if self.eat("--") { Some(Op::Sub) } else { None };
        let place = self.place()?;
        let one = |p: &mut Self, place: &Place, op| -> Res<S> {
            let whole = matches!(place.ty, Ty::S(Int | Uint | Float));
            if !whole {
                return Err(p.there(at, Fault::Type, "++ and -- count a number"));
            }
            let now = p.value_of(place)?;
            let n = p.make(INT, E::I(1), Some([1.0, 1.0]))?;
            let x = p.binary(op, now, n, at)?;
            let x = p.coerce(x, place.ty, at)?;
            Ok(S::Set(place.clone(), x))
        };
        if let Some(op) = first {
            return one(self, &place, op);
        }
        for (s, op) in [("++", Op::Add), ("--", Op::Sub)] {
            if self.eat(s) {
                return one(self, &place, op);
            }
        }
        let op = match &self.at().t {
            T::Sym("=") => None,
            T::Sym("+=") => Some(Op::Add),
            T::Sym("-=") => Some(Op::Sub),
            T::Sym("*=") => Some(Op::Mul),
            T::Sym("/=") => Some(Op::Div),
            T::Sym("%=") => Some(Op::Mod),
            T::Sym("&=") => Some(Op::BitAnd),
            T::Sym("|=") => Some(Op::BitOr),
            T::Sym("^=") => Some(Op::BitXor),
            T::Sym("<<=") => Some(Op::Shl),
            T::Sym(">>=") => Some(Op::Shr),
            _ => return Err(self.problem(Fault::Syntax, format!("'=' is missing before '{}'", self.said()))),
        };
        self.i += 1;
        let at = self.i;
        let mut x = self.expr()?;
        if let Some(op) = op {
            let now = self.value_of(&place)?;
            x = self.binary(op, now, x, at)?
        }
        let x = self.coerce(x, place.ty, at)?;
        Ok(S::Set(place, x))
    }
    fn place(&mut self) -> Res<Place> {
        let at = self.i;
        let Some(n) = self.word().map(str::to_string) else { return Err(self.problem(Fault::Syntax, format!("'{}' cannot stand here", self.said()))) };
        let Some(var) = self.scope.iter().rev().find(|s| s.0 == n).map(|s| s.1) else {
            let m = if self.consts.contains_key(&n) { format!("'{n}' is a constant") } else { format!("there is no '{n}' here") };
            return Err(self.there(at, Fault::Name, m));
        };
        if self.counting.contains(&var) {
            return Err(self.there(at, Fault::Type, format!("'{n}' is what the loop counts with: it is not set in it")));
        }
        if !self.locals[var].ty.value() {
            return Err(self.there(at, Fault::Type, format!("'{n}' is a {}: a kernel reads it, and gives its own pixel back", self.locals[var].ty)));
        }
        if self.locals[var].konst {
            return Err(self.there(at, Fault::Type, format!("'{n}' is const")));
        }
        self.i += 1;
        let mut ty = self.locals[var].ty;
        let mut array = self.locals[var].array;
        let mut path = vec![];
        loop {
            if self.eat("[") {
                let len = match (array.take(), ty) {
                    (Some(n), _) => n,
                    (None, Ty::V(s, n)) => {
                        ty = Ty::S(s);
                        n as usize
                    }
                    (None, Ty::M(c, r)) => {
                        ty = Ty::V(Float, r);
                        c as usize
                    }
                    _ => return Err(self.problem(Fault::Type, format!("a {ty} has no parts with numbers"))),
                };
                let i = self.index()?;
                path.push(Step::Index(i, len));
                continue;
            }
            if array.is_none() && self.eat(".") {
                let (parts, t) = self.swizzle(ty)?;
                if (1..parts.len()).any(|k| parts[..k].contains(&parts[k])) {
                    return Err(self.problem(Fault::Type, "a part is set once"));
                }
                ty = t;
                path.push(Step::Swizzle(parts));
                // (parts of parts are not set)
                break;
            }
            break;
        }
        if array.is_some() {
            return Err(self.there(at, Fault::Type, format!("'{n}' is an array: {n}[0]")));
        }
        Ok(Place { var, path, ty })
    }
    /// What stands at a place now.
    fn value_of(&mut self, p: &Place) -> Res<Ex> {
        let v = self.locals[p.var].clone();
        let mut path = p.path.iter();
        let mut x = match v.array {
            Some(len) => {
                let Some(Step::Index(i, _)) = path.next() else { return Err(self.problem(Fault::Type, "an array is no value")) };
                self.make(v.ty, E::Element { of: p.var, konst: false, index: Box::new(i.clone()), len }, None)?
            }
            None => self.make(v.ty, E::Local(p.var), None)?,
        };
        for s in path {
            x = match s {
                Step::Index(i, _) => {
                    let t = match x.ty {
                        Ty::M(_, r) => Ty::V(Float, r),
                        t => Ty::S(t.scalar().unwrap_or(Float)),
                    };
                    self.make(t, E::At(Box::new(x), Box::new(i.clone())), None)?
                }
                Step::Swizzle(k) => {
                    let t = Ty::of(x.ty.scalar().unwrap_or(Float), k.len());
                    self.make(t, E::Swizzle(Box::new(x), k.clone()), None)?
                }
            }
        }
        Ok(x)
    }
    fn index(&mut self) -> Res<Ex> {
        let at = self.i;
        let x = self.expr()?;
        self.need("]")?;
        match x.ty {
            Ty::S(Int) => Ok(x),
            Ty::S(Uint) => self.coerce(x, INT, at),
            t => Err(self.there(at, Fault::Type, format!("what is counted is counted with an int, this is a {t}"))),
        }
    }
    fn swizzle(&mut self, ty: Ty) -> Res<(Vec<u8>, Ty)> {
        let at = self.i;
        let (Some(w), Ty::V(s, n)) = (self.word().map(str::to_string), ty) else { return Err(self.there(at, Fault::Type, format!("a {ty} has no part '{}'", self.said()))) };
        for set in ["xyzw", "rgba"] {
            let v: Option<Vec<u8>> = w.chars().map(|c| set.find(c).map(|k| k as u8).filter(|k| *k < n)).collect();
            if let Some(v) = v.filter(|v| (1..=4).contains(&v.len())) {
                self.i += 1;
                let t = Ty::of(s, v.len());
                return Ok((v, t));
            }
        }
        Err(self.there(at, Fault::Name, format!("a {ty} has no part '{w}'")))
    }
    // -------------------------------------------------------------- expressions
    fn truth(&mut self) -> Res<Ex> {
        let at = self.i;
        let x = self.expr()?;
        self.as_truth(x, at)
    }
    fn as_truth(&mut self, x: Ex, at: usize) -> Res<Ex> {
        match x.ty {
            Ty::S(_) => self.coerce(x, BOOL, at),
            t => Err(self.there(at, Fault::Type, format!("yes or no is wanted here, this is a {t} (any() and all() make one of several)"))),
        }
    }
    fn expr(&mut self) -> Res<Ex> {
        self.deeper(|p| {
            let at = p.i;
            let c = p.level(0)?;
            if !p.eat("?") {
                return Ok(c);
            }
            let c = p.as_truth(c, at)?;
            let a_at = p.i;
            let a = p.expr()?;
            p.need(":")?;
            let b_at = p.i;
            let b = p.expr()?;
            let t = p.common(a.ty, b.ty).ok_or_else(|| p.there(b_at, Fault::Type, format!("a {} or a {}: both are the same", a.ty, b.ty)))?;
            let (a, b) = (p.coerce(a, t, a_at)?, p.coerce(b, t, b_at)?);
            let r = a.range.zip(b.range).map(|(a, b)| [a[0].min(b[0]), a[1].max(b[1])]);
            p.make(t, E::Cond(Box::new(c), Box::new(a), Box::new(b)), r)
        })
    }
    /// The type that both can be.
    fn common(&self, a: Ty, b: Ty) -> Option<Ty> {
        if a == b && a.value() {
            return Some(a);
        }
        let scalar = |a: Scalar, b: Scalar| match (a, b) {
            (Float, _) | (_, Float) => Float,
            (Uint, _) | (_, Uint) => Uint,
            _ => Int,
        };
        match (a, b) {
            (Ty::S(a), Ty::S(b)) => Some(Ty::S(scalar(a, b))),
            (Ty::S(s), Ty::V(v, n)) | (Ty::V(v, n), Ty::S(s)) if s == v || v == Float || (s != Float && v != Bool) => Some(Ty::V(v, n)),
            _ => None,
        }
    }
    fn level(&mut self, l: usize) -> Res<Ex> {
        const LEVELS: [&[(&str, Op)]; 10] = [
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[("|", Op::BitOr)],
            &[("^", Op::BitXor)],
            &[("&", Op::BitAnd)],
            &[("==", Op::Eq), ("!=", Op::Ne)],
            &[("<", Op::Lt), ("<=", Op::Le), (">", Op::Gt), (">=", Op::Ge)],
            &[("<<", Op::Shl), (">>", Op::Shr)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Mod)],
        ];
        if l == LEVELS.len() {
            return self.unary();
        }
        let mut a = self.level(l + 1)?;
        loop {
            let Some(op) = LEVELS[l].iter().find(|o| self.is(o.0)).map(|o| o.1) else { return Ok(a) };
            let at = self.i;
            self.i += 1;
            let b = self.level(l + 1)?;
            a = self.binary(op, a, b, at)?
        }
    }
    fn binary(&mut self, op: Op, a: Ex, b: Ex, at: usize) -> Res<Ex> {
        let wrong = |s: &Self, a: Ty, b: Ty| s.there(at, Fault::Type, format!("a {a} and a {b} do not fit together here"));
        if matches!(op, Op::And | Op::Or) {
            let (a, b) = (self.as_truth(a, at)?, self.as_truth(b, at)?);
            return self.make(BOOL, E::Bin(op, Box::new(a), Box::new(b)), None);
        }
        // matrices
        if op == Op::Mul {
            let t = match (a.ty, b.ty) {
                (Ty::M(c, r), Ty::V(Float, n)) if n == c => Some(Ty::V(Float, r)),
                (Ty::V(Float, n), Ty::M(c, r)) if n == r => Some(Ty::V(Float, c)),
                (Ty::M(c, r), Ty::M(c2, r2)) if c == r2 => Some(Ty::M(c2, r)),
                _ => None,
            };
            if let Some(t) = t {
                return self.make(t, E::Bin(op, Box::new(a), Box::new(b)), None);
            }
            if let (Ty::M(..), Ty::S(_)) | (Ty::S(_), Ty::M(..)) = (a.ty, b.ty) {
                let (m, s) = if matches!(a.ty, Ty::M(..)) { (a, b) } else { (b, a) };
                let (t, s) = (m.ty, self.coerce(s, FLOAT, at)?);
                return self.make(t, E::Bin(op, Box::new(m), Box::new(s)), None);
            }
        }
        if let (Ty::M(..), Ty::M(..)) = (a.ty, b.ty) {
            if a.ty == b.ty && matches!(op, Op::Add | Op::Sub) {
                return self.make(a.ty, E::Bin(op, Box::new(a), Box::new(b)), None);
            }
            return Err(wrong(self, a.ty, b.ty));
        }
        let Some(mut t) = self.common(a.ty, b.ty) else { return Err(wrong(self, a.ty, b.ty)) };
        if matches!(t, Ty::M(..)) {
            return Err(wrong(self, a.ty, b.ty));
        }
        let whole = matches!(t.scalar(), Some(Int | Uint));
        if op.bits() && !whole || op == Op::Mod && t.scalar() == Some(Float) {
            let what = if op == Op::Mod { "% is of whole numbers; fmod is of floats" } else { "bits are of whole numbers" };
            return Err(self.there(at, Fault::Type, what));
        }
        // yes and no are counted as numbers
        if t.scalar() == Some(Bool) && !matches!(op, Op::Eq | Op::Ne) {
            if matches!(t, Ty::V(..)) {
                return Err(wrong(self, a.ty, b.ty));
            }
            t = INT
        }
        let (a, b) = (self.coerce(a, t, at)?, self.coerce(b, t, at)?);
        if op.compares() {
            return self.make(t.with(Bool), E::Bin(op, Box::new(a), Box::new(b)), None);
        }
        let r = span_of(op, a.range, b.range, whole);
        self.make(t, E::Bin(op, Box::new(a), Box::new(b)), r)
    }
    fn unary(&mut self) -> Res<Ex> {
        let at = self.i;
        for s in ["-", "+", "!", "~"] {
            if !self.eat(s) {
                continue;
            }
            return self.deeper(|p| {
                let x = p.unary()?;
                match (s, x.ty) {
                    ("+", t) if t.value() => Ok(x),
                    ("-", Ty::M(..)) => p.make(x.ty, E::Neg(Box::new(x)), None),
                    ("-", Ty::S(Int | Float) | Ty::V(Int | Float, _)) => {
                        let r = x.range.map(|r| [-r[1], -r[0]]);
                        // (a number that is written)
                        match x.e {
                            E::F(v) => p.make(x.ty, E::F(-v), r),
                            E::I(v) => p.make(x.ty, E::I(-v), r),
                            _ => p.make(x.ty, E::Neg(Box::new(x)), r),
                        }
                    }
                    ("!", Ty::S(_)) => {
                        let x = p.as_truth(x, at)?;
                        p.make(BOOL, E::Not(Box::new(x)), None)
                    }
                    ("!", Ty::V(Bool, _)) => p.make(x.ty, E::Not(Box::new(x)), None),
                    ("~", Ty::S(Int | Uint) | Ty::V(Int | Uint, _)) => p.make(x.ty, E::Inv(Box::new(x)), None),
                    (s, t) => Err(p.there(at, Fault::Type, format!("there is no {s} of a {t}"))),
                }
            });
        }
        if self.is("++") || self.is("--") {
            return Err(self.problem(Fault::Syntax, "++ and -- stand by themselves"));
        }
        if self.is("*") || self.is("&") {
            return Err(self.problem(Fault::Syntax, "there are no pointers"));
        }
        self.postfix()
    }
    fn postfix(&mut self) -> Res<Ex> {
        let mut x = self.primary()?;
        loop {
            if self.eat(".") {
                let (k, t) = self.swizzle(x.ty)?;
                let r = x.range;
                x = self.make(t, E::Swizzle(Box::new(x), k), r)?
            } else if self.eat("[") {
                let t = match x.ty {
                    Ty::V(s, _) => Ty::S(s),
                    Ty::M(_, r) => Ty::V(Float, r),
                    t => return Err(self.problem(Fault::Type, format!("a {t} has no parts with numbers"))),
                };
                let i = self.index()?;
                let r = x.range;
                x = self.make(t, E::At(Box::new(x), Box::new(i)), r)?
            } else if self.is("++") || self.is("--") {
                return Err(self.problem(Fault::Syntax, "++ and -- stand by themselves"));
            } else if self.is("->") || self.is("::") {
                return Err(self.problem(Fault::Syntax, format!("'{}' is not of the language of plug-ins", self.said())));
            } else {
                return Ok(x);
            }
        }
    }
    fn primary(&mut self) -> Res<Ex> {
        let at = self.i;
        match self.at().t.clone() {
            T::F(v) => {
                self.i += 1;
                self.make(FLOAT, E::F(v), Some([v, v]))
            }
            T::I(v, u) => {
                self.i += 1;
                self.make(Ty::S(if u { Uint } else { Int }), E::I(v), Some([v as f64, v as f64]))
            }
            T::Sym("(") => {
                // (float)x
                if let T::Name(n) = self.peek(1)
                    && let Some(t) = Ty::named(n)
                    && matches!(self.peek(2), T::Sym(")"))
                {
                    self.i += 3;
                    let x = self.deeper(Self::unary)?;
                    return self.constructed(t, vec![x], at);
                }
                self.i += 1;
                let x = self.expr()?;
                self.need(")")?;
                Ok(x)
            }
            T::Name(n) => self.named(n, at),
            _ => Err(self.problem(Fault::Syntax, format!("'{}' cannot stand here", self.said()))),
        }
    }
    fn arguments(&mut self) -> Res<Vec<Ex>> {
        self.need("(")?;
        let mut v = vec![];
        while !self.is(")") {
            if !v.is_empty() {
                self.need(",")?
            }
            v.push(self.expr()?)
        }
        self.need(")")?;
        Ok(v)
    }
    fn named(&mut self, n: String, at: usize) -> Res<Ex> {
        let calls = matches!(self.peek(1), T::Sym("("));
        self.i += 1;
        if n == "true" || n == "false" {
            return self.make(BOOL, E::B(n == "true"), None);
        }
        if let Some((_, v)) = NAMED.iter().find(|x| x.0 == n) {
            return self.make(FLOAT, E::F(*v), Some([*v, *v]));
        }
        if let Some(t) = Ty::named(&n) {
            let v = self.arguments()?;
            return self.constructed(t, v, at);
        }
        if !calls && let Some(k) = self.scope.iter().rev().find(|s| s.0 == n).map(|s| s.1) {
            return self.variable(k, at);
        }
        if !calls && let Some(k) = self.consts.get(&n).copied() {
            let c = self.p.constants[k].clone();
            let r = span_list(&c.values);
            if let Some(len) = c.array {
                if !self.eat("[") {
                    return Err(self.there(at, Fault::Type, format!("'{n}' is an array: {n}[0]")));
                }
                let i = self.index()?;
                return self.make(c.ty, E::Element { of: k, konst: true, index: Box::new(i), len }, r);
            }
            return self.make(c.ty, E::Const(k), r);
        }
        if calls {
            if let Some(k) = self.names.get(&n).copied() {
                let x = self.call(k)?;
                if x.ty == Ty::Void {
                    return Err(self.there(at, Fault::Type, format!("{n} gives nothing")));
                }
                if let E::Call(_, v) = &x.e
                    && v.iter().zip(&self.p.functions[k].locals).any(|(a, l)| matches!(a, Arg::Var(_)) && l.by_ref)
                {
                    return Err(self.there(at, Fault::Syntax, format!("{n} sets what it is given: it stands by itself")));
                }
                return Ok(x);
            }
            return self.built_in(&n, at);
        }
        let m = if self.names.contains_key(&n) { format!("'{n}' is a function: {n}(...)") } else { format!("there is no '{n}' here") };
        Err(self.there(at, Fault::Name, m))
    }
    fn variable(&mut self, k: usize, at: usize) -> Res<Ex> {
        let v = self.locals[k].clone();
        if let Some(len) = v.array {
            if !self.eat("[") {
                return Err(self.there(at, Fault::Type, format!("'{0}' is an array: {0}[0]", v.name)));
            }
            let i = self.index()?;
            return self.make(v.ty, E::Element { of: k, konst: false, index: Box::new(i), len }, None);
        }
        match v.ty {
            Ty::Pixel | Ty::Params => {
                if !self.eat(".") {
                    return Err(self.there(at, Fault::Type, format!("'{}' is a {}: what of it?", v.name, v.ty)));
                }
                let f_at = self.i;
                let Some(w) = self.word().map(str::to_string) else { return Err(self.problem(Fault::Syntax, "a name is missing behind the point")) };
                let (known, e, t, r) = if v.ty == Ty::Pixel {
                    let i = PIXEL.iter().position(|p| p.0 == w);
                    (i.is_some(), E::Pixel(i.unwrap_or(0)), i.map_or(FLOAT, |i| PIXEL[i].1), i.map(|i| PIXEL[i].3))
                } else {
                    let i = self.p.fields.iter().position(|p| p.name == w);
                    (i.is_some(), E::Param(i.unwrap_or(0)), i.map_or(FLOAT, |i| self.p.fields[i].ty), i.map(|i| self.p.fields[i].range))
                };
                if !known {
                    let have: Vec<&str> = if v.ty == Ty::Pixel { PIXEL.iter().map(|p| p.0).collect() } else { self.p.fields.iter().map(|p| p.name.as_str()).collect() };
                    return Err(self.there(f_at, Fault::Name, format!("there is no '{w}' in {}: {}", v.ty, if have.is_empty() { "the plug-in has no parameters".into() } else { have.join(", ") })));
                }
                self.i += 1;
                self.make(t, e, r)
            }
            Ty::Picture => {
                if !self.eat(".") {
                    return Err(self.there(at, Fault::Type, format!("'{0}' is a Picture: {0}.sample(at.uv)", v.name)));
                }
                let Some(w) = self.word().map(str::to_string) else { return Err(self.problem(Fault::Syntax, "a name is missing behind the point")) };
                let Some(r) = READS.iter().find(|r| r.0 == w || (w == "get_height" && r.1 == Read::Height)).map(|r| r.1) else {
                    return Err(self.problem(Fault::Name, format!("a Picture has no '{w}': {}", READS.map(|r| r.0).join(", "))));
                };
                self.i += 1;
                let a_at = self.i;
                let mut a = self.arguments()?;
                let wants = match r {
                    Read::Width | Read::Height => None,
                    Read::Exact => Some(Ty::V(Int, 2)),
                    _ => Some(Ty::V(Float, 2)),
                };
                if a.len() != wants.is_some() as usize {
                    return Err(self.there(a_at, Fault::Arguments, format!("{w} takes {}", wants.map_or("nothing".into(), |t| format!("one {t}")))));
                }
                let (t, range) = if wants.is_some() { (Ty::V(Float, 4), None) } else { (INT, Some([1.0, 16384.0])) };
                let a = match (wants, a.pop()) {
                    // (read(uint2) is what Metal has)
                    (Some(want), Some(x)) if want == Ty::V(Int, 2) && x.ty == Ty::V(Uint, 2) => vec![self.make(want, E::Conv(Box::new(x)), None)?],
                    (Some(want), Some(x)) => vec![self.coerce(x, want, a_at)?],
                    _ => vec![],
                };
                self.make(t, E::Read(r, k, a), range)
            }
            t => self.make(t, E::Local(k), v.range),
        }
    }
    fn constructed(&mut self, t: Ty, v: Vec<Ex>, at: usize) -> Res<Ex> {
        if !t.value() {
            return Err(self.there(at, Fault::Type, format!("a {t} is not made by a kernel")));
        }
        if let Some(x) = v.iter().find(|x| !x.ty.value()) {
            return Err(self.there(at, Fault::Type, format!("a {t} is not made of a {}", x.ty)));
        }
        let r = v.iter().map(|x| x.range).reduce(|a, b| a.zip(b).map(|(a, b)| [a[0].min(b[0]), a[1].max(b[1])])).flatten();
        match (t, v.as_slice()) {
            (Ty::S(_), [x]) if matches!(x.ty, Ty::S(_)) => {
                let x = v.into_iter().next().expect("one");
                self.coerce(x, t, at)
            }
            (Ty::V(s, n), [x]) if matches!(x.ty, Ty::V(_, m) if m == n) => {
                if x.ty == t {
                    return Ok(v.into_iter().next().expect("one"));
                }
                let whole = x.ty.scalar() == Some(Float) && s != Float;
                let r = if s == Bool { None } else { r.map(|r| if whole { [r[0].trunc(), r[1].trunc()] } else { r }) };
                let x = v.into_iter().next().expect("one");
                self.make(t, E::Conv(Box::new(x)), r)
            }
            (Ty::V(s, _), [x]) if matches!(x.ty, Ty::S(_)) => {
                let x = v.into_iter().next().expect("one");
                let x = self.coerce(x, Ty::S(s), at)?;
                let r = x.range;
                self.make(t, E::Conv(Box::new(x)), r)
            }
            (Ty::V(s, n), l) if l.iter().all(|x| matches!(x.ty, Ty::S(_) | Ty::V(..))) && l.iter().map(|x| x.ty.n()).sum::<usize>() == n as usize => {
                let mut parts = vec![];
                for x in v {
                    let to = x.ty.with(s);
                    parts.push(match x.ty {
                        Ty::S(_) => self.coerce(x, to, at)?,
                        have if have == to => x,
                        _ => {
                            let r = x.range;
                            self.make(to, E::Conv(Box::new(x)), r)?
                        }
                    })
                }
                let r = if s == Bool { None } else { parts.iter().map(|x| x.range).reduce(|a, b| a.zip(b).map(|(a, b)| [a[0].min(b[0]), a[1].max(b[1])])).flatten() };
                self.make(t, E::Make(parts), r)
            }
            (Ty::M(c, r), l) if l.len() == 1 && matches!(l[0].ty, Ty::S(_)) || l.len() == c as usize && l.iter().all(|x| x.ty == Ty::V(Float, r)) || l.len() == t.n() && l.iter().all(|x| matches!(x.ty, Ty::S(_))) => {
                let mut parts = vec![];
                for x in v {
                    let to = x.ty.with(Float);
                    parts.push(self.coerce(x, to, at)?)
                }
                self.make(t, E::Make(parts), None)
            }
            _ => Err(self.there(at, Fault::Arguments, format!("a {t} is not made of ({})", v.iter().map(|x| x.ty.to_string()).collect::<Vec<_>>().join(", ")))),
        }
    }
    fn built_in(&mut self, n: &str, at: usize) -> Res<Ex> {
        let v = self.arguments()?;
        let count = |s: &Self, want: usize| -> Res<()> {
            if v.len() == want { Ok(()) } else { Err(s.there(at, Fault::Arguments, format!("{n} takes {want}, not {}", v.len()))) }
        };
        match n {
            "select" => {
                count(self, 3)?;
                let mut it = v.into_iter();
                let (a, b, c) = (it.next().expect("3"), it.next().expect("3"), it.next().expect("3"));
                let t = self.common(a.ty, b.ty).ok_or_else(|| self.there(at, Fault::Type, "what select chooses from is the same"))?;
                let t = match (t, c.ty) {
                    (Ty::S(s), Ty::V(Bool, k)) => Ty::V(s, k),
                    (t, _) => t,
                };
                let (a, b) = (self.coerce(a, t, at)?, self.coerce(b, t, at)?);
                let c = self.coerce(c, t.with(Bool), at)?;
                let r = a.range.zip(b.range).map(|(a, b)| [a[0].min(b[0]), a[1].max(b[1])]);
                return self.make(t, E::Select(Box::new(a), Box::new(b), Box::new(c)), r);
            }
            "transpose" | "determinant" => {
                count(self, 1)?;
                let x = v.into_iter().next().expect("one");
                return match x.ty {
                    Ty::M(c, r) if n == "transpose" => self.make(Ty::M(r, c), E::Transpose(Box::new(x)), None),
                    Ty::M(c, r) if c == r => self.make(FLOAT, E::Determinant(Box::new(x)), None),
                    t => Err(self.there(at, Fault::Type, format!("{n} is of a matrix, not of a {t}"))),
                };
            }
            _ => {}
        }
        let Some(k) = FUNS.iter().position(|f| f.0 == n) else {
            let near = FUNS.iter().map(|f| f.0).chain(self.names.keys().map(String::as_str)).filter(|f| f.starts_with(&n[..n.len().min(3)])).take(6).collect::<Vec<_>>();
            return Err(self.there(at, Fault::Name, format!("there is no function '{n}' here{}", if near.is_empty() { String::new() } else { format!(". Similar: {}", near.join(", ")) })));
        };
        let Fun(_, args, form, ..) = FUNS[k];
        count(self, args)?;
        let spans: Vec<Span> = v.iter().map(|x| x.range).collect();
        let (parts, t) = match form {
            Form::Exact(wants, gives) => {
                let mut p = vec![];
                for (x, w) in v.into_iter().zip(wants) {
                    p.push(self.coerce(x, *w, at)?)
                }
                (p, gives)
            }
            Form::Truth => match v[0].ty {
                Ty::V(Bool, _) => (v, BOOL),
                t => return Err(self.there(at, Fault::Type, format!("{n} is of bool2 to bool4, not of a {t}"))),
            },
            _ => {
                // one type for all of them: the widest one
                let mut t = v[0].ty;
                for x in &v[1..] {
                    t = self.common(t, x.ty).ok_or_else(|| self.there(at, Fault::Type, format!("{n}: a {t} and a {} do not fit together", x.ty)))?
                }
                if t.scalar() == Some(Bool) || form != Form::Any || t.scalar().is_none() {
                    t = t.with(Float)
                }
                if matches!(t, Ty::M(..)) || !t.value() {
                    return Err(self.there(at, Fault::Type, format!("{n} is not of a {t}")));
                }
                if matches!(form, Form::One | Form::Whole) && !matches!(t, Ty::V(..)) {
                    return Err(self.there(at, Fault::Type, format!("{n} is of float2 to float4, not of a {t}")));
                }
                let mut p = vec![];
                for x in v {
                    // (whole vectors are not changed into others unasked)
                    if matches!(x.ty, Ty::V(s, _) if Some(s) != t.scalar()) {
                        return Err(self.there(at, Fault::Type, format!("{n}: a {} is no {t}; {t}(...) makes one of it", x.ty)));
                    }
                    p.push(self.coerce(x, t, at)?)
                }
                (p, if form == Form::One { FLOAT } else { t })
            }
        };
        let r = span_fun(n, &spans).map(|r| if t.scalar() == Some(Float) { r } else { [r[0].floor(), r[1].ceil()] });
        self.make(t, E::Fun(k, parts), r)
    }
    fn call(&mut self, k: usize) -> Res<Ex> {
        let f = self.p.functions[k].clone();
        self.need("(")?;
        let mut out = vec![];
        for (j, a) in f.locals[..f.args].iter().enumerate() {
            if j > 0 {
                self.need(",")?
            }
            let x_at = self.i;
            if a.ty.value() && !a.by_ref {
                let x = self.expr()?;
                out.push(Arg::Value(self.coerce(x, a.ty, x_at)?));
                continue;
            }
            // something by its name
            let v = self.word().and_then(|w| self.scope.iter().rev().find(|s| s.0 == w)).map(|s| s.1).filter(|_| matches!(self.peek(1), T::Sym("," | ")")));
            let Some(v) = v.filter(|v| self.locals[*v].ty == a.ty && self.locals[*v].array.is_none()) else {
                let what = if a.by_ref { format!("{} sets its argument '{}': a local {} by its name is wanted", f.name, a.name, a.ty) } else { format!("the {} of this function is wanted here", a.ty) };
                return Err(self.there(x_at, Fault::Type, what));
            };
            if a.by_ref && (self.locals[v].konst || self.counting.contains(&v)) {
                return Err(self.there(x_at, Fault::Type, format!("'{}' is not set by anybody", self.locals[v].name)));
            }
            self.i += 1;
            out.push(if a.ty.value() || a.ty == Ty::Picture { Arg::Var(v) } else { Arg::Known })
        }
        if !self.is(")") {
            return Err(self.problem(Fault::Arguments, format!("{} takes {}", f.name, f.args)));
        }
        self.i += 1;
        self.called.push(k);
        self.make(f.ret, E::Call(k, out), None)
    }
    // -------------------------------------------------------------- what it costs
    /// The same for every pixel: numbers, what the plug-in is set to, what loops count with, and what is made of those.
    fn same(&self, x: &Ex) -> bool {
        match &x.e {
            E::F(_) | E::I(_) | E::B(_) | E::Const(_) | E::Param(_) => true,
            E::Local(k) => self.even.contains(k),
            E::Pixel(k) => !matches!(PIXEL[*k].0, "uv" | "position"),
            E::Call(..) | E::Read(..) => false,
            E::Element { konst, index, .. } => *konst && self.same(index),
            E::Neg(a) | E::Not(a) | E::Inv(a) | E::Conv(a) | E::Transpose(a) | E::Determinant(a) | E::Swizzle(a, _) => self.same(a),
            E::Bin(_, a, b) | E::At(a, b) => self.same(a) && self.same(b),
            E::Cond(a, b, c) | E::Select(a, b, c) => self.same(a) && self.same(b) && self.same(c),
            E::Make(v) | E::Fun(_, v) => v.iter().all(|x| self.same(x)),
        }
    }
    /// Numbers of locals that are there at a time, arrays apart.
    fn live(&self, l: &[S]) -> u64 {
        let (mut now, mut most) = (0, 0);
        for s in l {
            let inner = match s {
                S::Let(k, _) => {
                    now += self.locals[*k].ty.n() as u64;
                    0
                }
                S::If(_, a, b) => self.live(a).max(self.live(b)),
                S::For { body, .. } => 1 + self.live(body),
                S::Block(v) => self.live(v),
                _ => 0,
            };
            most = most.max(now + inner)
        }
        most
    }
    /// A place of an array of locals that is read or set.
    fn element(&self, of: usize, len: usize, index: &Ex) -> Part {
        let bytes = 4 * self.locals.get(of).map_or(1, |v| v.ty.n()) as u64;
        self.cost(index).plus(Part { work: place_in(len), out: 1, kept: if self.same(index) { bytes } else { 16 * bytes }, ..Default::default() })
    }
    fn cost(&self, x: &Ex) -> Part {
        let n = (x.ty.n() as u64).max(1);
        let one = |work| Part { work, out: 1, ..Default::default() };
        let sum = |v: &[&Ex], own: u64| v.iter().map(|x| self.cost(x)).fold(one(own), Part::plus);
        let out = |out: u64| Part { out, ..Default::default() };
        let whole = |t: Ty| matches!(t.scalar(), Some(Int | Uint));
        // a number that is written out
        let written = |x: &Ex| {
            let x = if let E::Conv(a) = &x.e { a } else { x };
            matches!(x.e, E::F(_) | E::I(_))
        };
        match &x.e {
            E::F(_) | E::I(_) | E::B(_) | E::Const(_) | E::Pixel(_) => one(0),
            E::Local(_) => Part { held: n, ..one(0) },
            E::Param(_) => one(match x.ty.scalar() {
                Some(Int | Uint) => 11,
                Some(Bool) => 2,
                _ => 0,
            }),
            E::Element { konst: true, index, .. } => sum(&[index], 8 + 22 * n),
            E::Element { of, index, len, .. } => self.element(*of, *len, index),
            E::Neg(a) | E::Not(a) | E::Inv(a) => sum(&[a], if whole(x.ty) { 2 * n } else { n }),
            E::Conv(a) => {
                let each = match (a.ty.scalar(), x.ty.scalar()) {
                    (Some(Float), Some(Int | Uint)) => 11,
                    (Some(Int | Uint), Some(Float)) => 7,
                    (a, b) if a == b => 0,
                    _ => 2,
                };
                // (one number is changed once, whatever it becomes)
                sum(&[a], each * (a.ty.n() as u64).clamp(1, n))
            }
            E::Swizzle(a, k) => match &a.e {
                E::Local(_) => Part { held: k.len() as u64, ..one(0) },
                _ => sum(&[a], 0),
            },
            E::At(a, b) if written(b) => sum(&[a, b], 0),
            E::At(a, b) if matches!(a.ty, Ty::M(..)) => sum(&[a, b], 2 * COMPONENT + 4).plus(out(COLUMN_OUT)),
            E::At(a, b) => sum(&[a, b], COMPONENT),
            E::Bin(..) => {
                // what is joined to the left is walked, not nested
                let (mut y, mut c) = (x, Part::default());
                while let E::Bin(o, a, b) = &y.e {
                    let m = match (a.ty, b.ty) {
                        (Ty::M(c, r), Ty::M(d, _)) if *o == Op::Mul => 2 * c as u64 * r as u64 * d as u64,
                        (Ty::M(c, r), _) | (_, Ty::M(c, r)) => c as u64 * r as u64,
                        _ => a.ty.n().max(b.ty.n()).max(1) as u64,
                    };
                    let each = match (o, whole(a.ty)) {
                        (Op::Div | Op::Mod, true) => if written(b) { DIVIDED_BY_NUMBER } else { DIVIDED },
                        (Op::Div | Op::Mod, false) => if written(b) { 2 } else { 7 },
                        (Op::Mul, true) => 4,
                        (Op::Shl | Op::Shr, _) => 7,
                        (Op::Add | Op::Sub, true) => 2,
                        (o, _) if o.compares() => 2,
                        _ => 1,
                    };
                    let more = match (a.ty, b.ty, o) {
                        (Ty::M(..), _, Op::Mul) | (_, Ty::M(..), Op::Mul) => TIMES_OUT * (a.ty.n().max(b.ty.n()) as u64),
                        (Ty::M(..), _, _) | (_, Ty::M(..), _) => PLUS_OUT * (a.ty.n().max(b.ty.n()) as u64),
                        (_, _, Op::Mul) if whole(a.ty) => 2 * m,
                        _ => 0,
                    };
                    c = c.plus(self.cost(b)).plus(one(m * each)).plus(out(more));
                    y = a
                }
                c.plus(self.cost(y))
            }
            E::Cond(a, b, c) | E::Select(a, b, c) => sum(&[a, b, c], 2 * n),
            E::Make(v) => sum(&v.iter().collect::<Vec<_>>(), 0),
            E::Transpose(a) => sum(&[a], n).plus(out(TURNED_OUT * n)),
            E::Determinant(a) => {
                let size = if let Ty::M(c, _) = a.ty { c as usize } else { 4 };
                sum(&[a], 4 * a.ty.n() as u64).plus(out(DETERMINANT_OUT[size.clamp(2, 4) - 2]))
            }
            E::Fun(k, v) => {
                let each = matches!(FUNS[*k].2, Form::Each | Form::Any);
                let times = if each { n } else { 1 };
                sum(&v.iter().collect::<Vec<_>>(), FUNS[*k].3 * times).plus(out(super::types::written(FUNS[*k].0) * times))
            }
            E::Call(k, v) => {
                let a = v.iter().filter_map(|a| if let Arg::Value(x) = a { Some(self.cost(x)) } else { None }).fold(one(2), Part::plus);
                a.plus(self.p.functions[*k].part)
            }
            E::Read(r, _, v) => {
                let reads = !matches!(r, Read::Width | Read::Height) as u64;
                let c = sum(&v.iter().collect::<Vec<_>>(), 8 * reads);
                Part { reads: c.reads + reads, ..c }
            }
        }
    }
    /// What is set: how many of its numbers, where they lie, and what it takes to find the place.
    fn set(&self, p: &Place) -> Part {
        let v = &self.locals[p.var];
        let mut c = Part { held: if v.array.is_some() { 0 } else { p.ty.n() as u64 }, ..Default::default() };
        for (i, s) in p.path.iter().enumerate() {
            let Step::Index(x, _) = s else { continue };
            c = c.plus(match v.array {
                Some(len) if i == 0 => self.element(p.var, len, x),
                _ if matches!(x.e, E::I(_)) => Part::default(),
                _ if matches!(v.ty, Ty::M(..)) => self.cost(x).plus(Part { work: 2 * SET_COMPONENT, out: 1 + SET_COLUMN_OUT, ..Default::default() }),
                _ => self.cost(x).plus(Part { work: SET_COMPONENT, out: 1, ..Default::default() }),
            })
        }
        c
    }
    fn cost_of(&self, l: &[S]) -> Part {
        let one = Part { work: 1, out: 1, ..Default::default() };
        l.iter().fold(Part::default(), |sum, s| {
            sum.plus(match s {
                S::Let(k, x) => Part { held: self.locals[*k].ty.n() as u64, ..one }.plus(x.as_ref().map_or(Part::default(), |x| self.cost(x))),
                S::Return(x) => x.as_ref().map_or(one, |x| self.cost(x).plus(one)),
                // (all of it is set, one place after the other)
                S::Array(k, v) => {
                    let all = &self.locals[*k];
                    let n = (all.ty.n() * all.array.unwrap_or(1)) as u64;
                    v.iter().map(|x| self.cost(x)).fold(Part { work: 1 + n, kept: 4 * n, ..one }, Part::plus)
                }
                S::Set(p, x) => self.cost(x).plus(one).plus(self.set(p)),
                S::If(c, a, b) => self.cost(c).plus(self.cost_of(a)).plus(self.cost_of(b)).plus(Part { work: 4, ..one }),
                S::For { from, to, steps, body, .. } => self.cost(from).plus(self.cost_of(body).plus(self.cost(to)).plus(Part { work: 3, held: 1, ..one }).times(*steps)).plus(one),
                S::Break | S::Continue => one,
                S::Do(x) => self.cost(x),
                S::Block(v) => self.cost_of(v),
            })
        })
    }
}
fn span_list(v: &[f64]) -> Span {
    let (a, b) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, x| (m.0.min(*x), m.1.max(*x)));
    (a <= b).then_some([a, b])
}
/// Every way through it ends with a value.
fn returns(l: &[S]) -> bool {
    l.iter().any(|s| match s {
        S::Return(_) => true,
        S::If(_, a, b) => returns(a) && returns(b),
        S::Block(v) => returns(v),
        _ => false,
    })
}
/// Whether the text of `a` needs no bracket of its own in front of `op`.
pub(super) fn joins(op: Op, ty: Ty, a: &Ex) -> bool {
    let group = |o: Op| match o {
        Op::Add | Op::Sub => 1,
        Op::Mul => 2,
        _ => 0,
    };
    ty.scalar() == Some(Float) && group(op) > 0 && matches!(&a.e, E::Bin(p, ..) if group(*p) == group(op)) && a.ty == ty && !matches!(ty, Ty::M(..))
}
fn deep(e: &E, ty: Ty) -> (u32, u32) {
    let all = |v: &[&Ex]| v.iter().fold((0, 0), |m, x| (m.0.max(x.brackets), m.1.max(x.deep)));
    let up = |m: (u32, u32), n: u32| (m.0 + n, m.1 + 1);
    match e {
        E::F(_) | E::I(_) | E::B(_) | E::Local(_) | E::Const(_) | E::Param(_) | E::Pixel(_) => (1, 1),
        E::Element { index, .. } => up(all(&[index]), 2),
        E::Neg(a) | E::Not(a) | E::Inv(a) | E::Conv(a) | E::Swizzle(a, _) | E::Transpose(a) | E::Determinant(a) => up(all(&[a]), 1),
        E::At(a, b) => up(all(&[a, b]), 2),
        E::Bin(op, a, b) => {
            let inner = if joins(*op, ty, a) { a.brackets } else { a.brackets + 1 };
            (inner.max(b.brackets + 1), a.deep.max(b.deep) + 1)
        }
        E::Cond(a, b, c) | E::Select(a, b, c) => up(all(&[a, b, c]), 1),
        E::Make(v) | E::Fun(_, v) | E::Read(_, _, v) => up(all(&v.iter().collect::<Vec<_>>()), 1),
        E::Call(_, v) => up(all(&v.iter().filter_map(|a| if let Arg::Value(x) = a { Some(x) } else { None }).collect::<Vec<_>>()), 1),
    }
}
/// Reads kernels that see these values.
pub fn parse(text: &str, fields: &[Field]) -> Res<Program> {
    let t = tokens(text)?;
    let mut p = Parser {
        t,
        i: 0,
        size: 0,
        nest: 0,
        p: Program { fields: fields.to_vec(), ..Default::default() },
        names: HashMap::new(),
        consts: HashMap::new(),
        locals: vec![],
        scope: vec![],
        ret: Ty::Void,
        loops: 0,
        counting: vec![],
        even: vec![],
        called: vec![],
    };
    p.file()?;
    if p.p.functions.is_empty() {
        return Err(p.problem(Fault::Syntax, "there is no function"));
    }
    Ok(p.p)
}
