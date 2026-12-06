//! One value, one number (ui-spec G-52a): the Colour page and the Photo page show contrast and saturation of a node as the commands say them,
//! how much more or less of it there is (0 = as it is), and a number that is typed on either is the same factor in the node as by `param_set`.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn settle(&mut self) {
        self.step(4);
        let Rig { sh, h, .. } = self;
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    fn typed(&mut self, path: &str, v: &str) {
        self.run(&format!("dblclick {path}\nkey cmd+a\ntype {v}\nkey enter"));
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let r = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.settle();
        r
    }
    /// The number that a row shows.
    fn shown(&self, path: &str) -> f32 {
        let n = self.h.tree().find(path).unwrap_or_else(|| panic!("no {path}\n{}", self.h.dump()));
        n.value.replace('\u{2212}', "-").trim_end_matches('%').trim().parse().unwrap_or_else(|_| panic!("{path}: '{}'", n.value))
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
}
const CLIP: Id = 51;
/// A clip of a film on the Colour page, chosen.
fn colour() -> Rig {
    pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
    let _home = pn_base::Home::new();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let mut c = Clip { id: CLIP, name: "Shot".into(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 2, ..Default::default() };
    let s = schemas::generator("solid").unwrap();
    c.gen_params.set(s, s.defs[0].id, [0.4, 0.4, 0.4, 1.0], None).unwrap();
    let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
    let id = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
    p.active_sequence = id;
    let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
    sh.s.page = Page::Color;
    let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
    r.step(6);
    r.sh.s.click(Obj::Clip(CLIP), None);
    r.settle();
    r
}
/// One photo of an album on the Photo page, chosen.
fn photo() -> (Rig, Id) {
    pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
    let _home = pn_base::Home::new();
    let mut p = Project { name: "T".into(), ..Default::default() };
    let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
    let m = p.add_media(MediaItem { name: "0.jpg".into(), path: "/nowhere/0.jpg".into(), info, offline: true, ..Default::default() });
    let c = p.new_id();
    let clip = Arc::new(Clip { id: c, media: m, name: "c0".into(), dur: Time::SECOND, ..Default::default() });
    let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: vec![clip], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "A".into(), width: 600, height: 400, album: true, video: vec![t], ..Default::default() });
    let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
    sh.s.page = Page::Photo;
    let mut h = Headless::new(2400.0, 2300.0, 1.0);
    h.platform().inset = 84.0;
    let mut r = Rig { sh, h, _home };
    r.settle();
    r.sh.s.sel.clear();
    r.sh.s.sub.clear();
    r.sh.s.sel.add(Obj::Clip(c));
    r.sh.s.hold();
    r.settle();
    (r, c)
}
/// The corrector of a clip that a photo's edits go to (or the first one of a film).
fn node(r: &Rig, clip: Id) -> Node {
    let p = r.sh.s.app.engine.doc.snapshot();
    let c = p.sequences.values().find_map(|s| s.clip(clip)).unwrap().clone();
    c.grade.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Corrector && n.label.is_empty()).unwrap().clone()
}
fn kept(r: &Rig, clip: Id, id: &str) -> f32 {
    node(r, clip).params.value(schemas::node(), id, Time::ZERO)[0]
}
fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 1e-4, "{what}: {a} instead of {b}");
}
/// The Colour page shows the number of `param_set`, and what is typed there is what `param_set` makes of it.
#[test]
fn the_colour_page_shows_the_number_of_the_commands() {
    let mut r = colour();
    r.call("param_set", json!({"target": format!("node:{CLIP}/1"), "values": {"contrast": 20, "saturation": -30}}));
    near(kept(&r, CLIP, "contrast"), 1.2, "the factor that the node keeps");
    near(r.shown("inspector/top/contrast/value"), 20.0, "the desk of the Colour page");
    near(r.shown("inspector/bottom/saturation/value"), -30.0, "the desk of the Colour page");
    let n = r.steps();
    r.typed("inspector/top/contrast/value", "35");
    near(kept(&r, CLIP, "contrast"), 1.35, "typed on the Colour page");
    assert_eq!(r.steps(), n + 1, "one step");
    let got = r.call("param_get", json!({"target": format!("node:{CLIP}/1")}));
    assert_eq!(got["values"]["contrast"].as_f64(), Some(35.0), "{got}");
    // the slider goes as far as the commands do: what is typed beyond it is the factor's end
    r.typed("inspector/top/contrast/value", "700");
    near(kept(&r, CLIP, "contrast"), 8.0, "700 is the factor 8");
    r.run("key cmd+z");
    near(kept(&r, CLIP, "contrast"), 1.35, "undone in one step");
    // reset is 0, the factor 1
    r.typed("inspector/bottom/saturation/value", "0");
    near(kept(&r, CLIP, "saturation"), 1.0, "0 = as it is");
}
/// The Photo page shows the same number, and 20 typed there is the factor 1.2 that `param_set` makes of 20.
#[test]
fn the_photo_page_shows_the_same_number() {
    let (mut r, c) = photo();
    r.run("click photo.tabs/photo.light");
    r.typed("inspector/photo/contrast/value", "20");
    near(kept(&r, c, "contrast"), 1.2, "typed on the Photo page");
    near(r.shown("inspector/photo/contrast/value"), 20.0, "the row of the Photo page");
    let addr = format!("node:{c}/{}", node(&r, c).id);
    let got = r.call("param_get", json!({"target": addr}));
    assert_eq!(got["values"]["contrast"].as_f64(), Some(20.0), "{got}");
    // a number of the command is shown as it is
    r.call("param_set", json!({"target": addr, "values": {"saturation": -30}}));
    r.run("click photo.tabs/photo.colour");
    near(r.shown("inspector/photo/saturation/value"), -30.0, "param_set -30 on the Photo page");
    near(kept(&r, c, "saturation"), 0.7, "the factor");
    // the rows of the node, as the Inspector of every other page makes them, say the same
    let p = r.sh.s.app.engine.doc.snapshot();
    let n = node(&r, c);
    let set = pn_views::params::ParamRef { schema: schemas::node(), set: &n.params, t: Time::ZERO };
    let rows = pn_views::Params::new("node", vec![(addr.clone(), set)], p.active().unwrap().rate.frame_dur(), |d| matches!(d.id, "contrast" | "saturation")).unwrap();
    let v = |id: &str| rows.val_of(id).unwrap().v[0];
    near(v("contrast"), 20.0, "Inspector row");
    near(v("saturation"), -30.0, "Inspector row");
    let d = rows.desc_of("contrast").unwrap();
    assert_eq!((d.def[0], d.smin, d.smax, d.min, d.max), (0.0, -100.0, 100.0, -100.0, 700.0), "one range");
}
