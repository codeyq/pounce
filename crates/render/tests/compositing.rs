//! Rules of compositing: what lies over what, at the limits of clips and at edges.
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
fn rgba(w: usize, h: usize, px: impl Fn(usize, usize) -> [f32; 4] + Sync) -> FrameRef {
    frame_rgba(&Pic::from_fn(w, h, |_, _, i, j| px(i as usize, j as usize)))
}
fn grey(v: f32) -> FrameRef {
    rgba(64, 64, |_, _| [v, v, v, 1.0])
}
/// Projects of 64×64 timelines at 24 fps.
#[derive(Default)]
struct Build(Project);
impl Build {
    fn media(&mut self, path: &str, w: u32, h: u32) -> Id {
        let v = VideoStream {
            width: w,
            height: h,
            coded_w: w,
            coded_h: h,
            par: 1.0,
            rate: R,
            frames: 2400,
            duration: f(2400),
            bit_depth: 10,
            chroma: 444,
            ..Default::default()
        };
        let info = MediaInfo { video: vec![v], duration: f(2400), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
        self.0.add_media(MediaItem { name: path.into(), path: path.into(), info, ..Default::default() })
    }
    fn clip(&mut self, media: Id, a: i64, n: i64, video: Value) -> Clip {
        let mut c = Clip { id: self.0.new_id(), media, start: f(a), dur: f(n), src_in: f(100), ..Default::default() };
        for (k, x) in video.as_object().unwrap() {
            c.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        c
    }
    fn seq(&mut self, tracks: Vec<Vec<Clip>>) -> Id {
        let video = tracks
            .into_iter()
            .map(|c| {
                let id = self.0.new_id();
                Arc::new(Track { id, clips: c.into_iter().map(Arc::new).collect(), ..Default::default() })
            })
            .collect();
        self.0.add_sequence(Sequence { width: 64, height: 64, rate: R, video, ..Default::default() })
    }
    fn plan(&self, s: Id, n: i64, o: &RenderOpts) -> Plan {
        let p = Arc::new(self.0.clone());
        let s = p.seq(s).unwrap().clone();
        Plan::build(&p, &s, f(n), o)
    }
    fn shot(&self, s: Id, n: i64, frames: &dyn Frames) -> Pic {
        render_plan(&self.plan(s, n, &opts(64, 64)), frames)
    }
}
fn dissolve(n: i64) -> Option<Transition> {
    Some(Transition { dur: f(n), ..Default::default() })
}
fn exposure(b: &mut Build, stops: f64) -> Option<Arc<Grade>> {
    let mut n = Node { id: b.0.new_id(), ..Default::default() };
    n.params.set_f(schemas::node(), "exposure", stops as f32).unwrap();
    Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }))
}

