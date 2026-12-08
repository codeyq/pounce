//! The face of the program: themes (ui-workspaces), the guide and the moving tooltips (ui-help), touch and pen (ui-touch), what is new (plat-update).
mod reach;
use pn_ui::prelude::*;
use pn_ui::theme::{Theme, ThemeOpts};
use pn_views::{Obj, PAGES, Page};
use reach::stops;
use reach::Rig;
use serde_json::json;
use std::collections::BTreeMap;

fn themed(r: &mut Rig, theme: &str) {
    let mut p = r.sh.s.prefs.clone();
    p.set("theme", &json!(theme)).unwrap();
    r.sh.s.set_prefs(p);
    r.settle();
}
/// What was found weak, by its pair of colours: the first place of each.
#[derive(Default)]
struct Pairs {
    all: std::collections::BTreeSet<String>,
    bad: BTreeMap<String, String>,
    seen: usize,
}
impl Pairs {
    fn look(&mut self, r: &mut Rig, theme: &str, where_: &str) {
        let Rig { sh, h, .. } = r;
        for c in h.contrasts(&mut |ui: &mut Ui| sh.ui(ui)) {
            self.seen += 1;
            let pair = format!("{theme} {} on {}", c.ink.to_hex(), c.ground.to_hex());
            if c.weak() {
                self.bad.entry(pair.clone()).or_insert_with(|| format!("{where_} '{}' at {:.0},{:.0} ({}): {}", c.text, c.rect.x, c.rect.y, if c.icon { "icon" } else { "text" }, c.says()));
            }
            self.all.insert(pair);
        }
    }
}
/// Every text and icon that is drawn, on every page, with nothing and with a clip chosen and every section open, under the pointer, in menus, popovers, the palette,
/// at the first start and after it, in both themes: text 4.5 to 1, icons and what is unavailable 3 to 1 (8.1), on what each lies on.
#[test]
fn every_pair_that_is_drawn_has_its_contrast() {
    let mut f = Pairs::default();
    for theme in ["dark", "light"] {
        let mut r = Rig::new(Lang::En);
        themed(&mut r, theme);
        for (page, album) in stops::stops() {
            r.stop(page, album);
            for clip in [false, true] {
                r.none();
                let o = if clip { Obj::Clip(r.clip(0)) } else { Obj::App };
                r.sh.s.click(o, None);
                r.settle();
                for k in pn_views::inspector::grid::known(&mut r.h.ui) {
                    r.h.ui.persist.set_bool(&format!("section/{k}"), true);
                }
                r.settle();
                f.look(&mut r, theme, stops::name(page, album));
            }
            // the pointer rests on some of everything that can be pressed
            let all: Vec<(String, pn_base::Vec2)> = r.h.tree().nodes.iter().filter(|n| matches!(n.role, Role::Button | Role::Toggle | Role::Tab | Role::Row | Role::TreeItem | Role::Dropdown | Role::GridItem) && !n.visible.is_empty()).map(|n| (n.path.clone(), n.visible.center())).collect();
            for (p, at) in all.iter().step_by((all.len() / 24).max(1)) {
                r.h.event(Event::MouseMove { pos: *at, delta: vec2(0.0, 0.0) });
                r.step();
                r.step();
                f.look(&mut r, theme, &format!("{} over {p}", page.id()));
            }
            // menus of what is there
            for (p, at) in all.iter().filter(|x| x.0.contains("tracks") || x.0.contains("pool") || x.0.contains("browser")).take(3) {
                r.rpress(at.x, at.y);
                r.settle();
                f.look(&mut r, theme, &format!("{} menu of {p}", page.id()));
                r.run("key escape");
            }
            for id in ["app.palette", "app.shortcuts", "app.diagnostics", "project.versions"] {
                r.h.ui.run(id);
                r.settle();
                f.look(&mut r, theme, &format!("{} {id}", page.id()));
                r.run("key escape");
                r.run("key escape");
                r.settle();
            }
        }
        // the start panel: the first time, and later
        r.page(Page::Edit);
        r.sh.s.real = true;
        r.sh.s.open = false;
        for started in [false, true] {
            let p = pn_views::prefs::Prefs { started, ..r.sh.s.prefs.clone() };
            r.sh.s.set_prefs(p);
            r.settle();
            f.look(&mut r, theme, if started { "start" } else { "first start" });
        }
        assert_eq!(r.h.ui.theme.opts.light, theme == "light");
    }
    assert!(f.seen > 20_000 && f.all.len() > 90, "{} in {} pairs", f.seen, f.all.len());
    assert!(f.bad.is_empty(), "{} of {} pairs:\n{}", f.bad.len(), f.all.len(), f.bad.iter().map(|(p, x)| format!("{p}: {x}")).collect::<Vec<_>>().join("\n"));
}
/// Every level of text on every surface, and what stands for a state by its colour alone, in every variant of both themes (as `ui_sight` has it for the dark one).
#[test]
fn every_token_has_its_contrast_in_the_light() {
    for o in ThemeOpts::ALL.into_iter().filter(|o| o.light) {
        let t = Theme::get(o);
        let at_least = |what: &str, a: pn_ui::color::Color, b: pn_ui::color::Color, need: f32| assert!(a.contrast(b) >= need - 0.05, "{o:?}: {what}: {} on {} is {:.2}, at least {need}", a.to_hex(), b.to_hex(), a.contrast(b));
        let plain = [t.bg_app, t.bg_void, t.bg_well, t.bg_pressed, t.bg_lane, t.bg_panel, t.bg_stripe, t.bg_header, t.bg_popover, t.bg_raised];
        let raised = [t.bg_sel_dim, t.bg_hover, t.bg_sel, t.bg_on];
        for (name, c, need) in [("text.1", t.text_1, 4.5), ("text.2", t.text_2, 4.5), ("text.3", t.text_3, 4.5), ("text.4", t.text_4, 3.0)] {
            plain.iter().for_each(|s| at_least(name, c, *s, need));
            raised.iter().for_each(|s| at_least(name, t.promote(c), *s, need));
        }
        for s in [t.bg_panel, t.bg_header, t.bg_popover, t.bg_raised, t.bg_lane] {
            for (what, c) in [("warning", t.warn), ("error", t.err), ("ok", t.ok), ("info", t.info), ("accent", t.accent)] {
                at_least(what, c, s, 4.5);
            }
            for (what, c) in [("an outline with a meaning", t.line_strong), ("what is filled of a slider", t.fill_rest), ("what is chosen", t.sel_edge), ("a playhead that waits", t.accent_dim)] {
                at_least(what, c, s, 3.0);
            }
        }
        at_least("a glyph that is engaged", t.accent, t.bg_on, 4.5);
        at_least("text on an accent fill", t.text_inv, t.accent, 4.5);
        at_least("the same under the pointer", t.text_inv, t.accent_hi, 4.5);
        at_least("the same pressed", t.text_inv, t.accent_lo, 4.5);
        at_least("text on a chosen name", t.text_inv, t.sel_fill, 4.5);
        for l in pn_ui::theme::LABELS {
            for s in [t.bg_panel, t.bg_stripe, t.bg_lane, t.bg_raised, t.bg_hover] {
                at_least(l.en, l.chip(t), s, 3.0);
            }
        }
        // greys are grey, and what pictures are judged beside is the same in both
        for ((n, c), (_, d)) in t.tokens().into_iter().zip(t.picture().tokens()) {
            let grey = ["bg_", "line_", "text_", "sel_", "surround", "osc_", "casing"].iter().any(|p| n.starts_with(p));
            assert!(!grey || c.r == c.g && c.g == c.b, "{n} is tinted");
            let same = ["bg_black", "bg_scope", "bg_surround", "surround_", "checker_", "grat_", "meter_", "osc_", "plate"].iter().any(|p| n.starts_with(p));
            assert!(!same || c == d, "{n} is another in the light");
        }
        assert!(std::ptr::eq(t.picture(), Theme::get(ThemeOpts { light: false, ..o })));
    }
}
/// Every colour that is drawn is a token (`crates/ui/src/theme.rs`), a picture, a trace or the person's: no other file of the interface writes one. Who needs a new one adds a
/// token, with its value in both themes. (Tests inside of files are none of the interface.)
#[test]
fn no_colour_is_written_outside_of_the_theme() {
    const WRITES: &[&str] = &["rgb(0x", "rgba(0x", "Color::hex(", "Color::white(", "Color::black(", "Color::gray(", "Color::WHITE", "Color::BLACK", "Color::new(0", "Color::new(1", "Color { r: 0", "Color { r: 1"];
    // file, what, why it is none
    const NONE: &[(&str, &str, &str)] = &[
        ("ui/src/theme.rs", "", "the theme"),
        ("ui/src/color.rs", "", "what a colour is"),
        ("ui/src/render/", "", "the renderer: pictures as they are"),
        ("ui/src/shell/cursor.rs", "", "the pointer, black in a white edge over everything like that of the system"),
        ("ui/src/core/surface.rs", "Color::hex(v << 16 | v << 8 | v)", "a grey that is worked out from what it lies on"),
        ("views/src/timeline/clip.rs", "Color::gray(c.lum())", "the colour of a clip without its colour"),
        ("views/src/timeline/flag.rs", "Color::gray(0.5)", "a picture that nobody knows, to measure by"),
    ];
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let (mut todo, mut bad, mut read, mut used) = (vec![crates.join("ui/src"), crates.join("views/src")], vec![], 0, std::collections::BTreeSet::new());
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(&crates).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                todo.push(p);
                continue;
            }
            if !rel.ends_with(".rs") || rel.ends_with("tests.rs") {
                continue;
            }
            read += 1;
            let text = std::fs::read_to_string(&p).unwrap();
            let text = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
            for (n, l) in text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                for w in WRITES.iter().filter(|w| l.contains(**w)) {
                    match NONE.iter().position(|x| rel.starts_with(x.0) && l.contains(x.1)) {
                        Some(i) => _ = used.insert(i),
                        None => bad.push(format!("crates/{rel}:{}: {w}", n + 1)),
                    }
                }
            }
        }
    }
    assert!(read > 300, "{read} files");
    assert!(bad.is_empty(), "a colour that is no token:\n{}", bad.join("\n"));
    assert_eq!(used.len(), NONE.len(), "the list is too long: {used:?}");
}
/// Dark, light, and as the system: chosen in the settings (by whoever sets them), live, and seen while the pointer rests on an entry. Pages where colour is judged are dark in each, with what
/// floats over them; so are the viewer and clips on every page, menus over the viewer wear the window's.
#[test]
fn the_theme_is_chosen_and_followed() {
    let mut r = Rig::new(Lang::En);
    let light = |r: &Rig| r.h.ui.theme.opts.light;
    assert!(!light(&r), "dark by itself");
    themed(&mut r, "light");
    assert!(light(&r) && r.h.platform().drawn_light, "the window, and what the system draws of it");
    for page in PAGES {
        r.page(page);
        let judged = matches!(page, Page::Color | Page::Photo);
        assert_eq!((light(&r), r.h.platform().drawn_light), (!judged, !judged), "{}", page.id());
    }
    themed(&mut r, "system");
    r.page(Page::Edit);
    for on in [false, true, false] {
        r.h.platform().light = on;
        r.step();
        r.step();
        assert_eq!(light(&r), on, "as the system, at once");
    }
    r.h.platform().light = true;
    themed(&mut r, "dark");
    assert!(!light(&r));
    // what is around a picture is the same in both, to the pixel
    let mut pictures = vec![];
    for theme in ["dark", "light"] {
        themed(&mut r, theme);
        let b = r.sh.s.win.rect_of(pn_views::layout::PanelId::Viewer).unwrap();
        let (w, px) = (reach::W, r.h.pixels().unwrap());
        let (x0, y0, x1, y1) = (b.x as usize + 2, b.y as usize + 2, b.r() as usize - 2, b.b() as usize - 2);
        let cut: Vec<u8> = (y0..y1).flat_map(|y| px[(y * w as usize + x0) * 4..(y * w as usize + x1) * 4].to_vec()).collect();
        assert!(cut.len() > 100_000);
        pictures.push(cut);
    }
    assert!(pictures[0] == pictures[1], "the viewer is another in the light");
}

