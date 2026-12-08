//! A window with one of everything that lists show, for what the keyboard and whoever cannot see come to (ui_reach, ui_sight, ui_spoken).
#![allow(dead_code)]
use pn_base::FrameRate;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{Document, MediaInfo, MediaItem, Project, VideoStream};
use pn_ui::prelude::*;
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;

#[path = "../stops/mod.rs"]
pub mod stops;

const R25: FrameRate = FrameRate::new(25, 1);
pub const W: f32 = 1728.0;
pub const H: f32 = 1117.0;
pub struct Rig {
    pub sh: Shell,
    pub h: Headless,
    pub home: pn_base::Home,
}
impl Rig {
    /// One of everything that lists show.
    pub fn new(lang: Lang) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let home = pn_base::Home::new();
        let mut p = Project { next_id: 100, ..Default::default() };
        let v = VideoStream { width: 64, height: 64, rate: R25, frames: 1000, duration: R25.from_frame(1000), ..Default::default() };
        for n in ["a.mov", "b.mov", "c.mov"] {
            p.add_media(MediaItem { name: n.into(), path: format!("/no/{n}"), info: MediaInfo { video: vec![v.clone()], duration: R25.from_frame(1000), ..Default::default() }, offline: true, ..Default::default() });
        }
        let app = App::new(Engine::with(Document::new(p)));
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        let mut clips = vec![];
        for _ in 0..3 {
            clips.push(call("place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}))["video"][0].clone());
        }
        call("title", json!({"op": "add", "text": "Title", "at": 0, "dur": "2"}));
        call("track", json!({"op": "add", "kind": "audio"}));
        call("fx", json!({"op": "add", "clips": [clips[0]], "type": "gaussian_blur"}));
        call("grade_node", json!({"op": "add", "clip": clips[0], "kind": "corrector"}));
        call("marker", json!({"op": "add", "at": "1s", "name": "m", "note": "a note"}));
        let mut h = Headless::new(W, H, 1.0);
        h.platform().inset = 84.0;
        h.ui.opts.full_keyboard = Some(true);
        let mut r = Rig { sh: Shell::new(app), h, home };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    pub fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    pub fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    pub fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    pub fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}");
        }
    }
    /// A right press at a place.
    pub fn rpress(&mut self, x: f32, y: f32) {
        let pos = vec2(x, y);
        for e in [Event::MouseMove { pos, delta: vec2(0.0, 0.0) }, Event::MouseDown { pos, button: MouseButton::Right, clicks: 1 }, Event::MouseUp { pos, button: MouseButton::Right }] {
            self.h.event(e);
            self.step();
        }
    }
    pub fn page(&mut self, p: Page) {
        self.stop(p, false)
    }
    /// A page, of the film or with an album of photos.
    pub fn stop(&mut self, p: Page, album: bool) {
        stops::open(&self.sh, &self.home, album);
        self.h.ui.run(&format!("page.{}", p.id()));
        self.settle();
    }
    /// A clip of the film, or a photo of the album that is open.
    pub fn clip(&self, i: usize) -> u64 {
        stops::here(&self.sh).video[0].clips[i].id
    }
    pub fn none(&mut self) {
        self.sh.s.sel.clear();
        self.sh.s.sub.clear();
        self.h.ui.set_focus(pn_ui::core::Id::NONE, false);
        self.settle();
    }
    pub fn focused(&self) -> Option<Node> {
        self.h.tree().nodes.iter().filter(|n| n.flags.has(Flags::FOCUSED)).max_by_key(|n| n.path.len()).cloned()
    }
    /// All stops, and what is in the groups.
    pub fn walk(&mut self) -> BTreeSet<String> {
        use Role::*;
        let mut all = BTreeSet::new();
        let mut first: BTreeSet<String> = BTreeSet::new();
        let mut last = String::new();
        let mut round = false;
        for _ in 0..3000 {
            self.run("key tab");
            let Some(p) = self.focused() else { panic!("after '{last}' nothing has the keyboard ({:?})", self.h.focus()) };
            // round: at the first stop again (in a group at that of its things where it was left)
            if first.contains(&p.path) {
                round = true;
                break;
            }
            assert!(all.insert(p.path.clone()), "'{}' comes twice, after '{last}'", p.path);
            let mine = all.len() == 1;
            if mine {
                first.insert(p.path.clone());
            }
            last = p.path.clone();
            if matches!(p.role, Field | TextArea | Number | Timecode | Group | List | Tree | Grid | Canvas | Curve) {
                continue;
            }
            for key in ["left", "right"] {
                loop {
                    let (at, t) = (self.focused().map(|n| n.path), self.sh.s.f.t);
                    self.run(&format!("key {key}"));
                    let now = self.focused().map(|n| n.path);
                    if now == at || now.is_none() {
                        // (it went to the next frame, or to the next photo)
                        if self.sh.s.f.t != t {
                            self.run(if key == "left" { "key right" } else { "key left" })
                        }
                        break;
                    }
                    let now = now.unwrap();
                    if mine {
                        first.insert(now.clone());
                    }
                    all.insert(now);
                }
            }
        }
        assert!(round, "the tab key goes on and on: {} places, the last '{last}'", all.len());
        all
    }
}
