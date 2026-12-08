//! b-face7 (core-scale, "lazy timeline loading"): a film of many timelines is opened. The project itself is read whole, because what opening does (repairs, notes, what older versions wrote, what is
//! not allowed in) is done to all of it; pictures, sound and looks are read for the timeline that is looked at, when it is looked at.
use pn_commands::{App, Ctx};
use pn_base::{FrameRate, Id, Time};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::fs::{File, FileTimes};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

const MANY: usize = 24;
/// Files of one timeline: a picture, a sound and a look.
struct Files(Vec<[PathBuf; 3]>);
fn day(n: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(86_400 * n)
}
impl Files {
    fn all(&self) -> impl Iterator<Item = &PathBuf> {
        self.0.iter().flatten()
    }
    /// They were changed long ago, and read even longer ago: whoever reads one is seen (the time of reading is written where it lies before that of changing).
    fn unread(&self) {
        for f in self.all() {
            File::options().write(true).open(f).unwrap().set_times(FileTimes::new().set_modified(day(11_000)).set_accessed(day(10_000))).unwrap()
        }
    }
    /// The timelines of which something was read: how much of the three.
    fn read(&self) -> Vec<(usize, usize)> {
        let read = |f: &PathBuf| std::fs::metadata(f).unwrap().accessed().unwrap() > day(10_500);
        self.0.iter().enumerate().map(|(i, f)| (i, f.iter().filter(|f| read(f)).count())).filter(|x| x.1 > 0).collect()
    }
}
struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
#[test]
fn what_a_timeline_shows_is_read_when_it_is_looked_at() {
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    let dir = Tmp(std::env::temp_dir().join(format!("pn-b-face7-scale-{}.noindex", std::process::id())));
    // (the film in a folder of its own: looks that lie in it are listed by the browser; and one whose name keeps Spotlight from reading what is in it)
    for d in ["looks", "film"] {
        std::fs::create_dir_all(dir.0.join(d)).unwrap();
    }
    let files = Files((0..MANY).map(|i| [("", "png"), ("", "wav"), ("looks/", "cube")].map(|(d, e)| dir.0.join(format!("{d}{i:02}.{e}")))).collect());
    for (i, [png, wav, cube]) in files.0.iter().enumerate() {
        let px: Vec<[f32; 4]> = (0..160 * 90).map(|k| [(k % 160) as f32 / 160.0, i as f32 / MANY as f32, 0.3, 1.0]).collect();
        std::fs::write(png, pn_media::encode_image(&pn_media::Image { w: 160, h: 90, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        pn_audio::offline::write_wav(wav, 48000, 1, 16, &(0..96_000).map(|k| (k as f32 * (0.01 + i as f32 * 0.001)).sin() * 0.3).collect::<Vec<f32>>()).unwrap();
        let mut t = String::from("LUT_3D_SIZE 2\n");
        (0..8).for_each(|k| t += &format!("{} {} {}\n", (k & 1) as f32 * 0.9, (k >> 1 & 1) as f32, (k >> 2) as f32 * (0.5 + i as f32 / 60.0)));
        std::fs::write(cube, t).unwrap();
    }
    files.unread();
    let film = dir.0.join("film/film.pounce");
    // (made without a program: nothing of it works on behind the test)
    let mut p = Project { name: "Film".into(), ..Default::default() };
    let r = FrameRate::new(25, 1);
    let mut lines: Vec<Id> = vec![];
    for (i, [png, wav, cube]) in files.0.iter().enumerate() {
        let mut put = |f: &PathBuf| {
            let info = pn_media::probe(f).unwrap();
            p.add_media(MediaItem { name: f.file_name().unwrap().to_string_lossy().into(), path: f.to_string_lossy().into(), info, ..Default::default() })
        };
        let (a, b) = (put(png), put(wav));
        let n = Node { id: p.new_id(), inputs: vec![0], lut: cube.to_string_lossy().into_owned().into(), ..Default::default() };
        let grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
        let clip = |p: &mut Project, media: Id, grade| Arc::new(Clip { id: p.new_id(), media, name: format!("C{i}"), dur: Time::SECOND * 2, grade, ..Default::default() });
        let (v, w) = (clip(&mut p, a, grade), clip(&mut p, b, None));
        let mut track = |kind, c| Arc::new(Track { id: p.new_id(), kind, target: true, clips: vec![c], ..Default::default() });
        let (video, audio) = (vec![track(TrackKind::Video, v)], vec![track(TrackKind::Audio, w)]);
        lines.push(p.add_sequence(Sequence { name: format!("Reel {i}"), rate: r, width: 320, height: 180, video, audio, ..Default::default() }));
    }
    p.active_sequence = lines[3];
    Document::new(p).save(Some(&film)).unwrap();
    assert!(files.read().iter().all(|x| x.1 >= 2) && files.read().len() == MANY, "they were read when they came in: the times say it");
    files.unread();
    let app = App::new(Engine::new());
    app.engine.sound.set_silent();
    let (mut sh, mut h) = (Shell::new(app.clone()), Headless::new(1728.0, 1117.0, 1.0));
    h.platform().inset = 84.0;
    call(&app, "project", json!({"op": "open", "path": film}));
    // (opening looks whether the files of all media are those that came in, once and at their ends alone: that is of media, and is over before anything is shown here)
    std::thread::sleep(Duration::from_secs(2));
    files.unread();
    assert_eq!(app.project().sequences.len(), MANY);
    let mut walk = |sh: &mut Shell, pages: &[Page], until: &dyn Fn() -> bool| {
        for (k, page) in pages.iter().enumerate() {
            sh.s.page = *page;
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(2) || k + 1 == pages.len() && !until() && t.elapsed() < Duration::from_secs(30) {
                h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    };
    let of = |n: usize| files.read().iter().find(|x| x.0 == n).map_or(0, |x| x.1);
    // (the pages on which the pool with its pictures is not)
    walk(&mut sh, &[Page::Color, Page::Audio], &|| of(3) == 3);
    let first = files.read();
    let kinds = || files.0.iter().enumerate().map(|(i, f)| (i, f.iter().map(|f| std::fs::metadata(f).unwrap().accessed().unwrap() > day(10_500)).collect::<Vec<_>>())).filter(|x| x.1.contains(&true)).collect::<Vec<_>>();
    assert_eq!(first, [(3, 3)], "timelines of which something was read, and how many of their three files (picture, sound, look): {:?}", kinds());
    // another one is looked at: its own are read, and nobody else's
    call(&app, "timeline", json!({"op": "activate", "timeline": format!("timeline:{}", lines[17])}));
    walk(&mut sh, &[Page::Color, Page::Audio], &|| of(17) == 3);
    assert_eq!(files.read(), [(3, 3), (17, 3)]);
    // whatever goes through all of the film sees all of it
    let found = call(&app, "project_get", json!({}));
    assert!(found["timelines"].as_array().map_or(MANY, Vec::len) == MANY, "{found}");
    let copy = dir.0.join("film/copy.pounce");
    call(&app, "project", json!({"op": "save_copy", "path": copy}));
    let q = pn_model::serialize::load_project(&copy).unwrap();
    assert!(q.sequences.values().all(|s| s.tracks().map(|t| t.clips.len()).sum::<usize>() == 2));
}
