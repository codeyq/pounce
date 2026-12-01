//! Timecode as evidence (media-relink): a copy in another codec and under another name is found by when it was recorded, over the folders that are
//! named; what was recorded at another time, or at a time that no clock tells, is not.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A movie whose first frame has this timecode. Software encoders.
fn clip(name: &str, tc: &str, frames: u32, rate: u32, codec: &[&str]) -> Option<PathBuf> {
    let src = format!("testsrc2=size=320x180:rate={rate},trim=end_frame={frames}");
    let mut a = vec!["-f", "lavfi", "-i", src.as_str()];
    a.extend(codec);
    a.extend(["-timecode", tc]);
    fixture(name, &a)
}
const MASTER: &[&str] = &["-c:v", "prores_ks", "-profile:v", "1"];
const SMALL: &[&str] = &["-c:v", "mpeg4", "-q:v", "8"];
/// A project with one item, and the folder that its file is in no more.
fn gone(name: &str, file: &Path) -> (Kit, String, PathBuf) {
    let k = empty(name);
    let src = k.dir.join("card");
    std::fs::create_dir_all(&src).unwrap();
    let at = src.join("A001.mov");
    std::fs::copy(file, &at).unwrap();
    let id = k.ok("media_import", json!({"paths": [at]}))["imported"][0]["id"].as_str().unwrap().to_string();
    std::fs::remove_file(&at).unwrap();
    let new = k.dir.join("archive/deep");
    std::fs::create_dir_all(&new).unwrap();
    (k, id, new)
}
fn put(dir: &Path, file: &Path, name: &str) -> PathBuf {
    let to = dir.join(name);
    std::fs::copy(file, &to).unwrap();
    to
}
fn found(k: &Kit, more: Value) -> Vec<(String, String)> {
    let mut a = json!({"op": "suggest", "folders": [k.dir.join("archive")]});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let o = k.ok("media_relink", a);
    o["candidates"].as_array().unwrap().iter().map(|c| (c["path"].as_str().unwrap().rsplit('/').next().unwrap().to_string(), c["evidence"].as_str().unwrap().to_string())).collect()
}
#[test]
fn a_copy_is_found_by_when_it_was_recorded() {
    let tc = "10:20:30:05";
    let (Some(master), Some(small)) = (clip("tc_master.mov", tc, 50, 25, MASTER), clip("tc_small.mov", tc, 50, 25, SMALL)) else { return };
    let (late, long, film) = (clip("tc_late.mov", "10:20:30:06", 50, 25, SMALL).unwrap(), clip("tc_long.mov", tc, 60, 25, SMALL).unwrap(), clip("tc_film.mov", tc, 50, 24, SMALL).unwrap());
    let (k, id, dir) = gone("relink-tc", &master);
    for (f, n) in [(&late, "late.mov"), (&long, "long.mov"), (&film, "film.mov")] {
        put(&dir, f, n);
    }
    // nothing of it was recorded then
    assert!(found(&k, json!({"match": "timecode"})).is_empty());
    put(&dir, &small, "Sunrise small.mov");
    std::fs::write(dir.join("no movie.mov"), b"nothing").unwrap();
    assert!(found(&k, json!({})).is_empty(), "other names are looked into only when it is asked for");
    assert!(found(&k, json!({"match": "content"})).is_empty());
    let one = |e: &str| vec![("Sunrise small.mov".to_string(), e.to_string())];
    assert_eq!(found(&k, json!({"match": "timecode"})), one("timecode"));
    // it is another file: never by itself, only when it is asked for
    let path = |k: &Kit| k.app.project().media.values().next().unwrap().path.clone();
    let was = path(&k);
    let o = k.ok("media_relink", json!({"op": "auto", "folders": [k.dir.join("archive")]}));
    assert!(o["relinked"].as_array().unwrap().is_empty() && path(&k) == was, "{o}");
    let o = k.ok("media_relink", json!({"op": "auto", "folders": [k.dir.join("archive")], "match": "timecode"}));
    assert_eq!((o["relinked"][0]["id"].as_str(), o["relinked"][0]["evidence"].as_str(), o["offline"].as_array().map(Vec::len)), (Some(id.as_str()), Some("timecode"), Some(0)), "{o}");
    assert!(path(&k).ends_with("archive/deep/Sunrise small.mov"));
    let m = k.app.project().media.values().next().unwrap().clone();
    assert!(m.info.video[0].codec.contains("mpeg4") || m.info.video[0].codec.contains("mp4v"), "the facts are the new file's: {}", m.info.video[0].codec);
    assert_eq!(m.info.start_tc, Some((((10 * 60) + 20) * 60 + 30) * 25 + 5));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(path(&k), was);
    // the file itself, whatever it is called now, speaks louder
    put(&dir, &master, "whatever.mov");
    let all = found(&k, json!({"match": "timecode"}));
    assert_eq!((all[0].clone(), all.len()), (("whatever.mov".into(), "content".into()), 2), "{all:?}");
    let o = k.ok("media_relink", json!({"op": "auto", "folders": [k.dir.join("archive")], "match": "timecode"}));
    assert_eq!(o["relinked"][0]["evidence"], "content", "{o}");
}
/// The name of a file that has another content: the timecode says whether it is the same recording.
#[test]
fn a_name_with_another_content() {
    let tc = "10:20:30:05";
    let (Some(master), Some(small)) = (clip("tc_master.mov", tc, 50, 25, MASTER), clip("tc_small.mov", tc, 50, 25, SMALL)) else { return };
    let late = clip("tc_late.mov", "10:20:30:06", 50, 25, SMALL).unwrap();
    let (k, _, dir) = gone("relink-name", &master);
    put(&dir, &small, "A001.mov");
    let other = k.dir.join("archive/other");
    std::fs::create_dir_all(&other).unwrap();
    put(&other, &late, "A001.MOV");
    let a = |f: &str, e: &str| (f.to_string(), e.to_string());
    assert_eq!(found(&k, json!({})), [a("A001.mov", "timecode"), a("A001.MOV", "other_content")]);
    let o = k.ok("media_relink", json!({"op": "auto", "folders": [k.dir.join("archive")]}));
    assert!(o["relinked"].as_array().unwrap().is_empty(), "not without a word: {o}");
    assert_eq!(o["same_name_other_content"].as_array().map(Vec::len), Some(1), "{o}");
}
/// Recorders that count from 0 all count the same.
#[test]
fn a_clock_at_zero_is_no_evidence() {
    let (Some(a), Some(b)) = (clip("tc_zero.mov", "00:00:00:00", 50, 25, MASTER), clip("tc_zero_small.mov", "00:00:00:00", 50, 25, SMALL)) else { return };
    let (k, _, dir) = gone("relink-zero", &a);
    put(&dir, &b, "another.mov");
    put(&dir, &b, "A001.mov");
    assert_eq!(found(&k, json!({"match": "timecode"})), [("A001.mov".to_string(), "other_content".to_string())]);
}
