//! What files of earlier versions say is said again in the words of this one, so that they look as they did.
use crate::*;
use pn_base::Id;
use std::sync::Arc;

/// Files before minor version 2 took the threshold of a light effect as a number of a picture for a display. The switch says so, so that they keep
/// their look, whatever of the threshold they set.
const SCENE_LIGHT: u32 = 2;
/// Files before minor version 3 counted the audio tracks to say under which one a track ducks; the first one, when they said nothing.
const DUCK_BY_ID: u32 = 3;
/// Jobs in files before minor version 4 looked at the marks when they began.
const OWN_RANGE: u32 = 4;

fn ducks(q: &mut Sequence) {
    let ids: Vec<Id> = q.audio.iter().map(|t| t.id).collect();
    let says = |t: &Track| t.audio.number("duck_source").is_some() || duck::on(t);
    for t in q.audio.iter_mut().filter(|t| says(t)) {
        let t = Arc::make_mut(t);
        let at = t.audio.number("duck_source").map_or(0, |n| n.max(0.0) as usize);
        duck::set_source(&mut t.audio, ids.get(at).copied())
    }
    for b in q.buses.iter_mut().filter(|b| b.audio.number("duck_source").is_some() || duck::switched(&b.audio)) {
        let b = Arc::make_mut(b);
        let at = b.audio.number("duck_source").map_or(0, |n| n.max(0.0) as usize);
        duck::set_source(&mut b.audio, ids.get(at).copied())
    }
    // the main output ducks nothing
    if q.master.number("duck_source").is_some() {
        q.master.reset("duck_source")
    }
}

/// Effects of a project: those of clips, and the nodes that are one.
fn levels(kind: &str, params: &mut ParamSet) {
    let Some(s) = schemas::video_fx(kind) else { return };
    if s.def("scene_light").is_some() && params.is_default("scene_light") {
        let _ = params.set_f(s, "scene_light", 0.0);
    }
}
fn grade(g: &mut Arc<Grade>) {
    if g.nodes.iter().any(|n| n.kind == NodeType::Fx && !n.fx.is_empty()) {
        for n in Arc::make_mut(g).nodes.iter_mut().filter(|n| n.kind == NodeType::Fx) {
            let kind = n.fx.clone();
            levels(&kind, &mut n.params)
        }
    }
}
/// Called with the minor version the file was written by. What is said of it.
pub(crate) fn bring_up(p: &mut Project, minor: u32) -> Option<String> {
    looks(p, minor);
    if minor < OWN_RANGE { crate::queue::opened(p) } else { None }
}
fn looks(p: &mut Project, minor: u32) {
    if minor >= DUCK_BY_ID {
        return;
    }
    for q in p.sequences.values_mut().filter(|q| q.audio.iter().any(|t| !t.audio.is_empty()) || q.buses.iter().any(|b| !b.audio.is_empty()) || !q.master.is_empty()) {
        ducks(Arc::make_mut(q))
    }
    if minor >= SCENE_LIGHT {
        return;
    }
    let ids: Vec<Id> = p.sequences.keys().copied().collect();
    for id in ids {
        let Some(q) = p.sequences.get_mut(&id) else { continue };
        let q = Arc::make_mut(q);
        if let Some(g) = &mut q.grade {
            grade(g)
        }
        for t in q.tracks_mut() {
            let touched = t.clips.iter().any(|c| !c.fx.is_empty() || c.grade.is_some() || !c.versions.is_empty());
            if !touched {
                continue;
            }
            for c in &mut Arc::make_mut(t).clips {
                let c = Arc::make_mut(c);
                c.fx.iter_mut().for_each(|e| levels(&e.kind.clone(), &mut e.params));
                c.grade.iter_mut().chain(&mut c.versions).for_each(grade)
            }
        }
    }
    for m in p.media.values_mut().filter(|m| !m.grades.is_empty()) {
        Arc::make_mut(m).grades.iter_mut().for_each(grade)
    }
    for s in &mut p.stills {
        grade(&mut s.grade)
    }
    for g in &mut p.groups {
        g.graphs_mut().for_each(grade)
    }
}
