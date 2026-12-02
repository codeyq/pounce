//! color-sizing: input, edit, node and output sizing apply in this order, each by its formula; blanking, subtitles, keys of nodes. The picture says of every
//! point where it came from (red: how far right, green: how far down), so that what is seen is compared with the way back through the formulas, which
//! are written out here.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;
type P = [f64; 2];

/// Where a point came from, in its colour.
fn places() -> Pic {
    Pic::from_fn(W, H, |_, _, x, y| [0.1 + 0.8 * (x as f32 + 0.5) / W as f32, 0.1 + 0.8 * (y as f32 + 0.5) / H as f32, 0.5, 1.0])
}
/// The place that a colour says; None: black.
fn place(c: V4) -> Option<P> {
    (c[2] > 0.25).then(|| [(c[0] as f64 - 0.1) / 0.8 * W as f64, (c[1] as f64 - 0.1) / 0.8 * H as f64])
}
type V4 = [f32; 4];
/// position, zoom, rotation (degrees), flips.
#[derive(Copy, Clone)]
struct S {
    at: P,
    zoom: P,
    turn: f64,
    flip: [bool; 2],
}
impl S {
    const fn new(at: P, zoom: P, turn: f64, flip: [bool; 2]) -> S {
        S { at, zoom, turn, flip }
    }
    /// From where it is seen to where it was (pixels of the frame).
    fn back(&self, p: P) -> P {
        let (x, y) = (p[0] - W as f64 / 2.0 - self.at[0], p[1] - H as f64 / 2.0 - self.at[1]);
        let a = -self.turn.to_radians();
        let (x, y) = (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos());
        let f = |i: usize| if self.flip[i] { -1.0 } else { 1.0 };
        [x / (self.zoom[0] * f(0)) + W as f64 / 2.0, y / (self.zoom[1] * f(1)) + H as f64 / 2.0]
    }
    fn values(&self, pre: &str) -> Vec<(String, Value)> {
        let mut v = vec![(format!("{pre}position"), json!(self.at)), (format!("{pre}zoom"), json!(self.zoom)), (format!("{pre}rotation"), json!(self.turn))];
        for (i, k) in ["flip_h", "flip_v"].iter().enumerate() {
            if self.flip[i] {
                v.push((format!("{pre}{k}"), json!(true)))
            }
        }
        v
    }
}
fn set(p: &mut ParamSet, s: &'static ParamSchema, v: &[(String, Value)]) {
    for (k, x) in v {
        p.set_json(s, k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"))
    }
}
/// What is sized how.
#[derive(Default, Clone)]
struct How {
    input: Vec<(String, Value)>,
    edit: Vec<(String, Value)>,
    node: Vec<(String, Value)>,
    /// More nodes behind it.
    then: Vec<Value>,
    output: Vec<(String, Value)>,
    windows: Vec<Window>,
    transparent: bool,
}
fn built(h: &How) -> (Project, Id) {
    let mut s = Setup::space(W as u32, H as u32, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    set(&mut s.clip.video, schemas::clip_video(), &h.input);
    set(&mut s.clip.video, schemas::clip_video(), &h.edit);
    if !h.node.is_empty() || !h.then.is_empty() {
        let mut n = Node { id: 1, windows: h.windows.clone(), ..Default::default() };
        set(&mut n.params, schemas::node(), &h.node);
        let mut g = Grade { nodes: vec![n], output: 1, ..Default::default() };
        for (i, v) in h.then.iter().enumerate() {
            let mut n = Node { id: i as Id + 2, inputs: vec![i as Id + 1], ..Default::default() };
            for (k, x) in v.as_object().unwrap() {
                n.params.set_json(schemas::node(), k, x, None).unwrap()
            }
            g.output = n.id;
            g.nodes.push(n)
        }
        s.clip.grade = Some(Arc::new(g));
    }
    let (p, q) = s.build();
    let mut p = Project::clone(&p);
    set(&mut p.seq_mut(q.id).unwrap().sizing, schemas::output_sizing(), &h.output);
    (p, q.id)
}
fn shot(p: Project, q: Id, o: &RenderOpts, pic: &Pic) -> Pic {
    let p = Arc::new(p);
    let s = p.seq(q).unwrap().clone();
    let f = frame_rgba(pic);
    render_at(&p, &s, Time::ZERO, o, &move |_: &Need| Some(f.clone()))
}
fn seen(h: &How) -> Pic {
    let (p, q) = built(h);
    shot(p, q, &RenderOpts { transparent: h.transparent, ..opts(W as u32, H as u32) }, &places())
}
fn inside(p: P, by: f64) -> bool {
    p[0] > by && p[1] > by && p[0] < W as f64 - by && p[1] < H as f64 - by
}
/// Every pixel came from where the way back says (to what half floats hold of it: 0.9 of 640 pixels), and is black where there is nothing. Pixels near an
/// edge of something (two, and more where one filter is behind another) are not asked; most must be.
fn came_from(got: &Pic, what: &str, back: impl Fn(P) -> Option<P>) {
    came_through(got, what, 2.0, back)
}
fn came_through(got: &Pic, what: &str, near: f64, back: impl Fn(P) -> Option<P>) {
    let (mut asked, mut black, mut off, mut far) = (0, 0, [0.0; 2], 0f64);
    for y in 0..H {
        for x in 0..W {
            let p = [x as f64 + 0.5, y as f64 + 0.5];
            let around: Vec<Option<P>> = [[0.0, 0.0], [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]].iter().map(|d| back([p[0] + near * d[0], p[1] + near * d[1]])).collect();
            let some = around.iter().filter(|a| a.is_some()).count();
            let torn = around.iter().flatten().any(|q| around[0].is_some_and(|c| (q[0] - c[0]).hypot(q[1] - c[1]) > 16.0));
            if some != 0 && some != around.len() || torn {
                continue;
            }
            asked += 1;
            let (c, want) = (got.at(x, y), around[0]);
            match (place(c), want) {
                (None, None) => black += 1,
                (Some(a), Some(b)) => {
                    let d = [a[0] - b[0], a[1] - b[1]];
                    off = [off[0] + d[0], off[1] + d[1]];
                    far = far.max(d[0].hypot(d[1]));
                    assert!(far < 0.9, "{what}: {x},{y} shows {a:?}, not {b:?}");
                }
                (a, b) => panic!("{what}: {x},{y} shows {a:?}, not {b:?} ({c:?})"),
            }
        }
    }
    let off = off.map(|v| v / asked as f64);
    println!("{what}: {asked} of {}, {black} black; {off:?} on average, {far:.2} at the most", W * H);
    assert!(asked * 10 > W * H * 7, "{what}: {asked}");
}
const INPUT: S = S::new([22.0, -9.0], [1.3, 1.2], 6.0, [true, false]);
const EDIT: S = S::new([-14.0, 10.0], [1.55, 1.6], -11.0, [false, false]);
const NODE: S = S::new([40.0, 24.0], [0.9, 0.8], 17.0, [false, true]);
const NEXT: S = S::new([-31.0, 6.0], [1.1, 1.1], 0.0, [false, false]);
const OUTPUT: S = S::new([18.0, -20.0], [1.2, 1.15], -5.0, [false, false]);
fn everything() -> How {
    How {
        input: INPUT.values("input_"),
        edit: EDIT.values(""),
        node: NODE.values(""),
        then: vec![json!({"position": NEXT.at, "zoom": NEXT.zoom})],
        output: [OUTPUT.values(""), vec![("blanking".into(), json!([30, 10, 41, 41]))]].concat(),
        ..Default::default()
    }
}
fn blank(p: P) -> bool {
    p[0] < 30.0 || p[0] > W as f64 - 10.0 || p[1] < 41.0 || p[1] > H as f64 - 41.0
}
/// Input, edit, the nodes one after the other, output, blanking: the way back through all of them in the other order.
#[test]
fn the_order_of_operations() {
    let got = seen(&everything());
    let back = |p: P| {
        if blank(p) {
            return None;
        }
        let p = OUTPUT.back(p);
        let p = Some(p).filter(|p| inside(*p, 0.0)).map(|p| NEXT.back(p)).filter(|p| inside(*p, 0.0))?;
        let p = Some(NODE.back(p)).filter(|p| inside(*p, 0.0))?;
        let p = Some(EDIT.back(p)).filter(|p| inside(*p, 0.0))?;
        Some(INPUT.back(p)).filter(|p| inside(*p, 0.0))
    };
    came_through(&got, "everything", 8.0, back);
    // no two of them could change places
    let each: [&dyn Fn(P) -> P; 5] = [&|p| OUTPUT.back(p), &|p| NEXT.back(p), &|p| NODE.back(p), &|p| EDIT.back(p), &|p| INPUT.back(p)];
    let at = [W as f64 * 0.4, H as f64 * 0.45];
    let whole = each.iter().fold(at, |p, f| f(p));
    for i in 0..4 {
        let mut o = each;
        o.swap(i, i + 1);
        let other = o.iter().fold(at, |p, f| f(p));
        assert!((other[0] - whole[0]).hypot(other[1] - whole[1]) > 3.0, "{i}: {other:?} {whole:?}");
    }
    // and as a stored picture (POUNCE_BLESS=1 makes it again)
    let small = |p: &Pic| p.box_down(4);
    let got = small(&Pic { px: got.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..got });
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stored/sizing-order.png");
    if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(&file, png(got.w, got.h, &got.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
    }
    let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
    assert_eq!((want.w, want.h), (got.w, got.h));
    assert!(max_diff(&got, &want) < 2.5 / 255.0, "{}", max_diff(&got, &want));
}
/// Each of them alone, smaller than the frame, turned, moved and mirrored.
#[test]
fn each_place_by_its_formula() {
    for s in [
        S::new([0.0, 0.0], [0.5, 0.5], 0.0, [false, false]),
        S::new([50.0, -30.0], [1.0, 1.0], 0.0, [false, false]),
        S::new([-20.0, 12.0], [0.7, 0.9], 33.0, [false, false]),
        S::new([0.0, 0.0], [1.0, 1.0], 0.0, [true, true]),
        S::new([10.0, 5.0], [1.8, 1.4], -70.0, [true, false]),
    ] {
        let back = |p: P| Some(s.back(p)).filter(|p| inside(*p, 0.0));
        came_from(&seen(&How { input: s.values("input_"), ..Default::default() }), "input", back);
        came_from(&seen(&How { edit: s.values(""), ..Default::default() }), "edit", back);
        came_from(&seen(&How { node: s.values(""), ..Default::default() }), "node", back);
        came_from(&seen(&How { output: s.values(""), ..Default::default() }), "output", back);
    }
}
/// Pitch and yaw are those of a clip: the camera stands two heights in front of the middle.
#[test]
fn tilted_like_a_clip() {
    for (pitch, yaw, rotation) in [(30.0, 0.0, 0.0), (0.0, -25.0, 0.0), (18.0, 22.0, 15.0)] {
        let v = |pre: &str| vec![(format!("{pre}pitch"), json!(pitch)), (format!("{pre}yaw"), json!(yaw)), (format!("{pre}rotation"), json!(rotation))];
        let (a, b) = (seen(&How { edit: v(""), ..Default::default() }), |h: How| seen(&h));
        for (what, p) in [("input", b(How { input: v("input_"), ..Default::default() })), ("node", b(How { node: v(""), ..Default::default() })), ("output", b(How { output: v(""), ..Default::default() }))] {
            let (mut n, mut same) = (0, 0);
            for (x, y) in a.px.iter().zip(&p.px) {
                if let (Some(x), Some(y)) = (place(*x), place(*y)) {
                    n += 1;
                    same += ((x[0] - y[0]).hypot(x[1] - y[1]) < 0.5) as usize;
                }
            }
            assert!(n * 2 > W * H / 2 && same * 100 >= n * 98, "{what} {pitch} {yaw}: {same} of {n}");
            let empty = |p: &Pic| p.px.iter().filter(|c| place(**c).is_none()).count() as f64;
            assert!((empty(&a) - empty(&p)).abs() < W as f64 * 8.0, "{what}: {} {}", empty(&a), empty(&p));
        }
    }
}
/// The picture inside of its own frame: the frame of the clip stays where it is, smaller, turned and cropped, and what is moved out of it is not seen.
#[test]
fn input_stays_inside_of_the_frame_of_its_clip() {
    let edit = S::new([100.0, 40.0], [0.4, 0.4], 12.0, [false, false]);
    let input = S::new([80.0, 0.0], [1.5, 1.5], 0.0, [false, false]);
    let got = seen(&How { input: input.values("input_"), edit: edit.values(""), ..Default::default() });
    came_from(&got, "a small picture", |p| Some(edit.back(p)).filter(|p| inside(*p, 0.0)).map(|p| input.back(p)).filter(|p| inside(*p, 0.0)));
    let crop = [vec![("crop".to_string(), json!([100, 60, 40, 20]))], edit.values("")].concat();
    let got = seen(&How { input: input.values("input_"), edit: crop, ..Default::default() });
    came_from(&got, "a cropped one", |p| {
        let p = edit.back(p);
        (p[0] > 100.0 && p[0] < W as f64 - 60.0 && p[1] > 40.0 && p[1] < H as f64 - 20.0).then(|| input.back(p)).filter(|p| inside(*p, 0.0))
    });
}
/// Blanking is black over the sized picture, to the pixel, also where it would be clear; subtitles are not moved and lie on it.
#[test]
fn blanking_is_black_and_subtitles_lie_on_it() {
    for transparent in [false, true] {
        let got = seen(&How { output: vec![("blanking".into(), json!([64.5, 0, 30, 30]))], transparent, ..Default::default() });
        for y in 0..H {
            for x in 0..W {
                let want = if y < 30 || y >= H - 30 || x < 64 { [0.0, 0.0, 0.0, 1.0] } else { continue };
                assert!((0..4).all(|k| (got.at(x, y)[k] - want[k]).abs() < 5e-5), "{x},{y}: {:?}", got.at(x, y));
            }
        }
        // half of a pixel is half blank, what is beside it is as it was
        let half = got.at(64, 100);
        assert!((half[0] - got.at(65, 100)[0] * 0.5).abs() < 0.01 && half[3] > 0.999, "{half:?}");
        let was = places();
        assert!((0..H).filter(|y| (30..H - 30).contains(y)).all(|y| (65..W).all(|x| (0..3).all(|k| (got.at(x, y)[k] - was.at(x, y)[k]).abs() < 2e-3))));
    }
    // around a picture that is made smaller there is nothing in a clear frame, and black in another one
    let small = S::new([0.0, 0.0], [0.5, 0.5], 0.0, [false, false]);
    let a = seen(&How { output: small.values(""), transparent: true, ..Default::default() });
    assert_eq!((a.at(5, 5)[3], a.at(W / 2, H / 2)[3]), (0.0, 1.0));
    let a = seen(&How { output: small.values(""), ..Default::default() });
    assert_eq!(a.at(5, 5), [0.0, 0.0, 0.0, 1.0]);
    // subtitles
    let with_text = |sized: bool, grade: bool, text: bool| {
        let (mut p, q) = built(&How { output: if sized { vec![("blanking".into(), json!([0, 0, 0, 120])), ("zoom".into(), json!([1.4, 1.4]))] } else { vec![] }, ..Default::default() });
        let (id, tid) = (p.new_id(), p.new_id());
        let mut c = Clip { id, kind: ClipKind::Title, dur: Time::SECOND * 5, ..Default::default() };
        c.gen_params.set_text("text", "MMMM");
        c.gen_params.set_f(schemas::title(), "size", 90.0).unwrap();
        c.gen_params.set(schemas::title(), "position", [0.5, 0.85, 0.0, 0.0], None).unwrap();
        let s = p.seq_mut(q).unwrap();
        if text {
            s.subs = vec![Arc::new(Track { id: tid, kind: TrackKind::Subtitle, clips: vec![Arc::new(c)], ..Default::default() })];
        }
        if grade {
            let mut n = Node { id: 1, ..Default::default() };
            n.params.set(schemas::node(), "gain", [0.5, 1.0, 1.0, 1.0], None).unwrap();
            s.grade = Some(Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() }));
        }
        shot(p, q, &opts(W as u32, H as u32), &places())
    };
    for grade in [false, true] {
        let (plain, sized, bare) = (with_text(false, grade, true), with_text(true, grade, true), with_text(true, grade, false));
        // where the letters are whole they are the same, with the grade of the timeline as ever
        let want = if grade { [0.5, 1.0, 1.0] } else { [1.0; 3] };
        let letters: Vec<usize> = (0..W * H).filter(|i| (0..3).all(|k| (plain.px[*i][k] - want[k]).abs() < 4e-3)).collect();
        assert!(letters.len() > 300, "{}", letters.len());
        for i in &letters {
            assert!((0..3).all(|k| (sized.px[*i][k] - want[k]).abs() < 4e-3), "{i}: {:?}", sized.px[*i]);
        }
        // in the blank part there is nothing else
        let blank = |p: &Pic| (H - 120..H).flat_map(|y| (0..W).map(move |x| (x, y))).filter(|(x, y)| p.at(*x, *y)[..3].iter().any(|v| *v > 5e-5)).count();
        assert!(blank(&bare) == 0 && blank(&sized) > 300, "{} {}", blank(&bare), blank(&sized));
        if grade {
            let up = bare.at(W / 2, 60);
            let was = S::new([0.0, 0.0], [1.4, 1.4], 0.0, [false, false]).back([W as f64 / 2.0 + 0.5, 60.5]);
            assert!((up[0] as f64 - 0.5 * (0.1 + 0.8 * was[0] / W as f64)).abs() < 5e-3, "the picture has the grade once: {up:?}");
        }
    }
}
/// A node inside of its key: what it takes from elsewhere is shown there, the rest is what came in; the key stays, or goes along; mixers see where there is
/// nothing.
#[test]
fn keys_of_sized_nodes() {
    let w = Window { id: 9, kind: WindowType::Linear, params: serde_json::from_value::<ParamSet>(json!({})).unwrap_or_default(), ..Default::default() };
    let window = |cx: f64, cy: f64, hw: f64, hh: f64| {
        let mut w = w.clone();
        for (k, v) in [("center", json!([cx, cy])), ("size", json!([hw, hh])), ("softness", json!([0, 0, 0, 0]))] {
            w.params.set_json(schemas::window(), k, &v, None).unwrap()
        }
        w
    };
    // 120 px to the right, inside of a window
    let s = S::new([120.0, 0.0], [1.0, 1.0], 0.0, [false, false]);
    let in_box = |p: P, cx: f64, cy: f64, hw: f64, hh: f64| (p[0] / W as f64 - cx).abs() < hw && (p[1] / H as f64 - cy).abs() < hh;
    let stays = seen(&How { node: s.values(""), windows: vec![window(0.6, 0.5, 0.1, 0.2)], ..Default::default() });
    came_from(&stays, "a patch", |p| if in_box(p, 0.6, 0.5, 0.1, 0.2) { Some(s.back(p)) } else { Some(p) });
    // the key goes along: what is in the window is seen again, further right
    let moves = [s.values(""), vec![("key_moves".to_string(), json!(true))]].concat();
    let moved = seen(&How { node: moves.clone(), windows: vec![window(0.4, 0.5, 0.1, 0.2)], ..Default::default() });
    came_from(&moved, "a copy", |p| if in_box(s.back(p), 0.4, 0.5, 0.1, 0.2) { Some(s.back(p)) } else { Some(p) });
    // and the key that is handed on is that
    let key = |h: &How| {
        let (p, q) = built(h);
        let clip = p.seq(q).unwrap().video[0].clips[0].id;
        shot(p, q, &RenderOpts { key: Some((clip, 1)), ..opts(W as u32, H as u32) }, &places())
    };
    let k = key(&How { node: moves, windows: vec![window(0.4, 0.5, 0.1, 0.2)], ..Default::default() });
    let at = |p: &Pic, x: f64, y: f64| p.at((x * W as f64) as usize, (y * H as f64) as usize)[0];
    assert!(at(&k, 0.4 + 120.0 / W as f64, 0.5) > 0.99 && at(&k, 0.42, 0.5) < 0.01, "{} {}", at(&k, 0.5875, 0.5), at(&k, 0.42, 0.5));
    // nothing there: no key (a layer mixer shows what is below), and black where the node is alone
    let half = S::new([0.0, 0.0], [0.5, 0.5], 0.0, [false, false]);
    let k = key(&How { node: [half.values(""), vec![("exposure".to_string(), json!(0.3))]].concat(), ..Default::default() });
    assert!(at(&k, 0.1, 0.1) < 0.01 && at(&k, 0.5, 0.5) > 0.99);
    // the corrections of the node are made of what it shows, not of what is not there
    let lifted = seen(&How { node: [half.values(""), vec![("lift".to_string(), json!([0, 0, 0, 0.2]))]].concat(), ..Default::default() });
    assert_eq!(lifted.at(4, 4)[..3], [0.0; 3]);
    let mid = lifted.at(W / 2, H / 2);
    let c = 0.1 + 0.8 * 0.5;
    assert!((mid[0] - (c + 0.2 * (1.0 - c))).abs() < 4e-3, "{mid:?}");
    // one picture small over another: two nodes and a layer mixer
    let mut p = built(&How::default());
    let mut a = Node { id: 2, inputs: vec![0], ..Default::default() };
    set(&mut a.params, schemas::node(), &half.values(""));
    let mut mirror = Node { id: 3, inputs: vec![0], ..Default::default() };
    set(&mut mirror.params, schemas::node(), &[("flip_h".to_string(), json!(true))]);
    let m = Node { id: 4, kind: NodeType::Layer, inputs: vec![3, 2], ..Default::default() };
    let t = p.0.seq(p.1).unwrap().video[0].clips[0].id;
    p.0.clip_mut(p.1, t).unwrap().grade = Some(Arc::new(Grade { nodes: vec![a, mirror, m], output: 4, ..Default::default() }));
    let got = shot(p.0, p.1, &opts(W as u32, H as u32), &places());
    let mir = S::new([0.0, 0.0], [1.0, 1.0], 0.0, [true, false]);
    came_from(&got, "small over mirrored", |p| Some(half.back(p)).filter(|q| inside(*q, 0.0)).or_else(|| Some(mir.back(p))));
}
/// Keyed, each of them is where its values at the moment say; a timeline without sizing costs no pass more.
#[test]
fn keyed_and_for_nothing() {
    let passes = |h: &How| {
        let (p, q) = built(h);
        let p = Arc::new(p);
        let s = p.seq(q).unwrap().clone();
        let f = frame_rgba(&places());
        render_info(&Plan::build(&p, &s, Time::ZERO, &opts(W as u32, H as u32)), &move |_: &Need| Some(f.clone())).1.passes
    };
    let plain = passes(&How::default());
    assert_eq!(passes(&How { output: vec![("zoom".into(), json!([1, 1]))], input: vec![("input_zoom".into(), json!([1, 1]))], ..Default::default() }), plain, "what is set to what it is costs nothing");
    assert_eq!(passes(&How { node: vec![("exposure".into(), json!(0.4))], ..Default::default() }), plain, "a node that is not sized is in the one pass");
    let f = |i: i64| FrameRate::new(24, 1).from_frame(i);
    let mut h = How { output: vec![("blanking".into(), json!([0, 0, 1, 0]))], node: vec![("exposure".into(), json!(0.0)), ("rotation".into(), json!(1.0))], input: vec![("input_rotation".into(), json!(1.0)), ("input_zoom".into(), json!([1.2, 1.2]))], ..Default::default() };
    h.edit = vec![("rotation".into(), json!(1.0))];
    let (mut p, q) = built(&h);
    let keys = |from: [f32; 4], to: [f32; 4]| vec![Keyframe::vec(f(0), from), Keyframe::vec(f(24), to)];
    let clip = p.seq(q).unwrap().video[0].clips[0].id;
    p.seq_mut(q).unwrap().sizing.set_keys(schemas::output_sizing(), "position", keys([0.0; 4], [48.0, 0.0, 0.0, 0.0])).unwrap();
    let c = p.clip_mut(q, clip).unwrap();
    for id in ["rotation", "input_rotation"] {
        c.video.reset(id)
    }
    c.video.set_keys(schemas::clip_video(), "input_position", keys([0.0; 4], [0.0, 24.0, 0.0, 0.0])).unwrap();
    let g = Arc::make_mut(c.grade.as_mut().unwrap());
    g.nodes[0].params.reset("rotation");
    g.nodes[0].params.set_keys(schemas::node(), "zoom", keys([1.0, 1.0, 0.0, 0.0], [2.0, 2.0, 0.0, 0.0])).unwrap();
    let p = Arc::new(p);
    let s = p.seq(q).unwrap().clone();
    let frame = frame_rgba(&places());
    for n in [0, 6, 12, 18] {
        let k = n as f64 / 24.0;
        let got = render_at(&p, &s, f(n), &opts(W as u32, H as u32), &|_: &Need| Some(frame.clone()));
        let (o, z, i) = (S::new([48.0 * k, 0.0], [1.0; 2], 0.0, [false; 2]), S::new([0.0; 2], [1.0 + k; 2], 0.0, [false; 2]), S::new([0.0, 24.0 * k], [1.2; 2], 0.0, [false; 2]));
        came_from(&got, &format!("frame {n}"), |p| {
            if p[1] < 1.0 {
                return None;
            }
            let p = Some(o.back(p)).filter(|p| inside(*p, 0.0)).map(|p| z.back(p))?;
            Some(i.back(p)).filter(|p| inside(*p, 0.0))
        });
    }
    // and what a picture is called says so
    let name = |p: &ProjectRef, n: i64| Plan::build(p, p.seq(q).unwrap(), f(n), &opts(W as u32, H as u32)).recipe().unwrap();
    let still = |x: f32| {
        let (mut p, _) = built(&How::default());
        p.seq_mut(q).unwrap().sizing.set(schemas::output_sizing(), "position", [x, 0.0, 0.0, 0.0], None).unwrap();
        Arc::new(p)
    };
    assert!(name(&still(1.0), 0) != name(&still(2.0), 0) && name(&still(1.0), 0) == name(&still(1.0), 0));
}
/// A stabilised, a blended and a masked clip go the same way: what lies on the picture goes with it.
#[test]
fn outlines_of_a_clip_go_along() {
    let mut s = Setup::space(W as u32, H as u32, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    let input = S::new([60.0, -20.0], [1.4, 1.4], 20.0, [false, false]);
    set(&mut s.clip.video, schemas::clip_video(), &input.values("input_"));
    let mut e = effect("mask", json!({}));
    e.masks = vec![Arc::new(pn_model::vector::VShape::new(7, pn_model::vector::rectangle([0.5, 0.5], [0.2, 0.25])))];
    s.clip.fx = vec![e];
    let (p, q) = s.build();
    let f = frame_rgba(&places());
    let got = render_at(&p, &q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()));
    came_from(&got, "an outline", |p| Some(input.back(p)).filter(|p| (p[0] / W as f64 - 0.5).abs() < 0.2 && (p[1] / H as f64 - 0.5).abs() < 0.25));
    // a place of the frame, in the picture: the way that tracking goes
    let c = &q.video[0].clips[0];
    let m = pn_render::sizing::to_picture(c, Time::ZERO, &q, W as f64, H as f64).unwrap();
    let v = m.apply([0.3, 0.6, 1.0]);
    let want = input.back([0.3 * W as f64, 0.6 * H as f64]);
    assert!((v[0] / v[2] * W as f64 - want[0]).abs() < 1e-3 && (v[1] / v[2] * H as f64 - want[1]).abs() < 1e-3);
}
/// A reference is a picture of the size of the frame.
#[test]
fn a_still_is_sized_where_it_is_compared() {
    let s = S::new([30.0, -12.0], [0.8, 0.7], 25.0, [true, false]);
    let mut x = Still { id: 1, frame: (W as u32, H as u32), ..Default::default() };
    set(&mut x.sizing, schemas::reference_sizing(), &s.values(""));
    let tex = gpu().main.texture_from(W as u32, H as u32, fmt::RGBA16F, bytemuck::cast_slice(&places().px.iter().map(|p| p.map(half::f16::from_f32)).collect::<Vec<_>>()));
    let got = pn_render::sizing::referenced(&x.sizing, &tex, (W as u32, H as u32), &gpu().main).unwrap().expect("it is sized");
    let got = Pic::from_image(&pn_render::read_image(&gpu().main, &got, "rec709").unwrap());
    came_from(&got, "reference", |p| Some(s.back(p)).filter(|p| inside(*p, 0.0)));
    let none = Still::default();
    assert!(pn_render::sizing::referenced(&none.sizing, &tex, (W as u32, H as u32), &gpu().main).unwrap().is_none());
}
