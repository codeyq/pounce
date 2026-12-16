//! `core-scale`: what opening, the first edit of every usual kind, another timeline and a save cost of a film of 10,000 clips, 100 timelines and 5,000
//! media whose other timelines are read when they are used, beside the same film read whole. By hand, in a release build, the load beside the numbers:
//! cargo test --release -p pn-commands --test read_later_costs -- --ignored --nocapture
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

const R: FrameRate = FrameRate::new(25, 1);
/// A large film: 1,000 shots with their sound and titles in the open timeline, about 24 in each of the others.
fn large() -> Project {
    let mut p = Project::default();
    let d = R.from_frame(100_000);
    let m: Vec<Id> = (0..5_000)
        .map(|i| {
            let v = VideoStream { codec: "h264".into(), rate: R, duration: d, width: 3840, height: 2160, frames: 100_000, par: 1.0, ..Default::default() };
            let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() };
            let info = MediaInfo { duration: d, video: vec![v], audio: vec![a], ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/C{i:04}.MP4"), info, offline: true, ..Default::default() })
        })
        .collect();
    let mut film = 0;
    for t in 0..100usize {
        let n = if t == 0 { 1000i64 } else { 24 };
        let (mut v, mut a, mut o) = (vec![], vec![], vec![]);
        for i in 0..n {
            let link = p.new_id();
            let x = Clip { id: p.new_id(), link, media: m[(t * 37 + i as usize) % m.len()], name: format!("shot {i}"), start: R.from_frame(50 * i), dur: R.from_frame(50), src_in: R.from_frame(1000 + i), ..Default::default() };
            a.push(Arc::new(Clip { id: p.new_id(), ..x.clone() }));
            v.push(Arc::new(x));
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("title {i}"), start: R.from_frame(50 * i + 5), dur: R.from_frame(20), ..Default::default() };
            c.gen_params.set_text("text", &format!("title {i}"));
            o.push(Arc::new(c));
        }
        let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
        let (video, audio) = (vec![track(TrackKind::Video, v), track(TrackKind::Video, o)], vec![track(TrackKind::Audio, a)]);
        let s = p.add_sequence(Sequence { name: format!("Reel {t}"), rate: R, width: 1920, height: 1080, video, audio, ..Default::default() });
        if t == 0 {
            film = s
        }
    }
    p.active_sequence = film;
    p
}
const KINDS: [&str; 13] = ["marker", "parameter", "split", "roll", "slip", "title", "title moved", "ripple trim", "ripple delete", "insert", "bin", "grade group", "composition"];
/// The call of an edit of a kind, the `i`th of it.
fn edit(k: &Kit, kind: &str, i: usize) -> (&'static str, Value) {
    let p = k.p();
    let film = p.active().unwrap();
    let shot = |n: usize| format!("clip:{}", film.video[0].clips[n].id);
    match kind {
        "marker" => ("marker", json!({"op": "add", "at": format!("{}f", i * 7 + 3), "name": "m"})),
        "parameter" => ("param_set", json!({"target": shot(40 + i), "values": {"opacity": 50 + i}})),
        "split" => ("edit", json!({"op": "split", "clips": [shot(100 + 2 * i)], "at": format!("{}f", (100 + i) * 50 + 20)})),
        "roll" => ("trim", json!({"op": "roll", "clip": shot(300 + i), "edge": "tail", "delta": "3f"})),
        "slip" => ("trim", json!({"op": "slip", "clip": shot(340 + i), "delta": "3f"})),
        "title" => ("title", json!({"op": "add", "text": "new", "at": format!("{}f", 20_000 + i * 50 + 30), "dur": "10f"})),
        "title moved" => ("edit", json!({"op": "nudge", "clips": [format!("clip:{}", film.video[1].clips[500 + i].id)], "dt": "2f"})),
        "ripple trim" => ("trim", json!({"op": "ripple", "clip": shot(5 + i), "edge": "tail", "delta": "-2f"})),
        "ripple delete" => ("edit", json!({"op": "ripple_delete", "clips": [shot(10 + i)]})),
        "insert" => ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "20f"}, "mode": "insert", "at": format!("{}f", i * 50), "track": "V1"})),
        "bin" => ("media_set", json!({"op": "bin_create", "name": format!("Day {i}")})),
        "grade group" => ("grade_group", json!({"op": "add", "clips": [shot(600 + i)], "name": format!("Look {i}")})),
        _ => ("comp", json!({"op": "create", "name": format!("Alone {i}")})),
    }
}
/// As a person calls it, from the window (an agent's calls are told more of what they did).
fn person(k: &Kit, tool: &str, a: Value) {
    k.run_as(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}
fn mid(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}
/// Opens `f`, makes the first edit of every kind and four more of it, opens another timeline, saves: (what each took, the edits after the first, unread
/// timelines after opening, after the edits, after another timeline and after the save).
fn round(k: &Kit, f: &std::path::Path) -> (Vec<f64>, Vec<Vec<f64>>, [usize; 4]) {
    let mut took = vec![];
    let t = Instant::now();
    person(k, "project", json!({"op": "open", "path": f, "discard": true}));
    took.push(ms(t));
    let opened = k.p().sequences.unread();
    // what the window looks at of every timeline in its first frame: glances and the media that clips use
    let p = k.p();
    let t = Instant::now();
    let n = p.sequences.glances().filter(|g| g.bin == 0).count() + use_counts(&p).len();
    took.push(ms(t));
    assert!(n > 0);
    let mut more = vec![];
    for kind in KINDS {
        let mut v = vec![];
        for i in 0..5 {
            let (tool, a) = edit(k, kind, i);
            let t = Instant::now();
            person(k, tool, a);
            v.push(ms(t));
        }
        took.push(v[0]);
        more.push(v[1..].to_vec());
    }
    let edited = k.p().sequences.unread();
    let a = k.p().active_sequence;
    let other = *k.p().sequences.all_keys().find(|i| **i != a && (!k.p().sequences.is_read(i) || k.p().sequences.unread() == 0)).unwrap();
    let t = Instant::now();
    person(k, "timeline", json!({"op": "activate", "timeline": format!("timeline:{other}")}));
    took.push(ms(t));
    let second = k.p().sequences.unread();
    // (the film is saved with its own timeline open, as it was opened)
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{a}")}));
    let t = Instant::now();
    person(k, "project", json!({"op": "save"}));
    took.push(ms(t));
    (took, more, [opened, edited, second, k.p().sequences.unread()])
}

#[test]
#[ignore = "measures; by hand, in a release build, the load beside the numbers"]
fn what_a_large_film_costs_read_later_and_whole() {
    let k = empty("read-later-costs");
    let film = large();
    // (every round the same film, written by this version: a file of its own, which the round edits and saves)
    let fresh = |n: usize| {
        k.app.engine.doc.reset(film.clone());
        let f = k.dir.join(format!("large-{n}.pounce"));
        k.ok("project", json!({"op": "save_as", "path": f}));
        k.ok("project", json!({"op": "new", "name": "x", "discard": true}));
        f
    };
    println!("{} MB", std::fs::metadata(fresh(9)).unwrap().len() / 1_000_000);
    let load = || String::from_utf8_lossy(&std::process::Command::new("/usr/bin/uptime").output().map(|o| o.stdout).unwrap_or_default()).trim().to_string();
    let whole = k.dir.join("whole.pounce");
    let names: Vec<String> = ["open", "first look"].into_iter().chain(KINDS).chain(["another timeline", "save"]).map(String::from).collect();
    let mut firsts: [Vec<Vec<f64>>; 2] = [vec![], vec![]];
    let mut rest: [Vec<Vec<f64>>; 2] = [vec![vec![]; KINDS.len()], vec![vec![]; KINDS.len()]];
    for n in 0..5 {
        let f = fresh(n);
        // (the same bytes without the note beside them are read whole: a new file each time, the note of the last save is not beside it)
        let _ = std::fs::remove_file(&whole);
        std::fs::write(&whole, std::fs::read(&f).unwrap()).unwrap();
        for (i, g) in [&f, &whole].into_iter().enumerate() {
            let (took, more, unread) = round(&k, g);
            if n == 0 {
                println!("{}: not read after opening, the edits, another timeline, the save: {unread:?}", ["read later", "read whole"][i]);
            }
            firsts[i].push(took);
            more.into_iter().enumerate().for_each(|(j, v)| rest[i][j].extend(v));
            k.ok("project", json!({"op": "new", "name": "x", "discard": true}));
        }
        if n % 2 == 0 {
            println!("{}", load());
        }
    }
    println!("{:<18} {:>12} {:>12}   (medians of 5; ms)", "", "read later", "read whole");
    for (j, name) in names.iter().enumerate() {
        let m = |i: usize| mid(firsts[i].iter().map(|t| t[j]).collect());
        let after = |i: usize| if (2..=KINDS.len() + 1).contains(&j) { format!(" (then {:.1})", mid(rest[i][j - 2].clone())) } else { String::new() };
        println!("{name:<18} {:>12.1} {:>12.1}   {}{}", m(0), m(1), after(0), after(1));
    }
    println!("{}", load());
}

/// The same film written for `what_the_film_holds`, at the path that `POUNCE_COSTS_FILM` names (in a folder of the caller's), and a copy of its bytes
/// beside it that is read whole (`.whole.pounce`).
#[test]
#[ignore = "measures; by hand, before what_the_film_holds"]
fn the_film_to_hold() {
    let f = std::path::PathBuf::from(std::env::var("POUNCE_COSTS_FILM").expect("POUNCE_COSTS_FILM"));
    let k = empty("read-later-hold");
    k.app.engine.doc.reset(large());
    k.ok("project", json!({"op": "save_as", "path": f}));
    k.ok("project", json!({"op": "new", "name": "x", "discard": true}));
    std::fs::write(f.with_extension("whole.pounce"), std::fs::read(&f).unwrap()).unwrap();
}
/// What a process holds of the film that `the_film_to_hold` wrote, opened read later (or, with `POUNCE_COSTS_WHOLE`, its copy read whole) and looked at
/// as the window first does: its own memory before and after (`sys::process_use`, the footprint that macOS shows). One process for each.
#[test]
#[ignore = "measures; by hand, one process for each way of reading"]
fn what_the_film_holds() {
    let f = std::path::PathBuf::from(std::env::var("POUNCE_COSTS_FILM").expect("POUNCE_COSTS_FILM"));
    let whole = std::env::var_os("POUNCE_COSTS_WHOLE").is_some();
    let f = if whole { f.with_extension("whole.pounce") } else { f };
    let k = empty("read-later-holds");
    let mine = || pn_base::sys::process_use(std::process::id() as i32).unwrap().memory as f64 / 1e6;
    let before = mine();
    person(&k, "project", json!({"op": "open", "path": f, "discard": true}));
    let opened = mine();
    let p = k.p();
    let n = p.sequences.glances().count() + use_counts(&p).len();
    let looked = mine();
    println!("{}: {} unread; MB before {before:.0}, opened {opened:.0} (+{:.0}), first look {looked:.0} (+{:.0}); {n}", if whole { "read whole" } else { "read later" }, p.sequences.unread(), opened - before, looked - before);
}

/// The same, step by step: the film read by the model alone, then kept by a document, then opened by the program.
#[test]
#[ignore = "measures; by hand, one process for each way of reading"]
fn what_the_film_holds_step_by_step() {
    let f = std::path::PathBuf::from(std::env::var("POUNCE_COSTS_FILM").expect("POUNCE_COSTS_FILM"));
    let whole = std::env::var_os("POUNCE_COSTS_WHOLE").is_some();
    let f = if whole { f.with_extension("whole.pounce") } else { f };
    let mine = || pn_base::sys::process_use(std::process::id() as i32).unwrap().memory as f64 / 1e6;
    let m0 = mine();
    let p = serialize::load_project(&f).unwrap();
    let m1 = mine();
    let n = p.sequences.glances().count() + use_counts(&p).len();
    let m2 = mine();
    let unread = p.sequences.unread();
    drop(p);
    let m3 = mine();
    println!("{}: {unread} unread; MB {m0:.0}, read {m1:.0} (+{:.0}), looked at {m2:.0} (+{:.0}), let go {m3:.0}; {n}", if whole { "read whole" } else { "read later" }, m1 - m0, m2 - m0);
}