// ------------------------------------------------------------------ the first start
/// The window as it opens, with the settings that lie on the disk.
struct Start {
    sh: pn_views::Shell,
    h: Headless,
}
impl Start {
    fn new() -> Start {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let mut sh = pn_views::Shell::new(pn_commands::App::new(pn_engine::Engine::new()));
        (sh.s.real, sh.s.open) = (true, false);
        let p = pn_views::prefs::Prefs::load();
        sh.s.set_prefs(pn_views::prefs::Prefs { language: 2, ..p });
        let mut h = Headless::new(1280.0, 800.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Start { sh, h };
        r.wait();
        r
    }
    fn wait(&mut self) {
        let Start { sh, h } = self;
        for _ in 0..10 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, s: &str) {
        let Start { sh, h } = self;
        if let Err(e) = h.run(s, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{s}: {e:#}\n{}", h.dump())
        }
        self.wait()
    }
    /// The step that is shown, and how far its demonstration is.
    fn step(&self) -> Option<(String, String, f32)> {
        let n = self.h.tree().nodes.iter().find(|n| n.path.contains("step.") && n.role == Role::Text)?;
        let d = self.h.tree().nodes.iter().find(|n| n.path.ends_with("demo") && n.role == Role::Image)?;
        Some((n.label.clone(), n.value.clone(), d.value.parse().unwrap()))
    }
    fn button(&self, name: &str) -> String {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.label == name && !n.visible.is_empty()).unwrap_or_else(|| panic!("no '{name}'\n{}", self.h.dump())).path.clone()
    }
}
/// The very first start asks its four things, then goes through the steps, each with what it does, moving. It is left at any of them, by the button and by Esc, and the next start
/// has the list of projects; the menu has it again.
#[test]
fn the_guide_opens_at_the_first_start_and_never_again() {
    for leave_at in 0..10 {
        let _home = pn_base::Home::new();
        let mut r = Start::new();
        assert!(r.step().is_none(), "first what is asked");
        for c in ["first.language", "first.size", "first.theme", "first.surround"] {
            assert!(r.h.tree().nodes.iter().any(|n| n.path.contains(c)), "{c}");
        }
        r.run(&format!("click {}", r.button("Start")));
        let mut words = vec![];
        for i in 0..leave_at {
            let (w, n, _) = r.step().unwrap_or_else(|| panic!("step {i}\n{}", r.h.dump()));
            assert_eq!(n, format!("Step {} of 10", i + 1));
            words.push(w);
            r.run(&if i % 2 == 0 { format!("click {}", r.button("Next step")) } else { "key right".into() });
        }
        let at = r.step().unwrap();
        assert!(!words.contains(&at.0), "each is another: {words:?}");
        // it moves, from its beginning to its end
        let mut seen = vec![];
        for _ in 0..200 {
            let Start { sh, h } = &mut r;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            seen.push(r.step().unwrap().2)
        }
        assert!(seen.contains(&0.0) && seen.contains(&1.0), "step {leave_at} stands still");
        if leave_at > 0 {
            r.run("key left");
            assert_eq!(r.step().unwrap().0, words[leave_at - 1]);
        }
        r.run(&if leave_at % 2 == 0 { format!("click {}", r.button("Leave")) } else { "key escape".into() });
        assert!(r.step().is_none() && !r.sh.s.open, "left at {leave_at}");
        assert!(r.h.tree().nodes.iter().any(|n| n.command == "project.new"), "the list of projects");
        assert!(r.sh.s.files.flush(std::time::Duration::from_secs(20)));
        drop(r);
        let mut r = Start::new();
        assert!(r.step().is_none() && r.sh.s.prefs.started, "it came again after it was left at {leave_at}");
        r.run("command app.guide");
        assert!(r.step().is_some_and(|s| s.1 == "Step 1 of 10"));
    }
    // the last step goes on with the demo project, where the same steps are a list
    let _home = pn_base::Home::new();
    let mut r = Start::new();
    r.run(&format!("click {}", r.button("Start")));
    for _ in 0..9 {
        r.run("key right")
    }
    r.run(&format!("click {}", r.button("Demo project")));
    assert!(r.sh.s.open && r.sh.s.f.p.sequences.len() == 1 && r.h.tree().nodes.iter().filter(|n| n.path.contains("guide.")).count() >= 10, "{}", r.h.dump());
}
/// Whoever has been here before an update is not a beginner: no guide.
#[test]
fn an_update_shows_no_guide() {
    let _home = pn_base::Home::new();
    std::fs::create_dir_all(pn_base::support_dir()).unwrap();
    std::fs::write(pn_views::prefs::Prefs::path(), json!({"started": true, "language": 2, "of_a_newer_version": {"a": [1, 2]}, "surround": 3}).to_string()).unwrap();
    let r = Start::new();
    assert!(r.step().is_none() && r.sh.s.prefs.surround == 3);
    // and what a newer version has written is there when this one has written
    assert!(r.sh.s.files.flush(std::time::Duration::from_secs(20)));
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(pn_views::prefs::Prefs::path()).unwrap()).unwrap();
    assert_eq!(v["of_a_newer_version"], json!({"a": [1, 2]}));
}

