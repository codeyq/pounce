//! Versions of a grade that belong to the source (color-versions): every clip of it that uses one has the same grade, and a change in one of them is a change
//! in all. Each clip has nodes and windows with ids of its own; keyframes stand at the same frames of the source.
use super::grade::{check_unlocked, default_grade, node_later};
use super::primitives::fresh_grade;
use crate::*;
use pn_base::*;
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
fn numbered(g: &Grade) -> Grade {
    let mut g = g.clone();
    let ids: BTreeMap<Id, Id> = g.nodes.iter().enumerate().map(|(i, n)| (n.id, i as Id + 1)).collect();
    let to = |i: Id| ids.get(&i).copied().unwrap_or(0);
    let mut w = g.nodes.len() as Id;
    for n in &mut g.nodes {
        n.id = to(n.id);
        n.inputs.iter_mut().for_each(|i| *i = to(*i));
        n.key_in = to(n.key_in);
        for x in &mut n.windows {
            w += 1;
            x.id = w
        }
    }
    g.output = to(g.output);
    g
}
/// A grade of a clip as a version of its source.
pub fn of_source(c: &Clip, g: &Grade, name: &str) -> Arc<Grade> {
    Arc::new(Grade { name: name.into(), ..numbered(&later(g, base(c))) })
}
/// A version of the source as a grade of a clip of it.
pub fn for_clip(p: &mut Project, c: &Clip, g: &Grade) -> Arc<Grade> {
    let mut g = fresh_grade(p, &later(g, Time::ZERO - base(c)));
    g.name = c.shared.clone();
    Arc::new(g)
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
/// After an edit: what was changed in one clip with a shared version is changed in the others of its source. A clip whose source has no such version (any
/// more) keeps its grade as one of its own.
pub(crate) fn spread(before: &Project, p: &mut Project) {
    if p.media.values().all(|m| m.grades.is_empty()) && before.media.values().all(|m| m.grades.is_empty()) {
        return;
    }
    let same = |a: &SequenceRef| before.sequences.get(&a.id).is_some_and(|b| Arc::ptr_eq(a, b));
    let sources_stay = p.media.iter().all(|(k, m)| before.media.get(k).is_some_and(|o| Arc::ptr_eq(m, o) || o.grades == m.grades));
    if sources_stay && p.sequences.values().all(same) {
        return;
    }
    // what clips of it became
    let mut new: BTreeMap<(Id, String), Arc<Grade>> = BTreeMap::new();
    for s in p.sequences.values().filter(|s| !same(s)) {
        let was = before.sequences.get(&s.id);
        for c in s.video.iter().flat_map(|t| &t.clips).filter(|c| !c.shared.is_empty()) {
            let Some(o) = was.and_then(|w| w.clip(c.id)).filter(|o| o.shared == c.shared && o.media == c.media && (o.speed, o.reverse, o.freeze) == (c.speed, c.reverse, c.freeze) && o.remap == c.remap) else { continue };
            let untouched = match (&o.grade, &c.grade) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
                (None, None) => true,
                _ => false,
            };
            if !untouched {
                let g = match &c.grade {
                    Some(g) => of_source(c, g, &c.shared),
                    // reset: a first node that does nothing
                    None => of_source(c, &Grade { nodes: vec![Node { id: 1, ..Default::default() }], output: 1, ..Default::default() }, &c.shared),
                };
                new.insert((c.media, c.shared.clone()), g);
            }
        }
    }
    for ((m, name), g) in new {
        let Some(m) = p.media.get_mut(&m) else { continue };
        if m.grades.iter().any(|x| x.name == name && **x != *g) {
            for x in &mut Arc::make_mut(m).grades {
                if x.name == name {
                    *x = g.clone()
                }
            }
        }
    }
    // and all of them are
    let ids: Vec<Id> = p.sequences.keys().copied().collect();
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
                Some(g) if c.grade.as_ref().is_some_and(|own| numbered(&of_source(&c, own, &c.shared)) == numbered(&g)) => continue,
                Some(g) => for_clip(p, &c, &g),
            };
            let Ok(s) = p.seq_mut(id) else { continue };
            let x = Arc::make_mut(&mut Arc::make_mut(&mut s.video[t]).clips[i]);
            (x.grade, x.grade_off) = (Some(grade), false);
        }
    }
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
    p.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| c.media == media && c.shared == name).map(move |c| (s.id, c.id))).collect()
}
fn each_user(p: &mut Project, media: Id, name: &str, mut f: impl FnMut(&mut Clip)) {
    for (s, c) in users_of_shared(p, media, name) {
        if let Ok(x) = p.clip_mut(s, c) {
            f(x)
        }
    }
}
