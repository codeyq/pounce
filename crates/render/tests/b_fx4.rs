//! Light rays (fx-light-rays), emboss and prism beside the reflections and edges that were there (fx-stylize-basic), artistic looks (fx-artistic), echoes and
//! other moments (fx-echo), warps (fx-warp), recovered detail (fx-sharpen-ml as far as it goes without a model, fx-motion-deblur).
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};

const W: u32 = 640;
const H: u32 = 360;
/// Output px per px@1080.
const K: f64 = H as f64 / 1080.0;
/// Stored pictures.
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");

fn shown(f: &FrameRef, (w, h): (u32, u32), fx: Vec<Effect>, t: f64, o: RenderOpts) -> Pic {
    let mut s = Setup::new(w, h);
    s.clip.fx = fx;
    let (p, q) = s.build();
    let f = f.clone();
    let (pic, i) = render_info(&Plan::build(&p, &q, q.rate.snap_down(Time::from_secs(t)), &o), &move |_: &Need| Some(f.clone()));
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    pic
}
fn run(f: &FrameRef, id: &str, v: Value) -> Pic {
    shown(f, (W, H), vec![effect(id, v)], 0.0, RenderOpts { transparent: true, ..opts(W, H) })
}
fn plain(f: &FrameRef) -> Pic {
    shown(f, (W, H), vec![], 0.0, RenderOpts { transparent: true, ..opts(W, H) })
}
fn paint(f: impl Fn(f64, f64) -> [f32; 4] + Sync) -> FrameRef {
    frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| f(i as f64 + 0.5, j as f64 + 0.5)))
}
fn grey(v: f64) -> [f32; 4] {
    [v as f32, v as f32, v as f32, 1.0]
}
fn lin(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
fn code(l: f64) -> f64 {
    l.max(0.0).powf(1.0 / 2.4)
}
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn light_of(p: &Pic) -> f64 {
    p.px.iter().map(|c| lin(c[1])).sum()
}

// ------------------------------------------------------------------ fx-light-rays
fn lamp(at: [f64; 2]) -> FrameRef {
    paint(move |x, y| grey(if (x - at[0]).hypot(y - at[1]) < 6.0 { 1.0 } else { 0.0 }))
}
/// Rays of a point go away from it, rays of a direction that way and nowhere else, as long as they are told, weaker the further.
#[test]
fn rays_go_where_they_are_sent() {
    for (deg, way) in [(0.0f64, [1.0f64, 0.0f64]), (90.0, [0.0, 1.0]), (180.0, [-1.0, 0.0]), (30.0, [0.866_025, 0.5])] {
        let at = [320.0, 180.0];
        let f = lamp(at);
        let of = |length: f64, decay: f64| run(&f, "light_rays", json!({"from": "direction", "angle": deg, "length": length, "decay": decay, "intensity": 400, "threshold": 0.5}));
        let p = of(40.0, 20.0);
        let along = |p: &Pic, d: f64, side: f64| lin(p.at((at[0] + way[0] * d - way[1] * side) as usize, (at[1] + way[1] * d + way[0] * side) as usize)[1]);
        let near = along(&p, 30.0, 0.0);
        assert!(near > 1e-3, "{deg}: {near}");
        // against the way and beside it there is nothing
        assert!(along(&p, -30.0, 0.0) < 1e-4 && along(&p, 30.0, 25.0) < 1e-4 && along(&p, 30.0, -25.0) < 1e-4, "{deg}");
        // weaker the further, gone behind its length (144 px here)
        let l: Vec<f64> = [30.0, 60.0, 90.0, 120.0].iter().map(|d| along(&p, *d, 0.0)).collect();
        assert!(l.windows(2).all(|w| w[1] < w[0]) && along(&p, 165.0, 0.0) < 1e-4, "{deg}: {l:?}");
        // exp(-decay way): between 60 and 120 px of 144 that is so much
        let want = (-(0.6f64 + 0.2 * 5.0) * 60.0 / 144.0).exp();
        assert!((l[3] / l[1] / want - 1.0).abs() < 0.12, "{deg}: {} instead of {want}", l[3] / l[1]);
        // a longer way, a steeper decay
        assert!(along(&of(45.0, 100.0), 120.0, 0.0) / along(&of(45.0, 100.0), 30.0, 0.0) < 0.5 * l[3] / l[0], "{deg}");
    }
    // of a point: along the line through it, on the far side
    let f = lamp([420.0, 180.0]);
    let p = run(&f, "light_rays", json!({"center": [0.5, 0.5], "length": 60, "intensity": 400, "threshold": 0.5}));
    assert!(lin(p.at(460, 180)[1]) > 1e-3 && lin(p.at(380, 180)[1]) < 1e-4 && lin(p.at(460, 220)[1]) < 1e-4);
}
/// The light comes from what is bright, from what is there whatever it shows, or from what lies in the outlines.
#[test]
fn rays_come_from_what_they_are_told() {
    use pn_model::vector::{VShape, ellipse};
    // a dim grey disc on nothing, and a bright one
    let f = paint(|x, y| if (x - 160.0).hypot(y - 180.0) < 30.0 { grey(0.2) } else if (x - 480.0).hypot(y - 180.0) < 30.0 { grey(0.95) } else { [0.0; 4] });
    let v = |source: &str| json!({"from": "direction", "angle": 90, "length": 30, "intensity": 200, "threshold": 0.6, "source": source});
    let at = |p: &Pic, x: usize| lin(p.at(x, 230)[1]);
    let p = run(&f, "light_rays", v("highlights"));
    assert!(at(&p, 160) < 1e-5 && at(&p, 480) > 1e-3, "{} {}", at(&p, 160), at(&p, 480));
    let p = run(&f, "light_rays", v("coverage"));
    assert!((at(&p, 160) / at(&p, 480) - 1.0).abs() < 0.02 && at(&p, 160) > 1e-3, "{} {}", at(&p, 160), at(&p, 480));
    let mut e = effect("light_rays", v("outlines"));
    e.masks = vec![std::sync::Arc::new(VShape::new(1, ellipse([0.25, 0.5], [0.06, 0.1])))];
    let o = RenderOpts { transparent: true, ..opts(W, H) };
    let p = shown(&f, (W, H), vec![e], 0.0, o);
    // (it shines beyond the outlines, and only what is in them shines)
    assert!(at(&p, 160) > 1e-5 && at(&p, 480) < 1e-6, "{} {}", at(&p, 160), at(&p, 480));
}
/// Strength 0 changes nothing; added, screened and soft light are what they are in light; a tint is that of the light.
#[test]
fn rays_are_laid_over_as_they_are_told() {
    let f = paint(|x, y| grey(if (x - 320.0).hypot(y - 100.0) < 20.0 { 1.0 } else { 0.4 }));
    let bare = plain(&f);
    let v = |blend: &str, k: f64| json!({"blend": blend, "from": "direction", "angle": 90, "length": 60, "intensity": k, "threshold": 0.7, "source": "highlights"});
    assert!(max_diff(&run(&f, "light_rays", v("add", 0.0)), &bare) == 0.0);
    let (add, screen) = (run(&f, "light_rays", v("add", 120.0)), run(&f, "light_rays", v("screen", 120.0)));
    let mut n = 0;
    for y in 125..250 {
        let (b, a, s) = (lin(bare.at(320, y)[1]), lin(add.at(320, y)[1]), lin(screen.at(320, y)[1]));
        let h = a - b;
        n += (h > 0.01) as u32;
        assert!((s - (b + h * (1.0 - b))).abs() < 2e-3, "screen at {y}: {s}, light {h} over {b}");
    }
    assert!(n > 40, "{n}");
    let soft = run(&f, "light_rays", v("soft_light", 120.0));
    assert!(max_diff(&soft, &bare) > 0.01 && lin(soft.at(320, 150)[1]) < lin(add.at(320, 150)[1]));
    // shimmer: none is the same picture, some trembles in time, always the same way
    let at = |shimmer: f64, seed: i32, t: f64| shown(&f, (W, H), vec![effect("light_rays", json!({"length": 60, "threshold": 0.7, "intensity": 200, "shimmer": shimmer, "seed": seed, "center": [0.5, 0.1]}))], t, opts(W, H));
    assert!(max_diff(&at(0.0, 1, 0.0), &at(0.0, 2, 1.0)) == 0.0);
    let (a, b) = (at(80.0, 1, 0.5), at(80.0, 1, 0.5));
    assert!(a.px == b.px && max_diff(&a, &at(80.0, 1, 1.0)) > 0.01 && max_diff(&a, &at(80.0, 2, 0.5)) > 0.01);
}

// ------------------------------------------------------------------ fx-stylize-basic
/// A step of brightness towards the light, at the strength and size that is asked for, around grey or over the picture.
#[test]
fn emboss_is_the_slope_towards_the_light() {
    let f = paint(|x, y| { let a = 0.45 + 0.2 * (x * 0.031).sin() + 0.15 * (y * 0.047).cos(); [a as f32, (a * 0.8) as f32, (a * 0.6) as f32, 1.0] });
    let bare = plain(&f);
    let y_of = |c: V4| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
    for (deg, size, strength, mode) in [(0.0f64, 12.0, 100.0, "grey"), (-45.0, 24.0, 300.0, "grey"), (90.0, 18.0, 150.0, "color"), (200.0, 6.0, 400.0, "grey")] {
        let p = run(&f, "emboss", json!({"angle": deg, "size": size, "strength": strength, "mode": mode}));
        let d = [deg.to_radians().cos() * size * K * 0.5, deg.to_radians().sin() * size * K * 0.5];
        let at = |x: f64, y: f64| {
            let (i, j) = ((x - 0.5).floor(), (y - 0.5).floor());
            let (u, v) = (x - 0.5 - i, y - 0.5 - j);
            let g = |a: usize, b: usize| y_of(bare.at(i as usize + a, j as usize + b));
            (g(0, 0) * (1.0 - u) + g(1, 0) * u) * (1.0 - v) + (g(0, 1) * (1.0 - u) + g(1, 1) * u) * v
        };
        for (x, y) in [(60, 50), (200, 111), (333, 222), (512, 301), (90, 290)] {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let v = (at(px - d[0], py - d[1]) - at(px + d[0], py + d[1])) * strength / 100.0;
            for k in 0..3 {
                let want = if mode == "grey" { code(0.18) + v } else { bare.at(x, y)[k] as f64 + v }.clamp(0.0, 1.0);
                assert!((p.at(x, y)[k] as f64 - want).abs() < 4e-3, "{deg} {size} {mode} at {x},{y}: {:?} instead of {want}", p.at(x, y));
            }
        }
    }
}
/// The picture again for every face, as far away as is told and evenly around, with its colours apart; a share of it stays in the middle.
#[test]
fn a_prism_shows_the_picture_once_for_every_face() {
    let f = paint(|x, y| grey(if (x - 320.0).abs() < 14.0 && (y - 180.0).abs() < 14.0 { 1.0 } else { 0.0 }));
    let own = light_of(&plain(&f));
    for (faces, distance, deg, spread, share) in [(3, 240.0, 20.0f64, 0.0, 40.0), (5, 300.0, 0.0, 40.0, 0.0), (2, 180.0, 90.0, 80.0, 60.0)] {
        let p = run(&f, "prism", json!({"faces": faces, "distance": distance, "angle": deg, "spread": spread, "center_share": share}));
        let sum = |c: usize, at: [f64; 2]| {
            let mut s = 0.0;
            for y in 0..H as usize {
                for x in 0..W as usize {
                    if (x as f64 + 0.5 - at[0]).abs() < 17.0 && (y as f64 + 0.5 - at[1]).abs() < 17.0 {
                        s += lin(p.at(x, y)[c])
                    }
                }
            }
            s
        };
        for k in 0..faces {
            let th = deg.to_radians() + TAU * k as f64 / faces as f64;
            for c in 0..3 {
                let r = distance * K * (1.0 + spread / 100.0 * 0.25 * (c as f64 - 1.0));
                let got = sum(c, [320.0 + th.cos() * r, 180.0 + th.sin() * r]);
                let want = own * (1.0 - share / 100.0) / faces as f64;
                assert!((got / want - 1.0).abs() < 0.05, "{faces} faces, face {k}, channel {c}: {got} instead of {want}");
            }
        }
        assert!((sum(1, [320.0, 180.0]) - own * share / 100.0).abs() < 0.03 * own, "{faces}");
        assert!((light_of(&p) / own - 1.0).abs() < 0.05);
    }
}
/// The four reflections and the four of them at once, the rosette and the edges: where a pixel comes from, and how steep it is there.
#[test]
fn mirrors_and_edges_equal_their_maths() {
    let pos = |p: &Pic, x: usize, y: usize| [p.at(x, y)[0] as f64 * W as f64, p.at(x, y)[1] as f64 * H as f64];
    let f = paint(|x, y| [(x / W as f64) as f32, (y / H as f64) as f32, 0.3, 1.0]);
    let (c, a) = ([0.45 * W as f64, 0.55 * H as f64], 0.0f64);
    for (n, mode) in ["left_to_right", "right_to_left", "top_to_bottom", "bottom_to_top", "quad"].iter().enumerate() {
        let p = run(&f, "mirror", json!({"mode": mode, "center": [0.45, 0.55], "angle": a}));
        for (x, y) in [(120, 90), (500, 80), (90, 300), (520, 310), (300, 200), (260, 150)] {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let (mut qx, mut qy) = (px, py);
            if (n == 0 || n == 4) && px > c[0] { qx = 2.0 * c[0] - px }
            if n == 1 && px < c[0] { qx = 2.0 * c[0] - px }
            if (n == 2 || n == 4) && py > c[1] { qy = 2.0 * c[1] - py }
            if n == 3 && py < c[1] { qy = 2.0 * c[1] - py }
            if qx < 1.0 || qy < 1.0 || qx > W as f64 - 1.0 || qy > H as f64 - 1.0 { continue }
            let q = pos(&p, x, y);
            assert!((q[0] - qx).abs() < 0.6 && (q[1] - qy).abs() < 0.6, "{mode} at {x},{y}: {q:?} instead of {qx},{qy}");
        }
    }
    for (segments, deg, spin, zoom) in [(6, 10.0f64, 0.0f64, 1.0), (5, 0.0, 33.0, 1.4)] {
        let p = run(&f, "kaleidoscope", json!({"segments": segments, "angle": deg, "spin": spin, "zoom": zoom}));
        let seg = TAU / segments as f64;
        let mut seen = 0;
        for (x, y) in [(360, 190), (300, 150), (340, 230), (270, 180), (410, 140)] {
            let (dx, dy) = (x as f64 + 0.5 - 320.0, y as f64 + 0.5 - 180.0);
            let mut th = (dy.atan2(dx) - deg.to_radians()).rem_euclid(seg) - seg * 0.5;
            // (folds are soft over a pixel)
            if th.abs() * dx.hypot(dy) < 2.0 || (th.abs() - seg * 0.5).abs() * dx.hypot(dy) < 2.0 { continue }
            th = th.abs() + spin.to_radians();
            let r = dx.hypot(dy) / zoom;
            let (qx, qy) = (320.0 + r * th.cos(), 180.0 + r * th.sin());
            let q = pos(&p, x, y);
            seen += 1;
            assert!((q[0] - qx).abs() < 0.8 && (q[1] - qy).abs() < 0.8, "{segments} at {x},{y}: {q:?} instead of {qx},{qy}");
        }
        assert!(seen >= 3);
    }
    // a ramp across: its slope is the same everywhere, and a line of `thickness` makes a step of 1 to 1
    let ramp = |per: f64| paint(move |x, _| grey(0.5 + (x - 320.0) * per));
    for (per, thick, threshold) in [(0.006f64, 20.0f64, 0.0), (0.004, 12.0, 1.0), (0.008, 6.0, 0.5)] {
        let p = run(&ramp(per), "edge_detect", json!({"thickness": thick, "threshold": threshold, "style": "edges"}));
        let s = (thick * K * 0.6).max(0.36f64.sqrt());
        let m = per * s * TAU.sqrt();
        let want = ss(threshold / 100.0, threshold / 100.0 + 0.16, m);
        // (the line's white over black, both swatches)
        assert!((p.at(320, 180)[1] as f64 - want).abs() < 4e-3, "{per} {thick}: {} instead of {want}", p.at(320, 180)[1]);
    }
}

// ------------------------------------------------------------------ fx-artistic
const ART: [(&str, &str); 8] = [("pencil", "{}"), ("watercolor", "{}"), ("abstraction", "{}"), ("halftone", "{}"), ("halftone", "{\"mode\": \"cmyk\"}"), ("halftone", "{\"mode\": \"rgb\"}"), ("dither", "{\"size\": 9}"), ("dither", "{\"levels\": 4, \"pattern\": \"noise\", \"mono\": true, \"size\": 9}")];
/// What noise of a code value does to a painted picture from frame to frame is no more than twice what it does to the picture itself; patterns lie still.
#[test]
fn painted_pictures_do_not_flicker() {
    let clean = scene(Scene::Portrait, W as usize, H as usize);
    let noisy = |s: u32| frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| { let c = clean.at(i as usize, j as usize); let n = gauss(i, j, s) * (2.0 / 255.0); [c[0] + n, c[1] + n, c[2] + n, 1.0].map(|v| v.clamp(0.0, 1.0)) }));
    let (a, b) = (noisy(3), noisy(4));
    // the change of light over places that the eye sees together (4 px)
    let change = |x: &Pic, y: &Pic| {
        let l = |p: &Pic| Pic { w: p.w, h: p.h, px: p.px.iter().map(|c| [lin(c[0]) as f32, lin(c[1]) as f32, lin(c[2]) as f32, 1.0]).collect() }.box_down(4);
        let (x, y) = (l(x), l(y));
        x.px.iter().zip(&y.px).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs() as f64).sum::<f64>()).sum::<f64>() / x.px.len() as f64
    };
    let own = change(&plain(&a), &plain(&b));
    let mut bad = vec![];
    for (kind, v) in ART {
        let v: Value = serde_json::from_str(v).unwrap();
        let c = change(&run(&a, kind, v.clone()), &run(&b, kind, v.clone()));
        println!("FLICKER {kind} {v}: {:.2} of the picture's own", c / own);
        if c > 2.0 * own {
            bad.push(format!("{kind} {v}: {:.2}", c / own))
        }
        // and nothing moves when nothing moves
        let f = frame_rgba(&clean);
        let at = |t: f64| shown(&f, (W, H), vec![effect(kind, v.clone())], t, opts(W, H));
        assert!(max_diff(&at(0.0), &at(1.0)) == 0.0, "{kind}");
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// Dots cover what the tone is, in light: from afar it is the picture. Every mode, every tone.
#[test]
fn dots_are_the_tone_from_afar() {
    for v in [0.1f64, 0.3, 0.5, 0.75, 0.95] {
        let f = paint(move |_, _| grey(v));
        let want = lin(v as f32);
        for (kind, p) in [("halftone", json!({"size": 18})), ("halftone", json!({"size": 30, "angle": 20, "softness": 60})), ("halftone", json!({"mode": "rgb", "size": 18})), ("halftone", json!({"mode": "cmyk", "size": 18})), ("dither", json!({"size": 6})), ("dither", json!({"size": 9, "pattern": "noise"})), ("dither", json!({"levels": 5}))] {
            let got = run(&f, kind, p.clone());
            let mean = got.px.iter().map(|c| lin(c[1])).sum::<f64>() / got.px.len() as f64;
            assert!((mean - want).abs() < 0.022, "{kind} {p} of {v}: {mean} instead of {want}");
        }
    }
    // colours too
    let f = paint(|_, _| [0.8, 0.5, 0.25, 1.0]);
    for p in [json!({"mode": "rgb", "size": 18}), json!({"mode": "cmyk", "size": 18})] {
        let got = run(&f, "halftone", p.clone());
        for (k, v) in [0.8f32, 0.5, 0.25].into_iter().enumerate() {
            let mean = got.px.iter().map(|c| lin(c[k])).sum::<f64>() / got.px.len() as f64;
            assert!((mean - lin(v)).abs() < 0.025, "{p} {k}: {mean} instead of {}", lin(v));
        }
    }
    // a dot is as far from the next as is told: bright places of a row at 45 degrees
    let f = paint(|_, _| grey(0.8));
    let p = run(&f, "halftone", json!({"size": 60, "angle": 0, "softness": 0}));
    let row: Vec<f64> = (0..W as usize).map(|x| lin(p.at(x, 0)[1])).collect();
    let dark: Vec<usize> = (1..W as usize - 1).filter(|x| row[*x] < 0.1 && row[*x - 1] >= 0.1).collect();
    assert!(dark.len() >= 30 && dark.windows(2).all(|w| (w[1] as f64 - w[0] as f64 - 60.0 * K).abs() <= 1.0), "{dark:?}");
    // as many tones as there are, and no other
    let p = run(&f, "dither", json!({"levels": 3, "size": 12}));
    let mut tones: Vec<i32> = p.px.iter().map(|c| (c[1] * 200.0).round() as i32).collect();
    tones.sort();
    tones.dedup();
    assert_eq!(tones, [100, 200]);
}
/// What they are called after: lines where there are edges and tone where it is dark (pencil), even places that keep their edges (watercolor, abstraction).
#[test]
fn looks_are_what_they_are_called() {
    let f = paint(|x, _| grey(if x < 320.0 { 0.15 } else { 0.9 }));
    let p = run(&f, "pencil", json!({"shade": 100, "lines": 100}));
    let mean = |p: &Pic, a: usize, b: usize| (a..b).flat_map(|x| (40..320).map(move |y| (x, y))).map(|(x, y)| p.at(x, y)[1] as f64).sum::<f64>() / ((b - a) * 280) as f64;
    println!("PENCIL dark {:.3} light {:.3} edge {:.3}", mean(&p, 60, 260), mean(&p, 380, 600), mean(&p, 319, 321));
    assert!(mean(&p, 60, 260) < mean(&p, 380, 600) - 0.2 && mean(&p, 380, 600) > 0.85 && mean(&p, 319, 321) < 0.55);
    // hatching is as far apart as is told
    let g = paint(|_, _| grey(0.45));
    let p = run(&g, "pencil", json!({"spacing": 60, "angle": 0, "lines": 0, "shade": 100}));
    let column: Vec<f64> = (0..H as usize).map(|y| (100..540).map(|x| p.at(x, y)[1] as f64).sum::<f64>()).collect();
    let m = column.iter().sum::<f64>() / column.len() as f64;
    let ups = (1..column.len()).filter(|y| column[*y] < m && column[*y - 1] >= m).count();
    assert!((ups as f64 - H as f64 / (60.0 * K)).abs() <= 2.0, "{ups}");
    let noise = |k: f64| paint(move |x, y| grey(if x < 320.0 { 0.3 } else { 0.7 } + k * gauss(x as i32, y as i32, 5) as f64 * 0.06));
    for kind in ["watercolor", "abstraction"] {
        let v = json!({"radius": 24, "wet": 0, "paper": 0, "edges": 0, "lines": 0, "levels": 32, "softness": 100});
        let s = schemas::video_fx(kind).unwrap();
        let v: serde_json::Map<String, Value> = v.as_object().unwrap().iter().filter(|(k, _)| s.def(k).is_some()).map(|(k, v)| (k.clone(), v.clone())).collect();
        let (p, b) = (run(&noise(1.0), kind, Value::Object(v)), plain(&noise(1.0)));
        let sd = |p: &Pic| { let l: Vec<f64> = (100..250).flat_map(|x| (60..300).map(move |y| (x, y))).map(|(x, y)| p.at(x, y)[1] as f64).collect(); let m = l.iter().sum::<f64>() / l.len() as f64; (l.iter().map(|v| (v - m).powi(2)).sum::<f64>() / l.len() as f64).sqrt() };
        // noise goes, the edge stays where it is and as steep as a few pixels
        let row = |x: usize| (60..300).map(|y| p.at(x, y)[1] as f64).sum::<f64>() / 240.0;
        println!("{kind}: noise {:.4} of {:.4}, edge {:.3} {:.3}", sd(&p), sd(&b), row(317), row(322));
        assert!(sd(&p) < 0.4 * sd(&b) && row(322) - row(317) > 0.3, "{kind}: {} {}", row(317), row(322));
    }
    // as many tones as it has
    let f = paint(|x, _| grey(x / W as f64));
    let p = run(&f, "abstraction", json!({"levels": 4, "softness": 0, "lines": 0, "radius": 1}));
    let flat = (0..W as usize).filter(|x| [0.0, 0.25, 0.5, 0.75, 1.0].iter().any(|l: &f64| (p.at(*x, 180)[1] as f64 - l).abs() < 0.02)).count();
    assert!(flat > W as usize * 8 / 10, "{flat}");
    // each the nearest one
    for v in [0.05f64, 0.2, 0.3, 0.45, 0.55, 0.7, 0.8, 0.95] {
        let got = p.at((v * W as f64) as usize, 180)[1] as f64;
        assert!((got - (v * 4.0).round() / 4.0).abs() < 0.02, "{v}: {got}");
    }
}

// ------------------------------------------------------------------ fx-echo
/// Frame number i is grey of this code.
fn id_code(i: i64) -> f64 {
    0.1 + 0.8 * ((i * 37).rem_euclid(48)) as f64 / 48.0
}
fn moments(kind: &str, v: Value, at: i64) -> Pic {
    let (w, h) = (96u32, 54u32);
    let mut s = Setup::new(w, h);
    s.clip.fx = vec![effect(kind, v)];
    let (p, q) = s.build();
    let rate = q.rate;
    let plan = Plan::build(&p, &q, rate.from_frame(at), &opts(w, h));
    let frames = move |n: &Need| {
        let i = rate.to_frame_round(n.about());
        Some(frame_rgba_at(&Pic::flat(w as usize, h as usize, grey(id_code(i))), i, rate.from_frame(i)))
    };
    let (pic, i) = render_info(&plan, &frames);
    assert!(i.warnings.is_empty() && i.complete, "{:?}", i.warnings);
    pic
}
fn mid(p: &Pic) -> f64 {
    lin(p.at(p.w / 2, p.h / 2)[1])
}
/// The frame that stands at a moment without any effect.
fn base(at: i64) -> i64 {
    let l = mid(&moments("stop_motion", json!({"hold": 1}), at));
    (0..48).find(|i| (lin(id_code(*i) as f32) - l).abs() < 1.5e-3).unwrap_or_else(|| panic!("{l}"))
}
/// A frame-id clip: what is shown is the sum of its frames by their weights, the lightest or the darkest of them.
#[test]
fn echoes_are_the_weighted_sum_of_frames() {
    let at = 24;
    let here = base(at);
    let l = |k: i64| lin(id_code(here + k) as f32);
    for (n, step, decay, ahead) in [(4i64, 2i64, 70.0f64, false), (6, 1, 100.0, false), (3, 3, 50.0, true), (1, 5, 90.0, false), (16, 1, 85.0, false)] {
        let v = |mode: &str| json!({"mode": mode, "frames": n, "spacing": step, "decay": decay, "ahead": ahead});
        let d = if ahead { 1 } else { -1 };
        let w = |k: i64| (decay / 100.0).powi(k as i32);
        let sum: f64 = (0..=n).map(|k| w(k) * l(k * step * d)).sum::<f64>() / (0..=n).map(w).sum::<f64>();
        let got = mid(&moments("echo", v("average"), at));
        assert!((got - sum).abs() < 2e-3, "average {n} {step} {decay}: {got} instead of {sum}");
        let most = (0..=n).map(|k| w(k) * l(k * step * d)).fold(0.0, f64::max);
        let got = mid(&moments("echo", v("lighten"), at));
        assert!((got - most).abs() < 2e-3, "lighten {n} {step} {decay}: {got} instead of {most}");
        let least = (1..=n).fold(l(0), |a, k| a.min(a + (l(k * step * d) - a) * w(k)));
        let got = mid(&moments("echo", v("darken"), at));
        assert!((got - least).abs() < 2e-3, "darken {n} {step} {decay}: {got} instead of {least}");
    }
    assert!((mid(&moments("echo", json!({"decay": 0}), at)) - l(0)).abs() < 1e-3);
    // smear: the mean of frames in a row
    for (n, centered) in [(5i64, false), (8, false), (5, true), (1, false)] {
        let first = if centered { (n - 1) / 2 } else { 0 };
        let want = (0..n).map(|k| l(first - k)).sum::<f64>() / n as f64;
        let got = mid(&moments("smear", json!({"frames": n, "centered": centered}), at));
        assert!((got - want).abs() < 2e-3, "smear {n} {centered}: {got} instead of {want}");
    }
}
/// A picture stands for as many frames as it is held; the others are dark when it is a strobe.
#[test]
fn a_stop_motion_holds_its_frames() {
    let here = base(24) - 24;
    for (hold, offset) in [(4i64, 0i64), (6, 2), (1, 0)] {
        for at in [12i64, 13, 18, 23, 24, 25, 31] {
            let k = (at - offset).rem_euclid(hold);
            let want = lin(id_code(here + at - k) as f32);
            let got = mid(&moments("stop_motion", json!({"hold": hold, "offset": offset}), at));
            assert!((got - want).abs() < 2e-3, "held {hold} from {offset} at {at}: {got} instead of {want}");
            let dark = mid(&moments("stop_motion", json!({"hold": hold, "offset": offset, "dark": 75}), at));
            let want = if k == 0 { want } else { want * 0.25 };
            assert!((dark - want).abs() < 2e-3, "strobe {hold} at {at}: {dark} instead of {want}");
        }
    }
}
/// Every place shows the frame that its map says.
#[test]
fn places_are_displaced_in_time_by_their_map() {
    let at = 30;
    let here = base(at);
    let l = |k: i64| lin(id_code(here - k) as f32);
    let n = 7i64;
    for (map, invert, smooth) in [("rows", false, false), ("columns", true, false), ("radial", false, true), ("rows", false, true), ("columns", false, false)] {
        let p = moments("time_displace", json!({"map": map, "frames": n, "invert": invert, "smooth": smooth}), at);
        for (x, y) in [(3, 3), (48, 20), (90, 50), (20, 40), (70, 9)] {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let m = match map {
                "rows" => py / 54.0,
                "columns" => px / 96.0,
                _ => (px - 48.0).hypot(py - 27.0) / (48.0f64.hypot(27.0)),
            };
            let m = if invert { 1.0 - m } else { m } * (n - 1) as f64;
            // (half way between two either is right)
            if !smooth && (m.fract() - 0.5).abs() < 0.02 { continue }
            let want = if smooth { l(m.floor() as i64) * (1.0 - m.fract()) + l(m.floor() as i64 + 1) * m.fract() } else { l(m.round() as i64) };
            let got = lin(p.at(x, y)[1]);
            assert!((got - want).abs() < 3e-3, "{map} {invert} {smooth} at {x},{y}: {got} instead of {want}");
        }
    }
    // by the brightness of the picture itself: frame and tone are one here
    let b = id_code(here);
    let p = moments("time_displace", json!({"map": "brightness", "frames": n, "smooth": false}), at);
    assert!((mid(&p) - l((b * (n - 1) as f64).round() as i64)).abs() < 3e-3);
}
/// One moment after the other is drawn and forgotten, and nothing is drawn where there is nothing to do.
#[test]
fn moments_cost_what_they_are() {
    let passes = |kind: &str, v: Value| {
        let mut s = Setup::new(96, 54);
        s.clip.fx = vec![effect(kind, v)];
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, Time::SECOND, &opts(96, 54));
        plan.needs.len()
    };
    assert_eq!(passes("echo", json!({"decay": 0})), 1);
    assert_eq!(passes("echo", json!({"frames": 5})), 6);
    assert_eq!(passes("echo", json!({"frames": 5, "mix": 0})), 1);
    assert_eq!(passes("smear", json!({"frames": 9})), 9);
    assert_eq!(passes("stop_motion", json!({"hold": 1})), 1);
    assert_eq!(passes("time_displace", json!({"frames": 1})), 1);
    // a still picture is the same frame whatever the moment
    assert!(passes("stop_motion", json!({"hold": 5})) <= 2);
}

