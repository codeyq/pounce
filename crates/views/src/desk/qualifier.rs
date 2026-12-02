//! Qualifier (C-31): ranges of hue, saturation and luma (or of the channels) that make a key, picked in the viewer.
use super::pick::{Mode, Taker};
use super::primary::component;
use super::source::NodeInput;
use super::{show, show_acts};
use crate::objects::Obj;
use crate::params::Params;
use crate::session::Session;
use pn_commands::key_pick::{Pick, Ranges};
use pn_model::params::num;
use pn_ui::i18n::Tr;
use pn_ui::prelude::*;
use serde_json::{Value, json};

fn ranges(p: &Params) -> Ranges {
    Ranges::of(|i| p.v(i))
}
/// Columns of the bay: the strips, and the finishing rows beside or below them.
pub fn body(ui: &mut Ui, s: &mut Session, p: &mut Params, input: Option<&NodeInput>, area: Rect) {
    let th = ui.theme;
    let mut r = area.inset2(dim::PAD, 0.0);
    // Row of buttons.
    let head = r.cut_t(28.0);
    let names = area.w >= 420.0;
    ui.row_in(head, |ui| {
        ui.gap(4.0);
        let key = s.pick.active(ui) && s.pick.taker == Taker::Qualifier;
        let shown = ui.input.mods;
        let mode = s.pick.armed.unwrap_or(if shown.shift() { Mode::Add } else if shown.cmd() { Mode::Remove } else { Mode::Replace });
        let reason = ui.cmds.reason("pick.color").map(str::to_string);
        let mut press = |ui: &mut Ui, m: Mode, icon: &'static str, name: Tr| {
            let on = key && mode == m;
            let o = if names { Button::new(name).icon(icon).small().on(on).unavailable(reason.as_deref()).show(ui) } else { IconButton::new(icon, name).on(on).unavailable(reason.as_deref()).show(ui) };
            if o.clicked {
                s.pick.armed = if s.pick.armed == Some(m) { None } else { Some(m) };
                s.pick.taker = Taker::Qualifier;
            }
        };
        press(ui, Mode::Replace, "eyedropper", tr("desk.pick"));
        press(ui, Mode::Add, "eyedropper_add", tr("desk.pick_add"));
        press(ui, Mode::Remove, "eyedropper_sub", tr("desk.pick_sub"));
        let key_on = ui.cmds.is_on("viewer.key");
        if names {
            Button::cmd("viewer.key").icon("matte").small().on(key_on).show(ui);
        } else {
            IconButton::cmd("viewer.key").on(key_on).show(ui);
        }
    });
    r.cut_t(2.0);
    let two = r.w >= 400.0;
    let mut left = r;
    let right = if two {
        let w = if r.w >= 620.0 { 260.0 } else { 178.0 };
        let x = left.cut_r(w);
        left.cut_r(12.0);
        Some(x)
    } else {
        None
    };
    ScrollArea::vertical("qualifier").show(ui, left, |ui| {
        ui.gap(0.0);
        // one label edge with the strips
        let mut line = ui.alloc_fill(dim::ROW);
        line.cut_l(2.0);
        show(ui, p, line, "qual_mode", ParamLook::Inline, None);
        ui.space(2.0);
        let m = ranges(p);
        let hist = |i: usize| input.map(|n| n.hist.key[i].as_slice());
        let mut strip = |ui: &mut Ui, id: &str, ramp: Ramp, h: Option<&[f32]>, name: Tr| {
            let r = ui.alloc_fill(RangeStrip::HEIGHT);
            show_acts(ui, p, id, Some(name.text), |ui, d, v| {
                let mut st = if id == "qual_hue" { RangeStrip::hue(d) } else { RangeStrip::band(d, ramp) };
                if let Some(h) = h {
                    st = st.histogram(h);
                }
                st.show(ui, r, v)
            });
            ui.space(2.0);
        };
        match m.mode {
            0 => {
                strip(ui, "qual_hue", Ramp::Hue, hist(0), tr("desk.q_hue"));
                strip(ui, "qual_sat", Ramp::Chroma(m.hue[0]), hist(1), tr("desk.q_sat"));
                strip(ui, "qual_lum", Ramp::Grey, hist(2), tr("desk.q_lum"));
            }
            1 => {
                for (i, (id, name)) in [("qual_r", "desk.q_r"), ("qual_g", "desk.q_g"), ("qual_b", "desk.q_b")].into_iter().enumerate() {
                    let c = [th.ch_r, th.ch_g, th.ch_b][i];
                    strip(ui, id, Ramp::To(rgb_scale(c, 0.6)), hist(3 + i), tr(name));
                }
            }
            3 => {
                for id in ["qual_space", "qual_size", "qual_soft", "qual_despill"] {
                    let r = ui.alloc_fill(dim::ROW);
                    show(ui, p, r, id, ParamLook::Row, None);
                }
            }
            _ => strip(ui, "qual_lum", Ramp::Grey, hist(2), tr("desk.q_lum")),
        }
        if right.is_none() {
            finish(ui, p);
        }
    });
    if let Some(x) = right {
        ScrollArea::vertical("finish").show(ui, x, |ui| {
            ui.gap(0.0);
            finish(ui, p);
        });
    }
}
fn rgb_scale(c: Color, k: f32) -> Color {
    Color { r: c.r * k, g: c.g * k, b: c.b * k, a: 1.0 }
}
/// Enable, invert and the clean-up of the key.
fn finish(ui: &mut Ui, p: &mut Params) {
    for id in ["qual_on", "qual_invert"] {
        let r = ui.alloc_fill(dim::ROW);
        show(ui, p, r, id, ParamLook::Row, None);
    }
    // in the order in which it is done
    for (i, name, hi) in [(0, "desk.q_denoise", 100.0), (1, "desk.q_black", 1.0), (2, "desk.q_white", 1.0)] {
        let r = ui.alloc_fill(dim::ROW);
        component(ui, p, r, "qual_clean", &[i], tr(name).text, Some((0.0, hi)), ParamLook::Row);
    }
    let r = ui.alloc_fill(dim::ROW);
    show(ui, p, r, "qual_grow", ParamLook::Row, None);
    let r = ui.alloc_fill(dim::ROW);
    component(ui, p, r, "qual_clean", &[3], tr("desk.q_blur").text, Some((0.0, 50.0)), ParamLook::Row);
    let r = ui.alloc_fill(dim::ROW);
    show(ui, p, r, "qual_inout", ParamLook::Row, None);
    for (i, name) in [(0, "desk.q_clip_low"), (1, "desk.q_clip_high")] {
        let r = ui.alloc_fill(dim::ROW);
        component(ui, p, r, "qual_clip", &[i], tr(name).text, Some((0.0, 1.0)), ParamLook::Row);
    }
}

