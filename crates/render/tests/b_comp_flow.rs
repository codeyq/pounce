//! comp-flow: nodes of optical flow against motion that was made here and is known: vectors by their end point error (with things that cover each other, and
//! with large motion), frames between, repaired frames, smoothed and denoised frames against the truth, a picture that follows the motion of another.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;
/// Px of a 1080-line frame in one of these.
const K: f64 = 1080.0 / H as f64;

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
fn then(p: &mut Project, g: Id, from: Id, kind: &str, v: Value) -> Id {
    let n = add(p, g, kind, v);
    connect_comp_nodes(p, g, from, n, 0).unwrap();
    n
}
/// The output at frame `at` of a graph over footage whose frames are these.
fn shown(frames: &[Pic], at: i64, graph: impl FnOnce(&mut Project, Id, Id)) -> Pic {
    let (p, s) = project(graph);
    let rate = s.rate;
    let refs: Vec<FrameRef> = frames.iter().enumerate().map(|(i, f)| frame_idx(f, i as i64)).collect();
    let look = move |n: &Need| refs.get(rate.to_frame(n.about()).clamp(0, refs.len() as i64 - 1) as usize).cloned();
    render_at(&p, &s, rate.from_frame(at), &RenderOpts { transparent: true, ..opts(W as u32, H as u32) }, &look)
}
/// Light of a code of the output.
fn light(c: f32) -> f64 {
    let c = c as f64;
    c.signum() * c.abs().powf(2.4)
}
/// What moves: a chart of texture and discs, moved by `v` pixels a frame; a disc of its own (`disc`: where it is at frame 0, its motion) over it.
fn scene_at(v: (f32, f32), disc: Option<((f32, f32), (f32, f32))>, t: f32) -> Pic {
    Pic::from_fn(W, H, |_, _, i, j| {
        let (x, y) = (i as f32 + 0.5 - v.0 * t, j as f32 + 0.5 - v.1 * t);
        let (u, w) = (x / H as f32, y / H as f32);
        let g = 0.25 + 0.4 * fbm(u * 14.0 + 40.0, w * 14.0 + 40.0, 5, 9);
        let mut c = [g, g * 0.95, g * 0.9];
        let cover = |d: f32| (d + 0.5).clamp(0.0, 1.0);
        for k in 0..24u32 {
            let (cx, cy) = (40.0 + (k % 6) as f32 * 105.0 + 7.0 * ((k * 7) % 5) as f32, 40.0 + (k / 6) as f32 * 80.0 + 5.0 * ((k * 3) % 7) as f32);
            let r = 6.0 + 1.5 * ((k * 11) % 9) as f32;
            let col = [0.15 + 0.1 * (k % 7) as f32, 0.2 + 0.13 * (k % 5) as f32, 0.9 - 0.08 * (k % 9) as f32];
            c = mix3(c, col, cover(r - (x - cx).hypot(y - cy)));
        }
        if let Some(((dx, dy), (mx, my))) = disc {
            let (px, py) = (i as f32 + 0.5 - mx * t, j as f32 + 0.5 - my * t);
            let d = (px - dx).hypot(py - dy);
            // a disc of its own texture
            let s = 0.55 + 0.35 * fbm(px / 9.0, py / 9.0, 3, 4);
            c = mix3(c, [s, s * 0.6, s * 0.3], cover(55.0 - d));
        }
        [c[0], c[1], c[2], 1.0]
    })
}
fn frames(n: usize, f: impl Fn(f32) -> Pic + Sync) -> Vec<Pic> {
    std::thread::scope(|s| {
        let all: Vec<_> = (0..n).map(|i| s.spawn({ let f = &f; move || f(i as f32) })).collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    })
}
/// Inside, away from the edges of the frame (what comes in there is in neither frame).
fn inside(p: &Pic) -> Pic {
    p.crop(48, 48, W - 96, H - 96)
}