// ------------------------------------------------------------------ fx-warp
/// The picture says where it is: what is read at a pixel tells the place it was read from.
fn places() -> FrameRef {
    paint(|x, y| [(x / W as f64) as f32, (y / H as f64) as f32, 0.5, 1.0])
}
fn read(p: &Pic, x: usize, y: usize) -> [f64; 2] {
    [p.at(x, y)[0] as f64 * W as f64, p.at(x, y)[1] as f64 * H as f64]
}
const PROBES: [(usize, usize); 10] = [(100, 80), (250, 120), (330, 170), (310, 200), (400, 250), (480, 90), (200, 300), (350, 60), (520, 280), (290, 185)];
/// Every warp of the set: where a pixel comes from is what its formula says.
#[test]
fn warps_equal_their_maths() {
    let f = places();
    let (c, h) = ([0.48 * W as f64, 0.52 * H as f64], H as f64);
    let rot = |d: [f64; 2], a: f64| [d[0] * a.cos() - d[1] * a.sin(), d[0] * a.sin() + d[1] * a.cos()];
    for (kind, amount, deg, radius, frequency) in [
        ("ripple", 50.0, 40.0f64, 0.8, 5.0), ("wave", 60.0, 25.0, 0.5, 3.0), ("pinch", 70.0, 0.0, 0.6, 6.0), ("pinch", -60.0, 0.0, 0.6, 6.0), ("twirl", 30.0, 15.0, 0.7, 6.0),
        ("fisheye", 80.0, 0.0, 0.5, 6.0), ("fisheye", -70.0, 0.0, 0.5, 6.0), ("dent", 80.0, 60.0, 0.6, 6.0), ("dent", -50.0, 0.0, 0.6, 6.0), ("vortex", 40.0, 20.0, 0.7, 6.0), ("vortex", -30.0, 0.0, 0.7, 6.0), ("spherize", 90.0, 0.0, 0.5, 6.0), ("spherize", -80.0, 0.0, 0.5, 6.0),
    ] {
        let p = run(&f, "warp", json!({"type": kind, "amount": amount, "angle": deg, "radius": radius, "frequency": frequency, "center": [0.48, 0.52]}));
        let (a, ph, rad) = (amount / 100.0, deg.to_radians(), radius * h);
        let (mut seen, mut moved) = (0, 0.0f64);
        for (x, y) in PROBES {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let d = [px - c[0], py - c[1]];
            let r = d[0].hypot(d[1]);
            let fall = ss(1.0, 0.0, r / rad);
            let q = match kind {
                "ripple" => { let w = (r / h * frequency * TAU - ph).sin() * a * 0.03 * h * fall; [px + d[0] / r * w, py + d[1] / r * w] }
                "wave" => { let w = ((px * ph.cos() + py * ph.sin()) / h * frequency * TAU).sin() * a * 0.05 * h; [px - ph.sin() * w, py + ph.cos() * w] }
                "pinch" => { let k = (a * 1.1 * fall).exp(); [c[0] + d[0] * k, c[1] + d[1] * k] }
                "twirl" => { let v = rot(d, a * TAU * fall * fall + ph * fall); [c[0] + v[0], c[1] + v[1]] }
                "fisheye" => { let t = r / rad; let k = if t >= 1.0 { 1.0 } else if a >= 0.0 { 1.0 + ((t * PI / 4.0).tan() / t - 1.0) * a } else { 1.0 + (t.atan() / (PI / 4.0) / t - 1.0) * -a }; [c[0] + d[0] * k, c[1] + d[1] * k] }
                "dent" => [px - ph.cos() * a * 0.25 * rad * fall, py - ph.sin() * a * 0.25 * rad * fall],
                "vortex" => { let v = rot(d, a * TAU * fall * 0.25 / (0.25 + r / rad) + ph * fall); let k = 1.0 + 0.5 * a * fall; [c[0] + v[0] * k, c[1] + v[1] * k] }
                _ => { let t = r / rad; let k = if t >= 1.0 { 1.0 } else { let k = if a >= 0.0 { t.asin() / (PI / 2.0) / t } else { (t * PI / 2.0).sin() / t }; 1.0 + (k - 1.0) * a.abs() }; [c[0] + d[0] * k, c[1] + d[1] * k] }
            };
            if q[0] < 2.0 || q[1] < 2.0 || q[0] > W as f64 - 2.0 || q[1] > H as f64 - 2.0 { continue }
            let got = read(&p, x, y);
            seen += 1;
            moved = moved.max((q[0] - px).hypot(q[1] - py));
            assert!((got[0] - q[0]).abs() < 0.7 && (got[1] - q[1]).abs() < 0.7, "{kind} {amount} at {x},{y}: {got:?} instead of {q:?}");
        }
        assert!(seen >= 6 && moved > 3.0, "{kind}: {seen} places, {moved} px");
    }
    // the lens: a radial polynomial about its centre
    let p = run(&f, "lens_distortion", json!({"amount": 40, "edge_amount": -20, "scale": 1.1, "edge": "clamp"}));
    let half = (W as f64).hypot(H as f64) * 0.5;
    for (x, y) in PROBES {
        let d = [(x as f64 + 0.5 - 320.0) / 1.1, (y as f64 + 0.5 - 180.0) / 1.1];
        let r2 = (d[0] * d[0] + d[1] * d[1]) / (half * half);
        let k = 1.0 + 0.24 * r2 - 0.12 * r2 * r2;
        let (q, got) = ([320.0 + d[0] * k, 180.0 + d[1] * k], read(&p, x, y));
        assert!((got[0] - q[0]).abs() < 0.7 && (got[1] - q[1]).abs() < 0.7, "lens at {x},{y}: {got:?} instead of {q:?}");
    }
}
/// Pins: what is under a pin goes where it is put; between them it is the similarity of moving least squares (Schaefer, McPhail, Warren 2006).
#[test]
fn pins_take_the_picture_along() {
    let f = places();
    assert!(max_diff(&run(&f, "pin_warp", json!({})), &plain(&f)) == 0.0);
    for pins in [vec![([0.3, 0.3], [0.36, 0.27])], vec![([0.3, 0.3], [0.35, 0.35]), ([0.7, 0.6], [0.7, 0.6])], vec![([0.2, 0.2], [0.2, 0.2]), ([0.8, 0.2], [0.8, 0.2]), ([0.2, 0.8], [0.2, 0.8]), ([0.8, 0.8], [0.8, 0.8]), ([0.5, 0.5], [0.58, 0.42])]] {
        let mut v = json!({"pins": pins.len()});
        for (i, (a, b)) in pins.iter().enumerate() {
            v[format!("from{}", i + 1)] = json!(a);
            v[format!("to{}", i + 1)] = json!(b);
        }
        let p = run(&f, "pin_warp", v);
        let px = |u: &[f64; 2]| [u[0] * W as f64, u[1] * H as f64];
        let field = |x: f64, y: f64| {
            let w: Vec<f64> = pins.iter().map(|(_, b)| { let b = px(b); 1.0 / ((b[0] - x).powi(2) + (b[1] - y).powi(2) + 1e-3) }).collect();
            let s: f64 = w.iter().sum();
            let mean = |of: &dyn Fn(usize) -> [f64; 2]| (0..pins.len()).fold([0.0; 2], |m, i| [m[0] + of(i)[0] * w[i] / s, m[1] + of(i)[1] * w[i] / s]);
            let (ps, qs) = (mean(&|i| px(&pins[i].1)), mean(&|i| px(&pins[i].0)));
            let (mut m, mut mu) = ([0.0; 2], 0.0);
            for i in 0..pins.len() {
                let (a, b) = (px(&pins[i].1), px(&pins[i].0));
                let (a, b) = ([a[0] - ps[0], a[1] - ps[1]], [b[0] - qs[0], b[1] - qs[1]]);
                m[0] += w[i] * (a[0] * b[0] + a[1] * b[1]);
                m[1] += w[i] * (a[0] * b[1] - a[1] * b[0]);
                mu += w[i] * (a[0] * a[0] + a[1] * a[1]);
            }
            let d = [x - ps[0], y - ps[1]];
            if mu < 1e-9 { [qs[0] + d[0], qs[1] + d[1]] } else { [qs[0] + (m[0] * d[0] - m[1] * d[1]) / mu, qs[1] + (m[1] * d[0] + m[0] * d[1]) / mu] }
        };
        let mut seen = 0;
        for (x, y) in PROBES {
            let (q, got) = (field(x as f64 + 0.5, y as f64 + 0.5), read(&p, x, y));
            if q[0] < 2.0 || q[1] < 2.0 || q[0] > W as f64 - 2.0 || q[1] > H as f64 - 2.0 { continue }
            seen += 1;
            assert!((got[0] - q[0]).abs() < 0.8 && (got[1] - q[1]).abs() < 0.8, "{} pins at {x},{y}: {got:?} instead of {q:?}", pins.len());
        }
        assert!(seen >= 6);
        for (a, b) in &pins {
            let (a, b) = (px(a), px(b));
            let got = read(&p, b[0] as usize, b[1] as usize);
            assert!((got[0] - a[0]).hypot(got[1] - a[1]) < 1.6, "a pin at {b:?} shows {got:?}, not {a:?}");
        }
    }
}
/// Curves: a place of the picture lies where the patch between its four curves has it; outside of them there is nothing.
#[test]
fn curves_bend_the_picture_between_them() {
    let f = places();
    assert!(max_diff(&run(&f, "curve_warp", json!({})), &plain(&f)) == 0.0);
    let sides = |v: &Value| {
        let at = |k: &str, d: [f64; 2]| v.get(k).map_or(d, |x| [x[0].as_f64().unwrap(), x[1].as_f64().unwrap()]);
        let (tl, tr, bl, br) = (at("top_left", [0., 0.]), at("top_right", [1., 0.]), at("bottom_left", [0., 1.]), at("bottom_right", [1., 1.]));
        let t = 1.0 / 3.0;
        ([tl, at("top_a", [t, 0.]), at("top_b", [2. * t, 0.]), tr], [bl, at("bottom_a", [t, 1.]), at("bottom_b", [2. * t, 1.]), br], [tl, at("left_a", [0., t]), at("left_b", [0., 2. * t]), bl], [tr, at("right_a", [1., t]), at("right_b", [1., 2. * t]), br])
    };
    let cubic = |c: &[[f64; 2]; 4], t: f64| [0, 1].map(|k| { let s = 1.0 - t; s * s * s * c[0][k] + 3.0 * s * s * t * c[1][k] + 3.0 * s * t * t * c[2][k] + t * t * t * c[3][k] });
    for v in [
        json!({"top_a": [0.33, 0.15], "top_b": [0.66, 0.15]}),
        json!({"top_left": [0.1, 0.1], "top_right": [0.95, 0.05], "bottom_left": [0.05, 0.9], "bottom_right": [0.85, 0.95], "left_a": [0.15, 0.4], "right_b": [0.95, 0.6]}),
        json!({"top_a": [0.3, 0.12], "top_b": [0.7, -0.1], "bottom_a": [0.3, 1.1], "bottom_b": [0.7, 0.88]}),
    ] {
        let p = run(&f, "curve_warp", v.clone());
        let (t, b, l, r) = sides(&v);
        let mut seen = 0;
        for (u, w) in [(0.2, 0.2), (0.5, 0.3), (0.8, 0.25), (0.3, 0.6), (0.6, 0.7), (0.85, 0.85), (0.5, 0.5)] {
            let (tp, bp, lp, rp) = (cubic(&t, u), cubic(&b, u), cubic(&l, w), cubic(&r, w));
            let at = [0, 1].map(|k| {
                let m = (t[0][k] * (1.0 - u) + t[3][k] * u) * (1.0 - w) + (b[0][k] * (1.0 - u) + b[3][k] * u) * w;
                tp[k] * (1.0 - w) + bp[k] * w + lp[k] * (1.0 - u) + rp[k] * u - m
            });
            let (x, y) = ((at[0] * W as f64) as usize, (at[1] * H as f64) as usize);
            if x >= W as usize || y >= H as usize { continue }
            let (got, want) = (read(&p, x, y), [u * W as f64, w * H as f64]);
            seen += 1;
            assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 2.0, "{v} at {u},{w}: {got:?} instead of {want:?}");
        }
        assert!(seen >= 6);
    }
    // outside of the curves
    let p = run(&f, "curve_warp", json!({"top_a": [0.33, 0.2], "top_b": [0.66, 0.2]}));
    assert!(p.at(320, 20)[3] < 0.01 && p.at(320, 100)[3] > 0.99 && p.at(4, 100)[3] > 0.9, "{:?} {:?}", p.at(320, 20), p.at(320, 100));
}

