//! b-mend69 on photo-tether (faults 9, 10, 14 and 15 of judge 51c): what was kept aside comes into its folder without a camera, also after Pounce was quit; a burst is waited for, and not for ever;
//! RAW that comes right behind its picture is one with it. The camera is `Simulated`; none of this Mac is opened or looked for.
use pn_base::*;
use pn_engine::tether::simulated::Simulated;
use pn_engine::tether::{Tether, To};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend69-{name}-{}", std::process::id()));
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
fn start(c: &Simulated, d: &Path, name: &str) -> Tether {
    let t = Tether::default();
    t.start(c.boxed(), To { folder: d.into(), name: name.into() }).unwrap();
    t
}
/// The folder cannot be written, the camera is let go and Pounce is quit. The next Pounce, without any camera: as long as the folder is shut it says how many are kept for which folder, and keeps
/// them; when it is open they are there, whole, once, and nothing is left in the library.
#[test]
fn what_was_kept_comes_without_a_camera() {
    let _home = Home::new();
    let (c, d) = (Simulated::sony(), dir("kept"));
    let t = start(&c, &d, "");
    mode(&d, 0o500);
    for _ in 0..2 {
        c.pressed().unwrap()
    }
    until("both are kept", || t.status().is_some_and(|s| s.aside == 2));
    // (one that is connected does it itself)
    assert!(t.bring_in().is_empty());
    t.end();
    drop(t);
    let next = Tether::default();
    assert_eq!(next.bring_in(), [(d.clone(), 2)]);
    assert!(files(&d).is_empty());
    assert_eq!(next.bring_in(), [(d.clone(), 2)], "they are kept still");
    mode(&d, 0o700);
    assert!(next.bring_in().is_empty());
    assert_eq!(files(&d), ["DSC00001.jpg", "DSC00002.jpg"]);
    pn_media::load_image(&d.join("DSC00002.jpg")).unwrap();
    assert!(next.bring_in().is_empty() && files(&d).len() == 2, "each once");
    let left: Vec<PathBuf> = std::fs::read_dir(support_path().join("Tethered")).into_iter().flatten().flatten().map(|e| e.path()).collect();
    assert!(left.is_empty(), "{left:?}");
}
/// RAW comes behind its picture, as Sony's cameras send both: one name; and after a while the camera calls another picture the same: another name.
#[test]
fn raw_behind_its_picture_is_one_with_it() {
    let (c, d) = (Simulated::sony(), dir("raw"));
    c.0.lock().raw = true;
    let t = start(&c, &d, "Anna_{counter:3}");
    c.pressed().unwrap();
    until("both files", || files(&d).len() == 2);
    let stem = |n: &String| file_stem(n).to_string();
    assert!(files(&d).iter().all(|n| stem(n) == "Anna_001"), "{:?}", files(&d));
    c.pressed().unwrap();
    until("the next", || files(&d).len() == 4);
    assert_eq!(files(&d).iter().filter(|n| stem(n) == "Anna_002").count(), 2, "{:?}", files(&d));
    assert!(t.end() && t.error().is_empty(), "{}", t.error());
}
/// Nothing waits on the camera: it is let go soon.
#[test]
fn nobody_waits_for_nothing() {
    let (c, d) = (Simulated::sony(), dir("soon"));
    let t = start(&c, &d, "");
    c.pressed().unwrap();
    until("the picture", || files(&d).len() == 1);
    let began = Instant::now();
    assert!(t.end());
    assert!(began.elapsed() < Duration::from_secs(8) && t.error().is_empty(), "{:?} {}", began.elapsed(), t.error());
}
