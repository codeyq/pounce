//! Edits of compositions: functions from one sound project to another; on `Err` nothing has changed.
use super::nest::{into, unused_name};
use super::source::{check_nesting, nested_below};
use super::transaction::{Tr, all_or_nothing, tx};
use super::whole::{self, Spot};
use crate::comp::*;
use crate::comp_kinds::{self, MAX_PORTS, PortType, flags};
use crate::model::*;
use crate::schemas;
use crate::{links, params::ParamSet};
use pn_base::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Distance of nodes in the graph view.
const GRID: [f32; 2] = [160.0, 110.0];

/// Runs `f` on a copy of a composition and publishes it when it is sound.
pub fn mutate_comp<R>(p: &mut Project, id: Id, f: impl FnOnce(&mut Project, &mut Comp) -> Result<R>) -> Result<R> {
    let next = p.next_id;
    let mut c = Comp::clone(p.comp(id).with_context(|| format!("no composition with id {id}"))?);
    let r = (|| {
        let r = f(p, &mut c)?;
        if let Some(e) = comp_errors(&c, p.next_id).first() {
            bail!("{e}")
        }
        Ok(r)
    })();
    let r = r.inspect_err(|_| p.next_id = next)?;
    let old = p.comps.insert(id, Arc::new(c));
    let check = || -> Result<()> {
        if let Some(c) = links::circles(p).first() {
            bail!("{c}")
        }
        for (seq, clip) in p.comp_users(id) {
            for t in p.comps[&id].sources().1 {
                let name = p.seq(seq).and_then(|s| s.clip(clip)).map_or(String::new(), |c| c.name.clone());
                ensure!(!super::nests(p, t, seq), "the composition of '{name}' cannot show the timeline it is in");
                ensure!(nested_below(p, seq) <= MAX_NESTING, "timelines can lie inside each other {MAX_NESTING} deep at most");
            }
        }
        Ok(())
    };
    if let Err(e) = check() {
        if let Some(o) = old {
            p.comps.insert(id, o);
        }
        p.next_id = next;
        return Err(e);
    }
    Ok(r)
}
fn graph_for(c: &mut Comp, group: Id) -> Result<&mut Comp> {
    c.graph_mut(group).with_context(|| format!("there is no group {group}"))
}
/// The group a node is in (0: none).
fn group_of(c: &Comp, node: Id) -> Result<Id> {
    Ok(c.path_to(node).with_context(|| format!("there is no node {node} in composition {}", c.id))?.last().copied().unwrap_or(0))
}
fn check_kind(kind: &str) -> Result<comp_kinds::Kind> {
    if let Some(s) = kind.strip_prefix("fx.").and_then(schemas::video_fx) {
        ensure!(
            s.flags & schemas::fx_flags::TEMPORAL == 0,
            "{} looks at other frames, which nodes cannot: use it as an effect of the clip",
            s.en
        );
    }
    comp_kinds::kind(kind).with_context(|| format!("there is no kind of node '{kind}': see comp(op=kinds)"))
}
/// An empty composition.
pub fn new_comp(p: &mut Project, name: &str) -> Id {
    let name = if name.is_empty() { unused_comp_name(p, "Composition") } else { name.to_string() };
    p.add_comp(Comp { name, ..Default::default() })
}
fn unused_comp_name(p: &Project, base: &str) -> String {
    (1..).map(|n| format!("{base} {n}")).find(|n| p.comps.values().all(|c| c.name != *n)).unwrap_or_default()
}
/// What a new node is.
#[derive(Clone, Debug, Default)]
pub struct NewNode {
    pub kind: String,
    /// The group it is put into, 0 = none.
    pub group: Id,
    /// Reads this node at its first port; what read that one reads the new node.
    pub after: Option<Id>,
    /// Put into this wire: (from, to, port of to).
    pub wire: Option<(Id, Id, usize)>,
    pub pos: Option<[f32; 2]>,
    pub label: String,
    pub media: Id,
    pub sequence: Id,
    pub params: ParamSet,
}
pub fn add_comp_node(p: &mut Project, comp: Id, n: &NewNode) -> Result<Id> {
    let k = check_kind(&n.kind)?;
    match k.id {
        "media" => ensure!(p.media.contains_key(&n.media) || n.media == 0, "no media with id {}", n.media),
        "timeline" => ensure!(p.sequences.contains_key(&n.sequence) || n.sequence == 0, "no timeline with id {}", n.sequence),
        _ => {}
    }
    mutate_comp(p, comp, |p, c| {
        let group = match (n.after, n.wire) {
            (Some(a), _) if a != 0 => group_of(c, a)?,
            (_, Some((a, ..))) => group_of(c, a)?,
            _ => n.group,
        };
        let id = p.new_id();
        let mut node = CompNode {
            label: n.label.clone(),
            media: n.media,
            sequence: n.sequence,
            params: n.params.clone(),
            ..CompNode::new(id, &n.kind)
        };
        if k.is(flags::GROUP) {
            node.inner = Some(Arc::new(Comp::default()))
        }
        let g = graph_for(c, group)?;
        let first = k.ports.iter().position(|x| x.ty == PortType::Image).or((!k.ports.is_empty()).then_some(0));
        let after = match (n.wire, n.after) {
            (Some((a, b, port)), _) => {
                let to = g.node(b).with_context(|| format!("there is no node {b}"))?;
                ensure!(to.input(port) == a, "there is no wire from node {a} to port {port} of node {b}");
                let at = first.with_context(|| format!("{} has no input: it cannot be put into a wire", k.en))?;
                node.connect(at, a);
                g.node_mut(b).context("node")?.connect(port, id);
                Some(a)
            }
            (_, Some(a)) if a != 0 => {
                ensure!(g.node(a).is_some(), "there is no node {a} here");
                let from = g.node(a).map_or(PortType::Image, CompNode::out);
                let at = if from == PortType::Mask { k.ports.iter().position(|x| x.ty == PortType::Mask) } else { first };
                let at = at.with_context(|| format!("{} takes nothing that node {a} makes", k.en))?;
                // readers of the node before read the new one, where its output fits
                if k.out == from {
                    for x in &mut g.nodes {
                        x.inputs.iter_mut().filter(|i| **i == a).for_each(|i| *i = id)
                    }
                    if g.output == a {
                        g.output = id
                    }
                }
                node.connect(at, a);
                Some(a)
            }
            _ => None,
        };
        node.pos = n.pos.unwrap_or_else(|| free_place(g, after));
        if g.output == 0 && k.out == PortType::Image && n.kind != "input" {
            g.output = id
        }
        g.nodes.push(node);
        Ok(id)
    })
}
/// A place in the graph view where no node lies.
fn free_place(g: &Comp, after: Option<Id>) -> [f32; 2] {
    let base = match after.and_then(|a| g.node(a)) {
        Some(n) => [n.pos[0] + GRID[0], n.pos[1]],
        None => {
            let right = g.nodes.iter().map(|n| n.pos[0]).fold(f32::MIN, f32::max);
            [if right == f32::MIN { 0.0 } else { right + GRID[0] }, 0.0]
        }
    };
    let taken = |p: [f32; 2]| g.nodes.iter().any(|n| (n.pos[0] - p[0]).abs() < GRID[0] * 0.8 && (n.pos[1] - p[1]).abs() < GRID[1] * 0.8);
    (0..200).map(|i| [base[0], base[1] + GRID[1] * i as f32]).find(|p| !taken(*p)).unwrap_or(base)
}
/// Takes nodes away; what read one of them reads its first image input instead.
pub fn remove_comp_nodes(p: &mut Project, comp: Id, nodes: &[Id]) -> Result<()> {
    ensure!(!nodes.is_empty(), "no nodes given");
    mutate_comp(p, comp, |_, c| {
        for id in nodes {
            let group = group_of(c, *id)?;
            let g = graph_for(c, group)?;
            let i = g.index(*id).context("node")?;
            let n = g.nodes.remove(i);
            let port = n.info().and_then(|k| k.ports.iter().position(|x| x.ty == n.out())).unwrap_or(0);
            let from = n.input(port);
            for x in &mut g.nodes {
                let readers: Vec<usize> = x.inputs.iter().enumerate().filter(|y| *y.1 == *id).map(|y| y.0).collect();
                readers.into_iter().for_each(|k| x.connect(k, from));
            }
            if g.output == *id {
                g.output = from
            }
        }
        let gone: HashSet<Id> = nodes.iter().copied().collect();
        fn unpublish(c: &mut Comp, left: &HashSet<Id>) {
            c.published.retain(|x| left.contains(&x.node));
            for n in &mut c.nodes {
                if let Some(g) = &mut n.inner {
                    unpublish(Arc::make_mut(g), left)
                }
            }
        }
        let left: HashSet<Id> = c.all_nodes().iter().map(|n| n.id).filter(|i| !gone.contains(i)).collect();
        unpublish(c, &left);
        Ok(())
    })
}
/// Joins the output of `from` (0: cuts the wire) to a port; `to` = 0: the output of the graph that holds `from`.
pub fn connect_comp_nodes(p: &mut Project, comp: Id, from: Id, to: Id, port: usize) -> Result<()> {
    mutate_comp(p, comp, |_, c| {
        ensure!(from != 0 || to != 0, "a wire has two ends");
        let group = group_of(c, if to != 0 { to } else { from })?;
        let g = graph_for(c, group)?;
        ensure!(from == 0 || g.node(from).is_some(), "node {from} is not in the same graph: wires do not go into groups");
        if to == 0 {
            let out = g.node(from).map_or(PortType::Image, CompNode::out);
            ensure!(out == PortType::Image, "the output of a graph is an image: node {from} makes a mask");
            g.output = from;
            return Ok(());
        }
        let n = g.node(to).context("node")?;
        let k = n.info().with_context(|| format!("node {to} is of a kind ('{}') that this version does not know", n.kind))?;
        let d = k.port(port).with_context(|| {
            format!(
                "{} has no port {port}: {}",
                k.en,
                if k.ports.is_empty() { "it has none".into() } else { k.ports.iter().map(|p| p.id).collect::<Vec<_>>().join(", ") }
            )
        })?;
        ensure!(port < MAX_PORTS, "a node has at most {MAX_PORTS} inputs");
        if let Some(f) = g.node(from) {
            ensure!(
                !(d.ty == PortType::Image && f.out() == PortType::Mask),
                "'{}' of {} takes an image and {} makes a mask: put a Set Alpha node between them",
                d.id,
                k.en,
                f.title()
            );
        }
        g.node_mut(to).context("node")?.connect(port, from);
        ensure!(g.order().is_some(), "this wire would close a circle");
        Ok(())
    })
}
/// A data wire: a parameter takes the value that a control gives (a link to it). Both are in the same composition; what flows has a type.
pub fn connect_comp_data(p: &mut Project, comp: Id, from: Id, out: &str, to: Id, param: &str) -> Result<()> {
    mutate_comp(p, comp, |_, c| {
        let f = c.find(from).with_context(|| format!("there is no node {from}"))?;
        let k = f.info().with_context(|| format!("node {from} is of a kind ('{}') that this version does not know", f.kind))?;
        let outs: Vec<_> = k.data_outs().collect();
        ensure!(!outs.is_empty(), "{} gives no values: a data wire begins at a Control node", f.title());
        let (_, gives) = outs.iter().find(|x| x.0.id == out).with_context(|| format!("{} gives no '{out}': {}", f.title(), outs.iter().map(|x| format!("{} ({})", x.0.id, x.1.word())).collect::<Vec<_>>().join(", ")))?;
        let n = c.find(to).with_context(|| format!("there is no node {to}"))?;
        let k = n.info().with_context(|| format!("node {to} is of a kind ('{}') that this version does not know", n.kind))?;
        let d = k.schema.def(param).with_context(|| format!("{} has no parameter '{param}'", n.title()))?;
        let takes = comp_kinds::Data::of(d).with_context(|| format!("'{param}' of {} takes no value over a wire: it is a choice or a text", n.title()))?;
        ensure!(gives.fits(takes), "'{param}' of {} takes a {} and '{out}' of {} is a {}", n.title(), takes.word(), f.title(), gives.word());
        let schema = k.schema;
        c.find_mut(to).context("node")?.params.set_link(schema, param, &format!("@comp/{from}.{out}"))
    })
}
/// The data wire that ends at a parameter: the node it begins at and what that gives.
pub fn data_wire(c: &Comp, n: &CompNode, param: &str) -> Option<(Id, String)> {
    let t = n.params.link(param)?.text.strip_prefix("@comp/")?;
    let (id, out) = t.split_once('.')?;
    let id: Id = id.parse().ok()?;
    let gives = c.find(id)?.info()?.data_outs().any(|x| x.0.id == out);
    gives.then(|| (id, out.to_string()))
}
/// The graph as it was made: of its clips, or empty. Parameters that were published from nodes that go are published no more.
pub fn reset_comp(p: &mut Project, comp: Id) -> Result<()> {
    mutate_comp(p, comp, |_, c| {
        let made = match &c.made {
            Some(m) => m.clone(),
            None => {
                let loads = c.all_nodes().iter().any(|n| matches!(n.kind.as_str(), "media" | "timeline"));
                ensure!(!loads, "what '{}' was made of is not known: it was made by an earlier version, or it came from another project", c.name);
                Arc::new(c.nodes.iter().filter(|n| n.kind == "input").take(1).cloned().collect::<Vec<_>>())
            }
        };
        c.nodes = made.to_vec();
        c.output = made.last().map_or(0, |n| n.id);
        let left: HashSet<Id> = c.nodes.iter().map(|n| n.id).collect();
        c.published.retain(|x| left.contains(&x.node));
        Ok(())
    })
}
/// Remembers the graph as it is now as the one it was made as.
fn as_made(p: &mut Project, comp: Id) {
    if let Some(c) = p.comps.get_mut(&comp) {
        let c = Arc::make_mut(c);
        c.made = Some(Arc::new(c.nodes.clone()))
    }
}
/// Moves nodes onto a wire that is there: the first of them reads what `to` read, `to` reads the last.
pub fn insert_on_wire(p: &mut Project, comp: Id, node: Id, to: Id, port: usize) -> Result<()> {
    mutate_comp(p, comp, |_, c| {
        ensure!(node != to, "a node cannot be put into its own wire");
        let group = group_of(c, to)?;
        ensure!(group_of(c, node)? == group, "node {node} is not in the same graph");
        let g = graph_for(c, group)?;
        let from = g.node(to).context("node")?.input(port);
        ensure!(from != 0, "there is no wire at port {port} of node {to}");
        let n = g.node(node).context("node")?;
        let k = n.info().context("this version does not know the kind of the node")?;
        let first = k.ports.iter().position(|x| x.ty == PortType::Image).with_context(|| format!("{} has no image input", k.en))?;
        g.node_mut(node).context("node")?.connect(first, from);
        g.node_mut(to).context("node")?.connect(port, node);
        ensure!(g.order().is_some(), "this would close a circle: cut the wires of node {node} first");
        Ok(())
    })
}
/// Moves nodes into a group of their own. One of them may be read from outside.
pub fn group_comp_nodes(p: &mut Project, comp: Id, nodes: &[Id], name: &str) -> Result<Id> {
    mutate_comp(p, comp, |p, c| {
        ensure!(!nodes.is_empty(), "no nodes given");
        let group = group_of(c, nodes[0])?;
        let g = graph_for(c, group)?;
        let inside: HashSet<Id> = nodes.iter().copied().collect();
        ensure!(nodes.iter().all(|n| g.node(*n).is_some()), "nodes of one group lie in one graph");
        let outs: HashSet<Id> = g
            .nodes
            .iter()
            .filter(|n| !inside.contains(&n.id))
            .flat_map(|n| n.inputs.iter().copied())
            .chain([g.output])
            .filter(|i| inside.contains(i))
            .collect();
        ensure!(outs.len() <= 1, "a group has one output, and {} of these nodes are read from outside", outs.len());
        let out = outs.into_iter().next().or_else(|| {
            // nobody reads them: the last of them
            let order = g.order()?;
            order.into_iter().rev().map(|i| g.nodes[i].id).find(|i| inside.contains(i))
        });
        let out = out.context("no nodes")?;
        ensure!(g.node(out).is_some_and(|n| n.out() == PortType::Image), "the output of a group is an image: leave the mask outside");
        let (mut moved, rest): (Vec<CompNode>, Vec<CompNode>) =
            std::mem::take(&mut g.nodes).into_iter().partition(|n| inside.contains(&n.id));
        g.nodes = rest;
        // what comes from outside, in order of appearance
        let mut sources: Vec<Id> = vec![];
        for n in &moved {
            for (i, id) in n.inputs.iter().enumerate().filter(|x| *x.1 != 0 && !inside.contains(x.1)) {
                let from = g.node(*id).map_or(PortType::Image, CompNode::out);
                ensure!(from == PortType::Image, "node {} reads a mask from outside: take node {id} into the group too", n.id);
                let _ = i;
                if !sources.contains(id) {
                    sources.push(*id)
                }
            }
        }
        ensure!(sources.len() <= MAX_PORTS, "a group has at most {MAX_PORTS} inputs, this one would have {}", sources.len());
        let left = moved.iter().map(|n| n.pos[0]).fold(f32::MAX, f32::min);
        let mean = |k: usize| moved.iter().map(|n| n.pos[k]).sum::<f32>() / moved.len() as f32;
        let pos = [mean(0), mean(1)];
        let inputs: Vec<CompNode> = sources
            .iter()
            .enumerate()
            .map(|(i, _)| CompNode {
                stream: i as u32,
                pos: [left - GRID[0], GRID[1] * i as f32 + pos[1]],
                ..CompNode::new(p.new_id(), "input")
            })
            .collect();
        for n in &mut moved {
            for id in n.inputs.iter_mut() {
                if let Some(i) = sources.iter().position(|s| s == id) {
                    *id = inputs[i].id
                }
            }
        }
        let id = p.new_id();
        let mut nodes = inputs;
        nodes.extend(moved);
        let inner = Comp { nodes, output: out, name: name.into(), ..Default::default() };
        let label = if name.is_empty() { "Group".to_string() } else { name.to_string() };
        let mut n = CompNode { label, pos, inner: Some(Arc::new(inner)), ..CompNode::new(id, "group") };
        n.inputs = sources;
        for x in &mut g.nodes {
            x.inputs.iter_mut().filter(|i| **i == out).for_each(|i| *i = id)
        }
        if g.output == out {
            g.output = id
        }
        g.nodes.push(n);
        Ok(id)
    })
}
/// Puts the nodes of a group where the group was. Values its user gave to published parameters go to the nodes.
pub fn ungroup_comp_nodes(p: &mut Project, comp: Id, node: Id) -> Result<Vec<Id>> {
    mutate_comp(p, comp, |_, c| {
        let group = group_of(c, node)?;
        let g = graph_for(c, group)?;
        let i = g.index(node).context("node")?;
        ensure!(g.nodes[i].inner.is_some(), "node {node} is not a group");
        let n = g.nodes.remove(i);
        let inner = n.inner.as_ref().context("group")?;
        let inner = inner.with_published(&n.params).unwrap_or_else(|| Comp::clone(inner));
        let from: HashMap<Id, Id> = inner.nodes.iter().filter(|x| x.kind == "input").map(|x| (x.id, n.input(x.stream as usize))).collect();
        let to = |id: Id| from.get(&id).copied().unwrap_or(id);
        let mut out = vec![];
        for mut x in inner.nodes.into_iter().filter(|x| !from.contains_key(&x.id)) {
            let inputs: Vec<Id> = x.inputs.iter().map(|i| to(*i)).collect();
            x.inputs.clear();
            inputs.into_iter().enumerate().for_each(|(k, i)| x.connect(k, i));
            out.push(x.id);
            g.nodes.push(x)
        }
        let end = to(inner.output);
        for x in &mut g.nodes {
            let readers: Vec<usize> = x.inputs.iter().enumerate().filter(|y| *y.1 == node).map(|y| y.0).collect();
            readers.into_iter().for_each(|k| x.connect(k, end));
        }
        if g.output == node {
            g.output = end
        }
        // what the group published stays published, by the node itself
        for x in &mut g.published {
            if x.node == node {
                if let Some(y) = inner.published.iter().find(|y| y.id == x.param) {
                    (x.node, x.param) = (y.node, y.param.clone())
                }
            }
        }
        Ok(out)
    })
}
/// Offers a parameter of a node to the users of its graph (a group: to the group).
pub fn publish(p: &mut Project, comp: Id, node: Id, param: &str, name: &str) -> Result<String> {
    mutate_comp(p, comp, |_, c| {
        let group = group_of(c, node)?;
        let g = graph_for(c, group)?;
        let n = g.node(node).context("node")?;
        let s = n.schema().context("this version does not know the kind of the node")?;
        let d = s.def(param).with_context(|| format!("{} has no parameter '{param}'", n.title()))?;
        if let Some(x) = g.published.iter().find(|x| x.node == node && x.param == param) {
            return Ok(x.id.clone());
        }
        let name = if name.is_empty() { format!("{} {}", n.title(), d.en) } else { name.to_string() };
        // the id says what it is, where the name has letters for one
        let word: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
        let word = word.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_");
        let word = if word.starts_with(|c: char| c.is_ascii_alphabetic()) { word } else { "p".into() };
        let word: String = word.chars().take(40).collect();
        let free = |i: &String| g.published.iter().all(|x| x.id != *i);
        let id = std::iter::once(word.clone()).chain((2..).map(|i| format!("{word}_{i}"))).find(free).unwrap_or_default();
        g.published.push(Published { id: id.clone(), name, node, param: param.into() });
        Ok(id)
    })
}
pub fn unpublish(p: &mut Project, comp: Id, group: Id, id: &str) -> Result<()> {
    mutate_comp(p, comp, |_, c| {
        let g = graph_for(c, group)?;
        let n = g.published.len();
        g.published.retain(|x| x.id != id);
        ensure!(g.published.len() < n, "nothing is published as '{id}'");
        Ok(())
    })
}
/// A copy of the composition for one user only.
pub fn unique_comp(p: &mut Project, seq: Id, clip: Id, fx: Option<Id>) -> Result<Id> {
    all_or_nothing(p, |p| {
        let c = p.seq(seq).and_then(|s| s.clip(clip)).with_context(|| format!("no clip with id {clip}"))?;
        let old = match fx {
            Some(f) => c.fx.iter().find(|x| x.id == f).with_context(|| format!("no fx:{f} on clip:{clip}"))?.comp,
            None => c.comp,
        };
        let old = p.comp(old).with_context(|| format!("'{}' has no composition", c.name))?.clone();
        let mut g = fresh_comp(p, &old);
        g.id = p.new_id();
        g.name = unused_copy_name(p, &old.name);
        let id = p.add_comp(g);
        let c = p.clip_mut(seq, clip)?;
        match fx {
            Some(f) => c.fx.iter_mut().filter(|x| x.id == f).for_each(|x| x.comp = id),
            None => c.comp = id,
        }
        Ok(id)
    })
}
fn unused_copy_name(p: &Project, base: &str) -> String {
    (2..).map(|n| format!("{base} ({n})")).find(|n| p.comps.values().all(|c| c.name != *n)).unwrap_or_default()
}
/// Removes a composition nobody uses.
pub fn delete_comp(p: &mut Project, id: Id) -> Result<()> {
    let c = p.comp(id).with_context(|| format!("no composition with id {id}"))?;
    let n = p.comp_users(id).len();
    ensure!(n == 0, "'{}' is used by {n} clip(s): remove those first", c.name);
    p.comps.remove(&id);
    Ok(())
}
/// Makes a composition of clips, which looks as they do. One clip of footage becomes a composition clip in place, with everything that was set on it,
/// and its media behind a loader; several clips become a loader per track, merged from the lowest track up as the timeline mixes them (a track that
/// changes what is below it goes into one loader with that). Where that cannot be the same picture it is refused, with the reason.
/// Returns (clip, composition).
pub fn comp_of_clips(p: &mut Project, seq: Id, clips: &[Id], name: &str) -> Result<(Id, Id)> {
    comp_of_clips_with(p, seq, clips, name, false).map(|m| (m.clip, m.comp))
}
pub struct MadeComp {
    pub clip: Id,
    pub comp: Id,
    /// Why it looks different, when that was wanted.
    pub differs: Vec<String>,
}
/// `force`: also when it will look different.
pub fn comp_of_clips_with(p: &mut Project, seq: Id, clips: &[Id], name: &str, force: bool) -> Result<MadeComp> {
    ensure!(!clips.is_empty(), "no clips given");
    all_or_nothing(p, |p| {
        let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
        for c in clips {
            let f = s.find(*c).with_context(|| format!("no clip with id {c}"))?;
            ensure!(f.0.kind == TrackKind::Video, "'{}' is not on a video track", f.2.name);
            ensure!(!f.0.locked, "track {} is locked: unlock it to edit it", s.track_label(f.0.id));
        }
        let same = |(clip, comp)| MadeComp { clip, comp, differs: vec![] };
        match clips {
            [one] if s.clip(*one).is_some_and(|c| c.kind == ClipKind::Media) => comp_in_place(p, seq, *one, name).map(same),
            [one]
                if s.clip(*one).is_some_and(|c| {
                    c.kind == ClipKind::Title || c.kind == ClipKind::Generator && schemas::generator(&c.generator).is_some()
                }) =>
            {
                comp_of_drawn(p, seq, *one, name).map(same)
            }
            _ => comp_of_tracks(p, seq, clips, name, force),
        }
    })
}
fn comp_in_place(p: &mut Project, seq: Id, clip: Id, name: &str) -> Result<(Id, Id)> {
    let c = p.seq(seq).and_then(|s| s.clip(clip)).context("clip")?.clone();
    ensure!(c.remap.len() < 2, "'{}' has a speed ramp, which a loader does not have: make it a compound clip first", c.name);
    // source time = start + local time × speed, as `Clip::source_time` counts
    let speed = if c.freeze {
        0.0
    } else if c.reverse {
        -c.speed
    } else {
        c.speed
    };
    let start = if speed < 0.0 { c.src_in + (c.dur + c.key_origin).mul_f64(c.speed) } else { c.src_in - c.key_origin.mul_f64(speed) };
    let k = comp_kinds::kind("media").context("kind")?;
    let mut n = CompNode { media: c.media, stream: c.stream, ..CompNode::new(p.new_id(), "media") };
    n.params.set_f(k.schema, "speed", speed as f32)?;
    n.src_in = start;
    let name = if name.is_empty() { c.name.clone() } else { name.to_string() };
    let id = p.add_comp(Comp { output: n.id, nodes: vec![n], name, ..Default::default() });
    as_made(p, id);
    let x = p.clip_mut(seq, clip)?;
    (x.kind, x.comp, x.media, x.stream) = (ClipKind::Comp, id, 0, 0);
    (x.src_in, x.speed, x.reverse, x.freeze, x.retime) = (Time::ZERO, 1.0, false, false, RetimeMode::Nearest);
    Ok((clip, id))
}
/// A title or a generator becomes the node that draws it; its animation keeps its place in the time of the clip.
fn comp_of_drawn(p: &mut Project, seq: Id, clip: Id, name: &str) -> Result<(Id, Id)> {
    let c = p.seq(seq).and_then(|s| s.clip(clip)).context("clip")?.clone();
    let kind = if c.kind == ClipKind::Title { "text".to_string() } else { format!("gen.{}", c.generator) };
    let n = CompNode { params: c.gen_params.clone(), runs: c.runs.clone(), ..CompNode::new(p.new_id(), &kind) };
    let name = if name.is_empty() { c.name.clone() } else { name.to_string() };
    let id = p.add_comp(Comp { output: n.id, nodes: vec![n], name, ..Default::default() });
    as_made(p, id);
    let x = p.clip_mut(seq, clip)?;
    (x.kind, x.comp) = (ClipKind::Comp, id);
    (x.generator, x.gen_params, x.runs) = (String::new(), ParamSet::default(), vec![]);
    Ok((clip, id))
}
/// The blend mode that everything which is seen of a track shares, None: several, or one that changes.
fn shared_mode(clips: &[Clip]) -> Option<i32> {
    let s = schemas::clip_video();
    let mut seen = clips.iter().filter(|c| c.enabled);
    let mode = |c: &Clip| c.video.i(s, schemas::cv::BLEND, Time::ZERO);
    let first = seen.next().map_or(0, mode);
    let moves = clips.iter().any(|c| c.enabled && c.video.animated("blend"));
    (!moves && seen.all(|c| mode(c) == first)).then_some(first)
}
fn comp_of_tracks(p: &mut Project, seq: Id, clips: &[Id], name: &str, force: bool) -> Result<MadeComp> {
    let name = if name.is_empty() { unused_comp_name(p, "Composition") } else { name.to_string() };
    tx(p, seq, |e| {
        let sel = e.select(clips, false)?;
        let (a, b) = sel.iter().map(|s| e.c(s.tr, s.i)).fold((Time::MAX, Time::ZERO), |(a, b), c| (a.min(c.start), b.max(c.end())));
        let (a, b) = (e.s.rate.snap_down(a), e.s.rate.from_frame(e.s.rate.to_frame(b + e.fd() - Time(1))));
        // the mode of one track is that of the clip that is made of it
        let one = sel.iter().all(|s| s.tr == sel[0].tr);
        let outer = if one { shared_mode(&sel.iter().map(|s| e.c(s.tr, s.i).clone()).collect::<Vec<_>>()).unwrap_or(0) } else { 0 };
        if outer != 0 {
            sel.iter().for_each(|s| e.cm(s.tr, s.i).video.reset("blend"))
        }
        let w = whole::plan(e, &sel, a, b);
        ensure!(force || w.differs.is_empty(), "as a composition this would look different: {}", w.differs.join("; "));
        let base = a - w.lead;
        let mut rows: BTreeMap<usize, Vec<Clip>> = BTreeMap::new();
        for (tr, mut c) in into(e, &sel, &w)? {
            (c.start, c.link) = (c.start - base, 0);
            rows.entry(tr.1).or_default().push(c)
        }
        let half = w.video.context("nothing to see")?;
        let list = e.s.video.clone();
        // what works on everything below it has it in the same loader
        let mut groups: Vec<Vec<(usize, Vec<Clip>)>> = vec![];
        for (i, clips) in rows {
            let seen = whole::on_air(&list, &list[i]);
            let needs = seen && (shared_mode(&clips).is_none() || clips.iter().any(|c| c.enabled && whole::only_on_below(c)));
            match needs {
                true => groups = vec![groups.into_iter().flatten().chain([(i, clips)]).collect()],
                false => groups.push(vec![(i, clips)]),
            }
        }
        let mut g = Comp { name: name.clone(), light: CompLight::Display, ..Default::default() };
        let mut below = 0;
        for (row, mut group) in groups.into_iter().enumerate() {
            let mut blend = 0;
            if row > 0 {
                let clips = &mut group[0].1;
                blend = shared_mode(clips).unwrap_or(0);
                clips.iter_mut().filter(|c| c.enabled).for_each(|c| c.video.reset("blend"))
            }
            let label = |i: &usize| e.s.track_label(list[*i].id);
            let label = match &group[..] {
                [(one, _)] => label(one),
                more => format!("{}–{}", label(&more[0].0), label(&more[more.len() - 1].0)),
            };
            let mut video = vec![];
            for (i, clips) in group {
                let t = &list[i];
                let muted = half.inside && !whole::on_air(&list, t);
                video.push(Arc::new(Track { id: e.p.new_id(), name: e.s.track_label(t.id), label: t.label, muted, height: t.height, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() }))
            }
            let id = e.p.new_id();
            let inner = Sequence {
                id,
                name: unused_name(e.p, &format!("{name} {label}")),
                rate: e.s.rate,
                width: e.s.width,
                height: e.s.height,
                sample_rate: e.s.sample_rate,
                drop_frame: e.s.drop_frame,
                start_tc: if w.timecode { e.s.start_tc + base } else { Time::ZERO },
                scaling: e.s.scaling,
                bin: e.s.bin,
                video,
                ..Default::default()
            };
            let inside = inner.tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| nested_below(e.p, c.sequence) + 1);
            check_nesting(e.p, e.s.id, inside.max().unwrap_or(0), &name)?;
            e.p.add_sequence(inner);
            let mut load = CompNode { sequence: id, label, pos: [0.0, GRID[1] * row as f32], src_in: w.lead, ..CompNode::new(e.p.new_id(), "timeline") };
            let k = comp_kinds::kind("timeline").context("kind")?;
            load.params.set_json(k.schema, "ends", &Value::from("transparent"), None)?;
            let from = load.id;
            g.nodes.push(load);
            if below == 0 {
                below = from;
                continue;
            }
            let mut m = CompNode { pos: [GRID[0] * row as f32, GRID[1] * (row as f32 - 0.5)], ..CompNode::new(e.p.new_id(), "merge") };
            m.inputs = vec![below, from];
            let k = comp_kinds::kind("merge").context("kind")?.schema;
            m.params.set_json(k, "mix_in", &Value::from("codes"), None)?;
            if blend != 0 {
                m.params.set_f(k, "blend", blend as f32)?
            }
            below = m.id;
            g.nodes.push(m)
        }
        g.output = below;
        let comp = e.p.add_comp(g);
        as_made(e.p, comp);
        let tr = match half.spot {
            Spot::On(i) => Tr(TrackKind::Video, i),
            Spot::New(i, like) => {
                let tr = e.new_track(TrackKind::Video, Some(i), "")?;
                let t = e.tm(tr);
                (t.muted, t.solo) = (like.muted, like.solo);
                tr
            }
        };
        let clip = e.p.new_id();
        let mut c = Clip { id: clip, kind: ClipKind::Comp, comp, name: name.clone(), start: a, dur: b - a, head: half.head, tail: half.tail, ..Default::default() };
        if outer != 0 {
            c.video.set_f(schemas::clip_video(), "blend", outer as f32)?
        }
        e.put(tr, c);
        Ok(MadeComp { clip, comp, differs: w.differs })
    })
}
/// Nodes for the clipboard.
#[derive(Serialize, Deserialize)]
struct Nodes {
    pounce: String,
    project: String,
    comp: Id,
    nodes: Vec<CompNode>,
}
pub fn copy_comp_nodes(p: &Project, comp: Id, nodes: &[Id]) -> Result<Value> {
    let c = p.comp(comp).with_context(|| format!("no composition with id {comp}"))?;
    ensure!(!nodes.is_empty(), "no nodes given");
    let list: Vec<CompNode> =
        nodes.iter().map(|n| c.find(*n).cloned().with_context(|| format!("there is no node {n}"))).collect::<Result<_>>()?;
    Ok(serde_json::to_value(Nodes { pounce: "comp_nodes".into(), project: p.uuid.clone(), comp, nodes: list })?)
}
/// Copies of nodes with the wires among them; wires to others are kept where those are in the same graph.
pub fn paste_comp_nodes(p: &mut Project, comp: Id, group: Id, payload: &Value, at: Option<[f32; 2]>) -> Result<Vec<Id>> {
    ensure!(payload.get("pounce").and_then(Value::as_str) == Some("comp_nodes"), "the clipboard does not hold nodes of a composition");
    let load = Nodes::deserialize(payload).context("damaged clipboard")?;
    ensure!(!load.nodes.is_empty(), "the clipboard is empty");
    let home = load.project == p.uuid;
    mutate_comp(p, comp, |p, c| {
        let mut part = Comp { nodes: load.nodes, ..Default::default() };
        // loaders of another project show nothing here
        fn away(c: &mut Comp) {
            for n in &mut c.nodes {
                (n.media, n.sequence) = (0, 0);
                if let Some(g) = &mut n.inner {
                    away(Arc::make_mut(g))
                }
            }
        }
        if !home {
            away(&mut part)
        }
        let mut part = fresh_comp(p, &part);
        let same = home && load.comp == comp;
        let mine: HashSet<Id> = part.nodes.iter().map(|n| n.id).collect();
        let g = graph_for(c, group)?;
        for n in &mut part.nodes {
            let wires = std::mem::take(&mut n.inputs);
            for (k, id) in wires.into_iter().enumerate() {
                if mine.contains(&id) || (same && g.node(id).is_some()) {
                    n.connect(k, id)
                }
            }
        }
        let corner = |k: usize| part.nodes.iter().map(|n| n.pos[k]).fold(f32::MAX, f32::min);
        let d = match at {
            Some(a) => [a[0] - corner(0), a[1] - corner(1)],
            None => [24.0, 24.0],
        };
        let ids = part.nodes.iter().map(|n| n.id).collect();
        for mut n in part.nodes {
            n.pos = [n.pos[0] + d[0], n.pos[1] + d[1]];
            g.nodes.push(n)
        }
        Ok(ids)
    })
}
/// Puts a saved graph into a composition as a group. Media and timelines that are not here are empty loaders.
pub fn add_macro(p: &mut Project, comp: Id, group: Id, m: &Comp, pos: Option<[f32; 2]>) -> Result<Id> {
    mutate_comp(p, comp, |p, c| {
        let mut inner = fresh_comp(p, m);
        fn known(c: &mut Comp, p: &Project) {
            for n in &mut c.nodes {
                if !p.media.contains_key(&n.media) {
                    n.media = 0
                }
                if !p.sequences.contains_key(&n.sequence) {
                    n.sequence = 0
                }
                if let Some(g) = &mut n.inner {
                    known(Arc::make_mut(g), p)
                }
            }
        }
        known(&mut inner, p);
        (inner.id, inner.bin) = (0, 0);
        let id = p.new_id();
        let label = inner.name.clone();
        let g = graph_for(c, group)?;
        let pos = pos.unwrap_or_else(|| free_place(g, None));
        if g.output == 0 {
            g.output = id
        }
        g.nodes.push(CompNode { label, pos, inner: Some(Arc::new(inner)), ..CompNode::new(id, "group") });
        Ok(id)
    })
}
