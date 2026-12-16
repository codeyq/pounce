//! The language of custom nodes (comp-custom): a program that says the colour of one pixel. It is parsed, typed and bounded here; the renderer makes a
//! kernel of the checked tree, the reference (`Program::eval`) the same in f64. Nothing of the text reaches the compiler of the graphics processor: names
//! are numbers by then, numbers are written anew, and what there is to call is the list below. A program ends: loops have fixed ends, there is no
//! recursion, and the work of a pixel has a limit.
//!
//! ```text
//! node "Glow";                              what the node is called
//! param gain = 1 in 0..4 "Gain";            a value of the node: number, #rrggbb, (x, y), true
//! fn soft(v) = v * v * (3 - 2 * v);         a formula
//! let s = vec3(0, 0, 0);
//! for i in -4..4 { s += near(a, i, 0).rgb; }
//! out = vec4(s / 9 * gain, a.a);
//! ```
//! One expression alone is a program too: `a * 2`.
use crate::params::{ParamDef, ParamSchema, ParamType};
use crate::schemas::{col, f, on, txt, v2};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::{Arc, Mutex, OnceLock};

pub const MAX_TEXT: usize = 16_384;
const MAX_TREE: usize = 4096;
const MAX_DEPTH: u32 = 48;
/// Brackets in brackets that the compiler of Metal takes (256), with room for what stands around.
const MAX_BRACKETS: u32 = 200;
/// Steps of one loop.
pub const MAX_STEPS: i64 = 256;
/// Operations of one pixel, and readings of pictures among them, with loops multiplied out.
pub const MAX_WORK: u64 = 20_000;
pub const MAX_READS: u64 = 1024;
pub const MAX_PARAMS: usize = 32;
/// Pictures a program reads: a, b, c.
pub const PICTURES: usize = 3;

/// What is wrong with a program, by kind.
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// It is not of the language.
    Syntax,
    /// There is nothing of that name.
    Name,
    /// Numbers do not fit together.
    Type,
    /// A function gets too many or too few.
    Arguments,
    /// Too long, too deep, too much work.
    Limit,
}
impl Fault {
    pub fn word(self) -> &'static str {
        ["syntax", "name", "type", "arguments", "limit"][self as usize]
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Problem {
    pub kind: Fault,
    pub line: u32,
    pub column: u32,
    pub message: String,
}
impl std::fmt::Display for Problem {
    fn fmt(&self, o: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(o, "{} error at line {}, column {}: {}", self.kind.word(), self.line, self.column, self.message)
    }
}
type Res<T> = Result<T, Problem>;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Var {
    X,
    Y,
    Px,
    Py,
    Width,
    Height,
    Time,
    Frame,
}
const VARS: [(&str, Var); 8] =
    [("x", Var::X), ("y", Var::Y), ("px", Var::Px), ("py", Var::Py), ("width", Var::Width), ("height", Var::Height), ("time", Var::Time), ("frame", Var::Frame)];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}
/// Functions of every component: name, arguments.
const EACH: [(&str, usize); 25] = [
    ("sin", 1),
    ("cos", 1),
    ("tan", 1),
    ("asin", 1),
    ("acos", 1),
    ("atan", 1),
    ("atan2", 2),
    ("exp", 1),
    ("log", 1),
    ("log2", 1),
    ("sqrt", 1),
    ("abs", 1),
    ("sign", 1),
    ("floor", 1),
    ("ceil", 1),
    ("round", 1),
    ("fract", 1),
    ("min", 2),
    ("max", 2),
    ("mod", 2),
    ("pow", 2),
    ("clamp", 3),
    ("mix", 3),
    ("step", 2),
    ("smoothstep", 3),
];
/// Functions of whole vectors, and what they give: name, arguments, widths are checked in `call`.
const WHOLE: [&str; 11] = ["length", "distance", "dot", "normalize", "luma", "vec2", "vec3", "vec4", "noise", "rand", "straight"];
#[derive(Clone, Debug, PartialEq)]
pub enum E {
    Num(f64),
    /// A local value.
    Local(usize),
    Var(Var),
    /// The pixel of a picture.
    Pixel(usize),
    Param(usize),
    Neg(Box<Ex>),
    Not(Box<Ex>),
    Bin(Op, Box<Ex>, Box<Ex>),
    If(Box<Ex>, Box<Ex>, Box<Ex>),
    /// Of every component (`EACH`).
    Each(usize, Vec<Ex>),
    /// Of the whole (`WHOLE`).
    Whole(usize, Vec<Ex>),
    Pick(Box<Ex>, [u8; 4]),
    /// A picture elsewhere: at a place of the frame (0..1), or as many px of a 1080-line frame away.
    At(usize, Box<Ex>, Box<Ex>),
    Near(usize, Box<Ex>, Box<Ex>),
}
/// An expression and how many numbers it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Ex {
    pub n: usize,
    pub e: E,
    /// How many brackets its text has at most, one in the other.
    d: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub enum S {
    Let(usize, Ex),
    Set(usize, Ex),
    Out(Ex),
    For(usize, i64, i64, Vec<S>),
    If(Ex, Vec<S>, Vec<S>),
}
/// A value of the node that the program declares.
#[derive(Clone, Debug, PartialEq)]
pub struct Declared {
    pub id: String,
    pub label: String,
    pub ty: ParamType,
    pub def: [f32; 4],
    pub range: Option<[f32; 2]>,
}
impl Declared {
    pub fn n(&self) -> usize {
        match self.ty {
            ParamType::Vec2 => 2,
            ParamType::Color => 4,
            _ => 1,
        }
    }
}
/// A sound program.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Program {
    pub name: String,
    pub params: Vec<Declared>,
    pub body: Vec<S>,
    /// Widths of the local values.
    pub locals: Vec<usize>,
    /// How far it looks around itself (px of a 1080-line frame); None: anywhere.
    pub reach: Option<f64>,
    pub uses: [bool; PICTURES],
    pub work: u64,
    pub reads: u64,
}

