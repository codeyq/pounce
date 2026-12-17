//! Curves (C-29) and hue curves (C-30). The line drawn is the engine's own evaluation; points are objects of the one selection.
use super::source::{NodeInput, luma};
use super::primary::component;
use super::{Desk, cap, show};
use crate::desk::pick::Taker;
use crate::objects::Obj;
use crate::params::Params;
use crate::session::Session;
use pn_base::Id as ObjId;
use pn_model::{Curve, CurveKind, Curves};
use pn_ui::prelude::*;
use serde_json::json;
use std::sync::Arc;

pub const TONE: [(CurveKind, &str); 4] = [(CurveKind::Y, "y"), (CurveKind::R, "r"), (CurveKind::G, "g"), (CurveKind::B, "b")];
pub const HUE: [(CurveKind, &str, &str); 6] = [
    (CurveKind::HueHue, "hue_hue", "curve.hue_hue"),
    (CurveKind::HueSat, "hue_sat", "curve.hue_sat"),
    (CurveKind::HueLum, "hue_lum", "curve.hue_lum"),
    (CurveKind::LumSat, "lum_sat", "curve.lum_sat"),
    (CurveKind::SatSat, "sat_sat", "curve.sat_sat"),
    (CurveKind::SatLum, "sat_lum", "curve.sat_lum"),
];
#[derive(Default)]
pub struct State {
    pub channel: usize,
    pub together: bool,
    pub hue: usize,
    /// Points a pick added, so that a drag of the pick moves them instead of adding more.
    picked: Option<Curve>,
    /// Of a photo: how bright the codes of its node are seen, and of what that was found.
    seen: Option<(Of, Arc<Seen>)>,
}
/// The clip, its medium, how colours are shown.
type Of = (ObjId, Option<Arc<pn_model::MediaItem>>, pn_model::ColorSettings);
/// How bright a code of a node is seen: 0 is black, 1 is white. The curve of a photo has this scale, that of the histogram above it.
pub struct Seen(Vec<f32>);
impl Seen {
    const N: usize = 2048;
    /// `f`: of a code. (What is brighter than white goes on a little, so that every place of the scale is one code.)
    pub fn new(f: impl Fn(f32) -> f32) -> Seen {
        let mut top = f32::MIN;
        Seen((0..=Seen::N).map(|i| {
            let v = f(i as f32 / Seen::N as f32).clamp(0.0, 1.0);
            top = if v > top + 1e-6 { v } else { top + 1e-6 };
            top
        }).collect())
    }
    pub fn of(&self, code: f32) -> f32 {
        let p = code.clamp(0.0, 1.0) * Seen::N as f32;
        let i = (p as usize).min(Seen::N - 1);
        self.0[i] + (self.0[i + 1] - self.0[i]) * (p - i as f32)
    }
    pub fn code(&self, seen: f32) -> f32 {
        let i = self.0.partition_point(|v| *v <= seen).clamp(1, Seen::N) - 1;
        let k = (seen - self.0[i]) / (self.0[i + 1] - self.0[i]);
        (i as f32 + k.clamp(0.0, 1.0)) / Seen::N as f32
    }
    /// Heights of a histogram of codes (roots of what is there) on this scale.
    pub fn histogram(&self, h: &[f32]) -> Vec<f32> {
        let n = h.len();
        let mut v = vec![0f32; n];
        for (i, x) in h.iter().enumerate() {
            let at = |i: usize| self.of(i as f32 / n as f32).min(1.0) * n as f32;
            let (a, b) = (at(i), at(i + 1).max(at(i) + 1e-3));
            for k in a as usize..(b.ceil() as usize).min(n) {
                v[k] += x * x * ((b.min(k as f32 + 1.0) - a.max(k as f32)) / (b - a)).max(0.0)
            }
        }
        let mut inner: Vec<f32> = v[1..n - 1].to_vec();
        inner.sort_unstable_by(f32::total_cmp);
        let top = inner[inner.len() * 99 / 100].max(1e-9);
        v.iter().map(|x| (x / top).min(1.0).sqrt()).collect()
    }
}
/// Everything an editor of the target node's curves needs.
struct Target {
    owner: ObjId,
    node: ObjId,
    addrs: Vec<String>,
    /// As they are at the playhead.
    curves: Curves,
    /// They have keys: a change is one at the playhead.
    keyed: bool,
    name: String,
}
fn target(s: &Session, nodes: &[Obj]) -> Option<Target> {
    let Obj::Node(owner, node) = nodes.first()? else { return None };
    let addrs = nodes.iter().filter(|o| matches!(o, Obj::Node(..))).map(|o| s.addr(o)).collect();
    let n = s.node(*owner, *node);
    let t = s.clip_ref(*owner).map_or(s.f.t, |c| c.local_time(s.f.t));
    let curves = n.map(|n| pn_commands::tools::shape_keys::curves_at(n, t)).unwrap_or_default();
    let keyed = n.is_some_and(|n| n.params.animated(pn_model::shapes::CURVES));
    Some(Target { owner: *owner, node: *node, addrs, curves, keyed, name: s.name(&nodes[0]) })
}
fn points(c: &Curve) -> Vec<CurvePoint> {
    c.iter().map(|p| CurvePoint::from(*p)).collect()
}
/// Points as the model stores them; the neutral line is no points at all.
fn stored(v: &[CurvePoint], tone: bool) -> Vec<[f32; 2]> {
    let p: Vec<[f32; 2]> = v.iter().filter(|p| !p.off).map(|p| [p.x, p.y]).collect();
    if tone && p.len() <= 2 && p.iter().all(|q| (q[0] - q[1]).abs() < 1e-6) { vec![] } else { p }
}
fn set(ui: &mut Ui, s: &mut Session, t: &Target, curve: &str, label: &str, pts: Vec<[f32; 2]>, phase: EditPhase) {
    let label = format!("{label} · {}", t.name);
    let mut a = json!({"op": "set_curve", "targets": t.addrs, "curve": curve, "points": pts});
    if t.keyed {
        a["at"] = json!("playhead")
    }
    s.set(ui, phase, &label, "grade", a);
}
/// After an editor cleared the parts (press on empty canvas) the node stays the subject: the tools must not jump to another node. Parts that
/// were not there before are not brought back (Esc leaves the node, G-26).
fn keep_node(s: &mut Session, t: &Target, had: bool) {
    if had && s.sub.is_empty() && t.node != 0 {
        s.set_sub(Obj::Node(t.owner, t.node));
    }
}
/// Canvas as large as possible, at least 200 × 140, at most 1.9 : 1.
pub fn canvas(r: Rect) -> Rect {
    let w = r.w.min((r.h * 1.9).floor()).max(200.0f32.min(r.w));
    rect(r.x, r.y, w, r.h.max(140.0))
}
pub fn body(ui: &mut Ui, s: &mut Session, d: &mut State, p: &mut Params, input: Option<&NodeInput>, nodes: &[Obj], area: Rect) {
    let Some(t) = target(s, nodes) else { return };
    let th = ui.theme;
    let mut r = area.inset2(dim::PAD, dim::PAD_V);
    let mut side = r.cut_r(104.0);
    r.cut_r(10.0);
    let canvas = canvas(r);
    let addr: Vec<String> = TONE.iter().map(|(_, k)| format!("{}.curves.{k}", t.addrs[0])).collect();
    let keys: Vec<Arc<str>> = addr.iter().map(|a| a.as_str().into()).collect();
    let pts: Vec<Vec<CurvePoint>> = TONE.iter().map(|(k, _)| points(t.curves.get(*k))).collect();
    let colors = [th.ch_y, th.ch_r, th.ch_g, th.ch_b];
    let letters = ["Y", "R", "G", "B"];
    let lines: Vec<CurveLine> = (0..4)
        .map(|i| CurveLine { key: TONE[i].1, name: letters[i], letter: letters[i], color: colors[i], pts: &pts[i], addr: &addr[i] })
        .collect();
    let eval = |l: usize, x: f32| -> f32 { pn_color::eval_curve(t.curves.get(TONE[l].0), x, false, x) };
    let ch = d.channel.min(3);
    // the part of a curve that the picture has, beside the curve as it is edited
    let share = p.index("curve_mix").map_or([100.0; 4], |i| p.value(i).v).map(|v| (v / 100.0).clamp(0.0, 1.0));
    let done = |l: usize, x: f32| -> f32 { x + (eval(l, x) - x) * share[l] };
    let probe = input.zip(s.pick.hover).map(|(i, uv)| {
        let c = i.curve_at(uv.x, uv.y, 0);
        if ch == 0 { luma(c) } else { c[ch - 1] }
    });
    let mine = ui.subject().contains(".curves.") || s.pick.taker == Taker::Curve && s.pick.active(ui);
    let mut ed = CurveEditor::new("curves", &lines, ch).eval(&eval).done((share[ch] < 1.0).then_some(&done as &dyn Fn(usize, f32) -> f32)).probe(probe.filter(|_| mine));
    if let Some(i) = input {
        ed = ed.histogram(&i.hist.curve[ch]).reference(i.mid);
    }
    let had = !s.sub.is_empty();
    let acts = ed.show(ui, canvas, &mut s.sub, &|l, i| Obj::Point(keys[l].clone(), i as u32));
    for a in acts {
        match a {
            CurveAct::Set { line, pts, phase } => {
                let name = if d.together && line > 0 { "rgb" } else { TONE[line].1 };
                let label = format!("{} {}", tr("desk.curves"), if name == "rgb" { "RGB" } else { letters[line] });
                set(ui, s, &t, name, &label, stored(&pts, true), phase);
            }
            CurveAct::Activate(l) => d.channel = l,
            CurveAct::Reset(l) => {
                let name = if d.together && l > 0 { "rgb" } else { TONE[l].1 };
                set(ui, s, &t, name, &format!("{} {}", tr("desk.curves"), letters[l]), vec![], EditPhase::Once)
            }
        }
    }
    keep_node(s, &t, had);
    // Controls.
    ui.scope("channels", |ui| {
        let row = side.cut_t(22.0);
        for (i, l) in letters.iter().enumerate() {
            let b = rect(row.x + i as f32 * 27.0, row.y, 22.0, 22.0);
            let cap = format!("{} {l}##{}", tr("desk.curve"), TONE[i].1);
            if IconButton::letter(l, cap.as_str()).on(d.channel == i).tint(colors[i]).at(b).show(ui).clicked {
                d.channel = i;
            }
        }
        side.cut_t(6.0);
        // beside it the curves of this moment as a keyframe
        let mut line = side.cut_t(22.0);
        IconButton::cmd("curve.key").small().on(t.keyed).at(line.cut_r(22.0)).show(ui);
        Checkbox::new(tr("desk.together")).at(line).tip(tr("desk.together_tip").text).show(ui, &mut d.together);
        side.cut_t(6.0);
        let modified = !t.curves.get(TONE[ch].0).is_empty();
        let reset = Button::new(tr("desk.reset_curve")).icon("reset").small();
        let reason = (!modified).then(|| tr("ui.is_default").text);
        if reset.unavailable(reason).at(side.cut_t(18.0)).show(ui).clicked {
            let name = if d.together && ch > 0 { "rgb" } else { TONE[ch].1 };
            set(ui, s, &t, name, &format!("{} {}", tr("desk.curves"), letters[ch]), vec![], EditPhase::Once);
        }
        side.cut_t(8.0);
        // how much of the curve of this channel there is
        let of_all = d.together && ch > 0;
        s.win.curves_together = d.together;
        let comps: &[usize] = if of_all { &[1, 2, 3] } else { &[[0usize], [1], [2], [3]][ch] };
        ui.draw.text_in(side.cut_t(16.0), tr("desk.intensity").text, T11, th.text_3, Align::Left);
        component(ui, p, side.cut_t(dim::ROW), "curve_mix", comps, if of_all { "RGB" } else { letters[ch] }, Some((0.0, 100.0)), ParamLook::Inline);
        side.cut_t(4.0);
    });
    ui.draw.text_in(side.cut_t(16.0), tr("desk.soft_clip").text, T11, th.text_3, Align::Left);
    for id in ["soft_low", "soft_high"] {
        let name = if id == "soft_low" { tr("desk.low") } else { tr("desk.high") };
        show(ui, p, side.cut_t(dim::ROW), id, ParamLook::Inline, Some(name.text));
    }
    side.cut_t(6.0);
    Desk::pick_button(ui, s, side.cut_t(22.0));
}
/// The tone curves of a photo: a square with the histogram behind it, the four channels once above it. Both sides are the brightness that is seen.
#[allow(clippy::too_many_arguments)]
pub fn square(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, d: &mut State, p: &Params, input: Option<&NodeInput>, nodes: &[Obj], area: Rect) {
    let Some(t) = target(s, nodes) else { return };
    let th = ui.theme;
    let mut r = area;
    let row = r.cut_t(22.0);
    r.cut_t(6.0);
    let side = r.w.min(r.h);
    let canvas = rect((r.cx() - side * 0.5).round(), r.y, side, side);
    let colors = [th.ch_y, th.ch_r, th.ch_g, th.ch_b];
    let letters = ["Y", "R", "G", "B"];
    let seen = seen(s, c, d);
    let addr: Vec<String> = TONE.iter().map(|(_, k)| format!("{}.curves.{k}", t.addrs[0])).collect();
    let keys: Vec<Arc<str>> = addr.iter().map(|a| a.as_str().into()).collect();
    let pts: Vec<Vec<CurvePoint>> = TONE.iter().map(|(k, _)| points(t.curves.get(*k)).into_iter().map(|q| CurvePoint { x: seen.of(q.x), y: seen.of(q.y), ..q }).collect()).collect();
    // (the letters stand above it once)
    let lines: Vec<CurveLine> = (0..4).map(|i| CurveLine { key: TONE[i].1, name: letters[i], letter: "", color: colors[i], pts: &pts[i], addr: &addr[i] }).collect();
    let code = |l: usize, x: f32| -> f32 { pn_color::eval_curve(t.curves.get(TONE[l].0), x, false, x) };
    let eval = |l: usize, x: f32| -> f32 { if t.curves.get(TONE[l].0).is_empty() { x } else { seen.of(code(l, seen.code(x))) } };
    let ch = d.channel.min(3);
    let share = p.index("curve_mix").map_or([100.0; 4], |i| p.value(i).v).map(|v| (v / 100.0).clamp(0.0, 1.0));
    let done = |l: usize, x: f32| -> f32 {
        let a = seen.code(x);
        seen.of(a + (code(l, a) - a) * share[l])
    };
    let mut ed = CurveEditor::new("curves", &lines, ch).eval(&eval).done((share[ch] < 1.0).then_some(&done as &dyn Fn(usize, f32) -> f32));
    let hist = input.map(|i| seen.histogram(&i.hist.curve[ch]));
    if let Some(h) = &hist {
        ed = ed.histogram(h)
    }
    let had = !s.sub.is_empty();
    let acts = ed.show(ui, canvas, &mut s.sub, &|l, i| Obj::Point(keys[l].clone(), i as u32));
    for a in acts {
        match a {
            CurveAct::Set { line, pts: new, phase } => {
                // (a side that nobody moved keeps its code to the last digit)
                let was = t.curves.get(TONE[line].0);
                let back = |v: f32, k: usize| was.iter().map(|q| q[k]).find(|q| (seen.of(*q) - v).abs() < 1e-6).unwrap_or_else(|| round4(seen.code(v)));
                let new: Vec<CurvePoint> = new.iter().map(|q| CurvePoint { x: back(q.x, 0), y: back(q.y, 1), ..*q }).collect();
                set(ui, s, &t, TONE[line].1, &format!("{} {}", tr("desk.curves"), letters[line]), stored(&new, true), phase)
            }
            CurveAct::Activate(l) => d.channel = l,
            CurveAct::Reset(l) => set(ui, s, &t, TONE[l].1, &format!("{} {}", tr("desk.curves"), letters[l]), vec![], EditPhase::Once),
        }
    }
    keep_node(s, &t, had);
    ui.scope("channels", |ui| {
        for (i, l) in letters.iter().enumerate() {
            let b = rect(canvas.x + i as f32 * 27.0, row.y, 22.0, 22.0);
            let cap = format!("{} {l}##{}", tr("desk.curve"), TONE[i].1);
            if IconButton::letter(l, cap.as_str()).on(d.channel == i).tint(colors[i]).at(b).show(ui).clicked {
                d.channel = i;
            }
        }
    });
}
/// How bright the codes of the node of a photo are seen; found again when its file or the colours of the project change.
fn seen(s: &Session, c: &pn_model::Clip, d: &mut State) -> Arc<Seen> {
    let q = s.seq().cloned();
    let of: Of = (c.id, s.f.p.media.get(&c.media).cloned(), q.as_ref().map(|q| s.f.p.color_of(q).into_owned()).unwrap_or_default());
    if let Some((k, v)) = &d.seen
        && k.0 == of.0
        && k.2 == of.2
        && k.1.as_ref().map(Arc::as_ptr) == of.1.as_ref().map(Arc::as_ptr)
    {
        return v.clone();
    }
    let v = Arc::new(seen_of(s, c));
    d.seen = Some((of, v.clone()));
    v
}
/// The same, found anew.
pub(crate) fn seen_of(s: &Session, c: &pn_model::Clip) -> Seen {
    let shown = s.seq().and_then(|q| pn_commands::tools::photo_shown(&s.f.p, q, c));
    Seen::new(|x| shown.as_ref().map_or(x, |d| d.tone(x)))
}
/// A colour was picked for the active tone curve.
pub fn take(ui: &mut Ui, s: &mut Session, d: &mut State, input: &NodeInput, nodes: &[Obj], phase: EditPhase) {
    let Some(t) = target(s, nodes) else { return };
    let ch = d.channel.min(3);
    let (kind, key) = TONE[ch];
    let label = format!("{} {}", tr("desk.curves"), ["Y", "R", "G", "B"][ch]);
    let base = match phase {
        EditPhase::Begin | EditPhase::Once => {
            let b = if t.curves.get(kind).is_empty() { vec![[0.0, 0.0], [1.0, 1.0]] } else { t.curves.get(kind).clone() };
            d.picked = Some(b.clone());
            b
        }
        _ => match &d.picked {
            Some(b) => b.clone(),
            None => return,
        },
    };
    let uv = s.pick.swept.last().copied().unwrap_or_default();
    let c = input.curve_at(uv.x, uv.y, 1);
    let x = (if ch == 0 { luma(c) } else { c[ch - 1] }).clamp(0.0, 1.0);
    let y = pn_color::eval_curve(&base, x, false, x).clamp(0.0, 1.0);
    let mut v = points(&base);
    let i = insert_point(&mut v, CurvePoint { x: round4(x), y: round4(y), off: false });
    let name = if d.together && ch > 0 { "rgb" } else { key };
    set(ui, s, &t, name, &label, stored(&v, false), phase);
    if phase.finishes() {
        d.picked = None;
        let a: Arc<str> = format!("{}.curves.{key}", t.addrs[0]).into();
        s.set_sub(Obj::Point(a, i as u32));
    }
}
fn round4(x: f32) -> f32 {
    (x * 10_000.0).round() / 10_000.0
}

