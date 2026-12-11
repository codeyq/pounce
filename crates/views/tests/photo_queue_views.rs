//! Photos are rendered through the render queue: the button of the popover adds a job and starts it, the Deliver page shows it as a card like every job, and no task
//! of the window writes them.
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(name: &str) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let dir = std::env::temp_dir().join(format!("pn-photo-queue-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        let files: Vec<PathBuf> = (0..2u32).map(|i| {
            let f = dir.join("in").join(format!("{i}.png"));
            let px = (0..240 * 160).map(|k| { let v = 0.4 + 0.1 * (k % 240) as f32 / 240.0; [v, v, v, 1.0] }).collect();
            pn_media::save_image(&f, &pn_media::Image { w: 240, h: 160, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            f
        }).collect();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir };
        r.settle();
        let ids: Vec<Value> = r.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let o = r.call("photo", json!({"op": "album", "name": "Grey", "ids": ids}));
        let first = id_of(&o["added"][0]["clip"]).unwrap();
        r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
        r.settle();
        r.sh.s.reach(first);
        r.settle();
        r
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    fn press(&mut self, label: &str) {
        let r = self.h.tree().nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("no '{label}'\n{}", self.h.dump())).rect;
        let (x, y) = (r.cx(), r.cy());
        self.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    }
}

