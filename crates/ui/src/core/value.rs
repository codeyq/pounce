//! Numbers: formatting, expression input, and the one relative value drag every parameter control uses.
use super::grammar;
use super::input::{Key, Mods};
use super::{Response, Ui};
use pn_base::Vec2;

/// Response curve of a slider or knob.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Scale {
    #[default]
    Linear,
    /// Frequencies, times, zoom.
    Log,
    /// Decibels with the fader law (C-37).
    Fader,
}
/// dB → fader position (C-37).
pub const FADER: [(f32, f32); 12] = [
    (12.0, 1.0),
    (6.0, 0.875),
    (0.0, 0.75),
    (-5.0, 0.64),
    (-10.0, 0.53),
    (-15.0, 0.43),
    (-20.0, 0.34),
    (-30.0, 0.215),
    (-40.0, 0.13),
    (-50.0, 0.07),
    (-60.0, 0.03),
    (-70.0, 0.0),
];
/// Silence of the fader law.
pub const FADER_MIN: f32 = -70.0;
pub fn fader_pos(db: f32) -> f32 {
    table(&FADER, db)
}
pub fn fader_db(pos: f32) -> f32 {
    let rev: Vec<(f32, f32)> = FADER.iter().map(|(d, p)| (*p, *d)).collect();
    table(&rev, pos)
}
/// dBFS → meter height (C-39).
pub const METER: [(f32, f32); 12] = [
    (0.0, 1.0),
    (-3.0, 0.93),
    (-6.0, 0.86),
    (-9.0, 0.79),
    (-12.0, 0.72),
    (-18.0, 0.60),
    (-24.0, 0.49),
    (-30.0, 0.39),
    (-40.0, 0.25),
    (-50.0, 0.13),
    (-60.0, 0.04),
    (-70.0, 0.0),
];
pub fn meter_pos(db: f32) -> f32 {
    table(&METER, db)
}
fn table(t: &[(f32, f32)], x: f32) -> f32 {
    if x >= t[0].0 {
        return t[0].1;
    }
    for w in t.windows(2) {
        if x >= w[1].0 {
            return w[1].1 + (w[0].1 - w[1].1) * (x - w[1].0) / (w[0].0 - w[1].0);
        }
    }
    t[t.len() - 1].1
}
impl Scale {
    /// Value → 0..1 along the control.
    pub fn to_unit(self, v: f32, lo: f32, hi: f32) -> f32 {
        if hi <= lo {
            return 0.0;
        }
        match self {
            Scale::Linear => (v - lo) / (hi - lo),
            Scale::Log => {
                let lo = lo.max(1e-6);
                (v.max(lo) / lo).ln() / (hi / lo).ln()
            }
            Scale::Fader => (fader_pos(v) - fader_pos(lo)) / (fader_pos(hi) - fader_pos(lo)).max(1e-6),
        }
    }
    pub fn from_unit(self, u: f32, lo: f32, hi: f32) -> f32 {
        match self {
            Scale::Linear => lo + (hi - lo) * u,
            Scale::Log => {
                let lo = lo.max(1e-6);
                lo * (hi / lo).powf(u)
            }
            Scale::Fader => fader_db(fader_pos(lo) + (fader_pos(hi) - fader_pos(lo)) * u),
        }
    }
}

/// How a number is shown.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct NumFmt<'a> {
    pub decimals: u8,
    pub unit: &'a str,
    /// Always show the sign.
    pub signed: bool,
}
impl NumFmt<'_> {
    /// Digits without the unit; U+2212 for negative values, never "−0".
    pub fn number(&self, v: f32) -> String {
        if v == f32::NEG_INFINITY {
            return "−∞".into();
        }
        let s = format!("{:.*}", self.decimals as usize, v.abs());
        let zero = s.bytes().all(|b| b == b'0' || b == b'.');
        if v < 0.0 && !zero {
            format!("−{s}")
        } else if self.signed && !zero {
            format!("+{s}")
        } else {
            s
        }
    }
    pub fn full(&self, v: f32) -> String {
        if self.unit.is_empty() { self.number(v) } else { format!("{} {}", self.number(v), self.unit) }
    }
}
/// Decimals for a slider range (2.15).
pub fn decimals_for(smin: f32, smax: f32) -> u8 {
    let r = (smax - smin).abs();
    if r <= 0.0 || !r.is_finite() {
        return 2;
    }
    (-(r / 1000.0).log10() - 1e-4).ceil().clamp(0.0, 3.0) as u8
}

