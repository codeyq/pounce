//! Rows for the outlines that an effect, or the picture of a clip, is limited to: how each joins those before it, its soft band, how much wider than its
//! points it is and how much it counts; and how much all of them count together.
use super::grid::Grid;
use crate::session::Session;
use pn_base::Id as ObjId;
use pn_base::{Rect, Time, rect};
use pn_model::vector::{EXPAND, ShapeOp, VShape};
use pn_model::{Effect, schemas};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("outlines.one", "Outline {n}", "轮廓 {n}"),
    ("outlines.join", "Joins", "与前面"),
    ("outlines.add", "Add", "相加"),
    ("outlines.subtract", "Subtract", "减去"),
    ("outlines.intersect", "Intersect", "相交"),
    ("outlines.exclude", "Exclude", "排除"),
    ("outlines.feather", "Feather", "羽化"),
    ("outlines.inside", "Inside", "内侧"),
    ("outlines.outside", "Outside", "外侧"),
    ("outlines.expand", "Expand", "扩展"),
    ("outlines.opacity", "Opacity", "不透明度"),
    ("outlines.all", "All outlines", "全部轮廓"),
    ("outlines.invert", "Invert", "反转"),
    ("outlines.on", "Enabled", "启用"),
];
const JOINS: [(ShapeOp, &str, &str); 4] =
    [(ShapeOp::Add, "add", "outlines.add"), (ShapeOp::Subtract, "subtract", "outlines.subtract"), (ShapeOp::Intersect, "intersect", "outlines.intersect"), (ShapeOp::Exclude, "exclude", "outlines.exclude")];

