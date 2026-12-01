//! Copies that walk what they write, and depth without a bound: none of it may end the process. Every case runs in a process of its own, so that an
//! abort is seen as a failure of that case and does not end the suite.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CASE: &str = "POUNCE_NO_END_CASE";
/// Runs a case in a process of its own: how it ended, and what it said.
#[track_caller]
fn ends(case: &str) {
    let mut c = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_case", "--nocapture", "--test-threads", "1"])
        .env(CASE, case)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let t = Instant::now();
    let status = loop {
        match c.try_wait().unwrap() {
            Some(s) => break Some(s),
            // nothing in here encodes: it may be ended
            None if t.elapsed() > Duration::from_secs(std::env::var("POUNCE_NO_END_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(600)) => {
                let _ = c.kill();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let o = c.wait_with_output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let last: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty() && !l.contains("WRN")).collect();
    let last = last[last.len().saturating_sub(6)..].join("\n");
    match status {
        None => panic!("{case}: no end\n{last}"),
        Some(s) if !s.success() => panic!("{case}: the process ended with {s}\n{last}"),
        _ => {}
    }
}
/// The child's side: nothing unless a case is named.
#[test]
fn a_case() {
    match std::env::var(CASE).as_deref() {
        Err(_) => {}
        Ok("bin_into_itself") => bin_into(0),
        Ok("bin_into_a_child") => bin_into(1),
        Ok("bin_into_a_grandchild") => bin_into(2),
        Ok("bins_read") => deep_bins(Deep::Read),
        Ok("bins_copied") => deep_bins(Deep::Copied),
        Ok("bins_moved") => deep_bins(Deep::Moved),
        Ok("bins_trashed") => deep_bins(Deep::Trashed),
        Ok("bins_removed") => deep_bins(Deep::Removed),
        Ok("timelines") => deep_timelines(),
        Ok("nodes") => deep_nodes(),
        Ok("batches") => deep_batches(),
        Ok("json") => deep_json(),
        Ok("fcpxml") => imports(fcpxml, "deep.fcpxml"),
        Ok("xmeml") => imports(xmeml, "deep.xml"),
        Ok("anchors") => anchors(1, 230),
        Ok("anchors_and_compounds") => anchors(60, 230),
        Ok("folder") => folder_into_itself(),
        Ok("both") => a_bin_and_what_is_in_it(),
        Ok("loops") => looping_links(),
        Ok(x) => panic!("no case {x}"),
    }
}
fn app(p: Project) -> Arc<App> {
    let a = App::new(Engine::new());
    a.engine.doc.reset(p);
    a
}
fn call(a: &App, tool: &str, args: Value) -> Result<Value> {
    a.call(&Ctx::none(), tool, args).map(|o| o.json)
}
/// A copy of a bin into the one `deep` levels inside of it, and the move with the same target: both refused, with the same words, and nothing
/// is changed.
fn bin_into(deep: usize) {
    let a = app(Project { name: "B".into(), ..Default::default() });
    let mut bins = vec![];
    for k in 0..3 {
        let parent = bins.last().copied().unwrap_or(0);
        bins.push(id_of(&call(&a, "media_set", json!({"op": "bin_create", "name": format!("b{k}"), "parent": format!("bin:{parent}")})).unwrap()["bin"]).unwrap());
    }
    let before = a.project();
    let to = format!("bin:{}", bins[deep]);
    let moved = call(&a, "media_set", json!({"op": "bin_set", "bin": format!("bin:{}", bins[0]), "parent": to})).unwrap_err().to_string();
    assert!(moved.contains("a bin cannot be inside itself"), "{moved}");
    let cut = call(&a, "media_set", json!({"op": "bin_move", "ids": [format!("bin:{}", bins[0])], "bin": to})).unwrap_err().to_string();
    assert!(cut.contains("a bin cannot be inside itself"), "{cut}");
    let copied = call(&a, "media_set", json!({"op": "duplicate", "ids": [format!("bin:{}", bins[0])], "bin": to}));
    let e = format!("{:#}", copied.expect_err("a bin was copied into itself"));
    assert!(e.contains("a bin cannot be inside itself"), "the same words as for a move: {e}");
    assert!(*a.project() == *before);
    // beside itself, and into another bin, as ever
    call(&a, "media_set", json!({"op": "duplicate", "ids": [format!("bin:{}", bins[0])]})).unwrap();
    assert_eq!(a.project().bins.len(), 6);
    call(&a, "media_set", json!({"op": "duplicate", "ids": [format!("bin:{}", bins[2])], "bin": format!("bin:{}", bins[0])})).unwrap();
    assert_eq!(a.project().bins.len(), 7);
    call(&a, "media_set", json!({"op": "bin_move", "ids": [format!("bin:{}", bins[2])], "bin": 0})).unwrap();
    assert_eq!(a.project().bins.iter().find(|b| b.id == bins[2]).unwrap().parent, 0);
}
#[test]
fn a_bin_is_not_copied_into_itself() {
    ends("bin_into_itself");
}
#[test]
fn a_bin_is_not_copied_into_a_bin_inside_it() {
    ends("bin_into_a_child");
    ends("bin_into_a_grandchild");
}

// ------------------------------------------------------------------ depth
const DEEP: u64 = 10_000;
enum Deep {
    Read,
    Copied,
    Moved,
    Trashed,
    Removed,
}
/// Ten thousand bins inside each other, a recording in the innermost, as a file.
fn nested_bins() -> Project {
    let mut p = Project { name: "Deep".into(), next_id: 2 * DEEP + 10, ..Default::default() };
    p.bins = (1..=DEEP).map(|i| Bin { id: i, parent: i - 1, name: format!("b{i}"), ..Default::default() }).collect();
    p.media.insert(DEEP + 1, Arc::new(MediaItem { id: DEEP + 1, name: "m".into(), path: "/nowhere/m.mov".into(), bin: DEEP, offline: true, ..Default::default() }));
    p
}
fn deep_bins(what: Deep) {
    let text = pn_model::serialize::project_bytes(&nested_bins(), None).unwrap();
    // opened or refused with a reason
    let p = match pn_model::serialize::project_from_str(&text, None) {
        Ok(p) => p,
        Err(e) => return assert!(!format!("{e:#}").is_empty()),
    };
    assert!(p.media.len() == 1 && p.bins.len() as u64 == DEEP, "what is in it is not lost: {} bins", p.bins.len());
    let a = app(p);
    call(&a, "media_get", json!({})).unwrap();
    call(&a, "project_get", json!({})).unwrap();
    assert!(pn_model::validate::validate(&a.project()).is_empty());
    let (top, end) = ("bin:1", format!("bin:{DEEP}"));
    match what {
        Deep::Read => {}
        Deep::Copied => {
            let o = call(&a, "media_set", json!({"op": "duplicate", "ids": [top]})).unwrap();
            assert_eq!((a.project().bins.len() as u64, a.project().media.len()), (2 * DEEP, 2), "{}", o["bins"]);
            assert!(call(&a, "media_set", json!({"op": "duplicate", "ids": [top], "bin": end})).is_err());
        }
        Deep::Moved => {
            assert!(call(&a, "media_set", json!({"op": "bin_set", "bin": top, "parent": end})).is_err());
            call(&a, "media_set", json!({"op": "bin_set", "bin": end, "parent": 0})).unwrap();
        }
        Deep::Trashed => {
            call(&a, "media_set", json!({"op": "trash", "ids": [top]})).unwrap();
            call(&a, "media_set", json!({"op": "trash_empty"})).unwrap();
            assert!(a.project().media.is_empty());
        }
        Deep::Removed => drop(call(&a, "media_set", json!({"op": "bin_remove", "bin": top})).unwrap()),
    }
    assert!(pn_model::validate::validate(&a.project()).is_empty());
    assert!(a.engine.doc.undo() || matches!(what, Deep::Read));
}
#[test]
fn ten_thousand_bins_inside_each_other() {
    for c in ["bins_read", "bins_copied", "bins_moved", "bins_trashed", "bins_removed"] {
        ends(c);
    }
}
/// A file with ten thousand timelines inside each other: refused with a reason, or opened.
fn deep_timelines() {
    let r = FrameRate::new(25, 1);
    let mut p = Project { name: "Deep".into(), next_id: 10 * DEEP, ..Default::default() };
    for i in 1..=DEEP {
        let c = Clip { id: 2 * DEEP + i, kind: ClipKind::Compound, sequence: if i < DEEP { i + 1 } else { 0 }, dur: r.from_frame(10), ..Default::default() };
        let clips = if i < DEEP { vec![Arc::new(c)] } else { vec![] };
        let t = Track { id: 4 * DEEP + i, clips, ..Default::default() };
        p.sequences.insert(i, Arc::new(Sequence { id: i, name: format!("s{i}"), rate: r, width: 64, height: 64, video: vec![Arc::new(t)], ..Default::default() }));
    }
    p.active_sequence = 1;
    let text = pn_model::serialize::project_bytes(&p, None).unwrap();
    let read = pn_model::serialize::project_from_str(&text, None);
    println!("{:?}", read.as_ref().map(|p| p.sequences.len()).map_err(|e| e.to_string()));
    if let Ok(p) = read {
        let a = app(p);
        let _ = call(&a, "timeline_get", json!({}));
        let _ = call(&a, "timeline", json!({"op": "duplicate", "timeline": "timeline:1"}));
    }
    // in memory, as an agent's calls can never make it: the rule for placing one in another must end too
    let a = app(p);
    let _ = call(&a, "place", json!({"source": {"kind": "compound", "timeline": "timeline:2"}, "mode": "append"}));
    let _ = call(&a, "timeline", json!({"op": "duplicate", "timeline": "timeline:1"}));
}
#[test]
fn ten_thousand_timelines_inside_each_other() {
    ends("timelines");
}
/// A grade of ten thousand nodes in a row.
fn deep_nodes() {
    let r = FrameRate::new(25, 1);
    let mut p = Project { name: "Deep".into(), next_id: 10 * DEEP, ..Default::default() };
    let nodes: Vec<Node> = (1..=DEEP).map(|i| Node { id: i, inputs: vec![i - 1], ..Default::default() }).collect();
    let g = Grade { output: DEEP, nodes, ..Default::default() };
    let c = Clip { id: 2 * DEEP + 1, kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: r.from_frame(10), grade: Some(Arc::new(g)), ..Default::default() };
    let t = Track { id: 2 * DEEP + 2, clips: vec![Arc::new(c)], ..Default::default() };
    p.sequences.insert(2 * DEEP + 3, Arc::new(Sequence { id: 2 * DEEP + 3, name: "S".into(), rate: r, width: 64, height: 64, video: vec![Arc::new(t)], ..Default::default() }));
    p.active_sequence = 2 * DEEP + 3;
    let text = pn_model::serialize::project_bytes(&p, None).unwrap();
    let read = pn_model::serialize::project_from_str(&text, None);
    let n = |p: &Project| p.sequences.values().next().and_then(|s| s.video[0].clips[0].grade.as_ref().map(|g| g.nodes.len()));
    println!("read: {:?}", read.as_ref().map(n).map_err(|e| e.to_string()));
    // what is refused as a file is tried as it is in memory
    let a = app(read.unwrap_or(p));
    let clip = format!("clip:{}", 2 * DEEP + 1);
    for (tool, args) in [("grade_get", json!({"clip": clip})), ("grade_node", json!({"op": "duplicate", "clip": clip, "nodes": [format!("node:{DEEP}")]})), ("grade", json!({"op": "copy", "clip": clip}))] {
        println!("{tool}: {:?}", call(&a, tool, args).map(|v| v.to_string().len()).map_err(|e| e.to_string().chars().take(90).collect::<String>()));
    }
    let o = pn_render::RenderOpts::new(64, 64);
    let p = a.project();
    let plan = pn_render::Plan::build(&p, p.active().unwrap(), Time::ZERO, &o);
    let _ = pn_render::render_image(&pn_gpu::gpu().background, &plan, &|_: &pn_render::Need| None);
}
#[test]
fn a_grade_of_ten_thousand_nodes() {
    ends("nodes");
}
/// Calls inside of calls, as deep as the reader of messages lets them through.
fn deep_batches() {
    let a = app(Project { name: "B".into(), ..Default::default() });
    for n in [10usize, 40, 60] {
        // each level is two brackets of depth: 127 is the most that is read
        let text = format!("{}{}{}", "{\"ops\":[{\"tool\":\"batch\",\"args\":".repeat(n), "{\"ops\":[]}", "}]}".repeat(n));
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => println!("batch {n}: {:?}", call(&a, "batch", v).map(|v| v.to_string().len()).map_err(|e| e.to_string().chars().take(120).collect::<String>())),
            Err(e) => println!("{n}: {e}"),
        }
        let text = format!("{}{}{}", "{\"id\":\"command_run\",\"args\":".repeat(n), "{\"id\":\"project_get\",\"args\":{}}", "}".repeat(n));
        match serde_json::from_str::<Value>(&text) {
            Ok(v) => println!("command_run {n}: {:?}", call(&a, "command_run", v).map(|v| v.to_string().len()).map_err(|e| e.to_string().chars().take(120).collect::<String>())),
            Err(e) => println!("{n}: {e}"),
        }
    }
}
#[test]
fn calls_inside_of_calls() {
    ends("batches");
}
/// Project files and clipboards whose text is nested without end.
fn deep_json() {
    for n in [100usize, 10_000, 1_000_000] {
        let deep = format!("{}{}", "[".repeat(n), "]".repeat(n));
        for text in [deep.clone(), format!("{{\"format\":\"pounce\",\"version\":1,\"unknown\":{deep}}}"), format!("{{\"format\":\"pounce\",\"version\":1,\"ui\":{deep}}}")] {
            let r = pn_model::serialize::project_from_str(&text, None).map(|p| pn_model::serialize::project_bytes(&p, None).map(|t| t.len()).unwrap_or(0));
            println!("json {n}: {:?}", r.map_err(|e| e.to_string().chars().take(100).collect::<String>()));
        }
    }
}
#[test]
fn text_that_is_nested_without_end() {
    ends("json");
}

// ------------------------------------------------------------------ what is read from elsewhere, and copied on disk
fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pn-no-end-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn import(name: &str, text: String) -> (Arc<App>, Result<Value>) {
    let d = scratch("import");
    let f = d.join(name);
    std::fs::write(&f, text).unwrap();
    let a = app(Project { name: "I".into(), ..Default::default() });
    let r = call(&a, "interchange", json!({"op": "import", "path": f}));
    let _ = std::fs::remove_dir_all(&d);
    println!("{name}: {:?}, {} timelines", r.as_ref().map(|v| v.to_string().len()).map_err(|e| format!("{e:#}").chars().take(160).collect::<String>()), a.project().sequences.len());
    (a, r)
}
/// Compound clips that refer to each other, ten thousand in a row: no element lies in another, so the reader of the text counts no depth. The last
/// refers to the first when `round`.
fn fcpxml(n: usize, round: bool) -> String {
    let one = |i: usize| {
        let inner = match i < n {
            true => format!("<ref-clip ref=\"m{}\" offset=\"0s\" duration=\"1s\" name=\"x\"/>", i + 1),
            false if round => "<ref-clip ref=\"m1\" offset=\"0s\" duration=\"1s\" name=\"x\"/>".into(),
            false => "<title offset=\"0s\" duration=\"1s\" name=\"t\"/>".into(),
        };
        format!("<media id=\"m{i}\" name=\"c{i}\"><sequence format=\"f\" duration=\"1s\"><spine>{inner}</spine></sequence></media>")
    };
    let all: String = (1..=n).map(one).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE fcpxml><fcpxml version=\"1.10\"><resources><format id=\"f\" frameDuration=\"1/25s\" width=\"64\" height=\"64\"/>{all}</resources><library><event name=\"E\"><project name=\"P\"><sequence format=\"f\" duration=\"1s\"><spine><ref-clip ref=\"m1\" offset=\"0s\" duration=\"1s\" name=\"x\"/></spine></sequence></project></event></library></fcpxml>")
}
fn xmeml(n: usize, round: bool) -> String {
    let rate = "<rate><timebase>25</timebase><ntsc>FALSE</ntsc></rate>";
    let one = |i: usize| {
        let to = if i < n { Some(i + 1) } else { round.then_some(1) };
        let item = to.map_or(String::new(), |t| format!("<clipitem id=\"c{i}\"><name>x</name><duration>25</duration>{rate}<start>0</start><end>25</end><in>0</in><out>25</out><sequence id=\"s{t}\"/></clipitem>"));
        format!("<sequence id=\"s{i}\"><name>s{i}</name><duration>25</duration>{rate}<media><video><format><samplecharacteristics><width>64</width><height>64</height></samplecharacteristics></format><track>{item}</track></video></media></sequence>")
    };
    let all: String = (1..=n).map(one).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE xmeml><xmeml version=\"5\">\n<project><name>P</name><children>{all}</children></project></xmeml>")
}
/// How many timelines lie in each other: what a case is worth is in what was read, not in what was written.
fn depth(p: &Project) -> usize {
    let inside = |id: Id| p.seq(id).into_iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.sequence).collect::<Vec<_>>();
    let mut of: Vec<Id> = p.sequences.keys().copied().collect();
    (0..).take_while(|_| {
        of = of.iter().flat_map(|id| inside(*id)).collect();
        of.sort();
        of.dedup();
        !of.is_empty()
    }).count()
}
fn imports(f: fn(usize, bool) -> String, name: &str) {
    for (n, round) in [(3, false), (3, true), (60, false), (100, false), (1000, true), (DEEP as usize, false), (DEEP as usize, true)] {
        let (a, r) = import(name, f(n, round));
        let p = a.project();
        println!("{n} {round}: {} deep", depth(&p));
        assert!(pn_model::validate::validate(&p).is_empty(), "{n} {round}");
        match r {
            // a circle is opened somewhere; the rest is as deep as it was
            Ok(_) => assert!(n <= 64 && depth(&p) >= n - 1, "{n}: {} deep", depth(&p)),
            Err(e) => {
                let e = format!("{e:#}");
                assert!(n > 64 && e.contains("at most 64 can be opened"), "{n} {round}: {e}");
                assert!(p.sequences.is_empty() && p.media.is_empty(), "refused, and nothing of it is there");
            }
        }
        // what was read can be saved and opened again
        let text = pn_model::serialize::project_bytes(&p, None).unwrap();
        pn_model::serialize::project_from_str(&text, None).unwrap_or_else(|e| panic!("{n} {round}: imported, but it cannot be opened again: {e:#}"));
    }
}
/// Clips anchored to clips anchored to clips, `deep` of them, in each of `n` compound clips: both ways to lie inside each other at once.
fn anchored(n: usize, deep: usize) -> String {
    let one = |i: usize| {
        let next = if i < n { format!("<ref-clip ref=\"m{}\" lane=\"1\" offset=\"0s\" duration=\"1s\" name=\"x\"/>", i + 1) } else { String::new() };
        let inner = "<title lane=\"1\" offset=\"0s\" duration=\"1s\" name=\"t\">".repeat(deep);
        format!("<media id=\"m{i}\" name=\"c{i}\"><sequence format=\"f\" duration=\"1s\"><spine><title offset=\"0s\" duration=\"1s\" name=\"t\">{inner}{next}{}</title></spine></sequence></media>", "</title>".repeat(deep))
    };
    let all: String = (1..=n).map(one).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE fcpxml><fcpxml version=\"1.10\"><resources><format id=\"f\" frameDuration=\"1/25s\" width=\"64\" height=\"64\"/>{all}</resources><library><event name=\"E\"><project name=\"P\"><sequence format=\"f\" duration=\"1s\"><spine><ref-clip ref=\"m1\" offset=\"0s\" duration=\"1s\" name=\"x\"/></spine></sequence></project></event></library></fcpxml>")
}
fn anchors(n: usize, deep: usize) {
    let (a, r) = import("anchored.fcpxml", anchored(n, deep));
    r.unwrap();
    let p = a.project();
    let clips: usize = p.sequences.values().map(|s| s.tracks().map(|t| t.clips.len()).sum::<usize>()).sum();
    println!("{n} {deep}: {} deep, {clips} clips", depth(&p));
    assert!(depth(&p) == n && clips >= n * 32, "{} deep, {clips} clips", depth(&p));
    assert!(pn_model::validate::validate(&p).is_empty());
}
#[test]
fn compound_clips_that_refer_to_each_other() {
    ends("fcpxml");
}
#[test]
fn sequences_that_refer_to_each_other() {
    ends("xmeml");
}
/// A folder copied into a folder inside it: what was there before is copied, once.
fn folder_into_itself() {
    let d = scratch("folder");
    std::fs::create_dir_all(d.join("card/a/b")).unwrap();
    for f in ["card/one.wav", "card/a/two.wav", "card/a/b/three.wav"] {
        std::fs::write(d.join(f), vec![7u8; 1000]).unwrap();
    }
    let count = |p: &std::path::Path| {
        fn go(p: &std::path::Path) -> usize {
            std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { go(&e.path()) } else { 1 }).sum()
        }
        go(p)
    };
    let a = app(Project { name: "F".into(), ..Default::default() });
    for to in ["card/a/b/copy", "card", "card/a"] {
        let before = count(&d);
        let r = call(&a, "media_ingest", json!({"paths": [d.join("card")], "to": d.join(to), "name": "c", "import": false}));
        println!("into {to}: {:?}, {before} files before, {} after", r.as_ref().map(|v| v["copied"].clone()).map_err(|e| format!("{e:#}")), count(&d));
        assert!(count(&d) <= 2 * before + 8, "it copied what it wrote: {before} files became {}", count(&d));
    }
    let _ = std::fs::remove_dir_all(&d);
}
#[test]
fn a_folder_is_copied_into_one_inside_it() {
    ends("folder");
}
#[test]
fn clips_that_are_anchored_to_each_other() {
    ends("anchors");
    ends("anchors_and_compounds");
}
/// A bin and one that lies in it, both copied at once and beside themselves: the second one is made of what was there before the first.
fn a_bin_and_what_is_in_it() {
    let mut p = Project { name: "B".into(), next_id: 10, ..Default::default() };
    p.bins = vec![Bin { id: 1, name: "a".into(), ..Default::default() }, Bin { id: 2, parent: 1, name: "b".into(), ..Default::default() }];
    let a = app(p);
    call(&a, "media_set", json!({"op": "duplicate", "ids": ["bin:2", "bin:1"]})).unwrap();
    // a, b, b's second in a, and a's second with a second b
    let p = a.project();
    let inside = |id: Id| p.bins.iter().filter(|b| b.parent == id).count();
    let second = p.bins.iter().find(|b| b.parent == 0 && b.id != 1).unwrap().id;
    assert_eq!((p.bins.len(), inside(1), inside(second)), (5, 2, 1), "{:?}", p.bins);
}
#[test]
fn a_bin_and_what_is_in_it_are_copied_once() {
    ends("both");
}
/// LUTs that were removed lie in a folder where two links lead back to it: every path has two ways on, without an end.
fn looping_links() {
    let _home = pn_base::Home::new();
    let d = pn_base::support_dir().join("LUTs/.Removed");
    std::fs::create_dir_all(d.join("mine")).unwrap();
    std::fs::write(d.join("mine/warm.cube"), "x").unwrap();
    std::fs::write(d.join("cold.cube"), "x").unwrap();
    for l in ["one", "two"] {
        std::os::unix::fs::symlink(&d, d.join(l)).unwrap();
    }
    let elsewhere = scratch("loops").join("far.cube");
    std::fs::write(&elsewhere, "x").unwrap();
    std::os::unix::fs::symlink(&elsewhere, d.join("far.cube")).unwrap();
    let a = app(Project { name: "L".into(), ..Default::default() });
    let o = call(&a, "lut", json!({"op": "restore"})).unwrap();
    assert_eq!(o["restored"].as_array().unwrap().len(), 3, "{o}");
    let back = pn_base::support_dir().join("LUTs");
    for f in ["mine/warm.cube", "cold.cube", "far.cube"] {
        assert!(back.join(f).is_file(), "{f}: {o}");
    }
    assert!(elsewhere.is_file(), "what a link leads to stays where it is");
    let _ = std::fs::remove_dir_all(elsewhere.parent().unwrap());
}
#[test]
fn links_that_lead_back_are_not_followed() {
    ends("loops");
}
