//! Against OpenJPH 0.26.0 as an outside program: code-blocks that `ojph_compress` made are decoded here and must give the picture
//! (or, lossy, the same picture through `ojph_expand` once coded again here); code-blocks coded here, wrapped in a codestream,
//! must give `ojph_expand` the picture they hold.

mod mini;

use mini::{Block, Pgm, Rng, Stream};
use pn_htj2k::{Coded, Options, decode, encode, encode_with};

/// A picture that looks like one: light falling across, edges, texture, noise. No sample is 0 (OpenJPH 0.26.0 codes an 8-bit
/// sample 0 without decomposition as 128: its Mb leaves no room for −2^(B−1)).
fn picture(w: usize, h: usize, bits: u8, seed: u64) -> Pgm {
    let mut rng = Rng(seed);
    let max = (1u32 << bits) - 1;
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f64 / w as f64, y as f64 / h as f64);
            let mut v = 0.15 + 0.6 * fx * (1.0 - 0.4 * fy);
            v += 0.08 * ((x as f64 * 0.31).sin() * (y as f64 * 0.17).cos());
            if (x as f64 - w as f64 * 0.6).hypot(y as f64 - h as f64 * 0.4) < w.min(h) as f64 * 0.25 {
                v += 0.2;
            }
            if y * 7 / h.max(1) == 3 {
                v -= 0.1;
            }
            let noise = (rng.below(1001) as f64 / 1000.0 - 0.5) * 0.02;
            let s = ((v + noise) * max as f64).round().clamp(1.0, max as f64);
            px.push(s as u32);
        }
    }
    Pgm { w, h, bits, px }
}

/// A picture like a detail sub-band: mid-grey, small noise, a few strong edges; at the low bit-planes most samples are not
/// significant, so the SigProp pass has work.
fn sparse(w: usize, h: usize, bits: u8, seed: u64) -> Pgm {
    let mut rng = Rng(seed);
    let mid = 1i64 << (bits - 1);
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let r = rng.next();
            let mut v = mid + ((r % 9) as i64 - 4) * (r >> 8).is_multiple_of(3) as i64;
            if (x * 7 + y * 3) % 23 == 0 || r.is_multiple_of(97) {
                v += ((r >> 16) % 200) as i64 - 100;
            }
            v.clamp(1, 2 * mid - 1) as u32
        })
        .collect();
    Pgm { w, h, bits, px }
}

fn compress(pic: &Pgm, cbw: usize, cbh: usize, extra: &[&str]) -> Vec<u8> {
    let (src, dst) = (mini::temp("pic", "pgm"), mini::temp("ojph", "j2c"));
    pic.write(&src);
    let bs = format!("{{{cbw},{cbh}}}");
    let mut args = vec!["-i", src.to_str().unwrap(), "-o", dst.to_str().unwrap(), "-num_decomps", "0", "-block_size", &bs];
    args.extend_from_slice(extra);
    let ok = mini::run(mini::COMPRESS, &args);
    let d = std::fs::read(&dst).ok();
    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&dst).ok();
    assert!(ok, "ojph_compress failed");
    d.unwrap()
}

fn expand(stream: &[u8]) -> Pgm {
    let (src, dst) = (mini::temp("cs", "j2c"), mini::temp("out", "pgm"));
    std::fs::write(&src, stream).unwrap();
    let ok = mini::run(mini::EXPAND, &["-i", src.to_str().unwrap(), "-o", dst.to_str().unwrap()]);
    let pic = ok.then(|| Pgm::read(&dst));
    std::fs::remove_file(&src).ok();
    std::fs::remove_file(&dst).ok();
    pic.expect("ojph_expand failed")
}

