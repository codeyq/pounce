//! The Color page driven by the pointer and the keyboard: what a control shows, what the project holds and what the picture does agree; one
//! gesture is one undo step; several clips move together; keyframes; nodes, versions, shots, scopes; cost of a frame.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_ui::core::Event;
use pn_ui::prelude::{EditPhase, Headless, MouseButton, puck_to_rgb};
use pn_views::{Kind, Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

const CLIPS: [Id; 3] = [51, 52, 53];
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        Rig::sized(1728.0, 1117.0)
    }
    fn sized(w: f32, hgt: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let clips = CLIPS
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let mut c = Clip { id: *id, name: format!("Shot {}", i + 1), kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * 2 * i as i64, dur: Time::SECOND * 2, ..Default::default() };
                let s = schemas::generator("solid").unwrap();
                c.gen_params.set(s, s.defs[0].id, [0.4, 0.4, 0.4, 1.0], None).unwrap();
                Arc::new(c)
            })
            .collect();
        let v = Track { id: 5, clips, ..Default::default() };
        let id = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        p.active_sequence = id;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(w, hgt, 1.0), _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIPS[0]), None);
        r.step(4);
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    /// Types a value into a number field.
    fn typed(&mut self, path: &str, v: f32) {
        self.run(&format!("dblclick {path}\nkey cmd+a\ntype {v}\nkey enter"));
    }
    /// Lets background work finish: frames, histograms, pictures.
    fn wait(&mut self, secs: f64) {
        let t = std::time::Instant::now();
        while t.elapsed().as_secs_f64() < secs {
            self.step(1);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn clip(&self, i: usize) -> ClipRef {
        self.p().active().unwrap().clip(CLIPS[i]).unwrap().clone()
    }
    fn node(&self, i: usize) -> Node {
        self.clip(i).grade.as_ref().map(|g| g.nodes[0].clone()).unwrap_or_default()
    }
    fn val(&self, i: usize, id: &str) -> [f32; 4] {
        self.node(i).params.value(schemas::node(), id, Time::ZERO)
    }
    fn undo_steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let r = self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        self.step(2);
        r
    }
    fn call_err(&mut self, tool: &str, a: Value) {
        assert!(self.sh.s.app.call(&Ctx::none(), tool, a).is_err());
    }
    fn pixel(&self) -> [f32; 3] {
        let p = self.p();
        let q = p.active().unwrap().clone();
        let img = self.sh.s.app.engine.render_frame(&q, Time::ZERO, &RenderOpts::new(64, 36)).unwrap();
        let c = img.px[18 * 64 + 32];
        [c[0], c[1], c[2]]
    }
    /// A press alone, without the frame that shows the pointer there before.
    fn press(&mut self, x: f32, y: f32) {
        self.h.event(Event::MouseDown { pos: vec2(x, y), button: MouseButton::Left, clicks: 1 });
        self.step(1);
    }
    /// A click and a press at another place that come in the same frame.
    fn click_and_press(&mut self, a: Vec2, b: Vec2) {
        let button = MouseButton::Left;
        self.h.event(Event::MouseMove { pos: a, delta: vec2(0.0, 0.0) });
        self.h.event(Event::MouseDown { pos: a, button, clicks: 1 });
        self.h.event(Event::MouseUp { pos: a, button });
        self.h.event(Event::MouseMove { pos: b, delta: b - a });
        self.h.event(Event::MouseDown { pos: b, button, clicks: 1 });
        self.step(1);
    }
    /// Automation node by the end of its path.
    fn rect(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path}\n{}", self.h.dump())).rect
    }
}
fn near(a: f32, b: f32, tol: f32, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} instead of {b}");
}
#[test]
fn wheel_position_value_and_pixel_agree() {
    let mut r = Rig::new();
    let before = r.pixel();
    let d = r.rect("inspector/gain/puck");
    let n0 = r.undo_steps();
    // the puck follows the pointer at a sixth of its way; the script moves it right and up
    r.run("drag inspector/gain/puck 24 -12 6");
    assert_eq!(r.undo_steps(), n0 + 1, "one gesture is one step");
    let v = r.val(0, "gain");
    let sum = v[0] + v[1] + v[2];
    near(sum, 3.0, 0.02, "chroma does not move brightness");
    assert!(v[..3].iter().any(|x| (x - 1.0).abs() > 0.01), "{v:?}");
    near(v[3], 1.0, 1e-6, "master");
    // the readouts show the value of the project, the picture is the value
    let shown: f32 = r.h.tree().find("inspector/gain/R").unwrap().value.parse().unwrap();
    near(shown, v[0], 0.0006, "readout");
    let px = r.pixel();
    for c in 0..3 {
        near(px[c], before[c] * v[c], 0.003, "pixel");
    }
    // the puck is drawn where the value says
    let rad = d.w * 0.5;
    let puck = pn_ui::widgets::rgb_to_puck([v[0] - 1.0, v[1] - 1.0, v[2] - 1.0], 0.60);
    let back = puck_to_rgb(puck.x, puck.y, 0.60);
    for c in 0..3 {
        near(back[c], v[c] - 1.0, 1e-4, "position ↔ value");
    }
    assert!(puck.x.abs() <= 1.0 && rad > 40.0);
    r.run("key cmd+z");
    assert_eq!(r.val(0, "gain"), [1.0; 4], "undo takes the whole gesture back");
}
#[test]
fn master_dial_and_typed_values_reach_the_picture() {
    let mut r = Rig::new();
    let before = r.pixel();
    r.typed("inspector/gain/Y", 1.5);
    near(r.val(0, "gain")[3], 1.5, 1e-6, "typed master");
    let px = r.pixel();
    near(px[1], before[1] * 1.5, 0.003, "pixel × 1.5");
    r.typed("inspector/gain/R", 0.5);
    let v = r.val(0, "gain");
    assert_eq!((v[0], v[1], v[2], v[3]), (0.5, 1.0, 1.0, 1.5), "one component");
    near(r.pixel()[0], before[0] * 0.75, 0.003, "red");
    let n = r.undo_steps();
    r.run("drag inspector/offset/dial 40 0 5");
    assert!(r.val(0, "offset")[3] > 0.01, "{:?}", r.val(0, "offset"));
    assert_eq!(r.undo_steps(), n + 1);
    // Esc during a drag takes it back without a step
    r.run("press inspector/offset/dial\nmouse 600 1000\nkey escape\nrelease");
    assert_eq!(r.undo_steps(), n + 1);
}
#[test]
fn strips_of_all_tabs_edit_their_parameters() {
    let mut r = Rig::new();
    let mut was = r.pixel();
    // (typed as the strip shows it, kept as the node keeps it: contrast and saturation are how much more or less, G-52a)
    for (path, id, typed, v) in [("top/exposure", "exposure", -0.75, -0.75), ("top/contrast", "contrast", 20.0, 1.2), ("top/temp", "temp", -12.0, -12.0), ("bottom/saturation", "saturation", -20.0, 0.8), ("bottom/shadows", "shadows", 20.0, 20.0)] {
        r.typed(&format!("inspector/{path}/value"), typed);
        near(r.val(0, id)[0], v, 1e-4, id);
        // what the picture of a grey of code 0.4 does (gamma 2.4, formulas in color-spaces.md 9.4)
        let px = r.pixel();
        let grey = 0.18f32.powf(1.0 / 2.4);
        match id {
            "exposure" => (0..3).for_each(|c| near(px[c], was[c] * (-0.75f32 / 2.4).exp2(), 0.003, id)),
            "contrast" => (0..3).for_each(|c| near(px[c], (was[c] - grey) * 1.2 + grey, 0.003, id)),
            "temp" => assert!(px[2] > px[1] + 0.005 && px[1] > px[0] + 0.005, "colder: {px:?}"),
            "saturation" => assert!(px[2] - px[0] < (was[2] - was[0]) * 0.85, "{was:?} to {px:?}"),
            _ => (0..3).for_each(|c| assert!(px[c] > was[c] + 1e-4, "shadows: {was:?} to {px:?}")),
        }
        was = px;
    }
    r.run("click inspector/tabs/log");
    r.typed("inspector/log_mid/Y", 0.1);
    near(r.val(0, "log_mid")[3], 0.1, 1e-5, "log wheel");
    r.run("click inspector/tabs/hdr\ndrag inspector/hdr_dark/dial 30 0 4");
    assert!(r.val(0, "hdr_dark")[2] > 0.0);
    r.run("click inspector/tools/zones");
    let lim = r.val(0, "hdr_ranges")[1];
    r.run("drag limit.1/hdr_ranges/handle 20 0 4");
    assert!(r.val(0, "hdr_ranges")[1] > lim, "limit dragged: {:?}", r.val(0, "hdr_ranges"));
    r.run("key escape\nclick inspector/tabs/bars\nclick inspector/tabs/mixer");
    let t = r.h.dump();
    assert!(t.contains("mix_r"), "{t}");
}
/// key-curves, zoom: a pinch over the rows of the keyframes spreads them about the pointer; the Fit button has all of them in the panel again, where they were.
#[test]
fn keyframes_are_zoomed_and_fitted() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": {"keys": [{"t": 0, "v": 0}, {"t": 0.5, "v": 1}, {"t": 1.5, "v": 0.2}]}}}));
    // the panel is of the Edit page
    r.run("command page.edit");
    r.sh.s.click(Obj::Clip(CLIPS[0]), None);
    r.run("command panel.keyframes\nwait 0.3");
    let keys = |r: &Rig| -> Vec<f32> {
        let mut v: Vec<f32> = r.h.tree().nodes.iter().filter(|n| n.path.contains("keyframes/body/keys/rows/") && n.path.contains(".exposure@") && n.role == pn_ui::prelude::Role::Key).map(|n| n.rect.cx()).collect();
        v.sort_by(f32::total_cmp);
        v
    };
    let was = keys(&r);
    assert_eq!(was.len(), 3, "{}", r.h.dump());
    let body = r.h.tree().nodes.iter().find(|n| n.path.ends_with("keyframes/body/keys")).map(|n| n.rect).unwrap();
    assert!(was.iter().all(|x| *x > body.x && *x < body.r()), "{was:?} in {body:?}");
    // the two seconds of the clip are in it, whatever width the panel had when it opened
    let second = (was[2] - was[1]).max(1.0);
    assert!(was[0] + 2.0 * second < body.r(), "{second} a second from {} in {body:?}", was[0]);
    // an even scale of time: a second is twice half a second
    assert!(((was[2] - was[1]) / (was[1] - was[0]) - 2.0).abs() < 0.05, "{was:?}");
    let middle = r.h.tree().nodes.iter().find(|n| n.path.contains("keyframes/body/keys/rows/") && n.path.contains(".exposure@") && (n.rect.cx() - was[1]).abs() < 0.5).map(|n| n.path.clone()).unwrap();
    r.run(&format!("pinch {middle} 0.1"));
    let wide = keys(&r);
    assert!(wide.len() == 3 && (wide[1] - was[1]).abs() < 1.0, "about the pointer: {was:?} became {wide:?}");
    assert!([0, 2].iter().all(|i| ((wide[*i] - wide[1]) / (was[*i] - was[1]) - 1.1).abs() < 0.03), "by a tenth: {was:?} became {wide:?}");
    let fit = r.h.tree().nodes.iter().find(|n| n.path.contains("keyframes/") && n.label == pn_ui::i18n::tr("keys.fit").text).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {fit}"));
    let back = keys(&r);
    assert!(back.len() == 3 && back.iter().zip(&was).all(|(a, b)| (a - b).abs() < 1.5), "{was:?} and {back:?}");
}
/// The three buttons under the toggles of the RGB mixer exchange two outputs, of every target node; in black and white they say why not.
#[test]
fn rows_of_the_mixer_are_swapped_by_their_buttons() {
    let mut r = Rig::new();
    r.run("click inspector/tabs/mixer");
    for (id, rows) in [("channels.swapRG", ["mix_g", "mix_r", "mix_b"]), ("channels.swapGB", ["mix_r", "mix_b", "mix_g"]), ("channels.swapRB", ["mix_b", "mix_g", "mix_r"])] {
        r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"mix_r": [0.9, 0.1, 0], "mix_g": [0, 0.8, 0.2], "mix_b": [0.3, 0, 0.7]}}));
        r.step(2);
        let was = ["mix_r", "mix_g", "mix_b"].map(|x| r.val(0, x));
        let steps = r.undo_steps();
        r.run(&format!("click inspector/{id}"));
        let (now, want) = (["mix_r", "mix_g", "mix_b"].map(|x| r.val(0, x)), rows.map(|x| was[["mix_r", "mix_g", "mix_b"].iter().position(|y| *y == x).unwrap()]));
        assert_eq!((now, r.undo_steps()), (want, steps + 1), "{id}");
    }
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"mix_mono": true}}));
    r.step(3);
    assert_eq!(r.h.ui.cmds.reason("channels.swapRG"), Some(pn_ui::i18n::tr("grade.one_row").text));
}
#[test]
fn keyframes_through_the_diamond() {
    let mut r = Rig::new();
    r.run("click inspector/gain/key");
    assert!(r.node(0).params.animated("gain"));
    r.sh.s.playback().seek(Time::SECOND, false);
    r.step(6);
    r.typed("inspector/gain/Y", 2.0);
    let n = r.node(0);
    let keys = n.params.keys("gain").unwrap();
    assert_eq!(keys.len(), 2, "a change at another time is a key: {keys:?}");
    near(n.params.value(schemas::node(), "gain", Time::SECOND / 2)[3], 1.5, 0.05, "between");
    r.run("key cmd+z\nkey cmd+z");
    assert!(!r.node(0).params.animated("gain"));
}
#[test]
fn several_clips_move_together() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": 0.5}}));
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[1]), "values": {"exposure": 1.0}}));
    r.sh.s.click(Obj::Clip(CLIPS[0]), None);
    r.sh.s.sel.add(Obj::Clip(CLIPS[1]));
    r.sh.s.hold();
    r.step(3);
    let n = r.undo_steps();
    r.run("drag inspector/top/exposure/value 30 0 5");
    let (a, b) = (r.val(0, "exposure")[0], r.val(1, "exposure")[0]);
    assert!(a > 0.5, "{a}");
    near(b - a, 0.5, 1e-3, "the difference stays");
    assert_eq!(r.undo_steps(), n + 1);
    r.typed("inspector/top/exposure/value", 0.2);
    near(r.val(0, "exposure")[0], 0.2, 1e-5, "typed");
    near(r.val(1, "exposure")[0], 0.2, 1e-5, "typed for both");
    // one component of a wheel leaves the others of each clip alone
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[1]), "values": {"gain": [1.0, 1.3, 1.0, 1.0]}}));
    r.typed("inspector/gain/R", 0.9);
    assert_eq!(r.val(1, "gain"), [0.9, 1.3, 1.0, 1.0]);
}
#[test]
fn curves_are_drawn_with_the_pointer() {
    let mut r = Rig::new();
    let c = r.rect("secondary/curves/curves");
    let (x, y) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    let n = r.undo_steps();
    r.run(&format!("mods alt\ndown {x} {y}\nup {x} {y}\nmods"));
    let pts = r.node(0).curves.y.clone();
    assert!(pts.len() >= 3, "a point on the path: {pts:?}");
    assert_eq!(r.undo_steps(), n + 1);
    let p = r.sh.s.sub.to_vec();
    assert!(matches!(p.first(), Some(Obj::Point(..))), "{p:?}");
    r.run("key backspace");
    let h: Vec<String> = r.sh.s.app.engine.doc.history().iter().map(|x| format!("{x:?}")).collect();
    assert!(r.node(0).curves.y.len() < pts.len(), "{:?} {:?} {h:#?}", r.node(0).curves.y, r.sh.s.sub.to_vec());
    // the hue curves have their own points, kept with the node
    r.run("click secondary/tabs/hue");
    let c = r.rect("secondary/hue/hue");
    let (x, y) = (c.x + c.w * 0.3, c.y + c.h * 0.5);
    r.run(&format!("mods alt\ndown {x} {y}\nup {x} {y}\nmods"));
    r.run("drag secondary/hue/hue/hue_hue.0 0 -30 5");
    let pts = r.node(0).curves.hue_hue.clone();
    assert!(pts.iter().any(|p| p[1] > 0.55), "{pts:?}");
    // a preset adds a point on the path
    r.run("click secondary/hue/presets/B");
    assert!(r.node(0).curves.hue_hue.len() > pts.len());
}
/// What a hand does to a curve: press on the line and pull. Nothing else is needed.
#[test]
fn a_curve_is_pulled_by_its_line() {
    let mut r = Rig::new();
    let c = r.rect("secondary/curves/curves");
    // the neutral line runs from the lower left to the upper right corner of the square
    let on = |f: f32| (c.x + c.w * f, c.y + c.h * (1.0 - f));
    let at = |r: &Rig, x: f32| r.node(0).curves.y.iter().copied().find(|p| (p[0] - x).abs() < 0.06);
    // the middle, upwards: one point, one step
    let n = r.undo_steps();
    let (x, y) = on(0.5);
    r.run(&format!("down {x} {y}\nmouse {x} {}\nmouse {x} {}\nup {x} {}", y - 20.0, y - 40.0, y - 40.0));
    let p = at(&r, 0.5).unwrap_or_else(|| panic!("{:?}", r.node(0).curves.y));
    assert!(p[1] > 0.55, "the line followed the pointer: {p:?}");
    assert_eq!(r.undo_steps(), n + 1, "one step");
    assert!(matches!(r.sh.s.sub.to_vec().first(), Some(Obj::Point(..))), "the new point is the subject");
    // and down again by the same point
    r.run(&format!("down {x} {}\nmouse {x} {}\nup {x} {}", y - 40.0, y + 10.0, y + 10.0));
    assert!(at(&r, 0.5).unwrap()[1] < 0.5, "{:?}", r.node(0).curves.y);
    let pts = r.node(0).curves.y.clone();
    // Esc takes the gesture back, the point too
    let (x, y) = on(0.25);
    r.run(&format!("down {x} {y}\nmouse {x} {}\nkey escape\nup {x} {}", y - 30.0, y - 30.0));
    assert_eq!(r.node(0).curves.y, pts, "taken back");
    // a click changes nothing: only a pull does
    let (steps, curve) = (r.undo_steps(), r.node(0).curves.y.clone());
    r.run(&format!("down {x} {y}\nup {x} {y}"));
    assert_eq!((r.undo_steps(), r.node(0).curves.y.clone()), (steps, curve), "a click is no edit");
    // off the line it is the marquee: nothing is made
    let before = r.node(0).curves.y.clone();
    let (x, y) = (c.x + c.w * 0.15, c.y + c.h * 0.15);
    r.run(&format!("down {x} {y}\nmouse {} {}\nup {} {}", x + 20.0, y + 10.0, x + 20.0, y + 10.0));
    assert_eq!(r.node(0).curves.y, before, "empty area makes no point");
}
/// Colour is rationed on this page (2.1, rule 4): what says that the grades are off has not more than its share of the window, and no pixel of
/// the picture, which is grey here with the bypass and without.
#[test]
fn the_bypass_takes_little_colour_and_nothing_of_the_picture() {
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        let mut r = Rig::sized(w, h);
        r.wait(1.0);
        let b = r.rect("viewer/program");
        let coloured = |r: &mut Rig| {
            let (px, pw) = (r.h.pixels().unwrap(), r.h.pixel_size().0 as usize);
            let all: Vec<bool> = px.chunks_exact(4).map(|c| c[..3].iter().max().unwrap() - c[..3].iter().min().unwrap() > 24).collect();
            let inside = |i: usize| b.contains(vec2((i % pw) as f32 + 0.5, (i / pw) as f32 + 0.5));
            let picture = all.iter().enumerate().filter(|x| *x.1 && inside(x.0)).count();
            (all, picture)
        };
        let (without, _) = coloured(&mut r);
        r.sh.s.toggles.bypass = true;
        r.wait(0.5);
        let (with, picture) = coloured(&mut r);
        assert_eq!(picture, 0, "{w}x{h}: the line is over the picture");
        let more = with.iter().zip(&without).filter(|(a, b)| **a && !**b).count();
        let share = more as f64 / with.len() as f64;
        assert!(more > 1000 && share <= 0.003, "{w}x{h}: {more} pixels, {:.2} % of the window", share * 100.0);
    }
}
/// What a person changes must be seen: the bypass, which shows none of it, ends by itself and says so.
#[test]
fn an_edit_ends_the_bypass() {
    let mut r = Rig::new();
    r.sh.s.toggles.bypass = true;
    let c = r.rect("secondary/curves/curves");
    let (x, y) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    r.run(&format!("down {x} {y}\nmouse {x} {}\nmouse {x} {}\nup {x} {}", y - 15.0, y - 30.0, y - 30.0));
    assert!(r.node(0).curves.y.len() >= 3);
    assert!(!r.sh.s.toggles.bypass, "the change is shown");
    r.run("wait 0.1");
    assert!(r.sh.s.notices.iter().any(|n| n.text.contains("旁路") || n.text.contains("Bypass")), "and said");
    // a number in the desk does as well
    r.sh.s.toggles.bypass = true;
    r.typed("inspector/gain/R", 0.8);
    assert!(!r.sh.s.toggles.bypass);
    // what the bypass does not hide leaves it alone
    r.sh.s.toggles.bypass = true;
    r.run("key m");
    assert!(r.sh.s.toggles.bypass, "a marker is not a picture");
}
#[test]
fn windows_are_added_changed_and_removed() {
    let mut r = Rig::new();
    r.run("click secondary/tabs/windows\ncommand window.rectangle");
    let w = r.node(0).windows.clone();
    assert_eq!((w.len(), w[0].kind), (1, WindowType::Linear));
    assert!(matches!(r.sh.s.sub.to_vec()[..], [Obj::Window(..)]));
    r.typed("secondary/windows/params/opacity/value", 50.0);
    near(r.node(0).windows[0].params.value(schemas::window(), "opacity", Time::ZERO)[0], 0.5, 1e-4, "opacity");
    r.run("command window.circle\nkey d");
    assert!(r.node(0).windows[1].disabled);
    r.run("key cmd+d");
    assert_eq!(r.node(0).windows.len(), 3);
    r.run("key backspace");
    assert_eq!(r.node(0).windows.len(), 2);
}
/// The five places of sizing on the desk: what is typed is in the object and in the picture, a preset is looked at before it is chosen, what is there goes back.
#[test]
fn sizing_has_five_places() {
    let mut r = Rig::new();
    let q = r.p().active_sequence;
    let size = r.p().active().unwrap().width as f32;
    // (a solid picture: what is moved aside leaves black)
    let plain = r.pixel();
    r.run("click secondary/tabs/sizing");
    let choose = |r: &mut Rig, place: &str| r.run(&format!("click secondary/sizing/place/{place}"));
    let out = |r: &Rig, id: &str| r.p().seq(q).unwrap().sizing.value(schemas::output_sizing(), id, Time::ZERO);
    for (place, path) in [("input", "input_position"), ("edit", "position"), ("node", "position"), ("output", "position")] {
        choose(&mut r, place);
        let n0 = r.sh.s.app.engine.doc.position().0;
        r.typed(&format!("secondary/sizing/sizing/{path}/X"), size);
        assert_eq!(r.sh.s.app.engine.doc.position().0, n0 + 1, "{place}: one step");
        let c = r.clip(0);
        let v = match place {
            "node" => r.val(0, "position"),
            "output" => out(&r, "position"),
            _ => c.video.value(schemas::clip_video(), path, Time::ZERO),
        };
        near(v[0], size, 1.0, place);
        assert!(r.pixel()[0] < 0.01 && plain[0] > 0.2, "{place}: nothing is left in the frame: {:?}", r.pixel());
        r.run("click secondary/sizing/sizing.reset");
        near(r.pixel()[0], plain[0], 1e-3, "what went back is as it was");
        r.run("key cmd+z\nkey cmd+z");
        assert_eq!(r.sh.s.app.engine.doc.position().0, n0, "{place}");
        near(r.pixel()[0], plain[0], 1e-3, place);
    }
    // blanking is of the output, by its presets; a preset is seen while it is lit and changes nothing (G-81)
    choose(&mut r, "output");
    r.run("click secondary/sizing/sizing_preset\nkey down\nwait 0.3");
    assert!(r.sh.s.preview.is_some(), "{}", r.h.dump());
    assert_eq!(out(&r, "blanking"), [0.0; 4]);
    r.run("key escape");
    r.step(4);
    assert!(r.sh.s.preview.is_none());
    r.run("click secondary/sizing/sizing_preset\nkey down\nkey enter");
    let b = out(&r, "blanking");
    let height = r.p().active().unwrap().height as f32;
    assert!((size / (height - b[2] - b[3]) / 2.39 - 1.0).abs() < 2e-3, "{b:?}");
    // a place without blanking has no presets of it
    choose(&mut r, "node");
    let shown = pn_commands::tools::sizing::presets().into_iter().filter(|p| p.fits("node")).count();
    assert!(shown >= 4 && shown < pn_commands::tools::sizing::presets().len());
    // what is there is kept under a name, and is in the list of every place
    r.typed("secondary/sizing/sizing/rotation/value", 30.0);
    r.run("click secondary/sizing/sizing.keep");
    let own: Vec<String> = pn_commands::tools::sizing::presets().into_iter().filter(|p| p.delivered.is_none()).map(|p| p.name).collect();
    assert_eq!(own.len(), 1, "{own:?}");
    // a reference: a still that is compared with
    choose(&mut r, "reference");
    let sh = &mut r.sh;
    let said: Vec<String> = r.h.texts_drawn(&mut |ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect();
    assert!(said.iter().any(|t| t.contains("Choose a still as the reference")), "{said:?}");
    let id = r.call("still", json!({"op": "grab", "clip": format!("clip:{}", CLIPS[0]), "at": "0.5s"}))["id"].as_u64().unwrap();
    r.sh.s.viewer.reference = pn_views::viewer::state::Reference::Still(id);
    r.step(3);
    r.typed("secondary/sizing/sizing/zoom/X", 50.0);
    assert!(r.p().stills[0].sizing.value(schemas::reference_sizing(), "zoom", Time::ZERO)[0] < 0.6, "{:?}", r.p().stills[0].sizing);
}
/// color-dynamics, color-roto: keys of curves, of an outline and of a whole node by command; a pull on what has keys is a key where the playhead is.
#[test]
fn curves_outlines_and_nodes_have_keys() {
    let mut r = Rig::new();
    let at = |r: &mut Rig, s: f64| {
        r.sh.s.playback().seek(Time::from_secs(s), false);
        r.step(4);
    };
    let keys = |r: &Rig, id: &str| r.node(0).params.keys(id).map(|k| k.iter().map(|k| k.t.secs()).collect::<Vec<_>>()).unwrap_or_default();
    // curves: the command makes the key, the next pull makes the next
    let canvas = r.rect("secondary/curves/curves");
    let pull = |r: &mut Rig, to: f32| {
        let (x, y0, y1) = (canvas.cx(), canvas.cy(), canvas.cy() - canvas.h * to);
        r.press(x, y0);
        for k in 1..=6 {
            r.h.mouse_move(x, y0 + (y1 - y0) * k as f32 / 6.0);
            r.step(1);
        }
        r.h.mouse_up(x, y1);
        r.step(4);
    };
    pull(&mut r, 0.2);
    let first = r.node(0).curves.y.clone();
    assert!(first.len() >= 3 && r.node(0).shapes.is_empty(), "{first:?}");
    at(&mut r, 0.0);
    let n = r.undo_steps();
    assert_eq!(r.h.ui.cmds.reason("curve.key"), None);
    r.h.ui.run("curve.key");
    r.step(4);
    assert_eq!((r.undo_steps(), keys(&r, "curve_shape")), (n + 1, vec![0.0]));
    at(&mut r, 1.0);
    r.call("grade", json!({"op": "set_curve", "targets": [format!("node:{}/{}", CLIPS[0], r.node(0).id)], "curve": "y", "points": [[0, 0], [1, 0.5]], "at": "1s"}));
    assert_eq!(keys(&r, "curve_shape"), [0.0, 1.0]);
    // between them: what is there is shown, and pulled into a key of its own
    at(&mut r, 0.48);
    let before = r.node(0).shapes.clone();
    let n = r.undo_steps();
    // (the line runs lower here)
    let now = pn_commands::tools::shape_keys::curves_at(&r.node(0), Time::from_secs(0.48));
    let y = pn_color::eval_curve(&now.y, 0.5, false, 0.5);
    let (x, y0) = (canvas.cx(), canvas.b() - canvas.h * y);
    r.press(x, y0);
    for k in 1..=6 {
        r.h.mouse_move(x, y0 - canvas.h * 0.1 * k as f32 / 6.0);
        r.step(1);
    }
    r.h.mouse_up(x, y0 - canvas.h * 0.1);
    r.step(4);
    assert_eq!((r.undo_steps(), keys(&r, "curve_shape")), (n + 1, vec![0.0, 0.48, 1.0]), "a key of its own, one step: {:?}", r.node(0).shapes.len());
    assert!(r.node(0).shapes[0] == before[0] && r.node(0).shapes[2] == before[1], "the others are as they were");
    let made = pn_color::eval_curve(&r.node(0).shapes[1].y, 0.5, false, 0.5);
    assert!((made - y - 0.1).abs() < 0.03, "{made} {y}");
    r.run("key cmd+z");
    assert_eq!(keys(&r, "curve_shape"), [0.0, 1.0]);
    // the whole node: everything that is set, in one step
    r.call("param_set", json!({"target": format!("node:{}/{}", CLIPS[0], r.node(0).id), "values": {"exposure": 0.5, "contrast": 20}}));
    at(&mut r, 0.6);
    r.sh.s.set_sub(Obj::Node(CLIPS[0], r.node(0).id));
    r.step(4);
    let n = r.undo_steps();
    assert_eq!(r.h.ui.cmds.reason("node.key"), None);
    r.h.ui.run("node.key");
    r.step(4);
    assert_eq!((r.undo_steps(), keys(&r, "exposure"), keys(&r, "contrast"), keys(&r, "curve_shape")), (n + 1, vec![0.6], vec![0.6], vec![0.0, 0.6, 1.0]));
    // an outline: a polygon has keys of its points, a circle has none to give
    let node = format!("node:{}/{}", CLIPS[0], r.node(0).id);
    let c: Id = r.call("grade_node", json!({"op": "window_add", "node": node, "shape": "circle"}))["window"].as_str().unwrap()[7..].parse().unwrap();
    let w: Id = r.call("grade_node", json!({"op": "window_add", "node": node, "shape": "polygon", "points": [[0.3, 0.3], [0.6, 0.3], [0.45, 0.7]]}))["window"].as_str().unwrap()[7..].parse().unwrap();
    let id = r.node(0).id;
    r.sh.s.set_sub(Obj::Window(CLIPS[0], id, c));
    r.step(4);
    assert!(r.h.ui.cmds.reason("window.key").is_some_and(|e| e.contains("polygon")), "{:?}", r.h.ui.cmds.reason("window.key"));
    r.sh.s.set_sub(Obj::Window(CLIPS[0], id, w));
    at(&mut r, 0.0);
    r.h.ui.run("window.key");
    r.step(4);
    let win = |r: &Rig| r.node(0).windows.iter().find(|x| x.id == w).unwrap().clone();
    assert_eq!(win(&r).shapes.len(), 1);
    at(&mut r, 1.0);
    r.sh.s.set_sub(Obj::Window(CLIPS[0], id, w));
    r.h.ui.run("window.key");
    r.step(4);
    assert_eq!(win(&r).params.keys("shape").map(|k| k.len()), Some(2));
    // what is not there says why
    r.call("grade", json!({"op": "reset", "clips": [format!("clip:{}", CLIPS[0])]}));
    r.step(4);
    assert!(r.h.ui.cmds.reason("node.key").is_some());
}
/// color-mesh-warp by hand: a pull takes a colour elsewhere, a click is a pin, a chosen one is taken away, Esc takes back; what folds is held back and said.
#[test]
fn colours_are_warped_on_the_plane() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("generator:{}", CLIPS[0]), "values": {"color": [0.6, 0.2, 0.15, 1.0]}}));
    r.run("click secondary/tabs/warp");
    let canvas = r.rect("secondary/warp/canvas");
    let addr = |r: &Rig| format!("node:{}/{}", CLIPS[0], r.node(0).id);
    let at = |h: f32, s: f32| {
        let a = h * std::f32::consts::TAU;
        (canvas.cx() + s * a.cos() * canvas.w * 0.5, canvas.cy() - s * a.sin() * canvas.h * 0.5)
    };
    let before = r.pixel();
    // where the colour of the picture lies
    r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[0])}));
    r.sh.s.set_sub(Obj::Node(CLIPS[0], r.node(0).id));
    r.step(4);
    let o = r.call("grade", json!({"op": "warp", "node": addr(&r), "xy": [0.5, 0.5]}));
    let (h, s) = (o["hue_sat"][0].as_f64().unwrap() as f32, o["hue_sat"][1].as_f64().unwrap() as f32);
    let n = r.undo_steps();
    let pull = |r: &mut Rig, a: (f32, f32), b: (f32, f32), esc: bool| {
        r.h.mouse_move(a.0, a.1);
        r.step(1);
        r.press(a.0, a.1);
        for k in 1..=6 {
            r.h.mouse_move(a.0 + (b.0 - a.0) * k as f32 / 6.0, a.1 + (b.1 - a.1) * k as f32 / 6.0);
            r.step(1);
        }
        if esc {
            r.run("key escape");
        }
        r.h.mouse_up(b.0, b.1);
        r.step(4);
    };
    pull(&mut r, at(h, s), at(h, s * 0.3), false);
    assert!(!r.node(0).warp.is_empty(), "{h} {s} {canvas:?} {:?} {:?}", r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>(), r.sh.s.app.engine.doc.history().iter().map(|h| h.label.clone()).collect::<Vec<_>>());
    assert_eq!((r.undo_steps(), r.node(0).warp.len(), r.node(0).warp[0].pin), (n + 1, 1, false), "one pull is one step");
    let after = r.pixel();
    let spread = |p: [f32; 3]| p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
    assert!(spread(after) < spread(before) * 0.6, "{before:?} {after:?}");
    // another pull, taken back: nothing is left of it
    pull(&mut r, at(h + 0.4, 0.5), at(h + 0.4, 0.8), true);
    assert_eq!((r.undo_steps(), r.node(0).warp.len()), (n + 1, 1), "{:?}", r.node(0).warp);
    // a click is a pin
    let p = at(h + 0.5, 0.6);
    r.h.mouse_move(p.0, p.1);
    r.step(1);
    r.press(p.0, p.1);
    r.h.mouse_up(p.0, p.1);
    r.step(4);
    assert!(r.node(0).warp.len() == 2 && r.node(0).warp[1].pin, "{:?}", r.node(0).warp);
    // and taken away by its button
    r.run("click secondary/warp/warp.remove");
    assert_eq!(r.node(0).warp.len(), 1);
    // the other plane has its own points
    r.run("click secondary/warp/plane/chroma_luma");
    pull(&mut r, (canvas.cx(), canvas.cy()), (canvas.cx(), canvas.cy() - canvas.h * 0.1), false);
    assert_eq!(r.node(0).warp.iter().map(|w| w.plane).collect::<Vec<_>>(), [WarpPlane::HueSat, WarpPlane::ChromaLuma]);
    r.run("click secondary/warp/warp.reset");
    assert_eq!(r.node(0).warp.len(), 1);
    // of three the one that is chosen goes, by the key too
    r.call("grade", json!({"op": "warp", "node": addr(&r), "points": [[0.1, 0.5, 0.12, 0.5], [0.4, 0.6, 0.42, 0.6], [0.7, 0.5, 0.72, 0.55]]}));
    r.run("click secondary/warp/plane/hue_sat");
    let mid = at(0.42, 0.6);
    r.h.mouse_move(mid.0, mid.1);
    r.step(1);
    r.press(mid.0, mid.1);
    r.h.mouse_up(mid.0, mid.1);
    r.step(4);
    assert_eq!(r.node(0).warp.len(), 3, "a click chooses a point that is there");
    r.run("key backspace");
    let left: Vec<f32> = r.node(0).warp.iter().map(|w| (w.from[0] * 10.0).round() / 10.0).collect();
    assert_eq!(left, [0.1, 0.7], "the chosen one is gone");
    // two that would change places are held back, and it is said
    r.call("grade", json!({"op": "warp", "node": addr(&r), "points": [[0.0, 0.5, 0.06, 0.5], [0.06, 0.5, 0.0, 0.5]]}));
    r.run("click secondary/warp/plane/hue_sat");
    let sh = &mut r.sh;
    let said: Vec<String> = r.h.texts_drawn(&mut |ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect();
    assert!(said.iter().any(|t| t.contains("Held back")), "{said:?}");
    // a colour that is picked in the viewer is a pin where it lies
    r.call("grade", json!({"op": "warp", "node": addr(&r), "points": []}));
    r.wait(1.0);
    let o = r.call("grade", json!({"op": "warp", "node": addr(&r), "xy": [0.5, 0.5]}));
    let v = r.rect("viewer/panel");
    let (x, y) = (v.x + v.w * 0.5, v.y + v.h * 0.45);
    r.run("click secondary/warp/desk.pick");
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    let w = r.node(0).warp.clone();
    assert!(w.len() == 1 && w[0].pin, "{w:?}");
    assert!((w[0].from[0] as f64 - o["hue_sat"][0].as_f64().unwrap()).abs() < 0.01 && (w[0].from[1] as f64 - o["hue_sat"][1].as_f64().unwrap()).abs() < 0.01, "{w:?} {o}");
}
#[test]
fn nodes_by_command_key_and_pointer() {
    let mut r = Rig::new();
    r.run("key alt+n");
    let g = r.clip(0).grade.clone().unwrap();
    assert_eq!(g.nodes.len(), 2);
    let second = g.nodes[1].id;
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], second)), "the new node is the subject");
    r.run("key alt+p");
    let g = r.clip(0).grade.clone().unwrap();
    assert!(g.nodes.iter().any(|n| n.kind == NodeType::Parallel));
    r.run("key cmd+z\nclick nodes/graph/node.2\nkey d");
    assert!(!r.clip(0).grade.as_ref().unwrap().nodes[1].enabled);
    r.run("key d");
    assert!(r.clip(0).grade.as_ref().unwrap().nodes[1].enabled);
    // solo is a view, not a change
    let n = r.undo_steps();
    r.run("key s");
    assert_eq!((r.sh.s.solo.len(), r.undo_steps()), (1, n));
    assert!(r.sh.s.playback().program().is_some(), "the viewer shows the soloed graph");
    r.run("key s");
    assert!(r.sh.s.solo.is_empty() && r.sh.s.playback().program().is_none());
    // moving a card is one step and keeps the wires
    let n = r.undo_steps();
    r.run("drag nodes/graph/node.2 40 30 5");
    assert_eq!(r.undo_steps(), n + 1);
    let g = r.clip(0).grade.clone().unwrap();
    assert!(g.nodes[1].pos != [0.0, 0.0] && g.nodes[1].inputs == [g.nodes[0].id]);
    // key output to key input
    r.run("dragto nodes/graph/node.1.outk nodes/graph/node.2.ink");
    assert_eq!(r.clip(0).grade.as_ref().unwrap().nodes[1].key_in, g.nodes[0].id);
    // a circle is refused
    r.run("dragto nodes/graph/node.2.out0 nodes/graph/node.1.in0");
    assert_eq!(r.clip(0).grade.as_ref().unwrap().nodes[0].inputs, [0]);
    r.run("click nodes/graph/node.2\nkey backspace");
    assert_eq!(r.clip(0).grade.as_ref().unwrap().nodes.len(), 1);
}
#[test]
fn timeline_and_group_graphs_change_the_picture() {
    let mut r = Rig::new();
    let before = r.pixel();
    r.run("click nodes/tabs/timeline");
    r.typed("inspector/gain/Y", 0.5);
    assert!(r.p().active().unwrap().grade.is_some(), "the first change makes the graph: {:?} {:?} {:?}", r.sh.s.sub.to_vec(), r.sh.s.target_node(), r.clip(0).grade);
    near(r.pixel()[0], before[0] * 0.5, 0.003, "timeline grade");
    r.run("key cmd+z\nclick nodes/tabs/clip");
    r.sh.s.click(Obj::Clip(CLIPS[0]), None);
    r.step(2);
    r.run("command grade.group");
    let g = r.clip(0).group;
    assert!(g != 0);
    r.call("grade_group", json!({"op": "grade", "group": format!("group:{g}"), "side": "before"}));
    let n = r.p().groups[0].pre.as_ref().unwrap().nodes[0].id;
    r.call("param_set", json!({"target": format!("node:{g}/{n}"), "values": {"gain": [1.0, 1.0, 1.0, 0.25]}}));
    near(r.pixel()[0], before[0] * 0.25, 0.003, "group before");
    r.call("grade_group", json!({"op": "grade", "group": format!("group:{g}"), "side": "after"}));
    let n = r.p().groups[0].post.as_ref().unwrap().nodes[0].id;
    r.call("param_set", json!({"target": format!("node:{g}/{n}"), "values": {"gain": [1.0, 1.0, 1.0, 2.0]}}));
    near(r.pixel()[0], before[0] * 0.5, 0.003, "group after");
    r.run("command grade.ungroup");
    near(r.pixel()[0], before[0], 0.003, "ungrouped");
}
#[test]
fn versions_and_previous_grades() {
    let mut r = Rig::new();
    r.typed("inspector/top/exposure/value", 1.0);
    r.run("key v");
    r.typed("inspector/top/exposure/value", -1.0);
    let c = r.clip(0);
    assert_eq!(pn_commands::tools::color::version_state(&c), (1, 2));
    r.run("key shift+v");
    near(r.val(0, "exposure")[0], 1.0, 1e-5, "the first version again");
    r.run("key alt+v");
    near(r.val(0, "exposure")[0], -1.0, 1e-5, "and back");
    r.sh.s.click(Obj::Clip(CLIPS[1]), None);
    r.step(3);
    r.run("key ;");
    near(r.val(1, "exposure")[0], -1.0, 1e-5, "grade of the previous clip");
    let why = r.h.ui.cmds.reason("grade.fromPrev2").map(str::to_string);
    assert!(why.is_some(), "two clips back does not exist");
}
#[test]
fn shots_are_the_clips() {
    let mut r = Rig::new();
    r.run("click shots/cells/rows/1/shot.1");
    assert_eq!(r.sh.s.ids(Kind::Clip), [CLIPS[1]]);
    assert!(r.sh.s.f.t >= Time::SECOND * 2, "the playhead goes into it");
    r.run("mods cmd\nclick shots/cells/rows/2/shot.2\nmods");
    assert_eq!(r.sh.s.ids(Kind::Clip), [CLIPS[1], CLIPS[2]]);
    assert!(r.sh.s.held);
    // a clip dropped on another gives it its grade
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": 0.7}}));
    r.run("key shift+cmd+a\nclick shots/cells/rows/0/shot.0\ndragto shots/cells/rows/0/shot.0 shots/cells/rows/1/shot.1");
    near(r.val(1, "exposure")[0], 0.7, 1e-5, "dropped grade");
}
#[test]
fn favourites_and_luts() {
    let mut r = Rig::new();
    let o = Obj::Lut("builtin:bleach".into());
    let o = match pn_color_look() {
        Some(id) => Obj::Lut(format!("builtin:{id}").into()),
        None => o,
    };
    pn_views::favourites::set(&mut r.h.ui, &r.sh.s, 3, Some(&o));
    r.step(2);
    assert_eq!(pn_views::favourites::number(&r.h.ui, &r.sh.s, &o), Some(3));
    r.run("key shift+3");
    // (a generator shows no recording: it takes the look into a node, where it is seen)
    let g = r.clip(0).grade.clone().unwrap();
    assert!(g.pipeline.look.is_empty() && o == Obj::Lut(g.nodes[0].lut.as_str().into()), "{g:?}");
    assert!(r.h.ui.cmds.reason("favourite.4").is_some());
}
/// color-shared-library, "quick memory slots": a saved grade has a key, which puts it onto the clip that is chosen; and it is there in another project.
#[test]
fn a_saved_grade_has_a_key_in_every_project() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": 0.7, "saturation": 40}}));
    let path = r.call("grade", json!({"op": "save", "clip": format!("clip:{}", CLIPS[0]), "name": "Dusk"}))["path"].as_str().unwrap().to_string();
    let o = Obj::Preset(format!("{}{path}", pn_views::favourites::GRADE).into());
    pn_views::favourites::set(&mut r.h.ui, &r.sh.s, 4, Some(&o));
    r.step(2);
    r.sh.s.click(Obj::Clip(CLIPS[1]), None);
    r.step(3);
    let before = r.undo_steps();
    r.run("key shift+4");
    near(r.val(1, "exposure")[0], 0.7, 1e-5, "by its key");
    near(r.val(1, "saturation")[0], 1.4, 1e-5, "all of it");
    assert_eq!(r.undo_steps(), before + 1, "one step");
    assert!(r.clip(2).grade.is_none() || r.val(2, "exposure")[0] == 0.0, "the one that is chosen");
    // in another project it is the same key
    let mut q = Project { next_id: 1000, ..Default::default() };
    let c = Clip { id: 61, name: "other".into(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 2, ..Default::default() };
    q.active_sequence = q.add_sequence(Sequence { name: "B".into(), rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, target: true, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() });
    r.sh.s.app.engine.doc.reset(q);
    r.step(6);
    assert_eq!(pn_views::favourites::get(&r.h.ui, &r.sh.s, 4), Some(o));
    r.sh.s.click(Obj::Clip(61), None);
    r.step(3);
    r.run("key shift+4");
    let g = r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(61).unwrap().grade.clone().unwrap();
    near(g.nodes[0].params.value(schemas::node(), "exposure", Time::ZERO)[0], 0.7, 1e-5, "in another project");
}
/// color-shared-library, "quick memory slots": one key stores the grade of now under a number, the key of the number puts it onto another clip, in every project;
/// where there is no grade it says so.
#[test]
fn a_key_stores_the_grade_of_now() {
    let mut r = Rig::new();
    r.sh.s.click(Obj::Clip(CLIPS[2]), None);
    r.step(3);
    assert_eq!(r.h.ui.cmds.reason("memory.2"), Some(pn_ui::i18n::tr("grade.no_grade").text));
    r.run("key alt+shift+2");
    for (exposure, saturation) in [(0.6, 1.3), (-0.4, 0.8)] {
        r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": exposure, "saturation": (saturation - 1.0) * 100.0}}));
        r.sh.s.click(Obj::Clip(CLIPS[0]), None);
        r.step(3);
        let before = r.undo_steps();
        let was = saved(2);
        r.run("key alt+shift+2");
        for _ in 0..600 {
            if saved(2).is_some_and(|x| was.as_ref() != Some(&x)) && pn_views::favourites::get(&r.h.ui, &r.sh.s, 2).is_some() {
                break;
            }
            r.wait(0.02);
        }
        let path = pn_commands::tools::color::memory_path(2);
        assert_eq!(pn_views::favourites::get(&r.h.ui, &r.sh.s, 2), Some(Obj::Preset(format!("{}{}", pn_views::favourites::GRADE, path.display()).into())));
        assert_eq!(r.undo_steps(), before, "nothing in the project has changed");
        r.sh.s.click(Obj::Clip(CLIPS[1]), None);
        r.step(3);
        r.run("key shift+2");
        near(r.val(1, "exposure")[0], exposure, 1e-5, "by its number");
        near(r.val(1, "saturation")[0], saturation, 1e-5, "all of it");
    }
}
/// The bytes of a memory.
fn saved(n: u32) -> Option<Vec<u8>> {
    std::fs::read(pn_commands::tools::color::memory_path(n)).ok()
}
/// color-shared-library, "with previews": a saved grade has its picture on its card (the frame it was saved from, graded), and under the pointer the target shows what
/// it gets: the same program, pixel by pixel, and nothing is changed by looking.
#[test]
fn a_saved_grade_is_looked_at_before_it_is_applied() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": 0.7, "gain": [1.3, 0.9, 0.7, 1]}}));
    let path = r.call("grade", json!({"op": "save", "clip": format!("clip:{}", CLIPS[0]), "name": "Dusk", "album": "Sea"}))["path"].as_str().unwrap().to_string();
    let shot = pn_media::load_image(&std::path::Path::new(&path).with_extension("jpg")).unwrap();
    let graded = shot.px[((shot.h / 2) * shot.w + shot.w / 2) as usize];
    assert!(graded[0] > graded[2] * 1.3, "the picture is of the graded frame: {graded:?}");
    r.sh.s.click(Obj::Clip(CLIPS[2]), None);
    r.step(3);
    let plain = r.p();
    let mut gal = pn_views::gallery::Gallery::default();
    let mut drawn = |r: &mut Rig, script: &str| {
        let s = &mut r.sh.s;
        let mut f = |ui: &mut pn_ui::prelude::Ui| {
            s.begin_frame();
            pn_views::verbs::update(s, ui);
            gal.ui(ui, s, rect(0.0, 0.0, 600.0, 400.0));
            pn_views::verbs::dispatch(s, ui);
            s.end_frame();
        };
        r.h.run(script, &mut f).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    };
    drawn(&mut r, "wait 0.1");
    let saved = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/saved")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    drawn(&mut r, &format!("click {saved}\nwait 0.6"));
    // (the list is read beside: on a busy machine it comes later)
    for _ in 0..500 {
        if r.h.tree().nodes.iter().any(|n| n.path.ends_with("/Dusk")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        drawn(&mut r, "wait 0.05");
    }
    let card = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("/Dusk")).map(|n| (n.path.clone(), n.rect)).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let (name, at) = card(&r);
    assert!(r.h.dump().contains("Sea"), "its album");
    // the picture of the card
    let (w, _) = r.h.pixel_size();
    let mut px = [0.0f32; 3];
    for _ in 0..100 {
        let all = r.h.pixels().unwrap();
        let i = ((at.y + at.h * 0.4) as u32 * w + at.cx() as u32) as usize * 4;
        px = [all[i], all[i + 1], all[i + 2]].map(|v| v as f32 / 255.0);
        if px[0] > 0.1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        drawn(&mut r, "wait 0.05");
    }
    let mut near_to = |c: [f32; 3]| (0..3).all(|k| (px[k] - c[k]).abs() < 0.04);
    assert!(near_to([graded[0], graded[1], graded[2]]) || near_to([graded[2], graded[1], graded[0]]), "{px:?} is drawn, the picture is {graded:?}");
    drawn(&mut r, &format!("hover {name}\nwait 0.2"));
    let shown = r.sh.s.app.engine.playback.program().expect("a preview");
    assert!(r.sh.s.preview.is_some() && r.clip(2).grade.is_none() && r.p().active() == plain.active(), "looked at, not changed");
    r.call("grade", json!({"op": "load", "path": path, "clips": [format!("clip:{}", CLIPS[2])]}));
    let applied = r.p();
    let grade = |p: &Project| p.active().unwrap().clip(CLIPS[2]).unwrap().grade.clone().map(|g| (g.nodes[0].params.clone(), g.nodes.len()));
    assert!(grade(&shown.project) == grade(&applied) && grade(&applied).is_some(), "the same grade");
    let frame = |p: &ProjectRef| {
        let q = p.active().unwrap().clone();
        let plan = pn_render::Plan::build(p, &q, Time::SECOND * 5, &pn_render::RenderOpts::new(192, 108));
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &|_: &pn_render::Need| None).unwrap().0.px
    };
    assert!(frame(&shown.project) == frame(&applied), "pixel by pixel");
    assert!(frame(&applied) != frame(&plain), "it does something");
}
fn pn_color_look() -> Option<&'static str> {
    pn_color::looks::LOOKS.first().map(|l| l.id)
}
#[test]
fn scopes_follow_the_commands() {
    let mut r = Rig::new();
    assert!(r.h.ui.cmds.is_on("scope.parade") && !r.h.ui.cmds.is_on("scope.cie"));
    r.run("command scope.cie");
    assert!(r.h.ui.cmds.is_on("scope.cie"));
    let t = r.h.dump();
    assert!(t.contains("CIE 1931"), "{t}");
    r.run("command scope.cie");
    assert!(!r.h.ui.cmds.is_on("scope.cie"));
}
#[test]
fn locked_tracks_and_empty_targets_say_why() {
    let mut r = Rig::new();
    r.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    r.run("drag inspector/gain/puck 20 0 4");
    assert!(r.clip(0).grade.is_none(), "nothing changes on a locked track");
    assert!(r.h.ui.cmds.reason("node.add").is_some_and(|w| w.contains("V1")));
    r.call("track", json!({"op": "set", "track": "V1", "values": {"locked": false}}));
    r.sh.s.sel.clear();
    r.sh.s.sub.clear();
    r.sh.s.playback().seek(Time::SECOND * 30, false);
    r.step(6);
    assert!(r.h.dump().contains("No video clip under the playhead") || r.h.ui.cmds.reason("node.add").is_some());
}
/// Problem 6: grades travel by keys between any two clips, graded or not, and a paste that does nothing says why.
#[test]
fn grades_are_copied_and_pasted_by_keys() {
    let mut r = Rig::new();
    r.run("drag inspector/gain/puck 30 -20 6");
    let gain = r.val(0, "gain");
    assert!(r.clip(2).grade.is_none());
    // a shot that is only passed by: its clip is copied, also while a wheel of it follows
    r.run("click shots/cells/rows/2/shot.2\nclick shots/cells/rows/0/shot.0\nkey cmd+c");
    assert!(r.h.ui.hint().contains("Shot 1"), "what was copied: {}", r.h.ui.hint());
    r.run("click shots/cells/rows/2/shot.2");
    let n = r.undo_steps();
    r.run("key alt+cmd+v");
    assert_eq!((r.val(2, "gain"), r.undo_steps()), (gain, n + 1), "{}", r.h.ui.hint());
    r.run("key cmd+z");
    assert!(r.clip(2).grade.is_none());
    // a node onto an ungraded clip: that node, and no empty one before it
    r.run("click shots/cells/rows/0/shot.0\nclick nodes/graph/node.1\nkey cmd+c");
    assert!(r.h.ui.hint().contains("01"), "{}", r.h.ui.hint());
    r.run("click shots/cells/rows/2/shot.2\nkey cmd+v");
    assert_eq!(r.clip(2).grade.as_ref().map(|g| g.nodes.len()), Some(1), "{}", r.h.ui.hint());
    assert_eq!(r.val(2, "gain"), gain);
    r.run("click shots/cells/rows/1/shot.1\nkey alt+cmd+v");
    assert_eq!(r.clip(1).grade.as_ref().map(|g| g.nodes.len()), Some(1), "{}", r.h.ui.hint());
    assert_eq!(r.val(1, "gain"), gain, "onto the node of an ungraded clip");
    // on a graded one ⌘V is a node after the target node
    r.run("key cmd+v");
    let g = r.clip(1).grade.clone().unwrap();
    assert_eq!((g.nodes.len(), g.output), (2, g.nodes[1].id));
    // several targets at once
    r.run("key cmd+z\nkey cmd+z\nclick shots/cells/rows/1/shot.1\nmods cmd\nclick shots/cells/rows/2/shot.2\nmods\nkey alt+cmd+v");
    assert_eq!((r.val(1, "gain"), r.val(2, "gain")), (gain, gain));
    // nothing to paste is said
    r.sh.s.app.set_clipboard(Value::Null);
    let n = r.undo_steps();
    r.run("click shots/cells/rows/1/shot.1\nkey alt+cmd+v");
    assert_eq!(r.undo_steps(), n);
    let d = r.h.dump();
    assert!(!r.h.ui.hint().is_empty() || d.contains("toast"), "a reason: {d}");
    let mut r = Rig::new();
    r.run("click shots/cells/rows/1/shot.1\nkey cmd+c\nclick shots/cells/rows/2/shot.2\nkey alt+cmd+v");
    assert!(r.clip(2).grade.is_none() && r.h.ui.hint().contains("no grade"), "{}", r.h.ui.hint());
}
/// Problem 7: Esc leaves the node and ⌫ never takes away what only follows.
#[test]
fn what_follows_is_not_removed() {
    let mut r = Rig::new();
    r.run("drag inspector/gain/puck 30 -20 6");
    assert!(!r.sh.s.sub.is_empty());
    for _ in 0..4 {
        r.run("key escape");
    }
    assert!(r.sh.s.sub.is_empty() && r.sh.s.sel.is_empty(), "{:?} {:?}", r.sh.s.sub.to_vec(), r.sh.s.sel.to_vec());
    let n = r.undo_steps();
    r.run("key backspace");
    assert_eq!((r.undo_steps(), r.p().active().unwrap().video[0].clips.len()), (n, 3));
    // the same parts in another shot only came along
    for c in [CLIPS[0], CLIPS[1]] {
        r.call("grade_node", json!({"op": "add", "clip": format!("clip:{c}"), "connect": "serial"}));
    }
    r.run("click shots/cells/rows/0/shot.0\nclick nodes/graph/node.2");
    assert!(!r.sh.s.follows(), "pressed");
    r.run("click shots/cells/rows/1/shot.1");
    assert!(r.sh.s.follows() && matches!(r.sh.s.sub.iter().next(), Some(Obj::Node(52, _))), "{:?}", r.sh.s.sub.to_vec());
    let n = r.undo_steps();
    for k in ["key backspace", "key shift+backspace", "key cmd+x"] {
        r.run(k);
        assert_eq!(r.undo_steps(), n, "{k}");
        assert!(r.h.ui.hint().contains("press it first"), "{k}: {}", r.h.ui.hint());
    }
    // the same cell again: the clip itself
    r.run("click shots/cells/rows/1/shot.1");
    assert!(r.sh.s.sub.is_empty() && r.sh.s.ids(Kind::Clip) == [CLIPS[1]], "{:?} {:?}", r.sh.s.sub.to_vec(), r.sh.s.sel.to_vec());
    // pressed, it is removed
    r.run("click nodes/graph/node.2\nkey backspace");
    assert_eq!(r.clip(1).grade.as_ref().unwrap().nodes.len(), 1);
}
/// Problem 20: a grabbed still is seen at once, and looks, LUTs and stills are on the page without another panel.
#[test]
fn a_grabbed_still_is_seen_and_found() {
    let mut r = Rig::new();
    r.run("drag inspector/gain/puck 30 -20 6");
    r.run("key g");
    let t = r.h.dump();
    assert!(t.contains("Still · Shot 1"), "said within the frame: {t}");
    let t0 = std::time::Instant::now();
    while r.p().stills.is_empty() {
        assert!(t0.elapsed().as_secs() < 60);
        r.wait(0.05);
    }
    r.wait(0.2);
    let last = r.sh.s.app.engine.doc.history().last().map(|h| h.label.clone()).unwrap_or_default();
    assert!(last.contains("Grab still · Shot 1"), "{last}");
    r.run("command still.show");
    r.step(4);
    let t = r.h.dump();
    let name = r.p().stills[0].name.clone();
    assert!(t.contains(&name) && t.contains("secondary/tabs/looks"), "the card is there: {t}");
    let n = r.undo_steps();
    // double-click makes it the reference; the wheels stay
    r.run(&format!("dblclick cards/rows/0/0/{name}"));
    assert!(r.sh.s.toggles.compare && r.undo_steps() == n);
    assert!(r.h.dump().contains("inspector/gain/puck"), "choosing a still leaves the wheels alone");
    // another one appears in the open gallery
    r.run("key escape\nkey escape\nkey escape\nkey g");
    let t0 = std::time::Instant::now();
    while r.p().stills.len() < 2 {
        assert!(t0.elapsed().as_secs() < 60);
        r.wait(0.05);
    }
    r.step(4);
    let name = r.p().stills[1].name.clone();
    assert!(r.h.dump().contains(&name));
    // LUTs and looks in the same place
    r.run("click secondary/looks/view/luts");
    assert!(r.h.dump().contains("secondary/looks"), "{}", r.h.dump());
}
/// Problem 31: a wheel dropped on a wheel with another neutral value takes the deviation.
#[test]
fn wheels_copy_their_deviation() {
    let mut r = Rig::new();
    r.typed("inspector/gain/Y", 1.2);
    let (a, b) = (r.rect("inspector/gain/puck"), r.rect("inspector/offset/puck"));
    r.run(&format!("mods alt\npress inspector/gain/puck\nmouse {} {}\nmouse {} {}\nwait 0.1\nrelease\nmods", a.cx() + 30.0, a.cy(), b.cx(), b.cy()));
    let v = r.val(0, "offset");
    near(v[3], 0.2, 0.01, "the deviation, not the value");
    assert!(v[..3].iter().all(|x| x.abs() < 0.01), "{v:?}");
}
/// Problem 41: an address is the same before and after the first change.
#[test]
fn addresses_stay_through_the_first_change() {
    let mut r = Rig::new();
    let before = r.h.tree().find("inspector/gain/puck").unwrap().addr.clone();
    r.run("drag inspector/gain/puck 30 -20 6");
    assert_eq!((r.h.tree().find("inspector/gain/puck").unwrap().addr.clone(), before.as_str()), (before.clone(), "node:51/1.gain"));
    assert_eq!(r.h.ui.subject(), "node:51/1.gain");
    r.call("param_set", json!({"target": "node:51/1", "values": {"exposure": 0.5}}));
    near(r.val(0, "exposure")[0], 0.5, 1e-6, "the command takes the same address");
    // the second node has its own, the first one keeps it, with undo in between
    r.run("key alt+n");
    let id = r.clip(0).grade.as_ref().unwrap().nodes[1].id;
    assert_eq!(r.sh.s.addr(&Obj::Node(CLIPS[0], id)), format!("node:51/{id}"));
    r.run("key cmd+z\nkey cmd+z\nkey cmd+z");
    assert!(r.clip(0).grade.is_none());
    assert_eq!(r.h.tree().find("inspector/gain/puck").unwrap().addr, "node:51/1.gain");
}
/// Problems 17 and 23: steps say what was done to what; several targets are not one name.
#[test]
fn steps_and_headers_name_what_they_mean() {
    let mut r = Rig::new();
    let last = |r: &Rig| r.sh.s.app.engine.doc.history().last().map(|h| h.label.clone()).unwrap_or_default();
    r.run("command window.circle");
    assert!(last(&r).starts_with("Add window · Circle"), "{}", last(&r));
    r.run("key alt+n");
    assert!(last(&r).contains("02") || last(&r).contains("Shot 1"), "{}", last(&r));
    let o = Obj::Lut(format!("builtin:{}", pn_color::looks::LOOKS[0].id).into());
    pn_views::verbs::grade::apply_look(&mut r.sh.s, &mut r.h.ui, &o);
    r.step(2);
    assert!(last(&r).starts_with("Apply ") && last(&r).contains("Shot 1"), "{}", last(&r));
    r.run("click shots/cells/rows/0/shot.0\nmods cmd\nclick shots/cells/rows/2/shot.2\nmods");
    assert!(r.h.dump().contains("2 clips"), "{}", r.h.dump());
}
/// Problem 34: a name that is not followed by a value is not a parameter's.
#[test]
fn the_palette_goes_to_the_color_page() {
    let mut r = Rig::new();
    r.sh.s.page = Page::Edit;
    r.step(3);
    r.run("key cmd+k\nwait 0.2\ntype color page\nwait 0.3\nkey enter\nwait 0.2");
    assert_eq!(r.sh.s.page, Page::Color, "{}", r.h.dump());
    // with a value the parameter is meant
    r.run("key cmd+k\nwait 0.2\ntype color boost 12\nwait 0.3\nkey enter\nwait 0.2");
    near(r.val(0, "color_boost")[0], 12.0, 1e-4, "typed in the palette");
}
/// A5, B13, B14: in a strip a name is nearer to its own number than to the next one, whole words at 1728, at every size.
#[test]
fn strips_group_names_with_their_numbers() {
    use pn_ui::prelude::T11;
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        let mut r = Rig::sized(w, h);
        let mut cells = vec![];
        for row in ["top", "bottom"] {
            let t = r.h.tree();
            for n in t.nodes.iter().filter(|n| n.path.contains(&format!("inspector/{row}/")) && n.path.matches('/').count() == 3) {
                cells.push((n.label.clone(), n.rect, t.find(&format!("{}/value", n.path)).map(|v| v.rect)));
            }
        }
        assert_eq!(cells.len(), 12, "{w}: {cells:?}\n{}", r.h.dump());
        for (name, c, v) in &cells {
            let v = v.expect("a number");
            let text = r.h.ui.draw.text.width(name, T11);
            let end = c.x + 8.0 + text;
            assert!(end <= v.x + 1.0, "{w}: {name} is cut: {end} {v:?}");
            if c.w > 110.0 {
                assert!(v.x - end <= 8.0, "{w}: {name} stands {} away from its number", v.x - end);
            } else {
                assert!((c.r() - v.r() - 8.0).abs() <= 1.0, "{w}: {name}: {c:?} {v:?}");
            }
        }
        if w == 1728.0 {
            let names: Vec<&str> = cells.iter().map(|x| x.0.as_str()).collect();
            for n in ["Exposure", "Contrast", "Saturation", "Shadows", "Highlights"] {
                assert!(names.contains(&n), "{names:?}");
            }
        }
    }
}
/// B15, B41, A4: the vectorscope has its square, the graph opens readable, marks of cells without a picture.
#[test]
fn panels_use_their_room() {
    let mut r = Rig::new();
    for _ in 0..7 {
        r.run("key alt+n");
    }
    r.step(4);
    let t = r.h.tree();
    let v = t.find("scopes/1/plot").unwrap().rect;
    assert!(v.w >= 230.0 && v.h >= v.w, "{v:?}");
    let g = t.find("nodes/graph").unwrap().rect;
    let cards: Vec<Rect> = (1..=8).map(|i| t.find(&format!("nodes/graph/node.{i}")).unwrap().rect).collect();
    assert!(cards.iter().all(|c| c.w >= 104.0 * 0.6 - 1.0), "60 % or more: {cards:?}");
    // the whole graph is at most one screen further
    let (x0, x1) = (cards.iter().map(|c| c.x).fold(f32::MAX, f32::min), cards.iter().map(|c| c.r()).fold(f32::MIN, f32::max));
    let (y0, y1) = (cards.iter().map(|c| c.y).fold(f32::MAX, f32::min), cards.iter().map(|c| c.b()).fold(f32::MIN, f32::max));
    assert!(x1 - x0 <= g.w * 2.0 && y1 - y0 <= g.h * 2.0, "{cards:?} in {g:?}");
    // the subject is on screen
    assert!(g.contains(cards[7].center()), "{:?}", cards[7]);
    let c = r.rect("secondary/curves/curves");
    assert!(c.w / c.h > 1.5, "the curve uses the bay: {c:?}");
}
/// Second review R2: a changed wheel does not read 0.0 at the smallest size.
#[test]
fn wheel_readouts_keep_two_decimals() {
    use pn_ui::prelude::N10;
    let mut r = Rig::sized(1280.0, 800.0);
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"lift": [-0.02, 0.0, 0.0, 0.03]}}));
    r.step(2);
    let v = |r: &Rig, c: &str| r.h.tree().find(&format!("inspector/lift/{c}")).unwrap().value.clone();
    assert_eq!((v(&r, "Y"), v(&r, "R"), v(&r, "G")), ("0.03".into(), "\u{2212}0.02".into(), "0.00".to_string()));
    // the cells hold the digits, if need be without the leading zero
    let w = r.rect("inspector/lift/R").w;
    let text = r.h.ui.draw.text.width("\u{2212}.02", N10);
    assert!(text <= w - 3.0, "{text} in {w}");
}
/// Second review R4: a shot whose media is gone is said to be offline, and is not a red shot.
#[test]
fn offline_shots_say_so() {
    let mut r = Rig::new();
    let doc = r.sh.s.app.engine.doc.clone();
    doc.edit("Offline", "", |p| {
        let seq = p.active_sequence;
        let mut m = MediaItem { id: 900, name: "Gone".into(), path: "/nowhere/gone.mov".into(), offline: true, ..Default::default() };
        m.info.video.push(VideoStream { width: 1920, height: 1080, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
        m.info.duration = Time::SECOND * 40;
        p.media.insert(900, Arc::new(m));
        let c = p.clip_mut(seq, CLIPS[1])?;
        c.kind = ClipKind::Media;
        c.media = 900;
        Ok(())
    })
    .unwrap();
    r.step(4);
    assert_eq!(r.h.tree().find("shots/cells/rows/1/shot.1").unwrap().value, "Offline");
    assert_eq!(r.h.tree().find("shots/cells/rows/0/shot.0").unwrap().value, "");
}
/// Second review: all of the reviewers' graph is on screen at 60 % or more, at every size; every mixer numbers its inputs.
#[test]
fn the_ends_of_the_graph_are_on_screen() {
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        let mut r = Rig::sized(w, h);
        r.run("key alt+p\nkey alt+n\nkey alt+l\nkey alt+n");
        r.step(4);
        let g = r.clip(0).grade.clone().unwrap();
        assert!(g.nodes.len() >= 7, "{}", g.nodes.len());
        let t = r.h.tree();
        let area = t.find("nodes/graph").unwrap().rect;
        let mut paths: Vec<String> = (1..=g.nodes.len()).map(|i| format!("nodes/graph/node.{i}")).collect();
        paths.extend(["nodes/graph/source".into(), "nodes/graph/output".into()]);
        for p in paths {
            let n = t.find(&p).unwrap_or_else(|| panic!("{p}")).rect;
            assert!(n.x >= area.x - 0.5 && n.r() <= area.r() + 0.5 && n.y >= area.y - 0.5 && n.b() <= area.b() + 0.5, "{w}: {p} {n:?} in {area:?}\n{}", r.h.dump());
            if g.nodes.iter().enumerate().any(|(i, x)| x.kind == NodeType::Corrector && p.ends_with(&format!("node.{}", i + 1))) {
                assert!(n.w >= 104.0 * 0.6 - 1.0, "{w}: {p} {n:?}");
            }
        }
    }
}
/// Two nodes of the first shot: their ids, the second one shown.
fn two_nodes(r: &mut Rig) -> (Id, Id) {
    r.run("key alt+n\nclick nodes/graph/node.2");
    let g = r.clip(0).grade.clone().unwrap();
    let (a, b) = (g.nodes[0].id, g.nodes[1].id);
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], b)));
    (a, b)
}
fn in_node(r: &Rig, n: Id) -> Node {
    r.clip(0).grade.as_ref().unwrap().node(n).unwrap().clone()
}
/// Third review: a press acts on the node that was shown when it was pressed, also when another one was chosen meanwhile and is not drawn yet.
#[test]
fn a_press_acts_on_the_node_that_was_shown() {
    let mut r = Rig::new();
    let (a, b) = two_nodes(&mut r);
    let c = r.rect("secondary/curves/curves");
    let (x, y) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    let n = r.undo_steps();
    r.run(&format!("mouse {x} {y}"));
    // somebody else chooses node 01: the next frame would show it, but the press comes first
    r.sh.s.set_sub(Obj::Node(CLIPS[0], a));
    r.press(x, y);
    r.run(&format!("mouse {} {}\nmouse {} {}\nup {} {}", x + 4.0, y - 4.0, x + 10.0, y - 24.0, x + 10.0, y - 24.0));
    assert!(in_node(&r, a).curves.y.is_empty(), "node 01 was not shown: {:?}", in_node(&r, a).curves.y);
    assert_eq!((in_node(&r, b).curves.y.len(), r.undo_steps()), (3, n + 1));
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], b)), "what was pressed on is the subject");
    // the same for a wheel, with a slow frame that brings the choice and the press together
    r.run("click nodes/graph/node.2");
    let (p, node) = (r.rect("inspector/gain/puck").center(), r.rect("nodes/graph/node.1").center());
    r.click_and_press(node, p);
    r.run(&format!("mouse {} {}\nmouse {} {}\nrelease", p.x + 10.0, p.y, p.x + 30.0, p.y - 20.0));
    let gain = |r: &Rig, n: Id| in_node(r, n).params.value(schemas::node(), "gain", Time::ZERO);
    assert_eq!(gain(&r, a), [1.0; 4]);
    assert_ne!(gain(&r, b), [1.0; 4]);
}
/// ... and goes on with it until it is let go.
#[test]
fn a_gesture_stays_with_its_node() {
    let mut r = Rig::new();
    let (a, b) = two_nodes(&mut r);
    let c = r.rect("secondary/curves/curves");
    let (x, y) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    let n = r.undo_steps();
    r.run(&format!("down {x} {y}\nmouse {} {}\nmouse {} {}", x + 4.0, y - 4.0, x + 10.0, y - 24.0));
    r.sh.s.set_sub(Obj::Node(CLIPS[0], a));
    r.run(&format!("mouse {} {}\nup {} {}", x + 12.0, y - 40.0, x + 12.0, y - 40.0));
    assert!(in_node(&r, a).curves.y.is_empty(), "{:?}", in_node(&r, a).curves.y);
    let pts = in_node(&r, b).curves.y;
    assert_eq!((pts.len(), r.undo_steps()), (3, n + 1), "{pts:?}");
    near(pts[1][1], 0.5 + 40.0 / c.h, 0.03, "the whole way of the pointer");
    // the other choice holds afterwards
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], a)));
    r.run("key cmd+z");
    assert!(in_node(&r, b).curves.y.is_empty());
    // a wheel
    r.run("click nodes/graph/node.2");
    let p = r.rect("inspector/gain/puck");
    r.run(&format!("press inspector/gain/puck\nmouse {} {}\nmouse {} {}", p.cx() + 10.0, p.cy(), p.cx() + 30.0, p.cy()));
    r.sh.s.set_sub(Obj::Node(CLIPS[0], a));
    r.run(&format!("mouse {} {}\nrelease", p.cx() + 50.0, p.cy()));
    let gain = |r: &Rig, n: Id| in_node(r, n).params.value(schemas::node(), "gain", Time::ZERO);
    assert_eq!(gain(&r, a), [1.0; 4]);
    assert_ne!(gain(&r, b), [1.0; 4]);
    // its node is gone in the middle of it: nothing else is changed
    r.run("click nodes/graph/node.2\npress inspector/gain/puck\nmouse 300 900\nmouse 320 900");
    r.call("grade_node", json!({"op": "remove", "clip": "clip:51", "nodes": [b]}));
    r.run("mouse 360 900\nrelease");
    assert_eq!(gain(&r, a), [1.0; 4]);
}
/// ... and a number that is being typed goes to the node it was opened in, also when it is ended by a press on another node.
#[test]
fn a_typed_number_stays_with_its_node() {
    let mut r = Rig::new();
    let (a, b) = two_nodes(&mut r);
    let exposure = |r: &Rig, n: Id| in_node(r, n).params.value(schemas::node(), "exposure", Time::ZERO)[0];
    r.run("dblclick inspector/top/exposure/value\nkey cmd+a\ntype 0.5\nclick nodes/graph/node.1");
    assert_eq!((exposure(&r, a), exposure(&r, b)), (0.0, 0.5));
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], a)), "then the other one is chosen");
    r.run("click nodes/graph/node.2\ndblclick inspector/top/exposure/value\nkey cmd+a\ntype 0.7");
    r.sh.s.set_sub(Obj::Node(CLIPS[0], a));
    r.run("key enter");
    assert_eq!((exposure(&r, a), exposure(&r, b)), (0.0, 0.7));
    // any press somewhere else takes it over, Esc does not
    r.run("click nodes/graph/node.2\ndblclick inspector/top/exposure/value\nkey cmd+a\ntype 0.9\nclick scopes/0/plot");
    assert_eq!(exposure(&r, b), 0.9);
    r.run("click nodes/graph/node.2\ndblclick inspector/top/exposure/value\nkey cmd+a\ntype 0.2\nkey escape\nclick scopes/0/plot");
    assert_eq!(exposure(&r, b), 0.9);
}
/// What the header names is what the desk changes: choosing a node of another shot makes that shot the target.
#[test]
fn the_desk_changes_what_the_header_names() {
    let mut r = Rig::new();
    let (_, b) = two_nodes(&mut r);
    r.run("click shots/cells/rows/2/shot.2");
    r.sh.s.set_sub(Obj::Node(CLIPS[0], b));
    r.step(3);
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], b)));
    assert_eq!(r.sh.s.path().first(), Some(&Obj::Clip(CLIPS[0])));
    r.run("drag inspector/gain/puck 30 -20 6");
    assert!(r.clip(2).grade.is_none(), "the shot that was the target before");
    assert_ne!(in_node(&r, b).params.value(schemas::node(), "gain", Time::ZERO), [1.0; 4]);
    // the playhead runs off the end: the parts do not stay without their shot
    r.run("click shots/cells/rows/0/shot.0\nclick nodes/graph/node.2");
    r.sh.s.playback().seek(Time::SECOND * 30, false);
    r.step(4);
    assert!(r.sh.s.sub.is_empty(), "{:?}", r.sh.s.sub.to_vec());
}
/// A clip with a node 01, a window and an effect on its picture: their addresses.
fn graded(r: &mut Rig) -> (String, String, String) {
    r.run("key alt+n\nkey cmd+z");
    r.call("param_set", json!({"target": "node:51/1", "values": {"exposure": 0.0}}));
    let w = r.call("grade_node", json!({"op": "window_add", "clip": "clip:51", "node": "node:51/1", "shape": "circle"}));
    let w = w["window"].as_str().map(str::to_string).unwrap_or_else(|| format!("window:{}", w["window"]));
    r.call("fx", json!({"op": "add", "clips": ["clip:51"], "type": "gaussian_blur"}));
    let f = format!("fx:{}", r.clip(0).fx[0].id);
    ("node:51/1".into(), w, f)
}
/// P8: an edit of something that is switched off switches it on, says so once, and one undo takes both back.
#[test]
fn an_edit_of_something_off_switches_it_on() {
    let mut r = Rig::new();
    let (n, w, f) = graded(&mut r);
    let node = |r: &Rig| r.node(0);
    let pos = |r: &Rig| r.sh.s.app.engine.doc.position().0;
    let on = |r: &Rig, what: &str| match what {
        "node" => node(r).enabled,
        "window" => !node(r).windows[0].disabled,
        "effect" => r.clip(0).fx[0].enabled,
        _ => node(r).params.value(schemas::node(), "qual_on", Time::ZERO)[0] > 0.5,
    };
    let curve = json!({"op": "set_curve", "targets": [n], "curve": "y", "points": [[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]], "label": "Curve"});
    let kinds: Vec<(&str, &str, &str, Value, &str, Value)> = vec![
        ("node", "param_set", "a parameter", json!({"target": n, "values": {"exposure": 0.5}}), "param_set", json!({"target": n, "values": {"enabled": false}})),
        ("node", "grade", "a curve", curve, "param_set", json!({"target": n, "values": {"enabled": false}})),
        ("node", "keyframe", "a keyframe", json!({"op": "add", "target": n, "param": "gain", "at": "playhead", "value": [1.2, 1.0, 1.0, 1.0]}), "param_set", json!({"target": n, "values": {"enabled": false}})),
        ("node", "lut", "a LUT", json!({"op": "apply", "targets": [n], "lut": format!("builtin:{}", pn_color::looks::LOOKS[0].id)}), "param_set", json!({"target": n, "values": {"enabled": false}})),
        ("qualifier", "param_set", "its range", json!({"target": n, "values": {"qual_lum": [0.2, 0.8, 0.05, 0.05]}}), "param_set", json!({"target": n, "values": {"qual_on": false}})),
        ("window", "param_set", "its size", json!({"target": w, "values": {"size": [0.5, 0.5]}}), "grade_node", json!({"op": "window_set", "window": w, "enabled": false})),
        ("window", "grade_node", "its operation", json!({"op": "window_set", "window": w, "invert": true}), "grade_node", json!({"op": "window_set", "window": w, "enabled": false})),
        ("effect", "param_set", "its radius", json!({"target": f, "values": {"radius": 12.0}}), "fx", json!({"op": "disable", "fx": f})),
    ];
    for (what, tool, how, edit, off_tool, off) in kinds {
        for drag in [false, true] {
            let name = format!("{what}: {how}, dragged {drag}");
            let base = pos(&r);
            r.call(off_tool, off.clone());
            assert!(!on(&r, what), "{name}");
            let (steps, before) = (pos(&r), r.p());
            let sh = &mut r.sh;
            if drag {
                for phase in [EditPhase::Begin, EditPhase::Change, EditPhase::End] {
                    sh.s.drag(phase, "Edit", tool, edit.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            } else {
                let ok = sh.s.run(&mut r.h.ui, tool, edit.clone()).is_some();
                assert!(ok, "{name}: {:?}", sh.s.notices.last().map(|n| n.text.clone()));
            }
            r.step(2);
            assert!(on(&r, what), "{name}");
            assert_eq!(pos(&r), steps + 1, "{name}: one step");
            let d = r.h.dump();
            assert!(d.contains("is on now") || d.contains("witched on"), "{name}: one message\n{d}");
            assert!(r.sh.s.app.engine.doc.undo());
            r.step(2);
            assert!(!on(&r, what) && *r.p() == *before, "{name}: undo takes both back");
            // a drag that is given up leaves it off
            if drag {
                r.sh.s.drag(EditPhase::Begin, "Edit", tool, edit.clone()).unwrap();
                assert!(on(&r, what));
                r.sh.s.drag(EditPhase::Cancel, "Edit", tool, edit.clone()).unwrap();
                assert!(!on(&r, what), "{name}: cancelled");
            }
            // on: it is an edit like any other, and nothing is said
            let was = r.sh.s.notices.len();
            r.sh.s.run(&mut r.h.ui, tool, edit.clone()).unwrap();
            r.step(2);
            let first = r.sh.s.notices.len() - was;
            r.sh.s.run(&mut r.h.ui, tool, edit.clone());
            r.step(2);
            assert_eq!((first, r.sh.s.notices.len() - was), (1, 1), "{name}: said once");
            while pos(&r) > base && r.sh.s.app.engine.doc.undo() {}
            r.step(2);
        }
    }
}
/// ... with the pointer: a wheel and a curve of a node that is off.
#[test]
fn a_wheel_of_a_node_that_is_off_switches_it_on() {
    let mut r = Rig::new();
    let (a, b) = two_nodes(&mut r);
    r.run("key d");
    assert!(!in_node(&r, b).enabled);
    let n = r.undo_steps();
    r.run("drag inspector/gain/puck 30 -20 6");
    assert!(in_node(&r, b).enabled && in_node(&r, a).enabled);
    assert_eq!(r.undo_steps(), n + 1);
    r.run("key cmd+z");
    assert!(!in_node(&r, b).enabled && in_node(&r, b).params.value(schemas::node(), "gain", Time::ZERO) == [1.0; 4]);
    let c = r.rect("secondary/curves/curves");
    let (x, y) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    r.run(&format!("down {x} {y}\nmouse {} {}\nmouse {} {}\nup {} {}", x + 4.0, y - 4.0, x + 10.0, y - 24.0, x + 10.0, y - 24.0));
    assert!(in_node(&r, b).enabled && in_node(&r, b).curves.y.len() == 3);
    // Esc in the middle takes both back
    r.run("key cmd+z\npress inspector/gain/puck\nmouse 400 900\nmouse 420 900\nkey escape\nrelease");
    assert!(!in_node(&r, b).enabled);
}
/// What is off by something above it refuses with the reason; names, resets and the switch itself switch nothing on.
#[test]
fn what_is_off_above_refuses() {
    let mut r = Rig::new();
    let (n, w, f) = graded(&mut r);
    let edit = |r: &mut Rig, tool: &str, a: Value| {
        let ok = r.sh.s.run(&mut r.h.ui, tool, a).is_some();
        r.step(2);
        (ok, r.h.ui.hint().to_string(), r.h.dump())
    };
    // a window in a node that is off
    r.call("param_set", json!({"target": n, "values": {"enabled": false}}));
    let (ok, hint, _) = edit(&mut r, "param_set", json!({"target": w, "values": {"size": [0.5, 0.5]}}));
    assert!(!ok && hint.contains("01") && hint.contains("off"), "{hint}");
    assert!(r.sh.s.drag(EditPhase::Begin, "Edit", "param_set", json!({"target": w, "values": {"size": [0.5, 0.5]}})).unwrap_err().contains("off"));
    assert!(!r.sh.s.dragging(), "no gesture is left open");
    // its name, its place and its reset leave it off
    for (tool, a) in [
        ("param_set", json!({"target": n, "values": {"label": "Sky"}})),
        ("grade_node", json!({"op": "move", "clip": "clip:51", "positions": {"1": [10.0, 10.0]}})),
        ("grade", json!({"op": "reset", "node": n})),
        ("param_set", json!({"target": n, "values": {"gain": null}})),
        ("param_set", json!({"target": n, "values": {"enabled": false, "exposure": 0.3}})),
    ] {
        let _ = r.sh.s.run(&mut r.h.ui, tool, a.clone());
        r.step(1);
        assert!(!r.node(0).enabled, "{tool} {a}");
    }
    r.call("param_set", json!({"target": n, "values": {"enabled": true}}));
    // everything in a clip that is off
    r.call("param_set", json!({"target": "clip:51", "values": {"enabled": false}}));
    for (tool, a) in [
        ("param_set", json!({"target": n, "values": {"exposure": 0.5}})),
        ("param_set", json!({"target": w, "values": {"size": [0.5, 0.5]}})),
        ("param_set", json!({"target": f, "values": {"radius": 12.0}})),
        ("grade", json!({"op": "set_curve", "targets": [n], "curve": "y", "points": [[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]})),
    ] {
        let before = r.p();
        let (ok, hint, d) = edit(&mut r, tool, a.clone());
        assert!(!ok && hint.contains("Shot 1") && hint.contains("off"), "{tool} {a}: {hint}");
        assert!(d.contains("toast") || d.contains("Shot 1"), "{d}");
        assert!(*r.p() == *before);
    }
    r.call("param_set", json!({"target": "clip:51", "values": {"enabled": true}}));
    // a locked track refuses as ever
    r.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    r.call_err("param_set", json!({"target": n, "values": {"exposure": 0.5}}));
    let (ok, ..) = edit(&mut r, "param_set", json!({"target": n, "values": {"exposure": 0.5}}));
    assert!(!ok && r.node(0).params.value(schemas::node(), "exposure", Time::ZERO)[0] != 0.5);
}
/// Agents switch nothing on by themselves.
#[test]
fn agents_switch_nothing_on() {
    let mut r = Rig::new();
    let (n, ..) = graded(&mut r);
    r.call("param_set", json!({"target": n, "values": {"enabled": false}}));
    r.call("param_set", json!({"target": n, "values": {"exposure": 0.5}}));
    assert!(!r.node(0).enabled && r.node(0).params.value(schemas::node(), "exposure", Time::ZERO)[0] == 0.5);
}
/// G-20: `⌥` makes a new one. On a tone curve a pull with `⌥` carries a new point as without it, and on empty canvas the point is where the pointer is.
#[test]
fn alt_on_a_curve_makes_a_point() {
    let mut r = Rig::new();
    let c = r.rect("secondary/curves/curves");
    let at = |u: f32, v: f32| (c.x + c.w * u, c.y + c.h * (1.0 - v));
    let y = |r: &Rig| r.node(0).curves.y.clone();
    // on the line: pulled
    let (x0, y0) = at(0.5, 0.5);
    let n = r.undo_steps();
    r.run(&format!("mouse {x0} {y0}\nmods alt\ndown {x0} {y0}\nmouse {} {}\nmouse {} {}\nup {} {}\nmods", x0 + 4.0, y0 - 4.0, x0 + 8.0, y0 - 30.0, x0 + 8.0, y0 - 30.0));
    let p = y(&r);
    assert_eq!((p.len(), r.undo_steps()), (3, n + 1), "{p:?}");
    near(p[1][0], 0.5 + 8.0 / c.w, 0.02, "x");
    near(p[1][1], 0.5 + 30.0 / c.h, 0.03, "y follows the hand");
    // Esc takes it back
    r.run("key cmd+z");
    r.run(&format!("mods alt\ndown {x0} {y0}\nmouse {} {}\nmouse {} {}\nkey escape\nup {x0} {y0}\nmods", x0 + 4.0, y0 - 4.0, x0 + 8.0, y0 - 30.0));
    assert!(y(&r).is_empty(), "{:?}", y(&r));
    // on empty canvas: a click, and a pull
    let (x1, y1) = at(0.25, 0.75);
    r.run(&format!("mods alt\ndown {x1} {y1}\nup {x1} {y1}\nmods"));
    let p = y(&r);
    assert_eq!(p.len(), 3, "{p:?}");
    near(p[1][0], 0.25, 0.02, "x under the pointer");
    near(p[1][1], 0.75, 0.03, "y under the pointer");
    let (x2, y2) = at(0.75, 0.3);
    r.run(&format!("mods alt\ndown {x2} {y2}\nmouse {} {}\nmouse {} {}\nup {} {}\nmods", x2 + 4.0, y2, x2 + 20.0, y2 + 10.0, x2 + 20.0, y2 + 10.0));
    let p = y(&r);
    assert_eq!(p.len(), 4, "{p:?}");
    near(p[2][0], 0.75 + 20.0 / c.w, 0.02, "x of the pulled one");
    near(p[2][1], 0.3 - 10.0 / c.h, 0.03, "y of the pulled one");
    // a drag on empty canvas without it still marks
    let n = r.undo_steps();
    r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}\nup {} {}", c.x + 20.0, c.y + 10.0, c.x + 30.0, c.y + 20.0, c.r() - 30.0, c.b() - 40.0, c.r() - 30.0, c.b() - 40.0));
    assert_eq!(r.undo_steps(), n);
    // what it does is said
    let (x, v) = (0.5, pn_color::eval_curve(&y(&r), 0.5, false, 0.5));
    let (hx, hy) = at(x, v);
    r.run(&format!("mouse {hx} {hy}"));
    assert!(r.h.ui.hint().contains('⌥'), "{}", r.h.ui.hint());
}
/// G-98: an edit that a solo hides is said once; the solo stays until somebody ends it.
#[test]
fn an_edit_that_a_solo_hides_is_said() {
    let mut r = Rig::new();
    let (a, b) = two_nodes(&mut r);
    let said = |r: &Rig| r.sh.s.notices.iter().filter(|n| n.text.contains("soloed")).count();
    r.run("click nodes/graph/node.1\nkey s\nclick nodes/graph/node.2");
    assert_eq!(r.sh.s.solo, [Obj::Node(CLIPS[0], a)]);
    r.run("drag inspector/gain/puck 30 -20 6");
    assert_ne!(in_node(&r, b).params.value(schemas::node(), "gain", Time::ZERO), [1.0; 4], "it is changed");
    assert_eq!(said(&r), 1);
    assert!(r.sh.s.notices.last().unwrap().text.contains("01"), "who is soloed: {:?}", r.sh.s.notices.last().map(|n| &n.text));
    // said once, not at every change of the same node
    r.run("drag inspector/gain/puck -10 10 6");
    r.typed("inspector/top/exposure/value", 0.4);
    assert_eq!((said(&r), r.sh.s.solo.len()), (1, 1), "the solo stays");
    // what is seen is not said: the soloed node itself
    r.run("click nodes/graph/node.1\ndrag inspector/gain/puck 30 -20 6");
    assert_eq!(said(&r), 1);
    // a window in the hidden node, another way to change it
    let w = r.call("grade_node", json!({"op": "window_add", "clip": "clip:51", "node": format!("node:51/{b}"), "shape": "circle"}));
    let w = w["window"].as_str().map(str::to_string).unwrap();
    r.sh.s.solo = vec![Obj::Node(CLIPS[0], b)];
    r.step(2);
    r.sh.s.solo = vec![Obj::Node(CLIPS[0], a)];
    r.step(2);
    let mut edit = |r: &mut Rig, tool: &str, args: Value| {
        r.sh.s.run(&mut r.h.ui, tool, args).unwrap();
        r.step(2);
    };
    edit(&mut r, "param_set", json!({"target": w, "values": {"size": [0.4, 0.4]}}));
    assert_eq!(said(&r), 2, "another solo is another matter");
    // names and places are no such edit, nor is anything in another clip
    let n = said(&r);
    r.sh.s.solo = vec![Obj::Node(CLIPS[0], a), Obj::Node(CLIPS[0], 99999)];
    edit(&mut r, "param_set", json!({"target": format!("node:51/{b}"), "values": {"label": "Sky"}}));
    edit(&mut r, "param_set", json!({"target": "node:52/1", "values": {"exposure": 0.2}}));
    assert_eq!(said(&r), n);
    edit(&mut r, "grade", json!({"op": "set_curve", "targets": [format!("node:51/{b}")], "curve": "y", "points": [[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]}));
    assert_eq!(said(&r), n + 1);
    // the action of the message ends it
    r.run("command solo.end");
    assert!(r.sh.s.solo.is_empty());
    edit(&mut r, "param_set", json!({"target": format!("node:51/{b}"), "values": {"exposure": 0.9}}));
    assert_eq!(said(&r), n + 1);
}
/// A shot with two windows in its node 01 and a second node: ids of the node, the windows, the second node. The first window has its handles.
fn two_windows(r: &mut Rig) -> (Id, Id, Id, Id) {
    let (a, b) = two_nodes(r);
    let mut ids = vec![];
    for x in [0.35, 0.7] {
        let w = r.call("grade_node", json!({"op": "window_add", "clip": "clip:51", "node": format!("node:51/{a}"), "shape": "circle", "values": {"center": [x, 0.5], "size": [0.12, 0.12]}}));
        ids.push(w["window"].as_str().unwrap().rsplit(':').next().unwrap().parse::<Id>().unwrap());
    }
    r.sh.s.set_sub(Obj::Window(CLIPS[0], a, ids[0]));
    r.wait(0.3);
    (a, ids[0], ids[1], b)
}
fn centre(r: &Rig, w: Id) -> [f32; 2] {
    let g = r.clip(0).grade.clone().unwrap();
    let w = g.nodes.iter().flat_map(|n| &n.windows).find(|x| x.id == w).unwrap().clone();
    let v = w.params.value(schemas::window(), "center", Time::ZERO);
    [v[0], v[1]]
}
/// Windows on the picture: a press acts on the window whose handles were shown, also when something else was chosen meanwhile.
#[test]
fn a_press_acts_on_the_window_that_was_shown() {
    let mut r = Rig::new();
    let (a, w, v, b) = two_windows(&mut r);
    let others = [("another window", Obj::Window(CLIPS[0], a, v)), ("another node", Obj::Node(CLIPS[0], b)), ("its node", Obj::Node(CLIPS[0], a)), ("a wheel", Obj::Param(format!("node:51/{b}.gain").into()))];
    for (what, other) in others {
        r.sh.s.set_sub(Obj::Window(CLIPS[0], a, w));
        r.step(3);
        let p = r.rect(&format!("window.{w}/anchor")).center();
        let (n, was, still) = (r.sh.s.app.engine.doc.position().0, centre(&r, w), centre(&r, v));
        r.run(&format!("mouse {} {}", p.x, p.y));
        r.sh.s.set_sub(other);
        r.press(p.x, p.y);
        r.run(&format!("mouse {} {}\nmouse {} {}\nup {} {}", p.x + 5.0, p.y, p.x + 40.0, p.y, p.x + 40.0, p.y));
        assert!(centre(&r, w)[0] > was[0] + 0.01, "{what}: {:?} {was:?}", centre(&r, w));
        assert_eq!((centre(&r, v), r.sh.s.app.engine.doc.position().0), (still, n + 1), "{what}");
        assert!(matches!(r.sh.s.sub.iter().next(), Some(Obj::Window(_, _, x)) if *x == w), "{what}: what was pressed on is the subject: {:?}", r.sh.s.sub.to_vec());
        assert!(!r.sh.s.dragging());
    }
}
/// ... and stays with it until it is let go, whatever is chosen; a window or a clip that goes in the middle leaves no gesture open.
#[test]
fn a_window_drag_stays_with_its_window() {
    let mut r = Rig::new();
    let (a, w, v, b) = two_windows(&mut r);
    let others = [("another window", Obj::Window(CLIPS[0], a, v)), ("another node", Obj::Node(CLIPS[0], b)), ("a wheel", Obj::Param(format!("node:51/{b}.gain").into()))];
    for (what, other) in others {
        r.sh.s.set_sub(Obj::Window(CLIPS[0], a, w));
        r.step(3);
        let p = r.rect(&format!("window.{w}/anchor")).center();
        let (n, was, still) = (r.sh.s.app.engine.doc.position().0, centre(&r, w), centre(&r, v));
        r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}", p.x, p.y, p.x + 5.0, p.y, p.x + 20.0, p.y));
        let half = centre(&r, w)[0];
        assert!(half > was[0], "{what}: it moves");
        r.sh.s.set_sub(other.clone());
        r.run(&format!("mouse {} {}\nup {} {}", p.x + 60.0, p.y, p.x + 60.0, p.y));
        assert!(centre(&r, w)[0] > half + 0.01, "{what}: the whole way: {} {half}", centre(&r, w)[0]);
        assert_eq!((centre(&r, v), r.sh.s.app.engine.doc.position().0, r.sh.s.dragging()), (still, n + 1, false), "{what}");
        assert_eq!(r.sh.s.sub.iter().next(), Some(&other), "{what}: the other choice holds afterwards");
    }
    // the window goes, or its clip is no longer there: nothing else changes and the gesture is over
    for gone in ["window", "clip"] {
        r.sh.s.set_sub(Obj::Window(CLIPS[0], a, w));
        r.step(3);
        let p = r.rect(&format!("window.{w}/anchor")).center();
        let still = centre(&r, v);
        r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}", p.x, p.y, p.x + 5.0, p.y, p.x + 20.0, p.y));
        match gone {
            "window" => drop(r.call("grade_node", json!({"op": "window_remove", "window": format!("window:{w}")}))),
            _ => r.sh.s.playback().seek(Time::SECOND * 3, false),
        }
        r.run(&format!("mouse {} {}\nup {} {}", p.x + 60.0, p.y, p.x + 60.0, p.y));
        r.step(4);
        assert!(!r.sh.s.dragging(), "{gone}: no gesture is left open");
        assert_eq!(centre(&r, v), still, "{gone}");
        // what comes next is a step of its own and takes nothing back
        r.call("param_set", json!({"target": "node:52/1", "values": {"exposure": 0.3}}));
        let exposure = |r: &Rig| r.clip(1).grade.as_ref().unwrap().nodes[0].params.value(schemas::node(), "exposure", Time::ZERO)[0];
        r.sh.s.playback().seek(Time::ZERO, false);
        r.sh.s.set_sub(Obj::Node(CLIPS[0], b));
        r.step(4);
        let gain = |r: &Rig| in_node(r, b).params.value(schemas::node(), "gain", Time::ZERO);
        let (n, g) = (r.sh.s.app.engine.doc.position().0, gain(&r));
        r.run("drag inspector/gain/puck 20 -10 5");
        near(exposure(&r), 0.3, 1e-6, "the change of an agent in between");
        assert!(gain(&r) != g && r.sh.s.app.engine.doc.position().0 == n + 1, "{gone}: the next drag is a step of its own: {:?} {g:?} {} {n}", gain(&r), r.sh.s.app.engine.doc.position().0);
        if gone == "window" {
            while r.p().active().unwrap().clip(CLIPS[0]).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).count() < 2 && r.sh.s.app.engine.doc.undo() {}
            r.step(3);
        }
    }
}
/// The geometry of a clip stays with its clip.
#[test]
fn a_transform_stays_with_its_clip() {
    let mut r = Rig::new();
    r.sh.s.page = Page::Edit;
    r.sh.s.click(Obj::Clip(CLIPS[0]), None);
    r.wait(0.3);
    let zoom = |r: &Rig, i: usize| r.clip(i).video.value(schemas::clip_video(), "zoom", Time::ZERO)[0];
    let p = r.rect("transform/right").center();
    let (n, was) = (r.sh.s.app.engine.doc.position().0, zoom(&r, 0));
    r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}", p.x, p.y, p.x - 6.0, p.y, p.x - 40.0, p.y));
    let half = zoom(&r, 0);
    assert!(half < was, "{half} {was}");
    r.sh.s.sel.replace(Obj::Clip(CLIPS[1]));
    r.run(&format!("mouse {} {}\nup {} {}", p.x - 90.0, p.y, p.x - 90.0, p.y));
    assert!(zoom(&r, 0) < half - 0.01, "{} {half}", zoom(&r, 0));
    assert_eq!((zoom(&r, 1), r.sh.s.app.engine.doc.position().0, r.sh.s.dragging()), (was, n + 1, false));
    assert_eq!(r.sh.s.ids(Kind::Clip), [CLIPS[1]], "the other choice holds afterwards");
}
/// The numbers of a window beside the list stay with their window too.
#[test]
fn a_window_number_stays_with_its_window() {
    let mut r = Rig::new();
    let (a, w, v, _) = two_windows(&mut r);
    r.run("click secondary/tabs/windows");
    r.step(3);
    let soft = |r: &Rig, w: Id| {
        let g = r.clip(0).grade.clone().unwrap();
        g.nodes.iter().flat_map(|n| n.windows.clone()).find(|x| x.id == w).unwrap().params.value(schemas::window(), "opacity", Time::ZERO)[0]
    };
    let at = r.rect("secondary/windows/params/opacity/value").center();
    let (x, y) = (at.x, at.y);
    // pulled, and another window is chosen in the middle
    let was = (soft(&r, w), soft(&r, v));
    r.run(&format!("down {x} {y}\nmouse {} {y}\nmouse {} {y}", x - 6.0, x - 40.0));
    r.sh.s.set_sub(Obj::Window(CLIPS[0], a, v));
    r.run(&format!("mouse {} {y}\nup {} {y}", x - 80.0, x - 80.0));
    assert!(soft(&r, w) < was.0, "{} {}", soft(&r, w), was.0);
    assert_eq!(soft(&r, v), was.1, "the other one");
    // pressed while another one is chosen, but not shown yet
    r.run("key cmd+z");
    r.sh.s.set_sub(Obj::Window(CLIPS[0], a, w));
    r.step(3);
    r.run(&format!("mouse {x} {y}"));
    r.sh.s.set_sub(Obj::Window(CLIPS[0], a, v));
    r.press(x, y);
    r.run(&format!("mouse {} {y}\nmouse {} {y}\nup {} {y}", x - 6.0, x - 40.0, x - 40.0));
    assert!(soft(&r, w) < was.0);
    assert_eq!(soft(&r, v), was.1);
}
#[test]
fn the_desk_is_cheap() {
    let mut r = Rig::new();
    r.typed("inspector/top/exposure/value", 0.3);
    r.step(60);
    let desk = |r: &mut Rig| -> f64 {
        let mut d = pn_views::desk::Desk::default();
        let s = &mut r.sh.s;
        let mut v: Vec<f64> = vec![];
        for _ in 0..120 {
            r.h.step(1.0 / 60.0, &mut |ui| {
                s.begin_frame();
                let t = std::time::Instant::now();
                let area = ui.screen();
                d.ui(ui, s, rect(0.0, area.h - 314.0, 1381.0, 314.0));
                v.push(t.elapsed().as_secs_f64() * 1e3);
                s.end_frame();
            });
        }
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let ms = desk(&mut r);
    println!("desk: {ms:.3} ms");
    assert!(ms < 2.5, "the desk costs {ms:.2} ms a frame");
}
#[test]
fn colours_are_picked_in_the_viewer() {
    let mut r = Rig::new();
    r.wait(1.5);
    let before = r.pixel();
    let v = r.rect("viewer/panel");
    let (x, y) = (v.x + v.w * 0.5, v.y + v.h * 0.45);
    r.run("click secondary/curves/desk.pick");
    assert!(r.sh.s.pick.armed.is_some());
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    let pts = r.node(0).curves.y.clone();
    let luma = 0.2126 * before[0] + 0.7152 * before[1] + 0.0722 * before[2];
    assert!(pts.iter().any(|p| (p[0] - luma).abs() < 0.004), "a point at the value that was clicked, {luma}: {pts:?}\n{}", r.h.dump().lines().filter(|l| l.contains("viewer/")).take(6).collect::<Vec<_>>().join("\n"));
    assert!(r.sh.s.pick.armed.is_none(), "one pick");
    // the qualifier takes what is swept over
    r.run("click secondary/tabs/qualifier\nclick secondary/qualifier/desk.pick");
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nup {} {y}", x + 30.0, x + 30.0));
    let n = r.node(0);
    assert!(n.params.value(schemas::node(), "qual_on", Time::ZERO)[0] > 0.5, "picking switches the qualifier on");
    let l = n.params.value(schemas::node(), "qual_lum", Time::ZERO);
    assert!(l[0] < luma + 0.2 && l[1] > luma - 0.2 && l[1] - l[0] < 0.6, "{l:?}");
    let steps = r.undo_steps();
    r.run("key cmd+z");
    assert!(r.node(0).params.value(schemas::node(), "qual_on", Time::ZERO)[0] < 0.5, "one pick is one step ({steps})");
}
#[test]
fn gallery_applies_previews_and_keeps() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": 0.7}}));
    let g = r.clip(0).grade.clone().unwrap();
    let doc = r.sh.s.app.engine.doc.clone();
    doc.edit("Still", "", |p| {
        p.stills.push(Still { id: 700, name: "Dawn".into(), album: "Act 1".into(), grade: g.clone(), source_clip: CLIPS[0], ..Default::default() });
        p.stills.push(Still { id: 701, name: "Noon".into(), grade: g.clone(), source_clip: CLIPS[0], ..Default::default() });
        Ok(())
    })
    .unwrap();
    r.sh.s.click(Obj::Clip(CLIPS[2]), None);
    r.step(3);
    let mut gal = pn_views::gallery::Gallery::default();
    let s = &mut r.sh.s;
    let mut f = |ui: &mut pn_ui::prelude::Ui| {
        s.begin_frame();
        pn_views::verbs::update(s, ui);
        gal.ui(ui, s, rect(0.0, 0.0, 600.0, 400.0));
        pn_views::verbs::dispatch(s, ui);
        s.end_frame();
    };
    r.h.run("wait 0.1\nhover 0/cards/rows/0/0/Dawn\nwait 0.2", &mut f).unwrap_or_else(|e| panic!("{e:#}"));
    let t = r.h.dump();
    assert!(t.contains("Act 1") && t.contains("No album"), "albums: {t}");
    // looks are previewed on the target, nothing is changed
    assert!(r.sh.s.preview.is_some(), "hover previews: {t}");
    assert!(r.clip(2).grade.is_none());
    let o = Obj::Still(700);
    pn_views::verbs::grade::apply_look(&mut r.sh.s, &mut r.h.ui, &o);
    near(r.val(2, "exposure")[0], 0.7, 1e-5, "the grade of the still");
}
#[test]
#[ignore = "timing; run alone"]
fn scopes_cost_on_the_gpu() {
    use pn_render::scopes::{AnalyzeOpts, Scope, ScopeStyle, Source, analyze};
    let q = &pn_gpu::gpu().main;
    let tex = q.texture(3840, 2160, pn_gpu::fmt::RGBA16F);
    let src = Source { tex, space: pn_color::space("rec709-g24"), rendering: pn_render::Rendering::default() };
    let want = [Scope::RgbParade, Scope::Vectorscope, Scope::Waveform, Scope::Histogram];
    let mut best = f64::MAX;
    for _ in 0..20 {
        let mut c = q.cmd("scopes");
        let a = analyze(&mut c, q, &src, &want, &AnalyzeOpts::default()).unwrap();
        for k in want {
            a.draw(&mut c, q, k, &ScopeStyle::default(), 800, 400).unwrap();
        }
        best = best.min(c.commit().wait().unwrap().gpu_ms);
    }
    println!("four scopes of a UHD frame: {best:.2} ms");
    assert!(best < 4.0);
}
/// The rules a machine can check (a choice of the toolkit is a row or a menu by the width of its words: not the desk's), over every tab of the desk, at the three reference sizes, in both languages.
#[test]
fn the_page_keeps_the_rules() {
    let mut all: Vec<String> = vec![];
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        let mut r = Rig::sized(w, h);
        r.run("command window.circle");
        r.wait(0.4);
        for (a, b) in [("wheels", "curves"), ("log", "hue"), ("hdr", "qualifier"), ("bars", "windows"), ("mixer", "tracker"), ("wheels", "detail"), ("wheels", "key")] {
            r.run(&format!("click inspector/tabs/{a}\nclick secondary/tabs/{b}\nmouse 2 2"));
            let sh = &mut r.sh;
            let v = r.h.consistency_audit(&mut |ui| sh.ui(ui));
            all.extend(v.iter().filter(|v| ["inspector", "secondary", "nodes", "scopes", "shots"].iter().any(|p| v.path.contains(&format!("color/{p}")))).filter(|v| !v.path.contains("nr_radius") && !v.path.contains("nr_mode")).map(|v| format!("{w}x{h} {a}/{b}: {v}")));
        }
    }
    all.sort();
    all.dedup();
    assert!(all.is_empty(), "{} violations\n{}", all.len(), all.join("\n"));
}
/// G-98: tracking and outlines switch nothing on; that what they work on is off is said before they start, and in something that is off they
/// do not start.
#[test]
fn background_work_says_what_is_off_before_it_starts() {
    let mut r = Rig::new();
    let (_, b) = two_nodes(&mut r);
    let node = format!("node:{}/{b}", CLIPS[0]);
    r.call("grade_node", json!({"op": "window_add", "node": node, "shape": "circle"}));
    r.step(2);
    let w = in_node(&r, b).windows[0].id;
    let window = format!("window:{w}");
    let ask = |r: &mut Rig| {
        let n = r.sh.s.notices.len();
        let ok = pn_views::awake::may_start(&mut r.sh.s, &mut r.h.ui, &window);
        (ok, r.sh.s.notices[n..].iter().map(|x| x.text.clone()).collect::<Vec<_>>())
    };
    assert_eq!(ask(&mut r), (true, vec![]));
    r.call("grade_node", json!({"op": "window_set", "window": window, "enabled": false}));
    r.step(2);
    let (ok, said) = ask(&mut r);
    assert!(ok && said.len() == 1 && said[0].ends_with(" is off: the result is seen when it is on"), "{said:?}");
    r.call("param_set", json!({"target": node, "values": {"enabled": false}}));
    r.step(2);
    let (ok, said) = ask(&mut r);
    assert!(!ok && said.len() == 1 && said[0].ends_with(" is off: switch it on first"), "{said:?}");
    assert!(in_node(&r, b).windows[0].disabled, "nothing was switched on");
}
/// A node is taken off its wires and stays in the graph, two change places, and the picture is compared with that without the node.
#[test]
fn nodes_are_taken_out_swapped_and_compared_by_hand() {
    let mut r = Rig::new();
    let (a, b) = two_nodes(&mut r);
    let order = |r: &Rig| {
        let g = r.clip(0).grade.clone().unwrap();
        (g.output, g.node(a).unwrap().inputs.clone(), g.node(b).unwrap().inputs.clone(), g.nodes.len())
    };
    assert_eq!(order(&r), (b, vec![0], vec![a], 2));
    let n = r.undo_steps();
    assert_eq!(r.h.ui.cmds.reason("node.swap"), Some("Choose two nodes of one graph"));
    r.run("command node.extract");
    assert_eq!((order(&r), r.undo_steps()), ((a, vec![0], vec![a], 2), n + 1), "node 02 is off the wires");
    r.run("key cmd+z");
    assert_eq!(order(&r), (b, vec![0], vec![a], 2));
    // both chosen: they change places, as one step
    r.run("click nodes/graph/node.1\nmods cmd\nclick nodes/graph/node.2\nmods");
    r.run("command node.swap");
    assert_eq!((order(&r), r.undo_steps()), ((a, vec![b], vec![0], 2), n + 1));
    r.run("key cmd+z");
    r.run("click nodes/graph/node.2");
    r.run("command node.compare");
    assert!(r.sh.s.toggles.compare && r.sh.s.viewer.reference == pn_views::viewer::Reference::Node);
    r.wait(0.4);
    let sides = r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/sides")).map(|n| n.label.clone()).unwrap_or_default();
    assert!(sides.starts_with("A Current / B Without "), "{sides}");
}
/// The last change of one clip goes to the other chosen ones, or to the rest of its group, in four ways; what cannot go says why, in the words of a person.
#[test]
fn a_change_goes_to_the_others() {
    let mut r = Rig::new();
    let reason = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).unwrap_or_default().to_string();
    let toasts = |r: &Rig| r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>();
    let exposure = |r: &Rig| [0, 1, 2].map(|i| r.val(i, "exposure")[0]);
    let set = |r: &mut Rig, i: usize, v: f32| drop(r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[i]), "values": {"exposure": v}})));
    set(&mut r, 1, 1.0);
    set(&mut r, 2, 2.0);
    set(&mut r, 0, 0.5);
    set(&mut r, 0, 0.6);
    // nobody follows
    r.step(2);
    for id in ["grade.ripple", "grade.rippleOffset", "grade.ripplePercent", "grade.appendNode"] {
        assert!(reason(&r, id).contains("Choose the clips that should follow"), "{id}: '{}'", reason(&r, id));
    }
    // the other chosen ones do
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(CLIPS[0]), Obj::Clip(CLIPS[2])]);
    r.step(3);
    // (the one that was changed last is whose change it is, not the one that was chosen last and is shown)
    assert_eq!(r.sh.s.target_node().unwrap().0, CLIPS[2]);
    let other = 2;
    let n = r.undo_steps();
    for (id, want) in [("grade.ripple", 0.6), ("grade.rippleOffset", 2.1), ("grade.ripplePercent", 2.4)] {
        assert_eq!(reason(&r, id), "");
        r.run(&format!("command {id}"));
        let e = exposure(&r);
        near(e[other], want, 1e-5, id);
        assert!(e[0] == 0.6 && e[1] == 1.0 && r.undo_steps() == n + 1, "{id}: {e:?}");
        assert!(r.sh.s.app.engine.doc.history().last().unwrap().label.contains("Ripple change"), "{:?}", r.sh.s.app.engine.doc.history().last().unwrap().label);
        assert!(toasts(&r).iter().any(|t| t.contains("Clips that follow: 1")), "{:?}", toasts(&r));
        r.run("key cmd+z");
        assert_eq!(exposure(&r), [0.6, 1.0, 2.0]);
    }
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(CLIPS[2]), Obj::Clip(CLIPS[0])]);
    r.step(3);
    r.run("command grade.appendNode");
    let g = r.clip(other).grade.clone().unwrap();
    assert!(g.nodes.len() == 2 && g.node(g.output).unwrap().params.value(schemas::node(), "exposure", Time::ZERO)[0] == 0.6);
    r.run("key cmd+z");
    // the node that is shown goes, whichever it is
    let m = r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[0])}))["node"].as_u64().unwrap();
    let one = r.node(0).id;
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(CLIPS[2]), Obj::Clip(CLIPS[0])]);
    r.sh.s.set_sub(Obj::Node(CLIPS[0], one));
    r.step(3);
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], one)));
    r.run("command grade.appendNode");
    let g = r.clip(2).grade.clone().unwrap();
    assert!(g.nodes.len() == 2 && g.node(g.output).unwrap().params.value(schemas::node(), "exposure", Time::ZERO)[0] == 0.6 && one != m);
    r.run("key cmd+z");
    r.call("grade_node", json!({"op": "remove", "clip": format!("clip:{}", CLIPS[0]), "node": m}));
    // what stops at a limit, and what has no counterpart, is said
    set(&mut r, 2, 11.9);
    set(&mut r, 0, 1.6);
    r.run("command grade.rippleOffset");
    assert!(r.val(2, "exposure")[0] == 12.0 && toasts(&r).iter().any(|t| t.contains("Of them up to a limit: 1")), "{:?}", toasts(&r));
    let m = r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[0])}))["node"].as_u64().unwrap();
    r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[1])}));
    r.call("param_set", json!({"target": format!("node:{}/{m}", CLIPS[0]), "values": {"tint": 4.0}}));
    r.sh.s.sel = pn_ui::prelude::Selection::of(CLIPS.map(Obj::Clip));
    r.step(3);
    r.run("command grade.ripple");
    assert!(r.clip(1).grade.as_ref().unwrap().nodes[1].params.find("tint").is_some() && r.clip(2).grade.as_ref().unwrap().nodes.len() == 1);
    assert!(toasts(&r).iter().any(|t| t.contains("follow: 1. Without that node or window: 1")), "{:?}", toasts(&r));
    // refused by the command, in words
    r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[0])}));
    let n = r.undo_steps();
    r.run("command grade.ripple");
    assert!(r.undo_steps() == n && toasts(&r).iter().any(|t| t.contains("append the node instead")), "{:?}", toasts(&r));
    set(&mut r, 0, 0.0);
    set(&mut r, 0, 0.3);
    r.run("command grade.ripplePercent");
    assert!(toasts(&r).iter().any(|t| t.contains("nothing is a percentage of that")), "{:?}", toasts(&r));
    // one clip is chosen: the rest of its group follows
    r.call("grade_group", json!({"op": "add", "clips": [format!("clip:{}", CLIPS[0]), format!("clip:{}", CLIPS[1])], "name": "Night"}));
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(CLIPS[0])]);
    r.step(3);
    r.run("command grade.ripple");
    let e = exposure(&r);
    assert!(e[1] == 0.3 && e[2] == 12.0, "{e:?}");
}
/// color-groups by hand: where the graph of a group is shown, versions are those of the group, with the same keys, cards and verbs; a group is collapsed
/// into its clips, and they look as they did.
#[test]
fn a_group_has_versions_and_is_collapsed() {
    let mut r = Rig::new();
    r.sh.s.sel = pn_ui::prelude::Selection::of(CLIPS.map(Obj::Clip));
    r.step(2);
    r.run("command grade.group");
    let g = r.clip(0).group;
    r.call("grade_group", json!({"op": "grade", "group": format!("group:{g}"), "side": "after"}));
    let n = r.p().groups[0].post.as_ref().unwrap().nodes[0].id;
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(CLIPS[0])]);
    r.step(2);
    assert!(r.sh.s.group_shown().is_none() && r.h.ui.cmds.reason("version.next").is_some());
    r.sh.s.set_sub(Obj::Node(g, n));
    r.step(3);
    assert_eq!(r.sh.s.group_shown().map(|x| x.id), Some(g));
    let gain = |r: &mut Rig, v: f32| drop(r.call("param_set", json!({"target": format!("node:{g}/{n}"), "values": {"gain": [1.0, 1.0, 1.0, v]}})));
    let plain = r.pixel();
    gain(&mut r, 0.5);
    r.run("key v");
    assert!(r.p().groups[0].versions.len() == 2 && r.clip(0).versions.is_empty(), "a version of the group, not of the clip");
    gain(&mut r, 1.5);
    r.run("key shift+v");
    near(r.pixel()[0], plain[0] * 0.5, 0.003, "the first version");
    r.run("key alt+v");
    near(r.pixel()[0], plain[0] * 1.5, 0.003, "the second");
    // its cards stand where those of a clip do
    r.run("command still.show");
    r.run("click secondary/looks/gallery.view/versions\nwait 0.5");
    let cards: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.contains("looks/2/cards") && n.role == pn_ui::prelude::Role::GridItem).map(|n| n.path.clone()).collect();
    assert_eq!(cards.len(), 2, "{}", r.h.dump());
    r.run(&format!("dblclick {}", cards[0]));
    near(r.pixel()[0], plain[0] * 0.5, 0.003, "by its card");
    assert_eq!(r.p().groups[0].version, "1");
    // (one that is chosen is still of the group)
    assert!(r.sh.s.sub.iter().any(|o| *o == Obj::Version(g, 0)) && r.sh.s.group_shown().is_some(), "{:?}", r.sh.s.sub.to_vec());
    // its verbs are of the group's version
    r.sh.s.set_sub(Obj::Version(g, 1));
    r.step(2);
    r.run("command object.remove");
    assert!(r.p().groups[0].versions.len() == 1, "{:?}", r.p().groups[0].versions.iter().map(|v| &v.name).collect::<Vec<_>>());
    r.run("key cmd+z");
    // collapsed: the picture stays, the group goes
    r.sh.s.sel = pn_ui::prelude::Selection::of(CLIPS.map(Obj::Clip));
    r.step(2);
    let was = r.pixel();
    let steps = r.sh.s.app.engine.doc.position().0;
    r.run("command grade.collapse");
    assert!(r.p().groups.is_empty() && r.sh.s.app.engine.doc.position().0 == steps + 1 && r.pixel() == was);
    assert!((0..3).all(|i| r.clip(i).group == 0 && r.clip(i).grade.is_some()));
    assert_eq!(r.h.ui.cmds.reason("grade.collapse"), Some("It is in no group"));
}

