//! A film of photos, from the Photo page.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
    /// Clips of the album, and what they show.
    photos: Vec<(u64, u64)>,
    dir: std::path::PathBuf,
}
impl Rig {
    fn new(name: &str, n: usize) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let dir = std::env::temp_dir().join(format!("pn-photo-film-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<_> = (0..n)
            .map(|k| {
                let f = dir.join(format!("IMG_{k}.png"));
                let at = |i: usize| { let (x, y) = ((i % 480) as f32 / 480.0, (i / 480) as f32 / 320.0); let w = ((x * (9.0 + 7.0 * k as f32)).sin() * (y * (5.0 + k as f32)).cos()).abs(); [0.1 + 0.6 * w, 0.2 + 0.2 * k as f32 * y, 0.7 - 0.5 * w, 1.0] };
                pn_media::save_image(&f, &pn_media::Image { w: 480, h: 320, px: (0..480 * 320).map(at).collect(), color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
                f
            })
            .collect();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap().json;
        call("project", json!({"op": "new", "name": "P", "rate": "25", "size": [640, 360]}));
        let ids: Vec<Value> = call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let o = call("photo", json!({"op": "album", "name": "Autumn", "ids": ids}));
        let id = |v: &Value| pn_commands::id_of(v).unwrap();
        let photos = o["added"].as_array().unwrap().iter().map(|c| (id(&c["clip"]), id(&c["media"]))).collect();
        let mut sh = Shell::new(app.clone());
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { app, sh, h, photos, dir };
        (0..6).for_each(|_| r.step());
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// What the film that is made shows.
    fn film(&mut self, choose: &[usize]) -> Vec<u64> {
        let v: Vec<Obj> = choose.iter().map(|i| Obj::Clip(self.photos[*i].0)).collect();
        self.sh.s.sel.set(v.into_iter());
        self.sh.s.sub.clear();
        self.sh.s.hold();
        (0..4).for_each(|_| self.step());
        assert_eq!(self.h.ui.cmds.reason("photo.film"), None);
        self.h.ui.run("photo.film");
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            self.step();
            let p = self.app.project();
            if let Some(q) = p.sequences.values().find(|q| !q.album && q.name == "Autumn") {
                (0..4).for_each(|_| self.step());
                assert_eq!((self.sh.s.page, p.active_sequence), (Page::Edit, q.id), "it is seen");
                return q.video.iter().flat_map(|t| &t.clips).map(|c| c.media).collect();
            }
            assert!(Instant::now() < end, "no film was made");
            std::thread::sleep(Duration::from_millis(10))
        }
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Of those that are chosen.
#[test]
fn chosen_photos_become_a_film() {
    let mut r = Rig::new("chosen", 4);
    let of = r.film(&[0, 2]);
    assert!(!of.is_empty() && of.iter().all(|m| [r.photos[0].1, r.photos[2].1].contains(m)), "{of:?} of {:?}", r.photos);
}
/// One alone stands for its album.
#[test]
fn an_album_becomes_a_film() {
    let mut r = Rig::new("album", 4);
    let of = r.film(&[1]);
    assert!(of.len() >= 3, "{of:?} of {:?}", r.photos);
}
