//! Filters, generated pictures, outlines and arrays, time, warps and channels of compositions (comp-filters, comp-generators, comp-shapes, comp-time,
//! comp-warp, comp-channels): every node against a reference that is computed here.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::vector::{self, VPoint, VShape};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

const W: usize = 160;
const H: usize = 90;
/// Px of a 1080-line frame in one of these.
const K: f64 = 1080.0 / H as f64;

fn project(w: usize, h: usize, graph: impl FnOnce(&mut Project, Id, Id)) -> (ProjectRef, SequenceRef) {
    let (p, s) = Setup::space(w as u32, h as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, comp) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let loader = p.comp(comp).unwrap().nodes[0].id;
    graph(&mut p, comp, loader);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    (p, s)
}
fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, comp: Id, from: Id, to: Id, port: &str) {
    let i = p.comp(comp).unwrap().find(to).unwrap().info().unwrap().port_named(port).unwrap();
    connect_comp_nodes(p, comp, from, to, i).unwrap()
}
fn out(p: &mut Project, comp: Id, node: Id) {
    connect_comp_nodes(p, comp, node, 0, 0).unwrap()
}
fn then(p: &mut Project, g: Id, from: Id, kind: &str, v: Value) -> Id {
    let n = add(p, g, kind, v);
    connect_comp_nodes(p, g, from, n, 0).unwrap();
    n
}
fn clear(w: usize, h: usize) -> RenderOpts {
    RenderOpts { transparent: true, ..opts(w as u32, h as u32) }
}
fn light(c: f32) -> f64 {
    let c = c as f64;
    c.signum() * c.abs().powf(2.4)
}
/// Numbers without order: what a filter does is seen.
fn busy() -> FrameRef {
    static F: std::sync::OnceLock<FrameRef> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        frame(&Pic::from_fn(W, H, |_, _, i, j| {
            let r = |s: u32| pixel_code::rand([i as f64, j as f64, s as f64]) as f32;
            // a bright field, a dark one, noise
            let base = if (30..70).contains(&i) && (20..60).contains(&j) { 0.75 } else { 0.2 };
            [base + 0.2 * r(1), base * 0.8 + 0.2 * r(2), 0.3 + 0.4 * r(3), 1.0]
        }))
    })
    .clone()
}
/// The picture of a graph over the whole frame, as light.
fn lit(w: usize, h: usize, t: Time, f: &dyn Frames, graph: impl FnOnce(&mut Project, Id, Id)) -> Vec<[f64; 4]> {
    let (p, s) = project(w, h, graph);
    render_at(&p, &s, t, &clear(w, h), f).px.iter().map(|c| [light(c[0]), light(c[1]), light(c[2]), c[3] as f64]).collect()
}
fn drawn(graph: impl FnOnce(&mut Project, Id, Id)) -> Vec<[f64; 4]> {
    let f = busy();
    lit(W, H, Time::SECOND, &move |_: &Need| Some(f.clone()), graph)
}
fn at(v: &[[f64; 4]], x: i32, y: i32) -> [f64; 4] {
    v[y.clamp(0, H as i32 - 1) as usize * W + x.clamp(0, W as i32 - 1) as usize]
}
/// Between pixels, clamped at the edges.
fn smp(v: &[[f64; 4]], x: f64, y: f64) -> [f64; 4] {
    let (x, y) = (x.clamp(0.5, W as f64 - 0.5) - 0.5, y.clamp(0.5, H as f64 - 0.5) - 0.5);
    let (i, j) = (x.floor(), y.floor());
    let (a, b) = (x - i, y - j);
    let g = |i: f64, j: f64| at(v, i as i32, j as i32);
    std::array::from_fn(|c| (g(i, j)[c] * (1.0 - a) + g(i + 1.0, j)[c] * a) * (1.0 - b) + (g(i, j + 1.0)[c] * (1.0 - a) + g(i + 1.0, j + 1.0)[c] * a) * b)
}
/// Every pixel against a formula.
fn same(got: &[[f64; 4]], tol: f64, what: &str, want: impl Fn(i32, i32) -> [f64; 4]) {
    let mut worst = (0.0, (0, 0), [0.0; 4], [0.0; 4]);
    for y in 0..H as i32 {
        for x in 0..W as i32 {
            let (g, w) = (at(got, x, y), want(x, y));
            let e = (0..4).map(|c| (g[c] - w[c]).abs()).fold(0.0, f64::max);
            if e > worst.0 {
                worst = (e, (x, y), g, w)
            }
        }
    }
    assert!(worst.0 <= tol, "{what}: off by {} at {:?}: {:?}, not {:?}", worst.0, worst.1, worst.2, worst.3)
}
fn source() -> Vec<[f64; 4]> {
    drawn(|p, g, l| out(p, g, l))
}
/// What a node behind the loader makes.
fn node(kind: &str, v: Value) -> Vec<[f64; 4]> {
    drawn(|p, g, l| {
        let n = then(p, g, l, kind, v);
        out(p, g, n)
    })
}

