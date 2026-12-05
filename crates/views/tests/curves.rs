//! Curves by hand (ui-spec G-20, C-29): press on the line and pull, in every channel and every hue curve, at 1x and 2x.
//! Expectations come from the specification: a new point follows the hand like one that was there, a click changes nothing, `Esc` takes
//! everything back, one gesture is one step, a press on another channel's line makes it active, empty canvas is the marquee.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_ui::prelude::{Headless, Role};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

const CLIP: Id = 51;
const TONE: [(CurveKind, &str); 4] = [(CurveKind::Y, "y"), (CurveKind::R, "r"), (CurveKind::G, "g"), (CurveKind::B, "b")];
const HUE: [(CurveKind, &str); 6] = [
    (CurveKind::HueHue, "hue_hue"),
    (CurveKind::HueSat, "hue_sat"),
    (CurveKind::HueLum, "hue_lum"),
    (CurveKind::LumSat, "lum_sat"),
    (CurveKind::SatSat, "sat_sat"),
    (CurveKind::SatLum, "sat_lum"),
];
fn periodic(k: CurveKind) -> bool {
    matches!(k, CurveKind::HueHue | CurveKind::HueSat | CurveKind::HueLum)
}
fn tone(k: CurveKind) -> bool {
    TONE.iter().any(|t| t.0 == k)
}
/// Height of the curve at `x`.
fn eval(p: &[[f32; 2]], k: CurveKind, x: f32) -> f32 {
    if tone(k) { pn_color::eval_curve(p, x, false, x) } else { pn_color::eval_curve(p, x, periodic(k), 0.5) }
}
struct Rig {
    sh: Shell,
    h: Headless,
    /// Path of the canvas.
    at: &'static str,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new(scale: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let mut c = Clip { id: CLIP, name: "Shot".into(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 2, ..Default::default() };
        let s = schemas::generator("solid").unwrap();
        c.gen_params.set(s, s.defs[0].id, [0.5, 0.35, 0.2, 1.0], None).unwrap();
        let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, scale), at: "secondary/curves/curves", _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIP), None);
        r.step(4);
        r
    }
    /// The hue curve `k` in the panel.
    fn hue(scale: f32, k: &str) -> Rig {
        let mut r = Rig::new(scale);
        r.run("click secondary/tabs/hue");
        r.at = "secondary/hue/hue";
        let find = |r: &Rig, of: &str| r.h.tree().nodes.iter().find(|n| n.path.contains(of) && n.path.ends_with(&format!("/{k}"))).map(|n| n.path.clone());
        let mut n = find(&r, "hue_type");
        // (a menu, where the words of some language are too long for a row)
        if n.is_none() && k != "hue_hue" {
            r.run("click secondary/hue/desk.hue_type");
            n = find(&r, "popup")
        }
        match n {
            Some(p) => r.run(&format!("click {p}")),
            None if k == "hue_hue" => {}
            None => panic!("no choice {k}\n{}", r.h.dump().lines().filter(|l| l.contains("hue")).collect::<Vec<_>>().join("\n")),
        }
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
            panic!("{script}: {e:#}");
        }
        self.step(3);
    }
    fn node(&self) -> Node {
        let p = self.sh.s.app.engine.doc.snapshot();
        let c = p.active().unwrap().clip(CLIP).unwrap().clone();
        c.grade.as_ref().map(|g| g.nodes[0].clone()).unwrap_or_default()
    }
    fn curve(&self, k: CurveKind) -> Vec<[f32; 2]> {
        self.node().curves.get(k).clone()
    }
    /// What the project holds, whatever the curve looked like before.
    fn set(&mut self, name: &str, pts: &[[f32; 2]]) {
        self.call("grade", json!({"op": "set_curve", "targets": [self.target()], "curve": name, "points": pts}));
    }
    fn target(&self) -> String {
        format!("node:{CLIP}/{}", self.node().id.max(1))
    }
    fn call(&mut self, tool: &str, a: Value) {
        if let Err(e) = self.sh.s.app.call(&Ctx::none(), tool, a) {
            panic!("{tool}: {e:#}");
        }
        self.step(4);
    }
    /// Edits that undo would take back.
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn undo(&mut self) {
        self.sh.s.app.engine.doc.undo();
        self.step(4);
    }
    fn area(&self) -> Rect {
        self.h.tree().find(self.at).unwrap_or_else(|| panic!("no {}\n{}", self.at, self.h.dump())).rect
    }
    /// Where `x`, `y` of the curve are on the screen.
    fn xy(&self, x: f32, y: f32) -> (f32, f32) {
        let a = self.area();
        (a.x + a.w * x, a.y + a.h * (1.0 - y))
    }
    /// On the line at `x`.
    fn on(&self, k: CurveKind, x: f32) -> (f32, f32) {
        self.xy(x, eval(&self.curve(k), k, x))
    }
    /// Down, along and up in steps of a hand.
    fn pull(&mut self, from: (f32, f32), by: (f32, f32)) {
        self.run(&self.way(from, by, "up", 8));
    }
    fn way(&self, from: (f32, f32), by: (f32, f32), end: &str, moves: usize) -> String {
        let mut s = format!("down {} {}", from.0, from.1);
        for i in 1..=moves {
            let f = i as f32 / moves as f32;
            s += &format!("\nmouse {} {}", from.0 + by.0 * f, from.1 + by.1 * f);
        }
        s + &format!("\n{end} {} {}", from.0 + by.0, from.1 + by.1)
    }
    fn pixel(&self) -> [f32; 3] {
        let q = self.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
        let img = self.sh.s.app.engine.render_frame(&q, Time::ZERO, &RenderOpts::new(64, 36)).unwrap();
        let c = img.px[18 * 64 + 32];
        [c[0], c[1], c[2]]
    }
    fn channel(&mut self, key: &str) {
        let n = self.h.tree().nodes.iter().find(|n| n.path.contains("channels/") && (n.path.ends_with(&format!("/{key}")) || n.path.ends_with(&format!("##{key}"))));
        let p = n.map(|n| n.path.clone()).unwrap_or_else(|| {
            panic!("no channel {key}\n{}", self.h.dump().lines().filter(|l| l.contains("channels")).collect::<Vec<_>>().join("\n"))
        });
        self.run(&format!("click {p}"));
    }
}
fn near(a: f32, b: f32, tol: f32, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} instead of {b}");
}
/// What a point that was there does when it is pulled the same way: new points must do the same.
fn pull_old(r: &mut Rig, k: CurveKind, x: f32, by: (f32, f32), moves: usize) -> [f32; 2] {
    let name = TONE.iter().chain(&HUE).find(|t| t.0 == k).unwrap().1;
    let y = eval(&[], k, x);
    r.set(name, &[[0.0, eval(&[], k, 0.0)], [x, y], [1.0, eval(&[], k, 1.0)]]);
    let (px, py) = r.xy(x, y);
    r.run(&r.way((px, py), by, "up", moves));
    let v = r.curve(k);
    let p = *v.iter().min_by(|a, b| (a[0] - x).abs().total_cmp(&(b[0] - x).abs())).unwrap();
    r.set(name, &[]);
    p
}
#[test]
fn a_new_point_follows_the_hand_like_an_old_one() {
    for scale in [1.0, 2.0] {
        for (k, key) in TONE {
            let mut r = Rig::new(scale);
            r.channel(key);
            let a = r.area();
            // (moves: a slow hand, a fast one, a frame that was late)
            for (x, by, moves) in [(0.5f32, (0.0f32, -60.0f32), 8), (0.5, (0.0, 60.0), 2), (0.35, (25.0, -40.0), 1), (0.65, (-30.0, 20.0), 4)] {
                let old = pull_old(&mut r, k, x, by, moves);
                let n = r.steps();
                r.run(&r.way(r.on(k, x), by, "up", moves));
                let v = r.curve(k);
                assert_eq!(v.len(), 3, "{scale} {key} {x} {by:?}: one point and the ends: {v:?}");
                near(v[1][0], old[0], 4.0 / a.w, &format!("{scale} {key} x after {by:?}"));
                near(v[1][1], old[1], 4.0 / a.h, &format!("{scale} {key} y after {by:?}"));
                assert_eq!(r.steps(), n + 1, "{scale} {key}: one gesture is one step");
                assert!(matches!(r.sh.s.sub.to_vec().first(), Some(Obj::Point(..))), "{scale} {key}: the new point is the subject");
                r.undo();
                assert!(r.curve(k).is_empty(), "{scale} {key}: one undo: {:?}", r.curve(k));
                r.sh.s.app.engine.doc.redo();
                r.step(4);
                assert_eq!(r.curve(k), v, "{scale} {key}: redo");
                r.undo();
            }
            let other: Vec<_> = TONE.iter().filter(|t| t.0 != k).map(|t| r.curve(t.0)).collect();
            assert!(other.iter().all(|v| v.is_empty()), "{key} changed another channel: {other:?}");
        }
    }
}
#[test]
fn together_pulls_three_channels() {
    for scale in [1.0, 2.0] {
        let mut r = Rig::new(scale);
        r.channel("r");
        let p = r.h.tree().nodes.iter().find(|n| n.role == Role::Checkbox && n.label.contains("Together")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
        r.run(&format!("click {p}"));
        let n = r.steps();
        r.pull(r.on(CurveKind::R, 0.5), (0.0, -60.0));
        let v = r.curve(CurveKind::R);
        assert!(v.len() == 3 && v[1][1] > 0.52, "{v:?}");
        assert_eq!((r.curve(CurveKind::G), r.curve(CurveKind::B)), (v.clone(), v));
        assert!(r.curve(CurveKind::Y).is_empty());
        assert_eq!(r.steps(), n + 1);
    }
}
#[test]
fn every_hue_curve_is_pulled_too() {
    for scale in [1.0, 2.0] {
        for (k, key) in HUE {
            let mut r = Rig::hue(scale, key);
            let n = r.steps();
            r.pull(r.on(k, 0.4), (10.0, -30.0));
            let v = r.curve(k);
            let a = r.area();
            let p = v.iter().min_by(|a, b| (a[0] - 0.4).abs().total_cmp(&(b[0] - 0.4).abs())).unwrap_or_else(|| panic!("{scale} {key}: nothing was made"));
            near(p[0], 0.4 + 10.0 / a.w, 0.02, &format!("{scale} {key} x"));
            near(p[1], 0.5 + 30.0 / a.h, 5.0 / a.h, &format!("{scale} {key} y"));
            assert_eq!(r.steps(), n + 1, "{scale} {key}: one step");
            r.undo();
            assert!(r.curve(k).is_empty(), "{scale} {key}: {:?}", r.curve(k));
            // a click changes nothing, and Esc takes a pull back
            let n = r.steps();
            r.pull(r.on(k, 0.6), (0.0, 0.0));
            assert_eq!((r.curve(k), r.steps()), (vec![], n), "{scale} {key}: click");
            let f = r.on(k, 0.25);
            r.run(&r.way(f, (0.0, -30.0), "key escape\nup", 8));
            assert_eq!((r.curve(k), r.steps()), (vec![], n), "{scale} {key}: Esc");
        }
    }
}
const BENT: [&[[f32; 2]]; 2] = [&[[0.0, 0.0], [0.3, 0.5], [0.7, 0.6], [1.0, 1.0]], &[[0.0, 0.0], [0.45, 0.05], [0.55, 0.95], [1.0, 1.0]]];
const STRAIGHT: [&[[f32; 2]]; 2] = [&[], &[[0.0, 0.0], [0.4, 0.4], [1.0, 1.0]]];
/// No step, no data, the same picture; the curve becomes the subject.
#[test]
fn a_click_changes_nothing() {
    for scale in [1.0, 2.0] {
        for (k, key) in TONE {
            for base in STRAIGHT.iter().chain(&BENT) {
                let mut r = Rig::new(scale);
                r.channel(key);
                r.set(key, base);
                let (before, px, n) = (r.curve(k), r.pixel(), r.steps());
                for x in [0.5f32, 0.12, 0.88, 0.62] {
                    let from = r.on(k, x);
                    r.run(&format!("down {} {}\nup {} {}", from.0, from.1, from.0, from.1));
                    assert_eq!((r.curve(k), r.steps()), (before.clone(), n), "{scale} {key} {base:?} click at {x}");
                    let s = r.h.ui.subject().to_string();
                    assert!(s.contains(&format!(".curves.{key}")), "{scale} {key}: the curve is the subject: {s}");
                }
                assert_eq!(r.pixel(), px, "{scale} {key} {base:?}");
            }
        }
    }
}
/// How far two lines are apart: the largest perpendicular distance, the largest change of an output where the old slope is at most 3, and
/// anywhere.
fn apart(old: &[[f32; 2]], new: &[[f32; 2]], k: CurveKind) -> (f32, f32, f32) {
    const N: usize = 400;
    let line = |p: &[[f32; 2]]| -> Vec<[f32; 2]> { (0..=N).map(|i| i as f32 / N as f32).map(|x| [x, eval(p, k, x)]).collect() };
    let (a, b) = (line(old), line(new));
    let to = |p: &[f32; 2], l: &[[f32; 2]]| -> f32 {
        l.windows(2).fold(f32::MAX, |m, s| {
            let (d, e) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [p[0] - s[0][0], p[1] - s[0][1]]);
            let t = ((e[0] * d[0] + e[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
            m.min((e[0] - d[0] * t).hypot(e[1] - d[1] * t))
        })
    };
    let across = a.iter().map(|p| to(p, &b)).chain(b.iter().map(|p| to(p, &a))).fold(0.0, f32::max);
    let (mut flat, mut any) = (0.0f32, 0.0f32);
    for i in 0..=N {
        let (l, r) = (i.saturating_sub(1), (i + 1).min(N));
        let slope = ((a[r][1] - a[l][1]) / (a[r][0] - a[l][0])).abs();
        let d = (a[i][1] - b[i][1]).abs();
        any = any.max(d);
        if slope <= 3.0 {
            flat = flat.max(d)
        }
    }
    (across, flat, any)
}
/// The explicit way adds the point where the line is: a straight line stays, a bent one moves by little (C-29).
#[test]
fn option_click_adds_a_point_on_the_line() {
    for scale in [1.0, 2.0] {
        for (k, key) in TONE {
            for (base, straight) in STRAIGHT.iter().map(|b| (b, true)).chain(BENT.iter().map(|b| (b, false))) {
                let mut r = Rig::new(scale);
                r.channel(key);
                r.set(key, base);
                for x in [0.5f32, 0.12, 0.88, 0.62] {
                    let (before, n, (px, py)) = (r.curve(k), r.steps(), r.on(k, x));
                    r.run(&format!("mods alt\ndown {px} {py}\nup {px} {py}\nmods"));
                    let v = r.curve(k);
                    assert_eq!((v.len(), r.steps()), (before.len().max(2) + 1, n + 1), "{scale} {key} {base:?} at {x}: {v:?}");
                    let (across, flat, any) = apart(&before, &v, k);
                    println!("MOVED {scale} {key} {base:?} at {x}: across {across:.4}, output {flat:.4} where the slope is at most 3, {any:.4} anywhere");
                    let (a, f, w) = if straight { (1e-4, 1e-4, 1e-4) } else { (0.01, 0.02, 0.04) };
                    assert!(across <= a && flat <= f && any <= w, "{scale} {key} {base:?}: the point at {x} moved the line by {across} across, {flat} at slopes up to 3, {any} anywhere");
                }
            }
        }
    }
}
#[test]
fn near_the_ends_and_on_steep_parts() {
    for scale in [1.0, 2.0] {
        for (k, key) in TONE {
            for x in [0.03f32, 0.97] {
                let mut r = Rig::new(scale);
                r.channel(key);
                r.pull(r.on(k, x), (0.0, if x < 0.5 { -40.0 } else { 40.0 }));
                let v = r.curve(k);
                assert!(v.first() == Some(&[0.0, 0.0]) && v.last() == Some(&[1.0, 1.0]) && v.len() == 3, "{scale} {key} {x}: the ends stay: {v:?}");
                assert!(if x < 0.5 { v[1][1] > x + 0.05 } else { v[1][1] < x - 0.05 }, "{scale} {key} {x}: {v:?}");
            }
            // the end itself is a point that is there: it is moved, nothing is made
            let mut r = Rig::new(scale);
            r.channel(key);
            r.pull(r.xy(0.0, 0.0), (0.0, -50.0));
            let v = r.curve(k);
            assert!(v.len() == 2 && v[0][0] == 0.0 && v[0][1] > 0.05, "{scale} {key}: {v:?}");
            // where the line is steep the pointer is far from it in y but near in distance
            let steep = [[0.0, 0.0], [0.45, 0.05], [0.55, 0.95], [1.0, 1.0]];
            let mut r = Rig::new(scale);
            r.channel(key);
            r.set(key, &steep);
            for (dx, dy) in [(0.0f32, 0.0f32), (3.0, 0.0), (-3.0, 0.0), (0.0, 3.0)] {
                let (x, y) = r.on(k, 0.5);
                let n = r.steps();
                r.pull((x + dx, y + dy), (0.0, -20.0));
                let v = r.curve(k);
                assert_eq!((v.len(), r.steps()), (5, n + 1), "{scale} {key} at {dx},{dy} from the line: {v:?}");
                r.undo();
            }
        }
    }
}
#[test]
fn escape_takes_it_back() {
    for scale in [1.0, 2.0] {
        for (k, key) in TONE {
            for base in [&[][..], &[[0.0, 0.0], [0.3, 0.5], [1.0, 1.0]]] {
                let mut r = Rig::new(scale);
                r.channel(key);
                r.set(key, base);
                let (before, n, px) = (r.curve(k), r.steps(), r.pixel());
                let (from, to) = (r.on(k, 0.6), r.on(k, 0.2));
                r.run(&r.way(from, (0.0, -50.0), "key escape\nup", 8));
                assert_eq!((r.curve(k), r.steps()), (before.clone(), n), "{scale} {key} {base:?}");
                assert_eq!(r.pixel(), px, "{scale} {key}: the picture is as before");
                assert!(!r.sh.s.sub.iter().any(|o| matches!(o, Obj::Point(..))), "{scale} {key}: no point is left as the subject");
                // the next gesture is a new one
                r.pull(to, (0.0, -30.0));
                assert_eq!((r.curve(k).len(), r.steps()), (before.len().max(2) + 1, n + 1), "{scale} {key} {base:?} after Esc");
            }
        }
    }
}
#[test]
fn two_drags_in_a_row_and_neighbours() {
    for scale in [1.0, 2.0] {
        for (k, key) in TONE {
            let mut r = Rig::new(scale);
            r.channel(key);
            let n = r.steps();
            r.pull(r.on(k, 0.3), (0.0, -30.0));
            r.pull(r.on(k, 0.7), (0.0, 30.0));
            let v = r.curve(k);
            assert_eq!((v.len(), r.steps()), (4, n + 2), "{scale} {key}: {v:?}");
            // pulled past its neighbour it stops beside it
            let a = r.area();
            r.pull(r.on(k, 0.5), (a.w * 0.45, 0.0));
            let w = r.curve(k);
            assert!(w.windows(2).all(|p| p[1][0] - p[0][0] >= 0.0039), "{scale} {key}: points pass each other: {w:?}");
            assert_eq!(w.len(), 5, "{scale} {key}: {w:?}");
            // and back, step by step
            for n in [4usize, 3] {
                r.undo();
                assert_eq!(r.curve(k).len(), n, "{scale} {key}");
            }
            r.undo();
            assert!(r.curve(k).is_empty(), "{scale} {key}: {:?}", r.curve(k));
        }
    }
}
/// Y is active, the line of R is elsewhere.
fn two_lines(scale: f32) -> Rig {
    let mut r = Rig::new(scale);
    r.channel("y");
    r.set("r", &[[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]]);
    r
}
#[test]
fn a_press_on_the_line_of_another_channel_makes_it_active() {
    for scale in [1.0, 2.0] {
        for pull in [(0.0f32, 0.0f32), (0.0, 40.0), (30.0, -20.0)] {
            let mut r = two_lines(scale);
            let (y, red, n) = (r.curve(CurveKind::Y), r.curve(CurveKind::R), r.steps());
            // beside the point of R, on its line
            let at = r.on(CurveKind::R, 0.25);
            r.run(&format!("down {} {}", at.0, at.1));
            let addr = r.h.tree().find(r.at).unwrap().addr.clone();
            assert!(addr.contains(".curves.r"), "{scale} {pull:?}: active at the press, not at the release: {addr}");
            r.run(&format!("mouse {} {}\nup {} {}", at.0 + pull.0, at.1 + pull.1, at.0 + pull.0, at.1 + pull.1));
            assert_eq!((r.curve(CurveKind::Y), r.curve(CurveKind::R), r.steps()), (y, red, n), "{scale} {pull:?}: nothing is pulled");
            let addr = r.h.tree().find(r.at).unwrap().addr.clone();
            assert!(addr.contains(".curves.r"), "{scale} {pull:?}: {addr}");
        }
    }
}
#[test]
fn the_first_pull_after_an_activation() {
    for scale in [1.0, 2.0] {
        let mut r = two_lines(scale);
        let (x, y) = r.on(CurveKind::R, 0.25);
        r.run(&format!("down {x} {y}\nup {x} {y}"));
        let (n, luma) = (r.steps(), r.curve(CurveKind::Y));
        // the same line, the same place: the next press pulls
        r.pull(r.on(CurveKind::R, 0.25), (0.0, -30.0));
        let v = r.curve(CurveKind::R);
        assert_eq!((v.len(), r.steps()), (4, n + 1), "{scale}: {v:?}");
        assert!(v[1][1] > 0.4 && v[1][0] > 0.2 && v[1][0] < 0.3, "{scale}: {v:?}");
        assert_eq!(r.curve(CurveKind::Y), luma);
        // and Y again, by its own line, with a first pull of its own
        let at = r.on(CurveKind::Y, 0.8);
        r.run(&format!("down {} {}\nup {} {}", at.0, at.1, at.0, at.1));
        r.pull(r.on(CurveKind::Y, 0.8), (0.0, 25.0));
        assert_eq!((r.curve(CurveKind::Y).len(), r.curve(CurveKind::R)), (3, v), "{scale}");
    }
}
#[test]
fn empty_canvas_is_the_marquee() {
    for scale in [1.0, 2.0] {
        for (k, key) in TONE {
            let mut r = Rig::new(scale);
            r.channel(key);
            r.set(key, &[[0.0, 0.0], [0.3, 0.5], [0.7, 0.6], [1.0, 1.0]]);
            let (before, n) = (r.curve(k), r.steps());
            let (from, to) = (r.xy(0.2, 0.92), r.xy(0.45, 0.3));
            r.pull(from, (to.0 - from.0, to.1 - from.1));
            assert_eq!((r.curve(k), r.steps()), (before.clone(), n), "{scale} {key}: nothing is made and nothing moves");
            let picked: Vec<u32> = r.sh.s.sub.iter().filter_map(|o| if let Obj::Point(_, i) = o { Some(*i) } else { None }).collect();
            assert_eq!(picked, [1], "{scale} {key}: the point inside is selected");
            // a click on the empty canvas makes nothing either
            let (x, y) = r.xy(0.1, 0.9);
            r.run(&format!("down {x} {y}\nup {x} {y}"));
            assert_eq!((r.curve(k), r.steps()), (before, n), "{scale} {key}");
        }
    }
}
/// A curve without points is the straight one: it is emptied by its button and by taking its last point away, and nothing is said about it.
#[test]
fn a_curve_is_emptied_by_hand() {
    let reset = |r: &Rig| {
        let n = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.path.ends_with("/desk.reset_curve"));
        n.map(|n| n.path.clone()).unwrap_or_else(|| panic!("no button\n{}", r.h.dump()))
    };
    let empty = |r: &Rig, k: CurveKind, steps: usize, what: &str| {
        let said: Vec<&str> = r.sh.s.notices.iter().map(|n| &*n.text).collect();
        assert!(r.curve(k).is_empty() && said.is_empty() && r.steps() == steps + 1, "{what}: {:?} {said:?} {} {steps}", r.curve(k), r.steps());
    };
    let mut r = Rig::new(1.0);
    r.set("y", &[[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]]);
    let (n, b) = (r.steps(), reset(&r));
    r.run(&format!("click {b}"));
    empty(&r, CurveKind::Y, n, "y, the button");
    for k in ["hue_hue", "lum_sat"] {
        let kind = HUE.iter().find(|h| h.1 == k).unwrap().0;
        let mut r = Rig::hue(1.0, k);
        r.set(k, &[[0.2, 0.5], [0.5, 0.7], [0.8, 0.5]]);
        let (n, b) = (r.steps(), reset(&r));
        r.run(&format!("click {b}"));
        empty(&r, kind, n, &format!("{k}, the button"));
        // the only point of it
        let mut r = Rig::hue(1.0, k);
        r.set(k, &[[0.5, 0.7]]);
        let (n, at) = (r.steps(), r.xy(0.5, 0.7));
        r.run(&format!("down {0} {1}\nup {0} {1}\nkey backspace", at.0, at.1));
        empty(&r, kind, n, &format!("{k}, its point"));
    }
}
