//! The language of parameter links: pure expressions of numbers, vectors and texts over the parameters of other objects. Everything is f64 and
//! deterministic; size and depth are limited when a text is read, so that reading and evaluating can never run away.
use pn_base::*;
use std::sync::Arc;

pub const MAX_TEXT: usize = 4096;
pub const MAX_TERMS: usize = 512;
pub const MAX_DEPTH: usize = 64;
/// Operations of one value, what it refers to included.
pub const MAX_WORK: u32 = 100_000;
/// How deep a value is made of others, through all that it refers to.
pub const MAX_INSIDE: u32 = 256;
/// Modifiers of one expression.
pub const MAX_MODS: usize = 16;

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
    /// A track, for what is heard of it.
    Track(Id),
    /// The timeline it is in, for what is heard.
    Timeline,
    /// Notes and controllers of the project (`Project::scores`).
    Score(Id),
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
            Who::Track(t) => format!("@track:{t}"),
            Who::Timeline => "@timeline".into(),
            Who::Score(s) => format!("@midi:{s}"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ref {
    pub who: Who,
    /// "" where a modifier means the object as a source.
    pub param: Arc<str>,
}
/// What is heard of a clip, a track or the timeline now (`Who`).
pub const HEARD: [&str; 5] = ["level", "db", "beat", "beats", "bar"];
/// What a score does now.
pub const PLAYED: [&str; 4] = ["velocity", "gate", "note", "since"];
impl Ref {
    /// Not a parameter: what is heard or played.
    pub fn is_signal(&self) -> bool {
        match self.who {
            Who::Track(_) | Who::Timeline | Who::Score(_) => true,
            Who::Clip(_) | Who::OwnClip => self.param.is_empty() || HEARD.contains(&&*self.param),
            _ => false,
        }
    }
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
    ("at", 2, 2),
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
    /// A value, and what a modifier of `MODS` makes of it; arguments in the order of its table.
    Mod(usize, Box<E>, Vec<Option<E>>),
}
/// A text and what it means.
#[derive(Clone, Debug)]
pub struct Expr {
    pub text: Arc<str>,
    tree: std::result::Result<Tree, String>,
    /// What versions before minor 8 read of it (`link` of a file, `older_numbers`): the same in the numbers of 0.4, where that is another text, as
    /// long as this one is not changed. The text itself: a file said it so without the expression of now, and it is in the numbers of 0.4 until its
    /// project brings it up (`older_numbers::bring_up`).
    pub older: Option<Arc<str>>,
}
#[derive(Clone, Debug, PartialEq)]
struct Tree {
    e: E,
    refs: Vec<Ref>,
    stages: Stages,
}
/// A formula as what people put together: a value, and modifiers one after the other.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stages {
    /// "value" is the own value.
    pub base: String,
    pub mods: Vec<Stage>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    /// Of `MODS`.
    pub kind: usize,
    /// By parameter, as they are written.
    pub args: Vec<(usize, String)>,
}
impl Stages {
    /// Also of a text that cannot be read: all of it is the value then.
    pub fn of(text: &str) -> Stages {
        Parser::read(text).map_or_else(|_| Stages { base: text.trim().into(), mods: vec![] }, |t| t.stages)
    }
    pub fn text(&self) -> String {
        let mut out = self.base.clone();
        for m in &self.mods {
            out += &format!(" | {}", m.text())
        }
        out
    }
}
impl Stage {
    pub fn def(&self) -> &'static Mod {
        &MODS[self.kind]
    }
    pub fn text(&self) -> String {
        let d = self.def();
        let a: Vec<String> = self.args.iter().map(|(i, t)| format!("{}: {t}", d.params[*i].id)).collect();
        format!("{}({})", d.id, a.join(", "))
    }
    pub fn arg(&self, i: usize) -> Option<&str> {
        self.args.iter().find(|a| a.0 == i).map(|a| &*a.1)
    }
    pub fn set(&mut self, i: usize, text: Option<String>) {
        self.args.retain(|a| a.0 != i);
        if let Some(t) = text {
            self.args.push((i, t));
            self.args.sort_by_key(|a| a.0)
        }
    }
}

