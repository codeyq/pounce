//! fmt-lossless-misc: QuickTime Animation ('rle ', Pounce's decoder `pn_qtrle`) through the reader, the renderer's picture checked: files of another
//! program (ffmpeg, from outside) of known pictures, Apple's files as that program decodes them, and files written here of what nobody here can make
//! (numbers of 1, 2, 4 and 8 bits in the colours of the sample description, grey, a table that changes, odd widths).
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

/// Blue, green, red and alpha of every pixel of a picture as the renderer gets it.
fn bgra(f: &VideoFrame) -> Vec<u8> {
    let (w, h) = (f.crop[2] as usize, f.crop[3] as usize);
    assert_eq!(f.pb.format(), pn_gpu::fourcc(b"BGRA"));
    f.pb.map_read(0, |d, row| (0..h).flat_map(|y| d[y * row..][..w * 4].to_vec()).collect()).unwrap()
}
/// Every picture, forwards and backwards (from the key frame before it), as `want` says (BGRA).
fn every_picture(p: &Path, want: &[Vec<u8>]) -> Arc<dyn VideoSource> {
    let s = open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    assert_eq!(s.frame_count() as usize, want.len(), "{}", p.display());
    for i in (0..want.len()).chain((0..want.len()).rev()) {
        let f = s.get(i as i64).unwrap_or_else(|e| panic!("{} {i}: {e:#}", p.display()));
        assert!(!f.concealed, "{} {i}", p.display());
        let got = bgra(&f);
        assert_eq!(got.len(), want[i].len(), "{} {i}", p.display());
        if got != want[i] {
            let at = got.iter().zip(&want[i]).position(|(a, b)| a != b).unwrap();
            panic!(
                "{}: picture {i} differs at byte {at}: {:?} instead of {:?}",
                p.display(),
                &got[at / 4 * 4..][..4],
                &want[i][at / 4 * 4..][..4]
            );
        }
    }
    s
}
use std::sync::Arc;
fn ffmpeg_raw(p: &Path, pix: &str) -> Vec<u8> {
    run(
        "ffmpeg",
        &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-fps_mode", "passthrough", "-pix_fmt", pix, "-f", "rawvideo", "-"],
    )
}

/// 24 bits, 16 bits (5 made 8 by the nearest value), 32 bits with transparency that is not multiplied, grey of 8 bits: every sample as the source was.
#[test]
fn another_programs_animation_is_lossless() {
    for (pix, enc) in
        [("rgb24", "-c:v qtrle -g 4"), ("rgb555be", "-c:v qtrle -g 4"), ("argb", "-c:v qtrle -g 4"), ("gray", "-c:v qtrle -g 4")]
    {
        // an odd width; that program writes grey in whole units of four
        let w = if pix == "gray" { 100 } else { 99 };
        let src = format!("testsrc2=s=100x38:r=25:d=0.4,format=rgb24,crop={w}:37:0:0,noise=alls=30:allf=t+u:enable='lt(mod(n\\,4)\\,2)'");
        let vf = if pix == "argb" {
            format!("{src},format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='mod(X*7+Y*3+N*11\\,256)'")
        } else {
            src.clone()
        };
        let Some(p) = make(&format!("b_animation_{pix}.mov"), |o| {
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &vf, "-pix_fmt", pix];
            a.extend(enc.split(' '));
            a.push(o);
            drop(run("ffmpeg", &a));
        }) else {
            return pn_base::skips::missing("ffmpeg");
        };
        let raw = run("ffmpeg", &["-v", "error", "-f", "lavfi", "-i", &vf, "-pix_fmt", pix, "-f", "rawvideo", "-"]);
        let five = |v: u16| ((v as u32 * 255 + 15) / 31) as u8;
        let want: Vec<Vec<u8>> = match pix {
            "rgb24" => raw.chunks_exact(w * 37 * 3).map(|f| f.chunks_exact(3).flat_map(|c| [c[2], c[1], c[0], 255]).collect()).collect(),
            "rgb555be" => raw
                .chunks_exact(w * 37 * 2)
                .map(|f| {
                    f.chunks_exact(2)
                        .flat_map(|c| {
                            let v = u16::from_be_bytes([c[0], c[1]]);
                            [five(v & 31), five(v >> 5 & 31), five(v >> 10 & 31), 255]
                        })
                        .collect()
                })
                .collect(),
            "argb" => raw.chunks_exact(w * 37 * 4).map(|f| f.chunks_exact(4).flat_map(|c| [c[3], c[2], c[1], c[0]]).collect()).collect(),
            // (grey of 8 bits is depth 40, numbers in QuickTime's grey table, where 0 is white: the other program writes 255 - v, shown as v)
            _ => raw.chunks_exact(w * 37).map(|f| f.iter().flat_map(|v| [*v, *v, *v, 255]).collect()).collect(),
        };
        let s = every_picture(&p, &want);
        let info = s.info();
        assert_eq!((info.width as usize, info.height, info.alpha), (w, 37, pix == "argb"), "{pix}");
        // transparency as it is stored: not multiplied (the file's graphics mode says nothing else)
        assert!(!s.get(2).unwrap().color.premultiplied, "{pix}");
    }
}

