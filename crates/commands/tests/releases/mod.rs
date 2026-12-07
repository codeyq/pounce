//! Builds that were published, as tests run them: named by an environment variable each (`POUNCE_REL041`, `POUNCE_REL050`: the program inside the application),
//! headless, silent, with a library of their own. A test that finds none is skipped (`pn_base::skips`).
#![allow(dead_code)]
use serde_json::{Value, json};
use std::path::Path;

/// The build that `var` names.
pub fn release(var: &str) -> Option<String> {
    let f = std::env::var(var).unwrap_or_default();
    if f.is_empty() || !Path::new(&f).is_file() {
        pn_base::skips::missing(&format!("not tried: the release build ({var}: {f:?})"));
        return None;
    }
    Some(f)
}
/// Calls through a release build (`pounce run`): its answers, in order. Ended with SIGTERM after two minutes; red then.
pub fn run(build: &str, home: &Path, calls: &[(&str, Value)]) -> Vec<Value> {
    use std::io::{Read, Write};
    std::fs::create_dir_all(home).unwrap();
    let mut c = std::process::Command::new(build);
    c.arg("run").current_dir(home).env_clear();
    c.envs(std::env::vars().filter(|(k, _)| !k.starts_with("POUNCE_")));
    for (k, v) in [("POUNCE_AUDIO", "null"), ("POUNCE_DEVICES", "none"), ("POUNCE_ENCODER_LOCK", "/nonexistent/none"), ("POUNCE_AU_NO_WINDOWS", "1"), ("POUNCE_VST3_PATH", "/nonexistent/none"), ("POUNCE_OFX_PATH", "/nonexistent/none")] {
        c.env(k, v);
    }
    c.env("POUNCE_HOME", home).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut p = c.spawn().expect("the release build starts");
    let mut input = p.stdin.take().unwrap();
    for (tool, args) in calls {
        writeln!(input, "{}", json!({"tool": tool, "args": args})).unwrap();
    }
    drop(input);
    let mut out = p.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let begun = std::time::Instant::now();
    let mut ended = true;
    while p.try_wait().unwrap().is_none() {
        if ended && begun.elapsed() > std::time::Duration::from_secs(120) {
            let _ = std::process::Command::new("/bin/kill").args(["-TERM", &p.id().to_string()]).status();
            ended = false;
        }
        assert!(begun.elapsed() < std::time::Duration::from_secs(150), "the release build (process {}) did not end after SIGTERM", p.id());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let s = reader.join().unwrap();
    assert!(ended, "the release build had not ended after two minutes: {s}");
    let s: String = s.lines().filter(|l| !l.starts_with("image:")).map(|l| format!("{l}\n")).collect();
    serde_json::Deserializer::from_str(&s).into_iter::<Value>().map_while(Result::ok).collect()
}
/// All of them were answered, none with an error.
#[track_caller]
pub fn all_well(what: &str, a: &[Value], n: usize) {
    assert!(a.len() == n && a.iter().all(|x| x.get("error").is_none()), "{what}: {a:?}");
}