// ------------------------------------------------------------------ vectors
/// The motion of every pixel to the next frame, in frame pixels, and how sure it is.
fn vectors_of(fs: &[Pic], at: i64, v: Value) -> Vec<([f64; 2], f64)> {
    let unit_frame = v["unit"] == "frame";
    let got = shown(fs, at, |p, g, l| {
        let n = then(p, g, l, "flow.vectors", v);
        out(p, g, n)
    });
    got.px.iter().map(|c| {
        let (x, y) = (light(c[0]), light(c[1]));
        let v = if unit_frame { [x * W as f64, y * H as f64] } else { [x / K, y / K] };
        (v, light(c[2]))
    }).collect()
}
/// Mean end point error over pixels where `keep` says so.
fn epe(got: &[([f64; 2], f64)], want: impl Fn(usize, usize) -> Option<[f64; 2]>) -> (f64, usize) {
    let (mut s, mut n) = (0.0, 0);
    for j in 48..H - 48 {
        for i in 48..W - 48 {
            if let Some(w) = want(i, j) {
                let g = got[j * W + i].0;
                s += (g[0] - w[0]).hypot(g[1] - w[1]);
                n += 1
            }
        }
    }
    (s / n.max(1) as f64, n)
}
#[test]
fn vectors_are_the_motion_that_was_made() {
    // (pixels a frame, range, quality, unit)
    for (v, range, quality, unit) in [((5.3, -2.4), "medium", "better", "px"), ((0.6, 0.35), "small", "better", "frame"), ((-11.0, 7.5), "medium", "faster", "px"), ((47.0, -12.0), "large", "better", "px")] {
        let fs = frames(2, |t| scene_at(v, None, t));
        let got = vectors_of(&fs, 0, json!({"range": range, "quality": quality, "unit": unit}));
        let (e, _) = epe(&got, |_, _| Some([v.0 as f64, v.1 as f64]));
        // of what is still in the frame in the next one
        let there: Vec<usize> = (0..W * H).filter(|k| (0.0..W as f32).contains(&((k % W) as f32 + 0.5 + v.0)) && (0.0..H as f32).contains(&((k / W) as f32 + 0.5 + v.1))).collect();
        let sure = there.iter().filter(|k| got[**k].1 > 0.5).count() as f64 / there.len() as f64;
        println!("{v:?} {range} {quality} {unit}: end point error {e:.3} px, sure {:.1} %", sure * 100.0);
        assert!(e < 0.25, "{v:?} {range} {quality}: {e}");
        assert!(sure > 0.95, "{v:?}: sure of {sure}");
    }
    // backwards: the motion to the frame before
    let v = (6.0, 3.0);
    let fs = frames(3, |t| scene_at(v, None, t));
    let got = vectors_of(&fs, 1, json!({"to": "previous"}));
    let (e, _) = epe(&got, |_, _| Some([-6.0, -3.0]));
    assert!(e < 0.25, "previous: {e}");
}
/// A disc that moves otherwise than what lies behind it: where both are seen the motion is each one's own; what it covers in the next frame is not sure.
#[test]
fn vectors_where_things_cover_each_other() {
    let (bg, mv) = ((-4.0f32, 1.5f32), (14.0f32, 6.0f32));
    let disc = ((300.0f32, 170.0f32), mv);
    let fs = frames(2, |t| scene_at(bg, Some(disc), t));
    let got = vectors_of(&fs, 0, json!({}));
    let dist = |i: usize, j: usize, t: f32| (i as f32 + 0.5 - disc.0.0 - mv.0 * t).hypot(j as f32 + 0.5 - disc.0.1 - mv.1 * t);
    // inside of the disc, and far from it, by more than the patches of the estimate
    let (e_in, n_in) = epe(&got, |i, j| (dist(i, j, 0.0) < 45.0).then_some([mv.0 as f64, mv.1 as f64]));
    let (e_out, n_out) = epe(&got, |i, j| (dist(i, j, 0.0) > 70.0 && dist(i, j, 1.0) > 70.0).then_some([bg.0 as f64, bg.1 as f64]));
    println!("disc {e_in:.3} px of {n_in}, behind {e_out:.3} px of {n_out}");
    assert!(e_in < 0.4 && e_out < 0.25, "{e_in} {e_out}");
    // what the disc covers in the next frame has no motion that comes back
    let hidden: Vec<f64> = (0..W * H).filter(|k| dist(k % W, k / W, 0.0) > 58.0 && dist(k % W, k / W, 1.0) < 50.0).map(|k| got[k].1).collect();
    let unsure = hidden.iter().filter(|s| **s < 0.5).count() as f64 / hidden.len() as f64;
    println!("covered: {} pixels, {:.0} % unsure", hidden.len(), unsure * 100.0);
    assert!(hidden.len() > 400 && unsure > 0.7, "{unsure}");
}

