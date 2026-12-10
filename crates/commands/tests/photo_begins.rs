//! Camera RAW that came in begins as its camera showed it: what is looked at first, part by part, and behind the answer to an agent.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_base::Id;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(120);
/// An album of so many photos as they are in their files: its id, and their clips.
fn album(d: &Desk, n: u32) -> (Id, Vec<String>) {
    let o = d.f.call("photo", json!({"op": "album", "plain": true, "name": "A", "ids": taken_in(d, n)}));
    (pn_commands::id_of(&o["album"]).unwrap(), o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect())
}
fn taken_in(d: &Desk, n: u32) -> Vec<Value> {
    let paths: Vec<_> = (0..n)
        .map(|k| {
            let p = d.dir.join(format!("DSC_{k:04}.DNG"));
            let t = Taken { scene: k % 3, moved: k as f32 * 0.01, ..USUAL };
            dng::write(&p, 600, 400, "2026:05:04 10:00:00", |x, y| light(&t, x as f32 / 600.0, y as f32 / 400.0).map(|v| v as f64));
            p
        })
        .collect();
    let o = d.f.call("media_import", json!({"paths": paths}));
    o["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect()
}
fn began(d: &Desk, clip: &str) -> bool {
    let (p, id) = (d.f.app.project(), pn_commands::id_of(&json!(clip)).unwrap());
    p.sequences.values().find_map(|s| s.clip(id)).is_some_and(|c| c.grade.iter().flat_map(|g| &g.nodes).any(|n| n.label == pn_engine::photos::CAMERA))
}
fn begin(d: &Desk, album: Id, actor: &str, meanwhile: impl FnOnce(&dyn Fn() -> bool)) -> Value {
    let over = AtomicBool::new(false);
    std::thread::scope(|s| {
        let t = s.spawn(|| {
            let o = d.f.app.call(&Ctx { actor, ..Ctx::none() }, "photo", json!({"op": "auto", "album": format!("timeline:{album}")}));
            over.store(true, Release);
            o.unwrap().json
        });
        let end = Instant::now() + LONG;
        meanwhile(&|| !over.load(Acquire) && Instant::now() < end);
        t.join().unwrap()
    })
}
/// Those that somebody looks at are there before all others, the rest by parts, all of it is one step; and what a person does meanwhile stays.
#[test]
fn what_is_looked_at_begins_first() {
    let d = desk("begins-first");
    let (q, clips) = album(&d, 40);
    let doc = &d.f.app.engine.doc;
    let c = doc.snapshot().seq(q).unwrap().clip(pn_commands::id_of(&json!(clips[37])).unwrap()).unwrap().clone();
    let pb = &d.f.app.engine.playback;
    pb.set_sequence(q);
    pb.seek(c.start, false);
    let steps = doc.history().len();
    let mut seen = vec![];
    let o = begin(&d, q, "person", |on| {
        while on() {
            let there: Vec<usize> = (0..40).filter(|k| began(&d, &clips[*k])).collect();
            if seen.last() != Some(&there) {
                seen.push(there)
            }
            std::thread::sleep(Duration::from_millis(1))
        }
    });
    assert_eq!(o["developed"].as_array().unwrap().len(), 40);
    let first = seen.iter().find(|s| !s.is_empty()).unwrap();
    assert!(first.contains(&37) && first.len() < 16, "{seen:?}");
    assert!(seen.iter().any(|s| (16..40).contains(&s.len())), "{seen:?}");
    assert!(clips.iter().all(|c| began(&d, c)));
    assert_eq!(doc.history().len(), steps + 1);
    doc.undo();
    assert!(!clips.iter().any(|c| began(&d, c)), "one step takes it back");
}
/// A photo that is gone meanwhile, and one that cannot be read, keep no others from beginning; photos that became a set have one tone.
#[test]
fn what_happens_meanwhile() {
    let d = desk("begins-meanwhile");
    let (q, clips) = album(&d, 24);
    let doc = &d.f.app.engine.doc;
    let id = |k: usize| pn_commands::id_of(&json!(clips[k])).unwrap();
    std::fs::write(d.dir.join("DSC_0020.DNG"), b"II*\0nothing").unwrap();
    let mut done = false;
    let o = begin(&d, q, "person", |on| {
        while on() && !done {
            if clips.iter().any(|c| began(&d, c)) {
                let p = doc.snapshot();
                let late: Vec<usize> = (0..24).filter(|k| *k != 20 && !began(&d, &clips[*k])).collect();
                if let [.., a, b, c] = late[..] {
                    doc.edit("gone", "", |p| pn_model::edit::remove_clips(p, q, &[id(a)], false, false)).unwrap();
                    doc.edit("set", "", |p| pn_model::edit::group_clips(p, q, &[id(b), id(c)], None, "set")).unwrap();
                    done = p.seq(q).is_some();
                    let tone = |k: usize| (a != k).then_some(k);
                    std::thread::sleep(Duration::from_millis(1));
                    drop(tone)
                }
            }
            std::thread::sleep(Duration::from_millis(1))
        }
    });
    assert!(done, "it was over before anything else could be done");
    assert!(o["not_developed"][0]["photos"][0] == clips[20].as_str(), "{o}");
    let p = doc.snapshot();
    let s = p.seq(q).unwrap();
    assert_eq!(s.video[0].clips.len(), 23);
    assert!(s.video[0].clips.iter().all(|c| c.id == id(20) || began(&d, &format!("clip:{}", c.id))));
    let node = |c: &pn_model::ClipRef| c.grade.iter().flat_map(|g| &g.nodes).find(|n| n.label == pn_engine::photos::CAMERA).map(|n| serde_json::to_value((&n.params, &n.curves)).unwrap());
    let set: Vec<_> = s.video[0].clips.iter().filter(|c| c.group != 0).map(node).collect();
    assert!(set.len() == 2 && set[0].is_some() && set[0] == set[1], "{set:?}");
}
/// An agent has its album at once. What shows or writes one of its photos waits for that one; saving waits for all of them.
#[test]
fn an_agent_has_its_album_at_once() {
    let d = desk("begins-agent");
    let ids = taken_in(&d, 30);
    let agent = |tool: &str, v: Value| d.f.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).unwrap().json;
    let o = agent("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let clips: Vec<&str> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap()).collect();
    assert_eq!((&o["developing"]["photos"], &o["developed"]), (&json!(30), &Value::Null));
    assert!(clips.iter().filter(|c| began(&d, c)).count() < 30, "it waited for all of them");
    agent("photo", json!({"op": "export", "ids": [clips[29]], "folder": d.dir.join("out"), "format": "jpeg"}));
    assert!(began(&d, clips[29]));
    let there = clips.iter().filter(|c| began(&d, c)).count();
    assert!(there < 30, "what is written waits for nothing else");
    agent("project", json!({"op": "save_as", "path": d.dir.join("a.pounce")}));
    assert!(clips.iter().all(|c| began(&d, c)));
}
/// Several things at once (batch) that take their time are done, while photos begin: those wait, and come then.
#[test]
fn a_batch_is_not_for_nothing() {
    let d = desk("begins-batch");
    let ids = taken_in(&d, 30);
    let agent = |tool: &str, v: Value| d.f.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).unwrap().json;
    let o = agent("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let clips: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    let there = || clips.iter().filter(|c| began(&d, c)).count();
    assert!(there() < 30);
    for k in 0..3 {
        d.f.app
            .batch(&pn_commands::Args::new(json!({})).unwrap(), "Slow", || {
                agent("photo", json!({"op": "edit", "ids": [clips[k]], "values": {"dehaze": 10}}));
                std::thread::sleep(Duration::from_millis(1500));
                Ok(())
            })
            .unwrap();
    }
    agent("project", json!({"op": "save_as", "path": d.dir.join("a.pounce")}));
    assert_eq!(there(), 30);
}
/// What judges a photo that came in a moment ago judges it as it begins, by whatever way an agent asks: Auto for what the camera's file holds would come on top of the camera's light.
#[test]
fn an_agent_judges_photos_as_they_begin() {
    let d = desk("begins-judged");
    let agent = |tool: &str, v: Value| d.f.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).unwrap().json;
    let o = agent("photo", json!({"op": "album", "name": "A", "ids": taken_in(&d, 30)}));
    let clips: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    let tone = |c: &str| json!({"op": "tone", "ids": [c]});
    let first = [agent("photo", tone(&clips[29]))["toned"][0]["values"].clone(), agent("command_run", json!({"id": "photo", "args": tone(&clips[28])}))["toned"][0]["values"].clone()];
    agent("batch", json!({"ops": [{"tool": "photo", "args": tone(&clips[27])}]}));
    assert!(clips[27..].iter().all(|c| began(&d, c)), "{:?}", clips.iter().map(|c| began(&d, c)).collect::<Vec<_>>());
    agent("project", json!({"op": "save_as", "path": d.dir.join("a.pounce")}));
    // the same again, when all of it is long there
    for (c, then) in [&clips[29], &clips[28]].into_iter().zip(first) {
        agent("photo", json!({"op": "reset", "ids": [c], "what": ["light", "color"]}));
        if !began(&d, c) {
            agent("photo", json!({"op": "auto", "ids": [c]}));
        }
        assert_eq!(agent("photo", tone(c))["toned"][0]["values"], then, "{c}");
    }
}
/// Warmer or colder than it was shot, as an agent asks it of any photo, is the light that camera RAW is developed for: the sliders of the Photo page show it. It looks as the node would
/// make it.
#[test]
fn warmer_is_how_camera_raw_is_developed() {
    let d = desk("begins-warmer");
    let (q, clips) = album(&d, 3);
    let q = format!("timeline:{q}");
    let edit = |c: &str, v: Value| d.f.call("photo", json!({"op": "edit", "ids": [c], "values": v}));
    let get = |c: &str| d.f.call("grade", json!({"op": "get", "clip": c, "timeline": q}))["grades"][0]["nodes"][0].clone();
    clips.iter().for_each(|c| drop(edit(c, json!({"exposure": 0.2}))));
    let was = d.out("was");
    // by the node, as before
    let n = get(&clips[0])["id"].as_u64().unwrap();
    d.f.call("param_set", json!({"target": format!("node:{}/{n}", clips[0].trim_start_matches("clip:")), "values": {"temp": 30, "tint": -15}, "timeline": q}));
    let node = d.out("node");
    d.f.call("param_set", json!({"target": format!("node:{}/{n}", clips[0].trim_start_matches("clip:")), "values": {"temp": 0, "tint": 0}, "timeline": q}));
    let shot = edit(&clips[0], json!({"temp": 0}))["developed_for"][0].clone();
    let o = edit(&clips[0], json!({"temp": 30, "tint": -15}));
    let (to, v) = (o["developed_for"][0].clone(), get(&clips[0])["values"].clone());
    println!("{shot} {to} {v}");
    let num = |v: &Value, k: &str| v[k].as_f64().unwrap();
    assert!(num(&to, "kelvin") > num(&shot, "kelvin") + 300.0 && (num(&to, "tint") - num(&shot, "tint") + 10.0).abs() < 0.11, "{shot} {to}");
    assert!(v["temp"].is_null() && v["tint"].is_null() && v["exposure"] == 0.2, "{v}");
    let raw = d.out("raw");
    let mean = |i: &pn_media::Image| -> [f64; 3] { std::array::from_fn(|k| i.px.iter().map(|p| p[k] as f64).sum::<f64>() / i.px.len() as f64) };
    let [a, b, c] = [&was, &node, &raw].map(|x| mean(&x[0].0));
    println!("{a:.3?} {b:.3?} {c:.3?}");
    // (warmer and greener, by as much)
    assert!((0..3).all(|k| (b[k] - c[k]).abs() < 0.02) && a[2] - c[2] > 0.03, "{a:?} {b:?} {c:?}");
    // more of it, back again, and in kelvin, which has the last word
    let more = edit(&clips[0], json!({"temp": {"add": 10}}))["developed_for"][0].clone();
    assert!(num(&more, "kelvin") > num(&to, "kelvin") && more["tint"] == to["tint"], "{to} {more}");
    assert_eq!(edit(&clips[0], json!({"temp": 0, "tint": 0}))["developed_for"][0], shot);
    assert!(edit(&clips[0], json!({"temp": 40, "raw_temperature": 4000}))["developed_for"][0]["kelvin"] == 4000.0);
    let warm = edit(&clips[0], json!({"white_balance": "tungsten", "temp": 5}))["developed_for"][0].clone();
    assert!((2860.0..3000.0).contains(&num(&warm, "kelvin")), "{warm}");
    // a picture among them: all of them get it alike
    let j = d.photo("A.jpg", USUAL);
    let j = d.f.call("photo", json!({"op": "album", "album": "A", "ids": [j]}))["added"][0]["clip"].as_str().unwrap().to_string();
    let o = d.f.call("photo", json!({"op": "edit", "ids": [clips[1], j], "values": {"temp": 12}}));
    assert!(o["developed_for"].is_null() && get(&clips[1])["values"]["temp"] == 12.0 && get(&j)["values"]["temp"] == 12.0, "{o}");
    // the others are as they were
    let end = d.out("end");
    assert_eq!(mean(&end[2].0), mean(&was[2].0));
}
