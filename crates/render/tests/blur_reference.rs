//! The blurs against the integral that each one is, at several strengths, with every treatment of the borders. Light is averaged, not code values; what
//! is transparent weighs nothing.
//!
//! In files (`Quality::High`) the paths are integrated in one go, up to 512 pixels: within one level of eight bits also on detail of one pixel. Previews are quick combs:
//! within a level on a *smooth* picture only (waves, soft edges, soft lights), 20 to 45 levels beside it along lines and arcs on detail of one pixel (beside lamps on
//! black, where a small share of light is many codes), 3.4 for the box.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_render::*;
use serde_json::{Value, json};

const W: usize = 320;
const H: usize = 180;
/// Output px per px@1080.
const K: f64 = H as f64 / 1080.0;
const LEVEL: f64 = 1.0 / 255.0;

fn run(f: &FrameRef, id: &str, v: Value) -> Pic {
    let mut s = Setup::new(W as u32, H as u32);
    s.clip.fx = vec![effect(id, v)];
    let (p, q) = s.build();
    let o = RenderOpts { transparent: true, ..opts(W as u32, H as u32) };
    let f = f.clone();
    render_at(&p, &q, Time::ZERO, &o, &move |_: &Need| Some(f.clone()))
}
/// Waves, soft edges and soft lights, all wide enough that what lies between two pixels is no question; with a ramp of alpha when `clear`. What a
/// blur makes of it is its kernel and nothing else.
fn picture(clear: bool, edge: &str) -> Pic {
    let seamless = edge == "wrap";
    Pic::from_fn(W, H, |_, _, x, y| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let edge = |d: f32| 1.0 / (1.0 + (-d / 2.5).exp());
        let light = |cx: f32, cy: f32, s: f32| (-((fx - cx).powi(2) + (fy - cy).powi(2)) / (2.0 * s * s)).exp();
        let wave = 0.25 + 0.12 * (fx * 0.21 + 1.0).sin() * (fy * 0.17).cos();
        let disc = edge(24.0 - (fx - 80.0).hypot(fy - 60.0));
        let bar = edge((fx - 220.0) * 0.8 + (fy - 90.0) * 0.6) * edge(18.0 - ((fx - 220.0) * 0.8 + (fy - 90.0) * 0.6));
        let lights = light(150.0, 140.0, 5.0) + light(290.0, 30.0, 4.0) + 0.7 * light(40.0, 150.0, 6.0);
        let c = [wave + 0.5 * disc + 0.5 * lights, wave + 0.45 * bar + 0.45 * lights, 0.2 + 0.4 * disc + 0.3 * bar + 0.2 * lights];
        // repeated, it has no seams: the same all around the border
        let inside = if !seamless { 100.0 } else { [fx, W as f32 - fx, fy, H as f32 - fy].into_iter().fold(f32::MAX, f32::min) };
        let c = c.map(|v| mix(0.3, v, smooth(0.0, 22.0, inside)));
        let a = if clear { mix(0.5, 0.5 + 0.5 * ((fx - 160.0) / 60.0).sin(), smooth(0.0, 22.0, inside)) } else { 1.0 };
        [c[0].min(1.0), c[1].min(1.0), c[2].min(1.0), a]
    })
}
/// Hard edges in every direction, a fine comb, lights of one pixel on black, a photograph; a ramp of alpha when `clear`.
fn hard(clear: bool) -> Pic {
    let photo = scene(Scene::Portrait, W, H);
    Pic::from_fn(W, H, |_, _, x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let c = match (x * 4 / W as i32, y * 2 / H as i32) {
            (0, 0) => [((fx * 0.8 + fy * 0.6) / 9.0).floor().rem_euclid(2.0) * 0.9 + 0.05; 3],
            (1, 0) => [(x % 2) as f32 * 0.8 + 0.1, 0.5, (y % 3 == 0) as i32 as f32],
            (2, 0) if (x % 17 == 5) && (y % 13 == 4) => [1.0, 0.9, 0.6],
            (2, 0) => [0.02; 3],
            (3, 0) => [((fx - 280.0).hypot(fy - 45.0) < 22.0) as i32 as f32, 0.3, 0.8],
            _ => {
                let p = photo.at(x as usize, y as usize);
                [p[0], p[1], p[2]]
            }
        };
        let a = if clear { (((fx - 150.0) / 60.0).clamp(0.0, 1.0) * 255.0).round() / 255.0 } else { 1.0 };
        [c[0], c[1], c[2], a]
    })
}
/// Light of the picture, weighted by its alpha.
struct Light(Vec<[f64; 4]>);
impl Light {
    fn of(p: &Pic) -> Light {
        Light(
            p.px.iter()
                .map(|c| {
                    let a = c[3] as f64;
                    [0, 1, 2].map(|k| (c[k] as f64).powf(2.4) * a).into_iter().chain([a]).collect::<Vec<_>>().try_into().unwrap()
                })
                .collect(),
        )
    }
    fn texel(&self, x: i64, y: i64, edge: &str) -> &[f64; 4] {
        let map = |p: i64, e: i64| match edge {
            "mirror" => {
                let m = p.rem_euclid(2 * e);
                if m < e { m } else { 2 * e - 1 - m }
            }
            "wrap" => p.rem_euclid(e),
            _ => p.clamp(0, e - 1),
        };
        &self.0[(map(y, H as i64) * W as i64 + map(x, W as i64)) as usize]
    }
    /// Between four texels, at a place in pixels.
    fn at(&self, x: f64, y: f64, edge: &str) -> [f64; 4] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (bx, by) = (x.floor(), y.floor());
        let (u, v) = (x - bx, y - by);
        let (bx, by) = (bx as i64, by as i64);
        let t = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| self.texel(bx + i, by + j, edge));
        std::array::from_fn(|k| (t[0][k] * (1.0 - u) + t[1][k] * u) * (1.0 - v) + (t[2][k] * (1.0 - u) + t[3][k] * u) * v)
    }
    /// The mean along a path, -0.5..0.5.
    fn mean(&self, n: usize, edge: &str, path: impl Fn(f64) -> (f64, f64)) -> [f64; 4] {
        let mut s = [0.0; 4];
        for i in 0..n {
            let (x, y) = path((i as f64 + 0.5) / n as f64 - 0.5);
            let c = self.at(x, y, edge);
            (0..4).for_each(|k| s[k] += c[k] / n as f64);
        }
        s
    }
}
impl Light {
    /// The mean along a path, -0.5..0.5, without samples: chords (their ends on the path), cut where they go from four pixels over to other four; in between it is a
    /// quadratic, which Simpson's rule has exactly.
    fn whole(&self, chords: usize, edge: &str, path: impl Fn(f64) -> (f64, f64)) -> [f64; 4] {
        let mut s = [0.0; 4];
        let mut a = path(-0.5);
        for i in 0..chords {
            let b = path((i + 1) as f64 / chords as f64 - 0.5);
            let mut cuts = vec![0.0, 1.0];
            for (p, q) in [(a.0, b.0), (a.1, b.1)] {
                let (lo, hi) = (p.min(q), p.max(q));
                let mut k = (lo - 0.5).ceil();
                while k + 0.5 < hi {
                    if k + 0.5 > lo {
                        cuts.push((k + 0.5 - p) / (q - p))
                    }
                    k += 1.0
                }
            }
            cuts.sort_by(f64::total_cmp);
            for w in cuts.windows(2).filter(|w| w[1] > w[0]) {
                // (the places of the ends are taken a little inside: they belong to these four pixels)
                let at = |t: f64| self.at(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, edge);
                let (p, m, q) = (at(w[0] + (w[1] - w[0]) * 1e-9), at(0.5 * (w[0] + w[1])), at(w[1] - (w[1] - w[0]) * 1e-9));
                (0..4).for_each(|k| s[k] += (p[k] + 4.0 * m[k] + q[k]) / 6.0 * (w[1] - w[0]) / chords as f64);
            }
            a = b
        }
        s
    }
}
/// Largest difference of the colours that are shown (over black), levels of eight bits, and where.
fn worst(got: &Pic, want: impl Fn(usize, usize) -> [f64; 4] + Sync) -> (f64, usize, usize) {
    let rows: Vec<(f64, usize, usize)> = std::thread::scope(|s| {
        let want = &want;
        let hs: Vec<_> = (0..8)
            .map(|b| {
                s.spawn(move || {
                    let mut w = (0.0, 0, 0);
                    for y in (b..H).step_by(8) {
                        for x in 0..W {
                            let (g, l) = (got.at(x, y), want(x, y));
                            for k in 0..4 {
                                // premultiplied code values: light of the colour alone, encoded, times alpha
                                let v = match (k, l[3] > 1e-6) {
                                    (3, _) => l[3],
                                    (_, true) => (l[k] / l[3]).max(0.0).powf(1.0 / 2.4) * l[3],
                                    _ => 0.0,
                                };
                                let d = (g[k] as f64 - v).abs() / LEVEL;
                                if d > w.0 {
                                    w = (d, x, y)
                                }
                            }
                        }
                    }
                    w
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    rows.into_iter().fold((0.0, 0, 0), |a, b| if b.0 > a.0 { b } else { a })
}
const EDGES: [&str; 3] = ["clamp", "mirror", "wrap"];
/// Runs every case; says all that are too far off.
fn check(cases: Vec<(String, (f64, usize, usize))>) {
    let most = cases.iter().map(|c| c.1.0).fold(0.0, f64::max);
    println!("{} cases, at most {most:.2} levels", cases.len());
    let bad: Vec<String> =
        cases.iter().filter(|c| c.1.0 > 1.0).map(|c| format!("{}: {:.2} levels at {},{}", c.0, c.1.0, c.1.1, c.1.2)).collect();
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), cases.len(), bad.join("\n"));
}

#[test]
fn directional_blur_is_the_mean_along_a_line() {
    let mut cases = vec![];
    for clear in [false, true] {
        let made = EDGES.map(|e| picture(clear, e)).map(|p| (frame_rgba(&p), Light::of(&p)));
        for (i, (len, angle)) in [(12.0, 0.0), (40.0, 90.0), (90.0, 30.0), (300.0, -50.0), (900.0, 10.0)].into_iter().enumerate() {
            let (edge, (f, l)) = (EDGES[i % 3], &made[i % 3]);
            let got = run(f, "directional_blur", json!({"length": len, "angle": angle, "edge": edge}));
            let (c, s) = (f64::to_radians(angle).cos(), f64::to_radians(angle).sin());
            let px = len * K;
            let n = (px * 32.0) as usize + 64;
            let w = worst(&got, |x, y| l.mean(n, edge, |t| (x as f64 + 0.5 + c * px * t, y as f64 + 0.5 + s * px * t)));
            cases.push((format!("length {len}, {angle}°, {edge}, clear {clear}"), w));
        }
    }
    check(cases);
}
#[test]
fn radial_blur_is_the_mean_along_an_arc() {
    let mut cases = vec![];
    for clear in [false, true] {
        let made = EDGES.map(|e| picture(clear, e)).map(|p| (frame_rgba(&p), Light::of(&p)));
        for (i, (arc, q)) in [(2.0, [0.5, 0.5]), (10.0, [0.3, 0.6]), (35.0, [0.5, 0.5]), (120.0, [0.9, 0.1])].into_iter().enumerate() {
            let (edge, (f, l)) = (EDGES[i % 3], &made[i % 3]);
            let got = run(f, "radial_blur", json!({"amount": arc, "center": q, "edge": edge}));
            let (cx, cy) = (q[0] * W as f64, q[1] * H as f64);
            let a = f64::to_radians(arc);
            let w = worst(&got, |x, y| {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                let n = (a * dx.hypot(dy) * 32.0) as usize + 64;
                l.mean(n, edge, |t| {
                    let (c, s) = ((a * t).cos(), (a * t).sin());
                    (cx + dx * c - dy * s, cy + dx * s + dy * c)
                })
            });
            cases.push((format!("arc {arc}°, {edge}, clear {clear}"), w));
        }
    }
    check(cases);
}
#[test]
fn zoom_blur_is_the_mean_along_a_ray() {
    let mut cases = vec![];
    for clear in [false, true] {
        let made = EDGES.map(|e| picture(clear, e)).map(|p| (frame_rgba(&p), Light::of(&p)));
        for (i, (amount, q)) in [(4.0, [0.5, 0.5]), (20.0, [0.3, 0.6]), (60.0, [0.5, 0.5]), (100.0, [0.9, 0.1])].into_iter().enumerate() {
            let (edge, (f, l)) = (EDGES[i % 3], &made[i % 3]);
            let got = run(f, "zoom_blur", json!({"amount": amount, "center": q, "edge": edge}));
            let (cx, cy) = (q[0] * W as f64, q[1] * H as f64);
            let range = amount / 100.0 * 0.6;
            let w = worst(&got, |x, y| {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                let n = (range * dx.hypot(dy) * 32.0) as usize + 64;
                l.mean(n, edge, |t| {
                    let k = (range * t).exp();
                    (cx + dx * k, cy + dy * k)
                })
            });
            cases.push((format!("amount {amount} %, {edge}, clear {clear}"), w));
        }
    }
    check(cases);
}

#[test]
fn box_blur_is_the_mean_over_a_rectangle() {
    let mut cases = vec![];
    for clear in [false, true] {
        let made = EDGES.map(|e| picture(clear, e)).map(|p| (frame_rgba(&p), Light::of(&p)));
        for (i, (radius, across, down, passes)) in
            [(6.0, 100.0, 100.0, 1), (60.0, 100.0, 40.0, 1), (45.0, 0.0, 100.0, 1), (200.0, 100.0, 100.0, 1), (20.0, 60.0, 100.0, 3)]
                .into_iter()
                .enumerate()
        {
            let (edge, (f, l)) = (EDGES[i % 3], &made[i % 3]);
            let got = run(f, "box_blur", json!({"radius": radius, "horizontal": across, "vertical": down, "passes": passes, "edge": edge}));
            // one axis after the other, each a mean of light
            let mut cur = Light(l.0.clone());
            for _ in 0..passes {
                for (k, share) in [across, down].into_iter().enumerate() {
                    let px = radius * K * 2.0 * share / 100.0;
                    let n = (px * 12.0) as usize + 9;
                    let next = (0..W * H)
                        .map(|i| {
                            let (x, y) = ((i % W) as f64 + 0.5, (i / W) as f64 + 0.5);
                            if px < 0.2 {
                                *cur.texel(x as i64, y as i64, edge)
                            } else {
                                cur.mean(n, edge, |t| if k == 0 { (x + px * t, y) } else { (x, y + px * t) })
                            }
                        })
                        .collect();
                    cur = Light(next);
                }
            }
            cases.push((
                format!("radius {radius}, {across} and {down} %, {passes} times, {edge}, clear {clear}"),
                worst(&got, |x, y| cur.0[y * W + x]),
            ));
        }
    }
    check(cases);
}
/// Strength along x and y: of arcs they make ellipses, and lines at 0; of rays each has its own length.
#[test]
fn strength_has_an_axis() {
    let mut cases = vec![];
    for (i, (across, down)) in [(100.0, 30.0), (0.0, 100.0), (100.0, 0.0), (55.0, 80.0)].into_iter().enumerate() {
        let edge = EDGES[i % 3];
        let pic = picture(i % 2 == 1, edge);
        let (f, l) = (frame_rgba(&pic), Light::of(&pic));
        let (sx, sy) = (across / 100.0, down / 100.0);
        let (cx, cy) = (0.4 * W as f64, 0.55 * H as f64);
        let got = run(&f, "zoom_blur", json!({"amount": 40, "horizontal": across, "vertical": down, "center": [0.4, 0.55], "edge": edge}));
        let w = worst(&got, |x, y| {
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            l.mean((0.24 * dx.hypot(dy) * 32.0) as usize + 64, edge, |t| (cx + dx * (0.24 * t * sx).exp(), cy + dy * (0.24 * t * sy).exp()))
        });
        cases.push((format!("rays, {across} and {down} %, {edge}"), w));
        let got =
            run(&f, "radial_blur", json!({"amount": 25, "horizontal": across, "vertical": down, "center": [0.4, 0.55], "edge": edge}));
        let (a, m) = (f64::to_radians(25.0), (sx * sy).sqrt());
        let w = worst(&got, |x, y| {
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            // the flow (dx, dy) -> (-sx dy, sy dx) for a time
            l.mean((a * dx.hypot(dy) * 32.0) as usize + 64, edge, |t| {
                let (c, s) = ((m * a * t).cos(), if m > 1e-9 { (m * a * t).sin() / m } else { a * t });
                (cx + dx * c - sx * dy * s, cy + sy * dx * s + dy * c)
            })
        });
        cases.push((format!("arcs, {across} and {down} %, {edge}"), w));
        // a Gaussian is one along each axis: its spread of a soft light
        let got = run(&f, "gaussian_blur", json!({"radius": 60, "horizontal": across, "vertical": down, "edge": edge}));
        let one = run(&f, "gaussian_blur", json!({"radius": 60.0 * sx, "axis": "horizontal", "edge": edge}));
        let both = {
            let mut s = Setup::new(W as u32, H as u32);
            s.clip.fx = vec![
                effect("gaussian_blur", json!({"radius": 60.0 * sx, "axis": "horizontal", "edge": edge})),
                effect("gaussian_blur", json!({"radius": 60.0 * sy, "axis": "vertical", "edge": edge})),
            ];
            let (p, q) = s.build();
            let f = f.clone();
            render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone()))
        };
        let d = got.px.iter().zip(&both.px).flat_map(|(a, b)| (0..4).map(move |k| (a[k] - b[k]).abs() as f64 / LEVEL)).fold(0.0, f64::max);
        cases.push((format!("gaussian, {across} and {down} %, {edge}"), (d, 0, 0)));
        assert!(sy == 0.0 || psnr(&got, &one) < 60.0 || sx == 0.0);
    }
    check(cases);
}
/// A light of one pixel: its streak has all of its light, and no beads.
#[test]
fn small_lights_keep_their_light_and_make_no_beads() {
    let pic = Pic::from_fn(W, H, |_, _, x, y| if (x, y) == (160, 90) { [1.0, 1.0, 1.0, 1.0] } else { [0.0, 0.0, 0.0, 1.0] });
    let f = frame_rgba(&pic);
    for (id, v) in [
        ("directional_blur", json!({"length": 180, "angle": 0})),
        ("directional_blur", json!({"length": 180, "angle": 33})),
        ("directional_blur", json!({"length": 600, "angle": 0})),
        ("radial_blur", json!({"amount": 40, "center": [0.2, 0.5]})),
        ("box_blur", json!({"radius": 60})),
        ("zoom_blur", json!({"amount": 60, "center": [0.1, 0.5]})),
    ] {
        let p = run(&f, id, v.clone());
        let l = |c: &V4| (c[1].max(0.0) as f64).powf(2.4);
        let sum: f64 = p.px.iter().map(l).sum();
        // rays make things larger and smaller: a pixel is more or less of one there
        let free = if id == "zoom_blur" { 0.12 } else { 0.02 };
        assert!((sum - 1.0).abs() < free, "{id} {v}: {sum} of its light");
        if id == "directional_blur" && v["angle"] == 0 {
            let row: Vec<f64> = (0..W).map(|x| l(&p.at(x, 90))).collect();
            let top = row.iter().copied().fold(0.0, f64::max);
            let inside: Vec<f64> = row.iter().copied().filter(|v| *v > top * 0.5).collect();
            let low = inside[1..inside.len() - 1].iter().copied().fold(f64::MAX, f64::min);
            println!("{v}: the streak is even to {:.1} %", (1.0 - low / top) * 100.0);
            assert!(low / top > 0.9, "{id} {v}: beads of {low} in {top}");
        }
    }
}

/// fx-blur-basic, criterion: within one level of the reference also where every pixel differs from its neighbours, in files: lines, arcs, rays and boxes, with every
/// treatment of the borders, opaque and with a ramp of alpha. What lies between four pixels is between their lights.
#[test]
fn detail_of_one_pixel_is_exact_in_files() {
    let mut cases = vec![];
    for clear in [false, true] {
        let pic = hard(clear);
        let (f, l) = (frame_rgba(&pic), Light::of(&pic));
        for (len, deg) in [(12.0, 0.0), (40.0, 90.0), (90.0, 0.0), (90.0, 30.0), (300.0, -50.0), (900.0, 10.0), (900.0, 0.0), (2000.0, 25.0)] {
            for edge in EDGES {
                let got = run(&f, "directional_blur", json!({"length": len, "angle": deg, "edge": edge}));
                let px = len * K;
                let (s, c) = f64::to_radians(deg).sin_cos();
                let w = worst(&got, |x, y| l.whole(1, edge, |t| (x as f64 + 0.5 + c * px * t, y as f64 + 0.5 + s * px * t)));
                cases.push((format!("line {len} at {deg}, {edge}, clear {clear}"), w));
            }
        }
        for (arc, edge) in [(2.0, "clamp"), (10.0, "mirror"), (35.0, "wrap"), (90.0, "clamp")] {
            let got = run(&f, "radial_blur", json!({"amount": arc, "center": [0.4, 0.55], "edge": edge}));
            let (cx, cy, a) = (0.4 * W as f64, 0.55 * H as f64, f64::to_radians(arc));
            let w = worst(&got, |x, y| {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                l.whole((a * dx.hypot(dy) * 16.0) as usize + 16, edge, |t| {
                    let (s, c) = (a * t).sin_cos();
                    (cx + dx * c - dy * s, cy + dx * s + dy * c)
                })
            });
            cases.push((format!("arc {arc}, {edge}, clear {clear}"), w));
        }
        for (amount, edge) in [(10.0, "clamp"), (60.0, "mirror"), (100.0, "wrap")] {
            let got = run(&f, "zoom_blur", json!({"amount": amount, "center": [0.3, 0.6], "edge": edge}));
            let (cx, cy, ln) = (0.3 * W as f64, 0.6 * H as f64, amount / 100.0 * 0.6);
            let w = worst(&got, |x, y| {
                let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                l.whole((ln * dx.hypot(dy) * 16.0) as usize + 16, edge, |t| (cx + dx * (ln * t).exp(), cy + dy * (ln * t).exp()))
            });
            cases.push((format!("rays {amount}, {edge}, clear {clear}"), w));
        }
        for radius in [6.0, 30.0, 200.0] {
            let got = run(&f, "box_blur", json!({"radius": radius, "passes": 1, "edge": "clamp"}));
            let px = radius * K * 2.0;
            let mut cur = Light(l.0.clone());
            for k in 0..2 {
                cur = Light(
                    (0..W * H)
                        .map(|i| {
                            let (x, y) = ((i % W) as f64 + 0.5, (i / W) as f64 + 0.5);
                            cur.whole(1, "clamp", |t| if k == 0 { (x + px * t, y) } else { (x, y + px * t) })
                        })
                        .collect(),
                );
            }
            cases.push((format!("box {radius}, clear {clear}"), worst(&got, |x, y| cur.0[y * W + x])));
        }
    }
    for c in &cases {
        println!("DETAIL {:44} {:6.2} levels at {},{}", c.0, c.1.0, c.1.1, c.1.2);
    }
    check(cases);
}
/// Previews stay quick combs: within a level on smooth pictures, not on detail of one pixel.
#[test]
fn previews_are_within_a_level_on_smooth_pictures() {
    let mut cases = vec![];
    let edge = "clamp";
    let pic = picture(false, edge);
    let (f, l) = (frame_rgba(&pic), Light::of(&pic));
    let preview = |id: &str, v: Value| {
        let mut s = Setup::new(W as u32, H as u32);
        s.clip.fx = vec![effect(id, v)];
        let (p, q) = s.build();
        let f = f.clone();
        render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, quality: Quality::Normal, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone()))
    };
    for (len, deg) in [(90.0, 30.0), (300.0, -50.0), (900.0, 10.0)] {
        let (px, (s, c)) = (len * K, f64::to_radians(deg).sin_cos());
        let got = preview("directional_blur", json!({"length": len, "angle": deg, "edge": edge}));
        cases.push((format!("line {len} at {deg}"), worst(&got, |x, y| l.whole(1, edge, |t| (x as f64 + 0.5 + c * px * t, y as f64 + 0.5 + s * px * t)))));
    }
    for arc in [10.0, 35.0] {
        let got = preview("radial_blur", json!({"amount": arc, "center": [0.4, 0.55], "edge": edge}));
        let (cx, cy, a) = (0.4 * W as f64, 0.55 * H as f64, f64::to_radians(arc));
        let w = worst(&got, |x, y| {
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            l.whole((a * dx.hypot(dy) * 4.0) as usize + 16, edge, |t| {
                let (s, c) = (a * t).sin_cos();
                (cx + dx * c - dy * s, cy + dx * s + dy * c)
            })
        });
        cases.push((format!("arc {arc}"), w));
    }
    check(cases);
    let hard = hard(false);
    let (file, l) = (frame_rgba(&hard), Light::of(&hard));
    let mut s = Setup::new(W as u32, H as u32);
    s.clip.fx = vec![effect("directional_blur", json!({"length": 300, "angle": -50, "edge": edge}))];
    let (p, q) = s.build();
    let got = render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, quality: Quality::Normal, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(file.clone()));
    let (px, (s, c)) = (300.0 * K, f64::to_radians(-50.0).sin_cos());
    let w = worst(&got, |x, y| l.whole(1, edge, |t| (x as f64 + 0.5 + c * px * t, y as f64 + 0.5 + s * px * t)));
    assert!(w.0 > 3.0, "the preview is the exact one by now ({:.2} levels): say so above and in limits.md", w.0);
}
/// What it costs in files of 4K.
#[test]
#[ignore = "measurement"]
fn cost_of_whole_paths() {
    let (w, h) = (3840u32, 2160u32);
    let f = frame_rgba(&scene(Scene::Portrait, w as usize, h as usize));
    for (id, v) in [
        ("directional_blur", json!({"length": 40, "angle": 30})),
        ("directional_blur", json!({"length": 255, "angle": 30})),
        ("directional_blur", json!({"length": 400, "angle": 30})),
        ("radial_blur", json!({"amount": 10})),
        ("zoom_blur", json!({"amount": 20})),
        ("box_blur", json!({"radius": 30, "passes": 3})),
    ] {
        for q in [Quality::Normal, Quality::High] {
            let mut s = Setup::new(w, h);
            s.clip.fx = vec![effect(id, v.clone())];
            let (p, sq) = s.build();
            let plan = Plan::build(&p, &sq, Time::ZERO, &RenderOpts { quality: q, ..opts(w, h) });
            let f = f.clone();
            println!("COST {id} {v} {q:?}: {:.1} ms", gpu_ms(&plan, &move |_: &Need| Some(f.clone()), 5));
        }
    }
}
/// What a Gaussian is off its kernel (standard deviation half of the radius, on the code values of the timeline, weighted by alpha), along both axes or one, on smooth
/// pictures and on detail of one pixel, opaque and with a ramp of alpha, in files and in previews: name, treatment of the borders, everywhere, farther from them than
/// the kernel reaches.
fn gaussians() -> Vec<(String, &'static str, (f64, usize, usize), (f64, usize, usize))> {
    let mut cases = vec![];
    for (what, clear) in [("smooth", false), ("smooth", true), ("hard", false), ("hard", true)] {
        for (i, edge) in EDGES.into_iter().enumerate() {
            // (the smooth picture is seamless where it is repeated)
            let pic = if what == "smooth" { picture(clear, edge) } else { hard(clear) };
            let f = frame_rgba(&pic);
            let codes = Light(pic.px.iter().map(|c| { let a = c[3] as f64; [c[0] as f64 * a, c[1] as f64 * a, c[2] as f64 * a, a] }).collect());
            // (from 200 px on the levels are of half a texel more than whole ones: 180 lines are 22.5 of them)
            for (radius, axis) in [(12.0, "both"), (30.0, "horizontal"), (30.0, "vertical"), (60.0, "both"), (90.0, "both"), (120.0, "both"), (200.0, "vertical"), (260.0, "both")] {
                let preview = (i + (radius as usize / 30)) % 2 == 1;
                let got = {
                    let mut s = Setup::new(W as u32, H as u32);
                    s.clip.fx = vec![effect("gaussian_blur", json!({"radius": radius, "axis": axis, "edge": edge}))];
                    let (p, q) = s.build();
                    let o = RenderOpts { transparent: true, quality: if preview { Quality::Normal } else { Quality::High }, ..opts(W as u32, H as u32) };
                    let f = f.clone();
                    render_at(&p, &q, Time::ZERO, &o, &move |_: &Need| Some(f.clone()))
                };
                let sigma = radius * K * 0.5;
                let n = (6.0 * sigma).ceil() as i64 + 1;
                let w: Vec<f64> = (-n..=n).map(|d| (-(d * d) as f64 / (2.0 * sigma * sigma)).exp()).collect();
                let sum: f64 = w.iter().sum();
                let mut cur = Light(codes.0.clone());
                for (k, on) in [(0, axis != "vertical"), (1, axis != "horizontal")] {
                    if !on {
                        continue;
                    }
                    let next = (0..W * H)
                        .map(|i| {
                            let (x, y) = ((i % W) as i64, (i / W) as i64);
                            let mut s = [0.0; 4];
                            for (j, w) in w.iter().enumerate() {
                                let d = j as i64 - n;
                                let c = if k == 0 { cur.texel(x + d, y, edge) } else { cur.texel(x, y + d, edge) };
                                (0..4).for_each(|m| s[m] += c[m] * w / sum);
                            }
                            s
                        })
                        .collect();
                    cur = Light(next);
                }
                let (mut worst, mut inner) = ((0.0, 0, 0), (0.0, 0, 0));
                let reach = (5.0 * sigma).ceil() as usize + 1;
                for (i, (g, w)) in got.px.iter().zip(&cur.0).enumerate() {
                    let (x, y) = (i % W, i / W);
                    let inside = x.min(W - 1 - x) >= reach && y.min(H - 1 - y) >= reach;
                    for m in 0..4 {
                        let d = (g[m] as f64 - w[m]).abs() / LEVEL;
                        if d > worst.0 {
                            worst = (d, x, y)
                        }
                        if inside && d > inner.0 {
                            inner = (d, x, y)
                        }
                    }
                }
                cases.push((format!("{what}, {radius} {axis}, {edge}, clear {clear}, preview {preview}"), edge, worst, inner));
            }
        }
    }
    cases
}
/// fx-blur-basic: the Gaussian is its kernel within a level, also on detail of one pixel: farther from the borders than it reaches whatever they are, and up to them
/// where they are mirrored.
#[test]
fn a_gaussian_is_its_kernel() {
    let cases = gaussians();
    check(cases.iter().map(|c| (c.0.clone(), if c.1 == "mirror" { c.2 } else { c.3 })).collect());
}
/// fx-blur-basic, "edge modes": up to borders that are repeated (clamp) or wrapped round as well.
#[test]
fn a_gaussian_is_its_kernel_at_every_border() {
    let cases = gaussians();
    for c in &cases {
        println!("GAUSS {:60} {:6.2} levels at {},{}; inside {:.2}", c.0, c.2.0, c.2.1, c.2.2, c.3.0);
    }
    check(cases.into_iter().map(|c| (c.0, c.2)).collect());
}
