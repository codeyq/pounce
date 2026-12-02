//! Nodes that work on the numbers of another space or on some channels alone (color-channel-nodes), and keys that are the transparency of a clip
//! (color-alpha-out). Colours and filters are written out here.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

type C = [f64; 3];
const W: usize = 96;
const H: usize = 64;
/// A smooth picture with edges in brightness and in colour (within AP1: a node ends at codes of 4 and -4).
fn picture(x: usize, y: usize) -> C {
    let (u, v) = (x as f64 / W as f64, y as f64 / H as f64);
    let step = if x / 12 % 2 == 0 { 0.08 } else { 0.0 };
    // (as a frame of half floats holds it)
    [0.30 + 0.25 * u + step, 0.35 + 0.2 * v + step, 0.45 - 0.1 * u + 0.5 * step].map(|x| half::f16::from_f64(x).to_f64())
}
fn node(id: Id, inputs: Vec<Id>, values: &[(&str, serde_json::Value)]) -> Node {
    let mut n = Node { id, inputs, ..Default::default() };
    for (k, v) in values {
        match v {
            serde_json::Value::String(s) => n.params.set_text(k, s),
            v => {
                n.params.set_json(schemas::node(), k, v, None).unwrap();
            }
        }
    }
    n
}
/// What the nodes make of the picture: the codes of DaVinci Intermediate, node space and output alike (nothing is rendered).
fn graded_of(nodes: Vec<Node>, pic: impl Fn(usize, usize) -> C) -> Vec<V4> {
    let mut s = Setup::space(W as u32, H as u32, "davinci-intermediate");
    (s.p.color.output, s.p.color.drt) = ("davinci-intermediate".into(), "none".into());
    let output = nodes.last().map_or(0, |n| n.id);
    s.clip.grade = (!nodes.is_empty()).then(|| Arc::new(Grade { output, nodes, ..Default::default() }));
    let (p, q) = s.build();
    let mut src = Pic::new(W, H);
    for (i, c) in src.px.iter_mut().enumerate() {
        let v = pic(i % W, i / W).map(|x| x as f32);
        *c = [v[0], v[1], v[2], 1.0]
    }
    let f = frame_rgba(&src);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(W as u32, H as u32) });
    render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0.px
}
fn graded(nodes: Vec<Node>) -> Vec<V4> {
    graded_of(nodes, picture)
}
fn far(a: &[V4], b: &[V4]) -> f64 {
    a.iter().zip(b).flat_map(|(x, y)| (0..3).map(move |c| (x[c] - y[c]).abs() as f64)).fold(0.0, f64::max)
}
// ------------------------------------------------------------------ colours
fn di(l: f64) -> f64 {
    if l > 0.00262409 { ((l + 0.0075).log2() + 7.0) * 0.07329248 } else { l * 10.44426855 }
}
fn di_dec(v: f64) -> f64 {
    if v > 0.02740668 { (v / 0.07329248 - 7.0).exp2() - 0.0075 } else { v / 10.44426855 }
}
fn cct(l: f64) -> f64 {
    if l <= 0.0078125 { 10.5402377416545 * l + 0.0729055341958355 } else { (l.log2() + 9.72) / 17.52 }
}
fn cct_dec(v: f64) -> f64 {
    if v <= 0.155251141552511 { (v - 0.0729055341958355) / 10.5402377416545 } else { (v * 17.52 - 9.72).exp2() }
}
type M = [C; 3];
fn mul(m: &M, v: C) -> C {
    std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum())
}
fn mm(a: &M, b: &M) -> M {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
fn inverse(m: &M) -> M {
    let c = |i: usize, j: usize| {
        let (a, b, p, q) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        m[a][p] * m[b][q] - m[a][q] * m[b][p]
    };
    let d: f64 = (0..3).map(|j| m[0][j] * c(0, j)).sum();
    std::array::from_fn(|i| std::array::from_fn(|j| c(j, i) / d))
}
fn white(w: [f64; 2]) -> C {
    [w[0] / w[1], 1.0, (1.0 - w[0] - w[1]) / w[1]]
}
fn xyz(p: [[f64; 2]; 3], w: [f64; 2]) -> M {
    let m: M = std::array::from_fn(|i| std::array::from_fn(|k| white(p[k])[i]));
    let s = mul(&inverse(&m), white(w));
    std::array::from_fn(|i| std::array::from_fn(|k| m[i][k] * s[k]))
}
const D65: [f64; 2] = [0.3127, 0.3290];
const ACES: [f64; 2] = [0.32168, 0.33767];
const WIDE: [[f64; 2]; 3] = [[0.8, 0.313], [0.1682, 0.9877], [0.079, -0.1155]];
const AP1: [[f64; 2]; 3] = [[0.713, 0.293], [0.165, 0.830], [0.128, 0.044]];
/// Codes of DaVinci Intermediate -> codes of ACEScct (Bradford).
fn to_cct(v: C) -> C {
    let b: M = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
    let (x, y) = (mul(&b, white(D65)), mul(&b, white(ACES)));
    let scaled: M = std::array::from_fn(|i| std::array::from_fn(|j| b[i][j] * y[i] / x[i]));
    let m = mm(&inverse(&xyz(AP1, ACES)), &mm(&mm(&inverse(&b), &scaled), &xyz(WIDE, D65)));
    mul(&m, v.map(di_dec)).map(cct)
}
fn from_cct(v: C) -> C {
    let b: M = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
    let (x, y) = (mul(&b, white(ACES)), mul(&b, white(D65)));
    let scaled: M = std::array::from_fn(|i| std::array::from_fn(|j| b[i][j] * y[i] / x[i]));
    let m = mm(&inverse(&xyz(WIDE, D65)), &mm(&mm(&inverse(&b), &scaled), &xyz(AP1, ACES)));
    mul(&m, v.map(cct_dec)).map(di)
}
/// Codes -> L / 100, a / 256 + 0.5, b / 256 + 0.5 (CIE 1976, white of the space).
fn to_lab(v: C) -> C {
    let w = white(D65);
    let l = mul(&xyz(WIDE, D65), v.map(di_dec));
    let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let f = [f(l[0] / w[0]), f(l[1] / w[1]), f(l[2] / w[2])];
    [(116.0 * f[1] - 16.0) / 100.0, 500.0 * (f[0] - f[1]) / 256.0 + 0.5, 200.0 * (f[1] - f[2]) / 256.0 + 0.5]
}
fn from_lab(v: C) -> C {
    let w = white(D65);
    let y = (v[0] * 100.0 + 16.0) / 116.0;
    let g = |f: f64| if f > 6.0 / 29.0 { f * f * f } else { (116.0 * f - 16.0) * 27.0 / 24389.0 };
    let t = [g(y + (v[1] - 0.5) * 256.0 / 500.0), g(y), g(y - (v[2] - 0.5) * 256.0 / 200.0)];
    mul(&inverse(&xyz(WIDE, D65)), [t[0] * w[0], t[1] * w[1], t[2] * w[2]]).map(di)
}
fn expect(what: &str, got: &[V4], want: impl Fn(usize, usize) -> C, tol: f64) {
    let mut worst = (0.0f64, 0);
    for (i, g) in got.iter().enumerate() {
        let w = want(i % W, i / W);
        let e = (0..3).map(|c| (g[c] as f64 - w[c]).abs()).fold(0.0, f64::max);
        if e > worst.0 {
            worst = (e, i)
        }
    }
    println!("{what}: {:.1e}", worst.0);
    let i = worst.1;
    assert!(worst.0 < tol, "{what}: {:?} at {} {} is {:?}, not {:?}", worst.0, i % W, i / W, got[i], want(i % W, i / W));
}
// ------------------------------------------------------------------ channels
/// The criterion: a picture that is split into its channels and put together again is the picture; and what is done on the way to one channel is done to that.
#[test]
fn a_split_picture_is_put_together_again() {
    let split = |values: &[(&str, serde_json::Value)]| {
        let mut s = node(1, vec![0], &[]);
        s.kind = NodeType::Splitter;
        let mut c = node(5, vec![2, 3, 4], &[]);
        c.kind = NodeType::Combiner;
        vec![s, node(2, vec![1], values), node(3, vec![1], &[]), node(4, vec![1], &[]), c]
    };
    let was = graded(vec![]);
    assert!(far(&graded(split(&[])), &was) < 1e-6);
    let red = graded(split(&[("gain", json!([1.2, 1.2, 1.2, 1.0]))]));
    expect("red alone", &red, |x, y| { let p = picture(x, y); [p[0] * 1.2, p[1], p[2]] }, 1e-4);
}
/// A node changes the channels that are on, and no other: what it does to light, to numbers and to their neighbours; its key and its mix hold as ever.
#[test]
fn a_node_changes_the_channels_that_are_on() {
    fn off<'a>(v: &[(&'a str, serde_json::Value)]) -> Vec<(&'a str, serde_json::Value)> {
        [v, &[("channel_1", json!(false)), ("channel_3", json!(false))]].concat()
    }
    for values in [
        vec![("exposure", json!(0.5))],
        vec![("gain", json!([1.2, 1.1, 1.3, 1.0])), ("saturation", json!(1.4))],
        vec![("sharpen", json!(60.0)), ("sharpen_radius", json!(2.0))],
        vec![("contrast", json!(1.3)), ("mix", json!(0.5))],
    ] {
        let (all, some, was) = (graded(vec![node(1, vec![0], &values)]), graded(vec![node(1, vec![0], &off(&values))]), graded(vec![]));
        assert!(far(&all, &was) > 0.01, "{values:?} does something");
        for i in 0..all.len() {
            assert!((some[i][0] - was[i][0]).abs() < 1e-5 && (some[i][2] - was[i][2]).abs() < 1e-5 && (some[i][1] - all[i][1]).abs() < 2e-4, "{values:?} {i}: {:?} of {:?} and {:?}", some[i], all[i], was[i]);
        }
    }
    // none is on: the picture
    let none = [("gain", json!([1.2, 1.2, 1.2, 1.0])), ("channel_1", json!(false)), ("channel_2", json!(false)), ("channel_3", json!(false))];
    assert!(far(&graded(vec![node(1, vec![0], &none)]), &graded(vec![])) < 1e-6);
}
/// The wheels, the contrast and the curves of a node work on the numbers of its space and gamma; what works in light is the same in every space.
#[test]
fn a_node_works_on_the_numbers_of_its_space() {
    let values = [("gain", json!([1.1, 1.0, 0.95, 1.0])), ("offset", json!([0.01, 0.0, -0.01, 0.0])), ("contrast", json!(1.2)), ("pivot", json!(0.4))];
    let f = |v: C| -> C {
        let g = [1.1, 1.0, 0.95];
        let o = [0.01, 0.0, -0.01];
        std::array::from_fn(|c| (v[c] * g[c] + o[c] - 0.4) * 1.2 + 0.4)
    };
    let there = [&values[..], &[("node_space", json!("acescct"))]].concat();
    let got = graded(vec![node(1, vec![0], &there)]);
    expect("in the working space", &graded(vec![node(1, vec![0], &values)]), |x, y| f(picture(x, y)), 2e-4);
    expect("there and back", &graded(vec![node(1, vec![0], &[("node_space", json!("acescct")), ("gain", json!([1.0, 1.0, 1.0, 1.00001]))])]), picture, 2e-4);
    expect("gain", &graded(vec![node(1, vec![0], &[("node_space", json!("acescct")), ("gain", json!([1.1, 1.0, 0.95, 1.0]))])]), |x, y| { let v = to_cct(picture(x, y)); from_cct([v[0] * 1.1, v[1], v[2] * 0.95]) }, 2e-4);
    expect("offset", &graded(vec![node(1, vec![0], &[("node_space", json!("acescct")), ("offset", json!([0.01, 0.0, -0.01, 0.0]))])]), |x, y| { let v = to_cct(picture(x, y)); from_cct([v[0] + 0.01, v[1], v[2] - 0.01]) }, 2e-4);
    expect("contrast", &graded(vec![node(1, vec![0], &[("node_space", json!("acescct")), ("contrast", json!(1.2)), ("pivot", json!(0.4))])]), |x, y| from_cct(to_cct(picture(x, y)).map(|v| (v - 0.4) * 1.2 + 0.4)), 2e-4);
    expect("in ACEScct", &got, |x, y| from_cct(f(to_cct(picture(x, y)))), 2e-4);
    // contrast without a pivot turns about the grey of that space
    let got = graded(vec![node(1, vec![0], &[("contrast", json!(1.3)), ("node_space", json!("acescct"))])]);
    let grey = cct(0.18);
    expect("about its grey", &got, |x, y| from_cct(to_cct(picture(x, y)).map(|v| (v - grey) * 1.3 + grey)), 2e-4);
    let light = [("exposure", json!(0.7)), ("temp", json!(20.0))];
    let (a, b) = (graded(vec![node(1, vec![0], &light)]), graded(vec![node(1, vec![0], &[&light[..], &[("node_space", json!("acescct"))]].concat())]));
    assert!(far(&a, &b) < 1e-4, "light is light: {}", far(&a, &b));
}
/// The criterion: the lightness of CIE L*a*b* alone is sharpened. What comes out has the lightness that the same sharpening makes of a picture that is that
/// lightness, and the colour (a*, b*) of what went in.
#[test]
fn lightness_alone_is_sharpened() {
    let sharpen = [("sharpen", json!(80.0)), ("sharpen_radius", json!(2.0))];
    let lab = [&sharpen[..], &[("node_space", json!("lab")), ("channel_2", json!(false)), ("channel_3", json!(false))]].concat();
    let got = graded(vec![node(1, vec![0], &lab)]);
    // the sharpening of a picture whose channels are the lightness (a and b beside it, as in the node): no conversion anywhere
    let alone = graded_of(vec![node(1, vec![0], &[&sharpen[..], &[("channel_2", json!(false)), ("channel_3", json!(false))]].concat())], |x, y| to_lab(picture(x, y)));
    expect("lightness", &got, |x, y| { let l = alone[y * W + x]; from_lab([l[0] as f64, l[1] as f64, l[2] as f64]) }, 1.5e-3);
    let was = graded(vec![]);
    let mut moved = 0.0f64;
    for (g, w) in got.iter().zip(&was) {
        let (a, b) = (to_lab([g[0] as f64, g[1] as f64, g[2] as f64]), to_lab([w[0] as f64, w[1] as f64, w[2] as f64]));
        assert!((a[1] - b[1]).abs() < 1e-3 && (a[2] - b[2]).abs() < 1e-3, "{a:?} {b:?}");
        moved = moved.max((a[0] - b[0]).abs())
    }
    assert!(moved > 0.01, "{moved}");
    // to Lab and back is nothing
    let back = graded(vec![node(1, vec![0], &[("node_space", json!("lab")), ("gain", json!([1.0, 1.0, 1.0, 1.000001]))])]);
    assert!(far(&back, &was) < 5e-4, "{}", far(&back, &was));
}
// ------------------------------------------------------------------ transparency
/// The criterion: a key as the transparency of its clip. What is seen is over what lies below as much as the key says: windows, qualifiers, keys of other
/// nodes; inverted; with several the share that all have; and what was graded with the key is graded.
#[test]
fn a_key_is_the_transparency_of_the_clip() {
    let over = |nodes: Vec<Node>| -> Vec<V4> {
        let mut s = Setup::space(W as u32, H as u32, "rec709");
        s.p.color.output = "rec709".into();
        let output = nodes.last().map_or(0, |n| n.id);
        s.clip.grade = Some(Arc::new(Grade { output, nodes, pipeline: ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() }, ..Default::default() }));
        // (over a blue that lies below)
        let (p, q) = s.build();
        let (mut p, q) = ((*p).clone(), (*q).clone());
        let mut g = Clip { id: 9000, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 50, ..Default::default() };
        g.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.0, 0.0, 1.0, 1.0], None).unwrap();
        let below = Track { id: 9001, clips: vec![Arc::new(g)], ..Default::default() };
        let mut q = q;
        q.video.insert(0, Arc::new(below));
        let q = Arc::new(q);
        p.sequences.insert(q.id, q.clone());
        let p = Arc::new(p);
        let mut src = Pic::new(W, H);
        src.px.iter_mut().for_each(|c| *c = [0.8, 0.4, 0.2, 1.0]);
        let f = frame_rgba(&src);
        let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(W as u32, H as u32) });
        render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0.px
    };
    // a window with soft edges: its share is what the key view of the node shows
    let windowed = |id: Id, inputs: Vec<Id>, x: f32, soft: f32, values: &[(&str, serde_json::Value)]| {
        let mut n = node(id, inputs, values);
        let mut w = pn_model::Window { id: 700 + id, kind: WindowType::Circle, ..Default::default() };
        w.params.set(schemas::window(), "center", [x, 0.5, 0.0, 0.0], None).unwrap();
        w.params.set(schemas::window(), "size", [0.2, 0.3, 0.0, 0.0], None).unwrap();
        w.params.set(schemas::window(), "softness", [soft; 4], None).unwrap();
        n.windows.push(w);
        n
    };
    let share = |nodes: Vec<Node>, of: Id| -> Vec<f64> {
        let mut s = Setup::space(W as u32, H as u32, "rec709");
        let output = nodes.last().map_or(0, |n| n.id);
        s.clip.grade = Some(Arc::new(Grade { output, nodes, ..Default::default() }));
        let (p, q) = s.build();
        let mut src = Pic::new(W, H);
        src.px.iter_mut().for_each(|c| *c = [0.8, 0.4, 0.2, 1.0]);
        let f = frame_rgba(&src);
        let mut o = RenderOpts { quality: Quality::High, exact: true, ..opts(W as u32, H as u32) };
        o.key = Some((q.video[0].clips[0].id, of));
        let plan = Plan::build(&p, &q, Time::ZERO, &o);
        render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0.px.iter().map(|c| c[1] as f64).collect()
    };
    let composite = |what: &str, got: &[V4], k: &dyn Fn(usize) -> f64, fg: &dyn Fn(usize) -> C| {
        for (i, g) in got.iter().enumerate() {
            let (a, f) = (k(i), fg(i));
            let want = [f[0] * a, f[1] * a, f[2] * a + (1.0 - a)];
            assert!((0..3).all(|c| (g[c] as f64 - want[c]).abs() < 4e-3), "{what} {i}: {g:?}, not {want:?} ({a})");
        }
    };
    let plain = |_: usize| [0.8, 0.4, 0.2];
    let on = ("alpha_out", json!(true));
    let k = share(vec![windowed(1, vec![0], 0.4, 0.3, &[])], 1);
    assert!(k.iter().any(|v| *v > 0.99) && k.iter().any(|v| *v < 0.01) && k.iter().any(|v| (0.3..0.7).contains(v)));
    composite("a window", &over(vec![windowed(1, vec![0], 0.4, 0.3, &[on.clone()])]), &|i| k[i], &plain);
    composite("inverted", &over(vec![windowed(1, vec![0], 0.4, 0.3, &[on.clone(), ("key_invert", json!(true))])]), &|i| 1.0 - k[i], &plain);
    // the node grades where its key is, and the clip is there where its key is: behind another node that grades all of it
    let got = over(vec![windowed(1, vec![0], 0.4, 0.3, &[on.clone(), ("gain", json!([0.5, 1.0, 1.0, 1.0]))]), node(2, vec![1], &[("gain", json!([1.0, 1.0, 2.0, 1.0]))])]);
    composite("graded", &got, &|i| k[i], &|i| [0.8 * (1.0 - 0.5 * k[i]), 0.4, 0.4]);
    // two: what both have
    let k2 = share(vec![windowed(1, vec![0], 0.55, 0.2, &[])], 1);
    let two = vec![windowed(1, vec![0], 0.4, 0.3, &[on.clone()]), windowed(2, vec![1], 0.55, 0.2, &[on.clone()])];
    composite("two", &over(two), &|i| k[i] * k2[i], &plain);
    // a qualifier: what is not of the hue is not there
    let q = [on.clone(), ("qual_on", json!(true)), ("qual_lum", json!([0.0, 0.05, 0.0, 0.0]))];
    composite("a qualifier", &over(vec![node(1, vec![0], &q)]), &|_| 0.0, &plain);
    // a softened key, in several passes
    let blurred = [on.clone(), ("key_blur", json!(6.0))];
    let kb = share(vec![windowed(1, vec![0], 0.4, 0.05, &[("key_blur", json!(6.0))])], 1);
    composite("a blurred key", &over(vec![windowed(1, vec![0], 0.4, 0.05, &blurred)]), &|i| kb[i], &plain);
    // off, or a node that is off: all of it is there
    composite("off", &over(vec![windowed(1, vec![0], 0.4, 0.3, &[])]), &|_| 1.0, &plain);
    let mut n = windowed(1, vec![0], 0.4, 0.3, &[on]);
    n.enabled = false;
    composite("a node that is off", &over(vec![n]), &|_| 1.0, &plain);
}
