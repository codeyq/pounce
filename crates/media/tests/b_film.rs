//! DPX and Cineon (fmt-dpx): every code of 10, 12 and 16 bits as it was written, read here and by others; files of others in every way they lie; what the
//! headers say (space, rate, timecode); damage.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn work(name: &str) -> PathBuf {
    home();
    let d = dir().join("out").join(format!("{}-film-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Codes of `bits` bits that visit every value.
fn codes(w: u32, h: u32, bits: u32) -> Vec<[u16; 3]> {
    let n = 1u32 << bits;
    (0..w * h).map(|i| [i * 3, i * 3 + 1, i * 3 + 2].map(|k| ((k * 7919) % n) as u16)).collect()
}
fn image(w: u32, h: u32, c: &[[u16; 3]], bits: u32, space: &str) -> Image {
    let max = ((1u32 << bits) - 1) as f32;
    Image { w, h, px: c.iter().map(|p| [p[0] as f32 / max, p[1] as f32 / max, p[2] as f32 / max, 1.0]).collect(), color_space: space.into() }
}
fn read_codes(i: &Image, bits: u32) -> Vec<[u16; 3]> {
    let max = ((1u32 << bits) - 1) as f32;
    i.px.iter().map(|p| [0, 1, 2].map(|c| (p[c] * max).round() as u16)).collect()
}
/// What ffmpeg decodes, as red, green, blue. None: there is no ffmpeg.
fn ffmpeg_codes(p: &Path, bits: u32) -> Option<Vec<[u16; 3]>> {
    // (it has no decoder for Cineon)
    if !have_ffmpeg() || p.extension().is_some_and(|e| e == "cin") {
        return None;
    }
    let pix = match bits {
        8 => "rgb24",
        10 => "gbrp10le",
        12 => "gbrp12le",
        _ => "rgb48le",
    };
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-i"]).arg(p).args(["-f", "rawvideo", "-pix_fmt", pix, "-"]).output().unwrap();
    assert!(o.status.success(), "{}: {}", p.display(), String::from_utf8_lossy(&o.stderr));
    let d = o.stdout;
    let v: Vec<u16> = if bits == 8 { d.iter().map(|b| *b as u16).collect() } else { d.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect() };
    Some(if matches!(bits, 8 | 16) {
        v.as_chunks::<3>().0.to_vec()
    } else {
        let n = v.len() / 3;
        (0..n).map(|i| [v[2 * n + i], v[i], v[n + i]]).collect()
    })
}
/// What ImageMagick decodes of 16 bits a code (the codes, not what it makes of film log), as codes of `bits`. None: it is not there.
fn magick_codes(p: &Path, bits: u32) -> Option<Vec<[u16; 3]>> {
    let o = Command::new("magick").arg(p).args(["-set", "colorspace", "sRGB", "-depth", "16", "-endian", "LSB", "rgb:-"]).output().ok()?;
    assert!(o.status.success(), "{}: {}", p.display(), String::from_utf8_lossy(&o.stderr));
    let max = ((1u32 << bits) - 1) as f64;
    let v: Vec<u16> = o.stdout.as_chunks::<2>().0.iter().map(|b| (u16::from_le_bytes(*b) as f64 * max / 65535.0).round() as u16).collect();
    Some(v.as_chunks::<3>().0.to_vec())
}
#[test]
fn every_code_comes_back_here_and_elsewhere() {
    let d = work("codes");
    for (f, bits, name, space) in [
        (ImageFormat::Dpx10, 10, "a10.dpx", "rec709"),
        (ImageFormat::Dpx12, 12, "a12.dpx", "rec709"),
        (ImageFormat::Dpx16, 16, "a16.dpx", "rec709"),
        (ImageFormat::Dpx10, 10, "log10.dpx", "cineon"),
        (ImageFormat::Dpx16, 16, "lin16.dpx", "linear-rec709"),
        (ImageFormat::Cineon, 10, "a.cin", "cineon"),
    ] {
        // lines of every remainder of three, all codes of 10 and 12 bits, every third line of 16
        for w in [301u32, 302, 303] {
            let h = (1u32 << bits.min(13)).div_ceil(w) + 1;
            let want = codes(w, h, bits);
            let p = d.join(name);
            save_image(&p, &image(w, h, &want, bits, space), f, 1.0).unwrap();
            let r = load_image(&p).unwrap();
            assert_eq!((r.w, r.h, r.color_space.as_str()), (w, h, space), "{name}");
            assert!(read_codes(&r, bits) == want, "{name} {w}: codes differ here");
            let m = probe(&p).unwrap();
            assert_eq!((m.video[0].bit_depth as u32, m.color_space.as_str(), m.is_still()), (bits, space, true), "{name}");
            if let Some(x) = ffmpeg_codes(&p, bits) {
                assert!(x == want, "{name} {w}: ffmpeg reads other codes");
            }
            // (it ends lines with a sample instead of a word)
            let tight = bits > 10 && w % 2 == 1;
            if let Some(x) = magick_codes(&p, bits).filter(|_| !tight) {
                assert!(x == want, "{name} {w}: ImageMagick reads other codes");
            }
            // as pictures of a clip: 16 bits hold every code
            let s = open_video(&p, 0, OpenOptions::default()).unwrap();
            let g = s.get(0).unwrap();
            let max = ((1u32 << bits) - 1) as f64;
            g.pb.map_read(0, |px, row| {
                for (i, c) in want.iter().enumerate() {
                    let at = i / w as usize * row + i % w as usize * 8;
                    for k in 0..3 {
                        let v = u16::from_le_bytes([px[at + k * 2], px[at + k * 2 + 1]]);
                        assert_eq!((v as f64 * max / 65535.0).round() as u16, c[k], "{name}: pixel {i}");
                    }
                }
            })
            .unwrap();
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
/// Files of ffmpeg and ImageMagick, in both byte orders, of every depth; luma; with alpha.
#[test]
fn files_of_others() {
    let d = work("others");
    let mut seen = 0;
    for (pix, bits) in [("gbrp10be", 10), ("gbrp10le", 10), ("gbrp12be", 12), ("gbrp12le", 12), ("rgb48be", 16), ("rgb48le", 16), ("rgb24", 8), ("rgba", 8), ("rgba64be", 16), ("rgba64le", 16), ("gray", 8), ("gray16be", 16)] {
        let p = d.join(format!("ff-{pix}.dpx"));
        if !have_ffmpeg() {
            break;
        }
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=317x93,format=gbrp16le,noise=alls=40:allf=t", "-frames:v", "1", "-pix_fmt", pix, "-c:v", "dpx", p.to_str().unwrap()]);
        let r = load_image(&p).unwrap_or_else(|e| panic!("{pix}: {e:#}"));
        assert!(Some(read_codes(&r, bits)) == ffmpeg_codes(&p, bits), "{pix}");
        assert_eq!((probe(&p).unwrap().video[0].bit_depth as u32, probe(&p).unwrap().video[0].alpha), (bits, pix.contains("rgba")), "{pix}");
        seen += 1;
    }
    for (name, depth, bits, args) in [("m8.dpx", "8", 8, &[][..]), ("m10.dpx", "10", 10, &[]), ("m12.dpx", "12", 12, &[]), ("m16.dpx", "16", 16, &[]), ("m10le.dpx", "10", 10, &["-endian", "LSB"]), ("m.cin", "10", 10, &[]), ("g10.dpx", "10", 10, &["-colorspace", "Gray"])] {
        let p = d.join(name);
        let o = Command::new("magick").args(["-size", "131x67", "plasma:fractal", "-seed", "7"]).args(args).args(["-depth", depth]).arg(&p).output();
        if !o.is_ok_and(|o| o.status.success()) {
            eprintln!("no ImageMagick");
            break;
        }
        let r = load_image(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let ours = read_codes(&r, bits);
        let theirs = magick_codes(&p, bits).unwrap();
        let off = ours.iter().zip(&theirs).filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 0)).count();
        assert_eq!(off, 0, "{name}: {off} of {}", ours.len());
        seen += 1;
    }
    println!("{seen} files of others");
    std::fs::remove_dir_all(d).unwrap();
}
/// Words that are packed without a gap, both byte orders, method B, padded lines, and colours in elements of their own: laid out by hand; what ffmpeg reads of
/// them is what is read here, where it reads them.
#[test]
fn every_way_that_lines_lie() {
    let d = work("ways");
    let (w, h) = (53u32, 17u32);
    for (name, bits, packing, le, pad) in [
        ("packed10", 10u32, 0u16, false, 0u32),
        ("packed10le", 10, 0, true, 0),
        ("packed12", 12, 0, false, 0),
        ("packed12le", 12, 0, true, 0),
        ("b10", 10, 2, false, 0),
        ("b10le", 10, 2, true, 0),
        ("b12", 12, 2, true, 0),
        ("a12le", 12, 1, true, 0),
        ("padded10", 10, 1, false, 24),
        ("padded16", 16, 0, false, 64),
    ] {
        let want = codes(w, h, bits);
        let mut v = encode_image(&image(w, h, &want, bits, "rec709"), if bits == 10 { ImageFormat::Dpx10 } else if bits == 12 { ImageFormat::Dpx12 } else { ImageFormat::Dpx16 }, 1.0).unwrap();
        v.truncate(2048);
        v[804..806].copy_from_slice(&packing.to_be_bytes());
        v[812..816].copy_from_slice(&pad.to_be_bytes());
        if le {
            // the header turned round, field by field
            v[0..4].reverse();
            for o in [4usize, 16, 20, 24, 28, 660, 772, 776, 780, 784, 788, 792, 796, 808, 812, 816, 1628, 1632, 1724, 1920, 1940] {
                v[o..o + 4].reverse();
            }
            for o in [768usize, 770, 804, 806] {
                v[o..o + 2].reverse();
            }
        }
        let n32 = |x: u32| if le { x.to_le_bytes() } else { x.to_be_bytes() };
        let n16 = |x: u16| if le { x.to_le_bytes() } else { x.to_be_bytes() };
        for line in want.chunks(w as usize) {
            let flat: Vec<u32> = line.iter().flatten().map(|c| *c as u32).collect();
            let start = v.len();
            match (bits, packing) {
                (_, 0) if bits < 16 => {
                    let (mut acc, mut n) = (0u64, 0);
                    for c in flat {
                        acc |= (c as u64) << n;
                        n += bits;
                        while n >= 32 {
                            v.extend(n32(acc as u32));
                            acc >>= 32;
                            n -= 32;
                        }
                    }
                    if n > 0 {
                        v.extend(n32(acc as u32));
                    }
                }
                (10, p) => flat.chunks(3).for_each(|c| v.extend(n32((c[0] << 20 | c[1] << 10 | c[2]) << if p == 1 { 2 } else { 0 }))),
                (12, p) => flat.iter().for_each(|c| v.extend(n16((*c << if p == 1 { 4 } else { 0 }) as u16))),
                _ => flat.iter().for_each(|c| v.extend(n16(*c as u16))),
            }
            let n = (v.len() - start).next_multiple_of(4) + pad as usize;
            v.resize(start + n, 0);
        }
        let p = d.join(format!("{name}.dpx"));
        std::fs::write(&p, &v).unwrap();
        let r = load_image(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert!(read_codes(&r, bits) == want, "{name}");
        // (packed words and paddings are not for every reader)
        if matches!(name, "b10" | "b10le" | "b12" | "a12le") {
            let x = ffmpeg_codes(&p, bits);
            if name.starts_with("a12") {
                assert!(x.is_none_or(|x| x == want), "{name}: ffmpeg");
            }
        }
        // cut short: said, not shown
        std::fs::write(&p, &v[..v.len() * 2 / 3]).unwrap();
        assert!(load_image(&p).is_err_and(|e| format!("{e:#}").contains("truncated")), "{name}");
    }
    // a colour in each of three elements
    let want = codes(w, h, 10);
    let mut v = encode_image(&image(w, h, &want, 10, "rec709"), ImageFormat::Dpx10, 1.0).unwrap();
    v.truncate(2048);
    v[770..772].copy_from_slice(&3u16.to_be_bytes());
    let first: Vec<u8> = v[780..852].to_vec();
    let row = (w as usize).div_ceil(3) * 4;
    for k in 0..3usize {
        let o = 780 + k * 72;
        v[o..o + 72].copy_from_slice(&first);
        v[o + 20] = k as u8 + 1;
        v[o + 28..o + 32].copy_from_slice(&((2048 + k * row * h as usize) as u32).to_be_bytes());
    }
    for k in 0..3 {
        for line in want.chunks(w as usize) {
            for c in line.chunks(3) {
                let at = |i: usize| c.get(i).map_or(0, |p| p[k] as u32);
                v.extend((at(2) << 22 | at(1) << 12 | at(0) << 2).to_be_bytes());
            }
        }
    }
    let p = d.join("apart.dpx");
    std::fs::write(&p, &v).unwrap();
    assert!(read_codes(&load_image(&p).unwrap(), 10) == want, "apart");
    std::fs::remove_dir_all(d).unwrap();
}
/// Numbered files are a clip: its rate and timecode are those of the headers, its space is what they state, its pictures come in their order.
#[test]
fn runs_have_their_headers() {
    let d = work("runs");
    let rate = FrameRate::new(24_000, 1001);
    for (f, ext, space) in [(ImageFormat::Dpx10, "dpx", "cineon"), (ImageFormat::Dpx16, "dpx", "linear-rec709"), (ImageFormat::Cineon, "cin", "cineon")] {
        let sub = d.join(format!("{f:?}-{space}"));
        std::fs::create_dir_all(&sub).unwrap();
        for n in 0..5i64 {
            let grey = 0.2 + 0.1 * n as f32;
            let mut v = encode_image(&Image { w: 64, h: 36, px: vec![[grey, grey, grey, 1.0]; 64 * 36], color_space: space.into() }, f, 1.0).unwrap();
            stamp_timecode(&mut v, f, 86_400 + n, rate, false);
            std::fs::write(sub.join(format!("shot.{:04}.{ext}", 100 + n)), v).unwrap();
        }
        let p = sub.join(format!("shot.0102.{ext}"));
        let m = probe(&p).unwrap();
        assert_eq!((m.container.as_str(), m.video[0].frames, m.video[0].rate, m.color_space.as_str()), ("image_sequence", 5, rate, space), "{ext} {space}");
        let tc = (m.start_tc, m.tc_rate);
        // (Cineon has no place for one: the numbers of the files count)
        assert_eq!(tc, (Some(if ext == "dpx" { 86_400 } else { 100 }), Some(rate)), "{ext}");
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        for n in [0i64, 4, 2, 1, 3] {
            let g = s.get(n).unwrap();
            let got = g.pb.map_read(0, |d, _| u16::from_le_bytes([d[2], d[3]]) as f32 / 65535.0).unwrap();
            assert!((got - (0.2 + 0.1 * n as f32)).abs() < 0.001, "{ext}: picture {n} is {got}");
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
