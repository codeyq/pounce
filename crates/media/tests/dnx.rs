//! DNxHD and DNxHR through the media layer: bit by bit what ffmpeg decodes, exact frames and seeks, damage that is said, speed.
#[allow(dead_code)]
#[path = "../../demux/tests/common/bmff.rs"]
mod bmff;
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Kind {
    name: &'static str,
    size: (u32, u32),
    rate: &'static str,
    args: &'static [&'static str],
    pix: &'static str,
    /// Bits, chroma columns a pixel pair.
    bits: u32,
    full: bool,
}
const fn k(name: &'static str, size: (u32, u32), rate: &'static str, args: &'static [&'static str], pix: &'static str, bits: u32, full: bool) -> Kind {
    Kind { name, size, rate, args, pix, bits, full }
}
const KINDS: &[Kind] = &[
    k("hd145.mov", (1920, 1080), "30000/1001", &["-b:v", "145M"], "yuv422p", 8, false),
    k("hd120.mxf", (1920, 1080), "25", &["-b:v", "120M"], "yuv422p", 8, false),
    k("atom.mxf", (1920, 1080), "25", &["-b:v", "120M"], "yuv422p", 8, false),
    k("hd185x.mov", (1920, 1080), "25", &["-b:v", "185M"], "yuv422p10le", 10, false),
    k("hd1080i.mxf", (1920, 1080), "25", &["-b:v", "120M", "-flags", "+ildct"], "yuv422p", 8, false),
    k("hd720.mov", (1280, 720), "50", &["-b:v", "120M"], "yuv422p", 8, false),
    k("lb.mov", (1920, 1080), "24", &["-profile:v", "dnxhr_lb"], "yuv422p", 8, false),
    k("sq.mov", (1998, 1080), "24", &["-profile:v", "dnxhr_sq"], "yuv422p", 8, false),
    k("hq.mxf", (2048, 1152), "25", &["-profile:v", "dnxhr_hq"], "yuv422p", 8, false),
    k("hqx.mov", (1280, 720), "24000/1001", &["-profile:v", "dnxhr_hqx"], "yuv422p10le", 10, false),
    k("444.mov", (720, 576), "25", &["-profile:v", "dnxhr_444"], "yuv444p10le", 10, true),
];
fn fixture(x: &Kind) -> Option<PathBuf> {
    make(&format!("dnx-{}", x.name), |p| {
        let (w, h) = x.size;
        let v = format!("{},noise=alls=12:allf=t", source(w, h, x.rate, 12));
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &v, "-pix_fmt", x.pix, "-c:v", "dnxhd"];
        a.extend(x.args);
        let format = match x.name {
            "atom.mxf" => "mxf_opatom",
            n if n.ends_with("mxf") => "mxf",
            _ => "mov",
        };
        a.extend(["-f", format, p]);
        run("ffmpeg", &a);
    })
}
/// Every frame as ffmpeg decodes it: luma, then the colours as pairs.
fn reference(p: &Path, x: &Kind) -> Vec<Vec<u8>> {
    let o = Command::new("ffmpeg").args(["-timelimit", "600"])
        .args(["-v", "error", "-idct", "simple", "-bitexact", "-i"])
        .arg(p)
        .args(["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", x.pix, "-"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let (w, h) = (x.size.0 as usize, x.size.1 as usize);
    let cw = if x.full { w } else { w / 2 };
    let b = if x.bits > 8 { 2 } else { 1 };
    o.stdout
        .chunks_exact((w + 2 * cw) * h * b)
        .map(|f| {
            let (y, c) = f.split_at(w * h * b);
            let (u, v) = c.split_at(cw * h * b);
            let mut out = y.to_vec();
            for (u, v) in u.chunks_exact(b).zip(v.chunks_exact(b)) {
                out.extend(u);
                out.extend(v);
            }
            out
        })
        .collect()
}
fn planes(f: &VideoFrame, x: &Kind) -> Vec<u8> {
    let (w, h) = (x.size.0 as usize, x.size.1 as usize);
    let shift = 16 - x.bits;
    let mut out = vec![];
    for (plane, samples) in [(0, w), (1, if x.full { w * 2 } else { w })] {
        f.pb.map_read(plane, |d, row| {
            for y in 0..h {
                let r = &d[y * row..];
                if x.bits == 8 {
                    out.extend_from_slice(&r[..samples])
                } else {
                    r[..samples * 2].as_chunks::<2>().0.iter().for_each(|c| out.extend((u16::from_le_bytes(*c) >> shift).to_le_bytes()))
                }
            }
        })
        .unwrap();
    }
    out
}
fn installed() -> bool {
    decoders().iter().any(|d| d.codec.starts_with("DNx") && d.by != "Pounce")
}
#[test]
fn every_profile_is_exact() {
    if installed() {
        eprintln!("another decoder for DNx is installed: skipped");
        return;
    }
    for x in KINDS {
        let Some(p) = fixture(x) else { return };
        let m = probe(&p).unwrap();
        let v = &m.video[0];
        let rate = FrameRate::parse(x.rate).unwrap();
        assert_eq!((v.codec.as_str(), v.frames, v.rate, v.width, v.height), ("dnxhd", 12, rate, x.size.0, x.size.1), "{}", x.name);
        assert_eq!((v.bit_depth as u32, v.chroma, v.intra_only), (x.bits, if x.full { 444 } else { 422 }, true), "{}", x.name);
        let want = reference(&p, x);
        assert_eq!(want.len(), 12);
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert!(!s.is_hardware() && s.frame_count() == 12);
        // forwards, backwards and hopping
        for i in (0..12).chain((0..12).rev()).chain([5, 0, 11, 3]) {
            let f = s.get(i).unwrap();
            assert!(!f.concealed && f.pts == rate.from_frame(i), "{} frame {i}: {:?}", x.name, f.pts);
            assert!(planes(&f, x) == want[i as usize], "{} frame {i} is not what ffmpeg decodes", x.name);
            assert_eq!(s.frame_at(f.pts), i);
            assert_eq!(s.frame_at(f.pts + f.dur - Time(1)), i);
        }
        assert!(s.damage().is_empty());
        // small pictures come from the same decoder
        let (w, h, px) = thumbnail(&p, 0, rate.from_frame(4), 160, 160, true).unwrap();
        assert!(w <= 160 && h <= 160 && px.iter().any(|v| *v > 64));
    }
}
/// RGB: the codes of red, green and blue are those that ffmpeg decodes, in files that say their range (both, MOV and MXF) and in one that says none (full, as
/// RGB is elsewhere).
#[test]
fn rgb_is_exact() {
    if installed() {
        return;
    }
    let (w, h) = (1000usize, 562usize);
    for (name, full) in [("rgb-full.mov", true), ("rgb-room.mov", false), ("rgb-unsaid.mov", true), ("rgb.mxf", true), ("rgb-room.mxf", false)] {
        let Some(p) = make(&format!("dnx-{name}"), |p| {
            let v = format!("{},noise=alls=12:allf=t", source(w as u32, h as u32, "25", 5));
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &v, "-pix_fmt", "gbrp10le", "-c:v", "dnxhd", "-profile:v", "dnxhr_444"];
            a.extend(["-f", if name.ends_with("mxf") { "mxf" } else { "mov" }, p]);
            run("ffmpeg", &a);
            // (ffmpeg says the full range of every RGB: the same file that says it leaves room beyond black and white, or nothing)
            let mut d = std::fs::read(p).unwrap();
            let mut patch = |was: &[u8], now: &[u8]| {
                let at: Vec<usize> = d.windows(was.len()).enumerate().filter(|x| x.1 == was).map(|x| x.0).collect();
                assert!(!at.is_empty(), "{name}: {was:?}");
                at.into_iter().for_each(|i| d[i..i + now.len()].copy_from_slice(now));
            };
            match name {
                "rgb-room.mov" => patch(b"ACLR0001\0\0\0\x02", b"ACLR0001\0\0\0\x01"),
                "rgb-unsaid.mov" => patch(b"ACLRACLR0001", b"ACLXACLX0001"),
                "rgb-room.mxf" => {
                    patch(&[0x33, 4, 0, 4, 0, 0, 0, 0], &[0x33, 4, 0, 4, 0, 0, 0, 64]);
                    patch(&[0x33, 5, 0, 4, 0, 0, 3, 0xff], &[0x33, 5, 0, 4, 0, 0, 3, 0xac]);
                }
                _ => {}
            }
            std::fs::write(p, d).unwrap();
        }) else {
            return;
        };
        let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-idct", "simple", "-bitexact", "-i"]).arg(&p).args(["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "gbrp10le", "-"]).output().unwrap();
        let want: Vec<u16> = o.stdout.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert_eq!(want.len(), w * h * 3 * 5, "{name}");
        let m = probe(&p).unwrap();
        assert_eq!((m.video[0].chroma, m.video[0].bit_depth, m.video[0].tags.full_range), (444, 10, full), "{name}");
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        for i in [0i64, 4, 2, 1, 3] {
            let f = s.get(i).unwrap();
            assert!(!f.concealed && f.layout == Layout::Rgba && f.color.matrix == 0, "{name}: {:?}", f.layout);
            let got: Vec<[f32; 4]> = f.pb.map_read(0, |d, row| {
                (0..h * w).map(|k| {
                    let px = &d[k / w * row + k % w * 8..][..8];
                    std::array::from_fn(|c| {
                        let v = u16::from_le_bytes([px[c * 2], px[c * 2 + 1]]);
                        if full { v as f32 / 65535.0 * 1023.0 } else { half::f16::from_bits(v).to_f32() * 876.0 + 64.0 }
                    })
                }).collect()
            }).unwrap();
            let n = w * h;
            let of = &want[i as usize * n * 3..][..n * 3];
            let mut worst = 0f32;
            for k in 0..n {
                let rgb = [of[2 * n + k], of[k], of[n + k]];
                (0..3).for_each(|c| worst = worst.max((got[k][c] - rgb[c] as f32).abs()));
            }
            assert!(worst < if full { 0.02 } else { 0.5 }, "{name} frame {i}: {worst} codes away");
            assert!(got.iter().all(|p| if full { p[3] == 1023.0 } else { p[3] == 940.0 }), "{name}: opaque");
        }
        // in range as the file says it: the picture is not the one of the other range
        let (_, _, px) = thumbnail(&p, 0, Time::ZERO, 160, 160, true).unwrap();
        assert!(px.iter().any(|v| *v > 64));
    }
}
/// The raw pictures of the encoder, changed, in a movie.
fn changed(name: &str, pix: &str, profile: &[&str], size: (u32, u32), change: impl Fn(&mut [u8])) -> Option<(PathBuf, PathBuf)> {
    if !have_ffmpeg() {
        return None;
    }
    let out = dir().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let (raw, mov) = (out.join(format!("{}-{name}.dnxhd", std::process::id())), out.join(format!("{}-{name}.{}", std::process::id(), if name.ends_with("mxf") { "mxf" } else { "mov" })));
    let v = format!("{},noise=alls=12:allf=t", source(size.0, size.1, "25", 4));
    let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &v, "-pix_fmt", pix, "-c:v", "dnxhd"];
    a.extend(profile);
    a.extend(["-f", "dnxhd", raw.to_str().unwrap()]);
    run("ffmpeg", &a);
    let mut d = std::fs::read(&raw).unwrap();
    let n = d.len() / 4;
    d.chunks_mut(n).for_each(change);
    std::fs::write(&raw, d).unwrap();
    run("ffmpeg", &["-v", "error", "-y", "-r", "25", "-f", "dnxhd", "-i", raw.to_str().unwrap(), "-c", "copy", mov.to_str().unwrap()]);
    Some((raw, mov))
}
/// Twelve bits in files: no encoder here writes them, so the header of pictures of ten says that they have twelve, which both decoders read alike; in MOV and
/// MXF, 4:2:2, 4:4:4 and RGB.
#[test]
fn twelve_bits_in_files() {
    if installed() {
        return;
    }
    for (name, pix, full, rgb) in [("12-422", "yuv422p12le", false, false), ("12-422mxf", "yuv422p12le", false, false), ("12-444", "yuv444p12le", true, false), ("12-rgb", "gbrp12le", true, true)] {
        let ten = pix.replace("12", "10");
        let Some((raw, mov)) = changed(name, &ten, &["-profile:v", if full { "dnxhr_444" } else { "dnxhr_hqx" }], (1280, 720), |f| f[0x21] = 0x78) else { return };
        let m = probe(&mov).unwrap();
        let v = &m.video[0];
        assert_eq!((v.codec.as_str(), v.bit_depth, v.chroma, v.frames), ("dnxhd", 12, if full { 444 } else { 422 }, 4), "{name}");
        let v_full = v.tags.full_range;
        let s = open_video(&mov, 0, OpenOptions::default()).unwrap();
        let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-idct", "simple", "-bitexact", "-f", "dnxhd", "-i"]).arg(&raw).args(["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", pix, "-"]).output().unwrap();
        let want: Vec<u16> = o.stdout.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let (n, cw) = (1280 * 720usize, if full { 1280 } else { 640 });
        let size = n + 2 * cw * 720;
        assert_eq!(want.len(), size * 4, "{name}");
        for i in [0usize, 3, 1, 2] {
            let f = s.get(i as i64).unwrap();
            assert!(!f.concealed);
            let d = &want[i * size..][..size];
            if rgb {
                // (the codes as fractions, full range)
                let worst = f
                    .pb
                    .map_read(0, |px, row| {
                        (0..n)
                            .flat_map(|k| [2 * n + k, k, n + k].into_iter().enumerate().map(move |(c, at)| (k, c, at)))
                            .map(|(k, c, at)| {
                                let o = k / 1280 * row + k % 1280 * 8 + c * 2;
                                let v = u16::from_le_bytes([px[o], px[o + 1]]);
                                // (codes of a file that leaves room beyond black and white are kept as halves)
                                let got = if v_full { v as f32 / 65535.0 * 4095.0 } else { (half::f16::from_bits(v).to_f32() * 219.0 + 16.0) * 16.0 };
                                // (above white halves lie further apart than codes)
                                let off = (got - d[at] as f32).abs();
                                if !v_full && d[at] > 3760 { off / 2.0 } else { off }
                            })
                            .fold(0f32, f32::max)
                    })
                    .unwrap();
                assert!(worst < if v_full { 0.1 } else { 1.0 }, "{name} frame {i}: {worst} codes away");
                continue;
            }
            for plane in 0..2 {
                let same = f
                    .pb
                    .map_read(plane, |px, row| {
                        let at = |x: usize, y: usize| u16::from_le_bytes([px[y * row + x * 2], px[y * row + x * 2 + 1]]) >> 4;
                        (0..720).all(|y| {
                            if plane == 0 {
                                (0..1280).all(|x| at(x, y) == d[y * 1280 + x])
                            } else {
                                (0..cw).all(|x| at(x * 2, y) == d[n + y * cw + x] && at(x * 2 + 1, y) == d[n + cw * 720 + y * cw + x])
                            }
                        })
                    })
                    .unwrap();
                assert!(same, "{name} frame {i}, plane {plane}");
            }
        }
        for f in [raw, mov] {
            let _ = std::fs::remove_file(f);
        }
    }
}
/// Alpha as Avid's older QuickTime codec writes it (a picture behind each picture, whose luma is alpha; AALP in the description): Y'CbCr of 8 and 10 bits and RGB, in
/// frames that have an alpha plane. (Alpha inside of the rows: crates/dnx, tests of alpha.rs.)
#[test]
fn alpha_behind_the_picture() {
    if !have_ffmpeg() {
        return;
    }
    let (w, h) = (1280usize, 720usize);
    for (name, pix, args, rgb) in [("a8", "yuv422p", &["-b:v", "120M"][..], false), ("a10", "yuv422p10le", &["-b:v", "180M"], false), ("a444", "yuv444p10le", &["-profile:v", "dnxhr_444"], false), ("argb", "gbrp10le", &["-profile:v", "dnxhr_444"], true)] {
        let coded = |src: &str| -> Vec<Vec<u8>> {
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", src, "-pix_fmt", pix, "-c:v", "dnxhd"];
            a.extend(args);
            a.extend(["-f", "dnxhd", "-"]);
            let d = run("ffmpeg", &a);
            d.chunks(d.len() / 3).map(<[u8]>::to_vec).collect()
        };
        let (video, matte) = (coded(&source(w as u32, h as u32, "25", 3)), coded("testsrc=s=1280x720:r=25:d=0.12,negate"));
        assert_eq!((video.len(), video[0].len()), (3, matte[0].len()));
        let samples: Vec<Vec<u8>> = video.iter().zip(&matte).map(|(a, b)| [&a[..], b, &(a.len() as u32).to_be_bytes()].concat()).collect();
        use bmff::*;
        let aalp = bx(b"AALP", &[b"AALP0001", &1u32.to_be_bytes(), b"AVdn", &[0; 8]]);
        let aclr = bx(b"ACLR", &[b"ACLR0001", &1u32.to_be_bytes(), &[0; 4]]);
        let head = ftyp(b"qt  ");
        let t = T { uniform: 0, sizes: samples.iter().map(|s| s.len() as u32).collect(), ..bmff::video(visual(b"AVdn", w as u16, h as u16, &[&aclr, &aalp]), 25, 1, 3, 64, w as u32, h as u32) };
        let data = [vec![0; 64 - 8 - head.len()], samples.concat()].concat();
        let out = dir().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let p = out.join(format!("{}-{name}.mov", std::process::id()));
        std::fs::write(&p, [head, bx(b"mdat", &[&data]), moov(25, 3, &[t], &[])].concat()).unwrap();
        let m = probe(&p).unwrap();
        assert!(m.video[0].alpha, "{name}");
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert!(s.info().alpha);
        // the same without alpha, as ffmpeg has it
        let planes = |d: &[Vec<u8>], k: usize| -> Vec<u16> {
            let raw = out.join(format!("{}-{name}-{k}.dnxhd", std::process::id()));
            std::fs::write(&raw, &d[k]).unwrap();
            let want = match pix { "yuv422p" => "yuv422p", x => x };
            let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-idct", "simple", "-bitexact", "-f", "dnxhd", "-i"]).arg(&raw).args(["-f", "rawvideo", "-pix_fmt", want, "-"]).output().unwrap().stdout;
            std::fs::remove_file(&raw).unwrap();
            if pix == "yuv422p" { o.iter().map(|v| *v as u16).collect() } else { o.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect() }
        };
        let max = if pix == "yuv422p" { 255u32 } else { 1023 };
        let shift = if pix == "yuv422p" { 8 } else { 6 };
        for k in [0usize, 2, 1] {
            let f = s.get(k as i64).unwrap();
            assert!(!f.concealed && !f.color.premultiplied, "{name}");
            let (v, a) = (planes(&video, k), planes(&matte, k));
            let n = w * h;
            let of16 = |plane: usize, i: usize, each: usize, part: usize| f.pb.map_read(plane, |d, row| { let o = i / w * row + (i % w * each + part) * 2; u16::from_le_bytes([d[o], d[o + 1]]) }).unwrap();
            if rgb {
                assert_eq!(f.pb.format(), pn_gpu::fourcc(if s.info().tags.full_range { b"l64r" } else { b"RGhA" }));
            } else {
                assert_eq!((f.pb.format(), f.planes.len()), (pn_gpu::fourcc(b"s4as"), 3), "{name}");
            }
            for i in (0..n).step_by(409) {
                let alpha = ((a[i] as u32 * 65535 + max / 2) / max) as u16;
                if rgb {
                    let x = of16(0, i, 4, 3);
                    let x = if f.pb.format() == pn_gpu::fourcc(b"RGhA") { (half::f16::from_bits(x).to_f32() * 65535.0).round() as i32 } else { x as i32 };
                    assert!((x - alpha as i32).abs() <= 20, "{name}, picture {k}, {i}: {x}, {alpha}");
                    continue;
                }
                assert_eq!(of16(2, i, 1, 0), alpha, "{name}, picture {k}, alpha of {i}");
                assert_eq!(of16(0, i, 1, 0), v[i] << shift, "{name}, picture {k}, luma of {i}");
                let cw = if pix.contains("422") { w / 2 } else { w };
                let (x, y) = (i % w, i / w);
                let c = |part: usize, x: usize| v[n + part * cw * h + y * cw + x.min(cw - 1)] as u32;
                for part in 0..2 {
                    let want = match (cw == w, x % 2) {
                        (true, _) => c(part, x) << shift,
                        (false, 0) => c(part, x / 2) << shift,
                        _ => ((c(part, x / 2) << shift) + (c(part, x / 2 + 1) << shift) + 1) / 2,
                    };
                    assert_eq!(of16(1, i, 2, part) as u32, want, "{name}, picture {k}, colour {part} of {i}");
                }
            }
        }
        std::fs::remove_file(p).unwrap();
    }
}
/// Which field comes first is what the pictures say. Alpha that the header announces and that is not there is damage, and nothing is seen through.
#[test]
fn fields_and_alpha_are_said() {
    if installed() {
        return;
    }
    for (top, order) in [(true, "tff"), (false, "bff")] {
        let Some(p) = make(&format!("dnx-{order}.mov"), |p| {
            let v = format!("{},tinterlace=mode={},setfield={order}", source(1920, 1080, "50", 8), if top { "interleave_top" } else { "interleave_bottom" });
            run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &v, "-pix_fmt", "yuv422p", "-c:v", "dnxhd", "-b:v", "120M", "-flags", "+ildct", "-field_order", if top { "tt" } else { "bb" }, p]);
        }) else {
            return;
        };
        let v = &probe(&p).unwrap().video[0];
        assert_eq!((v.interlaced, v.top_field_first), (true, top), "{order}");
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        let f = s.get(2).unwrap();
        // a number in each field, read from its lines alone
        let num = |parity: usize| f.pb.map_read(0, |d, row| decode_number(1920.0, 1080.0, |x, y| d[((y as usize / 2 * 2 + parity).min(1079)) * row + x as usize] as f64 / 255.0)).unwrap();
        assert_eq!((num(0), num(1)), if top { (Some(4), Some(5)) } else { (Some(5), Some(4)) }, "{order}");
    }
    let Some((raw, mov)) = changed("alpha", "yuv444p10le", &["-profile:v", "dnxhr_444"], (640, 360), |f| f[7] |= 1) else { return };
    let m = probe(&mov).unwrap();
    assert_eq!((m.video[0].profile.as_str(), m.video[0].alpha), ("VC-3 444", true));
    let f = open_video(&mov, 0, OpenOptions::default()).unwrap().get(1).unwrap();
    assert!(f.concealed && f.pb.format() == pn_gpu::fourcc(b"s4as"));
    assert!(f.pb.map_read(2, |d, row| (0..360).all(|y| d[y * row..][..1280].iter().all(|b| *b == 0xff))).unwrap());
    for f in [raw, mov] {
        let _ = std::fs::remove_file(f);
    }
    // a picture of 4:2:2 that says it is 4:2:0 (which is read: b_real.rs) has blocks that nobody asked for: damage
    let Some((raw, mov)) = changed("420", "yuv422p", &["-profile:v", "dnxhr_sq"], (640, 360), |f| f[0x2c] |= 0x20) else { return };
    assert_eq!(probe(&mov).unwrap().video[0].chroma, 420);
    assert!(open_video(&mov, 0, OpenOptions::default()).unwrap().get(1).unwrap().concealed);
    for f in [raw, mov] {
        let _ = std::fs::remove_file(f);
    }
}
/// A frame whose rows are damaged is shown, and said to be; one that is nothing is an error; the others are what they were.
#[test]
fn damage_is_said() {
    let x = KINDS.iter().find(|k| k.name == "lb.mov").unwrap();
    let Some(p) = fixture(x) else { return };
    if installed() {
        return;
    }
    let want = reference(&p, x);
    let c = pn_demux::open(&p).unwrap();
    let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
    let (a, b) = (t.samples[3], t.samples[7]);
    let mut d = std::fs::read(&p).unwrap();
    // the second half of a frame, and the header of another
    let (from, to) = (a.offset as usize + a.size as usize / 2, a.offset as usize + a.size as usize - 8);
    d[from..to].iter_mut().enumerate().for_each(|(i, v)| *v = (i * 37 + 11) as u8);
    d[b.offset as usize..b.offset as usize + 0x300].fill(0xee);
    let q = dir().join("out");
    std::fs::create_dir_all(&q).unwrap();
    let q = q.join(format!("dnx-damaged-{}.mov", std::process::id()));
    std::fs::write(&q, &d).unwrap();
    let s = open_video(&q, 0, OpenOptions::default()).unwrap();
    for i in 0..12 {
        match (i, s.get(i)) {
            (3, Ok(f)) => assert!(f.concealed, "a damaged frame passes as whole"),
            (7, r) => assert!(r.is_err() || r.unwrap().concealed, "a frame without a header passes as whole"),
            (_, r) => {
                let f = r.unwrap();
                assert!(!f.concealed && planes(&f, x) == want[i as usize], "frame {i}");
            }
        }
    }
    let found: Vec<i64> = s.damage().iter().map(|d| d.from).collect();
    assert_eq!(found, [3, 7]);
    // cut short: what is there is exact, what is not is refused
    let whole = q.with_extension("fast.mov");
    run("ffmpeg", &["-v", "error", "-y", "-i", p.to_str().unwrap(), "-c", "copy", "-movflags", "+faststart", whole.to_str().unwrap()]);
    let d = std::fs::read(&whole).unwrap();
    std::fs::write(&q, &d[..d.len() * 6 / 10]).unwrap();
    let s = open_video(&q, 0, OpenOptions::default()).unwrap();
    let mut exact = 0;
    for i in 0..s.frame_count() {
        match s.get(i) {
            Ok(f) if !f.concealed => {
                assert!(planes(&f, x) == want[i as usize], "frame {i}");
                exact += 1;
            }
            Ok(_) => {}
            Err(e) => assert_eq!(MediaError::of(&e), Some(Fault::Unreadable), "{e:#}"),
        }
    }
    assert!((6..=8).contains(&exact), "{exact} whole frames in 60 % of the file");
    for f in [q, whole] {
        let _ = std::fs::remove_file(f);
    }
}
/// Frames a second of sequential decoding; printed. Not a budget: the machine is shared.
#[test]
fn speed() {
    if installed() {
        return;
    }
    for x in KINDS.iter().filter(|x| x.size.0 >= 1920) {
        let Some(p) = fixture(x) else { return };
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        let t = std::time::Instant::now();
        s.hint(1, 0, 1, 12, 1);
        let mut n = 0;
        for round in 0..4 {
            if round > 0 {
                pn_media::cache::clear();
            }
            for i in 0..12 {
                s.get(i).unwrap();
                n += 1;
            }
        }
        println!("{}: {:.0} frames/s", x.name, n as f64 / t.elapsed().as_secs_f64());
    }
}
