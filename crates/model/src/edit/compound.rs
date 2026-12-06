//! Compound nodes and layers of a grade. A compound node holds a graph: the nodes that stand `inside` it read 0 for what goes into it, and what comes out
//! of it is that of its `output`. Layers are compound nodes of the first graph that nothing reads, in `Grade::layers` from below. They work one after the
//! other: what goes into the graph of a layer is what comes out below it (or the source, where the layer takes that), and what comes out lies over what is
//! below by its blend, its opacity and its key, as at a layer mixer. Edits of wires work on one graph at a time (`part`, `put`); the renderer reads `flat`,
//! one graph without either.
use super::grade::{GraphOf, max_inputs, mutate_graph};
use crate::model::*;
use pn_base::*;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Graphs of a grade: the first one and seven layers.
pub const MAX_GRAPHS: usize = 8;
/// Compound nodes inside each other.
pub const MAX_DEPTH: usize = 8;

/// The node is a layer of the grade.
pub fn is_layer(g: &Grade, id: Id) -> bool {
    id != 0 && g.layers.contains(&id)
}
/// The layer works on the source, not on what is below it: a wire to 0 says so.
pub fn takes_source(layer: &Node) -> bool {
    !layer.inputs.is_empty()
}
/// A layer works on the source, or on what is below it.
pub fn set_source(g: &mut Grade, layer: Id, source: bool) -> Result<()> {
    ensure!(is_layer(g, layer), "source: node {layer} is no layer (a layer works on what is below it, or on the source)");
    let n = g.node_mut(layer).context("no such layer")?;
    n.inputs = if source { vec![0] } else { vec![] };
    Ok(())
}
/// What comes out of the graph of `at` (0: the first one, else a compound node or a layer).
pub fn output_of(g: &Grade, at: Id) -> Id {
    if at == 0 { g.output } else { g.node(at).map_or(0, |c| c.output) }
}
/// The nodes of one graph, with 0 for what goes into it and its output: a graph that every edit of wires knows.
pub fn part(g: &Grade, at: Id) -> Grade {
    let nodes = g.nodes.iter().filter(|n| n.inside == at && !is_layer(g, n.id)).cloned().collect();
    Grade { name: g.name.clone(), nodes, output: output_of(g, at), pipeline: g.pipeline.clone(), off: g.off, layers: vec![], hdr_beside: None }
}
/// Puts back a graph that `part` gave and an edit changed: its nodes where they were, new ones behind them, and what stood inside a node that is gone,
/// gone with it.
pub fn put(g: &mut Grade, at: Id, p: Grade) {
    let order: Vec<Id> = p.nodes.iter().map(|n| n.id).collect();
    let mut by: HashMap<Id, Node> = p
        .nodes
        .into_iter()
        .map(|mut n| {
            n.inside = at;
            (n.id, n)
        })
        .collect();
    let layers = g.layers.clone();
    let old = std::mem::take(&mut g.nodes);
    let (mut out, mut last) = (Vec::with_capacity(old.len() + by.len()), None);
    for n in old {
        if n.inside == at && !layers.contains(&n.id) {
            if let Some(x) = by.remove(&n.id) {
                out.push(x);
            }
            last = Some(out.len());
        } else {
            out.push(n)
        }
    }
    let fresh: Vec<Node> = order.iter().filter_map(|id| by.remove(id)).collect();
    let i = last.unwrap_or(out.len());
    out.splice(i..i, fresh);
    g.nodes = out;
    if at == 0 {
        g.output = p.output
    } else if let Some(c) = g.node_mut(at) {
        c.output = p.output
    }
    drop_orphans(g);
}
/// What stood inside a compound node that is gone goes too; a layer that is gone leaves the list.
fn drop_orphans(g: &mut Grade) {
    loop {
        let there: HashSet<Id> = g.nodes.iter().filter(|n| n.kind == NodeType::Compound).map(|n| n.id).collect();
        let before = g.nodes.len();
        g.nodes.retain(|n| n.inside == 0 || there.contains(&n.inside));
        if g.nodes.len() == before {
            g.layers.retain(|l| there.contains(l));
            return;
        }
    }
}
/// Where a node stands: the compound node or layer whose graph it is of (0: the first graph). None: no such node.
pub fn scope_of(g: &Grade, id: Id) -> Option<Id> {
    g.node(id).map(|n| n.inside)
}
/// How a graph is called in words.
pub fn graph_word(g: &Grade, at: Id) -> String {
    match at {
        0 => "the first graph".into(),
        l if is_layer(g, l) => format!("layer {l}"),
        c => format!("compound node {c}"),
    }
}
/// The one graph that the named nodes stand in (0: none named, `none` then).
pub fn scope_of_all(g: &Grade, nodes: &[Id], none: Id) -> Result<Id> {
    let mut at: Option<(Id, Id)> = None;
    for id in nodes.iter().copied().filter(|i| *i != 0) {
        ensure!(!is_layer(g, id), "node {id} is a layer: its nodes are in a graph of their own (graph: {id})");
        let Some(s) = scope_of(g, id) else { continue };
        match at {
            Some((a, n)) if a != s => {
                bail!("node {n} stands in {} and node {id} in {}: these are nodes of one graph", graph_word(g, a), graph_word(g, s))
            }
            _ => at = Some((s, id)),
        }
    }
    Ok(at.map_or(none, |a| a.0))
}
/// Runs an edit of wires on one graph of the grade of `owner`: that of the nodes that are named, or `of` (a compound node or a layer) where none is.
pub fn in_graph<R>(p: &mut Project, seq: Id, owner: Id, of: GraphOf, named: &[Id], f: impl FnOnce(&mut Grade) -> Result<R>) -> Result<R> {
    mutate_graph(p, seq, owner, of, |g| {
        let none = match of {
            GraphOf::In(c) => {
                ensure!(
                    c == 0 || g.node(c).is_some_and(|n| n.kind == NodeType::Compound),
                    "no compound node or layer with id {c} in this grade"
                );
                c
            }
            // (the graph that holds it: what is added before the first node of a compound node, copies at a place)
            GraphOf::Node(n) => scope_of(g, n).filter(|_| !is_layer(g, n)).unwrap_or(0),
            GraphOf::After => 0,
        };
        let at = scope_of_all(g, named, none)?;
        if let (GraphOf::In(c), Some(n)) = (of, named.iter().find(|n| **n != 0)) {
            ensure!(at == c, "node {n} stands in {}, and graph says {}: nodes of one graph", graph_word(g, at), graph_word(g, c));
        }
        let mut x = part(g, at);
        let r = f(&mut x)?;
        put(g, at, x);
        Ok(r)
    })
}

