//! play-osc-soft: softness as a dashed line with a diamond, the cross and the disc of polygons and curves, the disc of a corner pin, the side bars of a track
//! point, the roundness of a title's box: every line and handle is pulled, along it and beside it, large and small, at 1x and 2x; only what is drawn changes, and
//! it ends where the hand ends.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{BoxGeom, Headless, Ui};
use pn_views::session::Page;
use pn_views::viewer::{Viewer, Wipe};
use pn_views::{Obj, Session};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
/// Pictures for people: `POUNCE_SHOTS=directory`.
fn save(h: &mut Headless, name: &str) {
    if let Ok(d) = std::env::var("POUNCE_SHOTS") {
        h.save_png(format!("{d}/{name}.png")).unwrap();
    }
}
struct Rig {
    s: Session,
    v: Viewer,
    h: Headless,
    _home: Home,
}
fn frame(s: &mut Session, v: &mut Viewer, ui: &mut Ui) {
    if ui.cmds.get("play.toggle").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    v.ui(ui, s, r);
    for c in ui.drain::<pn_ui::prelude::Subject>() {
        s.set_sub(Obj::Param(c.0.as_str().into()));
    }
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(p: Project, scale: f32) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = Home::new();
        let mut s = Session::new(App::new(Engine::with(Document::new(p))));
        s.page = Page::Edit;
        let mut r = Rig { s, v: Viewer::default(), h: Headless::new(1000.0, 660.0, scale), _home };
        r.ready();
        r.s.toggles.snap = false;
        r
    }
    fn step(&mut self) {
        let Rig { s, v, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| frame(s, v, ui));
    }
    #[track_caller]
    fn ready(&mut self) {
        let t0 = Instant::now();
        loop {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
            let pb = self.s.app.engine.playback.clone();
            let at = pb.sequence().map(|q| q.rate.to_frame(pb.position()));
            let v = pb.view();
            let rev = self.s.f.rev;
            if self.h.ui.frame_no() > 12 && pb.current().is_some_and(|c| Some(c.frame) == at && (c.tex.width(), c.tex.height()) == (v.w, v.h) && c.rev == rev) {
                break;
            }
            assert!(t0.elapsed() < Duration::from_secs(60), "the picture never came");
        }
        for _ in 0..3 {
            self.step();
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { s, v, h, .. } = self;
        h.run(script, &mut |ui| frame(s, v, ui)).unwrap();
        self.step();
    }
    #[track_caller]
    fn rect(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path} in\n{}", self.h.dump())).rect
    }
    fn has(&self, path: &str) -> bool {
        self.h.tree().find(path).is_some()
    }
    fn seq(&self) -> Arc<Sequence> {
        self.s.app.engine.doc.snapshot().active().cloned().unwrap()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.seq().clip(id).cloned().unwrap()
    }
    fn video(&self, id: Id, p: &str) -> [f32; 4] {
        let (c, s) = (self.clip(id), schemas::clip_video());
        c.video.get(s, s.find(p).unwrap(), Time::ZERO)
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// Frame pixels of a point of the screen.
    fn k(&self) -> f32 {
        1920.0 / self.rect("viewer/program").w
    }
    /// A place of the frame, in its pixels, on the screen.
    fn at(&self, p: Vec2) -> Vec2 {
        let r = self.rect("viewer/program");
        vec2(r.x + p.x / self.k(), r.y + p.y / self.k())
    }
    /// The hint before the press, then pressed, pulled in four steps, let go.
    fn pull(&mut self, a: Vec2, by: Vec2) -> String {
        self.run(&format!("mouse {} {}", a.x - 3.0, a.y + 3.0));
        self.run(&format!("mouse {} {}", a.x, a.y));
        self.step();
        let hint = self.h.ui.hint().to_string();
        self.run(&format!("down {} {}", a.x, a.y));
        for k in 1..=4 {
            let p = a + by * (k as f32 / 4.0);
            self.run(&format!("mouse {} {}", p.x, p.y));
        }
        let e = a + by;
        self.run(&format!("up {} {}", e.x, e.y));
        self.run("mouse 2 655");
        self.step();
        hint
    }
    #[track_caller]
    fn pull_of(&mut self, path: &str, by: Vec2) -> String {
        let a = self.rect(path).center();
        self.pull(a, by)
    }
    fn steps(&self) -> u64 {
        self.s.app.engine.doc.position().0 as u64
    }
    fn undo(&mut self) {
        assert!(self.s.app.engine.doc.undo());
        self.step();
    }
}
fn solid(p: &mut Project, color: [f32; 4]) -> Clip {
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: "plane".into(), start: Time::ZERO, dur: R.from_frame(50), ..Default::default() };
    let s = schemas::generator("solid").unwrap();
    c.gen_params.set(s, "color", color, None).unwrap();
    c
}
fn project() -> (Project, Id) {
    let mut p = Project::default();
    let a = solid(&mut p, [0.5, 0.5, 0.5, 1.0]);
    let id = a.id;
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(a)], ..Default::default() };
    p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    (p, id)
}
fn turned(v: Vec2, deg: f32) -> Vec2 {
    let (s, c) = deg.to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}
#[track_caller]
fn same(got: &[f32], want: &[f32], tol: f32, what: &str) {
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() <= tol), "{what}: {got:?} instead of {want:?}");
}
fn angle(v: Vec2) -> f32 {
    v.y.atan2(v.x).to_degrees()
}

