//! b-mend54: the open items of b-mend51 and b-mend52 . What an agent chose of a render job's own settings is in the credentials of
//! its movie. No network, no window, no device, no hardware encoder (AV1 is encoded in software).
mod common;
use common::*;
use pn_commands::Ctx;
use pn_engine::farm;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A film of three generators that a person made.
fn film(name: &str) -> Kit {
    let k = empty(name);
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [64, 36]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [64, 36]}));
    for g in ["ramp", "smpte_bars", "solid"] {
        person(&k, "place", json!({"source": {"kind": "generator", "generator": g, "duration": 1}, "mode": "append"}));
    }
    k
}
/// What the credentials say of a job: who chose what of its settings, and what of the film it is.
fn of_job(k: &Kit, job: &str) -> (Value, Vec<(String, String)>) {
    let c = k.ok("deliver", json!({"op": "credentials", "job": job}));
    let film = c["film"].as_array().unwrap().iter().map(|d| (d["by"].as_str().unwrap().to_string(), d["what"].as_str().unwrap().to_string())).collect();
    (c["job"]["by"].clone(), film)
}
fn done(k: &Kit, job: &str) {
    let t = Instant::now();
    loop {
        let r = k.ok("job", json!({"op": "wait", "job": job, "timeout": 5}));
        match r["state"].as_str() {
            Some("done") => return,
            Some("failed" | "cancelled") => panic!("{r}"),
            _ => assert!(t.elapsed() < Duration::from_secs(120), "{r}"),
        }
    }
}
fn did(k: &Kit, movie: &Path) -> Vec<(String, String, Value)> {
    let c = k.ok("deliver", json!({"op": "credentials", "path": movie}))["credentials"].clone();
    c["did"].as_array().unwrap_or_else(|| panic!("{c}")).iter().map(|d| (d["by"].as_str().unwrap().into(), d["what"].as_str().unwrap().into(), d["seconds"].clone())).collect()
}

