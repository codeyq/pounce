//! F1 of V-6, round 15: work that is in no file belongs to who made it. The real server over stdio, one client after the other and two at once: killed,
//! ended in order, closed; nobody's next session writes over what the one before had not saved, and everybody is told of it.
mod client;
use client::{Rig, ms};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn work(o: &Value) -> Vec<Value> {
    o["unsaved_work"].as_array().cloned().unwrap_or_default()
}

/// As the reviewer found it, in every way in which a session can end.
#[test]
fn the_next_session_is_told_and_writes_over_nothing() {
    let mut bad = vec![];
    for how in ["killed", "terminated", "client gone", "closed", "another project"] {
        let r = Rig::new(&how.replace(' ', "-"));
        let mut lin = r.session("lin");
        assert!(work(&r.open(&mut lin)).is_empty(), "nothing is unsaved yet");
        lin.marks(0, 25, "lin");
        let kept = lin.kept("lin-24");
        let state = std::fs::read(&kept).unwrap();
        let mut alive = None;
        match how {
            "closed" | "another project" => {
                let o = lin.call("project", if how == "closed" { json!({"op": "close"}) } else { json!({"op": "new", "name": "other"}) });
                let told = PathBuf::from(o["previous_autosaved_to"].as_str().unwrap());
                assert_eq!(std::fs::read(&told).unwrap().len(), state.len(), "{how}");
                alive = Some(lin)
            }
            _ => lin.end(how),
        }
        let state = std::fs::read(&kept).unwrap_or(state);
        let mut mo = r.session("mo");
        let o = r.open(&mut mo);
        let w = work(&o);
        if w.len() != 1 || w[0]["edits"] != 25 || w[0]["who"] != json!(["agent:lin"]) || w[0]["autosave"] != json!(kept) || !w[0]["recover"].to_string().contains("recover") || w[0]["unix"].as_u64().is_none() {
            bad.push(format!("{how}: told {}", o["unsaved_work"]))
        }
        mo.marks(0, 1, "mo");
        let his = mo.kept("mo-0");
        if his == kept || std::fs::read(&kept).ok().as_ref() != Some(&state) {
            bad.push(format!("{how}: the work of the session before is written over"));
            continue;
        }
        // saved, and opened again: still there, and the file is newer
        mo.call("project", json!({"op": "save"}));
        if his.exists() {
            bad.push(format!("{how}: what is saved is still an autosave"))
        }
        mo.end("client gone");
        let mut mo = r.session("mo");
        let o = r.open(&mut mo);
        let w = work(&o);
        if w.len() != 1 || w[0]["file_is_newer"] != true || w[0]["edits"] != 25 {
            bad.push(format!("{how}: after a save of another: {}", o["unsaved_work"]));
            continue;
        }
        // brought back: nothing is written yet, the text does not call the file older, and both are kept
        let file = std::fs::read(&r.film).unwrap();
        let o = mo.call("project", json!({"op": "recover", "path": kept}));
        let note = o["note"].to_string();
        if o["file_is_newer"] != true || !note.contains("newer") || o["belongs_to"] != json!(r.film) {
            bad.push(format!("{how}: {o}"))
        }
        assert!(mo.names().len() == 25 && std::fs::read(&r.film).unwrap() == file && std::fs::read(&kept).unwrap() == state, "{how}");
        mo.call("project", json!({"op": "save_as", "path": r.film, "overwrite": true}));
        let backup = r.film.with_file_name(".film.pounce.saves/1.pounce");
        assert_eq!(std::fs::read(&backup).unwrap(), file, "{how}: what was in the file is in the backups");
        // taken and saved: nobody is told any more
        mo.end("client gone");
        let mut mo = r.session("mo");
        let o = r.open(&mut mo);
        if !work(&o).is_empty() || mo.names().len() != 25 {
            bad.push(format!("{how}: when it is in the file: {}", o["unsaved_work"]))
        }
        drop(alive);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The same person comes back, again and again, each time without saving; and throws one away with a word.
#[test]
fn every_session_has_its_own() {
    let r = Rig::new("own");
    let mut kept = vec![];
    for k in 0..4usize {
        let mut s = r.session("lin");
        let w = work(&r.open(&mut s));
        assert_eq!(w.len(), k, "{w:?}");
        s.marks(0, k + 1, &format!("s{k}"));
        kept.push((s.kept(&format!("s{k}-{k}")), k + 1));
        s.end(if k % 2 == 0 { "killed" } else { "client gone" });
    }
    let mut s = r.session("mo");
    let w = work(&r.open(&mut s));
    let mut edits: Vec<u64> = w.iter().map(|x| x["edits"].as_u64().unwrap()).collect();
    assert!(edits.len() == 4 && edits[0] == 4, "newest first: {edits:?}");
    edits.sort();
    assert_eq!(edits, [1, 2, 3, 4]);
    // thrown away, with a word: that one and no other, and it is kept for a while
    // who made it has to say so
    let e = s.refused("project", json!({"op": "forget", "path": kept[1].0}));
    assert!(e.contains("the work of agent:") && kept[1].0.exists(), "{e}");
    let o = s.call("project", json!({"op": "forget", "path": kept[1].0, "discard": true}));
    assert!(!kept[1].0.exists() && kept[0].0.exists() && kept[2].0.exists(), "{o}");
    assert!(Path::new(o["kept_in"].as_str().unwrap()).exists(), "{o}");
    assert_eq!(work(&r.open(&mut s)).len(), 3);
    // only what is such work
    let e = s.refused("project", json!({"op": "forget", "path": r.film}));
    assert!(e.contains("not") && r.film.exists(), "{e}");
    // given up by who made it
    s.marks(0, 2, "mo");
    let mine = s.kept("mo-1");
    let o = s.call("project", json!({"op": "new", "name": "x", "discard": true}));
    assert!(!mine.exists() && Path::new(o["discarded_to"].as_str().unwrap()).exists(), "{o}");
    assert_eq!(work(&r.open(&mut s)).len(), 3, "what was given up is not offered");
    // what is taken and then given up is still that of who made it
    s.call("project", json!({"op": "recover", "path": kept[2].0}));
    s.marks(5, 1, "mo");
    s.call("project", json!({"op": "new", "name": "x", "discard": true}));
    assert!(kept[2].0.exists());
    assert_eq!(work(&r.open(&mut s)).len(), 3);
}
/// Two at once: who only reads the file has work of their own; who holds it is not told of theirs as if it were lost.
#[test]
fn two_at_once() {
    let r = Rig::new("two");
    let (mut lin, mut mo) = (r.session("lin"), r.session("mo"));
    r.open(&mut lin);
    lin.marks(0, 3, "lin");
    let a = lin.kept("lin-2");
    let o = r.open(&mut mo);
    assert!(o["held_by"].is_string() || o["held_by"].is_object(), "{o}");
    assert!(work(&o).iter().all(|w| w["open_in"].is_string()), "{o}");
    mo.marks(0, 2, "mo");
    let b = mo.kept("mo-1");
    assert_ne!(a, b);
    mo.end("killed");
    lin.marks(3, 1, "lin");
    lin.kept("lin-3");
    assert!(std::fs::read_to_string(&b).unwrap().contains("mo-1"));
    lin.call("project", json!({"op": "save"}));
    let o = r.open(&mut lin);
    let w = work(&o);
    assert!(w.len() == 1 && w[0]["who"] == json!(["agent:mo"]) && w[0]["edits"] == 2, "{o}");
}
/// F5: projects that were never saved stay, however many, and it is said how many and how much they are.
#[test]
fn seventy_projects_stay() {
    let r = Rig::new("seventy");
    let mut s = r.session("lin");
    let mut told = vec![];
    for k in 0..70 {
        let o = s.call("project", json!({"op": "new", "name": "m"}));
        told.extend(o["previous_autosaved_to"].as_str().map(PathBuf::from));
        s.call("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));
        s.call("marker", json!({"op": "add", "at": "1s", "name": format!("k{k}")}));
    }
    assert_eq!(told.len(), 69);
    let gone: Vec<usize> = (0..69).filter(|k| !std::fs::read_to_string(&told[*k]).is_ok_and(|t| t.contains(&format!("\"k{k}\"")))).collect();
    assert!(gone.is_empty(), "{} are gone: {gone:?}", gone.len());
    s.kept("k69");
    let o = s.call("project", json!({"op": "recover"}));
    let bytes: u64 = o["autosaves"].as_array().unwrap().iter().map(|a| a["bytes"].as_u64().unwrap()).sum();
    assert!(o["count"] == 70 && o["bytes"] == bytes && bytes > 70_000, "{} {}", o["count"], o["bytes"]);
    // and when there are many, it is said without being asked
    let o = s.call("project", json!({"op": "new", "name": "m"}));
    assert_eq!(o["autosaves"]["count"], 70, "{o}");
    assert!(o["autosaves"]["bytes"].as_u64().is_some());
}
/// Killed in the middle of everything, again and again: what was answered and then kept is always somewhere.
#[test]
fn killed_at_any_time() {
    let r = Rig::new("any");
    let seed: u64 = std::env::var("PN_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(7);
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut n = |k: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) % k
    };
    // the last state of each session that was seen in an autosave and is in no file: by its last marker
    let mut want: Vec<String> = vec![];
    for k in 0..10 {
        let mut s = r.session(["lin", "mo", "ana"][n(3) as usize]);
        let o = r.open(&mut s);
        let w = work(&o);
        for m in &want {
            assert!(w.iter().any(|w| std::fs::read_to_string(w["autosave"].as_str().unwrap()).is_ok_and(|t| t.contains(&format!("\"{m}\"")))), "round {k}: {m} is not named: {w:?}");
        }
        assert_eq!(w.len(), want.len(), "round {k}");
        let edits = 1 + n(4) as usize;
        let word = format!("r{k}");
        s.marks(0, edits, &word);
        let last = format!("{word}-{}", edits - 1);
        s.kept(&last);
        match n(5) {
            0 => {
                s.call("project", json!({"op": "save"}));
                s.end("killed");
            }
            1 => {
                // in the middle of a save
                s.n += 1;
                let id = s.n;
                s.write(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": "command_run", "arguments": {"id": "project", "args": {"op": "save"}}}}));
                std::thread::sleep(Duration::from_micros(n(4000)));
                s.end("killed");
                if !std::fs::read_to_string(&r.film).unwrap().contains(&format!("\"{last}\"")) {
                    want.push(last)
                }
            }
            2 => {
                s.end("terminated");
                want.push(last)
            }
            _ => {
                s.end("killed");
                want.push(last)
            }
        }
    }
    assert!(!r.library().is_empty() && !want.is_empty());
}
