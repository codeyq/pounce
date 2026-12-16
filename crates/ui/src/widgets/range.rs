//! Range strip of a qualifier (C-31): low, high and their softness on a ramp, with numbers below. One parameter with components.
use super::param::{NumCfg, NumOut, emit};
use super::ramp::Ramp;
use super::*;
use crate::core::value::{DragSpec, quantize};
use crate::core::{Cursor, EditPhase, RectExt, Sense, grammar};
use crate::i18n::tr;
use crate::render::Align;
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

/// Selected part of a strip: low, high, softness below and above, in strip units (a hue range may leave 0..1 and wraps).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Span {
    pub lo: f32,
    pub hi: f32,
    pub slo: f32,
    pub shi: f32,
}
/// (center, width, softness) → span.
pub fn hue_span(v: [f32; 4]) -> Span {
    Span { lo: v[0] - v[1] * 0.5, hi: v[0] + v[1] * 0.5, slo: v[2], shi: v[2] }
}
/// Span → (center in 0..1, width, softness).
pub fn span_hue(s: Span) -> [f32; 4] {
    let w = (s.hi - s.lo).clamp(0.0, 1.0);
    [quantize(((s.lo + s.hi) * 0.5).rem_euclid(1.0), 4), quantize(w, 4), quantize(s.slo.max(0.0), 4), 0.0]
}
impl Span {
    /// 0..1 how much of the key a position gets.
    pub fn key(&self, x: f32, wrap: bool) -> f32 {
        let sm = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a).max(1e-5)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let at = |x: f32| {
            sm(self.lo - self.slo, self.lo, x).min(if x < self.lo - self.slo { 0.0 } else { 1.0 })
                * (1.0 - sm(self.hi, self.hi + self.shi, x))
        };
        if wrap { if self.hi - self.lo >= 0.998 { 1.0 } else { at(x).max(at(x - 1.0)).max(at(x + 1.0)) } } else { at(x) }
    }
}
/// Editor of one component range.
#[derive(Copy, Clone)]
pub struct RangeStrip<'a> {
    d: &'a ParamDesc<'a>,
    ramp: Ramp,
    hue: bool,
    hist: Option<&'a [f32]>,
    hundred: bool,
}
impl<'a> RangeStrip<'a> {
    /// Vec4 parameter: low, high, low softness, high softness.
    pub fn band(d: &'a ParamDesc<'a>, ramp: Ramp) -> Self {
        RangeStrip { d, ramp, hue: false, hist: None, hundred: false }
    }
    /// Vec3 parameter: center, width, softness.
    pub fn hue(d: &'a ParamDesc<'a>) -> Self {
        RangeStrip { d, ramp: Ramp::Hue, hue: true, hist: None, hundred: false }
    }
    /// Histogram of the picture, 0..1 per bin.
    pub fn histogram(mut self, h: &'a [f32]) -> Self {
        self.hist = Some(h);
        self
    }
    /// A band in whole numbers from 0 to 100, each with its name, in the order in which its handles stand.
    pub fn hundred(mut self) -> Self {
        self.hundred = true;
        self
    }
    pub const HEIGHT: f32 = 40.0;
    pub fn show(&self, ui: &mut Ui, r: Rect, v: &ParamVal) -> Vec<ParamAct> {
        let d = *self.d;
        ui.param_frame(r, &d, v, |ui, c| self.body(ui, r, &d, v, c))
    }
    fn span(&self, v: [f32; 4]) -> Span {
        if self.hue { hue_span(v) } else { Span { lo: v[0], hi: v[1], slo: v[2], shi: v[3] } }
    }
    fn store(&self, s: Span) -> [f32; 4] {
        if self.hue { span_hue(s) } else { [s.lo, s.hi, s.slo, s.shi].map(|x| quantize(x, 4)) }
    }
    fn body(&self, ui: &mut Ui, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let t = ui.theme;
        let mut b = r;
        let mut head = b.cut_l(56.0).top_strip(18.0);
        ui.modified_dot(rect(head.x, head.cy() - 10.0, 12.0, 20.0), d, v, &mut c.acts);
        head.cut_l(12.0);
        let lid = ui.id_of("label");
        let lo = ui.interact(head, lid, Sense::CLICK | Sense::DRAG);
        c.take_name(ui, &lo);
        ui.param_tip(&lo, d, v);
        let dim = !ui.is_enabled() || v.off;
        let ink = if dim {
            t.text_4
        } else if c.subject || d.is_modified(v) {
            t.text_1
        } else {
            t.text_2
        };
        let drawn = ui.draw.text_in(head, d.name, T11, ink, Align::Left);
        if v.off {
            ui.draw.hline(drawn.x, drawn.cy(), drawn.w, ink);
        }
        if c.subject {
            ui.draw.slit(vec2(r.x + 4.0, head.cy()), 2.5, 12.0, t.accent, None);
        }
        // the slits at both ends are whole
        let strip = ui.draw.snap_rect(b.cut_t(18.0).inset2(3.0, 0.0));
        b.cut_t(2.0);
        self.strip(ui, strip, d, v, c, dim);
        let line = b.cut_t(18.0);
        // (names have the whole width)
        self.numbers(ui, if self.hundred { rect(r.x + 8.0, line.y, r.w - 8.0, line.h) } else { line }, d, v, c);
    }
    fn strip(&self, ui: &mut Ui, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx, dim: bool) {
        let t = ui.theme;
        let s = self.span(v.v);
        let x = |u: f32| r.x + u * r.w;
        // Handles first (front to back in hit order is the reverse of registration).
        #[derive(Copy, Clone, PartialEq)]
        enum Part {
            Body,
            Lo,
            Hi,
            SoftLo,
            SoftHi,
        }
        let wrapx = |u: f32| if self.hue { u.rem_euclid(1.0) } else { u.clamp(0.0, 1.0) };
        let body = rect(x(s.lo.max(0.0)), r.y, (x(s.hi.min(1.0)) - x(s.lo.max(0.0))).max(0.0), r.h);
        let slit = |u: f32| rect(x(wrapx(u)) - 2.5, r.y, 5.0, 18.0);
        let half = |u: f32| rect(x(wrapx(u)) - 2.5, r.b() - 9.0, 5.0, 9.0);
        let parts = [
            (Part::Body, "range", if self.hue { r } else { body }, d.name),
            (Part::SoftLo, "softLow", half(s.lo - s.slo).inset2(-3.0, 0.0), tr("ui.low_soft").text),
            (Part::SoftHi, "softHigh", half(s.hi + s.shi).inset2(-3.0, 0.0), tr("ui.high_soft").text),
            (Part::Lo, "low", slit(s.lo).inset2(-3.0, 0.0), tr("ui.low").text),
            (Part::Hi, "high", slit(s.hi).inset2(-3.0, 0.0), tr("ui.high").text),
        ];
        let per_pt = 1.0 / r.w.max(1.0);
        let mut hot = None;
        let mut live = None;
        for (p, key, hit, name) in parts {
            let id = ui.id_of(key);
            let cur = if p == Part::Body { Cursor::Grab } else { Cursor::ResizeH };
            let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG | Sense::VALUE).cursor(ui, cur);
            let comp = match (p, self.hue) {
                (Part::Body, _) | (Part::Lo, false) => 0,
                (Part::Hi, _) | (Part::Lo, true) => 1,
                (Part::SoftLo, _) | (Part::SoftHi, true) => 2,
                (Part::SoftHi, false) => 3,
            };
            c.part(ui, &o, comp);
            // (the body is both ends; the ends of a range of hues are its middle and width at once: all of it)
            c.take_of(ui, &o, if self.hue { 0 } else if p == Part::Body { 3 } else { 1 << comp });
            if o.hovered {
                hot = Some(p);
            }
            let (u, lo, hi) = match p {
                Part::Body => (
                    (s.lo + s.hi) * 0.5,
                    if self.hue { -8.0 } else { (s.hi - s.lo) * 0.5 },
                    if self.hue { 8.0 } else { 1.0 - (s.hi - s.lo) * 0.5 },
                ),
                Part::Lo => (s.lo, if self.hue { s.hi - 1.0 } else { 0.0 }, s.hi),
                Part::Hi => (s.hi, s.lo, if self.hue { s.lo + 1.0 } else { 1.0 }),
                Part::SoftLo => (s.slo, 0.0, 1.0),
                Part::SoftHi => (s.shi, 0.0, 1.0),
            };
            let sign = if p == Part::SoftLo { -1.0 } else { 1.0 };
            let step = grammar::round_step(1.0);
            let land = move |x: f32| (x / step).round() * step;
            let spec = DragSpec { per_pt: per_pt * sign, vertical: false, lo, hi, capture: false, land: &land, step_speed: 1.0 };
            if let Some((n, phase)) = ui.unit_drag(&o, u, &spec) {
                let mut m = s;
                match p {
                    Part::Body => {
                        m.lo += n - u;
                        m.hi += n - u;
                    }
                    Part::Lo => m.lo = n,
                    Part::Hi => m.hi = n,
                    Part::SoftLo => {
                        m.slo = n;
                        if self.hue {
                            m.shi = n;
                        }
                    }
                    Part::SoftHi => {
                        m.shi = n;
                        if self.hue {
                            m.slo = n;
                        }
                    }
                }
                let nv = if phase == EditPhase::End { v.v } else { self.store(m) };
                let comps = if self.hue { 7 } else { 15 };
                c.acts.push(ParamAct::Set { v: nv, comps, delta: v.mixed.then(|| std::array::from_fn(|i| nv[i] - v.v[i])), phase });
            }
            if ui.value_dragging(&o) {
                live = Some((p, u));
            }
            let val = crate::num!("{u:.3}");
            ui.node(id, key, hit, if p == Part::Body { Role::Slider } else { Role::Key }, name, |n| {
                n.value(val);
                n.addr = v.addr.into();
                n.reset = true;
                n.min_hit = if p == Part::Body { 0.0 } else { 9.0 };
            });
        }
        // Paint: ramp, histogram, cover.
        ui.draw.push_clip_rounded(r, R3);
        self.ramp.paint(ui, r, 0.0, false);
        if let Some(h) = self.hist.filter(|h| !h.is_empty()) {
            let n = (r.w.floor() as usize).max(1);
            for i in 0..n {
                let k = h[(i * h.len() / n).min(h.len() - 1)].clamp(0.0, 1.0);
                let bh = (k * (r.h - 4.0)).round();
                if bh > 0.0 {
                    ui.draw.rect(rect(r.x + i as f32, r.b() - bh, 1.0, bh), t.grat_1);
                }
            }
        }
        let cover = t.bg_well.alpha(if dim { 0.86 } else { 0.72 });
        let cols = (r.w / 2.0).ceil() as usize;
        let mut run: Option<(f32, f32)> = None;
        let a_of = |i: usize| 1.0 - s.key((i as f32 * 2.0 + 1.0) / r.w, self.hue);
        for i in 0..=cols {
            let a = if i < cols { a_of(i) } else { -1.0 };
            match &mut run {
                Some((from, ra)) if (a - *ra).abs() > 0.004 => {
                    let to = (r.x + i as f32 * 2.0).min(r.r());
                    if *ra > 0.0 {
                        ui.draw.rect(rect(*from, r.y, to - *from, r.h), cover.alpha(cover.a * *ra));
                    }
                    run = Some((to, a));
                }
                None => run = Some((r.x, a)),
                _ => {}
            }
        }
        ui.draw.pop_clip();
        let ink = |p: Part| {
            if dim {
                t.text_4
            } else if live.is_some_and(|l| l.0 == p) {
                t.accent
            } else if hot == Some(p) {
                t.text_1
            } else {
                t.text_2
            }
        };
        let hair = ui.draw.hair();
        ui.draw.push_clip(r.inset2(-3.0, -1.0));
        for (p, u) in [(Part::SoftLo, s.lo - s.slo), (Part::SoftHi, s.hi + s.shi)] {
            let h = half(u);
            ui.draw.boxed_free(h, &crate::render::BoxStyle::new(ink(p)).radius(crate::render::Radii::top(2.5)).border(hair, t.bg_app));
        }
        for (p, u) in [(Part::Lo, s.lo), (Part::Hi, s.hi)] {
            ui.draw.slit(vec2(x(wrapx(u)), r.cy()), 5.0, 18.0, ink(p), Some((hair, t.bg_app)));
        }
        ui.draw.pop_clip();
        if let Some((_, u)) = live {
            let s = format!("{}  {}", d.name, if self.hundred { crate::num!("{:.0}", u * 100.0) } else { crate::num!("{u:.3}") });
            ui.drag_plate(&s, false);
        }
    }
    fn numbers(&self, ui: &mut Ui, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        if self.hundred && !self.hue {
            return self.hundreds(ui, r, d, v, c);
        }
        let names: &[&str] = if self.hue {
            &[tr("ui.center").text, tr("ui.width").text, tr("ui.softness").text]
        } else {
            &[tr("ui.low").text, tr("ui.high").text, tr("ui.low_soft").text, tr("ui.high_soft").text]
        };
        let cols = r.cols_n(names.len(), 4.0);
        let wide = names.iter().map(|n| ui.draw.text.width(n, T10)).fold(0f32, f32::max) + 12.0 + 4.0 + 30.0;
        for (i, name) in names.iter().enumerate() {
            let nd = ParamDesc { kind: ParamKind::Float, decimals: Some(3), name, unit: "", ..*d };
            let key = ["a", "b", "c", "d"][i];
            let id = ui.id_of(key);
            if i == 0 {
                c.num = id;
            }
            let prefix = if cols[i].w >= wide { name } else { "" };
            let cfg = NumCfg { def: d.def[i], font: N10, prefix, names: !v.addr.is_empty(), ..NumCfg::of(&nd, v) };
            let n: NumOut = ui.number(id, cols[i], v.v[i], &NumCfg { key: KeyState::None, ..cfg });
            c.take_number(ui, &n, id, i);
            if prefix.is_empty() {
                ui.tooltip(&n.resp, name, None, None);
            }
            let label = format!("{} {name}", d.name);
            let val = nd.fmt().number(n.v);
            ui.node(id, key, cols[i], Role::Number, &label, |x| {
                x.value(val);
                x.addr = format!("{}[{i}]", v.addr);
                x.reset = true;
                x.hit(super::param::number_hit(cols[i]));
            });
            if n.expr {
                ui.emit_number(&mut c.acts, d, v, &n, id, i);
            } else {
                emit(&mut c.acts, d, v, &n, i);
            }
        }
    }
}
impl RangeStrip<'_> {
    /// Where it begins to count, where it counts whole, and where it ends again: from the left as the handles are.
    fn hundreds(&self, ui: &mut Ui, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let cols = r.cols_n(4, 12.0);
        for (k, (i, key, name, full)) in [(2, "c", "ui.soft", "ui.low_soft"), (0, "a", "ui.low", "ui.low"), (1, "b", "ui.high", "ui.high"), (3, "d", "ui.soft", "ui.high_soft")].into_iter().enumerate() {
            let (name, full) = (tr(name).text, tr(full).text);
            let nd = ParamDesc { kind: ParamKind::Float, decimals: Some(0), name, unit: "", min: 0.0, max: 100.0, smin: 0.0, smax: 100.0, ..*d };
            let id = ui.id_of(key);
            if i == 0 {
                c.num = id;
            }
            let many = ParamVal { lo: v.lo * 100.0, hi: v.hi * 100.0, ..*v };
            let cfg = NumCfg { def: d.def[i] * 100.0, font: N10, prefix: name, pad: 4.0, ..NumCfg::of(&nd, &many) };
            let mut n: NumOut = ui.number(id, cols[k], v.v[i] * 100.0, &NumCfg { key: KeyState::None, ..cfg });
            c.take_number(ui, &n, id, i);
            if name != full {
                ui.tooltip(&n.resp, full, None, None);
            }
            let label = format!("{} {full}", d.name);
            let val = nd.fmt().number(n.v);
            ui.node(id, key, cols[k], Role::Number, &label, |x| {
                x.value(val);
                x.addr = format!("{}[{i}]", v.addr);
                x.reset = true;
                x.hit(super::param::number_hit(cols[k]));
            });
            n.v = quantize(n.v / 100.0, 4);
            emit(&mut c.acts, d, v, &n, i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spans() {
        let s = hue_span([0.05, 0.2, 0.05, 0.0]);
        // Wraps around red.
        assert!(s.key(0.99, true) > 0.99 && s.key(0.10, true) > 0.99 && s.key(0.5, true) == 0.0);
        let back = span_hue(s);
        assert!((back[0] - 0.05).abs() < 1e-4 && (back[1] - 0.2).abs() < 1e-4);
        assert_eq!(hue_span([0.5, 1.0, 0.05, 0.0]).key(0.0, true), 1.0);
        let b = Span { lo: 0.2, hi: 0.6, slo: 0.1, shi: 0.2 };
        assert_eq!(b.key(0.4, false), 1.0);
        assert!((b.key(0.15, false) - 0.5).abs() < 1e-3);
        assert!((b.key(0.7, false) - 0.5).abs() < 1e-3);
        assert_eq!(b.key(0.05, false), 0.0);
    }
}
