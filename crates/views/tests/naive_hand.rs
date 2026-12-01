//! The naive hand: every place of a panel that shows or edits the selection is pressed and pulled, and the selection stays (G-17, I-10).
//! Only the empty places of the timeline, of the viewer's surround, of the Media grid and of the node graph clear what is selected there.
use pn_base::{FrameRate, Id, Time, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Node as UiNode, Rect, Role, Ui};
use pn_views::session::Page;
use pn_views::shell::Shell;
use pn_views::Obj;
use serde_json::json;
use std::sync::Arc;

fn project() -> Project {
    let mut p = Project { next_id: 5000, ..Default::default() };
    let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), ..Default::default() };
    m.info.video.push(VideoStream { codec: "hevc".into(), width: 3840, height: 2160, bit_depth: 10, chroma: 420, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    m.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
    m.info.duration = Time::SECOND * 40;
    p.add_media(m);
    let clip = |id: Id, at: i64| Clip { id, kind: ClipKind::Media, media: 7, name: format!("C{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * 4, ..Default::default() };
    let mut a = clip(11, 1);
    a.link = 5;
    let mut n1 = Node { id: 401, kind: NodeType::Corrector, inputs: vec![0], ..Default::default() };
    n1.windows = vec![Window { id: 450, ..Default::default() }, Window { id: 451, ..Default::default() }];
    let n2 = Node { id: 402, kind: NodeType::Corrector, inputs: vec![401], ..Default::default() };
    a.grade = Some(Arc::new(Grade { nodes: vec![n1, n2], ..Default::default() }));
    let mut s = clip(21, 1);
    s.link = 5;
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let mut title = clip(13, 14);
    (title.kind, title.media) = (ClipKind::Title, 0);
    let mut music = (*track(4, TrackKind::Audio, vec![clip(22, 6)])).clone();
    let au = schemas::track_audio();
    for id in ["comp_on", "gate_on", "limit_on", "eq_on"] {
        if au.find(id).is_some() {
            music.audio.set_json(au, id, &json!(true), None).unwrap();
        }
    }
    let q = Sequence {
        id: 900,
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(1, TrackKind::Video, vec![a, clip(12, 5), clip(14, 9)]), track(2, TrackKind::Video, vec![title])],
        audio: vec![track(3, TrackKind::Audio, vec![s]), Arc::new(music)],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    p
}
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new(page: Page) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let sh = Shell::new(App::new(Engine::with(Document::new(project()))));
        sh.s.app.engine.looks.library_now(&sh.s.app.engine.doc.snapshot());
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.sh.s.page = page;
        r.sh.s.begin_frame();
        r.sh.s.place_playhead(Time::SECOND * 3, false);
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump().lines().take(80).collect::<Vec<_>>().join("\n")));
        self.step();
    }
    fn press(&mut self, x: f32, y: f32) {
        self.run(&format!("mouse {} {}\nmouse {x} {y}\ndown {x} {y}\nup {x} {y}", x - 4.0, y + 4.0));
    }
    fn pull(&mut self, x: f32, y: f32) {
        self.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {}\nmouse {} {}\nup {} {}", x + 5.0, y - 5.0, x + 16.0, y - 16.0, x + 16.0, y - 16.0));
    }
    /// The state in which every press begins.
    fn choose(&mut self, sel: &Obj, sub: &Option<Obj>) {
        self.h.ui.close_popups();
        self.sh.s.sel.set([sel.clone()]);
        self.sh.s.sel.lead = Some(sel.clone());
        self.sh.s.held = true;
        match sub {
            Some(o) => self.sh.s.set_sub(o.clone()),
            None => self.sh.s.sub.clear(),
        }
        self.step();
        self.step();
    }
    fn panel(&self, name: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Panel && n.path.ends_with(&format!("/{name}/panel"))).unwrap_or_else(|| panic!("no panel {name}\n{}", self.h.dump())).rect
    }
    #[track_caller]
    fn node(&self, what: &str, f: impl Fn(&UiNode) -> bool) -> UiNode {
        self.h.tree().nodes.iter().find(|n| f(n)).unwrap_or_else(|| panic!("no {what}\n{}", self.h.dump())).clone()
    }
    fn drawn(&self, x: f32, y: f32) -> bool {
        self.h.tree().nodes.iter().any(|n| n.visible.contains(vec2(x, y)) && matches!(n.role, Role::Canvas | Role::Curve))
    }
    /// A dead place of a panel, from its bottom right corner on.
    fn corner(&self, name: &str) -> (f32, f32) {
        let p = self.panel(name);
        for i in 0..20 {
            for k in 0..20 {
                let (x, y) = (p.r() - 24.0 - k as f32 * 17.0, p.b() - 24.0 - i as f32 * 17.0);
                if x > p.x && y > p.y + 40.0 && self.dead(x, y) {
                    return (x, y);
                }
            }
        }
        panic!("{name} has no empty place")
    }
    /// Nothing that can be used is drawn here: no button, row, value, text to follow.
    fn dead(&self, x: f32, y: f32) -> bool {
        let p = vec2(x, y);
        self.h.tree().nodes.iter().filter(|n| n.visible.contains(p) || n.hit.contains(p)).all(|n| match n.role {
            Role::Window | Role::Panel | Role::Text | Role::Meter | Role::Progress | Role::Canvas | Role::Curve | Role::Image | Role::Badge => true,
            Role::List | Role::Tree | Role::Table | Role::Grid | Role::Scroll => true,
            // rows of parameters are groups with an address: their labels and fields are objects
            Role::Group => n.addr.is_empty() || n.path.ends_with("/row") || n.path.ends_with("/strip"),
            _ => false,
        })
    }
}
/// `drawn`: the place is on a curve or canvas, where a line may be pulled.
fn kept_on(r: &Rig, sel: &Obj, sub: &Option<Obj>, drawn: bool) -> Result<(), String> {
    let s = &r.sh.s;
    if s.sel.to_vec() != [sel.clone()] {
        return Err(format!("selected {:?} instead of {sel:?}", s.sel.to_vec()));
    }
    let now = s.sub.to_vec();
    if sub.is_some() && if drawn { now.is_empty() } else { now.first() != sub.as_ref() } {
        return Err(format!("{now:?} instead of {sub:?}"));
    }
    Ok(())
}
fn kept(r: &Rig, sel: &Obj, sub: &Option<Obj>) -> Result<(), String> {
    kept_on(r, sel, sub, false)
}
/// Every dead place of these panels, pressed and pulled. In a collection a band may catch an item, and a card without a name of its own may be
/// what was pressed: there something stays selected.
fn hand(r: &mut Rig, sel: Obj, sub: Option<Obj>, panels: &[&str]) {
    r.choose(&sel, &sub);
    let mut bad: Vec<String> = vec![];
    let mut n = 0;
    for name in panels {
        let area = r.panel(name);
        let mut y = area.y + 9.0;
        while y < area.b() {
            let mut x = area.x + 7.0;
            while x < area.r() {
                if r.dead(x, y) {
                    let drawn = r.drawn(x, y);
                    for pull in [false, true] {
                        n += 1;
                        let steps = r.sh.s.app.engine.doc.history().len();
                        if pull { r.pull(x, y) } else { r.press(x, y) }
                        let collection = matches!(*name, "shots" | "mixer" | "queue");
                        let e = kept_on(r, &sel, &sub, drawn);
                        if let Err(e) = if collection && !r.sh.s.sel.is_empty() { Ok(()) } else { e } {
                            bad.push(format!("{name} {x},{y} {}: {e}", if pull { "pulled" } else { "pressed" }));
                        }
                        while r.sh.s.app.engine.doc.history().len() > steps && r.sh.s.app.engine.doc.undo() {}
                        r.choose(&sel, &sub);
                    }
                }
                x += 47.0;
            }
            y += 31.0;
        }
    }
    assert!(n > 20, "{panels:?}: only {n} dead places");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
}

