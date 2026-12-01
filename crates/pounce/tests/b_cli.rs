//! `pounce render` (out-cli): files without a window, the same as by the command, exit codes, progress as JSON. The real program; nothing is encoded by
//! the hardware.
mod client;
use client::Rig;
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

struct Said {
    code: i32,
    out: String,
    err: String,
}
fn pounce(r: &Rig, args: &[&str], stdin: &str) -> Said {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pounce"));
    std::fs::create_dir_all(r.dir.join("person")).unwrap();
    c.current_dir(&r.dir).env("POUNCE_HOME", &r.home).env("HOME", r.dir.join("person")).env("POUNCE_AUDIO", "null").env("POUNCE_ENCODER_LOCK", "/nonexistent/none");
    let mut p = c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let _ = p.stdin.take().unwrap().write_all(stdin.as_bytes());
    let o = p.wait_with_output().unwrap();
    Said { code: o.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&o.stdout).into(), err: String::from_utf8_lossy(&o.stderr).into() }
}
fn ops(v: &[(&str, Value)]) -> String {
    v.iter().map(|(t, a)| format!("{}\n", json!({"tool": t, "args": a}))).collect()
}
fn events(x: &Said) -> Vec<Value> {
    x.out.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}\n{}", x.err))).collect()
}
fn s(f: &Path) -> &str {
    f.to_str().unwrap()
}
/// Four seconds of a gradient, a title and a tone.
fn film(r: &Rig) {
    let x = ops(&[
        ("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]})),
        ("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "4"}, "mode": "append"})),
        ("place", json!({"source": {"kind": "title", "text": "Pounce", "duration": "2"}, "mode": "on_top", "at": "1"})),
    ]);
    let x = pounce(r, &["run", "-p", s(&r.film)], &x);
    assert_eq!(x.code, 0, "{}", x.err);
}
/// What the command writes and what the command line writes are the same bytes.
#[test]
fn it_is_the_same_file() {
    let r = Rig::new("b-cli-same");
    film(&r);
    for (ext, set) in [("png", json!({"kind": "still", "image_format": "png16"})), ("wav", json!({"kind": "audio_only", "audio": "pcm24"})), ("gif", json!({"kind": "animation", "animation": "gif", "rate": "5"}))] {
        let (a, b) = (r.dir.join(format!("a.{ext}")), r.dir.join(format!("b.{ext}")));
        let x = pounce(&r, &["run", "-p", s(&r.film)], &ops(&[("render", json!({"op": "add", "path": a, "settings": set}))]));
        assert_eq!(x.code, 0, "{}", x.err);
        // (a command of `run` is kept in the film: the job is in its list)
        let before = std::fs::read(&r.film).unwrap();
        let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&b), "--settings", &set.to_string(), "--json"], "");
        assert_eq!(x.code, 0, "{}", x.err);
        assert!(std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap(), "{ext} differs");
        assert!(std::fs::read(&r.film).unwrap() == before, "{ext}: the film is not written");
        let e = events(&x);
        let last = e.last().unwrap();
        assert_eq!((last["event"].as_str(), last["path"].as_str(), last["bytes"].as_u64()), (Some("done"), b.to_str(), Some(std::fs::metadata(&b).unwrap().len())), "{last}");
    }
}
/// Progress goes on from nothing to everything, a line for every frame that somebody can see.
#[test]
fn progress_is_json() {
    let r = Rig::new("b-cli-json");
    film(&r);
    let out = r.dir.join("frames");
    std::fs::create_dir_all(&out).unwrap();
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&out.join("f.png")), "--settings", r#"{"kind":"image_sequence","image_format":"png16","width":1920,"height":1080}"#, "--from", "1", "--to", "3", "--json"], "");
    assert_eq!(x.code, 0, "{}", x.err);
    let e = events(&x);
    assert!(e.len() >= 3, "{e:?}");
    assert_eq!(e[0]["event"], "job");
    let frames: Vec<i64> = e.iter().map(|v| v["frame"].as_i64().unwrap()).collect();
    assert!(frames.windows(2).all(|w| w[0] <= w[1]), "{frames:?}");
    let last = e.last().unwrap();
    assert_eq!((last["event"].as_str(), last["state"].as_str(), last["frame"].as_i64(), last["frames"].as_i64(), last["percent"].as_f64()), (Some("done"), Some("done"), Some(50), Some(50), Some(100.0)), "{last}");
    assert!(e.iter().any(|v| v["event"] == "progress" && v["frame"].as_i64().unwrap() > 0 && v["percent"].as_f64().unwrap() < 100.0), "{e:?}");
    assert!(e.iter().all(|v| v["job"] == e[0]["job"] && ["fps", "eta_s", "percent"].iter().all(|k| v[k].is_number())), "{e:?}");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 50);
    // without --json nothing but notes
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&r.dir.join("one.png")), "--settings", r#"{"kind":"still","image_format":"png8"}"#], "");
    assert_eq!((x.code, x.out.as_str()), (0, ""), "{}", x.err);
}
/// 0: it is there. 1: nothing was begun. 2: it was begun and is not there.
#[test]
fn exit_codes() {
    let r = Rig::new("b-cli-codes");
    film(&r);
    let png = r#"{"kind":"still","image_format":"png16"}"#;
    let out = r.dir.join("x.png");
    let none = r.dir.join("none.pounce");
    for (args, words) in [
        (vec!["render"], "-p"),
        (vec!["render", "-p", s(&r.film)], "say what to render"),
        (vec!["render", "-p", s(&r.film), "--queue"], "nothing waits"),
        (vec!["render", "-p", s(&r.film), "--queue", "--out", s(&out)], "--queue"),
        (vec!["render", "-p", s(&none), "--out", s(&out), "--settings", png], "not there"),
        (vec!["render", "-p", s(&r.film), "--out", s(&out), "--settings", "{"], "JSON"),
        (vec!["render", "-p", s(&r.film), "--out", s(&out), "--settings", r#"{"kind":"hologram"}"#], "hologram"),
        (vec!["render", "-p", s(&r.film), "--out", s(&out), "--preset", "nope"], "nope"),
        (vec!["render", "-p", s(&r.film), "--out", s(&out), "--quality", "best"], "--quality"),
    ] {
        let x = pounce(&r, &args, "");
        assert!(x.code == 1 && x.err.contains(words), "{args:?}: {} {}", x.code, x.err);
        assert!(!out.exists(), "{args:?}");
    }
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&out), "--settings", png], "");
    assert_eq!(x.code, 0, "{}", x.err);
    // it is there: not twice without a word
    let was = std::fs::read(&out).unwrap();
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&out), "--settings", png], "");
    assert!(x.code != 0 && std::fs::read(&out).unwrap() == was, "{}", x.err);
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&out), "--settings", png, "--overwrite"], "");
    assert_eq!(x.code, 0, "{}", x.err);
    // a place that cannot be written is refused before anything is begun
    let shut = r.dir.join("shut");
    std::fs::create_dir_all(&shut).unwrap();
    std::fs::set_permissions(&shut, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&shut.join("y.png")), "--settings", png, "--json"], "");
    assert!(x.code == 1 && x.out.is_empty(), "{} {} {}", x.code, x.out, x.err);
    // begun and failed: a movie, and there is no turn on the encoder here (it is not reached)
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&r.dir.join("y.mp4")), "--settings", r#"{"codec":"h264"}"#, "--json"], "");
    assert!(x.code == 2 && !r.dir.join("y.mp4").exists(), "{} {} {}", x.code, x.out, x.err);
    let e = events(&x);
    let last = e.last().unwrap();
    assert!(last["event"] == "failed" && !last["error"].as_str().unwrap().is_empty(), "{last}");
    std::fs::set_permissions(&shut, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}
