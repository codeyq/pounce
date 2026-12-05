//! comp-deep: deep pictures of OpenEXR files merged, held out, coloured, moved, made flat and made points, against what is computed here; ambient occlusion,
//! fog by depth and mattes of places against their formulas.
mod common;
use common::*;
use pn_base::*;
use pn_media::DeepPicture;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: usize = 64;
const H: usize = 36;

fn project(graph: impl FnOnce(&mut Project, Id, Id)) -> (ProjectRef, SequenceRef) {
    let (p, s) = Setup::space(W as u32, H as u32, "rec709").build();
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
fn set_code(p: &mut Project, g: Id, n: Id, code: &str) {
    mutate_comp(p, g, |_, c| {
        c.find_mut(n).unwrap().params.set_text("code", code);
        Ok(())
    })
    .unwrap()
}
fn light(c: f32) -> f64 {
    let c = c as f64;
    c.signum() * c.abs().powf(2.4)
}
/// The output of a graph, as light.
fn lit(frame: &Pic, graph: impl FnOnce(&mut Project, Id, Id)) -> Vec<[f64; 4]> {
    let (p, s) = project(graph);
    let f = frame_rgba(frame);
    // (codes of straight colour times alpha: the light of the straight colour times alpha)
    let un = |c: [f32; 4], k: usize| if c[3] > 1e-5 { light(c[k] / c[3]) * c[3] as f64 } else { 0.0 };
    render_at(&p, &s, Time::ZERO, &RenderOpts { transparent: true, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone())).px.iter().map(|c| [un(*c, 0), un(*c, 1), un(*c, 2), c[3] as f64]).collect()
}
fn grey(v: f32) -> Pic {
    Pic::flat(W, H, [v, v, v, 1.0])
}
fn scratch(name: &str) -> PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-comp-deep-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}
/// A deep picture in a file of its own, packed or not.
fn file(name: &str, d: &DeepPicture, packed: bool) -> String {
    let f = scratch(name);
    std::fs::write(&f, pn_media::encode_deep(d, packed)).unwrap();
    f.to_string_lossy().into_owned()
}
fn rnd(i: usize, j: usize, s: u32) -> f32 {
    pixel_code::rand([i as f64, j as f64, s as f64]) as f32
}
/// Samples of their own in every pixel: points, and stretches that overlap each other and the samples of the other picture.
fn samples(seed: u32) -> DeepPicture {
    DeepPicture::of(W, H, |i, j| {
        let n = (rnd(i, j, seed) * 4.0) as usize;
        (0..n)
            .map(|k| {
                let r = |s: u32| rnd(i, j, seed * 31 + k as u32 * 7 + s);
                let z = 1.0 + 8.0 * r(1);
                let zb = if r(2) > 0.5 { z + 3.0 * r(3) } else { z };
                let a = 0.1 + 0.8 * r(4);
                (z, zb, [r(5) * a, r(6) * a, r(7) * a, a])
            })
            .collect()
    })
}
/// The flat picture of samples as thin slices make it: every stretch in many thin parts, all of them in the order of their depths, each over what lies behind.
fn sorted_over(all: &[(f32, f32, [f32; 4])]) -> [f64; 4] {
    let mut thin: Vec<(f64, [f64; 4])> = vec![];
    for (z, zb, c) in all {
        let c = c.map(|x| x as f64);
        if zb <= z {
            thin.push((*z as f64, c));
            continue;
        }
        let n = 3000;
        let a = 1.0 - (1.0 - c[3].min(1.0 - 1e-9)).powf(1.0 / n as f64);
        for k in 0..n {
            let at = *z as f64 + (*zb - *z) as f64 * (k as f64 + 0.5) / n as f64;
            thin.push((at, [c[0] * a / c[3], c[1] * a / c[3], c[2] * a / c[3], a]))
        }
    }
    thin.sort_by(|a, b| a.0.total_cmp(&b.0));
    thin.iter().fold([0.0; 4], |o, (_, c)| std::array::from_fn(|k| o[k] + c[k] * (1.0 - o[3])))
}
fn of(d: &DeepPicture, i: usize) -> Vec<(f32, f32, [f32; 4])> {
    d.samples(i).map(|k| (d.z[k], d.zback[k], d.rgba[k])).collect()
}
#[track_caller]
fn near(got: &[[f64; 4]], want: impl Fn(usize) -> [f64; 4], tol: f64, what: &str) {
    let mut worst = (0.0, 0);
    for i in 0..W * H {
        let w = want(i);
        let e = (0..4).map(|k| (got[i][k] - w[k]).abs()).fold(0.0, f64::max);
        if e > worst.0 {
            worst = (e, i)
        }
    }
    assert!(worst.0 <= tol, "{what}: off by {} at {}: {:?}, not {:?}", worst.0, worst.1, got[worst.1], want(worst.1));
}

