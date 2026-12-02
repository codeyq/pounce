//! Colour warper (C-31c): the plane of hue and saturation, or of chroma and lightness, with its mesh; a press on it is a point, a pull takes its colour elsewhere.
use crate::objects::Obj;
use crate::params::Params;
use crate::session::Session;
use pn_commands::tools::warp::mesh;
use pn_model::{WarpPlane, WarpPoint, schemas};
use pn_render::warp::{TOP, color_at, polar, upright};
use pn_ui::prelude::*;
use serde_json::{Value, json};

#[derive(Default)]
pub struct State {
    /// 0 hue and saturation, 1 chroma and lightness.
    pub plane: usize,
    /// The point that is worked on.
    pub chosen: Option<usize>,
    /// What is pulled: the points as they are to be, the one that is pulled, and whether anything has changed.
    pull: Option<(Vec<WarpPoint>, usize, bool)>,
    range: f32,
    tex: Option<(usize, i32, pn_gpu::Tex)>,
    mesh: Option<Mesh>,
}
/// The mesh of these points, and how much of their way they go.
struct Mesh {
    of: (Vec<WarpPoint>, usize, f64, f64),
    lines: Vec<([f64; 2], [f64; 2])>,
    share: f64,
}
fn plane(i: usize) -> WarpPlane {
    if i == 0 { WarpPlane::HueSat } else { WarpPlane::ChromaLuma }
}
/// A place of the plane (-1 to 1) on the screen, and back.
fn screen(r: Rect, p: [f64; 2]) -> Vec2 {
    vec2(r.cx() + p[0] as f32 * r.w * 0.5, r.cy() - p[1] as f32 * r.h * 0.5)
}
fn back(r: Rect, p: Vec2) -> [f64; 2] {
    [((p.x - r.cx()) / (r.w * 0.5)) as f64, (-(p.y - r.cy()) / (r.h * 0.5)) as f64]
}
fn lies(pl: WarpPlane, v: [f32; 2]) -> [f64; 2] {
    if pl == WarpPlane::HueSat { polar(v) } else { upright(v) }
}
/// A place as a point of the warp says it.
fn said(pl: WarpPlane, p: [f64; 2]) -> [f32; 2] {
    match pl {
        WarpPlane::HueSat => {
            let s = p[0].hypot(p[1]).min(1.0);
            [(p[1].atan2(p[0]) / std::f64::consts::TAU).rem_euclid(1.0) as f32, s as f32]
        }
        WarpPlane::ChromaLuma => [p[0].clamp(-1.0, 1.0) as f32, ((p[1].clamp(-1.0, 1.0) + 1.0) * 0.5 * TOP) as f32],
    }
}
/// The colours of the plane, as bright as the interface is.
fn picture(pl: usize, axis: i32) -> pn_gpu::Tex {
    const N: u32 = 96;
    let k = (axis as f64).to_radians();
    let px: Vec<u8> = (0..N * N)
        .flat_map(|i| {
            let p = [((i % N) as f64 + 0.5) / N as f64 * 2.0 - 1.0, 1.0 - ((i / N) as f64 + 0.5) / N as f64 * 2.0];
            let c = if pl == 0 { color_at([p[0] * 0.7, p[1] * 0.7], 0.6) } else { color_at([p[0] * 0.7 * k.cos(), p[0] * 0.7 * k.sin()], (p[1] + 1.0) * 0.5 * 0.95) };
            let shown = pl == 1 || p[0].hypot(p[1]) <= 1.0;
            let b = c.map(|v| if shown { ((v.clamp(0.0, 1.0)).powf(1.0 / 2.2) * 0.55 * 255.0) as u8 } else { 0 });
            [b[0], b[1], b[2], if shown { 255 } else { 0 }]
        })
        .collect();
    pn_gpu::gpu().main.texture_from(N, N, pn_gpu::fmt::RGBA8, &px)
}
fn call(points: &[WarpPoint], pl: WarpPlane, targets: &[String], range: f32) -> Value {
    let v: Vec<Value> = points.iter().filter(|p| p.plane == pl).map(|p| if p.pin { json!(p.from) } else { json!([p.from[0], p.from[1], p.to[0], p.to[1]]) }).collect();
    json!({"op": "warp", "targets": targets, "plane": if pl == WarpPlane::HueSat { "hue_sat" } else { "chroma_luma" }, "points": v, "range": range})
}
pub fn body(ui: &mut Ui, s: &mut Session, d: &mut State, p: &mut Params, nodes: &[Obj], area: Rect) {
    let Some(Obj::Node(owner, node)) = nodes.first().cloned() else { return };
    let th = ui.theme;
    let mut r = area.inset2(dim::PAD, dim::PAD_V);
    let mut side = r.cut_r(132.0);
    r.cut_r(10.0);
    let items = [Choice::new("hue_sat", tr("warp.hue_sat").text), Choice::new("chroma_luma", tr("warp.chroma_luma").text)];
    Segmented::new(tr("warp.plane"), &items).key("plane").at(r.cut_t(22.0)).show(ui, &mut d.plane);
    r.cut_t(6.0);
    let n = r.w.min(r.h);
    let canvas = ui.draw.snap_rect(r.centered(n, n));
    let pl = plane(d.plane);
    let points: Vec<WarpPoint> = s.node(owner, node).map(|n| n.warp.clone()).unwrap_or_default();
    let t = s.clip_ref(owner).map_or(s.f.t, |c| c.local_time(s.f.t));
    let of = |id: &str| s.node(owner, node).map_or(0.0, |n| n.params.float(schemas::node(), id, t));
    let (axis, smooth, share) = (of("warp_axis") as i32, of("warp_smooth") as f64 / 100.0, if s.node(owner, node).is_some() { of("warp_mix") as f64 / 100.0 } else { 1.0 });
    if d.tex.as_ref().is_none_or(|t| (t.0, t.1) != (d.plane, if d.plane == 1 { axis } else { 0 })) {
        d.tex = Some((d.plane, if d.plane == 1 { axis } else { 0 }, picture(d.plane, axis)));
    }
    ui.draw.rect(canvas, th.bg_well);
    if let Some((_, _, t)) = &d.tex {
        ui.draw.image(canvas, t, &ImageOpts::default());
    }
    // the mesh, where its crossings go
    if d.mesh.as_ref().is_none_or(|m| (&m.of.0, m.of.1, m.of.2, m.of.3) != (&points, d.plane, smooth, share)) {
        let way = pn_render::warp::Field::new(pl, &points, smooth).map_or(1.0, |f| f.share);
        d.mesh = Some(Mesh { of: (points.clone(), d.plane, smooth, share), lines: mesh(&points, pl, smooth, share), share: way });
    }
    let (m, way) = d.mesh.as_ref().map(|m| (m.lines.clone(), m.share)).unwrap_or_default();
    let at = |i: usize| screen(canvas, m[i].1);
    let ink = th.grat_1;
    if d.plane == 0 {
        for h in 0..12 {
            let mut line = vec![screen(canvas, [0.0; 2])];
            line.extend((0..5).map(|k| at(h * 5 + k)));
            ui.draw.polyline(&line, 1.0, ink, false);
        }
        for k in 0..5 {
            ui.draw.polyline(&(0..12).map(|h| at(h * 5 + k)).collect::<Vec<_>>(), 1.0, ink, true);
        }
    } else {
        for y in 0..7 {
            ui.draw.polyline(&(0..9).map(|x| at(y * 9 + x)).collect::<Vec<_>>(), 1.0, ink, false);
        }
        for x in 0..9 {
            ui.draw.polyline(&(0..7).map(|y| at(y * 9 + x)).collect::<Vec<_>>(), 1.0, ink, false);
        }
    }
    let mine: Vec<usize> = (0..points.len()).filter(|i| points[*i].plane == pl).collect();
    d.chosen = d.chosen.filter(|c| mine.contains(c));
    let end = |w: &WarpPoint| screen(canvas, lies(pl, if w.pin { w.from } else { w.to }));
    for i in &mine {
        let w = &points[*i];
        let (a, b) = (screen(canvas, lies(pl, w.from)), end(w));
        if !w.pin {
            ui.draw.polyline(&[a, b], 1.0, th.text_2, false);
            ui.draw.circle(a, 2.0, th.text_3);
        }
        let lit = d.chosen == Some(*i);
        ui.draw.circle(b, if lit { 5.5 } else { 4.5 }, if lit { th.accent } else { th.text_1 });
        if w.pin {
            ui.draw.circle(b, 2.0, th.bg_well);
        }
    }
    let targets: Vec<String> = nodes.iter().map(|o| s.addr(o)).collect();
    let label = format!("{} · {}", tr("desk.warp"), s.name(&nodes[0]));
    let reach = if d.range > 0.0 { d.range } else { 0.25 };
    let id = ui.id_of("canvas");
    let o = ui.interact(canvas, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::Crosshair);
    ui.node(id, "canvas", canvas, Role::Canvas, tr("desk.warp").text, |_| {});
    let pos = ui.input.mouse;
    if o.pressed {
        let near = mine.iter().copied().filter(|i| (end(&points[*i]) - pos).len() < 9.0).min_by(|a, b| (end(&points[*a]) - pos).len().total_cmp(&(end(&points[*b]) - pos).len()));
        let mut v = points.clone();
        let i = near.unwrap_or_else(|| {
            let from = said(pl, back(canvas, pos));
            v.push(WarpPoint { plane: pl, from, to: from, range: reach, pin: true });
            v.len() - 1
        });
        d.chosen = Some(i);
        // a new one is a pin until it is pulled
        if near.is_none() {
            s.set(ui, EditPhase::Begin, &label, "grade", call(&v, pl, &targets, reach));
        }
        d.pull = Some((v, i, near.is_none()));
    } else if d.pull.is_some() && ui.input.take(Mods::NONE, Key::Escape) {
        d.pull = None;
        s.set(ui, EditPhase::Cancel, &label, "grade", call(&points, pl, &targets, reach));
    } else if let Some((v, i, begun)) = &mut d.pull {
        let i = *i;
        if o.held && o.delta != vec2(0.0, 0.0) {
            let to = said(pl, back(canvas, pos));
            v[i].to = to;
            v[i].pin = (end(&v[i]) - screen(canvas, lies(pl, v[i].from))).len() < 2.0 && v[i].from == v[i].to;
            if v[i].from != v[i].to {
                v[i].pin = false;
            }
            let a = call(v, pl, &targets, reach);
            let phase = if std::mem::replace(begun, true) { EditPhase::Change } else { EditPhase::Begin };
            s.set(ui, phase, &label, "grade", a);
        } else if !o.held {
            let (a, done) = (call(v, pl, &targets, reach), *begun);
            d.pull = None;
            if done {
                s.set(ui, EditPhase::End, &label, "grade", a);
            }
        }
    }
    // ---------------------------------------------------------------- beside it
    super::Desk::pick_button(ui, s, side.cut_t(22.0));
    side.cut_t(4.0);
    let gone = d.chosen.filter(|_| ui.input.take(Mods::NONE, Key::Delete) || ui.input.take(Mods::NONE, Key::Backspace));
    let why = d.chosen.is_none().then(|| tr("warp.choose").text);
    let pin = Button::new(tr("warp.pin")).icon("lock").small().unavailable(why).at(side.cut_t(18.0)).show(ui).clicked;
    side.cut_t(4.0);
    let remove = Button::new(tr("warp.remove")).icon("trash").small().unavailable(why).at(side.cut_t(18.0)).show(ui).clicked;
    side.cut_t(4.0);
    let none = mine.is_empty().then(|| tr("ui.is_default").text);
    let reset = Button::new(tr("warp.reset")).icon("reset").small().unavailable(none).at(side.cut_t(18.0)).show(ui).clicked;
    side.cut_t(8.0);
    let mut v = points.clone();
    let mut go = false;
    if let Some(i) = gone.or(d.chosen.filter(|_| remove)) {
        v.remove(i);
        d.chosen = None;
        go = true;
    } else if let (true, Some(i)) = (pin, d.chosen) {
        // what stood anywhere stays where it began
        v[i].pin = true;
        v[i].to = v[i].from;
        go = true;
    } else if reset {
        v.retain(|w| w.plane != pl);
        d.chosen = None;
        go = true;
    }
    if go {
        s.set(ui, EditPhase::Once, &label, "grade", call(&v, pl, &targets, reach));
    }
    if way < 0.995 {
        let text = trf("warp.held", &[("n", &format!("{:.0}", way * 100.0))]);
        ui.draw.text_wrapped(side.cut_t(30.0), &text, T10, th.warn, Align::Left, 2);
        side.cut_t(4.0);
    }
    for id in ["warp_mix", "warp_smooth", "warp_axis"] {
        if id == "warp_axis" && d.plane == 0 {
            continue;
        }
        super::show(ui, p, side.cut_t(dim::ROW), id, ParamLook::Inline, None);
    }
}
/// A colour was picked in the viewer: it is a pin where it lies.
pub fn take(ui: &mut Ui, s: &mut Session, d: &mut State, nodes: &[Obj], phase: EditPhase) {
    let (Some(Obj::Node(owner, node)), Some(uv)) = (nodes.first().cloned(), s.pick.swept.last().copied()) else { return };
    if !matches!(phase, EditPhase::End | EditPhase::Once) {
        return;
    }
    let pl = plane(d.plane);
    let a = json!({"op": "warp", "node": s.addr(&nodes[0]), "xy": [uv.x.clamp(0.0, 1.0), uv.y.clamp(0.0, 1.0)], "at": "playhead"});
    let Ok(o) = s.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "grade", a) else { return };
    let v = &o.json[if d.plane == 0 { "hue_sat" } else { "chroma_luma" }];
    let (Some(x), Some(y)) = (v[0].as_f64(), v[1].as_f64()) else { return };
    let from = said(pl, lies(pl, [x as f32, y as f32]));
    let mut points: Vec<WarpPoint> = s.node(owner, node).map(|n| n.warp.clone()).unwrap_or_default();
    let reach = if d.range > 0.0 { d.range } else { 0.25 };
    points.push(WarpPoint { plane: pl, from, to: from, range: reach, pin: true });
    d.chosen = Some(points.len() - 1);
    let targets: Vec<String> = nodes.iter().map(|o| s.addr(o)).collect();
    let label = format!("{} · {}", tr("desk.warp"), s.name(&nodes[0]));
    s.set(ui, EditPhase::Once, &label, "grade", call(&points, pl, &targets, reach));
}
