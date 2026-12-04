//! AV1 and VP9 on the processor: every sample is what another decoder makes of it, in order, backwards and after jumps; what the hardware decodes is the same
//! picture; tags come from the container, else from the stream; streams that were hurt are marked, and end.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

fn made(name: &str, src: &str, fmt: &str, more: &str) -> Option<PathBuf> {
    make(name, |o| {
        let src = format!("{src},format={fmt}");
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-threads", "4", "-pix_fmt", fmt];
        a.extend(more.split(' '));
        a.push(o);
        drop(run("ffmpeg", &a));
    })
}
/// What another decoder makes of it: every frame, plane after plane (two bytes a sample beyond 8 bits).
fn judge(p: &Path, fmt: &str) -> Vec<u8> {
    run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-fps_mode", "passthrough", "-pix_fmt", fmt, "-f", "rawvideo", "-"])
}
/// A decoded picture in the same form.
fn planar(f: &VideoFrame, bits: u32) -> Vec<u8> {
    let (w, h) = (f.crop[2] as usize, f.crop[3] as usize);
    let Layout::BiPlanar { chroma_w, chroma_h, bits: deep } = f.layout else { panic!("{:?}", f.layout) };
    let (cw, ch) = (w.div_ceil(chroma_w as usize), h.div_ceil(chroma_h as usize));
    let shift = 16 - bits;
    assert_eq!(deep > 8, bits > 8, "{:?}", f.layout);
    let mut o = vec![];
    f.pb.map_read(0, |d, row| {
        for y in 0..h {
            match bits {
                8 => o.extend_from_slice(&d[y * row..][..w]),
                _ => o.extend(d[y * row..][..w * 2].as_chunks::<2>().0.iter().flat_map(|v| (u16::from_le_bytes(*v) >> shift).to_le_bytes())),
            }
        }
    })
    .unwrap();
    f.pb.map_read(1, |d, row| {
        for k in 0..2 {
            for y in 0..ch {
                match bits {
                    8 => o.extend(d[y * row..][..cw * 2].as_chunks::<2>().0.iter().map(|v| v[k])),
                    _ => o.extend(d[y * row..][..cw * 4].as_chunks::<4>().0.iter().flat_map(|v| (u16::from_le_bytes([v[k * 2], v[k * 2 + 1]]) >> shift).to_le_bytes())),
                }
            }
        }
    })
    .unwrap();
    o
}
/// What the hardware is, is the same for all of them.
#[cfg(debug_assertions)]
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(debug_assertions)]
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
const MOVING: &str = "testsrc2=s=320x180:r=25:d=2";
const ODD: &str = "testsrc2=s=322x182:r=25:d=1";
const NOISY: &str = "testsrc2=s=640x360:r=25:d=1,noise=alls=20:allf=t";
const AOM: &str = "-c:v libaom-av1 -cpu-used 8 -g 20 -row-mt 1";
const SVT: &str = "-c:v libsvtav1 -preset 10 -g 20";
const VPX: &str = "-c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 20 -b:v 2M";

