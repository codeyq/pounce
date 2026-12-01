//! Title animation: pure functions of clip-local time. Every curve ends exactly on the resting state, so nothing pops. The entrances and exits are a
//! table (`Def`): how far a part is from its place at the beginning, and how it gets there; what does not fit the table is in `special`.
use std::f32::consts::{PI, TAU};

macro_rules! anims {
    ($($n:ident),* $(,)?) => {
        /// Entrances and exits in the order of `schemas::TITLE_ANIMS`.
        #[derive(Copy, Clone, Debug, PartialEq, Eq)]
        pub enum Anim { $($n),* }
        pub const ALL: &[Anim] = &[$(Anim::$n),*];
    };
}
anims!(
    None,
    Fade,
    Rise,
    Drop,
    SlideLeft,
    SlideRight,
    Scale,
    Blur,
    Typewriter,
    TrackIn,
    Wipe,
    WordRise,
    CharFade,
    CharRise,
    Bounce,
    Pop,
    WordPop,
    Impact,
    WordImpact,
    Spin,
    Flip,
    Swing,
    RevealUp,
    RevealDown,
    RevealWords,
    RevealLetters,
    WipeCenter,
    WipeUp,
    Defocus,
    Stretch,
    Squash,
    WaveIn,
    Scatter,
    RandomFade,
    Flicker,
    Glitch,
    TypewriterCursor,
    Decode,
    SlideUp,
    SlideDown,
    Alternate,
    Gather,
    ZoomIn,
    ZoomOut,
    Rubber,
    Tilt,
);
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Unit {
    Block,
    Line,
    Word,
    Char,
}
impl Unit {
    /// Choice of `anim_unit`; None: what the animation likes.
    pub fn from_index(i: i32) -> Option<Unit> {
        [Unit::Block, Unit::Line, Unit::Word, Unit::Char].get(usize::try_from(i - 1).ok()?).copied()
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Forward,
    Backward,
    Center,
    Edges,
    Random,
}
impl Order {
    pub fn from_index(i: i32) -> Order {
        [Order::Forward, Order::Backward, Order::Center, Order::Edges, Order::Random]
            .get(i.max(0) as usize)
            .copied()
            .unwrap_or(Order::Forward)
    }
    /// Turn of unit i of n, 0 first … 1 last.
    pub fn turn(self, i: u32, n: u32) -> f32 {
        if n <= 1 {
            return 0.0;
        }
        let (i, last) = (i.min(n - 1) as f32, (n - 1) as f32);
        let out = (2.0 * i - last).abs() / last;
        match self {
            Order::Forward => i / last,
            Order::Backward => 1.0 - i / last,
            Order::Center => out,
            Order::Edges => 1.0 - out,
            Order::Random => hash(i as u32, 77),
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Ease {
    Linear,
    Cubic,
    Quint,
    Expo,
    InOut,
    Back,
    Elastic,
    Bounce,
}
impl Ease {
    /// Choice of `anim_ease`; None: the animation's own.
    pub fn from_index(i: i32) -> Option<Ease> {
        [Ease::Linear, Ease::Quint, Ease::InOut, Ease::Back, Ease::Elastic, Ease::Bounce].get(usize::try_from(i - 1).ok()?).copied()
    }
    /// 0 → 0, 1 → 1.
    pub fn at(self, x: f32) -> f32 {
        match self {
            Ease::Linear => x,
            Ease::Cubic => out_cubic(x),
            Ease::Quint => out_quint(x),
            Ease::Expo => out_expo(x),
            Ease::InOut => in_out(x),
            Ease::Back => out_back(x, 1.5),
            Ease::Elastic => elastic(x),
            Ease::Bounce => bounce(x),
        }
    }
}
/// Where the clip is in its life; progress is 0..1.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Phase {
    Hold,
    In(f32),
    Out(f32),
}
/// Lengths of the entrance and the exit; too long ones are shortened together.
pub fn lengths(dur: f64, a_in: Anim, d_in: f64, a_out: Anim, d_out: f64) -> (f64, f64) {
    let (i, o) = (if a_in == Anim::None { 0.0 } else { d_in.max(0.0) }, if a_out == Anim::None { 0.0 } else { d_out.max(0.0) });
    let k = if i + o > dur { dur / (i + o) } else { 1.0 };
    (i * k, o * k)
}
/// `tau`: seconds since the clip head, `dur`: clip length.
pub fn phase(tau: f64, dur: f64, a_in: Anim, d_in: f64, a_out: Anim, d_out: f64) -> Phase {
    if dur <= 0.0 {
        return Phase::Hold;
    }
    let (i, o) = lengths(dur, a_in, d_in, a_out, d_out);
    if i > 0.0 && tau < i {
        Phase::In((tau / i).clamp(0.0, 1.0) as f32)
    } else if o > 0.0 && tau > dur - o {
        Phase::Out(((tau - (dur - o)) / o).clamp(0.0, 1.0) as f32)
    } else {
        Phase::Hold
    }
}

// ------------------------------------------------------------------ easing (all exact at 0 and 1)
fn out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}
fn out_quint(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(5)
}
fn in_cubic(x: f32) -> f32 {
    x * x * x
}
fn out_expo(x: f32) -> f32 {
    (1.0 - 2f32.powf(-10.0 * x)) / (1.0 - 2f32.powf(-10.0))
}
fn in_out(x: f32) -> f32 {
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}
fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}
fn out_back(x: f32, s: f32) -> f32 {
    let y = x - 1.0;
    1.0 + (s + 1.0) * y * y * y + s * y * y
}
fn elastic(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // fades to exactly 1 at the end
    1.0 - 2f32.powf(-9.0 * x) * (1.0 - x * x * x) * (TAU * 2.4 * x).cos()
}
fn bounce(x: f32) -> f32 {
    let (n, d) = (7.5625, 2.75);
    if x < 1.0 / d {
        n * x * x
    } else if x < 2.0 / d {
        let x = x - 1.5 / d;
        n * x * x + 0.75
    } else if x < 2.5 / d {
        let x = x - 2.25 / d;
        n * x * x + 0.9375
    } else {
        let x = x - 2.625 / d;
        n * x * x + 0.984375
    }
    .min(1.0)
}
fn ramp(x: f32, len: f32) -> f32 {
    (x / len).clamp(0.0, 1.0)
}
/// 0..1, the same for the same numbers on every machine.
pub fn hash(i: u32, seed: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B1) ^ seed.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}
fn noise(x: f32, seed: u32) -> f32 {
    let (i, f) = (x.floor(), x - x.floor());
    let (a, b) = (hash(i as i32 as u32, seed), hash((i as i32 + 1) as u32, seed));
    2.0 * (a + (b - a) * smooth(f)) - 1.0
}
/// Local progress of a unit whose turn is `t`; the first starts at 0, the last ends at 1.
fn stagger(p: f32, t: f32, n: u32, spread: f32) -> f32 {
    if n <= 1 {
        return p;
    }
    let w = 0.34 + 0.4 / (1.0 + (n - 1) as f32 / 6.0);
    let w = (1.0 - (1.0 - w) * spread).clamp(0.06, 1.0);
    ramp(p - (1.0 - w) * t, w)
}

