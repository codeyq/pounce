//! A process that is asked to end (SIGTERM) while it renders ahead ends in order, through `shutdown_all`, as `pounce` does: what is there is whole,
//! and nothing is half written. Never SIGKILL: the child draws (docs/WORKING.md, rule 3).
use pn_base::*;
use pn_engine::Engine;
use pn_engine::cache::store::{Store, whole};
use pn_engine::cache::*;
use pn_model::*;
use pn_render::identity::Key;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

/// Pictures that do not pack well, for a long time.
fn project() -> Project {
    let r = FrameRate::new(24, 1);
    let mut p = Project { uuid: new_uuid(), ..Default::default() };
    let mut c =
        Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "noise".into(), dur: r.from_frame(20_000), ..Default::default() };
    c.gen_params.set_f(schemas::generator("noise").unwrap(), "scale", 3.0).unwrap();
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let s = Sequence { rate: r, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    p
}
/// What the child does: renders ahead until it is told to end.
fn render_until_told(d: PathBuf, how: &str) -> ! {
    sys::on_terminate(|sig| {
        pn_engine::shutdown_all(false);
        std::process::exit(128 + sig)
    });
    let e = Engine::with(Document::new(project()));
    e.background.pretend(Some((0, false, false)));
    e.cache.pretend(|s| {
        *s = Settings { mode: Mode::Manual, scale: Scale::Full, folder: d.to_string_lossy().into_owned(), ..Default::default() }
    });
    let s = e.project().active().unwrap().clone();
    match how {
        // as the command does
        "command" => drop(e.cache.render(&s, 0..s.frame_count(), &|_, _| {}, &|| true)),
        // as the thread in the background does
        _ => {
            let (uuid, all) = (e.project().uuid.clone(), [0, s.frame_count()]);
            e.cache.pretend(|x| x.mark(&uuid, s.id, all, true));
            e.cache.run();
            e.cache.see(s.id, Some((1920, 1080)), false, 0, true);
        }
    }
    sys::yield_to_end();
    std::thread::sleep(Duration::from_secs(300));
    std::process::exit(1)
}
fn pictures(d: &Path) -> Vec<PathBuf> {
    let sub = std::fs::read_dir(d.join("Pounce Pictures")).into_iter().flatten().flatten().filter(|e| e.file_name().len() == 2);
    sub.flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten().flatten()).map(|e| e.path()).collect()
}
/// When the shutdown returns nobody writes any more: every time, wherever the render was.
#[test]
fn nothing_is_being_written_after_the_shutdown() {
    if std::env::var_os("POUNCE_TEST_RENDER_AHEAD").is_some() {
        return;
    }
    let (mut some, mut slowest) = (0, Duration::ZERO);
    for round in 0..60u64 {
        let d = std::env::temp_dir().join(format!("pn-shut-{round}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let e = Engine::with(Document::new(project()));
        e.background.pretend(Some((0, false, false)));
        e.cache.pretend(|s| {
            *s = Settings { mode: Mode::Manual, scale: Scale::Full, folder: d.to_string_lossy().into_owned(), ..Default::default() }
        });
        let (x, s) = (e.clone(), e.project().active().unwrap().clone());
        let t = std::thread::spawn(move || x.cache.render(&s, 0..s.frame_count(), &|_, _| {}, &|| true));
        let t0 = Instant::now();
        while pictures(&d).is_empty() {
            assert!(t0.elapsed() < Duration::from_secs(60), "it renders nothing");
            std::thread::sleep(Duration::from_micros(500));
        }
        std::thread::sleep(Duration::from_micros(round * 900));
        let t0 = Instant::now();
        e.shutdown(false);
        slowest = slowest.max(t0.elapsed());
        let after: Vec<PathBuf> = pictures(&d);
        for f in &after {
            assert!(!f.to_string_lossy().contains(".part-"), "round {round}: {} is being written", f.display());
        }
        some += after.len();
        t.join().unwrap();
        assert_eq!(pictures(&d).len(), after.len(), "round {round}: something was written after the shutdown");
        assert!(e.cache.render(&e.project().active().unwrap().clone(), 0..10, &|_, _| {}, &|| true).made == 0, "nobody begins any more");
        let _ = std::fs::remove_dir_all(&d);
    }
    eprintln!("60 shutdowns, {some} pictures; the slowest took {slowest:?}");
}
#[test]
fn told_to_end_while_rendering() {
    if let Some(d) = std::env::var_os("POUNCE_TEST_RENDER_AHEAD") {
        let how = std::env::var("POUNCE_TEST_HOW").unwrap();
        render_until_told(d.into(), &how)
    }
    let (mut slowest, mut seen) = (Duration::ZERO, 0);
    for round in 0..10u64 {
        let how = if round % 2 == 0 { "command" } else { "worker" };
        let d = std::env::temp_dir().join(format!("pn-ended-{round}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut c = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "told_to_end_while_rendering"])
            .env("POUNCE_TEST_RENDER_AHEAD", &d)
            .env("POUNCE_TEST_HOW", how)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let t = Instant::now();
        let whole_ones = || pictures(&d).into_iter().filter(|f| f.extension().is_some_and(|e| e == "pnpic")).count();
        while whole_ones() < 3 + round as usize {
            assert!(c.try_wait().unwrap().is_none(), "{how}: it ended by itself");
            // it is left alone rather than killed: it draws
            assert!(t.elapsed() < Duration::from_secs(120), "{how}: it renders nothing");
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(round * 7));
        let t = Instant::now();
        assert!(std::process::Command::new("/bin/kill").args(["-TERM", &c.id().to_string()]).status().unwrap().success());
        let status = loop {
            if let Some(s) = c.try_wait().unwrap() {
                break s;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{how}: it does not end");
            std::thread::sleep(Duration::from_millis(2));
        };
        slowest = slowest.max(t.elapsed());
        assert_eq!(status.code(), Some(128 + 15), "{how}: {status:?}");
        // every file is a whole picture
        let s = Store::new(d.join("Pounce Pictures"), 1 << 40, 0);
        s.look();
        for f in pictures(&d) {
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            assert!(!name.contains(".part-"), "{how}, round {round}: {name} was left half written");
            let stem = f.file_stem().unwrap().to_string_lossy().into_owned();
            let k = Key::parse(&stem).unwrap();
            let ok = s.read(k, |v| whole(k, v).map(|r| (r.w, r.h)));
            assert_eq!(ok, Some((1920, 1080)), "{how}, round {round}: {name}");
            seen += 1;
        }
        assert_eq!(s.spoiled.load(Relaxed), 0);
        for l in std::fs::read_dir(d.join("Pounce Pictures/projects")).into_iter().flatten().flatten() {
            if !l.file_name().to_string_lossy().contains('.') {
                assert_eq!(l.metadata().unwrap().len() % 16, 0, "{how}: the list of a project is cut");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    eprintln!("10 ends, {seen} pictures, all whole; the slowest took {slowest:?}");
}
