//! Text, and the options controls offer.
use super::*;
use crate::color::Color;
use crate::core::Sense;
use crate::render::Align;
use crate::text::{Elide, Font};
use crate::theme::*;
use pn_base::Rect;

/// One option of a segmented control, tab bar, dropdown, radio group or menu.
#[derive(Copy, Clone, Debug, Default)]
pub struct Choice<'a> {
    pub key: &'a str,
    pub text: &'a str,
    pub icon: &'a str,
    /// Why it cannot be chosen.
    pub reason: Option<&'a str>,
    /// Secondary text in dropdowns.
    pub sub: &'a str,
    /// What it does over time, 0..1 at even steps: drawn in its row, with a dot that runs it while it is looked at (`Ui::set_run`).
    pub curve: &'a [f32],
}
impl<'a> Choice<'a> {
    pub const fn new(key: &'a str, text: &'a str) -> Choice<'a> {
        Choice { key, text, icon: "", reason: None, sub: "", curve: &[] }
    }
    /// Icon only (the text names it in tooltips).
    pub const fn icon(self, icon: &'a str) -> Choice<'a> {
        Choice { icon, ..self }
    }
    pub const fn reason(self, reason: Option<&'a str>) -> Choice<'a> {
        Choice { reason, ..self }
    }
    pub const fn sub(self, sub: &'a str) -> Choice<'a> {
        Choice { sub, ..self }
    }
    pub const fn curve(self, curve: &'a [f32]) -> Choice<'a> {
        Choice { curve, ..self }
    }
    pub fn list(s: &[&'a str]) -> Vec<Choice<'a>> {
        s.iter().map(|s| Choice::from(*s)).collect()
    }
}
impl<'a> From<&'a str> for Choice<'a> {
    fn from(s: &'a str) -> Self {
        let c = Caption::from(s);
        Choice::new(c.key, c.text)
    }
}
impl From<crate::i18n::Tr> for Choice<'static> {
    fn from(t: crate::i18n::Tr) -> Self {
        Choice::new(t.key, t.text)
    }
}

// ------------------------------------------------------------------ text
/// One line (or wrapped block) of text in the flow.
pub struct Label<'a> {
    text: &'a str,
    font: Font,
    color: Option<Color>,
    align: Align,
    elide: Elide,
    lines: usize,
    h: f32,
    place: Place,
}
impl<'a> Label<'a> {
    pub fn new(text: &'a str) -> Self {
        Label { text, font: T11, color: None, align: Align::Left, elide: Elide::End, lines: 1, h: 0.0, place: Place::Auto }
    }
    pub fn font(mut self, f: Font) -> Self {
        self.font = f;
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    pub fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
    pub fn elide(mut self, e: Elide) -> Self {
        self.elide = e;
        self
    }
    /// Word wrap, at most `lines` lines (0 = unlimited).
    pub fn wrap(mut self, lines: usize) -> Self {
        self.lines = if lines == 0 { usize::MAX } else { lines };
        self
    }
    /// Row height (default: the font's line height).
    pub fn h(mut self, h: f32) -> Self {
        self.h = h;
        self
    }
    pub fn at(mut self, r: Rect) -> Self {
        self.place = Place::At(r);
        self
    }
    pub fn w(mut self, w: f32) -> Self {
        self.place = Place::W(w);
        self
    }
    pub fn fill(mut self) -> Self {
        self.place = Place::Fill;
        self
    }
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = ui.theme;
        let c = self.color.unwrap_or(t.text_2);
        let c = if ui.is_enabled() { c } else { t.text_4 };
        let lh = if self.h > 0.0 { self.h } else { self.font.lh };
        let r = if self.lines > 1 {
            let w = match self.place {
                Place::At(r) => r.w,
                Place::W(w) => w,
                _ => ui.avail().w,
            };
            let h = ui.draw.text.wrap_limited(self.text, self.font, w, if self.lines == usize::MAX { 0 } else { self.lines }).height;
            let r = match self.place {
                Place::At(r) => r,
                _ => ui.alloc(w, h),
            };
            ui.draw.text_wrapped(r, self.text, self.font, c, self.align, if self.lines == usize::MAX { 0 } else { self.lines });
            r
        } else {
            let w = ui.draw.text.width(self.text, self.font).ceil();
            let r = ui.place(self.place, w, lh);
            ui.draw.text_elided(r, self.text, self.font, c, self.align, self.elide);
            let o = Response::new(Id::NONE, r);
            if w > r.w + 0.5 && self.elide != Elide::None {
                // Truncated text always has its full text in a tooltip.
                let id = ui.make_id(self.text);
                let o = ui.interact(r, id, Sense::HOVER);
                ui.tooltip(&o, self.text, None, None);
                ui.node(id, self.text, r, Role::Text, self.text, |_| {});
                return o;
            }
            ui.node(Id::NONE, self.text, r, Role::Text, self.text, |_| {});
            return o;
        };
        ui.node(Id::NONE, self.text, r, Role::Text, self.text, |_| {});
        Response::new(Id::NONE, r)
    }
}
/// Several runs with different fonts and colors on one line.
#[derive(Default)]
pub struct Rich<'a> {
    runs: Vec<(&'a str, Font, Color)>,
    place: Place,
    h: f32,
}
impl<'a> Rich<'a> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn run(mut self, s: &'a str, f: Font, c: Color) -> Self {
        self.runs.push((s, f, c));
        self
    }
    pub fn at(mut self, r: Rect) -> Self {
        self.place = Place::At(r);
        self
    }
    pub fn h(mut self, h: f32) -> Self {
        self.h = h;
        self
    }
    pub fn show(self, ui: &mut Ui) -> Response {
        let w: f32 = self.runs.iter().map(|r| ui.draw.text.width(r.0, r.1)).sum::<f32>().ceil();
        let h = self.runs.iter().fold(self.h, |h, r| h.max(r.1.lh));
        let r = ui.place(self.place, w, h);
        let base = self.runs.iter().map(|x| x.1).max_by(|a, b| a.size.total_cmp(&b.size)).unwrap_or(T11);
        let y = ui.draw.baseline(r.cy(), base);
        let mut x = r.x;
        ui.draw.push_clip(r);
        for (s, f, c) in &self.runs {
            x += ui.draw.text(x, y, s, *f, *c);
        }
        ui.draw.pop_clip();
        let all: String = self.runs.iter().map(|r| r.0).collect();
        ui.node(Id::NONE, all.as_str(), r, Role::Text, &all, |_| {});
        Response::new(Id::NONE, r)
    }
}
impl Ui {
    /// Secondary text in the flow.
    pub fn label(&mut self, s: &str) -> Response {
        Label::new(s).show(self)
    }
    /// Section rule.
    pub fn separator(&mut self) {
        let r = self.alloc_fill(1.0);
        let c = self.surface().line;
        self.draw.hline(r.x, r.y, r.w, c);
    }
}
