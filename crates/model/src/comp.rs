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
}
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
    pub node: Id,
    pub param: String,
}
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
}
pub type CompRef = Arc<Comp>;

impl Comp {
    /// Time of a template at `u` in a clip of length `dur`, and how fast it runs there: its beginning and its end stay as they are, the middle
    /// is stretched. A clip with no room for both shows them cut, in proportion.
    pub fn fitted(&self, u: Time, dur: Time) -> (Time, f64) {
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
                "media" if n.media != 0 => media.insert(n.media),
                "timeline" if n.sequence != 0 => seqs.insert(n.sequence),
                _ => false,
            };
        });
        // what it would show again
        for n in self.made.iter().flat_map(|m| m.iter()) {
            match n.kind.as_str() {
                "media" if n.media != 0 => drop(media.insert(n.media)),
                "timeline" if n.sequence != 0 => drop(seqs.insert(n.sequence)),
                _ => {}
            }
        }
        (media, seqs)
    }
    /// The published parameters as a schema. Its entries stand for the parameters inside; there is one per layout and process.
    pub fn published_schema(&self) -> &'static ParamSchema {
        use std::sync::{Mutex, OnceLock};
        type Key = Vec<(String, String, String, [u32; 4])>;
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
            key.push((x.id.clone(), x.name.clone(), format!("{}.{}", s.id, d.id), d.def.map(f32::to_bits)));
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
            key.iter_mut().zip(&defs).for_each(|(k, d)| k.3 = d.def.map(f32::to_bits));
            if let Some(s) = known.get(&key) {
                return s;
            }
        }
        let keep = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
        for (d, k) in defs.iter_mut().zip(&key) {
            let name = keep(if k.1.is_empty() { d.en } else { &k.1 });
            (d.id, d.group) = (keep(&k.0), "published");
            if !k.1.is_empty() {
                (d.en, d.zh) = (name, name)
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
    }
    fn graph(c: &Comp, who: &str, out: &mut Vec<String>) {
        let mask = |id: Id| c.node(id).is_some_and(|n| n.out() == PortType::Mask);
        for n in &c.nodes {
            for (i, id) in n.inputs.iter().enumerate().filter(|x| *x.1 != 0) {
                if c.node(*id).is_none() {
                    out.push(format!("{who}: node {} is connected to a missing node", n.id));
                }
                let Some(k) = n.info() else { continue };
                match k.port(i) {
                    None => out.push(format!("{who}: node {} has too many inputs", n.id)),
                    Some(p) if p.ty == PortType::Image && mask(*id) => {
                        out.push(format!("{who}: node {} gets a mask where it needs an image", n.id))
                    }
                    _ => {}
                }
            }
            if let Some(g) = &n.inner {
                graph(g, who, out)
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
    graph(c, &who, &mut out);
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
        let ids: HashSet<Id> = c.nodes.iter().map(|n| n.id).collect();
        let masks: HashSet<Id> = c.nodes.iter().filter(|n| n.out() == PortType::Mask).map(|n| n.id).collect();
        for n in &mut c.nodes {
            let k = n.info();
            for (i, id) in n.inputs.iter_mut().enumerate() {
                let fits = k.is_none_or(|k| k.port(i).is_some_and(|p| p.ty == PortType::Mask || !masks.contains(id)));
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
        let uses = |c: &Clip| (c.kind == ClipKind::Comp && c.comp == id) || c.fx.iter().any(|f| f.comp == id);
        self.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| uses(c)).map(|c| (s.id, c.id))).collect()
    }
}
/// The compositions of a clip and of its effects.
fn comps_of<'a>(p: &'a Project, c: &'a Clip) -> impl Iterator<Item = &'a Comp> {
    // (nearly no project has any)
    let fx: &[Effect] = if p.comps.is_empty() { &[] } else { &c.fx };
    let own = if p.comps.is_empty() { 0 } else { c.comp };
    [own].into_iter().chain(fx.iter().map(|f| f.comp)).filter(|i| *i != 0).filter_map(|id| p.comps.get(&id)).map(|g| &**g)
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
/// A timeline is one of them.
pub fn shows_timeline(p: &Project, c: &Clip, q: Id) -> bool {
    (c.is_nested() && c.sequence == q) || (!p.comps.is_empty() && comps_of(p, c).any(|g| g.sources().1.contains(&q)))
}
/// Media a clip shows, plays or can show: its own, those of its takes, the pictures of its transitions, those its compositions load.
pub fn media_of(p: &Project, c: &Clip) -> Vec<Id> {
    let mut v: Vec<Id> = c.all_media().chain(crate::transition::pictures(c)).collect();
    comps_of(p, c).for_each(|g| v.extend(g.sources().0));
    v
}
/// How often every media item is used: by what clips show, also in their takes, transitions and compositions (a picture and the sound linked to it are
/// one use), by what was rendered from it, and by the picture that its sound was recorded for. What is not in it is unused.
pub fn use_counts(p: &Project) -> HashMap<Id, u32> {
    let mut used: HashMap<Id, u32> = HashMap::with_capacity(p.media.len());
    // sorted lists instead of sets: one entry per clip
    let (mut alone, mut linked): (Vec<Id>, Vec<(Id, Id)>) = (vec![], vec![]);
    for c in p.sequences.values().flat_map(|q| q.tracks()).flat_map(|t| t.clips.iter()) {
        let mut one = |m: Id| if c.link == 0 { alone.push(m) } else { linked.push((c.link, m)) };
        // (what nearly every clip is)
        if c.takes.is_empty() && c.head.is_none() && c.tail.is_none() && p.comps.is_empty() {
            if c.media != 0 {
                one(c.media)
            }
            continue;
        }
        c.all_media().chain(crate::transition::pictures(c)).for_each(&mut one);
        comps_of(p, c).for_each(|g| g.sources().0.into_iter().for_each(&mut one));
    }
    // (links ascend along every track: runs, which are merged)
    linked.sort();
    linked.dedup();
    alone.extend(linked.into_iter().map(|x| x.1));
    alone.sort_unstable();
    for m in alone.chunk_by(|a, b| a == b) {
        used.insert(m[0], m.len() as u32);
    }
    // a clip is not rendered from itself: the numbers of media fall on the way back
    for m in p.media.values().rev() {
        let (Some(n), Some(o)) = (used.get(&m.id).copied(), m.original.as_ref()) else { continue };
        media_of(p, o).into_iter().filter(|x| *x < m.id).for_each(|x| *used.entry(x).or_default() += n);
    }
    let with: Vec<(Id, u32)> = p.media.values().filter_map(|m| Some((m, *used.get(&m.id)?))).flat_map(|(m, n)| m.synced.iter().map(move |s| (s.media, n))).collect();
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
    renumbered(p, c, &map)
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