/// Apple's files (fate-suite.ffmpeg.org/qtrle; not in the repository: `PN_QTRLE_SAMPLES`, else target/scratch/qtrle/fate of this tree).
fn apple() -> Option<PathBuf> {
    let d = std::env::var_os("PN_QTRLE_SAMPLES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/qtrle/fate"));
    d.join("Animation-Monochrome.mov").is_file().then_some(d)
}
/// The colours of each sample's description, as `pn_qtrle` reads them (its tests hold them to Apple's documents).
fn palettes(p: &Path) -> Vec<Option<Arc<pn_qtrle::Palette>>> {
    let c = pn_demux::open(p).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    // (what the media information calls it, and the search language knows)
    assert_eq!(t.codec, "qtrle", "{}", p.display());
    let of =
        |atoms: &[(String, Vec<u8>)]| pn_qtrle::Format::of(&atoms.iter().find(|a| a.0 == pn_demux::ANIMATION).unwrap().1).unwrap().palette;
    (0..t.samples.len())
        .map(|i| match t.desc_runs.iter().rev().find(|r| r.first as usize <= i) {
            Some(r) => of(&r.atoms),
            None => of(&t.atoms),
        })
        .collect()
}
/// Every picture of Apple's files through the reader: numbers as the other program decodes them in their file's colours, 16, 24 and 32 bits as it
/// decodes them; a table that changes between the samples; the standard colour table of 8 bits, which the file does not carry, refused with words.
#[test]
fn apples_animation_through_the_reader() {
    let Some(dir) = apple() else { return pn_base::skips::missing("Apple's QuickTime Animation files (PN_QTRLE_SAMPLES)") };
    for (name, w, h) in [
        ("Animation-Monochrome.mov", 320, 240),
        ("Animation-4Greys.mov", 320, 240),
        ("Animation-16Greys.mov", 320, 240),
        ("Animation-4bit-clut36.mov", 64, 48),
        ("Animation-4bit-palette-change.mov", 64, 48),
        ("Animation-8bit-clut127.mov", 40, 24),
        ("mr-cork-rle.mov", 160, 120),
        ("aletrek-rle.mov", 160, 120),
        ("apple-animation-variable-fps-bug.mov", 112, 182),
        ("ultra_demo_720_480_32bpp_rle.mov", 720, 480),
    ] {
        let p = dir.join(name);
        let n = w * h;
        let want: Vec<Vec<u8>> = if name.starts_with("Animation-") {
            let pal = palettes(&p);
            ffmpeg_raw(&p, "pal8")
                .chunks_exact(n + 1024)
                .enumerate()
                .map(|(i, f)| {
                    let t = pal[i].as_ref().unwrap();
                    f[..n]
                        .iter()
                        .flat_map(|v| {
                            let [r, g, b] = t[*v as usize];
                            [b, g, r, 255]
                        })
                        .collect()
                })
                .collect()
        } else if name.starts_with("ultra") {
            ffmpeg_raw(&p, "argb").chunks_exact(n * 4).map(|f| f.chunks_exact(4).flat_map(|c| [c[3], c[2], c[1], c[0]]).collect()).collect()
        } else if name.starts_with("mr-cork") {
            let five = |v: u16| ((v as u32 * 255 + 15) / 31) as u8;
            ffmpeg_raw(&p, "rgb555be")
                .chunks_exact(n * 2)
                .map(|f| {
                    f.chunks_exact(2)
                        .flat_map(|c| {
                            let v = u16::from_be_bytes([c[0], c[1]]);
                            [five(v & 31), five(v >> 5 & 31), five(v >> 10 & 31), 255]
                        })
                        .collect()
                })
                .collect()
        } else {
            ffmpeg_raw(&p, "rgb24").chunks_exact(n * 3).map(|f| f.chunks_exact(3).flat_map(|c| [c[2], c[1], c[0], 255]).collect()).collect()
        };
        let s = every_picture(&p, &want);
        assert_eq!(s.info().alpha, name.starts_with("ultra"), "{name}");
    }
    let e = open_video(&dir.join("criticalpath-credits.mov"), 0, OpenOptions::default())
        .err()
        .expect("the standard table of 8 bits is not known");
    assert!(format!("{e:#}").contains("standard Macintosh colour table -1 is not read"), "{e:#}");
}

