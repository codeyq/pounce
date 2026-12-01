//! The application in every place where it has controls: all pages, every kind of object, the Settings, popovers, in several windows. Tests
//! that try every control of a kind read them from the widget tree here, so that one that is added later is tried without being written down.
#![allow(dead_code)]
use pn_base::{FrameRate, Id, Time, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::{Event, Key, Mods, MouseButton};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Node as Seen, Role, Ui};
use pn_views::{Edge, Obj, Page, Shell};
use serde_json::json;
use std::sync::Arc;

const FRAME: f32 = 1.0 / 60.0;

fn project() -> Project {
    let mut p = Project { next_id: 5000, ..Default::default() };
    for (id, name, space, model) in [(7, "A001", "nlog", "NIKON Z f"), (8, "B001", "slog3-sgamut3cine", "ILCE-7RM5")] {
        let mut m = MediaItem { id, name: name.into(), path: format!("/no/{name}.mov"), ..Default::default() };
        m.info.video.push(VideoStream {
            codec: "hevc".into(),
            width: 3840,
            height: 2160,
            bit_depth: 10,
            chroma: 420,
            rate: FrameRate::new(25, 1),
            frames: 1000,
            duration: Time::SECOND * 40,
            ..Default::default()
        });
        m.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
        m.info.duration = Time::SECOND * 40;
        m.info.color_space = space.into();
        m.info.color_reason = "tag".into();
        m.info.color_confidence = 0.98;
        m.info.meta.insert("camera.model".into(), model.into());
        p.add_media(m);
    }
    let clip = |id: Id, at: i64, kind: ClipKind| Clip {
        id,
        kind,
        media: if kind == ClipKind::Media { 7 } else { 0 },
        name: format!("C{id:03}"),
        start: Time::SECOND * at,
        dur: Time::SECOND * 4,
        ..Default::default()
    };
    let mut a = clip(11, 1, ClipKind::Media);
    a.link = 5;
    let kinds = [NodeType::Corrector, NodeType::Parallel, NodeType::Layer, NodeType::Transform];
    let nodes = kinds.iter().enumerate().map(|(i, k)| Node {
        id: 401 + i as Id,
        kind: *k,
        inputs: vec![if i == 0 { 0 } else { 400 + i as Id }],
        ..Default::default()
    });
    let mut nodes: Vec<Node> = nodes.collect();
    nodes[0].windows = vec![Window { id: 450, ..Default::default() }];
    a.grade = Some(Arc::new(Grade { nodes, ..Default::default() }));
    a.head = Some(Transition { kind: "dip_to_color".into(), ..Default::default() });
    let b = clip(12, 5, ClipKind::Media);
    // the effects of the application, a few to a clip
    let fx = |v: &[&'static ParamSchema], at: Id| v.iter().enumerate().map(|(i, s)| Effect::new(at + i as Id, s.id)).collect::<Vec<_>>();
    let video: Vec<&ParamSchema> = schemas::VIDEO_FX.iter().collect();
    let many = video
        .chunks(12)
        .enumerate()
        .map(|(i, v)| Clip { fx: fx(v, 1000 + 20 * i as Id), ..clip(800 + i as Id, 300 + 5 * i as i64, ClipKind::Media) });
    let sound: Vec<&ParamSchema> = schemas::AUDIO_FX.iter().collect();
    let heard = sound
        .chunks(6)
        .enumerate()
        .map(|(i, v)| Clip { afx: fx(v, 2000 + 20 * i as Id), ..clip(950 + i as Id, 300 + 5 * i as i64, ClipKind::Media) });
    let mut t = clip(13, 2, ClipKind::Title);
    t.gen_params.set_text("text", "Hello");
    let gens = schemas::GENERATORS
        .iter()
        .enumerate()
        .map(|(i, s)| Clip { generator: s.id.into(), ..clip(600 + i as Id, 100 + 5 * i as i64, ClipKind::Generator) });
    let adj = clip(14, 8, ClipKind::Adjustment);
    let mut s = clip(21, 1, ClipKind::Media);
    s.link = 5;
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| {
        Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() })
    };
    let mut v2 = vec![t, adj];
    v2.extend(gens);
    v2.extend(many);
    let a2 = std::iter::once(clip(22, 1, ClipKind::Media)).chain(heard).collect();
    let q = Sequence {
        id: 900,
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(1, TrackKind::Video, vec![a, b]), track(2, TrackKind::Video, v2)],
        audio: vec![track(3, TrackKind::Audio, vec![s]), track(4, TrackKind::Audio, a2)],
        subs: vec![{
            let mut c = clip(31, 1, ClipKind::Title);
            c.gen_params.set_text("text", "Hello");
            c.words = vec![CaptionWord { t: Time::SECOND, dur: Time::SECOND, text: "Hello".into() }];
            track(5, TrackKind::Subtitle, vec![c])
        }],
        mark_in: Some(Time::SECOND),
        mark_out: Some(Time::SECOND * 6),
        markers: vec![Marker { id: 70, t: Time::SECOND * 2, name: "Look".into(), ..Default::default() }],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q);
    p.queue.push(RenderJob { id: 901, sequence: 900, ..Default::default() });
    p
}
/// Where dropdowns are: a name, the page, what is selected, commands and presses that open what has to be open.
#[derive(Clone)]
pub struct Place {
    pub name: String,
    pub page: Page,
    pub sel: Vec<Obj>,
    pub script: &'static str,
    pub size: Vec2,
}
fn at(name: &str, page: Page, sel: Vec<Obj>, script: &'static str) -> Place {
    Place { name: name.into(), page, sel, script, size: vec2(2560.0, 1440.0) }
}
pub fn places() -> Vec<Place> {
    use Page::*;
    let mut v = vec![
        at("settings", Edit, vec![Obj::App], ""),
        at("project", Edit, vec![Obj::Project], ""),
        at("timeline", Edit, vec![Obj::Timeline(900)], ""),
        at("marker", Edit, vec![Obj::Marker(70)], ""),
        at("clip", Edit, vec![Obj::Clip(11)], ""),
        at("clips", Edit, vec![Obj::Clip(12), Obj::Clip(14)], ""),
        at("title", Edit, vec![Obj::Clip(13)], ""),
        at("subtitle", Edit, vec![Obj::Clip(31)], ""),
        at("subtitle track", Edit, vec![Obj::Track(5)], ""),
        at("adjustment", Edit, vec![Obj::Clip(14)], ""),
        at("sound", Edit, vec![Obj::Clip(21)], ""),
        at("transition", Edit, vec![Obj::Transition(11, Edge::Head)], ""),
        at("track", Edit, vec![Obj::Track(1)], ""),
        at("item", Media, vec![Obj::Media(7)], ""),
        at("items", Media, vec![Obj::Media(7), Obj::Media(8)], ""),
        at("color", Color, vec![Obj::Clip(11)], ""),
        at("node", Color, vec![Obj::Clip(11), Obj::Node(11, 401)], ""),
        at("parallel", Color, vec![Obj::Clip(11), Obj::Node(11, 402)], ""),
        at("layer", Color, vec![Obj::Clip(11), Obj::Node(11, 403)], ""),
        at("transform", Color, vec![Obj::Clip(11), Obj::Node(11, 404)], ""),
        at("window", Color, vec![Obj::Clip(11), Obj::Window(11, 401, 450)], ""),
        at("pipeline", Color, vec![Obj::Clip(11)], "command pipeline.show"),
        at("overlays", Edit, vec![Obj::Clip(11)], "click overlays"),
        at("curves by hue", Color, vec![Obj::Clip(11)], "click color/secondary/tabs/hue"),
        at("tracker", Color, vec![Obj::Clip(11), Obj::Window(11, 401, 450)], "click color/secondary/tabs/tracker"),
        at("looks", Color, vec![Obj::Clip(11)], "click color/secondary/tabs/looks"),
        at("keyframes", Edit, vec![Obj::Clip(11)], "command panel.keyframes\nwait 0.3"),
        at("audio", Audio, vec![Obj::Track(3)], ""),
        at("main", Audio, vec![Obj::Bus(0)], ""),
        at("loudness", Audio, vec![Obj::Track(3)], ""),
        at("deliver", Deliver, vec![Obj::Job(0)], ""),
        at("job", Deliver, vec![Obj::Job(901)], ""),
    ];
    for (i, g) in schemas::GENERATORS.iter().enumerate() {
        v.push(at(&format!("generator {}", g.id), Edit, vec![Obj::Clip(600 + i as Id)], ""));
    }
    for i in 0..schemas::VIDEO_FX.len().div_ceil(12) {
        v.push(at(&format!("effects {i}"), Edit, vec![Obj::Clip(800 + i as Id)], ""));
    }
    for i in 0..schemas::AUDIO_FX.len().div_ceil(6) {
        v.push(at(&format!("sound effects {i}"), Edit, vec![Obj::Clip(950 + i as Id)], ""));
    }
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0)] {
        for (name, page, sel) in [
            ("media", Media, Obj::Media(7)),
            ("edit", Edit, Obj::Clip(11)),
            ("color", Color, Obj::Clip(11)),
            ("audio", Audio, Obj::Track(3)),
            ("deliver", Deliver, Obj::Job(901)),
            ("settings", Edit, Obj::App),
        ] {
            v.push(Place { size: vec2(w, h), ..at(&format!("{name} {w}"), page, vec![sel], "") });
        }
    }
    v
}
pub struct Rig {
    pub sh: Shell,
    pub h: Headless,
    /// Last: it goes after everything that writes into it.
    pub home: pn_base::Home,
}
impl Rig {
    pub fn new(pl: &Place) -> Rig {
        Rig::with(pl, Lang::En)
    }
    pub fn with(pl: &Place, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let home = pn_base::Home::new();
        let app = App::new(Engine::with(Document::new(project())));
        for id in ["opacity", "rotation"] {
            for t in ["2", "3"] {
                app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:11", "param": id, "at": t})).unwrap();
            }
        }
        let sh = Shell::new(app);
        sh.s.app.engine.looks.library_now(&sh.s.app.engine.doc.snapshot());
        let mut h = Headless::new(pl.size.x, pl.size.y, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, home };
        r.frames(2);
        r.sh.s.page = pl.page;
        r.sh.s.place_playhead(Time::from_secs(2.5), false);
        for (i, o) in pl.sel.iter().enumerate() {
            let o = r.sh.s.settle(o.clone());
            if o.kind().is_part() {
                r.sh.s.set_sub(o);
            } else if i == 0 {
                r.sh.s.click(o, None);
            } else {
                r.sh.s.sel.add(o);
            }
            r.sh.s.hold();
        }
        r.frames(4);
        let Rig { sh, h, .. } = &mut r;
        if let Err(e) = h.run(pl.script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{}: {e:#}\n{}", pl.name, h.dump());
        }
        r.frames(12);
        r.expand();
        r
    }
    pub fn frame(&mut self, ev: Vec<Event>) {
        let Rig { sh, h, .. } = self;
        // the tree is in points of the interface size, events are in those of the window
        let k = h.ui.opts.scale;
        for mut e in ev {
            match &mut e {
                Event::MouseMove { pos, delta } => (*pos, *delta) = (*pos * k, *delta * k),
                Event::MouseDown { pos, .. } | Event::MouseUp { pos, .. } => *pos = *pos * k,
                Event::Scroll { pos, delta, .. } => (*pos, *delta) = (*pos * k, *delta * k),
                _ => {}
            }
            h.event(e);
        }
        h.step(FRAME, &mut |ui: &mut Ui| sh.ui(ui));
    }
    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }
    pub fn find(&self, path: &str) -> Option<Seen> {
        self.h.tree().nodes.iter().find(|n| n.path == path).cloned()
    }
    pub fn whole(n: &Seen) -> bool {
        n.visible.w > 16.0 && n.visible.h > n.rect.h - 1.0
    }
    /// Scroll until a widget is seen whole.
    pub fn reveal(&mut self, path: &str) -> Option<Seen> {
        for k in 0..200 {
            let n = self.find(path)?;
            if Rig::whole(&n) {
                if k == 0 {
                    return Some(n);
                }
                // and stays there
                self.frames(2);
                let m = self.find(path)?;
                if m.rect == n.rect {
                    return Some(m);
                }
                continue;
            }
            // the scroll area it is in: the widest clip is the panel its path begins with
            let stem: Vec<&str> = path.split('/').take(2).collect();
            let seen = self
                .h
                .tree()
                .nodes
                .iter()
                .filter(|m| m.path.starts_with(&stem.join("/")) && !m.visible.is_empty() && m.path.contains("/scroll"));
            let (mut lo, mut hi, mut x) = (f32::MAX, f32::MIN, 0.0);
            for m in seen {
                (lo, hi, x) = (lo.min(m.visible.y), hi.max(m.visible.b()), m.visible.cx());
            }
            if lo > hi {
                return None;
            }
            let c = vec2(x, (lo + hi) * 0.5);
            let d = if n.rect.y < c.y { 60.0 } else { -60.0 };
            let delta = c - self.h.ui.input.mouse;
            let ev = vec![
                Event::MouseMove { pos: c, delta },
                Event::Scroll { pos: c, delta: vec2(0.0, d), precise: true, phase: pn_ui::core::Phase::Changed },
            ];
            self.frame(ev);
        }
        None
    }
    /// Open every section.
    pub fn expand(&mut self) {
        for _ in 0..120 {
            let closed = |n: &&Seen| {
                n.path.contains("/inspector/")
                    && n.path.ends_with("/open")
                    && !n.flags.has(Flags::EXPANDED)
                    && !n.flags.has(Flags::UNAVAILABLE)
            };
            let Some(n) = self.h.tree().nodes.iter().find(closed).cloned() else { break };
            let Some(n) = self.reveal(&n.path) else { break };
            self.press(n.center());
            self.frames(2);
        }
        self.frames(8);
    }
    pub fn mv(&self, p: Vec2) -> Event {
        Event::MouseMove { pos: p, delta: p - self.h.ui.input.mouse }
    }
    pub fn press(&mut self, p: Vec2) {
        let m = self.mv(p);
        self.frame(vec![m]);
        self.frame(vec![down(p)]);
        self.frame(vec![up(p)]);
    }
    pub fn key(&mut self, key: Key) {
        self.frame(vec![Event::Key { key, mods: Mods::NONE, repeat: false }]);
        self.frame(vec![Event::KeyUp { key, mods: Mods::NONE }]);
    }
    pub fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    pub fn last(&self) -> String {
        self.sh.s.app.engine.doc.history().last().map_or(String::new(), |s| format!("{} {}", pn_views::history::step_name(s), s.label))
    }
    /// Rows of the open menu.
    pub fn rows(&self) -> Vec<Seen> {
        self.h
            .tree()
            .nodes
            .iter()
            .filter(|n| n.role == Role::MenuItem && n.visible.h > 12.0 && !n.path.split('/').nth(1).is_some_and(|p| p == "timeline"))
            .cloned()
            .collect()
    }
    pub fn drops(&self) -> Vec<Seen> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::Dropdown && !n.flags.has(Flags::UNAVAILABLE)).cloned().collect()
    }
}
pub fn down(pos: Vec2) -> Event {
    Event::MouseDown { pos, button: MouseButton::Left, clicks: 1 }
}
pub fn up(pos: Vec2) -> Event {
    Event::MouseUp { pos, button: MouseButton::Left }
}
