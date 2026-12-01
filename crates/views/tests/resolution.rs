//! The resolution of playback is of playback alone (play-proxy-res): what is written is the same whatever it says, also while it plays, and also
//! when pictures of the smaller size are in every cache.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::JobState;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// Pictures with fine lines, with what works by the size of the picture (blur, sharpening, a title with a shadow), and a recording.
    fn new(name: &str) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-resolution-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::new(Engine::new());
        let call = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "film", "discard": true}));
        call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
        // (ProRes: the codec that is read smaller for playback)
        let kit = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-24-prores.mov");
        if kit.exists() {
            let m = call("media_import", json!({"paths": [kit.canonicalize().unwrap()]}))["imported"][0]["id"].clone();
            call("place", json!({"source": {"media": m, "in": "0f", "out": "8f"}, "mode": "append"}));
        } else {
            eprintln!("media/kit is missing: without a recording");
            call("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "8f"}, "mode": "append"}));
        }
        let g = call("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "8f"}, "mode": "append"}));
        let clip = g["video"][0].as_str().unwrap().to_string();
        call("fx", json!({"op": "add", "clips": [clip], "type": "gaussian_blur"}));
        call("fx", json!({"op": "add", "clips": [clip], "type": "sharpen"}));
        call("title", json!({"op": "add", "text": "Fine lines", "at": "0f", "dur": "16f"}));
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 2.0), dir, _home };
        r.steps(10);
        r
    }
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    fn call(&self, t: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json
    }
    /// The command of the window with the level behind it.
    fn resolution(&mut self, level: &str) {
        let Rig { sh, h, .. } = self;
        pn_views::palette::run_with(&mut sh.s, &mut h.ui, "play.resolution", level).unwrap();
        self.steps(6);
    }
    /// Size of the picture that the viewer shows.
    fn size(&self) -> (u32, u32) {
        let v = self.sh.s.app.engine.playback.view();
        (v.w, v.h)
    }
    /// Plays it from the beginning to the end: its pictures are in the caches.
    fn play(&mut self) {
        self.sh.s.playback().seek(Time::ZERO, false);
        self.steps(4);
        self.h.ui.run("play.toggle");
        let end = Instant::now() + Duration::from_secs(60);
        while self.sh.s.playback().position() < FrameRate::new(25, 1).from_frame(14) {
            assert!(Instant::now() < end, "it did not play: {:?}", self.sh.s.playback().position());
            self.steps(1);
        }
    }
    /// The pictures of an export, in the order of their names; of a frame that is saved; of a still.
    fn written(&mut self, name: &str) -> Vec<(String, Vec<u8>)> {
        let d = self.dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        let j = self.call("render", json!({"op": "add", "start": true, "path": d.join("f.png"), "settings": {"kind": "image_sequence", "image_format": "png8"}}));
        let id = pn_commands::id_of(&j["job"]).unwrap_or_else(|| panic!("{j}"));
        let ex = self.sh.s.app.engine.exporter.clone();
        let end = Instant::now() + Duration::from_secs(120);
        // the window goes on meanwhile
        while !ex.status(id).is_some_and(|s| !matches!(s.state, JobState::Queued | JobState::Running)) {
            assert!(Instant::now() < end, "{:?}", ex.status(id));
            self.steps(1);
        }
        self.call("frame_save", json!({"op": "frame", "path": d.join("one.png"), "at": "3f"}));
        self.call("still_export", json!({"op": "times", "at": ["11f"], "folder": d, "name": "still"}));
        files(&d)
    }
}
fn files(d: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect();
    v.sort();
    v
}
#[test]
fn what_is_written_is_the_same_whatever_playback_shows() {
    let mut r = Rig::new("same");
    r.resolution("full");
    let whole = r.size();
    let want = r.written("full");
    assert!(want.len() == 18 && want.iter().all(|f| f.1.starts_with(b"\x89PNG")), "{:?}", want.iter().map(|f| (&f.0, f.1.len())).collect::<Vec<_>>());
    // a fresh engine whose first pictures are quarters
    let mut r = Rig::new("quarter");
    r.resolution("quarter");
    r.play();
    let seen = r.size();
    assert!(seen.0 * 4 <= whole.0 + 4 && seen.1 * 4 <= whole.1 + 4, "{seen:?} of {whole:?}: the test tests nothing");
    // while it plays at a quarter, and at half when it stands
    let got = r.written("quarter");
    r.resolution("half");
    r.play();
    let half = r.written("half");
    for (level, got) in [("quarter", got), ("half", half)] {
        assert_eq!(got.len(), want.len(), "{level}");
        for (a, b) in want.iter().zip(&got) {
            assert!(a.0 == b.0 && a.1 == b.1, "{level}: {} is another picture ({} bytes, {} at full)", a.0, b.1.len(), a.1.len());
        }
    }
}
/// Frames that were not shown in time are counted where playback is: a point in the viewer's header, amber while it goes on, with the number; the number below
/// in the status, with what can be done (play-perf-mode).
#[test]
fn dropped_frames_are_seen() {
    let mut r = Rig::new("drops");
    r.resolution("full");
    // (the point of the viewer says the number in words; that of the status has it as its value)
    let point = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.label.starts_with("Dropped ") && n.label.ends_with(" frames")).map(|n| (n.rect, n.label.clone(), n.value.clone()));
    let status = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("/dropped") && n.label.starts_with("Dropped") && !n.label.ends_with(" frames")).map(|n| (n.rect, format!("{} {}", n.label, n.value)));
    let colour = |r: &mut Rig, at: pn_base::Rect| {
        let wide = r.h.pixel_size().0 as usize;
        let px = r.h.pixels().unwrap();
        let i = ((at.cy() * 2.0) as usize * wide + (at.cx() * 2.0) as usize) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let near = |c: [u8; 3], t: pn_ui::prelude::Color| [t.r, t.g, t.b].iter().zip(c).all(|(a, b)| (a * 255.0 - b as f32).abs() < 24.0);
    assert!(point(&r).is_none(), "nothing while it rests");
    let pb = r.sh.s.playback().clone();
    pb.set_loop(true);
    pb.seek(Time::ZERO, false);
    r.steps(4);
    fn until(r: &mut Rig, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !f(r) {
            assert!(Instant::now() < end, "{what}: {:?}", r.sh.s.playback().stats());
            r.steps(1);
        }
    }
    r.h.ui.run("play.toggle");
    until(&mut r, "it plays", |r| r.sh.s.playback().stats().shown > 6);
    r.steps(2);
    let (at, _, _) = point(&r).expect("a point while it plays");
    // every picture arrives a third of a second late: frames are passed over
    let began = pb.stats().dropped;
    pb.set_arrival(|t, done| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(330));
            done(t)
        });
    });
    until(&mut r, "frames are dropped", |r| r.sh.s.playback().stats().dropped > began + 4);
    r.steps(2);
    let c = colour(&mut r, at);
    assert!(near(c, r.h.ui.theme.warn), "amber while it goes on: {c:?}");
    let (_, label, value) = point(&r).unwrap();
    let n: u64 = value.parse().unwrap();
    assert!(n > 4 && n <= pb.stats().dropped && label == format!("Dropped {n} frames"), "{label}: {} in all", pb.stats().dropped);
    let (_, said) = status(&r).unwrap_or_else(|| panic!("{}", r.h.tree().nodes.iter().filter(|n| n.path.contains("dropped")).map(|n| format!("{} {} {}", n.path, n.label, n.value)).collect::<Vec<_>>().join("\n")));
    let m: u64 = said.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).next_back().unwrap_or_else(|| panic!("{said}")).parse().unwrap();
    assert!(m >= n && m <= pb.stats().dropped, "{said}: {}", pb.stats().dropped);
    // on time again: green after two seconds without a drop
    pb.set_arrival(|t, done| done(t));
    // (a busy machine drops some by itself: the point is what the count says, whatever that is)
    let (end, mut last, mut green) = (Instant::now() + Duration::from_secs(40), (pb.stats().dropped, Instant::now()), false);
    while !green && Instant::now() < end {
        r.steps(10);
        let n = pb.stats().dropped;
        if n != last.0 {
            last = (n, Instant::now());
        }
        if last.1.elapsed() > Duration::from_millis(2400) {
            let c = colour(&mut r, at);
            green = pb.stats().dropped == n && near(c, r.h.ui.theme.ok);
            assert!(green || pb.stats().dropped != n, "green again when none is dropped: {c:?} {:?}", pb.stats());
        }
    }
    println!("two seconds without a drop were seen: {green}");
    r.h.ui.run("play.toggle");
    r.steps(3);
    assert!(point(&r).is_none(), "nothing while it rests");
}
/// `play-proxy-res`: full, half and quarter are what playback is drawn in, whatever the size of the viewer; what stands is the whole picture again, in full
/// quality, and one that is played again is the smaller one again.
#[test]
fn half_and_quarter_while_it_plays_and_the_whole_when_it_stands() {
    let mut r = Rig::new("levels");
    let full = {
        r.resolution("full");
        r.steps(30);
        r.size()
    };
    assert!(full.0 > 600 && full.1 > 300, "{full:?}");
    let near = |a: u32, b: u32| (a as i64 - b as i64).abs() <= 2;
    for (level, part) in [("half", 2u32), ("quarter", 4), ("full", 1), ("half", 2)] {
        r.resolution(level);
        for pass in 0..2 {
            r.sh.s.playback().seek(Time::ZERO, false);
            r.steps(4);
            r.h.ui.run("play.toggle");
            let end = Instant::now() + Duration::from_secs(60);
            while !r.sh.s.playback().is_playing() {
                assert!(Instant::now() < end);
                r.steps(1);
            }
            r.steps(3);
            let (seen, v) = (r.size(), r.sh.s.app.engine.playback.view());
            assert!(near(seen.0, full.0 / part) && near(seen.1, full.1 / part), "{level}, pass {pass}: {seen:?} of {full:?}");
            assert_eq!(v.fewer as u32, part, "{level}: the decoder is asked for as much less");
            r.sh.s.playback().pause();
            // it stands: the whole picture, and it is there
            let end = Instant::now() + Duration::from_secs(60);
            loop {
                r.steps(2);
                let v = r.sh.s.app.engine.playback.view();
                let there = r.sh.s.playback().current().is_some_and(|f| f.complete && near(f.tex.width(), full.0) && near(f.tex.height(), full.1));
                if (v.w, v.h) == full && v.fewer == 1 && v.quality == pn_render::Quality::Normal && there {
                    break;
                }
                assert!(Instant::now() < end, "{level}: at rest it is {:?} {:?}, the picture {:?}", (v.w, v.h, v.fewer), v.quality, r.sh.s.playback().current().map(|f| (f.tex.width(), f.tex.height(), f.complete)));
            }
        }
    }
}
