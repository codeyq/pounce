//! The viewer pass: color accuracy against f64, resampling, overlays, comparison modes, probe; contact sheet with POUNCE_SHEETS=<dir>.
mod scopes_support;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_render::scopes::{Source, signal_of_nits};
use pn_render::viewer::*;
use pn_render::*;
use scopes_support::*;

fn full(w: u32, h: u32) -> ViewerParams {
    ViewerParams::new([0.0, 0.0, w as f32, h as f32], [0.0, 0.0, w as f32, h as f32])
}
fn draw(src: &Source, still: Option<&Source>, p: &ViewerParams, w: u32, h: u32, f: Fmt) -> Image {
    let q = &gpu().main;
    let t = q.texture(w, h, f);
    let mut cmd = q.cmd("viewer");
    cmd.render("clear", &[Target::clear(&t, [0.0; 4])], |_| {});
    Viewer::new().draw(&mut cmd, q, src, still, p, &t).unwrap();
    cmd.commit().wait().unwrap();
    read_image(q, &t, "display-p3").unwrap()
}
fn lab(l: [f64; 3]) -> [f64; 3] {
    let x = Gamut::P3D65.to_xyz().apply(l);
    let w = white_xyz(D65);
    let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let v = [f(x[0] / w[0]), f(x[1] / w[1]), f(x[2] / w[2])];
    [116.0 * v[1] - 16.0, 500.0 * (v[0] - v[1]), 200.0 * (v[1] - v[2])]
}
fn delta_e(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (p, q) = (lab(a), lab(b));
    (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt()
}
fn patches() -> Vec<[f32; 3]> {
    let mut s = 7u32;
    let mut r = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (s >> 16) as f32 / 65535.0
    };
    let mut v: Vec<[f32; 3]> = (0..64).map(|i| [i as f32 / 63.0; 3]).collect();
    while v.len() < 256 {
        v.push([r(), r(), r()]);
    }
    v
}
/// 16×16 patches of 4×4 pixels.
fn patch_tex(v: &[[f32; 3]]) -> Tex {
    tex16(64, 64, |x, y| v[(y / 4 * 16 + x / 4) as usize])
}
fn at(i: &Image, k: usize) -> [f64; 3] {
    let p = i.px[(k / 16 * 4 + 2) * 64 + k % 16 * 4 + 2];
    [p[0] as f64, p[1] as f64, p[2] as f64]
}