// ------------------------------------------------------------------ words
#[derive(Clone, Debug, PartialEq)]
enum T {
    Num(f64),
    Name(String),
    Text(String),
    Color([f32; 4]),
    Sym(&'static str),
    End,
}
struct Tok {
    t: T,
    line: u32,
    col: u32,
}
const SYMS: [&str; 33] = [
    "..", "<=", ">=", "==", "!=", "&&", "||", "+=", "-=", "*=", "/=", "+", "-", "*", "/", "%", "^", "(", ")", "{", "}", ",", ";", ".", "?", ":", "=", "<", ">", "!", "[", "]", "@",
];
fn tokens(text: &str) -> Res<Vec<Tok>> {
    let (mut line, mut col) = (1u32, 1u32);
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    let bad = |line, column, m: String| Problem { kind: Fault::Syntax, line, column, message: m };
    if text.len() > MAX_TEXT {
        return Err(Problem { kind: Fault::Limit, line: 1, column: 1, message: format!("the program is longer than {MAX_TEXT} characters") });
    }
    while i < c.len() {
        let (l0, c0, i0) = (line, col, i);
        let x = c[i];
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
        let t = if x.is_ascii_digit() || (x == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)) {
            while i < c.len() && c[i].is_ascii_digit() {
                i += 1
            }
            // (1..4 is a range, not a number with two points)
            if c.get(i) == Some(&'.') && c.get(i + 1) != Some(&'.') {
                i += 1;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1
                }
            }
            if matches!(c.get(i), Some('e' | 'E')) {
                let mut k = i + 1;
                if matches!(c.get(k), Some('+' | '-')) {
                    k += 1
                }
                if c.get(k).is_some_and(char::is_ascii_digit) {
                    i = k;
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1
                    }
                }
            }
            let s: String = c[i0..i].iter().collect();
            let v: f64 = s.parse().map_err(|_| bad(l0, c0, format!("'{s}' is no number")))?;
            if !v.is_finite() || v.abs() > 1e30 {
                return Err(bad(l0, c0, format!("'{s}' is too large")));
            }
            T::Num(v)
        } else if x.is_ascii_alphabetic() || x == '_' {
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                i += 1
            }
            T::Name(c[i0..i].iter().collect())
        } else if x == '"' {
            i += 1;
            while i < c.len() && c[i] != '"' && c[i] != '\n' {
                i += 1
            }
            if c.get(i) != Some(&'"') {
                return Err(bad(l0, c0, "a text has no end".into()));
            }
            i += 1;
            T::Text(c[i0 + 1..i - 1].iter().collect())
        } else if x == '#' {
            i += 1;
            while i < c.len() && c[i].is_ascii_hexdigit() {
                i += 1
            }
            let s: String = c[i0 + 1..i].iter().collect();
            if s.len() != 6 && s.len() != 8 {
                return Err(bad(l0, c0, "a colour is #rrggbb or #rrggbbaa".into()));
            }
            let byte = |k: usize| s.get(k..k + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).map_or(1.0, |v| v as f32 / 255.0);
            T::Color([byte(0), byte(2), byte(4), if s.len() == 8 { byte(6) } else { 1.0 }])
        } else {
            let Some(s) = SYMS.iter().find(|s| s.chars().enumerate().all(|(k, ch)| c.get(i + k) == Some(&ch))) else {
                return Err(bad(l0, c0, format!("'{x}' is not of the language")));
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

// ------------------------------------------------------------------ parsing
/// A formula of the program: its names, where its text begins.
#[derive(Clone)]
struct Formula {
    args: Vec<String>,
    from: usize,
}
struct Parser {
    t: Vec<Tok>,
    i: usize,
    depth: u32,
    size: usize,
    /// Names that are seen here, innermost last.
    scope: Vec<(String, usize)>,
    /// Values that a loop runs over (they are not set), and from where to where.
    fixed: Vec<usize>,
    loops: Vec<(i64, i64)>,
    locals: Vec<usize>,
    params: Vec<Declared>,
    formulas: HashMap<String, (usize, Formula)>,
    /// Formulas that are known at this place; what is being written out calls only those before it.
    known: usize,
    /// Arguments of the formula that is being written out.
    args: Vec<HashMap<String, Ex>>,
    reach: Option<f64>,
    uses: [bool; PICTURES],
}
/// What a call of a function costs, in operations.
fn price(whole: &str) -> u64 {
    if whole == "noise" { 60 } else { 4 }
}
fn parts(x: &Ex) -> usize {
    1 + match &x.e {
        E::Num(_) | E::Local(_) | E::Var(_) | E::Pixel(_) | E::Param(_) => 0,
        E::Neg(a) | E::Not(a) | E::Pick(a, _) => parts(a),
        E::Bin(_, a, b) | E::At(_, a, b) | E::Near(_, a, b) => parts(a) + parts(b),
        E::If(a, b, c) => parts(a) + parts(b) + parts(c),
        E::Each(_, v) | E::Whole(_, v) => v.iter().map(parts).sum(),
    }
}
/// `a + b - c` is one level of brackets, whatever is joined so (and `a * b * c`).
fn joins(o: Op) -> Option<u8> {
    match o {
        Op::Add | Op::Sub => Some(0),
        Op::Mul => Some(1),
        _ => None,
    }
}
fn depth(e: &E) -> u32 {
    let most = |v: &[Ex]| v.iter().map(|x| x.d).max().unwrap_or(0);
    match e {
        E::Num(_) | E::Local(_) | E::Var(_) | E::Pixel(_) | E::Param(_) => 1,
        E::Neg(a) | E::Not(a) | E::Pick(a, _) => a.d + 1,
        E::Bin(o, a, b) => {
            let on = matches!(&a.e, E::Bin(p, ..) if joins(*p).is_some() && joins(*p) == joins(*o));
            (if on { a.d } else { a.d + 1 }).max(b.d + 1)
        }
        E::If(a, b, c) => a.d.max(b.d).max(c.d) + 1,
        E::Each(_, v) | E::Whole(_, v) => most(v) + 1,
        E::At(_, a, b) | E::Near(_, a, b) => a.d.max(b.d) + 1,
    }
}
/// Operations, and pictures that are read. (What is joined to the left is walked, not nested: a sum may be long.)
fn work(x: &Ex) -> (u64, u64) {
    let all = |v: &[Ex]| v.iter().map(work).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let two = |a: &Ex, b: &Ex| {
        let (a, b) = (work(a), work(b));
        (a.0 + b.0, a.1 + b.1)
    };
    let (mut x, mut sum) = (x, (0u64, 0u64));
    while let E::Bin(_, a, b) = &x.e {
        let w = work(b);
        sum = (sum.0 + w.0 + 1, sum.1 + w.1);
        x = a
    }
    let (w, r) = match &x.e {
        E::Num(_) | E::Local(_) | E::Var(_) | E::Pixel(_) | E::Param(_) | E::Bin(..) => (0, 0),
        E::Neg(a) | E::Not(a) | E::Pick(a, _) => work(a),
        E::If(a, b, c) => [a, b, c].iter().map(|x| work(x)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1)),
        E::Each(_, v) => all(v),
        E::Whole(k, v) => {
            let w = all(v);
            (w.0 + price(WHOLE[*k]), w.1)
        }
        E::At(_, a, b) | E::Near(_, a, b) => {
            let w = two(a, b);
            (w.0 + 8, w.1 + 1)
        }
    };
    (sum.0 + w + 1, sum.1 + r)
}
fn work_of(s: &[S]) -> (u64, u64) {
    let mut sum = (0u64, 0u64);
    for x in s {
        let w = match x {
            S::Let(_, e) | S::Set(_, e) | S::Out(e) => work(e),
            S::For(_, a, b, v) => {
                let n = (b - a + 1).max(0) as u64;
                let w = work_of(v);
                (w.0.saturating_mul(n).saturating_add(n), w.1.saturating_mul(n))
            }
            S::If(c, a, b) => {
                let (c, a, b) = (work(c), work_of(a), work_of(b));
                (c.0.saturating_add(a.0).saturating_add(b.0), c.1.saturating_add(a.1).saturating_add(b.1))
            }
        };
        sum = (sum.0.saturating_add(w.0), sum.1.saturating_add(w.1))
    }
    sum
}
impl Parser {
    fn at(&self) -> &Tok {
        &self.t[self.i.min(self.t.len() - 1)]
    }
    fn problem(&self, kind: Fault, message: impl Into<String>) -> Problem {
        let t = self.at();
        Problem { kind, line: t.line, column: t.col, message: message.into() }
    }
    fn at_tok<T2>(&self, i: usize, kind: Fault, message: impl Into<String>) -> Res<T2> {
        let t = &self.t[i.min(self.t.len() - 1)];
        Err(Problem { kind, line: t.line, column: t.col, message: message.into() })
    }
    fn is(&self, s: &str) -> bool {
        self.at().t == T::Sym(SYMS.iter().find(|x| **x == s).copied().unwrap_or(""))
    }
    fn eat(&mut self, s: &str) -> bool {
        let y = self.is(s);
        self.i += y as usize;
        y
    }
    fn said(&self) -> String {
        match &self.at().t {
            T::Num(v) => format!("{v}"),
            T::Name(n) => n.clone(),
            T::Text(t) => format!("\"{t}\""),
            T::Color(_) => "a colour".into(),
            T::Sym(s) => (*s).into(),
            T::End => "the end".into(),
        }
    }
    fn need(&mut self, s: &str) -> Res<()> {
        if self.eat(s) { Ok(()) } else { Err(self.problem(Fault::Syntax, format!("'{s}' is expected, not '{}'", self.said()))) }
    }
    fn word(&mut self) -> Res<String> {
        match &self.at().t {
            T::Name(n) => {
                let n = n.clone();
                self.i += 1;
                Ok(n)
            }
            _ => Err(self.problem(Fault::Syntax, format!("a name is expected, not '{}'", self.said()))),
        }
    }
    fn is_word(&self, w: &str) -> bool {
        matches!(&self.at().t, T::Name(n) if n == w)
    }
    fn eat_word(&mut self, w: &str) -> bool {
        let y = self.is_word(w);
        self.i += y as usize;
        y
    }
    /// A name that a program may give to something of its own.
    fn own(&self, n: &str, i: usize) -> Res<()> {
        let taken = ["a", "b", "c", "out", "pi", "tau", "true", "false", "let", "for", "in", "if", "else", "fn", "param", "node", "at", "near", "code", "mask", "label", "enabled"].contains(&n)
            || VARS.iter().any(|v| v.0 == n)
            || EACH.iter().any(|v| v.0 == n)
            || WHOLE.contains(&n);
        if taken { self.at_tok(i, Fault::Name, format!("'{n}' is a word of the language")) } else { Ok(()) }
    }
    fn number(&mut self) -> Res<f64> {
        let neg = self.eat("-");
        match self.at().t {
            T::Num(v) => {
                self.i += 1;
                Ok(if neg { -v } else { v })
            }
            _ => Err(self.problem(Fault::Syntax, format!("a number is expected, not '{}'", self.said()))),
        }
    }
    fn made(&mut self, n: usize, e: E) -> Res<Ex> {
        self.size += 1;
        if self.size > MAX_TREE {
            return Err(self.problem(Fault::Limit, format!("the program has more than {MAX_TREE} parts")));
        }
        let d = depth(&e);
        if d > MAX_BRACKETS {
            return Err(self.problem(Fault::Limit, format!("an expression is nested more than {MAX_BRACKETS} deep: let gives a part of it a name")));
        }
        Ok(Ex { n, e, d })
    }
    fn down(&mut self) -> Res<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.problem(Fault::Limit, format!("the program is nested more than {MAX_DEPTH} deep")));
        }
        Ok(())
    }
    // ---- expressions
    fn expr(&mut self) -> Res<Ex> {
        self.down()?;
        let at = self.i;
        let c = self.binary(0)?;
        let r = if self.eat("?") {
            if c.n != 1 {
                return self.at_tok(at, Fault::Type, format!("a choice asks one number, not {}", c.n));
            }
            let a = self.expr()?;
            self.need(":")?;
            let b = self.expr()?;
            let (a, b) = self.fit(a, b, at)?;
            self.made(a.n, E::If(Box::new(c), Box::new(a), Box::new(b)))?
        } else {
            c
        };
        self.depth -= 1;
        Ok(r)
    }
    /// Both as wide as the wider one: one number stands for all.
    fn fit(&mut self, a: Ex, b: Ex, at: usize) -> Res<(Ex, Ex)> {
        if a.n == b.n {
            return Ok((a, b));
        }
        if a.n == 1 {
            let n = b.n;
            let a = self.wide(a, n)?;
            return Ok((a, b));
        }
        if b.n == 1 {
            let n = a.n;
            let b = self.wide(b, n)?;
            return Ok((a, b));
        }
        self.at_tok(at, Fault::Type, format!("{} and {} numbers do not go together", a.n, b.n))
    }
    fn wide(&mut self, a: Ex, n: usize) -> Res<Ex> {
        if a.n == n {
            return Ok(a);
        }
        self.made(n, E::Pick(Box::new(a), [0; 4]))
    }
    fn binary(&mut self, level: usize) -> Res<Ex> {
        const LEVELS: [&[(&str, Op)]; 6] = [
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[("==", Op::Eq), ("!=", Op::Ne)],
            &[("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Mod)],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let at = self.i;
        let mut a = self.binary(level + 1)?;
        while let Some((_, op)) = LEVELS[level].iter().find(|x| self.is(x.0)) {
            let op = *op;
            self.i += 1;
            let b = self.binary(level + 1)?;
            a = self.joined(op, a, b, at)?
        }
        Ok(a)
    }
    fn joined(&mut self, op: Op, a: Ex, b: Ex, at: usize) -> Res<Ex> {
        use Op::*;
        if matches!(op, Lt | Le | Gt | Ge | Eq | Ne | And | Or) {
            if a.n != 1 || b.n != 1 {
                return self.at_tok(at, Fault::Type, format!("one number is compared with one, not {} with {}", a.n, b.n));
            }
            return self.made(1, E::Bin(op, Box::new(a), Box::new(b)));
        }
        let (a, b) = self.fit(a, b, at)?;
        let n = a.n;
        self.made(n, E::Bin(op, Box::new(a), Box::new(b)))
    }
    fn unary(&mut self) -> Res<Ex> {
        self.down()?;
        let at = self.i;
        let r = if self.eat("-") {
            let a = self.unary()?;
            self.made(a.n, E::Neg(Box::new(a)))?
        } else if self.eat("!") {
            let a = self.unary()?;
            if a.n != 1 {
                return self.at_tok(at, Fault::Type, "'!' is of one number");
            }
            self.made(1, E::Not(Box::new(a)))?
        } else {
            let a = self.postfix()?;
            if self.eat("^") {
                // (right to left, and before the sign)
                let b = self.unary()?;
                let (a, b) = self.fit(a, b, at)?;
                let n = a.n;
                self.made(n, E::Bin(Op::Pow, Box::new(a), Box::new(b)))?
            } else {
                a
            }
        };
        self.depth -= 1;
        Ok(r)
    }
    fn postfix(&mut self) -> Res<Ex> {
        let mut a = self.primary()?;
        while self.eat(".") {
            let at = self.i;
            let w = self.word()?;
            let mut pick = [0u8; 4];
            let set = if w.chars().all(|c| "rgba".contains(c)) { "rgba" } else { "xyzw" };
            if w.is_empty() || w.len() > 4 || !w.chars().all(|c| set.contains(c)) {
                return self.at_tok(at, Fault::Name, format!("there is no part '{w}': r g b a, or x y z w"));
            }
            for (k, c) in w.chars().enumerate() {
                let p = set.find(c).unwrap_or(0);
                if p >= a.n {
                    return self.at_tok(at, Fault::Type, format!("'{c}' is not of {} number{}", a.n, if a.n == 1 { "" } else { "s" }));
                }
                pick[k] = p as u8
            }
            a = self.made(w.len(), E::Pick(Box::new(a), pick))?
        }
        Ok(a)
    }
    fn arguments(&mut self) -> Res<Vec<Ex>> {
        self.need("(")?;
        let mut v = vec![];
        if !self.is(")") {
            loop {
                v.push(self.expr()?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        self.need(")")?;
        Ok(v)
    }
    fn picture(&mut self) -> Res<usize> {
        let at = self.i;
        let n = self.word()?;
        match ["a", "b", "c"].iter().position(|x| *x == n) {
            Some(i) => {
                self.uses[i] = true;
                Ok(i)
            }
            None => self.at_tok(at, Fault::Name, format!("'{n}' is no picture: a, b, c")),
        }
    }
    fn primary(&mut self) -> Res<Ex> {
        let at = self.i;
        match self.at().t.clone() {
            T::Num(v) => {
                self.i += 1;
                self.made(1, E::Num(v))
            }
            T::Sym("(") => {
                self.i += 1;
                let e = self.expr()?;
                self.need(")")?;
                Ok(e)
            }
            T::Name(n) => {
                self.i += 1;
                self.named(&n, at)
            }
            _ => Err(self.problem(Fault::Syntax, format!("a value is expected, not '{}'", self.said()))),
        }
    }
    fn named(&mut self, n: &str, at: usize) -> Res<Ex> {
        if let Some(e) = self.args.last().and_then(|a| a.get(n)).cloned() {
            // (what is written out twice counts twice)
            self.size += parts(&e);
            if self.size > MAX_TREE {
                return Err(self.problem(Fault::Limit, format!("the program has more than {MAX_TREE} parts")));
            }
            return Ok(e);
        }
        if self.is("(") {
            return self.call(n, at);
        }
        match n {
            "pi" => return self.made(1, E::Num(std::f64::consts::PI)),
            "tau" => return self.made(1, E::Num(std::f64::consts::TAU)),
            "true" => return self.made(1, E::Num(1.0)),
            "false" => return self.made(1, E::Num(0.0)),
            _ => {}
        }
        // inside of a formula only its own names, the values and the pictures are seen
        if self.args.is_empty()
            && let Some((_, k)) = self.scope.iter().rev().find(|x| x.0 == n)
        {
            let (k, w) = (*k, self.locals[*k]);
            return self.made(w, E::Local(k));
        }
        if let Some(k) = self.params.iter().position(|p| p.id == n) {
            let w = self.params[k].n();
            return self.made(w, E::Param(k));
        }
        if let Some(i) = ["a", "b", "c"].iter().position(|x| *x == n) {
            self.uses[i] = true;
            return self.made(4, E::Pixel(i));
        }
        if let Some(v) = VARS.iter().find(|v| v.0 == n) {
            return self.made(1, E::Var(v.1));
        }
        let all: Vec<&str> = VARS.iter().map(|v| v.0).chain(["a", "b", "c", "pi", "tau"]).chain(self.scope.iter().map(|s| s.0.as_str())).chain(self.params.iter().map(|p| p.id.as_str())).collect();
        self.at_tok(at, Fault::Name, format!("there is no '{n}' here. There are: {}", all.join(", ")))
    }
    fn call(&mut self, n: &str, at: usize) -> Res<Ex> {
        if matches!(n, "at" | "near") {
            self.need("(")?;
            let p = self.picture()?;
            self.need(",")?;
            let x = self.expr()?;
            self.need(",")?;
            let y = self.expr()?;
            self.need(")")?;
            if x.n != 1 || y.n != 1 {
                return self.at_tok(at, Fault::Type, format!("{n}(picture, x, y): x and y are one number each"));
            }
            if n == "near" {
                // what is surely near is drawn of a part of the picture alone
                let far = self.most(&x).zip(self.most(&y)).map(|(x, y)| x.max(y));
                self.reach = self.reach.zip(far).map(|(a, b)| a.max(b));
                return self.made(4, E::Near(p, Box::new(x), Box::new(y)));
            }
            self.reach = None;
            return self.made(4, E::At(p, Box::new(x), Box::new(y)));
        }
        if let Some((k, f)) = self.formulas.get(n).cloned() {
            if k >= self.known {
                return self.at_tok(at, Fault::Name, format!("'{n}' cannot call itself: a formula calls those that stand before it"));
            }
            let v = self.arguments()?;
            if v.len() != f.args.len() {
                return self.at_tok(at, Fault::Arguments, format!("{n} takes {}, not {}", f.args.len(), v.len()));
            }
            // written out in its place
            let back = self.i;
            let known = std::mem::replace(&mut self.known, k);
            self.down()?;
            self.args.push(f.args.iter().cloned().zip(v).collect());
            self.i = f.from;
            let e = self.expr()?;
            self.args.pop();
            self.depth -= 1;
            self.known = known;
            self.i = back;
            return Ok(e);
        }
        if let Some(k) = EACH.iter().position(|x| x.0 == n) {
            let mut v = self.arguments()?;
            if v.len() != EACH[k].1 {
                return self.at_tok(at, Fault::Arguments, format!("{n} takes {}, not {}", EACH[k].1, v.len()));
            }
            let n = v.iter().map(|x| x.n).max().unwrap_or(1);
            if v.iter().any(|x| x.n != n && x.n != 1) {
                return self.at_tok(at, Fault::Type, "the numbers given do not go together: all as many, or one for all");
            }
            for x in &mut v {
                *x = self.wide(x.clone(), n)?
            }
            return self.made(n, E::Each(k, v));
        }
        if let Some(k) = WHOLE.iter().position(|x| *x == n) {
            let v = self.arguments()?;
            let w: Vec<usize> = v.iter().map(|x| x.n).collect();
            let args = |p: &Self, want: usize| if v.len() == want { Ok(()) } else { p.at_tok(at, Fault::Arguments, format!("{n} takes {want}, not {}", v.len())) };
            let n_out = match n {
                "length" => {
                    args(self, 1)?;
                    1
                }
                "normalize" => {
                    args(self, 1)?;
                    w[0]
                }
                "distance" | "dot" => {
                    args(self, 2)?;
                    if w[0] != w[1] {
                        return self.at_tok(at, Fault::Type, format!("{n}: {} and {} numbers do not go together", w[0], w[1]));
                    }
                    1
                }
                "luma" => {
                    args(self, 1)?;
                    if w[0] < 3 {
                        return self.at_tok(at, Fault::Type, "luma is of a colour");
                    }
                    1
                }
                "straight" => {
                    args(self, 1)?;
                    if w[0] != 4 {
                        return self.at_tok(at, Fault::Type, "straight is of a colour with its alpha");
                    }
                    4
                }
                "noise" | "rand" => {
                    args(self, 3)?;
                    if w.iter().any(|x| *x != 1) {
                        return self.at_tok(at, Fault::Type, format!("{n} takes three single numbers"));
                    }
                    1
                }
                _ => {
                    let want = ["vec2", "vec3", "vec4"].iter().position(|x| *x == n).unwrap_or(0) + 2;
                    let sum: usize = w.iter().sum();
                    if sum != want && !(v.len() == 1 && w[0] == 1) {
                        return self.at_tok(at, if v.is_empty() { Fault::Arguments } else { Fault::Type }, format!("{n} is made of {want} numbers, not {sum}"));
                    }
                    want
                }
            };
            if v.len() == 1 && v[0].n == 1 && n.starts_with("vec") {
                return self.wide(v.into_iter().next().unwrap_or(Ex { n: 1, e: E::Num(0.0), d: 1 }), n_out);
            }
            return self.made(n_out, E::Whole(k, v));
        }
        let all: Vec<&str> = EACH.iter().map(|x| x.0).chain(WHOLE).chain(["at", "near"]).collect();
        self.at_tok(at, Fault::Name, format!("there is no function '{n}'. There are: {}", all.join(", ")))
    }
    /// The most that an expression can be, without its sign; None: it cannot be said.
    fn most(&self, x: &Ex) -> Option<f64> {
        Some(match &x.e {
            E::Num(v) => v.abs(),
            E::Neg(a) => self.most(a)?,
            E::Local(k) => self.fixed_range(*k)?,
            E::Param(k) => self.params[*k].range.map(|r| r[0].abs().max(r[1].abs()) as f64)?,
            E::Bin(Op::Add | Op::Sub, a, b) => self.most(a)? + self.most(b)?,
            E::Bin(Op::Mul, a, b) => self.most(a)? * self.most(b)?,
            E::Bin(Op::Div, a, b) if matches!(b.e, E::Num(v) if v != 0.0) => self.most(a)? / self.most(b)?,
            E::Each(k, _) if matches!(EACH[*k].0, "sin" | "cos" | "sign") => 1.0,
            _ => return None,
        })
    }
    fn fixed_range(&self, k: usize) -> Option<f64> {
        let i = self.fixed.iter().position(|x| *x == k)?;
        self.loops.get(i).map(|r| r.0.unsigned_abs().max(r.1.unsigned_abs()) as f64)
    }
    // ---- statements
    fn block(&mut self) -> Res<Vec<S>> {
        self.need("{")?;
        let seen = self.scope.len();
        let mut v = vec![];
        while !self.eat("}") {
            if self.at().t == T::End {
                return Err(self.problem(Fault::Syntax, "'}' is missing"));
            }
            v.push(self.statement()?)
        }
        self.scope.truncate(seen);
        Ok(v)
    }
    fn local(&mut self, n: &str, w: usize) -> usize {
        self.locals.push(w);
        self.scope.push((n.into(), self.locals.len() - 1));
        self.locals.len() - 1
    }
    fn statement(&mut self) -> Res<S> {
        self.down()?;
        let at = self.i;
        let r = if self.eat_word("let") {
            let at = self.i;
            let n = self.word()?;
            self.own(&n, at)?;
            self.need("=")?;
            let e = self.expr()?;
            self.need(";")?;
            let k = self.local(&n, e.n);
            S::Let(k, e)
        } else if self.eat_word("for") {
            let at = self.i;
            let n = self.word()?;
            self.own(&n, at)?;
            if !self.eat_word("in") {
                return Err(self.problem(Fault::Syntax, "'in' is expected"));
            }
            let at = self.i;
            let a = self.number()?;
            self.need("..")?;
            let b = self.number()?;
            if a.fract() != 0.0 || b.fract() != 0.0 || a.abs() > 1e6 || b.abs() > 1e6 || b < a {
                return self.at_tok(at, Fault::Type, "a loop runs over whole numbers, from the smaller to the larger one, both included");
            }
            let (a, b) = (a as i64, b as i64);
            if b - a + 1 > MAX_STEPS {
                return self.at_tok(at, Fault::Limit, format!("a loop has at most {MAX_STEPS} steps"));
            }
            let seen = self.scope.len();
            let k = self.local(&n, 1);
            self.fixed.push(k);
            self.loops.push((a, b));
            let v = self.block()?;
            self.scope.truncate(seen);
            S::For(k, a, b, v)
        } else if self.eat_word("if") {
            let at = self.i;
            let c = self.expr()?;
            if c.n != 1 {
                return self.at_tok(at, Fault::Type, format!("a condition is one number, not {}", c.n));
            }
            let a = self.block()?;
            let b = if self.eat_word("else") {
                if self.is_word("if") { vec![self.statement()?] } else { self.block()? }
            } else {
                vec![]
            };
            S::If(c, a, b)
        } else {
            let n = self.word()?;
            if n == "out" && self.eat("=") {
                let e = self.expr()?;
                self.need(";")?;
                S::Out(self.pixel(e, at)?)
            } else {
                let Some((_, k)) = self.scope.iter().rev().find(|x| x.0 == n).cloned() else {
                    return self.at_tok(at, Fault::Name, format!("there is no '{n}' to set: let {n} = ...; makes it"));
                };
                if self.fixed.contains(&k) {
                    return self.at_tok(at, Fault::Name, format!("'{n}' is what the loop runs over: it cannot be set"));
                }
                let w = self.locals[k];
                let op = [("+=", Op::Add), ("-=", Op::Sub), ("*=", Op::Mul), ("/=", Op::Div)].into_iter().find(|o| self.is(o.0));
                let e = match op {
                    Some((_, op)) => {
                        self.i += 1;
                        let b = self.expr()?;
                        let a = self.made(w, E::Local(k))?;
                        self.joined(op, a, b, at)?
                    }
                    None => {
                        self.need("=")?;
                        self.expr()?
                    }
                };
                self.need(";")?;
                if e.n != w && e.n != 1 {
                    return self.at_tok(at, Fault::Type, format!("'{n}' is {w} number{}, not {}", if w == 1 { "" } else { "s" }, e.n));
                }
                S::Set(k, self.wide(e, w)?)
            }
        };
        self.depth -= 1;
        Ok(r)
    }
    /// What a pixel becomes: a colour with its alpha, a colour (opaque as the first picture), or one number for red, green and blue.
    fn pixel(&mut self, e: Ex, at: usize) -> Res<Ex> {
        let whole = WHOLE.iter().position(|x| *x == "vec4").unwrap_or(0);
        match e.n {
            4 => Ok(e),
            1 | 3 => {
                let rgb = self.wide(e, 3)?;
                self.uses[0] = true;
                let p = self.made(4, E::Pixel(0))?;
                let a = self.made(1, E::Pick(Box::new(p), [3, 0, 0, 0]))?;
                self.made(4, E::Whole(whole, vec![rgb, a]))
            }
            n => self.at_tok(at, Fault::Type, format!("a pixel is 4 numbers, 3 or 1, not {n}")),
        }
    }
    fn declared(&mut self) -> Res<()> {
        let at = self.i;
        let id = self.word()?;
        self.own(&id, at)?;
        if self.params.iter().any(|p| p.id == id) || self.formulas.contains_key(&id) {
            return self.at_tok(at, Fault::Name, format!("there are two '{id}'"));
        }
        if self.params.len() == MAX_PARAMS {
            return self.at_tok(at, Fault::Limit, format!("a program has at most {MAX_PARAMS} values"));
        }
        self.need("=")?;
        let (ty, def) = match self.at().t.clone() {
            T::Color(c) => {
                self.i += 1;
                (ParamType::Color, c)
            }
            T::Name(n) if n == "true" || n == "false" => {
                self.i += 1;
                (ParamType::Bool, [(n == "true") as u8 as f32, 0., 0., 0.])
            }
            T::Sym("(") => {
                self.i += 1;
                let x = self.number()?;
                self.need(",")?;
                let y = self.number()?;
                self.need(")")?;
                (ParamType::Vec2, [x as f32, y as f32, 0., 0.])
            }
            _ => (ParamType::Float, [self.number()? as f32, 0., 0., 0.]),
        };
        let mut range = None;
        if self.eat_word("in") {
            let at = self.i;
            let a = self.number()?;
            self.need("..")?;
            let b = self.number()?;
            if a >= b {
                return self.at_tok(at, Fault::Type, "a range goes from the smaller to the larger number");
            }
            if !matches!(ty, ParamType::Float | ParamType::Vec2) {
                return self.at_tok(at, Fault::Type, "a range is of numbers and points");
            }
            let r = [a as f32, b as f32];
            if def[..if ty == ParamType::Vec2 { 2 } else { 1 }].iter().any(|v| *v < r[0] || *v > r[1]) {
                return self.at_tok(at, Fault::Type, format!("the value of '{id}' lies outside of its range"));
            }
            range = Some(r)
        }
        let label = match self.at().t.clone() {
            T::Text(t) => {
                self.i += 1;
                if t.is_empty() || t.chars().count() > 60 {
                    return Err(self.problem(Fault::Limit, "a name has 1 to 60 characters"));
                }
                t
            }
            _ => id.clone(),
        };
        self.need(";")?;
        self.params.push(Declared { id, label, ty, def, range });
        Ok(())
    }
    fn formula(&mut self) -> Res<()> {
        let at = self.i;
        let n = self.word()?;
        self.own(&n, at)?;
        if self.formulas.contains_key(&n) || self.params.iter().any(|p| p.id == n) {
            return self.at_tok(at, Fault::Name, format!("there are two '{n}'"));
        }
        self.need("(")?;
        let mut args = vec![];
        while !self.is(")") {
            let at = self.i;
            let a = self.word()?;
            self.own(&a, at)?;
            if args.contains(&a) {
                return self.at_tok(at, Fault::Name, format!("there are two '{a}'"));
            }
            args.push(a);
            if !self.eat(",") {
                break;
            }
        }
        self.need(")")?;
        self.need("=")?;
        let from = self.i;
        // what it says is known where it is called; here it only has to end
        let mut open = 0i32;
        while !(self.is(";") && open == 0) {
            match self.at().t {
                T::End => return Err(self.problem(Fault::Syntax, "';' is missing")),
                T::Sym("(") => open += 1,
                T::Sym(")") => open -= 1,
                T::Sym("{" | "}") => return Err(self.problem(Fault::Syntax, "a formula is one expression")),
                _ => {}
            }
            self.i += 1
        }
        self.i += 1;
        let k = self.formulas.len();
        self.formulas.insert(n, (k, Formula { args, from }));
        self.known = self.formulas.len();
        Ok(())
    }
}

/// Words of the language: values, functions of every number, functions of the whole.
pub fn words() -> (Vec<&'static str>, Vec<&'static str>, Vec<&'static str>) {
    (VARS.iter().map(|v| v.0).chain(["pi", "tau"]).collect(), EACH.iter().map(|e| e.0).collect(), WHOLE.to_vec())
}
/// The program of a text.
pub fn parse(text: &str) -> Res<Program> {
    let t = tokens(text)?;
    let single = !t.iter().any(|x| matches!(x.t, T::Sym(";" | "{" | "=")));
    let mut p = Parser {
        t,
        i: 0,
        depth: 0,
        size: 0,
        scope: vec![],
        fixed: vec![],
        loops: vec![],
        locals: vec![],
        params: vec![],
        formulas: HashMap::new(),
        known: 0,
        args: vec![],
        reach: Some(0.0),
        uses: [false; PICTURES],
    };
    if p.at().t == T::End {
        return Err(p.problem(Fault::Syntax, "there is no program: an expression like a * 2, or statements that set out"));
    }
    let mut name = String::new();
    let mut body = vec![];
    if single {
        let e = p.expr()?;
        if p.at().t != T::End {
            return Err(p.problem(Fault::Syntax, format!("'{}' is too much here", p.said())));
        }
        body.push(S::Out(p.pixel(e, 0)?))
    } else {
        while p.at().t != T::End {
            if p.eat_word("node") {
                match p.at().t.clone() {
                    T::Text(t) if !t.is_empty() && t.chars().count() <= 60 => {
                        p.i += 1;
                        name = t
                    }
                    _ => return Err(p.problem(Fault::Syntax, "node \"name\"; the name has 1 to 60 characters")),
                }
                p.need(";")?
            } else if p.eat_word("param") {
                p.declared()?
            } else if p.eat_word("fn") {
                p.formula()?
            } else {
                body.push(p.statement()?)
            }
        }
        fn sets(s: &[S]) -> bool {
            s.iter().any(|x| match x {
                S::Out(_) => true,
                S::For(_, _, _, v) => sets(v),
                S::If(_, a, b) => sets(a) || sets(b),
                _ => false,
            })
        }
        if !sets(&body) {
            return Err(p.problem(Fault::Syntax, "nothing sets out: out = ...; says the colour of the pixel"));
        }
    }
    let (w, r) = work_of(&body);
    if w > MAX_WORK {
        return Err(Problem { kind: Fault::Limit, line: 1, column: 1, message: format!("a pixel takes {w} operations, at most {MAX_WORK} are possible") });
    }
    if r > MAX_READS {
        return Err(Problem { kind: Fault::Limit, line: 1, column: 1, message: format!("a pixel reads pictures {r} times, at most {MAX_READS} are possible") });
    }
    Ok(Program { name, params: p.params, body, locals: p.locals, reach: p.reach, uses: p.uses, work: w, reads: r })
}

// ------------------------------------------------------------------ the reference
/// What a program is evaluated with.
pub struct Env<'a> {
    pub x: f64,
    pub y: f64,
    /// Size of the frame in px of a 1080-line frame.
    pub size: [f64; 2],
    pub time: f64,
    pub frame: f64,
    pub luma: [f64; 3],
    pub params: &'a [[f64; 4]],
    /// The pixel of a picture at a place of the frame (0..1).
    pub read: &'a dyn Fn(usize, f64, f64) -> [f64; 4],
}
type V = [f64; 4];
fn pcg(mut v: [u32; 3]) -> [u32; 3] {
    v = v.map(|x| x.wrapping_mul(1664525).wrapping_add(1013904223));
    let step = |v: &mut [u32; 3]| {
        v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
        v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
        v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]))
    };
    step(&mut v);
    v = v.map(|x| x ^ (x >> 16));
    step(&mut v);
    v
}
/// Gradient noise of three numbers, as the renderer has it (`cnoise`, comp.metal).
pub fn noise(p: [f64; 3]) -> f64 {
    let b = p.map(f64::floor);
    let f = [0, 1, 2].map(|i| p[i] - b[i]);
    let w = f.map(|f| f * f * f * (f * (f * 6.0 - 15.0) + 10.0));
    let corner = |x: usize, y: usize, z: usize| {
        let h = pcg([b[0] as i64 + x as i64, b[1] as i64 + y as i64, b[2] as i64 + z as i64].map(|v| v as u32));
        let g = h.map(|h| (h >> 8) as f64 * (2.0 / 16777216.0) - 1.0);
        g[0] * (f[0] - x as f64) + g[1] * (f[1] - y as f64) + g[2] * (f[2] - z as f64)
    };
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let r = [0, 1].map(|z| mix(mix(corner(0, 0, z), corner(1, 0, z), w[0]), mix(corner(0, 1, z), corner(1, 1, z), w[0]), w[1]));
    mix(r[0], r[1], w[2])
}
/// A number 0..1 of three whole numbers.
pub fn rand(p: [f64; 3]) -> f64 {
    (pcg(p.map(|v| v.floor() as i64 as u32))[0] >> 8) as f64 / 16777216.0
}
fn power(x: f64, y: f64) -> f64 {
    if x > 0.0 {
        return x.powf(y);
    }
    if x == 0.0 {
        return if y == 0.0 { 1.0 } else { 0.0 };
    }
    if y.fract() != 0.0 {
        return 0.0;
    }
    let v = (-x).powf(y);
    if (y * 0.5).fract() != 0.0 { -v } else { v }
}
fn each(name: &str, v: &[f64]) -> f64 {
    let s = |i: usize| v.get(i).copied().unwrap_or(0.0);
    let x = s(0);
    match name {
        "sin" => x.sin(),
        "cos" => x.cos(),
        "tan" => x.tan(),
        "asin" => x.clamp(-1.0, 1.0).asin(),
        "acos" => x.clamp(-1.0, 1.0).acos(),
        "atan" => x.atan(),
        "atan2" => if x == 0.0 && s(1) == 0.0 { 0.0 } else { x.atan2(s(1)) },
        "exp" => x.min(80.0).exp(),
        "log" => x.max(1e-30).ln(),
        "log2" => x.max(1e-30).log2(),
        "sqrt" => x.max(0.0).sqrt(),
        "abs" => x.abs(),
        "sign" => if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 },
        "floor" => x.floor(),
        "ceil" => x.ceil(),
        "round" => (x + 0.5).floor(),
        "fract" => x - x.floor(),
        "min" => x.min(s(1)),
        "max" => x.max(s(1)),
        "mod" => if s(1) == 0.0 { 0.0 } else { x - s(1) * (x / s(1)).floor() },
        "pow" => power(x, s(1)),
        "clamp" => x.max(s(1)).min(s(2)),
        "mix" => x + (s(1) - x) * s(2),
        "step" => (s(1) >= x) as u8 as f64,
        _ => {
            let t = if s(1) == x { (s(2) >= x) as u8 as f64 } else { ((s(2) - x) / (s(1) - x)).clamp(0.0, 1.0) };
            t * t * (3.0 - 2.0 * t)
        }
    }
}
impl Program {
    /// The colour of a pixel, in f64.
    pub fn eval(&self, env: &Env) -> [f64; 4] {
        let mut l = vec![[0.0; 4]; self.locals.len()];
        let mut out = [0.0; 4];
        self.run(&self.body, env, &mut l, &mut out);
        out.map(|v| if v.is_finite() { v } else { 0.0 })
    }
    fn run(&self, s: &[S], env: &Env, l: &mut Vec<V>, out: &mut V) {
        for x in s {
            match x {
                S::Let(k, e) | S::Set(k, e) => l[*k] = self.value(e, env, l),
                S::Out(e) => *out = self.value(e, env, l),
                S::For(k, a, b, v) => {
                    for i in *a..=*b {
                        l[*k] = [i as f64; 4];
                        self.run(v, env, l, out)
                    }
                }
                S::If(c, a, b) => {
                    let on = self.value(c, env, l)[0] != 0.0;
                    self.run(if on { a } else { b }, env, l, out)
                }
            }
        }
    }
    fn value(&self, x: &Ex, env: &Env, l: &[V]) -> V {
        let v = |x: &Ex| self.value(x, env, l);
        match &x.e {
            E::Num(v) => [*v; 4],
            E::Local(k) => l[*k],
            E::Param(k) => env.params.get(*k).copied().unwrap_or_default(),
            E::Var(v) => [match v {
                Var::X => env.x,
                Var::Y => env.y,
                Var::Px => env.x * env.size[0],
                Var::Py => env.y * env.size[1],
                Var::Width => env.size[0],
                Var::Height => env.size[1],
                Var::Time => env.time,
                Var::Frame => env.frame,
            }; 4],
            E::Pixel(i) => (env.read)(*i, env.x, env.y),
            E::Neg(a) => v(a).map(|x| -x),
            E::Not(a) => [(v(a)[0] == 0.0) as u8 as f64; 4],
            E::Bin(op, a, b) => {
                let (a, b) = (v(a), v(b));
                std::array::from_fn(|i| {
                    let (x, y) = (a[i], b[i]);
                    let t = |b: bool| b as u8 as f64;
                    match op {
                        Op::Add => x + y,
                        Op::Sub => x - y,
                        Op::Mul => x * y,
                        Op::Div => if y == 0.0 { 0.0 } else { x / y },
                        Op::Mod => each("mod", &[x, y]),
                        Op::Pow => power(x, y),
                        Op::Lt => t(x < y),
                        Op::Le => t(x <= y),
                        Op::Gt => t(x > y),
                        Op::Ge => t(x >= y),
                        Op::Eq => t(x == y),
                        Op::Ne => t(x != y),
                        Op::And => t(x != 0.0 && y != 0.0),
                        Op::Or => t(x != 0.0 || y != 0.0),
                    }
                })
            }
            E::If(c, a, b) => if v(c)[0] != 0.0 { v(a) } else { v(b) },
            E::Each(k, a) => {
                let a: Vec<V> = a.iter().map(v).collect();
                std::array::from_fn(|i| each(EACH[*k].0, &a.iter().map(|x| x[i]).collect::<Vec<_>>()))
            }
            E::Whole(k, a) => {
                let n: Vec<usize> = a.iter().map(|x| x.n).collect();
                let a: Vec<V> = a.iter().map(v).collect();
                let dot = |x: &V, y: &V, n: usize| (0..n).map(|i| x[i] * y[i]).sum::<f64>();
                match WHOLE[*k] {
                    "length" => [dot(&a[0], &a[0], n[0]).sqrt(); 4],
                    "distance" => {
                        let d: V = std::array::from_fn(|i| a[0][i] - a[1][i]);
                        [dot(&d, &d, n[0]).sqrt(); 4]
                    }
                    "dot" => [dot(&a[0], &a[1], n[0]); 4],
                    "normalize" => {
                        let d = dot(&a[0], &a[0], n[0]).sqrt();
                        if d > 0.0 { a[0].map(|x| x / d) } else { [0.0; 4] }
                    }
                    "luma" => [(0..3).map(|i| a[0][i] * env.luma[i]).sum(); 4],
                    "straight" => if a[0][3] > 1e-5 { [a[0][0] / a[0][3], a[0][1] / a[0][3], a[0][2] / a[0][3], a[0][3]] } else { [0.0, 0.0, 0.0, a[0][3]] },
                    "noise" => [noise([a[0][0], a[1][0], a[2][0]]); 4],
                    "rand" => [rand([a[0][0], a[1][0], a[2][0]]); 4],
                    _ => {
                        let all: Vec<f64> = a.iter().zip(&n).flat_map(|(x, n)| x[..*n].to_vec()).collect();
                        std::array::from_fn(|i| all.get(i).copied().unwrap_or(0.0))
                    }
                }
            }
            E::Pick(a, p) => {
                let a = v(a);
                p.map(|i| a[i as usize])
            }
            E::At(i, x, y) => (env.read)(*i, v(x)[0], v(y)[0]),
            E::Near(i, x, y) => (env.read)(*i, env.x + v(x)[0] / env.size[0], env.y + v(y)[0] / env.size[1]),
        }
    }
    // -------------------------------------------------------------- the kernel
    /// Statements of the Metal shading language that make the pixel: they set `out`. They read `w` (what is known of the pixel), the pictures `t0` to `t2`
    /// and where those lie (`u`), and call `cx_...` (comp/nodes.metal).
    pub fn msl(&self) -> String {
        let mut s = String::new();
        self.write(&self.body, 1, &mut s);
        s
    }
    fn write(&self, body: &[S], deep: usize, s: &mut String) {
        let pad = "    ".repeat(deep.min(20));
        for x in body {
            match x {
                S::Let(k, e) => _ = writeln!(s, "{pad}{} v{k} = {};", ty(e.n), self.text(e)),
                S::Set(k, e) => _ = writeln!(s, "{pad}v{k} = {};", self.text(e)),
                S::Out(e) => _ = writeln!(s, "{pad}out = {};", self.text(e)),
                S::For(k, a, b, v) => {
                    _ = writeln!(s, "{pad}for (int i{k} = {a}; i{k} <= {b}; i{k}++) {{ float v{k} = float(i{k}); (void)v{k};");
                    self.write(v, deep + 1, s);
                    _ = writeln!(s, "{pad}}}")
                }
                S::If(c, a, b) => {
                    _ = writeln!(s, "{pad}if ({} != 0.0f) {{", self.text(c));
                    self.write(a, deep + 1, s);
                    _ = writeln!(s, "{pad}}} else {{");
                    self.write(b, deep + 1, s);
                    _ = writeln!(s, "{pad}}}")
                }
            }
        }
    }
    fn text(&self, x: &Ex) -> String {
        let t = |x: &Ex| self.text(x);
        match &x.e {
            E::Num(v) => num(*v),
            E::Local(k) => format!("v{k}"),
            E::Param(k) => match self.params.get(*k).map_or(1, Declared::n) {
                4 => format!("w.u[{k}]"),
                2 => format!("w.u[{k}].xy"),
                _ => format!("w.u[{k}].x"),
            },
            E::Var(v) => match v {
                Var::X => "w.at.x",
                Var::Y => "w.at.y",
                Var::Px => "(w.at.x * w.size.x)",
                Var::Py => "(w.at.y * w.size.y)",
                Var::Width => "w.size.x",
                Var::Height => "w.size.y",
                Var::Time => "w.time",
                Var::Frame => "w.frame",
            }
            .into(),
            E::Pixel(i) => format!("w.p{i}"),
            E::Neg(a) => format!("(-{})", t(a)),
            E::Not(a) => format!("float({} == 0.0f)", t(a)),
            E::Bin(op, ..) if joins(*op).is_some() => {
                // (one bracket around all that is joined to the left)
                let (mut parts, mut y) = (vec![], x);
                while let E::Bin(o, a, b) = &y.e
                    && joins(*o) == joins(*op)
                {
                    parts.push((*o, t(b)));
                    y = a
                }
                let mut s = format!("({}", t(y));
                for (o, b) in parts.into_iter().rev() {
                    s += match o {
                        Op::Add => " + ",
                        Op::Sub => " - ",
                        _ => " * ",
                    };
                    s += &b
                }
                s + ")"
            }
            E::Bin(op, a, b) => {
                let (a, b) = (t(a), t(b));
                match op {
                    Op::Add | Op::Sub | Op::Mul => unreachable!(),
                    Op::Div => format!("cx_div({a}, {b})"),
                    Op::Mod => format!("cx_mod({a}, {b})"),
                    Op::Pow => format!("cx_pow({a}, {b})"),
                    Op::Lt => format!("float({a} < {b})"),
                    Op::Le => format!("float({a} <= {b})"),
                    Op::Gt => format!("float({a} > {b})"),
                    Op::Ge => format!("float({a} >= {b})"),
                    Op::Eq => format!("float({a} == {b})"),
                    Op::Ne => format!("float({a} != {b})"),
                    Op::And => format!("float({a} != 0.0f && {b} != 0.0f)"),
                    Op::Or => format!("float({a} != 0.0f || {b} != 0.0f)"),
                }
            }
            E::If(c, a, b) => format!("({} != 0.0f ? {} : {})", t(c), t(a), t(b)),
            E::Each(k, a) => format!("cx_{}({})", EACH[*k].0, a.iter().map(t).collect::<Vec<_>>().join(", ")),
            E::Whole(k, a) => {
                let v: Vec<String> = a.iter().map(t).collect();
                let l = v.join(", ");
                match WHOLE[*k] {
                    "vec2" => format!("float2({l})"),
                    "vec3" => format!("float3({l})"),
                    "vec4" => format!("float4({l})"),
                    "length" | "distance" if a[0].n == 1 => if WHOLE[*k] == "length" { format!("abs({l})") } else { format!("abs({} - {})", v[0], v[1]) },
                    "dot" if a[0].n == 1 => format!("({} * {})", v[0], v[1]),
                    "length" => format!("length({l})"),
                    "distance" => format!("distance({l})"),
                    "dot" => format!("dot({l})"),
                    "luma" => format!("dot(({}).xyz, w.luma)", v[0]),
                    w => format!("cx_{w}({l})"),
                }
            }
            // one number for all
            E::Pick(a, _) if a.n == 1 => if x.n == 1 { t(a) } else { format!("{}({})", ty(x.n), t(a)) },
            E::Pick(a, p) => format!("({}).{}", t(a), p[..x.n].iter().map(|i| ["x", "y", "z", "w"][*i as usize]).collect::<String>()),
            E::At(i, x, y) => format!("cx_at(t{i}, u + {}, w, float2({}, {}))", 1 + 2 * i, t(x), t(y)),
            E::Near(i, x, y) => format!("cx_at(t{i}, u + {}, w, w.at + float2({}, {}) / w.size)", 1 + 2 * i, t(x), t(y)),
        }
    }
}
fn ty(n: usize) -> &'static str {
    ["float", "float", "float2", "float3", "float4"][n.min(4)]
}
fn num(v: f64) -> String {
    let f = v as f32;
    let f = if f.is_finite() { f } else { 0.0 };
    let s = format!("{f:?}");
    let s = if s.contains(['.', 'e']) { s } else { format!("{s}.0") };
    if f < 0.0 { format!("({s}f)") } else { format!("{s}f") }
}

