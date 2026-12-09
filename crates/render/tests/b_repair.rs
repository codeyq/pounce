//! fx-restore-dust and fx-object-removal: dust that is put into footage and what it is without it, dead pixels, patches, frames that are replaced, things that are
//! taken away from a pan whose ground is known.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 960;
const H: usize = 540;

/// Frame `at` of a recording with effects on its clip.
fn shot(frames: &[FrameRef], fx: Vec<Effect>, at: i64, set: impl FnOnce(&mut Clip)) -> (Pic, RenderInfo) {
    let mut s = Setup::new(W as u32, H as u32);
    s.p.color.defaults.mode = PipelineMode::Bypass;
    s.clip.fx = fx;
    set(&mut s.clip);
    let (p, q) = s.build();
    let (frames, rate) = (frames.to_vec(), q.rate);
    let plan = Plan::build(&p, &q, rate.from_frame(at), &RenderOpts { quality: Quality::High, ..opts(W as u32, H as u32) });
    render_info(&plan, &move |n: &Need| frames.get(rate.to_frame(n.about()).clamp(0, frames.len() as i64 - 1) as usize).cloned())
}
fn ground(x: f32, y: f32) -> V3 {
    let g = 0.2 + 0.5 * fbm(x * 9.0 + 40.0, y * 9.0 + 40.0, 5, 9);
    [g, g * 0.95, g * 0.85]
}
/// A slow pan over a ground, a disc that goes another way, grain.
fn footage(t: f32, seed: u32) -> Pic {
    let px = 1.0 / H as f32;
    Pic::from_fn(W, H, |x, y, i, j| {
        let mut c = ground(x - 0.006 * t, y - 0.002 * t);
        let (u, v) = (x - 0.6 - 0.018 * t, y - 0.45 + 0.004 * t);
        let m = 0.3 + 0.5 * fbm(u * 18.0 + 3.0, v * 18.0, 4, 31);
        c = mix3(c, [m, 0.5 * m, 0.3], ((0.12 - u.hypot(v)) / px + 0.5).clamp(0.0, 1.0));
        let n = 0.008 * gauss(i, j, seed);
        [c[0] + n, c[1] + n, c[2] + n, 1.0]
    })
}
/// Specks of film dirt of one frame: place px, radius px, tone.
fn specks(seed: u32, n: usize) -> Vec<(f32, f32, f32, f32)> {
    let r = |k: u32| (gauss(k as i32, seed as i32, 77).abs() * 1.37).fract();
    (0..n as u32).map(|k| (30.0 + r(k * 5 + 1) * (W as f32 - 60.0), 30.0 + r(k * 5 + 2) * (H as f32 - 60.0), 1.6 + 3.6 * r(k * 5 + 3), if r(k * 5 + 4) > 0.5 { 0.03 } else { 0.95 })).collect()
}
fn dirt(p: &Pic, s: &[(f32, f32, f32, f32)]) -> Pic {
    Pic::from_fn(W, H, |_, _, i, j| {
        let mut c = p.at(i as usize, j as usize);
        for (x, y, r, v) in s {
            let k = (r - (i as f32 + 0.5 - x).hypot(j as f32 + 0.5 - y) + 0.5).clamp(0.0, 1.0);
            (0..3).for_each(|q| c[q] += (v - c[q]) * k)
        }
        c
    })
}
fn diff(a: V4, b: V4) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}
/// Of the pixels that dust covered how many are as they were, and of the others how many are not.
fn restored(got: &Pic, dirty: &Pic, clean: &Pic) -> (f64, f64) {
    let (mut dust, mut good, mut other, mut spoiled) = (0.0, 0.0, 0.0, 0.0);
    for i in 0..W * H {
        if diff(dirty.px[i], clean.px[i]) > 0.08 {
            dust += 1.0;
            good += (diff(got.px[i], clean.px[i]) < 0.08) as u8 as f64
        } else {
            other += 1.0;
            spoiled += (diff(got.px[i], dirty.px[i]) > 0.03) as u8 as f64
        }
    }
    (good / dust, spoiled / other)
}
/// fx-restore-dust: of the dust that was put in at least 90 % is taken out, of the rest at most 2 % changed.
#[test]
fn dust_is_found_and_taken_out() {
    let clean: Vec<Pic> = (0..7).map(|t| footage(t as f32, 100 + t)).collect();
    let dirty: Vec<Pic> = clean.iter().enumerate().map(|(i, p)| dirt(p, &specks(i as u32, 60))).collect();
    let fs: Vec<FrameRef> = dirty.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect();
    for at in [2usize, 3, 4] {
        let (got, info) = shot(&fs, vec![effect("dust", json!({}))], at as i64, |_| {});
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        let (good, spoiled) = restored(&got, &dirty[at], &clean[at]);
        println!("frame {at}: {:.1} % taken out, {:.2} % of the rest changed", good * 100.0, spoiled * 100.0);
        if at == 3 {
            save_png("dust-dirty", &dirty[at]);
            save_png("dust-got", &got);
        }
        assert!(good >= 0.9 && spoiled <= 0.02, "{good} {spoiled}");
    }
    // footage without dust stays what it is
    let cs: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect();
    let (got, _) = shot(&cs, vec![effect("dust", json!({}))], 3, |_| {});
    let (plain, _) = shot(&cs, vec![], 3, |_| {});
    let changed = (0..W * H).filter(|i| diff(got.px[*i], plain.px[*i]) > 0.03).count() as f64 / (W * H) as f64;
    println!("without dust {:.3} % changed", changed * 100.0);
    assert!(changed <= 0.005, "{changed}");
    // what is taken for dust there, whether mending it is seen or not
    let (m, _) = shot(&cs, vec![effect("dust", json!({"show_mask": true}))], 3, |_| {});
    let taken = m.px.iter().filter(|c| c[0] > 0.5).count() as f64 / (W * H) as f64;
    println!("without dust {:.3} % taken for it", taken * 100.0);
    assert!(taken <= 0.005, "{taken}");
    // what is larger than dust and there for one frame (a flash, a bird) is none
    let flash = dirt(&clean[3], &[(500.0, 300.0, 34.0, 0.95)]);
    let mut with = cs.clone();
    with[3] = frame_idx(&flash, 3);
    let (got, _) = shot(&with, vec![effect("dust", json!({}))], 3, |_| {});
    let kept = (0..W * H).filter(|i| diff(flash.px[*i], clean[3].px[*i]) > 0.2).map(|i| (diff(got.px[i], flash.px[i]) < 0.03) as u8 as f64).collect::<Vec<_>>();
    let kept = kept.iter().sum::<f64>() / kept.len() as f64;
    println!("of a large flash {:.1} % stay", kept * 100.0);
    assert!(kept > 0.97, "{kept}");
}
/// Dark or bright dust alone; nothing found, nothing done; the mask that is shown.
#[test]
fn dust_is_what_is_asked_for() {
    let clean: Vec<Pic> = (0..5).map(|t| footage(t as f32, 100 + t)).collect();
    let dirty: Vec<Pic> = clean.iter().enumerate().map(|(i, p)| dirt(p, &specks(i as u32 + 9, 60))).collect();
    let fs: Vec<FrameRef> = dirty.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect();
    let of = |v: Value| shot(&fs, vec![effect("dust", v)], 2, |_| {}).0;
    let (dark, bright, none) = (of(json!({"kind": "dark"})), of(json!({"kind": "bright"})), of(json!({"find": false})));
    let (plain, _) = shot(&fs, vec![], 2, |_| {});
    assert!(max_diff(&none, &plain) == 0.0, "nothing is looked for");
    let (mut all, mut right) = (0, 0);
    for (x, y, _, v) in specks(11, 60).into_iter().filter(|s| s.2 > 2.5) {
        let (i, j) = (x as usize, y as usize);
        let here = |p: &Pic| diff(p.at(i, j), clean[2].at(i, j));
        let was = here(&plain);
        if was < 0.2 {
            continue;
        }
        let (taken, left) = if v < 0.5 { (&dark, &bright) } else { (&bright, &dark) };
        // (of the other kind none is taken)
        assert!(here(left) > was * 0.8, "({x}, {y}) {v}: {} of {was}", here(left));
        all += 1;
        right += (here(taken) < was * 0.5) as i32
    }
    println!("{right} of {all}");
    assert!(right * 10 >= all * 9, "{right} of {all}");
    let m = of(json!({"show_mask": true}));
    let on = |p: (f32, f32, f32, f32)| m.at(p.0 as usize, p.1 as usize)[0];
    let seen = specks(11, 60).into_iter().filter(|s| s.2 > 2.0 && diff(plain.at(s.0 as usize, s.1 as usize), clean[2].at(s.0 as usize, s.1 as usize)) > 0.2).map(on).collect::<Vec<_>>();
    assert!(seen.iter().filter(|v| **v > 0.8).count() as f64 > 0.85 * seen.len() as f64, "{seen:?}");
}
/// A stamp is of its frame alone, where it lies on the picture of the clip, whatever the clip does; and no dust is found where none is looked for.
#[test]
fn stamps_mend_their_frame() {
    let clean: Vec<Pic> = (0..7).map(|t| footage(t as f32, 100 + t)).collect();
    let mark = [(300.0, 200.0, 14.0, 0.0)];
    let dirty: Vec<Pic> = clean.iter().map(|p| dirt(p, &mark)).collect();
    // (the mark is in frame 3 alone)
    let fs: Vec<FrameRef> = (0..7).map(|i| frame_idx(if i == 3 { &dirty[i] } else { &clean[i] }, i as i64)).collect();
    let stamps = json!({"find": false, "stamps": format!("[[3, {}, {}, {}]]", 300.0 / W as f32, 200.0 / H as f32, 17.0 / H as f32)});
    let around = |p: &Pic| p.crop(280, 180, 40, 40);
    let (got, _) = shot(&fs, vec![effect("dust", stamps.clone())], 3, |_| {});
    let d = psnr(&around(&got), &around(&clean[3]));
    println!("a stamp: {d:.1} dB");
    assert!(d > 32.0, "{d}");
    // another frame is left alone
    let (other, _) = shot(&fs, vec![effect("dust", stamps.clone())], 4, |_| {});
    assert!(max_diff(&other, &shot(&fs, vec![], 4, |_| {}).0) == 0.0);
    // cut (the clip begins later), slowed, zoomed and turned: the frame is the same one, and the place
    let place = |c: &mut Clip| {
        let s = schemas::clip_video();
        c.video.set_json(s, "zoom", &json!([1.5, 1.5]), None).unwrap();
        c.video.set_f(s, "rotation", 20.0).unwrap();
        c.src_in = FrameRate::new(24, 1).from_frame(2);
        c.speed = 0.5;
    };
    let (want, _) = shot(&clean.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect::<Vec<_>>(), vec![], 2, place);
    let (bad, _) = shot(&fs, vec![], 2, place);
    let (got, _) = shot(&fs, vec![effect("dust", stamps)], 2, place);
    println!("cut, slowed, zoomed, turned: {:.1} dB before, {:.1} after", psnr(&bad, &want), psnr(&got, &want));
    assert!(psnr(&got, &want) > psnr(&bad, &want) + 8.0, "{} {}", psnr(&bad, &want), psnr(&got, &want));
}
/// Dead pixels are put right from what is beside them, where they lie however the clip lies; nothing else changes.
#[test]
fn dead_pixels_are_put_right() {
    let clean = footage(0.0, 5);
    let dead = [(100usize, 80usize, 1.0f32), (101, 80, 1.0), (500, 300, 0.0), (800, 420, 1.0), (640, 100, 0.0), (300, 200, 0.0)];
    let mut bad = clean.clone();
    dead.iter().for_each(|(x, y, v)| bad.px[y * W + x] = [*v, *v, *v, 1.0]);
    // (a light of the picture itself right beside one of them)
    let lamp = |p: &mut Pic| (197..204).for_each(|y| (296..299).for_each(|x| p.px[y * W + x] = [1.0, 1.0, 1.0, 1.0]));
    lamp(&mut bad);
    let clean = { let mut c = clean; lamp(&mut c); c };
    let f = [frame_idx(&bad, 0)];
    let map = format!("[{}]", dead.iter().map(|d| format!("[{}, {}]", d.0, d.1)).collect::<Vec<_>>().join(", "));
    let (got, _) = shot(&f, vec![effect("dead_pixels", json!({"map": map}))], 0, |_| {});
    let (plain, _) = shot(&f, vec![], 0, |_| {});
    for (x, y, _) in dead {
        let e = diff(got.at(x, y), clean.at(x, y));
        assert!(e < 0.07, "({x}, {y}): {e}");
    }
    let changed = (0..W * H).filter(|i| diff(got.px[*i], plain.px[*i]) > 1e-3 && dead.iter().all(|d| ((i % W) as i64 - d.0 as i64).abs() > 2 || ((i / W) as i64 - d.1 as i64).abs() > 2)).count();
    assert_eq!(changed, 0);
    let place = |c: &mut Clip| c.video.set_json(schemas::clip_video(), "zoom", &json!([2.0, 2.0]), None).map(|_| ()).unwrap();
    let (want, _) = shot(&[frame_idx(&clean, 0)], vec![], 0, place);
    let (bad2, _) = shot(&f, vec![], 0, place);
    let (got2, _) = shot(&f, vec![effect("dead_pixels", json!({"map": map}))], 0, place);
    println!("zoomed: {:.1} dB before, {:.1} after", psnr(&bad2, &want), psnr(&got2, &want));
    assert!(psnr(&got2, &want) > psnr(&bad2, &want) + 6.0);
}
/// An outline that moves with the picture.
fn outline(kind: &str, v: Value, c: [f32; 2], r: f32, track: Vec<(i64, [f32; 2])>) -> Effect {
    let mut f = effect(kind, v);
    let pts: Vec<[f32; 2]> = (0..4).map(|i| [c[0] + if i == 0 || i == 3 { -r } else { r } * H as f32 / W as f32, c[1] + if i < 2 { -r } else { r }]).collect();
    f.masks = vec![Arc::new(pn_model::vector::VShape::new(901, pts.iter().map(|p| pn_model::vector::VPoint::corner(p[0], p[1])).collect::<Vec<_>>()))];
    let rate = FrameRate::new(24, 1);
    for (t, d) in track {
        f.mask_params.add_key(schemas::window(), "track_pos", Keyframe { v: [d[0], d[1], 0.0, 0.0], ..Keyframe::new(rate.from_frame(t), 0.0) }).unwrap()
    }
    f
}
/// What lies in the outline is the picture from elsewhere, without a seam; it goes along with the outline.
#[test]
fn a_patch_covers_with_what_is_elsewhere() {
    let flat = |spot: [f32; 2]| {
        Pic::from_fn(W, H, |x, y, i, j| {
            let g = 0.3 + 0.25 * x + 0.05 * fbm(x * 30.0, y * 30.0, 4, 3);
            let k = (18.0 - (i as f32 + 0.5 - spot[0]).hypot(j as f32 + 0.5 - spot[1]) + 0.5).clamp(0.0, 1.0);
            let c = mix3([g, g * 0.9, g * 0.8], [0.9, 0.1, 0.1], k);
            [c[0], c[1], c[2], 1.0]
        })
    };
    let without = flat([-100.0, -100.0]);
    let at = [400.0f32, 250.0];
    let f = [frame_idx(&flat(at), 0)];
    let c = [at[0] / W as f32, at[1] / H as f32];
    let from = [c[0] + 0.12, c[1] + 0.1];
    let of = |v: Value| shot(&f, vec![outline("patch", v, c, 28.0 / H as f32, vec![])], 0, |_| {});
    let (got, info) = of(json!({"from": from}));
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    let around = |p: &Pic| p.crop(at[0] as usize - 24, at[1] as usize - 24, 48, 48);
    let (d, n) = (psnr(&around(&got), &around(&without)), psnr(&around(&of(json!({"from": from, "match": 0})).0), &around(&without)));
    println!("a patch: {d:.1} dB; without matching {n:.1}");
    assert!(d > 30.0 && d > n + 4.0, "{d} {n}");
    // beyond its outline nothing changes
    let (plain, _) = shot(&f, vec![], 0, |_| {});
    assert!(max_diff(&got.crop(0, 0, 300, H), &plain.crop(0, 0, 300, H)) < 1e-4);
    // the outline goes 60 px to the right in ten frames, so does the spot
    let moved = [frame_idx(&flat([at[0] + 60.0, at[1]]), 0)];
    let e = outline("patch", json!({"from": from}), c, 28.0 / H as f32, vec![(0, [0.0, 0.0]), (10, [60.0 / W as f32, 0.0])]);
    let (got, _) = shot(&moved, vec![e], 10, |_| {});
    let a = |p: &Pic| p.crop(at[0] as usize + 60 - 24, at[1] as usize - 24, 48, 48);
    println!("moved: {:.1} dB", psnr(&a(&got), &a(&without)));
    assert!(psnr(&a(&got), &a(&without)) > 29.0);
    // and what is put there goes along, or is from the same place all the time
    let mark = |spot: [f32; 2]| {
        let mut p = flat(spot);
        // (the place it is taken from is green, and 60 px on blue)
        for (k, c) in [(0.0, [0.1, 0.8, 0.1, 1.0]), (60.0, [0.1, 0.1, 0.8, 1.0])] {
            let (x, y) = ((from[0] * W as f32 + k) as usize, (from[1] * H as f32) as usize);
            (y - 26..y + 26).for_each(|j| (x - 26..x + 26).for_each(|i| p.px[j * W + i] = c))
        }
        p
    };
    let scene = [frame_idx(&mark([at[0] + 60.0, at[1]]), 0)];
    let put = |follow: bool| {
        let e = outline("patch", json!({"from": from, "match": 0, "follow": follow}), c, 20.0 / H as f32, vec![(0, [0.0, 0.0]), (10, [60.0 / W as f32, 0.0])]);
        shot(&scene, vec![e], 10, |_| {}).0.at(at[0] as usize + 60, at[1] as usize)
    };
    let (along, fixed) = (put(true), put(false));
    assert!(along[2] > 0.6 && along[1] < 0.3 && fixed[1] > 0.6 && fixed[2] < 0.3, "{along:?} {fixed:?}");
    // without an outline it says so
    let (_, i) = shot(&f, vec![effect("patch", json!({}))], 0, |_| {});
    assert!(i.warnings.iter().any(|w| w.contains("no outline")), "{:?}", i.warnings);
}
/// Frames that are marked are made from the good ones beside them.
#[test]
fn a_bad_frame_is_replaced() {
    let clean: Vec<Pic> = (0..9).map(|t| footage(t as f32, 100 + t)).collect();
    let black = Pic::flat(W, H, [0.9, 0.0, 0.9, 1.0]);
    // 4 and 5 are ruined
    let fs: Vec<FrameRef> = (0..9).map(|i| frame_idx(if i == 4 || i == 5 { &black } else { &clean[i] }, i as i64)).collect();
    let rate = FrameRate::new(24, 1);
    let mended = |by: &str| {
        let mut f = effect("repair_frame", json!({"by": by}));
        let s = schemas::video_fx("repair_frame").unwrap();
        for (t, v) in [(0, 0.0), (4, 1.0), (6, 0.0)] {
            f.params.add_key(s, "active", Keyframe { interp: Interp::Hold, ..Keyframe::new(rate.from_frame(t), v) }).unwrap()
        }
        f
    };
    let of = |by: &str, at: i64| shot(&fs, vec![mended(by)], at, |_| {}).0;
    for at in [4usize, 5] {
        let d = psnr(&of("between", at as i64), &clean[at]);
        let b = psnr(&of("blend", at as i64), &clean[at]);
        println!("frame {at}: between {d:.1} dB, blend {b:.1}");
        assert!(d > 38.0 && d > b + 1.0, "{d} {b}");
    }
    assert!(psnr(&of("before", 4), &clean[3]) > 40.0 && psnr(&of("before", 5), &clean[3]) > 40.0);
    assert!(psnr(&of("after", 4), &clean[6]) > 40.0);
    // the others are left alone
    for at in [2, 3, 6, 7] {
        assert!(max_diff(&of("between", at), &shot(&fs, vec![], at, |_| {}).0) == 0.0, "{at}");
    }
}
/// A pan over a ground with a person in it that walks.
fn scene(t: f32, with: bool) -> Pic {
    let px = 1.0 / H as f32;
    Pic::from_fn(W, H, |x, y, _, _| {
        let mut c = ground(x - 0.02 * t, y);
        if with {
            let (u, v) = (x - 0.75 - 0.006 * t, y - 0.5);
            let d = (u.abs() - 0.07).max(v.abs() - 0.2);
            let m = 0.2 + 0.5 * fbm(u * 25.0 + 7.0, v * 25.0, 4, 61);
            c = mix3(c, [0.8 * m, 0.3 * m, 0.9 * m], (0.5 - d / px).clamp(0.0, 1.0));
        }
        [c[0], c[1], c[2], 1.0]
    })
}
/// fx-object-removal: PSNR at least 30 dB against the ground truth on a pan.
#[test]
fn what_is_removed_leaves_the_ground() {
    let fs: Vec<FrameRef> = (0..41).map(|i| frame_idx(&scene(i as f32, true), i as i64)).collect();
    let aspect = W as f32 / H as f32;
    let at = |t: f32| [(0.75 + 0.006 * t) / aspect, 0.5];
    let c = at(0.0);
    let track: Vec<(i64, [f32; 2])> = vec![(0, [0.0, 0.0]), (40, [at(40.0)[0] - c[0], 0.0])];
    let mut e = outline("remove", json!({}), c, 0.215, track);
    // (an upright one)
    let pts: Vec<[f32; 2]> = [(-0.085, -0.215), (0.085, -0.215), (0.085, 0.215), (-0.085, 0.215)].map(|(x, y): (f32, f32)| [c[0] + x / aspect, c[1] + y]).to_vec();
    e.masks = vec![Arc::new(pn_model::vector::VShape::new(901, pts.iter().map(|p| pn_model::vector::VPoint::corner(p[0], p[1])).collect::<Vec<_>>()))];
    for t in [8i64, 20, 32] {
        let (got, info) = shot(&fs, vec![e.clone()], t, |_| {});
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        let truth = scene(t as f32, false);
        let x = ((at(t as f32)[0] * W as f32) as usize).saturating_sub(50);
        let hole = |p: &Pic| p.crop(x, 160, 100, 220);
        let (a, b) = (psnr(&got, &truth), psnr(&hole(&got), &hole(&truth)));
        println!("frame {t}: {a:.1} dB, where it was {b:.1} (it was {:.1})", psnr(&hole(&shot(&fs, vec![], t, |_| {}).0), &hole(&truth)));
        if t == 8 {
            save_png("remove-was", &scene(8.0, true));
            save_png("remove-got", &got);
        }
        assert!(a >= 30.0 && b >= 30.0, "{a} {b}");
    }
    // nothing but from around it: something, not the thing
    let mut f = e.clone();
    f.params.set_json(schemas::video_fx("remove").unwrap(), "fill", &json!("around"), None).unwrap();
    let (got, _) = shot(&fs, vec![f], 20, |_| {});
    save_png("remove-around", &got);
    let x = (at(20.0)[0] * W as f32) as usize - 50;
    let d = psnr(&got.crop(x, 160, 100, 220), &scene(20.0, false).crop(x, 160, 100, 220));
    println!("from around alone: {d:.1} dB");
    assert!(d > 17.0);
    // and it goes on with what is there: bricks with a hole are bricks, not what is between their colours
    let wall = Pic::from_fn(W, H, |_, _, i, j| {
        let (x, y) = (i + if (j / 20) % 2 == 0 { 0 } else { 20 }, j);
        let joint = y % 20 < 4 || x % 40 < 4;
        let g = if joint { 0.7 } else { 0.3 };
        [g, g * 0.8, g * 0.6, 1.0]
    });
    let hole = Pic::from_fn(W, H, |_, _, i, j| if (460..520).contains(&i) && (250..310).contains(&j) { [0.0, 0.9, 0.0, 1.0] } else { wall.at(i as usize, j as usize) });
    let g = outline("remove", json!({"fill": "around"}), [490.0 / W as f32, 280.0 / H as f32], 34.0 / H as f32, vec![]);
    let (got, _) = shot(&[frame_idx(&hole, 0)], vec![g], 0, |_| {});
    save_png("remove-bricks", &got);
    let d = psnr(&got.crop(460, 250, 60, 60), &wall.crop(460, 250, 60, 60));
    println!("bricks: {d:.1} dB");
    assert!(d > 30.0, "{d}");
    // what other frames told is there by then, and what is made goes on from it without a step: in the middle of a wide thing that moves a little, on a soft light
    let soft = |t: f32, with: bool| Pic::from_fn(W, H, |x, y, _, _| {
        if with && (x - 0.9 - 0.012 * t).abs() < 0.11 && (y - 0.55).abs() < 0.25 {
            return [0.1, 0.8, 0.1, 1.0];
        }
        let g = 0.25 + 0.45 * (-3.0 * ((x - 0.7).powi(2) + (y - 0.3).powi(2))).exp();
        [g, g * 0.9, g * 0.8, 1.0]
    });
    let fs: Vec<FrameRef> = (0..25).map(|i| frame_idx(&soft(i as f32, true), i as i64)).collect();
    let c = [(0.9 + 0.012 * 12.0) / aspect, 0.55];
    let track: Vec<(i64, [f32; 2])> = vec![(0, [-0.012 * 12.0 / aspect, 0.0]), (24, [0.012 * 12.0 / aspect, 0.0])];
    let mut g = outline("remove", json!({"frames": 5, "looks": 3}), c, 0.2, track);
    let pts: Vec<[f32; 2]> = [(-0.125, -0.265), (0.125, -0.265), (0.125, 0.265), (-0.125, 0.265)].map(|(x, y): (f32, f32)| [c[0] + x / aspect, c[1] + y]).to_vec();
    g.masks = vec![Arc::new(pn_model::vector::VShape::new(901, pts.iter().map(|p| pn_model::vector::VPoint::corner(p[0], p[1])).collect::<Vec<_>>()))];
    let (got, _) = shot(&fs, vec![g], 12, |_| {});
    save_png("remove-soft", &got);
    let (x0, y0) = ((c[0] * W as f32) as usize - 80, (0.55 * H as f32) as usize - 150);
    let d = psnr(&got.crop(x0, y0, 160, 300), &soft(12.0, false).crop(x0, y0, 160, 300));
    let step = (0..159).flat_map(|i| (0..300).map(move |j| (i, j))).map(|(i, j)| (luma(got.at(x0 + i + 1, y0 + j)) - luma(got.at(x0 + i, y0 + j))).abs()).fold(0.0f32, f32::max);
    println!("a wide thing on a soft light: {d:.1} dB, steps of at most {step:.4}");
    assert!(d > 40.0 && step < 0.01, "{d} {step}");
    // without an outline it says so and does nothing
    let (g, i) = shot(&fs, vec![effect("remove", json!({}))], 20, |_| {});
    assert!(i.warnings.iter().any(|w| w.contains("no outline")) && max_diff(&g, &shot(&fs, vec![], 20, |_| {}).0) == 0.0);
}
/// A lamp goes from a wall that is out of focus: what is made there has no edge that is sharper than those of the wall. Of a wall that is in focus nothing is made soft.
#[test]
fn what_is_removed_from_a_blur_leaves_no_edge() {
    use pn_vision::heal::{self, Around, How, Spot};
    const W: usize = 720;
    const H: usize = 480;
    let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
    // discs of light, each of its own colour; `blur`: how wide their edges are
    let wall = |x: f32, y: f32, blur: f32| {
        let mut c = [0.12f32, 0.1, 0.16];
        for n in 0..60 {
            let f = n as f32;
            let d = (x - hash(f, 1.0) * W as f32).hypot(y - hash(f, 2.0) * H as f32) - 22.0 - 26.0 * hash(f, 3.0);
            let k = 1.0 / (1.0 + (d / blur * 4.0).exp());
            (0..3).for_each(|i| c[i] += (0.15 + 0.75 * hash(f, 4.0 + i as f32) - c[i]) * k)
        }
        c
    };
    let made = |blur: f32| {
        let of = |x: usize, y: usize, lamp: bool| {
            let grain = (hash(x as f32, y as f32) - 0.5) * 0.008;
            let c = if lamp && x.abs_diff(W / 2) < 46 && y.abs_diff(H / 2) < 40 { [0.95, 0.97, 0.9] } else { wall(x as f32, y as f32, blur) };
            c.map(|v| v + grain)
        };
        let pic = |lamp: bool| Pic { w: W, h: H, px: (0..W * H).map(|i| { let c = of(i % W, i / W, lamp); [c[0], c[1], c[2], 1.0] }).collect() };
        let with = pic(true);
        let rgb: Vec<u8> = with.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        let mut s = Spot { id: 1, how: How::Remove, points: vec![[0.46, 0.5], [0.54, 0.5]], radius: 0.14, soft: 0.3, amount: 1.0, ..Default::default() };
        let f = heal::of_stroke(&pn_vision::frames::Picture::from_rgb(W as u32, H as u32, &rgb), &s, &Around { not: &[], people: None, sky: None, thing: None, left: None, was: None }, 1).unwrap().0;
        let soft = f.soft().is_some();
        s.patches = Some(f);
        let mut su = Setup::new(W as u32, H as u32);
        su.p.color.defaults.mode = PipelineMode::Bypass;
        su.clip.fx = vec![effect("retouch", json!({"spots": serde_json::to_string(&vec![&s]).unwrap()}))];
        let (p, q) = su.build();
        let fr = frame(&with);
        let got = render_info(&Plan::build(&p, &q, Time::ZERO, &opts(W as u32, H as u32)), &move |_: &Need| Some(fr.clone())).0;
        // the most that a colour changes over three pixels, where the stroke was or so far around it
        let edge = |v: &Pic, far: usize| {
            let at = |x: usize, y: usize, k: usize| (0..9).map(|n| v.at(x + n % 3 - 1, y + n / 3 - 1)[k]).sum::<f32>() / 9.0;
            let mut most = 0f32;
            for y in 165 - far..315 + far {
                for x in 255 - far..465 + far {
                    most = (0..3).map(|k| (at(x + 3, y, k) - at(x, y, k)).abs().max((at(x, y + 3, k) - at(x, y, k)).abs())).fold(most, f32::max)
                }
            }
            most
        };
        save_png(&format!("remove-blur-{blur}"), &got);
        (soft, edge(&got, 12), edge(&pic(false), 150))
    };
    let (soft, got, wall) = made(40.0);
    println!("a blur: steps of at most {got:.3}, in the wall {wall:.3}");
    assert!(got < wall * 1.15, "{got} where the wall has {wall}");
    assert!(soft && !made(2.0).0)
}
