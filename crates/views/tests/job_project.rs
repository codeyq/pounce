//! V-6, Z1 in the window: what runs in the background belongs to the project it was started for. Another one that is open when it ends (here a copy
//! with the same ids) stays as it is, nothing in it is selected, and the window says which project it was for.
use pn_base::Id;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::verbs::cut::{Part, import_then_place};
use pn_views::verbs::{document, grade, media};
use pn_views::{Kind, Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Tenths of a second of a tone, 48 kHz mono 16 bit.
fn tone(hz: usize, tenths: u32) -> Vec<u8> {
    let n = tenths * 4_800;
    let mut d = b"RIFF".to_vec();
    d.extend((36 + n * 2).to_le_bytes());
    d.extend(b"WAVEfmt ");
    for x in [16u32, 1 | 1 << 16, 48_000, 96_000, 2 | 16 << 16] {
        d.extend(x.to_le_bytes());
    }
    d.extend(b"data");
    d.extend((n * 2).to_le_bytes());
    (0..n).for_each(|i| d.extend((((i as usize * hz / 48_000 % 2) as i16) * 4000).to_le_bytes()));
    d
}
impl Rig {
    /// `film.pounce` with three clips is open; `copy.pounce` is a copy of it.
    fn new(name: &str) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-jobs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sound")).unwrap();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "film", "discard": true}));
        call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        for _ in 0..3 {
            call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
        }
        std::fs::write(dir.join("sound/long.wav"), tone(440, 150)).unwrap();
        let m = call("media_import", json!({"paths": [dir.join("sound/long.wav")]}))["imported"][0]["id"].clone();
        call("place", json!({"source": {"media": m}, "mode": "overwrite", "track": "A1", "at": "0f"}));
        // what grading by itself finds is not what they have
        let q = app.project().active().unwrap().clone();
        let dim = |p: &mut Project| q.video[0].clips.iter().try_for_each(|c| edit::mutate_grade(p, q.id, c.id, |g| g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).unwrap().params.set_f(schemas::node(), "exposure", 0.83)));
        app.engine.doc.edit("dim", "", dim).unwrap();
        app.engine.doc.save(Some(&dir.join("film.pounce"))).unwrap();
        std::fs::copy(dir.join("film.pounce"), dir.join("copy.pounce")).unwrap();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), dir, _home };
        r.steps(8);
        r
    }
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    /// `f` in a pass of the window.
    fn pass(&mut self, mut f: impl FnMut(&mut Shell, &mut Ui)) {
        let Rig { sh, h, .. } = self;
        let mut f = Some(&mut f);
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.ui(ui);
            if let Some(f) = f.take() {
                f(sh, ui)
            }
        });
    }
    /// `n` files in a folder of their own: reading them takes longer than opening a project.
    fn files(&self, folder: &str, n: usize) -> Vec<PathBuf> {
        let d = self.dir.join(folder);
        std::fs::create_dir_all(&d).unwrap();
        (0..n)
            .map(|i| {
                let f = d.join(format!("{i:03}.wav"));
                std::fs::write(&f, tone(200 + i, 1)).unwrap();
                f
            })
            .collect()
    }
    fn open(&self, name: &str) {
        self.leave(Ready::read(&self.dir.join(name)).unwrap());
    }
    /// Whether the work had ended before the other project came: then it is done where it belongs, and there is nothing to say.
    fn leave(&self, next: Ready) -> bool {
        let doc = &self.sh.s.app.engine.doc;
        let done = doc.history().len() > 1;
        doc.switch(next);
        done
    }
    fn state(&self) -> String {
        serde_json::to_string(&*self.sh.s.app.engine.doc.snapshot()).unwrap()
    }
    #[track_caller]
    fn wait(&mut self) {
        let end = Instant::now() + Duration::from_secs(120);
        while self.sh.s.tasks.running() > 0 {
            assert!(Instant::now() < end, "the work does not end");
            self.steps(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// The project that is open is as it was opened, whatever ends now; what was said.
    #[track_caller]
    fn untouched(&mut self, what: &str, then: &str) {
        self.wait();
        self.steps(12);
        let doc = &self.sh.s.app.engine.doc;
        assert!(self.state() == then && doc.history().len() == 1, "{what}: the copy was changed: {:?}", doc.history().iter().map(|x| x.label.clone()).collect::<Vec<_>>());
        assert!(self.sh.s.ids(Kind::Clip).is_empty() && self.sh.s.ids(Kind::Media).is_empty(), "{what}: something in the copy was selected");
    }
    /// The last piece of work failed, and says why.
    #[track_caller]
    fn said(&self, what: &str) {
        let t = self.sh.s.tasks.list();
        let why = format!("{:?}", t.first().map(|t| t.state()));
        assert!(why.contains("not applied: 'film' in ") && why.contains("film.pounce, for which") && why.contains("copy.pounce), nothing"), "{what}: {why}");
    }
}
#[test]
fn an_import_stays_with_its_project() {
    let mut r = Rig::new("import");
    let list = r.files("many", 300);
    r.pass(|sh, ui| document::open_files(&mut sh.s, ui, list.clone()));
    r.open("copy.pounce");
    let then = r.state();
    r.untouched("files from the Finder", &then);
    r.said("files from the Finder");

    r.open("film.pounce");
    r.steps(4);
    let paths: Vec<String> = list.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    r.pass(|sh, ui| drop(media::background(&mut sh.s, ui, "Import", "import", "media_import", json!({"paths": paths}))));
    r.open("copy.pounce");
    let then = r.state();
    r.untouched("an import of the browser", &then);
    r.said("an import of the browser");
    // in Chinese and in English the window says it in its own words
    let e = "not applied: 'film' in /a/film.pounce, for which this was started, is not open any more; another project is open ('other'), nothing was changed in it. The copies are there";
    for (l, want) in [(Lang::En, "Not applied: “film” is not open any more"), (Lang::Zh, "未应用：“film”已不再打开")] {
        set_thread_lang(Some(l));
        assert_eq!(pn_views::said::error(e).as_deref(), Some(want));
    }
}
/// Two steps: the import, and the placement of what it brought.
#[test]
fn a_drop_of_files_stays_with_its_project() {
    let mut r = Rig::new("drop");
    let (list, had) = (r.files("drop", 120), r.sh.s.app.engine.doc.snapshot().media.len());
    let parts = |v: &[PathBuf]| v.iter().cloned().map(Part::File).collect::<Vec<_>>();
    let args = json!({"mode": "append", "sources": [{}]});
    r.pass(|sh, ui| drop(import_then_place(&sh.s, ui, "Drop".into(), parts(&list), args.clone(), None)));
    let end = Instant::now() + Duration::from_secs(60);
    while r.sh.s.app.engine.doc.snapshot().media.len() < had + 2 {
        assert!(Instant::now() < end, "nothing is imported");
        std::thread::sleep(Duration::from_millis(1));
    }
    r.open("copy.pounce");
    let then = r.state();
    r.untouched("a drop", &then);
    r.said("a drop");
    // the same without another project: it is placed
    r.open("film.pounce");
    r.steps(4);
    let n = r.sh.s.app.engine.doc.snapshot().active().unwrap().tracks().map(|t| t.clips.len()).sum::<usize>();
    r.pass(|sh, ui| drop(import_then_place(&sh.s, ui, "Drop".into(), parts(&list[..2]), args.clone(), None)));
    r.wait();
    assert_eq!(r.sh.s.app.engine.doc.snapshot().active().unwrap().tracks().map(|t| t.clips.len()).sum::<usize>(), n + 2);
}
/// A panel for files was open while another project was opened: its answer is not for that one.
#[test]
fn the_answer_of_a_panel_stays_with_its_project() {
    let mut r = Rig::new("panel");
    let f = r.files("one", 1);
    for (cmd, save) in [("media.import", false), ("project.archive", true), ("timeline.save", true)] {
        r.open("film.pounce");
        r.sh.s.sel.clear();
        r.steps(4);
        let to = r.dir.join(if cmd == "timeline.save" { "other.fcpxml" } else { "archive" });
        if save {
            r.h.platform().save_answers.push_back(Some(to.clone()));
        } else {
            r.h.platform().open_answers.push_back(f.clone());
        }
        r.h.ui.run(cmd);
        r.steps(1);
        assert!(r.h.platform().open_answers.is_empty() && r.h.platform().save_answers.is_empty(), "{cmd}: no panel was shown");
        let n = r.sh.s.notices.len();
        r.open("copy.pounce");
        let then = r.state();
        r.untouched(cmd, &then);
        assert!(!to.exists(), "{cmd}: the other project was written");
        let said: Vec<String> = r.sh.s.notices.iter().skip(n).map(|x| format!("{x:?}")).collect();
        assert!(said.iter().any(|t| t.contains("Not applied")), "{cmd}: {said:?}");
    }
    // the project is the same: it is done
    r.open("film.pounce");
    r.steps(4);
    r.h.platform().open_answers.push_back(f);
    r.h.ui.run("media.import");
    let end = Instant::now() + Duration::from_secs(60);
    while r.sh.s.app.engine.doc.snapshot().media.len() < 2 {
        assert!(Instant::now() < end, "not imported");
        r.steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
}
/// What was done in time, but is told of after another project was opened: nothing is selected there.
#[test]
fn news_of_work_is_not_for_another_project() {
    let mut r = Rig::new("news");
    let f = r.files("one", 1);
    // a copy in which the id of what will be imported means something
    r.sh.s.app.call(&Ctx::none(), "media_import", json!({"paths": f})).unwrap();
    r.sh.s.app.call(&Ctx::none(), "project", json!({"op": "save_copy", "path": r.dir.join("later.pounce")})).unwrap();
    for elsewhere in [true, false] {
        r.open("film.pounce");
        r.sh.s.sel.clear();
        r.steps(4);
        r.h.platform().open_answers.push_back(f.clone());
        r.h.ui.run("media.import");
        r.steps(2);
        let end = Instant::now() + Duration::from_secs(60);
        while r.sh.s.app.engine.doc.snapshot().media.len() < 2 || r.sh.s.tasks.running() > 0 {
            assert!(Instant::now() < end, "not imported");
            std::thread::sleep(Duration::from_millis(2));
        }
        if elsewhere {
            r.open("later.pounce");
            let then = r.state();
            r.untouched("news", &then);
        } else {
            r.steps(12);
            assert_eq!(r.sh.s.ids(Kind::Media).len(), 1, "what was imported is selected");
        }
    }
}
/// The message of automatic grading offers what it found, for clips by their ids.
#[test]
fn an_offer_is_not_for_another_project() {
    let mut r = Rig::new("offer");
    let names: Vec<String> = r.sh.s.seq().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    for elsewhere in [true, false] {
        r.open("film.pounce");
        r.sh.s.sel.clear();
        r.steps(4);
        let n = r.sh.s.notices.len();
        r.pass(|sh, ui| grade::background(&mut sh.s, ui, "Grade", "magic", "grade", json!({"op": "auto", "clips": names}), |_| None));
        let end = Instant::now() + Duration::from_secs(60);
        while r.sh.s.tasks.running() > 0 {
            assert!(Instant::now() < end, "not graded");
            std::thread::sleep(Duration::from_millis(2));
        }
        if elsewhere {
            r.open("copy.pounce");
        }
        r.steps(12);
        assert_eq!(r.sh.s.notices.len() == n, elsewhere, "{:?}", r.sh.s.notices.iter().skip(n).map(|x| format!("{x:?}")).collect::<Vec<_>>());
    }
}
#[test]
fn grading_and_loudness_stay_with_their_project() {
    let mut r = Rig::new("grade");
    let clips: Vec<Id> = r.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    let names: Vec<String> = clips.iter().map(|i| format!("clip:{i}")).collect();
    let name = format!("clip:{}", r.sh.s.seq().unwrap().audio[0].clips[0].id);
    type Work<'a> = (&'a str, Box<dyn Fn(&mut Shell, &mut Ui) + 'a>);
    let works: Vec<Work> = vec![
        ("grade auto", Box::new(|sh, ui| grade::background(&mut sh.s, ui, "Grade", "magic", "grade", json!({"op": "auto", "clips": names}), |_| None))),
        ("loudness of a clip", Box::new(|sh, ui| grade::background(&mut sh.s, ui, "Loudness", "normalize", "audio_process", json!({"op": "normalize", "clips": [name], "mode": "lufs", "level": -20}), |_| None))),
        ("loudness of the programme", Box::new(|_, ui| ui.run("audio.normalize"))),
    ];
    for (what, work) in works {
        for here in [false, true] {
            r.open("film.pounce");
            r.sh.s.sel.clear();
            r.steps(4);
            let next = Ready::read(&r.dir.join("copy.pounce")).unwrap();
            let film = r.state();
            r.pass(|sh, ui| work(sh, ui));
            if what.ends_with("programme") {
                r.steps(1);
            }
            if here {
                // the same project: it is done
                r.wait();
                assert!(r.state() != film && r.sh.s.app.engine.doc.undo() && r.state() == film, "{what}");
                continue;
            }
            let done = r.leave(next);
            let then = r.state();
            r.untouched(what, &then);
            if !done {
                r.said(what);
            }
        }
    }
}
/// Every background command of the window goes through `for_project`.
#[test]
fn every_background_command_is_bound() {
    fn rs(d: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            match e.path() {
                p if p.is_dir() => rs(&p, out),
                p if p.extension().is_some_and(|x| x == "rs") => out.push(p),
                _ => {}
            }
        }
    }
    let mut files = vec![];
    rs(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let (mut seen, mut bad) = (0, vec![]);
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let text = text.split("#[cfg(test)]\nmod tests").next().unwrap();
        for (at, _) in text.match_indices("spawn(") {
            let mut depth = 0;
            let end = text[at..].char_indices().find(|(_, c)| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => return false,
                }
                depth == 0
            });
            let body = &text[at..at + end.map_or(0, |e| e.0)];
            if body.contains("app.call(") || body.contains(".call(&") {
                seen += 1;
                if !body.contains("for_project(") {
                    bad.push(format!("{}: {}", f.display(), &body[..body.len().min(160)]));
                }
            }
        }
    }
    assert!(seen >= 6, "{seen}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
