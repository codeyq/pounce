//! G4 of V-6, round 16: what a file has besides its content stays with it. The real server over stdio.
mod client;
use client::{Rig, ms};
use serde_json::{Value, json};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

fn xattr(f: &Path, set: &[(&str, &str)]) {
    for (n, v) in set {
        assert!(Command::new("/usr/bin/xattr").args(["-w", n, v]).arg(f).status().unwrap().success());
    }
}
fn worn(f: &Path) -> (u32, u32, u32, i64, i64, String, String) {
    let m = std::fs::metadata(f).unwrap();
    let said = |c: &str, a: &[&str]| String::from_utf8_lossy(&Command::new(c).args(a).arg(f).output().unwrap().stdout).into_owned();
    let acl: String = said("/bin/ls", &["-le"]).lines().skip(1).map(|l| format!("{l}\n")).collect();
    // (what the system notes, and what Pounce notes of the bytes that it wrote: `pn_model::older::WRITTEN`, new with every save)
    let mut x: Vec<String> = said("/usr/bin/xattr", &["-l"]).lines().filter(|l| !l.contains("com.apple.provenance") && !l.contains("com.pounce.written")).map(String::from).collect();
    x.sort();
    use std::os::macos::fs::MetadataExt as _;
    (m.permissions().mode() & 0o7777, m.uid(), m.gid(), m.st_birthtime(), m.st_birthtime_nsec(), acl, x.join("\n"))
}
/// G4: what a file has besides its content stays with it, for films and for everything else that is replaced.
#[test]
fn a_save_keeps_what_the_file_wears() {
    let r = Rig::new("worn");
    let mut s = r.session("lin");
    r.open(&mut s);
    // exports to be replaced
    let out = r.dir.join("out");
    std::fs::create_dir(&out).unwrap();
    s.call("subtitle", json!({"op": "add", "at": "1s", "duration": "1s", "text": "hello"}));
    s.call("project", json!({"op": "save"}));
    let exports: Vec<(&str, Value, PathBuf)> = vec![
        ("interchange", json!({"op": "export", "format": "otio"}), out.join("a.otio")),
        ("subtitle", json!({"op": "export_srt"}), out.join("a.srt")),
        ("frame_save", json!({"op": "frame", "at": 0}), out.join("a.png")),
        ("project", json!({"op": "save_copy"}), out.join("copy.pounce")),
    ];
    let mut files = vec![r.film.clone()];
    let with = |a: &Value, f: &Path, over: bool| {
        let mut a = a.clone();
        a["path"] = json!(f);
        if over {
            a["overwrite"] = json!(true)
        }
        a
    };
    for (t, a, f) in &exports {
        s.call(t, with(a, f, false));
        files.push(f.clone());
    }
    std::thread::sleep(ms(1100));
    let dress = |f: &Path, mode: u32| {
        xattr(f, &[("com.apple.metadata:_kMDItemUserTags", "red"), ("com.apple.metadata:kMDItemFinderComment", "mine"), ("user.note", "a note")]);
        assert!(Command::new("/bin/chmod").args(["+a", "everyone allow readattr,readsecurity"]).arg(f).status().unwrap().success());
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    // (their date of creation is more than a second ago)
    for mode in [0o600, 0o664, 0o640] {
        for f in &files {
            dress(f, mode)
        }
        let before: Vec<_> = files.iter().map(|f| worn(f)).collect();
        s.marks(mode as usize, 1, "m");
        s.call("project", json!({"op": "save"}));
        for (t, a, f) in &exports {
            s.call(t, with(a, f, true));
        }
        for (f, b) in files.iter().zip(&before) {
            assert_eq!(&worn(f), b, "{} {mode:o}", f.display());
            assert!(std::fs::metadata(f).unwrap().modified().unwrap().elapsed().unwrap().as_secs() < 60, "its time is that of the save");
        }
        // nobody reads in the backups what he may not read in the film
        let b = r.film.with_file_name(".film.pounce.saves/1.pounce");
        let of = |f: &Path| std::fs::metadata(f).unwrap().permissions().mode() & 0o777;
        assert_eq!((of(&b), of(b.parent().unwrap())), (mode, mode | (mode & 0o444) >> 2 | 0o700));
    }
    // read-only: said, and not written
    for f in &files {
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    let bytes: Vec<_> = files.iter().map(|f| std::fs::read(f).unwrap()).collect();
    s.marks(99, 1, "m");
    let mut said = vec![s.refused("project", json!({"op": "save"})), s.refused("project", json!({"op": "save", "overwrite": true}))];
    for (t, a, f) in &exports {
        said.push(s.refused(t, with(a, f, true)));
    }
    assert!(said.iter().all(|e| e.contains("read-only")), "{said:#?}");
    for (f, b) in files.iter().zip(&bytes) {
        assert!(std::fs::read(f).unwrap() == *b && std::fs::metadata(f).unwrap().permissions().mode() & 0o777 == 0o444);
    }
    for f in &files {
        let _ = Command::new("/bin/chmod").arg("-N").arg(f).status();
    }
}
