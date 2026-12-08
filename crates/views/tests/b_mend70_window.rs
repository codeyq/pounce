//! b-mend70 in the window (faults 5 and 6 of judge 52): everything that an archive lacks is named, each once; an archive that was not made is told until it was read, and can be tried again; quitting in the middle of
//! one asks, and whoever quits leaves nothing half behind. Headless, no device.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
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
    fn new(name: &str) -> Rig {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend70-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("film")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        app.call(&Ctx::none(), "project", json!({"op": "new", "path": dir.join("film/film.pounce")})).unwrap();
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]})).unwrap();
        let mut r = Rig { sh: Shell::new(app), h: Headless::new(1440.0, 900.0, 1.0), dir, _home, _one };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.s.page = Page::Edit;
        r.sh.s.open = true;
        r.settle();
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
        self.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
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
        let end = Instant::now() + Duration::from_secs(60);
        while !f(self) {
            assert!(Instant::now() < end, "never happened: {what}: {:?}", self.asked());
            self.settle()
        }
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
fn picture(f: &Path, grey: f32) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    pn_media::save_image(f, &pn_media::Image { w: 64, h: 36, px: vec![[grey, grey, grey, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
/// A sound that takes a while to copy: what lies behind it nobody reads, and it takes no room.
fn long(f: &Path) {
    use std::io::{Seek, SeekFrom, Write};
    pn_audio::offline::write_wav(f, 48000, 2, 16, &vec![0.1f32; 96000]).unwrap();
    let mut x = std::fs::OpenOptions::new().write(true).open(f).unwrap();
    let end = x.seek(SeekFrom::End(0)).unwrap();
    x.write_all(&[&b"junk"[..], &1_000_000_000u32.to_le_bytes()].concat()).unwrap();
    x.set_len(end + 8 + 1_000_000_000).unwrap()
}
/// Seventy recordings of a disk that is not connected, two of them of one name: each is named once, with the reason once for all of them; what is here is not named.
#[test]
fn each_is_named_once() {
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(&format!("once-{lang:?}"));
        let d = r.dir.join("Disk");
        let mut all: Vec<PathBuf> = (0..70).map(|i| d.join(format!("p{i:02}.png"))).collect();
        all.push(d.join("Other/p07.png"));
        all.iter().for_each(|f| picture(f, 0.4));
        let here = r.dir.join("film/here.png");
        picture(&here, 0.2);
        all.push(here);
        for f in &all {
            r.me("media_import", json!({"paths": [f], "as_sequence": false}));
        }
        std::fs::rename(&d, r.dir.join("Unplugged")).unwrap();
        pn_ui::i18n::set_thread_lang(Some(lang));
        r.archive("archive");
        r.until("it is said", |r| r.asked().is_some());
        let body = r.asked().unwrap().1;
        for i in 0..70 {
            assert_eq!(body.matches(&format!("p{i:02}.png")).count(), 1, "p{i:02}.png in {body}")
        }
        // (two of one name are two)
        assert!(body.contains("p07.png (2)") && !body.contains("here.png") && body.lines().count() == 2, "{body}");
        r.settle();
        // (it scrolls: its buttons are in the window)
        let ok = r.h.tree().nodes.iter().find(|n| n.label == pn_ui::i18n::tr("ui.ok").text && !n.visible.is_empty()).map(|n| n.rect);
        assert!(ok.is_some_and(|r| r.b() < 900.0), "{ok:?}");
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
    }
}
/// It failed: that is told, with the reason, until it was read. What was in the way is taken away, and Retry makes it.
#[test]
fn an_archive_that_was_not_made_is_told_and_made_again() {
    use std::os::unix::fs::PermissionsExt;
    let mut r = Rig::new("failed");
    let f = r.dir.join("film/p.png");
    picture(&f, 0.4);
    r.me("media_import", json!({"paths": [f], "as_sequence": false}));
    let mode = |m: u32| std::fs::set_permissions(&f, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    let to = r.archive("archive");
    r.until("it is told", |r| r.asked().is_some());
    let (title, body) = r.asked().unwrap();
    assert!(title.contains("not archived") && body.contains("archive"), "{title}: {body}");
    (0..20).for_each(|_| r.settle());
    assert!(r.asked().is_some() && !to.exists());
    mode(0o644);
    r.press("Retry");
    r.until("it is made", |_| to.join("manifest.json").is_file());
    (0..10).for_each(|_| r.settle());
    assert!(r.asked().is_none() && to.join("Media/p.png").is_file());
    // one that the person stops themselves is told nobody
    let s = r.dir.join("film/s.wav");
    long(&s);
    r.me("media_import", json!({"paths": [s]}));
    r.archive("stopped");
    r.until("it is being made", |r| r.sh.s.tasks.running() > 0);
    r.sh.s.tasks.list().iter().for_each(|t| t.cancel());
    r.until("it has ended", |r| r.sh.s.tasks.running() == 0);
    (0..10).for_each(|_| r.settle());
    assert!(r.asked().is_none(), "{:?}", r.asked());
    std::fs::remove_file(&s).unwrap()
}
/// Quitting in the middle of one asks. Who goes on archiving has an archive; who quits has nothing half of one, and Pounce is gone when that is so.
#[test]
fn quitting_in_the_middle_asks() {
    let mut r = Rig::new("quit");
    let s = r.dir.join("film/s.wav");
    long(&s);
    r.me("media_import", json!({"paths": [s]}));
    r.me("project", json!({"op": "save"}));
    r.settle();
    let begins = |r: &mut Rig, n: &str| {
        let to = r.archive(n);
        r.until("it is being made", |r| r.sh.s.tasks.running() > 0);
        let Rig { sh, h, .. } = &mut *r;
        assert!(!pn_views::leave::may_quit(&mut sh.s, &mut h.ui));
        r.settle();
        assert!(r.asked().is_some_and(|a| a.0.contains("archived?")), "{:?}", r.asked());
        to
    };
    let to = begins(&mut r, "kept");
    r.press("Keep archiving");
    assert!(r.asked().is_none());
    r.until("it is made", |_| to.join("manifest.json").is_file());
    r.until("it has ended", |r| r.sh.s.tasks.running() == 0);
    (0..10).for_each(|_| r.settle());
    assert!(!r.sh.s.win.leave.closing());
    let to = begins(&mut r, "left");
    r.press("Quit");
    let end = Instant::now() + Duration::from_secs(60);
    while r.sh.s.tasks.running() > 0 {
        assert!(Instant::now() < end, "it does not end");
        r.settle()
    }
    (0..10).for_each(|_| r.settle());
    let there: Vec<String> = std::fs::read_dir(&r.dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("left")).collect();
    assert!(!to.exists() && there.is_empty(), "{there:?}");
    assert!(r.sh.s.win.leave.closing());
    std::fs::remove_file(&s).unwrap()
}
