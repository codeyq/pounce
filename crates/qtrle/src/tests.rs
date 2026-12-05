//! Streams of Apple's QuickTime and of another program (ffmpeg, from outside), decoded as that program decodes them; streams coded here (`made`) of
//! what nobody here can make; tables; damage.
use super::made::{self, Style};
use super::*;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Pictures of `bits` that move: runs, noise, still parts; numbers of their bits, or pixels as stored.
fn pictures(bits: u32, w: usize, h: usize, n: usize) -> Vec<Vec<u8>> {
    let bpp = if bits <= 8 { 1 } else { bits as usize / 8 };
    let mut seed = 0x9e37_79b9u32 ^ bits ^ (w as u32) << 8 ^ (h as u32) << 20;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut all: Vec<Vec<u8>> = vec![];
    for f in 0..n {
        let mut p = match all.last() {
            Some(b) => b.clone(),
            None => (0..w * h * bpp).map(|_| rnd() as u8).collect(),
        };
        // a few lines change in their beginning, middle or end; one picture changes nowhere, one everywhere
        let lines: Vec<usize> = match f % 5 {
            0 => (0..h).collect(),
            1 => vec![0],
            2 => vec![h - 1, h / 2],
            3 => vec![],
            _ => (0..h).step_by(2).collect(),
        };
        for y in lines {
            let (a, b) = match rnd() % 4 {
                0 => (0, w.min(1 + rnd() as usize % 40)),
                1 => (w / 3, w),
                2 => (w / 2, (w / 2 + 1 + rnd() as usize % 300).min(w)),
                _ => (0, w),
            };
            let run = rnd() % 3 == 0;
            let v: Vec<u8> = (0..bpp).map(|_| rnd() as u8).collect();
            for x in a..b {
                for k in 0..bpp {
                    p[(y * w + x) * bpp + k] = if run { v[k] } else { rnd() as u8 };
                }
            }
        }
        if bits <= 8 {
            p.iter_mut().for_each(|v| *v &= ((1u32 << bits) - 1) as u8);
        }
        all.push(p);
    }
    all
}
fn lines_of(p: &Picture) -> Vec<u8> {
    (0..p.height).flat_map(|y| p.line(y).to_vec()).collect()
}

/// Every depth, widths that fill their units and that do not, skips and runs at every place, long ones, lines that change and lines that do not,
/// samples of every line and of those that change, with and without their end, a sample that changes nothing: every pixel comes back.
#[test]
fn every_depth_comes_back() {
    let styles = [
        made::PLAIN,
        Style { ranged: false, end: false, literal: 127, run: 128 },
        Style { ranged: true, end: false, literal: 1, run: 2 },
        Style { ranged: false, end: true, literal: 3, run: 5 },
    ];
    for bits in [1, 2, 4, 8, 16, 24, 32] {
        for (w, h) in [(1, 1), (3, 2), (15, 3), (16, 2), (17, 4), (33, 5), (255, 3), (700, 4), (4100, 2)] {
            for s in styles {
                let all = pictures(bits, w, h, 7);
                let depth = bits as u16;
                let mut d = Decoder::new(w as u32, h as u32, depth).unwrap();
                for (i, p) in all.iter().enumerate() {
                    let before = if i == 0 || i == 5 { None } else { Some(all[i - 1].as_slice()) };
                    let sample = made::sample(bits, w, h, p, before, s);
                    d.decode(&sample).unwrap_or_else(|e| panic!("{bits} bits {w}x{h} {s:?} picture {i}: {e}"));
                    assert_eq!(lines_of(&d.picture()), *p, "{bits} bits {w}x{h} {s:?} picture {i}");
                }
                // (a sample of less than 8 bytes is the picture before)
                d.decode(&[0, 0, 0, 7, 0, 0, 0]).unwrap();
                assert_eq!(lines_of(&d.picture()), *all.last().unwrap());
            }
        }
    }
    // grey depths are coded as their bits
    let all = pictures(4, 20, 3, 2);
    let mut d = Decoder::new(20, 3, 36).unwrap();
    d.decode(&made::sample(4, 20, 3, &all[0], None, made::PLAIN)).unwrap();
    assert_eq!(lines_of(&d.picture()), all[0]);
}

