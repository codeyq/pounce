//! Bars (C-28): one vector parameter as a group of vertical bars, one per component, each with its number.
use super::param::{NumCfg, NumOut, emit};
use super::*;
use crate::color::Color;
use crate::core::value::{DragSpec, quantize};
use crate::core::{RectExt, Scale, Sense, grammar};
use crate::render::{Align, BoxStyle};
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

/// One bar: component, letter, color.
pub type Bar<'a> = (usize, &'a str, Color);
/// Bar editor of a vector parameter.
#[derive(Copy, Clone)]
pub struct BarGroup<'a> {
    d: &'a ParamDesc<'a>,
    bars: &'a [Bar<'a>],
    neutral: f32,
    per_pt: f32,
    range: (f32, f32),
    mark: Option<f32>,
}
/// Decimals with which all numbers of a group, and the ends of their range, fit their cells.
fn common_decimals(ui: &mut Ui, d: &ParamDesc, vals: &[f32], most: u8, cell: f32) -> u8 {
    let mut n = most;
    while n > 1 {
        let f = crate::core::NumFmt { decimals: n, unit: "", signed: false };
        // with a sign, also where there is none: groups beside each other have one form
        let wide = vals.iter().chain([&d.smin, &d.smax, &-1.0]).map(|x| ui.draw.text.width(&f.number(*x), N10)).fold(0f32, f32::max);
        if wide <= cell - 3.0 {
            break;
        }
        n -= 1;
    }
    n
}
impl<'a> BarGroup<'a> {
    /// `neutral`: where the fill starts; `per_pt`: value of one point of vertical travel.
    pub fn new(d: &'a ParamDesc<'a>, bars: &'a [Bar<'a>], neutral: f32, per_pt: f32) -> Self {
        BarGroup { d, bars, neutral, per_pt, range: (d.smin, d.smax), mark: None }
    }
    /// Values at the bottom and top of the bars.
    pub fn range(mut self, lo: f32, hi: f32) -> Self {
        self.range = (lo, hi);
        self
    }
    /// A second line across the bars (identity of a mixer).
    pub fn mark(mut self, v: f32) -> Self {
        self.mark = Some(v);
        self
    }
    pub const BAR: f32 = 14.0;
    /// Width with the standard gap of 6.
    pub fn width(&self) -> f32 {
        self.bars.len() as f32 * 20.0 - 6.0
    }
    pub fn show(&self, ui: &mut Ui, r: Rect, v: &ParamVal) -> Vec<ParamAct> {
        let d = *self.d;
        ui.param_frame(r, &d, v, |ui, c| self.body(ui, r, &d, v, c))
    }
    fn body(&self, ui: &mut Ui, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let t = ui.theme;
        let mut cell = r;
        let head = cell.cut_t(18.0);
        cell.cut_t(4.0);
        ui.modified_dot(rect(head.x, head.y - 1.0, 14.0, 20.0), d, v, &mut c.acts);
        let name = head.inset2(16.0, 0.0);
        let lid = ui.id_of("label");
        let lo = ui.interact(name, lid, Sense::CLICK | Sense::DRAG);
        c.take_name(ui, &lo);
        ui.param_tip(&lo, d, v);
        let dim = !ui.is_enabled() || v.off;
        let ink = if dim {
            t.text_4
        } else if v.key != KeyState::None {
            t.accent
        } else if c.subject || d.is_modified(v) {
            t.text_1
        } else {
            t.text_2
        };
        let drawn = ui.draw.text_in(name, d.name, T11.weight(500), ink, Align::Center);
        if c.subject {
            ui.draw.slit(vec2(drawn.x - 6.0, head.cy()), 2.5, 12.0, t.accent, None);
        }
        if v.off {
            ui.draw.hline(drawn.x, drawn.cy(), drawn.w, ink);
        }
        if d.animatable {
            ui.key_cluster(head.right_strip(14.0), v, true, &mut c.acts);
        }
        let read = cell.cut_b(18.0);
        cell.cut_b(4.0);
        let n = self.bars.len();
        let cols = read.cols_n(n, 4.0);
        // bars stand over their numbers; narrow cells keep the spacing of C-28
        let wide = cols[0].w >= Self::BAR + 6.0;
        let total = self.width();
        // one form for the numbers of a group
        let most = if cols.iter().all(|c| c.w >= 36.0) { 3 } else { 2 };
        let room = cols.iter().map(|c| c.w).fold(f32::MAX, f32::min);
        let vals: Vec<f32> = self.bars.iter().map(|b| v.v[b.0]).collect();
        let decimals = common_decimals(ui, d, &vals, most, room);
        for (i, (comp, key, col)) in self.bars.iter().enumerate() {
            let x = if wide { cols[i].cx() - Self::BAR * 0.5 } else { cell.cx() - total * 0.5 + i as f32 * 20.0 };
            let b = ui.draw.snap_rect(rect(x, cell.y, Self::BAR, cell.h));
            self.bar(ui, b, d, v, c, *comp, key, *col, dim);
            let nd = ParamDesc {
                kind: ParamKind::Float,
                decimals: Some(decimals),
                name: key,
                unit: "",
                scale: Scale::Linear,
                ..*d
            };
            let id = ui.id_of(*key);
            if i == 0 {
                c.num = id;
            }
            let def = d.def[*comp];
            let under = if (v.v[*comp] - def).abs() > 1e-5 { *col } else { t.line_firm };
            let cfg = NumCfg { def, font: N10, align: Align::Center, underline: Some(under), ..NumCfg::of(&nd, v) };
            let o = ui.number(id, cols[i], v.v[*comp], &NumCfg { key: KeyState::None, ..cfg });
            c.take_number(ui, &o, id, *comp);
            let label = format!("{} {key}", d.name);
            let val = nd.fmt().number(o.v);
            ui.node(id, *key, cols[i], Role::Number, &label, |x| {
                x.value(val);
                x.addr = format!("{}[{comp}]", v.addr);
                x.reset = true;
                x.min_hit = 18.0;
            });
            ui.emit_number(&mut c.acts, d, v, &o, id, *comp);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn bar(&self, ui: &mut Ui, b: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx, comp: usize, key: &str, col: Color, dim: bool) {
        let t = ui.theme;
        let id = ui.id_of(("bar", key));
        let o = ui.interact(b.inset2(-3.0, 0.0), id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        c.part(ui, &o, comp);
        c.take_of(ui, &o, 1 << comp);
        let x = v.v[comp];
        let mut out = NumOut { relative: true, ..NumOut::new(x, o) };
        let step = grammar::round_step(self.per_pt * 200.0);
        let land = |u: f32| (u / step).round() * step;
        let speed = (step / (grammar::STEP_TRAVEL * self.per_pt)).clamp(1.0, grammar::STEPPED);
        let spec = DragSpec { per_pt: self.per_pt, vertical: true, lo: d.min, hi: d.max, capture: true, land: &land, step_speed: speed };
        if let Some((n, phase)) = ui.unit_drag(&o, x, &spec) {
            out.v = quantize(n, 4);
            out.phase = Some(phase);
        }
        emit(&mut c.acts, d, v, &out, comp);
        let drag = ui.value_dragging(&o);
        let (lo, hi) = self.range;
        // neutral stands at half height in every group, so that the lines of neighbours are one line
        let mid = if self.neutral > lo && self.neutral < hi { self.neutral } else { (lo + hi) * 0.5 };
        let y = |u: f32| {
            let k = if u < mid { 0.5 * (u - lo) / (mid - lo) } else { 0.5 + 0.5 * (u - mid) / (hi - mid) };
            b.b() - k.clamp(0.0, 1.0) * b.h
        };
        let hair = ui.draw.hair();
        ui.draw.rect(b, if o.hovered && !dim { t.bg_pressed } else { t.bg_well });
        let (y0, y1) = (y(self.neutral), y(out.v));
        if !v.mixed {
            let ink = if dim { t.text_4 } else { col };
            let (a, e) = (y0.min(y1), y0.max(y1));
            if e - a > 0.2 {
                ui.draw.boxed_free(rect(b.x, a, b.w, e - a), &BoxStyle::new(ink.alpha(0.6)));
            }
            ui.draw.boxed_free(rect(b.x, (y1 - 1.0).clamp(b.y, b.b() - 2.0), b.w, 2.0), &BoxStyle::new(if drag { t.accent } else { ink }));
        } else {
            let (a, e) = (y(v.hi), y(v.lo));
            ui.draw.rect(rect(b.x, a.min(e), b.w, (e - a).abs().max(2.0)), t.text_4);
        }
        for (u, w) in [Some(self.neutral), self.mark].into_iter().flatten().map(|u| (u, hair)) {
            ui.draw.rect(rect(b.x - 2.0, ui.draw.snap(y(u)), b.w + 4.0, w), t.line_strong);
        }
        if out.v < lo || out.v > hi {
            let ey = if out.v > hi { b.y } else { b.b() - 3.0 };
            ui.draw.rect(rect(b.cx() - 1.5, ey, 3.0, 3.0), if out.v <= d.min || out.v >= d.max { t.warn } else { t.text_1 });
        }
        if drag {
            let s = format!("{} {key}  {}", d.name, crate::core::NumFmt { decimals: 3, unit: "", signed: false }.number(out.v));
            ui.drag_plate(&s, out.v <= d.min || out.v >= d.max);
        }
        let val = crate::num!("{:.3}", out.v);
        let label = format!("{} {key}", d.name);
        ui.node(id, ("bar", key), b, Role::Slider, &label, |n| {
            n.value(val).hit(b.inset2(-3.0, 0.0));
            n.reset = true;
        });
    }
}
