//! b-replay5: what is dragged on the tracks in the person's own window, where not all of them are in sight (ui-spec G-39); effects one after the other (G-05). See 
use pn_base::{Rect, Time, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::*;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    _home: pn_base::Home,
}
impl Rig {
    /// Six tracks: five shots of three seconds on V1, two over them, words over two seconds of A1 to A4.
    fn new((w, high): (f32, f32)) -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let mut h = Headless::new(w, high, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, app, _home };
        r.person("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360], "discard": true}));
        r.person("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360], "video_tracks": 2, "audio_tracks": 4}));
        for i in 0..5 {
            r.person("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "3"}, "mode": "overwrite", "at": 3 * i, "track": "V1"}));
        }
        for at in [3.6, 9.6] {
            r.person("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1.8"}, "mode": "overwrite", "at": at, "track": "V2"}));
        }
        r.sh.s.page = Page::Edit;
        (0..4).for_each(|_| r.settle());
        r
    }
    fn person(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn id(&self, track: usize, i: usize) -> pn_base::Id {
        self.app.project().active().unwrap().video[track].clips[i].id
    }
    fn on(&self, id: pn_base::Id) -> String {
        let q = self.app.project().active().unwrap().clone();
        q.find(id).map(|f| q.track_label(f.0.id)).unwrap_or_default()
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}")
        }
    }
    #[track_caller]
    fn at(&self, id: pn_base::Id) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.addr == format!("clip:{id}") && n.path.contains("/timeline/tracks/")).map(|n| n.rect).expect("it is on the timeline")
    }
    fn ruler(&self) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("/timeline/ruler")).map(|n| n.rect).unwrap()
    }
    /// A hand goes through these places, with so many frames between each two of them, and rests at the last one.
    fn drag(&mut self, way: &[Vec2], frames: usize, rest: usize) {
        let a = way[0];
        self.run(&format!("mouse {x} {y}\nwait 0.1\ndown {x} {y}", x = a.x, y = a.y));
        for w in way.windows(2) {
            for i in 1..=frames {
                let p = w[0] + (w[1] - w[0]) * (i as f32 / frames as f32);
                self.run(&format!("mouse {} {}", p.x, p.y))
            }
        }
        (0..rest).for_each(|_| self.step());
        let b = way[way.len() - 1];
        self.run(&format!("up {} {}\nwait 0.2", b.x, b.y))
    }
}
const WINDOWS: [(f32, f32); 4] = [(1280.0, 800.0), (1440.0, 900.0), (1512.0, 945.0), (1920.0, 1200.0)];