/// `owner`: the clip that the effect is of (0: of a track or of the timeline).
pub fn rows(g: &mut Grid, ui: &mut Ui, s: &mut Session, e: &Effect, owner: ObjId) {
    if e.masks.is_empty() || !g.find.is_empty() || g.modified {
        return;
    }
    let local = |t: Time| s.clip_ref(owner).map_or(t, |c| c.local_time(t));
    let now = local(s.f.t);
    let here = s.clip_ref(owner).is_none_or(|c| c.contains(s.f.t));
    ui.push_scope(("outlines", e.id));
    for (i, m) in e.masks.iter().enumerate() {
        ui.scope(("outline", m.id), |ui| one(g, ui, s, e, i, m, now, here));
    }
    // all of them together
    let w = schemas::window();
    let keyed = e.mask_params.animated("opacity");
    let v = e.mask_params.float(w, "opacity", now) * 100.0;
    let d = ParamDesc { name: tr("outlines.all").text, unit: "%", decimals: Some(0), animatable: true, help: tr("outlines.opacity").text, ..ParamDesc::float("opacity", "").range(0.0, 100.0).def(100.0) };
    let addr = format!("fx:{}.outlines.opacity", e.id);
    let at_key = e.mask_params.keys("opacity").is_some_and(|k| k.iter().any(|k| (k.t - now).abs() < Time::SECOND / 1000));
    let pv = ParamVal { addr: &addr, reason: g.reason.as_deref(), key: key_state(keyed, at_key), ..ParamVal::scalar(v) };
    let label = format!("{} · {}", tr("outlines.all").text, tr("outlines.opacity").text);
    let place = |x: Value, key: bool| {
        let mut a = json!({"op": "place", "target": format!("fx:{}", e.id), "values": {"opacity": x}});
        if key {
            (a["key"], a["at"]) = (json!(true), json!("playhead"));
        }
        a
    };
    for a in ui.param_row(&d, &pv) {
        match a {
            ParamAct::Set { v, phase, .. } => s.set(ui, phase, &label, "mask", place(json!(v[0] / 100.0), keyed)),
            ParamAct::Reset => {
                s.run(ui, "mask", with_label(place(json!(1.0), keyed), &label));
            }
            ParamAct::Key if here => {
                s.run(ui, "mask", with_label(place(json!(v / 100.0), true), &label));
            }
            _ => {}
        }
    }
    ui.space(4.0);
    ui.pop_scope();
}
fn with_label(mut a: Value, label: &str) -> Value {
    a["label"] = json!(label);
    a
}
fn key_state(animated: bool, at: bool) -> KeyState {
    match (animated, at) {
        (false, _) => KeyState::None,
        (true, true) => KeyState::On,
        (true, false) => KeyState::Between,
    }
}
#[allow(clippy::too_many_arguments)]
fn one(g: &mut Grid, ui: &mut Ui, s: &mut Session, e: &Effect, i: usize, m: &VShape, now: Time, here: bool) {
    let t = ui.theme;
    let name = if m.name.is_empty() { trf("outlines.one", &[("n", &(i + 1).to_string())]) } else { m.name.clone() };
    let args = |more: Value| {
        let mut a = json!({"op": "set", "target": format!("fx:{}", e.id), "shape": m.id.to_string()});
        for (k, v) in more.as_object().into_iter().flatten() {
            a[k] = v.clone();
        }
        a
    };
    let label = |what: &'static str| format!("{} · {name}", tr(what).text);
    // its name, on and off, inverted, gone
    let mut r = ui.alloc_fill(24.0).inset2(dim::PAD, 0.0);
    let b = |r: &mut Rect| {
        let x = r.cut_r(22.0).mid_strip(dim::CTL_S);
        r.cut_r(2.0);
        x
    };
    if IconButton::new("trash", Caption::keyed("remove", tr("desk.remove").text)).small().at(b(&mut r)).show(ui).clicked {
        s.run(ui, "mask", json!({"op": "delete", "target": format!("fx:{}", e.id), "shape": m.id.to_string(), "label": label("desk.remove")}));
    }
    if IconButton::new("invert", Caption::keyed("invert", tr("outlines.invert").text)).on(m.invert).small().at(b(&mut r)).show(ui).clicked {
        s.run(ui, "mask", with_label(args(json!({"invert": !m.invert})), &label("outlines.invert")));
    }
    if IconButton::new("power", Caption::keyed("on", tr("outlines.on").text)).on(!m.off).small().at(b(&mut r)).show(ui).clicked {
        s.run(ui, "mask", with_label(args(json!({"enabled": m.off})), &label("outlines.on")));
    }
    ui.draw.text_elided(rect(r.x, r.y, r.w, r.h), &name, T11.weight(600), if m.off { t.text_3 } else { t.text_2 }, Align::Left, Elide::Middle);
    // how it joins those before it: what the pointer is over is seen
    if i > 0 {
        let names = JOINS.map(|j| tr(j.2).text);
        let items: Vec<Choice> = JOINS.iter().zip(names).map(|(j, n)| Choice::new(j.1, n)).collect();
        let row = ui.alloc_fill(dim::ROW);
        let v = super::grid::labelled(ui, row, tr("outlines.join").text);
        let mut k = JOINS.iter().position(|j| j.0 == m.op).unwrap_or(0);
        let mut hover = None;
        let o = Dropdown::new(Caption::keyed("join", tr("outlines.join").text), &items).at(v.mid_strip(dim::CTL)).show_preview(ui, &mut k, &mut hover);
        let l = |k: usize| format!("{} · {}", label("outlines.join"), names[k]);
        if let Some(h) = hover {
            s.hover_choice(ui, &l(h), &format!("outline.join.{}", m.id), "mask", args(json!({"op_with": JOINS[h].1})), None);
        }
        if o.changed {
            s.run(ui, "mask", with_label(args(json!({"op_with": JOINS[k].1})), &l(k)));
        }
    }
    let reason = g.reason.clone();
    let mut row = |ui: &mut Ui, s: &mut Session, d: ParamDesc, v: ParamVal, f: &dyn Fn([f32; 4]) -> Value, rest: [f32; 4]| {
        let addr = format!("fx:{}.outline{}.{}", e.id, m.id, d.id);
        let pv = ParamVal { addr: &addr, reason: reason.as_deref(), ..v };
        let l = format!("{} · {name}", d.name);
        let keyed = pv.key != KeyState::None;
        let put = |x: [f32; 4], key: bool| {
            let mut a = args(f(x));
            if key {
                (a["key"], a["at"]) = (json!(true), json!("playhead"));
            }
            a
        };
        for a in ui.param_row(&d, &pv) {
            match a {
                ParamAct::Set { v, phase, .. } => s.set(ui, phase, &l, "mask", put(v, keyed)),
                ParamAct::Reset => {
                    s.run(ui, "mask", with_label(put(rest, keyed), &l));
                }
                ParamAct::Key if here && d.animatable => {
                    s.run(ui, "mask", with_label(put(pv.v, true), &l));
                }
                _ => {}
            }
        }
    };
    let pts = m.at(now);
    let f = pts.first().map_or([0.0; 2], |p| p.feather);
    let mixed = pts.iter().any(|p| p.feather != f);
    let names = [tr("outlines.inside").text, tr("outlines.outside").text, "", ""];
    let px = |x: f32| (x * 10.0).round() / 10.0;
    row(
        ui,
        s,
        ParamDesc { name: tr("outlines.feather").text, unit: "px", decimals: Some(1), min: 0.0, max: 10_000.0, smin: 0.0, smax: 200.0, comp_names: &["I", "O", "", ""], help: names[0], ..ParamDesc::vec2("feather", "") },
        ParamVal { mixed, ..ParamVal::new([f[0], f[1], 0.0, 0.0]) },
        &|v| json!({"feather": [px(v[0]), px(v[1])]}),
        [0.0; 4],
    );
    // (an outline that changes over time has it in each of its states)
    let at_key = m.states.iter().any(|x| (x.t - now).abs() < Time::SECOND / 1000);
    row(
        ui,
        s,
        ParamDesc { name: tr("outlines.expand").text, unit: "px", decimals: Some(1), min: -EXPAND, max: EXPAND, smin: -200.0, smax: 200.0, animatable: true, ..ParamDesc::float("expand", "") },
        ParamVal { key: key_state(m.animated(), at_key), ..ParamVal::scalar(m.expand_at(now)) },
        &|v| json!({"expand": px(v[0])}),
        [0.0; 4],
    );
    row(
        ui,
        s,
        ParamDesc { name: tr("outlines.opacity").text, unit: "%", decimals: Some(0), ..ParamDesc::float("shape_opacity", "").range(0.0, 100.0).def(100.0) },
        ParamVal::scalar(m.opacity * 100.0),
        &|v| json!({"opacity": v[0] / 100.0}),
        [100.0, 0.0, 0.0, 0.0],
    );
}
