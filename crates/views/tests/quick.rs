//! out-quick: Quick render from any page, in two clicks (menu, entry) or with one key: the file is there with the settings of the last time, and is shown in
//! the Finder. And what the check of a finished job says of its file (out-verify).
use pn_base::{Rect, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, PAGES, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    d: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
impl Rig {
    /// A timeline of two seconds of a tone; what is delivered is a sound file (no encoder of the hardware is used).
    fn new(name: &str) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let d = std::env::temp_dir().join(format!("pn-quick-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("out")).unwrap();
        let d = d.canonicalize().unwrap();
        let x: Vec<f32> = (0..48000 * 2).flat_map(|i| [((i as f32 * 0.03).sin() * 0.3); 2]).collect();
        pn_audio::offline::write_wav(&d.join("tone.wav"), 48000, 2, 24, &x).unwrap();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let m = p.add_media(pn_engine::import::item(&d.join("tone.wav")).unwrap());
        let c = Clip { id: p.new_id(), media: m, dur: Time::SECOND * 2, ..Default::default() };
        let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "Tone".into(), rate: pn_base::FrameRate::new(25, 1), audio: vec![Arc::new(t)], ..Default::default() });
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let app = App::new(e);
        let sh = Shell::new(app);
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, d, _home };
        r.call("param_set", json!({"target": "job:0", "values": {"location": r.d.join("out").to_string_lossy()}}));
        r.call("render", json!({"op": "set", "job": "job:0", "preset": "wav"}));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.step();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(30), "{what}");
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.d.join("out")).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into()).filter(|n: &String| n.ends_with(".wav")).collect();
        v.sort();
        v
    }
    fn done(&self) -> usize {
        self.sh.s.f.p.queue.iter().filter(|j| self.sh.s.app.engine.exporter.status(j.id).is_some_and(|x| x.state == JobState::Done)).count()
    }
    fn node(&self, label: &str) -> Option<(Rect, String)> {
        self.h.tree().nodes.iter().find(|n| n.label == label).map(|n| (n.rect, n.path.clone()))
    }
}
#[test]
fn two_clicks_from_any_page() {
    let mut r = Rig::new("pages");
    // the entry stands in the first level of a menu of the bar: the menu, the entry
    let menu = pn_views::menus::bar(&[]);
    let first: Vec<&str> = menu.iter().filter(|m| m.items.iter().any(|i| i.cmd && i.id == "job.quick")).map(|m| m.title.as_str()).collect();
    assert_eq!(first, ["File"], "the menu, and Quick render itself in it");
    for (n, page) in PAGES.into_iter().enumerate() {
        r.sh.s.page = page;
        r.settle();
        // (there it is of photos: photo_keys.rs)
        if page == Page::Photo {
            assert_eq!(r.h.ui.cmds.reason("job.quick"), Some("No photos yet"));
            continue;
        }
        assert_eq!(r.h.ui.cmds.reason("job.quick"), None, "{page:?}");
        if n % 2 == 0 {
            r.run("key cmd+e");
        } else {
            r.h.ui.run("job.quick");
            r.step();
        }
        r.until("the render", |r| r.done() == n + 1);
        assert_eq!(r.sh.s.page, page, "nobody is taken elsewhere");
        let f = r.files();
        assert_eq!(f.len(), n + 1, "{page:?}: {f:?}");
        // whole, with the settings of the last time: 24 bits, two seconds
        let j = r.sh.s.f.p.queue.last().unwrap().clone();
        let path = PathBuf::from(r.sh.s.app.engine.exporter.status(j.id).unwrap().path);
        let a = pn_media::probe(&path).unwrap().audio[0].clone();
        assert_eq!((a.duration, a.bit_depth, a.channels, a.sample_rate), (Time::SECOND * 2, 24, 2, 48000), "{}", path.display());
        // it is told, and one click shows it in the Finder, whatever is selected
        if n % 2 == 1 {
            let c = r.sh.s.f.p.active().unwrap().audio[0].clips[0].id;
            r.sh.s.sel.replace(Obj::Clip(c));
        }
        r.settle();
        let show = r.node("Show in Finder").unwrap_or_else(|| panic!("{page:?}: nothing offers to show the file"));
        println!("{show:?}");
        r.run(&format!("click {}", show.1));
        r.settle();
        let shown = r.h.platform().log.clone();
        assert_eq!(shown.iter().filter(|l| l.starts_with("reveal ")).next_back(), Some(&format!("reveal {}", path.display())), "{page:?}: {shown:?}");
    }
}
/// Every check and every rule of a file has its words in the window.
#[test]
fn every_check_has_words() {
    let src = include_str!("../../commands/src/tools/story/qc_verify.rs");
    let checks = src.split("say(\"").skip(1).map(|x| x.split('"').next().unwrap());
    let rules = src.split("let want_rules = [").nth(1).unwrap().split(']').next().unwrap().split('"').skip(1).step_by(2);
    let have: Vec<&str> = pn_views::queue::CHECKS.iter().map(|e| e.0).collect();
    let mut n = 0;
    for w in checks.chain(rules) {
        n += 1;
        assert!(have.contains(&format!("verify.{w}").as_str()), "no words for verify.{w}");
    }
    assert!(n > 30, "{n}");
}
/// Check on a finished job decodes its file: all well, or what is not, in words of the window.
#[test]
fn the_check_of_a_finished_job_is_about_its_file() {
    let mut r = Rig::new("verify");
    r.run("key cmd+e");
    r.until("the render", |r| r.done() == 1);
    let id = r.sh.s.f.p.queue[0].id;
    let path = PathBuf::from(r.sh.s.app.engine.exporter.status(id).unwrap().path);
    r.sh.s.page = Page::Deliver;
    r.settle();
    let mut look = |r: &mut Rig| -> String {
        r.sh.s.sel.replace(Obj::Job(id));
        r.settle();
        assert_eq!(r.h.ui.cmds.reason("job.check"), None);
        r.h.ui.run("job.check");
        r.step();
        r.until("the check", |r| r.sh.s.tasks.list().iter().all(|t| t.state() != pn_views::tasks::TaskState::Running));
        r.settle();
        pn_views::queue::findings(&mut r.sh.s, &r.h.ui, id).iter().map(pn_views::queue::finding_text).collect::<Vec<_>>().join("\n")
    };
    let t = look(&mut r);
    assert!(t.contains("The file is as it should be"), "{t}");
    // half of it is silent now, and it is too short
    let x: Vec<f32> = (0..48000).flat_map(|i| [if i < 24000 { (i as f32 * 0.03).sin() * 0.3 } else { 0.0 }; 2]).collect();
    pn_audio::offline::write_wav(&path, 48000, 2, 24, &x).unwrap();
    let t = look(&mut r);
    assert!(!t.contains("as it should be") && t.contains("Duration, s: 1.0, not 2.0"), "{t}");
    set_thread_lang(Some(Lang::Zh));
    let t = pn_views::queue::findings(&mut r.sh.s, &r.h.ui, id).iter().map(pn_views::queue::finding_text).collect::<Vec<_>>().join("\n");
    assert!(t.contains("时长（秒）：1.0，应为 2.0"), "{t}");
    set_thread_lang(Some(Lang::En));
}

