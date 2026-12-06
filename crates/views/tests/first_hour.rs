//! A person's first hour: the guide of the first start speaks of photos too, About opens the licences, and what a full disk keeps from being done is said.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{Document, Project};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;

/// The window as it opens, with the settings that lie on the disk.
struct Start {
    sh: pn_views::Shell,
    h: Headless,
}
impl Start {
    fn new(l: Lang) -> Start {
        pn_ui::i18n::set_thread_lang(Some(l));
        let mut sh = pn_views::Shell::new(App::new(Engine::new()));
        (sh.s.real, sh.s.open) = (true, false);
        let p = pn_views::prefs::Prefs::load();
        sh.s.set_prefs(pn_views::prefs::Prefs { language: pn_views::prefs::language_value(l), ..p });
        let mut h = Headless::new(1280.0, 800.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Start { sh, h };
        r.wait();
        r
    }
    fn wait(&mut self) {
        let Start { sh, h } = self;
        for _ in 0..10 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, s: &str) {
        let Start { sh, h } = self;
        if let Err(e) = h.run(s, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{s}: {e:#}\n{}", h.dump())
        }
        self.wait()
    }
    /// The step that is shown, where it stands, and whether it shows what it does.
    fn step(&self) -> Option<(String, String, bool)> {
        let n = self.h.tree().nodes.iter().find(|n| n.path.contains("step.") && n.role == Role::Text)?;
        Some((n.label.clone(), n.value.clone(), self.h.tree().nodes.iter().any(|n| n.path.ends_with("demo") && n.role == Role::Image)))
    }
    #[track_caller]
    fn button(&self, name: &str) -> String {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.label == name && !n.visible.is_empty()).unwrap_or_else(|| panic!("no '{name}'\n{}", self.h.dump())).path.clone()
    }
    /// What the window says where its path has this in it.
    fn text(&self, of: &str) -> String {
        self.h.tree().nodes.iter().filter(|n| n.path.contains(of)).map(|n| n.label.clone()).collect::<Vec<_>>().join("\n")
    }
    /// With the demo project open, the application in the Inspector.
    fn project(&mut self, l: Lang) {
        self.run(&format!("click {}", self.button(if l == Lang::Zh { "开始" } else { "Start" })));
        self.run("key escape");
        pn_views::start::demo(&mut self.sh.s).unwrap();
        self.wait();
    }
}

// ------------------------------------------------------------------ the guide of the first start
/// Whoever comes for photos: the guide has an album, developing on the Photo page and a catalogue of Lightroom, in Chinese and in English, each with its command and
/// a picture of what it does; writing files stays the last step, for films and photos alike.
#[test]
fn the_guide_speaks_of_photos_too() {
    let words = |l: Lang| match l {
        Lang::Zh => ["把照片放进相册", "在照片页调整一张照片", "导入 Lightroom 目录：相册、星级和调整", "第 7 步，共 10 步"],
        _ => ["Put photos into an album", "Develop a photo on the Photo page", "Bring over a Lightroom catalogue: its albums, stars and edits", "Step 7 of 10"],
    };
    for l in [Lang::En, Lang::Zh] {
        let _home = pn_base::Home::new();
        let mut r = Start::new(l);
        r.run(&format!("click {}", r.button(if l == Lang::Zh { "开始" } else { "Start" })));
        for _ in 0..6 {
            r.run("key right")
        }
        let w = words(l);
        let mut seen = vec![];
        for i in 0..3 {
            let (said, at, shows) = r.step().unwrap_or_else(|| panic!("{}", r.h.dump()));
            assert!(shows, "'{said}' shows nothing of what it does");
            if i == 0 {
                assert_eq!(at, w[3]);
            }
            seen.push(said);
            r.run("key right");
        }
        assert_eq!(seen, w[..3], "{l:?}");
        let commands: Vec<String> = r.h.tree().nodes.iter().map(|n| n.label.clone()).collect();
        assert!(r.step().is_some() && commands.iter().any(|c| c == if l == Lang::Zh { "演示项目" } else { "Demo project" }), "the last is the one that writes files\n{}", r.h.dump());
    }
}
fn jpeg(f: &std::path::Path) {
    let px = (0..90 * 60u32).map(|k| [0.2 + 0.006 * (k % 90) as f32, 0.4, 0.3 + 0.008 * (k / 90) as f32, 1.0]).collect();
    pn_media::save_image(f, &pn_media::Image { w: 90, h: 60, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap();
}
/// A catalogue with one photo in the folder `there` (as Lightroom keeps them: tables of files, folders and images).
fn catalogue(d: &std::path::Path) -> PathBuf {
    let f = d.join("Mine.lrcat");
    let sql = format!("CREATE TABLE AgLibraryRootFolder(id_local, absolutePath, name); CREATE TABLE AgLibraryFolder(id_local, pathFromRoot, rootFolder); CREATE TABLE AgLibraryFile(id_local, baseName, extension, folder); CREATE TABLE Adobe_images(id_local, rootFile, rating);
CREATE TABLE AgLibraryCollection(id_local, name, parent, creationId); CREATE TABLE Adobe_imageDevelopSettings(image, text);
INSERT INTO AgLibraryRootFolder VALUES(4,'{}/','there'); INSERT INTO AgLibraryFolder VALUES(3,'',4); INSERT INTO AgLibraryFile VALUES(2,'b','jpg',3); INSERT INTO Adobe_images VALUES(1,2,3);", d.join("there").display());
    let o = std::process::Command::new("/usr/bin/sqlite3").arg(&f).arg(sql).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    f
}
/// The steps of photos are marked by what the project shows, as the others are, and an album is no film: its photos mark none of the steps of a film.
#[test]
fn the_steps_of_photos_are_marked_by_the_project() {
    let d = std::env::temp_dir().join(format!("pn-first-hour-{}", std::process::id()));
    std::fs::create_dir_all(d.join("there")).unwrap();
    jpeg(&d.join("a.jpg"));
    jpeg(&d.join("there/b.jpg"));
    let app = App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() })));
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    let done = || pn_views::guide::done(&app.engine.doc.snapshot()).into_iter().filter(|x| x.1).map(|x| x.0).collect::<Vec<_>>();
    let all: Vec<&str> = pn_views::guide::done(&Project::default()).into_iter().map(|x| x.0).collect();
    assert_eq!(all, ["import", "place", "trim", "grade", "sound", "title_step", "album", "develop", "lightroom", "deliver"]);
    let m = call("media_import", json!({"paths": [d.join("a.jpg")]}));
    let id = m["imported"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(done(), ["import"]);
    let a = call("photo", json!({"op": "album", "name": "A", "ids": [id]}));
    assert_eq!(done(), ["import", "album"], "{a}");
    call("photo", json!({"op": "edit", "album": a["album"], "ids": [id], "values": {"exposure": 0.5}}));
    assert_eq!(done(), ["import", "album", "develop"]);
    call("photo", json!({"op": "take_over", "path": catalogue(&d)}));
    assert_eq!(done(), ["import", "album", "develop", "lightroom"]);
    for f in ["a.jpg", "there/b.jpg", "Mine.lrcat"] {
        std::fs::remove_file(d.join(f)).unwrap()
    }
    std::fs::remove_dir(d.join("there")).unwrap();
    std::fs::remove_dir(&d).unwrap();
}

// ------------------------------------------------------------------ About
/// About has a line that opens the licence of Pounce and those of what it is made of, in either language; what opens is the two files (nothing is opened here).
#[test]
fn about_opens_the_licences() {
    for (l, name) in [(Lang::En, "Licences"), (Lang::Zh, "许可证")] {
        let _home = pn_base::Home::new();
        let mut r = Start::new(l);
        r.project(l);
        r.run("command app.about");
        let b = r.button(name);
        assert!(r.h.platform().log.iter().all(|l| !l.starts_with("open_text")));
        r.run(&format!("click {b}"));
        let opened: Vec<&String> = r.h.platform().log.iter().filter(|l| l.starts_with("open_text")).collect();
        let files: Vec<&str> = opened.first().map_or(vec![], |o| o.split(' ').skip(1).collect());
        assert!(opened.len() == 1 && files.len() == 2 && files[0].ends_with("/LICENSE") && files[1].ends_with("/THIRD-PARTY-LICENSES.md"), "{opened:?}");
        assert!(files.iter().all(|f| std::path::Path::new(f).is_file()), "{files:?}");
    }
}

// ------------------------------------------------------------------ a full disk
/// The first start of this version could not keep the library of before: the window says so at once, and New versions says it with its reason. Where it cannot be
/// written down when it was looked for new versions, it is not looked, and that is said.
#[test]
fn what_a_full_disk_keeps_from_being_done_is_said() {
    let _home = pn_base::Home::new();
    let at = pn_base::support_dir();
    std::fs::write(at.join("settings.json"), "{\"language\": 2}").unwrap();
    std::fs::write(at.join(format!(".Before {}", pn_commands::updates::own())), "").unwrap();
    std::fs::create_dir_all(at.join("Updates.json/x")).unwrap();
    assert!(pn_commands::updates::keep_before().is_err(), "the test is of something else");
    let mut r = Start::new(Lang::En);
    let not_kept = format!("Settings and presets as they were before {} could not be kept", pn_commands::updates::own());
    let toast = r.h.tree().nodes.iter().any(|n| n.role == Role::Toast && n.label.contains(&not_kept));
    // switched on, it would look now: it cannot write that down
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = asked.clone();
    r.sh.s.app.updates.stand_in(move || {
        n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(b"[]".to_vec())
    });
    r.project(Lang::En);
    let p = r.sh.s.prefs.clone();
    r.sh.s.set_prefs(pn_views::prefs::Prefs { updates: true, ..p });
    r.sh.s.app.updates.allow(true);
    // (it is thought of every ten minutes)
    for _ in 0..8 {
        let Start { sh, h } = &mut r;
        h.step(100.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    r.run("command app.updates");
    let said = r.text("updates");
    let seen = [("a message at the start", toast), ("why nothing was kept", said.contains(&format!("{not_kept}: "))), ("why it does not look", said.contains("Pounce does not look: it cannot write down when it looked ("))];
    let missing: Vec<&str> = seen.iter().filter(|x| !x.1).map(|x| x.0).collect();
    assert!(missing.is_empty(), "not said: {missing:?}\n{said}");
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
}