// ------------------------------------------------------------------ the node
/// The program of a text, kept: the same text is read once.
pub fn program(text: &str) -> Arc<Res<Program>> {
    static KEPT: OnceLock<Mutex<HashMap<String, Arc<Res<Program>>>>> = OnceLock::new();
    let m = KEPT.get_or_init(Default::default);
    if let Some(p) = m.lock().unwrap_or_else(|e| e.into_inner()).get(text) {
        return p.clone();
    }
    let p = Arc::new(parse(text));
    let mut k = m.lock().unwrap_or_else(|e| e.into_inner());
    if k.len() >= 256 {
        k.clear()
    }
    k.insert(text.into(), p.clone());
    p
}
pub const CODE: &str = "code";
static PLAIN: [ParamDef; 1] = [txt(CODE, "Code", "代码", "code")];
pub static SCHEMA: ParamSchema = ParamSchema { id: "comp.custom", en: "Custom", zh: "自定义", category: "custom", defs: &PLAIN, flags: 0 };
/// The parameters of a custom node: its code, and what that declares. One schema per set of declarations and process, kept for the process: every set that
/// was ever given has its own, however many there are (names and labels are kept once each, so a set costs its definitions alone, some hundred bytes a
/// value: less than the text of the program that the history of the project keeps of each change anyway).
pub fn schema(text: &str) -> &'static ParamSchema {
    type Key = Vec<(String, String, u8, [u32; 4], Option<[u32; 2]>)>;
    static KNOWN: OnceLock<Mutex<HashMap<Key, &'static ParamSchema>>> = OnceLock::new();
    let p = program(text);
    let Ok(p) = &*p else { return &SCHEMA };
    if p.params.is_empty() {
        return &SCHEMA;
    }
    let key: Key = p.params.iter().map(|d| (d.id.clone(), d.label.clone(), d.ty as u8, d.def.map(f32::to_bits), d.range.map(|r| r.map(f32::to_bits)))).collect();
    let mut known = KNOWN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = known.get(&key) {
        return s;
    }
    static WORDS: OnceLock<Mutex<std::collections::HashSet<&'static str>>> = OnceLock::new();
    let mut words = WORDS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let mut keep = |s: &str| -> &'static str {
        if let Some(w) = words.get(s) {
            return w;
        }
        let w: &'static str = Box::leak(s.to_string().into_boxed_str());
        words.insert(w);
        w
    };
    let mut defs: Vec<ParamDef> = PLAIN.to_vec();
    for d in &p.params {
        let (id, name) = (keep(&d.id), keep(&d.label));
        let r = d.range.unwrap_or([-1e6, 1e6]);
        let ui = d.range.unwrap_or_else(|| {
            let m = d.def.iter().fold(1.0f32, |a, v| a.max(v.abs() * 2.0));
            [if d.def.iter().any(|v| *v < 0.0) { -m } else { 0.0 }, m]
        });
        defs.push(match d.ty {
            ParamType::Color => col(id, name, name, d.def, "values"),
            ParamType::Bool => on(id, name, name, d.def[0] > 0.5, "values"),
            ParamType::Vec2 => v2(id, name, name, [d.def[0], d.def[1]], r, ui, "", "values"),
            _ => f(id, name, name, d.def[0], r, ui, "", "values"),
        })
    }
    let s: &'static ParamSchema = Box::leak(Box::new(ParamSchema { defs: Box::leak(defs.into_boxed_slice()), ..SCHEMA }));
    known.insert(key, s);
    s
}
