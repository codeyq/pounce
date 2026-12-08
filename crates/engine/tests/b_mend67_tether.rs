//! photo-tether (faults 4 to 6 and 13 of judge 49a): no photograph is lost, and each has its name. The camera is `Simulated`, with what real ones take their time for; none of this Mac is
//! opened or looked for.
use pn_base::*;
use pn_engine::tether::ptp::{self, Link, Reply};
use pn_engine::tether::simulated::Simulated;
use pn_engine::tether::{Tether, To};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend67-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(10))
    }
}
fn files(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    v.sort();
    v
}
fn mode(d: &Path, m: u32) {
    std::fs::set_permissions(d, std::fs::Permissions::from_mode(m)).unwrap()
}
fn start(link: Box<dyn Link>, d: &Path, name: &str) -> Tether {
    let t = Tether::default();
    t.start(link, To { folder: d.into(), name: name.into() }).unwrap();
    t
}
/// A camera that says nothing of a picture for a while after its button was pressed at the camera itself, refuses everything for a while, and counts what it is asked to send.
#[derive(Default)]
struct Does {
    silent: std::sync::Mutex<Option<Instant>>,
    refuses: AtomicBool,
    sent: AtomicUsize,
}
struct Slow(Simulated, Arc<Does>);
impl Link for Slow {
    fn name(&self) -> String {
        "Slow".into()
    }
    fn ask(&mut self, op: u16, p: &[u32], out: Option<&[u8]>) -> Result<Reply> {
        if self.1.refuses.load(Acquire) {
            return Ok(Reply { code: 0x2002, ..Default::default() });
        }
        if op == ptp::GET_OBJECT && p == [0xFFFF_C001] {
            self.1.sent.fetch_add(1, AcqRel);
        }
        let mut r = self.0.ask(op, p, out)?;
        if op == 0x9209 && self.1.silent.lock().unwrap().is_some_and(|t| Instant::now() < t) {
            let at = r.data.windows(4).position(|w| w == [0x15, 0xD2, 4, 0]).unwrap();
            r.data[at + 6..at + 10].fill(0)
        }
        Ok(r)
    }
    fn events(&mut self) -> Vec<(u16, Vec<u32>)> {
        self.0.events()
    }
}
/// The photographer presses the button of the camera, and somebody at the Mac disconnects it at the same moment. The camera says that it has a picture a second later.
#[test]
fn a_picture_that_was_taken_at_the_camera_comes_before_it_is_let_go() {
    let (c, does, d) = (Simulated::sony(), Arc::new(Does::default()), dir("button"));
    c.0.lock().raw = true;
    let t = start(Box::new(Slow(c.clone(), does.clone())), &d, "");
    *does.silent.lock().unwrap() = Some(Instant::now() + Duration::from_millis(1200));
    c.pressed().unwrap();
    let began = Instant::now();
    assert!(t.end());
    assert_eq!(files(&d), ["DSC00001.jpg", "DSC00001.tif"], "{}", t.error());
    // and nobody waits for nothing
    assert!(began.elapsed() < Duration::from_secs(9), "{:?}", began.elapsed());
    assert!(t.status().is_none() && t.error().is_empty());
}
/// Three pictures that were asked for come at once: none is waited for any more.
#[test]
fn pictures_that_come_together_are_all_counted() {
    let (c, does, d) = (Simulated::sony(), Arc::new(Does::default()), dir("three"));
    let t = start(Box::new(Slow(c.clone(), does.clone())), &d, "");
    *does.silent.lock().unwrap() = Some(Instant::now() + Duration::from_millis(1500));
    for _ in 0..3 {
        t.shoot().unwrap()
    }
    until("all of them", || files(&d).len() == 3);
    until("none is waited for", || t.status().is_some_and(|s| s.waiting == 0));
    assert!(t.end() && t.error().is_empty(), "{}", t.error());
}
/// A camera that refuses for some seconds whatever it is asked (its menu is open) is not let go.
#[test]
fn a_camera_that_refuses_for_a_while_is_kept() {
    let (c, does, d) = (Simulated::sony(), Arc::new(Does::default()), dir("refuses"));
    let t = start(Box::new(Slow(c.clone(), does.clone())), &d, "");
    does.refuses.store(true, Release);
    std::thread::sleep(Duration::from_secs(3));
    assert!(t.status().is_some(), "{}", t.error());
    does.refuses.store(false, Release);
    c.pressed().unwrap();
    until("the picture", || files(&d) == ["DSC00001.jpg"]);
    t.end();
}
/// The folder cannot be written into and the camera is let go: what it gave is in the library of this Mac, is said, and comes into the folder when that is used the next time, also after Pounce was quit.
#[test]
fn what_could_not_be_written_comes_later() {
    let _home = Home::new();
    let (c, d) = (Simulated::sony(), dir("later"));
    let t = start(c.boxed(), &d, "");
    mode(&d, 0o500);
    for _ in 0..2 {
        c.pressed().unwrap()
    }
    until("both are kept", || t.status().is_some_and(|s| s.aside == 2));
    assert!(t.error().contains("DSC00002.jpg could not be written") && t.error().contains("it is kept in"), "{}", t.error());
    t.end();
    drop(t);
    assert!(files(&d).is_empty());
    mode(&d, 0o700);
    // (a camera that has none of them)
    let t = start(Simulated::standard().boxed(), &d, "");
    until("both are there", || files(&d) == ["DSC00001.jpg", "DSC00002.jpg"]);
    pn_media::load_image(&d.join("DSC00002.jpg")).unwrap();
    until("nothing is kept", || t.status().is_some_and(|s| s.aside == 0));
    t.end();
    // each once
    let t = start(Simulated::standard().boxed(), &d, "");
    std::thread::sleep(Duration::from_millis(900));
    t.end();
    assert_eq!(files(&d), ["DSC00001.jpg", "DSC00002.jpg"]);
}
/// No room anywhere: one picture is in memory, and the others stay in the camera until there is.
#[test]
fn where_there_is_no_room_the_camera_keeps_them() {
    let _home = Home::new();
    let (c, does, d) = (Simulated::sony(), Arc::new(Does::default()), dir("room"));
    std::fs::create_dir_all(support_path()).unwrap();
    let library = support_path();
    let t = start(Box::new(Slow(c.clone(), does.clone())), &d, "");
    mode(&d, 0o500);
    mode(&library, 0o500);
    for _ in 0..3 {
        c.pressed().unwrap()
    }
    until("one is kept", || t.status().is_some_and(|s| s.aside == 1));
    std::thread::sleep(Duration::from_millis(1500));
    let sent = does.sent.load(Acquire);
    mode(&library, 0o700);
    mode(&d, 0o700);
    assert_eq!(sent, 1, "{}", t.error());
    until("all of them", || files(&d).len() == 3);
    until("nothing is said any more", || t.error().is_empty());
    t.end();
}
/// Of a picture whose end is missing, and which the camera has let go, what came is kept: beside, not among the photos.
#[test]
fn a_part_is_kept_beside() {
    let _home = Home::new();
    let (c, d) = (Simulated::sony(), dir("part"));
    let t = start(c.boxed(), &d, "");
    c.0.lock().short = true;
    c.pressed().unwrap();
    until("it is said", || t.error().contains("did not come whole") && t.error().contains("what came is kept in"));
    c.0.lock().short = false;
    t.end();
    assert!(files(&d).is_empty());
    let t = start(c.boxed(), &d, "");
    std::thread::sleep(Duration::from_millis(900));
    t.end();
    assert!(files(&d).is_empty(), "{:?}", files(&d));
}
/// Every picture has a number of its own, camera RAW the one of its picture, whatever the camera calls them, and they go on when Pounce was quit meanwhile, also behind a gap.
#[test]
fn numbers_are_of_pictures() {
    let (c, d) = (Simulated::standard(), dir("numbers"));
    (c.0.lock().called, c.0.lock().raw) = (None, true);
    let t = start(c.boxed(), &d, "Anna_{counter:3}_{year}");
    for n in 1..=2 {
        t.shoot().unwrap();
        until("it came", || t.status().is_some_and(|s| s.shots == 2 * n));
    }
    t.end();
    let y = sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64)[..4].to_string();
    let all = |n: &[usize]| n.iter().flat_map(|n| ["jpg", "tif"].map(|e| format!("Anna_{n:03}_{y}.{e}"))).collect::<Vec<_>>();
    assert_eq!(files(&d), all(&[1, 2]));
    // the person throws one away, and has one of another kind that has nothing to do with it
    for e in ["jpg", "tif"] {
        std::fs::remove_file(d.join(format!("Anna_001_{y}.{e}"))).unwrap()
    }
    std::fs::write(d.join("Anna_900.txt"), b"mine").unwrap();
    let t = start(c.boxed(), &d, "Anna_{counter:3}_{year}");
    t.shoot().unwrap();
    until("it came", || t.status().is_some_and(|s| s.shots == 2));
    t.end();
    let mut want = all(&[2, 3]);
    want.push("Anna_900.txt".into());
    want.sort();
    assert_eq!(files(&d), want);
    // without a number: one behind it, and RAW and JPEG still the same
    let (c, d) = (Simulated::sony(), dir("plain"));
    c.0.lock().raw = true;
    std::fs::write(d.join("Anna.jpg"), b"mine").unwrap();
    let t = start(c.boxed(), &d, "Anna");
    for n in 1..=2 {
        c.pressed().unwrap();
        until("it came", || t.status().is_some_and(|s| s.shots == 2 * n));
    }
    t.end();
    assert_eq!(files(&d), ["Anna 2.jpg", "Anna 2.tif", "Anna 3.jpg", "Anna 3.tif", "Anna.jpg"]);
}
