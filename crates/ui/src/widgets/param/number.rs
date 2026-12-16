//! Number field (C-08): scrub, a click or Enter to type, a double-click puts the value back (G-31).
use super::super::typed::Typed;
use super::super::*;
use super::desc::*;
use crate::color::Color;
use crate::core::grammar::{self, Steps};
use crate::core::value::{DragSpec, parse_number, quantize};
use crate::core::{Cursor, EditPhase, Key, Scale, Sense};
use crate::i18n::tr;
use crate::render::{Align, BoxStyle};
use crate::text::Font;
use crate::theme::*;
use pn_base::{Rect, rect};

/// Configuration of one number or editor inside a parameter.
#[derive(Copy, Clone)]
pub(crate) struct NumCfg<'a> {
    pub d: &'a ParamDesc<'a>,
    pub def: f32,
    pub font: Font,
    pub align: Align,
    pub prefix: &'a str,
    pub mixed: bool,
    pub lo: f32,
    pub hi: f32,
    pub key: KeyState,
    pub source: Source<'a>,
    pub off: bool,
    pub underline: Option<Color>,
    /// Box is always visible (toolbars, pickers).
    pub boxed: bool,
    /// Space at the sides.
    pub pad: f32,
    /// Without the unit (it is in the tooltip).
    pub bare: bool,
    /// Width of the column of units (0 = the unit follows the digits).
    pub unit_col: f32,
    /// The word for an automatic value stands beside the number, not in the place of its unit.
    pub word: bool,
    /// On the fill of the subject: quiet text is one level brighter.
    pub lit: bool,
    /// Automatic: the result, if it is known.
    pub auto: Option<Option<f32>>,
    /// The number, where its value holds too little of it.
    pub exact: Option<f64>,
    /// Decimals that are kept although the ends of the range do not fit with them; a value that does not fit yields its leading zero first.
    pub least: u8,
    /// What is typed may name another parameter (`=@clip:12.opacity`): whoever shows it hands that on.
    pub names: bool,
}
/// A number as it was given.
pub(crate) fn digits(x: f64) -> String {
    crate::num!("{x}").replace('-', "\u{2212}")
}
/// "-0.02" → "-.02".
pub(crate) fn without_zero(s: &str) -> String {
    let (sign, rest) = match s.strip_prefix(['\u{2212}', '-', '+']) {
        Some(r) => (&s[..s.len() - r.len()], r),
        None => ("", s),
    };
    match rest.strip_prefix('0') {
        Some(r) if r.starts_with(['.', ',']) => format!("{sign}{r}"),
        _ => s.to_string(),
    }
}
impl Ui {
    /// Text of a resting number in `space`: as many decimals as the ends of its range allow, not less than `least`; then the leading zero goes,
    /// then decimals of this value alone.
    fn rest_text(&mut self, fmt: crate::core::NumFmt, least: u8, font: Font, range: (f32, f32), x: f32, space: f32) -> String {
        let mut f = fmt;
        while f.decimals > least && [range.0, range.1].iter().any(|e| self.draw.text.width(&f.number(*e), font) > space) {
            f.decimals -= 1;
        }
        let mut num = f.number(x);
        if least > 0 && self.draw.text.width(&num, font) > space {
            num = without_zero(&num);
        }
        while f.decimals > 0 && self.draw.text.width(&num, font) > space {
            f.decimals -= 1;
            num = f.number(x);
        }
        num
    }
}
/// Area of a number that reacts to the pointer.
pub(crate) fn number_hit(r: Rect) -> Rect {
    r.inset2(0.0, ((r.h - 20.0) * 0.5).min(0.0))
}
impl<'a> NumCfg<'a> {
    pub fn new(d: &'a ParamDesc<'a>) -> Self {
        NumCfg {
            d,
            def: d.def[0],
            font: N11,
            align: Align::Right,
            prefix: "",
            mixed: false,
            lo: 0.0,
            hi: 0.0,
            key: KeyState::None,
            source: Source::Own,
            off: false,
            underline: None,
            boxed: false,
            exact: None,
            pad: 6.0,
            bare: false,
            unit_col: 0.0,
            word: false,
            lit: false,
            auto: None,
            least: 0,
            names: false,
        }
    }
    pub fn of(d: &'a ParamDesc<'a>, v: &ParamVal<'a>) -> Self {
        let auto = d.is_auto(v).then_some(v.result.map(|r| r[0]));
        NumCfg { mixed: v.mixed, lo: v.lo, hi: v.hi, key: v.key, source: v.source, off: v.off, auto, exact: v.exact, ..NumCfg::new(d) }
    }
    /// What is stored for a value: rounded to one more decimal than shown at least three.
    pub fn store(&self, x: f32) -> f32 {
        if self.d.kind == ParamKind::Int { x.round() } else { quantize(x, self.d.fmt().decimals.max(3)) }
    }
    /// How far (down, up, in slider units) the leading value of several may travel beyond its own range until the last one is at its limit.
    fn slack(&self, u: f32) -> (f32, f32) {
        let unit = |x: f32| self.d.scale.to_unit(x, self.d.smin, self.d.smax);
        ((unit(self.hi) - u).max(0.0), (u - unit(self.lo)).max(0.0))
    }
    pub fn at_limit(&self, v: f32) -> bool {
        self.d.kind.numeric()
            && !self.mixed
            && (v <= self.d.min || v >= self.d.max)
            && v != self.def
            && self.d.min > f32::MIN
            && self.d.max < f32::MAX
            && self.d.kind != ParamKind::Angle
    }
    /// Landing of stepped drags in unit space, and the drag speed that leaves room between targets.
    pub fn stepping(&self, per_pt: f32) -> (impl Fn(f32) -> f32 + 'a, f32) {
        let (d, steps) = (self.d, self.d.targets());
        let (lo, hi, scale) = (d.smin, d.smax, d.scale);
        let land = move |u: f32| scale.to_unit(steps.land(scale.from_unit(u, lo, hi)), lo, hi);
        let step_u = match steps {
            Steps::Frequency => 1.0 / 30.0,
            s => s.size() / (hi - lo).abs().max(1e-6),
        };
        let speed = (step_u / (grammar::STEP_TRAVEL * per_pt)).clamp(1.0, grammar::STEPPED);
        (land, speed)
    }
}
/// Result of one pass of a number or editor.
#[derive(Copy, Clone, Debug)]
pub(crate) struct NumOut {
    pub v: f32,
    pub phase: Option<EditPhase>,
    /// Dragged (not typed): with mixed values the amount is added to every object.
    pub relative: bool,
    pub resp: Response,
    /// The gesture began on values that differ: it adds an amount until it ends, also when they have become the same.
    pub spread: bool,
    /// Typed expression that should stay alive.
    pub expr: bool,
    /// Typed number of which 24 bits hold too little.
    pub exact: Option<f64>,
    /// Double-clicked: its value goes back (G-31). The field that the first click opened is closed again and nothing of it is taken.
    pub back: bool,
}
impl NumOut {
    pub fn new(v: f32, resp: Response) -> Self {
        NumOut { v, phase: None, relative: false, resp, spread: false, expr: false, exact: None, back: false }
    }
}
#[derive(Default)]
pub(crate) struct NumState {
    t: Typed,
    /// Value when it was opened.
    start: f32,
    /// Opened by a click on the resting number, and nothing done in it since: the second click of that double-click puts the value back.
    clicked: bool,
}

