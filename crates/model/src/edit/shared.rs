//! Versions of a grade that belong to the source (color-versions): every clip of it that uses one has the same grade, and a change in one of them is a change
//! in all. Each clip has nodes and windows with ids of its own; keyframes stand at the same frames of the source.
//!
//! Two things are never lost by that. What covers a face is its clip's own (`is_cover`): where it lies goes by how the clip shows its recording and when, so it is no
//! part of a version, and whatever becomes of the version it stays with its clip. And a step that changes clips of one version each in another way gives each of
//! them a grade of its own (`spread` says which): one grade cannot be several.
use super::grade::{check_unlocked, default_grade, node_later};
use super::primitives::fresh_grade;
use crate::*;
use pn_base::*;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

/// From the time of the keyframes of a clip to that of its source (as long as it plays at its speed).
fn base(c: &Clip) -> Time {
    c.src_in - c.key_origin
}
fn later(g: &Grade, by: Time) -> Grade {
    let mut g = g.clone();
    if by != Time::ZERO {
        g.nodes.iter_mut().for_each(|n| *n = node_later(n, by))
    }
    g
}
/// Nodes and windows numbered in their order: what ids they have says nothing.
pub(super) fn numbered(g: &Grade) -> Grade {
    let mut g = g.clone();
    let ids: BTreeMap<Id, Id> = g.nodes.iter().enumerate().map(|(i, n)| (n.id, i as Id + 1)).collect();
    g.map_ids(|i: Id| ids.get(&i).copied().unwrap_or(0));
    let mut w = g.nodes.len() as Id;
    for n in &mut g.nodes {
        for x in &mut n.windows {
            w += 1;
            x.id = w
        }
    }
    g
}
/// The label that a node gets that covers somebody or something (`privacy`) begins so. Up to 0.19.0 it was known by that.
pub const COVER: &str = "Privacy: ";
/// A node that covers a face, a plate or a screen, whatever it is called: its clip's own, whatever grade the clip shares, and no grade that goes to another clip takes it along.
pub fn is_cover(n: &Node) -> bool {
    !n.hides.is_empty()
}
/// A grade without its covers: what read one of them reads what that read.
pub fn without_covers(g: &Grade) -> Cow<'_, Grade> {
    let up: BTreeMap<Id, Id> = g.nodes.iter().filter(|n| is_cover(n)).map(|n| (n.id, n.inputs.first().copied().unwrap_or(0))).collect();
    if up.is_empty() {
        return Cow::Borrowed(g);
    }
    // (several behind each other; never more than there are)
    let to = |i: Id| (0..up.len()).fold(i, |i, _| up.get(&i).copied().unwrap_or(i));
    let mut g = g.clone();
    g.nodes.retain(|n| !up.contains_key(&n.id));
    g.output = to(g.output);
    for n in &mut g.nodes {
        n.inputs.iter_mut().for_each(|i| *i = to(*i));
        n.output = to(n.output);
        if up.contains_key(&n.key_in) {
            n.key_in = 0
        }
    }
    Cow::Owned(g)
}
/// A node takes the picture somewhere else, or shows it more than once: what lies on the picture before it lies elsewhere behind it. (One that is off can be turned on.)
pub fn moves_picture(n: &Node) -> bool {
    // effects that look at the whole frame and leave what is in it where it is
    const STAYS: &[&str] = &["mosaic", "noise_reduction", "flicker_removal", "dehaze", "chromatic_correction", "chromatic_aberration", "film_look", "dead_pixels", "dust", "depth", "haze", "jpeg_damage", "tilt_shift"];
    use schemas::fx_flags::{ANYWHERE, PIXELWISE};
    match n.kind {
        NodeType::Corrector => ["position", "zoom", "rotation", "pitch", "yaw", "flip_h", "flip_v"].iter().any(|k| !n.params.is_default(k)),
        NodeType::Fx => schemas::video_fx(&n.fx).is_none_or(|s| s.flags & (PIXELWISE | ANYWHERE) == 0 && !STAYS.contains(&s.id) || s.id == "prism"),
        _ => false,
    }
}
/// The covers of one grade in another that takes its place: those that are not there yet, and one that is there as it is now. They lie behind everything that is done to the picture; where that
/// moves it, and nothing did before them, in front of it all, so that they go with what they hide. A key that another node made is of their old place.
pub fn keep_covers(g: &mut Grade, from: &Grade) {
    let alone = |n: &Node| Node { id: 0, inputs: vec![], key_in: 0, inside: 0, pos: [0.0; 2], windows: n.windows.iter().map(|w| Window { id: 0, ..w.clone() }).collect(), ..n.clone() };
    let there: Vec<Node> = g.nodes.iter().filter(|n| is_cover(n)).map(alone).collect();
    let all = super::grade::topo_order(from).unwrap_or_else(|| from.nodes.iter().map(|n| n.id).collect());
    let new: Vec<&Node> = all.iter().filter_map(|i| from.node(*i)).filter(|n| is_cover(n) && !there.contains(&alone(n))).collect();
    // (nodes that the picture came through on its way to a cover)
    let moved = |n: &Node| {
        let (mut on, mut i) = (n.inputs.clone(), 0);
        while let Some(x) = on.get(i).copied() {
            i += 1;
            let Some(x) = from.node(x) else { continue };
            if !is_cover(x) && moves_picture(x) {
                return true;
            }
            x.inputs.iter().filter(|y| !on.contains(y)).copied().collect::<Vec<_>>().into_iter().for_each(|y| on.push(y))
        }
        false
    };
    // what reads the picture as it comes in reads the last one that lies in front
    let (moves, mut front) = (g.nodes.iter().any(moves_picture), 0);
    for n in &new {
        // (one that went off with its grade, in a version in which covers did)
        let on = n.held;
        let first = moves && !moved(n);
        let n = Node { enabled: n.enabled || on, held: n.held && !on, ..Node::clone(n) };
        // (the same one in another version of the clip)
        if let Some(x) = g.node_mut(n.id) {
            if is_cover(x) {
                *x = Node { inputs: x.inputs.clone(), key_in: x.key_in, inside: x.inside, pos: x.pos, ..n }
            }
            continue;
        }
        let id = n.id;
        let key_in = if new.iter().any(|x| x.id == n.key_in) { n.key_in } else { 0 };
        if first {
            let layers = g.layers.clone();
            for r in g.nodes.iter_mut().filter(|r| r.inside == 0 && !layers.contains(&r.id)) {
                if r.inputs.is_empty() {
                    r.inputs.push(0)
                }
                r.inputs.iter_mut().filter(|i| **i == front).for_each(|i| *i = id)
            }
            if g.output == front {
                g.output = id
            }
            let at = g.nodes.iter().map(|x| x.pos[0]).fold(super::grade::GRID[0], f32::min) - super::grade::GRID[0];
            g.nodes.push(Node { inputs: vec![front], key_in, inside: 0, pos: [at, 0.0], ..n });
            front = id;
            continue;
        }
        let at = g.nodes.iter().map(|x| x.pos[0]).fold(-super::grade::GRID[0], f32::max) + super::grade::GRID[0];
        g.nodes.push(Node { inputs: vec![g.output], key_in, inside: 0, pos: [at, 0.0], ..n });
        g.output = id
    }
}
/// A grade of a clip as a version of its source.
pub fn of_source(c: &Clip, g: &Grade, name: &str) -> Arc<Grade> {
    Arc::new(Grade { name: name.into(), ..numbered(&later(&without_covers(g), base(c))) })
}
/// A version of the source as a grade of a clip of it, with the covers that the clip has.
pub fn for_clip(p: &mut Project, c: &Clip, g: &Grade) -> Arc<Grade> {
    let mut g = fresh_grade(p, &later(&without_covers(g), Time::ZERO - base(c)));
    if let Some(own) = &c.grade {
        keep_covers(&mut g, own)
    }
    g.name = c.shared.clone();
    Arc::new(g)
}
/// The version that a clip uses has changed: its grade as that is now. What it had already keeps its number, so that whoever has the address of a node or a window still has it.
fn again(p: &mut Project, c: &Clip, g: &Grade) -> Arc<Grade> {
    let mut g = later(&without_covers(g), Time::ZERO - base(c));
    let own = c.grade.as_deref().cloned().unwrap_or_default();
    let old = without_covers(&own);
    let alike = |a: &Node, b: &Node| a.kind == b.kind && a.fx == b.fx;
    let bare = |n: &Node| Node { id: 0, inputs: vec![], key_in: 0, inside: 0, output: 0, pos: [0.0; 2], windows: n.windows.iter().map(|w| Window { id: 0, ..w.clone() }).collect(), ..n.clone() };
    // (nodes that came stand behind those that were there; where some went, what is as it was is the same one)
    let grown = old.nodes.len() <= g.nodes.len() && old.nodes.iter().zip(&g.nodes).all(|(a, b)| alike(a, b));
    let mut left: Vec<&Node> = old.nodes.iter().collect();
    let was: Vec<Option<&Node>> = g.nodes.iter().enumerate().map(|(i, n)| if grown { old.nodes.get(i) } else { left.iter().position(|o| bare(o) == bare(n)).map(|k| left.remove(k)) }).collect();
    let mut ids: BTreeMap<Id, Id> = BTreeMap::new();
    for (n, o) in g.nodes.iter_mut().zip(&was) {
        let id = o.map_or_else(|| p.new_id(), |o| o.id);
        ids.insert(n.id, id);
        for (i, w) in n.windows.iter_mut().enumerate() {
            w.id = o.and_then(|o| o.windows.get(i)).filter(|x| x.kind == w.kind).map_or_else(|| p.new_id(), |x| x.id)
        }
    }
    g.map_ids(|i| ids.get(&i).copied().unwrap_or(0));
    keep_covers(&mut g, &own);
    g.name = c.shared.clone();
    Arc::new(g)
}
/// A version of a clip of its own as it is when it comes into use: with the covers that the clip has now.
pub fn with_covers_of(g: &Arc<Grade>, c: &Clip) -> Arc<Grade> {
    let mut g = g.clone();
    if let Some(was) = c.grade.as_ref().filter(|w| !Arc::ptr_eq(w, &g) && w.nodes.iter().any(is_cover)) {
        keep_covers(Arc::make_mut(&mut g), was)
    }
    g
}
/// A name that no version of a clip has: the one that is wanted, or a number.
pub fn free_version(c: &Clip, want: &str) -> String {
    let taken = |n: &str| c.versions.iter().any(|v| sys::same_name(&v.name, n));
    if !want.is_empty() && !taken(want) {
        return want.into();
    }
    (1..).map(|i| i.to_string()).find(|n| !taken(n)).unwrap_or_default()
}
/// The source of a media item begins elsewhere: the keyframes of its versions go along.
pub fn shared_later(m: &mut MediaItem, by: Time) {
    m.grades.iter_mut().for_each(|g| *g = Arc::new(later(g, by)))
}
/// The shared version a clip uses.
pub fn shared_of<'a>(p: &'a Project, c: &Clip) -> Option<&'a Arc<Grade>> {
    if c.shared.is_empty() {
        return None;
    }
    p.media.get(&c.media)?.grades.iter().find(|g| g.name == c.shared)
}
/// What stands in the text of a timeline that is not read where a clip of it uses a shared version (`twin::Shares`).
const SHARING: &[&str] = &["\"shared\": \"", "\"shares\": {"];
/// A clip that shares something no more since a step, because the step gave the clips that shared it each another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Parted {
    pub timeline: Id,
    pub clip: Id,
    /// The version of its source that it used, or the shared node that it had.
    pub name: String,
    pub node: bool,
}
/// After an edit: what was changed in one clip with a shared version is changed in the others of its source. Where the edit changed several clips of a version, and
/// not all in the same way, each of those has what it was given as a grade of its own, and the version stays what it was: they are returned. A clip whose source has no
/// such version (any more) keeps its grade as one of its own.
pub fn spread(before: &Project, p: &mut Project) -> Vec<Parted> {
    let mut parted = vec![];
    if p.media.values().all(|m| m.grades.is_empty()) && before.media.values().all(|m| m.grades.is_empty()) {
        return parted;
    }
    let sources_stay = p.media.iter().all(|(k, m)| before.media.get(k).is_some_and(|o| Arc::ptr_eq(m, o) || o.grades == m.grades));
    // (a timeline that is one object in both is as it was: also one that neither has read)
    if sources_stay && p.sequences.changed(&before.sequences).next().is_none() {
        return parted;
    }
    // what clips of it became
    let mut new: BTreeMap<(Id, String), Vec<(Id, Id, Arc<Grade>)>> = BTreeMap::new();
    for s in p.sequences.changed(&before.sequences) {
        let was = before.sequences.get(&s.id);
        for c in s.video.iter().flat_map(|t| &t.clips).filter(|c| !c.shared.is_empty()) {
            let Some(o) = was.and_then(|w| w.clip(c.id)).filter(|o| o.shared == c.shared && o.media == c.media && (o.speed, o.reverse, o.freeze) == (c.speed, c.reverse, c.freeze) && o.remap == c.remap) else { continue };
            let untouched = match (&o.grade, &c.grade) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b || without_covers(a) == without_covers(b),
                (None, None) => true,
                _ => false,
            };
            if !untouched {
                let g = match &c.grade {
                    Some(g) => of_source(c, g, &c.shared),
                    // reset: a first node that does nothing
                    None => of_source(c, &Grade { nodes: vec![Node { id: 1, ..Default::default() }], output: 1, ..Default::default() }, &c.shared),
                };
                new.entry((c.media, c.shared.clone())).or_default().push((s.id, c.id, g));
            }
        }
    }
    let mut others = !sources_stay;
    for ((m, name), l) in new {
        let Some(g) = l.last().map(|x| x.2.clone()) else { continue };
        if !l.iter().all(|x| alike(&x.2, &g)) {
            for (s, c, _) in l {
                let Ok(k) = p.clip_mut(s, c) else { continue };
                k.shared.clear();
                let own = free_version(k, &name);
                if let Some(g) = &mut k.grade {
                    Arc::make_mut(g).name = own
                }
                parted.push(Parted { timeline: s, clip: c, name: name.clone(), node: false })
            }
            continue;
        }
        let Some(m) = p.media.get_mut(&m) else { continue };
        if m.grades.iter().any(|x| x.name == name && **x != *g) {
            for x in &mut Arc::make_mut(m).grades {
                if x.name == name {
                    *x = g.clone()
                }
            }
            others = true
        }
    }
    // and all of them are (where no version is another one: those of the timelines that were changed)
    let ids: Vec<Id> = if others { p.sequences.having(SHARING).map(|s| s.id).collect() } else { p.sequences.changed(&before.sequences).map(|s| s.id).collect() };
    for id in ids {
        let todo: Vec<(usize, usize)> = p.sequences[&id].video.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().filter(|(_, c)| !c.shared.is_empty()).map(move |(i, _)| (t, i))).collect();
        for (t, i) in todo {
            let c = p.sequences[&id].video[t].clips[i].clone();
            let grade = match shared_of(p, &c).cloned() {
                // of another source now, or there is none
                None => {
                    let Ok(s) = p.seq_mut(id) else { continue };
                    Arc::make_mut(&mut Arc::make_mut(&mut s.video[t]).clips[i]).shared.clear();
                    continue;
                }
                Some(g) if c.grade.as_ref().is_some_and(|own| numbered(&of_source(&c, own, &c.shared)) == numbered(&without_covers(&g))) => continue,
                Some(g) => again(p, &c, &g),
            };
            let Ok(s) = p.seq_mut(id) else { continue };
            let x = Arc::make_mut(&mut Arc::make_mut(&mut s.video[t]).clips[i]);
            (x.grade, x.grade_off) = (Some(grade), false);
        }
    }
    parted
}
/// Two versions do the same, wherever their nodes lie in the graph.
fn alike(a: &Grade, b: &Grade) -> bool {
    let placed = |g: &Grade| Grade { nodes: g.nodes.iter().map(|n| Node { pos: [0.0; 2], ..n.clone() }).collect(), ..g.clone() };
    a == b || placed(a) == placed(b)
}
/// The version in use becomes one of its source, which other clips of it can use. Returns the name.
pub fn share_version(p: &mut Project, seq: Id, clip: Id, name: &str) -> Result<String> {
    check_unlocked(p, seq, clip)?;
    let c = p.seq(seq).and_then(|s| s.clip(clip)).with_context(|| format!("no clip:{clip}"))?.clone();
    ensure!(c.kind == ClipKind::Media && p.media.contains_key(&c.media), "clip:{clip} has no source that other clips could have: what is shared belongs to a media item");
    ensure!(c.shared.is_empty(), "clip:{clip} uses a shared version already: '{}'", c.shared);
    let m = p.media[&c.media].clone();
    let taken = |n: &str| m.grades.iter().any(|g| sys::same_name(&g.name, n));
    ensure!(name.is_empty() || !taken(name), "'{}' has a shared version '{name}' already: grade_version op=select with shared puts it in use", m.name);
    let own = c.grade.as_ref().map(|g| g.name.clone()).filter(|n| !n.is_empty() && n.parse::<u32>().is_err());
    let name = if name.is_empty() { own.filter(|n| !taken(n)).or_else(|| (1..).map(|i| format!("Shared {i}")).find(|n| !taken(n))).unwrap_or_default() } else { name.to_string() };
    let g = match &c.grade {
        Some(g) => g.clone(),
        None => Arc::new(default_grade(p)),
    };
    // (its covers are its own)
    let x = of_source(&c, &g, &name);
    Arc::make_mut(p.media.get_mut(&c.media).context("no such media")?).grades.push(x);
    let x = p.clip_mut(seq, clip)?;
    x.grade = Some(Arc::new(Grade { name: name.clone(), ..Grade::clone(&g) }));
    x.shared = name.clone();
    Ok(name)
}
/// Puts a shared version of its source in use.
pub fn use_shared(p: &mut Project, seq: Id, clip: Id, name: &str) -> Result<()> {
    check_unlocked(p, seq, clip)?;
    let c = p.seq(seq).and_then(|s| s.clip(clip)).with_context(|| format!("no clip:{clip}"))?.clone();
    let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).with_context(|| format!("clip:{clip} has no source"))?.clone();
    let g = m.grades.iter().find(|g| sys::same_name(&g.name, name)).with_context(|| format!("'{}' has no shared version '{name}'. It has: {}", m.name, if m.grades.is_empty() { "none".into() } else { m.grades.iter().map(|g| format!("'{}'", g.name)).collect::<Vec<_>>().join(", ") }))?.clone();
    let c = Clip { shared: g.name.clone(), ..Clip::clone(&c) };
    let own = for_clip(p, &c, &g);
    let x = p.clip_mut(seq, clip)?;
    (x.grade, x.grade_off, x.shared) = (Some(own), false, g.name.clone());
    Ok(())
}
/// A shared version of a source is called otherwise, for all clips that use it.
pub fn rename_shared(p: &mut Project, media: Id, name: &str, to: &str) -> Result<()> {
    let m = p.media.get(&media).context("no such media")?;
    let i = m.grades.iter().position(|g| sys::same_name(&g.name, name)).with_context(|| format!("'{}' has no shared version '{name}'", m.name))?;
    ensure!(!to.is_empty() && m.grades.iter().enumerate().all(|(k, g)| k == i || !sys::same_name(&g.name, to)), "a version needs a name of its own");
    let was = m.grades[i].name.clone();
    let m = Arc::make_mut(p.media.get_mut(&media).context("no such media")?);
    Arc::make_mut(&mut m.grades[i]).name = to.into();
    if m.default_grade == was {
        m.default_grade = to.into()
    }
    // (who made it is who made it under its new name)
    crate::by_ai::renamed(&mut m.by_ai, &was, to);
    each_user(p, media, &was, |c| {
        c.shared = to.into();
        if let Some(g) = &mut c.grade {
            Arc::make_mut(g).name = to.into()
        }
    });
    Ok(())
}
/// Takes a shared version away from its source: the clips that use it keep their look as a version of their own. Returns how many.
pub fn remove_shared(p: &mut Project, media: Id, name: &str) -> Result<usize> {
    let m = p.media.get(&media).context("no such media")?;
    let i = m.grades.iter().position(|g| sys::same_name(&g.name, name)).with_context(|| format!("'{}' has no shared version '{name}'", m.name))?;
    let was = m.grades[i].name.clone();
    let m = Arc::make_mut(p.media.get_mut(&media).context("no such media")?);
    m.grades.remove(i);
    if m.default_grade == was {
        m.default_grade.clear()
    }
    let mut n = 0;
    each_user(p, media, &was, |c| {
        c.shared.clear();
        n += 1
    });
    Ok(n)
}
/// The clips of every timeline that use a shared version.
pub fn users_of_shared(p: &Project, media: Id, name: &str) -> Vec<(Id, Id)> {
    p.sequences.having(SHARING).flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| c.media == media && c.shared == name).map(move |c| (s.id, c.id))).collect()
}
fn each_user(p: &mut Project, media: Id, name: &str, mut f: impl FnMut(&mut Clip)) {
    for (s, c) in users_of_shared(p, media, name) {
        if let Ok(x) = p.clip_mut(s, c) {
            f(x)
        }
    }
}
