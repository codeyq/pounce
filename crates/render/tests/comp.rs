//! Compositions through the renderer: what comes out is what the nodes say, whatever the size, the colour of the footage and the output.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::vector::{self, ShapeOp, VPoint, VShape};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 180;

/// A project with one clip; `graph` fills the composition the clip becomes.
fn project(space: &str, w: u32, h: u32, graph: impl FnOnce(&mut Project, Id, Id)) -> (ProjectRef, SequenceRef) {
    let (p, s) = Setup::space(w, h, space).build();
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
        params.set_json(k.schema, id, x, None).unwrap()
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, comp: Id, from: Id, to: Id, port: &str) {
    let n = p.comp(comp).unwrap().find(to);
    let i = n.map_or(0, |n| n.info().unwrap().port_named(port).unwrap());
    connect_comp_nodes(p, comp, from, to, i).unwrap()
}
fn out(p: &mut Project, comp: Id, node: Id) {
    connect_comp_nodes(p, comp, node, 0, 0).unwrap()
}
fn clear() -> RenderOpts {
    RenderOpts { transparent: true, ..opts(W, H) }
}
fn source() -> FrameRef {
    frame(&Pic::from_fn(W as usize, H as usize, |x, y, i, j| {
        let c = vista(x, y, 1.0 / H as f32);
        let g = gauss(i, j, 3) * 0.01;
        [c[0] + g, c[1] + g, c[2] + g, 1.0]
    }))
}
fn show(p: &ProjectRef, s: &SequenceRef, o: &RenderOpts) -> Pic {
    let f = source();
    render_at(p, s, Time::SECOND, o, &move |_: &Need| Some(f.clone()))
}