/// out-user-presets by hand: what the new job is set to becomes a preset with a name and an icon, changes, goes out to a file and comes in from one, goes
/// away and comes back; and Quick render as has it, two clicks from any page (the menu, the entry).
#[test]
fn a_preset_of_ones_own_by_hand() {
    let mut r = Rig::new("own");
    let names = |r: &Rig| r.call("render_preset", json!({"op": "list"}))["presets"].as_array().unwrap().iter().filter(|p| p["group"] == "user").map(|p| (p["name"].as_str().unwrap().to_string(), p["icon"].as_str().unwrap_or("").to_string())).collect::<Vec<_>>();
    fn items(m: &pn_ui::prelude::Menu) -> Vec<(String, String)> {
        m.items.iter().flat_map(|i| std::iter::once((i.id.clone(), i.text.clone())).chain(i.sub.iter().flat_map(|m| items(m)))).collect()
    }
    let quick = || -> Vec<(String, String)> { pn_views::menus::bar(&[]).iter().flat_map(items).filter(|i| i.0.starts_with("quick.")).collect() };
    assert!(quick().iter().all(|i| !i.0.contains("user:")) && quick().iter().any(|i| i.0 == "quick.wav"));
    for id in ["job.updatePreset", "job.editPreset", "job.removePreset", "job.exportPreset", "job.restorePreset"] {
        assert!(r.h.ui.cmds.reason(id).is_some(), "{id}: there is none of one's own");
    }
    // 16 bits, kept as "Rushes" with an icon
    r.call("render", json!({"op": "set", "job": "job:0", "values": {"audio": "pcm16"}}));
    r.sh.s.page = Page::Deliver;
    r.settle();
    r.run("command job.savePreset");
    r.settle();
    r.run("type Rushes");
    let film = r.h.tree().nodes.iter().find(|n| n.path.contains("popup/") && n.label.ends_with(" film")).map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {film}"));
    r.settle();
    let save = r.h.tree().nodes.iter().find(|n| n.path.contains("popup/") && n.label == "Save").map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {save}"));
    r.settle();
    assert_eq!(names(&r), [("Rushes".to_string(), "film".to_string())]);
    let draft = pn_engine::job::draft(&r.sh.s.app.engine.doc.snapshot());
    assert_eq!(draft.preset, "user:Rushes", "the job is of it now");
    // it stands in Quick render as, before those of Pounce, with its name
    r.call("render", json!({"op": "set", "job": "job:0", "preset": "wav"}));
    assert_eq!(quick()[0], ("quick.user:Rushes".to_string(), "Rushes".to_string()));
    let file = pn_views::menus::bar(&[]).into_iter().find(|m| m.title == "File").unwrap();
    assert!(file.items.iter().any(|i| i.text == "Quick render as" && i.sub.as_ref().is_some_and(|m| m.items[0].id == "quick.user:Rushes")), "the menu, the entry");
    for page in [Page::Edit, Page::Color] {
        r.sh.s.page = page;
        r.settle();
        let n = r.done();
        r.h.ui.run("quick.user:Rushes");
        r.step();
        r.until("the render", |r| r.done() == n + 1);
        let j = r.sh.s.f.p.queue.last().unwrap().clone();
        let path = PathBuf::from(r.sh.s.app.engine.exporter.status(j.id).unwrap().path);
        assert_eq!((pn_media::probe(&path).unwrap().audio[0].bit_depth, j.preset.as_str()), (16, "user:Rushes"));
        assert_eq!(pn_engine::job::draft(&r.sh.s.app.engine.doc.snapshot()).preset, "wav", "the new job stays what it was");
    }
    // other settings, another name and icon
    r.call("render", json!({"op": "set", "job": "job:0", "preset": "user:Rushes"}));
    r.sh.s.sel.clear();
    r.settle();
    assert_eq!(r.h.ui.cmds.reason("job.updatePreset").as_deref(), Some("The job is as its preset says"));
    r.call("render", json!({"op": "set", "job": "job:0", "values": {"audio": "pcm32f"}}));
    r.settle();
    r.run("command job.updatePreset");
    r.settle();
    assert_eq!(r.call("render_preset", json!({"op": "get", "id": "user:Rushes"}))["values"]["audio"], "pcm32f");
    r.run("command job.editPreset");
    r.settle();
    r.run("type Dailies\nkey enter");
    r.settle();
    assert_eq!(names(&r), [("Dailies".to_string(), "film".to_string())]);
    assert_eq!(quick()[0], ("quick.user:Rushes".to_string(), "Dailies".to_string()), "the jobs that were made of it still know it");
    // the same name once more: the button says that it replaces
    r.run("command job.savePreset");
    r.settle();
    r.run("type dailies");
    r.settle();
    assert!(r.h.tree().nodes.iter().any(|n| n.path.contains("popup/") && n.label == "Replace"));
    r.run("key escape");
    r.settle();
    // out, away, back; and in again
    let f = r.d.join("Dailies.pouncepreset");
    r.h.platform().save_answers.push_back(Some(f.clone()));
    r.run("command job.exportPreset");
    r.until("the file", |_| f.is_file());
    r.run("command job.removePreset");
    r.settle();
    assert!(names(&r).is_empty() && !quick().iter().any(|i| i.0.contains("user:")));
    r.run("command job.restorePreset");
    r.settle();
    assert_eq!(names(&r).len(), 1);
    r.run("command job.removePreset");
    r.settle();
    r.h.platform().open_answers.push_back(vec![f]);
    r.run("command job.importPresets");
    r.until("the imported one", |r| names(r) == [("Dailies".to_string(), "film".to_string())]);
    assert_eq!(r.call("render_preset", json!({"op": "get", "id": "user:Dailies"}))["values"]["audio"], "pcm32f");
}