#[cfg(debug_assertions)]
/// Both codecs in every form that an encoder here writes: (name, source, pixels, encoder, bits).
fn kinds() -> Vec<(&'static str, &'static str, &'static str, String, u32)> {
    vec![
        ("av1_8.mkv", MOVING, "yuv420p", AOM.into(), 8),
        ("av1_10.mp4", MOVING, "yuv420p10le", AOM.into(), 10),
        ("av1_12.mkv", MOVING, "yuv420p12le", AOM.into(), 12),
        ("av1_422.mkv", MOVING, "yuv422p", AOM.into(), 8),
        ("av1_422_10.mp4", MOVING, "yuv422p10le", AOM.into(), 10),
        ("av1_444.mp4", MOVING, "yuv444p", AOM.into(), 8),
        ("av1_444_10.mkv", MOVING, "yuv444p10le", AOM.into(), 10),
        ("av1_444_12.mkv", MOVING, "yuv444p12le", AOM.into(), 12),
        ("av1_even.mp4", ODD, "yuv420p10le", SVT.into(), 10),
        ("av1_tiles.mkv", NOISY, "yuv420p", format!("{AOM} -tiles 4x2"), 8),
        ("av1_grain.mp4", NOISY, "yuv420p10le", format!("{SVT} -svtav1-params film-grain=20:lp=4"), 10),
        ("av1_hd.mp4", "testsrc2=s=1920x1080:r=30:d=1", "yuv420p10le", SVT.into(), 10),
        ("av1_super.mkv", NOISY, "yuv420p", format!("{SVT} -svtav1-params superres-mode=1:superres-denom=12:lp=4"), 8),
        ("av1_still.mkv", "testsrc2=s=320x180:r=25:d=0.04", "yuv420p", AOM.into(), 8),
        ("vp9_8.webm", MOVING, "yuv420p", VPX.into(), 8),
        ("vp9_10.webm", MOVING, "yuv420p10le", VPX.into(), 10),
        ("vp9_12.mkv", MOVING, "yuv420p12le", VPX.into(), 12),
        ("vp9_422.webm", MOVING, "yuv422p", VPX.into(), 8),
        ("vp9_444.webm", MOVING, "yuv444p", VPX.into(), 8),
        ("vp9_444_10.webm", MOVING, "yuv444p10le", VPX.into(), 10),
        ("vp9_altref.webm", NOISY, "yuv420p", "-c:v libvpx-vp9 -deadline good -cpu-used 5 -g 25 -b:v 1M -auto-alt-ref 1 -lag-in-frames 16".into(), 8),
        ("vp9_tiles.webm", "testsrc2=s=1280x720:r=25:d=1", "yuv420p", format!("{VPX} -tile-columns 2 -frame-parallel 1"), 8),
    ]
}
#[test]
#[cfg(debug_assertions)]
fn every_sample_as_another_decoder_has_it() {
    home();
    let _g = alone();
    // (nobody else opens these files in this program)
    let _a = inject::without_hardware("av1");
    let _v = inject::without_hardware("vp9");
    for (name, src, fmt, how, bits) in kinds() {
        let Some(p) = made(&format!("b_soft_{name}"), src, fmt, &how) else { return pn_base::skips::missing("ffmpeg") };
        let want = judge(&p, fmt);
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert!(!s.is_hardware(), "{name}");
        let n = s.frame_count();
        let one = want.len() / n as usize;
        assert_eq!(want.len(), one * n as usize, "{name}: {n} pictures");
        let is = |i: i64, how: &str| {
            let f = s.get(i).unwrap_or_else(|e| panic!("{name} {i} {how}: {e:#}"));
            assert!(!f.concealed, "{name} {i}");
            let got = planar(&f, bits);
            assert_eq!(got.len(), one, "{name}");
            let w = &want[i as usize * one..][..one];
            if got != w {
                let at = got.iter().zip(w).position(|(a, b)| a != b).unwrap();
                panic!("{name}: picture {i} ({how}) differs from byte {at} of {one} on");
            }
        };
        (0..n).for_each(|i| is(i, "in order"));
        cache::clear();
        (0..n).rev().for_each(|i| is(i, "backwards"));
        cache::clear();
        let mut r = Rng(7);
        (0..24).for_each(|_| is(r.below(n as usize) as i64, "by jumps"));
    }
}
/// What the chip of no Mac takes comes from the processor without anybody asking for it: the same samples, at the depth that they have.
#[test]
#[cfg(debug_assertions)]
fn what_the_chip_refuses() {
    home();
    let _g = alone();
    for (name, src, fmt, how, bits) in kinds().into_iter().filter(|k| k.2.contains("422") || k.2.contains("444") || k.4 > 10) {
        let Some(p) = made(&format!("b_rare_{name}"), src, fmt, &how) else { return pn_base::skips::missing("ffmpeg") };
        let want = judge(&p, fmt);
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let (n, v) = (s.frame_count(), s.info().clone());
        assert_eq!((v.bit_depth as u32, v.chroma), (bits, if fmt.contains("422") { 422 } else if fmt.contains("444") { 444 } else { 420 }), "{name}");
        let one = want.len() / n as usize;
        for i in [7, n - 1, 0] {
            let f = s.get(i).unwrap_or_else(|e| panic!("{name} {i}: {e:#}"));
            assert!(!f.concealed && planar(&f, bits) == want[i as usize * one..][..one], "{name} {i}, hardware {}", s.is_hardware());
        }
    }
}
/// What has no plane of its own: colours at half the lines (4:4:0), green, blue and red, and no colours.
#[test]
#[cfg(debug_assertions)]
fn what_has_no_planes() {
    home();
    let _g = alone();
    let _a = inject::without_hardware("av1");
    let _v = inject::without_hardware("vp9");
    // luma is exact, the colours between its lines
    let Some(p) = made("b_soft_440.webm", MOVING, "yuv440p", VPX) else { return pn_base::skips::missing("ffmpeg") };
    let want = judge(&p, "yuv440p");
    let f = open_video(&p, 0, OpenOptions::default()).and_then(|s| s.get(7)).unwrap();
    assert!(matches!(f.layout, Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 8 }), "{:?}", f.layout);
    let got = planar(&f, 8);
    let (w, h) = (320, 180);
    let w7 = &want[7 * w * h * 2..][..w * h * 2];
    assert_eq!(got[..w * h], w7[..w * h]);
    for k in 0..2 {
        let (c, half) = (&got[w * h * (1 + k)..][..w * h], &w7[w * h + w * h / 2 * k..][..w * h / 2]);
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (half[y / 2 * w + x] as u32, half[(if y % 2 == 0 { (y / 2).saturating_sub(1) } else { (y / 2 + 1).min(h / 2 - 1) }) * w + x] as u32);
                assert_eq!(c[y * w + x] as u32, (a * 3 + b + 2) / 4, "{x} {y}");
            }
        }
    }
    for (name, fmt, how, bits) in [("rgb.webm", "gbrp", VPX, 8u32), ("rgb10.webm", "gbrp10le", VPX, 10), ("rgb.mkv", "gbrp", AOM, 8), ("rgb10.mkv", "gbrp10le", AOM, 10)] {
        let Some(p) = made(&format!("b_soft_{name}"), MOVING, fmt, how) else { return };
        let want = judge(&p, fmt);
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        let f = s.get(7).unwrap();
        let full = s.info().tags.full_range;
        assert_eq!(f.layout, Layout::Rgba, "{name}");
        let deep = if bits > 8 { 2 } else { 1 };
        let one = &want[7 * w * h * 3 * deep..][..w * h * 3 * deep];
        let at = |plane: usize, i: usize| if deep == 1 { one[plane * w * h + i] as f64 } else { u16::from_le_bytes([one[(plane * w * h + i) * 2], one[(plane * w * h + i) * 2 + 1]]) as f64 };
        let (top, step) = (((1u32 << bits) - 1) as f64, (1u32 << (bits - 8)) as f64);
        let code = f.pb.format().to_be_bytes();
        let mut worst = 0f64;
        f.pb.map_read(0, |d, row| {
            for i in 0..w * h {
                let (x, y) = (i % w, i / w);
                // red, green, blue of the file: planes 2, 0, 1
                for (c, plane) in [2usize, 0, 1].iter().enumerate() {
                    let got = match &code {
                        b"BGRA" => d[y * row + x * 4 + 2 - c] as f64 / 255.0,
                        b"l64r" => u16::from_le_bytes([d[y * row + x * 8 + c * 2], d[y * row + x * 8 + c * 2 + 1]]) as f64 / 65535.0,
                        _ => half::f16::from_le_bytes([d[y * row + x * 8 + c * 2], d[y * row + x * 8 + c * 2 + 1]]).to_f64(),
                    };
                    let v = at(*plane, i);
                    let v = if full { v / top } else { (v - 16.0 * step) / (219.0 * step) };
                    worst = worst.max((got - v).abs() * top);
                }
            }
        })
        .unwrap();
        assert!(worst < 0.6, "{name}: {worst} codes off, full {full}");
    }
    for (name, fmt, how, bits) in [("grey.mkv", "gray", AOM, 8u32), ("grey10.mkv", "gray10le", AOM, 10)] {
        let Some(p) = made(&format!("b_soft_{name}"), MOVING, fmt, how) else { return };
        let want = judge(&p, fmt);
        let f = open_video(&p, 0, OpenOptions::default()).and_then(|s| s.get(7)).unwrap();
        let got = planar(&f, bits);
        let one = w * h * if bits > 8 { 2 } else { 1 };
        assert_eq!(got[..one], want[7 * one..][..one], "{name}");
        let grey = if bits == 8 { got[one..].iter().all(|b| *b == 128) } else { got[one..].as_chunks::<2>().0.iter().all(|b| u16::from_le_bytes(*b) == 512) };
        assert!(grey, "{name}");
    }
}
/// The hardware and the processor make the same of a stream, and what this Mac has is asked for when it runs.
#[test]
#[cfg(debug_assertions)]
fn hardware_and_processor_agree() {
    home();
    let _g = alone();
    let kinds: Vec<_> = kinds().into_iter().filter(|k| k.4 <= 10 && matches!(k.2, "yuv420p" | "yuv420p10le")).collect();
    let mut by_hardware = 0;
    for (name, src, fmt, how, bits) in kinds {
        let Some(p) = made(&format!("b_both_{name}"), src, fmt, &how) else { return pn_base::skips::missing("ffmpeg") };
        let of = |p: &Path| {
            let s = open_video(p, 0, OpenOptions::default()).unwrap();
            let v: Vec<Vec<u8>> = (0..s.frame_count()).step_by(5).map(|i| planar(&*s.get(i).unwrap(), bits)).collect();
            (s.is_hardware(), v)
        };
        let (hard, a) = of(&p);
        // (another file, so that another source is opened)
        let q = p.with_file_name(format!("b_both_soft_{name}"));
        std::fs::copy(&p, &q).unwrap();
        let _w = [inject::without_hardware("av1"), inject::without_hardware("vp9")];
        let (soft, b) = of(&q);
        assert!(!soft, "{name}");
        by_hardware += hard as usize;
        for (i, (a, b)) in a.iter().zip(&b).enumerate() {
            let far = a.iter().zip(b).filter(|(a, b)| a != b).count();
            assert_eq!(far, 0, "{name}: picture {}: {far} of {} bytes differ (hardware {hard})", i * 5, a.len());
        }
        assert_eq!(a.len(), b.len());
    }
    println!("{by_hardware} by the hardware");
}
/// Sizes that hardware has limits of: whoever decodes them, every picture is right.
#[test]
fn small_and_large() {
    home();
    let mut told = vec![];
    for (w, h) in [(16, 16), (18, 34), (32, 18), (64, 64), (66, 66), (130, 98), (256, 64), (64, 256), (8192, 4352), (4352, 8192)] {
        let src = format!("testsrc2=s={w}x{h}:r=25:d=0.2");
        for (name, how, fmt) in [("mkv", AOM, "yuv420p"), ("webm", VPX, "yuv420p"), ("mp4", AOM, "yuv420p10le")] {
            if w * h > 4_000_000 && how == AOM {
                continue;
            }
            let Some(p) = made(&format!("b_size_{w}x{h}.{name}"), &src, fmt, how) else { return pn_base::skips::missing("ffmpeg") };
            let bits = if fmt.ends_with("le") { 10 } else { 8 };
            let want = judge(&p, fmt);
            let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{w}x{h} {name}: {e:#}"));
            let n = s.frame_count();
            for i in 0..n {
                let f = s.get(i).unwrap_or_else(|e| panic!("{w}x{h} {name} {i}: {e:#}"));
                assert!(planar(&f, bits) == want[want.len() / n as usize * i as usize..][..want.len() / n as usize], "{w}x{h} {name} {i}, hardware {}", s.is_hardware());
            }
            told.push(format!("{w}x{h} {name} {}", s.is_hardware()));
        }
    }
    println!("{}", told.join(", "));
}
/// Tags: of the container, else of the stream.
#[test]
#[cfg(debug_assertions)]
fn tags_of_container_and_stream() {
    home();
    let _g = alone();
    let hdr = "setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc:range=tv";
    for (name, src, how, want) in [
        ("b_tagged_av1.mp4", format!("{MOVING},{hdr}"), AOM, (9u16, 16u16, 9u16, false)),
        // (Matroska without a Colour element: what the sequence header says)
        ("b_tagged_av1.mkv", format!("{MOVING},{hdr}"), AOM, (9, 16, 9, false)),
        ("b_tagged_vp9.webm", format!("{MOVING},setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc:range=pc"), VPX, (9, 16, 9, true)),
    ] {
        let Some(p) = made(name, &src, "yuv420p10le", how) else { return pn_base::skips::missing("ffmpeg") };
        let t = probe(&p).unwrap().video[0].tags.clone();
        assert_eq!((t.primaries, t.matrix, t.full_range), (want.0, want.2, want.3), "{name}: {t:?}");
        assert_eq!(t.transfer, want.1, "{name}: {t:?}");
        // the same stream in a container that says nothing
        let bare = p.with_file_name(format!("bare_{name}")).with_extension("ivf");
        if !bare.exists() {
            drop(run("ffmpeg", &["-v", "error", "-y", "-i", p.to_str().unwrap(), "-c", "copy", bare.to_str().unwrap()]));
        }
        let (codec, samples) = ivf(&std::fs::read(&bare).unwrap());
        let silent = p.with_file_name(format!("silent_{name}")).with_extension("mkv");
        std::fs::write(&silent, matroska(codec, 320, 180, &samples)).unwrap();
        let t = probe(&silent).unwrap().video[0].tags.clone();
        // (a stream of VP9 says nothing of the transfer)
        assert_eq!((t.primaries, t.matrix, t.full_range), (want.0, want.2, want.3), "{name}, of the stream: {t:?}");
        assert!(codec == "V_VP9" || t.transfer == want.1, "{name}, of the stream: {t:?}");
    }
}
fn ivf(d: &[u8]) -> (&'static str, Vec<Vec<u8>>) {
    let (mut at, mut v) = (32, vec![]);
    while at + 12 <= d.len() {
        let n = u32::from_le_bytes(d[at..at + 4].try_into().unwrap()) as usize;
        v.push(d[at + 12..at + 12 + n].to_vec());
        at += 12 + n;
    }
    (if &d[8..12] == b"AV01" { "V_AV1" } else { "V_VP9" }, v)
}
/// A Matroska file with a track of pictures that says its size and nothing else.
fn matroska(codec: &str, w: u32, h: u32, samples: &[Vec<u8>]) -> Vec<u8> {
    fn el(id: &[u8], d: &[u8]) -> Vec<u8> {
        let mut o = id.to_vec();
        o.extend((d.len() as u64 | 1 << 56).to_be_bytes());
        o.extend(d);
        o
    }
    let video = [el(&[0xb0], &w.to_be_bytes()), el(&[0xba], &h.to_be_bytes())].concat();
    let track = [el(&[0xd7], &[1]), el(&[0x73, 0xc5], &[1]), el(&[0x83], &[1]), el(&[0x86], codec.as_bytes()), el(&[0x23, 0xe3, 0x83], &40_000_000u32.to_be_bytes()), el(&[0xe0], &video)].concat();
    let info = [el(&[0x2a, 0xd7, 0xb1], &1_000_000u32.to_be_bytes())].concat();
    let mut blocks = el(&[0xe7], &[0]);
    for (i, s) in samples.iter().enumerate().take(50) {
        let key = if i == 0 { 0x80 } else { 0 };
        blocks.extend(el(&[0xa3], &[&[0x81][..], &((i * 40) as u16).to_be_bytes(), &[key], s].concat()));
    }
    let segment = [el(&[0x15, 0x49, 0xa9, 0x66], &info), el(&[0x16, 0x54, 0xae, 0x6b], &el(&[0xae], &track)), el(&[0x1f, 0x43, 0xb6, 0x75], &blocks)].concat();
    let head = el(&[0x1a, 0x45, 0xdf, 0xa3], &[el(&[0x42, 0x82], b"matroska"), el(&[0x42, 0x87], &[4]), el(&[0x42, 0x85], &[2])].concat());
    [head, el(&[0x18, 0x53, 0x80, 0x67], &segment)].concat()
}
/// Files that were hurt: no panic, an end, and pictures that are wrong are marked or an error, until the next one that stands alone.
#[test]
#[cfg(debug_assertions)]
fn hurt_streams_are_marked() {
    home();
    let _g = alone();
    let _a = inject::without_hardware("av1");
    let _v = inject::without_hardware("vp9");
    let mut r = Rng(11);
    let mut seen = 0;
    for (name, how, fmt) in [("b_hurt.mkv", AOM, "yuv420p"), ("b_hurt10.mkv", AOM, "yuv420p10le"), ("b_hurt.webm", VPX, "yuv420p")] {
        let Some(p) = made(name, MOVING, fmt, how) else { return pn_base::skips::missing("ffmpeg") };
        let bits = if fmt.ends_with("le") { 10 } else { 8 };
        let want = judge(&p, fmt);
        let good = std::fs::read(&p).unwrap();
        let c = pn_demux::open(&p).unwrap();
        let t = c.nth(pn_demux::Kind::Video, 0).unwrap().clone();
        for k in 0..24 {
            let mut d = good.clone();
            // a sample of the first group: its first bytes are noise (what no decoder takes), or all but them
            let hit = 3 + r.below(12);
            let s = &t.samples[hit];
            let (from, n) = if k % 2 == 0 { (s.offset as usize, (s.size as usize).min(8)) } else { (s.offset as usize + s.size as usize / 2, s.size as usize / 2) };
            for b in &mut d[from..from + n] {
                *b = r.below(256) as u8;
            }
            let q = p.with_file_name(format!("{k}-{name}"));
            std::fs::write(&q, &d).unwrap();
            let Ok(src) = open_video(&q, 0, OpenOptions::default()) else { continue };
            let one = want.len() / t.samples.len();
            // (what the decoder takes all the same is no damage that anybody could know of)
            let mut gone = false;
            for i in 0..src.frame_count().min(50) {
                match src.get(i) {
                    // before it nothing is hurt, and behind the next key frame nothing is any more
                    Ok(f) if (i as usize) < hit || i >= 20 && t.samples[20].sync => {
                        assert!(!f.concealed, "{name} {k}: picture {i}, hurt is {hit}");
                        assert_eq!(planar(&f, bits), want[i as usize * one..][..one], "{name} {k}: picture {i}");
                    }
                    Ok(f) => assert!(f.concealed || !gone, "{name} {k}: picture {i} refers to {hit}, which is gone"),
                    Err(e) => {
                        assert!((i as usize) >= hit && i < 20, "{name} {k}: picture {i}, hurt is {hit}: {e:#}");
                        gone = true;
                        seen += 1;
                    }
                }
            }
            std::fs::remove_file(&q).unwrap();
        }
    }
    assert!(seen > 20, "{seen} pictures were refused: the damage is none");
}
/// How fast the processor is: `cargo test --release ... -- --ignored`, with `tools/perf/quiet`.
#[test]
#[ignore]
fn speed() {
    home();
    for (name, src, fmt, how) in [
        ("b_speed_av1.mp4", "testsrc2=s=3840x2160:r=60:d=2,noise=alls=10:allf=t", "yuv420p10le", "-c:v libsvtav1 -preset 12 -b:v 40M -g 60"),
        ("b_speed_av1_444.mp4", "testsrc2=s=1920x1080:r=60:d=2,noise=alls=10:allf=t", "yuv444p10le", "-c:v libaom-av1 -cpu-used 8 -usage realtime -b:v 20M -g 60 -tiles 4x1 -row-mt 1"),
        ("b_speed_vp9.webm", "testsrc2=s=3840x2160:r=60:d=2,noise=alls=10:allf=t", "yuv420p10le", "-c:v libvpx-vp9 -deadline realtime -cpu-used 8 -row-mt 1 -tile-columns 3 -b:v 40M -g 60"),
    ] {
        let Some(p) = made(name, src, fmt, how) else { return };
        for soft in [false, true] {
            #[cfg(debug_assertions)]
            let _w = soft.then(|| [inject::without_hardware("av1"), inject::without_hardware("vp9")]);
            if cfg!(not(debug_assertions)) && soft {
                continue;
            }
            let q = p.with_file_name(format!("{soft}_{name}"));
            std::fs::copy(&p, &q).unwrap();
            let s = open_video(&q, 0, OpenOptions::default()).unwrap();
            let n = s.frame_count();
            let t = std::time::Instant::now();
            for i in 0..n {
                s.hint(1, i, 1, 8, 1);
                let f = s.get(i).unwrap();
                assert!(!f.concealed);
            }
            println!("{name}: {} {:.1} pictures a second", if s.is_hardware() { "hardware" } else { "processor" }, n as f64 / t.elapsed().as_secs_f64());
            cache::clear();
        }
    }
}
