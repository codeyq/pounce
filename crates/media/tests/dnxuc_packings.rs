//! fmt-lossless-misc: DNxUncompressed in MXF of the packings of SMPTE RDD 50:2019 beyond 8 and 10 bits: 12 bits (5.4.5, 5.4.6, 5.4.15), 16 bits and
//! the '10.6' and '12.4' of 4.21 and 4.22 (5.4.7, 5.4.8, 5.4.16), RGB of S2.14 (4.9), half floats and floats (5.4.16 to 5.4.18), and alpha in a
//! component of its own (5.3.3, 5.4.19, 5.4.20). The files are written here by the clauses and the labels of RDD 50 (Tables 3 to 5), with Pounce's MXF
//! writer as b_lossless.rs does, and read back sample for sample; what stays unread says so with its words.
mod common;
use common::*;
use pn_media::*;
use std::path::PathBuf;

const W: usize = 64;
const H: usize = 18;

fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    [&(8 + payload.len() as u32).to_le_bytes()[..], kind, payload].concat()
}
/// A pack of components (packing, samples), each in an 'icmp' when there are more than one (5.3), behind a 'fill' (5.2).
fn pack(parts: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let pair = |kind: &[u8; 4], data: &[u8]| [bx(b"sinf", &[&(W as u32).to_le_bytes()[..], &(H as u32).to_le_bytes(), kind, &[0]].concat()), bx(b"sdat", data)].concat();
    let inner: Vec<u8> = if parts.len() == 1 { pair(parts[0].0, &parts[0].1) } else { parts.iter().flat_map(|(k, d)| bx(b"icmp", &pair(k, d))).collect() };
    bx(b"pack", &[bx(b"fill", &[0; 3]), inner].concat())
}
/// A line of codes of 10 or 12 bits: the 8 highest bits of all, then the lowest, four (or two) to a byte from the lowest bits up, the block filled
/// to a whole byte (5.4.3 to 5.4.6, 5.4.14, 5.4.15 and their figures: the first sample in the lowest bits; of 12 bits Y0 above Cb).
fn split(codes: &[u32], bits: u32) -> Vec<u8> {
    let low = bits - 8;
    let per = (8 / low) as usize;
    let mut out: Vec<u8> = codes.iter().map(|c| (c >> low) as u8).collect();
    out.extend(codes.chunks(per).map(|q| q.iter().enumerate().fold(0u8, |a, (i, c)| a | ((c & ((1 << low) - 1)) as u8) << (i as u32 * low))));
    out
}
/// How a packing is written here.
#[derive(Clone, Copy, PartialEq, Debug)]
enum S {
    Code(u32),
    /// 16 bits, the largest value
    Word(u32),
    Fixed,
    Half,
    Float,
}
/// The samples of a frame in the order of the packing, as numbers that say where they are (the bits of floats).
fn codes(f: usize, n: usize, s: S) -> Vec<Vec<u32>> {
    (0..H)
        .map(|y| {
            (0..n)
                .map(|k| {
                    let v = (f * 7919 + y * 1237 + k * 4099) as u32;
                    match s {
                        S::Code(b) => v % (1 << b),
                        S::Word(m) => v % (m + 1),
                        S::Fixed => v % 65536,
                        // half floats and floats of 0 to 2 or so, and some below 0
                        S::Half => half::f16::from_f32((v % 3001) as f32 / 1000.0 - 0.5).to_bits() as u32,
                        S::Float => ((v % 30001) as f32 / 10000.0 - 0.5).to_bits(),
                    }
                })
                .collect()
        })
        .collect()
}
/// The 'sdat' of a frame of these samples.
fn data(lines: &[Vec<u32>], s: S, chroma: u32) -> Vec<u8> {
    let mut d = vec![];
    for c in lines {
        let mut line = match s {
            S::Code(8) => c.iter().map(|v| *v as u8).collect(),
            S::Code(b) => split(c, b),
            S::Word(_) | S::Fixed | S::Half => c.iter().flat_map(|v| (*v as u16).to_le_bytes()).collect::<Vec<u8>>(),
            S::Float => c.iter().flat_map(|v| v.to_le_bytes()).collect(),
        };
        // (5.4.7: lines of 4:2:2 of 16 bits are filled to whole 8 bytes)
        if chroma == 422 && matches!(s, S::Word(_) | S::Fixed) {
            line.resize(line.len().next_multiple_of(8), 0);
        }
        d.extend(line);
    }
    d
}
/// Alpha of 8 or 16 bits.
fn alpha(f: usize, two: bool) -> Vec<Vec<u32>> {
    (0..H).map(|y| (0..W).map(|x| ((f * 101 + y * 911 + x * 2731) % if two { 65536 } else { 256 }) as u32).collect()).collect()
}
fn alpha_data(a: &[Vec<u32>], two: bool) -> Vec<u8> {
    a.iter().flatten().flat_map(|v| if two { (*v as u16).to_le_bytes().to_vec() } else { vec![*v as u8] }).collect()
}
/// An MXF file of these frames (OP1a, frame-wrapped; the labels of RDD 50 Tables 3 to 5, as b_lossless.rs), of video range.
fn mxf(name: &str, bits: u32, chroma: u32, frames: &[Vec<u8>]) -> PathBuf {
    mxf_of(name, bits, chroma, frames, false)
}
/// ... or of full range: black at 0, white at the largest code (BlackRefLevel, WhiteRefLevel and ColorRange of the CDCI descriptor, ST 377-1 Annex G).
fn mxf_of(name: &str, bits: u32, chroma: u32, frames: &[Vec<u8>], full: bool) -> PathBuf {
    use pn_mxf::{Description, Pattern, Picture, Rate, Track, Wrapping, Writer};
    let l = |b: [u8; 8]| -> [u8; 16] { [&[0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d][..], &b].concat().try_into().unwrap() };
    let depth = bits.min(16);
    let pic = Picture {
        coding: l([4, 1, 2, 2, 3, 7, 1, 0]),
        container: (l([0x0d, 1, 3, 1, 2, 0x1e, 1, 0]), l([0x0d, 1, 3, 1, 2, 0x1e, 2, 0])),
        element: (0x18, 0x19),
        width: W as u32,
        height: H as u32,
        stored: (W as u32, H as u32),
        aspect: (W as u32, H as u32),
        line_map: (0, 0),
        depth,
        subsampling: (if chroma == 422 { 2 } else { 1 }, 1),
        levels: if full { (0, (1 << depth) - 1, 1 << depth) } else { (16 << (depth - 8), 235 << (depth - 8), (224 << (depth - 8)) + 1) },
        transfer: None,
        primaries: None,
        equations: None,
        signal_standard: 0,
        constant: None,
        rgba: None,
    };
    let p = dir().join(format!("dnxuc_packings_{name}.mxf"));
    let d = Description { pattern: Pattern::Op1a, rate: Rate { num: 25, den: 1 }, tracks: vec![Track::Picture(pic)], timecode: None, name: "uc".into(), company: "Pounce".into(), product: "Pounce".into(), version: "0".into(), product_uid: [1; 16], when: (2026, 12, 5, 0, 0, 0), seed: [5; 16], as11: None, wrapping: Wrapping::Frame, package_id: None, header_only: false, extra: vec![], subs: vec![], interop: false, layout: pn_mxf::Layout::Plain };
    let mut wr = Writer::create(&p, d).unwrap();
    for f in frames {
        wr.frame(&[f]).unwrap();
    }
    wr.finish().unwrap();
    p
}
fn u16_at(d: &[u8], i: usize) -> u32 {
    u16::from_le_bytes([d[i], d[i + 1]]) as u32
}
/// A packing with or without alpha: every frame comes back sample for sample, in the buffer that it names, and the file says its bits and alpha.
fn check(kind: &[u8; 4], s: S, chroma: u32, rgb: bool, with: Option<(&[u8; 4], bool, bool)>, buffer: &[u8; 4], bits: u8) {
    home();
    let name = format!("{}{}", String::from_utf8_lossy(kind).trim(), with.map_or(String::new(), |a| format!("_{}{}", String::from_utf8_lossy(a.0).trim(), if a.2 { "_first" } else { "" })));
    let n = W * if chroma == 422 { 2 } else { 3 };
    let frames: Vec<Vec<u8>> = (0..3)
        .map(|f| {
            let picture = (kind, data(&codes(f, n, s), s, chroma));
            match with {
                None => pack(&[picture]),
                Some((ak, two, first)) => {
                    let a = (ak, alpha_data(&alpha(f, two), two));
                    if first { pack(&[a, picture]) } else { pack(&[picture, a]) }
                }
            }
        })
        .collect();
    let p = mxf(&name, bits as u32, chroma, &frames);
    let c = pn_demux::open(&p).unwrap();
    let v = c.nth(pn_demux::Kind::Video, 0).unwrap().video.clone().unwrap();
    assert_eq!((v.bit_depth, v.chroma, v.alpha), (bits, chroma as u16, with.is_some()), "{name}: what the file says");
    let src = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
    assert_eq!(src.frame_count(), 3, "{name}");
    for f in [2usize, 0, 1] {
        let fr = src.get(f as i64).unwrap_or_else(|e| panic!("{name} frame {f}: {e:#}"));
        assert_eq!(pn_gpu::fourcc_str(fr.pb.format()), String::from_utf8_lossy(buffer), "{name}: the buffer");
        let lines = codes(f, n, s);
        let al = with.map(|(_, two, _)| (alpha(f, two), two));
        let amax = if with.is_some_and(|a| a.1) { 65535 } else { 255 };
        // alpha as 16 bits and as a number of 0 to 1
        let a16 = |x: usize, y: usize| al.as_ref().map_or(65535, |(a, _)| (a[y][x] * 65535 + amax / 2) / amax);
        let a1 = |x: usize, y: usize| al.as_ref().map_or(1.0, |(a, _)| a[y][x] as f32 / amax as f32);
        let planes: Vec<(Vec<u8>, usize)> = (0..fr.pb.planes().max(1)).map(|i| fr.pb.map_read(i, |d, row| (d.to_vec(), row)).unwrap()).collect();
        // the code at the top of 16 bits, and the largest code as the largest of 16 bits
        let top = |c: u32| match s {
            S::Code(b) => c << (16 - b),
            _ => c,
        };
        let full = |c: u32| {
            let max = match s {
                S::Code(b) => (1 << b) - 1,
                S::Word(m) => m,
                _ => 65535,
            };
            (c.min(max) * 65535 + max / 2) / max
        };
        for y in 0..H {
            let c = &lines[y];
            for x in 0..W {
                let at = format!("{name} frame {f} at {x},{y}");
                if rgb {
                    let (d, row) = (&planes[0].0, planes[0].1);
                    let q = [c[x * 3], c[x * 3 + 1], c[x * 3 + 2]];
                    match buffer {
                        b"BGRA" => assert_eq!(d[y * row + x * 4..][..4], [q[2] as u8, q[1] as u8, q[0] as u8, al.as_ref().map_or(255, |(a, _)| a[y][x]) as u8], "{at}"),
                        b"l64r" => {
                            let got: Vec<u32> = (0..4).map(|k| u16_at(d, y * row + x * 8 + k * 2)).collect();
                            assert_eq!(got, [full(q[0]), full(q[1]), full(q[2]), a16(x, y)], "{at}");
                        }
                        b"RGhA" => {
                            let got: Vec<u32> = (0..4).map(|k| u16_at(d, y * row + x * 8 + k * 2)).collect();
                            assert_eq!(got, [q[0], q[1], q[2], half::f16::from_f32(a1(x, y)).to_bits() as u32], "{at}");
                        }
                        _ => {
                            let got: Vec<u32> = (0..4).map(|k| u32::from_le_bytes(d[y * row + x * 16 + k * 4..][..4].try_into().unwrap())).collect();
                            let want: Vec<u32> = q.iter().map(|v| if s == S::Fixed { (*v as u16 as i16 as f32 / 16384.0).to_bits() } else { *v }).chain([a1(x, y).to_bits()]).collect();
                            assert_eq!(got, want, "{at}");
                        }
                    }
                    continue;
                }
                // Y'CbCr: the samples of luma and of the colours at x in the order of the packing
                let (yk, cb, cr) = if chroma == 422 { (x / 2 * 4 + if x % 2 == 0 { 1 } else { 3 }, x / 2 * 4, x / 2 * 4 + 2) } else { (x * 3, x * 3 + 1, x * 3 + 2) };
                let ((l, lrow), (ch, crow)) = ((&planes[0].0, planes[0].1), (&planes[1].0, planes[1].1));
                if buffer == b"s4as" {
                    assert_eq!(u16_at(l, y * lrow + x * 2), top(c[yk]), "{at}: luma");
                    let colour = |k: usize| {
                        if chroma == 444 || x % 2 == 0 {
                            top(c[k])
                        } else {
                            // between two samples of 4:2:2 their mean; at the right edge the last
                            let next = if x / 2 + 1 < W / 2 { k + 4 } else { k };
                            (top(c[k]) + top(c[next]) + 1) / 2
                        }
                    };
                    assert_eq!((u16_at(ch, y * crow + x * 4), u16_at(ch, y * crow + x * 4 + 2)), (colour(cb), colour(cr)), "{at}: colours");
                    let (a, arow) = (&planes[2].0, planes[2].1);
                    assert_eq!(u16_at(a, y * arow + x * 2), a16(x, y), "{at}: alpha");
                } else if s == S::Code(8) {
                    let cx = if chroma == 422 { x / 2 } else { x };
                    assert_eq!(l[y * lrow + x] as u32, c[yk], "{at}: luma");
                    assert_eq!((ch[y * crow + cx * 2] as u32, ch[y * crow + cx * 2 + 1] as u32), (c[cb], c[cr]), "{at}: colours");
                } else {
                    let cx = if chroma == 422 { x / 2 } else { x };
                    assert_eq!(u16_at(l, y * lrow + x * 2), top(c[yk]), "{at}: luma");
                    assert_eq!((u16_at(ch, y * crow + cx * 4), u16_at(ch, y * crow + cx * 4 + 2)), (top(c[cb]), top(c[cr])), "{at}: colours");
                }
            }
        }
    }
    drop(src);
    std::fs::remove_file(&p).unwrap();
}
/// 12 bits (5.4.5, 5.4.6, 5.4.15): the 4 lowest bits of each code from the second block.
#[test]
fn twelve_bits_come_back() {
    check(b"y212", S::Code(12), 422, false, None, b"sv22", 12);
    check(b"y412", S::Code(12), 444, false, None, b"sv44", 12);
    check(b"rg12", S::Code(12), 444, true, None, b"l64r", 12);
}
/// 16 bits and '10.6', '12.4' (4.21, 4.22, 5.4.7, 5.4.8, 5.4.16): little-endian words as they are; lines of 4:2:2 on whole 8 bytes.
#[test]
fn words_come_back() {
    check(b"y216", S::Word(0xffff), 422, false, None, b"sv22", 16);
    check(b"y416", S::Word(0xffff), 444, false, None, b"sv44", 16);
    check(b"rg16", S::Word(0xffff), 444, true, None, b"l64r", 16);
    check(b"y2p6", S::Word(0xffc0), 422, false, None, b"x422", 10);
    check(b"y4p6", S::Word(0xffc0), 444, false, None, b"x444", 10);
    check(b"rgp6", S::Word(0xffc0), 444, true, None, b"l64r", 10);
    check(b"y2p4", S::Word(0xfff0), 422, false, None, b"sv22", 12);
    check(b"y4p4", S::Word(0xfff0), 444, false, None, b"sv44", 12);
    check(b"rgp4", S::Word(0xfff0), 444, true, None, b"l64r", 12);
}
/// RGB of S2.14 (4.9), half floats and floats (5.4.16 to 5.4.18): the numbers as they are.
#[test]
fn floats_of_rgb_come_back() {
    check(b"rgS1", S::Fixed, 444, true, None, b"RGfA", 16);
    check(b" rgh", S::Half, 444, true, None, b"RGhA", 16);
    check(b" rgf", S::Float, 444, true, None, b"RGfA", 32);
}
/// Alpha of 8 and 16 bits in a component of its own (5.3.3, 5.4.19, 5.4.20), after the picture or before it: beside RGB in the fourth channel,
/// beside Y'CbCr in the plane of alpha of 's4as'.
#[test]
fn alpha_comes_back() {
    check(b"rg08", S::Code(8), 444, true, Some((b" a08", false, false)), b"BGRA", 8);
    check(b"rg08", S::Code(8), 444, true, Some((b" a16", true, true)), b"l64r", 8);
    check(b"rg12", S::Code(12), 444, true, Some((b" a16", true, false)), b"l64r", 12);
    check(b"rg10", S::Code(10), 444, true, Some((b" a08", false, true)), b"l64r", 10);
    check(b" rgh", S::Half, 444, true, Some((b" a08", false, false)), b"RGhA", 16);
    check(b" rgf", S::Float, 444, true, Some((b" a16", true, false)), b"RGfA", 32);
    check(b"y408", S::Code(8), 444, false, Some((b" a08", false, false)), b"s4as", 8);
    check(b"y210", S::Code(10), 422, false, Some((b" a16", true, true)), b"s4as", 10);
    check(b"y412", S::Code(12), 444, false, Some((b" a16", true, false)), b"s4as", 12);
    check(b"y216", S::Word(0xffff), 422, false, Some((b" a08", false, false)), b"s4as", 16);
}
/// What RDD 50 names and Pounce does not read says so when the file is opened, in the words of `refusals_deep` ("DNxUncompressed packed as '…' is not
/// read"), not as a decoder that the system lacks: Y'CbCr of half floats, floats and S2.14, planes of colours, alpha of runs. The file is still known
/// (what it holds, its bits and colours), and opening it a second time says the same.
#[test]
fn what_is_not_read_says_so() {
    home();
    let refused = |p: &PathBuf, kind: &str| {
        for _ in 0..2 {
            let e = format!("{:#}", open_video(p, 0, OpenOptions::default()).err().unwrap_or_else(|| panic!("'{kind}' is opened")));
            assert!(e.contains(&format!("DNxUncompressed packed as '{kind}' is not read")), "'{kind}': {e}");
            assert!(!e.contains("12906") && !e.contains("extension"), "'{kind}': {e}");
            let fault = open_video(p, 0, OpenOptions::default()).err().and_then(|e| e.downcast_ref::<MediaError>().map(|m| m.fault));
            assert_eq!(fault, Some(Fault::Decoder), "'{kind}'");
        }
        assert!(pn_demux::open(p).is_ok_and(|c| c.nth(pn_demux::Kind::Video, 0).is_some()), "'{kind}': the file is known");
    };
    for (kind, bytes) in [(b" y2h", 2usize), (b" y4f", 4), (b"y2S1", 2), (b" y08", 1)] {
        let n = if kind == b" y08" { W } else { W * if &kind[..3] == b" y2" || kind == b"y2S1" { 2 } else { 3 } };
        let frame = pack(&[(kind, vec![0x11; n * bytes * H])]);
        let name = format!("refused_{}", String::from_utf8_lossy(kind).trim());
        let p = mxf(&name, 16, 444, &[frame.clone(), frame]);
        refused(&p, &String::from_utf8_lossy(kind));
        std::fs::remove_file(&p).unwrap();
    }
    // alpha of runs beside a picture that is read: the picture is refused, alpha is not left out
    let n = W * 3;
    let frame = pack(&[(b"rg08", vec![9; n * H]), (b"rl08", vec![0; 64])]);
    let p = mxf("refused_rl08", 8, 444, &[frame.clone(), frame]);
    refused(&p, "rl08");
    std::fs::remove_file(&p).unwrap();
}
/// Y'CbCr of full range (the descriptor says black at 0 and white at the largest code) in a buffer that the renderer takes as 16 bits ('s4as' beside
/// alpha, 'sv22', 'sv44'): the largest code is the largest of 16 bits and the colours lie evenly around 32768, so that white is white and grey is grey
/// as the renderer reads 16 bits of full range (`pn_render::uniforms::yuv_matrix`: luma v, colours v - 32768/65535). Of video range the code stays at
/// the top of 16 bits; in buffers of 10 bits ('x422'), which say their bits, too.
#[test]
fn full_range_fills_sixteen_bits() {
    home();
    // (packing, its samples, colours, alpha, the buffer, bits of the descriptor)
    let cases: [(&[u8; 4], S, u32, Option<&[u8; 4]>, &[u8; 4], u32); 6] = [
        (b"y408", S::Code(8), 444, Some(b" a08"), b"s4as", 8),
        (b"y210", S::Code(10), 422, Some(b" a16"), b"s4as", 10),
        (b"y412", S::Code(12), 444, None, b"sv44", 12),
        (b"y2p4", S::Word(0xfff0), 422, None, b"sv22", 12),
        (b"y216", S::Word(0xffff), 422, None, b"sv22", 16),
        (b"y210", S::Code(10), 422, None, b"x422", 10),
    ];
    for full in [true, false] {
        for (kind, s, chroma, with, buffer, bits) in cases {
            let name = format!("range_{}{}_{full}", String::from_utf8_lossy(kind).trim(), with.map_or("", |_| "_alpha"));
            let n = W * if chroma == 422 { 2 } else { 3 };
            // every code once, black, white and the middle among them
            let (most, at_top) = match s {
                S::Code(b) => ((1u32 << b) - 1, 16 - b),
                S::Word(m) => (m >> m.trailing_zeros(), m.trailing_zeros()),
                _ => unreachable!(),
            };
            let code = |y: usize, k: usize| match (y * n + k) % 7 {
                0 => 0,
                1 => most,
                2 => (most + 1) / 2,
                _ => ((y * n + k) as u64 * 2654435761 % (most as u64 + 1)) as u32,
            };
            let lines: Vec<Vec<u32>> = (0..H).map(|y| (0..n).map(|k| if matches!(s, S::Word(_)) { code(y, k) << at_top } else { code(y, k) }).collect()).collect();
            let picture = (kind, data(&lines, s, chroma));
            let frame = match with {
                Some(a) => pack(&[picture, (a, alpha_data(&alpha(0, a == b" a16"), a == b" a16"))]),
                None => pack(&[picture]),
            };
            let p = mxf_of(&name, bits, chroma, &[frame.clone(), frame], full);
            let fr = open_video(&p, 0, OpenOptions::default()).and_then(|v| v.get(0)).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            std::fs::remove_file(&p).unwrap();
            assert_eq!(pn_gpu::fourcc_str(fr.pb.format()), String::from_utf8_lossy(buffer), "{name}");
            assert_eq!(fr.color.full_range, full, "{name}: what the file says");
            let planes: Vec<(Vec<u8>, usize)> = (0..2).map(|i| fr.pb.map_read(i, |d, row| (d.to_vec(), row)).unwrap()).collect();
            // what the renderer makes of a sample of 16 bits, against what the code stands for
            let sixteen = buffer != b"x422";
            let (mut worst, mut at) = (0.0f64, String::new());
            for y in 0..H {
                for x in 0..W {
                    let (yk, cb) = if chroma == 422 { (x / 2 * 4 + if x % 2 == 0 { 1 } else { 3 }, x / 2 * 4) } else { (x * 3, x * 3 + 1) };
                    let cx = if chroma == 422 { x / 2 } else { x };
                    // ('s4as' has colours of every sample)
                    let ci = if with.is_some() { x } else { cx };
                    let (l, c) = (u16_at(&planes[0].0, y * planes[0].1 + x * 2) as f64, u16_at(&planes[1].0, y * planes[1].1 + ci * 4) as f64);
                    // (of 4:2:2 with alpha the colours of every second sample are a mean)
                    let between = with.is_some() && chroma == 422 && x % 2 == 1;
                    let (yc, cc) = (code(y, yk) as f64, code(y, cb) as f64);
                    let m = most as f64;
                    let (got, want) = match (full, sixteen) {
                        // luma v and colours v - 32768/65535, against code/max and (code - middle)/max
                        (true, true) => ([l / 65535.0, c / 65535.0 - 32768.0 / 65535.0], [yc / m, (cc - (m + 1.0) / 2.0) / m]),
                        // the code at the top of 16 bits
                        _ => ([l, c], [yc * (1u32 << at_top) as f64, cc * (1u32 << at_top) as f64]),
                    };
                    for k in 0..2 {
                        // (the most negative colour of full range has no place in 16 bits: 128 of 32896 below 32768)
                        let lowest = full && sixteen && k == 1 && cc == 0.0;
                        let off = (got[k] - want[k]).abs() * if full && sixteen { 65535.0 } else { 1.0 };
                        if !lowest && !(between && k == 1) && off > worst {
                            (worst, at) = (off, format!("{x},{y} {}: got {} want {}", ["luma", "colour"][k], got[k], want[k]));
                        }
                    }
                }
            }
            assert!(worst <= 0.5 + 1e-9, "{name}: {worst} of 65535 off at {at}");
        }
    }
}
/// Bits and colours are those of the packing (RDD 50 5.3.1, Table 1), also where the descriptor of the file says others.
#[test]
fn the_packing_says_bits_and_colours() {
    home();
    for (kind, s, chroma, bits) in [(b"y212", S::Code(12), 422, 12u8), (b"y416", S::Word(0xffff), 444, 16), (b"rgp6", S::Word(0xffc0), 444, 10), (b" rgf", S::Float, 444, 32)] {
        let n = W * if chroma == 422 { 2 } else { 3 };
        let frame = pack(&[(kind, data(&codes(0, n, s), s, chroma))]);
        let name = format!("said_{}", String::from_utf8_lossy(kind).trim());
        // (a descriptor of 8 bits and of the other colours)
        let p = mxf(&name, 8, if chroma == 422 { 444 } else { 422 }, &[frame.clone(), frame]);
        let v = pn_demux::open(&p).unwrap().nth(pn_demux::Kind::Video, 0).unwrap().video.clone().unwrap();
        let got = open_video(&p, 0, OpenOptions::default()).and_then(|s| s.get(0).map(|_| ()));
        std::fs::remove_file(&p).unwrap();
        assert_eq!((v.bit_depth, v.chroma), (bits, chroma as u16), "{name}");
        got.unwrap_or_else(|e| panic!("{name}: {e:#}"));
    }
}
