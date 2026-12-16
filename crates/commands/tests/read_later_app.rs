//! core-scale, "lazy timeline loading", as the program does it: a film of 10,000 clips in 100 timelines and 5,000 media that this version saved is
//! opened with the timeline that is open alone read; an edit there reads no other; another timeline is read when it is opened. Measured by hand:
//! cargo test -p pn-commands --test read_later_app -- --ignored --nocapture
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

fn large(timelines: usize, clips: usize, media: usize) -> Project {
    let mut p = Project { name: "Large".into(), ..Default::default() };
    let r = FrameRate::new(25, 1);
    let ids: Vec<Id> = (0..media)
        .map(|i| {
            let info = MediaInfo { container: "mov".into(), duration: Time::SECOND * 60, fingerprint: i as u64 + 1, video: vec![VideoStream { width: 3840, height: 2160, rate: r, frames: 1500, ..Default::default() }], audio: vec![AudioStream { channels: 2, sample_rate: 48_000, duration: Time::SECOND * 60, ..Default::default() }], color_space: "slog3-sgamut3cine".into(), ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/CARD{}/C{i:04}.MP4", i / 100), info, offline: true, ..Default::default() })
        })
        .collect();
    for t in 0..timelines {
        let mut s = Sequence { name: format!("Reel {t}"), rate: r, width: 1920, height: 1080, ..Default::default() };
        let links: Vec<Id> = (0..clips / 2).map(|_| p.new_id()).collect();
        for (k, kind) in [TrackKind::Video, TrackKind::Audio].into_iter().enumerate() {
            let list = (0..clips / 2).map(|i| Arc::new(Clip { id: p.new_id(), media: ids[(t * 37 + i) % ids.len()], name: format!("C{i:04}"), start: r.from_frame(50 * i as i64), dur: r.from_frame(50), link: links[i], ..Default::default() })).collect();
            let track = Arc::new(Track { id: p.new_id(), kind, clips: list, ..Default::default() });
            if k == 0 { s.video.push(track) } else { s.audio.push(track) }
        }
        p.add_sequence(s);
    }
    p
}
/// Opens the film, edits a clip of the open timeline, opens another timeline: how many timelines are not read after each, and how long each took (ms).
fn steps(k: &Kit, f: &std::path::Path) -> ([usize; 3], [f64; 3]) {
    let t = Instant::now();
    k.ok("project", json!({"op": "open", "path": f, "discard": true}));
    let open = t.elapsed().as_secs_f64() * 1e3;
    let p = k.p();
    let after_open = p.sequences.unread();
    let c = p.active().unwrap().video[0].clips[20].id;
    let t = Instant::now();
    k.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 40}}));
    let edit = t.elapsed().as_secs_f64() * 1e3;
    let after_edit = k.p().sequences.unread();
    let a = k.p().active_sequence;
    let other = *k.p().sequences.all_keys().find(|i| **i != a && (!k.p().sequences.is_read(i) || k.p().sequences.unread() == 0)).unwrap();
    let t = Instant::now();
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{other}")}));
    let second = t.elapsed().as_secs_f64() * 1e3;
    assert!(k.p().sequences.is_read(&other));
    ([after_open, after_edit, k.p().sequences.unread()], [open, edit, second])
}
fn film(k: &Kit) -> std::path::PathBuf {
    k.app.engine.doc.reset(large(100, 100, 5_000));
    let f = k.dir.join("large.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    k.ok("project", json!({"op": "new", "name": "x", "discard": true}));
    f
}

#[test]
fn the_other_timelines_are_read_when_they_are_used() {
    let k = empty("read-later-app");
    let f = film(&k);
    let (unread, _) = steps(&k, &f);
    assert_eq!(unread, [99, 99, 98], "not read after opening, after an edit, after another timeline was opened");
    // what is saved then is the film with its edit; a timeline that was not read and has its copies (`snapshots::keep_changed`) stays unread
    k.ok("project", json!({"op": "save"}));
    assert_eq!(k.p().sequences.unread(), 98, "saved");
    let q = serialize::load_project(&f).unwrap();
    assert_eq!(q.sequences.len(), 100);
    assert_eq!(q.sequences.values().map(|s| s.tracks().map(|t| t.clips.len()).sum::<usize>()).sum::<usize>(), 10_000);
}

#[test]
#[ignore = "measures; by hand, the load beside the numbers"]
fn what_opening_and_the_first_edit_cost() {
    let k = empty("read-later-measure");
    let f = film(&k);
    let load = || String::from_utf8_lossy(&std::process::Command::new("/usr/bin/uptime").output().map(|o| o.stdout).unwrap_or_default()).trim().to_string();
    // read later and read whole, in turns: a copy that nobody noted is read whole
    let whole = k.dir.join("whole.pounce");
    std::fs::write(&whole, std::fs::read(&f).unwrap()).unwrap();
    let mut took: [Vec<[f64; 3]>; 2] = [vec![], vec![]];
    for round in 0..7 {
        for (i, g) in [&f, &whole].into_iter().enumerate() {
            let (unread, t) = steps(&k, g);
            if round == 0 {
                println!("{}: not read after opening, the first edit, another timeline: {unread:?}", ["read later", "read whole"][i]);
            }
            took[i].push(t);
        }
        // (what was saved is written over nothing: the file stays as it was)
        k.ok("project", json!({"op": "new", "name": "x", "discard": true}));
        if round % 3 == 0 {
            println!("{}", load());
        }
    }
    for (i, v) in took.iter().enumerate() {
        let mid = |j: usize| {
            let mut x: Vec<f64> = v.iter().map(|t| t[j]).collect();
            x.sort_by(f64::total_cmp);
            x[x.len() / 2]
        };
        println!("{}: open {:.0} ms, first edit {:.1} ms, another timeline {:.1} ms (medians of {})", ["read later", "read whole"][i], mid(0), mid(1), mid(2), v.len());
    }
}

/// A timeline that would contain itself through timelines that are not read yet is refused as ever: A holds B, B holds C; opened with C alone read, C may
/// take neither A nor B, and nothing is done.
#[test]
fn none_contains_itself_through_what_is_not_read() {
    let k = empty("read-later-cycle");
    k.app.engine.doc.reset(Project::default());
    let make = |n: &str| k.ok("timeline", json!({"op": "create", "name": n, "rate": "25", "size": [640, 360]}))["timeline"].as_str().unwrap().to_string();
    let (a, b, c) = (make("A"), make("B"), make("C"));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "overwrite", "at": "0", "timeline": c, "track": "V1"}));
    k.ok("place", json!({"source": {"kind": "compound", "timeline": c}, "timeline": b}));
    k.ok("place", json!({"source": {"kind": "compound", "timeline": b}, "timeline": a}));
    k.ok("timeline", json!({"op": "activate", "timeline": c}));
    let f = k.dir.join("cycle.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    k.ok("project", json!({"op": "new", "name": "x", "discard": true}));
    k.ok("project", json!({"op": "open", "path": f, "discard": true}));
    assert_eq!(k.p().sequences.unread(), 2, "A and B are not read after opening");
    let held = k.p();
    for (what, tool, args) in [
        ("into C", "place", json!({"source": {"kind": "compound", "timeline": a}, "timeline": c})),
        ("B into C", "place", json!({"source": {"kind": "compound", "timeline": b}, "timeline": c})),
    ] {
        let e = k.no(tool, args);
        assert!(e.contains("contain itself"), "{what}: {e}");
        assert!(*k.p() == *held, "{what}: something was done");
    }
}
