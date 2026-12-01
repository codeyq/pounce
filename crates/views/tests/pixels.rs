//! Pixels that are not square in the window (core-pixel-aspect): the viewer shows the frame as it is seen and says how it is stored, the Inspector sets the shape.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    _home: Home,
}
impl Rig {
    fn new(lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = Home::new();
        let app = App::new(Engine::new());
        let call = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "film", "discard": true}));
        call("project_settings", json!({"op": "set", "values": {"pixel_aspect": "4:3", "size": [1440, 1080]}}));
        call("timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        call("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "2"}, "mode": "append"}));
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 2.0), _home };
        r.steps(12);
        r
    }
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump().lines().filter(|l| l.contains("popup") || l.contains("pixel")).collect::<Vec<_>>().join("\n")));
        self.steps(6);
    }
    fn says(&self) -> String {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/format")).map(|n| n.value.clone()).unwrap_or_default()
    }
    fn view(&self) -> f64 {
        let v = self.sh.s.app.engine.playback.view();
        v.w as f64 / v.h as f64
    }
    fn q(&self) -> pn_model::SequenceRef {
        self.sh.s.seq().unwrap().clone()
    }
}
#[test]
fn the_viewer_shows_it_as_it_is_seen_and_says_how_it_is_stored() {
    let mut r = Rig::new(Lang::En);
    assert_eq!((r.q().stored(), r.q().width), ((1440, 1080), 1920));
    assert!(r.says().starts_with("1440×1080 · 4:3"), "{}", r.says());
    assert!((r.view() - 16.0 / 9.0).abs() < 0.01, "{}", r.view());
    // square ones say nothing of it
    r.sh.s.app.call(&Ctx::none(), "project_settings", json!({"op": "set", "values": {"timeline_pixel_aspect": "1:1"}})).unwrap();
    r.steps(8);
    assert!(r.says().starts_with("1440×1080 ") && !r.says().contains(':'), "{}", r.says());
    assert!((r.view() - 4.0 / 3.0).abs() < 0.01, "{}", r.view());
    set_thread_lang(None);
}
#[test]
fn the_inspector_sets_the_shape() {
    for (lang, pal, label) in [(Lang::En, "PAL 16:9", "Pixel preset"), (Lang::Zh, "PAL 16:9", "像素预设")] {
        let mut r = Rig::new(lang);
        let id = r.q().id;
        r.sh.s.click(Obj::Timeline(id), None);
        r.steps(8);
        for k in pn_views::inspector::grid::known(&mut r.h.ui) {
            r.h.ui.persist.set_bool(&format!("section/{k}"), true);
        }
        r.steps(6);
        let path = r.h.tree().nodes.iter().find(|n| n.path.ends_with("pixel_preset") && n.role == Role::Dropdown).map(|n| (n.path.clone(), n.label.clone(), n.value.clone())).unwrap_or_else(|| panic!("{:?}", r.h.tree().nodes.iter().filter(|n| n.path.contains("format")).map(|n| &n.path).collect::<Vec<_>>()));
        assert_eq!(path.1, label);
        let n = r.sh.s.app.engine.doc.position().0;
        r.run(&format!("click {}", path.0));
        let item = r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label.contains(pal)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{:?}", r.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem).map(|n| (&n.path, &n.label)).collect::<Vec<_>>()));
        r.run(&format!("click {item}"));
        assert_eq!((r.q().pixel_aspect(), r.q().stored(), r.q().width), ((64, 45), (1440, 1080), 2048), "{lang:?}");
        assert_eq!(r.sh.s.app.engine.doc.position().0, n + 1, "one step");
        assert!(r.says().starts_with("1440×1080 · 64:45"), "{}", r.says());
        // any ratio: typed beside it
        let has = r.h.tree().nodes.iter().any(|n| n.addr == format!("timeline:{id}.pixel_aspect"));
        assert!(has, "{lang:?}: the row of the number");
        r.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("timeline:{id}"), "values": {"pixel_aspect": 1.85}})).unwrap();
        r.steps(6);
        assert_eq!(r.q().pixel_aspect(), (37, 20));
        // and for new timelines, in the settings of the project
        r.sh.s.click(Obj::Project, None);
        r.steps(8);
        assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("pixel_preset") && n.value.contains(if lang == Lang::En { "HD anamorphic" } else { "HD 变形" })), "{lang:?}: {:?}", r.h.tree().nodes.iter().filter(|n| n.path.ends_with("pixel_preset")).map(|n| &n.value).collect::<Vec<_>>());
    }
    set_thread_lang(None);
}
