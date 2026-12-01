//! The application in which choices are looked at (G-81): headless, silent, the clock is that of the test.
#![allow(dead_code)]
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::{Event, Phase};
use pn_ui::prelude::{Flags, Headless, Lang, Node as Seen, Role, Ui};
use pn_views::Obj;
use pn_views::browser::ShowTab;
use pn_views::session::Page;
use pn_views::shell::Shell;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct T {
    pub sh: Shell,
    pub hl: Headless,
    /// Last: it goes after everything that writes into it.
    _home: Home,
}
pub fn solid(p: &mut Project, rgb: [f32; 3], start: i64, dur: i64) -> Arc<Clip> {
    let s = schemas::generator("gradient").unwrap();
    let mut c = Clip { kind: ClipKind::Generator, generator: "gradient".into(), name: format!("c{start}"), ..Default::default() };
    for k in ["color_a", "color_b"] {
        c.gen_params.set(s, k, [rgb[0], rgb[1], rgb[2], 1.0], None).unwrap();
    }
    (c.id, c.start, c.dur) = (p.new_id(), Time::SECOND * start, Time::SECOND * dur);
    Arc::new(c)
}
impl T {
    /// Two colours, four seconds each, the playhead in the first; the Edit page.
    pub fn new() -> T {
        T::with(1117.0, |_, _| {})
    }
    /// The same, so high and with something more in it.
    pub fn with(high: f32, more: impl FnOnce(&mut Project, &mut Sequence)) -> T {
        let home = Home::new();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let mut p = Project::default();
        let clips = vec![solid(&mut p, [0.10, 0.12, 0.2], 0, 4), solid(&mut p, [0.25, 0.1, 0.1], 4, 4)];
        let t = Track { id: p.new_id(), clips, target: true, ..Default::default() };
        let mut q = Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() };
        more(&mut p, &mut q);
        p.active_sequence = p.add_sequence(q);
        let app = App::new(Engine::with(Document::new(p)));
        app.engine.sound.set_silent();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(if high > 1500.0 { 2560.0 } else { 1728.0 }, high, 1.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home: home };
        t.frames(6);
        t.sh.s.place_playhead(Time::SECOND * 2, false);
        t.frames(4);
        t
    }
    pub fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    /// One pass, so long after the one before.
    pub fn pass(&mut self, dt: f64) {
        let T { sh, hl, .. } = self;
        hl.step(dt as f32, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// One pass, when the pictures that were asked for before are made: the clock of the test is not faster than the threads that make them.
    pub fn pass_made(&mut self, dt: f64) {
        let hang = Instant::now();
        let busy = |t: &T| {
            let x = t.sh.s.app.engine.thumbs.stats();
            x.running + x.waiting > 0
        };
        while busy(self) {
            std::thread::sleep(Duration::from_millis(2));
            assert!(hang.elapsed() < Duration::from_secs(120), "pictures are never made");
        }
        self.pass(dt);
    }
    pub fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", hl.dump()));
    }
    pub fn tab(&mut self, k: &'static str) {
        self.hl.ui.post(ShowTab(k));
        self.frames(4);
    }
    /// Only this is listed.
    pub fn find(&mut self, tab: &'static str, name: &str) {
        self.tab(tab);
        self.go(&format!("set {tab}/search {name}"));
        self.frames(3);
    }
    pub fn row(&self, key: &str) -> Rect {
        self.hl.tree().find(&format!("{key}/row")).unwrap_or_else(|| panic!("no {key}\n{}", self.hl.dump())).rect
    }
    /// The pointer comes to a row; what the browser does in the pass in which it arrives is the first of it.
    pub fn hover(&mut self, key: &str) {
        let r = self.row(key);
        self.hl.mouse_move(r.x + 200.0, r.cy());
    }
    pub fn away(&mut self) {
        self.hl.mouse_move(900.0, 300.0);
    }
    pub fn playing(&self) -> Option<String> {
        self.sh.s.moving.playing().map(str::to_string)
    }
    pub fn made(&self) -> (u64, u64) {
        let m = &self.sh.s.moving.made;
        (m.rows, m.viewer)
    }
    /// Hovers and rests until it plays.
    pub fn play(&mut self, key: &str) {
        self.hover(key);
        self.pass(1.0 / 60.0);
        self.pass(0.26);
        self.pass(1.0 / 1000.0);
        assert_eq!(self.playing().as_deref(), Some(key), "{:?}", self.sh.s.preview);
    }
    /// The title that the viewer shows: so far along.
    pub fn tau(&self) -> f64 {
        let v = self.titles();
        assert_eq!(v.len(), 1, "{v:?}");
        (self.sh.s.f.t - v[0].1).secs()
    }
    /// The viewer's picture when the player has done what it was asked; the clock of the interface stands still meanwhile.
    pub fn picture(&mut self) -> Vec<u8> {
        let pb = self.sh.s.app.engine.playback.clone();
        let hang = Instant::now();
        while !pb.settled() {
            assert!(hang.elapsed() < Duration::from_secs(120), "no picture");
            std::thread::sleep(Duration::from_millis(2));
        }
        read(&pb.current().unwrap().tex)
    }
    /// Titles under the playhead in what the viewer shows.
    pub fn titles(&self) -> Vec<(String, Time, Time)> {
        let pb = &self.sh.s.app.engine.playback;
        let Some(p) = pb.program() else { return vec![] };
        let q = p.project.seq(p.seq).unwrap();
        let t = self.sh.s.f.t;
        q.video.iter().flat_map(|t| t.clips.iter()).filter(|c| c.kind == ClipKind::Title && c.start <= t && t < c.end()).map(|c| (c.name.clone(), c.start, c.dur)).collect()
    }
}
pub fn read(t: &pn_gpu::Tex) -> Vec<u8> {
    let q = &pn_gpu::gpu().background;
    let n = t.width() as usize * t.height() as usize * pn_gpu::bytes_per_pixel(t.format());
    let b = q.buffer(n);
    let mut cmd = q.cmd("test");
    cmd.copy_to_buffer(t, &b);
    cmd.commit().wait().unwrap();
    b.read::<u8>(0, n)
}
/// Points that differ.
pub fn points(a: &[u8], b: &[u8], bpp: usize) -> usize {
    assert_eq!(a.len(), b.len());
    a.chunks(bpp).zip(b.chunks(bpp)).filter(|(a, b)| a != b).count()
}
/// "Reduce motion" of the settings: on.
pub fn reduced() -> u8 {
    1
}
pub fn text(p: &mut Project, text: &str, start: f64, dur: f64) -> Clip {
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: text.into(), start: Time::from_secs(start), dur: Time::from_secs(dur), ..Default::default() };
    c.gen_params.set_text("text", text);
    c
}
/// The panels, the menus, and what the viewer shows.
impl T {
    pub fn select(&mut self, o: Obj) {
        self.sh.s.click(o, None);
        self.sh.s.hold();
        self.away();
        self.frames(12);
    }
    /// The control of a parameter: opened with its section, and its list opened by a press.
    pub fn list(&mut self, section: &str, param: &str) {
        let open = format!("{}/open", section.strip_suffix("/params").unwrap_or(section));
        if let Some(n) = self.hl.tree().nodes.iter().find(|n| n.path.ends_with(&open)).filter(|n| !n.flags.has(Flags::EXPANDED)).map(|n| n.path.clone()) {
            self.reveal(&n);
            self.go(&format!("click {n}"));
            self.frames(12);
        }
        let end = format!("{section}/{param}");
        let n = self.hl.tree().nodes.iter().find(|n| n.role == Role::Dropdown && (n.path.ends_with(&end) || n.path.ends_with(&format!("{end}/value")))).cloned();
        let n = n.unwrap_or_else(|| panic!("no {end}\n{}", self.hl.dump()));
        self.reveal(&n.path);
        self.go(&format!("click {}", n.path));
        assert!(!self.rows().is_empty(), "no list of {end}");
    }
    /// Scrolls the panel until a widget of it is seen.
    pub fn reveal(&mut self, path: &str) {
        for _ in 0..200 {
            let n = self.hl.tree().nodes.iter().find(|n| n.path == path).cloned().unwrap_or_else(|| panic!("{path} is gone"));
            let p = self.hl.tree().nodes.iter().find(|n| n.path.ends_with("inspector/body")).map(|n| n.rect);
            let c = p.unwrap_or(rect(2200.0, 200.0, 300.0, 1000.0)).center();
            if n.visible.h > n.rect.h - 1.0 {
                return self.frames(2);
            }
            self.hl.event(Event::MouseMove { pos: c, delta: c - self.hl.ui.input.mouse });
            self.hl.event(Event::Scroll { pos: c, delta: vec2(0.0, if n.rect.y < c.y { 120.0 } else { -120.0 }), precise: true, phase: Phase::Changed });
            self.frames(1);
        }
        panic!("{path} does not come into view");
    }
    pub fn rows(&self) -> Vec<Seen> {
        self.hl.tree().nodes.iter().filter(|n| n.role == Role::MenuItem && n.visible.h > 12.0 && !n.path.split('/').nth(1).is_some_and(|p| p == "timeline")).cloned().collect()
    }
    /// The pointer comes to a choice of the open list, in this pass.
    pub fn over(&mut self, name: &str) {
        let n = self.rows().into_iter().find(|n| n.label == name).unwrap_or_else(|| panic!("no {name}: {:?}", self.rows().iter().map(|n| &n.label).collect::<Vec<_>>()));
        let c = n.visible.center();
        self.hl.mouse_move(c.x - 1.0, c.y);
        self.pass(1.0 / 1000.0);
        self.hl.mouse_move(c.x, c.y);
        self.pass(1.0 / 1000.0);
    }
    /// It rests there until it plays.
    pub fn rests(&mut self) {
        self.pass(0.2);
        assert_eq!(self.playing(), None, "less than a quarter of a second");
        self.pass(0.06);
        self.pass(1.0 / 1000.0);
    }
    /// How far along the clip is in the viewer.
    pub fn along(&self, id: Id) -> f64 {
        let p = self.sh.s.app.engine.playback.program().unwrap_or_else(|| panic!("nothing is previewed: {:?}", self.sh.s.preview));
        let q = p.project.seq(p.seq).unwrap();
        (self.sh.s.f.t - q.clip(id).expect("it is gone").start).secs()
    }
    pub fn until(&mut self, what: &str, f: impl Fn(&T) -> bool) {
        let mut n = 0;
        while !f(self) {
            self.pass(1.0 / 60.0);
            n += 1;
            assert!(n < 900, "never: {what}");
        }
    }
    /// Everywhere it is for so many seconds.
    pub fn course(&mut self, id: Id, secs: f64) -> Vec<f64> {
        (0..(secs * 60.0) as usize)
            .map(|_| {
                self.pass(1.0 / 60.0);
                self.along(id)
            })
            .collect()
    }
    pub fn state(&self) -> (String, usize, Vec<Obj>, Time) {
        let d = &self.sh.s.app.engine.doc;
        (serde_json::to_string(&*d.snapshot()).unwrap(), d.position().0, self.sh.s.sel.to_vec(), self.sh.s.f.t)
    }
}
pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.07
}
pub fn ends(v: &[f64]) -> (f64, f64) {
    v.iter().fold((9e9f64, -9e9f64), |m, x| (m.0.min(*x), m.1.max(*x)))
}
pub fn set(t: &T, id: Id, values: serde_json::Value) {
    t.sh.s.app.call(&pn_commands::Ctx::none(), "param_set", serde_json::json!({"targets": [format!("title:{id}")], "values": values})).unwrap();
}
