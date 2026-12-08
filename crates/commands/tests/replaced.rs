//! R1 of the seventh V-6 review: a file that is replaced under its name while it is open is another recording for everything, at the same moment.
//! Nothing here needs the hardware encoder.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::export::*;
use pn_engine::thumbs::Prio;
use pn_media::AudioCodec;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Every way in which a name comes to stand for something else.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Way {
    /// Another file takes the name.
    Over,
    /// The new content is written into the file.
    Into,
    /// The file is deleted, then there is a new one.
    New,
    /// The name is a link, which is turned to another file.
    Link,
    /// Written into the file, and its time is put back: the same number, size and time.
    Quiet,
    /// Another file with the same size and time takes the name.
    QuietOver,
}
use Way::*;
const WAYS: [Way; 6] = [Over, Into, New, Link, Quiet, QuietOver];

fn fixtures() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn room(n: &str) -> PathBuf {
    let d = fixtures().join("out").join(format!("{}-replaced-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| set_cache_dir(Some(fixtures().join("cache"))));
    d
}
/// Noise, the first and the last second of which are silent when `ends` says so.
fn wav(p: &Path, secs: f64, level: f32, seed: u64, ends: bool) {
    let n = (secs * 48000.0) as usize;
    let mut x = seed | 1;
    let v: Vec<f32> = (0..n * 2)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let quiet = ends && (i / 2 < 48000 || i / 2 >= n - 48000);
            if quiet { 0.0 } else { ((x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * level }
        })
        .collect();
    pn_media::write_wav(p, 48000, 2, 16, &v).unwrap();
}
/// A small movie of the software encoders, made once. `None` without ffmpeg.
fn movie(name: &str, secs: f64, picture: &str, hz: u32, volume: f32) -> Option<PathBuf> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let p = fixtures().join(format!("replaced-{name}.mp4"));
    if !p.exists() {
        let tmp = fixtures().join(format!("tmp{}-{name}.mp4", std::process::id()));
        let sound = format!("sine=frequency={hz}:sample_rate=48000,volume={volume}");
        let t = secs.to_string();
        let ok = Command::new("ffmpeg")
            .args([
                "-v", "error", "-y", "-f", "lavfi", "-i", picture, "-f", "lavfi", "-i", &sound, "-t", &t, "-threads", "4", "-pix_fmt",
                "yuv420p",
            ])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-g", "12", "-c:a", "aac", "-movflags", "faststart"])
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        std::fs::rename(&tmp, &p).unwrap();
    }
    Some(p)
}
fn red() -> Option<PathBuf> {
    movie("red", 2.0, "color=red:size=320x180:rate=25", 440, 1.0)
}
fn blue() -> Option<PathBuf> {
    movie("blue", 2.0, "color=blue:size=320x180:rate=25", 880, 0.25)
}
fn short() -> Option<PathBuf> {
    movie("short", 1.0, "color=green:size=320x180:rate=25", 660, 0.5)
}
/// Two contents of the same size: a box that says nothing fills the smaller one (what comes behind the samples of a WAV is not read either).
fn even(a: &Path, b: &Path) -> (Vec<u8>, Vec<u8>) {
    let (mut x, mut y) = (std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    let n = x.len().max(y.len()) + 16;
    for v in [&mut x, &mut y] {
        let free = (n - v.len()) as u32;
        v.extend(free.to_be_bytes());
        v.extend(b"free");
        v.resize(n, 0);
    }
    (x, y)
}
/// What lies under `name` in the beginning, and what lies there after `go`.
struct Swap {
    name: PathBuf,
    way: Way,
    next: Vec<u8>,
    time: SystemTime,
}
impl Swap {
    fn new(room: &Path, ext: &str, way: Way, first: Vec<u8>, next: Vec<u8>) -> Swap {
        let name = room.join(format!("take.{ext}"));
        let time = SystemTime::now() - Duration::from_secs(3600);
        let put = |p: &Path| {
            std::fs::write(p, &first).unwrap();
            std::fs::File::options().write(true).open(p).unwrap().set_modified(time).unwrap();
        };
        if way == Link {
            let real = room.join(format!("real-1.{ext}"));
            put(&real);
            std::os::unix::fs::symlink(&real, &name).unwrap();
        } else {
            put(&name)
        }
        Swap { name, way, next, time }
    }
    fn of(room: &Path, way: Way, a: &Path, b: &Path) -> Swap {
        let ext = a.extension().unwrap().to_string_lossy().into_owned();
        let quiet = matches!(way, Quiet | QuietOver);
        let (x, y) = if quiet && ext == "mp4" { even(a, b) } else { (std::fs::read(a).unwrap(), std::fs::read(b).unwrap()) };
        assert!(!quiet || x.len() == y.len());
        Swap::new(room, &ext, way, x, y)
    }
    fn path(&self) -> String {
        self.name.to_string_lossy().into_owned()
    }
    fn go(&self) {
        let keep = |p: &Path| std::fs::File::options().write(true).open(p).unwrap().set_modified(self.time).unwrap();
        let beside = self.name.with_file_name("beside.tmp");
        match self.way {
            Over => {
                std::fs::write(&beside, &self.next).unwrap();
                std::fs::rename(&beside, &self.name).unwrap();
            }
            Into => std::fs::write(&self.name, &self.next).unwrap(),
            New => {
                std::fs::remove_file(&self.name).unwrap();
                std::fs::write(&self.name, &self.next).unwrap();
            }
            Link => {
                let real = self.name.with_file_name(format!("real-2.{}", self.name.extension().unwrap().to_string_lossy()));
                std::fs::write(&real, &self.next).unwrap();
                std::fs::remove_file(&self.name).unwrap();
                std::os::unix::fs::symlink(&real, &self.name).unwrap();
            }
            Quiet => {
                let before = std::fs::metadata(&self.name).unwrap();
                std::fs::write(&self.name, &self.next).unwrap();
                keep(&self.name);
                let after = std::fs::metadata(&self.name).unwrap();
                assert_eq!((before.len(), before.modified().unwrap()), (after.len(), after.modified().unwrap()));
            }
            QuietOver => {
                std::fs::write(&beside, &self.next).unwrap();
                keep(&beside);
                std::fs::rename(&beside, &self.name).unwrap();
            }
        }
    }
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// One file, imported and on a timeline.
struct Rig {
    app: Arc<App>,
    media: Id,
}
impl Rig {
    fn new(file: &str) -> Rig {
        let app = App::new(Engine::new());
        call(&app, "media_import", json!({"paths": [file]}));
        let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
        call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
        Rig { app, media }
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        call(&self.app, tool, a)
    }
    fn lufs(&self, target: &str) -> f64 {
        let o = self.call("audio_measure", json!({"op": "loudness", "target": target}));
        o["integrated_lufs"].as_f64().or(o["integrated"].as_f64()).or(o["lufs"].as_f64()).unwrap_or_else(|| panic!("{o}"))
    }
    fn media(&self) -> String {
        format!("media:{}", self.media)
    }
    fn clip(&self, video: bool) -> String {
        let s = self.app.engine.active().unwrap();
        let t = if video { &s.video } else { &s.audio };
        format!("clip:{}", t[0].clips[0].id)
    }
    /// The mean of the picture at a time.
    fn picture(&self, secs: f64) -> [f32; 3] {
        let s = self.app.engine.active().unwrap();
        let img = self.app.engine.render_frame(&s, Time::from_secs(secs), &pn_render::RenderOpts::new(64, 36)).unwrap();
        let n = img.px.len() as f32;
        std::array::from_fn(|k| img.px.iter().map(|p| p[k]).sum::<f32>() / n)
    }
    /// What is said of the one file.
    fn said(&self) -> Value {
        self.call("media_get", json!({"ids": [self.media()]}))
    }
}
fn near(a: f64, b: f64, by: f64, what: &str) {
    assert!((a - b).abs() <= by, "{what}: {a}, not {b}");
}

// ------------------------------------------------------------------ what it sounds like
#[test]
fn the_sound_follows() {
    let d = room("sound");
    let (a, b, c) = (d.join("a.wav"), d.join("b.wav"), d.join("c.wav"));
    wav(&a, 4.0, 0.5, 1, false);
    wav(&b, 4.0, 0.1, 2, false);
    wav(&c, 6.0, 0.25, 3, false);
    let (want_b, want_c) = (Rig::new(&b.to_string_lossy()).lufs("master"), Rig::new(&c.to_string_lossy()).lufs("media:1"));
    let mut bad = vec![];
    for way in WAYS {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let before = r.lufs("master");
        assert!((before - want_b).abs() > 5.0);
        // (the sound of it is open in the mixer, the player and the meter of one item)
        let _ = (r.lufs(&r.media()), r.call("audio_measure", json!({"op": "clips", "clips": [r.clip(false)]})));
        s.go();
        for target in ["master".to_string(), r.media(), "track:A1".into()] {
            let now = r.lufs(&target);
            if (now - want_b).abs() > 0.05 {
                bad.push(format!("{way:?} {target}: {now}, not {want_b}"))
            }
        }
    }
    // another length
    for way in [Over, Into, New, Link] {
        let w = d.join(format!("{way:?}-longer"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &c);
        let r = Rig::new(&s.path());
        let _ = r.lufs(&r.media());
        s.go();
        let now = r.lufs(&r.media());
        if (now - want_c).abs() > 0.05 {
            bad.push(format!("{way:?}, longer: {now}, not {want_c}"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The same length, and both ends are silent: only the time of the file says that something was written.
#[test]
fn the_middle_counts_too() {
    let d = room("middle");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 6.0, 0.5, 1, true);
    wav(&b, 6.0, 0.1, 2, true);
    let want = Rig::new(&b.to_string_lossy()).lufs("master");
    let s = Swap::of(&d, Into, &a, &b);
    let r = Rig::new(&s.path());
    let before = r.lufs("master");
    s.go();
    let now = r.lufs("master");
    assert!((before - want).abs() > 5.0);
    near(now, want, 0.05, "the sound between the same ends");
    assert!(r.said().to_string().contains("written"), "and it is said: {}", r.said());
}
/// The mixer of the player goes on through the replacement: the voice it plays is of the new file.
#[test]
fn a_voice_that_plays_changes() {
    let d = room("voice");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 10.0, 0.5, 1, false);
    wav(&b, 10.0, 0.05, 2, false);
    for way in WAYS {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let o = pn_audio::RenderOpts { meters: false, ..pn_audio::RenderOpts::offline() };
        let mut m = pn_audio::Mixer::new(48000);
        let mut at = 0;
        let mut block = |m: &mut pn_audio::Mixer| {
            let (p, q) = (r.app.engine.doc.snapshot(), r.app.engine.active().unwrap());
            let mut v = vec![0f32; 48000];
            m.render(&p, &q, at, &mut v, &*r.app.engine.sound.assets, &o);
            at += 24000;
            assert!(m.take_fault().is_none());
            (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
        };
        let _ = block(&mut m);
        let loud = block(&mut m);
        s.go();
        // any question of an agent
        r.call("project_get", json!({}));
        let _ = block(&mut m);
        let now = block(&mut m);
        assert!(now < loud * 0.2, "{way:?}: the voice still plays the old recording ({loud} then {now})");
    }
}
#[test]
fn peaks_and_waveforms_follow() {
    let d = room("wave");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 4.0, 0.5, 1, false);
    wav(&b, 4.0, 0.1, 2, false);
    let top = |r: &Rig| {
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            let p = r.app.engine.doc.snapshot();
            if let Some(w) = r.app.engine.thumbs.wave(&p.media[&r.media], 64, Prio::Visible) {
                return w.iter().map(|x| x[1]).fold(0.0f32, f32::max);
            }
            assert!(Instant::now() < end, "no waveform");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    for way in WAYS {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        assert!((top(&r) - 0.5).abs() < 0.02);
        s.go();
        r.call("project_get", json!({}));
        let now = top(&r);
        assert!((now - 0.1).abs() < 0.02, "{way:?}: the waveform is the old one ({now})");
    }
}
#[test]
fn what_is_normalised_is_what_is_heard() {
    let d = room("normalise");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 5.0, 0.5, 1, false);
    wav(&b, 5.0, 0.1, 2, false);
    let s = Swap::of(&d, Into, &a, &b);
    let r = Rig::new(&s.path());
    let _ = r.lufs("master");
    s.go();
    r.call("audio_process", json!({"op": "normalize", "clips": [r.clip(false)], "mode": "lufs", "level": -20}));
    near(r.lufs("master"), -20.0, 0.1, "measured in this session");
    // what is saved is as loud in the next one
    let f = d.join("film.pounce");
    r.call("project", json!({"op": "save_as", "path": f.to_string_lossy()}));
    let next = App::new(Engine::new());
    call(&next, "project", json!({"op": "open", "path": f.to_string_lossy()}));
    let o = Rig { app: next, media: r.media };
    near(o.lufs("master"), -20.0, 0.1, "measured in the next session");
}
/// The sound of a render after a replacement, as far as it needs no encoder: the mix that is written.
#[test]
fn a_render_has_the_new_sound() {
    let d = room("render");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 3.0, 0.5, 1, false);
    wav(&b, 3.0, 0.1, 2, false);
    let s = Swap::of(&d, Over, &a, &b);
    let r = Rig::new(&s.path());
    let write = |n: &str| {
        let out = d.join(n);
        let set = ExportSettings { kind: Kind::AudioOnly, audio: AudioCodec::Pcm32f, audio_channels: 2, ..Default::default() };
        let id = r.app.engine.exporter.add(r.app.engine.active().unwrap().id, &out.to_string_lossy(), set, None).unwrap();
        let st = r.app.engine.exporter.wait(id, Duration::from_secs(600)).unwrap();
        assert_eq!(st.state, JobState::Done, "{}", st.error);
        let x = pn_media::open_audio(&out, 0, 48000).unwrap();
        x.wait_ready(x.frames()).unwrap();
        let mut v = vec![0f32; x.frames() as usize * 2];
        x.read(0, &mut v);
        v.iter().fold(0f32, |a, b| a.max(b.abs()))
    };
    assert!((write("one.wav") - 0.5).abs() < 0.02);
    s.go();
    let now = write("two.wav");
    assert!((now - 0.1).abs() < 0.02, "the render has the old sound ({now})");
}
/// Two recordings of one sound, one of them replaced by one that lies elsewhere: what finds their offset hears the new one.
#[test]
fn silence_is_looked_for_in_the_new_file() {
    let d = room("silence");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 6.0, 0.5, 1, false);
    wav(&b, 6.0, 0.5, 2, true);
    let s = Swap::of(&d, Into, &a, &b);
    let r = Rig::new(&s.path());
    let spans = |r: &Rig| r.call("audio_measure", json!({"op": "silence", "target": r.media()}))["silence_s"].as_array().unwrap().len();
    assert_eq!(spans(&r), 0);
    s.go();
    assert_eq!(spans(&r), 2);
}

// ------------------------------------------------------------------ what it looks like
#[test]
fn the_picture_follows() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("picture");
    for way in WAYS {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let x = r.picture(0.5);
        assert!(x[0] > 0.5 && x[2] < 0.3, "{x:?}");
        let sound = r.lufs("master");
        s.go();
        // at the same moment: nothing waits for the next look at the disk
        r.call("project_get", json!({}));
        let x = r.picture(0.5);
        assert!(x[2] > 0.5 && x[0] < 0.3, "{way:?}: the picture is the old one: {x:?}");
        let now = r.lufs("master");
        near(now, sound - 12.04, 0.5, &format!("{way:?}: the sound of the same file"));
    }
}
#[test]
fn small_pictures_follow() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("thumbs");
    for way in [Over, Quiet] {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        // how many pictures there are when the one of now is asked for until it is there
        let made = |r: &Rig| {
            let end = Instant::now() + Duration::from_secs(120);
            let p = r.app.engine.doc.snapshot();
            while r.app.engine.thumbs.media(&p, &p.media[&r.media], None, Time::ZERO, 90, Prio::Visible).is_none() {
                assert!(Instant::now() < end, "no picture");
                std::thread::sleep(Duration::from_millis(5));
            }
            r.app.engine.thumbs.stats().ready
        };
        let one = made(&r);
        s.go();
        r.call("project_get", json!({}));
        assert_eq!(made(&r), one + 1, "{way:?}: the picture of the old recording was taken");
    }
}
#[test]
fn stabilisation_measures_the_new_shake() {
    let pic = |k: f64| {
        format!("mandelbrot=size=480x270:rate=25:end_scale=0.2999:start_scale=0.3,crop=320:180:x='80+{k}*sin(n*0.5)':y='45+{k}*cos(n*0.4)'")
    };
    let (Some(a), Some(b)) = (movie("calm2", 2.0, &pic(1.0), 440, 1.0), movie("shaky2", 2.0, &pic(5.0), 440, 1.0)) else { return };
    let d = room("shake");
    let shake = |r: &Rig| {
        let o = r.call("stabilize", json!({"op": "analyze", "clips": [r.clip(true)]}));
        o["clips"][0]["shake_px"]["before"].as_f64().unwrap_or_else(|| panic!("no shake in {o}"))
    };
    let want = {
        let r = Rig::new(&b.to_string_lossy());
        shake(&r)
    };
    for way in [Over, Quiet] {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let calm = shake(&r);
        assert!(calm < want * 0.5, "{calm} against {want}");
        s.go();
        near(shake(&r), want, want * 0.15, &format!("{way:?}: what was measured"));
    }
}
#[test]
fn cuts_are_those_of_the_new_file() {
    let cut = "color=red:size=320x180:rate=25,trim=end_frame=25[a];color=blue:size=320x180:rate=25,trim=end_frame=25[b];[a][b]concat";
    let (Some(a), Some(b)) = (red(), movie("cut", 2.0, cut, 440, 1.0)) else { return };
    let d = room("cuts");
    let s = Swap::of(&d, Over, &a, &b);
    let want =
        call(&Rig::new(&b.to_string_lossy()).app, "media_analyze", json!({"op": "scene_cuts", "ids": ["media:1"]}))["results"][0]["cuts"]
            .as_array()
            .unwrap()
            .len();
    assert!(want > 0);
    let r = Rig::new(&s.path());
    let cuts =
        |r: &Rig| r.call("media_analyze", json!({"op": "scene_cuts", "ids": [r.media()]}))["results"][0]["cuts"].as_array().unwrap().len();
    assert_eq!(cuts(&r), 0);
    s.go();
    assert_eq!(cuts(&r), want);
}
#[test]
fn colour_is_detected_in_the_new_file() {
    let hlg = "color=red:size=320x180:rate=25,setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc:range=tv";
    let (Some(a), Some(b)) = (red(), movie("hlg", 2.0, hlg, 440, 1.0)) else { return };
    let want = Rig::new(&b.to_string_lossy()).said()["items"][0]["space"].clone();
    let d = room("colour");
    let s = Swap::of(&d, Over, &a, &b);
    let r = Rig::new(&s.path());
    let space = |r: &Rig| r.said()["items"][0]["space"].clone();
    assert_ne!(space(&r), want);
    s.go();
    assert_eq!(space(&r), want);
}
/// A proxy is of the recording it was made from.
#[test]
fn a_proxy_of_the_old_recording_is_not_shown() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("proxy");
    let s = Swap::of(&d, Over, &a, &b);
    let r = Rig::new(&s.path());
    r.call("media_proxy", json!({"op": "attach", "ids": [r.media()], "path": a.to_string_lossy()}));
    let shown = |r: &Rig| {
        let q = r.app.engine.active().unwrap();
        let o = pn_render::RenderOpts { proxy: true, ..pn_render::RenderOpts::new(64, 36) };
        let img = r.app.engine.render_frame(&q, Time::from_secs(0.5), &o).unwrap();
        img.px[100]
    };
    assert!(shown(&r)[0] > 0.5);
    s.go();
    r.call("project_get", json!({}));
    let x = shown(&r);
    assert!(x[2] > 0.5 && x[0] < 0.3, "the proxy of the old recording is shown: {x:?}");
}

/// Where a shorter recording has taken the place of one that was used up, nothing stands in for the rest without a word.
#[test]
fn what_is_missing_is_no_picture_and_no_sound() {
    let (Some(a), Some(c)) = (red(), short()) else { return };
    let d = room("missing");
    let s = Swap::of(&d, Over, &a, &c);
    let r = Rig::new(&s.path());
    s.go();
    r.call("project_get", json!({}));
    let q = r.app.engine.active().unwrap();
    let at = |secs: f64| {
        let p = r.app.engine.doc.snapshot();
        let plan = pn_render::Plan::build(&p, &q, Time::from_secs(secs), &pn_render::RenderOpts::new(64, 36));
        r.app.engine.picture(&plan).unwrap().whole().err().map(|e| format!("{e:#}"))
    };
    assert_eq!(at(0.5), None);
    let e = at(1.5).expect("the last picture of the shorter recording stands in for what is missing");
    assert!(e.contains("ends at") && e.contains("when it was imported"), "{e}");
    // and of sound alone
    let (x, y) = (d.join("x.wav"), d.join("y.wav"));
    wav(&x, 4.0, 0.5, 1, false);
    wav(&y, 2.0, 0.5, 2, false);
    let w = d.join("wav");
    std::fs::create_dir_all(&w).unwrap();
    let s = Swap::of(&w, Over, &x, &y);
    let r = Rig::new(&s.path());
    s.go();
    let e = r
        .app
        .call(&Ctx::none(), "audio_measure", json!({"op": "loudness"}))
        .err()
        .map(|e| format!("{e:#}"))
        .expect("silence was measured for what is missing");
    assert!(e.contains("shorter"), "{e}");
}
/// The name stands for the first recording, for another one, and for the first one again: nothing that was kept of one is given for the other.
#[test]
fn there_and_back() {
    let d = room("back");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 4.0, 0.5, 1, false);
    wav(&b, 4.0, 0.1, 2, false);
    let name = d.join("take.wav");
    let turn = |to: &Path| {
        let _ = std::fs::remove_file(&name);
        std::os::unix::fs::symlink(to, &name).unwrap();
    };
    turn(&a);
    let r = Rig::new(&name.to_string_lossy());
    let one = r.lufs("master");
    for _ in 0..3 {
        turn(&b);
        near(r.lufs("master"), one - 13.98, 0.1, "the other one");
        assert!(r.said()["items"][0]["replaced"].is_string());
        turn(&a);
        near(r.lufs("master"), one, 0.01, "the first one");
        assert!(r.said()["items"][0]["replaced"].is_null(), "it is what was imported: {}", r.said());
    }
}
/// While an agent does something else: the next answer says it, once.
#[test]
fn the_next_answer_says_it_once() {
    let d = room("news");
    let (a, b, c) = (d.join("a.wav"), d.join("b.wav"), d.join("c.wav"));
    wav(&a, 2.0, 0.5, 1, false);
    wav(&b, 2.0, 0.1, 2, false);
    wav(&c, 2.0, 0.2, 3, false);
    let s = Swap::of(&d, Into, &a, &b);
    let r = Rig::new(&s.path());
    let news = |r: &Rig| r.call("project_get", json!({}))["replaced_media"].as_array().map_or(0, Vec::len);
    assert_eq!(news(&r), 0);
    s.go();
    assert_eq!((news(&r), news(&r)), (1, 0));
    std::fs::copy(&c, &s.name).unwrap();
    assert_eq!((news(&r), news(&r)), (1, 0), "another one again");
}

// ------------------------------------------------------------------ what is said
fn findings(o: &Value) -> Vec<String> {
    o["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| format!("{}:{}", f["kind"].as_str().unwrap(), f["level"].as_str().unwrap()))
        .collect()
}
#[test]
fn it_is_said_everywhere() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let (a, b, c) = (a, b, short().unwrap());
    let d = room("said");
    let junk = d.join("junk.mp4");
    std::fs::write(&junk, vec![7u8; 50_000]).unwrap();
    let mut bad = vec![];
    for (what, next, kind, ok) in
        [("another", &b, "replaced:warning", true), ("shorter", &c, "short:error", false), ("none", &junk, "broken:error", false)]
    {
        let w = d.join(what);
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, Over, &a, next);
        let r = Rig::new(&s.path());
        let film = w.join("film.pounce");
        r.call("project", json!({"op": "save_as", "path": film.to_string_lossy()}));
        let check = |r: &Rig| r.call("render", json!({"op": "check", "job": "job:0"}));
        let fine = check(&r);
        assert!(!findings(&fine).iter().any(|f| f.starts_with("replaced") || f.starts_with("short") || f.starts_with("broken")), "{fine}");
        assert!(r.said()["items"][0]["replaced"].is_null());
        s.go();
        let mut need = |yes: bool, where_: &str, o: &Value| {
            if !yes {
                bad.push(format!("{what}: {where_} says nothing: {}", o.to_string().chars().take(400).collect::<String>()))
            }
        };
        let o = r.said();
        need(o["items"][0]["replaced"].is_string(), "media_get", &o);
        let o = check(&r);
        need(findings(&o).contains(&kind.to_string()), "render check", &o);
        need(findings(&o).iter().any(|f| f.ends_with(":error")) != ok, "render check (its levels)", &o);
        let o = r.call("project", json!({"op": "validate"}));
        need(findings(&o).contains(&kind.to_string()) && o["ok"] == json!(ok), "validate", &o);
        let o = r.call("media_relink", json!({"op": "list"}));
        need(o["replaced"].as_array().is_some_and(|v| v.len() == 1), "media_relink list", &o);
        let o = r.call("media_import", json!({"paths": [s.path()]}));
        need(o.to_string().contains("is another file now"), "import", &o);
        // the next session, which was not there when it happened
        let next = App::new(Engine::new());
        let o = call(&next, "project", json!({"op": "open", "path": film.to_string_lossy()}));
        need(o["replaced_media"].as_array().is_some_and(|v| v.len() == 1), "project open", &o);
        let o = call(&next, "project", json!({"op": "validate"}));
        need(findings(&o).contains(&kind.to_string()), "validate of the next session", &o);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A project is opened, and nothing was ever looked at on this Mac: the file that lies under the name of one of its items has its size and its
/// time, and another content. That is said at once, whoever asked something in between.
#[test]
fn opening_reads_the_ends() {
    let d = room("ends");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 2.0, 0.5, 1, false);
    wav(&b, 2.0, 0.1, 2, false);
    let time = std::fs::metadata(&a).unwrap().modified().unwrap();
    std::fs::File::options().write(true).open(&b).unwrap().set_modified(time).unwrap();
    let r = Rig::new(&a.to_string_lossy());
    let film = d.join("film.pounce");
    r.call("project", json!({"op": "save_as", "path": film.to_string_lossy()}));
    // (the same project, of which the one file is another one now)
    let text = std::fs::read_to_string(&film).unwrap();
    assert!(text.contains("a.wav"));
    let moved = d.join("moved.pounce");
    std::fs::write(&moved, text.replace("a.wav", "b.wav")).unwrap();
    let next = App::new(Engine::new());
    let o = call(&next, "project", json!({"op": "open", "path": moved.to_string_lossy()}));
    let said = o["replaced_media"].as_array().cloned().unwrap_or_default();
    assert!(said.len() == 1 && said[0]["why"].as_str().unwrap().contains("another content"), "{o}");
    // and again, where another agent hears of it first
    let doc = Arc::downgrade(&next.engine.doc);
    let heard = Arc::new(Mutex::new(0));
    let h = heard.clone();
    next.engine.doc.listen(move |_, _| {
        if let Some(d) = doc.upgrade() {
            *h.lock() += d.replaced_news(true).len()
        }
    });
    let o = call(&next, "project", json!({"op": "open", "path": moved.to_string_lossy()}));
    assert_eq!(*heard.lock(), 1);
    assert_eq!(o["replaced_media"].as_array().map_or(0, Vec::len), 1, "{o}");
}
/// What the film needs is judged also inside of compounds, and a replacement that is long enough is none that stops a render.
#[test]
fn what_is_used_decides() {
    let (Some(a), Some(c)) = (red(), short()) else { return };
    let d = room("used");
    let s = Swap::of(&d, Over, &a, &c);
    let r = Rig::new(&s.path());
    // only the first half second of it is used
    r.call("edit", json!({"op": "extract", "from": "0.5s", "to": "2s"}));
    s.go();
    let o = r.call("render", json!({"op": "check", "job": "job:0"}));
    let f = findings(&o);
    assert!(f.contains(&"replaced:warning".to_string()) && !f.iter().any(|f| f.starts_with("short")), "{o}");
}
/// Saving keeps what was imported; naming the file again (`media_relink set`) makes it the one of the project, and nothing is said any more.
#[test]
fn saved_is_what_was_imported_until_it_is_linked_again() {
    let (Some(a), Some(b)) = (red(), short()) else { return };
    let d = room("saved");
    let s = Swap::of(&d, Over, &a, &b);
    let r = Rig::new(&s.path());
    let film = d.join("film.pounce");
    s.go();
    assert!(r.said()["items"][0]["replaced"].is_string());
    r.call("media_set", json!({"op": "set", "ids": [r.media()], "values": {"rating": 3}}));
    r.call("project", json!({"op": "save_as", "path": film.to_string_lossy()}));
    let text = std::fs::read_to_string(&film).unwrap();
    let saved = |t: &str| {
        let p = pn_model::serialize::project_from_str(t, None).unwrap();
        let m = p.media.values().next().unwrap().clone();
        (m.info.duration.secs().round(), m.rating)
    };
    assert_eq!(saved(&text), (2.0, 3), "what was imported stays in the file");
    // undo and redo do not change what is there
    r.call("history", json!({"op": "undo"}));
    assert!(r.said()["items"][0]["replaced"].is_string());
    r.call("history", json!({"op": "redo"}));
    assert!(r.said()["items"][0]["replaced"].is_string());
    let o = r.call("media_relink", json!({"op": "set", "id": r.media(), "path": s.path()}));
    assert!(o["warnings"].to_string().contains("instead of"), "{o}");
    assert!(r.said()["items"][0]["replaced"].is_null(), "{}", r.said());
    r.call("project", json!({"op": "save"}));
    assert_eq!(saved(&std::fs::read_to_string(&film).unwrap()).0, 1.0);
}
/// A file that is only touched, or copied, is the same recording.
#[test]
fn the_same_recording_is_not_another() {
    let Some(a) = red() else { return };
    let d = room("same");
    for how in ["renamed over", "attribute"] {
        let w = d.join(how);
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, Over, &a, &a);
        let r = Rig::new(&s.path());
        let film = w.join("film.pounce");
        r.call("project", json!({"op": "save_as", "path": film.to_string_lossy()}));
        if how == "attribute" {
            assert!(Command::new("/usr/bin/xattr").args(["-w", "pounce.test", "1"]).arg(&s.name).status().unwrap().success());
        } else {
            s.go();
            std::fs::File::options().write(true).open(&s.name).unwrap().set_modified(s.time).unwrap();
        }
        assert!(r.said()["items"][0]["replaced"].is_null(), "{how}: {}", r.said());
        assert!(r.call("media_relink", json!({"op": "list"}))["replaced"].as_array().is_none_or(|v| v.is_empty()));
        let next = App::new(Engine::new());
        let o = call(&next, "project", json!({"op": "open", "path": film.to_string_lossy()}));
        assert!(o["replaced_media"].is_null(), "{how}: {o}");
    }
}