/// Offset from rest of one unit (lengths in ems). `dx` goes along the line, `dy` across it (down), `screen`: to the right and down of the frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Xf {
    pub dx: f32,
    pub dy: f32,
    pub screen: bool,
    pub sx: f32,
    pub sy: f32,
    /// Radians, clockwise.
    pub rot: f32,
    /// Height of the pivot above the middle of the line.
    pub pivot: f32,
    pub alpha: f32,
    /// Gaussian sigma.
    pub blur: f32,
    /// Letter spacing change: x moves by track × distance to the line anchor.
    pub track: f32,
    /// Revealed range of the line, 0..1 in reading direction, or across it.
    pub wipe: [f32; 2],
    pub across: bool,
    /// Cut off at the edges of its line.
    pub mask: bool,
    /// Not 0: another letter stands here.
    pub swap: u32,
}
pub const REST: Xf = Xf {
    dx: 0.0,
    dy: 0.0,
    screen: false,
    sx: 1.0,
    sy: 1.0,
    rot: 0.0,
    pivot: 0.0,
    alpha: 1.0,
    blur: 0.0,
    track: 0.0,
    wipe: [0.0, 1.0],
    across: false,
    mask: false,
    swap: 0,
};
impl Xf {
    pub fn still(&self) -> bool {
        Xf { alpha: 1.0, mask: false, across: false, screen: false, pivot: 0.0, ..*self } == REST
    }
}

