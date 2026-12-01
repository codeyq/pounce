//! What an edit did to compositions, in words.
use crate::words;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const MAX: usize = 30;
/// Changed compositions of `b`, and those that went, with what happened.
pub(crate) fn comps(a: &Project, b: &Project) -> Vec<(Id, Value)> {
    let mut out = vec![];
    for (id, c) in &b.comps {
        match a.comps.get(id) {
            None => out.push((*id, json!({"created": c.name, "nodes": c.all_nodes().len()}))),
            Some(x) if Arc::ptr_eq(x, c) || **x == **c => {}
            Some(x) => out.push((*id, json!(one(x, c)))),
        }
    }
    out.extend(a.comps.iter().filter(|x| !b.comps.contains_key(x.0)).map(|(id, c)| (*id, json!({"deleted": c.name}))));
    out
}
fn one(a: &Comp, b: &Comp) -> Vec<String> {
    let mut w = vec![];
    if a.name != b.name {
        w.push(format!("name {}→{}", a.name, b.name))
    }
    if a.light != b.light {
        w.push("light changed".into())
    }
    if a.output != b.output {
        w.push(format!("output node {}→{}", a.output, b.output))
    }
    if a.published != b.published {
        w.push(format!("published parameters {}→{}", a.published.len(), b.published.len()))
    }
    let (x, y) = (a.all_nodes(), b.all_nodes());
    for n in x.iter().filter(|n| !y.iter().any(|m| m.id == n.id)) {
        w.push(format!("removed node {} {}", n.id, n.title()))
    }
    for n in &y {
        let Some(m) = x.iter().find(|m| m.id == n.id) else {
            w.push(format!("added node {} {}", n.id, n.kind));
            continue;
        };
        let who = format!("node {}", n.id);
        let before = w.len();
        if m.inputs != n.inputs {
            w.push(format!("{who} wires {:?}→{:?}", m.inputs, n.inputs))
        }
        if m.enabled != n.enabled {
            w.push(format!("{who} {}", if n.enabled { "on" } else { "off" }))
        }
        words::params(&mut w, &who, n.schema(), &m.params, &n.params);
        // a group says what changed in it node by node
        let plain = |n: &CompNode| CompNode { inner: None, pos: [0.0; 2], inputs: vec![], enabled: true, params: ParamSet::default(), ..n.clone() };
        if w.len() == before && plain(m) != plain(n) {
            w.push(format!("{who} changed"))
        }
    }
    if w.is_empty() {
        w.push("nodes moved".into())
    }
    w.truncate(MAX);
    w
}