#[test]
fn colors_match_the_f64_reference() {
    let v = patches();
    let mut worst = (0.0, String::new());
    for id in ["rec709", "rec709-g22", "srgb", "display-p3", "p3d65-g26", "rec2020", "adobe-rgb", "pq", "p3d65-pq", "hlg"] {
        let sp = space(id);
        let src = source(patch_tex(&v), id);
        for (f, headroom) in [(fmt::BGR10A2, 1.0f32), (fmt::RGBA16F, 8.0), (fmt::BGRA8, 1.0)] {
            let mut p = full(64, 64);
            p.screen.headroom = headroom;
            p.hdr = HdrPreview::Clip;
            let i = draw(&src, None, &p, 64, 64, f);
            for (k, c) in v.iter().enumerate() {
                // the texture holds half floats
                let c = c.map(|x| half::f16::from_f32(x).to_f64());
                let lin = sp.gamut.to(Gamut::P3D65).apply(display_linear(sp, 1000.0, c));
                let float = f == fmt::RGBA16F;
                let want = if float { lin } else { lin.map(|x| x.clamp(0.0, 1.0)) };
                let got = at(&i, k).map(|x| Transfer::Srgb.decode(x));
                // scale both so that HDR values are compared relative to their own brightness
                let m = want.iter().fold(1.0f64, |a, b| a.max(b.abs()));
                let d = delta_e(got.map(|x| x / m), want.map(|x| x / m));
                if d > worst.0 {
                    worst = (d, format!("{id} {f:?} patch {k} {c:?} got {got:?} want {want:?}"))
                }
                let tol = if f == fmt::BGRA8 { 1.2 } else { 0.5 };
                assert!(d < tol, "{id} {f:?} patch {k} {c:?}: dE {d:.3}, got {got:?} want {want:?}");
            }
        }
    }
    println!("worst dE {:.3} ({})", worst.0, worst.1);
}
#[test]
fn srgb_targets_and_hdr_roll_off() {
    // headless captures: rec709 code values survive exactly as sRGB of the same light
    let src = source(tex16(8, 8, |_, _| [0.2, 0.5, 0.8]), "srgb");
    let mut p = full(8, 8);
    p.screen.wide = false;
    let i = draw(&src, None, &p, 8, 8, fmt::RGBA16F);
    for (a, b) in i.px[27].iter().zip([0.2, 0.5, 0.8, 1.0]) {
        assert!((a - b).abs() < 1e-3);
    }
    // PQ on an SDR screen: monotone, black and mid tones untouched, peak reaches exactly white
    let nits: Vec<f64> = (0..64).map(|k| 1000.0 * (k as f64 / 63.0).powi(3)).collect();
    let n = nits.clone();
    let src = source(tex16(64, 1, move |x, _| [nits_to_pq(n[x as usize]) as f32; 3]), "pq");
    for headroom in [1.0f32, 2.0] {
        let mut p = full(64, 1);
        p.screen.headroom = headroom;
        let i = draw(&src, None, &p, 64, 1, fmt::RGBA16F);
        let l: Vec<f64> = i.px.iter().map(|p| Transfer::Srgb.decode(p[0] as f64)).collect();
        assert!(l.windows(2).all(|w| w[1] >= w[0] - 1e-4), "monotone");
        assert!((l[63] / headroom as f64 - 1.0).abs() < 0.02, "peak maps to the headroom: {}", l[63]);
        for (k, n) in nits.iter().enumerate() {
            if *n < 40.0 * headroom as f64 {
                assert!((l[k] - n / 203.0).abs() < 0.004 * (1.0 + n / 203.0), "{n} nit: {}", l[k]);
            }
        }
    }
}
#[test]
fn resampling_is_faithful() {
    let noise = |x: u32, y: u32| ((x * 7919 + y * 104729) % 997) as f32 / 996.0;
    let img = tex16(64, 48, move |x, y| [noise(x, y), noise(y, x), 0.5]);
    let src = source(img.clone(), "display-p3");
    let px = |i: &Image, x: u32, y: u32| i.px[(y * i.w + x) as usize];
    // 1:1 is exact, also at an offset
    let mut p = ViewerParams::new([5.0, 3.0, 64.0, 48.0], [0.0, 0.0, 80.0, 60.0]);
    let i = draw(&src, None, &p, 80, 60, fmt::RGBA16F);
    for y in 0..48 {
        for x in 0..64 {
            assert!((px(&i, x + 5, y + 3)[0] - noise(x, y)).abs() < 2e-3, "{x} {y}");
        }
    }
    assert_eq!(px(&i, 2, 2), [0.0; 4]);
    // 500 %: every source pixel is a flat block
    p = ViewerParams::new([0.0, 0.0, 320.0, 240.0], [0.0, 0.0, 320.0, 240.0]);
    let i = draw(&src, None, &p, 320, 240, fmt::RGBA16F);
    for y in (0..240).step_by(7) {
        for x in 0..320 {
            assert!((px(&i, x, y)[0] - noise(x / 5, y / 5)).abs() < 2e-3);
        }
    }
    // flat stays flat and opaque at any scale, edges included
    let flat = source(tex16(200, 150, |_, _| [0.3, 0.6, 0.9]), "display-p3");
    for (w, h) in [(37u32, 28u32), (100, 75), (163, 122), (200, 150), (260, 195), (333, 250), (900, 675)] {
        let i = draw(&flat, None, &full(w, h), w, h, fmt::RGBA16F);
        for p in &i.px {
            assert!((p[0] - 0.3).abs() < 3e-3 && (p[1] - 0.6).abs() < 3e-3 && (p[2] - 0.9).abs() < 3e-3 && p[3] > 0.999, "{w}x{h} {p:?}");
        }
    }
    // minification keeps the mean, kills what cannot be represented and does not ring
    let fine = source(tex16(400, 400, |x, y| if (x + y) % 2 == 0 { [0.9; 3] } else { [0.1; 3] }), "display-p3");
    let i = draw(&fine, None, &full(160, 160), 160, 160, fmt::RGBA16F);
    for y in 4..156 {
        for x in 4..156 {
            assert!((px(&i, x, y)[0] - 0.5).abs() < 0.03, "checker leaks through: {}", px(&i, x, y)[0]);
        }
    }
    let step = source(tex16(400, 40, |x, _| if x < 200 { [0.2; 3] } else { [0.8; 3] }), "display-p3");
    let i = draw(&step, None, &full(150, 15), 150, 15, fmt::RGBA16F);
    let row: Vec<f32> = (0..150).map(|x| px(&i, x, 7)[0]).collect();
    assert!(row.iter().all(|v| *v > 0.195 && *v < 0.805), "no halos: {row:?}");
    assert!((row[70] - 0.2).abs() < 2e-3 && (row[80] - 0.8).abs() < 2e-3, "sharp edge: {row:?}");
    // smooth gradients are reproduced when magnified
    let grad = source(tex16(32, 32, |x, _| [x as f32 / 31.0; 3]), "display-p3");
    let i = draw(&grad, None, &full(96, 96), 96, 96, fmt::RGBA16F);
    for x in 6..90 {
        let want = ((x as f32 + 0.5) / 3.0 - 0.5) / 31.0;
        assert!((px(&i, x, 48)[0] - want).abs() < 2e-3, "{x}");
    }
}
#[test]
fn zoom_clips_to_the_panel_and_the_cache_is_reused() {
    let q = &gpu().main;
    let src = source(tex16(400, 300, |x, _| [x as f32 / 399.0; 3]), "display-p3");
    let p = ViewerParams::new([-50.0, -20.0, 200.0, 150.0], [10.0, 10.0, 80.0, 60.0]);
    let i = draw(&src, None, &p, 120, 100, fmt::RGBA16F);
    for y in 0..100u32 {
        for x in 0..120u32 {
            let inside = (10..90).contains(&x) && (10..70).contains(&y);
            let c = i.px[(y * 120 + x) as usize];
            assert_eq!(c[3] > 0.99, inside, "{x} {y} {c:?}");
            if inside {
                assert!((c[0] - (x as f32 + 0.5 + 50.0) / 200.0).abs() < 4e-3);
            }
        }
    }
    // entirely outside: nothing is drawn and nothing fails
    let i = draw(&src, None, &ViewerParams::new([500.0, 0.0, 100.0, 80.0], [0.0, 0.0, 100.0, 80.0]), 100, 80, fmt::RGBA16F);
    assert!(i.px.iter().all(|p| p[3] == 0.0));
    let mut v = Viewer::new();
    let t = q.texture(120, 100, fmt::RGBA16F);
    let passes = |v: &mut Viewer| {
        let mut cmd = q.cmd("v");
        v.draw(&mut cmd, q, &src, None, &p, &t).unwrap();
        cmd.commit().wait().unwrap();
        v.resampled().unwrap().clone()
    };
    let (a, b) = (passes(&mut v), passes(&mut v));
    assert!(a.ptr_eq(&b));
    v.invalidate();
    assert!(!passes(&mut v).ptr_eq(&b));
    assert!(v.draw(&mut q.cmd("x"), q, &src, None, &ViewerParams::new([0.0; 4], [0.0; 4]), &t).is_err());
}
#[test]
fn channels_are_isolated() {
    let src = source(tex16(8, 8, |_, _| [0.2, 0.5, 0.8]), "display-p3");
    let y = pn_render::scopes::ycbcr(space("display-p3"), [0.2, 0.5, 0.8])[0] as f32;
    for (c, want) in [
        (Channel::Red, 0.2),
        (Channel::Green, 0.5),
        (Channel::Blue, 0.8),
        (Channel::Luma, y),
        (Channel::Alpha, 1.0),
        (Channel::Saturation, 0.75),
    ] {
        let mut p = full(8, 8);
        p.channel = c;
        let i = draw(&src, None, &p, 8, 8, fmt::RGBA16F);
        for k in 0..3 {
            assert!((i.px[20][k] - want).abs() < 3e-3, "{c:?} {:?}", i.px[20]);
        }
    }
}
/// The plane that is shown is that channel of the picture, everywhere: a picture whose channels run in other directions, and that is not opaque.
#[test]
fn a_shown_channel_is_that_of_the_buffer() {
    let v = |x: u32, y: u32| [x as f32 / 16.0 + 0.02, y as f32 / 16.0 + 0.02, (15 - x) as f32 / 16.0 + 0.02, (x + y) as f32 / 32.0 + 0.02];
    let px: Vec<[half::f16; 4]> = (0..16).flat_map(|y| (0..16).map(move |x| v(x, y).map(half::f16::from_f32))).collect();
    let src = source(gpu().main.texture_from(16, 16, fmt::RGBA16F, bytemuck::cast_slice(&px)), "display-p3");
    for (k, c) in [Channel::Red, Channel::Green, Channel::Blue, Channel::Alpha].into_iter().enumerate() {
        let mut p = full(16, 16);
        p.channel = c;
        let i = draw(&src, None, &p, 16, 16, fmt::RGBA16F);
        for y in 0..16 {
            for x in 0..16 {
                let (got, want) = (i.px[(y * 16 + x) as usize], v(x, y)[k]);
                assert!((0..3).all(|j| (got[j] - want).abs() < 4e-3), "{c:?} at {x} {y}: {got:?}, want {want}");
            }
        }
    }
}
#[test]
fn false_color_boundaries_are_exact() {
    let check = |id: &str, peak: f32, fc: FalseColor, value: &dyn Fn(f32) -> f32, samples: &[f32]| {
        let sp = space(id);
        let (zones, _) = fc.zones(sp, &rendering(peak));
        let s: Vec<f32> = samples.iter().map(|x| value(*x)).collect();
        let n = s.len() as u32;
        let src = Source { rendering: rendering(peak), ..source(tex16(n, 1, move |x, _| [s[x as usize]; 3]), id) };
        let mut p = full(n, 1);
        p.hdr = HdrPreview::Clip;
        let plain = draw(&src, None, &p, n, 1, fmt::RGBA16F);
        p.false_color = Some(fc);
        let i = draw(&src, None, &p, n, 1, fmt::RGBA16F);
        for (k, x) in samples.iter().enumerate() {
            let z = zones.iter().find(|z| *x >= z.lo && *x < z.hi).expect("zones cover everything");
            let want = match z.rgb {
                Some(c) => Gamut::Rec709
                    .to(Gamut::P3D65)
                    .apply(c.map(|v| Transfer::Srgb.decode(v as f64)))
                    .map(|v| Transfer::Srgb.encode(v) as f32),
                None => [plain.px[k][0], plain.px[k][1], plain.px[k][2]],
            };
            for c in 0..3 {
                assert!((i.px[k][c] - want[c]).abs() < 3e-3, "{id} {fc:?} {x}: {:?} should be {} {want:?}", i.px[k], z.en);
            }
        }
        // bands are contiguous
        assert!(
            zones.len() == 11
                && zones.windows(2).all(|w| w[0].hi == w[1].lo)
                && zones.iter().all(|z| z.hi > z.lo && !z.range.is_empty() && !z.zh.is_empty())
        );
    };
    // signal bands on both sides of every limit of C-46a, for SDR and for the PQ position
    let mut pts = vec![-0.1, 0.0, 0.002];
    for b in [2.5, 10.0, 38.0, 42.0, 52.0, 58.0, 78.0, 90.0, 99.0] {
        pts.extend([b / 100.0 - 0.001, b / 100.0 + 0.001]);
    }
    pts.push(1.0);
    check("rec709", 100.0, FalseColor::Display, &|x| x, &pts);
    check("pq", 1000.0, FalseColor::Display, &|x| x, &pts[1..]);
    // HLG: the display scale is the position on the PQ scale of the light it makes
    let pq = |pct: f32| signal_of_nits(space("hlg"), 1000.0, pq_to_nits(pct as f64)) as f32;
    let (z, _) = FalseColor::Display.zones(space("hlg"), &rendering(1000.0));
    for (pct, name) in [(0.20f32, "Dark greys"), (0.40, "Mid grey"), (0.55, "Skin"), (0.70, "Light greys")] {
        let v = pq(pct);
        let mut p = full(8, 8);
        p.hdr = HdrPreview::Clip;
        let src = Source { rendering: rendering(1000.0), ..source(tex16(8, 8, move |_, _| [v; 3]), "hlg") };
        p.false_color = Some(FalseColor::Display);
        let got = draw(&src, None, &p, 8, 8, fmt::RGBA16F).px[0];
        let zone = z.iter().find(|z| z.en == name).unwrap();
        if let Some(c) = zone.rgb {
            let want =
                Gamut::Rec709.to(Gamut::P3D65).apply(c.map(|v| Transfer::Srgb.decode(v as f64))).map(|v| Transfer::Srgb.encode(v) as f32);
            assert!((0..3).all(|i| (got[i] - want[i]).abs() < 3e-3), "{name}: {got:?} {want:?}");
        } else {
            assert!((got[0] - got[1]).abs() < 1e-3 && (got[1] - got[2]).abs() < 1e-3, "{name}: {got:?}");
        }
    }
    // light bands
    for (id, peak, white) in [("rec709", 100.0f32, 100.0), ("pq", 1000.0, 203.0), ("hlg", 1000.0, 203.0)] {
        let (z, light) = FalseColor::Stops.zones(space(id), &rendering(peak));
        assert!(light);
        let mut pts = vec![];
        for b in z.iter().map(|z| z.lo).filter(|b| *b > 2e-3 && *b < peak / white * 0.99) {
            pts.extend([b * 0.99, b * 1.01]);
        }
        check(id, peak, FalseColor::Stops, &|x| signal_of_nits(space(id), peak, (x * white) as f64) as f32, &pts);
    }
    // the rendered mid grey of the project is the grey band, one stop up is skin
    let (z, _) = FalseColor::Stops.zones(space("rec709"), &rendering(100.0));
    let d = DrtParams::new(Drt::Pounce, Gamut::Rec709, space("rec709"), 100.0);
    let find = |s: f64| {
        let l = (d.ts.fwd(0.18 * 2f64.powf(s)) / 100.0) as f32;
        z.iter().find(|z| l >= z.lo && l < z.hi).unwrap().en
    };
    assert_eq!((find(0.0), find(1.2), find(-7.0), find(5.0)), ("Mid grey", "Skin", "Clipped black", "Near white"));
    let names: Vec<String> = FalseColor::Display.zones(space("rec709"), &rendering(100.0)).0.into_iter().map(|z| z.range).collect();
    assert_eq!((names[0].as_str(), names[4].as_str(), names[10].as_str()), ("≤ 0 %", "38–42 %", "≥ 99 %"));
}
#[test]
fn warnings_and_zebra_mark_exactly_their_pixels() {
    let v = [0.0f32, 0.001, 0.01, 0.5, 0.65, 0.69, 0.95, 0.99, 0.999, 1.0, 1.2];
    let src = source(tex16(v.len() as u32 * 40, 40, move |x, _| [v[(x / 40) as usize]; 3]), "display-p3");
    let w = v.len() as u32 * 40;
    let base = draw(&src, None, &full(w, 40), w, 40, fmt::RGBA16F);
    let changed = |p: &ViewerParams| -> Vec<f32> {
        let i = draw(&src, None, p, w, 40, fmt::RGBA16F);
        (0..v.len())
            .map(|k| {
                let mut n = 0;
                for y in 0..40 {
                    for x in 0..40 {
                        let o = y * w as usize + k * 40 + x;
                        n += ((0..3).map(|c| (i.px[o][c] - base.px[o][c]).abs()).sum::<f32>() > 0.02) as u32;
                    }
                }
                n as f32 / 1600.0
            })
            .collect()
    };
    let mut p = full(w, 40);
    p.warnings = Warnings { highlights: true, shadows: true, ..Default::default() };
    let c = changed(&p);
    let want = v.map(|x| if x <= 0.0015 || x >= 0.9985 { 1.0 } else { 0.0 });
    assert_eq!(c, want.to_vec());
    let mut p = full(w, 40);
    p.zebra = Zebra { high: Some(0.95), mid: Some([0.65, 0.05]) };
    let c = changed(&p);
    for (k, x) in v.iter().enumerate() {
        let on = *x >= 0.95 || (*x - 0.65).abs() <= 0.05;
        assert!(if on { c[k] > 0.4 } else { c[k] == 0.0 }, "{x}: {}", c[k]);
    }
    // stripes: half black, half #F2F2F2, 6 points apart along the diagonal
    let flat = source(tex16(120, 120, |_, _| [0.97; 3]), "display-p3");
    for pt in [1.0f32, 2.0] {
        let mut p = full(120, 120);
        p.scale_factor = pt;
        p.zebra.high = Some(0.95);
        let i = draw(&flat, None, &p, 120, 120, fmt::RGBA16F);
        let lin = |p: &[f32; 4]| Transfer::Srgb.decode(p[0] as f64) / Transfer::Srgb.decode(242.0 / 255.0);
        let light = i.px.iter().map(lin).sum::<f64>() / i.px.len() as f64;
        assert!((light - 0.5).abs() < 0.02, "{pt}: {light}");
        let top = i.px.iter().fold(0.0f32, |a, p| a.max(p[0]));
        assert!((top - 242.0 / 255.0).abs() < 2e-3);
        let row: Vec<bool> = (0..120).map(|x| lin(&i.px[60 * 120 + x]) > 0.5).collect();
        let flips = row.windows(2).filter(|w| w[0] != w[1]).count() as f32;
        assert!((120.0 / (flips / 2.0) - 6.0 * pt * std::f32::consts::SQRT_2).abs() < 1.0, "{pt}: {flips}");
    }
    // HDR: the project peak counts as clipped, an SDR still next to it is not rolled off
    let code = |n: f64| signal_of_nits(space("pq"), 1000.0, n) as f32;
    let src = source(tex16(8, 8, move |x, _| [code(if x < 4 { 1000.0 } else { 600.0 }); 3]), "pq");
    let mut p = full(8, 8);
    p.warnings.highlights = true;
    let i = draw(&src, None, &p, 8, 8, fmt::RGBA16F);
    assert!(i.px[1][0] > 0.9 && i.px[1][1] < 0.4 && (i.px[6][0] - i.px[6][1]).abs() < 2e-3, "{:?} {:?}", i.px[1], i.px[6]);
    let sdr = source(tex16(8, 8, |_, _| [0.9; 3]), "display-p3");
    let mut p = full(8, 8);
    (p.compare, p.split_line) = (Compare::Wipe { at: [0.5, 0.5], angle: 0.0, soft: 0.0 }, false);
    let i = draw(&src, Some(&sdr), &p, 8, 8, fmt::RGBA16F);
    assert!((i.px[15][0] - 0.9).abs() < 3e-3, "{:?}", i.px[15]);
    // gamut: a P3 green inside a Rec.2020 picture is outside 709 but inside P3
    let g = Gamut::P3D65.to(Gamut::Rec2020).apply([0.05, 0.5, 0.05]).map(|x| Transfer::Gamma24.encode(x) as f32);
    let src = source(tex16(8, 8, move |_, _| g), "rec2020");
    for (gm, on) in [(Gamut::Rec709, true), (Gamut::P3D65, false), (Gamut::Rec2020, false)] {
        let mut p = full(8, 8);
        let plain = draw(&src, None, &p, 8, 8, fmt::RGBA16F).px[9];
        p.warnings.gamut = Some(gm);
        let c = draw(&src, None, &p, 8, 8, fmt::RGBA16F).px[9];
        assert_eq!((0..3).any(|k| (c[k] - plain[k]).abs() > 0.05), on, "{gm:?}");
    }
}
#[test]
fn peaking_marks_sharp_edges_only() {
    let edge = |soft: f32| move |x: u32, _: u32| [(0.5 + (x as f32 - 99.5) / soft.max(0.01)).clamp(0.15, 0.85); 3];
    let count = |f: &dyn Fn(u32, u32) -> [f32; 3], w: u32, h: u32| {
        let src = source(tex16(200, 100, f), "display-p3");
        let mut p = full(w, h);
        let a = draw(&src, None, &p, w, h, fmt::RGBA16F);
        p.peaking = Some(Peaking::default());
        let b = draw(&src, None, &p, w, h, fmt::RGBA16F);
        a.px.iter().zip(&b.px).filter(|(x, y)| (x[1] - y[1]).abs() > 0.1).count() as f32 / h as f32
    };
    // also when the picture is shown smaller than it is
    for (w, h) in [(200, 100), (100, 50), (400, 200)] {
        assert!(count(&edge(0.01), w, h) >= 1.0, "hard edge at {w}");
        assert_eq!(count(&edge(60.0), w, h), 0.0, "soft edge at {w}");
        assert_eq!(count(&|_, _| [0.5; 3], w, h), 0.0);
    }
}
#[test]
fn comparison_modes() {
    let a = source(tex16(100, 100, |_, _| [0.2; 3]), "display-p3");
    // the still has another size and another encoding of a known light
    let b = source(tex16(50, 50, |_, _| [0.5; 3]), "rec709");
    let vb = Transfer::Srgb.encode(Transfer::Gamma24.decode(0.5)) as f32;
    let show = |c: Compare| {
        let mut p = full(100, 100);
        p.compare = c;
        draw(&a, Some(&b), &p, 100, 100, fmt::RGBA16F)
    };
    let at = |i: &Image, x: u32, y: u32| i.px[(y * 100 + x) as usize][1];
    let i = show(Compare::Wipe { at: [0.3, 0.5], angle: 0.0, soft: 0.0 });
    assert!((at(&i, 10, 50) - 0.2).abs() < 3e-3 && (at(&i, 60, 50) - vb).abs() < 3e-3 && at(&i, 30, 50) > 0.6, "line drawn");
    let i = show(Compare::Wipe { at: [0.5, 0.5], angle: 90.0, soft: 0.0 });
    assert!((at(&i, 50, 20) - 0.2).abs() < 3e-3 && (at(&i, 50, 80) - vb).abs() < 3e-3);
    let i = show(Compare::Wipe { at: [0.5, 0.5], angle: 45.0, soft: 0.0 });
    assert!((at(&i, 20, 20) - 0.2).abs() < 3e-3 && (at(&i, 80, 80) - vb).abs() < 3e-3 && (at(&i, 80, 10) - 0.2).abs() < 3e-3);
    // a soft one: as far from the line as it says to both sides, as a share of the height, half of both on the line, evenly between
    for (angle, at_) in [(0.0, [0.4, 0.5]), (90.0, [0.5, 0.4])] {
        let i = show(Compare::Wipe { at: at_, angle, soft: 0.2 });
        let v = |d: i32| if angle == 0.0 { at(&i, (40 + d) as u32, 50) } else { at(&i, 50, (40 + d) as u32) };
        assert!((v(-22) - 0.2).abs() < 3e-3 && (v(21) - vb).abs() < 3e-3, "{angle}: {} {}", v(-22), v(21));
        for d in [-18, -12, -6, 6, 12, 18] {
            let t = ((d as f32 + 0.5) / 20.0 + 1.0) / 2.0;
            let want = 0.2 + (vb - 0.2) * t * t * (3.0 - 2.0 * t);
            assert!((v(d) - want).abs() < 4e-3, "{angle}: {d} from the line: {} instead of {want}", v(d));
        }
    }
    // side by side: both pictures whole, 8 points apart, nothing around them
    let i = show(Compare::SideBySide);
    assert!((at(&i, 20, 50) - 0.2).abs() < 3e-3 && (at(&i, 80, 50) - vb).abs() < 3e-3);
    assert!((at(&i, 1, 50) - 0.2).abs() < 3e-3 && (at(&i, 98, 50) - vb).abs() < 3e-3);
    for (x, y) in [(50, 50), (47, 50), (52, 50), (20, 20), (80, 80)] {
        assert_eq!(i.px[(y * 100 + x) as usize], [0.0; 4], "{x} {y}");
    }
    let ramp = source(tex16(400, 100, |x, _| [x as f32 / 399.0; 3]), "display-p3");
    let mut p = full(208, 100);
    p.compare = Compare::SideBySide;
    let i = draw(&ramp, Some(&ramp), &p, 208, 100, fmt::RGBA16F);
    for x in 0..100u32 {
        let (l, r) = (i.px[(50 * 208 + x) as usize][1], i.px[(50 * 208 + 108 + x) as usize][1]);
        let want = ((x as f32 + 0.5) * 4.0 - 0.5) / 399.0;
        assert!((l - want).abs() < 6e-3 && (r - want).abs() < 6e-3, "{x}: {l} {r} {want}");
    }
    // one of them scrolled out of view
    p.clip = [120.0, 0.0, 88.0, 100.0];
    let j = draw(&ramp, Some(&ramp), &p, 208, 100, fmt::RGBA16F);
    assert_eq!(j.px[50 * 208 + 50], [0.0; 4]);
    assert_eq!(j.px[50 * 208 + 150], i.px[50 * 208 + 150]);
    // peaking belongs to the picture on its side
    let edge = source(tex16(100, 100, |x, _| [if x < 70 { 0.2 } else { 0.8 }; 3]), "display-p3");
    let mut p = full(100, 100);
    (p.compare, p.split_line, p.peaking) = (Compare::Wipe { at: [0.5, 0.5], angle: 0.0, soft: 0.0 }, false, Some(Peaking::default()));
    assert!(draw(&a, Some(&edge), &p, 100, 100, fmt::RGBA16F).px[50 * 100 + 69][1] > 0.97);
    assert!(draw(&edge, Some(&a), &p, 100, 100, fmt::RGBA16F).px.iter().all(|p| p[1] < 0.9));
    let i = show(Compare::Checker { cell: 25.0 });
    assert!((at(&i, 10, 10) - 0.2).abs() < 3e-3 && (at(&i, 35, 10) - vb).abs() < 3e-3 && (at(&i, 35, 35) - 0.2).abs() < 3e-3);
    let i = show(Compare::Difference { gain: 2.0 });
    assert!((at(&i, 50, 50) - 2.0 * (vb - 0.2)).abs() < 5e-3, "{} {}", at(&i, 50, 50), 2.0 * (vb - 0.2));
    let i = show(Compare::Mix { amount: 0.25 });
    assert!((at(&i, 50, 50) - (0.2 + 0.25 * (vb - 0.2))).abs() < 4e-3);
    // the app draws its own wipe handle
    let mut p = full(100, 100);
    (p.compare, p.split_line) = (Compare::Wipe { at: [0.3, 0.5], angle: 0.0, soft: 0.0 }, false);
    let i = draw(&a, Some(&b), &p, 100, 100, fmt::RGBA16F);
    assert!((0..100).all(|x| at(&i, x, 50) < vb + 3e-3));
    // a picture against itself shows nothing; without a still every mode is off
    let mut p = full(100, 100);
    p.compare = Compare::Difference { gain: 8.0 };
    let i = draw(&a, Some(&a), &p, 100, 100, fmt::RGBA16F);
    assert!(i.px.iter().all(|p| p[0] < 1e-3));
    let i = draw(&a, None, &p, 100, 100, fmt::RGBA16F);
    assert!((at(&i, 50, 50) - 0.2).abs() < 3e-3);
}
/// A single picture has a shader of its own, which knows nothing of a second one. What it draws is what the shader that knows all draws of it: here
/// the picture beside a still that begins where nothing of it is seen. With everything that can lie over it, in every kind of space, at every kind of size.
#[test]
fn a_picture_alone_is_drawn_as_the_same_beside_a_still() {
    let (w, h) = (96u32, 64u32);
    // (codes from below black to above white, and not opaque)
    let px: Vec<[half::f16; 4]> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x as f32 / (w - 1) as f32, y as f32 / (h - 1) as f32)))
        .map(|(u, v)| [1.4 * u - 0.2, v, 0.5 + 0.6 * ((u * 9.0).sin() * (v * 7.0).cos()), 1.0 - 0.5 * u * v].map(half::f16::from_f32))
        .collect();
    let tex = gpu().main.texture_from(w, h, fmt::RGBA16F, bytemuck::cast_slice(&px));
    let still = source(tex16(w, h, |_, _| [0.9, 0.1, 0.3]), "rec709");
    // (red, green and blue change places)
    let mut cube = Lut::identity(8);
    cube.table.iter_mut().for_each(|v| v.rotate_left(1));
    let (size, texels) = cube.texels();
    let lut = MonitorLut(gpu().main.texture3d(size, &texels));
    type Over<'a> = (&'a str, &'a dyn Fn(&mut ViewerParams));
    let over: [Over; 12] = [
        ("nothing", &|_| {}),
        ("false colours", &|p| p.false_color = Some(FalseColor::Display)),
        ("stops", &|p| p.false_color = Some(FalseColor::Stops)),
        ("peaking", &|p| p.peaking = Some(Peaking { color: [1.0, 0.2, 0.1], sensitivity: 0.9, desaturate: true })),
        ("zebra", &|p| p.zebra = Zebra { high: Some(0.8), mid: Some([0.5, 0.1]) }),
        ("warnings", &|p| p.warnings = Warnings { highlights: true, shadows: true, gamut: Some(Gamut::Rec709), illegal: false }),
        ("illegal", &|p| p.warnings.illegal = true),
        ("a mask", &|p| p.mask = Some((2.39, 0.7))),
        ("alpha", &|p| p.alpha_checker = true),
        ("a LUT", &|p| p.lut = Some(lut.clone())),
        ("brighter than white", &|p| p.screen.headroom = 4.0),
        ("clipped", &|p| (p.hdr, p.screen.wide) = (HdrPreview::Clip, false)),
    ];
    let mut pictures = std::collections::BTreeSet::new();
    for id in ["rec709", "display-p3", "rec2020-pq", "rec2020-hlg", "slog3-sgamut3cine"] {
        let src = source(tex.clone(), id);
        assert!(id == "rec709" || src.space != space("rec709"), "{id}");
        for (what, f) in over {
            for k in [1.0, 0.4, 1.7, 4.0] {
                let (tw, th) = ((w as f32 * k) as u32, (h as f32 * k) as u32);
                let mut p = full(tw, th);
                f(&mut p);
                let beside = ViewerParams { compare: Compare::Wipe { at: [9.0, 0.5], angle: 0.0, soft: 0.0 }, ..p.clone() };
                for format in [fmt::BGR10A2, fmt::RGBA16F] {
                    let [alone, with] = [(None, &p), (Some(&still), &beside)].map(|(s, p)| draw(&src, s, p, tw, th, format).px.iter().flatten().map(|v| v.to_bits()).collect::<Vec<u32>>());
                    let apart: Vec<f32> = alone.iter().zip(&with).filter(|(a, b)| a != b).map(|(a, b)| (f32::from_bits(*a), f32::from_bits(*b))).map(|(a, b)| (a - b).abs() / a.abs().max(1.0)).collect();
                    // (both are compiled for themselves: a number of HDR, of a log or of the rim of a mask between two pixels may be rounded the other way now and then)
                    let rounded = if !["rec709", "display-p3"].contains(&id) || what == "a mask" { alone.len() / 1000 } else { 0 };
                    let most = apart.iter().copied().fold(0.0, f32::max);
                    assert!(apart.len() <= rounded && most < 1.01 / 1023.0, "{id}, {what}, {k} times as large, {format:?}: {} of {} numbers are not the same, by {most}", apart.len(), alone.len());
                    pictures.insert(alone);
                }
            }
        }
    }
    // (each of them shows something: 5 spaces, 12 things, 4 sizes, 2 formats; some show the same)
    assert!(pictures.len() > 300, "{} pictures", pictures.len());
}
#[test]
fn masks_guides_and_fit() {
    let src = source(tex16(160, 90, |_, _| [0.6; 3]), "display-p3");
    let mut p = full(160, 90);
    p.mask = Some((2.39, 1.0));
    let i = draw(&src, None, &p, 160, 90, fmt::RGBA16F);
    let r = aspect_rect(160.0 / 90.0, 2.39);
    let (y0, y1) = (r[1] * 90.0, (r[1] + r[3]) * 90.0);
    for y in 0..90 {
        let v = i.px[y * 160 + 80][1];
        let c = y as f32 + 0.5;
        if c > y0 + 1.0 && c < y1 - 1.0 {
            assert!((v - 0.6).abs() < 3e-3)
        } else if c < y0 - 1.0 || c > y1 + 1.0 {
            assert!(v < 1e-3, "{y} {v}")
        }
    }
    assert!((r[2] * 160.0 / (r[3] * 90.0) - 2.39).abs() < 1e-3);
    assert_eq!(aspect_rect(16.0 / 9.0, 1.0)[3], 1.0);
    use SafeArea::*;
    for k in [Modern, Legacy, CenterCut, Social, Thirds, Grid, Diagonals, Center] {
        for a in [16.0 / 9.0, 9.0 / 16.0, 2.39, 1.0] {
            let g = guides(k, a);
            let inside = |p: &[f32]| p.iter().all(|v| (-1e-5..=1.0 + 1e-5).contains(v));
            let ok = g.iter().all(|g| match g.shape {
                Shape::Rect(r) => r[2] > 0.0 && r[3] > 0.0 && inside(&[r[0], r[1], r[0] + r[2], r[1] + r[3]]),
                Shape::Line(l) => inside(&l),
                Shape::Cross(c) => inside(&c),
            });
            assert!(!g.is_empty() && ok, "{k:?} {a} {g:?}");
        }
    }
    // grid cells are square
    let xs: Vec<f32> =
        guides(Grid, 2.0).iter().filter_map(|g| if let Shape::Line([x, 0.0, _, 1.0]) = g.shape { Some(x) } else { None }).collect();
    let ys: Vec<f32> =
        guides(Grid, 2.0).iter().filter_map(|g| if let Shape::Line([0.0, y, 1.0, _]) = g.shape { Some(y) } else { None }).collect();
    assert!(xs.len() == 11 && ((ys[1] - ys[0]) - 2.0 * (xs[1] - xs[0])).abs() < 1e-6);
    let f = ViewerParams::fit((1920, 1080), [10.0, 20.0, 800.0, 800.0], 1.0, [0.0, 0.0]);
    assert_eq!(f, [10.0, 20.0 + (800.0 - 450.0) * 0.5, 800.0, 450.0]);
}
/// Where every guide lies, against numbers worked out by hand (play-safe-guides): fractions of the frame, for wide, vertical, square and 4:3 frames.
#[test]
fn guides_lie_where_their_names_say() {
    use SafeArea::*;
    let rects = |k: SafeArea, a: f32| -> Vec<[f32; 4]> { guides(k, a).iter().filter_map(|g| if let Shape::Rect(r) = g.shape { Some(r) } else { None }).collect() };
    let lines = |k: SafeArea, a: f32| -> Vec<[f32; 4]> { guides(k, a).iter().filter_map(|g| if let Shape::Line(r) = g.shape { Some(r) } else { None }).collect() };
    let near = |got: &[[f32; 4]], want: &[[f64; 4]], what: &str| {
        assert_eq!(got.len(), want.len(), "{what}: {got:?}");
        for (g, w) in got.iter().zip(want) {
            assert!(g.iter().zip(w).all(|(a, b)| (*a as f64 - b).abs() < 1e-5), "{what}: {g:?}, not {w:?}");
        }
    };
    let (wide, tall) = (16.0f32 / 9.0, 9.0f32 / 16.0);
    for a in [wide, tall, 1.0, 4.0 / 3.0, 2.39] {
        // SMPTE ST 2046-1: 93 % and 90 % of width and height; the older 90 % and 80 %
        near(&rects(Modern, a), &[[0.035, 0.035, 0.93, 0.93], [0.05, 0.05, 0.9, 0.9]], "modern");
        near(&rects(Legacy, a), &[[0.05, 0.05, 0.9, 0.9], [0.1, 0.1, 0.8, 0.8]], "legacy");
        assert_eq!(guides(Modern, a).iter().map(|g| g.name).collect::<Vec<_>>(), ["Action 93 %", "Title 90 %"]);
        let t = 1.0 / 3.0;
        near(&lines(Thirds, a), &[[t, 0.0, t, 1.0], [0.0, t, 1.0, t], [2.0 * t, 0.0, 2.0 * t, 1.0], [0.0, 2.0 * t, 1.0, 2.0 * t]], "thirds");
        near(&lines(Diagonals, a), &[[0.0, 0.0, 1.0, 1.0], [0.0, 1.0, 1.0, 0.0]], "diagonals");
        assert!(matches!(guides(Center, a)[..], [Guide { shape: Shape::Cross([0.5, 0.5]), .. }]));
    }
    // 4:3 in a wide frame: three quarters of the width; in a vertical one the whole width; in itself all of it
    near(&rects(CenterCut, wide), &[[0.125, 0.0, 0.75, 1.0], [0.2, 0.1, 0.6, 0.8]], "4:3 in 16:9");
    near(&rects(CenterCut, tall), &[[0.0, 0.2890625, 1.0, 0.421875], [0.1, 0.33125, 0.8, 0.3375]], "4:3 in 9:16");
    near(&rects(CenterCut, 4.0 / 3.0), &[[0.0, 0.0, 1.0, 1.0], [0.1, 0.1, 0.8, 0.8]], "4:3 in 4:3");
    // short-video apps: 6 to 86 % of the width and 12 to 78 % of the height are free of their controls
    near(&rects(Social, tall), &[[0.0, 0.0, 1.0, 1.0], [0.06, 0.12, 0.8, 0.66]], "social in 9:16");
    let w = (9.0 / 16.0) / (16.0 / 9.0);
    near(&rects(Social, wide), &[[0.5 - w / 2.0, 0.0, w, 1.0], [0.5 - w / 2.0 + 0.06 * w, 0.12, 0.8 * w, 0.66]], "social in 16:9");
    near(&rects(Social, 1.0), &[[0.21875, 0.0, 0.5625, 1.0], [0.21875 + 0.06 * 0.5625, 0.12, 0.45, 0.66]], "social in 1:1");
    // squares, twelve along the longer side, the centre on a line
    for (a, nx, ny) in [(wide, 11, 7), (tall, 7, 11), (1.0, 11, 11)] {
        let l = lines(Grid, a);
        let xs: Vec<f32> = l.iter().filter(|l| l[0] == l[2]).map(|l| l[0]).collect();
        let ys: Vec<f32> = l.iter().filter(|l| l[1] == l[3]).map(|l| l[1]).collect();
        assert!((xs.len(), ys.len()) == (nx, ny) && xs.contains(&0.5) && ys.contains(&0.5), "{a}: {xs:?} {ys:?}");
        assert!(((xs[1] - xs[0]) * a - (ys[1] - ys[0])).abs() < 1e-5, "squares");
    }
    // aspect masks: what is left of a frame
    for (frame, mask, want) in [(wide, 2.39f32, [0.0, 0.5 - (16.0 / 9.0) / 2.39 / 2.0, 1.0, (16.0 / 9.0) / 2.39]), (wide, 1.0, [0.21875, 0.0, 0.5625, 1.0]), (wide, 9.0 / 16.0, [0.5 - w / 2.0, 0.0, w, 1.0]), (tall, 1.0, [0.0, 0.21875, 1.0, 0.5625]), (1.0, 4.0 / 5.0, [0.1, 0.0, 0.8, 1.0])] {
        near(&[aspect_rect(frame, mask)], &[want], "mask");
    }
}
#[test]
fn probe_reads_every_unit() {
    let q = &gpu().main;
    let src = source(tex16(20, 10, |x, _| if x == 7 { [0.25, 0.5, 0.75] } else { [0.5; 3] }), "rec709");
    let p = probe(q, &src, 7, 3, 0).unwrap();
    assert_eq!((p.code8, p.code10), ([64, 128, 191], [256, 512, 767]));
    let l = [0.25f64, 0.5, 0.75].map(|v| Transfer::Gamma24.decode(v));
    for c in 0..3 {
        assert!(
            (p.linear[c] as f64 - l[c]).abs() < 1e-4
                && (p.nits[c] as f64 - 100.0 * l[c]).abs() < 0.01
                && (p.percent[c] - [25.0, 50.0, 75.0][c]).abs() < 0.01
        );
    }
    let y = 0.2126390 * l[0] + 0.7151687 * l[1] + 0.0721923 * l[2];
    assert!((p.luminance_nits as f64 - 100.0 * y).abs() < 0.01);
    assert!((p.hue - 210.0).abs() < 0.1 && (p.saturation - 2.0 / 3.0).abs() < 1e-3);
    // HSL: the same hue, half way between the extremes
    assert!((p.hsl[0] - 210.0).abs() < 0.1 && (p.hsl[1] - 0.5).abs() < 1e-3 && (p.hsl[2] - 0.5).abs() < 1e-3, "{:?}", p.hsl);
    // a 3×3 average of one different column
    let a = probe(q, &src, 7, 3, 1).unwrap();
    assert!((a.rgb[0] - (0.25 + 1.0) / 3.0).abs() < 1e-3 && (a.rgb[2] - (0.75 + 1.0) / 3.0).abs() < 1e-3);
    // outside positions clamp to the picture, HDR reads nits
    assert_eq!(probe(q, &src, 999, 999, 0).unwrap().x, 19);
    assert!(probe(q, &src, 0, 0, 999).is_err());
    for id in ["pq", "hlg"] {
        let code = signal_of_nits(space(id), 1000.0, 400.0) as f32;
        let p = probe(q, &source(tex16(4, 4, move |_, _| [code; 3]), id), 1, 1, 0).unwrap();
        assert!((p.luminance_nits / 400.0 - 1.0).abs() < 5e-3, "{id} {p:?}");
        let xy = p.xy.unwrap();
        assert!((xy[0] - 0.3127).abs() < 1e-3 && (xy[1] - 0.3290).abs() < 1e-3);
    }
}
#[test]
fn contact_sheet() {
    let Some(dir) = std::env::var_os("POUNCE_SHEETS").map(std::path::PathBuf::from) else { return };
    let (w, h) = (1280u32, 720u32);
    let uv = |x: u32, y: u32, w: u32, h: u32| ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
    let src = source(
        tex16(w, h, |x, y| {
            let (u, v) = uv(x, y, w, h);
            picture(u, v)
        }),
        "rec709",
    );
    let still = source(
        tex16(w, h, |x, y| {
            let (u, v) = uv(x, y, w, h);
            let c = picture(u, v);
            [(c[0] * 1.15).min(1.0), c[1], c[2] * 0.8]
        }),
        "rec709",
    );
    let (tw, th) = (480u32, 270u32);
    let mut cells = vec![];
    let mut add = |name: &str, f: &dyn Fn(&mut ViewerParams)| {
        let mut p = full(tw, th);
        p.screen.wide = false;
        f(&mut p);
        cells.push((name.to_string(), draw(&src, Some(&still), &p, tw, th, fmt::RGBA8)));
    };
    add("plain", &|_| {});
    add("mix 50 %", &|p| p.compare = Compare::Mix { amount: 0.5 });
    add("false color (display)", &|p| p.false_color = Some(FalseColor::Display));
    add("false color (stops)", &|p| p.false_color = Some(FalseColor::Stops));
    add("focus peaking", &|p| p.peaking = Some(Peaking { sensitivity: 0.35, ..Default::default() }));
    add("zebra 95 % + 70±5 %", &|p| p.zebra = Zebra { high: Some(0.95), mid: Some([0.7, 0.05]) });
    add("clip + crush warning", &|p| p.warnings = Warnings { highlights: true, shadows: true, ..Default::default() });
    add("wipe 20°", &|p| p.compare = Compare::Wipe { at: [0.5, 0.5], angle: 20.0, soft: 0.0 });
    add("side by side", &|p| p.compare = Compare::SideBySide);
    add("checker", &|p| p.compare = Compare::Checker { cell: 45.0 });
    add("difference ×6", &|p| p.compare = Compare::Difference { gain: 6.0 });
    add("mask 2.39", &|p| p.mask = Some((2.39, 0.8)));
    add("saturation", &|p| p.channel = Channel::Saturation);
    add("luma", &|p| p.channel = Channel::Luma);
    add("300 %", &|p| p.rect = ViewerParams::fit((1280, 720), [0.0, 0.0, 480.0, 270.0], 8.0, [900.0, 0.0]));
    add("1200 %", &|p| p.rect = ViewerParams::fit((1280, 720), [0.0, 0.0, 480.0, 270.0], 32.0, [4200.0, 300.0]));
    // the same code values in a Rec.2020 container: most of them leave Rec.709
    let mut p = full(tw, th);
    p.screen.wide = false;
    let wide = Source { space: space("rec2020"), ..src.clone() };
    for (name, on) in [("Rec.2020 picture", false), ("gamut warning (Rec.709)", true)] {
        p.warnings.gamut = on.then_some(Gamut::Rec709);
        cells.push((name.to_string(), draw(&wide, None, &p, tw, th, fmt::RGBA8)));
    }
    sheet(&dir.join("viewer.png"), &cells, 4);
}

