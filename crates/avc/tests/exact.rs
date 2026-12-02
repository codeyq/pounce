//! The decoded picture equals the one that ffmpeg makes of the same stream, sample by sample.
mod common;
use common::*;
use pn_avc::*;

fn check(name: &str, d: &[u8], pix: &str) {
    let pictures = pictures(d);
    let mut sets = Sets::default();
    let mut ours = vec![];
    let mut info = None;
    for (n, p) in pictures.iter().enumerate() {
        sets.take(p).unwrap_or_else(|e| panic!("{name}: {e}"));
        let i = sets.info(p).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (v, r) = planar(&sets, p, &i, 1 + n * 5).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(r.exact(), "{name}, picture {n}: {r:?}");
        ours.push(v);
        info = Some(i);
    }
    let i = info.expect("a picture");
    let theirs = reference(name, d, pix);
    for (n, (a, b)) in ours.iter().zip(theirs.chunks(ours[0].len())).enumerate() {
        if let Some(x) = difference(&i, a, b) {
            panic!("{name}, picture {n}: {x}");
        }
    }
    assert_eq!(ours.len() * ours[0].len(), theirs.len(), "{name}: {} pictures", ours.len());
    println!("exact: {name} {i:?}");
}
fn run(specs: &[Spec]) {
    if !have_ffmpeg() {
        return;
    }
    let only = std::env::var("ONLY").ok();
    let mut bad = vec![];
    for s in specs.iter().filter(|s| only.as_deref().is_none_or(|o| s.name == o)) {
        let d = encode(s, 3);
        if std::panic::catch_unwind(|| check(s.name, &d, s.pix)).is_err() {
            bad.push(s.name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
const NOISE: &str = "testsrc2|noise=alls=60:allf=t";
const HEAVY: &str = "testsrc2|noise=alls=100:allf=t+u";
const PLAIN: &str = "testsrc2";
const FRACTAL: &str = "mandelbrot";
/// The lines of two moments: macroblocks of both kinds.
const LACED: &str = "testsrc2|noise=alls=20:allf=t,tinterlace=mode=interleave_top,setfield=tff";
const fn s(name: &'static str, source: &'static str, w: u32, h: u32, pix: &'static str, args: &'static str) -> Spec {
    Spec { name, source, size: (w, h), pix, args }
}
const OFF: &str = "-aud 1 -x264-params no-deblock=1:cabac=0:8x8dct=0";
#[test]
fn frames_cavlc() {
    run(&[
        s("v8", NOISE, 320, 192, "yuv420p", OFF),
        s("v8b", FRACTAL, 322, 182, "yuv420p", "-aud 1 -qp 12 -x264-params no-deblock=1:cabac=0:8x8dct=1"),
        s("v10", NOISE, 320, 192, "yuv420p10le", "-aud 1 -x264-params no-deblock=1:cabac=0:8x8dct=1"),
        s("v422", FRACTAL, 640, 360, "yuv422p10le", "-aud 1 -qp 8 -x264-params no-deblock=1:cabac=0:8x8dct=1"),
        s("v422b", HEAVY, 640, 360, "yuv422p10le", "-aud 1 -qp 30 -x264-params no-deblock=1:cabac=0:8x8dct=0"),
        s("v422c", NOISE, 640, 360, "yuv422p", "-aud 1 -qp 20 -x264-params no-deblock=1:cabac=0:8x8dct=1"),
        s("vdeblock", FRACTAL, 640, 360, "yuv422p10le", "-aud 1 -qp 34 -x264-params cabac=0:8x8dct=1"),
        s("vdeblock2", NOISE, 640, 360, "yuv420p10le", "-aud 1 -qp 38 -x264-params cabac=0:8x8dct=0:deblock=3,2:slices=3"),
        s("vslices", PLAIN, 640, 368, "yuv422p10le", "-aud 1 -qp 26 -x264-params cabac=0:slices=8"),
        s("vfine", HEAVY, 320, 192, "yuv422p10le", "-aud 1 -qp 1 -x264-params cabac=0"),
    ]);
}
#[test]
fn frames_cabac() {
    run(&[
        s("c8", NOISE, 320, 192, "yuv420p", "-aud 1 -x264-params no-deblock=1:8x8dct=0"),
        s("c8b", FRACTAL, 322, 182, "yuv420p", "-aud 1 -qp 12 -x264-params 8x8dct=1"),
        s("c10", NOISE, 320, 192, "yuv420p10le", "-aud 1 -x264-params 8x8dct=1"),
        s("c422", FRACTAL, 640, 360, "yuv422p10le", "-aud 1 -qp 8 -x264-params 8x8dct=1"),
        s("c422b", HEAVY, 640, 360, "yuv422p10le", "-aud 1 -qp 30 -x264-params 8x8dct=0:slices=5"),
        s("c422c", NOISE, 640, 360, "yuv422p", "-aud 1 -qp 33 -x264-params 8x8dct=1:chroma-qp-offset=5"),
        s("cfine", HEAVY, 320, 192, "yuv422p10le", "-aud 1 -qp 1"),
        s("cqm", FRACTAL, 640, 360, "yuv422p10le", "-aud 1 -qp 24 -x264-params cqm=jvt:aq-mode=1"),
    ]);
}
#[test]
fn frames_of_both_kinds() {
    run(&[
        s("m8", LACED, 320, 192, "yuv420p", "-aud 1 -qp 20 -flags +ildct -x264-params tff=1:cabac=0:no-deblock=1:8x8dct=0"),
        s("m8b", LACED, 320, 192, "yuv420p", "-aud 1 -qp 20 -flags +ildct -x264-params tff=1:cabac=0:no-deblock=1"),
        s("m8c", LACED, 320, 192, "yuv420p", "-aud 1 -qp 20 -flags +ildct -x264-params tff=1:no-deblock=1"),
        s("m8d", LACED, 320, 192, "yuv420p", "-aud 1 -qp 32 -flags +ildct -x264-params tff=1"),
        s("m10", LACED, 640, 352, "yuv420p10le", "-aud 1 -qp 24 -flags +ildct -x264-params tff=1"),
        s("m422v", LACED, 640, 360, "yuv422p10le", "-aud 1 -qp 24 -flags +ildct -x264-params tff=1:cabac=0:no-deblock=1"),
        s("m422c", LACED, 640, 360, "yuv422p10le", "-aud 1 -qp 24 -flags +ildct -x264-params tff=1:no-deblock=1"),
        s("m422d", LACED, 640, 360, "yuv422p10le", "-aud 1 -qp 34 -flags +ildct -x264-params bff=1:slices=4"),
        s("m422e", LACED, 640, 360, "yuv422p10le", "-aud 1 -qp 36 -flags +ildct -x264-params tff=1:cabac=0:deblock=2,3"),
        s("mfine", HEAVY, 320, 192, "yuv422p10le", "-aud 1 -qp 1 -flags +ildct -x264-params tff=1"),
    ]);
}
/// Two pictures of x264 become the fields of one: the same data under other headers, so that the coefficients lie elsewhere and the filter is that of
/// fields. What comes of it is no picture of anything, but both decoders must read it alike.
fn fields_of(d: &[u8]) -> Vec<u8> {
    use write::{Bits, unit};
    struct In(Vec<bool>, usize);
    impl In {
        fn new(nal: &[u8]) -> In {
            let raw = unescaped(&nal[1..]);
            let mut bits: Vec<bool> = raw.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1)).collect();
            while bits.pop() == Some(false) {}
            In(bits, 0)
        }
        fn u(&mut self, n: u32) -> u32 {
            (0..n).fold(0, |v, _| {
                self.1 += 1;
                v << 1 | u32::from(self.0[self.1 - 1])
            })
        }
        fn ue(&mut self) -> u32 {
            let mut n = 0;
            while self.u(1) == 0 {
                n += 1;
            }
            (1 << n) - 1 + self.u(n)
        }
        fn rest(&mut self, o: &mut Bits) {
            while self.1 < self.0.len() {
                o.u(1, u32::from(self.0[self.1]));
                self.1 += 1;
            }
        }
    }
    let (mut num, mut poc, mut sizes) = (0, None, 0);
    let mut o = vec![];
    for (n, picture) in pictures(d).iter().enumerate() {
        let low = n % 2 == 1;
        for nal in picture {
            match nal[0] & 31 {
                7 if !low => {
                    let (mut i, mut s) = (In::new(nal), Bits::default());
                    for n in [8, 8, 8] {
                        s.u(n, i.u(n));
                    }
                    for _ in 0..4 {
                        s.ue(i.ue());
                    }
                    s.u(1, i.u(1));
                    assert_eq!(i.u(1), 0, "flat matrices");
                    s.u(1, 0);
                    let v = i.ue();
                    num = v + 4;
                    s.ue(v);
                    let v = i.ue();
                    s.ue(v);
                    if v == 0 {
                        let v = i.ue();
                        poc = Some(v + 4);
                        s.ue(v);
                    }
                    s.ue(i.ue().max(1)).u(1, i.u(1)).ue(i.ue());
                    sizes = i.ue();
                    s.ue(sizes);
                    assert_eq!(i.u(1), 1);
                    s.u(2, 0);
                    i.rest(&mut s);
                    o.extend(unit(nal[0], &s.close()));
                }
                5 => {
                    let (mut i, mut s) = (In::new(nal), Bits::default());
                    s.ue(i.ue()).ue(i.ue()).ue(i.ue());
                    s.u(num, i.u(num)).u(1, 1).u(1, u32::from(low));
                    let id = i.ue();
                    if !low {
                        s.ue((n as u32 / 2) % 2);
                    }
                    let _ = id;
                    if let Some(p) = poc {
                        i.u(p);
                        s.u(p, u32::from(low));
                    }
                    i.u(2);
                    if low { s.u(1, 0) } else { s.u(2, 0) };
                    i.rest(&mut s);
                    o.extend(unit(if low { 0x61 } else { 0x65 }, &s.close()));
                }
                9 if !low => o.extend(unit(9, &nal[1..])),
                8 if !low => o.extend(unit(nal[0], &nal[1..])),
                _ => {}
            }
        }
    }
    assert!(sizes > 0);
    o
}
#[test]
fn fields_coded_apart() {
    if !have_ffmpeg() {
        return;
    }
    for x in [
        s("f8", NOISE, 320, 96, "yuv420p", "-aud 1 -qp 24 -profile:v high -x264-params cabac=0:8x8dct=1"),
        s("f8b", FRACTAL, 320, 96, "yuv422p", "-aud 1 -qp 30 -x264-params cabac=0:8x8dct=1:slices=2"),
        s("f10", NOISE, 320, 176, "yuv420p10le", "-aud 1 -qp 34 -x264-params cabac=0:8x8dct=1"),
        s("f422", FRACTAL, 640, 176, "yuv422p10le", "-aud 1 -qp 20 -x264-params cabac=0:8x8dct=1"),
        s("f422b", HEAVY, 640, 176, "yuv422p10le", "-aud 1 -qp 36 -x264-params cabac=0:8x8dct=1:slices=4"),
        s("f422c", HEAVY, 640, 176, "yuv422p10le", "-aud 1 -qp 26 -x264-params cabac=0:no-deblock=1"),
    ] {
        let d = fields_of(&encode(&x, 4));
        check(x.name, &d, x.pix);
    }
}
/// No encoder of this Mac gives Cb and Cr offsets of their own: the parameters say other ones than the pictures were made with, which both decoders must
/// read alike.
#[test]
fn offsets_of_each_colour() {
    if !have_ffmpeg() {
        return;
    }
    for (first, second) in [(0, 9), (-12, 5), (7, -11)] {
        let x = s("offsets", FRACTAL, 320, 192, "yuv422p10le", "-aud 1 -qp 30 -x264-params cabac=0:8x8dct=1");
        let mut d = vec![];
        for n in units(&encode(&x, 2)) {
            if n[0] & 31 == 8 {
                // one SPS, one PPS, CAVLC, blocks of 8, flat matrices
                let mut b = write::Bits::default();
                b.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).se(4).se(0).se(first).u(3, 0b100).u(2, 0b10).se(second);
                d.extend(write::unit(n[0], &b.close()));
            } else {
                d.extend(write::unit(n[0], &unescaped(&n[1..])));
            }
        }
        check(&format!("offsets {first} {second}"), &d, x.pix);
    }
}
/// A unit without its escapes.
fn unescaped(n: &[u8]) -> Vec<u8> {
    let (mut o, mut zeros) = (vec![], 0);
    for &b in n {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        o.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    o
}
/// Samples that are written as they are: both fields, whichever comes first, both codes; what is decoded is what was written.
#[test]
fn plain_samples() {
    if !have_ffmpeg() {
        return;
    }
    for (bits, chroma, cabac, apart, top_first) in [
        (10, 422, false, true, true),
        (10, 422, true, true, true),
        (10, 422, true, true, false),
        (10, 420, false, true, false),
        (10, 420, true, true, true),
        (8, 422, true, true, true),
        (8, 420, false, true, true),
        (10, 422, false, false, true),
        (10, 422, true, false, true),
        (10, 420, true, false, true),
        (8, 422, true, false, true),
    ] {
        let k = write::Kind { w: 64, h: 88, bits, chroma, cabac, apart, top_first };
        let max = (1u32 << bits) - 1;
        let f = |n: u32| move |p: usize, x: usize, y: usize| (x as u32 * 7919 + y as u32 * 104_729 + p as u32 * 31 + n * 17).wrapping_mul(2_654_435_761) >> 7 & max;
        let d: Vec<u8> = (0..3).flat_map(|n| k.picture(n, |a| (a * 7 + a / 3) % 3 == 0, f(n))).collect();
        let name = format!("{k:?}");
        let i = Info { width: 64, height: 88, bits: bits as u8, chroma: chroma as u16, fields: true };
        for (n, p) in pictures(&d).iter().enumerate() {
            let mut sets = Sets::default();
            sets.take(p).unwrap();
            assert_eq!(sets.info(p), Ok(i), "{name}");
            let (v, r) = planar(&sets, p, &i, 2).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(r.exact(), "{name}: {r:?}");
            let cells: Vec<(usize, usize, usize)> =
                (0..3).flat_map(|p| (0..if p > 0 && chroma == 420 { 44 } else { 88 }).flat_map(move |y| (0..if p > 0 { 32 } else { 64 }).map(move |x| (p, x, y)))).collect();
            let bytes = if bits == 8 { 1 } else { 2 };
            assert_eq!(v.len(), cells.len() * bytes);
            for (s, (p, x, y)) in v.chunks(bytes).zip(cells) {
                let got = if bytes == 1 { s[0] as u32 } else { u16::from_le_bytes([s[0], s[1]]) as u32 };
                assert_eq!(got, f(n as u32)(p, x, y), "{name}: picture {n}, plane {p}, {x},{y}");
            }
        }
        check(&name, &d, k.pix());
    }
}
#[test]
fn avc_intra() {
    run(&[
        s("i50", NOISE, 1440, 1080, "yuv420p10le", "-aud 1 -r 25 -x264-params avcintra-class=50"),
        s("i50t", LACED, 1440, 1080, "yuv420p10le", "-aud 1 -r 25 -flags +ildct -x264-params avcintra-class=50:tff=1"),
        s("i50h", FRACTAL, 960, 720, "yuv420p10le", "-aud 1 -r 25 -x264-params avcintra-class=50"),
        s("i100", NOISE, 1920, 1080, "yuv422p10le", "-aud 1 -r 25 -x264-params avcintra-class=100"),
        s("i100t", LACED, 1920, 1080, "yuv422p10le", "-aud 1 -r 25 -flags +ildct -x264-params avcintra-class=100:tff=1"),
        s("i100h", FRACTAL, 1280, 720, "yuv422p10le", "-aud 1 -r 25 -x264-params avcintra-class=100"),
        s("i200t", LACED, 1920, 1080, "yuv422p10le", "-aud 1 -r 25 -flags +ildct -x264-params avcintra-class=200:tff=1"),
    ]);
}
/// A macroblock of plain samples beside one that is coded, of 10 bits: the filter takes a qp of 0 for it (8.7.2), whatever the depth. The values are worked out
/// by hand from 8.7.2.2 and 8.7.2.4: of qp 51 and 0 comes 26, so that the thresholds are 60 and 24 and 12 is below 60 / 4 + 2.
#[test]
fn plain_samples_beside_coded_ones() {
    use write::{Bits, unit};
    let mut sps = Bits::default();
    sps.u(8, 110).u(8, 0).u(8, 40).ue(0).ue(1).ue(2).ue(2).u(2, 0).ue(0).ue(2).ue(1).u(1, 0).ue(1).ue(0).u(1, 1).u(1, 1).u(1, 0).u(1, 0);
    let mut pps = Bits::default();
    pps.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).se(25).se(0).se(0).u(3, 0);
    let mut s = Bits::default();
    // an IDR picture: its header; grey without coefficients (I_16x16_2_0_0, qp 51); plain samples
    s.ue(0).ue(7).ue(0).u(4, 0).ue(0).u(2, 0).se(0);
    s.ue(3).ue(0).se(0).u(1, 1);
    s.ue(25);
    s.align(false);
    for v in [524; 256].into_iter().chain([512; 128]) {
        s.u(10, v);
    }
    let d = [unit(0x67, &sps.close()), unit(0x68, &pps.close()), unit(0x65, &s.close())].concat();
    let nals = units(&d);
    let mut sets = Sets::default();
    sets.take(&nals).unwrap();
    let i = sets.info(&nals).unwrap();
    assert_eq!((i.width, i.height, i.bits, i.chroma), (32, 16, 10, 420));
    let (v, r) = planar(&sets, &nals, &i, 1).unwrap();
    assert!(r.exact(), "{r:?}");
    let line = |v: &[u8], y: usize| -> Vec<u16> { v[y * 64..][..64].chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect() };
    for y in 0..16 {
        let l = line(&v, y);
        assert_eq!(l[12..20], [512, 514, 515, 517, 520, 521, 523, 524], "line {y}");
        assert!(l[..13].iter().all(|x| *x == 512) && l[19..].iter().all(|x| *x == 524));
    }
    if have_ffmpeg() {
        println!("ffmpeg: {:?}", &line(&reference("beside", &d, "yuv420p10le"), 8)[12..20]);
    }
}