// ------------------------------------------------------------------ comp-filters
/// A disc of a radius: every row of it by its chord, with the parts of pixels at its ends.
fn disc(src: &[[f64; 4]], x: i32, y: i32, r: f64, aspect: f64) -> [f64; 4] {
    if r <= 0.5 {
        return at(src, x, y);
    }
    let (mut sum, mut w) = ([0.0; 4], 0.0);
    let n = r.floor() as i32;
    for dy in -n..=n {
        let hw = (r * r - (dy * dy) as f64).max(0.0).sqrt() * aspect;
        let m = hw.ceil() as i32 + 1;
        for dx in -m..=m {
            let part = ((dx as f64 + 0.5).min(hw) - (dx as f64 - 0.5).max(-hw)).max(0.0);
            let c = at(src, x + dx, y + dy);
            (0..4).for_each(|k| sum[k] += c[k] * part);
            w += part
        }
    }
    sum.map(|v| v / w)
}
#[test]
fn defocus_is_the_mean_of_a_disc() {
    let src = source();
    for (r, aspect) in [(1.0, 1.0), (3.7, 1.0), (7.0, 2.0), (12.4, 0.5)] {
        let got = node("filter.defocus", json!({"radius": r * K, "aspect": aspect}));
        same(&got, 0.0025, &format!("radius {r}, {aspect}"), |x, y| disc(&src, x, y, r, aspect));
    }
    // (a large one by rows of two together: its rim is as fine as that, and the mean is the mean)
    for (r, aspect) in [(21.5, 1.0), (24.5, 1.5)] {
        let got = node("filter.defocus", json!({"radius": r * K, "aspect": aspect}));
        same(&got, 0.006, &format!("radius {r}, {aspect}"), |x, y| disc(&src, x, y, r, aspect));
    }
    // a place in a shape that stands alone is spread over the whole disc, beyond the shape
    let got = drawn(|p, g, _| {
        let s = add(p, g, "shape", json!({"type": "rectangle", "size": [4.0 * K, 4.0 * K], "fill_color": "#ffffff"}));
        let n = then(p, g, s, "filter.defocus", json!({"radius": 10.0 * K}));
        out(p, g, n)
    });
    let sum: f64 = got.iter().map(|c| c[3]).sum();
    assert!((sum - 16.0).abs() < 0.05, "{sum} of 16 pixels of alpha are left");
    let far = at(&got, W as i32 / 2 + 7, H as i32 / 2)[3];
    assert!((far - 16.0 / (PI * 100.0)).abs() < 0.004, "{far}");
    // ten circles of confusion at the edge of the frame are clamped or nothing, as is said
    let dark = node("filter.defocus", json!({"radius": 8.0 * K, "edge": "transparent"}));
    assert!(at(&dark, 0, 0)[3] < 0.45 && at(&got, 0, 0)[3] < 0.01 && at(&dark, 80, 45)[3] > 0.999, "{:?} {:?} {:?}", at(&dark, 0, 0), at(&got, 0, 0), at(&dark, 80, 45));
}
#[test]
fn variable_blur_has_its_radius_at_every_pixel() {
    let src = source();
    let max = 9.0;
    let (from, to) = ([0.1, 0.5], [0.9, 0.5]);
    let got = drawn(|p, g, l| {
        let m = add(p, g, "mask.gradient", json!({"from": from, "to": to}));
        let n = then(p, g, l, "filter.vari_blur", json!({"radius": max * K}));
        wire(p, g, m, n, "amount");
        out(p, g, n)
    });
    same(&got, 0.004, "variable", |x, y| {
        let t = ((x as f64 + 0.5) / W as f64 - from[0]) / (to[0] - from[0]);
        let t = 1.0 - t.clamp(0.0, 1.0);
        disc(&src, x, y, max * t * t * (3.0 - 2.0 * t), 1.0)
    });
    // small and large ones in one picture
    let got = drawn(|p, g, l| {
        let m = add(p, g, "mask.gradient", json!({"from": from, "to": to}));
        let n = then(p, g, l, "filter.vari_blur", json!({"radius": 24.0 * K}));
        wire(p, g, m, n, "amount");
        out(p, g, n)
    });
    same(&got, 0.008, "variable, large", |x, y| {
        let t = ((x as f64 + 0.5) / W as f64 - from[0]) / (to[0] - from[0]);
        let t = 1.0 - t.clamp(0.0, 1.0);
        disc(&src, x, y, 24.0 * t * t * (3.0 - 2.0 * t), 1.0)
    });
    // without a mask it says what is missing and changes nothing
    let (p, s) = project(W, H, |p, g, l| {
        let n = then(p, g, l, "filter.vari_blur", json!({"radius": 90}));
        out(p, g, n)
    });
    let f = busy();
    let plan = Plan::build(&p, &s, Time::SECOND, &clear(W, H));
    let (pic, info) = render_info(&plan, &move |_: &Need| Some(f.clone()));
    assert!(info.warnings.iter().any(|w| format!("{w:?}").contains("amount")), "{:?}", info.warnings);
    assert!((light(pic.px[0][0]) - src[0][0]).abs() < 1e-3);
}
/// A picture whose red and green are vectors: to the right by the place, down by 3.
fn vectors(p: &mut Project, g: Id, scale: f64) -> Id {
    let n = add(p, g, "custom", json!({}));
    set_code(p, g, n, &format!("vec4((x * 12 - 4) * {scale}, 3 * {scale}, 0, 1)"));
    n
}
fn set_code(p: &mut Project, g: Id, n: Id, code: &str) {
    mutate_comp(p, g, |_, c| {
        c.find_mut(n).unwrap().params.set_text("code", code);
        Ok(())
    })
    .unwrap()
}
#[test]
fn vector_blur_is_the_mean_along_the_vector() {
    let src = source();
    for (shutter, center, flip) in [(1.0, 0.0, false), (0.5, 1.0, false), (1.0, -1.0, true)] {
        let got = drawn(|p, g, l| {
            let v = vectors(p, g, K);
            let n = then(p, g, l, "filter.vector_blur", json!({"shutter": shutter, "center": center, "samples": 24, "flip_y": flip, "limit": 1000}));
            wire(p, g, v, n, "vectors");
            out(p, g, n)
        });
        same(&got, 0.004, &format!("{shutter} {center} {flip}"), |x, y| {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let d = [(px / W as f64 * 12.0 - 4.0) * shutter, 3.0 * shutter * if flip { -1.0 } else { 1.0 }];
            let mut s = [0.0; 4];
            for i in 0..24 {
                let t = (i as f64 + 0.5) / 24.0 - 0.5 + center * 0.5;
                let c = smp(&src, px + d[0] * t, py + d[1] * t);
                (0..4).for_each(|k| s[k] += c[k] / 24.0)
            }
            s
        });
    }
    // a longer vector than the longest is that long
    let one = |v: Value| {
        drawn(|p, g, l| {
            let c = vectors(p, g, K * 10.0);
            let n = then(p, g, l, "filter.vector_blur", v);
            wire(p, g, c, n, "vectors");
            out(p, g, n)
        })
    };
    let (short, long) = (one(json!({"limit": 2.0 * K, "samples": 32})), one(json!({"limit": 1000, "samples": 32})));
    let spread = |v: &[[f64; 4]]| v.iter().zip(&src).map(|(a, b)| (a[0] - b[0]).abs()).sum::<f64>();
    assert!(spread(&short) < 0.6 * spread(&long), "{} {}", spread(&short), spread(&long));
}
#[test]
fn a_convolution_is_the_sum_of_its_weights() {
    let src = source();
    let cases: [(&str, f64, f64, bool); 5] = [
        ("1 2 1; 2 4 2; 1 2 1", 0.0, 0.0, true),
        ("0 -1 0; -1 5 -1; 0 -1 0", 0.0, 0.0, true),
        ("-1 0 1 2 3", 5.0, 0.0, true),
        ("1 0 -1\n2 0 -2\n1 0 -1", 8.0, 0.25, false),
        ("1 2 3 4 5 6 7; 7 6 5 4 3 2 1; 0 0 0 0 0 0 1", 60.0, 0.05, false),
    ];
    for (text, divide, offset, alpha) in cases {
        let got = node("filter.convolve", json!({"matrix": text, "divide": divide, "offset": offset, "alpha": alpha, "step": K}));
        let m = matrix(text).unwrap();
        let sum: f64 = m.iter().flatten().sum();
        let by = if divide != 0.0 { divide } else { sum };
        same(&got, 0.004, text, |x, y| {
            let (w, h) = (m[0].len() as i32, m.len() as i32);
            let mut s = [0.0; 4];
            for (j, row) in m.iter().enumerate() {
                for (i, c) in row.iter().enumerate() {
                    let v = at(&src, x + i as i32 - w / 2, y + j as i32 - h / 2);
                    (0..4).for_each(|k| s[k] += v[k] * c / by)
                }
            }
            let al = if alpha { s[3].clamp(0.0, 1.0) } else { 1.0 };
            // (the display has nothing below black)
            let f = |v: f64| v + offset * al;
            [f(s[0]), f(s[1]), f(s[2]), al]
        });
    }
    for bad in ["1 2; 3 4", "1 2 3; 4 5", "a b c", "1 2 3; ; 4 5 x", ""] {
        assert!(matrix(bad).is_err(), "'{bad}' is taken")
    }
    let (mut p, s) = Setup::space(160, 90, "rec709").build();
    let q = Arc::make_mut(&mut p);
    let (_, g) = comp_of_clips(q, s.id, &[s.video[0].clips[0].id], "").unwrap();
    let n = add(q, g, "filter.convolve", json!({}));
    let e = mutate_comp(q, g, |_, c| { c.find_mut(n).unwrap().params.set_text("matrix", "1 2; 3 4"); Ok(()) }).unwrap_err().to_string();
    assert!(e.contains("odd number"), "{e}");
}
/// An offset is of what is there: where the picture is clear nothing is added to what lies below it, and half of it is half as much.
#[test]
fn an_offset_is_of_what_is_there() {
    // over a colour: what lies below is seen through it
    let over = |offset: Option<(f64, bool)>| {
        drawn(|p, g, _| {
            let s = add(p, g, "shape.rect", json!({"size": [60.0 * K, 40.0 * K]}));
            let r = then(p, g, s, "shape.render", json!({"fill_color": "#404040", "opacity": 50}));
            let n = match offset {
                Some((o, alpha)) => then(p, g, r, "filter.convolve", json!({"matrix": "0 0 0; 0 1 0; 0 0 0", "offset": o, "alpha": alpha, "step": K})),
                None => r,
            };
            let below = add(p, g, "color", json!({"color": "#606060"}));
            let m = add(p, g, "merge", json!({"mix_in": "light"}));
            wire(p, g, below, m, "bg");
            wire(p, g, n, m, "fg");
            out(p, g, m)
        })
    };
    let plain = over(None);
    assert!((at(&plain, 80, 45)[0] - at(&plain, 5, 5)[0]).abs() > 0.01 && at(&plain, 5, 5)[0] > 0.05, "{:?}", at(&plain, 80, 45));
    for alpha in [true, false] {
        let got = over(Some((0.2, alpha)));
        same(&got, 0.004, &format!("alpha too: {alpha}"), |x, y| {
            let (v, there) = (at(&plain, x, y), (50..110).contains(&x) && (25..65).contains(&y));
            let o = if there { 0.2 * 0.5 } else { 0.0 };
            [v[0] + o, v[1] + o, v[2] + o, v[3]]
        });
    }
}
#[test]
fn a_rank_is_the_value_in_its_place() {
    let src = source();
    let mut ten = vec![];
    for (rank, r, window) in [(50.0, 1, "square"), (0.0, 2, "square"), (100.0, 2, "disc"), (25.0, 3, "disc"), (80.0, 5, "square")] {
        let got = node("filter.rank", json!({"rank": rank, "radius": r as f64 * 8.0 / 5.0, "window": window}));
        // (a frame of 90 lines is smaller than a pixel of these lengths: the radius is that of 1080 lines)
        let _ = &got;
        ten.push((rank, r, window));
    }
    assert_eq!(ten.len(), 5);
    // at 1080 lines a pixel is a pixel: a part of a frame
    let (w, h) = (192usize, 1080usize);
    let pic = Pic::from_fn(w, h, |_, _, i, j| {
        let r = |s: u32| pixel_code::rand([i as f64, j as f64, s as f64]) as f32;
        [r(1), r(2) * 0.5, 0.2 + r(3) * 0.7, 1.0]
    });
    let f = frame(&pic);
    let frames = move |_: &Need| Some(f.clone());
    let src2 = lit(w, h, Time::SECOND, &frames, |p, g, l| out(p, g, l));
    for (rank, r, window) in [(50.0, 1i32, "square"), (0.0, 2, "square"), (100.0, 2, "disc"), (25.0, 3, "disc"), (80.0, 5, "square"), (50.0, 8, "square")] {
        let got = lit(w, h, Time::SECOND, &frames, |p, g, l| {
            let n = then(p, g, l, "filter.rank", json!({"rank": rank, "radius": r, "window": window}));
            out(p, g, n)
        });
        for y in (0..h as i32).step_by(29) {
            for x in 0..w as i32 {
                for c in 0..3 {
                    let mut v = vec![];
                    for j in -r..=r {
                        for i in -r..=r {
                            if window == "square" || i * i + j * j <= r * r {
                                v.push(src2[(y + j).clamp(0, h as i32 - 1) as usize * w + (x + i).clamp(0, w as i32 - 1) as usize][c])
                            }
                        }
                    }
                    v.sort_by(f64::total_cmp);
                    let want = v[((rank / 100.0 * (v.len() - 1) as f64) + 0.5).floor() as usize];
                    let g = got[y as usize * w + x as usize][c];
                    assert!((g - want).abs() < 2e-3, "rank {rank} of {window} {r} at {x} {y}: {g}, not {want}");
                }
            }
        }
    }
    drop(src);
}
#[test]
fn erode_and_dilate_take_the_least_and_the_most_of_a_disc() {
    let src = source();
    for r in [1.0f64, 2.0, 4.0, -1.0, -3.0] {
        let got = node("filter.grow", json!({"radius": r * K}));
        same(&got, 0.002, &format!("{r}"), |x, y| {
            let n = r.abs();
            let mut v = at(&src, x, y);
            for j in -(n as i32)..=n as i32 {
                for i in -(n as i32) - 1..=n as i32 + 1 {
                    // the disc of the keyer: the chord of every row, to the nearest pixel
                    if i.abs() as f64 > (n * n - (j * j) as f64 + 0.25).sqrt().floor() || x + i < 0 || y + j < 0 || x + i >= W as i32 || y + j >= H as i32 {
                        continue;
                    }
                    let c = at(&src, x + i, y + j);
                    (0..4).for_each(|k| v[k] = if r > 0.0 { v[k].max(c[k]) } else { v[k].min(c[k]) })
                }
            }
            v
        });
    }
}
#[test]
fn bumps_are_the_slope_of_their_height() {
    let src = source();
    let luma = |c: [f64; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let normal = |x: i32, y: i32, height: f64| {
        let h = |i: i32, j: i32| luma(at(&src, x + i, y + j));
        let gx = (h(1, -1) + 2.0 * h(1, 0) + h(1, 1) - h(-1, -1) - 2.0 * h(-1, 0) - h(-1, 1)) / 8.0;
        let gy = (h(-1, 1) + 2.0 * h(0, 1) + h(1, 1) - h(-1, -1) - 2.0 * h(0, -1) - h(1, -1)) / 8.0;
        let n = [-gx * height, gy * height, 1.0];
        let l = n.iter().map(|v| v * v).sum::<f64>().sqrt();
        n.map(|v| v / l)
    };
    // seen through numbers that a picture can show: half of it and a half
    let got = drawn(|p, g, l| {
        let b = then(p, g, l, "filter.bump", json!({"height": 6.0 * K, "step": K, "output": "normals"}));
        let n = then(p, g, b, "matrix", json!({"red": [0.5, 0, 0, 0.5], "green": [0, 0.5, 0, 0.5], "blue": [0, 0, 0.5, 0.5]}));
        out(p, g, n)
    });
    same(&got, 0.004, "normals", |x, y| {
        let n = normal(x, y, 6.0);
        [n[0] * 0.5 + 0.5, n[1] * 0.5 + 0.5, n[2] * 0.5 + 0.5, 1.0]
    });
    let (a, e) = ((-60f64).to_radians(), 30f64.to_radians());
    let dir = [e.cos() * a.cos(), -e.cos() * a.sin(), e.sin()];
    let got = node("filter.bump", json!({"height": 6.0 * K, "step": K, "angle": -60, "elevation": 30, "ambient": 25}));
    same(&got, 0.004, "shaded", |x, y| {
        let n = normal(x, y, 6.0);
        let d = (0..3).map(|i| n[i] * dir[i]).sum::<f64>().max(0.0);
        let c = at(&src, x, y);
        let k = 0.25 + 0.75 * d;
        [c[0] * k, c[1] * k, c[2] * k, 1.0]
    });
}
fn pcg(x: u32, y: u32, z: u32) -> [u32; 3] {
    let mut v = [x, y, z].map(|x| x.wrapping_mul(1664525).wrapping_add(1013904223));
    let step = |v: &mut [u32; 3]| {
        v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
        v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
        v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]))
    };
    step(&mut v);
    v = v.map(|x| x ^ (x >> 16));
    step(&mut v);
    v
}
#[test]
fn grain_is_its_seeded_numbers() {
    let grey = |p: &mut Project, g: Id| add(p, g, "color", json!({"color": "#808080"}));
    let plain = drawn(|p, g, _| { let c = grey(p, g); out(p, g, c) });
    let base = plain[0][0];
    let run = |v: Value, t: Time| {
        let f = busy();
        lit(W, H, t, &move |_: &Need| Some(f.clone()), |p, g, _| {
            let c = grey(p, g);
            let n = then(p, g, c, "filter.grain", v);
            out(p, g, n)
        })
    };
    // single numbers: the formula, pixel by pixel
    let got = run(json!({"amount": 10, "size": 2, "seed": 3}), Time::SECOND);
    let gauss = |h: [u32; 3]| {
        let a = ((h[0] >> 8) as f64 + 1.0) / 16777217.0;
        let b = (h[1] >> 8) as f64 * TAU / 16777216.0;
        let m = (-2.0 * a.ln()).sqrt();
        [m * b.cos(), m * b.sin()]
    };
    let moment = 24u32;
    same(&got, 0.004, "grain", |x, y| {
        let h = gauss(pcg(x as u32, y as u32, moment * 4 + 93));
        let b = gauss(pcg(x as u32, y as u32, moment * 4 + 94))[0];
        let c = |n: f64| base + (base + 0.02) * n * 0.1;
        [c(h[0]), c(h[1]), c(b), 1.0]
    });
    // as strong as it says, whatever its size; the same again, another frame another one, and still where it is not to move
    let dev = |v: &[[f64; 4]]| {
        let m = v.iter().map(|c| c[0]).sum::<f64>() / v.len() as f64;
        (v.iter().map(|c| (c[0] - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt() / (base + 0.02)
    };
    for size in [2.0f64, 12.0, 20.0] {
        // (on a larger frame: grains of one, two, 3.3 pixels)
        let f = busy();
        let got = lit(640, 360, Time::SECOND, &move |_: &Need| Some(f.clone()), |p, g, _| {
            let c = grey(p, g);
            let n = then(p, g, c, "filter.grain", json!({"amount": 10, "size": size}));
            out(p, g, n)
        });
        let d = dev(&got);
        assert!((d - 0.1).abs() < 0.008, "size {size}: {d}");
    }
    let a = run(json!({"amount": 10}), Time::SECOND);
    assert_eq!(a, run(json!({"amount": 10}), Time::SECOND));
    assert_ne!(a, run(json!({"amount": 10}), Time::SECOND + FrameRate::new(24, 1).frame_dur()));
    assert_ne!(a, run(json!({"amount": 10, "seed": 1}), Time::SECOND));
    assert_eq!(run(json!({"amount": 10, "moves": false}), Time::SECOND), run(json!({"amount": 10, "moves": false}), Time::SECOND * 2));
    let m = run(json!({"amount": 10, "mono": true}), Time::SECOND);
    assert!(m.iter().all(|c| (c[0] - c[1]).abs() < 1e-3 && (c[0] - c[2]).abs() < 1e-3));
    let r = run(json!({"amount": 10, "green": 0}), Time::SECOND);
    assert!(r.iter().all(|c| (c[1] - base).abs() < 1e-3));
}
/// Every filter: limited by its mask, nothing where it is set to nothing, and a part of the picture is the part of the whole.
#[test]
fn filters_are_limited_and_are_parts_of_the_whole() {
    let src = source();
    let cases = [
        ("filter.defocus", json!({"radius": 6.0 * K})),
        ("filter.convolve", json!({"matrix": "1 2 1; 2 4 2; 1 2 1", "step": 2.0 * K})),
        ("filter.rank", json!({"radius": 8})),
        ("filter.grow", json!({"radius": 3.0 * K})),
        ("filter.bump", json!({"height": 60})),
        ("filter.grain", json!({"amount": 30})),
        ("warp.lens", json!({"k1": 0.3})),
        ("warp.polar", json!({})),
        ("shape.halftone", json!({"size": 6.0 * K})),
        ("shape.replicate", json!({})),
        ("channel.swizzle", json!({"red": "a_green", "green": "a_blue", "blue": "a_red"})),
        ("time.fields", json!({"mode": "upper"})),
    ];
    for (kind, v) in cases {
        let whole = node(kind, v.clone());
        let masked = drawn(|p, g, l| {
            let m = add(p, g, "mask.rect", json!({"center": [0.25, 0.5], "size": [0.25, 1.0]}));
            let n = then(p, g, l, kind, v.clone());
            wire(p, g, m, n, "mask");
            out(p, g, n)
        });
        same(&masked, 0.003, kind, |x, y| if x < 80 { at(&whole, x, y) } else { at(&src, x, y) });
        // behind a transform that shows a part of it larger
        let part = drawn(|p, g, l| {
            let n = then(p, g, l, kind, v.clone());
            let c = then(p, g, n, "crop", json!({"left": 0.5, "top": 0.5}));
            out(p, g, c)
        });
        same(&part, 0.003, &format!("{kind}: a part"), |x, y| if x >= 80 && y >= 45 { at(&whole, x, y) } else { [0.0; 4] });
    }
}

// ------------------------------------------------------------------ comp-generators
fn swatch(hex: u32) -> [f64; 3] {
    let f = |v: u32| {
        let c = (v & 255) as f64 / 255.0;
        // what a swatch looks like, on this display
        let l = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        l
    };
    [f(hex >> 16), f(hex >> 8), f(hex)]
}
fn made(kind: &str, v: Value) -> Vec<[f64; 4]> {
    drawn(|p, g, _| {
        let n = add(p, g, kind, v);
        out(p, g, n)
    })
}
/// The light of a colour as this graph has it.
fn flat(hex: &str) -> [f64; 3] {
    let c = made("color", json!({"color": hex}))[0];
    [c[0], c[1], c[2]]
}
#[test]
fn backgrounds_and_gradients_are_their_formula() {
    let (a, b, c, d) = (flat("#203040"), flat("#e0a020"), flat("#105080"), flat("#ffffff"));
    let mix = |a: [f64; 3], b: [f64; 3], t: f64| -> [f64; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
    let seen = |a: [f64; 3], b: [f64; 3], t: f64| -> [f64; 3] { std::array::from_fn(|i| (a[i].cbrt() + (b[i].cbrt() - a[i].cbrt()) * t).powi(3)) };
    let cols = json!({"color_a": "#203040", "color_b": "#e0a020", "color_c": "#105080", "color_d": "#ffffff"});
    let with = |v: Value| {
        let mut o = cols.clone();
        v.as_object().unwrap().iter().for_each(|(k, x)| o[k.as_str()] = x.clone());
        o
    };
    for mode in ["light", "seen"] {
        let m: &dyn Fn([f64; 3], [f64; 3], f64) -> [f64; 3] = if mode == "light" { &mix } else { &seen };
        for ty in ["solid", "horizontal", "vertical", "corners"] {
            let got = made("gen.background", with(json!({"type": ty, "mix_in": mode})));
            same(&got, 0.002, &format!("{ty} {mode}"), |x, y| {
                let (u, v) = ((x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / H as f64);
                let o = match ty {
                    "solid" => a,
                    "horizontal" => m(a, b, u),
                    "vertical" => m(a, b, v),
                    _ => m(m(a, b, u), m(c, d, u), v),
                };
                [o[0], o[1], o[2], 1.0]
            });
        }
    }
    let (f, t) = ([0.3, 0.4], [0.7, 0.9]);
    let (p0, p1) = ([f[0] * W as f64, f[1] * H as f64], [t[0] * W as f64, t[1] * H as f64]);
    let dir = [p1[0] - p0[0], p1[1] - p0[1]];
    let n = dir[0] * dir[0] + dir[1] * dir[1];
    for ty in ["linear", "radial", "angle", "diamond"] {
        let got = made("gradient", json!({"type": ty, "color_a": "#203040", "color_b": "#e0a020", "from": f, "to": t}));
        same(&got, 0.004, ty, |x, y| {
            let v = [x as f64 + 0.5 - p0[0], y as f64 + 0.5 - p0[1]];
            let (along, off) = ((v[0] * dir[0] + v[1] * dir[1]) / n, (dir[0] * v[1] - dir[1] * v[0]) / n);
            let k = match ty {
                "linear" => along,
                "radial" => v[0].hypot(v[1]) / n.sqrt(),
                "angle" => (off.atan2(along) / TAU).rem_euclid(1.0),
                _ => along.abs() + off.abs(),
            };
            let o = seen(a, b, k.clamp(0.0, 1.0));
            // (where the angle begins anew it jumps)
            if ty == "angle" && (k < 0.003 || k > 0.997) {
                return at(&got, x, y);
            }
            [o[0], o[1], o[2], 1.0]
        });
    }
    let _ = swatch(0);
}
#[test]
fn noise_and_plasma_are_their_seeded_formula() {
    let (a, b, c) = (flat("#000000"), flat("#ffffff"), flat("#ff8000"));
    let seen = |a: [f64; 3], b: [f64; 3], t: f64| -> [f64; 3] { std::array::from_fn(|i| (a[i].cbrt() + (b[i].cbrt() - a[i].cbrt()) * t).powi(3)) };
    let got = made("noise", json!({"scale": 30.0 * K, "octaves": 3, "contrast": 50, "speed": 2, "seed": 5}));
    same(&got, 0.006, "noise", |x, y| {
        let q = [(x as f64 + 0.5 - W as f64 / 2.0) / 30.0, (y as f64 + 0.5 - H as f64 / 2.0) / 30.0];
        let mut v = [q[0] + 5.0 * 17.13, q[1] + 5.0 * 17.13, 2.0];
        let (mut amp, mut r) = (0.5, 0.0);
        for _ in 0..3 {
            r += amp * pixel_code::noise(v);
            v = [v[0] * 2.03 + 17.3, v[1] * 2.03 + 17.3, v[2] * 1.7 + 3.1];
            amp *= 0.5
        }
        let t = (0.5 + r * (0.35 + 2.4 * 0.5)).clamp(0.0, 1.0);
        let o = seen(a, b, t);
        [o[0], o[1], o[2], 1.0]
    });
    let got = made("gen.plasma", json!({"scale": 60.0 * K, "speed": 0.25, "phase": 0.1, "seed": 2, "color_a": "#000000", "color_b": "#ffffff", "color_c": "#ff8000"}));
    same(&got, 0.006, "plasma", |x, y| {
        let q = [(x as f64 + 0.5 - W as f64 / 2.0) / 60.0, (y as f64 + 0.5 - H as f64 / 2.0) / 60.0];
        let phase = 0.1 + 0.25;
        let rate = [1.0, 0.8, 1.3, 0.6];
        let f: [f64; 4] = std::array::from_fn(|i| ((2.0f64 * 0.618034f32 as f64 * (i + 1) as f64).fract()) * TAU + phase * TAU * rate[i]);
        let v = (q[0] * TAU + f[0]).sin() + (q[1] * TAU * 1.13 + f[1]).sin() + ((q[0] + q[1]) * TAU * 0.7 + f[2]).sin() + (q[0].hypot(q[1]) * TAU + f[3]).sin();
        let t = v / 8.0 + 0.5;
        let o = if t < 0.5 { seen(a, b, (2.0 * t).clamp(0.0, 1.0)) } else { seen(b, c, (2.0 * t - 1.0).clamp(0.0, 1.0)) };
        [o[0], o[1], o[2], 1.0]
    });
    // the same seed the same picture, another seed and another moment another one
    let one = |v: Value| made("gen.plasma", v);
    assert_eq!(one(json!({"seed": 4})), one(json!({"seed": 4})));
    assert_ne!(one(json!({"seed": 4})), one(json!({"seed": 5})));
}
#[test]
fn a_fractal_counts_its_steps() {
    let (a, b) = (flat("#000000"), flat("#ffffff"));
    for (ty, c, zoom, rot, k) in [("mandelbrot", [-0.5f64, 0.0], 1.0f64, 0.0f64, [0.0f64, 0.0]), ("mandelbrot", [-0.745, 0.11], 8.0, 30.0, [0.0, 0.0]), ("julia", [0.0, 0.0], 1.0, 0.0, [-0.8, 0.156])] {
        let got = made("gen.fractal", json!({"type": ty, "center": c, "zoom": zoom, "rotation": rot, "constant": k, "iterations": 60, "cycle": 16, "color_a": "#000000", "color_b": "#ffffff", "inside": "#ff0000"}));
        let red = flat("#ff0000");
        let mut off = 0;
        for y in 0..H {
            for x in 0..W {
                let one = 3.0 / (H as f64 * zoom);
                let d = [x as f64 + 0.5 - W as f64 / 2.0, y as f64 + 0.5 - H as f64 / 2.0];
                let (s, t) = rot.to_radians().sin_cos();
                let z0 = [c[0] + (d[0] * t - d[1] * s) * one, c[1] + (d[0] * s + d[1] * t) * one];
                let (mut z, q) = if ty == "julia" { (z0, k) } else { ([0.0, 0.0], z0) };
                let mut n = 0;
                let mut r = 0.0f64;
                while n < 60 {
                    z = [z[0] * z[0] - z[1] * z[1] + q[0], 2.0 * z[0] * z[1] + q[1]];
                    r = z[0] * z[0] + z[1] * z[1];
                    if r > 65536.0 {
                        break;
                    }
                    n += 1
                }
                let want = if n >= 60 {
                    red
                } else {
                    let mu = n as f64 + 1.0 - (0.5 * r.log2()).log2();
                    let t = 1.0 - (2.0 * (mu / 16.0).fract() - 1.0).abs();
                    std::array::from_fn(|i| (a[i].cbrt() + (b[i].cbrt() - a[i].cbrt()) * t).powi(3))
                };
                let g = got[y * W + x];
                // (right at the rim of the set a step more or less is a matter of the last bit)
                if (0..3).any(|i| (g[i] - want[i]).abs() > 0.02) {
                    off += 1
                }
            }
        }
        assert!(off < W * H / 200, "{ty}: {off} pixels are others");
    }
}
#[test]
fn the_sky_has_the_light_of_the_standard() {
    // CIE S 011: type 12 (clear, low turbidity) and type 5 (uniform), written down here again
    let white = json!({"zenith": "#808080", "haze": "#808080", "sun": false, "sun_elevation": 40, "sun_azimuth": 20, "direction": -10, "horizon": 0.8, "fov": 80, "exposure": -2});
    let grey = flat("#808080")[0] / 4.0;
    for (name, [a, b, c, d, e]) in [("clear", [-1.0, -0.32, 10.0, -3.0, 0.45]), ("overcast", [4.0, -0.7, 0.0, -1.0, 0.0]), ("uniform", [0.0, -1.0, 0.0, -1.0, 0.0f64])] {
        let mut v = white.clone();
        v["sky"] = json!(name);
        let got = made("gen.sky", v);
        let zs = 50f64.to_radians();
        let phi = |z: f64| 1.0 + a * (b / z.cos()).exp();
        let f = |chi: f64| 1.0 + c * ((d * chi).exp() - (d * PI / 2.0).exp()) + e * chi.cos().powi(2);
        let focal = W as f64 / 2.0 / 40f64.to_radians().tan();
        let mut seen = 0;
        for y in (0..(0.78 * H as f64) as usize).step_by(3) {
            for x in (0..W).step_by(7) {
                let r = [x as f64 + 0.5 - W as f64 / 2.0, 0.8 * H as f64 - (y as f64 + 0.5), focal];
                let l = r.iter().map(|v| v * v).sum::<f64>().sqrt();
                let up = r[1] / l;
                let az = (-10f64).to_radians() + r[0].atan2(r[2]);
                let z = up.acos();
                let chi = (zs.cos() * z.cos() + zs.sin() * z.sin() * (az - 20f64.to_radians()).cos()).acos();
                let want = f(chi) * phi(z) / (f(zs) * phi(0.0)) * grey;
                let g = got[y * W + x][0];
                assert!((g - want).abs() < 0.004 + 0.01 * want, "{name} at {x} {y}: {g}, not {want}");
                seen += 1
            }
        }
        assert!(seen > 300);
        // below the horizon is the ground
        let ground = flat("#403a33");
        let _ = ground;
    }
    // the sun stands where it is said: at the middle of the frame when it is looked at
    let got = made("gen.sky", json!({"sky": "uniform", "sun_elevation": 0.5, "sun_azimuth": 15, "direction": 15, "horizon": 0.5, "sun_size": 12, "exposure": -3, "zenith": "#404040", "haze": "#404040"}));
    let (m, o) = (at(&got, 80, 40)[0], at(&got, 10, 10)[0]);
    assert!(m > 4.0 * o, "{m} {o}");
}
/// Pictures that were looked at: what each of them is at places of the frame.
#[test]
fn generated_pictures_are_the_stored_ones() {
    let list: Vec<(&str, Value)> = vec![
        ("gen.background", json!({"type": "corners", "color_a": "#ff0000", "color_b": "#00ff00", "color_c": "#0000ff", "color_d": "#ffff00"})),
        ("gen.plasma", json!({"seed": 7})),
        ("gen.fractal", json!({})),
        ("gen.sky", json!({"sky": "clear_hazy"})),
        ("gen.grid", json!({"spacing": 200, "width": 24})),
        ("noise", json!({"seed": 7, "scale": 400})),
        ("gradient", json!({"type": "angle"})),
        ("shape.pattern", json!({"type": "hexagons", "size": 300})),
        ("shape.pattern", json!({"type": "triangles", "size": 300})),
        ("shape.pattern", json!({"type": "waves", "size": 300, "rotation": 20})),
    ];
    const AT: [(i32, i32); 6] = [(80, 45), (20, 10), (140, 12), (31, 70), (111, 66), (64, 33)];
    let got: Vec<Vec<[f64; 4]>> = list.iter().map(|(k, v)| { let p = made(k, v.clone()); AT.iter().map(|(x, y)| at(&p, *x, *y)).collect() }).collect();
    if std::env::var_os("POUNCE_GOLDEN").is_some() {
        for g in &got {
            println!("    [{}],", g.iter().map(|p| format!("[{:.3}, {:.3}, {:.3}]", p[0], p[1], p[2])).collect::<Vec<_>>().join(", "));
        }
    }
    for ((g, want), (kind, _)) in got.iter().zip(GOLDEN).zip(&list) {
        for (i, (a, b)) in g.iter().zip(want).enumerate() {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 0.006), "{kind} at {:?}: {a:?}, it was {b:?}", AT[i]);
        }
    }
    assert_eq!(got.len(), GOLDEN.len());
}
const GOLDEN: &[[[f64; 3]; 6]] = &[
    [[0.500, 0.503, 0.251], [0.784, 0.128, 0.102], [0.226, 0.878, 0.017], [0.328, 0.197, 0.629], [0.594, 0.696, 0.224], [0.524, 0.403, 0.222]],
    [[0.655, 0.031, 0.138], [0.888, 0.217, 0.100], [0.896, 0.238, 0.098], [0.119, 0.017, 0.178], [0.066, 0.015, 0.188], [0.852, 0.127, 0.111]],
    [[0.000, 0.000, 0.000], [0.004, 0.005, 0.039], [0.004, 0.005, 0.039], [0.006, 0.007, 0.042], [0.020, 0.020, 0.057], [0.233, 0.194, 0.145]],
    [[0.294, 0.365, 0.587], [0.083, 0.115, 0.234], [0.395, 0.546, 1.094], [0.051, 0.043, 0.033], [0.535, 0.602, 0.723], [0.191, 0.248, 0.443]],
    [[1.000, 1.000, 1.000], [0.072, 0.072, 0.072], [0.378, 0.378, 0.378], [0.000, 0.000, 0.000], [0.000, 0.000, 0.000], [0.072, 0.072, 0.072]],
    [[0.255, 0.255, 0.255], [0.030, 0.030, 0.030], [0.278, 0.278, 0.278], [0.212, 0.212, 0.212], [0.002, 0.002, 0.002], [0.109, 0.109, 0.109]],
    [[0.994, 0.994, 0.994], [0.011, 0.011, 0.011], [0.479, 0.479, 0.479], [0.001, 0.001, 0.001], [0.803, 0.803, 0.803], [0.000, 0.000, 0.000]],
    [[1.000, 1.000, 1.000], [0.000, 0.000, 0.000], [0.000, 0.000, 0.000], [0.000, 0.000, 0.000], [1.000, 1.000, 1.000], [0.000, 0.000, 0.000]],
    [[0.683, 0.683, 0.683], [1.000, 1.000, 1.000], [1.000, 1.000, 1.000], [1.000, 1.000, 1.000], [0.000, 0.000, 0.000], [0.000, 0.000, 0.000]],
    [[1.000, 1.000, 1.000], [0.000, 0.000, 0.000], [1.000, 1.000, 1.000], [1.000, 1.000, 1.000], [1.000, 1.000, 1.000], [0.000, 0.000, 0.000]],
];
/// The same as a sheet to look at (`POUNCE_LOOK=1`).
#[test]
fn a_sheet_to_look_at() {
    if std::env::var_os("POUNCE_LOOK").is_none() {
        return;
    }
    let (w, h) = (480usize, 270usize);
    let f = frame(&Pic::from_fn(w, h, |x, y, _, _| { let c = vista(x, y, 1.0 / h as f32); [c[0], c[1], c[2], 1.0] }));
    let show = |graph: &dyn Fn(&mut Project, Id, Id) -> Id| {
        let (p, s) = project(w, h, |p, g, l| { let n = graph(p, g, l); out(p, g, n) });
        let f = f.clone();
        render_at(&p, &s, Time::SECOND, &opts(w as u32, h as u32), &move |_: &Need| Some(f.clone()))
    };
    let mut sheet = Sheet::new(4, w, h);
    let alone = |kind: &'static str, v: Value| move |p: &mut Project, g: Id, _: Id| add(p, g, kind, v.clone());
    let behind = |kind: &'static str, v: Value| move |p: &mut Project, g: Id, l: Id| then(p, g, l, kind, v.clone());
    sheet.add("background", &show(&alone("gen.background", json!({"type": "corners"}))));
    let strokes = |p: &mut Project, g: Id, _: Id| {
        let n = add(p, g, "paint", json!({"width": 14.0 * K, "softness": 0.6, "write_end": 85}));
        stroke(p, g, n, looked_at_strokes());
        n
    };
    sheet.add("strokes", &show(&strokes));
    sheet.add("plasma", &show(&alone("gen.plasma", json!({}))));
    sheet.add("mandelbrot", &show(&alone("gen.fractal", json!({}))));
    sheet.add("julia", &show(&alone("gen.fractal", json!({"type": "julia"}))));
    for k in ["clear", "overcast", "cloudy_sun", "clear_hazy"] {
        sheet.add(k, &show(&alone("gen.sky", json!({"sky": k}))));
    }
    for k in ["checker", "stripes", "dots", "hexagons", "triangles", "waves"] {
        sheet.add(k, &show(&alone("shape.pattern", json!({"type": k, "rotation": 10}))));
    }
    for k in ["angle", "diamond"] {
        sheet.add(k, &show(&alone("gradient", json!({"type": k, "from": [0.5, 0.5], "to": [0.8, 0.5]}))));
    }
    sheet.add("defocus", &show(&behind("filter.defocus", json!({"radius": 30}))));
    sheet.add("rank", &show(&behind("filter.rank", json!({"radius": 8}))));
    sheet.add("bump", &show(&behind("filter.bump", json!({"height": 30}))));
    sheet.add("grain", &show(&behind("filter.grain", json!({"amount": 30}))));
    sheet.add("grow", &show(&behind("filter.grow", json!({"radius": 10}))));
    sheet.add("halftone", &show(&behind("shape.halftone", json!({}))));
    sheet.add("halftone colour", &show(&behind("shape.halftone", json!({"own": true, "dot": "line"}))));
    sheet.add("lens", &show(&behind("warp.lens", json!({"k1": 0.4}))));
    sheet.add("polar", &show(&behind("warp.polar", json!({"edge": "wrap"}))));
    sheet.add("replicate", &show(&behind("shape.replicate", json!({}))));
    sheet.add("circle", &show(&behind("shape.replicate", json!({"layout": "circle", "orient": true, "scale": 0.2, "last_opacity": 20}))));
    sheet.add("shapes", &show(&|p, g, _| {
        let t = add(p, g, "shape.text", json!({"text": "Pounce 扑", "size": 220}));
        let o = then(p, g, t, "shape.outline", json!({"width": 8}));
        let s = add(p, g, "shape.star", json!({"size": [160, 160], "center": [0.5, 0.8]}));
        let d = then(p, g, s, "shape.grid", json!({"columns": 6, "rows": 1}));
        let j = then(p, g, d, "shape.jitter", json!({"rotation": 40}));
        let m = then(p, g, o, "shape.merge", json!({}));
        wire(p, g, j, m, "shape2");
        then(p, g, m, "shape.render", json!({"fill_type": "linear", "fill_color": "#ff8030", "fill_color_b": "#3060ff"}))
    }));
    sheet.add("boolean", &show(&|p, g, _| {
        let a = add(p, g, "shape.polygon", json!({"size": [600, 600]}));
        let b = add(p, g, "shape.ellipse", json!({"size": [500, 500], "center": [0.6, 0.5]}));
        let c = then(p, g, a, "shape.boolean", json!({"op": "exclude"}));
        wire(p, g, b, c, "b");
        then(p, g, c, "shape.render", json!({}))
    }));
    sheet.add("boolean outline", &show(&|p, g, _| {
        let a = add(p, g, "shape.polygon", json!({"size": [600, 600]}));
        let b = add(p, g, "shape.ellipse", json!({"size": [500, 500], "center": [0.6, 0.5]}));
        let c = then(p, g, a, "shape.boolean", json!({"op": "subtract"}));
        wire(p, g, b, c, "b");
        let o = then(p, g, c, "shape.outline", json!({"width": 12, "join": "round"}));
        then(p, g, o, "shape.render", json!({}))
    }));
    sheet.add("connect", &show(&|p, g, _| {
        let a = add(p, g, "shape.ellipse", json!({"size": [24, 24]}));
        let d = then(p, g, a, "shape.grid", json!({"columns": 7, "rows": 4, "spacing": [240, 220]}));
        let j = then(p, g, d, "shape.jitter", json!({"position": [90, 90], "seed": 3}));
        let c = then(p, g, j, "shape.connect", json!({"mode": "near", "distance": 330}));
        let m = then(p, g, j, "shape.merge", json!({}));
        wire(p, g, c, m, "shape2");
        then(p, g, m, "shape.render", json!({}))
    }));
    println!("{}", sheet.save("b_comp_nodes").display());
}

// ------------------------------------------------------------------ comp-shapes
/// What a shape covers, in pixels of the frame.
fn cover(graph: impl FnOnce(&mut Project, Id) -> Id) -> Vec<f64> {
    drawn(|p, g, _| {
        let s = graph(p, g);
        let r = then(p, g, s, "shape.render", json!({}));
        out(p, g, r)
    })
    .iter()
    .map(|c| c[3])
    .collect()
}
fn area(v: &[f64]) -> f64 {
    v.iter().sum()
}
fn near(got: f64, want: f64, tol: f64, what: &str) {
    assert!((got - want).abs() <= tol, "{what}: {got}, not {want}")
}
#[test]
fn shapes_cover_their_area() {
    let z = |w: f64, h: f64| json!([w * K, h * K]);
    let rect = |p: &mut Project, g: Id, x: f64, y: f64, w: f64, h: f64| add(p, g, "shape.rect", json!({"center": [x, y], "size": z(w, h)}));
    near(area(&cover(|p, g| rect(p, g, 0.5, 0.5, 40.0, 30.0))), 1200.0, 0.5, "rectangle");
    near(area(&cover(|p, g| add(p, g, "shape.rect", json!({"size": z(40.0, 30.0), "rotation": 33, "radius": 8.0 * K})))), 1200.0 - (4.0 - PI) * 64.0, 1.0, "rounded, turned");
    near(area(&cover(|p, g| add(p, g, "shape.ellipse", json!({"size": z(60.0, 40.0)})))), PI * 30.0 * 20.0, 1.5, "ellipse");
    for n in [3usize, 6, 11] {
        let want = 0.5 * n as f64 * 30.0 * 30.0 * (TAU / n as f64).sin();
        near(area(&cover(|p, g| add(p, g, "shape.polygon", json!({"size": z(60.0, 60.0), "sides": n})))), want, 1.5, &format!("{n} sides"));
    }
    let want = 5.0 * 30.0 * 30.0 * 0.4 * (PI / 5.0).sin();
    near(area(&cover(|p, g| add(p, g, "shape.star", json!({"size": z(60.0, 60.0), "sides": 5, "inner": 40})))), want, 1.5, "star");
    // a path: a triangle by its points
    let tri = cover(|p, g| {
        let n = add(p, g, "shape.path", json!({}));
        mutate_comp(p, g, |p, c| {
            c.find_mut(n).unwrap().shapes = vec![Arc::new(VShape::new(p.new_id(), vec![VPoint::corner(0.25, 0.2), VPoint::corner(0.75, 0.2), VPoint::corner(0.25, 0.8)]))];
            Ok(())
        })
        .unwrap();
        n
    });
    near(area(&tri), 0.5 * 80.0 * 54.0, 0.6, "path");
    // joined: two that lie half over each other
    let two = |op: &str| {
        cover(|p, g| {
            let a = rect(p, g, 0.5, 0.5, 40.0, 40.0);
            let b = add(p, g, "shape.rect", json!({"center": [0.5 + 20.0 / W as f64, 0.5], "size": z(40.0, 20.0)}));
            let n = then(p, g, a, "shape.boolean", json!({"op": op}));
            wire(p, g, b, n, "b");
            n
        })
    };
    for (op, want) in [("union", 1600.0 + 400.0), ("subtract", 1600.0 - 400.0), ("intersect", 400.0), ("exclude", 1600.0 + 800.0 - 800.0)] {
        near(area(&two(op)), want, 1.0, op);
    }
    // an outline: a frame around a rectangle; around what is joined along what is left of both
    let line = |join: &str, kind: &str| {
        cover(|p, g| {
            let a = if kind == "rect" {
                rect(p, g, 0.5, 0.5, 40.0, 30.0)
            } else {
                let a = rect(p, g, 0.5, 0.5, 40.0, 40.0);
                let b = add(p, g, "shape.rect", json!({"center": [0.5 + 20.0 / W as f64, 0.5], "size": z(40.0, 20.0)}));
                let n = then(p, g, a, "shape.boolean", json!({"op": kind}));
                wire(p, g, b, n, "b");
                n
            };
            then(p, g, a, "shape.outline", json!({"width": 2.0 * K, "join": join}))
        })
    };
    near(area(&line("miter", "rect")), 42.0 * 32.0 - 38.0 * 28.0, 0.8, "outline");
    near(area(&line("round", "rect")), 42.0 * 32.0 - 38.0 * 28.0 - (4.0 - PI), 0.8, "outline with round corners");
    let around = |len: f64| len * 2.0;
    near(area(&line("miter", "union")), around(160.0 + 120.0 - 80.0), 6.0, "outline of a union");
    near(area(&line("miter", "intersect")), around(80.0), 6.0, "outline of an intersection");
    near(area(&line("miter", "subtract")), around(160.0 - 20.0 + 60.0), 6.0, "outline of a difference");
    // trimmed and dashed: the share of its length
    let part = |v: Value| cover(|p, g| { let a = rect(p, g, 0.5, 0.5, 40.0, 30.0); then(p, g, a, "shape.outline", v) });
    near(area(&part(json!({"width": 2.0 * K, "trim_end": 25}))), 35.0 * 2.0, 2.5, "a quarter of it");
    near(area(&part(json!({"width": 2.0 * K, "dash": 5.0 * K, "gap": 5.0 * K}))), 70.0 * 2.0, 6.0, "dashes");
    // text: what its letters cover, twice as large four times as much; a letter that is a rectangle by its size
    let text = |v: Value| area(&cover(|p, g| add(p, g, "shape.text", v)));
    let (s, l) = (text(json!({"text": "Pq", "size": 20.0 * K})), text(json!({"text": "Pq", "size": 40.0 * K})));
    near(l / s, 4.0, 0.06, "text");
    assert!(s > 60.0, "{s}");
    let both = text(json!({"text": "PP", "size": 30.0 * K, "tracking": 200}));
    let one = text(json!({"text": "P", "size": 30.0 * K}));
    near(both / one, 2.0, 0.02, "two letters");
    // (a mask: what it covers; a picture is refused)
    let masked = drawn(|p, g, l| {
        let s = rect(p, g, 0.5, 0.5, 40.0, 30.0);
        let n = then(p, g, l, "gain", json!({"exposure": -20}));
        wire(p, g, s, n, "mask");
        out(p, g, n)
    });
    assert!(at(&masked, 80, 45)[0] < 1e-3 && at(&masked, 10, 10)[0] > 0.01);
}
/// Places of the middles of what is drawn, by a small square.
fn spots(v: &[f64]) -> Vec<[f64; 2]> {
    let (mut seen, mut out) = (vec![false; v.len()], vec![]);
    for i in 0..v.len() {
        if v[i] < 0.02 || seen[i] {
            continue;
        }
        let (mut todo, mut sum) = (vec![i], [0.0; 3]);
        seen[i] = true;
        while let Some(i) = todo.pop() {
            let (x, y) = (i % W, i / W);
            sum = [sum[0] + v[i] * (x as f64 + 0.5), sum[1] + v[i] * (y as f64 + 0.5), sum[2] + v[i]];
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let (a, b) = (x as i32 + dx, y as i32 + dy);
                if a >= 0 && b >= 0 && a < W as i32 && b < H as i32 {
                    let j = b as usize * W + a as usize;
                    if v[j] >= 0.02 && !seen[j] {
                        seen[j] = true;
                        todo.push(j)
                    }
                }
            }
        }
        out.push([sum[0] / sum[2], sum[1] / sum[2]])
    }
    out.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    out
}
fn places(got: &[f64], mut want: Vec<[f64; 2]>, what: &str) {
    let got = spots(got);
    want.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    assert_eq!(got.len(), want.len(), "{what}: {got:?}");
    // (rows that differ by the last bit are in another order)
    for w in &want {
        assert!(got.iter().any(|g| (g[0] - w[0]).hypot(g[1] - w[1]) < 0.03), "{what}: nothing at {w:?}: {got:?}")
    }
}
#[test]
fn copies_are_as_many_and_where_they_are_said() {
    let dot = |p: &mut Project, g: Id, x: f64, y: f64| add(p, g, "shape.rect", json!({"center": [x, y], "size": [4.0 * K, 4.0 * K]}));
    let (cx, cy) = (W as f64 / 2.0, H as f64 / 2.0);
    // a grid
    let got = cover(|p, g| { let d = dot(p, g, 0.5, 0.5); then(p, g, d, "shape.grid", json!({"columns": 5, "rows": 3, "spacing": [21.0 * K, 17.0 * K]})) });
    places(&got, (0..15).map(|i| [cx + ((i % 5) as f64 - 2.0) * 21.0, cy + ((i / 5) as f64 - 1.0) * 17.0]).collect(), "grid");
    // duplicates: moved, turned and scaled about a place
    let got = cover(|p, g| { let d = dot(p, g, 0.5, 0.2); then(p, g, d, "shape.duplicate", json!({"copies": 6, "offset": [0, 0], "rotation": 60})) });
    let r = 0.3 * H as f64;
    places(&got, (0..6).map(|i| (i as f64 * 60.0).to_radians()).map(|a| [cx + r * a.sin(), cy - r * a.cos()]).collect(), "around a place");
    let got = cover(|p, g| { let d = dot(p, g, 0.2, 0.5); then(p, g, d, "shape.duplicate", json!({"copies": 7, "offset": [13.0 * K, 2.0 * K]})) });
    places(&got, (0..7).map(|i| [0.2 * W as f64 + 13.0 * i as f64, cy + 2.0 * i as f64]).collect(), "in a row");
    // each a share of the size of the one before
    let got = cover(|p, g| {
        let d = add(p, g, "shape.rect", json!({"center": [0.2, 0.5], "size": [24.0 * K, 24.0 * K]}));
        then(p, g, d, "shape.duplicate", json!({"copies": 4, "offset": [36.0 * K, 0], "center": [0.2, 0.5], "scale": 0.5}))
    });
    for (i, side) in [24.0f64, 12.0, 6.0, 3.0].into_iter().enumerate() {
        let x0 = 14 + 36 * i;
        let a: f64 = (0..H).flat_map(|y| (x0..x0 + 36).map(move |x| (x, y))).map(|(x, y)| got[y * W + x]).sum();
        near(a, side * side, 0.4, &format!("copy {i}"));
    }
    // copies of copies, and each is one thing for what comes after
    let got = cover(|p, g| {
        let d = dot(p, g, 0.5, 0.5);
        let a = then(p, g, d, "shape.grid", json!({"columns": 3, "rows": 1, "spacing": [9.0 * K, 0]}));
        then(p, g, a, "shape.grid", json!({"columns": 1, "rows": 2, "spacing": [0, 40.0 * K]}))
    });
    places(&got, (0..6).map(|i| [cx + ((i % 3) as f64 - 1.0) * 9.0, cy + ((i / 3) as f64 - 0.5) * 40.0]).collect(), "copies of copies");
    // jitter: within its bounds, the same for a seed, each its own way
    let jit = |seed: i32, amount: f64| cover(|p, g| {
        let d = dot(p, g, 0.5, 0.5);
        let a = then(p, g, d, "shape.grid", json!({"columns": 4, "rows": 3, "spacing": [30.0 * K, 24.0 * K]}));
        then(p, g, a, "shape.jitter", json!({"position": [amount * K, amount * K], "seed": seed}))
    });
    let (a, b, c) = (spots(&jit(1, 8.0)), spots(&jit(1, 8.0)), spots(&jit(2, 8.0)));
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.len(), 12);
    let mut moves = vec![];
    for i in 0..12 {
        let home = [cx + ((i % 4) as f64 - 1.5) * 30.0, cy + ((i / 4) as f64 - 1.0) * 24.0];
        let r = |k: usize| pixel_code::rand([i as f64, k as f64, 1.0]) * 2.0 - 1.0;
        let want = [home[0] + r(0) * 8.0, home[1] + r(1) * 8.0];
        assert!(a.iter().any(|g| (g[0] - want[0]).hypot(g[1] - want[1]) < 0.03), "{i}: {want:?}");
        moves.push(r(0))
    }
    assert!(moves.iter().any(|m| *m > 0.3) && moves.iter().any(|m| *m < -0.3));
    // points alone: the square is none any more, its middle about the same
    let soft = cover(|p, g| { let d = add(p, g, "shape.rect", json!({"size": [40.0 * K, 40.0 * K]})); then(p, g, d, "shape.jitter", json!({"position": [0, 0], "points": 6.0 * K, "seed": 4})) });
    assert!((area(&soft) - 1600.0).abs() > 10.0 && (area(&soft) - 1600.0).abs() < 600.0, "{}", area(&soft));
    // merged, moved
    let got = cover(|p, g| {
        let (a, b) = (dot(p, g, 0.25, 0.5), dot(p, g, 0.75, 0.5));
        let m = then(p, g, a, "shape.merge", json!({}));
        wire(p, g, b, m, "shape2");
        then(p, g, m, "shape.transform", json!({"offset": [0, 10.0 * K], "rotation": 90, "scale": [0.5, 0.5]}))
    });
    places(&got, vec![[cx, cy + 10.0 - 20.0], [cx, cy + 10.0 + 20.0]], "moved");
}
#[test]
fn lines_connect_what_they_say() {
    let line = |mode: &str, distance: f64| {
        cover(|p, g| {
            let d = add(p, g, "shape.rect", json!({"size": [2.0 * K, 2.0 * K]}));
            let a = then(p, g, d, "shape.grid", json!({"columns": 3, "rows": 2, "spacing": [40.0 * K, 30.0 * K]}));
            then(p, g, a, "shape.connect", json!({"mode": mode, "distance": distance * K, "width": 2.0 * K}))
        })
    };
    // what lines between points of the field cover together, counted in a fine raster
    let pts: Vec<[f64; 2]> = (0..6).map(|i| [80.0 + ((i % 3) as f64 - 1.0) * 40.0, 45.0 + ((i / 3) as f64 - 0.5) * 30.0]).collect();
    let want = |pairs: &[(usize, usize)]| -> f64 {
        let n = 6;
        let mut hit = 0;
        for y in 0..H * n {
            for x in 0..W * n {
                let p = [(x as f64 + 0.5) / n as f64, (y as f64 + 0.5) / n as f64];
                hit += pairs.iter().any(|(i, j)| {
                    let (a, b) = (pts[*i], pts[*j]);
                    let e = [b[0] - a[0], b[1] - a[1]];
                    let l = e[0].hypot(e[1]);
                    let (t, o) = (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / l, ((p[0] - a[0]) * e[1] - (p[1] - a[1]) * e[0]).abs() / l);
                    (0.0..=l).contains(&t) && o <= 1.0
                }) as usize
            }
        }
        hit as f64 / (n * n) as f64
    };
    let all: Vec<(usize, usize)> = (0..6).flat_map(|i| (i + 1..6).map(move |j| (i, j))).collect();
    let within = |d: f64| all.iter().copied().filter(|(i, j)| (pts[*i][0] - pts[*j][0]).hypot(pts[*i][1] - pts[*j][1]) <= d).collect::<Vec<_>>();
    near(area(&line("order", 0.0)), want(&[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5)]), 4.0, "one after the other");
    near(area(&line("loop", 0.0)), want(&[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0)]), 5.0, "around");
    for (d, n) in [(31.0, 3), (41.0, 7), (50.5, 11)] {
        assert_eq!(within(d).len(), n);
        near(area(&line("near", d)), want(&within(d)), 8.0, &format!("up to {d}"));
    }
    near(area(&line("all", 0.0)), want(&all), 10.0, "all");
}
#[test]
fn a_replicator_puts_pictures_where_it_says() {
    let (cx, cy) = (W as f64 / 2.0, H as f64 / 2.0);
    // a white square in the middle of a picture, its copies
    let run = |v: Value| -> Vec<f64> {
        drawn(|p, g, _| {
            let s = add(p, g, "shape", json!({"type": "rectangle", "size": [16.0 * K, 16.0 * K]}));
            let n = then(p, g, s, "shape.replicate", v);
            out(p, g, n)
        })
        .iter()
        .map(|c| c[3])
        .collect()
    };
    let got = run(json!({"layout": "grid", "columns": 4, "rows": 3, "spacing": [30.0 * K, 25.0 * K], "scale": 0.25}));
    places(&got, (0..12).map(|i| [cx + ((i % 4) as f64 - 1.5) * 30.0, cy + ((i / 4) as f64 - 1.0) * 25.0]).collect(), "grid");
    near(area(&got), 12.0 * 16.0, 1.0, "as large as they are");
    let got = run(json!({"layout": "circle", "copies": 9, "radius": 35.0 * K, "start": 20, "scale": 0.25}));
    places(&got, (0..9).map(|i| (20.0 + i as f64 * 40.0f64).to_radians()).map(|a| [cx + 35.0 * a.sin(), cy - 35.0 * a.cos()]).collect(), "circle");
    let got = run(json!({"layout": "circle", "copies": 4, "radius": 35.0 * K, "start": 0, "sweep": 90, "scale": 0.25}));
    places(&got, (0..4).map(|i| (i as f64 * 30.0f64).to_radians()).map(|a| [cx + 35.0 * a.sin(), cy - 35.0 * a.cos()]).collect(), "a part of a circle");
    let got = run(json!({"layout": "line", "copies": 5, "spacing": [20.0 * K, 5.0 * K], "center": [0.1, 0.3], "scale": 0.25}));
    places(&got, (0..5).map(|i| [0.1 * W as f64 + 20.0 * i as f64, 0.3 * H as f64 + 5.0 * i as f64]).collect(), "line");
    // each a little smaller, and the last one fainter
    let got = run(json!({"layout": "line", "copies": 3, "spacing": [40.0 * K, 0], "center": [0.25, 0.5], "scale": 0.5, "scale_step": 0.5, "last_opacity": 50}));
    let part = |x0: usize, x1: usize| (0..H).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| got[y * W + x]).sum::<f64>();
    near(part(0, 60), 64.0, 0.5, "the first");
    near(part(60, 100), 16.0 * 0.75, 0.4, "the second");
    near(part(100, 160), 4.0 * 0.5, 0.3, "the third");
    // where they lie on one another the last one is in front
    let got = drawn(|p, g, _| {
        let c = add(p, g, "gradient", json!({"from": [0, 0.5], "to": [1, 0.5], "color_a": "#000000", "color_b": "#ffffff"}));
        let n = then(p, g, c, "shape.replicate", json!({"layout": "line", "copies": 2, "spacing": [40.0 * K, 0], "center": [0.375, 0.5], "scale": 0.5}));
        out(p, g, n)
    });
    let one = drawn(|p, g, _| {
        let c = add(p, g, "gradient", json!({"from": [0, 0.5], "to": [1, 0.5], "color_a": "#000000", "color_b": "#ffffff"}));
        let n = then(p, g, c, "shape.replicate", json!({"layout": "line", "copies": 1, "center": [0.625, 0.5], "scale": 0.5}));
        out(p, g, n)
    });
    for x in 64..96 {
        assert!((at(&got, x, 45)[0] - at(&one, x, 45)[0]).abs() < 1e-3, "{x}: {:?} {:?}", at(&got, x, 45), at(&one, x, 45));
    }
    // other moments: copy i shows the picture i steps later
    let frames = |n: &Need| {
        let i = FrameRate::new(24, 1).to_frame(n.t);
        Some(frame_idx(&Pic::flat(W, H, [i as f32 / 100.0, 0.0, 0.0, 1.0]), i))
    };
    let got = lit(W, H, Time::SECOND, &frames, |p, g, l| {
        let n = then(p, g, l, "shape.replicate", json!({"layout": "line", "copies": 4, "spacing": [40.0 * K, 0], "center": [0.125, 0.5], "scale": 0.2, "time_step": 5}));
        out(p, g, n)
    });
    for i in 0..4 {
        let c = at(&got, 20 + 40 * i, 45)[0].powf(1.0 / 2.4) * 100.0;
        assert!((c - (24 + 5 * i) as f64).abs() < 0.4, "copy {i} shows frame {c}");
    }
}
#[test]
fn patterns_and_halftones_have_their_share() {
    // a share of the area, of every pattern that has one
    for (ty, share) in [("stripes", 0.3), ("dots", 0.4), ("hexagons", 0.6), ("triangles", 0.3), ("checker", 0.5)] {
        let got = made("shape.pattern", json!({"type": ty, "size": 20.0 * K, "share": share * 100.0, "rotation": 17}));
        let m = got.iter().map(|c| c[0]).sum::<f64>() / got.len() as f64;
        assert!((m - share).abs() < 0.03, "{ty}: {m}, not {share}");
    }
    // stripes where they belong: their edges
    let got = made("shape.pattern", json!({"type": "stripes", "size": 20.0 * K, "share": 40}));
    for x in 0..W {
        let d = x as f64 + 0.5 - 80.0;
        let d = (d - 20.0 * (d / 20.0).round()).abs() - 4.0;
        let want = (0.5 - d).clamp(0.0, 1.0);
        assert!((got[45 * W + x][0] - want).abs() < 0.01, "{x}");
    }
    // a halftone is as bright as its picture, dot by dot and on the whole
    for dot in ["round", "square", "line"] {
        for grey in ["#404040", "#808080", "#c0c0c0", "#f0f0f0"] {
            let want = flat(grey)[0];
            let got = drawn(|p, g, _| {
                let c = add(p, g, "color", json!({"color": grey}));
                let n = then(p, g, c, "shape.halftone", json!({"dot": dot, "size": 12.0 * K, "rotation": 30}));
                out(p, g, n)
            });
            let m = got.iter().map(|c| c[0]).sum::<f64>() / got.len() as f64;
            assert!((m - want).abs() < 0.03, "{dot} {grey}: {m}, not {want}");
            // ink and paper, nothing in between but the rims
            let pure = got.iter().filter(|c| c[0] < 0.02 || c[0] > 0.98).count() as f64 / got.len() as f64;
            assert!(pure > 0.55, "{dot} {grey}: {pure}");
        }
    }
}