// ------------------------------------------------------------------ the graph that is rendered
/// A picture of these lies over another one where its key is. Other nodes hand on what they have.
fn keyed(n: &Node) -> bool {
    n.enabled && (!matches!(n.kind, NodeType::Corrector | NodeType::Transform) || has_key(n))
}
fn of_key(id: &str) -> bool {
    ["qual_", "key_", "matte"].iter().any(|k| id.starts_with(k))
}
fn has_key(n: &Node) -> bool {
    n.key_in != 0 || !n.windows.is_empty() || n.params.iter().any(|v| of_key(&v.id) && (v.keys.is_some() || !n.params.is_default(&v.id)))
}
/// Ids of nodes that are in no grade, only in the graph that is rendered (those of a project never come so far).
const WHOLE: Id = 1 << 61;
const HELD: Id = 1 << 62;
/// A node of the graph that is rendered which is in no grade: what another one does, or its key, by itself.
pub fn is_made(id: Id) -> bool {
    id >= WHOLE
}
/// The last node of a layer as it lies over what is below: all of what it does, and its key beside it. (As a node it is what it does where its key is: laid over
/// another picture by that key again, a soft edge would count twice.)
fn laid(n: &Node, x: &Node) -> [Node; 2] {
    let mut whole = Node { id: n.id | WHOLE, key_in: 0, windows: vec![], strokes: vec![], ..x.clone() };
    let of: Vec<_> = whole.params.iter().map(|v| v.id.to_string()).filter(|id| of_key(id)).collect();
    of.iter().for_each(|id| whole.params.reset(id));
    let held = Node { id: n.id | HELD, inputs: vec![whole.id], key_in: n.id, ..Default::default() };
    [whole, held]
}
/// What stands where, of the graph that is rendered.
struct Places<'a> {
    by: HashMap<Id, &'a Node>,
    /// What goes into the graph of a layer.
    into: HashMap<Id, Id>,
    /// What a layer lies over.
    under: HashMap<Id, Id>,
    /// Layers that lie over it as a layer mixer does, with what of their graph: (layer, its last node).
    over: Vec<(Id, Id)>,
    /// What comes out of all.
    out: Id,
}
impl<'a> Places<'a> {
    fn of(g: &'a Grade) -> Self {
        let by = g.nodes.iter().map(|n| (n.id, n)).collect();
        let mut w = Places { by, into: HashMap::new(), under: HashMap::new(), over: vec![], out: 0 };
        w.out = w.reads(g.output, 0, 0);
        for l in &g.layers {
            let Some(n) = w.by.get(l).copied() else { continue };
            w.into.insert(*l, if takes_source(n) { 0 } else { w.out });
            w.under.insert(*l, w.out);
            if !n.enabled {
                continue;
            }
            let top = w.reads(n.output, *l, 0);
            // (all of it covers what is below: it is what comes out. One node with a key that goes on from there is its own layer)
            let plain = n.params.iter().all(|v| v.keys.is_none() && n.params.is_default(&v.id));
            let last = w.by.get(&top);
            let goes_on = || last.is_some_and(|x| w.reads(x.inputs.first().copied().unwrap_or(0), x.inside, 0) == w.out);
            if plain && (top == w.out || last.is_none_or(|x| !keyed(x)) || goes_on()) {
                w.out = top
            } else {
                w.over.push((*l, top));
                w.out = *l
            }
        }
        w
    }
    /// What is read where `id` is read in the graph of `at`: a compound node is what comes out of it (when it is off, what goes into it), 0 what goes into
    /// the graph.
    fn reads(&self, id: Id, at: Id, depth: usize) -> Id {
        if depth > 4 * MAX_DEPTH + 8 {
            return 0;
        }
        if id == 0 {
            return match (self.into.get(&at), self.by.get(&at)) {
                (Some(i), _) => *i,
                (_, Some(c)) => self.reads(c.inputs.first().copied().unwrap_or(0), c.inside, depth + 1),
                _ => 0,
            };
        }
        match self.by.get(&id) {
            Some(n) if n.kind == NodeType::Compound && n.enabled => self.reads(n.output, n.id, depth + 1),
            // (what is below a layer that is off)
            Some(n) if n.kind == NodeType::Compound && self.under.contains_key(&id) => self.under[&id],
            Some(n) if n.kind == NodeType::Compound => self.reads(n.inputs.first().copied().unwrap_or(0), n.inside, depth + 1),
            Some(_) => id,
            None => 0,
        }
    }
}
/// What is seen of a node: of a compound node or a layer what comes out of its graph (off: what goes in), of another node itself.
pub fn comes_out(g: &Grade, id: Id) -> Id {
    if g.is_flat() {
        return id;
    }
    Places::of(g).reads(id, scope_of(g, id).unwrap_or(0), 0)
}
/// The grade as one graph: what reads a compound node reads what comes out of it, its nodes read what goes into it; every layer that is on is a layer
/// mixer (of its id) over what is below it. A grade without either is itself.
pub fn flat(g: &Grade) -> Cow<'_, Grade> {
    if g.is_flat() {
        return Cow::Borrowed(g);
    }
    let w = Places::of(g);
    let mut nodes: Vec<Node> = g
        .nodes
        .iter()
        .filter(|n| n.kind != NodeType::Compound)
        .map(|n| {
            let mut x = n.clone();
            // (a node without a wire reads what goes into its graph)
            if x.inputs.is_empty() && n.inside != 0 && max_inputs(n.kind) > 0 {
                x.inputs.push(0)
            }
            x.inputs.iter_mut().for_each(|i| *i = w.reads(*i, n.inside, 0));
            if x.key_in != 0 {
                x.key_in = w.reads(x.key_in, n.inside, 0);
            }
            (x.inside, x.output) = (0, 0);
            x
        })
        .collect();
    for (l, top) in w.over.iter().filter_map(|(l, top)| Some((w.by.get(l)?, *top))) {
        let last = w.by.get(&top).filter(|n| n.enabled && matches!(n.kind, NodeType::Corrector | NodeType::Fx) && has_key(n));
        let over = match last.and_then(|n| Some((n, nodes.iter().find(|x| x.id == n.id)?))) {
            Some((n, x)) => {
                let two = laid(n, x);
                let id = two[1].id;
                nodes.extend(two);
                id
            }
            None => top,
        };
        nodes.push(Node {
            id: l.id,
            kind: NodeType::Layer,
            label: l.label.clone(),
            inputs: vec![w.under[&l.id], over],
            params: l.params.clone(),
            pos: l.pos,
            ..Default::default()
        });
    }
    Cow::Owned(Grade { name: g.name.clone(), nodes, output: w.out, pipeline: g.pipeline.clone(), off: g.off, layers: vec![], hdr_beside: None })
}
/// The nodes that are on: themselves, and the compound nodes and layers that they stand in.
pub fn on(g: &Grade) -> impl Iterator<Item = &Node> {
    g.nodes.iter().filter(move |n| n.enabled && within(g, n).all(|c| c.enabled))
}
fn within<'a>(g: &'a Grade, n: &Node) -> impl Iterator<Item = &'a Node> + use<'a> {
    let of = move |id: Id| g.node(id).filter(|_| id != 0);
    std::iter::successors(of(n.inside), move |c| of(c.inside)).take(MAX_DEPTH + 1)
}
/// The grade that ends at a node: what comes out of it, with nothing over it.
pub fn ending(g: &Grade, node: Id) -> Grade {
    if g.is_flat() {
        return Grade { output: node, ..g.clone() };
    }
    Grade { output: comes_out(g, node), ..flat(g).into_owned() }
}

