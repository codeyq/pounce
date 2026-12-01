//! Generators: pixel-exact test signals, published reference colours, text.
mod common;
use common::*;
use pn_base::*;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

fn build(kind: &str, v: Value, w: u32, h: u32) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::new(w, h);
    let schema = schemas::generator(kind).unwrap_or_else(|| panic!("no generator '{kind}'"));
    s.clip.kind = ClipKind::Generator;
    s.clip.media = 0;
    s.clip.generator = kind.into();
    for (k, x) in v.as_object().unwrap() {
        s.clip.gen_params.set_json(schema, k, x, None).unwrap()
    }
    s.build()
}
fn shot(kind: &str, v: Value, w: u32, h: u32, t: f64, o: &RenderOpts) -> Pic {
    let (p, s) = build(kind, v, w, h);
    render_at(&p, &s, s.rate.snap_down(Time::from_secs(t)), o, &|_: &Need| None)
}
fn flat(kind: &str, v: Value, w: u32, h: u32) -> Pic {
    shot(kind, v, w, h, 1.0, &RenderOpts { transparent: true, ..opts(w, h) })
}

///  A-51: colours are mixed with their coverage, a transparent end has no colour of its own.
#[test]
fn gradients_to_transparent_keep_their_color() {
    for kind in [false, true] {
        let v = |a: Value, b: Value| json!({"color_a": a, "color_b": b, "radial": kind, "angle": 0});
        // whatever colour the transparent end is called, only white remains
        for other in [[0.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.3, 1.0, 0.0]] {
            let p = flat("gradient", v(json!([1, 1, 1, 1]), json!(other)), 128, 128);
            let mut seen = 0;
            for c in &p.px {
                assert!((0..3).all(|k| (c[k] - c[3]).abs() < 2e-3), "radial {kind}: {c:?}");
                seen += (c[3] > 0.2 && c[3] < 0.8) as u32;
            }
            assert!(seen > 500, "radial {kind}: {seen} pixels in between");
        }
        // opaque ends as before, and half covered ones
        let p = flat("gradient", v(json!([1, 0, 0, 1]), json!([0, 0, 1, 1])), 128, 128);
        assert!(p.px.iter().all(|c| (c[0] + c[2] - 1.0).abs() < 2e-3 && c[3] == 1.0));
        let p = flat("gradient", v(json!([1, 1, 1, 0.5]), json!([1, 1, 1, 0.5])), 128, 128);
        assert!(p.px.iter().all(|c| (c[0] - 0.5).abs() < 2e-3 && (c[3] - 0.5).abs() < 2e-3));
    }
}
#[test]
fn any_size_any_setting() {
    for g in schemas::GENERATORS {
        for (w, h) in [(64, 36), (333, 187), (320, 568)] {
            let low: serde_json::Map<_, _> =
                g.defs.iter().filter(|d| d.ty.comps() == 1).map(|d| (d.id.to_string(), json!(d.min))).collect();
            let high: serde_json::Map<_, _> =
                g.defs.iter().filter(|d| d.ty.comps() == 1).map(|d| (d.id.to_string(), json!(d.max))).collect();
            for v in [json!({}), Value::Object(low), Value::Object(high)] {
                let p = flat(g.id, v.clone(), w, h);
                for c in &p.px {
                    assert!(
                        c.iter().all(|x| x.is_finite()) && (0.0..=1.0).contains(&c[3]) && c[..3].iter().all(|x| *x <= c[3] * 1.1 + 0.02),
                        "{} {v}: {c:?}",
                        g.id
                    );
                }
                assert!(p.px == flat(g.id, v.clone(), w, h).px, "{} is not repeatable", g.id);
            }
        }
    }
}
#[test]
fn previews_match() {
    let (w, h) = timeline();
    for g in schemas::GENERATORS {
        let a = shot(g.id, json!({}), w, h, 1.0, &opts(w, h)).box_down(2);
        let b = shot(g.id, json!({}), w, h, 1.0, &opts(w / 2, h / 2));
        let db = psnr(&a, &b);
        println!("{:16} {db:.1} dB", g.id);
        // sharp test signals differ only where an edge falls inside a preview pixel; text is hinted by its rasterizer
        let want = match g.id {
            "smpte_bars" | "ebu_bars" | "bt2111_bars" | "palette" | "color_checker" | "countdown" | "timecode" | "timer" => 24.0,
            // what a preview cannot show fades to grey, while the reduced final picture aliases
            "zone_plate" => 18.0,
            _ => 45.0,
        };
        assert!(db > want, "{}: {db:.1} dB", g.id);
    }
}
/// EBU 100/0/75/0: eight bars of one width, the codes of 10-bit Y'CbCr of the standard.
#[test]
fn ebu_bars_have_the_codes_of_the_standard() {
    let p = flat("ebu_bars", json!({}), 1920, 1080);
    let want = [[940, 512, 512], [674, 176, 543], [581, 589, 176], [534, 253, 207], [251, 771, 817], [204, 435, 848], [111, 848, 481], [64, 512, 512]];
    for (i, w) in want.iter().enumerate() {
        let c = p.at(240 * i + 120, 500);
        // BT.709, narrow range, 10 bits
        let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let got = [64.0 + 876.0 * y, 512.0 + 896.0 * (c[2] - y) / 1.8556, 512.0 + 896.0 * (c[0] - y) / 1.5748];
        for k in 0..3 {
            assert!((got[k] - w[k] as f32).abs() <= 1.0, "bar {i}: {got:?} is not {w:?}");
        }
        // sharp at its edges
        assert!(i == 0 || p.at(240 * i - 1, 500) != p.at(240 * i, 500));
    }
}
/// BT.2111-3: every code of tables 2 to 4 where figures 1 to 3 have it, and the ramps pixel by pixel, read from frames of that signal.
#[test]
fn hdr_bars_have_the_codes_of_the_standard() {
    let shown = |signal: &str, out: &str, w: u32, h: u32| {
        let (mut p, s) = build("bt2111_bars", json!({"signal": signal}), w, h);
        std::sync::Arc::make_mut(&mut p).color.output = out.into();
        render_at(&p, &s, Time::SECOND, &RenderOpts { transparent: true, ..opts(w, h) }, &|_: &Need| None)
    };
    for (signal, out, full) in [("hlg", "hlg", false), ("pq", "pq", false), ("pq_full", "pq", true)] {
        for k in [1u32, 2] {
            let p = shown(signal, out, 1920 * k, 1080 * k);
            let code = |x: u32, y: u32| {
                let c = p.at((x * k) as usize, (y * k) as usize);
                [0, 1, 2].map(|i| (if full { c[i] * 1023.0 } else { 64.0 + 876.0 * c[i] }).round() as i32)
            };
            let white = [("hlg", 721), ("pq", 573), ("pq_full", 594)].iter().find(|w| w.0 == signal).unwrap().1;
            let (top, black, grey) = if full { (1023, 0, 409) } else { (940, 64, 414) };
            let bars = [[1, 1, 1], [1, 1, 0], [0, 1, 1], [0, 1, 0], [1, 0, 1], [1, 0, 0], [0, 0, 1]];
            let left = [240, 446, 652, 858, 1062, 1268, 1474];
            let right = [446, 652, 858, 1062, 1268, 1474, 1680];
            for (i, m) in bars.iter().enumerate() {
                for x in [left[i], right[i] - 1] {
                    assert_eq!(code(x, 45), m.map(|v| if v == 1 { top } else { black }), "{signal} {k} top {i}");
                    assert_eq!(code(x, 400), m.map(|v| if v == 1 { white } else { black }), "{signal} {k} bar {i}");
                }
            }
            assert!(code(100, 300) == [grey; 3] && code(1900, 629) == [grey; 3]);
            assert!(code(100, 631) == [white; 3] && code(1681, 700) == [white; 3] && code(239, 730) == [black; 3]);
            let steps: [i32; 13] = if full {
                [0, 0, 102, 205, 307, 409, 512, 614, 716, 818, 921, 1023, 1023]
            } else {
                [4, 64, 152, 239, 327, 414, 502, 590, 677, 765, 852, 940, 1019]
            };
            let at = [300, 460, 560, 660, 760, 870, 1000, 1100, 1200, 1300, 1400, 1500, 1600];
            for (x, v) in at.into_iter().zip(steps) {
                assert_eq!(code(x, 680), [v; 3], "{signal} {k} step at {x}");
            }
            // the ramp: where it begins and ends, and one code a pixel
            let (stand, way, first) = if full { (618, 1022, 1) } else { (559, 1014, 5) };
            assert_eq!(code(240 + stand - 1, 760), [steps[0]; 3]);
            for i in 0..way {
                for s in 0..k {
                    let c = p.at(((240 + stand + i) * k + s) as usize, (760 * k) as usize)[1];
                    let c = (if full { c * 1023.0 } else { 64.0 + 876.0 * c }).round() as i32;
                    assert_eq!(c, first + i as i32, "{signal} {k} ramp at {i}");
                }
            }
            assert_eq!(code(240 + stand + way, 760), [steps[12]; 3]);
            let low = match signal {
                "hlg" => [[713, 719, 316], [538, 709, 718], [512, 706, 296], [651, 286, 705], [639, 269, 164], [227, 147, 702]],
                "pq" => [[569, 572, 381], [485, 566, 571], [474, 565, 368], [537, 362, 564], [531, 351, 257], [318, 236, 563]],
                _ => [[589, 593, 370], [491, 586, 592], [479, 585, 355], [552, 348, 584], [545, 335, 225], [296, 201, 582]],
            };
            for (x, v) in [0, 80, 160, 1680, 1760, 1840].into_iter().zip(low) {
                assert!(code(x, 900) == v && code(x + 79, 1079) == v, "{signal} {k} at {x}: {:?} is not {v:?}", code(x, 900));
            }
            let dark = if full { [0, 19, 41] } else { [48, 80, 99] };
            for (x, v) in [(240, black), (376, dark[0]), (446, black), (514, dark[1]), (584, black), (652, dark[2]), (722, black), (960, white), (1398, black)] {
                assert_eq!(code(x, 900), [v; 3], "{signal} {k} below at {x}");
            }
        }
    }
    // in SDR it is a picture like any other: no light below black, white is white
    let p = shown("hlg", "rec709", 1920, 1080);
    assert!(p.px.iter().all(|c| c.iter().all(|v| v.is_finite())));
}
/// The colours of a palette are those it was given, each in its field; labels can be read.
#[test]
fn palettes_show_their_colors() {
    let hex = ["#1b2a41", "#c44536", "#f2e8cf", "#386641"];
    let mut v = json!({"count": 4, "labels": false});
    for (i, h) in hex.iter().enumerate() {
        v[format!("color{}", i + 1)] = json!(h)
    }
    let swatch = |h: &str| -> [f32; 3] {
        let n = u32::from_str_radix(&h[1..], 16).unwrap();
        let srgb = pn_color::space("srgb");
        let c = [16, 8, 0].map(|s| (n >> s & 255) as f64 / 255.0);
        srgb.convert(pn_color::space("rec709"), c).map(|x| x as f32)
    };
    let p = flat("palette", v.clone(), 1920, 1080);
    for (i, h) in hex.iter().enumerate() {
        for x in [480 * i + 1, 480 * i + 478] {
            let (a, b) = (p.at(x, 900), swatch(h));
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1.5 / 255.0), "{h}: {a:?} {b:?}");
        }
    }
    v["layout"] = json!("strip");
    assert_eq!(flat("palette", v.clone(), 1920, 1080).at(960, 500)[3], 0.0, "above the band the picture is seen");
    v["labels"] = json!(true);
    v["layout"] = json!("rows");
    let with = flat("palette", v, 1920, 1080);
    for i in 0..4 {
        let row: Vec<[f32; 4]> = (0..1920).map(|x| with.at(x, 270 * i + 135)).collect();
        let g = |c: &[f32; 4]| c[1];
        let (lo, hi) = row.iter().map(g).fold((1.0f32, 0.0f32), |a, v| (a.0.min(v), a.1.max(v)));
        assert!(hi - lo > 0.3, "row {i}: {lo} {hi}");
    }
}
/// The clock of a timer changes with the frame in which a second is over; counting down it ends at 0.
#[test]
fn timers_are_exact() {
    use pn_render::fx::timer_text;
    let r = FrameRate::new(25, 1);
    let at = |t: f64, down: bool, start: f64, f: usize| timer_text(t, down, start, f, r);
    assert_eq!(at(0.0, false, 0.0, 0), "0:00");
    assert_eq!(at(59.96, false, 0.0, 0), "0:59");
    assert_eq!(at(60.0, false, 0.0, 0), "1:00");
    assert_eq!(at(0.0, true, 10.0, 0), "0:10");
    assert_eq!(at(0.04, true, 10.0, 0), "0:10");
    assert_eq!(at(1.0, true, 10.0, 0), "0:09");
    assert_eq!(at(9.96, true, 10.0, 0), "0:01");
    assert_eq!(at(10.0, true, 10.0, 0), "0:00");
    assert_eq!(at(99.0, true, 10.0, 0), "0:00");
    assert_eq!((at(3661.0, false, 0.0, 1), at(61.28, false, 0.0, 2), at(7.5, false, 0.0, 3), at(1.28, false, 0.0, 4)), ("1:01:01".into(), "1:01.2".into(), "7".into(), "1.28".into()));
    assert_eq!(at(1.96, false, 0.0, 5), "0:00:01:24");
    for k in 0..2000 {
        let t = k as f64 * r.frame_dur().secs();
        assert_eq!(at(t, false, 0.0, 5), format!("0:{:02}:{:02}:{:02}", k / 1500, k / 25 % 60, k % 25));
    }
}
/// RP 219: 10-bit Y'CbCr of the standard, read back from the rendered R'G'B'.
#[test]
fn smpte_bars_have_the_codes_of_the_standard() {
    let p = flat("smpte_bars", json!({}), 1920, 1080);
    let ycc = |x: usize, y: usize| {
        let c = p.at(x, y);
        let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        [64.0 + 876.0 * l, 512.0 + 896.0 * (c[2] - l) / 1.8556, 512.0 + 896.0 * (c[0] - l) / 1.5748].map(|v| v.round() as i32)
    };
    for (x, y, want) in [
        (120, 300, [414, 512, 512]),  // 40 % grey
        (343, 300, [721, 512, 512]),  // 75 % white
        (549, 300, [674, 176, 543]),  // yellow
        (755, 300, [581, 589, 176]),  // cyan
        (960, 300, [534, 253, 207]),  // green
        (1165, 300, [251, 771, 817]), // magenta
        (1371, 300, [204, 435, 848]), // red
        (1577, 300, [111, 848, 481]), // blue
        (1800, 300, [414, 512, 512]),
        (120, 670, [754, 615, 64]),  // 100 % cyan
        (343, 670, [244, 612, 395]), // -I
        (900, 670, [721, 512, 512]),
        (1800, 670, [127, 960, 471]), // 100 % blue
        (120, 760, [877, 64, 553]),   // 100 % yellow
        (343, 760, [141, 697, 606]),  // +Q
        (1800, 760, [250, 409, 960]), // 100 % red
        (120, 1000, [195, 512, 512]), // 15 % grey
        (400, 1000, [64, 512, 512]),
        (750, 1000, [940, 512, 512]),
        (1800, 1000, [195, 512, 512]),
    ] {
        let got = ycc(x, y);
        assert!((0..3).all(|c| (got[c] - want[c]).abs() <= 1), "at {x},{y}: {got:?} want {want:?}");
    }
    // pluge: -2 %, +2 %, +4 % around black
    let mut steps: Vec<i32> = (1000..1700).map(|x| ycc(x, 1000)[0]).collect();
    steps.dedup();
    assert_eq!(steps, [64, 46, 64, 82, 64, 99, 64, 195], "pluge");
    // the ramp climbs linearly from black to white
    let row: Vec<f32> = (446..1474).map(|x| p.at(x, 760)[1]).collect();
    assert!(row.windows(2).all(|w| w[1] >= w[0]) && row[0] < 1e-3 && (row[1027] - 1.0).abs() < 1e-3, "{} {}", row[0], row[1027]);
    assert!((row[514] - 0.5).abs() < 2e-3, "{}", row[514]);
}
/// What an encoder gets: the pluge below black only when asked for, reserved codes never.
#[test]
fn sub_black_and_super_white_survive_on_request() {
    use pn_gpu::fourcc;
    use pn_media::PixelBuffer;
    let (w, h) = (1920u32, 1080u32);
    let luma = |kind: &str, levels: Levels| -> Vec<u16> {
        let (p, s) = if kind == "bars" {
            build("smpte_bars", json!({}), w, h)
        } else {
            // a ramp pushed above white
            let (p, s) = build("ramp", json!({}), w, h);
            let mut p = Project::clone(&p);
            let mut n = Node { id: 9001, inputs: vec![0], ..Default::default() };
            n.params.set_json(schemas::node(), "offset", &json!([0.2, 0.2, 0.2, 0.0]), None).unwrap();
            let id = s.id;
            p.seq_mut(id).unwrap().grade = Some(std::sync::Arc::new(Grade { nodes: vec![n], output: 9001, ..Default::default() }));
            let s = p.seq(id).unwrap().clone();
            (std::sync::Arc::new(p), s)
        };
        let plan = Plan::build(&p, &s, Time::ZERO, &opts(w, h));
        let q = &pn_gpu::gpu().main;
        let t = q.texture(w, h, pn_gpu::fmt::RGBA16F);
        let pb = PixelBuffer::new(w, h, fourcc(b"x422")).unwrap();
        let mut cmd = q.cmd("t");
        Renderer::global().render(&mut cmd, &plan, &|_: &Need| None, &t, q).unwrap();
        to_pixel_buffer(&mut cmd, &t, &pb, 1, levels, 0).unwrap();
        cmd.commit().wait().unwrap();
        let pb = pb.freeze();
        pb.map_read(0, |d, bpr| {
            (0..w as usize).map(|x| u16::from_le_bytes([d[1000 * bpr + x * 2], d[1000 * bpr + x * 2 + 1]]) >> 6).collect()
        })
        .unwrap()
    };
    let (keep, cut) = (luma("bars", Levels::VideoExtended), luma("bars", Levels::Video));
    assert!((keep[1165] as i32 - 46).abs() <= 1 && cut[1165] == 64, "{} {}", keep[1165], cut[1165]);
    assert!(keep[1300] == cut[1300] && (keep[1300] as i32 - 82).abs() <= 1);
    let (keep, cut) = (luma("ramp", Levels::VideoExtended), luma("ramp", Levels::Video));
    assert_eq!((keep[1919], cut[1919]), (1019, 940));
    assert!(keep.iter().all(|v| (4..=1019).contains(v)) && keep.windows(2).all(|v| v[1] >= v[0]));
    assert!(luma("ramp", Levels::Full)[1919] == 1023);
}
#[test]
fn colour_checker_is_within_one_delta_e() {
    use pn_color::*;
    let (w, h) = (960u32, 540u32);
    let p = flat("color_checker", json!({}), w, h);
    let s = space("rec709");
    let wp = [0.96422, 1.0, 0.82521];
    let to_lab = |rgb: [f64; 3]| -> [f64; 3] {
        let xyz = bradford(s.gamut.white(), (0.34567, 0.35850)).mul(&s.gamut.to_xyz()).apply(rgb);
        let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
        let v: [f64; 3] = std::array::from_fn(|c| f(xyz[c] / wp[c]));
        [116.0 * v[1] - 16.0, 500.0 * (v[0] - v[1]), 200.0 * (v[1] - v[2])]
    };
    for (r, lab) in fx::color_checker_patches(w, h).iter().zip(&fx::COLOR_CHECKER) {
        let c = p.at(((r[0] + r[2]) * 0.5) as usize, ((r[1] + r[3]) * 0.5) as usize);
        let got = to_lab([0, 1, 2].map(|k| s.tf.decode(c[k] as f64)));
        let e = (0..3).map(|k| (got[k] - lab[k]).powi(2)).sum::<f64>().sqrt();
        assert!(e < 1.0 || fx::lab_to_rgb(*lab, s.gamut).iter().any(|v| *v < 0.0), "{lab:?} -> {got:?}: {e:.2}");
    }
}
#[test]
fn test_signals_are_pixel_exact() {
    let (w, h) = (640u32, 360u32);
    let r = flat("ramp", json!({}), w, h);
    for x in 0..w as usize {
        let want = x as f32 / (w - 1) as f32;
        assert!((r.at(x, 77)[0] - want).abs() < 5e-4, "{x}: {} want {want}", r.at(x, 77)[0]);
    }
    let r = flat("ramp", json!({"steps": 11}), w, h);
    let mut seen: Vec<i32> = (0..w as usize).map(|x| (r.at(x, 9)[0] * 1000.0).round() as i32).collect();
    seen.dedup();
    assert_eq!(seen, (0..11).map(|i| i * 100).collect::<Vec<_>>());
    // swatches are sRGB
    let srgb = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }.powf(1.0 / 2.4) as f32;
    let s = flat("solid", json!({"color": [0.2, 0.6, 0.9, 0.5]}), w, h).at(100, 100);
    for c in 0..3 {
        assert!((s[c] - srgb([0.2, 0.6, 0.9][c]) * 0.5).abs() < 2e-3, "{s:?}");
    }
    assert!((s[3] - 0.5).abs() < 1e-3);
    // squares are 20 px and start in the middle
    let c = flat("checkerboard", json!({"size": 60, "a": [0.0, 0.0, 0.0, 1.0], "b": [1.0, 1.0, 1.0, 1.0]}), w, h);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let even = ((x as i32 - 320).div_euclid(20) + (y as i32 - 180).div_euclid(20)) % 2 == 0;
            assert!((c.at(x, y)[0] - if even { 0.0 } else { 1.0 }).abs() < 1e-3, "{x},{y}: {:?}", c.at(x, y));
        }
    }
    // lines cover what they should
    let mean = flat("grid", json!({"spacing": 120, "width": 6}), w, h).mean()[3];
    let want = 1.0 - (1.0 - 2.0 / 40.0f32).powi(2);
    assert!((mean - want).abs() < 0.003, "{mean} want {want}");
    // the zone plate's frequency at the edge: freq × half a cycle per pixel
    let z = flat("zone_plate", json!({"freq": 0.5}), w, h);
    let row: Vec<f32> = (0..w as usize).map(|x| z.at(x, 180)[0] - 0.5).collect();
    let crossings = row[w as usize - 41..].windows(2).filter(|p| p[0].signum() != p[1].signum()).count();
    assert!((17..=21).contains(&crossings), "{crossings} zero crossings in 40 px near the edge");
}
#[test]
fn text_generators_tell_the_time() {
    let (w, h) = (640u32, 360u32);
    let at = |kind: &str, t: f64| shot(kind, json!({}), w, h, t, &RenderOpts { transparent: true, ..opts(w, h) });
    // white digits on a plate near the bottom, changing with every frame
    let a = at("timecode", 1.0);
    assert!(a.crop(200, 310, 240, 40).px.iter().filter(|c| c[0] > 0.9).count() > 150, "no digits");
    assert!(a.crop(0, 0, 640, 250).px.iter().all(|c| c[3] == 0.0), "ink outside the plate");
    assert!(a.px != at("timecode", 1.0 + 1.0 / 24.0).px && a.px == at("timecode", 1.0).px);
    // ten seconds: 10 at the start, 1 at the end, one hand turn per second
    let c = |t: f64| at("countdown", t);
    assert!(c(0.0).px != c(0.5).px && c(0.5).px != c(1.5).px);
    let dark = |p: &Pic| p.crop(250, 110, 140, 140).px.iter().filter(|c| c[0] < 0.3).count();
    assert!(dark(&c(9.4)) > 700 && dark(&c(0.4)) > 700, "{} {}", dark(&c(9.4)), dark(&c(0.4)));
}
#[test]
#[ignore = "contact sheets"]
fn sheet_generators() {
    let (w, h) = (1280, 720);
    let mut s = Sheet::new(3, 480, 270);
    for g in schemas::GENERATORS {
        s.add(g.id, &shot(g.id, json!({}), w, h, 3.4, &opts(w, h)));
    }
    s.add(
        "gradient radial",
        &shot("gradient", json!({"radial": 1, "color_a": [1.0, 0.6, 0.1, 1.0], "color_b": [0.1, 0.0, 0.4, 1.0]}), w, h, 0.0, &opts(w, h)),
    );
    s.add("countdown 2", &shot("countdown", json!({}), w, h, 7.8, &opts(w, h)));
    s.add("noise", &shot("noise", json!({"contrast": 100, "scale": 40}), w, h, 7.8, &opts(w, h)));
    s.add("ramp 11", &shot("ramp", json!({"steps": 11}), w, h, 0.0, &opts(w, h)));
    println!("{}", s.save("generators").display());
}
