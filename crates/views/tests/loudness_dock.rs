//! aud-loudness-dock: beside the mixer when its strips leave 420 pt or more free, a tab of the Inspector otherwise; one panel either way, whose values stay.
use pn_audio::{BusMeter, MeterFrame};
use pn_base::{Rect, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::layout::{self, PanelId};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new(w: f32, h: f32, tracks: usize) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        let sh = Shell::new(app);
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, _home };
        r.call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        r.sh.s.page = Page::Audio;
        r.tracks(tracks);
        r
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    /// So many audio tracks.
    fn tracks(&mut self, n: usize) {
        let have = || self.sh.s.app.project().active().unwrap().audio.len();
        while have() < n {
            self.call("track", json!({"op": "add", "kind": "audio"}));
        }
        while have() > n {
            self.call("track", json!({"op": "remove", "track": format!("A{}", have())}));
        }
        self.settle();
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn rect(&self, p: PanelId) -> Option<Rect> {
        self.sh.s.win.rects.iter().find(|x| x.0 == p).map(|x| x.1)
    }
    fn shown(&self, p: PanelId) -> bool {
        layout::shown(&self.h.ui, Page::Audio, p) && self.rect(p).is_some_and(|r| !r.is_empty())
    }
    /// The strips, and where the last of them ends.
    fn strips(&self) -> f32 {
        self.h.tree().nodes.iter().filter(|n| n.path.contains("mixer") && n.path.contains("strips") && n.path.matches('/').count() >= 1).map(|n| n.rect.r()).fold(0.0, f32::max)
    }
    /// Everything that Loudness says.
    fn says(&self) -> Vec<String> {
        let mut v: Vec<String> = self.h.tree().nodes.iter().filter(|n| n.path.contains("loudness/")).map(|n| format!("{} {} {}", n.path.rsplit("loudness/").next().unwrap_or(""), n.label, n.value)).collect();
        v.sort();
        v.dedup();
        v
    }
    fn cmd(&mut self, id: &str) {
        assert!(self.h.ui.cmds.get(id).is_some() && self.h.ui.cmds.reason(id).is_none(), "{id}");
        self.h.ui.run(id);
        self.settle();
    }
    /// What was heard: a programme at −20 LUFS.
    fn hear(&mut self) {
        let mut m = MeterFrame { master: BusMeter::default(), true_peak: [0.5, 0.5], ..Default::default() };
        (m.loudness.momentary, m.loudness.short_term, m.loudness.integrated, m.loudness.range) = (-19.0, -19.5, -20.0, 4.0);
        self.sh.s.audio.inject = Some(m);
        for k in 0..20 {
            self.sh.s.f.t = Time::from_secs(k as f64 * 0.2);
            self.step();
        }
        self.sh.s.audio.inject = None;
        self.settle();
    }
}
/// Where it stands, at the sizes of the decision.
#[test]
fn it_stands_where_there_is_room() {
    let mut r = Rig::new(1728.0, 1117.0, 5);
    let (m, l, i) = (r.rect(PanelId::Mixer).unwrap(), r.rect(PanelId::Loudness).unwrap(), r.rect(PanelId::Inspector).unwrap());
    assert!(r.shown(PanelId::Loudness) && r.shown(PanelId::Inspector) && r.shown(PanelId::Mixer));
    assert!(l.x >= m.r() && l.y == m.y && l.h == m.h && l.r() == 1728.0 && l.w >= 420.0 && m.x == 0.0, "{m:?} {l:?}");
    assert!(i.b() < m.y, "{i:?}");
    // (strips, their gutters and the main one: 5 x 114 + 124)
    assert!(m.w >= 5.0 * 114.0 + 124.0, "{m:?}");
    assert!(layout::tabs(&r.h.ui, Page::Audio, "AU3") == [PanelId::Inspector] && layout::home_dock(Page::Audio, PanelId::Loudness) == Some("AU5"));
    // strips have the widths they have without it
    let wide = r.strips();
    assert!(wide <= m.r() + 0.5, "{wide} {m:?}");
    // 13 at 1280: a tab of the Inspector
    let mut r = Rig::new(1280.0, 800.0, 13);
    assert!(r.rect(PanelId::Mixer).unwrap().w == 1280.0 && !r.shown(PanelId::Loudness) && r.shown(PanelId::Inspector));
    assert_eq!(layout::tabs(&r.h.ui, Page::Audio, "AU3"), [PanelId::Inspector, PanelId::Loudness]);
    r.cmd("panel.loudness");
    let l = r.rect(PanelId::Loudness).unwrap();
    assert!(r.shown(PanelId::Loudness) && !r.shown(PanelId::Inspector) && l.b() <= r.rect(PanelId::Mixer).unwrap().y, "{l:?}");
}
/// The room that is needed is 420, with the widths that strips have: tracks come and go, and the panel with them.
#[test]
fn the_border_is_420() {
    for (w, h) in [(1280.0f32, 800.0f32), (1440.0, 900.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        let mut r = Rig::new(w, h, 1);
        let mut seen = [0; 2];
        for n in [1, 2, 3, 4, 6, 7, 8, 9, 10, 12, 14, 16, 20, 24] {
            r.tracks(n);
            // strips as wide as they fit, then normal ones
            let room = w - 124.0 - 1.0;
            let strip = if n as f32 * 114.0 - 1.0 <= room { 114.0 } else { 85.0 };
            let free = room - (n as f32 * strip - 1.0) - 1.0;
            let beside = r.rect(PanelId::Loudness).is_some_and(|l| l.y == r.rect(PanelId::Mixer).unwrap().y);
            assert_eq!(beside, free >= 420.0, "{n} tracks at {w}: {free} free");
            seen[beside as usize] += 1;
            if beside {
                let (m, l) = (r.rect(PanelId::Mixer).unwrap(), r.rect(PanelId::Loudness).unwrap());
                assert!(m.w >= w - free - 2.0 && l.w >= 420.0 && l.w <= free.max(640.0), "{n} at {w}: {m:?} {l:?}");
            }
        }
        assert!(seen[0] > 0 && seen[1] > 0, "{w}: {seen:?}");
    }
}
/// One panel: what it says is the same before and after, what is hidden stays hidden, and what was chosen comes back.
#[test]
fn values_stay_when_it_moves() {
    let mut r = Rig::new(1728.0, 1117.0, 5);
    r.hear();
    let before = r.says();
    assert!(before.iter().any(|x| x.contains("−20.0") || x.contains("-20.0")), "{before:#?}");
    r.tracks(16);
    assert!(!r.shown(PanelId::Loudness));
    r.cmd("panel.loudness");
    assert!(r.shown(PanelId::Loudness));
    let numbers = |v: &[String]| -> Vec<String> { v.iter().filter(|x| x.contains('−') || x.contains("LU")).cloned().collect() };
    assert_eq!(numbers(&r.says()), numbers(&before));
    r.tracks(5);
    assert!(r.shown(PanelId::Loudness) && r.shown(PanelId::Inspector));
    assert_eq!(r.says(), before);
    // the tab that was chosen is chosen again when the room goes
    r.tracks(16);
    assert!(r.shown(PanelId::Loudness));
    r.cmd("panel.inspector");
    r.tracks(5);
    // hidden beside the mixer, it leaves a rail, and the mixer takes the room
    let m = r.rect(PanelId::Mixer).unwrap().w;
    r.cmd("panel.loudness");
    assert!(!r.shown(PanelId::Loudness) && r.rect(PanelId::Mixer).unwrap().w > m + 300.0);
    r.step();
    r.cmd("panel.loudness");
    assert!(r.shown(PanelId::Loudness) && (r.rect(PanelId::Mixer).unwrap().w - m).abs() < 1.0);
    // a mixer that is hidden or elsewhere has nothing beside it
    r.cmd("panel.mixer");
    assert!(!r.shown(PanelId::Mixer) && layout::home_dock(Page::Audio, PanelId::Loudness) == Some("AU3"));
    r.cmd("panel.mixer");
    assert!(r.shown(PanelId::Loudness) && layout::home_dock(Page::Audio, PanelId::Loudness) == Some("AU5"));
    assert!(layout::move_to(&mut r.h.ui, Page::Audio, PanelId::Mixer, "AU1"));
    r.settle();
    assert_eq!(layout::home_dock(Page::Audio, PanelId::Loudness), Some("AU3"));
    // the page as delivered
    r.cmd("layout.reset");
    assert!(r.shown(PanelId::Loudness) && r.shown(PanelId::Mixer) && r.shown(PanelId::Inspector));
    // compact strips leave more room than wide ones: the choice of their width counts
    let mut r = Rig::new(1280.0, 800.0, 8);
    assert!(!r.shown(PanelId::Loudness));
    r.h.ui.persist.set("mixer.width", "compact");
    r.settle();
    assert!(r.shown(PanelId::Loudness));
}
/// (core-project-settings) What the meters aim at, typed in the window: what cannot be is refused, the text stays in the field with what can be, and nothing
/// is changed; what can be is taken.
#[test]
fn a_target_that_cannot_be_stays_in_the_field() {
    let mut r = Rig::new(1728.0, 1117.0, 2);
    let run = |r: &mut Rig, s: &str| {
        let Rig { sh, h, .. } = r;
        h.run(s, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{s}: {e:#}"));
    };
    for (key, bad, good) in [("loudness_lufs", ["-99", "12"], "-23"), ("true_peak", ["9", "-80"], "-2")] {
        let field = r.h.tree().nodes.iter().find(|n| n.path.contains("loudness") && n.path.ends_with(&format!("{key}/value"))).unwrap_or_else(|| panic!("no {key}")).path.clone();
        let value = |r: &Rig| r.call("project_settings", json!({"op": "get"}))["monitoring"][key].clone();
        for b in bad {
            let (was, rev) = (value(&r), r.sh.s.app.engine.doc.revision());
            run(&mut r, &format!("dblclick {field}\nkey cmd+a\ntype {b}\nkey enter"));
            r.settle();
            assert_eq!((value(&r), r.sh.s.app.engine.doc.revision()), (was, rev), "{key} {b}");
            // it is open with what was typed, and says what may be
            let id = r.h.tree().find(&field).unwrap().id;
            assert!(r.h.ui.has_focus(id) && r.h.ui.editing_text(), "{key} {b}: the field was left");
            assert!(r.h.tree().nodes.iter().any(|n| n.label.contains("Allowed") || n.value.contains("Allowed")), "{key} {b}: it does not say what may be");
            run(&mut r, "key cmd+a\nkey cmd+c");
            assert_eq!(r.h.ui.plat.clipboard_text().as_deref(), Some(b), "{key}: the text stays");
            run(&mut r, "key escape");
            r.settle();
        }
        run(&mut r, &format!("dblclick {field}\nkey cmd+a\ntype {good}\nkey enter"));
        r.settle();
        assert_eq!(value(&r).as_f64(), good.parse::<f64>().ok(), "{key}");
    }
}
