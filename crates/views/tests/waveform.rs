//! aud-waveform in the timeline: it is drawn as far as the sound has been prepared, the window goes on meanwhile and shows how far it is; made again on
//! demand it is drawn anew, as the file is now. Nothing depends on how busy the Mac is: the turns of the preparing are held.
#![cfg(debug_assertions)]
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_media::inject::{Turn, hold_sound};
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The turns are those of the process: one test at a time.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
const SECS: usize = 8;
struct Rig {
    sh: Shell,
    h: Headless,
    d: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
/// A second of silence, a second at the first level, one at the second, ... and again: the extent of every sample is that of its second.
fn steps(levels: [f32; 3]) -> Vec<f32> {
    (0..48000 * SECS).flat_map(|i| [level(levels, i / 48000) * if i % 2 == 0 { 1.0 } else { -1.0 }; 2]).collect()
}
fn level(levels: [f32; 3], second: usize) -> f32 {
    [0.0, levels[0], levels[1], levels[2]][second % 4]
}
fn rig(levels: [f32; 3]) -> Rig {
    rig_of(&steps(levels), 0)
}
/// `long`: seconds of something else, so that all of it is far away.
fn rig_of(x: &[f32], long: i64) -> Rig {
    pn_views::strings::register();
    set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    let d = std::env::temp_dir().join(format!("pn-waves-{}-{}-{long}", std::process::id(), (x[96001].abs() * 1e4) as usize));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("a.wav");
    pn_audio::offline::write_wav(&f, 48000, 2, 32, x).unwrap();
    let length = Time::SECOND * SECS as i64;
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, layout: "stereo".into(), duration: length, ..Default::default() }];
    let mut p = Project { next_id: 1000, ..Default::default() };
    p.add_media(MediaItem { id: 7, name: "a".into(), path: f.to_string_lossy().into(), info: MediaInfo { duration: length, audio, ..Default::default() }, ..Default::default() });
    p.add_media(MediaItem { id: 8, name: "still".into(), path: d.join("b.png").to_string_lossy().into(), ..Default::default() });
    let t = Arc::new(Track { id: 20, kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: 120, media: 7, dur: length, ..Default::default() })], ..Default::default() });
    let far = Clip { id: 130, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * long.max(1), ..Default::default() };
    let far = Arc::new(Track { id: 10, clips: vec![Arc::new(far)], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 640, height: 360, rate: FrameRate::new(25, 1), audio: vec![t], video: vec![far], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let mut h = Headless::new(2000.0, 1200.0, 1.0);
    h.platform().inset = 84.0;
    let mut r = Rig { sh: Shell::new(App::new(e)), h, d, _home };
    r.sh.s.page = Page::Edit;
    r.frames(12);
    r
}
impl Rig {
    fn frames(&mut self, n: usize) {
        let Rig { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.frames(6);
    }
    /// The body of the clip, below its name.
    fn clip(&self) -> Rect {
        self.node().0
    }
    /// All of it, and what is seen of it.
    fn node(&self) -> (Rect, Rect) {
        let n = self.h.tree().nodes.iter().find(|n| n.path.ends_with("tracks/clip.120") && !n.visible.is_empty()).unwrap_or_else(|| panic!("no clip in\n{}", self.h.dump()));
        (n.rect, n.visible)
    }
    fn asset(&mut self) -> Arc<dyn pn_media::AudioAsset> {
        // (it is opened on a thread: the first frames may have passed before it was)
        let t = Instant::now();
        loop {
            let a = self.sh.s.app.engine.sound.assets.opened(self.sh.s.app.project().media.get(&7).unwrap(), 0);
            if let Some(a) = a {
                return a;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "the timeline opened it");
            self.frames(1);
        }
    }
    /// Height of what is drawn in the middle of every second, over that of the loudest. None: there is nothing but the body of the clip.
    fn heights(&mut self) -> Vec<f32> {
        let px = self.h.pixels().unwrap();
        let w = self.h.pixel_size().0 as usize;
        let c = self.clip();
        let at = |x: f32, y: f32| -> [i32; 3] {
            let i = (y as usize * w + x as usize) * 4;
            [px[i] as i32, px[i + 1] as i32, px[i + 2] as i32]
        };
        (0..SECS)
            .map(|k| {
                let x = (c.x + (k as f32 + 0.5) / SECS as f32 * c.w).floor();
                // what differs from the body, which is seen in a second of silence
                let quiet = (c.x + 0.45 / SECS as f32 * c.w).floor();
                (c.y as i32..c.b() as i32).filter(|y| (0..3).any(|i| (at(x, *y as f32)[i] - at(quiet, *y as f32)[i]).abs() > 24)).count() as f32
            })
            .collect()
    }
    /// The inner band of every second that is seen is its RMS; how many were seen.
    fn bands(&mut self, part: &dyn Fn(usize) -> (f32, f32)) -> Result<usize, String> {
        let px = self.h.pixels().unwrap();
        let w = self.h.pixel_size().0 as usize;
        let (c, vis) = self.node();
        let at = |x: f32, y: i32| -> i32 { let i = (y as usize * w + x as usize) * 4; px[i] as i32 + px[i + 1] as i32 + px[i + 2] as i32 };
        let middle = |k: usize| (c.x + (k as f32 + 0.5) / SECS as f32 * c.w).floor();
        let shown = |x: f32| x > vis.x + 2.0 && x < vis.r() - 2.0;
        // a second of silence that is seen
        let quiet = (0..SECS).find(|k| part(k * 48000 + 5).1 == 0.0 && shown(middle(*k))).ok_or("no silence is seen")?;
        let ground = |y: i32| at(middle(quiet) - (0.05 / SECS as f32 * c.w).floor(), y);
        let mut seen = 0;
        for k in 0..SECS {
            let (x, want) = (middle(k), part(k * 48000 + 5).1);
            if !shown(x) || want == 0.0 {
                continue;
            }
            let d: Vec<i32> = (c.y as i32..c.b() as i32).map(|y| (at(x, y) - ground(y)).abs()).collect();
            let most = *d.iter().max().unwrap();
            let (all, inner) = (d.iter().filter(|v| **v > most / 4).count() as f32, d.iter().filter(|v| **v > most * 8 / 10).count() as f32);
            if all <= 12.0 || most < 40 {
                return Err(format!("second {k}: nothing is drawn"));
            }
            if (inner / all - want).abs() >= 0.13 {
                return Err(format!("second {k}: the band is {:.2} of the waveform, not {want:.2} ({inner} of {all})", inner / all));
            }
            seen += 1;
        }
        Ok(seen)
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}: {:?}\n{}", self.heights(), self.h.dump());
            self.frames(2);
        }
    }
    #[track_caller]
    fn shows(&mut self, levels: [f32; 3], what: &str) {
        let max = |r: &mut Rig| r.heights();
        self.until(what, |r| {
            let h = max(r);
            let full = h.iter().fold(0f32, |m, v| m.max(*v));
            let top = levels.iter().fold(0f32, |m, v| m.max(*v));
            full > 20.0 && h.iter().enumerate().all(|(k, v)| (v / full - level(levels, k) / top).abs() < 0.08)
        });
    }
}
/// The inner band is the RMS, not a guess from the extent: seconds of the same peak with an RMS that is all of it, 0.71 of it, 0.35 of it, at zooms that
/// read the samples and zooms that read what is kept.
#[test]
fn the_inner_band_is_the_rms() {
    let _one = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let part = |i: usize| -> (f32, f32) {
        let t = i as f32 / 48000.0;
        match i / 48000 % 4 {
            0 => (0.0, 0.0),
            1 => (if i % 2 == 0 { 0.8 } else { -0.8 }, 1.0),
            2 => ((t * 1000.0 * std::f32::consts::TAU).sin() * 0.8, std::f32::consts::FRAC_1_SQRT_2),
            _ => (if i % 8 == 0 { 0.8 } else if i % 8 == 4 && i % 16 == 4 { -0.8 } else { 0.0 }, (0.125f32 + 0.0625).sqrt()),
        }
    };
    let x: Vec<f32> = (0..48000 * SECS).flat_map(|i| [part(i).0; 2]).collect();
    let mut kept = false;
    for long in [0, 60, 250] {
        let mut r = rig_of(&x, long);
        r.asset().wait_ready(48000 * SECS as i64).unwrap();
        r.run("command view.fit");
        let t = Instant::now();
        loop {
            r.frames(6);
            match r.bands(&part) {
                Ok(n) => {
                    assert!(n >= 4, "{long}: {n} seconds are seen");
                    break;
                }
                // it comes when it is made
                Err(e) => assert!(t.elapsed() < Duration::from_secs(20), "{long}: {e}"),
            }
        }
        // (from 4096 samples to a pixel on it is made of what is kept)
        kept |= 48000.0 * SECS as f32 / r.clip().w >= 4096.0;
    }
    assert!(kept, "no zoom reads what is kept");
}
#[test]
fn it_is_drawn_as_it_comes_and_again() {
    let _one = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let held = hold_sound(Turn::Queue);
    let mut r = rig([0.8, 0.4, 0.2]);
    r.run("command view.fit");
    // nobody has begun to prepare the sound: frames come, nothing is drawn, and it is listed among what goes on
    r.frames(20);
    assert_eq!(r.heights(), vec![0.0; SECS], "nothing is known of it");
    assert_eq!(r.asset().ready(), 0);
    assert!(pn_media::conforming().iter().any(|(p, _)| p.starts_with(&r.d)));
    drop(held);
    r.shows([0.8, 0.4, 0.2], "as it has come");
    // the file becomes another one behind one's back, with its size and its date: what is kept is shown
    let f = r.d.join("a.wav");
    let date = std::fs::metadata(&f).unwrap().modified().unwrap();
    let other = r.d.join("other.wav");
    pn_audio::offline::write_wav(&other, 48000, 2, 32, &steps([0.2, 0.8, 0.4])).unwrap();
    {
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new().write(true).open(&f).unwrap();
        o.write_all(&std::fs::read(&other).unwrap()).unwrap();
        o.set_modified(date).unwrap();
    }
    r.frames(10);
    r.shows([0.8, 0.4, 0.2], "what is kept");
    // the command is there for what has sound, and says why not for the rest
    r.sh.s.sel.set([Obj::Media(8)]);
    r.frames(3);
    assert!(r.h.ui.cmds.reason("media.renewSound").is_some());
    r.sh.s.sel.set([Obj::Media(7)]);
    r.frames(3);
    assert_eq!(r.h.ui.cmds.reason("media.renewSound"), None);
    let old = r.asset();
    let held = hold_sound(Turn::Queue);
    r.run("command media.renewSound");
    r.until("the old one is gone", |r| !Arc::ptr_eq(&old, &r.asset()) && r.heights() == vec![0.0; SECS]);
    drop(held);
    r.shows([0.2, 0.8, 0.4], "as the file is now");
    assert!(r.sh.s.notices.is_empty(), "{:?}", r.sh.s.notices.len());
}
