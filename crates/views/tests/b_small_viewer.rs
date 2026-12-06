//! The options of the viewer as they look (play-viewer-misc): grey and squares around the picture, what is shown and what it is, the shadow of the playhead, the timecode in
//! a window of its own. Parts of the window, made on the reference machine; `POUNCE_BLESS=1` makes them again, and then somebody looks at them.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    sh: Shell,
    h: Headless,
    dir: std::path::PathBuf,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.dir.join("card.png"));
        let _ = std::fs::remove_dir(&self.dir);
    }
}
impl Rig {
    fn new() -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = Home::new();
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("bs-viewer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // unlike itself mirrored, turned or shifted
        let px: Vec<u8> = (0..180u32).flat_map(|y| (0..320u32).map(move |x| (x, y))).flat_map(|(x, y)| if x < 40 && y < 40 { [220, 30, 30, 255] } else { [(x * 200 / 319 + 20) as u8, (y + 40) as u8, 120, 255] }).collect();
        std::fs::write(dir.join("card.png"), pn_ui::render::png::encode_rgba(320, 180, &px)).unwrap();
        let app = App::new(Engine::new());
        let call = |t: &str, a: Value| app.call(&Ctx::none(), t, a).unwrap().json;
        let m = call("media_import", json!({"paths": [dir.join("card.png")]}))["imported"][0]["id"].clone();
        call("timeline", json!({"op": "create", "name": "still", "rate": "25", "size": [320, 180]}));
        call("place", json!({"source": {"media": m, "duration": "8s"}, "mode": "append"}));
        let sh = Shell::new(app);
        sh.s.app.engine.sound.set_silent();
        let mut r = Rig { sh, h: Headless::new(1280.0, 800.0, 1.0), dir, _home };
        r.sh.s.page = Page::Edit;
        r.sh.s.place_playhead(R.from_frame(50), false);
        r.rest();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// The picture of the playhead is there, and nothing moves.
    fn rest(&mut self) {
        let t = Instant::now();
        loop {
            (0..8).for_each(|_| self.step());
            let pb = &self.sh.s.app.engine.playback;
            if pb.current().is_some_and(|c| c.frame == R.to_frame(pb.position())) || t.elapsed() > Duration::from_secs(20) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.h.event(pn_ui::prelude::Event::MouseLeave);
        (0..40).for_each(|_| self.step());
    }
    fn set(&mut self, key: &str, v: Value) {
        let mut p = self.sh.s.prefs.clone();
        p.set(key, &v).unwrap();
        self.sh.s.set_prefs(p);
        self.rest();
    }
    /// What is drawn around a node.
    fn part(&mut self, path: &str, room: f32) -> (u32, u32, Vec<u8>) {
        let r = self.h.tree().nodes.iter().find(|n| n.path.ends_with(path)).map(|n| n.rect).unwrap_or_else(|| panic!("no {path}:\n{}", self.h.dump()));
        let (w, h) = self.h.pixel_size();
        let _ = self.h.pixels().unwrap();
        let px = self.h.pixels().unwrap();
        let (x0, y0) = ((r.x - room).max(0.0) as u32, (r.y - room).max(0.0) as u32);
        let (x1, y1) = (((r.x + r.w + room) as u32).min(w), ((r.y + r.h + room) as u32).min(h));
        let out = (y0..y1).flat_map(|y| px[((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize].to_vec()).collect();
        (x1 - x0, y1 - y0, out)
    }
}
fn same(name: &str, (w, h, px): (u32, u32, Vec<u8>)) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let file = dir.join(format!("viewer-option-{name}.png"));
    if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(&file, pn_ui::render::png::encode_rgba(w, h, &px)).unwrap();
    }
    let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
    assert_eq!((want.w, want.h), (w, h), "{name}: its size");
    let n = want.px.len();
    let (sum, far) = px.chunks_exact(4).zip(&want.px).map(|(a, b)| (0..3).map(|i| (a[i] as f32 - b[i] * 255.0).abs()).fold(0.0, f32::max)).fold((0.0f64, 0), |(s, far), d| (s + d as f64, far + (d > 24.0) as usize));
    // (a letter's edge may move by a shade, nothing may come, go or move)
    assert!(sum / n as f64 <= 0.35 && far * 2000 < n, "{name}: {far} of {n} pixels differ, {:.3} on average", sum / n as f64);
}
#[test]
fn the_options_look_as_they_did() {
    let mut r = Rig::new();
    r.set("surround", json!("18"));
    let grey = r.part("viewer/program", 48.0);
    same("grey", grey.clone());
    r.set("surround", json!("checker"));
    let squares = r.part("viewer/program", 48.0);
    same("checker", squares.clone());
    assert!(grey.2 != squares.2);
    r.set("surround", json!("dim"));
    let plain = r.part("viewer/program", 0.0);
    r.h.ui.run("viewer.data");
    r.rest();
    let data = r.part("viewer/program", 0.0);
    same("data", data.clone());
    assert!(plain.2 != data.2, "the overlay is seen");
    r.h.ui.run("viewer.data");
    r.sh.s.tl.scale = 2.0 * R.fps();
    r.sh.s.tl.origin = Time::ZERO;
    r.set("timeline.shadow", json!(1.0));
    same("shadow", r.part("timeline/shadow", 24.0));
    r.h.ui.run("viewer.timecode");
    r.rest();
    same("timecode", r.h.window_pixels("timecode").unwrap());
}