// ------------------------------------------------------------------ a display nobody has
/// Primaries and gamma of a display that no table of the product knows. White is D65.
#[allow(clippy::approx_constant)] // 0.318 is a chromaticity
const ODD: [(f64, f64); 3] = [(0.662, 0.318), (0.283, 0.641), (0.153, 0.048)];
const ODD_GAMMA: f64 = 2.0;
/// Linear RGB of the odd display -> XYZ (D65), made from its primaries here.
fn odd_to_xyz() -> Mat3 {
    let up = |(x, y): (f64, f64)| [x / y, 1.0, (1.0 - x - y) / y];
    let (r, g, b) = (up(ODD[0]), up(ODD[1]), up(ODD[2]));
    let m = Mat3([r[0], g[0], b[0], r[1], g[1], b[1], r[2], g[2], b[2]]);
    let s = m.inverse().apply(up(D65));
    m.mul(&Mat3::diag(s[0], s[1], s[2]))
}
/// The display's ICC profile (v2, matrix and gamma), written by hand: not by the code of the product.
fn odd_profile() -> Vec<u8> {
    let s15 = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes().to_vec();
    let xyz = |v: [f64; 3]| [b"XYZ \0\0\0\0".to_vec(), s15(v[0]), s15(v[1]), s15(v[2])].concat();
    // profiles speak of a D50 white: colorants are adapted (Bradford)
    let brad = Mat3([0.8951, 0.2664, -0.1614, -0.7502, 1.7135, 0.0367, 0.0389, -0.0685, 1.0296]);
    let (d65, d50) = ([0.95047, 1.0, 1.08883], [0.9642, 1.0, 0.8249]);
    let (a, b) = (brad.apply(d65), brad.apply(d50));
    let cat = brad.inverse().mul(&Mat3::diag(b[0] / a[0], b[1] / a[1], b[2] / a[2])).mul(&brad);
    let m = cat.mul(&odd_to_xyz());
    let col = |c: usize| xyz([m.0[c], m.0[3 + c], m.0[6 + c]]);
    let mut desc = b"desc\0\0\0\0".to_vec();
    let name = b"Pounce odd display\0";
    desc.extend((name.len() as u32).to_be_bytes());
    desc.extend(name);
    desc.extend([0u8; 78]);
    let gamma = [b"curv\0\0\0\0".to_vec(), 1u32.to_be_bytes().to_vec(), ((ODD_GAMMA * 256.0).round() as u16).to_be_bytes().to_vec(), vec![0, 0]].concat();
    let mut cprt = b"text\0\0\0\0".to_vec();
    cprt.extend(b"none\0");
    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"desc", desc), (b"cprt", cprt), (b"wtpt", xyz(d50)),
        (b"rXYZ", col(0)), (b"gXYZ", col(1)), (b"bXYZ", col(2)),
        (b"rTRC", gamma.clone()), (b"gTRC", gamma.clone()), (b"bTRC", gamma),
    ];
    let (mut table, mut body) = ((tags.len() as u32).to_be_bytes().to_vec(), vec![]);
    let base = 128 + 4 + tags.len() * 12;
    for (sig, data) in &tags {
        table.extend(*sig);
        table.extend(((base + body.len()) as u32).to_be_bytes());
        table.extend((data.len() as u32).to_be_bytes());
        body.extend(data);
        while body.len() % 4 != 0 {
            body.push(0)
        }
    }
    let mut head = vec![0u8; 128];
    head[..4].copy_from_slice(&((base + body.len()) as u32).to_be_bytes());
    head[8..12].copy_from_slice(&0x0210_0000u32.to_be_bytes());
    head[12..24].copy_from_slice(b"mntrRGB XYZ ");
    head[36..40].copy_from_slice(b"acsp");
    head[68..80].copy_from_slice(&[s15(d50[0]), s15(d50[1]), s15(d50[2])].concat());
    [head, table, body].concat()
}
/// Code values of an uncompressed TIFF of 8 or 16 bits, as they stand in the file.
fn tiff(b: &[u8]) -> (usize, usize, Vec<[f64; 3]>) {
    let le = &b[..2] == b"II";
    let u16_ = |o: usize| if le { u16::from_le_bytes([b[o], b[o + 1]]) } else { u16::from_be_bytes([b[o], b[o + 1]]) };
    let u32_ = |o: usize| { let a = [b[o], b[o + 1], b[o + 2], b[o + 3]]; if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) } };
    let ifd = u32_(4) as usize;
    let mut tags: std::collections::HashMap<u16, Vec<usize>> = Default::default();
    for i in 0..u16_(ifd) as usize {
        let o = ifd + 2 + i * 12;
        let (kind, n) = (u16_(o + 2), u32_(o + 4) as usize);
        let size = if kind == 3 { 2 } else { 4 };
        if !matches!(kind, 3 | 4) { continue }
        let at = if n * size <= 4 { o + 8 } else { u32_(o + 8) as usize };
        tags.insert(u16_(o), (0..n).map(|k| if kind == 3 { u16_(at + k * 2) as usize } else { u32_(at + k * 4) as usize }).collect());
    }
    let one = |t: u16| tags[&t][0];
    let (w, h, spp) = (one(256), one(257), one(277));
    let bits = one(258);
    assert!(matches!(bits, 8 | 16) && one(259) == 1, "{bits} bit, compression {}", one(259));
    let mut raw = vec![];
    for (o, n) in tags[&273].iter().zip(&tags[&279]) {
        raw.extend(&b[*o..*o + *n])
    }
    let v = |i: usize| match (bits, le) {
        (8, _) => raw[i] as f64 / 255.0,
        (_, true) => u16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]) as f64 / 65535.0,
        _ => u16::from_be_bytes([raw[i * 2], raw[i * 2 + 1]]) as f64 / 65535.0,
    };
    (w, h, (0..w * h).map(|p| [v(p * spp), v(p * spp + 1), v(p * spp + 2)]).collect())
}
/// Patches go through the viewer, are tagged as the window's layer is (Display P3), and through the profile of a display nobody has, by
/// the system's own colour matching: what arrives there is the colour that was meant, within dE 1.
#[test]
fn patches_through_a_synthetic_display_profile() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("odd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let icc = dir.join("odd.icc");
    std::fs::write(&icc, odd_profile()).unwrap();
    let (m, v) = (odd_to_xyz(), patches());
    let inv = m.inverse();
    let lab_of = |x: [f64; 3]| {
        let w = m.apply([1.0; 3]);
        let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
        let q = [f(x[0] / w[0]), f(x[1] / w[1]), f(x[2] / w[2])];
        [116.0 * q[1] - 16.0, 500.0 * (q[0] - q[1]), 200.0 * (q[1] - q[2])]
    };
    let mut worst = (0.0f64, String::new());
    for id in ["rec709", "srgb", "display-p3", "adobe-rgb", "rec2020"] {
        let sp = space(id);
        for f in [fmt::BGR10A2, fmt::RGBA16F] {
            let mut p = full(64, 64);
            p.hdr = HdrPreview::Clip;
            let mut i = draw(&source(patch_tex(&v), id), None, &p, 64, 64, f);
            i.px.iter_mut().flatten().for_each(|x| *x = x.clamp(0.0, 1.0));
            let (a, b) = (dir.join("in.png"), dir.join("out.tiff"));
            pn_media::save_image(&a, &i, pn_media::ImageFormat::Png16, 1.0).unwrap();
            let o = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "tiff", "-m"]).arg(&icc).arg(&a).arg("--out").arg(&b).output().unwrap();
            assert!(o.status.success(), "sips: {}", String::from_utf8_lossy(&o.stderr));
            let (w, h, got) = tiff(&std::fs::read(&b).unwrap());
            assert_eq!((w, h), (64, 64));
            for (k, c) in v.iter().enumerate() {
                let c = c.map(|x| half::f16::from_f32(x).to_f64());
                // what the window can show (Display P3), then what the odd display can show
                let lin = sp.gamut.to(Gamut::P3D65).apply(display_linear(sp, 1000.0, c)).map(|x| x.clamp(0.0, 1.0));
                let want = inv.apply(Gamut::P3D65.to_xyz().apply(lin)).map(|x| x.clamp(0.0, 1.0));
                let have = got[(k / 16 * 4 + 2) * 64 + k % 16 * 4 + 2].map(|x| x.powf(ODD_GAMMA));
                let (x, y) = (lab_of(m.apply(want)), lab_of(m.apply(have)));
                let d = (0..3).map(|i| (x[i] - y[i]).powi(2)).sum::<f64>().sqrt();
                if d > worst.0 {
                    worst = (d, format!("{id} {f:?} patch {k} {c:?}: {have:?} instead of {want:?}"))
                }
            }
        }
    }
    println!("worst dE {:.3}: {}", worst.0, worst.1);
    assert!(worst.0 < 1.0, "dE {:.3}: {}", worst.0, worst.1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// cm-data-levels, "monitoring": with video levels a display gets its codes 16 to 235 for what would be its 0 to 255, every one of them, grey and in colour, also
/// above and below; with the whole range it gets them as they are. For displays of several gammas and primaries, as the system works out their codes.
#[test]
fn video_levels_are_codes_of_the_display() {
    let mut v: Vec<[f32; 3]> = (0..=255).map(|i| [i as f32 / 255.0; 3]).collect();
    let mut s = 11u32;
    let mut r = || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        (s >> 16) as f32 / 65535.0
    };
    while v.len() < 512 {
        v.push([r(), r(), r()])
    }
    let halves = [&v[..256], &v[256..]].map(patch_tex);
    let file = |n: &str| DisplayCodes::of_profile(&std::fs::read(format!("/System/Library/ColorSync/Profiles/{n}")).unwrap()).unwrap();
    for (name, d) in [("the window's own", DisplayCodes::default()), ("ITU-709.icc", file("ITU-709.icc")), ("sRGB Profile.icc", file("sRGB Profile.icc")), ("AdobeRGB1998.icc", file("AdobeRGB1998.icc")), ("Generic RGB Profile.icc", file("Generic RGB Profile.icc"))] {
        let d = std::sync::Arc::new(d);
        let light = Mat3(std::array::from_fn(|i| d.primaries()[i % 3][i / 3])).inverse();
        // what the system makes of the window's code (it lets nothing through that the display has not)
        let code = |w: [f64; 3]| -> [f64; 3] {
            let l = light.apply(w.map(|x| Transfer::Srgb.decode(x)));
            [0, 1, 2].map(|k| d.code(k, Transfer::Srgb.encode(l[k].max(0.0))))
        };
        for (n, t) in halves.iter().enumerate() {
            let src = source(t.clone(), "rec709");
            let full = draw(&src, None, &crate::full(64, 64), 64, 64, fmt::RGBA32F);
            let video = draw(&src, None, &ViewerParams { video: Some(d.clone()), ..crate::full(64, 64) }, 64, 64, fmt::RGBA32F);
            // a target of ten bits, as windows have
            let ten = draw(&src, None, &ViewerParams { video: Some(d.clone()), ..crate::full(64, 64) }, 64, 64, fmt::BGR10A2);
            for k in 0..256 {
                let (was, got) = (code(at(&full, k)), code(at(&video, k)));
                let c = v[n * 256 + k];
                for i in 0..3 {
                    let want = 16.0 + 219.0 * was[i];
                    assert!((got[i] * 255.0 - want).abs() < 0.12, "{name}: {c:?}.{i} was {:.3} of 255 and is {:.3}, not {want:.3}", was[i] * 255.0, got[i] * 255.0);
                }
                let w = at(&video, k);
                assert!((0..3).all(|i| (at(&ten, k)[i] - w[i]).abs() < 1.1 / 1023.0), "{name}: of ten bits {:?}, {w:?}", at(&ten, k));
                // on a display of BT.709 the codes of the picture are those of the display
                if name == "ITU-709.icc" && n == 0 {
                    assert!((was[0] * 255.0 - k as f64).abs() < 0.12 && (got[0] * 255.0 - (16.0 + 219.0 * k as f64 / 255.0)).abs() < 0.12, "{k}: {} and {}", was[0] * 255.0, got[0] * 255.0);
                }
            }
        }
        // what lies beyond white and black of the display goes to its ends
        let over = draw(&source(patch_tex(&[[1.4; 3], [-0.2; 3], [1.4, -0.3, 0.5]].repeat(86)[..256]), "rec709"), None, &ViewerParams { video: Some(d.clone()), ..crate::full(64, 64) }, 64, 64, fmt::RGBA32F);
        for (k, want) in [(0, [235.0; 3]), (1, [16.0; 3])] {
            let got = code(at(&over, k)).map(|x| x * 255.0);
            assert!((0..3).all(|i| (got[i] - want[i]).abs() < 0.12), "{name}: {got:?}, not {want:?}");
        }
        let got = code(at(&over, 2)).map(|x| x * 255.0);
        assert!(got.iter().all(|x| (15.88..235.12).contains(x)), "{name}: {got:?}");
    }
}
/// `play-color-accurate`, "consistent with tagged export in system players": a picture is written with the tag of its space, the system brings it to Display P3
/// (as any program of the system that follows the tag does); the viewer of the same picture has those codes, within dE 1, in every space that stills have.
#[test]
fn a_tagged_file_is_seen_as_the_viewer_shows_it() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tagged-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p3 = "/System/Library/ColorSync/Profiles/Display P3.icc";
    assert!(std::path::Path::new(p3).exists(), "the system's profile of Display P3");
    let v = patches();
    let mut worst = (0.0f64, String::new());
    for id in ["rec709", "srgb", "display-p3", "rec2020", "adobe-rgb"] {
        // (sips keeps the compression of a TIFF, which is not read here, and of eight bits makes eight bits)
        for (format, ext) in [(pn_media::ImageFormat::Png16, "png")] {
            let px = (0..64 * 64).map(|i| v[i / 64 / 4 * 16 + i % 64 / 4]).map(|c| [c[0], c[1], c[2], 1.0]).collect();
            let (a, b) = (dir.join(format!("{id}.{ext}")), dir.join("seen.tiff"));
            pn_media::save_image(&a, &Image { w: 64, h: 64, px, color_space: id.into() }, format, 1.0).unwrap();
            let o = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "tiff", "-m", p3]).arg(&a).arg("--out").arg(&b).output().unwrap();
            assert!(o.status.success(), "sips: {}", String::from_utf8_lossy(&o.stderr));
            let (w, h, seen) = tiff(&std::fs::read(&b).unwrap());
            assert_eq!((w, h), (64, 64));
            let mut p = full(64, 64);
            p.hdr = HdrPreview::Clip;
            let shown = draw(&source(patch_tex(&v), id), None, &p, 64, 64, fmt::RGBA16F);
            let space = space("display-p3");
            for k in 0..v.len() {
                let light = |c: [f64; 3]| c.map(|x| space.tf.decode(x.clamp(0.0, 1.0)));
                let d = delta_e(light(at(&shown, k)), light(seen[(k / 16 * 4 + 2) * 64 + k % 16 * 4 + 2]));
                if d > worst.0 {
                    worst = (d, format!("{id}.{ext} patch {k} {:?}", v[k]))
                }
            }
            println!("{id}.{ext}: worst so far dE {:.3}: {}", worst.0, worst.1);
        }
    }
    assert!(worst.0 < 1.0, "dE {:.3}: {}", worst.0, worst.1);
    std::fs::remove_dir_all(&dir).unwrap();
}
