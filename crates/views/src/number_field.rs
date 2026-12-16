//! A number that is no parameter of an object: the long side of exported photos, the frames of a chase, what a tape runs before it is recorded, the key of
//! a sound. It is the one number field of the window (C-08, G-43): a click types it, with its unit, sums and `+=`, a drag scrubs it, a double-click puts it
//! back (G-31), and what is out of its range is refused with that range, never brought into it without a word (E-3). A text field that reads a number out of
//! its text does none of that: there is none in the window (`mend74_numbers` holds every text field to a list of what it takes).
use pn_base::rect;
use pn_ui::prelude::*;

/// What was done to it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Set {
    /// The number that it has now; None: none (`Number::none`), as before one was typed.
    pub v: Option<f64>,
    /// The hand is done with it (it was typed, let go, put back): what runs a command waits for that.
    pub done: bool,
}
#[derive(Copy, Clone, Debug)]
pub struct Number<'a> {
    key: &'a str,
    /// What it is called: it stands beside it already, and is told, not drawn again.
    name: &'a str,
    range: (f64, f64),
    /// What a drag goes through.
    soft: (f64, f64),
    usual: Option<f64>,
    decimals: u8,
    unit: &'a str,
    slider: bool,
}
impl<'a> Number<'a> {
    /// A whole number.
    pub fn new(key: &'a str, name: &'a str, range: (f64, f64)) -> Self {
        Number { key, name, range, soft: range, usual: None, decimals: 0, unit: "", slider: false }
    }
    /// The range that a command has for an argument: what the field refuses is what the command refuses.
    pub fn of(key: &'a str, name: &'a str, tool: &str, arg: &str) -> Self {
        Self::new(key, name, pn_commands::number_range(tool, arg).unwrap_or((-1e9, 1e9)))
    }
    pub fn soft(self, lo: f64, hi: f64) -> Self {
        Number { soft: (lo, hi), ..self }
    }
    /// What it is without anybody's word, and what it is put back to. Without: it may have none, shown as `—`; emptied, it has none again.
    pub fn usual(self, v: f64) -> Self {
        Number { usual: Some(v), ..self }
    }
    pub fn decimals(self, n: u8) -> Self {
        Number { decimals: n, ..self }
    }
    pub fn unit(self, unit: &'a str) -> Self {
        Number { unit, ..self }
    }
    /// With a slider beside it, where there is room.
    pub fn slider(self) -> Self {
        Number { slider: true, ..self }
    }
    pub fn show(&self, ui: &mut Ui, r: Rect, now: Option<f64>) -> Option<Set> {
        let r = if self.slider { r } else { rect(r.x, r.y, r.w.min(96.0), r.h) };
        let (lo, hi) = self.range;
        let kind = if self.decimals == 0 { ParamKind::Int } else { ParamKind::Float };
        let d = ParamDesc::new(self.key, self.name, kind).hard(lo as f32, hi as f32).soft(self.soft.0 as f32, self.soft.1 as f32).decimals(self.decimals).unit(self.unit).beside().empties(self.usual.is_none());
        // (one that may have none is put back from any number that it can have, the least too)
        let d = d.def(self.usual.unwrap_or(lo - 1.0) as f32);
        let at = now.or(self.usual).unwrap_or(self.soft.0.max(lo));
        // (a number that 24 bits do not hold is shown with its own digits)
        let exact = now.filter(|x| *x as f32 as f64 != *x && self.decimals > 0);
        let v = ParamVal { mixed: now.is_none(), lo: at as f32, hi: at as f32, exact, ..ParamVal::scalar(at as f32) };
        // what it was before a drag, for an Esc in the middle of it
        let was = ui.id_of(self.key).child("was");
        let tens = 10f64.powi(self.decimals as i32);
        let near = |x: f64| (x * tens).round() / tens;
        let mut out = None;
        for a in ui.param_at(r, &d, &v, ParamLook::Inline) {
            out = Some(match a {
                ParamAct::Set { v, phase, .. } => {
                    if phase == EditPhase::Begin {
                        *ui.state::<Option<f64>>(was) = now
                    }
                    let to = if phase == EditPhase::Cancel { *ui.state::<Option<f64>>(was) } else { Some(near(v[0] as f64).clamp(lo, hi)) };
                    Set { v: to, done: phase.finishes() }
                }
                ParamAct::Exact(x) => Set { v: Some(x), done: true },
                ParamAct::Reset => Set { v: self.usual, done: true },
                // ("=1920/2": worked out, for it has no formula that stays)
                ParamAct::Expr(t) => match pn_ui::core::value::parse_number(&t, at, self.unit).filter(|x| (lo..=hi).contains(x)) {
                    Some(x) => Set { v: Some(near(x)), done: true },
                    None => continue,
                },
                _ => continue,
            });
            ui.relayout();
        }
        out
    }
}
