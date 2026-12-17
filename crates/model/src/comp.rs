//! Compositions: graphs of nodes that make one picture (docs/design/compositing.md). Edges point from a node to its inputs, by port.
use crate::comp_kinds::{self, Kind, PortType};
use crate::model::*;
use crate::params::*;
use crate::vector::{MAX_OUTLINES, VShape};
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Nodes of one composition with its groups, groups inside of groups.
pub const MAX_NODES: usize = 512;
pub const MAX_GROUPS: usize = 8;

fn on(b: &bool) -> bool {
    *b
}
fn one(v: &f32) -> bool {
    *v == 1.0
}

/// What the numbers of a composition that is used as a clip mean.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum CompLight {
    /// Scene light when any loader brings some.
    #[default]
    Auto,
    Scene,
    Display,
}
crate::foreign::lenient!(CompLight);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompNode {
    pub id: Id,
    /// See `comp_kinds`. One that this version does not know is kept and hands its first input on.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "dflt")]
    pub label: String,
    #[serde(skip_serializing_if = "on")]
    pub enabled: bool,
    pub pos: [f32; 2],
    /// Nodes by port, 0 = nothing. Inside of a group a node `input` reads port `stream` of the group.
    #[serde(skip_serializing_if = "dflt")]
    pub inputs: Vec<Id>,
    #[serde(skip_serializing_if = "dflt")]
    pub params: ParamSet,
    #[serde(skip_serializing_if = "dflt")]
    pub media: Id,
    #[serde(skip_serializing_if = "dflt")]
    pub stream: u32,
    #[serde(skip_serializing_if = "dflt")]
    pub sequence: Id,
    /// Loaders: source time at comp time 0, exactly; the parameter `start` is added.
    #[serde(skip_serializing_if = "dflt")]
    pub src_in: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub curves: Curves,
    #[serde(skip_serializing_if = "dflt")]
    pub lut: String,
    #[serde(skip_serializing_if = "one")]
    pub lut_mix: f32,
    #[serde(skip_serializing_if = "dflt")]
    pub shapes: Vec<Arc<VShape>>,
    #[serde(skip_serializing_if = "dflt")]
    pub runs: Vec<crate::rich::TextRun>,
    /// The graph of a group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner: Option<Arc<Comp>>,
    /// A loader that a template asks to be filled.
    #[serde(skip_serializing_if = "dflt")]
    pub drop_zone: bool,
    /// The node it is an instance of: what is set at one of them is set at all.
    #[serde(skip_serializing_if = "dflt")]
    pub instance: Id,
    /// What else it can be set to; that at `version` is how it is now, and stands here as it was when another one was chosen.
    #[serde(skip_serializing_if = "dflt")]
    pub versions: Vec<Arc<NodeState>>,
    #[serde(skip_serializing_if = "dflt")]
    pub version: u32,
    /// Its picture is kept on disk.
    #[serde(skip_serializing_if = "dflt")]
    pub keep: bool,
}
/// What a node is set to, without its wires, its place and its name: a version of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NodeState {
    #[serde(skip_serializing_if = "dflt")]
    pub name: String,
    #[serde(skip_serializing_if = "dflt")]
    pub params: ParamSet,
    #[serde(skip_serializing_if = "dflt")]
    pub curves: Curves,
    #[serde(skip_serializing_if = "dflt")]
    pub lut: String,
    #[serde(skip_serializing_if = "one")]
    pub lut_mix: f32,
    #[serde(skip_serializing_if = "dflt")]
    pub shapes: Vec<Arc<VShape>>,
    #[serde(skip_serializing_if = "dflt")]
    pub runs: Vec<crate::rich::TextRun>,
}
impl Default for NodeState {
    fn default() -> Self {
        NodeState { name: String::new(), params: ParamSet::default(), curves: Curves::default(), lut: String::new(), lut_mix: 1.0, shapes: vec![], runs: vec![] }
    }
}
/// Versions of one node, things that stand beside the nodes of one graph.
pub const MAX_VERSIONS: usize = 64;
pub const MAX_MARKS: usize = 256;
impl Default for CompNode {
    fn default() -> Self {
        CompNode {
            id: 0,
            kind: String::new(),
            label: String::new(),
            enabled: true,
            pos: [0.0; 2],
            inputs: vec![],
            params: ParamSet::default(),
            media: 0,
            stream: 0,
            sequence: 0,
            src_in: Time::ZERO,
            curves: Curves::default(),
            lut: String::new(),
            lut_mix: 1.0,
            shapes: vec![],
            runs: vec![],
            inner: None,
            drop_zone: false,
            instance: 0,
            versions: vec![],
            version: 0,
            keep: false,
        }
    }
}
impl CompNode {
    pub fn new(id: Id, kind: &str) -> CompNode {
        CompNode { id, kind: kind.into(), ..Default::default() }
    }
    pub fn info(&self) -> Option<Kind> {
        comp_kinds::kind(&self.kind)
    }
    /// The parameters of this node; a group shows what its graph publishes.
    pub fn schema(&self) -> Option<&'static ParamSchema> {
        match &self.inner {
            Some(g) if self.kind == "group" => Some(g.published_schema()),
            _ if self.kind == "custom" => Some(crate::pixel_code::schema(self.params.text(crate::pixel_code::CODE))),
            _ => self.info().map(|k| k.schema),
        }
    }
    pub fn input(&self, port: usize) -> Id {
        self.inputs.get(port).copied().unwrap_or(0)
    }
    /// The number of a port by its name.
    pub fn input_named(&self, port: &str) -> Id {
        self.info().and_then(|k| k.port_named(port)).map_or(0, |i| self.input(i))
    }
    pub fn connect(&mut self, port: usize, from: Id) {
        if self.inputs.len() <= port {
            self.inputs.resize(port + 1, 0)
        }
        self.inputs[port] = from;
        while self.inputs.last() == Some(&0) {
            self.inputs.pop();
        }
    }
    pub fn out(&self) -> PortType {
        self.info().map_or(PortType::Image, |k| k.out)
    }
    /// What it is set to.
    pub fn state(&self) -> NodeState {
        NodeState {
            name: String::new(),
            params: self.params.clone(),
            curves: self.curves.clone(),
            lut: self.lut.clone(),
            lut_mix: self.lut_mix,
            shapes: self.shapes.clone(),
            runs: self.runs.clone(),
        }
    }
    pub fn set_state(&mut self, s: &NodeState) {
        let NodeState { name: _, params, curves, lut, lut_mix, shapes, runs } = s.clone();
        (self.params, self.curves, self.lut, self.lut_mix, self.shapes, self.runs) = (params, curves, lut, lut_mix, shapes, runs)
    }
    /// What instances of a node share.
    fn same_as(&self, o: &CompNode) -> bool {
        (&self.params, &self.curves, &self.lut, self.lut_mix, &self.shapes, &self.runs, self.media, self.stream, self.sequence, self.src_in, self.enabled)
            == (&o.params, &o.curves, &o.lut, o.lut_mix, &o.shapes, &o.runs, o.media, o.stream, o.sequence, o.src_in, o.enabled)
    }
    fn become_as(&mut self, o: &CompNode) {
        self.set_state(&o.state());
        (self.media, self.stream, self.sequence, self.src_in, self.enabled) = (o.media, o.stream, o.sequence, o.src_in, o.enabled)
    }
    /// What it is called where nobody named it.
    pub fn title(&self) -> &str {
        match self.label.as_str() {
            "" => self.info().map_or(self.kind.as_str(), |k| k.en),
            l => l,
        }
    }
}
/// A parameter of a node that users of the composition see as their own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Published {
    /// Name of the parameter outside (`ParamSet` id).
    pub id: String,
    pub name: String,
    /// The same in Chinese, of graphics that come with Pounce: a name that somebody gave is one in every language.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name_zh: String,
    pub node: Id,
    pub param: String,
    /// Where it stands in the settings of who uses it; "": with the others that have none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// From where to where the slider goes; None: as that of the parameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<[f32; 2]>,
}
/// Something that stands in a graph beside its nodes.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum GraphNoteKind {
    /// A text.
    #[default]
    Note,
    /// A field behind nodes: they move with it.
    Underlay,
    /// A view of the graph that can be gone back to.
    Bookmark,
}
crate::foreign::lenient!(GraphNoteKind);
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphNote {
    pub id: Id,
    pub kind: GraphNoteKind,
    /// What it says.
    #[serde(skip_serializing_if = "dflt")]
    pub text: String,
    /// Place in the graph: x, y, width, height. Of a bookmark what is seen.
    pub rect: [f32; 4],
    /// Name of a label colour; "": the usual one.
    #[serde(skip_serializing_if = "dflt")]
    pub color: String,
}
impl GraphNote {
    pub fn error(&self) -> Option<String> {
        if self.rect.iter().any(|v| !v.is_finite() || v.abs() > 1e6) || self.rect[2] <= 0.0 || self.rect[3] <= 0.0 {
            return Some("its place is [x, y, width, height] of the graph".into());
        }
        (self.text.len() > 8192).then(|| "its text is too long".into())
    }
}
/// The template in the library that a composition was made of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FromTemplate {
    /// Its own id: every version of a template has the same one, also where it is called otherwise.
    pub id: String,
    pub name: String,
    /// Counted from 1.
    pub version: u32,
}
/// What a composition is made to be used as.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum CompRole {
    /// A picture of its own, or whatever somebody uses it as.
    #[default]
    Picture,
    /// An effect. Its length is that of its clip when it has one of its own.
    Effect,
    /// Of two pictures, its first and its second input.
    Transition,
}
crate::foreign::lenient!(CompRole);
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Comp {
    #[serde(skip_serializing_if = "dflt")]
    pub id: Id,
    pub name: String,
    #[serde(skip_serializing_if = "dflt")]
    pub bin: Id,
    #[serde(skip_serializing_if = "dflt")]
    pub light: CompLight,
    #[serde(skip_serializing_if = "dflt")]
    pub role: CompRole,
    pub nodes: Vec<CompNode>,
    /// The node whose picture it is. 0: the input as it comes, nothing in a clip.
    pub output: Id,
    #[serde(skip_serializing_if = "dflt")]
    pub published: Vec<Published>,
    /// The nodes it was made of, the last one its output (`edit::reset_comp`). None: not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made: Option<Arc<Vec<CompNode>>>,
    /// Length of a template whose length is its own; parts that stay as they are at its ends when it is stretched.
    #[serde(skip_serializing_if = "dflt")]
    pub duration: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub intro: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub outro: Time,
    /// Where such a template begins in its own time (it was made of a part of a clip).
    #[serde(skip_serializing_if = "dflt")]
    pub start: Time,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<Arc<FromTemplate>>,
    /// Notes, underlays, bookmarks of this graph.
    #[serde(skip_serializing_if = "dflt")]
    pub marks: Vec<GraphNote>,
}
pub type CompRef = Arc<Comp>;

