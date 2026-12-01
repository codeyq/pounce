//! `frame_get(op=pixel)`: one pixel of a frame, or the mean of a square around it, on the output side and on the source side, equal to the values
//! of the pictures themselves.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 64;
const H: u32 = 36;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    file: Image,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn noise(x: u32, y: u32, c: u32) -> f32 {
    let v = ((x * 7 + y * 131 + c * 977) as f32 * 12.9898).sin() * 43758.547;
    // what 16 bits hold
    ((v - v.floor()) * 65535.0).round() / 65535.0
}
impl Rig {
    /// A still of known values on V1, a timeline of its size.
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-pixel-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let px = (0..H).flat_map(|y| (0..W).map(move |x| [noise(x, y, 0), noise(x, y, 1), noise(x, y, 2), 1.0])).collect();
        let file = Image { w: W, h: H, px, color_space: "srgb".into() };
        let path = dir.join("card.png");
        pn_media::save_image(&path, &file, ImageFormat::Png16, 1.0).unwrap();
        let app = App::new(Engine::new());
        let r = Rig { app, dir, file };
        r.ok("media_import", json!({"paths": [path]}));
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        r.ok("place", json!({"source": {"media": "media:1", "duration": "2"}, "mode": "append"}));
        r
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn no(&self, a: Value) -> String {
        match self.app.call(&Ctx::none(), "frame_get", a.clone()) {
            Ok(o) => panic!("{a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn clip(&self) -> Id {
        self.app.engine.active().unwrap().video[0].clips[0].id
    }
    fn pixel(&self, mut a: Value) -> Value {
        a["op"] = json!("pixel");
        self.ok("frame_get", a)
    }
    /// The frame as it is rendered for the screen and for files.
    fn frame(&self, t: f64) -> Image {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::from_secs(t), &RenderOpts { quality: Quality::High, ..RenderOpts::new(q.width, q.height) }).unwrap()
    }
}
fn rgb(v: &Value) -> [f64; 3] {
    let a = v["rgb"].as_array().unwrap_or_else(|| panic!("{v}"));
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}
/// The mean of a square, as far as it lies in the picture.
fn mean(i: &Image, x: u32, y: u32, r: u32) -> [f64; 3] {
    let (mut s, mut n) = ([0.0; 3], 0.0);
    for yy in y.saturating_sub(r)..=(y + r).min(i.h - 1) {
        for xx in x.saturating_sub(r)..=(x + r).min(i.w - 1) {
            let p = i.px[(yy * i.w + xx) as usize];
            (0..3).for_each(|c| s[c] += p[c] as f64);
            n += 1.0;
        }
    }
    s.map(|v| v / n)
}
fn same(a: [f64; 3], b: [f64; 3], tol: f64, what: &str) {
    assert!((0..3).all(|i| (a[i] - b[i]).abs() <= tol), "{what}: {a:?} instead of {b:?}");
}
#[test]
fn a_pixel_is_what_the_picture_holds() {
    let r = Rig::new("output");
    r.ok("param_set", json!({"target": format!("node:{}/1", r.clip()), "values": {"exposure": 0.4, "saturation": 1.3}}));
    let img = r.frame(1.0);
    for (x, y, radius) in [(0, 0, 0), (63, 35, 0), (17, 9, 0), (17, 9, 1), (0, 0, 3), (63, 20, 5), (30, 18, 64)] {
        let o = r.pixel(json!({"at": ["1s"], "xy": [x, y], "radius": radius}));
        let p = &o["pixels"][0];
        same(rgb(p), mean(&img, x, y, radius), 1.1e-4, &format!("{x},{y} ±{radius}"));
        assert_eq!((&p["xy"], &o["side"], o["area"].as_u64()), (&json!([x, y]), &json!("output"), Some(2 * radius as u64 + 1)));
        // the same colour in the other units
        let c = rgb(p);
        let code: Vec<i64> = c.iter().map(|v| (v * 1023.0).round() as i64).collect();
        let got: Vec<i64> = p["code10"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        assert!(code.iter().zip(&got).all(|(a, b)| (a - b).abs() <= 1), "{code:?} {got:?}");
        let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        let s = if d < 1e-6 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
        let hsl: Vec<f64> = p["hsl"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!((hsl[1] - s).abs() < 2e-3 && (hsl[2] - l).abs() < 2e-3 && (0.0..360.0).contains(&hsl[0]), "{hsl:?} {s} {l}");
        // light of a display of 100 nits
        let nits: Vec<f64> = p["nits"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!((0..3).all(|i| (nits[i] - 100.0 * c[i].signum() * c[i].abs().powf(2.4)).abs() < 0.15), "{nits:?} {c:?}");
    }
    // several at once, in order
    let o = r.pixel(json!({"at": ["1s"], "xy": [[5, 6], [40, 30]]}));
    let v = o["pixels"].as_array().unwrap();
    assert_eq!(v.len(), 2);
    same(rgb(&v[0]), mean(&img, 5, 6, 0), 1.1e-4, "first");
    same(rgb(&v[1]), mean(&img, 40, 30, 0), 1.1e-4, "second");
    // without grades, and the middle of a clip
    let o = r.pixel(json!({"clip": format!("clip:{}", r.clip()), "xy": [5, 6], "bypass_grades": true}));
    assert!((rgb(&o["pixels"][0])[0] - rgb(&v[0])[0]).abs() > 1e-3, "the grade is not in it");
}
#[test]
fn the_source_side_is_what_the_file_holds() {
    let r = Rig::new("source");
    let c = r.clip();
    r.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": -2.0}}));
    r.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 40}}));
    for (x, y, radius) in [(0, 0, 0), (63, 35, 0), (17, 9, 2), (1, 35, 4)] {
        let o = r.pixel(json!({"at": ["1s"], "xy": [x, y], "radius": radius, "raw": true}));
        let p = &o["pixels"][0];
        same(rgb(p), mean(&r.file, x, y, radius), 1.5e-4, &format!("{x},{y} ±{radius}: {o}"));
        assert_eq!((p["clip"].as_str(), p["media"].as_str(), p["space"].as_str()), (Some(&*format!("clip:{c}")), Some("media:1"), Some("srgb")), "{o}");
    }
    // a picture moved by 10 pixels: the pixel of the file that is seen there; beside it there is none
    r.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"position": [10, 0], "opacity": 100}}));
    let o = r.pixel(json!({"at": ["1s"], "xy": [[30, 9], [4, 9]], "raw": true}));
    same(rgb(&o["pixels"][0]), mean(&r.file, 20, 9, 0), 1.5e-4, "moved");
    assert!(o["pixels"][1]["clip"].is_null() && o["pixels"][1]["rgb"].is_null(), "{o}");
    // above another one: what is on top is meant; a clip that is named is meant even below
    r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "on_top", "at": "0"}));
    let top = r.app.engine.active().unwrap().video.iter().rev().find_map(|t| t.clips.first().map(|c| c.id)).unwrap();
    assert_ne!(top, c);
    let o = r.pixel(json!({"at": ["1s"], "xy": [30, 9], "raw": true}));
    assert_eq!(o["pixels"][0]["clip"], json!(format!("clip:{top}")), "{o}");
    let o = r.pixel(json!({"clip": format!("clip:{c}"), "xy": [30, 9], "raw": true}));
    same(rgb(&o["pixels"][0]), mean(&r.file, 20, 9, 0), 1.5e-4, "below");
    // of media, in its own pixels
    let o = r.pixel(json!({"ids": ["media:1"], "xy": [20, 9], "raw": true}));
    same(rgb(&o["pixels"][0]), mean(&r.file, 20, 9, 0), 1.5e-4, "media");
    // a log recording says its light too: mid grey is at 0 stops
    r.ok("media_set", json!({"op": "set", "ids": ["media:1"], "values": {"color_space": "slog3-sgamut3cine"}}));
    let o = r.pixel(json!({"ids": ["media:1"], "xy": [20, 9], "raw": true}));
    let p = &o["pixels"][0];
    assert_eq!(p["space"], "slog3-sgamut3cine");
    let code = mean(&r.file, 20, 9, 0);
    let want = code.map(|v| (pn_color::space("slog3-sgamut3cine").tf.decode(v) / 0.18).log2());
    let got = p["stops"].as_array().unwrap_or_else(|| panic!("{o}"));
    for i in 0..3 {
        match got[i].as_f64() {
            Some(g) => assert!((g - want[i]).abs() < 2e-2, "{got:?} {want:?}"),
            None => assert!(!want[i].is_finite() || want[i] < -12.0, "{got:?} {want:?}"),
        }
    }
    assert!(p["nits"].is_null(), "scene light has no nits: {p}");
}
#[test]
fn what_is_no_pixel_is_refused_with_the_range() {
    let r = Rig::new("refused");
    for (a, says) in [
        (json!({"op": "pixel", "at": ["1s"]}), "xy"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [64, 3]}), "63"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [3, -1]}), "35"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [3]}), "xy"),
        (json!({"op": "pixel", "at": ["1s"], "xy": [1, 1], "radius": 65}), "64"),
        (json!({"op": "pixel", "at": ["1s", "1.2s"], "xy": [1, 1]}), "one"),
        (json!({"op": "pixel", "ids": ["media:1", "media:1"], "xy": [1, 1]}), "one"),
    ] {
        let e = r.no(a.clone());
        assert!(e.contains(says), "{a}: {e}");
    }
}
