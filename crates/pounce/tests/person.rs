//! The program as Cargo builds it never uses the library of the person at this Mac (crates/base/tests/person.rs has every folder). HOME is in the scratch
//! folder here: a fault of the guard itself touches nothing else.
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn run(d: &Path, args: &[&str], home: bool) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pounce"));
    c.args(args).env("HOME", d.join("person")).env("POUNCE_AUDIO", "null").env_remove("POUNCE_HOME").stdin(Stdio::null());
    if home {
        c.env("POUNCE_HOME", d.join("own"));
    }
    c.output().unwrap()
}
#[test]
fn a_build_does_not_use_the_library_of_the_person() {
    let d: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("person-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("person")).unwrap();
    let made = || std::fs::read_dir(d.join("person")).unwrap().flatten().map(|e| e.path()).collect::<Vec<_>>();
    for args in [&["call", "project_get"][..], &["mcp"], &["run"], &["shot", "/nowhere/a.png"], &["tools"], &["probe", "/nowhere/a.mov"]] {
        let o = run(&d, args, false);
        let said = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(pn_base::person::STOPPED), "{args:?}: {said}");
        assert!(said.contains("set POUNCE_HOME to a folder of its own"), "{args:?}: {said}");
        assert_eq!(made(), Vec::<PathBuf>::new(), "{args:?}");
    }
    let o = run(&d, &["call", "project_get"], true);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(made(), Vec::<PathBuf>::new());
    std::fs::remove_dir_all(&d).unwrap();
}