impl Comp {
    /// Time of a template at `u` in a clip of length `dur`, and how fast it runs there: its beginning and its end stay as they are, the middle
    /// is stretched. A clip with no room for both shows them cut, in proportion.
    pub fn fitted(&self, u: Time, dur: Time) -> (Time, f64) {
        let (t, k) = self.stretched(u, dur);
        (self.start + t, k)
    }
    fn stretched(&self, u: Time, dur: Time) -> (Time, f64) {
        let all = self.duration;
        let a = self.intro.clamp(Time::ZERO, all);
        let b = self.outro.clamp(Time::ZERO, all - a);
        if dur <= a + b {
            let cut = if (a + b).0 == 0 { Time::ZERO } else { Time((dur.0 as i128 * a.0 as i128 / (a + b).0 as i128) as i64) };
            return (if u < cut { u } else { all - (dur - u) }, 1.0);
        }
        if u < a {
            return (u, 1.0);
        }
        if u > dur - b {
            return (all - (dur - u), 1.0);
        }
        let k = (all - a - b).0 as f64 / (dur - a - b).0 as f64;
        (a + (u - a).mul_f64(k), k)
    }
    pub fn index(&self, id: Id) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }
    pub fn node(&self, id: Id) -> Option<&CompNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: Id) -> Option<&mut CompNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    /// The graph that holds a node: the composition or one of its groups.
    pub fn graph_of(&self, id: Id) -> Option<&Comp> {
        if self.node(id).is_some() {
            return Some(self);
        }
        self.nodes.iter().filter_map(|n| n.inner.as_deref()).find_map(|g| g.graph_of(id))
    }
    /// A node of the composition or of any of its groups.
    pub fn find(&self, id: Id) -> Option<&CompNode> {
        self.graph_of(id)?.node(id)
    }
    /// The groups around a node, outermost first.
    pub fn path_to(&self, id: Id) -> Option<Vec<Id>> {
        if self.node(id).is_some() {
            return Some(vec![]);
        }
        self.nodes.iter().find_map(|n| {
            let mut p = n.inner.as_deref()?.path_to(id)?;
            p.insert(0, n.id);
            Some(p)
        })
    }
    /// The graph of a group (0 = the composition itself), for changes.
    pub fn graph_mut(&mut self, group: Id) -> Option<&mut Comp> {
        if group == 0 {
            return Some(self);
        }
        let path = self.path_to(group)?;
        let mut g = self;
        for id in path.into_iter().chain([group]) {
            g = Arc::make_mut(g.node_mut(id)?.inner.as_mut()?)
        }
        Some(g)
    }
    /// A node of the composition or of any of its groups, for changes.
    pub fn find_mut(&mut self, id: Id) -> Option<&mut CompNode> {
        let group = self.path_to(id)?.last().copied().unwrap_or(0);
        self.graph_mut(group)?.node_mut(id)
    }
    /// Every node, those of groups behind their group.
    pub fn visit<'a>(&'a self, f: &mut dyn FnMut(&'a CompNode)) {
        for n in &self.nodes {
            f(n);
            if let Some(g) = &n.inner {
                g.visit(f)
            }
        }
    }
    /// What writes a file of the same name as in `o` writes it there: the folder is one of a Mac, and has no name in what travels.
    pub fn write_as(&mut self, o: &Comp) {
        for n in &mut self.nodes {
            if n.kind == "saver"
                && let Some(b) = o.find(n.id)
                && file_name(n.params.text("path")) == file_name(b.params.text("path"))
            {
                let at = b.params.text("path").to_string();
                n.params.set_text("path", &at)
            }
            if let Some(g) = &mut n.inner {
                Arc::make_mut(g).write_as(o)
            }
        }
    }
    pub fn all_nodes(&self) -> Vec<&CompNode> {
        let mut v = vec![];
        self.visit(&mut |n| v.push(n));
        v
    }
    fn depth(&self) -> usize {
        self.nodes.iter().filter_map(|n| n.inner.as_deref()).map(|g| g.depth() + 1).max().unwrap_or(0)
    }
    /// Every node after its inputs (those that do not reach the output included); None: a cycle.
    pub fn order(&self) -> Option<Vec<usize>> {
        let at: HashMap<Id, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let (mut state, mut out, mut stack) = (vec![0u8; self.nodes.len()], Vec::with_capacity(self.nodes.len()), vec![]);
        for root in 0..self.nodes.len() {
            stack.push(root);
            while let Some(&i) = stack.last() {
                if state[i] == 0 {
                    state[i] = 1;
                    for d in self.nodes[i].inputs.iter().filter_map(|id| at.get(id).copied()) {
                        match state[d] {
                            0 => stack.push(d),
                            1 => return None,
                            _ => {}
                        }
                    }
                } else {
                    stack.pop();
                    if state[i] == 1 {
                        state[i] = 2;
                        out.push(i);
                    }
                }
            }
        }
        Some(out)
    }
    /// Nodes the output needs.
    pub fn reachable(&self) -> HashSet<Id> {
        let (mut seen, mut todo) = (HashSet::new(), vec![self.output]);
        while let Some(id) = todo.pop() {
            if let Some(n) = self.node(id).filter(|n| seen.insert(n.id)) {
                todo.extend(n.inputs.iter().copied().filter(|i| *i != 0))
            }
        }
        seen
    }
    /// Media and timelines its loaders show.
    pub fn sources(&self) -> (HashSet<Id>, HashSet<Id>) {
        let (mut media, mut seqs) = (HashSet::new(), HashSet::new());
        self.visit(&mut |n| {
            match n.kind.as_str() {
                "media" | "channel.crypto" if n.media != 0 => media.insert(n.media),
                "timeline" if n.sequence != 0 => seqs.insert(n.sequence),
                _ => false,
            };
        });
        // what it would show again
        for n in self.made.iter().flat_map(|m| m.iter()) {
            match n.kind.as_str() {
                "media" | "channel.crypto" if n.media != 0 => drop(media.insert(n.media)),
                "timeline" if n.sequence != 0 => drop(seqs.insert(n.sequence)),
                _ => {}
            }
        }
        (media, seqs)
    }
    /// The published parameters as a schema. Its entries stand for the parameters inside; there is one per layout and process.
    pub fn published_schema(&self) -> &'static ParamSchema {
        use std::sync::{Mutex, OnceLock};
        type Key = Vec<(String, String, String, String, [u32; 4], String)>;
        static KNOWN: OnceLock<Mutex<HashMap<Key, &'static ParamSchema>>> = OnceLock::new();
        let mut key: Key = vec![];
        let mut defs: Vec<ParamDef> = vec![];
        let mut plain: Vec<[f32; 4]> = vec![];
        for x in &self.published {
            let Some((n, s, d)) = self.find(x.node).and_then(|n| n.schema().map(|s| (n, s))).and_then(|(n, s)| s.def(&x.param).map(|d| (n, s, d))) else { continue };
            // who sets nothing has what the node has, and is told so; what moves is told as before
            let mut d = d.clone();
            plain.push(d.def);
            if d.ty != ParamType::Str && n.params.find(&x.param).is_some() && !n.params.animated(&x.param) && n.params.link(&x.param).is_none() {
                d.def = n.params.value(s, &x.param, Time::ZERO)
            }
            if let Some(r) = x.range.filter(|r| r[0] < r[1]) {
                (d.smin, d.smax) = (r[0].clamp(d.min, d.max), r[1].clamp(d.min, d.max))
            }
            key.push((x.id.clone(), x.name.clone(), x.name_zh.clone(), format!("{}.{} {} {}", s.id, d.id, d.smin, d.smax), d.def.map(f32::to_bits), x.page.clone()));
            defs.push(d);
        }
        let known = KNOWN.get_or_init(Default::default);
        let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = known.get(&key) {
            return s;
        }
        // schemas live as long as the process: one per set of names and own values that was ever published; when they have become very many, the own values
        // are not told any more
        if known.len() >= 4096 {
            defs.iter_mut().zip(plain).for_each(|(d, p)| d.def = p);
            key.iter_mut().zip(&defs).for_each(|(k, d)| k.4 = d.def.map(f32::to_bits));
            if let Some(s) = known.get(&key) {
                return s;
            }
        }
        let keep = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
        for (d, k) in defs.iter_mut().zip(&key) {
            let name = keep(if k.1.is_empty() { d.en } else { &k.1 });
            (d.id, d.group) = (keep(&k.0), if k.5.is_empty() { "published" } else { keep(&k.5) });
            if !k.1.is_empty() {
                (d.en, d.zh) = (name, if k.2.is_empty() { name } else { keep(&k.2) })
            }
        }
        let s: &'static ParamSchema = Box::leak(Box::new(ParamSchema {
            id: "published",
            en: "Published",
            zh: "发布的参数",
            category: "comp",
            defs: Box::leak(defs.into_boxed_slice()),
            flags: 0,
        }));
        known.insert(key, s);
        s
    }
    /// The graph as a user of it sees it: published parameters have the user's values where there are any.
    pub fn with_published(&self, values: &ParamSet) -> Option<Comp> {
        let mut g: Option<Comp> = None;
        for x in self.published.iter().filter(|x| values.find(&x.id).is_some() || values.link(&x.id).is_some()) {
            let g = g.get_or_insert_with(|| self.clone());
            if let Some(n) = g.find_mut(x.node) {
                n.params.adopt(&x.param, values, &x.id)
            }
        }
        g
    }
}

