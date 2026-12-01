//! Codecs of broadcast cameras in MXF (fmt-xdcam-avcintra): ramps within a few codes, fields in their order, every picture found.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};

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
        c("xavc_long", hd, None, 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "10", "-g", "12", "-bf", "2"], 4.0),
        c("xavc_long_t", hd, Some(true), 10, 422, "yuv422p10le", &["-c:v", "libx264", "-threads", "4", "-preset", "veryfast", "-crf", "10", "-g", "12", "-bf", "2", "-x264opts", "tff=1"], 4.0),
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
/// Interlaced H.264 of more than 8 bits or 4:2:0: what the system has no decoder for is refused with its reason, never shown as something else.
fn refused(p: &Path, c: &Case) -> bool {
    match open_video(p, 0, OpenOptions::default()) {
        Ok(_) => false,
        Err(e) => {
            assert!(c.fields.is_some() && c.args.contains(&"libx264") && (c.bits > 8 || c.chroma > 420), "{}: {e:#}", c.name);
            assert_eq!(MediaError::of(&e), Some(Fault::Decoder), "{}", c.name);
            let want = format!("interlaced H.264 of {} bit 4:2:{} is not decoded by this Mac", c.bits, if c.chroma == 420 { 0 } else { 2 });
            assert!(format!("{e:#}").contains(&want), "{e:#}");
            true
        }
    }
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
            if refused(&to, c) {
                continue;
            }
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
            if refused(&r, c) {
                assert!(refused(&m, c));
                return println!("{}: this Mac has no decoder", c.name);
            }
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
