//! The graph of a composition (comp-graph), in the widget and the grammar of the node graph of the grade (CO3, C-36): cards are the nodes of the
//! selection, wires are input parameters, thumbnails show what each node makes. What a connection does is asked of the command before it is made.
use crate::objects::*;
use crate::session::Session;
use crate::stamp;
use crate::verbs::grade as verbs;
use pn_base::*;
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_model::comp::{Comp, CompNode, CompRef};
use pn_model::comp_kinds::{self, PortType};
use pn_model::edit as ed;
use pn_model::*;
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;

type Id = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("comp.title", "Composition", "合成"),
    ("comp.none", "The clip has no composition", "片段没有合成"),
    ("comp.none_hint", "A composition is a graph of nodes that makes a picture", "合成是由节点生成画面的图"),
    ("comp.make", "New composition of the clip", "从片段新建合成"),
    ("comp.as_fx", "New composition as effect", "新建合成作为特效"),
    ("comp.empty", "No nodes yet", "还没有节点"),
    ("comp.move", "Move nodes", "移动节点"),
    ("comp.connect", "Connect", "连接"),
    ("comp.disconnect", "Disconnect", "断开"),
    ("comp.insert", "Insert node", "插入节点"),
    ("comp.group", "Group", "编组"),
    ("comp.ungroup", "Ungroup", "取消编组"),
    ("comp.unknown", "This version does not know this node: it hands its input on", "此版本不认识这个节点：原样传递输入"),
    ("comp.up", "Leave the group", "离开编组"),
    ("comp.users", "Shared by {n} clips", "由 {n} 个片段共用"),
    ("comp.nodes_n", "{n} nodes", "{n} 个节点"),
];
/// The composition that is shown, and the clip that uses it.
#[derive(Clone)]
pub struct Shown {
    pub clip: ClipRef,
    pub fx: Option<Id>,
    pub comp: CompRef,
}
impl Session {
    /// The composition of the target clip: the one of the subject, its own, or the first among its effects.
    pub fn target_comp(&self) -> Option<Shown> {
        let c = self.target_clip()?;
        let mut uses: Vec<(Option<Id>, Id)> = vec![];
        if c.kind == ClipKind::Comp {
            uses.push((None, c.comp))
        }
        uses.extend(c.fx.iter().filter(|f| f.comp != 0).map(|f| (Some(f.id), f.comp)));
        let wanted = self.sub.iter().find_map(|o| self.comp_of(o));
        let fx = self.sub.iter().find_map(|o| if let Obj::Fx(_, f) = o { Some(*f) } else { None });
        let at = uses.iter().position(|u| Some(u.1) == wanted && wanted.is_some()).or_else(|| uses.iter().position(|u| u.0.is_some() && u.0 == fx)).unwrap_or(0);
        let (fx, id) = *uses.get(at)?;
        Some(Shown { clip: c, fx, comp: self.f.p.comp(id)?.clone() })
    }
    /// The composition an object belongs to.
    pub fn comp_of(&self, o: &Obj) -> Option<Id> {
        match o {
            Obj::CompNode(c, _) => Some(*c),
            Obj::Param(_) | Obj::Key(..) | Obj::Point(..) => o.parent().and_then(|p| self.comp_of(&p)),
            _ => None,
        }
    }
    pub fn comp_node(&self, comp: Id, node: Id) -> Option<&CompNode> {
        self.f.p.comp(comp)?.find(node)
    }
    /// The clip through which a composition is looked at.
    pub fn comp_clip(&self, comp: Id) -> Option<ClipRef> {
        let uses = |c: &Clip| c.kind == ClipKind::Comp && c.comp == comp || c.fx.iter().any(|f| f.comp == comp);
        if let Some(c) = self.target_clip().filter(|c| uses(c)) {
            return Some(c);
        }
        let q = self.seq()?;
        let users: Vec<&ClipRef> = q.video.iter().flat_map(|t| &t.clips).filter(|c| uses(c)).collect();
        users.iter().find(|c| c.contains(self.f.t)).or(users.first()).map(|c| (*c).clone())
    }
    /// Time of a composition at the playhead.
    pub fn comp_time(&self, comp: Id) -> Time {
        self.comp_clip(comp).map_or(self.f.t, |c| links::comp_time(&self.f.p, &c, self.f.t))
    }
}
/// Name of a node for people.
pub fn node_name(n: &CompNode) -> String {
    match (n.label.as_str(), n.info()) {
        ("", Some(k)) => pick(k.en, k.zh).into(),
        ("", None) => n.kind.clone(),
        (l, _) => l.into(),
    }
}
fn kind_name(id: &str) -> String {
    comp_kinds::kind(id).map_or_else(|| id.into(), |k| pick(k.en, k.zh).into())
}
const CARD: Vec2 = Vec2 { x: 104.0, y: 88.0 };
const LEAST: f64 = 0.6;

