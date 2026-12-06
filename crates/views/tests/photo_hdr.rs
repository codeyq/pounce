//! HDR and lens blur on the Photo page: what a press on their rows does, what the viewer then shows on which display, and that one step takes it back.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::Display;
use pn_ui::prelude::*;
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;

struct Rig {
    sh: Shell,
    h: Headless,
    c: Vec<pn_base::Id>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        (0..self.c.len()).for_each(|i| drop(std::fs::remove_file(self.dir.join(format!("{i}.png")))));
        let _ = std::fs::remove_dir(&self.dir);
    }
}
impl Rig {
    /// Two photos in an album, on a display that has so many times the light of white to give.
    fn new(name: &str, headroom: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let dir = std::env::temp_dir().join(format!("pn-photo-hdr-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (240u32, 160u32);
        let files: Vec<PathBuf> = (0..2).map(|i| {
            let f = dir.join(format!("{i}.png"));
            let px = (0..w * h).map(|k| { let v = 0.3 + 0.7 * (k % w) as f32 / w as f32; [v, v, v, 1.0] }).collect();
            pn_media::save_image(&f, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            f
        }).collect();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1080.0, 1.0);
        h.platform().inset = 84.0;
        h.platform().displays = vec![Display { id: 1, name: "D".into(), size: vec2(1728.0, 1080.0), scale: 1.0, main: true, hz: 60.0, headroom, now: headroom, reference: 0.0 }];
        let mut r = Rig { sh, h, c: vec![], dir };
        r.settle();
        let ids: Vec<Value> = r.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let o = r.call("photo", json!({"op": "album", "name": "Real", "ids": ids}));
        r.c = o["added"].as_array().unwrap().iter().map(|c| id_of(&c["clip"]).unwrap()).collect();
        r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
        r.settle();
        r.sh.s.reach(r.c[0]);
        r.settle();
        r
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        (0..4).for_each(|_| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    /// The space of the picture in the viewer and how bright it is at most, when it has come.
    fn shown(&mut self, want: &str) -> (String, f32) {
        let mut now = (String::new(), 0.0);
        for _ in 0..200 {
            self.settle();
            if let Some(f) = self.sh.s.app.engine.playback.current() {
                now = (f.out_space.clone(), f.peak);
                if now.0 == want {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        now
    }
    fn hdr(&self, i: usize) -> Value {
        self.call("photo", json!({"op": "get", "ids": [format!("clip:{}", self.c[i])]}))["photos"][0]["hdr"].clone()
    }
}
/// A press on HDR: the photo is made for the display, and the display is asked for its light. Undone, or beside another photo, it is the one of SDR.
#[test]
fn hdr_is_switched_on() {
    let mut r = Rig::new("on", 4.0);
    let sdr = r.sh.s.f.p.color.output.clone();
    assert_eq!(r.shown(&sdr).0, sdr);
    r.run("click inspector/photo/hdr/value");
    assert_eq!(r.hdr(0), json!(100.0), "{}", r.h.dump());
    assert_eq!(r.shown("p3d65-pq"), ("p3d65-pq".to_string(), 1000.0));
    assert!(r.h.platform().edr.iter().any(|w| w.is_main()), "the display was not asked for its light");
    r.sh.s.reach(r.c[1]);
    assert_eq!(r.shown(&sdr).0, sdr, "the other photo has none");
    r.settle();
    assert!(r.h.platform().edr.is_empty(), "the display keeps its light for nothing");
    r.sh.s.reach(r.c[0]);
    assert_eq!(r.shown("p3d65-pq").0, "p3d65-pq");
    r.sh.s.app.engine.doc.undo();
    assert_eq!((r.shown(&sdr).0, r.hdr(0)), (sdr, Value::Null));
}
/// A display without more light than white gets the photo of SDR, whatever is switched on.
#[test]
fn an_sdr_display_gets_the_photo_of_sdr() {
    let mut r = Rig::new("sdr", 1.0);
    let sdr = r.sh.s.f.p.color.output.clone();
    r.shown(&sdr);
    let before = r.sh.s.app.engine.playback.current().map(|f| f.serial);
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"hdr": 100}}));
    // (the picture from before it was switched on is SDR whatever is done: one that comes after it is looked at)
    for i in 0.. {
        r.settle();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let f = r.sh.s.app.engine.playback.current();
        assert!(f.as_ref().is_none_or(|f| f.out_space == sdr), "HDR on an SDR display");
        if f.map(|f| f.serial) != before && i > 20 {
            break;
        }
        assert!(i < 400, "no picture came");
    }
}
/// How much of it there is, is a row of its own while it is on; the rows of lens blur come with the blur, and a press on the photo says what is sharp.
#[test]
fn rows_come_with_what_they_are_of() {
    let mut r = Rig::new("rows", 4.0);
    assert!(!r.h.dump().contains("photo/hdr_amount"));
    r.run("click inspector/photo/hdr/value");
    assert!(r.h.dump().contains("photo/hdr_amount"));
    r.run("click inspector/photo.tabs/photo.detail");
    assert!(r.h.dump().contains("photo/lens_blur") && !r.h.dump().contains("photo/lens_blur_focus"), "{}", r.h.dump());
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"lens_blur": 50}}));
    r.settle();
    assert!(r.h.dump().contains("photo/lens_blur_focus") && r.h.dump().contains("photo/lens_blur_blades"), "{}", r.h.dump());
    let blur = |r: &Rig| r.call("photo", json!({"op": "get", "ids": [format!("clip:{}", r.c[0])]}))["photos"][0]["lens_blur"].clone();
    assert_eq!(blur(&r), json!({"amount": 50.0, "focus": "auto", "blades": 0}));
    r.sh.s.pick.aim = Some(pn_views::desk::pick::Aim::Focus);
    r.settle();
    r.run("click photo/viewer/program");
    let b = blur(&r);
    let f = b["focus"].as_array().unwrap_or_else(|| panic!("{b}")).iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
    assert!((f[0] - 0.5).abs() < 0.01 && (f[1] - 0.5).abs() < 0.01, "{b}");
}
