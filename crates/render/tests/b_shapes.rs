//! Shape layers against coverage worked out here, pixel by pixel (title-shapes): every kind with fill, stroke, dash, trim and the operations between paths, as a
//! preview and at the size of the timeline, in SDR and HDR.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::vector::{self, ShapeOp, VPoint, VShape};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

const W: u32 = 480;
const H: u32 = 270;
/// px@1080 -> output px
const K: f64 = H as f64 / 1080.0;
type P = [f64; 2];

/// One shape on nothing.
fn shape(v: Value, paths: Vec<VShape>, size: (u32, u32), output: &str) -> Pic {
    let (p, s) = Setup::new(size.0, size.1).build();
    let mut p = Project::clone(&p);
    p.color.output = output.into();
    if output != "rec709" {
        p.color.peak_nits = 1000.0
    }
    let (sid, clip) = (s.id, s.video[0].clips[0].id);
    let (_, comp) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let mut params = ParamSet::default();
    let k = comp_kinds::kind("shape").unwrap();
    for (id, x) in v.as_object().unwrap() {
        params.set_json(k.schema, id, x, None).unwrap()
    }
    let n = add_comp_node(&mut p, comp, &NewNode { kind: "shape".into(), params, ..Default::default() }).unwrap();
    mutate_comp(&mut p, comp, |p, c| {
        let mut l = vec![];
        for mut s in paths.clone() {
            s.id = p.new_id();
            l.push(Arc::new(s))
        }
        c.find_mut(n).unwrap().shapes = l;
        Ok(())
    })
    .unwrap();
    connect_comp_nodes(&mut p, comp, n, 0, 0).unwrap();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    render_at(&p, &s, Time::SECOND, &RenderOpts { transparent: true, ..opts(W, H) }, &|_: &Need| None)
}
/// Mean and worst difference of coverage from what a place is inside of (frame pixels of 1080 lines about the middle of the frame).
fn against(v: Value, paths: Vec<VShape>, what: &str, inside: impl Fn(f64, f64) -> bool + Sync) {
    for (size, output) in [((W, H), "rec709"), ((W * 2, H * 2), "rec709"), ((W, H), "pq")] {
        let p = shape(v.clone(), paths.clone(), size, output);
        let want = Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
            let n = (0..100)
                .filter(|s| {
                    let (x, y) = (i as f64 + ((s % 10) as f64 + 0.5) / 10.0, j as f64 + ((s / 10) as f64 + 0.5) / 10.0);
                    inside((x - W as f64 * 0.5) / K, (y - H as f64 * 0.5) / K)
                })
                .count();
            [n as f32 / 100.0; 4]
        });
        let (mut sum, mut worst, mut on, mut at) = (0.0f64, 0.0f64, 0.0f64, 0);
        for (i, (a, b)) in p.px.iter().zip(&want.px).enumerate() {
            let d = (a[3] as f64 - b[3] as f64).abs();
            if d > worst {
                (worst, at) = (d, i)
            }
            (sum, on) = (sum + d, on + b[3] as f64)
        }
        println!("{what} {output} {}: off {:.5} of its area, {worst:.3} at the worst, {},{}", size.0, sum / on, at % W as usize, at / W as usize);
        assert!(on > 50.0 && sum / on < 0.012 && worst < 0.16, "{what} {output} {}: {:.4} of its area, {worst:.3} at {},{}: {} not {}", size.0, sum / on, at % W as usize, at / W as usize, p.px[at][3], want.px[at][3]);
        // the colour is that of the fill (white) wherever there is any
        assert!(p.px.iter().filter(|c| c[3] > 0.02).all(|c| (c[0] / c[3] - c[1] / c[3]).abs() < 0.02), "{what}: one colour");
    }
}
fn polygon(v: &[P], p: P) -> bool {
    let mut odd = false;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd
        }
    }
    odd
}
fn corners(n: usize, w: f64, h: f64, inner: f64) -> Vec<P> {
    let m = if inner < 1.0 { 2 * n } else { n };
    (0..m)
        .map(|i| {
            let a = TAU * i as f64 / m as f64;
            let k = if inner < 1.0 && i % 2 == 1 { inner } else { 1.0 };
            [a.sin() * w * 0.5 * k, -a.cos() * h * 0.5 * k]
        })
        .collect()
}
fn turned(x: f64, y: f64, deg: f64) -> P {
    let (s, c) = deg.to_radians().sin_cos();
    [x * c + y * s, -x * s + y * c]
}
/// Distance from a line from a to b, and how far along it is (0..1).
fn near(a: P, b: P, p: P) -> (f64, f64) {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = (d[0] * q[0] + d[1] * q[1]) / (d[0] * d[0] + d[1] * d[1]);
    let c = t.clamp(0.0, 1.0);
    ((q[0] - d[0] * c).hypot(q[1] - d[1] * c), t)
}
/// Signed distance from a rounded rectangle.
fn rect(x: f64, y: f64, w: f64, h: f64, r: f64) -> f64 {
    let q = [x.abs() - 0.5 * w + r, y.abs() - 0.5 * h + r];
    q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - r
}
#[test]
fn filled_shapes_are_their_geometry() {
    against(json!({"type": "rectangle", "size": [700, 400]}), vec![], "rectangle", |x, y| x.abs() < 350.0 && y.abs() < 200.0);
    against(json!({"type": "rectangle", "size": [700, 400], "radius": 90, "rotation": 25}), vec![], "rounded, turned", |x, y| {
        let [x, y] = turned(x, y, 25.0);
        rect(x, y, 700.0, 400.0, 90.0) < 0.0
    });
    against(json!({"type": "ellipse", "size": [800, 420], "rotation": -40, "scale": 1.1}), vec![], "ellipse", |x, y| {
        let [x, y] = turned(x, y, -40.0);
        (x / 440.0).hypot(y / 231.0) < 1.0
    });
    let hex = corners(6, 700.0, 600.0, 1.0);
    against(json!({"type": "polygon", "sides": 6, "size": [700, 600]}), vec![], "hexagon", |x, y| polygon(&hex, [x, y]));
    let star = corners(5, 700.0, 700.0, 0.4);
    against(json!({"type": "star", "sides": 5, "inner": 40, "size": [700, 700], "rotation": 12}), vec![], "star", |x, y| polygon(&star, turned(x, y, 12.0)));
    against(json!({"type": "ellipse", "size": [300, 300], "center": [0.3, 0.6]}), vec![], "where it is put", |x, y| (x + 0.2 * 1920.0).hypot(y - 0.1 * 1080.0) < 150.0);
}
#[test]
fn strokes_dashes_and_trims_are_where_they_belong() {
    let base = |v: Value| {
        let mut b = json!({"fill": false, "stroke": true, "stroke_width": 40});
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        b
    };
    for (side, lo, hi) in [("center", -20.0, 20.0), ("inside", -40.0, 0.0), ("outside", 0.0, 40.0)] {
        against(base(json!({"type": "rectangle", "size": [700, 400], "radius": 100, "stroke_side": side, "join": "round"})), vec![], side, |x, y| {
            let d = rect(x, y, 700.0, 400.0, 100.0);
            d > lo && d < hi
        });
    }
    against(base(json!({"type": "ellipse", "size": [600, 600]})), vec![], "ring", |x, y| (x.hypot(y) - 300.0).abs() < 20.0);
    // corners: mitred, round, cut off
    for join in ["miter", "round", "bevel"] {
        against(base(json!({"type": "rectangle", "size": [700, 400], "join": join})), vec![], join, |x, y| {
            let (ax, ay) = (x.abs() - 350.0, y.abs() - 200.0);
            let hole = ax < -20.0 && ay < -20.0;
            !hole
                && match join {
                    "miter" => ax < 20.0 && ay < 20.0,
                    "round" => ax.max(0.0).hypot(ay.max(0.0)) < 20.0,
                    _ => ax < 20.0 && ay < 20.0 && ax + ay < 20.0,
                }
        });
    }
    // lines with their ends
    let (a, b) = ([-400.0, 0.0], [400.0, 0.0]);
    for cap in ["butt", "round", "square"] {
        against(json!({"type": "line", "size": [800, 0], "stroke_width": 60, "cap": cap, "rotation": 20}), vec![], cap, |x, y| {
            let [x, y] = turned(x, y, 20.0);
            match cap {
                "butt" => x.abs() < 400.0 && y.abs() < 30.0,
                "round" => near(a, b, [x, y]).0 < 30.0,
                _ => x.abs() < 430.0 && y.abs() < 30.0,
            }
        });
    }
    // an arrow: its line, and a head of the size it is given on either end
    against(json!({"type": "arrow", "size": [800, 0], "stroke_width": 30, "head": 120, "heads": "both"}), vec![], "arrow", |x, y| {
        // as long as it says about the end of the line, 1.1 times as wide
        let head = |x: f64| x > 340.0 && x < 460.0 && y.abs() < (460.0 - x) * 0.55;
        (x.abs() < 400.0 && y.abs() < 15.0) || head(x) || head(-x)
    });
    // dashes are as long as they say, with their gaps, moved by the offset
    against(json!({"type": "line", "size": [800, 0], "stroke_width": 40, "dash": 100, "gap": 60, "dash_offset": 30}), vec![], "dashes", |x, y| {
        y.abs() < 20.0 && x.abs() < 400.0 && (x + 400.0 + 30.0).rem_euclid(160.0) < 100.0
    });
    against(base(json!({"type": "ellipse", "size": [600, 600], "dash": 94.2478, "gap": 62.8319})), vec![], "dashes of a ring", |x, y| {
        let t = y.atan2(x).rem_euclid(TAU) * 300.0;
        (x.hypot(y) - 300.0).abs() < 20.0 && t.rem_euclid(PI * 50.0) < PI * 30.0
    });
    // a trimmed path is the part of its length that is asked for
    against(json!({"type": "line", "size": [800, 0], "stroke_width": 40, "trim_start": 20, "trim_end": 65}), vec![], "trimmed", |x, y| y.abs() < 20.0 && x > -240.0 && x < 120.0);
    against(base(json!({"type": "ellipse", "size": [600, 600], "trim_start": 10, "trim_end": 60, "trim_offset": 25})), vec![], "trimmed ring", |x, y| {
        (x.hypot(y) - 300.0).abs() < 20.0 && ((y.atan2(x) / TAU).rem_euclid(1.0) - 0.35).rem_euclid(1.0) < 0.5
    });
    // fill and stroke together: the stroke lies over the fill
    against(json!({"type": "rectangle", "size": [500, 300], "stroke": true, "stroke_width": 40, "stroke_color": "#ffffff"}), vec![], "both", |x, y| x.abs() < 270.0 && y.abs() < 170.0);
}
/// Paths of the pen, with handles, and the operations between them.
#[test]
fn paths_are_joined_by_their_operations() {
    let at = |x: f64, y: f64| [(x / 1920.0 + 0.5) as f32, (y / 1080.0 + 0.5) as f32];
    let corner = |p: [f32; 2]| VPoint::corner(p[0], p[1]);
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| VShape::new(1, vec![corner(at(x0, y0)), corner(at(x1, y0)), corner(at(x1, y1)), corner(at(x0, y1))]);
    let circle = |x: f64, y: f64, r: f64| VShape::new(1, vector::ellipse(at(x, y), [(r / 1920.0) as f32, (r / 1080.0) as f32]));
    let a = |x: f64, y: f64| x > -400.0 && x < 100.0 && y.abs() < 250.0;
    let b = |x: f64, y: f64| (x - 100.0).hypot(y) < 220.0;
    for op in [ShapeOp::Add, ShapeOp::Subtract, ShapeOp::Intersect, ShapeOp::Exclude] {
        let l = vec![rect(-400.0, -250.0, 100.0, 250.0), VShape { op, ..circle(100.0, 0.0, 220.0) }];
        against(json!({"type": "path"}), l, &format!("{op:?}"), |x, y| match op {
            ShapeOp::Add => a(x, y) || b(x, y),
            ShapeOp::Subtract => a(x, y) && !b(x, y),
            ShapeOp::Intersect => a(x, y) && b(x, y),
            ShapeOp::Exclude => a(x, y) != b(x, y),
        });
    }
    // three of them, one after the other
    let l = vec![rect(-400.0, -250.0, 100.0, 250.0), VShape { op: ShapeOp::Subtract, ..circle(-150.0, 0.0, 150.0) }, VShape { op: ShapeOp::Add, ..circle(-150.0, 0.0, 60.0) }];
    against(json!({"type": "path"}), l, "a ring in a hole", |x, y| {
        let r = (x + 150.0).hypot(y);
        a(x, y) && r > 150.0 || r < 60.0
    });
    // a curve with handles: a cubic worked out here
    let h = |p: P, i: P, o: P| VPoint { p: at(p[0], p[1]), h_in: at(p[0] + i[0], p[1] + i[1]), h_out: at(p[0] + o[0], p[1] + o[1]), feather: [0.0; 2] };
    let pts = [([-300.0, 100.0], [0.0, 180.0], [0.0, -200.0]), ([0.0, -200.0], [-160.0, 0.0], [160.0, 0.0]), ([300.0, 100.0], [0.0, -200.0], [0.0, 180.0])];
    let mut line: Vec<P> = vec![];
    for k in 0..3 {
        let ((p, _, o), (q, i, _)) = (pts[k], pts[(k + 1) % 3]);
        let c = [p, [p[0] + o[0], p[1] + o[1]], [q[0] + i[0], q[1] + i[1]], q];
        for s in 0..200 {
            let t = s as f64 / 200.0;
            let w = [(1.0 - t).powi(3), 3.0 * t * (1.0 - t).powi(2), 3.0 * t * t * (1.0 - t), t * t * t];
            line.push([(0..4).map(|n| w[n] * c[n][0]).sum(), (0..4).map(|n| w[n] * c[n][1]).sum()])
        }
    }
    let path = VShape::new(1, pts.iter().map(|p| h(p.0, p.1, p.2)).collect());
    against(json!({"type": "path"}), vec![path], "a pen path", |x, y| polygon(&line, [x, y]));
    // an open one is a line
    let open = VShape { open: true, ..VShape::new(1, vec![corner(at(-400.0, 100.0)), corner(at(0.0, -150.0)), corner(at(400.0, 100.0))]) };
    against(json!({"type": "path", "fill": false, "stroke": true, "stroke_width": 40, "join": "round", "cap": "round"}), vec![open], "an open path", |x, y| {
        near([-400.0, 100.0], [0.0, -150.0], [x, y]).0.min(near([0.0, -150.0], [400.0, 100.0], [x, y]).0) < 20.0
    });
}
/// Fill and stroke have colours and opacities of their own, the stroke over the fill; a gradient goes from its first place to its second; all together are as opaque as
/// they say. In SDR and, as light of the same swatch, in HDR.
#[test]
fn fills_and_strokes_have_their_colours() {
    // pixels of a swatch in an output
    let code = |c: [f32; 3], output: &str| {
        let enc = titles::Encoding::new(pn_color::space(output), 203.0, 1000.0);
        enc.swatch([c[0], c[1], c[2], 1.0])
    };
    let v = json!({"type": "rectangle", "size": [800, 480], "fill_color": "#3060c0", "fill_opacity": 60, "stroke": true, "stroke_width": 80, "stroke_color": "#e0a020", "stroke_opacity": 80});
    for output in ["rec709", "pq", "hlg"] {
        let p = shape(v.clone(), vec![], (W, H), output);
        let at = |x: f64, y: f64| p.at((W as f64 * 0.5 + x * K) as usize, (H as f64 * 0.5 + y * K) as usize);
        let (inner, over, outside) = (at(0.0, 0.0), at(420.0, 0.0), at(500.0, 0.0));
        assert!((inner[3] - 0.6).abs() < 0.005 && outside[3] == 0.0 && (over[3] - 0.8).abs() < 0.005, "{output}: {inner:?} {over:?}");
        for (px, hex) in [(inner, [0x30, 0x60, 0xc0]), (over, [0xe0, 0xa0, 0x20])] {
            let want = code(hex.map(|v| v as f32 / 255.0), output);
            assert!((0..3).all(|k| (px[k] / px[3] - want[k]).abs() < 0.02), "{output}: {:?}, not {want:?}", [px[0] / px[3], px[1] / px[3], px[2] / px[3]]);
        }
        // where both lie the stroke is over the fill
        let both = at(380.0, 0.0);
        assert!((both[3] - (0.8 + 0.2 * 0.6)).abs() < 0.01, "{output}: {both:?}");
        let (fill, stroke) = (code([0x30, 0x60, 0xc0].map(|v| v as f32 / 255.0), output), code([0xe0, 0xa0, 0x20].map(|v| v as f32 / 255.0), output));
        let off = |a: [f32; 4], x: f32, b: [f32; 4], y: f32| (0..3).map(|k| (both[k] - (a[k] * x + b[k] * y * (1.0 - x))).abs()).fold(0.0f32, f32::max);
        assert!(off(stroke, 0.8, fill, 0.6) < 0.1 && off(fill, 0.6, stroke, 0.8) > 2.0 * off(stroke, 0.8, fill, 0.6), "{output}: {both:?}, {} as it should be, {} the other way", off(stroke, 0.8, fill, 0.6), off(fill, 0.6, stroke, 0.8));
    }
    // all of it half
    let p = shape(json!({"type": "ellipse", "size": [600, 600], "opacity": 50}), vec![], (W, H), "rec709");
    assert!((p.at(W as usize / 2, H as usize / 2)[3] - 0.5).abs() < 0.004);
    // a gradient from left to right of the frame: its middle is the mixture, its ends are the colours
    let p = shape(json!({"type": "rectangle", "size": [1600, 400], "fill_type": "linear", "fill_color": "#000000", "fill_color_b": "#ffffff", "fill_from": [0.1, 0.5], "fill_to": [0.9, 0.5]}), vec![], (W, H), "rec709");
    let mut last = -1.0f32;
    for i in 0..9 {
        let x = (0.1 + 0.8 * (i as f64 + 0.5) / 9.0) * W as f64;
        let c = p.at(x as usize, H as usize / 2)[0];
        assert!(c > last, "it rises: {c} after {last}");
        last = c
    }
    let (a, b) = (p.at((0.11 * W as f64) as usize, H as usize / 2)[0], p.at((0.89 * W as f64) as usize, H as usize / 2)[0]);
    assert!(a < 0.15 && b > 0.95, "{a} {b}");
}
