//! media-watch-folder (b-mend21): how long a folder waits is its own; what came before it was whole is marked and taken up again whole, in a step that undo
//! takes back; a file that says it is whole rests 2 s and not less; pictures that a program writes one by one, slower than the folder waits, are one sequence.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::watched::{REST, poll};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-mend21-watch").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn engine() -> Arc<Engine> {
    Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 10, ..Default::default() }))
}
fn made(d: &Path, name: &str, args: &[&str]) -> Option<Vec<u8>> {
    let f = d.join(name);
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).args(["-threads", "4"]).arg(&f).status().is_ok_and(|s| s.success());
    if !ok {
        skips::missing("ffmpeg");
        return None;
    }
    std::fs::read(&f).ok()
}
fn items(e: &Engine) -> Vec<(String, f64, Option<Grew>)> {
    let mut v: Vec<(String, f64, Option<Grew>)> = e.doc.snapshot().media.values().map(|m| (m.name.clone(), m.info.duration.secs(), m.grew)).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}
fn steps(e: &Engine) -> usize {
    e.doc.history().iter().filter(|h| h.label.starts_with("Watch folder")).count()
}
/// A transport stream that pauses longer than the folder waits: the part comes, and when the rest is there the same item is taken up again whole, marked, in a step
/// of its own that undo takes back. With a wait longer than the pause: nothing early, one item, one step, no mark.
#[test]
fn what_pauses_longer_than_the_wait_grows_and_says_so() {
    let src = dir("src");
    let Some(data) = made(&src, "a.ts", &["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=100", "-c:v", "libx264", "-g", "25", "-f", "mpegts"]) else { return };
    let half = data.len() / 188 / 2 * 188;
    for wait in [None, Some(12.0)] {
        let d = dir(&format!("grows-{wait:?}"));
        let e = engine();
        e.watched.begin(e.doc.opened(), &d, 0);
        if let Some(w) = wait {
            assert!(e.watched.wait(&d, Some(Duration::from_secs_f64(w))));
        }
        assert_eq!(e.watched.folders()[0].wait, wait.map(Duration::from_secs_f64));
        let t0 = Instant::now();
        let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), REST).len();
        let f = d.join("a.ts");
        std::fs::write(&f, &data[..half]).unwrap();
        // (it pauses 8 s: longer than the 5 s of what is made of pieces, shorter than 12)
        let early: usize = (0..16).map(|k| at(k as f64 * 0.5)).sum();
        std::fs::write(&f, &data).unwrap();
        let late: usize = (16..80).map(|k| at(k as f64 * 0.5)).sum();
        let pool = items(&e);
        eprintln!("wait {wait:?}: early {early}, late {late}, {pool:?}, {} steps", steps(&e));
        assert_eq!(pool.len(), 1, "{wait:?}");
        assert!((pool[0].1 - 4.0).abs() < 0.1, "whole: {pool:?}");
        match wait {
            None => {
                assert_eq!((early, late, steps(&e)), (1, 0, 2));
                let g = pool[0].2.expect("marked");
                assert!(g.was.secs() < 3.0 && g.was.secs() > 0.5, "{g:?}");
                assert!((g.wait.secs() - 5.0).abs() < 0.01, "the folder waited 5 s: {g:?}");
                // undo takes back what was taken up: the part as it came, unmarked
                assert!(e.doc.undo());
                let back = items(&e);
                assert!(back[0].1 < 3.0 && back[0].2.is_none(), "{back:?}");
            }
            Some(_) => {
                assert_eq!((early, late, steps(&e)), (0, 1, 1));
                assert!(pool[0].2.is_none());
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
/// A file that says how long it is and is there to its end rests 2 s: not one, not three.
#[test]
fn what_says_it_is_whole_rests_two_seconds() {
    let d = dir("two");
    let e = engine();
    e.watched.begin(e.doc.opened(), &d, 0);
    let t0 = Instant::now();
    let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), REST).len();
    let n = 48_000u32 * 2;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data");
    b.extend(n.to_le_bytes());
    b.extend((0..n).map(|k| (k * 37 % 251) as u8 | 1));
    std::fs::write(d.join("a.wav"), &b).unwrap();
    let v: Vec<usize> = [0.0, 0.5, 1.0, 1.5, 1.9].iter().map(|s| at(*s)).collect();
    assert_eq!(v, [0; 5], "before 2 s");
    assert_eq!(at(2.0), 1, "at 2 s");
    // and a folder that waits longer holds it so long
    e.watched.wait(&d, Some(Duration::from_secs(7)));
    std::fs::write(d.join("b.wav"), &b).unwrap();
    assert_eq!((at(10.0), at(12.0), at(16.9), at(17.0)), (0, 0, 0, 1));
    let _ = std::fs::remove_dir_all(&d);
}
/// A program that writes a picture every 5 s, longer than the folder waits: the first comes as a picture and becomes the sequence when the second comes; each
/// one after makes it longer. One item at the end, of all of them, marked; a sequence that is still written says so.
#[test]
fn pictures_slower_than_the_wait_become_one_sequence() {
    let src = dir("slow-src");
    let pat = src.join("r_%04d.png");
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=24,trim=end_frame=6", "-start_number", "1"]).arg(&pat).status().is_ok_and(|s| s.success());
    if !ok {
        skips::missing("ffmpeg");
        return;
    }
    let d = dir("slow");
    let e = engine();
    e.watched.begin(e.doc.opened(), &d, 0);
    let t0 = Instant::now();
    let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), REST).len();
    let mut s = 0.0;
    let mut said = vec![];
    for k in 1..=6 {
        let name = format!("r_{k:04}.png");
        std::fs::copy(src.join(&name), d.join(&name)).unwrap();
        for _ in 0..10 {
            at(s);
            s += 0.5;
        }
        let p = e.doc.snapshot();
        said.push(p.media.values().map(|m| m.info.video.first().map_or(0, |v| v.frames)).collect::<Vec<_>>());
    }
    let p = e.doc.snapshot();
    let what: Vec<(String, i64, bool)> = p.media.values().map(|m| (m.name.clone(), m.info.video.first().map_or(0, |v| v.frames), m.grew.is_some())).collect();
    eprintln!("{said:?} {what:?}");
    assert_eq!(what, [("r_0001-0006.png".to_string(), 6, true)]);
    assert!(matches!(p.media.values().next().unwrap().pictures(), Pictures::Run { first: 1, frames: 6, .. }));
    assert_eq!(said, [vec![1], vec![2], vec![3], vec![4], vec![5], vec![6]]);
    // pictures that come faster than the folder waits are held while the sequence is written
    let n = format!("r_{:04}.png", 7);
    std::fs::copy(src.join("r_0001.png"), d.join(&n)).unwrap();
    std::fs::write(d.join("r_0008.png"), b"").unwrap();
    assert_eq!((at(s), at(s + 3.0)), (0, 0));
    let why: Vec<&str> = e.watched.waiting(&d).iter().map(|w| w.1.id()).collect();
    assert_eq!(why, ["sequence", "rests"]);
    let _ = std::fs::remove_dir_all(&d);
}
/// What a camera says it took is a photograph, also when photographs come one by one with numbers: each comes as it is whole.
#[test]
fn photographs_of_a_camera_stay_photographs() {
    let src = dir("camera-src");
    let Some(plain) = made(&src, "x.jpg", &["-f", "lavfi", "-i", "testsrc2=size=320x240", "-frames:v", "1", "-update", "1", "-q:v", "3"]) else { return };
    // an APP1 of Exif with Make and Model (TIFF 6.0, IFD0 tags 0x010f and 0x0110, ASCII), right behind the start of the picture
    let (make, model) = (b"NIKON CORPORATION\0", b"NIKON Z f\0");
    let mut tiff = b"II\x2a\x00\x08\x00\x00\x00\x02\x00".to_vec();
    let at = 8 + 2 + 24 + 4;
    for (tag, len, off) in [(0x010fu16, make.len(), at), (0x0110, model.len(), at + make.len())] {
        tiff.extend(tag.to_le_bytes());
        tiff.extend(2u16.to_le_bytes());
        tiff.extend((len as u32).to_le_bytes());
        tiff.extend((off as u32).to_le_bytes());
    }
    tiff.extend(0u32.to_le_bytes());
    tiff.extend(make);
    tiff.extend(model);
    let mut app = b"Exif\0\0".to_vec();
    app.extend(tiff);
    let mut jpg = plain[..2].to_vec();
    jpg.extend([0xff, 0xe1]);
    jpg.extend(((app.len() + 2) as u16).to_be_bytes());
    jpg.extend(app);
    jpg.extend(&plain[2..]);
    std::fs::write(src.join("probe.jpg"), &jpg).unwrap();
    assert!(pn_media::recorded_by(&src.join("probe.jpg")).is_some_and(|c| c.contains("Z f")), "{:?}", pn_media::recorded_by(&src.join("probe.jpg")));
    let d = dir("camera");
    let e = engine();
    e.watched.begin(e.doc.opened(), &d, 0);
    let t0 = Instant::now();
    let at = |s: f64| poll(&e, t0 + Duration::from_secs_f64(s), REST).len();
    let mut s = 0.0;
    let mut came = 0;
    for k in 1..=6 {
        std::fs::write(d.join(format!("DSC_{k:04}.JPG")), &jpg).unwrap();
        for _ in 0..2 {
            came += at(s);
            s += 0.5;
        }
    }
    for _ in 0..20 {
        came += at(s);
        s += 0.5;
    }
    let p = e.doc.snapshot();
    let mut what: Vec<String> = p.media.values().map(|m| m.name.clone()).collect();
    what.sort();
    assert_eq!((came, what.len()), (6, 6), "{what:?}");
    assert!(p.media.values().all(|m| !matches!(m.pictures(), Pictures::Run { .. }) && m.grew.is_none()));
    let _ = std::fs::remove_dir_all(&d);
}
