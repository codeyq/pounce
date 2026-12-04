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
    // (b-mend22, judge19 fault 6: another picture written in its place is another recording, and comes as one; the same again brings nothing)
    std::fs::write(&f, png(0.6)).unwrap();
    assert_eq!(at(50.0) + at(60.0), 1, "another picture in its place");
    std::fs::write(&f, png(0.6)).unwrap();
    assert_eq!((at(65.0), at(68.0)), (0, 0), "the same again");
    // a writer that stopped half way: what cannot be read is waited for, and comes when it is whole
    let g = d.join("late.png");
    std::fs::write(&g, &whole[..40]).unwrap();
    assert_eq!((at(70.0), at(80.0), at(90.0)), (0, 0, 0));
    std::fs::write(&g, &whole).unwrap();
    assert_eq!((at(100.0), at(101.0)), (0, 0));
    assert_eq!((at(103.0), at(110.0)), (1, 0));
    assert_eq!(names(&e), ["late.png", "new.png", "new.png"]);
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
fn made(d: &std::path::Path, name: &str, args: &[&str]) -> Option<Vec<u8>> {
    let f = d.join(name);
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).args(["-threads", "4"]).arg(&f).status().is_ok_and(|s| s.success());
    if !ok {
        skips::missing("ffmpeg")
    }
    let b = ok.then(|| std::fs::read(&f).unwrap());
    let _ = std::fs::remove_file(f);
    b
}
/// So much of a WAVE file of sound, and noughts for the rest.
fn wav(secs: f64, heard: f64) -> Vec<u8> {
    let n = (secs * 96_000.0) as u32 / 2 * 2;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data");
    b.extend(n.to_le_bytes());
    let loud = (heard * 96_000.0) as u32 / 2 * 2;
    b.extend((0..n).map(|k| if k < loud { (k * 37 % 251) as u8 | 1 } else { 0 }));
    b
}
/// What does not say how long it is is waited for longer, and where a pause is longer than that the rest of it comes to what is there: one item, all of it, one step.
#[test]
fn what_says_nothing_of_its_end_gets_its_rest() {
    let src = dir("rest-src");
    let mut files = vec![];
    for (name, args) in [("a.ts", ["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=100", "-c:v", "libx264", "-g", "25"]), ("a.aac", ["-f", "lavfi", "-i", "anoisesrc=d=4:r=48000", "-c:a", "aac", "-b:a", "128k"]), ("a.mpg", ["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=100", "-c:v", "mpeg2video", "-f", "vob"])] {
        files.extend(made(&src, name, &args).map(|d| (name, d)))
    }
    for (name, data) in files {
        let d = dir(&format!("rest-{name}"));
        let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }));
        e.watched.begin(e.doc.opened(), &d, 0);
        let t0 = Instant::now();
        let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), Duration::from_secs(2)).len();
        let f = d.join(name);
        // (a half that ends where a packet or a frame does)
        let half = if name == "a.mpg" { data.len() / 2 } else if name == "a.ts" { data.len() / 188 / 2 * 188 } else {
            let (mut at, mut half) = (0, 0);
            while at + 7 <= data.len() / 2 {
                half = at;
                at += (data[at + 3] as usize & 3) << 11 | (data[at + 4] as usize) << 3 | data[at + 5] as usize >> 5;
            }
            half
        };
        std::fs::write(&f, &data[..half]).unwrap();
        // (what is made of pieces rests less than what is not)
        let rest = if name == "a.mpg" { 30.0 } else { 5.0 };
        assert_eq!((at(0.0), at(rest - 1.0)), (0, 0), "{name}");
        assert_eq!(e.watched.waiting(&d).iter().map(|w| w.1.id()).collect::<Vec<_>>(), ["no_end"], "{name}");
        assert_eq!(at(rest + 1.0), 1, "{name}");
        assert!(e.watched.waiting(&d).is_empty());
        let long = |e: &Engine| e.doc.snapshot().media.values().map(|m| m.info.duration.secs()).collect::<Vec<_>>();
        let first = long(&e)[0];
        // some of the rest, then all of it: nothing new, the same item
        std::fs::write(&f, &data[..half + (data.len() - half) / 2]).unwrap();
        assert_eq!((at(40.0), at(45.0)), (0, 0));
        std::fs::write(&f, &data).unwrap();
        assert_eq!((at(46.0), at(60.0), at(77.0), at(120.0)), (0, 0, 0, 0), "{name}");
        let now = long(&e);
        assert!(first < 3.2 && now.len() == 1 && (now[0] - 4.0).abs() < 0.2, "{name}: {first} {now:?}");
        assert!(e.doc.snapshot().media.values().all(|m| m.replaced.is_none()));
        let steps: Vec<String> = e.doc.history().iter().map(|s| s.label.clone()).collect();
        assert_eq!(steps.iter().filter(|s| s.starts_with("Watch folder")).count(), 2, "{name}: {steps:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
/// What waits is told, and why; what is whole and ends with silence comes a little later.
#[test]
fn what_waits_says_why() {
    let d = dir("why");
    let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }));
    e.watched.begin(e.doc.opened(), &d, 0);
    let t0 = Instant::now();
    let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), Duration::from_secs(2)).len();
    std::fs::write(d.join("short.png"), &png(0.5)[..200]).unwrap();
    std::fs::write(d.join("silent.wav"), wav(4.0, 2.0)).unwrap();
    std::fs::write(d.join("plain.wav"), wav(1.0, 1.0)).unwrap();
    std::fs::write(d.join("none.wav"), b"RIFF\x00\x10\x00\x00WAVEnothing that can be read").unwrap();
    std::fs::write(d.join("no.wav"), [b"RIFF".to_vec(), 60u32.to_le_bytes().to_vec(), b"WAVE".to_vec(), vec![3; 56]].concat()).unwrap();
    let f = d.join("room.wav");
    std::fs::write(&f, &wav(40.0, 40.0)[..100_000]).unwrap();
    std::fs::File::options().write(true).open(&f).unwrap().set_len(wav(40.0, 40.0).len() as u64).unwrap();
    assert_eq!(at(0.0), 0);
    let why = || e.watched.waiting(&d).into_iter().map(|w| format!("{} {}", file_name(&w.0.to_string_lossy()), w.1.id())).collect::<Vec<_>>();
    assert!(why().iter().all(|w| w.ends_with(" rests")) && why().len() == 6, "{:?}", why());
    assert_eq!(at(2.5), 1);
    assert_eq!(names(&e), ["plain.wav"]);
    assert_eq!(why(), ["no.wav unreadable", "none.wav incomplete", "room.wav room", "short.png incomplete", "silent.wav zeros"]);
    assert_eq!((at(9.0), at(10.5)), (0, 1));
    assert_eq!(names(&e), ["plain.wav", "silent.wav"]);
    // what is missing is written: it comes, and waits no more
    std::fs::write(d.join("short.png"), png(0.5)).unwrap();
    std::fs::write(&f, wav(40.0, 40.0)).unwrap();
    assert_eq!((at(20.0), at(23.0)), (0, 2));
    assert_eq!(why(), ["no.wav unreadable", "none.wav incomplete"]);
    // it is taken away: nothing waits for it
    std::fs::remove_file(d.join("no.wav")).unwrap();
    at(24.0);
    assert_eq!(why(), ["none.wav incomplete"]);
    assert!(e.watched.waiting(&d.join("other")).is_empty());
    let _ = std::fs::remove_dir_all(&d);
}
/// A folder that is away for a while (a volume) and there again brings nothing a second time; a recording that was thrown away and is put back is the one that it was,
/// another one under its name is another one, also in a project that still has the first.
#[test]
fn what_was_away_and_is_there_again() {
    let (d, away) = (dir("away"), dir("away-2").join("x"));
    let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }));
    std::fs::write(d.join("old.wav"), wav(1.0, 1.0)).unwrap();
    e.watched.begin(e.doc.opened(), &d, 0);
    let t0 = Instant::now();
    let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), Duration::from_secs(2)).len();
    let (a, b) = (wav(2.0, 2.0), wav(3.0, 2.9));
    std::fs::write(d.join("C0001.wav"), &a).unwrap();
    assert_eq!((at(0.0), at(2.5)), (0, 1));
    std::fs::rename(&d, &away).unwrap();
    assert_eq!((at(5.0), at(8.0)), (0, 0));
    std::fs::rename(&away, &d).unwrap();
    assert_eq!((at(10.0), at(13.0), at(60.0)), (0, 0, 0), "{:?}", names(&e));
    // the same one is put back (with a new number on the disk)
    std::fs::remove_file(d.join("C0001.wav")).unwrap();
    assert_eq!(at(61.0), 0);
    std::fs::write(d.join("C0001.wav"), &a).unwrap();
    assert_eq!((at(62.0), at(65.0), at(80.0)), (0, 0, 0), "{:?}", names(&e));
    // another one: the pool has both, and the first is no longer what lies there
    std::fs::remove_file(d.join("C0001.wav")).unwrap();
    assert_eq!(at(81.0), 0);
    std::fs::write(d.join("C0001.wav"), &b).unwrap();
    assert_eq!((at(82.0), at(85.0), at(100.0)), (0, 1, 0), "{:?}", names(&e));
    let long: Vec<i64> = e.doc.snapshot().media.values().map(|m| (m.imported().duration.secs() * 10.0).round() as i64).collect();
    assert_eq!(long, [20, 30]);
    let _ = std::fs::remove_dir_all(&d);
}
