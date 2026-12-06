//! Golden pictures of layouts (of pages that show nothing of this Mac; of the others the places of their panels are in `vertical.rs`): those for vertical pictures (play-vertical-layout), the one for fast cutting with the overview and the quick strip (fast-overview), and one
//! that was kept, after a new start (ui-workspaces). What stands between the two bars; made on the reference machine, `POUNCE_BLESS=1` makes them again, and then
//! somebody looks at them.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell, workspaces};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    _home: Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn new(page: Page, size: [u32; 2]) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = Home::new();
        let app = App::new(Engine::new());
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": size}));
        for c in [[0.35, 0.2, 0.2, 1.0], [0.2, 0.35, 0.2, 1.0], [0.2, 0.2, 0.4, 1.0]] {
            let r = call(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "append"}));
            let id = r["video"][0].as_str().unwrap().trim_start_matches("clip:").to_string();
            call(&app, "param_set", json!({"target": format!("generator:{id}"), "values": {"color": c}}));
        }
        app.engine.sound.set_silent();
        let mut h = Headless::new(1280.0, 800.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app.clone()), h, app, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..12 {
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
    /// What stands between the two bars (the clocks and counters in them are not the same twice), when nothing is said and no pointer is on anything.
    fn picture(&mut self) -> (Vec<u8>, u32, u32) {
        // what was said is closed
        while let Some(x) = self.h.tree().nodes.iter().find(|n| n.path.contains("toast.") && n.path.ends_with("/close")).map(|n| n.path.clone()) {
            self.run(&format!("click {x}"));
        }
        self.h.event(pn_ui::prelude::Event::MouseLeave);
        self.settle();
        let _ = self.h.pixels().unwrap();
        let px = self.h.pixels().unwrap();
        let (w, h) = self.h.pixel_size();
        (px[(w * 40 * 4) as usize..(w * (h - 32) * 4) as usize].to_vec(), w, h - 72)
    }
    /// The same picture as the one that is kept, as soon as what is made on other threads is there.
    #[track_caller]
    fn golden(&mut self, name: &str) -> Vec<u8> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
        let file = dir.join(format!("layout-{name}.png"));
        let (mut px, w, h) = self.picture();
        if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
            let i = pn_media::Image { w, h, px: px.chunks_exact(4).map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
            pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert_eq!((want.w, want.h), (w, h), "{name}");
        let n = (w * h) as usize;
        let t0 = Instant::now();
        loop {
            let d = px.chunks_exact(4).zip(&want.px).map(|(a, b)| (0..3).map(|i| (a[i] as f32 - b[i] * 255.0).abs()).fold(0.0, f32::max));
            let (mean, far) = d.fold((0.0f64, 0usize), |(s, f), d| (s + d as f64 / n as f64, f + (d > 24.0) as usize));
            if mean < 0.35 && far * 2000 < n {
                return px;
            }
            if t0.elapsed() > Duration::from_secs(10) {
                let mut r = [u32::MAX, u32::MAX, 0, 0];
                for (i, _) in px.chunks_exact(4).zip(&want.px).enumerate().filter(|(_, (a, b))| (0..3).any(|k| (a[k] as f32 - b[k] * 255.0).abs() > 24.0)) {
                    let (x, y) = (i as u32 % w, i as u32 / w);
                    r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
                }
                panic!("{name}: {far} of {n} pixels differ, {mean:.3} on average, in {r:?}");
            }
            px = self.picture().0;
        }
    }
}
#[test]
fn the_vertical_layouts_look_as_they_did() {
    let mut all = vec![];
    for (page, name) in [(Page::Edit, "vertical-edit"), (Page::Color, "vertical-color")] {
        let mut r = Rig::new(page, [1080, 1920]);
        let on = r.golden(name);
        // switched off it is another picture: the golden is of this layout
        r.run("command view.verticalLayout");
        assert!(r.picture().0 != on, "{name}");
        all.push(on);
    }
    assert!(all.windows(2).all(|w| w[0] != w[1]));
}
#[test]
fn the_layout_for_fast_cutting_looks_as_it_did() {
    let mut r = Rig::new(Page::Edit, [1920, 1080]);
    let usual = r.picture().0;
    r.run("command layout.fastCut");
    assert!(r.golden("fast-cut") != usual);
}
/// Compact: letters as large as ever in smaller rows.
#[test]
fn compact_looks_as_it_did() {
    let mut r = Rig::new(Page::Edit, [1920, 1080]);
    let usual = r.picture().0;
    let mut p = r.sh.s.prefs.clone();
    p.density = 1;
    r.sh.s.set_prefs(p);
    r.settle();
    assert!(r.golden("compact") != usual);
}
/// The light theme (2.19) on the pages that nobody judges colour on. The Colour page is the same in both: it has its golden as it is.
#[test]
fn the_light_theme_looks_as_it_did() {
    for page in [Page::Edit, Page::Audio, Page::Color] {
        let mut r = Rig::new(page, [1920, 1080]);
        let dark = r.picture().0;
        let mut p = r.sh.s.prefs.clone();
        p.set("theme", &json!("light")).unwrap();
        r.sh.s.set_prefs(p);
        r.settle();
        if page == Page::Color {
            assert!(r.picture().0 == dark, "colour is judged beside another grey in the light theme");
            continue;
        }
        let light = r.golden(&format!("light-{}", page.id()));
        let mean = |px: &[u8]| px.iter().step_by(4).map(|v| *v as f64).sum::<f64>() / (px.len() / 4) as f64;
        assert!(mean(&light) > mean(&dark) + 60.0, "{}", page.id());
    }
}
/// Kept, everything as delivered, a new start with what was written, loaded: the golden picture of it.
#[test]
fn a_kept_workspace_looks_as_it_did_after_a_new_start() {
    let mut r = Rig::new(Page::Edit, [1920, 1080]);
    for c in ["panel.mixer", "panel.browser", "view.quickStrip", "page.edit"] {
        r.run(&format!("command {c}"));
    }
    let Rig { sh, h, .. } = &mut r;
    pn_views::layout::hide_page(&mut h.ui, Page::Audio, true).unwrap();
    workspaces::save(&mut sh.s, &mut h.ui, "Mine");
    let mine = r.golden("workspace");
    r.run("command layout.reset");
    assert!(r.picture().0 != mine);
    let text = r.h.ui.persist.save();
    let project = (*r.app.engine.doc.snapshot()).clone();
    drop(r);
    let mut r = Rig::new(Page::Edit, [1920, 1080]);
    r.app.engine.doc.reset(project);
    r.h.ui.persist = pn_ui::core::Persist::load(&text);
    r.settle();
    let Rig { sh, h, .. } = &mut r;
    assert!(workspaces::load(&mut sh.s, &mut h.ui, "Mine"));
    r.settle();
    r.golden("workspace");
    let _ = Document::new;
}
