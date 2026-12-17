//! Color wheel (C-27, C-28): one parameter with four components (r, g, b, master), or (x, y, exposure, saturation) in HDR zones.
use super::param::{NumCfg, NumOut, emit};
use super::*;
use crate::core::grammar;
use crate::core::value::{DragSpec, quantize};
use crate::core::{EditPhase, Key, Mods, RectExt, Scale, Sense};
use crate::i18n::tr;
use crate::render::{Align, BoxStyle, Shader};
use pn_gpu::Fmt;
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};
use std::sync::{Arc, OnceLock};

const WHEEL: &str = r#"
struct U { float4 well; float luma; float chroma; float2 _p; };
fragment half4 wheel_fs(UiV v [[stage_in]], constant U& u [[buffer(0)]], constant UiFrame& f [[buffer(1)]]) {
    float2 p = v.px - v.size * 0.5;
    float R = v.size.x * 0.5, d = length(p), s = f.scale;
    if (d < R - 6.0 * s || d > R + 1.0) return ui_out(v, u.well.rgb, saturate(R - 7.0 * s - d + 0.5));
    float t = atan2(-p.y, p.x);
    float cb = u.chroma * cos(t), cr = u.chroma * sin(t);
    float3 c = float3(u.luma + 1.5748 * cr, u.luma - 0.1873 * cb - 0.4681 * cr, u.luma + 1.8556 * cb);
    float ring = saturate(R - d) * saturate(d - (R - 5.0 * s) + 0.5);
    return ui_out(v, ui_color(c, f), ring);
}"#;
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct U {
    well: [f32; 4],
    luma: f32,
    chroma: f32,
    pad: [f32; 2],
}
fn shader() -> &'static Arc<Shader> {
    static S: OnceLock<Arc<Shader>> = OnceLock::new();
    S.get_or_init(|| Shader::new("wheel_fs", WHEEL))
}
/// Shaders of widgets that few panels have, ahead of their first use in a window of this format.
pub fn warm(f: Fmt) -> pn_base::Result<()> {
    shader().warm(f)?;
    super::color_pick::field_shader().warm(f)
}
/// Hue axes a careful or stepped puck runs along (degrees, vectorscope orientation): R Ye G Cy B Mg.
pub const HUE_AXES: [f32; 6] = [102.9, 174.8, 229.7, 282.9, 354.8, 49.7];
const CHANNEL: [f32; 3] = [103.0, 223.0, 343.0];
/// Puck speed relative to the pointer.
const SPEED: f32 = 0.35;

/// Offsets of the three channels for a puck position; they sum to zero.
pub fn puck_to_rgb(u: f32, v: f32, k: f32) -> [f32; 3] {
    CHANNEL.map(|a| {
        let (s, c) = a.to_radians().sin_cos();
        k * (u * c + v * s)
    })
}
/// Puck position of stored channel values around a neutral.
pub fn rgb_to_puck(rgb: [f32; 3], k: f32) -> Vec2 {
    let mean = (rgb[0] + rgb[1] + rgb[2]) / 3.0;
    let (mut u, mut v) = (0.0, 0.0);
    for (x, a) in rgb.iter().zip(CHANNEL) {
        let (s, c) = a.to_radians().sin_cos();
        u += (x - mean) * c;
        v += (x - mean) * s;
    }
    vec2(u, v) * (2.0 / (3.0 * k))
}
/// The hue (degrees: 0 red, 120 green, 240 blue) and the distance from the middle of stored channel values; and the channels about `mean` that have them.
pub fn hue_of(rgb: [f32; 3], k: f32) -> (f32, f32) {
    let p = rgb_to_puck(rgb, k);
    ((p.y.atan2(p.x).to_degrees() - CHANNEL[0]).rem_euclid(360.0), p.len())
}
pub fn of_hue(hue: f32, len: f32, k: f32, mean: f32) -> [f32; 3] {
    let (s, c) = (hue + CHANNEL[0]).to_radians().sin_cos();
    puck_to_rgb(c * len, s * len, k).map(|x| quantize(mean + x, 5))
}
/// Nearest hue axis to a direction (degrees).
fn nearest_axis(deg: f32) -> f32 {
    let dist = |a: f32| {
        let d = (a - deg).rem_euclid(360.0);
        d.min(360.0 - d)
    };
    HUE_AXES.into_iter().min_by(|a, b| dist(*a).total_cmp(&dist(*b))).unwrap_or(deg)
}
/// Targets of a stepped puck: hue axes and radius steps of 0.1.
pub fn land_puck(p: Vec2) -> Vec2 {
    let r = (p.len().min(1.0) * 10.0).round() / 10.0;
    let (s, c) = nearest_axis(p.y.atan2(p.x).to_degrees()).to_radians().sin_cos();
    vec2(c * r, s * r)
}