// ------------------------------------------------------------------ modifiers
/// What an argument of a modifier is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ArgKind {
    /// A number, or one for each axis.
    Number,
    /// A parameter that is followed.
    Param,
    /// Something that is heard: a clip, a track, the timeline.
    Sound,
    /// Notes and controllers.
    Score,
}
#[derive(Debug)]
pub struct ModArg {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub kind: ArgKind,
    /// Sources have none.
    pub def: f64,
    pub range: [f64; 2],
    pub unit: &'static str,
    /// It must be there.
    pub need: bool,
}
#[derive(Debug)]
pub struct Mod {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub does: &'static str,
    pub does_zh: &'static str,
    pub params: &'static [ModArg],
}
const fn n(id: &'static str, en: &'static str, zh: &'static str, def: f64, lo: f64, hi: f64, unit: &'static str) -> ModArg {
    ModArg { id, en, zh, kind: ArgKind::Number, def, range: [lo, hi], unit, need: false }
}
const fn src(kind: ArgKind, en: &'static str, zh: &'static str, need: bool) -> ModArg {
    ModArg { id: "source", en, zh, kind, def: 0.0, range: [0.0, 0.0], unit: "", need }
}
const AMOUNT: ModArg = n("amount", "Amount", "幅度", 10.0, -1e6, 1e6, "");
const SEED: ModArg = n("seed", "Seed", "种子", 1.0, 0.0, 1e9, "");
const RELEASE: ModArg = n("release", "Release", "衰减", 0.2, 0.0, 60.0, "s");
pub static MODS: [Mod; 8] = [
    Mod {
        id: "shake",
        en: "Shake",
        zh: "抖动",
        does: "goes to a new place around the value, so many times a second, gliding for a part of the way (smooth 0 jumps, 1 never rests)",
        does_zh: "每秒若干次移到数值周围的新位置；平滑为 0 时直接跳变，为 1 时不停移动",
        params: &[AMOUNT, n("speed", "Speed", "速度", 4.0, 0.0, 1000.0, "/s"), n("smooth", "Smooth", "平滑", 1.0, 0.0, 1.0, ""), SEED],
    },
    Mod {
        id: "perturb",
        en: "Perturb",
        zh: "扰动",
        does: "wanders around the value in waves of several sizes",
        does_zh: "以大小不同的起伏围绕数值漂移",
        params: &[AMOUNT, n("speed", "Speed", "速度", 1.0, 0.0, 1000.0, "/s"), n("detail", "Detail", "细节", 3.0, 1.0, 8.0, ""), SEED],
    },
    Mod {
        id: "random",
        en: "Random",
        zh: "随机",
        does: "holds a new value around its own every so many seconds",
        does_zh: "每隔若干秒换一个围绕原值的新数值并保持",
        params: &[AMOUNT, n("every", "Every", "间隔", 0.5, 0.001, 3600.0, "s"), SEED],
    },
    Mod {
        id: "follow",
        en: "Follow",
        zh: "跟随",
        does: "does what another parameter did some seconds ago, averaged over some seconds",
        does_zh: "重复另一参数若干秒之前的变化，可在若干秒内取平均",
        params: &[
            src(ArgKind::Param, "Follows", "跟随", true),
            n("delay", "Delay", "延迟", 0.2, -60.0, 60.0, "s"),
            n("smooth", "Smooth", "平滑", 0.0, 0.0, 60.0, "s"),
            n("mix", "Mix", "混合", 1.0, 0.0, 1.0, ""),
        ],
    },
    Mod {
        id: "stretch",
        en: "Stretch",
        zh: "拉伸",
        does: "plays the animation before it at another speed, from a moment on",
        does_zh: "以另一速度播放之前的动画，可指定起点",
        params: &[
            n("speed", "Speed", "速度", 1.0, -100.0, 100.0, ""),
            n("from", "From", "起点", 0.0, -1e5, 1e5, "s"),
            n("offset", "Offset", "偏移", 0.0, -1e5, 1e5, "s"),
        ],
    },
    Mod {
        id: "audio",
        en: "Audio",
        zh: "音频驱动",
        does: "adds as much as there is heard of a clip, a track or the timeline",
        does_zh: "按片段、轨道或时间线的音量增加数值",
        params: &[
            src(ArgKind::Sound, "Listens to", "声音来源", true),
            AMOUNT,
            n("threshold", "Threshold", "阈值", 0.0, 0.0, 0.99, ""),
            RELEASE,
        ],
    },
    Mod {
        id: "beat",
        en: "Beat",
        zh: "节拍",
        does: "adds on every beat of what is heard, or of a tempo, and goes back",
        does_zh: "在所听声音的节拍上（或按给定速度）增加数值并回落",
        params: &[
            src(ArgKind::Sound, "Listens to", "声音来源", false),
            AMOUNT,
            RELEASE,
            n("every", "Every", "每几拍", 1.0, 1.0, 64.0, ""),
            n("offset", "Offset", "偏移", 0.0, -64.0, 64.0, ""),
            n("bpm", "Tempo", "速度", 0.0, 0.0, 999.0, "bpm"),
        ],
    },
    Mod {
        id: "midi",
        en: "MIDI",
        zh: "MIDI",
        does: "adds what a MIDI file plays: the velocity of its notes (or of one note), or a controller",
        does_zh: "按 MIDI 文件增加数值：音符力度（可指定音符）或控制器",
        params: &[
            src(ArgKind::Score, "Plays", "MIDI 来源", true),
            AMOUNT,
            n("note", "Note", "音符", -1.0, -1.0, 127.0, ""),
            n("controller", "Controller", "控制器", -1.0, -1.0, 127.0, ""),
            n("channel", "Channel", "通道", 0.0, 0.0, 16.0, ""),
            n("at", "Begins at", "开始于", 0.0, -1e5, 1e5, "s"),
            RELEASE,
        ],
    },
];
/// Something that came: seconds ago, how strong, and whether it lasts (a note that is held; how long it has been over otherwise).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Hit {
    pub since: f64,
    pub strength: f64,
    pub over: Option<f64>,
}
/// What a modifier asks a source.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Ask {
    /// 0..1.
    Level,
    /// The last of every so many beats, from the one at `offset` of the first bar.
    Beat { every: i64, offset: i64 },
    /// The note that is loudest now; note and channel -1: any.
    Note { note: i64, channel: i64, at: f64 },
    Controller { number: i64, channel: i64, at: f64 },
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Told {
    Number(f64),
    /// None: nothing came yet.
    Hit(Option<Hit>),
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
        Expr { text: text.into(), tree, older: None }
    }
    /// The same, with what versions before 8 read of it.
    pub fn said(text: &str, older: Option<&str>) -> Expr {
        Expr { older: older.map(Into::into), ..Expr::new(text) }
    }
    /// It is in the numbers of 0.4 still (a file said it without the expression of now).
    pub fn unread(&self) -> bool {
        self.older.as_deref() == Some(&*self.text)
    }
    pub fn error(&self) -> Option<&str> {
        self.tree.as_ref().err().map(String::as_str)
    }
    pub fn refs(&self) -> &[Ref] {
        self.tree.as_ref().map_or(&[], |t| &t.refs)
    }
    /// The value and the modifiers it is made of.
    pub fn stages(&self) -> Stages {
        self.tree.as_ref().map_or_else(|_| Stages { base: self.text.to_string(), mods: vec![] }, |t| t.stages.clone())
    }
    /// Other numbers for the nodes of the own composition.
    pub fn renumbered(&self, to: &dyn Fn(Id) -> Id) -> Expr {
        self.mapped(&|w| match w {
            Who::OwnNode(n) => Who::OwnNode(to(n)),
            w => w,
        })
    }
    /// The same with other objects (also in what versions before 8 read of it).
    pub fn mapped(&self, to: &dyn Fn(Who) -> Who) -> Expr {
        let older = self.older.as_ref().map(|o| if *o == self.text { None } else { Some(Self::mapped_text(o, to)) });
        let text = Self::mapped_text(&self.text, to);
        let older = older.map(|o| o.unwrap_or_else(|| text.clone()));
        Expr::said(&text, older.as_deref())
    }
    fn mapped_text(text: &str, to: &dyn Fn(Who) -> Who) -> String {
        let (mut out, mut rest) = (String::new(), text);
        while let Some(i) = rest.find('@') {
            let (head, tail) = rest.split_at(i);
            out.push_str(head);
            let n = 1 + tail[1..].find(|c: char| !(c.is_ascii_alphanumeric() || ":/_".contains(c))).unwrap_or(tail.len() - 1);
            let mut p = Parser { s: &tail.as_bytes()[..n], text: &tail[..n], i: 1, terms: 0, deep: 0, mods: 0, refs: vec![] };
            match p.who() {
                Ok(w) if p.i == n => out.push_str(&to(w).address()),
                _ => out.push_str(&tail[..n]),
            }
            rest = &tail[n..];
        }
        out.push_str(rest);
        out
    }
    pub fn eval(&self, env: &dyn Env) -> std::result::Result<Val, String> {
        let t = self.tree.as_ref().map_err(Clone::clone)?;
        let v = run(&t.e, &t.refs, env)?;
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
    /// As it is so many seconds later.
    fn later(&self, secs: f64, f: &mut dyn FnMut(&dyn Env) -> std::result::Result<Val, String>) -> std::result::Result<Val, String>;
    fn ask(&self, r: &Ref, a: Ask) -> std::result::Result<Told, String>;
    /// One operation more, one step deeper; an error when there were too many. `done` goes back up.
    fn step(&self) -> std::result::Result<(), String>;
    fn done(&self);
}

