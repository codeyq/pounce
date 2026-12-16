//! Camera RAW photographs and runs of pictures, from DNG files whose scene light is known.
mod common;
#[path = "common/dng.rs"]
mod dng;
use common::*;
use pn_base::*;
use pn_media::*;
use pn_model::{Decode, Develop, Numbered, RawSpace};
use std::path::PathBuf;

const W: u32 = 512;
const H: u32 = 320;
fn chart(name: &str) -> PathBuf {
    home();
    let p = dir().join(name);
    dng::write(&p, W, H, "2026:09:03 06:45:12", |x, y| dng::chart(x, y, W, H));
    p
}
fn folder(name: &str) -> PathBuf {
    home();
    let d = dir().join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Linear Rec.2020 in the middle of every patch, of a picture in `space`.
fn patches(i: &Image) -> Vec<[f64; 3]> {
    let s = pn_color::space(&i.color_space);
    let to = s.gamut.to(pn_color::Gamut::Rec2020);
    (0..8u32)
        .map(|k| {
            let (cx, cy) = ((k % 4 * 2 + 1) * i.w / 8, (k / 4 * 2 + 1) * i.h / 4);
            let mut m = [0.0; 3];
            for y in cy - 4..cy + 4 {
                for x in cx - 4..cx + 4 {
                    let p = i.px[(y * i.w + x) as usize];
                    let l = to.apply([0, 1, 2].map(|c| s.tf.decode(p[c] as f64)));
                    (0..3).for_each(|c| m[c] += l[c] / 64.0);
                }
            }
            m
        })
        .collect()
}
fn lab(v: [f64; 3]) -> [f64; 3] {
    let xyz = pn_color::Gamut::Rec2020.to_xyz().apply(v);
    let white = pn_color::Gamut::Rec2020.to_xyz().apply([1.0; 3]);
    let f = |i: usize| {
        let t: f64 = xyz[i] / white[i];
        if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 }
    };
    [116.0 * f(1) - 16.0, 500.0 * (f(0) - f(1)), 200.0 * (f(1) - f(2))]
}
fn delta(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (a, b) = (lab(a), lab(b));
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}
fn developed(p: &std::path::Path, raw: Develop) -> Image {
    let s = open_video(p, 0, OpenOptions { downscale: 0, decode: Decode { raw, ..Default::default() }, ..Default::default() }).unwrap();
    let f = s.get(0).unwrap();
    assert!(!f.concealed && f.layout == Layout::Rgba);
    let (w, h) = (f.pb.width(), f.pb.height());
    let float = raw.space == RawSpace::Linear;
    let px = f
        .pb
        .map_read(0, |b, row| {
            let one = |c: [u8; 2]| if float { half::f16::from_le_bytes(c).to_f32() } else { u16::from_le_bytes(c) as f32 / 65535.0 };
            (0..h as usize)
                .flat_map(|y| b[y * row..y * row + w as usize * 8].as_chunks::<8>().0.iter().map(move |c| std::array::from_fn(|i| one([c[i * 2], c[i * 2 + 1]]))))
                .collect::<Vec<[f32; 4]>>()
        })
        .unwrap();
    Image { w, h, px, color_space: raw.space_id() }
}
/// Flat development: nothing that depends on neighbours or on the camera's profile.
const FLAT: Develop = Develop { noise: Some(0), sharpness: Some(0), ..NONE };
const NONE: Develop =
    Develop { space: RawSpace::Intermediate, gamut: pn_model::decode::RawGamut::Auto, exposure: 0, iso: 0, kelvin: 0, tint: 0, clip_highlights: false, noise: None, sharpness: None, lens: None, reduce: 0, demosaic: pn_model::decode::Demosaic::Auto, curve_out: false, processor: pn_model::decode::RawProcessor::Pounce };

