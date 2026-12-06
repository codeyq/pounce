//! Uncompressed RGB in AVI (fmt-mpeg2-dv): every number of bits that a bitmap has, lines from below and from above, palettes and masks; what is not read is named.
mod common;
use common::*;
use pn_media::*;
use std::path::PathBuf;
use std::process::Command;

fn le(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}
fn chunk(id: &[u8; 4], d: &[u8]) -> Vec<u8> {
    [&id[..], &(d.len() as u32).to_le_bytes(), d, &[0][..d.len() % 2]].concat()
}
fn list(id: &[u8; 4], d: &[u8]) -> Vec<u8> {
    chunk(b"LIST", &[&id[..], d].concat())
}
/// A file with the chunks of one stream of pictures; `format`: what stands behind the size of its bitmap (planes and bits, what it is coded in, masks or a palette).
fn avi(w: u32, h: i32, bits: u16, coded: [u8; 4], colors: u32, behind: &[u8], chunks: &[(&[u8; 4], Vec<u8>)], indexed: bool) -> Vec<u8> {
    let n = chunks.iter().filter(|c| c.0 != b"00pc").count() as u32;
    let big = chunks.iter().map(|c| c.1.len()).max().unwrap() as u32;
    let head = chunk(b"avih", &le(&[40_000, big * 25, 0, 0x10, n, 0, 1, big, w, h.unsigned_abs(), 0, 0, 0, 0]));
    let stream = chunk(b"strh", &[&b"vidsDIB "[..], &le(&[0, 0, 0, 1, 25, 0, n, big, 10_000, 0, 0, w | h.unsigned_abs() << 16])].concat());
    let format = chunk(b"strf", &[&le(&[40, w, h as u32, 1 | (bits as u32) << 16])[..], &coded, &le(&[big, 0, 0, colors, 0]), behind].concat());
    let (mut movi, mut index) = (vec![], vec![]);
    for (id, c) in chunks {
        index.extend([&id[..], &le(&[0x10, movi.len() as u32 + 4, c.len() as u32])].concat());
        movi.extend(chunk(id, c));
    }
    let idx = if indexed { chunk(b"idx1", &index) } else { vec![] };
    chunk(b"RIFF", &[&b"AVI "[..], &list(b"hdrl", &[&head[..], &list(b"strl", &[stream, format].concat())].concat()), &list(b"movi", &movi), &idx].concat())
}
fn put(name: &str, d: &[u8]) -> PathBuf {
    home();
    let out = dir().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let p = out.join(format!("{}-{name}.avi", std::process::id()));
    std::fs::write(&p, d).unwrap();
    p
}
/// Red, green and blue of every place.
fn shown(p: &std::path::Path, k: i64) -> Vec<[u8; 3]> {
    let s = open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let f = s.get(k).unwrap();
    assert!(!f.concealed);
    let (w, h) = (f.pb.width() as usize, f.pb.height() as usize);
    f.pb.map_read(0, |d, row| (0..w * h).map(|i| { let o = i / w * row + i % w * 4; [d[o + 2], d[o + 1], d[o]] }).collect()).unwrap()
}
const W: usize = 37;
const H: usize = 18;
/// Lines as a file has them, whole words each.
fn lines(below: bool, of: impl Fn(usize, usize) -> u64, bits: usize) -> Vec<u8> {
    let row = (W * bits).div_ceil(32) * 4;
    let mut d = vec![0u8; row * H];
    for y in 0..H {
        let line = &mut d[(if below { H - 1 - y } else { y }) * row..][..row];
        for x in 0..W {
            let v = of(x, y);
            match bits {
                1 | 2 | 4 | 8 => line[x * bits / 8] |= (v as u8) << (8 - bits - x * bits % 8),
                _ => line[x * bits / 8..][..bits / 8].copy_from_slice(&v.to_le_bytes()[..bits / 8]),
            }
        }
    }
    d
}
/// By hand: each number of bits, from below and from above, in a width whose lines have to be filled.
#[test]
fn every_number_of_bits_both_ways_up() {
    let color = |n: usize| [(n * 53 % 256) as u8, (n * 91 % 256) as u8, (n * 29 + 7) as u8];
    let code = |x: usize, y: usize, k: usize| (x * 5 + y * 11 + k * 3) as u64;
    for below in [true, false] {
        let h = if below { H as i32 } else { -(H as i32) };
        for bits in [1usize, 2, 4, 8] {
            // (a palette that is shorter than it could be: 0 in the number of colours means all of them)
            let colors = if bits == 8 { 200 } else { 1usize << bits };
            let of = |x: usize, y: usize| code(x, y, 0) % colors as u64;
            let palette: Vec<u8> = (0..colors).flat_map(|n| { let [r, g, b] = color(n); [b, g, r, 0] }).collect();
            let p = put(&format!("n{bits}-{below}"), &avi(W as u32, h, bits as u16, [0; 4], if bits == 8 { 200 } else { 0 }, &palette, &[(b"00db", lines(below, of, bits))], true));
            let got = shown(&p, 0);
            assert!((0..W * H).all(|i| got[i] == color(of(i % W, i / W) as usize)), "{bits} bits, below {below}");
            std::fs::remove_file(p).unwrap();
        }
        let of5 = |v: u64, max: u64| ((v * 255 + max / 2) / max) as u8;
        for (name, coded, masks, bits, shift) in [
            ("555", [0u8; 4], vec![], 16usize, [(10u64, 31u64), (5, 31), (0, 31)]),
            ("565", [3, 0, 0, 0], vec![0xf800u32, 0x7e0, 0x1f], 16, [(11, 31), (5, 63), (0, 31)]),
            ("m555", [3, 0, 0, 0], vec![0x7c00, 0x3e0, 0x1f], 16, [(10, 31), (5, 31), (0, 31)]),
            ("24", [0; 4], vec![], 24, [(16, 255), (8, 255), (0, 255)]),
            ("32", [0; 4], vec![], 32, [(16, 255), (8, 255), (0, 255)]),
            ("m32", [3, 0, 0, 0], vec![0xff, 0xff00, 0xff0000], 32, [(0, 255), (8, 255), (16, 255)]),
            ("dib", *b"DIB ", vec![], 24, [(16, 255), (8, 255), (0, 255)]),
        ] {
            let of = |x: usize, y: usize| (0..3).map(|k| (code(x, y, k) * (k as u64 + 3) % (shift[k].1 + 1)) << shift[k].0).sum::<u64>();
            let p = put(&format!("{name}-{below}"), &avi(W as u32, h, bits as u16, coded, 0, &le(&masks), &[(b"00db", lines(below, of, bits))], true));
            let got = shown(&p, 0);
            for i in 0..W * H {
                let v = of(i % W, i / W);
                let want = shift.map(|(s, max)| of5(v >> s & max, max));
                assert_eq!(got[i], want, "{name}, below {below}, {}, {}", i % W, i / W);
            }
            let m = probe(&p).unwrap();
            assert_eq!((m.video[0].codec.as_str(), m.video[0].width, m.video[0].height, m.video[0].tags.full_range), ("raw_video", W as u32, H as u32, true));
            std::fs::remove_file(p).unwrap();
        }
    }
}
/// What ffmpeg writes, as ffmpeg shows it: numbers in a palette exactly, 5 bits a colour within a code (it repeats the bits, here they lie evenly).
#[test]
fn as_ffmpeg_shows_them() {
    for (pix, off) in [("rgb555le", 1u8), ("pal8", 0), ("bgr24", 0)] {
        let Some(p) = make(&format!("b_avi_rgb_{pix}.avi"), |o| drop(run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=322x180:r=25:d=0.2", "-c:v", "rawvideo", "-pix_fmt", pix, o]))) else { return };
        let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-i"]).arg(&p).args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap();
        for k in [0usize, 4] {
            let (got, want) = (shown(&p, k as i64), &o.stdout[k * 322 * 180 * 3..][..322 * 180 * 3]);
            let worst = got.as_flattened().iter().zip(want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= off, "{pix}, picture {k}: {worst}");
            assert!(got.iter().collect::<std::collections::HashSet<_>>().len() > 20, "{pix}: something is seen");
        }
    }
}
/// A palette that comes as a chunk of its own, with an index and without one; the same one again; and one that changes.
#[test]
fn palettes_in_chunks() {
    let change = |first: u8, list: &[[u8; 3]]| [&[first, list.len() as u8, 0, 0][..], &list.iter().flat_map(|c| [c[0], c[1], c[2], 0]).collect::<Vec<_>>()].concat();
    let of = |x: usize, y: usize| ((x + y) % 4) as u64;
    let picture = lines(true, of, 8);
    let colors = [[10u8, 20, 30], [200, 100, 50], [0, 255, 0], [9, 8, 7]];
    let same: Vec<u8> = colors.iter().flat_map(|c| [c[2], c[1], c[0], 0]).collect();
    for indexed in [true, false] {
        // none in the header; one that says two colours anew; the same one once more later
        for (name, behind, chunks) in [
            ("begins", vec![], vec![(b"00pc", change(0, &colors)), (b"00db", picture.clone()), (b"00db", picture.clone())]),
            ("again", same.clone(), vec![(b"00db", picture.clone()), (b"00pc", change(1, &colors[1..3])), (b"00db", picture.clone())]),
        ] {
            let p = put(&format!("pc-{name}-{indexed}"), &avi(W as u32, H as i32, 8, [0; 4], 4, &behind, &chunks, indexed));
            for k in 0..2 {
                let got = shown(&p, k);
                assert!((0..W * H).all(|i| got[i] == colors[of(i % W, i / W) as usize]), "{name}, index {indexed}, picture {k}");
            }
            assert_eq!(probe(&p).unwrap().video[0].frames, 2);
            std::fs::remove_file(p).unwrap();
        }
        let p = put(&format!("pc-changes-{indexed}"), &avi(W as u32, H as i32, 8, [0; 4], 4, &same, &[(b"00db", picture.clone()), (b"00pc", change(1, &[[1, 2, 3]])), (b"00db", picture.clone())], indexed));
        said(&p, "palette changes");
        std::fs::remove_file(p).unwrap();
    }
}
/// It is not opened, and says why in words.
fn said(p: &std::path::Path, what: &str) {
    for e in [open_video(p, 0, OpenOptions::default()).err(), probe(p).err()] {
        let e = format!("{:#}", e.unwrap_or_else(|| panic!("{what}: it is opened")));
        assert!(e.contains(what) && !e.chars().any(char::is_control), "{what}: {e:?}");
    }
}
/// What is not read is named, whatever its four bytes are.
#[test]
fn what_is_not_read_is_named() {
    let d = vec![7u8; 4 * W * H];
    for (name, bits, coded, behind, what) in [
        ("rle8", 8u16, [1u8, 0, 0, 0], vec![0u8; 1024], "RLE8 (RGB packed by run lengths)"),
        ("rle4", 4, [2, 0, 0, 0], vec![0; 64], "RLE4"),
        ("jpeg", 24, [4, 0, 0, 0], vec![], "BI_JPEG"),
        ("png", 24, [5, 0, 0, 0], vec![], "BI_PNG"),
        ("12", 12, [0; 4], vec![], "RGB of 12 bits"),
        ("64", 64, [0; 4], vec![], "RGB of 64 bits"),
        ("bare", 8, [0; 4], vec![], "without a palette"),
        ("tens", 32, [3, 0, 0, 0], le(&[0x3ff0_0000, 0xffc00, 0x3ff]), "RGB of 32 bits with the masks 3ff00000"),
        ("odd", 24, [0xff, 7, 0, 0x1b], vec![], "codec '0x1b0007ff'"),
    ] {
        let p = put(&format!("not-{name}"), &avi(W as u32, H as i32, bits, coded, 0, &behind, &[(b"00db", d.clone())], true));
        said(&p, what);
        std::fs::remove_file(p).unwrap();
    }
}
/// A file whose pictures are not read and whose sound is opens with its sound, and says it: in its facts, and to the import, which tells it (`undecoded`).
/// (HuffYUV, which Pounce does not read.)
#[test]
fn a_picture_that_is_not_read_beside_sound_is_said() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let p = put("unread", &[]);
    run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=64x48:r=25:d=0.2", "-f", "lavfi", "-i", "sine=r=22050:d=0.2", "-c:v", "huffyuv", "-c:a", "pcm_u8", "-shortest", "-f", "avi", p.to_str().unwrap()]);
    let i = probe(&p).unwrap();
    let told = undecoded(&p, &i, pn_model::Decode::default());
    std::fs::remove_file(&p).unwrap();
    assert_eq!((i.video.len(), i.audio.len()), (0, 1));
    assert!(i.meta.get("picture.unread").is_some_and(|w| w.contains("HFYU")), "{:?}", i.meta);
    assert!(told.as_ref().is_some_and(|w| w.contains("HFYU") && w.contains("not supported")), "{told:?}");
}
/// Brightness alone (Y800 and its other names) and RGBA: lines from above, as long as the picture.
#[test]
fn grey_and_rgba() {
    let grey: Vec<u8> = (0..W * H).map(|i| (i * 7) as u8).collect();
    let rgba: Vec<u8> = (0..W * H).flat_map(|i| [i as u8, (i * 3) as u8, (i / 5) as u8, 9]).collect();
    for name in [b"Y800", b"GREY", b"Y8  "] {
        let p = put("grey", &avi(W as u32, H as i32, 8, *name, 0, &[], &[(b"00db", grey.clone())], true));
        assert!(shown(&p, 0).iter().zip(&grey).all(|(a, b)| a == &[*b; 3]), "{name:?}");
        std::fs::remove_file(p).unwrap();
    }
    let p = put("rgba", &avi(W as u32, H as i32, 32, *b"RGBA", 0, &[], &[(b"00db", rgba.clone())], true));
    assert!(shown(&p, 0).iter().zip(rgba.as_chunks::<4>().0).all(|(a, b)| a == &b[..3]));
    std::fs::remove_file(p).unwrap();
}
/// Motion JPEG of cameras and capture cards leaves out the tables that all of it has: it is the picture that it is with them, a frame or two fields of it.
#[test]
fn motion_jpeg_without_its_tables() {
    if !have_ffmpeg() {
        return;
    }
    let coded = |size: &str, pix: &str, skip: &str| run("ffmpeg", &["-v", "error", "-f", "lavfi", "-i", &format!("testsrc2=s={size}:r=5:d=2,trim=start_frame={skip}"), "-frames:v", "1", "-pix_fmt", pix, "-c:v", "mjpeg", "-huffman", "default", "-q:v", "2", "-f", "mjpeg", "-"]);
    // (segments up to the scan, without that of the tables; AVI1 in the place of JFIF)
    let bare = |d: &[u8], mark: u8| {
        let (mut o, mut p) = ([&[0xff, 0xd8, 0xff, 0xe0, 0, 16][..], b"AVI1", &[mark, 0, 0, 0, 0, 0, 0, 0, 0, 0]].concat(), 2);
        while d[p + 1] != 0xda {
            let n = 2 + u16::from_be_bytes([d[p + 2], d[p + 3]]) as usize;
            if !matches!(d[p + 1], 0xc4 | 0xe0) {
                o.extend(&d[p..p + n]);
            }
            p += n;
        }
        o.extend(&d[p..]);
        o
    };
    for (pix, size) in [("yuvj420p", "320x240"), ("yuvj422p", "640x480")] {
        let (w, h) = size.split_once('x').map(|(w, h)| (w.parse::<u32>().unwrap(), h.parse::<u32>().unwrap())).unwrap();
        let d = coded(size, pix, "0");
        let light = |name: &str, d: Vec<u8>, h: u32| {
            let p = put(&format!("jpeg-{name}"), &avi(w, h as i32, 24, *b"MJPG", 0, &[], &[(b"00dc", d)], true));
            let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name} {pix}: {e:#}"));
            let f = s.get(0).unwrap_or_else(|e| panic!("{name} {pix}: {e:#}"));
            assert!(!f.concealed, "{name} {pix}");
            std::fs::remove_file(p).unwrap();
            let k = if &f.pb.format().to_be_bytes() == b"BGRA" { 4 } else { 1 };
            f.pb.map_read(0, |d, row| (0..h as usize).flat_map(|y| (0..w as usize).map(move |x| (x, y))).map(|(x, y)| d[y * row + x * k + k / 4]).collect::<Vec<u8>>()).unwrap()
        };
        let whole = light("whole", d.clone(), h);
        let apart = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.len() as f64;
        let without = light("bare", bare(&d, 0), h);
        assert!(apart(&whole, &without) < 2.0, "{pix}: {}", apart(&whole, &without));
        let two = light("fields", [bare(&d, 1), bare(&d, 2)].concat(), h * 2);
        assert!(two.len() == 2 * whole.len() && two.iter().any(|v| *v > 100));
    }
}
