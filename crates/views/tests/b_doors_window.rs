//! Doors to other programs, by hand: a draft of JianYing or CapCut that is dropped, opened or chosen, and the question about its media elsewhere; what is said of
//! encrypted drafts and of projects that only their own program reads; metadata of Dolby Vision in and out; a bed of 22.2.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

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
impl Rig {
    fn new(name: &str, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-doors-{name}-{}", std::process::id()));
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
    /// The button of a question.
    fn press(&mut self, label: &str) {
        let n = self.h.tree().nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("no '{label}': {}", self.h.tree().dump())).path.to_string();
        self.run(&format!("click {n}"));
    }
    /// A draft with one file in its folder and one elsewhere. (They are no movies: what a file is is said when it is opened.)
    fn draft(&self) -> (PathBuf, PathBuf) {
        let (d, other) = (self.dir.join("周末"), self.dir.join("elsewhere"));
        std::fs::create_dir_all(d.join("materials")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(d.join("materials/in.mov"), "x").unwrap();
        std::fs::write(other.join("out.mov"), "x").unwrap();
        let seg = |m: &str, at: u64| json!({"material_id": m, "target_timerange": {"start": at, "duration": 2000000}, "source_timerange": {"start": 0, "duration": 2000000}});
        let text = json!({"canvas_config": {"width": 1280, "height": 720}, "fps": 25, "materials": {"videos": [{"id": "a", "path": "materials/in.mov", "duration": 9000000}, {"id": "b", "path": other.join("out.mov"), "duration": 9000000}]}, "tracks": [{"type": "video", "segments": [seg("a", 0), seg("b", 2000000)]}]});
        std::fs::write(d.join("draft_content.json"), text.to_string()).unwrap();
        (d, other)
    }
}
/// Media outside of the folder of a draft are asked about, each answer does what it says, and it is one step.
#[test]
fn a_draft_asks_about_media_elsewhere() {
    for (answer, timelines, linked) in [("链接媒体", 2, Some(true)), ("保持离线", 2, Some(false)), ("取消", 1, None)] {
        let mut r = Rig::new(&format!("asks-{timelines}-{linked:?}"), Lang::Zh);
        let (d, other) = r.draft();
        r.drop_in(&d);
        r.until("it is asked", |r| !r.sh.s.win.ask.is_empty());
        r.settle();
        let (title, body) = (r.sh.s.win.ask[0].title.clone(), r.sh.s.win.ask[0].body.clone());
        assert!(title.contains("周末") && title.contains("其他文件夹") && body.contains("elsewhere"), "{title} {body}");
        assert_eq!((r.timelines().len(), r.medium("out.mov")), (1, None), "nothing before the answer");
        r.press(answer);
        r.until("it is answered", |r| r.sh.s.win.ask.is_empty() && r.timelines().len() == timelines);
        r.settle();
        match linked {
            Some(true) => assert_eq!(r.medium("out.mov"), Some((false, other.join("out.mov").to_string_lossy().into_owned()))),
            Some(false) => assert_eq!(r.medium("out.mov"), Some((true, String::new()))),
            None => assert_eq!(r.medium("in.mov"), None),
        }
        if linked.is_some() {
            assert_eq!(r.medium("in.mov").map(|m| m.0), Some(false));
            r.cmd("edit.undo");
            assert_eq!((r.timelines().len(), r.medium("in.mov")), (1, None), "one step");
        }
    }
}
/// The same from the Finder, and from the panel of Import timeline, which takes a folder and the document in it.
#[test]
fn a_draft_is_opened_and_chosen() {
    let mut r = Rig::new("chosen", Lang::En);
    let d = r.dir.join("Trip");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("draft_info.json"), json!({"canvas_config": {"width": 1080, "height": 1920}, "fps": 30, "materials": {"texts": [{"id": "t", "content": "Hello"}]}, "tracks": [{"type": "text", "segments": [{"material_id": "t", "target_timerange": {"start": 0, "duration": 1000000}}]}]}).to_string()).unwrap();
    let Rig { sh, h, .. } = &mut r;
    pn_views::verbs::document::open_files(&mut sh.s, &mut h.ui, vec![d.clone()]);
    r.until("opened", |r| r.timelines().len() == 2);
    r.h.platform().open_answers.push_back(vec![d.join("draft_info.json")]);
    r.cmd("timeline.import");
    r.until("chosen", |r| r.timelines().len() == 3);
    let log = r.h.platform().log.clone();
    let panel = log.iter().rev().find(|l| l.contains("open_panel")).unwrap();
    assert!(["json", "fcpxml", "prproj", "drp"].iter().all(|e| panel.contains(e)), "{panel}");
    // (what is saved is none of these)
    r.cmd("timeline.save");
    let log = r.h.platform().log.clone();
    assert!(log.iter().rev().find(|l| l.contains("save_panel")).is_some_and(|l| !l.contains("prproj") && !l.contains("json")), "{log:?}");
}
/// What cannot be opened says what to do instead, in the words of the interface.
#[test]
fn what_is_not_opened_says_what_to_do() {
    let mut r = Rig::new("said", Lang::Zh);
    let d = r.dir.join("夏天");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("draft_content.json"), "q83vEjRWeJq83u/+".repeat(99)).unwrap();
    let put = |r: &Rig, n: &str| {
        let f = r.dir.join(n);
        std::fs::write(&f, [0x7fu8, 0xfe, 0x80, 1].repeat(300)).unwrap();
        f
    };
    let all = [
        (d, "草稿“夏天”已加密：请在原软件中导出字幕（SRT）和成片，再导入"),
        (put(&r, "Cut.prproj"), "Cut.prproj 是 Premiere Pro 的项目：请在其中导出时间线（XML, AAF, EDL），再导入该文件"),
        (put(&r, "Clip.wfp"), "Clip.wfp 是 Filmora 的项目：请在其中导出成片，字幕导出为 SRT，再导入"),
        (put(&r, "Poster.afphoto"), "Poster.afphoto 是 Affinity 文档：请在其中导出为 PSD（保留图层）、PDF、SVG 或 TIFF，再导入该文件"),
        (put(&r, "Mix.dts"), "Mix.dts 是 DTS 音频，无法解码：请转换为 WAV 或 FLAC 后再导入"),
        (put(&r, "High.cine"), "High.cine 是 Phantom Cine，这里无法解码：请使用 ProRes 或相机的 Log 录制"),
    ];
    for (f, want) in all {
        let n = r.said().len();
        r.drop_in(&f);
        r.until("it is said", |r| r.said().len() > n);
        let t = r.said().pop().unwrap();
        assert!(t.contains(want), "{}: {t}", f.display());
    }
    // what was exported there then is linked to it
    let f = r.dir.join("Cut.edl");
    std::fs::write(&f, "TITLE: Cut\nFCM: NON-DROP FRAME\n\n001  AX       V     C        00:00:00:00 00:00:02:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: a.mov\n").unwrap();
    r.drop_in(&f);
    r.until("it comes back", |r| r.timelines().len() == 2);
    let p = r.sh.s.app.project();
    assert!(p.sequences.values().any(|s| s.came.as_ref().is_some_and(|c| c.project == "Cut.prproj")));
    // and its Inspector says so
    r.cmd("timeline.settings");
    let d = r.h.tree().dump();
    assert!(d.contains("导出自") && d.contains("Cut.prproj · Premiere Pro"), "{d}");
}
/// Metadata of Dolby Vision: chosen, or dropped as they are; saved as they came; off while there are none, saying so.
#[test]
fn metadata_of_dolby_vision_by_hand() {
    let mut r = Rig::new("dolby", Lang::En);
    assert_eq!(r.h.ui.cmds.reason("timeline.dolbySave").map(|x| x.to_string()).as_deref(), Some("The timeline has no Dolby Vision metadata"));
    let text = "<?xml version=\"1.0\"?>\r\n<DolbyLabsMDF version=\"4.0.2\"><a/></DolbyLabsMDF>";
    let f = r.dir.join("cm.xml");
    std::fs::write(&f, text).unwrap();
    let has = |r: &Rig| r.sh.s.app.project().active().is_some_and(|s| s.dolby.is_some());
    r.h.platform().open_answers.push_back(vec![f.clone()]);
    r.cmd("timeline.dolbyImport");
    r.until("it is there", |r| has(r));
    r.settle();
    r.cmd("edit.undo");
    assert!(!has(&r));
    r.drop_in(&f);
    r.until("it is there again", |r| has(r));
    r.settle();
    let to = r.dir.join("out.xml");
    r.h.platform().save_answers.push_back(Some(to.clone()));
    r.cmd("timeline.dolbySave");
    r.until("it is written", |_| to.is_file());
    assert_eq!(std::fs::read(&to).unwrap(), text.as_bytes());
    // (another document with that ending is a timeline, or nothing)
    let g = r.dir.join("other.xml");
    std::fs::write(&g, "<nothing/>").unwrap();
    let n = r.said().len();
    r.drop_in(&g);
    r.until("it is refused", |r| r.said().len() > n);
}
/// A bed of 22.2 from the menu: a file of 24 channels that says what they are.
#[test]
fn a_bed_of_22_2_by_hand() {
    let mut r = Rig::new("bed", Lang::En);
    call(&r.sh.s.app, "place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "1"}, "mode": "append"}));
    r.settle();
    let to = r.dir.join("bed.wav");
    r.h.platform().save_answers.push_back(Some(to.clone()));
    r.cmd("audio.bed222");
    r.until("it is written", |_| to.is_file());
    let b = std::fs::read(&to).unwrap();
    let i = b.windows(4).position(|w| w == b"fmt ").unwrap();
    assert_eq!(u16::from_le_bytes([b[i + 10], b[i + 11]]), 24);
    assert!(b.windows(11).any(|w| w == b"AP_00010009"), "the layout 9+10+3");
}
