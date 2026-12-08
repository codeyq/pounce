//! The panel Extensions in the window (script-panels, "a sample panel runs sandboxed"). While scripts are held back it is offered nowhere: not
//! in the palette, not in the menus, its command does nothing and says why. With scripts there and on, the person installs the sample in the
//! window, its page is drawn by the helper in the sandbox and seen inside the panel, a press on its button goes to the page, and what the page
//! then calls is made as the agent "panel Markers"; what is typed while the page has the keys goes to it; with scripts off the panel says so.
//!
//! The helper `pounce-web` is that of pn-media (`cargo build -p pn-media --bin pounce-web`), signed here as tools/bundle.sh signs it.
//! One test: what is held back is let through for the whole process at once (`doors::with_all`), so the held part comes first.
use pn_base::*;
use pn_commands::doors::{self, Door};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Menu, Ui};
use pn_views::layout::{self, PanelId};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// A folder of this process's own, in the temporary folder: the signed helper and the panels that the tests make. The test that ends last
/// removes it.
fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-views-b-web-window-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
/// How many tests of this file have not ended yet.
static LEFT: AtomicUsize = AtomicUsize::new(2);
struct Ends;
impl Drop for Ends {
    fn drop(&mut self) {
        if LEFT.fetch_sub(1, Ordering::AcqRel) == 1 {
            // (what this file made, by the name it gave it)
            let _ = std::fs::remove_dir_all(scratch());
        }
    }
}
/// The helper, signed with the entitlements of tools/bundle.sh.
fn helper() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let exe = std::env::current_exe().unwrap();
        let built = exe.ancestors().map(|d| d.join("pounce-web")).find(|f| f.is_file()).expect("cargo build -p pn-media --bin pounce-web");
        let p = scratch().join("pounce-web");
        std::fs::copy(built, &p).unwrap();
        let o = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--options", "runtime", "--entitlements"]).arg(Path::new(ROOT).join("tools/PounceWeb.entitlements")).arg(&p).output().unwrap();
        assert!(o.status.success(), "codesign: {}", String::from_utf8_lossy(&o.stderr));
        pn_media::web::set_helper(p);
    });
}
/// A panel with a field: the page turns green when "Ab" stands in it.
fn typing_panel(d: &Path) -> PathBuf {
    let p = d.join("typing");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("pounce-panel.json"), json!({"name": "Typing", "entry": "index.html", "permissions": {"tools": [], "scopes": []}}).to_string()).unwrap();
    std::fs::write(
        p.join("index.html"),
        "<!doctype html><html><body style=\"margin:0;background:#1f1f1f\"><input id=\"t\" style=\"position:absolute;left:10px;top:10px;width:180px;height:30px\">\
         <script>const t = document.getElementById('t'); t.addEventListener('input', () => { document.body.style.background = t.value === 'Ab' ? '#00ff00' : '#1f1f1f'; });</script></body></html>",
    )
    .unwrap();
    p
}
struct Rig {
    sh: Shell,
    h: Headless,
}
impl Rig {
    fn new(app: Arc<App>) -> Rig {
        Rig::sized(app, 1728.0, 1117.0)
    }
    fn sized(app: Arc<App>, w: f32, h: f32) -> Rig {
        Rig::at(app, w, h, 1.0)
    }
    /// On a display of `k` pixels a point.
    fn at(app: Arc<App>, w: f32, h: f32, k: f32) -> Rig {
        let sh = Shell::new(app);
        let h = Headless::new(w, h, k);
        let mut r = Rig { sh, h };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h } = self;
        for _ in 0..3 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    /// Frames until `f` holds; at most 30 seconds.
    #[track_caller]
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(30), "{what}\n{}", self.h.dump());
            std::thread::sleep(Duration::from_millis(30));
            self.settle();
        }
    }
    /// The window as a picture, to be looked at (target/scratch/b-web-window).
    fn picture(&mut self, name: &str) {
        let d = Path::new(ROOT).join("target/scratch/b-web-window");
        std::fs::create_dir_all(&d).unwrap();
        self.h.save_png(d.join(name)).unwrap();
    }
    fn shown(&self) -> bool {
        layout::shown(&self.h.ui, Page::Edit, PanelId::Extensions)
    }
    /// Where the page is drawn in the window.
    fn page(&self) -> Option<Rect> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("extensions/page")).map(|n| n.rect)
    }
    /// A button of the panel that runs a command.
    fn press_cmd(&mut self, cmd: &str) {
        let n = self.h.tree().nodes.iter().find(|n| n.command == cmd && n.path.contains("extensions") && !n.visible.is_empty());
        let c = n.unwrap_or_else(|| panic!("no button of {cmd} in the panel\n{}", self.h.dump())).rect;
        self.click(c.cx(), c.cy());
    }
    fn click(&mut self, x: f32, y: f32) {
        self.run(&format!("down {x} {y}\nup {x} {y}"));
    }
    fn said(&self, text: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.label == text && n.path.contains("extensions"))
    }
    /// The pixels of the window inside the page that are of this colour, and the box around them.
    fn colour(&mut self, rgb: [u8; 3]) -> (usize, usize, Option<Rect>) {
        let Some(r) = self.page() else { return (0, 1, None) };
        let px = self.h.pixels().unwrap();
        let (w, _) = self.h.pixel_size();
        let (mut n, mut b) = (0, None::<(f32, f32, f32, f32)>);
        let (x0, y0, x1, y1) = (r.x as usize, r.y as usize, r.r() as usize, r.b() as usize);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * w as usize + x) * 4;
                if px[i..i + 3] == rgb {
                    n += 1;
                    let (fx, fy) = (x as f32, y as f32);
                    b = Some(b.map_or((fx, fy, fx, fy), |b| (b.0.min(fx), b.1.min(fy), b.2.max(fx), b.3.max(fy))));
                }
            }
        }
        (n, (x1 - x0) * (y1 - y0), b.map(|b| rect(b.0, b.1, b.2 - b.0 + 1.0, b.3 - b.1 + 1.0)))
    }
}
fn ids(m: &Menu, out: &mut Vec<String>) {
    for i in &m.items {
        out.push(i.id.clone());
        if let Some(s) = &i.sub {
            ids(s, out)
        }
    }
}
fn call(app: &App, tool: &str, v: Value) -> Value {
    app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
}
#[test]
fn a_panel_of_others_runs_in_the_window_sandboxed() {
    let _ends = Ends;
    set_thread_lang(Some(Lang::En));
    let _home = Home::new();
    let d = scratch();
    let app = App::new(Engine::new());
    call(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));

    // ---- held back: offered nowhere
    assert!(doors::held(Door::Panels), "the test begins where this version holds panels back");
    let mut r = Rig::new(app.clone());
    for id in ["panel.extensions", "extensions.install"] {
        assert!(r.h.ui.cmds.get(id).is_some_and(|d| d.hidden), "{id} is in the palette");
        assert!(r.h.ui.cmds.reason(id).is_some(), "{id} does something");
    }
    let mut all = vec![];
    pn_views::menus::bar(&[]).iter().for_each(|m| ids(m, &mut all));
    assert!(!all.iter().any(|i| i.contains("extensions")), "a menu offers it: {all:?}");
    assert!(all.iter().any(|i| i == "panel.assemble"), "the menus were read");
    r.run("command panel.extensions");
    assert!(!r.shown() && !r.h.tree().nodes.iter().any(|n| n.path.contains("extensions")), "it is shown");
    drop(r);

    // ---- scripts there and on
    doors::with_all();
    app.doors.set(&[Door::Panels]);
    helper();
    let mut r = Rig::new(app.clone());
    assert!(!r.h.ui.cmds.get("panel.extensions").unwrap().hidden);
    r.run("command panel.extensions");
    assert!(r.shown(), "the panel is shown");
    // nothing installed: what to do
    r.until("what to do while none is installed", |r| r.said("No panels installed"));
    // the person installs the sample in the window
    r.h.platform().open_answers.push_back(vec![Path::new(ROOT).join("assets/panels/markers")]);
    r.press_cmd("extensions.install");
    r.until("what it may do is asked about", |r| r.h.tree().nodes.iter().any(|n| n.label == "Install the panel Markers?"));
    r.run("click extension/Install");
    r.until("the sample is installed", |_| call(&app, "script", json!({"op": "panels"}))["panels"][0]["name"] == "Markers");
    // its page, drawn by the helper, inside the panel (its background is #1f1f1f, the panel's #1e1e1e)
    r.until("the page's picture in the panel", |r| {
        let (n, all, _) = r.colour([0x1f, 0x1f, 0x1f]);
        n * 2 > all
    });
    assert!(pn_commands::panels::open_ones(&app) == ["Markers"], "{:?}", pn_commands::panels::open_ones(&app));
    // its button (#3a3a3a): a press on it goes to the page, whose call is made as the agent of the panel
    let (_, _, b) = r.colour([0x3a, 0x3a, 0x3a]);
    let b = b.expect("the page's button is drawn in the panel");
    let page = r.page().unwrap();
    assert!(page.contains(vec2(b.cx(), b.cy())) && b.w > 40.0 && b.h > 10.0, "{b:?} in {page:?}");
    assert!(app.project().active().unwrap().markers.is_empty());
    r.click(b.cx(), b.cy());
    r.until("a marker that the panel made", |_| !app.project().active().unwrap().markers.is_empty());
    let h = call(&app, "history", json!({"op": "list"})).to_string();
    assert!(h.contains("panel Markers"), "the history names the panel: {h}");
    let m = app.project().active().unwrap().markers.clone();
    assert_eq!((m.len(), m[0].name.as_str()), (1, "From the panel"));
    r.until("the page lists it", |r| r.colour([0x2c, 0x2c, 0x2c]).0 > 100);
    r.picture("extensions-markers.png");

    // ---- the same folder again: replacing what is installed is asked first (it cannot be undone), and done when the person says so
    r.h.platform().open_answers.push_back(vec![Path::new(ROOT).join("assets/panels/markers")]);
    r.press_cmd("extensions.install");
    r.until("the question", |r| r.h.tree().nodes.iter().any(|n| n.label == "Replace the panel Markers?"));
    r.run("click extension/Replace");
    r.until("the question is answered", |r| !r.h.tree().nodes.iter().any(|n| n.label == "Replace the panel Markers?"));
    assert_eq!(call(&app, "script", json!({"op": "panels"}))["panels"].as_array().map(Vec::len), Some(1), "one Markers");

    // ---- keys: what is typed while the page has them is the page's
    r.h.platform().open_answers.push_back(vec![typing_panel(d)]);
    r.press_cmd("extensions.install");
    r.until("the question about Typing", |r| r.h.tree().nodes.iter().any(|n| n.label == "Install the panel Typing?"));
    r.run("click extension/Install");
    r.until("the page of Typing", |r| r.page().is_some() && r.h.tree().nodes.iter().any(|n| n.path.ends_with("extensions/page") && n.label == "Typing") && r.colour([0x1f, 0x1f, 0x1f]).0 > 1000);
    let page = r.page().unwrap();
    // (away from the marker of the panel: M there would name it, not add one)
    r.sh.s.place_playhead(Time::SECOND * 2, false);
    r.click(page.x + 60.0, page.y + 25.0);
    // (through the input method, as text; and as keys, where a window has none: M is no marker here, Delete takes it away)
    r.run("type A\nkey m\nkey backspace\nkey b");
    r.until("what was typed, in the page", |r| {
        let (n, all, _) = r.colour([0x00, 0xff, 0x00]);
        n * 2 > all
    });
    assert!(app.project().active().unwrap().markers.len() == 1, "the keys of the page made no marker (M)");
    // Esc gives the keys back
    r.run("key escape\nkey m");
    assert_eq!(app.project().active().unwrap().markers.len(), 2, "M is the window's again");

    // ---- scripts off on this Mac: the panel says so, with the place to switch them on, and the pages go
    app.doors.set(&[]);
    r.until("scripts are off, in the panel", |r| r.said("Extensions are off on this Mac"));
    assert!(r.h.tree().nodes.iter().any(|n| n.command == "connections.show" && n.path.contains("extensions")), "{}", r.h.dump());
    let t = Instant::now();
    while !pn_commands::panels::open_ones(&app).is_empty() {
        assert!(t.elapsed() < Duration::from_secs(10), "the pages stay");
        std::thread::sleep(Duration::from_millis(30));
    }
    drop(r);

    // ---- a display of two pixels a point: the page is drawn at them, a pixel of the page is one of the display (not a square of four)
    app.doors.set(&[Door::Panels]);
    let mut r = Rig::at(app.clone(), 1728.0, 1117.0, 2.0);
    r.run("command panel.extensions");
    r.until("the page of Markers", |r| r.h.tree().nodes.iter().any(|n| n.path.ends_with("extensions/page") && n.label == "Markers"));
    r.until("its picture, sharp", |r| {
        let page = r.page().unwrap();
        let px = r.h.pixels().unwrap();
        let (w, _) = r.h.pixel_size();
        // pairs of columns, at both places that a square of four could begin: in a picture of one pixel a point made twice as large one of
        // the two has no pair whose pixels differ
        let mut differ = [0usize; 2];
        let (x0, y0) = ((page.x * 2.0).ceil() as usize, (page.y * 2.0).ceil() as usize);
        for y in y0..y0 + 120 {
            for x in x0..x0 + 500 {
                let (a, b) = ((y * w as usize + x) * 4, (y * w as usize + x + 1) * 4);
                differ[(x - x0) % 2] += (px[a..a + 3] != px[b..b + 3]) as usize;
            }
        }
        differ[0].min(differ[1]) > 100
    });
    // and a pixel of the page is not smeared over two of the display: the left edge of its button, on the row of its middle, is two pixels of
    // its border (#4a4a4a, 1 pt) between the page's background and the button's, with nothing between them
    let page = r.page().unwrap();
    let px = r.h.pixels().unwrap();
    let w = r.h.pixel_size().0 as usize;
    let at = |x: usize, y: usize| [px[(y * w + x) * 4], px[(y * w + x) * 4 + 1], px[(y * w + x) * 4 + 2]];
    let (x0, y0) = ((page.x * 2.0).ceil() as usize, (page.y * 2.0).ceil() as usize);
    let rows: Vec<usize> = (y0..y0 + 200).filter(|y| (x0..x0 + 300).any(|x| at(x, *y) == [0x3a; 3])).collect();
    let y = rows[rows.len() / 2];
    let x = (x0..x0 + 300).find(|x| at(*x, y) == [0x3a; 3]).unwrap();
    assert_eq!((x - 3..x + 1).map(|x| at(x, y)).collect::<Vec<_>>(), vec![[0x1f; 3], [0x4a; 3], [0x4a; 3], [0x3a; 3]], "the button's edge at {x},{y}");
    r.picture("extensions-markers-2x.png");
}
/// (title-html) The fields of an OGraf graphic are rows of its clip in the Inspector, with their values: texts, a colour, a number, a switch; what
/// is the graphic's own (its actions) is no row. A row sets its parameter in one step.
#[test]
fn the_fields_of_a_graphic_are_rows_of_its_clip() {
    let _ends = Ends;
    set_thread_lang(Some(Lang::En));
    let _home = Home::new();
    helper();
    let app = App::new(Engine::new());
    call(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));
    let template = Path::new(ROOT).join("crates/media/tests/web/lower-third");
    let o = call(&app, "title", json!({"op": "add", "template": template, "fields": {"name": "Grace Hopper"}, "at": "0s", "dur": "4s"}));
    let id = pn_commands::id_of(&o["clip"]).expect("the clip of the graphic");
    // (tall, and wider than tall: every row of the clip is in view of the Inspector)
    let mut r = Rig::sized(app.clone(), 3200.0, 2800.0);
    r.sh.s.click(pn_views::Obj::Clip(id), None);
    r.settle();
    for k in pn_views::inspector::grid::known(&mut r.h.ui) {
        r.h.ui.persist.set_bool(&format!("section/{k}"), true);
    }
    r.settle();
    let addr = |f: &str| format!("generator:{id}.{f}");
    let row = |r: &Rig, f: &str| r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::Group && n.addr == addr(f)).map(|n| n.path.clone());
    // what stands in a row: the values of what is in it
    let values = |r: &Rig, f: &str| -> Vec<String> {
        let p = row(r, f).unwrap_or_else(|| panic!("no row {f}\n{}", r.h.dump()));
        r.h.tree().nodes.iter().filter(|n| n.path.starts_with(&p)).flat_map(|n| [n.value.clone(), n.label.clone()]).collect()
    };
    let has = |r: &Rig, f: &str, want: &str| {
        let v = values(r, f);
        assert!(v.iter().any(|x| x.to_lowercase().contains(&want.to_lowercase())), "{f}: {want} is not in {v:?}");
    };
    has(&r, "name", "Grace Hopper");
    has(&r, "role", "Mathematician");
    has(&r, "accent", "e0a020");
    has(&r, "width", "40");
    let shown = row(&r, "shown").unwrap_or_else(|| panic!("no row shown\n{}", r.h.dump()));
    let switch = r.h.tree().nodes.iter().find(|n| n.path.starts_with(&shown) && matches!(n.role, pn_ui::prelude::Role::Switch | pn_ui::prelude::Role::Toggle | pn_ui::prelude::Role::Checkbox));
    assert!(switch.is_some_and(|n| n.flags.has(pn_ui::prelude::Flags::CHECKED)), "shown is a switch that is on: {:?}", switch);
    assert!(row(&r, "ograf_actions").is_none(), "the actions are no row");
    let section = r.h.tree().nodes.iter().any(|n| n.label == "Graphic");
    assert!(section, "the section Graphic\n{}", r.h.dump());
    // what was given is a change, with its dot; what was not is the template's, and the kind of generator is the clip itself: no dot (G-31)
    let dot = |r: &Rig, addr: &str| {
        let p = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::Group && n.addr == addr).map(|n| format!("{}/", n.path)).unwrap_or_else(|| panic!("no row {addr}\n{}", r.h.dump()));
        r.h.tree().nodes.iter().any(|n| n.path.starts_with(&p) && n.path.ends_with("/modified"))
    };
    assert!(dot(&r, &addr("name")), "the name was given\n{}", r.h.dump());
    for f in ["role", "accent", "width", "shown"] {
        assert!(!dot(&r, &addr(f)), "{f} was not given, and has the dot of a change\n{}", r.h.dump());
    }
    assert!(!dot(&r, &format!("clip:{id}.generator")), "the kind of generator has the dot of a change\n{}", r.h.dump());
    // the template's own text, set, is no change either (as a number that is set to its default): no dot in the section Graphic
    let dots = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/modified") && n.path.contains("graphic")).count();
    assert!(dots(&r) >= 2, "the dots of Name and of the section\n{}", r.h.dump());
    call(&app, "param_set", json!({"target": format!("generator:{id}"), "values": {"name": "", "role": "Mathematician"}}));
    r.settle();
    assert_eq!(dots(&r), 0, "nothing in the section Graphic is a change\n{}", r.h.dump());
    call(&app, "param_set", json!({"target": format!("generator:{id}"), "values": {"name": "Grace Hopper", "role": ""}}));
    r.settle();
    r.picture("graphic-inspector.png");
    // width, by its row: one step
    let width = |a: &App| call(a, "title", json!({"op": "get", "clips": [o["clip"]]}))["titles"][0]["graphic"]["fields"]["width"].as_f64();
    let n = app.engine.doc.history().len();
    let field = format!("{}/value", row(&r, "width").unwrap());
    r.run(&format!("dblclick {field}\nkey cmd+a\ntype 70\nkey enter"));
    assert_eq!(width(&app), Some(70.0), "{:?}", values(&r, "width"));
    assert_eq!(app.engine.doc.history().len(), n + 1, "one step");
    has(&r, "width", "70");
    assert!(app.engine.doc.undo());
    assert_eq!(width(&app), Some(40.0), "undone");
}