/// GF: a deep merge is the sorted over of all samples of both, also where stretches overlap.
#[test]
fn deep_merge_equals_sorted_over() {
    let (a, b) = (samples(1), samples(2));
    for packed in [false, true] {
        let (fa, fb) = (file(&format!("a{packed}.exr"), &a, packed), file(&format!("b{packed}.exr"), &b, packed));
        let got = lit(&grey(0.0), |p, g, _| {
            let (ra, rb) = (add(p, g, "deep.read", json!({"path": fa})), add(p, g, "deep.read", json!({"path": fb})));
            let m = add(p, g, "deep.merge", json!({}));
            wire(p, g, ra, m, "a");
            wire(p, g, rb, m, "b");
            let f = add(p, g, "deep.to_image", json!({}));
            wire(p, g, m, f, "deep");
            out(p, g, f)
        });
        near(&got, |i| sorted_over(&[of(&a, i), of(&b, i)].concat()), 3e-3, &format!("packed {packed}"));
    }
}
/// What lies behind a holdout comes through as much as it lets through; what lies in front does not change.
#[test]
fn a_holdout_takes_out_what_lies_behind_it() {
    let d = DeepPicture::of(W, H, |_, _| vec![(5.0, 5.0, [0.6, 0.3, 0.2, 1.0]), (2.0, 2.0, [0.1, 0.1, 0.3, 0.4])]);
    let h = DeepPicture::of(W, H, |i, _| if i < W / 2 { vec![(3.0, 3.0, [0.9, 0.9, 0.9, 0.7])] } else { vec![(3.0, 4.0, [0.0, 0.0, 0.0, 0.5]), (8.0, 8.0, [0.0, 0.0, 0.0, 1.0])] });
    let (fd, fh) = (file("d.exr", &d, true), file("h.exr", &h, true));
    let got = lit(&grey(0.0), |p, g, _| {
        let (rd, rh) = (add(p, g, "deep.read", json!({"path": fd})), add(p, g, "deep.read", json!({"path": fh})));
        let n = add(p, g, "deep.holdout", json!({}));
        wire(p, g, rd, n, "deep");
        wire(p, g, rh, n, "holdout");
        let f = add(p, g, "deep.to_image", json!({}));
        wire(p, g, n, f, "deep");
        out(p, g, f)
    });
    near(&got, |i| {
        // the far sample through what lies before it: 0.3 of the first holdout, all of the stretch (0.5); what lies at 8 is behind it
        let t = if i % W < W / 2 { 0.3 } else { 0.5 };
        let back = [0.6 * t, 0.3 * t, 0.2 * t, t];
        std::array::from_fn(|k| [0.1, 0.1, 0.3, 0.4][k] + back[k] * 0.6)
    }, 3e-3, "holdout");
}
/// The colour of a picture on every sample, as much as its alpha; it lies at the depths of the samples among those of another picture.
#[test]
fn recolouring_gives_samples_the_colour_of_a_picture() {
    let d = DeepPicture::of(W, H, |_, _| vec![(1.0, 1.0, [0.9, 0.0, 0.0, 0.5]), (2.0, 2.0, [0.0, 0.9, 0.0, 0.5])]);
    let e = DeepPicture::of(W, H, |_, _| vec![(1.5, 1.5, [0.05, 0.1, 0.2, 1.0])]);
    let (fd, fe) = (file("rd.exr", &d, false), file("re.exr", &e, false));
    // a picture of its own: x, y, a third
    let colour = |i: usize| [((i % W) as f64 + 0.5) / W as f64, ((i / W) as f64 + 0.5) / H as f64, 1.0 / 3.0];
    for merged in [false, true] {
        let got = lit(&grey(0.0), |p, g, _| {
            let c = add(p, g, "custom", json!({}));
            set_code(p, g, c, "vec4(x, y, 1 / 3, 1)");
            let rd = add(p, g, "deep.read", json!({"path": fd}));
            let n = add(p, g, "deep.recolor", json!({}));
            wire(p, g, rd, n, "deep");
            wire(p, g, c, n, "color");
            let mut last = n;
            if merged {
                let re = add(p, g, "deep.read", json!({"path": fe}));
                let m = add(p, g, "deep.merge", json!({}));
                wire(p, g, n, m, "a");
                wire(p, g, re, m, "b");
                last = m
            }
            let f = add(p, g, "deep.to_image", json!({}));
            wire(p, g, last, f, "deep");
            out(p, g, f)
        });
        near(&got, |i| {
            let c = colour(i);
            if merged {
                // the nearer sample over the other picture, which hides the farther one
                [c[0] * 0.5 + 0.05 * 0.5, c[1] * 0.5 + 0.1 * 0.5, c[2] * 0.5 + 0.2 * 0.5, 1.0]
            } else {
                [c[0] * 0.75, c[1] * 0.75, c[2] * 0.75, 0.75]
            }
        }, 4e-3, &format!("merged {merged}"));
    }
}
/// A deep picture lies in the frame as footage does, whatever size it has and however large the frame is drawn: coloured by a picture, merged with one of half the size,
/// moved, and of another shape in the middle.
#[test]
fn deep_pictures_lie_in_the_frame() {
    let d = DeepPicture::of(W, H, |_, _| vec![(2.0, 2.0, [0.9, 0.0, 0.0, 0.5])]);
    // half as many pixels; nearer, on the left half
    let e = DeepPicture::of(W / 2, H / 2, |i, _| if i < W / 4 { vec![(1.0, 1.0, [0.4, 0.2, 0.1, 1.0])] } else { vec![] });
    // as wide as high
    let q = DeepPicture::of(H, H, |_, _| vec![(1.0, 1.0, [0.4, 0.2, 0.1, 1.0])]);
    let (fd, fe, fq) = (file("fd.exr", &d, false), file("fe.exr", &e, false), file("fq.exr", &q, false));
    for (w, h) in [(W, H), (W / 2, H / 2), (W * 2, H * 2)] {
        let seen = |graph: &dyn Fn(&mut Project, Id) -> Id| {
            let (p, s) = project(|p, g, _| {
                let last = graph(p, g);
                let f = add(p, g, "deep.to_image", json!({}));
                wire(p, g, last, f, "deep");
                out(p, g, f)
            });
            let f = frame_rgba(&grey(0.0));
            let px = render_at(&p, &s, Time::ZERO, &RenderOpts { transparent: true, ..opts(w as u32, h as u32) }, &move |_: &Need| Some(f.clone())).px;
            // at a part of the frame: the light and what it covers
            move |x: f64, y: f64| {
                let c = px[(y * h as f64) as usize * w + (x * w as f64) as usize];
                [0, 1, 2, 3].map(|k| if k == 3 { c[3] as f64 } else if c[3] > 1e-5 { light(c[k] / c[3]) * c[3] as f64 } else { 0.0 })
            }
        };
        let close = |got: [f64; 4], want: [f64; 4], tol: f64, what: &str| assert!((0..4).all(|k| (got[k] - want[k]).abs() < tol), "{w} by {h}, {what}: {got:?}, not {want:?}");
        for turned in [false, true] {
            let at = seen(&|p, g| {
                let c = add(p, g, "custom", json!({}));
                set_code(p, g, c, "vec4(x, y, 1 / 3, 1)");
                let rd = add(p, g, "deep.read", json!({"path": fd}));
                let n = add(p, g, "deep.recolor", json!({}));
                wire(p, g, rd, n, "deep");
                wire(p, g, c, n, "color");
                let re = add(p, g, "deep.read", json!({"path": fe}));
                let m = add(p, g, "deep.merge", json!({}));
                wire(p, g, if turned { re } else { n }, m, "a");
                wire(p, g, if turned { n } else { re }, m, "b");
                m
            });
            // (colours by the pixels of the first picture: of the smaller one as far as its pixels reach)
            close(at(0.2, 0.6), [0.4, 0.2, 0.1, 1.0], 0.01, "the nearer one");
            close(at(0.8, 0.4), [0.4, 0.2, 1.0 / 6.0, 0.5], 0.02, "the farther one, coloured");
        }
        let at = seen(&|p, g| add(p, g, "deep.read", json!({"path": fq})));
        close(at(0.5, 0.5), [0.4, 0.2, 0.1, 1.0], 0.01, "as wide as high: the middle");
        close(at(0.1, 0.5), [0.0; 4], 0.01, "beside it");
        close(at(0.9, 0.5), [0.0; 4], 0.01, "beside it");
        // moved by a quarter of the frame
        let at = seen(&|p, g| {
            let r = add(p, g, "deep.read", json!({"path": fq}));
            let t = add(p, g, "deep.transform", json!({"offset": [480.0, 0.0]}));
            wire(p, g, r, t, "deep");
            t
        });
        close(at(0.7, 0.5), [0.4, 0.2, 0.1, 1.0], 0.01, "moved: where it is");
        close(at(0.4, 0.5), [0.0; 4], 0.01, "moved: where it was");
    }
}
/// Samples moved by whole pixels and between them, and in depth: what lies in front changes.
#[test]
fn a_deep_transform_moves_samples() {
    let d = DeepPicture::of(W, H, |i, j| if (20..30).contains(&i) && (10..20).contains(&j) { vec![(3.0, 3.0, [0.8, 0.4, 0.2, 1.0])] } else { vec![] });
    let e = DeepPicture::of(W, H, |_, _| vec![(4.0, 4.0, [0.1, 0.2, 0.3, 1.0])]);
    let (fd, fe) = (file("td.exr", &d, false), file("te.exr", &e, false));
    let k = 1080.0 / H as f64;
    for (dx, dy, z) in [(3.0, 2.0, 0.0), (1.5, 0.0, 0.0), (0.0, 0.0, 2.0)] {
        let got = lit(&grey(0.0), |p, g, _| {
            let rd = add(p, g, "deep.read", json!({"path": fd}));
            let t = add(p, g, "deep.transform", json!({"offset": [dx * k, dy * k], "z_offset": z}));
            wire(p, g, rd, t, "deep");
            let re = add(p, g, "deep.read", json!({"path": fe}));
            let m = add(p, g, "deep.merge", json!({}));
            wire(p, g, t, m, "a");
            wire(p, g, re, m, "b");
            let f = add(p, g, "deep.to_image", json!({}));
            wire(p, g, m, f, "deep");
            out(p, g, f)
        });
        near(&got, |i| {
            let (x, y) = ((i % W) as f64 + 0.5 - dx, (i / W) as f64 + 0.5 - dy);
            // how much of this pixel the moved square covers
            let cover = |a: f64, lo: f64, hi: f64| ((a + 0.5).min(hi) - (a - 0.5).max(lo)).clamp(0.0, 1.0);
            let c = cover(x, 20.0, 30.0) * cover(y, 10.0, 20.0);
            let (front, back) = if z > 0.0 { ([0.1, 0.2, 0.3, 1.0], [0.8, 0.4, 0.2, 1.0]) } else { ([0.8, 0.4, 0.2, 1.0], [0.1, 0.2, 0.3, 1.0]) };
            if z > 0.0 {
                return front;
            }
            std::array::from_fn(|k| front[k] * c + back[k] * (1.0 - c))
        }, 3e-3, &format!("{dx} {dy} {z}"));
    }
}
/// The light of a picture where something nearer stands beside it, as much as the share of a disc about it that it fills.
#[test]
fn ambient_occlusion_is_the_share_of_what_stands_nearer() {
    let r = 8.0;
    let k = 1080.0 / H as f64;
    let got = lit(&grey(1.0), |p, g, l| {
        // nearer on the left half
        let d = add(p, g, "custom", json!({}));
        set_code(p, g, d, &format!("vec4(x < 0.5 ? 1 : 2, 0, 0, 1)"));
        let n = add(p, g, "channel.ao", json!({"radius": r * k, "range": 0.5, "output": "matte", "source": "red"}));
        wire(p, g, l, n, "image");
        wire(p, g, d, n, "depth");
        out(p, g, n)
    });
    for i in 0..W {
        let x = i as f64 + 0.5 - W as f64 / 2.0;
        // the share of the disc beyond the edge
        let share = if x <= 0.0 { 0.0 } else if x >= r { 0.0 } else { let q = x / r; (q.acos() - q * (1.0 - q * q).sqrt()) / std::f64::consts::PI };
        let v = got[(H / 2) * W + i][1];
        let want = light_of(1.0 - share);
        assert!((v - want).abs() < 0.05, "x {x}: {v} not {want} ({share})");
    }
}
/// What the matte (1 less the occlusion) is as light of the output.
fn light_of(v: f64) -> f64 {
    v
}
/// Fog by depth: the picture through exp(-density × beyond where it begins), the fog behind it.
#[test]
fn fog_is_its_formula() {
    let got = lit(&grey(0.6), |p, g, l| {
        let d = add(p, g, "custom", json!({}));
        set_code(p, g, d, "vec4(x * 10, 0, 0, 1)");
        let n = add(p, g, "channel.fog", json!({"near": 2.0, "density": 0.3, "color": [1.0, 1.0, 1.0, 1.0], "source": "red"}));
        wire(p, g, l, n, "image");
        wire(p, g, d, n, "depth");
        out(p, g, n)
    });
    let base = light(0.6);
    near(&got, |i| {
        let z = ((i % W) as f64 + 0.5) / W as f64 * 10.0;
        let t = (-0.3 * (z - 2.0).max(0.0)).exp();
        let v = base * t + 1.0 * (1.0 - t);
        [v, v, v, 1.0]
    }, 4e-3, "fog");
}
/// A matte of the places of a position pass: inside a ball or a box about a point, soft towards its edge.
#[test]
fn a_position_matte_is_its_shape() {
    for (shape, soft) in [("sphere", 0.0), ("sphere", 30.0), ("box", 20.0)] {
        let got = lit(&grey(0.0), |p, g, _| {
            let pos = add(p, g, "custom", json!({}));
            set_code(p, g, pos, "vec4(x * 4, y * 2, 0.5, 1)");
            let n = add(p, g, "channel.position", json!({"shape": shape, "center": [2.0, 1.0, 0.5], "size": [1.0, 0.6, 1.0], "softness": soft}));
            wire(p, g, pos, n, "position");
            // (as the alpha of white)
            let c = add(p, g, "color", json!({"color": [1.0, 1.0, 1.0, 1.0]}));
            let a = add(p, g, "alpha.set", json!({}));
            wire(p, g, c, a, "image");
            wire(p, g, n, a, "matte");
            out(p, g, a)
        });
        near(&got, |i| {
            let (x, y) = (((i % W) as f64 + 0.5) / W as f64 * 4.0, ((i / W) as f64 + 0.5) / H as f64 * 2.0);
            let (qx, qy) = ((x - 2.0) / 1.0, (y - 1.0) / 0.6);
            let d = if shape == "box" { qx.abs().max(qy.abs()) } else { (x - 2.0).hypot(y - 1.0) / 1.0 };
            let s = soft / 100.0;
            // (without softness the edge is where halves of the pass say: no pixel near it is asked)
            if s == 0.0 && (d - 1.0).abs() < 0.02 {
                return got[i];
            }
            let m = if s > 0.0 { let t = ((d - (1.0 - s)) / s).clamp(0.0, 1.0); 1.0 - t * t * (3.0 - 2.0 * t) } else if d <= 1.0 { 1.0 } else { 0.0 };
            [m, m, m, m]
        }, 0.02, shape);
    }
}
/// Samples become marks in space where the camera that saw them sees them again: at their pixels, whatever their depth.
#[test]
fn deep_points_stand_where_their_pixels_are() {
    let at = [(16usize, 9usize, 10.0f32), (48, 27, 20.0), (40, 12, 6.0)];
    let d = DeepPicture::of(W, H, |i, j| at.iter().filter(|a| a.0 == i && a.1 == j).map(|a| (a.2, a.2, [1.0, 1.0, 1.0, 1.0])).collect());
    let f = file("points.exr", &d, false);
    let got = lit(&grey(0.0), |p, g, _| {
        let r = add(p, g, "deep.read", json!({"path": f}));
        let pts = add(p, g, "deep.to_points", json!({"dots": 60.0, "color": [1.0, 1.0, 1.0, 1.0]}));
        wire(p, g, r, pts, "deep");
        let s = add(p, g, "3d.render", json!({"shadows": false}));
        wire(p, g, pts, s, "scene");
        out(p, g, s)
    });
    for (i, j, z) in at {
        // where the light of the mark lies, about its pixel
        let (mut s, mut x, mut y) = (0.0, 0.0, 0.0);
        for jj in j.saturating_sub(5)..(j + 6).min(H) {
            for ii in i.saturating_sub(5)..(i + 6).min(W) {
                let v = got[jj * W + ii][3];
                (s, x, y) = (s + v, x + v * (ii as f64 + 0.5), y + v * (jj as f64 + 0.5))
            }
        }
        assert!(s > 0.5, "nothing at ({i}, {j})");
        let (x, y) = (x / s, y / s);
        println!("depth {z}: ({x:.2}, {y:.2}) for ({}, {})", i as f64 + 0.5, j as f64 + 0.5);
        assert!((x - i as f64 - 0.5).hypot(y - j as f64 - 0.5) < 0.5, "({x}, {y}) not ({i}, {j})");
    }
}