// ------------------------------------------------------------------ fx-sharpen-ml (without a model), fx-motion-deblur
/// Where the response to ever finer detail is half (cycles per px), from an edge, and how far it rings beyond it.
fn mtf50(p: &Pic) -> (f64, f64) {
    // the mean over rows, around the edge in the middle
    let e: Vec<f64> = (280..360).map(|x| (40..320).map(|y| lin(p.at(x, y)[1])).sum::<f64>() / 280.0).collect();
    let (lo, hi) = (e[..10].iter().sum::<f64>() / 10.0, e[70..].iter().sum::<f64>() / 10.0);
    let ring = (e.iter().cloned().fold(0.0, f64::max) - hi).max(lo - e.iter().cloned().fold(1.0, f64::min)) / (hi - lo);
    let d: Vec<f64> = e.windows(2).map(|w| (w[1] - w[0]) / (hi - lo)).collect();
    let at = |f: f64| { let (mut a, mut b) = (0.0, 0.0); for (i, v) in d.iter().enumerate() { a += v * (TAU * f * i as f64).cos(); b += v * (TAU * f * i as f64).sin() } a.hypot(b) / (PI * f).sin().max(1e-9) * (PI * f) };
    let mut f = 0.002;
    while f < 0.5 && at(f) > 0.5 { f += 0.0005 }
    (f, ring)
}
/// Softness of a lens, an enlarged picture: finer detail is there again, and rings no more than is allowed. Noise of an even place does not grow.
#[test]
fn detail_comes_back_without_ringing() {
    let soft = |s: f64, noise: f64| {
        paint(move |x, y| {
            let t = (x - 320.2) / (s * 2f64.sqrt());
            // the Gaussian of an edge in light (an approximation of erf to 2e-7)
            let z = 1.0 / (1.0 + 0.3275911 * t.abs());
            let erf = 1.0 - (((((1.061405429 * z - 1.453152027) * z) + 1.421413741) * z - 0.284496736) * z + 0.254829592) * z * (-t * t).exp();
            let k = 0.5 + 0.5 * erf * t.signum();
            grey(code(0.1 + 0.4 * k) + noise * gauss(x as i32, y as i32, 7) as f64 / 255.0)
        })
    };
    for (mode, s, radius, gain) in [("soft_focus", 2.0f64, 12.0, 1.35), ("soft_focus", 1.2, 7.2, 1.3), ("upscaled", 1.4, 10.0, 1.3)] {
        let f = soft(s, 0.0);
        let ((m0, r0), (m1, r1)) = (mtf50(&plain(&f)), mtf50(&run(&f, "detail_recovery", json!({"mode": mode, "radius": radius, "amount": 100, "overshoot": 8, "noise_protect": 0}))));
        println!("DETAIL {mode} {s}: MTF50 {m0:.4} -> {m1:.4} ({:.2}), ringing {r0:.3} -> {r1:.3}", m1 / m0);
        assert!(m1 / m0 > gain && r1 < 0.1, "{mode} {s}: {} {r1}", m1 / m0);
        // none is allowed, hardly any is there; half as much is in between
        let (_, none) = mtf50(&run(&f, "detail_recovery", json!({"mode": mode, "radius": radius, "amount": 100, "overshoot": 0, "noise_protect": 0})));
        let (half, _) = mtf50(&run(&f, "detail_recovery", json!({"mode": mode, "radius": radius, "amount": 50, "overshoot": 8, "noise_protect": 0})));
        assert!(none < 0.02 && half > m0 * 1.08 && half < m1, "{mode}: {none} {m0} {half} {m1}");
    }
    // texture: fine detail of little contrast grows, an edge stays
    let f = paint(|x, y| grey(if x < 320.0 { 0.3 } else { 0.75 } + 0.02 * (x * 1.1).sin() * (y * 1.1).sin()));
    let (b, p) = (plain(&f), run(&f, "detail_recovery", json!({"mode": "texture", "radius": 9, "amount": 100, "noise_protect": 0})));
    let sd = |p: &Pic, x0: usize| { let l: Vec<f64> = (x0..x0 + 120).flat_map(|x| (60..300).map(move |y| (x, y))).map(|(x, y)| p.at(x, y)[1] as f64).collect(); let m = l.iter().sum::<f64>() / l.len() as f64; (l.iter().map(|v| (v - m).powi(2)).sum::<f64>() / l.len() as f64).sqrt() };
    let edge = |p: &Pic| (314..326).map(|x| (60..300).map(|y| p.at(x, y)[1] as f64).sum::<f64>() / 240.0).collect::<Vec<f64>>();
    let far = edge(&b).iter().zip(edge(&p)).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    println!("TEXTURE {:.2} {:.2}, edge {far:.4}", sd(&p, 100) / sd(&b, 100), sd(&p, 400) / sd(&b, 400));
    assert!(sd(&p, 100) > 1.4 * sd(&b, 100) && far < 0.03);
    // noise where there is nothing else
    let f = soft(1.0, 1.0);
    let noise = |protect: f64| sd(&run(&f, "detail_recovery", json!({"radius": 7, "amount": 100, "noise_protect": protect})), 460) / sd(&plain(&f), 460);
    println!("NOISE {:.2} protected {:.2}", noise(0.0), noise(100.0));
    assert!(noise(100.0) < 1.15 && noise(0.0) > 1.6, "{} {}", noise(0.0), noise(100.0));
}
/// fx-sharpen-ml: the network brings more detail back than the series, with no more rings than are allowed, of an edge and of a picture that a lens left soft or that was
/// enlarged; half of it is in between; what is even stays.
#[test]
fn the_network_brings_back_more_than_the_series() {
    let project = tried();
    let run = |f: &FrameRef, v: serde_json::Value| {
        let mut s = Setup::new(W, H);
        s.clip.fx = vec![effect("detail_recovery", v)];
        s.p.networks.extend(project.clone().map(|n| ("detail".to_string(), n)));
        let (p, q) = s.build();
        let f = f.clone();
        render_at(&p, &q, Time::ZERO, &opts(W, H), &move |_: &Need| Some(f.clone()))
    };
    let edge = |s: f64| {
        paint(move |x, _| {
            let t = (x - 320.2) / (s * 2f64.sqrt());
            let z = 1.0 / (1.0 + 0.3275911 * t.abs());
            let erf = 1.0 - (((((1.061405429 * z - 1.453152027) * z) + 1.421413741) * z - 0.284496736) * z + 0.254829592) * z * (-t * t).exp();
            grey(code(0.1 + 0.4 * (0.5 + 0.5 * erf * t.signum())))
        })
    };
    for (mode, s, radius) in [("soft_focus", 1.2f64, 7.2), ("soft_focus", 2.0, 12.0), ("soft_focus", 3.0, 18.0), ("upscaled", 1.4, 10.0)] {
        let f = edge(s);
        let of = |v: serde_json::Value| { let mut w = json!({"mode": mode, "radius": radius, "amount": 100, "overshoot": 8, "noise_protect": 0}); w.as_object_mut().unwrap().extend(v.as_object().unwrap().clone()); mtf50(&run(&f, w)) };
        let ((m0, _), (m1, r1), (m2, r2), (m3, _)) = (mtf50(&plain(&f)), of(json!({})), of(json!({"method": "network"})), of(json!({"method": "network", "amount": 50})));
        println!("DETAIL {mode} {s}: MTF50 {m0:.4} -> {m1:.4} ({:.2}), the network {m2:.4} ({:.2}), half of it {m3:.4}; rings {r1:.3} and {r2:.3}", m1 / m0, m2 / m0);
        assert!(m2 > 1.3 * m1 && m2 > 1.8 * m0 && r2 < 0.1, "{mode} {s}: {m0} {m1} {m2}, rings {r2}");
        assert!(m3 > m0 * 1.08 && m3 < m2, "{mode} {s}: half of it {m3}");
    }
    // a picture: how near it comes to the sharp one
    let sharp = scene(Scene::Vista, W as usize * 2, H as usize * 2).box_down(2);
    for s in [0.8f32, 1.2, 1.8, 2.6] {
        let r = (3.0 * s).ceil() as i64;
        let k: Vec<f64> = (-r..=r).map(|i| (-((i * i) as f64) / (2.0 * (s * s) as f64)).exp()).collect();
        let sum: f64 = k.iter().sum();
        let pass = |p: &Pic, dx: i64, dy: i64| Pic::from_fn(p.w, p.h, |_, _, i, j| {
            let mut a = [0.0f64; 3];
            for (n, w) in k.iter().enumerate() {
                let d = n as i64 - r;
                let c = p.at((i as i64 + d * dx).clamp(0, p.w as i64 - 1) as usize, (j as i64 + d * dy).clamp(0, p.h as i64 - 1) as usize);
                (0..3).for_each(|q| a[q] += c[q] as f64 * w / sum)
            }
            [a[0] as f32, a[1] as f32, a[2] as f32, 1.0]
        });
        let light = Pic { px: sharp.px.iter().map(|c| [0, 1, 2, 3].map(|k| if k < 3 { lin(c[k]) as f32 } else { 1.0 })).collect(), ..sharp.clone() };
        let soft = pass(&pass(&light, 1, 0), 0, 1);
        let soft = Pic { px: soft.px.iter().map(|c| [0, 1, 2, 3].map(|k| if k < 3 { code(c[k] as f64) as f32 } else { 1.0 })).collect(), ..soft };
        let f = frame(&soft);
        let d = |v: serde_json::Value| psnr(&run(&f, v).crop(20, 20, W as usize - 40, H as usize - 40), &sharp.crop(20, 20, W as usize - 40, H as usize - 40));
        let of = |m: &str| d(json!({"radius": s * 6.0, "amount": 100, "overshoot": 8, "noise_protect": 0, "method": m}));
        let (was, a, b) = (d(json!({"amount": 0})), of("series"), of("network"));
        println!("PICTURE {s}: {was:.2} dB, the series {a:.2}, the network {b:.2}");
        assert!(b > a + 0.4 && b > was + 2.0, "{s}: {was} {a} {b}");
    }
    // what is even stays what it is, and rings are no further than is allowed
    let even = frame(&Pic::flat(W as usize, H as usize, [0.4, 0.5, 0.3, 1.0]));
    let v = json!({"radius": 9, "amount": 100, "noise_protect": 0, "method": "network"});
    assert!(max_diff(&run(&even, v.clone()), &plain(&even)) < 0.004, "{}", max_diff(&run(&even, v), &plain(&even)));
    let f = edge(1.4);
    let ring = |over: i64| mtf50(&run(&f, json!({"mode": "upscaled", "radius": 10, "amount": 100, "overshoot": over, "noise_protect": 0, "method": "network"}))).1;
    assert!(ring(0) < 0.02 && ring(8) < 0.1, "{} {}", ring(0), ring(8));
}
/// A network that is being taught (`POUNCE_TRY_DETAIL`: its numbers as floats), in place of Pounce's own.
fn tried() -> Option<Network> {
    use pn_vision::nets::{self, For, Package};
    let f = std::fs::read(std::env::var_os("POUNCE_TRY_DETAIL")?).ok()?;
    let numbers: Vec<u8> = f.as_chunks::<4>().0.iter().flat_map(|b| half::f16::from_f32(f32::from_le_bytes(*b)).to_le_bytes()).collect();
    let mut p = Package { numbers, ..nets::own(For::Detail) };
    (p.manifest.id, p.manifest.sha256) = ("tried.detail".into(), nets::sha256(&p.numbers));
    let file = std::env::temp_dir().join(format!("tried-detail-{}.{}", std::process::id(), nets::ENDING));
    std::fs::write(&file, p.write().unwrap()).unwrap();
    nets::install(&file, false).unwrap();
    std::fs::remove_file(&file).unwrap();
    Some(Network { id: p.manifest.id, name: "tried".into(), sha256: p.manifest.sha256 })
}
/// What passes by while the shutter is open: nearer to the sharp picture than what was recorded.
#[test]
fn motion_blur_is_taken_back() {
    let sharp = |dx: f64| Pic::from_fn(W as usize, H as usize, |_, _, i, j| { let (x, y) = (i as f32 + 0.5 - dx as f32, j as f32 + 0.5); let v = 0.15 + 0.6 * fbm(x * 0.045, y * 0.045, 4, 3) + if vnoise(x * 0.03, y * 0.05, 9) > 0.62 { 0.25 } else { 0.0 }; [v, v, v, 1.0] });
    for (step, shutter) in [(16.0f64, 50.0), (24.0, 50.0), (10.0, 100.0)] {
        // the light of the shutter: the mean of many moments
        let blurred = |i: f64| {
            let n = 24;
            let mut p = sharp(0.0);
            p.px.iter_mut().for_each(|c| *c = [0.0; 4]);
            for k in 0..n {
                let q = sharp(step * (i + ((k as f64 + 0.5) / n as f64 - 0.5) * shutter / 100.0));
                p.px.iter_mut().zip(&q.px).for_each(|(a, b)| (0..3).for_each(|c| a[c] += (lin(b[c]) / n as f64) as f32))
            }
            p.px.iter_mut().for_each(|c| *c = [code(c[0] as f64) as f32, code(c[1] as f64) as f32, code(c[2] as f64) as f32, 1.0]);
            p
        };
        let frames: Vec<FrameRef> = (0..5).map(|i| frame_rgba_at(&blurred(i as f64 - 2.0), i, FrameRate::new(24, 1).from_frame(i))).collect();
        let shot = |fx: Vec<Effect>| {
            let mut s = Setup::new(W, H);
            s.clip.fx = fx;
            let (p, q) = s.build();
            let rate = q.rate;
            let frames = frames.clone();
            // (the clip begins somewhere in its recording: count from the frame that is shown)
            let first = { let pl = Plan::build(&p, &q, Time::SECOND, &opts(W, H)); rate.to_frame_round(pl.needs[0].about()) };
            render_at(&p, &q, Time::SECOND, &opts(W, H), &move |n: &Need| { let k = rate.to_frame_round(n.about()) - first + 2; Some(frames[k.clamp(0, 4) as usize].clone()) })
        };
        let truth = sharp(0.0);
        let inside = |p: &Pic| p.crop(60, 20, W as usize - 120, H as usize - 40);
        let (bare, p) = (psnr(&inside(&shot(vec![])), &inside(&truth)), psnr(&inside(&shot(vec![effect("motion_deblur", json!({"shutter": shutter, "noise_protect": 0}))])), &inside(&truth)));
        println!("DEBLUR {step} px, {shutter} %: {bare:.1} dB -> {p:.1} dB");
        assert!(p > bare + 2.0, "{step} {shutter}: {bare} {p}");
        assert!(max_diff(&shot(vec![effect("motion_deblur", json!({"amount": 0}))]), &shot(vec![])) == 0.0);
    }
}

