//! Animated GIF, PNG and WebP as clips: every picture, put together as the file means it, at its time; by whoever it was written.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const W: usize = 96;
const H: usize = 64;
fn work(name: &str) -> PathBuf {
    home();
    let d = dir().join("out").join(format!("{}-animated-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A box that travels over a still ground; with `clear`, what is right of the middle is not there. The next picture differs in a small part only.
fn picture(k: usize, clear: bool) -> Vec<u8> {
    let (bx, by) = (4 + (k * 7) % (W - 24), 6 + (k * 5) % (H - 24));
    (0..W * H)
        .flat_map(|i| {
            let (x, y) = (i % W, i / W);
            let inside = (bx..bx + 14).contains(&x) && (by..by + 12).contains(&y);
            let c = match (x / 24 + y / 16) % 3 {
                0 => [40, 60, 90],
                1 => [90, 40, 40],
                _ => [30, 80, 50],
            };
            match inside {
                true => [255, 220, (k * 12) as u8, 255],
                false if clear && x >= W / 2 => [0; 4],
                false => [c[0], c[1], c[2], 255],
            }
        })
        .collect()
}
/// What was decoded, straight RGBA of 8 bits; invisible pixels have no colour.
fn pixels(f: &FrameRef) -> Vec<u8> {
    let (w, h) = (f.crop[2] as usize, f.crop[3] as usize);
    let fmt = pn_gpu::fourcc_str(f.pb.format());
    let mut o = vec![0u8; w * h * 4];
    f.pb.map_read(0, |d, bpr| {
        for (i, p) in o.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            match fmt.as_str() {
                "BGRA" => {
                    let s = &d[y * bpr + x * 4..][..4];
                    p.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
                }
                "l64r" => {
                    let s = &d[y * bpr + x * 8..][..8];
                    for c in 0..4 {
                        p[c] = ((u16::from_le_bytes([s[c * 2], s[c * 2 + 1]]) as u32 + 128) / 257) as u8
                    }
                }
                x => panic!("{x}"),
            }
            if f.color.premultiplied && p[3] > 0 {
                for c in 0..3 {
                    p[c] = ((p[c] as u32 * 255 + p[3] as u32 / 2) / p[3] as u32) as u8
                }
            }
            if p[3] == 0 {
                p[..3].fill(0)
            }
        }
    })
    .unwrap();
    o
}
fn worst(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
}
fn open(p: &Path) -> Arc<dyn VideoSource> {
    open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()))
}
fn written(p: &Path, format: AnimationKind, rate: FrameRate, n: usize, clear: bool) {
    let s = AnimationSettings {
        format,
        width: W as u32,
        height: H as u32,
        rate,
        plays: 0,
        alpha: clear,
        colors: 256,
        dither: 2,
        quality: 1.0,
        replace: true,
        only: None,
    };
    let mut a = Animation::create(p, &s).unwrap();
    for k in 0..n {
        a.add(&picture(k, clear)).unwrap()
    }
    a.finish().unwrap();
}
/// Forwards, backwards and in any order, by whichever way a picture is asked for.
fn same_pictures(p: &Path, n: usize, limit: u8, want: impl Fn(usize) -> Vec<u8>) {
    let s = open(p);
    assert_eq!(s.frame_count(), n as i64, "{}", p.display());
    let order: Vec<usize> = (0..n).chain((0..n).rev()).chain((0..3 * n).map(|i| (i * 7 + 3) % n)).collect();
    for (pass, i) in order.into_iter().enumerate() {
        if pass == n || pass == 2 * n {
            pn_media::cache::clear();
        }
        let f = s.get(i as i64).unwrap_or_else(|e| panic!("{} {i}: {e:#}", p.display()));
        let d = worst(&pixels(&f), &want(i));
        assert!(d <= limit, "{} picture {i} (pass {pass}): {d}", p.display());
        assert_eq!((f.index, f.pts, f.concealed), (i as i64, s.frame_pts(i as i64), false));
        assert!(f.dur.0 > 0);
    }
}
#[test]
fn what_pounce_writes_is_a_clip_again() {
    let d = work("own");
    let rates = [FrameRate::new(24, 1), FrameRate::new(30000, 1001), FrameRate::new(25, 1), FrameRate::new(10, 1)];
    for (format, ext, limit) in [
        (AnimationKind::Gif, "gif", 3u8),
        (AnimationKind::Apng, "png", 0),
        (AnimationKind::Apng, "apng", 0),
        (AnimationKind::Webp, "webp", 0),
    ] {
        for (i, rate) in rates.into_iter().enumerate() {
            let clear = i % 2 == 1;
            let p = d.join(format!("{i}.{ext}"));
            written(&p, format, rate, 14, clear);
            let m = probe(&p).unwrap_or_else(|e| panic!("{e:#}"));
            let v = &m.video[0];
            assert!(!m.is_still(), "{ext}");
            // a few pictures in hundredths or thousandths cannot tell 29.97 from 30
            let told = v.rate;
            assert!(told == rate || ext != "png" && ext != "apng" && told == FrameRate::new(rate.nominal() as i32, 1), "{ext}: {told:?}");
            let rate = told;
            assert_eq!(
                (m.container.as_str(), v.codec.as_str(), v.width, v.height, v.frames, v.rate, v.vfr),
                ("animation", "image", W as u32, H as u32, 14, rate, false),
                "{ext} {rate:?}"
            );
            assert_eq!((m.duration, v.duration, m.meta["animation.plays"].as_str()), (rate.from_frame(14), rate.from_frame(14), "forever"));
            assert_eq!(m.color_space, "srgb");
            // GIF and WebP leave out what has not changed, which looks the same as what is not there
            assert!(v.alpha || !clear, "{ext}");
            assert!(matches!(ext, "gif" | "webp") || v.alpha == clear, "{ext}");
            same_pictures(&p, 14, limit, |k| picture(k, clear));
            // every moment has its picture, also at the very ends
            let s = open(&p);
            for k in 0..14 {
                let (a, b) = (rate.from_frame(k), rate.from_frame(k + 1) - Time(1));
                assert_eq!((s.frame_at(a), s.frame_at(b), s.frame_pts(k)), (k, k, a), "{ext}");
            }
            assert_eq!((s.frame_at(Time(-5)), s.frame_at(Time::from_secs(999.0))), (0, 13));
            assert!(s.get(14).is_err() && open_video(&p, 1, OpenOptions::default()).is_err());
            // a filmstrip shows the moment that is asked for
            let (w, h, t) = thumbnail(&p, 0, rate.from_frame(9), W as u32, H as u32, true).unwrap();
            assert_eq!((w, h), (W as u32, H as u32));
            let want = picture(9, clear);
            let off = (0..W * H)
                .map(|i| {
                    let (g, w, a) = (&t[i * 4..][..3], &want[i * 4..][..3], want[i * 4 + 3] as u32);
                    (0..3).map(|c| g[2 - c].abs_diff((w[c] as u32 * a / 255) as u8)).max().unwrap()
                })
                .max()
                .unwrap();
            assert!(off <= limit + 2, "{ext}: thumbnail {off}");
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
/// Files of others: parts that are taken away again, pictures that start from nothing, transparency. The reference is another decoder, or the
/// pictures that a lossless file was made of.
#[test]
fn what_others_write_is_a_clip() {
    let src = "testsrc2=size=160x120:rate=12:duration=2,format=rgba,colorkey=0x000000:0.05:0.0";
    let opaque = "testsrc2=size=160x120:rate=12:duration=2";
    for (name, lavfi, args, limit) in [
        (
            "others.gif",
            opaque,
            vec!["-filter_complex", "[0:v]split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=none:diff_mode=rectangle"],
            0u8,
        ),
        (
            "others-clear.gif",
            src,
            vec![
                "-filter_complex",
                "[0:v]split[a][b];[a]palettegen=reserve_transparent=1[p];[b][p]paletteuse=dither=none",
                "-gifflags",
                "+transdiff",
            ],
            0,
        ),
        ("others.png", opaque, vec!["-c:v", "apng", "-plays", "2", "-pix_fmt", "rgb24"], 0),
        ("others-clear.png", src, vec!["-c:v", "apng", "-plays", "0", "-pix_fmt", "rgba"], 0),
        ("others-gray16.png", opaque, vec!["-c:v", "apng", "-pix_fmt", "gray16be"], 1),
    ] {
        let Some(p) = make(name, |o| {
            let mut a = vec!["-v", "error", "-f", "lavfi", "-i", lavfi];
            a.extend(args.iter());
            a.extend(["-f", if name.ends_with("gif") { "gif" } else { "apng" }, o]);
            run("ffmpeg", &a);
        }) else {
            return;
        };
        let path = p.to_str().unwrap();
        let raw = run("ffmpeg", &["-v", "error", "-i", path, "-f", "rawvideo", "-pix_fmt", "rgba", "-fps_mode", "passthrough", "-"]);
        let frames: Vec<Vec<u8>> = raw
            .chunks(160 * 120 * 4)
            .map(|f| {
                let mut f = f.to_vec();
                f.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[3] == 0).for_each(|p| p[..3].fill(0));
                f
            })
            .collect();
        assert!(frames.len() == 24, "{name}: {}", frames.len());
        let m = probe(&p).unwrap();
        assert_eq!((m.video[0].frames, m.video[0].vfr, m.video[0].rate.nominal()), (24, false, 12), "{name}");
        assert!(m.video[0].alpha || !name.contains("clear"), "{name}");
        same_pictures(&p, 24, limit, |k| frames[k].clone());
    }
    // WebP: lossless against its source, lossy (a quarter of the colour, 24 dB on these hard edges) far nearer to it than to any other picture
    for (name, args) in [("others-lossless.webp", ["-lossless", "1"]), ("others-lossy.webp", ["-quality", "90"])] {
        let Some(p) = make(name, |o| {
            run(
                "ffmpeg",
                &[
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    opaque,
                    "-c:v",
                    "libwebp_anim",
                    "-pix_fmt",
                    "bgra",
                    args[0],
                    args[1],
                    "-loop",
                    "0",
                    o,
                ],
            );
        }) else {
            return;
        };
        let raw = run("ffmpeg", &["-v", "error", "-f", "lavfi", "-i", opaque, "-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
        let frames: Vec<&[u8]> = raw.chunks(160 * 120 * 4).collect();
        assert_eq!(probe(&p).unwrap().video[0].frames, 24, "{name}");
        if args[0] == "-lossless" {
            same_pictures(&p, 24, 0, |k| frames[k].to_vec());
            continue;
        }
        let s = open(&p);
        for k in (0..24).rev() {
            let got = pixels(&s.get(k as i64).unwrap());
            let e = |want: &[u8]| got.iter().zip(want).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum::<f64>() / got.len() as f64;
            let (own, other) = (e(frames[k]), e(frames[(k + 6) % 24]));
            assert!(own < 300.0 && own * 10.0 < other, "{name} {k}: {own} from its own picture, {other} from another");
        }
    }
}
/// Every picture has its own time, in any file of these.
#[test]
fn pictures_stand_as_long_as_the_file_says() {
    use pn_image::{gif, palette, webp};
    let d = work("times");
    let cs = [10u16, 50, 5, 200, 7, 100];
    let mut g = gif::Encoder::new(vec![], W as u16, H as u16, false, gif::Options { colors: 256, dither: palette::Dither::None, plays: 0 })
        .unwrap();
    let mut w = webp::Encoder::new(std::io::Cursor::new(vec![]), W as u32, H as u32, false, 1).unwrap();
    for (k, c) in cs.iter().enumerate() {
        g.add(&picture(k, false), *c).unwrap();
        w.add(&picture(k, false), *c as u32 * 10).unwrap();
    }
    std::fs::write(d.join("t.gif"), g.finish().unwrap()).unwrap();
    std::fs::write(d.join("t.webp"), w.finish().unwrap().into_inner()).unwrap();
    for name in ["t.gif", "t.webp"] {
        let p = d.join(name);
        let m = probe(&p).unwrap();
        assert!(m.video[0].vfr && m.duration == Time::from_secs(3.72), "{name}: {:?}", m.duration.secs());
        let s = open(&p);
        let mut t = 0i64;
        for (k, c) in cs.iter().enumerate() {
            let at = |cs: i64| Time::from_secs(cs as f64 / 100.0);
            let f = s.get(k as i64).unwrap();
            assert_eq!((f.pts, f.dur), (at(t), at(*c as i64)), "{name} {k}");
            assert_eq!((s.frame_at(at(t)), s.frame_at(at(t + *c as i64) - Time(1))), (k as i64, k as i64), "{name} {k}");
            t += *c as i64;
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
/// A single picture stays a still, a damaged animation shows what is whole, a file that is exchanged is another one.
#[test]
fn what_is_no_animation_or_half_of_one() {
    let d = work("half");
    for (format, ext) in [(AnimationKind::Gif, "gif"), (AnimationKind::Apng, "png"), (AnimationKind::Webp, "webp")] {
        let one = d.join(format!("one.{ext}"));
        written(&one, format, FrameRate::new(24, 1), 1, false);
        let m = probe(&one).unwrap();
        assert!(m.is_still() && m.container == "image" && open(&one).frame_count() == 1, "{ext}");
        let whole = d.join(format!("whole.{ext}"));
        written(&whole, format, FrameRate::new(24, 1), 12, false);
        let bytes = std::fs::read(&whole).unwrap();
        let cut = d.join(format!("cut.{ext}"));
        std::fs::write(&cut, &bytes[..bytes.len() * 2 / 3]).unwrap();
        if ext == "webp" {
            // the system reads no part of a WebP
            assert!(format!("{:#}", probe(&cut).unwrap_err()).contains("not a readable image"));
            continue;
        }
        let m = probe(&cut).unwrap_or_else(|e| panic!("{ext}: {e:#}"));
        let n = m.video[0].frames;
        assert!((2..12).contains(&n) && m.meta["animation.cut"] == "true", "{ext}: {n}");
        let s = open(&cut);
        for k in 0..n {
            let got = s.get(k).unwrap_or_else(|e| panic!("{ext} {k}: {e:#}"));
            assert!(worst(&pixels(&got), &picture(k as usize, false)) <= 3, "{ext} {k}");
        }
        // another file in its place
        let held = open(&whole);
        held.get(0).unwrap();
        pn_media::cache::clear();
        written(&whole, format, FrameRate::new(24, 1), 5, true);
        assert!(held.get(3).is_err(), "{ext}: an exchanged file is not read as the old one");
        assert_eq!(open(&whole).frame_count(), 5);
    }
    // a run of pictures is a run, whatever is in its files
    for k in 0..9 {
        written(&d.join(format!("run.{k:04}.png")), AnimationKind::Apng, FrameRate::new(24, 1), 3, false);
    }
    assert_eq!(probe(&d.join("run.%04d.png")).unwrap().container, "image_sequence");
    std::fs::remove_dir_all(d).unwrap();
}
/// The colours of a file are those of its profile, for every picture.
#[test]
fn profiles_count_for_animations() {
    let d = work("profile");
    let px = vec![[0.5f32, 0.2, 0.1, 1.0]; 16];
    save_image(&d.join("p3.png"), &Image { w: 4, h: 4, px, color_space: "display-p3".into() }, ImageFormat::Png8, 1.0).unwrap();
    let still = std::fs::read(d.join("p3.png")).unwrap();
    let at = still.windows(4).position(|w| w == b"iCCP").expect("the profile is in the file") - 4;
    let n = u32::from_be_bytes(still[at..at + 4].try_into().unwrap()) as usize + 12;
    let p = d.join("moving.png");
    written(&p, AnimationKind::Apng, FrameRate::new(24, 1), 6, true);
    let mut b = std::fs::read(&p).unwrap();
    // behind the header
    b.splice(33..33, still[at..at + n].iter().copied());
    std::fs::write(&p, &b).unwrap();
    let m = probe(&p).unwrap();
    assert_eq!((m.color_space.as_str(), m.video[0].frames), ("display-p3", 6), "{}", m.color_reason);
    same_pictures(&p, 6, 0, |k| picture(k, true));
    std::fs::remove_dir_all(d).unwrap();
}