// ------------------------------------------------------------------ ports
/// Image and mask ports of a node, by number. A multi merge shows one more than it uses.
fn inputs(n: &CompNode) -> usize {
    match n.info() {
        Some(k) if k.is(comp_kinds::flags::MANY) => (n.inputs.len() + 1).clamp(k.ports.len(), comp_kinds::MAX_PORTS),
        Some(k) => k.ports.len(),
        None => n.inputs.len().max(1),
    }
}
fn mask_port(n: &CompNode) -> Option<usize> {
    n.info().and_then(|k| k.mask_port())
}
/// Nodes with one picture are cards with a key; those with several show a row for each.
fn mixes(n: &CompNode) -> bool {
    let mask = mask_port(n).is_some() as usize;
    inputs(n) > 1 + mask
}
/// Port of the card for a port of the node.
fn card_port(n: &CompNode, i: usize) -> u8 {
    if mixes(n) {
        i as u8
    } else if mask_port(n) == Some(i) {
        KEY_PORT
    } else {
        0
    }
}
/// And back. None: the node has nothing there.
fn node_port(n: &CompNode, p: u8) -> Option<usize> {
    if mixes(n) {
        return ((p as usize) < inputs(n)).then_some(p as usize);
    }
    let mask = mask_port(n);
    match p {
        KEY_PORT => mask,
        _ => (0..inputs(n)).find(|i| Some(*i) != mask),
    }
}
fn size(n: &CompNode) -> Vec2 {
    if mixes(n) { vec2(56.0, 24.0 + 18.0 * inputs(n).max(1) as f32) } else { CARD }
}
fn icon(n: &CompNode) -> &'static str {
    match n.kind.as_str() {
        "merge" | "multi_merge" => "node_layer",
        "dissolve" => "node_parallel",
        "channels" => "node_combiner",
        _ => "node",
    }
}
/// What a node contains, for the footer of its card.
fn glyphs(n: &CompNode) -> Vec<(&'static str, bool)> {
    let mut v = vec![];
    if !n.shapes.is_empty() {
        v.push(("window_pen", false));
    }
    if n.params.keys("track_pos").is_some() || n.kind == "plane" && n.params.any_animated() {
        v.push(("tracker", false));
    }
    if n.params.has_links() {
        v.push(("link", false));
    }
    if n.drop_zone {
        v.push(("media", false));
    }
    if n.params.any_animated() || n.shapes.iter().any(|s| s.animated()) {
        v.push(("keyframe_filled", true));
    }
    v
}
/// Tidy places, left to right in the order of processing.
pub fn tidy(g: &Comp) -> Vec<(Id, Vec2)> {
    let wires: Vec<(usize, usize)> = g.nodes.iter().enumerate().flat_map(|(to, n)| n.inputs.iter().filter_map(move |i| Some((g.index(*i)?, to)))).collect();
    g.nodes.iter().map(|n| n.id).zip(arrange(g.nodes.len(), &wires)).collect()
}
fn places(g: &Comp) -> (HashMap<Id, Vec2>, bool) {
    let clash = g.nodes.iter().enumerate().any(|(i, a)| g.nodes[..i].iter().any(|b| (a.pos[0] - b.pos[0]).abs() < 12.0 && (a.pos[1] - b.pos[1]).abs() < 12.0));
    if clash {
        return (tidy(g).into_iter().collect(), true);
    }
    (g.nodes.iter().map(|n| (n.id, vec2(n.pos[0], n.pos[1]))).collect(), false)
}