// ------------------------------------------------------------------ compound nodes
/// What becomes of nodes that are made one compound node.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub node: Id,
    /// What it reads, and the node of its graph that comes out of it.
    pub input: Id,
    pub output: Id,
}
/// Makes nodes of one graph a compound node, in the place of the one of them that is read: what read that reads the compound node, what they read
/// from outside is what goes into it. They read one picture from outside and give one; keys do not cross its edge.
pub fn make_compound(p: &mut Project, seq: Id, owner: Id, nodes: &[Id], label: &str) -> Result<Made> {
    ensure!(!nodes.is_empty(), "no nodes to make a compound node of: name them with nodes");
    let id = p.new_id();
    mutate_graph(p, seq, owner, GraphOf::Node(nodes[0]), |g| {
        for n in nodes {
            ensure!(*n != 0 && g.node(*n).is_some(), "no node with id {n} in this grade");
        }
        let at = scope_of_all(g, nodes, 0)?;
        let set: HashSet<Id> = nodes.iter().copied().collect();
        let depth = std::iter::successors(Some(at), |c| g.node(*c).map(|n| n.inside).filter(|i| *i != 0)).filter(|c| *c != 0).count();
        ensure!(depth < MAX_DEPTH, "compound nodes stand at most {MAX_DEPTH} deep inside each other: this one would be deeper");
        let inside = |id: &Id| set.contains(id);
        let mut from: Vec<Id> = vec![];
        for n in g.nodes.iter().filter(|n| inside(&n.id)) {
            for i in n.inputs.iter().filter(|i| !inside(i)) {
                if !from.contains(i) {
                    from.push(*i)
                }
            }
            ensure!(
                n.key_in == 0 || inside(&n.key_in),
                "node {} takes its key from node {}, which stays outside: take that in too, or take the key away",
                n.id,
                n.key_in
            );
        }
        let said = |v: &[Id]| {
            v.iter().map(|i| if *i == 0 { "the source".to_string() } else { format!("node {i}") }).collect::<Vec<_>>().join(" and ")
        };
        ensure!(from.len() <= 1, "the nodes read {}: a compound node reads one picture", said(&from));
        let mut out: Vec<Id> = vec![];
        let scope = output_of(g, at);
        for n in g.nodes.iter().filter(|n| n.inside == at && !inside(&n.id) && !is_layer(g, n.id)) {
            ensure!(!inside(&n.key_in), "node {} takes its key from node {}: take that out, or the key away", n.id, n.key_in);
            for i in n.inputs.iter().filter(|i| inside(i)) {
                if !out.contains(i) {
                    out.push(*i)
                }
            }
        }
        if inside(&scope) && !out.contains(&scope) {
            out.push(scope)
        }
        ensure!(out.len() <= 1, "{} are read outside: a compound node gives one picture", said(&out));
        let exit = match out.first() {
            Some(x) => *x,
            None => {
                // read by nothing: the one that none of them reads
                let read: HashSet<Id> =
                    g.nodes.iter().filter(|n| inside(&n.id)).flat_map(|n| n.inputs.iter().chain([&n.key_in]).copied()).collect();
                let ends: Vec<Id> = nodes.iter().copied().filter(|n| !read.contains(n)).collect();
                ensure!(
                    ends.len() == 1,
                    "nothing outside reads these nodes and they end in {}: a compound node gives one picture",
                    said(&ends)
                );
                ends[0]
            }
        };
        let input = from.first().copied().unwrap_or(0);
        let ends = g.nodes.iter().filter(|n| inside(&n.id)).map(|n| n.pos);
        let k = nodes.len() as f32;
        let pos = ends.fold([0.0f32; 2], |a, b| [a[0] + b[0] / k, a[1] + b[1] / k]);
        let place = g.nodes.iter().position(|n| n.id == exit).unwrap_or(g.nodes.len());
        for n in g.nodes.iter_mut() {
            if inside(&n.id) {
                n.inputs.iter_mut().filter(|i| **i == input && !set.contains(i)).for_each(|i| *i = 0);
                n.inside = id;
            } else if n.inside == at {
                n.inputs.iter_mut().filter(|i| **i == exit).for_each(|i| *i = id);
            }
        }
        if at == 0 {
            if g.output == exit {
                g.output = id
            }
        } else if let Some(c) = g.node_mut(at).filter(|c| c.output == exit) {
            c.output = id
        }
        let node = Node {
            id,
            kind: NodeType::Compound,
            label: label.into(),
            pos: [pos[0].round(), pos[1].round()],
            inputs: vec![input],
            output: exit,
            inside: at,
            ..Default::default()
        };
        g.nodes.insert(place, node);
        Ok(Made { node: id, input, output: exit })
    })
}
/// The nodes of a compound node stand where it stood: what read it reads what came out of it, what they read of what went in reads that. Returns them.
pub fn decompose(p: &mut Project, seq: Id, owner: Id, node: Id) -> Result<Vec<Id>> {
    mutate_graph(p, seq, owner, GraphOf::Node(node), |g| {
        let c = g.node(node).filter(|_| node != 0).with_context(|| format!("no node with id {node} in this grade"))?.clone();
        ensure!(c.kind == NodeType::Compound, "node {node} is no compound node");
        ensure!(!is_layer(g, node), "node {node} is a layer: remove it, or move its nodes into the first graph");
        ensure!(c.enabled, "compound node {node} is off: switch it on first, or remove it");
        let input = c.inputs.first().copied().unwrap_or(0);
        let exit = if c.output == 0 { input } else { c.output };
        let mut ids = vec![];
        for n in g.nodes.iter_mut() {
            if n.inside == node {
                n.inputs.iter_mut().filter(|i| **i == 0).for_each(|i| *i = input);
                n.inside = c.inside;
                ids.push(n.id);
            } else if n.inside == c.inside {
                n.inputs.iter_mut().filter(|i| **i == node).for_each(|i| *i = exit);
                if n.key_in == node {
                    n.key_in = exit
                }
            }
        }
        if c.inside == 0 {
            if g.output == node {
                g.output = exit
            }
        } else if let Some(x) = g.node_mut(c.inside).filter(|x| x.output == node) {
            x.output = exit
        }
        g.nodes.retain(|n| n.id != node);
        Ok(ids)
    })
}

