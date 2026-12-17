//! Windows (C-32): the list of shapes of the node and the parameters of the one that is the subject. Their handles are in the viewer.
use super::primary::component;
use super::show;
use crate::objects::Obj;
use crate::params::Params;
use crate::session::Session;
use pn_model::{MaskOp, Window, WindowType};
use pn_ui::prelude::*;
use serde_json::json;

pub struct State {
    /// The four softness values move together.
    pub linked: bool,
    renaming: Option<(u64, String, bool)>,
    /// What is to be outlined, by its name.
    wanted: String,
}
impl Default for State {
    fn default() -> Self {
        State { linked: true, renaming: None, wanted: String::new() }
    }
}
pub const KINDS: [(&str, &str, &str); 5] = [
    ("window.circle", "circle", "window_circle"),
    ("window.rectangle", "linear", "window_rect"),
    ("window.polygon", "polygon", "window_poly"),
    ("window.curve", "bezier", "window_curve"),
    ("window.gradient", "gradient", "window_gradient"),
];
fn outlines() -> Menu {
    Menu::new().cmd("window.person").cmd("window.object").cmd("window.depth").cmd("window.sky").cmd("window.pick").sep().cmd("window.paint").cmd("window.erase").cmd("window.clearPaint").sep().cmd("window.remake")
}
/// Every kind that can be added.
pub fn menu() -> Menu {
    KINDS.iter().fold(Menu::new(), |m, k| m.cmd(k.0)).sep().cmd("window.person").cmd("window.object").cmd("window.depth").cmd("window.sky").cmd("window.pick").sep().cmd("window.remake")
}
pub fn icon(k: WindowType) -> &'static str {
    match k {
        WindowType::Circle => "window_circle",
        WindowType::Linear => "window_rect",
        WindowType::Polygon => "window_poly",
        WindowType::Bezier => "window_curve",
        WindowType::Gradient => "window_gradient",
        WindowType::Matte => "matte",
        WindowType::Unknown => "help",
    }
}
/// Registry name of a kind.
pub fn kind_cmd(k: WindowType) -> &'static str {
    match k {
        WindowType::Circle => "window.circle",
        WindowType::Linear => "window.rectangle",
        WindowType::Polygon => "window.polygon",
        WindowType::Bezier => "window.curve",
        WindowType::Gradient => "window.gradient",
        WindowType::Matte => "window.object",
        WindowType::Unknown => "",
    }
}
/// Name of a kind, as in the registry.
pub fn kind_name(k: WindowType) -> &'static str {
    match k {
        WindowType::Matte => return tr("desk.outline").text,
        WindowType::Unknown => return tr("desk.unknown_window").text,
        _ => {}
    }
    let c = crate::registry::CMDS.iter().find(|c| c.id == kind_cmd(k));
    c.map_or("", |c| c.name())
}
pub fn tracked(w: &Window) -> bool {
    pn_model::schemas::TRACKED.iter().any(|p| w.params.animated(p))
}
enum Act {
    Set(&'static str, serde_json::Value),
    Remove,
}
pub fn body(ui: &mut Ui, s: &mut Session, d: &mut State, nodes: &[Obj], area: Rect) {
    let Some(Obj::Node(owner, node)) = nodes.first().cloned() else { return };
    let th = ui.theme;
    let mut r = area.inset2(dim::PAD, dim::PAD_V);
    let windows: Vec<Window> = s.node(owner, node).map(|n| n.windows.clone()).unwrap_or_default();
    // Subject window, else none.
    let subject = s.window_subjects(owner, node);
    let two = r.w >= 400.0;
    let mut params = r;
    let mut list = if two {
        let w = (r.w * 0.5).round().min(360.0);
        params.cut_l(w + 12.0);
        rect(r.x, r.y, w, r.h)
    } else {
        let h = (r.h * 0.5).round();
        params.cut_t(h + 6.0);
        r.cut_t(h)
    };
    if let Some(t) = crate::verbs::vision::segmenting(ui, owner) {
        let r = list.cut_t(22.0);
        list.cut_t(4.0);
        crate::verbs::vision::progress(ui, &t, r);
    }
    // Add.
    let row = list.cut_t(22.0);
    list.cut_t(4.0);
    ui.scope("add", |ui| {
        if two && list.w >= 400.0 {
            ui.row_in(row, |ui| {
                ui.gap(4.0);
                for (c, ..) in KINDS {
                    Button::cmd(c).small().show(ui);
                }
                // open while one of the two can be used
                let why = ui.cmds.reason("window.person").map(str::to_string);
                let o = Button::new(tr("desk.outline")).icon("matte").small().unavailable(why.as_deref()).show(ui);
                ui.menu_button(&o, outlines);
            });
        } else {
            let reason = ui.cmds.reason("window.add").map(str::to_string);
            let label = ui.cmds.label("window.add");
            let cap = format!("{label}##window.add");
            let b = rect(row.x, row.y + 2.0, (ui.draw.text.width(&label, T11.weight(500)) + 40.0).min(row.w), 18.0);
            let o = Button::new(cap.as_str()).icon("plus").small().unavailable(reason.as_deref()).at(b).show(ui);
            ui.menu_button(&o, menu);
        }
    });
    // Outline by name.
    let row = list.cut_t(22.0);
    list.cut_t(4.0);
    let why = ui.cmds.reason("window.object").map(str::to_string);
    let f = TextField::new(tr("vision.by_name")).placeholder(tr("vision.name_hint").text).unavailable(why.as_deref()).at(row.mid_strip(dim::CTL)).show(ui, &mut d.wanted);
    if f.ended && !f.cancelled && !d.wanted.trim().is_empty() && why.is_none() {
        let t = std::mem::take(&mut d.wanted);
        crate::verbs::vision::outline_named(s, ui, t.trim());
    }
    if windows.is_empty() {
        EmptyState { icon: "window_circle", text: tr("desk.no_windows").text, hint: "", cmds: &[] }.show(ui, list);
    } else {
        let keys: Vec<Obj> = windows.iter().map(|w| Obj::Window(owner, node, w.id)).collect();
        let lost: Vec<bool> = windows.iter().map(|w| w.kind == WindowType::Matte && !crate::verbs::vision::mask_there(s, owner, w)).collect();
        let mut acts: Vec<(usize, Act)> = vec![];
        let mut sub = s.sub.clone();
        let mut renamed = None;
        let events = ListView::new("list").row_h(dim::ROW).verbs().show(ui, list, &keys, &mut sub, |ui, i, r, o| {
            let w = &windows[i];
            let lit = o.lit || subject.contains(&keys[i]);
            ui.row_fill(r, lit, o.resp.hovered, false);
            let ink = |c: Color| th.promote_if(c, lit || o.resp.hovered);
            let off = w.disabled;
            let mut b = r.inset2(6.0, 0.0);
            ui.draw.icon(b.cut_l(14.0), icon(w.kind), 14.0, if off { th.text_4 } else { ink(th.text_2) });
            b.cut_l(6.0);
            ui.scope(i, |ui| {
                let mut right = |ui: &mut Ui, icon: &'static str, cap: Caption, on: bool| -> bool {
                    let c = b.cut_r(18.0);
                    b.cut_r(1.0);
                    IconButton::new(icon, cap).small().on(on).at(c.centered(18.0, 18.0)).show(ui).clicked
                };
                if o.resp.hovered || lit {
                    if right(ui, "trash", tr("desk.remove").into(), false) {
                        acts.push((i, Act::Remove));
                    }
                } else {
                    b.cut_r(19.0);
                }
                let mut right = |ui: &mut Ui, icon: &'static str, cap: Caption, on: bool| -> bool {
                    let c = b.cut_r(18.0);
                    b.cut_r(1.0);
                    IconButton::new(icon, cap).small().on(on).at(c.centered(18.0, 18.0)).show(ui).clicked
                };
                let power = switch_word(!off, &s.name(&keys[i]));
                if right(ui, "power", Caption::keyed("power", &power), false) {
                    acts.push((i, Act::Set("enabled", json!(off))));
                }
                if right(ui, "invert", tr("desk.invert").into(), w.invert) {
                    acts.push((i, Act::Set("invert", json!(!w.invert))));
                }
                for (op, icon, cap, id) in [(MaskOp::Intersect, "composite", "desk.op_intersect", "intersect"), (MaskOp::Subtract, "minus", "desk.op_subtract", "subtract"), (MaskOp::Add, "plus", "desk.op_add", "add")] {
                    if right(ui, icon, tr(cap).into(), w.op == op) && w.op != op {
                        acts.push((i, Act::Set("combine", json!(id))));
                    }
                }
                b.cut_r(2.0);
                if lost[i] {
                    let c = b.cut_r(18.0);
                    b.cut_r(1.0);
                    if IconButton::new("warning", tr("vision.missing_mask")).small().at(c.centered(18.0, 18.0)).show(ui).clicked {
                        ui.run("window.remake");
                    }
                }
                if tracked(w) {
                    ui.draw.icon(b.cut_r(14.0), "tracker", 12.0, th.accent);
                }
                match &mut d.renaming {
                    Some((id, text, fresh)) if *id == w.id => {
                        let f = TextField::new(tr("desk.name")).at(b.mid_strip(dim::CTL_S)).show(ui, text);
                        if *fresh {
                            ui.set_focus(f.id, false);
                            *fresh = false;
                        } else if f.ended || f.cancelled || f.focus_lost {
                            renamed = Some((i, (!f.cancelled).then(|| text.clone())));
                        }
                    }
                    _ => {
                        let name = if w.name.is_empty() { kind_name(w.kind).to_string() } else { w.name.clone() };
                        let c = if off { th.text_4 } else { ink(th.text_2) };
                        let drawn = ui.draw.text_elided(b, &name, T11, c, Align::Left, Elide::Middle);
                        if off {
                            let y = ui.draw.snap(drawn.cy());
                            ui.draw.hline(drawn.x, y, drawn.w, c);
                        }
                    }
                }
            });
            if off {
                ui.node(o.resp.id.child("off"), "off", rect(r.x, r.y, 0.0, 0.0), Role::Badge, tr("desk.disabled").text, |_| {});
            }
        });
        if sub != s.sub {
            s.sub = sub;
            if s.sub.is_empty() && node != 0 {
                s.set_sub(Obj::Node(owner, node));
            }
        } else {
            s.sub.lead = sub.lead;
        }
        if let Some((i, text)) = renamed {
            d.renaming = None;
            let was = s.name(&keys[i]);
            if let Some(t) = text.filter(|t| !crate::said::needs_name(s, ui, t, &was)) {
                s.run(ui, "grade_node", json!({"op": "window_set", "window": format!("window:{}", windows[i].id), "name": t, "label": format!("{} · {}", ui.cmds.label("object.edit"), s.name(&keys[i]))}));
            }
        }
        for (i, a) in acts {
            let w = format!("window:{}", windows[i].id);
            let name = s.name(&keys[i]);
            match a {
                Act::Set(k, v) => {
                    let label = match k {
                        "enabled" => switch_word(!windows[i].disabled, &name),
                        _ => format!("{} · {name}", tr(if k == "invert" { "desk.invert" } else { "desk.operation" })),
                    };
                    let mut j = json!({"op": "window_set", "window": w, "label": label});
                    j[k] = v;
                    s.run(ui, "grade_node", j);
                }
                Act::Remove => {
                    let label = format!("{} · {name}", ui.cmds.label("object.remove"));
                    s.run(ui, "grade_node", json!({"op": "window_remove", "window": w, "label": label}));
                }
            }
        }
        for e in events {
            match e {
                ItemEvent::Verb(c) => {
                    crate::verbs::grade::part_verb(s, ui, &c);
                }
                ItemEvent::Rename(Obj::Window(_, _, w)) => {
                    let name = windows.iter().find(|x| x.id == w).map(|x| x.name.clone()).unwrap_or_default();
                    d.renaming = Some((w, name, true));
                }
                ItemEvent::Menu(Some(_), _) => ui.open_context_menu(ui.id_of("menu")),
                _ => {}
            }
        }
        let mid = ui.id_of("menu");
        if let Some(o) = subject.first().cloned() {
            let (name, addr) = (s.name(&o), s.addr(&o));
            let avail = |c: &str| crate::verbs::grade::part_available(c);
            let m = crate::kinds::menu(ui, s, &o, &name, &addr, &avail, Menu::new().cmds(&["track.both", "track.forward", "track.backward", "track.features", "track.clear"]).sep().cmds(&["window.convert", "window.key"]).sep().cmds(&["window.paint", "window.erase", "window.clearPaint"]));
            if let Some(c) = ui.context_menu_at(mid, || m) {
                crate::verbs::grade::part_verb(s, ui, &c);
            }
        }
    }
    // Parameters of the subject; of the window that a gesture is about while it goes on, whatever is chosen meanwhile.
    let held: Vec<Obj> = s.pinned_windows().into_iter().filter(|o| matches!(o, Obj::Window(k, n, _) if (*k, *n) == (owner, node))).collect();
    let subject = if held.is_empty() { subject } else { held };
    let Some(first) = subject.first() else {
        if !windows.is_empty() {
            ui.draw.text_in(params, tr("desk.choose_window").text, T11, th.text_3, Align::Center);
        }
        return;
    };
    let kind = match first {
        Obj::Window(_, _, w) => windows.iter().find(|x| x.id == *w).map(|w| w.kind).unwrap_or_default(),
        _ => WindowType::Circle,
    };
    let Some(mut p) = Params::of(s, &subject, false, |d| d.group == "window" || d.group == "matte") else { return };
    ScrollArea::vertical("params").show(ui, params, |ui| {
        ui.gap(0.0);
        let free = matches!(kind, WindowType::Polygon | WindowType::Bezier | WindowType::Matte | WindowType::Unknown);
        if !free {
            for id in ["center", "size", "rotation"] {
                if id == "size" && kind == WindowType::Gradient {
                    continue;
                }
                let r = ui.alloc_fill(dim::ROW);
                show(ui, &mut p, r, id, ParamLook::Row, None);
            }
        }
        let sides: &[(usize, &str)] = match kind {
            WindowType::Linear => &[(0, "desk.side_l"), (1, "desk.side_r"), (2, "desk.side_t"), (3, "desk.side_b")],
            _ => &[(0, "desk.soft_in"), (1, "desk.soft_out")],
        };
        let name = tr("desk.softness").text;
        // sides that were pulled apart on the picture are not one any more
        let soft = p.val_of("softness").map_or([0.0; 4], |v| v.v);
        let apart = sides.iter().any(|x| (soft[x.0] - soft[0]).abs() > 1e-4);
        let mut linked = d.linked && !apart;
        s.win.soft_apart = !linked;
        if linked {
            let r = ui.alloc_fill(dim::ROW);
            component(ui, &mut p, r, "softness", &[0, 1, 2, 3], name, None, ParamLook::Row);
        } else {
            for (i, k) in sides {
                let r = ui.alloc_fill(dim::ROW);
                let n = format!("{name} {}", tr_or(k));
                component(ui, &mut p, r, "softness", &[*i], &n, None, ParamLook::Row);
            }
        }
        let r = ui.alloc_fill(dim::ROW);
        let was = linked;
        Checkbox::new(tr("desk.link_soft")).at(r.inset2(dim::PAD, 0.0)).show(ui, &mut linked);
        if linked != was {
            d.linked = linked;
            // together they are equal
            if let (true, Some(i)) = (linked && apart, p.index("softness")) {
                p.act(i, ParamAct::Set { v: [soft[0]; 4], comps: 0xf, delta: None, phase: EditPhase::Once });
            }
        }
        let r = ui.alloc_fill(dim::ROW);
        show(ui, &mut p, r, "opacity", ParamLook::Row, None);
        if kind == WindowType::Matte {
            finesse(ui, &mut p);
            painting(ui);
        }
    });
    p.apply(ui, s);
}
/// What is done to the mask of an outline, in the order in which it is done (as with the key of a qualifier).
fn finesse(ui: &mut Ui, p: &mut Params) {
    for (i, name, hi) in [(0, "desk.q_denoise", 100.0), (1, "desk.q_black", 1.0), (2, "desk.q_white", 1.0)] {
        let r = ui.alloc_fill(dim::ROW);
        component(ui, p, r, "matte_clean", &[i], tr(name).text, Some((0.0, hi)), ParamLook::Row);
    }
    let r = ui.alloc_fill(dim::ROW);
    show(ui, p, r, "matte_grow", ParamLook::Row, None);
    let r = ui.alloc_fill(dim::ROW);
    component(ui, p, r, "matte_clean", &[3], tr("desk.q_blur").text, Some((0.0, 50.0)), ParamLook::Row);
    let r = ui.alloc_fill(dim::ROW);
    show(ui, p, r, "matte_inout", ParamLook::Row, None);
    for (i, name) in [(0, "desk.q_clip_low"), (1, "desk.q_clip_high")] {
        let r = ui.alloc_fill(dim::ROW);
        component(ui, p, r, "matte_clip", &[i], tr(name).text, Some((0.0, 1.0)), ParamLook::Row);
    }
}
/// The brush over the mask: its width, and what a stroke is for.
fn painting(ui: &mut Ui) {
    let r = ui.alloc_fill(dim::ROW + 4.0);
    ui.row_in(r.inset2(dim::PAD, 2.0), |ui| {
        ui.gap(4.0);
        for c in ["window.paint", "window.erase", "window.clearPaint"] {
            IconButton::cmd(c).small().show(ui);
        }
    });
    const SIZES: [(f32, &str); 5] = [(0.005, "0.5 %"), (0.01, "1 %"), (0.02, "2 %"), (0.04, "4 %"), (0.08, "8 %")];
    let (size, soft, all) = super::pick::brush_of(ui);
    let mut r = ui.alloc_fill(dim::ROW).inset2(dim::PAD, 0.0);
    let mut at = SIZES.iter().position(|x| (x.0 - size).abs() < 1e-4).unwrap_or(2);
    let sizes: Vec<Choice> = SIZES.iter().map(|x| Choice::new(x.1, x.1)).collect();
    Dropdown::new(super::cap("vision.brush"), &sizes).at(r.cut_l(72.0)).show(ui, &mut at);
    r.cut_l(6.0);
    let mut whole = all as usize;
    let span = [Choice::new("frame", tr("desk.this_frame").text), Choice::new("clip", tr("desk.whole_clip").text)];
    Dropdown::new(super::cap("vision.brush_for"), &span).at(r.cut_l(r.w.min(110.0))).show(ui, &mut whole);
    super::pick::set_brush(ui, (SIZES[at.min(4)].0, soft, whole == 1));
}
fn tr_or(k: &'static str) -> &'static str {
    tr(k).text
}
