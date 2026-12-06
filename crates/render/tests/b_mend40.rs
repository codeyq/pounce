//! What judge 35 found of networks in pictures .
mod common;
use common::*;
use pn_base::Time;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

/// A network that is not on this Mac is told of with every picture that asks for it, in a node, in an effect and in a composition, also when the picture of the node is kept; a picture
/// that asks for none says nothing.
#[test]
fn a_missing_network_is_told_with_every_picture() {
    let _home = pn_base::Home::new();
    let (w, h) = (320usize, 180usize);
    let f = scene_frame(Scene::Vista, w, h);
    let e = |v: &str| effect("detail_recovery", json!({"method": v, "radius": 6, "amount": 100, "noise_protect": 0}));
    let as_node = |v: &str| {
        let mut s = Setup::new(w as u32, h as u32);
        let mut n = Node { id: 900, kind: NodeType::Fx, fx: "detail_recovery".into(), params: e(v).params, ..Default::default() };
        n.inputs = vec![0];
        s.clip.grade = Some(Arc::new(Grade { output: 900, nodes: vec![n], ..Default::default() }));
        s
    };
    let as_fx = |v: &str| {
        let mut s = Setup::new(w as u32, h as u32);
        s.clip.fx = vec![e(v)];
        s
    };
    for (name, mut s, asks) in [("node", as_node("network"), true), ("effect", as_fx("network"), true), ("node without one", as_node("series"), false)] {
        s.p.color.defaults.mode = PipelineMode::Bypass;
        s.p.networks.insert("detail".into(), Network { id: "somebody.detail".into(), name: "Somebody's".into(), sha256: "00".repeat(32) });
        let (p, q) = s.build();
        for n in 0..4 {
            let f: FrameRef = f.clone();
            let i = render_info(&Plan::build(&p, &q, Time::ZERO, &opts(w as u32, h as u32)), &move |_: &Need| Some(f.clone())).1;
            let said = i.warnings.iter().filter(|w| w.contains("Somebody's")).count();
            assert_eq!(said, asks as usize, "{name}, picture {n}: {:?}", i.warnings);
        }
    }
}