// ------------------------------------------------------------------ layers
/// A new layer on top (or at `index`, 2 being the one right over the first graph) with one corrector. It goes on from what is below it: as long as it does
/// nothing the picture stays. Returns it and its corrector.
pub fn add_layer(p: &mut Project, seq: Id, owner: Id, of: GraphOf, index: Option<usize>) -> Result<(Id, Id)> {
    let (id, first) = (p.new_id(), p.new_id());
    mutate_graph(p, seq, owner, of, |g| {
        ensure!(
            g.layers.len() + 1 < MAX_GRAPHS,
            "a grade has at most {MAX_GRAPHS} graphs, the first one and {} layers: this one has them",
            MAX_GRAPHS - 1
        );
        let at = place(index, g.layers.len())?;
        let pos = g.nodes.iter().map(|n| n.pos[1]).fold(0.0f32, f32::max) + 110.0;
        g.nodes.push(Node { id, kind: NodeType::Compound, inputs: vec![], output: first, pos: [0.0, pos], ..Default::default() });
        g.nodes.push(Node { id: first, inside: id, ..Default::default() });
        g.layers.insert(at, id);
        Ok((id, first))
    })
}
/// Where in the list a layer goes: index 2 is right over the first graph.
fn place(index: Option<usize>, last: usize) -> Result<usize> {
    let Some(i) = index else { return Ok(last) };
    let most = last + 2;
    ensure!(i >= 2 && i <= most, "index {i}: the first graph stays below the layers, which are 2 to {most}");
    Ok(i - 2)
}
/// A layer goes to another place in the list: what is over what changes.
pub fn move_layer(p: &mut Project, seq: Id, owner: Id, layer: Id, index: usize) -> Result<()> {
    mutate_graph(p, seq, owner, GraphOf::Node(layer), |g| {
        let from = g.layers.iter().position(|l| *l == layer).with_context(|| format!("node {layer} is no layer of this grade"))?;
        let to = place(Some(index), g.layers.len() - 1)?;
        let l = g.layers.remove(from);
        g.layers.insert(to, l);
        Ok(())
    })
}

