//! Grades of clips in groups: the group's graph before, the clip's own and the group's graph after as one graph, all in the clip's node space.
use crate::*;

type Parts = ([Option<Arc<Grade>>; 3], Option<Arc<pn_model::trims::Trim>>);
/// Combined graphs of recent clips, most recently used last. The parts are kept alive, so equal pointers are equal graphs: an undo finds the
/// graph it had before, and what is cached per graph (shaders, thumbnails) stays valid.
static SHARED: Mutex<Vec<(Parts, Arc<Grade>)>> = Mutex::new(Vec::new());
const KEEP: usize = 64;

/// The grade a clip is shown with (`pn_model::edit::effective_grade`); the same Arc as long as none of its parts changes.
/// `target`: with what it has for that behind all of it.
pub(crate) fn grade_of(p: &Project, c: &Clip, target: &str) -> Option<Arc<Grade>> {
    let trim = pn_model::trims::of(&c.trims, target).filter(|t| !t.params.is_empty());
    let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group && (g.pre.is_some() || g.post.is_some()));
    // (compound nodes and layers are drawn as one graph, made once for each grade)
    if group.is_none() && trim.is_none() && c.own_grade().is_none_or(|g| g.is_flat()) {
        return c.own_grade().cloned();
    }
    let parts: Parts = ([group.and_then(|g| g.pre.clone()), c.own_grade().cloned(), group.and_then(|g| g.post.clone())], trim.cloned());
    fn one<T>(x: &Option<Arc<T>>, y: &Option<Arc<T>>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            (None, None) => true,
            _ => false,
        }
    }
    let same = |a: &Parts| a.0.iter().zip(&parts.0).all(|x| one(x.0, x.1)) && one(&a.1, &parts.1);
    let mut s = SHARED.lock();
    if let Some(i) = s.iter().rposition(|e| same(&e.0)) {
        let hit = s.remove(i);
        let all = hit.1.clone();
        s.push(hit);
        return Some(all);
    }
    let all = pn_model::edit::effective_grade(p, c);
    let all = match trim {
        Some(t) => Arc::new(pn_model::trims::graded(all.as_deref(), t)),
        None => all?,
    };
    let all = flat_arc(all);
    s.push((parts, all.clone()));
    if s.len() > KEEP {
        s.remove(0);
    }
    Some(all)
}
/// The graph that is drawn of a grade (`pn_model::edit::compound::flat`): the same Arc when it is one.
pub(crate) fn flat_arc(g: Arc<Grade>) -> Arc<Grade> {
    match pn_model::edit::compound::flat(&g) {
        std::borrow::Cow::Borrowed(_) => g,
        std::borrow::Cow::Owned(f) => Arc::new(f),
    }
}
/// The grade of a timeline as it is drawn; the same Arc as long as the grade is.
pub(crate) fn of_timeline(g: &Arc<Grade>) -> Arc<Grade> {
    static LAST: Mutex<Option<(Arc<Grade>, Arc<Grade>)>> = Mutex::new(None);
    if g.is_flat() {
        return g.clone();
    }
    let mut last = LAST.lock();
    if let Some((k, v)) = last.as_ref().filter(|(k, _)| Arc::ptr_eq(k, g)) {
        let _ = k;
        return v.clone();
    }
    let f = flat_arc(g.clone());
    *last = Some((g.clone(), f.clone()));
    f
}
