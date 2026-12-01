//! Scaling, shifting and turning pictures: sharp, without aliases, without pops, in the light the picture is made of.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

fn dec(v: f32) -> f64 {
    (v as f64).max(0.0).powf(2.4)
}
fn enc(l: f64) -> f32 {
    l.max(0.0).powf(1.0 / 2.4) as f32
}
/// Detail as a lens leaves it: concentric rings up to `top` cycles per pixel at the rim.
fn rings(n: usize, top: f32) -> Pic {
    Pic::from_fn(n, n, |_, _, x, y| {
        let c = n as f32 * 0.5;
        let r = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
        let v = enc(0.2 + 0.15 * (std::f32::consts::PI * top * r * r / c).cos() as f64 * if r < c { 1.0 } else { 0.0 });
        [v, v, v, 1.0]
    })
}
/// A picture of `pic` on a `w`×`h` timeline with clip properties.
fn place(f: &FrameRef, (sw, sh): (usize, usize), (w, h): (u32, u32), v: Value, edit: impl Fn(&mut Project, &mut Clip)) -> Pic {
    place_at(f, (sw, sh), (w, h), v, Quality::High, edit)
}
fn place_at(
    f: &FrameRef,
    (sw, sh): (usize, usize),
    (w, h): (u32, u32),
    v: Value,
    q: Quality,
    edit: impl Fn(&mut Project, &mut Clip),
) -> Pic {
    let mut s = Setup::new(sw as u32, sh as u32);
    (s.w, s.h) = (w, h);
    for (k, x) in v.as_object().unwrap() {
        s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
    }
    edit(&mut s.p, &mut s.clip);
    let (p, sq) = s.build();
    render_at(&p, &sq, Time::ZERO, &RenderOpts { quality: q, ..opts(w, h) }, &|_: &Need| Some(f.clone()))
}
fn lanczos(x: f64) -> f64 {
    let s = |x: f64| if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
    if x.abs() < 3.0 { s(x) * s(x / 3.0) } else { 0.0 }
}
fn cubic(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        1.0 + x * x * (1.5 * x - 2.5)
    } else if x < 2.0 {
        2.0 + x * (-4.0 + x * (2.5 - 0.5 * x))
    } else {
        0.0
    }
}
/// The automatic kernel of reductions.
fn sharp(x: f64) -> f64 {
    let (x, a) = (x.abs(), -0.75);
    if x < 1.0 {
        ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        (((x - 5.0) * x + 8.0) * x - 4.0) * a
    } else {
        0.0
    }
}
fn tent(x: f64) -> f64 {
    (1.0 - x.abs()).max(0.0)
}
/// The green channel of `p` resampled to w×h (the whole picture) by the book: reductions in linear light, enlargements of code values if `code`.
fn reference(p: &Pic, w: usize, h: usize, k: fn(f64) -> f64, support: f64, code: bool) -> Vec<f32> {
    let dec = |v: f32| if code { v as f64 } else { dec(v) };
    let enc = |l: f64| if code { l as f32 } else { enc(l) };
    let line = |src: &dyn Fn(usize) -> f64, n: usize, m: usize| -> Vec<f64> {
        let rate = n as f64 / m as f64;
        let sc = rate.max(1.0);
        (0..m)
            .map(|i| {
                let s = (i as f64 + 0.5) * rate;
                let (a, b) = ((s - support * sc - 0.5).ceil() as i64, (s + support * sc - 0.5).floor() as i64);
                let (mut v, mut ws) = (0.0, 0.0);
                for j in a..=b {
                    let x = k((j as f64 + 0.5 - s) / sc);
                    v += x * src(j.clamp(0, n as i64 - 1) as usize);
                    ws += x;
                }
                v / ws
            })
            .collect()
    };
    let rows: Vec<Vec<f64>> = (0..p.h).map(|y| line(&|x| dec(p.at(x, y)[1]), p.w, w)).collect();
    let cols: Vec<Vec<f64>> = (0..w).map(|x| line(&|y| rows[y][x], p.h, h)).collect();
    (0..h).flat_map(|y| cols.iter().map(move |c| enc(c[y]))).collect()
}
fn rms(a: &Pic, b: &[f32]) -> f64 {
    (a.px.iter().zip(b).map(|(p, q)| ((p[1] - q) as f64).powi(2)).sum::<f64>() / b.len() as f64).sqrt()
}
/// Standard deviation of linear light in a ring around the middle of the picture, where the rings have about `f` cycles per pixel.
fn contrast(p: &Pic, r0: f32, r1: f32) -> f64 {
    let c = (p.w as f32 * 0.5, p.h as f32 * 0.5);
    let mut v = vec![];
    for y in 0..p.h {
        for x in 0..p.w {
            let r = ((x as f32 + 0.5 - c.0).powi(2) + (y as f32 + 0.5 - c.1).powi(2)).sqrt();
            if r >= r0 && r < r1 {
                v.push(dec(p.at(x, y)[1]))
            }
        }
    }
    let m = v.iter().sum::<f64>() / v.len() as f64;
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}