/// A person's job: what only codes or names the film is nobody's; size, rate, a burn-in and the colours of the output that an agent sets are the agent's,
/// for the whole film, in the movie that the job makes, on this Mac and on another one; undo takes it back.
#[test]
fn what_an_agent_chose_of_a_jobs_settings_is_in_the_credentials_of_its_movie() {
    let k = film("b54-job");
    let movie = k.dir.join("film.mp4");
    let j = person(&k, "render", json!({"op": "add", "path": movie, "settings": {"codec": "av1", "audio": "none", "credentials": true}, "start": false}))["job"].as_str().unwrap().to_string();
    assert_eq!(of_job(&k, &j), (json!({}), vec![]), "a person made it");
    // coding and naming are not what the film shows
    k.ok("render", json!({"op": "set", "job": j, "values": {"quality": 50, "file_name": "film", "faststart": false}}));
    assert_eq!(of_job(&k, &j).0, json!({}), "the quality and the name of a file change nothing of the film");
    k.ok("render", json!({"op": "set", "job": j, "values": {"size": [32, 18], "rate": "12", "burn_top": "Draft"}}));
    k.ok("param_set", json!({"target": j, "values": {"full_range": true}}));
    let (by, film) = of_job(&k, &j);
    assert_eq!(by, json!({"t": ["colour", "cut", "picture", "text"]}));
    for w in ["colour", "cut", "picture", "text"] {
        assert!(film.contains(&("t".into(), w.into())), "{film:?}");
    }
    // undo takes it back with what was done
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(of_job(&k, &j).0, json!({"t": ["cut", "picture", "text"]}));
    k.ok("history", json!({"op": "redo"}));
    // a job that an agent queues as a copy of the person's chose nothing new; one with settings of its own did
    let copy = k.ok("render", json!({"op": "duplicate", "job": j}))["job"].as_str().unwrap().to_string();
    assert_eq!(of_job(&k, &copy).0, by, "a copy has what was chosen of the one it is a copy of");
    let first = person(&k, "render", json!({"op": "add", "path": k.dir.join("person.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].as_str().unwrap().to_string();
    let same = k.ok("render", json!({"op": "duplicate", "job": first}))["job"].as_str().unwrap().to_string();
    assert_eq!(of_job(&k, &same).0, json!({}), "a copy of a person's job");
    let own = k.ok("render", json!({"op": "add", "path": k.dir.join("own.mp4"), "settings": {"codec": "av1", "audio": "none", "width": 32, "height": 18}, "start": false}))["job"].as_str().unwrap().to_string();
    assert_eq!(of_job(&k, &own).0, json!({"t": ["picture"]}), "nearest is the person's job, of the same settings but the size");
    // saved with the project
    let f = k.dir.join("p.pounce");
    person(&k, "project", json!({"op": "save_as", "path": f}));
    let back = pn_model::serialize::load_project(&f).unwrap();
    let id: pn_base::Id = j.trim_start_matches("job:").parse().unwrap();
    assert_eq!(back.queue.iter().find(|x| x.id == id).unwrap().by_ai, k.p().queue.iter().find(|x| x.id == id).unwrap().by_ai);
    // the movie says it of all of it
    person(&k, "render", json!({"op": "start", "job": j}));
    done(&k, &j);
    let said = did(&k, &movie);
    for w in ["Colour", "Chosen, placed and cut", "Place, size and movement of the picture", "Text"] {
        assert!(said.iter().any(|d| d.0 == "t" && d.1 == w && d.2 == json!([[0.0, 3.0]])), "{w}: {said:?}");
    }
    // another Mac is given it with the job
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    person(&k, "deliver", json!({"op": "dispatch", "job": copy, "folder": dir}));
    let sent = farm::jobs(&dir);
    assert_eq!(sent.len(), 1);
    assert_eq!(serde_json::to_value(&sent[0].sent.by_ai).unwrap(), by, "what another Mac makes says it too");
}

fn first_clip(k: &Kit) -> pn_base::Id {
    k.p().active().unwrap().video[0].clips[0].id
}
fn told_of_04(r: &Value) -> bool {
    r["warnings"].as_array().is_some_and(|w| w.iter().any(|x| x == pn_commands::value::OF_04))
}
/// Clips, a grade and nodes that 0.4.x copied (it writes no `minor`) are pasted with the answer saying that they came from 0.4 and hold nothing of what
/// it does not know; what 0.5 copied says nothing of it.
#[test]
fn what_04_copied_says_so_when_it_is_pasted() {
    let k = film("b54-paste");
    let c = first_clip(&k);
    k.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"contrast": 60}}));
    let as_04 = |k: &Kit| {
        let mut v = k.app.clipboard();
        v.as_object_mut().unwrap().remove("minor");
        k.app.set_clipboard(v)
    };
    for (copy, paste) in [
        (json!(["edit", {"op": "copy", "clips": [format!("clip:{c}")]}]), json!(["edit", {"op": "paste", "at": "5"}])),
        (json!(["grade", {"op": "copy", "clip": format!("clip:{c}")}]), json!(["grade", {"op": "apply", "clips": [format!("clip:{c}")]}])),
        (json!(["grade_node", {"op": "copy", "node": format!("node:{c}/1")}]), json!(["grade_node", {"op": "paste", "clip": format!("clip:{c}")}])),
    ] {
        let call = |x: &Value| k.ok(x[0].as_str().unwrap(), x[1].clone());
        call(&copy);
        assert!(k.app.clipboard()["minor"].is_number(), "{copy}: {}", k.app.clipboard());
        assert!(!told_of_04(&call(&paste)), "{paste}: what 0.5 copied");
        as_04(&k);
        let r = call(&paste);
        assert!(told_of_04(&r), "{paste}: what 0.4 copied: {r}");
    }
}
/// Windows that 0.5 copies are written as other copies are, with the minor of the project (windows hold no expressions, in 0.4.x either); pasted here
/// they are what was copied, and windows that 0.4.x copied (no `minor`) are pasted with the answer saying that they came from 0.4.
#[test]
fn copied_windows_are_written_with_their_project() {
    let k = film("b54-windows");
    let c = first_clip(&k);
    let node = format!("node:{c}/1");
    let w = k.ok("grade_node", json!({"op": "window_add", "node": node, "shape": "circle"}));
    let wid = w.to_string().split("window:").nth(1).and_then(|x| x.split(|ch: char| !ch.is_ascii_digit()).next()).map(str::to_string).unwrap_or_else(|| panic!("{w}"));
    k.ok("param_set", json!({"target": format!("window:{wid}"), "values": {"opacity": 0.4}}));
    let windows = |k: &Kit| -> Vec<pn_model::Window> { k.p().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes[0].windows.clone() };
    assert!(k.no("param_set", json!({"target": format!("window:{wid}"), "values": {"opacity": {"link": format!("@{node}.contrast / 100")}}})).contains("no links"));
    k.ok("grade_node", json!({"op": "copy", "windows": [format!("window:{wid}")]}));
    let cb = k.app.clipboard();
    assert_eq!(cb["minor"].as_u64(), Some(pn_model::FORMAT_MINOR as u64), "{cb}");
    let r = k.ok("grade_node", json!({"op": "paste", "node": node}));
    assert!(!told_of_04(&r), "{r}");
    let mut old = cb.clone();
    old.as_object_mut().unwrap().remove("minor");
    k.app.set_clipboard(old);
    let r = k.ok("grade_node", json!({"op": "paste", "node": node}));
    assert!(told_of_04(&r), "{r}");
    let all = windows(&k);
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|w| w.params == all[0].params && w.kind == all[0].kind), "pasted as it was copied");
}
/// A client that still sends `held` of a job is told that it is `enabled` now, the other way round; nothing is changed.
#[test]
fn held_is_said_to_be_enabled_now() {
    let k = film("b54-held");
    let j = k.ok("render", json!({"op": "add", "path": k.dir.join("x.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let e = k.no("render", json!({"op": "set", "job": j, "held": true}));
    assert!(e.contains("held is now enabled (held=true is enabled=false)"), "{e}");
    assert!(!k.p().queue[0].held, "nothing was changed");
    k.ok("render", json!({"op": "set", "job": j, "enabled": false}));
    assert!(k.p().queue[0].held);
}
/// Controls and profiles of controls are written so that 0.4.x reads them (version 1: it refuses a higher one), unless a binding has ends on contrast or
/// saturation in the numbers of now (version 2); read back here, the ends of each binding are what they were.
#[test]
fn controls_without_ends_on_contrast_or_saturation_are_written_for_04() {
    use pn_commands::control::map::{Binding, File, Profile, Spot};
    let _k = empty("b54-controls");
    let b = |param: &str, min: Option<f64>, factors: bool| Binding { control: "midi:*/cc/1/20".into(), param: param.into(), min, max: min.map(|m| m + 1.0), factors, by: "person".into(), ..Default::default() };
    let of = |bindings: Vec<Binding>| -> u64 {
        let p = Profile { name: "Desk".into(), bindings, ..Default::default() };
        File { profiles: vec![p.clone()], ..Default::default() }.store().unwrap();
        let kept: Value = serde_json::from_slice(&std::fs::read(pn_commands::control::map::path()).unwrap()).unwrap();
        let one: Value = serde_json::from_slice(&File::write_profile(&p)).unwrap();
        assert_eq!(one["version"], kept["version"], "a profile and the controls say the same");
        // (read back: what was written as 0.4.x reads it is what it was)
        let back = File::read_profile(&File::write_profile(&p), "person").unwrap();
        let again = File::load().unwrap();
        for (x, y) in back.bindings.iter().zip(&p.bindings).chain(again.profiles[0].bindings.iter().zip(&p.bindings)) {
            let id = y.param.rsplit('.').next().and_then(|p| p.split('[').next()).unwrap_or("");
            let ends = |b: &Binding| Spot { target: "node:1/1".into(), id: id.into(), comp: None, def: pn_model::schemas::node().defs[0].clone(), value: 0.0, said: pn_model::spoken::table("node", id) }.ends(b);
            assert_eq!(ends(x), ends(y), "{y:?}");
        }
        kept["version"].as_u64().unwrap()
    };
    assert_eq!(of(vec![b("selected.opacity", Some(0.0), false), b("node.gain[0]", None, false), b("node.contrast", None, false)]), 1);
    assert_eq!(of(vec![b("node.saturation", Some(0.5), true)]), 1, "ends of 0.4.x are written as 0.4.x wrote them");
    assert_eq!(of(vec![b("selected.opacity", Some(0.0), false), b("node:7/1.contrast", Some(-50.0), false)]), 2);
    assert_eq!(of(vec![b("node.saturation[0]", Some(-50.0), false)]), 2);
    let _ = std::fs::remove_file(pn_commands::control::map::path());
}
