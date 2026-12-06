//! While a slider is dragged at 100 % the window shows what is on the screen of a large photo, drawn alone: nobody sees that it is not the whole one.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const PHOTO: (u32, u32) = (5000, 3400);
const WINDOW: (usize, usize) = (1400, 900);
struct Rig {
    sh: Shell,
    h: Headless,
}
impl Rig {
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn step(&mut self) {
        let Rig { sh, h } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, line: &str) {
        let Rig { sh, h } = self;
        h.run(line, &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    }
    /// Until the player shows a picture of this moment like that.
    fn until(&mut self, what: &str, ok: impl Fn(&pn_engine::playback::ViewerFrame) -> bool) {
        let (t, rev) = (Instant::now(), self.sh.s.app.engine.doc.revision());
        while !self.sh.s.app.engine.playback.current().is_some_and(|v| v.rev >= rev && ok(&v)) {
            assert!(t.elapsed() < Duration::from_secs(40), "{what}");
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        self.step();
    }
}
#[test]
fn a_photo_at_100_percent_is_dragged() {
    pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
    let dir = std::env::temp_dir().join(format!("pn-photo-seen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("large.png");
    // (a step in every third pixel: a pixel beside its place is another one)
    let px = (0..PHOTO.0 * PHOTO.1).map(|k| { let (x, y) = (k % PHOTO.0, k / PHOTO.0); let v = if (x / 3 + y / 3) % 2 == 0 { 0.2 } else { 0.5 }; [v + 0.1 * x as f32 / PHOTO.0 as f32, v, v + 0.1 * y as f32 / PHOTO.1 as f32, 1.0] }).collect();
    pn_media::save_image(&f, &pn_media::Image { w: PHOTO.0, h: PHOTO.1, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
    sh.s.page = Page::Photo;
    let mut h = Headless::new(WINDOW.0 as f32, WINDOW.1 as f32, 1.0);
    h.platform().inset = 84.0;
    let mut r = Rig { sh, h };
    r.step();
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let o = r.call("photo", json!({"op": "album", "name": "Real", "ids": [m]}));
    let clip = o["added"][0]["clip"].clone();
    r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
    r.until("the photo never came", |v| v.complete);
    let v = r.h.tree().find("viewer/program").unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
    r.h.mouse_move(v.x + v.w * 0.5, v.y + v.h * 0.5);
    r.step();
    r.run("key alt+z");
    r.until("it is not shown at 100 %", |v| v.complete && v.tex.width() == PHOTO.0);
    let view = r.h.tree().find("viewer/program").unwrap().rect;
    // every change is seen as it is, and only what is on the screen is drawn for it
    // (the whole one follows at once, and on a busy machine it is there before this looks: then the next change is looked at)
    let mut seen = 0;
    for k in (0..12).cycle().take(120) {
        if seen == 3 {
            break;
        }
        r.call("photo", json!({"op": "edit", "ids": [clip], "values": {"exposure": 0.1 + 0.05 * k as f64}}));
        r.until("the change was never seen", |_| true);
        let player = r.sh.s.app.engine.playback.clone();
        let Some(a) = player.current().filter(|v| v.detail.is_some()) else { continue };
        let drag = r.h.pixels().unwrap();
        if !player.current().is_some_and(|b| b.serial == a.serial) {
            continue;
        }
        r.until("the whole photo never came", |v| v.complete && v.tex.width() == PHOTO.0 && v.detail.is_none());
        let whole = r.h.pixels().unwrap();
        // (what lies over the picture, at its edges, moves by itself)
        let at = |x: f32, y: f32| (y as usize * WINDOW.0 + x as usize) * 4;
        let mut most = 0u8;
        for y in 0..(view.h as usize - 160) {
            for x in 0..(view.w as usize - 160) {
                let i = at(view.x + 80.0 + x as f32, view.y + 80.0 + y as f32);
                most = (0..3).map(|c| drag[i + c].abs_diff(whole[i + c])).fold(most, u8::max)
            }
        }
        assert!(most <= 1, "{most} steps of 8 bits apart");
        let i = at(view.x + view.w * 0.5, view.y + view.h * 0.5);
        assert!((0..9).map(|k| whole[i + k * 4]).max() > (0..9).map(|k| whole[i + k * 4]).min().map(|v| v + 20), "the photo is not seen");
        seen += 1;
    }
    assert!(seen >= 3, "{seen} of 120 changes were seen as what is on the screen");
    r.sh.s.app.engine.playback.shutdown();
    std::fs::remove_file(&f).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}
