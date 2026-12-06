//! What judge 36 found in the window : a programme of somebody else is opened by hand, and photos of the library of the system go into one folder that a person knows by its name.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::Picked;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Rig {
    fn new(p: Project, page: Page) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("b42-{}-{:x}", std::process::id(), Instant::now().elapsed().as_nanos() as u64 ^ &_home as *const _ as u64));
        std::fs::create_dir_all(&dir).unwrap();
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = page;
        let h = Headless::new(2900.0, 2400.0, 1.0);
        let mut r = Rig { sh, h, dir, _home };
        r.settle();
        r
    }
    fn frames(&mut self, n: usize) {
        let Rig { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn settle(&mut self) {
        self.frames(4);
        let Rig { sh, h, .. } = self;
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn go(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, ok: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !ok(self) {
            assert!(Instant::now() < end, "{what}: {:?}", self.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
            self.frames(1);
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    #[track_caller]
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.settle();
        o
    }
}
impl Drop for Rig {
    /// The folder of its own name that it made.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Photos that are picked one after the other lie in one folder, with the name that it has in the language of the interface; nothing is left of where they were put at first.
#[test]
fn photos_go_into_one_folder() {
    let mut r = Rig::new(Project { name: "Harbour".into(), next_id: 100, ..Default::default() }, Page::Media);
    let (from, to) = (r.dir.join("library"), r.dir.join("Disk"));
    [&from, &to].into_iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
    let mut first = vec![];
    for n in 1..=2usize {
        let mut pick = Picked::new().unwrap();
        let f = from.join(format!("{n}.tmp"));
        pn_audio::offline::write_wav(&f, 48_000, 1, 16, &vec![0.1 * n as f32; 48_000]).unwrap();
        // (both are called alike, as photos of two cameras are)
        pick.take(&f, "IMG_0001.wav").unwrap();
        first.push(pick.files[0].clone());
        r.h.platform().photo_answers.push_back(pick);
        r.h.platform().open_answers.push_back(vec![to.clone()]);
        r.h.ui.run("media.photos");
        r.until("the photo in the project", |r| r.p().media.len() == n);
    }
    let mut v: Vec<String> = r.p().media.values().map(|m| m.path.strip_prefix(&*to.to_string_lossy()).expect("in the folder that was chosen").to_string()).collect();
    v.sort();
    println!("{v:?}");
    assert!(v.iter().all(|p| p.starts_with("/Photo library/IMG_0001")) && v[0] != v[1], "{v:?}");
    r.settle();
    assert!(first.iter().all(|f| !f.exists() && !f.parent().unwrap().parent().unwrap().exists()), "{first:?}");
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let mut pick = Picked::new().unwrap();
    let f = from.join("3.tmp");
    std::fs::write(&f, b"x").unwrap();
    pick.take(&f, "a.heic").unwrap();
    assert_eq!(pick.files[0].parent().unwrap().file_name().unwrap(), "照片图库");
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
}
/// A recording with a bed and objects is chosen, and opened as a timeline; one without says so, and where nothing is chosen the command says what it needs.
#[test]
fn a_programme_is_opened_from_the_pool() {
    let mut p = Project { name: "Mix".into(), next_id: 100, ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), ..Default::default() });
    let mut r = Rig::new(p, Page::Media);
    let tone = r.dir.join("tone.wav");
    pn_audio::offline::write_wav(&tone, 48_000, 1, 24, &vec![0.1; 48_000]).unwrap();
    let m = r.call("media_import", json!({"paths": [tone]}))["imported"][0]["id"].clone();
    r.call("place", json!({"source": {"media": m}, "mode": "append"}));
    let f = r.dir.join("programme.wav");
    r.call("audio_bus", json!({"op": "objects", "path": f}));
    let cut = r.p().active_sequence;
    let of = |v: &Value| pn_commands::args::parse_id(v.as_str().unwrap()).unwrap();
    let adm = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    r.sh.s.click(pn_views::Obj::Media(of(&adm)), None);
    r.settle();
    r.h.ui.run("media.openObjects");
    r.until("the programme as a timeline", |r| r.p().sequences.len() == 2);
    let q = r.p().active().unwrap().clone();
    assert!(q.id != cut && q.audio.iter().any(|t| !t.clips.is_empty()), "{:?}", q.name);
    // a recording that is none
    r.sh.s.click(pn_views::Obj::Media(of(&m)), None);
    r.settle();
    r.h.ui.run("media.openObjects");
    r.until("why not", |r| r.sh.s.notices.iter().any(|n| n.text.contains("objects")));
    assert_eq!(r.p().sequences.len(), 2);
}