// ------------------------------------------------------------------ tween
#[test]
fn a_tween_is_the_moment_between() {
    for (v, disc) in [((7.4, 2.2), None), ((-9.0, 4.0), Some(((320.0, 180.0), (12.0, -5.0))))] {
        let fs = frames(4, |t| scene_at(v, disc, t));
        for at in [0.5f32, 0.25] {
            let got = shown(&fs, 1, |p, g, l| {
                let n = then(p, g, l, "flow.tween", json!({"at": at}));
                out(p, g, n)
            });
            let truth = scene_at(v, disc, 1.0 + at);
            let d = psnr(&inside(&got), &inside(&truth));
            let blend = psnr(&inside(&fs[1]), &inside(&truth));
            println!("{v:?} {:?} at {at}: {d:.2} dB (the frame itself {blend:.2})", disc.is_some());
            assert!(d >= 32.0, "{d}");
            if let Some(((x, y), (mx, my))) = disc {
                // what one of the frames does not show: what lies behind the disc there and not now
                let d = |k: usize, t: f32| ((k % W) as f32 + 0.5 - x - mx * t).hypot((k / W) as f32 + 0.5 - y - my * t);
                let ring = |p: &Pic| Pic { w: 1, h: 0, px: (0..W * H).filter(|k| d(*k, 1.0 + at) > 57.0 && (d(*k, 1.0) < 54.0 || d(*k, 2.0) < 54.0)).map(|k| p.px[k]).collect() };
                let mut a = ring(&got);
                let mut b = ring(&truth);
                (a.h, b.h) = (a.px.len(), b.px.len());
                let e = psnr(&a, &b);
                println!("  what one of the frames hides: {e:.2} dB of {}", a.px.len());
                // (59.0 and 61.3 dB; 25.9 and 29.3 where motions were chosen by how alike the frames look under them)
                assert!(e >= 50.0, "{e}");
            }
        }
    }
    // between two pictures: the frame and the one two frames on, at the half
    let v = (6.0, -3.0);
    let fs = frames(4, |t| scene_at(v, None, t));
    let got = shown(&fs, 1, |p, g, l| {
        let later = then(p, g, l, "time.offset", json!({"frames": 2}));
        let n = then(p, g, l, "flow.tween", json!({"at": 0.5}));
        wire(p, g, later, n, "b");
        out(p, g, n)
    });
    let d = psnr(&inside(&got), &inside(&fs[2]));
    println!("two inputs: {d:.2} dB");
    assert!(d >= 32.0, "{d}");
}

// ------------------------------------------------------------------ repair
fn damaged(fs: &mut [Pic], which: &[usize]) {
    for k in which {
        fs[*k] = Pic::from_fn(W, H, |_, _, i, j| {
            let n = gauss(i, j, *k as u32) * 0.5;
            [0.9 + n * 0.1, 0.2, 0.8, 1.0]
        })
    }
}
#[test]
fn a_repaired_frame_is_the_one_that_was_lost() {
    let v = (8.5, -3.5);
    let truth = frames(10, |t| scene_at(v, Some(((300.0, 170.0), (-6.0, 4.0))), t));
    let mut fs = truth.clone();
    damaged(&mut fs, &[4, 6, 7]);
    for (at, frames_) in [(4, "4, 6-7"), (6, "4, 6-7"), (7, "4,6-7"), (5, "4, 6-7")] {
        let got = shown(&fs, at, |p, g, l| {
            let n = then(p, g, l, "flow.repair", json!({"frames": frames_}));
            out(p, g, n)
        });
        let d = psnr(&inside(&got), &inside(&truth[at as usize]));
        println!("frame {at}: {d:.2} dB");
        if at == 5 {
            // a good frame is as it was
            assert!(d > 50.0, "a good frame: {d}");
        } else {
            assert!(d >= 34.0, "frame {at}: {d}");
        }
    }
    // without a list every frame is made of those beside it
    let got = shown(&truth, 3, |p, g, l| {
        let n = then(p, g, l, "flow.repair", json!({}));
        out(p, g, n)
    });
    let d = psnr(&inside(&got), &inside(&truth[3]));
    assert!(d >= 34.0, "every frame: {d}");
}