/// A DNG can hold a tone curve for who shows it: its light is the same, up to what its sensor holds above white.
#[test]
fn a_tone_curve_in_the_file_is_not_in_the_light() {
    let d = folder("curve");
    let curve: Vec<u8> = (0..=64).flat_map(|i| { let x = i as f32 / 64.0; [x, x.powf(0.55)] }).flat_map(f32::to_le_bytes).collect();
    let see = |x: u32, _: u32| [0.08 * 1.35f64.powi((x * 10 / W) as i32); 3];
    let more = |c: bool| { let mut v = vec![(50730, 10, 1, [1i32, 1].iter().flat_map(|x| x.to_le_bytes()).collect())]; if c { v.push((50940, 11, 130, curve.clone())) }; v };
    for (n, c) in [("a.dng", false), ("b.dng", true)] {
        dng::write_with(&d.join(n), W, H, "2026:09:03 06:45:12", see, more(c))
    }
    let l = ["a.dng", "b.dng"].map(|n| light(&d.join(n), &FLAT).unwrap());
    for k in 0..10 {
        let at = |i: usize| l[i].at(k * W as usize / 10 + 20, 100)[1];
        println!("{:.3} {:.3}", at(0), at(1));
        assert!((at(1) / at(0) - 1.0).abs() < 0.01, "{k}: {} {}", at(0), at(1))
    }
    assert!(l[1].at(W as usize - 20, 100)[1] > 1.5, "what is above white is there");
}
#[test]
fn facts_say_what_it_is() {
    let m = probe(&chart("facts.dng")).unwrap();
    let v = &m.video[0];
    assert!(m.is_still() && v.raw && !v.alpha);
    assert_eq!((v.width, v.height, v.frames, v.fourcc.as_str()), (W, H, 1, "RAW"));
    assert_eq!(m.color_space, "davinci-intermediate");
    assert_eq!(m.meta["camera.model"], "Synthetic DNG");
    assert_eq!(m.meta["date"], "2026:09:03 06:45:12");
    // a neutral sensor response is the white of daylight
    let k: f64 = m.meta["raw.kelvin"].parse().unwrap();
    assert!((6200.0..6800.0).contains(&k), "{k}");
    assert!(m.meta["raw.engine"].starts_with('8'), "{}", m.meta["raw.engine"]);
}
/// The scene light of the chart comes out again, in every space: within ΔE 2 of the truth.
#[test]
fn chart_is_exact_in_every_space() {
    let p = chart("chart.dng");
    let to = pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020);
    for space in [RawSpace::Intermediate, RawSpace::Nlog, RawSpace::Slog3, RawSpace::Acescct, RawSpace::Linear] {
        let got = patches(&developed(&p, Develop { space, ..FLAT }));
        for (k, g) in got.iter().enumerate() {
            let want = to.apply(dng::CHART[k]);
            let d = delta(*g, want);
            assert!(d < 1.0, "{space:?} patch {k}: {g:?} instead of {want:?}, ΔE {d:.2}");
        }
    }
}
/// Gamut and gamma apart (fmt-raw-controls): with every curve, in every gamut, the light of the chart comes out again; the code values are others; what the
/// file says it is developed into is the space that they are in.
#[test]
fn chart_is_exact_in_every_gamut_of_every_curve() {
    use pn_model::decode::RawGamut;
    let p = chart("chart-gamut.dng");
    let to = pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020);
    for space in [RawSpace::Intermediate, RawSpace::Nlog, RawSpace::Slog3, RawSpace::Acescct, RawSpace::Linear] {
        for gamut in RawGamut::ALL {
            let d = Develop { space, gamut, ..FLAT };
            let i = developed(&p, d);
            assert_eq!(probe_as(&p, &Decode { raw: d, ..Default::default() }).unwrap().color_space, i.color_space);
            let def = pn_color::find_space(&i.color_space).unwrap_or_else(|| panic!("{}", i.color_space));
            if gamut != RawGamut::Auto {
                assert_eq!(def.space.gamut, pn_color::GAMUTS.iter().find(|g| g.0 == gamut.id()).unwrap().1, "{d:?}");
            }
            assert_eq!(def.space.tf, pn_color::space(space.id()).tf, "{d:?}");
            for (k, g) in patches(&i).iter().enumerate() {
                let x = delta(*g, to.apply(dng::CHART[k]));
                assert!(x < 1.0, "{space:?} {gamut:?} patch {k}: {g:?}, ΔE {x:.2}");
            }
            // a colour has other code values in another gamut, a grey has the same ones
            if gamut != RawGamut::Auto && def.id.contains('+') {
                let own = developed(&p, Develop { space, ..FLAT });
                let far = i.px.iter().zip(&own.px).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
                assert!(far > 0.005, "{space:?} {gamut:?}: {far}");
            }
        }
    }
}
/// A stop is twice the light, before any curve; nothing that the sensor saw is cut off.
#[test]
fn exposure_is_linear() {
    let p = chart("stops.dng");
    let at = |exposure: i16| patches(&developed(&p, Develop { exposure, ..FLAT }));
    let (a, b, c) = (at(0), at(100), at(-250));
    for k in 0..8 {
        for i in 0..3 {
            assert!((b[k][i] / a[k][i] - 2.0).abs() < 0.01, "patch {k}: {} to {}", a[k][i], b[k][i]);
            assert!((c[k][i] / a[k][i] - 2f64.powf(-2.5)).abs() < 0.01, "patch {k}: {} to {}", a[k][i], c[k][i]);
        }
    }
    let high = patches(&developed(&p, Develop { exposure: 300, ..FLAT }));
    assert!((high[1][1] / a[1][1] - 8.0).abs() < 0.1, "{:?}", high[1]);
}
#[test]
fn white_balance_and_size() {
    let p = chart("wb.dng");
    let grey = |raw| patches(&developed(&p, raw))[7];
    let neutral = grey(FLAT);
    assert!((neutral[0] / neutral[2] - 1.0).abs() < 0.01);
    // telling it that the light was cold makes the picture warm, and the other way round
    let warm = grey(Develop { kelvin: 9000, ..FLAT });
    let cold = grey(Develop { kelvin: 4000, ..FLAT });
    assert!(warm[0] / warm[2] > 1.2 && cold[0] / cold[2] < 0.8, "{warm:?} {cold:?}");
    let green = grey(Develop { kelvin: 6500, tint: -400, ..FLAT });
    let magenta = grey(Develop { kelvin: 6500, tint: 400, ..FLAT });
    assert!(green[1] / green[0] > magenta[1] / magenta[0] * 1.1, "{green:?} {magenta:?}");
    for (reduce, w) in [(1, W), (2, W / 2), (4, W / 4)] {
        let i = developed(&p, Develop { reduce, ..FLAT });
        assert_eq!((i.w, i.h), (w, H / (W / w)));
        assert!(delta(patches(&i)[0], neutral.map(|x| x / 2.0)) < 1.0);
    }
}
/// Cut short anywhere, or damaged: an error in words, never a picture that is made up.
#[test]
fn damage_is_said() {
    let p = chart("whole.dng");
    let d = std::fs::read(&p).unwrap();
    let cut = dir().join("cut.dng");
    for n in [0, 4, 100, 400, d.len() / 2, d.len() - 2] {
        std::fs::write(&cut, &d[..n]).unwrap();
        let e = open_video(&cut, 0, OpenOptions::default()).and_then(|s| s.get(0)).err().unwrap_or_else(|| panic!("{n} of {} bytes gave a picture", d.len()));
        assert!(probe(&cut).is_err() && format!("{e:#}").contains("cut.dng"), "{e:#}");
    }
    std::fs::write(&cut, &d[..d.len() - 1000]).unwrap();
    let e = probe(&cut).unwrap_err();
    assert!(format!("{e:#}").contains("ends before its picture data") && MediaError::of(&e) == Some(Fault::Damaged), "{e:#}");
    std::fs::write(&cut, b"not a picture at all, but long enough to be one").unwrap();
    assert!(probe(&cut).is_err());
    assert!(probe(&dir().join("not there.dng")).is_err());
}
/// A time-lapse of RAW files: one clip, its holes said, every frame the right file.
#[test]
fn time_lapse() {
    let d = folder("lapse");
    for i in (1..=12u32).filter(|i| *i != 5) {
        // brighter by a step from picture to picture
        dng::write(&d.join(format!("DSC_{i:04}.DNG")), 512, 320, &format!("2026:09:03 06:45:{:02}", i * 4), |_, _| [0.02 * i as f64; 3]);
    }
    let first = d.join("DSC_0001.DNG");
    assert!(probe(&first).unwrap().is_still(), "photographs are photographs unless somebody says otherwise");
    let rate = FrameRate::new(30000, 1001);
    let decode = Decode { numbered: Numbered::Run, rate: Some(rate), raw: FLAT, ..Default::default() };
    let m = probe_as(&first, &decode).unwrap();
    let v = &m.video[0];
    assert_eq!((v.frames, v.rate, m.duration, m.container.as_str()), (12, rate, rate.from_frame(12), "image_sequence"));
    assert_eq!((m.meta["sequence.holes"].as_str(), m.meta["sequence.missing"].as_str(), m.start_tc), ("5", "1", Some(1)));
    let s = open_video(&first, 0, OpenOptions { downscale: 0, decode, ..Default::default() }).unwrap();
    let light = |f: &FrameRef| {
        f.pb.map_read(0, |b, row| {
            let o = 160 * row + 256 * 8;
            pn_color::space("davinci-intermediate").tf.decode(u16::from_le_bytes([b[o + 2], b[o + 3]]) as f64 / 65535.0)
        })
        .unwrap()
    };
    for i in [0, 11, 3, 4, 5, 10, 7] {
        let f = s.get(i).unwrap();
        // picture 5 is not there: the one before stands in, and says so
        let shows = if i == 4 { 4 } else { i + 1 };
        assert!((light(&f) / (0.02 * shows as f64) - 1.0).abs() < 0.02, "frame {i}: {}", light(&f));
        assert_eq!((f.concealed, f.pts), (i == 4, rate.from_frame(i)));
    }
    assert_eq!(s.damage(), [Damage { from: 4, to: 5, fault: Fault::Unreadable }]);
    // every time maps to its frame
    for i in 0..12 {
        assert_eq!(s.frame_at(rate.from_frame(i)), i);
        assert_eq!(s.frame_at(rate.from_frame(i + 1) - Time(1)), i);
    }
    // a member that makes no sense: its neighbour, told
    let victim = d.join("DSC_0009.DNG");
    let whole = std::fs::read(&victim).unwrap();
    std::fs::write(&victim, &whole[..whole.len() / 2]).unwrap();
    let s = open_video(&first, 0, OpenOptions { downscale: 0, decode, ..Default::default() }).unwrap();
    let f = s.get(8).unwrap();
    assert!(f.concealed && (light(&f) / 0.16 - 1.0).abs() < 0.02, "{}", light(&f));
    assert!(s.damage().iter().any(|x| x.from == 8 && x.fault == Fault::Damaged));
}
/// Two ways to read one file are two sources.
#[test]
fn settings_do_not_meet() {
    let p = chart("twice.dng");
    let one = |exposure| OpenOptions { downscale: 0, decode: Decode { raw: Develop { exposure, ..FLAT }, ..Default::default() }, ..Default::default() };
    let (a, b) = (open_video(&p, 0, one(0)).unwrap(), open_video(&p, 0, one(100)).unwrap());
    let px = |s: &std::sync::Arc<dyn VideoSource>| s.get(0).unwrap().pb.map_read(0, |b, _| u16::from_le_bytes([b[0], b[1]])).unwrap();
    assert_ne!(px(&a), px(&b));
    assert!(std::sync::Arc::ptr_eq(&a, &open_video(&p, 0, one(0)).unwrap()));
}
/// The engine that has read a photo develops it again, for another light and at another size: each picture is the one that a new engine makes.
#[test]
fn an_engine_that_is_kept_makes_the_same_picture() {
    let p = chart("kept.dng");
    let all = [
        NONE,
        FLAT,
        Develop { kelvin: 3200, tint: 100, ..FLAT },
        Develop { kelvin: 8000, ..FLAT },
        Develop { reduce: 2, ..FLAT },
        Develop { exposure: 100, clip_highlights: true, ..FLAT },
        Develop { noise: Some(80), sharpness: Some(90), ..NONE },
        FLAT,
        Develop { lens: Some(false), ..NONE },
        NONE,
    ];
    let anew: Vec<Image> = all.iter().map(|d| {
        pn_media::cache::clear();
        developed(&p, *d)
    }).collect();
    pn_media::cache::clear();
    for round in 0..2 {
        for (d, want) in all.iter().zip(&anew) {
            let got = developed(&p, *d);
            assert!((got.w, got.h) == (want.w, want.h) && got.px == want.px, "round {round}: {d:?}");
        }
    }
}
/// Decode of a photograph of the size of the Nikon Zf (24 MP): printed, and not slower than 2.5 s on a loaded machine.
#[test]
fn speed_of_24_megapixels() {
    home();
    let p = dir().join("zf.dng");
    dng::write(&p, 6048, 4032, "2026:09:03 06:45:12", |x, y| dng::chart(x, y, 6048, 4032));
    let s = open_video(&p, 0, OpenOptions { downscale: 0, decode: Decode { raw: NONE, ..Default::default() }, ..Default::default() }).unwrap();
    let t = std::time::Instant::now();
    s.get(0).unwrap();
    let full = t.elapsed();
    let half = Decode { raw: Develop { reduce: 4, ..NONE }, ..Default::default() };
    let s = open_video(&p, 0, OpenOptions { downscale: 0, decode: half, ..Default::default() }).unwrap();
    let t = std::time::Instant::now();
    s.get(0).unwrap();
    println!("RAW 6048 x 4032: {:.0} ms, at a quarter: {:.0} ms", full.as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3);
    assert!(full.as_secs_f64() < 2.5);
    let _ = std::fs::remove_file(&p);
}
/// Evenness of a field: how far its values are from each other.
fn spread(i: &Image) -> f64 {
    let v: Vec<f64> = (64..256u32).flat_map(|y| (64..448u32).map(move |x| (y * i.w + x) as usize)).map(|n| i.px[n][1] as f64).collect();
    let m = v.iter().sum::<f64>() / v.len() as f64;
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}
fn noise(x: u32, y: u32) -> f64 {
    let mut n = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
    n = (n ^ n >> 15).wrapping_mul(0x2c1b_3c6d);
    n ^= n >> 13;
    (n & 0xffff) as f64 / 65536.0 - 0.5
}
/// Noise reduction evens out a field, more with more of it, and leaves it as light as it was; none of it does nothing.
#[test]
fn noise_reduction_evens_out() {
    home();
    let p = dir().join("noise.dng");
    // with what the file says of its noise: variance of so much light, and of none
    let model: Vec<u8> = [2e-4f64, 6e-4].iter().flat_map(|v| v.to_le_bytes()).collect();
    dng::write_with(&p, W, H, "2026:09:03 06:45:12", |x, y| [0.2 + noise(x, y) * 0.08; 3], vec![(51041, 12, 2, model)]);
    let of = |n: u8| developed(&p, Develop { noise: Some(n), ..FLAT });
    let (a, b, c) = (of(0), of(50), of(100));
    println!("spread {} {} {}", spread(&a), spread(&b), spread(&c));
    assert!(spread(&b) < spread(&a) * 0.9 && spread(&c) < spread(&b) * 0.98, "{} {} {}", spread(&a), spread(&b), spread(&c));
    let light = |i: &Image| patches(i)[5][1];
    assert!((light(&c) / light(&a) - 1.0).abs() < 0.05, "{} {}", light(&a), light(&c));
}
/// Sharpening makes edges steeper and leaves even fields alone.
#[test]
fn sharpening_makes_edges_steeper() {
    home();
    let p = dir().join("edges.dng");
    dng::write(&p, W, H, "2026:09:03 06:45:12", |x, _| [if x / 12 % 2 == 0 { 0.1 } else { 0.3 }; 3]);
    let steep = |n: u8| {
        let i = developed(&p, Develop { sharpness: Some(n), ..FLAT });
        (100..400u32).map(|x| (i.px[(160 * i.w + x + 1) as usize][1] - i.px[(160 * i.w + x) as usize][1]).abs()).fold(0.0, f32::max)
    };
    let (a, b, c) = (steep(0), steep(50), steep(100));
    println!("steepness {a} {b} {c}");
    assert!(b > a * 1.02 && c > b * 1.01, "{a} {b} {c}");
}
/// What a DNG says about its lens is corrected; whether it can be left out is told with the file. (Profiles of lenses are in files of cameras.)
#[test]
fn lens_corrections_are_made() {
    home();
    let p = dir().join("lens.dng");
    // FixVignetteRadial: a gain of 1 + r2 / 2, r = 1 in the corners
    let data: Vec<u8> = [0.5f64, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5].iter().flat_map(|v| v.to_be_bytes()).collect();
    let list: Vec<u8> = [1u32, 3, 0x0103_0000, 0, data.len() as u32].iter().flat_map(|v| v.to_be_bytes()).chain(data).collect();
    dng::write_with(&p, W, H, "2026:09:03 06:45:12", |_, _| [0.2; 3], vec![(51022, 7, list.len() as u32, list)]);
    let at = |lens: Option<bool>, x: u32, y: u32| {
        let i = developed(&p, Develop { lens, ..FLAT });
        let s = pn_color::space(&i.color_space);
        s.tf.decode(i.px[(y * i.w + x) as usize][1] as f64)
    };
    let (on, off) = ((at(Some(true), 8, 8), at(Some(true), W / 2, H / 2)), (at(Some(false), 8, 8), at(Some(false), W / 2, H / 2)));
    println!("corner and middle, on {on:?}, off {off:?}, as the file asks {}", at(None, 8, 8));
    assert!(on.0 / on.1 > 1.3, "{on:?}");
    let choice = probe(&p).unwrap().meta["raw.lens"] == "yes";
    assert!(if choice { (off.0 / off.1 - 1.0).abs() < 0.03 } else { off == on }, "{choice}: {off:?}");
    assert_eq!(probe(&chart("plain.dng")).unwrap().meta["raw.lens"], "no");
}
/// A camera that counts fewer bytes of sensor data than it stores (DJI's Mavic 3 leaves out the ends of its rows): the photo has its last rows too.
#[test]
fn rows_that_a_file_does_not_count_are_there() {
    home();
    let p = dir().join("miscounted.dng");
    dng::write_with(&p, W, H, "2026:09:03 06:45:12", |_, _| [0.2; 3], vec![(279, 4, 1, (W * H * 2 / 100 * 95).to_le_bytes().to_vec())]);
    let i = developed(&p, FLAT);
    let s = pn_color::space(&i.color_space);
    let at = |y: u32| (i.w / 4..i.w * 3 / 4).map(|x| s.tf.decode(i.px[(y * i.w + x) as usize][1] as f64)).sum::<f64>() / (i.w / 2) as f64;
    let (middle, last) = (at(i.h / 2), [2, 6, 12].map(|k| at(i.h - k)));
    println!("{middle:.3} {last:.3?}");
    assert!(middle > 0.1 && last.iter().all(|v| (v / middle - 1.0).abs() < 0.05), "{middle} {last:?}");
    assert_eq!((i.w, i.h), (probe(&p).unwrap().video[0].width, probe(&p).unwrap().video[0].height));
}
/// What is brighter than the sensor holds: rebuilt from the colours that are not clipped, or left clipped.
#[test]
fn highlights_are_rebuilt_or_left() {
    home();
    let p = dir().join("high.dng");
    // a neutral light that clips green and blue alone
    dng::write(&p, W, H, "2026:09:03 06:45:12", |x, _| [if x < W / 2 { 1.7 } else { 0.5 }; 3]);
    let of = |clip_highlights: bool| patches(&developed(&p, Develop { clip_highlights, exposure: -100, ..FLAT }))[0];
    let (rebuilt, left) = (of(false), of(true));
    println!("rebuilt {rebuilt:?}, left {left:?}");
    let even = |v: [f64; 3]| (v[0] / v[1] - 1.0).abs();
    assert!(even(rebuilt) < even(left) * 0.8 && rebuilt[1] > left[1] * 1.05, "{rebuilt:?} {left:?}");
}
