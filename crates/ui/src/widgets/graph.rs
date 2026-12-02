//! Node graph (C-36): grades and effects in one graph. Cards are objects of the application's selection; wires are input parameters.
use super::*;
use crate::color::Color;
use crate::core::grammar;
use crate::core::{
    Axes, CmdPhase, Cursor, EditPhase, ItemEvent, ItemOut, Items, ItemsOpts, Key, Mods, Nav, NavOpts, RectExt, Selection, Sense, View,
};
use crate::i18n::{tr, trf};
use crate::render::{Align, BoxStyle, ImageOpts, Radii};
use crate::text::{Elide, Font};
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};
use pn_gpu::Tex;
use std::hash::Hash;

mod card;
mod layout;
pub use layout::*;

/// Column and row pitch of the layout grid.
pub const GRAPH_GRID: Vec2 = Vec2 { x: 120.0, y: 104.0 };
/// Port index of the key input and output.
pub const KEY_PORT: u8 = 200;
/// Distance at which a dragged wire or card finds its target.
const REACH: f32 = 14.0;

/// What a card looks like.
#[derive(Copy, Clone)]
pub enum CardKind<'a> {
    /// Corrector or effect: thumbnail and up to eight glyphs of what it contains (name, in accent).
    Full {
        thumb: Option<&'a Tex>,
        glyphs: &'a [(&'a str, bool)],
    },
    /// Graph input.
    Source,
    /// Graph output.
    Output,
    /// Parallel or layer mixer with `inputs` inputs; layers number them bottom to top.
    Mixer {
        icon: &'a str,
        inputs: usize,
        numbered: bool,
    },
    Splitter,
    Combiner,
    /// Color space transform: text such as "S-Log3 → DI".
    Transform {
        text: &'a str,
    },
}
/// Progress of a node cache.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CacheState {
    User,
    Done,
    Busy,
}
/// One card. Build with `GraphNode::new(key, kind, pos)` and set what applies.
#[derive(Copy, Clone)]
pub struct GraphNode<'a, K> {
    pub key: K,
    pub kind: CardKind<'a>,
    /// Top left corner in graph units (points at 100 %).
    pub pos: Vec2,
    /// "01".
    pub number: &'a str,
    pub label: &'a str,
    /// Automation segment ("node.3") and address for agents.
    pub seg: &'a str,
    pub addr: &'a str,
    /// Colour it is marked with.
    pub color: Option<Color>,
    /// Disabled with `D`.
    pub off: bool,
    pub solo: bool,
    /// Another node is soloed: drawn as disabled.
    pub silenced: bool,
    pub locked: bool,
    /// A window or parameter in it is the subject.
    pub holds_subject: bool,
    pub cache: Option<CacheState>,
    pub error: Option<&'a str>,
    /// Ports a full card does not have: 1 the input, 2 the key input, 4 the key output.
    pub hide: u8,
}
impl<'a, K> GraphNode<'a, K> {
    pub fn new(key: K, kind: CardKind<'a>, pos: Vec2) -> Self {
        GraphNode {
            key,
            kind,
            pos,
            number: "",
            label: "",
            seg: "",
            addr: "",
            color: None,
            off: false,
            solo: false,
            silenced: false,
            locked: false,
            holds_subject: false,
            cache: None,
            error: None,
            hide: 0,
        }
    }
    pub fn size(&self) -> Vec2 {
        match self.kind {
            CardKind::Full { .. } => vec2(104.0, 88.0),
            CardKind::Source | CardKind::Output => vec2(64.0, 24.0),
            CardKind::Mixer { inputs, .. } => vec2(56.0, 24.0 + 18.0 * inputs.max(1) as f32),
            CardKind::Splitter | CardKind::Combiner => vec2(56.0, 78.0),
            CardKind::Transform { .. } => vec2(104.0, 44.0),
        }
    }
    fn rect(&self) -> Rect {
        let s = self.size();
        rect(self.pos.x, self.pos.y, s.x, s.y)
    }
    /// Ports relative to the top left corner: (is output, index, position).
    fn ports(&self) -> Vec<(bool, u8, Vec2)> {
        let s = self.size();
        match self.kind {
            CardKind::Full { .. } => {
                let mut v = vec![
                    (false, 0, vec2(0.0, 45.0)),
                    (true, 0, vec2(104.0, 45.0)),
                    (false, KEY_PORT, vec2(0.0, 80.0)),
                    (true, KEY_PORT, vec2(104.0, 80.0)),
                ];
                let gone = |out: bool, p: u8| match (out, p) {
                    (false, 0) => self.hide & 1 != 0,
                    (false, _) => self.hide & 2 != 0,
                    (true, 0) => false,
                    (true, _) => self.hide & 4 != 0,
                };
                v.retain(|p| !gone(p.0, p.1));
                v
            }
            CardKind::Source => vec![(true, 0, vec2(64.0, 12.0))],
            CardKind::Output => vec![(false, 0, vec2(0.0, 12.0))],
            CardKind::Mixer { inputs, .. } => {
                let mut v: Vec<_> = (0..inputs).map(|i| (false, i as u8, vec2(0.0, 24.0 + 9.0 + 18.0 * i as f32))).collect();
                v.push((true, 0, vec2(56.0, s.y * 0.5)));
                v
            }
            CardKind::Splitter => {
                let mut v = vec![(false, 0, vec2(0.0, 39.0))];
                v.extend((0..3).map(|i| (true, i as u8, vec2(56.0, 33.0 + 18.0 * i as f32))));
                v
            }
            CardKind::Combiner => {
                let mut v: Vec<_> = (0..3).map(|i| (false, i as u8, vec2(0.0, 33.0 + 18.0 * i as f32))).collect();
                v.push((true, 0, vec2(56.0, 39.0)));
                v
            }
            CardKind::Transform { .. } => vec![(false, 0, vec2(0.0, 22.0)), (true, 0, vec2(104.0, 22.0))],
        }
    }
    fn port(&self, out: bool, i: u8) -> Vec2 {
        let p = self.ports();
        p.iter().find(|p| p.0 == out && p.1 == i).or(p.iter().find(|p| p.0 == out)).map_or(vec2(0.0, 0.0), |p| p.2) + self.pos
    }
}
/// One end of a wire: node index, output or input, port.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub node: usize,
    pub out: bool,
    pub port: u8,
}
/// Connection between two nodes (indices into the node list). Key wires use `KEY_PORT` at both ends.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Wire<'a> {
    pub from: (usize, u8),
    pub to: (usize, u8),
    /// Address of the input parameter it is ("node:12/3.input").
    pub addr: &'a str,
}
impl Wire<'_> {
    pub fn is_key(&self) -> bool {
        self.to.1 == KEY_PORT
    }
}
/// What the user did to the graph.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphAct {
    /// New positions of the dragged nodes.
    Move { to: Vec<(usize, Vec2)>, phase: EditPhase },
    /// ⌥-drag: copies at these positions.
    Copy(Vec<(usize, Vec2)>),
    /// Connect an output to an input; `replaces` is a wire that was picked up and leaves its old place.
    Connect { from: (usize, u8), to: (usize, u8), replaces: Option<usize> },
    /// A wire was dropped on empty canvas: offer to add a node there.
    Add { from: Port, at: Vec2, detached: Option<usize> },
    /// A card was dropped on a wire.
    Insert { node: usize, wire: usize },
    /// ⌫ with a wire as subject.
    Disconnect(usize),
}
pub struct GraphOut<K> {
    pub events: Vec<ItemEvent<K>>,
    pub acts: Vec<GraphAct>,
    pub nav: Nav,
    /// Pointer position of an `ItemEvent::Menu` or `Create` in graph units.
    pub at: Vec2,
    /// The card under the pointer.
    pub hovered: Option<usize>,
}
/// Dry run of a connection: Err = why not.
pub type CanConnect<'a> = &'a dyn Fn((usize, u8), (usize, u8)) -> Result<(), String>;
/// What lies behind the cards: drawn and pressed before them, in front of the canvas.
pub type Behind<'a> = &'a dyn Fn(&mut Ui, Rect, &View);
pub struct NodeGraph<'a> {
    key: &'a str,
    wires: &'a [Wire<'a>],
    can: Option<CanConnect<'a>>,
    map: bool,
    behind: Option<Behind<'a>>,
}
#[derive(Default, Clone)]
struct State {
    /// End of the wire being dragged that stays.
    wire: Option<(Port, Option<usize>)>,
    /// End of a wire that was pressed by a key: the next one is its other end.
    armed: Option<Port>,
    on_wire: bool,
    base: Vec<(usize, Vec2)>,
    last: Vec<(usize, Vec2)>,
    copying: bool,
}
impl<'a> NodeGraph<'a> {
    pub fn new(key: &'a str, wires: &'a [Wire<'a>]) -> Self {
        NodeGraph { key, wires, can: None, map: false, behind: None }
    }
    /// Notes and fields behind the cards.
    pub fn behind(mut self, f: Behind<'a>) -> Self {
        self.behind = Some(f);
        self
    }
    /// Small map in the corner while the graph does not fit the view; pressing or dragging it pans.
    pub fn minimap(mut self) -> Self {
        self.map = true;
        self
    }
    /// Validate connections while a wire is dragged (cycles, kinds). Kinds and direction are checked already.
    pub fn validate(mut self, f: CanConnect<'a>) -> Self {
        self.can = Some(f);
        self
    }
    pub fn show<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        r: Rect,
        nodes: &[GraphNode<K>],
        view: &mut View,
        sel: &mut Selection<K>,
    ) -> GraphOut<K> {
        let t = ui.theme;
        let id = ui.make_id(self.key);
        ui.push_scope_id(id, self.key);
        let area = ui.draw.snap_rect(r);
        let mut acts = vec![];
        let all = nodes.iter().map(GraphNode::rect).reduce(|a, b| a.union(&b)).unwrap_or(rect(0.0, 0.0, 1.0, 1.0));
        let o = NavOpts { axes: Axes::Uniform, min: (0.4, 0.4), max: (2.0, 2.0), fit: Some(all), pad: 24.0, ..Default::default() };
        ui.draw.push_scroll_clip(area);
        ui.draw.rect(area, t.bg_well);
        let nav = ui.canvas("view", area, view, &o);
        let v = *view;
        self.dots(ui, area, &v);
        let mut st = ui.remove_state::<State>(id).unwrap_or_default();
        // Positions glide when the layout changes by itself (m.settle), never under the pointer.
        let still = st.base.is_empty();
        let pos: Vec<Vec2> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let k = id.child(("pos", i));
                let m = if still { M_SETTLE } else { crate::core::Motion::Instant };
                vec2(ui.animate(k.child("x"), n.pos.x, m), ui.animate(k.child("y"), n.pos.y, m))
            })
            .collect();
        let nodes: Vec<GraphNode<K>> = nodes.iter().zip(&pos).map(|(n, p)| GraphNode { pos: *p, ..n.clone() }).collect();
        let scr = |p: Vec2| v.to_screen(area, (p.x as f64, p.y as f64));
        let k = v.zx as f32;
        let curve = |w: &Wire| {
            let (a, b) = (scr(nodes[w.from.0].port(true, w.from.1)), scr(nodes[w.to.0].port(false, w.to.1)));
            wire_path(a, b, k)
        };
        let wires: Vec<(usize, &Wire)> =
            self.wires.iter().enumerate().filter(|(_, w)| w.from.0 < nodes.len() && w.to.0 < nodes.len()).collect();
        // Background, marquee and card gestures come first in hit order, then wires, then cards and ports.
        let range = |a: &K, b: &K| -> Vec<K> {
            let f = |k: &K| nodes.iter().position(|n| n.key == *k).unwrap_or(0);
            let (a, b) = (f(a), f(b));
            nodes[a.min(b)..=a.max(b)].iter().map(|n| n.key.clone()).collect()
        };
        let opts = ItemsOpts { movable: true, verbs: true, create: true, clears: true, ..Default::default() };
        let mut it = Items::begin(ui, "nodes", area, sel, &range, opts);
        if let Some(f) = self.behind {
            f(ui, area, &v)
        }
        let at = {
            let w = v.to_world(area, ui.input.mouse);
            vec2(w.0 as f32, w.1 as f32)
        };
        let hot_wire = self.wires_input(ui, area, id, &wires, &curve, &nodes, &mut st, &mut acts);
        let insert = self.insertion(ui, &nodes, &wires, &curve, it.selection(), &st, &scr);
        for (i, w) in &wires {
            let lifted = st.wire.is_some_and(|s| s.1 == Some(*i)) && !grammar::makes_copy(ui.input.mods);
            let subject = !w.addr.is_empty() && ui.subject() == w.addr;
            if subject {
                ui.mark_subject();
            }
            if !lifted {
                self.wire(ui, curve(w), w.is_key(), hot_wire == Some(*i), subject, insert.is_some_and(|x| x.1 == *i));
            }
        }
        // Cards.
        let mut outs: Vec<ItemOut> = vec![];
        for (i, n) in nodes.iter().enumerate() {
            let s = n.size();
            let p = scr(n.pos);
            let r = rect(p.x, p.y, s.x * k, s.y * k);
            let out = it.item(ui, i, &n.key, r);
            if out.selected {
                ui.mark_subject();
            }
            outs.push(out);
        }
        let mv = it.moved().cloned();
        for (n, out) in nodes.iter().zip(&outs) {
            self.card(ui, area, &v, n, out);
        }
        self.ports(ui, area, id, &nodes, &wires, &outs, &scr, k, &mut st, &mut acts);
        self.wire_drag(ui, area, id, &nodes, &wires, &scr, k, at, &mut st, &mut acts);
        // (source and output are no objects)
        let order = || nodes.iter().filter(|n| !matches!(n.kind, CardKind::Source | CardKind::Output)).map(|n| n.key.clone()).collect::<Vec<K>>();
        let nav_fn = |lead: Option<&K>, _: i32, dy: i32| -> Option<K> {
            if dy == 0 {
                return nodes.iter().find(|n| Some(&n.key) == lead).map(|n| n.key.clone());
            }
            let v = order();
            let i = v.iter().position(|k| Some(k) == lead)? as i32;
            let n = v.len() as i32;
            let j = match dy {
                i32::MIN => 0,
                i32::MAX => n - 1,
                d => (i + d).clamp(0, n - 1),
            };
            Some(v[j as usize].clone())
        };
        let (events, _) = it.end(ui, &order, &nav_fn);
        if let Some(m) = mv {
            let index = |k: &K| nodes.iter().position(|n| n.key == *k);
            if m.phase == EditPhase::Begin {
                st.base = nodes.iter().enumerate().filter(|(_, n)| sel.contains(&n.key) && !n.locked).map(|(i, n)| (i, n.pos)).collect();
                st.last = st.base.clone();
                st.copying = false;
            }
            let mut d = m.total * (1.0 / k);
            if let (true, Some((_, g))) = (m.stepped, index(&m.grabbed).and_then(|g| st.base.iter().find(|b| b.0 == g))) {
                let land = |x: f32, s: f32| (x / s).round() * s;
                d = vec2(land(g.x + d.x, GRAPH_GRID.x) - g.x, land(g.y + d.y, GRAPH_GRID.y) - g.y);
            }
            let to: Vec<(usize, Vec2)> = st.base.iter().map(|(i, p)| (*i, vec2((p.x + d.x).round(), (p.y + d.y).round()))).collect();
            match m.phase {
                EditPhase::Cancel => acts.push(GraphAct::Move { to: std::mem::take(&mut st.base), phase: EditPhase::Cancel }),
                EditPhase::End if m.copy => {
                    acts.push(GraphAct::Move { to: std::mem::take(&mut st.base), phase: EditPhase::Cancel });
                    acts.push(GraphAct::Copy(to));
                }
                EditPhase::End => {
                    acts.push(GraphAct::Move { to: st.last.clone(), phase: EditPhase::End });
                    st.base.clear();
                    if let Some((node, wire)) = insert {
                        acts.push(GraphAct::Insert { node, wire });
                    }
                }
                phase => {
                    // With ⌥ the originals stay and outlines show where the copies go.
                    let shown = if m.copy { st.base.clone() } else { to.clone() };
                    if m.copy {
                        for (i, p) in &to {
                            let s = nodes[*i].size();
                            let q = scr(*p);
                            ui.draw.stroke(rect(q.x, q.y, s.x * k, s.y * k), R4 * k, 1.5, t.accent);
                        }
                    }
                    if shown != st.last || phase == EditPhase::Begin {
                        acts.push(GraphAct::Move { to: shown.clone(), phase });
                        st.last = shown;
                    }
                }
            }
        }
        if self.map {
            self.draw_map(ui, area, all, &nodes, view);
        }
        ui.draw.pop_clip();
        *ui.state::<State>(id) = st;
        ui.pop_scope();
        let n_nodes = nodes.len();
        ui.node(id, self.key, area, Role::Canvas, tr("ui.node_graph").text, |n| {
            n.value(trf("ui.n_nodes", &[("n", &n_nodes.to_string())]));
        });
        let hovered = outs.iter().position(|o| o.resp.hovered);
        GraphOut { events, acts, nav, at, hovered }
    }
    fn draw_map<K>(&self, ui: &mut Ui, area: Rect, all: Rect, nodes: &[GraphNode<K>], view: &mut View) {
        let shown = rect(view.x as f32, view.y as f32, area.w / view.zx as f32, area.h / view.zy as f32);
        let fits = all.x >= shown.x && all.y >= shown.y && all.r() <= shown.r() && all.b() <= shown.b();
        if fits || area.w < 320.0 || area.h < 200.0 {
            return;
        }
        let t = ui.theme;
        let world = all.union(&shown);
        let k = (136.0 / world.w).min(88.0 / world.h);
        let m = ui.draw.snap_rect(rect(area.r() - world.w * k - 12.0, area.b() - world.h * k - 12.0, world.w * k, world.h * k));
        let at = |r: Rect| rect(m.x + (r.x - world.x) * k, m.y + (r.y - world.y) * k, (r.w * k).max(2.0), (r.h * k).max(2.0));
        let hair = ui.draw.hair();
        ui.draw.boxed(m.inset(-4.0), &BoxStyle::new(t.bg_panel).radius(R4).border(hair, t.line_firm));
        for n in nodes {
            ui.draw.rect(at(n.rect()), if n.off || n.silenced { t.line_firm } else { t.line_strong });
        }
        let v = at(shown);
        ui.draw.boxed(v, &BoxStyle::new(Color::white(0.06)).border(1.0, t.text_2));
        let id = ui.id_of("map");
        let o = ui.interact(m.inset(-4.0), id, Sense::CLICK | Sense::DRAG);
        if o.pressed && !v.contains(ui.input.mouse) {
            let p = ui.input.mouse;
            view.x = ((p.x - m.x) / k + world.x - shown.w * 0.5) as f64;
            view.y = ((p.y - m.y) / k + world.y - shown.h * 0.5) as f64;
            ui.relayout();
        } else if o.dragging {
            view.x += (o.delta.x / k) as f64;
            view.y += (o.delta.y / k) as f64;
            ui.relayout();
        }
        ui.node(id, "map", m, Role::Custom, tr("ui.minimap").text, |n| {
            n.min_hit = 20.0;
        });
    }
    fn dots(&self, ui: &mut Ui, area: Rect, v: &View) {
        if v.zx < 0.6 {
            return;
        }
        let t = ui.theme;
        let w = v.to_world(area, vec2(area.x, area.y));
        let (x0, y0) = ((w.0 / 16.0).floor() * 16.0, (w.1 / 16.0).floor() * 16.0);
        let (nx, ny) = ((area.w as f64 / v.zx / 16.0) as i32 + 2, (area.h as f64 / v.zy / 16.0) as i32 + 2);
        for j in 0..ny {
            for i in 0..nx {
                let p = v.to_screen(area, (x0 + i as f64 * 16.0, y0 + j as f64 * 16.0));
                ui.draw.rect(rect(ui.draw.snap(p.x), ui.draw.snap(p.y), 1.0, 1.0), t.line_soft);
            }
        }
    }
    fn wire(&self, ui: &mut Ui, p: [Vec2; 4], key: bool, hot: bool, subject: bool, insert: bool) {
        let t = ui.theme;
        let c = if insert {
            t.accent
        } else if subject {
            t.sel_edge
        } else if hot {
            t.text_1
        } else if key {
            t.info
        } else {
            t.text_2
        };
        let w = if hot || insert || subject { 2.5 } else { 1.5 };
        if key {
            let pts = ui.draw.bezier_points(p);
            ui.draw.polyline_ex(&pts, w, &|_| c, false, Some((4.0, 3.0, 0.0)));
        } else {
            ui.draw.bezier(p, w, c, c);
        }
    }
    /// Wires: click makes the input parameter the subject, dragging an end re-routes it, ⌫ disconnects.
    #[allow(clippy::too_many_arguments)]
    fn wires_input<K>(
        &self,
        ui: &mut Ui,
        area: Rect,
        id: Id,
        wires: &[(usize, &Wire)],
        curve: &dyn Fn(&Wire) -> [Vec2; 4],
        nodes: &[GraphNode<K>],
        st: &mut State,
        acts: &mut Vec<GraphAct>,
    ) -> Option<usize> {
        let m = ui.input.mouse;
        let mut hot = None;
        let near = wires
            .iter()
            .filter(|_| area.contains(m) && ui.over(area))
            .map(|(i, w)| (*i, curve_distance(&curve(w), m)))
            .filter(|(_, d)| *d <= 5.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0);
        for (i, w) in wires {
            let wid = id.child(("wire", *i));
            let p = curve(w);
            if near == Some(*i) || ui.active() == wid {
                let o = ui.interact(rect(m.x - 6.0, m.y - 6.0, 12.0, 12.0), wid, Sense::CLICK | Sense::DRAG);
                if o.hovered {
                    hot = Some(*i);
                    ui.cursor(Cursor::Pointer);
                    ui.set_hint(tr("ui.wire").text);
                }
                if o.pressed || o.right_clicked {
                    ui.choose_subject(w.addr);
                }
                if o.drag_started && st.wire.is_none() {
                    // The nearer end is picked up.
                    let end = (o.origin - p[3]).len() <= (o.origin - p[0]).len();
                    let keep = if end {
                        Port { node: w.from.0, out: true, port: w.from.1 }
                    } else {
                        Port { node: w.to.0, out: false, port: w.to.1 }
                    };
                    st.wire = Some((keep, Some(*i)));
                }
            }
            let at = !w.addr.is_empty() && ui.subject() == w.addr || ui.has_focus(wid) && ui.focus_ring(wid);
            if at
                && matches!(ui.peek_command(), Some(("object.remove" | "object.removeClose", CmdPhase::Press)))
            {
                ui.any_command();
                acts.push(GraphAct::Disconnect(*i));
            }
            let mid = crate::render::bezier_at(p, 0.5);
            let pressed = ui.key_stop(id.child("wires"), rect(mid.x - 6.0, mid.y - 6.0, 12.0, 12.0), wid);
            ui.claim_verbs(wid);
            // it is taken off where it ends: what is pressed next is its other end
            if pressed {
                st.armed = Some(Port { node: w.from.0, out: true, port: w.from.1 });
            }
            st.on_wire |= ui.has_focus(wid);
            let label = format!("{} → {}", name_of(&nodes[w.from.0]), name_of(&nodes[w.to.0]));
            let seg = format!("wire.{i}");
            ui.node(wid, seg.as_str(), rect(mid.x - 6.0, mid.y - 6.0, 12.0, 12.0), Role::Link, &label, |n| {
                n.addr = w.addr.into();
                n.min_hit = 10.0;
            });
        }
        hot
    }
    /// Card being dragged over a wire it is not part of: (node, wire).
    #[allow(clippy::too_many_arguments)]
    fn insertion<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &Ui,
        nodes: &[GraphNode<K>],
        wires: &[(usize, &Wire)],
        curve: &dyn Fn(&Wire) -> [Vec2; 4],
        sel: &Selection<K>,
        st: &State,
        scr: &dyn Fn(Vec2) -> Vec2,
    ) -> Option<(usize, usize)> {
        if st.base.len() != 1 || grammar::careful(ui.input.mods) || grammar::makes_copy(ui.input.mods) {
            return None;
        }
        let i = st.base[0].0;
        let n = nodes.get(i)?;
        if !sel.contains(&n.key) || !matches!(n.kind, CardKind::Full { .. } | CardKind::Transform { .. }) {
            return None;
        }
        let s = n.size();
        let c = scr(n.pos + s * 0.5);
        wires
            .iter()
            .filter(|(_, w)| !w.is_key() && w.from.0 != i && w.to.0 != i)
            .map(|(k, w)| (*k, curve_distance(&curve(w), c)))
            .filter(|x| x.1 <= REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| (i, x.0))
    }
    #[allow(clippy::too_many_arguments)]
    fn ports<K>(
        &self,
        ui: &mut Ui,
        area: Rect,
        id: Id,
        nodes: &[GraphNode<K>],
        wires: &[(usize, &Wire)],
        outs: &[ItemOut],
        scr: &dyn Fn(Vec2) -> Vec2,
        k: f32,
        st: &mut State,
        acts: &mut Vec<GraphAct>,
    ) {
        let t = ui.theme;
        let mut armed = std::mem::take(&mut st.on_wire);
        // Esc gives up what was begun (G-26)
        if st.armed.is_some() && ui.input.take(Mods::NONE, Key::Escape) {
            st.armed = None;
            ui.relayout();
        }
        for (i, n) in nodes.iter().enumerate() {
            let over = outs[i].resp.hovered;
            for (out, port, p) in n.ports() {
                let c = scr(n.pos + p);
                if !area.inset(-12.0).contains(c) {
                    continue;
                }
                let pid = id.child(("port", i)).child(out as u32 * 256 + port as u32);
                let o = ui.interact(rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0), pid, Sense::CLICK | Sense::DRAG);
                let linked = wires.iter().any(|(_, w)| if out { w.from == (i, port) } else { w.to == (i, port) });
                if o.drag_started && st.wire.is_none() && !n.locked {
                    let existing = (!out).then(|| wires.iter().find(|(_, w)| w.to == (i, port))).flatten();
                    st.wire = Some(match existing {
                        Some((wi, w)) => (Port { node: w.from.0, out: true, port: w.from.1 }, Some(*wi)),
                        None => (Port { node: i, out, port }, None),
                    });
                }
                let key = port == KEY_PORT;
                // by keys: one end, then the other
                let here = Port { node: i, out, port };
                let pressed = ui.key_stop(id.child("ports"), rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0), pid);
                if pressed && !n.locked {
                    match st.armed.take() {
                        Some(a) if a.out != out && a.node != i && (a.port == KEY_PORT) == key => {
                            let (from, to) = if out { ((i, port), (a.node, a.port)) } else { ((a.node, a.port), (i, port)) };
                            match self.can.map_or(Ok(()), |f| f(from, to)) {
                                Ok(()) => acts.push(GraphAct::Connect { from, to, replaces: None }),
                                Err(why) => ui.set_hint(&why),
                            }
                        }
                        Some(a) if a == here => {}
                        _ => st.armed = Some(here),
                    }
                }
                let chosen = st.armed == Some(here);
                armed |= ui.has_focus(pid);
                if chosen && ui.has_focus(pid) {
                    ui.set_hint(tr("ui.wire_from").text);
                }
                let hot = o.hovered || over || chosen;
                let d = (if hot { 11.0 } else { 9.0 }) * k.clamp(0.6, 1.0);
                let tint = match (n.kind, out, port) {
                    (CardKind::Splitter, true, _) | (CardKind::Combiner, false, _) => [t.ch_r, t.ch_g, t.ch_b][(port as usize).min(2)],
                    _ if key => t.info,
                    _ => t.text_2,
                };
                let tint = if n.off || n.silenced { t.text_4 } else { tint };
                let target = chosen
                    || st.wire.is_some_and(|(p, _)| p.out != out && (p.port == KEY_PORT) == key) && (ui.input.mouse - c).len() <= REACH;
                let fill = if target {
                    t.accent
                } else if linked {
                    tint
                } else {
                    t.bg_well
                };
                if key {
                    let h = d * 0.5;
                    ui.draw.poly(
                        &[vec2(c.x - h, c.y - h), vec2(c.x + h, c.y), vec2(c.x - h, c.y + h)],
                        fill,
                        Some((1.5, if target { t.accent } else { tint })),
                    );
                } else {
                    ui.draw.circle_bordered(c, d * 0.5, fill, 1.5, if target { t.accent } else { tint });
                }
                if o.hovered {
                    ui.cursor(Cursor::Crosshair);
                }
                let name = match (key, out) {
                    (true, false) => tr("ui.key_in"),
                    (true, true) => tr("ui.key_out"),
                    (false, false) => tr("ui.rgb_in"),
                    (false, true) => tr("ui.rgb_out"),
                };
                ui.tooltip(&o, name.text, None, None);
                let seg = format!("{}.{}{}", seg_of(n, i), if out { "out" } else { "in" }, if key { "k".into() } else { port.to_string() });
                ui.node(pid, seg.as_str(), rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0), Role::Link, name.text, |x| {
                    x.flag(Flags::CHECKED, linked).flag(Flags::SELECTED, chosen);
                    x.min_hit = 14.0;
                });
            }
        }
        // the keyboard has gone elsewhere: nothing is begun
        if !armed {
            st.armed = None;
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn wire_drag<K>(
        &self,
        ui: &mut Ui,
        area: Rect,
        id: Id,
        nodes: &[GraphNode<K>],
        wires: &[(usize, &Wire)],
        scr: &dyn Fn(Vec2) -> Vec2,
        k: f32,
        at: Vec2,
        st: &mut State,
        acts: &mut Vec<GraphAct>,
    ) {
        let _ = (area, id);
        let t = ui.theme;
        let Some((keep, lifted)) = st.wire else { return };
        if keep.node >= nodes.len() || ui.input.take(Mods::NONE, Key::Escape) {
            st.wire = None;
            ui.release();
            ui.relayout();
            return;
        }
        let m = ui.input.mouse;
        // Nearest fitting port.
        let mut best: Option<(f32, Port)> = None;
        for (i, n) in nodes.iter().enumerate() {
            for (out, port, p) in n.ports() {
                if out == keep.out || (port == KEY_PORT) != (keep.port == KEY_PORT) || i == keep.node {
                    continue;
                }
                let d = (scr(n.pos + p) - m).len();
                if d <= REACH && best.is_none_or(|b| d < b.0) {
                    best = Some((d, Port { node: i, out, port }));
                }
            }
        }
        let target = best.map(|b| b.1);
        let ends =
            target.map(|p| if keep.out { ((keep.node, keep.port), (p.node, p.port)) } else { ((p.node, p.port), (keep.node, keep.port)) });
        let verdict = ends.map(|(a, b)| self.can.map_or(Ok(()), |f| f(a, b)));
        let a = scr(nodes[keep.node].port(keep.out, keep.port));
        let b = target.map_or(m, |p| scr(nodes[p.node].port(p.out, p.port)));
        let path = if keep.out { wire_path(a, b, k) } else { wire_path(b, a, k) };
        let bad = matches!(verdict, Some(Err(_)));
        let c = if bad { t.err } else { t.accent };
        ui.draw.bezier(path, 2.0, c, c);
        if let Some(Err(why)) = &verdict {
            ui.cursor(Cursor::NotAllowed);
            ui.drag_plate(why, true);
            ui.set_hint(why);
        }
        if ui.input.released.is_some() || !ui.input.any_down() {
            let kept = if grammar::makes_copy(ui.input.mods) { None } else { lifted };
            match (ends, verdict) {
                (Some((from, to)), Some(Ok(()))) => {
                    let same = lifted.is_some_and(|l| wires.iter().any(|(i, w)| *i == l && w.from == from && w.to == to));
                    if !same {
                        acts.push(GraphAct::Connect { from, to, replaces: kept });
                    } else {
                        ui.held_back("they are connected already");
                    }
                }
                (_, Some(Err(why))) => ui.held_back(why),
                (None, _) if lifted.is_some() && ui.over(area) => acts.push(GraphAct::Add { from: keep, at, detached: kept }),
                (None, _) if ui.over(area) => acts.push(GraphAct::Add { from: keep, at, detached: None }),
                _ => ui.held_back("nothing at that place takes a connection"),
            }
            st.wire = None;
            ui.relayout();
        }
    }
}
fn name_of<'a, K>(n: &GraphNode<'a, K>) -> &'a str {
    match n.kind {
        CardKind::Source => tr("ui.source").text,
        CardKind::Output => tr("ui.graph_output").text,
        CardKind::Mixer { numbered: true, .. } if n.label.is_empty() => tr("ui.layer_mixer").text,
        CardKind::Mixer { .. } if n.label.is_empty() => tr("ui.parallel_mixer").text,
        CardKind::Splitter if n.label.is_empty() => tr("ui.splitter").text,
        CardKind::Combiner if n.label.is_empty() => tr("ui.combiner").text,
        CardKind::Transform { text } if n.label.is_empty() => text,
        CardKind::Full { .. } if n.label.is_empty() => tr("ui.corrector").text,
        _ if n.label.is_empty() => n.number,
        _ => n.label,
    }
}
fn seg_of<K>(n: &GraphNode<K>, i: usize) -> String {
    if n.seg.is_empty() { format!("node.{i}") } else { n.seg.to_string() }
}