// ------------------------------------------------------------------ the runs of the review
/// [in/h1] [in/h4] [in/h6]: the header under the name, the gap between two groups, the space under the last row.
#[test]
fn the_inspector_keeps_its_target() {
    let mut r = Rig::new(Page::Edit);
    // not under the playhead: the panel would change to another clip
    let (o, none) = (Obj::Clip(12), None);
    r.choose(&o, &none);
    let panel = r.panel("inspector");
    let name = r.node("target", |n| n.path.ends_with("header/target")).rect;
    r.press(panel.x + panel.w * 0.55, name.b() + 12.0);
    kept(&r, &o, &none).unwrap();
    let heads: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Group && n.path.contains("inspector/body/scroll/clip∕") && n.rect.h == 26.0 && n.visible.h > 20.0).map(|n| n.rect).collect();
    assert!(heads.len() > 1, "{}", r.h.dump());
    for h in &heads[1..] {
        r.press(panel.x + panel.w * 0.5, h.y - 3.0);
        kept(&r, &o, &none).unwrap();
    }
    r.run("click inspector/tabs/metadata");
    let last = r.h.tree().nodes.iter().filter(|n| n.path.contains("inspector/body/") && n.visible.h > 0.0 && n.role != Role::Panel).map(|n| n.visible.b()).fold(0.0, f32::max);
    if last + 20.0 < panel.b() {
        r.press(panel.x + panel.w * 0.5, last + 14.0);
        kept(&r, &o, &none).unwrap();
    }
    // a parameter in it is not lost either
    let sub = Some(Obj::Param("clip:12.opacity".into()));
    r.run("click inspector/tabs/all");
    r.choose(&o, &sub);
    r.press(panel.x + panel.w * 0.5, heads[1].y - 3.0);
    kept(&r, &o, &sub).unwrap();
}
/// [ln/c1] [ln/c2]: the graph of the compressor beside its handles; [ln/e1]: the equaliser beside a band.
#[test]
fn graphs_of_a_track_keep_the_track() {
    let mut r = Rig::new(Page::Audio);
    let (o, none) = (Obj::Track(4), None);
    r.choose(&o, &none);
    let list = r.node("scroll", |n| n.path.ends_with("inspector/body/scroll")).path;
    for _ in 0..14 {
        let g = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/transfer") && n.visible.h >= n.rect.h - 1.0 && n.rect.h > 40.0).map(|n| n.rect);
        if let Some(g) = g {
            for (u, v) in [(0.3, 0.3), (0.2, 0.75), (0.55, 0.2)] {
                let (x, y) = (g.x + g.w * u, g.y + g.h * v);
                if r.dead(x, y) {
                    r.press(x, y);
                    kept(&r, &o, &none).unwrap();
                    r.pull(x, y);
                    kept(&r, &o, &none).unwrap();
                }
            }
        }
        r.run(&format!("scroll {list} 0 -160"));
    }
    r.run("click mixer/scroll/strip.A2/eq\nwait 0.8");
    r.settle();
    let band = r.node("band", |n| n.path.contains("band.") && n.role == Role::Key && n.visible.h > 4.0);
    r.run(&format!("click {}", band.path));
    let sub = r.sh.s.sub.to_vec();
    assert!(matches!(sub[..], [Obj::Point(..)]), "{} {:?} {sub:?}", band.path, band.rect);
    r.press(band.rect.cx() + 25.0, band.rect.cy() + 30.0);
    assert_eq!((r.sh.s.sub.to_vec(), r.sh.s.sel.to_vec()), (sub, vec![o]));
}
/// [in/sec]: beside the list of windows.
#[test]
fn the_windows_tab_keeps_the_window() {
    let mut r = Rig::new(Page::Color);
    let (o, sub) = (Obj::Clip(11), Some(Obj::Window(11, 401, 450)));
    r.choose(&o, &sub);
    r.run("click secondary/tabs/windows");
    r.choose(&o, &sub);
    let a = r.panel("secondary");
    let mut n = 0;
    let mut y = a.y + 40.0;
    while y < a.b() - 4.0 {
        for u in [0.1, 0.2, 0.35, 0.5, 0.7, 0.9] {
            let x = a.x + a.w * u;
            if r.dead(x, y) {
                n += 1;
                r.press(x, y);
                kept(&r, &o, &sub).unwrap_or_else(|e| panic!("{x},{y}: {e}"));
                r.pull(x, y);
                kept(&r, &o, &sub).unwrap_or_else(|e| panic!("{x},{y} pulled: {e}"));
            }
        }
        y += 14.0;
    }
    assert!(n > 5, "{n}");
}
// ------------------------------------------------------------------ everywhere
#[test]
fn edit_everywhere() {
    let mut r = Rig::new(Page::Edit);
    hand(&mut r, Obj::Clip(12), Some(Obj::Param("clip:12.opacity".into())), &["inspector"]);
    hand(&mut r, Obj::Track(4), None, &["inspector"]);
    hand(&mut r, Obj::Clip(13), None, &["inspector"]);
    // a keyframe that is worked on
    for t in ["5.5", "7.5"] {
        r.sh.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:12", "param": "opacity", "at": t, "v": 50})).unwrap();
    }
    r.run("command panel.keyframes\nwait 0.3");
    let t = r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(12).unwrap().video.keys("opacity").unwrap()[0].t;
    hand(&mut r, Obj::Clip(12), Some(Obj::Key("clip:12.opacity".into(), t)), &["keyframes"]);
}
#[test]
fn color_everywhere() {
    let mut r = Rig::new(Page::Color);
    for tab in ["curves", "hue", "qualifier", "windows", "tracker", "detail", "key"] {
        r.run(&format!("click secondary/tabs/{tab}"));
        hand(&mut r, Obj::Clip(11), Some(Obj::Window(11, 401, 450)), &["secondary", "inspector"]);
    }
    hand(&mut r, Obj::Clip(11), Some(Obj::Node(11, 401)), &["shots", "scopes", "keyframes"]);
}
#[test]
fn audio_everywhere() {
    let mut r = Rig::new(Page::Audio);
    hand(&mut r, Obj::Track(4), None, &["inspector", "mixer"]);
    r.run("click AU3/shell.dock/loudness");
    hand(&mut r, Obj::Track(4), None, &["loudness"]);
}
#[test]
fn deliver_and_media_everywhere() {
    let mut r = Rig::new(Page::Deliver);
    r.sh.s.app.call(&Ctx::none(), "render", json!({"op": "add", "start": false})).unwrap();
    r.settle();
    let id = r.sh.s.app.engine.doc.snapshot().queue[0].id;
    hand(&mut r, Obj::Job(id), None, &["inspector", "queue"]);
    let mut r = Rig::new(Page::Media);
    hand(&mut r, Obj::Media(7), None, &["inspector"]);
}
// ------------------------------------------------------------------ places that do clear
#[test]
fn canvases_clear_their_own_selection() {
    let mut r = Rig::new(Page::Edit);
    r.choose(&Obj::Clip(12), &None);
    let t = r.panel("timeline");
    // a lane behind the last clip
    let c = r.node("clip", |n| n.path.ends_with("clip.12")).rect;
    r.press(t.r() - 60.0, c.cy());
    assert!(r.sh.s.sel.is_empty(), "timeline: {:?}", r.sh.s.sel.to_vec());
    r.choose(&Obj::Clip(12), &None);
    let (v, pic) = (r.panel("viewer"), r.node("picture", |n| n.path.ends_with("viewer/program")).rect);
    let x = (v.x + pic.x) * 0.5;
    assert!(pic.x - v.x > 8.0, "{v:?} {pic:?}");
    r.press(x, pic.cy());
    assert!(r.sh.s.sel.is_empty(), "viewer: {:?}", r.sh.s.sel.to_vec());
    let mut r = Rig::new(Page::Color);
    r.choose(&Obj::Clip(11), &Some(Obj::Node(11, 401)));
    let (x, y) = r.corner("nodes");
    r.press(x, y);
    assert!(!r.sh.s.sub.contains(&Obj::Node(11, 401)) && !r.sh.s.sel.is_empty(), "graph: {:?} {:?}", r.sh.s.sub.to_vec(), r.sh.s.sel.to_vec());
    let mut r = Rig::new(Page::Media);
    r.choose(&Obj::Media(7), &None);
    let (x, y) = r.corner("pool");
    r.press(x, y);
    assert!(r.sh.s.sel.is_empty(), "media: {:?}", r.sh.s.sel.to_vec());
}
// ------------------------------------------------------------------ words
/// [rr/speed]: a speed that is typed ripples like every other edit, and says what moved and what stayed (G-97 f).
#[test]
fn a_speed_that_ripples_says_so() {
    let mut r = Rig::new(Page::Edit);
    let a = &r.sh.s.app;
    a.call(&Ctx::none(), "track", json!({"op": "set", "track": "V2", "values": {"locked": true}})).unwrap();
    r.choose(&Obj::Clip(12), &None);
    let starts = |r: &Rig| {
        let q = r.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
        (q.clip(14).unwrap().start, q.clip(13).unwrap().start)
    };
    let before = starts(&r);
    r.run("dblclick clip∕speed/speed/value\nkey cmd+a\ntype 50\nkey enter");
    r.settle();
    let after = starts(&r);
    assert!(after.0 > before.0 && after.1 == before.1, "{before:?} {after:?}");
    let toast = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.role == Role::Toast).map(|n| n.label.clone()).collect::<Vec<_>>();
    let t = toast(&r);
    assert!(t.iter().any(|t| t.contains("1 clip") && t.contains("V2 did not follow")), "{t:?}");
    // one that moves nothing says nothing of the kind
    r.run("wait 6");
    r.choose(&Obj::Clip(12), &None);
    r.run("dblclick clip∕composite/opacity/value\nkey cmd+a\ntype 50\nkey enter");
    assert!(toast(&r).is_empty(), "{:?}", toast(&r));
}
/// [pk/loh]: a name is no handle and does not say so; the number and the slider are and do. Both languages.
#[test]
fn only_what_can_be_dragged_says_drag() {
    let mut r = Rig::new(Page::Edit);
    for (lang, drag) in [(pn_ui::i18n::Lang::En, "Drag to change"), (pn_ui::i18n::Lang::Zh, "拖动修改")] {
        pn_ui::i18n::set_thread_lang(Some(lang));
        r.choose(&Obj::Clip(12), &None);
        let row = r.node("opacity", |n| n.reset && n.role == Role::Group && n.addr == "clip:12.opacity").rect;
        let value = r.node("value", |n| n.role == Role::Number && n.addr == "clip:12.opacity").rect;
        let hint = |r: &mut Rig, x: f32, y: f32| {
            r.run(&format!("mouse {} {y}\nmouse {x} {y}\nwait 0.1", x - 2.0));
            r.h.ui.hint().to_string()
        };
        let name = hint(&mut r, row.x + 24.0, row.cy());
        assert!(!name.is_empty() && !name.contains(drag), "{name}");
        let number = hint(&mut r, value.cx(), value.cy());
        assert!(number.contains(drag), "{number}");
        let before = r.sh.s.app.engine.doc.history().len();
        r.pull(row.x + 24.0, row.cy());
        assert_eq!(r.sh.s.app.engine.doc.history().len(), before);
    }
    pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
}
