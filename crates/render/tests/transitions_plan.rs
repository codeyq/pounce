//! Transitions on a timeline: what they ask for where media is missing, what lies beside them, and everything that can be on their sides.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(24, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
const W: u32 = 240;
const H: u32 = 136;
fn media(p: &mut Project, name: &str, frames: i64, edit: impl Fn(&mut VideoStream, &mut MediaInfo)) -> Id {
    let mut v = VideoStream {
        width: W,
        height: H,
        coded_w: W,
        coded_h: H,
        par: 1.0,
        rate: R,
        frames,
        duration: f(frames),
        bit_depth: 10,
        chroma: 444,
        ..Default::default()
    };
    let mut info = MediaInfo { duration: f(frames), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
    edit(&mut v, &mut info);
    info.video = vec![v];
    p.add_media(MediaItem { name: name.into(), path: format!("/{name}"), info, ..Default::default() })
}
fn transition(kind: &str, n: i64, align: f32, v: Value) -> Transition {
    let s = schemas::transition(kind).unwrap();
    let mut t = Transition { kind: kind.into(), dur: f(n), align, ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        t.params.set_json(s, k, x, None).unwrap()
    }
    t
}
/// Two touching clips of 60 frames with a transition on their cut.
fn joined(mut p: Project, mut a: Clip, mut b: Clip, t: Transition) -> (ProjectRef, SequenceRef) {
    (a.id, a.start, a.dur) = (p.new_id(), Time::ZERO, f(60));
    (b.id, b.start, b.dur, b.head) = (p.new_id(), f(60), f(60), Some(t));
    let t = Track { id: p.new_id(), clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() };
    let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(t)], ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(s).unwrap().clone();
    (p, s)
}
/// Source frames that the two sides ask for at a timeline frame.
fn asked(p: &ProjectRef, s: &SequenceRef, n: i64) -> Vec<(String, i64)> {
    let plan = Plan::build(p, s, f(n), &opts(W, H));
    plan.needs.iter().map(|n| (n.path.clone(), R.to_frame(n.t))).collect()
}
#[test]
fn missing_media_is_shown_as_chosen() {
    // the outgoing clip has 4 frames after its cut, the incoming one 3 before it; the transition wants 10 of each
    for (how, after, before) in [
        ("freeze", vec![160, 161, 162, 163, 163, 163, 163, 163, 163, 163], vec![0, 0, 0, 0, 0, 0, 0, 0, 1, 2]),
        ("bounce", vec![160, 161, 162, 163, 162, 161, 160, 159, 158, 157], vec![7, 6, 5, 4, 3, 2, 1, 0, 1, 2]),
        ("repeat", vec![160, 161, 162, 163, 158, 159, 160, 161, 162, 163], vec![0, 1, 2, 3, 4, 5, 6, 0, 1, 2]),
    ] {
        let mut p = Project::default();
        let (a, b) = (media(&mut p, "a", 164, |_, _| {}), media(&mut p, "b", 500, |_, _| {}));
        let (ca, cb) = (Clip { media: a, src_in: f(100), ..Default::default() }, Clip { media: b, src_in: f(3), ..Default::default() });
        let (p, s) = joined(p, ca, cb, transition("cross_dissolve", 20, 0.5, json!({"missing": how})));
        let side = |path: &str, n: i64| asked(&p, &s, n).into_iter().find(|x| x.0 == path).map(|x| x.1);
        let out: Vec<i64> = (60..70).map(|n| side("/a", n).unwrap()).collect();
        let inc: Vec<i64> = (50..60).map(|n| side("/b", n).unwrap()).collect();
        assert_eq!(out, after, "{how}");
        assert_eq!(inc[..], before[..], "{how}");
        // where media is, nothing changes, whatever was chosen
        assert_eq!((50..60).map(|n| side("/a", n).unwrap()).collect::<Vec<_>>(), (150..160).collect::<Vec<_>>());
        assert_eq!((60..70).map(|n| side("/b", n).unwrap()).collect::<Vec<_>>(), (3..13).collect::<Vec<_>>());
    }
    // twice as fast, and a nested timeline that ends
    for nested in [false, true] {
        let mut p = Project::default();
        let m = media(&mut p, "a", 264, |_, _| {});
        let b = media(&mut p, "b", 500, |_, _| {});
        let mut ca = Clip { media: m, src_in: f(100), speed: 2.0, ..Default::default() };
        if nested {
            let inner = Clip { id: p.new_id(), media: m, dur: f(64), ..Default::default() };
            let t = Track { id: p.new_id(), clips: vec![Arc::new(inner)], ..Default::default() };
            let q = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(t)], ..Default::default() });
            ca = Clip { kind: ClipKind::Compound, sequence: q, ..Default::default() };
        }
        let (p, s) = joined(
            p,
            ca,
            Clip { media: b, src_in: f(100), ..Default::default() },
            transition("cross_dissolve", 20, 0.0, json!({"missing": "bounce"})),
        );
        let at = |n: i64| {
            let plan = Plan::build(&p, &s, f(n), &opts(W, H));
            plan.all_needs().iter().find(|n| n.path == "/a").map(|n| R.to_frame(n.t))
        };
        let got: Vec<i64> = (60..68).map(|n| at(n).unwrap()).collect();
        // 100 + 2 × 60 = 220 … 262 is the last pair of the fast one; the nested one ends with its frame 63
        let want: Vec<i64> = if nested { vec![60, 61, 62, 63, 62, 61, 60, 59] } else { (220..).step_by(2).take(8).collect() };
        assert_eq!(got, want, "nested {nested}");
        if !nested {
            assert_eq!((82..86).map(at).collect::<Vec<_>>(), [None; 4], "behind the transition there is only the other clip");
        }
    }
}
/// A transition of n frames shows n different steps; the frames beside it are the clips alone, to the bit.
#[test]
fn beside_a_transition_lie_the_clips_themselves() {
    let frame = |s: Scene| scene_frame(s, W as usize, H as usize);
    let frames = move |n: &Need| Some(if n.path == "/a" { frame(Scene::Portrait) } else { frame(Scene::Vista) });
    for (n, align) in [(12i64, 0.5f32), (13, 0.5), (7, 0.0), (8, 1.0), (12, 5.0 / 12.0), (1, 0.5)] {
        let build = |off: bool| {
            let mut p = Project::default();
            let (a, b) = (media(&mut p, "a", 500, |_, _| {}), media(&mut p, "b", 500, |_, _| {}));
            let clip = |media| Clip { media, src_in: f(100), ..Default::default() };
            let align = if align == 5.0 / 12.0 { edit::align_for(f(5), f(12)) } else { align };
            joined(p, clip(a), clip(b), Transition { off, ..transition("cross_dissolve", n, align, json!({})) })
        };
        let ((p, s), (p0, s0)) = (build(false), build(true));
        let mut steps = vec![];
        for k in 40..80 {
            let plan = Plan::build(&p, &s, f(k), &opts(W, H));
            match &plan.items[0] {
                Item::Transition { progress, .. } => steps.push((k, *progress)),
                _ => assert!(
                    render_plan(&plan, &frames).px == render_at(&p0, &s0, f(k), &opts(W, H), &frames).px,
                    "{n} at {align}: frame {k}"
                ),
            }
        }
        assert_eq!(steps.len() as i64, n, "{n} at {align}: {steps:?}");
        for (i, x) in steps.iter().enumerate() {
            assert!((x.1 as f64 - (i as f64 + 0.5) / n as f64).abs() < 1e-4, "{n} at {align}: {steps:?}");
        }
        if (n, align) == (12, 5.0 / 12.0) {
            assert_eq!((steps[0].0, steps[11].0), (55, 66));
        }
    }
}
fn ramp() -> Pic {
    Pic::from_fn(W as usize, H as usize, |x, _, _, _| {
        let v = x * H as f32 / W as f32;
        [v, v, v, 1.0]
    })
}
/// The picture of an image wipe: its frames from the first one on, or as long as the transition; as it is in the file whatever it is tagged as, and
/// whatever the output is. Without it a plain gradient stands in, and that is said.
#[test]
fn an_image_wipe_asks_for_its_picture() {
    let build = |frames: i64, tag: &'static str, output: &str, edit: &dyn Fn(&mut Project, Id), v: Value| {
        let mut p = Project::default();
        p.color.output = output.into();
        let a = media(&mut p, "a", 500, |_, _| {});
        let b = media(&mut p, "b", 500, |_, _| {});
        let m = media(&mut p, "matte", frames, |_, i| i.color_space = tag.into());
        edit(&mut p, m);
        let mut all = json!({"media": format!("media:{m}"), "softness": 0});
        all.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        let clip = |m| Clip { media: m, src_in: f(100), ..Default::default() };
        joined(p, clip(a), clip(b), transition("matte_wipe", 20, 0.5, all))
    };
    let none = |_: &mut Project, _: Id| {};
    let of = |x: &(ProjectRef, SequenceRef), n: i64| -> Vec<i64> {
        asked(&x.0, &x.1, n).into_iter().filter(|a| a.0 == "/matte").map(|a| a.1).collect()
    };
    let x = build(40, "rec709", "rec709", &none, json!({}));
    for k in [0, 1, 7, 19] {
        assert_eq!(of(&x, 50 + k), [k], "its own speed, from the start");
    }
    assert!(of(&x, 49).is_empty() && of(&x, 70).is_empty());
    let y = build(40, "rec709", "rec709", &none, json!({"stretch": true}));
    for k in [0, 1, 7, 19] {
        assert_eq!(of(&y, 50 + k), [k * 2], "as long as the transition");
    }
    // it is shown, and means the same whatever it is tagged as and whatever comes out
    let frames = |n: &Need| -> Option<FrameRef> {
        Some(match n.path.as_str() {
            "/matte" => frame_rgba(&ramp()),
            "/a" => frame_rgba(&Pic::flat(W as usize, H as usize, [1.0, 0.0, 0.0, 1.0])),
            _ => frame_rgba(&Pic::flat(W as usize, H as usize, [0.0, 0.0, 1.0, 1.0])),
        })
    };
    let share = |x: &(ProjectRef, SequenceRef), n: i64| {
        let img = render_at(&x.0, &x.1, f(n), &opts(W, H), &frames);
        img.px.iter().filter(|c| c[2] > c[0]).count() as f64 / img.px.len() as f64
    };
    for k in [4, 10, 16] {
        let want = (k as f64 + 0.5) / 20.0;
        for (tag, out) in [("rec709", "rec709"), ("slog3-sgamut3cine", "rec709"), ("rec709", "pq"), ("nlog", "hlg")] {
            let got = share(&build(40, tag, out, &none, json!({})), 50 + k);
            assert!((got - want).abs() < 0.008, "{tag} to {out}, frame {k}: {got} not {want}");
        }
    }
    // a picture that is gone
    for edit in [&(|p: &mut Project, m: Id| drop(p.media.remove(&m))) as &dyn Fn(&mut Project, Id), &|p, m| {
        Arc::make_mut(p.media.get_mut(&m).unwrap()).offline = true
    }] {
        let x = build(40, "rec709", "rec709", edit, json!({}));
        let plan = Plan::build(&x.0, &x.1, f(60), &opts(W, H));
        let (img, info) = render_info(&plan, &frames);
        assert!(info.warnings.iter().any(|w| w.contains("image wipe")), "{:?}", info.warnings);
        assert!(img.at(4, 60)[2] > 0.9 && img.at(W as usize - 4, 60)[0] > 0.9);
    }
}
/// Whatever is on the sides: log footage, another size, another rate, half transparent, graded, with effects, nested, titles, generators, adjustment
/// clips. Every kind of transition draws it, the same twice, and a wipe shows each side exactly as it is without one.
#[test]
fn everything_can_be_on_a_side() {
    type Make = fn(&mut Project) -> Clip;
    let sides: [(&str, Make); 9] = [
        ("plain", |p| Clip { media: media(p, "plain", 500, |_, _| {}), src_in: f(100), ..Default::default() }),
        ("log", |p| Clip {
            media: media(p, "log", 500, |_, i| i.color_space = "slog3-sgamut3cine".into()),
            src_in: f(100),
            ..Default::default()
        }),
        ("upright", |p| Clip {
            media: media(p, "upright", 500, |v, _| (v.width, v.height, v.coded_w, v.coded_h) = (H, W, H, W)),
            src_in: f(100),
            ..Default::default()
        }),
        ("rate", |p| {
            let rate = FrameRate::new(60000, 1001);
            Clip {
                media: media(p, "rate", 500, |v, _| (v.rate, v.frames, v.duration) = (rate, 900, rate.from_frame(900))),
                src_in: f(100),
                ..Default::default()
            }
        }),
        ("alpha", |p| Clip { media: media(p, "alpha", 500, |v, _| v.alpha = true), src_in: f(100), ..Default::default() }),
        ("graded", |p| {
            let mut n = Node { id: 5, ..Default::default() };
            n.params.set_f(schemas::node(), "exposure", 0.7).unwrap();
            n.params.set_f(schemas::node(), "blur", 6.0).unwrap();
            let mut c = Clip {
                media: media(p, "plain", 500, |_, _| {}),
                src_in: f(100),
                fx: vec![effect("glow", json!({}))],
                ..Default::default()
            };
            c.grade = Some(Arc::new(Grade { nodes: vec![n], output: 5, ..Default::default() }));
            c.video.set(schemas::clip_video(), "opacity", [60.0, 0.0, 0.0, 0.0], None).unwrap();
            c
        }),
        ("nested", |p| {
            let m = media(p, "plain", 500, |_, _| {});
            let inner = Clip { id: p.new_id(), media: m, dur: f(400), ..Default::default() };
            let t = Track { id: p.new_id(), clips: vec![Arc::new(inner)], ..Default::default() };
            let q = p.add_sequence(Sequence {
                width: 320,
                height: 320,
                rate: FrameRate::new(30, 1),
                video: vec![Arc::new(t)],
                ..Default::default()
            });
            Clip { kind: ClipKind::Compound, sequence: q, src_in: f(100), ..Default::default() }
        }),
        ("title", |_| {
            let mut c = Clip { kind: ClipKind::Title, ..Default::default() };
            c.gen_params.set_text("text", "Pounce");
            c
        }),
        ("generator", |_| Clip { kind: ClipKind::Generator, generator: "smpte_bars".into(), ..Default::default() }),
    ];
    let frames = |n: &Need| -> Option<FrameRef> {
        Some(match n.path.as_str() {
            "/upright" => scene_frame(Scene::Portrait, H as usize, W as usize),
            "/alpha" => frame_rgba(&Pic::from_fn(W as usize, H as usize, |x, y, _, _| {
                let a = ((x * 2.0 + y) * 3.0).sin().abs();
                [0.8 * a, 0.3 * a, 0.2 * a, a]
            })),
            "/log" => scene_frame(Scene::Vista, W as usize, H as usize),
            "/matte" => frame_rgba(&ramp()),
            _ => scene_frame(Scene::Portrait, W as usize, H as usize),
        })
    };
    let o = RenderOpts { transparent: true, ..opts(W, H) };
    let all: Vec<&str> = schemas::TRANSITIONS.iter().map(|s| s.id).filter(|k| *k != "audio_fade").collect();
    for (i, (na, a)) in sides.iter().enumerate() {
        let (nb, b) = sides[(i + 1) % sides.len()];
        let build = |t: Transition| {
            let mut p = Project::default();
            let (ca, cb) = (a(&mut p), b(&mut p));
            joined(p, ca, cb, t)
        };
        // each side exactly: before the cut A alone, behind it B alone
        let (p0, s0) = build(Transition { off: true, ..transition("wipe", 20, 0.5, json!({})) });
        let (p1, s1) = build(transition("wipe", 20, 0.5, json!({})));
        for (k, left) in [(58, false), (61, true)] {
            let (cut, x) = (render_at(&p0, &s0, f(k), &o, &frames), render_at(&p1, &s1, f(k), &o, &frames));
            let box_ = |p: &Pic| {
                if left {
                    p.crop(0, 0, W as usize / 2 - 4, H as usize)
                } else {
                    p.crop(W as usize / 2 + 4, 0, W as usize / 2 - 4, H as usize)
                }
            };
            let db = psnr(&box_(&cut), &box_(&x));
            assert!(db > 55.0, "{na} to {nb}, frame {k}: {db:.1} dB from the clip itself");
        }
        for kind in &all {
            let mut p = Project::default();
            let m = (*kind == "matte_wipe").then(|| media(&mut p, "matte", 40, |_, _| {}));
            let (ca, cb) = (a(&mut p), b(&mut p));
            let v = m.map_or(json!({}), |m| json!({"media": format!("media:{m}")}));
            let (p, s) = joined(p, ca, cb, transition(kind, 20, 0.5, v));
            for k in [51, 60, 68] {
                let (x, y) = (render_at(&p, &s, f(k), &o, &frames), render_at(&p, &s, f(k), &o, &frames));
                assert!(x.px == y.px, "{kind} from {na} to {nb} is not repeatable");
                assert!(x.px.iter().all(|c| c.iter().all(|v| v.is_finite()) && (0.0..=1.001).contains(&c[3])), "{kind} from {na} to {nb}");
            }
        }
    }
    // from and to an adjustment clip, over a picture
    for kind in ["cross_dissolve", "push", "morph_cut", "page_turn"] {
        let mut p = Project::default();
        let m = media(&mut p, "plain", 500, |_, _| {});
        let adj = Clip { kind: ClipKind::Adjustment, fx: vec![effect("tint", json!({}))], ..Default::default() };
        let (p, s) = joined(p, Clip { media: m, src_in: f(100), ..Default::default() }, adj, transition(kind, 20, 0.5, json!({})));
        for k in [52, 60, 67] {
            let x = render_at(&p, &s, f(k), &opts(W, H), &frames);
            assert!(x.px.iter().all(|c| c.iter().all(|v| v.is_finite())), "{kind} to an adjustment clip");
        }
    }
}
/// A jump in a talking picture. Spike: how far the worst step between two frames falls below the ordinary motion of the shot (the median of its own
/// steps), in dB. The roadmap (trans-jump-smooth) asks for half of the hard cut's spike; at 12 frames that is NOT reached: 43 to 48 % less in dB,
/// depending on how much of the shot the median is taken from (20 or 32 steps), and 78 % less in RMS. The steps are one even bell: the head has to
/// travel in that time and every frame shows a uniform part of it, so a longer transition has less (24 frames: 59 %). This holds what is there. A
/// dissolve has smaller steps than both, and two faces: that is what `morph_cut_moves_instead_of_dissolving` measures.
#[test]
fn a_smooth_cut_hides_a_jump() {
    let (w, h) = (640u32, 360u32);
    let px = 1.0 / h as f32;
    // the person sways; at the cut they sit a little further and nearer
    let head = |n: i64, jumped: bool| {
        let t = n as f32 / 24.0;
        let (dx, dy, z) = (0.006 * (t * 2.1).sin(), 0.004 * (t * 1.3).cos(), 1.0);
        let (dx, dy, z) = if jumped { (dx - 0.03, dy + 0.015, z * 1.05) } else { (dx, dy, z) };
        frame(&Pic::from_fn(w as usize, h as usize, move |x, y, _, _| {
            let c = portrait((x - 0.89) / z + 0.89 + dx, (y - 0.5) / z + 0.5 + dy, px);
            [c[0], c[1], c[2], 1.0]
        }))
    };
    let frames = |n: &Need| Some(head(R.to_frame(n.t), n.path == "/b"));
    let film = |kind: Option<&str>, n: i64| -> Vec<Pic> {
        let mut p = Project::default();
        let size = |v: &mut VideoStream, _: &mut MediaInfo| (v.width, v.height, v.coded_w, v.coded_h) = (w, h, w, h);
        let (a, b) = (media(&mut p, "a", 500, size), media(&mut p, "b", 500, size));
        let clip = |media, src| Clip { media, src_in: f(src), ..Default::default() };
        let t = transition(kind.unwrap_or("cross_dissolve"), n, 0.5, json!({}));
        let (p, s) = joined(p, clip(a, 100), clip(b, 160), Transition { off: kind.is_none(), ..t });
        (44..77).map(|k| render_at(&p, &s, f(k), &opts(w, h), &frames)).collect()
    };
    let inner = |p: &Pic| p.crop(60, 20, w as usize - 120, h as usize - 40);
    let steps = |v: &[Pic]| -> Vec<f64> { v.windows(2).map(|x| psnr(&inner(&x[0]), &inner(&x[1]))).collect() };
    let hard = steps(&film(None, 12));
    let cut = hard.iter().copied().fold(f64::MAX, f64::min);
    let mut own: Vec<f64> = hard.iter().copied().filter(|x| *x > cut).collect();
    own.sort_by(f64::total_cmp);
    let ordinary = own[own.len() / 2];
    let rms = |db: f64| 10f64.powf(-db / 20.0) - 10f64.powf(-ordinary / 20.0);
    let less = |v: &[Pic]| {
        let worst = steps(v).into_iter().fold(f64::MAX, f64::min);
        (1.0 - (ordinary - worst) / (ordinary - cut), 1.0 - rms(worst) / rms(cut))
    };
    println!("ordinary {ordinary:.1} dB, hard cut {cut:.1} dB");
    for (kind, n) in [("cross_dissolve", 12), ("morph_cut", 12), ("morph_cut", 24)] {
        let (db, r) = less(&film(Some(kind), n));
        println!("spike of {kind}, {n} frames: {:.0} % less in dB, {:.0} % less in RMS", db * 100.0, r * 100.0);
        if (kind, n) == ("morph_cut", 12) {
            assert!(db > 0.40 && r > 0.72, "worse than it was: {db:.2} {r:.2}");
        }
    }
    // and between the two positions there is one face, not two
    let plan = {
        let (p, s) = Setup::new(w, h).build();
        Plan::build(&p, &s, Time::ZERO, &opts(w, h))
    };
    let image = |x: &Pic| pn_media::Image { w: x.w as u32, h: x.h as u32, px: x.px.clone(), color_space: "rec709".into() };
    let shot = film(None, 12);
    let (a, b) = (shot[10].clone(), shot[22].clone());
    let like = fx::followed(&plan, &image(&a), &image(&b)).unwrap();
    let unlike = fx::followed(&plan, &image(&a), &image(&scene(Scene::Vista, w as usize, h as usize))).unwrap();
    println!("followed: {like:.2} of the same person, {unlike:.2} of another scene");
    assert!(like > 0.8 && unlike < 0.2, "{like} {unlike}");
}
