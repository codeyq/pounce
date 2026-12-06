//! A long day on a long film, beside the faults (b_faults): an agent writes over a file where thousands of projects are known, and an edit of a large film after an undo.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{Ctx, others};
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

const AGENT: &str = "agent:t";
fn saved(k: &Kit, to: &Path) -> Result<Value> {
    k.run_as(&Ctx { actor: AGENT, ..Ctx::none() }, "frame_save", json!({"op": "frame", "at": "0f", "path": to, "overwrite": true}))
}
/// So many projects that Pounce has opened on this Mac, each with media of its own.
fn known(k: &Kit, n: usize) -> Vec<PathBuf> {
    let (dir, home) = (k.dir.join("others"), support_dir().join("Projects"));
    std::fs::create_dir_all(&dir).unwrap();
    (0..n)
        .map(|i| {
            let mut p = Project { name: format!("P{i}"), ..Default::default() };
            p.add_sequence(Sequence::default());
            p.add_media(MediaItem { name: "a".into(), path: format!("/nowhere/{i}/a.mov"), ..Default::default() });
            let f = dir.join(format!("{i}/p{i}.pounce"));
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            Document::new(p).save(Some(&f)).unwrap();
            let at = home.join(format!("test-{i}"));
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("path"), f.to_string_lossy().as_bytes()).unwrap();
            f
        })
        .collect()
}
/// What others name is read once from each project and followed: the second write asks no project anything, one that was changed is read again, and a file that it names
/// now is not replaced.
#[test]
fn other_projects_are_read_once_and_followed() {
    let _home = Home::new();
    let Some(k) = film("long-others") else { return };
    k.app.allow("replace,place").unwrap();
    let all = known(&k, 150);
    let out = k.dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let f = out.join("still.png");
    std::fs::write(&f, "somebody's").unwrap();
    let before = others::READ.load(Relaxed);
    saved(&k, &f).unwrap();
    let first = others::READ.load(Relaxed) - before;
    assert!(first >= 150, "{first}");
    // (what this session has made is its own: another file, that somebody else left there)
    for n in 0..4 {
        let g = out.join(format!("{n}.png"));
        std::fs::write(&g, "somebody's").unwrap();
        let before = others::READ.load(Relaxed);
        saved(&k, &g).unwrap();
        assert_eq!(others::READ.load(Relaxed) - before, 0, "no project is read again");
    }
    // one of them names a file from now on
    let g = out.join("theirs.png");
    std::fs::write(&g, "a picture of the other film").unwrap();
    let mut p = serialize::load_project(&all[120]).unwrap();
    p.add_media(MediaItem { name: "theirs".into(), path: g.to_string_lossy().as_ref().into(), ..Default::default() });
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&all[120], serialize::project_bytes(&p, None).unwrap()).unwrap();
    let e = format!("{:#}", saved(&k, &g).unwrap_err());
    assert!(e.contains("another project, 'P120'"), "{e}");
    assert_eq!(std::fs::read(&g).unwrap(), b"a picture of the other film");
    // a hard link to it is the same file under a name that no project knows
    let h = k.dir.join("linked.png");
    std::fs::hard_link(&g, &h).unwrap();
    let e = format!("{:#}", saved(&k, &h).unwrap_err());
    assert!(e.contains("another project, 'P120'"), "{e}");
    std::fs::remove_dir_all(&k.dir).unwrap();
}
/// One write of an agent in a home with 1,000 projects: the first, and the next ones.
#[test]
#[ignore = "measures; by hand, the load beside the numbers"]
fn a_write_among_a_thousand_projects() {
    let _home = Home::new();
    let Some(k) = film("long-thousand") else { return };
    k.app.allow("replace,place").unwrap();
    known(&k, 1000);
    let out = k.dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    for n in 0..5 {
        let f = out.join(format!("{n}.png"));
        std::fs::write(&f, "x").unwrap();
        let t = Instant::now();
        saved(&k, &f).unwrap();
        println!("write {n}: {:.1} ms, {} projects read in all", t.elapsed().as_secs_f64() * 1e3, others::READ.load(Relaxed));
    }
    std::fs::remove_dir_all(&k.dir).unwrap();
}
/// The first edit of a command after an undo, and the edits before and behind it, in a film of 10,000 clips.
#[test]
#[ignore = "measures; by hand, the load beside the numbers"]
fn an_edit_after_an_undo_of_a_large_film() {
    let k = empty("long-undo");
    let (mut p, r) = (Project::default(), FrameRate::new(25, 1));
    for i in 0..5_000 {
        p.add_media(MediaItem { name: format!("C{i}"), path: format!("/no/such/disk/C{i}.MP4"), offline: true, ..Default::default() });
    }
    for t in 0..100 {
        let clips = (0..100).map(|i| std::sync::Arc::new(Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: r.from_frame(50 * i), dur: r.from_frame(50), ..Default::default() })).collect();
        let track = Track { id: p.new_id(), clips, ..Default::default() };
        p.add_sequence(Sequence { name: format!("Reel {t}"), rate: r, width: 1920, height: 1080, video: vec![std::sync::Arc::new(track)], ..Default::default() });
    }
    k.app.engine.doc.reset(p);
    let mark = |at: i64| {
        let t = Instant::now();
        k.ok("marker", json!({"op": "add", "at": format!("{at}f"), "name": "m"}));
        t.elapsed().as_secs_f64() * 1e3
    };
    (0..5).for_each(|i| _ = mark(i));
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let plain: Vec<f64> = (10..30).map(mark).collect();
    let undone: Vec<f64> = (30..50)
        .map(|i| {
            k.ok("history", json!({"op": "undo"}));
            mark(i)
        })
        .collect();
    let clip = k.p().active().unwrap().video[0].clips[40].id;
    let changed: Vec<f64> = (0..30)
        .map(|i| {
            let t = Instant::now();
            k.ok("param_set", json!({"target": format!("clip:{clip}"), "values": {"opacity": i}}));
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    println!("a marker: {:.2} ms; the first edit after an undo: {:.2} ms; a parameter of a clip: {:.2} ms, at most {:.2} ms", mean(&plain), mean(&undone), mean(&changed), changed.iter().copied().fold(0.0, f64::max));
}
