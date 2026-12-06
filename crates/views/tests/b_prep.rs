//! From the card to the first cut, in the window: a word on a sign is found by typing it, the playhead stands there and the box lies on it; every recording of the moment
//! plays beside the others; photos come from the photo library of the system (a stand-in here) through the checks of an ingest.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::seen::{Place, Seen, Sight, What};
use pn_model::*;
use pn_ui::core::Picked;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Id = pn_base::Id;
const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Rig {
    fn new(p: Project, page: Page) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("b-prep-{}-{:x}", std::process::id(), Instant::now().elapsed().as_nanos() as u64 ^ &_home as *const _ as u64));
        std::fs::create_dir_all(&dir).unwrap();
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = page;
        let h = Headless::new(2900.0, 2400.0, 1.0);
        let mut r = Rig { sh, h, dir, _home };
        r.settle();
        r
    }
    fn frames(&mut self, n: usize) {
        let Rig { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn settle(&mut self) {
        self.frames(4);
        let Rig { sh, h, .. } = self;
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn go(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, ok: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !ok(self) {
            assert!(Instant::now() < end, "{what}: {:?}", self.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
            self.frames(1);
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    #[track_caller]
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.settle();
        o
    }
    /// What lies over the source: boxes with what is looked for in brackets.
    fn boxes(&self) -> String {
        let all: Vec<(String, String)> = self.h.tree().nodes.iter().filter(|n| n.path.ends_with("/seen")).map(|n| (n.path.clone(), n.value.clone())).collect();
        all.iter().find(|n| !n.1.is_empty()).map(|n| n.1.clone()).unwrap_or_else(|| format!("none of {all:?}"))
    }
    fn shot(&mut self, name: &str) {
        if let Ok(d) = std::env::var("POUNCE_SHOTS") {
            self.h.save_png(format!("{d}/b_prep-{name}.png")).unwrap();
        }
    }
}
impl Drop for Rig {
    /// The folder of its own name that it made.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// The done of ai-ocr-objects, by hand: typed into the search of the pool it is the one recording that has it; chosen, the source stands where it is seen first, with its
/// box marked; the others are there with a switch; the Inspector has every place, and a press goes there.
#[test]
fn a_word_is_typed_and_the_playhead_stands_at_its_box() {
    let mut r = Rig::new(Project { name: "T".into(), next_id: 100, ..Default::default() }, Page::Media);
    let (Some(one), Some(two)) = (film(&r.dir, "coast.mov", "10:00:00:00", 0, 40), film(&r.dir, "dunes.mov", "11:00:00:00", 90, 4)) else { return };
    r.call("media_import", json!({"paths": [one, two]}));
    let one = r.p().media.values().find(|m| m.name == "coast.mov").unwrap().id;
    let s = |a: i64, b: i64, text: &str, x: f32| Sight { from: R.from_frame(a), to: R.from_frame(b), text: text.into(), sure: 0.9, places: vec![Place { t: R.from_frame(a), at: [x, 0.25, 0.25, 0.1] }] };
    let text = Seen { sights: vec![s(50, 120, "禁止停车", 0.1), s(200, 260, "LIGHTHOUSE", 0.5), s(210, 230, "EXIT", 0.2), s(600, 640, "LIGHTHOUSE", 0.1)], ..Default::default() };
    let things = Seen { kind: What::Things, sights: vec![s(0, 900, "dog, animal", 0.7)], ..Default::default() };
    r.sh.s.app.engine.doc.edit("seen", "", |p| Ok(p.media_mut(one)?.seen = vec![Arc::new(text), Arc::new(things)])).unwrap();
    r.settle();
    let items = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.label.ends_with(".mov") && n.path.contains("pool/")).map(|n| n.label.to_string()).collect::<std::collections::BTreeSet<_>>();
    r.go("set pool/tools/search lighthouse");
    assert_eq!(items(&r).into_iter().collect::<Vec<_>>(), ["coast.mov"], "{}", r.h.dump());
    r.go("click coast.mov");
    assert_eq!(r.sh.s.source.media, one);
    let at = |r: &Rig| R.to_frame(r.sh.s.app.engine.source.position());
    assert_eq!(at(&r), 200);
    let boxes = |r: &Rig| r.boxes();
    assert_eq!(boxes(&r), "[LIGHTHOUSE] | dog, animal");
    r.shot("sign");
    // only what is looked for, with the switch off
    r.h.ui.run("viewer.seen");
    r.settle();
    assert_eq!(boxes(&r), "[LIGHTHOUSE]");
    r.h.ui.run("viewer.seen");
    r.settle();
    // the Inspector has the places of what is looked for
    let places = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("seen/seen") && n.label.contains(':')).map(|n| n.path.clone()).collect::<Vec<_>>();
    assert_eq!(places(&r).len(), 2, "{}", r.h.dump());
    let second = places(&r)[1].clone();
    r.go(&format!("click {second}"));
    assert_eq!((at(&r), boxes(&r).as_str()), (600, "[LIGHTHOUSE] | dog, animal"));
    // in Chinese, and what it is of
    for (q, want) in [("停车", 50), ("seen:exit", 210), ("狗", 0)] {
        r.go("set pool/tools/search \"\"");
        r.go("click dunes.mov");
        r.go(&format!("set pool/tools/search {q}"));
        r.go("click coast.mov");
        assert_eq!(at(&r), want, "{q}");
    }
    // without a search it is where it was left, and everything of the moment has its box
    r.go("set pool/tools/search \"\"");
    assert_eq!(boxes(&r), "dog, animal");
}
/// Photos of the system's library go through the ingest: copied, proven, imported, and what was lent for it is gone. What could not be read is said. Nobody picks: nothing.
#[test]
fn photos_come_through_the_checks_of_an_ingest() {
    let mut r = Rig::new(Project { name: "T".into(), next_id: 100, ..Default::default() }, Page::Media);
    let (from, to) = (r.dir.join("library"), r.dir.join("Disk"));
    [&from, &to].into_iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
    let wav = |f: &PathBuf| drop(pn_audio::offline::write_wav(f, 48_000, 1, 16, &vec![0.1; 48_000]).unwrap());
    let mut pick = Picked::new().unwrap();
    for (i, n) in ["IMG_0001.wav", "IMG_0001.wav"].into_iter().enumerate() {
        let f = from.join(format!("{i}.tmp"));
        wav(&f);
        std::fs::write(&f, [std::fs::read(&f).unwrap(), vec![i as u8; 8]].concat()).unwrap();
        pick.take(&f, n).unwrap();
        assert!(!f.exists(), "taken, not copied: it is gone when it is not taken");
    }
    pick.failed.push("IMG_0002: it is not on this Mac".into());
    let lent: Vec<PathBuf> = pick.files.clone();
    assert!(lent.iter().all(|f| f.is_file()) && lent[0] != lent[1], "{lent:?}");
    r.h.platform().photo_answers.push_back(pick);
    // the first time it asks where to
    r.h.platform().open_answers.push_back(vec![to.clone()]);
    r.h.ui.run("media.photos");
    r.until("the photos in the project", |r| r.p().media.len() == 2);
    r.until("the copy is over", |r| r.sh.s.media.copying.as_ref().is_none_or(|t| t.state() != pn_views::tasks::TaskState::Running));
    assert!(r.p().media.values().all(|m| m.path.starts_with(&*to.to_string_lossy())), "{:?}", r.p().media.values().map(|m| m.path.clone()).collect::<Vec<_>>());
    assert!(r.sh.s.notices.iter().any(|n| n.text.contains("1 could not be read") && n.text.contains("IMG_0002")) || r.h.tree().nodes.iter().any(|n| n.label.contains("IMG_0002")), "{}", r.h.dump());
    r.until("what was lent is gone", |_| lent.iter().all(|f| !f.exists()) && !lent[0].parent().unwrap().exists());
    // a list of checksums lies beside the copies
    assert!(pn_engine::walk::walk(&to, Default::default(), &|_| true, &|| false).found.iter().any(|f| f.rel.to_string_lossy().ends_with(".mhl")));
    // nobody picked anything
    r.h.ui.run("media.photos");
    r.settle();
    assert_eq!((r.p().media.len(), r.h.platform().log.iter().filter(|l| *l == "pick_photos").count()), (2, 2));
}
/// How bright the tiles of the synced angles are, and a number for what is in them.
fn tiles_seen(r: &mut Rig) -> Vec<(f32, u64)> {
    let at: Vec<_> = r.h.tree().nodes.iter().filter(|n| n.path.contains("/synced.") && n.label.ends_with(".mov")).map(|n| n.rect).collect();
    let (px, w) = (r.h.pixels().unwrap(), r.h.pixel_size().0 as usize);
    let one = |b: &pn_base::Rect| {
        let (mut sum, mut h, mut n) = (0u64, 7u64, 0u64);
        for y in (b.y as usize + 40..(b.y + b.h) as usize - 8).step_by(5) {
            for x in (b.x as usize + 8..(b.x + b.w) as usize - 8).step_by(5) {
                let v = px[(y * w + x) * 4 + 1] as u64;
                (sum, h, n) = (sum + v, (h ^ v).wrapping_mul(0x100000001b3), n + 1)
            }
        }
        (sum as f32 / n.max(1) as f32 / 255.0, h)
    };
    at.iter().map(one).collect()
}
/// A film with a timecode: a second of it is another colour than the next.
fn film(dir: &std::path::Path, name: &str, tc: &str, hue: u32, secs: u32) -> Option<PathBuf> {
    let f = dir.join(name);
    std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=s=640x360:r=25:d={secs},hue=h={hue}"), "-timecode", tc, "-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-pix_fmt", "yuv420p", "-threads", "4"])
        .arg(&f)
        .status()
        .is_ok_and(|s| s.success())
        .then_some(f)
}
/// fast-synced-angles: the recordings of the moment play with the programme; a press lays one on top while they do.
#[test]
fn synced_angles_play() {
    let mut r = Rig::new(Project { name: "T".into(), next_id: 100, ..Default::default() }, Page::Edit);
    let all: Vec<Option<PathBuf>> = [("a.mov", "10:00:00:00", 0, 12), ("b.mov", "09:59:57:00", 120, 12), ("c.mov", "10:00:02:00", 240, 12)].into_iter().map(|(n, t, h, d)| film(&r.dir, n, t, h, d)).collect();
    let Some(all) = all.into_iter().collect::<Option<Vec<_>>>() else { return };
    r.call("media_import", json!({"paths": all}));
    let id = |r: &Rig, n: &str| r.p().media.values().find(|m| m.name == n).unwrap().id;
    let (a, b) = (id(&r, "a.mov"), id(&r, "b.mov"));
    r.call("timeline", json!({"op": "from_media", "name": "EP", "media": [format!("media:{a}")]}));
    r.h.ui.run("viewer.synced");
    r.settle();
    let tiles = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("/synced.") && n.label.ends_with(".mov")).map(|n| (n.label.to_string(), n.value.parse::<f64>().unwrap())).collect::<Vec<_>>();
    // before c began
    assert_eq!(tiles(&r), [("a.mov".to_string(), 0.0), ("b.mov".to_string(), 3.0)]);
    let pb = r.sh.s.app.engine.playback.clone();
    pb.seek(R.from_frame(75), false);
    r.settle();
    assert_eq!(tiles(&r), [("a.mov".to_string(), 3.0), ("b.mov".to_string(), 6.0), ("c.mov".to_string(), 1.0)]);
    // standing still they are exact pictures
    let end = Instant::now() + Duration::from_secs(60);
    while !tiles_seen(&mut r).iter().all(|t| t.0 > 0.1) {
        assert!(Instant::now() < end, "{:?}", tiles_seen(&mut r));
        r.settle();
    }
    r.shot("synced");
    pb.play(1.0);
    r.until("the grid plays", |r| r.sh.panels.viewer.synced.stats().is_some_and(|s| s.angles == 3 && s.shown >= 60));
    let s = r.sh.panels.viewer.synced.stats().unwrap();
    println!("{:.1} of {:.0} pictures a second, every {}., {} late", s.fps, s.rate, s.step, s.late);
    // every one of them moves
    let (a_, t0) = (tiles_seen(&mut r), Instant::now());
    while t0.elapsed() < Duration::from_millis(400) {
        r.frames(1);
        std::thread::sleep(Duration::from_millis(8));
    }
    let b_ = tiles_seen(&mut r);
    assert!(a_.len() == 3 && a_.iter().zip(&b_).all(|(x, y)| x.0 > 0.1 && x.1 != y.1), "{a_:?} {b_:?}");
    // they say the time that they are at, together
    let t = tiles(&r);
    assert!(t.len() == 3 && (t[1].1 - t[0].1 - 3.0).abs() < 1e-3 && (t[0].1 - t[2].1 - 2.0).abs() < 1e-3 && t[0].1 > 3.5, "{t:?}");
    pb.pause();
    r.settle();
    let at = R.to_frame(pb.position());
    let path = r.h.tree().nodes.iter().find(|n| n.path.contains("/synced.") && n.label == "b.mov").map(|n| n.path.to_string()).unwrap();
    r.go(&format!("click {path}"));
    let p = r.p();
    let c = p.active().unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.media == b).cloned().expect("laid over it");
    assert_eq!((R.to_frame(c.start), R.to_frame(c.src_in)), (at, at + 75));
}