// ------------------------------------------------------------------ soundness
/// What is wrong with a composition; `next` = first unused id.
pub(crate) fn comp_errors(c: &Comp, next: Id) -> Vec<String> {
    let mut out = vec![];
    let who = format!("composition {} '{}'", c.id, c.name);
    let mut ids = HashSet::new();
    let nodes = c.all_nodes();
    if nodes.len() > MAX_NODES {
        out.push(format!("{who}: {} nodes, at most {MAX_NODES} are possible", nodes.len()));
        return out;
    }
    if c.depth() > MAX_GROUPS {
        out.push(format!("{who}: groups lie inside of each other more than {MAX_GROUPS} deep"));
    }
    for n in &nodes {
        if n.id == 0 || n.id >= next || !ids.insert(n.id) {
            out.push(format!("{who}: bad node id {}", n.id));
        }
        if n.shapes.len() > MAX_OUTLINES {
            out.push(format!("{who}: node {} has {} outlines, at most {MAX_OUTLINES} are possible", n.id, n.shapes.len()));
            continue;
        }
        if let Some(e) = crate::rich::problem(&n.runs) {
            out.push(format!("{who}: node {}: {e}", n.id));
        }
        for (i, s) in n.shapes.iter().enumerate() {
            if s.id == 0 || s.id >= next || n.shapes[..i].iter().any(|x| x.id == s.id) {
                out.push(format!("{who}: bad outline id {}", s.id));
            }
            if let Some(e) = s.error() {
                out.push(format!("{who}: node {}: {e}", n.id));
            }
        }
        if n.kind == "group" && n.inner.is_none() {
            out.push(format!("{who}: group {} has no graph", n.id));
        }
        if n.instance != 0 && !nodes.iter().any(|m| m.id == n.instance && m.kind == n.kind && m.instance == 0 && m.id != n.id) {
            out.push(format!("{who}: node {} is an instance of a node that is not there", n.id));
        }
        if n.versions.len() > MAX_VERSIONS || (n.version as usize) >= n.versions.len().max(1) {
            out.push(format!("{who}: node {} has no version {}", n.id, n.version + 1));
        }
        for v in &n.versions {
            if v.shapes.len() > MAX_OUTLINES || v.shapes.iter().any(|s| s.id == 0 || s.id >= next || s.error().is_some()) || crate::rich::problem(&v.runs).is_some() {
                out.push(format!("{who}: a version of node {} is damaged", n.id));
            }
        }
    }
    fn graph(c: &Comp, who: &str, next: Id, out: &mut Vec<String>) {
        if c.marks.len() > MAX_MARKS {
            out.push(format!("{who}: {} notes, at most {MAX_MARKS} are possible", c.marks.len()));
        }
        for (i, m) in c.marks.iter().enumerate().take(MAX_MARKS) {
            if m.id == 0 || m.id >= next || c.marks[..i].iter().any(|x| x.id == m.id) {
                out.push(format!("{who}: bad id {} of a note", m.id));
            }
            if let Some(e) = m.error() {
                out.push(format!("{who}: note {}: {e}", m.id));
            }
        }
        for n in &c.nodes {
            for (i, id) in n.inputs.iter().enumerate().filter(|x| *x.1 != 0) {
                if c.node(*id).is_none() {
                    out.push(format!("{who}: node {} is connected to a missing node", n.id));
                }
                let Some(k) = n.info() else { continue };
                match (k.port(i), c.node(*id).map(CompNode::out)) {
                    (None, _) => out.push(format!("{who}: node {} has too many inputs", n.id)),
                    (Some(p), Some(from)) if !p.ty.takes(from) => {
                        out.push(format!("{who}: node {} gets a {} where it needs {}", n.id, from.word(), match p.ty {
                            PortType::Image => "an image",
                            PortType::Scene => "a scene",
                            PortType::Material => "a material",
                            _ => "a shape",
                        }))
                    }
                    _ => {}
                }
            }
            if let Some(g) = &n.inner {
                graph(g, who, next, out)
            }
        }
        if c.output != 0 && c.node(c.output).is_none() {
            out.push(format!("{who}: the output is a missing node"));
        }
        if c.order().is_none() {
            out.push(format!("{who}: the node graph has a cycle"));
        }
        let mut names = HashSet::new();
        for x in &c.published {
            if x.id.is_empty() || !names.insert(&x.id) {
                out.push(format!("{who}: bad published parameter '{}'", x.id));
            }
        }
    }
    graph(c, &who, next, &mut out);
    out
}
/// Makes a composition sound: keeps every node and all connections that are possible.
pub(crate) fn repair_comp(c: &mut Comp, fresh: &mut dyn FnMut() -> Id, next: Id) {
    let mut seen = HashSet::new();
    let mut left = MAX_NODES;
    go(c, &mut seen, fresh, next, MAX_GROUPS, &mut left);
    fn go(c: &mut Comp, seen: &mut HashSet<Id>, fresh: &mut dyn FnMut() -> Id, next: Id, deep: usize, left: &mut usize) {
        c.nodes.truncate(*left);
        *left -= c.nodes.len();
        for n in &mut c.nodes {
            if n.id == 0 || n.id >= next || !seen.insert(n.id) {
                n.id = fresh();
                seen.insert(n.id);
            }
            n.runs.retain(|r| r.problem().is_none());
            n.runs.truncate(crate::rich::MOST_RUNS);
            n.shapes.truncate(MAX_OUTLINES);
            let mut outlines = HashSet::new();
            let shapes = std::mem::take(&mut n.shapes);
            n.shapes = shapes
                .into_iter()
                .filter_map(|s| {
                    let mut s = Arc::unwrap_or_clone(s).repaired()?;
                    if s.id == 0 || s.id >= next || !outlines.insert(s.id) {
                        s.id = fresh();
                        outlines.insert(s.id);
                    }
                    Some(Arc::new(s))
                })
                .collect();
            if n.kind == "group" {
                if deep == 0 {
                    n.inner = None
                }
                let mut g = n.inner.take().map(Arc::unwrap_or_clone).unwrap_or_default();
                go(&mut g, seen, fresh, next, deep.saturating_sub(1), left);
                n.inner = Some(Arc::new(g))
            }
        }
        c.marks.truncate(MAX_MARKS);
        let mut seen_marks = HashSet::new();
        for m in &mut c.marks {
            m.text.truncate((0..=m.text.len().min(8192)).rev().find(|i| m.text.is_char_boundary(*i)).unwrap_or(0));
            if m.error().is_some() {
                m.rect = [0.0, 0.0, 200.0, 100.0]
            }
            if m.id == 0 || m.id >= next || !seen_marks.insert(m.id) {
                m.id = fresh();
                seen_marks.insert(m.id);
            }
        }
        let ids: HashSet<Id> = c.nodes.iter().map(|n| n.id).collect();
        let outs: HashMap<Id, PortType> = c.nodes.iter().map(|n| (n.id, n.out())).collect();
        let masters: HashMap<Id, (String, Id)> = c.nodes.iter().map(|n| (n.id, (n.kind.clone(), n.instance))).collect();
        for n in &mut c.nodes {
            if n.instance != 0 && !masters.get(&n.instance).is_some_and(|m| m.0 == n.kind && m.1 == 0 && n.instance != n.id) {
                n.instance = 0
            }
            n.versions.truncate(MAX_VERSIONS);
            n.versions.retain(|v| v.shapes.len() <= MAX_OUTLINES && v.shapes.iter().all(|s| s.id != 0 && s.id < next && s.error().is_none()) && crate::rich::problem(&v.runs).is_none());
            if n.version as usize >= n.versions.len().max(1) {
                n.version = 0
            }
            let k = n.info();
            for (i, id) in n.inputs.iter_mut().enumerate() {
                let fits = k.is_none_or(|k| k.port(i).is_some_and(|p| outs.get(id).is_none_or(|o| p.ty.takes(*o))));
                if !ids.contains(id) || !fits {
                    *id = 0
                }
            }
            while n.inputs.last() == Some(&0) {
                n.inputs.pop();
            }
        }
        if !ids.contains(&c.output) {
            c.output = 0
        }
        if c.order().is_none() {
            let wires: Vec<Vec<Id>> = c.nodes.iter_mut().map(|n| std::mem::take(&mut n.inputs)).collect();
            for (i, w) in wires.into_iter().enumerate() {
                for (port, id) in w.into_iter().enumerate().filter(|x| x.1 != 0) {
                    c.nodes[i].connect(port, id);
                    if c.order().is_none() {
                        c.nodes[i].connect(port, 0)
                    }
                }
            }
        }
        let mut names = HashSet::new();
        c.published.retain(|x| !x.id.is_empty() && names.insert(x.id.clone()));
    }
}
/// Instances of a node are set alike: what one of them has become since `old` the others become too.
pub(crate) fn follow_instances(old: &Comp, c: &mut Comp) {
    if c.all_nodes().iter().all(|n| n.instance == 0) {
        return;
    }
    // where the node itself is gone, the first of its instances is what the others follow
    let lost: Vec<(Id, Id)> = {
        let all = c.all_nodes();
        let there = |n: &CompNode| all.iter().any(|m| m.id == n.instance && m.kind == n.kind && m.instance == 0 && m.id != n.id);
        all.iter().filter(|n| n.instance != 0 && !there(n)).map(|n| (n.id, n.instance)).collect()
    };
    let mut first: BTreeMap<Id, Id> = BTreeMap::new();
    for (id, of) in lost {
        let lead = *first.entry(of).or_insert(id);
        if let Some(n) = c.find_mut(id) {
            n.instance = if lead == id { 0 } else { lead }
        }
    }
    let masters: Vec<Id> = {
        let mut v: Vec<Id> = c.all_nodes().iter().map(|n| n.instance).filter(|i| *i != 0).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    for m in masters {
        let all: Vec<Id> = c.all_nodes().iter().filter(|n| n.id == m || n.instance == m).map(|n| n.id).collect();
        let changed = |id: &Id| match (old.find(*id), c.find(*id)) {
            (Some(a), Some(b)) => !a.same_as(b),
            _ => false,
        };
        // (what is new becomes what there is)
        let from = all.iter().find(|i| changed(i)).copied().unwrap_or(m);
        let Some(like) = c.find(from).cloned() else { continue };
        for id in all.into_iter().filter(|i| *i != from) {
            if let Some(n) = c.find_mut(id) {
                n.become_as(&like)
            }
        }
    }
}
impl Project {
    pub fn comp(&self, id: Id) -> Option<&CompRef> {
        self.comps.get(&id)
    }
    pub fn comp_mut(&mut self, id: Id) -> Result<&mut Comp> {
        self.comps.get_mut(&id).map(Arc::make_mut).with_context(|| format!("no composition with id {id}"))
    }
    pub fn add_comp(&mut self, mut c: Comp) -> Id {
        if c.id == 0 {
            c.id = self.new_id()
        }
        let id = c.id;
        self.comps.insert(id, Arc::new(c));
        id
    }
    /// Clips and effects that use a composition: (timeline, clip).
    pub fn comp_users(&self, id: Id) -> Vec<(Id, Id)> {
        let uses = |c: &Clip| (c.kind == ClipKind::Comp && c.comp == id) || c.fx.iter().any(|f| f.comp == id) || c.transition_comps().any(|i| i == id);
        // (of timelines that are not read, only those whose clips use it at a glance are read for it)
        let may: Vec<Id> = self.sequences.unread_lights().filter(|(_, l)| l.clips.iter().any(|u| u.comps.contains(&id))).map(|(k, _)| *k).collect();
        let all = self.sequences.all_keys().filter(|k| self.sequences.is_read(k) || may.contains(k)).filter_map(|k| self.sequences.get(k));
        all.flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| uses(c)).map(|c| (s.id, c.id))).collect()
    }
}
/// The compositions of a clip and of its effects.
fn comps_of<'a>(p: &'a Project, c: &'a Clip) -> impl Iterator<Item = &'a Comp> {
    // (nearly no project has any)
    let fx: &[Effect] = if p.comps.is_empty() { &[] } else { &c.fx };
    let own = if p.comps.is_empty() { 0 } else { c.comp };
    let ends = c.transition_comps().filter(|_| !p.comps.is_empty());
    [own].into_iter().chain(fx.iter().map(|f| f.comp)).filter(|i| *i != 0).chain(ends).filter_map(|id| p.comps.get(&id)).map(|g| &**g)
}
/// Timelines a clip shows: its own, and those its compositions load.
pub fn timelines_of(p: &Project, c: &Clip) -> Vec<Id> {
    let mut v = vec![];
    if c.is_nested() {
        v.push(c.sequence)
    }
    comps_of(p, c).for_each(|g| v.extend(g.sources().1));
    v
}
/// The same of a clip of a timeline that is not read, of its text (`timelines::Glance`).
pub(crate) fn timelines_of_use(p: &Project, u: &crate::timelines::ClipUse) -> Vec<Id> {
    let mut v = vec![];
    if u.nests != 0 {
        v.push(u.nests)
    }
    u.comps.iter().filter_map(|i| p.comps.get(i)).for_each(|g| v.extend(g.sources().1));
    v
}
/// A timeline is one of them.
pub fn shows_timeline(p: &Project, c: &Clip, q: Id) -> bool {
    (c.is_nested() && c.sequence == q) || (!p.comps.is_empty() && comps_of(p, c).any(|g| g.sources().1.contains(&q)))
}
/// What each timeline shows of others, of those that show any; of one that is not read by what its text says.
pub fn shown_by_each(p: &Project) -> Vec<(Id, Vec<Id>)> {
    let of = p.sequences.seen_having(&["\"sequence\": ", "\"comp\": "]).map(|(id, s)| match s {
        Ok(s) => (id, s.tracks().flat_map(|t| &t.clips).flat_map(|c| timelines_of(p, c)).collect::<Vec<Id>>()),
        Err(l) => (id, l.clips.iter().flat_map(|u| timelines_of_use(p, u)).collect()),
    });
    of.filter(|x| !x.1.is_empty()).collect()
}
/// Which timelines show a timeline, with their names and the clips that do, in the order of the timelines; of one that is not read by what its text says.
pub fn showing(p: &Project, q: Id) -> Vec<(Id, String, Vec<Id>)> {
    let of = p.sequences.seen_having(&["\"sequence\": ", "\"comp\": "]).map(|(id, s)| match s {
        Ok(s) => (id, s.name.to_string(), s.tracks().flat_map(|t| &t.clips).filter(|c| shows_timeline(p, c, q)).map(|c| c.id).collect::<Vec<Id>>()),
        Err(l) => (id, l.glance.name.clone(), l.clips.iter().filter(|u| timelines_of_use(p, u).contains(&q)).map(|u| u.id).collect()),
    });
    of.filter(|x| !x.2.is_empty()).collect()
}
/// Media a clip shows, plays or can show: its own, those of its takes, the pictures of its transitions, those its compositions load.
pub fn media_of(p: &Project, c: &Clip) -> Vec<Id> {
    let mut v: Vec<Id> = c.all_media().chain(crate::transition::pictures(c)).collect();
    comps_of(p, c).for_each(|g| v.extend(g.sources().0));
    v
}
/// A clip uses nothing but its medium: no takes, transitions, grades, versions or second pictures of effects (what nearly every clip is).
pub(crate) fn uses_its_medium_alone(c: &Clip) -> bool {
    c.takes.is_empty() && c.head.is_none() && c.tail.is_none() && c.grade.is_none() && c.versions.is_empty() && !c.fx.iter().any(|f| crate::mattes::second(f).is_some())
}
/// How often every media item is used: by what clips show, also in their takes, transitions and compositions (a picture and the sound linked to it are
/// one use), by what was rendered from it, and by the picture that its sound was recorded for. What is not in it is unused.
pub fn use_counts(p: &Project) -> HashMap<Id, u32> {
    use crate::ids::{HashMap as Table, HashSet as Set};
    use std::collections::hash_map::Entry;
    // (of timelines that are not read, what their text says: `timelines::Glance`)
    // (each asked once whether it is read: one that is read meanwhile is counted one way or the other, never neither)
    let parts = p.sequences.parted();
    let read: Vec<&Sequence> = parts.read.iter().map(|(_, s)| &***s).collect();
    let unread: Vec<&crate::timelines::Light> = parts.unread_lights().map(|x| x.1).collect();
    let clips: usize = read.iter().flat_map(|q| q.tracks()).map(|t| t.clips.len()).sum::<usize>() + unread.iter().map(|l| l.clips.len()).sum::<usize>();
    let mut count: Table<Id, u32> = Table::with_capacity_and_hasher(p.media.len(), Default::default());
    // a picture and its sound are one use: what a link uses first, and what else (hardly any does)
    let mut first: Table<Id, Id> = Table::with_capacity_and_hasher(clips / 2 + 1, Default::default());
    let mut more: Set<(Id, Id)> = Default::default();
    let mut one = |link: Id, m: Id| {
        let new = link == 0
            || match first.entry(link) {
                Entry::Vacant(e) => {
                    e.insert(m);
                    true
                }
                Entry::Occupied(e) => *e.get() != m && more.insert((link, m)),
            };
        if new {
            *count.entry(m).or_default() += 1
        }
    };
    for c in read.iter().flat_map(|q| q.tracks()).flat_map(|t| t.clips.iter()) {
        if uses_its_medium_alone(c) && p.comps.is_empty() {
            if c.media != 0 {
                one(c.link, c.media)
            }
            continue;
        }
        c.all_media().chain(crate::transition::pictures(c)).for_each(|m| one(c.link, m));
        comps_of(p, c).for_each(|g| g.sources().0.into_iter().for_each(|m| one(c.link, m)));
    }
    for u in unread.iter().flat_map(|l| &l.clips) {
        if u.plain && p.comps.is_empty() {
            if u.media != 0 {
                one(u.link, u.media)
            }
            continue;
        }
        u.all.iter().for_each(|m| one(u.link, *m));
        u.comps.iter().filter_map(|i| p.comps.get(i)).for_each(|g| g.sources().0.into_iter().for_each(|m| one(u.link, m)));
    }
    let mut used: HashMap<Id, u32> = count.into_iter().collect();
    // a clip is not rendered from itself: the numbers of media fall on the way back
    for m in p.media.values().rev() {
        let (Some(n), Some(o)) = (used.get(&m.id).copied(), m.original.as_ref()) else { continue };
        media_of(p, o).into_iter().filter(|x| *x < m.id).for_each(|x| *used.entry(x).or_default() += n);
    }
    let with: Vec<(Id, u32)> = p.media.values().filter_map(|m| Some((m, *used.get(&m.id)?))).flat_map(|(m, n)| m.synced.iter().map(move |s| (s.media, n)).chain(m.mattes.iter().map(move |s| (s.media, n)))).collect();
    for (m, n) in with {
        *used.entry(m).or_default() += n;
    }
    used
}
/// A copy of a composition with ids of its own and references that follow.
pub fn fresh_comp(p: &mut Project, c: &Comp) -> Comp {
    fn ids(c: &Comp, p: &mut Project, map: &mut BTreeMap<Id, Id>) {
        for n in &c.nodes {
            map.insert(n.id, p.new_id());
            if let Some(g) = &n.inner {
                ids(g, p, map)
            }
        }
        for n in c.made.iter().flat_map(|m| m.iter()) {
            map.entry(n.id).or_insert_with(|| p.new_id());
        }
    }
    let mut map = BTreeMap::new();
    ids(c, p, &mut map);
    let mut c = renumbered(p, c, &map);
    // a node that does not come along is none of theirs, whatever has its number here
    let new: HashSet<Id> = map.values().copied().collect();
    fn alone(c: &mut Comp, new: &HashSet<Id>) {
        for n in &mut c.nodes {
            if !new.contains(&n.instance) {
                n.instance = 0
            }
            if let Some(g) = &mut n.inner {
                alone(Arc::make_mut(g), new)
            }
        }
    }
    alone(&mut c, &new);
    c
}
/// The same graph with the node ids of `map`; nodes that are not in it keep theirs. Outlines get new ids.
pub fn renumbered(p: &mut Project, c: &Comp, map: &BTreeMap<Id, Id>) -> Comp {
    let to = |id: Id| map.get(&id).copied().unwrap_or(id);
    let mut c = c.clone();
    for n in &mut c.nodes {
        n.id = to(n.id);
        n.inputs.iter_mut().for_each(|i| *i = to(*i));
        n.params.map_links(&|l| l.renumbered(&to));
        for s in &mut n.shapes {
            Arc::make_mut(s).id = p.new_id()
        }
        if let Some(g) = &n.inner {
            n.inner = Some(Arc::new(renumbered(p, g, map)))
        }
    }
    for n in &mut c.nodes {
        n.instance = if n.instance == 0 { 0 } else { to(n.instance) };
        for v in &mut n.versions {
            let v = Arc::make_mut(v);
            v.params.map_links(&|l| l.renumbered(&to));
            for s in &mut v.shapes {
                Arc::make_mut(s).id = p.new_id()
            }
        }
    }
    c.marks.iter_mut().for_each(|m| m.id = p.new_id());
    c.output = to(c.output);
    c.published.iter_mut().for_each(|x| x.node = to(x.node));
    // what it was made of by the same numbers; what is gone from it since has none to be told by, so it is not made again
    c.made = c.made.take().filter(|m| m.iter().all(|n| map.contains_key(&n.id))).map(|m| {
        let mut m = Vec::clone(&m);
        for n in &mut m {
            n.id = to(n.id);
            n.inputs.iter_mut().for_each(|i| *i = to(*i));
            n.params.map_links(&|l| l.renumbered(&to))
        }
        Arc::new(m)
    });
    c
}