#[test]
fn an_untouched_composition_is_its_clip() {
    for space in ["rec709", "slog3-sgamut3cine", "nlog", "hlg"] {
        for output in ["rec709-g24", "pq", "acescg"] {
            for graded in [false, true] {
                let (p, s) = Setup::space(W, H, space).build();
                let mut p = Project::clone(&p);
                p.color.output = output.into();
                if output == "pq" {
                    p.color.peak_nits = 1000.0
                }
                let clip = s.video[0].clips[0].id;
                if graded {
                    mutate_grade(&mut p, s.id, clip, |g| g.nodes[0].params.set_f(schemas::node(), "exposure", 0.5)).unwrap();
                }
                let plain = Arc::new(p.clone());
                comp_of_clips(&mut p, s.id, &[clip], "").unwrap();
                let comp = Arc::new(p);
                let a = show(&plain, plain.seq(s.id).unwrap(), &opts(W, H));
                let b = show(&comp, comp.seq(s.id).unwrap(), &opts(W, H));
                // pictures made for a display keep their way; a grade on them works in another space than on the clip itself
                let d = max_diff(&a, &b);
                let top = a.px.iter().flatten().fold(1.0f32, |m, v| m.max(*v));
                let display = !pn_color::space(space).scene_referred() || (space, output) == ("hlg", "pq");
                if display && graded && output == "acescg" {
                    // the inverse of a display rendering has no end: what a stop more is there depends on where it is added
                    continue;
                }
                let tol = if display && graded { 0.04 } else { 0.006 };
                assert!(d <= tol * top, "{space} to {output}, graded {graded}: off by {d} (brightest {top})");
            }
        }
    }
}
#[test]
fn layers_of_tracks_are_merged_as_they_lay() {
    let (p, s) = Setup::new(W, H).build();
    let mut p = Project::clone(&p);
    let up = add_track(&mut p, s.id, TrackKind::Video, None, "").unwrap();
    let m = s.video[0].clips[0].media;
    let d = place(
        &mut p,
        s.id,
        &SourceSpec { media: m, want_audio: false, ..Default::default() },
        PlaceMode::Overwrite,
        Time::ZERO,
        Some(up),
        None,
        None,
    )
    .unwrap()
    .video[0];
    let v = schemas::clip_video();
    let c = p.clip_mut(s.id, d).unwrap();
    c.video.set_json(v, "zoom", &json!(0.5), None).unwrap();
    c.video.set_json(v, "position", &json!([40, -20]), None).unwrap();
    let plain = Arc::new(p.clone());
    let low = s.video[0].clips[0].id;
    comp_of_clips(&mut p, s.id, &[low, d], "").unwrap();
    let comp = Arc::new(p);
    let (a, b) = (show(&plain, plain.seq(s.id).unwrap(), &opts(W, H)), show(&comp, comp.seq(s.id).unwrap(), &opts(W, H)));
    assert!(max_diff(&a, &b) < 0.006, "{}", max_diff(&a, &b));
}
/// Display light of a swatch on a Rec.709 timeline is the swatch.
#[test]
fn swatches_look_like_themselves() {
    for (space, most) in [("rec709", 0.004), ("slog3-sgamut3cine", 0.025)] {
        for c in [[1.0f32, 1.0, 1.0], [0.5, 0.5, 0.5], [0.05, 0.05, 0.05], [0.7, 0.4, 0.3], [0.2, 0.4, 0.6], [0.0, 0.0, 0.0]] {
            let (p, s) = project(space, W, H, |p, g, _| {
                let n = add(p, g, "color", json!({"color": [c[0], c[1], c[2], 1.0]}));
                out(p, g, n)
            });
            let got = show(&p, &s, &opts(W, H)).at(10, 10);
            // a swatch is sRGB, the output gamma 2.4
            let want = c.map(|v| pn_color::Transfer::Srgb.decode(v as f64).powf(1.0 / 2.4) as f32);
            for k in 0..3 {
                assert!((got[k] - want[k]).abs() < most, "{space} {c:?}: {got:?} want {want:?}");
            }
        }
    }
}
#[test]
fn chains_of_transforms_filter_once() {
    let both = |a: Value, b: Value| {
        project("rec709", W, H, |p, g, l| {
            let t = add(p, g, "transform", a);
            let u = add(p, g, "transform", b);
            wire(p, g, l, t, "image");
            wire(p, g, t, u, "image");
            out(p, g, u)
        })
    };
    // away and back, far out of the frame: nothing is lost
    let (p, s) = both(json!({"center": [1.8, 0.2], "scale": 0.1}), json!({"center": [-12.5, 3.5], "scale": 10}));
    let (q, r) = project("rec709", W, H, |_, _, _| {});
    let d = max_diff(&show(&p, &s, &opts(W, H)), &show(&q, &r, &opts(W, H)));
    assert!(d < 0.004, "{d}");
    // two turns are one
    let (p, s) = both(json!({"rotation": 20, "scale": [1.4, 1.4]}), json!({"rotation": 25, "scale": [0.9, 0.9]}));
    let (q, r) = both(json!({"rotation": 45, "scale": [1.26, 1.26]}), json!({}));
    let d = max_diff(&show(&p, &s, &opts(W, H)), &show(&q, &r, &opts(W, H)));
    assert!(d < 0.004, "{d}");
    // a transform of the picture is the transform of the clip
    let (p, s) = both(json!({"rotation": 12, "scale": [0.8, 0.6], "center": [0.55, 0.42]}), json!({}));
    let (q, r) = Setup::new(W, H).build();
    let mut q = Project::clone(&q);
    let c = q.clip_mut(r.id, r.video[0].clips[0].id).unwrap();
    let v = schemas::clip_video();
    c.video.set_json(v, "rotation", &json!(12), None).unwrap();
    c.video.set_json(v, "zoom", &json!([0.8, 0.6]), None).unwrap();
    c.video.set_json(v, "position", &json!([0.05 * W as f64, -0.08 * H as f64]), None).unwrap();
    let q = Arc::new(q);
    let d = max_diff(&show(&p, &s, &clear()), &show(&q, q.seq(r.id).unwrap(), &clear()));
    assert!(d < 0.02, "{d}");
}
#[test]
fn filtered_transforms_are_exact_on_linear_pictures() {
    // a picture that is a plane of light stays one under any transform: sampling adds nothing of its own
    let plane = |x: f64, y: f64| 0.2 + 0.4 * x + 0.2 * y;
    let f = frame(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
        let v = plane((i as f64 + 0.5) / W as f64, (j as f64 + 0.5) / H as f64).powf(1.0 / 2.4) as f32;
        [v, v, v, 1.0]
    }));
    for (rot, scale) in [(10.0f64, 1.5f64), (33.0, 0.4), (0.0, 0.15), (80.0, 3.0)] {
        let (p, s) = project("rec709", W, H, |p, g, l| {
            // a blur of nothing keeps the transform from becoming the placement of the loader
            let b = add(p, g, "crop", json!({"left": 0.001}));
            let t = add(p, g, "transform", json!({"rotation": rot, "scale": scale, "center": [0.45, 0.6]}));
            wire(p, g, l, b, "image");
            wire(p, g, b, t, "image");
            out(p, g, t)
        });
        let f = f.clone();
        let got = render_at(&p, &s, Time::SECOND, &clear(), &move |_: &Need| Some(f.clone()));
        let (c, sn) = (rot.to_radians().cos(), rot.to_radians().sin());
        let mut seen = 0;
        for y in 0..H as usize {
            for x in 0..W as usize {
                let d = [x as f64 + 0.5 - 0.45 * W as f64, y as f64 + 0.5 - 0.6 * H as f64];
                let q = [(d[0] * c + d[1] * sn) / scale + 0.5 * W as f64, (-d[0] * sn + d[1] * c) / scale + 0.5 * H as f64];
                let m = 4.0f64.max(2.0 / scale);
                if q[0] < m || q[1] < m || q[0] > W as f64 - m || q[1] > H as f64 - m {
                    continue;
                }
                seen += 1;
                let px = got.at(x, y);
                let want = plane(q[0] / W as f64, q[1] / H as f64).powf(1.0 / 2.4) as f32;
                assert!((px[0] - want).abs() < 0.004 && px[3] > 0.998, "{rot} {scale} at {x},{y}: {px:?} want {want}");
            }
        }
        assert!(seen > 100, "{rot} {scale}");
    }
}
#[test]
fn the_same_graph_at_every_size() {
    let graph = |p: &mut Project, g: Id, l: Id| {
        let t = add(p, g, "transform", json!({"scale": 0.7, "rotation": 8, "center": [0.45, 0.55]}));
        wire(p, g, l, t, "image");
        let b = add(p, g, "fx.gaussian_blur", json!({"radius": 20, "edge": "clamp"}));
        wire(p, g, t, b, "image");
        let m = add(p, g, "mask.ellipse", json!({"size": [0.2, 0.3], "softness": 60}));
        wire(p, g, m, b, "mask");
        let s = add(
            p,
            g,
            "shape",
            json!({"type": "star", "size": [300, 300], "fill_color": "#ff8800", "stroke": true, "stroke_width": 24, "stroke_color": "#2244ff", "radius": 20, "center": [0.7, 0.4]}),
        );
        wire(p, g, b, s, "below");
        let n = add(p, g, "noise", json!({"scale": 300, "octaves": 1}));
        let c = add(p, g, "crop", json!({"left": 0.1, "right": 0.6, "top": 0.2, "bottom": 0.5, "softness": 40}));
        wire(p, g, n, c, "image");
        let x = add(p, g, "merge", json!({"opacity": 60}));
        wire(p, g, s, x, "bg");
        wire(p, g, c, x, "fg");
        out(p, g, x)
    };
    let f = scene_frame(Scene::Vista, 1280, 720);
    let at = |w: u32, h: u32| {
        let (p, s) = project("rec709", 1280, 720, graph);
        let f = f.clone();
        render_at(&p, &s, Time::SECOND, &RenderOpts { transparent: false, ..opts(w, h) }, &move |_: &Need| Some(f.clone()))
    };
    let (big, small) = (at(1280, 720).box_down(2), at(640, 360));
    let e = psnr(&big, &small);
    assert!(e > 36.0, "{e} dB");
}
#[test]
fn kernels_and_single_operations_draw_the_same_and_twice_the_same() {
    let (p, s) = project("slog3-sgamut3cine", W, H, |p, g, l| {
        let c = add(p, g, "gain", json!({"gain": [1.1, 0.9, 1.0, 1.0], "saturation": 1.3, "contrast": 1.1}));
        wire(p, g, l, c, "image");
        let t = add(p, g, "transform", json!({"scale": 0.6, "rotation": 14}));
        wire(p, g, c, t, "image");
        let d = add(p, g, "gradient", json!({}));
        let m = add(p, g, "merge", json!({"blend": "multiply", "opacity": 80}));
        wire(p, g, d, m, "bg");
        wire(p, g, t, m, "fg");
        let e = add(p, g, "mask.rect", json!({"softness": 30, "radius": 40}));
        wire(p, g, e, m, "mask");
        out(p, g, m)
    });
    let f = source();
    let frames = move |_: &Need| Some(f.clone());
    let single = Plan::build(&p, &s, Time::SECOND, &RenderOpts { exact: false, ..opts(W, H) });
    let (a, info) = render_info(&single, &frames);
    assert!(info.warnings.is_empty() && info.complete);
    let exact = Plan::build(&p, &s, Time::SECOND, &opts(W, H));
    let (b, _) = render_info(&exact, &frames);
    let (c, _) = render_info(&exact, &frames);
    assert!(b.px == c.px, "the same plan twice");
    assert!(max_diff(&a, &b) < 2e-3, "{}", max_diff(&a, &b));
}
#[test]
fn masks_limit_and_colour_outside_is_untouched() {
    let (p, s) = project("rec709", W, H, |p, g, l| {
        let c = add(p, g, "gain", json!({"exposure": -2}));
        wire(p, g, l, c, "image");
        let m = add(p, g, "mask.path", json!({}));
        mutate_comp(p, g, |_, c| {
            c.find_mut(m).unwrap().shapes = vec![Arc::new(VShape::new(999_990, vector::rectangle([0.5, 0.5], [0.25, 0.25])))];
            Ok(())
        })
        .unwrap_err(); // an id that is not below next_id is refused
        mutate_comp(p, g, |p, c| {
            c.find_mut(m).unwrap().shapes = vec![Arc::new(VShape::new(p.new_id(), vector::rectangle([0.5, 0.5], [0.25, 0.25])))];
            Ok(())
        })
        .unwrap();
        wire(p, g, m, c, "mask");
        out(p, g, c)
    });
    let (q, r) = project("rec709", W, H, |_, _, _| {});
    let (a, b) = (show(&p, &s, &opts(W, H)), show(&q, &r, &opts(W, H)));
    for y in 0..H as usize {
        for x in 0..W as usize {
            let inside = (W as usize / 4..W as usize * 3 / 4).contains(&x) && (H as usize / 4..H as usize * 3 / 4).contains(&y);
            let (u, v) = (a.at(x, y), b.at(x, y));
            if inside {
                // two stops in light of a display of gamma 2.4
                let want = v[1].max(0.0) * 0.25f32.powf(1.0 / 2.4);
                assert!((u[1] - want).abs() < 0.006, "{x},{y}: {u:?} want {want}");
            } else {
                assert!((0..3).all(|k| (u[k] - v[k]).abs() < 1e-3), "{x},{y}: {u:?} {v:?}");
            }
        }
    }
}
/// The matte of a mask node as a grey picture.
fn matte(w: u32, h: u32, make: impl FnOnce(&mut Project, Id) -> Id) -> Vec<f32> {
    let (p, s) = project("rec709", w, h, |p, g, _| {
        let white = add(p, g, "color", json!({"color": "#ffffff"}));
        let m = make(p, g);
        let a = add(p, g, "alpha.set", json!({}));
        wire(p, g, white, a, "image");
        wire(p, g, m, a, "matte");
        out(p, g, a)
    });
    let f = source();
    let pic = render_at(&p, &s, Time::SECOND, &RenderOpts { transparent: true, ..opts(w, h) }, &move |_: &Need| Some(f.clone()));
    pic.px.iter().map(|p| p[3]).collect()
}
#[test]
fn outlines_join_and_every_point_has_its_own_feather() {
    let (w, h) = (480usize, 270usize);
    let shapes = |p: &mut Project, g: Id, list: Vec<VShape>| {
        let m = add(p, g, "mask.path", json!({}));
        mutate_comp(p, g, |p, c| {
            let n = c.find_mut(m).unwrap();
            n.shapes = list.into_iter().map(|s| Arc::new(VShape { id: p.new_id(), ..s })).collect();
            Ok(())
        })
        .unwrap();
        m
    };
    // operations in their order, against a sampled reference
    let e = |c: [f32; 2], r: [f32; 2], op: ShapeOp| VShape { op, ..VShape::new(0, vector::ellipse(c, r)) };
    for ops in [
        [ShapeOp::Add, ShapeOp::Subtract],
        [ShapeOp::Intersect, ShapeOp::Exclude],
        [ShapeOp::Exclude, ShapeOp::Intersect],
        [ShapeOp::Subtract, ShapeOp::Add],
    ] {
        let list = vec![e([0.4, 0.5], [0.2, 0.35], ShapeOp::Add), e([0.55, 0.5], [0.2, 0.3], ops[0]), e([0.5, 0.35], [0.1, 0.2], ops[1])];
        let got = matte(w as u32, h as u32, |p, g| shapes(p, g, list.clone()));
        let inside = |s: &VShape, x: f64, y: f64| {
            let p = &s.states[0].points;
            let c = [(p[1].p[0] + p[3].p[0]) as f64 * 0.5, (p[0].p[1] + p[2].p[1]) as f64 * 0.5];
            let r = [(p[1].p[0] - c[0] as f32) as f64, (p[2].p[1] - c[1] as f32) as f64];
            // an ellipse of four cubics is one within 3 parts in 10,000
            (((x - c[0]) / r[0]).powi(2) + ((y - c[1]) / r[1]).powi(2) < 1.0) as u8 as f64
        };
        let mut off = 0.0;
        for j in 0..h {
            for i in 0..w {
                let mut want = 0.0;
                for k in 0..64 {
                    let (x, y) =
                        ((i as f64 + (k % 8) as f64 / 8.0 + 0.0625) / w as f64, (j as f64 + (k / 8) as f64 / 8.0 + 0.0625) / h as f64);
                    let mut v = inside(&list[0], x, y);
                    for s in &list[1..] {
                        v = s.op.join(v, inside(s, x, y))
                    }
                    want += v / 64.0
                }
                let d = (got[j * w + i] as f64 - want).abs();
                assert!(d < 0.3, "{ops:?} at {i},{j}: {} want {want}", got[j * w + i]);
                off += d
            }
        }
        assert!(off / ((w * h) as f64) < 0.002, "{ops:?}: {}", off / ((w * h) as f64));
    }
    // a square with a hard left side and a right side that fades over 80 px@1080 outside and 40 inside
    let mut sq = vector::rectangle([0.5, 0.5], [0.2, 0.3]);
    sq[1].feather = [40.0, 80.0];
    sq[2].feather = [40.0, 80.0];
    let got = matte(w as u32, h as u32, |p, g| shapes(p, g, vec![VShape::new(0, sq)]));
    let k = h as f64 / 1080.0;
    let (left, right) = (0.3 * w as f64, 0.7 * w as f64);
    let row = h / 2;
    for i in 0..w {
        let x = i as f64 + 0.5;
        let v = got[row * w + i] as f64;
        if x < left - 1.0 || x > right + 80.0 * k + 1.0 {
            assert!(v < 1e-3, "{i}: {v}")
        } else if x > left + 1.0 && x < right - 40.0 * k - 1.0 {
            assert!(v > 0.999, "{i}: {v}")
        } else if x > right - 40.0 * k {
            let t = ((right + 80.0 * k - x) / (120.0 * k)).clamp(0.0, 1.0);
            let want = t * t * (3.0 - 2.0 * t);
            assert!((v - want).abs() < 0.01, "{i}: {v} want {want}")
        }
    }
    // along the top the band grows from nothing to its full width: it only gets wider to the right
    let edge = |i: usize| (0..h / 2).filter(|j| (0.01..0.99).contains(&got[j * w + i])).count();
    assert!(
        edge((0.35 * w as f64) as usize) <= 10 && edge((0.65 * w as f64) as usize) >= 15,
        "{} {}",
        edge((0.35 * w as f64) as usize),
        edge((0.65 * w as f64) as usize)
    );
}
#[test]
fn outlines_move_with_their_states_and_their_track() {
    let (w, h) = (320usize, 180usize);
    let got = matte(w as u32, h as u32, |p, g| {
        let m = add(p, g, "mask.path", json!({"track_pos": [0.1, 0.0]}));
        mutate_comp(p, g, |p, c| {
            let mut s = VShape::new(p.new_id(), vector::rectangle([0.2, 0.5], [0.1, 0.1]));
            s.set_at(Time::SECOND * 2, vector::rectangle([0.6, 0.5], [0.1, 0.3]), true);
            c.find_mut(m).unwrap().shapes = vec![Arc::new(s)];
            Ok(())
        })
        .unwrap();
        m
    });
    // at 1 s: centre 0.4 + 0.1, half height 0.2
    let on: Vec<(usize, usize)> = (0..w * h).filter(|i| got[*i] > 0.5).map(|i| (i % w, i / w)).collect();
    let (x0, x1) = (on.iter().map(|p| p.0).min().unwrap(), on.iter().map(|p| p.0).max().unwrap() + 1);
    let (y0, y1) = (on.iter().map(|p| p.1).min().unwrap(), on.iter().map(|p| p.1).max().unwrap() + 1);
    assert_eq!((x0, x1, y0, y1), (w * 4 / 10, w * 6 / 10, h * 3 / 10, h * 7 / 10));
}
#[test]
fn shapes_cover_what_they_say() {
    let area = |v: Value| -> f64 {
        let (w, h) = (960u32, 540u32);
        let (p, s) = project("rec709", w, h, |p, g, _| {
            let n = add(p, g, "shape", v);
            out(p, g, n)
        });
        let f = source();
        let pic = render_at(&p, &s, Time::SECOND, &RenderOpts { transparent: true, ..opts(w, h) }, &move |_: &Need| Some(f.clone()));
        // px@1080
        pic.px.iter().map(|p| p[3] as f64).sum::<f64>() * 4.0
    };
    let near = |got: f64, want: f64, what: &str| assert!((got / want - 1.0).abs() < 0.01, "{what}: {got} want {want}");
    let pi = std::f64::consts::PI;
    near(area(json!({"type": "rectangle", "size": [400, 300]})), 120_000.0, "rectangle");
    near(area(json!({"type": "rectangle", "size": [400, 300], "radius": 60, "rotation": 30})), 120_000.0 - (4.0 - pi) * 3600.0, "rounded");
    near(area(json!({"type": "ellipse", "size": [400, 300], "scale": 1.5})), pi * 200.0 * 150.0 * 2.25, "ellipse");
    near(area(json!({"type": "polygon", "sides": 6, "size": [400, 400]})), 1.5 * 3f64.sqrt() * 200.0 * 200.0, "hexagon");
    near(area(json!({"type": "star", "sides": 5, "inner": 50, "size": [400, 400]})), 10.0 * 0.5 * 200.0 * 100.0 * (pi / 5.0).sin(), "star");
    let ring = |w: f64, h: f64, t: f64| (w + t) * (h + t) - (w - t) * (h - t);
    near(
        area(json!({"type": "rectangle", "size": [400, 300], "fill": false, "stroke": true, "stroke_width": 20})),
        ring(400.0, 300.0, 20.0),
        "stroke",
    );
    near(
        area(json!({"type": "rectangle", "size": [400, 300], "fill": false, "stroke": true, "stroke_width": 20, "stroke_side": "inside"})),
        120_000.0 - 360.0 * 260.0,
        "inside",
    );
    near(
        area(
            json!({"type": "rectangle", "size": [400, 300], "fill": false, "stroke": true, "stroke_width": 20, "stroke_side": "outside", "join": "round"}),
        ),
        2.0 * 20.0 * 700.0 + pi * 400.0,
        "outside",
    );
    near(area(json!({"type": "line", "size": [600, 0], "stroke_width": 30})), 18_000.0, "line");
    near(area(json!({"type": "line", "size": [600, 0], "stroke_width": 30, "cap": "round"})), 18_000.0 + pi * 225.0, "round caps");
    near(area(json!({"type": "line", "size": [600, 0], "stroke_width": 30, "dash": 40, "gap": 20})), 12_000.0, "dashes");
    near(area(json!({"type": "line", "size": [600, 0], "stroke_width": 30, "trim_start": 25, "trim_end": 50})), 4_500.0, "trimmed");
    near(
        area(json!({"type": "ellipse", "size": [100, 100], "repeat": 5, "repeat_offset": [120, 0], "center": [0.3, 0.5]})),
        5.0 * pi * 2500.0,
        "copies",
    );
    near(
        area(
            json!({"type": "ellipse", "size": [100, 100], "repeat": 2, "repeat_offset": [300, 0], "repeat_opacity": 50, "center": [0.3, 0.5]}),
        ),
        1.5 * pi * 2500.0,
        "fading copies",
    );
    near(area(json!({"type": "rectangle", "size": [400, 300], "fill_opacity": 50})), 60_000.0, "half opaque");
}
#[test]
fn time_nodes_show_other_moments() {
    // each frame is its number
    let frames = |n: &Need| {
        let i = FrameRate::new(24, 1).to_frame(n.t);
        Some(frame_idx(&Pic::flat(W as usize, H as usize, [i as f32 / 100.0, 0.0, 0.0, 1.0]), i))
    };
    let at = |v: Vec<(&str, Value)>| {
        let (p, s) = project("rec709", W, H, |p, g, l| {
            let mut last = l;
            for (k, v) in v {
                let n = add(p, g, k, v);
                wire(p, g, last, n, "image");
                last = n
            }
            out(p, g, last)
        });
        render_at(&p, &s, Time::SECOND * 2, &opts(W, H), &frames).at(5, 5)[0] * 100.0
    };
    let near = |got: f32, want: f32| assert!((got - want).abs() < 0.35, "{got} want {want}");
    near(at(vec![]), 48.0);
    near(at(vec![("time.offset", json!({"frames": -10}))]), 38.0);
    near(at(vec![("time.offset", json!({"frames": -10})), ("time.offset", json!({"frames": 4}))]), 42.0);
    near(at(vec![("time.speed", json!({"speed": -0.5, "around": 1.0}))]), 12.0);
    near(at(vec![("time.freeze", json!({"at": 0.5}))]), 12.0);
    // the mean of light of three frames
    let l = |f: f32| (f / 100.0).powf(2.4);
    let want = ((l(48.0) + l(46.0) * 0.5 + l(44.0) * 0.25) / 1.75).powf(1.0 / 2.4) * 100.0;
    near(at(vec![("time.echo", json!({"count": 3, "step": -2, "decay": 50}))]), want);
}
#[test]
fn a_composition_is_an_effect() {
    let (p, s) = Setup::space(W, H, "slog3-sgamut3cine").build();
    let mut p = Project::clone(&p);
    let clip = s.video[0].clips[0].id;
    let plain = Arc::new(p.clone());
    let g = new_comp(&mut p, "fx");
    let i = add(&mut p, g, "input", json!({}));
    out(&mut p, g, i);
    let f = p.new_id();
    p.clip_mut(s.id, clip).unwrap().fx.push(Effect { comp: g, ..Effect::new(f, "comp") });
    let same = Arc::new(p.clone());
    let a = show(&plain, plain.seq(s.id).unwrap(), &opts(W, H));
    let b = show(&same, same.seq(s.id).unwrap(), &opts(W, H));
    assert!(max_diff(&a, &b) < 0.006, "{}", max_diff(&a, &b));
    // a stop brighter in scene light is what exposure in the grade does
    let k = add(&mut p, g, "gain", json!({"exposure": 1}));
    wire(&mut p, g, i, k, "image");
    out(&mut p, g, k);
    let mut q = Project::clone(&plain);
    mutate_grade(&mut q, s.id, clip, |g| g.nodes[0].params.set_f(schemas::node(), "exposure", 1.0)).unwrap();
    let (p, q) = (Arc::new(p), Arc::new(q));
    let (a, b) = (show(&p, p.seq(s.id).unwrap(), &opts(W, H)), show(&q, q.seq(s.id).unwrap(), &opts(W, H)));
    assert!(max_diff(&a, &b) < 0.01, "{}", max_diff(&a, &b));
}
#[test]
fn effects_work_inside_their_masks_only() {
    let (p, s) = Setup::space(W, H, "nlog").build();
    let mut p = Project::clone(&p);
    let clip = s.video[0].clips[0].id;
    let plain = Arc::new(p.clone());
    let (f, m) = (p.new_id(), p.new_id());
    let mut e = effect("gaussian_blur", json!({"radius": 80}));
    (e.id, e.masks) = (f, vec![Arc::new(VShape::new(m, vector::ellipse([0.5, 0.5], [0.2, 0.3])))]);
    e.mask_params.set_json(schemas::window(), "track_pos", &json!([0.1, 0.0]), None).unwrap();
    p.clip_mut(s.id, clip).unwrap().fx.push(e.clone());
    let masked = Arc::new(p.clone());
    (e.masks, e.mask_params) = (vec![], ParamSet::default());
    p.clip_mut(s.id, clip).unwrap().fx = vec![e];
    let full = Arc::new(p);
    let pic = |p: &ProjectRef| show(p, p.seq(s.id).unwrap(), &opts(W, H));
    let (a, b, c) = (pic(&plain), pic(&masked), pic(&full));
    // the plain clip goes through the same passes when it has an effect: compare with the layer as the effect sees it
    for y in 0..H as usize {
        for x in 0..W as usize {
            let d = (((x as f64 + 0.5) / W as f64 - 0.6) / 0.2).powi(2) + (((y as f64 + 0.5) / H as f64 - 0.5) / 0.3).powi(2);
            if d > 1.05 {
                assert!((0..3).all(|k| (a.at(x, y)[k] - b.at(x, y)[k]).abs() < 2e-3), "{x},{y}");
            } else if d < 0.95 {
                assert!((0..3).all(|k| (c.at(x, y)[k] - b.at(x, y)[k]).abs() < 2e-3), "{x},{y}");
            }
        }
    }
}
#[test]
fn links_are_drawn() {
    let (p, s) = Setup::new(W, H).build();
    let mut p = Project::clone(&p);
    let clip = s.video[0].clips[0].id;
    let v = schemas::clip_video();
    let mut q = p.clone();
    p.clip_mut(s.id, clip).unwrap().video.set_json(v, "zoom", &json!({"link": "0.5 + 0.25 * time"}), None).unwrap();
    p.clip_mut(s.id, clip).unwrap().video.set_json(v, "rotation", &json!({"link": "@clip.zoom.x * 20"}), None).unwrap();
    q.clip_mut(s.id, clip).unwrap().video.set_json(v, "zoom", &json!(0.75), None).unwrap();
    q.clip_mut(s.id, clip).unwrap().video.set_json(v, "rotation", &json!(15), None).unwrap();
    let (p, q) = (Arc::new(p), Arc::new(q));
    let (a, b) = (show(&p, p.seq(s.id).unwrap(), &opts(W, H)), show(&q, q.seq(s.id).unwrap(), &opts(W, H)));
    assert!(max_diff(&a, &b) < 1e-3, "{}", max_diff(&a, &b));
    // a broken one is told
    let mut r = Project::clone(&q);
    r.clip_mut(s.id, clip).unwrap().video.set_json(v, "opacity", &json!({"link": "@clip:98765.opacity", "value": 50}), None).unwrap();
    let r = Arc::new(r);
    let f = source();
    let plan = Plan::build(&r, r.seq(s.id).unwrap(), Time::SECOND, &opts(W, H));
    let (_, info) = render_info(&plan, &move |_: &Need| Some(f.clone()));
    assert!(info.warnings.iter().any(|w| w.contains("98765")), "{:?}", info.warnings);
    // inside of a composition, over a published parameter of its user
    let (c, t) = project("rec709", W, H, |p, g, l| {
        let a = add(p, g, "gain", json!({}));
        let b = add(p, g, "gain", json!({"exposure": {"link": format!("@comp/{a}.exposure * -1")}}));
        wire(p, g, l, a, "image");
        wire(p, g, a, b, "image");
        out(p, g, b);
        let id = publish(p, g, a, "exposure", "Light").unwrap();
        let ps = p.comp(g).unwrap().published_schema();
        let (seq, clip) = p.comp_users(g)[0];
        p.clip_mut(seq, clip).unwrap().gen_params.set_json(ps, &id, &json!({"link": "2 + time"}), None).unwrap()
    });
    let (d, u) = project("rec709", W, H, |_, _, _| {});
    let (a, b) = (show(&c, &t, &opts(W, H)), show(&d, &u, &opts(W, H)));
    assert!(max_diff(&a, &b) < 0.004, "up and down again: {}", max_diff(&a, &b));
}
#[test]
fn what_is_unknown_is_handed_through_and_told() {
    let (p, s) = project("rec709", W, H, |p, g, l| {
        let n = add(p, g, "gain", json!({"exposure": 3}));
        wire(p, g, l, n, "image");
        out(p, g, n);
        mutate_comp(p, g, |_, c| {
            c.find_mut(n).unwrap().kind = "particles.emit".into();
            Ok(())
        })
        .unwrap()
    });
    let f = source();
    let plan = Plan::build(&p, &s, Time::SECOND, &opts(W, H));
    let frames = move |_: &Need| Some(f.clone());
    let (a, info) = render_info(&plan, &frames);
    assert!(info.warnings.iter().any(|w| w.contains("particles.emit")), "{:?}", info.warnings);
    let (q, r) = project("rec709", W, H, |_, _, _| {});
    assert!(max_diff(&a, &show(&q, &r, &opts(W, H))) < 1e-3);
    // missing frames are not cached as if they were pictures
    let (p, s) = project("rec709", W, H, |p, g, l| {
        let n = add(p, g, "fx.gaussian_blur", json!({"radius": 30}));
        wire(p, g, l, n, "image");
        out(p, g, n)
    });
    let plan = Plan::build(&p, &s, Time::SECOND, &opts(W, H));
    for _ in 0..3 {
        let (_, info) = render_info(&plan, &|_: &Need| None);
        assert!(!info.complete);
    }
    let (a, info) = render_info(&plan, &frames);
    assert!(info.complete && a.mean()[1] > 0.1);
    let (b, _) = render_info(&plan, &frames);
    let (c, _) = render_info(&plan, &frames);
    assert!(a.px == b.px && b.px == c.px, "from the cache the same bytes");
}
#[test]
fn every_kind_of_node_draws_something_finite() {
    let f = source();
    let mut quiet = vec![];
    for kind in comp_kinds::all() {
        let k = comp_kinds::kind(&kind).unwrap();
        let (p, s) = project("slog3-sgamut3cine", W, H, |p, g, l| {
            let m = add(p, g, "mask.ellipse", json!({"softness": 40}));
            let n = add(p, g, &kind, json!({}));
            for (i, d) in k.ports.iter().enumerate() {
                let from = match d.ty {
                    comp_kinds::PortType::Mask => m,
                    comp_kinds::PortType::Shape => add(p, g, "shape.star", json!({})),
                    comp_kinds::PortType::Particles => add(p, g, "particle.emitter", json!({"rate": 200})),
                    comp_kinds::PortType::Scene => add(p, g, "3d.shape", json!({})),
                    comp_kinds::PortType::Material => add(p, g, "mat.pbr", json!({})),
                    comp_kinds::PortType::Deep => add(p, g, "deep.read", json!({"path": deep_file()})),
                    _ => l,
                };
                connect_comp_nodes(p, g, from, n, i).unwrap()
            }
            if k.out == comp_kinds::PortType::Particles {
                let r = add(p, g, "particle.render", json!({}));
                wire(p, g, n, r, "particles");
                out(p, g, r)
            } else if k.out == comp_kinds::PortType::Deep {
                let r = add(p, g, "deep.to_image", json!({}));
                wire(p, g, n, r, "deep");
                out(p, g, r)
            } else if matches!(k.out, comp_kinds::PortType::Scene | comp_kinds::PortType::Material) {
                let mut n = n;
                if k.out == comp_kinds::PortType::Material {
                    let o = add(p, g, "3d.shape", json!({}));
                    wire(p, g, n, o, "material");
                    n = o
                }
                let r = add(p, g, "3d.render", json!({}));
                wire(p, g, n, r, "scene");
                out(p, g, r)
            } else if k.out == comp_kinds::PortType::Shape {
                let r = add(p, g, "shape.render", json!({}));
                wire(p, g, n, r, "shape");
                out(p, g, r)
            } else if k.out == comp_kinds::PortType::Mask {
                let a = add(p, g, "alpha.set", json!({}));
                wire(p, g, l, a, "image");
                wire(p, g, n, a, "matte");
                out(p, g, a)
            } else {
                out(p, g, n)
            }
        });
        let frames = {
            let f = f.clone();
            move |_: &Need| Some(f.clone())
        };
        let plan = Plan::build(&p, &s, Time::SECOND, &clear());
        let (pic, info) = render_info(&plan, &frames);
        assert!(info.complete, "{kind}");
        assert!(pic.finite(), "{kind} makes numbers that are none");
        assert!(pic.px.iter().all(|p| (-0.001..=1.001).contains(&p[3])), "{kind}: alpha out of range");
        if !info.warnings.is_empty() {
            quiet.push(format!("{kind}: {:?}", info.warnings))
        }
    }
    assert!(quiet.is_empty(), "{quiet:?}");
}
fn vp(x: f32, y: f32) -> VPoint {
    VPoint::corner(x, y)
}
#[test]
fn pen_paths_are_drawn_with_holes() {
    let (w, h) = (320u32, 180u32);
    let (p, s) = project("rec709", w, h, |p, g, _| {
        let n = add(p, g, "shape", json!({"type": "path"}));
        mutate_comp(p, g, |p, c| {
            let outer = VShape::new(p.new_id(), vec![vp(0.2, 0.2), vp(0.8, 0.2), vp(0.8, 0.8), vp(0.2, 0.8)]);
            let hole = VShape { op: ShapeOp::Subtract, ..VShape::new(p.new_id(), vector::ellipse([0.5, 0.5], [0.1, 0.1])) };
            c.find_mut(n).unwrap().shapes = vec![Arc::new(outer), Arc::new(hole)];
            Ok(())
        })
        .unwrap();
        out(p, g, n)
    });
    let pic = render_at(&p, &s, Time::SECOND, &RenderOpts { transparent: true, ..opts(w, h) }, &|_: &Need| None);
    assert!(pic.at(160, 90)[3] < 0.01 && pic.at(100, 60)[3] > 0.99 && pic.at(20, 20)[3] < 0.01);
}
/// Nodes that say nothing are nothing: the bytes of the chain are those of its loader (comp-color).
#[test]
fn a_chain_of_identities_is_bit_exact() {
    let all = [
        ("gain", json!({})),
        ("grade", json!({})),
        ("matrix", json!({})),
        ("channels", json!({})),
        ("transform", json!({})),
        ("crop", json!({})),
        ("fx.gaussian_blur", json!({"radius": 0})),
        ("dissolve", json!({"amount": 0})),
        ("merge", json!({"opacity": 0})),
        ("control", json!({})),
    ];
    for space in ["rec709", "slog3-sgamut3cine"] {
        let (q, r) = project(space, W, H, |_, _, _| {});
        let b = show(&q, &r, &opts(W, H));
        let mut bad = vec![];
        // each alone, then all of them
        for i in 0..=all.len() {
            let (p, s) = project(space, W, H, |p, g, l| {
                let mut last = l;
                for (kind, v) in all.iter().enumerate().filter(|x| i == all.len() || x.0 == i).map(|x| x.1) {
                    let n = add(p, g, kind, v.clone());
                    connect_comp_nodes(p, g, last, n, 0).unwrap();
                    last = n
                }
                out(p, g, last)
            });
            let a = show(&p, &s, &opts(W, H));
            if a.px != b.px {
                bad.push(format!("{}: {}", all.get(i).map_or("all", |x| x.0), max_diff(&a, &b)))
            }
        }
        assert!(bad.is_empty(), "{space}: {bad:?}");
    }
}
/// Multiplying by alpha after dividing by it is nothing; a blur spreads a line by its standard deviation (comp-matte).
#[test]
fn mattes_multiply_divide_and_blur_exactly() {
    let shape = json!({"type": "ellipse", "size": [400, 400], "softness": 120, "fill_color": "#80c040"});
    let pic = |both: bool| {
        let (p, s) = project("rec709", W, H, |p, g, _| {
            let mut n = add(p, g, "shape", shape.clone());
            for k in if both { vec!["alpha.divide", "alpha.multiply"] } else { vec![] } {
                let x = add(p, g, k, json!({}));
                wire(p, g, n, x, "image");
                n = x
            }
            out(p, g, n)
        });
        show(&p, &s, &clear())
    };
    let d = max_diff(&pic(false), &pic(true));
    assert!(d < 1.5 / 1024.0, "{d}");
    // a thin bar: its variance grows by that of the blur
    let var = |blur: f64| -> f64 {
        let m = matte(W, H, |p, g| {
            let r = add(p, g, "mask.rect", json!({"center": [0.5, 0.5], "size": [0.02, 0.45], "softness": 0}));
            if blur == 0.0 {
                return r;
            }
            let c = add(p, g, "color", json!({"color": "#ffffff"}));
            let x = add(p, g, "matte", json!({"blur": blur}));
            wire(p, g, c, x, "image");
            wire(p, g, r, x, "matte");
            let a = add(p, g, "mask.channel", json!({"channel": "alpha"}));
            wire(p, g, x, a, "image");
            a
        });
        let row = &m[(H / 2 * W) as usize..((H / 2 + 1) * W) as usize];
        let sum: f64 = row.iter().map(|v| *v as f64).sum();
        let mean = row.iter().enumerate().map(|(x, v)| x as f64 * *v as f64).sum::<f64>() / sum;
        row.iter().enumerate().map(|(x, v)| (x as f64 - mean).powi(2) * *v as f64).sum::<f64>() / sum
    };
    let (a, b) = (var(0.0), var(120.0));
    // half of the number is the standard deviation: 60 px of 1080 lines
    let sigma = 60.0 * H as f64 / 1080.0;
    assert!(((b - a).sqrt() / sigma - 1.0).abs() < 0.02, "{} px instead of {sigma}", (b - a).sqrt());
}
/// A group draws what its nodes drew, and what was published is set from outside (comp-macro).
#[test]
fn a_group_and_a_macro_are_their_nodes() {
    let make = |how: u8| {
        project("slog3-sgamut3cine", W, H, |p, g, l| {
            let a = add(p, g, "gain", json!({"exposure": 0.7}));
            wire(p, g, l, a, "image");
            let b = add(p, g, "fx.gaussian_blur", json!({"radius": 14}));
            wire(p, g, a, b, "image");
            let m = add(p, g, "mask.ellipse", json!({"softness": 100}));
            wire(p, g, m, b, "mask");
            out(p, g, b);
            if how == 0 {
                return;
            }
            let id = group_comp_nodes(p, g, &[a, b, m], "Look").unwrap();
            let x = publish(p, g, b, "radius", "Radius").unwrap();
            if how == 1 {
                return;
            }
            // saved and added again beside it: the copy draws the same with the value given from outside
            let inner = Comp::clone(p.comp(g).unwrap().find(id).unwrap().inner.as_ref().unwrap());
            mutate_comp(p, g, |_, c| {
                let n = c.find_mut(b).unwrap();
                let s = n.schema().unwrap();
                n.params.set_f(s, "radius", 2.0)
            })
            .unwrap();
            let copy = add_macro(p, g, 0, &inner, None).unwrap();
            connect_comp_nodes(p, g, l, copy, 0).unwrap();
            mutate_comp(p, g, |_, c| {
                let n = c.find_mut(copy).unwrap();
                let s = n.schema().unwrap();
                n.params.set_f(s, &x, 14.0)
            })
            .unwrap();
            out(p, g, copy)
        })
    };
    let pics: Vec<Pic> = (0..3).map(|i| make(i)).map(|(p, s)| show(&p, &s, &opts(W, H))).collect();
    assert!(pics[0].px == pics[1].px, "grouped: {}", max_diff(&pics[0], &pics[1]));
    assert!(pics[0].px == pics[2].px, "macro: {}", max_diff(&pics[0], &pics[2]));
}
/// key-paths, auto-orient of the transform of a composition: turned along the way its centre takes (pixels of the frame, not shares of it), with its own rotation on
/// top; off it is not.
#[test]
fn a_transform_is_turned_along_its_path() {
    let keys = json!({"keys": [{"t": 0, "v": [0.2, 0.2], "interp": "linear"}, {"t": 2, "v": [0.8, 0.8], "interp": "linear"}, {"t": 4, "v": [0.5, 0.3], "interp": "linear"}]});
    let lies = |on: bool, own: f32, t: f64| {
        let (p, s) = project("rec709", W, H, |p, g, l| {
            let n = add(p, g, "transform", json!({"scale": [0.3, 0.06], "rotation": own, "center": keys, "orient": on}));
            wire(p, g, l, n, "image");
            out(p, g, n);
        });
        let f = frame(&Pic::flat(W as usize, H as usize, [0.8, 0.8, 0.8, 1.0]));
        let pic = render_at(&p, &s, Time::from_secs(t), &clear(), &move |_: &Need| Some(f.clone()));
        let at = |i: usize| [(i % W as usize) as f64 + 0.5, (i / W as usize) as f64 + 0.5];
        let (mut sum, mut mid) = (0.0f64, [0.0f64; 2]);
        for (i, c) in pic.px.iter().enumerate() {
            sum += c[3] as f64;
            (0..2).for_each(|k| mid[k] += c[3] as f64 * at(i)[k]);
        }
        let mid = mid.map(|v| v / sum);
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for (i, c) in pic.px.iter().enumerate() {
            let (w, d) = (c[3] as f64, [at(i)[0] - mid[0], at(i)[1] - mid[1]]);
            (xx, xy, yy) = (xx + w * d[0] * d[0], xy + w * d[0] * d[1], yy + w * d[1] * d[1]);
        }
        (2.0 * xy).atan2(xx - yy).to_degrees() / 2.0
    };
    let apart = |a: f64, b: f64| ((a - b + 90.0).rem_euclid(180.0) - 90.0).abs();
    for (t, d) in [(1.0, [0.6 * 320.0, 0.6 * 180.0]), (3.0, [-0.3 * 320.0, -0.5 * 180.0])] {
        let way = f64::atan2(d[1], d[0]).to_degrees();
        for own in [0.0f32, 20.0] {
            let got = lies(true, own, t);
            assert!(apart(got, way + own as f64) < 1.0, "at {t}, {own} of its own: {got:.1}, the way is {way:.1}");
        }
        assert!(apart(lies(false, 0.0, t), 0.0) < 0.3, "off");
    }
}
/// The same where the axes of the centre have keyframes of their own: along the way that the two take together, not along the lines between their keyframes.
#[test]
fn a_transform_is_turned_along_the_way_of_its_axes() {
    let key = |c: usize, ease: Option<[f32; 4]>| {
        let mut k = json!({"t": 0, "v": 0.2});
        ease.iter().for_each(|e| k["ease"] = json!(e));
        let end = [0.8, 0.7][c];
        json!({"keys": [k, {"t": 2, "v": end}]})
    };
    let axes = json!({"axes": [key(0, Some([0.9, 0.0, 0.1, 1.0])), key(1, None)]});
    let mut far = 0;
    for t in [0.3, 0.6, 1.0, 1.5, 1.8] {
        let (p, s) = project("rec709", W, H, |p, g, l| {
            let n = add(p, g, "transform", json!({"scale": [0.3, 0.06], "center": axes, "orient": true}));
            wire(p, g, l, n, "image");
            out(p, g, n);
        });
        let f = frame(&Pic::flat(W as usize, H as usize, [0.8, 0.8, 0.8, 1.0]));
        let pic = render_at(&p, &s, Time::from_secs(t), &clear(), &move |_: &Need| Some(f.clone()));
        let at = |i: usize| [(i % W as usize) as f64 + 0.5, (i / W as usize) as f64 + 0.5];
        let (mut sum, mut mid) = (0.0f64, [0.0f64; 2]);
        for (i, c) in pic.px.iter().enumerate() {
            sum += c[3] as f64;
            (0..2).for_each(|k| mid[k] += c[3] as f64 * at(i)[k]);
        }
        let mid = mid.map(|v| v / sum);
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for (i, c) in pic.px.iter().enumerate() {
            let (w, d) = (c[3] as f64, [at(i)[0] - mid[0], at(i)[1] - mid[1]]);
            (xx, xy, yy) = (xx + w * d[0] * d[0], xy + w * d[0] * d[1], yy + w * d[1] * d[1]);
        }
        let got = (2.0 * xy).atan2(xx - yy).to_degrees() / 2.0;
        let x = |t: f64| 0.6 * pn_model::params::bezier_ease(0.9, 0.0, 0.1, 1.0, (t / 2.0) as f32) as f64;
        let way = (0.5 * 0.002 / 2.0 * 180.0f64).atan2((x(t + 0.001) - x(t - 0.001)) * 320.0).to_degrees();
        let apart = |a: f64, b: f64| ((a - b + 90.0).rem_euclid(180.0) - 90.0).abs();
        assert!(apart(got, way) < 2.0, "at {t}: {got:.1}, the way is {way:.1}");
        far += (apart(way, (0.5 * 180.0f64).atan2(0.6 * 320.0).to_degrees()) > 15.0) as usize
    }
    assert!(far > 1, "the line between the keyframes would have done");
}
