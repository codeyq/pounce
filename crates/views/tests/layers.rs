//! aud-layers and aud-tools in the window: what a track's menu does with layers and folders, the buttons that arm, the held key of the focus, the menu "Process".
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct T {
    sh: Shell,
    hl: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
/// V1 (10); A1 to A3 (20 to 22), each with a clip of 4 s (30 to 32).
fn project() -> Project {
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    let dur = Time::SECOND * 4;
    let a = vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: 48000, layout: "mono".into(), duration: dur, ..Default::default() }];
    p.add_media(MediaItem { id: 7, name: "a.wav".into(), path: "/nowhere/a.wav".into(), info: MediaInfo { duration: dur, audio: a, ..Default::default() }, ..Default::default() });
    let t = |k: u64| Arc::new(Track { id: 20 + k, kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: 30 + k, media: 7, name: format!("s{k}"), dur, ..Default::default() })], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "S".into(), width: 1920, height: 1080, rate: R, video: vec![Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() })], audio: (0..3).map(t).collect(), ..Default::default() });
    p
}
impl T {
    fn new() -> T {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let e = Engine::with(Document::new(project()));
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, 1.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.frames(3);
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.project().active().unwrap().clone()
    }
    fn node(&self, path: &str) -> Rect {
        self.hl.tree().find(path).unwrap_or_else(|| panic!("{path} is not shown:\n{}", self.hl.dump())).rect
    }
    fn lane(&self, clip: Id) -> Rect {
        self.node(&format!("edit/timeline/tracks/clip.{clip}"))
    }
    fn head(&self, track: &str) -> String {
        format!("edit/timeline/{track}/header")
    }
}
#[test]
fn layers_and_folders_from_the_menu_of_a_track() {
    let mut t = T::new();
    let full = t.lane(31).h;
    assert!(full > 40.0, "{full}");
    let before = t.seq();
    // A2 becomes a layer of A1: a thin lane, until the layers are shown
    t.go(&format!("rclick {}\nclick sub.track.layers\nclick sub.track.layer_of\nclick tl.layer.of.20", t.head("A2")));
    assert_eq!(t.seq().track(21).unwrap().feed.layer_of, 20);
    assert!(t.lane(31).h < 26.0, "{:?}", t.lane(31));
    t.go(&format!("rclick {}\nclick sub.track.layers\nclick tl.layer.show", t.head("A1")));
    assert_eq!(t.lane(31).h, full);
    // it is heard instead of its track, by the listener only
    t.go(&format!("rclick {}\nclick sub.track.layers\nclick tl.layer.hear", t.head("A2")));
    let pl = t.sh.s.app.engine.sound.player().unwrap().clone();
    assert_eq!(pl.auditions(), [(20, 21)]);
    t.go(&format!("rclick {}\nclick sub.track.layers\nclick tl.layer.hear", t.head("A2")));
    assert!(pl.auditions().is_empty());
    // without marks nothing is promoted, and it says why
    t.go(&format!("rclick {}\nclick sub.track.layers\nclick tl.layer.promote", t.head("A2")));
    assert_eq!(t.seq().track(20).unwrap().clips.len(), 1);
    t.go("key escape\nkey escape");
    let id = t.seq().id;
    t.sh.s.app.engine.doc.edit("Marks", "", |p| { let s = p.seq_mut(id)?; (s.mark_in, s.mark_out) = (Some(Time::SECOND), Some(Time::SECOND * 2)); Ok(()) }).unwrap();
    t.frames(3);
    let marked = t.seq();
    t.go(&format!("rclick {}\nclick sub.track.layers\nclick tl.layer.promote", t.head("A2")));
    assert_eq!(t.seq().track(20).unwrap().clips.len(), 3);
    t.go("key cmd+z");
    assert_eq!(*t.seq(), *marked, "one step");
    t.go("key cmd+z");
    t.go(&format!("rclick {}\nclick sub.track.layers\nclick tl.layer.free", t.head("A2")));
    assert!(t.seq().track(21).unwrap().feed.layer_of == 0 && t.seq().track(21).unwrap().muted);
    t.go("key cmd+z\nkey cmd+z");
    assert_eq!(*t.seq(), *before);
    // folders
    t.go(&format!("rclick {}\nclick sub.track.folder\nclick tl.folder.new", t.head("A3")));
    let f = t.seq().folders[0].id;
    assert_eq!(t.seq().track(22).unwrap().folder, f);
    t.go(&format!("rclick {}\nclick sub.track.folder\nclick tl.folder.{f}", t.head("A2")));
    assert_eq!(t.seq().track(21).unwrap().folder, f);
    assert_eq!(t.lane(32).h, full);
    t.go(&format!("rclick {}\nclick sub.track.folder\nclick tl.folder.closed", t.head("A3")));
    assert!(t.lane(32).h < 26.0 && t.lane(31).h < 26.0 && t.lane(30).h == full);
    // open again (a command, as an agent does it): they are as high as before
    t.sh.s.app.call(&pn_commands::Ctx::none(), "track", serde_json::json!({"op": "folder", "folder": format!("folder:{f}"), "closed": false})).unwrap();
    t.frames(4);
    assert!(t.lane(32).h == full && t.lane(31).h == full);
    t.go(&format!("rclick {}\nclick sub.track.folder\nclick tl.folder.none", t.head("A2")));
    assert_eq!((t.lane(31).h, t.seq().folders.len()), (full, 1));
}
/// The button that arms, in the header and in the mixer, is one and the same state, and it is the one that a recording goes by.
#[test]
fn the_buttons_that_arm_are_those_that_record() {
    let mut t = T::new();
    t.go("click edit/timeline/A1/arm");
    t.go("click edit/timeline/A3/arm");
    let armed = t.sh.s.app.engine.voice.armed();
    assert_eq!(armed.iter().map(|x| (x.track, x.input)).collect::<Vec<_>>(), [(20, 1), (22, 2)]);
    t.go("click edit/timeline/A1/arm");
    assert_eq!(t.sh.s.app.engine.voice.armed().iter().map(|x| (x.track, x.input)).collect::<Vec<_>>(), [(22, 0)]);
    // one alone gets the input as it is; armed by a command it is lit here too
    let a = serde_json::json!({"op": "arm", "tracks": ["A2"]});
    t.sh.s.app.call(&pn_commands::Ctx::none(), "audio_record", a).unwrap();
    t.frames(3);
    assert_eq!(t.sh.s.audio.voice.armed.iter().map(|x| x.track).collect::<Vec<_>>(), [21]);
}
/// Held: on tracks of sound the upper half chooses a range, the lower half moves clips.
#[test]
fn the_focus_parts_a_lane_in_two() {
    let mut t = T::new();
    let r = t.lane(30);
    let before = t.seq();
    t.go("keydown 0");
    let y = r.y + r.h * 0.3;
    t.go(&format!("down {} {y}\nmouse {} {y}\nmouse {} {y}\nup {} {y}", r.x + 60.0, r.x + 90.0, r.x + 160.0, r.x + 160.0));
    let g = t.sh.s.tl.range.clone().expect("a range");
    assert!(g.to > g.from && g.tracks == [20], "{g:?}");
    assert_eq!(*t.seq(), *before);
    let y = r.y + r.h * 0.75;
    t.go(&format!("down {} {y}\nmouse {} {y}\nmouse {} {y}\nup {} {y}", r.x + 60.0, r.x + 90.0, r.x + 160.0, r.x + 160.0));
    t.go("keyup 0");
    assert!(t.sh.s.tl.range.is_none());
    assert!(t.seq().clip(30).unwrap().start > Time::ZERO, "the lower half moves the clip");
}
/// Warp markers of a clip: set at the playhead from the menu Process of its sound, seen on it, and moved by hand; one step each.
#[test]
fn warp_markers_by_hand() {
    let mut t = T::new();
    t.sh.s.place_playhead(Time::SECOND, false);
    t.sh.s.click(pn_views::Obj::Clip(30), None);
    t.frames(6);
    let button = t.hl.tree().nodes.iter().find(|n| n.path.contains("inspector") && n.path.ends_with("/process")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", t.hl.dump()));
    t.go(&format!("click {button}\nclick sub.warp\nclick warp_add"));
    let of = |t: &T| pn_model::edit::warp::markers(t.seq().clip(30).unwrap());
    assert_eq!(of(&t), [(Time::SECOND, Time::SECOND)]);
    let before = t.seq();
    let n = t.hl.tree().nodes.iter().find(|n| n.path.contains("timeline/tracks") && n.path.contains("warp.")).map(|n| (n.path.clone(), n.rect)).unwrap_or_else(|| panic!("{}", t.hl.dump()));
    assert!((n.1.cx() - (t.lane(30).x + t.lane(30).w / 4.0)).abs() < 1.5, "{n:?} {:?}", t.lane(30));
    // a quarter of a second further (nothing to snap to near by)
    let per = t.lane(30).w / 4.0;
    t.go(&format!("drag {} {} 0 8", n.0, per * 0.4));
    let m = of(&t);
    assert!(m.len() == 1 && (m[0].0.secs() - 1.4).abs() < 0.05 && m[0].1 == Time::SECOND, "{m:?}");
    t.go("key cmd+z");
    assert_eq!(*t.seq(), *before, "one step");
    t.go("key cmd+z");
    assert!(of(&t).is_empty());
}
