//! Pictures on clips (edit-thumbs): a filmstrip of the clip, each picture of the moment that it stands at; head and tail; made again after a trim and a change
//! of speed. The recordings count their frames (media/kit/Patterns), the pictures of the window are read.
mod counter;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::timeline::film;
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
/// The counts and the folder of kept pictures are those of the process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
const SCALE: f32 = 2.0;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct T {
    sh: Shell,
    hl: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// The folder of one test, with the recording in it under a name of its own.
fn folder(name: &str) -> Option<(PathBuf, PathBuf)> {
    let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-25.mp4");
    if !kit.exists() {
        pn_base::skips::missing("media/kit");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("pn-film-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Some((dir, kit.canonicalize().unwrap()))
}
/// V1, 240 high: 11 as it is, 12 twice as fast, 13 backwards, 14 held.
fn rig(dir: PathBuf, film: &Path) -> T {
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    film::forget();
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "media_import", json!({"paths": [film]})).unwrap();
    let read = app.project().media.values().next().unwrap().clone();
    drop(app);
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    p.media.insert(7, Arc::new(MediaItem { id: 7, name: "Counter".into(), bin: 0, ..(*read).clone() }));
    let clip = |id: Id, at: i64, n: i64, src: i64| Clip { id, media: 7, name: format!("c{id}"), start: f(at), dur: f(n), src_in: f(src), ..Default::default() };
    let v = vec![clip(11, 0, 120, 20), clip(12, 120, 120, 10), clip(13, 240, 60, 40), Clip { freeze: true, ..clip(14, 300, 60, 77) }];
    let q = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: R,
        video: vec![Arc::new(Track { id: 1, kind: TrackKind::Video, height: 240.0, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() })],
        audio: vec![Arc::new(Track { id: 2, kind: TrackKind::Audio, ..Default::default() })],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let mut sh = Shell::new(App::new(e));
    sh.s.page = Page::Edit;
    let mut hl = Headless::new(1728.0, 1400.0, SCALE);
    hl.platform().inset = 72.0;
    let mut t = T { sh, hl, dir, _home };
    t.frames(4);
    t.call("speed", json!({"op": "set", "clips": ["clip:12"], "speed": 2.0}));
    t.call("speed", json!({"op": "set", "clips": ["clip:13"], "speed": 1.0, "reverse": true}));
    t.sh.s.place_playhead(f(1), false);
    t.frames(4);
    t
}
impl T {
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[track_caller]
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.frames(3);
        o
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.frames(3);
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.sh.s.app.project().active().unwrap().clip(id).unwrap().clone()
    }
    /// The view, and every picture of it made.
    fn look(&mut self, ppf: f64, origin: i64) {
        self.sh.s.tl.scale = ppf * R.fps();
        self.sh.s.tl.origin = f(origin);
        // (away from the clips: nothing is hovered)
        self.go("mouse 4 1390");
        film::counts(true);
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            self.frames(3);
            let c = film::counts(false);
            if c.asked == 0 && c.missing == 0 && c.frames > 4 {
                break;
            }
            assert!(Instant::now() < end, "{c:?}");
        }
        self.frames(3);
    }
    /// The pictures on a clip: (where each begins, in points from the head of the clip; the number on it), and how wide one is.
    fn strip(&mut self, id: Id) -> (Vec<(f32, Option<u32>)>, f32) {
        let r = self.hl.tree().find(&format!("edit/timeline/tracks/clip.{id}")).unwrap_or_else(|| panic!("clip {id} is not shown")).rect;
        let wide = self.hl.pixel_size().0 as usize;
        let px = self.hl.pixels().unwrap();
        // the pictures lie under the name (15), and under the lane of the speed where it has one (18)
        let body = [15.0, 33.0].into_iter().find_map(|y| {
            let h = r.b() - r.y - y;
            let w = h * 16.0 / 9.0;
            counter::read(&px, wide, SCALE, rect(r.x, r.y + y, w, h)).map(|_| rect(r.x, r.y + y, w, h))
        });
        let Some(b) = body else { return (vec![], 0.0) };
        let mut v = vec![];
        let mut i = 0;
        while i as f32 * b.w < r.w - 8.0 {
            let x = r.x + i as f32 * b.w;
            let whole = x + b.w * 0.95 <= r.r().min(1720.0);
            v.push((x - r.x, if whole { counter::read(&px, wide, SCALE, rect(x, b.y, b.w, b.h)) } else { None }));
            i += 1;
        }
        (v, b.w)
    }
    /// What is wrong with the pictures of a clip: each shows the frame of the moment at its left edge, or one that is at most `late` frames of the source before
    /// it (the picture that stands for a few of them). How many were read.
    fn check(&mut self, what: &str, id: Id, ppf: f64, late: i64) -> usize {
        let c = self.clip(id);
        let (v, w) = self.strip(id);
        let mut n = 0;
        for (x, seen) in &v {
            let at = (c.start + Time((*x as f64 / ppf * R.frame_dur().0 as f64) as i64)).min(c.end() - Time(1));
            let want = R.to_frame(c.source_time(at));
            let Some(seen) = seen else { continue };
            let d = want - *seen as i64;
            assert!((0..=late).contains(&d), "{what}: the picture at {x} (of {w} each) shows frame {seen}, at its place is {want}: {v:?}");
            n += 1;
        }
        n
    }
}
/// How many frames of the source a picture stands for at most, at a zoom: the largest power of two that fits into it (`film::step_for`).
fn stands_for(w: f32, ppf: f64, speed: f64) -> i64 {
    1 << (w as f64 / ppf * speed).max(1.0).log2().floor() as i64
}
#[test]
fn each_picture_is_of_its_moment() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some((dir, kit)) = folder("moment") else { return };
    let film = dir.join("C0001.mp4");
    std::os::unix::fs::symlink(&kit, &film).unwrap();
    let mut t = rig(dir, &film);
    let mut read = 0;
    // from a few seconds a picture to single frames, at the beginning of the timeline and further on
    for (ppf, origin) in [(8.0, 0), (12.0, 0), (24.0, 0), (24.0, 118), (48.0, 0), (64.0, 118), (12.0, 170), (24.0, 178), (64.0, 178), (24.0, 238)] {
        t.look(ppf, origin);
        for id in [11, 12, 13, 14] {
            let c = t.clip(id);
            // only clips whose head is in sight: their pictures are counted from it
            let x = t.sh.s.tl.x(c.start);
            if x < 0.0 || x + 420.0 > t.sh.s.tl.width {
                continue;
            }
            let (_, w) = t.strip(id);
            assert!(w > 200.0, "clip {id} has pictures at {ppf}, from {origin}");
            let speed = c.speed_at(c.start + c.dur / 2).abs();
            let late = if c.freeze { 0 } else { stands_for(w, ppf, speed) };
            // (what a key frame stands for is as far again)
            let late = if late > 8 { 2 * late } else { late };
            // backwards the frames run the other way: a picture that stands for some of them is before its place all the same
            read += t.check(&format!("{id} at {ppf} from {origin}"), id, ppf, late);
        }
    }
    assert!(read > 25, "{read} pictures were read");
    // held: one frame, everywhere
    let at = R.to_frame(t.clip(14).start) - 2;
    t.look(24.0, at);
    let (v, _) = t.strip(14);
    assert!(v.iter().filter_map(|x| x.1).all(|n| n == 77) && v.iter().any(|x| x.1.is_some()), "{v:?}");
    // trimmed by eight frames and back, faster: the pictures are of what is there now
    t.look(48.0, 0);
    // (one picture stands for eight frames here)
    let first = |t: &mut T| t.strip(11).0[0].1.unwrap();
    assert_eq!(first(&mut t), 16);
    t.call("trim", json!({"op": "resize", "clip": "clip:11", "edge": "head", "delta": "8f"}));
    t.look(48.0, 0);
    assert_eq!(first(&mut t), 24);
    t.check("trimmed", 11, 48.0, 8);
    t.sh.s.app.engine.doc.undo();
    t.call("trim", json!({"op": "slip", "clip": "clip:11", "delta": "-12f"}));
    t.look(48.0, 0);
    let slipped = R.to_frame(t.clip(11).src_in) as u32;
    assert!(slipped != 20 && first(&mut t) == slipped / 8 * 8, "slipped: {slipped}, {:?}", first(&mut t));
    t.check("slipped", 11, 48.0, 8);
    t.call("speed", json!({"op": "set", "clips": ["clip:11"], "speed": 2.0}));
    t.look(48.0, 0);
    let n = t.check("twice as fast", 11, 48.0, 16);
    let (v, _) = t.strip(11);
    assert!(n > 2 && v[1].1.unwrap() > v[0].1.unwrap() + 8, "it runs twice as fast: {v:?}");
}
/// A recording with one key frame, at its beginning: no picture of it is that one because it is next.
#[test]
fn recordings_with_few_key_frames() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some((dir, kit)) = folder("keys") else { return };
    let film = dir.join("C0003.mp4");
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&kit)
        .args(["-an", "-c:v", "libx264", "-preset", "ultrafast", "-threads", "4", "-g", "9999", "-keyint_min", "9999", "-sc_threshold", "0", "-pix_fmt", "yuv420p"])
        .arg(&film)
        .output();
    if !made.is_ok_and(|o| o.status.success()) {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    let mut t = rig(dir, &film);
    let mut read = 0;
    for ppf in [8.0, 12.0, 24.0] {
        t.look(ppf, 0);
        let (_, w) = t.strip(11);
        read += t.check(&format!("at {ppf}"), 11, ppf, 2 * stands_for(w, ppf, 1.0));
    }
    assert!(read >= 8, "{read}");
}