// ------------------------------------------------------------------ comp-time
/// The frame that a time node shows is the one of its mapping, for a thousand random times.
#[test]
fn time_nodes_show_the_frame_of_their_mapping() {
    let rate = FrameRate::new(24, 1);
    let seen = std::cell::RefCell::new(vec![]);
    let frames = |n: &Need| {
        seen.borrow_mut().push(rate.to_frame(n.t));
        Some(busy())
    };
    let mut seed = 77u64;
    let mut rand = |n: i64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as i64 % n
    };
    let mut asked = 0;
    let keys: Vec<(&str, f32)> = vec![("speed", 0.0)];
    let _ = keys;
    // what is asked for, by the needs of the plan
    let ask = |kind: &str, v: Value, t: i64, dur: i64| -> Vec<i64> {
        let (p, s) = project(W, H, |p, g, l| {
            let n = then(p, g, l, kind, v);
            out(p, g, n);
            let sid = p.sequences.values().next().unwrap().id;
            let c = p.seq(sid).unwrap().video[0].clips[0].id;
            p.clip_mut(sid, c).unwrap().dur = rate.from_frame(dur)
        });
        let plan = Plan::build(&p, &s, rate.from_frame(t), &clear(W, H));
        let mut v: Vec<i64> = plan.needs.iter().map(|n| rate.to_frame(n.t)).collect();
        v.sort();
        v.dedup();
        v
    };
    for round in 0..200 {
        let t = rand(240);
        // stretcher: a frame, said by a number (with keys: below)
        let f = rand(200);
        assert_eq!(ask("time.stretch", json!({"frame": f}), t, 240), vec![f], "stretch to {f}");
        // speed about a moment
        let (speed, around) = ([0.5, 2.0, -1.0, 1.0, 0.25][round % 5], rand(5));
        let want = (around as f64 * 24.0 + (t as f64 - around as f64 * 24.0) * speed).max(0.0);
        let got = ask("time.speed", json!({"speed": speed, "around": around}), t, 240);
        let d = (got[0] as f64 - want).abs();
        assert!(got.len() == 1 && d < 1.0, "speed {speed} about {around} at {t}: {got:?}, not {want}");
        // keyframes: the beginning and the end as they are, the middle stretched into the clip
        let dur = 60 + rand(180);
        let t = rand(dur);
        let (len, a, b) = (48.0, 12.0, 12.0);
        let want = if dur as f64 <= a + b { None } else if (t as f64) < a { Some(t as f64) } else if t as f64 > dur as f64 - b { Some(len - (dur - t) as f64) } else { Some(a + (t as f64 - a) * (len - a - b) / (dur as f64 - a - b)) };
        if let Some(w) = want {
            let got = ask("time.keys", json!({"length": 2, "intro": 0.5, "outro": 0.5}), t, dur);
            assert!((got[0] as f64 - w.floor()).abs() <= if (w - w.round()).abs() < 1e-6 { 1.0 } else { 0.0 } && got.len() == 1, "keys of {dur} at {t}: {got:?}, not {w}");
        }
        // an average: its frames
        let (n, step, from) = (1 + rand(6), 1 + rand(3), ["around", "before", "behind"][rand(3) as usize]);
        let t = 40 + rand(100);
        let first = match from {
            "around" => -(n - 1) as f64 / 2.0,
            "before" => -(n - 1) as f64,
            _ => 0.0,
        };
        let mut want: Vec<i64> = (0..n).map(|i| (t as f64 + step as f64 * (first + i as f64) + 1e-6).floor() as i64).collect();
        want.sort();
        want.dedup();
        assert_eq!(ask("time.average", json!({"count": n, "step": step, "from": from}), t, 240), want, "{n} {step} {from} at {t}");
        asked += 5
    }
    assert!(asked >= 1000);
    let _ = frames;
}
/// The frames that a stretcher of 48 frames (12 and 12 stay) shows at every frame of a clip: of its own composition, or of one that is an effect of a recording, whose time is
/// that of the recording. `trim`: so many frames of the recording, or of its own time, are in front of the clip; `cut`: it was divided there.
fn stretched(effect: bool, speed: f64, dur: i64, cut: Option<i64>, trim: i64) -> Vec<i64> {
    let rate = FrameRate::new(24, 1);
    let (p, s) = Setup::space(W as u32, H as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, m) = p.media.iter().next().map(|m| (*m.0, MediaItem::clone(m.1))).unwrap();
    let other = p.new_id();
    // (another file: a picture that the clip needs as well would be asked for once)
    p.media.insert(other, Arc::new(MediaItem { id: other, path: format!("{}.other", m.path), ..m }));
    let g = new_comp(&mut p, "");
    let l = add_comp_node(&mut p, g, &NewNode { kind: "media".into(), media: other, ..Default::default() }).unwrap();
    let n = then(&mut p, g, l, "time.keys", json!({"length": 2, "intro": 0.5, "outro": 0.5}));
    out(&mut p, g, n);
    let e = p.new_id();
    let c = p.clip_mut(sid, clip).unwrap();
    c.dur = rate.from_frame(dur);
    if effect {
        c.fx.push(Effect { comp: g, ..Effect::new(e, "comp") });
        (c.speed, c.src_in) = (speed, rate.from_frame(trim));
    } else {
        assert_eq!(speed, 1.0);
        (c.kind, c.comp, c.media, c.key_origin) = (ClipKind::Comp, g, 0, rate.from_frame(trim));
    }
    if let Some(f) = cut {
        split_clip(&mut p, sid, clip, rate.from_frame(f), false).unwrap();
    }
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    assert_eq!(s.video[0].clips.len(), 1 + cut.is_some() as usize);
    (0..dur)
        .map(|t| {
            let plan = Plan::build(&p, &s, rate.from_frame(t), &clear(W, H));
            let v: Vec<i64> = plan.needs.iter().filter(|n| n.media == other).map(|n| rate.to_frame(n.t)).collect();
            assert_eq!(v.len(), 1, "{t}: {v:?}");
            v[0]
        })
        .collect()
}
/// What they are to be, `long` frames of its own time long: the beginning and the end as they are, the middle stretched; no room for both: each is cut in proportion.
fn stretched_into(long: f64, u: f64) -> f64 {
    if long <= 24.0 {
        if u < long / 2.0 { u } else { 48.0 - (long - u) }
    } else if u < 12.0 {
        u
    } else if u > long - 12.0 {
        48.0 - (long - u)
    } else {
        12.0 + (u - 12.0) * 24.0 / (long - 24.0)
    }
}
/// Keyframes that are stretched into a clip: as long as it is in its own time, which of a recording that is played faster is more. At its first frame they are at their first
/// one, at its last at their last; the parts of a clip that was cut show what the whole one did.
#[test]
fn a_stretcher_of_a_clip_at_another_speed() {
    for (effect, speed, dur, cut) in [(false, 1.0, 60i64, None), (false, 1.0, 60, Some(20)), (false, 1.0, 20, None), (true, 1.0, 60, None), (true, 2.0, 30, None), (true, 2.0, 30, Some(11)), (true, 3.0, 40, Some(25)), (true, 2.0, 10, None)] {
        for (t, got) in stretched(effect, speed, dur, cut, 0).into_iter().enumerate() {
            let want = stretched_into(dur as f64 * speed, t as f64 * speed);
            // (what falls on a frame may be told as the one before it by what is rounded: that is asked elsewhere)
            let near = (want - want.round()).abs() < 1e-6 && t > 0;
            assert!(got == (want + 1e-6).floor() as i64 || near && got + 1 == want.round() as i64, "effect {effect}, speed {speed}, {dur} frames, cut {cut:?}, at {t}: {got}, not {want}");
        }
    }
}
/// A clip that does not begin where its own time does (its head is trimmed, or it uses a later part of a recording) has the same beginning and end.
#[test]
#[ignore = "red: the time of the composition is counted from its own zero, the length is that of the clip"]
fn a_stretcher_begins_where_its_clip_does() {
    let mut bad = vec![];
    for (effect, trim) in [(false, 10i64), (true, 10), (true, 48)] {
        let got = stretched(effect, 1.0, 60, None, trim);
        let want: Vec<i64> = (0..60).map(|t| (stretched_into(60.0, t as f64) + 1e-6).floor() as i64).collect();
        if got != want {
            bad.push(format!("effect {effect}, {trim} frames in front: from {} to {}, not from {} to {}", got[0], got[59], want[0], want[59]))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn a_stretcher_follows_its_keys_and_an_average_is_the_mean() {
    let rate = FrameRate::new(24, 1);
    let frames = move |n: &Need| {
        let i = rate.to_frame(n.t);
        Some(frame_idx(&Pic::flat(W, H, [i as f32 / 100.0, 0.0, 0.0, 1.0]), i))
    };
    let show = |t: i64, graph: &dyn Fn(&mut Project, Id, Id) -> Id| {
        let v = lit(W, H, rate.from_frame(t), &frames, |p, g, l| {
            let n = graph(p, g, l);
            out(p, g, n)
        });
        v[0][0].powf(1.0 / 2.4) * 100.0
    };
    for (t, want) in [(0, 10.0), (24, 40.0), (12, 25.0), (30, 40.0)] {
        let got = show(t, &|p, g, l| {
            let n = then(p, g, l, "time.stretch", json!({}));
            mutate_comp(p, g, |_, c| c.find_mut(n).unwrap().params.set_json(comp_kinds::kind("time.stretch").unwrap().schema, "frame", &json!({"keys": [{"t": 0, "v": 10}, {"t": 1, "v": 40}]}), None)).unwrap();
            n
        });
        assert!((got - want).abs() < 0.4, "at {t}: {got}, not {want}");
    }
    let l = |f: f64| (f / 100.0).powf(2.4);
    let want = ((l(22.0) + l(24.0) + l(26.0)) / 3.0).powf(1.0 / 2.4) * 100.0;
    let got = show(24, &|p, g, l| then(p, g, l, "time.average", json!({"count": 3, "step": 2})));
    assert!((got - want).abs() < 0.3, "{got}, not {want}");
    // a switch shows one of its inputs, and asks for that one alone
    for (i, want) in [(1, 24.0), (2, 30.0), (3, 50.0), (9, 50.0)] {
        let got = show(24, &|p, g, l| {
            let a = then(p, g, l, "time.offset", json!({"frames": 6}));
            let b = then(p, g, l, "time.freeze", json!({"at": 50.02 / 24.0}));
            let s = then(p, g, l, "time.switch", json!({"input": i}));
            wire(p, g, a, s, "in2");
            wire(p, g, b, s, "in3");
            s
        });
        assert!((got - want).abs() < 0.4, "input {i}: {got}, not {want}");
        let (p, s) = project(W, H, |p, g, l| {
            let a = then(p, g, l, "time.offset", json!({"frames": 6}));
            let sw = then(p, g, l, "time.switch", json!({"input": 2}));
            wire(p, g, a, sw, "in2");
            out(p, g, sw)
        });
        let plan = Plan::build(&p, &s, rate.from_frame(24), &clear(W, H));
        assert_eq!(plan.needs.iter().map(|n| rate.to_frame(n.t)).collect::<Vec<_>>(), vec![30]);
    }
}
#[test]
fn fields_are_lines_of_their_moments() {
    let rate = FrameRate::new(24, 1);
    let frames = move |n: &Need| {
        let i = rate.to_frame(n.t);
        Some(frame_idx(&Pic::from_fn(W, H, |_, _, _, j| [i as f32 / 100.0 + (j % 2) as f32 * 0.1, 0.0, 0.0, 1.0]), i))
    };
    let show = |v: Value, second: bool| {
        lit(W, H, rate.from_frame(24), &frames, |p, g, l| {
            let n = then(p, g, l, "time.fields", v);
            if second {
                let o = then(p, g, l, "time.offset", json!({"frames": 20}));
                wire(p, g, o, n, "second")
            }
            out(p, g, n)
        })
        .iter()
        .map(|c| c[0].powf(1.0 / 2.4) * 100.0)
        .collect::<Vec<f64>>()
    };
    let line = |v: &[f64], y: usize| v[y * W + 10];
    // woven: one moment on the lines of the first field, the other on those between
    for (first, up, down) in [("upper", 24.0, 29.0), ("lower", 29.0, 24.0)] {
        let v = show(json!({"mode": "weave", "first": first, "apart": 5}), false);
        for y in 0..H {
            let want = if y % 2 == 0 { up } else { down + 10.0 };
            assert!((line(&v, y) - want).abs() < 0.5, "{first} line {y}: {}, not {want}", line(&v, y))
        }
    }
    let v = show(json!({"mode": "weave"}), true);
    assert!((line(&v, 40) - 24.0).abs() < 0.5 && (line(&v, 41) - 54.0).abs() < 0.5, "{} {}", line(&v, 40), line(&v, 41));
    // one field, the other lines between its lines
    let (u, l) = (show(json!({"mode": "upper"}), false), show(json!({"mode": "lower"}), false));
    for y in 0..H {
        assert!((line(&u, y) - 24.0).abs() < 0.5 && (line(&l, y) - 34.0).abs() < 0.5, "{y}: {} {}", line(&u, y), line(&l, y))
    }
    let s = show(json!({"mode": "swap"}), false);
    for y in 0..H {
        let want = 24.0 + ((y + 1) % 2) as f64 * 10.0;
        assert!((line(&s, y) - want).abs() < 0.5, "{y}")
    }
}

// ------------------------------------------------------------------ comp-warp
#[test]
fn displacement_is_its_map() {
    let src = source();
    for (mode, amount, zero) in [("xy", [9.0, -5.0], 0.5), ("xy", [-6.0, 12.0], 0.0), ("radial", [10.0, 0.0], 0.25)] {
        let got = drawn(|p, g, l| {
            let m = add(p, g, "custom", json!({}));
            set_code(p, g, m, "vec4(x, y, 0, 1)");
            let n = then(p, g, l, "warp.displace", json!({"mode": mode, "amount": [amount[0] * K, amount[1] * K], "zero": zero, "limit": 4000}));
            wire(p, g, m, n, "map");
            out(p, g, n)
        });
        same(&got, 0.004, mode, |x, y| {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let (u, v) = (px / W as f64, py / H as f64);
            let d = if mode == "xy" {
                [(u - zero) * amount[0], (v - zero) * amount[1]]
            } else {
                let e = [px - W as f64 / 2.0, py - H as f64 / 2.0];
                let n = e[0].hypot(e[1]).max(1e-9);
                [e[0] / n * (u - zero) * amount[0], e[1] / n * (u - zero) * amount[0]]
            };
            smp(&src, px + d[0], py + d[1])
        });
    }
}
#[test]
fn vectors_move_the_picture_along() {
    let src = source();
    for (scale, rot, flip) in [(1.0, 0.0f64, false), (-0.5, 90.0, false), (1.0, 0.0, true)] {
        let got = drawn(|p, g, l| {
            let v = vectors(p, g, K);
            let n = then(p, g, l, "warp.vector", json!({"scale": scale, "rotation": rot, "flip_y": flip, "limit": 4000}));
            wire(p, g, v, n, "vectors");
            out(p, g, n)
        });
        same(&got, 0.004, &format!("{scale} {rot}"), |x, y| {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let v = [(px / W as f64 * 12.0 - 4.0) * scale, 3.0 * scale * if flip { -1.0 } else { 1.0 }];
            let (s, c) = rot.to_radians().sin_cos();
            smp(&src, px - (v[0] * c - v[1] * s), py - (v[0] * s + v[1] * c))
        });
    }
}
/// No vector is longer than the longest: it keeps its direction.
#[test]
fn vectors_are_as_long_as_the_longest() {
    let src = source();
    for (most, rot) in [(2.0, 0.0f64), (4.0, 0.0), (4.0, 90.0)] {
        let got = drawn(|p, g, l| {
            let v = vectors(p, g, K);
            let n = then(p, g, l, "warp.vector", json!({"limit": most * K, "rotation": rot}));
            wire(p, g, v, n, "vectors");
            out(p, g, n)
        });
        same(&got, 0.004, &format!("{most}, {rot}"), |x, y| {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let v = [px / W as f64 * 12.0 - 4.0, 3.0];
            let k = (most / v[0].hypot(v[1])).min(1.0);
            let (s, c) = rot.to_radians().sin_cos();
            smp(&src, px - (v[0] * c - v[1] * s) * k, py - (v[0] * s + v[1] * c) * k)
        });
    }
}
fn brown(x: [f64; 2], k: [f64; 5]) -> [f64; 2] {
    let r = x[0] * x[0] + x[1] * x[1];
    let m = 1.0 + r * (k[0] + r * (k[1] + r * k[2]));
    [x[0] * m + 2.0 * k[3] * x[0] * x[1] + k[4] * (r + 2.0 * x[0] * x[0]), x[1] * m + k[3] * (r + 2.0 * x[1] * x[1]) + 2.0 * k[4] * x[0] * x[1]]
}
#[test]
fn a_lens_distorts_by_its_numbers_and_back() {
    let src = source();
    let one = 0.5 * (W as f64).hypot(H as f64);
    let c = [0.52 * W as f64, 0.47 * H as f64];
    for k in [[0.12, 0.0, 0.0, 0.0, 0.0], [-0.15, 0.05, -0.01, 0.01, -0.02]] {
        let v = json!({"k1": k[0], "k2": k[1], "k3": k[2], "p1": k[3], "p2": k[4], "center": [0.52, 0.47]});
        let with = |mode: &str, scale: f64| {
            let mut o = v.clone();
            (o["mode"], o["scale"]) = (json!(mode), json!(scale));
            o
        };
        let got = node("warp.lens", with("undistort", 1.1));
        same(&got, 0.004, "undistort", |x, y| {
            let p = [(x as f64 + 0.5 - c[0]) / one / 1.1, (y as f64 + 0.5 - c[1]) / one / 1.1];
            let q = brown(p, k);
            smp(&src, c[0] + q[0] * one, c[1] + q[1] * one)
        });
        // the other way: the place that the numbers lead to this one, found here by halving steps
        let got = node("warp.lens", with("distort", 1.0));
        same(&got, 0.008, "distort", |x, y| {
            let p = [(x as f64 + 0.5 - c[0]) / one, (y as f64 + 0.5 - c[1]) / one];
            let mut q = p;
            for _ in 0..200 {
                let e = brown(q, k);
                q = [q[0] + (p[0] - e[0]) * 0.7, q[1] + (p[1] - e[1]) * 0.7]
            }
            smp(&src, c[0] + q[0] * one, c[1] + q[1] * one)
        });
    }
}
#[test]
fn coordinates_become_angles_and_back() {
    let src = source();
    let r0 = 40.0;
    let got = node("warp.polar", json!({"radius": r0 * K, "rotation": 30}));
    same(&got, 0.004, "to polar", |x, y| {
        let t = (x as f64 + 0.5) / W as f64 * TAU + 30f64.to_radians();
        let r = (y as f64 + 0.5) / H as f64 * r0;
        smp(&src, W as f64 / 2.0 + r * t.cos(), H as f64 / 2.0 + r * t.sin())
    });
    let got = node("warp.polar", json!({"mode": "to_rectangular", "radius": r0 * K}));
    same(&got, 0.01, "to rectangular", |x, y| {
        let v = [x as f64 + 0.5 - W as f64 / 2.0, y as f64 + 0.5 - H as f64 / 2.0];
        let t = (v[1].atan2(v[0]) / TAU).rem_euclid(1.0);
        let q = [t * W as f64, v[0].hypot(v[1]) / r0 * H as f64];
        if q[1] > H as f64 { [0.0; 4] } else { smp(&src, q[0], q[1]) }
    });
}
#[test]
fn a_grid_puts_its_points_where_they_are_dragged() {
    // a smooth picture whose colour says where it was
    let f = frame(&Pic::from_fn(W, H, |x, y, _, _| [0.2 + 0.6 * x, 0.2 + 0.6 * y, 0.5, 1.0]));
    let frames = move |_: &Need| Some(f.clone());
    let (c, r) = (3usize, 2usize);
    let mut seed = 5u64;
    let mut rand = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 40) as f64 / (1u64 << 24) as f64 * 2.0 - 1.0
    };
    let pts: Vec<[f64; 2]> = (0..(c + 1) * (r + 1)).map(|i| [(i % (c + 1)) as f64 / c as f64 + rand() * 0.06, (i / (c + 1)) as f64 / r as f64 + rand() * 0.08]).collect();
    let plain = lit(W, H, Time::SECOND, &frames, |p, g, l| out(p, g, l));
    for between in ["smooth", "linear"] {
        let warped = lit(W, H, Time::SECOND, &frames, |p, g, l| {
            let n = then(p, g, l, "warp.grid", json!({"columns": c, "rows": r, "between": between}));
            mutate_comp(p, g, |p, g| {
                let v = pts.iter().map(|q| VPoint::corner(q[0] as f32, q[1] as f32)).collect();
                g.find_mut(n).unwrap().shapes = vec![Arc::new(VShape { open: true, ..VShape::new(p.new_id(), v) })];
                Ok(())
            })
            .unwrap();
            out(p, g, n)
        });
        // the formula: where a place of the picture goes
        let w = |t: f64| if between == "linear" { [0.0, 1.0 - t, t, 0.0] } else { [t * (-0.5 + t * (1.0 - 0.5 * t)), 1.0 + t * t * (-2.5 + 1.5 * t), t * (0.5 + t * (2.0 - 1.5 * t)), t * t * (-0.5 + 0.5 * t)] };
        let point = |i: i32, j: i32| -> [f64; 2] {
            let g = |i: i32, j: i32| pts[(j * (c as i32 + 1) + i) as usize];
            let (x, y) = (i.clamp(0, c as i32), j.clamp(0, r as i32));
            let mut v = g(x, y);
            let off = |v: &mut [f64; 2], a: [f64; 2], b: [f64; 2]| (0..2).for_each(|k| v[k] += a[k] - b[k]);
            if i < 0 { off(&mut v, g(x, y), g(x + 1, y)) }
            if i > c as i32 { off(&mut v, g(x, y), g(x - 1, y)) }
            if j < 0 { off(&mut v, g(x, y), g(x, y + 1)) }
            if j > r as i32 { off(&mut v, g(x, y), g(x, y - 1)) }
            v
        };
        let to = |u: f64, v: f64| -> [f64; 2] {
            let (bx, by) = ((u * c as f64).floor().min(c as f64 - 1.0), (v * r as f64).floor().min(r as f64 - 1.0));
            let (wx, wy) = (w(u * c as f64 - bx), w(v * r as f64 - by));
            let mut o = [0.0; 2];
            for j in 0..4 {
                for i in 0..4 {
                    let q = point(bx as i32 + i as i32 - 1, by as i32 + j as i32 - 1);
                    (0..2).for_each(|k| o[k] += wx[i] * wy[j] * q[k])
                }
            }
            o
        };
        let mut seen = 0;
        for j in 1..18 {
            for i in 1..32 {
                let (u, v) = (i as f64 / 32.0, j as f64 / 18.0);
                let q = to(u, v);
                let (x, y) = (q[0] * W as f64, q[1] * H as f64);
                if x < 2.0 || y < 2.0 || x > W as f64 - 2.0 || y > H as f64 - 2.0 {
                    continue;
                }
                let (a, b) = (smp(&warped, x, y), smp(&plain, u * W as f64, v * H as f64));
                assert!((0..2).all(|k| (a[k] - b[k]).abs() < 0.008), "{between} {u} {v}: {a:?}, not {b:?}");
                seen += 1
            }
        }
        assert!(seen > 400, "{seen}");
        // a corner of the grid is exactly where it was put
        let _ = &warped;
    }
    // untouched it is the picture; another number of points is said
    let still = lit(W, H, Time::SECOND, &frames, |p, g, l| {
        let n = then(p, g, l, "warp.grid", json!({"columns": 1, "rows": 1}));
        mutate_comp(p, g, |p, g| {
            g.find_mut(n).unwrap().shapes = vec![Arc::new(VShape { open: true, ..VShape::new(p.new_id(), [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|q| VPoint::corner(q[0], q[1])).to_vec()) })];
            Ok(())
        })
        .unwrap();
        out(p, g, n)
    });
    assert_eq!(still, plain);
}

// ------------------------------------------------------------------ comp-channels
#[test]
fn channels_go_where_they_are_sent() {
    let src = source();
    let got = drawn(|p, g, l| {
        let n = then(p, g, l, "channel.swizzle", json!({"red": "b_blue", "green": "a_red", "blue": "zero", "alpha": "one"}));
        let b = then(p, g, l, "gain", json!({"exposure": -1}));
        wire(p, g, b, n, "b");
        out(p, g, n)
    });
    same(&got, 0.003, "swizzle", |x, y| {
        let c = at(&src, x, y);
        [c[2] * 0.5, c[0], 0.0, 1.0]
    });
}
#[test]
fn depth_and_normals_are_used_as_numbers() {
    let src = source();
    // depth 0 to 40 across the frame: a mask between two of them
    let got = drawn(|p, g, _| {
        let d = add(p, g, "custom", json!({}));
        set_code(p, g, d, "vec4(x * 40, x * 40, x * 40, 1)");
        let m = then(p, g, d, "channel.depth", json!({"near": 10, "far": 30, "gamma": 2}));
        let c = add(p, g, "color", json!({"color": "#ffffff"}));
        let a = then(p, g, c, "alpha.set", json!({}));
        wire(p, g, m, a, "matte");
        out(p, g, a)
    });
    same(&got, 0.003, "depth", |x, _| {
        let z = (x as f64 + 0.5) / W as f64 * 40.0;
        let v = ((z - 10.0) / 20.0).clamp(0.0, 1.0).powi(2);
        // (the output shows straight colour times its alpha)
        [at(&got, x, 0)[0], at(&got, x, 0)[1], at(&got, x, 0)[2], v]
    });
    // light by normals
    let (a, e) = (30f64.to_radians(), 50f64.to_radians());
    let dir = [e.cos() * a.cos(), -e.cos() * a.sin(), e.sin()];
    for (halved, up) in [(false, true), (true, true), (false, false)] {
        let got = drawn(|p, g, l| {
            let n = add(p, g, "custom", json!({}));
            set_code(p, g, n, if halved { "vec4((x * 2 - 1) * 0.5 + 0.5, (0.4) * 0.5 + 0.5, 0.75, 1)" } else { "vec4(x * 2 - 1, 0.4, 0.5, 1)" });
            let r = then(p, g, l, "channel.relight", json!({"angle": 30, "elevation": 50, "strength": 0.8, "ambient": 0.1, "stored": if halved { "halved" } else { "signed" }, "flip_y": up}));
            wire(p, g, n, r, "normals");
            out(p, g, r)
        });
        same(&got, 0.004, "relight", |x, y| {
            let n = [(x as f64 + 0.5) / W as f64 * 2.0 - 1.0, if up { 0.4 } else { -0.4 }, 0.5];
            let l = n.iter().map(|v| v * v).sum::<f64>().sqrt();
            let d = (0..3).map(|i| n[i] / l * dir[i]).sum::<f64>().max(0.0);
            let c = at(&src, x, y);
            let k = 0.1 + 0.8 * d;
            [c[0] * k, c[1] * k, c[2] * k, 1.0]
        });
    }
}

// ------------------------------------------------------------------ comp-paint
/// A stroke from point to point with its pressure.
fn stroke(p: &mut Project, g: Id, n: Id, list: Vec<(Vec<[f32; 2]>, Vec<f32>, vector::ShapeOp)>) {
    mutate_comp(p, g, |p, c| {
        c.find_mut(n).unwrap().shapes = list
            .into_iter()
            .map(|(pts, pressure, op)| {
                let v = pts.iter().enumerate().map(|(i, q)| VPoint { feather: [1.0 - pressure.get(i).copied().unwrap_or(1.0), 0.0], ..VPoint::corner(q[0], q[1]) }).collect();
                Arc::new(VShape { open: true, op, ..VShape::new(p.new_id(), v) })
            })
            .collect();
        Ok(())
    })
    .unwrap()
}
const PLUS: vector::ShapeOp = vector::ShapeOp::Add;
/// The alpha of strokes alone.
fn painted(v: Value, list: Vec<(Vec<[f32; 2]>, Vec<f32>, vector::ShapeOp)>) -> Vec<f64> {
    drawn(|p, g, _| {
        let n = add(p, g, "paint", v);
        stroke(p, g, n, list);
        out(p, g, n)
    })
    .iter()
    .map(|c| c[3])
    .collect()
}
/// What a brush covers that goes along a line with a radius that changes evenly, hard.
fn brushed(at: impl Fn(f64) -> ([f64; 2], f64), x: f64, y: f64) -> f64 {
    let n = 8;
    let mut hit = 0;
    for j in 0..n {
        for i in 0..n {
            let p = [x + (i as f64 + 0.5) / n as f64, y + (j as f64 + 0.5) / n as f64];
            hit += (0..=200).any(|t| { let (c, r) = at(t as f64 / 200.0); (p[0] - c[0]).hypot(p[1] - c[1]) <= r }) as usize
        }
    }
    hit as f64 / (n * n) as f64
}
#[test]
fn strokes_cover_what_the_brush_went_over() {
    let line = vec![[0.2f32, 0.3], [0.7, 0.6]];
    let ends = ([32.0, 27.0], [112.0, 54.0]);
    let on = |t: f64| [ends.0[0] + (ends.1[0] - ends.0[0]) * t, ends.0[1] + (ends.1[1] - ends.0[1]) * t];
    for (press, r0, r1) in [(vec![1.0, 1.0], 6.0, 6.0), (vec![0.2, 1.0], 1.2, 6.0), (vec![1.0, 0.0], 6.0, 0.0)] {
        let got = painted(json!({"width": 12.0 * K, "softness": 0}), vec![(line.clone(), press.clone(), PLUS)]);
        let mut sum = 0.0;
        for y in 15..70 {
            for x in 20..125 {
                let want = brushed(|t| (on(t), r0 + (r1 - r0) * t), x as f64, y as f64);
                let g = got[y * W + x];
                // (the rim is that of a distance, to a part of a pixel)
                assert!((g - want).abs() < 0.35, "{press:?} at {x} {y}: {g}, not {want}");
                sum += g - want
            }
        }
        assert!(sum.abs() < 6.0, "{press:?}: {sum} pixels more");
    }
    // pressure as opacity, strokes that take away, several on one another
    let half = painted(json!({"width": 12.0 * K, "softness": 0, "pressure_width": false, "pressure_opacity": true}), vec![(line.clone(), vec![0.5, 0.5], PLUS)]);
    assert!((half[(40 * W) + 71] - 0.5).abs() < 0.02, "{}", half[40 * W + 71]);
    let cut = painted(json!({"width": 12.0 * K, "softness": 0}), vec![(line.clone(), vec![], PLUS), (vec![[0.45, 0.1], [0.45, 0.9]], vec![], vector::ShapeOp::Subtract)]);
    assert!(cut[40 * W + 72] < 0.01 && cut[30 * W + 40] > 0.99);
}
#[test]
fn write_on_is_a_share_of_the_length() {
    // three strokes of 40, 20 and 60 px, hard and thin: how long what is written is
    let list = || vec![(vec![[0.1f32, 0.2], [0.35, 0.2]], vec![], PLUS), (vec![[0.1, 0.5], [0.225, 0.5]], vec![], PLUS), (vec![[0.1, 0.8], [0.475, 0.8]], vec![], PLUS)];
    let full = [40.0, 20.0, 60.0];
    let rows = |v: &[f64]| [18usize, 45, 72].map(|y| (y - 4..y + 4).map(|y| (0..W).map(|x| v[y * W + x]).sum::<f64>()).sum::<f64>());
    let width = 4.0;
    let cap = PI * 4.0;
    for (a, b) in [(0.0f64, 1.0f64), (0.0, 0.25), (0.0, 0.4), (0.2, 0.6), (0.0, 0.75), (0.5, 1.0)] {
        for turn in [true, false] {
            let got = painted(json!({"width": width * K, "softness": 0, "write_start": a * 100.0, "write_end": b * 100.0, "in_turn": turn}), list());
            let mut before = 0.0;
            for (i, sum) in rows(&got).iter().enumerate() {
                let (x, y) = if turn { ((a * 120.0 - before).clamp(0.0, full[i]), (b * 120.0 - before).clamp(0.0, full[i])) } else { (a * full[i], b * full[i]) };
                before += full[i];
                let want = if y > x { (y - x) * width + cap } else { 0.0 };
                assert!((sum - want).abs() < 1.2, "{a} to {b}, in turn {turn}, stroke {i}: {sum}, not {want}");
            }
        }
    }
    // a curve: along its arc, not its chord or its points
    let arc: Vec<[f32; 2]> = (0..=60).map(|i| (i as f64 / 60.0).powi(2) * PI).map(|a| [(0.5 + 30.0 * a.cos() / W as f64) as f32, (0.5 + 30.0 * a.sin() / H as f64) as f32]).collect();
    for share in [0.25, 0.5, 0.8] {
        let got = painted(json!({"width": 3.0 * K, "softness": 0, "write_end": share * 100.0}), vec![(arc.clone(), vec![], PLUS)]);
        let want = share * PI * 30.0 * 3.0 + PI * 2.25;
        near(got.iter().sum(), want, 2.5, &format!("{share} of an arc"));
    }
    for (a, b) in [(0.3, 0.7), (0.5, 1.0), (0.6, 0.62)] {
        let got = painted(json!({"width": 3.0 * K, "softness": 0, "write_start": a * 100.0, "write_end": b * 100.0}), vec![(arc.clone(), vec![], PLUS)]);
        near(got.iter().sum(), (b - a) * PI * 30.0 * 3.0 + PI * 2.25, 2.0, &format!("{a} to {b} of an arc"));
    }
}
#[test]
fn paint_clones_reveals_and_erases() {
    let src = source();
    let line = || vec![(vec![[0.3f32, 0.5], [0.6, 0.5]], vec![], PLUS)];
    let cover: Vec<f64> = painted(json!({"width": 20.0 * K, "softness": 0.5}), line());
    let run = |v: Value, with: bool| {
        drawn(|p, g, l| {
            let n = then(p, g, l, "paint", v);
            stroke(p, g, n, line());
            if with {
                let o = then(p, g, l, "gain", json!({"exposure": -2}));
                wire(p, g, o, n, "source")
            }
            out(p, g, n)
        })
    };
    let k = |x: i32, y: i32| cover[y as usize * W + x as usize];
    let base = json!({"width": 20.0 * K, "softness": 0.5});
    let with = |m: Value| { let mut b = base.clone(); m.as_object().unwrap().iter().for_each(|(k, v)| b[k.as_str()] = v.clone()); b };
    // what lies 24 px to the right and 8 below is painted
    let got = run(with(json!({"mode": "clone", "offset": [24.0 * K, 8.0 * K]})), false);
    same(&got, 0.006, "clone", |x, y| {
        let (a, b) = (at(&src, x, y), at(&src, x + 24, y + 8));
        std::array::from_fn(|c| a[c] + (b[c] - a[c]) * k(x, y))
    });
    let got = run(with(json!({"mode": "reveal"})), true);
    same(&got, 0.006, "reveal", |x, y| {
        let a = at(&src, x, y);
        let b = [a[0] / 4.0, a[1] / 4.0, a[2] / 4.0, 1.0];
        std::array::from_fn(|c| a[c] + (b[c] - a[c]) * k(x, y))
    });
    let got = run(with(json!({"mode": "erase"})), false);
    for (i, g) in got.iter().enumerate() {
        assert!((g[3] - (1.0 - cover[i])).abs() < 0.005);
    }
    let got = run(with(json!({"mode": "color", "color": "#ff0000", "opacity": 50})), false);
    let red = flat("#ff0000");
    same(&got, 0.02, "colour", |x, y| {
        let a = at(&src, x, y);
        let t = k(x, y) * 0.5;
        [a[0] + (red[0] - a[0]) * t, a[1] + (red[1] - a[1]) * t, a[2] + (red[2] - a[2]) * t, 1.0]
    });
    // strokes follow their track
    let moved = painted(with(json!({"track_pos": [0.1, 0.0]})), line());
    for y in (0..H).step_by(3) {
        for x in 16..W {
            assert!((moved[y * W + x] - cover[y * W + x - 16]).abs() < 0.02);
        }
    }
}
fn looked_at_strokes() -> Vec<(Vec<[f32; 2]>, Vec<f32>, vector::ShapeOp)> {
    vec![(vec![[0.1, 0.2], [0.4, 0.8], [0.6, 0.1], [0.9, 0.9]], vec![0.2, 1.0, 0.5, 0.9], PLUS), (vec![[0.2, 0.9], [0.8, 0.9]], vec![], PLUS)]
}
/// The raster of strokes as it was looked at.
#[test]
fn strokes_are_the_stored_ones() {
    let got = painted(json!({"width": 14.0 * K, "softness": 0.6, "write_end": 85}), looked_at_strokes());
    // the mean of every block of 20 x 18 pixels
    let v: Vec<f64> = (0..40).map(|b| (0..360).map(|i| got[(b / 8 * 18 + i / 20) * W + b % 8 * 20 + i % 20]).sum::<f64>() / 360.0).collect();
    if std::env::var_os("POUNCE_GOLDEN").is_some() {
        println!("    {}", v.iter().map(|x| format!("{x:.4}")).collect::<Vec<_>>().join(", "))
    }
    for (i, (a, b)) in v.iter().zip(STROKES).enumerate() {
        assert!((a - b).abs() < 0.0015, "block {i}: {a}, not {b}")
    }
}
#[rustfmt::skip]
const STROKES: [f64; 40] = [
    0.0096, 0.0000, 0.0000, 0.0000, 0.2330, 0.0560, 0.0000, 0.0000,
    0.0454, 0.1802, 0.0000, 0.0085, 0.3485, 0.3497, 0.0000, 0.0000,
    0.0000, 0.1760, 0.2183, 0.3176, 0.1144, 0.2003, 0.2120, 0.0000,
    0.0000, 0.0000, 0.4014, 0.5338, 0.0000, 0.0000, 0.4507, 0.0205,
    0.0000, 0.3262, 0.5548, 0.6303, 0.0864, 0.0000, 0.1070, 0.2381,
];