/// Evaluate what the user typed into a number field (G-43): number with or without its unit, arithmetic, `+=12`, `-=3`, `*=1.5`, `/=2`,
/// `*=50%`. `,` and `.` are decimal separators; full-width characters from input methods are accepted. A leading `=` is ignored.
pub fn parse_number(text: &str, current: f64, unit: &str) -> Option<f64> {
    let clean = |s: &str| s.chars().filter(|c| !c.is_whitespace()).map(normalize).collect::<String>().to_lowercase();
    let (mut t, unit) = (clean(text), clean(unit));
    if t.is_empty() {
        return None;
    }
    if matches!(t.as_str(), "-∞" | "-inf") {
        return Some(f64::NEG_INFINITY);
    }
    let rel = ["+=", "-=", "*=", "/="].into_iter().find(|p| t.starts_with(p));
    let pct = t.ends_with('%');
    if pct && (unit == "%" || matches!(rel, Some("*=" | "/="))) {
        t.pop();
    } else if !unit.is_empty() {
        if let Some(s) = t.strip_suffix(&unit) {
            t = s.to_string();
        }
    }
    let scale = if pct && matches!(rel, Some("*=" | "/=")) { 0.01 } else { 1.0 };
    let v = match rel {
        Some(p) => {
            let x = eval(&t[2..])? * scale;
            match p {
                "+=" => current + x,
                "-=" => current - x,
                "*=" => current * x,
                _ => current / x,
            }
        }
        None => eval(t.strip_prefix('=').unwrap_or(&t))?,
    };
    v.is_finite().then_some(v)
}
fn normalize(c: char) -> char {
    match c {
        '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
        '．' | '。' | ',' | '，' | '、' => '.',
        '＋' => '+',
        '－' | '−' | '–' | 'ー' => '-',
        '＊' | '×' | '·' => '*',
        '／' | '÷' => '/',
        '（' => '(',
        '）' => ')',
        '％' => '%',
        '＝' => '=',
        '：' | '；' => ':',
        c => c,
    }
}
fn eval(s: &str) -> Option<f64> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        depth: u32,
    }
    impl P<'_> {
        fn peek(&self) -> u8 {
            self.s.get(self.i).copied().unwrap_or(0)
        }
        fn sum(&mut self) -> Option<f64> {
            let mut a = self.product()?;
            loop {
                match self.peek() {
                    b'+' => {
                        self.i += 1;
                        a += self.product()?;
                    }
                    b'-' => {
                        self.i += 1;
                        a -= self.product()?;
                    }
                    _ => return Some(a),
                }
            }
        }
        fn product(&mut self) -> Option<f64> {
            let mut a = self.unary()?;
            loop {
                match self.peek() {
                    b'*' => {
                        self.i += 1;
                        a *= self.unary()?;
                    }
                    b'/' => {
                        self.i += 1;
                        a /= self.unary()?;
                    }
                    _ => return Some(a),
                }
            }
        }
        fn unary(&mut self) -> Option<f64> {
            match self.peek() {
                b'-' => {
                    self.i += 1;
                    self.unary().map(|v| -v)
                }
                b'+' => {
                    self.i += 1;
                    self.unary()
                }
                _ => self.atom(),
            }
        }
        fn atom(&mut self) -> Option<f64> {
            let v = if self.peek() == b'(' {
                self.i += 1;
                self.depth += 1;
                if self.depth > 32 {
                    return None;
                }
                let v = self.sum()?;
                if self.peek() == b')' {
                    self.i += 1;
                }
                self.depth -= 1;
                v
            } else {
                let st = self.i;
                while self.peek().is_ascii_digit() || self.peek() == b'.' {
                    self.i += 1;
                }
                let mut end = self.i;
                if self.i > st
                    && self.peek() == b'e'
                    && (self.s.get(self.i + 1).is_some_and(|c| c.is_ascii_digit())
                        || (matches!(self.s.get(self.i + 1), Some(b'-' | b'+'))
                            && self.s.get(self.i + 2).is_some_and(|c| c.is_ascii_digit())))
                {
                    self.i += 2;
                    while self.peek().is_ascii_digit() {
                        self.i += 1;
                    }
                    end = self.i;
                }
                std::str::from_utf8(&self.s[st..end]).ok()?.parse::<f64>().ok()?
            };
            if self.peek() == b'k' {
                self.i += 1;
                return Some(v * 1000.0);
            }
            Some(v)
        }
    }
    let mut p = P { s: s.as_bytes(), i: 0, depth: 0 };
    let v = p.sum()?;
    (p.i == p.s.len()).then_some(v)
}

