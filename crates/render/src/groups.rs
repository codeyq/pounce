//! Grades of clips in groups: the group's graph before, the clip's own and the group's graph after as one graph, all in the clip's node space.
use crate::*;

type Parts = [Option<Arc<Grade>>; 3];
/// Combined graphs of recent clips, most recently used last. The parts are kept alive, so equal pointers are equal graphs: an undo finds the
/// graph it had before, and what is cached per graph (shaders, thumbnails) stays valid.
static SHARED: Mutex<Vec<(Parts, Arc<Grade>)>> = Mutex::new(Vec::new());
const KEEP: usize = 64;

/// The grade a clip is shown with (`pn_model::edit::effective_grade`); the same Arc as long as none of its parts changes.
pub(crate) fn grade_of(p: &Project, c: &Clip) -> Option<Arc<Grade>> {
    let Some(g) = p.groups.iter().find(|g| c.group != 0 && g.id == c.group && (g.pre.is_some() || g.post.is_some())) else {
        return c.own_grade().cloned();
    };
    let parts = [g.pre.clone(), c.own_grade().cloned(), g.post.clone()];
    let same = |a: &Parts| {
        a.iter().zip(&parts).all(|x| match x {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            (None, None) => true,
            _ => false,
        })
    };
    let mut s = SHARED.lock();
    if let Some(i) = s.iter().rposition(|e| same(&e.0)) {
        let hit = s.remove(i);
        let all = hit.1.clone();
        s.push(hit);
        return Some(all);
    }
    let all = pn_model::edit::effective_grade(p, c)?;
    s.push((parts, all.clone()));
    if s.len() > KEEP {
        s.remove(0);
    }
    Some(all)
}