/// Tables of the sample description, of the system as Apple's documents give them, and what is not known: refused with words.
#[test]
fn tables_are_those_of_the_documents() {
    let f = |depth: u16, id: i16, t: &[u8]| Format::of(&Format::record(depth, id, t));
    let p = |depth, id| f(depth, id, &[]).unwrap().palette.unwrap();
    // greys: 0 white, the highest number black, evenly between
    assert_eq!(p(34, -1)[..4], [[255; 3], [170; 3], [85; 3], [0; 3]]);
    assert_eq!(p(36, 36)[..16].iter().map(|c| c[0]).collect::<Vec<_>>(), (0..16).rev().map(|v| v * 17).collect::<Vec<u8>>());
    assert_eq!(p(40, -1)[1], [254; 3]);
    assert_eq!(p(4, 36), p(36, -1));
    assert_eq!(p(1, -1)[..2], [[255; 3], [0; 3]]);
    assert_eq!(p(33, 33)[..2], [[255; 3], [0; 3]]);
    // the eight colours of basic QuickDraw (Table 4-4)
    assert_eq!(
        p(8, 127)[..8],
        [[0, 0, 0], [251, 243, 5], [242, 8, 132], [221, 9, 7], [2, 171, 234], [0, 100, 18], [0, 0, 211], [255, 255, 255]]
    );
    // a table in its order and one whose entries say their numbers
    let colours = [[0xffff, 0, 0x2828], [0x1234, 0x5678, 0x9abc], [0, 0xffff, 0x8000]];
    let ordered = f(4, 0, &made::table(&colours, true)).unwrap().palette.unwrap();
    assert_eq!(ordered[..4], [[255, 0, 40], [18, 86, 154], [0, 255, 128], [0, 0, 0]]);
    let mut by_number = made::table(&colours, false);
    // (the second entry says it is number 9)
    by_number[8 + 8 + 1] = 9;
    let by_number = f(8, 0, &by_number).unwrap().palette.unwrap();
    assert_eq!((by_number[0], by_number[9], by_number[1]), ([255, 0, 40], [18, 86, 154], [0, 0, 0]));
    assert_eq!(f(24, -1, &[]).unwrap().palette, None);
    // what the file names and does not carry
    for (depth, id) in [(8, -1), (4, -1), (2, -1), (8, 8), (4, 68), (2, 66), (8, 34)] {
        let e = f(depth, id, &[]).unwrap_err();
        assert!(e.to_string().contains("the file does not carry them"), "{depth} {id}: {e}");
    }
    assert!(matches!(f(8, 0, &made::table(&colours, true)[..20]), Err(Error::Damaged(_))));
    assert!(matches!(f(12, -1, &[]), Err(Error::Unsupported(_))));
    assert!(f(8, 0, &[]).is_err() && Format::of(&[0, 8]).is_err());
}

fn ffmpeg(args: &[&str], out: &Path) -> bool {
    // (a limit of a minute of its time: the test ends by itself)
    Command::new("ffmpeg").args(["-v", "error", "-y", "-timelimit", "60"]).args(args).args(["-threads", "1"]).arg(out).status().is_ok_and(|s| s.success())
}
/// The track's format and samples, decoded one after the other, as lines of the picture (numbers, or pixels as stored); with the format of each.
fn decoded(mov: &Path) -> (Vec<Vec<u8>>, Vec<Result<Format, Error>>, (usize, usize)) {
    let c = pn_demux::open(mov).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    assert_eq!(&t.fourcc, b"rle ");
    let v = t.video.as_ref().unwrap();
    let r = pn_demux::Reader::open(mov).unwrap();
    // (several sample descriptions: each from its first sample)
    let runs: Vec<(u32, Vec<u8>)> = match t.desc_runs.is_empty() {
        true => vec![(0, t.atom(pn_demux::ANIMATION).unwrap().to_vec())],
        false => t.desc_runs.iter().map(|d| (d.first, d.atoms.iter().find(|a| a.0 == pn_demux::ANIMATION).unwrap().1.clone())).collect(),
    };
    let depth = u16::from_be_bytes([runs[0].1[0], runs[0].1[1]]);
    let mut d = Decoder::new(v.coded_w, v.coded_h, depth).unwrap();
    let (mut out, mut formats) = (vec![], vec![]);
    for (i, s) in t.samples.iter().enumerate() {
        let mut b = vec![0u8; s.size as usize];
        r.read_at(s.offset, &mut b).unwrap();
        d.decode(&b).unwrap_or_else(|e| panic!("{} sample {i}: {e}", mov.display()));
        out.push(lines_of(&d.picture()));
        let run = runs.iter().rev().find(|r| r.0 as usize <= i).unwrap();
        formats.push(Format::of(&run.1));
    }
    (out, formats, (v.coded_w as usize, v.coded_h as usize))
}
/// What another program decodes, a picture after the other: `one` bytes each, of which the first `keep`.
fn reference(mov: &Path, pix: &str, one: usize, keep: usize) -> Vec<Vec<u8>> {
    let raw = mov.with_extension(format!("{pix}.raw"));
    assert!(ffmpeg(&["-i", mov.to_str().unwrap(), "-map", "0:v:0", "-fps_mode", "passthrough", "-pix_fmt", pix, "-f", "rawvideo"], &raw));
    let all = std::fs::read(&raw).unwrap();
    std::fs::remove_file(&raw).unwrap();
    all.chunks_exact(one).map(|c| c[..keep].to_vec()).collect()
}
/// Apple's files (fate-suite.ffmpeg.org/qtrle; not in the repository: `PN_QTRLE_SAMPLES`, else target/scratch/qtrle/fate of this tree).
fn apple() -> Option<PathBuf> {
    let d = std::env::var_os("PN_QTRLE_SAMPLES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/qtrle/fate"));
    d.join("Animation-Monochrome.mov").is_file().then_some(d)
}

