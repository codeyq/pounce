//! The map of an album: photos are dragged onto it or put there by its menu, it says how many of them have a place, and one undo takes a step back.
use pn_commands::App;
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_ui::prelude::*;
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::path::PathBuf;

type Num = pn_base::Id;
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
    /// An album "A" of three photos, on the Photo page.
    fn new(name: &str) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let dir = std::env::temp_dir().join(format!("pn-map-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { name: "T".into(), ..Default::default() };
        let mut ids = vec![];
        for i in 0..3 {
            let f = dir.join(format!("DSC_{i:04}.jpg"));
            let px = (0..120 * 80u32).map(|k| [0.2 + 0.005 * (k % 120) as f32, 0.3, 0.1 + 0.2 * i as f32, 1.0]).collect();
            pn_media::save_image(&f, &Image { w: 120, h: 80, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
            ids.push(format!("media:{}", p.add_media(pn_engine::import::item(&f).unwrap())))
        }
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.call(&pn_commands::Ctx::none(), "photo", json!({"op": "album", "name": "A", "ids": ids})).unwrap();
        let q = sh.s.app.engine.doc.snapshot().sequences.values().find(|q| q.album).unwrap().id;
        sh.s.app.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "activate", "timeline": format!("timeline:{q}")})).unwrap();
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir };
        r.settle();
        r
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
    fn clips(&self) -> Vec<Num> {
        let p = self.sh.s.app.engine.doc.snapshot();
        p.sequences.values().find(|q| q.album).map(|q| q.video[0].clips.iter().map(|c| c.id).collect()).unwrap_or_default()
    }
    /// Where each photo of the album is.
    fn places(&self) -> Vec<Option<[f64; 2]>> {
        let p = self.sh.s.app.engine.doc.snapshot();
        let q = p.sequences.values().find(|q| q.album).unwrap();
        q.video[0].clips.iter().map(|c| p.media.get(&c.media).and_then(|m| m.located())).collect()
    }
    fn texts(&mut self) -> Vec<String> {
        let Rig { sh, h, .. } = self;
        h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect()
    }
    fn node(&self, f: impl Fn(&pn_ui::core::Node) -> bool) -> String {
        self.h.tree().nodes.iter().find(|n| f(n)).unwrap_or_else(|| panic!("{}", self.h.dump())).path.clone()
    }
}
#[test]
fn photos_are_put_on_the_map() {
    let mut r = Rig::new("put");
    let c = r.clips();
    r.run("command viewer.map");
    assert!(r.texts().iter().any(|t| t.starts_with("None of these photos has a place")), "{:?}", r.texts());
    let map = r.node(|n| n.path.ends_with("/map"));
    // a photo of the strip that is let go over the map is where it was let go
    let first = r.node(|n| n.path.contains("shots") && n.addr == format!("clip:{}", c[0]));
    r.run(&format!("dragto {first} -> {map}"));
    let p = r.places();
    assert!(p[0].is_some_and(|a| a[0].abs() > 1.0) && p[1].is_none() && p[2].is_none(), "{p:?}");
    assert!(r.texts().iter().any(|t| t.contains("1 of 3 photos have a place")), "{:?}", r.texts());
    // two that are chosen, by the menu of the map, where it was opened
    r.sh.s.sel.set([Obj::Clip(c[1]), Obj::Clip(c[2])]);
    r.sh.s.hold();
    r.settle();
    r.run(&format!("rclick {map}"));
    let here = r.node(|n| n.label == "Put the chosen photos here");
    r.run(&format!("click {here}"));
    let p = r.places();
    assert!(p.iter().all(|x| x.is_some()) && p[1] == p[2], "{p:?}");
    assert!(r.texts().iter().any(|t| t.contains("3 of 3 photos have a place")), "{:?}", r.texts());
    // one step back takes them away again, and the first stays
    r.run("key cmd+z");
    let p = r.places();
    assert!(p[0].is_some() && p[1].is_none() && p[2].is_none(), "{p:?}");
}