/// Wheel editor of a Vec4 parameter.
#[derive(Copy, Clone)]
pub struct ColorWheel<'a> {
    d: &'a ParamDesc<'a>,
    neutral: f32,
    k: f32,
    per_pt: f32,
    xy: bool,
    aside: f32,
    alone: bool,
}
impl<'a> ColorWheel<'a> {
    /// `neutral` and `k` of the mapping, value per point of the dial.
    pub const fn new(d: &'a ParamDesc<'a>, neutral: f32, k: f32, per_pt: f32) -> Self {
        ColorWheel { d, neutral, k, per_pt, xy: false, aside: 0.0, alone: false }
    }
    /// Leave room at both sides of the name, for a value that stands before the keyframe diamond.
    pub const fn aside(mut self, w: f32) -> Self {
        self.aside = w;
        self
    }
    /// The ring alone: its numbers stand elsewhere (`hue_of`).
    pub const fn alone(mut self) -> Self {
        self.alone = true;
        self
    }
    pub const fn lift(d: &'a ParamDesc<'a>) -> Self {
        Self::new(d, 0.0, 0.25, 0.00125)
    }
    pub const fn gamma(d: &'a ParamDesc<'a>) -> Self {
        Self::new(d, 1.0, 0.60, 0.00225)
    }
    pub const fn gain(d: &'a ParamDesc<'a>) -> Self {
        Self::new(d, 1.0, 0.60, 0.0025)
    }
    pub const fn offset(d: &'a ParamDesc<'a>) -> Self {
        Self::new(d, 0.0, 0.25, 0.00125)
    }
    /// HDR zone: the puck writes x and y, the dial exposure, a second dial saturation.
    pub const fn zone(d: &'a ParamDesc<'a>) -> Self {
        ColorWheel { d, neutral: 0.0, k: 1.0, per_pt: 0.005, xy: true, aside: 0.0, alone: false }
    }
    /// Height of a cell for a ring diameter.
    pub fn height(&self, diameter: f32) -> f32 {
        diameter + if self.xy { 84.0 } else { 66.0 }
    }
    pub fn show(&self, ui: &mut Ui, r: Rect, v: &ParamVal) -> Vec<ParamAct> {
        let d = *self.d;
        ui.picture_well(r, |ui| ui.param_frame(r, &d, v, |ui, c| self.body(ui, r, &d, v, c)))
    }
    fn body(&self, ui: &mut Ui, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let t = ui.theme;
        let mut cell = r;
        // Label row: modified dot, name, diamond.
        let head = cell.cut_t(18.0);
        cell.cut_t(4.0);
        ui.modified_dot(rect(head.x, head.y - 1.0, 14.0, 20.0), d, v, &mut c.acts);
        // over the middle of the ring, whatever stands beside it
        let name = head.inset2(16.0 + self.aside, 0.0);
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
        if self.alone {
            let dia = cell.w.min(cell.h).floor().max(24.0);
            let ring = ui.draw.snap_rect(rect(cell.cx() - dia * 0.5, cell.y, dia, dia));
            c.keys = Some(3);
            return self.disc(ui, ring, d, v, c, dim);
        }
        // Readouts and dials from the bottom.
        let read = cell.cut_b(18.0);
        cell.cut_b(4.0);
        let dial2 = self.xy.then(|| cell.cut_b(18.0));
        let dial = cell.cut_b(18.0);
        cell.cut_b(4.0);
        let dia = cell.w.min(cell.h).floor().max(24.0);
        let ring = ui.draw.snap_rect(rect(cell.cx() - dia * 0.5, cell.y, dia, dia));
        // a wheel is nudged by its master (GT-3)
        c.keys = Some(if self.xy { 2 } else { 3 });
        self.disc(ui, ring, d, v, c, dim);
        let dr = rect(ring.x, dial.cy() - 6.0, ring.w, 12.0);
        self.dial(ui, dr, d, v, c, if self.xy { 2 } else { 3 }, self.per_pt, "dial");
        if let Some(d2) = dial2 {
            self.dial(ui, rect(ring.x, d2.cy() - 6.0, ring.w, 12.0), d, v, c, 3, 0.01, "dial2");
        }
        self.readouts(ui, read, r.w, d, v, c);
    }
    fn puck(&self, v: &ParamVal) -> Vec2 {
        if self.xy { vec2(v.v[0], v.v[1]) } else { rgb_to_puck([v.v[0], v.v[1], v.v[2]], self.k) }
    }
    fn with_puck(&self, v: &[f32; 4], p: Vec2) -> [f32; 4] {
        let mut o = *v;
        if self.xy {
            (o[0], o[1]) = (quantize(p.x, 4), quantize(p.y, 4));
        } else {
            let m = (v[0] + v[1] + v[2]) / 3.0;
            for (i, x) in puck_to_rgb(p.x, p.y, self.k).into_iter().enumerate() {
                o[i] = quantize(m + x, 4);
            }
        }
        o
    }
    fn disc(&self, ui: &mut Ui, ring: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx, dim: bool) {
        #[derive(Default, Clone, Copy)]
        struct S {
            ring: bool,
            live: bool,
            began: bool,
            start: [f32; 4],
            p: Vec2,
            since: Vec2,
            axis: Option<f32>,
        }
        let t = ui.theme;
        let center = ring.center();
        let big = ring.w * 0.5;
        let rp = big - 13.0;
        let id = ui.id_of("puck");
        let o = ui.interact(ring, id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        // (the puck is the colour: a double-click puts that back, the master stays)
        c.take_of(ui, &o, if self.xy { 3 } else { 7 });
        let mut st = *ui.state::<S>(id);
        let m = ui.input.mods;
        let mut cur = self.puck(v);
        if o.drag_started && !grammar::makes_copy(m) {
            let off = (o.origin - center).len();
            st = S { ring: off > big - 7.0 && off <= big + 2.0, live: off <= big + 2.0, start: v.v, p: cur, ..S::default() };
        }
        if st.live {
            if o.dragging && ui.input.take(Mods::NONE, Key::Escape) {
                st.live = false;
                ui.release();
                ui.relayout();
                if st.began {
                    c.acts.push(ParamAct::Set { v: st.start, comps: 7, delta: None, phase: EditPhase::Cancel });
                }
            } else if o.drag_ended || !o.held {
                st.live = false;
                if st.began {
                    c.acts.push(ParamAct::Set { v: v.v, comps: 7, delta: None, phase: EditPhase::End });
                }
            } else if o.travel() != vec2(0.0, 0.0) {
                let d = o.travel();
                let np = if st.ring {
                    let a = |p: Vec2| (-(p.y - center.y)).atan2(p.x - center.x);
                    let mut da = a(ui.input.mouse) - a(ui.input.mouse - d);
                    da -= (da / std::f32::consts::TAU).round() * std::f32::consts::TAU;
                    if grammar::careful(m) {
                        da *= grammar::FINE;
                    }
                    let (len, ang) = (st.p.len(), st.p.y.atan2(st.p.x) + da);
                    st.p = vec2(ang.cos(), ang.sin()) * len;
                    if grammar::stepped(m) {
                        let deg = (ang.to_degrees() / 30.0).round() * 30.0;
                        vec2(deg.to_radians().cos(), deg.to_radians().sin()) * len
                    } else {
                        st.p
                    }
                } else {
                    let mut dv = vec2(d.x, -d.y) * (SPEED / rp.max(1.0));
                    if grammar::careful(m) {
                        // One of the six hue axes, a tenth of the speed.
                        st.since = st.since + dv;
                        if st.axis.is_none() && st.since.len() * rp > 1.0 {
                            let deg = st.since.y.atan2(st.since.x).to_degrees();
                            let (a, b) = (nearest_axis(deg), nearest_axis(deg + 180.0));
                            let gap = |x: f32, y: f32| ((x - y).rem_euclid(360.0)).min((y - x).rem_euclid(360.0));
                            st.axis = Some(if gap(a, deg) <= gap(b, deg + 180.0) { a } else { b });
                        }
                        dv = match st.axis {
                            Some(a) => {
                                let (s, cs) = a.to_radians().sin_cos();
                                vec2(cs, s) * ((dv.x * cs + dv.y * s) * grammar::FINE)
                            }
                            None => vec2(0.0, 0.0),
                        };
                    } else {
                        st.axis = None;
                        st.since = vec2(0.0, 0.0);
                        if grammar::stepped(m) {
                            dv = dv * 3.0;
                        }
                    }
                    let mut p = st.p + dv;
                    if p.len() > 1.0 && !grammar::careful(m) {
                        p = p * (1.0 / p.len());
                    }
                    st.p = p;
                    if grammar::stepped(m) { land_puck(p) } else { p }
                };
                let nv = self.with_puck(&v.v, np);
                if nv != v.v {
                    c.acts.push(ParamAct::Set {
                        v: nv,
                        comps: 7,
                        delta: v.mixed.then(|| std::array::from_fn(|i| nv[i] - v.v[i])),
                        phase: if st.began { EditPhase::Change } else { EditPhase::Begin },
                    });
                    st.began = true;
                    cur = np;
                }
            }
        }
        let (drag, ringing) = (st.live && st.began, st.ring);
        *ui.state::<S>(id) = st;
        // Paint.
        let hair = ui.draw.hair();
        let well = if dim { t.bg_panel } else { t.bg_well };
        let u = U { well: well.to_array(), luma: if dim { 0.28 } else { 0.50 }, chroma: if dim { 0.0 } else { 0.14 }, pad: [0.0; 2] };
        ui.draw.shader(ring, 0.0, shader(), &u, &[]);
        let cross = if o.hovered && !dim { t.line_strong } else { t.line_firm };
        let rr = big - 7.0;
        ui.draw.rect(rect(center.x - rr, center.y - hair * 0.5, 2.0 * rr, hair), cross);
        ui.draw.rect(rect(center.x - hair * 0.5, center.y - rr, hair, 2.0 * rr), cross);
        ui.draw.rect(rect(center.x - 1.0, center.y - 1.0, 2.0, 2.0), t.line_strong);
        let len = cur.len();
        let inside = len <= 1.001;
        let shown = if inside { cur } else { cur * (1.0 / len) };
        let p = vec2(center.x + shown.x * rp, center.y - shown.y * rp);
        if (p - center).len() > 3.0 && !v.mixed {
            ui.draw.line_butt(center, p, hair.max(1.0 / ui.draw.scale), if drag && !ringing { t.accent } else { t.text_3 });
        }
        let ink = if dim {
            t.text_4
        } else if drag && !ringing {
            t.accent
        } else {
            t.text_1
        };
        if v.mixed || !inside {
            ui.draw.ring(p, 4.0, 1.0, ink);
        } else {
            ui.draw.circle(p, 5.5, t.bg_well.alpha(0.55));
            ui.draw.ring(p, 4.75, if o.hovered && !dim { 2.0 } else { 1.5 }, ink);
            match v.key {
                KeyState::Between => ui.draw.ring(p, 1.5, 1.0, t.accent),
                KeyState::On => ui.draw.circle(p, 1.5, t.accent),
                _ => ui.draw.circle(p, 1.5, ink),
            }
        }
        if drag && ringing {
            let a = -cur.y.atan2(cur.x);
            let h = 6f32.to_radians();
            ui.draw.arc(center, big - 2.5, 5.0, a - h, a + h, t.sel_edge, t.sel_edge, true);
        }
        if drag {
            let deg = cur.y.atan2(cur.x).to_degrees().rem_euclid(360.0);
            let s = format!("{}  {}", d.name, crate::num!("{deg:.0}°  {len:.3}"));
            ui.drag_plate(&s, false);
        }
        let val = crate::core::minus(&crate::num!("{:.3} {:.3}", cur.x, cur.y));
        ui.node(id, "puck", ring, Role::Wheel, d.name, |n| {
            n.value(val);
            n.addr = v.addr.into();
            n.reset = true;
        });
    }
    fn dial(&self, ui: &mut Ui, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx, comp: usize, per_pt: f32, key: &str) {
        let t = ui.theme;
        let id = ui.id_of(key);
        let o = ui.interact(r.inset2(0.0, -3.0), id, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        c.part(ui, &o, comp);
        c.take_of(ui, &o, 1 << comp);
        let x = v.v[comp];
        let mut out = NumOut { relative: true, ..NumOut::new(x, o) };
        let step = grammar::round_step(per_pt * 400.0);
        let land = |u: f32| (u / step).round() * step;
        let speed = (step / (grammar::STEP_TRAVEL * per_pt)).clamp(1.0, grammar::STEPPED);
        let spec = DragSpec { per_pt, vertical: false, lo: d.min, hi: d.max, capture: true, land: &land, step_speed: speed };
        if let Some((n, phase)) = ui.unit_drag(&o, x, &spec) {
            out.v = quantize(n, 4);
            out.phase = Some(phase);
        }
        emit(&mut c.acts, d, v, &out, comp);
        let drag = ui.value_dragging(&o);
        let limit = out.v <= d.min || out.v >= d.max;
        ui.draw.boxed(r, &BoxStyle::new(t.bg_well).radius(R3));
        ui.draw.push_clip_rounded(r, R3);
        // Ticks scroll with the value so that movement is visible before the number changes.
        let shift = if limit { 0.0 } else { (out.v - self.neutral_of(comp)) / per_pt };
        let base = r.cx() - shift;
        let first = ((r.x - base) / 4.0).floor() as i32;
        let last = ((r.r() - base) / 4.0).ceil() as i32;
        let tick = if !ui.is_enabled() || v.off { t.line_firm } else { t.line_strong };
        // whole device pixels, also while the value is between two of them; small dials keep every fifth tick only
        let w = ui.draw.hair().max(1.0);
        for i in (first..=last).filter(|i| r.w >= 120.0 || i % 5 == 0) {
            let h = if i % 5 == 0 { 10.0 } else { 6.0 };
            let tx = ui.draw.snap(base + i as f32 * 4.0 - 0.5);
            ui.draw.rect(rect(tx, r.cy() - h * 0.5, w, h), tick);
        }
        ui.draw.pop_clip();
        let cx = ui.draw.snap(r.cx() - 0.5);
        ui.draw.rect(rect(cx, r.y, w, 12.0), if drag { t.accent } else { t.text_1 });
        if drag {
            let s = format!("{}  {}", d.name, NumFmt4.number(out.v));
            ui.drag_plate(&s, limit);
        }
        let val = NumFmt4.number(out.v);
        // (the ring is the colour, this the brightness of the same)
        ui.node(id, key, r, Role::Slider, &format!("{} · {}", d.name, tr("ui.brightness").text), |n| {
            n.value(val).hit(r.inset2(0.0, -3.0));
            n.min_hit = 18.0;
            n.reset = true;
        });
    }
    fn neutral_of(&self, comp: usize) -> f32 {
        if self.xy { if comp == 3 { 1.0 } else { 0.0 } } else { self.neutral }
    }
    fn readouts(&self, ui: &mut Ui, r: Rect, cell: f32, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let t = ui.theme;
        let decimals = if cell >= 164.0 { 3 } else { 2 };
        let order: &[(usize, &str, crate::Color)] = if self.xy {
            &[(2, "Exp", t.ch_y), (3, "Sat", t.ch_y)]
        } else {
            &[(3, "Y", t.ch_y), (0, "R", t.ch_r), (1, "G", t.ch_g), (2, "B", t.ch_b)]
        };
        // (narrow cells stand closer together, the digits need the room)
        let cols = r.cols_n(order.len(), if cell >= 164.0 { 4.0 } else { 2.0 });
        // All of them have the same decimals: as many as the widest allows, and never less than two (2.15).
        let fits = |ui: &mut Ui, n: u8| {
            let f = crate::core::NumFmt { decimals: n, unit: "", signed: false };
            order.iter().zip(&cols).all(|(o, c)| ui.draw.text.width(&f.number(v.v[o.0]), N10) <= c.w - 3.0)
        };
        let decimals = if self.xy || v.mixed { decimals } else { (2..=decimals).rev().find(|n| fits(ui, *n)).unwrap_or(2) };
        for (i, (comp, name, col)) in order.iter().enumerate() {
            let nd = ParamDesc { kind: ParamKind::Float, decimals: Some(decimals), name, unit: "", scale: Scale::Linear, ..*d };
            let id = ui.id_of(*name);
            if i == 0 {
                c.num = id;
            }
            let def = d.def[*comp];
            let under = if (v.v[*comp] - def).abs() > 1e-5 { *col } else { t.line_firm };
            let prefix = match (self.xy, *comp) {
                (true, 2) => crate::i18n::tr("ui.zone_exposure").text,
                (true, _) => crate::i18n::tr("ui.zone_saturation").text,
                _ => "",
            };
            let cfg = NumCfg {
                def,
                font: N10,
                align: Align::Center,
                underline: Some(under),
                pad: if self.xy { 6.0 } else { 2.0 },
                prefix,
                least: decimals.min(2),
                ..NumCfg::of(&nd, v)
            };
            let n = ui.number(id, cols[i], v.v[*comp], &NumCfg { key: KeyState::None, ..cfg });
            c.take_number(ui, &n, id, *comp);
            let label = format!("{} {name}", d.name);
            let val = nd.fmt().number(n.v);
            ui.node(id, *name, cols[i], Role::Number, &label, |x| {
                x.value(val);
                x.addr = format!("{}[{comp}]", v.addr);
                x.reset = true;
                x.hit(super::param::number_hit(cols[i]));
            });
            ui.emit_number(&mut c.acts, d, v, &n, id, *comp);
        }
    }
}
#[allow(non_upper_case_globals)]
const NumFmt4: crate::core::NumFmt<'static> = crate::core::NumFmt { decimals: 3, unit: "", signed: false };

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapping_round_trips_and_sums_to_zero() {
        for (u, v) in [(0.0, 0.0), (0.5, 0.2), (-0.3, 0.9), (0.0, -1.0)] {
            let d = puck_to_rgb(u, v, 0.6);
            assert!((d[0] + d[1] + d[2]).abs() < 2e-3, "{d:?}");
            let p = rgb_to_puck([1.1 + d[0], 1.1 + d[1], 1.1 + d[2]], 0.6);
            assert!((p.x - u).abs() < 2e-3 && (p.y - v).abs() < 2e-3, "{u} {v} {p:?}");
        }
        // Pushing towards red raises red and lowers the others.
        let (s, c) = 103f32.to_radians().sin_cos();
        let d = puck_to_rgb(c, s, 0.25);
        assert!(d[0] > 0.2 && d[1] < 0.0 && d[2] < 0.0);
    }
    #[test]
    fn hues_round_trip() {
        for (h, l) in [(0.0, 0.5), (120.0, 0.2), (240.0, 1.0), (301.0, 0.05)] {
            let rgb = of_hue(h, l, 0.25, 0.1);
            let (a, b) = hue_of(rgb, 0.25);
            assert!((a - h).abs() < 0.2 && (b - l).abs() < 1e-3, "{h} {l}: {a} {b}");
        }
        let [r, g, b] = of_hue(0.0, 1.0, 0.25, 0.0);
        assert!(r > 0.2 && (g - b).abs() < 1e-3 && g < 0.0);
    }
    #[test]
    fn stepped_puck_lands_on_axes() {
        let p = land_puck(vec2(0.02, 0.63));
        assert!((p.len() - 0.6).abs() < 1e-4);
        assert!(((p.y.atan2(p.x)).to_degrees() - 102.9).abs() < 0.1);
        assert_eq!(land_puck(vec2(0.01, 0.02)).len(), 0.0);
    }
}
