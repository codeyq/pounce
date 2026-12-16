//! What is read grows as it is read, in steps of four and of twice as much: a grade of one node has room for four. Nothing is added to most of it again, and
//! what is changed is copied, as large as it is.
use crate::model::*;
use std::sync::Arc;

fn fit<T>(v: &mut Vec<T>) {
    if (v.capacity() - v.len()) * size_of::<T>() >= 48 {
        v.shrink_to_fit()
    }
}
fn effects(v: &mut Vec<Effect>) {
    fit(v);
    for e in v {
        e.params.fit();
        e.mask_params.fit();
        fit(&mut e.masks)
    }
}
fn grade(g: &mut Arc<Grade>) {
    let Some(g) = Arc::get_mut(g) else { return };
    fit(&mut g.nodes);
    for n in &mut g.nodes {
        fit(&mut n.inputs);
        fit(&mut n.windows);
        n.params.fit()
    }
}
fn track(t: &mut Track) {
    fit(&mut t.clips);
    effects(&mut t.afx);
    effects(&mut t.fx);
    for c in t.clips.iter_mut().filter_map(Arc::get_mut) {
        [&mut c.video, &mut c.audio, &mut c.gen_params].into_iter().for_each(|p| p.fit());
        effects(&mut c.fx);
        effects(&mut c.afx);
        fit(&mut c.versions);
        c.grade.iter_mut().chain(&mut c.versions).for_each(grade);
        fit(&mut c.markers);
        fit(&mut c.words);
        fit(&mut c.runs);
        fit(&mut c.takes);
        fit(&mut c.remap);
    }
}
/// Of a project that was just read: nothing of it is shared yet.
/// The same of one timeline.
pub(crate) fn timeline(s: &mut crate::Sequence) {
    let lists = s.video.iter_mut().chain(&mut s.audio).chain(&mut s.subs);
    lists.filter_map(Arc::get_mut).for_each(track)
}
pub(crate) fn tight(p: &mut crate::Project) {
    for s in p.sequences.values_mut().filter_map(Arc::get_mut) {
        timeline(s)
    }
    for m in p.media.values_mut().filter_map(Arc::get_mut) {
        fit(&mut m.grades);
        m.grades.iter_mut().for_each(grade)
    }
}