#[test]
fn every_filter_is_what_its_name_says() {
    let pic = rings(128, 0.35);
    let f = frame(&pic);
    for size in [48u32, 64, 100, 128, 200, 256] {
        for (name, k, support) in [("bilinear", tent as fn(f64) -> f64, 1.0), ("bicubic", cubic, 2.0), ("lanczos", lanczos, 3.0)] {
            let got = place(&f, (128, 128), (size, size), json!({"filter": name}), |_, _| {});
            let code = size > 128 && name != "lanczos";
            let e = rms(&got, &reference(&pic, size as usize, size as usize, k, support, code));
            // exact where each texel has its own weight; in wide reductions two share a sample, and the faint corners of the lobes are left out
            let exact = size >= 128 || name == "lanczos" || (name == "bilinear" && size >= 64);
            assert!(e < if exact { 3e-3 } else { 1.1e-2 }, "{name} 128 -> {size}: rms {e}");
        }
        let auto = place(&f, (128, 128), (size, size), json!({}), |_, _| {});
        let (k, s): (fn(f64) -> f64, f64) = if size >= 205 { (cubic, 2.0) } else { (sharp, 2.0) };
        if size != 200 {
            let e = rms(&auto, &reference(&pic, size as usize, size as usize, k, s, size >= 205));
            assert!(e < if size >= 128 { 3e-3 } else { 1.3e-2 }, "auto 128 -> {size}: rms {e}");
        }
    }
    // nearest stays nearest; a draft may be rough
    let near = place(&f, (128, 128), (256, 256), json!({"filter": "nearest"}), |_, _| {});
    assert!((0..256).all(|y| (0..256).all(|x| (near.at(x, y)[1] - pic.at(x / 2, y / 2)[1]).abs() < 3e-3)));
}
/// A push-in from 100 % neither softens nor pops.
#[test]
fn slow_zooms_do_not_pop() {
    let n = 256usize;
    let pic = rings(n, 0.4);
    let f = frame(&pic);
    let at = |v: Value| contrast(&place(&f, (n, n), (n as u32, n as u32), v, |_, _| {}), 70.0, 80.0); // about 0.23 cycles per pixel
    let still = at(json!({}));
    let mut last = still;
    for i in 1..40 {
        let z = 1.0 + i as f64 * 0.004;
        let c = at(json!({"zoom": [z, z]}));
        assert!(c > still * 0.93 && (c / last - 1.0).abs() < 0.05, "zoom {z}: {c}, before {last}, at 100 % {still}");
        last = c
    }
    last = still;
    for i in 1..30 {
        let z = 1.0 - i as f64 * 0.004;
        let c = at(json!({"zoom": [z, z]}));
        assert!(c > still * 0.9 && (c / last - 1.0).abs() < 0.05, "zoom {z}: {c}, before {last}, at 100 % {still}");
        last = c
    }
    for (what, v, least) in [
        ("half a pixel", json!({"position": [0.5, 0.0]}), 0.93),
        ("half a pixel each way", json!({"position": [0.5, 0.5]}), 0.9),
        ("turned", json!({"rotation": 1}), 0.88),
        ("turned, lanczos", json!({"rotation": 1, "filter": "lanczos"}), 0.93),
        ("tilted", json!({"pitch": 2}), 0.85),
    ] {
        let c = at(v);
        assert!(c > still * least && c < still * 1.05, "{what}: {c} of {still}");
    }
    // whole pixels are not touched
    let moved = place(&f, (n, n), (n as u32, n as u32), json!({"position": [5, -3]}), |_, _| {});
    for (x, y) in [(40, 40), (100, 130), (200, 90)] {
        assert!((moved.at(x + 5, y - 3)[1] - pic.at(x, y)[1]).abs() < 2e-3);
    }
}
/// Detail finer than the output vanishes instead of turning into patterns.
#[test]
fn reductions_do_not_alias() {
    let n = 512usize;
    // rings from 0.3 to 0.5 cycles per pixel: nothing of them can exist at half the size
    let pic = rings(n, 0.5);
    let f = frame(&pic);
    for q in [Quality::Normal, Quality::High] {
        let half = place_at(&f, (n, n), (n as u32 / 2, n as u32 / 2), json!({}), q, |_, _| {});
        let (alias, kept) = (contrast(&half, 100.0, 120.0), contrast(&half, 20.0, 40.0));
        assert!(alias < 0.008, "aliases {alias}");
        assert!(kept > 0.095, "detail {kept}");
    }
    let turned = place(&f, (n, n), (n as u32 / 2, n as u32 / 2), json!({"rotation": 10}), |_, _| {});
    assert!(contrast(&turned, 100.0, 120.0) < 0.012 && contrast(&turned, 20.0, 40.0) > 0.09, "{}", contrast(&turned, 100.0, 120.0));
}
/// A filter that was chosen does not alias either. Rings of the picture above 1.25 times what the smaller one can hold, and their patterns: no more of them than the
/// kernel by the book leaves (and a little); what is well below stays as the kernel by the book keeps it. Noticed: no filter, and kernels that are not
/// widened for the reduction.
#[test]
fn chosen_filters_do_not_alias() {
    let n = 512usize;
    let pic = rings(n, 0.5);
    let f = frame(&pic);
    let whole = contrast(&pic, 20.0, 60.0);
    // (patterns, detail that stays) as shares of the contrast of the rings
    let of = |p: &Pic, size: u32| {
        let (share, c) = (size as f32 / n as f32, n as f32 * 0.5);
        let rings = contrast(p, 1.25 * share * c * share, 0.97 * c * share);
        (rings / whole, contrast(p, 0.1 * c * share * share, 0.3 * c * share * share.max(0.4)) / whole)
    };
    let book = |k: fn(f64) -> f64, support: f64, size: u32| {
        let v = reference(&pic, size as usize, size as usize, k, support, false);
        Pic::from_fn(size as usize, size as usize, |_, _, x, y| [v[(y * size as i32 + x) as usize]; 4])
    };
    // over the book's: alias 1.1 times and 0.018, detail 0.95 times
    let judge = |got: (f64, f64), want: (f64, f64)| got.0 < want.0 * 1.1 + 0.018 && got.1 > want.1 * 0.95;
    let mut bad = vec![];
    for (name, k, support) in [("bilinear", tent as fn(f64) -> f64, 1.0), ("bicubic", cubic, 2.0), ("lanczos", lanczos, 3.0)] {
        for size in [300u32, 256, 200, 128] {
            let want = of(&book(k, support, size), size);
            for q in [Quality::Normal, Quality::High] {
                let got = of(&place_at(&f, (n, n), (size, size), json!({"filter": name}), q, |_, _| {}), size);
                let line = format!(
                    "{name} to {size} {q:?}: alias {:.4}, by the book {:.4}; keeps {:.3}, by the book {:.3}",
                    got.0, want.0, got.1, want.1
                );
                println!("{line}");
                // Lanczos at 4:1 in the quality of the viewer has fewer samples than the book: twice the patterns . Files have all
                let known = (name, size, q) == ("lanczos", 128, Quality::Normal);
                if !judge(got, want) && !(known && got.0 < 0.115 && got.1 > 0.85) {
                    bad.push(line)
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    for size in [256u32, 128] {
        // no filter at all
        let near = of(&place(&f, (n, n), (size, size), json!({"filter": "nearest"}), |_, _| {}), size);
        // a kernel of the width of one pixel of the picture
        let step = n / size as usize;
        let narrow = of(
            &Pic::from_fn(size as usize, size as usize, |_, _, x, y| {
                let (a, b) = (x as usize * step + step / 2 - 1, y as usize * step + step / 2 - 1);
                let l = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|d| dec(pic.at(a + d.0, b + d.1)[1])).iter().sum::<f64>() / 4.0;
                [enc(l); 4]
            }),
            size,
        );
        for (what, k, support) in [("bilinear", tent as fn(f64) -> f64, 1.0), ("bicubic", cubic, 2.0), ("lanczos", lanczos, 3.0)] {
            let want = of(&book(k, support, size), size);
            println!("{size}: nearest {:.3}, a narrow kernel {:.3}, {what} {:.3}", near.0, narrow.0, want.0);
            assert!(!judge(near, want) && !judge(narrow, want), "{what} {size}: {near:?} or {narrow:?} would pass");
        }
    }
}
/// A lamp gives the same light at any size and gets no black ring.
#[test]
fn lamps_keep_their_light() {
    let cs = pn_color::find_space("slog3-sgamut3cine").unwrap().space;
    let (n, ground) = (192usize, 0.05);
    let pic = Pic::from_fn(n, n, |_, _, x, y| {
        let l = if x % 48 == 25 && y % 48 == 25 { 30.0 } else { ground };
        let v = cs.tf.encode(l) as f32;
        [v, v, v, 1.0]
    });
    let f = frame_rgba(&pic);
    for size in [64u32, 96, 150, 192, 300] {
        for filter in ["auto", "bicubic", "lanczos"] {
            let out = place(&f, (n, n), (size, size), json!({"filter": filter}), |p, c| {
                let id = c.media;
                p.media_mut(id).unwrap().info.color_space = "slog3-sgamut3cine".into();
                p.color.output = "acescg".into();
            });
            let light: f64 = out.px.iter().map(|c| c[1] as f64 - ground).sum::<f64>() / (size * size) as f64 * (n * n) as f64 / 16.0;
            let low = out.px.iter().map(|c| c[1]).fold(f32::MAX, f32::min);
            assert!(low > 0.03, "{filter} {size}: a ring of {low}");
            // rings cut off at the dark side leave a little more light
            assert!((0.9..1.6).contains(&(light / 30.0)), "{filter} {size}: {light} of 30");
        }
    }
}
/// Turned and mirrored recordings, frames inside larger planes, subsampled chroma, alpha: the same picture.
#[test]
fn sources_of_every_kind() {
    let (w, h) = (96usize, 64usize);
    let pic = Pic::from_fn(w, h, |_, _, x, y| {
        let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
        [0.2 + 0.6 * u, 0.2 + 0.6 * v, 0.5 - 0.3 * u * v, 1.0]
    });
    for q in [Quality::Normal, Quality::High] {
        for (turn, mirror) in [(0u16, false), (90, false), (180, false), (270, false), (0, true), (90, true), (180, true), (270, true)] {
            // the recording of the upright picture
            let raster = {
                let (rw, rh) = if turn % 180 == 90 { (h, w) } else { (w, h) };
                let mut r = Pic::new(rw, rh);
                for y in 0..h {
                    for x in 0..w {
                        let (u, v) = (x, y);
                        // how a recording is shown: the mirror first, then the turns; from the shown picture back it is the other way round
                        let (mut rx, ry) = match turn {
                            90 => (v, w - 1 - u),
                            180 => (w - 1 - u, h - 1 - v),
                            270 => (h - 1 - v, u),
                            _ => (u, v),
                        };
                        if mirror {
                            rx = rw - 1 - rx
                        }
                        r.px[ry * rw + rx] = pic.at(x, y)
                    }
                }
                r
            };
            let f = frame(&raster);
            for size in [(96u32, 64u32), (60, 40), (144, 96)] {
                let got = place_at(&f, (w, h), size, json!({}), q, |p, c| {
                    let id = c.media;
                    let v = &mut p.media_mut(id).unwrap().info.video[0];
                    (v.rotation, v.mirrored) = (turn, mirror);
                });
                for (x, y) in [(0.2f32, 0.3f32), (0.5, 0.5), (0.85, 0.7), (0.1, 0.9)] {
                    let (gx, gy) = ((x * size.0 as f32) as usize, (y * size.1 as f32) as usize);
                    let (u, v) = ((gx as f32 + 0.5) / size.0 as f32, (gy as f32 + 0.5) / size.1 as f32);
                    let want = [0.2 + 0.6 * u, 0.2 + 0.6 * v, 0.5 - 0.3 * u * v];
                    let g = got.at(gx, gy);
                    assert!(
                        (0..3).all(|k| (g[k] - want[k]).abs() < 6e-3),
                        "{turn} {mirror} {size:?} {q:?} at {gx},{gy}: {g:?} want {want:?}"
                    );
                }
            }
        }
    }
    // flips of the layer
    for (key, i) in [("flip_h", 0), ("flip_v", 1)] {
        let f = frame(&pic);
        let mut v = json!({});
        v[key] = json!(true);
        let got = place(&f, (w, h), (60, 40), v, |_, _| {});
        let g = got.at(10, 10);
        let (u, v) = (10.5 / 60.0, 10.5 / 40.0);
        let want = if i == 0 { [0.2 + 0.6 * (1.0 - u), 0.2 + 0.6 * v] } else { [0.2 + 0.6 * u, 0.2 + 0.6 * (1.0 - v)] };
        assert!((g[0] - want[0]).abs() < 6e-3 && (g[1] - want[1]).abs() < 6e-3, "{key}: {g:?} want {want:?}");
    }
    // flat colour stays flat right up to the edges, opaque or not
    for a in [1.0f32, 0.5] {
        let f = frame_rgba(&Pic::flat(64, 64, [0.3, 0.5, 0.7, a]));
        for v in [json!({}), json!({"zoom": [0.7, 0.7]}), json!({"zoom": [1.3, 1.3], "position": [3.3, 1.7]}), json!({"rotation": 20})] {
            let mut s = Setup::new(64, 64);
            for (k, x) in v.as_object().unwrap() {
                s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
            }
            let (p, sq) = s.build();
            let o = RenderOpts { transparent: true, ..opts(100, 100) };
            let got = render_at(&p, &sq, Time::ZERO, &o, &|_: &Need| Some(f.clone()));
            for c in got.px.iter().filter(|c| c[3] > 0.05) {
                let s = [c[0] / c[3], c[1] / c[3], c[2] / c[3]];
                assert!(
                    (s[0] - 0.3).abs() < 4e-3 && (s[1] - 0.5).abs() < 4e-3 && (s[2] - 0.7).abs() < 4e-3 && c[3] < a + 2e-3,
                    "{v}: {c:?}"
                );
            }
        }
    }
}
/// GPU cost of turning a frame.
#[test]
#[ignore = "performance: needs a quiet machine"]
fn turning() {
    let f = frame(&Pic::flat(3840, 2160, [0.4, 0.5, 0.45, 1.0]));
    for v in [json!({}), json!({"rotation": 5}), json!({"rotation": 5, "filter": "bilinear"}), json!({"position": [0.5, 0.5]})] {
        let mut s = Setup::space(3840, 2160, "slog3-sgamut3cine");
        for (k, x) in v.as_object().unwrap() {
            s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        let (p, sq) = s.build();
        let plan = Plan::build(&p, &sq, Time::ZERO, &RenderOpts { quality: Quality::Normal, ..opts(3840, 2160) });
        eprintln!("{v}: {:.2} ms", gpu_ms(&plan, &|_: &Need| Some(f.clone()), 30));
    }
}
/// GPU cost of resampling whole frames.
#[test]
#[ignore = "performance: needs a quiet machine"]
fn budgets() {
    for (sw, sh, w, h, budget) in [
        (3840usize, 2160usize, 1920u32, 1080u32, 1.5),
        (3840, 2160, 1600, 900, 1.5),
        (1920, 1080, 3840, 2160, 1.5),
        (7680, 4320, 3840, 2160, 6.0),
    ] {
        let f = frame(&Pic::flat(sw, sh, [0.4, 0.5, 0.45, 1.0]));
        for q in [Quality::Draft, Quality::Normal, Quality::High] {
            let mut s = Setup::space(sw as u32, sh as u32, "slog3-sgamut3cine");
            (s.w, s.h) = (w, h);
            let (p, sq) = s.build();
            let plan = Plan::build(&p, &sq, Time::ZERO, &RenderOpts { quality: q, ..opts(w, h) });
            let ms = gpu_ms(&plan, &|_: &Need| Some(f.clone()), 150);
            eprintln!("{sw}x{sh} -> {w}x{h} {q:?}: {ms:.2} ms");
            if ms > budget {
                eprintln!("OVER {budget}")
            }
        }
    }
}
/// 10-bit video-range frame with subsampled colour (left sited, or between the rows too), the picture inside larger planes.
fn subsampled(p: &Pic, cw: usize, ch: usize, pad: usize, siting: u8) -> FrameRef {
    let (w, h) = (p.w + 2 * pad, p.h + 2 * pad);
    let four = if (cw, ch) == (2, 2) { b"x420" } else { b"x422" };
    let mut pb = PixelBuffer::new(w as u32, h as u32, fourcc(four)).unwrap();
    let m: [f32; 9] = uniforms::rgb_to_yuv(1).0.map(|v| v as f32);
    let at = |x: f32, y: f32| -> [f32; 3] {
        // clamped, bilinear: colour sits where it sits
        let (x, y) = ((x - pad as f32 - 0.5).clamp(0.0, p.w as f32 - 1.0), (y - pad as f32 - 0.5).clamp(0.0, p.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(p.w - 1), (y0 + 1).min(p.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let c: [f32; 3] = std::array::from_fn(|k| {
            (p.at(x0, y0)[k] * (1.0 - fx) + p.at(x1, y0)[k] * fx) * (1.0 - fy) + (p.at(x0, y1)[k] * (1.0 - fx) + p.at(x1, y1)[k] * fx) * fy
        });
        std::array::from_fn(|r| m[r * 3] * c[0] + m[r * 3 + 1] * c[1] + m[r * 3 + 2] * c[2])
    };
    let q = |v: f32| ((v.round().clamp(0.0, 1023.0)) as u16) << 6;
    pb.map_write(0, |d, bpr| {
        for y in 0..h {
            let row: &mut [u16] = bytemuck::cast_slice_mut(&mut d[y * bpr..y * bpr + w * 2]);
            row.iter_mut().enumerate().for_each(|(x, v)| *v = q(64.0 + 876.0 * at(x as f32 + 0.5, y as f32 + 0.5)[0]))
        }
    })
    .unwrap();
    pb.map_write(1, |d, bpr| {
        for y in 0..h.div_ceil(ch) {
            let row: &mut [u16] = bytemuck::cast_slice_mut(&mut d[y * bpr..y * bpr + w.div_ceil(cw) * 4]);
            for x in 0..w.div_ceil(cw) {
                // left: on the luma columns; siting 2: on the rows as well, else between them
                let cy = if ch == 1 || siting == 2 { (y * ch) as f32 + 0.5 } else { (y * ch) as f32 + 1.0 };
                let cx = if siting == 1 { (x * cw) as f32 + cw as f32 * 0.5 } else { (x * cw) as f32 + 0.5 };
                let c = at(cx, cy);
                (row[x * 2], row[x * 2 + 1]) = (q(512.0 + 896.0 * c[1]), q(512.0 + 896.0 * c[2]))
            }
        }
    })
    .unwrap();
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    std::sync::Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: FrameRate::new(24, 1).frame_dur(),
        crop: [pad as f32, pad as f32, p.w as f32, p.h as f32],
        layout: Layout::BiPlanar { chroma_w: cw as u8, chroma_h: ch as u8, bits: 10 },
        color: FrameColor { matrix: 1, full_range: false, siting, ..Default::default() },
        planes,
        concealed: false,
    })
}
/// Subsampled colour stays with its brightness at every size: ramps, and the place of an edge of colour.
#[test]
fn colour_planes_stay_in_place() {
    let (w, h) = (192usize, 128usize);
    let ramp = Pic::from_fn(w, h, |_, _, x, y| {
        let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
        [0.25 + 0.5 * u, 0.5, 0.25 + 0.5 * v, 1.0]
    });
    // the same brightness left and right, another colour
    let edge = Pic::from_fn(w, h, |_, _, x, _| if x < 96 { [0.7, 0.45, 0.45, 1.0] } else { [0.35, 0.553, 0.45, 1.0] });
    for (cw, ch, siting) in [(2, 2, 0u8), (2, 2, 1), (2, 2, 2), (2, 1, 0)] {
        for pad in [0usize, 8] {
            let (f, e) = (subsampled(&ramp, cw, ch, pad, siting), subsampled(&edge, cw, ch, pad, siting));
            for size in [(192u32, 128u32), (150, 100), (96, 64), (60, 40), (36, 24), (230, 153), (400, 267)] {
                let got = place(&f, (w, h), size, json!({"fit": "stretch"}), |_, _| {});
                for (x, y) in [(0.15f32, 0.2f32), (0.5, 0.5), (0.8, 0.7)] {
                    let (gx, gy) = ((x * size.0 as f32) as usize, (y * size.1 as f32) as usize);
                    let (u, v) = ((gx as f32 + 0.5) / size.0 as f32, (gy as f32 + 0.5) / size.1 as f32);
                    let (g, want) = (got.at(gx, gy), [0.25 + 0.5 * u, 0.5, 0.25 + 0.5 * v]);
                    assert!(
                        (0..3).all(|k| (g[k] - want[k]).abs() < 8e-3),
                        "{cw}{ch} siting {siting} pad {pad} {size:?}: {g:?} want {want:?}"
                    );
                }
                // where red has fallen half way
                let p = place(&e, (w, h), size, json!({"fit": "stretch"}), |_, _| {});
                let row: Vec<f32> = (0..size.0 as usize).map(|x| p.at(x, size.1 as usize / 2)[0]).collect();
                let i = row.iter().position(|v| *v < 0.525).unwrap();
                let at = i as f32 - 0.5 + (row[i - 1] - 0.525) / (row[i - 1] - row[i]).max(1e-6);
                let px = size.0 as f32 / w as f32;
                // colour samples taken on the left luma column change half a pixel before the edge
                let want = (96.0 - if siting == 1 { 0.0 } else { 0.5 }) * px;
                assert!(
                    (at - want).abs() < 0.35 * px.max(1.0) + 0.1,
                    "{cw}{ch} siting {siting} pad {pad} {size:?}: the edge is at {at}, not {want}"
                );
            }
        }
    }
}
/// Video reduced from its planes is what the same picture reduced in linear light is.
#[test]
fn planes_reduce_like_light() {
    let (w, h) = (960usize, 540usize);
    for s in [Scene::Vista, Scene::Portrait, Scene::Night] {
        let pic = scene(s, w, h);
        let video = frame(&pic);
        for size in [(720u32, 405u32), (480, 270), (384, 216), (240, 135), (96, 54)] {
            let (a, b) = (pic.resampled(size.0 as usize, size.1 as usize), place(&video, (w, h), size, json!({}), |_, _| {}));
            let db = psnr(&a, &b);
            println!("PLANES {s:?} {size:?}: {db:.1} dB, {:+.2} codes, moved {:.3?}", light_offset(&a, &b), displacement(&a, &b));
            // small lamps of strong colour differ: their colour is not weighted by their light
            // Beyond eight texels per pixel there are fewer samples than texels. Small lamps of strong colour differ everywhere: their colour is not
            // weighted by their light, and texels that share a sample lose some
            let least = match s {
                Scene::Night => 28.0,
                _ if size.0 < 100 => 37.0,
                _ => 40.0,
            };
            assert!(db > least, "{s:?} {size:?}: {db:.1} dB")
        }
    }
}
/// Pictures with coverage (generators, titles, nested timelines) are averaged over the whole footprint of a pixel, and keep their edges.
#[test]
fn wide_reductions_of_pictures() {
    let mut s = Setup::new(512, 512);
    s.clip.kind = ClipKind::Generator;
    s.clip.media = 0;
    s.clip.generator = "checkerboard".into();
    let g = schemas::generator("checkerboard").unwrap();
    for (k, v) in [("a", json!([1, 1, 1, 1])), ("b", json!([0, 0, 0, 1]))] {
        s.clip.gen_params.set_json(g, k, &v, None).unwrap()
    }
    // squares of five pixels
    s.clip.gen_params.set_f(g, "size", 5.0 * 1080.0 / 512.0).unwrap();
    for zoom in [0.45f32, 0.2, 0.13] {
        let mut t = Setup::new(512, 512);
        t.clip = s.clip.clone();
        t.clip.video.set_json(schemas::clip_video(), "zoom", &json!([zoom, zoom]), None).unwrap();
        let (p, q) = t.build();
        let o = RenderOpts { transparent: true, ..opts(512, 512) };
        let pic = render_at(&p, &q, Time::ZERO, &o, &|_: &Need| None);
        let half = (512.0 * zoom * 0.5) as usize - 6;
        let inside = pic.crop(256 - half, 256 - half, 2 * half, 2 * half);
        assert!(
            (inside.mean()[0] - 0.5).abs() < 0.03 && inside.px.iter().all(|c| (c[3] - 1.0).abs() < 2e-3),
            "zoom {zoom}: {:?}",
            inside.mean()
        );
        if zoom < 0.15 {
            let d = inside.px.iter().map(|c| (c[0] - 0.5).abs()).fold(0.0, f32::max);
            assert!(d < 0.25, "zoom {zoom}: patterns of {d}");
        }
        for c in &pic.px {
            assert!(c[3] >= -1e-4 && c[3] <= 1.001 && (0..3).all(|k| c[k] <= c[3] * 1.16 + 1e-3), "zoom {zoom}: {c:?}");
        }
    }
}
/// What a plain picture must agree with the reference in, on every scene and size: where it lies, how much light it has, and its detail.
/// The limits are what the renderer measures against an independent reference, and the test below plants errors that they must still see: a limit
/// is never lowered without that measurement.
fn judged(want: &Pic, got: &Pic, detail: f64, lamps: bool) -> Result<(f64, f64, f64), String> {
    let (dx, dy) = displacement(want, got);
    let (light, db) = (light_offset(want, got), psnr(want, got));
    let moved = dx.hypot(dy);
    let mut bad = vec![];
    if moved > 0.1 {
        bad.push(format!("moved by {dx:.3}, {dy:.3} px"))
    }
    // small lamps lose or gain light where two texels share a sample, and their colour is not weighted by their light
    if light.abs() > if lamps { 1.0 } else { 0.3 } {
        bad.push(format!("{light:+.2} codes of light"))
    }
    let offset = median_offset(want, got);
    if offset.abs() > 0.4 {
        bad.push(format!("offset of {offset:+.2} codes"))
    }
    if db < detail {
        bad.push(format!("{db:.1} dB"))
    }
    if bad.is_empty() { Ok((moved, light, db)) } else { Err(bad.join(", ")) }
}
/// Waves whose reduced values are known without any kernel: what is reduced lies where it must, in both directions, to a hundredth of a pixel.
#[test]
fn reductions_lie_where_they_must() {
    let (w, h) = (1152usize, 648usize);
    for (fx, fy) in [(1.0 / 23.0, 0.0), (0.0, 1.0 / 23.0), (1.0 / 31.0, 1.0 / 27.0)] {
        let wave = |x: f32, y: f32| 0.5 + 0.3 * (std::f32::consts::TAU * (x * fx as f32 + y * fy as f32)).sin();
        let pic = Pic::from_fn(w, h, |_, _, x, y| {
            let v = wave(x as f32 + 0.5, y as f32 + 0.5);
            [v, v, v, 1.0]
        });
        for (kind, f) in [("video", frame(&pic)), ("picture", frame_rgba(&pic))] {
            for (pw, ph) in [(864u32, 486u32), (576, 324), (384, 216), (288, 162)] {
                let r = w as f32 / pw as f32;
                let truth = Pic::from_fn(pw as usize, ph as usize, |_, _, x, y| {
                    let v = wave((x as f32 + 0.5) * r, (y as f32 + 0.5) * r);
                    [v, v, v, 1.0]
                });
                let got = place(&f, (w, h), (pw, ph), json!({}), |_, _| {});
                let book = pic.resampled(pw as usize, ph as usize);
                let (d, b) = (displacement(&truth, &got), displacement(&truth, &book));
                println!("PHASE {fx:.3},{fy:.3} {kind} {pw}x{ph}: renderer {:.4},{:.4} book {:.4},{:.4}", d.0, d.1, b.0, b.1);
                // a wave says nothing about the direction it does not go in
                let along = |v: (f64, f64)| {
                    if fx == 0.0 {
                        v.1.abs()
                    } else if fy == 0.0 {
                        v.0.abs()
                    } else {
                        v.0.hypot(v.1)
                    }
                };
                assert!(along(d) < 0.01 && along(b) < 0.01, "{kind} {pw}x{ph}: {d:?}, reference {b:?}");
            }
        }
    }
}
/// Plain reductions against the independent reference (`Pic::resampled`), planes of video and pictures with a colour of their own per texel.
#[test]
fn reductions_are_what_the_book_says() {
    let (w, h) = (1152usize, 648usize);
    let mut bad = vec![];
    for (sc, detail) in [(Scene::Vista, 42.0), (Scene::Portrait, 44.0), (Scene::Night, 33.0)] {
        let pic = scene(sc, w, h);
        for (kind, f) in [("video", frame(&pic)), ("picture", frame_rgba(&pic))] {
            for (pw, ph) in [(864u32, 486u32), (576, 324), (384, 216)] {
                let (want, got) = (pic.resampled(pw as usize, ph as usize), place(&f, (w, h), (pw, ph), json!({}), |_, _| {}));
                match judged(&want, &got, detail, sc == Scene::Night) {
                    Ok((m, l, d)) => println!(
                        "READS {sc:?} {kind} {pw}x{ph}: {d:.1} dB, {l:+.2} codes of light, offset {:+.2}, moved {m:.3} px",
                        median_offset(&want, &got)
                    ),
                    Err(e) => bad.push(format!("{sc:?} {kind} {pw}x{ph}: {e}")),
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The judgement notices what it should: a code too much, a quarter of a pixel, and not what the renderer does.
#[test]
fn planted_errors_are_noticed() {
    let (w, h) = (1152usize, 648usize);
    for (sc, detail) in [(Scene::Vista, 42.0), (Scene::Portrait, 44.0), (Scene::Night, 33.0)] {
        let pic = scene(sc, w, h);
        for (pw, ph) in [(864u32, 486u32), (576, 324), (384, 216)] {
            let want = pic.resampled(pw as usize, ph as usize);
            let got = place(&frame(&pic), (w, h), (pw, ph), json!({}), |_, _| {});
            let plus = |d: f32| Pic::from_fn(got.w, got.h, |_, _, x, y| got.at(x as usize, y as usize).map(|v| v + d));
            assert!(judged(&want, &got, detail, sc == Scene::Night).is_ok(), "{sc:?} {pw}x{ph}: the renderer itself");
            for d in [1.0f32, -1.0] {
                let e = judged(&want, &plus(d / 255.0), 0.0, sc == Scene::Night);
                assert!(e.as_ref().is_err_and(|e| e.contains("offset")), "{sc:?} {pw}x{ph}: {d:+} code passes: {e:?}");
            }
            for (dx, dy) in [(0.25, 0.0), (0.0, 0.25), (-0.25, 0.0)] {
                let e = judged(&want, &got.displaced(dx, dy), 0.0, sc == Scene::Night);
                assert!(e.as_ref().is_err_and(|e| e.contains("moved")), "{sc:?} {pw}x{ph}: {dx},{dy} px passes: {e:?}");
            }
        }
    }
}
/// Fine texture keeps its light when a zoom crosses 1:1, on either side, and there is no step where the interpolation changes. Both sides are judged
/// against the light of the picture itself: no filter of the renderer is the reference.
#[test]
fn zooms_keep_the_light_of_fine_texture() {
    let n = 384usize;
    // waves of 0.3 to 0.4 cycles per pixel in four directions, 1.5 stops about middle grey
    let pic = Pic::from_fn(n, n, |_, _, x, y| {
        let (x, y) = (x as f32, y as f32);
        let w = |fx: f32, fy: f32| (std::f32::consts::TAU * (fx * x + fy * y)).cos() as f64;
        let l = 0.2 + 0.05 * (w(0.31, 0.0) + w(0.0, 0.33) + w(0.28, 0.25) + w(-0.29, 0.21));
        let v = enc(l);
        [v, v, v, 1.0]
    });
    let light = |p: &Pic| {
        // away from the rim, where the kernel reaches outside of the picture
        let (m, w) = (p.w / 8, p.w - p.w / 4);
        p.crop(m, m, w, w).px.iter().map(|c| dec(c[1])).sum::<f64>() / (w * w) as f64
    };
    let truth = light(&pic);
    let f = frame(&pic);
    let mut last: Option<f64> = None;
    let mut seen = vec![];
    for i in 0..=100 {
        // slowly about 1:1; below 0.75 the picture would not fill what is measured
        let z = 0.8f64 * 2.5f64.powf(i as f64 / 100.0);
        let z = if (z - 1.0).abs() < 1e-3 { 1.0 } else { z };
        let l = light(&place(&f, (n, n), (n as u32, n as u32), json!({"zoom": [z, z]}), |_, _| {}));
        let e = l / truth - 1.0;
        // no step of a third of a per cent between neighbouring sizes of a slow zoom
        if let Some(b) = last {
            seen.push((z, e, (e - b).abs()))
        }
        last = Some(e)
    }
    for (z, e, d) in &seen {
        println!("LIGHT {z:.3} {:+.2} % step {:.2} %", e * 100.0, d * 100.0);
    }
    let worst = seen.iter().map(|s| (s.0, s.1)).max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
    assert!(seen.iter().all(|s| s.1.abs() < 0.015), "light off by 1.5 %: {worst:?}");
    assert!(seen.iter().all(|s| s.2 < 0.004), "a step in a slow zoom: {seen:?}");
}
/// Contact sheet: reductions of hard scenes from video planes (left) and through linear light (right).
#[test]
#[ignore = "contact sheet"]
fn sheet() {
    let (w, h) = (960usize, 540usize);
    let mut sheet = Sheet::new(2, 640, 360);
    for s in [Scene::Night, Scene::Chart] {
        let pic = scene(s, w, h);
        for size in [(480u32, 270u32), (384, 216)] {
            let c = |f: &FrameRef| place(f, (w, h), size, json!({}), |_, _| {}).crop(100, 60, 160, 90);
            sheet.add(format!("video {size:?}"), &c(&frame(&pic)));
            sheet.add(format!("light {size:?}"), &c(&frame_rgba(&pic)));
        }
    }
    sheet.save("reductions");
}
