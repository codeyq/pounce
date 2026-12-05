//! Lists that are looked through in the Inspector of a timeline (grades of another edit, conflicts of a conform), the lock of a conform, and deliverables in the window.
#![allow(dead_code)]
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

type Id = pn_base::Id;
const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn item(p: &mut Project, name: &str, code: i64) -> Id {
    let d = f(4000);
    let info = MediaInfo { duration: d, start_tc: Some(900_000 + code), tc_rate: Some(R), video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 4000, par: 1.0, ..Default::default() }], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, ..Default::default() })
}
/// Two edits of two recordings: the one that is open, and one whose clips are graded. Its first clip is in both, the second one fits two clips of the other.
struct Rig {
    sh: Shell,
    h: Headless,
    m: [Id; 2],
    /// The clips of the open timeline, and of the graded one.
    v: [Id; 3],
    g: [Id; 3],
    s: Id,
    from: Id,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { name: "T".into(), next_id: 1000, ..Default::default() };
        let m = [item(&mut p, "one.mov", 0), item(&mut p, "two.mov", 100)];
        // (three files of one name: an event of it is in conflict)
        for k in 0..2 {
            let mut x = MediaItem::clone(&p.media[&m[1]]);
            x.id = 0;
            x.path = format!("/nowhere/copy {k}/two.mov");
            p.add_media(x);
        }
        let cut = |p: &mut Project, name: &str, events: &[(Id, i64, i64, i64)]| {
            let mut ids = [0; 3];
            let clips = events.iter().enumerate().map(|(i, (m, at, d, src))| {
                let c = Clip { id: p.new_id(), media: *m, name: format!("c{i}"), start: f(*at), dur: f(*d), src_in: f(*src), ..Default::default() };
                ids[i] = c.id;
                Arc::new(c)
            }).collect();
            let t = Track { id: p.new_id(), clips, ..Default::default() };
            let id = p.add_sequence(Sequence { name: name.into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
            (id, ids)
        };
        let (from, g) = cut(&mut p, "Graded", &[(m[0], 0, 50, 100), (m[1], 50, 50, 300), (m[1], 100, 50, 300)]);
        let (s, v) = cut(&mut p, "EP01", &[(m[0], 0, 40, 110), (m[1], 40, 50, 300), (m[0], 90, 30, 3000)]);
        p.active_sequence = s;
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = Page::Edit;
        let mut h = Headless::new(2600.0, 1600.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, m, v, g, s, from, _home };
        r.settle();
        for (i, c) in r.g.into_iter().enumerate() {
            r.call("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": i as f64 + 1.0}, "timeline": format!("timeline:{from}")}));
        }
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
        self.frames(2);
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn select(&mut self, ids: &[Id]) {
        self.sh.s.sel.clear();
        ids.iter().for_each(|i| self.sh.s.sel.add(Obj::Clip(*i)));
        self.sh.s.hold();
        self.settle();
    }
    fn at(&mut self, n: i64) {
        self.sh.s.place_playhead(f(n), false);
        self.settle();
    }
    fn head(&self) -> i64 {
        R.to_frame(self.sh.s.app.engine.playback.position())
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn seq(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.seq().clip(id).cloned().unwrap_or_else(|| panic!("clip {id} is gone"))
    }
    #[track_caller]
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.settle();
        o
    }
    /// A setting, as the window of the settings sets it.
    #[track_caller]
    fn set(&mut self, key: &str, v: Value) {
        let mut p = self.sh.s.prefs.clone();
        p.set(key, &v).unwrap_or_else(|e| panic!("{key} {v}: {e}"));
        self.sh.s.set_prefs(p);
        self.settle();
    }
    fn undo(&mut self) {
        self.sh.s.app.engine.doc.undo();
        self.settle();
    }
    /// One step of the history with the command's name; what was before.
    #[track_caller]
    fn once(&mut self, id: &str) -> ProjectRef {
        let before = self.p();
        self.cmd(id);
        let after = self.p();
        assert!(*after != *before, "{id} did nothing: {:?} {:?}", self.said(), self.why(id));
        self.sh.s.app.engine.doc.undo();
        assert!(*self.p() == *before, "{id} is more than one step");
        self.sh.s.app.engine.doc.redo();
        self.settle();
        let name = pn_views::registry::CMDS.iter().find(|d| d.id == id).unwrap().en;
        let last = pn_views::history::step_name(self.sh.s.app.engine.doc.history().last().unwrap());
        assert!(last.starts_with(name), "{id} is called '{last}'");
        before
    }
    fn said(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
    /// Pictures for people: `POUNCE_SHOTS=directory`.
    fn shot(&mut self, name: &str) {
        if let Ok(d) = std::env::var("POUNCE_SHOTS") {
            self.h.save_png(format!("{d}/b_edit-{name}.png")).unwrap();
        }
    }
    /// What is said anywhere in the window.
    fn told(&self) -> String {
        format!("{} {}", self.said(), self.h.dump())
    }
    fn why(&self, id: &str) -> String {
        self.h.ui.cmds.reason(id).unwrap_or_default().to_string()
    }
    fn on(&self, id: &str) -> bool {
        self.h.ui.cmds.is_on(id)
    }
    fn node(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path} in\n{}", self.h.dump())).rect
    }
    fn has(&self, path: &str) -> bool {
        self.h.tree().find(path).is_some()
    }
}
impl Rig {
    /// What runs beside has ended.
    fn until(&mut self, what: &str, mut ok: impl FnMut(&mut Rig) -> bool) {
        for _ in 0..600 {
            if ok(self) {
                return self.settle();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.frames(1);
        }
        panic!("{what} did not come about: {:?}", self.told());
    }
    fn exposure(&self, i: usize) -> Option<f32> {
        self.seq().clip(self.v[i]).unwrap().grade.as_ref().map(|g| g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO))
    }
    fn rows(&self) -> Vec<pn_views::settle::Row> {
        self.sh.s.win.settle.rows.clone()
    }
}
/// color-trace: what was found is listed, a person chooses, and what is seen is what is done, in one step.
#[test]
fn traced_grades_are_reviewed() {
    let mut r = Rig::new();
    let was = r.p();
    r.cmd("color.trace");
    r.until("the list", |r| r.sh.s.win.settle.looked);
    assert!(*r.p() == *was, "looking changes nothing");
    let rows = r.rows();
    assert_eq!(rows.len(), 3, "{rows:?}");
    // one that is sure, one that fits two grades alike, one that is another place of the recording
    assert!(rows[0].on && !rows[0].check && rows[0].fits.len() == 1, "{:?}", rows[0]);
    assert!(!rows[1].on && rows[1].check && rows[1].pick.is_none() && rows[1].fits.len() == 2, "{:?}", rows[1]);
    assert!(rows[2].on && rows[2].check, "{:?}", rows[2]);
    let told = r.h.dump();
    for w in ["Traced grades", "look at it", "Grades of"] {
        assert!(told.contains(w), "{w}: {told}");
    }
    r.shot("trace");
    // the chooser of the second row: its second grade; the box of the third off
    r.sh.s.win.settle.rows[1].pick = Some(1);
    r.sh.s.win.settle.rows[1].on = true;
    r.sh.s.win.settle.rows[2].on = false;
    r.settle();
    r.once("color.traceApply");
    assert_eq!((r.exposure(0), r.exposure(1), r.exposure(2)), (Some(1.0), Some(3.0), None));
    assert!(r.sh.s.win.settle.list.is_none(), "the list is done");
    assert!(r.h.ui.cmds.reason("color.traceApply").is_some());
    // a press on a row goes to its clip; by nothing but similarity nothing is known of recordings that are away
    r.undo();
    r.cmd("color.trace");
    r.until("the list", |r| r.sh.s.win.settle.looked);
    // what is lit in a chooser is seen on the clip, and gone again (G-81)
    r.at(60);
    let was = r.p();
    r.go("click edit/inspector/body/scroll/which.1\nkey down\nkey down");
    assert!(r.sh.s.preview.as_deref().is_some_and(|n| n.contains("c1") || n.contains("c2")), "{:?}", r.sh.s.preview);
    r.go("key escape");
    r.settle();
    assert!(r.sh.s.preview.is_none() && *r.p() == *was);
    r.go("click edit/inspector/body/scroll/settle.1");
    assert_eq!(r.head(), 40, "{}", r.h.dump());
}
/// xchg-conform-tools: the lock by command, conflicts listed and decided by hand in one step.
#[test]
fn a_conform_is_locked_and_its_conflicts_are_decided() {
    let mut r = Rig::new();
    r.select(&[r.v[0]]);
    r.once("conform.lock");
    assert!(r.clip(r.v[0]).conform_lock && r.on("conform.lock"));
    r.cmd("conform.lock");
    assert!(!r.clip(r.v[0]).conform_lock);
    r.cmd("conform.conflicts");
    r.until("the conflicts", |r| r.sh.s.win.settle.looked);
    let rows = r.rows();
    assert!(rows.len() == 1 && rows[0].clip == r.v[1] && rows[0].fits.len() >= 2, "{rows:?}");
    let other = rows[0].fits.iter().rposition(|f| f.0 != r.m[1]).filter(|i| *i > 0).unwrap();
    r.sh.s.win.settle.rows[0].pick = Some(other);
    r.sh.s.win.settle.rows[0].on = true;
    r.settle();
    r.once("conform.resolve");
    assert_eq!(r.clip(r.v[1]).media, rows[0].fits[other].0);
    // without a timeline there is nothing to conform
    for id in ["conform.conflicts", "conform.folder", "conform.compare", "conform.bin"] {
        assert!(r.h.ui.cmds.get(id).is_some(), "{id}");
    }
}
/// xchg-daw: the sound of the timeline is turned over by command, under a name that a panel asks for; without sound it is said why not.
#[test]
fn sound_is_turned_over() {
    let mut r = Rig::new();
    assert_eq!(r.why("timeline.turnover"), "The timeline has no sound that is heard");
    // (not into what Pounce keeps for itself)
    let dir = std::env::temp_dir().join(format!("pounce-turned-over-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("a.wav");
    pn_audio::offline::write_wav(&wav, 48_000, 2, 24, &(0..192_000).map(|i| (i as f32 * 0.01).sin() * 0.2).collect::<Vec<_>>()).unwrap();
    let m = r.call("media_import", json!({"paths": [wav]}))["imported"][0]["id"].as_str().unwrap().to_string();
    r.call("place", json!({"source": m, "mode": "overwrite", "at": 0.0}));
    assert!(r.h.ui.cmds.reason("timeline.turnover").is_none(), "{}", r.why("timeline.turnover"));
    let to = dir.join("turned over");
    r.h.platform().save_answers.push_back(Some(to.clone()));
    r.cmd("timeline.turnover");
    let aaf = to.with_extension("aaf");
    r.until("the turnover", |_| aaf.exists());
    r.until("its notes", |_| r_notes(&aaf).exists());
    r.until("the job", |r| r.p().queue.len() == 1);
    std::fs::remove_dir_all(&dir).unwrap();
}
/// comp-io: the shot folder of a timeline (`interchange op=export format=vfx`) by command, under a name that a panel asks for; shots without names of their
/// own are named first, and it says so.
#[test]
fn a_shot_folder_is_made_from_its_menu() {
    let mut r = Rig::new();
    let dir = std::env::temp_dir().join(format!("pounce-shot-folder-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..12 {
        let img = pn_media::Image { w: 64, h: 36, px: vec![[0.2, 0.2, 0.2, 1.0]; 64 * 36], color_space: "linear-rec709".into() };
        pn_media::save_image(&dir.join(format!("A.{i:04}.exr")), &img, pn_media::ImageFormat::Exr, 1.0).unwrap();
    }
    let m = r.call("media_import", json!({"paths": [dir.join("A.0000.exr")], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].as_str().unwrap().to_string();
    r.call("timeline", json!({"op": "create", "name": "Shots", "rate": "25", "size": [64, 36]}));
    let clips: Vec<Value> = [(0.0, 0.2), (0.24, 0.44)].iter().map(|(i, o)| r.call("place", json!({"source": {"media": m, "in": i, "out": o}, "mode": "append"}))["video"][0].clone()).collect();
    assert_eq!(r.why("timeline.shotFolder"), "Name the shots first");
    r.call("vfx", json!({"op": "name", "clips": clips}));
    assert!(r.h.ui.cmds.reason("timeline.shotFolder").is_none(), "{}", r.why("timeline.shotFolder"));
    let to = dir.join("Shots VFX");
    r.h.platform().save_answers.push_back(Some(to.clone()));
    r.cmd("timeline.shotFolder");
    // every shot with its plate and its words
    r.until("the shot folder", |_| to.join("config.ocio").exists() && ["SH0010", "SH0020"].iter().all(|n| to.join(n).join(format!("{n}.json")).exists()));
    for n in ["SH0010", "SH0020"] {
        let said: Value = serde_json::from_slice(&std::fs::read(to.join(n).join(format!("{n}.json"))).unwrap()).unwrap();
        let frames = said["frames"][1].as_i64().unwrap() - 1000;
        assert!(frames >= 5 && std::fs::read_dir(to.join(n).join("plate")).unwrap().count() == frames as usize, "{n}: {said}");
    }
    r.until("the folder in the project", |r| r.p().folders.shots == vec![to.to_string_lossy().to_string()]);
    // (only its own folder, by its path)
    std::fs::remove_dir_all(&dir).unwrap();
}
fn r_notes(aaf: &std::path::Path) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{} Session Notes.txt", aaf.with_extension("").display()))
}
/// cm-trims: targets by command, the trim of a clip in its Inspector, seen in the viewer's colours, reset and taken away.
#[test]
fn deliverables_are_seen_trimmed_and_taken_away() {
    let mut r = Rig::new();
    assert!(r.h.ui.cmds.reason("deliverable.next").is_some() && r.h.ui.cmds.reason("deliverable.reset").is_some());
    r.once("deliverable.hdr");
    assert_eq!((r.seq().target.as_str(), r.p().color_of(&r.seq()).output.as_str()), ("HDR", "pq"));
    r.cmd("deliverable.sdr");
    assert_eq!((r.seq().target.as_str(), r.p().targets.len()), ("SDR", 2));
    r.select(&[r.v[0]]);
    pn_views::layout::show(&mut r.h.ui, Page::Edit, pn_views::layout::PanelId::Inspector);
    r.settle();
    let told = r.h.dump();
    assert!(told.contains("Trim for SDR"), "{told}");
    r.shot("trim");
    r.call("param_set", json!({"target": format!("trim:{}", r.v[0]), "values": {"exposure": -0.5}}));
    assert_eq!(r.clip(r.v[0]).trims.len(), 1);
    r.select(&[r.v[0]]);
    r.once("deliverable.reset");
    assert!(r.clip(r.v[0]).trims.is_empty());
    // round all of them, and to none
    r.cmd("deliverable.next");
    assert_eq!(r.seq().target, "");
    r.cmd("deliverable.next");
    assert_eq!(r.seq().target, "HDR");
    r.once("deliverable.remove");
    assert!(r.p().targets.len() == 1 && r.seq().target.is_empty());
}
