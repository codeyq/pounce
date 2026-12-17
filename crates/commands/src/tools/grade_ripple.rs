//! grade(op=ripple): the last change of one grade done to other clips, as the same values, as much more or less, or as many times as much; or a node of
//! it behind their grades (color-ripple).
use super::*;
use pn_model::edit::{self as ed, GradeChange, RippleBy};
use std::sync::Arc;

/// The last step that changed the grade of a clip in the picture: what was changed, and what the step is called.
pub(crate) fn last_change(doc: &pn_model::Document, seq: Id, clip: Id, node: Option<Id>) -> Result<(GradeChange, String)> {
    let of = |p: &Project| p.seq(seq).and_then(|s| s.clip(clip)).map(|c| c.grade.clone());
    let (pos, _) = doc.position();
    let mut after = doc.state(pos);
    for i in (1..=pos).rev() {
        let (Some(now), before) = (after.as_deref().and_then(&of), doc.state(i - 1)) else { break };
        // (its grade came with it)
        let Some(was) = before.as_deref().and_then(&of) else { break };
        let same = match (&was, &now) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            let mut change = ed::grade_change(was.as_deref(), now.as_deref());
            if let Some(n) = node.filter(|_| !change.came && !change.gone) {
                change = change.only(n)
            }
            if !change.is_empty() {
                let label = doc.history().get(i).map_or_else(String::new, |h| h.label.clone());
                return Ok((change, label));
            }
        }
        after = before;
    }
    let what = node.map_or("the grade".into(), |n| format!("node {n}"));
    bail!("nothing in the history has changed {what} of clip:{clip} since the clip is there: there is no last change")
}
/// Which of these clips the last step changed that changed the grade of any of them.
pub fn changed_last(doc: &pn_model::Document, seq: Id, clips: &[Id]) -> Vec<Id> {
    let (pos, _) = doc.position();
    let grades = |p: &Project| p.seq(seq).map(|s| clips.iter().map(|c| s.clip(*c).map(|c| c.grade.clone())).collect::<Vec<_>>());
    let mut after = doc.state(pos).as_deref().and_then(grades);
    for i in (1..=pos).rev() {
        let (Some(now), Some(was)) = (after, doc.state(i - 1).as_deref().and_then(grades)) else { break };
        let other = |k: &usize| match (&was[*k], &now[*k]) {
            (Some(Some(a)), Some(Some(b))) => !Arc::ptr_eq(a, b) && !ed::grade_change(Some(a), Some(b)).is_empty(),
            (Some(a), Some(b)) => a.is_some() != b.is_some(),
            _ => false,
        };
        let v: Vec<Id> = (0..clips.len()).filter(other).map(|k| clips[k]).collect();
        if !v.is_empty() {
            return v;
        }
        after = Some(was);
    }
    vec![]
}
/// Whose change or node it is: (clip, node).
fn source(app: &App, a: &Args, seq: &Sequence, clips: &[Id]) -> Result<(Id, Option<Id>)> {
    let from = a.get("from").is_some().then(|| a.clip("from", app, seq)).transpose()?;
    let (owner, node) = match a.str("node").filter(|n| n.starts_with("node:")) {
        Some(n) => match params::resolve(app, seq, n)? {
            params::Target::Node(c, n) => (Some(c), Some(n)),
            _ => bail!("'{n}' is not a node: use node:<clip>/<node>"),
        },
        None => (None, a.opt_id("node")?),
    };
    if let (Some(o), Some(f)) = (owner, from) {
        ensure!(o == f, "node is of clip:{o} and from is clip:{f}: give one of them")
    }
    let clip = match owner.or(from) {
        Some(c) => c,
        // the one of them that was changed last
        None => {
            if let Some(n) = node {
                bail!("node {n}: of which clip? Give from with it, or its address, node:<clip>/<node>")
            }
            ensure!(a.str("mode") != Some("append"), "whose node? Give its address, node:<clip>/<node>, or from (a clip)");
            match changed_last(&app.engine.doc, seq.id, clips)[..] {
                [one] => one,
                // (a version that they share: the change of one is that of all)
                [one, ref more @ ..] if seq.clip(one).is_some_and(|c| !c.shared.is_empty() && more.iter().all(|m| seq.clip(*m).is_some_and(|o| (o.media, &o.shared) == (c.media, &c.shared)))) => one,
                [] => bail!("nothing in the history has changed the grade of one of these clips since they are there: there is no last change"),
                [one, two, ..] => bail!("the last change was of several of these clips (clip:{one}, clip:{two}): say with from whose it is"),
            }
        }
    };
    let c = seq.clip(clip).with_context(|| format!("{clip} is no clip of the timeline: what changed in the grade of a timeline or a group is seen in all of it"))?;
    let node = node.map(|n| if n == 1 && c.grade.as_ref().is_some_and(|g| g.node(1).is_none()) { c.grade.as_ref().map_or(0, |g| g.nodes[0].id) } else { n });
    if let (Some(n), Some(g)) = (node.filter(|n| *n != 0), &c.grade) {
        crate::there::node(&mut Grade::clone(g), n)?;
    }
    Ok((clip, node.filter(|n| *n != 0)))
}
pub(super) fn ripple(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let mode = a.str("mode").unwrap_or("exact");
    let clips = match a.opt_id("group")? {
        Some(g) => {
            ensure!(app.project().groups.iter().any(|x| x.id == g), "no group:{g}");
            let v: Vec<Id> = seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.group == g).map(|c| c.id).collect();
            ensure!(!v.is_empty(), "no clip of this timeline is in group:{g}");
            v
        }
        None => crate::applies::pictures(seq, a.need_clips("clips", app, seq)?)?,
    };
    let (from, node) = source(app, a, seq, &clips)?;
    let clips: Vec<Id> = clips.into_iter().filter(|c| *c != from).collect();
    ensure!(!clips.is_empty(), "clip:{from} is where the change is: name the clips that should follow it");
    let c = seq.clip(from).context("no such clip")?;
    // (what is done to a version that a source shares is done in every clip that uses it: once more would be twice)
    let with_it = |o: &Clip| !c.shared.is_empty() && (o.media, &o.shared) == (c.media, &c.shared);
    let (have, clips): (Vec<Id>, Vec<Id>) = clips.into_iter().partition(|i| seq.clip(*i).is_some_and(|o| with_it(o)));
    ensure!(!clips.is_empty(), "these clips use the version '{}' that clip:{from} uses: what was changed there is changed in all of them already", c.shared);
    let had: Vec<Value> = have.iter().map(|i| json!({"clip": cid(*i), "why": format!("it uses the version '{}' as clip:{from} does, and has the change already", c.shared)})).collect();
    let origin = c.key_origin;
    let p0 = app.project();
    let mut o = json!({"from": cid(from), "mode": mode});
    if mode == "append" {
        let g = c.grade.as_ref().with_context(|| format!("clip:{from} has no grade, so no node that could be put behind others"))?;
        let x = g.node(node.unwrap_or(g.output)).with_context(|| format!("clip:{from} has no node at the end of its grade: name one"))?.clone();
        ensure!(matches!(x.kind, NodeType::Corrector | NodeType::Fx | NodeType::Transform), "node {} joins or splits others: by itself it is nothing to append", x.id);
        let (made, info) = app.mutate(a, "Append node", |p| {
            let mut made = vec![];
            for id in &clips {
                let to = p.seq(seq.id).and_then(|s| s.clip(*id)).map(|c| (c.grade.as_ref().map(|g| g.output), c.key_origin)).context("no such clip")?;
                let n = Node { key_in: 0, ..ed::node_later(&x, to.1 - origin) };
                let new = match to.0 {
                    Some(after) => ed::paste_nodes(p, seq.id, *id, &[n], &[], Some(after))?[0],
                    // a clip without a grade gets this node and no empty one before it
                    None => {
                        let empty = ed::mutate_grade(p, seq.id, *id, |g| Ok(g.output))?;
                        let new = ed::paste_nodes(p, seq.id, *id, &[n], &[], Some(empty))?[0];
                        ed::remove_node(p, seq.id, *id, empty)?;
                        new
                    }
                };
                made.push((*id, new))
            }
            Ok(made)
        })?;
        if x.key_in != 0 {
            crate::value::warn(format!("node {} had its key from another node: the copies have none", x.id))
        }
        if !x.lut.is_empty() {
            crate::look_space::say(app, seq.id, &clips)
        }
        leaves::group_is_not_taken(&p0, c, "what is appended are");
        if !had.is_empty() {
            o["skipped"] = json!(had)
        }
        o["node"] = json!(format!("node:{from}/{}", x.id));
        o["made"] = json!(made.iter().take(60).map(|(c, n)| format!("node:{c}/{n}")).collect::<Vec<_>>());
        return Ok(with(info, o).into());
    }
    let by = match mode {
        "exact" => RippleBy::Exact,
        "offset" => RippleBy::Offset,
        "percentage" => RippleBy::Percentage,
        m => bail!("mode of op=ripple is exact, offset, percentage or append, not {m}"),
    };
    let (change, step) = last_change(&app.engine.doc, seq.id, from, node)?;
    if let Some(why) = change.why_not(by) {
        bail!("the last change of clip:{from} ('{step}') cannot be rippled so: {why}; nothing was done")
    }
    let (mut can, mut skipped) = (vec![], had);
    for id in clips {
        match change.no_place(seq.clip(id).and_then(|c| c.grade.as_deref()), by) {
            Some(why) => skipped.push(json!({"clip": cid(id), "why": why})),
            None => can.push(id),
        }
    }
    ensure!(!can.is_empty(), "none of these clips has what was changed in clip:{from} ('{step}'): clip {}: {}; nothing was done", skipped[0]["clip"].as_str().unwrap_or(""), skipped[0]["why"].as_str().unwrap_or(""));
    let (done, info) = app.mutate(a, "Ripple grade", |p| {
        can.iter().for_each(|id| pn_model::copies::onto(&c.by_ai, *id));
        can.iter().map(|id| Ok((*id, ed::ripple_grade(p, seq.id, *id, &change, by, origin)?))).collect::<Result<Vec<_>>>()
    })?;
    if change.pipeline.is_some() || change.nodes.iter().any(|n| n.old.lut != n.new.lut) {
        crate::look_space::say(app, seq.id, &can)
    }
    let what: Vec<Value> = change.nodes.iter().map(|n| of_node(from, n)).collect();
    o["step"] = json!(step);
    o["change"] = json!(what);
    if let Some([old, new]) = &change.pipeline {
        o["pipeline"] = json!({"was": old, "is": new})
    }
    o["clips"] = json!(done.iter().take(60).map(|(c, _)| cid(*c)).collect::<Vec<_>>());
    if done.len() > 60 {
        o["clips_more"] = json!(done.len() - 60)
    }
    let held: Vec<Value> = done.iter().filter(|d| !d.1.1.is_empty()).take(60).map(|(c, d)| json!({"clip": cid(*c), "params": d.1})).collect();
    if !held.is_empty() {
        o["at_limit"] = json!(held)
    }
    if !skipped.is_empty() {
        o["skipped_more"] = json!(skipped.len().saturating_sub(60));
        skipped.truncate(60);
        o["skipped"] = json!(skipped)
    }
    Ok(with(info, o).into())
}
fn of_node(clip: Id, n: &ed::NodeChange) -> Value {
    let s = n.new.schema();
    let show = |p: &ParamSet, s: &ParamSchema, id: &str| match (p.find(id), s.def(id)) {
        (Some(v), Some(_)) if v.keys.is_some() => json!("keyframes"),
        (Some(v), Some(d)) => pn_model::spoken::show_value(s.id, d, &pn_model::params::value_json(d, &v.v)),
        (None, Some(d)) => pn_model::spoken::show_value(s.id, d, &pn_model::params::value_json(d, &d.def)),
        _ => Value::Null,
    };
    let mut o = json!({"node": format!("node:{clip}/{}", n.new.id)});
    if !n.params.is_empty() {
        o["params"] = n.params.iter().map(|id| (id.to_string(), json!({"was": show(&n.old.params, s, id), "is": show(&n.new.params, s, id)}))).collect::<serde_json::Map<_, _>>().into()
    }
    if !n.curves.is_empty() {
        o["curves"] = json!(n.curves)
    }
    let windows = n.windows.len() + n.new.windows.len() - n.added;
    if windows > 0 {
        o["windows"] = json!(windows)
    }
    if n.old.enabled != n.new.enabled {
        o["enabled"] = json!(n.new.enabled)
    }
    if (&n.old.lut, n.old.lut_mix) != (&n.new.lut, n.new.lut_mix) {
        o["lut"] = json!({"was": [json!(n.old.lut), pn_model::params::num(n.old.lut_mix)], "is": [json!(n.new.lut), pn_model::params::num(n.new.lut_mix)]})
    }
    o
}
