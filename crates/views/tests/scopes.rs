//! The scopes as a panel: one, two, four and nine of them, docked and in the second window; everything that is chosen is there after a restart;
//! the pixel under the pointer, or what an eyedropper takes, in every scope; the pixel readout on both sides.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_render::scopes::{self as sc, ScopeStyle};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Display, Headless, Persist, Ui, vec2};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZES: [(f32, f32); 3] = [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)];
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn project() -> Project {
    let mut p = Project { next_id: 1000, ..Default::default() };
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let c = Clip { id: 51, name: "Bars".into(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: Time::SECOND * 4, ..Default::default() };
    let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
    let id = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
    p.active_sequence = id;
    p
}
impl Rig {
    fn new(w: f32, h: f32) -> Rig {
        Rig::with(w, h, Persist::default(), project())
    }
    /// What is kept of an earlier session, as the application reads it at the start.
    fn with(w: f32, h: f32, kept: Persist, p: Project) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.engine.sound.set_silent();
        sh.s.page = Page::Color;
        let mut hl = Headless::new(w, h, 1.0);
        let d = |id, main| Display { id, name: format!("Display {id}"), size: vec2(1920.0, 1080.0), scale: 1.0, main, hz: 60.0, headroom: 1.0, now: 1.0, reference: 0.0 };
        hl.platform().displays = vec![d(1, true), d(2, false)];
        hl.ui.persist = kept;
        let mut r = Rig { sh, h: hl, _home };
        r.step(2);
        pn_views::displays::restore(&r.h.ui, &mut r.sh.s);
        r.step(4);
        r
    }
    /// The application ends and starts again.
    fn restart(self) -> Rig {
        let (w, h) = (self.h.ui.screen().w, self.h.ui.screen().h);
        Rig::with(w, h, Persist::load(&self.h.ui.persist.save()), project())
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    #[track_caller]
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let t = Instant::now();
        loop {
            self.draw(1);
            if f(self) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}\n{}", self.h.dump());
        }
    }
    /// Frames that are drawn, too: what is measured and read comes back from the GPU.
    fn draw(&mut self, n: usize) {
        for _ in 0..n {
            self.step(1);
            let _ = self.h.pixels().unwrap();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    /// The frame of the playhead is there and has been measured.
    fn ready(&mut self) {
        let pb = self.sh.s.app.engine.playback.clone();
        self.until("the picture", |_| {
            let v = pb.view();
            pb.current().is_some_and(|c| (c.tex.width(), c.tex.height()) == (v.w, v.h) && c.complete)
        });
        self.draw(6);
    }
    /// Plots of the scopes: path and where.
    fn plots(&self, under: &str) -> Vec<(String, Rect)> {
        self.h.tree().nodes.iter().filter(|n| n.path.contains(under) && n.path.contains("scopes/") && n.path.ends_with("/plot")).map(|n| (n.path.clone(), n.rect)).collect()
    }
    fn control(&mut self, values: Value) -> Result<Value> {
        let sh = &mut self.sh;
        let mut out = None;
        self.h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            if out.is_none() {
                out = Some(pn_views::scopes::control(&mut sh.s, ui, &values));
            }
            sh.ui(ui)
        });
        self.step(3);
        out.unwrap()
    }
    fn set(&mut self, values: Value) -> Value {
        self.control(values.clone()).unwrap_or_else(|e| panic!("{values}: {e:#}"))
    }
    fn rect(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path}\n{}", self.h.dump())).rect
    }
    /// The rings of a scope in fractions of its plot.
    fn rings(&self, cell: usize) -> Vec<[f32; 2]> {
        let on = format!("scopes/{cell}/focus");
        let of = |n: &pn_ui::prelude::Node| -> [f32; 2] {
            let v: Vec<f32> = n.value.split(' ').map(|x| x.parse().unwrap()).collect();
            [v[0], v[1]]
        };
        self.h.tree().nodes.iter().filter(|n| n.path.contains(&on)).map(of).collect()
    }
    /// The frame at the playhead at the size it is shown.
    fn frame(&self) -> pn_media::Image {
        let pb = &self.sh.s.app.engine.playback;
        let v = pb.view();
        let q = self.sh.s.app.engine.active().unwrap();
        self.sh.s.app.engine.render_frame(&q, pb.position(), &RenderOpts { quality: v.quality, ..RenderOpts::new(v.w, v.h) }).unwrap()
    }
}
/// Where the scopes stand, at three sizes of a window, docked and in the second window. After a deliberate change: POUNCE_BLESS=1, and look at it.
#[test]
fn layouts_of_scopes_are_the_golden_ones() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/scopes.txt");
    let mut now = String::new();
    for (w, h) in SIZES {
        let mut r = Rig::new(w, h);
        for count in [json!("auto"), json!(1), json!(2), json!(4), json!(9)] {
            r.set(json!({"count": count}));
            let v = r.plots("color/");
            let want = match count.as_u64() {
                Some(n) => n as usize,
                None => v.len(),
            };
            assert_eq!(v.len(), want, "{w}x{h} {count}: {v:?}");
            let panel = r.sh.s.win.rects.iter().find(|x| x.0.id() == "scopes").unwrap().1;
            for (i, (p, a)) in v.iter().enumerate() {
                assert!(panel.inset(-0.5).intersect(a) == *a && a.w > 40.0 && a.h > 20.0, "{w}x{h} {count} {p}: {a:?} in {panel:?}");
                assert!(v[i + 1..].iter().all(|(_, b)| !a.inset(0.5).overlaps(&b.inset(0.5))), "{p} lies on another one");
                now += &format!("{w}x{h} {} {} {:.0} {:.0} {:.0} {:.0}\n", count.to_string().trim_matches('"'), p.trim_start_matches("color/"), a.x, a.y, a.w, a.h);
            }
        }
    }
    // nine in a window of its own
    let mut r = Rig::new(1728.0, 1117.0);
    r.set(json!({"count": 9, "place": "window"}));
    r.until("the window", |r| r.plots("second").len() == 9 || r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/plot")).count() == 18);
    for n in r.h.tree().nodes.iter().filter(|n| n.path.ends_with("/plot") && !n.path.starts_with("color/")) {
        now += &format!("window {} {:.0} {:.0} {:.0} {:.0}\n", n.path, n.rect.x, n.rect.y, n.rect.w, n.rect.h);
    }
    if std::env::var_os("POUNCE_BLESS").is_some() {
        std::fs::write(&file, &now).unwrap();
    }
    let want = std::fs::read_to_string(&file).unwrap_or_default();
    let (a, b): (BTreeSet<&str>, BTreeSet<&str>) = (now.lines().collect(), want.lines().collect());
    assert!(a == b, "new {:#?}\ngone {:#?}", a.difference(&b).collect::<Vec<_>>(), b.difference(&a).collect::<Vec<_>>());
}
/// Pictures of the panel with one, two, four and nine scopes of colour bars. Made on the reference machine; `POUNCE_BLESS=1` makes them again, and
/// then somebody looks at them.
#[test]
fn the_scopes_look_as_they_did() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    for (count, set) in [(1, json!({})), (2, json!({})), (4, json!({"low_pass": true})), (9, json!({"graticule": "main"}))] {
        let mut r = Rig::new(1728.0, 1117.0);
        let mut v = set.clone();
        v["count"] = json!(count);
        r.set(v);
        r.h.event(pn_ui::prelude::Event::MouseLeave);
        r.ready();
        let a = r.sh.s.win.rects.iter().find(|x| x.0.id() == "scopes").unwrap().1;
        let (x0, y0, w, h) = (a.x as u32, a.y as u32, a.w as u32, a.h as u32);
        let crop = |r: &mut Rig| -> Vec<[u8; 3]> {
            let px = r.h.pixels().unwrap();
            let full = r.h.pixel_size().0;
            (y0..y0 + h).flat_map(|y| (x0..x0 + w).map(move |x| ((y * full + x) * 4) as usize)).map(|i| [px[i], px[i + 1], px[i + 2]]).collect()
        };
        // the first picture of a renderer may be drawn while its pipelines are still made
        let _ = crop(&mut r);
        let mut px = crop(&mut r);
        let file = dir.join(format!("scopes-{count}.png"));
        if bless {
            let i = pn_media::Image { w, h, px: px.iter().map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
            pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert_eq!((want.w, want.h), (w, h), "{count}");
        let n = (w * h) as usize;
        let off = |px: &[[u8; 3]]| -> (f64, usize) {
            let d = px.iter().zip(&want.px).map(|(a, b)| (0..3).map(|i| (a[i] as f32 - b[i] * 255.0).abs()).fold(0.0, f32::max));
            d.fold((0.0, 0), |(s, far), d| (s + d as f64 / n as f64, far + (d > 24.0) as usize))
        };
        let same = |(mean, far): (f64, usize)| mean < 0.5 && far * 1000 < n;
        let t0 = Instant::now();
        while !same(off(&px)) && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
            r.step(1);
            px = crop(&mut r);
        }
        let (mean, far) = off(&px);
        assert!(same((mean, far)), "{count}: {far} of {n} pixels differ, {mean:.3} on average");
        // there is something on every one of them
        for (p, a) in r.plots("color/") {
            let (ax, ay) = (a.x as u32 - x0, a.y as u32 - y0);
            let lit = (ay..ay + a.h as u32).flat_map(|y| (ax..ax + a.w as u32).map(move |x| (y * w + x) as usize)).filter(|i| px[*i].iter().any(|c| *c > 90)).count();
            assert!(lit > 40, "{p} is empty");
        }
    }
}
/// scope-hdr: in HDR the traces have a mark at the brightest light of the picture, where the scale has it, and tell how much lies above the white of the
/// project; in SDR they have none.
#[test]
fn the_brightest_light_is_marked_and_what_is_above_white_is_told() {
    for white in [203.0f32, 100.0] {
        let mut p = project();
        (p.color.output, p.color.working, p.color.peak_nits, p.color.paper_white) = ("pq".into(), "rec709-g24".into(), 1000.0, 203.0);
        let mut r = Rig::with(1728.0, 1117.0, Persist::default(), p);
        r.set(json!({"count": 1, "kinds": ["waveform"]}));
        r.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": "node:51/1", "values": {"exposure": 0.9}})).unwrap();
        r.ready();
        // what lies above which white is counted in the picture that is shown
        let img = r.frame();
        let light = |p: &[f32; 4]| p[..3].iter().map(|v| pn_color::pq_to_nits(*v as f64)).fold(0.0, f64::max);
        let top = img.px.iter().map(light).fold(0.0, f64::max);
        r.sh.s.app.engine.doc.edit("white", "", |p| { p.color.paper_white = white; Ok(()) }).unwrap();
        r.ready();
        let img = r.frame();
        let over = img.px.iter().filter(|p| light(p) > white as f64 * 1.005).count() as f64 / img.px.len() as f64 * 100.0;
        let top = if white == 203.0 { top } else { img.px.iter().map(light).fold(0.0, f64::max) };
        // (with less light for white, more of it lies above)
        let above = |n: f64| img.px.iter().filter(|p| light(p) > n * 1.005).count() as f64 / img.px.len() as f64 * 100.0;
        assert!(over > 3.0 && (white == 203.0 || above(100.0) - above(203.0) > 3.0), "{white}: {over} % above it, {} % above 203", above(203.0));
        let find = |r: &Rig, what: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("scopes/") && n.path.ends_with(what)).map(|n| (n.value.parse::<f64>().unwrap(), n.rect));
        r.until("its light", |r| find(r, "/peak").is_some_and(|x| (x.0 - top).abs() <= 0.02 * top));
        let (n, mark) = find(&r, "/peak").unwrap();
        assert!((n - top).abs() < 0.015 * top, "{n} nits are marked, {top} are there");
        let plot = r.plots("color/")[0].1;
        let m = sc::margins(sc::Scope::Waveform);
        let (y0, h) = (plot.y + m[1], plot.h - m[1] - m[3]);
        let want = y0 + sc::waveform_y(&ScopeStyle::default(), pn_color::nits_to_pq(top)) * h;
        assert!((mark.cy() - want).abs() < 2.0, "{} for {want}", mark.cy());
        let (told, _) = find(&r, "/above_white").unwrap();
        assert!((told - over).abs() < 0.3, "{told} % for {over} %");
    }
    let mut r = Rig::new(1728.0, 1117.0);
    r.set(json!({"count": 1, "kinds": ["waveform"]}));
    r.ready();
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.contains("scopes/") && (n.path.ends_with("/peak") || n.path.ends_with("/above_white"))));
}
/// scope-waveform, full resolution: the scopes measure every pixel of the timeline, however small the viewer is. One line of a single pixel in a picture of UHD
/// has its trace with it and not without; a level is told in IRE where that is the scale. By the menu, and as agents do it.
#[test]
fn every_pixel_of_the_timeline_is_measured_when_that_is_chosen() {
    let dir = std::env::temp_dir().join(format!("pounce-full-scopes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (3840u32, 2160u32);
    let px = (0..h).flat_map(|_| (0..w).map(|x| if x == 2001 { [0.9, 0.9, 0.9, 1.0] } else { [0.3, 0.3, 0.3, 1.0] })).collect();
    let file = dir.join("line.png");
    pn_media::save_image(&file, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let mut r = Rig::with(1728.0, 1117.0, Persist::default(), p);
    let app = r.sh.s.app.clone();
    let ok = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    ok("media_import", json!({"paths": [file]}));
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h]}));
    ok("place", json!({"source": {"media": "media:1", "duration": "4"}, "mode": "append"}));
    r.sh.s.page = Page::Color;
    r.set(json!({"count": 1, "kinds": ["waveform"], "graticule": "none", "intensity": 8, "scale": "ire"}));
    r.ready();
    // places of the plot between 85 and 95 that are lit
    let lit = |r: &mut Rig| -> usize {
        let a = r.plots("color/")[0].1;
        let m = sc::margins(sc::Scope::Waveform);
        let (y0, ph) = (a.y + m[1], a.h - m[1] - m[3]);
        let at = |v: f64| (y0 + sc::waveform_y(&ScopeStyle::default(), v) * ph) as u32;
        let (px, full) = (r.h.pixels().unwrap(), r.h.pixel_size().0);
        let on = |x: u32, y: u32| px[((y * full + x) * 4) as usize] > 60;
        ((a.x + m[0]) as u32 + 2..(a.r() - m[2]) as u32 - 2).filter(|x| (at(0.95)..at(0.85)).any(|y| on(*x, y))).count()
    };
    let size = |r: &Rig| r.sh.s.app.engine.playback.view().w;
    assert!(size(&r) < w / 2 && lit(&mut r) == 0, "the viewer is {} wide, {} columns show the line", size(&r), lit(&mut r));
    // by the menu of the panel
    r.run("click scopes/tools/scopes.options\nwait 0.3");
    let item = r.h.tree().nodes.iter().find(|n| n.label == "Full resolution").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {item}\nwait 0.3"));
    r.until("the whole picture", |r| size(r) == w);
    r.ready();
    r.until("its trace", |r| (1..=3).contains(&lit(r)));
    assert_eq!(r.set(json!({}))["full"], true);
    // and away: the viewer needs no more than it shows
    r.set(json!({"full": false}));
    r.until("the smaller picture", |r| size(r) < w / 2);
    r.ready();
    r.until("no trace", |r| lit(r) == 0);
    // what stands at nine tenths of the signal is 90 IRE
    r.set(json!({"lines": [0.9]}));
    let line = r.h.tree().nodes.iter().find(|n| n.path.contains("scopes/") && n.label == "Reference lines").map(|n| n.value.clone());
    assert_eq!(line.as_deref(), Some("90.0 IRE"));
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}
#[test]
fn what_is_chosen_is_there_after_a_restart() {
    let mut r = Rig::new(1728.0, 1117.0);
    r.ready();
    // by the menu of the panel
    r.run("click scopes/tools/scopes.options\nwait 0.3");
    let d = r.h.dump();
    for name in ["Number of scopes", "Scale", "Graticule", "Colour traces", "Low-pass", "Full resolution", "Qualifier focus", "Reference lines"] {
        assert!(d.contains(name), "{name}\n{d}");
    }
    r.run("key escape");
    r.set(json!({
        "count": 4, "kinds": ["histogram", "waveform", "vectorscope_hls", "cie1976"], "intensity": 2.5, "scale": "code10", "graticule": "main",
        "low_pass": true, "full": true, "focus": false, "colorize": false, "lines": [0.1, 0.9], "place": "window",
    }));
    r.ready();
    // zoom: a pinch over the waveform, then the vectorscope
    r.run("pinch scopes/1/plot 1.0\nwait 0.3\npinch scopes/2/plot 0.5\nwait 0.3");
    let zoom = |r: &Rig| pn_views::scopes::setup(&r.h.ui).zoom;
    let was = zoom(&r);
    assert!(was[1][1] > 1.2 && was[2][0] > 1.2, "{was:?}");
    let state = r.set(json!({}));
    assert_eq!(
        (&state["count"], &state["kinds"][1], &state["place"], &state["low_pass"], &state["focus"]),
        (&json!(4), &json!("waveform"), &json!("window"), &json!(true), &json!(false)),
        "{state}"
    );
    // docked somewhere else
    pn_views::layout::move_to(&mut r.h.ui, Page::Color, pn_views::layout::PanelId::Scopes, "CO7");
    r.step(4);
    let place = |r: &Rig| r.sh.s.win.rects.iter().find(|x| x.0.id() == "scopes").map(|x| x.1);
    let at = place(&r).unwrap();
    let windows = |r: &mut Rig| r.h.platform().windows.iter().map(|w| w.key.clone()).collect::<Vec<_>>();
    assert_eq!(windows(&mut r), ["second"]);

    let mut r = r.restart();
    r.ready();
    assert_eq!(place(&r), Some(at), "docked where it was");
    assert_eq!(windows(&mut r), ["second"], "the window is open again");
    assert_eq!(r.sh.s.win.second.map(|l| l.id()), Some("scopes"));
    assert_eq!(r.set(json!({})), state);
    assert_eq!(zoom(&r), was, "nor does drawing it change the zoom");
    // gone from the window, by the command
    assert!(r.h.ui.cmds.is_on("scope.window"));
    r.run("command scope.window");
    assert_eq!(windows(&mut r), Vec::<String>::new());
    assert!(!r.h.ui.cmds.is_on("scope.window"));
    let mut r = r.restart();
    assert_eq!(windows(&mut r), Vec::<String>::new());
}
/// What an earlier version kept (four places, none of the new settings) is read as it was.
#[test]
fn settings_of_earlier_versions_are_kept() {
    let mut p = Persist::default();
    p.set("scopes", r#"{"cells":["cie1931","waveform","histogram","vectorscope"],"count":2,"intensity":3.0,"scale":"nits","colorize":false,"only_75":true,"bright_only":false,"cie_fill":true,"refs":true,"lines":[0.2]}"#);
    let mut r = Rig::with(1728.0, 1117.0, p, project());
    let s = r.set(json!({}));
    assert_eq!((&s["kinds"][0], &s["kinds"][3], &s["count"], &s["scale"], &s["only75"], &s["refs"]), (&json!("cie1931"), &json!("vectorscope"), &json!(2), &json!("nits"), &json!(true), &json!(true)), "{s}");
    let kinds: BTreeSet<String> = s["kinds"].as_array().unwrap().iter().map(|k| k.to_string()).collect();
    assert_eq!(kinds.len(), 9, "{s}");
    assert_eq!((&s["focus"], &s["low_pass"], &s["graticule"]), (&json!(true), &json!(false), &json!("all")));
}
#[test]
fn agents_are_told_what_the_scopes_take() {
    let mut r = Rig::new(1728.0, 1117.0);
    let before = r.set(json!({}));
    for (v, says) in [
        (json!({"count": 3}), "9"),
        (json!({"kinds": ["waveform", "radar"]}), "radar"),
        (json!({"kinds": []}), "1 to 9"),
        (json!({"intensity": 9}), "0.1 to 8"),
        (json!({"scale": "volts"}), "ire"),
        (json!({"low_pass": "a bit"}), "true or false"),
        (json!({"lines": [3]}), "lines"),
        (json!({"place": "ceiling"}), "docked"),
        (json!({"colour": true}), "colorize"),
    ] {
        let e = format!("{:#}", r.control(v.clone()).unwrap_err());
        assert!(e.contains(says), "{v}: {e}");
    }
    assert_eq!(r.set(json!({})), before, "what is refused changes nothing");
    // through the tool itself
    let app = r.sh.s.app.clone();
    *app.ui.write() = Some(r.sh.host.clone());
    let a = app.clone();
    let agent = std::thread::spawn(move || a.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "ui_control", json!({"op": "scopes", "values": {"count": 9, "low_pass": true}})));
    r.until("the answer", |_| agent.is_finished());
    let o = agent.join().unwrap().unwrap().json;
    assert_eq!((&o["count"], &o["low_pass"], &o["shown"]), (&json!(9), &json!(true), &o["shown"]), "{o}");
    r.step(2);
    assert_eq!(r.plots("color/").len(), 9);
    *app.ui.write() = None;
}
/// Qualifier focus: where the pixel under the pointer lies in every scope, the mean of 3 x 3 while an eyedropper is out.
#[test]
fn the_pixel_under_the_pointer_is_in_every_scope() {
    let mut r = Rig::new(1728.0, 1117.0);
    r.set(json!({"count": 9}));
    r.ready();
    assert!((0..9).all(|i| r.rings(i).is_empty()), "nothing is pointed at");
    let img = r.frame();
    let pic = r.rect("viewer/program");
    let kinds = pn_views::scopes::setup(&r.h.ui).cells;
    // the edge between two bars is not where the pointer is
    for (fx, fy) in [(0.07f32, 0.2f32), (0.5, 0.3), (0.93, 0.2)] {
        r.run(&format!("mouse {} {}", pic.x + fx * pic.w, pic.y + fy * pic.h));
        r.until("the rings", |r| (0..9).all(|i| !r.rings(i).is_empty()));
        r.draw(6);
        let (x, y) = ((fx * img.w as f32) as u32, (fy * img.h as f32) as u32);
        let c = img.px[(y * img.w + x) as usize];
        for (i, k) in kinds.iter().enumerate() {
            let a = r.plots("color/")[i].1;
            let m = sc::margins(*k);
            let plot = rect(a.x + m[0], a.y + m[1], a.w - m[0] - m[2], a.h - m[1] - m[3]);
            let st = ScopeStyle { scale_factor: 1.0, ..Default::default() };
            let want = sc::locate(*k, &st, pn_color::space("rec709-g24"), 100.0, [c[0], c[1], c[2]].map(|v| v as f64), fx, plot.w, plot.h);
            let got = r.rings(i);
            let inside = want.iter().filter(|q| (-0.02..=1.02).contains(&q[0]) && (-0.02..=1.02).contains(&q[1])).count();
            assert!(got.len() >= inside.min(1) && got.len() <= want.len(), "{k:?}: {got:?} {want:?}");
            for g in &got {
                assert!(want.iter().any(|w| (w[0] - g[0]).abs() < 0.02 && (w[1] - g[1]).abs() < 0.02), "{k:?} at {fx},{fy}: {g:?} is none of {want:?}");
            }
        }
    }
    // off: none; and back
    r.set(json!({"focus": false}));
    assert!((0..9).all(|i| r.rings(i).is_empty()));
    r.set(json!({"focus": true}));
    r.until("again", |r| (0..9).all(|i| !r.rings(i).is_empty()));
    // an eyedropper takes 3 x 3 pixels: on the edge of two bars the ring lies between them
    let edge = (1..img.w).find(|x| (0..3).any(|c| (img.px[(img.h / 5 * img.w + x) as usize][c] - img.px[(img.h / 5 * img.w + x - 1) as usize][c]).abs() > 0.1)).unwrap();
    r.set(json!({"kinds": ["waveform"], "count": 1}));
    r.run(&format!("mouse {} {}", pic.x + (edge as f32 + 0.5) / img.w as f32 * pic.w, pic.y + 0.2 * pic.h + 0.5));
    r.until("the ring", |r| !r.rings(0).is_empty());
    r.draw(6);
    let one = r.rings(0)[0];
    r.sh.s.pick.armed = Some(Default::default());
    r.draw(8);
    let nine = r.rings(0)[0];
    assert!((one[1] - nine[1]).abs() > 0.01, "{one:?} {nine:?}");
    r.sh.s.pick.armed = None;
}

