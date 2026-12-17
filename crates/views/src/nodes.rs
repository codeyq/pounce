//! Nodes (CO3, C-36): the graphs of the target clip, of its group and of the timeline. Cards are the nodes of the selection; wires are input
//! parameters; thumbnails show what each node makes of the picture under the playhead.
use crate::bg::Bg;
use crate::desk::source;
use crate::desk::target::{Level, owner_address};
use crate::favourites;
use crate::objects::*;
use crate::session::{Page, Session};
use crate::stamp;
use crate::verbs::grade as verbs;
use pn_base::*;
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

type Id = pn_base::Id;
type Node = pn_model::Node;

pub const STRINGS: &[Entry] = &[
    ("nodes.clip", "Clip", "片段"),
    ("nodes.timeline", "Timeline", "时间线"),
    ("nodes.group", "Group", "分组"),
    ("nodes.without", "Without {name}", "不含 {name}"),
    ("nodes.before", "Before", "之前"),
    ("nodes.after", "After", "之后"),
    ("nodes.side", "Grade of the group", "分组调色"),
    ("nodes.add", "Add", "添加"),
    ("nodes.corrector", "Corrector", "校正"),
    ("nodes.parallel", "Parallel", "并行"),
    ("nodes.no_key_in", "No key is connected to this node", "没有键连接到此节点"),
    ("nodes.no_blend", "A parallel mixer joins its inputs; composite modes are of layer mixers", "并行混合合并各输入，合成模式用于图层混合"),
    ("nodes.no_join", "A layer mixer lays one picture over another; branches are joined by a parallel mixer", "图层混合将画面叠放，分支合成用于并行混合"),
    ("nodes.layer", "Layer", "图层"),
    ("nodes.splitter", "Splitter", "分离"),
    ("nodes.combiner", "Combiner", "合并"),
    ("nodes.fx", "Effect", "特效"),
    ("nodes.transform", "Colour space transform", "色彩空间转换"),
    ("nodes.channels", "Splitter and combiner", "分离与合并"),
    ("nodes.no_clip", "No video clip under the playhead", "播放头下没有视频片段"),
    ("nodes.no_group", "The clip is in no group", "片段不在分组中"),
    ("nodes.no_graph", "The group has no grade here", "分组在此处没有调色"),
    ("nodes.cycle", "That would make a circle", "会形成环路"),
    ("nodes.no_key", "It has no key", "没有键"),
    ("nodes.lut_missing", "The LUT file is missing: {file}", "缺少 LUT 文件：{file}"),
    ("nodes.move", "Move nodes", "移动节点"),
    ("nodes.connect", "Connect", "连接"),
    ("nodes.disconnect", "Disconnect", "断开"),
    ("nodes.insert", "Insert node", "插入节点"),
    ("nodes.label", "Label", "标签"),
    ("nodes.presets", "Node presets", "节点预设"),
    ("nodes.matte", "External matte", "外部遮罩"),
    ("nodes.keep_windows", "Keep windows as preset", "将窗口存为预设"),
    ("nodes.keep_zones", "Keep zones as preset", "将分区存为预设"),
    ("nodes.drop_preset", "Remove preset", "移除预设"),
    ("nodes.no_windows", "The node has no windows", "节点没有窗口"),
    ("nodes.windows", "Windows", "窗口"),
    ("nodes.zones", "Zones", "分区"),
    ("nodes.preset_kept", "Preset kept: {name}", "已存为预设：{name}"),
    ("nodes.shared", "Shared nodes", "共享节点"),
    ("nodes.lock", "Lock shared node", "锁定共享节点"),
    ("nodes.unlock", "Unlock shared node", "解锁共享节点"),
    ("nodes.in_clips", "{name}: in {n} clips of {t} timelines", "{name}：用于 {t} 条时间线的 {n} 个片段"),
    ("nodes.zoom", "Zoom", "缩放"),
    ("nodes.minimap", "Minimap", "缩略图"),
    ("nodes.fit", "Fit", "适合"),
    ("nodes.apply_here", "Apply to this node", "应用到此节点"),
    ("nodes.add_after", "Add after this node", "加在此节点之后"),
    ("nodes.compound", "Compound node", "复合节点"),
    ("nodes.first_graph", "Graph 1", "节点图 1"),
    ("nodes.graph", "Graph {n}", "节点图 {n}"),
    ("nodes.graph_off", "Graph {n} (off)", "节点图 {n}（已关闭）"),
    ("nodes.layer_down", "Move layer down", "节点层下移"),
    ("nodes.layer_up", "Move layer up", "节点层上移"),
    ("nodes.layer_source", "Layer takes the source", "节点层使用源画面"),
    ("nodes.graph_source", "{name} (source)", "{name}（源）"),
    ("nodes.layer_remove", "Remove layer", "移除节点层"),
    ("nodes.layer_switch", "Switch layer on or off", "开关节点层"),
    ("nodes.up", "Up one level (Esc)", "上一级（Esc）"),
    ("nodes.graphs", "Graphs", "节点图"),
];
/// Card sizes of C-36 that the layout needs.
const CARD: Vec2 = Vec2 { x: 104.0, y: 88.0 };

