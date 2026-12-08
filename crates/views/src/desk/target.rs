//! What the color tools act on: the node of the subject's path, the same node in every target clip, and why it is the target (G-05, G-07).
//! A grade belongs to a clip, to a group of clips or to the timeline; ids are unique in a project, so the owner's id tells which.
use crate::objects::*;
use crate::params::ParamRef;
use crate::session::Session;
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

/// Every graph an owner has: one for clips and timelines, before and after for groups.
pub fn grades_in<'a>(p: &'a Project, seq: Option<&'a Sequence>, owner: Id) -> Vec<&'a Arc<Grade>> {
    if let Some(c) = seq.and_then(|s| s.clip(owner)) {
        return c.grade.iter().collect();
    }
    if let Some(s) = seq.filter(|s| s.id == owner) {
        return s.grade.iter().collect();
    }
    p.groups.iter().find(|g| g.id == owner).map(|g| g.pre.iter().chain(&g.post).collect()).unwrap_or_default()
}
/// The graph of `owner` that contains a node.
pub fn grade_with<'a>(p: &'a Project, seq: Option<&'a Sequence>, owner: Id, node: Id) -> Option<&'a Arc<Grade>> {
    grades_in(p, seq, owner).into_iter().find(|g| g.node(node).is_some())
}
/// Address of a node by its id, for commands (`Session::node_addr` is the one that people and agents see).
pub fn node_address(owner: Id, node: Id) -> String {
    if node == 0 { format!("node:{owner}/1") } else { format!("node:{owner}/{node}") }
}
/// Address of the owner of a graph.
pub fn owner_address(s: &Session, owner: Id) -> String {
    if s.seq().is_some_and(|q| q.id == owner) {
        format!("timeline:{owner}")
    } else if s.f.p.groups.iter().any(|g| g.id == owner) {
        format!("group:{owner}")
    } else {
        format!("clip:{owner}")
    }
}
/// Which graph a node panel shows.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Clip,
    Timeline,
    GroupBefore,
    GroupAfter,
}
/// Why something is the target.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Chosen by a person.
    Current,
    /// The playhead brought it (G.0).
    Following,
    Selected(usize),
    UnderPlayhead,
    None,
}
impl Session {
    pub fn grade_with(&self, owner: Id, node: Id) -> Option<&Arc<Grade>> {
        // (asked for each of the clips that are chosen, which may be all of them)
        match self.clip_ref(owner) {
            Some(c) => c.grade.as_ref().filter(|g| g.node(node).is_some()),
            None => grade_with(&self.f.p, self.f.seq.as_deref(), owner, node),
        }
    }
    pub fn node(&self, owner: Id, node: Id) -> Option<&Node> {
        self.grade_with(owner, node).and_then(|g| g.node(node))
    }
    /// The owner is the target clip itself, its group or the timeline it is in.
    pub fn is_level(&self, owner: Id) -> bool {
        let c = self.target_clip();
        self.seq().is_some_and(|s| s.id == owner) || c.is_some_and(|c| c.id == owner || c.group != 0 && c.group == owner)
    }
    /// The graph of a level and its owner.
    pub fn level_grade(&self, l: Level) -> Option<(Id, Option<Arc<Grade>>)> {
        let c = self.target_clip();
        let group = || c.as_ref().and_then(|c| self.f.p.groups.iter().find(|g| g.id == c.group));
        Some(match l {
            Level::Clip => {
                let c = c.as_ref()?;
                (c.id, c.grade.clone())
            }
            Level::Timeline => {
                let s = self.seq()?;
                (s.id, s.grade.clone())
            }
            Level::GroupBefore => group().map(|g| (g.id, g.pre.clone()))?,
            Level::GroupAfter => group().map(|g| (g.id, g.post.clone()))?,
        })
    }
    /// Level of the target node.
    /// The group whose graph is shown.
    pub fn group_shown(&self) -> Option<&GradeGroup> {
        let (owner, _) = self.target_node().filter(|_| matches!(self.level(), Level::GroupBefore | Level::GroupAfter))?;
        self.f.p.groups.iter().find(|g| g.id == owner)
    }
    pub fn level(&self) -> Level {
        let Some((owner, n)) = self.target_node() else { return Level::Clip };
        if self.seq().is_some_and(|s| s.id == owner) {
            return Level::Timeline;
        }
        match self.f.p.groups.iter().find(|g| g.id == owner) {
            Some(g) if g.post.as_ref().is_some_and(|x| x.node(n).is_some()) => Level::GroupAfter,
            Some(_) => Level::GroupBefore,
            None => Level::Clip,
        }
    }
    /// Addresses of windows carry no node: find it.
    pub fn settle(&self, o: Obj) -> Obj {
        match o {
            Obj::Window(0, _, w) => {
                let Some(s) = self.seq() else { return o };
                let find = |owner: Id, g: &Grade| g.nodes.iter().find(|n| n.windows.iter().any(|x| x.id == w)).map(|n| Obj::Window(owner, n.id, w));
                let clips = s.tracks().flat_map(|t| t.clips.iter()).filter_map(|c| c.grade.as_ref().map(|g| (c.id, g)));
                let groups = self.f.p.groups.iter().flat_map(|g| g.pre.iter().chain(&g.post).map(move |x| (g.id, x)));
                clips.chain(s.grade.iter().map(|g| (s.id, g))).chain(groups).find_map(|(id, g)| find(id, g)).unwrap_or(o)
            }
            Obj::Clip(i) if self.seq().is_some_and(|s| s.id == i) => Obj::Timeline(i),
            // "node:12/1" and nodes that did not exist yet: the first one
            Obj::Node(k, n) if n <= 1 && !(n == 1 && self.grade_with(k, 1).is_some()) => {
                let first = |g: Option<&Arc<Grade>>| g.and_then(|g| g.nodes.first()).map_or(0, |n| n.id);
                let first = match self.clip_ref(k) {
                    Some(c) => first(c.grade.as_ref()),
                    None => first(grades_in(&self.f.p, self.f.seq.as_deref(), k).into_iter().next()),
                };
                Obj::Node(k, first)
            }
            o => o,
        }
    }
    /// Address of a node. The first one is "node:12/1" whatever its id is, so that the address is the same before and after the first change
    /// of a clip has made the node.
    pub fn node_addr(&self, owner: Id, node: Id) -> String {
        // (a group has two graphs: only ids tell their nodes apart)
        let g = match self.clip_ref(owner) {
            Some(c) => c.grade.as_ref(),
            None => self.seq().filter(|s| s.id == owner).and_then(|s| s.grade.as_ref()),
        };
        let is_first = node == 0 || g.is_some_and(|g| g.nodes.first().is_some_and(|n| n.id == node) && (node == 1 || g.node(1).is_none()));
        if is_first { format!("node:{owner}/1") } else { format!("node:{owner}/{node}") }
    }
    /// A node that was chosen before it existed is the first one once the first change has made it.
    pub(crate) fn adopt_nodes(&mut self) {
        let old = self.sub.to_vec();
        let new: Vec<Obj> = old.iter().map(|o| if matches!(o, Obj::Node(..)) { self.settle(o.clone()) } else { o.clone() }).collect();
        if new != old {
            self.sub.set(new);
        }
    }
    /// The node a part belongs to.
    pub fn node_of(&self, o: &Obj) -> Option<(Id, Id)> {
        let mut cur = Some(o.clone());
        while let Some(o) = cur {
            match self.settle(o) {
                Obj::Node(c, n) | Obj::Window(c, n, _) => return Some((c, n)),
                o => cur = o.parent(),
            }
        }
        None
    }
    /// The same part in another clip: node by number, then label, else the last one; windows by number; parameters and curves by name (G-07).
    pub fn same_part(&self, o: &Obj, c: &Clip) -> Option<Obj> {
        let (owner, n) = self.node_of(o)?;
        if owner == c.id || self.seq().is_some_and(|s| s.id == owner) {
            return Some(o.clone());
        }
        let m = match_node(self.grade_with(owner, n)?, n, c.grade.as_deref())?;
        let at = |a: &str| -> Option<Arc<str>> {
            let tail = a.find(['.', '[']).map(|i| &a[i..])?;
            Some(format!("{}{}", self.node_addr(c.id, m), tail.split('[').next().unwrap_or("")).into())
        };
        Some(match o {
            Obj::Window(_, _, w) => {
                let i = self.node(owner, n)?.windows.iter().position(|x| x.id == *w)?;
                let w = c.grade.as_ref()?.node(m)?.windows.get(i).map(|w| w.id);
                w.map_or(Obj::Node(c.id, m), |w| Obj::Window(c.id, m, w))
            }
            Obj::Param(a) | Obj::Point(a, _) | Obj::Key(a, _) if a.starts_with("node:") => Obj::Param(at(a)?),
            _ => Obj::Node(c.id, m),
        })
    }
    /// `same_part` of a node for many clips: what it is compared with is looked up once.
    pub fn same_nodes<'a>(&'a self, owner: Id, node: Id, clips: impl Iterator<Item = &'a Obj> + 'a) -> impl Iterator<Item = Obj> + 'a {
        let from = self.grade_with(owner, node);
        let line = self.seq().is_some_and(|s| s.id == owner);
        clips.filter_map(move |o| {
            let Obj::Clip(i) = o else { return None };
            let c = self.clip_ref(*i)?;
            if owner == c.id || line {
                return Some(Obj::Node(owner, node));
            }
            Some(Obj::Node(c.id, match_node(from?, node, c.grade.as_deref())?))
        })
    }
    /// The nodes that edits of the desk change: the target node first, then the same node of every other target clip.
    pub fn target_nodes(&self) -> Vec<Obj> {
        let Some((owner, n)) = self.target_node() else { return vec![] };
        let held = self.pinned();
        if !held.is_empty() {
            return held;
        }
        if self.seq().is_some_and(|q| q.album) {
            return crate::photo_parts::changed(self, owner, n);
        }
        let mut v = vec![Obj::Node(owner, n)];
        let lead = self.clip_ref(owner).cloned();
        let Some(lead) = lead else { return v };
        for c in self.target_clips().into_iter().filter(|c| c.id != lead.id && self.is_video(c.id)) {
            let m = match lead.grade.as_deref() {
                Some(g) => match_node(g, n, c.grade.as_deref()),
                None => c.grade.as_ref().and_then(|g| g.nodes.first()).map(|n| n.id),
            };
            v.push(Obj::Node(c.id, m.unwrap_or(0)));
        }
        v
    }
    pub fn is_video(&self, clip: Id) -> bool {
        if self.sel.len() > 8 {
            return self.place(clip).is_some_and(|x| x.0 == TrackKind::Video);
        }
        self.seq().is_some_and(|s| s.video.iter().any(|t| t.index_of(clip).is_some()))
    }
    /// Why the target is the target (G-05).
    pub fn target_why(&self) -> Why {
        let n = self.ids(Kind::Clip).len();
        match n {
            0 if self.sel.is_empty() && self.clip_under_playhead().is_some() => Why::UnderPlayhead,
            0 => Why::None,
            1 if self.clip_follows() => Why::Following,
            1 if !self.held => Why::Current,
            n => Why::Selected(n),
        }
    }
    /// No clip of the target is visible at the playhead (G-06).
    pub fn off_screen(&self) -> bool {
        let v = self.target_clips();
        !v.is_empty() && !v.iter().any(|c| c.contains(self.f.t))
    }
    /// Parameters of an object at the playhead, also of nodes of the timeline and of groups.
    pub fn param_ref(&self, o: &Obj, audio: bool) -> Option<ParamRef<'_>> {
        if let Obj::Job(i) = o {
            return Some(ParamRef { schema: schemas::job(), set: &self.job(*i)?.params, t: Time::ZERO });
        }
        if let Obj::CompNode(c, n) = o {
            let n = self.comp_node(*c, *n)?;
            return Some(ParamRef { schema: n.schema()?, set: &n.params, t: self.comp_time(*c) });
        }
        let seq = self.seq()?;
        let settled = if matches!(o, Obj::Node(_, 0 | 1)) { self.settle(o.clone()) } else { o.clone() };
        let o = &settled;
        if let Obj::Node(owner, n) = o {
            if self.clip_ref(*owner).is_none() {
                let t = if seq.id == *owner { self.f.t } else { self.target_clip().map_or(self.f.t, |c| c.local_time(self.f.t)) };
                let Some(node) = self.node(*owner, *n) else {
                    return (*n == 0 && seq.id == *owner).then(|| ParamRef { schema: schemas::node(), set: crate::params::empty(), t });
                };
                return Some(ParamRef { schema: node.schema(), set: &node.params, t });
            }
        }
        match o {
            // one that is a composition has what that publishes
            Obj::Transition(i, e) if self.clip_ref(*i).and_then(|c| if *e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }).is_some_and(|x| x.comp != 0) => {
                let c = self.clip_ref(*i)?;
                let x = if *e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }?;
                pn_model::transition::schema(&self.f.p, x).filter(|s| !s.defs.is_empty()).map(|schema| crate::params::ParamRef { schema, set: &x.params, t: c.local_time(self.f.t) })
            }
            Obj::Clip(i) | Obj::Node(i, _) | Obj::Transition(i, _) => crate::params::of_clip(self.clip_ref(*i)?, o, self.f.t, audio),
            // of a composition as effect: what it offers
            Obj::Fx(_, f) if find_fx(seq, *f).is_some_and(|e| e.kind == "comp") => {
                let e = find_fx(seq, *f)?;
                let at = seq.video.iter().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == *f)).map_or(self.f.t, |c| c.local_time(self.f.t));
                pn_model::links::fx_schema(&self.f.p, e).filter(|s| !s.defs.is_empty()).map(|schema| crate::params::ParamRef { schema, set: &e.params, t: at })
            }
            _ => crate::params::lookup(seq, o, self.f.t, audio),
        }
    }
}
/// Node of `to` that corresponds to node `n` of `from`: same number, then same label, else the last.
fn match_node(from: &Grade, n: Id, to: Option<&Grade>) -> Option<Id> {
    let to = to?;
    let i = from.nodes.iter().position(|x| x.id == n);
    let label = from.node(n).map(|x| x.label.as_str()).unwrap_or("");
    i.and_then(|i| to.nodes.get(i)).or_else(|| to.nodes.iter().find(|x| !label.is_empty() && x.label == label)).or_else(|| to.nodes.last()).map(|x| x.id)
}