// ------------------------------------------------------------------ polygons and curves
struct Win {
    r: Rig,
    clip: Id,
    node: Id,
    win: Id,
}
impl Win {
    fn new(shape: &str, scale: f32, values: Value, points: &[[f32; 2]]) -> Win {
        let (p, clip) = project();
        let mut r = Rig::new(p, scale);
        r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": shape, "values": values, "points": points}));
        let g = r.clip(clip).grade.clone().unwrap();
        let (node, win) = g.nodes.iter().find_map(|n| n.windows.first().map(|w| (n.id, w.id))).unwrap();
        r.s.page = Page::Color;
        r.ready();
        r.s.toggles.snap = false;
        r.s.click(Obj::Clip(clip), None);
        let mut w = Win { r, clip, node, win };
        w.choose();
        w
    }
    fn choose(&mut self) {
        self.r.s.set_sub(Obj::Window(self.clip, self.node, self.win));
        self.r.run("mouse 2 655");
        self.r.step();
    }
    fn window(&self) -> Window {
        self.r.clip(self.clip).grade.as_ref().unwrap().node(self.node).unwrap().windows[0].clone()
    }
    fn get(&self, p: &str) -> [f32; 4] {
        let (w, s) = (self.window(), schemas::window());
        w.params.get(s, s.find(p).unwrap(), Time::ZERO)
    }
    /// Every parameter and the points, as text of what is not `but`.
    fn rest(&self, but: &str) -> String {
        let (w, s) = (self.window(), schemas::window());
        let v: Vec<String> = s.defs.iter().enumerate().filter(|(_, d)| d.id != but).map(|(i, d)| format!("{} {:?}", d.id, w.params.get(s, i, Time::ZERO))).collect();
        format!("{v:?} {:?}", if but == "points" { vec![] } else { w.points.clone() })
    }
    fn path(&self, handle: &str) -> String {
        format!("window.{}/{handle}", self.win)
    }
    fn spot(&self, handle: &str) -> Vec2 {
        let p = self.path(handle);
        self.r.h.tree().nodes.iter().find(|n| n.path.ends_with(&p)).unwrap_or_else(|| panic!("no {p} in\n{}", self.r.h.dump())).rect.center()
    }
    /// The vertices where they are drawn.
    fn vertices(&self) -> Vec<Vec2> {
        let key = format!("window.{}/point.", self.win);
        let mut v: Vec<(usize, Vec2)> = self.r.h.tree().nodes.iter().filter_map(|n| Some((n.path.split(&key).nth(1)?.parse().ok()?, n.rect.center()))).collect();
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }
}
const CORNERS: [[f32; 2]; 5] = [[-0.22, -0.2], [0.05, -0.3], [0.25, -0.05], [0.18, 0.25], [-0.2, 0.18]];
const BENT: [[f32; 2]; 12] = [[-0.2, 0.1], [-0.22, -0.02], [-0.18, -0.14], [-0.05, -0.27], [0.05, -0.28], [0.16, -0.26], [0.24, -0.1], [0.25, 0.05], [0.24, 0.16], [0.1, 0.27], [0.0, 0.28], [-0.1, 0.27]];
fn shape(points: &[[f32; 2]], k: f32) -> Vec<[f32; 2]> {
    points.iter().map(|p| [0.48 + p[0] * k, 0.52 + p[1] * k]).collect()
}
/// The diamonds, the cross and the disc, also where tracking has moved, turned and scaled the shape: the points stay together and are where the hand took them,
/// the softness is as much wider as the hand went, and nothing else changes. One step each.
#[test]
fn the_handles_of_polygons_and_curves_are_pulled() {
    for (kind, points) in [("polygon", &CORNERS[..]), ("bezier", &BENT[..])] {
        for (scale, large, tracked) in [(1.0, true, false), (2.0, true, false), (1.0, false, false), (2.0, false, false), (1.0, true, true), (2.0, false, true)] {
            let soft = if large { [0.05, 0.07, 0.1, 0.1] } else { [0.012, 0.02, 0.1, 0.1] };
            let mut v = json!({"softness": soft});
            if tracked {
                v["track_pos"] = json!([0.04, -0.03]);
                v["track_scale"] = json!(1.2);
                v["track_rotation"] = json!(24);
            }
            let mut w = Win::new(kind, scale, v, &shape(points, if large { 1.0 } else { 0.3 }));
            let say = format!("{kind}, large {large}, {scale}x, tracked {tracked}");
            if scale == 2.0 && !tracked {
                save(&mut w.r.h, &format!("soft-{kind}-{large}"));
            }
            let pic = w.r.rect("viewer/program");
            // the diamonds: out of the shape and into it
            let (i, o) = (w.spot("softIn"), w.spot("softOut"));
            let out = (o - i) * (1.0 / (o - i).len());
            for (handle, k, at, sign) in [("softIn", 0usize, i, -1.0f32), ("softOut", 1, o, 1.0)] {
                for d in [7.0f32, -6.0] {
                    let (rest, n) = (w.rest("softness"), w.r.steps());
                    let hint = w.r.pull(at, out * (sign * d));
                    let now = w.get("softness");
                    let mut want = soft;
                    want[k] += d / pic.h;
                    want[k] = want[k].max(0.0);
                    same(&now, &want, 1.6 / pic.h, &format!("{say}: {handle} by {d}"));
                    assert_eq!((w.rest("softness"), w.r.steps()), (rest, n + 1), "{say}: {handle}: only the softness, one step");
                    assert_eq!(hint, if k == 0 { "Softness inside" } else { "Softness outside" }, "{say}");
                    assert!(matches!(w.r.s.settle(w.r.s.sub.lead.clone().unwrap()), Obj::Window(..)), "{say}");
                    w.r.undo();
                    w.choose();
                }
            }
            // the cross: the whole, as far as the hand
            let (before, rest, n, by) = (w.vertices(), w.rest("points"), w.r.steps(), vec2(23.0, -17.0));
            assert!(before.len() >= 4, "{say}: {}", w.r.h.dump());
            let hint = w.r.pull(w.spot("center"), by);
            let after = w.vertices();
            for (a, b) in before.iter().zip(&after) {
                assert!((*b - *a - by).len() < 0.9, "{say}: the cross: {a:?} {b:?}");
            }
            assert_eq!((w.rest("points"), w.r.steps(), hint.as_str()), (rest.clone(), n + 1, "Position"), "{say}");
            w.r.undo();
            w.choose();
            // the disc: the whole about the cross, the disc ends under the hand
            let (c, d) = (w.spot("center"), w.spot("rotate"));
            let want = 35.0f32;
            let to = c + turned(d - c, want);
            let hint = w.r.pull(d, to - d);
            let (after, c2, d2) = (w.vertices(), w.spot("center"), w.spot("rotate"));
            // (pulled along a chord: the angle is what counts)
            let got = angle(to - c) - angle(d - c);
            for (a, b) in before.iter().zip(&after) {
                assert!((*b - (c + turned(*a - c, got))).len() < 1.2, "{say}: the disc: {a:?} {b:?}, {got}");
            }
            assert!((c2 - c).len() < 0.8 && (d2 - to).len() < 1.5, "{say}: the disc is at {d2:?} and the hand at {to:?}");
            assert_eq!((w.rest("points"), w.r.steps(), hint.as_str()), (rest.clone(), n + 1, "Rotation"), "{say}");
            w.r.undo();
            w.choose();
            // a point, an edge, the inside: where the hand ends, tracked or not
            let p1 = before[1];
            w.r.pull(p1, vec2(11.0, 9.0));
            let after = w.vertices();
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                let want = if i == 1 { *a + vec2(11.0, 9.0) } else { *a };
                assert!((*b - want).len() < 0.9, "{say}: point {i} of one that is pulled: {a:?} {b:?}");
            }
            assert_eq!(w.rest("points"), rest, "{say}");
            w.r.undo();
        }
    }
}
/// The dashed lines stand where the mask begins and is full, its own line where half of it is: read in the key that the renderer makes.
#[test]
fn the_dashed_lines_are_the_ends_of_the_mask() {
    for (kind, points) in [("polygon", &CORNERS[..]), ("bezier", &BENT[..])] {
        for tracked in [false, true] {
            let soft = [0.08f32, 0.06, 0.1, 0.1];
            let mut v = json!({"softness": soft});
            if tracked {
                v["track_pos"] = json!([0.03, -0.02]);
                v["track_scale"] = json!(1.25);
                v["track_rotation"] = json!(20);
            }
            let w = Win::new(kind, 1.0, v, &shape(points, 1.0));
            let e = &w.r.s.app.engine;
            let q = w.r.seq();
            let mut o = pn_render::RenderOpts::new(960, 540);
            o.key = Some((w.clip, w.node));
            let img = e.render_frame(&q, Time::ZERO, &o).unwrap();
            let key = |p: Vec2| {
                let (x, y) = ((p.x * 960.0) as usize, (p.y * 540.0) as usize);
                img.px[y.min(539) * 960 + x.min(959)][0]
            };
            // the lines as the viewer has them: their places by the same function, from the vertices that it draws
            let pic = w.r.rect("viewer/program");
            let on = |p: Vec2| vec2((p.x - pic.x) / pic.w, (p.y - pic.y) / pic.h);
            let outline: Vec<Vec2> = if kind == "polygon" {
                w.vertices()
            } else {
                let m = w.window().points.clone();
                let flat = pn_render::grade::flatten_bezier(&m);
                if !tracked { flat.iter().map(|p| vec2(pic.x + p[0] * pic.w, pic.y + p[1] * pic.h)).collect() } else { continue }
            };
            let (mut n, peak) = (0, key(on(w.spot("center"))));
            assert!(peak > 0.5, "{kind}: the middle is {peak}");
            for (d, lo, hi) in [(-soft[0] * pic.h - 2.0, 0.97, 1.0), (soft[1] * pic.h + 2.0, 0.0, 0.03)] {
                for p in pn_ui::prelude::lines_at(&outline, d, 4.0).iter().flatten().step_by(3) {
                    let k = key(on(*p)) / peak;
                    assert!(k >= lo - 1e-3 && k <= hi + 1e-3, "{kind} {tracked}: at {d} from the outline the mask is {k}");
                    n += 1;
                }
            }
            // a little to the other side of the lines there is something of the ramp
            for (d, lo, hi) in [(-soft[0] * pic.h * 0.5, 0.6, 0.99), (soft[1] * pic.h * 0.5, 0.01, 0.4)] {
                for p in pn_ui::prelude::lines_at(&outline, d, 4.0).iter().flatten().step_by(3) {
                    let k = key(on(*p)) / peak;
                    assert!(k > lo && k < hi, "{kind} {tracked}: at {d} the mask is {k}");
                    n += 1;
                }
            }
            assert!(n > 200, "{n}");
        }
    }
}

