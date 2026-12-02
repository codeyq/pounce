//! Shared nodes (color-shared-nodes): one node in several clips. The model holds them together (`pn_model::edit::shared_nodes`).
use super::*;
use pn_model::edit as ed;

/// What a person calls a shared node, with the nodes of the call: (clip, node), all of one timeline.
fn nodes_of(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<(Id, Id)>> {
    let (owner, one) = super::color::graph_args(app, a, seq)?;
    let v: Vec<Id> = if a.get("nodes").is_some() { a.list("nodes").iter().map(|v| super::color::node_id(v).with_context(|| format!("nodes: {v} is not a node id"))).collect::<Result<_>>()? } else { one.into_iter().collect() };
    ensure!(!v.is_empty(), "node is required");
    ensure!(seq.clip(owner).is_some(), "the nodes of clips are shared: a node of a group is that of all its clips already, and a timeline has one grade");
    Ok(v.into_iter().map(|n| (owner, n)).collect())
}
fn uses_json(p: &Project, u: &[ed::Use]) -> Value {
    let one = |u: &ed::Use| {
        let s = p.seq(u.timeline);
        let c = s.and_then(|s| s.clip(u.clip));
        let mut o = json!({"timeline": format!("timeline:{}", u.timeline), "timeline_name": s.map(|s| s.name.to_string()), "clip": cid(u.clip), "name": c.map(|c| c.name.to_string()), "node": format!("node:{}/{}", u.clip, u.node)});
        if let Some(v) = &u.version {
            o["version"] = json!(v)
        }
        o
    };
    json!(u.iter().map(one).collect::<Vec<_>>())
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let named = |p: &Project| -> Result<Option<(Node, (u32, u32))>> {
        let Some(name) = a.str("shared") else { return Ok(None) };
        let all = || ed::shared_nodes(p).iter().map(|x| format!("'{}'", x.0.label)).collect::<Vec<_>>().join(", ");
        Ok(Some(ed::shared_node(p, name).with_context(|| match all() {
            l if l.is_empty() => format!("there is no shared node '{name}', and none at all: op=share with node makes one"),
            l => format!("there is no shared node '{name}'. Shared nodes: {l}"),
        })?))
    };
    if a.op() == "uses" {
        let p = app.project();
        // (with a clip alone: those it has, in its versions too)
        let of = match (a.get("node").is_none() && a.str("shared").is_none(), a.str("clip")) {
            (true, Some(_)) => Some(a.clip("clip", app, &seq)?),
            _ => None,
        };
        let only: Option<String> = match (named(&p)?, a.get("node").is_some()) {
            (Some(n), _) => Some(n.0.shared),
            (None, true) => {
                let (c, n) = nodes_of(app, a, &seq)?[0];
                let x = super::color::ed_node(&p, &seq, c, n).with_context(|| format!("no node {n}"))?;
                ensure!(!x.shared.is_empty(), "node {n} is not shared: op=share makes it one that other clips can have");
                Some(x.shared)
            }
            _ => None,
        };
        let v: Vec<Value> = ed::shared_nodes(&p).into_iter().filter(|x| only.as_ref().is_none_or(|u| *u == x.0.shared) && of.is_none_or(|c| x.1.iter().any(|u| u.clip == c))).map(|(n, u)| {
            let clips: std::collections::BTreeSet<Id> = u.iter().map(|u| u.clip).collect();
            json!({"shared": n.label, "type": n.kind, "locked": n.locked, "clips": clips.len(), "uses": uses_json(&p, &u)})
        }).collect();
        return Ok(json!({"shared": v}).into());
    }
    let (r, info) = app.mutate(a, "Shared node", |p| {
        Ok(match a.op() {
            "share" => {
                let name = a.str("name").unwrap_or("");
                let (n, frame, mine) = match named(p)? {
                    Some((n, f)) => {
                        ensure!(a.get("node").is_none() && a.get("nodes").is_none(), "share takes a node, or with shared the name of one that is shared, not both");
                        ensure!(name.is_empty(), "'{}' has its name: op=rename gives it another", n.label);
                        (n, f, None)
                    }
                    None => {
                        let v = nodes_of(app, a, &seq)?;
                        ensure!(v.len() == 1, "share takes one node");
                        let (c, n) = v[0];
                        let old = super::color::ed_node(p, &seq, c, n).with_context(|| format!("no node {n} of clip:{c}"))?;
                        if old.shared.is_empty() {
                            ed::share_node(p, sid, c, n, name)?;
                        } else {
                            ensure!(name.is_empty() || name == old.label, "node {n} is shared already as '{}': op=rename gives it another name", old.label)
                        }
                        let x = p.seq(sid).and_then(|s| s.clip(c)).and_then(|c| c.grade.as_ref()).and_then(|g| g.node(n)).cloned().context("no such node")?;
                        (x, (seq.width, seq.height), Some(c))
                    }
                };
                let to = if a.get("clips").is_some() { a.need_clips("clips", app, &seq)? } else { vec![] };
                ensure!(mine.is_some() || !to.is_empty(), "clips is required: where the shared node goes");
                let to = if to.is_empty() { to } else { crate::applies::pictures(&seq, to)? };
                let new = ed::put_shared(p, sid, &to, &n, frame)?;
                let had: Vec<String> = to.iter().filter(|c| Some(**c) != mine && new.iter().all(|x| x.0 != **c)).map(|c| cid(*c)).collect();
                let mut o = json!({"shared": n.label, "nodes": new.iter().map(|(c, n)| format!("node:{c}/{n}")).collect::<Vec<_>>()});
                if !had.is_empty() {
                    o["had_it"] = json!(had)
                }
                o
            }
            "unlink" => {
                let v = nodes_of(app, a, &seq)?;
                for (c, n) in &v {
                    ed::unlink_node(p, sid, *c, *n)?
                }
                json!({"unlinked": v.iter().map(|(c, n)| format!("node:{c}/{n}")).collect::<Vec<_>>()})
            }
            "lock" => {
                let on = a.bool("on").unwrap_or(true);
                let v = nodes_of(app, a, &seq)?;
                for (c, n) in &v {
                    ed::lock_node(p, sid, *c, *n, on)?
                }
                json!({"locked": on})
            }
            _ => {
                let name = a.need("name")?;
                let (c, n) = nodes_of(app, a, &seq)?[0];
                let x = super::color::ed_node(p, &seq, c, n).with_context(|| format!("no node {n}"))?;
                ensure!(!x.shared.is_empty(), "node {n} is not shared: op=set with values {{label}} names a node of one clip");
                ensure!(!x.locked, "the shared node '{}' cannot be changed while its lock is on: op=lock with on: false unlocks it", x.label);
                ed::check_shared_name(p, &x.shared, name)?;
                ed::mutate_graph(p, sid, c, n, |g| {
                    crate::there::node(g, n)?.label = name.into();
                    Ok(())
                })?;
                json!({"shared": name})
            }
        })
    })?;
    Ok(with(info, r).into())
}
