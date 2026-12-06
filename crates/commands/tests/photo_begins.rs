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
