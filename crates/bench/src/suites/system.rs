//! Whole processes: launch.
use crate::harness::*;
use crate::result::Kind;
use pn_base::*;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

/// The product binary of the same build.
fn pounce() -> Result<PathBuf> {
    let p = std::env::current_exe()?.with_file_name("pounce");
    if !p.exists() {
        return Err(skipped("build the product next to the benchmark: cargo build --release -p pounce"));
    }
    Ok(p)
}
fn spawn(c: &mut Cx, args: &'static [&'static str]) -> Result<()> {
    let bin = pounce()?;
    let mut v = vec![];
    // the first start after a build also pays for code signature checks
    for k in 0..c.scaled(16) + 2 {
        let t = Instant::now();
        let st = Command::new(&bin).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        ensure!(st.success(), "pounce {args:?} ended with {st}");
        if k >= 2 {
            v.push(t.elapsed().as_nanos() as f64);
        }
    }
    c.metric("wall", Kind::Wall, &v);
    c.value("binary", Kind::Bytes, std::fs::metadata(&bin)?.len() as f64);
    Ok(())
}
/// What the window does until its first picture (`gui::first_picture` of the product), the stages of it, and the instructions of the process until then.
fn first_picture(c: &mut Cx) -> Result<()> {
    use std::io::BufRead;
    let bin = pounce()?;
    let home = crate::telemetry::workspace_root().join("target/scratch/perf/launch-home");
    std::fs::create_dir_all(&home)?;
    let (mut wall, mut instr, mut peak) = (vec![], vec![], vec![]);
    let (mut calls, mut messages) = (vec![], vec![]);
    let mut stages: Vec<(String, Vec<f64>)> = vec![];
    let mut made = [f64::NAN; 2];
    for k in 0..c.scaled(12) + 2 {
        let t = Instant::now();
        let mut p = Command::new(&bin)
            .env("POUNCE_BENCH", "launch")
            .env("POUNCE_AUDIO", "null")
            .env("POUNCE_HOME", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut line = String::new();
        std::io::BufReader::new(p.stdout.take().context("output")?).read_line(&mut line)?;
        let ns = t.elapsed().as_nanos() as f64;
        let used = crate::sys::usage_of(p.id());
        let asked = crate::sys::syscalls_of(p.id());
        // its input ends: it goes
        drop(p.stdin.take());
        ensure!(p.wait()?.success(), "pounce ended before its first picture");
        let v: serde_json::Value = serde_json::from_str(&line).context("pounce said nothing of its first picture")?;
        if k < 2 {
            continue;
        }
        wall.push(ns);
        if let Some(u) = used {
            instr.push(u.instructions as f64);
            peak.push(u.footprint_peak as f64)
        }
        if let Some((a, b)) = asked {
            calls.push(a as f64);
            messages.push(b as f64)
        }
        let mut before = 0.0;
        for (name, ms) in v["ms"].as_object().context("stages")? {
            let ms = ms.as_f64().unwrap_or(f64::NAN);
            match stages.iter_mut().find(|s| s.0 == *name) {
                Some(s) => s.1.push((ms - before) * 1e6),
                None => stages.push((name.clone(), vec![(ms - before) * 1e6])),
            }
            before = ms
        }
        made = ["libraries", "pipelines"].map(|k| v[k].as_f64().unwrap_or(f64::NAN))
    }
    c.value("libraries", Kind::Count, made[0]);
    c.value("pipelines", Kind::Count, made[1]);
    c.metric("wall", Kind::Wall, &wall);
    c.metric("instr", Kind::Instr, &instr);
    c.metric("mem_peak", Kind::Bytes, &peak);
    c.metric("syscalls", Kind::Count, &calls);
    c.metric("messages", Kind::Count, &messages);
    for (k, v) in &stages {
        c.metric(&format!("{k}.wall"), Kind::Wall, v)
    }
    Ok(())
}
/// A main thread beside what is measured, woken as the product's is (by a display link of its run loop where there is a display, and by a timer of
/// the run loop in any case), in a process of its own without a window: mainwake.m. It has nothing else to do, so this is the least a main thread is
/// late, not the delay of Pounce's, which also draws the interface. None: it could not be built.
#[cfg(feature = "engine")]
pub fn main_wakes(secs: f64, fps: f64) -> Option<std::process::Child> {
    const SRC: &str = include_str!("../mainwake.m");
    let dir = crate::telemetry::workspace_root().join("target/tools");
    let tool = dir.join(format!("mainwake-{:016x}", pn_base::hash64(SRC.as_bytes(), 0)));
    if !tool.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = tool.with_extension(std::process::id().to_string());
        let src = tmp.with_extension("m");
        std::fs::write(&src, SRC).ok()?;
        let st = Command::new("clang")
            .args(["-O1", "-fobjc-arc"])
            .arg(&src)
            .args(["-framework", "AppKit", "-framework", "QuartzCore", "-o"])
            .arg(&tmp)
            .status();
        let _ = std::fs::remove_file(&src);
        if !st.is_ok_and(|s| s.success()) || std::fs::rename(&tmp, &tool).is_err() {
            return None;
        }
    }
    Command::new(&tool)
        .args([format!("{secs}"), format!("{fps}")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}
/// Waits for it to end by itself and says what it saw.
#[cfg(feature = "engine")]
pub fn main_wakes_end(c: &mut Cx, p: Option<std::process::Child>) {
    let Some(o) = p.and_then(|p| p.wait_with_output().ok()) else {
        return c.note("no main thread beside it: the helper could not be built");
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&o.stdout) else { return c.note("the main thread beside it said nothing") };
    for k in ["timer", "link"] {
        let Some(w) = v.get(k).filter(|w| w.is_object()) else {
            c.note(format!("main thread beside it: no {k} (no display for a display link)"));
            continue;
        };
        for n in ["ticks", "late4", "late8", "late16", "lost"] {
            c.value(&format!("main.{k}.{n}"), Kind::Count, w[n].as_f64().unwrap_or(f64::NAN))
        }
        c.value(&format!("main.{k}.max"), Kind::Wall, w["max"].as_f64().unwrap_or(f64::NAN) * 1e6);
    }
}
pub fn add(s: &mut Suite) {
    s.add(Weight::System, "system.launch.cli", "pounce call app_info: process start to exit, including the Metal device", |c| {
        spawn(c, &["call", "app_info", "{\"topic\":\"time\"}"])
    });
    s.key();
    s.add(Weight::System, "system.launch.bare", "pounce tools: process start to exit without engine work", |c| spawn(c, &["tools"]));
    s.add(Weight::System, "system.launch.window", "process start to the first picture of the interface of an empty project; no window, no display", first_picture);
    s.pending("system.launch.project", "launch with a 5,000-clip project to the first graded frame", "the window shell does not exist yet");
    s.pending(
        "system.crash_recovery",
        "kill -9, relaunch, project back on screen",
        "autosave recovery is not implemented yet (project op=recover)",
    );
}