/// The graph of a group that is shown is the one that is worked on: wires that are taken off its output and nodes that are put behind its source are of it,
/// and the other graph of the group stays as it is.
#[test]
fn the_shown_graph_of_a_group_is_worked_on() {
    let mut r = Rig::new();
    r.sh.s.sel = pn_ui::prelude::Selection::of(CLIPS.map(Obj::Clip));
    r.step(2);
    r.run("command grade.group");
    let g = r.clip(0).group;
    for side in ["before", "after"] {
        r.call("grade_group", json!({"op": "grade", "group": format!("group:{g}"), "side": side}));
    }
    let node = |r: &Rig, after: bool| { let p = r.p(); let x = &p.groups[0]; if after { x.post.clone() } else { x.pre.clone() }.unwrap().nodes[0].id };
    for after in [false, true] {
        r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(CLIPS[0])]);
        r.step(2);
        let n = node(&r, after);
        r.sh.s.set_sub(Obj::Node(g, n));
        r.step(4);
        r.run(if after { "click nodes/tools/nodes.side/after" } else { "click nodes/tools/nodes.side/before" });
        r.step(3);
        let both = |r: &Rig| { let p = r.p(); let x = &p.groups[0]; if after { (x.post.clone().unwrap(), x.pre.clone().unwrap()) } else { (x.pre.clone().unwrap(), x.post.clone().unwrap()) } };
        let was = both(&r);
        // the wire to the output is pulled off
        r.run("drag nodes/graph/output.in0 0 120 6");
        r.run("key escape");
        let now = both(&r);
        assert!(now.0.output == 0 && now.0.nodes.len() == 1 && now.1 == was.1, "after {after}: {} {}", now.0.output, now.1 == was.1);
        r.run("key cmd+z");
        assert!(both(&r) == was);
        // a node behind the source, where the wire was let go
        r.run("drag nodes/graph/source.out0 60 120 6");
        let item = r.h.tree().nodes.iter().find(|x| x.label == r.h.ui.cmds.label("node.add") && x.role == pn_ui::prelude::Role::MenuItem).map(|x| x.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
        r.run(&format!("click {item}"));
        let now = both(&r);
        assert!(now.0.nodes.len() == 2 && now.1 == was.1, "after {after}: {} nodes, the other {}", now.0.nodes.len(), now.1.nodes.len());
        let new = now.0.nodes.iter().find(|x| x.id != n).unwrap();
        assert_eq!((new.inputs.clone(), now.0.output), (vec![0], n), "it reads the source, nothing reads it yet");
    }
}
/// color-shared-nodes by hand: a node goes to the other chosen clips, is the same in all of them, locked with the reason said, listed, put into another clip
/// from the menu, and one clip's own again.
#[test]
fn a_node_is_shared_by_hand() {
    let mut r = Rig::new();
    let sel = |r: &mut Rig, v: &[usize]| {
        r.sh.s.sel = pn_ui::prelude::Selection::of(v.iter().map(|i| Obj::Clip(CLIPS[*i])));
        r.step(3);
    };
    let reason = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).unwrap_or_default().to_string();
    let shared = |r: &Rig, i: usize| r.clip(i).grade.as_ref().and_then(|g| g.nodes.iter().find(|n| !n.shared.is_empty()).cloned());
    sel(&mut r, &[0]);
    r.run("key alt+n");
    for id in ["node.unlink", "node.lock", "node.uses"] {
        assert_eq!(reason(&r, id), "The node is not shared", "{id}");
    }
    sel(&mut r, &[1, 0]);
    let n = r.undo_steps();
    assert_eq!(reason(&r, "node.share"), "");
    r.run("command node.share");
    assert_eq!(r.undo_steps(), n + 1);
    let (a, b) = (shared(&r, 0).unwrap(), shared(&r, 1).unwrap());
    assert!(a.shared == b.shared && a.label == "Shared 1" && b.label == "Shared 1" && a.id != b.id);
    // a slider in one is one in both
    sel(&mut r, &[0]);
    let at = r.clip(0).grade.as_ref().unwrap().nodes.iter().position(|n| n.id == a.id).unwrap() + 1;
    r.run(&format!("click nodes/graph/node.{at}"));
    r.typed("inspector/top/exposure/value", 0.5);
    let of = |r: &Rig, i: usize| shared(r, i).unwrap().params.value(schemas::node(), "exposure", Time::ZERO)[0];
    assert_eq!((of(&r, 0), of(&r, 1)), (0.5, 0.5));
    assert_eq!(reason(&r, "node.share"), "The node is shared already: choose more clips to put it into");
    // locked: the slider does nothing and the reason is said
    r.run("command node.lock");
    assert!(shared(&r, 0).unwrap().locked && shared(&r, 1).unwrap().locked);
    let n = r.undo_steps();
    r.typed("inspector/top/exposure/value", 0.9);
    assert_eq!((of(&r, 0), of(&r, 1), r.undo_steps()), (0.5, 0.5, n));
    let said: Vec<String> = r.sh.s.notices.iter().map(|n| n.text.clone()).chain([r.h.ui.hint().to_string()]).collect();
    assert!(said.iter().any(|t| t.contains("The shared node Shared 1 is locked: unlock it")), "{said:?}");
    r.run("key escape\ncommand node.lock");
    assert!(!shared(&r, 1).unwrap().locked);
    // into a third clip by the menu of the panel
    sel(&mut r, &[2]);
    assert!(shared(&r, 2).is_none());
    let before = r.undo_steps();
    let item = |r: &Rig, label: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.label == label).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {label}\n{}", r.h.dump()));
    r.run("click nodes/tools/nodes.add\nwait 0.2");
    let sub = item(&r, "Shared nodes");
    r.run(&format!("click {sub}\nwait 0.2"));
    let name = item(&r, "Shared 1");
    r.run(&format!("click {name}\nwait 0.2"));
    assert_eq!((of(&r, 2), r.undo_steps()), (0.5, before + 1));
    // the clips that have it
    sel(&mut r, &[0]);
    r.run(&format!("click nodes/graph/node.{at}\ncommand node.uses"));
    let v: std::collections::BTreeSet<pn_base::Id> = r.sh.s.sel.iter().filter_map(|o| if let Obj::Clip(c) = o { Some(*c) } else { None }).collect();
    assert_eq!(v, CLIPS[..3].iter().copied().collect());
    // one clip's own
    sel(&mut r, &[0]);
    r.run(&format!("click nodes/graph/node.{at}\ncommand node.unlink"));
    assert!(shared(&r, 0).is_none() && shared(&r, 1).is_some());
    assert_eq!(r.clip(0).grade.as_ref().unwrap().node(a.id).unwrap().params.value(schemas::node(), "exposure", Time::ZERO)[0], 0.5);
}
/// G-81 in the menus of the node graph: a shared node that stands lit is seen in the viewer, and nothing is done until it is chosen.
#[test]
fn what_is_lit_in_a_node_menu_is_seen() {
    let mut r = Rig::new();
    r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[0])}));
    let id = r.node(0).id;
    r.call("param_set", json!({"target": format!("node:{}/{id}", CLIPS[0]), "values": {"exposure": 1.0}}));
    r.call("grade_node", json!({"op": "share", "clip": format!("clip:{}", CLIPS[0]), "node": id, "name": "Warm"}));
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(CLIPS[2])].into_iter());
    r.step(4);
    let item = |r: &Rig, label: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.label == label).map(|n| (n.path.clone(), n.rect)).unwrap_or_else(|| panic!("no {label}\n{}", r.h.dump()));
    let n = r.undo_steps();
    r.run("click nodes/tools/nodes.add\nwait 0.2");
    assert!(r.sh.s.preview.is_none());
    let (sub, _) = item(&r, "Shared nodes");
    r.run(&format!("click {sub}\nwait 0.2"));
    let (_, b) = item(&r, "Warm");
    r.run(&format!("mouse {} {}\nwait 0.5", b.cx(), b.cy()));
    assert_eq!(r.sh.s.preview.as_deref().map(|p| p.contains("Warm")), Some(true), "{:?}", r.sh.s.preview);
    assert_eq!(r.undo_steps(), n, "looking is no step");
    r.run("key escape\nkey escape\nkey escape");
    r.step(4);
    assert!(r.sh.s.preview.is_none() && r.clip(2).grade.as_ref().is_none_or(|g| g.nodes.iter().all(|n| n.shared.is_empty())));
}
/// key-auto by hand: in the mode what is typed is a key at the playhead, also the first; a control that is held while it plays is recorded, and what was seen
/// is played back within the tolerance; the mode is said in the viewer, and off again nothing has keys by itself.
#[test]
fn keys_by_themselves_and_recorded_moves() {
    let mut r = Rig::new();
    r.run("command toggle.autoKey");
    assert!(r.h.ui.cmds.is_on("toggle.autoKey") && r.sh.s.app.auto_key());
    assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("autoKey")), "the viewer says it");
    r.typed("inspector/top/exposure/value", 0.5);
    r.sh.s.playback().seek(Time::SECOND, false);
    r.step(6);
    r.typed("inspector/top/exposure/value", 1.5);
    let keys = |r: &Rig, id: &str| r.node(0).params.keys(id).map(|k| k.to_vec()).unwrap_or_default();
    let k = keys(&r, "exposure");
    assert_eq!(k.iter().map(|k| ((k.t - r.clip(0).key_origin).secs(), k.v[0])).collect::<Vec<_>>(), [(0.0, 0.5), (1.0, 1.5)]);
    // a hand on the saturation while it plays
    r.sh.s.playback().seek(Time::ZERO, false);
    r.step(6);
    let n = r.undo_steps();
    let b = r.rect("inspector/top/contrast/value");
    let (x, y) = (b.cx(), b.cy());
    r.run("key space");
    assert!(r.sh.s.f.playing);
    r.run(&format!("down {x} {y}"));
    let mut seen: Vec<(Time, f32)> = vec![];
    for i in 0..24 {
        r.run(&format!("mouse {} {y}", x + 4.0 * i as f32));
        std::thread::sleep(std::time::Duration::from_millis(25));
        r.step(1);
        let c = r.clip(0);
        seen.push((r.sh.s.f.t, r.node(0).params.value(schemas::node(), "contrast", c.local_time(r.sh.s.f.t))[0]));
    }
    r.run("release\nkey space");
    assert_eq!(r.undo_steps(), n + 1, "one step");
    let k = keys(&r, "contrast");
    assert!(k.len() >= 2 && k.len() <= 50 && k.windows(2).all(|w| w[0].t < w[1].t), "{k:?}");
    let (first, last) = (k[0], *k.last().unwrap());
    assert!(last.t - first.t > Time::SECOND / 5 && last.v[0] > first.v[0] + 0.05, "it went on while it played: {k:?}");
    let d = schemas::node().def("contrast").unwrap();
    let c = r.clip(0);
    // what was seen is what plays, within the tolerance and a frame of the time (where the hand moved between two frames)
    let frame = r.sh.s.rate().frame_dur();
    let tol = pn_model::recorded::tolerance(d) + 1e-4;
    let at = |t: Time| r.node(0).params.value(schemas::node(), "contrast", t)[0];
    let inside: Vec<_> = seen.iter().map(|s| (c.local_time(s.0), s.1)).filter(|s| s.0 >= first.t && s.0 <= last.t).collect();
    assert!(inside.len() > 8, "{inside:?}");
    for (t, v) in inside {
        let near: Vec<f32> = (-8..=8).map(|k| at(t + Time(frame.0 / 8 * k))).collect();
        let (lo, hi) = (near.iter().copied().fold(f32::MAX, f32::min), near.iter().copied().fold(f32::MIN, f32::max));
        assert!(v >= lo - tol && v <= hi + tol, "{t:?}: {v} was seen, it plays {lo} to {hi}");
    }
    // what is let go of is not recorded
    let n = r.undo_steps();
    r.run(&format!("key space\ndown {x} {y}\nmouse {} {y}\nkey escape\nrelease\nkey space", x + 30.0));
    assert_eq!((r.undo_steps(), keys(&r, "contrast")), (n, k));
    r.run("command toggle.autoKey");
    r.typed("inspector/top/pivot/value", 0.3);
    assert!(!r.node(0).params.animated("pivot") && !r.sh.s.app.auto_key());
}
/// Every tab of the secondary shows a tool of its own, the last one too.
#[test]
fn every_tab_of_the_secondary_has_its_tool() {
    let mut r = Rig::new();
    for (tab, inside) in [("warp", "warp"), ("slice", "slice"), ("curves", "curves")] {
        r.run(&format!("click secondary/tabs/{tab}"));
        r.step(4);
        let t = r.h.dump();
        assert!(t.contains(&format!("secondary/{inside}/")), "{tab} shows {inside}: {t}");
    }
    r.run("click secondary/tabs/slice");
    r.step(4);
    // four numbers stand on two lines, the softness under them
    let (a, b) = (r.rect("secondary/slice/rows/slice_red"), r.rect("secondary/slice/rows/slice_red_soft"));
    let (n, last) = (r.rect("secondary/slice/rows/slice_red/H"), r.rect("secondary/slice/rows/slice_skin"));
    assert!(n.y + n.h <= b.y && b.y >= a.y + a.h && last.y >= b.y + b.h, "{a:?} {b:?} {n:?} {last:?}");
}
/// The line of hints begins behind the last toggle of the bottom bar.
#[test]
fn the_hint_begins_behind_the_toggles() {
    for w in [1180.0, 1440.0, 1728.0] {
        let r = Rig::sized(w, 900.0);
        let t = r.h.dump();
        let place = |key: &str| -> (f32, f32) {
            let l = t.lines().find(|l| l.starts_with(key)).unwrap_or_else(|| panic!("{key}: {t}"));
            let x: f32 = l.rsplit(' ').nth(1).and_then(|p| p.split(',').next()).and_then(|x| x.parse().ok()).unwrap();
            let wide: f32 = l.rsplit(' ').next().and_then(|p| p.split('x').next()).and_then(|x| x.parse().ok()).unwrap();
            (x, wide)
        };
        let (toggle, hint) = (place("bottom/object.solo"), place("bottom/hint"));
        assert!(hint.0 >= toggle.0 + toggle.1 + 8.0, "at {w}: toggle {toggle:?}, hint {hint:?}");
    }
}