// ------------------------------------------------------------------ hue curves
fn shape(k: CurveKind) -> CurveShape {
    if matches!(k, CurveKind::HueHue | CurveKind::HueSat | CurveKind::HueLum) { CurveShape::Hue } else { CurveShape::Flat }
}
fn ramp(k: CurveKind) -> Ramp {
    match k {
        CurveKind::LumSat => Ramp::Grey,
        CurveKind::SatSat | CurveKind::SatLum => Ramp::Chroma(30.0 / 360.0),
        _ => Ramp::Hue,
    }
}
/// Which histogram of the key values lies behind a kind of curve.
fn hist_of(k: CurveKind) -> usize {
    match k {
        CurveKind::LumSat => 2,
        CurveKind::SatSat | CurveKind::SatLum => 1,
        _ => 0,
    }
}
/// Positions of the six preset buttons (HSV hue).
pub const PRIMARIES: [(&str, f32); 6] = [("R", 0.0), ("Y", 1.0 / 6.0), ("G", 2.0 / 6.0), ("C", 3.0 / 6.0), ("B", 4.0 / 6.0), ("M", 5.0 / 6.0)];
pub fn hue_body(ui: &mut Ui, s: &mut Session, d: &mut State, input: Option<&NodeInput>, nodes: &[Obj], area: Rect) {
    let Some(t) = target(s, nodes) else { return };
    let th = ui.theme;
    let mut r = area.inset2(dim::PAD, dim::PAD_V);
    // Type selector; a hue curve with points shows a dot.
    let mut head = r.cut_t(22.0);
    r.cut_t(6.0);
    let names: Vec<&str> = HUE.iter().map(|h| tr(h.2).text).collect();
    let choices: Vec<Choice> = HUE.iter().zip(&names).map(|(h, n)| Choice::new(h.1, n)).collect();
    // (a row or a menu by the widest words of all languages: the same in every language)
    let widest: Vec<&str> = HUE.iter().map(|h| pn_ui::i18n::widest(h.2, |w| ui.draw.text.width(w, T11))).collect();
    let wide = Segmented::width(ui, &HUE.iter().zip(&widest).map(|(h, n)| Choice::new(h.1, n)).collect::<Vec<_>>()).max(Segmented::width(ui, &choices));
    let pick_w = 96.0;
    if head.w >= wide + pick_w + 8.0 {
        Segmented::new(cap("desk.hue_type"), &choices).at(head.cut_l(wide)).show(ui, &mut d.hue);
    } else {
        Dropdown::new(cap("desk.hue_type"), &choices).at(head.cut_l((head.w - pick_w - 8.0).min(150.0))).show(ui, &mut d.hue);
    }
    Desk::pick_button(ui, s, head.cut_r(pick_w));
    let (kind, key, name) = HUE[d.hue.min(5)];
    let (sh, name) = (shape(kind), tr(name).text);
    let addr = format!("{}.curves.{key}", t.addrs[0]);
    let akey: Arc<str> = addr.as_str().into();
    let pts = points(t.curves.get(kind));
    let periodic = sh == CurveShape::Hue;
    let mut foot = r.cut_b(18.0);
    r.cut_b(4.0);
    let lines = [CurveLine { key, name, letter: "", color: th.ch_y, pts: &pts, addr: &addr }];
    let eval = |_: usize, x: f32| -> f32 { pn_color::eval_curve(t.curves.get(kind), x, periodic, 0.5) };
    let probe = input.zip(s.pick.hover).map(|(i, uv)| {
        let k = i.key_at(uv.x, uv.y, 0);
        [k.h, k.s, k.l][hist_of(kind)]
    });
    let mine = ui.subject() == addr || s.pick.taker == Taker::Hue && s.pick.active(ui);
    let mut ed = CurveEditor::new("hue", &lines, 0).shape(sh).ramp(ramp(kind)).eval(&eval).probe(probe.filter(|_| mine));
    if let Some(i) = input {
        ed = ed.histogram(&i.hist.key[hist_of(kind)]);
    }
    if kind == CurveKind::HueHue {
        ed = ed.y_ramp();
    }
    let had = !s.sub.is_empty();
    let acts = ed.show(ui, rect(r.x, r.y, r.w, r.h.max(140.0f32.min(r.h))), &mut s.sub, &|_, i| Obj::Point(akey.clone(), i as u32));
    for a in acts {
        match a {
            CurveAct::Set { pts, phase, .. } => {
                let v = wrap_ends(&pts, periodic);
                set(ui, s, &t, key, name, v, phase);
            }
            CurveAct::Reset(_) => set(ui, s, &t, key, name, vec![], EditPhase::Once),
            CurveAct::Activate(_) => {}
        }
    }
    keep_node(s, &t, had);
    // Presets and reset.
    ui.scope("presets", |ui| {
        if periodic {
            for (l, x) in PRIMARIES {
                let b = foot.cut_l(20.0);
                foot.cut_l(4.0);
                let cap = format!("{l}##{l}");
                if Button::new(cap.as_str()).small().ghost().at(b).tip(tr("desk.add_point").text).show(ui).clicked {
                    let mut v = pts.clone();
                    if !v.iter().any(|p| (p.x - x).abs() < 0.02) {
                        insert_point(&mut v, CurvePoint { x, y: eval(0, x), off: false });
                        set(ui, s, &t, key, name, wrap_ends(&v, true), EditPhase::Once);
                    }
                }
            }
        }
        let reason = pts.is_empty().then(|| tr("ui.is_default").text);
        let reset = Button::new(tr("desk.reset_curve")).icon("reset").small();
        let w = reset.wide(ui).max(96.0).min(foot.w);
        if reset.unavailable(reason).at(foot.cut_r(w)).show(ui).clicked {
            set(ui, s, &t, key, name, vec![], EditPhase::Once);
        }
    });
}
/// The points at both ends of a hue circle are the same point.
fn wrap_ends(v: &[CurvePoint], periodic: bool) -> Vec<[f32; 2]> {
    let mut p = stored(v, false);
    if periodic {
        let n = p.len();
        if n >= 2 && p[0][0] < 1e-4 && p[n - 1][0] > 1.0 - 1e-4 {
            p.pop();
        }
    }
    p
}
/// Guards around a sampled value.
fn guard(k: CurveKind) -> f32 {
    if shape(k) == CurveShape::Hue { 20.0 / 360.0 } else { 0.12 }
}
/// A colour was picked for the hue curve: its point and two guards, so that only this colour moves.
pub fn take_hue(ui: &mut Ui, s: &mut Session, d: &mut State, input: &NodeInput, nodes: &[Obj], phase: EditPhase) {
    let Some(t) = target(s, nodes) else { return };
    let (kind, key, name) = HUE[d.hue.min(5)];
    let base = match phase {
        EditPhase::Begin | EditPhase::Once => {
            let b = t.curves.get(kind).clone();
            d.picked = Some(b.clone());
            b
        }
        _ => match &d.picked {
            Some(b) => b.clone(),
            None => return,
        },
    };
    let uv = s.pick.swept.last().copied().unwrap_or_default();
    let k = input.key_at(uv.x, uv.y, 1);
    let x = [k.h, k.s, k.l][hist_of(kind)].clamp(0.0, 1.0);
    let periodic = shape(kind) == CurveShape::Hue;
    let y = |x: f32| pn_color::eval_curve(&base, x, periodic, 0.5);
    let mut v = points(&base);
    let g = guard(kind);
    let mut at = 0;
    for (o, main) in [(-g, false), (0.0, true), (g, false)] {
        let q = if periodic { (x + o).rem_euclid(1.0) } else { x + o };
        if !(0.0..=1.0).contains(&q) || v.iter().any(|p| (p.x - q).abs() < 0.01 && !main) {
            continue;
        }
        let i = insert_point(&mut v, CurvePoint { x: round4(q), y: round4(y(q).clamp(0.0, 1.0)), off: false });
        if main {
            at = i;
        } else if i <= at {
            at += 1;
        }
    }
    set(ui, s, &t, key, tr(name).text, wrap_ends(&v, periodic), phase);
    if phase.finishes() {
        d.picked = None;
        let a: Arc<str> = format!("{}.curves.{key}", t.addrs[0]).into();
        s.set_sub(Obj::Point(a, at as u32));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_curves_are_no_points() {
        let p = |v: &[[f32; 2]]| v.iter().map(|x| CurvePoint::from(*x)).collect::<Vec<_>>();
        assert!(stored(&p(&[[0.0, 0.0], [1.0, 1.0]]), true).is_empty());
        assert_eq!(stored(&p(&[[0.0, 0.1], [1.0, 1.0]]), true).len(), 2);
        assert_eq!(stored(&p(&[[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]), true).len(), 3, "a point that was placed stays");
        assert_eq!(wrap_ends(&p(&[[0.0, 0.5], [0.5, 0.7], [1.0, 0.5]]), true).len(), 2);
    }
    #[test]
    fn canvas_size() {
        let c = canvas(rect(0.0, 0.0, 500.0, 200.0));
        assert_eq!((c.w, c.h), (380.0, 200.0));
        assert_eq!(canvas(rect(0.0, 0.0, 250.0, 260.0)).w, 250.0);
    }
}