// ------------------------------------------------------------------ reading
struct Parser<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
    terms: usize,
    deep: usize,
    mods: usize,
    refs: Vec<Ref>,
}
type Re<T> = Result<T>;
impl<'a> Parser<'a> {
    fn read(text: &'a str) -> Re<Tree> {
        ensure!(text.len() <= MAX_TEXT, "an expression has at most {MAX_TEXT} characters");
        let mut p = Parser { s: text.as_bytes(), text, i: 0, terms: 0, deep: 0, mods: 0, refs: vec![] };
        let mut stages = Stages::default();
        let e = p.formula(Some(&mut stages))?;
        p.space();
        ensure!(p.i == p.s.len(), "unexpected '{}' at character {}", p.shown(), p.i + 1);
        Ok(Tree { e, refs: p.refs, stages })
    }
    /// A value with the modifiers behind it.
    fn formula(&mut self, mut note: Option<&mut Stages>) -> Re<E> {
        self.space();
        let from = self.i;
        let mut e = self.cond()?;
        if let Some(s) = &mut note {
            s.base = self.text[from..self.i].trim().to_string()
        }
        loop {
            self.space();
            if !(self.s.get(self.i) == Some(&b'|') && self.s.get(self.i + 1) != Some(&b'|')) {
                return Ok(e);
            }
            self.i += 1;
            let (kind, args, stage) = self.modifier()?;
            if let Some(s) = &mut note {
                s.mods.push(stage)
            }
            e = self.term(E::Mod(kind, Box::new(e), args))?;
            // (one lies in the other)
            self.mods += 1;
            ensure!(self.mods <= MAX_MODS, "an expression has at most {MAX_MODS} modifiers")
        }
    }
    fn modifier(&mut self) -> Re<(usize, Vec<Option<E>>, Stage)> {
        self.space();
        let w = self.word();
        let all = || MODS.iter().map(|m| m.id).collect::<Vec<_>>().join(", ");
        let kind = MODS.iter().position(|m| m.id == w).with_context(|| format!("unknown modifier '{w}' behind '|'; there are {}", all()))?;
        let d = &MODS[kind];
        self.want("(")?;
        let mut args: Vec<Option<E>> = d.params.iter().map(|_| None).collect();
        let mut stage = Stage { kind, args: vec![] };
        let mut next = 0;
        while !self.eat(")") {
            if !stage.args.is_empty() {
                self.want(",")?
            }
            self.space();
            // "name: value", or by place
            let back = self.i;
            let name = self.word();
            self.space();
            let i = if !name.is_empty() && self.s.get(self.i) == Some(&b':') {
                self.i += 1;
                let ids = || d.params.iter().map(|p| p.id).collect::<Vec<_>>().join(", ");
                d.params.iter().position(|p| p.id == name).with_context(|| format!("{w} has no '{name}'; it has {}", ids()))?
            } else {
                self.i = back;
                ensure!(next < d.params.len(), "{w} takes at most {} arguments", d.params.len());
                next
            };
            next = i + 1;
            ensure!(args[i].is_none(), "{w} has two values for '{}'", d.params[i].id);
            self.space();
            let from = self.i;
            let e = self.argument(d.params[i].kind, w, d.params[i].id)?;
            stage.args.push((i, self.text[from..self.i].trim().to_string()));
            args[i] = Some(e);
        }
        if let Some(i) = d.params.iter().enumerate().position(|(i, p)| p.need && args[i].is_none()) {
            bail!("{w} needs '{}'", d.params[i].id)
        }
        stage.args.sort_by_key(|a| a.0);
        Ok((kind, args, stage))
    }
    fn argument(&mut self, kind: ArgKind, w: &str, id: &str) -> Re<E> {
        let like = match kind {
            ArgKind::Number => return self.cond(),
            ArgKind::Param => "a parameter, e.g. @clip:12.position",
            ArgKind::Sound => "@clip, @clip:12, @track:3 or @timeline",
            ArgKind::Score => "@midi:4",
        };
        let e = if self.s.get(self.i) == Some(&b'@') {
            self.i += 1;
            self.reference(kind != ArgKind::Param)?
        } else {
            bail!("{w}: {id} is {like}")
        };
        let E::Ref(i) = &e else { bail!("{w}: {id} is {like}") };
        let ok = match (kind, self.refs[*i].who) {
            (ArgKind::Param, _) => !self.refs[*i].is_signal(),
            (ArgKind::Sound, Who::Clip(_) | Who::OwnClip | Who::Track(_) | Who::Timeline) => true,
            (ArgKind::Score, Who::Score(_)) => true,
            _ => false,
        };
        ensure!(ok, "{w}: {id} is {like}");
        Ok(e)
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
            ("timeline", false) => Who::Timeline,
            ("track", true) => Who::Track(self.id()?),
            ("midi", true) => Who::Score(self.id()?),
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
                "unknown reference '@{kind}': use @this, @clip, @comp/7, @clip:12, @fx:88, @title:9, @generator:9, @node:12/3 or @comp:5/7, each with .parameter, or @clip, @clip:12, @track:3, @timeline (.level .db .beat .beats .bar), @midi:4 (.velocity .gate .note .since)"
            ),
        })
    }
    /// `whole`: the object alone is meant, as a source.
    fn reference(&mut self, whole: bool) -> Re<E> {
        let who = self.who()?;
        let param = if self.eat_now(b'.') { self.word() } else { "" };
        ensure!(param.is_empty() == whole, "{} '{}'", if whole { "no parameter is expected after" } else { "expected '.parameter' after" }, who.address());
        let words: &[&str] = match who {
            Who::Track(_) | Who::Timeline => &HEARD,
            Who::Score(_) => &PLAYED,
            _ => &[],
        };
        ensure!(whole || words.is_empty() || words.contains(&param), "{} has no '{param}': it has {}", who.address(), words.join(", "));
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
                let e = self.formula(None)?;
                self.want(")")?;
                Ok(e)
            }
            b'@' => {
                self.i += 1;
                self.reference(false)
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
                    ensure!(FUNCS.iter().any(|f| f.0 == w) || !MODS.iter().any(|m| m.id == w), "{w} is a modifier: it stands behind what it changes, as in value | {w}(…)");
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
fn truth(b: bool) -> Val {
    Val::num(b as u8 as f64)
}
fn run(e: &E, refs: &[Ref], env: &dyn Env) -> Rv {
    env.step()?;
    let v = inside(e, refs, env);
    env.done();
    v
}
fn inside(e: &E, refs: &[Ref], env: &dyn Env) -> Rv {
    let go = |e: &E| run(e, refs, env);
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
        E::Bin(..) => {
            // a + b + c …: one after the other, not one inside of the other
            let (mut first, mut rest) = (e, vec![]);
            while let E::Bin(op, a, b) = first {
                rest.push((*op, &**b));
                first = a
            }
            let mut v = go(first)?;
            for (op, b) in rest.into_iter().rev() {
                v = match op {
                    Op::And => truth(yes(&v)? && yes(&go(b)?)?),
                    Op::Or => truth(yes(&v)? || yes(&go(b)?)?),
                    op => both(op, v, go(b)?)?,
                }
            }
            v
        }
        E::Mod(kind, base, args) => modified(*kind, base, args, refs, env)?,
        E::Call(f, args) if FUNCS[*f].0 == "at" => {
            let now = one(&env.var(Var::Time)?)?;
            let to = one(&go(&args[1])?)?;
            env.later(within(to - now)?, &mut |env| run(&args[0], refs, env))?
        }
        E::Call(f, args) => call(FUNCS[*f].0, &args.iter().map(go).collect::<std::result::Result<Vec<_>, _>>()?)?,
    })
}
/// An operator of two values (not && and ||, which do not need both).
fn both(op: Op, a: Val, b: Val) -> Rv {
    if op == Op::Cat {
        let t = |v: Val| match v {
            Val::Text(t) => Ok(t),
            Val::Num(x, 1) if x[0].is_finite() => Ok(shown(x[0], if x[0].fract() == 0.0 { 0 } else { 3 }, false)),
            v => Err(format!("{} cannot be joined to a text", v.word())),
        };
        let s = t(a)? + &t(b)?;
        return if s.len() > MAX_TEXT { Err(format!("the text is longer than {MAX_TEXT} characters")) } else { Ok(Val::Text(s)) };
    }
    if let (Val::Text(x), Val::Text(y), Op::Eq | Op::Ne) = (&a, &b, op) {
        return Ok(truth((x == y) == (op == Op::Eq)));
    }
    Ok(match op {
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
    })
}
fn call(name: &str, v: &[Val]) -> Rv {
    let smooth = |a: f64, b: f64, x: f64| {
        let t = if a == b { (x >= a) as u8 as f64 } else { ((x - a) / (b - a)).clamp(0.0, 1.0) };
        t * t * (3.0 - 2.0 * t)
    };
    let fold = |f: fn(f64, f64) -> f64| v[1..].iter().try_fold(v[0].clone(), |a, b| each(&a, b, f));
    let seed = |k: usize| v.get(k).map_or(Ok(0.0), one).map(|x| x.round() as i64);
    Ok(match name {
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
            for (o, x) in o.iter_mut().zip(v) {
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
    })
}
/// Seconds that a moment may be away.
fn within(secs: f64) -> std::result::Result<f64, String> {
    if secs.abs() <= 1e6 { Ok(secs) } else { Err("the moment is too far away".into()) }
}
/// What a modifier makes of a value.
fn modified(kind: usize, base: &E, args: &[Option<E>], refs: &[Ref], env: &dyn Env) -> Rv {
    let d = &MODS[kind];
    let at = |id: &str| d.params.iter().position(|p| p.id == id).filter(|i| args[*i].is_some());
    // a number of the modifier, within its range
    let num = |id: &str| -> std::result::Result<f64, String> {
        let Some(i) = d.params.iter().position(|p| p.id == id) else { return Ok(0.0) };
        let x = match &args[i] {
            Some(e) => one(&run(e, refs, env)?).map_err(|w| format!("{}: {id}: {w}", d.id))?,
            None => d.params[i].def,
        };
        let [lo, hi] = d.params[i].range;
        if x.is_finite() { Ok(x.clamp(lo, hi)) } else { Err(format!("{}: {id} is not a number", d.id)) }
    };
    let source = |id: &str| -> std::result::Result<&Ref, String> {
        match at(id).and_then(|i| args[i].as_ref()) {
            Some(E::Ref(r)) => Ok(&refs[*r]),
            _ => Err(format!("{} needs '{id}'", d.id)),
        }
    };
    let amount = || -> Rv {
        match d.params.iter().position(|p| p.id == "amount").and_then(|i| args[i].as_ref()) {
            Some(e) => run(e, refs, env),
            None => Ok(Val::num(AMOUNT.def)),
        }
    };
    let time = || one(&env.var(Var::Time)?);
    // as many different numbers (-1..1) as the value has axes, times the amount
    let around = |v: Val, f: &dyn Fn(i64) -> f64| -> Rv {
        let (_, n) = nums(&v)?;
        let r = Val::Num(std::array::from_fn(|c| if c < n { f(c as i64) } else { 0.0 }), n);
        each(&v, &each(&r, &amount()?, |a, b| a * b)?, |a, b| a + b)
    };
    // each axis has a line of its own
    let axis = |seed: f64, c: i64| (seed.round() as i64).wrapping_mul(0x1_0000).wrapping_add(c);
    let by = |v: &Val, k: f64| -> Rv { each(v, &each(&amount()?, &Val::num(k), |a, b| a * b)?, |a, b| a + b) };
    let fade = |since: f64, release: f64| if since < 0.0 { 0.0 } else if release <= 0.0 { (since <= 0.0) as u8 as f64 } else { (-since / release).exp() };
    if d.id == "stretch" {
        let (speed, from, offset, now) = (num("speed")?, num("from")?, num("offset")?, time()?);
        return env.later(within(from + (now - from) * speed + offset - now)?, &mut |env| run(base, refs, env));
    }
    let v = run(base, refs, env)?;
    match d.id {
        "shake" => {
            let (speed, smooth, seed) = (num("speed")?, num("smooth")?, num("seed")?);
            let x = time()? * speed;
            let (i, f) = (x.floor().clamp(-9e15, 9e15), x - x.floor());
            let u = if smooth <= 0.0 { 1.0 } else { (f / smooth).clamp(0.0, 1.0) };
            let u = u * u * (3.0 - 2.0 * u);
            around(v, &|c| {
                let r = |i: f64| hash01(i as i64, axis(seed, c)) * 2.0 - 1.0;
                r(i - 1.0) + (r(i) - r(i - 1.0)) * u
            })
        }
        "perturb" => {
            let (speed, detail, seed) = (num("speed")?, num("detail")?.round() as i64, num("seed")?);
            let x = time()? * speed;
            around(v, &|c| {
                let (mut sum, mut all) = (0.0, 0.0);
                for o in 0..detail {
                    let k = 0.5f64.powi(o as i32);
                    sum += k * noise(x / k, axis(seed, c).wrapping_add(o * 64));
                    all += k
                }
                sum / all
            })
        }
        "random" => {
            let (every, seed) = (num("every")?, num("seed")?);
            let i = (time()? / every + 1e-9).floor().clamp(-9e15, 9e15) as i64;
            around(v, &|c| hash01(i, axis(seed, c)) * 2.0 - 1.0)
        }
        "follow" => {
            let (delay, smooth, mix) = (num("delay")?, num("smooth")?, num("mix")?);
            let s = source("source")?;
            const N: i32 = 8;
            let many = if smooth > 0.0 { N } else { 0 };
            let mut sum: Option<Val> = None;
            for k in 0..=many {
                let back = delay + smooth * k as f64 / N as f64;
                let x = env.later(-back, &mut |env| {
                    env.step()?;
                    env.get(s)
                })?;
                sum = Some(match sum {
                    None => x,
                    Some(s) => each(&s, &x, |a, b| a + b)?,
                })
            }
            let w = map(&sum.unwrap_or(v.clone()), |x| x / (many + 1) as f64)?;
            each(&v, &each(&w, &v, |w, v| (w - v) * mix)?, |a, b| a + b)
        }
        "audio" => {
            let (threshold, release) = (num("threshold")?, num("release")?);
            let s = source("source")?;
            const N: i32 = 24;
            let mut top = 0.0f64;
            for k in 0..=if release > 0.0 { N } else { 0 } {
                let back = release * 3.0 * k as f64 / N as f64;
                let mut heard = 0.0;
                env.later(-back, &mut |env| {
                    env.step()?;
                    if let Told::Number(x) = env.ask(s, Ask::Level)? {
                        heard = x
                    }
                    Ok(Val::num(0.0))
                })?;
                top = top.max(heard * fade(back, release))
            }
            by(&v, ((top - threshold) / (1.0 - threshold)).max(0.0))
        }
        "beat" => {
            let (release, every, offset, bpm) = (num("release")?, num("every")?.round().max(1.0), num("offset")?.round(), num("bpm")?);
            let since = match at("source") {
                Some(_) => match env.ask(source("source")?, Ask::Beat { every: every as i64, offset: offset as i64 })? {
                    Told::Hit(h) => h.map(|h| h.since),
                    Told::Number(_) => None,
                },
                None if bpm > 0.0 => {
                    let x = time()? * bpm / 60.0 - offset;
                    (x >= -1e-9).then(|| (x - ((x + 1e-9) / every).floor() * every).max(0.0) * 60.0 / bpm)
                }
                None => return Err("beat needs 'source' or 'bpm'".into()),
            };
            by(&v, since.map_or(0.0, |s| fade(s, release)))
        }
        "midi" => {
            let (note, number, channel, at, release) = (num("note")?.round() as i64, num("controller")?.round() as i64, num("channel")?.round() as i64, num("at")?, num("release")?);
            // channels are counted from 1; 0: any
            let channel = channel - 1;
            let a = if number >= 0 { Ask::Controller { number, channel, at } } else { Ask::Note { note, channel, at } };
            by(&v, match env.ask(source("source")?, a)? {
                Told::Number(x) => x,
                Told::Hit(Some(h)) => h.strength * h.over.map_or(1.0, |o| fade(o, release)),
                Told::Hit(None) => 0.0,
            })
        }
        _ => Ok(v),
    }
}
/// Names an editor can offer.
pub fn words() -> (Vec<&'static str>, Vec<&'static str>) {
    (FUNCS.iter().map(|f| f.0).collect(), VARS.iter().map(|v| v.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// At a moment; `slope` is a hundred times the time.
    struct T(f64, std::cell::Cell<u32>);
    impl Env for T {
        fn var(&self, v: Var) -> Rv {
            Ok(match v {
                Var::Time => Val::num(self.0),
                Var::Value => Val::Num([1.0, 2.0, 0.0, 0.0], 2),
                _ => Val::num(25.0),
            })
        }
        fn get(&self, r: &Ref) -> Rv {
            match &*r.param {
                "size" => Ok(Val::Num([10.0, 20.0, 0.0, 0.0], 2)),
                "slope" => Ok(Val::num(self.0 * 100.0)),
                "text" => Ok(Val::Text("abc".into())),
                p => Err(format!("no {p}")),
            }
        }
        fn later(&self, secs: f64, f: &mut dyn FnMut(&dyn Env) -> Rv) -> Rv {
            f(&T(self.0 + secs, Default::default()))
        }
        // (a level that is full from 1 s to 1.5 s, 0.8 from 3 s to 3.5 s; a beat a second; a note of half of the velocity that ended at 1.75 s; a controller)
        fn ask(&self, _: &Ref, a: Ask) -> std::result::Result<Told, String> {
            Ok(match a {
                Ask::Level => Told::Number(if (3.0..3.5).contains(&self.0) { 0.8 } else { (1.0..1.5).contains(&self.0) as u8 as f64 }),
                Ask::Beat { every, .. } => Told::Hit(Some(Hit { since: self.0.rem_euclid(every as f64), strength: 1.0, over: None })),
                Ask::Note { note: 61, .. } => Told::Hit(None),
                Ask::Note { .. } => Told::Hit(Some(Hit { since: 1.0, strength: 0.5, over: (self.0 > 1.75).then(|| self.0 - 1.75) })),
                Ask::Controller { number, .. } => Told::Number(number as f64 / 100.0),
            })
        }
        fn step(&self) -> std::result::Result<(), String> {
            self.1.set(self.1.get() + 1);
            if self.1.get() > MAX_INSIDE { Err("inside".into()) } else { Ok(()) }
        }
        fn done(&self) {
            self.1.set(self.1.get() - 1)
        }
    }
    fn at(t: f64, s: &str) -> Rv {
        Expr::new(s).eval(&T(t, Default::default()))
    }
    fn ev(s: &str) -> Rv {
        at(2.0, s)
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
        // a long sum is not deep; what is deep for its evaluation is said
        assert_eq!(n(&("1".to_string() + &"+1".repeat(250))), 251.0);
        let all = "(1)".to_string() + &".x".repeat(300);
        assert!(ev(&all).unwrap_err().contains("inside"), "{:?}", ev(&all));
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
            "|", "shake(", "amount:", "midi(", "@midi:1", "@track:3", ".level", "at(", "1", "2.5", "+", "-", "*", "/", "^", "(", ")", ",", "?", ":", "@", "clip", "comp/3", ".x", "[1]", "\"", "é", "中", " ", "sin(",
            "vec(", "&&", "&", "!", "<", "=", "value", "this", "e", ".",
        ];
        for _ in 0..20_000 {
            let t: String = (0..next(24)).map(|_| parts[next(parts.len())]).collect();
            let e = Expr::new(&t);
            let _ = e.eval(&T(1.0, Default::default()));
            let _ = e.renumbered(&|i| i + 1);
        }
    }
    /// What every modifier makes, against its formula.
    #[test]
    fn modifiers() {
        let r = |i: i64, seed: i64| hash01(i, seed * 0x1_0000) * 2.0 - 1.0;
        let s = |u: f64| u * u * (3.0 - 2.0 * u);
        for (t, e, want) in [
            // shake: a place every quarter of a second, half of the way moving, then still
            (2.0625, "5 | shake(amount: 3, speed: 4, smooth: 0.5, seed: 7)", 5.0 + 3.0 * (r(7, 7) + (r(8, 7) - r(7, 7)) * s(0.5))),
            (2.2, "5 | shake(3, 4, 0.5, 7)", 5.0 + 3.0 * r(8, 7)),
            (2.01, "5 | shake(3, 4, 0, 7)", 5.0 + 3.0 * r(8, 7)),
            (2.25, "5 | shake(3, 4, 1)", 5.0 + 3.0 * r(8, 1)),
            (1.0, "5 | shake(speed: 0)", 5.0 + 10.0 * r(-1, 1)),
            // perturb: octaves of noise
            (1.3, "5 | perturb(4, 2, 1, 3)", 5.0 + 4.0 * noise(2.6, 3 << 16)),
            (1.3, "5 | perturb(4, 2, 2, 3)", 5.0 + 4.0 * (noise(2.6, 3 << 16) + 0.5 * noise(5.2, (3 << 16) + 64)) / 1.5),
            (1.3, "5 | random(2, 0.5, 9)", 5.0 + 2.0 * r(2, 9)),
            (1.4999, "5 | random(2, 0.5, 9)", 5.0 + 2.0 * r(2, 9)),
            (1.5, "5 | random(2, 0.5, 9)", 5.0 + 2.0 * r(3, 9)),
            // follow: late, averaged, in part
            (2.0, "5 | follow(@clip:3.slope, delay: 0.5)", 150.0),
            (2.0, "5 | follow(@clip:3.slope, delay: 0.5, smooth: 1)", 100.0),
            (2.0, "10 | follow(@clip:3.slope, 0.5, mix: 0.25)", 45.0),
            (2.0, "10 | follow(@clip:3.slope, -0.5)", 250.0),
            // stretch: what stands before it, at another time
            (2.0, "time | stretch(3)", 6.0),
            (2.0, "time | stretch(0.5, from: 1)", 1.5),
            (2.0, "time | stretch(1, offset: -0.25)", 1.75),
            (2.0, "@clip:3.slope | stretch(2) | stretch(2)", 800.0),
            (2.0, "(time | stretch(2)) + time", 6.0),
            // audio: the level, and its way down
            (1.25, "5 | audio(@track:3, amount: 8)", 13.0),
            (0.5, "5 | audio(@clip, 8)", 5.0),
            (1.6, "5 | audio(@timeline, 8, release: 0)", 5.0),
            // (looked at every 0.1 s backwards: the loudest of it, as much as it has faded)
            (1.95, "5 | audio(@clip:4, 8, release: 0.8)", 5.0 + 8.0 * (-0.5f64 / 0.8).exp()),
            (1.25, "5 | audio(@track:3, 8, threshold: 0.5)", 13.0),
            (3.25, "5 | audio(@track:3, 8, threshold: 0.6)", 9.0),
            // beat: of what is heard, of a tempo
            (2.5, "5 | beat(@timeline, 8, 0.5)", 5.0 + 8.0 * (-1.0f64).exp()),
            (2.5, "5 | beat(@timeline, 8, 0.5, every: 2)", 5.0 + 8.0 * (-1.0f64).exp()),
            (1.5, "5 | beat(bpm: 120, amount: 8, release: 0.25)", 13.0),
            (1.6, "5 | beat(bpm: 120, amount: 8, release: 0.25)", 5.0 + 8.0 * (-0.1f64 / 0.25).exp()),
            (1.6, "5 | beat(bpm: 120, amount: 8, release: 0.25, every: 2)", 5.0 + 8.0 * (-0.6f64 / 0.25).exp()),
            (1.6, "5 | beat(bpm: 120, amount: 8, release: 0.25, every: 2, offset: 1)", 5.0 + 8.0 * (-0.1f64 / 0.25).exp()),
            (0.25, "5 | beat(bpm: 120, amount: 8, offset: 4)", 5.0),
            // midi
            (1.0, "5 | midi(@midi:4, 8)", 9.0),
            (2.0, "5 | midi(@midi:4, 8, release: 0.5)", 5.0 + 4.0 * (-0.5f64).exp()),
            (2.0, "5 | midi(@midi:4, 8, note: 61)", 5.0),
            (2.0, "5 | midi(@midi:4, 8, controller: 25)", 7.0),
            // one after the other; named or by place; anything as an amount
            (1.25, "1 | audio(@track:3, 8) | midi(@midi:4, 2)", 10.0),
            (1.25, "1 | audio(@track:3, amount: @clip:3.slope / 25)", 6.0),
            (2.0, "at(@clip:3.slope, 0.5)", 50.0),
            (2.0, "at(@clip:3.slope, time - 0.5) - at(time, 7)", 143.0),
        ] {
            let got = one(&at(t, e).unwrap_or_else(|w| panic!("{e}: {w}"))).unwrap();
            assert!((got - want).abs() < 1e-9, "{e} at {t} = {got}, want {want}");
            // the same text again, the same number (seeds, not chance)
            assert_eq!(at(t, e).unwrap(), Val::num(got), "{e}");
        }
        // every axis goes its own way, and an amount of two numbers is of two axes
        let Val::Num(v, 2) = at(1.3, "value | shake(vec(1, 0), 4)").unwrap() else { panic!() };
        assert!(v[1] == 2.0 && v[0] != 1.0);
        let Val::Num(v, 2) = at(1.3, "value | shake(100, 4, seed: 2)").unwrap() else { panic!() };
        assert!((v[0] - 1.0 - (v[1] - 2.0)).abs() > 1.0, "{v:?}");
        let Val::Num(w, 2) = at(1.3, "value | shake(100, 4, seed: 3)").unwrap() else { panic!() };
        assert!((v[0] - w[0]).abs() > 1.0, "another seed, another way");
        // a shake that never rests has no jumps
        let mut last = n("0 | shake(1, 4)");
        for i in 0..4000 {
            let x = one(&at(2.0 + i as f64 / 4000.0, "0 | shake(1, 4)").unwrap()).unwrap();
            assert!((x - last).abs() < 0.004 && x.abs() <= 1.0, "{i}: {last} {x}");
            last = x
        }
        for (s, says) in [
            ("value | wobble(1)", "unknown modifier 'wobble'"),
            ("value | shake(sped: 1)", "has no 'sped'; it has amount, speed, smooth, seed"),
            ("value | shake(1, amount: 2)", "two values for 'amount'"),
            ("value | shake(1, 2, 3, 4, 5)", "at most 4 arguments"),
            ("value | follow()", "needs 'source'"),
            ("value | follow(@timeline.level)", "is a parameter"),
            ("value | follow(3)", "is a parameter"),
            ("value | audio(@clip:3.opacity)", "no parameter is expected"),
            ("value | audio(@midi:3)", "@track:3 or @timeline"),
            ("value | midi(@track:3)", "@midi:4"),
            ("value | audio()", "needs 'source'"),
            ("value | beat()", "needs 'source' or 'bpm'"),
            ("shake(1)", "stands behind what it changes"),
            ("@track:3.volume", "has no 'volume': it has level, db, beat, beats, bar"),
            ("@midi:3.level", "has no 'level'"),
            ("@track:3", "'.parameter'"),
            ("value | shake(\"a\")", "cannot be calculated"),
            ("at(1, 1e9)", "too far away"),
            ("value | random(every: 1 / 0)", "is not a number"),
        ] {
            let e = ev(s).unwrap_err();
            assert!(e.contains(says), "{s}: {e}");
        }
        let many = "1".to_string() + &" | shake(1)".repeat(MAX_MODS + 1);
        assert!(ev(&many).unwrap_err().contains("modifiers"));
        assert!(ev(&("1".to_string() + &" | shake(1)".repeat(MAX_MODS))).is_ok());
        // every modifier is named with its arguments, defaults lie in their ranges
        for m in &MODS {
            assert!(m.params.iter().all(|p| p.def >= p.range[0] && p.def <= p.range[1]), "{}", m.id);
            assert!(!m.zh.is_empty() && !m.does.is_empty() && !m.does_zh.is_empty());
        }
    }
    #[test]
    fn a_formula_is_a_value_and_modifiers() {
        for (text, base, mods, again) in [
            ("value", "value", vec![], "value"),
            (" 1 + 2 |shake( 3,seed:4 )| beat(bpm:120)", "1 + 2", vec!["shake(amount: 3, seed: 4)", "beat(bpm: 120)"], "1 + 2 | shake(amount: 3, seed: 4) | beat(bpm: 120)"),
            ("(value | shake(1)) * 2 | follow(@clip:3.x, smooth: (1 | shake(2)))", "(value | shake(1)) * 2", vec!["follow(source: @clip:3.x, smooth: (1 | shake(2)))"], "(value | shake(1)) * 2 | follow(source: @clip:3.x, smooth: (1 | shake(2)))"),
            ("1 || 0", "1 || 0", vec![], "1 || 0"),
            ("1 +", "1 +", vec![], "1 +"),
        ] {
            let s = Stages::of(text);
            assert_eq!((s.base.as_str(), s.mods.iter().map(Stage::text).collect::<Vec<_>>(), s.text()), (base, mods.iter().map(|m| m.to_string()).collect(), again.to_string()), "{text}");
            assert_eq!(Stages::of(&s.text()), s);
            assert_eq!(Expr::new(text).stages(), s);
        }
        let mut s = Stages::of("value | shake(3, seed: 4)");
        s.mods[0].set(1, Some("8".into()));
        s.mods[0].set(0, None);
        assert_eq!((s.text(), s.mods[0].arg(3), s.mods[0].arg(0)), ("value | shake(speed: 8, seed: 4)".into(), Some("4"), None));
    }
    #[test]
    fn references() {
        let e = Expr::new("@clip:3.level + @track:9.db | audio(@track:9) | midi(@midi:4) | follow(@clip:3.opacity) | beat(@timeline)");
        assert_eq!(e.error(), None);
        assert_eq!(e.refs().iter().map(Ref::is_signal).collect::<Vec<_>>(), [true, true, true, true, false, true]);
        let to = e.mapped(&|w| match w {
            Who::Track(t) => Who::Track(t + 1),
            Who::Score(t) => Who::Score(t + 2),
            Who::Clip(t) => Who::Clip(t + 3),
            w => w,
        });
        assert_eq!(&*to.text, "@clip:6.level + @track:10.db | audio(@track:10) | midi(@midi:6) | follow(@clip:6.opacity) | beat(@timeline)");
        let e = Expr::new("@comp/7.center.x + @comp/12.size + @comp:5/7.center");
        assert_eq!(e.refs().len(), 3);
        assert_eq!(&*e.renumbered(&|i| i + 100).text, "@comp/107.center.x + @comp/112.size + @comp:5/7.center");
    }
}