// ------------------------------------------------------------------ what holds
/// The compound nodes that `id` stands inside, from the nearest one out; None: more than `MAX_DEPTH`, a circle, or one that is not there.
fn around(by: &HashMap<Id, &Node>, id: Id) -> Option<Vec<Id>> {
    let mut out = vec![];
    let mut at = by.get(&id)?.inside;
    while at != 0 {
        let c = by.get(&at).filter(|c| c.kind == NodeType::Compound && c.id != id && !out.contains(&c.id))?;
        out.push(at);
        if out.len() > MAX_DEPTH {
            return None;
        }
        at = c.inside;
    }
    Some(out)
}
/// What is wrong with the compound nodes and layers of a grade.
pub(crate) fn errors(g: &Grade) -> Vec<String> {
    let mut out = vec![];
    if g.layers.is_empty() && g.nodes.iter().all(|n| n.inside == 0 && n.output == 0 && n.kind != NodeType::Compound) {
        return out;
    }
    let by: HashMap<Id, &Node> = g.nodes.iter().map(|n| (n.id, n)).collect();
    let of = |id: Id| by.get(&id).map(|n| n.inside);
    for n in &g.nodes {
        if around(&by, n.id).is_none() {
            out.push(format!("node {} stands inside {}, which is no compound node, or more than {MAX_DEPTH} deep", n.id, n.inside));
        }
        for i in n.inputs.iter().chain([&n.key_in]).filter(|i| **i != 0) {
            if of(*i) != Some(n.inside) || is_layer(g, *i) {
                out.push(format!("node {} reads node {i}, which is of another graph", n.id));
            }
        }
        match n.kind {
            NodeType::Compound => {
                if n.output != 0 && of(n.output) != Some(n.id) {
                    out.push(format!("compound node {} gives node {}, which is not inside it", n.id, n.output));
                }
                let set = n.params.iter().any(|v| v.keys.is_some() || !n.params.is_default(&v.id));
                if set && !is_layer(g, n.id) {
                    out.push(format!("compound node {} has a blend or an opacity: those are of layers", n.id));
                }
            }
            _ if n.output != 0 => out.push(format!("node {} is no compound node and says what comes out of it", n.id)),
            _ => {}
        }
    }
    if g.output != 0 && (of(g.output) != Some(0) || is_layer(g, g.output)) {
        out.push(format!("the output of the grade is node {}, which is of another graph", g.output));
    }
    let mut seen = HashSet::new();
    for l in &g.layers {
        if !by.get(l).is_some_and(|n| n.kind == NodeType::Compound && n.inside == 0) || !seen.insert(*l) {
            out.push(format!("layer {l} is no compound node of the first graph, or there twice"));
        }
    }
    for l in g.layers.iter().filter_map(|l| by.get(l)).filter(|l| l.inputs.iter().any(|i| *i != 0)) {
        out.push(format!("layer {} reads node {}: a layer works on what is below it, or on the source", l.id, l.inputs[0]));
    }
    if g.layers.len() >= MAX_GRAPHS {
        out.push(format!("{} layers: a grade has at most {MAX_GRAPHS} graphs", g.layers.len()));
    }
    out
}
/// A grade of a damaged file as far as it holds: what stands inside nothing stands in the first graph, wires to another graph are cut, layers that are
/// none leave the list. What was done, in words.
pub(crate) fn mend(g: &mut Grade) -> Vec<String> {
    if errors(g).is_empty() {
        return vec![];
    }
    let mut said = vec![];
    let lost: Vec<Id> = {
        let by: HashMap<Id, &Node> = g.nodes.iter().map(|n| (n.id, n)).collect();
        g.nodes.iter().filter(|n| around(&by, n.id).is_none()).map(|n| n.id).collect()
    };
    for n in g.nodes.iter_mut().filter(|n| lost.contains(&n.id)) {
        said.push(format!("node {} stood inside {}, which is no compound node: it stands in the first graph", n.id, n.inside));
        n.inside = 0;
    }
    let mut seen = HashSet::new();
    let layers: Vec<Id> = g
        .layers
        .iter()
        .copied()
        .filter(|l| g.node(*l).is_some_and(|n| n.kind == NodeType::Compound && n.inside == 0) && seen.insert(*l))
        .take(MAX_GRAPHS - 1)
        .collect();
    if layers != g.layers {
        said.push(format!("layers {:?} are left: the others were none, or too many", layers));
        g.layers = layers;
    }
    let of: HashMap<Id, Id> = g.nodes.iter().map(|n| (n.id, n.inside)).collect();
    let layers = g.layers.clone();
    let other = |i: Id, at: Id| i != 0 && (of.get(&i) != Some(&at) || layers.contains(&i));
    for n in &mut g.nodes {
        let at = n.inside;
        for i in n.inputs.iter_mut().chain([&mut n.key_in]).filter(|i| other(**i, at)) {
            said.push(format!("node {} read node {i} of another graph: that wire is cut", n.id));
            *i = 0;
        }
        if n.output != 0 && (n.kind != NodeType::Compound || of.get(&n.output) != Some(&n.id)) {
            said.push(format!("node {} gave node {}, which is not inside it: what goes in comes out", n.id, n.output));
            n.output = 0;
        }
        if layers.contains(&n.id) && n.inputs.iter().any(|i| *i != 0) {
            said.push(format!("layer {} read node {}: it works on what is below it", n.id, n.inputs[0]));
            n.inputs.clear();
        }
        let set = n.params.iter().any(|v| v.keys.is_some() || !n.params.is_default(&v.id));
        if n.kind == NodeType::Compound && set && !layers.contains(&n.id) {
            said.push(format!("compound node {} had a blend or an opacity, which are of layers: taken away", n.id));
            n.params = Default::default();
        }
    }
    if other(g.output, 0) {
        said.push(format!("the output of the grade was node {}, of another graph: it is the source", g.output));
        g.output = 0;
    }
    said
}