// ------------------------------------------------------------------ smooth, denoise
/// A chart that moves and flickers: every frame a gain of its own.
fn flickers(k: usize) -> f32 {
    [1.0, 0.9, 1.08, 0.94, 1.05, 0.92, 1.1, 0.96, 1.02][k % 9]
}
fn gained(p: &Pic, g: f32) -> Pic {
    Pic::from_fn(p.w, p.h, |_, _, i, j| {
        let c = p.at(i as usize, j as usize);
        let l = |x: f32| (x.powf(2.4) * g).powf(1.0 / 2.4);
        [l(c[0]), l(c[1]), l(c[2]), c[3]]
    })
}
#[test]
fn smoothed_motion_is_the_mean_along_the_motion() {
    let v = (6.5, 2.0);
    let clean = frames(9, |t| scene_at(v, None, t));
    let fs: Vec<Pic> = clean.iter().enumerate().map(|(k, p)| gained(p, flickers(k))).collect();
    let at = 4usize;
    for f in [1usize, 2] {
        let got = shown(&fs, at as i64, |p, g, l| {
            let n = then(p, g, l, "flow.smooth", json!({"frames": f}));
            out(p, g, n)
        });
        // the gain of a bell over the frames
        let s = (f as f32 + 1.0) * 0.5;
        let (mut gs, mut ws) = (0.0, 0.0);
        for k in -(f as i32)..=f as i32 {
            let w = (-((k * k) as f32) / (2.0 * s * s)).exp();
            gs += flickers((at as i32 + k) as usize) * w;
            ws += w
        }
        let want = gained(&clean[at], gs / ws);
        let d = psnr(&inside(&got), &inside(&want));
        let before = psnr(&inside(&fs[at]), &inside(&want));
        println!("{f} frames: {d:.2} dB against the mean gain (the frame itself {before:.2})");
        assert!(d >= 52.0 && d > before + 6.0, "{d} {before}");
    }
    // colour alone or alpha alone: the other is the frame's own
    let got = shown(&fs, at as i64, |p, g, l| {
        let n = then(p, g, l, "flow.smooth", json!({"channels": "alpha"}));
        out(p, g, n)
    });
    assert!(psnr(&inside(&got), &inside(&fs[at])) > 50.0, "alpha alone changes no colour");
}
#[test]
fn noise_is_taken_out_along_the_motion() {
    let v = (7.0, -2.5);
    let at = 4usize;
    // a lamp that is on in this frame alone, where nothing moves: what is not alike is not taken from the others
    let lamp = |i: i32, j: i32| (100..160).contains(&i) && (60..120).contains(&j);
    let base = frames(9, |t| scene_at(v, Some(((300.0, 180.0), (-8.0, 5.0))), t));
    let clean: Vec<Pic> = base.iter().cloned().enumerate().map(|(k, p)| if k != at { p } else {
        Pic::from_fn(W, H, |_, _, i, j| { let c = p.at(i as usize, j as usize); let b = if lamp(i, j) { 0.08 } else { 0.0 }; [c[0] + b, c[1] + b, c[2] + b, 1.0] })
    }).collect();
    let noisy: Vec<Pic> = clean.iter().enumerate().map(|(k, p)| Pic::from_fn(W, H, |_, _, i, j| {
        let c = p.at(i as usize, j as usize);
        let n = |s: u32| gauss(i, j, k as u32 * 3 + s) * 0.03;
        [c[0] + n(0), c[1] + n(1), c[2] + n(2), 1.0]
    })).collect();
    let at = 4usize;
    let before = psnr(&inside(&noisy[at]), &inside(&clean[at]));
    // what averaging the same frames without their motion makes
    let still = Pic::from_fn(W, H, |_, _, i, j| {
        let mut s = [0.0f32; 4];
        for k in at - 2..=at + 2 {
            let c = noisy[k].at(i as usize, j as usize);
            (0..4).for_each(|q| s[q] += c[q] / 5.0)
        }
        s
    });
    let blurred = psnr(&inside(&still), &inside(&clean[at]));
    let got = shown(&noisy, at as i64, |p, g, l| {
        let n = then(p, g, l, "flow.denoise", json!({"frames": 2, "noise": 3}));
        out(p, g, n)
    });
    let d = psnr(&inside(&got), &inside(&clean[at]));
    // how much brighter the lamp is than what lies there in the frames beside it, kept of 0.08
    let lit = |p: &Pic| { let v: Vec<f32> = (0..W * H).filter(|k| lamp((k % W) as i32, (k / W) as i32)).map(|k| luma(p.px[k]) - luma(base[at].px[k])).collect(); v.iter().sum::<f32>() / v.len() as f32 };
    let kept = lit(&got) / lit(&clean[at]);
    println!("noisy {before:.2} dB, denoised {d:.2} dB, averaged where it stands {blurred:.2} dB; the lamp {:.0} %", kept * 100.0);
    assert!(d > before + 4.0 && d > blurred + 4.0, "{d} {before} {blurred}");
    assert!(kept > 0.8, "the lamp: {kept}");
    // no noise: nothing to take out
    let got = shown(&noisy, at as i64, |p, g, l| {
        let n = then(p, g, l, "flow.denoise", json!({"noise": 0}));
        out(p, g, n)
    });
    assert!(psnr(&got, &noisy[at]) > 50.0);
}

