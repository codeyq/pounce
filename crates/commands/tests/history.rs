//! The history as a list: what was done, when, by whom; and every step brings back exactly the state it led to.
mod common;
use common::*;
use pn_commands::{Ctx, steps::Steps};
use pn_model::ProjectRef;
use serde_json::{Value, json};

const WHO: [&str; 4] = ["person", "agent:claude", "agent:other", "cli"];
/// A word of each step's label.
const SAYS: [&str; 12] = ["new project", "timeline", "place", "place", "place", "title", "marker", "transition", "settings", "track", "split", "timeline"];
/// Steps of four editors on one timeline: clips, parameters, a grade, a title, markers, a transition, settings, removal.
fn work(k: &Kit) {
    k.ok("project", json!({"op": "new", "name": "Steps", "rate": "25", "size": [320, 180], "discard": true}));
    let gen_ = |g: &str| json!({"source": {"kind": "generator", "generator": g, "duration": "50f"}, "mode": "append"});
    let todo: Vec<(&str, Value)> = vec![
        ("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]})),
        ("place", gen_("smpte_bars")),
        ("place", gen_("gradient")),
        ("place", gen_("solid")),
        ("title", json!({"op": "add", "text": "One", "at": "10f", "dur": "20f"})),
        ("marker", json!({"op": "add", "at": "30f", "name": "here"})),
        ("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "10f"})),
        ("project_settings", json!({"op": "set", "values": {"notes": "for the mix"}})),
        ("track", json!({"op": "add", "kind": "video"})),
        ("edit", json!({"op": "split", "at": "25f"})),
        ("timeline", json!({"op": "create", "name": "Second", "rate": "25", "size": [320, 180]})),
    ];
    for (i, (tool, a)) in todo.into_iter().enumerate() {
        k.run_as(&Ctx { actor: WHO[i % 4], ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
    }
}
/// A move in the history by the person: one that an agent makes past the steps of others is a step of that agent, noted with what it changes of the
/// film (ai-provenance, b-mend55), so that it is not the state that the step led to.
fn by_person(k: &Kit, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, "history", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
}
fn entries(k: &Kit) -> Vec<Value> {
    k.ok("history", json!({"op": "list", "limit": 500, "state": true}))["entries"].as_array().unwrap().clone()
}
#[test]
fn every_step_brings_back_the_state_it_led_to() {
    let k = empty("history");
    let unix = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let began = unix();
    work(&k);
    let ended = unix();
    // what each step led to, in two ways: what the list says, and the state itself
    let list = entries(&k);
    let states: Vec<ProjectRef> = (0..list.len()).map(|i| k.app.engine.doc.state(i).unwrap()).collect();
    assert_eq!(list.len(), 12, "{list:?}");
    let mut seen: Vec<&str> = list.iter().map(|e| e["state"].as_str().unwrap()).collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), list.len(), "no two states are taken for one");
    // named, with time and author, the newest is the current one
    for (i, e) in list.iter().enumerate() {
        assert_eq!(e["index"], i);
        // the label says what was done, the time when
        assert!(e["label"].as_str().unwrap().to_lowercase().contains(SAYS[i]), "label: {e} for {}", SAYS[i]);
        assert!((began..=ended).contains(&e["at_unix"].as_u64().unwrap()), "time: {e} is not in {began}..={ended}");
        assert_eq!(e["current"], i + 1 == list.len());
        if i > 0 {
            assert_eq!(e["actor"], WHO[(i - 1) % 4], "{e}");
        }
    }
    // to every step, from every distance and in both directions
    let n = list.len();
    let mut at = n - 1;
    for i in 0..3 * n {
        let to = (i * 7 + i / n) % n;
        let r = by_person(&k, json!({"op": "jump", "index": to, "state": true}));
        assert_eq!(r["state"], list[to]["state"], "step {to}");
        assert_eq!(*k.p(), *states[to], "step {to}");
        assert_eq!(r["steps"], (to != at) as i64, "{r}");
        at = to;
        // the list is the same from everywhere, but for where one is
        let now = entries(&k);
        assert_eq!(now.iter().position(|e| e["current"] == true), Some(to));
        assert!(now.iter().zip(&list).all(|(a, b)| a["state"] == b["state"] && a["label"] == b["label"] && a["actor"] == b["actor"]));
    }
    // nothing there: nothing happens, and the answer says what there is
    for bad in [-1, n as i64, 9999] {
        assert!(k.no("history", json!({"op": "jump", "index": bad})).contains(&format!("index is 0 to {}", n - 1)));
    }
    assert!(k.no("history", json!({"op": "jump"})).contains("index"));
    assert_eq!(*k.p(), *states[at]);
    // a change from the middle: the steps before stay what they were
    by_person(&k, json!({"op": "jump", "index": 4}));
    k.ok("marker", json!({"op": "add", "at": "1f", "name": "other way"}));
    let now = entries(&k);
    assert_eq!(now.len(), 6);
    assert!(now[..5].iter().zip(&list).all(|(a, b)| a["state"] == b["state"]));
    // of one editor
    let mine = k.ok("history", json!({"op": "list", "actor": "claude"}));
    assert!(mine["entries"].as_array().unwrap().iter().all(|e| e["actor"] == "agent:claude"), "{mine}");
}
/// The list is what one sees after the next start as well, and after the project got a file and a name: one that was named before, and one that
/// nobody named.
#[test]
fn the_list_survives_the_file_and_the_restart() {
    survives("history_file", false);
    survives("history_file_unnamed", true);
}
fn survives(name: &str, unnamed: bool) {
    let k = empty(name);
    work(&k);
    if unnamed {
        let mut p = (*k.p()).clone();
        p.name = "Untitled".into();
        k.app.engine.doc.reset(p);
        for (i, who) in WHO.iter().enumerate() {
            k.run_as(&Ctx { actor: who, ..Ctx::none() }, "marker", json!({"op": "add", "at": format!("{i}f"), "name": "m"})).unwrap();
        }
    }
    let before = entries(&k);
    let path = k.dir.join("Steps.pounce");
    let mut steps = Steps::default();
    k.ok("project", json!({"op": "save_as", "path": path}));
    steps.write(&k.app.engine.doc).unwrap();
    let same = |a: &[Value], b: &[Value]| {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            for f in ["state", "label", "actor", "at_unix"] {
                assert_eq!(x[f], y[f], "{f}: {x} / {y}");
            }
        }
    };
    same(&entries(&k), &before);
    let other = empty(&format!("{name}_again"));
    other.ok("project", json!({"op": "open", "path": path}));
    assert_eq!(Steps::default().bring_back(&other.app.engine.doc).unwrap(), before.len() - 1);
    let after = entries(&other);
    same(&after, &before);
    for to in [3, 0, before.len() - 1, before.len() / 2] {
        assert_eq!(by_person(&other, json!({"op": "jump", "index": to, "state": true}))["state"], before[to]["state"], "step {to}");
    }
}
// ---------------------------------------------------------------- one step taken back
/// A film of four clips; then steps of several editors, of which the marked one is done or left out. Names and ids are the same either way.
fn steps(name: &str, with: bool) -> (Kit, usize) {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Steps", "rate": "25", "size": [320, 180], "discard": true}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    let mut ids = vec![];
    for g in ["smpte_bars", "gradient", "solid", "noise"] {
        let o = k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": "50f"}, "mode": "append"}));
        ids.push(o["video"][0].as_str().unwrap().to_string());
    }
    let by = |who: &str, tool: &str, a: Value| k.run_as(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
    by("person", "param_set", json!({"target": ids[0], "values": {"opacity": 10}}));
    if with {
        by("agent:claude", "param_set", json!({"target": ids[1], "values": {"opacity": 20, "rotation": 5}}));
    }
    let step = k.app.engine.doc.position().0;
    // later steps that do not build on it: other clips, another parameter of the same clip, other things
    by("person", "param_set", json!({"target": ids[2], "values": {"opacity": 30}}));
    by("agent:claude", "param_set", json!({"target": ids[1], "values": {"flip_h": true}}));
    by("agent:other", "project_settings", json!({"op": "set", "values": {"notes": "later"}}));
    by("cli", "timeline", json!({"op": "rename", "name": "Cut 2"}));
    (k, step)
}
fn now(k: &Kit) -> String {
    let i = k.app.engine.doc.position().0;
    entries(k)[i]["state"].as_str().unwrap().to_string()
}
#[test]
fn a_step_in_the_middle_is_taken_back_and_the_later_ones_stay() {
    let (k, step) = steps("revert", true);
    let (never, _) = steps("revert_never", false);
    let (before, list) = (now(&k), entries(&k));
    assert_ne!(before, now(&never));
    // a rehearsal says what it would do and does nothing
    let dry = k.ok("history", json!({"op": "revert", "index": step, "dry_run": true}));
    assert!(dry["would_take_back"][0]["index"] == step && now(&k) == before && entries(&k).len() == list.len(), "{dry}");
    // (by the person: an agent that takes back is noted with what that changes of the film, as what an AI did; what the steps that stay did stays noted)
    let person = |a: Value| k.run_as(&Ctx { actor: "person", ..Ctx::none() }, "history", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
    let o = person(json!({"op": "revert", "index": step}));
    assert_eq!((&o["taken_back"][0]["index"], &o["taken_back"][0]["actor"]), (&json!(step), &json!("agent:claude")), "{o}");
    // it is as if the step had never been made: the state is the one of a project where it was not
    assert_eq!(now(&k), now(&never), "the later steps stay and nothing else is left of it");
    // that is one step more, by whoever asked; the ones before are what they were
    let after = entries(&k);
    assert_eq!(after.len(), list.len() + 1);
    assert_eq!(after.last().unwrap()["actor"], "person");
    assert!(after.last().unwrap()["label"].as_str().unwrap().starts_with("Take back"), "{}", after.last().unwrap());
    assert!(list.iter().zip(&after).all(|(a, b)| a["state"] == b["state"] && a["label"] == b["label"] && a["actor"] == b["actor"]));
    // not twice, and not when somebody made a step since it was looked at
    assert!(k.no("history", json!({"op": "revert", "index": step})).contains("taken back already"));
    let seen = k.app.engine.doc.revision();
    k.ok("marker", json!({"op": "add", "at": "3f", "name": "meanwhile"}));
    let meanwhile = now(&k);
    for a in [json!({"op": "revert", "index": 3}), json!({"op": "undo", "actor": "claude"}), json!({"op": "undo"}), json!({"op": "jump", "index": 2})] {
        let mut a = a;
        a["expect_rev"] = json!(seen);
        assert!(k.no("history", a.clone()).contains("project changed: expected revision") && now(&k) == meanwhile, "{a}");
    }
    k.ok("history", json!({"op": "undo", "expect_rev": k.app.engine.doc.revision()}));
    // undo brings it back, redo takes it back again, and after an undo it can be taken back anew
    person(json!({"op": "undo"}));
    assert_eq!(now(&k), before, "undo brings the step back");
    person(json!({"op": "redo"}));
    assert_eq!(now(&k), now(&never));
    person(json!({"op": "undo"}));
    person(json!({"op": "revert", "index": step}));
    assert_eq!(now(&k), now(&never));
}
/// The same for a step that makes and removes things, not only values: a cut in the middle goes, what was done elsewhere stays.
#[test]
fn a_cut_in_the_middle_is_taken_back() {
    let make = |name: &str, with: bool| {
        let k = empty(name);
        k.ok("project", json!({"op": "new", "name": "Cuts", "rate": "25", "size": [320, 180], "discard": true}));
        k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
        let mut ids = vec![];
        for g in ["smpte_bars", "gradient", "solid"] {
            let o = k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": "50f"}, "mode": "append"}));
            ids.push(o["video"][0].as_str().unwrap().to_string());
        }
        if with {
            k.ok("edit", json!({"op": "split", "at": "25f"}));
        }
        let step = k.app.engine.doc.position().0;
        k.ok("param_set", json!({"target": ids[2], "values": {"opacity": 40}}));
        k.ok("project_settings", json!({"op": "set", "values": {"notes": "later"}}));
        (k, step)
    };
    let (k, step) = make("revert_cut", true);
    let (never, _) = make("revert_cut_never", false);
    let clips = |k: &Kit| k.p().active().unwrap().video[0].clips.iter().map(|c| (c.name.clone(), c.start, c.dur, c.video.float(pn_model::schemas::clip_video(), "opacity", pn_base::Time::ZERO))).collect::<Vec<_>>();
    let before = clips(&k);
    assert_eq!(before.len(), 4);
    k.ok("history", json!({"op": "revert", "index": step}));
    assert_eq!(clips(&k), clips(&never));
    assert_eq!((clips(&k).len(), k.p().notes.clone()), (3, "later".into()));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(clips(&k), before);
    // a step that a later one builds on stays, whole, with the reason
    let half = format!("clip:{}", k.p().active().unwrap().video[0].clips[1].id);
    k.ok("param_set", json!({"target": half, "values": {"opacity": 5}}));
    let state = now(&k);
    let e = k.no("history", json!({"op": "revert", "index": step}));
    assert!(e.contains("later steps build on it") && now(&k) == state, "{e}");
}
/// core-undo: no limit, and what is put away is as good as what is in memory, also for taking back one editor's work.
const AWAY: pn_model::UndoLimits = pn_model::UndoLimits { window: 0, packed: 0, most: 128 << 20, block: 512, free: 0 };
#[test]
fn steps_that_were_put_away_are_steps_like_others() {
    let (a, b) = (empty("history_away"), empty("history_here"));
    b.app.engine.doc.set_undo_limits(AWAY);
    for k in [&a, &b] {
        work(k)
    }
    // (made by different sessions: ids of hand-made things, not times)
    let states = |k: &Kit| entries(k).iter().map(|e| (e["label"].clone(), e["actor"].clone(), e["state"].clone())).collect::<Vec<_>>();
    let r = b.app.engine.doc.undo_room();
    assert!(r.files > 5 && r.window <= 2 && r.whole == 0, "{r:?}");
    let same = |x: &Kit, y: &Kit| {
        let v = |k: &Kit| {
            let mut p = pn_model::Project::clone(&k.p());
            p.uuid = String::new();
            p
        };
        v(x) == v(y)
    };
    assert!(same(&a, &b) && states(&a).len() == states(&b).len());
    for (op, args) in [("undo", json!({"op": "undo", "count": 4})), ("jump", json!({"op": "jump", "index": 2})), ("redo", json!({"op": "redo", "count": 7})), ("undo", json!({"op": "undo", "actor": "agent:claude"})), ("revert", json!({"op": "revert", "index": 7})), ("undo", json!({"op": "undo", "count": 2}))] {
        let (x, y) = (a.run_as(&Ctx { actor: "person", ..Ctx::none() }, "history", args.clone()), b.run_as(&Ctx { actor: "person", ..Ctx::none() }, "history", args.clone()));
        match (x, y) {
            (Ok(x), Ok(y)) => assert_eq!((&x["undone"], &x["redone"], &x["taken_back"]), (&y["undone"], &y["redone"], &y["taken_back"]), "{op} {args}"),
            (Err(x), Err(y)) => assert_eq!(format!("{x:#}"), format!("{y:#}"), "{op} {args}"),
            (x, y) => panic!("{args}: {x:?} {y:?}"),
        }
        assert!(same(&a, &b), "{args}");
    }
    // the journal of the session is the same too
    for k in [&a, &b] {
        Steps::default().write(&k.app.engine.doc).unwrap();
    }
    // nothing limits how many there are
    let c = format!("clip:{}", b.p().active().unwrap().video[0].clips[0].id);
    for i in 0..700 {
        b.ok("param_set", json!({"target": c, "values": {"opacity": (i % 90) + 1}}));
        b.app.engine.doc.end_gesture();
    }
    let n = b.app.engine.doc.history().len();
    let l = b.ok("history", json!({"op": "list", "limit": 3}));
    assert!(n > 700 && l["kept"]["steps"] == n && l["kept"]["files"].as_u64().unwrap() > 20 && l.get("gone").is_none() && l.get("unreadable").is_none() && l.get("full").is_none(), "{l}");
    by_person(&b, json!({"op": "jump", "index": 0}));
    assert!(b.p().sequences.is_empty());
    let last = by_person(&b, json!({"op": "jump", "index": n - 1}));
    assert_eq!((last["redone"].as_array().unwrap().len(), b.app.engine.doc.position().0), (50, n - 1));
}
#[test]
fn what_the_history_cannot_give_is_said() {
    let k = empty("history_lost");
    let doc = k.app.engine.doc.clone();
    doc.set_undo_limits(AWAY);
    let agent = Ctx { actor: "agent:claude", ..Ctx::none() };
    let note = |i: usize| k.run_as(&agent, "project_settings", json!({"op": "set", "values": {"notes": format!("{i} ").repeat(3000 + i)}})).unwrap();
    (0..20).for_each(|i| drop(note(i)));
    let files = doc.undo_files();
    assert!(files.len() > 15, "{}", files.len());
    files[5..9].iter().for_each(|p| std::fs::remove_file(p).unwrap());
    // a jump to one of them
    let at = (1..20).find(|i| k.run_as(&agent, "history", json!({"op": "jump", "index": i})).is_err());
    assert!(at.is_some(), "every step could be read");
    let l = k.run_as(&agent, "history", json!({"op": "list"})).unwrap();
    assert!(l["unreadable"]["steps"] == 1 && l["undo_history"].as_str().is_none_or(|s| s.contains("cannot be read back")), "{l}");
    k.run_as(&agent, "history", json!({"op": "redo", "count": 100})).unwrap();
    let here = k.p();
    let before = doc.undo_room().lost;
    let mut said = 0;
    while doc.position().0 > 0 {
        let o = k.run_as(&agent, "history", json!({"op": "undo"})).unwrap();
        said += o["unreadable"]["steps"].as_u64().unwrap_or(0) as usize
    }
    let lost = doc.undo_room().lost;
    assert!(lost > before && said == lost - before, "{said} of {lost}, {before} before");
    k.run_as(&agent, "history", json!({"op": "redo", "count": 100})).unwrap();
    assert!(*k.p() == *here);
    // the person's own undo goes over them too, whatever it is asked for
    let k = empty("history_lost_mine");
    let doc = k.app.engine.doc.clone();
    doc.set_undo_limits(AWAY);
    let me = Ctx { actor: "person", ..Ctx::none() };
    (0..20).for_each(|i| drop(k.run_as(&me, "project_settings", json!({"op": "set", "values": {"notes": format!("{i} ").repeat(3000 + i)}})).unwrap()));
    doc.undo_files()[5..9].iter().for_each(|p| std::fs::remove_file(p).unwrap());
    while doc.position().0 > 0 {
        k.run_as(&me, "history", json!({"op": "undo"})).unwrap();
    }
    assert!(doc.undo_room().lost > 0, "{:?}", doc.undo_room().lost);
    // the journal of the session goes on without them
    let k = empty("history_journal");
    let doc = k.app.engine.doc.clone();
    doc.set_undo_limits(AWAY);
    (0..20).for_each(|i| drop(k.run_as(&agent, "project_settings", json!({"op": "set", "values": {"notes": format!("{i} ").repeat(3000 + i)}})).unwrap()));
    doc.undo_files()[5..9].iter().for_each(|p| std::fs::remove_file(p).unwrap());
    Steps::default().write(&doc).unwrap();
    assert!(doc.undo_room().lost > 0 && doc.history().len() + doc.undo_room().lost == 21);
    // the disk is full: said once, and in the list as long as it is so
    let k = empty("history_full");
    let doc = k.app.engine.doc.clone();
    doc.set_undo_limits(pn_model::UndoLimits { free: u64::MAX / 4, most: 20 << 10, ..AWAY });
    let mut said = 0;
    let mut x = 88172645463325252u64;
    for i in 0..30 {
        let text: String = (0..6000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from(b'a' + (x >> 30) as u8 % 26)
            })
            .collect();
        let o = k.run_as(&agent, "project_settings", json!({"op": "set", "values": {"notes": format!("{i} {text}")}})).unwrap();
        said += o["undo_history"].as_str().is_some_and(|s| s.contains("cannot be put on the disk")) as usize;
    }
    let l = k.ok("history", json!({"op": "list"}));
    let gone = l["gone"]["steps"].as_u64().unwrap();
    assert!(said == 1 && gone > 5 && l["full"].as_str().unwrap().contains("MB are free") && l["gone"]["why"].as_str().unwrap().contains("MB are free"), "{said} {l}");
    k.run_as(&agent, "history", json!({"op": "undo", "count": 100})).unwrap();
    let e = format!("{:#}", k.run_as(&agent, "history", json!({"op": "undo"})).unwrap_err());
    assert!(e.contains(&format!("nothing to undo: {gone} older steps are gone")), "{e}");
}