// ------------------------------------------------------------------ goldens
fn styles() -> Vec<(&'static str, &'static str, Value, f64, Scene)> {
    let mut v = vec![
        ("rays", "light_rays", json!({"center": [0.7, 0.1], "length": 70, "threshold": 0.3, "shimmer": 60, "seed": 4}), 0.5, Scene::Night),
        ("rays-direction", "light_rays", json!({"from": "direction", "angle": 70, "length": 45, "threshold": 0.3, "blend": "screen", "color": [1.0, 0.8, 0.5, 1.0]}), 0.0, Scene::Night),
        ("emboss", "emboss", json!({"size": 6, "strength": 200}), 0.0, Scene::Portrait),
        ("prism", "prism", json!({"faces": 5, "distance": 160, "spread": 60}), 0.0, Scene::Portrait),
        ("rosette", "kaleidoscope", json!({"segments": 8, "spin": 20}), 0.0, Scene::Vista),
    ];
    for (name, (kind, x)) in ["pencil", "watercolor", "abstraction", "halftone", "halftone-cmyk", "halftone-rgb", "dither", "dither-noise"].into_iter().zip(ART) {
        let mut x: Value = serde_json::from_str(x).unwrap();
        // (as large as it is seen at this size)
        match kind {
            "halftone" => x["size"] = json!(36),
            "dither" => x["size"] = json!(15),
            "pencil" => x["spacing"] = json!(24),
            _ => {}
        }
        v.push((name, kind, x, 0.0, Scene::Portrait))
    }
    v
}
#[test]
fn looks_are_the_stored_pictures() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let mut sheet = Sheet::new(4, 320, 180);
    let mut seen: Vec<(&str, Pic)> = vec![];
    for (name, kind, v, t, sc) in styles() {
        let (w, h) = (320u32, 180u32);
        let f = scene_frame(sc, w as usize, h as usize);
        let shot = || shown(&f, (w, h), vec![effect(kind, v.clone())], t, opts(w, h));
        let pic = shot();
        let pic = Pic { px: pic.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..pic };
        let again = shot();
        assert!(pic.finite() && again.px.iter().zip(&pic.px).all(|(a, b)| (0..3).all(|k| a[k].clamp(0.0, 1.0) == b[k])), "{name}");
        let file = std::path::Path::new(DIR).join(format!("look-{name}.png"));
        if bless {
            std::fs::write(&file, png(w as usize, h as usize, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        let d = max_diff(&pic, &want);
        assert!((want.w, want.h) == (pic.w, pic.h) && d <= 1.0 / 255.0, "{name}: {:.2} codes off", d * 255.0);
        for (other, o) in &seen {
            assert!(psnr(&pic, o) < 45.0, "{name} looks like {other}");
        }
        sheet.add(name, &pic);
        seen.push((name, pic));
    }
    let stored = std::fs::read_dir(DIR).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("look-")).count();
    assert_eq!(stored, seen.len());
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("look_golden").display());
    }
}