impl Ui {
    /// Values that differ, as they were when the gesture began: the room the leading one has beyond its own range.
    pub(crate) fn spread(&mut self, o: &Response, c: &NumCfg, u: f32) -> Option<(f32, f32)> {
        let key = o.id.child("spread");
        if self.value_dragging(o) {
            return *self.state::<Option<(f32, f32)>>(key);
        }
        let s = c.mixed.then(|| c.slack(u));
        if s.is_some() || o.drag_started {
            *self.state::<Option<(f32, f32)>>(key) = s;
        }
        s
    }
    /// Open a number for typing.
    pub(crate) fn open_number(&mut self, id: Id) {
        let s = self.state::<NumState>(id);
        (s.t.live, s.clicked) = (false, false);
        self.set_focus(id, false);
    }
    /// … by a click on it: if that is the first of a double-click, the second puts the value back (G-31).
    pub(crate) fn open_number_clicked(&mut self, id: Id) {
        self.open_number(id);
        self.state::<NumState>(id).clicked = true;
    }
    /// Text of the expression typed into a number (after `NumOut::expr`).
    pub(crate) fn number_text(&mut self, id: Id) -> String {
        self.state::<NumState>(id).t.text.clone()
    }
    pub(crate) fn number(&mut self, id: Id, r: Rect, v: f32, c: &NumCfg) -> NumOut {
        let t = self.theme;
        let r = self.draw.snap_rect(r);
        let mut inner = r.inset2(c.pad, 0.0);
        let mut prefix = None;
        if !c.prefix.is_empty() {
            let w = self.draw.text.width(c.prefix, T10).ceil();
            prefix = Some(inner.cut_l(w));
            inner.cut_l(4.0);
        }
        let live = self.is_editing(id) || self.typed_wanted(id) || self.state_ref::<NumState>(id).is_some_and(|s| s.t.live);
        let mut st = if live { self.remove_state::<NumState>(id).unwrap_or_default() } else { NumState::default() };
        let out = if live && self.typed_open(id, &mut st.t) {
            self.number_typing(id, r, inner, v, c, &mut st)
        } else {
            self.number_resting(id, r, inner, v, c)
        };
        if live {
            self.typed_end(id, r, c.d.name, &mut st.t);
            st.clicked &= st.t.live;
            *self.state::<NumState>(id) = st;
        }
        // Above the box.
        if let Some(p) = prefix {
            let ink = match (self.is_enabled() && !c.off, c.lit) {
                (false, _) => t.text_4,
                (_, true) => t.text_2,
                _ => t.text_3,
            };
            self.draw.text_in(p, c.prefix, T10, ink, Align::Left);
        }
        out
    }
    fn number_typing(&mut self, id: Id, r: Rect, inner: Rect, v: f32, c: &NumCfg, st: &mut NumState) -> NumOut {
        let t = self.theme;
        let fmt = c.d.fmt();
        let (lo, hi) = (c.d.min, c.d.max);
        let mut out = NumOut::new(v, Response::new(id, r));
        let shown = c.exact.map_or_else(|| fmt.number(v), digits);
        if !st.t.live {
            st.t.begin(match c.source {
                _ if c.mixed || c.auto.is_some() => String::new(),
                Source::Expr(e) => e.to_string(),
                _ => shown.clone(),
            });
            st.start = v;
        }
        // Arrow keys step while typing: the last decimal by 10, ⇧ by 1, ⌘ by 100.
        if let Some(k) = self.input.peek_key().filter(|k| matches!(k.key, Key::Up | Key::Down)) {
            self.input.take(k.mods, k.key);
            let m = if k.mods.cmd() {
                10.0
            } else if k.mods.shift() {
                0.1
            } else {
                1.0
            };
            let s = if c.d.kind == ParamKind::Int { f32::max(1.0, m) } else { c.d.nudge() * m };
            let base = parse_number(&st.t.text, v as f64, fmt.unit).map_or(v, |x| x as f32);
            let n = c.store((base + if k.key == Key::Up { s } else { -s }).clamp(lo, hi));
            st.t.text = fmt.number(n);
            out.v = n;
            out.phase = Some(EditPhase::Once);
            self.m.nudged = self.pass_no();
            self.relayout();
        }
        let o = EditOpts {
            font: c.font,
            color: t.text_1,
            align: if c.align == Align::Center { Align::Center } else { Align::Left },
            select_all: true,
            whole: true,
            ..Default::default()
        };
        let (resp, e) = self.typed_box(id, r, inner, &mut st.t, &o);
        out.resp = resp;
        // what is done in it before a second click makes that one a double-click in an open number, which selects all of it
        if e.changed || e.commit || e.cancel || out.phase.is_some() || resp.pressed && resp.clicks != 2 || resp.released && !resp.double_clicked {
            st.clicked = false;
        }
        if st.clicked && resp.double_clicked {
            // the first click of a double-click opened it: it is no typing, the value goes back (G-31)
            (st.t, st.clicked) = (Typed::default(), false);
            self.close_field(id);
            self.relayout();
            out.back = true;
            return out;
        }
        let text = st.t.text.trim().to_string();
        if e.cancel {
            if out.v != st.start {
                out.v = st.start;
                out.phase = Some(EditPhase::Once);
            }
            return out;
        }
        if e.commit && text.is_empty() && c.d.empties && !c.mixed {
            // nothing: it has none any more, which is what it is put back to
            out.back = true;
            return out;
        }
        if !e.commit || text.is_empty() || (text == shown && !c.mixed && c.source == Source::Own) {
            // Nothing typed.
            return out;
        }
        let expr = text.strip_prefix(['=', '＝']);
        let why = match parse_number(expr.unwrap_or(&text), v as f64, fmt.unit) {
            // it names something (`=@clip:12.opacity`): the application says what it cannot read
            None if c.names && expr.is_some_and(|e| e.contains(|c: char| c == '@' || c.is_ascii_alphabetic())) => {
                out.expr = true;
                st.t.text = text;
                None
            }
            None => Some(tr("ui.not_a_number").text),
            // −∞ dB is the bottom of a fader.
            Some(f64::NEG_INFINITY) if c.d.scale == Scale::Fader => {
                out.v = lo;
                out.phase = Some(EditPhase::Once);
                None
            }
            Some(x) if !(x as f32).is_finite() => Some(tr("ui.not_a_number").text),
            Some(x) if (x as f32) < lo || (x as f32) > hi => Some(""),
            Some(_) if expr.is_some() => {
                out.expr = true;
                st.t.text = text;
                None
            }
            // (a range beyond what 24 bits hold: the digits count)
            Some(x) if hi.max(-lo) > (1 << 24) as f32 && x as f32 as f64 != x => {
                out.v = x as f32;
                out.exact = Some(x);
                out.phase = Some(EditPhase::Once);
                None
            }
            Some(x) => {
                let n = c.store(x as f32);
                if n != v || c.exact.is_some() || c.mixed || c.auto.is_some() || c.source != Source::Own {
                    out.v = n;
                    out.phase = Some(EditPhase::Once);
                }
                None
            }
        };
        // Refused with the allowed range, never silently clamped.
        if let Some(why) = why {
            let range = c.d.range_text().map(|r| allowed(&r));
            let parts: Vec<&str> = [Some(why).filter(|w| !w.is_empty()), range.as_deref()].into_iter().flatten().collect();
            let why = parts.join(" · ");
            self.typed_refuse(id, &mut st.t, &e, why);
        }
        out
    }
    fn number_resting(&mut self, id: Id, r: Rect, inner: Rect, v: f32, c: &NumCfg) -> NumOut {
        let t = self.theme;
        let fmt = c.d.fmt();
        let (lo, hi) = (c.d.min, c.d.max);
        let (smin, smax, scale) = (c.d.smin, c.d.smax, c.d.scale);
        let int = c.d.kind == ParamKind::Int;
        // Low numbers react one point further out (2.18).
        let mut o = self.interact(number_hit(r), id, Sense::CLICK | Sense::DRAG | Sense::FIELD).cursor(self, Cursor::ResizeH);
        o.rect = r;
        let mut out = NumOut::new(v, o);
        let u = scale.to_unit(v, smin, smax);
        // Integers accumulate sub-steps of their own: 8 pt per step.
        let key = id.child("acc");
        let per_pt = if int { 1.0 / (8.0 * (smax - smin).max(1.0)) } else { 1.0 / grammar::SCRUB_RANGE };
        // … and of several values the one that leads may be at its limit while the others go on
        let spread = self.spread(&o, c, u);
        let own = int || spread.is_some();
        let base = if own && self.value_dragging(&o) { *self.state::<f32>(key) } else { u };
        let slack = spread.unwrap_or_default();
        let wide = scale == Scale::Linear;
        let (land, step_speed) = c.stepping(per_pt);
        // several values: an amount is dragged, each object stops at its own limit
        let (lo, hi) = if c.mixed { (lo - (hi - lo), hi + (hi - lo)) } else { (lo, hi) };
        let spec = DragSpec {
            per_pt,
            vertical: false,
            lo: if wide { scale.to_unit(lo.max(-1e9), smin, smax) } else { 0.0 } - slack.0,
            hi: if wide { scale.to_unit(hi.min(1e9), smin, smax) } else { 1.0 } + slack.1,
            capture: true,
            land: &land,
            step_speed,
        };
        if self.is_enabled() {
            if let Some((nu, phase)) = self.unit_drag(&o, base, &spec) {
                if own {
                    *self.state::<f32>(key) = nu;
                }
                // of several objects each stops at its own limit; the amount is what counts
                let x = scale.from_unit(nu, smin, smax);
                let n = c.store(if spread.is_some() { x } else { x.clamp(lo, hi) });
                out.relative = true;
                out.spread = spread.is_some();
                if n != v || phase.finishes() || phase == EditPhase::Begin {
                    out.v = n;
                    out.phase = Some(phase);
                }
            }
        }
        // Look.
        let (hair, sf) = (self.draw.hair(), self.surface());
        let scrub = self.value_dragging(&o);
        if scrub || o.hovered && !o.unavailable {
            self.draw.boxed(r, &BoxStyle::new(sf.well).radius(R3).border(hair, sf.line));
        } else if c.boxed {
            self.draw.boxed(r, &BoxStyle::new(if o.unavailable { sf.off } else { sf.well }).radius(R3).border(hair, sf.line));
        }
        let shown = out.v;
        let ink = if o.unavailable || c.off {
            t.text_4
        } else if scrub {
            t.accent
        } else if c.mixed {
            t.text_2
        } else if c.at_limit(shown) {
            t.warn
        } else if matches!(c.source, Source::Link(_) | Source::Expr(_) | Source::Driven) {
            t.info
        } else if shown != c.def && c.source != Source::Auto {
            t.text_1
        } else {
            t.text_2
        };
        let silent = scale == Scale::Fader && shown <= lo && lo <= crate::core::value::FADER_MIN;
        // what the application decided stands there with the word, never as zero
        let auto = c.auto.filter(|_| !scrub);
        let (shown, known) = match auto {
            Some(r) => (r.unwrap_or(shown), r.is_some()),
            None => (shown, true),
        };
        let num = if c.mixed && !scrub {
            "—".to_string()
        } else if !known {
            tr("ui.auto").text.to_string()
        } else {
            fmt.number(if silent { f32::NEG_INFINITY } else { shown })
        };
        // Unit, or the state that takes its place.
        let unit = if c.off {
            tr("ui.off").text
        } else if (c.source == Source::Auto || auto.is_some() && known) && !c.word {
            tr("ui.auto").text
        } else if c.mixed || c.bare || !known {
            ""
        } else {
            fmt.unit
        };
        let mut num = num;
        // Decimals that do not fit are left out while the number rests; the whole value stands in the tooltip and when typing. The widest
        // value of the range decides, so that a number does not change its form while it moves.
        let space = r.w - 3.0 - (inner.x - r.x - c.pad) + 0.5;
        if !c.mixed && !silent && known {
            num = self.rest_text(fmt, c.least, c.font, (smin, smax), shown, space);
            // (all of its digits, where they have room)
            if let Some(x) = c.exact.filter(|_| out.v == v && auto.is_none()).map(digits) {
                if self.draw.text.width(&x, c.font) <= space {
                    num = x
                }
            }
        }
        let nw = self.draw.text.width(&num, c.font);
        let uw = if unit.is_empty() { 0.0 } else { self.draw.text.width(unit, T10) + 3.0 };
        let by = self.draw.baseline(r.cy(), c.font);
        // Digits may use the padding before they give up.
        let room = rect(inner.x - c.pad + 1.0, inner.y, r.r() - 2.0 - (inner.x - c.pad), inner.h);
        if nw > room.w + 0.5 {
            self.draw.text_in(inner, "#", c.font, t.err, c.align);
        } else {
            // Units yield before digits do.
            let fits = nw + uw <= inner.w + 6.0;
            // Digits end where the digits of the other rows end.
            let col =
                if c.unit_col > 0.0 && known && c.align == Align::Right && nw + c.unit_col <= inner.w + 6.0 { c.unit_col } else { 0.0 };
            let total = if col > 0.0 {
                nw + col
            } else if fits {
                nw + uw
            } else {
                nw
            };
            let at = if total > inner.w { room } else { inner };
            let x = match c.align {
                Align::Right => at.r() - total,
                Align::Center => at.cx() - total * 0.5,
                Align::Left => at.x,
            };
            let x = self.draw.snap(x);
            self.draw.text(x, by, &num, c.font, ink);
            if uw > 0.0 && fits {
                let quiet = if c.lit { t.text_2 } else { t.text_3 };
                self.draw.unit(x + nw + 3.0, by, unit, c.font, T10, if o.unavailable || c.off { t.text_4 } else { quiet });
            }
        }
        if c.key == KeyState::On && !o.unavailable {
            self.draw.rect(rect(r.x + 2.0, r.b() - 1.0, r.w - 4.0, 1.0), t.accent);
        } else if let Some(u) = c.underline {
            self.draw.rect(rect(r.x + 2.0, r.b() - 1.0, r.w - 4.0, 1.0), u);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_resting_number_keeps_its_decimals() {
        let mut h = crate::core::Headless::new(400.0, 200.0, 2.0);
        let mut seen = vec![];
        h.step(0.0, &mut |ui| {
            let f = |n| crate::core::NumFmt { decimals: n, unit: "", signed: false };
            // a wheel at 1280: cells of 31 pt, of which 28 are free
            let mut wheel = |x, space| ui.rest_text(f(2), 2, N10, (-0.5, 0.5), x, space);
            seen = vec![wheel(0.03, 28.5), wheel(-0.02, 28.5), wheel(-0.02, 24.0), wheel(0.0, 20.0)];
            // a strip: one decimal beside its neighbours, less only where the value itself is too long
            let mut strip = |x| ui.rest_text(f(1), 1, N11, (-100.0, 100.0), x, 37.0);
            seen.extend([strip(0.0), strip(-12.5), strip(-100.0)]);
            // no promise: the range decides as before
            seen.push(ui.rest_text(f(1), 0, N11, (-100.0, 100.0), 0.0, 37.0));
        });
        assert_eq!(seen[0], "0.03");
        assert!(["\u{2212}0.02", "\u{2212}.02"].contains(&seen[1].as_str()), "{seen:?}");
        assert_eq!((seen[2].as_str(), seen[3].as_str()), ("\u{2212}.02", ".00"), "{seen:?}");
        assert_eq!((seen[4].as_str(), seen[5].as_str(), seen[6].as_str(), seen[7].as_str()), ("0.0", "\u{2212}12.5", "\u{2212}100", "0"), "{seen:?}");
        assert_eq!((without_zero("10.5"), without_zero("0"), without_zero("-0.5")), ("10.5".into(), "0".into(), "-.5".to_string()));
    }
    /// A press somewhere else takes over what was typed, for the parameter it was typed for and no other.
    #[test]
    fn what_is_typed_ends_with_a_press_elsewhere() {
        for other in [false, true] {
            let mut h = crate::core::Headless::new(400.0, 200.0, 1.0);
            let d = ParamDesc::new("x", "X", ParamKind::Float).range(0.0, 10.0);
            let (mut set, mut addr, mut pressed) = (vec![], "clip:1.x", false);
            let mut f = |ui: &mut Ui| {
                // the list of objects is drawn first: the press there chooses another one in the same pass
                let id = ui.make_id("list");
                let o = ui.interact(rect(0.0, 100.0, 400.0, 100.0), id, crate::core::Sense::CLICK);
                if o.pressed {
                    pressed = true;
                    if other {
                        addr = "clip:2.x";
                    }
                }
                let v = ParamVal { addr, ..ParamVal::scalar(1.0) };
                for a in ui.param_at(rect(0.0, 0.0, 300.0, 24.0), &d, &v, ParamLook::Inline) {
                    if let ParamAct::Set { v, .. } = a {
                        set.push((addr, v[0]));
                    }
                }
            };
            h.run("wait 0.1\nclick x/value\nkey cmd+a\ntype 4\ndown 50 150\nup 50 150\nwait 0.1", &mut f).unwrap();
            assert!(pressed);
            // … before the press means anything
            assert_eq!(set, [("clip:1.x", 4.0)], "{other}");
        }
    }
    /// A click types a number; a double-click puts it back in one act, as the control beside it does, and nothing is typed (G-31); of several numbers
    /// the one that is double-clicked. A double-click in a number that was open before selects all of what is typed (G-43).
    #[test]
    fn a_double_click_puts_a_number_back() {
        let one = ParamDesc::new("x", "X", ParamKind::Float).range(0.0, 10.0).def(2.0);
        let two = ParamDesc::vec2("x", "X").range(0.0, 10.0).def4([1.0, 2.0, 0.0, 0.0]);
        let run = |d: &ParamDesc, script: &str| {
            let mut h = crate::core::Headless::new(400.0, 200.0, 1.0);
            let mut acts = vec![];
            let mut f = |ui: &mut Ui| {
                let v = ParamVal { addr: "clip:1.x", ..ParamVal::new([5.0, 6.0, 0.0, 0.0]) };
                acts.extend(ui.param_at(rect(0.0, 0.0, 300.0, 24.0), d, &v, ParamLook::Row));
            };
            h.run(script, &mut f).unwrap();
            drop(f);
            (acts, h.ui.editing_text())
        };
        assert_eq!(run(&one, "wait 0.1\ndblclick x/value\nwait 0.1"), (vec![ParamAct::Reset], false));
        assert_eq!(run(&one, "wait 0.1\nclick x/value\nwait 0.1"), (vec![], true));
        let set = |v: [f32; 4], comps| ParamAct::Set { v, comps, delta: None, phase: EditPhase::Once };
        assert_eq!(run(&two, "wait 0.1\ndblclick x/Y\nwait 0.1"), (vec![set([5.0, 2.0, 0.0, 0.0], 2)], false));
        // open before: the double-click selects what is typed, and the next key replaces it
        for open in ["click x/value\nwait 1", "key enter", "click x/value\ntype 3"] {
            let (acts, typing) = run(&one, &format!("wait 0.1\nclick x\n{open}\ndblclick x/value\ntype 4\nkey enter\nwait 0.1"));
            assert_eq!((acts.last(), typing), (Some(&set([4.0, 6.0, 0.0, 0.0], 1)), false), "{open}: {acts:?}");
            assert!(!acts.contains(&ParamAct::Reset), "{open}: {acts:?}");
        }
    }
}
