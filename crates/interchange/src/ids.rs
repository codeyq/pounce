//! Fresh project ids for everything a clip carries. Ids are unique in a project, so nothing read from a document may keep its own.
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) fn renumber_clip(p: &mut Project, c: &mut Clip) {
    c.id = p.new_id();
    renumber_effects(p, &mut c.fx);
    renumber_effects(p, &mut c.afx);
    renumber_markers(p, &mut c.markers);
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        renumber_grade(p, Arc::make_mut(g));
    }
    if !p.groups.iter().any(|g| g.id == c.group) {
        c.group = 0;
    }
}
pub(crate) fn renumber_effects(p: &mut Project, fx: &mut [Effect]) {
    for e in fx {
        e.id = p.new_id();
    }
}
pub(crate) fn renumber_markers(p: &mut Project, markers: &mut [Marker]) {
    for m in markers {
        m.id = p.new_id();
    }
}
pub(crate) fn renumber_grade(p: &mut Project, g: &mut Grade) {
    let map: HashMap<Id, Id> = g.nodes.iter().map(|n| (n.id, p.new_id())).collect();
    let to = |id: Id| map.get(&id).copied().unwrap_or(0);
    g.output = to(g.output);
    for n in &mut g.nodes {
        n.id = to(n.id);
        n.key_in = to(n.key_in);
        for i in &mut n.inputs {
            *i = to(*i);
        }
        for w in &mut n.windows {
            w.id = p.new_id();
        }
    }
}
