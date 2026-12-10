//! Taking back what one actor did, from under what others did since: each step as the change from after it to before it, merged into what is
//! there now (`pn_model::merge3`). Nothing is taken back when somebody built on it; what stands in the way is named with who did it.
use crate::*;
use pn_model::merge3::{self, Conflict};
use std::collections::HashMap;

/// Steps taken back, by serial: the serial of the step that did it. It counts as long as that step is part of the state.
static TAKEN: Mutex<Option<HashMap<u64, u64>>> = Mutex::new(None);
fn taken(serial: u64, current: &[u64]) -> bool {
    TAKEN.lock().as_ref().and_then(|m| m.get(&serial).copied()).is_some_and(|by| current.contains(&by))
}
/// It is a step that took others back: no work of who asked for it, so that asking again goes further back.
fn takes(serial: u64) -> bool {
    TAKEN.lock().as_ref().is_some_and(|m| m.values().any(|by| *by == serial))
}
/// Steps by which undo took back one's own from under what others had saved, by serial. They are no work of their own: undo goes on behind them, and redo takes them off
/// again, so that both are what they are in a film that nobody shares (collab-live).
static UNDER: Mutex<std::collections::BTreeSet<u64>> = Mutex::new(std::collections::BTreeSet::new());
fn is_under(serial: u64) -> bool {
    UNDER.lock().contains(&serial)
}
/// Undo and redo where what others have saved came in, for whoever asks: from under it. None: as ever.
pub(crate) fn beside_others(app: &App, a: &Args) -> Result<Option<Out>> {
    let doc = &app.engine.doc;
    if a.get("actor").is_some() || !matches!(a.op(), "undo" | "redo") || UNDER.lock().is_empty() && !doc.undo_stops() {
        return Ok(None);
    }
    let (hist, rev) = (doc.history(), doc.revision());
    let pos = hist.iter().position(|h| h.current).unwrap_or(0);
    let (here, next) = (is_under(hist[pos].serial), hist.get(pos + 1).is_some_and(|h| is_under(h.serial)));
    let n = a.i64("count").unwrap_or(1);
    ensure!((1..=1000).contains(&n), "count must be 1 to 1000, not {n}");
    if let Some(e) = expected(a).filter(|e| *e != rev) {
        bail!("project changed: expected revision {e} but it is {rev}. Re-read the state (timeline_get / project_get) and retry.")
    }
    // so many of those steps, off the top or back onto it
    let moved = |by: i64| -> Result<Option<Out>> {
        let before = doc.snapshot();
        let done = doc.step_if(Some(rev), by)?;
        ensure!(done > 0, "nothing to {}", a.op());
        let (undo, redo) = labels(doc, &pn_model::actor());
        Ok(Some(json!({"steps": done, "rev": doc.revision(), "diff": diff::project(&before, &doc.snapshot()), "undo": undo, "redo": redo}).into()))
    };
    match a.op() {
        "redo" if here => moved(-(hist[..=pos].iter().rev().take_while(|h| is_under(h.serial)).count() as i64).min(n)),
        "redo" => {
            ensure!(!next, "nothing to redo");
            Ok(None)
        }
        // (a step that redo took off is put back)
        _ if next => moved((hist[pos + 1..].iter().take_while(|h| is_under(h.serial)).count() as i64).min(n)),
        _ if !here && !doc.undo_stops() => Ok(None),
        _ => {
            let alone = |v: Value| Args::new(v);
            let a = alone(json!({"op": "undo", "count": n, "dry_run": a.bool("dry_run") == Some(true)}))?;
            let ahead: Vec<u64> = hist[pos + 1..].iter().map(|h| h.serial).collect();
            let plain = !ahead.iter().any(|s| is_under(*s) || takes(*s));
            if !ahead.is_empty() && plain && a.bool("dry_run") != Some(true) {
                // what was undone since the others came is taken back as steps of its own: redo has it, though a step is made now (looked at first: nothing is moved for
                // an undo that cannot be done)
                take(app, &alone(json!({"op": "undo", "count": n, "dry_run": true}))?, None, true)?;
                doc.step_if(Some(rev), ahead.len() as i64)?;
                for s in ahead.iter().rev() {
                    take(app, &alone(json!({"op": "undo"}))?, Some(&[*s]), true)?;
                }
            }
            loop {
                let at = doc.position().1;
                let o = take(app, &a, None, true)?;
                // (of a step that others have overruled nothing is left to take back: on to the one before it)
                if doc.position().1 != at || a.bool("dry_run") == Some(true) {
                    return Ok(Some(o));
                }
            }
        }
    }
}
/// The steps that undo and redo are about next, by their names, for `who`.
pub fn labels(doc: &Document, who: &str) -> (Option<String>, Option<String>) {
    let plain = || (doc.undo_label(), doc.redo_label());
    let stops = doc.undo_stops();
    if UNDER.lock().is_empty() && !stops {
        return plain();
    }
    let hist = doc.history();
    let pos = hist.iter().position(|h| h.current).unwrap_or(0);
    let (here, next) = (is_under(hist[pos].serial), hist.get(pos + 1).is_some_and(|h| is_under(h.serial)));
    if !here && !next && !stops {
        return plain();
    }
    // (what a step took back)
    let of = |i: usize| TAKEN.lock().as_ref().and_then(|m| m.iter().find(|x| *x.1 == hist[i].serial).map(|x| *x.0)).and_then(|s| hist.iter().find(|h| h.serial == s)).map(|h| h.label.clone());
    let serials: Vec<u64> = hist.iter().take(pos + 1).map(|h| h.serial).collect();
    let own = || hist.iter().take(pos + 1).skip(1).rev().find(|h| is(&h.actor, who) && !taken(h.serial, &serials) && !takes(h.serial)).map(|h| h.label.clone());
    let undo = if next { of(pos + 1) } else if !here && !stops { doc.undo_label() } else { own() };
    let redo = if here { of(pos) } else if next { None } else { doc.redo_label() };
    (undo, redo)
}
/// "agent:claude" by its name with or without the prefix.
pub fn is(actor: &str, wanted: &str) -> bool {
    actor == wanted || actor.strip_prefix("agent:") == Some(wanted)
}
/// The numbers of the steps that are part of the project now and that `its` says yes to, the newest first: not those that were taken back, nor those that took back.
pub(crate) fn open_steps(app: &App, its: impl Fn(&pn_model::HistoryItem) -> bool) -> Vec<u64> {
    let hist = app.engine.doc.history();
    let pos = hist.iter().position(|h| h.current).unwrap_or(0);
    let serials: Vec<u64> = hist.iter().take(pos + 1).map(|h| h.serial).collect();
    hist.iter().take(pos + 1).skip(1).rev().filter(|h| its(h) && !taken(h.serial, &serials) && !takes(h.serial)).map(|h| h.serial).collect()
}
/// Takes back these steps as one, from under what came after them.
pub(crate) fn take_these_back(app: &App, steps: &[u64], label: &str) -> Result<Out> {
    let a = Args::new(json!({"op": "undo", "label": label}))?;
    take(app, &a, Some(steps), false)
}
/// Takes back the last `count` steps of an actor, or one step by its place in the history.
pub fn take_back(app: &App, a: &Args) -> Result<Out> {
    take(app, a, None, false)
}
/// `under`: undo does it, from under what others have saved (`UNDER`).
fn take(app: &App, a: &Args, these: Option<&[u64]>, under: bool) -> Result<Out> {
    let doc = &app.engine.doc;
    for _ in 0..4 {
        let hist = doc.history();
        let pos = hist.iter().position(|h| h.current).unwrap_or(0);
        let serials: Vec<u64> = hist.iter().take(pos + 1).map(|h| h.serial).collect();
        let open = |i: usize| i > 0 && i <= pos && !taken(hist[i].serial, &serials);
        // (undo does not go behind what others have saved: one's own steps of before are taken back from under it)
        let me = pn_model::actor();
        let who = a.str("actor").or((a.op() == "undo").then_some(me.as_str()));
        let steps: Vec<usize> = match who {
            _ if these.is_some() => (1..=pos).rev().filter(|i| open(*i) && these.is_some_and(|t| t.contains(&hist[*i].serial))).collect(),
            Some(who) if a.op() == "undo" => {
                let n = a.i64("count").unwrap_or(1);
                ensure!((1..=1000).contains(&n), "count must be 1 to 1000, not {n}");
                let v: Vec<usize> = (1..=pos).rev().filter(|i| is(&hist[*i].actor, who) && open(*i) && !takes(hist[*i].serial)).take(n as usize).collect();
                let mut all: Vec<&str> = hist.iter().take(pos + 1).skip(1).map(|h| if h.actor.is_empty() { "unknown" } else { &h.actor }).collect();
                all.sort_unstable();
                all.dedup();
                ensure!(!v.is_empty(), "there is no step of '{who}' to take back. Steps were made by: {}", if all.is_empty() { "nobody".into() } else { all.join(", ") });
                v
            }
            _ => {
                let i = a.i64("index").context("index is required: which step (history op=list)")?;
                let i = usize::try_from(i).ok().filter(|i| *i >= 1 && *i <= pos).with_context(|| format!("there is no step {i} to take back: 1 to {pos} (history op=list)"))?;
                ensure!(open(i), "step {i} ('{}') was taken back already", hist[i].label);
                vec![i]
            }
        };
        ensure!(!steps.is_empty(), "the step was taken back already");
        let (base, rev) = doc.now();
        // what is taken back was seen at this revision: somebody's step since then is not merged with unseen
        if let Some(e) = expected(a).filter(|e| *e != rev) {
            bail!("project changed: expected revision {e} but it is {rev}. Re-read the state (timeline_get / project_get) and retry.")
        }
        let mut now = (*base).clone();
        for i in &steps {
            let (after, before) = (doc.state_at(*i)?, doc.state_at(*i - 1)?);
            let merge = if under { merge3::merge_beside } else { merge3::merge };
            now = merge(&after, &now, &before).map_err(|c| refused(app, &hist, *i, pos, &c))?;
        }
        // what an agent did in a step that stays after them stays noted, also where one that is taken back had done the same, and so does the colour
        // of a clip that a step of anybody gave a version of an agent (ai-provenance)
        let (first, versions) = (steps.iter().copied().min().unwrap_or(pos), pn_model::by_ai::versions_made(&base));
        for k in (first + 1..=pos).filter(|k| !steps.contains(k) && open(*k) && !takes(hist[*k].serial) && (versions || hist[*k].actor.starts_with("agent:"))) {
            let (before, after) = (doc.state_at(k - 1)?, doc.state_at(k)?);
            pn_model::by_ai::again(&before, &after, &hist[k].actor, &mut now);
        }
        let names: Vec<Value> = steps.iter().map(|i| json!({"index": i, "label": hist[*i].label, "actor": hist[*i].actor})).collect();
        let d = diff::project(&base, &now);
        if a.bool("dry_run") == Some(true) {
            return Ok(json!({"dry_run": true, "rev": rev, "would_take_back": names, "diff": d}).into());
        }
        app.together.respected(&base, &now, false)?;
        let label = a.str("label").filter(|l| !crate::args::blank(l)).map(String::from).unwrap_or_else(|| {
            let first = &hist[steps[0]];
            let who = if first.actor.is_empty() { String::new() } else { format!(" ({})", first.actor) };
            if steps.len() == 1 { format!("Take back: {}{who}", first.label) } else { format!("Take back {} steps{who}", steps.len()) }
        });
        let mut late = false;
        // what those steps took away was in the project before
        let had = steps.iter().filter_map(|i| doc.state(*i - 1)).collect();
        let take = |p: &mut Project| {
            // (as in `together::rebased`)
            if doc.revision() != rev {
                late = true;
                bail!("late")
            }
            *p = now.clone();
            Ok(())
        };
        let at = doc.position().1;
        let r = pn_model::fence::back_to(had, || doc.edit_in(crate::bound::opened(), None, &label, "", take));
        match r {
            Ok(((), rev)) => {
                let by = doc.position().1;
                let mut t = TAKEN.lock();
                let m = t.get_or_insert_default();
                for i in &steps {
                    // (where nothing of it was left no step was made: it counts as taken back by itself, and the step that stands there has taken back nothing)
                    m.insert(hist[*i].serial, if by == at { hist[*i].serial } else { by });
                }
                drop(t);
                if under && by != at {
                    UNDER.lock().insert(by);
                }
                let (undo, redo) = labels(doc, &me);
                return Ok(json!({"taken_back": names, "rev": rev, "diff": d, "undo": undo, "redo": redo}).into());
            }
            Err(_) if late => continue,
            Err(e) => return Err(e),
        }
    }
    bail!("the project changes faster than the step can be taken back; nothing was changed")
}
/// What stands in the way, with the last step that touched it.
fn refused(app: &App, hist: &[pn_model::HistoryItem], step: usize, pos: usize, c: &[Conflict]) -> AnyError {
    let doc = &app.engine.doc;
    let serials: Vec<u64> = hist.iter().take(pos + 1).map(|h| h.serial).collect();
    let (after, before) = (doc.state(step), doc.state(step - 1));
    // what stands in the way of it in a state
    let in_the_way = |s: &Project, c: &Conflict| -> Option<String> {
        let r = merge3::merge(after.as_deref()?, s, before.as_deref()?).err()?;
        r.into_iter().find(|x| x.object == c.object && x.field == c.field).map(|x| x.text)
    };
    let since = |c: &Conflict| -> Option<usize> {
        let touched = |i: &usize| {
            let (Some(a), Some(b)) = (doc.state(i - 1), doc.state(*i)) else { return false };
            together::touched(&a, &b).show().iter().any(|s| *s == c.object || s.starts_with(&format!("{} ", c.object)))
        };
        // the last one that did it and is there: no step that was taken back, and none that took back what was
        let stands = |i: &usize| {
            let h = &hist[*i];
            !takes(h.serial) && !taken(h.serial, &serials)
        };
        let brought = |i: &usize| doc.state(i - 1).zip(doc.state(*i)).is_some_and(|(a, b)| in_the_way(&a, c) != in_the_way(&b, c));
        let all = || (step + 1..=pos).rev();
        // (what is of no object of its own, a marker, is known by what it brought alone)
        all().find(|i| stands(i) && touched(i) && brought(i)).or_else(|| all().find(touched)).or_else(|| all().find(|i| stands(i) && brought(i)))
    };
    let mut lines: Vec<String> = c
        .iter()
        .take(4)
        .map(|c| {
            let by = since(c).map_or(String::new(), |i| format!(" (step {i} '{}' by {})", hist[i].label, if hist[i].actor.is_empty() { "somebody" } else { &hist[i].actor }));
            format!("{}{} {}{by}", c.object, if c.field.is_empty() { String::new() } else { format!(" {}", c.field) }, c.text)
        })
        .collect();
    if c.len() > 4 {
        lines.push(format!("and {} more", c.len() - 4));
    }
    anyhow!("step {step} '{}' cannot be taken back by itself, later steps build on it: {}. Nothing was changed. Take the later step back first (history op=revert, index), or undo to before it (history op=jump)", hist[step].label, lines.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn film() -> (Arc<App>, Vec<String>) {
        let app = App::new(Engine::new());
        let ctx = Ctx::none();
        app.call(&ctx, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]})).unwrap();
        let ids = (0..4)
            .map(|_| app.call(&ctx, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"})).unwrap().json["video"][0].as_str().unwrap().to_string())
            .collect();
        (app, ids)
    }
    fn by(app: &App, who: &str, tool: &str, a: Value) -> Result<Value> {
        app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    fn clip(app: &App, id: &str) -> ClipRef {
        app.project().active().unwrap().clip(parse_id(id).unwrap()).unwrap().clone()
    }
    #[test]
    fn one_actor_is_undone_and_the_others_stay() {
        let (app, ids) = film();
        let op = |id: &str| clip(&app, id).video.float(schemas::clip_video(), "opacity", Time::ZERO);
        let set = |who: &str, id: &str, v: i64| by(&app, who, "param_set", json!({"target": id, "values": {"opacity": v}})).unwrap();
        set("agent:a", &ids[0], 10);
        set("person", &ids[1], 20);
        set("agent:a", &ids[2], 30);
        set("agent:b", &ids[3], 40);
        let dry = by(&app, "person", "history", json!({"op": "undo", "actor": "a", "dry_run": true})).unwrap();
        assert!(dry["would_take_back"][0]["actor"] == "agent:a" && op(&ids[2]) == 30.0, "{dry}");
        let o = by(&app, "person", "history", json!({"op": "undo", "actor": "agent:a"})).unwrap();
        assert_eq!(o["taken_back"].as_array().unwrap().len(), 1);
        assert_eq!([op(&ids[0]), op(&ids[1]), op(&ids[2]), op(&ids[3])], [10.0, 20.0, 100.0, 40.0]);
        // the next one, not the same again
        by(&app, "person", "history", json!({"op": "undo", "actor": "a"})).unwrap();
        assert_eq!([op(&ids[0]), op(&ids[1]), op(&ids[2]), op(&ids[3])], [100.0, 20.0, 100.0, 40.0]);
        let e = format!("{:#}", by(&app, "person", "history", json!({"op": "undo", "actor": "a"})).unwrap_err());
        assert!(e.contains("no step of 'a'") && e.contains("agent:b"), "{e}");
        // taking back is a step like others
        by(&app, "person", "history", json!({"op": "undo"})).unwrap();
        assert_eq!(op(&ids[0]), 10.0);
        by(&app, "person", "history", json!({"op": "undo", "actor": "a"})).unwrap();
        assert_eq!(op(&ids[0]), 100.0, "undone taking back counts as not taken back");
    }
    /// One step, by its place: what it did is gone and everything else is as it is, whoever made it and whatever came after.
    #[test]
    fn one_step_is_taken_back_by_its_place() {
        let (app, ids) = film();
        let op = |id: &str| clip(&app, id).video.float(schemas::clip_video(), "opacity", Time::ZERO);
        let at = |label: &str| app.engine.doc.history().iter().position(|h| h.label == label).unwrap_or_else(|| panic!("no step {label}"));
        let set = |who: &str, id: &str, p: &str, v: Value, label: &str| by(&app, who, "param_set", json!({"target": id, "values": {p: v}, "label": label})).unwrap();
        set("agent:a", &ids[0], "opacity", json!(10), "one");
        set("person", &ids[0], "rotation", json!(33), "two");
        set("agent:b", &ids[1], "opacity", json!(20), "three");
        by(&app, "agent:a", "marker", json!({"op": "add", "at": "3f", "name": "M", "label": "four"})).unwrap();
        by(&app, "person", "edit", json!({"op": "move", "clips": [ids[3]], "dt": "40f", "label": "five"})).unwrap();
        let before = app.project();
        // looked at, and nothing is done
        let dry = by(&app, "person", "history", json!({"op": "revert", "index": at("one"), "dry_run": true})).unwrap();
        assert!(dry["would_take_back"][0]["label"] == "one" && dry["diff"].to_string().contains("opacity") && *app.project() == *before, "{dry}");
        // each by itself: only what it did is gone
        for label in ["one", "two", "three", "four", "five"] {
            let n = app.engine.doc.position().0;
            let o = by(&app, "person", "history", json!({"op": "revert", "index": at(label)})).unwrap();
            assert_eq!((o["taken_back"][0]["label"].as_str(), app.engine.doc.position().0), (Some(label), n + 1), "a step like others: {o}");
            let marks = app.project().active().unwrap().markers.len();
            let there = [op(&ids[0]) == 10.0, clip(&app, &ids[0]).video.float(schemas::clip_video(), "rotation", Time::ZERO) == 33.0, op(&ids[1]) == 20.0, marks == 1, clip(&app, &ids[3]).start == before.active().unwrap().clip(parse_id(&ids[3]).unwrap()).unwrap().start];
            let gone = ["one", "two", "three", "four", "five"].map(|l| l != label);
            assert_eq!(there, gone, "{label}");
            // it is there only once
            let e = format!("{:#}", by(&app, "agent:b", "history", json!({"op": "revert", "index": at(label)})).unwrap_err());
            assert!(e.contains("was taken back already"), "{e}");
            by(&app, "person", "history", json!({"op": "undo"})).unwrap();
            assert!(*app.project() == *before, "{label}: undone, the state is the one before");
        }
        // several one after the other, in any order, end where nothing of them was done
        let start = app.engine.doc.state(at("one") - 1).unwrap();
        for label in ["three", "one", "five", "two", "four"] {
            by(&app, "person", "history", json!({"op": "revert", "index": at(label)})).unwrap();
        }
        let plain = |p: &Project| (p.sequences.clone(), p.media.clone());
        assert!(plain(&app.project()) == plain(&start));
        // who looked at another state is refused
        let e = format!("{:#}", by(&app, "agent:a", "history", json!({"op": "revert", "index": 1, "expect_rev": 1})).unwrap_err());
        assert!(e.contains("project changed"), "{e}");
        for i in [0, -1, 999] {
            assert!(by(&app, "person", "history", json!({"op": "revert", "index": i})).is_err(), "{i}");
        }
        // a step that later ones stand on is not taken from under them
        let first = app.engine.doc.history().iter().position(|h| h.label != "one" && h.actor == "cli" && h.label.contains("lace")).unwrap_or(2);
        set("person", &ids[0], "opacity", json!(70), "six");
        let was = app.project();
        let e = format!("{:#}", by(&app, "person", "history", json!({"op": "revert", "index": first})).unwrap_err());
        assert!((e.contains("later steps build on it") || e.contains("cannot be taken back")) && *app.project() == *was, "{e}");
    }
    #[test]
    fn what_was_built_upon_is_named() {
        let (app, ids) = film();
        by(&app, "agent:a", "param_set", json!({"target": ids[0], "values": {"opacity": 10}})).unwrap();
        by(&app, "agent:b", "param_set", json!({"target": ids[0], "values": {"opacity": 50}})).unwrap();
        let before = app.engine.doc.revision();
        let e = format!("{:#}", by(&app, "person", "history", json!({"op": "undo", "actor": "a"})).unwrap_err());
        assert!(e.contains(&ids[0]) && e.contains("opacity") && e.contains("by agent:b") && e.contains("Nothing was changed"), "{e}");
        assert_eq!(app.engine.doc.revision(), before);
        // b first, then a
        by(&app, "person", "history", json!({"op": "undo", "actor": "b"})).unwrap();
        by(&app, "person", "history", json!({"op": "undo", "actor": "a"})).unwrap();
        assert!(clip(&app, &ids[0]).video.is_empty());
        let n = app.engine.doc.history().len();
        let e = format!("{:#}", by(&app, "person", "history", json!({"op": "revert", "index": n})).unwrap_err());
        assert!(e.contains("there is no step"), "{e}");
    }
}