// ------------------------------------------------------------------ crop
/// The sides of a crop and the lines of its softness, every few points along them and beside them, whatever size and angle the clip has: the nearest one is
/// pulled, only its parameter changes, and it is where the hand ends.
#[test]
fn the_softness_of_a_crop_is_pulled() {
    for (scale, zoom, turn, crop, soft) in [
        (1.0, [1.0f32, 1.0], 0.0f32, [300.0f32, 240.0, 160.0, 120.0], 80.0f32),
        (2.0, [0.6, 0.8], 0.0, [300.0, 240.0, 160.0, 120.0], 60.0),
        (1.0, [0.7, 0.7], 30.0, [200.0, 300.0, 100.0, 120.0], 70.0),
        // a small one: 90 x 60 points
        (1.0, [0.25, 0.25], 0.0, [600.0, 600.0, 200.0, 200.0], 24.0),
        (2.0, [0.25, 0.25], 0.0, [600.0, 600.0, 200.0, 200.0], 24.0),
    ] {
        let (p, id) = project();
        let mut r = Rig::new(p, scale);
        let addr = format!("clip:{id}");
        r.call("param_set", json!({"target": addr, "values": {"crop": crop, "zoom": zoom, "rotation": turn, "crop_soft": soft}}));
        r.s.click(Obj::Clip(id), None);
        let choose = |r: &mut Rig| {
            r.s.choose(&format!("{addr}.crop"));
            r.run("mouse 2 655");
            r.ready();
        };
        choose(&mut r);
        save(&mut r.h, &format!("soft-crop-{scale}-{turn}-{}", zoom[0]));
        let k = r.k();
        let say = |x: &str| format!("crop {zoom:?} {turn}° at {scale}x: {x}");
        // the crop on the screen: its middle and half size, and how wide half of the softness is
        let mid = r.at(vec2(960.0, 540.0) + turned(vec2((crop[0] - crop[1]) * 0.5 * zoom[0], (crop[2] - crop[3]) * 0.5 * zoom[1]), turn));
        let half = vec2((1920.0 - crop[0] - crop[1]) * zoom[0], (1080.0 - crop[2] - crop[3]) * zoom[1]) * (0.5 / k);
        let (sn, cs) = turn.to_radians().sin_cos();
        let wide = (sn.abs() + cs.abs()) * 0.5 / k;
        let on = |v: Vec2| mid + turned(v, turn);
        // the diamonds and the corner of the body agree with it
        assert!((r.rect("viewer/crop/right").center() - on(vec2(half.x, 0.0))).len() < 1.0 || half.x < 18.0, "{}", say("right"));
        // (out of the side, along it; which number, which sign) of left, right, top, bottom
        let sides = [(vec2(-1.0, 0.0), vec2(0.0, 1.0)), (vec2(1.0, 0.0), vec2(0.0, 1.0)), (vec2(0.0, -1.0), vec2(1.0, 0.0)), (vec2(0.0, 1.0), vec2(1.0, 0.0))];
        let (doc, mut pulls) = (r.s.app.engine.doc.clone(), [0usize; 3]);
        let handles: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("viewer/crop/") && !n.path.ends_with("/body")).map(|n| n.rect).collect();
        assert!(handles.len() >= 10, "{}", r.h.dump());
        for (i, (out, along)) in sides.into_iter().enumerate() {
            for f in [-0.71f32, -0.33, 0.26, 0.68] {
                // along the side, from the lines at [-w, 0, w] of it, a little beside each
                for (line, at) in [(0usize, 0.0f32), (1, -1.0), (2, 1.0)] {
                    for beside in [-2.0f32, 0.0, 1.5] {
                        let reach = at * soft * wide + beside;
                        let p = on(mulv(out, half) + out * reach + mulv(along, half) * f);
                        // (near to a corner the lines of two sides cross)
                        let room = (1.0 - f.abs()) * if i < 2 { half.y } else { half.x };
                        if handles.iter().any(|h| h.inset(-2.0).contains(p)) || room < 6.0 + soft * wide {
                            continue;
                        }
                        // the nearest of the three
                        let lines = [0.0, -soft * wide, soft * wide];
                        let near = (0..3).min_by(|a, b| (lines[*a] - reach).abs().total_cmp(&(lines[*b] - reach).abs())).unwrap();
                        if near != line || (reach - lines[near]).abs() > 5.0 {
                            continue;
                        }
                        let (steps, d) = (doc.position().0, if pulls[line] % 2 == 0 { 6.0f32 } else { -4.0 });
                        let hint = r.pull(p, turned(out, turn) * d);
                        let what = say(&format!("side {i} at {f}, line {line}, {beside} beside, by {d}"));
                        let mut want = crop;
                        if line == 0 {
                            want[i] -= d * k / if i < 2 { zoom[0] } else { zoom[1] };
                        }
                        same(&r.video(id, "crop"), &want, 1.0 + 0.5 / zoom[0], &what);
                        let now = r.video(id, "crop_soft")[0];
                        let goes = if line == 0 { soft } else { (soft + at * d / wide).max(0.0) };
                        same(&[now], &[goes], 1.5 / wide * 0.6, &what);
                        assert_eq!(r.video(id, "position")[..2], [0.0, 0.0], "{what}");
                        assert_eq!(doc.position().0, steps + 1, "{what}: one step");
                        assert_eq!(hint, if line == 0 { "Size" } else { "Softness" }, "{what}");
                        pulls[line] += 1;
                        r.undo();
                        choose(&mut r);
                    }
                }
            }
        }
        assert!(pulls.iter().all(|n| *n >= 6), "{}: {pulls:?}", say("pulls"));
        // the diamonds, also from nothing
        for from in [soft, 0.0] {
            r.call("param_set", json!({"target": addr, "values": {"crop_soft": from}}));
            choose(&mut r);
            for (h, sign) in [("softIn", -1.0f32), ("softOut", 1.0)] {
                r.pull_of(&format!("viewer/crop/{h}"), turned(vec2(sign * 9.0, 0.0), turn));
                same(&[r.video(id, "crop_soft")[0]], &[from + 9.0 / wide], 1.0 / wide, &say(h));
                same(&r.video(id, "crop"), &crop, 0.0, &say(h));
                r.undo();
                choose(&mut r);
            }
        }
    }
}
fn mulv(a: Vec2, b: Vec2) -> Vec2 {
    vec2(a.x * b.x, a.y * b.y)
}
/// A crop that stays in the frame is drawn and pulled where it is, however the picture under it is moved and turned; the softness ends where the picture does.
#[test]
fn a_crop_that_stays_is_pulled_where_it_is() {
    let (p, id) = project();
    let mut r = Rig::new(p, 1.0);
    let addr = format!("clip:{id}");
    let crop = [400.0f32, 500.0, 200.0, 300.0];
    r.call("param_set", json!({"target": addr, "values": {"crop": crop, "zoom": [1.6, 1.6], "rotation": 12, "position": [90, -40], "crop_stays": true, "crop_soft": 60}}));
    r.s.click(Obj::Clip(id), None);
    let choose = |r: &mut Rig| {
        r.s.choose(&format!("{addr}.crop"));
        r.run("mouse 2 655");
        r.ready();
    };
    choose(&mut r);
    let (b, k) = (r.rect("viewer/crop/body"), r.k());
    let (lo, hi) = (r.at(vec2(400.0, 200.0)), r.at(vec2(1420.0, 780.0)));
    assert!((vec2(b.x, b.y) - lo).len() < 1.0 && (vec2(b.r(), b.b()) - hi).len() < 1.0, "{b:?} {lo:?} {hi:?}");
    r.pull(vec2(b.r(), b.y + b.h * 0.3), vec2(-20.0, 0.0));
    same(&r.video(id, "crop"), &[400.0, 500.0 + 20.0 * k, 200.0, 300.0], 1.0, "right side");
    r.undo();
    choose(&mut r);
    r.pull_of("viewer/crop/softOut", vec2(8.0, 0.0));
    same(&[r.video(id, "crop_soft")[0]], &[60.0 + 16.0 * k], 1.5, "softness");
    r.undo();
    choose(&mut r);
    // the inside moves the picture under it, and the crop stays
    r.pull(vec2(b.cx() + 40.0, b.cy() + 30.0), vec2(31.0, 12.0));
    same(&r.video(id, "position")[..2], &[90.0 + 31.0 * k, -40.0 + 12.0 * k], 1.0, "inside");
    same(&r.video(id, "crop"), &crop, 0.0, "inside");
}
/// The dashed lines of a crop are where its softness begins and ends in the picture, whole or turned, and at the edges of a picture that fills the frame.
#[test]
fn the_softness_of_a_crop_is_where_it_is_drawn() {
    for (zoom, turn, crop, soft) in [(1.0f32, 0.0f32, [300.0f32, 300.0, 200.0, 200.0], 100.0f32), (0.7, 30.0, [200.0, 200.0, 100.0, 100.0], 80.0), (1.0, 0.0, [0.0; 4], 120.0)] {
        let (p, id) = project();
        let r = Rig::new(p, 1.0);
        r.call("param_set", json!({"target": format!("clip:{id}"), "values": {"crop": crop, "zoom": [zoom, zoom], "rotation": turn, "crop_soft": soft}}));
        let img = r.s.app.engine.render_frame(&r.seq(), Time::ZERO, &pn_render::RenderOpts::new(1920, 1080)).unwrap();
        let at = |p: Vec2| img.px[(p.y as usize).min(1079) * 1920 + (p.x as usize).min(1919)][1];
        let full = at(vec2(960.0, 540.0));
        let (sn, cs) = turn.to_radians().sin_cos();
        let wide = soft * (sn.abs() + cs.abs()) * 0.5;
        let right = (960.0 - crop[1]) * zoom;
        let on = |x: f32| vec2(960.0, 540.0) + turned(vec2(x, 30.0), turn);
        let what = format!("{zoom} {turn}° {crop:?} {soft}");
        assert!(full > 0.1, "{what}: {full}");
        assert!((at(on(right - wide - 4.0)) - full).abs() < 0.01 * full, "{what}: whole inside of the inner line");
        assert!(at(on(right - wide * 0.5)) < 0.95 * full && at(on(right - wide * 0.5)) > 0.4 * full, "{what}: {} of {full}", at(on(right - wide * 0.5)));
        if right + wide + 4.0 < 960.0 {
            assert!(at(on(right + wide + 4.0)) < 0.01, "{what}: nothing beyond the outer line");
            assert!(at(on(right + wide * 0.5)) > 0.02 * full, "{what}: something between");
        }
    }
}

