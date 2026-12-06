//! What became different in a grade from one state to the next, and the same done to other grades (color-ripple).
use super::grade::{mutate_graph, node_later};
use crate::*;
use pn_base::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// How a change is done to another grade.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RippleBy {
    /// It gets the same value.
    Exact,
    /// Its value gets as much more or less.
    Offset,
    /// Its value gets as many times as much.
    Percentage,
}
/// A node before and after. What places it (graph, label) is no change of the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeChange {
    /// Its place in the list of nodes.
    pub number: usize,
    pub old: Node,
    pub new: Node,
    pub params: Vec<Arc<str>>,
    pub curves: Vec<CurveKind>,
    /// Windows that are there before and after and differ, by number; the first that is new.
    pub windows: Vec<usize>,
    pub added: usize,
    /// Windows were taken away, or their order is another.
    pub lost: bool,
}
impl NodeChange {
    fn switched(&self) -> bool {
        self.old.enabled != self.new.enabled
    }
    fn lut(&self) -> bool {
        self.old.lut != self.new.lut
    }
    fn mix(&self) -> bool {
        self.old.lut_mix != self.new.lut_mix
    }
    fn nothing(&self) -> bool {
        self.params.is_empty() && self.curves.is_empty() && self.windows.is_empty() && self.added == self.new.windows.len() && !self.lost && !self.switched() && !self.lut() && !self.mix()
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GradeChange {
    pub nodes: Vec<NodeChange>,
    /// Transform and look, before and after.
    pub pipeline: Option<[ColorPipeline; 2]>,
    /// Nodes were made, removed or connected.
    pub built: bool,
    /// All of it went off or on.
    pub whole: bool,
    /// It came as a whole, or went.
    pub came: bool,
    pub gone: bool,
}
fn differing(a: &ParamSet, b: &ParamSet) -> Vec<Arc<str>> {
    let ids: BTreeSet<Arc<str>> = a.iter().chain(b.iter()).map(|v| v.id.clone()).chain(a.links().chain(b.links()).map(|l| l.0.clone())).collect();
    ids.into_iter().filter(|i| a.find(i) != b.find(i) || a.is_off(i) != b.is_off(i) || a.link(i) != b.link(i)).collect()
}
/// The same window, whatever it is called.
fn same_window(a: &Window, b: &Window) -> bool {
    Window { name: String::new(), ..a.clone() } == Window { name: String::new(), ..b.clone() }
}
fn node_change(number: usize, old: &Node, new: &Node) -> NodeChange {
    let kept = old.windows.len().min(new.windows.len());
    NodeChange {
        number,
        params: differing(&old.params, &new.params),
        curves: CURVE_KINDS.into_iter().filter(|k| old.curves.get(*k) != new.curves.get(*k)).collect(),
        windows: (0..kept).filter(|i| !same_window(&old.windows[*i], &new.windows[*i])).collect(),
        added: old.windows.len().min(new.windows.len()),
        lost: new.windows.len() < old.windows.len() || old.windows.iter().zip(&new.windows).any(|(a, b)| a.id != b.id),
        old: old.clone(),
        new: new.clone(),
    }
}
/// From one state of a grade to the next. None: there is no grade.
pub fn grade_change(old: Option<&Grade>, new: Option<&Grade>) -> GradeChange {
    let mut out = GradeChange::default();
    let (old, new) = match (old, new) {
        (None, None) => return out,
        (Some(_), None) => return GradeChange { gone: true, ..out },
        // the first change of a clip makes its first node
        (None, Some(n)) if matches!(&n.nodes[..], [x] if x.kind == NodeType::Corrector && x.inputs == [0]) => {
            let x = &n.nodes[0];
            let first = Node { id: x.id, pos: x.pos, label: x.label.clone(), ..Default::default() };
            (Grade { nodes: vec![first], output: n.output, ..Default::default() }, n)
        }
        (None, Some(_)) => return GradeChange { came: true, ..out },
        (Some(o), Some(n)) => (o.clone(), n),
    };
    let ids = |g: &Grade| g.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    // (copies of a grade have ids of their own)
    out.came = !old.nodes.is_empty() && !new.nodes.is_empty() && !old.nodes.iter().any(|n| new.node(n.id).is_some());
    if out.came {
        return out;
    }
    out.built = ids(&old) != ids(new) || old.output != new.output || old.layers != new.layers || old.nodes.iter().zip(&new.nodes).any(|(a, b)| a.inputs != b.inputs || a.key_in != b.key_in || a.kind != b.kind || a.fx != b.fx || a.inside != b.inside || a.output != b.output);
    out.whole = old.off != new.off;
    out.pipeline = (old.pipeline != new.pipeline).then(|| [old.pipeline.clone(), new.pipeline.clone()]);
    out.nodes = new.nodes.iter().enumerate().filter_map(|(i, n)| old.node(n.id).map(|o| node_change(i, o, n))).filter(|c| !c.nothing()).collect();
    out
}
/// Numbers that can be more or less; the others are what they are.
fn numeric(d: &ParamDef) -> bool {
    !matches!(d.ty, ParamType::Bool | ParamType::Choice | ParamType::Str)
}
fn plain(p: &ParamSet, d: &ParamDef) -> Option<[f32; 4]> {
    match p.find(d.id) {
        Some(v) if v.keys.is_some() => None,
        Some(v) => Some(v.v),
        None if d.auto => None,
        None => Some(d.def),
    }
}
impl GradeChange {
    pub fn is_empty(&self) -> bool {
        *self == GradeChange::default()
    }
    /// Only what became of the values of one node.
    pub fn only(mut self, node: Id) -> GradeChange {
        self.nodes.retain(|n| n.new.id == node);
        GradeChange { nodes: self.nodes, ..Default::default() }
    }
    /// Why it cannot be done to another grade. None: it can.
    pub fn why_not(&self, by: RippleBy) -> Option<String> {
        if self.came {
            return Some("it got a grade as a whole: grade op=apply gives it to other clips".into());
        }
        if self.gone {
            return Some("its grade was taken away: grade op=reset does that to other clips".into());
        }
        if self.whole {
            return Some("its grade went off or on as a whole: grade op=disable and enable do that to other clips".into());
        }
        if self.built {
            return Some("its nodes were added, removed or connected, no value of theirs: mode=append puts a node behind the grades of other clips".into());
        }
        if let Some(n) = self.nodes.iter().find(|n| n.lost) {
            return Some(format!("windows of node {} were taken away or changed places: their counterparts in other clips cannot be told", n.number + 1));
        }
        if by == RippleBy::Exact {
            return None;
        }
        let word = if by == RippleBy::Offset { "offset" } else { "percentage" };
        for n in &self.nodes {
            if let Some(k) = n.curves.first() {
                return Some(format!("a curve ({k:?}) has no {word}: mode=exact draws the same one"));
            }
            let sets = n.windows.iter().map(|i| (&n.old.windows[*i], &n.new.windows[*i]));
            if sets.clone().any(|(a, b)| a.points != b.points || a.outline != b.outline || a.kind != b.kind) {
                return Some(format!("the outline of a window has no {word}: mode=exact draws the same one"));
            }
            let one = [(n.new.schema(), differing(&n.old.params, &n.new.params), &n.old.params, &n.new.params)];
            let more = sets.map(|(a, b)| (schemas::window(), differing(&a.params, &b.params), &a.params, &b.params));
            for (s, ids, old, new) in one.into_iter().chain(more) {
                for id in ids {
                    let Some(d) = s.def(&id).filter(|d| numeric(d)) else { continue };
                    if old.link(&id) != new.link(&id) {
                        return Some(format!("{id} got another expression, which has no {word}: mode=exact gives the same one"));
                    }
                    let (Some(a), Some(b)) = (plain(old, d), plain(new, d)) else {
                        return Some(format!("{id} moves or moved, or is automatic, and what it does has no one {word}: mode=exact gives the same keyframes"));
                    };
                    if by == RippleBy::Percentage && (0..d.ty.comps()).any(|c| a[c] == 0.0 && b[c] != 0.0) {
                        return Some(format!("{id} was 0, and nothing is a percentage of that: mode=offset or exact"));
                    }
                }
            }
        }
        None
    }
    /// Numbers of nodes in the grade of a clip that correspond to what was changed, or why there is none: by number (G-07), then by label; of the
    /// same kind, with the windows that were changed.
    fn find(&self, g: Option<&Grade>, by: RippleBy) -> std::result::Result<Vec<usize>, String> {
        // (a clip without a grade gets its first node by being changed)
        let first = [Node::default()];
        let nodes: &[Node] = g.map_or(&first, |g| &g.nodes);
        self.nodes
            .iter()
            .map(|c| {
                let alike = |n: &Node| n.kind == c.new.kind && n.fx == c.new.fx;
                let i = Some(c.number)
                    .filter(|i| nodes.get(*i).is_some_and(alike))
                    .or_else(|| nodes.iter().position(|n| !c.new.label.is_empty() && n.label == c.new.label && alike(n)))
                    .ok_or_else(|| format!("it has no node {} of that kind", c.number + 1))?;
                let n = &nodes[i];
                if let Some(w) = c.windows.iter().find(|w| n.windows.get(**w).is_none_or(|x| x.kind != c.old.windows[**w].kind)) {
                    return Err(format!("its node {} has no window {} of that kind", i + 1, w + 1));
                }
                // what an expression makes is not more or less by being told so
                let held = c.params.iter().find(|p| by != RippleBy::Exact && n.params.link(p).is_some());
                match held {
                    Some(p) => Err(format!("{p} of its node {} is made by an expression", i + 1)),
                    None => Ok(i),
                }
            })
            .collect()
    }
    /// Why it cannot be done to the grade of this clip. None: it can.
    pub fn no_place(&self, g: Option<&Grade>, by: RippleBy) -> Option<String> {
        self.find(g, by).err()
    }
    /// Does it to a grade: the nodes that were changed, and the parameters that stopped at a limit. `later`: how much later the head of this clip is
    /// than that of the other one, in the time of keyframes. `ids`: for windows that are new.
    pub fn apply(&self, g: &mut Grade, by: RippleBy, later: Time, mut id: impl FnMut() -> Id) -> Result<(Vec<Id>, Vec<String>)> {
        let at = self.find(Some(g), by).map_err(|e| AnyError::msg(e))?;
        let (mut touched, mut beyond) = (vec![], vec![]);
        for (c, i) in self.nodes.iter().zip(at) {
            let n = &mut g.nodes[i];
            let s = n.schema();
            let new = node_later(&c.new, later);
            values(&mut n.params, s, &c.params, &c.old.params, &new.params, by, &mut beyond)?;
            c.curves.iter().for_each(|k| *n.curves.get_mut(*k) = new.curves.get(*k).clone());
            if c.old.shapes != new.shapes {
                n.shapes = new.shapes.clone()
            }
            for w in &c.windows {
                let (a, b, x) = (&c.old.windows[*w], &new.windows[*w], &mut n.windows[*w]);
                values(&mut x.params, schemas::window(), &differing(&a.params, &c.new.windows[*w].params), &a.params, &b.params, by, &mut beyond)?;
                (x.kind, x.disabled, x.invert, x.op) = (b.kind, if a.disabled != b.disabled { b.disabled } else { x.disabled }, if a.invert != b.invert { b.invert } else { x.invert }, if a.op != b.op { b.op } else { x.op });
                if a.points != b.points {
                    x.points = b.points.clone()
                }
                if a.shapes != b.shapes {
                    x.shapes = b.shapes.clone()
                }
                if a.paint != b.paint {
                    x.paint = b.paint.clone()
                }
                if a.outline != b.outline {
                    x.outline = b.outline.clone()
                }
            }
            n.windows.extend(new.windows[c.added..].iter().map(|w| Window { id: id(), ..w.clone() }));
            if c.switched() {
                (n.enabled, n.held) = (new.enabled, false)
            }
            if c.lut() {
                n.lut = new.lut.clone()
            }
            if c.mix() {
                n.lut_mix = share(n.lut_mix, c.old.lut_mix, new.lut_mix, by)
            }
            touched.push(n.id)
        }
        if let Some([a, b]) = &self.pipeline {
            let p = &mut g.pipeline;
            if a.mode != b.mode {
                p.mode = b.mode
            }
            for (x, a, b) in [(&mut p.lut, &a.lut, &b.lut), (&mut p.lut_input, &a.lut_input, &b.lut_input), (&mut p.lut_output, &a.lut_output, &b.lut_output), (&mut p.look, &a.look, &b.look)] {
                if a != b {
                    *x = b.clone()
                }
            }
            for (x, a, b) in [(&mut p.lut_mix, a.lut_mix, b.lut_mix), (&mut p.look_mix, a.look_mix, b.look_mix)] {
                if a != b {
                    *x = share(*x, a, b, by)
                }
            }
            if a.hdr != b.hdr {
                p.hdr = b.hdr
            }
        }
        Ok((touched, beyond))
    }
}
/// One number: exactly the new one where it was the old one.
fn moved(v: f32, old: f32, new: f32, by: RippleBy) -> f32 {
    let (v, o, n) = (v as f64, old as f64, new as f64);
    (match by {
        RippleBy::Exact => n,
        RippleBy::Offset => v + (n - o),
        // (nothing that did not change is a percentage)
        RippleBy::Percentage if o == n => v,
        RippleBy::Percentage => v * n / o,
    }) as f32
}
fn share(v: f32, old: f32, new: f32, by: RippleBy) -> f32 {
    // (a mix of 0 has no percentage: it is what it is)
    let by = if old == 0.0 && by == RippleBy::Percentage { RippleBy::Exact } else { by };
    moved(v, old, new, by).clamp(0.0, 1.0)
}
fn values(to: &mut ParamSet, s: &ParamSchema, ids: &[Arc<str>], old: &ParamSet, new: &ParamSet, by: RippleBy, beyond: &mut Vec<String>) -> Result<()> {
    for id in ids {
        match s.def(id).filter(|d| by != RippleBy::Exact && numeric(d)) {
            None => {
                to.adopt(id, new, id);
                if new.is_off(id) {
                    to.set_off(s, id, true)?
                }
            }
            Some(d) => {
                let (a, b) = (plain(old, d).unwrap_or(d.def), plain(new, d).unwrap_or(d.def));
                if to.map_values(s, id, Time::ZERO, &|_, v| std::array::from_fn(|c| moved(v[c], a[c], b[c], by))) {
                    beyond.push(id.to_string())
                }
                if old.is_off(id) != new.is_off(id) {
                    to.set_off(s, id, new.is_off(id))?
                }
            }
        }
    }
    Ok(())
}
/// Does a change to the grade of a clip (a first node is made where there is none): see `GradeChange::apply`.
pub fn ripple_grade(p: &mut Project, seq: Id, clip: Id, change: &GradeChange, by: RippleBy, origin: Time) -> Result<(Vec<Id>, Vec<String>)> {
    let n: usize = change.nodes.iter().map(|n| n.new.windows.len() - n.added).sum();
    let mut ids: Vec<Id> = (0..n).map(|_| p.new_id()).collect();
    let later = p.seq(seq).and_then(|s| s.clip(clip)).map_or(Time::ZERO, |c| c.key_origin - origin);
    mutate_graph(p, seq, clip, 0, |g| change.apply(g, by, later, || ids.pop().unwrap_or(0)))
}