// ------------------------------------------------------------------ new versions
/// Off by default and the person's alone; switched on it is asked once, what is new stands in the settings, its page is opened in the browser and nowhere else; put aside it is gone.
#[test]
fn a_new_version_is_told_in_the_window() {
    let _home = pn_base::Home::new();
    let mut r = Start::new();
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = asked.clone();
    r.sh.s.app.updates.stand_in(move || {
        n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(json!([{"tag_name": "v99.0.0", "draft": false, "published_at": "2027-01-01T00:00:00Z", "body": "# 99\n- Better clouds"}]).to_string().into_bytes())
    });
    let count = || asked.load(std::sync::atomic::Ordering::SeqCst);
    r.wait();
    assert!(!r.sh.s.prefs.updates && count() == 0, "off by default");
    assert!(pn_views::prefs::find("updates").unwrap().consent, "the person decides");
    r.run(&format!("click {}", r.button("Start")));
    r.run("key escape");
    pn_views::start::demo(&mut r.sh.s).unwrap();
    r.wait();
    r.run("command app.updates");
    let switch = r.h.tree().nodes.iter().find(|n| n.label == "Look for new versions" && n.path.ends_with("updates/look")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {switch}"));
    assert!(r.sh.s.prefs.updates, "by hand, where it says that it does not look");
    // (it is thought of every ten minutes)
    let pass = |r: &mut Start, s: f32| {
        let Start { sh, h } = r;
        for _ in 0..8 {
            h.step(s / 8.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let mut toast = None;
    for _ in 0..400 {
        toast = r.h.tree().nodes.iter().find(|n| n.role == Role::Toast && n.label.contains("99")).map(|n| n.label.clone());
        if toast.is_some() {
            break;
        }
        pass(&mut r, 0.05);
    }
    assert_eq!(count(), 1);
    assert!(toast.as_deref().is_some_and(|t| t.contains("99.0.0")), "{toast:?}\n{}", r.h.dump());
    for _ in 0..4 {
        pass(&mut r, 700.0);
    }
    assert_eq!(count(), 1, "once a week");
    r.run("command app.updates");
    let text = |r: &Start| r.h.tree().nodes.iter().filter(|n| n.path.contains("updates")).map(|n| n.label.clone()).collect::<Vec<_>>().join("\n");
    assert!(text(&r).contains("Better clouds") && text(&r).contains("99.0.0"), "{}", text(&r));
    assert!(!r.h.platform().log.iter().any(|l| l.starts_with("open_url")), "nothing opens by itself");
    r.run("command app.releasePage");
    assert_eq!(r.h.platform().log.iter().filter(|l| l.starts_with("open_url")).collect::<Vec<_>>(), ["open_url https://github.com/codeyq/pounce/releases/tag/v99.0.0"]);
    r.run("command app.skipRelease");
    assert!(!text(&r).contains("Better clouds"), "{}", text(&r));
}

// ------------------------------------------------------------------ touch and pen
/// On the surfaces of the window: a finger drags a clip, two move and zoom the timeline, a small button needs no exact finger; by agents as by hand (`ui_control op=gesture kind=touch`).
#[test]
fn fingers_edit_on_the_timeline() {
    let mut r = Rig::new(Lang::En);
    *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
    let clip = r.clip(2);
    let start = |r: &Rig| r.sh.s.seq().unwrap().clip(clip).unwrap().start;
    let path = r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("clip:{clip}")) || n.addr == format!("clip:{clip}")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    let was = start(&r);
    r.run(&format!("touch {path} drag 120 0"));
    assert!(start(&r) > was, "one finger moves it");
    r.run("key cmd+z");
    assert_eq!(start(&r), was, "one step of undo");
    r.run(&format!("touch {path} tap"));
    assert!(r.sh.s.sel.contains(&Obj::Clip(clip)));
    let wide = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path == path).map(|n| n.rect.w).unwrap();
    let w = wide(&r);
    r.run(&format!("touch {path} pinch 0.5"));
    r.settle();
    assert!(wide(&r) > w * 1.3, "two zoom: {w} {}", wide(&r));
    r.run(&format!("touch {path} hold"));
    r.settle();
    assert!(r.h.tree().nodes.iter().any(|n| n.role == Role::MenuItem && n.command == "object.remove"), "held, it has its menu\n{}", r.h.dump());
    r.run("key escape");
    // a button of the transport, from 18 points above its middle, where nothing else is
    let app = r.sh.s.app.clone();
    let call = std::thread::spawn(move || app.call(&pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() }, "ui_control", json!({"op": "gesture", "kind": "touch", "path": "bottom/page.audio", "value": "tap"})).map(|o| o.json).map_err(|e| format!("{e:#}")));
    let t = std::time::Instant::now();
    let mut paint = pn_ui::render::Renderer::new().unwrap();
    while !call.is_finished() && t.elapsed().as_secs() < 60 {
        let host = r.sh.host.clone();
        host.replay(&mut r.h.ui).into_iter().for_each(|e| _ = r.h.event(e));
        r.step();
        host.after(&mut r.h.ui, &mut paint);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let o = call.join().unwrap();
    r.settle();
    assert!(r.sh.s.page == Page::Audio, "{o:?}");
}
