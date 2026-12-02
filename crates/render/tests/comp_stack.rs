//! Compositions and compound clips of stacks (comp-clip, multi-compound, comp-graph; by QA): a composition that nobody has touched is the stack of clips that it was made of: pictures that move, every way to lie over each
//! other, fades, dissolves, hidden tracks, adjustment layers, what lies below that was not chosen.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 160;
const H: u32 = 90;
const R: FrameRate = FrameRate::new(24, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct B(Project, Vec<Id>);
impl B {
    fn new() -> B {
        let mut p = Project::default();
        let ids = ["/a", "/b", "/c"]
            .iter()
            .map(|n| {
                let v = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: R, frames: 2400, duration: f(2400), bit_depth: 10, chroma: 444, ..Default::default() };
                let info = MediaInfo { video: vec![v], duration: f(2400), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
                p.add_media(MediaItem { name: n.to_string(), path: n.to_string(), info, ..Default::default() })
            })
            .collect();
        B(p, ids)
    }
    fn clip(&mut self, m: usize, a: i64, n: i64, video: Value) -> Clip {
        let mut c = Clip { id: self.0.new_id(), media: self.1[m], start: f(a), dur: f(n), src_in: f(100), ..Default::default() };
        for (k, x) in video.as_object().unwrap() {
            c.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        c
    }
    fn seq(&mut self, tracks: Vec<(bool, Vec<Clip>)>) -> Id {
        let video = tracks
            .into_iter()
            .map(|(muted, c)| {
                let id = self.0.new_id();
                Arc::new(Track { id, muted, clips: c.into_iter().map(Arc::new).collect(), ..Default::default() })
            })
            .collect();
        self.0.add_sequence(Sequence { width: W, height: H, rate: R, video, ..Default::default() })
    }
}
fn frames(n: &Need) -> Option<FrameRef> {
    let i = R.to_frame(n.t).max(0) + n.step as i64;
    let k = n.path.as_bytes()[1] as f32 * 0.9 + i as f32 * 0.17;
    Some(frame(&Pic::from_fn(W as usize, H as usize, |x, y, _, _| [0.5 + 0.4 * (x * 4.0 + k).sin(), 0.5 + 0.4 * (y * 5.0 - k * 1.3).cos(), 0.5 + 0.3 * (x + y + k).sin(), 1.0])))
}
/// The largest difference at these frames between the stack and what it became, or the refusal.
fn off(b: &B, s: Id, chosen: &[Id], at: &[i64]) -> Result<f32, String> {
    let mut q = b.0.clone();
    comp_of_clips(&mut q, s, chosen, "").map_err(|e| format!("{e:#}"))?;
    Ok(apart(b, q, s, at))
}
/// The same of a compound clip, and of what it is when it is taken apart again.
fn nested(b: &B, s: Id, chosen: &[Id], at: &[i64]) -> Result<f32, String> {
    let mut q = b.0.clone();
    let (_, clip) = make_compound(&mut q, s, chosen, "").map_err(|e| format!("{e:#}"))?;
    let a = apart(b, q.clone(), s, at);
    decompose(&mut q, s, clip).map_err(|e| format!("taken apart: {e:#}"))?;
    Ok(a.max(apart(b, q, s, at)))
}
fn apart(b: &B, q: Project, s: Id, at: &[i64]) -> f32 {
    let (plain, comp) = (Arc::new(b.0.clone()), Arc::new(q));
    let o = opts(W, H);
    at
        .iter()
        .map(|n| {
            let x = render_at(&plain, plain.seq(s).unwrap(), f(*n), &o, &frames);
            let y = render_at(&comp, comp.seq(s).unwrap(), f(*n), &o, &frames);
            max_diff(&x, &y)
        })
        .fold(0.0, f32::max)
}
#[test]
fn an_untouched_composition_is_its_stack() {
    let refused = stacks(off);
    // no more is refused than what cannot be: a compound clip refuses the same (and one clip with a mode, which a composition keeps on the clip)
    let mut compound = stacks(nested);
    compound.retain(|w| !["one: screened", "two on one track, both screened"].contains(&w.as_str()));
    assert_eq!(refused, compound);
    assert_eq!(refused.len(), 16, "{refused:#?}");
}
#[test]
fn an_untouched_compound_is_its_stack() {
    stacks(nested);
}
/// What was refused.
fn stacks(of: fn(&B, Id, &[Id], &[i64]) -> Result<f32, String>) -> Vec<String> {
    let (mut said, mut refused) = (vec![], vec![]);
    let mut check = |what: &str, b: &B, s: Id, chosen: &[Id], at: &[i64], tol: f32| match of(b, s, chosen, at) {
        Ok(d) if d <= tol => eprintln!("{what}: {d:.4}"),
        Ok(d) => said.push(format!("{what}: off by {d:.4}")),
        Err(e) => {
            eprintln!("{what}: refused: {e}");
            refused.push(what.to_string())
        }
    };
    // one clip: speeds, keys, fades, effects, crops
    for (what, change) in [
        ("plain", Box::new(|_: &mut Clip| {}) as Box<dyn Fn(&mut Clip)>),
        ("twice as fast", Box::new(|c: &mut Clip| c.speed = 2.0)),
        ("slow", Box::new(|c: &mut Clip| c.speed = 0.4)),
        ("backwards", Box::new(|c: &mut Clip| c.reverse = true)),
        ("backwards and fast", Box::new(|c: &mut Clip| (c.reverse, c.speed) = (true, 1.5))),
        ("frozen", Box::new(|c: &mut Clip| c.freeze = true)),
        ("fades", Box::new(|c: &mut Clip| (c.fade_in, c.fade_out) = (f(12), f(20)))),
        ("keyed", Box::new(|c: &mut Clip| {
            c.key_origin = f(10);
            c.video.set_keys(schemas::clip_video(), "position", vec![Keyframe::vec(f(0), [0.0, 0.0, 0.0, 0.0]), Keyframe::vec(f(40), [40.0, 20.0, 0.0, 0.0])]).unwrap()
        })),
        ("turned, cropped, half there", Box::new(|c: &mut Clip| {
            for (k, v) in [("rotation", json!(17)), ("crop", json!([20, 5, 0, 10])), ("opacity", json!(60)), ("zoom", json!([0.7, 0.9])), ("crop_soft", json!(8))] {
                c.video.set_json(schemas::clip_video(), k, &v, None).unwrap()
            }
        })),
        ("a dissolve at its head and tail", Box::new(|c: &mut Clip| {
            c.head = Some(Transition { dur: f(16), ..Default::default() });
            c.tail = Some(Transition { dur: f(16), ..Default::default() })
        })),
        ("blurred", Box::new(|c: &mut Clip| c.fx = vec![Effect::new(900_000, "gaussian_blur")])),
        ("screened", Box::new(|c: &mut Clip| c.video.set_json(schemas::clip_video(), "blend", &json!("screen"), None).unwrap())),
        ("blended frames", Box::new(|c: &mut Clip| (c.speed, c.retime) = (0.3, RetimeMode::Blend))),
    ] {
        let mut b = B::new();
        let below = b.clip(1, 0, 96, json!({}));
        let mut c = b.clip(0, 10, 60, json!({}));
        change(&mut c);
        let id = c.id;
        let s = b.seq(vec![(false, vec![below]), (false, vec![c])]);
        b.0.next_id = b.0.next_id.max(900_001);
        check(&format!("one: {what}"), &b, s, &[id], &[10, 15, 22, 40, 60, 69], 0.012);
    }
    // two clips over one that was not chosen, with every blend mode at the lower one
    for mode in ["normal", "multiply", "screen", "add", "difference"] {
        for low in [false, true] {
            let mut b = B::new();
            let under = b.clip(1, 0, 96, json!({}));
            let x = b.clip(0, 0, 96, json!({"zoom": [0.8, 0.8], "opacity": 70, "blend": if low { mode } else { "normal" }}));
            let y = b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5], "opacity": 80, "blend": if low { "normal" } else { mode }}));
            let ids = [x.id, y.id];
            let s = b.seq(vec![(false, vec![under]), (false, vec![x]), (false, vec![y])]);
            check(&format!("two over one, {mode} at the {}", if low { "lower" } else { "upper" }), &b, s, &ids, &[5, 50], 0.012);
            // and nothing below
            let mut b = B::new();
            let x = b.clip(0, 0, 96, json!({"blend": if low { mode } else { "normal" }}));
            let y = b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5], "opacity": 80, "blend": if low { "normal" } else { mode }}));
            let ids = [x.id, y.id];
            let s = b.seq(vec![(false, vec![x]), (false, vec![y])]);
            check(&format!("two over nothing, {mode} at the {}", if low { "lower" } else { "upper" }), &b, s, &ids, &[5, 50], 0.012);
        }
    }
    // a hidden track, a clip that is switched off
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let y = b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5]}));
        let ids = [x.id, y.id];
        let s = b.seq(vec![(false, vec![x]), (true, vec![y])]);
        check("the upper track is hidden", &b, s, &ids, &[5, 50], 0.012);
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let y = Clip { enabled: false, ..b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5]})) };
        let ids = [x.id, y.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![y])]);
        check("the upper clip is off", &b, s, &ids, &[5, 50], 0.012);
    }
    // a layer that changes what is below it
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let mut a = Clip { kind: ClipKind::Adjustment, media: 0, src_in: Time::ZERO, ..b.clip(0, 20, 60, json!({})) };
        a.fx = vec![Effect { id: b.0.new_id(), ..effect("gaussian_blur", json!({"radius": 60})) }];
        let ids = [x.id, a.id];
        let s = b.seq(vec![(false, vec![x.clone()]), (false, vec![a])]);
        check("with an adjustment layer that blurs", &b, s, &ids, &[5, 30, 70], 0.012);
        let mut d = Clip { kind: ClipKind::Adjustment, media: 0, src_in: Time::ZERO, ..b.clip(0, 20, 60, json!({})) };
        d.fx = vec![Effect { id: b.0.new_id(), ..effect("invert", json!({})) }];
        let ids = [x.id, d.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![d])]);
        check("with an adjustment layer that inverts", &b, s, &ids, &[5, 30, 70], 0.012);
    }
    // two clips on one track with a dissolve; parts that begin and end apart
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 48, json!({}));
        let mut y = b.clip(1, 48, 48, json!({}));
        y.head = Some(Transition { dur: f(16), ..Default::default() });
        let ids = [x.id, y.id];
        let s = b.seq(vec![(false, vec![x, y])]);
        check("two with a dissolve", &b, s, &ids, &[5, 42, 47, 48, 53, 80], 0.012);
        let mut b = B::new();
        let x = b.clip(0, 0, 60, json!({}));
        let y = b.clip(1, 30, 60, json!({"zoom": [0.6, 0.6], "position": [30, 10]}));
        let z = b.clip(2, 70, 40, json!({"zoom": [0.3, 0.3], "position": [-30, 10], "opacity": 50}));
        let ids = [x.id, y.id, z.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![y]), (false, vec![z])]);
        check("three that begin and end apart", &b, s, &ids, &[5, 35, 59, 60, 75, 95, 109], 0.012);
    }
    // a track between them that was not chosen
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let m = b.clip(1, 0, 96, json!({"zoom": [0.6, 0.6], "position": [20, 0]}));
        let y = b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5], "position": [-20, 0]}));
        let ids = [x.id, y.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![m]), (false, vec![y])]);
        check("one between them that was not chosen", &b, s, &ids, &[5], 0.012);
    }
    // a title over footage
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let mut t = Clip { kind: ClipKind::Title, media: 0, src_in: Time::ZERO, ..b.clip(0, 10, 60, json!({"opacity": 80, "rotation": 10})) };
        t.gen_params.set_json(schemas::title(), "text", &json!("Judge"), None).unwrap();
        let ids = [x.id, t.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![t.clone()])]);
        check("a title over footage", &b, s, &ids, &[5, 30, 69], 0.012);
        check("a title alone", &b, s, &[t.id], &[12, 30, 69], 0.012);
    }
    // other displays: of the project, of this timeline alone
    for (what, of_project, of_timeline) in [("PQ", "pq", ""), ("HLG here", "rec709", "hlg"), ("P3", "display-p3", ""), ("PQ, and Rec.709 here", "pq", "rec709")] {
        let mut b = B::new();
        b.0.color.output = of_project.into();
        let x = b.clip(0, 0, 96, json!({}));
        let y = b.clip(1, 0, 96, json!({"zoom": [0.8, 0.8], "opacity": 45}));
        let z = b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5], "opacity": 60, "blend": "multiply", "position": [-10, 8]}));
        let ids = [x.id, y.id, z.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![y]), (false, vec![z])]);
        b.0.seq_mut(s).unwrap().output = of_timeline.into();
        check(what, &b, s, &ids, &[5, 50], 0.012);
    }
    // modes: of both clips of a track, of one of them, of several tracks over each other
    for (what, first, then) in [("both screened", "screen", "screen"), ("one multiplied", "normal", "multiply"), ("two modes", "screen", "difference")] {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let y = b.clip(1, 0, 48, json!({"zoom": [0.6, 0.6], "blend": first, "opacity": 80}));
        let z = b.clip(2, 48, 48, json!({"zoom": [0.5, 0.5], "blend": then}));
        let ids = [x.id, y.id, z.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![y, z])]);
        check(&format!("over one, two on a track: {what}"), &b, s, &ids, &[5, 47, 48, 80], 0.012);
        if first == then {
            check(&format!("two on one track, {what}"), &b, s, &ids[1..], &[5, 47, 48, 80], 0.012);
        }
    }
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let y = b.clip(1, 0, 96, json!({"zoom": [0.7, 0.7], "blend": "overlay", "opacity": 70}));
        let z = b.clip(2, 10, 60, json!({"zoom": [0.5, 0.5], "blend": "color_dodge"}));
        let mut w = b.clip(0, 20, 60, json!({"zoom": [0.3, 0.3], "position": [30, 0]}));
        w.video.set_keys(schemas::clip_video(), "blend", vec![Keyframe::vec(f(0), [0.0; 4]), Keyframe::vec(f(40), [1.0, 0.0, 0.0, 0.0])]).unwrap();
        let ids = [x.id, y.id, z.id, w.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![y]), (false, vec![z]), (false, vec![w])]);
        check("four with modes, one of them keyed", &b, s, &ids, &[5, 15, 40, 65, 75, 90], 0.012);
        check("the upper two of four with modes", &b, s, &ids[2..], &[15, 40], 0.012);
    }
    // a track that is solo, tracks that are all hidden
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let y = b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5], "opacity": 50}));
        let z = b.clip(1, 0, 96, json!({"zoom": [0.3, 0.3]}));
        let ids = [x.id, y.id, z.id];
        let mut q = B(b.0.clone(), b.1.clone());
        let s = b.seq(vec![(false, vec![x.clone()]), (false, vec![y.clone()]), (false, vec![z.clone()])]);
        Arc::make_mut(&mut b.0.seq_mut(s).unwrap().video[1]).solo = true;
        check("the middle of three is solo", &b, s, &ids, &[5, 50], 0.012);
        check("the middle of three is solo, and the others are chosen", &b, s, &[ids[0], ids[2]], &[5, 50], 0.012);
        let s = q.seq(vec![(false, vec![x]), (true, vec![y]), (true, vec![z])]);
        check("the upper two are hidden and chosen", &q, s, &ids[1..], &[5, 50], 0.012);
    }
    // a transition with a neighbour that was not chosen, on the one and on the other side
    for (what, right) in [("behind", true), ("before", false)] {
        let mut b = B::new();
        let x = b.clip(0, 0, 48, json!({}));
        let mut y = b.clip(1, 48, 48, json!({}));
        y.head = Some(Transition { dur: f(16), ..Default::default() });
        let z = b.clip(2, if right { 48 } else { 0 }, 48, json!({"zoom": [0.4, 0.4], "opacity": 70}));
        let ids = [if right { y.id } else { x.id }, z.id];
        let s = b.seq(vec![(false, vec![x, y]), (false, vec![z])]);
        check(&format!("a dissolve with one {what} that was not chosen"), &b, s, &ids, &[5, 41, 45, 47, 48, 52, 54, 80], 0.012);
        // and where nothing else is seen during it: it is that of the whole
        let mut b = B::new();
        let x = b.clip(0, 0, 48, json!({"zoom": [0.8, 0.8]}));
        let mut y = b.clip(1, 48, 48, json!({"zoom": [0.8, 0.8]}));
        y.head = Some(Transition { dur: f(16), ..Default::default() });
        let z = b.clip(2, if right { 70 } else { 10 }, 20, json!({"zoom": [0.4, 0.4], "opacity": 70}));
        let ids = [if right { y.id } else { x.id }, z.id];
        let s = b.seq(vec![(false, vec![x, y]), (false, vec![z])]);
        check(&format!("a dissolve with one {what} that was not chosen, of one alone"), &b, s, &ids, &[5, 15, 41, 45, 47, 48, 52, 54, 75, 92], 0.012);
    }
    // effects of a track, of one that goes in and of the one it lies on
    for (what, on) in [("lower", 0), ("upper", 1)] {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let y = b.clip(2, 0, 96, json!({"zoom": [0.5, 0.5], "opacity": 70}));
        let ids = [x.id, y.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![y])]);
        let fx = Effect { id: b.0.new_id(), ..effect("invert", json!({})) };
        Arc::make_mut(&mut b.0.seq_mut(s).unwrap().video[on]).fx = vec![fx];
        check(&format!("the {what} track has an effect"), &b, s, &ids, &[5, 50], 0.012);
        check(&format!("the {what} track has an effect, and its clip is chosen"), &b, s, &ids[on..=on], &[5, 50], 0.012);
    }
    // a compound clip and a composition among them
    {
        let mut b = B::new();
        let x = b.clip(0, 0, 96, json!({}));
        let y = b.clip(1, 0, 96, json!({"zoom": [0.7, 0.7], "opacity": 60}));
        let z = b.clip(2, 10, 60, json!({"zoom": [0.5, 0.5], "opacity": 50}));
        let ids = [x.id, y.id, z.id];
        let s = b.seq(vec![(false, vec![x]), (false, vec![y]), (false, vec![z])]);
        let (_, one) = make_compound(&mut b.0, s, &ids[..2], "").unwrap();
        check("a compound clip and one over it", &b, s, &[one, ids[2]], &[5, 30, 80], 0.012);
        let (two, _) = comp_of_clips(&mut b.0, s, &[one], "").unwrap();
        check("a composition and one over it", &b, s, &[two, ids[2]], &[5, 30, 80], 0.012);
    }
    assert!(said.is_empty(), "{}", said.join("\n"));
    refused
}
/// Shapes of frames and images outside of the frame are kept until they are asked for (domain of definition).
#[test]
fn what_lies_outside_of_the_frame_is_kept() {
    let pic = |kind: Option<(&str, Value)>| {
        let (p, s) = Setup::space(W, H, "rec709").build();
        let mut p = Project::clone(&p);
        let sid = s.id;
        let clip = s.video[0].clips[0].id;
        let (_, g) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
        let add = |p: &mut Project, kind: &str, v: Value| {
            let k = comp_kinds::kind(kind).unwrap();
            let mut params = ParamSet::default();
            for (id, x) in v.as_object().unwrap() {
                params.set_json(k.schema, id, x, None).unwrap()
            }
            add_comp_node(p, g, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
        };
        // a star far to the right of the frame, something that is no transform, and back into the middle
        let shape = add(&mut p, "shape", json!({"type": "star", "size": [300, 300], "center": [if kind.is_some() { 1.6 } else { 0.5 }, 0.5], "fill_color": "#ff8000"}));
        let mut last = shape;
        if let Some((k, v)) = &kind {
            let n = add(&mut p, k, v.clone());
            connect_comp_nodes(&mut p, g, last, n, 0).unwrap();
            let t = add(&mut p, "transform", json!({"center": [-0.6, 0.5]}));
            connect_comp_nodes(&mut p, g, n, t, 0).unwrap();
            last = t;
        }
        connect_comp_nodes(&mut p, g, last, 0, 0).unwrap();
        let p = Arc::new(p);
        render_at(&p, p.seq(sid).unwrap(), Time::SECOND, &RenderOpts { transparent: true, ..opts(W, H) }, &frames)
    };
    let here = pic(None);
    assert!(here.px.iter().any(|p| p[3] > 0.99));
    let mut said = vec![];
    for (k, v) in [
        ("gain", json!({"saturation": 1.0001})),
        ("matte", json!({"gamma": 1.0001})),
        ("fx.gaussian_blur", json!({"radius": 0.01})),
        ("grade", json!({"exposure": 0.0001})),
        ("gamut", json!({"from": "rec709", "to": "rec709"})),
        ("crop", json!({})),
        ("transform", json!({"rotation": 0.0001})),
    ] {
        let d = max_diff(&here, &pic(Some((k, v.clone()))));
        eprintln!("{k}: {d:.4}");
        if d > 0.02 {
            said.push(format!("{k} {v}: {d:.4}"));
        }
    }
    eprintln!("lost: {said:?}");
    assert!(said.iter().all(|s| s.starts_with("crop")), "{said:?}");
}

/// Every node that takes a picture and gives one: beside the frame it does what it does in it, or its information says that it is of the frame alone.
/// On every side, with settings that change the picture.
#[test]
fn nodes_keep_their_domain_or_say_so() {
    use comp_kinds::{PortType, flags, kind};
    let set = |k: &str| -> Value {
        match k {
            "fx.gaussian_blur" | "fx.box_blur" | "fx.lens_blur" | "fx.soft_focus" => json!({"radius": 40}),
            "fx.directional_blur" => json!({"length": 60, "angle": 30}),
            "fx.glow" => json!({"threshold": 0.1, "radius": 60}),
            "fx.halation" | "fx.diffusion" => json!({}),
            "fx.drop_shadow" => json!({"distance": 40, "blur": 20, "opacity": 100}),
            "fx.border" => json!({"width": 20}),
            "fx.matte_tools" => json!({"grow": 12, "blur": 10}),
            "fx.luma_key" => json!({"low": 0.5}),
            // (its dither lies on the pixels)
            "fx.deband" => json!({"grain": 0, "strength": 100}),
            "filter.grain" => json!({"amount": 0}),
            "grade" => json!({"exposure": 0.8, "contrast": 1.2, "blur": 8, "sharpen": 60, "qual_on": true, "qual_hue": [0.1, 0.3, 0.05]}),
            "blur" | "glow" | "shadow" => json!({"radius": 40}),
            "edge" => json!({"amount": 100}),
            _ => json!({}),
        }
    };
    // a node over a star whose middle lies at `at`, moved back; None: the node is not there
    let pic = |node: Option<&str>, at: [f64; 2]| {
        let (p, s) = Setup::space(W, H, "rec709").build();
        let mut p = Project::clone(&p);
        let sid = s.id;
        let clip = s.video[0].clips[0].id;
        let (_, g) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
        let add = |p: &mut Project, kind: &str, v: Value| {
            let k = comp_kinds::kind(kind).unwrap();
            let mut params = ParamSet::default();
            for (id, x) in v.as_object().unwrap() {
                if k.schema.def(id).is_some() {
                    params.set_json(k.schema, id, x, None).unwrap()
                }
            }
            add_comp_node(p, g, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
        };
        let mut last = add(&mut p, "shape", json!({"type": "star", "size": [300, 300], "center": at, "fill_color": "#ff8000", "stroke": true, "stroke_width": 20, "stroke_color": "#2060ff"}));
        if let Some(k) = node {
            let n = add(&mut p, k, set(k));
            connect_comp_nodes(&mut p, g, last, n, 0).unwrap();
            // (how much of it where: everywhere)
            if k == "filter.vari_blur" {
                let m = add(&mut p, "mask.rect", json!({"size": [4, 4]}));
                connect_comp_nodes(&mut p, g, m, n, 1).unwrap()
            }
            last = n
        }
        if at != [0.5, 0.5] {
            let t = add(&mut p, "transform", json!({"center": [1.0 - at[0], 1.0 - at[1]]}));
            connect_comp_nodes(&mut p, g, last, t, 0).unwrap();
            last = t
        }
        connect_comp_nodes(&mut p, g, last, 0, 0).unwrap();
        let p = Arc::new(p);
        render_at(&p, p.seq(sid).unwrap(), Time::SECOND, &RenderOpts { transparent: true, ..opts(W, H) }, &frames)
    };
    let plain = pic(None, [0.5, 0.5]);
    // what moves the picture, or is made of other times, is none of it
    let moves = ["transform", "corner_pin", "stabilize", "stabilise", "perspective", "crop", "letterbox", "tiles", "distort", "displace", "mirror", "kaleidoscope", "warp", "lens", "warp.polar", "shape.halftone"];
    let (mut said, mut kept, mut acting, mut of_frame) = (vec![], vec![], 0, vec![]);
    for k in comp_kinds::all() {
        let i = kind(&k).unwrap();
        let takes = i.ports.first().is_some_and(|p| p.ty == PortType::Image) && i.out == PortType::Image;
        if !takes || i.is(flags::SOURCE) || i.is(flags::TIME) || i.is(flags::GROUP) || moves.iter().any(|m| k == *m || k.starts_with("planar") || k.starts_with("track")) {
            continue;
        }
        if i.is(flags::FRAME) {
            of_frame.push(k);
            continue;
        }
        let here = pic(Some(&k), [0.5, 0.5]);
        acting += (max_diff(&here, &plain) > 0.02) as usize;
        // (by even numbers of pixels: some of what is done is done at half the size; the last two lie across the edge of the frame)
        for at in [[1.6, 0.5], [-0.6, 0.5], [0.5, 1.7], [0.5, -0.7], [1.0, 0.5], [0.5, 0.5 - 46.0 / H as f64]] {
            // (pictures that are halved and halved again lie differently on their pixels: light that is spread wide is as near as that)
            let d = max_diff(&here, &pic(Some(&k), at));
            let most = if ["fx.glow", "fx.diffusion", "fx.halation", "fx.soft_focus", "fx.clarity", "fx.beauty", "fx.bevel", "fx.deband", "fx.matte_tools", "key.screen", "edge"].contains(&k.as_str()) { 0.06 } else { 0.02 };
            if d > most {
                said.push(format!("{k} from {at:?}: {d:.4}"))
            }
        }
        kept.push(k);
    }
    eprintln!("{} keep it ({acting} of them act): {kept:?}\nof the frame: {of_frame:?}", kept.len());
    assert!(said.is_empty(), "{}", said.join("\n"));
}
