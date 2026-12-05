//! What was put aside goes after a month; what somebody else has in that folder stays, however old it is.
use pn_base::*;
use pn_model::unsaved::put_aside;
use std::time::{Duration, SystemTime};

#[test]
fn only_what_was_put_aside_goes() {
    let home = Home::new();
    let d = support_dir().join("Removed");
    let work = support_dir().join("work.pounce");
    let old = SystemTime::now() - Duration::from_secs(100 * 86_400);
    let dated = |f: &std::path::Path| std::fs::File::options().write(true).open(f).unwrap().set_modified(old).unwrap();
    let put = |text: &str| {
        std::fs::write(&work, text).unwrap();
        dated(&work);
        put_aside(&work).unwrap().unwrap()
    };
    let (a, b) = (put("a"), put("b"));
    assert!(a != b && std::fs::read(&a).unwrap() == b"a", "its month begins when it is put aside");
    // a film of somebody whose own folder this is, and one that took the name of what was put aside
    std::fs::write(d.join("my film.pounce"), "theirs").unwrap();
    std::fs::remove_file(&b).unwrap();
    std::fs::write(&b, "another").unwrap();
    for f in [&a, &b, &d.join("my film.pounce")] {
        dated(f)
    }
    let c = put("c");
    assert!(!a.exists() || std::fs::read(&a).unwrap() == b"c", "its month is over");
    assert_eq!(std::fs::read(&b).unwrap(), b"another");
    assert_eq!(std::fs::read(d.join("my film.pounce")).unwrap(), b"theirs");
    assert_eq!(std::fs::read(c).unwrap(), b"c");
    drop(home);
}
