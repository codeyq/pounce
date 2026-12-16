//! What a parameter is (static), what it currently holds, and what the user can do to it.
use super::super::Choice;
use crate::color::Color;
use crate::core::grammar::Steps;
use crate::core::value::decimals_for;
use crate::core::{EditPhase, NumFmt, Scale};
use crate::i18n::tr;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ParamKind {
    Float,
    Int,
    Bool,
    Choice,
    Angle,
    Color,
    Vec2,
    Vec3,
    Vec4,
    Text,
}
impl ParamKind {
    pub fn comps(self) -> usize {
        match self {
            ParamKind::Vec2 => 2,
            ParamKind::Vec3 => 3,
            ParamKind::Vec4 | ParamKind::Color => 4,
            ParamKind::Text => 0,
            _ => 1,
        }
    }
    /// Edited through numbers.
    pub fn numeric(self) -> bool {
        matches!(self, ParamKind::Float | ParamKind::Int | ParamKind::Angle | ParamKind::Vec2 | ParamKind::Vec3 | ParamKind::Vec4)
    }
}
/// Static description of a parameter. Const builders: `ParamDesc::float("gain", "Gain").range(0.0, 2.0).def(1.0)`.
#[derive(Copy, Clone, Debug)]
pub struct ParamDesc<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub help: &'a str,
    pub kind: ParamKind,
    pub def: [f32; 4],
    /// Hard limits: values outside are refused.
    pub min: f32,
    pub max: f32,
    /// Slider range.
    pub smin: f32,
    pub smax: f32,
    pub unit: &'a str,
    pub scale: Scale,
    pub decimals: Option<u8>,
    /// Targets of stepped drags; default by kind and unit.
    pub steps: Option<Steps>,
    pub choices: &'a [Choice<'a>],
    pub group: &'a str,
    pub animatable: bool,
    /// Never linked to another value: editors reach the edge of the row.
    pub plain: bool,
    /// Its name stands beside it already (a row of a popover): it is told and spoken, not drawn again.
    pub beside: bool,
    /// It may have none (`ParamVal::mixed`, shown as a dash): emptied and settled, it is put back to that.
    pub empties: bool,
    /// The first two components can keep their ratio.
    pub ratio: bool,
    pub multiline: bool,
    /// Default of a text.
    pub def_text: &'a str,
    /// The value that means "decided by the application" (G-89): shown as the word Auto, with the result beside it when it is known.
    pub auto: Option<f32>,
    /// Shown as stars (a rating from 0 to the maximum; below 0 is rejected).
    pub stars: bool,
    /// An angle that grows to the left (directions of sound, seen from above): its dial is turned that way.
    pub left: bool,
    /// Prefixes of vector components.
    pub comp_names: &'a [&'a str],
    /// Choices: resting on an entry shows it (G-81). Then `Begin` and `Change` arrive before anything was chosen and `Cancel` takes them
    /// back; without it there is one act, for the choice.
    pub preview: bool,
}
impl<'a> ParamDesc<'a> {
    pub const fn new(id: &'a str, name: &'a str, kind: ParamKind) -> Self {
        ParamDesc {
            id,
            name,
            help: "",
            kind,
            def: [0.0; 4],
            min: f32::MIN,
            max: f32::MAX,
            smin: 0.0,
            smax: 1.0,
            unit: "",
            scale: Scale::Linear,
            decimals: None,
            steps: None,
            choices: &[],
            group: "",
            animatable: false,
            plain: false,
            beside: false,
            empties: false,
            ratio: false,
            multiline: false,
            def_text: "",
            auto: None,
            stars: false,
            left: false,
            comp_names: &["X", "Y", "Z", "W"],
            preview: false,
        }
    }
    pub const fn float(id: &'a str, name: &'a str) -> Self {
        Self::new(id, name, ParamKind::Float)
    }
    pub const fn int(id: &'a str, name: &'a str) -> Self {
        Self::new(id, name, ParamKind::Int)
    }
    pub const fn bool(id: &'a str, name: &'a str) -> Self {
        Self::new(id, name, ParamKind::Bool)
    }
    pub const fn angle(id: &'a str, name: &'a str) -> Self {
        ParamDesc { smin: -180.0, smax: 180.0, min: -36000.0, max: 36000.0, unit: "°", ..Self::new(id, name, ParamKind::Angle) }
    }
    pub const fn color(id: &'a str, name: &'a str) -> Self {
        ParamDesc { def: [1.0, 1.0, 1.0, 1.0], ..Self::new(id, name, ParamKind::Color) }
    }
    pub const fn vec2(id: &'a str, name: &'a str) -> Self {
        Self::new(id, name, ParamKind::Vec2)
    }
    pub const fn vec4(id: &'a str, name: &'a str) -> Self {
        Self::new(id, name, ParamKind::Vec4)
    }
    pub const fn text(id: &'a str, name: &'a str) -> Self {
        Self::new(id, name, ParamKind::Text)
    }
    pub const fn choice(id: &'a str, name: &'a str, choices: &'a [Choice<'a>]) -> Self {
        ParamDesc { choices, ..Self::new(id, name, ParamKind::Choice) }
    }
    /// Slider range and hard limits.
    pub const fn range(self, lo: f32, hi: f32) -> Self {
        ParamDesc { smin: lo, smax: hi, min: lo, max: hi, ..self }
    }
    /// Slider range only.
    pub const fn soft(self, lo: f32, hi: f32) -> Self {
        ParamDesc { smin: lo, smax: hi, ..self }
    }
    pub const fn hard(self, lo: f32, hi: f32) -> Self {
        ParamDesc { min: lo, max: hi, ..self }
    }
    pub const fn def(self, v: f32) -> Self {
        ParamDesc { def: [v, v, v, v], ..self }
    }
    pub const fn def4(self, def: [f32; 4]) -> Self {
        ParamDesc { def, ..self }
    }
    pub const fn unit(self, unit: &'a str) -> Self {
        ParamDesc { unit, ..self }
    }
    pub const fn help(self, help: &'a str) -> Self {
        ParamDesc { help, ..self }
    }
    pub const fn group(self, group: &'a str) -> Self {
        ParamDesc { group, ..self }
    }
    pub const fn scale(self, scale: Scale) -> Self {
        ParamDesc { scale, ..self }
    }
    pub const fn decimals(self, n: u8) -> Self {
        ParamDesc { decimals: Some(n), ..self }
    }
    pub const fn steps(self, s: Steps) -> Self {
        ParamDesc { steps: Some(s), ..self }
    }
    pub const fn animatable(self) -> Self {
        ParamDesc { animatable: true, ..self }
    }
    pub const fn ratio(self) -> Self {
        ParamDesc { ratio: true, ..self }
    }
    pub const fn comps(self, names: &'a [&'a str]) -> Self {
        ParamDesc { comp_names: names, ..self }
    }
    pub const fn beside(self) -> Self {
        ParamDesc { beside: true, ..self }
    }
    pub const fn empties(self, on: bool) -> Self {
        ParamDesc { empties: on, ..self }
    }
    pub const fn multiline(self) -> Self {
        ParamDesc { multiline: true, ..self }
    }
    pub fn fmt(&self) -> NumFmt<'a> {
        let d = self.decimals.unwrap_or(match self.kind {
            ParamKind::Int => 0,
            ParamKind::Angle => 1,
            _ if self.unit == "dB" => 1,
            // (seconds and milliseconds that begin below one: 0.6 s is not "1 s")
            _ if self.scale == Scale::Log && self.smin >= 1.0 => 0,
            _ if self.scale == Scale::Log && self.smax > 10.0 => 1,
            _ => decimals_for(self.smin, self.smax),
        });
        NumFmt { decimals: d, unit: self.unit, signed: false }
    }
    /// Where ⌘-drags land (GT-7).
    pub fn targets(&self) -> Steps {
        self.steps.unwrap_or(match (self.kind, self.unit) {
            (ParamKind::Angle, _) => Steps::Angle,
            (_, "dB") => Steps::Decibel,
            (_, "Hz" | "kHz") => Steps::Frequency,
            (ParamKind::Int, _) if self.smax - self.smin <= 20.0 => Steps::Unit,
            _ => Steps::Round(self.smax - self.smin),
        })
    }
    /// Fill origin of a slider (C-07): the default when it lies inside a linear range, else the low end.
    pub fn origin(&self) -> f32 {
        if self.scale == Scale::Linear && self.smin < self.def[0] && self.def[0] < self.smax { self.def[0] } else { self.smin }
    }
    /// Smallest nudge that is worth one key press (GT-3): ten times the last decimal.
    pub fn nudge(&self) -> f32 {
        if self.kind == ParamKind::Int { 1.0 } else { 10f32.powi(1 - self.fmt().decimals as i32) }
    }
    pub fn is_modified(&self, v: &ParamVal) -> bool {
        // what the application decided is nobody's change
        if v.mixed || v.source == Source::Auto {
            return false;
        }
        match self.kind {
            ParamKind::Text => v.text != self.def_text,
            k => v.v[..k.comps()] != self.def[..k.comps()],
        }
    }
    /// The value stands for "decided by the application".
    pub fn is_auto(&self, v: &ParamVal) -> bool {
        !v.mixed && self.kind.numeric() && self.auto.is_some_and(|a| v.v[..self.kind.comps()].iter().all(|x| *x == a))
    }
    /// Automatic in either way of saying so: by the value that stands for it, or by the application.
    pub fn shows_auto(&self, v: &ParamVal) -> bool {
        self.is_auto(v) || v.source == Source::Auto && !v.mixed
    }
    /// Value as shown in copies, tooltips and the automation tree.
    pub fn text_of(&self, v: &ParamVal) -> String {
        if v.mixed {
            return "—".into();
        }
        match self.kind {
            ParamKind::Bool => (if v.v[0] > 0.5 { "on" } else { "off" }).into(),
            ParamKind::Choice => self.choices.get(v.v[0].round().max(0.0) as usize).map_or(String::new(), |c| c.text.into()),
            ParamKind::Color => Color::from_array(v.v).to_hex(),
            ParamKind::Text => v.text.into(),
            k => {
                let f = self.fmt();
                let auto = self.is_auto(v);
                let x = if auto { v.result } else { Some(v.v) };
                let auto = auto || v.source == Source::Auto;
                let Some(x) = x else { return tr("ui.auto").text.into() };
                let s: Vec<String> = x[..k.comps()].iter().map(|x| f.number(*x)).collect();
                let s = if f.unit.is_empty() { s.join("  ") } else { format!("{} {}", s.join("  "), f.unit) };
                if auto { format!("{} {s}", tr("ui.auto").text) } else { s }
            }
        }
    }
    /// Allowed range in words.
    pub fn range_text(&self) -> Option<String> {
        if !self.kind.numeric() || self.min == f32::MIN || self.max == f32::MAX {
            return None;
        }
        // Ends with as many decimals as they need: what is named can be typed.
        let f = self.fmt();
        let end = |x: f32| {
            let mut f = f;
            while f.decimals < 6 && !crate::core::value::parse_number(&f.number(x), 0.0, "").is_some_and(|y| (self.min..=self.max).contains(&(y as f32))) {
                f.decimals += 1;
            }
            f.number(x)
        };
        Some(format!("{} – {}{}{}", end(self.min), end(self.max), if f.unit.is_empty() { "" } else { " " }, f.unit))
    }
}
/// "Allowed: 0 – 1": what a refused value is told. (A full-width colon has its space in itself.)
pub fn allowed(range: &str) -> String {
    let t = tr("ui.allowed").text;
    if t.ends_with('：') { format!("{t}{range}") } else { format!("{t} {range}") }
}
/// Keyframe state at the playhead.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum KeyState {
    /// Not animated.
    #[default]
    None,
    /// Animated, no key at the playhead.
    Between,
    /// Key at the playhead.
    On,
    /// Differs between the selected objects.
    Mixed,
}
/// Where a value comes from.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Source<'a> {
    #[default]
    Own,
    /// Decided by the application (G-89).
    Auto,
    /// Follows another parameter; its address.
    Link(&'a str),
    /// Live expression; its text.
    Expr(&'a str),
    /// Set by automation, a track or an agent.
    Driven,
}
/// Current value and state of a parameter.
#[derive(Copy, Clone, Debug, Default)]
pub struct ParamVal<'a> {
    pub v: [f32; 4],
    pub text: &'a str,
    /// Several objects with different values; `lo`..`hi` is their range (first component).
    pub mixed: bool,
    pub lo: f32,
    pub hi: f32,
    pub key: KeyState,
    pub prev: bool,
    pub next: bool,
    pub source: Source<'a>,
    /// Disabled with `D`: the default is used.
    pub off: bool,
    /// Why it cannot be edited.
    pub reason: Option<&'a str>,
    /// Address for agents ("clip:12.opacity"); identifies the subject.
    pub addr: &'a str,
    /// Where the value comes from, as a chain in words (G-48); shown when resting on the modified dot.
    pub why: &'a str,
    /// The first two components keep their ratio.
    pub ratio: bool,
    /// What an automatic value is at the moment.
    pub result: Option<[f32; 4]>,
    /// The number, where `v` holds too little of it.
    pub exact: Option<f64>,
}
impl<'a> ParamVal<'a> {
    pub fn new(v: [f32; 4]) -> Self {
        ParamVal { v, ..Default::default() }
    }
    pub fn scalar(v: f32) -> Self {
        ParamVal::new([v, 0.0, 0.0, 0.0])
    }
    pub fn text(s: &'a str) -> Self {
        ParamVal { text: s, ..Default::default() }
    }
    pub fn addr(self, addr: &'a str) -> Self {
        ParamVal { addr, ..self }
    }
}
/// What the user did to a parameter.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamAct {
    /// New value. `comps` is a bit mask of touched components; with mixed values `delta` is what to add to every object.
    Set {
        v: [f32; 4],
        comps: u8,
        delta: Option<[f32; 4]>,
        phase: EditPhase,
    },
    Text {
        s: String,
        phase: EditPhase,
    },
    /// A typed number of which 24 bits hold too little.
    Exact(f64),
    /// Text that began with "=": a live expression (G-43).
    Expr(String),
    /// To the default; an animated parameter gets the default at the playhead (G-31).
    Reset,
    /// Out of the result and back (G-47).
    Enable(bool),
    /// Set or remove a keyframe at the playhead (G-44).
    Key,
    KeyPrev,
    KeyNext,
    /// Remove keyframes, link and expression; the value stays (G-28).
    ClearDrivers,
    /// Follow the parameter with this address (G-46).
    LinkTo(String),
    /// Make the source of the link the subject; of an expression, its text.
    GoToSource,
    /// Write an expression.
    Formula,
    /// Keep the ratio of the first two components.
    Ratio(bool),
    /// Explain the value (G-48).
    Why,
    /// Second control in the pinned section (G-51).
    Pin,
    /// The value was copied: an animated parameter can add its keyframes to the clipboard (`PARAM_KEYS_TYPE`, G-45).
    Copied,
    /// Keyframes from the clipboard.
    PasteKeys(String),
}
/// Payload of a value dragged with ⌥ (G-20), accepted by every parameter of a compatible type.
#[derive(Clone, Debug)]
pub struct ParamDrag {
    pub addr: String,
    pub kind: ParamKind,
    pub v: [f32; 4],
    /// Neutral value: a parameter with another one takes the deviation from it.
    pub def: [f32; 4],
    pub text: String,
}
/// Payload of a dragged link glyph (G-46): drop it on the parameter to follow.
#[derive(Clone, Debug)]
pub struct LinkDrag {
    /// The parameter that will follow.
    pub addr: String,
}
/// Private pasteboard type of parameter values.
pub const PARAM_TYPE: &str = "app.pounce.param";
/// Private pasteboard type of copied keyframes (text the application wrote).
pub const PARAM_KEYS_TYPE: &str = "app.pounce.keyframes";