/// Where an edit is inside its gesture. One gesture is one undo step.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EditPhase {
    /// First change of a drag.
    Begin,
    /// Further changes.
    Change,
    /// The drag ended; the value is final.
    End,
    /// Escape: the value is the one before the gesture.
    Cancel,
    /// Complete edit in one go (typing, click, key step, reset).
    Once,
}
impl EditPhase {
    pub fn starts(self) -> bool {
        matches!(self, EditPhase::Begin | EditPhase::Once)
    }
    pub fn finishes(self) -> bool {
        matches!(self, EditPhase::End | EditPhase::Cancel | EditPhase::Once)
    }
}
/// Geometry of a value drag.
#[derive(Copy, Clone)]
pub struct DragSpec<'a> {
    /// Unit space (0..1 of the soft range) per point of travel.
    pub per_pt: f32,
    /// Vertical (up = more) instead of horizontal.
    pub vertical: bool,
    /// Allowed unit range (hard limits).
    pub lo: f32,
    pub hi: f32,
    /// Hide and lock the cursor.
    pub capture: bool,
    /// Nearest target of a stepped drag, in unit space.
    pub land: &'a dyn Fn(f32) -> f32,
    /// Speed of a stepped drag.
    pub step_speed: f32,
}
#[derive(Default)]
struct DragState {
    start: f32,
    acc: f32,
    began: bool,
    live: bool,
}
impl Ui {
    /// The relative value drag (G-19, G-21, G-22): `u` is the current unit position, returns the new one with its phase. Nothing jumps to
    /// the pointer; ⇧ careful, ⌘ stepped, Escape restores. ⌥ starts a copy of the value instead (handled by the parameter).
    pub fn unit_drag(&mut self, r: &Response, u: f32, s: &DragSpec) -> Option<(f32, EditPhase)> {
        let id = r.id.child("drag");
        if r.drag_started && r.button == super::MouseButton::Left && !grammar::makes_copy(self.input.mods) {
            *self.state::<DragState>(id) = DragState { start: u, acc: u, began: false, live: true };
        }
        let st = self.state_ref::<DragState>(id).filter(|s| s.live)?;
        let (start, mut acc, began) = (st.start, st.acc, st.began);
        if (r.dragging || r.released) && self.input.take(Mods::NONE, Key::Escape) {
            self.state::<DragState>(id).live = false;
            self.release();
            self.relayout();
            return began.then_some((start, EditPhase::Cancel));
        }
        if r.drag_ended || (!r.held && !r.dragging) {
            self.state::<DragState>(id).live = false;
            return began.then_some((u, EditPhase::End));
        }
        if s.capture {
            self.out.capture = true;
        }
        // The threshold does not count: the value starts moving from where it was.
        let d: Vec2 = r.travel();
        let t = if s.vertical { -d.y } else { d.x };
        if t == 0.0 {
            return None;
        }
        let m = self.input.mods;
        let speed = if grammar::careful(m) {
            grammar::FINE
        } else if grammar::stepped(m) {
            s.step_speed
        } else {
            1.0
        };
        acc = (acc + t * s.per_pt * speed).clamp(s.lo, s.hi);
        let out = if grammar::stepped(m) { (s.land)(acc).clamp(s.lo, s.hi) } else { acc };
        let st = self.state::<DragState>(id);
        st.acc = acc;
        if out == u {
            return None;
        }
        st.began = true;
        Some((out, if began { EditPhase::Change } else { EditPhase::Begin }))
    }
    /// A value drag of this widget is in progress.
    pub fn value_dragging(&self, r: &Response) -> bool {
        self.state_ref::<DragState>(r.id.child("drag")).is_some_and(|s| s.live && s.began)
    }
}
/// Typographic minus sign for numbers formatted with `format!` (2.15).
pub fn minus(s: &str) -> String {
    s.replace('-', "\u{2212}")
}
/// Round to the shown decimals so that what is displayed is what is stored.
pub fn quantize(v: f32, decimals: u8) -> f32 {
    let k = 10f64.powi(decimals as i32 + 1);
    ((v as f64 * k).round() / k) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expressions() {
        let p = |s: &str| parse_number(s, 10.0, "px");
        assert_eq!(p("1920/2"), Some(960.0));
        assert_eq!(p("=1920/2"), Some(960.0));
        assert_eq!(p("1920 px"), Some(1920.0));
        assert_eq!(p("+=12"), Some(22.0));
        assert_eq!(p("-=3"), Some(7.0));
        assert_eq!(p("*=1.5"), Some(15.0));
        assert_eq!(p("/=4"), Some(2.5));
        assert_eq!(p("*=50%"), Some(5.0));
        assert_eq!(p("1,5"), Some(1.5));
        assert_eq!(p("２０．５"), Some(20.5));
        assert_eq!(p("（1＋2）×3"), Some(9.0));
        assert_eq!(p("−4"), Some(-4.0));
        assert_eq!(p("-(2+3)*2"), Some(-10.0));
        assert_eq!(p("2.5k"), Some(2500.0));
        assert_eq!(p("1e3"), Some(1000.0));
        for bad in ["", "abc", "1/0", "2+", "1..2", "(", "5x", "50%", "*1.5"] {
            assert_eq!(p(bad), None, "{bad}");
        }
        assert_eq!(parse_number("50%", 10.0, "%"), Some(50.0));
        assert_eq!(parse_number("50", 10.0, "%"), Some(50.0));
        assert_eq!(parse_number("-∞", 0.0, "dB"), Some(f64::NEG_INFINITY));
    }
    #[test]
    fn formatting() {
        let f = NumFmt { decimals: 1, unit: "dB", signed: false };
        assert_eq!(f.number(-12.34), "−12.3");
        assert_eq!(f.number(-0.01), "0.0");
        assert_eq!(f.full(3.0), "3.0 dB");
        assert_eq!(NumFmt { signed: true, ..f }.number(6.0), "+6.0");
        for (lo, hi, d) in [(0.0, 100.0, 1), (0.0, 2.0, 3), (-3840.0, 3840.0, 0), (-60.0, 12.0, 2), (0.0, 1000.0, 0), (0.0, 1.0, 3)] {
            assert_eq!(decimals_for(lo, hi), d, "{lo} {hi}");
        }
    }
    #[test]
    fn scales_invert() {
        for (s, lo, hi) in [(Scale::Linear, -5.0, 10.0), (Scale::Log, 20.0, 20000.0), (Scale::Fader, -70.0, 12.0)] {
            for i in 0..=20 {
                let u = i as f32 / 20.0;
                let v = s.from_unit(u, lo, hi);
                assert!((s.to_unit(v, lo, hi) - u).abs() < 1e-3, "{s:?} {u} {v}");
            }
        }
        assert_eq!(fader_pos(0.0), 0.75);
        assert_eq!(meter_pos(-18.0), 0.60);
        assert!((fader_db(0.0) - FADER_MIN).abs() < 1e-3);
    }
}
