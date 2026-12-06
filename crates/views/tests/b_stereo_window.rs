//! (vr-stereo) Both eyes in the window: two recordings paired by a command of their menu, the eyes aligned by one of the clip, both eyes at once in the
//! viewer. What cannot be done says why; what is lit is seen.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn media(p: &mut Project, name: &str) -> Id {
    let d = R.from_frame(1000);
    let info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 1000, par: 1.0, ..Default::default() }], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
}
struct Rig {
    sh: Shell,
    h: Headless,
    m: [Id; 2],
    clip: Id,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { name: "T".into(), ..Default::default() };
        let m = [media(&mut p, "left.mov"), media(&mut p, "right.mov")];
        let clip = p.new_id();
        let c = Arc::new(Clip { id: clip, media: m[0], name: "c".into(), dur: R.from_frame(50), ..Default::default() });
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: vec![c], ..Default::default() });
        let seq = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 1920, height: 1080, video: vec![t], ..Default::default() });
        p.active_sequence = seq;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut h = Headless::new(3200.0, 2200.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, m, clip };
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
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn why(&self, id: &str) -> String {
        self.h.ui.cmds.reason(id).unwrap_or_default().to_string()
    }
    fn call(&mut self, tool: &str, a: serde_json::Value) {
        self.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        self.settle();
    }
    fn choose(&mut self, objs: &[Obj]) {
        self.sh.s.sel.clear();
        for o in objs {
            self.sh.s.sel.add(o.clone());
        }
        self.sh.s.hold();
        self.settle();
    }
}
/// Both eyes side by side, above each other, as an anaglyph: of a timeline of both, one at a time, with its badge while it is on.
#[test]
fn both_eyes_in_the_viewer() {
    let mut r = Rig::new();
    for id in ["viewer.sideBySide", "viewer.topBottom", "viewer.anaglyph"] {
        assert!(!r.why(id).is_empty(), "{id} on a timeline of one picture");
    }
    r.call("timeline", json!({"op": "settings", "values": {"stereo": true}}));
    let eye = |r: &Rig| r.sh.s.playback().view().eye;
    for (id, n, badge) in [("viewer.sideBySide", 3, "sideBySide"), ("viewer.topBottom", 4, "topBottom"), ("viewer.anaglyph", 5, "anaglyph")] {
        assert!(r.why(id).is_empty(), "{id}: {}", r.why(id));
        r.cmd(id);
        assert!(eye(&r) == n && r.h.ui.cmds.is_on(id) && r.h.dump().contains(badge), "{id}");
    }
    r.cmd("viewer.anaglyph");
    assert!(eye(&r) == 0 && !r.h.ui.cmds.is_on("viewer.anaglyph"));
}
/// Two recordings chosen are paired, the first as the left eye; one alone is not.
#[test]
fn two_recordings_are_paired_from_their_menu() {
    let mut r = Rig::new();
    let m = r.m;
    r.choose(&[Obj::Media(m[0])]);
    assert!(!r.why("media.pairEyes").is_empty());
    r.choose(&[Obj::Media(m[0]), Obj::Media(m[1])]);
    assert!(r.why("media.pairEyes").is_empty(), "{}", r.why("media.pairEyes"));
    r.cmd("media.pairEyes");
    let p = r.sh.s.app.engine.doc.snapshot();
    assert_eq!(p.media[&m[0]].decode.right_eye.map(|e| e.media), Some(m[1]));
    assert!(p.media[&m[0]].both_eyes(0));
}
/// Align eyes is offered for clips of a timeline of both eyes.
#[test]
fn align_eyes_is_offered_where_there_are_eyes() {
    let mut r = Rig::new();
    let c = r.clip;
    r.choose(&[Obj::Clip(c)]);
    assert!(!r.why("clip.alignEyes").is_empty(), "a timeline of one picture");
    r.call("timeline", json!({"op": "settings", "values": {"stereo": true}}));
    r.choose(&[Obj::Clip(c)]);
    assert!(r.why("clip.alignEyes").is_empty(), "{}", r.why("clip.alignEyes"));
}