/// Every sample of Apple's files as another program decodes them: numbers of 1, 2, 4 and 8 bits (grey and colours), pixels of 16, 24 and 32.
/// Colours: the grey tables as that program has them; the tables of the files' sample descriptions as they are written. Where they differ from it,
/// it is said (that program takes the standard colour table of the depth for every ID other than 0).
#[test]
fn apples_files_as_another_program_decodes_them() {
    let Some(dir) = apple() else { return pn_base::skips::missing("Apple's QuickTime Animation files (PN_QTRLE_SAMPLES)") };
    let cases = [
        ("Animation-Monochrome.mov", "pal8", 38),
        ("Animation-4Greys.mov", "pal8", 38),
        ("Animation-16Greys.mov", "pal8", 38),
        ("Animation-4bit-clut36.mov", "pal8", 4),
        ("Animation-4bit-palette-change.mov", "pal8", 8),
        ("Animation-8bit-clut127.mov", "pal8", 4),
        ("criticalpath-credits.mov", "pal8", 167),
        ("mr-cork-rle.mov", "rgb555be", 83),
        ("aletrek-rle.mov", "rgb24", 34),
        ("apple-animation-variable-fps-bug.mov", "rgb24", 5),
        ("ultra_demo_720_480_32bpp_rle.mov", "argb", 26),
    ];
    for (name, pix, n) in cases {
        let mov = dir.join(name);
        let (got, formats, (w, h)) = decoded(&mov);
        assert_eq!(got.len(), n, "{name}");
        let bpp = match pix {
            "pal8" => 1,
            "rgb555be" => 2,
            "rgb24" => 3,
            _ => 4,
        };
        // (pal8: the numbers, then 256 colours as B, G, R, A)
        let one = w * h * bpp + if pix == "pal8" { 1024 } else { 0 };
        let want = reference(&mov, pix, one, one);
        assert_eq!(want.len(), n, "{name}");
        for (i, (g, wnt)) in got.iter().zip(&want).enumerate() {
            assert!(*g == wnt[..w * h * bpp], "{name}: sample {i} differs");
        }
        let f = formats[0].clone();
        match name {
            "Animation-Monochrome.mov" | "Animation-4Greys.mov" | "Animation-16Greys.mov" => {
                let p = f.unwrap().palette.unwrap();
                let theirs = &want[0][w * h..];
                for (k, c) in p.iter().take(1 << (f_bits(name))).enumerate() {
                    assert_eq!(theirs[k * 4..k * 4 + 3], [c[2], c[1], c[0]], "{name}: colour {k}");
                }
            }
            "criticalpath-credits.mov" => {
                // the standard colour table of 8 bits: not carried, not known here
                assert!(matches!(f, Err(Error::Unsupported(_))), "{name}");
            }
            "Animation-4bit-palette-change.mov" => {
                let (a, b) = (formats[0].clone().unwrap().palette.unwrap(), formats[3].clone().unwrap().palette.unwrap());
                assert_eq!((a[0], a[15], b[0], b[15]), ([255, 0, 40], [0, 253, 33], [0, 253, 33], [255, 0, 40]), "{name}");
                assert_eq!(formats[7].clone().unwrap().palette.unwrap(), a);
            }
            // 36: the grey table of 4 bits; 127: the eight colours of basic QuickDraw (the other program shows other colours)
            "Animation-4bit-clut36.mov" => assert_eq!(f.unwrap().palette.unwrap()[..2], [[255; 3], [238; 3]]),
            "Animation-8bit-clut127.mov" => assert_eq!(f.unwrap().palette.unwrap()[1], [251, 243, 5]),
            _ => assert_eq!(f.unwrap().palette, None),
        }
    }
}
fn f_bits(name: &str) -> u32 {
    match name {
        "Animation-Monochrome.mov" => 1,
        "Animation-4Greys.mov" => 2,
        _ => 4,
    }
}

