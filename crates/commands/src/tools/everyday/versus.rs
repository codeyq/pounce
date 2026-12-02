use super::*;
use pn_model::edit as ed;
use std::collections::HashSet;

pub(super) fn tool() -> D {
    D { name: "timeline_compare", title: "Compare timelines", zh: "比较时间线", core: false, ro: true, destr: false, idem: true, ops: &[],
        desc: "What is different between two timelines of the project, such as two versions of a cut, or between one and a backup of it: clips that are only in one, that were moved to another time or track, that use another part of their source, that look or sound different (grade, effects, parameters, speed) or are linked otherwise. a: the older, b: the newer (default: the active one); either may be a state: timeline:3@snapshot:<name>, @rev:12, @step:3, @/path/to.pounce. Clips are the same where they have one id, else by what they show. summary counts; rows name every clip with its place in both; others: tracks, their order, markers, mix, settings. key, parts: what timeline(op=merge, changes) takes over into a.",
        schema: || req(obj(json!({"a": st("Timeline id or name, or timeline:3@<state>."), "b": st("The same; default: the active one."), "tracks": strs("Only these tracks: V1, A1..."), "limit": int("Most rows (default 300).")})), &["a"]), run }
}
/// A timeline of the project, or as it is in another state.
fn seq_of(app: &App, v: Option<&Value>) -> Result<SequenceRef> {
    Ok(seq_and_state(app, v)?.0)
}
fn seq_and_state(app: &App, v: Option<&Value>) -> Result<(SequenceRef, ed::Others)> {
    if let Some((id, state)) = v.and_then(Value::as_str).and_then(|t| t.strip_prefix("timeline:")).and_then(|t| t.split_once('@')) {
        let n: Id = id.trim().parse().ok().with_context(|| format!("'timeline:{id}' is no address: use timeline:3@{state}"))?;
        let p = super::super::differ::project(app, state)?;
        let s = p.seq(n).cloned().with_context(|| format!("no timeline:{n} in {state}. Timelines there: {}", p.sequences.values().map(|s| format!("{} (timeline:{})", s.name, s.id)).collect::<Vec<_>>().join(", ")))?;
        let (n, others) = ed::in_these_numbers(&app.project(), &p, &s, !state.ends_with(".pounce") && !state.starts_with("rev:"));
        let s = if n == *s { s } else { Arc::new(n) };
        return Ok((s, others));
    }
    Ok((app.seq(&Args::new(v.map_or(json!({}), |v| json!({"timeline": v})))?)?, Default::default()))
}
/// Differences of the other one taken over into this timeline.
pub(crate) fn merge(app: &App, a: &Args, s: &SequenceRef) -> Result<Out> {
    let (from, others) = seq_and_state(app, Some(a.get("from").context("from is required: another timeline (timeline:4), or a state of this one (timeline:3@snapshot:<name>)")?))?;
    ensure!(!Arc::ptr_eq(&from, s), "from is this timeline as it is now");
    let keys = a.strings("changes");
    let (done, info) = app.mutate(a, "Take over changes", |p| ed::take_over_from(p, s.id, &from, &others, &keys))?;
    let list: Vec<Value> = done.iter().map(|c| json!(c.key)).collect();
    Ok(with(info, json!({"taken_over": list, "from": {"timeline": format!("timeline:{}", from.id), "name": from.name}})).into())
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let (x, y) = (seq_of(app, a.get("a"))?, seq_of(app, a.get("b"))?);
    ensure!(!Arc::ptr_eq(&x, &y), "a and b are the same timeline");
    let only: HashSet<String> = a.strings("tracks").into_iter().map(|t| t.trim().to_uppercase()).collect();
    let there: Vec<String> = [&x, &y].iter().flat_map(|s| s.tracks().map(|t| s.track_label(t.id)).collect::<Vec<_>>()).collect();
    if let Some(t) = a.strings("tracks").iter().find(|t| !there.contains(&t.trim().to_uppercase())) {
        bail!("no track {t} in '{}' or '{}': the first has {}, the other {}", x.name, y.name, x.tracks().map(|t| x.track_label(t.id)).collect::<Vec<_>>().join(", "), y.tracks().map(|t| y.track_label(t.id)).collect::<Vec<_>>().join(", "))
    }
    let cmp = ed::compare(&x, &y);
    let f = |s: &Sequence, t: Time| s.rate.to_frame_round(t);
    let at = |s: &Sequence, c: Id| s.find(c).map(|(t, _, c)| (s.track_label(t.id), c.clone()));
    let place = |s: &Sequence, (t, c): &(String, ClipRef)| json!({"clip": cid(c.id), "track": t, "from_f": f(s, c.start), "to_f": f(s, c.end()), "tc": tc(s, c.start)});
    let seen = |l: &Option<(String, ClipRef)>| only.is_empty() || l.as_ref().is_some_and(|x| only.contains(&x.0));
    let mut n = std::collections::BTreeMap::new();
    let mut rows: Vec<Value> = vec![];
    let mut others: Vec<Value> = vec![];
    let mut count = |k: &'static str| *n.entry(k).or_insert(0usize) += 1;
    for c in &cmp.changes {
        let (kind, _) = c.key.split_once(':').unwrap_or((&c.key, ""));
        if !kind.ends_with("clip") {
            if !only.is_empty() {
                continue;
            }
            let what = if c.key.starts_with('+') { "added" } else if c.key.starts_with('-') { "removed" } else { "changed" };
            let mut o = json!({"key": c.key, "change": what, "of": kind.trim_start_matches(['+', '-'])});
            let name = match o["of"].as_str() {
                Some("track") => if c.a != 0 { x.track_label(c.a) } else { y.track_label(c.b) },
                Some("marker") => {
                    let m = y.markers.iter().find(|m| m.id == c.b).map(|m| (&y, m)).or(x.markers.iter().find(|m| m.id == c.a).map(|m| (&x, m)));
                    m.map_or(String::new(), |(s, m)| format!("{} {}", tc(s, m.t), m.name))
                }
                _ => String::new(),
            };
            if !name.is_empty() {
                o["name"] = json!(name.trim())
            }
            others.push(o);
            continue;
        }
        let (p, q) = (at(&x, c.a), at(&y, c.b));
        if !seen(&p) && !seen(&q) {
            continue;
        }
        let mut what = vec![];
        match (&p, &q) {
            (Some(_), None) => what.push("removed"),
            (None, _) => what.push("added"),
            _ => what.extend([("track", c.track), ("moved", c.moved), ("trimmed", c.trimmed), ("look", c.look), ("linked", c.links)].iter().filter(|k| k.1).map(|k| k.0)),
        }
        what.iter().for_each(|w| count(w));
        let mut o = json!({"key": c.key, "change": what, "name": q.as_ref().or(p.as_ref()).map_or("", |x| x.1.name.as_str())});
        if !c.parts().is_empty() {
            o["parts"] = json!(c.parts())
        }
        for (k, s, l) in [("a", &x, &p), ("b", &y, &q)] {
            if let Some(l) = l {
                o[k] = place(s, l)
            }
        }
        if let (Some((_, c1)), Some((_, d1))) = (&p, &q) {
            if c.trimmed && c1.has_source() {
                let r = |c: &Clip| { let (a, b) = c.source_range(); json!([(a.secs() * 1e6).round() / 1e6, (b.secs() * 1e6).round() / 1e6]) };
                o["source_s"] = json!({"a": r(c1), "b": r(d1)})
            }
            if c.look {
                // the rest in words, without what is identity and place
                let plain = |c: &Clip| {
                    let mut k = Clip { id: 0, link: 0, start: Time::ZERO, dur: Time::SECOND, src_in: Time::ZERO, key_origin: Time::ZERO, ..c.clone() };
                    k.fx.iter_mut().chain(&mut k.afx).for_each(|e| e.id = 0);
                    k.markers.iter_mut().for_each(|m| m.id = 0);
                    for g in k.grade.iter_mut().chain(&mut k.versions) {
                        let g = Arc::make_mut(g);
                        let ids: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
                        let to = |i: Id| ids.iter().position(|x| *x == i).map_or(0, |i| i as Id + 1);
                        g.output = to(g.output);
                        for n in &mut g.nodes {
                            (n.id, n.key_in) = (to(n.id), to(n.key_in));
                            n.inputs.iter_mut().for_each(|i| *i = to(*i));
                            n.windows.iter_mut().for_each(|w| w.id = 0);
                        }
                    }
                    k
                };
                let words = crate::words::clip(&plain(c1), &plain(d1), y.rate);
                if !words.is_empty() {
                    o["words"] = json!(words)
                }
            }
        }
        rows.push(o)
    }
    if only.is_empty() && cmp.same > 0 {
        *n.entry("same").or_insert(0) += cmp.same
    }
    let limit = a.i64("limit").unwrap_or(300) as usize;
    let total = rows.len();
    rows.truncate(limit);
    let t = |s: &Sequence| json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "frames": s.frame_count()});
    let mut o = json!({"a": t(&x), "b": t(&y), "summary": n, "rows": rows, "others": others});
    if total > limit {
        o["truncated"] = json!(format!("{limit} of {total} rows; raise limit"))
    }
    Ok(o.into())
}
