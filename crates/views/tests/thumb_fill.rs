//! A thousand clips at once: their pictures come in progressively from the workers, the window goes on drawing meanwhile. What it costs is only
//! judged with POUNCE_TIMING=1, on a quiet machine, in release:
//! POUNCE_TIMING=1 tools/perf/quiet cargo test --release -p pn-views --test thumb_fill -- --nocapture
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::timeline::film;
use pn_views::{Page, Shell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
const TRACKS: usize = 10;
const PER: usize = 100;
/// The counts and the folder are those of the process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Pictures of this program alone are counted: other test programs that run at the same time make pictures of their films, and take them away
/// (`film::forget`), in the cache that all of them share.
fn own_cache() {
    pn_base::set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/thumb_fill")));
}
fn files() -> Vec<PathBuf> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns");
    ["counter-24.mp4", "counter-25.mp4", "counter-30.mp4", "counter-50.mp4"].iter().map(|f| d.join(f)).filter(|f| f.exists()).collect()
}
#[test]
fn a_thousand_clips_fill_while_the_window_draws() {
    let files = files();
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    own_cache();
    if files.is_empty() {
        pn_base::skips::missing("media/kit");
        return;
    }
    // every clip is a recording of its own: names of one file are kept as different ones
    let dir = std::env::temp_dir().join(format!("pn-fill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let infos: Vec<MediaInfo> = files.iter().map(|f| pn_media::probe(f).unwrap()).collect();
    let named = |n: usize| {
        let f = dir.join(format!("{n}.mp4"));
        std::os::unix::fs::symlink(files[n % files.len()].canonicalize().unwrap(), &f).unwrap();
        (f.to_string_lossy().into_owned(), infos[n % infos.len()].clone())
    };
    film::forget();
    film::counts(true);
    let made = || perf::all().into_iter().find(|s| s.0 == "film").map_or(0, |s| s.1.count);
    let start = made();
    let mut p = Project { next_id: 1, name: "Big".into(), ..Default::default() };
    let mut video = vec![];
    for k in 0..TRACKS {
        let mut clips = vec![];
        for i in 0..PER {
            let (path, info) = named(k * PER + i);
            let m = p.add_media(MediaItem { name: format!("m{k}-{i}"), path, info, ..Default::default() });
            let src = R.from_frame(((k * 7 + i) % 100) as i64);
            clips.push(Arc::new(Clip { id: p.new_id(), media: m, name: format!("c{k}-{i}"), start: R.from_frame(i as i64 * 25), dur: R.from_frame(25), src_in: src, ..Default::default() }));
        }
        video.push(Arc::new(Track { id: p.new_id(), clips, height: 44.0, ..Default::default() }));
    }
    let s = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video, ..Default::default() });
    p.active_sequence = s;
    let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
    sh.s.page = Page::Edit;
    let mut h = Headless::new(2560.0, 1600.0, 1.0);
    h.platform().inset = 84.0;
    let step = |sh: &mut Shell, h: &mut Headless| {
        let t = Instant::now();
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        t.elapsed().as_secs_f64() * 1e3
    };
    // the window without the clips in sight, so that only their pictures count
    for _ in 0..8 {
        step(&mut sh, &mut h);
    }
    sh.s.tl.scale = 20.0;
    sh.s.tl.origin = Time::ZERO;
    let (t0, mut last, mut seen, mut levels, mut ms) = (Instant::now(), Instant::now(), start, 0, vec![]);
    // until a frame asks for nothing: what a busy machine's decoders refuse is tried again
    let full = || { let c = film::counts(false); c.asked == 0 && c.missing == 0 && c.most_asks > 0 };
    while !full() && t0.elapsed() < Duration::from_secs(300) {
        ms.push(step(&mut sh, &mut h));
        std::thread::sleep(Duration::from_millis(4));
        let b = made();
        if b > seen {
            (seen, levels, last) = (b, levels + 1, Instant::now());
        }
    }
    let filled = seen - start;
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    println!("{filled} tiles of {} clips in {levels} steps; {} frames while filling, {:.2} s", TRACKS * PER, ms.len(), (last - t0).as_secs_f64());
    // the last two digits are clips at the edge of the window
    assert!(filled >= (TRACKS * PER) as u64 * 9 / 10, "only {filled} pictures came");
    // not at once: one frame after the other sees more of them
    assert!(levels > 20, "they came in {levels} steps: the window waited for them");
    // in numbers of things, whatever the machine is doing: no picture was made by the thread that draws, a frame asks for a bounded list, and looks
    // up what it shows, not what is missing
    let c = film::counts(true);
    println!("{c:?}");
    assert_eq!(c.elsewhere, 0, "pictures were made on another thread than the film's: {c:?}");
    assert!(c.frames > 0 && c.most_asks <= 400, "{c:?}");
    // counted from the first frame on, the zoom before this one too; what was made twice would be one file and two decodes
    assert_eq!((c.decoded + c.failed, c.read), (filled, 0), "{c:?}");
    assert_eq!((film::on_disk(), c.missing), (c.decoded, 0), "every picture was made once and none is left out: {c:?}");
    assert!(c.decoded >= (TRACKS * PER) as u64 * 99 / 100 && c.decoded <= (TRACKS * PER) as u64 * 5 / 4, "{c:?}");
    for _ in 0..4 {
        step(&mut sh, &mut h);
    }
    let full = film::counts(true);
    assert_eq!((full.decoded, full.read, full.most_asks), (0, 0, 0), "what is there is not asked for again: {full:?}");
    assert!(full.most_lookups == c.most_lookups, "a frame looks up as much with everything there as with nothing: {full:?} {c:?}");
    assert!(c.most_lookups <= 2 * (TRACKS * PER) as u64, "{c:?}: {} clips", TRACKS * PER);
    // a trim asks for what it brings into sight and nothing else; another speed for its own moments; the picture shown is of the new one
    let id = sh.s.seq().unwrap().video[3].clips[40].id;
    // a frame that asks for nothing has everything: no clock says when that is
    let shown = |sh: &mut Shell, h: &mut Headless| {
        let (t0, mut full) = (Instant::now(), 0);
        while full < 3 {
            step(sh, h);
            let c = film::counts(false);
            full = if c.asked == 0 && c.missing == 0 { full + 1 } else { 0 };
            assert!(t0.elapsed() < Duration::from_secs(300), "never full: {c:?}");
            std::thread::sleep(Duration::from_millis(4));
        }
        film::counts(true)
    };
    let edit = |sh: &mut Shell, tool: &str, a: serde_json::Value| drop(sh.s.app.call(&pn_commands::Ctx::none(), tool, a).unwrap());
    edit(&mut sh, "trim", serde_json::json!({"op": "resize", "clip": format!("clip:{id}"), "edge": "tail", "delta": "-5f"}));
    let c = shown(&mut sh, &mut h);
    assert_eq!(c.decoded + c.read, 0, "a shorter clip has its pictures: {c:?}");
    edit(&mut sh, "trim", serde_json::json!({"op": "slip", "clip": format!("clip:{id}"), "delta": "40f"}));
    let c = shown(&mut sh, &mut h);
    assert!((1..=8).contains(&(c.decoded + c.read)), "other media of one clip: {c:?}");
    edit(&mut sh, "speed", serde_json::json!({"op": "set", "clips": [format!("clip:{id}")], "speed": 4, "keep_duration": true, "ripple": false}));
    let c = shown(&mut sh, &mut h);
    assert!((1..=8).contains(&(c.decoded + c.read)), "another speed of one clip: {c:?}");
    // the next session reads: no recording is opened for pictures that were there
    let p2 = Project::clone(&sh.s.app.engine.doc.snapshot());
    drop((sh, h));
    // (counted from its first frame on: it shows clips before they are looked at closer)
    film::counts(true);
    let mut sh = Shell::new(App::new(Engine::with(Document::new(p2))));
    sh.s.page = Page::Edit;
    let mut h = Headless::new(2560.0, 1600.0, 1.0);
    h.platform().inset = 84.0;
    for _ in 0..8 {
        step(&mut sh, &mut h);
    }
    sh.s.tl.scale = 20.0;
    sh.s.tl.origin = Time::ZERO;
    let c = shown(&mut sh, &mut h);
    println!("the next session: {c:?}");
    assert!(c.read >= (TRACKS * PER) as u64 * 9 / 10 && c.decoded == 0, "no recording is opened for pictures that were there: {c:?}");
    let _ = std::fs::remove_dir_all(&dir);
    if std::env::var_os("POUNCE_TIMING").is_some() {
        println!("a frame: median {:.2} ms, 95 % {:.2} ms, worst {:.2} ms", at(0.5), at(0.95), at(1.0));
        assert!(at(0.95) < 8.3, "frames are dropped at 120 Hz: {:.2} ms", at(0.95));
    }
}