/// How far a part is from its place at the beginning.
#[derive(Copy, Clone, Debug)]
struct Def {
    unit: Unit,
    dx: f32,
    dy: f32,
    screen: bool,
    sx: f32,
    sy: f32,
    /// Degrees.
    rot: f32,
    pivot: f32,
    blur: f32,
    track: f32,
    /// Part of its time in which it becomes visible; 0: it is visible from the start.
    alpha: f32,
    ease: Ease,
    /// The exit goes on in the direction of the entrance by this much of it.
    on: f32,
    mask: bool,
}
const D: Def = Def {
    unit: Unit::Char,
    dx: 0.0,
    dy: 0.0,
    screen: false,
    sx: 1.0,
    sy: 1.0,
    rot: 0.0,
    pivot: 0.0,
    blur: 0.0,
    track: 0.0,
    alpha: 0.4,
    ease: Ease::Quint,
    on: 0.8,
    mask: false,
};
const SLIDE: f32 = 2.4;
impl Anim {
    pub fn from_index(i: i32) -> Anim {
        ALL.get(i.max(0) as usize).copied().unwrap_or(Anim::None)
    }
    fn def(self) -> Def {
        use Anim::*;
        match self {
            None | Fade => Def { unit: Unit::Block, alpha: 1.0, ..D },
            Rise => Def { unit: Unit::Line, dy: 0.62, alpha: 0.55, ..D },
            Drop => Def { dy: -0.8, ease: Ease::Back, ..D },
            SlideLeft => Def { unit: Unit::Line, dx: SLIDE, screen: true, alpha: 0.5, ease: Ease::Expo, on: 1.0, ..D },
            SlideRight => Def { unit: Unit::Line, dx: -SLIDE, screen: true, alpha: 0.5, ease: Ease::Expo, on: 1.0, ..D },
            Scale => Def { sx: 0.38, sy: 0.38, ease: Ease::Back, ..D },
            Blur => Def { blur: 0.34, alpha: 0.8, ease: Ease::Cubic, ..D },
            Typewriter | TypewriterCursor | TrackIn | Decode | Flicker => D,
            Wipe | WipeCenter | WipeUp => Def { unit: Unit::Line, ..D },
            WordRise => Def { unit: Unit::Word, dy: 0.5, blur: 0.07, alpha: 0.6, ..D },
            CharFade => Def { alpha: 1.0, ..D },
            CharRise => Def { dy: 0.55, alpha: 0.6, ..D },
            Bounce => Def { dy: -1.1, alpha: 0.25, ease: Ease::Bounce, ..D },
            Pop => Def { sx: 0.0, sy: 0.0, alpha: 0.2, ease: Ease::Back, ..D },
            WordPop => Def { unit: Unit::Word, sx: 0.3, sy: 0.3, alpha: 0.25, ease: Ease::Back, ..D },
            Impact => Def { unit: Unit::Block, sx: 2.2, sy: 2.2, blur: 0.12, alpha: 0.6, ease: Ease::Expo, ..D },
            WordImpact => Def { unit: Unit::Word, sx: 1.9, sy: 1.9, blur: 0.1, alpha: 0.5, ease: Ease::Expo, ..D },
            Spin => Def { rot: -100.0, sx: 0.35, sy: 0.35, alpha: 0.5, ..D },
            Flip => Def { sy: 0.0, alpha: 0.25, ease: Ease::Back, ..D },
            Swing => Def { unit: Unit::Line, rot: -9.0, pivot: 1.6, alpha: 0.35, ease: Ease::Elastic, ..D },
            RevealUp => Def { unit: Unit::Line, dy: 1.5, alpha: 0.0, mask: true, on: 1.0, ..D },
            RevealDown => Def { unit: Unit::Line, dy: -1.5, alpha: 0.0, mask: true, on: 1.0, ..D },
            RevealWords => Def { unit: Unit::Word, dy: 1.5, alpha: 0.0, mask: true, on: 1.0, ..D },
            RevealLetters => Def { dy: 1.5, alpha: 0.0, mask: true, on: 1.0, ..D },
            Defocus => Def { unit: Unit::Block, blur: 0.9, sx: 1.06, sy: 1.06, alpha: 0.8, ease: Ease::Cubic, ..D },
            Stretch => Def { sx: 2.6, blur: 0.08, alpha: 0.7, ..D },
            Squash => Def { sy: 2.4, dy: -0.2, alpha: 0.5, ease: Ease::Back, ..D },
            WaveIn => Def { dy: 0.9, rot: 14.0, alpha: 0.35, ease: Ease::Elastic, ..D },
            Scatter => Def { alpha: 0.6, ..D },
            RandomFade => Def { alpha: 1.0, ..D },
            Glitch => D,
            SlideUp => Def { unit: Unit::Block, dy: SLIDE, screen: true, alpha: 0.5, ease: Ease::Expo, on: 1.0, ..D },
            SlideDown => Def { unit: Unit::Block, dy: -SLIDE, screen: true, alpha: 0.5, ease: Ease::Expo, on: 1.0, ..D },
            Alternate => Def { unit: Unit::Line, dx: SLIDE, screen: true, alpha: 0.5, ease: Ease::Expo, on: 1.0, ..D },
            Gather => Def { track: 0.8, blur: 0.06, alpha: 0.6, ..D },
            ZoomIn => Def { unit: Unit::Block, sx: 0.82, sy: 0.82, alpha: 0.7, ..D },
            ZoomOut => Def { unit: Unit::Block, sx: 1.22, sy: 1.22, alpha: 0.7, ..D },
            Rubber => Def { unit: Unit::Word, sx: 0.4, sy: 1.5, alpha: 0.2, ease: Ease::Elastic, ..D },
            Tilt => Def { unit: Unit::Line, rot: 6.0, dy: 0.5, alpha: 0.5, ..D },
        }
    }
    /// Smallest scale of its letters that matters (smaller ones are transparent).
    pub fn smallest(self) -> f32 {
        let d = self.def();
        d.sx.min(d.sy).clamp(0.2, 1.0)
    }
    /// Needs reduced glyph masks.
    pub fn blurs(self) -> bool {
        matches!(self, Anim::TrackIn) || self.def().blur > 0.0
    }
    pub fn unit(self) -> Unit {
        if self == Anim::TrackIn { Unit::Char } else { self.def().unit }
    }
    /// Changes by steps on purpose.
    #[cfg(test)]
    pub fn jumps(self) -> bool {
        matches!(self, Anim::Glitch | Anim::Decode | Anim::Flicker)
    }
    /// The finished title is faded as one picture.
    pub fn whole(self, unit: Option<Unit>) -> bool {
        self == Anim::Fade && matches!(unit, None | Some(Unit::Block))
    }
}
/// What a person set beside the animation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Tune {
    pub unit: Option<Unit>,
    pub order: Order,
    pub spread: f32,
    pub ease: Option<Ease>,
    pub amount: f32,
}
#[cfg(test)]
pub const PLAIN: Tune = Tune { unit: None, order: Order::Forward, spread: 1.0, ease: None, amount: 1.0 };
/// One part of a title.
#[derive(Copy, Clone, Debug)]
pub struct Who {
    pub i: u32,
    pub n: u32,
    /// 0 at the centre of its line … 1 at its ends.
    pub c: f32,
    pub line: u32,
}
/// Entrance (`p` 0 → 1) or, with `out`, exit of one part.
pub fn at(a: Anim, p: f32, out: bool, w: Who, k: &Tune) -> Xf {
    if a == Anim::None {
        return REST;
    }
    let d = a.def();
    let order = if a == Anim::RandomFade && k.order == Order::Forward { Order::Random } else { k.order };
    // letters that close up do it together
    let k = &Tune { spread: if a == Anim::Gather { 0.0 } else { k.spread }, ..*k };
    let turn = order.turn(w.i, w.n);
    // typing ends backwards
    let typed = matches!(a, Anim::Typewriter | Anim::TypewriterCursor);
    let q = stagger(p, if out && typed { 1.0 - turn } else { turn }, w.n, k.spread);
    let mut x = REST;
    if special(a, p, q, out, turn, w, k, &mut x) {
        return x;
    }
    let away = if out { in_cubic(q) } else { 1.0 - k.ease.unwrap_or(d.ease).at(q) } * k.amount;
    let dir = if out { -d.on } else { 1.0 };
    let side = if a == Anim::Alternate && w.line % 2 == 1 { -1.0 } else { 1.0 };
    (x.dx, x.dy, x.screen) = (d.dx * side * away * dir, d.dy * away * dir, d.screen);
    (x.sx, x.sy) = (1.0 + (d.sx - 1.0) * away, 1.0 + (d.sy - 1.0) * away);
    (x.rot, x.pivot) = ((d.rot * away * dir).to_radians(), d.pivot);
    x.blur = (d.blur * away).max(0.0);
    x.track = if out { 0.5 * d.track * away } else { d.track * away };
    x.mask = d.mask && away != 0.0;
    if d.alpha > 0.0 {
        x.alpha = match (out, a) {
            (true, _) => 1.0 - smooth(q),
            (_, Anim::Fade | Anim::CharFade | Anim::RandomFade | Anim::Blur | Anim::Defocus) => smooth(ramp(q, d.alpha)),
            _ => out_cubic(ramp(q, d.alpha)),
        };
    } else if (if out { 1.0 - q } else { q }) <= 0.0 {
        x.alpha = 0.0
    }
    if a == Anim::Scatter {
        let r = |s: u32| 2.0 * hash(w.i, s) - 1.0;
        let far = if out { in_cubic(q) } else { 1.0 - k.ease.unwrap_or(Ease::Quint).at(q) } * k.amount;
        (x.dx, x.dy, x.rot) = (2.2 * r(1) * far, 1.8 * r(2) * far, 1.6 * r(3) * far);
        (x.sx, x.sy) = (1.0 + 0.6 * r(4) * far, 1.0 + 0.6 * r(4) * far);
    }
    x
}
/// Animations that are not a way from one place to another. True: done.
fn special(a: Anim, p: f32, q: f32, out: bool, turn: f32, w: Who, k: &Tune, x: &mut Xf) -> bool {
    let n = w.n.max(1) as f32;
    let i = turn * (n - 1.0);
    match a {
        Anim::Fade if k.unit.is_none_or(|u| u == Unit::Block) => x.alpha = if out { 1.0 - smooth(p) } else { smooth(p) },
        Anim::Typewriter | Anim::TypewriterCursor => {
            // the cursor needs time after the last letter
            let p = if a == Anim::TypewriterCursor && !out { ramp(p, 0.94) } else { p };
            x.alpha = if out { 1.0 - smooth(ramp(p * n - (n - 1.0 - i), 0.6)) } else { smooth(ramp(p * n - i, 0.6)) }
        }
        Anim::TrackIn => {
            let (far, q) = if out {
                (in_cubic(p), ramp(p - 0.3 * (1.0 - w.c), 0.7))
            } else {
                (1.0 - k.ease.unwrap_or(Ease::Quint).at(p), ramp(p - 0.3 * w.c, 0.7))
            };
            x.track = if out { 0.14 } else { -0.16 } * far * k.amount;
            x.alpha = if out { 1.0 - smooth(q) } else { smooth(q) };
            x.blur = 0.05 * if out { q * q } else { 1.0 - out_cubic(q) };
        }
        Anim::Wipe | Anim::WipeUp => {
            let e = k.ease.unwrap_or(Ease::InOut).at(q).clamp(0.0, 1.0);
            x.across = a == Anim::WipeUp;
            // upwards: from the bottom of the line
            x.wipe = match (x.across, out) {
                (false, false) => [0.0, e],
                (false, true) => [e, 1.0],
                (true, false) => [1.0 - e, 1.0],
                (true, true) => [0.0, 1.0 - e],
            };
        }
        Anim::WipeCenter => {
            let e = k.ease.unwrap_or(Ease::InOut).at(if out { 1.0 - q } else { q }).clamp(0.0, 1.0);
            x.wipe = [0.5 - 0.5 * e, 0.5 + 0.5 * e];
            // a range without width still has soft edges
            x.alpha = smooth(ramp(e, 0.12));
        }
        Anim::Flicker => {
            let r = if out { 1.0 - q } else { q };
            let steps = (r * 14.0).floor();
            let on = hash(w.i, 500 + steps as u32) < 0.15 + 0.95 * r;
            x.alpha = if r <= 0.0 {
                0.0
            } else if r >= 0.92 || on {
                1.0
            } else {
                0.12
            };
        }
        Anim::Glitch => {
            // pairs of letters jump sideways, are torn wide and drop out, less and less
            let r = if out { 1.0 - p } else { p };
            let far = (1.0 - r).powf(1.2) * k.amount;
            let s = (r * 16.0).floor() as u32;
            let g = w.i / 2 + 31 * w.line;
            let h = |z: u32| 2.0 * hash(s * 131 + g, z) - 1.0;
            if hash(s * 7 + g, 9) > 0.15 + 0.7 * r {
                x.dx = 0.55 * h(1) * far;
                x.dy = 0.22 * h(3) * far;
                x.sx = 1.0 + 0.9 * h(2).max(-0.4) * far;
                if h(4) > 0.35 && r < 0.6 {
                    x.swap = 1 + s * 17 + w.i
                }
            }
            x.alpha = if r <= 0.0 {
                0.0
            } else if r > 0.85 || hash(s * 13 + g, 4) > 0.55 * (1.0 - r) {
                1.0
            } else {
                0.1
            };
        }
        Anim::Decode => {
            let r = if out { 1.0 - q } else { q };
            x.alpha = if r <= 0.0 { 0.0 } else { smooth(ramp(r, 0.2)) };
            if r < 0.9 {
                x.swap = 1 + w.i.wrapping_mul(131).wrapping_add((p * 26.0) as u32 * 7919)
            }
        }
        _ => return false,
    }
    true
}
/// Letter in front of which the cursor of the typewriter stands (fraction of all), and how visible it is.
pub fn cursor(a: Anim, p: f32, out: bool) -> Option<(f32, f32)> {
    (a == Anim::TypewriterCursor && p > 0.0 && p < 1.0).then(|| {
        let r = if out { 1.0 - p } else { ramp(p, 0.94) };
        // it comes and goes: it is not there while the title stands
        (r, if out { ramp(p, 0.04) } else { 1.0 - ramp(p - 0.96, 0.04) })
    })
}