fn decode_block(s: &Stream, b: &Block) -> (Vec<i32>, u8) {
    let mut out = vec![0; b.w * b.h];
    let c = Coded {
        data: &b.data,
        cleanup: b.cleanup,
        passes: b.passes,
        mb: s.mb(),
        zero: b.zero,
        width: b.w,
        height: b.h,
        causal: s.causal(),
    };
    let low = decode(&c, &mut out, b.w).unwrap_or_else(|e| panic!("block at ({},{}) {}x{}: {e}", b.x0, b.y0, b.w, b.h));
    (out, low)
}

/// OpenJPH's code-blocks of lossless pictures decode to the picture.
#[test]
fn decodes_what_openjph_codes_losslessly() {
    if !mini::have_openjph() {
        return;
    }
    let cases: &[(usize, usize, u8, usize, usize)] = &[
        (13, 7, 8, 64, 64),
        (64, 64, 8, 64, 64),
        (64, 64, 12, 64, 64),
        (61, 37, 12, 64, 64),
        (200, 150, 12, 32, 32),
        (100, 60, 12, 16, 16),
        (256, 128, 12, 64, 16),
        (130, 70, 10, 16, 64),
        (90, 45, 16, 32, 128),
        (33, 300, 12, 4, 1024),
        (300, 9, 14, 1024, 4),
        (50, 50, 1, 8, 8),
        (40, 40, 4, 4, 4),
    ];
    let mut blocks = 0;
    for (n, &(w, h, bits, cbw, cbh)) in cases.iter().enumerate() {
        let pic = picture(w, h, bits, 100 + n as u64);
        let s = mini::parse(&compress(&pic, cbw, cbh, &["-reversible", "true"]));
        assert_eq!((s.w, s.h, s.bits, s.cbw, s.cbh), (w, h, bits, cbw, cbh), "case {n}");
        let shift = 1i32 << (bits - 1);
        for b in &s.blocks {
            let (out, low) = decode_block(&s, b);
            assert_eq!(low, 0);
            for y in 0..b.h {
                for x in 0..b.w {
                    let want = pic.px[(b.y0 + y) * w + b.x0 + x] as i32 - shift;
                    assert_eq!(
                        out[y * b.w + x],
                        want,
                        "case {n}: {w}x{h} {bits} bits, block {cbw}x{cbh} at ({},{}), sample ({x},{y})",
                        b.x0,
                        b.y0
                    );
                }
            }
            blocks += 1;
        }
    }
    eprintln!("{blocks} code-blocks of OpenJPH decoded");
}

/// Lossy: OpenJPH's quantization indices, decoded here and coded again here, give `ojph_expand` the very picture it gives of the
/// original.
#[test]
fn lossy_indices_survive_decoding_and_coding_again() {
    if !mini::have_openjph() {
        return;
    }
    let cases: &[(usize, usize, u8, usize, usize, &str)] =
        &[(64, 64, 8, "0.01"), (120, 80, 12, "0.002"), (77, 51, 12, "0.05"), (128, 128, 10, "0.0005"), (90, 33, 16, "0.0001")]
            .map(|(w, h, b, q)| (w, h, b, 32, 32, q));
    for (n, &(w, h, bits, cbw, cbh, q)) in cases.iter().enumerate() {
        let pic = picture(w, h, bits, 200 + n as u64);
        let original = compress(&pic, cbw, cbh, &["-reversible", "false", "-qstep", q]);
        let s = mini::parse(&original);
        assert!(!s.reversible);
        let mut again = vec![];
        let mut nonzero = 0;
        for b in &s.blocks {
            let (out, low) = decode_block(&s, b);
            assert_eq!(low, 0);
            nonzero += out.iter().filter(|&&v| v != 0).count();
            let e = encode(&out, b.w, b.w, b.h, s.mb(), 0);
            again.push(Block { passes: e.passes, zero: e.zero, cleanup: e.cleanup, data: e.data, ..b.clone() });
        }
        assert!(nonzero > w * h / 4, "case {n}: the indices are mostly 0");
        let a = expand(&original);
        let b = expand(&mini::write(&s.main, w, h, cbw, cbh, &again));
        assert_eq!(a.px, b.px, "case {n}");
    }
}

