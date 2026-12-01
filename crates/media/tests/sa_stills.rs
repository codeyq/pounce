//! Pictures that another program wrote: their profiles, and the alpha of OpenEXR (fmt-stills, fmt-alpha).
mod common;
#[path = "common/png.rs"]
mod png;
use common::*;
use pn_media::*;
use png::*;
use std::path::PathBuf;

fn room(n: &str) -> PathBuf {
    home();
    let d = dir().join("out").join(format!("{}-sa-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Colours of sRGB that lie inside of every space here.
const COLOURS: [[f64; 3]; 12] = [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.5, 0.5, 0.5], [0.18, 0.18, 0.18], [0.8, 0.3, 0.25], [0.3, 0.75, 0.35], [0.25, 0.35, 0.85], [0.9, 0.85, 0.3], [0.3, 0.8, 0.85], [0.8, 0.35, 0.8], [0.7, 0.52, 0.42], [0.1, 0.12, 0.2]];
fn picture(p: [(f64, f64); 3], code: impl Fn(f64) -> f64 + Copy) -> Vec<[f64; 3]> {
    (0..4).flat_map(|_| COLOURS.map(|c| in_space(p, code, c))).collect()
}
/// ICC profile: one that another program embedded and that is known here leaves the values alone and names their space, in PNG and in TIFF.
#[test]
fn profiles_of_others_are_known() {
    let d = room("icc");
    let gamma = |g: f64| move |v: f64| v.max(0.0).powf(1.0 / g);
    let cases: [(&str, Vec<[f64; 3]>, &str); 3] = [("sRGB Profile", picture(SRGB, srgb_code), "srgb"), ("Display P3", picture(P3, srgb_code), "display-p3"), ("AdobeRGB1998", picture(ADOBE, gamma(563.0 / 256.0)), "adobe-rgb")];
    for (name, px, id) in cases {
        let icc = system_profile(name);
        for (ext, bytes) in [("png", png16(12, 4, &px, &icc)), ("tif", tiff16(12, 4, &px, &icc))] {
            let f = d.join(format!("{id}.{ext}"));
            std::fs::write(&f, bytes).unwrap();
            let i = load_image(&f).unwrap();
            assert_eq!((i.color_space.as_str(), probe(&f).unwrap().color_space.as_str()), (id, id), "{name} in {ext}");
            for (got, want) in i.px.iter().zip(&px) {
                assert!((0..3).all(|c| (got[c] as f64 - want[c].clamp(0.0, 1.0)).abs() < 1.0 / 65535.0), "{name} in {ext}: {got:?} for {want:?}");
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// ICC profile: an unknown one is converted: what is read is the colour that the profile means, whatever the space it is given in.
#[test]
fn an_unknown_profile_is_converted() {
    let d = room("icc-own");
    let gamma = 1.9;
    let own = picture(OWN, |v| v.max(0.0).powf(1.0 / (gamma * 256.0f64).round() * 256.0));
    let wide = |c: [f64; 3]| apply(&inverse(&romm()), apply(&to_d50(SRGB), c.map(srgb_light))).map(|v| if v < 1.0 / 512.0 { v * 16.0 } else { v.powf(1.0 / 1.8) });
    let cases = [("nobody's", own, profile(OWN, gamma, "Nobody's RGB")), ("ROMM", (0..4).flat_map(|_| COLOURS.map(wide)).collect(), system_profile("ROMM RGB"))];
    for (name, ext, bytes) in cases.iter().flat_map(|(n, px, icc)| [(n, "png", png16(12, 4, px, icc)), (n, "tif", tiff16(12, 4, px, icc))]) {
        let f = d.join(format!("own.{ext}"));
        std::fs::write(&f, bytes).unwrap();
        let i = load_image(&f).unwrap();
        assert_eq!((i.color_space.as_str(), probe(&f).unwrap().color_space.as_str()), ("srgb", "srgb"), "{name} in {ext}");
        for (n, got) in i.px.iter().enumerate() {
            let want = COLOURS[n % 12];
            assert!((0..3).all(|c| (got[c] as f64 - want[c]).abs() < 0.004), "{name} in {ext}: {got:?} for {want:?}");
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// EXR alpha is associated: the colours of a file that another program wrote are divided by it, where it is 0 they stay what they are (a light without
/// a surface), and above 1 nothing is cut.
#[test]
fn openexr_of_another_program() {
    if !have_ffmpeg() {
        return eprintln!("ffmpeg not found: skipped");
    }
    let d = room("exr");
    // straight colour, coverage
    let px: [([f32; 3], f32); 8] = [([0.5, 0.2, 0.1], 0.5), ([1.0, 1.0, 1.0], 0.25), ([0.18, 0.18, 0.18], 1.0), ([4.0, 2.0, 0.5], 0.5), ([0.3, 0.2, 0.1], 0.0), ([0.03, 0.9, 0.6], 0.125), ([0.7, 0.1, 0.9], 0.75), ([2.0, 0.0, 0.0], 1.0)];
    // planes G, B, R, A of 32-bit numbers: the values as OpenEXR stores them, colours times coverage
    let plane = |f: &dyn Fn(&([f32; 3], f32)) -> f32| -> Vec<u8> { (0..64 * 32).map(|i| f(&px[i % 64 / 8])).flat_map(f32::to_le_bytes).collect() };
    let by = |p: &([f32; 3], f32)| if p.1 > 0.0 { p.1 } else { 1.0 };
    let raw = [plane(&|p| p.0[1] * by(p)), plane(&|p| p.0[2] * by(p)), plane(&|p| p.0[0] * by(p)), plane(&|p| p.1)].concat();
    let (src, f) = (d.join("a.raw"), d.join("a.exr"));
    std::fs::write(&src, raw).unwrap();
    for format in ["half", "float"] {
        let _ = std::fs::remove_file(&f);
        run("ffmpeg", &["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gbrapf32le", "-s", "64x32", "-i", src.to_str().unwrap(), "-vf", "setsar=1", "-frames:v", "1", "-c:v", "exr", "-format", format, f.to_str().unwrap()]);
        let i = load_image(&f).unwrap();
        assert_eq!((i.w, i.h), (64, 32));
        for (n, got) in i.px.iter().enumerate() {
            let (c, a) = px[n % 64 / 8];
            assert!((got[3] - a).abs() < 1e-3, "{format}: {got:?}");
            assert!((0..3).all(|k| (got[k] - c[k]).abs() < 0.004 * c[k].max(0.1)), "{format}: {got:?} for {c:?} at {a}");
        }
        // and as a frame of a source
        let s = open_video(&f, 0, OpenOptions::default()).unwrap();
        assert!(s.info().alpha, "{format}: it has an alpha channel");
        let v = s.get(0).unwrap();
        let b = v.pb.map_read(0, |d, _| (0..4).map(|k| half::f16::from_le_bytes([d[k * 2], d[k * 2 + 1]]).to_f32()).collect::<Vec<f32>>()).unwrap();
        assert!((0..3).all(|k| (b[k] - px[0].0[k]).abs() < 0.004) && (b[3] - 0.5).abs() < 1e-3, "{format}: {b:?}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// HEIC (fmt-stills), without writing one: pictures that come with macOS, in two spaces, are read as the system reads them, to the code, in the space that
/// their profile says (a profile of no known name is converted: the same colours), and as a decoder of another program shows them (which makes the colour of
/// four points out of one in another way).
#[test]
fn heic_of_the_system_is_read() {
    let d = room("heic");
    let mut files: Vec<PathBuf> = std::fs::read_dir("/System/Library/Desktop Pictures/.thumbnails").unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "heic")).collect();
    files.sort();
    assert!(files.len() >= 4, "{files:?}");
    let mut spaces = std::collections::BTreeSet::new();
    for f in files.iter().step_by((files.len() / 10).max(1)) {
        let i = load_image(f).unwrap();
        let (a, b) = (d.join("a.png"), d.join("b.png"));
        run("sips", &["-s", "format", "png", f.to_str().unwrap(), "--out", a.to_str().unwrap()]);
        let r = load_image(&a).unwrap();
        assert_eq!((i.w, i.h), (r.w, r.h), "{}", f.display());
        assert_eq!(probe(f).unwrap().color_space, i.color_space);
        // in the codes of the file
        let own = i.color_space == r.color_space;
        assert!(own || (i.color_space.as_str(), r.color_space.as_str()) == ("srgb", "display-p3"), "{}: {} and {}", f.display(), i.color_space, r.color_space);
        let i = if own { i } else { Image { px: i.px.iter().map(|p| { let c = in_space(P3, srgb_code, [p[0] as f64, p[1] as f64, p[2] as f64]); [c[0] as f32, c[1] as f32, c[2] as f32, p[3]] }).collect(), ..i } };
        let apart = |x: &Image| {
            let v = i.px.iter().zip(&x.px).flat_map(|(p, q)| (0..3).map(move |k| (p[k] - q[k]).abs()));
            v.fold((0.0f32, 0.0f32), |(m, s), v| (m.max(v), s + v / (i.px.len() * 3) as f32))
        };
        // (colours outside of sRGB are mirrored there, which this arithmetic does not do: by the mean)
        assert!(if own { apart(&r).0 <= 1.01 / 255.0 } else { apart(&r).1 < 0.5 / 255.0 }, "{}: {:?} from the system's own", f.display(), apart(&r));
        if have_ffmpeg() {
            let _ = std::fs::remove_file(&b);
            run("ffmpeg", &["-v", "error", "-y", "-i", f.to_str().unwrap(), "-frames:v", "1", b.to_str().unwrap()]);
            let x = load_image(&b).unwrap();
            assert!((x.w, x.h) == (i.w, i.h) && apart(&x).1 < 8.0 / 255.0, "{}: {:?} from ffmpeg's", f.display(), apart(&x));
        }
        // and as a frame of a source
        let v = open_video(f, 0, OpenOptions::default()).unwrap();
        assert_eq!((v.info().width, v.info().height, v.get(0).is_ok()), (i.w, i.h, true));
        spaces.insert((own, i.color_space.clone()));
    }
    assert!(spaces.len() >= 2, "{spaces:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