/// The flat picture of a deep file in a frame of `w` by `h`, as light.
fn flat_of(path: &str, (w, h): (usize, usize)) -> Vec<[f64; 4]> {
    let (p, s) = Setup::space(w as u32, h as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, g) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let r = add(&mut p, g, "deep.read", json!({"path": path}));
    let f = add(&mut p, g, "deep.to_image", json!({}));
    wire(&mut p, g, r, f, "deep");
    out(&mut p, g, f);
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let frame = frame_rgba(&Pic::flat(w, h, [0.0, 0.0, 0.0, 1.0]));
    let un = |c: [f32; 4], k: usize| if c[3] > 1e-5 { light(c[k] / c[3]) * c[3] as f64 } else { 0.0 };
    let o = RenderOpts { transparent: true, ..opts(w as u32, h as u32) };
    render_at(&p, &s, Time::ZERO, &o, &move |_: &Need| Some(frame.clone())).px.iter().map(|c| [un(*c, 0), un(*c, 1), un(*c, 2), c[3] as f64]).collect()
}
fn written(name: &str, d: &DeepPicture, how: pn_media::DeepOut) -> String {
    let f = scratch(name);
    std::fs::write(&f, pn_media::encode_deep_as(d, &how)).unwrap();
    f.to_string_lossy().into_owned()
}
/// Deep tiles, packed or not, are read as scan lines are; a data window lies where it lies in the display window; the light of a file is in the colour space
/// that it names (its primaries and white, `chromaticities`, as of a flat file) and is made flat in the light of the composition.
#[test]
fn deep_tiles_windows_and_the_light_a_file_names() {
    let d = samples(3);
    let want = flat_of(&file("lines.exr", &d, false), (W, H));
    near(&want, |i| sorted_over(&of(&d, i)), 3e-3, "scan lines");
    for (tiles, zips) in [((16, 8), true), ((7, 5), false), ((64, 64), true)] {
        let f = written(&format!("tiles-{}-{zips}.exr", tiles.0), &d, pn_media::DeepOut { zips, tiles: Some(tiles), ..Default::default() });
        near(&flat_of(&f, (W, H)), |i| want[i], 1e-6, &format!("tiles of {tiles:?}"));
    }
    // a data window of 20 by 12 at (10, 5): nothing beside it
    let small = DeepPicture::of(20, 12, |i, j| of(&d, j * W + i));
    let f = written("window.exr", &small, pn_media::DeepOut { tiles: Some((8, 8)), display: Some((10, 5, W, H)), ..Default::default() });
    near(&flat_of(&f, (W, H)), |i| {
        let (x, y) = ((i % W) as i64 - 10, (i / W) as i64 - 5);
        if (0..20).contains(&x) && (0..12).contains(&y) { want[y as usize * W + x as usize] } else { [0.0; 4] }
    }, 1e-6, "a data window");
    // ACES2065-1, named by its primaries: brought into the light of the composition (colours near grey, which stay in Rec. 709)
    let warm = DeepPicture::of(W, H, |i, j| of(&d, j * W + i).into_iter().map(|(z, zb, c)| (z, zb, [0.5 * c[3], 0.4 * c[3], 0.3 * c[3], c[3]])).collect());
    let plain = flat_of(&written("plain.exr", &warm, Default::default()), (W, H));
    let ap0 = [0.7347f32, 0.2653, 0.0, 1.0, 0.0001, -0.077, 0.32168, 0.33767];
    let aces = flat_of(&written("aces.exr", &warm, pn_media::DeepOut { chromaticities: Some(ap0), ..Default::default() }), (W, H));
    let m = pn_color::Gamut::Ap0.to(pn_color::Gamut::Rec709);
    near(&aces, |i| {
        let v = m.apply([plain[i][0], plain[i][1], plain[i][2]]);
        [v[0], v[1], v[2], plain[i][3]]
    }, 3e-3, "ACES2065-1");
    assert!((0..W * H).any(|i| (aces[i][0] - plain[i][0]).abs() > 0.05), "the primaries change the light");
}
/// Deep files of another program: the four layers of OpenEXR's sample images (openexr-images, v2/LowResLeftView: Balls, Ground, Leaves, Trunks; deep scan
/// lines packed as ZIPS, lines from the bottom up, data windows of their own, written by the OpenEXR library; BSD-3-Clause), merged and made flat, are the flat
/// picture that comes with them (composited.exr). The files are not kept here: `POUNCE_OPENEXR_IMAGES` names the folder that holds them, else
/// target/scratch/openexr-images.
#[test]
fn deep_files_of_another_program_are_what_it_composited() {
    let dir = std::env::var_os("POUNCE_OPENEXR_IMAGES").map(PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/openexr-images"));
    let names = ["Balls", "Ground", "Leaves", "Trunks"];
    if !names.iter().chain(&["composited"]).all(|n| dir.join(format!("{n}.exr")).is_file()) {
        pn_base::skips::missing(&format!("OpenEXR's sample images (v2/LowResLeftView) in {}", dir.display()));
        return;
    }
    let (w, h) = (1024usize, 576usize);
    let (p, s) = Setup::space(w as u32, h as u32, "rec709").build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, g) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let mut last = add(&mut p, g, "deep.read", json!({"path": dir.join("Balls.exr")}));
    for n in &names[1..] {
        let r = add(&mut p, g, "deep.read", json!({"path": dir.join(format!("{n}.exr"))}));
        let m = add(&mut p, g, "deep.merge", json!({}));
        wire(&mut p, g, last, m, "a");
        wire(&mut p, g, r, m, "b");
        last = m
    }
    let f = add(&mut p, g, "deep.to_image", json!({}));
    wire(&mut p, g, last, f, "deep");
    out(&mut p, g, f);
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let frame = frame_rgba(&Pic::flat(w, h, [0.0, 0.0, 0.0, 1.0]));
    let o = RenderOpts { transparent: true, ..opts(w as u32, h as u32) };
    let got = render_at(&p, &s, Time::ZERO, &o, &move |_: &Need| Some(frame.clone()));
    // theirs, as codes of the same curve (straight colour as it is read, times alpha)
    let theirs = pn_media::load_image(&dir.join("composited.exr")).unwrap();
    assert_eq!((theirs.w as usize, theirs.h as usize), (w, h));
    let code = |l: f32| l.max(0.0).powf(1.0 / 2.4).min(1.0);
    let want = Pic::from_fn(w, h, |_, _, i, j| {
        let c = theirs.px[j as usize * w + i as usize];
        [code(c[0]) * c[3], code(c[1]) * c[3], code(c[2]) * c[3], c[3]]
    });
    // (theirs has a data window a pixel inside of the display window)
    let (mine, want) = (got.crop(1, 1, w - 2, h - 2), want.crop(1, 1, w - 2, h - 2));
    let d = psnr(&mine, &want);
    let worst = max_diff(&mine, &want);
    let alpha = (0..mine.px.len()).map(|k| (mine.px[k][3] - want.px[k][3]).abs()).fold(0.0f32, f32::max);
    let off = (0..mine.px.len()).filter(|k| (0..4).any(|c| (mine.px[*k][c] - want.px[*k][c]).abs() > 0.01)).count();
    println!("the composite of OpenEXR's samples: {d:.2} dB, codes off by {worst:.4} at most, alpha by {alpha:.4}; {off} pixels by more than 0.01");
    save_png("deep_openexr_samples", &mine);
    save_png("deep_openexr_theirs", &want);
    let e = Pic::from_fn(mine.w, mine.h, |_, _, i, j| { let (a, b) = (mine.at(i as usize, j as usize), want.at(i as usize, j as usize)); let e = (0..4).map(|c| (a[c] - b[c]).abs()).fold(0.0f32, f32::max) * 10.0; [e, e, e, 1.0] });
    save_png("deep_openexr_off", &e);
    // (76.3 dB, codes off by 0.036 at most, at 4 pixels by more than 0.01; alpha by 0.0005)
    assert!(d >= 70.0 && alpha < 0.002 && off < 40, "{d} {worst} {alpha} {off}");
}