// ------------------------------------------------------------------ files written here
fn bx(t: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(8 + body.len() as u32).to_be_bytes()[..], t, body].concat()
}
/// A QuickTime movie of one track of Animation (QuickTime File Format: moov, trak, mdia, minf, stbl), its samples in chunks of one.
/// `descs`: depth, colour table ID and the table; `samples`: data, key frame, which description (from 1).
fn mov(path: &Path, (w, h): (u16, u16), descs: &[(u16, i16, Vec<u8>)], samples: &[(Vec<u8>, bool, u32)]) {
    let ftyp = bx(b"ftyp", b"qt  \0\0\0\0qt  ");
    let data: Vec<u8> = samples.iter().flat_map(|s| s.0.clone()).collect();
    let mdat = bx(b"mdat", &data);
    let mut at = (ftyp.len() + 8) as u32;
    let offsets: Vec<u32> = samples
        .iter()
        .map(|s| {
            let o = at;
            at += s.0.len() as u32;
            o
        })
        .collect();
    let n = samples.len() as u32;
    let be = |v: u32| v.to_be_bytes();
    let matrix: Vec<u8> = [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000].iter().flat_map(|v| v.to_be_bytes()).collect();
    let mvhd = bx(b"mvhd", &[&[0; 12][..], &be(25), &be(n), &be(0x10000), &[1, 0], &[0; 10], &matrix, &[0; 24], &be(2)].concat());
    let tkhd = bx(
        b"tkhd",
        &[&be(0xf)[..], &[0; 8], &be(1), &[0; 4], &be(n), &[0; 16], &matrix, &be((w as u32) << 16), &be((h as u32) << 16)].concat(),
    );
    let mdhd = bx(b"mdhd", &[&[0; 12][..], &be(25), &be(n), &[0; 4]].concat());
    let hdlr = bx(b"hdlr", &[&[0; 4][..], b"mhlr", b"vide", &[0; 12], &[0]].concat());
    let vmhd = bx(b"vmhd", &[0, 0, 0, 1, 0, 0x40, 0, 0, 0, 0, 0, 0]);
    let dinf = bx(b"dinf", &bx(b"dref", &[&[0; 4][..], &be(1), &bx(b"url ", &be(1))].concat()));
    let entry = |(depth, id, table): &(u16, i16, Vec<u8>)| -> Vec<u8> {
        let mut name = [0u8; 32];
        name[0] = 9;
        name[1..10].copy_from_slice(b"Animation");
        let body = [
            &[0; 6][..],
            &[0, 1],
            &[0; 4],
            b"appl",
            &be(0),
            &be(1023),
            &w.to_be_bytes(),
            &h.to_be_bytes(),
            &be(0x48_0000),
            &be(0x48_0000),
            &be(0),
            &[0, 1],
            &name,
            &depth.to_be_bytes(),
            &id.to_be_bytes(),
            table,
        ]
        .concat();
        bx(b"rle ", &body)
    };
    let stsd = bx(b"stsd", &[&[0; 4][..], &be(descs.len() as u32), &descs.iter().flat_map(entry).collect::<Vec<u8>>()].concat());
    let stts = bx(b"stts", &[&[0; 4][..], &be(1), &be(n), &be(1)].concat());
    let syncs: Vec<u32> = samples.iter().enumerate().filter(|s| s.1.1).map(|s| s.0 as u32 + 1).collect();
    let stss = bx(b"stss", &[&[0; 4][..], &be(syncs.len() as u32), &syncs.iter().flat_map(|v| be(*v)).collect::<Vec<u8>>()].concat());
    let mut runs = vec![];
    for (i, s) in samples.iter().enumerate() {
        if i == 0 || samples[i - 1].2 != s.2 {
            runs.extend([i as u32 + 1, 1, s.2].iter().flat_map(|v| be(*v)));
        }
    }
    let stsc = bx(b"stsc", &[&[0; 4][..], &be(runs.len() as u32 / 12), &runs].concat());
    let stsz = bx(b"stsz", &[&[0; 8][..], &be(n), &samples.iter().flat_map(|s| be(s.0.len() as u32)).collect::<Vec<u8>>()].concat());
    let stco = bx(b"stco", &[&[0; 4][..], &be(n), &offsets.iter().flat_map(|v| be(*v)).collect::<Vec<u8>>()].concat());
    let stbl = bx(b"stbl", &[stsd, stts, stss, stsc, stsz, stco].concat());
    let minf = bx(b"minf", &[vmhd, dinf, stbl].concat());
    let mdia = bx(b"mdia", &[mdhd, hdlr, minf].concat());
    let trak = bx(b"trak", &[tkhd, mdia].concat());
    let moov = bx(b"moov", &[mvhd, trak].concat());
    std::fs::write(path, [ftyp, mdat, moov].concat()).unwrap();
}
/// Numbers of `bits` that move between pictures: runs, noise, parts that stay.
fn numbers(bits: u32, w: usize, h: usize, n: usize) -> Vec<Vec<u8>> {
    let mut seed = 0x2545_f491u32 ^ bits;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let top = ((1u32 << bits) - 1) as u8;
    let mut all: Vec<Vec<u8>> = vec![(0..w * h).map(|_| rnd() as u8 & top).collect()];
    for f in 1..n {
        let mut p = all[f - 1].clone();
        if f % 3 != 0 {
            let y = rnd() as usize % h;
            let (a, b) = (rnd() as usize % w, w);
            let v = rnd() as u8 & top;
            p[y * w + a..y * w + b].iter_mut().for_each(|x| *x = if f % 2 == 0 { v } else { rnd() as u8 & top });
        }
        all.push(p);
    }
    all
}
/// Numbers of every depth in the colours of the sample description (a table in its order, one whose entries say their numbers), grey of every depth
/// with the system's tables, the colours of 1 bit, a table that changes between samples (one that changes nothing in the pictures among them), odd
/// widths: every picture in its colours through the reader; the standard colour tables that a file names and does not carry: refused at opening.
#[test]
fn written_animation_in_its_colours() {
    let dir = common::dir();
    let mut seed = 77u32;
    let mut colours = |n: usize| -> Vec<[u16; 3]> {
        (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                [seed >> 8, seed >> 16, seed >> 24].map(|v| (v as u16 & 0xff) * 0x0101)
            })
            .collect()
    };
    let grey = |bits: u32| -> Vec<[u16; 3]> {
        let top = (1u32 << bits) - 1;
        (0..=top).map(|i| [((top - i) * 65535 / top) as u16; 3]).collect()
    };
    // depth, ID, colours, whose table lies in its order, width, height
    let cases: Vec<(u16, i16, Vec<[u16; 3]>, bool, usize, usize)> = vec![
        (1, -1, grey(1), true, 37, 5),
        (33, 33, grey(1), true, 20, 3),
        (2, 0, colours(4), true, 50, 4),
        (4, 0, colours(16), false, 21, 6),
        (8, 0, colours(256), true, 33, 5),
        (8, 0, colours(200), false, 7, 9),
        (34, -1, grey(2), true, 19, 4),
        (36, 36, grey(4), true, 9, 3),
        (40, -1, grey(8), true, 41, 2),
        (4, 36, grey(4), true, 16, 2),
    ];
    for (k, (depth, id, table, ordered, w, h)) in cases.into_iter().enumerate() {
        let bits = if depth > 32 { depth as u32 - 32 } else { depth as u32 };
        let pics = numbers(bits, w, h, 7);
        let samples: Vec<(Vec<u8>, bool, u32)> = pics
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let key = i == 0 || i == 4;
                (pn_qtrle::made::sample(bits, w, h, p, if key { None } else { Some(&pics[i - 1]) }, pn_qtrle::made::PLAIN), key, 1)
            })
            .collect();
        let carried = if id == 0 { pn_qtrle::made::table(&table, ordered) } else { vec![] };
        let p = dir.join(format!("b_animation_written_{k}.mov"));
        mov(&p, (w as u16, h as u16), &[(depth, id, carried)], &samples);
        let want: Vec<Vec<u8>> = pics
            .iter()
            .map(|f| {
                f.iter()
                    .flat_map(|n| {
                        let [r, g, b] = table.get(*n as usize).map_or([0; 3], |c| c.map(|v| (v >> 8) as u8));
                        [b, g, r, 255]
                    })
                    .collect()
            })
            .collect();
        let s = every_picture(&p, &want);
        assert!(!s.info().alpha);
        std::fs::remove_file(&p).unwrap();
    }
    // a table that changes: samples 3 to 5 in the second one (3 changes nothing), then the first again
    let (a, b) = (colours(256), colours(256));
    let pics = numbers(8, 30, 4, 8);
    let which = [1, 1, 1, 2, 2, 2, 1, 1];
    let samples: Vec<(Vec<u8>, bool, u32)> = pics
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let before = if i == 3 {
                Some(p.as_slice())
            } else if i == 0 || i == 5 {
                None
            } else {
                Some(pics[i - 1].as_slice())
            };
            (pn_qtrle::made::sample(8, 30, 4, p, before, pn_qtrle::made::PLAIN), before.is_none(), which[i])
        })
        .collect();
    let p = dir.join("b_animation_written_change.mov");
    mov(&p, (30, 4), &[(8, 0, pn_qtrle::made::table(&a, true)), (8, 0, pn_qtrle::made::table(&b, true))], &samples);
    let want: Vec<Vec<u8>> = pics
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let t = if which[i] == 1 { &a } else { &b };
            f.iter()
                .flat_map(|n| {
                    let [r, g, b] = t[*n as usize].map(|v| (v >> 8) as u8);
                    [b, g, r, 255]
                })
                .collect()
        })
        .collect();
    every_picture(&p, &want);
    std::fs::remove_file(&p).unwrap();
    // the standard colour tables of 2, 4 and 8 bits: named, not carried
    for depth in [2u16, 4, 8] {
        let p = dir.join(format!("b_animation_written_default_{depth}.mov"));
        let pic = numbers(depth as u32, 16, 2, 1);
        mov(
            &p,
            (16, 2),
            &[(depth, -1, vec![])],
            &[(pn_qtrle::made::sample(depth as u32, 16, 2, &pic[0], None, pn_qtrle::made::PLAIN), true, 1)],
        );
        let e = open_video(&p, 0, OpenOptions::default()).err().expect("refused");
        let m = format!("{e:#}");
        assert!(
            m.contains(&format!(
                "QuickTime Animation of {depth} bits in the colours of the standard Macintosh colour table -1 is not read"
            )),
            "{m}"
        );
        std::fs::remove_file(&p).unwrap();
    }
}