/// A decoder that fails for a while (the system's do, when many are asked) costs time, not the picture: it comes when it works again. One that
/// never works is asked seldom, not every frame.
#[cfg(debug_assertions)]
#[test]
fn a_picture_that_failed_is_tried_again() {
    let Some(file) = files().first().map(|f| f.canonicalize().unwrap()) else { return };
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    own_cache();
    let info = pn_media::probe(&file).unwrap();
    let dir = std::env::temp_dir().join(format!("pn-fill-again-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.mp4");
    std::fs::copy(&file, &f).unwrap();
    let mut p = Project { next_id: 1, name: "Again".into(), ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: f.to_string_lossy().into_owned(), info, ..Default::default() });
    let c = Clip { id: p.new_id(), media: m, name: "c".into(), dur: R.from_frame(50), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], height: 60.0, ..Default::default() };
    let s = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = s;
    film::forget();
    let bad = { let f = f.clone(); pn_media::inject::rule(move |p, _| (p == f).then_some(-12909)) };
    pn_media::inject::set_patience(Some(Duration::from_millis(5)));
    let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
    sh.s.page = Page::Edit;
    let mut h = Headless::new(1728.0, 1117.0, 1.0);
    h.platform().inset = 84.0;
    film::counts(true);
    let run = |sh: &mut Shell, h: &mut Headless, until: &dyn Fn(film::Counts) -> bool, most: f32| {
        let t = Instant::now();
        while !until(film::counts(false)) && t.elapsed().as_secs_f32() < most {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        film::counts(false)
    };
    let c = run(&mut sh, &mut h, &|c| c.failed > 0, 60.0);
    assert!(c.failed > 0 && c.decoded == 0, "nothing failed: the test tests nothing: {c:?}");
    // it goes on failing: not asked every frame
    let before = c.failed;
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        std::thread::sleep(Duration::from_millis(4));
    }
    let c = film::counts(false);
    assert!(c.failed - before <= 4 * c.most_lookups, "asked again and again: {c:?}, {before} before");
    // and works again
    drop(bad);
    let c = run(&mut sh, &mut h, &|c| c.decoded > 0 && c.missing == 0, 30.0);
    pn_media::inject::set_patience(None);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(c.decoded > 0 && c.missing == 0, "the picture never came: {c:?}");
}