// ------------------------------------------------------------------ vector warp
/// Where something light lies: the middle of its alpha.
fn middle(p: &Pic) -> (f64, f64) {
    let (mut s, mut x, mut y) = (0.0, 0.0, 0.0);
    for j in 0..p.h {
        for i in 0..p.w {
            let a = p.at(i, j)[3] as f64;
            s += a;
            x += a * (i as f64 + 0.5);
            y += a * (j as f64 + 0.5)
        }
    }
    (x / s, y / s)
}
#[test]
fn a_warped_picture_follows_the_motion_of_its_plate() {
    let v = (5.5, -2.0);
    let fs = frames(9, |t| scene_at(v, None, t));
    let reference = 3i64;
    for at in [3i64, 5, 8, 1] {
        let got = shown(&fs, at, |p, g, l| {
            // what is painted at the reference frame: a disc
            let paint = add(p, g, "shape", json!({"type": "ellipse", "center": [0.45, 0.5], "size": [40.0 * K, 40.0 * K]}));
            let n = add(p, g, "flow.warp", json!({"frame": reference}));
            wire(p, g, paint, n, "image");
            wire(p, g, l, n, "plate");
            out(p, g, n)
        });
        let (x, y) = middle(&got);
        let k = (at - reference) as f64;
        let want = (0.45 * W as f64 + v.0 as f64 * k, 0.5 * H as f64 + v.1 as f64 * k);
        println!("frame {at}: ({x:.2}, {y:.2}), not ({:.2}, {:.2})", want.0, want.1);
        assert!((x - want.0).hypot(y - want.1) < 0.35, "frame {at}: ({x}, {y}) not {want:?}");
    }
}
/// Over a long stretch the plate moves further than one look of the estimator reaches, faster and faster, and grows darker: the motion is chained from plate to
/// plate.
#[test]
fn a_warped_picture_follows_its_plate_over_a_long_stretch() {
    let place = |t: f32| (4.0 * t + 0.06 * t * t, -1.5 * t);
    let fs = frames(41, |t| gained(&scene_at(place(t), None, 1.0), 1.0 - 0.008 * t));
    let reference = 3i64;
    for at in [40i64, 20, 0] {
        let got = shown(&fs, at, |p, g, l| {
            let paint = add(p, g, "shape", json!({"type": "ellipse", "center": [0.3, 0.5], "size": [40.0 * K, 40.0 * K]}));
            let n = add(p, g, "flow.warp", json!({"frame": reference}));
            wire(p, g, paint, n, "image");
            wire(p, g, l, n, "plate");
            out(p, g, n)
        });
        let (x, y) = middle(&got);
        let (a, b) = (place(at as f32), place(reference as f32));
        let want = (0.3 * W as f64 + (a.0 - b.0) as f64, 0.5 * H as f64 + (a.1 - b.1) as f64);
        println!("frame {at}: ({x:.2}, {y:.2}), not ({:.2}, {:.2})", want.0, want.1);
        assert!((x - want.0).hypot(y - want.1) < 0.5, "frame {at}: ({x}, {y}) not {want:?}");
    }
}
