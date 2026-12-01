//! DNxHD and DNxHR through the media layer: bit by bit what ffmpeg decodes, exact frames and seeks, damage that is said, speed.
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
    let o = Command::new("ffmpeg")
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
        let o = Command::new("ffmpeg").args(["-v", "error", "-idct", "simple", "-bitexact", "-i"]).arg(&p).args(["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "gbrp10le", "-"]).output().unwrap();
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
