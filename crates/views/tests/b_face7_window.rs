//! b-face7 in the window: the style of a whole subtitle track in its inspector, and placing only the picture or only the sound of a recording.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    /// Ten seconds of a grey plane on V1; a recording of four seconds with its sound (7), a sound (8) and a picture without sound (9) in the pool.
    fn new(l: Lang) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(l));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
        let d = Time::SECOND * 4;
        let v = VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate: R, frames: 100, duration: d, par: 1.0, ..Default::default() };
        let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() };
        for (id, name, video, audio) in [(7, "Both", true, true), (8, "Heard", false, true), (9, "Seen", true, false)] {
            let info = MediaInfo { duration: d, video: video.then(|| v.clone()).into_iter().collect(), audio: audio.then(|| a.clone()).into_iter().collect(), ..Default::default() };
            p.add_media(MediaItem { id, name: name.into(), path: format!("/no/such/disk/{name}.mov"), info, offline: true, ..Default::default() });
        }
        let c = Clip { id: 11, kind: ClipKind::Generator, generator: "solid".into(), name: "Plane".into(), dur: Time::SECOND * 10, ..Default::default() };
        let track = |id, kind, clips: Vec<Clip>| Arc::new(Track { id, kind, target: true, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
        let q = Sequence { id: 900, name: "EP01".into(), width: 1920, height: 1080, rate: R, video: vec![track(1, TrackKind::Video, vec![c])], audio: vec![track(2, TrackKind::Audio, vec![])], ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut h = Headless::new(1800.0, 1300.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(App::new(e)), h, _home };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..6 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn person(&mut self, tool: &str, a: Value) -> Value {
        let x = self.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.settle();
        x
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.project().active().unwrap().clone()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
    fn choose(&mut self, o: Obj) {
        self.sh.s.sel.set(vec![o.clone()]);
        self.sh.s.sel.lead = Some(o);
        self.sh.s.sub.clear();
        self.sh.s.hold();
        self.settle();
    }
    /// The row of a parameter.
    #[track_caller]
    fn row(&self, addr: &str) -> String {
        let n = self.h.tree().nodes.iter().find(|n| n.role == Role::Group && n.reset && n.addr == addr);
        n.unwrap_or_else(|| panic!("no row {addr}\n{}", self.h.dump())).path.clone()
    }
    /// What the number of a row says.
    #[track_caller]
    fn says(&self, addr: &str) -> String {
        let p = format!("{}/value", self.row(addr));
        self.h.tree().find(&p).unwrap_or_else(|| panic!("{p}")).value.clone()
    }
    fn captions(&mut self) -> (Id, Vec<Id>) {
        for (at, t) in [(0.0, "one"), (2.0, "two")] {
            self.person("subtitle", json!({"op": "add", "text": t, "at": at, "dur": 1.5}));
        }
        let t = self.seq().subs[0].clone();
        (t.id, t.clips.iter().map(|c| c.id).collect())
    }
    /// What subtitles are drawn with.
    fn drawn(&self, id: &str) -> Vec<f32> {
        let q = self.seq();
        q.subs[0].clips.iter().map(|c| pn_render::titles::params(&q, c).value(schemas::title(), id, Time::ZERO)[0]).collect()
    }
}
/// (1) The track is chosen: its inspector has what a title has, with the numbers that are seen. One of them typed changes all subtitles, in one step, and the next subtitle comes with it.
#[test]
fn the_style_of_a_track_is_in_its_inspector() {
    for l in [Lang::Zh, Lang::En] {
        let mut r = Rig::new(l);
        let (t, _) = r.captions();
        r.choose(Obj::Track(t));
        assert!(r.says("track:S1.size").starts_with("46"), "{}", r.says("track:S1.size"));
        // what they say is each one's own; keyframes are none of a track
        assert!(!r.h.tree().nodes.iter().any(|n| n.role == Role::Group && n.reset && n.addr == "track:S1.text"));
        let row = r.row("track:S1.size");
        assert!(r.h.tree().find(&format!("{row}/key")).is_none());
        let n = r.steps();
        r.run(&format!("dblclick {row}/value\nkey cmd+a\ntype 64\nkey enter"));
        assert_eq!((r.drawn("size"), r.steps()), (vec![64.0, 64.0], n + 1));
        // by hand, behind the two
        r.choose(Obj::Clip(11));
        r.sh.s.place_playhead(Time::SECOND * 5, false);
        r.settle();
        r.run("command subtitle.add\nwait 0.2\nkey escape");
        assert_eq!(r.drawn("size"), vec![64.0; 3], "a new one");
        r.run("key cmd+z\nkey cmd+z");
        assert_eq!(r.drawn("size"), vec![46.0, 46.0]);
    }
}
/// (1) What is dragged is seen while it is dragged, and is one step; what is reset goes back to what subtitles look like, not to what a title does; so does R of the whole track.
#[test]
fn a_style_is_dragged_and_taken_back() {
    let mut r = Rig::new(Lang::En);
    let (t, _) = r.captions();
    r.choose(Obj::Track(t));
    let (n, row) = (r.steps(), r.row("track:S1.size"));
    r.run(&format!("drag {row}/value 40 0 6"));
    let now = r.drawn("size");
    assert!(now[0] > 47.0 && now[0] == now[1] && r.steps() == n + 1, "{now:?}");
    r.run("command object.reset");
    assert_eq!((r.drawn("size"), r.seq().subs[0].style.is_empty()), (vec![46.0, 46.0], true));
    // the value that is the default of a title is a value here
    r.run(&format!("dblclick {row}/value\nkey cmd+a\ntype 72\nkey enter"));
    assert_eq!(r.drawn("size"), vec![72.0, 72.0]);
    assert!(r.says("track:S1.size").starts_with("72"));
    r.choose(Obj::Track(t));
    r.run("command object.reset");
    assert_eq!(r.drawn("size"), vec![46.0, 46.0], "R of the track");
    r.run("key cmd+z");
    assert_eq!(r.drawn("size"), vec![72.0, 72.0], "in one step");
}
/// (1) One subtitle shows what it has of its track, and that is no change of its own; what it is given itself stays when the track changes, and reset it is as the track says.
#[test]
fn a_subtitle_shows_what_its_track_gives_it() {
    let mut r = Rig::new(Lang::En);
    let (t, c) = r.captions();
    r.person("param_set", json!({"target": format!("track:{t}"), "values": {"size": 60, "stroke_width": 4}}));
    r.choose(Obj::Clip(c[0]));
    let of = format!("title:{}", c[0]);
    let size = format!("{of}.size");
    assert!(r.says(&size).starts_with("60"), "{}", r.says(&size));
    let row = r.row(&size);
    r.run(&format!("dblclick {row}/value\nkey cmd+a\ntype 72\nkey enter"));
    assert_eq!(r.drawn("size"), vec![72.0, 60.0]);
    r.person("param_set", json!({"target": format!("track:{t}"), "values": {"size": 50}}));
    assert_eq!(r.drawn("size"), vec![72.0, 50.0]);
    r.run("command object.reset");
    assert_eq!(r.drawn("size"), vec![50.0, 50.0]);
    assert!(r.says(&size).starts_with("50"));
}
/// (2) The picture alone, the sound alone, in each of the four ways, by its key; one step; nothing else changes, and the next one can be placed at once.
#[test]
fn only_the_picture_or_only_the_sound() {
    for (key, picture, at) in [
        ("ctrl+,", true, 5.0), ("ctrl+.", true, 5.0), ("ctrl+shift+,", true, 10.0), ("ctrl+shift+.", true, 5.0),
        ("ctrl+alt+,", false, 5.0), ("ctrl+alt+.", false, 5.0), ("ctrl+alt+shift+,", false, 0.0), ("ctrl+alt+shift+.", false, 5.0),
    ] {
        let mut r = Rig::new(Lang::En);
        r.sh.s.place_playhead(Time::SECOND * 5, false);
        r.choose(Obj::Media(7));
        let (n, was) = (r.steps(), r.seq());
        r.run(&format!("key {key}"));
        let q = r.seq();
        let new: Vec<(TrackKind, f64, f64)> = q.tracks().flat_map(|t| t.clips.iter().map(move |c| (t.kind, c))).filter(|x| x.1.media == 7).map(|(k, c)| (k, c.start.secs(), c.dur.secs())).collect();
        assert_eq!(new, [(if picture { TrackKind::Video } else { TrackKind::Audio }, at, 4.0)], "{key}");
        assert_eq!((r.steps(), r.sh.s.sel.iter().next()), (n + 1, Some(&Obj::Media(7))), "{key}");
        if !picture && key != "ctrl+alt+," {
            assert_eq!(q.video[0].clips, was.video[0].clips, "{key}: the picture stays as it is");
        }
        r.run("key cmd+z");
        assert_eq!(r.seq().tracks().flat_map(|t| &t.clips).count(), 1, "{key}");
    }
}
/// (2) In the menu of a recording, under Place; what has no sound, or no picture, says so and is not offered.
#[test]
fn the_menu_of_a_recording_has_them() {
    let mut r = Rig::new(Lang::Zh);
    let of = |r: &mut Rig, id: Id| {
        r.choose(Obj::Media(id));
        let v = pn_views::kinds::describe(&r.h.ui, &r.sh.s, &Obj::Media(id));
        v["commands"].as_array().unwrap().iter().filter(|c| c["id"].as_str().unwrap().starts_with("place.")).map(|c| c["id"].as_str().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(of(&mut r, 7).len(), 12);
    let why = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).map(str::to_string);
    assert_eq!((why(&r, "place.insertPicture"), why(&r, "place.appendSound")), (None, None));
    assert_eq!(of(&mut r, 8), ["place.insert", "place.overwrite", "place.append", "place.onTop"]);
    assert_eq!((why(&r, "place.insertPicture").as_deref(), why(&r, "place.insertSound")), (Some("源素材没有画面"), None));
    assert_eq!(of(&mut r, 9).len(), 4);
    assert_eq!((why(&r, "place.insertPicture"), why(&r, "place.insertSound").as_deref()), (None, Some("源素材没有声音")));
}
/// (2) Dragged from the pool with ⇧N held: onto a track of pictures its picture, onto one of sound its sound, and the plate says so; without it both.
#[test]
fn one_half_is_dragged_in() {
    for (hold, track, want) in [(true, "V1", vec![TrackKind::Video]), (true, "A1", vec![TrackKind::Audio]), (false, "V1", vec![TrackKind::Video, TrackKind::Audio]), (false, "A1", vec![TrackKind::Video, TrackKind::Audio])] {
        let mut r = Rig::new(Lang::En);
        let find = |r: &Rig, f: &dyn Fn(&pn_ui::prelude::Node) -> bool| r.h.tree().nodes.iter().find(|n| f(n) && n.visible.h > 4.0).map(|n| n.visible).unwrap_or_else(|| panic!("{}", r.h.dump()));
        let card = find(&r, &|n| n.role == Role::GridItem && n.path.ends_with("/Both"));
        let clip = find(&r, &|n| n.addr == "clip:11");
        let head = r.h.tree().find(&format!("edit/timeline/{track}/header")).unwrap().rect;
        let (a, b) = (card.center(), vec2(clip.x + clip.w * 0.3, head.y + head.h * 0.7));
        r.run(&format!("mouse {} {}\ndown {} {}\nmouse {} {}\nmouse {} {}\nwait 0.1", a.x, a.y, a.x, a.y, a.x + 12.0, a.y + 12.0, b.x, b.y));
        if hold {
            r.run("keydown shift+n\nwait 0.4");
        }
        r.run(&format!("mouse {} {}\nwait 0.1", b.x + 2.0, b.y));
        let said = r.h.dump();
        r.run(&format!("up {} {}", b.x + 2.0, b.y));
        if hold {
            r.run("keyup shift+n");
        }
        let q = r.seq();
        let new: Vec<TrackKind> = q.tracks().flat_map(|t| t.clips.iter().map(move |c| (t.kind, c.media))).filter(|x| x.1 == 7).map(|x| x.0).collect();
        assert_eq!(new, want, "{track} {hold}\n{said}");
        assert!(r.sh.s.toggles.linked, "held, it is no switch");
        r.run("key cmd+z");
        assert!(r.seq().tracks().flat_map(|t| &t.clips).all(|c| c.media != 7));
    }
}