/// Nodes with what stands inside those of them that are compound nodes, as far as it goes; a layer is refused.
pub fn with_insides(g: &Grade, ids: &[Id]) -> Result<Vec<Id>> {
    let mut out: Vec<Id> = vec![];
    let mut todo: Vec<Id> = ids.to_vec();
    while let Some(i) = todo.pop() {
        ensure!(!is_layer(g, i), "node {i} is a layer: copy the nodes of its graph");
        if out.contains(&i) {
            continue;
        }
        out.push(i);
        todo.extend(g.nodes.iter().filter(|n| i != 0 && n.inside == i).map(|n| n.id));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(id: Id, inside: Id, inputs: &[Id]) -> Node {
        Node { id, inside, inputs: inputs.to_vec(), ..Default::default() }
    }
    fn c(id: Id, inside: Id, input: Id, output: Id) -> Node {
        Node { kind: NodeType::Compound, output, ..n(id, inside, &[input]) }
    }
    #[test]
    fn what_does_not_hold_is_said_and_mended() {
        let good = Grade {
            nodes: vec![n(1, 0, &[0]), c(2, 0, 1, 3), n(3, 2, &[0]), c(4, 0, 0, 5), n(5, 4, &[0])],
            output: 2,
            layers: vec![4],
            ..Default::default()
        };
        assert_eq!(errors(&good), Vec::<String>::new());
        let wrong: [(&str, Box<dyn Fn(&mut Grade)>); 9] = [
            ("works on what is below it", Box::new(|g| g.nodes[3].inputs = vec![1])),
            ("which is no compound node", Box::new(|g| g.nodes[2].inside = 1)),
            ("of another graph", Box::new(|g| g.nodes[2].inputs = vec![1])),
            ("of another graph", Box::new(|g| g.nodes[0].inputs = vec![4])),
            ("not inside it", Box::new(|g| g.nodes[1].output = 1)),
            ("says what comes out", Box::new(|g| g.nodes[0].output = 3)),
            ("those are of layers", Box::new(|g| g.nodes[1].params.set_f(crate::schemas::layer(), "opacity", 0.5).unwrap())),
            ("output of the grade", Box::new(|g| g.output = 3)),
            ("no compound node of the first graph", Box::new(|g| g.layers.push(1))),
        ];
        for (said, f) in wrong {
            let mut g = good.clone();
            f(&mut g);
            assert!(errors(&g).iter().any(|e| e.contains(said)), "{said}: {:?}", errors(&g));
            assert!(!mend(&mut g).is_empty());
            assert_eq!(errors(&g), Vec::<String>::new(), "{said}: mended");
        }
        // inside each other in a circle
        let mut g = good.clone();
        (g.nodes[1].inside, g.nodes[3].inside) = (4, 2);
        assert!(!errors(&g).is_empty());
        mend(&mut g);
        assert_eq!(errors(&g), Vec::<String>::new());
    }
}