#[test]
fn the_popover_queues_a_job_that_the_deliver_page_shows() {
    let mut r = Rig::new("pop");
    let to = r.dir.join("out");
    r.h.platform().open_answers.push_back(vec![to.clone()]);
    // the popover, and its button: the folder is asked, and a job of the photo is in the queue
    r.run("command photo.export");
    r.press("Render this photo…");
    for _ in 0..3 {
        r.settle();
    }
    let p = r.sh.s.app.project();
    assert_eq!(p.queue.len(), 1, "{}", r.h.dump());
    let j = p.queue[0].clone();
    let x = j.photos.as_ref().expect("a job of photos");
    assert_eq!((x.clips.len(), j.params.text("location")), (1, to.to_str().unwrap()));
    // (the window wrote them in a task of its own, called as the command, before)
    let tasks: Vec<String> = r.sh.s.tasks.list().iter().map(|t| format!("{} {}", t.name(), t.icon())).collect();
    assert!(!tasks.iter().any(|t| t.starts_with("Render photos") || t.ends_with("export_frame")), "no task of the window writes photos: {tasks:?}");
    assert!(r.h.tree().nodes.iter().any(|n| n.label.contains("1 photo is in the render queue")), "the toast says where it is\n{}", r.h.dump());
    // it is rendered by the queue
    let s = r.call("job", json!({"op": "wait", "job": format!("job:{}", j.id), "timeout": 20}));
    assert_eq!(s["state"], "done", "{s}");
    assert_eq!(std::fs::read_dir(&to).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count(), 1);
    // the end is told: which photo it is
    for _ in 0..3 {
        r.settle();
    }
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "Render finished: 0.png"), "{}", r.h.dump());
    // the Deliver page shows its card: the name of the photo, how many they are, the folder
    r.sh.s.page = Page::Deliver;
    r.settle();
    let card = r.h.tree().nodes.iter().find(|n| n.addr == format!("job:{}", j.id)).unwrap_or_else(|| panic!("no card\n{}", r.h.dump())).clone();
    assert_eq!(card.label, "0.png");
    assert!(card.value.starts_with("Done"), "{}", card.value);
    let Rig { sh, h, .. } = &mut r;
    let texts: Vec<String> = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|t| t.text).collect();
    assert!(texts.iter().any(|t| t.starts_with("1 photo · JPEG")) && texts.iter().any(|t| t.ends_with("/out") || t.contains("…") && t.ends_with("out")), "{texts:?}");
    // its Inspector says what it writes
    r.sh.s.sel.replace(pn_views::Obj::Job(j.id));
    r.sh.s.hold();
    r.settle();
    let has = |r: &Rig, t: &str| r.h.tree().nodes.iter().any(|n| n.label == t);
    assert!(has(&r, "Format") && has(&r, "Colour space") && has(&r, "Size"), "{}", r.h.dump());
}
/// `⌘Z` after that is of the photo: the last edit is taken back, and the job stays.
#[test]
fn undo_after_rendering_is_of_the_photo() {
    let mut r = Rig::new("undo");
    let to = r.dir.join("out");
    r.h.platform().open_answers.push_back(vec![to.clone()]);
    let looks = |r: &Rig| serde_json::to_string(&**r.sh.s.app.project().active().unwrap()).unwrap();
    let jobs = |r: &Rig| r.sh.s.app.project().queue.len();
    let clip = format!("clip:{}", r.sh.s.app.project().active().unwrap().video[0].clips[0].id);
    let was = looks(&r);
    r.call("photo", json!({"op": "edit", "ids": [clip], "values": {"exposure": 1}, "label": "Lighter"}));
    r.settle();
    let edited = looks(&r);
    assert!(edited != was);
    r.run("command photo.export");
    r.press("Render this photo…");
    for _ in 0..3 {
        r.settle();
    }
    assert_eq!((jobs(&r), r.h.ui.cmds.label("edit.undo").as_str()), (1, "Undo Lighter"));
    r.run("key cmd+z");
    assert_eq!((looks(&r) == was, jobs(&r)), (true, 1));
    r.run("key shift+cmd+z");
    assert_eq!((looks(&r) == edited, jobs(&r)), (true, 1));
    // the new job of the Deliver page, of photos: what has been done is not called nothing
    r.call("render", json!({"op": "set", "job": "job:0", "photos": true, "preset": "small", "values": {"format": "png"}}));
    r.call("param_set", json!({"target": "job:0", "values": {"location": r.dir.join("draft")}}));
    r.sh.s.page = Page::Deliver;
    r.settle();
    r.run("command job.quick");
    assert_eq!(jobs(&r), 2);
    assert!(!r.h.ui.said().is_some_and(|s| s.0.contains("nothing")), "{:?}", r.h.ui.said());
    for j in r.sh.s.app.project().queue.iter() {
        r.call("job", json!({"op": "wait", "job": format!("job:{}", j.id), "timeout": 20}));
    }
}
/// A border is chosen in the popover, is seen there before anything is written, and the job has it; its words are asked for only where there is a border.
#[test]
fn a_border_is_chosen_and_seen() {
    for size in [(1728.0, 1117.0), (1280.0, 720.0)] {
        let mut r = Rig::new("border");
        r.h = Headless::new(size.0, size.1, 1.0);
        r.h.platform().inset = 84.0;
        r.settle();
        let to = r.dir.join("out");
        r.h.platform().open_answers.push_back(vec![to.clone()]);
        r.run("command photo.export");
        let has = |r: &Rig, n: &str| r.h.tree().nodes.iter().find(|x| x.path.ends_with(&format!("tools/popup/{n}"))).map(|x| x.rect);
        assert!(has(&r, "border").is_some() && has(&r, "border_words").is_none() && has(&r, "look").is_none(), "{}", r.h.dump());
        let path = r.h.tree().nodes.iter().find(|x| x.path.ends_with("popup/border")).unwrap().path.clone();
        r.run(&format!("click {path}\nwait 0.3\nkey down\nkey enter"));
        assert!(has(&r, "border_words").is_some(), "{}", r.h.dump());
        let look = has(&r, "look").expect("a picture of it");
        let go = has(&r, "go").unwrap();
        assert!(look.h >= 96.0 && go.b() <= size.1 && has(&r, "out.which").unwrap().y >= 0.0, "all of it is in the window of {size:?}: {look:?} {go:?}");
        // it comes
        let dark = |r: &mut Rig| {
            let i = r.h.pixels().unwrap();
            let (w, x, y) = (size.0 as usize, look.cx() as usize, look.cy() as usize);
            let at = (y * w + x) * 4;
            i[at] as u32 + i[at + 1] as u32 + i[at + 2] as u32
        };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while dark(&mut r) < 200 {
            assert!(std::time::Instant::now() < end, "no picture comes");
            std::thread::sleep(std::time::Duration::from_millis(50));
            r.settle();
        }
        r.press("Render this photo…");
        for _ in 0..3 {
            r.settle();
        }
        let p = r.sh.s.app.project();
        let j = p.queue.first().cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
        assert_eq!(j.photos.as_ref().unwrap().border, "strip");
        let s = r.call("job", json!({"op": "wait", "job": format!("job:{}", j.id), "timeout": 20}));
        assert_eq!(s["state"], "done", "{s}");
        let f = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.path()).find(|f| f.extension().is_some_and(|e| e == "jpg")).unwrap();
        let i = pn_media::load_image(&f).unwrap();
        assert!(i.w == 240 && i.h > 170, "{}x{}", i.w, i.h);
    }
}
/// A collage: seen in the popover as it will be, saved where the person says.
#[test]
fn a_collage_is_seen_and_saved() {
    for size in [(1728.0, 1117.0), (1280.0, 720.0)] {
        let mut r = Rig::new("collage");
        r.h = Headless::new(size.0, size.1, 1.0);
        r.h.platform().inset = 84.0;
        r.settle();
        let to = r.dir.join("both.jpg");
        r.h.platform().save_answers.push_back(Some(to.clone()));
        r.run("command photo.collage");
        // one photo is chosen: both of the album are meant
        assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("out.which/all") && n.flags.has(pn_ui::core::Flags::CHECKED)), "{}", r.h.dump());
        let page = r.h.tree().nodes.iter().find(|n| n.path.ends_with("popup/page")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
        assert!((page.w / page.h - 0.75).abs() < 0.02 && page.y >= 0.0 && page.b() <= size.1, "{page:?}");
        r.press("Save collage…");
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !to.is_file() {
            assert!(std::time::Instant::now() < end, "{}", r.h.dump());
            std::thread::sleep(std::time::Duration::from_millis(30));
            r.settle();
        }
        r.settle();
        let i = pn_media::load_image(&to).unwrap();
        assert_eq!((i.w, i.h), (2250, 3000));
    }
}
/// A photo in nine pieces, in a folder that the person chooses.
#[test]
fn a_photo_becomes_nine() {
    let mut r = Rig::new("nine");
    r.settle();
    let to = r.dir.join("nine");
    std::fs::create_dir_all(&to).unwrap();
    r.h.platform().open_answers.push_back(vec![to.clone()]);
    r.run("command photo.tiles");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let there = || std::fs::read_dir(&to).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".jpg")).count();
    while there() < 9 {
        assert!(std::time::Instant::now() < end, "{} {}", there(), r.h.dump());
        std::thread::sleep(std::time::Duration::from_millis(30));
        r.settle();
    }
    r.settle();
    let mut v: Vec<_> = std::fs::read_dir(&to).unwrap().flatten().map(|f| f.path()).collect();
    v.sort();
    assert_eq!(v.len(), 9, "{v:?}");
    let i = pn_media::load_image(&v[0]).unwrap();
    assert_eq!(i.w, i.h);
}
/// A photo for documents: where nobody is seen that is said, and nothing can be saved.
#[test]
fn a_photo_for_documents_needs_a_face() {
    let mut r = Rig::new("document");
    r.settle();
    r.run("command photo.document");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let said = |r: &Rig| r.h.dump().lines().any(|l| l.contains("button \"Save…\"") && l.contains("No face is seen"));
    while !said(&r) {
        assert!(std::time::Instant::now() < end, "{}", r.h.dump());
        std::thread::sleep(std::time::Duration::from_millis(30));
        r.settle();
    }
}
