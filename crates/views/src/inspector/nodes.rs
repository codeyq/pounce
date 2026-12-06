//! Nodes of the grade in processing order, the same objects as the node graph (G-12): number, label, parameters by tool, windows.
use super::fx::caption;
use super::grid::{Grid, Head};
use crate::objects::*;
use crate::params::{Params, Table, group_name};
use crate::session::Session;
use pn_base::Id as ObjId;
use pn_model::{CURVE_KINDS, CurveKind, Curves, Grade, Node, NodeType, Window};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("nodes.title", "Grade", "调色"),
    ("nodes.none", "No grade yet · the first change makes node 01", "尚未调色 · 第一次更改会建立节点 01"),
    ("nodes.curves", "Curves", "曲线"),
    ("nodes.one_window", "1 window", "1 个窗口"),
    ("nodes.n_windows", "{n} windows", "{n} 个窗口"),
    ("nodes.open", "Open on the Colour page", "在调色页打开"),
    ("nodes.kind.corrector", "Corrector", "校正"),
    ("nodes.kind.parallel", "Parallel mixer", "并行混合"),
    ("nodes.kind.layer", "Layer mixer", "层混合"),
    ("nodes.kind.splitter", "Splitter", "分离"),
    ("nodes.kind.combiner", "Combiner", "合并"),
    ("nodes.kind.fx", "Effect", "特效"),
    ("nodes.kind.transform", "Transform", "转换"),
    ("nodes.kind.compound", "Compound node", "复合节点"),
];
fn kind_name(k: NodeType) -> &'static str {
    match k {
        NodeType::Corrector => tr("nodes.kind.corrector"),
        NodeType::Parallel => tr("nodes.kind.parallel"),
        NodeType::Layer => tr("nodes.kind.layer"),
        NodeType::Splitter => tr("nodes.kind.splitter"),
        NodeType::Combiner => tr("nodes.kind.combiner"),
        NodeType::Fx => tr("nodes.kind.fx"),
        NodeType::Transform => tr("nodes.kind.transform"),
        NodeType::Compound => tr("nodes.kind.compound"),
    }
    .text
}
fn icon(k: NodeType) -> &'static str {
    match k {
        NodeType::Parallel => "node_parallel",
        NodeType::Layer => "node_layer",
        NodeType::Splitter | NodeType::Combiner => "node_splitter",
        NodeType::Transform => "color_pipeline",
        NodeType::Fx => "fx",
        NodeType::Corrector => "node",
        NodeType::Compound => "compound",
    }
}
/// Grades of clips.
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, video: &[Obj]) {
    let Some(Obj::Clip(lead)) = video.first().cloned() else { return };
    let Some(c) = s.clip_ref(lead).cloned() else { return };
    graph(g, ui, s, lead, c.grade.as_deref(), video);
}
/// Grade of a timeline.
pub fn timeline(g: &mut Grid, ui: &mut Ui, s: &mut Session, id: ObjId) {
    let grade = s.f.p.seq(id).and_then(|q| q.grade.clone());
    if grade.is_some() {
        graph(g, ui, s, id, grade.as_deref(), &[]);
    }
}
fn graph(g: &mut Grid, ui: &mut Ui, s: &mut Session, owner: ObjId, grade: Option<&Grade>, clips: &[Obj]) {
    let count = grade.map_or(0, |x| x.nodes.len());
    let title = tr("nodes.title").text;
    let heads = g.plain(title);
    if heads {
        let n = if count > 0 { count.to_string() } else { String::new() };
        let o = g.head(ui, &Head { key: "clip/nodes", title, note: &n, icon: "node_layer", closed: grade.is_none() && g.tab == super::grid::Tab::All, ..Default::default() }, false);
        g.shown += 1;
        if !o.open && g.find.is_empty() {
            return;
        }
    }
    let Some(grade) = grade else {
        // the first change of any of these makes the first node
        let v = s.target_nodes();
        if let (Some(p), true) = (Params::of(s, &v, false, |_| true), !v.is_empty()) {
            if heads {
                g.hint(ui, tr("nodes.none").text, ui.theme.text_3);
            }
            ui.push_scope(("node", 0));
            groups(g, ui, s, p, "node/new");
            ui.pop_scope();
        }
        return;
    };
    for (n, node) in grade.nodes.iter().enumerate() {
        one(g, ui, s, owner, n, node, clips);
    }
    if heads && s.page != crate::session::Page::Color {
        g.shown += 1;
        let r = ui.alloc_fill(30.0);
        let b = Button::new(tr("nodes.open")).icon("wheels").at(r.inset2(dim::PAD, 4.0).left_strip(r.w.min(168.0))).show(ui);
        if b.clicked {
            ui.run("page.color");
        }
    }
}
fn one(g: &mut Grid, ui: &mut Ui, s: &mut Session, owner: ObjId, n: usize, node: &Node, clips: &[Obj]) {
    let obj = Obj::Node(owner, node.id);
    let addr = s.addr(&obj);
    // the same node in the other target clips
    let alike = |s: &Session| {
        let mut v = vec![obj.clone()];
        v.extend(s.same_nodes(owner, node.id, clips.iter().skip(1)));
        v
    };
    let number = format!("{:02}", n + 1);
    let title = if node.label.is_empty() { number.clone() } else { format!("{number} {}", node.label) };
    let searching = !g.find.is_empty() || g.modified;
    let key = format!("node/{number}");
    let named = g.hit(&title) && !g.modified;
    // closed nodes are not evaluated
    let inside = g.reveal.as_deref().is_some_and(|a| a.starts_with(&format!("{addr}.")) || node.windows.iter().any(|w| a.starts_with(&format!("window:{}", w.id))));
    let open = searching || inside || g.is_open(ui, &key, n > 0);
    let objs = if open { alike(s) } else { vec![] };
    let p = if open { Params::of(s, &objs, false, |_| true) } else { None };
    if searching && !named && p.as_ref().is_none_or(|p| p.groups().iter().all(|x| g.rows(p, x, &[]).is_empty())) {
        return;
    }
    let modified = !node.params.is_empty() || node.curves != Curves::default();
    ui.push_scope(("node", node.id));
    let note = if node.windows.is_empty() { kind_name(node.kind).to_string() } else { match node.windows.len() {
        1 => tr("nodes.one_window").text.to_string(),
        n => trf("nodes.n_windows", &[("n", &n.to_string())]),
    } };
    let h = Head { key: &key, title: &title, icon: icon(node.kind), note: &note, addr: &addr, kind: Kind::Node.name(), closed: n > 0, depth: 1, enable: Some(node.enabled), modified };
    let o = g.head(ui, &h, inside);
    g.shown += 1;
    let all = |s: &Session| alike(s).iter().map(|o| s.addr(o)).collect::<Vec<String>>();
    if o.toggled {
        let label = switch_word(node.enabled, &title);
        s.run(ui, "param_set", json!({"targets": all(s), "values": {"enabled": !node.enabled}, "label": label}));
    }
    if o.reset {
        let ops: Vec<_> = all(s).iter().map(|a| json!({"tool": "grade", "args": {"op": "reset", "node": a}})).collect();
        let label = format!("{} · {title}", ui.cmds.label("object.reset"));
        s.run(ui, "batch", json!({"ops": ops, "label": label}));
    }
    if o.open {
        ui.push_scope("params");
        if let Some(mut own) = Params::own(s, &objs, |d| d.id != "enabled") {
            for group in own.groups() {
                for i in g.rows(&own, group, &[]) {
                    g.shown += 1;
                    g.row(ui, s, &mut own, i, None);
                }
            }
            own.apply(ui, s);
        }
        if let Some(p) = p {
            groups(g, ui, s, p, &key);
        }
        let set: Vec<&str> = CURVE_KINDS.iter().filter(|k| !node.curves.get(**k).is_empty()).map(|k| curve_name(*k)).collect();
        if !set.is_empty() {
            g.fact(ui, "curves", tr("nodes.curves").text, &set.join(", "));
        }
        for w in &node.windows {
            window(g, ui, s, owner, node, w);
        }
        ui.pop_scope();
    }
    ui.pop_scope();
}
fn curve_name(k: CurveKind) -> &'static str {
    match k {
        CurveKind::Y => "Y",
        CurveKind::R => "R",
        CurveKind::G => "G",
        CurveKind::B => "B",
        CurveKind::HueHue => tr("curve.hue_hue").text,
        CurveKind::HueSat => tr("curve.hue_sat").text,
        CurveKind::HueLum => tr("curve.hue_lum").text,
        CurveKind::LumSat => tr("curve.lum_sat").text,
        CurveKind::SatSat => tr("curve.sat_sat").text,
        CurveKind::SatLum => tr("curve.sat_lum").text,
    }
}
/// Parameters of a node, tool by tool.
fn groups(g: &mut Grid, ui: &mut Ui, s: &mut Session, mut p: Params, key: &str) {
    p.with_ui(ui);
    let groups = p.groups();
    if groups.len() == 1 {
        for i in g.rows(&p, groups[0], &[]) {
            g.shown += 1;
            g.row(ui, s, &mut p, i, None);
        }
    } else {
        for group in groups {
            let k = format!("{key}/{group}");
            let h = Head { depth: 2, ..Head::new(&k) };
            // what is used is open
            let h = if p.modified(Some(group)) || group == "primary" { h } else { h.closed() };
            g.plain_group(ui, s, &mut p, group, h);
        }
    }
    p.apply(ui, s);
}
fn window(g: &mut Grid, ui: &mut Ui, s: &mut Session, owner: ObjId, node: &Node, w: &Window) {
    let obj = Obj::Window(owner, node.id, w.id);
    let objs = [obj.clone()];
    let name = s.name(&obj);
    let title = if name.is_empty() { Kind::Window.name().to_string() } else { name };
    let addr = s.addr(&obj);
    let p = Params::table(s, &objs, Table::Main, |_| true);
    let own = Params::own(s, &objs, |d| d.id != "enabled");
    let any = |g: &Grid, p: &Option<Params>| p.as_ref().is_some_and(|p| p.groups().iter().any(|x| !g.rows(p, x, &[]).is_empty()));
    if (!g.find.is_empty() || g.modified) && !any(g, &p) && !any(g, &own) && !(g.hit(&title) && !g.modified) {
        return;
    }
    ui.push_scope(("window", w.id));
    let key = format!("window/{}", w.id);
    let modified = p.as_ref().is_some_and(|p| p.modified(None));
    let h = Head { key: &key, title: &title, icon: "window_circle", addr: &addr, kind: Kind::Window.name(), closed: true, depth: 2, enable: Some(!w.disabled), modified, ..Default::default() };
    let o = g.head(ui, &h, false);
    g.shown += 1;
    if o.toggled {
        let label = switch_word(!w.disabled, &title);
        s.run(ui, "param_set", json!({"target": addr, "values": {"enabled": w.disabled}, "label": label}));
    }
    if o.open {
        for mut p in [own, p].into_iter().flatten() {
            p.with_ui(ui);
            let groups = p.groups();
            for group in &groups {
                let rows = g.rows(&p, group, &[]);
                if groups.len() > 1 && !rows.is_empty() {
                    caption(ui, group_name(group));
                }
                for i in rows {
                    g.shown += 1;
                    g.row(ui, s, &mut p, i, None);
                }
            }
            if o.reset {
                for group in groups {
                    p.reset_group(group);
                }
            }
            p.apply(ui, s);
        }
    }
    ui.pop_scope();
}