/// What another program writes (24 bits, 16 bits, 32 bits with alpha, grey of 8 bits), with pictures that change in parts and key frames between:
/// every sample as the source was.
#[test]
fn another_programs_files_are_lossless() {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/qtrle/made");
    std::fs::create_dir_all(&d).unwrap();
    if !Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) {
        return pn_base::skips::missing("ffmpeg");
    }
    for (pix, bpp) in [("rgb24", 3), ("rgb555be", 2), ("argb", 4), ("gray", 1)] {
        // a picture that moves in a part of it, and noise that comes and goes; an odd width (that program writes grey of whole units of four)
        let width = if pix == "gray" { 100 } else { 99 };
        let src = format!(
            "testsrc2=size=100x38:rate=25,trim=end_frame=9,format=rgb24,crop={width}:37:0:0,noise=alls=30:allf=t+u:enable='lt(mod(n\\,4)\\,2)'"
        );
        let mov = d.join(format!("{pix}.mov"));
        let raw = d.join(format!("{pix}.raw"));
        // (alpha that varies: the format filter makes it of a gradient)
        let vf = if pix == "argb" {
            format!("{src},format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='mod(X*7+Y*3+N*11\\,256)'")
        } else {
            src.clone()
        };
        if !mov.exists() {
            assert!(ffmpeg(&["-f", "lavfi", "-i", &vf, "-pix_fmt", pix, "-c:v", "qtrle", "-g", "4"], &mov), "{pix}");
        }
        if !raw.exists() {
            assert!(ffmpeg(&["-f", "lavfi", "-i", &vf, "-pix_fmt", pix, "-f", "rawvideo"], &raw));
        }
        let mut want = std::fs::read(&raw).unwrap();
        if pix == "gray" {
            // (grey of 8 bits is numbers in QuickTime's grey table, where 0 is white: that program writes 255 - v, which the table makes v again)
            want.iter_mut().for_each(|v| *v = 255 - *v);
        }
        let (got, formats, (w, h)) = decoded(&mov);
        assert_eq!((w, h, got.len()), (width, 37, 9), "{pix}");
        for (i, g) in got.iter().enumerate() {
            assert!(*g == want[i * w * h * bpp..][..w * h * bpp], "{pix}: picture {i} differs");
        }
        let f = formats[0].clone().unwrap();
        assert_eq!(f.depth, [24, 16, 32, 40][["rgb24", "rgb555be", "argb", "gray"].iter().position(|p| *p == pix).unwrap()]);
        if pix == "gray" {
            assert!(f.palette.unwrap().iter().enumerate().all(|(n, c)| *c == [255 - n as u8; 3]));
        }
    }
}

/// Damage: every sample cut short, bytes made wrong, sizes that no picture has: said or taken, never a panic, never a loop without end.
#[test]
fn damage_is_said() {
    let started = std::time::Instant::now();
    for bits in [1u32, 2, 4, 8, 16, 24, 32] {
        let (w, h) = (37, 5);
        let all = pictures(bits, w, h, 2);
        let whole = made::sample(bits, w, h, &all[1], Some(&all[0]), Style { ranged: true, end: false, literal: 5, run: 6 });
        let mut said = 0;
        for n in 8..whole.len() {
            let mut d = Decoder::new(w as u32, h as u32, bits as u16).unwrap();
            said += d.decode(&whole[..n]).is_err() as usize;
        }
        assert!(said > 0, "{bits} bits: a sample cut short is said");
        let mut seed = 7u32;
        for i in 0..2000 {
            let mut b = whole.clone();
            for _ in 0..1 + i % 4 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let at = 4 + seed as usize % (b.len() - 4);
                b[at] = (seed >> 16) as u8;
            }
            let mut d = Decoder::new(w as u32, h as u32, bits as u16).unwrap();
            let _ = d.decode(&b);
        }
        // lines beyond the picture
        let mut d = Decoder::new(w as u32, h as u32, bits as u16).unwrap();
        assert!(matches!(d.decode(&[0, 0, 0, 14, 0, 8, 0, 4, 0, 0, 0, 2, 0, 0]), Err(Error::Damaged(_))), "{bits}");
        // pixels beyond the end of a line
        let beyond: &[u8] = if bits == 1 { &[0x80, 0xfc, 0xff, 0xff] } else { &[1, 0x80, 0, 0, 0, 0, 0xff] };
        let s = [&[0, 0, 0, 0, 0, 0][..], beyond].concat();
        assert!(matches!(d.decode(&s), Err(Error::Damaged(_))), "{bits}");
    }
    for (w, h, depth) in [(0, 1, 8), (1, 0, 24), (70000, 1, 8), (9000, 9000, 32), (8, 8, 12), (8, 8, 0)] {
        assert!(Decoder::new(w, h, depth).is_err(), "{w}x{h} {depth}");
    }
    assert!(started.elapsed().as_secs() < 60);
}