/// The numbers of a row of the readout.
fn row(r: &Rig, name: &str) -> Vec<f64> {
    let Some(n) = r.h.tree().find("readout") else { return vec![] };
    let Some(row) = n.label.split("; ").find(|x| x.starts_with(name)) else { return vec![] };
    row[name.len()..].replace('\u{2212}', "-").replace(['\u{b0}', '\u{b7}'], " ").split_whitespace().filter_map(|x| x.parse().ok()).collect()
}
/// A still of four patches on the timeline, graded a stop down.
fn patches(dir: &std::path::Path) -> (Rig, pn_media::Image) {
    const COLORS: [[f32; 3]; 4] = [[0.8, 0.2, 0.1], [0.1, 0.6, 0.3], [0.25, 0.3, 0.9], [0.5, 0.5, 0.5]];
    let px = (0..180u32).flat_map(|_| (0..320u32).map(|x| COLORS[(x / 80) as usize])).map(|c| [c[0], c[1], c[2], 1.0].map(|v| (v * 65535.0).round() / 65535.0)).collect();
    let img = pn_media::Image { w: 320, h: 180, px, color_space: "srgb".into() };
    std::fs::create_dir_all(dir).unwrap();
    let file = dir.join("patches.png");
    pn_media::save_image(&file, &img, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let mut r = Rig::with(1728.0, 1117.0, Persist::default(), p);
    let app = r.sh.s.app.clone();
    let ok = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    ok("media_import", json!({"paths": [file]}));
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let o = ok("place", json!({"source": {"media": "media:1", "duration": "4"}, "mode": "append"}));
    let c = o["video"][0].as_str().unwrap().trim_start_matches("clip:").to_string();
    ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": -1.0}}));
    r.sh.s.page = Page::Color;
    r.ready();
    (r, img)
}
#[test]
fn the_readout_reads_both_sides_and_an_area() {
    let dir = std::env::temp_dir().join(format!("pounce-readout-{}", std::process::id()));
    let (mut r, file) = patches(&dir);
    // what is chosen in the viewer's options
    r.run("click viewer/overlays\nwait 0.3");
    let d = r.h.dump();
    assert!(d.contains("Pixel readout") && d.contains("Area") && d.contains("Source"), "{d}");
    r.run("key escape");
    r.sh.s.viewer.probe = true;
    let pic = r.rect("viewer/program");
    let img = r.frame();
    let (w, h) = (img.w as f32, img.h as f32);
    let point = |r: &mut Rig, x: f32, y: f32| {
        // (every frame is drawn: the readout is asked for once)
        r.h.mouse_move(pic.x + x / w * pic.w, pic.y + y / h * pic.h);
        r.draw(6);
    };
    let mean = |i: &pn_media::Image, x: u32, y: u32, k: u32, c: usize| -> f64 {
        let v: Vec<f64> = (y - k..=y + k).flat_map(|b| (x - k..=x + k).map(move |a| (b * i.w + a) as usize)).map(|j| i.px[j][c] as f64).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    // in frame pixels: inside a patch, on the edge of two
    let edge = img.w / 4;
    for (x, y, k) in [(img.w / 8, img.h / 3, 0u32), (edge, img.h / 2, 0), (edge, img.h / 2, 2), (edge - 3, img.h / 2, 8)] {
        r.sh.s.viewer.probe_radius = k;
        r.sh.s.viewer.probe_side = pn_views::viewer::state::Side::Output;
        point(&mut r, x as f32 + 0.5, y as f32 + 0.5);
        r.until("output", |r| row(r, "10 bit").len() == 3);
        let got = row(&r, "10 bit");
        for c in 0..3 {
            let want = mean(&img, x, y, k, c) * 1023.0;
            assert!((got[c] - want).abs() <= 1.0, "{x},{y} {k} channel {c}: {got:?} instead of {want}");
        }
        assert_eq!(row(&r, "HSL").len(), 3, "{}", r.h.tree().find("readout").unwrap().label);
        // the same place of the recording
        r.sh.s.viewer.probe_side = pn_views::viewer::state::Side::Source;
        r.until("source", |r| r.h.tree().find("readout").is_some_and(|n| n.label.contains("Source") && n.label.contains("10 bit")));
        let got = row(&r, "10 bit");
        // (the frame on the screen may be larger than the file)
        let at = |v: u32, of: u32, n: u32| ((v as f32 + 0.5) / of as f32 * n as f32) as u32;
        let (fx, fy) = (at(x, img.w, file.w), at(y, img.h, file.h));
        if k == 0 && x != edge {
            for c in 0..3 {
                let want = mean(&file, fx, fy, 0, c) * 1023.0;
                assert!((got[c] - want).abs() <= 1.0, "source {x},{y} channel {c}: {got:?} instead of {want}");
            }
        }
        assert!(r.h.tree().find("readout").unwrap().label.contains("sRGB"), "{}", r.h.tree().find("readout").unwrap().label);
    }
    // the area is kept with the viewer, a size and a side are chosen in the options
    assert_eq!(r.sh.s.viewer.probe_radius, 8);
    // beside the picture there is nothing to read; while playing the source side waits
    r.run("command play.toggle");
    r.step(3);
    let x = r.rect("viewer/program");
    r.run(&format!("mouse {} {}", x.cx(), x.cy()));
    r.until("it says so", |r| r.h.tree().find("readout").is_some_and(|n| n.label.contains("when playback stops")));
    r.run("command play.toggle");
    let _ = std::fs::remove_dir_all(&dir);
}