// ------------------------------------------------------------------ picking
/// Colours were swept in the viewer: the command makes the key of them.
pub fn take(ui: &mut Ui, s: &mut Session, nodes: &[Obj], phase: EditPhase) {
    let nodes: Vec<&Obj> = nodes.iter().filter(|o| matches!(o, Obj::Node(..))).collect();
    let (Some(first), false) = (nodes.first(), s.pick.swept.is_empty()) else { return };
    let label = format!("{} · {}", ui.cmds.label("pick.color"), s.name(first));
    let way: Vec<[Value; 2]> = s.pick.swept.iter().map(|u| [num(u.x), num(u.y)]).collect();
    let mode = match s.pick.mode {
        Mode::Replace => Pick::Replace,
        Mode::Add => Pick::Add,
        Mode::Remove => Pick::Subtract,
    };
    let mut args = json!({"op": "pick", "node": s.addr(first), "points": way, "mode": mode.id()});
    if nodes.len() > 1 {
        args["targets"] = json!(nodes[1..].iter().map(|o| s.addr(o)).collect::<Vec<_>>());
    }
    // a clip that is not at the playhead is seen at its middle (`Input::get`)
    let here = match first {
        Obj::Node(c, _) => s.seq().and_then(|q| q.clip(*c)).is_none_or(|c| c.contains(s.f.t)),
        _ => true,
    };
    if here {
        args["at"] = json!("playhead");
    }
    s.set(ui, phase, &label, "grade", args);
}
