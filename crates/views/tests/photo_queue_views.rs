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
    assert!(r.h.tree().nodes.iter().any(|n| n.label.contains("1 photos are in the render queue")), "the toast says where it is\n{}", r.h.dump());
    // it is rendered by the queue
    let s = r.call("job", json!({"op": "wait", "job": format!("job:{}", j.id), "timeout": 20}));
    assert_eq!(s["state"], "done", "{s}");
    assert_eq!(std::fs::read_dir(&to).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count(), 1);
    // the Deliver page shows its card: the album's name, how many photos, the folder
    r.sh.s.page = Page::Deliver;
    r.settle();
    let card = r.h.tree().nodes.iter().find(|n| n.addr == format!("job:{}", j.id)).unwrap_or_else(|| panic!("no card\n{}", r.h.dump())).clone();
    assert_eq!(card.label, "Grey");
    assert!(card.value.starts_with("Done"), "{}", card.value);
    let Rig { sh, h, .. } = &mut r;
    let texts: Vec<String> = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|t| t.text).collect();
    assert!(texts.iter().any(|t| t.starts_with("1 photos · JPEG")), "{texts:?}");
    // its Inspector says what it writes
    r.sh.s.sel.replace(pn_views::Obj::Job(j.id));
    r.sh.s.hold();
    r.settle();
    let has = |r: &Rig, t: &str| r.h.tree().nodes.iter().any(|n| n.label == t);
    assert!(has(&r, "Format") && has(&r, "Colour space") && has(&r, "Size"), "{}", r.h.dump());
}
