//! b-mend64 by hand: MPEG-2 in fields that macOS does not read exactly says so where it comes in and where it is looked at. (The rig is b_parts7's.)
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
        let dir = std::env::temp_dir().join(format!("pounce-b-mend64-{name}-{}", std::process::id()));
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

/// Into the pool, from the Finder, onto the timeline; in the Inspector; in both languages. (files/mpeg2-fields.ts was made by media/b_mend64_fields.)
#[test]
fn what_is_not_exact_is_said() {
    for (way, lang, want, row) in [
        ("pool", Lang::Zh, "broadcast.ts：macOS 无法完全精确地读取这种 MPEG-2", ("精确度", "要求精确时请先转为 ProRes")),
        ("Finder", Lang::En, "broadcast.ts: small squares of the picture may look a little different", ("Accuracy", "make ProRes of it")),
        ("timeline", Lang::Zh, "broadcast.ts：macOS 无法完全精确地读取这种 MPEG-2", ("精确度", "要求精确时请先转为 ProRes")),
    ] {
        let mut r = Rig::new(&format!("fields-{way}"), lang);
        let f = r.dir.join("broadcast.ts");
        std::fs::write(&f, include_bytes!("files/mpeg2-fields.ts")).unwrap();
        match way {
            "pool" => r.drop_in(&f),
            "Finder" => r.opened(&f),
            _ => {
                let Rig { sh, h, .. } = &mut r;
                drop(pn_views::verbs::cut::import_then_place(&sh.s, &mut h.ui, "Drop".into(), vec![pn_views::verbs::cut::Part::File(f.clone())], json!({"mode": "append", "sources": [{}]}), None))
            }
        }
        r.until(&format!("{way}: it is said"), |r| r.said().iter().any(|t| t.contains(want)));
        r.until("it came in", |r| r.sh.s.app.project().media.len() == 1);
        let id = *r.sh.s.app.project().media.keys().next().unwrap();
        r.sh.s.sel.clear();
        r.sh.s.sel.add(pn_views::Obj::Media(id));
        r.settle();
        let t = r.h.tree().dump();
        assert!(t.lines().any(|l| l.contains(row.0)) && t.contains(row.1), "{way}: {t}");
        assert!(!t.contains("not_exact") && !t.contains("dual prime"), "{way}: {t}");
    }
}
