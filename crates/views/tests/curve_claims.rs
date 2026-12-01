//! color-curves in the interface against the picture: the line that is drawn is what the picture does to every level, also beyond the end points,
//! where it goes on straight; a point that is set by the pointer on Y, R, G, B and Together does that to the channels of the picture; the histogram
//! behind the curve is that of the picture. Lines are read from the pixels of the panel, levels from rendered frames.
//! And the marks of clipped pixels on the histogram scope.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_ui::prelude::{Headless, Role};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CLIP: Id = 51;
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    /// A generator, in a project where code values reach the picture as they are.
    fn new(generator: &str, values: Value) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let mut c = Clip { id: CLIP, name: "Shot".into(), kind: ClipKind::Generator, generator: generator.into(), dur: Time::SECOND * 2, ..Default::default() };
        let s = schemas::generator(generator).unwrap();
        for (k, v) in values.as_object().unwrap() {
            c.gen_params.set_json(s, k, v, None).unwrap();
        }
        let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 2.0), _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIP), None);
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
    fn draw(&mut self, n: usize) -> Vec<u8> {
        let mut px = vec![];
        for _ in 0..n {
            self.step(1);
            px = self.h.pixels().unwrap();
            std::thread::sleep(Duration::from_millis(3));
        }
        px
    }
    fn node(&self) -> Node {
        let p = self.sh.s.app.engine.doc.snapshot();
        let c = p.active().unwrap().clip(CLIP).unwrap().clone();
        c.grade.as_ref().map(|g| g.nodes[0].clone()).unwrap_or_default()
    }
    fn set(&mut self, curve: &str, pts: &[[f32; 2]]) {
        let t = format!("node:{CLIP}/{}", self.node().id.max(1));
        self.sh.s.app.call(&Ctx::none(), "grade", json!({"op": "set_curve", "targets": [t], "curve": curve, "points": pts})).unwrap();
        self.step(4);
    }
    fn canvas(&self) -> Rect {
        self.h.tree().find("secondary/curves/curves").unwrap_or_else(|| panic!("{}", self.h.dump())).rect
    }
    fn channel(&mut self, key: &str) {
        let n = self.h.tree().nodes.iter().find(|n| n.path.contains("channels/") && (n.path.ends_with(&format!("/{key}")) || n.path.ends_with(&format!("##{key}"))));
        let p = n.unwrap_or_else(|| panic!("no channel {key}\n{}", self.h.dump())).path.clone();
        self.run(&format!("click {p}"));
    }
    /// What the picture does: (level that goes in, levels that come out), along a grey ramp.
    fn picture(&self) -> Vec<(f32, [f32; 3])> {
        let q = self.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
        let frame = |o: RenderOpts| self.sh.s.app.engine.render_frame(&q, Time::ZERO, &o).unwrap();
        let a = frame(RenderOpts { bypass_grades: true, ..RenderOpts::new(1920, 16) });
        let b = frame(RenderOpts::new(1920, 16));
        let y = 8 * 1920;
        (0..1920).map(|x| (a.px[y + x][0], [b.px[y + x][0], b.px[y + x][1], b.px[y + x][2]])).collect()
    }
    /// The level that comes out for one that goes in.
    fn out(v: &[(f32, [f32; 3])], x: f32) -> [f32; 3] {
        v.iter().min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs())).unwrap().1
    }
    /// Height (0..1) of the drawn line of the active curve above a level, from the pixels of the panel; None where it is hidden.
    fn line(&self, px: &[u8], x: f32, color: [f32; 3]) -> Option<f32> {
        let c = self.canvas();
        let w = self.h.pixel_size().0 as usize;
        let col = ((c.x + x * c.w) * 2.0) as usize;
        // the rows that have it, together; of several (other lines cross here) the strongest
        let (mut best, mut sum, mut n) = ((0.0f64, 0.0f64), 0.0f64, 0.0f64);
        for row in (c.y * 2.0) as usize..(c.b() * 2.0) as usize + 1 {
            let i = (row.min((c.b() * 2.0) as usize - 1) * w + col) * 4;
            let p = [px[i], px[i + 1], px[i + 2]].map(|v| v as f32 / 255.0);
            // as much of it as there is of the line's own colour
            let near = 1.0 - (0..3).map(|k| (p[k] - color[k]).abs()).fold(0.0, f32::max) / 0.35;
            if near > 0.0 && row < (c.b() * 2.0) as usize {
                sum += near as f64 * (row as f64 + 0.5);
                n += near as f64;
            } else {
                if n > best.1 {
                    best = (sum, n);
                }
                (sum, n) = (0.0, 0.0);
            }
        }
        let (sum, n) = best;
        (n > 0.6).then(|| 1.0 - ((sum / n / 2.0) as f32 - c.y) / c.h)
    }
}
fn hex(c: u32) -> [f32; 3] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}
/// Curve lines (ui-spec 2.10): Y, R, G, B.
const LINES: [(&str, u32); 4] = [("y", 0xDADADA), ("r", 0xF86B62), ("g", 0x5BCD72), ("b", 0x5D9BF7)];
#[test]
fn the_line_that_is_drawn_is_what_the_picture_does() {
    let mut r = Rig::new("ramp", json!({}));
    assert!(Rig::out(&r.picture(), 0.5)[0] > 0.49, "the ramp is the picture");
    for pts in [
        vec![[0.0, 0.0], [0.3, 0.55], [1.0, 1.0]],
        vec![[0.0, 0.12], [0.25, 0.2], [0.6, 0.75], [1.0, 0.9]],
        // ends that are not at the edge: it goes on straight there, not flat
        vec![[0.25, 0.35], [0.5, 0.5], [0.75, 0.7]],
        vec![[0.2, 0.15], [0.4, 0.6], [0.8, 0.65]],
        vec![[0.3, 0.8], [0.7, 0.2]],
    ] {
        for (n, (key, color)) in LINES.into_iter().enumerate() {
            for (k, _) in LINES {
                r.set(k, &[]);
            }
            r.set(key, &pts);
            r.channel(key);
            r.h.event(pn_ui::prelude::Event::MouseLeave);
            let px = r.draw(3);
            let pic = r.picture();
            let c = r.canvas();
            let (mut seen, mut beyond) = (0, 0);
            for i in 4..=96 {
                let x = i as f32 / 100.0;
                // points cover the line, and the mark of mid grey crosses it
                if pts.iter().any(|p| (p[0] - x).abs() * c.w < 10.0) || (0.18f32.powf(1.0 / 2.4) - x).abs() * c.w < 3.0 {
                    continue;
                }
                let out = Rig::out(&pic, x);
                // grey goes in: the luma curve moves all channels, the others their own
                let v = if n == 0 { out[0] } else { out[n - 1] };
                if !(0.04..=0.96).contains(&v) {
                    continue;
                }
                let Some(y) = r.line(&px, x, hex(color)) else { continue };
                assert!((y - v).abs() < 0.016, "{key} {pts:?} at {x}: the line is at {y:.3}, the picture does {v:.3}");
                // the curve itself, worked out between two points that are the last: straight on
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                if x < a[0] || x > b[0] {
                    beyond += 1;
                }
                seen += 1;
            }
            assert!(seen > 40, "{key} {pts:?}: {seen} places seen");
            if pts[0][0] > 0.1 {
                assert!(beyond > 8, "{key} {pts:?}: {beyond} beyond the ends");
            }
            // beyond the first and the last point it goes on straight, in the direction of the two that are next to it
            let m = pts.len() - 1;
            for (a, b, xs) in [(pts[0], pts[1], [0.06f32, 0.12]), (pts[m], pts[m - 1], [0.88, 0.94])] {
                if a[0] <= 0.12 || a[0] >= 0.88 {
                    let edge = a[0] == 0.0 || a[0] == 1.0;
                    assert!(edge, "{a:?}");
                    continue;
                }
                for x in xs {
                    let want = a[1] + (x - a[0]) * (b[1] - a[1]) / (b[0] - a[0]);
                    let out = Rig::out(&pic, x);
                    let v = if n == 0 { out[0] } else { out[n - 1] };
                    if (0.0..=1.0).contains(&want) {
                        assert!((v - want).abs() < 4e-3, "{key} {pts:?} beyond the end at {x}: the picture does {v} instead of {want}");
                    }
                }
            }
            // two points are a straight line, through and beyond
            if pts.len() == 2 {
                let slope = (pts[1][1] - pts[0][1]) / (pts[1][0] - pts[0][0]);
                for x in [0.2f32, 0.5, 0.8] {
                    let want = pts[0][1] + (x - pts[0][0]) * slope;
                    let out = Rig::out(&pic, x);
                    let v = if n == 0 { out[0] } else { out[n - 1] };
                    assert!((v - want).abs() < 4e-3, "{key} at {x}: {v} instead of {want}");
                }
            }
        }
    }
}
#[test]
fn a_point_set_by_hand_does_that_to_the_channel_of_the_picture() {
    let mut r = Rig::new("ramp", json!({}));
    for (n, (key, _)) in LINES.into_iter().enumerate() {
        for (k, _) in LINES {
            r.set(k, &[]);
        }
        r.channel(key);
        let c = r.canvas();
        let at = |x: f32, y: f32| (c.x + x * c.w, c.y + (1.0 - y) * c.h);
        let (a, b) = (at(0.5, 0.5), at(0.5, 0.75));
        let pos = r.sh.s.app.engine.doc.position().0;
        r.run(&format!("down {} {}\nmouse {} {}\nmouse {} {}\nup {} {}", a.0, a.1, a.0, (a.1 + b.1) * 0.5, b.0, b.1, b.0, b.1));
        assert_eq!(r.sh.s.app.engine.doc.position().0, pos + 1, "{key}: one step");
        // the point is where it was let go, and the picture does it
        let p = r.h.tree().nodes.iter().filter(|n| n.role == Role::Key && n.path.contains("secondary/curves")).map(|n| n.value.clone()).find(|v| v.starts_with("0.5")).unwrap_or_else(|| panic!("{}", r.h.dump()));
        let v: Vec<f32> = p.split(' ').map(|x| x.parse().unwrap()).collect();
        assert!((v[1] - 0.75).abs() < 0.02, "{key}: {v:?}");
        let out = Rig::out(&r.picture(), v[0]);
        for k in 0..3 {
            let want = if n == 0 || n - 1 == k { v[1] } else { v[0] };
            assert!((out[k] - want).abs() < 6e-3, "{key}: channel {k} is {} instead of {want}: {out:?}", out[k]);
        }
    }
    // Together: red, green and blue as one
    for (k, _) in LINES {
        r.set(k, &[]);
    }
    let t = r.h.tree().nodes.iter().find(|n| n.label == "Together").unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {t}"));
    r.channel("g");
    let c = r.canvas();
    let (x, y0, y1) = (c.x + 0.5 * c.w, c.y + 0.5 * c.h, c.y + 0.7 * c.h);
    r.run(&format!("down {x} {y0}\nmouse {x} {}\nmouse {x} {y1}\nup {x} {y1}", (y0 + y1) * 0.5));
    let out = Rig::out(&r.picture(), 0.5);
    assert!(out.iter().all(|v| (v - 0.3).abs() < 0.02) && (out[0] - out[1]).abs() < 2e-3 && (out[2] - out[1]).abs() < 2e-3, "{out:?}");
}
/// The histogram behind the curve: where the picture has levels there is something, as much as there are, and elsewhere there is nothing.
#[test]
fn the_histogram_behind_the_curve_is_that_of_the_picture() {
    // two levels in halves; red is elsewhere than green and blue
    let mut r = Rig::new("checkerboard", json!({"size": 270, "a": [0.2, 0.35, 0.35, 1.0], "b": [0.8, 0.6, 0.6, 1.0]}));
    // the levels of the rendered frame
    let levels: Vec<[f32; 3]> = {
        let q = r.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
        let i = r.sh.s.app.engine.render_frame(&q, Time::ZERO, &RenderOpts::new(64, 36)).unwrap();
        let mut v: Vec<[f32; 3]> = vec![];
        for p in &i.px {
            if !v.iter().any(|q| (q[0] - p[0]).abs() < 0.1) {
                v.push([p[0], p[1], p[2]]);
            }
        }
        v.sort_by(|a, b| a[0].total_cmp(&b[0]));
        v
    };
    assert!(levels.len() == 2 && levels[0][1] - levels[0][0] > 0.1 && levels[1][0] - levels[1][1] > 0.1, "{levels:?}");
    for (n, key) in ["r", "g", "b"].into_iter().enumerate() {
        let levels = [levels[0][n], levels[1][n]];
        r.channel(key);
        r.h.event(pn_ui::prelude::Event::MouseLeave);
        let c = r.canvas();
        let t0 = Instant::now();
        // how high it stands above a level, in parts of the canvas: lighter than the well, below the curve's line
        let high = |r: &Rig, px: &[u8], x: f32| -> f32 {
            let w = r.h.pixel_size().0 as usize;
            let best = (-3..=3)
                .map(|d| {
                    let col = ((c.x + x * c.w) * 2.0) as i32 + d;
                    let lit = |y: f32| {
                        let i = (((c.b() - y * c.h) * 2.0) as usize * w + col as usize) * 4;
                        px[i].max(px[i + 1]).max(px[i + 2])
                    };
                    let well = 20u8;
                    (1..48).take_while(|k| lit(*k as f32 * 0.02 + 0.005) > well + 12).count()
                })
                .max()
                .unwrap_or(0);
            best as f32 * 0.02
        };
        let mut px = r.draw(4);
        while levels.iter().any(|l| high(&r, &px, *l) < 0.3) {
            assert!(t0.elapsed() < Duration::from_secs(60), "{key}: no histogram at {levels:?}: {:?}", levels.map(|l| high(&r, &px, l)));
            px = r.draw(3);
        }
        let h = levels.map(|l| high(&r, &px, l));
        assert!((h[0] - h[1]).abs() < 0.12, "{key}: as many of both: {h:?}");
        for x in [0.08f32, 0.47, 0.7, 0.92] {
            assert!(high(&r, &px, x) < 0.06, "{key}: {x} is in no pixel of the picture, {} high", high(&r, &px, x));
        }
        // the other channels' levels are not behind this one
        assert!((levels[0] - if n == 0 { 0.2 } else { 0.35 }).abs() < 0.05, "{key}: {levels:?}");
    }
}
/// Marks of clipped pixels on the histogram (C-44): more than 0.1 % in the first or last of 256 bins is marked `warn`, above 1 % `err`, with the share.
#[test]
fn the_histogram_marks_clipped_pixels() {
    // a white (or black) square of a share of the frame on grey
    for (low, share, want) in [(false, 0.0f32, None), (false, 0.004, Some(false)), (false, 0.05, Some(true)), (true, 0.004, Some(false)), (true, 0.05, Some(true))] {
        let mut r = Rig::new("solid", json!({"color": [0.5, 0.5, 0.5, 1.0]}));
        if share > 0.0 {
            // a window lets an offset reach that share of the frame only
            let id = {
                r.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("node:{CLIP}/1"), "values": {"offset": [0.0, 0.0, 0.0, if low { -0.9 } else { 0.9 }]}})).unwrap();
                r.node().id
            };
            let side = share.sqrt() * 0.5;
            let o = r.sh.s.app.call(&Ctx::none(), "grade_node", json!({"op": "window_add", "clip": format!("clip:{CLIP}"), "node": id, "shape": "linear", "values": {"size": [side, side], "softness": [0, 0, 0, 0]}})).unwrap();
            assert!(o.json["window"].is_string(), "{}", o.json);
        }
        let th = r.h.ui.theme;
        let (warn, err) = ([th.warn.r, th.warn.g, th.warn.b], [th.err.r, th.err.g, th.err.b]);
        let want = want.map(|e| if e { err } else { warn });
        r.h.ui.persist.set("scopes", r#"{"cells":["histogram","histogram","histogram","histogram"],"count":1}"#);
        r.step(4);
        let t0 = Instant::now();
        let mut found = None;
        while t0.elapsed() < Duration::from_secs(8) {
            let px = r.draw(2);
            let plot = r.h.tree().nodes.iter().find(|n| n.path.contains("scopes/0/plot")).unwrap().rect;
            let m = pn_render::scopes::margins(pn_render::scopes::Scope::Histogram);
            let w = r.h.pixel_size().0 as usize;
            // the 4 x 4 square in the corner of that end
            let (x, y) = (if low { plot.x + m[0] + 2.0 } else { plot.r() - m[2] - 2.0 }, plot.y + m[1] + 2.0);
            let i = ((y * 2.0) as usize * w + (x * 2.0) as usize) * 4;
            let p = [px[i], px[i + 1], px[i + 2]].map(|v| v as f32 / 255.0);
            let is = |c: [f32; 3]| (0..3).all(|k| (p[k] - c[k]).abs() < 0.08);
            found = [warn, err].into_iter().find(|c| is(*c));
            if found == want && (want.is_some() || t0.elapsed() > Duration::from_secs(1)) {
                break;
            }
        }
        assert_eq!(found, want, "low {low}, share {share}");
    }
}
