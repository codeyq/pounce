//! b-mend64, color-chart ("common multi-patch charts"): the ColorChecker Digital SG, which has the patches of the Classic in its middle, is found, told from the Classic, and solved. (The
//! rig is b_chart's.)
#![allow(dead_code)]
use pn_base::*;
use pn_color::chart::{CHARTS, Chart, homography};
use pn_color::{D65, Gamut, Mat3, space};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 960;
const H: u32 = 540;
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
        let dir = std::env::temp_dir().join(format!("pounce-b-mend64-chart-{name}-{}", std::process::id()));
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
const STRAIGHT: [[f64; 2]; 4] = [[0.12, 0.1], [0.88, 0.1], [0.88, 0.9], [0.12, 0.9]];
const SLANTED: [[f64; 2]; 4] = [[0.15, 0.12], [0.86, 0.2], [0.82, 0.88], [0.1, 0.83]];
const TURNED: [[f64; 2]; 4] = [[0.88, 0.88], [0.14, 0.9], [0.12, 0.14], [0.9, 0.1]];
/// Nobody says which chart it is.
#[test]
fn a_large_chart_is_told_from_a_small_one_and_solved() {
    for (n, (id, quad)) in [("colorchecker_sg", STRAIGHT), ("colorchecker_sg", SLANTED), ("colorchecker_sg", TURNED), ("colorchecker_sg_2005", SLANTED), ("colorchecker", SLANTED)].into_iter().enumerate() {
        let of = Chart::named(id).unwrap();
        let r = Rig::new(&format!("which-{n}"), scene(&of, quad, camera(0.6)));
        let o = r.solve(json!({}));
        let max = o["delta_e"]["max"].as_f64().unwrap();
        println!("{id}: {} ΔE mean {} max {max}, before {}", o["chart"], o["delta_e"]["mean"], o["delta_e"]["before"]);
        assert_eq!((o["chart"].as_str().unwrap(), o["found"].as_bool(), o["delta_e"]["patches"].as_array().unwrap().len()), (id, Some(true), of.lab.len()), "{o}");
        assert!(max <= 3.0, "{id}: {}", o["delta_e"]);
        let q: Vec<[f64; 2]> = serde_json::from_value(o["quad"].clone()).unwrap();
        // (the first patch first)
        assert!(q.iter().zip(quad).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.012), "{id}: {q:?}");
    }
}
/// By its name and by its corners; a chart that is not there is said.
#[test]
fn a_large_chart_by_its_name() {
    let of = Chart::named("colorchecker_sg").unwrap();
    let r = Rig::new("named", scene(&of, SLANTED, camera(-0.4)));
    for a in [json!({"chart": "colorchecker_sg"}), json!({"chart": "colorchecker_sg", "quad": SLANTED})] {
        let o = r.solve(a);
        assert!(o["chart"] == "colorchecker_sg" && o["delta_e"]["max"].as_f64().unwrap() <= 3.0, "{o}");
    }
    let small = Rig::new("small", scene(&Chart::named("colorchecker").unwrap(), SLANTED, camera(0.0)));
    let e = small.no(json!({"op": "chart", "clip": format!("clip:{}", small.clip), "chart": "colorchecker_sg"}));
    assert!(e.contains("no colorchecker_sg is found"), "{e}");
}
/// The numbers that the maker gives: greys around the edge, and the 24 colours of the Classic in E2 to J5, as this one is coated.
#[test]
fn the_numbers_of_the_large_chart() {
    for (large, small) in [("colorchecker_sg", "colorchecker"), ("colorchecker_sg_2005", "colorchecker_2005")] {
        let (l, s) = (Chart::named(large).unwrap(), Chart::named(small).unwrap());
        assert_eq!((l.lab.len(), l.cols, l.rows()), (140, 14, 10));
        for k in (0..140).filter(|k| k / 14 == 0 || k / 14 == 9 || k % 14 == 0 || k % 14 == 13) {
            assert!(l.neutral(k), "{large} {k}: {:?}", l.lab[k])
        }
        let apart: Vec<f64> = (0..24).map(|k| (0..3).map(|c| (l.lab[(k / 6 + 1) * 14 + k % 6 + 4][c] - s.lab[k][c]).powi(2)).sum::<f64>().sqrt()).collect();
        assert!(apart.iter().all(|d| *d < 22.0), "{large}: {apart:.1?}");
    }
    assert!(CHARTS.contains(&"colorchecker_sg"));
}
