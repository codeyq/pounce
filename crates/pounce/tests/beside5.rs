//! How the line of a film begins, whoever saves it first, and what is said of unsaved work of it then. The real server over stdio, and the command line.
mod client;
use client::{Rig, Session};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn state(f: &Path) -> String {
    let v: Value = std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut names: Vec<String> = v["sequences"].as_object().into_iter().flat_map(|s| s.values()).flat_map(|s| s["markers"].as_array().cloned().unwrap_or_default()).filter_map(|m| Some(m["name"].as_str()?.to_string())).collect();
    names.sort_by_key(|n| n.rsplit('-').next().and_then(|k| k.parse::<u64>().ok()));
    names.pop().unwrap_or_default()
}
fn open(s: &mut Session, f: &Path) -> Value {
    s.call("project", json!({"op": "open", "path": f}))
}
fn saves(s: &mut Session, who: &str, from: usize, n: usize) {
    for k in from..from + n {
        s.marks(k, 1, who);
        s.call("project", json!({"op": "save"}));
    }
}
/// The work of a session that ends without saving.
fn left(r: &Rig, f: &Path, k: usize) -> PathBuf {
    let mut s = r.session("lin");
    open(&mut s, f);
    s.marks(k, 1, "lin");
    let w = s.kept(&format!("lin-{k}"));
    s.end("client gone");
    w
}
/// A session for each save.
fn sessions(r: &Rig, f: &Path, from: usize, n: usize) {
    for k in from..from + n {
        let mut s = r.session("mo");
        open(&mut s, f);
        saves(&mut s, "mo", k, 1);
        s.end("client gone");
    }
}
/// The work that is told of a film, and whether it is sure.
fn told(r: &Rig, f: &Path, w: &Path) -> Option<bool> {
    let mut s = r.session("eve");
    let o = open(&mut s, f);
    o["unsaved_work"].as_array().into_iter().flatten().find(|x| x["autosave"] == json!(w)).map(|x| x["perhaps"].is_null())
}

fn line(f: &Path) -> String {
    let d = f.with_file_name(format!(".{}.saves", f.file_name().unwrap().to_string_lossy()));
    std::fs::read_to_string(d.join("line")).map_or_else(|e| format!("{e}"), |t| t.lines().map(|l| if l.starts_with("at ") { "at" } else if l.starts_with("begun") { "begun" } else if l.contains(' ') { "state" } else { l }).collect::<Vec<_>>().join(" "))
}
fn made(r: &Rig, how: &str, f: &Path) {
    match how {
        "new" => {
            let mut s = r.session("lin");
            s.call("project", json!({"op": "new", "name": "n", "path": f, "rate": "25", "size": [320, 180]}));
            s.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
            s.call("project", json!({"op": "save"}));
            s.end("client gone");
        }
        "save_as" => {
            let mut s = r.session("lin");
            s.call("project", json!({"op": "new", "name": "n", "rate": "25", "size": [320, 180]}));
            s.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
            s.call("project", json!({"op": "save_as", "path": f}));
            s.end("client gone");
        }
        "template" => {
            let mut s = r.session("lin");
            open(&mut s, &r.film);
            s.call("project", json!({"op": "save_as", "path": f}));
            s.end("client gone");
        }
        // a recipe: one call for each line
        "run" => {
            use std::io::Write;
            let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_pounce"));
            c.current_dir(&r.dir).env("POUNCE_HOME", &r.home).env("POUNCE_AUDIO", "null").arg("run").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
            let mut c = c.spawn().unwrap();
            let ops = [
                ("project", json!({"op": "new", "name": "n", "rate": "25", "size": [320, 180]})),
                ("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]})),
                ("project", json!({"op": "save_as", "path": f})),
            ];
            let text: String = ops.iter().map(|(t, a)| format!("{}\n", json!({"tool": t, "args": a}))).collect();
            c.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
            assert!(c.wait_with_output().unwrap().status.success() && f.is_file());
        }
        "finder" => drop(std::fs::copy(&r.film, f).unwrap()),
        _ => {
            let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_pounce"));
            c.current_dir(&r.dir).env("POUNCE_HOME", &r.home).env("POUNCE_AUDIO", "null");
            let o = c.args(["call", "project", &json!({"op": "new", "name": "n", "path": f, "rate": "25", "size": [320, 180]}).to_string()]).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            let mut s = r.session("lin");
            open(&mut s, f);
            s.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
            s.call("project", json!({"op": "save"}));
            s.end("client gone");
        }
    }
}
/// Whoever makes a film, and however, its line is whole, and what is said of its unsaved work is the same.
#[test]
fn whoever_makes_a_film() {
    for how in ["new", "save_as", "template", "finder", "cli", "run"] {
        let r = Rig::new(&format!("first-{how}"));
        let d = r.dir.join("films");
        std::fs::create_dir_all(&d).unwrap();
        let (f, c) = (d.join("f.pounce"), d.join("f copy.pounce"));
        made(&r, how, &f);
        std::fs::copy(&f, &c).unwrap();
        let w = left(&r, &f, 500);
        sessions(&r, &f, 0, 7);
        assert!(!line(&f).contains('?') && !line(&f).contains("from") && line(&f).contains("state"), "{how}: {}", line(&f));
        assert_eq!((told(&r, &f, &w), told(&r, &c, &w)), (Some(true), None), "{how}");
        // renamed and saved, and a copy in its place
        let done = d.join("done.pounce");
        std::fs::rename(&f, &done).unwrap();
        sessions(&r, &done, 20, 1);
        std::fs::copy(&c, &f).unwrap();
        sessions(&r, &f, 30, 1);
        assert_eq!((told(&r, &f, &w), told(&r, &done, &w)), (None, Some(true)), "{how}");
        assert_eq!(state(&done), "mo-20", "{how}");
        // work of a copy that went on and was deleted is not the film's
        sessions(&r, &c, 40, 2);
        let w2 = left(&r, &c, 600);
        std::fs::remove_file(&c).unwrap();
        assert_eq!((told(&r, &f, &w2), told(&r, &done, &w2)), (None, None), "{how}");
    }
}
