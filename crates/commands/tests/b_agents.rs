//! Several editors at once, by chance: what was accepted is what one after the other would have come to (mcp-concurrency), and what one of them did is taken
//! back from under what the others did (mcp-undo-scope).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
    fn of<'a, T>(&mut self, l: &'a [T]) -> &'a T {
        &l[self.below(l.len())]
    }
}
/// Where two states are not the same.
fn apart(a: &Value, b: &Value, at: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))).map(|k| apart(&a[k], &b[k], &format!("{at}.{k}"))).collect(),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().map(|(i, (x, y))| apart(x, y, &format!("{at}[{i}]"))).collect(),
        _ if a == b => String::new(),
        _ => format!("\n{at}: {a} | {b}"),
    }
}
/// A state without what an AI did (ai-provenance), and that: (where, by whom, what).
fn noted(p: &Project) -> (Value, Vec<(String, String, String)>) {
    fn walk(at: &str, v: &mut Value, out: &mut Vec<(String, String, String)>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Object(b)) = m.remove("by_ai") {
                    for (who, what) in b {
                        out.extend(what.as_array().into_iter().flatten().map(|w| (at.to_string(), who.clone(), w.as_str().unwrap_or("").to_string())))
                    }
                }
                m.iter_mut().for_each(|(k, x)| walk(&format!("{at}.{k}"), x, out))
            }
            Value::Array(l) => l.iter_mut().enumerate().for_each(|(i, x)| walk(&format!("{at}[{i}]"), x, out)),
            _ => {}
        }
    }
    let (mut v, mut out) = (serde_json::to_value(p).unwrap(), vec![]);
    walk("", &mut v, &mut out);
    out.sort();
    (v, out)
}
fn run(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, "person", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Two tracks of six clips, a sound track, three markers.
fn film() -> (Arc<App>, Vec<String>) {
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    let mut clips = vec![];
    for k in 0..6 {
        clips.push(ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string());
        clips.push(ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "at": format!("{}", k * 3), "mode": "on_top"}))["video"][0].as_str().unwrap().to_string());
    }
    for k in 0..3 {
        ok(&app, "marker", json!({"op": "add", "at": format!("{k}s"), "name": format!("m{k}")}));
    }
    (app, clips)
}
/// The same beginning in another program.
fn again(p: &Project) -> Arc<App> {
    let app = App::new(Engine::new());
    app.engine.doc.reset(p.clone());
    app
}
// ------------------------------------------------------------------ mcp-concurrency
/// A call by chance, of what there is now: values, also such that are counted from what is there, names, what makes and removes things, moves and cuts,
/// batches that are based on a state that was read before.
fn chance(app: &App, r: &mut Rng, clips: &[String], me: usize, k: usize) -> (&'static str, Value) {
    let p = app.project();
    let q = p.active().unwrap().clone();
    let there: Vec<String> = q.video.iter().flat_map(|t| &t.clips).map(|c| format!("clip:{}", c.id)).collect();
    let clip = r.of(&there).clone();
    let n = 1 + (me * 1000 + k) % 90;
    match r.below(12) {
        0 => ("param_set", json!({"target": clip, "values": {"opacity": n}})),
        1 => ("param_set", json!({"targets": [clip, r.of(&there)], "values": {"rotation": {"add": n as f64 / 8.0}}})),
        2 => ("edit", json!({"op": "rename", "clips": [clip], "name": format!("by {me} {k}")})),
        3 => ("marker", json!({"op": "add", "at": format!("{}f", r.below(300)), "name": format!("{me} {k}")})),
        4 => match q.markers.get(r.below(q.markers.len().max(1))) {
            Some(m) => ("marker", json!({"op": "remove", "id": m.id})),
            None => ("marker", json!({"op": "add", "at": 0, "name": format!("first {me} {k}")})),
        },
        5 => ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"})),
        6 => ("edit", json!({"op": "split", "at": format!("{}f", 5 + r.below(250)), "tracks": ["V1"]})),
        7 => ("trim", json!({"op": "ripple", "clip": clip, "edge": "tail", "delta": format!("{}f", if r.below(2) == 0 { -2 } else { 2 })})),
        8 => ("edit", json!({"op": "move", "clips": [clip], "dt": format!("{}f", 1 + r.below(20)), "mode": "overwrite"})),
        9 if there.len() > 6 => ("edit", json!({"op": "delete", "clips": [clip]})),
        10 => ("track", json!({"op": "add", "kind": "audio", "name": format!("A {me} {k}")})),
        _ => {
            let (a, b) = (r.of(clips).clone(), r.of(clips).clone());
            let rev = app.engine.doc.revision();
            let mut v = json!({"ops": [{"tool": "param_set", "args": {"target": a, "values": {"zoom": 100 + n}}}, {"tool": "edit", "args": {"op": "rename", "clips": [b], "name": format!("batch {me} {k}")}}], "expect_rev": rev});
            if r.below(3) > 0 {
                v["rebase"] = json!(true);
            }
            ("batch", v)
        }
    }
}
/// Any number of editors, by chance: every call that was accepted took effect once, at the revision that it was answered with, and the project is what the
/// accepted calls come to one after the other in the order of their revisions. What was refused left nothing.
#[test]
fn what_is_accepted_is_serialisable() {
    let (refused, accepted) = (AtomicUsize::new(0), AtomicUsize::new(0));
    for seed in 1..=8u64 {
        let (app, clips) = film();
        let first = Project::clone(&app.project());
        let rev0 = app.engine.doc.revision();
        // what a revision was made of, by who
        let made: parking_lot::Mutex<BTreeMap<u64, (String, &'static str, Value, bool)>> = parking_lot::Mutex::default();
        let states: parking_lot::Mutex<BTreeMap<u64, ProjectRef>> = parking_lot::Mutex::default();
        let who = ["agent:a", "agent:b", "agent:c", "person", "cli"];
        std::thread::scope(|s| {
            for (me, actor) in who.iter().enumerate() {
                let (app, clips, made, states, refused, accepted) = (&app, &clips, &made, &states, &refused, &accepted);
                s.spawn(move || {
                    let mut r = Rng::new(seed * 100 + me as u64);
                    for k in 0..30 {
                        let (tool, mut a) = chance(app, &mut r, clips, me, k);
                        // some read before and are strict about it
                        if tool != "batch" && r.below(4) == 0 {
                            a["expect_rev"] = json!(app.engine.doc.revision());
                        }
                        match run(app, actor, tool, a.clone()) {
                            Ok(o) => {
                                accepted.fetch_add(1, Relaxed);
                                let Some(rev) = o["rev"].as_u64() else { panic!("{tool} {a}: {o}") };
                                // (what changes nothing makes no revision: it is answered with the one that is there)
                                let changed = o["diff"].as_object().is_some_and(|d| !d.is_empty());
                                let mut m = made.lock();
                                if changed || !m.contains_key(&rev) {
                                    let had = m.insert(rev, (actor.to_string(), tool, a.clone(), changed));
                                    assert!(had.as_ref().is_none_or(|h| !h.3), "revision {rev} twice: {had:?} and {tool} {a} {o}");
                                }
                                drop(m);
                                let (now, p) = { let (p, n) = app.engine.doc.now(); (n, p) };
                                states.lock().insert(now, p);
                            }
                            Err(_) => _ = refused.fetch_add(1, Relaxed),
                        }
                    }
                });
            }
        });
        let made = made.into_inner();
        let states = states.into_inner();
        let last = app.engine.doc.revision();
        let revs: Vec<u64> = made.iter().filter(|x| *x.0 > rev0 && x.1.3).map(|x| *x.0).collect();
        assert_eq!(revs, (rev0 + 1..=last).collect::<Vec<_>>(), "{seed}: every revision is of one accepted call");
        // one after the other
        let alone = again(&first);
        for rev in &revs {
            let (actor, tool, a, _) = &made[rev];
            let mut a = a.clone();
            for x in ["expect_rev", "rebase"] {
                a.as_object_mut().unwrap().remove(x);
            }
            run(&alone, actor, tool, a.clone()).unwrap_or_else(|e| panic!("{seed}: {rev} {actor} {tool} {a} was accepted: {e:#}"));
            if let Some(p) = states.get(rev) {
                let differs = || apart(&serde_json::to_value(&*alone.project()).unwrap(), &serde_json::to_value(&**p).unwrap(), "");
                assert!(*alone.project() == **p, "{seed}: after revision {rev}, {actor} {tool} {a}: one after the other | at once {}", differs());
            }
        }
        let differs = || apart(&serde_json::to_value(&*alone.project()).unwrap(), &serde_json::to_value(&*app.project()).unwrap(), "");
        assert!(*alone.project() == *app.project(), "{seed}: the end: one after the other | at once {}", differs());
        assert_eq!(validate::validate(&app.project()), Vec::<String>::new());
        // and all of it is undone
        while app.engine.doc.position().0 > 0 && app.engine.doc.history().len() > 1 && *app.project() != first && app.engine.doc.undo() {}
        assert!(app.project().sequences == first.sequences, "{seed}: back to the beginning");
    }
    let (a, r) = (accepted.into_inner(), refused.into_inner());
    assert!(a > 500 && r > 20, "{a} accepted, {r} refused");
}
/// While a batch is made somebody adds something and takes it away again: the film is the same, and a number was given. The batch, or the undo, is made on that state: nothing
/// is called by the number of what is gone.
#[test]
fn a_number_is_given_once() {
    let (app, clips) = film();
    let once = std::sync::atomic::AtomicBool::new(false);
    let gone = parking_lot::Mutex::new(String::new());
    let blur = |clip: &String| json!({"op": "add", "target": clip, "type": "gaussian_blur"});
    let progress = |_: f64, _: &str| {
        if !once.swap(true, Relaxed) {
            std::thread::scope(|s| {
                s.spawn(|| {
                    // (by the person: what an agent does is noted on the clip, and the film is not the same then)
                    let fx = run(&app, "person", "fx", blur(&clips[0])).unwrap()["fx"][0].as_str().unwrap().to_string();
                    run(&app, "person", "fx", json!({"op": "remove", "fxs": [fx]})).unwrap();
                    *gone.lock() = fx;
                });
            })
        }
    };
    let (rev, before) = (app.engine.doc.revision(), app.project());
    let ctx = Ctx { actor: "agent:a", progress: &progress, ..Ctx::none() };
    let o = app.call(&ctx, "batch", json!({"ops": [{"tool": "fx", "args": blur(&clips[10])}], "expect_rev": rev, "rebase": true})).unwrap().json;
    let p = app.project();
    let is = p.active().unwrap().video.iter().flat_map(|t| &t.clips).flat_map(|c| &c.fx).map(|f| format!("fx:{}", f.id)).collect::<Vec<_>>();
    assert_eq!(*gone.lock(), format!("fx:{}", before.next_id), "it came while the batch was made");
    assert_eq!((is, p.next_id), (vec![format!("fx:{}", before.next_id + 1)], before.next_id + 2), "{o}");
}
// ------------------------------------------------------------------ mcp-undo-scope
/// What one value of a step is of: steps on different ones are independent.
type Of = (usize, &'static str);
#[derive(Clone)]
struct Step {
    actor: &'static str,
    of: Of,
    call: (&'static str, Value),
    /// Its place in the history.
    index: usize,
    there: bool,
}
/// By chance: steps of four editors on many values, of which those of one editor, or one step, are taken back: what is independent of later steps goes, and
/// the state is that of a project where it was never done, so that everything that others did is there; what somebody built on stays, with who did that,
/// and nothing is changed.
#[test]
fn what_one_did_is_taken_back_from_under_the_others() {
    let who = ["agent:a", "agent:b", "person", "cli"];
    let (mut back, mut refused, mut whole) = (0, 0, 0);
    for seed in 1..=12u64 {
        let mut r = Rng::new(seed);
        let (app, clips) = film();
        let first = Project::clone(&app.project());
        // (how it was made is nobody's step)
        let app = again(&first);
        let mut steps: Vec<Step> = vec![];
        for k in 0..36 {
            let (c, actor) = (r.below(6), *r.of(&who));
            let (clip, n) = (&clips[c * 2 + 1], k + 1);
            let (of, call): (Of, (&str, Value)) = match r.below(7) {
                0 => ((c, "opacity"), ("param_set", json!({"target": clip, "values": {"opacity": n}}))),
                1 => ((c, "rotation"), ("param_set", json!({"target": clip, "values": {"rotation": n}}))),
                2 => ((c, "zoom"), ("param_set", json!({"target": clip, "values": {"zoom": 100 + n}}))),
                3 => ((c, "name"), ("edit", json!({"op": "rename", "clips": [clip], "name": format!("{n}")}))),
                4 => ((c, "end"), ("trim", json!({"op": "resize", "clip": clip, "edge": "tail", "to": format!("{}f", c * 75 + 50 - n)}))),
                5 => ((c % 2, "volume"), ("param_set", json!({"target": "track:A1", "values": {(if c % 2 == 0 { "volume" } else { "pan" }): -(n as i64)}}))),
                _ => ((c % 3, "marker"), ("marker", json!({"op": "update", "id": first.active().unwrap().markers[c % 3].id, "name": format!("by {n}")}))),
            };
            // (what is so already is no step)
            let had = app.engine.doc.position().0;
            if run(&app, actor, call.0, call.1.clone()).is_err() || app.engine.doc.position().0 == had {
                continue;
            }
            steps.push(Step { actor, of, call, index: app.engine.doc.position().0, there: true });
        }
        // what there is when some of them were never made
        let without = |steps: &[Step]| -> Project {
            let alone = again(&first);
            for s in steps.iter().filter(|s| s.there) {
                run(&alone, s.actor, s.call.0, s.call.1.clone()).unwrap_or_else(|e| panic!("{} {}: {e:#}", s.call.0, s.call.1));
            }
            Project::clone(&alone.project())
        };
        assert!(without(&steps) == *app.project(), "{seed}: what it is compared with");
        // agents that took something back: that is noted with what it changed, as what an AI did
        let mut askers = std::collections::BTreeSet::new();
        // the last step that is there of a value is nobody's ground
        let built = |steps: &[Step], i: usize| steps[i + 1..].iter().find(|s| s.there && s.of == steps[i].of).cloned();
        for _ in 0..14 {
            let asker = *r.of(&who);
            let mut then = steps.clone();
            let (a, mut blocked) = if r.below(2) == 0 {
                let open: Vec<usize> = (0..steps.len()).filter(|i| steps[*i].there).collect();
                if open.is_empty() {
                    break;
                }
                let i = *r.of(&open);
                then[i].there = false;
                (json!({"op": "revert", "index": steps[i].index}), built(&steps, i))
            } else {
                // an editor's last ones, newest first
                let x = *r.of(&who);
                let n = 1 + r.below(4);
                let mut last: Vec<usize> = (0..steps.len()).rev().filter(|i| steps[*i].there && steps[*i].actor == x).take(n).collect();
                if last.is_empty() {
                    continue;
                }
                let mut b = None;
                for i in last.drain(..) {
                    b = b.or_else(|| built(&then, i));
                    then[i].there = false;
                }
                (json!({"op": "undo", "actor": x, "count": n}), b)
            };
            let (p, h) = (app.project(), app.engine.doc.history().len());
            // said before
            let mut dry = a.clone();
            dry["dry_run"] = json!(true);
            let d = run(&app, asker, "history", dry);
            assert!(*app.project() == *p && app.engine.doc.history().len() == h && d.is_ok() == blocked.is_none(), "{seed} {a}: rehearsed {:?}", d.map_err(|e| format!("{e:#}")));
            match run(&app, asker, "history", a.clone()) {
                Ok(o) => {
                    assert!(blocked.is_none(), "{seed} {a}: somebody built on it: {o}");
                    steps = then;
                    let want = without(&steps);
                    if let Some(x) = asker.strip_prefix("agent:") {
                        askers.insert(x.to_string());
                    }
                    // the film is as if it had never been done; what the steps that stay did stays noted, and besides it only what agents that took back did
                    let ((is, is_noted), (was, was_noted)) = (noted(&app.project()), noted(&want));
                    assert!(is == was, "{seed} {a}: it is not as if it had never been done: {}\n{o}", apart(&is, &was, ""));
                    let more: Vec<_> = is_noted.iter().filter(|x| !was_noted.contains(x)).collect();
                    assert!(was_noted.iter().all(|x| is_noted.contains(x)) && more.iter().all(|x| askers.contains(&x.1)), "{seed} {a} by {asker}: what an AI did is {is_noted:?}, and would be {was_noted:?}");
                    // one step more, by who asked
                    let last = app.engine.doc.history().pop().unwrap();
                    assert!(app.engine.doc.history().len() == h + 1 && last.actor == asker, "{seed} {a}: {} by {}", last.label, last.actor);
                    back += 1;
                    if a["op"] == "undo" {
                        whole += 1
                    }
                }
                Err(e) => {
                    let e = format!("{e:#}");
                    let by = blocked.take().unwrap_or_else(|| panic!("{seed} {a}: nobody built on it: {e}"));
                    assert!(*app.project() == *p && app.engine.doc.history().len() == h, "{seed} {a}: {e}");
                    assert!(e.contains("later steps build on it") && e.contains("Nothing was changed") && e.contains("step ") && who.iter().any(|w| e.contains(&format!("by {w}"))), "{seed} {a}: {e}");
                    // who stands in the way is said: the last one that touched it
                    let last = steps.iter().rev().find(|s| s.there && s.of == by.of).unwrap();
                    assert!(e.contains(last.actor), "{seed} {a}: {} is not named: {e}", last.actor);
                    refused += 1;
                }
            }
        }
    }
    assert!(back > 60 && refused > 10 && whole > 20, "{back} taken back ({whole} of an editor), {refused} refused");
}