// ------------------------------------------------------------------ the line of a comparison
/// The line of a wipe, its softness on both sides of it, and its handles.
#[test]
fn the_softness_of_a_wipe_is_pulled() {
    for (scale, deg, soft) in [(1.0, 0.0f32, 0.12f32), (2.0, 90.0, 0.12), (1.0, 45.0, 0.2), (2.0, 0.0, 0.03), (1.0, 20.0, 0.03)] {
        let (p, _) = project();
        let mut r = Rig::new(p, scale);
        r.s.toggles.compare = true;
        r.s.viewer.wipe = Wipe::Vertical;
        r.s.viewer.line = pn_views::viewer::WipeLine { x: 0.46, y: 0.55, angle: deg, soft };
        for _ in 0..20 {
            r.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        save(&mut r.h, &format!("soft-wipe-{deg}-{soft}"));
        let was = r.s.viewer.line;
        let pic = r.rect("viewer/program");
        let (mid, w) = (vec2(pic.x + pic.w * was.x, pic.y + pic.h * was.y), soft * pic.h);
        let (across, dir) = (turned(vec2(1.0, 0.0), deg), turned(vec2(0.0, 1.0), deg));
        let handles: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("wipe/")).map(|n| n.rect).collect();
        assert!(handles.len() >= 4, "{}", r.h.dump());
        let mut pulls = [0usize; 3];
        for f in [-0.34f32, -0.12, 0.13, 0.22, 0.37] {
            for (line, at) in [(0usize, 0.0f32), (1, -1.0), (2, 1.0)] {
                for beside in [-3.0f32, 0.0, 3.0] {
                    let p = mid + dir * (f * pic.h) + across * (at * w + beside);
                    if !pic.inset(10.0).contains(p) || handles.iter().any(|h| h.inset(-2.0).contains(p)) {
                        continue;
                    }
                    let d = if pulls[line] % 2 == 0 { 8.0 } else { -5.0f32 };
                    let hint = r.pull(p, across * d);
                    let now = r.s.viewer.line;
                    let what = format!("{deg}° {soft} at {scale}x: line {line} at {f}, {beside} beside, by {d}: {hint}");
                    if line == 0 {
                        same(&[now.soft, now.angle], &[soft, deg], 0.0, &what);
                        let moved = vec2((now.x - was.x) * pic.w, (now.y - was.y) * pic.h);
                        assert!((moved - across * d).len() < 0.8, "{what}: {moved:?}");
                    } else {
                        same(&[now.x, now.y, now.angle], &[was.x, was.y, deg], 0.0, &what);
                        same(&[now.soft], &[(soft + at * d / pic.h).max(0.0)], 0.8 / pic.h, &what);
                        assert_eq!(hint, "Softness", "{what}");
                    }
                    pulls[line] += 1;
                    r.s.viewer.line = was;
                    r.step();
                    r.step();
                }
            }
        }
        assert!(pulls.iter().all(|n| *n >= 6), "{deg} {soft}: {pulls:?}");
        for (h, at) in [("softA", -1.0f32), ("softB", 1.0)] {
            for from in [soft, 0.0] {
                r.s.viewer.line = pn_views::viewer::WipeLine { soft: from, ..was };
                r.step();
                r.step();
                let hid = r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("wipe/{h}"))).unwrap().rect.center();
                r.pull(hid, across * (at * 12.0));
                let now = r.s.viewer.line;
                same(&[now.x, now.y, now.angle, now.soft], &[was.x, was.y, deg, from + 12.0 / pic.h], 0.8 / pic.h, h);
            }
        }
        // its reset takes the softness with it
        r.s.viewer.line = was;
        r.step();
        r.run(&format!("mouse {} {}", mid.x, mid.y));
        r.run("key r");
        assert_eq!(r.s.viewer.line.soft, 0.0);
        // nothing of it is in the project
        assert_eq!(r.steps(), 0);
    }
}

