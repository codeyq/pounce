//! Versions of grades by their name, for a render (color-versions): clips that have one of that name, of their own or shared with their source, and groups that
//! have one, are rendered with it; the others as they are.
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

/// The version of a clip that is called so.
fn of_clip(p: &Project, c: &Clip, name: &str) -> Option<Arc<Grade>> {
    if c.grade.as_ref().is_some_and(|g| sys::same_name(&g.name, name)) {
        return c.grade.clone();
    }
    // (who is covered in the clip is covered in each of them)
    let own = c.versions.iter().find(|g| sys::same_name(&g.name, name)).map(|g| edit::with_covers_of(g, c));
    own.or_else(|| {
        let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media)?;
        let g = m.grades.iter().find(|g| sys::same_name(&g.name, name))?.clone();
        let mut q = Project { next_id: p.next_id, ..Default::default() };
        Some(edit::for_clip(&mut q, &Clip { shared: g.name.clone(), ..c.clone() }, &g))
    })
}
/// The timeline with clips of these roles alone (`pn_model::roles`). "" = as it is.
pub fn of_roles(p: &ProjectRef, seq: &SequenceRef, text: &str) -> Result<(ProjectRef, SequenceRef)> {
    let roles = pn_model::roles::there(seq, text)?;
    if roles.is_empty() {
        return Ok((p.clone(), seq.clone()));
    }
    let one = Arc::new(pn_model::roles::only(p, seq, &roles));
    let mut q = Project::clone(p);
    q.sequences.insert(one.id, one.clone());
    Ok((Arc::new(q), one))
}
/// How many clips (in any timeline) and groups have a version that is called so.
pub fn count(p: &Project, name: &str) -> usize {
    let clips = p.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).filter(|c| of_clip(p, c, name).is_some()).count();
    clips + p.groups.iter().filter(|g| sys::same_name(&g.version, name) || g.versions.iter().any(|v| sys::same_name(&v.name, name))).count()
}
/// The project with those in use. "" = as it is.
pub fn named(p: &ProjectRef, seq: &SequenceRef, name: &str) -> (ProjectRef, SequenceRef) {
    if name.is_empty() || count(p, name) == 0 {
        return (p.clone(), seq.clone());
    }
    let mut q = Project::clone(p);
    // (a timeline that is none of the project's is rendered as it is)
    for s in q.sequences.values_mut() {
        for t in 0..s.video.len() {
            for i in 0..s.video[t].clips.len() {
                let c = &s.video[t].clips[i];
                let Some(g) = of_clip(p, c, name).filter(|g| !c.grade.as_ref().is_some_and(|x| Arc::ptr_eq(x, g))) else { continue };
                let c = Arc::make_mut(&mut Arc::make_mut(&mut Arc::make_mut(s).video[t]).clips[i]);
                c.grade = Some(g)
            }
        }
    }
    for g in &mut q.groups {
        if let Some(v) = g.versions.iter().find(|v| sys::same_name(&v.name, name)).filter(|_| !sys::same_name(&g.version, name)).cloned() {
            (g.version, g.pre, g.post) = (v.name, v.pre, v.post)
        }
    }
    let s = q.seq(seq.id).filter(|_| p.seq(seq.id).is_some_and(|s| Arc::ptr_eq(s, seq))).cloned().unwrap_or_else(|| seq.clone());
    (Arc::new(q), s)
}
