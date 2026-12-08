//! What judge 49a found, in the window: files that stay behind are named and let go along by the person's one answer; a table that only the film names is asked about; a batch waits for the next
//! tape; of several cameras one is chosen; pictures of a camera that come into no album are said. Headless; the card and the cameras are stand-ins, no device of this Mac is opened.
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
#[path = "../../media/tests/card/built.rs"]
mod built;

/// Hosts the plug-in when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
    _one: std::sync::MutexGuard<'static, ()>,
}
impl Rig {
    fn new(name: &str, page: Page) -> Rig {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1")]);
        let _home = pn_base::Home::new();
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend67-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("film")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        app.engine.capture.set_fakes(Some(Fakes::default()));
        app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film/film.pounce")})).unwrap();
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]})).unwrap();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, dir, _home, _one };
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
    fn run(&mut self, s: &str) {
        let Rig { sh, h, .. } = self;
        h.run(s, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{s}: {e}"));
        self.settle()
    }
    #[track_caller]
    fn me(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json
    }
    fn agent(&self, tool: &str, a: Value) -> Result<Value, String> {
        self.sh.s.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    /// What lies there and has this label.
    fn labelled(&self, l: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == l && !n.visible.is_empty()).map(|n| n.path.clone())
    }
    #[track_caller]
    fn press(&mut self, label: &str) {
        let p = self.labelled(label).unwrap_or_else(|| panic!("no '{label}': {}", self.h.dump()));
        self.run(&format!("click {p}"))
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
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
}
impl Drop for Rig {
    fn drop(&mut self) {
        let e = &self.sh.s.app.engine;
        e.decks.end();
        let _ = e.capture.cancel();
        e.tether.end();
        e.watched.end(None);
    }
}
fn picture(f: &Path, grey: f32) {
    pn_media::save_image(f, &pn_media::Image { w: 64, h: 36, px: vec![[grey, grey, grey, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
/// Archive project: the file that was written anew is named, with its folder; each of the three answers does what it says. Afterwards nobody is asked again.
#[test]
fn files_that_stay_behind_are_named_before_an_archive() {
    let mut r = Rig::new("archive", Page::Edit);
    let f = r.dir.join("logo.png");
    picture(&f, 0.2);
    r.me("media_import", json!({"paths": [f]}));
    let there = |to: &Path| std::fs::read_dir(to.join("Media")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let mut archive = |r: &mut Rig, n: usize| {
        let to = r.dir.join(format!("archive-{n}"));
        r.h.platform().save_answers.push_back(Some(to.clone()));
        r.h.ui.run("project.archive");
        r.settle();
        to
    };
    // as it was imported: nobody is asked
    let to = archive(&mut r, 0);
    r.until("it is archived", |_| there(&to) == ["logo.png"]);
    assert!(r.asked().is_none());
    picture(&f, 0.8);
    for (n, (answer, files)) in [("Cancel", None), ("Leave here", Some(0)), ("Let go along", Some(1))].into_iter().enumerate() {
        let to = archive(&mut r, n + 1);
        r.until("it is asked", |r| r.asked().is_some());
        let (title, body) = r.asked().unwrap();
        assert!(title.contains("go along") && body.contains("logo.png") && body.contains(&pn_base::with_tilde(&r.dir.to_string_lossy())), "{title} {body}");
        r.settle();
        r.press(answer);
        match files {
            None => {
                (0..20).for_each(|_| r.settle());
                assert!(!to.exists(), "cancelled")
            }
            Some(k) => {
                r.until("it is archived", |_| to.join("Media").is_dir() || to.join("film.pounce").is_file() || std::fs::read_dir(&to).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "pounce"))));
                (0..10).for_each(|_| r.settle());
                assert_eq!(there(&to).len(), k, "{answer}: {:?}", there(&to))
            }
        }
        assert!(r.asked().is_none());
    }
    let to = archive(&mut r, 9);
    r.until("it is archived", |_| there(&to) == ["logo.png"]);
    assert!(r.asked().is_none());
}
/// The command asks at any time; an agent neither presses nor answers.
#[test]
fn the_command_names_them() {
    let mut r = Rig::new("command", Page::Edit);
    let f = r.dir.join("logo.png");
    picture(&f, 0.2);
    r.me("media_import", json!({"paths": [f]}));
    r.h.ui.run("project.along");
    r.until("it says that all go", |r| r.said().iter().any(|t| t.contains("Every file goes along")));
    picture(&f, 0.8);
    r.h.ui.run("project.along");
    r.until("it is asked", |r| r.asked().is_some());
    let e = r.agent("media_relink", json!({"op": "along", "paths": [f]})).unwrap_err();
    assert!(e.contains("said by the person"), "{e}");
    // (the person's hand that an agent moves is none)
    let app = r.sh.s.app.clone();
    let e = app.activity.for_driver("agent:t".into(), || app.call(&Ctx { actor: "person", ..Ctx::none() }, "media_relink", json!({"op": "along", "paths": [f]}))).map(|o| o.json).unwrap_err();
    assert!(format!("{e:#}").contains("said by the person"), "{e:#}");
    assert_eq!(r.me("media_relink", json!({"op": "along"}))["stay"].as_array().unwrap().len(), 1);
    r.settle();
    r.press("Let go along");
    r.until("it goes", |r| r.me("media_relink", json!({"op": "along"}))["stay"] == json!([]));
}
/// A film that somebody else wrote names a table: the person is asked, with its place, and only their yes reads it.
#[test]
fn a_table_that_only_the_film_names_is_asked_about() {
    let mut r = Rig::new("table", Page::Edit);
    let t = r.dir.join("elsewhere.csv");
    std::fs::write(&t, "Name\nAnn\n").unwrap();
    r.me("title", json!({"op": "from_csv", "path": t, "mapping": {"text": "{Name}"}, "at": 0, "dur": 2}));
    std::fs::write(&t, "Name\nBen\n").unwrap();
    let words = |r: &Rig| r.sh.s.app.project().active().unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.data.is_some()).map(|c| c.gen_params.text("text").to_string()).unwrap();
    // it was chosen here: nobody is asked
    r.settle();
    r.h.ui.run("title.dataUpdate");
    r.until("it is filled", |r| words(r) == "Ben");
    assert!(words(&r) == "Ben" && r.asked().is_none());
    // on another Mac
    std::fs::remove_file(pn_base::support_path().join("Along.json")).unwrap();
    std::fs::write(&t, "Name\nCleo\n").unwrap();
    for (answer, then) in [("Cancel", "Ben"), ("Fill titles", "Cleo")] {
        r.h.ui.run("title.dataUpdate");
        r.until("it is asked", |r| r.asked().is_some());
        let (title, body) = r.asked().unwrap();
        assert!(title.contains("elsewhere.csv") && body.contains(&pn_base::with_tilde(&t.to_string_lossy())), "{title} {body}");
        assert_eq!(words(&r), "Ben");
        r.settle();
        r.press(answer);
        r.until("answered", |r| r.asked().is_none());
        assert_eq!(words(&r), then);
    }
    std::fs::write(&t, "Name\nDora\n").unwrap();
    r.h.ui.run("title.dataUpdate");
    r.settle();
    assert!(words(&r) == "Dora" && r.asked().is_none());
}
/// A batch of two tapes: the window says which one is to be put in, and goes on when the person says that it is.
#[test]
fn a_batch_waits_for_the_next_tape() {
    let mut r = Rig::new("tapes", Page::Edit);
    built::put();
    r.me("capture", json!({"op": "cards", "action": "allow", "id": "Sim.dylib"}));
    r.me("capture", json!({"op": "cards", "action": "look"}));
    r.h.ui.persist.set_bool("section/app/capture", true);
    r.h.ui.run("connections.show");
    let list = json!([{"name": "Wide", "reel": "A001", "in": "01:00:01:00", "out": "01:00:01:10"}, {"name": "Night", "reel": "B002", "in": "01:00:03:00", "out": "01:00:03:10"}, {"name": "Close", "reel": "a001", "in": "01:00:05:00", "out": "01:00:05:10"}]);
    r.me("capture", json!({"op": "batch", "action": "start", "source": "camera:card:Sim/0", "list": list, "preroll": 0.4, "codec": "av1"}));
    r.until("it waits", |r| r.h.tree().nodes.iter().any(|n| n.label == "Put in tape B002"));
    let done = |r: &Rig| r.sh.s.app.engine.decks.batch().done.iter().map(|d| (d.item.name.clone(), d.item.reel.clone(), d.error.clone())).collect::<Vec<_>>();
    let one = |n: &str, reel: &str| (n.to_string(), reel.to_string(), String::new());
    assert_eq!(done(&r), [one("Wide", "A001"), one("Close", "a001")], "what is on one tape is recorded together");
    // nobody but the person says that it is in
    let e = r.agent("capture", json!({"op": "batch", "action": "tape"})).unwrap_err();
    assert!(e.contains("the person at this Mac puts a tape"), "{e}");
    // (seen whole, then pressed)
    for _ in 0..200 {
        let n = r.h.tree().nodes.iter().find(|n| n.path.ends_with("cards.tape_in")).cloned().unwrap();
        if n.visible.h > n.rect.h - 1.0 {
            break;
        }
        let (scroll, seen) = r.h.tree().nodes.iter().find(|x| x.path.ends_with("inspector/body/scroll")).map(|x| (x.path.clone(), x.visible)).unwrap();
        let dy = (seen.cy() - n.rect.cy()).clamp(-120.0, 120.0).round();
        r.run(&format!("scroll {scroll} 0 {dy}"))
    }
    r.press("Tape is in");
    r.until("it is recorded", |r| !r.sh.s.app.engine.decks.batch().on);
    assert_eq!(done(&r), [one("Wide", "A001"), one("Close", "a001"), one("Night", "B002")]);
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("3 of 3 recorded")));
}
/// Two cameras are connected: the window asks which, and connects that one. Another film is opened: the person is told where the pictures are; back in the first one they come into its album.
#[test]
fn of_two_cameras_one_is_chosen_and_its_pictures_have_an_album() {
    let mut r = Rig::new("cameras", Page::Photo);
    let (a, b) = (Simulated::standard(), Simulated::sony());
    r.sh.s.app.engine.tether.stand_in(a);
    r.sh.s.app.engine.tether.stand_in_too("ILCE-7RM5", b.clone());
    r.h.ui.run("photo.tether");
    r.settle();
    r.press("Connect");
    r.until("it is asked which", |r| r.said().iter().any(|t| t.contains("several cameras") || t.contains("Several cameras")) && r.labelled("Camera").is_some());
    let p = r.h.tree().nodes.iter().find(|n| n.path.ends_with("tether/which")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {p}"));
    r.press("ILCE-7RM5");
    r.press("Connect");
    r.until("it is connected", |r| r.sh.s.app.engine.tether.status().is_some_and(|s| s.camera.contains("ILCE-7RM5")));
    let album = |r: &Rig| r.sh.s.app.project().sequences.values().filter(|s| s.album && s.name == "Tethered").map(|s| s.video[0].clips.len()).sum::<usize>();
    b.pressed().unwrap();
    r.until("the first", |r| album(r) == 1);
    r.me("project", json!({"op": "save"}));
    r.me("project", json!({"op": "new", "path": r.dir.join("film/other.pounce")}));
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("“film”") && t.contains("come into no album")));
    b.pressed().unwrap();
    r.until("it lies in its folder", |r| r.sh.s.app.engine.tether.status().is_some_and(|s| s.shots == 2));
    assert_eq!(album(&r), 0);
    r.me("project", json!({"op": "save"}));
    r.me("project", json!({"op": "open", "path": r.dir.join("film/film.pounce")}));
    r.until("both", |r| album(r) == 2);
    // and it goes on
    b.pressed().unwrap();
    r.until("the third", |r| album(r) == 3);
}
/// The same where another project is opened before the first picture came: there is no album yet, and one is made, for all of them.
#[test]
fn pictures_that_came_before_there_was_an_album_have_one() {
    let mut r = Rig::new("none-yet", Page::Photo);
    let c = Simulated::sony();
    r.sh.s.app.engine.tether.stand_in(c.clone());
    r.me("capture", json!({"op": "tether", "action": "start", "new_album": "Studio"}));
    r.settle();
    r.me("project", json!({"op": "save"}));
    r.me("project", json!({"op": "new", "path": r.dir.join("film/other.pounce")}));
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("come into no album")));
    c.pressed().unwrap();
    r.until("it lies in its folder", |r| r.sh.s.app.engine.tether.status().is_some_and(|s| s.shots == 1));
    r.me("project", json!({"op": "save"}));
    r.me("project", json!({"op": "open", "path": r.dir.join("film/film.pounce")}));
    let albums = |r: &Rig| r.sh.s.app.project().sequences.values().filter(|s| s.album && s.name.starts_with("Studio")).map(|s| s.video[0].clips.len()).collect::<Vec<_>>();
    r.until("it is in its album", |r| albums(r) == [1]);
    c.pressed().unwrap();
    r.until("the second", |r| albums(r) == [2]);
}
