//! b-parts7 by hand: projects of other programs that are folders (dropped, opened from the Finder), and sound in DTS (dropped into the pool, onto the timeline, opened).
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[allow(dead_code)]
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
#[allow(dead_code)]
impl Rig {
    fn new(name: &str, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-parts7-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = App::new(Engine::new());
        call(&app, "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "discard": true}));
        call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        app.engine.doc.save(Some(&dir.join("film.pounce"))).unwrap();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir, _home };
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        for _ in 0..2000 {
            if f(self) {
                return;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}: {:?}\n{}", self.said(), self.h.tree().dump());
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn timelines(&self) -> Vec<String> {
        self.sh.s.app.project().sequences.values().map(|s| s.name.clone()).collect()
    }
    fn medium(&self, name: &str) -> Option<(bool, String)> {
        self.sh.s.app.project().media.values().find(|m| m.name == name).map(|m| (m.offline, m.path.clone()))
    }
    /// Dropped into the media pool.
    fn drop_in(&mut self, f: &Path) {
        let Rig { sh, h, .. } = self;
        pn_views::verbs::media::import(&mut sh.s, &mut h.ui, vec![f.to_string_lossy().into_owned()], 0);
    }
    /// Opened from the Finder.
    fn opened(&mut self, f: &Path) {
        let Rig { sh, h, .. } = self;
        pn_views::verbs::document::open_files(&mut sh.s, &mut h.ui, vec![f.to_path_buf()]);
    }
}

/// Libraries and projects that are folders say what to do instead, whatever the way in; nothing of their insides comes.
#[test]
fn a_library_of_another_program_says_what_to_do() {
    for (lang, want) in [
        (Lang::Zh, ["Trip.fcpbundle 是 Final Cut Pro 的项目：请在其中导出时间线（FCPXML），再导入该文件", "Home.imovielibrary 是 iMovie 的项目：请在其中导出成片，字幕导出为 SRT，再导入", "Song.logicx 是 Logic Pro 的项目：请在其中导出时间线（FCPXML, AAF），再导入该文件"]),
        (Lang::En, ["Trip.fcpbundle is a project of Final Cut Pro: export its timeline there (FCPXML), and import that", "Home.imovielibrary is a project of iMovie: export the movie there, its captions as SRT, and import those", "Song.logicx is a project of Logic Pro: export its timeline there (FCPXML, AAF), and import that"]),
    ] {
        let mut r = Rig::new(&format!("libraries-{lang:?}"), lang);
        for (name, want) in ["Trip.fcpbundle", "Home.imovielibrary", "Song.logicx"].into_iter().zip(want) {
            let d = r.dir.join(name);
            std::fs::create_dir_all(d.join("Render Files")).unwrap();
            wav(&d.join("Render Files/a.wav"));
            for way in ["pool", "Finder"] {
                let n = r.said().len();
                match way {
                    "pool" => r.drop_in(&d),
                    _ => r.opened(&d),
                }
                r.until(&format!("{name}, {way}: it is said"), |r| r.said().len() > n);
                r.settle();
                let t = r.said().pop().unwrap();
                assert!(t.contains(want), "{name}, {way}: {t}");
                assert!(r.sh.s.app.project().media.is_empty(), "{name}, {way}: something came in");
            }
        }
    }
}
/// A film whose sound is DTS says so when it comes in: into the pool, from the Finder, onto the timeline.
#[test]
fn a_film_with_dts_says_so_whatever_the_way() {
    let mut made = None;
    for way in ["pool", "Finder", "timeline"] {
        let mut r = Rig::new(&format!("dts-{way}"), Lang::Zh);
        let f = r.dir.join("film.ts");
        let args = ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=1", "-f", "lavfi", "-i", "sine=440:d=1:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-ac", "6", "-strict", "-2", "-c:a", "dca", "-threads", "4"];
        match &made {
            Some(b) => std::fs::write(&f, b).unwrap(),
            None => {
                if !std::process::Command::new("ffmpeg").args(args).arg(&f).status().is_ok_and(|s| s.success()) {
                    return pn_base::skips::missing("ffmpeg");
                }
                made = Some(std::fs::read(&f).unwrap())
            }
        }
        match way {
            "pool" => r.drop_in(&f),
            "Finder" => r.opened(&f),
            _ => {
                let Rig { sh, h, .. } = &mut r;
                drop(pn_views::verbs::cut::import_then_place(&sh.s, &mut h.ui, "Drop".into(), vec![pn_views::verbs::cut::Part::File(f.clone())], json!({"mode": "append", "sources": [{}]}), None))
            }
        }
        r.until(&format!("{way}: it is said"), |r| r.said().iter().any(|t| t.contains("DTS")));
        let said = r.said();
        assert!(said.iter().any(|t| t.contains("film.ts") && t.contains("DTS") && t.contains("WAV")), "{way}: {said:?}");
        r.until("it came in", |r| r.sh.s.app.project().media.len() == 1);
    }
}
/// fmt-media-extensions: who reads a file that Pounce does not read itself is said where the file is looked at.
#[test]
fn who_reads_a_file_is_said() {
    let mut r = Rig::new("reader", Lang::Zh);
    let f = r.dir.join("tape.dv");
    if !std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=720x576:r=25:d=0.4", "-c:v", "dvvideo", "-pix_fmt", "yuv420p"]).arg(&f).status().is_ok_and(|s| s.success()) {
        return pn_base::skips::missing("ffmpeg");
    }
    r.drop_in(&f);
    r.until("it came in", |r| r.sh.s.app.project().media.len() == 1);
    let id = *r.sh.s.app.project().media.keys().next().unwrap();
    r.sh.s.sel.clear();
    r.sh.s.sel.add(pn_views::Obj::Media(id));
    r.settle();
    let t = r.h.tree().dump();
    let row = t.lines().find(|l| l.contains("读取方式")).unwrap_or_else(|| panic!("{t}"));
    assert!(row.contains("macOS"), "{row}");
    assert!(!t.contains("AVFoundation"), "{t}");
}
fn wav(f: &Path) {
    let mut b = b"RIFF\x24\x10\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    b.extend(48000u32.to_le_bytes());
    b.extend(96000u32.to_le_bytes());
    b.extend(b"\x02\0\x10\0data\0\x10\0\0");
    b.extend([0u8; 4096]);
    std::fs::write(f, b).unwrap()
}