// ------------------------------------------------------------------ while it stands
macro_rules! holds {
    ($($n:ident),* $(,)?) => {
        /// In the order of `schemas::TITLE_HOLDS`.
        #[derive(Copy, Clone, Debug, PartialEq, Eq)]
        pub enum Hold { $($n),* }
        pub const HOLDS: &[Hold] = &[$(Hold::$n),*];
    };
}
holds!(None, Push, Spread, Breathe, Pulse, Heartbeat, Float, Swing, Wave, Hop, Shake, Jitter, Wiggle, Blink, Neon, Shimmer);
impl Hold {
    pub fn from_index(i: i32) -> Hold {
        HOLDS.get(i.max(0) as usize).copied().unwrap_or(Hold::None)
    }
    pub fn unit(self) -> Unit {
        use Hold::*;
        match self {
            Wave | Hop | Jitter | Wiggle | Neon => Unit::Char,
            _ => Unit::Block,
        }
    }
    /// Goes on through the entrance and the exit.
    pub fn throughout(self) -> bool {
        matches!(self, Hold::Push | Hold::Spread)
    }
}
/// Movement of a part `tau` seconds after the head of a clip. `stands`: seconds since the entrance ended and until the exit begins; the movement
/// fades in and out there. `period` in seconds.
pub fn hold(a: Hold, tau: f64, dur: f64, stands: [f64; 2], w: Who, period: f32, amount: f32) -> Xf {
    let mut x = REST;
    if a == Hold::None || dur <= 0.0 {
        return x;
    }
    if a.throughout() {
        let u = (tau / dur).clamp(0.0, 1.0) as f32;
        match a {
            Hold::Push => {
                let s = 1.0 + 0.08 * amount * u;
                (x.sx, x.sy) = (s, s)
            }
            _ => x.track = 0.12 * amount * u,
        }
        return x;
    }
    let edge = (0.5 * period).clamp(0.08, 0.4) as f64;
    let fade = |s: f64| smooth((s / edge).clamp(0.0, 1.0) as f32);
    let k = fade(stands[0]) * fade(stands[1]) * amount;
    if k <= 0.0 {
        return x;
    }
    let t = (stands[0] / period.max(0.02) as f64) as f32;
    let u = t - t.floor();
    let part = w.i as f32 / w.n.max(1) as f32;
    let beat = |u: f32, at: f32, len: f32| if (at..at + len).contains(&u) { (PI * (u - at) / len).sin().powi(2) } else { 0.0 };
    match a {
        Hold::Breathe => {
            let s = 1.0 + 0.035 * k * (1.0 - (TAU * t).cos()) * 0.5;
            (x.sx, x.sy) = (s, s)
        }
        Hold::Pulse => {
            let s = 1.0 + 0.09 * k * beat(u, 0.0, 0.35);
            (x.sx, x.sy) = (s, s)
        }
        Hold::Heartbeat => {
            let s = 1.0 + k * (0.1 * beat(u, 0.0, 0.22) + 0.06 * beat(u, 0.26, 0.22));
            (x.sx, x.sy) = (s, s)
        }
        Hold::Float => {
            x.dy = -0.09 * k * (TAU * t).sin();
            x.dx = 0.03 * k * (TAU * 0.5 * t).sin();
            x.rot = 0.008 * k * (TAU * 0.5 * t).sin()
        }
        Hold::Swing => (x.rot, x.pivot) = ((3.0 * k * (TAU * t).sin()).to_radians(), 1.2),
        Hold::Wave => x.dy = -0.16 * k * (TAU * (t - 1.2 * part)).sin(),
        Hold::Hop => {
            let v = t - 0.6 * part;
            x.dy = -0.34 * k * beat(v - v.floor(), 0.0, 0.32)
        }
        Hold::Shake => {
            x.dx = 0.05 * k * noise(t * 9.0, 11);
            x.dy = 0.05 * k * noise(t * 9.0, 12);
            x.rot = 0.012 * k * noise(t * 9.0, 13)
        }
        Hold::Jitter => {
            // drawn anew eight times in a period
            let s = (t * 8.0).floor() as u32;
            let h = |z: u32| 2.0 * hash(w.i * 97 + s, z) - 1.0;
            (x.dx, x.dy, x.rot) = (0.022 * k * h(1), 0.028 * k * h(2), 0.035 * k * h(3))
        }
        Hold::Wiggle => x.rot = 0.12 * k * (TAU * (t + 0.37 * w.i as f32)).sin(),
        Hold::Blink => x.alpha = 1.0 - (0.85 * k).min(1.0) * 0.5 * (1.0 - (TAU * t).cos()),
        Hold::Neon => {
            let s = (t * 10.0).floor() as u32;
            let off = hash(w.i * 53 + s, 21) < 0.06;
            let low = if off { 0.35 } else { 1.0 - 0.1 * hash(s, 22) };
            x.alpha = 1.0 - k.min(1.0) * (1.0 - low)
        }
        _ => {}
    }
    x
}
/// Place of the band of light (0 at the beginning of the title, 1 at its end), its strength, and how much letters that are white already step back
/// while it passes: light does not show on white.
pub fn shimmer(a: Hold, stands: [f64; 2], period: f32, amount: f32) -> Option<(f32, f32, f32)> {
    if a != Hold::Shimmer || stands[0] <= 0.0 || stands[1] <= 0.0 {
        return None;
    }
    let t = (stands[0] / period.max(0.02) as f64) as f32;
    let u = (t - t.floor()) / 0.7;
    let k = amount.min(1.0);
    (u < 1.0).then_some((-0.3 + 1.6 * in_out(u), k, 0.5 * k * (u * PI).sin().powi(2)))
}