#[derive(Clone, Copy)]
struct Seen {
    view: View,
    /// Nobody moved the view: it follows the content.
    auto: bool,
    /// Content and canvas it was fitted to.
    fitted: Option<(Rect, Rect)>,
}
/// Smallest zoom a graph opens at: thumbnails and names are readable.
const LEAST: f64 = 0.6;
/// Where a new node goes: a place in the graph and the end of a wire that was dropped there.
#[derive(Clone, Copy, Debug)]
struct Place {
    at: Vec2,
    from: Option<(Id, bool, u8)>,
}
/// A node that holds others is opened from elsewhere (owner, node): its graph is shown, one level down.
pub struct OpenNode(pub Id, pub Id);
pub struct Nodes {
    level: Level,
    after: bool,
    views: HashMap<(Id, bool), Seen>,
    thumbs: HashMap<(Id, Id), (u64, Tex)>,
    rename: Option<(Id, String, bool)>,
    place: Option<Place>,
    missing: Bg<String, bool>,
    /// Places of the nodes of a grade in a canvas.
    laid: Option<(Arc<Grade>, Vec2, (Laid, bool))>,
    comp: crate::comp::CompGraph,
    /// The graph of the composition is shown.
    composing: bool,
    /// The same before the page of compositions was opened, and the page that was open last.
    was_composing: bool,
    page: Page,
    /// The graph that is shown of each owner: inside a compound node or of a layer (0: the first one).
    inside: HashMap<(Id, bool), Id>,
    /// That graph as the editor draws it, of a grade.
    scoped: Option<(Arc<Grade>, Id, Arc<Grade>)>,
    /// The one of this pass.
    at: Id,
}
impl Default for Nodes {
    fn default() -> Self {
        Nodes { level: Level::Clip, after: false, was_composing: false, page: Page::Edit, views: HashMap::new(), thumbs: HashMap::new(), rename: None, place: None, missing: Bg::new("pounce.luts", 1, 256), laid: None, comp: Default::default(), composing: false, inside: HashMap::new(), scoped: None, at: 0 }
    }
}
/// One card of the graph that is shown.
struct Card {
    /// 0 for the pills and for the first node of a clip that has no grade yet.
    id: Id,
    key: Obj,
    node: Option<Node>,
    pos: Vec2,
    number: String,
    seg: String,
    addr: String,
    glyphs: Vec<(&'static str, bool)>,
    text: String,
    error: Option<String>,
}
/// The graph as indices into the cards: the source is 0, the output the last.
struct Shown {
    cards: Vec<Card>,
    wires: Vec<(Port2, Port2, String)>,
    tidy: bool,
}
type Port2 = (usize, u8);

pub fn pill(owner: Id, out: bool) -> Obj {
    Obj::Param(format!("node:{owner}/0.{}", if out { "output" } else { "input" }).into())
}
fn is_pill(o: &Obj) -> bool {
    matches!(o, Obj::Param(a) if a.ends_with("/0.output") || a.ends_with("/0.input"))
}
fn size(k: NodeType, inputs: usize) -> Vec2 {
    match k {
        NodeType::Parallel | NodeType::Layer => vec2(56.0, 24.0 + 18.0 * (inputs + 1) as f32),
        NodeType::Splitter | NodeType::Combiner => vec2(56.0, 78.0),
        NodeType::Transform => vec2(CARD.x, 44.0),
        _ => CARD,
    }
}
/// Height of the first RGB input.
fn port_y(k: NodeType) -> f32 {
    match k {
        NodeType::Parallel | NodeType::Layer => 33.0,
        NodeType::Splitter => 39.0,
        NodeType::Combiner => 33.0,
        NodeType::Transform => 22.0,
        _ => 45.0,
    }
}
/// Free space at the edges of a canvas round a whole graph, and where every point is needed.
const MARGIN: f32 = 24.0;
const TIGHT: f32 = 8.0;
/// Between the cards at the ends and the source and the output.
const ENDS: f32 = 48.0;
const PILL: f32 = 64.0;
/// Places of the nodes of a graph, and the space between them and the pills.
#[derive(Clone, Debug)]
struct Laid {
    at: HashMap<Id, Vec2>,
    ends: f32,
}
/// Rectangle of nodes and pills.
fn extent(g: &Grade, l: &Laid) -> Rect {
    let mut r: Option<Rect> = None;
    for n in &g.nodes {
        let (at, s) = (l.at.get(&n.id).copied().unwrap_or_default(), size(n.kind, n.inputs.len()));
        let b = rect(at.x, at.y, s.x, s.y);
        r = Some(r.map_or(b, |a| a.union(&b)));
    }
    let r = r.unwrap_or(rect(0.0, 0.0, CARD.x, CARD.y));
    rect(r.x - l.ends - PILL, r.y, r.w + 2.0 * (l.ends + PILL), r.h)
}
/// Zoom at which all of it is in a canvas.
fn zoom_of(g: &Grade, l: &Laid, canvas: Vec2, margin: f32) -> f32 {
    let r = extent(g, l);
    ((canvas.x - 2.0 * margin) / r.w).min((canvas.y - 2.0 * margin) / r.h)
}
/// Nodes in processing order and the wires between them (by place in that order).
fn chain(g: &Grade) -> (Vec<Id>, Vec<(usize, usize)>) {
    let ids = stamp::order(g);
    let index = |i: Id| ids.iter().position(|x| *x == i);
    let mut wires = vec![];
    for n in &g.nodes {
        let Some(to) = index(n.id) else { continue };
        for i in n.inputs.iter().chain((n.key_in != 0).then_some(&n.key_in)) {
            if let Some(f) = index(*i) {
                wires.push((f, to));
            }
        }
    }
    (ids, wires)
}
/// Tidy places of all nodes, left to right in processing order.
pub fn tidy(g: &Grade) -> Vec<(Id, Vec2)> {
    let (ids, wires) = chain(g);
    let p = arrange(ids.len(), &wires);
    ids.into_iter().zip(p).collect()
}
/// Tidy places for a canvas, so that all of the graph is seen at a zoom at which names can be read: in one row, else in one row of columns as
/// wide as their cards, else in bands. If nothing is enough, what comes nearest.
fn lay_out(g: &Grade, canvas: Vec2) -> Laid {
    let least = LEAST as f32;
    let (ids, wires) = chain(g);
    let laid = |p: Vec<Vec2>, ends: f32| Laid { at: ids.iter().copied().zip(p).collect(), ends };
    let row = arrange(ids.len(), &wires);
    let one = laid(row.clone(), ENDS);
    if zoom_of(g, &one, canvas, MARGIN) >= least {
        return one;
    }
    let cols = row.iter().map(|p| (p.x / GRAPH_GRID.x) as usize + 1).max().unwrap_or(1);
    // a little too long: the same row with columns as wide as their cards
    let col = |p: &Vec2| (p.x / GRAPH_GRID.x) as usize;
    let mut wide = vec![0f32; cols];
    for (id, p) in ids.iter().zip(&row) {
        if let Some(n) = g.node(*id) {
            wide[col(p)] = wide[col(p)].max(size(n.kind, n.inputs.len()).x);
        }
    }
    for gap in [16.0, 14.0, 12.0] {
        let left: Vec<f32> = wide.iter().scan(0.0, |x, w| Some(std::mem::replace(x, *x + w + gap))).collect();
        let close = laid(row.iter().map(|p| vec2(left[col(p)], p.y)).collect(), gap);
        if zoom_of(g, &close, canvas, TIGHT) >= least {
            return close;
        }
    }
    // much too long: bands
    let most = ((canvas.x / least - 2.0 * (ENDS + PILL)) / GRAPH_GRID.x).max(2.0) as usize;
    let better = |a: (f32, Laid), b: (f32, Laid)| if b.0 > a.0 + 0.01 { b } else { a };
    let best = (2..=most.min(cols.saturating_sub(1)))
        .rev()
        .map(|c| laid(arrange_wrapped(ids.len(), &wires, c), ENDS))
        .map(|l| (zoom_of(g, &l, canvas, MARGIN), l))
        .reduce(better);
    if let Some((k, l)) = &best {
        if *k >= least {
            return l.clone();
        }
    }
    let one = (zoom_of(g, &one, canvas, MARGIN), one);
    best.map_or(one.clone(), |b| better(b, one)).1
}
/// Nobody has put a node anywhere: every place is one that adding a node gives (a cell of the grid of the model).
fn untouched(g: &Grade) -> bool {
    g.nodes.iter().all(|n| n.pos[0].rem_euclid(160.0) == 0.0 && n.pos[1].rem_euclid(110.0) == 0.0)
}
/// Places to show: the kept ones, or tidy ones for this canvas when they say nothing (made by tools, or on top of each other).
fn places(g: &Grade, canvas: Vec2) -> (Laid, bool) {
    let clash = g.nodes.iter().enumerate().any(|(i, a)| g.nodes[..i].iter().any(|b| (a.pos[0] - b.pos[0]).abs() < 12.0 && (a.pos[1] - b.pos[1]).abs() < 12.0));
    if clash || untouched(g) {
        return (lay_out(g, canvas), true);
    }
    (Laid { at: g.nodes.iter().map(|n| (n.id, vec2(n.pos[0], n.pos[1]))).collect(), ends: ENDS }, false)
}
/// What a node contains, for the footer of its card.
pub fn glyphs(n: &Node) -> Vec<(&'static str, bool)> {
    let s = n.schema();
    let set = |id: &str| n.params.find(id).is_some() && !n.params.is_default(id);
    let group = |g: &[&str]| s.defs.iter().any(|d| g.contains(&d.group) && set(d.id));
    let c = &n.curves;
    let mut v = vec![];
    if n.kind == NodeType::Compound {
        v.push(("compound", false));
    }
    if n.kind == NodeType::Corrector {
        if group(&["primary", "wheels", "log", "hdr", "mixer", "slice"]) {
            v.push(("wheel", false));
        }
        if [CurveKind::Y, CurveKind::R, CurveKind::G, CurveKind::B].iter().any(|k| !c.get(*k).is_empty()) || group(&["softclip"]) {
            v.push(("curves", false));
        }
        if crate::desk::curves::HUE.iter().any(|h| !c.get(h.0).is_empty()) {
            v.push(("hue_curve", false));
        }
        if set("qual_on") {
            v.push(("qualifier", false));
        }
        if group(&["detail", "nr"]) {
            v.push(("blur", false));
        }
    }
    if !n.windows.is_empty() {
        v.push(("window_circle", false));
    }
    if n.windows.iter().any(crate::desk::windows::tracked) {
        v.push(("tracker", false));
    }
    if n.key_in != 0 || group(&["key"]) {
        v.push(("matte", false));
    }
    if !n.lut.is_empty() {
        v.push(("lut", false));
    }
    let moving = s.defs.iter().any(|d| n.params.animated(d.id)) || n.windows.iter().any(|w| schemas::window().defs.iter().any(|d| w.params.animated(d.id)));
    if moving {
        v.push(("keyframe_filled", true));
    }
    v
}
fn transform_text(n: &Node) -> String {
    let s = n.schema();
    let pick = |id: &str| s.def(id).map(|d| d.choices.get(n.params.value(s, id, Time::ZERO)[0] as usize).copied().unwrap_or("")).unwrap_or("");
    let name = |id: &str| pn_color::find_space(id).map(|s| crate::said::space(s).to_string()).unwrap_or_else(|| id.to_string());
    let (a, b) = (s.defs.first().map_or("", |d| pick(d.id)), s.defs.get(1).map_or("", |d| pick(d.id)));
    if a.is_empty() && b.is_empty() { tr("nodes.transform").text.into() } else { format!("{} → {}", name(a), name(b)) }
}
/// Which output of a splitter a reader belongs to: the channel of the combiner it leads to.
fn splitter_port(g: &Grade, reader: Id, order: usize) -> u8 {
    let (mut cur, mut hops) = (reader, 0);
    loop {
        let Some((n, k)) = g.nodes.iter().find_map(|n| n.inputs.iter().position(|i| *i == cur).map(|k| (n, k))) else { return order.min(2) as u8 };
        if n.kind == NodeType::Combiner {
            return k.min(2) as u8;
        }
        (cur, hops) = (n.id, hops + 1);
        if hops > g.nodes.len() {
            return order.min(2) as u8;
        }
    }
}
fn build(s: &Session, owner: Id, g: Option<&Grade>, places: &(Laid, bool), missing: &dyn Fn(&str) -> bool) -> Shown {
    let first = Grade { nodes: vec![Node { id: 0, ..Default::default() }], ..Default::default() };
    let (g, real) = match g.filter(|g| !g.nodes.is_empty()) {
        Some(g) => (g, true),
        None => (&first, false),
    };
    let (laid, tidy) = places;
    let at = |id: Id| if real { laid.at.get(&id).copied().unwrap_or_default() } else { Vec2::default() };
    let mut cards: Vec<Card> = vec![];
    let blank = |key: Obj, pos: Vec2| Card { id: 0, key, node: None, pos, number: String::new(), seg: String::new(), addr: String::new(), glyphs: vec![], text: String::new(), error: None };
    // the source stands left of the node that reads it, the output right of the last node
    let reader = g.nodes.iter().filter(|n| n.inputs.first() == Some(&0) || !real).min_by(|a, b| at(a.id).x.total_cmp(&at(b.id).x)).or(g.nodes.first());
    let left = g.nodes.iter().map(|n| at(n.id).x).fold(f32::MAX, f32::min);
    let sy = reader.map_or(0.0, |n| at(n.id).y + port_y(n.kind) - 12.0);
    cards.push(Card { seg: "source".into(), ..blank(pill(owner, false), vec2(left - laid.ends - PILL, sy)) });
    for (i, n) in g.nodes.iter().enumerate() {
        let lost = !n.lut.is_empty() && !n.lut.starts_with("builtin:") && missing(&n.lut);
        cards.push(Card {
            id: n.id,
            key: Obj::Node(owner, n.id),
            node: Some(n.clone()),
            pos: at(n.id),
            number: format!("{:02}", i + 1),
            seg: format!("node.{}", i + 1),
            addr: s.node_addr(owner, n.id),
            glyphs: if real { if n.shared.is_empty() { None } else { Some((if n.locked { "lock" } else { "link" }, true)) }.into_iter().chain(glyphs(n)).collect() } else { vec![] },
            text: match n.kind {
                NodeType::Transform => transform_text(n),
                NodeType::Fx => fx_schema(&n.fx).map(schema_name).unwrap_or_default().to_string(),
                NodeType::Compound => tr("nodes.compound").text.to_string(),
                _ => String::new(),
            },
            error: lost.then(|| trf("nodes.lut_missing", &[("file", file_name(&n.lut))])),
        });
    }
    let index = |id: Id| if id == 0 && real { Some(0) } else { g.nodes.iter().position(|n| n.id == id).map(|i| i + 1) };
    let out_id = if real { g.output } else { 0 };
    let last = if real && out_id == 0 { None } else { g.nodes.iter().find(|n| n.id == out_id) };
    let right = g.nodes.iter().map(|n| at(n.id).x + size(n.kind, n.inputs.len()).x).fold(f32::MIN, f32::max);
    let oy = last.map_or(sy, |n| {
        let s = size(n.kind, n.inputs.len());
        at(n.id).y + match n.kind {
            NodeType::Parallel | NodeType::Layer | NodeType::Splitter => s.y * 0.5,
            NodeType::Combiner => 39.0,
            k => port_y(k),
        } - 12.0
    });
    cards.push(Card { seg: "output".into(), ..blank(pill(owner, true), vec2(right + laid.ends, oy)) });
    let end = cards.len() - 1;
    let mut wires: Vec<(Port2, Port2, String)> = vec![];
    let mut order: HashMap<Id, usize> = HashMap::new();
    for (i, n) in g.nodes.iter().enumerate() {
        let most = match n.kind {
            NodeType::Parallel | NodeType::Layer => usize::MAX,
            NodeType::Combiner => 3,
            _ => 1,
        };
        for (k, from) in n.inputs.iter().enumerate().take(most) {
            let f = if real { index(*from) } else { Some(0) };
            let Some(f) = f else { continue };
            let port = match g.node(*from).filter(|_| real).map(|x| x.kind) {
                Some(NodeType::Splitter) => {
                    let c = order.entry(*from).or_insert(0);
                    *c += 1;
                    splitter_port(g, n.id, *c - 1)
                }
                _ => 0,
            };
            wires.push(((f, port), (i + 1, k as u8), format!("{}.input{k}", s.node_addr(owner, n.id))));
        }
        if n.key_in != 0 {
            if let Some(f) = index(n.key_in) {
                wires.push(((f, KEY_PORT), (i + 1, KEY_PORT), format!("{}.key_in", s.node_addr(owner, n.id))));
            }
        }
    }
    let f = if real { index(out_id).unwrap_or(0) } else { 1 };
    wires.push(((f, 0), (end, 0), format!("node:{owner}/0.output0")));
    Shown { cards, wires, tidy: *tidy }
}
/// Why two ports cannot be connected; ids of nodes, 0 = source or output.
fn can_connect(g: &Grade, from: &Card, to: &Card, key: bool) -> Result<(), String> {
    if key {
        let has = |c: &Card| c.node.as_ref().is_some_and(|n| matches!(n.kind, NodeType::Corrector | NodeType::Fx));
        if !has(from) || !has(to) {
            return Err(tr("nodes.no_key").text.into());
        }
    }
    // `from` must not read `to`
    if to.id != 0 && from.id != 0 {
        let mut todo = vec![from.id];
        let mut seen = vec![];
        while let Some(n) = todo.pop() {
            if n == to.id {
                return Err(tr("nodes.cycle").text.into());
            }
            if seen.contains(&n) {
                continue;
            }
            seen.push(n);
            if let Some(n) = g.node(n) {
                todo.extend(n.inputs.iter().chain([&n.key_in]).filter(|i| **i != 0));
            }
        }
    }
    Ok(())
}
fn fx_menu() -> Menu {
    let mut cats: Vec<&'static str> = vec![];
    let all: Vec<_> = schemas::all_video_fx().collect();
    for s in &all {
        if !cats.contains(&s.category) {
            cats.push(s.category);
        }
    }
    let mut m = Menu::new();
    for c in cats {
        let mut sub = Menu::new();
        for s in all.iter().filter(|s| s.category == c) {
            sub = sub.item(&format!("fx:{}", s.id), schema_name(s)).unavailable(crate::plugs::why_not(s.id).as_deref());
        }
        m = m.sub(crate::params::group_name(c), sub);
    }
    m
}
/// The colour that a node is marked with.
fn chip(t: &Theme, c: pn_model::LabelColor) -> Option<Color> {
    let id = serde_json::to_value(c).ok()?;
    LABELS.iter().find(|l| id == l.id).map(|l| l.chip(t))
}
/// Marks the chosen nodes with a colour; the one they all have takes it off.
fn mark(s: &mut Session, ui: &mut Ui, color: &str) {
    let nodes: Vec<(Id, Id)> = s.sub.iter().filter_map(|o| s.node_of(o)).collect();
    let has = |c: &str| nodes.iter().all(|(k, n)| s.node(*k, *n).is_some_and(|n| serde_json::to_value(n.color).is_ok_and(|v| v == c)));
    let to = if has(color) { "none" } else { color };
    let targets: Vec<String> = nodes.iter().map(|(k, n)| s.node_addr(*k, *n)).collect();
    let Some((k, n)) = nodes.first() else { return };
    let label = format!("{} · {}", ui.cmds.label("object.label"), crate::desk::header::node_label(s, *k, *n));
    s.run(ui, "param_set", json!({"targets": targets, "values": {"label_color": to}, "label": label}));
}
/// What can be added to a graph; ids are answered by `Nodes::add`.
/// The nodes that clips share, with the names that they are put into others by.
fn shared_menu(p: &Project, reason: Option<&str>) -> Menu {
    pn_model::edit::shared_nodes(p).into_iter().fold(Menu::new(), |m, (n, _)| m.item(&format!("shared:{}", n.label), n.label.clone()).icon(if n.locked { "lock" } else { "link" }).unavailable(reason))
}
/// Presets of parts of a node: put onto it, and its own parts kept as one.
fn preset_menu(windows: bool) -> Menu {
    let all = pn_commands::tools::node_presets::node_presets();
    let m = all.iter().fold(Menu::new(), |m, p| m.item(&format!("preset:{}", p.name), p.delivered.map_or(p.name.clone(), |d| pn_ui::i18n::pick(d.0, d.1).into())));
    let own: Vec<_> = all.iter().filter(|p| p.delivered.is_none()).collect();
    let m = m.sep().item("presetSave:windows", tr("nodes.keep_windows").text).unavailable((!windows).then(|| tr("nodes.no_windows").text)).item("presetSave:hdr", tr("nodes.keep_zones").text);
    if own.is_empty() { m } else { m.sub(tr("nodes.drop_preset").text, own.iter().fold(Menu::new(), |m, p| m.item(&format!("presetDrop:{}", p.name), p.name.clone()))) }
}
fn add_menu(p: &Project, reason: Option<&str>) -> Menu {
    let shared = shared_menu(p, reason);
    let m = Menu::new()
        .local("node.add")
        .unavailable(reason)
        .local("node.addBefore")
        .unavailable(reason)
        .local("node.addParallel")
        .unavailable(reason)
        .local("node.addLayer")
        .unavailable(reason)
        .local("node.addOutside")
        .unavailable(reason)
        .sep()
        .item("channels", tr("nodes.channels").text)
        .icon("node_splitter")
        .unavailable(reason)
        .item("transform", tr("nodes.transform").text)
        .icon("color_pipeline")
        .unavailable(reason)
        .sub(tr("nodes.fx").text, fx_menu());
    // pictures of the pool: one is the key of a node of its own
    let pics = crate::params::look::pictures_of(p).into_iter().take(40).fold(Menu::new(), |m, (k, n)| m.item(&format!("matte:{k}"), n).unavailable(reason));
    let m = if pics.items.is_empty() { m } else { m.sub(tr("nodes.matte").text, pics) };
    let m = m.sep().cmd("node.layerAdd");
    if shared.items.is_empty() { m } else { m.sub(tr("nodes.shared").text, shared) }
}
impl Nodes {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let _p = perf::scope("ui.nodes");
        // the page of compositions shows theirs; elsewhere it is as it was there
        if self.page != s.page {
            if s.page == Page::Compose {
                self.was_composing = std::mem::replace(&mut self.composing, true)
            } else if self.page == Page::Compose {
                self.composing = self.was_composing
            }
            self.page = s.page
        }
        // the subject says which graph is meant
        if let Some((k, _)) = s.sub.iter().last().cloned().and_then(|o| s.node_of(&o)).filter(|_| s.page != Page::Compose) {
            if s.is_level(k) && self.owner(s).is_none_or(|o| o != k) {
                self.level = s.level();
                self.after = self.level == Level::GroupAfter;
            }
            self.composing = false;
        } else if self.level == Level::Clip && s.sub.is_empty() && s.level() == Level::GroupAfter {
            // photos of a set: what the desk changes is what is shown
            (self.level, self.after) = (Level::GroupAfter, true);
        }
        if s.sub.iter().last().is_some_and(|o| s.comp_of(o).is_some()) {
            self.composing = true;
        }
        let group = s.target_clip().map_or(0, |c| c.group);
        let no_group = (group == 0).then(|| tr("nodes.no_group").text);
        if group == 0 && matches!(self.level, Level::GroupBefore | Level::GroupAfter) {
            self.level = Level::Clip;
        }
        let tabs = [
            Choice::new("clip", tr("nodes.clip").text),
            Choice::new("timeline", tr("nodes.timeline").text),
            Choice::new("group", tr("nodes.group").text).reason(no_group),
            Choice::new("comp", tr("comp.title").text),
        ];
        let mut tab = match self.level {
            _ if self.composing => 3,
            Level::Clip => 0,
            Level::Timeline => 1,
            _ => 2,
        };
        let before = tab;
        let owner = self.owner(s);
        let zoom = if self.composing { self.comp.zoom(s) } else { owner.and_then(|o| self.views.get(&(o, self.after))).map_or(1.0, |v| v.view.zx) };
        let chosen: RefCell<Option<String>> = RefCell::default();
        let zoomed: RefCell<Option<f64>> = RefCell::default();
        let side = RefCell::new(self.after as usize);
        let composing = self.composing;
        let no_comp = (composing && s.target_comp().is_none()).then(|| tr("comp.none").text.to_string());
        let reason = if composing { no_comp } else { ui.cmds.reason("node.add").map(str::to_string) };
        let in_group = tab == 2;
        let project = s.f.p.clone();
        let wide = area.w > 420.0;
        Panel::new("nodes", tr("panel.nodes"))
            .tabs(&tabs, &mut tab)
            .tools(|ui| {
                let b = Button::new(tr("nodes.add")).icon("plus").small().unavailable(reason.as_deref()).show(ui);
                // (made when it is opened: it looks at every clip)
                let (p, why) = (project.clone(), reason.clone());
                if let Some(c) = ui.menu_button(&b, move || if composing { crate::comp::CompGraph::menu() } else { add_menu(&p, why.as_deref()) }) {
                    *chosen.borrow_mut() = Some(c);
                }
                let text = format!("{:.0} %##zoom", zoom * 100.0);
                let z = Button::new(text.as_str()).small().ghost().show(ui);
                let m = Menu::new().item("fit", tr("nodes.fit").text).sep().item("0.5", "50 %").item("1", "100 %").item("2", "200 %");
                if let Some(c) = ui.menu_button(&z, move || m) {
                    *zoomed.borrow_mut() = Some(c.parse().unwrap_or(0.0));
                }
                if in_group && wide {
                    let seg = [Choice::new("before", tr("nodes.before").text), Choice::new("after", tr("nodes.after").text)];
                    let w = Segmented::width(ui, &seg);
                    let r = ui.alloc(w, dim::HEADER);
                    Segmented::new(crate::desk::cap("nodes.side"), &seg).at(r.mid_strip(dim::CTL_S)).show(ui, &mut side.borrow_mut());
                }
            })
            .show(ui, area, |ui| {
                let body = ui.avail();
                if composing {
                    self.comp.ui(ui, s, body, zoomed.take());
                } else {
                    self.body(ui, s, body, zoomed.take());
                }
            });
        // (what photos of a set share comes after them)
        let shared = tab == 2 && before != 2 && s.target_clip().is_some_and(|c| s.set_node(&c).is_some());
        let after = side.into_inner() == 1 || shared;
        if tab == 3 || before == 3 {
            if tab != before {
                self.composing = tab == 3;
                // what is chosen says which graph is meant: it is let go
                if !composing || s.sub.iter().any(|o| s.comp_of(o).is_some()) {
                    s.sub.clear();
                }
                ui.relayout();
            }
            if composing {
                if let Some(c) = chosen.into_inner() {
                    self.comp.chosen(ui, s, &c);
                }
            }
            return;
        }
        if tab != before || in_group && after != self.after {
            self.after = after && tab == 2;
            self.level = match (tab, self.after) {
                (0, _) => Level::Clip,
                (1, _) => Level::Timeline,
                (_, false) => Level::GroupBefore,
                _ => Level::GroupAfter,
            };
            // the desk follows: the last node of the graph is the subject
            match s.level_grade(self.level) {
                Some((o, g)) if self.level != Level::Clip => {
                    let n = g.and_then(|g| g.nodes.last().map(|n| n.id)).unwrap_or(0);
                    if n != 0 || self.level == Level::Timeline {
                        s.set_sub(Obj::Node(o, n));
                    }
                }
                // a photo of a set alone: without a node of its own the desk would go on with the set
                _ => match s.target_clip().filter(|c| s.set_node(c).is_some()) {
                    Some(c) => s.set_sub(Obj::Node(c.id, c.grade.as_ref().and_then(|g| g.nodes.first()).map_or(0, |n| n.id))),
                    None => s.sub.clear(),
                },
            }
        }
        if let Some(c) = chosen.into_inner() {
            self.add(ui, s, &c, None);
        }
    }
    fn owner(&self, s: &Session) -> Option<Id> {
        s.level_grade(self.level).map(|x| x.0)
    }
    /// The graph of `g` that is drawn: of a layer, or inside a compound node (0: the first one). Where it has more than one graph, a bar of them is drawn
    /// on top of `area`, which keeps the rest.
    fn graph_at(&mut self, ui: &mut Ui, s: &mut Session, owner: Id, g: &Arc<Grade>, area: &mut Rect) -> Id {
        use pn_model::edit::compound as cn;
        let key = (owner, self.after);
        let mut at = self.inside.get(&key).copied().filter(|c| g.node(*c).is_some_and(|n| n.kind == NodeType::Compound)).unwrap_or(0);
        // a node that is chosen is shown where it stands
        let chosen = s.sub.iter().last().and_then(|o| s.node_of(o)).filter(|(k, n)| *k == owner && *n != 0 && *n != at).map(|x| x.1);
        if let Some(sc) = chosen.filter(|n| !cn::is_layer(g, *n)).and_then(|n| cn::scope_of(g, n)) {
            at = sc;
        }
        let inner = |s: &Session, at: Id| s.sub.iter().any(|o| s.node_of(o).is_some_and(|(k, n)| k == owner && n != at && cn::scope_of(g, n) == Some(at)));
        let clip = owner_address(s, owner);
        let mut up = false;
        if !g.layers.is_empty() || at != 0 {
            let bar = area.cut_t(28.0);
            // the graphs: the first one and the layers over it; the one that holds what is shown is lit
            let top = std::iter::successors(Some(at), |c| g.node(*c).map(|n| n.inside).filter(|i| *i != 0)).last().unwrap_or(0);
            let names: Vec<String> = std::iter::once(tr("nodes.first_graph").text.to_string())
                .chain(g.layers.iter().enumerate().map(|(i, l)| {
                    let n = (i + 2).to_string();
                    let name = match g.node(*l) {
                        Some(x) if !x.enabled => trf("nodes.graph_off", &[("n", &n)]),
                        Some(x) if !x.label.is_empty() => x.label.clone(),
                        _ => trf("nodes.graph", &[("n", &n)]),
                    };
                    if g.node(*l).is_some_and(cn::takes_source) { trf("nodes.graph_source", &[("name", &name)]) } else { name }
                }))
                .collect();
            let keys: Vec<String> = (0..names.len()).map(|i| format!("graph{i}")).collect();
            let seg: Vec<Choice> = names.iter().zip(&keys).map(|(n, k)| Choice::new(k, n)).collect();
            let was = g.layers.iter().position(|l| *l == top).map_or(0, |i| i + 1);
            let mut i = was;
            let w = Segmented::width(ui, &seg).min(bar.w - 120.0).max(60.0);
            Segmented::new(crate::desk::cap("nodes.graphs"), &seg).at(rect(bar.x + 8.0, bar.y + 4.0, w, bar.h - 8.0)).show(ui, &mut i);
            if i != was {
                at = if i == 0 { 0 } else { g.layers[i - 1] };
                // (the layer is the subject: its blend and opacity are in the inspector)
                match at {
                    0 => s.sub.clear(),
                    l => s.set_sub(Obj::Node(owner, l)),
                }
            }
            let mut x = bar.x + 16.0 + w;
            let add = Button::cmd("node.layerAdd").icon("plus").small().ghost().at(rect(x, bar.y + 4.0, 24.0, bar.h - 8.0)).show(ui);
            x += 28.0;
            if add.clicked {
                ui.run("node.layerAdd");
            }
            if let Some(l) = g.layers.get(i.wrapping_sub(1)).copied().filter(|_| i > 0) {
                let b = Button::new("···##layer").small().ghost().at(rect(x, bar.y + 4.0, 28.0, bar.h - 8.0)).show(ui);
                x += 32.0;
                let source = g.node(l).is_some_and(cn::takes_source);
                let m = Menu::new().item("down", tr("nodes.layer_down").text).item("up", tr("nodes.layer_up").text).item("switch", tr("nodes.layer_switch").text).item("source", tr("nodes.layer_source").text).checked(source).sep().item("remove", tr("nodes.layer_remove").text);
                if let Some(c) = ui.menu_button(&b, move || m) {
                    let place = |d: i64| json!({"op": "layer", "clip": clip, "node": l, "index": (i as i64 + 1 + d).clamp(2, g.layers.len() as i64 + 1)});
                    let on = g.node(l).is_some_and(|n| n.enabled);
                    let (args, name) = match c.as_str() {
                        "down" => (place(-1), tr("nodes.layer_down").text),
                        "up" => (place(1), tr("nodes.layer_up").text),
                        "source" => (json!({"op": "set", "clip": clip, "node": l, "values": {"source": !source}}), tr("nodes.layer_source").text),
                        "switch" => (json!({"op": "set", "clip": clip, "node": l, "values": {"enabled": !on}}), tr("nodes.layer_switch").text),
                        _ => (json!({"op": "remove", "clip": clip, "node": l}), tr("nodes.layer_remove").text),
                    };
                    let mut args = args;
                    args["label"] = json!(format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner)))));
                    s.run(ui, "grade_node", args);
                }
            }
            // inside a compound node: the way back
            if g.node(at).is_some_and(|n| !cn::is_layer(g, n.id)) {
                let name = g.node(at).map(|n| if n.label.is_empty() { format!("{} {at}", tr("nodes.compound").text) } else { n.label.clone() }).unwrap_or_default();
                let text = format!("‹ {name}##up");
                let b = Button::new(text.as_str()).small().ghost().at(rect(x, bar.y + 4.0, (bar.x + bar.w - x - 8.0).max(40.0), bar.h - 8.0)).show(ui);
                ui.tooltip(&b, tr("nodes.up").text, None, None);
                up = b.clicked;
            }
        }
        // Esc: one level up, to the compound node that was open (a node of its graph that is chosen is let go first)
        if up || at != 0 && !cn::is_layer(g, at) && !inner(s, at) && ui.command("selection.up") {
            let c = at;
            at = g.node(c).map_or(0, |n| n.inside);
            s.set_sub(Obj::Node(owner, c));
            ui.relayout();
        }
        self.inside.insert(key, at);
        self.at = at;
        at
    }
    /// The graph of `at` as the editor draws it: the grade itself where that is all of it.
    fn scope(&mut self, g: &Arc<Grade>, at: Id) -> Arc<Grade> {
        if at == 0 && g.is_flat() {
            return g.clone();
        }
        if let Some((k, a, x)) = &self.scoped {
            if Arc::ptr_eq(k, g) && *a == at {
                return x.clone();
            }
        }
        let x = Arc::new(pn_model::edit::compound::part(g, at));
        self.scoped = Some((g.clone(), at, x.clone()));
        x
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, zoom: Option<f64>) {
        let Some((owner, grade)) = s.level_grade(self.level) else {
            EmptyState { icon: "node_layer", text: tr("nodes.no_clip").text, hint: "", cmds: &[] }.show(ui, area);
            return;
        };
        if self.level == Level::Clip && !s.is_video(owner) {
            EmptyState { icon: "node_layer", text: tr("nodes.no_clip").text, hint: "", cmds: &[] }.show(ui, area);
            return;
        }
        if grade.is_none() && matches!(self.level, Level::GroupBefore | Level::GroupAfter) {
            EmptyState { icon: "node_layer", text: tr("nodes.no_graph").text, hint: "", cmds: &[] }.show(ui, area);
            let r = rect(area.cx() - 60.0, area.cy() + 50.0, 120.0, 22.0);
            if Button::cmd("node.add").at(r).show(ui).clicked {
                let side = if self.level == Level::GroupAfter { "after" } else { "before" };
                let label = format!("{} · {}", ui.cmds.label("node.add"), tr("nodes.group").text);
                s.run(ui, "grade_group", json!({"op": "grade", "group": format!("group:{owner}"), "side": side, "label": label}));
            }
            return;
        }
        let full: Arc<Grade> = grade.unwrap_or_default();
        let mut area = area;
        let at = self.graph_at(ui, s, owner, &full, &mut area);
        let g: Arc<Grade> = self.scope(&full, at);
        let now = (ui.time() / 5.0) as u64;
        let waker = ui.waker();
        let shown = {
            let m = RefCell::new(&mut self.missing);
            let f = |p: &str| {
                let path = p.to_string();
                let (v, _) = m.borrow_mut().get(&path.clone(), now, &waker, move || Ok(!std::path::Path::new(&path).exists()));
                v.unwrap_or(false)
            };
            // found out once for a graph and a canvas
            let canvas = vec2(area.w, area.h);
            if self.laid.as_ref().is_none_or(|l| !Arc::ptr_eq(&l.0, &g) || l.1 != canvas) {
                self.laid = Some((g.clone(), canvas, places(&g, canvas)));
            }
            let Some((_, _, laid)) = &self.laid else { return };
            build(s, owner, Some(&g), laid, &f)
        };
        // ---- thumbnails
        let t = stamp::time(ui, s, owner);
        let h = if self.views.get(&(owner, self.after)).is_some_and(|v| v.view.zx > 1.2) { 216 } else { 108 };
        let seen = self.views.get(&(owner, self.after)).copied();
        let pics: Vec<Option<Tex>> = shown
            .cards
            .iter()
            .map(|c| {
                let n = c.node.as_ref().filter(|n| matches!(n.kind, NodeType::Corrector | NodeType::Fx | NodeType::Compound))?;
                if let Some(v) = seen {
                    let r = v.view.rect(area, rect(c.pos.x, c.pos.y, CARD.x, CARD.y));
                    if !r.overlaps(&area) {
                        return self.thumbs.get(&(owner, n.id)).map(|x| x.1.clone());
                    }
                }
                self.thumb(s, owner, n.id, t, h)
            })
            .collect();
        // ---- cards
        let solos: Vec<&Obj> = s.solo.iter().filter(|o| matches!(o, Obj::Node(k, _) if *k == owner)).collect();
        let holds: Vec<(Id, Id)> = s.sub.iter().filter(|o| !matches!(o, Obj::Node(..))).filter_map(|o| s.node_of(o)).collect();
        let locked = crate::desk::locked(s).is_some();
        let nodes: Vec<GraphNode<Obj>> = shown
            .cards
            .iter()
            .zip(&pics)
            .enumerate()
            .map(|(i, (c, pic))| {
                let kind = match &c.node {
                    None if i == 0 => CardKind::Source,
                    None => CardKind::Output,
                    Some(n) => match n.kind {
                        NodeType::Corrector | NodeType::Fx | NodeType::Compound => CardKind::Full { thumb: pic.as_ref(), glyphs: &c.glyphs },
                        NodeType::Parallel => CardKind::Mixer { icon: "node_parallel", inputs: n.inputs.len() + 1, numbered: false },
                        NodeType::Layer => CardKind::Mixer { icon: "node_layer", inputs: n.inputs.len() + 1, numbered: true },
                        NodeType::Splitter => CardKind::Splitter,
                        NodeType::Combiner => CardKind::Combiner,
                        NodeType::Transform => CardKind::Transform { text: &c.text },
                    },
                };
                let mut x = GraphNode::new(c.key.clone(), kind, c.pos);
                (x.number, x.seg, x.addr) = (&c.number, &c.seg, &c.addr);
                x.label = match &c.node {
                    Some(n) if !n.label.is_empty() => &n.label,
                    _ => &c.text,
                };
                x.color = c.node.as_ref().and_then(|n| chip(ui.theme, n.color));
                x.off = c.node.as_ref().is_some_and(|n| !n.enabled);
                x.solo = solos.contains(&&c.key);
                x.silenced = !solos.is_empty() && !x.solo && c.node.is_some();
                x.locked = locked;
                x.holds_subject = c.node.is_some() && holds.contains(&(owner, c.id));
                x.error = c.error.as_deref();
                x
            })
            .collect();
        let wires: Vec<Wire> = shown.wires.iter().map(|w| Wire { from: w.0, to: w.1, addr: &w.2 }).collect();
        // ---- view
        let all = nodes.iter().map(|n| rect(n.pos.x, n.pos.y, n.size().x, n.size().y)).reduce(|a, b| a.union(&b)).unwrap_or(rect(0.0, 0.0, 1.0, 1.0));
        let subject = s.target_node().and_then(|t| shown.cards.iter().position(|c| c.node.is_some() && c.id == t.1));
        let centre = subject.map(|i| nodes[i].pos + nodes[i].size() * 0.5);
        let fit = |v: &mut View| {
            let room = ((area.w - 2.0 * MARGIN) / all.w).min((area.h - 2.0 * MARGIN) / all.h);
            let pad = if room >= LEAST as f32 { MARGIN } else { TIGHT };
            v.fit(area, all, &NavOpts { min: (LEAST, LEAST), max: (1.0, 1.0), pad, ..Default::default() });
            // what does not fit is shown round the target node, without empty space beyond the ends
            let k = v.zx as f32;
            let keep = |at: Option<f32>, lo: f32, len: f32, room: f32, cur: f64| -> f64 {
                let (view, pad) = (room / k, pad / k);
                match at {
                    Some(c) if len + 2.0 * pad > view => (c - view * 0.5).clamp(lo - pad, (lo + len + pad - view).max(lo - pad)) as f64,
                    _ => cur,
                }
            };
            v.x = keep(centre.map(|c| c.x), all.x, all.w, area.w, v.x);
            v.y = keep(centre.map(|c| c.y), all.y, all.h, area.h, v.y);
        };
        let entry = self.views.entry((owner, self.after)).or_insert(Seen { view: View::default(), auto: true, fitted: None });
        match zoom {
            Some(0.0) => (entry.auto, entry.fitted) = (true, None),
            Some(z) => {
                let k = z / entry.view.zx;
                entry.view.zoom_at(area, area.center(), k, k);
                entry.auto = false;
            }
            None => {}
        }
        // a view that nobody moved follows the content, not the selection
        if entry.auto && !s.dragging() && entry.fitted != Some((all, area)) {
            fit(&mut entry.view);
            entry.fitted = Some((all, area));
        }
        let mut view = entry.view;
        // ---- the graph
        let mut sel = s.sub.clone();
        let was = sel.to_vec();
        let can = |a: Port2, b: Port2| can_connect(&g, &shown.cards[a.0], &shown.cards[b.0], b.1 == KEY_PORT);
        let out = NodeGraph::new("graph", &wires).validate(&can).show(ui, area, &nodes, &mut view, &mut sel);
        if let Some(e) = self.views.get_mut(&(owner, self.after)) {
            if out.nav.changed {
                // `Z` fits, and fitting never makes the names unreadable
                (e.auto, e.fitted) = (out.nav.fitted, None);
            }
            e.view = view;
        }
        self.minimap(ui, area, all, &nodes, owner);
        // the picture without the node that the pointer rests on
        if let Some(c) = out.hovered.and_then(|i| shown.cards.get(i)).filter(|c| c.node.as_ref().is_some_and(|n| n.enabled) && !ui.any_popup()) {
            let name = trf("nodes.without", &[("name", &crate::desk::header::node_label(s, owner, c.id))]);
            s.hover_node(ui, &name, owner, c.id);
        }
        if ui.input.pressed.is_some() && ui.over(area) {
            s.choose_part();
        }
        if sel.to_vec() != was {
            sel.retain(|o| !is_pill(o));
            if sel.is_empty() && self.level != Level::Clip {
                // the graph of the timeline stays the subject while it is shown
                sel = s.sub.clone();
            }
            s.sub = sel;
            s.remember_path();
        } else {
            s.sub.lead = sel.lead.filter(|o| !is_pill(o));
        }
        self.label_field(ui, s, area, &view, &shown, owner);
        self.drops(ui, s, area, &view, &shown, owner);
        let mid = ui.id_of("menu");
        let aid = ui.id_of("add");
        // (one that was opened elsewhere, by the head of its section in the Inspector)
        let mut inner = ui.drain::<OpenNode>().pop().map(|m| (m.0, m.1)).filter(|x| g.node(x.1).is_some());
        for e in out.events {
            match e {
                ItemEvent::Verb(c) => verbs::part_verb(s, ui, &c),
                ItemEvent::Rename(Obj::Node(_, n)) if n != 0 => {
                    let l = g.node(n).map(|n| n.label.clone()).unwrap_or_default();
                    self.rename = Some((n, l, true));
                }
                // a compound node opens: its graph is shown, one level down
                ItemEvent::Open(Obj::Node(k, n)) if g.node(n).is_some_and(|x| x.kind == NodeType::Compound) => inner = Some((k, n)),
                ItemEvent::Open(o @ Obj::Node(..)) => crate::verbs::object::open_object(s, ui, &o),
                ItemEvent::Menu(Some(o), _) if !is_pill(&o) => ui.open_context_menu(mid),
                ItemEvent::Menu(..) | ItemEvent::Create(_) => {
                    self.place = Some(Place { at: out.at, from: None });
                    ui.open_context_menu(aid);
                }
                _ => {}
            }
        }
        if let Some((k, n)) = inner {
            self.inside.insert((owner, self.after), n);
            let inner = full.node(n).map_or(0, |x| x.output);
            s.set_sub(Obj::Node(k, if inner != 0 { inner } else { n }));
            ui.relayout();
        }
        // ---- what was done to it
        let who = s.name(&s.settle(Obj::Clip(owner)));
        let clip = owner_address(s, owner);
        let id_at = |i: usize| shown.cards[i].id;
        let real = !g.nodes.is_empty();
        for a in out.acts {
            match a {
                GraphAct::Move { to, phase } => {
                    // (the source and the output stand where they stand: a pull of them alone moves nothing, and begins no step that nobody would end)
                    if !real || !to.iter().any(|x| id_at(x.0) != 0) {
                        continue;
                    }
                    let mut pos: Map<String, Value> = Map::new();
                    if shown.tidy {
                        for c in shown.cards.iter().filter(|c| c.id != 0) {
                            pos.insert(c.id.to_string(), json!([c.pos.x, c.pos.y]));
                        }
                    }
                    for (i, p) in to.iter().filter(|x| id_at(x.0) != 0) {
                        pos.insert(id_at(*i).to_string(), json!([p.x, p.y]));
                    }
                    if !pos.is_empty() {
                        s.set(ui, phase, &format!("{} · {who}", tr("nodes.move")), "grade_node", json!({"op": "move", "clip": clip, "positions": pos}));
                    }
                }
                GraphAct::Copy(to) if real => {
                    let ids: Vec<Id> = to.iter().map(|x| id_at(x.0)).filter(|i| *i != 0).collect();
                    let pos: Map<String, Value> = to.iter().filter(|x| id_at(x.0) != 0).map(|(i, p)| (id_at(*i).to_string(), json!([p.x, p.y]))).collect();
                    let label = format!("{} · {who}", ui.cmds.label("object.duplicate"));
                    if !ids.is_empty() {
                        s.run(ui, "grade_node", json!({"op": "duplicate", "clip": clip, "nodes": ids, "positions": pos, "label": label}));
                    }
                }
                GraphAct::Connect { from, to, replaces } if real => {
                    let mut ops = vec![];
                    if let Some(w) = replaces.map(|w| &shown.wires[w]).filter(|w| w.1 != to) {
                        ops.push(json!({"tool": "grade_node", "args": self.cut(&shown, &clip, w)}));
                    }
                    let mut c = json!({"op": "connect", "clip": clip, "from": id_at(from.0), "to": id_at(to.0), "input": if to.1 == KEY_PORT { 0 } else { to.1 }, "key": to.1 == KEY_PORT});
                    if self.at != 0 {
                        c["graph"] = json!(self.at);
                    }
                    ops.push(json!({"tool": "grade_node", "args": c}));
                    s.run(ui, "batch", json!({"ops": ops, "label": format!("{} · {who}", tr("nodes.connect"))}));
                }
                GraphAct::Disconnect(w) if real => {
                    let mut a = self.cut(&shown, &clip, &shown.wires[w]);
                    a["label"] = json!(format!("{} · {who}", tr("nodes.disconnect")));
                    s.run(ui, "grade_node", a);
                }
                GraphAct::Add { from, at, detached } => {
                    if let Some(w) = detached.filter(|_| real) {
                        let mut a = self.cut(&shown, &clip, &shown.wires[w]);
                        a["label"] = json!(format!("{} · {who}", tr("nodes.disconnect")));
                        s.run(ui, "grade_node", a);
                    }
                    self.place = Some(Place { at, from: Some((id_at(from.node), from.out, from.port)) });
                    ui.open_context_menu(aid);
                }
                GraphAct::Insert { node, wire } if real => {
                    let w = &shown.wires[wire];
                    let mut a = json!({"op": "insert", "clip": clip, "node": id_at(node), "from": id_at(w.0.0), "to": id_at(w.1.0), "input": w.1.1, "label": format!("{} · {who}", tr("nodes.insert"))});
                    if self.at != 0 {
                        a["graph"] = json!(self.at);
                    }
                    s.run(ui, "grade_node", a);
                }
                _ => {}
            }
        }
        // ---- menus
        let reason = ui.cmds.reason("node.add").map(str::to_string);
        if ui.popup_open(aid) {
            let m = add_menu(&s.f.p, reason.as_deref()).sep().cmd("node.arrange");
            if let Some(c) = ui.context_menu_at(aid, move || m) {
                let p = self.place.take();
                self.add(ui, s, &c, p);
            }
        }
        if ui.popup_open(mid) {
            if let Some(o) = s.sub.iter().last().cloned() {
                let (name, addr) = (crate::desk::header::node_label(s, owner, s.node_of(&o).map_or(0, |x| x.1)), s.addr(&o));
                let printer = Menu::new().cmds(&["printer.redUp", "printer.redDown", "printer.greenUp", "printer.greenDown", "printer.blueUp", "printer.blueDown", "printer.allUp", "printer.allDown"]);
                let extra = Menu::new()
                    .sub(tr("nodes.add").text, add_menu(&s.f.p, reason.as_deref()))
                    .sub(format!("{}##label", ui.cmds.label("object.label")), Menu::new().labels())
                    .sub(format!("{}##window.add", ui.cmds.label("window.add")), crate::desk::windows::menu())
                    .sub(tr("nodes.presets").text, preset_menu(s.node_of(&o).and_then(|(k, n)| s.node(k, n)).is_some_and(|n| !n.windows.is_empty())))
                    .sep()
                    .cmds(&["node.extract", "node.swap", "node.compare", "node.key", "curve.key"])
                    .sep()
                    .cmds(&["node.compound", "node.decompose"])
                    .sep()
                    .cmds(&["node.share", "node.unlink", "node.lock", "node.uses"])
                    .sep()
                    .cmds(&["pick.white", "pick.grey", "pick.black"])
                    .sub(format!("{}##menu.printer", tr("menu.printer").text), printer)
                    .sub(format!("{}##menu.channels", tr("menu.channels").text), Menu::new().cmds(&crate::desk::primary::SWAPS.map(|x| x.0)))
                    .sep()
                    .cmd("grade.saveLut")
                    .cmd("node.arrange");
                let m = crate::kinds::menu(ui, s, &o, &name, &addr, &verbs::part_available, extra);
                if let Some(c) = ui.context_menu_at(mid, move || m) {
                    if c.starts_with("object.") {
                        verbs::part_verb(s, ui, &c);
                    } else if let Some(l) = c.strip_prefix("label.") {
                        mark(s, ui, l);
                    } else {
                        self.add(ui, s, &c, None);
                    }
                }
            }
        }
        self.lit(ui, s);
    }
    /// An effect, a preset, a shared node or a matte that is lit in a menu of the graph: what it would do, on the clips (G-81).
    fn lit(&mut self, ui: &mut Ui, s: &mut Session) {
        let Some(k) = ui.menu_lit().filter(|k| ["fx:", "preset:", "shared:", "matte:"].iter().any(|p| k.starts_with(p))).map(str::to_string) else { return };
        if !k.starts_with("fx:") {
            // a preset of the node, a node that other clips have, a picture as the key of one
            let name = match k.split_once(':') {
                Some(("matte", id)) => s.f.p.media.values().find(|m| format!("media:{}", m.id) == id).map_or(String::new(), |m| m.name.clone()),
                Some((_, n)) => n.to_string(),
                None => return,
            };
            s.hover_command(ui, &name, &k, |s, ui| self.add(ui, s, &k, None), |_, _, _| None);
            return;
        }
        let Some(sc) = schemas::video_fx(&k[3..]) else { return };
        let Some((owner, _)) = s.level_grade(self.level) else { return };
        let name = schema_name(sc).to_string();
        let runs = crate::moving::runs_by_itself(sc);
        let clips: Vec<Id> = s.target_clips().iter().map(|c| c.id).filter(|c| *c == owner || s.clip_ref(owner).is_none()).collect();
        s.hover_command(ui, &name, &k, |s, ui| self.add(ui, s, &k, None), |_, _, _| Some(crate::moving::About::Runs(clips, runs)));
    }
    /// Where the visible part is when the graph is larger than the canvas; pressing it goes there.
    fn minimap(&mut self, ui: &mut Ui, area: Rect, all: Rect, nodes: &[GraphNode<Obj>], owner: Id) {
        let Some(e) = self.views.get_mut(&(owner, self.after)) else { return };
        let v = e.view;
        let seen = rect(v.x as f32, v.y as f32, area.w / v.zx as f32, area.h / v.zy as f32);
        let inside = seen.x <= all.x + 1.0 && seen.y <= all.y + 1.0 && seen.r() >= all.r() - 1.0 && seen.b() >= all.b() - 1.0;
        if inside || area.w < 200.0 || area.h < 120.0 {
            return;
        }
        let t = ui.theme;
        let world = all.union(&seen);
        let k = (112.0 / world.w).min(56.0 / world.h);
        let m = ui.draw.snap_rect(rect(area.r() - 8.0 - world.w * k, area.b() - 8.0 - world.h * k, world.w * k, world.h * k));
        let at = |r: Rect| rect(m.x + (r.x - world.x) * k, m.y + (r.y - world.y) * k, (r.w * k).max(2.0), (r.h * k).max(2.0));
        let id = ui.make_id("minimap");
        let o = ui.interact(m, id, Sense::CLICK | Sense::DRAG);
        ui.draw.rrect(m.inset(-3.0), R3, t.bg_panel);
        ui.draw.stroke(m.inset(-3.0), R3, ui.draw.hair(), t.line_firm);
        for n in nodes {
            let s = n.size();
            ui.draw.rect(at(rect(n.pos.x, n.pos.y, s.x, s.y)), if n.off || n.silenced { t.text_4 } else { t.text_3 });
        }
        ui.draw.stroke(at(seen).intersect(&m), 0.0, 1.0, if o.hovered { t.text_1 } else { t.text_2 });
        ui.node(id, "minimap", m, Role::Canvas, tr("nodes.minimap").text, |_| {});
        if o.held {
            let p = ui.input.mouse;
            e.view.x = (world.x + (p.x - m.x) / k - seen.w * 0.5) as f64;
            e.view.y = (world.y + (p.y - m.y) / k - seen.h * 0.5) as f64;
            e.auto = false;
            ui.repaint();
        }
    }
    /// The command that takes a wire away.
    fn cut(&self, shown: &Shown, clip: &str, w: &(Port2, Port2, String)) -> Value {
        let mut a = json!({"op": "disconnect", "clip": clip, "to": shown.cards[w.1.0].id, "input": if w.1.1 == KEY_PORT { 0 } else { w.1.1 }, "key": w.1.1 == KEY_PORT});
        if self.at != 0 {
            a["graph"] = json!(self.at);
        }
        // the output is of a graph, and a group has two
        if let Some(n) = shown.cards.iter().map(|c| c.id).find(|i| *i != 0) {
            a["node"] = json!(n);
        }
        a
    }
    /// Output of a node as a picture; the last one stays until the next is there.
    fn thumb(&mut self, s: &Session, owner: Id, node: Id, t: Time, h: u32) -> Option<Tex> {
        let key = (owner, node);
        let st = if node == 0 { stamp::source(s, owner, t) } else { stamp::node(s, owner, node, t, false) };
        if let Some((k, x)) = self.thumbs.get(&key) {
            if *k == st && x.height() >= h * 9 / 10 {
                return Some(x.clone());
            }
        }
        let (p, seq) = (s.f.p.clone(), s.seq()?.clone());
        let made = s.app.engine.thumbs.draft(st, h, Prio::Visible, move || {
            let q = source::part(&p, &seq, owner, t, node, false, |g| source::graph_output(g, node)).context("no picture")?;
            Ok((q.project, q.seq, q.t, q.only))
        });
        if let Some(x) = made {
            if self.thumbs.len() > 400 {
                // the graph on screen keeps its last pictures
                self.thumbs.retain(|k, _| k.0 == owner);
            }
            self.thumbs.insert(key, (st, x));
        }
        self.thumbs.get(&key).map(|x| x.1.clone())
    }
    /// Label of a node edited on its card.
    fn label_field(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, v: &View, shown: &Shown, owner: Id) {
        let Some((id, text, fresh)) = &mut self.rename else { return };
        let Some(c) = shown.cards.iter().find(|c| c.id == *id && c.node.is_some()) else {
            self.rename = None;
            return;
        };
        let r = v.rect(area, rect(c.pos.x, c.pos.y, CARD.x, 18.0));
        let r = rect(r.x + 18.0, r.y - 1.0, (r.w - 18.0).max(90.0), dim::CTL_S);
        let f = TextField::new(tr("nodes.label")).at(r).held().show(ui, text);
        if std::mem::take(fresh) {
            ui.set_focus(f.id, false);
        } else if f.ended || f.cancelled || f.focus_lost {
            let (id, text) = (*id, text.clone());
            self.rename = None;
            if !f.cancelled && c.node.as_ref().is_some_and(|n| n.label != text) {
                let label = format!("{} · {}", tr("nodes.label"), c.number);
                if s.run(ui, "param_set", json!({"targets": [s.node_addr(owner, id)], "values": {"label": &text}, "label": label})).is_none() {
                    // refused: the field has the text again and says why
                    self.rename = Some((id, text, false));
                }
            }
        }
    }
    /// Looks, stills, saved grades, effects and clips dropped on a card, or on the graph.
    fn drops(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, v: &View, shown: &Shown, owner: Id) {
        let ok = |d: &ObjDrag| match d.0.first() {
            Some(Obj::Lut(_) | Obj::Still(_) | Obj::Clip(_)) => true,
            Some(Obj::Preset(p)) => p.starts_with(favourites::GRADE) || p.starts_with("fx:"),
            _ => false,
        };
        let Some(d) = ui.dragged::<ObjDrag>().filter(|d| ok(d)) else { return };
        let t = ui.theme;
        let mut hit: Option<(Id, Rect)> = None;
        for c in shown.cards.iter().filter(|c| c.node.is_some()) {
            let n = c.node.as_ref().map_or(CARD, |n| size(n.kind, n.inputs.len()));
            let r = v.rect(area, rect(c.pos.x, c.pos.y, n.x, n.y));
            if area.contains(ui.input.mouse) && r.contains(ui.input.mouse) {
                hit = Some((c.id, r));
            }
        }
        let Some(drop) = ui.drop_target::<ObjDrag>(area, |_| true) else { return };
        if !drop.over {
            return;
        }
        let lut = matches!(d.0.first(), Some(Obj::Lut(_)));
        match hit {
            Some((_, r)) => {
                ui.draw.stroke(r.inset(-2.0), R4 + 2.0, 2.0, t.accent);
                ui.drag_plate(tr(if lut { "nodes.apply_here" } else { "nodes.add_after" }).text, false);
            }
            None => ui.draw.stroke(area.inset(1.0), 0.0, 2.0, t.accent),
        }
        if !drop.dropped {
            return;
        }
        let node = hit.map(|h| h.0).or_else(|| s.grade_with(owner, s.target_node().map_or(0, |x| x.1)).map(|g| g.output)).unwrap_or(0);
        let Some(o) = d.0.first() else { return };
        let name = favourites::name(s, o);
        match o {
            Obj::Clip(from) => {
                if self.level == Level::Clip {
                    let label = format!("{} · {}", ui.cmds.label("grade.fromPrev"), s.name(&Obj::Clip(owner)));
                    s.run(ui, "grade", json!({"op": "apply", "from": format!("clip:{from}"), "clips": [format!("clip:{owner}")], "label": label}));
                } else {
                    ui.held_back("a clip gives its grade only to the graph of a clip");
                }
            }
            Obj::Preset(p) if p.starts_with("fx:") => {
                let mut a = json!({"op": "add", "clip": owner_address(s, owner), "kind": "fx", "fx": &p[if p.contains('/') { 0 } else { 3 }..]});
                if node != 0 {
                    a["after"] = json!(node);
                }
                self.run_add(ui, s, owner, a, &name);
            }
            o => {
                if let Some((tool, mut a)) = favourites::apply_to_node(s, o, owner, node) {
                    a["label"] = json!(format!("{name} · {}", crate::desk::header::node_label(s, owner, node)));
                    s.run(ui, tool, a);
                } else {
                    ui.held_back("there is no node at that place that takes what is dragged");
                }
            }
        }
    }
    fn run_add(&mut self, ui: &mut Ui, s: &mut Session, owner: Id, args: Value, name: &str) {
        let label = format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner))));
        if let Some(id) = verbs::run_step(s, ui, "grade_node", args, &label).and_then(|o| o.json.get("node").and_then(|v| v.as_u64())) {
            s.set_sub(Obj::Node(owner, id));
        }
    }
    /// Adds what the menu says: after the target node, or at a place with the wire that was dropped there.
    fn add(&mut self, ui: &mut Ui, s: &mut Session, what: &str, place: Option<Place>) {
        let Some((owner, g)) = s.level_grade(self.level) else { return };
        let clip = owner_address(s, owner);
        let at = self.at;
        let here = |n: &Id| g.as_ref().is_some_and(|g| pn_model::edit::compound::scope_of(g, *n) == Some(at) && !pn_model::edit::compound::is_layer(g, *n));
        let after = s.target_node().filter(|t| t.0 == owner).map(|t| t.1).filter(|n| *n != 0 && here(n)).or_else(|| g.as_ref().map(|g| pn_model::edit::compound::output_of(g, at))).unwrap_or(0);
        let label = |ui: &Ui, id: &str| ui.cmds.label(id);
        let (kind, fx, how, name) = match what {
            "node.add" => ("corrector", None, "serial", label(ui, "node.add")),
            "node.addBefore" => return ui.run("node.addBefore"),
            "node.addParallel" => ("corrector", None, "parallel", label(ui, "node.addParallel")),
            "node.addLayer" => ("corrector", None, "layer", label(ui, "node.addLayer")),
            "node.addOutside" => ("corrector", None, "outside", label(ui, "node.addOutside")),
            "transform" => ("transform", None, "serial", tr("nodes.transform").text.to_string()),
            "channels" => {
                let mut ops = vec![json!({"tool": "grade_node", "args": {"op": "add", "clip": clip, "kind": "splitter", "after": after}})];
                if after == 0 {
                    ops[0]["args"].as_object_mut().map(|o| o.remove("after"));
                }
                if at != 0 {
                    ops[0]["args"]["graph"] = json!(at);
                }
                ops.push(json!({"tool": "grade_node", "args": {"op": "add", "clip": clip, "kind": "combiner", "after": "$0.node"}}));
                let at = g.as_ref().and_then(|g| g.node(after)).map_or(vec2(0.0, 0.0), |n| vec2(n.pos[0], n.pos[1]));
                for (i, l) in ["R", "G", "B"].iter().enumerate() {
                    let pos = [at.x + 2.0 * GRAPH_GRID.x, at.y + (i as f32 - 1.0) * GRAPH_GRID.y];
                    ops.push(json!({"tool": "grade_node", "args": {"op": "add", "clip": clip, "kind": "corrector", "connect": "free", "after": "$0.node", "label": l, "pos": pos}}));
                }
                for i in 0..3 {
                    ops.push(json!({"tool": "grade_node", "args": {"op": "connect", "clip": clip, "from": format!("${}.node", i + 2), "to": "$1.node", "input": i}}));
                }
                let label = format!("{} · {}", tr("nodes.channels"), s.name(&s.settle(Obj::Clip(owner))));
                if s.run(ui, "batch", json!({"ops": ops, "label": label})).is_some() {
                    self.views.entry((owner, self.after)).and_modify(|v| v.auto = true);
                }
                return;
            }
            x if x.starts_with("preset") => {
                let Some((verb, name)) = x.split_once(':') else { return };
                let targets: Vec<String> = s.target_nodes().iter().filter_map(|o| s.node_of(o)).filter(|n| n.1 != 0).map(|(k, n)| s.node_addr(k, n)).collect();
                let Some(first) = targets.first().cloned() else { return };
                let label = format!("{} · {name}", tr("nodes.presets").text);
                let args = match verb {
                    "preset" => json!({"op": "preset_apply", "targets": targets, "name": name, "label": label}),
                    "presetDrop" => json!({"op": "preset_remove", "name": name}),
                    _ => {
                        // (a name of its own; it is the same for every project)
                        let taken: Vec<String> = pn_commands::tools::node_presets::node_presets().into_iter().map(|p| p.name).collect();
                        let free = (1..).map(|i| format!("{} {i}", tr(if name == "hdr" { "nodes.zones" } else { "nodes.windows" }).text)).find(|n| !taken.contains(n)).unwrap_or_default();
                        json!({"op": "preset_save", "node": first, "name": free, "params": [name]})
                    }
                };
                let said = args["name"].as_str().unwrap_or("").to_string();
                if s.run(ui, "grade_node", args).is_some() && verb == "presetSave" {
                    ui.set_hint(&trf("nodes.preset_kept", &[("name", &said)]));
                }
                return;
            }
            x if x.starts_with("matte:") => {
                let label = format!("{} · {}", tr("nodes.matte").text, s.name(&s.settle(Obj::Clip(owner))));
                let mut a = json!({"op": "add", "clip": clip, "kind": "matte", "media": &x["matte:".len()..], "label": label});
                if let Some(p) = place {
                    a["pos"] = json!([(p.at.x - CARD.x * 0.5).round(), (p.at.y - CARD.y * 0.5).round()]);
                }
                s.run(ui, "grade_node", a);
                return;
            }
            x if x.starts_with("shared:") => {
                let name = &x["shared:".len()..];
                let clips: Vec<String> = if self.level == Level::Clip { crate::verbs::grade::clip_args(s) } else { vec![] };
                let label = format!("{} · {name}", label(ui, "node.share"));
                s.run(ui, "grade_node", json!({"op": "share", "shared": name, "clips": clips, "label": label}));
                return;
            }
            x if x.starts_with("fx:") => ("fx", Some(&x[3..]), "serial", fx_schema(&x[3..]).map(schema_name).unwrap_or_default().to_string()),
            _ => return,
        };
        let mut a = json!({"op": "add", "clip": clip, "kind": kind});
        // (behind the source there is nothing that says which graph of a group is meant)
        if after != 0 {
            a["node"] = json!(after);
        }
        if self.at != 0 {
            a["graph"] = json!(self.at);
        }
        if let Some(f) = fx {
            a["fx"] = json!(f);
        }
        match place {
            Some(p) if how == "serial" => {
                let at = [(p.at.x - CARD.x * 0.5).round(), (p.at.y - CARD.y * 0.5).round()];
                (a["connect"], a["pos"]) = (json!("free"), json!(at));
                match p.from {
                    Some((n, true, port)) if port != KEY_PORT => a["after"] = json!(n),
                    Some((n, out, port)) => {
                        a["after"] = json!(0);
                        let end = if out {
                            json!({"op": "connect", "clip": clip, "from": n, "to": "$0.node", "key": true})
                        } else {
                            json!({"op": "connect", "clip": clip, "from": "$0.node", "to": n, "input": if port == KEY_PORT { 0 } else { port }, "key": port == KEY_PORT})
                        };
                        let ops = json!([{"tool": "grade_node", "args": a}, {"tool": "grade_node", "args": end}]);
                        let label = format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner))));
                        if let Some(id) = s.run(ui, "batch", json!({"ops": ops, "label": label})).and_then(|o| o.json["results"][0]["node"].as_u64()) {
                            s.set_sub(Obj::Node(owner, id));
                        }
                        return;
                    }
                    None => a["after"] = json!(0),
                }
            }
            _ => {
                a["connect"] = json!(how);
                if after != 0 {
                    a["after"] = json!(after);
                }
            }
        }
        self.run_add(ui, s, owner, a, &name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(id: Id, inputs: &[Id]) -> Node {
        Node { id, inputs: inputs.to_vec(), ..Default::default() }
    }
    fn card(id: Id) -> Card {
        Card { id, key: Obj::Node(1, id), node: Some(node(id, &[0])), pos: Vec2::default(), number: String::new(), seg: String::new(), addr: String::new(), glyphs: vec![], text: String::new(), error: None }
    }
    #[test]
    fn tidy_layout_reads_left_to_right() {
        let g = Grade { nodes: vec![node(1, &[0]), node(2, &[1]), node(3, &[1]), Node { kind: NodeType::Parallel, ..node(4, &[2, 3]) }], output: 4, ..Default::default() };
        let p: HashMap<Id, Vec2> = tidy(&g).into_iter().collect();
        assert!(p[&1].x < p[&2].x && p[&2].x < p[&4].x);
        assert_eq!(p[&1].x, 0.0);
        assert_ne!(p[&2].y, p[&3].y);
        let wide = vec2(2000.0, 600.0);
        let (shown, made) = places(&g, wide);
        assert!(made && shown.at[&2] == p[&2], "places that say nothing are replaced");
        // a long chain goes on in a second band of a narrow canvas, and stays where a person put it
        let mut long = Grade { nodes: (1..=9).map(|i| node(i, &[i - 1])).collect(), output: 9, ..Default::default() };
        let small = vec2(468.0, 338.0);
        let (shown, _) = places(&long, small);
        assert!(shown.at[&9].y > shown.at[&1].y && shown.at.values().all(|p| p.x <= 5.0 * GRAPH_GRID.x), "{shown:?}");
        assert!(zoom_of(&long, &shown, small, MARGIN) >= LEAST as f32, "{shown:?}");
        assert!(places(&long, wide).0.at.values().all(|p| p.y == 0.0));
        for (i, n) in long.nodes.iter_mut().enumerate() {
            n.pos = [i as f32 * 160.0 + 7.0, 3.0];
        }
        assert!(!places(&long, small).1);
    }
    /// Eight nodes in six columns, as graded by the reviewers: the ends are inside at the sizes of the panel at 1280, 1728 and 2560.
    #[test]
    fn the_ends_of_a_graph_are_inside() {
        let kind = |id, k, i: &[Id]| Node { kind: k, ..node(id, i) };
        let g = Grade {
            nodes: vec![
                node(1, &[0]),
                node(6, &[0]),
                kind(5, NodeType::Parallel, &[1, 6]),
                node(4, &[5]),
                node(2, &[4]),
                node(8, &[4]),
                kind(7, NodeType::Layer, &[2, 8]),
                node(3, &[7]),
            ],
            output: 3,
            ..Default::default()
        };
        for (w, h) in [(461.0, 210.0), (468.0, 337.0), (856.0, 454.0)] {
            let canvas = vec2(w, h);
            let (l, made) = places(&g, canvas);
            let (wide, tight) = (zoom_of(&g, &l, canvas, MARGIN), zoom_of(&g, &l, canvas, TIGHT));
            assert!(made && wide.max(tight) >= LEAST as f32, "{w} x {h}: {wide} {tight} {l:?}");
            // no two cards on each other
            for (i, a) in g.nodes.iter().enumerate() {
                for b in &g.nodes[..i] {
                    let r = |n: &Node| rect(l.at[&n.id].x, l.at[&n.id].y, size(n.kind, n.inputs.len()).x, size(n.kind, n.inputs.len()).y);
                    assert!(!r(a).overlaps(&r(b)), "{} {}", a.id, b.id);
                }
            }
        }
    }
    #[test]
    fn circles_and_keys_are_refused() {
        let g = Grade { nodes: vec![node(1, &[0]), node(2, &[1])], output: 2, ..Default::default() };
        assert!(can_connect(&g, &card(2), &card(1), false).is_err());
        assert!(can_connect(&g, &card(1), &card(2), false).is_ok());
        assert!(can_connect(&g, &card(1), &card(2), true).is_ok());
        let mut mixer = card(2);
        mixer.node.as_mut().unwrap().kind = NodeType::Layer;
        assert!(can_connect(&g, &card(1), &mixer, true).is_err(), "mixers have no key");
    }
    #[test]
    fn splitter_outputs_follow_the_combiner() {
        let g = Grade {
            nodes: vec![Node { kind: NodeType::Splitter, ..node(1, &[0]) }, node(2, &[1]), node(3, &[1]), node(4, &[1]), Node { kind: NodeType::Combiner, ..node(5, &[3, 2, 4]) }],
            output: 5,
            ..Default::default()
        };
        assert_eq!([2, 3, 4].map(|n| splitter_port(&g, n, 0)), [1, 0, 2]);
    }
    #[test]
    fn footers_say_what_a_node_contains() {
        let mut n = node(1, &[0]);
        assert!(glyphs(&n).is_empty());
        n.params.set(schemas::node(), "gain", [1.1, 1.0, 1.0, 1.0], None).unwrap();
        n.curves.y = vec![[0.0, 0.0], [1.0, 0.9]];
        n.lut = "builtin:x".into();
        n.params.set(schemas::node(), "exposure", [0.5; 4], Some(Time::ZERO)).unwrap();
        let g = glyphs(&n);
        assert!(g.contains(&("wheel", false)) && g.contains(&("curves", false)) && g.contains(&("lut", false)), "{g:?}");
    }
}
