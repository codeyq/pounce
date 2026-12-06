//! While one photographs, in the window: the newest photo is shown as it comes, and who looks at another one stays with it.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell};
use std::path::Path;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
}
impl Rig {
    fn step(&mut self, n: usize) {
        let Rig { sh, h } = self;
        (0..n).for_each(|_| drop(h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui))))
    }
    fn until(&mut self, what: &str, f: impl Fn(&Shell) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !f(&self.sh) {
            assert!(Instant::now() < end, "{what}: {}", self.h.dump());
            self.step(2);
            std::thread::sleep(Duration::from_millis(20))
        }
    }
    fn seen(sh: &Shell) -> String {
        sh.s.clip_under_playhead().map_or(String::new(), |c| c.name.clone())
    }
    fn photos(sh: &Shell) -> usize {
        sh.s.f.p.sequences.values().filter(|s| s.album).map(|s| s.video[0].clips.len()).sum()
    }
}
fn shoot(d: &Path, name: &str, light: f32) {
    let px = (0..90 * 60).map(|i| [light * ((i / 9) % 3) as f32 / 3.0, light, 0.3, 1.0]).collect();
    pn_media::save_image(&d.join(name), &pn_media::Image { w: 90, h: 60, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap()
}
#[test]
fn the_newest_photo_is_shown_as_it_comes() {
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    let d = std::env::temp_dir().join(format!("pn-follow-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
    sh.s.page = Page::Photo;
    let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0) };
    r.step(6);
    pn_views::photo_follow::chosen(&mut r.sh.s, &mut r.h.ui, &d.to_string_lossy());
    r.step(2);
    assert_eq!(r.h.ui.cmds.is_on("photo.follow"), true);
    shoot(&d, "a.jpg", 0.3);
    r.until("the first one is there and shown", |s| Rig::seen(s) == "a.jpg");
    shoot(&d, "b.jpg", 0.5);
    r.until("so is the next one", |s| Rig::seen(s) == "b.jpg");
    let a = r.sh.s.seq().unwrap().video[0].clips[0].id;
    pn_views::photo_grid::come_to(&mut r.sh.s, a);
    r.step(3);
    shoot(&d, "c.jpg", 0.7);
    r.until("the third one is there", |s| Rig::photos(s) == 3);
    r.step(6);
    assert_eq!(Rig::seen(&r.sh), "a.jpg", "who looks at another photo stays with it");
    pn_views::photo_follow::run(&mut r.sh.s, &mut r.h.ui);
    r.step(2);
    assert!(!r.h.ui.cmds.is_on("photo.follow") && r.sh.s.app.engine.watched.folders().is_empty());
    ["a.jpg", "b.jpg", "c.jpg"].iter().for_each(|f| drop(std::fs::remove_file(d.join(f))));
    std::fs::remove_dir(&d).unwrap()
}
