//! b-parts7, core-media-location ("mapped project resolves every path"): every parameter that is a file, of every effect, node, generator, transition and job there is, wherever it can be
//! (clips, tracks, the timeline, groups, grades, compositions and what is inside of them), is among the places that a rule of this Mac moves. A parameter that is added and forgotten in
//! `places` is red here.
use pn_base::*;
use pn_model::params::{ParamSchema, ParamSet, ParamType};
use pn_model::*;
use std::sync::Arc;

/// What is a file among the parameters (`fence::FILES`; "file" of OpenColorIO and "watermark" may be a file or words).
fn files(s: &ParamSchema) -> Vec<&'static str> {
    s.defs.iter().filter(|d| d.ty == ParamType::Str && (pn_model::fence::FILES.contains(&d.id) || ["file", "watermark"].contains(&d.id))).map(|d| d.id).collect()
}
struct All {
    p: Project,
    paths: Vec<(String, String)>,
}
impl All {
    fn set(&mut self, s: &ParamSchema, at: &str) -> Option<ParamSet> {
        let l = files(s);
        if l.is_empty() {
            return None;
        }
        let mut set = ParamSet::default();
        for id in l {
            let path = format!("/Volumes/OLD/{} {}.x", self.paths.len(), id);
            set.set_text(id, &path);
            self.paths.push((path, format!("{id} of {} ({at})", s.id)))
        }
        Some(set)
    }
}
#[test]
fn every_parameter_that_is_a_file_is_a_place() {
    let mut a = All { p: Project::default(), paths: vec![] };
    let mut ids = 1000u64;
    let mut id = || {
        ids += 1;
        ids
    };
    let (mut clip, mut track, mut timeline, mut group, mut nodes, mut comp) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for s in schemas::VIDEO_FX {
        for (at, l) in [("a clip", &mut clip), ("a track", &mut track), ("the timeline", &mut timeline), ("a group", &mut group)] {
            l.extend(a.set(s, at).map(|params| Effect { params, ..Effect::new(id(), s.id) }))
        }
        nodes.extend(a.set(s, "a node of a grade").map(|params| Node { id: id(), fx: s.id.into(), params, ..Default::default() }));
    }
    let kinds: Vec<String> = comp_kinds::all();
    let mut inner = vec![];
    for k in &kinds {
        let Some(kind) = comp_kinds::kind(k) else { continue };
        for (at, l) in [("a composition", &mut comp), ("a group of nodes", &mut inner)] {
            l.extend(a.set(kind.schema, at).map(|params| comp::CompNode { id: id(), kind: k.clone(), params, ..Default::default() }))
        }
    }
    let (mut heard, mut on_track, mut on_bus, mut master) = (vec![], vec![], vec![], vec![]);
    for s in schemas::AUDIO_FX {
        for (at, l) in [("a clip", &mut heard), ("a track", &mut on_track), ("a bus", &mut on_bus), ("the main bus", &mut master)] {
            l.extend(a.set(s, at).map(|params| Effect { params, ..Effect::new(id(), s.id) }))
        }
    }
    // (none of these has one; one that gets one is asked for here)
    for s in schemas::GENERATORS.iter().chain(schemas::TRANSITIONS).chain([schemas::clip_video(), schemas::title()]) {
        assert!(files(s).is_empty(), "{} has a file: say where it is found (places.rs), and put it into this test", s.id)
    }
    let job = a.set(schemas::job(), "a job").unwrap();
    let draft = a.set(schemas::job(), "what renders are set to").unwrap();
    assert!(a.paths.len() > 20, "{:?}", a.paths);
    let grade = |n: Vec<Node>| Arc::new(Grade { nodes: n, ..Default::default() });
    let c = Clip { id: id(), fx: clip, afx: heard, grade: Some(grade(nodes)), ..Default::default() };
    let t = Track { id: id(), clips: vec![Arc::new(c)], fx: track, afx: on_track, ..Default::default() };
    let bus = mixing::Bus { id: id(), afx: on_bus, ..Default::default() };
    a.p.add_sequence(Sequence { video: vec![Arc::new(t)], fx: timeline, master_fx: master, buses: vec![Arc::new(bus)], ..Default::default() });
    a.p.groups.push(GradeGroup { id: id(), fx: group, ..Default::default() });
    let inside = comp::CompNode { id: id(), kind: "group".into(), inner: Some(Arc::new(comp::Comp { id: id(), nodes: inner, ..Default::default() })), ..Default::default() };
    comp.push(inside);
    let g = id();
    a.p.comps.insert(g, Arc::new(comp::Comp { id: g, nodes: comp, ..Default::default() }));
    a.p.queue.push(RenderJob { id: id(), params: job, ..Default::default() });
    a.p.draft = RenderJob { params: draft, ..Default::default() };
    let known: Vec<String> = places::list(&a.p).into_keys().map(|k| k.1).collect();
    let lost: Vec<&String> = a.paths.iter().filter(|p| !known.contains(&p.0)).map(|p| &p.1).collect();
    assert!(lost.is_empty(), "files that stay where they were: {lost:#?}");
    // and renamed, nothing of the old place is left in it
    let mut p = a.p.clone();
    places::rename(&mut p, |_, s| s.strip_prefix("/Volumes/OLD/").map(|r| format!("/Volumes/NEW/{r}")));
    let left: Vec<String> = places::list(&p).into_keys().map(|k| k.1).filter(|s| s.contains("/OLD/")).collect();
    assert!(left.is_empty() && !serde_json::to_string(&p).unwrap().contains("/Volumes/OLD/"), "{left:?}");
}
/// The model's own fields that are files (`fence::FILES`): each is read by `places`, by name.
#[test]
fn every_field_that_is_a_file_is_read_there() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/places.rs")).unwrap();
    let text = text.split("#[cfg(test)]").next().unwrap();
    // by another name there: LUTs of the monitors (`monitor_lut_mut`), the proxy of an item (`proxy_path`)
    let otherwise = ["viewer_lut", "feed_lut", "scopes_lut", "output_lut", "proxy"];
    for f in pn_model::fence::FILES.iter().filter(|f| !otherwise.contains(f)) {
        assert!(text.contains(&format!(".{f}")) || text.contains(&format!("\"{f}\"")), "{f} is a file (fence::FILES) that places.rs does not know")
    }
    assert!(text.contains("monitor_lut_mut") && text.contains("proxy_path"));
    let _ = Time::ZERO;
}
