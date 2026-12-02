//! media-watch-folder: what is written into a folder in pieces is imported once, and only when it is whole; what was there before is left; another project has none of it.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::watched::{poll, run};
use pn_model::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-watched-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn png(v: f32) -> Vec<u8> {
    // (large enough to be written in pieces)
    let px = (0..64 * 64).map(|i| [v, (i % 64) as f32 / 64.0, (i * 7919 % 255) as f32 / 255.0, 1.0]).collect();
    pn_media::encode_image(&pn_media::Image { w: 64, h: 64, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
fn names(e: &Engine) -> Vec<String> {
    let mut v: Vec<String> = e.doc.snapshot().media.values().map(|m| m.name.clone()).collect();
    v.sort();
    v
}
#[test]
fn a_file_that_comes_in_pieces_is_imported_once_when_it_is_whole() {
    let d = dir("pieces");
    std::fs::write(d.join("old.png"), png(0.1)).unwrap();
    let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }));
    e.watched.begin(e.doc.opened(), &d, 0);
    let rest = Duration::from_secs(2);
    let t0 = Instant::now();
    let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), rest).len();
    assert_eq!(at(0.0), 0);
    // in four pieces, a second apart, then nothing more
    let whole = png(0.5);
    let f = d.join("new.png");
    for k in 1..=4 {
        std::fs::write(&f, &whole[..whole.len() * k / 4]).unwrap();
        assert_eq!((at(k as f64), at(k as f64 + 0.9)), (0, 0), "piece {k}");
    }
    assert!(names(&e).is_empty());
    assert_eq!(at(5.9), 0, "not yet so long as it is");
    assert_eq!(at(6.1), 1, "whole");
    assert_eq!(names(&e), ["new.png"], "what was there before is left");
    let step = e.doc.history().last().map(|s| s.label.clone()).unwrap_or_default();
    assert!(step.starts_with("Watch folder"), "{step}");
    // once, whatever happens to it
    assert_eq!((at(20.0), at(40.0)), (0, 0));
    std::fs::write(&f, png(0.6)).unwrap();
    assert_eq!((at(50.0), at(60.0)), (0, 0));
    // a writer that stopped half way: what cannot be read is waited for, and comes when it is whole
    let g = d.join("late.png");
    std::fs::write(&g, &whole[..40]).unwrap();
    assert_eq!((at(70.0), at(80.0), at(90.0)), (0, 0, 0));
    std::fs::write(&g, &whole).unwrap();
    assert_eq!((at(100.0), at(101.0)), (0, 0));
    assert_eq!((at(103.0), at(110.0)), (1, 0));
    assert_eq!(names(&e), ["late.png", "new.png"]);
    // what is no recording and no picture is nothing; in a folder in it, it is
    std::fs::write(d.join("notes.txt"), b"x").unwrap();
    std::fs::create_dir_all(d.join("day 2")).unwrap();
    std::fs::write(d.join("day 2/c.png"), &whole).unwrap();
    assert_eq!((at(120.0), at(123.0)), (0, 1));
    // watched no more; nor for another project
    assert_eq!((e.watched.end(Some(&d)), e.watched.folders().len()), (1, 0));
    std::fs::write(d.join("after.png"), &whole).unwrap();
    assert_eq!((at(130.0), at(140.0)), (0, 0));
    e.watched.begin(e.doc.opened(), &d, 0);
    std::fs::write(d.join("other.png"), &whole).unwrap();
    assert_eq!(at(150.0), 0);
    e.doc.reset(Project { uuid: new_uuid(), next_id: 10, ..Default::default() });
    assert_eq!((at(160.0), names(&e).len(), e.watched.folders().len()), (0, 0, 0));
    let _ = std::fs::remove_dir_all(&d);
}
/// By itself, in the background, with the clock of the machine.
#[test]
fn it_looks_by_itself() {
    let d = dir("itself");
    let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }));
    e.watched.begin(e.doc.opened(), &d, 0);
    run(&e);
    std::fs::write(d.join("a.png"), png(0.3)).unwrap();
    let t = Instant::now();
    while names(&e).is_empty() && t.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(names(&e), ["a.png"]);
    assert!(t.elapsed() >= Duration::from_secs(2), "{:?}", t.elapsed());
    e.watched.end(None);
    let _ = std::fs::remove_dir_all(&d);
}
/// A film that another program still has open for writing is not whole, however long it stood still; one that is only read is.
#[test]
fn what_another_program_writes_into_is_waited_for() {
    let d = dir("held");
    let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }));
    e.watched.begin(e.doc.opened(), &d, 0);
    let rest = Duration::from_secs(2);
    let t0 = Instant::now();
    let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), rest).len();
    let held = |name: &str, how: &str| {
        let f = d.join(name);
        std::fs::write(&f, png(0.5)).unwrap();
        // (it says when it has the file, and keeps it until its input ends)
        let mut c = std::process::Command::new("/bin/sh").args(["-c", &format!("exec 3{how}\"$0\"; echo open; read x"), &f.to_string_lossy()]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut one = [0u8; 4];
        std::io::Read::read_exact(c.stdout.as_mut().unwrap(), &mut one).unwrap();
        c
    };
    let (mut w, mut r) = (held("written.png", ">>"), held("read.png", "<"));
    assert_eq!((at(1.0), at(4.0), at(9.0)), (0, 1, 0));
    assert_eq!(names(&e), ["read.png"]);
    drop(w.stdin.take());
    w.wait().unwrap();
    assert_eq!(at(10.0), 1);
    assert_eq!(names(&e), ["read.png", "written.png"]);
    drop(r.stdin.take());
    r.wait().unwrap();
    let _ = std::fs::remove_dir_all(&d);
}
