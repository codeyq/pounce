//! color-key-mixer: an external matte is the key of a node. On ramps: the key is the matte's luma or channel, inverted, with gain and offset, blurred, joined with
//! the node's own key and with one that is connected; it lies where the picture lies, frame by frame, and is not there when it is missing.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 320;
const H: usize = 180;
/// What a picture of grey becomes inside of the key.
const LIFT: f64 = 0.5;

struct M {
    s: Setup,
    matte: Id,
}
impl M {
    /// `w`, `h`: the size of the matte.
    fn new(w: u32, h: u32) -> M {
        let mut s = Setup::space(W as u32, H as u32, "rec709");
        s.p.color.defaults.mode = PipelineMode::Bypass;
        let v = VideoStream { width: w, height: h, coded_w: w, coded_h: h, par: 1.0, rate: FrameRate::new(24, 1), frames: 240, duration: Time::SECOND * 10, bit_depth: 10, chroma: 444, ..Default::default() };
        let info = MediaInfo { video: vec![v], duration: Time::SECOND * 10, color_space: "rec709".into(), range_hint: -1, ..Default::default() };
        let matte = s.p.add_media(MediaItem { name: "matte".into(), path: "/matte".into(), info, ..Default::default() });
        M { s, matte }
    }
    fn node(&self, v: Value) -> Node {
        let mut n = Node { id: 1, ..Default::default() };
        n.params.set_json(schemas::node(), "matte", &json!(format!("media:{}", self.matte)), None).unwrap();
        // (inside of the key the picture is half as bright)
        n.params.set_json(schemas::node(), "gain", &json!([LIFT, LIFT, LIFT, 1]), None).unwrap();
        for (k, x) in v.as_object().unwrap() {
            n.params.set_json(schemas::node(), k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
        }
        n
    }
    /// The frame `f` of a flat picture of 0.8, with a matte that is a function of its place and frame.
    fn shot(self, g: Grade, f: i64, matte: impl Fn(f32, f32, i64) -> V4 + Sync + Send) -> Pic {
        let (p, said) = self.shot_said(g, f, matte);
        assert!(said.iter().all(|w| asks(w)), "{said:?}");
        p
    }
    /// The same, and what the render says of it.
    fn shot_said(self, g: Grade, f: i64, matte: impl Fn(f32, f32, i64) -> V4 + Sync + Send) -> (Pic, Vec<String>) {
        let M { mut s, .. } = self;
        s.clip.grade = Some(Arc::new(g));
        let mw = s.p.media.values().find(|m| m.path == "/matte").unwrap().info.video[0].clone();
        let (p, q) = s.build();
        let pic = frame_rgba(&Pic::flat(W, H, [0.8, 0.8, 0.8, 1.0]));
        let look = move |n: &Need| {
            if n.path != "/matte" {
                return Some(pic.clone());
            }
            let i = mw.rate.to_frame(n.t) + n.step as i64;
            Some(frame_rgba_at(&Pic::from_fn(mw.width as usize, mw.height as usize, |_, _, x, y| matte((x as f32 + 0.5) / mw.width as f32, (y as f32 + 0.5) / mw.height as f32, i)), i, n.t))
        };
        let (pic, info) = render_info(&Plan::build(&p, &q, q.rate.from_frame(f), &opts(W as u32, H as u32)), &look);
        assert!(info.complete, "{:?}", info.warnings);
        (pic, info.warnings)
    }
}
type V4 = [f32; 4];
fn one(n: Node) -> Grade {
    Grade { output: n.id, nodes: vec![n], ..Default::default() }
}
fn ramp(u: f32, _: f32, _: i64) -> V4 {
    [u, u, u, 1.0]
}
/// The key that a picture of 0.8 shows.
fn key(c: V4) -> f64 {
    (0.8 - c[0] as f64) / (0.8 * (1.0 - LIFT))
}
fn held(p: &Pic, what: &str, want: impl Fn(f64, f64) -> f64) {
    let mut worst = 0f64;
    for y in (8..H - 8).step_by(3) {
        for x in 8..W - 8 {
            let (u, v) = ((x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / H as f64);
            worst = worst.max((key(p.at(x, y)) - want(u, v)).abs());
        }
    }
    println!("{what}: {worst:.4}");
    assert!(worst < 0.012, "{what}: off by {worst}");
}
#[test]
fn the_key_is_the_ramp() {
    let m = || M::new(W as u32, H as u32);
    let k = m();
    let g = one(k.node(json!({})));
    held(&k.shot(g, 0, ramp), "luma", |u, _| u);
    for (ch, f) in [("red", 0), ("green", 1), ("blue", 2)] {
        let k = m();
        let g = one(k.node(json!({"matte_channel": ch})));
        held(&k.shot(g, 0, |u, v, _| [u, v, 1.0 - u, 1.0]), ch, |u, v| [u, v, 1.0 - u][f]);
    }
    let k = m();
    let g = one(k.node(json!({"matte_channel": "alpha"})));
    held(&k.shot(g, 0, |u, _, _| [1.0, 0.2, 0.4, u]), "alpha", |u, _| u);
    for (v, f) in [
        (json!({"key_invert": true}), (|u: f64| 1.0 - u) as fn(f64) -> f64),
        (json!({"key_gain": 2.0}), |u| (2.0 * u).min(1.0)),
        (json!({"key_offset": -0.3}), |u| (u - 0.3).max(0.0)),
        (json!({"key_gain": 0.5, "key_offset": 0.25, "key_invert": true}), |u| 1.0 - (0.5 * u + 0.25)),
        (json!({"mix": 0.4}), |u| 0.4 * u),
    ] {
        let k = m();
        let g = one(k.node(v.clone()));
        held(&k.shot(g, 0, ramp), &v.to_string(), |u, _| f(u));
    }
    // the matte is smaller than the picture and lies over all of it
    let k = M::new(160, 90);
    let g = one(k.node(json!({})));
    held(&k.shot(g, 0, ramp), "half the size", |u, _| u);
}
#[test]
fn it_meets_the_other_keys() {
    let window = || {
        let mut w = Window { id: 9, kind: WindowType::Linear, ..Default::default() };
        for (k, v) in [("center", json!([0.5, 0.25])), ("size", json!([0.6, 0.25])), ("softness", json!([0, 0, 0, 0]))] {
            w.params.set_json(schemas::window(), k, &v, None).unwrap()
        }
        w
    };
    let up = |v: f64| if v < 0.5 { 1.0 } else { 0.0 };
    let near = |v: f64| (v - 0.5).abs() < 0.02;
    for (how, f) in [("multiply", (|a: f64, b: f64| a * b) as fn(f64, f64) -> f64), ("add", |a, b| (a + b).min(1.0)), ("subtract", |a, b| (a - b).max(0.0)), ("max", f64::max), ("min", f64::min)] {
        let k = M::new(W as u32, H as u32);
        let mut n = k.node(json!({"key_combine": how}));
        n.windows = vec![window()];
        let p = k.shot(one(n), 0, ramp);
        held(&p, how, |u, v| if near(v) { key(p.at((u * W as f64) as usize, (v * H as f64) as usize)) } else { f(up(v), u) });
    }
    // a matte node hands its key on; another node has it connected, and a matte of its own as well
    let k = M::new(W as u32, H as u32);
    let mut a = k.node(json!({"key_gain": 0.5}));
    a.params.reset("gain");
    let mut b = k.node(json!({"key_invert": true}));
    (b.id, b.key_in) = (2, 1);
    b.params.reset("matte");
    let p = k.shot(Grade { nodes: vec![a.clone(), b.clone()], output: 2, ..Default::default() }, 0, ramp);
    held(&p, "connected", |u, _| 1.0 - 0.5 * u);
    let k = M::new(W as u32, H as u32);
    let mut b = k.node(json!({}));
    (b.id, b.key_in) = (2, 1);
    let p = k.shot(Grade { nodes: vec![a, b], output: 2, ..Default::default() }, 0, ramp);
    held(&p, "both", |u, _| 0.5 * u * u);
    // blurred: the middle of a step is half, and as far from it as the blur reaches it is whole
    let k = M::new(W as u32, H as u32);
    let g = one(k.node(json!({"key_blur": 20.0})));
    let p = k.shot(g, 0, |u, _, _| if u < 0.5 { [0.0, 0.0, 0.0, 1.0] } else { [1.0; 4] });
    let at = |x: usize| key(p.at(x, H / 2));
    assert!(((at(W / 2 - 1) + at(W / 2)) * 0.5 - 0.5).abs() < 0.02 && at(W / 2 - 60) < 0.01 && at(W / 2 + 60) > 0.99, "{} {} {}", at(W / 2 - 1), at(W / 2 - 60), at(W / 2 + 60));
    assert!(at(W / 2 - 8) > 0.1 && at(W / 2 + 8) < 0.9, "it is blurred: {} {}", at(W / 2 - 8), at(W / 2 + 8));
}
/// Where the picture is moved, turned and made smaller the matte is too, inside of its frame as well; frame by frame, with an offset, in a clip that begins
/// later and plays faster.
#[test]
fn it_lies_on_the_picture_frame_by_frame() {
    // a square in the middle of the matte
    let square = |u: f32, v: f32, _: i64| if (u - 0.5).abs() < 0.1 && (v - 0.5).abs() < 0.1 { [1.0; 4] } else { [0.0, 0.0, 0.0, 1.0] };
    let mut k = M::new(W as u32, H as u32);
    for (id, v) in [("zoom", json!([0.5, 0.5])), ("position", json!([40, 20])), ("input_zoom", json!([1.5, 1.5]))] {
        k.s.clip.video.set_json(schemas::clip_video(), id, &v, None).unwrap()
    }
    let g = one(k.node(json!({})));
    let p = k.shot(g, 0, square);
    let (cx, cy) = (W as f64 / 2.0 + 40.0, H as f64 / 2.0 + 20.0);
    let (hx, hy) = (0.1 * W as f64 * 0.75, 0.1 * H as f64 * 0.75);
    for (x, y, inside) in [(cx, cy, true), (cx + hx - 2.0, cy, true), (cx + hx + 2.0, cy, false), (cx, cy - hy + 2.0, true), (cx, cy - hy - 2.0, false), (cx - hx - 2.0, cy, false)] {
        let c = p.at(x as usize, y as usize);
        assert!((key(c) - inside as u8 as f64).abs() < 0.03, "{x} {y}: {c:?}");
    }
    let shade = |_: f32, _: f32, i: i64| [i as f32 / 100.0, i as f32 / 100.0, i as f32 / 100.0, 1.0];
    for (src, speed, offset, f) in [(0i64, 1.0, 0, 0i64), (0, 1.0, 0, 17), (24, 1.0, 0, 5), (12, 2.0, 0, 10), (0, 1.0, 9, 10), (30, 1.0, -6, 4)] {
        let mut k = M::new(W as u32, H as u32);
        (k.s.clip.src_in, k.s.clip.speed) = (FrameRate::new(24, 1).from_frame(src), speed);
        let g = one(k.node(json!({"matte_offset": offset})));
        let p = k.shot(g, f, shade);
        let want = (src as f64 + f as f64 * speed + offset as f64) / 100.0;
        assert!((key(p.at(W / 2, H / 2)) - want).abs() < 0.012, "{src} {speed} {offset} {f}: {} not {want}", key(p.at(W / 2, H / 2)));
    }
}
/// One that begins later than its clip, in whatever way that runs through its file: frame by frame beside it, and before its beginning its node keys nothing and
/// says so (nothing is made up of a matte where it has no picture).
#[test]
fn it_begins_later_than_its_clip() {
    let r = FrameRate::new(24, 1);
    // (what is before the beginning of the matte is told from its first frame by its light)
    let shade = |_: f32, _: f32, i: i64| [0.2 + i as f32 / 100.0, 0.2 + i as f32 / 100.0, 0.2 + i as f32 / 100.0, 1.0];
    type Way = (&'static str, fn(&mut Clip), fn(f64) -> f64);
    let ways: [Way; 6] = [
        ("as it is", |_| (), |f| f),
        ("from frame 3 on", |c| c.src_in = FrameRate::new(24, 1).from_frame(3), |f| 3.0 + f),
        ("twice as fast", |c| c.speed = 2.0, |f| 2.0 * f),
        ("backwards", |c| (c.reverse, c.dur) = (true, FrameRate::new(24, 1).from_frame(20)), |f| 19.0 - f),
        ("a ramp", |c| { let r = FrameRate::new(24, 1); c.remap = [(0, 0), (10, 5), (30, 45)].map(|(t, s)| RemapPoint { t: r.from_frame(t), src: r.from_frame(s), interp: Interp::Linear, ..Default::default() }).to_vec() }, |f| if f < 10.0 { f / 2.0 } else { 5.0 + (f - 10.0) * 2.0 }),
        ("a frame that stands", |c| (c.freeze, c.src_in) = (true, FrameRate::new(24, 1).from_frame(8)), |_| 8.0),
    ];
    for (what, way, at) in ways {
        for offset in [-5i64, -12, 4] {
            for f in [0i64, 2, 8, 14] {
                let mut k = M::new(W as u32, H as u32);
                way(&mut k.s.clip);
                assert!(r.to_frame(k.s.clip.dur) > 14, "{what}");
                let g = one(k.node(json!({"matte_offset": offset})));
                let (p, said) = k.shot_said(g, f, shade);
                let there = at(f as f64) + offset as f64;
                let beyond = there < 0.0;
                let want = if beyond { 0.0 } else { 0.2 + there.floor() / 100.0 };
                assert!((key(p.at(W / 2, H / 2)) - want).abs() < 0.006, "{what}, offset {offset}, frame {f}: {} not {want}", key(p.at(W / 2, H / 2)));
                let told = said.iter().filter(|w| w.as_str() == pn_model::mattes::BEYOND).count();
                assert!(said.iter().all(|w| asks(w) || w.as_str() == pn_model::mattes::BEYOND) && told == beyond as usize, "{what}, offset {offset}, frame {f}: {said:?}");
            }
        }
    }
}
/// Where the picture is mirrored, upright or turned in space the matte is too.
#[test]
fn it_is_mirrored_with_the_picture() {
    for (id, f) in [("flip_h", (|u: f64, _: f64| 1.0 - u) as fn(f64, f64) -> f64), ("flip_v", |u, _| u), ("input_flip_h", |u, _| 1.0 - u)] {
        let mut k = M::new(W as u32, H as u32);
        k.s.clip.video.set_json(schemas::clip_video(), id, &json!(true), None).unwrap();
        let g = one(k.node(json!({})));
        held(&k.shot(g, 0, ramp), id, f);
    }
    let mut k = M::new(W as u32, H as u32);
    k.s.clip.video.set_json(schemas::clip_video(), "flip_v", &json!(true), None).unwrap();
    let g = one(k.node(json!({})));
    held(&k.shot(g, 0, |_, v, _| [v, v, v, 1.0]), "upside down", |_, v| 1.0 - v);
}
#[test]
fn what_is_missing_keys_nothing_and_says_so() {
    let k = M::new(W as u32, H as u32);
    let g = one(k.node(json!({})));
    let M { mut s, matte, .. } = k;
    s.clip.grade = Some(Arc::new(g));
    let m = s.p.media.get_mut(&matte).unwrap();
    Arc::make_mut(m).offline = true;
    let (p, q) = s.build();
    let pic = frame_rgba(&Pic::flat(W, H, [0.8, 0.8, 0.8, 1.0]));
    let (got, info) = render_info(&Plan::build(&p, &q, Time::ZERO, &opts(W as u32, H as u32)), &move |_: &Need| Some(pic.clone()));
    assert!((got.at(W / 2, H / 2)[0] - 0.8).abs() < 4e-3 && info.warnings.iter().any(|w| w.contains("external matte")), "{:?} {:?}", got.at(W / 2, H / 2), info.warnings);
    // a grade without one needs no picture more, and no pass
    let need = |matte: bool| {
        let k = M::new(W as u32, H as u32);
        let mut n = k.node(json!({}));
        if !matte {
            n.params.reset("matte")
        }
        let M { mut s, .. } = k;
        s.clip.grade = Some(Arc::new(one(n)));
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, Time::ZERO, &opts(W as u32, H as u32));
        (plan.all_needs().len(), plan.recipe().unwrap())
    };
    assert_eq!((need(false).0, need(true).0), (1, 2));
    assert_ne!(need(false).1, need(true).1);
}
