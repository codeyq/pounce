//! Codecs of broadcast cameras in MXF (fmt-xdcam-avcintra): ramps within a few codes, fields in their order, every picture found.
mod common;
// what no encoder of this Mac writes: pictures of which the fields are coded apart
#[allow(dead_code)]
#[path = "../../avc/src/tables.rs"]
mod tables;
#[path = "../../avc/tests/common/write.rs"]
mod paff;
#[path = "../../demux/tests/common/bmff.rs"]
mod bmff;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Case {
    name: &'static str,
    size: (u32, u32),
    /// Top field first; None = progressive.
    fields: Option<bool>,
    bits: u8,
    chroma: u16,
    pix: &'static str,
    args: &'static [&'static str],
    /// How far a code of 10 bits may be off.
    off: f64,
}
/// (said before they are encoded: else ffmpeg converts)
const TAGS: &str = "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv";
fn cases() -> Vec<Case> {
    let c = |name, size, fields, bits, chroma, pix, args, off| Case { name, size, fields, bits, chroma, pix, args, off };
    let mpeg2 = &["-c:v", "mpeg2video", "-b:v", "50M", "-minrate", "50M", "-maxrate", "50M", "-bufsize", "17M", "-g", "12", "-bf", "2"][..];
    let hd = (1920, 1080);
    vec![
        c("xdcam422p", hd, None, 8, 422, "yuv422p", mpeg2, 8.0),
        c("xdcam422t", hd, Some(true), 8, 422, "yuv422p", mpeg2, 8.0),
        c("xdcam422b", hd, Some(false), 8, 422, "yuv422p", mpeg2, 8.0),
        c("xdcam35", (1440, 1080), Some(true), 8, 420, "yuv420p", &["-c:v", "mpeg2video", "-b:v", "35M", "-maxrate", "35M", "-bufsize", "17M", "-g", "12", "-bf", "2"], 8.0),
        c("avci50", (1440, 1080), None, 10, 420, "yuv420p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=50"], 6.0),
        c("avci50t", (1440, 1080), Some(true), 10, 420, "yuv420p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=50:tff=1"], 6.0),
        c("avci50h", (960, 720), None, 10, 420, "yuv420p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=50"], 6.0),
        c("avci100", hd, None, 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=100"], 4.0),
        c("avci100t", hd, Some(true), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=100:tff=1"], 4.0),
        c("avci100h", (1280, 720), None, 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=100"], 4.0),
        c("avci200", hd, None, 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=200"], 4.0),
        c("avci200t", hd, Some(true), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-x264-params", "avcintra-class=200:tff=1"], 4.0),
        c("xavc_intra", (3840, 2160), None, 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "ultrafast", "-qp", "10", "-g", "1"], 4.0),
        c("xavc_intra_t", hd, Some(true), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-qp", "10", "-g", "1", "-x264opts", "tff=1"], 4.0),
        c("xavc_intra_b", hd, Some(false), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-qp", "10", "-g", "1", "-x264opts", "bff=1"], 4.0),
        c("xavc_long", hd, None, 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "10", "-g", "12", "-bf", "2"], 4.0),
        c("xavc_long_t", hd, Some(true), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "10", "-g", "12", "-bf", "2", "-x264opts", "tff=1"], 4.0),
        c("xavc_long_b", hd, Some(false), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "10", "-g", "12", "-bf", "2", "-x264opts", "bff=1"], 4.0),
        c("avc_longg_t", hd, Some(true), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "12", "-g", "15", "-bf", "2", "-x264opts", "tff=1:cabac=0:slices=8"], 4.0),
        c("xf_avc_long_t", hd, Some(true), 8, 420, "yuv420p", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "10", "-g", "15", "-bf", "2", "-x264opts", "tff=1"], 6.0),
        c("xf_avc_intra", (4096, 2160), None, 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "ultrafast", "-qp", "10", "-g", "1"], 4.0),
        c("xf_avc_long", hd, None, 8, 420, "yuv420p", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "10", "-g", "15", "-bf", "2"], 6.0),
    ]
}
fn encode(c: &Case, what: &str, src: &str) -> Option<PathBuf> {
    make(&format!("b_{}_{what}.mxf", c.name), |o| {
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", src, "-pix_fmt", c.pix];
        a.extend(c.args);
        let field = match c.fields {
            Some(t) => vec!["-flags", "+ildct+ilme", "-field_order", if t { "tt" } else { "bb" }],
            None => vec![],
        };
        a.extend(field);
        if c.args.contains(&"mpeg2video") && c.fields.is_some() {
            a.extend(["-top", if c.fields == Some(true) { "1" } else { "0" }]);
        }
        a.extend([o]);
        run("ffmpeg", &a);
    })
}
/// A sample of a plane as a code of 10 bits.
fn code(f: &VideoFrame, plane: usize, x: usize, y: usize, k: usize) -> f64 {
    let eight = matches!(&f.pb.format().to_be_bytes(), b"420v" | b"420f" | b"422v" | b"422f");
    f.pb.map_read(plane, |d, bpr| {
        let n = if plane == 0 { x } else { x * 2 + k };
        if eight { d[y * bpr + n] as f64 * 4.0 } else { u16::from_le_bytes([d[y * bpr + n * 2], d[y * bpr + n * 2 + 1]]) as f64 / 64.0 }
    })
    .unwrap()
}
/// Luma runs from left to right, Cb from the top to the bottom, Cr the other way.
fn ramp(f: &VideoFrame, c: &Case, what: &str) {
    let (w, h) = (c.size.0 as usize, c.size.1 as usize);
    let (cw, ch) = (w / 2, if c.chroma == 420 { h / 2 } else { h });
    let mut worst: f64 = 0.0;
    for i in 1..64 {
        let (x, y) = (i * w / 64, (i * 37 % 64) * h / 64 + 3);
        let want = 64.0 + 876.0 * x as f64 / (w - 1) as f64;
        worst = worst.max((code(f, 0, x, y, 0) - want).abs());
        let (x, y) = ((i * 29 % 64) * cw / 64, i * ch / 64);
        let at = (y as f64 + 0.5) / ch as f64;
        for (k, want) in [(0, 64.0 + 896.0 * at), (1, 64.0 + 896.0 * (1.0 - at))] {
            worst = worst.max((code(f, 1, x, y, k) - want).abs());
        }
    }
    assert!(worst <= c.off, "{what}: off by {worst:.1} codes");
}
/// Interlaced H.264 of more than 8 bits or 4:2:0: what the system has no decoder for Pounce decodes.
fn by_pounce(p: &Path, c: &Case) {
    if rare(c) {
        let s = open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{}: {e:#}", c.name));
        assert!(!s.is_hardware(), "{}", c.name);
    }
}
fn rare(c: &Case) -> bool {
    c.fields.is_some() && c.args.contains(&"libx264") && (c.bits > 8 || c.chroma > 420)
}
fn look(p: &Path, c: &Case, what: &str) -> Source {
    let i = probe(p).unwrap_or_else(|e| panic!("{what}: {e:#}"));
    let v = &i.video[0];
    assert_eq!((v.coded_w, v.height, v.bit_depth, v.chroma), (c.size.0, c.size.1, c.bits, c.chroma), "{what}: {v:?}");
    assert_eq!((v.interlaced, v.interlaced && v.top_field_first), (c.fields.is_some(), c.fields == Some(true)), "{what}");
    open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{what}: {e:#}"))
}
type Source = std::sync::Arc<dyn VideoSource>;
fn exact(p: &Path, c: &Case, what: &str) {
    let s = look(p, c, what);
    assert_eq!(s.frame_count(), 24, "{what}");
    let (w, h) = (c.size.0 as usize, c.size.1 as usize);
    for k in [0i64, 23, 11, 12, 5, 13] {
        let f = s.get(k).unwrap_or_else(|e| panic!("{what}: {e:#}"));
        match c.fields {
            None => assert_eq!(number(&f), Some(k), "{what}"),
            Some(top) => {
                // a number in each field, read from its lines alone
                let num = |parity: usize| decode_number(w as f64, h as f64, |x, y| code(&f, 0, x as usize, (y as usize / 2 * 2 + parity).min(h - 1), 0) / 1023.0);
                let want = if top { (2 * k, 2 * k + 1) } else { (2 * k + 1, 2 * k) };
                assert_eq!((num(0), num(1)), (Some(want.0), Some(want.1)), "{what}: frame {k}");
            }
        }
    }
}
/// P2 and others record AVC-Intra without its parameter sets: the same pictures, in MXF and in MOV.
#[test]
fn avc_intra_without_parameter_sets() {
    home();
    let out = dir().join("out").join(format!("{}-avci", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let mut movs = 0;
    for c in cases().iter().filter(|c| c.name.starts_with("avci")) {
        let (w, h) = c.size;
        let src = match c.fields {
            None => format!("{},{TAGS}", source(w, h, "25", 24)),
            Some(_) => format!("{},tinterlace=mode=interleave_top,setfield=tff,{TAGS}", source(w, h, "50", 48)),
        };
        let Some(m) = encode(c, "numbers", &src) else { return };
        let mov = make(&format!("b_{}_numbers.mov", c.name), |o| drop(run("ffmpeg", &["-v", "error", "-y", "-i", m.to_str().unwrap(), "-c", "copy", o]))).unwrap();
        for f in [&m, &mov] {
            let mut b = std::fs::read(f).unwrap();
            // the sets become filler, of the same length
            let mut n = 0;
            for i in 4..b.len() - 1 {
                if b[i - 3..i] == [0, 0, 1] && matches!(b[i], 0x67 | 0x68) && b[i + 1] != 0 {
                    b[i] = 0x0c;
                    n += 1;
                }
            }
            if n == 0 && f == &mov {
                // ffmpeg gives some classes an entry of its own with the sets in it
                continue;
            }
            assert!(n >= 48, "{n}");
            movs += (f == &mov) as u32;
            let to = out.join(f.file_name().unwrap());
            std::fs::write(&to, b).unwrap();
            let what = format!("{} without sets", f.file_name().unwrap().to_string_lossy());
            by_pounce(&to, c);
            exact(&to, c, &what);
        }
    }
    assert!(movs >= 2, "{movs}");
    std::fs::remove_dir_all(&out).unwrap();
}
#[test]
fn ramps_and_fields() {
    home();
    let only = std::env::var("ONLY").ok();
    let mut bad = vec![];
    for c in cases().iter().filter(|c| only.as_deref().is_none_or(|o| o == c.name)) {
        let (w, h) = c.size;
        let one = format!("color=black:s={w}x{h}:r=25:d=0.04,format=yuv444p10le,geq=lum='64+876*X/(W-1)':cb='64+896*(Y+0.5)/H':cr='64+896*(1-(Y+0.5)/H)',loop=loop=5:size=1,setpts=N/25/TB,{TAGS}");
        let Some(r) = encode(c, "ramp", &one) else { return };
        let src = match c.fields {
            None => format!("{},{TAGS}", source(w, h, "25", 24)),
            Some(top) => format!("{},tinterlace=mode={},setfield={},{TAGS}", source(w, h, "50", 48), if top { "interleave_top" } else { "interleave_bottom" }, if top { "tff" } else { "bff" }),
        };
        let m = encode(c, "numbers", &src).unwrap();
        let r = std::panic::catch_unwind(|| {
            by_pounce(&r, c);
            let s = look(&r, c, c.name);
            for k in [0, 3, 5] {
                ramp(&s.get(k).unwrap(), c, &format!("{}, picture {k}", c.name));
            }
            exact(&m, c, c.name);
        });
        if r.is_err() {
            bad.push(c.name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// Pictures a second of what Pounce decodes on the processor, forwards, from nothing: 25 are asked for at 1080i.
#[test]
#[ignore = "a measurement: on a quiet Mac"]
fn speed_of_fields() {
    home();
    let mut slow = vec![];
    for c in cases().iter().filter(|c| rare(c)) {
        let (w, h) = c.size;
        let top = c.fields == Some(true);
        let src = format!("{},tinterlace=mode={},setfield={},{TAGS}", source(w, h, "50", 48), if top { "interleave_top" } else { "interleave_bottom" }, if top { "tff" } else { "bff" });
        let Some(p) = encode(c, "numbers", &src) else { return };
        let t = std::time::Instant::now();
        for _ in 0..4 {
            pn_media::cache::clear();
            let s = open_video(&p, 0, OpenOptions::default()).unwrap();
            s.hint(1, 0, 1, 12, 1);
            (0..24).for_each(|k| drop(s.get(k).unwrap()));
        }
        let rate = 96.0 / t.elapsed().as_secs_f64();
        println!("{}: {rate:.0} pictures/s", c.name);
        if rate < 25.0 {
            slow.push((c.name, rate));
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
}
/// What neither the system nor Pounce decodes is refused with its reason, never shown as something else.
#[test]
fn what_nobody_decodes_is_refused() {
    home();
    let Some(p) = make("b_444i.mov", |o| {
        drop(run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x352:r=25:d=0.4", "-pix_fmt", "yuv444p10le", "-c:v", "libx264", "-flags", "+ildct", "-x264opts", "tff=1", "-g", "6", o]))
    }) else {
        return;
    };
    let e = open_video(&p, 0, OpenOptions::default()).err().expect("4:4:4 of fields is decoded by nobody");
    assert_eq!(MediaError::of(&e), Some(Fault::Decoder), "{e:#}");
    assert!(format!("{e:#}").contains("interlaced H.264 of 10 bit 4:4:4 is not decoded by this Mac"), "{e:#}");
}
/// XAVC Long and AVC-LongG of fields: pictures that need others, decoded by Pounce. Every picture is the one of its number when it is asked for forwards,
/// backwards, hopping and by two at once; it is what ffmpeg decodes, sample by sample; begun in the middle of damage it says so, and what follows the next
/// picture that stands alone is whole.
#[test]
fn fields_that_need_others() {
    home();
    let c = cases().into_iter().find(|c| c.name == "xavc_long_t").unwrap();
    let (w, h) = c.size;
    let src = format!("{},tinterlace=mode=interleave_top,setfield=tff,{TAGS}", source(w, h, "50", 48));
    let Some(p) = encode(&c, "numbers", &src) else { return };
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-i"]).arg(&p).args(["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "yuv422p10le", "-"]).output().unwrap();
    let (n, size) = ((w * h) as usize, (w * h * 2) as usize);
    let want: Vec<u16> = o.stdout.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    assert_eq!(want.len(), size * 24);
    let same = |f: &VideoFrame, k: usize| {
        let d = &want[k * size..][..size];
        let (w, h) = (w as usize, h as usize);
        let luma = f.pb.map_read(0, |px, row| (0..h).all(|y| px[y * row..][..w * 2].as_chunks::<2>().0.iter().zip(&d[y * w..]).all(|(a, b)| u16::from_le_bytes(*a) >> 6 == *b))).unwrap();
        let colour = f
            .pb
            .map_read(1, |px, row| (0..h).all(|y| px[y * row..][..w * 2].as_chunks::<4>().0.iter().enumerate().all(|(x, a)| (u16::from_le_bytes([a[0], a[1]]) >> 6, u16::from_le_bytes([a[2], a[3]]) >> 6) == (d[n + y * w / 2 + x], d[n + n / 2 + y * w / 2 + x]))))
            .unwrap();
        luma && colour
    };
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert!(!s.is_hardware());
    for k in (0..24).chain((0..24).rev()).chain([5, 17, 4, 23, 12, 11]) {
        pn_media::cache::clear();
        let f = s.get(k).unwrap_or_else(|e| panic!("picture {k}: {e:#}"));
        assert!(!f.concealed && same(&f, k as usize), "picture {k} is another one");
    }
    // two that play at once, half a second apart
    std::thread::scope(|t| {
        for from in [0i64, 12] {
            let (s, same) = (&s, &same);
            t.spawn(move || (from..from + 12).for_each(|k| assert!(same(&s.get(k).unwrap(), k as usize), "picture {k} of two")));
        }
    });
    // a picture in the first group that is none: it and those that need it are marked, the second group is whole
    let mut d = std::fs::read(&p).unwrap();
    let track = pn_demux::open(&p).unwrap().nth(pn_demux::Kind::Video, 0).unwrap().clone();
    let first = track.samples.iter().position(|x| x.sync).unwrap();
    let second = track.samples.iter().enumerate().skip(first + 1).find(|x| x.1.sync).unwrap().0;
    let bad = track.samples[first + 3];
    d[bad.offset as usize + 600..(bad.offset + bad.size as u64) as usize - 10].fill(0x55);
    let q = dir().join("out").join(format!("{}-long.mxf", std::process::id()));
    std::fs::create_dir_all(q.parent().unwrap()).unwrap();
    std::fs::write(&q, d).unwrap();
    let s = open_video(&q, 0, OpenOptions::default()).unwrap();
    let marked: Vec<bool> = (0..24).map(|k| s.get(k).map_or(true, |f| f.concealed)).collect();
    assert!(!marked[0] && marked[..second].iter().any(|m| *m) && marked[second..].iter().filter(|m| **m).count() <= 2, "{marked:?}");
    for (k, m) in marked.iter().enumerate().filter(|(_, m)| !**m) {
        assert!(!m && same(&s.get(k as i64).unwrap(), k), "picture {k} is another one and not marked");
    }
    let _ = std::fs::remove_file(q);
}
/// The units of a stream with start codes.
fn units(d: &[u8]) -> Vec<&[u8]> {
    let at: Vec<usize> = (3..d.len()).filter(|i| d[i - 3..*i] == [0, 0, 1]).collect();
    at.iter().enumerate().map(|(k, a)| &d[*a..at.get(k + 1).map_or(d.len(), |n| n - 4)]).collect()
}
/// Cameras code the two fields of AVC-Intra and XAVC Intra apart (no encoder here does, so the samples are written as they are): every code is exact, the
/// fields lie in their lines whichever comes first, in MXF and MOV, forwards and hopping; a damaged picture is said.
#[test]
fn fields_that_are_coded_apart() {
    home();
    if !have_ffmpeg() {
        return;
    }
    let out = dir().join("out").join(format!("{}-apart", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let (w, h, n) = (640usize, 352usize, 10u32);
    for (bits, chroma, cabac, top_first) in [(10u32, 422usize, false, true), (10, 422, true, false), (10, 420, true, true), (8, 422, false, true)] {
        let k = paff::Kind { w, h, bits, chroma, cabac, apart: true, top_first };
        let max = (1u32 << bits) - 1;
        let f = move |n: u32, p: usize, x: usize, y: usize| (x as u32 * 37 + y as u32 * 101 + p as u32 * 13 + n * 59) % (max - 7) + 4;
        let name = format!("{bits}-{chroma}-{cabac}-{top_first}");
        // (ffmpeg makes two samples of a picture: a movie has one, as those of cameras)
        let mut pictures = vec![];
        let mut avcc = vec![];
        for i in 0..n {
            let mut p = vec![];
            let stream = k.picture(i, |_| false, |p, x, y| f(i, p, x, y));
            for u in units(&stream) {
                match u[0] & 31 {
                    7 => avcc = [&[1u8, u[1], u[2], u[3], 0xff, 0xe1][..], &(u.len() as u16).to_be_bytes(), u].concat(),
                    8 if avcc.last() != Some(&0xfd) => avcc.extend([&[1u8][..], &(u.len() as u16).to_be_bytes(), u, &[0xfd]].concat()),
                    _ => {}
                }
                if !matches!(u[0] & 31, 7..=9) {
                    p.extend((u.len() as u32).to_be_bytes());
                    p.extend(u);
                }
            }
            pictures.push(p);
        }
        avcc.pop();
        let entry = bmff::visual(b"avc1", w as u16, h as u16, &[&bmff::bx(b"avcC", &[&avcc])]);
        let sizes: Vec<u32> = pictures.iter().map(|p| p.len() as u32).collect();
        let t = bmff::T { uniform: 0, sizes, ..bmff::video(entry, 25, 1, n, 64, w as u32, h as u32) };
        let head = bmff::ftyp(b"qt  ");
        let data = [vec![0; 64 - 8 - head.len()], pictures.concat()].concat();
        std::fs::write(out.join(format!("{name}.mov")), [head, bmff::bx(b"mdat", &[&data]), bmff::moov(25, n, &[t], &[])].concat()).unwrap();
        for ext in ["mov", "mxf"] {
            let to = out.join(format!("{name}.{ext}"));
            if ext == "mxf" {
                run("ffmpeg", &["-v", "error", "-y", "-i", out.join(format!("{name}.mov")).to_str().unwrap(), "-c", "copy", to.to_str().unwrap()]);
            }
            let i = probe(&to).unwrap();
            let v = &i.video[0];
            assert_eq!((v.codec.as_str(), v.width, v.height, v.bit_depth as u32, v.chroma as usize), ("h264", w as u32, h as u32, bits, chroma), "{name}.{ext}");
            assert_eq!((v.interlaced, v.top_field_first, v.frames), (true, top_first, n as i64), "{name}.{ext}");
            let s = open_video(&to, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}.{ext}: {e:#}"));
            assert!(!s.is_hardware());
            for k in (0..n as i64).chain([9, 2, 7, 0]) {
                let g = s.get(k).unwrap_or_else(|e| panic!("{name}.{ext}: {e:#}"));
                assert!(!g.concealed);
                for (x, y) in (0..h).flat_map(|y| (0..w).step_by(7).map(move |x| (x, y))) {
                    let got = code(&g, 0, x, y, 0) as u32 >> (10 - bits);
                    assert_eq!(got, f(k as u32, 0, x, y), "{name}.{ext}: picture {k}, {x},{y}");
                    if x < w / 2 && (chroma == 422 || y < h / 2) {
                        for c in 0..2 {
                            assert_eq!(code(&g, 1, x, y, c) as u32 >> (10 - bits), f(k as u32, 1 + c, x, y), "{name}.{ext}: colour {c}, {x},{y}");
                        }
                    }
                }
            }
            assert!(s.damage().is_empty());
            // small pictures come from the same decoder
            let (tw, th, px) = thumbnail(&to, 0, FrameRate::new(25, 1).from_frame(4), 160, 160, true).unwrap();
            assert!(tw <= 160 && th <= 160 && px.iter().any(|v| *v > 64));
        }
        // a picture whose end is something else: what is there is shown, and marked; its neighbours are whole
        let mut d = std::fs::read(out.join(format!("{name}.mov"))).unwrap();
        let at = d.windows(pictures[5].len()).position(|w| w == pictures[5]).unwrap();
        d[at + pictures[5].len() / 2..at + pictures[5].len()].fill(0x80);
        let to = out.join(format!("{name}-damaged.mov"));
        std::fs::write(&to, d).unwrap();
        let s = open_video(&to, 0, OpenOptions::default()).unwrap();
        for i in [4, 6, 5] {
            assert_eq!(s.get(i).unwrap().concealed, i == 5, "{name}: picture {i}");
        }
        assert_eq!(s.damage().len(), 1, "{name}: {:?}", s.damage());
    }
    std::fs::remove_dir_all(&out).unwrap();
}
/// Sound of MXF by its channels: eight tracks of one, one track of eight, OP-Atom; each is what another reader finds, and the one that belongs there.
#[test]
fn mxf_sound_by_channel_and_timecode() {
    home();
    let tone = |k: usize| format!("0.1*sin({}*t)", 1000 + 300 * k);
    let eight = (0..8).map(tone).collect::<Vec<_>>().join("|");
    let pic = ["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=24:d=2"];
    let code = ["-c:v", "prores_ks", "-profile:v", "2", "-pix_fmt", "yuv422p10le"];
    let of = |p: &Path, stream: usize| -> Vec<i32> {
        let o = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-map", &format!("0:a:{stream}"), "-f", "s32le", "-c:a", "pcm_s32le", "-"]);
        o.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect()
    };
    let hz = |x: &[f32]| x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64 / (x.len() as f64 / 48000.0);
    let Some(mono) = make("b_mono8.mxf", |o| {
        let s: Vec<String> = (0..8).map(|k| format!("aevalsrc=exprs={}:s=48000:d=2", tone(k))).collect();
        let mut a = vec!["-v", "error", "-y"];
        a.extend(pic);
        for x in &s {
            a.extend(["-f", "lavfi", "-i", x]);
        }
        let maps: Vec<String> = (0..9).map(|k| format!("{k}")).collect();
        for m in &maps {
            a.extend(["-map", m]);
        }
        a.extend(code);
        a.extend(["-c:a", "pcm_s24le", "-timecode", "10:11:12:13", o]);
        run("ffmpeg", &a);
    }) else {
        return;
    };
    let one = make("b_eight.mxf", |o| {
        let s = format!("aevalsrc=exprs={eight}:s=48000:d=2:c=7.1");
        let mut a = vec!["-v", "error", "-y"];
        a.extend(pic);
        a.extend(["-f", "lavfi", "-i", &s]);
        a.extend(code);
        a.extend(["-c:a", "pcm_s16le", "-timecode", "01:00:00:00", o]);
        run("ffmpeg", &a);
    })
    .unwrap();
    let atom = make("b_atom.mxf", |o| {
        let s = format!("aevalsrc=exprs={}:s=48000:d=2", tone(3));
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &s, "-c:a", "pcm_s16le", "-f", "mxf_opatom", o]);
    })
    .unwrap();
    let mut heard = 0;
    for (p, streams, channels, tc) in [(&mono, 8usize, 1usize, "10:11:12:13"), (&one, 1, 8, "01:00:00:00"), (&atom, 1, 1, "")] {
        let what = p.file_name().unwrap().to_string_lossy().into_owned();
        let i = probe(p).unwrap();
        assert_eq!((i.audio.len(), i.audio[0].channels as usize), (streams, channels), "{what}");
        if !tc.is_empty() {
            let r = FrameRate::new(24, 1);
            assert_eq!((i.start_tc, i.tc_rate), (Some(r.parse_timecode(tc).unwrap().0), Some(r)), "{what}");
        }
        for s in 0..streams {
            let a = open_audio(p, s as u32, 48000).unwrap();
            a.wait_ready(a.frames()).unwrap();
            assert_eq!(a.frames(), 96_000, "{what}");
            let mut v = vec![0f32; a.frames() as usize * channels];
            a.read(0, &mut v);
            let want = of(p, s);
            assert_eq!(v.len(), want.len(), "{what} {s}");
            let off = v.iter().zip(&want).map(|(a, b)| (*a as f64 - *b as f64 / 2147483648.0).abs()).fold(0.0, f64::max);
            assert!(off < 1.0 / 8388608.0, "{what} {s}: {off}");
            for c in 0..channels {
                let x: Vec<f32> = v.iter().skip(c).step_by(channels).copied().collect();
                let k = if streams == 8 { s } else if channels == 8 { c } else { 3 };
                assert!((hz(&x) - (1000 + 300 * k) as f64 / std::f64::consts::TAU).abs() < 1.0, "{what}: stream {s}, channel {c} has {} Hz", hz(&x));
                heard += 1;
            }
        }
    }
    assert_eq!(heard, 17);
}
/// Open groups (XAVC Long is recorded so): the pictures that are shown before the one a group begins with need the group before. Gone to in any order each is the picture
/// that it is in order, and none is marked; damage at the end of a group marks those that show something else because of it, and none of the next ones.
#[test]
fn fields_in_open_groups() {
    home();
    let (w, h) = (640u32, 352u32);
    let src = format!("{},tinterlace=mode=interleave_top,setfield=tff", source(w, h, "50", 72));
    for name in ["b_open_groups.mxf", "b_open_groups.mov", "b_open_groups.ts"] {
        let Some(p) = make(name, |o| {
            let x = "open-gop=1:keyint=12:min-keyint=12:scenecut=0:bframes=2:b-adapt=0:ref=2:tff=1";
            drop(run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-pix_fmt", "yuv422p10le", "-c:v", "libx264", "-preset", "veryfast", "-crf", "12", "-flags", "+ildct+ilme", "-x264-params", x, o]))
        }) else {
            return;
        };
        let luma = |f: &VideoFrame| f.pb.map_read(0, |d, row| (0..h as usize).flat_map(|y| d[y * row..][..w as usize * 2].to_vec()).collect::<Vec<u8>>()).unwrap();
        let get = |s: &Source, k: i64| s.get(k).map_or((None, true), |f| (Some(luma(&f)), f.concealed));
        // (a file of its own each time: what was opened before knows its pictures)
        let mut copies = 0;
        let mut open = |p: &Path| {
            copies += 1;
            let q = dir().join("out").join(format!("{}-{copies}-{name}", std::process::id()));
            std::fs::create_dir_all(q.parent().unwrap()).unwrap();
            std::fs::copy(p, &q).unwrap();
            open_video(&q, 0, OpenOptions::default()).unwrap()
        };
        let s = open(&p);
        assert!(!s.is_hardware());
        let n = s.frame_count();
        let whole: Vec<_> = (0..n).map(|k| get(&s, k)).collect();
        assert!(n == 36 && whole.iter().all(|x| !x.1), "{name}: {n} {:?}", whole.iter().map(|x| x.1).collect::<Vec<_>>());
        let track = pn_demux::open(&p).unwrap().nth(pn_demux::Kind::Video, 0).unwrap().clone();
        let syncs: Vec<usize> = (0..track.samples.len()).filter(|k| track.samples[*k].sync).collect();
        let leads: Vec<usize> = (0..track.samples.len()).filter(|k| syncs.iter().rev().find(|y| **y <= *k).is_some_and(|y| track.samples[*k].pts < track.samples[*y].pts)).collect();
        assert!(syncs.len() == 3 && leads.len() >= 2, "{syncs:?} {leads:?}");
        // each first of all, backwards, and by leaps
        for k in 0..n {
            assert!(get(&open(&p), k) == whole[k as usize], "picture {k}, asked for first");
        }
        for step in [35, 7, 13] {
            let s = open(&p);
            for i in 0..n {
                let k = i * step % n;
                assert!(get(&s, k) == whole[k as usize], "picture {k}, by {step}");
            }
        }
        let mut marked = 0;
        for back in 1..=3 {
            let bad = track.samples[syncs[1] - back];
            let mut d = std::fs::read(&p).unwrap();
            d[bad.offset as usize + 200..(bad.offset + bad.size as u64) as usize - 10].fill(0x55);
            let q = dir().join("out").join(format!("{}-{back}-{name}", std::process::id()));
            std::fs::create_dir_all(q.parent().unwrap()).unwrap();
            std::fs::write(&q, d).unwrap();
            for step in [1, 35, 7] {
                let s = open(&q);
                for i in 0..n {
                    let k = i * step % n;
                    let (g, says) = get(&s, k);
                    assert!(says || g == whole[k as usize].0, "{back} by {step}: picture {k} is another and nothing says so");
                    assert!(!says || k < 14, "{back} by {step}: picture {k} has nothing to do with it");
                    marked += says as u32;
                }
            }
            let _ = std::fs::remove_file(q);
        }
        assert!(marked > 6, "{marked}");
    }
}