/// What waits in the film is rendered in its order; the film stays as it is.
#[test]
fn the_queue_of_a_film() {
    let r = Rig::new("b-cli-queue");
    film(&r);
    let (a, b) = (r.dir.join("a.png"), r.dir.join("b.wav"));
    let x = pounce(&r, &["run", "-p", s(&r.film)], &ops(&[
        ("render", json!({"op": "add", "path": a, "start": false, "settings": {"kind": "still", "image_format": "png16"}})),
        ("render", json!({"op": "add", "path": b, "start": false, "settings": {"kind": "audio_only", "audio": "pcm24"}})),
    ]));
    assert_eq!(x.code, 0, "{}", x.err);
    assert!(!a.exists() && !b.exists());
    let x = pounce(&r, &["render", "-p", s(&r.film), "--queue", "--json"], "");
    assert_eq!(x.code, 0, "{} {}", x.out, x.err);
    assert!(a.is_file() && b.is_file());
    let done: Vec<String> = events(&x).iter().filter(|e| e["event"] == "done").map(|e| e["path"].as_str().unwrap().to_string()).collect();
    assert_eq!(done, [s(&a), s(&b)]);
}
/// A preset of one's own is rendered by its name: the file is what the same settings give, at the size that the preset says.
#[test]
fn a_preset_is_rendered() {
    let r = Rig::new("b-cli-preset");
    film(&r);
    let x = pounce(&r, &["run", "-p", s(&r.film)], &ops(&[
        ("param_set", json!({"target": "job:0", "values": {"kind": "still", "image_format": "png16", "size": [160, 90]}})),
        ("render_preset", json!({"op": "save", "name": "Small still"})),
        ("render_preset", json!({"op": "list"})),
    ]));
    assert_eq!(x.code, 0, "{}", x.err);
    let id = x.out.split('"').find(|w| w.starts_with("user:")).unwrap_or_else(|| panic!("{}", x.out)).to_string();
    let (a, b) = (r.dir.join("a.png"), r.dir.join("b.png"));
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&a), "--preset", &id, "--json"], "");
    assert_eq!(x.code, 0, "{} {}", x.out, x.err);
    let x = pounce(&r, &["render", "-p", s(&r.film), "--out", s(&b), "--settings", r#"{"kind":"still","image_format":"png16","width":160,"height":90}"#], "");
    assert_eq!(x.code, 0, "{}", x.err);
    let i = pn_media::load_image(&a).unwrap();
    assert_eq!((i.w, i.h), (160, 90));
    assert!(std::fs::read(&a).unwrap() == std::fs::read(&b).unwrap(), "the preset is not its settings");
}
