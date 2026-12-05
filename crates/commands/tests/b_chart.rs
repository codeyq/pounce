//! `grade op=chart` (color-chart): a chart in perspective, through a camera that sees colours its own way, is found and solved.
use pn_base::*;
use pn_color::chart::{Chart, homography, lab, through};
use pn_color::{D65, Gamut, Mat3, space};
use pn_commands::difference::de2000;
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
        let dir = std::env::temp_dir().join(format!("pounce-b-chart-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Rig { app: App::new(Engine::new()), dir, clip: 0 };
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
        let s = space("slog3-sgamut3cine");
        let px = (0..W * H).map(|i| light(i % W, i / W).map(|v| s.tf.encode(v) as f32)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
        let path = r.dir.join("shot.png");
        pn_media::save_image(&path, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let m = r.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
        r.ok("color_manage", json!({"op": "input", "ids": [m], "space": "slog3-sgamut3cine"}));
        let o = r.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}));
        r.clip = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
        r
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
        let q = self.app.engine.active().unwrap();
        self.app.engine.render_frame(&q, Time::SECOND, &RenderOpts { quality: Quality::High, exact: true, output: Some(id.into()), ..RenderOpts::new(W, H) }).unwrap()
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
/// Every patch of the graded picture against the chart, ΔE2000.
fn far(img: &Image, of: &Chart, quad: [[f64; 2]; 4], white: (f64, f64)) -> Vec<f64> {
    let h = homography(quad).unwrap();
    let want = of.light(Gamut::Rec2020, white);
    (0..of.lab.len())
        .map(|k| {
            let p = through(&h, [((k % of.cols) as f64 + 0.5) / of.cols as f64, ((k / of.cols) as f64 + 0.5) / of.rows() as f64]);
            let (x, y) = ((p[0] * W as f64) as i64, (p[1] * H as f64) as i64);
            let mut m = [0.0; 3];
            for (dx, dy) in (-2..=2).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
                let c = img.px[((y + dy) * W as i64 + x + dx) as usize];
                (0..3).for_each(|i| m[i] += c[i] as f64 / 25.0)
            }
            de2000(lab(Gamut::Rec2020, D65, m), lab(Gamut::Rec2020, D65, want[k]))
        })
        .collect()
}
const QUADS: [[[f64; 2]; 4]; 4] = [
    // from the side; upside down; far away and turned; on its side
    [[0.22, 0.18], [0.80, 0.27], [0.74, 0.83], [0.27, 0.74]],
    [[0.75, 0.85], [0.20, 0.80], [0.25, 0.22], [0.78, 0.18]],
    [[0.40, 0.30], [0.66, 0.38], [0.60, 0.72], [0.36, 0.62]],
    [[0.66, 0.12], [0.64, 0.90], [0.36, 0.86], [0.37, 0.15]],
];
/// The criterion: a chart that is warped by perspective comes to ΔE 3 at most, every patch of it; found by itself, whichever way up, and where it is said to be.
#[test]
fn a_chart_in_perspective_is_found_and_solved() {
    let of = Chart::named("colorchecker").unwrap();
    for (k, quad) in QUADS.into_iter().enumerate() {
        for stops in [-1.5, 0.0, 1.0] {
            if k > 1 && stops != 0.0 {
                continue;
            }
            let r = Rig::new(&format!("find-{k}-{}", (stops * 10.0) as i32), scene(&of, quad, camera(stops)));
            let before = far(&r.picture("linear-rec2020"), &of, quad, D65);
            let o = r.solve(json!({}));
            let q: Vec<[f64; 2]> = serde_json::from_value(o["quad"].clone()).unwrap();
            assert!(o["found"] == true && q.iter().zip(quad).all(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.02), "{k} {stops}: {q:?}, it is at {quad:?}");
            let e = far(&r.picture("linear-rec2020"), &of, quad, D65);
            let (max, mean) = (e.iter().copied().fold(0.0, f64::max), e.iter().sum::<f64>() / 24.0);
            println!("{k} {stops}: max {max:.2} mean {mean:.2}, before {:.1}; said {}", before.iter().sum::<f64>() / 24.0, o["delta_e"]["max"]);
            assert!(max <= 3.0 && before.iter().sum::<f64>() / 24.0 > 5.0, "{k} {stops}: {e:?}");
            // one node in front, undone as one step; solved again it is the same one
            let g = r.app.project().active().unwrap().clip(r.clip).unwrap().grade.clone().unwrap();
            assert!(g.nodes[0].label == "Color chart" && g.nodes[0].inputs == [0] && g.nodes.len() <= 2);
            r.solve(json!({"quad": quad}));
            assert_eq!(r.app.project().active().unwrap().clip(r.clip).unwrap().grade.as_ref().unwrap().nodes.len(), g.nodes.len());
            assert!(far(&r.picture("linear-rec2020"), &of, quad, D65).iter().all(|e| *e <= 3.0));
        }
    }
}
/// A layer that works on the source is solved too (what is below it is not in its picture); one that goes on from what is below it has the node of that.
#[test]
fn layers_of_the_source_are_solved_too() {
    let of = Chart::named("colorchecker").unwrap();
    let r = Rig::new("layers", scene(&of, QUADS[0], camera(0.0)));
    let clip = format!("clip:{}", r.clip);
    r.ok("grade_node", json!({"op": "layer", "clip": clip}));
    let l = r.ok("grade_node", json!({"op": "layer", "clip": clip}))["node"].clone();
    for source in [false, true] {
        r.ok("grade_node", json!({"op": "set", "clip": clip, "node": l, "values": {"source": source}}));
        for again in [false, true] {
            r.solve(json!({"quad": QUADS[0]}));
            let e = far(&r.picture("linear-rec2020"), &of, QUADS[0], D65);
            assert!(e.iter().all(|e| *e <= 3.0), "source {source}, again {again}: {e:?}");
            let g = r.app.project().active().unwrap().clip(r.clip).unwrap().grade.clone().unwrap();
            let charts = g.nodes.iter().filter(|n| n.label == "Color chart").count();
            assert_eq!(charts, 1 + source as usize, "source {source}, again {again}");
        }
    }
}
/// At the white that is asked for, as the display shows it, and for charts whose patches are given.
#[test]
fn white_display_and_other_charts() {
    let of = Chart::named("colorchecker").unwrap();
    let quad = QUADS[0];
    let r = Rig::new("white", scene(&of, quad, camera(0.0)));
    for (id, xy) in [("d60", (0.32168, 0.33767)), ("d50", (0.3457, 0.3585))] {
        r.solve(json!({"white": id}));
        let e = far(&r.picture("linear-rec2020"), &of, quad, xy);
        assert!(e.iter().all(|x| *x <= 3.0), "{id}: {e:?}");
        let mean = |e: &[f64]| e.iter().sum::<f64>() / 24.0;
        let other = mean(&far(&r.picture("linear-rec2020"), &of, quad, D65));
        println!("{id}: {:.2}, as D65 {other:.2}", mean(&e));
        assert!(other > 1.5 && other > 2.0 * mean(&e), "{id} is another white: {} {other}", mean(&e));
    }
    // the display shows the patches: its codes are those of the chart (grey to 2, colours as near as light can bring them through a rendering)
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    let o = r.solve(json!({"display": "rec709"}));
    let img = r.picture("rec709");
    let h = homography(quad).unwrap();
    let want = of.light(Gamut::Rec709, D65);
    let mut all = vec![];
    for k in 0..24 {
        let p = through(&h, [((k % 6) as f64 + 0.5) / 6.0, ((k / 6) as f64 + 0.5) / 4.0]);
        let c = img.px[(p[1] * H as f64) as usize * W as usize + (p[0] * W as f64) as usize];
        let l = [c[0], c[1], c[2]].map(|v| (v as f64).max(0.0).powf(2.4));
        let w = want[k].map(|v| v.clamp(0.0, 1.0));
        all.push(de2000(lab(Gamut::Rec709, D65, l), lab(Gamut::Rec709, D65, w)));
    }
    println!("on the display: {all:.1?} {}", o["delta_e"]);
    // (a matrix comes no nearer than that through this rendering, which takes purity from yellow, orange and bright colours)
    let mean = all.iter().sum::<f64>() / 24.0;
    assert!(mean < 4.5 && all.iter().all(|x| *x < 10.0), "{mean} {all:?}");
    // and what is told is what the display shows
    let told: Vec<f64> = o["delta_e"]["patches"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert!((o["delta_e"]["mean"].as_f64().unwrap() - mean).abs() < 0.2 && told.iter().zip(&all).all(|(a, b)| (a - b).abs() < 0.6), "{told:?} {all:?}");
    assert!(all.iter().sum::<f64>() < far_codes(&r, &want, &h) * 0.8, "it is nearer than by light");
    // a chart of 8 by 5 that is given
    let lab8: Vec<[f64; 3]> = (0..40).map(|i| [25.0 + 1.7 * i as f64, 45.0 * (i as f64 * 1.3).cos(), 45.0 * (i as f64 * 1.3).sin()]).collect();
    let own = Chart { id: "custom".into(), cols: 8, lab: lab8.clone() };
    let s = Rig::new("custom", scene(&own, quad, camera(0.5)));
    s.solve(json!({"chart": "custom", "patches": lab8, "columns": 8, "quad": quad}));
    let e = far(&s.picture("linear-rec2020"), &own, quad, D65);
    assert!(e.iter().all(|x| *x <= 3.0), "{e:?}");
    // the same chart, made before
    let old = Chart::named("colorchecker_2005").unwrap();
    let t = Rig::new("old", scene(&old, quad, camera(0.0)));
    t.solve(json!({"chart": "colorchecker_2005"}));
    assert!(far(&t.picture("linear-rec2020"), &old, quad, D65).iter().all(|x| *x <= 3.0));
}
/// The same solved by light: how far the display is from the patches then, in sum.
fn far_codes(r: &Rig, want: &[[f64; 3]], h: &[f64; 9]) -> f64 {
    r.solve(json!({}));
    let img = r.picture("rec709");
    (0..24)
        .map(|k| {
            let p = through(h, [((k % 6) as f64 + 0.5) / 6.0, ((k / 6) as f64 + 0.5) / 4.0]);
            let c = img.px[(p[1] * H as f64) as usize * W as usize + (p[0] * W as f64) as usize];
            let l = [c[0], c[1], c[2]].map(|v| (v as f64).max(0.0).powf(2.4));
            de2000(lab(Gamut::Rec709, D65, l), lab(Gamut::Rec709, D65, want[k].map(|v| v.clamp(0.0, 1.0))))
        })
        .sum()
}
/// No chart, the wrong place, the wrong chart: refused with what helps, and nothing is changed.
#[test]
fn what_is_no_chart_is_refused() {
    let of = Chart::named("colorchecker").unwrap();
    let r = Rig::new("none", |x, y| {
        let s = ((x as f64 * 0.02).sin() * (y as f64 * 0.03).cos() * 0.5 + 0.5) * 0.4 + 0.05;
        [s, s * 0.9, s * 0.7 + if (x / 60 + y / 60) % 2 == 0 { 0.2 } else { 0.0 }]
    });
    let clip = format!("clip:{}", r.clip);
    let before = serde_json::to_vec(&*r.app.project()).unwrap();
    let no = |v: Value| {
        let mut a = json!({"op": "chart", "clip": clip});
        for (k, x) in v.as_object().unwrap() {
            a[k] = x.clone()
        }
        r.no(a)
    };
    assert!(no(json!({})).contains("is found"), "{}", no(json!({})));
    assert!(no(json!({"quad": [[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]]})).contains("not this chart") || no(json!({"quad": [[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]]})).contains("say nothing"));
    assert!(no(json!({"quad": [[0.2, 0.2], [0.8, 0.2]]})).contains("four corners"));
    assert!(no(json!({"quad": [[0.5, 0.5], [0.5, 0.5], [0.5, 0.5], [0.5, 0.5]]})).contains("no area"));
    assert!(no(json!({"chart": "spyder"})).contains("custom"));
    assert!(no(json!({"chart": "custom", "patches": [[50, 0, 0], [60, 0, 0]], "columns": 2})).contains("6 to 400"));
    assert!(no(json!({"chart": "custom", "patches": [[50, 0, 0]], "columns": 1})).contains("columns"));
    assert!(no(json!({"chart": "custom"})).contains("columns"));
    assert!(no(json!({"display": "slog3-sgamut3cine"})).contains("of cameras"));
    assert!(no(json!({"at": "30s"})).contains("not in"));
    assert_eq!(serde_json::to_vec(&*r.app.project()).unwrap(), before);
    // a board with the same colours in another order is another chart, also where its corners are given
    let other = Chart { id: "custom".into(), cols: of.cols, lab: (0..24).map(|i| of.lab[(i * 7 + 3) % 24]).collect() };
    let r = Rig::new("other", scene(&other, QUADS[0], camera(0.0)));
    let before = serde_json::to_vec(&*r.app.project()).unwrap();
    let e = r.no(json!({"op": "chart", "clip": format!("clip:{}", r.clip), "quad": QUADS[0]}));
    assert!(e.contains("not this chart"), "{e}");
    assert_eq!(serde_json::to_vec(&*r.app.project()).unwrap(), before);
}