/// Background box / accent line state.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Decor {
    pub alpha: f32,
    /// Visible range along x (box) in reading direction.
    pub range: [f32; 2],
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
}
pub const DECOR_REST: Decor = Decor { alpha: 1.0, range: [0.0, 1.0], dx: 0.0, dy: 0.0, scale: 1.0 };
/// Background box.
pub fn box_xf(a: Anim, ph: Phase) -> Decor {
    let mut d = DECOR_REST;
    let side = |a| if a == Anim::SlideLeft { 1.0 } else { -1.0 };
    let up = |a| if a == Anim::SlideUp { 1.0 } else { -1.0 };
    match ph {
        Phase::Hold => {}
        Phase::In(p) => match a {
            Anim::None => {}
            Anim::Fade => d.alpha = smooth(p),
            Anim::Wipe | Anim::RevealUp | Anim::RevealDown | Anim::RevealWords | Anim::RevealLetters => {
                d.range = [0.0, in_out(ramp(p, 0.75))]
            }
            Anim::WipeCenter => {
                let e = 0.5 * in_out(ramp(p, 0.75));
                d.range = [0.5 - e, 0.5 + e]
            }
            Anim::SlideLeft | Anim::SlideRight => {
                d.dx = side(a) * SLIDE * (1.0 - out_expo(ramp(p, 0.8)));
                d.alpha = out_cubic(ramp(p, 0.4));
            }
            Anim::SlideUp | Anim::SlideDown => {
                d.dy = up(a) * SLIDE * (1.0 - out_expo(p));
                d.alpha = out_cubic(ramp(p, 0.5));
            }
            Anim::Scale | Anim::Pop | Anim::WordPop | Anim::Rubber => {
                d.scale = 1.0 - 0.14 * (1.0 - out_back(ramp(p, 0.7), 1.4));
                d.alpha = out_cubic(ramp(p, 0.35));
            }
            Anim::Impact | Anim::ZoomIn | Anim::ZoomOut => {
                let far = a.def().sx - 1.0;
                d.scale = 1.0 + far * (1.0 - a.def().ease.at(p));
                d.alpha = out_cubic(ramp(p, a.def().alpha));
            }
            Anim::Rise | Anim::WordRise | Anim::CharRise | Anim::Drop | Anim::Bounce => {
                let s = if matches!(a, Anim::Drop | Anim::Bounce) { -0.3 } else { 0.3 };
                d.dy = s * (1.0 - out_quint(ramp(p, 0.8)));
                d.alpha = out_cubic(ramp(p, 0.45));
            }
            _ => d.alpha = smooth(ramp(p, 0.4)),
        },
        Phase::Out(p) => match a {
            Anim::None => {}
            Anim::Fade => d.alpha = 1.0 - smooth(p),
            Anim::Wipe | Anim::RevealUp | Anim::RevealDown | Anim::RevealWords | Anim::RevealLetters => {
                d.range = [in_out(ramp(p - 0.25, 0.75)), 1.0]
            }
            Anim::WipeCenter => {
                let e = 0.5 * in_out(ramp(p - 0.25, 0.75));
                d.range = [e, 1.0 - e]
            }
            Anim::SlideLeft | Anim::SlideRight => {
                d.dx = -side(a) * SLIDE * in_cubic(ramp(p - 0.2, 0.8));
                d.alpha = 1.0 - smooth(ramp(p - 0.4, 0.6));
            }
            Anim::SlideUp | Anim::SlideDown => {
                d.dy = -up(a) * SLIDE * in_cubic(p);
                d.alpha = 1.0 - smooth(p);
            }
            Anim::Scale | Anim::Pop | Anim::WordPop | Anim::Rubber => {
                d.scale = 1.0 - 0.14 * in_cubic(ramp(p - 0.3, 0.7));
                d.alpha = 1.0 - smooth(ramp(p - 0.5, 0.5));
            }
            Anim::Impact | Anim::ZoomIn | Anim::ZoomOut => {
                d.scale = 1.0 + (a.def().sx - 1.0) * in_cubic(p);
                d.alpha = 1.0 - smooth(p);
            }
            Anim::Rise | Anim::WordRise | Anim::CharRise | Anim::Drop | Anim::Bounce => {
                let s = if matches!(a, Anim::Drop | Anim::Bounce) { 0.3 } else { -0.3 };
                d.dy = s * in_cubic(ramp(p - 0.2, 0.8));
                d.alpha = 1.0 - smooth(ramp(p - 0.45, 0.55));
            }
            _ => d.alpha = 1.0 - smooth(ramp(p - 0.5, 0.5)),
        },
    }
    d
}
/// Accent line: how much of it is drawn (0..1), plus opacity.
pub fn line_xf(a: Anim, ph: Phase) -> (f32, f32) {
    match ph {
        Phase::Hold => (1.0, 1.0),
        Phase::In(p) => match a {
            Anim::None => (1.0, 1.0),
            Anim::Fade => (1.0, smooth(p)),
            _ => (out_quint(ramp(p, 0.7)), 1.0),
        },
        Phase::Out(p) => match a {
            Anim::None => (1.0, 1.0),
            Anim::Fade => (1.0, 1.0 - smooth(p)),
            _ => (1.0 - in_cubic(ramp(p - 0.3, 0.7)), 1.0),
        },
    }
}
/// Text inside a box starts after the box during a wipe.
pub fn text_progress(a: Anim, boxed: bool, ph: Phase) -> Phase {
    let after =
        boxed && matches!(a, Anim::Wipe | Anim::WipeCenter | Anim::RevealUp | Anim::RevealDown | Anim::RevealWords | Anim::RevealLetters);
    match ph {
        Phase::In(p) if after => Phase::In(ramp(p - 0.2, 0.8)),
        Phase::Out(p) if after => Phase::Out(ramp(p, 0.8)),
        p => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::schemas::{TITLE_ANIMS, TITLE_HOLDS};
    fn dist(a: &Xf, b: &Xf) -> f32 {
        (a.dx - b.dx).abs()
            + (a.dy - b.dy).abs()
            + (a.sx - b.sx).abs()
            + (a.sy - b.sy).abs()
            + (a.rot - b.rot).abs()
            + (a.alpha - b.alpha).abs()
            + (a.blur - b.blur).abs()
            + (a.track - b.track).abs()
            + (a.wipe[0] - b.wipe[0]).abs()
            + (a.wipe[1] - b.wipe[1]).abs()
            + (a.swap != b.swap) as u32 as f32
    }
    /// The table of the model and the code name the same animations, in the same order, with the same parts.
    #[test]
    fn the_table_is_the_code() {
        let snake = |s: String| {
            s.chars().flat_map(|c| if c.is_uppercase() { vec!['_', c.to_ascii_lowercase()] } else { vec![c] }).collect::<String>()[1..]
                .to_string()
        };
        assert_eq!(ALL.len(), TITLE_ANIMS.len());
        assert_eq!(HOLDS.len(), TITLE_HOLDS.len());
        let parts = |u: Unit| match u {
            Unit::Block => "title",
            Unit::Line => "line",
            Unit::Word => "word",
            Unit::Char => "character",
        };
        for (a, t) in ALL.iter().zip(TITLE_ANIMS) {
            assert_eq!(snake(format!("{a:?}")), t.id);
            assert_eq!(parts(a.unit()), t.unit, "{}", t.id);
        }
        for (a, t) in HOLDS.iter().zip(TITLE_HOLDS) {
            assert_eq!(snake(format!("{a:?}")), t.id);
            assert_eq!(parts(a.unit()), t.unit, "{}", t.id);
        }
    }
    fn tunes() -> Vec<Tune> {
        let mut v = vec![PLAIN];
        for order in [Order::Backward, Order::Center, Order::Edges, Order::Random] {
            v.push(Tune { order, spread: 0.5, ..PLAIN })
        }
        for ease in [Ease::Linear, Ease::Quint, Ease::InOut, Ease::Back, Ease::Elastic, Ease::Bounce] {
            v.push(Tune { ease: Some(ease), amount: 1.6, ..PLAIN })
        }
        v.push(Tune { spread: 0.0, unit: Some(Unit::Word), ..PLAIN });
        v
    }
    #[test]
    fn ends_at_rest_and_never_jumps() {
        for a in ALL.iter().copied() {
            for (ti, k) in tunes().iter().enumerate() {
                for n in [1u32, 2, 5, 40] {
                    for i in [0, n / 2, n - 1] {
                        for c in [0.0, 0.5, 1.0] {
                            let w = Who { i, n, c, line: i % 3 };
                            let name = format!("{a:?} {k:?} {i}/{n}");
                            let end = at(a, 1.0, false, w, k);
                            assert!(dist(&end, &REST) < 1e-5 && !end.mask, "{name} in end {end:?}");
                            let begin = at(a, 0.0, true, w, k);
                            assert!(dist(&begin, &REST) < 1e-5 && !begin.mask, "{name} out start {begin:?}");
                            let hidden = |x: Xf| x.alpha < 1e-5 || x.wipe[1] - x.wipe[0] < 1e-5;
                            assert!(a == Anim::None || hidden(at(a, 0.0, false, w, k)) && hidden(at(a, 1.0, true, w, k)), "{name}");
                            if a.jumps() || ti > 0 && c > 0.0 {
                                continue;
                            }
                            let mut steps = if ti == 0 { 4000 } else { 2000 };
                            if matches!(a, Anim::Typewriter | Anim::TypewriterCursor) {
                                steps *= n;
                            }
                            let most = if k.ease == Some(Ease::Elastic) { 0.12 } else { 0.05 } * if ti == 0 { 1.0 } else { 2.5 };
                            let (mut p, mut q) = (at(a, 0.0, false, w, k), at(a, 0.0, true, w, k));
                            for s in 1..=steps {
                                let t = s as f32 / steps as f32;
                                let (x, y) = (at(a, t, false, w, k), at(a, t, true, w, k));
                                // letters that nobody sees may do what they like
                                let seen = |p: &Xf, x: &Xf| p.alpha.max(x.alpha) > 0.0;
                                let appears = |p: &Xf, x: &Xf| a.def().mask && (p.alpha > 0.0) != (x.alpha > 0.0);
                                assert!(!seen(&p, &x) || appears(&p, &x) || dist(&p, &x) < most, "{name} jump at {t}: {p:?} {x:?}");
                                assert!(!seen(&q, &y) || appears(&q, &y) || dist(&q, &y) < most, "{name} jump at {t}: {q:?} {y:?}");
                                (p, q) = (x, y);
                            }
                        }
                    }
                }
            }
            let close = |d: Decor| {
                (d.alpha - 1.0).abs() < 1e-5
                    && d.dx.abs() < 1e-4
                    && d.dy.abs() < 1e-5
                    && (d.scale - 1.0).abs() < 1e-5
                    && d.range[0] < 1e-5
                    && d.range[1] > 1.0 - 1e-5
            };
            assert!(close(box_xf(a, Phase::In(1.0))) && close(box_xf(a, Phase::Out(0.0))), "{a:?}");
            assert!((line_xf(a, Phase::In(1.0)).0 - 1.0).abs() < 1e-5 && (line_xf(a, Phase::Out(0.0)).0 - 1.0).abs() < 1e-5);
        }
    }
    #[test]
    fn eases_are_exact_at_their_ends() {
        for e in [Ease::Linear, Ease::Cubic, Ease::Quint, Ease::Expo, Ease::InOut, Ease::Back, Ease::Elastic, Ease::Bounce] {
            assert!(e.at(0.0).abs() < 1e-5 && (e.at(1.0) - 1.0).abs() < 1e-5, "{e:?} {} {}", e.at(0.0), e.at(1.0));
        }
        // the orders take every turn from first to last
        for o in [Order::Forward, Order::Backward, Order::Center, Order::Edges] {
            let v: Vec<f32> = (0..9).map(|i| o.turn(i, 9)).collect();
            assert!(v.contains(&0.0) && v.contains(&1.0), "{o:?} {v:?}");
        }
    }
    #[test]
    fn what_stands_begins_and_ends_at_rest() {
        for a in HOLDS.iter().copied() {
            let w = Who { i: 3, n: 8, c: 0.3, line: 0 };
            let at = |s: f64| hold(a, 1.0 + s, 8.0, [s, 6.0 - s], w, 1.6, 1.0);
            if !a.throughout() {
                assert!(dist(&at(0.0), &REST) < 1e-5 && dist(&at(6.0), &REST) < 1e-5, "{a:?}");
            }
            if matches!(a, Hold::Jitter | Hold::Neon) {
                continue;
            }
            let mut p = at(0.0);
            for k in 1..=6000 {
                let x = at(k as f64 / 1000.0);
                assert!(dist(&p, &x) < 0.02, "{a:?} at {k}: {p:?} {x:?}");
                p = x
            }
        }
        assert!(shimmer(Hold::Shimmer, [0.3, 3.0], 1.6, 1.0).is_some() && shimmer(Hold::Wave, [0.3, 3.0], 1.6, 1.0).is_none());
    }
    #[test]
    fn phases_fit_short_clips() {
        use Phase::*;
        assert_eq!(phase(0.3, 2.0, Anim::Fade, 0.6, Anim::Fade, 0.5), In(0.5));
        assert_eq!(phase(1.0, 2.0, Anim::Fade, 0.6, Anim::Fade, 0.5), Hold);
        assert_eq!(phase(1.75, 2.0, Anim::Fade, 0.6, Anim::Fade, 0.5), Out(0.5));
        // 1 s of animation in a 0.5 s clip: both halves shrink together
        assert_eq!(phase(0.125, 0.5, Anim::Fade, 0.5, Anim::Fade, 0.5), In(0.5));
        assert_eq!(phase(0.375, 0.5, Anim::Fade, 0.5, Anim::Fade, 0.5), Out(0.5));
        assert_eq!(phase(0.1, 2.0, Anim::None, 0.6, Anim::None, 0.5), Hold);
        assert_eq!(phase(-1.0, 2.0, Anim::Fade, 0.6, Anim::None, 0.5), In(0.0));
    }
}
