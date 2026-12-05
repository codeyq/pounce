//! Gradients and ellipses of a photo are held where they are seen, however the photo lies in its frame.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};

struct Rig {
    sh: Shell,
    h: Headless,
    clip: pn_base::Id,
}
impl Rig {
    /// A photo of 3:2 in an album of its own, with these settings.
    fn new(name: &str, values: Value) -> (Rig, std::path::PathBuf) {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let dir = std::env::temp_dir().join(format!("pn-photo-handles-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("0.png");
        let px = (0..240 * 160).map(|k| { let v = 0.4 + 0.1 * (k % 240) as f32 / 240.0; [v, v, v, 1.0] }).collect();
        pn_media::save_image(&f, &pn_media::Image { w: 240, h: 160, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(2400.0, 1600.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, clip: 0 };
        r.settle();
        let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        let o = r.call("photo", json!({"op": "album", "name": "Real", "ids": [m]}));
        r.clip = id_of(&o["added"][0]["clip"]).unwrap();
        r.call("photo", json!({"op": "edit", "ids": [o["added"][0]["clip"]], "values": values}));
        r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
        r.settle();
        r.sh.s.sel.clear();
        r.sh.s.sel.add(Obj::Clip(r.clip));
        r.sh.s.hold();
        r.settle();
        (r, dir)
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
    /// A drag in shares of the photo as it is seen.
    fn drag(&mut self, a: [f32; 2], b: [f32; 2]) {
        let v = self.h.tree().find("viewer/program").unwrap_or_else(|| panic!("{}", self.h.dump())).rect;
        let to = |p: [f32; 2]| (v.x + p[0] * v.w, v.y + p[1] * v.h);
        let (p, q) = (to(a), to(b));
        self.h.mouse_move(p.0, p.1);
        self.settle();
        self.h.mouse_down(p.0, p.1);
        self.settle();
        for k in 1..=4 {
            self.h.mouse_move(p.0 + (q.0 - p.0) * k as f32 / 4.0, p.1 + (q.1 - p.1) * k as f32 / 4.0);
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        self.h.mouse_up(q.0, q.1);
        self.settle();
    }
    /// A mask that is the subject: its part and where that is.
    fn mask(&mut self, part: &str, points: Value) -> (pn_base::Id, pn_base::Id) {
        let o = self.call("photo", json!({"op": "mask", "ids": [format!("clip:{}", self.clip)], "part": part, "points": points, "soft": 0.1}));
        let node: pn_base::Id = o["mask"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap();
        let w = id_of(&o["masks"][0]["window"]).unwrap();
        self.settle();
        self.sh.s.set_sub(Obj::Window(self.clip, node, w));
        self.settle();
        (node, w)
    }
    fn centre(&self, (node, w): (pn_base::Id, pn_base::Id)) -> [f32; 2] {
        let n = self.sh.s.node(self.clip, node).unwrap();
        let w = n.windows.iter().find(|x| x.id == w).unwrap();
        let c = w.params.v2(schemas::window(), schemas::wp::CENTER, Time::ZERO);
        [c.x, c.y]
    }
}
fn near(a: [f32; 2], b: [f32; 2], what: &str) {
    assert!((a[0] - b[0]).abs() < 0.02 && (a[1] - b[1]).abs() < 0.02, "{what}: {a:?} and not {b:?}")
}
#[test]
fn an_ellipse_is_held_where_it_is_seen() {
    // as it is
    let (mut r, dir) = Rig::new("plain", json!({"exposure": 0.0}));
    let m = r.mask("radial", json!([[0.25, 0.5], [0.4, 0.7]]));
    r.drag([0.25, 0.5], [0.4, 0.5]);
    near(r.centre(m), [0.4, 0.5], "as it is");
    std::fs::remove_dir_all(&dir).unwrap();
    // mirrored: what is right in the file is seen left
    let (mut r, dir) = Rig::new("mirrored", json!({"flip_h": true}));
    let m = r.mask("radial", json!([[0.75, 0.5], [0.9, 0.7]]));
    r.drag([0.25, 0.5], [0.4, 0.5]);
    near(r.centre(m), [0.6, 0.5], "mirrored");
    std::fs::remove_dir_all(&dir).unwrap();
    // upright in a frame that lies
    let (mut r, dir) = Rig::new("upright", json!({"turn": 90}));
    let m = r.mask("radial", json!([[0.5, 0.25], [0.8, 0.4]]));
    r.drag([0.5, 0.25], [0.7, 0.5]);
    near(r.centre(m), [0.7, 0.5], "upright");
    std::fs::remove_dir_all(&dir).unwrap();
}
/// "Turn right" turns right what is seen, also of a photo that is mirrored.
#[test]
fn right_is_right() {
    for (name, values, degrees) in [("right", json!({"exposure": 0.0}), 90), ("mirror", json!({"flip_h": true}), 270), ("twice", json!({"flip_h": true, "flip_v": true}), 90)] {
        let (mut r, dir) = Rig::new(name, values);
        for script in ["click photo.tabs/photo.frame", "click crop.turn_right"] {
            let Rig { sh, h, .. } = &mut r;
            if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
                panic!("{script}: {e:#}\n{}", r.h.dump())
            }
            r.settle()
        }
        let p = r.sh.s.app.project();
        let m = &p.media[&p.active().unwrap().clip(r.clip).unwrap().media];
        assert_eq!(m.decode.turn, degrees, "{name}");
        std::fs::remove_dir_all(&dir).unwrap()
    }
}
