//! What is different between two states (mcp-diff): of the project, of a timeline, of a grade; of now, of a revision, of a snapshot, of a project file. In
//! words for reading, and as a difference that can be applied: what it is applied to becomes the other one, or it is refused.
use super::snapshots::{content, hash, project_of, state};
use super::*;
use crate::{diff, steps, words};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "diff", title: "Differences", zh: "状态差异", core: false, ro: false, destr: false, idem: true, ops: &["compare", "apply"],
            desc: "What is different between two states. op=compare(a, b=now): a and b are states of the project: now, rev:12 (a revision of this session), step:3 (of the history), snapshot:<name or id>, the path of a .pounce file; or a timeline of one, timeline:3@snapshot:first cut; or a grade, clip:12, clip:12/version:1, still:6, also with @state. Answers the changes in words; as=json adds the difference itself, which op=apply(patch, to?) makes: the project (one undo step), the timeline, or the grade of the clip to becomes b. What is applied to has to be a, else nothing is changed.",
            schema: || obj(json!({"a": st("A state: now, rev:12, step:3, snapshot:<name>, a .pounce file, timeline:3, clip:12, still:6; @state behind one of the last three."), "b": st("The other one (default: now)."), "as": en(&["words", "json"], "compare: words (default), or with the difference that can be applied."), "patch": json!({"type": "object", "description": "apply: the difference, as compare gave it."}), "to": st("apply: the clip whose grade it is (default: the one that was compared).")})),
            run }.into(),
    ]
}
/// A grade whose nodes and windows are counted from 1: two grades differ in what they are, not in the numbers that they got. And the numbers they have.
pub(super) fn counted(g: &Grade) -> (Grade, Vec<Id>, Vec<Id>) {
    let nodes: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
    let windows: Vec<Id> = g.nodes.iter().flat_map(|n| n.windows.iter().map(|w| w.id)).collect();
    let to = |i: &mut Id| *i = nodes.iter().position(|n| n == i).map_or(0, |k| k as Id + 1);
    let mut g = g.clone();
    numbers(&mut g, &to, &|w| *w = windows.iter().position(|x| x == w).map_or(0, |k| k as Id + 1));
    (g, nodes, windows)
}
fn numbers(g: &mut Grade, node: &dyn Fn(&mut Id), window: &dyn Fn(&mut Id)) {
    for n in &mut g.nodes {
        node(&mut n.id);
        n.inputs.iter_mut().filter(|i| **i != 0).for_each(node);
        for i in [&mut n.key_in, &mut n.inside, &mut n.output].into_iter().filter(|i| **i != 0) {
            node(i)
        }
        n.windows.iter_mut().for_each(|w| window(&mut w.id));
    }
    if g.output != 0 {
        node(&mut g.output)
    }
    g.layers.iter_mut().for_each(node);
}
enum Side {
    Project(Box<Project>),
    Timeline(Id, Box<Sequence>),
    /// Where it is, and the grade there.
    Grade(String, Box<Grade>),
}
/// A state of the project.
pub(super) fn project(app: &App, s: &str) -> Result<Project> {
    let doc = &app.engine.doc;
    let number = |x: &str| x.trim().parse::<u64>().with_context(|| format!("'{s}': a number follows, e.g. rev:12"));
    Ok(match s.split_once(':') {
        _ if s == "now" => Project::clone(&app.project()),
        Some(("rev", n)) => {
            let n = number(n)?;
            let p = app.together.state(n).with_context(|| format!("there is no revision {n} any more, or not yet; it is {} now", doc.revision()))?;
            Project::clone(&p)
        }
        Some(("step", n)) => {
            let n = number(n)? as usize;
            let last = doc.history().len().saturating_sub(1);
            ensure!(n <= last, "there is no step {n}: the history has 0 to {last}");
            let p = doc.state_at(n)?;
            Project::clone(&p)
        }
        Some(("snapshot", id)) => state(&app.project(), id)?,
        _ if s.ends_with(".pounce") => pn_model::serialize::load_project(&abs_path(s)).with_context(|| format!("cannot open {s}"))?,
        _ => bail!("'{s}' is no state: use now, rev:12, step:3, snapshot:<name>, or the path of a .pounce file"),
    })
}
fn side(app: &App, s: &str) -> Result<Side> {
    let own = ["timeline:", "clip:", "still:"].iter().any(|k| s.starts_with(k));
    if !own {
        return Ok(Side::Project(Box::new(project(app, s)?)));
    }
    let (what, of) = s.split_once('@').unwrap_or((s, "now"));
    let p = project(app, of)?;
    let (kind, rest) = what.split_once(':').unwrap_or((what, ""));
    let (id, version) = rest.split_once("/version:").map_or((rest, None), |(a, b)| (a, Some(b)));
    let n: Id = id.trim().parse().ok().with_context(|| format!("'{what}' is no address: use timeline:3, clip:12, clip:12/version:1 or still:6"))?;
    Ok(match kind {
        "timeline" => Side::Timeline(n, Box::new(Sequence::clone(p.seq(n).with_context(|| format!("no timeline:{n} in {of}"))?))),
        "still" => {
            let x = p.stills.iter().find(|x| x.id == n).with_context(|| format!("no still:{n} in {of}"))?;
            Side::Grade(what.into(), Box::new(Grade::clone(&x.grade)))
        }
        _ => {
            let c = p.sequences.having_id(n).find_map(|q| q.clip(n)).with_context(|| format!("no clip:{n} in {of}"))?;
            let g = match version {
                None => c.grade.as_ref().map(|g| Grade::clone(g)).unwrap_or_default(),
                Some(v) => {
                    let i: usize = v.trim().parse().ok().with_context(|| format!("'{v}' is no number of a version"))?;
                    let v = c.versions.get(i).with_context(|| format!("clip:{n} has no version {i}: it has {}", c.versions.len()))?;
                    Grade::clone(v)
                }
            };
            Side::Grade(what.into(), Box::new(g))
        }
    })
}
/// The agents who made the grade of a clip, or that of a still.
fn makers(app: &App, s: &str) -> Result<Vec<String>> {
    let (what, of) = s.split_once('@').unwrap_or((s, "now"));
    let p = project(app, of)?;
    let id = what.split_once(':').and_then(|x| x.1.split('/').next()).and_then(|n| n.trim().parse::<Id>().ok()).unwrap_or(0);
    Ok(match what.starts_with("still:") {
        true => pn_model::copies::of_still(&p, id),
        false => p.sequences.having_id(id).find_map(|q| q.clip(id)).map(|c| crate::makers::agents_of(&c.by_ai, &["colour"])).unwrap_or_default(),
    })
}
/// (what it is, its value, the kind and place of a difference of it)
fn value(s: &Side) -> Result<(Value, Value)> {
    Ok(match s {
        Side::Project(p) => (content(p)?, json!({"of": "project"})),
        Side::Timeline(id, q) => (serde_json::to_value(&**q)?, json!({"of": "timeline", "at": format!("timeline:{id}")})),
        Side::Grade(at, g) => (serde_json::to_value(counted(g).0)?, json!({"of": "grade", "at": at})),
    })
}
fn compare(app: &App, a: &Args) -> Result<Value> {
    let (x, y) = (side(app, a.need("a")?)?, side(app, a.str("b").unwrap_or("now"))?);
    // (a grade or a timeline is compared with one of now, when b says only when)
    let w = match (&x, &y) {
        (Side::Project(p), Side::Project(q)) => diff::project(p, q),
        (Side::Timeline(_, p), Side::Timeline(_, q)) => diff::sequence(p, q),
        (Side::Grade(_, p), Side::Grade(_, q)) => {
            let mut w = vec![];
            words::grade(&mut w, Some(&**p), Some(&**q));
            json!({"grade": w})
        }
        _ => bail!("a and b are not of one kind: two states of the project, two timelines, or two grades"),
    };
    let ((u, about), (v, _)) = (value(&x)?, value(&y)?);
    let mut o = json!({"same": u == v, "diff": w});
    if a.str("as") == Some("json") {
        let mut p = about;
        (p["from"], p["to"], p["change"]) = (json!(hash(&u)), json!(hash(&v)), steps::diff(&u, &v));
        let by = if matches!(y, Side::Grade(..)) { makers(app, a.str("b").unwrap_or(""))? } else { vec![] };
        if !by.is_empty() {
            p["by"] = json!(by)
        }
        o["patch"] = p;
    }
    Ok(o)
}
/// What `v` becomes by the change, if it is what the change begins with.
fn changed(v: Value, patch: &Value, what: &str) -> Result<Value> {
    ensure!(patch["from"] == json!(hash(&v)), "patch: {what} is not what this difference begins with; nothing was changed. Compare again, with {what} as a");
    let mut v = v;
    let mut d = patch["change"].clone();
    steps::apply(&mut v, &mut d).context("patch: the difference cannot be applied; nothing was changed")?;
    ensure!(patch["to"] == json!(hash(&v)), "patch: what came out is not what the difference leads to; nothing was changed");
    Ok(v)
}
/// (What it is applied to is read before it is put in: where somebody has changed that meanwhile it is asked again whether it is what the change begins with.)
fn apply(app: &App, a: &Args) -> Result<Out> {
    app.of_what_is(|| applied(app, a))
}
fn applied(app: &App, a: &Args) -> Result<Out> {
    let patch = a.get("patch").filter(|p| p.is_object()).context("'patch' is required: the difference that compare(as=json) gives")?.clone();
    const KNOWN: [&str; 6] = ["of", "at", "from", "to", "change", "by"];
    if let Some(k) = patch.as_object().into_iter().flatten().map(|x| x.0).find(|k| !KNOWN.contains(&k.as_str())) {
        bail!("patch: there is no '{k}'; it has {}", KNOWN.join(", "))
    }
    let p = app.project();
    match patch["of"].as_str() {
        Some("project") => {
            ensure!(a.get("to").is_none(), "to is for a difference of grades");
            let new = project_of(changed(content(&p)?, &patch, "the project")?)?;
            // (a difference that changes a record of whose voice may be used is the person's to apply)
            pn_model::decisions::check(&p, &Project { uuid: p.uuid.clone(), consents: new.consents.clone(), ..Default::default() })?;
            pn_base::fault::step("read");
            let (_, info) = app.mutate(a, "Apply difference", |q| {
                crate::as_read(q.is_as(&p))?;
                let (keep, home, ui) = (q.snapshots.clone(), q.handoffs.clone(), q.ui.clone());
                crate::versions::bring_back(q, new);
                (q.snapshots, q.handoffs, q.ui) = (keep, home, ui);
                Ok(())
            })?;
            Ok(with(info, json!({"applied": "project"})).into())
        }
        Some("timeline") => {
            let at = patch["at"].as_str().unwrap_or("");
            let id = parse_id(at.trim_start_matches("timeline:")).with_context(|| format!("patch: '{at}' is no timeline"))?;
            let q = p.seq(id).with_context(|| format!("no {at}"))?;
            let new: Sequence = serde_json::from_value(changed(serde_json::to_value(&**q)?, &patch, at)?).context("patch: this is no timeline any more")?;
            ensure!(new.id == id, "patch: the difference makes another timeline of it");
            pn_base::fault::step("read");
            let (_, info) = app.mutate(a, "Apply difference", |p| {
                crate::as_read(p.seq(id).is_some_and(|s| **s == **q))?;
                *p.seq_mut(id)? = new;
                Ok(())
            })?;
            Ok(with(info, json!({"applied": at})).into())
        }
        Some("grade") => {
            let seq = app.seq(a)?;
            let at = a.str("to").or(patch["at"].as_str()).unwrap_or("");
            let id = at.strip_prefix("clip:").and_then(parse_id).with_context(|| format!("to: '{at}' is no clip; name the one whose grade it is (clip:12)"))?;
            let c = seq.clip(id).with_context(|| format!("no clip:{id} in timeline '{}'", seq.name))?;
            let now = c.grade.as_ref().map(|g| Grade::clone(g)).unwrap_or_default();
            let (now, nodes, windows) = counted(&now);
            let new: Grade = serde_json::from_value(changed(serde_json::to_value(&now)?, &patch, &format!("the grade of clip:{id}"))?).context("patch: this is no grade any more")?;
            let sid = seq.id;
            // (it is also of whoever made the grade that it leads to)
            pn_model::by_ai::made_with(&patch["by"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect::<Vec<_>>());
            pn_base::fault::step("read");
            let (_, info) = app.mutate(a, "Apply difference", |p| {
                crate::as_read(p.clip_mut(sid, id)?.grade == c.grade)?;
                // the nodes that are there keep their numbers, those that come get new ones
                let count = new.nodes.len();
                let held: usize = new.nodes.iter().map(|n| n.windows.len()).sum();
                let mut more = |mut l: Vec<Id>, n: usize| -> Vec<Id> {
                    while l.len() < n {
                        l.push(p.new_id())
                    }
                    l
                };
                let (nodes, windows) = (more(nodes, count), more(windows, held));
                let mut new = new;
                let to = |l: &[Id], i: &mut Id| *i = l.get((*i as usize).wrapping_sub(1)).copied().unwrap_or(0);
                numbers(&mut new, &|i| to(&nodes, i), &|i| to(&windows, i));
                p.clip_mut(sid, id)?.grade = (new != Grade::default()).then(|| std::sync::Arc::new(new));
                Ok(())
            })?;
            Ok(with(info, json!({"applied": format!("clip:{id}")})).into())
        }
        _ => bail!("patch: of is project, timeline or grade: give the patch as compare(as=json) gave it"),
    }
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "compare" => Ok(compare(app, a)?.into()),
        _ => apply(app, a),
    }
}
