//! Photographs, pictures of everything around, of both eyes, with depth and recorded motion in the window: what can be done is offered, what cannot says
//! why, and what is lit is seen in the viewer.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::sync::Arc;

type Id = pn_base::Id;
const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn media(p: &mut Project, name: &str, (w, h): (u32, u32), change: impl FnOnce(&mut MediaInfo)) -> Id {
    let d = f(1000);
    let mut info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: w, height: h, frames: 1000, par: 1.0, ..Default::default() }], ..Default::default() };
    change(&mut info);
    p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
}
struct Rig {
    sh: Shell,
    h: Headless,
    /// Clips: film, 360 film, both eyes, with depth.
    c: [Id; 4],
    seq: Id,
    photo: Id,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { name: "T".into(), ..Default::default() };
        let m = [
            media(&mut p, "film.mov", (1920, 1080), |_| {}),
            media(&mut p, "round.mp4", (2048, 1024), |i| i.video[0].projection = "equirect".into()),
            media(&mut p, "eyes.mov", (1920, 1080), |i| i.video[0].spatial = true),
            media(&mut p, "deep.mov", (1920, 1080), |i| i.tracks = vec![TrackRole { track: 3, role: "disparity".into(), codec: "hevc".into() }]),
        ];
        let photo = media(&mut p, "photo.jpg", (600, 400), |i| {
            (i.duration, i.video[0].duration, i.video[0].frames, i.video[0].codec) = (Time::ZERO, Time::ZERO, 1, "image".into());
            i.container = "image".into()
        });
        let mut c = [0; 4];
        let mut clips: Vec<Arc<Clip>> = (0..4)
            .map(|i| {
                c[i] = p.new_id();
                Arc::new(Clip { id: c[i], media: m[i], name: format!("c{i}"), start: f(i as i64 * 50), dur: f(50), src_in: f(100), ..Default::default() })
            })
            .collect();
        // (the footage is away: a picture that is there)
        clips.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: f(200), dur: f(50), ..Default::default() }));
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        let seq = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 2048, height: 1024, video: vec![t], ..Default::default() });
        p.active_sequence = seq;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut h = Headless::new(3200.0, 2200.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c, seq, photo };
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
    fn select(&mut self, o: Obj) {
        self.sh.s.sel.clear();
        self.sh.s.sel.add(o);
        self.sh.s.hold();
        self.settle();
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn why(&self, id: &str) -> String {
        self.h.ui.cmds.reason(id).unwrap_or_default().to_string()
    }
    fn call(&mut self, tool: &str, a: serde_json::Value) {
        self.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        self.settle();
    }
    fn shows(&self, what: &str) -> bool {
        self.h.dump().contains(what)
    }
}
/// Looking around: offered in a 360 timeline only, seen in the viewer while it is on, taken back where it is seen; a drag in the picture turns it.
#[test]
fn looking_around() {
    let mut r = Rig::new();
    assert!(!r.why("viewer.look").is_empty(), "a flat timeline");
    r.call("timeline", json!({"op": "settings", "values": {"sphere": true}}));
    assert!(r.why("viewer.look").is_empty(), "{}", r.why("viewer.look"));
    let before = r.p();
    r.sh.s.playback().seek(f(220), false);
    r.settle();
    r.cmd("viewer.look");
    let look = |r: &Rig| r.sh.s.playback().view().look;
    let first = look(&r).expect("a view");
    assert!(r.h.ui.cmds.is_on("viewer.look"));
    let d = r.h.dump();
    assert!(d.lines().any(|l| l.contains("viewer") && l.split_whitespace().next().is_some_and(|p| p.ends_with("/look"))), "the plate of it\n{d}");
    // the picture of the viewer: what is under the pointer goes with it
    let pic = d.lines().filter_map(|l| l.split_whitespace().next()).find(|p| p.ends_with("viewer/program")).unwrap_or_else(|| panic!("no picture\n{d}")).to_string();
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("drag {pic} -100 40 8"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.settle();
    let after = look(&r).expect("a view");
    assert!(after[0] > first[0] + 1.0 && after[0] < 180.0 && after[1] > first[1] + 0.5 && after[2] == first[2], "{first:?} {after:?}");
    assert!(*r.p() == *before, "nothing of the project changes");
    r.cmd("viewer.look");
    assert!(look(&r).is_none() && !r.h.ui.cmds.is_on("viewer.look"));
}
/// The left or the right eye: of a timeline of both, one at a time, seen while it is on.
#[test]
fn an_eye_at_a_time() {
    let mut r = Rig::new();
    assert!(!r.why("viewer.leftEye").is_empty() && !r.why("viewer.rightEye").is_empty());
    r.call("timeline", json!({"op": "settings", "values": {"stereo": true}}));
    let eye = |r: &Rig| r.sh.s.playback().view().eye;
    r.cmd("viewer.rightEye");
    assert!(eye(&r) == 2 && r.h.ui.cmds.is_on("viewer.rightEye") && r.shows("rightEye"));
    r.cmd("viewer.leftEye");
    assert!(eye(&r) == 1 && r.h.ui.cmds.is_on("viewer.leftEye") && !r.h.ui.cmds.is_on("viewer.rightEye"));
    r.cmd("viewer.leftEye");
    assert!(eye(&r) == 0 && !r.shows("leftEye"));
}
/// The Inspector has what a picture is: 360, both eyes, depth; and of others none of it.
#[test]
fn the_inspector_has_what_there_is() {
    let mut r = Rig::new();
    for (i, want) in [(0, ""), (1, "sphere"), (2, "eyes"), (3, "cinematic")] {
        r.select(Obj::Clip(r.c[i]));
        for (group, param) in [("sphere", "look_yaw"), ("eyes", "convergence"), ("cinematic", "aperture")] {
            let d = r.h.dump();
            let has = d.lines().filter_map(|l| l.split_whitespace().next()).any(|p| p.contains("inspector") && p.contains(&format!("/{param}")));
            assert_eq!(has, group == want, "clip {i}: {group}\n{d}");
        }
    }
    // the depth of field is set like any parameter, in one step
    r.call("param_set", json!({"target": format!("clip:{}", r.c[3]), "values": {"aperture": 2.8, "point": [0.3, 0.4]}}));
    // of a 360 timeline every picture can be placed in it
    r.call("timeline", json!({"op": "settings", "values": {"sphere": true}}));
    r.select(Obj::Clip(r.c[0]));
    assert!(r.shows("look_yaw"));
    // and of the timeline what it is
    r.select(Obj::Timeline(r.seq));
    assert!(r.shows("/sphere") && r.shows("/stereo") && r.shows("/album"));
}
/// An album of the chosen photos, in one step; its export is offered there and nowhere else.
#[test]
fn an_album_of_what_is_chosen() {
    let mut r = Rig::new();
    assert!(!r.why("media.album").is_empty() && !r.why("photo.export").is_empty());
    r.select(Obj::Media(r.photo));
    assert!(r.why("media.album").is_empty(), "{}", r.why("media.album"));
    let before = r.p();
    r.cmd("media.album");
    let p = r.p();
    let q = p.sequences.values().find(|q| q.album).expect("an album");
    assert!(q.name == "Album 1" && q.video[0].clips.len() == 1 && q.video[0].clips[0].media == r.photo && p.active_sequence == q.id);
    assert!(r.why("photo.export").is_empty(), "{}", r.why("photo.export"));
    while *r.p() != *before && r.sh.s.app.engine.doc.undo() {}
    assert!(*r.p() == *before);
}
/// By recorded motion, and layers: offered where they can be, else it says why; a file that has no readings is told so.
#[test]
fn what_cannot_says_why() {
    let mut r = Rig::new();
    r.select(Obj::Clip(r.c[0]));
    assert!(r.why("clip.splitLayers").contains("layers"));
    // (the footage of this test is away)
    assert!(!r.why("clip.stabilizeRecorded").is_empty() && r.why("clip.stabilizeRecorded") == r.why("clip.stabilize"));
}
