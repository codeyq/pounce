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
fn first_picture(c: &mut Cx) -> Result<()> {
    first_picture_of(c, None)
}
/// A film of 10,000 clips in 100 timelines and 5,000 media (core-scale: open in 2 s) that begins with a graded picture.
#[cfg(feature = "model")]
fn first_frame(c: &mut Cx) -> Result<()> {
    use pn_model::*;
    use std::sync::Arc;
    let (mut p, r) = (Project { name: "Large".into(), ..Default::default() }, FrameRate::new(25, 1));
    let mut ids = vec![];
    for i in 0..5_000u64 {
        let video = vec![VideoStream { width: 3840, height: 2160, rate: r, frames: 1500, ..Default::default() }];
        let audio = vec![AudioStream { channels: 2, sample_rate: 48_000, duration: Time::SECOND * 60, ..Default::default() }];
        let info = MediaInfo { container: "mov".into(), duration: Time::SECOND * 60, fingerprint: i + 1, video, audio, color_space: "slog3-sgamut3cine".into(), ..Default::default() };
        ids.push(p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/CARD{}/C{i:04}.MP4", i / 100), info, offline: true, ..Default::default() }));
    }
    let mut first = 0;
    for t in 0..100usize {
        let mut s = Sequence { name: format!("Reel {t}"), rate: r, width: 1920, height: 1080, ..Default::default() };
        let links: Vec<Id> = (0..50).map(|_| p.new_id()).collect();
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let mut clips = vec![];
            for (i, link) in links.iter().enumerate() {
                let mut x = Clip { id: p.new_id(), media: ids[(t * 37 + i) % ids.len()], name: format!("C{i:04}"), start: r.from_frame(50 * i as i64), dur: r.from_frame(50), link: *link, ..Default::default() };
                if i == 0 && kind == TrackKind::Video {
                    // (what a camera recorded is decoded as fast as its codec goes, which other benchmarks say)
                    (x.kind, x.generator, x.media, x.link) = (ClipKind::Generator, "smpte_bars".into(), 0, 0);
                    let n = Node { id: p.new_id(), inputs: vec![0], ..Default::default() };
                    x.grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
                }
                clips.push(Arc::new(x))
            }
            let track = Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
            if kind == TrackKind::Video { s.video.push(track) } else { s.audio.push(track) }
        }
        let id = p.add_sequence(s);
        if t == 0 {
            first = id
        }
    }
    p.active_sequence = first;
    let dir = crate::telemetry::workspace_root().join("target/scratch/perf/launch-film");
    std::fs::create_dir_all(&dir)?;
    let f = dir.join(format!("large-{}.pounce", std::process::id()));
    Document::new(p).save(Some(&f))?;
    c.value("film", Kind::Bytes, std::fs::metadata(&f)?.len() as f64);
    let r = first_picture_of(c, Some(&f));
    let _ = std::fs::remove_file(&f);
    r
}
/// What the window does until its first picture (`gui::first_picture` of the product), the stages of it, and the instructions of the process until then.
fn first_picture_of(c: &mut Cx, film: Option<&std::path::Path>) -> Result<()> {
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
            .args(film)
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
    #[cfg(feature = "model")]
    s.add(Weight::System, "system.launch.project", "process start to the graded picture of a film of 10,000 clips, 100 timelines and 5,000 media; no window, no display", first_frame);
    s.pending(
        "system.crash_recovery",
        "kill -9, relaunch, project back on screen",
        "autosave recovery is not implemented yet (project op=recover)",
    );
}
