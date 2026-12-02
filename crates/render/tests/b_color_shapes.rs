//! color-dynamics, color-roto: what is no number has keyframes: the curves of a node are, between two keys, value by value what the interpolation says; the
//! points of a window go from one outline to the other; the LUT of a node by its intensity.
mod common;
use common::*;
use pn_base::*;
use pn_color::eval_curve;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const W: usize = 256;
const H: usize = 144;
fn ramp() -> Pic {
    Pic::from_fn(W, H, |_, _, x, _| {
        let v = (x as f32 + 0.5) / W as f32;
        [v, v, v, 1.0]
    })
}
fn shot(g: Grade, f: i64, pic: &Pic) -> Pic {
    let mut s = Setup::space(W as u32, H as u32, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    s.clip.grade = Some(Arc::new(g));
    let (p, q) = s.build();
    let fr = frame_rgba(pic);
    render_at(&p, &q, q.rate.from_frame(f), &opts(W as u32, H as u32), &move |_: &Need| Some(fr.clone()))
}
fn t(f: i64) -> Time {
    FrameRate::new(24, 1).from_frame(f)
}
fn curves(y: &[[f32; 2]], r: &[[f32; 2]]) -> Curves {
    Curves { y: y.to_vec(), r: r.to_vec(), ..Default::default() }
}
/// A node with the curves at frame 0 and at frame 24.
fn keyed(a: Curves, b: Curves, how: Keyframe) -> Node {
    let s = schemas::node();
    let mut n = Node { id: 1, shapes: vec![a, b], ..Default::default() };
    n.params.set_keys(s, shapes::CURVES, vec![Keyframe { t: t(0), v: [0.0; 4], ..how }, Keyframe { t: t(24), v: [1.0, 0.0, 0.0, 0.0], ..how }]).unwrap();
    n
}
#[test]
fn curves_between_two_keys_are_the_formula() {
    let a = curves(&[[0.0, 0.0], [0.4, 0.6], [1.0, 1.0]], &[]);
    let b = curves(&[[0.0, 0.1], [0.25, 0.15], [0.7, 0.5], [1.0, 0.9]], &[[0.0, 0.0], [0.5, 0.35], [1.0, 1.0]]);
    let eased = Keyframe::new(t(0), 0.0).with(Interp::Bezier);
    let soft = Keyframe { ease: [0.7, 0.0, 0.3, 1.0], ..eased };
    for (name, how, far) in [
        ("linear", Keyframe::new(t(0), 0.0), (|k: f64| k) as fn(f64) -> f64),
        ("hold", Keyframe::new(t(0), 0.0).with(Interp::Hold), |k| if k >= 1.0 { 1.0 } else { 0.0 }),
        ("bezier", soft, |k| bezier(0.7, 0.0, 0.3, 1.0, k)),
    ] {
        for f in [0, 5, 12, 19, 24, 40] {
            let k = far((f as f64 / 24.0).min(1.0));
            let got = shot(Grade { nodes: vec![keyed(a.clone(), b.clone(), how)], output: 1, ..Default::default() }, f, &ramp());
            for x in (2..W - 2).step_by(3) {
                let v = (x as f32 + 0.5) / W as f32;
                let of = |c: &Curves, pts: &Curve, i: f32| {
                    let _ = c;
                    if pts.is_empty() { i } else { eval_curve(pts, i, false, i) }
                };
                let y = of(&a, &a.y, v) as f64 * (1.0 - k) + of(&b, &b.y, v) as f64 * k;
                let r = of(&a, &a.r, y as f32) as f64 * (1.0 - k) + of(&b, &b.r, y as f32) as f64 * k;
                let c = got.at(x, H / 2);
                assert!((c[1] as f64 - y).abs() < 4e-3 && (c[0] as f64 - r).abs() < 4e-3, "{name} at {f}: {v} became {c:?}, not {r:.4} {y:.4}");
            }
        }
    }
}
/// The cubic of an ease: the share at a share of the time.
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let at = |a: f64, b: f64, t: f64| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let m = (lo + hi) * 0.5;
        if at(x1, x2, m) < x { lo = m } else { hi = m }
    }
    at(y1, y2, lo)
}
/// A neutral curve is the straight line that it is, hue curves go as well, and a node that stands still costs one table.
#[test]
fn from_nothing_to_something_and_hue_curves() {
    let hue = Curves { hue_sat: vec![[0.0, 1.0], [0.5, 1.0]], ..Default::default() };
    let pic = Pic::from_fn(W, H, |_, _, x, _| if x < W as i32 / 2 { [0.7, 0.3, 0.3, 1.0] } else { [0.3, 0.3, 0.7, 1.0] });
    // twice as saturated at the end: half way it is half as much more
    let spread = |p: &Pic, x: usize| {
        let c = p.at(x, H / 2);
        (c[0] - c[2]).abs()
    };
    let g = || Grade { nodes: vec![keyed(Curves::default(), hue.clone(), Keyframe::new(t(0), 0.0))], output: 1, ..Default::default() };
    let (a, b, c) = (shot(g(), 0, &pic), shot(g(), 12, &pic), shot(g(), 24, &pic));
    for x in [40, W - 40] {
        let (a, b, c) = (spread(&a, x), spread(&b, x), spread(&c, x));
        assert!((a - 0.4).abs() < 3e-3 && c > a * 1.7 && (b - (a + c) * 0.5).abs() < 4e-3, "{a} {b} {c}");
    }
    let lift = curves(&[[0.0, 0.3], [1.0, 1.0]], &[]);
    let g = Grade { nodes: vec![keyed(Curves::default(), lift, Keyframe::new(t(0), 0.0))], output: 1, ..Default::default() };
    assert!((shot(g, 12, &ramp()).at(0, 9)[0] as f64 - 0.15).abs() < 5e-3);
}
#[test]
fn the_lut_by_its_intensity() {
    let s = schemas::node();
    let full = {
        let n = Node { id: 1, lut: "builtin:teal_orange".into(), ..Default::default() };
        shot(Grade { nodes: vec![n], output: 1, ..Default::default() }, 0, &ramp())
    };
    let mut n = Node { id: 1, lut: "builtin:teal_orange".into(), lut_mix: 0.8, ..Default::default() };
    n.params.set_keys(s, "lut_intensity", vec![Keyframe::new(t(0), 0.0), Keyframe::new(t(20), 100.0)]).unwrap();
    for f in [0, 5, 10, 20] {
        let got = shot(Grade { nodes: vec![n.clone()], output: 1, ..Default::default() }, f, &ramp());
        let k = 0.8 * (f as f32 / 20.0);
        for x in (0..W).step_by(7) {
            let v = (x as f32 + 0.5) / W as f32;
            for c in 0..3 {
                let want = v + (full.at(x, 70)[c] - v) * k;
                assert!((got.at(x, 70)[c] - want).abs() < 4e-3, "{f} {x}: {} {want}", got.at(x, 70)[c]);
            }
        }
    }
}
/// A polygon that becomes another one: as large as the outline between them, to the share of a pixel, and where it is.
#[test]
fn outlines_go_from_one_to_the_other() {
    let s = schemas::window();
    let (a, b): (Vec<[f32; 2]>, Vec<[f32; 2]>) = (vec![[0.2, 0.2], [0.5, 0.2], [0.5, 0.6], [0.2, 0.6]], vec![[0.5, 0.3], [0.9, 0.25], [0.8, 0.8], [0.6, 0.7]]);
    let node = |how: Interp| {
        let mut w = Window { id: 9, kind: WindowType::Polygon, points: a.clone(), shapes: vec![a.clone(), b.clone()], ..Default::default() };
        w.params.set(s, "softness", [0.0; 4], None).unwrap();
        w.params.set_keys(s, shapes::POINTS, vec![Keyframe::new(t(0), 0.0).with(how), Keyframe::new(t(24), 1.0).with(how)]).unwrap();
        let mut n = Node { id: 1, windows: vec![w], ..Default::default() };
        n.params.set(schemas::node(), "gain", [0.0, 0.0, 0.0, 1.0], None).unwrap();
        n
    };
    let white = Pic::flat(W, H, [1.0; 4]);
    for f in [0, 6, 12, 18, 24, 30] {
        let k = (f as f32 / 24.0).min(1.0);
        let at: Vec<[f64; 2]> = a.iter().zip(&b).map(|(p, q)| [0, 1].map(|i| (p[i] + (q[i] - p[i]) * k) as f64 * [W, H][i] as f64)).collect();
        let area = (0..4).map(|i| at[i][0] * at[(i + 1) % 4][1] - at[(i + 1) % 4][0] * at[i][1]).sum::<f64>().abs() / 2.0;
        let mid = at.iter().fold([0.0; 2], |m, p| [m[0] + p[0] / 4.0, m[1] + p[1] / 4.0]);
        let got = shot(Grade { nodes: vec![node(Interp::Linear)], output: 1, ..Default::default() }, f, &white);
        let cover: f64 = got.px.iter().map(|c| 1.0 - c[0] as f64).sum();
        assert!((cover / area - 1.0).abs() < 0.02, "{f}: {cover} {area}");
        assert!(got.at(mid[0] as usize, mid[1] as usize)[0] < 0.01);
        for p in &at {
            // a pixel and a half inside of each corner it is there, outside it is not
            let d = [mid[0] - p[0], mid[1] - p[1]];
            let l = d[0].hypot(d[1]);
            let (i, o) = ([p[0] + d[0] / l * 4.0, p[1] + d[1] / l * 4.0], [p[0] - d[0] / l * 3.0, p[1] - d[1] / l * 3.0]);
            assert!(got.at(i[0] as usize, i[1] as usize)[0] < 0.05 && got.at(o[0] as usize, o[1] as usize)[0] > 0.95, "{f} {p:?}");
        }
    }
    // held it is the first until the second
    let got = shot(Grade { nodes: vec![node(Interp::Hold)], output: 1, ..Default::default() }, 23, &white);
    let cover: f64 = got.px.iter().map(|c| 1.0 - c[0] as f64).sum();
    assert!((cover / (0.3 * 0.4 * (W * H) as f64) - 1.0).abs() < 0.02, "{cover}");
    // what a picture is called says so
    let name = |shape: f32| {
        let mut n = node(Interp::Linear);
        n.windows[0].shapes[1][0][0] = shape;
        let mut s = Setup::space(W as u32, H as u32, "rec709");
        s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() }));
        let (p, q) = s.build();
        Plan::build(&p, &q, t(3), &opts(W as u32, H as u32)).recipe().unwrap()
    };
    assert!(name(0.5) != name(0.51) && name(0.5) == name(0.5));
}
