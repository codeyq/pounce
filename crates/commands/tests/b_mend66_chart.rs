//! b-mend66, color-chart: charts as they are held before a camera, anywhere in the picture and any way up, and pictures of other things in rows, which are no charts. (The rig is judge48b_chart's.)
#![allow(dead_code)]
use pn_base::*;
use pn_color::chart::{Chart, homography};
use pn_color::{D65, Gamut, Mat3, space};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 1920;
const H: u32 = 1080;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clip: Id,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// A still of linear light of S-Gamut3.Cine, as S-Log3.
    fn new(name: &str, light: impl Fn(u32, u32) -> [f64; 3]) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-bm66-chart-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Rig { app: App::new(Engine::new()), dir, clip: 0 };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        r.clip = r.add("shot", light);
        r
    }
    /// One more of the same camera, two seconds behind what is there.
    fn add(&self, name: &str, light: impl Fn(u32, u32) -> [f64; 3]) -> Id {
        let s = space("slog3-sgamut3cine");
        let px = (0..W * H).map(|i| light(i % W, i / W).map(|v| s.tf.encode(v) as f32)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
        let path = self.dir.join(format!("{name}.png"));
        pn_media::save_image(&path, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let m = self.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
        self.ok("color_manage", json!({"op": "input", "ids": [m], "space": "slog3-sgamut3cine"}));
        let o = self.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}));
        o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap()
    }
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, v: Value) -> String {
        match self.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "grade", v.clone()) {
            Ok(o) => panic!("{v}: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn solve(&self, more: Value) -> Value {
        let mut a = json!({"op": "chart", "clip": format!("clip:{}", self.clip)});
        for (k, v) in more.as_object().unwrap() {
            a[k] = v.clone()
        }
        self.ok("grade", a)
    }
    /// The picture in a space, as it is graded.
    fn picture(&self, id: &str) -> Image {
        self.picture_at(Time::SECOND, id)
    }
    fn picture_at(&self, t: Time, id: &str) -> Image {
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, t, &RenderOpts { quality: Quality::High, exact: true, output: Some(id.into()), ..RenderOpts::new(W, H) }).unwrap()
    }
}
/// What the camera does to light of Rec.2020: mixes, a cast, and how bright.
fn camera(stops: f64) -> Mat3 {
    let k = stops.exp2();
    Gamut::Rec2020.to(Gamut::SGamut3Cine).mul(&Mat3([0.88 * k, 0.14 * k, -0.02 * k, 0.05 * k, 0.80 * k, 0.10 * k, 0.02 * k, 0.12 * k, 0.62 * k]))
}
/// A board with a chart on it, in front of a wall with stripes and things; noise.
fn scene(of: &Chart, quad: [[f64; 2]; 4], cam: Mat3) -> impl Fn(u32, u32) -> [f64; 3] {
    let patches = of.light(Gamut::Rec2020, D65);
    let h = homography(quad).unwrap();
    let back = Mat3(h).inverse();
    let (cols, rows) = (of.cols as f64, of.rows() as f64);
    move |x, y| {
        let p = [(x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / H as f64];
        let q = back.apply([p[0], p[1], 1.0]);
        let (u, v) = (q[0] / q[2], q[1] / q[2]);
        let mut l = if (-0.06..1.06).contains(&u) && (-0.09..1.09).contains(&v) {
            let (a, b) = (u * cols, v * rows);
            let (i, j) = (a.floor(), b.floor());
            let inside = |t: f64| (0.09..0.91).contains(&(t - t.floor()));
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) && inside(a) && inside(b) { patches[j as usize * of.cols + i as usize] } else { [0.03, 0.03, 0.03] }
        } else {
            let s = ((p[0] * 19.0).sin() * (p[1] * 13.0).cos() * 0.5 + 0.5) * 0.4 + 0.05;
            let brick = ((p[0] * 14.0) as i32 + (p[1] * 8.0) as i32) % 3;
            [s + 0.1 * brick as f64, s * 0.8 + 0.03, s * 0.6 + 0.05 * (2 - brick) as f64]
        };
        let mut n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(2_246_822_519)).wrapping_mul(3_266_489_917);
        n ^= n >> 15;
        let noise = 1.0 + 0.012 * ((n & 0xffff) as f64 / 65535.0 - 0.5);
        l = cam.apply(l).map(|v| v * noise);
        l
    }
}