// ------------------------------------------------------------------ what can be added
fn kinds_menu() -> Menu {
    let mut m = Menu::new();
    let mut cats: Vec<(&'static str, Vec<String>)> = vec![];
    for id in comp_kinds::all() {
        let Some(k) = comp_kinds::kind(&id).filter(|k| !matches!(k.id, "group" | "input")) else { continue };
        match cats.iter_mut().find(|c| c.0 == k.category) {
            Some(c) => c.1.push(id),
            None => cats.push((k.category, vec![id])),
        }
    }
    for (c, ids) in cats {
        let sub = ids.iter().fold(Menu::new(), |s, id| s.item(&format!("add:{id}"), kind_name(id)));
        m = m.sub(crate::params::group_name(c), sub);
    }
    m
}
#[derive(Clone, Copy)]
struct Seen {
    view: View,
    auto: bool,
    fitted: Option<(Rect, Rect)>,
}
/// Where a new node goes, and the end of a wire that was dropped there: (node, its output?, port of the card).
#[derive(Clone, Copy)]
struct Place {
    at: Vec2,
    from: Option<(Id, bool, u8)>,
}
#[derive(Default)]
pub struct CompGraph {
    views: HashMap<(Id, Id), Seen>,
    /// The group that is open, by composition.
    open: HashMap<Id, Id>,
    thumbs: HashMap<(Id, Id), (u64, Tex)>,
    place: Option<Place>,
    rename: Option<(Id, String, bool)>,
}
impl CompGraph {
    pub fn menu() -> Menu {
        kinds_menu()
    }
    /// The zoom that is shown.
    pub fn zoom(&self, s: &Session) -> f64 {
        s.target_comp().and_then(|c| self.views.get(&(c.comp.id, self.group_of(&c.comp)))).map_or(1.0, |v| v.view.zx)
    }
    fn group_of(&self, c: &Comp) -> Id {
        self.open.get(&c.id).copied().filter(|g| c.find(*g).is_some_and(|n| n.inner.is_some())).unwrap_or(0)
    }
    /// What a choice of the menus does.
    pub fn chosen(&mut self, ui: &mut Ui, s: &mut Session, what: &str) {
        self.add(ui, s, what, None)
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, mut area: Rect, zoom: Option<f64>) {
        let Some(shown) = s.target_comp() else {
            EmptyState { icon: "node_layer", text: tr("comp.none").text, hint: tr("comp.none_hint").text, cmds: &[] }.show(ui, area);
            let Some(c) = s.target_clip().filter(|c| s.is_video(c.id)) else { return };
            let r = rect(area.cx() - 100.0, area.cy() + 50.0, 200.0, 22.0);
            if Button::new(tr("comp.make")).at(r).show(ui).clicked {
                let label = format!("{} · {}", tr("comp.make"), c.name);
                s.run(ui, "comp", json!({"op": "create", "clips": [format!("clip:{}", c.id)], "label": label}));
            }
            if Button::new(tr("comp.as_fx")).at(rect(r.x, r.b() + 6.0, r.w, r.h)).show(ui).clicked {
                let label = format!("{} · {}", tr("comp.as_fx"), c.name);
                s.run(ui, "comp", json!({"op": "effect", "clip": format!("clip:{}", c.id), "label": label}));
            }
            return;
        };
        let comp = shown.comp.clone();
        // the subject says which group is meant
        if let Some(Obj::CompNode(c, n)) = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()) {
            if c == comp.id && comp.node(n).is_none() {
                if let Some(g) = comp.path_to(n).and_then(|p| p.last().copied()) {
                    self.open.insert(comp.id, g);
                }
            }
        }
        let group = self.group_of(&comp);
        let g: &Comp = if group == 0 { &comp } else { comp.find(group).and_then(|n| n.inner.as_deref()).unwrap_or(&comp) };
        // ---- where we are
        let users = s.f.p.comp_users(comp.id).len();
        if group != 0 || users > 1 {
            let mut r = area.cut_t(26.0);
            let t = ui.theme;
            ui.draw.rect(r, t.bg_panel);
            ui.draw.hline(r.x, r.b() - ui.draw.hair(), r.w, t.line_soft);
            r = r.inset2(8.0, 2.0);
            if group != 0 {
                let name = comp.find(group).map(node_name).unwrap_or_default();
                let b = Button::new(tr("comp.up")).icon("chevron_left").small().at(r.cut_l(128.0)).show(ui);
                if b.clicked {
                    let up = comp.path_to(group).and_then(|p| p.last().copied()).unwrap_or(0);
                    self.open.insert(comp.id, up);
                    s.set_sub(Obj::CompNode(comp.id, group));
                    ui.relayout();
                }
                r.cut_l(8.0);
                ui.draw.text_elided(r, &name, T11, t.text_1, Align::Left, Elide::End);
            }
            if users > 1 {
                ui.draw.text_in(r, &trf("comp.users", &[("n", &users.to_string())]), T11, t.text_3, Align::Right);
            }
        }
        // ---- cards
        let (pos, tidied) = places(g);
        let at = |id: Id| pos.get(&id).copied().unwrap_or_default();
        let t = stamp::time(ui, s, shown.clip.id);
        let key = (comp.id, group);
        let h = if self.views.get(&key).is_some_and(|v| v.view.zx > 1.2) { 216 } else { 108 };
        let seen = self.views.get(&key).copied();
        let pics: Vec<Option<Tex>> = g
            .nodes
            .iter()
            .map(|n| {
                if mixes(n) {
                    return None;
                }
                let p = at(n.id);
                match seen {
                    Some(v) if !v.view.rect(area, rect(p.x, p.y, CARD.x, CARD.y)).overlaps(&area) => self.thumbs.get(&(comp.id, n.id)).map(|x| x.1.clone()),
                    _ => self.thumb(s, &shown, n, t, h),
                }
            })
            .collect();
        struct Card {
            number: String,
            label: String,
            seg: String,
            addr: String,
            glyphs: Vec<(&'static str, bool)>,
            error: Option<&'static str>,
        }
        let cards: Vec<Card> = g
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| Card {
                number: format!("{:02}", i + 1),
                label: node_name(n),
                seg: format!("node.{}", n.id),
                addr: format!("comp:{}/{}", comp.id, n.id),
                glyphs: glyphs(n),
                error: n.info().is_none().then(|| tr("comp.unknown").text),
            })
            .collect();
        let holds: Vec<Id> = s.sub.iter().filter(|o| !matches!(o, Obj::CompNode(..))).filter_map(|o| if let Some(Obj::CompNode(c, n)) = o.parent() { (c == comp.id).then_some(n) } else { None }).collect();
        let mut nodes: Vec<GraphNode<Obj>> = g
            .nodes
            .iter()
            .zip(&cards)
            .zip(&pics)
            .map(|((n, c), pic)| {
                let kind = if mixes(n) { CardKind::Mixer { icon: icon(n), inputs: inputs(n), numbered: true } } else { CardKind::Full { thumb: pic.as_ref(), glyphs: &c.glyphs } };
                let mut x = GraphNode::new(Obj::CompNode(comp.id, n.id), kind, at(n.id));
                (x.number, x.label, x.seg, x.addr) = (&c.number, &c.label, &c.seg, &c.addr);
                x.off = !n.enabled;
                x.error = c.error;
                x.holds_subject = holds.contains(&n.id);
                x.hide = if mixes(n) { 0 } else { (node_port(n, 0).is_none() as u8) | (mask_port(n).is_none() as u8) << 1 | ((n.out() != PortType::Mask) as u8) << 2 };
                x
            })
            .collect();
        let last = g.index(g.output);
        let right = nodes.iter().map(|n| n.pos.x + n.size().x).fold(0.0f32, f32::max);
        let oy = last.map_or(33.0, |i| nodes[i].pos.y + size(&g.nodes[i]).y * 0.5 - 12.0);
        let out_key = Obj::Param(format!("comp:{}.output", comp.id).into());
        let mut pill = GraphNode::new(out_key.clone(), CardKind::Output, vec2(right + 48.0, oy));
        pill.seg = "output";
        nodes.push(pill);
        let end = nodes.len() - 1;
        let mut list: Vec<((usize, u8), (usize, u8), String)> = vec![];
        for (to, n) in g.nodes.iter().enumerate() {
            for (i, f) in n.inputs.iter().enumerate().filter(|x| *x.1 != 0 && x.0 < comp_kinds::MAX_PORTS) {
                if let Some(from) = g.index(*f) {
                    let p = card_port(n, i);
                    list.push(((from, if p == KEY_PORT { KEY_PORT } else { 0 }), (to, p), format!("comp:{}/{}.input{i}", comp.id, n.id)));
                }
            }
        }
        if let Some(f) = last {
            list.push(((f, 0), (end, 0), format!("comp:{}.output", comp.id)));
        }
        let wires: Vec<Wire> = list.iter().map(|w| Wire { from: w.0, to: w.1, addr: &w.2 }).collect();
        // ---- view
        let all = nodes.iter().map(|n| rect(n.pos.x, n.pos.y, n.size().x, n.size().y)).reduce(|a, b| a.union(&b)).unwrap_or(rect(0.0, 0.0, 1.0, 1.0));
        let entry = self.views.entry(key).or_insert(Seen { view: View::default(), auto: true, fitted: None });
        match zoom {
            Some(0.0) => (entry.auto, entry.fitted) = (true, None),
            Some(z) => {
                let k = z / entry.view.zx;
                entry.view.zoom_at(area, area.center(), k, k);
                entry.auto = false;
            }
            None => {}
        }
        if entry.auto && !s.dragging() && entry.fitted != Some((all, area)) {
            entry.view.fit(area, all, &NavOpts { min: (LEAST, LEAST), max: (1.0, 1.0), pad: 24.0, ..Default::default() });
            entry.fitted = Some((all, area));
        }
        let mut view = entry.view;
        // ---- the graph: a connection is tried on a copy of the project, so that what is refused says why
        let mut sel = s.sub.clone();
        let was = sel.to_vec();
        let p = s.f.p.clone();
        let target = |to: (usize, u8)| -> Option<(Id, usize)> {
            if to.0 == end { Some((0, 0)) } else { g.nodes.get(to.0).and_then(|n| Some((n.id, node_port(n, to.1)?))) }
        };
        let can = |a: (usize, u8), b: (usize, u8)| -> Result<(), String> {
            let from = g.nodes.get(a.0).map(|n| n.id).ok_or_else(|| tr("comp.unknown").text.to_string())?;
            let (to, port) = target(b).ok_or_else(|| tr("nodes.no_key").text.to_string())?;
            let mut q = Project::clone(&p);
            ed::connect_comp_nodes(&mut q, comp.id, from, to, port).map_err(|e| format!("{e:#}"))
        };
        let out = NodeGraph::new("graph", &wires).minimap().validate(&can).show(ui, area, &nodes, &mut view, &mut sel);
        if let Some(e) = self.views.get_mut(&key) {
            if out.nav.changed {
                (e.auto, e.fitted) = (out.nav.fitted, None);
            }
            e.view = view;
        }
        if ui.input.pressed.is_some() && ui.over(area) {
            s.choose_part();
        }
        if sel.to_vec() != was {
            sel.retain(|o| *o != out_key);
            s.sub = sel;
            s.remember_path();
        } else {
            s.sub.lead = sel.lead.filter(|o| *o != out_key);
        }
        self.label_field(ui, s, area, &view, &comp, g, &at);
        self.drops(ui, s, area, &view, &comp, group);
        // ---- what was done to it
        let (mid, aid) = (ui.id_of("comp.menu"), ui.id_of("comp.add"));
        for e in out.events {
            match e {
                ItemEvent::Verb(c) => verbs::part_verb(s, ui, &c),
                ItemEvent::Rename(Obj::CompNode(_, n)) => self.rename = g.node(n).map(|x| (n, x.label.clone(), true)),
                ItemEvent::Open(Obj::CompNode(c, n)) => match g.node(n) {
                    Some(x) if x.inner.is_some() => {
                        self.open.insert(c, n);
                        ui.relayout();
                    }
                    Some(x) => {
                        if let Some(d) = x.schema().and_then(|s| s.defs.first()) {
                            s.set_sub(Obj::Param(format!("comp:{c}/{n}.{}", d.id).into()));
                        }
                    }
                    None => {}
                },
                ItemEvent::Menu(Some(o), _) if o != out_key => ui.open_context_menu(mid),
                ItemEvent::Menu(..) | ItemEvent::Create(_) => {
                    self.place = Some(Place { at: out.at, from: None });
                    ui.open_context_menu(aid);
                }
                _ => {}
            }
        }
        let c = comp.id;
        let id_at = |i: usize| g.nodes.get(i).map_or(0, |n| n.id);
        let label = |what: &str| format!("{what} · {}", comp.name);
        let cut = |w: &((usize, u8), (usize, u8), String)| -> Option<Value> {
            let (to, port) = target(w.1)?;
            // the output always shows something: its wire is put elsewhere, not cut
            (to != 0).then(|| json!({"op": "disconnect", "comp": c, "to": to, "port": port}))
        };
        for a in out.acts {
            match a {
                GraphAct::Move { to, phase } => {
                    let mut pos: Map<String, Value> = Map::new();
                    if tidied {
                        for n in &g.nodes {
                            let p = at(n.id);
                            pos.insert(n.id.to_string(), json!([p.x, p.y]));
                        }
                    }
                    for (i, p) in to.iter().filter(|x| id_at(x.0) != 0) {
                        pos.insert(id_at(*i).to_string(), json!([p.x, p.y]));
                    }
                    if !pos.is_empty() {
                        s.set(ui, phase, &label(tr("comp.move").text), "comp", json!({"op": "move", "comp": c, "positions": pos}));
                    }
                }
                GraphAct::Copy(to) => {
                    let ids: Vec<Id> = to.iter().map(|x| id_at(x.0)).filter(|i| *i != 0).collect();
                    if let (false, Some(first)) = (ids.is_empty(), to.iter().find(|x| id_at(x.0) != 0)) {
                        let by = [first.1.x, first.1.y];
                        s.run(ui, "comp", json!({"op": "duplicate", "comp": c, "group": group, "nodes": ids, "pos": by, "label": label(&ui.cmds.label("object.duplicate"))}));
                    }
                }
                GraphAct::Connect { from, to, replaces } => {
                    let Some((dst, port)) = target(to) else { continue };
                    let mut ops = vec![];
                    if let Some(x) = replaces.and_then(|w| list.get(w)).filter(|w| w.1 != to).and_then(&cut) {
                        ops.push(json!({"tool": "comp", "args": x}));
                    }
                    ops.push(json!({"tool": "comp", "args": {"op": "connect", "comp": c, "from": id_at(from.0), "to": dst, "port": port}}));
                    s.run(ui, "batch", json!({"ops": ops, "label": label(tr("comp.connect").text)}));
                }
                GraphAct::Disconnect(w) => {
                    if let Some(mut a) = list.get(w).and_then(&cut) {
                        a["label"] = json!(label(tr("comp.disconnect").text));
                        s.run(ui, "comp", a);
                    }
                }
                GraphAct::Add { from, at, detached } => {
                    if let Some(mut a) = detached.and_then(|w| list.get(w)).and_then(&cut) {
                        a["label"] = json!(label(tr("comp.disconnect").text));
                        s.run(ui, "comp", a);
                    }
                    self.place = Some(Place { at, from: Some((id_at(from.node), from.out, from.port)) });
                    ui.open_context_menu(aid);
                }
                GraphAct::Insert { node, wire } => {
                    if let Some((to, port)) = list.get(wire).and_then(|w| target(w.1)).filter(|x| x.0 != 0 || group == 0) {
                        s.run(ui, "comp", json!({"op": "insert", "comp": c, "node": id_at(node), "to": to, "port": port, "label": label(tr("comp.insert").text)}));
                    }
                }
            }
        }
        // ---- menus
        if ui.popup_open(aid) {
            if let Some(x) = ui.context_menu_at(aid, kinds_menu) {
                let p = self.place.take();
                self.add(ui, s, &x, p);
            }
        }
        if ui.popup_open(mid) {
            let chosen: Vec<Id> = s.sub.iter().filter_map(|o| if let Obj::CompNode(k, n) = o { (*k == c).then_some(*n) } else { None }).collect();
            if let Some(n) = chosen.last().and_then(|n| g.node(*n)) {
                let (name, addr) = (node_name(n), format!("comp:{c}/{}", n.id));
                let is_group = n.inner.is_some();
                let extra = Menu::new().sub(tr("nodes.add").text, kinds_menu()).item("group", tr("comp.group").text);
                let extra = if is_group { extra.item("ungroup", tr("comp.ungroup").text) } else { extra };
                let m = crate::kinds::menu(ui, s, &Obj::CompNode(c, n.id), &name, &addr, &verbs::part_available, extra);
                if let Some(x) = ui.context_menu_at(mid, move || m) {
                    match x.as_str() {
                        "group" => {
                            s.run(ui, "comp", json!({"op": "group", "comp": c, "nodes": chosen, "label": label(tr("comp.group").text)}));
                        }
                        "ungroup" => {
                            s.run(ui, "comp", json!({"op": "ungroup", "comp": c, "node": n.id, "label": label(tr("comp.ungroup").text)}));
                        }
                        x if x.starts_with("object.") => verbs::part_verb(s, ui, x),
                        x => self.add(ui, s, x, None),
                    }
                }
            }
        }
    }
    /// What a node makes, as a picture: the composition with that node as its output.
    fn thumb(&mut self, s: &Session, shown: &Shown, n: &CompNode, t: Time, h: u32) -> Option<Tex> {
        let key = (shown.comp.id, n.id);
        let what = stamp::comp(s, &shown.comp);
        let st = stamp::mix(stamp::mix(what, stamp::clip(s, shown.clip.id).unwrap_or(0)), stamp::mix(n.id, t.0 as u64));
        if let Some((k, x)) = self.thumbs.get(&key) {
            if *k == st && x.height() >= h * 9 / 10 {
                return Some(x.clone());
            }
        }
        let (p, seq, owner, node, comp, fx) = (s.f.p.clone(), s.seq()?.clone(), shown.clip.id, n.id, shown.comp.id, shown.fx);
        let made = s.app.engine.thumbs.draft(st, h, Prio::Visible, move || {
            let mut q = Project::clone(&p);
            let path = q.comp(comp).and_then(|c| c.path_to(node)).context("no node")?;
            let c = q.comp_mut(comp)?;
            c.output = path.first().copied().unwrap_or(node);
            for (i, g) in path.iter().enumerate() {
                let inner = c.graph_mut(*g).context("no group")?;
                inner.output = path.get(i + 1).copied().unwrap_or(node)
            }
            // the clip alone, whole and opaque, up to this composition
            let x = q.seq_mut(seq.id)?.clip_mut(owner).context("no clip")?;
            x.enabled = true;
            (x.head, x.tail) = (None, None);
            x.set_fade_in(Time::ZERO);
            x.set_fade_out(Time::ZERO);
            x.video = Default::default();
            let keep = fx.and_then(|f| x.fx.iter().position(|e| e.id == f)).map_or(0, |i| i + 1);
            x.fx.truncate(keep);
            let q = Arc::new(q);
            let s = q.seq(seq.id).context("no timeline")?.clone();
            Ok((q, s, t, Some(owner)))
        });
        if let Some(x) = made {
            if self.thumbs.len() > 400 {
                self.thumbs.clear();
            }
            self.thumbs.insert(key, (st, x));
        }
        self.thumbs.get(&key).map(|x| x.1.clone())
    }
    #[allow(clippy::too_many_arguments)]
    fn label_field(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, v: &View, comp: &Comp, g: &Comp, at: &dyn Fn(Id) -> Vec2) {
        let Some((id, text, fresh)) = &mut self.rename else { return };
        let Some(n) = g.node(*id) else {
            self.rename = None;
            return;
        };
        let p = at(*id);
        let r = v.rect(area, rect(p.x, p.y, CARD.x, 18.0));
        let r = rect(r.x + 18.0, r.y - 1.0, (r.w - 18.0).max(90.0), dim::CTL_S);
        let f = TextField::new(tr("nodes.label")).at(r).show(ui, text);
        if std::mem::take(fresh) {
            ui.set_focus(f.id, false);
        } else if f.ended || f.cancelled || f.focus_lost {
            let (id, text) = (*id, text.clone());
            self.rename = None;
            if !f.cancelled && n.label != text {
                let label = format!("{} · {}", tr("nodes.label"), node_name(n));
                s.run(ui, "param_set", json!({"targets": [format!("comp:{}/{id}", comp.id)], "values": {"label": text}, "label": label}));
            }
        }
    }
    /// Media, timelines and effects dropped on the graph are new nodes there.
    fn drops(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, v: &View, comp: &Comp, group: Id) {
        let fits = |d: &ObjDrag| matches!(d.0.first(), Some(Obj::Media(_) | Obj::Timeline(_))) || matches!(d.0.first(), Some(Obj::Preset(p)) if p.starts_with("fx:"));
        let Some(d) = ui.dragged::<ObjDrag>().filter(|d| fits(d)) else { return };
        let Some(drop) = ui.drop_target::<ObjDrag>(area, |_| true) else { return };
        if !drop.over {
            return;
        }
        ui.draw.stroke(area.inset(1.0), 0.0, 2.0, ui.theme.accent);
        if !drop.dropped {
            return;
        }
        let w = v.to_world(area, ui.input.mouse);
        let mut ops = vec![];
        for (i, o) in d.0.iter().enumerate() {
            let pos = json!([(w.0 as f32 - CARD.x * 0.5).round(), (w.1 as f32 - CARD.y * 0.5).round() + 104.0 * i as f32]);
            let mut a = match o {
                Obj::Media(m) => json!({"kind": "media", "media": format!("media:{m}")}),
                Obj::Timeline(t) => json!({"kind": "timeline", "source": format!("timeline:{t}")}),
                Obj::Preset(p) => {
                    let (base, values) = crate::browser::apply::resolve(p);
                    let mut a = json!({"kind": base.replace("fx:", "fx.")});
                    if !values.is_empty() {
                        a["values"] = serde_json::Value::Object(values);
                    }
                    a
                }
                _ => continue,
            };
            (a["op"], a["comp"], a["pos"]) = (json!("add"), json!(comp.id), pos);
            if group != 0 {
                a["group"] = json!(group);
            }
            ops.push(json!({"tool": "comp", "args": a}));
        }
        let label = format!("{} · {}", tr("nodes.add"), comp.name);
        s.run(ui, "batch", json!({"ops": ops, "label": label}));
    }
    /// Adds what the menu says: behind the chosen node, or at a place with the wire that was dropped there.
    fn add(&mut self, ui: &mut Ui, s: &mut Session, what: &str, place: Option<Place>) {
        let (Some(kind), Some(shown)) = (what.strip_prefix("add:"), s.target_comp()) else { return };
        let (c, group) = (shown.comp.id, self.group_of(&shown.comp));
        let g = if group == 0 { &*shown.comp } else { shown.comp.find(group).and_then(|n| n.inner.as_deref()).unwrap_or(&shown.comp) };
        let Some(k) = comp_kinds::kind(kind) else { return };
        let label = format!("{} · {}", kind_name(kind), shown.comp.name);
        let mut a = json!({"op": "add", "comp": c, "kind": kind});
        if group != 0 {
            a["group"] = json!(group);
        }
        let mut ops = vec![];
        match place {
            Some(p) => {
                a["pos"] = json!([(p.at.x - CARD.x * 0.5).round(), (p.at.y - CARD.y * 0.5).round()]);
                ops.push(json!({"tool": "comp", "args": a}));
                match p.from {
                    // a wire from an output: to the first port that takes it
                    Some((n, true, port)) if n != 0 => {
                        let mask = port == KEY_PORT || g.node(n).is_some_and(|x| x.out() == PortType::Mask);
                        let to = if mask { k.mask_port().or_else(|| (0..k.ports.len()).find(|i| k.ports[*i].ty == PortType::Mask)) } else { (0..k.ports.len()).find(|i| k.ports[*i].ty == PortType::Image) };
                        if let Some(i) = to {
                            ops.push(json!({"tool": "comp", "args": {"op": "connect", "comp": c, "from": n, "to": "$0.node", "port": i}}));
                        }
                    }
                    Some((n, false, port)) if n != 0 => {
                        if let Some(i) = g.node(n).and_then(|x| node_port(x, port)) {
                            ops.push(json!({"tool": "comp", "args": {"op": "connect", "comp": c, "from": "$0.node", "to": n, "port": i}}));
                        }
                    }
                    Some((0, false, _)) => ops.push(json!({"tool": "comp", "args": {"op": "connect", "comp": c, "from": "$0.node", "to": 0}})),
                    _ => {}
                }
            }
            None => {
                let chosen = s.sub.iter().filter_map(|o| if let Obj::CompNode(x, n) = o { (*x == c && g.node(*n).is_some()).then_some(*n) } else { None }).last();
                let takes = k.ports.first().is_some_and(|p| p.ty == PortType::Image);
                if let Some(n) = chosen.or((g.output != 0).then_some(g.output)).filter(|_| takes) {
                    a["after"] = json!(n);
                }
                ops.push(json!({"tool": "comp", "args": a}));
            }
        }
        if kind == "mask.path" {
            ops.push(json!({"tool": "comp", "args": {"op": "shape_add", "comp": c, "node": "$0.node", "shape": "ellipse"}}));
        }
        if let Some(id) = s.run(ui, "batch", json!({"ops": ops, "label": label})).and_then(|o| o.json["results"][0]["node"].as_u64().or_else(|| o.json["results"][0]["node"].as_str()?.rsplit('/').next()?.parse().ok())) {
            s.set_sub(Obj::CompNode(c, id));
        }
    }
}
// ------------------------------------------------------------------ verbs
/// Verbs (GT-3) of nodes of compositions. False: not a matter of them.
pub fn verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let list: Vec<(Id, Id)> = v.iter().filter_map(|o| if let Obj::CompNode(c, n) = o { Some((*c, *n)) } else { None }).collect();
    let Some((c, first)) = list.first().copied() else { return false };
    let mine: Vec<Id> = list.iter().filter(|x| x.0 == c).map(|x| x.1).collect();
    let addr: Vec<String> = mine.iter().map(|n| format!("comp:{c}/{n}")).collect();
    let name = s.comp_node(c, first).map(node_name).unwrap_or_default();
    let label = format!("{} · {}", ui.cmds.label(id), if mine.len() > 1 { format!("{} {}", mine.len(), Kind::Node.name()) } else { name.clone() });
    let select = |s: &mut Session, o: Option<pn_commands::Out>| {
        let new: Vec<Obj> = o.iter().flat_map(|o| o.json["nodes"].as_array().cloned().unwrap_or_default()).filter_map(|x| x.as_u64().or_else(|| x.as_str()?.rsplit('/').next()?.parse().ok())).map(|n| Obj::CompNode(c, n)).collect();
        if !new.is_empty() {
            s.sub.set(new);
            s.remember_path();
        }
    };
    match id {
        "object.remove" | "object.removeClose" => {
            s.run(ui, "comp", json!({"op": "remove", "comp": c, "nodes": mine, "label": label}));
        }
        "object.enable" => {
            let on = mine.iter().any(|n| s.comp_node(c, *n).is_some_and(|n| n.enabled));
            s.run(ui, "param_set", json!({"targets": addr, "values": {"enabled": !on}, "label": label}));
        }
        "object.reset" => {
            let values = |n: Id| -> Map<String, Value> {
                let Some(x) = s.comp_node(c, n) else { return Map::new() };
                x.params.iter().map(|p| (p.id.to_string(), Value::Null)).collect()
            };
            let ops: Vec<Value> = mine.iter().map(|n| (n, values(*n))).filter(|x| !x.1.is_empty()).map(|(n, v)| json!({"tool": "param_set", "args": {"targets": [format!("comp:{c}/{n}")], "values": v}})).collect();
            if !ops.is_empty() {
                s.run(ui, "batch", json!({"ops": ops, "label": label}));
            }
        }
        "object.copy" | "object.cut" => {
            if s.run(ui, "comp", json!({"op": "copy", "comp": c, "nodes": mine})).is_some() {
                let t = s.app.clipboard().to_string();
                ui.plat.set_clipboard_text(&t);
                ui.set_hint(&trf("grade.copied", &[("name", &name)]));
            }
            if id == "object.cut" {
                s.run(ui, "comp", json!({"op": "remove", "comp": c, "nodes": mine, "label": label}));
            }
        }
        "object.paste" | "object.pasteInsert" | "object.pasteOnto" => {
            if s.app.clipboard()["pounce"] != "comp_nodes" {
                let why = if s.app.clipboard().is_null() { "obj.empty_clipboard" } else { "obj.other_clipboard" };
                ui.set_hint(&format!("{}: {}", ui.cmds.label(id), tr(why)));
                return true;
            }
            let group = s.f.p.comp(c).and_then(|g| g.path_to(first)).and_then(|p| p.last().copied()).unwrap_or(0);
            let o = s.run(ui, "comp", json!({"op": "paste", "comp": c, "group": group, "label": label}));
            select(s, o)
        }
        "object.duplicate" => {
            let o = s.run(ui, "comp", json!({"op": "duplicate", "comp": c, "nodes": mine, "label": label}));
            select(s, o)
        }
        "object.address" => {
            ui.plat.set_clipboard_text(&addr.join(" "));
            ui.set_hint(&addr.join(" "));
        }
        _ => return false,
    }
    true
}