// ------------------------------------------------------------------ corner pin
#[test]
fn a_corner_pin_is_turned_by_its_disc() {
    for (scale, pin) in [(1.0, [[0.2f32, 0.2], [0.8, 0.25], [0.75, 0.8], [0.25, 0.7]]), (2.0, [[0.2, 0.2], [0.8, 0.25], [0.75, 0.8], [0.25, 0.7]]), (1.0, [[0.45, 0.4], [0.55, 0.42], [0.56, 0.55], [0.44, 0.56]]), (2.0, [[0.45, 0.4], [0.55, 0.42], [0.56, 0.55], [0.44, 0.56]])] {
        let (p, id) = project();
        let mut r = Rig::new(p, scale);
        r.call("fx", json!({"op": "add", "target": format!("clip:{id}"), "type": "corner_pin"}));
        let fx = r.clip(id).fx[0].id;
        let ids = ["top_left", "top_right", "bottom_right", "bottom_left"];
        r.call("param_set", json!({"target": format!("fx:{fx}"), "values": {ids[0]: pin[0], ids[1]: pin[1], ids[2]: pin[2], ids[3]: pin[3]}}));
        let choose = |r: &mut Rig| {
            r.s.click(Obj::Clip(id), None);
            r.s.choose(&format!("fx:{fx}"));
            r.run("mouse 2 655");
            r.ready();
        };
        choose(&mut r);
        save(&mut r.h, &format!("soft-pin-{scale}-{}", pin[0][0]));
        let pic = r.rect("viewer/program");
        let read = |r: &Rig| -> Vec<Vec2> {
            let (c, s) = (r.clip(id), schemas::video_fx("corner_pin").unwrap());
            ids.iter().map(|i| { let v = c.fx[0].params.get(s, s.find(i).unwrap(), Time::ZERO); vec2(pic.x + v[0] * pic.w, pic.y + v[1] * pic.h) }).collect()
        };
        let rest = |r: &Rig| -> String {
            let (c, s) = (r.clip(id), schemas::video_fx("corner_pin").unwrap());
            format!("{:?}", s.defs.iter().enumerate().filter(|(_, d)| !ids.contains(&d.id)).map(|(i, _)| c.fx[0].params.get(s, i, Time::ZERO)).collect::<Vec<_>>())
        };
        let before = read(&r);
        let mid = before.iter().fold(vec2(0.0, 0.0), |a, p| a + *p) * 0.25;
        let others = rest(&r);
        for turn in [30.0f32, -50.0] {
            let d = r.rect("viewer/pin/rotate").center();
            let to = mid + turned(d - mid, turn);
            let steps = r.steps();
            let hint = r.pull(d, to - d);
            let got = angle(to - mid) - angle(d - mid);
            for (a, b) in before.iter().zip(read(&r)) {
                assert!((b - (mid + turned(*a - mid, got))).len() < 1.0, "{scale} {turn}: {a:?} {b:?}");
            }
            assert!((r.rect("viewer/pin/rotate").center() - to).len() < 1.5, "{scale} {turn}: the disc is under the hand");
            assert_eq!((rest(&r), r.steps(), hint.as_str()), (others.clone(), steps + 1, "Rotation"));
            r.undo();
            choose(&mut r);
        }
        // the sides and the corners each move theirs, the inside and the outline all four
        for (h, which) in [("top", vec![0usize, 1]), ("right", vec![1, 2]), ("bottom", vec![2, 3]), ("left", vec![3, 0]), ("topLeft", vec![0]), ("topRight", vec![1]), ("bottomRight", vec![2]), ("bottomLeft", vec![3])] {
            let by = vec2(9.0, -7.0);
            r.pull_of(&format!("viewer/pin/{h}"), by);
            for (i, (a, b)) in before.iter().zip(read(&r)).enumerate() {
                let want = if which.contains(&i) { *a + by } else { *a };
                assert!((b - want).len() < 1.0, "{scale} {h}: corner {i}: {b:?} instead of {want:?}");
            }
            r.undo();
            choose(&mut r);
        }
        for at in [mid + vec2(6.0, 5.0), before[0] + (before[1] - before[0]) * 0.25, before[2] + (before[3] - before[2]) * 0.75] {
            r.pull(at, vec2(8.0, 6.0));
            for (a, b) in before.iter().zip(read(&r)) {
                assert!((b - *a - vec2(8.0, 6.0)).len() < 1.0, "{scale}: the whole: {a:?} {b:?}");
            }
            r.undo();
            choose(&mut r);
        }
    }
}

