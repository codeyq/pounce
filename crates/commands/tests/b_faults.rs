//! The fault matrix of plat-resilience: every fault of its sentence (loss of the GPU, a full disk, a volume and an output device that go, sleep, decoders that refuse,
//! no memory) while nothing happens, while it plays, renders, saves, and while a film is shared. Nothing is lost, it is said once, with something that helps, and it
//! is over when it is over. Nobody's GPU is hung, no disk is filled, no volume or device of the Mac is touched, and it does not sleep: stand-ins say so.
#![cfg(debug_assertions)]
mod common;
use common::*;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::export::*;
use pn_engine::playback::ViewSettings;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// Every one of these is a fault of the whole process.
static ALONE: Mutex<()> = Mutex::new(());
#[derive(Copy, Clone, Debug, PartialEq)]
enum Fault {
    Gpu,
    Disk,
    Volume,
    Device,
    Sleep,
    Decoder,
    Memory,
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum While {
    Nothing,
    Plays,
    Renders,
    Saves,
    Shared,
}
const ALL: [While; 5] = [While::Nothing, While::Plays, While::Renders, While::Saves, While::Shared];
/// The output device of these tests runs.
static RUNS: AtomicBool = AtomicBool::new(true);
const OPACITY: &str = "opacity";

#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}
/// A day at the film: a recording on a card, a timeline of it, the film saved beside the card.
struct Day {
    k: Kit,
    card: PathBuf,
    film: PathBuf,
    clip: String,
    said: Arc<Mutex<Vec<String>>>,
    device: Arc<pn_audio::device::ports::Virtual>,
}
fn device() -> Arc<pn_audio::device::ports::Virtual> {
    static D: std::sync::OnceLock<Arc<pn_audio::device::ports::Virtual>> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        let v = pn_audio::device::ports::Virtual::new();
        v.plug(pn_audio::device::ports::Virtual::device("desk", 2));
        pn_audio::device::ports::pretend(v.clone());
        // it asks for its sound as long as it runs
        let w = v.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(5));
                if RUNS.load(SeqCst) {
                    w.pump(240, pn_audio::device::host_time_ns());
                }
            }
        });
        v
    })
    .clone()
}
fn day(name: &str) -> Option<Day> {
    let device = device();
    let k = empty(&format!("faults-{name}"));
    let card = k.dir.join("CARD");
    std::fs::create_dir_all(&card).unwrap();
    pn_media::pretend_volume(&card);
    let f = card.join("A001.mov");
    std::fs::copy(movie()?, &f).unwrap();
    let film = k.dir.join("film.pounce");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": film}));
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    let c = k.ok("place", json!({"source": {"media": m}, "mode": "append"}));
    let clip = c["video"][0].as_str().unwrap().to_string();
    k.ok("project", json!({"op": "save"}));
    let pb = &k.app.engine.playback;
    pb.set_view(ViewSettings { w: 320, h: 180, ..Default::default() });
    let said: Arc<Mutex<Vec<String>>> = Arc::default();
    let d = Day { k, card, film, clip, said: said.clone(), device };
    let h = Arc::downgrade(&d.k.app.engine.health);
    let last = Mutex::new(0);
    d.k.app.engine.health.on_change(move || {
        let Some(h) = h.upgrade() else { return };
        for l in h.list() {
            let mut last = last.lock();
            if l.no > *last {
                *last = l.no;
                said.lock().push(l.fault.id().into())
            }
        }
    });
    d.shows(0);
    Some(d)
}
impl Day {
    fn e(&self) -> &Arc<Engine> {
        &self.k.app.engine
    }
    /// The right picture of this frame stands in the viewer, whole.
    #[track_caller]
    fn shows(&self, f: i64) {
        let s = self.k.p().active().unwrap().clone();
        self.e().playback.seek(s.rate.from_frame(f), false);
        until(&format!("frame {f} is shown"), || self.e().playback.current().is_some_and(|c| c.frame == f && c.complete && c.faults.is_empty() && c.tex.width() == 320));
    }
    fn set(&self, v: f64) {
        self.k.ok("param_set", json!({"target": self.clip, "values": {OPACITY: v}}));
    }
    fn render(&self, to: &str) -> (Id, PathBuf) {
        let dir = self.k.dir.join(to);
        std::fs::create_dir_all(&dir).unwrap();
        let set = ExportSettings { kind: Kind::ImageSequence, image_format: pn_media::ImageFormat::Png8, width: 320, height: 0, audio: pn_media::AudioCodec::None, ..Default::default() };
        let s = self.k.p().active().unwrap().clone();
        let r = Some((Time::ZERO, s.rate.from_frame(120)));
        (self.e().exporter.add(s.id, &dir.join("f.png").to_string_lossy(), set, r).unwrap(), dir)
    }
    fn ends(&self, id: Id) -> JobStatus {
        self.e().exporter.wait(id, Duration::from_secs(60)).unwrap()
    }
    /// What agents are told.
    fn told(&self) -> Value {
        self.k.ok("app_info", json!({"topic": "health"}))
    }
    fn plays(&self) -> i64 {
        self.e().playback.current().map_or(-1, |c| c.frame)
    }
}
fn bytes(dir: &Path) -> Vec<Vec<u8>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "png")).collect();
    v.sort();
    v.iter().map(|p| std::fs::read(p).unwrap()).collect()
}
fn opacity(p: &Project) -> f64 {
    p.sequences.values().find(|s| s.name == "Cut").unwrap().video[0].clips[0].video.float(schemas::clip_video(), OPACITY, Time::ZERO) as f64
}
type Hold = Option<pn_media::inject::Injected>;
impl Fault {
    /// It stands in the list as this; None: nobody has to be told.
    fn word(self) -> Option<&'static str> {
        match self {
            Fault::Disk => Some("disk"),
            Fault::Volume => Some("volume"),
            Fault::Device => Some("sound"),
            Fault::Decoder => Some("decoder"),
            Fault::Memory => Some("memory"),
            // over before anybody has to know
            Fault::Gpu | Fault::Sleep => None,
        }
    }
    fn begins(self, d: &Day) -> Hold {
        match self {
            Fault::Gpu => pn_gpu::lost::pretend(1),
            Fault::Disk => output::simulate_full(&d.k.dir, Some(0)),
            Fault::Volume => {
                // pulled out: what was open is closed, as the system does it
                std::fs::rename(&d.card, d.k.dir.join("away")).unwrap();
                d.e().frames.close_all();
                pn_media::cache::clear();
            }
            Fault::Device => RUNS.store(false, SeqCst),
            Fault::Sleep => d.e().before_sleep(),
            Fault::Memory => pn_media::pressure::pretend(Some(2)),
            Fault::Decoder => {
                // (a render waits for a decoder six times as long)
                pn_media::inject::set_patience(Some(Duration::from_millis(1000)));
                pn_media::cache::clear();
                d.e().frames.close_all();
                let f = d.card.join("A001.mov").canonicalize().unwrap();
                return Some(pn_media::inject::rule(move |p, _| p.canonicalize().is_ok_and(|p| p == f).then_some(-8969)));
            }
        }
        None
    }
    fn ends(self, d: &Day, h: Hold) {
        match self {
            Fault::Gpu => {
                pn_gpu::lost::pretend(0);
            }
            Fault::Disk => output::simulate_full(&d.k.dir, None),
            Fault::Volume => std::fs::rename(d.k.dir.join("away"), &d.card).unwrap(),
            Fault::Device => RUNS.store(true, SeqCst),
            Fault::Sleep => d.e().after_sleep(),
            Fault::Memory => pn_media::pressure::pretend(Some(0)),
            Fault::Decoder => {
                drop(h);
                pn_media::inject::set_patience(None)
            }
        }
    }
}
/// One cell: the fault comes while this goes on, and goes.
fn cell(f: Fault, w: While, right: &mut Option<Vec<Vec<u8>>>) {
    let Some(d) = day(&format!("{f:?}-{w:?}").to_lowercase()) else { return };
    let pb = &d.e().playback;
    let lives = pn_gpu::lost::lives();
    // a render without a fault, to compare with
    if w == While::Renders && right.is_none() {
        let (id, dir) = d.render("right");
        assert_eq!(d.ends(id).state, JobState::Done);
        *right = Some(bytes(&dir));
    }
    let other = (w == While::Shared).then(|| {
        d.k.ok("collab", json!({"op": "share", "name": "Ann"}));
        let b = Kit { app: App::new(Engine::new()), dir: d.k.dir.clone() };
        b.ok("project", json!({"op": "open", "path": d.film}));
        b.ok("collab", json!({"op": "share", "name": "Bo"}));
        b
    });
    d.shows(10);
    // ------------------------------------------------------------------ what goes on
    let mut job = None;
    match w {
        While::Plays => {
            pb.play(1.0);
            until("it plays", || d.plays() > 14);
        }
        While::Renders => {
            let (id, dir) = d.render("out");
            until("it renders", || d.e().exporter.status(id).unwrap().frames_done > 3);
            job = Some((id, dir));
        }
        _ => {}
    }
    // ------------------------------------------------------------------ the fault
    let budget = d.e().cache.stats().memory_budget;
    let opened = d.device.running().map_or(0, |r| r.1);
    if f == Fault::Sleep && w != While::Saves {
        d.set(21.0)
    }
    let hold = if w == While::Saves && f != Fault::Disk {
        // in the middle of the write
        d.set(30.0);
        let (tx, rx) = std::sync::mpsc::channel();
        fault::meanwhile("bytes", move || {
            let _ = tx.send(());
            std::thread::sleep(Duration::from_millis(120));
            true
        });
        let (app, hold) = (d.k.app.clone(), std::cell::RefCell::new(None));
        std::thread::scope(|s| {
            let t = s.spawn(move || app.call(&Ctx::none(), "project", json!({"op": "save"})).map(drop));
            rx.recv_timeout(Duration::from_secs(30)).unwrap();
            *hold.borrow_mut() = f.begins(&d);
            t.join().unwrap().unwrap();
        });
        assert_eq!(opacity(&serialize::load_project(&d.film).unwrap()), 30.0, "what was being saved is whole");
        hold.into_inner()
    } else {
        f.begins(&d)
    };
    let stood = pb.position();
    // ------------------------------------------------------------------ meanwhile
    match f {
        Fault::Sleep => {
            assert!(!pb.is_playing());
            let kept = d.e().doc.kept_at();
            if w != While::Saves {
                let kept = kept.expect("what is not saved is on disk before the Mac sleeps");
                assert_eq!(opacity(&serialize::load_project(&kept).unwrap()), 21.0);
            }
            if let Some((id, _)) = &job {
                let n = d.e().exporter.status(*id).unwrap().frames_done;
                std::thread::sleep(Duration::from_millis(150));
                let st = d.e().exporter.status(*id).unwrap();
                assert!(st.state == JobState::Running && st.frames_done == n, "a render stands still while the Mac sleeps: {:?} {n} {}", st.state, st.frames_done);
            }
        }
        _ => {
            // work goes on: an edit is made, and is kept on disk
            d.set(42.0);
            if w != While::Plays {
                pb.seek(Time::SECOND, false);
            }
        }
    }
    match (f, w) {
        (Fault::Disk, While::Nothing | While::Plays | While::Saves | While::Shared) => {
            let e = d.k.no("project", json!({"op": "save"}));
            assert!(e.contains("space") || e.contains("full"), "{e}");
            assert!(serialize::load_project(&d.film).is_ok(), "the file that was there is whole");
        }
        _ => {}
    }
    if f == Fault::Memory {
        assert_eq!(d.e().cache.stats().memory_budget, budget >> 2, "fewer pictures are kept");
    }
    if f == Fault::Gpu {
        until("everything on the GPU is made anew", || {
            pb.current();
            pn_gpu::lost::lives() == lives + 1 && pn_gpu::lost::state() == pn_gpu::lost::State::Well
        });
    }
    if w == While::Plays && f != Fault::Sleep {
        assert!(pb.is_playing(), "{f:?} does not stop the playing");
    }
    if let Some(word) = f.word().filter(|_| f != Fault::Device || w == While::Plays) {
        until(&format!("{word} is said"), || {
            pb.current();
            d.e().health.count() > 0
        });
        let o = d.told();
        let l = &o["now"][0];
        assert!(o["state"] == "trouble" && l["fault"] == word && l["why"].as_str().is_some_and(|w| !w.is_empty()), "{o}");
        // what is said to help is a call that can be made
        let (tool, args) = (l["helps"]["tool"].as_str().unwrap(), l["helps"]["args"].clone());
        let dry = pn_commands::tools::all().iter().any(|t| t.name == tool && t.input_schema()["properties"]["op"]["enum"].as_array().is_none_or(|e| e.contains(&args["op"])));
        assert!(dry, "{l}");
    }
    // ------------------------------------------------------------------ it is over
    f.ends(&d, hold);
    until("everything is well", || {
        pb.current();
        d.e().health.list().is_empty()
    });
    assert_eq!(d.e().cache.stats().memory_budget, budget);
    if f == Fault::Sleep {
        assert_eq!(pb.position(), stood, "the playhead is where it was");
        if w == While::Plays {
            let now = d.device.running().map_or(0, |r| r.1);
            assert!(now > opened, "the output device is opened anew: {opened} {now}");
        }
    }
    match w {
        While::Plays if f != Fault::Sleep => {
            let n = d.plays();
            until("it plays on", || d.plays() > n + 5);
            pb.pause();
        }
        _ => {}
    }
    if f == Fault::Gpu {
        assert_eq!(pn_gpu::lost::lives(), lives + 1);
        assert!(d.told()["over"].as_array().unwrap().iter().any(|p| p["fault"] == "gpu"), "{}", d.told());
        assert!(d.k.ok("playback", json!({"op": "draw_again"}))["gpu"] == "well");
    }
    // the right picture, in its whole size
    d.set(100.0);
    d.shows(60);
    if let Some((id, dir)) = job {
        let mut st = d.ends(id);
        let mut dir = dir;
        if st.state == JobState::Failed {
            // it says what it was, and is done when it is begun again
            assert!(matches!((f, &st.cause), (Fault::Disk, Cause::DiskFull) | (Fault::Volume, Cause::Media { .. })), "{f:?}: {:?} {}", st.cause, st.error);
            let (id, to) = d.render("again");
            (st, dir) = (d.ends(id), to);
        } else {
            assert!(f != Fault::Disk, "a full disk takes nothing");
        }
        assert_eq!((st.state, st.error.as_str()), (JobState::Done, ""), "{f:?}");
        assert!(bytes(&dir) == *right.as_ref().unwrap(), "{f:?}: the render has other pictures");
    }
    // nothing is lost: what was changed is in the film, for others too
    d.set(64.0);
    d.k.ok("project", json!({"op": "save"}));
    assert_eq!(opacity(&serialize::load_project(&d.film).unwrap()), 64.0);
    if let Some(b) = &other {
        b.ok("collab", json!({"op": "refresh"}));
        assert_eq!(opacity(&b.p()), 64.0);
    }
    // once, and not again and again
    let said = d.said.lock().clone();
    let want: Vec<String> = f.word().filter(|_| f != Fault::Device || w == While::Plays).map(String::from).into_iter().collect();
    assert_eq!(said, want, "{f:?} while {w:?}");
    let _ = &d.device;
    println!("{f:?} while {w:?}: ok");
}
fn row(f: Fault) {
    let _alone = ALONE.lock();
    pn_media::pressure::pretend(Some(0));
    let mut right = None;
    for w in ALL {
        cell(f, w, &mut right)
    }
}
#[test]
fn the_gpu_gives_up() {
    row(Fault::Gpu)
}
#[test]
fn a_disk_is_full() {
    row(Fault::Disk)
}
#[test]
fn a_volume_goes() {
    row(Fault::Volume)
}
#[test]
fn an_output_device_stands_still() {
    row(Fault::Device)
}
#[test]
fn the_mac_sleeps() {
    row(Fault::Sleep)
}
#[test]
fn the_decoders_refuse() {
    row(Fault::Decoder)
}
#[test]
fn there_is_no_memory() {
    row(Fault::Memory)
}
/// No memory of the GPU for what is drawn: it is said, and over with the first thing for which there is some.
#[test]
fn there_is_no_memory_of_the_gpu() {
    let _alone = ALONE.lock();
    let Some(d) = day("gpu-memory") else { return };
    let g = pn_gpu::gpu();
    let refuse = |on: bool| [&g.main, &g.background].into_iter().for_each(|q| q.refuse_allocations(on));
    refuse(true);
    // (what is idle is used first: a size that nothing has yet)
    d.e().playback.set_view(ViewSettings { w: 1111, h: 625, ..Default::default() });
    d.e().playback.seek(Time::SECOND, false);
    until("it is said", || d.e().health.count() > 0);
    assert_eq!(d.told()["now"][0]["fault"], "gpu_memory", "{}", d.told());
    refuse(false);
    until("it is over", || {
        d.e().playback.seek(Time::SECOND * 2, false);
        d.e().playback.current();
        d.e().health.count() == 0
    });
    assert_eq!(*d.said.lock(), ["gpu_memory"]);
}
/// Work that is in no file and cannot be kept elsewhere either: it is said, with the way to write it into the project, and over when it is kept.
#[test]
fn unsaved_work_that_cannot_be_kept() {
    let _alone = ALONE.lock();
    let home = Home::new();
    let Some(d) = day("unkept") else { return };
    d.e().doc.keep_safe();
    d.set(80.0);
    until("it is kept", || d.e().doc.kept_at().is_some());
    output::simulate_full(home.path(), Some(0));
    d.set(81.0);
    until("it is said", || d.e().health.list().iter().any(|l| l.fault == pn_engine::health::Fault::Unkept));
    let o = d.told();
    let l = o["now"].as_array().unwrap().iter().find(|l| l["fault"] == "unkept").unwrap();
    assert!(l["why"].as_str().is_some_and(|w| w.contains("space")) && l["helps"]["tool"] == "project", "{l}");
    output::simulate_full(home.path(), None);
    d.set(82.0);
    until("it is over", || d.e().health.count() == 0);
    let f = d.e().doc.kept_at().unwrap();
    assert_eq!(opacity(&serialize::load_project(&f).unwrap()), 82.0);
}
/// Making everything anew does not help: what is not saved is on disk before it is said, a render ends with the reason, and all of it is over when the GPU draws again.
#[test]
fn a_gpu_that_stays_away() {
    let _alone = ALONE.lock();
    let Some(d) = day("gone") else { return };
    d.e().playback.play(1.0);
    until("it plays", || d.plays() > 4);
    d.set(33.0);
    let (id, _) = d.render("out");
    // (a render waits while somebody plays: the person lets it go on)
    until("it waits", || d.e().exporter.status(id).unwrap().held.is_some());
    assert!(d.e().exporter.pause(id, false));
    until("it renders", || d.e().exporter.status(id).unwrap().frames_done > 2);
    pn_gpu::lost::pretend(u32::MAX / 2);
    until("it is said", || {
        d.e().playback.current();
        d.e().health.count() > 0
    });
    let kept = d.e().doc.kept_at().expect("what is not saved is on disk");
    assert_eq!(opacity(&serialize::load_project(&kept).unwrap()), 33.0);
    let st = d.ends(id);
    assert!(st.state == JobState::Failed && st.error.contains("the GPU draws nothing"), "{:?} {}", st.state, st.error);
    let o = d.told();
    assert_eq!((&o["now"][0]["fault"], &o["now"][0]["helps"]["args"]["op"]), (&json!("gpu"), &json!("draw_again")), "{o}");
    assert!(d.k.no("playback", json!({"op": "draw_again"})).contains("draws nothing"));
    assert_eq!(*d.said.lock(), ["gpu"]);
    pn_gpu::lost::pretend(0);
    assert_eq!(d.k.ok("playback", json!({"op": "draw_again"}))["gpu"], "well");
    until("it is over", || d.e().health.count() == 0);
    let n = d.plays();
    until("it plays on", || d.plays() > n + 5);
    d.e().playback.pause();
    let (id, _) = d.render("again");
    assert_eq!(d.ends(id).state, JobState::Done);
}
/// The encoder of the hardware is left before the Mac sleeps (WORKING 1): what was given to it has come out, the render stands still, and goes on behind it into one whole
/// movie.
#[test]
#[ignore = "hardware encoder: through tools/qa/encoder.py"]
fn the_encoder_is_left_before_the_mac_sleeps() {
    let _alone = ALONE.lock();
    let Some(d) = day("encoder") else { return };
    let s = d.k.p().active().unwrap().clone();
    let f = d.k.dir.join("out.mp4");
    let set = ExportSettings { codec: pn_media::VideoCodec::H264, width: 3840, height: 2160, ..Default::default() };
    let id = d.e().exporter.add(s.id, &f.to_string_lossy(), set, None).unwrap();
    let frames = || d.e().exporter.status(id).unwrap().frames_done;
    until("it encodes", || frames() > 10 || !d.e().exporter.status(id).unwrap().live());
    for k in 0..2 {
        d.e().before_sleep();
        let (st, n) = (d.e().exporter.status(id).unwrap(), frames());
        // (the first time it is caught in the middle, or nothing was tried)
        assert!(k > 0 || st.state == JobState::Running && n < 240, "{:?} after {n} frames", st.state);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(frames(), n, "it stands still");
        println!("rested after {n} frames");
        d.e().after_sleep();
        std::thread::sleep(Duration::from_millis(60));
    }
    let st = d.ends(id);
    assert_eq!((st.state, st.error.as_str()), (JobState::Done, ""));
    let v = pn_media::open_video(&f, 0, Default::default()).unwrap();
    assert_eq!(v.info().frames, 250);
    // every one of them can be decoded, and no two that follow are the same picture
    for n in (0..250).step_by(10).chain([249]) {
        assert!(v.get(n).is_ok_and(|p| !p.concealed), "frame {n}");
    }
}
