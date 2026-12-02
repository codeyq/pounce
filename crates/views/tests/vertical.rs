//! Pictures that are higher than wide (play-vertical-layout): the viewer has the height of the window on Edit, the side of Color has the room beside the picture,
//! every panel of the page is there, and it is the layout as ever for any other picture and when it is switched off.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    app: std::sync::Arc<App>,
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn new(page: Page, w: f32, h: f32, size: [u32; 2]) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": size}));
        call(&app, "place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}}));
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, app, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..8 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    /// Panels of the page, by name.
    fn panels(&self) -> BTreeMap<String, Rect> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::Panel && !n.visible.is_empty() && n.visible.w > 1.0).map(|n| (n.path.rsplit('/').nth(1).unwrap_or("").to_string() + "/" + n.path.rsplit('/').next().unwrap_or(""), n.visible)).collect()
    }
    /// Width and height of the picture in the viewer.
    fn picture(&self) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/program") || n.path.ends_with("viewer/picture")).map(|n| n.rect).unwrap_or_else(|| panic!("no picture\n{}", self.h.dump()))
    }
}
fn apart(v: &BTreeMap<String, Rect>) {
    let l: Vec<(&String, &Rect)> = v.iter().collect();
    for (i, a) in l.iter().enumerate() {
        for b in &l[i + 1..] {
            let (x, y) = (a.1.r().min(b.1.r()) - a.1.x.max(b.1.x), a.1.b().min(b.1.b()) - a.1.y.max(b.1.y));
            assert!(x <= 1.0 || y <= 1.0, "{} and {} lie over each other: {:?} {:?}", a.0, b.0, a.1, b.1);
        }
    }
}
/// The viewer of a page, as a panel.
fn viewer(v: &BTreeMap<String, Rect>) -> Rect {
    *v.iter().find(|x| x.0.contains("viewer")).unwrap_or_else(|| panic!("{v:?}")).1
}
#[test]
fn a_vertical_timeline_has_the_height_of_the_window() {
    for (w, h) in [(1728.0, 1117.0), (1280.0, 800.0), (2560.0, 1440.0)] {
        let wide = Rig::new(Page::Edit, w, h, [1920, 1080]);
        let (a, names) = (wide.panels(), |v: &BTreeMap<String, Rect>| v.keys().cloned().collect::<Vec<_>>());
        let mut tall = Rig::new(Page::Edit, w, h, [1080, 1920]);
        let b = tall.panels();
        assert_eq!(names(&a), names(&b), "the same panels are there");
        apart(&b);
        let (va, vb) = (viewer(&a), viewer(&b));
        assert!(vb.h > 1.6 * va.h && vb.h > 0.85 * (h - 80.0), "{w}x{h}: {va:?} {vb:?}");
        // so that the picture is 1.5 times as high as it would be in the layout for wide ones
        tall.run("command view.verticalLayout");
        let off = tall.panels();
        assert_eq!(off.iter().map(|x| (x.0.clone(), [x.1.x, x.1.y, x.1.w, x.1.h])).collect::<Vec<_>>(), a.iter().map(|x| (x.0.clone(), [x.1.x, x.1.y, x.1.w, x.1.h])).collect::<Vec<_>>(), "switched off it is the layout as ever");
        let fits = |r: Rect| ((r.h - 82.0 - 16.0).min((r.w - 16.0) * 16.0 / 9.0)).max(1.0);
        assert!(fits(vb) > 1.5 * fits(viewer(&off)), "{w}x{h}: {} and {}", fits(vb), fits(viewer(&off)));
        tall.run("command view.verticalLayout");
        assert_eq!(viewer(&tall.panels()), vb);
        // the shape of the timeline that is open decides
        call(&tall.app, "timeline", json!({"op": "create", "name": "Wide", "rate": "25", "size": [1920, 1080]}));
        tall.settle();
        assert!((viewer(&tall.panels()).h - va.h).abs() < 1.0);
    }
}
#[test]
fn color_leaves_the_room_beside_the_picture() {
    let side = |r: &Rig| r.panels().iter().filter(|x| x.0.contains("nodes") || x.0.contains("scopes")).map(|x| x.1.w).fold(0.0, f32::max);
    let (wide, tall) = (Rig::new(Page::Color, 1728.0, 1117.0, [1920, 1080]), Rig::new(Page::Color, 1728.0, 1117.0, [1080, 1920]));
    apart(&tall.panels());
    assert!(side(&tall) > 1.2 * side(&wide), "{} {}", side(&tall), side(&wide));
    let v = viewer(&tall.panels());
    assert!((v.h - 98.0) * 9.0 / 16.0 <= v.w, "the picture has the height that there is: {v:?}");
}
/// play-vertical-layout, "golden": the panels of Edit and Color for a picture of 9:16 stand where they stood (tests/golden/vertical.txt; `POUNCE_BLESS=1` writes it).
#[test]
fn the_layout_for_9_16_is_what_it_was() {
    let mut lines = vec![];
    for (w, h) in [(1440.0, 900.0), (1728.0, 1117.0)] {
        for (page, name) in [(Page::Edit, "edit"), (Page::Color, "color")] {
            let r = Rig::new(page, w, h, [1080, 1920]);
            lines.extend(r.panels().iter().map(|(k, v)| format!("{w}x{h} {name} {k} {:.0} {:.0} {:.0} {:.0}", v.x, v.y, v.w, v.h)));
        }
    }
    let got = lines.join("\n") + "\n";
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/vertical.txt");
    if std::env::var("POUNCE_BLESS").is_ok() {
        std::fs::write(&file, &got).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap_or_default(), got);
}
/// On every page the picture of a vertical timeline is larger than in the layout for wide ones, the panels are the same and stand apart, and what is hidden by its
/// command is hidden, leaves its room and comes back.
#[test]
fn every_page_is_laid_out_for_it() {
    for (page, least) in [(Page::Media, 1.5), (Page::Edit, 1.5), (Page::Audio, 1.5), (Page::Deliver, 1.1)] {
        for (w, h) in [(1728.0, 1117.0), (1280.0, 800.0)] {
            let mut r = Rig::new(page, w, h, [1080, 1920]);
            let (on, pic) = (r.panels(), r.picture());
            apart(&on);
            r.run("command view.verticalLayout");
            let (off, was) = (r.panels(), r.picture());
            assert_eq!(on.keys().collect::<Vec<_>>(), off.keys().collect::<Vec<_>>(), "{page:?}");
            assert!((pic.w * pic.h).sqrt() > least * (was.w * was.h).sqrt(), "{page:?} at {w}: {pic:?} instead of {was:?}");
            r.run("command view.verticalLayout");
            let names: &[(&str, &str)] = match page {
                Page::Deliver => &[("panel.queue", "queue"), ("panel.inspector", "inspector")],
                Page::Audio => &[],
                _ => &[("panel.browser", "browser"), ("panel.inspector", "inspector")],
            };
            let there = |r: &Rig, name: &str| pn_views::layout::shown(&r.h.ui, page, pn_views::layout::PanelId::parse(name).unwrap());
            for (cmd, name) in names {
                // (Media has the browser in several panels: the command is of one)
                assert!(there(&r, name), "{page:?} {name}");
                r.run(&format!("command {cmd}"));
                let hidden = r.panels();
                assert!(!there(&r, name) && hidden.len() < on.len(), "{page:?} {cmd}: {:?}", hidden.keys());
                apart(&hidden);
                r.run(&format!("command {cmd}"));
                assert_eq!(r.panels().keys().collect::<Vec<_>>(), on.keys().collect::<Vec<_>>(), "{page:?} {cmd}");
            }
            for (cmd, _) in names {
                r.run(&format!("command {cmd}"));
            }
            let both = r.panels();
            apart(&both);
            let free = |v: &BTreeMap<String, Rect>| v.iter().find(|x| x.0.contains("timeline")).map_or(0.0, |x| x.1.h);
            assert!(page == Page::Media || page == Page::Audio || free(&both) > 1.2 * free(&on), "{page:?}: the timeline has the room: {} {}", free(&both), free(&on));
        }
    }
}
/// The picture of the Media page is that of a source when no timeline is open: a vertical recording is laid out for.
#[test]
fn a_vertical_source_is_laid_out_for() {
    let mut r = Rig::new(Page::Media, 1728.0, 1117.0, [1920, 1080]);
    let wide = viewer(&r.panels());
    call(&r.app, "project", json!({"op": "new", "name": "Phone", "discard": true}));
    let f = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("vertical-{}.png", std::process::id()));
    std::fs::write(&f, pn_ui::render::png::encode_rgba(108, 192, &vec![128u8; 108 * 192 * 4])).unwrap();
    let m = call(&r.app, "media_import", json!({"paths": [f]}));
    let id: pn_base::Id = m["imported"][0]["id"].as_str().and_then(|s| s.trim_start_matches("media:").parse().ok()).unwrap_or_else(|| panic!("{m}"));
    r.settle();
    r.sh.s.show_source(id);
    r.settle();
    assert!(r.sh.s.seq().is_none());
    let v = viewer(&r.panels());
    let m = r.sh.s.f.p.media.get(&id).cloned().unwrap();
    assert!(v.h > 1.3 * wide.h, "{v:?} {wide:?}: shape {}, {:?} {:?}", pn_views::layout::shape(&r.sh.s), r.sh.s.source.media, m.info.video);
    std::fs::remove_file(&f).unwrap();
}