#[test]
fn compound_clips_hold_their_first_and_last_frame() {
    let mut b = Build::default();
    let m = b.media("/a", 64, 64);
    let inside = b.clip(m, 0, 48, json!({}));
    let inner = b.seq(vec![vec![inside]]);
    let compound = |b: &mut Build, a: i64, n: i64| Clip {
        kind: ClipKind::Compound,
        sequence: inner,
        media: 0,
        src_in: Time::ZERO,
        ..b.clip(0, a, n, json!({}))
    };
    let white = grey(0.8);
    let frames = |_: &Need| Some(white.clone());
    // a dissolve reaches 12 frames before the head of the incoming one and behind the tail of the outgoing one
    let left = b.clip(m, 0, 48, json!({}));
    let right = Clip { head: dissolve(24), ..compound(&mut b, 48, 48) };
    let s = b.seq(vec![vec![left, right]]);
    for n in [40, 46, 47, 48, 55] {
        let v = b.shot(s, n, &frames).at(32, 32)[0];
        assert!((v - 0.8).abs() < 5e-3, "media to compound, frame {n}: {v}");
    }
    let left = compound(&mut b, 0, 48);
    let right = Clip { head: dissolve(24), ..b.clip(m, 48, 48, json!({})) };
    let s = b.seq(vec![vec![left, right]]);
    for n in [40, 47, 48, 55, 59] {
        let v = b.shot(s, n, &frames).at(32, 32)[0];
        assert!((v - 0.8).abs() < 5e-3, "compound to media, frame {n}: {v}");
    }
    // trimmed beyond its content it holds the last frame
    let long = compound(&mut b, 0, 100);
    let s = b.seq(vec![vec![long]]);
    assert!((b.shot(s, 90, &frames).at(32, 32)[0] - 0.8).abs() < 5e-3);
    // an empty timeline is empty
    let empty = b.seq(vec![vec![]]);
    let c = Clip { sequence: empty, ..compound(&mut b, 0, 48) };
    let s = b.seq(vec![vec![c]]);
    assert!(b.shot(s, 5, &frames).at(32, 32)[0] < 1e-3);
}
#[test]
fn adjustment_clips_dissolve_like_others() {
    for staged in [false, true] {
        let mut b = Build::default();
        let m = b.media("/a", 64, 64);
        let under = b.clip(m, 0, 120, json!({}));
        let mut adj = Clip {
            kind: ClipKind::Adjustment,
            media: 0,
            grade: exposure(&mut b, -2.0),
            head: dissolve(24),
            tail: dissolve(12),
            ..b.clip(0, 24, 48, json!({}))
        };
        if staged {
            adj.fx = vec![Effect::new(b.0.new_id(), "gaussian_blur")];
        }
        let s = b.seq(vec![vec![under], vec![adj]]);
        let white = grey(0.8);
        let frames = |_: &Need| Some(white.clone());
        let at = |n: i64| b.shot(s, n, &frames).at(32, 32)[0];
        let (dark, light) = (at(50), at(10));
        assert!(light > 0.79 && dark < 0.6, "{light} {dark}");
        let mut last = at(23);
        for n in 24..48 {
            let v = at(n);
            let want = light + (dark - light) * ((n - 24) as f32 + 0.5) / 24.0;
            assert!((v - want).abs() < 6e-3 && v < last + 1e-4, "frame {n}: {v} want {want}");
            last = v
        }
        for n in 60..72 {
            let want = dark + (light - dark) * ((n - 60) as f32 + 0.5) / 12.0;
            assert!((at(n) - want).abs() < 6e-3, "frame {n}: {} want {want}", at(n));
        }
        assert!((at(72) - light).abs() < 1e-3);
    }
    // between a clip and an adjustment on the same track, with opacity and a transparent clip below
    let mut b = Build::default();
    let (m, n) = (b.media("/a", 64, 64), b.media("/b", 64, 64));
    let under = b.clip(m, 0, 96, json!({}));
    let top = b.clip(n, 0, 48, json!({"zoom": [0.5, 0.5]}));
    let adj = Clip {
        kind: ClipKind::Adjustment,
        media: 0,
        grade: exposure(&mut b, -2.0),
        head: dissolve(24),
        ..b.clip(0, 48, 48, json!({"opacity": 50}))
    };
    let s = b.seq(vec![vec![under], vec![top, adj]]);
    let (white, black) = (grey(0.8), grey(0.1));
    let frames = |n: &Need| Some(if n.path == "/b" { black.clone() } else { white.clone() });
    let at = |n: i64, x: usize| b.shot(s, n, &frames).at(x, 32)[0];
    let (a0, b0, a1, b1) = (at(20, 32), at(20, 4), at(80, 32), at(80, 4));
    for n in 36..60 {
        let k = ((n - 36) as f32 + 0.5) / 24.0;
        assert!((at(n, 32) - (a0 + (a1 - a0) * k)).abs() < 6e-3 && (at(n, 4) - (b0 + (b1 - b0) * k)).abs() < 6e-3, "frame {n}");
    }
}
/// What hides under transparent pixels never shows: white on white stays white however the logo is scaled.
#[test]
fn straight_alpha_is_filtered_by_coverage() {
    let mut b = Build::default();
    let (ma, mb) = (b.media("/white", 64, 64), b.media("/logo", 16, 16));
    let white = rgba(64, 64, |_, _| [1.0; 4]);
    let logo = rgba(16, 16, |x, y| if x < 8 && y > 3 { [1.0; 4] } else { [0.0; 4] });
    let big = rgba(512, 512, |x, y| if (x / 7 + y / 5) % 2 == 0 { [1.0; 4] } else { [0.0; 4] });
    for (what, f_, place) in [
        ("enlarged", &logo, json!({})),
        ("enlarged, bilinear", &logo, json!({"filter": "bilinear"})),
        ("enlarged, bicubic", &logo, json!({"filter": "bicubic"})),
        ("nearest", &logo, json!({"filter": "nearest"})),
        ("turned", &logo, json!({"rotation": 25, "zoom": [0.7, 0.7]})),
        ("tilted", &logo, json!({"pitch": 30, "yaw": 40})),
        ("reduced", &big, json!({})),
        ("much reduced", &big, json!({"zoom": [0.2, 0.2]})),
    ] {
        let under = b.clip(ma, 0, 96, json!({}));
        let top = b.clip(mb, 0, 96, place);
        let s = b.seq(vec![vec![under], vec![top]]);
        let frames = |n: &Need| Some(if n.path == "/logo" { f_.clone() } else { white.clone() });
        for q in [Quality::Draft, Quality::Normal, Quality::High] {
            let p = render_plan(&b.plan(s, 5, &RenderOpts { quality: q, ..opts(64, 64) }), &frames);
            let worst = p.px.iter().map(|c| (c[0] - 1.0).abs()).fold(0.0, f32::max);
            assert!(worst < 4e-3, "{what} {q:?}: off by {worst}");
        }
    }
    // frame blending and optical flow of such pictures
    for retime in [RetimeMode::Blend, RetimeMode::OpticalFlow] {
        let under = b.clip(ma, 0, 96, json!({}));
        let top = Clip { speed: 0.5, retime, ..b.clip(mb, 0, 96, json!({})) };
        let s = b.seq(vec![vec![under], vec![top]]);
        let pics: Vec<FrameRef> = (0..2)
            .map(|k| {
                frame_rgba_at(
                    &Pic::from_fn(64, 64, |_, _, x, y| if x < 30 + k * 4 && y > 10 { [1.0; 4] } else { [0.0; 4] }),
                    k as i64,
                    f(100 + k as i64),
                )
            })
            .collect();
        let frames = |n: &Need| Some(if n.path == "/logo" { pics[(n.about() >= f(101)) as usize].clone() } else { white.clone() });
        let p = b.shot(s, 1, &frames);
        let worst = p.px.iter().map(|c| (c[0] - 1.0).abs()).fold(0.0, f32::max);
        assert!(worst < 4e-3, "{retime:?}: off by {worst}");
    }
}
#[test]
fn stencils_cut_the_whole_frame() {
    let mut b = Build::default();
    let m = b.media("/a", 64, 64);
    let pic = grey(0.8);
    let frames = |_: &Need| Some(pic.clone());
    for (mode, want) in [("stencil_alpha", 0.8f32), ("stencil_luma", 0.64)] {
        for (place, inside) in [
            (json!({"zoom": [0.5, 0.5]}), true),
            (json!({"zoom": [0.5, 0.5], "rotation": 30}), true),
            (json!({"position": [400, 0]}), false),
            (json!({"zoom": [0.0, 0.0]}), false),
        ] {
            let under = b.clip(m, 0, 96, json!({}));
            let mut v = place.clone();
            v["blend"] = json!(mode);
            let top = b.clip(m, 0, 96, v);
            let s = b.seq(vec![vec![under], vec![top]]);
            let p = render_plan(&b.plan(s, 5, &RenderOpts { transparent: true, ..opts(64, 64) }), &frames);
            let c = p.at(32, 32);
            assert!((c[0] - if inside { want } else { 0.0 }).abs() < 6e-3, "{mode} {place}: centre {c:?}");
            assert_eq!(p.at(2, 2), [0.0; 4], "{mode} {place}: outside");
        }
    }
}
/// A clip whose file is gone is a plate of its own colour, whole in the frame and never black, and nothing is asked for; one that is there is its picture.
#[test]
fn a_clip_whose_file_is_gone_is_an_offline_plate() {
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let pic = grey(0.5);
    let frames = |_: &Need| {
        asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some(pic.clone())
    };
    for offline in [false, true] {
        let mut b = Build::default();
        let m = b.media("/gone", 64, 64);
        Arc::make_mut(b.0.media.get_mut(&m).unwrap()).offline = offline;
        let c = b.clip(m, 0, 48, json!({}));
        let s = b.seq(vec![vec![c]]);
        asked.store(0, std::sync::atomic::Ordering::Relaxed);
        for n in [0, 20, 47] {
            let p = b.shot(s, n, &frames);
            let (mid, side) = (p.at(32, 32), p.at(2, 32));
            let plate = |c: [f32; 4]| c[0] > 0.2 && c[0] > 2.0 * c[1] && (c[1] - c[2]).abs() < 0.02;
            assert_eq!([plate(mid.map(|v| v as f32)), plate(side.map(|v| v as f32))], [offline; 2], "frame {n}: {mid:?} {side:?}");
        }
        assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed) > 0, !offline);
    }
}
/// A disabled clip is not there: no pixel of it in any frame, whatever it is, and none of its media is asked for; also where a neighbour
/// dissolves from or into it, through a compound and as the one that cuts what lies below.
#[test]
fn a_disabled_clip_contributes_no_pixel() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut b = Build::default();
    let (a, x) = (b.media("/a", 64, 64), b.media("/x", 64, 64));
    // what is asked for of /x is red, all the rest grey
    let asked = AtomicUsize::new(0);
    let (red, pic) = (rgba(64, 64, |_, _| [0.9, 0.05, 0.05, 1.0]), grey(0.5));
    let frames = |n: &Need| {
        if n.path == "/x" {
            asked.fetch_add(1, Ordering::Relaxed);
            return Some(red.clone());
        }
        Some(pic.clone())
    };
    let grade = exposure(&mut b, -2.0);
    let inside = b.clip(x, 0, 200, json!({}));
    let inner = b.seq(vec![vec![inside]]);
    type Make<'a> = &'a dyn Fn(Clip) -> Clip;
    let kinds: [(&str, Make); 7] = [
        ("media", &|c| c),
        ("adjustment", &|c| Clip { kind: ClipKind::Adjustment, media: 0, grade: grade.clone(), ..c }),
        ("compound", &|c| Clip { kind: ClipKind::Compound, media: 0, sequence: inner, src_in: Time::ZERO, ..c }),
        ("stencil", &|mut c| {
            c.video.set_json(schemas::clip_video(), "blend", &json!("stencil_alpha"), None).unwrap();
            c
        }),
        ("effects", &|c| Clip { fx: vec![Effect::new(9001, "gaussian_blur")], ..c }),
        ("transitions", &|c| Clip { head: dissolve(24), tail: dissolve(12), ..c }),
        ("fades", &|c| Clip { fade_in: f(10), fade_out: f(10), ..c }),
    ];
    for (name, make) in kinds {
        let under = b.clip(a, 0, 120, json!({}));
        let it = make(b.clip(x, 24, 48, json!({"zoom": [0.8, 0.8]})));
        let shown = b.seq(vec![vec![under.clone()], vec![Clip { enabled: true, ..it.clone() }]]);
        let off = b.seq(vec![vec![under.clone()], vec![Clip { enabled: false, ..it.clone() }]]);
        let gone = b.seq(vec![vec![under.clone()], vec![]]);
        let mut seen = false;
        for n in [12, 23, 24, 30, 48, 66, 71, 72, 80] {
            seen |= b.shot(shown, n, &frames).px != b.shot(gone, n, &frames).px;
            asked.store(0, Ordering::Relaxed);
            assert!(b.shot(off, n, &frames).px == b.shot(gone, n, &frames).px, "{name}, frame {n}");
            assert_eq!(asked.load(Ordering::Relaxed), 0, "{name}, frame {n}: its media is read");
        }
        assert!(seen, "{name}: enabled it is seen");
    }
    // neighbours that dissolve from and into it dissolve from and into nothing
    let left = b.clip(a, 0, 48, json!({}));
    let it = Clip { enabled: false, head: dissolve(24), ..b.clip(x, 48, 48, json!({})) };
    let right = Clip { head: dissolve(24), ..b.clip(a, 96, 48, json!({})) };
    let s = b.seq(vec![vec![left.clone(), it.clone(), right.clone()]]);
    let on = b.seq(vec![vec![left, Clip { enabled: true, ..it }, right]]);
    let colour = |p: &Pic| (0..64).map(|i| p.at(i, 32)).any(|c| (c[0] - c[1]).abs() > 2e-3);
    let mut seen = 0;
    for n in 30..116 {
        seen += colour(&b.shot(on, n, &frames)) as usize;
        asked.store(0, Ordering::Relaxed);
        let p = b.shot(s, n, &frames);
        assert!(!colour(&p) && asked.load(Ordering::Relaxed) == 0, "frame {n}: {:?}", p.at(32, 32));
    }
    assert!(seen > 40, "{seen}");
    // in a compound
    let inside = Clip { enabled: false, ..b.clip(x, 0, 200, json!({})) };
    let inner = b.seq(vec![vec![inside]]);
    let nest = Clip { kind: ClipKind::Compound, media: 0, sequence: inner, src_in: Time::ZERO, ..b.clip(0, 0, 96, json!({})) };
    let under = b.clip(a, 0, 96, json!({}));
    let s = b.seq(vec![vec![under], vec![nest]]);
    asked.store(0, Ordering::Relaxed);
    assert!(!colour(&b.shot(s, 50, &frames)) && asked.load(Ordering::Relaxed) == 0);
}
/// An adjustment clip does to what lies below it what a compound clip of that does with the same transform, effects and grade: on the composite, not on its
/// parts; in its range and on what is below it only.
#[test]
fn an_adjustment_clip_is_the_same_on_the_composite() {
    let grade = |b: &mut Build| {
        let mut n = Node { id: b.0.new_id(), ..Default::default() };
        let s = schemas::node();
        n.params.set_f(s, "exposure", -0.7).unwrap();
        n.params.set_f(s, "contrast", 1.3).unwrap();
        n.params.set_f(s, "saturation", 1.6).unwrap();
        n.curves.y = vec![[0.0, 0.05], [0.4, 0.3], [1.0, 0.9]];
        Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }))
    };
    let fx = |b: &mut Build, kinds: &[&str]| -> Vec<Effect> { kinds.iter().map(|k| Effect::new(b.0.new_id(), k)).collect() };
    // red grows to the right, green downwards; the second one is another picture
    let first = rgba(64, 64, |x, y| [(x as f32 + 0.5) / 64.0, (y as f32 + 0.5) / 64.0, 0.4, 1.0]);
    let second = rgba(64, 64, |x, y| if (x / 8 + y / 8) % 2 == 0 { [0.9, 0.8, 0.2, 1.0] } else { [0.1, 0.2, 0.7, 1.0] });
    let frames = |n: &Need| Some(if n.path == "/b" { second.clone() } else { first.clone() });
    let cases: Vec<(&str, Value, &[&str], bool)> = vec![
        ("grade", json!({}), &[], true),
        ("effects", json!({}), &["gaussian_blur", "invert"], false),
        ("transform", json!({"zoom": [1.4, 1.2], "rotation": 12, "position": [5, -3]}), &[], false),
        ("smaller than the frame", json!({"zoom": [0.6, 0.6], "position": [6, 4]}), &[], true),
        ("crop", json!({"crop": [10, 6, 4, 12], "crop_soft": 3}), &["invert"], true),
        ("half of it", json!({"opacity": 45}), &["posterize"], true),
        ("another blend", json!({"blend": "multiply", "opacity": 80}), &[], true),
        ("all of it", json!({"zoom": [1.2, 1.3], "rotation": -7, "position": [-4, 2], "crop": [3, 3, 5, 5], "opacity": 70, "flip_h": true}), &["gaussian_blur", "vignette"], true),
        ("tilted", json!({"pitch": 28}), &[], false),
        ("turned away", json!({"yaw": -35, "zoom": [1.2, 1.2]}), &[], true),
        ("tilted and turned away", json!({"pitch": -20, "yaw": 25, "rotation": 15, "anchor": [6, -4]}), &["invert"], false),
        ("barrel", json!({"distort": 0.4}), &[], false),
        ("cushion, tilted", json!({"distort": -0.35, "pitch": 15, "position": [4, 2]}), &["invert"], true),
    ];
    let mut seen: Vec<Vec<[f32; 4]>> = vec![];
    for (what, video, kinds, graded) in cases {
        let mut b = Build::default();
        let (m, n) = (b.media("/a", 64, 64), b.media("/b", 64, 64));
        let under = |b: &mut Build| {
            let low = b.clip(m, 0, 120, json!({}));
            let high = b.clip(n, 0, 120, json!({"zoom": [0.5, 0.7], "position": [-6, 5], "rotation": 20, "opacity": 75, "blend": "screen"}));
            vec![vec![low], vec![high]]
        };
        let grade = if graded { grade(&mut b) } else { None };
        let fx = fx(&mut b, kinds);
        // above it and behind it: not its business
        let above = |b: &mut Build| vec![b.clip(n, 0, 120, json!({"zoom": [0.2, 0.2], "position": [24, 24]}))];
        let worn = |c: Clip| Clip { media: 0, grade: grade.clone(), fx: fx.clone(), ..c };
        let mut tracks = under(&mut b);
        let adj = worn(Clip { kind: ClipKind::Adjustment, ..b.clip(0, 24, 48, video.clone()) });
        tracks.push(vec![adj]);
        tracks.push(above(&mut b));
        let with = b.seq(tracks);
        let inner = under(&mut b);
        let inner = b.seq(inner);
        let mut tracks = under(&mut b);
        let same = worn(Clip { kind: ClipKind::Compound, sequence: inner, src_in: f(24), ..b.clip(0, 24, 48, video) });
        tracks.push(vec![same]);
        tracks.push(above(&mut b));
        let reference = b.seq(tracks);
        let mut tracks = under(&mut b);
        tracks.push(above(&mut b));
        let plain = b.seq(tracks);
        for at in [24, 50, 71] {
            let (x, y, z) = (b.shot(with, at, &frames), b.shot(reference, at, &frames), b.shot(plain, at, &frames));
            let far = x.px.iter().zip(&y.px).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0f32, f32::max);
            assert!(far < 4e-3, "{what} at {at}: up to {far} from the composite with the same");
            let does = x.px.iter().zip(&z.px).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 0.02)).count();
            assert!(does > 400, "{what} at {at}: {does} points differ from what is below");
            // what lies above it is as it was
            assert_eq!(x.at(56, 56), z.at(56, 56), "{what}");
            if at == 50 {
                seen.push(x.px.clone())
            }
        }
        for at in [0, 23, 72, 119] {
            assert!(b.shot(with, at, &frames).px == b.shot(plain, at, &frames).px, "{what} at {at}: outside of its range");
        }
    }
    assert!(seen.iter().enumerate().all(|(i, a)| seen[i + 1..].iter().all(|b| a != b)), "every case is another picture");
}
/// Moved, it takes what is below along: where that is clear (in a timeline inside of another one) nothing of what was there shows through, and a
/// transform that moves is blurred by its shutter like that of other clips.
#[test]
fn an_adjustment_clip_moves_what_is_below() {
    let first = rgba(64, 64, |x, y| [(x as f32 + 0.5) / 64.0, (y as f32 + 0.5) / 64.0, 0.4, 1.0]);
    let red = rgba(64, 64, |_, _| [0.7, 0.1, 0.1, 1.0]);
    let frames = |n: &Need| Some(if n.path == "/b" { red.clone() } else { first.clone() });
    let far = |a: &Pic, b: &Pic| a.px.iter().zip(&b.px).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0f32, f32::max);
    for (what, video, fx) in [("larger", json!({"zoom": [1.6, 1.6], "position": [4, 0]}), ""), ("turned", json!({"rotation": 30, "zoom": [1.8, 1.8]}), ""), ("half of it, blurred", json!({"zoom": [1.6, 1.6], "opacity": 100}), "gaussian_blur")] {
        let mut b = Build::default();
        let (m, n) = (b.media("/a", 64, 64), b.media("/b", 64, 64));
        let small = |b: &mut Build| b.clip(m, 0, 48, json!({"zoom": [0.4, 0.4], "position": [-5, 3]}));
        let fx: Vec<Effect> = if fx.is_empty() { vec![] } else { vec![Effect::new(b.0.new_id(), fx)] };
        let low = small(&mut b);
        let adj = Clip { kind: ClipKind::Adjustment, media: 0, fx: fx.clone(), ..b.clip(0, 0, 48, video.clone()) };
        let with = b.seq(vec![vec![low], vec![adj]]);
        let low = small(&mut b);
        let alone = b.seq(vec![vec![low]]);
        let over = |b: &mut Build, inner: Id, video: Value, fx: Vec<Effect>| {
            let ground = b.clip(n, 0, 48, json!({}));
            let c = Clip { kind: ClipKind::Compound, sequence: inner, media: 0, src_in: Time::ZERO, fx, ..b.clip(0, 0, 48, video) };
            b.seq(vec![vec![ground], vec![c]])
        };
        let (with, same, plain) = (over(&mut b, with, json!({}), vec![]), over(&mut b, alone, video, fx), over(&mut b, alone, json!({}), vec![]));
        let (x, y, z) = (b.shot(with, 10, &frames), b.shot(same, 10, &frames), b.shot(plain, 10, &frames));
        assert!(far(&x, &y) < 6e-3, "{what}: {}", far(&x, &y));
        assert!(far(&x, &z) > 0.3, "{what}: it does something");
    }
    // the shutter
    for amount in [0.0, 1.0] {
        let mut b = Build::default();
        let m = b.media("/a", 64, 64);
        let stripes = rgba(64, 64, |x, _| if x / 4 % 2 == 0 { [0.9, 0.9, 0.9, 1.0] } else { [0.1, 0.1, 0.1, 1.0] });
        let frames = |_: &Need| Some(stripes.clone());
        let move_ = |mut c: Clip| {
            let s = schemas::clip_video();
            c.video.add_key(s, "position", Keyframe { v: [-20.0, 0.0, 0.0, 0.0], ..Keyframe::new(f(0), 0.0) }).unwrap();
            c.video.add_key(s, "position", Keyframe { v: [20.0, 0.0, 0.0, 0.0], ..Keyframe::new(f(10), 0.0) }).unwrap();
            c.video.set_f(s, "motion_blur", amount).unwrap();
            c
        };
        let low = b.clip(m, 0, 48, json!({}));
        let adj = move_(Clip { kind: ClipKind::Adjustment, media: 0, ..b.clip(0, 0, 48, json!({})) });
        let with = b.seq(vec![vec![low.clone()], vec![adj]]);
        let inner = b.seq(vec![vec![low.clone()]]);
        let c = move_(Clip { kind: ClipKind::Compound, sequence: inner, media: 0, src_in: Time::ZERO, ..b.clip(0, 0, 48, json!({})) });
        let same = b.seq(vec![vec![low], vec![c]]);
        // (at the fifth frame it is where it was, on the way: only the shutter is seen)
        for n in [3, 5, 8] {
            let (x, y) = (b.shot(with, n, &frames), b.shot(same, n, &frames));
            assert!(far(&x, &y) < 6e-3, "shutter {amount}, frame {n}: {}", far(&x, &y));
        }
        let mid = b.shot(with, 5, &frames);
        let between = (0..64).filter(|x| (0.2..0.8).contains(&mid.at(*x, 32)[0])).count();
        assert_eq!(between > 20, amount == 1.0, "{amount}: {between}");
    }
}
/// A transition of an adjustment clip that is moved, turned, tilted or distorted: at every moment the mix of the picture without it and the picture with it as it
/// is then; between two of them, and from a clip to one, the mix of the two.
#[test]
fn transitions_of_adjustment_clips_that_are_moved() {
    let first = rgba(64, 64, |x, y| [(x as f32 + 0.5) / 64.0, (y as f32 + 0.5) / 64.0, 0.4, 1.0]);
    let second = rgba(64, 64, |x, y| if (x / 8 + y / 8) % 2 == 0 { [0.9, 0.8, 0.2, 1.0] } else { [0.1, 0.2, 0.7, 1.0] });
    let frames = |n: &Need| Some(if n.path == "/b" { second.clone() } else { first.clone() });
    // the farthest of any point from the mix of two pictures
    let off = |x: &Pic, a: &Pic, b: &Pic, k: f32| x.px.iter().zip(a.px.iter().zip(&b.px)).flat_map(|(x, (a, b))| (0..3).map(move |c| (x[c] - (a[c] + (b[c] - a[c]) * k)).abs())).fold(0.0f32, f32::max);
    let apart = |a: &Pic, b: &Pic| a.px.iter().zip(&b.px).filter(|(a, b)| (0..3).any(|c| (a[c] - b[c]).abs() > 0.05)).count();
    let moves = [
        ("larger", json!({"zoom": [1.6, 1.4], "position": [4, -3]})),
        ("smaller", json!({"zoom": [0.5, 0.6], "position": [-8, 5]})),
        ("turned", json!({"rotation": 33})),
        ("tilted", json!({"pitch": 30, "yaw": -20})),
        ("distorted", json!({"distort": 0.45})),
        ("half of it, cropped", json!({"zoom": [1.3, 1.3], "crop": [10, 6, 4, 12], "opacity": 50})),
    ];
    for (k, (what, video)) in moves.iter().enumerate() {
        for fx in [false, true] {
            let mut b = Build::default();
            let (m, n) = (b.media("/a", 64, 64), b.media("/b", 64, 64));
            let under = |b: &mut Build| vec![vec![b.clip(m, 0, 120, json!({}))], vec![b.clip(n, 0, 120, json!({"zoom": [0.5, 0.7], "position": [-6, 5], "rotation": 20, "opacity": 75}))]];
            let adj = |b: &mut Build, a: i64, len: i64, video: &Value| {
                let fx = if fx { vec![Effect::new(b.0.new_id(), "invert")] } else { vec![] };
                Clip { kind: ClipKind::Adjustment, media: 0, fx, ..b.clip(0, a, len, video.clone()) }
            };
            let on = |b: &mut Build, over: Vec<Clip>| {
                let mut t = under(b);
                t.push(over);
                b.seq(t)
            };
            // in and out
            let whole = adj(&mut b, 24, 48, video);
            let with = Clip { head: dissolve(24), tail: dissolve(12), ..whole.clone() };
            let (with, full, plain) = (on(&mut b, vec![with]), on(&mut b, vec![whole]), on(&mut b, vec![]));
            for at in [24, 29, 36, 47, 60, 64, 71] {
                let x = b.shot(with, at, &frames);
                let (a, z) = (b.shot(plain, at, &frames), b.shot(full, at, &frames));
                assert!(apart(&a, &z) > 400, "{what}: it is seen");
                let p = if at < 48 { (at as f32 - 24.0 + 0.5) / 24.0 } else { 1.0 - (at as f32 - 60.0 + 0.5) / 12.0 };
                assert!(off(&x, &a, &z, p) < 6e-3, "{what}, effects {fx}, frame {at}: {}", off(&x, &a, &z, p));
            }
            assert!(b.shot(with, 52, &frames).px == b.shot(full, 52, &frames).px && b.shot(with, 72, &frames).px == b.shot(plain, 72, &frames).px, "{what}");
            // from another one, and from a clip
            let other = &moves[(k + 1) % moves.len()].1;
            for clip in [false, true] {
                let left = |b: &mut Build, len: i64| if clip { b.clip(n, 0, len, json!({"zoom": [0.7, 0.4], "position": [10, 10]})) } else { adj(b, 0, len, other) };
                let l = left(&mut b, 48);
                let r = Clip { head: dissolve(24), ..adj(&mut b, 48, 48, video) };
                let with = on(&mut b, vec![l, r]);
                let l = left(&mut b, 96);
                let alone = on(&mut b, vec![l]);
                let r = adj(&mut b, 0, 96, video);
                let alone = [alone, on(&mut b, vec![r])];
                for at in [36, 41, 47, 48, 55, 59] {
                    let x = b.shot(with, at, &frames);
                    let (a, z) = (b.shot(alone[0], at, &frames), b.shot(alone[1], at, &frames));
                    assert!(apart(&a, &z) > 400, "{what}");
                    let p = (at as f32 - 36.0 + 0.5) / 24.0;
                    assert!(off(&x, &a, &z, p) < 6e-3, "{what}, effects {fx}, after a clip {clip}, frame {at}: {}", off(&x, &a, &z, p));
                }
            }
        }
    }
}
