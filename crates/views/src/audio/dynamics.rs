//! Dynamics graphs (C-49): transfer curves of the gate, compressor and limiter with live levels, the gain history of ducking. A handle is
//! an editor of a parameter; the rows of the same parameters stand underneath.
use super::*;
use crate::params::Params;
use pn_audio::dsp::dynamics::CompParams;
use pn_ui::core::value::DragSpec;
use pn_ui::prelude::*;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Unit {
    Gate,
    Compressor,
    Limiter,
}
impl Unit {
    /// Parameter group and switch.
    pub fn group(self) -> &'static str {
        ["gate", "compressor", "limiter"][self as usize]
    }
    /// Lowest level of the scale: what a gate leaves over lies far below.
    pub fn lo(self) -> f32 {
        if self == Unit::Gate { -90.0 } else { -60.0 }
    }
    /// Place of an input and an output level, both dBFS.
    pub fn at(self, r: Rect, x: f32, y: f32) -> Vec2 {
        let lo = self.lo();
        let k = |v: f32| (v.clamp(lo, 0.0) - lo) / -lo;
        vec2(r.x + k(x) * r.w, r.b() - k(y) * r.h)
    }
}
/// Output level of a unit for an input level, both dBFS.
pub fn transfer(u: Unit, x: f32, v: &dyn Fn(&str) -> f32) -> f32 {
    match u {
        Unit::Gate => {
            if x >= v("gate_threshold") {
                x
            } else {
                x - v("gate_range")
            }
        }
        Unit::Compressor => {
            let c = comp(v);
            // parallel: the dry part is mixed in
            let wet = 10f32.powf((x - c.reduction(x)) / 20.0);
            let dry = 10f32.powf(x / 20.0);
            20.0 * (dry + (wet - dry) * c.mix).max(1e-6).log10() + c.makeup
        }
        Unit::Limiter => x.min(v("lim_ceiling")),
    }
}
fn comp(v: &dyn Fn(&str) -> f32) -> CompParams {
    CompParams {
        threshold: v("comp_threshold"),
        ratio: v("comp_ratio"),
        knee: v("comp_knee"),
        attack: v("comp_attack"),
        release: v("comp_release"),
        makeup: v("comp_makeup"),
        mix: v("comp_mix") * 0.01,
    }
}
/// A level as a value: −80 is a number here, not silence.
pub(super) fn level_text(v: f32, digits: usize) -> String {
    num!("{v:.digits$}").replace('-', "−")
}
/// Room of the gain-reduction meter beside the graph.
pub const METER: f32 = 46.0;
/// Transfer graph, at most 1.6:1, with its gain-reduction meter in `r`; handles report through `p`.
pub fn graph(ui: &mut Ui, r: Rect, u: Unit, p: &mut Params, on: bool, l: Option<&Levels>) {
    // (signals are judged here)
    ui.picture_well(r, |ui| graph_drawn(ui, r, u, p, on, l))
}
fn graph_drawn(ui: &mut Ui, r: Rect, u: Unit, p: &mut Params, on: bool, l: Option<&Levels>) {
    let t = ui.theme;
    let hair = ui.draw.hair();
    let g = rect(r.x, r.y, (r.w - METER).min(r.h * 1.6).floor(), r.h);
    let vals: std::collections::HashMap<String, f32> =
        ["gate_threshold", "gate_range", "comp_threshold", "comp_ratio", "comp_knee", "comp_attack", "comp_release", "comp_makeup", "comp_mix", "lim_ceiling"]
            .into_iter()
            .map(|k| (k.to_string(), p.v(k)[0]))
            .collect();
    let v = |k: &str| vals.get(k).copied().unwrap_or(0.0);
    let lo = u.lo();
    let pt = |g: Rect, x: f32, y: f32| u.at(g, x, y);
    ui.push_scope(("dynamics", u.group()));
    ui.draw.rect(g, t.bg_well);
    ui.draw.push_clip(g);
    for k in 1..(-lo / 10.0) as i32 {
        let d = k as f32 * -10.0;
        ui.draw.hline(g.x, pt(g, 0.0, d).y, g.w, t.grat_2);
        ui.draw.vline(pt(g, d, 0.0).x, g.y, g.h, t.grat_2);
        // a label that the handle of the floor stands on is left out
        let y = pt(g, 0.0, d).y;
        let covered = u == Unit::Gate && (pt(g, 0.0, v("gate_threshold") - v("gate_range")).y - (y - 7.0)).abs() < 14.0;
        if k % 2 == 0 && !covered {
            ui.draw.text_in(rect(g.x + 3.0, y - 13.0, 26.0, 12.0), &level_text(d, 0), N10, t.grat_text, Align::Left);
        }
    }
    ui.draw.line(pt(g, lo, lo), pt(g, 0.0, 0.0), hair, t.grat_1);
    let n = 96;
    let mut xs: Vec<f32> = (0..=n).map(|i| lo + i as f32 * -lo / n as f32).collect();
    if u == Unit::Gate {
        // its step is upright
        xs.extend([v("gate_threshold") - 0.001, v("gate_threshold")]);
        xs.sort_by(f32::total_cmp);
    }
    let curve: Vec<Vec2> = xs.iter().map(|x| pt(g, *x, transfer(u, *x, &v))).collect();
    let ink = if on { t.text_1 } else { t.text_4 };
    ui.draw.polyline(&curve, 1.5, ink, false);
    let (th, param) = match u {
        Unit::Gate => (v("gate_threshold"), "gate_threshold"),
        Unit::Compressor => (v("comp_threshold"), "comp_threshold"),
        Unit::Limiter => (v("lim_ceiling"), "lim_ceiling"),
    };
    if u == Unit::Compressor {
        let k = v("comp_knee") * 0.5;
        let knee: Vec<Vec2> = xs.iter().filter(|x| (**x - th).abs() <= k).map(|x| pt(g, *x, transfer(u, *x, &v))).collect();
        if knee.len() > 1 {
            ui.draw.polyline(&knee, 2.0, ink, false);
        }
    }
    if u == Unit::Gate {
        let f = pt(g, th, th - v("gate_range"));
        ui.draw.dashed(vec2(g.x, f.y), f, hair, t.text_3, 3.0, 3.0, 0.0);
    }
    if u == Unit::Limiter {
        let y = pt(g, 0.0, th).y;
        ui.draw.hline(g.x, y, g.w, t.warn);
    }
    let tx = pt(g, th, 0.0).x;
    ui.draw.dashed(vec2(tx, g.y), vec2(tx, g.b()), hair, t.text_3, 3.0, 3.0, 0.0);
    // where the sound is now, with 300 ms of where it was
    if let Some(l) = l.filter(|_| on) {
        let gr = match u {
            Unit::Gate => l.gate,
            Unit::Compressor => l.comp,
            Unit::Limiter => l.limit,
        };
        let now = ui.time();
        for (at, lv) in &l.trail {
            let x = (lv + gr).min(0.0);
            if x > lo {
                let a = 1.0 - ((now - at) / 0.3).clamp(0.0, 1.0) as f32;
                ui.draw.circle(pt(g, x, transfer(u, x, &v)), 1.0, t.accent.alpha(a * 0.8));
            }
        }
        if let Some((_, lv)) = l.trail.back() {
            let x = (lv + gr).min(0.0);
            if x > lo {
                ui.draw.circle(pt(g, x, transfer(u, x, &v)), 2.5, t.accent);
            }
        }
    }
    ui.draw.pop_clip();
    // handles
    let mut acts: Vec<(&'static str, ParamAct)> = vec![];
    pull::graph(ui, g, u, p, &v, &mut acts);
    handle(ui, p, param, rect(tx - 8.0, g.b() - 16.0, 16.0, 16.0), false, -lo / g.w, &mut acts, |ui, r, hot| {
        let c = if hot { t.text_1 } else { t.text_2 };
        ui.draw.slit(vec2(r.cx(), r.cy()), 5.0, 14.0, c, None);
    });
    if u == Unit::Compressor {
        // ratio: the height of the curve at 0 dB
        let end = pt(g, 0.0, transfer(u, 0.0, &v));
        handle(ui, p, "comp_ratio", rect(g.r() - 14.0, end.y - 7.0, 14.0, 14.0), true, 0.0, &mut acts, |ui, r, hot| {
            let b = rect(r.cx() - 4.5, r.cy() - 4.5, 9.0, 9.0);
            ui.draw.boxed(b, &BoxStyle::new(if hot { t.bg_hover } else { t.bg_raised }).border(1.0, t.text_2));
        });
    }
    if u == Unit::Gate {
        let f = pt(g, th, th - v("gate_range"));
        handle(ui, p, "gate_range", rect(g.x + 2.0, f.y - 7.0, 14.0, 14.0), true, lo / g.h, &mut acts, |ui, r, hot| {
            let b = rect(r.cx() - 4.5, r.cy() - 4.5, 9.0, 9.0);
            ui.draw.boxed(b, &BoxStyle::new(if hot { t.bg_hover } else { t.bg_raised }).border(1.0, t.text_2));
        });
    }
    for (k, a) in acts {
        p.push(k, a);
    }
    let gr = l.map_or((0.0, 0.0), |l| match u {
        Unit::Gate => (l.gate, l.gate),
        Unit::Compressor => (l.comp, l.comp),
        Unit::Limiter => (l.limit, l.limit),
    });
    meter(ui, rect(g.r() + 10.0, g.y, METER - 14.0, g.h), gr.0, gr.1.max(l.map_or(0.0, |l| if u == Unit::Compressor { l.held.min(24.0) } else { 0.0 })));
    let label = tr(match u {
        Unit::Gate => "audio.gate",
        Unit::Compressor => "audio.compressor",
        Unit::Limiter => "audio.limiter",
    })
    .text;
    ui.node(pn_ui::prelude::Id::NONE, "transfer", g, Role::Canvas, label, |_| {});
    ui.pop_scope();
}
/// A parameter that is dragged on a graph. `per_pt`: units per point (horizontal) or per point upwards (vertical); 0 = by the ratio law.
fn handle(ui: &mut Ui, p: &Params, id: &'static str, r: Rect, vertical: bool, per_pt: f32, acts: &mut Vec<(&'static str, ParamAct)>, draw: impl FnOnce(&mut Ui, Rect, bool)) {
    let Some(i) = p.index(id) else { return };
    let d = p.desc(i);
    let v = p.value(i);
    let out = ui.param_frame(r, &d, &v, |ui, c| {
        let hid = ui.id_of("handle");
        let o = ui.interact(r, hid, Sense::CLICK | Sense::DRAG);
        c.take(ui, &o);
        let o = o.cursor(ui, if vertical { Cursor::ResizeV } else { Cursor::ResizeH });
        draw(ui, r, o.hovered || o.held || c.subject);
        // the ratio is dragged as the output level at full scale: 1 − 1/ratio of the overshoot
        let (lo, hi) = (d.min, d.max);
        let to = |x: f32| if per_pt == 0.0 { 1.0 / x.max(1.0) } else { x };
        let from = |u: f32| if per_pt == 0.0 { (1.0 / u.clamp(1.0 / hi, 1.0)).clamp(lo, hi) } else { u.clamp(lo, hi) };
        let k = if per_pt == 0.0 { 1.0 / 120.0 } else { per_pt };
        let spec = DragSpec { per_pt: k, vertical, lo: -1e6, hi: 1e6, capture: false, land: &|v| v, step_speed: 1.0 };
        if let Some((u, phase)) = ui.unit_drag(&o, to(v.v[0]), &spec) {
            let m = ui.input.mods;
            let mut x = from(u);
            if grammar::stepped(m) && per_pt != 0.0 {
                x = (x / 3.0).round() * 3.0;
            }
            let x = (x * 100.0).round() / 100.0;
            if phase != EditPhase::Cancel {
                ui.drag_plate(&format!("{} {} {}", d.name, level_text(x, 1), d.unit), false);
            }
            c.acts.push(ParamAct::Set { v: [x, 0.0, 0.0, 0.0], comps: 1, delta: None, phase });
        }
    });
    acts.extend(out.into_iter().map(|a| (id, a)));
}
/// Gain reduction from the top, 0 to −24 dB, with a hold line.
pub fn meter(ui: &mut Ui, r: Rect, gr: f32, held: f32) {
    let t = ui.theme;
    let b = rect(r.x, r.y, 8.0, r.h);
    ui.draw.rect(b, t.bg_scope);
    let y = |d: f32| (d / 24.0).clamp(0.0, 1.0) * b.h;
    if gr > 0.05 {
        ui.draw.rect(rect(b.x, b.y, b.w, y(gr)), t.meter_hi);
    }
    if held > 0.05 {
        ui.draw.rect(rect(b.x, ui.draw.snap(b.y + y(held)), b.w, 2.0), t.meter_hold);
    }
    for d in [0.0, 6.0, 12.0, 18.0, 24.0] {
        let cy = (b.y + y(d)).clamp(b.y + 5.0, b.b() - 5.0);
        let n = if d == 0.0 { "0".to_string() } else { db_text(-d, 0) };
        ui.draw.text_in(rect(b.r() + 1.0, cy - 7.0, 23.0, 14.0), &n, N10, t.text_3, Align::Right);
    }
    ui.node(pn_ui::prelude::Id::NONE, "reduction", b, Role::Meter, tr("audio.gr").text, |n| {
        n.value(num!("{gr:.1} dB"));
        n.min_hit = 4.0;
    });
}
/// Gain of the last five seconds and the name of the source.
pub fn ducking(ui: &mut Ui, r: Rect, l: Option<&Levels>, source: &str, p: &mut Params) {
    // (signals are judged here)
    ui.picture_well(r, |ui| ducking_drawn(ui, r, l, source, p))
}
fn ducking_drawn(ui: &mut Ui, r: Rect, l: Option<&Levels>, source: &str, p: &mut Params) {
    let t = ui.theme;
    let amount = p.v("duck_amount")[0];
    let g = rect(r.x, r.y, r.w - 30.0, r.h);
    ui.push_scope("duck");
    ui.draw.rect(g, t.bg_well);
    // the scale stays while the line is pulled
    let top = pull::frozen(ui).map_or(amount.max(12.0), |per| per * (g.h - 8.0));
    let y = |d: f32| g.y + 4.0 + (d / top).clamp(0.0, 1.0) * (g.h - 8.0);
    for k in 0..=2 {
        let d = top * k as f32 / 2.0;
        ui.draw.hline(g.x, y(d), g.w, if k == 0 { t.grat_1 } else { t.grat_2 });
        let n = if k == 0 { "0".to_string() } else { db_text(-d, 0) };
        ui.draw.text_in(rect(g.r() + 2.0, y(d) - 7.0, 26.0, 14.0), &n, N10, t.text_3, Align::Right);
    }
    let dash = y(amount);
    ui.draw.dashed(vec2(g.x, dash), vec2(g.r(), dash), ui.draw.hair(), t.text_3, 3.0, 3.0, 0.0);
    let mut pts: Vec<Vec2> = vec![];
    if let Some(l) = l {
        let now = ui.time();
        pts = l.ducks.iter().map(|(at, d)| vec2(g.r() - ((now - at) / 5.0).clamp(0.0, 1.0) as f32 * g.w, y(*d))).collect();
        if pts.len() > 1 {
            ui.draw.polyline(&pts, 1.5, t.text_1, false);
        }
    }
    let mut acts = vec![];
    pull::duck(ui, g, p, dash, &pts, top / (g.h - 8.0), &mut acts);
    for (k, a) in acts {
        p.push(k, a);
    }
    ui.pop_scope();
    ui.draw.text_in(rect(g.x + 6.0, g.b() - 18.0, g.w - 12.0, 14.0), source, T10, t.text_2, Align::Left);
    ui.node(pn_ui::prelude::Id::NONE, "ducking", g, Role::Canvas, tr("audio.ducking").text, |n| {
        n.value(source.to_string());
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_curves() {
        let v = |k: &str| match k {
            "comp_threshold" => -20.0,
            "comp_ratio" => 4.0,
            "comp_knee" => 0.0,
            "comp_mix" => 100.0,
            "comp_makeup" => 3.0,
            "gate_threshold" => -40.0,
            "gate_range" => 20.0,
            "lim_ceiling" => -1.0,
            _ => 0.0,
        };
        assert!((transfer(Unit::Compressor, -30.0, &v) + 27.0).abs() < 0.01);
        assert!((transfer(Unit::Compressor, 0.0, &v) + 12.0).abs() < 0.05, "{}", transfer(Unit::Compressor, 0.0, &v));
        assert_eq!((transfer(Unit::Gate, -39.0, &v), transfer(Unit::Gate, -41.0, &v)), (-39.0, -61.0));
        assert_eq!((transfer(Unit::Limiter, -10.0, &v), transfer(Unit::Limiter, 0.0, &v)), (-10.0, -1.0));
    }
}