/// A shot that is dragged along its track stays on it, wherever it was taken hold of, quickly or slowly, by a hand that goes up and down a little on the way and rests before it lets go.
#[test]
fn a_shot_that_is_dragged_along_its_track_stays_on_it() {
    let mut bad = vec![];
    for size in WINDOWS {
        for part in [0.1, 0.5, 0.95] {
            for (frames, rest) in [(4, 0), (40, 60)] {
                // (over the edge by a little; towards it by more, and still on the track)
                for off in [0.0, -9.0, 9.0, -18.0] {
                    if off == -18.0 && part != 0.5 {
                        continue;
                    }
                    let mut r = Rig::new(size);
                    let id = r.id(0, 4);
                    let c = r.at(id);
                    let p = vec2(c.x + c.w * 0.4, c.y + c.h * part);
                    let way: Vec<Vec2> = [(0.0, 0.0), (40.0, off), (80.0, 0.0), (120.0, off)].iter().map(|(x, y)| p + vec2(*x, if (c.y..c.b()).contains(&(p.y + y)) || *y < 0.0 { *y } else { 0.0 })).collect();
                    // (over the ruler, where the tracks above are out of sight: that is no track)
                    let above = r.ruler().b();
                    let own = way.iter().all(|q| (c.y..c.b()).contains(&q.y) || q.y < above && c.y <= above + 1.0);
                    if !own {
                        continue;
                    }
                    r.drag(&way, frames, rest);
                    let q = r.app.project().active().unwrap().clone();
                    if (r.on(id).as_str(), q.video.len(), r.sh.s.tl.scroll_video) != ("V1", 2, 0.0) {
                        bad.push(format!("{size:?}, taken at {part} of its height, {frames} frames, {off}: {} of {}, scrolled {}", r.on(id), q.video.len(), r.sh.s.tl.scroll_video))
                    }
                    assert!(q.clip(id).unwrap().start > Time::from_secs(12.5), "it was moved");
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// A hand that shoots over the edge for a moment, and comes back, has not meant it.
#[test]
fn a_moment_over_the_edge_is_nothing() {
    let mut r = Rig::new((1440.0, 900.0));
    let id = r.id(0, 4);
    let (c, above) = (r.at(id), r.ruler());
    let p = vec2(c.x + c.w * 0.4, c.y + 8.0);
    r.drag(&[p, vec2(p.x + 60.0, above.b() - 14.0), p + vec2(120.0, 0.0)], 4, 30);
    assert_eq!((r.on(id).as_str(), r.sh.s.tl.scroll_video), ("V1", 0.0));
}
/// Whoever goes to the edge on purpose, and stays there, gets to the tracks that are out of sight.
#[test]
fn the_tracks_above_are_reached_on_purpose() {
    let mut r = Rig::new((1440.0, 900.0));
    let id = r.id(0, 4);
    let (c, above) = (r.at(id), r.ruler());
    assert!(c.y < above.b() + 20.0, "V2 is out of sight: {c:?} {above:?}");
    let p = vec2(c.x + c.w * 0.4, c.cy());
    r.drag(&[p, vec2(p.x + 4.0, above.b() - 6.0)], 20, 60);
    assert_ne!(r.on(id), "V1", "{}", r.sh.s.tl.scroll_video);
}
/// An edge that lies near the side of the view is dragged away from there: the view stays.
#[test]
fn an_edge_at_the_side_of_the_view_does_not_run_away() {
    let mut r = Rig::new((1440.0, 900.0));
    let id = r.id(0, 2);
    let w = r.ruler();
    // (the third shot begins ten points behind the left side)
    r.sh.s.tl.scale = 200.0;
    r.sh.s.tl.origin = Time::from_secs(6.0 - 10.0 / 200.0);
    (0..3).for_each(|_| r.settle());
    let origin = r.sh.s.tl.origin;
    let c = r.at(id);
    assert!((c.x - w.x - 10.0).abs() < 2.0, "{c:?} {w:?}");
    // (just inside of its edge, below its name; then to the right, and back by as much)
    let p = vec2(c.x + 8.0, c.y + c.h * 0.7);
    r.drag(&[p, p + vec2(60.0, 0.0)], 40, 30);
    assert_eq!(r.sh.s.tl.origin, origin);
    let s = r.app.project().active().unwrap().clip(id).unwrap().start.secs();
    assert!((s - 6.3).abs() < 0.09, "{s}");
}
/// Something of the browser on its way to the track: what is above it is passed, and scrolls nothing.
#[test]
fn what_comes_from_the_browser_scrolls_nothing_on_its_way() {
    let mut r = Rig::new((1440.0, 900.0));
    let tab = r.h.tree().nodes.iter().find(|n| n.path.ends_with("browser/tabs/generators")).map(|n| n.visible.center());
    let tab = tab.unwrap_or_else(|| panic!("no tab"));
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}\nwait 0.3", x = tab.x, y = tab.y));
    (0..4).for_each(|_| r.settle());
    let from = r.h.tree().nodes.iter().find(|n| n.addr.starts_with("generator:") && n.visible.h > 10.0).map(|n| vec2(n.visible.x + 60.0, n.visible.cy())).expect("a generator");
    let c = r.at(r.id(0, 4));
    let to = vec2(c.x + c.w * 0.5, c.y + c.h * 0.1);
    r.drag(&[from, vec2(from.x + 20.0, from.y + 20.0), to, to + vec2(10.0, 0.0)], 50, 60);
    assert_eq!(r.sh.s.tl.scroll_video, 0.0);
    let q = r.app.project().active().unwrap().clone();
    assert_eq!((q.video.len(), q.video[0].clips.len() > 5), (2, true), "it went into V1");
}
/// An effect that is undone, or removed: the next one is for the same clip, and no key takes the clip away.
#[test]
fn effects_one_after_the_other() {
    let mut r = Rig::new((1440.0, 900.0));
    let (below, above) = (r.id(0, 1), r.id(1, 0));
    let c = r.at(below);
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}\nwait 0.4", x = c.x + c.w * 0.5, y = c.y + 6.0));
    assert!(r.sh.s.sel.iter().eq([&Obj::Clip(below)]));
    let open = |r: &mut Rig, key: &str| {
        pn_views::host::select(&mut r.sh.s, vec![Obj::Preset(key.into())]);
        r.settle();
        let Rig { sh, h, .. } = r;
        let mut once = Some(());
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            if once.take().is_some() {
                pn_views::browser::apply::open(&mut sh.s, ui, &Obj::Preset(key.into()))
            }
            sh.ui(ui)
        });
        r.settle()
    };
    let fx = |r: &Rig, i: pn_base::Id| r.app.project().active().unwrap().clip(i).unwrap().fx.iter().map(|f| f.kind.clone()).collect::<Vec<_>>();
    open(&mut r, "fx:gaussian_blur");
    assert_eq!((fx(&r, below), fx(&r, above)), (vec!["gaussian_blur".to_string()], vec![]));
    r.h.event(Event::Command("edit.undo".into()));
    (0..3).for_each(|_| r.settle());
    assert_eq!(fx(&r, below), Vec::<String>::new());
    open(&mut r, "fx:vignette");
    assert_eq!((fx(&r, below), fx(&r, above)), (vec!["vignette".to_string()], vec![]), "after it was undone");
    // (a key takes it away again: its clip is what is looked at, and nobody has chosen that, so that the key takes no more)
    for _ in 0..2 {
        r.h.event(Event::Command("object.remove".into()));
        (0..3).for_each(|_| r.settle());
    }
    assert!(r.app.project().active().unwrap().clip(below).is_some(), "the clip is there");
    assert_eq!(fx(&r, below), Vec::<String>::new());
    assert!(r.sh.s.sel.iter().eq([&Obj::Clip(below)]), "{:?}", r.sh.s.sel.to_vec());
    open(&mut r, "fx:sharpen");
    assert_eq!((fx(&r, below).len(), fx(&r, above)), (1, vec![]), "after it was removed");
    // (Esc goes up to the clip)
    r.h.event(Event::Command("selection.up".into()));
    (0..3).for_each(|_| r.settle());
    assert!(r.sh.s.sel.iter().eq([&Obj::Clip(below)]), "{:?}", r.sh.s.sel.to_vec());
}
