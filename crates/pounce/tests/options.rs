//! What a command does not know is refused, before it does anything: `pounce shot --help` once wrote pictures into a folder of that name.
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pounce"))
        .args(args)
        .current_dir(dir)
        .env("POUNCE_HOME", Path::new(env!("CARGO_TARGET_TMPDIR")).join("options-home"))
        .env("POUNCE_AUDIO", "null")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn empty(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[test]
fn unknown_options_are_refused_by_every_command() {
    let d = empty("options");
    // a window that opens all the same closes by itself
    for args in [
        &["open", "--bogus", "--auto-close", "1", "--background"][..],
        &["--bogus", "--auto-close", "1", "--background"],
        &["-x"],
        &["shot", "--bogus"],
        &["shot", "a.png", "--bogus", "1"],
        &["shot", "a.png", "-x"],
        &["call", "app_info", "--bogus"],
        &["call", "--bogus"],
        &["run", "--bogus"],
        &["tools", "--bogus"],
        &["mcp", "--bogus"],
        &["probe", "--bogus"],
    ] {
        let o = run(&d, args);
        let said = String::from_utf8_lossy(&o.stderr);
        let what = args.iter().find(|x| ["--bogus", "-x"].contains(x)).unwrap();
        assert!(o.status.code() == Some(1) && said.contains(&format!("no option '{what}'")) && said.contains("--help"), "{args:?}: {:?}\n{said}", o.status);
        assert!(o.stdout.is_empty(), "{args:?}");
    }
    // more than a command uses, and a value that is not there
    for (args, says) in [
        (&["shot", "a.png", "b.png"][..], "not 'b.png'"),
        (&["call", "app_info", "{}", "x"], "not 'x'"),
        (&["call"], "give the tool"),
        (&["run", "ops.jsonl"], "stdin"),
        (&["tools", "trim", "x"], "not 'x'"),
        (&["mcp", "x"], "no arguments"),
        (&["probe"], "give the file"),
        (&["shot", "a.png", "--page"], "--page needs a value"),
        (&["shot", "a.png", "--page", "--size", "800x600"], "--page needs a value"),
        (&["tools", "-p"], "-p needs a value"),
    ] {
        let o = run(&d, args);
        let said = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.code() == Some(1) && said.contains(says), "{args:?}: {:?}\n{said}", o.status);
    }
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "nothing was written");
}
#[test]
fn every_command_has_help() {
    let d = empty("options-help");
    for args in [&["--help"][..], &["-h"], &["help"], &["open", "--help"], &["shot", "--help"], &["call", "--help"], &["run", "-h"], &["tools", "--help"], &["mcp", "--help"], &["probe", "--help"]] {
        let o = run(&d, args);
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("pounce mcp"), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "nothing was written");
}
