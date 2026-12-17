//! Grade graphs. Edges point from a node to its inputs; 0 is the graph source.
use super::primitives::fresh_grade;
use super::transaction::{all_or_nothing, in_place};
use crate::model::*;
use crate::params::ParamSet;
use pn_base::*;
use std::collections::HashMap;
use std::sync::Arc;

/// Node spacing in the graph editor.
pub(super) const GRID: [f32; 2] = [160.0, 110.0];

fn mixes(k: NodeType) -> bool {
    matches!(k, NodeType::Parallel | NodeType::Layer)
}
/// Most RGB inputs a node takes.
pub(crate) fn max_inputs(k: NodeType) -> usize {
    match k {
        NodeType::Parallel | NodeType::Layer => 32,
        NodeType::Combiner => 3,
        _ => 1,
    }
}
fn word(k: NodeType) -> &'static str {
    match k {
        NodeType::Corrector => "corrector",
        NodeType::Parallel => "parallel mixer",
        NodeType::Layer => "layer mixer",
        NodeType::Splitter => "splitter",
        NodeType::Combiner => "combiner",
        NodeType::Fx => "effect node",
        NodeType::Transform => "color space transform",
        NodeType::Compound => "compound node",
    }
}
/// Every node after all of its inputs (nodes that do not reach the output included); None when the graph has a cycle.
pub fn topo_order(g: &Grade) -> Option<Vec<Id>> {
    let at: HashMap<Id, usize> = g.nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let deps = |i: usize| g.nodes[i].inputs.iter().chain([&g.nodes[i].key_in]).filter_map(|id| at.get(id).copied());
    // 0 new, 1 open, 2 done; an explicit stack because files may hold very long chains
    let (mut state, mut out, mut stack) = (vec![0u8; g.nodes.len()], Vec::with_capacity(g.nodes.len()), vec![]);
    for root in 0..g.nodes.len() {
        stack.push(root);
        while let Some(&i) = stack.last() {
            if state[i] == 0 {
                state[i] = 1;
                for d in deps(i) {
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
                    out.push(g.nodes[i].id);
                }
            }
        }
    }
    Some(out)
}
pub(super) fn check_unlocked(p: &Project, seq: Id, clip: Id) -> Result<()> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    let (t, _, _) = s.find(clip).with_context(|| format!("no clip with id {clip}"))?;
    ensure!(!t.locked, "track {} is locked: unlock it to edit it", s.track_label(t.id));
    Ok(())
}
/// Where a grade is stored. Ids are unique in a project, so the owner's id says what it is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Slot {
    Clip,
    Timeline,
    Before(usize),
    After(usize),
}
/// Which graph of its owner is meant; only a group has two.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GraphOf {
    /// The one that holds this node; when none does (0 is none): the one before the clips.
    Node(Id),
    /// The one after the clips, whatever it holds.
    After,
    /// The graph inside of this compound node or layer (0: the first graph) where no node that is named tells it (`compound::in_graph`).
    In(Id),
}
impl From<Id> for GraphOf {
    fn from(n: Id) -> GraphOf {
        GraphOf::Node(n)
    }
}
/// The graph of `owner` (a clip of `seq`, a timeline or a group) that is meant.
fn slot(p: &Project, seq: Id, owner: Id, of: GraphOf) -> Result<Slot> {
    if p.seq(seq).is_some_and(|s| s.clip(owner).is_some()) {
        return Ok(Slot::Clip);
    }
    if p.seq(owner).is_some() {
        return Ok(Slot::Timeline);
    }
    let i = p.groups.iter().position(|g| g.id == owner).with_context(|| format!("no clip, timeline or group with id {owner}"))?;
    let after = match of {
        GraphOf::Node(n) | GraphOf::In(n) => n != 0 && p.groups[i].post.as_ref().is_some_and(|g| g.node(n).is_some()),
        GraphOf::After => true,
    };
    Ok(if after { Slot::After(i) } else { Slot::Before(i) })
}
/// The graph of `owner` that is meant, as it is.
pub fn graph_of(p: &Project, seq: Id, owner: Id, of: GraphOf) -> Option<Arc<Grade>> {
    match slot(p, seq, owner, of).ok()? {
        Slot::Clip => p.seq(seq)?.clip(owner)?.grade.clone(),
        Slot::Timeline => p.seq(owner)?.grade.clone(),
        Slot::Before(i) => p.groups[i].pre.clone(),
        Slot::After(i) => p.groups[i].post.clone(),
    }
}
/// Runs f on the grade of a clip, a timeline or a group, creating a default one-corrector grade when missing.
pub fn mutate_grade<R>(p: &mut Project, seq: Id, owner: Id, f: impl FnOnce(&mut Grade) -> Result<R>) -> Result<R> {
    mutate_graph(p, seq, owner, 0, f)
}
/// Outlines are drawn with a limited number of corners; those that a file brought along stay as they are.
fn check_outlines(g: &Grade, before: &HashMap<Id, usize>) -> Result<()> {
    for w in g.nodes.iter().flat_map(|n| &n.windows) {
        let (n, most, what) = match w.kind {
            WindowType::Polygon => (w.points.len(), MAX_POLYGON, "corners"),
            WindowType::Bezier => (w.points.len() / 3, MAX_BEZIER, "points"),
            _ => continue,
        };
        ensure!(
            n <= most || before.get(&w.id).is_some_and(|b| *b >= w.points.len()),
            "an outline has at most {most} {what}, this one has {n}: simplify it"
        );
    }
    Ok(())
}
/// What of a node is another kind of photographs, and what it is of: highlights and shadows leave white and black where they are, the colour mixer leaves no hem,
/// exposure and contrast turn no hue, vibrance spares skin, a key goes by what is seen, curves of hue know the hue of what is very bright, tones are changed as they are seen.
const OF_PHOTOS: [(&str, &[&str]); 7] = [
    ("keep_ends", &["highlights", "shadows"]),
    ("slice_even", &["slice_red", "slice_skin", "slice_yellow", "slice_green", "slice_cyan", "slice_blue", "slice_magenta", "slice_purple"]),
    ("keep_hue", &["exposure", "contrast"]),
    ("spare_skin", &["color_boost"]),
    ("qual_seen", &["qual_on", "qual_mode", "qual_hue", "qual_sat", "qual_lum"]),
    ("hue_bright", &[]),
    ("tone_seen", &["highlights", "shadows", "whites", "blacks"]),
];
fn uses(n: &Node, (kind, of): (&str, &[&str])) -> bool {
    let c = &n.curves;
    of.iter().any(|k| !n.params.is_default(k)) || kind == "hue_bright" && [&c.hue_hue, &c.hue_sat, &c.hue_lum, &c.lum_sat, &c.sat_sat, &c.sat_lum].iter().any(|c| !c.is_empty())
}
/// What a node does that is new, and comes with its values (an edit of another program): of every kind that photographs have now.
pub fn as_photographs(n: &mut Node) -> Result<()> {
    if n.kind == NodeType::Corrector {
        for x in OF_PHOTOS.into_iter().filter(|x| uses(n, *x)).map(|x| x.0).collect::<Vec<_>>() {
            n.params.set_f(crate::schemas::node(), x, 1.0)?
        }
    }
    Ok(())
}
/// Values that do not say of which kind they are (a preset of a node that 0.7 kept): of those that photographs had then, which it gave them when they were put onto one.
pub fn as_in_07(n: &mut Node) -> Result<()> {
    if n.kind == NodeType::Corrector && OF_PHOTOS.iter().all(|x| n.params.is_default(x.0)) {
        for x in OF_PHOTOS.into_iter().filter(|x| ["keep_ends", "slice_even", "keep_hue", "spare_skin"].contains(&x.0) && uses(n, *x)).map(|x| x.0).collect::<Vec<_>>() {
            n.params.set_f(crate::schemas::node(), x, 1.0)?
        }
    }
    Ok(())
}
thread_local! {
    static COPIED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// What `f` puts into graphs of photographs is copied from nodes and looks as it does there: of the kind that those have.
pub fn as_copies<R>(f: impl FnOnce() -> R) -> R {
    struct Was(bool);
    impl Drop for Was {
        fn drop(&mut self) {
            COPIED.set(self.0)
        }
    }
    let _was = Was(COPIED.replace(true));
    f()
}
/// What a node had before (`had`: its number, and the place in `OF_PHOTOS`) looks as it did. `copied`: what is new has come with its kind.
fn of_photos(g: &mut Grade, had: &[(Id, usize)], copied: bool) -> Result<()> {
    for n in g.nodes.iter_mut().filter(|n| n.kind == NodeType::Corrector) {
        for (i, (kind, of)) in OF_PHOTOS.iter().enumerate() {
            match (had.contains(&(n.id, i)), uses(n, (kind, of))) {
                (false, true) if !copied => n.params.set_f(crate::schemas::node(), kind, 1.0)?,
                // (nothing is left of it)
                (true, false) => n.params.reset(kind),
                _ => {}
            }
        }
    }
    Ok(())
}
/// `mutate_grade` on the graph of `owner` that contains a node (a group has two), or that is meant otherwise.
pub fn mutate_graph<R>(p: &mut Project, seq: Id, owner: Id, of: impl Into<GraphOf>, f: impl FnOnce(&mut Grade) -> Result<R>) -> Result<R> {
    let at = slot(p, seq, owner, of.into())?;
    if at == Slot::Clip {
        check_unlocked(p, seq, owner)?;
        let heard = p.seq(seq).and_then(|s| s.find(owner)).is_some_and(|f| f.0.kind == TrackKind::Audio);
        ensure!(!heard, "clip:{owner} is sound: a grade is of a picture");
    }
    let old = match at {
        Slot::Clip => p.seq(seq).and_then(|s| s.clip(owner)).and_then(|c| c.grade.clone()),
        Slot::Timeline => p.seq(owner).and_then(|s| s.grade.clone()),
        Slot::Before(i) => p.groups[i].pre.clone(),
        Slot::After(i) => p.groups[i].post.clone(),
    };
    let next_id = p.next_id;
    let mut g = match old {
        Some(g) => Grade::clone(&g),
        // a grade in place of the angle's begins with what is seen
        None => match (at == Slot::Clip)
            .then(|| p.seq(seq)?.clip(owner).filter(|c| c.angle_grade == AngleGrade::Replace).and_then(|c| super::angle_grade(p, c)))
            .flatten()
        {
            Some(g) => fresh_grade(p, &g),
            None => default_grade(p),
        },
    };
    let points: HashMap<Id, usize> = g.nodes.iter().flat_map(|n| &n.windows).map(|w| (w.id, w.points.len())).collect();
    let album = p.seq(seq).is_some_and(|s| s.album);
    let had: Vec<(Id, usize)> = g.nodes.iter().filter(|_| album).flat_map(|n| (0..OF_PHOTOS.len()).filter(|i| uses(n, OF_PHOTOS[*i])).map(|i| (n.id, i))).collect();
    let r = f(&mut g).and_then(|r| check_outlines(&g, &points).map(|_| r)).inspect_err(|_| p.next_id = next_id)?;
    if album {
        of_photos(&mut g, &had, COPIED.get())?
    }
    let g = Some(Arc::new(g));
    match at {
        Slot::Clip => {
            let c = p.clip_mut(seq, owner)?;
            // what is graded is seen
            (c.grade, c.grade_off) = (g, false);
        }
        Slot::Timeline => p.seq_mut(owner)?.grade = g,
        Slot::Before(i) => p.groups[i].pre = g,
        Slot::After(i) => p.groups[i].post = g,
    }
    Ok(r)
}
/// The project with one node of a grade off: what is seen without it. Nothing is edited, so locks do not matter.
pub fn without_node(p: &Project, seq: Id, owner: Id, node: Id) -> Result<Project> {
    let mut q = p.clone();
    let at = slot(&q, seq, owner, node.into())?;
    let g = match at {
        Slot::Clip => &mut q.clip_mut(seq, owner)?.grade,
        Slot::Timeline => &mut q.seq_mut(owner)?.grade,
        Slot::Before(i) => &mut q.groups[i].pre,
        Slot::After(i) => &mut q.groups[i].post,
    };
    let there = g.as_mut().is_some_and(|g| Arc::make_mut(g).set_enabled(node, false));
    ensure!(there && node != 0, "no node with id {node} in this grade");
    Ok(q)
}
/// The project whose grade ends at a node: its picture is what comes out of it.
pub fn at_node(p: &Project, seq: Id, owner: Id, node: Id) -> Result<Project> {
    let mut q = p.clone();
    let at = slot(&q, seq, owner, node.into())?;
    let g = match at {
        Slot::Clip => &mut q.clip_mut(seq, owner)?.grade,
        Slot::Timeline => &mut q.seq_mut(owner)?.grade,
        Slot::Before(i) => &mut q.groups[i].pre,
        Slot::After(i) => &mut q.groups[i].post,
    };
    let g = g.as_mut().filter(|g| node != 0 && g.nodes.iter().any(|n| n.id == node)).with_context(|| format!("no node with id {node} in this grade"))?;
    *g = Arc::new(super::compound::ending(g, node));
    Ok(q)
}
/// One graph after the other: what reads the source of `b` reads the output of `a`.
pub fn chain(a: &Grade, b: &Grade) -> Grade {
    // (one graph each: what reads 0 inside a compound node reads what goes into that)
    let a = &*super::compound::flat(a);
    let mut g = super::compound::flat(b).into_owned();
    if a.output == 0 {
        return g;
    }
    for n in &mut g.nodes {
        n.inputs.iter_mut().filter(|i| **i == 0).for_each(|i| *i = a.output);
        // a node without a connection reads the source too
        if n.inputs.is_empty() {
            n.inputs.push(a.output);
        }
    }
    if g.output == 0 {
        g.output = a.output;
    }
    g.nodes.splice(0..0, a.nodes.iter().cloned());
    g
}
/// The grade a clip is shown with: that of its group before its own, its own, that of its group after it.
pub fn effective_grade(p: &Project, c: &Clip) -> Option<Arc<Grade>> {
    let group = if c.group == 0 { None } else { p.groups.iter().find(|g| g.id == c.group) };
    let Some(g) = group.filter(|g| g.pre.is_some() || g.post.is_some()) else { return c.own_grade().cloned() };
    let mut all = c.own_grade().map(|g| Grade::clone(g)).unwrap_or_default();
    if let Some(pre) = &g.pre {
        all = chain(pre, &all);
    }
    if let Some(post) = &g.post {
        let own = all.pipeline.clone();
        all = chain(&all, post);
        all.pipeline = own;
    }
    Some(Arc::new(all))
}
/// Clips of one group share a grade before and one after their own. Returns the group.
pub fn group_clips(p: &mut Project, seq: Id, clips: &[Id], group: Option<Id>, name: &str) -> Result<Id> {
    all_or_nothing(p, |p| {
        ensure!(!clips.is_empty(), "no clips to group");
        for c in clips {
            check_unlocked(p, seq, *c)?;
            ensure!(
                p.seq(seq).and_then(|s| s.find(*c)).is_some_and(|f| f.0.kind == TrackKind::Video),
                "only clips on video tracks have a grade"
            );
        }
        let id = match group {
            Some(g) => p.groups.iter().find(|x| x.id == g).map(|x| x.id).with_context(|| format!("no group with id {g}"))?,
            None => {
                let id = p.new_id();
                let name = if name.is_empty() { format!("Group {}", p.groups.len() + 1) } else { name.into() };
                p.groups.push(GradeGroup { id, name, ..Default::default() });
                id
            }
        };
        let left: Vec<Id> = clips.iter().filter_map(|c| p.seq(seq)?.clip(*c)).map(|c| c.group).filter(|g| *g != id).collect();
        for c in clips {
            p.clip_mut(seq, *c)?.group = id;
        }
        // a group that lost its last clip disappears, as it does when its clips are taken out
        let used = in_use(p);
        p.groups.retain(|g| !left.contains(&g.id) || used.contains(&g.id));
        Ok(id)
    })
}
/// Takes clips out of their groups; a group without clips in any timeline disappears.
pub fn ungroup_clips(p: &mut Project, seq: Id, clips: &[Id]) -> Result<()> {
    all_or_nothing(p, |p| {
        for c in clips {
            check_unlocked(p, seq, *c)?;
            p.clip_mut(seq, *c)?.group = 0;
        }
        drop_empty_groups(p);
        Ok(())
    })
}
/// Groups of clips, and of photos that are in no album now.
pub(super) fn in_use(p: &Project) -> std::collections::HashSet<Id> {
    let kept = p.media.values().filter_map(|m| m.photo.as_ref()).map(|c| c.group);
    // (each timeline asked once whether it is read: one that is read meanwhile keeps its groups)
    let parts = p.sequences.parted();
    let mut used: std::collections::HashSet<Id> = parts.read.iter().flat_map(|(_, s)| s.tracks().flat_map(|t| t.clips.iter().map(|c| c.group))).chain(kept).collect();
    // (a timeline that is not read uses a group where its text says so: none is read for it)
    let more: Vec<Id> = p.groups.iter().map(|g| g.id).filter(|g| !used.contains(g) && parts.unread_have(&[&format!("\"group\": {g},"), &format!("\"group\": {g}\n")])).collect();
    used.extend(more);
    used
}
fn drop_empty_groups(p: &mut Project) {
    let used = in_use(p);
    p.groups.retain(|g| used.contains(&g.id));
}
/// What the group of each clip does becomes a part of its own grade (of every version of it), and the clip leaves the group: it is seen as it was. Returns
/// the clips that had a group, and of these those whose own grade was switched off: it stays off, and what it did to the transform goes.
pub fn collapse_groups(p: &mut Project, seq: Id, clips: &[Id]) -> Result<(Vec<Id>, Vec<Id>)> {
    all_or_nothing(p, |p| {
        let (mut out, mut off) = (vec![], vec![]);
        for id in clips {
            let Some(c) = p.seq(seq).and_then(|s| s.clip(*id)).filter(|c| c.group != 0).cloned() else { continue };
            check_unlocked(p, seq, *id)?;
            out.push(*id);
            let Some(g) = p.groups.iter().find(|g| g.id == c.group && (g.pre.is_some() || g.post.is_some())).cloned() else {
                p.clip_mut(seq, *id)?.group = 0;
                continue;
            };
            let hidden = c.grade.is_some() && c.own_grade().is_none();
            if hidden {
                off.push(*id)
            }
            let around = |own: Option<&Grade>| -> Grade {
                let mut all = own.cloned().unwrap_or_default();
                let name = all.name.clone();
                if let Some(pre) = &g.pre {
                    all = chain(pre, &all)
                }
                if let Some(post) = &g.post {
                    let own = all.pipeline.clone();
                    all = chain(&all, post);
                    all.pipeline = own
                }
                Grade { name, ..all }
            };
            let in_use = match (&c.grade, hidden) {
                (Some(own), true) => {
                    let mut x = Grade::clone(own);
                    x.switch_off();
                    x.pipeline = ColorPipeline::default();
                    Some(x)
                }
                (own, _) => own.as_deref().cloned(),
            };
            let grade = fresh_grade(p, &around(in_use.as_ref()));
            let versions: Vec<Arc<Grade>> = c.versions.iter().map(|v| Arc::new(fresh_grade(p, &around(Some(v))))).collect();
            let c = p.clip_mut(seq, *id)?;
            (c.grade, c.grade_off, c.versions, c.group) = (Some(Arc::new(grade)), false, versions, 0);
        }
        drop_empty_groups(p);
        Ok((out, off))
    })
}
/// Gives clips a copy of their group (its nodes with new ids), so that it is theirs alone. A group in which no other clip is, is theirs already and
/// stays. `name`: of the copy, when there is one group. Returns the group, its copy and the clips, for each that was copied.
pub fn split_groups(p: &mut Project, seq: Id, clips: &[Id], name: &str) -> Result<Vec<(Id, Id, Vec<Id>)>> {
    all_or_nothing(p, |p| {
        let mut of: Vec<(Id, Vec<Id>)> = vec![];
        for c in clips {
            check_unlocked(p, seq, *c)?;
            let g = p.seq(seq).and_then(|s| s.clip(*c)).with_context(|| format!("no clip {c}"))?.group;
            match of.iter_mut().find(|x| x.0 == g) {
                Some(x) => x.1.push(*c),
                None if g != 0 => of.push((g, vec![*c])),
                None => {}
            }
        }
        // (of timelines that are not read, those whose text names the group)
        of.retain(|(g, own)| p.sequences.naming("group", *g).flat_map(|s| s.tracks()).flat_map(|t| &t.clips).any(|c| c.group == *g && !own.contains(&c.id)));
        ensure!(name.is_empty() || of.len() < 2, "the clips are in {} groups: one name is not enough for their copies", of.len());
        let mut out = vec![];
        for (g, own) in of {
            let Some(old) = p.groups.iter().find(|x| x.id == g).cloned() else { continue };
            let name = match name {
                "" => (2..).map(|n| format!("{} {n}", old.name)).find(|n| !p.groups.iter().any(|x| x.name == *n)).unwrap_or_default(),
                n => n.to_string(),
            };
            let copy = |p: &mut Project, x: &Option<Arc<Grade>>| x.as_ref().map(|x| Arc::new(fresh_grade(p, x)));
            let (pre, post) = (copy(p, &old.pre), copy(p, &old.post));
            let id = p.new_id();
            let versions = old.versions.iter().map(|v| GroupVersion { name: v.name.clone(), pre: copy(p, &v.pre), post: copy(p, &v.post) }).collect();
            let mut fx = old.fx.clone();
            fx.iter_mut().for_each(|e| super::primitives::fresh_fx(p, e));
            p.groups.push(GradeGroup { id, name, pre, post, versions, version: old.version.clone(), fx, white: old.white, by_ai: old.by_ai.clone() });
            for c in &own {
                p.clip_mut(seq, *c)?.group = id
            }
            out.push((g, id, own))
        }
        Ok(out)
    })
}
/// One corrector node.
pub fn default_grade(p: &mut Project) -> Grade {
    let id = p.new_id();
    Grade { nodes: vec![Node { id, ..Default::default() }], output: id, ..Default::default() }
}
pub fn set_param(p: &mut Project, seq: Id, clip: Id, f: impl FnOnce(&mut ParamSet) -> Result<()>) -> Result<()> {
    check_unlocked(p, seq, clip)?;
    let mut v = p.clip_mut(seq, clip)?.video.clone();
    f(&mut v)?;
    p.clip_mut(seq, clip)?.video = v;
    Ok(())
}
/// The same node with its keyframes, and those of its windows, `by` later.
pub fn node_later(n: &Node, by: Time) -> Node {
    let mut n = n.clone();
    n.params.map_key_times(|t| t + by);
    n.windows.iter_mut().for_each(|w| w.params.map_key_times(|t| t + by));
    if !n.shared.is_empty() {
        n.shared_at += by
    }
    n
}
/// Deep copy with fresh node ids onto each clip (audio clips in the list are skipped). `from`: where the keyframes of `g` count from (`Clip::key_origin` of
/// the clip it was taken from); they keep their distance from the head. None: they stay at the times they have. What covers somebody in a clip stays in it, and
/// what covers somebody in the one that the grade is of does not come along: it would lie where somebody was there.
pub fn set_grade(p: &mut Project, seq: Id, clips: &[Id], g: &Grade, from: Option<Time>) -> Result<()> {
    ensure!(topo_order(g).is_some(), "the grade has a cycle");
    let g = &*super::without_covers(g);
    in_place(p, seq, |e| {
        let sel: Vec<_> = e.select(clips, false)?.into_iter().filter(|s| s.tr.0 != TrackKind::Audio).collect();
        ensure!(!sel.is_empty(), "audio clips have no grade: select a video clip");
        for s in sel {
            let mut g = fresh_grade(e.p, g);
            let by = from.map_or(Time::ZERO, |f| e.c(s.tr, s.i).key_origin - f);
            if by.0 != 0 {
                g.nodes.iter_mut().for_each(|n| *n = node_later(n, by));
            }
            if let Some(own) = &e.c(s.tr, s.i).grade {
                super::keep_covers(&mut g, own)
            }
            e.cm(s.tr, s.i).grade = Some(Arc::new(g));
        }
        Ok(())
    })
}
/// The grade of a clip is taken away, but for what covers somebody in it.
pub fn reset_grade(p: &mut Project, seq: Id, clip: Id) -> Result<()> {
    let was = p.clip_mut(seq, clip)?.grade.take();
    let Some(own) = was.filter(|g| g.nodes.iter().any(super::is_cover)) else { return Ok(()) };
    let mut g = default_grade(p);
    super::keep_covers(&mut g, &own);
    p.clip_mut(seq, clip)?.grade = Some(Arc::new(g));
    Ok(())
}

// ------------------------------------------------------------------ graph edits
fn check_node(g: &Grade, id: Id) -> Result<()> {
    ensure!(id == 0 || g.node(id).is_some(), "no node with id {id} in this grade");
    Ok(())
}
/// Points everything that reads `from` (except `not`) at `to`.
fn rewire(g: &mut Grade, from: Id, to: Id, not: &[Id]) {
    for n in g.nodes.iter_mut().filter(|n| !not.contains(&n.id)) {
        n.inputs.iter_mut().filter(|i| **i == from).for_each(|i| *i = to);
    }
    if g.output == from {
        g.output = to;
    }
}
/// The node (or source) the branch ending at `id` starts from.
fn upstream(g: &Grade, id: Id) -> Id {
    let (mut id, mut hops) = (id, 0);
    while let Some(n) = g.node(id) {
        let first = n.inputs.first().copied().unwrap_or(0);
        hops += 1;
        if !mixes(n.kind) || hops > g.nodes.len() {
            return first;
        }
        id = first;
    }
    0
}
fn insert(g: &mut Grade, mut n: Node, after: Id, mixer: Option<NodeType>, mixer_id: Id) -> Result<()> {
    check_node(g, after)?;
    let at = g.node(after).map_or([-GRID[0], 0.0], |a| a.pos);
    let make_room = |g: &mut Grade| g.nodes.iter_mut().filter(|x| x.pos[0] > at[0]).for_each(|x| x.pos[0] += GRID[0]);
    let id = n.id;
    let Some(kind) = mixer else {
        make_room(g);
        (n.inputs, n.pos) = (vec![after], [at[0] + GRID[0], at[1]]);
        rewire(g, after, id, &[]);
        g.nodes.push(n);
        return Ok(());
    };
    n.inputs = vec![upstream(g, after)];
    n.pos = [at[0].max(0.0), at[1] + GRID[1]];
    while g.nodes.iter().any(|x| x.pos == n.pos) {
        n.pos[1] += GRID[1];
    }
    let is_mixer = |x: &Node| x.kind == kind && (x.id == after || after != 0 && x.inputs.contains(&after));
    if let Some(m) = g.nodes.iter_mut().find(|x| is_mixer(x)) {
        ensure!(m.inputs.len() < max_inputs(kind), "a {} takes at most {} inputs", word(kind), max_inputs(kind));
        m.inputs.push(id);
    } else {
        make_room(g);
        rewire(g, after, mixer_id, &[]);
        // the new branch reads what `after` reads, not the mixer
        g.nodes.push(Node { id: mixer_id, kind, inputs: vec![after, id], pos: [at[0].max(0.0) + GRID[0], at[1]], ..Default::default() });
    }
    g.nodes.push(n);
    Ok(())
}
/// after = node id (0 = source). Serial by default; parallel/layer create or extend a mixer. Downstream is rewired.
pub fn add_node(p: &mut Project, seq: Id, clip: Id, kind: NodeType, after: Id, parallel: bool, layer: bool) -> Result<Id> {
    add_node_in(p, seq, clip, after.into(), kind, after, parallel, layer)
}
/// The same in a graph that is said: behind its source (0) there may be nothing that tells it.
#[allow(clippy::too_many_arguments)]
pub fn add_node_in(p: &mut Project, seq: Id, clip: Id, of: GraphOf, kind: NodeType, after: Id, parallel: bool, layer: bool) -> Result<Id> {
    all_or_nothing(p, |p| {
        ensure!(!(parallel && layer), "choose parallel or layer, not both");
        let (id, mixer_id) = (p.new_id(), p.new_id());
        let mixer = if parallel { Some(NodeType::Parallel) } else { layer.then_some(NodeType::Layer) };
        super::compound::in_graph(p, seq, clip, of, &[after], |g| insert(g, Node { id, kind, ..Default::default() }, after, mixer, mixer_id))?;
        Ok(id)
    })
}
/// A node that reads `input` (0 = the source) and is read by nothing yet.
pub fn add_free_node(p: &mut Project, seq: Id, clip: Id, of: GraphOf, kind: NodeType, input: Id, pos: [f32; 2]) -> Result<Id> {
    all_or_nothing(p, |p| {
        let id = p.new_id();
        super::compound::in_graph(p, seq, clip, of, &[input], |g| {
            check_node(g, input)?;
            let inputs = vec![input; if kind == NodeType::Combiner { 3 } else { 1 }];
            g.nodes.push(Node { id, kind, inputs, pos, ..Default::default() });
            Ok(())
        })?;
        Ok(id)
    })
}
/// The label of a node that is there for its key alone: the second range of a mask of a photo (colour beside light). It lies before the mask, changes nothing, and is the mask's `key_in`.
pub const SECOND_RANGE: &str = "Second range";
/// Removes a node and reconnects its readers to its input. Removing the only node of a mixer branch removes the branch; a mixer left
/// with one input disappears.
pub fn remove_node(p: &mut Project, seq: Id, clip: Id, node: Id) -> Result<()> {
    if graph_of(p, seq, clip, node.into()).is_some_and(|g| super::compound::is_layer(&g, node)) {
        // a layer goes with its graph
        return mutate_graph(p, seq, clip, node, |g| {
            g.nodes.retain(|n| n.id != node);
            super::compound::put(g, node, Grade::default());
            Ok(())
        });
    }
    super::compound::in_graph(p, seq, clip, node.into(), &[node], |g| {
        let n = g.node(node).filter(|_| node != 0).with_context(|| format!("no node with id {node} in this grade"))?.clone();
        let up = n.inputs.first().copied().unwrap_or(0);
        let forks = up == 0 || g.nodes.iter().any(|x| x.id != node && x.inputs.contains(&up));
        let mut thinned = vec![];
        for x in g.nodes.iter_mut().filter(|x| x.id != node) {
            if mixes(x.kind) && forks && !mixes(n.kind) && x.inputs.contains(&node) {
                x.inputs.retain(|i| *i != node);
                thinned.push(x.id);
            }
            if x.key_in == node {
                x.key_in = 0;
            }
        }
        rewire(g, node, up, &[]);
        g.nodes.retain(|x| x.id != node);
        for m in thinned {
            let Some(left) = g.node(m).filter(|x| x.inputs.len() < 2).map(|x| x.inputs.first().copied().unwrap_or(0)) else { continue };
            g.nodes.iter_mut().filter(|x| x.key_in == m).for_each(|x| x.key_in = 0);
            rewire(g, m, left, &[]);
            g.nodes.retain(|x| x.id != m);
        }
        // (what was there for its key alone goes with it)
        if let Some(k) = g.node(n.key_in).filter(|k| k.label == SECOND_RANGE && !g.nodes.iter().any(|x| x.key_in == k.id)) {
            let (k, up) = (k.id, k.inputs.first().copied().unwrap_or(0));
            rewire(g, k, up, &[]);
            g.nodes.retain(|x| x.id != k)
        }
        Ok(())
    })
}
/// from = 0 is the source, to = 0 the graph output. Rejects cycles. input_index grows mixers when one past the end.
/// key = connect to key_in instead (from = 0 disconnects it).
pub fn connect_node(p: &mut Project, seq: Id, clip: Id, from: Id, to: Id, input_index: usize, key: bool) -> Result<()> {
    connect_node_in(p, seq, clip, if to == 0 { from } else { to }.into(), from, to, input_index, key)
}
/// The same in a graph that is said: between its source and its output there may be nothing that tells it.
#[allow(clippy::too_many_arguments)]
pub fn connect_node_in(p: &mut Project, seq: Id, clip: Id, of: GraphOf, from: Id, to: Id, input_index: usize, key: bool) -> Result<()> {
    super::compound::in_graph(p, seq, clip, of, &[from, to], |g| connect(g, from, to, input_index, key))
}
fn connect(g: &mut Grade, from: Id, to: Id, input_index: usize, key: bool) -> Result<()> {
    check_node(g, from)?;
    check_node(g, to)?;
    if to == 0 {
        ensure!(!key, "the graph output has no key input");
        g.output = from;
        return Ok(());
    }
    let n = g.node_mut(to).context("node vanished")?;
    if key {
        ensure!(matches!(n.kind, NodeType::Corrector | NodeType::Fx), "a {} has no key input", word(n.kind));
        n.key_in = from;
    } else {
        let (len, max, kind) = (n.inputs.len(), max_inputs(n.kind), n.kind);
        ensure!(
            input_index <= len && input_index < max,
            "a {} has {len} of at most {max} inputs: index {input_index} is out of range",
            word(kind)
        );
        if input_index == len { n.inputs.push(from) } else { n.inputs[input_index] = from }
    }
    ensure!(topo_order(g).is_some(), "this connection would make a cycle");
    Ok(())
}
/// Takes a wire away: a mixer loses the input, other nodes read the source again, the graph output shows the source.
pub fn disconnect_node(p: &mut Project, seq: Id, clip: Id, to: Id, input_index: usize, key: bool) -> Result<()> {
    disconnect_node_in(p, seq, clip, to.into(), to, input_index, key)
}
/// The same in a graph that is said.
pub fn disconnect_node_in(p: &mut Project, seq: Id, clip: Id, of: GraphOf, to: Id, input_index: usize, key: bool) -> Result<()> {
    super::compound::in_graph(p, seq, clip, of, &[to], |g| {
        check_node(g, to)?;
        if to == 0 {
            g.output = 0;
            return Ok(());
        }
        let n = g.node_mut(to).context("node vanished")?;
        if key {
            n.key_in = 0;
        } else {
            ensure!(input_index < n.inputs.len(), "node {to} has {} inputs: index {input_index} is out of range", n.inputs.len());
            if mixes(n.kind) && n.inputs.len() > 1 {
                n.inputs.remove(input_index);
            } else {
                n.inputs[input_index] = 0;
            }
        }
        Ok(())
    })
}
/// A connection of a graph: what is read (0 = the source), who reads it (0 = the output), at which of its inputs, or as its key.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Wire {
    pub from: Id,
    pub to: Id,
    pub input: usize,
    pub key: bool,
}
/// All connections of a graph.
pub fn wires(g: &Grade) -> Vec<Wire> {
    let read = g.nodes.iter().flat_map(|n| n.inputs.iter().enumerate().map(|(input, from)| Wire { from: *from, to: n.id, input, key: false }));
    let keys = g.nodes.iter().filter(|n| n.key_in != 0).map(|n| Wire { from: n.key_in, to: n.id, input: 0, key: true });
    read.chain(keys).chain([Wire { from: g.output, to: 0, input: 0, key: false }]).collect()
}
/// What is said of a wire that a node goes onto.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct On {
    pub from: Option<Id>,
    pub to: Option<Id>,
    pub input: Option<usize>,
}
/// "node 5 (input 1)", and what is no node.
fn end(id: Id, input: Option<usize>) -> String {
    match (id, input) {
        (0, Some(_)) => "the output".into(),
        (0, None) => "the source".into(),
        (n, Some(i)) => format!("node {n} (input {i})"),
        (n, None) => format!("node {n}"),
    }
}
/// What a node reads, for the choice.
fn reads(g: &Grade, to: Id) -> String {
    let list = match g.node(to) {
        Some(n) => n.inputs.iter().enumerate().map(|(i, f)| format!("{} (input {i})", end(*f, None))).collect::<Vec<_>>().join(", "),
        None => end(g.output, None),
    };
    format!("{} reads {list}", if to == 0 { "the output".into() } else { end(to, None) })
}
/// The wire that is meant, in a graph that `node` was taken off the wires of. Several fit: the one of the chain that the node stood in, or that ends where it
/// reads (`was`: the graph before); where that says nothing it is refused with the choice. Nothing is said: the last one, into the output.
fn wire_meant(g: &Grade, was: &Grade, node: Id, on: On) -> Result<Wire> {
    let all: Vec<Wire> = wires(g).into_iter().filter(|w| !w.key && w.to != node).collect();
    if (on.from, on.to) == (None, None) {
        ensure!(on.input.is_none(), "input is of the node that reads: say which one with to");
        return Ok(Wire { from: g.output, to: 0, input: 0, key: false });
    }
    let fits: Vec<Wire> = all.into_iter().filter(|w| on.from.is_none_or(|f| f == w.from) && on.to.is_none_or(|t| t == w.to) && on.input.is_none_or(|i| i == w.input)).collect();
    if let [w] = fits[..] {
        return Ok(w);
    }
    let Some(to) = on.to else {
        let from = on.from.unwrap_or(0);
        ensure!(!fits.is_empty(), "nothing reads {}: it has no wire to stand on", end(from, None));
        bail!("{} is read by {}: say which wire with to", end(from, None), fits.iter().map(|w| end(w.to, Some(w.input))).collect::<Vec<_>>().join(", "))
    };
    ensure!(!fits.is_empty(), "there is no such wire: {}", reads(g, to));
    // the chain of the node itself
    let mark = if wires(was).iter().any(|w| !w.key && w.from == node) { node } else { was.node(node).and_then(|n| n.inputs.first().copied()).unwrap_or(0) };
    let own: Vec<Wire> = fits.into_iter().filter(|w| was.node(to).and_then(|n| n.inputs.get(w.input)).is_some_and(|f| mark != 0 && comes_through(was, *f, mark))).collect();
    match own[..] {
        [w] => Ok(w),
        _ => bail!("{}: say which wire with input or from", reads(g, to)),
    }
}
/// The picture of `id` comes through `node`.
fn comes_through(g: &Grade, id: Id, node: Id) -> bool {
    let (mut todo, mut seen) = (vec![id], vec![]);
    while let Some(i) = todo.pop() {
        if i == node {
            return true;
        }
        if !seen.contains(&i) {
            seen.push(i);
            todo.extend(g.node(i).into_iter().flat_map(|n| n.inputs.iter().copied()));
        }
    }
    false
}
/// Moves a node onto a wire: what read it reads its input instead, then it stands on the wire that is meant, which is returned.
pub fn insert_on(p: &mut Project, seq: Id, clip: Id, node: Id, on: On) -> Result<Wire> {
    let named = [node, on.from.unwrap_or(0), on.to.unwrap_or(0)];
    super::compound::in_graph(p, seq, clip, node.into(), &named, |g| {
        for id in [node, on.from.unwrap_or(0), on.to.unwrap_or(0)] {
            check_node(g, id)?;
        }
        ensure!(node != 0 && on.from != Some(node) && on.to != Some(node), "a node cannot be put between itself");
        let n = g.node(node).context("node vanished")?;
        ensure!(max_inputs(n.kind) == 1, "a {} cannot be put on a wire", word(n.kind));
        let up = n.inputs.first().copied().unwrap_or(0);
        let was = g.clone();
        rewire(g, node, up, &[]);
        let w = wire_meant(g, &was, node, on)?;
        g.node_mut(node).context("node vanished")?.inputs = vec![w.from];
        if w.to == 0 {
            g.output = node;
        } else {
            g.node_mut(w.to).context("node vanished")?.inputs[w.input] = node;
        }
        ensure!(topo_order(g).is_some(), "this connection would make a cycle");
        Ok(w)
    })
}
/// The same on a wire that is said altogether: between `from` and input `input_index` of `to` (0 = the graph output).
pub fn insert_node(p: &mut Project, seq: Id, clip: Id, node: Id, from: Id, to: Id, input_index: usize) -> Result<()> {
    insert_on(p, seq, clip, node, On { from: Some(from), to: Some(to), input: Some(input_index) }).map(drop)
}
/// The earlier connections that are gone: neither there nor through what stands between now (nodes that were not there before, and `moved`).
pub fn cut(before: &Grade, after: &Grade, moved: &[Id]) -> Vec<Wire> {
    let (old, new) = (wires(before), wires(after));
    // (the inputs of a mixer that lost one have moved up)
    let shorter = |to: Id| before.node(to).zip(after.node(to)).is_some_and(|(b, a)| a.inputs.len() < b.inputs.len());
    let count = |v: &[Wire], w: &Wire| v.iter().filter(|x| (x.from, x.to, x.key) == (w.from, w.to, w.key)).count();
    let between = |id: Id| moved.contains(&id) || before.node(id).is_none();
    let through = |w: &Wire| {
        let start = if w.to == 0 { Some(after.output) } else { after.node(w.to).and_then(|n| n.inputs.get(w.input).copied()) };
        let (mut todo, mut seen) = (start.into_iter().collect::<Vec<Id>>(), vec![]);
        while let Some(i) = todo.pop() {
            if i == w.from {
                return true;
            }
            if i != 0 && between(i) && !seen.contains(&i) {
                seen.push(i);
                todo.extend(after.node(i).into_iter().flat_map(|n| n.inputs.iter().copied()));
            }
        }
        false
    };
    old.iter().copied().filter(|w| !(new.contains(w) || shorter(w.to) && count(&new, w) >= count(&old, w) || !w.key && through(w))).collect()
}
/// Takes nodes off their wires: what read them reads their input instead. They stay in the graph with everything they have, read by nothing (but as
/// keys), until they are put onto a wire again (`insert_node`).
pub fn extract_nodes(p: &mut Project, seq: Id, clip: Id, nodes: &[Id]) -> Result<()> {
    ensure!(!nodes.is_empty(), "no nodes to take out");
    super::compound::in_graph(p, seq, clip, nodes[0].into(), nodes, |g| {
        for node in nodes {
            check_node(g, *node)?;
            let n = g.node(*node).context("the graph itself is no node")?;
            ensure!(max_inputs(n.kind) == 1, "a {} cannot be taken off its wires: remove it", word(n.kind));
            let up = n.inputs.first().copied().unwrap_or(0);
            rewire(g, *node, up, &[*node]);
        }
        Ok(())
    })
}
/// Two nodes change places: each reads what the other read, and is read by whoever read the other. What they do, and their keys, go with them.
pub fn swap_nodes(p: &mut Project, seq: Id, clip: Id, a: Id, b: Id) -> Result<()> {
    super::compound::in_graph(p, seq, clip, a.into(), &[a, b], |g| {
        ensure!(a != b, "a node cannot change places with itself");
        for id in [a, b] {
            check_node(g, id)?;
            let n = g.node(id).context("the graph itself is no node")?;
            ensure!(max_inputs(n.kind) == 1, "a {} cannot change its place: it joins branches", word(n.kind));
        }
        let to = |id: Id| if id == a { b } else if id == b { a } else { id };
        g.nodes.iter_mut().for_each(|n| n.inputs.iter_mut().for_each(|i| *i = to(*i)));
        g.output = to(g.output);
        let place = |g: &Grade, id: Id| g.node(id).map(|n| (n.inputs.clone(), n.pos)).unwrap_or_default();
        let (x, y) = (place(g, a), place(g, b));
        for (id, (inputs, pos)) in [(a, y), (b, x)] {
            let n = g.node_mut(id).context("node vanished")?;
            (n.inputs, n.pos) = (inputs, pos);
        }
        ensure!(topo_order(g).is_some(), "these nodes cannot change places: one of them has its key from behind the other");
        Ok(())
    })
}
/// What of a node is put onto another one.
#[derive(Clone, Debug, Default)]
pub struct NodeParts {
    /// Parameters. None: all of them.
    pub params: Option<Vec<String>>,
    pub curves: bool,
    pub lut: bool,
    pub windows: bool,
    pub keys: super::KeyGroups,
}
/// Settings of a node (keyframes counted from the head of its clip) onto another node of its kind, whose clip has its head at `origin`.
/// `KeyGroups::Without`: the values at the head; `Only`: what is animated, everything else stays.
pub fn copy_to_node(to: &mut Node, from: &Node, parts: &NodeParts, origin: Time, window_ids: &[Id]) -> Result<()> {
    use super::KeyGroups as K;
    ensure!(to.kind == from.kind && to.fx == from.fx, "the nodes are of different kinds");
    crate::copies::of(from.id, to.id);
    let s = to.schema();
    let mut src = node_later(from, origin);
    let chosen: Vec<String> = match &parts.params {
        Some(v) => v.clone(),
        None => src.params.iter().chain(to.params.iter()).map(|v| v.id.to_string()).collect(),
    };
    for id in chosen.iter().filter(|i| *i != crate::shapes::CURVES) {
        let moves = src.params.animated(id);
        match parts.keys {
            K::Only if !moves => continue,
            K::Without if moves => src.params.clear_keys(s, id, origin),
            _ => (),
        }
        let off = src.params.is_off(id);
        to.params.adopt(id, &src.params, id);
        if off {
            to.params.set_off(s, id, true)?;
        }
    }
    if parts.curves {
        to.curves = src.curves.clone();
        // with their keys, or as they are at the head
        to.shapes = src.shapes.clone();
        to.params.adopt(crate::shapes::CURVES, &src.params, crate::shapes::CURVES);
        if parts.keys == K::Without && to.params.animated(crate::shapes::CURVES) {
            let (a, b, k) = src.curves_between(origin);
            to.curves = if k < 0.5 { a.clone() } else { b.clone() };
            to.shapes.clear();
            to.params.reset(crate::shapes::CURVES);
        }
    }
    // values are of the kind that they have there (unless some of the same are left that are of another)
    if to.kind == NodeType::Corrector {
        for (kind, of) in OF_PHOTOS {
            let comes = of.iter().any(|k| chosen.iter().any(|c| c == k) && !src.params.is_default(k)) || kind == "hue_bright" && parts.curves && uses(&src, (kind, of));
            if comes && !of.iter().any(|k| !chosen.iter().any(|c| c == k) && !to.params.is_default(k)) {
                to.params.adopt(kind, &src.params, kind)
            }
        }
    }
    if chosen.iter().any(|c| c == "qual_mode") || parts.params.is_none() {
        to.strokes = src.strokes.clone();
    }
    if chosen.iter().any(|c| c == "warp_mix") || parts.params.is_none() {
        to.warp = src.warp.clone();
    }
    if parts.lut {
        (to.lut, to.lut_mix) = (src.lut.clone(), src.lut_mix);
    }
    if parts.windows {
        to.windows = src.windows.iter().zip(window_ids).map(|(w, id)| Window { id: *id, ..w.clone() }).collect();
        if parts.keys == K::Without {
            for w in &mut to.windows {
                if w.params.animated(crate::shapes::POINTS) {
                    w.points = w.points_at(origin).into_owned();
                    w.shapes.clear();
                    w.params.reset(crate::shapes::POINTS);
                }
                let moves: Vec<String> = w.params.iter().filter(|v| v.keys.is_some()).map(|v| v.id.to_string()).collect();
                moves.iter().for_each(|id| w.params.clear_keys(crate::schemas::window(), id, origin));
            }
        }
    }
    Ok(())
}
/// Copies of nodes with new ids. References between the copied nodes follow the copies, others stay when they still exist in the graph.
/// With `after`, the last copy in processing order takes over the readers of that node and the first one reads it.
pub fn paste_nodes(p: &mut Project, seq: Id, clip: Id, nodes: &[Node], pos: &[[f32; 2]], after: Option<Id>) -> Result<Vec<Id>> {
    paste_nodes_in(p, seq, clip, after.unwrap_or(0).into(), nodes, pos, after)
}
/// The same in a graph that is said: copies that stay free are behind nothing that tells it.
pub fn paste_nodes_in(p: &mut Project, seq: Id, clip: Id, of: GraphOf, nodes: &[Node], pos: &[[f32; 2]], after: Option<Id>) -> Result<Vec<Id>> {
    as_copies(|| paste_copies(p, seq, clip, of, nodes, pos, after))
}
fn paste_copies(p: &mut Project, seq: Id, clip: Id, of: GraphOf, nodes: &[Node], pos: &[[f32; 2]], after: Option<Id>) -> Result<Vec<Id>> {
    all_or_nothing(p, |p| {
        ensure!(!nodes.is_empty(), "no nodes to paste");
        let map: HashMap<Id, Id> = nodes.iter().map(|n| (n.id, p.new_id())).collect();
        map.iter().for_each(|(a, b)| crate::copies::of(*a, *b));
        let mut copies = nodes.to_vec();
        for n in &mut copies {
            // (a node that covers somebody is a node like others where it is pasted)
            n.hides.clear();
            n.windows.iter_mut().for_each(|w| w.id = p.new_id());
        }
        // what stands inside a copied compound node goes into the copy of it, with its wires; the rest into the graph that is meant
        let (deep, mut copies): (Vec<Node>, Vec<Node>) = copies.into_iter().partition(|n| map.contains_key(&n.inside));
        ensure!(!copies.is_empty(), "no nodes to paste");
        let deep: Vec<Node> = deep
            .into_iter()
            .map(|mut n| {
                let to = |i: Id| map.get(&i).copied().unwrap_or(0);
                (n.id, n.inside, n.output, n.key_in) = (to(n.id), to(n.inside), to(n.output), to(n.key_in));
                n.inputs.iter_mut().for_each(|i| *i = to(*i));
                n
            })
            .collect();
        for n in copies.iter_mut() {
            n.output = map.get(&n.output).copied().unwrap_or(0);
        }
        let ids = super::compound::in_graph(p, seq, clip, of, &[after.unwrap_or(0)], |g| {
            let to = |g: &Grade, id: Id| map.get(&id).copied().unwrap_or(if g.node(id).is_some() { id } else { 0 });
            let ids: Vec<Id> = copies.iter().map(|n| map[&n.id]).collect();
            let at = after.and_then(|a| g.node(a)).map(|n| n.pos);
            for (i, n) in copies.iter_mut().enumerate() {
                n.id = map[&n.id];
                n.key_in = to(g, n.key_in);
                let ins: Vec<Id> = n.inputs.iter().map(|x| to(g, *x)).collect();
                n.inputs = ins;
                n.pos = pos.get(i).copied().unwrap_or_else(|| match at {
                    Some(a) => [a[0] + GRID[0] * (i + 1) as f32, a[1]],
                    None => [n.pos[0] + 24.0, n.pos[1] + 24.0],
                });
            }
            if let Some(after) = after {
                check_node(g, after)?;
                let inside = |id: &Id| ids.contains(id);
                // heads read nothing of the copies, the tail is read by none of them
                let tail =
                    copies.iter().rev().find(|n| !copies.iter().any(|m| m.inputs.contains(&n.id))).map_or(ids[ids.len() - 1], |n| n.id);
                rewire(g, after, tail, &[]);
                for n in copies.iter_mut().filter(|n| n.inputs.iter().all(|i| !map.values().any(|v| v == i))) {
                    n.inputs.iter_mut().filter(|i| !inside(i)).for_each(|i| *i = after);
                }
                let room = GRID[0] * copies.len() as f32;
                let x0 = at.map_or(0.0, |a| a[0]);
                g.nodes.iter_mut().filter(|x| x.pos[0] > x0).for_each(|x| x.pos[0] += room);
            }
            g.nodes.extend(copies);
            ensure!(topo_order(g).is_some(), "this would make a cycle");
            Ok(ids)
        })?;
        if !deep.is_empty() {
            mutate_graph(p, seq, clip, GraphOf::Node(ids[0]), |g| {
                g.nodes.extend(deep);
                Ok(())
            })?;
        }
        Ok(ids)
    })
}