// ------------------------------------------------------------------ what came with M2 to M8
/// A transcript is of the recording that was listened to: it is not read, cut by, or made into captions of another one.
#[test]
fn a_transcript_is_of_its_recording() {
    let d = room("transcript");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 4.0, 0.5, 1, false);
    wav(&b, 4.0, 0.1, 2, false);
    let name = d.join("take.wav");
    let turn = |to: &Path| {
        let _ = std::fs::remove_file(&name);
        std::os::unix::fs::symlink(to, &name).unwrap();
    };
    turn(&a);
    let r = Rig::new(&name.to_string_lossy());
    r.call("transcript", json!({"op": "import", "id": r.media(), "items": [{"text": "one two three", "start": 0.5, "end": 2.5}], "language": "en"}));
    let words = |r: &Rig| {
        let of = r.app.call(&Ctx::none(), "transcript", json!({"op": "get", "ids": [r.media()]})).map(|o| o.json["transcripts"][0]["count"].as_u64().unwrap());
        // of the timeline, which says what its clips say
        let here = r.app.call(&Ctx::none(), "transcript", json!({"op": "get"})).map_or(0, |o| o.json["count"].as_u64().unwrap_or(0));
        let found = r.app.call(&Ctx::none(), "transcript", json!({"op": "search", "query": "two"})).map_or(0, |o| o.json.to_string().matches("«two»").count());
        (of.map_err(|e| format!("{e:#}")), here, found)
    };
    let (of, here, found) = words(&r);
    assert_eq!((of, here), (Ok(3), 3));
    assert!(found > 0);
    turn(&b);
    let (of, here, found) = words(&r);
    assert!(of.as_ref().is_err_and(|e| e.contains("another recording")), "{of:?}");
    assert_eq!((here, found), (0, 0), "the words of the old recording are read");
    // naming the file again makes it the project's, and the words are still of the other one
    r.call("media_relink", json!({"op": "set", "id": r.media(), "path": name.to_string_lossy()}));
    assert!(words(&r).0.is_err());
    r.call("history", json!({"op": "undo"}));
    turn(&a);
    assert_eq!(words(&r).0, Ok(3), "the recording it is of is there again");
}
/// Two devices heard one event: where a sound lies under a picture is found in what lies there now, and one that was found with another recording is
/// not laid any more.
#[test]
fn sound_is_put_under_the_recording_it_was_found_with() {
    let d = room("sync");
    let noise = |n: usize, seed: u64| -> Vec<f32> {
        let mut x = seed;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                ((x >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.6
            })
            .collect()
    };
    let event = noise(48000 * 12, 77);
    let put = |p: &Path, from: usize| pn_media::write_wav(p, 48000, 1, 16, &event[from..from + 48000 * 8]).unwrap();
    let (a, b, c) = (d.join("a.wav"), d.join("b.wav"), d.join("c.wav"));
    put(&a, 0);
    put(&b, 48000);
    put(&c, 48000 * 3);
    let Some(red) = red() else { return };
    let movie = d.join("cam.mov");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-stream_loop", "4", "-i"])
        .arg(&red)
        .arg("-i")
        .arg(&a)
        .args(["-map", "0:v", "-map", "1:a", "-t", "8", "-c:v", "copy", "-c:a", "pcm_s16le"])
        .arg(&movie)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok);
    let s = Swap::of(&d, Over, &b, &c);
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [movie.to_string_lossy(), s.path()]}));
    let p = app.engine.doc.snapshot();
    let id = |v: bool| p.media.values().find(|m| m.info.has_video() == v).unwrap().id;
    let (cam, snd) = (format!("media:{}", id(true)), format!("media:{}", id(false)));
    let find = || call(&app, "media_sync", json!({"op": "find", "ids": [cam, snd], "reference": cam}))["offsets"][1].as_f64().unwrap();
    near(find(), 1.0, 0.002, "where it lies");
    call(&app, "media_sync", json!({"op": "attach", "ids": [cam], "sounds": [snd]}));
    let lay = |n: &str| {
        call(&app, "timeline", json!({"op": "from_media", "name": n, "media": [cam]}));
        let q = app.engine.active().unwrap();
        q.audio.iter().flat_map(|t| &t.clips).filter(|c| c.media == id(false)).count()
    };
    assert_eq!(lay("before"), 1);
    s.go();
    near(find(), 3.0, 0.002, "where the new recording lies");
    assert_eq!(lay("after"), 0, "it is laid where the old recording lay");
    let o = call(&app, "project", json!({"op": "validate"}));
    assert!(o["findings"].to_string().contains("media_sync(op=attach)"), "{o}");
    call(&app, "media_sync", json!({"op": "attach", "ids": [cam], "sounds": [snd]}));
    assert_eq!(lay("again"), 1);
}
#[test]
fn the_sound_library_knows_a_replaced_file() {
    let d = room("library");
    let lib = d.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 2.0, 0.5, 1, false);
    wav(&b, 2.0, 0.1, 2, false);
    let s = Swap::of(&lib, Quiet, &a, &b);
    let app = App::new(Engine::new());
    let index = || call(&app, "sound_library", json!({"op": "index", "paths": [lib.to_string_lossy()]}));
    let one = index();
    assert_eq!(one["added"].as_u64().unwrap_or(0) + one["updated"].as_u64().unwrap_or(0), 1, "{one}");
    assert_eq!(index()["updated"], json!(0), "nothing was done to it");
    s.go();
    assert_eq!(index()["updated"], json!(1), "the same size and time");
    call(&app, "sound_library", json!({"op": "forget", "path": lib.to_string_lossy()}));
}
/// GIF, and a picture that stands: what was made of one is not shown of the other, there and back.
#[test]
fn pictures_that_move_and_that_stand() {
    let d = room("gif");
    let gif = |n: &str, color: &str, frames: u32| -> Option<PathBuf> {
        let p = d.join(n);
        let src = format!("color={color}:size=64x36:rate=10,trim=end_frame={frames},split[x][y];[y]drawbox=x='n':w=4:h=4:color=white[z];[x][z]overlay");
        Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src]).arg(&p).status().is_ok_and(|s| s.success()).then_some(p)
    };
    let (Some(a), Some(b)) = (gif("a.gif", "red", 10), gif("b.gif", "blue", 20)) else { return };
    let png = |n: &str, v: [f32; 4]| {
        let p = d.join(n);
        pn_media::save_image(&p, &pn_media::Image { w: 64, h: 36, px: vec![v; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        p
    };
    for (x, y) in [(a, b), (png("a.png", [1.0, 0.0, 0.0, 1.0]), png("b.png", [0.0, 0.0, 1.0, 1.0]))] {
        let ext = x.extension().unwrap().to_string_lossy().into_owned();
        let name = d.join(format!("take.{ext}"));
        let turn = |to: &Path| {
            let _ = std::fs::remove_file(&name);
            std::os::unix::fs::symlink(to, &name).unwrap();
        };
        turn(&x);
        let r = Rig::new(&name.to_string_lossy());
        for _ in 0..2 {
            turn(&y);
            r.call("project_get", json!({}));
            let v = r.picture(0.3);
            assert!(v[2] > 0.5 && v[0] < 0.4, "{ext}: the old one is shown: {v:?}");
            turn(&x);
            r.call("project_get", json!({}));
            let v = r.picture(0.3);
            assert!(v[0] > 0.5 && v[2] < 0.4, "{ext}: the other one is shown: {v:?}");
            assert!(r.said()["items"][0]["replaced"].is_null());
        }
        turn(&y);
        if ext == "gif" {
            near(r.said()["items"][0]["duration_s"].as_f64().unwrap(), 2.0, 0.01, "its length");
        }
    }
}
/// A multicam clip, a sheet of media and a comparison show what lies there.
#[test]
fn angles_sheets_and_comparisons() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("angles");
    let s = Swap::of(&d, Over, &a, &b);
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [s.path(), short().unwrap().to_string_lossy()]}));
    let p = app.engine.doc.snapshot();
    let id = |n: &str| format!("media:{}", p.media.values().find(|m| m.path.contains(n)).unwrap().id);
    let (take, other) = (id("take"), id("short"));
    call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    call(&app, "multicam", json!({"op": "create", "media": [take, other], "method": "start", "place": true, "name": "M"}));
    let r = Rig { app: app.clone(), media: 0 };
    let q = app.engine.active().unwrap();
    let c = q.video[0].clips.iter().find(|c| c.kind == ClipKind::Multicam).expect("no multicam clip").clone();
    let inner = p.seq(c.sequence).or(app.engine.doc.snapshot().seq(c.sequence)).unwrap().clone();
    let mine = inner.video.iter().position(|t| t.clips.iter().any(|x| format!("media:{}", x.media) == take)).unwrap();
    if c.angle as usize != mine {
        call(&app, "multicam", json!({"op": "switch", "clip": format!("clip:{}", c.id), "angle": mine + 1}));
    }
    assert!(r.picture(0.3)[0] > 0.5);
    let sheet = || {
        let o = app.call(&Ctx::none(), "frame_get", json!({"op": "media", "ids": [take], "at": "0.3s"})).unwrap();
        let f = d.join(format!("sheet.{}", if o.images[0].mime.contains("png") { "png" } else { "jpg" }));
        std::fs::write(&f, &o.images[0].bytes).unwrap();
        let i = pn_media::load_image(&f).unwrap();
        let x = i.px[(i.h / 2 * i.w + i.w / 2) as usize];
        [x[0], x[2]]
    };
    let x = sheet();
    assert!(x[0] > 0.5 && x[1] < 0.4, "{x:?}");
    // a file that is in no project
    let far = d.join("far.mp4");
    std::fs::copy(&a, &far).unwrap();
    let apart = || call(&app, "frame_compare", json!({"a": format!("{}@0.3", far.display()), "b": format!("{}@0.3", a.display()), "metrics": ["delta_e"]})).to_string();
    let same = apart();
    s.go();
    // (looked at just now: nobody would look again so soon; on a busy Mac that takes some tries)
    let mut quick = 0;
    let (mut now, mut other) = (&b, &a);
    let mut was = same;
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(600));
        app.engine.frames.source(&far.to_string_lossy(), 0).unwrap().get(7).unwrap();
        let t = Instant::now();
        std::fs::copy(now, &far).unwrap();
        let next = apart();
        quick += (t.elapsed() < Duration::from_millis(400)) as u32;
        assert_ne!(next, was, "the comparison is with the old file");
        (now, other, was) = (other, now, next);
    }
    println!("{quick} of 8 were quick");
    call(&app, "project_get", json!({}));
    let x = r.picture(0.3);
    assert!(x[2] > 0.5 && x[0] < 0.4, "the angle shows the old recording: {x:?}");
    let x = sheet();
    assert!(x[1] > 0.5 && x[0] < 0.4, "the sheet shows the old recording: {x:?}");
}
/// The name under which a rendered picture is kept, in memory and on disk, is another one at once.
#[test]
fn kept_pictures_are_of_their_recordings() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("kept");
    for way in WAYS {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let key = |r: &Rig| {
            let (p, q) = (r.app.engine.doc.snapshot(), r.app.engine.active().unwrap());
            pn_render::Plan::build(&p, &q, Time::from_secs(0.5), &pn_render::RenderOpts::new(64, 36)).identity().unwrap().key
        };
        let one = key(&r);
        assert_eq!(key(&r), one);
        s.go();
        r.call("project_get", json!({}));
        assert_ne!(key(&r), one, "{way:?}");
    }
}
/// Optimised media and proxies belong to what they were made of.
#[test]
fn lighter_copies_are_of_their_recordings() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("lighter");
    for way in [Over, Quiet] {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let m = r.app.engine.doc.snapshot().media[&r.media].clone();
        // (the copy is a third picture, so that it is seen where it is used)
        pn_render::optimised::set(std::collections::HashMap::from([(m.info.fingerprint, short().unwrap().to_string_lossy().into_owned())]));
        let shown = |r: &Rig| {
            let q = r.app.engine.active().unwrap();
            let o = pn_render::RenderOpts { optimised: true, ..pn_render::RenderOpts::new(64, 36) };
            r.app.engine.render_frame(&q, Time::from_secs(0.3), &o).unwrap().px[100]
        };
        assert!(shown(&r)[1] > 0.2 && shown(&r)[0] < 0.2, "{way:?}: the optimised copy is shown");
        s.go();
        r.call("project_get", json!({}));
        let x = shown(&r);
        pn_render::optimised::set(Default::default());
        assert!(x[2] > 0.5, "{way:?}: the copy of the old recording is shown: {x:?}");
        // the state of a proxy of the old one is said, and it is asked for anew
        r.call("media_set", json!({"op": "set", "ids": [r.media()], "values": {"proxy_path": short().unwrap().to_string_lossy()}}));
        let o = r.call("media_proxy", json!({"op": "status"}));
        assert!(o["items"].to_string().contains("another recording"), "{way:?}: {o}");
    }
}
/// A copy that was asked for of one recording is not made of another one: it would take its place under its name.
#[test]
fn a_copy_is_made_of_what_was_asked_for() {
    let d = room("copy");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 3.0, 0.5, 1, false);
    wav(&b, 3.0, 0.1, 2, false);
    let s = Swap::of(&d, Over, &a, &b);
    let r = Rig::new(&s.path());
    let (p, q) = (r.app.engine.doc.snapshot(), r.app.engine.active().unwrap());
    let ex = &r.app.engine.exporter;
    let set = || ExportSettings { kind: Kind::AudioOnly, audio: AudioCodec::Pcm24, raw: true, ..Default::default() };
    let run = |n: &str| {
        let id = ex.add_snapshot(p.clone(), q.clone(), &d.join(n), set(), false).unwrap();
        ex.wait(id, Duration::from_secs(600)).unwrap()
    };
    assert_eq!(run("one.wav").state, JobState::Done);
    s.go();
    // (the job has the project as it was)
    let st = run("two.wav");
    assert!(st.state == JobState::Failed && st.error.contains("was replaced"), "{:?} {}", st.state, st.error);
    assert!(!d.join("two.wav").exists());
}
#[test]
fn a_package_says_what_it_takes_along() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("package");
    let s = Swap::of(&d, Over, &a, &b);
    let r = Rig::new(&s.path());
    let film = d.join("film.pounce");
    r.call("project", json!({"op": "save_as", "path": film.to_string_lossy()}));
    s.go();
    let to = d.join("archive");
    // (it is not the file that the film knows: it stays until the person lets it go along)
    let o = r.call("project_package", json!({"op": "archive", "path": d.join("without").to_string_lossy()}));
    assert!(o.to_string().contains("stays on this Mac") && !o.to_string().contains("taken along"), "{o}");
    r.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "media_relink", json!({"op": "along", "paths": [s.path()]})).unwrap();
    let o = r.call("project_package", json!({"op": "archive", "path": to.to_string_lossy()}));
    assert!(o.to_string().contains("taken along"), "{o}");
    // and where it is opened it is said again: the project says what was imported
    let project = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "pounce")).unwrap();
    let next = App::new(Engine::new());
    let o = call(&next, "project", json!({"op": "open", "path": project.to_string_lossy()}));
    assert_eq!(o["replaced_media"].as_array().map_or(0, Vec::len), 1, "{o}");
}
/// What the story tools know of footage is kept by its content, and a plan is of the recordings it was made of.
#[test]
fn footage_is_judged_as_it_is() {
    let test = "testsrc2=size=320x180:rate=25";
    let cut = format!("{test},trim=end_frame=25[a];mandelbrot=size=320x180:rate=25,trim=end_frame=25[b];[a][b]concat");
    let (Some(a), Some(b)) = (movie("test2", 2.0, test, 440, 1.0), movie("cut2", 2.0, &cut, 440, 1.0)) else { return };
    let d = room("story");
    for way in [Over, Quiet] {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let on = |r: &Rig, shelf: &str| {
            let p = r.app.engine.doc.snapshot();
            pn_story::facts::Shelf(w.join(shelf)).get(&p.media[&r.media], &pn_vision::frames::Ctl::NONE).unwrap().shots.len()
        };
        let shots = |r: &Rig| on(r, "shelf");
        let want = on(&Rig::new(&b.to_string_lossy()), "other");
        let one = shots(&r);
        assert_ne!(one, want);
        s.go();
        r.call("project_get", json!({}));
        assert_eq!(shots(&r), want, "{way:?}: what was measured of the old recording is taken");
        assert_eq!(std::fs::read_dir(w.join("shelf")).unwrap().count(), 2);
    }
}
/// What is replaced while a clip is rendered in place is not what was rendered.
#[test]
fn what_a_clip_is_made_of() {
    let d = room("made");
    let (a, b) = (d.join("a.wav"), d.join("b.wav"));
    wav(&a, 2.0, 0.5, 1, false);
    wav(&b, 2.0, 0.1, 2, false);
    let s = Swap::of(&d, Quiet, &a, &b);
    let r = Rig::new(&s.path());
    let c = r.app.engine.active().unwrap().audio[0].clips[0].clone();
    call(&r.app, "compound", json!({"op": "create", "clips": [format!("clip:{}", c.id)], "name": "N"}));
    let of = |r: &Rig| {
        let (p, q) = (r.app.engine.doc.snapshot(), r.app.engine.active().unwrap());
        let nest = q.audio.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Compound).unwrap().clone();
        (pn_engine::reached::made_of(&p, &c, TrackKind::Audio), pn_engine::reached::made_of(&p, &nest, TrackKind::Audio))
    };
    let one = of(&r);
    assert_eq!(of(&r), one);
    s.go();
    r.call("project_get", json!({}));
    let two = of(&r);
    assert!(two.0 != one.0 && two.1 != one.1);
}
/// A recording of several files (chapters of a GoPro): a later one is replaced.
#[test]
fn a_chapter_that_is_replaced() {
    let (Some(a), Some(b)) = (red(), blue()) else { return };
    let d = room("chapters");
    let (one, two) = (d.join("GX010123.MP4"), d.join("GX020123.MP4"));
    std::fs::copy(&a, &one).unwrap();
    std::fs::copy(&a, &two).unwrap();
    let r = Rig::new(&one.to_string_lossy());
    assert!(pn_media::others(&one) == [two.clone()], "they are not read as one recording");
    let len = r.said()["items"][0]["duration_s"].as_f64().unwrap();
    assert!(len > 3.5, "{len}");
    assert!(r.picture(3.0)[0] > 0.5);
    let whole = r.lufs("master");
    let key = |r: &Rig| {
        let (p, q) = (r.app.engine.doc.snapshot(), r.app.engine.active().unwrap());
        pn_render::Plan::build(&p, &q, Time::from_secs(3.0), &pn_render::RenderOpts::new(64, 36)).identity().unwrap().key
    };
    let kept = key(&r);
    std::fs::copy(&b, &two).unwrap();
    r.call("project_get", json!({}));
    let x = r.picture(3.0);
    assert!(x[2] > 0.5 && x[0] < 0.4, "the old chapter is shown: {x:?}");
    let x = r.picture(0.5);
    assert!(x[0] > 0.5, "the first one is as it was: {x:?}");
    assert!((r.lufs("master") - whole).abs() > 0.5, "the sound of the old chapter is heard");
    assert!(r.said()["items"][0]["replaced"].is_string(), "{}", r.said());
    assert_ne!(key(&r), kept);
    // and it is the first one again
    std::fs::copy(&a, &two).unwrap();
    r.call("project_get", json!({}));
    assert!(r.picture(3.0)[0] > 0.5);
}
/// A cut that was planned is of the recordings it was planned with.
#[test]
fn a_plan_is_of_its_recordings() {
    let (Some(a), Some(b)) = (movie("slow", 6.0, "mandelbrot=size=320x180:rate=25", 440, 1.0), blue()) else { return };
    let d = room("plan");
    for way in [Over, Quiet] {
        let w = d.join(format!("{way:?}"));
        std::fs::create_dir_all(&w).unwrap();
        let s = Swap::of(&w, way, &a, &b);
        let r = Rig::new(&s.path());
        let o = r.call("assemble", json!({"op": "montage", "secs": 2, "shortest": 0.5, "dry_run": true, "images": false, "flawed": true, "repeat": true}));
        let plan = o["plan"].clone();
        assert!(!plan.is_null(), "{o}");
        s.go();
        let e = r.app.call(&Ctx::none(), "assemble", json!({"op": "apply", "plan": plan, "name": "Film"})).map(|o| o.json);
        assert!(e.as_ref().is_err_and(|e| format!("{e:#}").contains("another recording")), "{way:?}: {e:?}");
    }
}
/// What the panel of files says of a file, and the pictures of files on disk.
#[test]
fn files_on_disk_follow() {
    let d = room("panel");
    let png = |n: &str, v: [f32; 4]| {
        let p = d.join(n);
        pn_media::save_image(&p, &pn_media::Image { w: 64, h: 36, px: vec![v; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        p
    };
    let (a, b) = (png("a.png", [1.0, 0.0, 0.0, 1.0]), png("b.png", [0.0, 0.0, 1.0, 1.0]));
    let w = d.join("w");
    std::fs::create_dir_all(&w).unwrap();
    let app = App::new(Engine::new());
    let (x, y) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    let n = x.len().max(y.len());
    let fill = |mut v: Vec<u8>| {
        v.resize(n, 0);
        v
    };
    let s = Swap::new(&w, "png", Quiet, fill(x), fill(y));
    let path = s.path();
    let entry = || pn_engine::files::list(&w.to_string_lossy(), false).entries.into_iter().find(|e| &*e.path == path).unwrap();
    let pic = |what: &str, least: usize| {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if app.engine.thumbs.file(&path, 36, Prio::Visible).is_some() && app.engine.thumbs.stats().ready >= least {
                return app.engine.thumbs.stats().ready;
            }
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let (one, ready) = (entry(), pic("no picture", 1));
    s.go();
    let two = entry();
    assert!((one.size, one.modified) == (two.size, two.modified) && one.mark != two.mark, "the panel does not see it");
    pic("the old picture is shown", ready + 1);
}
/// A LUT of the same size and time is another one when it holds something else.
#[test]
fn a_lut_that_is_replaced() {
    let Some(a) = red() else { return };
    let d = room("lut");
    let cube = |k: f32| {
        let mut t = String::from("LUT_3D_SIZE 2\n");
        for i in 0..8 {
            t += &format!("{:.3} {:.3} {:.3}\n", (i & 1) as f32 * k, (i >> 1 & 1) as f32 * k, (i >> 2) as f32 * k)
        }
        t.into_bytes()
    };
    let s = Swap::new(&d, "cube", Quiet, cube(1.0), cube(0.25));
    let r = Rig::new(&a.to_string_lossy());
    r.call("color_manage", json!({"op": "input_lut", "ids": [r.media()], "lut": s.path()}));
    let one = r.picture(0.5)[0];
    assert!(one > 0.5, "{one}");
    let key = || {
        let (p, q) = (r.app.engine.doc.snapshot(), r.app.engine.active().unwrap());
        pn_render::Plan::build(&p, &q, Time::from_secs(0.5), &pn_render::RenderOpts::new(64, 36)).identity().unwrap().key
    };
    let kept = key();
    s.go();
    // (a file is asked about twice a second)
    std::thread::sleep(Duration::from_millis(700));
    assert_ne!(key(), kept, "a picture that was rendered with the old LUT is taken");
    let end = Instant::now() + Duration::from_secs(20);
    while r.picture(0.5)[0] > one * 0.6 {
        assert!(Instant::now() < end, "the old LUT is used");
        std::thread::sleep(Duration::from_millis(100));
    }
}