/// What OpenJPH reconstructs of an index known down to bit-plane `low`: the middle of the bin when bit-planes are missing.
fn openjph_value(q: i32, low: u8) -> i32 {
    if q == 0 || low == 0 {
        return q;
    }
    let m = q.unsigned_abs() as i32 + (1 << (low - 1));
    if q < 0 { -m } else { m }
}

/// Code-blocks coded here (bit-planes dropped, refinement passes, placeholder passes, vertically causal) decode in OpenJPH to what
/// they hold.
#[test]
fn openjph_decodes_what_is_coded_here() {
    if !mini::have_openjph() {
        return;
    }
    // (w, h, bits, cbw, cbh, guard, p, refine, causal, placeholders)
    let cases: &[(usize, usize, u8, usize, usize, u8, u8, bool, bool, u8)] = &[
        (64, 64, 8, 64, 64, 1, 0, false, false, 0),
        (13, 7, 8, 64, 64, 2, 0, false, false, 0),
        (150, 100, 12, 32, 32, 1, 0, false, false, 0),
        (150, 100, 12, 32, 32, 3, 0, false, false, 2),
        (150, 100, 12, 16, 16, 1, 3, false, false, 0),
        (97, 65, 12, 64, 16, 2, 5, false, true, 1),
        (97, 65, 12, 64, 64, 1, 2, true, false, 0),
        (97, 65, 12, 64, 64, 1, 2, true, true, 0),
        (128, 96, 12, 32, 32, 2, 0, true, false, 3),
        (128, 96, 12, 16, 64, 1, 4, true, true, 0),
        (61, 23, 16, 32, 32, 1, 1, true, false, 0),
        (61, 23, 16, 32, 32, 1, 0, false, false, 9),
        (40, 300, 10, 4, 1024, 1, 1, true, false, 0),
        (300, 13, 10, 1024, 4, 1, 1, true, true, 0),
        (33, 33, 12, 8, 8, 1, 6, true, false, 1),
        // sparse pictures from here on
        (96, 64, 10, 32, 32, 1, 1, true, false, 0),
        (96, 64, 10, 32, 32, 1, 1, true, true, 0),
        (96, 64, 10, 64, 16, 1, 2, true, true, 1),
        (70, 50, 12, 16, 16, 1, 0, true, true, 0),
        (70, 50, 12, 64, 64, 2, 0, true, false, 0),
        (70, 50, 12, 64, 64, 1, 3, false, true, 0),
    ];
    let first_sparse = 15;
    for (n, &(w, h, bits, cbw, cbh, guard, p, refine, causal, ph)) in cases.iter().enumerate() {
        let pic = if n < first_sparse { picture(w, h, bits, 300 + n as u64) } else { sparse(w, h, bits, 300 + n as u64) };
        // Mb = guard + eps - 1 with eps = bits: room for the magnitudes, more the more guard bits
        let mb = guard + bits - 1;
        let shift = 1i32 << (bits - 1);
        let mut blocks = vec![];
        let mut want = vec![0i32; w * h];
        for (x0, y0, bw, bh) in mini::cells(w, h, cbw, cbh) {
            let v: Vec<i32> =
                (0..bh).flat_map(|y| (0..bw).map(move |x| (x0 + x, y0 + y))).map(|(x, y)| pic.px[y * w + x] as i32 - shift).collect();
            let e = encode_with(&v, bw, bw, bh, mb, p, Options { refine, causal, placeholders: ph });
            // what this crate decodes of it, as OpenJPH reconstructs it
            let mut out = vec![0; bw * bh];
            let c = Coded { data: &e.data, cleanup: e.cleanup, passes: e.passes, mb, zero: e.zero, width: bw, height: bh, causal };
            let low = if e.passes == 0 { mb } else { decode(&c, &mut out, bw).unwrap() };
            if !refine {
                let m = |x: i32| ((x.unsigned_abs() >> p << p) as i32) * x.signum();
                assert!(v.iter().zip(&out).all(|(&a, &b)| m(a) == b), "case {n}: round trip");
                if e.passes > 0 {
                    assert_eq!(low, p);
                }
            } else {
                if e.passes.is_multiple_of(3) {
                    assert_eq!(low, p);
                }
                if e.passes.is_multiple_of(3) {
                    assert_eq!(out, mini::expect_refined(&v, bw, bh, p, causal, true), "case {n}: block at ({x0},{y0})");
                }
            }
            for y in 0..bh {
                for x in 0..bw {
                    want[(y0 + y) * w + x0 + x] = openjph_value(out[y * bw + x], low) + shift;
                }
            }
            blocks.push(Block { x0, y0, w: bw, h: bh, passes: e.passes, zero: e.zero, cleanup: e.cleanup, data: e.data });
        }
        let main = mini::main_header(w, h, bits, cbw, cbh, causal, true, guard, bits, 0);
        let got = expand(&mini::write(&main, w, h, cbw, cbh, &blocks));
        let max = (1i32 << bits) - 1;
        for i in 0..w * h {
            assert_eq!(got.px[i] as i32, want[i].clamp(0, max), "case {n}: sample ({},{})", i % w, i / w);
        }
    }
}

