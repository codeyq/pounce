//! Many photos of camera RAW are taken in: the first ones are there to be looked at and changed while the rest is read.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_base::*;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

/// So many photos; `every`: seconds between them.
fn shots(d: &Desk, n: u32, every: u32) -> Vec<PathBuf> {
    (0..n).map(|k| {
        let p = d.dir.join(format!("DSC_{k:04}.DNG"));
        let s = k * every;
        dng::write(&p, 480, 320, &format!("2026:09:03 06:{:02}:{:02}", s / 60, s % 60), |x, y| dng::chart(x + k, y, 480, 320));
        p
    }).collect()
}
fn import(d: &Desk, paths: &[PathBuf], cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Value> {
    let c = Ctx { actor: "person", cancelled, ..Ctx::none() };
    d.f.app.call(&c, "media_import", json!({"paths": paths})).map(|o| o.json)
}
#[test]
fn the_first_photos_are_there_while_the_rest_is_read() {
    let d = desk("parts");
    let paths = shots(&d, 150, 0);
    let doc = &d.f.app.engine.doc;
    let had = doc.snapshot().media.len();
    let over = AtomicBool::new(false);
    let (mut seen, mut o) = (vec![], Value::Null);
    std::thread::scope(|s| {
        let t = s.spawn(|| { let r = import(&d, &paths, &|| false); over.store(true, Release); r.unwrap() });
        let end = Instant::now() + Duration::from_secs(120);
        while !over.load(Acquire) && Instant::now() < end {
            let n = doc.snapshot().media.len() - had;
            if seen.last() != Some(&n) {
                seen.push(n)
            }
            std::thread::sleep(Duration::from_millis(1))
        }
        o = t.join().unwrap()
    });
    assert!(seen.iter().any(|n| (1..150).contains(n)) && seen.is_sorted(), "{seen:?}");
    assert_eq!((doc.snapshot().media.len() - had, o["imported"].as_array().unwrap().len(), &o["failed"]), (150, 150, &json!([])));
    // in their order, and one step back
    let p = doc.snapshot();
    let names: Vec<String> = o["imported"].as_array().unwrap().iter().map(|m| p.media[&pn_commands::id_of(&m["id"]).unwrap()].name.clone()).collect();
    assert!(names.is_sorted() && names.len() == 150, "{names:?}");
    doc.undo();
    assert_eq!(doc.snapshot().media.len(), had, "one step takes all of them back");
}
/// What is done meanwhile stays, and what was cancelled is as if it had never been begun.
#[test]
fn what_is_done_meanwhile_stays() {
    let d = desk("meanwhile");
    let paths = shots(&d, 150, 0);
    let doc = d.f.app.engine.doc.clone();
    let had = doc.snapshot().media.len();
    // cancelled when the first ones are there
    let there = { let doc = doc.clone(); move || doc.snapshot().media.len() > had };
    let e = import(&d, &paths, &there).unwrap_err().to_string();
    assert!(e.contains("nothing was imported") && doc.snapshot().media.len() == had, "{e}");
    // somebody changes one of them while the rest is read
    let changed = Arc::new(AtomicBool::new(false));
    std::thread::scope(|s| {
        let t = s.spawn(|| import(&d, &paths, &|| false).unwrap());
        let end = Instant::now() + Duration::from_secs(120);
        while !changed.load(Acquire) && !t.is_finished() && Instant::now() < end {
            let p = doc.snapshot();
            if let Some(m) = p.media.values().find(|m| m.name == "DSC_0003.DNG").filter(|_| p.media.len() - had < 150) {
                let id = m.id;
                doc.edit("stars", "", |p| { p.media_mut(id)?.rating = 5; Ok(()) }).unwrap();
                changed.store(true, Release)
            }
            std::thread::sleep(Duration::from_millis(1))
        }
        t.join().unwrap();
    });
    let p = doc.snapshot();
    assert!(changed.load(Acquire), "all of them came at once");
    assert_eq!((p.media.len() - had, p.media.values().find(|m| m.name == "DSC_0003.DNG").map(|m| m.rating)), (150, Some(5)));
}
/// Photos that were taken at equal intervals are one clip as ever, however many come with them.
#[test]
fn a_time_lapse_is_one_clip() {
    let d = desk("lapse");
    let paths = shots(&d, 100, 5);
    let had = d.f.app.engine.doc.snapshot().media.len();
    let o = import(&d, &paths, &|| false).unwrap();
    assert_eq!((d.f.app.engine.doc.snapshot().media.len() - had, o["lapses"].as_array().map(|l| l.len())), (1, Some(1)), "{o}");
}