// ------------------------------------------------------------------ track points
#[test]
fn a_track_point_has_side_bars() {
    for (scale, inner, outer) in [(1.0, [0.05f32, 0.07], [0.1f32, 0.15]), (2.0, [0.05, 0.07], [0.1, 0.15]), (1.0, [0.016, 0.02], [0.05, 0.07]), (2.0, [0.016, 0.02], [0.05, 0.07])] {
        let (p, clip) = project();
        let mut r = Rig::new(p, scale);
        r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.8, 0.8], "size": [0.05, 0.05]}}));
        let g = r.clip(clip).grade.clone().unwrap();
        let (node, win) = g.nodes.iter().find_map(|n| n.windows.first().map(|w| (n.id, w.id))).unwrap();
        r.s.page = Page::Color;
        r.s.click(Obj::Clip(clip), None);
        let was = (vec2(0.4, 0.4), vec2(inner[0], inner[1]), vec2(outer[0], outer[1]));
        let choose = |r: &mut Rig| {
            r.s.set_sub(Obj::Window(clip, node, win));
            r.s.viewer.track.boxes = vec![was];
            r.run("mouse 2 655");
            r.step();
        };
        r.ready();
        choose(&mut r);
        save(&mut r.h, &format!("soft-track-{scale}-{}", inner[0]));
        let pic = r.rect("viewer/program");
        let mid = vec2(pic.x + was.0.x * pic.w, pic.y + was.0.y * pic.h);
        let px = |v: Vec2| vec2(v.x * pic.w, v.y * pic.h);
        let mut bars = 0;
        let handles: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("track.0/") && !n.path.ends_with("/body")).map(|n| n.rect).collect();
        for (set, half) in [("pattern", was.1), ("search", was.2)] {
            let h = px(half);
            for (i, (side, out)) in [("top", vec2(0.0, -1.0)), ("right", vec2(1.0, 0.0)), ("bottom", vec2(0.0, 1.0)), ("left", vec2(-1.0, 0.0))].into_iter().enumerate() {
                let along = vec2(out.y, out.x);
                let bar = mid + mulv(out, h);
                // the bar, and the line on both sides of it and beside it
                let mut at: Vec<(Vec2, bool)> = vec![(bar, true)];
                for f in [-0.6f32, 0.55] {
                    at.extend([-2.5f32, 0.0, 2.5].map(|d| (bar + mulv(along, h) * f + out * d, false)));
                }
                for (p, is_bar) in at {
                    let held = handles.iter().any(|q| q.contains(p));
                    if is_bar {
                        let path = format!("track.0/{set}.{side}");
                        let there = r.h.tree().nodes.iter().any(|n| n.path.ends_with(&path));
                        let long = 2.0 * if i % 2 == 0 { h.x } else { h.y };
                        assert_eq!(there, long >= 28.0, "{set} {side}: {long} long\n{}", r.h.dump());
                        if !there {
                            continue;
                        }
                        bars += 1;
                    } else if held {
                        continue;
                    }
                    for d in [7.0f32, -5.0] {
                        let hint = r.pull(p, out * d);
                        let now = r.s.viewer.track.boxes[0];
                        let what = format!("{set} {side} at {scale}x, bar {is_bar}, at {p:?} by {d}: {hint}");
                        let grow = vec2(out.x.abs() * d / pic.w, out.y.abs() * d / pic.h);
                        let (wi, wo) = if set == "pattern" {
                            let n = was.1 + grow;
                            (n, vec2(was.2.x.max(n.x), was.2.y.max(n.y)))
                        } else {
                            (was.1, was.2 + grow)
                        };
                        assert!((now.0 - was.0).len() < 1e-6, "{what}: its place");
                        same(&[now.1.x, now.1.y, now.2.x, now.2.y], &[wi.x, wi.y, wo.x, wo.y], 0.8 / pic.h, &what);
                        assert_eq!(hint, if set == "pattern" { "Pattern" } else { "Search area" }, "{what}");
                        choose(&mut r);
                    }
                }
            }
        }
        assert!(bars >= 4, "{bars} bars");
        // the corners and the cross as ever
        r.pull(mid, vec2(14.0, 6.0));
        let now = r.s.viewer.track.boxes[0];
        assert!((now.0 - was.0 - vec2(14.0 / pic.w, 6.0 / pic.h)).len() < 2e-3 && now.1 == was.1 && now.2 == was.2, "{now:?}");
        choose(&mut r);
        r.pull(mid + mulv(vec2(1.0, 1.0), px(was.2)), vec2(6.0, 4.0));
        let now = r.s.viewer.track.boxes[0];
        same(&[now.1.x, now.1.y, now.2.x, now.2.y], &[was.1.x, was.1.y, was.2.x + 6.0 / pic.w, was.2.y + 4.0 / pic.h], 2e-3, "corner");
    }
}