// ------------------------------------------------------------------ Inspector
/// The nodes of the composition that are chosen: their parameters; and what the composition offers to its user.
pub fn inspector(g: &mut crate::inspector::grid::Grid, ui: &mut Ui, s: &mut Session) {
    use crate::inspector::grid::Head;
    use crate::params::{Params, Table};
    let Some(shown) = s.target_comp() else { return };
    let c = shown.comp.id;
    let chosen: Vec<Id> = {
        let mut v: Vec<Id> = s
            .sub
            .iter()
            .filter_map(|o| match (o, o.parent()) {
                (Obj::CompNode(x, n), _) if *x == c => Some(*n),
                (_, Some(Obj::CompNode(x, n))) if x == c => Some(n),
                _ => None,
            })
            .collect();
        v.dedup();
        if v.is_empty() && shown.comp.output != 0 {
            v.push(shown.comp.output);
        }
        v
    };
    let title = tr("comp.title").text;
    if !g.plain(title) && g.find.is_empty() {
        return;
    }
    let note = trf("comp.nodes_n", &[("n", &shown.comp.all_nodes().len().to_string())]);
    if g.find.is_empty() && !g.modified {
        let o = g.head(ui, &Head { key: "clip/comp", title, note: &note, icon: "node_layer", ..Default::default() }, false);
        g.shown += 1;
        if !o.open {
            return;
        }
    }
    for n in chosen {
        let Some(node) = s.comp_node(c, n).cloned() else { continue };
        let obj = Obj::CompNode(c, n);
        let name = node_name(&node);
        let addr = format!("comp:{c}/{n}");
        let mut p = Params::table(s, std::slice::from_ref(&obj), Table::Main, |_| true);
        let named = g.hit(&name) && !g.modified;
        let rows: Vec<(String, Vec<usize>)> = match &p {
            Some(p) => p.groups().into_iter().map(|x| (x.to_string(), if named { p.of_group(x) } else { g.rows(p, x, &[]) })).filter(|x| !x.1.is_empty()).collect(),
            None => vec![],
        };
        if rows.is_empty() && !named {
            continue;
        }
        ui.push_scope(("comp", n));
        let modified = p.as_ref().is_some_and(|p| p.modified(None));
        let key = format!("comp/{}", node.kind);
        let h = Head { key: &key, title: &name, icon: "node", addr: &addr, kind: Kind::Node.name(), depth: 1, enable: Some(node.enabled), modified, ..Default::default() };
        let o = g.head(ui, &h, false);
        if o.toggled {
            verb(s, ui, "object.enable", std::slice::from_ref(&obj));
        }
        if o.reset {
            verb(s, ui, "object.reset", std::slice::from_ref(&obj));
        }
        g.shown += 1 + rows.iter().map(|r| r.1.len()).sum::<usize>();
        if o.open {
            match &mut p {
                None => g.hint(ui, tr("comp.unknown").text, ui.theme.err),
                Some(p) => {
                    ui.push_scope("params");
                    let several = rows.len() > 1;
                    for (group, rows) in rows {
                        if several && !group.is_empty() {
                            crate::inspector::fx::caption(ui, crate::params::group_name(&group));
                        }
                        for i in rows {
                            g.row(ui, s, p, i, None);
                        }
                    }
                    ui.pop_scope();
                }
            }
        }
        ui.pop_scope();
        if let Some(p) = p {
            p.apply(ui, s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ports_of_cards_are_ports_of_nodes() {
        for id in comp_kinds::all() {
            let n = CompNode::new(1, &id);
            for i in 0..inputs(&n).min(n.info().map_or(0, |k| k.ports.len())) {
                let p = card_port(&n, i);
                // what a card shows as one port leads to the first of them
                let back = node_port(&n, p).unwrap_or_else(|| panic!("{id} {i}"));
                assert!(back == i || !mixes(&n) && card_port(&n, back) == p, "{id}: port {i} comes back as {back}");
            }
        }
        let merge = CompNode::new(1, "merge");
        assert!(mixes(&merge) && node_port(&merge, 1) == Some(1));
        let blur = CompNode::new(1, "fx.gaussian_blur");
        assert!(!mixes(&blur) && node_port(&blur, KEY_PORT) == mask_port(&blur) && mask_port(&blur).is_some());
        let loader = CompNode::new(1, "media");
        assert_eq!(node_port(&loader, 0), None);
    }
    #[test]
    fn untouched_places_are_tidied() {
        let mut g = Comp { nodes: vec![CompNode::new(1, "media"), CompNode::new(2, "transform")], output: 2, ..Default::default() };
        g.nodes[1].connect(0, 1);
        let (p, made) = places(&g);
        assert!(made && p[&1].x < p[&2].x);
        g.nodes[1].pos = [300.0, 40.0];
        assert!(!places(&g).1);
    }
}
