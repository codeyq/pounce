//! The language of parameter links: pure expressions of numbers, vectors and texts over the parameters of other objects. Everything is f64 and
//! deterministic; size and depth are limited when a text is read, so that reading and evaluating can never run away.
use pn_base::*;
use std::sync::Arc;

pub const MAX_TEXT: usize = 4096;
pub const MAX_TERMS: usize = 512;
pub const MAX_DEPTH: usize = 64;

/// Whose parameter a reference means.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    /// The object that has the link.
    This,
    /// The clip it is in.
    OwnClip,
    /// A node of the composition it is in.
    OwnNode(Id),
    Clip(Id),
    Fx(Id),
    Title(Id),
    Generator(Id),
    Node(Id, Id),
    Comp(Id, Id),
}
impl Who {
    /// As it is written.
    pub fn address(self) -> String {
        match self {
            Who::This => "@this".into(),
            Who::OwnClip => "@clip".into(),
            Who::OwnNode(n) => format!("@comp/{n}"),
            Who::Clip(c) => format!("@clip:{c}"),
            Who::Fx(f) => format!("@fx:{f}"),
            Who::Title(c) => format!("@title:{c}"),
            Who::Generator(c) => format!("@generator:{c}"),
            Who::Node(c, n) => format!("@node:{c}/{n}"),
            Who::Comp(c, n) => format!("@comp:{c}/{n}"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ref {
    pub who: Who,
    pub param: Arc<str>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num([f64; 4], usize),
    Text(String),
}
impl Val {
    pub fn num(x: f64) -> Val {
        Val::Num([x, 0.0, 0.0, 0.0], 1)
    }
    fn word(&self) -> String {
        match self {
            Val::Num(_, 1) => "a number".into(),
            Val::Num(_, n) => format!("{n} numbers"),
            Val::Text(_) => "a text".into(),
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Var {
    Value,
    Time,
    Frame,
    Fps,
    Width,
    Height,
    Duration,
    Elapsed,
}
const VARS: &[(&str, Var)] = &[
    ("value", Var::Value),
    ("time", Var::Time),
    ("frame", Var::Frame),
    ("fps", Var::Fps),
    ("width", Var::Width),
    ("height", Var::Height),
    ("duration", Var::Duration),
    ("elapsed", Var::Elapsed),
];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Cat,
}
/// Name, smallest and largest number of arguments.
const FUNCS: &[(&str, usize, usize)] = &[
    ("sin", 1, 1),
    ("cos", 1, 1),
    ("tan", 1, 1),
    ("asin", 1, 1),
    ("acos", 1, 1),
    ("atan2", 2, 2),
    ("sqrt", 1, 1),
    ("exp", 1, 1),
    ("ln", 1, 1),
    ("log2", 1, 1),
    ("pow", 2, 2),
    ("abs", 1, 1),
    ("sign", 1, 1),
    ("floor", 1, 1),
    ("ceil", 1, 1),
    ("round", 1, 1),
    ("fract", 1, 1),
    ("min", 2, 4),
    ("max", 2, 4),
    ("mod", 2, 2),
    ("clamp", 3, 3),
    ("lerp", 3, 3),
    ("step", 2, 2),
    ("smoothstep", 3, 3),
    ("remap", 5, 5),
    ("deg", 1, 1),
    ("rad", 1, 1),
    ("noise", 1, 2),
    ("random", 1, 2),
    ("vec", 2, 4),
    ("length", 1, 1),
    ("dot", 2, 2),
    ("text", 1, 3),
];
#[derive(Clone, Debug, PartialEq)]
enum E {
    Num(f64),
    Text(String),
    Var(Var),
    Ref(usize),
    Neg(Box<E>),
    Not(Box<E>),
    Bin(Op, Box<E>, Box<E>),
    If(Box<E>, Box<E>, Box<E>),
    Call(usize, Vec<E>),
    Part(Box<E>, usize),
}
/// A text and what it means.
#[derive(Clone, Debug)]
pub struct Expr {
    pub text: Arc<str>,
    tree: std::result::Result<(E, Vec<Ref>), String>,
}
impl PartialEq for Expr {
    fn eq(&self, o: &Expr) -> bool {
        self.text == o.text
    }
}
impl Expr {
    /// Also of a text that cannot be read: it is kept, and `error` says what is wrong with it.
    pub fn new(text: &str) -> Expr {
        let tree = Parser::read(text).map_err(|e| format!("{e:#}"));
        Expr { text: text.into(), tree }
    }
    pub fn error(&self) -> Option<&str> {
        self.tree.as_ref().err().map(String::as_str)
    }
    pub fn refs(&self) -> &[Ref] {
        self.tree.as_ref().map_or(&[], |t| &t.1)
    }
    /// Other numbers for the nodes of the own composition.
    pub fn renumbered(&self, to: &dyn Fn(Id) -> Id) -> Expr {
        self.mapped(&|w| match w {
            Who::OwnNode(n) => Who::OwnNode(to(n)),
            w => w,
        })
    }
    /// The same with other objects.
    pub fn mapped(&self, to: &dyn Fn(Who) -> Who) -> Expr {
        let (mut out, mut rest) = (String::new(), &*self.text);
        while let Some(i) = rest.find('@') {
            let (head, tail) = rest.split_at(i);
            out.push_str(head);
            let n = 1 + tail[1..].find(|c: char| !(c.is_ascii_alphanumeric() || ":/_".contains(c))).unwrap_or(tail.len() - 1);
            let mut p = Parser { s: &tail.as_bytes()[..n], text: &tail[..n], i: 1, terms: 0, deep: 0, refs: vec![] };
            match p.who() {
                Ok(w) if p.i == n => out.push_str(&to(w).address()),
                _ => out.push_str(&tail[..n]),
            }
            rest = &tail[n..];
        }
        out.push_str(rest);
        Expr::new(&out)
    }
    pub fn eval(&self, env: &dyn Env) -> std::result::Result<Val, String> {
        let (e, refs) = self.tree.as_ref().map_err(Clone::clone)?;
        let v = run(e, refs, env)?;
        match &v {
            Val::Num(x, n) if x[..*n].iter().any(|x| !x.is_finite()) => Err("the result is not a number".into()),
            _ => Ok(v),
        }
    }
}
/// Where variables and references come from.
pub trait Env {
    fn var(&self, v: Var) -> std::result::Result<Val, String>;
    fn get(&self, r: &Ref) -> std::result::Result<Val, String>;
}

// ------------------------------------------------------------------ reading
struct Parser<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
    terms: usize,
    deep: usize,
    refs: Vec<Ref>,
}
type Re<T> = Result<T>;
impl<'a> Parser<'a> {
    fn read(text: &'a str) -> Re<(E, Vec<Ref>)> {
        ensure!(text.len() <= MAX_TEXT, "an expression has at most {MAX_TEXT} characters");
        let mut p = Parser { s: text.as_bytes(), text, i: 0, terms: 0, deep: 0, refs: vec![] };
        let e = p.cond()?;
        p.space();
        ensure!(p.i == p.s.len(), "unexpected '{}' at character {}", p.shown(), p.i + 1);
        Ok((e, p.refs))
    }
    fn shown(&self) -> String {
        self.text.get(self.i..).map_or(String::new(), |r| r.chars().take(8).collect())
    }
    fn space(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1
        }
    }
    fn eat(&mut self, t: &str) -> bool {
        self.space();
        let hit = self.s[self.i..].starts_with(t.as_bytes());
        if hit {
            self.i += t.len()
        }
        hit
    }
    fn want(&mut self, t: &str) -> Re<()> {
        ensure!(
            self.eat(t),
            "expected '{t}' at character {}{}",
            self.i + 1,
            if self.i < self.s.len() { format!(", not '{}'", self.shown()) } else { String::new() }
        );
        Ok(())
    }
    fn term(&mut self, e: E) -> Re<E> {
        self.terms += 1;
        ensure!(self.terms <= MAX_TERMS, "an expression has at most {MAX_TERMS} terms");
        Ok(e)
    }
    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Re<T>) -> Re<T> {
        self.deep += 1;
        ensure!(self.deep <= MAX_DEPTH, "an expression nests at most {MAX_DEPTH} deep");
        let r = f(self);
        self.deep -= 1;
        r
    }
    fn cond(&mut self) -> Re<E> {
        self.deeper(|p| {
            let c = p.binary(0)?;
            if !p.eat("?") {
                return Ok(c);
            }
            let a = p.cond()?;
            p.want(":")?;
            let b = p.cond()?;
            p.term(E::If(Box::new(c), Box::new(a), Box::new(b)))
        })
    }
    /// Operators of a level, loosest first.
    fn binary(&mut self, level: usize) -> Re<E> {
        const LEVELS: &[&[(&str, Op)]] = &[
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[("==", Op::Eq), ("!=", Op::Ne), ("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)],
            &[("&", Op::Cat)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
        ];
        let Some(ops) = LEVELS.get(level) else { return self.power() };
        let mut a = self.binary(level + 1)?;
        'more: loop {
            self.space();
            for (t, op) in ops.iter() {
                // '&' is not half of '&&'
                if *t == "&" && self.s[self.i..].starts_with(b"&&") {
                    continue;
                }
                if self.eat(t) {
                    let b = self.binary(level + 1)?;
                    a = self.term(E::Bin(*op, Box::new(a), Box::new(b)))?;
                    continue 'more;
                }
            }
            return Ok(a);
        }
    }
    fn power(&mut self) -> Re<E> {
        let a = self.unary()?;
        if !self.eat("^") {
            return Ok(a);
        }
        // to the right
        let b = self.deeper(|p| p.power())?;
        self.term(E::Bin(Op::Pow, Box::new(a), Box::new(b)))
    }
    fn unary(&mut self) -> Re<E> {
        if self.eat("-") {
            let a = self.deeper(|p| p.power())?;
            return self.term(E::Neg(Box::new(a)));
        }
        self.space();
        if self.s.get(self.i) == Some(&b'!') && self.s.get(self.i + 1) != Some(&b'=') {
            self.i += 1;
            let a = self.deeper(|p| p.unary())?;
            return self.term(E::Not(Box::new(a)));
        }
        if self.eat("+") {
            return self.deeper(|p| p.unary());
        }
        let mut a = self.atom()?;
        loop {
            if self.eat("[") {
                self.space();
                let k = self.s.get(self.i).filter(|c| (b'0'..b'4').contains(c)).context("a component is 0 to 3")?;
                self.i += 1;
                self.want("]")?;
                a = self.term(E::Part(Box::new(a), (k - b'0') as usize))?
            } else if self.s.get(self.i) == Some(&b'.') {
                let k = self.s.get(self.i + 1).and_then(|c| b"xyzwrgba".iter().position(|x| x == c)).map(|k| k % 4);
                let end = self.s.get(self.i + 2).is_none_or(|c| !c.is_ascii_alphanumeric() && *c != b'_');
                let k = k.filter(|_| end).with_context(|| format!("expected a component (.x .y .z .w) at character {}", self.i + 1))?;
                self.i += 2;
                a = self.term(E::Part(Box::new(a), k))?
            } else {
                return Ok(a);
            }
        }
    }
    fn word(&mut self) -> &'a str {
        let from = self.i;
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            self.i += 1
        }
        &self.text[from..self.i]
    }
    fn id(&mut self) -> Re<Id> {
        let w = self.word();
        w.parse::<Id>().ok().filter(|i| *i > 0).with_context(|| format!("expected a number after ':' or '/', not '{w}'"))
    }
    fn who(&mut self) -> Re<Who> {
        let kind = self.word();
        let colon = self.eat_now(b':');
        Ok(match (kind, colon) {
            ("this", false) => Who::This,
            ("clip", false) => Who::OwnClip,
            ("comp", false) => {
                ensure!(self.eat_now(b'/'), "expected '/' and the number of a node after @comp");
                Who::OwnNode(self.id()?)
            }
            ("clip", true) => Who::Clip(self.id()?),
            ("fx", true) => Who::Fx(self.id()?),
            ("title", true) => Who::Title(self.id()?),
            ("generator", true) => Who::Generator(self.id()?),
            ("node" | "comp", true) => {
                let a = self.id()?;
                ensure!(self.eat_now(b'/'), "expected '/' and the number of a node after @{kind}:{a}");
                let b = self.id()?;
                if kind == "node" { Who::Node(a, b) } else { Who::Comp(a, b) }
            }
            _ => bail!(
                "unknown reference '@{kind}': use @this, @clip, @comp/7, @clip:12, @fx:88, @title:9, @generator:9, @node:12/3 or @comp:5/7, each with .parameter"
            ),
        })
    }
    fn reference(&mut self) -> Re<E> {
        let who = self.who()?;
        let param = if self.eat_now(b'.') { self.word() } else { "" };
        ensure!(!param.is_empty(), "expected '.parameter' after '{}'", who.address());
        let r = Ref { who, param: param.into() };
        let i = self.refs.iter().position(|x| *x == r).unwrap_or_else(|| {
            self.refs.push(r);
            self.refs.len() - 1
        });
        self.term(E::Ref(i))
    }
    fn eat_now(&mut self, c: u8) -> bool {
        let hit = self.s.get(self.i) == Some(&c);
        self.i += hit as usize;
        hit
    }
    fn atom(&mut self) -> Re<E> {
        self.space();
        let c = *self.s.get(self.i).context("the expression ends too early")?;
        match c {
            b'(' => {
                self.i += 1;
                let e = self.cond()?;
                self.want(")")?;
                Ok(e)
            }
            b'@' => {
                self.i += 1;
                self.reference()
            }
            b'"' => {
                self.i += 1;
                let from = self.i;
                while self.s.get(self.i).is_some_and(|c| *c != b'"') {
                    self.i += 1
                }
                ensure!(self.i < self.s.len(), "a text has no closing quote");
                let t = self.text[from..self.i].to_string();
                self.i += 1;
                self.term(E::Text(t))
            }
            b'0'..=b'9' | b'.' => {
                let from = self.i;
                let digits = |p: &mut Self| {
                    while p.s.get(p.i).is_some_and(u8::is_ascii_digit) {
                        p.i += 1
                    }
                };
                digits(self);
                if self.s.get(self.i) == Some(&b'.') && self.s.get(self.i + 1).is_none_or(|c| !c.is_ascii_alphabetic()) {
                    self.i += 1;
                    digits(self)
                }
                if self.s.get(self.i).is_some_and(|c| c.eq_ignore_ascii_case(&b'e')) {
                    let back = self.i;
                    self.i += 1;
                    if self.s.get(self.i).is_some_and(|c| *c == b'-' || *c == b'+') {
                        self.i += 1
                    }
                    let at = self.i;
                    digits(self);
                    if at == self.i {
                        self.i = back
                    }
                }
                let t = &self.text[from..self.i];
                let x: f64 = t.parse().ok().filter(|x: &f64| x.is_finite()).with_context(|| format!("'{t}' is not a number"))?;
                self.term(E::Num(x))
            }
            _ if c.is_ascii_alphabetic() => {
                let w = self.word();
                if self.eat("(") {
                    let f = FUNCS.iter().position(|f| f.0 == w).with_context(|| {
                        format!("unknown function '{w}'; there are {}", FUNCS.iter().map(|f| f.0).collect::<Vec<_>>().join(", "))
                    })?;
                    let mut args = vec![];
                    while !self.eat(")") {
                        if !args.is_empty() {
                            self.want(",")?
                        }
                        args.push(self.cond()?);
                        ensure!(args.len() <= 5, "'{w}' has too many arguments")
                    }
                    let (_, lo, hi) = FUNCS[f];
                    ensure!(
                        (lo..=hi).contains(&args.len()),
                        "'{w}' takes {} arguments, not {}",
                        if lo == hi { lo.to_string() } else { format!("{lo} to {hi}") },
                        args.len()
                    );
                    return self.term(E::Call(f, args));
                }
                match w {
                    "pi" => self.term(E::Num(std::f64::consts::PI)),
                    "true" => self.term(E::Num(1.0)),
                    "false" => self.term(E::Num(0.0)),
                    _ => {
                        let v = VARS.iter().find(|v| v.0 == w).with_context(|| {
                            format!(
                                "unknown name '{w}'; there are {}, and parameters like @clip.opacity",
                                VARS.iter().map(|v| v.0).collect::<Vec<_>>().join(", ")
                            )
                        })?;
                        self.term(E::Var(v.1))
                    }
                }
            }
            _ => bail!("unexpected '{}' at character {}", self.shown(), self.i + 1),
        }
    }
}

// ------------------------------------------------------------------ evaluating
type Rv = std::result::Result<Val, String>;
fn nums(v: &Val) -> std::result::Result<([f64; 4], usize), String> {
    match v {
        Val::Num(x, n) => Ok((*x, *n)),
        Val::Text(_) => Err("a text cannot be calculated with".into()),
    }
}
/// Component by component; a single number goes with every component.
fn each(a: &Val, b: &Val, f: impl Fn(f64, f64) -> f64) -> Rv {
    let ((x, n), (y, m)) = (nums(a)?, nums(b)?);
    if n != m && n != 1 && m != 1 {
        return Err(format!("{} and {} do not go together", a.word(), b.word()));
    }
    let k = n.max(m);
    let mut o = [0.0; 4];
    for (i, o) in o.iter_mut().enumerate().take(k) {
        *o = f(if n == 1 { x[0] } else { x[i] }, if m == 1 { y[0] } else { y[i] })
    }
    Ok(Val::Num(o, k))
}
fn map(a: &Val, f: impl Fn(f64) -> f64) -> Rv {
    let (x, n) = nums(a)?;
    let mut o = [0.0; 4];
    for i in 0..n {
        o[i] = f(x[i])
    }
    Ok(Val::Num(o, n))
}
fn one(v: &Val) -> std::result::Result<f64, String> {
    match nums(v)? {
        (x, 1) => Ok(x[0]),
        _ => Err(format!("expected a number, not {}: pick a component (.x)", v.word())),
    }
}
fn yes(v: &Val) -> std::result::Result<bool, String> {
    one(v).map(|x| x != 0.0)
}
/// 0..1 from two integers, the same everywhere.
fn hash01(i: i64, seed: i64) -> f64 {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&i.to_le_bytes());
    b[8..].copy_from_slice(&seed.to_le_bytes());
    (hash64(&b, 0x9e37_79b9) >> 11) as f64 / (1u64 << 53) as f64
}
/// Smooth noise -1..1 over a line.
fn noise(x: f64, seed: i64) -> f64 {
    let b = x.floor();
    let (f, i) = (x - b, b.clamp(-9e15, 9e15) as i64);
    let t = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let (u, v) = (hash01(i, seed), hash01(i.wrapping_add(1), seed));
    (u + (v - u) * t) * 2.0 - 1.0
}
fn shown(x: f64, decimals: usize, grouped: bool) -> String {
    let s = format!("{x:.decimals$}");
    // no "-0"
    let s = if s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { s.trim_start_matches('-').to_string() } else { s };
    if !grouped {
        return s;
    }
    let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |r| ("-", r));
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',')
        }
        out.push(c)
    }
    format!("{sign}{out}{}{part}", if part.is_empty() { "" } else { "." })
}
fn run(e: &E, refs: &[Ref], env: &dyn Env) -> Rv {
    let go = |e: &E| run(e, refs, env);
    let truth = |b: bool| Val::num(b as u8 as f64);
    Ok(match e {
        E::Num(x) => Val::num(*x),
        E::Text(t) => Val::Text(t.clone()),
        E::Var(v) => env.var(*v)?,
        E::Ref(i) => env.get(&refs[*i])?,
        E::Neg(a) => map(&go(a)?, |x| -x)?,
        E::Not(a) => truth(!yes(&go(a)?)?),
        E::Part(a, k) => {
            let v = go(a)?;
            let (x, n) = nums(&v)?;
            if *k >= n {
                return Err(format!("component {k} of {}", v.word()));
            }
            Val::num(x[*k])
        }
        E::If(c, a, b) => go(if yes(&go(c)?)? { a } else { b })?,
        E::Bin(Op::And, a, b) => truth(yes(&go(a)?)? && yes(&go(b)?)?),
        E::Bin(Op::Or, a, b) => truth(yes(&go(a)?)? || yes(&go(b)?)?),
        E::Bin(Op::Cat, a, b) => {
            let t = |v: Val| match v {
                Val::Text(t) => Ok(t),
                Val::Num(x, 1) if x[0].is_finite() => Ok(shown(x[0], if x[0].fract() == 0.0 { 0 } else { 3 }, false)),
                v => Err(format!("{} cannot be joined to a text", v.word())),
            };
            let s = t(go(a)?)? + &t(go(b)?)?;
            if s.len() > MAX_TEXT {
                return Err(format!("the text is longer than {MAX_TEXT} characters"));
            }
            Val::Text(s)
        }
        E::Bin(op, a, b) => {
            let (a, b) = (go(a)?, go(b)?);
            if let (Val::Text(x), Val::Text(y), Op::Eq | Op::Ne) = (&a, &b, op) {
                return Ok(truth((x == y) == (*op == Op::Eq)));
            }
            match op {
                Op::Add => each(&a, &b, |x, y| x + y)?,
                Op::Sub => each(&a, &b, |x, y| x - y)?,
                Op::Mul => each(&a, &b, |x, y| x * y)?,
                Op::Div => each(&a, &b, |x, y| x / y)?,
                Op::Rem => each(&a, &b, f64::rem_euclid)?,
                Op::Pow => each(&a, &b, f64::powf)?,
                Op::Lt => truth(one(&a)? < one(&b)?),
                Op::Le => truth(one(&a)? <= one(&b)?),
                Op::Gt => truth(one(&a)? > one(&b)?),
                Op::Ge => truth(one(&a)? >= one(&b)?),
                Op::Eq => truth(one(&a)? == one(&b)?),
                Op::Ne => truth(one(&a)? != one(&b)?),
                Op::And | Op::Or | Op::Cat => return Err("unreachable".into()),
            }
        }
        E::Call(f, args) => {
            let v: Vec<Val> = args.iter().map(go).collect::<std::result::Result<_, _>>()?;
            let smooth = |a: f64, b: f64, x: f64| {
                let t = if a == b { (x >= a) as u8 as f64 } else { ((x - a) / (b - a)).clamp(0.0, 1.0) };
                t * t * (3.0 - 2.0 * t)
            };
            let fold = |f: fn(f64, f64) -> f64| v[1..].iter().try_fold(v[0].clone(), |a, b| each(&a, b, f));
            let seed = |k: usize| v.get(k).map_or(Ok(0.0), one).map(|x| x.round() as i64);
            match FUNCS[*f].0 {
                "sin" => map(&v[0], f64::sin)?,
                "cos" => map(&v[0], f64::cos)?,
                "tan" => map(&v[0], f64::tan)?,
                "asin" => map(&v[0], f64::asin)?,
                "acos" => map(&v[0], f64::acos)?,
                "atan2" => each(&v[0], &v[1], f64::atan2)?,
                "sqrt" => map(&v[0], f64::sqrt)?,
                "exp" => map(&v[0], f64::exp)?,
                "ln" => map(&v[0], f64::ln)?,
                "log2" => map(&v[0], f64::log2)?,
                "pow" => each(&v[0], &v[1], f64::powf)?,
                "abs" => map(&v[0], f64::abs)?,
                "sign" => map(&v[0], |x| if x == 0.0 { 0.0 } else { x.signum() })?,
                "floor" => map(&v[0], f64::floor)?,
                "ceil" => map(&v[0], f64::ceil)?,
                "round" => map(&v[0], f64::round)?,
                "fract" => map(&v[0], |x| x - x.floor())?,
                "min" => fold(f64::min)?,
                "max" => fold(f64::max)?,
                "mod" => each(&v[0], &v[1], f64::rem_euclid)?,
                "clamp" => each(&each(&v[0], &v[1], f64::max)?, &v[2], f64::min)?,
                "lerp" => {
                    let d = each(&v[1], &v[0], |b, a| b - a)?;
                    each(&v[0], &each(&d, &v[2], |d, k| d * k)?, |a, d| a + d)?
                }
                "step" => each(&v[0], &v[1], |edge, x| (x >= edge) as u8 as f64)?,
                "smoothstep" => {
                    let (a, b) = (one(&v[0])?, one(&v[1])?);
                    map(&v[2], |x| smooth(a, b, x))?
                }
                "remap" => {
                    let k: Vec<f64> = v[1..].iter().map(one).collect::<std::result::Result<_, _>>()?;
                    map(&v[0], |x| k[2] + (x - k[0]) / (k[1] - k[0]) * (k[3] - k[2]))?
                }
                "deg" => map(&v[0], f64::to_degrees)?,
                "rad" => map(&v[0], f64::to_radians)?,
                "noise" => {
                    let s = seed(1)?;
                    map(&v[0], |x| noise(x, s))?
                }
                "random" => {
                    let s = seed(1)?;
                    map(&v[0], |x| hash01(x.floor().clamp(-9e15, 9e15) as i64, s))?
                }
                "vec" => {
                    let mut o = [0.0; 4];
                    for (o, x) in o.iter_mut().zip(&v) {
                        *o = one(x)?
                    }
                    Val::Num(o, v.len())
                }
                "length" => {
                    let (x, n) = nums(&v[0])?;
                    Val::num(x[..n].iter().map(|x| x * x).sum::<f64>().sqrt())
                }
                "dot" => {
                    let (x, n) = nums(&each(&v[0], &v[1], |a, b| a * b)?)?;
                    Val::num(x[..n].iter().sum())
                }
                _ => {
                    let decimals = v.get(1).map_or(Ok(0.0), one)?;
                    let grouped = v.get(2).map_or(Ok(false), yes)?;
                    let x = one(&v[0])?;
                    if !x.is_finite() {
                        return Err("the result is not a number".into());
                    }
                    Val::Text(shown(x, decimals.clamp(0.0, 9.0) as usize, grouped))
                }
            }
        }
    })
}
/// Names an editor can offer.
pub fn words() -> (Vec<&'static str>, Vec<&'static str>) {
    (FUNCS.iter().map(|f| f.0).collect(), VARS.iter().map(|v| v.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct T;
    impl Env for T {
        fn var(&self, v: Var) -> Rv {
            Ok(match v {
                Var::Time => Val::num(2.0),
                Var::Value => Val::Num([1.0, 2.0, 0.0, 0.0], 2),
                _ => Val::num(25.0),
            })
        }
        fn get(&self, r: &Ref) -> Rv {
            match &*r.param {
                "size" => Ok(Val::Num([10.0, 20.0, 0.0, 0.0], 2)),
                "text" => Ok(Val::Text("abc".into())),
                p => Err(format!("no {p}")),
            }
        }
    }
    fn ev(s: &str) -> Rv {
        Expr::new(s).eval(&T)
    }
    fn n(s: &str) -> f64 {
        one(&ev(s).unwrap_or_else(|e| panic!("{s}: {e}"))).unwrap()
    }
    #[test]
    fn arithmetic() {
        for (s, want) in [
            ("1 + 2 * 3", 7.0),
            ("(1 + 2) * 3", 9.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("-2 ^ 2", -4.0),
            ("-7 % 5", 3.0),
            ("1 < 2 ? 10 : 20", 10.0),
            ("1 > 2 || !0 && 3 == 3", 1.0),
            ("max(1, 5, 3) - min(4, 2)", 3.0),
            ("clamp(9, 0, 1)", 1.0),
            ("lerp(10, 20, 0.25)", 12.5),
            ("remap(5, 0, 10, 100, 200)", 150.0),
            ("smoothstep(0, 1, 0.5)", 0.5),
            ("value.y * time", 4.0),
            ("@clip:12.size.y + @this.size[0]", 30.0),
            ("length(vec(3, 4))", 5.0),
            ("1e3 + 1.5E-1", 1000.15),
            (".5 + 2.", 2.5),
            ("round(deg(pi))", 180.0),
        ] {
            assert!((n(s) - want).abs() < 1e-12, "{s} = {} want {want}", n(s));
        }
        assert_eq!(ev("@fx:3.size * 2").unwrap(), Val::Num([20.0, 40.0, 0.0, 0.0], 2));
        assert_eq!(ev("vec(1,2,3) + 1").unwrap(), Val::Num([2.0, 3.0, 4.0, 0.0], 3));
        for (s, want) in [
            ("text(1234567.891, 2, 1)", "1,234,567.89"),
            ("\"n = \" & 4 & \" / \" & text(2.5, 1)", "n = 4 / 2.5"),
            ("text(-0.001, 1)", "0.0"),
            ("@title:4.text & \"!\"", "abc!"),
        ] {
            assert_eq!(ev(s).unwrap(), Val::Text(want.into()), "{s}");
        }
        assert!(
            (-1.0..=1.0).contains(&n("noise(3.7, 4)"))
                && n("noise(3.7, 4)") == n("noise(3.7, 4)")
                && n("noise(3.7, 4)") != n("noise(3.7, 5)")
        );
    }
    #[test]
    fn mistakes_are_told() {
        for (s, says) in [
            ("", "too early"),
            ("1 +", "too early"),
            ("foo", "unknown name 'foo'"),
            ("foo(1)", "unknown function"),
            ("sin(1, 2)", "takes 1 arguments"),
            ("@foo.x", "unknown reference"),
            ("@clip:x.y", "expected a number"),
            ("@comp.x", "expected '/'"),
            ("@this", "'.parameter'"),
            ("(1", "expected ')'"),
            ("1 2", "unexpected '2'"),
            ("\"a", "closing quote"),
            ("1 / 0", "not a number"),
            ("sqrt(-1)", "not a number"),
            ("\"a\" + 1", "cannot be calculated"),
            ("vec(1,2) + vec(1,2,3)", "do not go together"),
            ("@this.size > 1", "pick a component"),
            ("@this.size.z", "component 2"),
            ("@this.nix", "no nix"),
        ] {
            let e = ev(s).unwrap_err();
            assert!(e.contains(says), "{s}: {e}");
        }
        let deep = "(".repeat(2000) + "1" + &")".repeat(2000);
        assert!(ev(&deep).unwrap_err().contains("nests"));
        assert!(ev(&"1+".repeat(3000)).unwrap_err().contains("characters"));
        assert!(ev(&("1".to_string() + &"+1".repeat(1000))).unwrap_err().contains("terms"));
        assert!(ev(&("-".repeat(3000) + "1")).unwrap_err().contains("nests"));
        assert!(ev(&"2^".repeat(1000).chars().chain("2".chars()).collect::<String>()).unwrap_err().contains("nests"));
    }
    #[test]
    fn any_text_is_safe() {
        // random texts of the characters of the language never panic
        let mut s = 7u64;
        let mut next = |n: usize| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % n as u64) as usize
        };
        let parts = [
            "1", "2.5", "+", "-", "*", "/", "^", "(", ")", ",", "?", ":", "@", "clip", "comp/3", ".x", "[1]", "\"", "é", "中", " ", "sin(",
            "vec(", "&&", "&", "!", "<", "=", "value", "this", "e", ".",
        ];
        for _ in 0..20_000 {
            let t: String = (0..next(24)).map(|_| parts[next(parts.len())]).collect();
            let e = Expr::new(&t);
            let _ = e.eval(&T);
            let _ = e.renumbered(&|i| i + 1);
        }
    }
    #[test]
    fn references() {
        let e = Expr::new("@comp/7.center.x + @comp/12.size + @comp:5/7.center");
        assert_eq!(e.refs().len(), 3);
        assert_eq!(&*e.renumbered(&|i| i + 100).text, "@comp/107.center.x + @comp/112.size + @comp:5/7.center");
    }
}
