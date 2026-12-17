//! One node in several clips (color-shared-nodes): every place it stands in has the same settings, name and keyframes, and a change in one of them is a change
//! in all. Each place has its own id, position, wires and switch, and windows with ids of their own. There is no list of them beside the clips: nodes that
//! say the same `Node::shared` are one, so what is cut and pasted, also into another project, finds its own again. A node that comes to one that is there
//! already (a clip is copied, a grade is applied) takes what that one is; nothing is changed by what comes. They are nodes of clips and of their versions:
//! elsewhere (groups, timelines, versions that a source shares, stills) the link goes and the node stays as it is.
use super::grade::{check_unlocked, mutate_grade, node_later};
use super::refit::grade_into;
use crate::*;
use pn_base::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

type Frame = (u32, u32);
/// What a node is wherever it stands: without its place, its switch and the ids, its keyframes counted from where they began to be shared.
fn content(n: &Node) -> Node {
    let mut x = node_later(n, Time::ZERO - n.shared_at);
    (x.id, x.pos, x.inputs, x.key_in, x.enabled, x.held) = (0, [0.0; 2], vec![], 0, true, false);
    x.windows.iter_mut().zip(1..).for_each(|(w, i)| w.id = i);
    // (whom it covers in a clip it covers in no other one)
    x.hides.clear();
    x
}
/// A node becomes what another one is, in its own place.
fn become_one(n: &mut Node, c: &Node, mut id: impl FnMut() -> Id) {
    let mut x = node_later(c, n.shared_at);
    x.windows.iter_mut().enumerate().for_each(|(i, w)| w.id = n.windows.get(i).map_or_else(&mut id, |o| o.id));
    (x.id, x.pos, x.key_in, x.enabled, x.held) = (n.id, n.pos, n.key_in, n.enabled, n.held);
    x.hides = std::mem::take(&mut n.hides);
    x.inputs = std::mem::take(&mut n.inputs);
    *n = x
}
fn fitted(c: &Node, from: Frame, to: Frame) -> Node {
    if from == to { c.clone() } else { grade_into(&Grade { nodes: vec![c.clone()], ..Default::default() }, from, to).nodes.pop().unwrap_or_default() }
}
/// A node that is its own again: what it looks like stays.
fn own(n: &mut Node) {
    n.shared.clear();
    (n.shared_at, n.locked) = (Time::ZERO, false)
}
fn has_shared(g: &Grade) -> bool {
    g.nodes.iter().any(|n| !n.shared.is_empty())
}
fn left_out(g: &mut Arc<Grade>) {
    if has_shared(g) {
        Arc::make_mut(g).nodes.iter_mut().for_each(own)
    }
}
/// A grade whose nodes are its own: as it is kept outside of the clips.
pub fn own_nodes(g: &Grade) -> Grade {
    let mut g = g.clone();
    g.nodes.iter_mut().for_each(own);
    g
}
fn graphs(c: &Clip) -> impl Iterator<Item = &Arc<Grade>> {
    c.grade.iter().chain(&c.versions)
}
fn places(c: &Clip) -> impl Iterator<Item = &Node> {
    graphs(c).flat_map(|g| &g.nodes).filter(|n| !n.shared.is_empty())
}
/// Why a node cannot be shared.
fn refused(n: &Node) -> Result<()> {
    let what = || if n.label.is_empty() { format!("node {}", n.id) } else { format!("node '{}'", n.label) };
    ensure!(matches!(n.kind, NodeType::Corrector | NodeType::Fx | NodeType::Transform), "{} mixes what is connected to it, which is of its own graph: correctors, effects and transforms can be shared", what());
    ensure!(!n.params.has_links() && n.windows.iter().all(|w| !w.params.has_links()), "{} has a parameter that is linked to something of its clip: a shared node has none, remove the link first", what());
    ensure!(n.windows.iter().all(|w| w.outline.is_none()), "{} has a window that is the outline of a subject in its clip: a shared node has none, put the window on a node of the clip", what());
    Ok(())
}
/// After an edit: what was changed of a shared node in one clip is changed in all. Where the edit changed it in several clips, and not all in the same way, it is a node
/// of each of those alone, as it was made there, and stays what it was in the others: they are returned. Refused with `locks`: a change of one that is locked.
pub fn spread_nodes(before: &Project, p: &mut Project, locks: bool) -> Result<Vec<super::Parted>> {
    // where the link has no meaning
    outside(before, p);
    let same = |a: &SequenceRef| before.sequences.get(&a.id).is_some_and(|b| Arc::ptr_eq(a, b));
    // (only a clip that the edit made or changed brings a change of a node with it)
    let changed = |s: &SequenceRef, t: &TrackRef| match before.sequences.get(&s.id).and_then(|b| b.track(t.id)) {
        Some(old) if Arc::ptr_eq(old, t) => false,
        Some(old) => clips_apart(&old.clips, &t.clips).2.iter().any(|c| places(c).next().is_some()),
        None => t.clips.iter().any(|c| places(c).next().is_some()),
    };
    let touched = |s: &SequenceRef| !same(s) && s.video.iter().any(|t| changed(s, t));
    if !p.sequences.changed(&before.sequences).any(touched) {
        return Ok(vec![]);
    }
    // as they were: every place, and the first one of each in a timeline of a size
    let mut was: HashMap<(Id, &str), (&Node, &Clip, Frame)> = HashMap::new();
    let mut donor: HashMap<&str, Vec<(&Node, Frame)>> = HashMap::new();
    for s in before.sequences.values() {
        for c in s.video.iter().flat_map(|t| &t.clips) {
            for n in places(c) {
                let frame = (s.width, s.height);
                was.entry((n.id, &n.shared)).or_insert((n, c, frame));
                let d = donor.entry(&n.shared).or_default();
                if d.iter().all(|x| x.1 != frame) {
                    d.push((n, frame))
                }
            }
        }
    }
    let mut now: BTreeMap<String, (Node, Frame)> = BTreeMap::new();
    let mut come: HashSet<(Id, String)> = HashSet::new();
    let mut became: BTreeMap<String, Vec<(Id, Id, Id, Node, Frame)>> = BTreeMap::new();
    for s in p.sequences.values().filter(|s| !same(s)) {
        let frame = (s.width, s.height);
        for c in s.video.iter().flat_map(|t| &t.clips) {
            for n in places(c) {
                let Some((o, oc, f)) = was.get(&(n.id, n.shared.as_str())) else {
                    // the first one is what they are, if there was none
                    if !donor.contains_key(n.shared.as_str()) && !now.contains_key(&n.shared) {
                        refused(n)?;
                        now.insert(n.shared.clone(), (content(n), frame));
                    }
                    come.insert((n.id, n.shared.clone()));
                    continue;
                };
                let (a, b) = (content(o), content(n));
                if a == b {
                    continue;
                }
                // what a timeline of another size, or another speed, does to the keyframes of one clip is no change of the node
                if *f != frame || (oc.speed, oc.reverse, oc.freeze) != (c.speed, c.reverse, c.freeze) || oc.remap != c.remap {
                    come.insert((n.id, n.shared.clone()));
                    continue;
                }
                let only_lock = Node { locked: a.locked, ..b.clone() } == a;
                ensure!(!(locks && o.locked && n.locked) || only_lock, "the shared node '{}' cannot be changed while its lock is on: grade_node op=lock with on: false unlocks it, op=unlink makes it a node of its clip alone", o.label);
                refused(n)?;
                became.entry(n.shared.clone()).or_default().push((s.id, c.id, n.id, b, frame));
            }
        }
    }
    let mut parted: Vec<super::Parted> = vec![];
    for (u, l) in became {
        let Some((_, _, _, n, f)) = l.last().cloned() else { continue };
        if l.iter().all(|x| x.3 == n || fitted(&x.3, x.4, f) == n) {
            now.insert(u, (n, f));
            continue;
        }
        for (sid, cid, nid, n, _) in l {
            let c = p.clip_mut(sid, cid)?;
            for g in c.grade.iter_mut().chain(&mut c.versions).filter(|g| g.nodes.iter().any(|n| n.id == nid && n.shared == u)) {
                Arc::make_mut(g).nodes.iter_mut().filter(|n| n.id == nid && n.shared == u).for_each(own)
            }
            let one = super::Parted { timeline: sid, clip: cid, name: n.label, node: true };
            if !parted.contains(&one) {
                parted.push(one)
            }
        }
    }
    if now.is_empty() && come.is_empty() {
        return Ok(parted);
    }
    // what each is in a timeline of a size
    let of = |u: &str, frame: Frame| -> Option<Node> {
        if let Some((n, f)) = now.get(u) {
            return Some(fitted(n, *f, frame));
        }
        let d = donor.get(u)?;
        d.iter().find(|x| x.1 == frame).or(d.first()).map(|(n, f)| fitted(&content(n), *f, frame))
    };
    let names: HashSet<&str> = now.keys().map(|u| &**u).chain(come.iter().map(|x| &*x.1)).collect();
    let mut next = p.next_id;
    let mut id = || {
        next = next.max(1) + 1;
        next - 1
    };
    let ids: Vec<Id> = p.sequences.keys().copied().collect();
    for sid in ids {
        let s = &p.sequences[&sid];
        let frame = (s.width, s.height);
        let fit: HashMap<&str, Node> = names.iter().filter_map(|u| Some((*u, of(u, frame)?))).collect();
        let off = |n: &Node| fit.get(n.shared.as_str()).is_some_and(|d| (now.contains_key(&n.shared) || come.contains(&(n.id, n.shared.clone()))) && content(n) != *d);
        let todo: Vec<(usize, usize)> = s.video.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().map(move |(i, c)| (t, i, c))).filter(|(_, _, c)| places(c).any(off)).map(|x| (x.0, x.1)).collect();
        if todo.is_empty() {
            continue;
        }
        let s = p.seq_mut(sid)?;
        for (t, i) in todo {
            let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[t]).clips[i]);
            for g in c.grade.iter_mut().chain(&mut c.versions).filter(|g| g.nodes.iter().any(off)) {
                for n in Arc::make_mut(g).nodes.iter_mut().filter(|n| off(n)) {
                    become_one(n, &fit[n.shared.as_str()], &mut id)
                }
            }
        }
    }
    p.next_id = p.next_id.max(next);
    Ok(parted)
}
/// Nodes of groups, timelines, sources and stills are their own.
fn outside(before: &Project, p: &mut Project) {
    if p.groups.iter().any(|g| g.graphs().any(|g| has_shared(g))) {
        p.groups.iter_mut().flat_map(|g| g.graphs_mut()).for_each(left_out)
    }
    if p.stills.iter().any(|s| has_shared(&s.grade)) {
        p.stills.iter_mut().for_each(|s| left_out(&mut s.grade))
    }
    let m: Vec<Id> = p.media.iter().filter(|(_, m)| m.grades.iter().any(|g| has_shared(g))).map(|x| *x.0).collect();
    for id in m {
        if let Some(m) = p.media.get_mut(&id) {
            Arc::make_mut(m).grades.iter_mut().for_each(left_out)
        }
    }
    // (a timeline that is not read is as this version wrote it: without)
    let t: Vec<Id> = p.sequences.changed(&before.sequences).filter(|s| s.grade.as_ref().is_some_and(|g| has_shared(g))).map(|s| s.id).collect();
    for id in t {
        if let Ok(s) = p.seq_mut(id) {
            s.grade.iter_mut().for_each(left_out)
        }
    }
    // (a clip whose grade is its source's: every clip of it has the node already)
    let mut c: Vec<(Id, usize, usize)> = vec![];
    for s in p.sequences.changed(&before.sequences) {
        let was = before.sequences.get(&s.id).filter(|b| !Arc::ptr_eq(s, b));
        if was.is_none() && before.sequences.contains_key(&s.id) {
            continue;
        }
        for (t, tr) in s.video.iter().enumerate() {
            // (what lay there is as it was left)
            let old = was.and_then(|b| b.track(tr.id)).map_or(&[][..], |o| &o.clips);
            let (from, _, new) = clips_apart(old, &tr.clips);
            c.extend(new.iter().enumerate().filter(|(_, c)| !c.shared.is_empty() && c.grade.as_ref().is_some_and(|g| has_shared(g))).map(|(i, _)| (s.id, t, from + i)))
        }
    }
    for (s, t, i) in c {
        if let Ok(s) = p.seq_mut(s) {
            let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[t]).clips[i]);
            c.grade.iter_mut().for_each(left_out)
        }
    }
}
fn node_in(p: &Project, seq: Id, clip: Id, node: Id) -> Result<Node> {
    let c = p.seq(seq).and_then(|s| s.clip(clip)).with_context(|| format!("no clip:{clip}: the nodes of clips are shared, a group is that already for its clips"))?;
    c.grade.as_ref().and_then(|g| g.node(node)).cloned().with_context(|| format!("no node {node} in clip:{clip}"))
}
fn of_source(c: &Clip) -> Result<()> {
    ensure!(c.shared.is_empty(), "clip:{} uses the version '{}' that its source shares, and all clips of it have its nodes: grade_version op=unshare makes it the clip's own first", c.id, c.shared);
    Ok(())
}
/// The shared node with a name.
pub fn shared_node(p: &Project, name: &str) -> Option<(Node, Frame)> {
    every(p).find(|(_, _, n)| sys::same_name(&n.label, name)).map(|(s, _, n)| (n.clone(), (s.width, s.height)))
}
fn every(p: &Project) -> impl Iterator<Item = (&Sequence, &Clip, &Node)> {
    p.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips).flat_map(move |c| places(c).map(move |n| (&**s, &**c, n))))
}
/// A name that no other shared node has.
pub fn check_shared_name(p: &Project, uid: &str, name: &str) -> Result<()> {
    ensure!(!name.is_empty(), "a shared node needs a name");
    ensure!(every(p).all(|(_, _, n)| n.shared == uid || !sys::same_name(&n.label, name)), "there is a shared node '{name}' already: grade_node op=share with shared: '{name}' puts it into clips");
    Ok(())
}
/// A node of a clip becomes one that other clips can have. Returns its name.
pub fn share_node(p: &mut Project, seq: Id, clip: Id, node: Id, name: &str) -> Result<String> {
    check_unlocked(p, seq, clip)?;
    of_source(p.seq(seq).and_then(|s| s.clip(clip)).with_context(|| format!("no clip:{clip}: the nodes of clips are shared, a group is that already for its clips"))?)?;
    let n = node_in(p, seq, clip, node)?;
    ensure!(n.shared.is_empty(), "node {node} of clip:{clip} is shared already: '{}'", n.label);
    refused(&n)?;
    let free = |x: &str| every(p).all(|(_, _, n)| !sys::same_name(&n.label, x));
    let name = if !name.is_empty() { name.to_string() } else { Some(n.label.clone()).filter(|l| !l.is_empty() && free(l)).or_else(|| (1..).map(|i| format!("Shared {i}")).find(|x| free(x))).unwrap_or_default() };
    let uid = new_uuid();
    check_shared_name(p, &uid, &name)?;
    let at = p.seq(seq).and_then(|s| s.clip(clip)).map_or(Time::ZERO, |c| c.key_origin);
    mutate_grade(p, seq, clip, |g| {
        let x = g.node_mut(node).context("no such node")?;
        (x.shared, x.shared_at, x.label) = (uid, at, name.clone());
        Ok(())
    })?;
    Ok(name)
}
/// Puts a shared node behind the last one of clips; one that has it already keeps its place. Returns the new nodes as (clip, node).
pub fn put_shared(p: &mut Project, seq: Id, clips: &[Id], n: &Node, from: Frame) -> Result<Vec<(Id, Id)>> {
    let mut out = vec![];
    for c in clips {
        check_unlocked(p, seq, *c)?;
        let s = p.seq(seq).with_context(|| format!("no timeline:{seq}"))?;
        let x = s.clip(*c).with_context(|| format!("no clip:{c}"))?.clone();
        let to = (s.width, s.height);
        of_source(&x)?;
        if x.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|m| m.shared == n.shared)) {
            continue;
        }
        let mut new = fitted(&Node { inputs: vec![0], ..node_later(n, x.key_origin - n.shared_at) }, from, to);
        (new.id, new.key_in, new.enabled, new.held) = (1, 0, true, false);
        // (in place of the empty node that a clip begins with)
        let blank = x.grade.is_none();
        mutate_grade(p, seq, *c, |_| Ok(()))?;
        let last = p.seq(seq).and_then(|s| s.clip(*c)).and_then(|c| c.grade.as_ref()).map_or(0, |g| g.output);
        let ids = super::grade::paste_nodes(p, seq, *c, &[new], &[], Some(last))?;
        ids.iter().for_each(|i| crate::copies::of(n.id, *i));
        if blank && last != 0 {
            super::grade::remove_node(p, seq, *c, last)?
        }
        out.extend(ids.into_iter().map(|i| (*c, i)))
    }
    Ok(out)
}
/// The node of one clip is its own again and looks as it did.
pub fn unlink_node(p: &mut Project, seq: Id, clip: Id, node: Id) -> Result<()> {
    check_unlocked(p, seq, clip)?;
    ensure!(!node_in(p, seq, clip, node)?.shared.is_empty(), "node {node} of clip:{clip} is not shared");
    mutate_grade(p, seq, clip, |g| g.node_mut(node).map(own).context("no such node"))
}
/// Locked: its settings cannot be changed, in no clip.
pub fn lock_node(p: &mut Project, seq: Id, clip: Id, node: Id, on: bool) -> Result<()> {
    check_unlocked(p, seq, clip)?;
    ensure!(!node_in(p, seq, clip, node)?.shared.is_empty(), "node {node} of clip:{clip} is not shared: only a shared node has a lock");
    mutate_grade(p, seq, clip, |g| {
        g.node_mut(node).context("no such node")?.locked = on;
        Ok(())
    })
}
/// A place where a shared node stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    pub timeline: Id,
    pub clip: Id,
    pub node: Id,
    /// The version of the clip it is in; None: the one in use.
    pub version: Option<String>,
}
/// Shared nodes, in the order in which they come, with every place.
pub fn shared_nodes(p: &Project) -> Vec<(Node, Vec<Use>)> {
    let mut out: Vec<(Node, Vec<Use>)> = vec![];
    for s in p.sequences.values() {
        for c in s.video.iter().flat_map(|t| &t.clips) {
            let now = c.grade.as_ref().map_or("", |g| &*g.name);
            // (what is kept of the version in use is not another place)
            let kept = c.versions.iter().filter(|v| !c.shared.is_empty() || c.grade.is_none() || !sys::same_name(&v.name, now)).map(|g| (g, Some(g.name.clone())));
            for (g, version) in c.grade.iter().map(|g| (g, None)).chain(kept) {
                for n in g.nodes.iter().filter(|n| !n.shared.is_empty()) {
                    let u = Use { timeline: s.id, clip: c.id, node: n.id, version: version.clone() };
                    match out.iter_mut().find(|x| x.0.shared == n.shared) {
                        Some(x) => x.1.push(u),
                        None => out.push((n.clone(), vec![u])),
                    }
                }
            }
        }
    }
    out
}
