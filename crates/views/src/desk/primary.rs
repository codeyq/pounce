//! Primary bay: wheels, log wheels, HDR zones, bars, RGB mixer, with the strips above and below (C-27, C-28, 4.7 CO5).
use super::pick::Aim;
use super::{middle, short, show, show_acts};
use crate::params::Params;
use pn_ui::core::value::{DragSpec, decimals_for};
use pn_ui::prelude::*;

pub const TOP: [&str; 6] = ["exposure", "contrast", "pivot", "mid_detail", "temp", "tint"];
pub const BOTTOM: [&str; 6] = ["saturation", "hue", "color_boost", "lum_mix", "shadows", "highlights"];
const STRIP: f32 = 26.0;
/// Commands that exchange two outputs of the RGB mixer.
pub const SWAPS: [(&str, &str, &str); 3] = [("channels.swapRG", "rg", "R \u{2194} G"), ("channels.swapGB", "gb", "G \u{2194} B"), ("channels.swapRB", "rb", "R \u{2194} B")];
/// (parameter, neutral, k, dial value per point)
const WHEELS: [(&str, f32, f32, f32); 4] = [("lift", 0.0, 0.25, 0.00125), ("gamma", 1.0, 0.60, 0.00225), ("gain", 1.0, 0.60, 0.0025), ("offset", 0.0, 0.25, 0.00125)];
const LOG: [(&str, f32, f32, f32); 4] = [("log_shadow", 0.0, 0.25, 0.00125), ("log_mid", 0.0, 0.25, 0.00125), ("log_high", 0.0, 0.25, 0.00125), ("offset", 0.0, 0.25, 0.00125)];
/// Zones: parameter, limits parameter, component, sign.
pub const ZONES: [(&str, &str, usize, &str); 6] = [
    ("hdr_black", "hdr_ranges", 0, "≤"),
    ("hdr_dark", "hdr_ranges", 1, "≤"),
    ("hdr_shadow", "hdr_ranges", 2, "≤"),
    ("hdr_light", "hdr_ranges2", 0, "≥"),
    ("hdr_high", "hdr_ranges2", 1, "≥"),
    ("hdr_spec", "hdr_ranges2", 2, "≥"),
];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Tab {
    Wheels,
    Log,
    Hdr,
    Bars,
    Mixer,
}
pub const TABS: [Tab; 5] = [Tab::Wheels, Tab::Log, Tab::Hdr, Tab::Bars, Tab::Mixer];
impl Tab {
    /// Groups of the parameters it shows besides the strips.
    pub fn shows(self, group: &str) -> bool {
        match self {
            Tab::Wheels | Tab::Bars => group == "wheels",
            Tab::Log => group == "log" || group == "wheels",
            Tab::Hdr => group == "hdr",
            Tab::Mixer => group == "mixer",
        }
    }
}
/// Ring diameter for a cell and the height between the strips.
pub fn diameter(cell: f32, h: f32) -> f32 {
    let d = (cell - 20.0).min(h - 66.0).floor().max(48.0);
    d - d % 2.0
}
pub fn body(ui: &mut Ui, p: &mut Params, tab: Tab, page: usize, aim: Option<Aim>, area: Rect) {
    let t = ui.theme;
    let mut r = area;
    let (top, bottom) = (r.cut_t(STRIP), r.cut_b(STRIP));
    let hair = ui.draw.hair();
    ui.draw.rect(rect(top.x, top.b() - hair, top.w, hair), t.line_soft);
    ui.draw.rect(rect(bottom.x, bottom.y, bottom.w, hair), t.line_soft);
    ui.scope("top", |ui| strip(ui, p, top, &TOP));
    match tab {
        Tab::Log => {
            let mut b = bottom.inset2(8.0, 0.0);
            let range = b.cut_l((b.w / 3.0).floor());
            ui.scope("range", |ui| log_range(ui, p, range));
            ui.scope("bottom", |ui| cells(ui, p, b, &BOTTOM[2..]));
        }
        _ => ui.scope("bottom", |ui| strip(ui, p, bottom, &BOTTOM)),
    }
    let z = r.inset2(8.0, 0.0);
    match tab {
        Tab::Wheels => {
            wheels(ui, p, z, &WHEELS);
            pickers(ui, aim, z);
        }
        Tab::Log => wheels(ui, p, z, &LOG),
        Tab::Hdr => zones(ui, p, z, page),
        Tab::Bars => bars(ui, p, z),
        Tab::Mixer => mixer(ui, p, z),
    }
}
fn strip(ui: &mut Ui, p: &mut Params, r: Rect, ids: &[&str]) {
    cells(ui, p, r.inset2(8.0, 0.0), ids);
}
fn cells(ui: &mut Ui, p: &mut Params, r: Rect, ids: &[&str]) {
    let w = r.w / ids.len() as f32;
    for (i, id) in ids.iter().enumerate() {
        let c = rect((r.x + w * i as f32).round(), r.y + 2.0, w.floor(), r.h - 4.0);
        if i > 0 {
            // a line between neighbours: a number belongs to the name at its left
            let hair = ui.draw.hair();
            let x = ui.draw.snap(c.x);
            let col = ui.theme.line_firm;
            ui.draw.rect(rect(x, c.cy() - 7.0, hair, 14.0), col);
        }
        let Some(k) = p.index(id) else { continue };
        let name = p.desc(k).name;
        // a shorter name where the whole one does not fit beside the number
        let room = c.w - 16.0 - 6.0 - if w <= 110.0 { 36.0 } else { 38.0 };
        let fits = |ui: &mut Ui, n: &str| ui.draw.text.width(n, T11) <= room;
        let other = if fits(ui, name) { None } else { middle(id).filter(|n| fits(ui, n)).or_else(|| short(id)) };
        show_acts(ui, p, id, other, |ui, d, v| {
            let mut d = *d;
            d.unit = "";
            if w <= 110.0 {
                d.decimals = Some(decimals_for(d.smin, d.smax).min(2));
            }
            ui.param_at(c, &d, v, ParamLook::Strip)
        });
    }
}
fn cell(z: Rect, n: usize, i: usize, h: f32) -> Rect {
    let w = z.w / n as f32;
    rect((z.x + w * i as f32).round(), (z.y + (z.h - h) * 0.5).floor().max(z.y), w.floor(), h.min(z.h))
}
fn wheels(ui: &mut Ui, p: &mut Params, z: Rect, list: &[(&str, f32, f32, f32)]) {
    let d = diameter(z.w / 4.0, z.h);
    for (i, (id, neutral, k, per)) in list.iter().enumerate() {
        let c = cell(z, 4, i, d + 66.0).inset2(4.0, 0.0);
        show_acts(ui, p, id, None, |ui, desc, v| ColorWheel::new(desc, *neutral, *k, *per).show(ui, c, v));
    }
}
/// Black, grey and white of the picture, above the right end of lift, gamma and gain, beside the ring.
fn pickers(ui: &mut Ui, aim: Option<Aim>, z: Rect) {
    let d = diameter(z.w / 4.0, z.h);
    for (i, (a, id)) in Aim::PICKERS.into_iter().enumerate() {
        let c = cell(z, 4, i, d + 66.0).inset2(4.0, 0.0);
        IconButton::cmd(id).small().on(aim == Some(a)).at(rect(c.r() - 18.0, c.y + 20.0, 18.0, 18.0)).show(ui);
    }
}
fn zones(ui: &mut Ui, p: &mut Params, z: Rect, page: usize) {
    let d = diameter(z.w / 4.0, z.h);
    for i in 0..3 {
        let (id, lim, comp, sign) = ZONES[(page * 3 + i).min(5)];
        let c = cell(z, 4, i, d + 66.0).inset2(4.0, 0.0);
        show_acts(ui, p, id, None, |ui, desc, v| ColorWheel::zone(desc).aside(36.0).show(ui, c, v));
        // the limit ends where the diamond begins
        let n = rect(c.r() - 16.0 - 46.0, c.y - 1.0, 54.0, 20.0);
        let num = num!("{:.1}", p.v(lim)[comp]).replace('-', "\u{2212}");
        let w = ui.draw.text.width(&num, N11).ceil();
        component(ui, p, n, lim, &[comp], sign, None, ParamLook::Strip);
        let ink = if ui.is_enabled() { ui.theme.text_3 } else { ui.theme.text_4 };
        ui.draw.text_in(rect(n.r() - 10.0 - w - 4.0 - 10.0, n.y, 10.0, n.h), sign, T11, ink, Align::Right);
    }
    let c = cell(z, 4, 3, d + 66.0).inset2(4.0, 0.0);
    show_acts(ui, p, "hdr_global", None, |ui, desc, v| ColorWheel::zone(desc).show(ui, c, v));
}
/// Components of a vector parameter as one parameter: the first is shown, all take the value. `soft` replaces the slider range.
#[allow(clippy::too_many_arguments)]
pub fn component(ui: &mut Ui, p: &mut Params, r: Rect, id: &str, comps: &[usize], name: &str, soft: Option<(f32, f32)>, look: ParamLook) {
    let Some(i) = p.index(id) else { return };
    let comp = comps[0];
    let acts = {
        let d = p.desc(i);
        let v = p.value(i);
        let key = format!("{id}.{comp}");
        let addr = format!("{}[{comp}]", v.addr);
        let mut f = ParamDesc { id: &key, name, kind: ParamKind::Float, def: [d.def[comp], 0.0, 0.0, 0.0], animatable: look == ParamLook::Row, ..d };
        if let Some((lo, hi)) = soft {
            (f.smin, f.smax) = (lo, hi);
        } else if matches!(look, ParamLook::Inline | ParamLook::Strip) {
            f.decimals = Some(1);
        }
        let one = ParamVal { v: [v.v[comp], 0.0, 0.0, 0.0], addr: &addr, ..v };
        ui.param_at(r, &f, &one, look)
    };
    let full = p.value(i).v;
    let mask = comps.iter().fold(0, |m, c| m | 1 << c);
    for a in acts {
        let a = match a {
            ParamAct::Set { v, delta, phase, .. } => {
                let (mut n, mut dl) = (full, delta.map(|_| [0.0; 4]));
                for c in comps {
                    n[*c] = v[0];
                    if let (Some(x), Some(y)) = (dl.as_mut(), delta) {
                        x[*c] = y[0];
                    }
                }
                ParamAct::Set { v: n, comps: mask, delta: dl, phase }
            }
            ParamAct::Reset => {
                let mut n = full;
                for c in comps {
                    n[*c] = p.desc(i).def[*c];
                }
                ParamAct::Set { v: n, comps: mask, delta: None, phase: EditPhase::Once }
            }
            a => a,
        };
        p.act(i, a);
    }
}
fn bars(ui: &mut Ui, p: &mut Params, z: Rect) {
    let t = ui.theme;
    let list = [(3, "Y", t.ch_y), (0, "R", t.ch_r), (1, "G", t.ch_g), (2, "B", t.ch_b)];
    for (i, (id, neutral, _, per)) in WHEELS.iter().enumerate() {
        let c = cell(z, 4, i, z.h - 8.0).inset2(8.0, 0.0);
        show_acts(ui, p, id, None, |ui, desc, v| BarGroup::new(desc, &list, *neutral, per * 2.0).show(ui, c, v));
    }
}
fn mixer(ui: &mut Ui, p: &mut Params, z: Rect) {
    let t = ui.theme;
    let list = [(0, "R", t.ch_r), (1, "G", t.ch_g), (2, "B", t.ch_b)];
    let mono = p.v("mix_mono")[0] > 0.5;
    let rows: &[&str] = if mono { &["mix_r"] } else { &["mix_r", "mix_g", "mix_b"] };
    for (i, id) in rows.iter().enumerate() {
        let c = cell(z, 4, i, z.h - 8.0).inset2(10.0, 0.0);
        show_acts(ui, p, id, None, |ui, desc, v| BarGroup::new(desc, &list, 0.0, 0.01).range(-2.0, 2.0).mark(1.0).show(ui, c, v));
    }
    let mut c = cell(z, 4, 3, 3.0 * dim::ROW);
    for id in ["mix_mono", "mix_preserve"] {
        let r = c.cut_t(dim::ROW);
        show(ui, p, r, id, ParamLook::Inline, None);
    }
    // two outputs exchange their rows
    let r = c.cut_t(dim::ROW).inset2(8.0, 2.0);
    for (i, (id, _, text)) in SWAPS.iter().enumerate() {
        let w = (r.w / 3.0).floor();
        Button::cmd(id).short(text).small().at(rect(r.x + w * i as f32, r.y, w - 4.0, r.h)).show(ui);
    }
}
/// The limits between shadow, midtone and highlight of the log wheels: one track, two slits, numbers at the ends.
fn log_range(ui: &mut Ui, p: &mut Params, r: Rect) {
    let t = ui.theme;
    let (lo, hi) = (p.v("log_low_range")[0], p.v("log_high_range")[0]);
    let mut b = r.inset2(0.0, 2.0);
    b.cut_l(8.0);
    let name = pn_ui::i18n::tr("desk.ranges").text;
    let nw = ui.draw.text.width(name, T11).ceil();
    let label = b.cut_l(nw);
    ui.draw.text_in(label, name, T11, t.text_3, Align::Left);
    // narrow cells keep room for the track
    let wide = r.w > 220.0;
    let w = if wide { 46.0 } else { 44.0 };
    let (a, e) = (b.cut_l(w), b.cut_r(w));
    let tr = ui.draw.snap_rect(b.inset2(if wide { 10.0 } else { 3.0 }, (b.h - 8.0) * 0.5));
    let col = t.line_firm;
    let hx = ui.draw.snap(r.r());
    let hair = ui.draw.hair();
    ui.draw.rect(rect(hx, r.cy() - 7.0, hair, 14.0), col);
    ui.draw.rrect(tr, 2.0, t.bg_well);
    let x = |u: f32| tr.x + u.clamp(0.0, 1.0) * tr.w;
    ui.draw.rect(rect(x(lo), tr.y, (x(hi) - x(lo)).max(0.0), tr.h), t.bg_on);
    for (id, key, u, box_, other) in [("log_low_range", "low", lo, a, hi), ("log_high_range", "high", hi, e, lo)] {
        let hit = rect(x(u) - 10.0, b.y, 20.0, b.h);
        show_acts(ui, p, id, None, |ui, d, v| {
            ui.param_frame(hit, d, v, |ui, c| {
                let hid = ui.id_of(key);
                let o = ui.interact(hit, hid, Sense::CLICK | Sense::DRAG | Sense::VALUE).cursor(ui, Cursor::ResizeH);
                c.take(ui, &o);
                let step = 0.05;
                let land = move |u: f32| (u / step).round() * step;
                let (l, h) = if key == "low" { (d.min, other) } else { (other, d.max) };
                let spec = DragSpec { per_pt: 1.0 / tr.w.max(1.0), vertical: false, lo: l.min(u), hi: h.max(u), capture: false, land: &land, step_speed: 1.0 };
                if let Some((n, phase)) = ui.unit_drag(&o, u, &spec) {
                    let n = (n * 10_000.0).round() / 10_000.0;
                    c.acts.push(ParamAct::Set { v: [n, 0.0, 0.0, 0.0], comps: 1, delta: v.mixed.then_some([n - u, 0.0, 0.0, 0.0]), phase });
                }
                let drag = ui.value_dragging(&o);
                let ink = if !ui.is_enabled() {
                    t.text_4
                } else if drag {
                    t.accent
                } else if o.hovered || c.subject {
                    t.text_1
                } else {
                    t.text_2
                };
                ui.draw.slit(vec2(x(u), tr.cy()), 5.0, 18.0, ink, Some((ui.draw.hair(), t.bg_app)));
                if drag {
                    ui.drag_plate(&format!("{}  {}", d.name, num!("{u:.3}")), false);
                }
                ui.node(hid, key, hit, Role::Slider, d.name, |n| {
                    n.value(num!("{u:.3}"));
                    n.addr = v.addr.into();
                    n.reset = true;
                });
            })
        });
        show(ui, p, box_, id, ParamLook::Inline, Some(pn_ui::i18n::tr(if key == "low" { "desk.low" } else { "desk.high" }).text));
    }
}