// ------------------------------------------------------------------ the box of a title
/// The arcs of the corners of a title's box, and the diamond on one: the arc goes through the hand, the number is that of the Inspector, nothing else changes.
#[test]
fn the_corners_of_a_titles_box_are_pulled() {
    for (scale, size, pad, lines, turn, zoom) in [(1.0, 120.0f32, [60.0f32, 40.0], false, 0.0f32, 1.0f32), (2.0, 120.0, [60.0, 40.0], false, 0.0, 1.0), (1.0, 36.0, [20.0, 14.0], false, 0.0, 1.0), (2.0, 36.0, [20.0, 14.0], false, 0.0, 1.0), (1.0, 110.0, [40.0, 20.0], true, 0.0, 1.0), (1.0, 120.0, [60.0, 40.0], false, 25.0, 0.8)] {
        let (p, _) = project();
        let mut r = Rig::new(p, scale);
        let t = r.call("title", json!({"op": "add", "text": if lines { "Hello there\nand here" } else { "Hello there" }, "at": "0", "dur": "2s", "values": {"size": size, "box": true, "box_pad": pad, "box_radius": size * 0.45, "box_scope": if lines { "line" } else { "title" }}}));
        let id: Id = t["clip"].as_str().and_then(|c| c[5..].parse().ok()).unwrap_or_else(|| panic!("{t}"));
        if turn != 0.0 {
            r.call("param_set", json!({"target": format!("clip:{id}"), "values": {"rotation": turn, "zoom": [zoom, zoom]}}));
        }
        let choose = |r: &mut Rig| {
            r.s.click(Obj::Clip(id), None);
            r.s.choose(&format!("title:{id}"));
            r.run("mouse 2 655");
            r.ready();
        };
        choose(&mut r);
        save(&mut r.h, &format!("soft-title-{scale}-{size}-{lines}-{turn}"));
        let (k, doc) = (r.k(), r.s.app.engine.doc.clone());
        let all = |r: &Rig| -> Vec<(&'static str, [f32; 4])> {
            let (c, s) = (r.clip(id), schemas::title());
            s.defs.iter().enumerate().filter(|(_, d)| d.ty.comps() > 0).map(|(i, d)| (d.id, c.gen_params.get(s, i, Time::ZERO))).collect()
        };
        let before = all(&r);
        let q = r.seq();
        let b = pn_render::titles::measure(&q, &r.clip(id), Time::ZERO, 1920, 1080);
        let (round, per) = b.round.unwrap();
        // the box on the screen (a title at its own size about the middle of the frame)
        let to = |v: Vec2| r.at(vec2(960.0, 540.0) + turned(v - vec2(960.0, 540.0), turn) * zoom);
        let (mid, sz) = (to(round.center()), vec2(round.w, round.h) * (zoom / k));
        let g = BoxGeom { center: mid, size: sz, rotation: turn, anchor: mid, ..Default::default() };
        let radius = size * 0.45 * per * zoom / k;
        assert!(radius < sz.y * 0.5 && radius > 3.0, "{radius} {sz:?}");
        let handles: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("viewer/title/") && !n.path.ends_with("/body")).map(|n| n.rect).collect();
        // where the arc of a corner is, at an angle of it
        let arc = |sx: f32, sy: f32, rad: f32, deg: f32| {
            let (s, c) = deg.to_radians().sin_cos();
            g.center + turned(vec2(sx * (sz.x * 0.5 - rad + rad * c), sy * (sz.y * 0.5 - rad + rad * s)), turn)
        };
        let mut pulls = 0;
        let mut spots: Vec<(Vec2, Vec2, bool)> = vec![];
        for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            for deg in [30.0f32, 45.0, 62.0] {
                spots.push((arc(sx, sy, radius, deg), turned(vec2(-sx, -sy), turn) * std::f32::consts::FRAC_1_SQRT_2, true));
            }
        }
        spots.push((r.rect("viewer/title/radius").center(), turned(vec2(-1.0, 1.0), turn) * std::f32::consts::FRAC_1_SQRT_2, false));
        for (p, inwards, line) in spots {
            if line && handles.iter().any(|h| h.inset(-1.0).contains(p)) {
                continue;
            }
            for d in [6.0f32, -5.0] {
                let steps = doc.position().0;
                let hint = r.pull(p, inwards * d);
                let now = all(&r);
                let what = format!("{size} at {scale}x, lines {lines}, {turn}°: pulled at {p:?} by {d}, line {line}: {hint}");
                for (x, y) in before.iter().zip(&now) {
                    if x.0 != "box_radius" {
                        assert_eq!(x, y, "{what}: only the roundness");
                    }
                }
                let rad = now.iter().find(|x| x.0 == "box_radius").unwrap().1[0] * per * zoom / k;
                let want = pn_ui::prelude::round_drag(&BoxGeom { radius, ..g }, p, p + inwards * d);
                same(&[rad], &[want], 0.8, &what);
                // it goes through the hand, where it has not come to its end
                let hand = p + inwards * d;
                let near = [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().flat_map(|(a, b)| (0..=90).map(|x| arc(*a, *b, rad, x as f32)).collect::<Vec<_>>()).map(|v| (v - hand).len()).fold(f32::MAX, f32::min);
                assert!(!line || near < 1.6 || rad < 0.5 || rad > sz.y * 0.5 - 0.5, "{what}: {near} away from the hand, {rad}");
                assert!((rad > radius) == (d > 0.0) || (rad - radius).abs() < 0.5, "{what}: {radius} to {rad}");
                assert_eq!((doc.position().0, hint.as_str()), (steps + 1, "Corner radius"), "{what}");
                pulls += 1;
                r.undo();
                choose(&mut r);
            }
        }
        // (of a small box the arcs lie under its corners: there it has the diamond)
        assert!(pulls >= if size > 100.0 { 8 } else { 2 }, "{size} {lines} {turn}: {pulls}");
        // a double click puts the radius back, as R does, in one step (its number is typed in the Inspector)
        let (s, steps) = (schemas::title(), r.steps());
        let i = s.find("box_radius").unwrap();
        r.run("dblclick viewer/title/radius");
        for _ in 0..4 {
            r.step();
        }
        assert!(!r.h.ui.editing_text() && !r.h.dump().contains("popup"), "{}", r.h.dump());
        assert_eq!(r.clip(id).gen_params.get(s, i, Time::ZERO)[0], s.defs[i].def[0], "{size} {lines} {turn}");
        assert_eq!(r.steps(), steps + 1);
        r.undo();
        // without a box there is no corner to pull
        r.run("key escape");
        r.call("param_set", json!({"target": format!("title:{id}"), "values": {"box": false}}));
        choose(&mut r);
        assert!(!r.has("viewer/title/radius"));
    }
}