/// Read a value from pasted text or another parameter. Err = why not.
pub fn convert_value(d: &ParamDesc, v: &ParamVal, s: &str) -> Result<[f32; 4], String> {
    let bad = || tr("ui.wrong_type").text.to_string();
    if d.kind == ParamKind::Color {
        if let Some(c) = Color::parse_hex(s) {
            return Ok(c.to_array());
        }
    }
    if d.kind == ParamKind::Choice {
        if let Some(i) = d.choices.iter().position(|c| c.text.eq_ignore_ascii_case(s.trim()) || c.key == s.trim()) {
            return Ok([i as f32, 0.0, 0.0, 0.0]);
        }
    }
    let nums: Vec<f32> = s.split_whitespace().filter_map(|x| crate::core::value::parse_number(x, 0.0, d.unit)).map(|x| x as f32).collect();
    if nums.is_empty() || nums.iter().any(|x| !x.is_finite()) {
        return Err(bad());
    }
    let n = d.kind.comps();
    let mut o = v.v;
    for (i, x) in o.iter_mut().enumerate().take(n) {
        // A single number fills every component.
        let Some(k) = nums.get(i).or(if nums.len() == 1 { nums.first() } else { None }) else { continue };
        if d.kind.numeric() && !(d.min..=d.max).contains(k) {
            return Err(allowed(&d.range_text().unwrap_or_default()));
        }
        *x = *k;
    }
    if matches!(d.kind, ParamKind::Int | ParamKind::Bool | ParamKind::Choice) {
        o[0] = o[0].round();
        if d.kind == ParamKind::Choice && (o[0] < 0.0 || o[0] as usize >= d.choices.len()) {
            return Err(bad());
        }
    }
    Ok(o)
}

