//! Nodes, windows and effects of the picture that are switched off. Qualifiers and other groups of parameters are switched on by `own`.
use super::{Off, SEEN, Switch, What, called, edits};
use crate::objects::{Kind, Obj};
use crate::params::Table;
use crate::session::Session;
use pn_model::{ClipRef, Effect, NodeType};
use serde_json::{Value, json};

/// What an edit of a grade or of an effect on a picture is in, when that is off.
pub(super) fn off(s: &Session, tool: &str, args: &Value) -> Vec<Off> {
    touched(s, tool, args).into_iter().flat_map(|a| state(s, &a)).collect()
}
/// Addresses of the objects whose effect a command changes. Names, places and the switches themselves are none.
fn touched(s: &Session, tool: &str, args: &Value) -> Vec<String> {
    let text = |k: &str| args[k].as_str().map(str::to_string);
    let list = |k: &str| args[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>();
    // a node by its address, or by its id beside the clip it is in
    let node = || match &args["node"] {
        Value::String(n) if n.starts_with("node:") => Some(n.clone()),
        n if !n.is_null() => {
            let id = n.as_u64().map(|x| x.to_string()).or_else(|| n.as_str().map(str::to_string))?;
            Some(format!("node:{}/{id}", args["clip"].as_str()?.rsplit(':').next()?))
        }
        _ => None,
    };
    let sets = |skip: &[&str]| args["values"].as_object().is_some_and(|v| v.keys().any(|k| !skip.contains(&k.as_str())));
    match (tool, args["op"].as_str().unwrap_or("")) {
        ("batch", _) => args["ops"].as_array().into_iter().flatten().flat_map(|o| touched(s, o["tool"].as_str().unwrap_or(""), &o["args"])).collect(),
        ("param_set" | "keyframe", _) => {
            let e = edits(tool, args);
            let switched = |t: &str| e.iter().any(|x| x.target == t && x.param == "enabled");
            let mut v: Vec<String> = e
                .iter()
                .filter(|x| ["node:", "window:", "fx:"].iter().any(|k| x.target.starts_with(k)) && !switched(x.target))
                // (names and the like have no effect on the picture)
                .filter(|x| s.param_at(&format!("{}.{}", x.target, x.param)).is_some_and(|(_, t, id)| t != Table::Own || !SEEN.contains(&id.as_str())))
                .map(|x| x.target.to_string())
                .collect();
            v.dedup();
            v
        }
        ("grade", "auto" | "match") => list("clips"),
        ("grade", "pick") => node().into_iter().chain(list("targets")).collect(),
        ("grade", "set_curve") => list("targets").into_iter().chain(node()).collect(),
        ("grade", "pick_white" | "pick_grey" | "pick_black") => node().into_iter().collect(),
        ("grade_node", "set") if sets(&["label", "pos", "enabled"]) => node().into_iter().collect(),
        ("grade_node", "copy_to") => list("targets"),
        ("grade_node", "swap_channels") => node().into_iter().chain(list("targets")).collect(),
        ("grade_node", "window_add" | "window_duplicate") => node().into_iter().collect(),
        ("grade_node", "paste") if args["clip"].is_null() => node().into_iter().collect(),
        ("grade_node", "window_set") if sets(&[]) || ["points", "invert", "combine"].iter().any(|k| !args[*k].is_null()) => text("window").into_iter().collect(),
        ("lut", "apply") => list("targets").into_iter().filter(|t| t.starts_with("node:")).collect(),
        _ => vec![],
    }
}
/// What is off of an object of a grade, by its address: what it is in, then itself.
pub(super) fn state(s: &Session, addr: &str) -> Vec<Off> {
    let mut v: Vec<Off> = vec![];
    let Some(o) = s.object_at(addr).map(|o| s.settle(o)) else { return v };
    match &o {
        Obj::Clip(k) => v.extend(super::clip(s.clip_ref(*k))),
        Obj::Node(k, n) => {
            v.extend(super::clip(s.clip_ref(*k)));
            if s.node(*k, *n).is_some_and(|x| !x.enabled) {
                let on = Switch { tool: "param_set", args: json!({"target": addr, "values": {"enabled": true}}), name: called(s, Kind::Node.name(), &o) };
                v.push(Off::itself(What::Node, on));
            }
        }
        Obj::Window(k, n, w) => {
            v.extend(super::clip(s.clip_ref(*k)));
            let Some(node) = s.node(*k, *n) else { return v };
            if !node.enabled {
                let name = called(s, Kind::Node.name(), &Obj::Node(*k, *n));
                let on = Switch { tool: "param_set", args: json!({"target": s.addr(&Obj::Node(*k, *n)), "values": {"enabled": true}}), name: name.clone() };
                v.push(Off::around(What::Node, name, Some(on)));
            }
            if node.windows.iter().any(|x| x.id == *w && x.disabled) {
                let on = Switch { tool: "grade_node", args: json!({"op": "window_set", "window": format!("window:{w}"), "enabled": true}), name: called(s, Kind::Window.name(), &o) };
                v.push(Off::itself(What::Window, on));
            }
        }
        Obj::Fx(_, f) => {
            let Some((c, e)) = picture_effect(s, *f) else { return v };
            v.extend(super::clip(Some(&c)));
            if !e.enabled {
                let on = Switch { tool: "fx", args: json!({"op": "enable", "fx": format!("fx:{f}")}), name: called(s, Kind::Fx.name(), &o) };
                v.push(Off::itself(What::Effect, on));
            }
        }
        _ => {}
    }
    v
}
/// The first node (or effect) that an edit changes and that cannot be seen because others are soloed, and who is.
pub fn soloed(s: &Session, tool: &str, args: &Value) -> Option<(Obj, String)> {
    if s.solo.is_empty() {
        return None;
    }
    let clips: Vec<pn_base::Id> = s.solo.iter().filter_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None }).collect();
    touched(s, tool, args).into_iter().find_map(|a| {
        let o = s.settle(s.object_at(&a)?);
        let clip = match &o {
            Obj::Node(k, _) | Obj::Window(k, ..) => Some(*k),
            Obj::Fx(_, f) => picture_effect(s, *f).map(|x| x.0.id),
            _ => None,
        };
        // clips are soloed instead of this one
        let q = s.seq()?;
        if let Some(c) = clip.filter(|c| !clips.is_empty() && q.clip(*c).is_some()) {
            if crate::timeline::Soloed::new(q, &clips).silences(pn_model::TrackKind::Video, c) {
                return Some((o, s.name(&Obj::Clip(clips[0]))));
            }
        }
        let (k, n) = s.node_of(&o)?;
        // nodes of the same graph are; mixers are in every result
        let g = s.grade_with(k, n)?;
        let kept = |o: &Obj| if let Obj::Node(k2, m) = o { (*k2 == k && g.node(*m).is_some()).then_some(*m) } else { None };
        let keep: Vec<pn_base::Id> = s.solo.iter().filter_map(kept).collect();
        let mixes = g.node(n).is_some_and(|x| matches!(x.kind, NodeType::Parallel | NodeType::Layer | NodeType::Splitter | NodeType::Combiner));
        (!keep.is_empty() && !keep.contains(&n) && !mixes).then(|| (Obj::Node(k, n), called(s, Kind::Node.name(), &Obj::Node(k, keep[0]))))
    })
}
/// An effect on the picture of a clip.
fn picture_effect(s: &Session, id: pn_base::Id) -> Option<(ClipRef, Effect)> {
    s.seq()?.video.iter().flat_map(|t| t.clips.iter()).find_map(|c| c.fx.iter().find(|e| e.id == id).map(|e| (c.clone(), e.clone())))
}
