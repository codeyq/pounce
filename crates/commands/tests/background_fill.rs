//! clip-background-fill: what a picture of another shape leaves of the frame is the picture itself (blurred or as it is, as large as the frame), the picture
//! turned over at its edges, or a colour. Each way against what a person would calculate from the picture that is seen; the whole against a golden picture.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

/// 16:9 and 9:16 of these: 1024 x 576 and 324 x 576, whole pixels each.
const W: usize = 1024;
const H: usize = 576;
const N: usize = 324;
struct Rig {
    app: Arc<App>,
    clip: Id,
}
/// Something smooth with a direction, and a few hard edges.
fn scene(w: usize, h: usize) -> Image {
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            let ring = (((x - 0.4) * w as f32 / h as f32).hypot(y - 0.35) < 0.12) as u8 as f32;
            let c = [0.15 + 0.6 * x, 0.2 + 0.5 * y, 0.7 - 0.4 * x * y];
            [c[0] * (1.0 - ring) + 0.9 * ring, c[1] * (1.0 - ring) + 0.85 * ring, c[2] * (1.0 - ring) + 0.3 * ring, 1.0]
        })
        .collect();
    Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() }
}
fn file(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/background_fill");
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap().join(name)
}
impl Rig {
    /// A picture of `pic` in a timeline of `size`.
    fn new(pic: (usize, usize), size: (usize, usize)) -> Rig {
        let app = App::new(Engine::new());
        // (tests run beside each other: each has a file of its own)
        static FILES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let path = file(&format!("{}x{}-{}.png", pic.0, pic.1, FILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        pn_media::save_image(&path, &scene(pic.0, pic.1), ImageFormat::Png16, 1.0).unwrap();
        let r = Rig { app, clip: 0 };
        r.ok("project", json!({"op": "new", "name": "F", "rate": "25", "size": [size.0, size.1], "discard": true}));
        r.ok("media_import", json!({"paths": [path]}));
        let media = *r.app.engine.doc.snapshot().media.keys().next().unwrap();
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [size.0, size.1]}));
        r.ok("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}}));
        let clip = r.app.engine.doc.snapshot().active().unwrap().video[0].clips[0].id;
        r.ok("param_set", json!({"target": format!("clip:{clip}"), "values": {"fit": "fit"}}));
        Rig { clip, ..r }
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn fill(&self, values: Value) -> u64 {
        let o = self.ok("fx", json!({"op": "add", "target": format!("clip:{}", self.clip), "type": "background_fill", "values": values}));
        o["fx"][0].as_str().and_then(|s| s.strip_prefix("fx:")?.parse().ok()).unwrap_or_else(|| panic!("{o}"))
    }
    fn set(&self, fx: u64, values: Value) {
        self.ok("param_set", json!({"target": format!("fx:{fx}"), "values": values}));
    }
    fn clip_set(&self, values: Value) {
        self.ok("param_set", json!({"target": format!("clip:{}", self.clip), "values": values}));
    }
    fn picture(&self) -> Pic {
        let q = self.app.engine.doc.snapshot().active().unwrap().clone();
        let (w, h) = (q.width as usize, q.height as usize);
        let i = self.app.engine.render_frame(&q, Time::SECOND, &RenderOpts::new(w as u32, h as u32)).unwrap();
        Pic { w, h, px: i.px }
    }
}
#[derive(Clone)]
struct Pic {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}
impl Pic {
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let p = self.px[y * self.w + x];
        [p[0], p[1], p[2]]
    }
    /// Between pixels, in pixels of the frame.
    fn between(&self, x: f64, y: f64) -> [f64; 3] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (fx, fy) = (x - i, y - j);
        let get = |i: f64, j: f64| self.at(i.clamp(0.0, self.w as f64 - 1.0) as usize, j.clamp(0.0, self.h as f64 - 1.0) as usize);
        let (a, b, c, d) = (get(i, j), get(i + 1.0, j), get(i, j + 1.0), get(i + 1.0, j + 1.0));
        [0, 1, 2].map(|k| ((a[k] as f64 * (1.0 - fx) + b[k] as f64 * fx) * (1.0 - fy)) + (c[k] as f64 * (1.0 - fx) + d[k] as f64 * fx) * fy)
    }
}
fn far(a: [f32; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|c| (a[c] as f64 - b[c]).abs()).fold(0.0, f64::max)
}
/// Every pixel against what it should be, and the one that is furthest from it.
fn all(p: &Pic, most: f64, what: &str, want: impl Fn(usize, usize) -> [f64; 3]) {
    let (mut worst, mut at) = (0.0, (0, 0));
    for y in 0..p.h {
        for x in 0..p.w {
            let d = far(p.at(x, y), want(x, y));
            if d > worst {
                (worst, at) = (d, (x, y));
            }
        }
    }
    assert!(worst <= most, "{what}: {worst} at {at:?}: {:?} instead of {:?}", p.at(at.0, at.1), want(at.0, at.1));
}
const X0: usize = (W - N) / 2;
fn wide(p: [f32; 3]) -> [f64; 3] {
    p.map(|v| v as f64)
}
#[test]
fn upright_in_a_wide_frame() {
    let r = Rig::new((N, H), (W, H));
    let bare = r.picture();
    assert!(bare.at(X0 - 1, 100) == [0.0; 3] && bare.at(X0, 100) != [0.0; 3] && bare.at(X0 + N, 100).iter().all(|v| *v < 1e-3), "it fills {X0}..{}: {:?}", X0 + N, [X0 - 1, X0, X0 + 1, X0 + N - 1, X0 + N].map(|x| bare.at(x, 100)));
    let inside = |x: usize| (X0..X0 + N).contains(&x);
    let fx = r.fill(json!({"mode": "solid", "color": [1.0, 0.5, 0.25, 1.0]}));
    // a colour
    let p = r.picture();
    let orange = wide(p.at(0, 0));
    all(&p, 1.0 / 512.0, "solid", |x, y| if inside(x) { wide(bare.at(x, y)) } else { orange });
    let shown = [1.0, 0.5, 0.25].map(|v| pn_color::Transfer::Srgb.decode(v).powf(1.0 / 2.4));
    assert!(far(p.at(0, 0), shown) < 0.004, "the colour is the one of the swatch: {orange:?}");
    // turned over at its edges, as often as it must be
    r.set(fx, json!({"mode": "mirrored"}));
    let p = r.picture();
    let turned = |x: usize| {
        let k = (x as i64 - X0 as i64).rem_euclid(2 * N as i64);
        X0 + (if k < N as i64 { k } else { 2 * N as i64 - 1 - k }) as usize
    };
    all(&p, 1.0 / 400.0, "mirrored", |x, y| wide(bare.at(turned(x), y)));
    // as large as the frame: its width decides, its middle stays in the middle
    r.set(fx, json!({"mode": "scaled"}));
    let p = r.picture();
    let k = W as f64 / N as f64;
    let source = |x: usize, y: usize, zoom: f64| {
        let q = [(x as f64 + 0.5 - W as f64 / 2.0) / (k * zoom) + W as f64 / 2.0, (y as f64 + 0.5 - H as f64 / 2.0) / (k * zoom) + H as f64 / 2.0];
        bare.between(q[0].clamp(X0 as f64 + 0.5, (X0 + N) as f64 - 0.5), q[1])
    };
    all(&p, 1.0 / 128.0, "scaled", |x, y| if inside(x) { wide(bare.at(x, y)) } else { source(x, y, 1.0) });
    r.set(fx, json!({"zoom": 1.5}));
    let p = r.picture();
    all(&p, 1.0 / 128.0, "zoomed", |x, y| if inside(x) { wide(bare.at(x, y)) } else { source(x, y, 1.5) });
    // and blurred: a Gaussian, the radius is two of its standard deviations
    r.set(fx, json!({"mode": "blurred", "zoom": 1.0, "blur": 60}));
    let p = r.picture();
    let sigma = 60.0 * H as f64 / 1080.0 * 0.5;
    let reach = (sigma * 4.0).ceil() as i64;
    let weights: Vec<f64> = (-reach..=reach).map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp()).collect();
    let sum: f64 = weights.iter().sum();
    let spread = Pic { w: W, h: H, px: (0..W * H).map(|i| source(i % W, i / W, 1.0)).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]).collect() };
    let pass = |p: &Pic, across: bool| Pic {
        px: (0..W * H)
            .map(|i| {
                let (x, y) = ((i % W) as i64, (i / W) as i64);
                let mut v = [0.0f64; 3];
                for (n, w) in weights.iter().enumerate() {
                    let o = n as i64 - reach;
                    let q = if across { p.at((x + o).clamp(0, W as i64 - 1) as usize, y as usize) } else { p.at(x as usize, (y + o).clamp(0, H as i64 - 1) as usize) };
                    (0..3).for_each(|c| v[c] += w * q[c] as f64)
                }
                [(v[0] / sum) as f32, (v[1] / sum) as f32, (v[2] / sum) as f32, 1.0]
            })
            .collect(),
        ..p.clone()
    };
    let want = pass(&pass(&spread, true), false);
    all(&p, 2.5 / 255.0, "blurred", |x, y| if inside(x) { wide(bare.at(x, y)) } else { wide(want.at(x, y)) });
    assert!(far(p.at(10, 300), wide(spread.at(10, 300))) > 0.0);
    // darker: half of the light, the picture stays
    let before = p;
    r.set(fx, json!({"brightness": 50}));
    let p = r.picture();
    let gamma = |v: f64| (v.max(0.0).powf(2.4) * 0.5).powf(1.0 / 2.4);
    let (x, y) = (60, 200);
    let want = wide(before.at(x, y));
    assert!(far(p.at(x, y), want.map(gamma)) < 0.01, "{:?} of {want:?}", p.at(x, y));
    all(&p, 1.0 / 512.0, "inside", |x, y| if inside(x) { wide(bare.at(x, y)) } else { wide(p.at(x, y)) });
    // a share of it
    r.set(fx, json!({"mode": "solid", "color": [1.0, 1.0, 1.0, 1.0], "brightness": 100, "mix": 50}));
    let p = r.picture();
    assert!((p.at(5, 5)[0] - 0.5).abs() < 0.3 && p.at(5, 5)[0] > 0.2 && far(p.at(W / 2, 5), wide(bare.at(W / 2, 5))) < 1.0 / 400.0, "{:?}", p.at(5, 5));
}
/// Wide footage in an upright frame, and pictures that were moved, turned, zoomed, flipped or cropped: nothing is left empty, the picture itself stays.
#[test]
fn nothing_is_left_empty() {
    for (pic, size) in [((W, H), (N, H)), ((N, H), (W, H)), ((320, 320), (640, 360))] {
        let r = Rig::new(pic, size);
        let fx = r.fill(json!({"mode": "mirrored"}));
        for (what, values) in [
            ("as it is", json!({"opacity": 100})),
            ("moved", json!({"position": [40, -20]})),
            ("smaller", json!({"position": [0, 0], "zoom": [0.4, 0.4]})),
            ("turned", json!({"zoom": [0.8, 0.8], "rotation": 30})),
            ("flipped", json!({"rotation": 0, "flip_h": true, "zoom": [0.5, 0.6]})),
            ("cropped", json!({"flip_h": false, "zoom": [1, 1], "crop": [30, 10, 0, 20]})),
            ("cropped softly", json!({"crop_soft": 12})),
            ("in perspective", json!({"crop": [0, 0, 0, 0], "crop_soft": 0, "yaw": 25, "zoom": [0.6, 0.6]})),
        ] {
            r.clip_set(values);
            r.set(fx, json!({"enabled": false}));
            let bare = r.picture();
            r.set(fx, json!({"enabled": true}));
            for mode in ["blurred", "scaled", "mirrored"] {
                r.set(fx, json!({"mode": mode}));
                let p = r.picture();
                // every colour of the scene is lighter than this in some channel
                let dark = (0..p.w * p.h).filter(|i| p.px[*i][..3].iter().all(|v| *v < 0.08)).count();
                assert!(dark == 0, "{pic:?} in {size:?} {what} {mode}: {dark} pixels are empty");
                // what is wholly the picture stays what it is
                let (mut whole, mut other) = (0, 0);
                for y in 2..p.h - 2 {
                    for x in 2..p.w - 2 {
                        let solid = (y - 2..=y + 2).all(|y| (x - 2..=x + 2).all(|x| bare.at(x, y).iter().any(|v| *v > 0.1)));
                        if solid && what != "cropped softly" {
                            whole += 1;
                            other += (far(p.at(x, y), wide(bare.at(x, y))) > 1.0 / 300.0) as usize;
                        }
                    }
                }
                assert!(other == 0 && (whole > 1000 || what == "cropped softly"), "{pic:?} in {size:?} {what} {mode}: {other} of {whole} pixels of the picture were changed");
            }
        }
    }
}
/// A picture with a small hole in it, and one whose edges are soft or lie between pixels: the background has neither the hole nor a dark line.
#[test]
fn holes_and_soft_edges_are_filled() {
    let r = Rig::new((N, H), (W, H));
    r.ok("fx", json!({"op": "add", "target": format!("clip:{}", r.clip), "type": "shape_mask", "values": {"shape": "ellipse", "size": [0.02, 0.04], "feather": 0, "invert": true}}));
    r.fill(json!({"mode": "blurred", "blur": 200}));
    let p = r.picture();
    let dark = p.px.iter().filter(|c| c[..3].iter().all(|v| *v < 0.15)).count();
    assert!(dark == 0, "{dark} pixels are empty");
    // in the light that a camera recorded a colour is the one of the swatch as well
    let log = Rig::new((N, H), (W, H));
    log.ok("color_manage", json!({"op": "input", "clips": [format!("clip:{}", log.clip)], "space": "slog3-sgamut3cine"}));
    log.fill(json!({"mode": "solid", "color": [1.0, 0.5, 0.25, 1.0]}));
    let shown = [1.0, 0.5, 0.25].map(|v| pn_color::Transfer::Srgb.decode(v).powf(1.0 / 2.4));
    assert!(far(log.picture().at(3, 3), shown) < 0.004, "{:?} instead of {shown:?}", log.picture().at(3, 3));
    // a grey picture: whatever its edges are like, its background is that grey
    let path = file("grey.png");
    let px = vec![[0.5, 0.5, 0.5, 1.0]; 200 * 301];
    pn_media::save_image(&path, &Image { w: 200, h: 301, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    r.ok("media_import", json!({"paths": [path]}));
    let p = r.app.engine.doc.snapshot();
    let media = *p.media.iter().find(|m| m.1.path.ends_with("grey.png")).unwrap().0;
    r.ok("timeline", json!({"op": "create", "name": "Grey", "rate": "25", "size": [640, 360]}));
    r.ok("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}}));
    let clip = r.app.engine.doc.snapshot().active().unwrap().video[0].clips[0].id;
    let r = Rig { clip, app: r.app.clone() };
    let fx = r.fill(json!({"mode": "mirrored"}));
    // a small hole in it is that grey as well, and where it is soft the colour behind it is seen through
    let hole = r.ok("fx", json!({"op": "add", "target": format!("clip:{clip}"), "type": "shape_mask", "index": 0, "values": {"shape": "ellipse", "size": [0.03, 0.05], "feather": 0, "invert": true}}));
    r.set(fx, json!({"mode": "blurred", "blur": 300}));
    let p = r.picture();
    let order: Vec<String> = r.app.engine.doc.snapshot().active().unwrap().video[0].clips[0].fx.iter().map(|f| f.kind.clone()).collect();
    if order == ["shape_mask", "background_fill"] {
        assert!(far(p.at(320, 180), wide(p.at(20, 20))) < 0.012, "{:?} {:?}", p.at(320, 180), p.at(20, 20));
    } else {
        panic!("{order:?} {hole}")
    }
    r.ok("fx", json!({"op": "remove", "fx": hole["fx"][0]}));
    r.set(fx, json!({"mode": "solid", "color": [1.0, 1.0, 1.0, 1.0]}));
    r.clip_set(json!({"fit": "fit", "crop": [20, 20, 20, 20], "crop_soft": 30}));
    let p = r.picture();
    let grey = p.at(320, 180)[0];
    let between = p.px.iter().filter(|c| c[0] > grey + 0.05 && c[0] < 0.95).count();
    assert!(between > 2000, "{between}");
    r.clip_set(json!({"crop": [0, 0, 0, 0], "crop_soft": 0}));
    for values in [json!({"fit": "fit"}), json!({"crop": [20, 33, 7, 0], "crop_soft": 14}), json!({"zoom": [0.713, 0.713], "rotation": 17}), json!({"crop": [0, 0, 0, 0]}), json!({"crop": [40, 0, 0, 30], "crop_soft": 0, "crop_stays": true, "position": [50, 20]})] {
        r.clip_set(values.clone());
        for mode in ["mirrored", "scaled", "blurred"] {
            r.set(fx, json!({"mode": mode}));
            let p = r.picture();
            let grey = p.at(320, 180);
            let (mut worst, mut at) = (0.0, (0, 0));
            for y in 0..360 {
                for x in 0..640 {
                    let d = far(p.at(x, y), wide(grey));
                    if d > worst { (worst, at) = (d, (x, y)) }
                }
            }
            assert!(worst < 0.012, "{values} {mode}: {worst} at {at:?}");
        }
    }
}
/// The golden picture: the four ways, one below the other, upright in a wide frame.
#[test]
fn it_looks_as_it_did() {
    let r = Rig::new((N, H), (W, H));
    let fx = r.fill(json!({}));
    let mut px: Vec<[f32; 4]> = vec![];
    for values in [json!({"mode": "blurred"}), json!({"mode": "scaled"}), json!({"mode": "mirrored"}), json!({"mode": "solid", "color": [0.1, 0.2, 0.4, 1.0]})] {
        r.set(fx, values);
        let p = r.picture();
        // a quarter of its size: means of 4 x 4
        for y in 0..H / 4 {
            for x in 0..W / 4 {
                let mut s = [0.0f32; 4];
                (0..16).for_each(|i| { let q = p.px[(y * 4 + i / 4) * W + x * 4 + i % 4]; (0..4).for_each(|c| s[c] += q[c] / 16.0) });
                px.push(s)
            }
        }
    }
    let (w, h) = ((W / 4) as u32, (H / 4 * 4) as u32);
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/reference/background-fill.png");
    if std::env::var_os("POUNCE_BLESS").is_some() {
        pn_media::save_image(&golden, &Image { w, h, px: px.clone(), color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap();
    }
    let g = pn_media::load_image(&golden).unwrap_or_else(|e| panic!("{}: {e:#}", golden.display()));
    assert_eq!((g.w, g.h), (w, h));
    let worst = px.iter().zip(&g.px).map(|(a, b)| far([a[0], a[1], a[2]], wide([b[0], b[1], b[2]]))).fold(0.0, f64::max);
    assert!(worst < 4.0 / 255.0, "{worst}");
}
/// For an agent the effect is one of those that are listed, with its ranges; what it does not know is refused.
#[test]
fn it_is_an_effect_like_the_others() {
    let r = Rig::new((N, H), (W, H));
    let o = r.ok("schema_get", json!({"kind": "effect", "id": "background_fill"}));
    assert!(o.to_string().contains("mirrored") && o.to_string().contains("solid"), "{o}");
    let e = r.app.call(&Ctx::none(), "fx", json!({"op": "add", "target": format!("clip:{}", r.clip), "type": "background_fill", "values": {"mode": "tiled"}})).map(|o| o.json).unwrap_err();
    assert!(format!("{e:#}").contains("blurred"), "{e:#}");
    // of a timeline of another size the blur is as wide a part of the frame
    let fx = r.fill(json!({"blur": 100}));
    r.ok("timeline", json!({"op": "settings", "values": {"size": [W * 2, H * 2]}}));
    let o = r.ok("param_get", json!({"target": format!("fx:{fx}")}));
    assert!(o.to_string().contains("\"blur\":100"), "{o}");
}
