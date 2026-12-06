//! (vr-stereo) Stereoscopic projects: two recordings paired as the eyes of one, how the right eye is brought onto the left one, convergence, floating
//! windows, both eyes side by side, above each other and as an anaglyph in the viewer, in pictures and in files. On a stereo chart whose eyes are drawn
//! by formula: blobs at many depths, the right eye turned, larger and lower, as two cameras of a rig are.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: usize = 960;
const H: usize = 540;
/// How the right camera lies against the left one: pixels lower, degrees clockwise, how much larger.
const DOWN: f64 = 4.0;
const ROLL: f64 = 0.6;
const SCALE: f64 = 1.008;

/// Middles of the blobs (from the middle of the picture) and their depth: pixels that the right eye sees them to the left.
fn blobs() -> Vec<(f64, f64, f64)> {
    (0..13).flat_map(|i| (0..7).map(move |j| ((i as f64 / 12.0 - 0.5) * W as f64 * 0.86, (j as f64 / 6.0 - 0.5) * H as f64 * 0.8, ((i * 7 + j * 3) % 5) as f64 * 3.0))).collect()
}
/// Where a blob of the left eye is in the right one, of a rig that is turned, larger and lower.
fn moved((x, y): (f64, f64)) -> (f64, f64) {
    let (s, c) = ROLL.to_radians().sin_cos();
    (SCALE * (c * x - s * y), SCALE * (s * x + c * y) + DOWN)
}
fn chart(right: bool) -> Image {
    let b = blobs();
    let sigma = 3.5 * if right { SCALE } else { 1.0 };
    let px = (0..W * H)
        .map(|k| {
            let (x, y) = ((k % W) as f64 + 0.5 - W as f64 * 0.5, (k / W) as f64 + 0.5 - H as f64 * 0.5);
            let mut v = [0.08f64, 0.1, 0.12];
            for (i, (bx, by, depth)) in b.iter().enumerate() {
                let (mx, my) = if right { moved((bx - depth, *by)) } else { (*bx, *by) };
                let d2 = (x - mx).powi(2) + (y - my).powi(2);
                if d2 < 400.0 {
                    let g = (-d2 / (2.0 * sigma * sigma)).exp() * 0.8;
                    let tint = [[1.0, 0.6, 0.3], [0.3, 1.0, 0.6], [0.6, 0.3, 1.0]][i % 3];
                    (0..3).for_each(|c| v[c] += g * tint[c])
                }
            }
            [v[0] as f32, v[1] as f32, v[2] as f32, 1.0]
        })
        .collect();
    Image { w: W as u32, h: H as u32, px, color_space: "srgb".into() }
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    left: String,
    right: String,
    clip: String,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    #[track_caller]
    fn call(&self, tool: &str, v: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    #[track_caller]
    fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    /// An eye (or both in one picture) of the timeline as code values, at a size.
    fn eye(&self, eye: u8, w: u32, h: u32) -> Vec<[f32; 4]> {
        let p = self.app.project();
        let s = p.active().unwrap().clone();
        pn_gpu::autorelease(|| self.app.engine.render_frame(&s, Time::ZERO, &RenderOpts { raw: true, eye, ..RenderOpts::new(w, h) }).unwrap().px)
    }
}
/// Both pictures of the chart, paired, on a timeline of both eyes.
fn rig(name: &str) -> Rig {
    let home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (l, r) = (dir.join("left.png"), dir.join("right.png"));
    pn_media::save_image(&l, &chart(false), ImageFormat::Png16, 1.0).unwrap();
    pn_media::save_image(&r, &chart(true), ImageFormat::Png16, 1.0).unwrap();
    let app: Arc<App> = App::new(Engine::new());
    let mut g = Rig { app, dir, left: String::new(), right: String::new(), clip: String::new(), _home: home };
    let m = g.call("media_import", json!({"paths": [l, r]}));
    let id = |i: usize| m["imported"][i]["id"].as_str().unwrap().to_string();
    (g.left, g.right) = (id(0), id(1));
    g.call("immersive", json!({"op": "pair", "left": g.left, "right": g.right}));
    g.call("timeline", json!({"op": "create", "name": "eyes", "rate": "25", "size": [W, H], "values": {"stereo": true}}));
    g.clip = g.call("place", json!({"source": {"media": g.left, "duration": "10f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    g
}
fn code(i: &Image) -> Vec<[f32; 4]> {
    i.px.clone()
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
/// Middles of the blobs of a picture (above its background), each looked for around where it is expected.
fn middles(px: &[[f32; 4]], w: usize, h: usize, near: &[(f64, f64)]) -> Vec<(f64, f64)> {
    near.iter()
        .map(|(ex, ey)| {
            let (cx, cy) = (ex + w as f64 * 0.5, ey + h as f64 * 0.5);
            let (mut s, mut sx, mut sy) = (0.0, 0.0, 0.0);
            for y in (cy - 16.0).max(0.0) as usize..((cy + 16.0) as usize).min(h) {
                for x in (cx - 16.0).max(0.0) as usize..((cx + 16.0) as usize).min(w) {
                    let p = px[y * w + x];
                    // (above the background, which is known: a sum that every shift of the picture keeps)
                    let v = (p[0] + p[1] + p[2]) as f64 - 0.3;
                    s += v;
                    sx += v * (x as f64 + 0.5);
                    sy += v * (y as f64 + 0.5);
                }
            }
            // (a blob that is not there is as far as can be)
            if s > 1e-3 { (sx / s - w as f64 * 0.5, sy / s - h as f64 * 0.5) } else { (f64::INFINITY, f64::INFINITY) }
        })
        .collect()
}
/// The larger, where what was not found (NaN) is larger than anything.
fn most(a: f64, b: f64) -> f64 {
    if b.is_nan() { f64::INFINITY } else { a.max(b) }
}
/// Blobs that lie well inside of the picture: whose middles can be taken.
fn inner() -> Vec<(f64, f64, f64)> {
    blobs().into_iter().filter(|b| b.0.abs() < W as f64 * 0.4 && b.1.abs() < H as f64 * 0.38).collect()
}

/// Two recordings are the eyes of one: each eye shows its own, a pair is undone in one step, what cannot be paired says why.
#[test]
fn two_recordings_are_the_eyes_of_one() {
    let g = rig("b-stereo-pair");
    let (l, r) = (pn_media::load_image(&g.dir.join("left.png")).unwrap(), pn_media::load_image(&g.dir.join("right.png")).unwrap());
    let (a, b) = (g.eye(1, W as u32, H as u32), g.eye(2, W as u32, H as u32));
    assert!(far(&a, &code(&l)) < 2e-3 && far(&b, &code(&r)) < 2e-3, "left {} right {}", far(&a, &code(&l)), far(&b, &code(&r)));
    // what a flat picture shows is the left one
    assert!(far(&g.eye(0, W as u32, H as u32), &code(&l)) < 2e-3);
    let told = g.call("immersive", json!({"op": "get", "clips": [g.clip]}));
    assert!(told["stereo"] == true && told["clips"][0]["convergence"].is_number(), "{told}");
    // refused: itself, one that is taken, nothing to part
    assert!(g.no("immersive", json!({"op": "pair", "left": g.left, "right": g.left})).contains("not of itself"));
    assert!(g.no("immersive", json!({"op": "pair", "left": g.right, "right": g.left})).contains("left eye of another pair"));
    assert!(g.no("immersive", json!({"op": "pair", "left": g.right})).contains("paired with no recording"));
    // parted in one step, and both eyes show the left one again
    let before = pn_model::serialize::project_bytes(&g.app.project(), None).unwrap();
    g.call("immersive", json!({"op": "pair", "left": g.left}));
    assert!(far(&g.eye(2, W as u32, H as u32), &code(&l)) < 2e-3, "parted: the right eye is the left one");
    g.app.engine.doc.undo();
    assert!(pn_model::serialize::project_bytes(&g.app.project(), None).unwrap() == before);
    assert!(far(&g.eye(2, W as u32, H as u32), &code(&r)) < 2e-3);
    // swapped, each shows the other one
    g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "swap": true}));
    assert!(far(&g.eye(1, W as u32, H as u32), &code(&r)) < 2e-3 && far(&g.eye(2, W as u32, H as u32), &code(&l)) < 2e-3);
}
/// The right eye of a moment is its recording's frame that `offset` says: given, or by the timecodes of both.
#[test]
fn the_right_eye_is_of_the_same_moment() {
    let home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-b-stereo-offset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for side in ["l", "r"] {
        std::fs::create_dir_all(dir.join(side)).unwrap();
        for i in 0..12 {
            // the number of the frame in its grey
            let v = (i as f32 + 1.0) / 16.0 + if side == "r" { 0.01 } else { 0.0 };
            pn_media::save_image(&dir.join(side).join(format!("f_{i:04}.png")), &Image { w: 64, h: 36, px: vec![[v, v, v, 1.0]; 64 * 36], color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        }
    }
    let app: Arc<App> = App::new(Engine::new());
    let call = |tool: &str, v: Value| pn_gpu::autorelease(|| app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json;
    let imp = |side: &str| call("media_import", json!({"paths": [dir.join(side).join("f_0000.png")], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].as_str().unwrap().to_string();
    let (l, r) = (imp("l"), imp("r"));
    let o = call("immersive", json!({"op": "pair", "left": l, "right": r, "offset": 3}));
    assert!(o["offset"] == 3.0 && o["by"] == "given", "{o}");
    call("timeline", json!({"op": "create", "name": "eyes", "rate": "25", "size": [64, 36], "values": {"stereo": true}}));
    call("place", json!({"source": {"media": l, "duration": "6f"}, "mode": "append"}));
    let p = app.project();
    let s = p.active().unwrap().clone();
    for n in 0..6 {
        let px = |eye: u8| pn_gpu::autorelease(|| app.engine.render_frame(&s, s.rate.from_frame(n), &RenderOpts { raw: true, eye, ..RenderOpts::new(64, 36) }).unwrap().px[32 * 18][0]);
        let (a, b) = (px(1), px(2));
        assert!((a - (n as f32 + 1.0) / 16.0).abs() < 1e-3 && (b - ((n + 3) as f32 + 1.0) / 16.0 - 0.01).abs() < 1e-3, "frame {n}: left {a} right {b}");
    }
    // by timecode: the right one began two frames later
    call("media_set", json!({"op": "set", "ids": [l], "values": {"start_timecode": "01:00:00:10"}}));
    call("media_set", json!({"op": "set", "ids": [r], "values": {"start_timecode": "01:00:00:12"}}));
    let o = call("immersive", json!({"op": "pair", "left": l, "right": r}));
    assert!(o["offset"] == -2.0 && o["by"] == "timecode", "{o}");
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
    drop(home);
}
/// Convergence shifts both eyes against each other by its share of the width: each by half of it, to the very sub-pixel.
#[test]
fn convergence_is_exact_on_the_chart() {
    let g = rig("b-stereo-convergence");
    let near: Vec<(f64, f64)> = inner().iter().map(|b| (b.0, b.1)).collect();
    let was = middles(&g.eye(1, W as u32, H as u32), W, H, &near);
    for c in [2.0, -1.37] {
        g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "convergence": c}));
        let by = c / 200.0 * W as f64;
        let l = middles(&g.eye(1, W as u32, H as u32), W, H, &near.iter().map(|p| (p.0 + by, p.1)).collect::<Vec<_>>());
        let worst = l.iter().zip(&was).map(|(a, b)| ((a.0 - b.0 - by).abs()).max((a.1 - b.1).abs())).fold(0.0, most);
        assert!(worst < 0.02, "convergence {c}: the left eye is off by {worst} px");
        // the right eye goes the other way: its blobs, where they were without it
        let right_near: Vec<(f64, f64)> = inner().iter().map(|b| moved((b.0 - b.2, b.1))).collect();
        g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "convergence": 0}));
        let r0 = middles(&g.eye(2, W as u32, H as u32), W, H, &right_near);
        g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "convergence": c}));
        let r = middles(&g.eye(2, W as u32, H as u32), W, H, &right_near.iter().map(|p| (p.0 - by, p.1)).collect::<Vec<_>>());
        let worst = r.iter().zip(&r0).map(|(a, b)| ((a.0 - b.0 + by).abs()).max((a.1 - b.1).abs())).fold(0.0, most);
        assert!(worst < 0.02, "convergence {c}: the right eye is off by {worst} px");
    }
}
/// What `align` measures is how the rig lies, and what it sets brings the right eye onto the left one: up and down nothing is left.
#[test]
fn alignment_is_exact_on_the_chart() {
    let g = rig("b-stereo-align");
    let near: Vec<(f64, f64)> = inner().iter().map(|b| moved((b.0 - b.2, b.1))).collect();
    let before = middles(&g.eye(2, W as u32, H as u32), W, H, &near);
    let worst = before.iter().zip(inner()).map(|(a, b)| (a.1 - b.1).abs()).fold(0.0, most);
    assert!(worst > 3.0, "the chart is out of line: {worst}");
    let bytes = pn_model::serialize::project_bytes(&g.app.project(), None).unwrap();
    let o = g.call("immersive", json!({"op": "align", "clips": [g.clip], "at": "0f"}));
    println!("{o}");
    let c = &o["clips"][0];
    let k = 1.0 / SCALE;
    let (up, roll, size) = (k * ROLL.to_radians().cos() * DOWN / H as f64 * 100.0, -ROLL, (k - 1.0) * 100.0);
    assert!((c["up"].as_f64().unwrap() - up).abs() < 0.01 && (c["roll"].as_f64().unwrap() - roll).abs() < 0.01 && (c["size"].as_f64().unwrap() - size).abs() < 0.02, "want {up} {roll} {size}: {c}");
    // what the right eye shows now lies on the left one, up and down; across is its depth
    let after = middles(&g.eye(2, W as u32, H as u32), W, H, &inner().iter().map(|b| (b.0 - b.2, b.1)).collect::<Vec<_>>());
    let worst = after.iter().zip(inner()).map(|(a, b)| (a.1 - b.1).abs()).fold(0.0, most);
    let across = after.iter().zip(inner()).map(|(a, b)| (a.0 - (b.0 - b.2)).abs()).fold(0.0, most);
    assert!(worst < 0.1, "up and down {worst} px are left");
    assert!(across < 0.2, "across the depths are not as they were: {across} px");
    // the depth: blobs up to 12 pixels to the left
    assert!(c["depth"]["nearest"].as_f64().unwrap() < -1.0 && c["depth"]["farthest"].as_f64().unwrap() > -0.3, "{c}");
    // one step back
    g.app.engine.doc.undo();
    assert!(pn_model::serialize::project_bytes(&g.app.project(), None).unwrap() == bytes);
    // with the convergence: the middle depth on the screen
    let o = g.call("immersive", json!({"op": "align", "clips": [g.clip], "converge": true}));
    let conv = g.call("immersive", json!({"op": "get", "clips": [g.clip]}))["clips"][0]["convergence"].as_f64().unwrap();
    assert!((conv - o["clips"][0]["depth"]["middle"].as_f64().unwrap()).abs() < 0.02, "{conv} {o}");
    // a clip that is moved and larger: what is measured is what is seen, and brought together where it is seen
    g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "convergence": 0}));
    let (px, py, z) = (36.0, -22.0, 1.06);
    g.call("param_set", json!({"target": g.clip, "values": {"position": [px, py], "zoom": [z, z]}}));
    g.call("immersive", json!({"op": "align", "clips": [g.clip]}));
    let seen = |b: &(f64, f64, f64), d: f64| (z * (b.0 - d) + px, z * b.1 + py);
    let l = middles(&g.eye(1, W as u32, H as u32), W, H, &inner().iter().map(|b| seen(b, 0.0)).collect::<Vec<_>>());
    let r = middles(&g.eye(2, W as u32, H as u32), W, H, &inner().iter().map(|b| seen(b, b.2)).collect::<Vec<_>>());
    let worst = l.iter().zip(&r).map(|(a, b)| (a.1 - b.1).abs()).fold(0.0, most);
    assert!(worst < 0.1, "a clip that is moved: up and down {worst} px are left");
    // a timeline of one picture has nothing to align
    g.call("timeline", json!({"op": "settings", "values": {"stereo": false}}));
    assert!(g.no("immersive", json!({"op": "align", "clips": [g.clip]})).contains("not one of each eye"));
}
/// Both eyes in one picture are the eyes as they are drawn alone: halves beside or above each other, red of the left and green and blue of the right one.
#[test]
fn both_eyes_in_one_picture_are_the_eyes() {
    let g = rig("b-stereo-together");
    g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "convergence": 1.5}));
    let (w, h) = (W as u32, H as u32);
    let (l, r) = (g.eye(1, w, h), g.eye(2, w, h));
    let beside = g.eye(3, w * 2, h);
    let half = |i: usize| -> Vec<[f32; 4]> { (0..H).flat_map(|y| beside[y * W * 2 + i * W..y * W * 2 + (i + 1) * W].to_vec()).collect() };
    assert!(far(&half(0), &l) == 0.0 && far(&half(1), &r) == 0.0, "side by side");
    let above = g.eye(4, w, h * 2);
    assert!(far(&above[..W * H], &l) == 0.0 && far(&above[W * H..], &r) == 0.0, "above each other");
    let ana = g.eye(5, w, h);
    assert!(ana.iter().zip(&l).zip(&r).all(|((a, x), y)| a[0] == x[0] && a[1] == y[1] && a[2] == y[2]), "anaglyph");
    let diff = g.eye(6, w, h);
    assert!(diff.iter().zip(&l).zip(&r).all(|((a, x), y)| (0..3).all(|k| (a[k] - (0.5 + (x[k] - y[k]) * 0.5).clamp(0.0, 1.0)).abs() < 2e-3)), "difference");
    // halves of a frame: each eye as large as half of it
    let squeezed = g.eye(3, w, h);
    let small = g.eye(1, w / 2, h);
    let first: Vec<[f32; 4]> = (0..H).flat_map(|y| squeezed[y * W..y * W + W / 2].to_vec()).collect();
    assert!(far(&first, &small) == 0.0, "half side by side");
    // a picture for an agent: as wide as two
    let o = pn_gpu::autorelease(|| g.app.call(&Ctx::none(), "immersive", json!({"op": "view", "eye": "side_by_side", "width": 480, "format": "png"}))).unwrap();
    assert_eq!(o.json["size"], json!([960, 270]));
    assert!(g.no("immersive", json!({"op": "view", "eye": "crossed"})).contains("crossed"));
}
/// Floating windows: black at the left border of the left eye and at the right one of the right eye, as wide as their share of the width at the top and at
/// the bottom; of every pixel the part beyond the line.
#[test]
fn floating_windows_lie_at_the_borders() {
    let g = rig("b-stereo-window");
    let (w, h) = (W as u32, H as u32);
    let (l0, r0) = (g.eye(1, w, h), g.eye(2, w, h));
    g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "window_left": [2, 4], "window_right": [3, 1]}));
    let (l, r) = (g.eye(1, w, h), g.eye(2, w, h));
    let mut worst = 0.0f32;
    for y in 0..H {
        let t = (y as f32 + 0.5) / H as f32;
        let (el, er) = ((0.02 + 0.02 * t) * W as f32, (0.03 - 0.02 * t) * W as f32);
        for x in 0..W {
            let i = y * W + x;
            let kl = (el - x as f32).clamp(0.0, 1.0);
            let kr = (er - (W - 1 - x) as f32).clamp(0.0, 1.0);
            for c in 0..3 {
                worst = worst.max((l[i][c] - l0[i][c] * (1.0 - kl)).abs()).max((r[i][c] - r0[i][c] * (1.0 - kr)).abs())
            }
        }
    }
    assert!(worst < 2e-3, "{worst}");
    // a flat picture of the timeline has none
    assert!(far(&g.eye(0, w, h), &l0) < 2e-3);
}
/// The viewer of the app shows an eye or both, as an agent asks; a timeline of one picture has none to show.
#[test]
fn the_viewer_shows_both_eyes() {
    let g = rig("b-stereo-viewer");
    for (eye, n) in [("side_by_side", 3), ("top_bottom", 4), ("anaglyph", 5), ("left", 1), ("off", 0)] {
        let o = g.call("immersive", json!({"op": "viewer", "eye": eye}));
        assert_eq!(o["eye"], eye);
        assert_eq!(g.app.engine.playback.view().eye, n);
    }
    g.call("timeline", json!({"op": "settings", "values": {"stereo": false}}));
    assert!(g.no("immersive", json!({"op": "viewer", "eye": "anaglyph"})).contains("not one of each eye"));
}
/// A file of one picture a frame has both eyes side by side, above each other or as an anaglyph when the render says so.
#[test]
fn a_file_has_both_eyes_as_the_render_says() {
    let g = rig("b-stereo-file");
    g.call("immersive", json!({"op": "stereo", "clips": [g.clip], "convergence": 1.0}));
    let p = g.app.project();
    let s = p.active().unwrap().clone();
    let eye = |e: u8, w: u32, h: u32| pn_gpu::autorelease(|| g.app.engine.render_frame(&s, Time::ZERO, &RenderOpts { eye: e, ..RenderOpts::new(w, h) }).unwrap().px);
    for (how, size) in [("side_by_side", [W * 2, H]), ("anaglyph", [W, H])] {
        let f = g.dir.join(format!("{how}_0000.png"));
        let j = g.call("render", json!({"op": "add", "path": f, "from": "0f", "to": "1f", "settings": {"kind": "image_sequence", "image_format": "png16", "width": size[0], "height": size[1], "eyes": how}}));
        let r = g.call("job", json!({"op": "wait", "job": j["job"], "timeout": 60}));
        assert_eq!(r["state"], "done", "{r}");
        // (numbered from the first frame of the range on, as the job names them)
        let mut made: Vec<PathBuf> = std::fs::read_dir(&g.dir).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(how))).collect();
        made.sort();
        let i = pn_media::load_image(made.first().unwrap_or_else(|| panic!("{how}: no picture beside {}", f.display()))).unwrap();
        assert_eq!((i.w as usize, i.h as usize), (size[0], size[1]));
        let want = eye(if how == "anaglyph" { 5 } else { 3 }, size[0] as u32, size[1] as u32);
        let e = far(&i.px, &want);
        assert!(e < 2e-3, "{how}: {e}");
    }
}