/// Variables that `ui.param` can edit.
pub trait ParamValue {
    fn get(&self) -> [f32; 4];
    fn set(&mut self, v: [f32; 4]);
    fn text(&self) -> String {
        String::new()
    }
    fn set_text(&mut self, _s: &str) {}
}
macro_rules! scalar {
    ($($t:ty: $to:expr, $from:expr;)*) => { $(impl ParamValue for $t {
        fn get(&self) -> [f32; 4] {
            let f: fn(&$t) -> f32 = $to;
            [f(self), 0.0, 0.0, 0.0]
        }
        fn set(&mut self, v: [f32; 4]) {
            let f: fn(f32) -> $t = $from;
            *self = f(v[0])
        }
    })* };
}
scalar! {
    f32: |x| *x, |v| v;
    f64: |x| *x as f32, |v| v as f64;
    bool: |x| *x as u32 as f32, |v| v > 0.5;
    i32: |x| *x as f32, |v| v.round() as i32;
    usize: |x| *x as f32, |v| v.round().max(0.0) as usize;
}
impl ParamValue for Color {
    fn get(&self) -> [f32; 4] {
        self.to_array()
    }
    fn set(&mut self, v: [f32; 4]) {
        *self = Color::from_array(v)
    }
}
impl ParamValue for pn_base::Vec2 {
    fn get(&self) -> [f32; 4] {
        [self.x, self.y, 0.0, 0.0]
    }
    fn set(&mut self, v: [f32; 4]) {
        *self = pn_base::vec2(v[0], v[1])
    }
}
impl ParamValue for [f32; 2] {
    fn get(&self) -> [f32; 4] {
        [self[0], self[1], 0.0, 0.0]
    }
    fn set(&mut self, v: [f32; 4]) {
        *self = [v[0], v[1]]
    }
}
impl ParamValue for [f32; 4] {
    fn get(&self) -> [f32; 4] {
        *self
    }
    fn set(&mut self, v: [f32; 4]) {
        *self = v
    }
}
impl ParamValue for String {
    fn get(&self) -> [f32; 4] {
        [0.0; 4]
    }
    fn set(&mut self, _v: [f32; 4]) {}
    fn text(&self) -> String {
        self.clone()
    }
    fn set_text(&mut self, s: &str) {
        *self = s.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversion() {
        let d = ParamDesc::vec2("position", "Position").soft(-100.0, 100.0).hard(-1000.0, 1000.0);
        let v = ParamVal::new([1.0, 2.0, 0.0, 0.0]);
        assert_eq!(convert_value(&d, &v, "10 20"), Ok([10.0, 20.0, 0.0, 0.0]));
        assert_eq!(convert_value(&d, &v, "5"), Ok([5.0, 5.0, 0.0, 0.0]));
        // Out of range is refused, never clamped (G-43).
        assert!(convert_value(&d, &v, "9999 −3").unwrap_err().contains("1000"));
        assert!(convert_value(&d, &v, "abc").is_err());
        let c = ParamDesc::color("c", "Color");
        assert_eq!(convert_value(&c, &ParamVal::new([0.0; 4]), "#ff0000"), Ok([1.0, 0.0, 0.0, 1.0]));
    }
    #[test]
    fn formats_and_origins() {
        let f = ParamDesc::float("volume", "Volume").range(-70.0, 12.0).unit("dB").scale(Scale::Fader);
        assert_eq!(f.text_of(&ParamVal::scalar(-12.34)), "−12.3 dB");
        assert_eq!(f.targets(), Steps::Decibel);
        assert_eq!(f.origin(), -70.0);
        let c = ParamDesc::float("contrast", "Contrast").range(0.0, 2.0).def(1.0);
        assert_eq!(c.origin(), 1.0);
        assert_eq!(ParamDesc::float("opacity", "Opacity").range(0.0, 100.0).def(100.0).origin(), 0.0);
        assert_eq!(c.nudge(), 0.01);
    }
}
