//! b-mend69 in the window (faults 1, 7, 8, 13 and 15 of judge 51c): an archive that lacks something says what, by name; every file that the person lets go along is named, with the reason why they are asked; quitting waits
//! for the camera and says so; photographs that could not be written are said when Pounce is opened again. Headless; the camera is a stand-in, no device of this Mac is opened.
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::capture::Fakes;
use pn_engine::tether::simulated::Simulated;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
    _one: std::sync::MutexGuard<'static, ()>,
}
impl Rig {
    fn new(name: &str, page: Page, before: impl FnOnce(&Path)) -> Rig {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend69-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("film")).unwrap();
        let dir = dir.canonicalize().unwrap();
        before(&dir);
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        app.engine.capture.set_fakes(Some(Fakes::default()));
        app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film/film.pounce")})).unwrap();
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]})).unwrap();
        let mut r = Rig { sh: Shell::new(app), h: Headless::new(1728.0, 1117.0, 1.0), dir, _home, _one };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.s.page = page;
        r.sh.s.open = true;
        r.settle();
        r.sh.s.app.doors.set(&[Door::Capture]);
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..6 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    #[track_caller]
    fn me(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json
    }
    #[track_caller]
    fn press(&mut self, label: &str) {
        let p = self.h.tree().nodes.iter().find(|n| n.label == label && !n.visible.is_empty()).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no '{label}': {}", self.h.dump()));
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{p}: {e}"));
        self.settle()
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(40);
        while !f(self) {
            assert!(Instant::now() < end, "never happened: {what}: {:?} {}", self.said(), self.h.dump());
            self.settle()
        }
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn asked(&self) -> Option<(String, String)> {
        self.sh.s.win.ask.front().map(|a| (a.title.clone(), a.body.clone()))
    }
    fn archive(&mut self, n: &str) -> PathBuf {
        let to = self.dir.join(n);
        self.h.platform().save_answers.push_back(Some(to.clone()));
        self.h.ui.run("project.archive");
        self.settle();
        to
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.tether.end();
        self.sh.s.app.engine.watched.end(None);
    }
}
fn picture(f: &Path, grey: f32) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    pn_media::save_image(f, &pn_media::Image { w: 64, h: 36, px: vec![[grey, grey, grey, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
/// A whole archive asks nothing. One that lacks a recording says which, until the person has read it.
#[test]
fn an_archive_says_what_it_does_not_have() {
    let mut r = Rig::new("lacks", Page::Edit, |_| {});
    let (here, gone) = (r.dir.join("film/here.png"), r.dir.join("film/gone.png"));
    for (f, g) in [(&here, 0.2), (&gone, 0.4)] {
        picture(f, g);
        r.me("media_import", json!({"paths": [f], "as_sequence": false}));
    }
    let to = r.archive("whole");
    r.until("it is archived", |_| to.join("Media/gone.png").is_file());
    (0..20).for_each(|_| r.settle());
    assert!(r.asked().is_none(), "{:?}", r.asked());
    std::fs::remove_file(&gone).unwrap();
    let to = r.archive("less");
    r.until("it is said", |r| r.asked().is_some());
    let (title, body) = r.asked().unwrap();
    assert!(title.contains("Not everything") && body.contains("gone.png") && !body.contains("here.png"), "{title} {body}");
    assert!(to.join("Media/here.png").is_file() && to.join("manifest.json").is_file());
    r.settle();
    r.press("OK");
    assert!(r.asked().is_none());
}
/// File > Files that stay behind: all of them by name, however many lie in one folder, sorted, with the reason: those that the project knew otherwise, and those that it knows by their place alone.
#[test]
fn every_file_is_named_and_why() {
    let mut r = Rig::new("named", Page::Edit, |_| {});
    let d = r.dir.join("Pictures");
    for i in 0..60 {
        let f = d.join(format!("p{i:02}.png"));
        picture(&f, 0.2);
        r.me("media_import", json!({"paths": [f], "as_sequence": false}));
        std::fs::remove_file(&f).unwrap();
        picture(&f, 0.7)
    }
    let mark = r.dir.join("Elsewhere/logo.png");
    picture(&mark, 0.5);
    r.sh.s.app.engine.doc.edit("Somebody else", "", |p: &mut pn_model::Project| Ok(drop(p.burn.insert("watermark".into(), mark.to_string_lossy().into())))).unwrap();
    r.h.ui.run("project.along");
    r.until("it is asked", |r| r.asked().is_some());
    let body = r.asked().unwrap().1;
    let missing: Vec<String> = (0..60).map(|i| format!("p{i:02}.png")).filter(|n| !body.contains(n)).collect();
    assert!(missing.is_empty(), "{missing:?}\n{body}");
    let at = |s: &str| body.find(s).unwrap_or_else(|| panic!("no '{s}' in {body}"));
    assert!(at("somebody else") < at("Changed since") && at("Changed since") < at("p00.png") && at("p59.png") < at("by their place") && at("by their place") < at("logo.png"), "{body}");
    r.settle();
    r.press("Let go along");
    assert_eq!(r.me("media_relink", json!({"op": "along"}))["stay"], json!([]));
}
/// Quitting with a camera on its cable: the window says what it waits for, the photographs are in their folder and in the saved film, and then it quits.
#[test]
fn quitting_waits_for_the_camera_and_says_so() {
    let mut r = Rig::new("quit", Page::Photo, |_| {});
    let c = Simulated::sony();
    r.sh.s.app.engine.tether.stand_in(c.clone());
    r.me("capture", json!({"op": "tether", "action": "start", "new_album": "Studio"}));
    r.settle();
    r.me("project", json!({"op": "save"}));
    let folder = r.sh.s.app.engine.tether.status().unwrap().folder;
    for _ in 0..3 {
        c.pressed().unwrap()
    }
    let Rig { sh, h, .. } = &mut r;
    assert!(!pn_views::leave::may_quit(&mut sh.s, &mut h.ui));
    let mut shown = false;
    let end = Instant::now() + Duration::from_secs(60);
    while !r.h.platform().log.iter().any(|l| l == "quit") {
        assert!(Instant::now() < end, "it does not quit: {}", r.h.dump());
        r.settle();
        shown |= r.h.dump().contains("Fetching the last photos from the camera")
    }
    assert!(shown, "nothing said what is waited for");
    assert!(r.sh.s.app.engine.tether.status().is_none());
    assert_eq!(std::fs::read_dir(&folder).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".jpg")).count(), 3);
    let film = std::fs::read_to_string(r.dir.join("film/film.pounce")).unwrap();
    assert!((1..=3).all(|i| film.contains(&format!("DSC0000{i}.jpg"))), "the film that was saved has them");
}
/// Pictures that could not be written before Pounce was quit: said when it is opened.
#[test]
fn what_was_kept_is_said_when_pounce_is_opened() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |d: &Path, m: u32| std::fs::set_permissions(d, std::fs::Permissions::from_mode(m)).unwrap();
    let mut r = Rig::new("kept", Page::Photo, |dir| {
        let (shut, kept) = (dir.join("Shut"), pn_base::support_path().join("Tethered/0123456789abcdef"));
        std::fs::create_dir_all(&shut).unwrap();
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join(".folder"), shut.to_string_lossy().as_bytes()).unwrap();
        picture(&kept.join("DSC00001.png"), 0.5);
        mode(&shut, 0o500)
    });
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("could not be written") && t.contains("Shut")));
    mode(&r.dir.join("Shut"), 0o700);
    assert!(r.sh.s.app.engine.tether.bring_in().is_empty() && r.dir.join("Shut/DSC00001.png").is_file());
}
