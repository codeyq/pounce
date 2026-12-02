//! Assemble panel: what it proposes is the command's plan, a press puts an alternative in place, and making it is one undoable step. The pictures
//! are drawn for a person to look at (target/scratch/story/panel-*.png).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
struct Rig {
    sh: Shell,
    h: Headless,
}
impl Rig {
    fn new() -> Option<Rig> {
        let kit = root().join("media/kit");
        if !kit.join("manifest.json").is_file() {
            pn_base::skips::missing("media/kit");
            return None;
        }
        set_thread_lang(Some(Lang::En));
        set_cache_dir(Some(root().join("target/scratch/story-tests/cache")));
        let app = App::new(Engine::new());
        let files: Vec<PathBuf> = ["NIKON Z f/DSC_2101.MOV", "NIKON Z f/DSC_2102.MOV", "SONY ILCE-7RM5/C0011.MP4", "SONY ILCE-7RM5/C0013.MP4", "iPhone 17 Pro/IMG_4102.MOV", "HD/CLIP0001.MP4", "Audio/music-travel-104bpm.wav"].iter().map(|f| kit.join(f)).collect();
        app.call(&Ctx::none(), "media_import", json!({"paths": files})).unwrap();
        // measured beforehand: the panel itself would do it in the background
        app.call(&Ctx::none(), "assemble", json!({"op": "shots"})).unwrap();
        app.call(&Ctx::none(), "project_settings", json!({"op": "set", "values": {"rate": "29.97", "size": [1920, 1080]}})).unwrap();
        let sh = Shell::new(app);
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h };
        r.sh.s.page = Page::Edit;
        r.settle();
        Some(r)
    }
    fn settle(&mut self) {
        let Rig { sh, h } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(90), "{what}\n{}", self.h.dump());
            std::thread::sleep(Duration::from_millis(30));
            self.settle();
        }
    }
    fn press(&mut self, path: &str) {
        let c = self.h.tree().find(path).unwrap_or_else(|| panic!("no {path} in\n{}", self.h.dump())).rect;
        self.run(&format!("down {} {}\nup {} {}", c.cx(), c.cy(), c.cx(), c.cy()));
    }
    fn picture(&mut self, name: &str) {
        let d = root().join("target/scratch/story");
        std::fs::create_dir_all(&d).unwrap();
        for _ in 0..40 {
            self.settle();
        }
        self.h.save_png(&d.join(name)).unwrap();
    }
}
/// Path of the first element whose last part is `key`.
fn find(h: &mut Headless, key: &str) -> String {
    let d = h.dump();
    let t: Vec<&str> = d.lines().filter(|l| l.contains("assemble")).collect();
    for p in [format!("edit/assemble/{key}"), format!("assemble/{key}")] {
        if h.tree().find(&p).is_some() {
            return p;
        }
    }
    panic!("no {key}:\n{}\n{d}", t.join("\n"))
}
#[test]
fn a_proposal_is_read_changed_and_made() {
    let Some(mut r) = Rig::new() else { return };
    r.run("command panel.assemble");
    let before = r.sh.s.app.engine.doc.history().len();
    let p = find(&mut r.h, "assemble.preview");
    r.press(&p);
    r.until("a proposal", |r| !r.sh.panels.assemble.cuts().is_empty());
    assert_eq!(r.sh.s.app.engine.doc.history().len(), before, "a proposal changes nothing");
    let cuts = r.sh.panels.assemble.cuts();
    r.picture("panel-assemble.png");
    // an alternative in place of the first shot
    let (i, others) = cuts.iter().enumerate().map(|(i, c)| (i, c["others"].as_array().map_or(0, Vec::len))).find(|x| x.1 > 0).unwrap_or((0, 0));
    if others > 0 {
        r.sh.panels.assemble.swap(i, 1);
    }
    let p = find(&mut r.h, "assemble.make");
    r.press(&p);
    r.until("the timeline", |r| r.sh.s.app.engine.doc.snapshot().active().is_some());
    let s = r.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
    assert_eq!((s.video[0].clips.len(), r.sh.s.app.engine.doc.history().len()), (cuts.len(), before + 1), "one step");
    if others > 0 {
        assert_eq!(json!(s.video[0].clips[i].media), cuts[i]["others"][0]["media"]);
    }
    r.run("command assemble.judge");
    r.until("the judgement", |r| r.sh.panels.assemble.judgement().is_some());
    let j: Value = r.sh.panels.assemble.judgement().unwrap();
    assert!(j["score"].as_f64().unwrap() > 50.0, "{j}");
    r.picture("panel-judge.png");
    assert!(r.sh.s.app.engine.doc.undo());
    assert!(r.sh.s.app.engine.doc.snapshot().active().is_none());
    // as it is proposed, with nothing exchanged
    let p = find(&mut r.h, "assemble.preview");
    r.press(&p);
    // (the one before stays until it is there)
    r.until("a proposal again", |r| !r.sh.panels.assemble.cuts().is_empty() && r.h.tree().nodes.iter().any(|n| n.path.ends_with("assemble.make")));
    let cuts = r.sh.panels.assemble.cuts();
    let p = find(&mut r.h, "assemble.make");
    r.press(&p);
    r.until("the timeline as proposed", |r| r.sh.s.app.engine.doc.snapshot().active().is_some());
    let s = r.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
    assert!(s.video[0].clips.iter().zip(&cuts).all(|(c, x)| json!(c.media) == x["media"]) && s.video[0].clips.len() == cuts.len(), "{cuts:?}");
}
/// Nothing is covered that nobody looked at: the list shows who was found, a press leaves somebody visible, covering is one step.
#[test]
fn faces_are_reviewed_before_they_are_covered() {
    let file = root().join("target/scratch/privacy/people-2.mp4");
    if !file.is_file() {
        pn_base::skips::missing(&format!("{} (the test privacy of pn-commands makes it)", file.display()));
        return;
    }
    let Some(mut r) = Rig::new() else { return };
    let call = |r: &Rig, t: &str, a: Value| r.sh.s.app.call(&Ctx::none(), t, a).unwrap().json;
    call(&r, "media_import", json!({"paths": [file]}));
    let m = r.sh.s.app.project().media.iter().find(|(_, m)| m.name.starts_with("people")).map(|(i, _)| *i).unwrap();
    call(&r, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    r.settle();
    // the clip under the playhead is the target; covering adds nodes to its grade
    let fx = |r: &Rig| r.sh.s.app.engine.doc.snapshot().active().unwrap().video[0].clips[0].grade.is_some() as usize;
    let before = r.sh.s.app.engine.doc.history().len();
    r.run("command clip.privacy");
    r.until("who is seen", |r| !r.sh.panels.assemble.found().is_empty());
    let found = r.sh.panels.assemble.found();
    assert_eq!((found.len(), fx(&r), r.sh.s.app.engine.doc.history().len()), (2, 0, before), "{found:?}: found, and nothing changed");
    r.picture("panel-faces.png");
    // one press leaves the first person visible
    let d = r.h.dump();
    let p = d.lines().filter_map(|l| l.split_whitespace().next()).find(|p| p.ends_with("/face")).unwrap_or_else(|| panic!("no row of a face:\n{d}")).to_string();
    r.press(&p);
    r.picture("panel-faces-one.png");
    let p = find(&mut r.h, "cover");
    r.press(&p);
    r.until("the cover", |r| r.sh.s.app.engine.doc.history().len() > before);
    assert_eq!(r.sh.s.app.engine.doc.history().len(), before + 1, "one step");
    assert_eq!(fx(&r), 1);
    let l = call(&r, "privacy", json!({"op": "list"}));
    let text = l.to_string();
    assert!(text.contains(&found[1]) && !text.contains(&format!("\"{}\"", found[0])), "{l}");
    assert!(r.sh.s.app.engine.doc.undo());
    assert_eq!(fx(&r), 0);
    // nobody is left out: everybody is covered
    r.run("command clip.privacy");
    r.until("who is seen again", |r| !r.sh.panels.assemble.found().is_empty());
    let found = r.sh.panels.assemble.found();
    let p = find(&mut r.h, "cover");
    r.press(&p);
    r.until("the cover of all", |r| fx(r) == 1);
    let text = call(&r, "privacy", json!({"op": "list"})).to_string();
    assert!(fx(&r) == 1 && found.len() == 2 && found.iter().all(|f| text.contains(f)), "{found:?} {text}");
}
/// What may be a screen is in the list with what it may be, stays visible until it is clicked, and is covered then.
#[test]
fn what_may_be_a_screen_stays_visible_until_it_is_clicked() {
    let file = root().join("target/scratch/privacy").join(format!("sheet-{}.mp4", std::process::id()));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // a white page with lines of words on a grey wall: a screen without a frame, or a sheet of paper
    let lum = "if(between(X,420,899)*between(Y,200,499),if(lt(mod(Y-200,16),7)*between(X,450,870)*gt(mod(X*5+floor((Y-200)/16)*53,61),22),40,232),128+mod(X*7+Y*13,5))";
    let made = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i", &format!("color=gray:s=1280x720:r=25:d=0.6,geq=lum='{lum}':cb=128:cr=128"), "-c:v", "libx264", "-threads", "2", "-crf", "14", "-pix_fmt", "yuv420p"])
        .arg(&file)
        .status()
        .is_ok_and(|s| s.success());
    if !made {
        return pn_base::skips::missing("ffmpeg");
    }
    let Some(mut r) = Rig::new() else { return };
    let call = |r: &Rig, t: &str, a: Value| r.sh.s.app.call(&Ctx::none(), t, a).unwrap().json;
    call(&r, "media_import", json!({"paths": [file]}));
    let m = r.sh.s.app.project().media.iter().find(|(_, m)| m.name.starts_with("sheet-")).map(|(i, _)| *i).unwrap();
    call(&r, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    r.settle();
    let covered = |r: &Rig| call(r, "privacy", json!({"op": "list"})).to_string();
    r.run("command clip.privacy");
    r.until("that there are no faces", |r| r.h.tree().nodes.iter().any(|n| n.path.ends_with("assemble/screens")));
    let p = find(&mut r.h, "screens");
    r.press(&p);
    r.until("what may be a screen", |r| r.sh.panels.assemble.found() == ["maybe:1"]);
    let row = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("/face")).unwrap_or_else(|| panic!("{}", r.h.dump())).clone();
    let n = row(&r);
    assert!(n.label == "Perhaps a screen 1" && n.value.to_lowercase().contains("visible"), "{} {}", n.label, n.value);
    // nothing is chosen to be covered: the button says why
    let b = find(&mut r.h, "cover");
    assert!(r.h.tree().find(&b).unwrap().flags.has(pn_ui::core::Flags::UNAVAILABLE));
    r.picture("panel-maybe.png");
    r.press(&n.path);
    assert!(!row(&r).value.to_lowercase().contains("visible"), "{}", row(&r).value);
    r.press(&b);
    r.until("the cover", |r| covered(r).contains("maybe:1"));
    let _ = std::fs::remove_file(file);
}