fn near(quad: [[f64; 2]; 4], o: &Value) -> bool {
    let q: Vec<[f64; 2]> = serde_json::from_value(o["quad"].clone()).unwrap();
    q.iter().zip(quad).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.015)
}
/// A number from 0 to 1 that is always the same for these.
fn some(a: u32, b: u32) -> f64 {
    let mut v = a.wrapping_mul(2_654_435_761).wrapping_add(b.wrapping_mul(0x9e37_79b9)).wrapping_mul(3_266_489_917);
    v ^= v >> 13;
    v = v.wrapping_mul(0x5bd1_e995);
    v ^= v >> 15;
    (v & 0xffff) as f64 / 65535.0
}
/// Where the corners of a chart are that is so wide, turned by so many degrees and slanted.
fn held(of: &Chart, w: f64, turn: f64, at: [f64; 2], slant: [f64; 2]) -> [[f64; 2]; 4] {
    let (s, c) = turn.to_radians().sin_cos();
    [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]].map(|[u, v]: [f64; 2]| {
        let z = 1.0 + 2.0 * (slant[0] * u + slant[1] * v);
        let (x, y) = (u * w / z, v * w * of.rows() as f64 / of.cols as f64 / z);
        [at[0] + x * c - y * s, at[1] + (x * s + y * c) * W as f64 / H as f64]
    })
}
/// From a fifth of the width on, each quarter of a turn and between them, in the corners of the picture, dark and bright, the large chart of either edition and the small one.
#[test]
fn charts_however_they_are_held() {
    let cases = [
        ("colorchecker_sg", 0.22, 0.0, [0.2, 0.25], [0.0, 0.0], -1.0),
        ("colorchecker_sg", 0.35, 90.0, [0.75, 0.5], [0.1, 0.0], 0.0),
        ("colorchecker_sg_2005", 0.4, 180.0, [0.5, 0.45], [0.0, 0.12], 0.5),
        ("colorchecker_sg", 0.38, 270.0, [0.4, 0.5], [-0.1, 0.05], 0.0),
        ("colorchecker_sg", 0.45, 17.0, [0.55, 0.5], [0.15, -0.1], -0.5),
        ("colorchecker", 0.16, 0.0, [0.8, 0.8], [0.0, 0.0], 0.0),
        ("colorchecker", 0.3, 100.0, [0.3, 0.5], [0.1, 0.1], -1.0),
        ("colorchecker", 0.33, 0.0, [0.45, 0.55], [0.0, 0.0], -0.5),
    ];
    let mut bad = vec![];
    for (n, (id, w, turn, at, slant, stops)) in cases.into_iter().enumerate() {
        let of = Chart::named(id).unwrap();
        let quad = held(&of, w, turn, at, slant);
        assert!(quad.iter().flatten().all(|v| (0.01..0.99).contains(v)), "{n}: {quad:?}");
        let r = Rig::new(&format!("any-{n}"), scene(&of, quad, camera(stops)));
        match r.app.call(&Ctx { actor: "cli", ..Ctx::none() }, "grade", json!({"op": "chart", "clip": format!("clip:{}", r.clip)})) {
            Err(e) => bad.push(format!("{n} {id} {w} {turn}: {e:#}")),
            Ok(o) => {
                let o = o.json;
                if o["chart"] != id || o["delta_e"]["max"].as_f64().unwrap() > 3.0 || !near(quad, &o) {
                    bad.push(format!("{n} {id} {w} {turn}: {} {} {}", o["chart"], o["delta_e"]["max"], o["quad"]))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Things in rows that are no charts: swatches of paint, bricks, keys, a board of squares, a scale of colours, and the patches of a chart in another order. Nothing is found, neither where
/// nobody says what it is nor by either name, and nothing is changed.
#[test]
fn what_lies_in_rows_is_no_chart() {
    let sg = Chart::named("colorchecker_sg").unwrap();
    let small = Chart::named("colorchecker").unwrap();
    let of = |kind: &str, cols: usize, rows: usize| {
        let lab = (0..cols * rows).map(|k| {
            let (r, c, l) = (|n: u32| some(k as u32, n), (k % cols) as f64 / cols as f64, (k / cols) as f64 / rows as f64);
            match kind {
                "paint" => [20.0 + 75.0 * r(1), 100.0 * r(2) - 50.0, 100.0 * r(3) - 50.0],
                "bricks" => [45.0 + 6.0 * r(1), 14.0 + 3.0 * r(2), 14.0 + 3.0 * r(3)],
                "keys" => [30.0 + 60.0 * r(1), 0.0, 0.0],
                "scale" => [25.0 + 65.0 * l, 60.0 * (c * 6.28).cos(), 60.0 * (c * 6.28).sin()],
                "squares" => if (k % cols + k / cols) % 2 == 0 { [90.0, 0.0, 0.0] } else { [15.0, 2.0, 1.0] },
                "large, in another order" => sg.lab[(k * 37 + 11) % 140],
                _ => small.lab[(k * 7 + 3) % 24],
            }
        });
        Chart { id: "custom".into(), cols, lab: lab.collect() }
    };
    let all = [("paint", 14, 10), ("paint", 6, 4), ("bricks", 14, 10), ("bricks", 6, 4), ("keys", 16, 9), ("scale", 14, 10), ("squares", 8, 6), ("large, in another order", 14, 10), ("small, in another order", 6, 4)];
    let r = Rig::new("rows", scene(&of(all[0].0, all[0].1, all[0].2), held(&sg, 0.5, 0.0, [0.5, 0.5], [0.05, 0.05]), camera(0.0)));
    for (n, (kind, cols, rows)) in all.into_iter().enumerate() {
        let x = of(kind, cols, rows);
        let clip = if n == 0 { r.clip } else { r.add(&format!("rows-{n}"), scene(&x, held(&x, 0.5, 0.0, [0.5, 0.5], [0.05, 0.05]), camera(0.0))) };
        let before = serde_json::to_vec(&*r.app.project()).unwrap();
        for chart in [None, Some("colorchecker_sg"), Some("colorchecker")] {
            let mut a = json!({"op": "chart", "clip": format!("clip:{clip}")});
            if let Some(c) = chart {
                a["chart"] = json!(c)
            }
            let e = r.no(a);
            assert!(e.contains("is found in the picture"), "{kind} {cols}x{rows} as {chart:?}: {e}");
        }
        assert_eq!(serde_json::to_vec(&*r.app.project()).unwrap(), before, "{kind}");
    }
}