/// The SigProp pass alone (Z_blk = 2): the refinement segment that SigProp and MagRef share, with the passes saying 2.
#[test]
fn sigprop_without_magref() {
    if !mini::have_openjph() {
        return;
    }
    for (n, &(w, h, cbw, cbh, p, causal)) in [
        (80usize, 70usize, 32usize, 32usize, 2u8, false),
        (80, 70, 16, 64, 1, true),
        (45, 45, 64, 64, 3, false),
        (80, 70, 32, 32, 1, true),
        (80, 70, 64, 64, 2, false),
    ]
    .iter()
    .enumerate()
    {
        let bits = 12;
        let pic = if n < 3 { picture(w, h, bits, 400 + n as u64) } else { sparse(w, h, bits, 400 + n as u64) };
        let mb = bits;
        let shift = 1i32 << (bits - 1);
        let mut blocks = vec![];
        let mut want = vec![0i32; w * h];
        for (x0, y0, bw, bh) in mini::cells(w, h, cbw, cbh) {
            let v: Vec<i32> =
                (0..bh).flat_map(|y| (0..bw).map(move |x| (x0 + x, y0 + y))).map(|(x, y)| pic.px[y * w + x] as i32 - shift).collect();
            let e = encode_with(&v, bw, bw, bh, mb, p, Options { refine: true, causal, placeholders: 0 });
            assert_eq!(e.passes, 3);
            let mut out = vec![0; bw * bh];
            let c = Coded { data: &e.data, cleanup: e.cleanup, passes: 2, mb, zero: e.zero, width: bw, height: bh, causal };
            assert_eq!(decode(&c, &mut out, bw), Ok(p));
            assert_eq!(out, mini::expect_refined(&v, bw, bh, p, causal, false), "case {n}: block at ({x0},{y0})");
            for y in 0..bh {
                for x in 0..bw {
                    let q = out[y * bw + x];
                    // significant in the cleanup pass: bit-plane p unknown; from the SigProp pass: known
                    let low = if q.unsigned_abs() >= 1 << (p + 1) { p + 1 } else { p };
                    want[(y0 + y) * w + x0 + x] = openjph_value(q, low) + shift;
                }
            }
            blocks.push(Block { x0, y0, w: bw, h: bh, passes: 2, zero: e.zero, cleanup: e.cleanup, data: e.data });
        }
        let main = mini::main_header(w, h, bits, cbw, cbh, causal, true, 1, bits, 0);
        let got = expand(&mini::write(&main, w, h, cbw, cbh, &blocks));
        for i in 0..w * h {
            assert_eq!(got.px[i] as i32, want[i].clamp(0, 4095), "case {n}: sample ({},{})", i % w, i / w);
        }
    }
}
