//! decode(encode(x)) == x with the bit-planes below p zeroed: random and structured blocks of every size T.800 allows, every p and
//! mb, both context modes; and the tables of Annex C as the coder reads them.

mod mini;

use pn_htj2k::{Coded, Options, decode, encode, encode_with};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Kinds of content: what a code-block of a sub-band can look like.
fn fill(rng: &mut Rng, kind: u32, w: usize, h: usize, mb: u8) -> Vec<i32> {
    let max = (1i64 << mb) - 1;
    let mut v = vec![0i32; w * h];
    for y in 0..h {
        for x in 0..w {
            let r = rng.next();
            let val: i64 = match kind {
                // uniform over the whole range
                0 => (r % (2 * max as u64 + 1)) as i64 - max,
                // sparse: mostly 0, a few large
                1 => {
                    if r.is_multiple_of(13) {
                        ((r >> 8) % (max as u64 + 1)) as i64 * if r & 1 == 0 { 1 } else { -1 }
                    } else {
                        0
                    }
                }
                // Laplacian-like small values (detail sub-band)
                2 => {
                    let e = (r >> 32) % (mb as u64 + 1);
                    let m = ((r >> 8) & ((1u64 << e) - 1)) as i64 >> ((r >> 40) % 6);
                    m.min(max) * if r & 1 == 0 { 1 } else { -1 }
                }
                // smooth ramp (low-pass sub-band) with noise
                3 => {
                    let base = ((x * 37 + y * 11) as i64 * max / ((w * 37 + h * 11) as i64 + 1)) - max / 2;
                    (base + (r % 7) as i64 - 3).clamp(-max, max)
                }
                // all the largest magnitude
                4 => {
                    if r & 1 == 0 {
                        max
                    } else {
                        -max
                    }
                }
                // ones and minus ones
                5 => [0, 1, -1][(r % 3) as usize],
                // one significant sample somewhere
                _ => 0,
            };
            v[y * w + x] = val as i32;
        }
    }
    if kind == 6 {
        let i = rng.below((w * h) as u64) as usize;
        v[i] = if rng.next() & 1 == 0 { max as i32 } else { -(max as i32) };
    }
    v
}

fn drop_below(x: i32, p: u8) -> i32 {
    let m = (x.unsigned_abs() >> p) << p;
    if x < 0 { -(m as i32) } else { m as i32 }
}

fn check(v: &[i32], w: usize, h: usize, mb: u8, p: u8, causal: bool, what: &str) {
    let e = encode(v, w, w, h, mb, p);
    let want: Vec<i32> = v.iter().map(|&x| drop_below(x, p)).collect();
    // a stride larger than the width, and a border that must stay as it was
    let stride = w + 3;
    let mut out = vec![0x5555_5555i32; stride * h];
    let c = Coded { data: &e.data, cleanup: e.cleanup, passes: e.passes, mb, zero: e.zero, width: w, height: h, causal };
    let low = decode(&c, &mut out, stride).unwrap_or_else(|err| panic!("{what}: {w}x{h} mb {mb} p {p}: {err}"));
    if e.passes == 0 {
        assert!(want.iter().all(|&x| x == 0), "{what}: nothing coded, but values at or above p");
        assert!(e.data.is_empty());
    } else {
        assert_eq!(e.passes, 1);
        assert_eq!(e.cleanup, e.data.len());
        assert_eq!(e.zero, mb - 1 - p, "{what}");
        assert_eq!(low, p, "{what}");
    }
    for y in 0..h {
        for x in 0..w {
            assert_eq!(out[y * stride + x], want[y * w + x], "{what}: {w}x{h} mb {mb} p {p} at ({x},{y})");
        }
        for x in w..stride {
            assert_eq!(out[y * stride + x], 0x5555_5555, "{what}: written outside the block");
        }
    }
}

/// Every width and height T.800 gives a code-block: powers of two 4..1024 with w·h ≤ 4096, and anything smaller at image edges.
fn sizes() -> Vec<(usize, usize)> {
    let mut s = vec![];
    for xs in 2..=10 {
        for ys in 2..=10 {
            if xs + ys <= 12 {
                s.push((1 << xs, 1 << ys));
            }
        }
    }
    for &(w, h) in &[
        (1, 1),
        (1, 2),
        (2, 1),
        (3, 3),
        (5, 3),
        (3, 5),
        (64, 7),
        (7, 64),
        (1, 64),
        (64, 1),
        (63, 63),
        (33, 17),
        (1023, 4),
        (4, 1023),
        (1, 1024),
        (1024, 1),
        (2, 2),
        (3, 1),
        (1, 3),
        (6, 10),
        (9, 9),
    ] {
        s.push((w, h));
    }
    s
}

#[test]
fn every_size_every_kind() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    for (w, h) in sizes() {
        for kind in 0..7 {
            let mb = [1u8, 2, 5, 9, 12, 13, 17, 30][rng.below(8) as usize];
            let v = fill(&mut rng, kind, w, h, mb);
            check(&v, w, h, mb, 0, false, &format!("kind {kind}"));
        }
    }
}

#[test]
fn every_mb_and_p() {
    let mut rng = Rng(77);
    for mb in 1..=30u8 {
        for p in 0..=mb {
            for &(w, h) in &[(64, 64), (13, 7), (4, 4), (32, 128)] {
                let kind = rng.below(7) as u32;
                let v = fill(&mut rng, kind, w, h, mb);
                check(&v, w, h, mb, p, p & 1 == 0, &format!("kind {kind}"));
            }
        }
    }
}

#[test]
fn many_random_blocks() {
    let mut rng = Rng(0xDEAD_BEEF);
    let sz = sizes();
    for _ in 0..3000 {
        let (w, h) = sz[rng.below(sz.len() as u64) as usize];
        let mb = 1 + rng.below(30) as u8;
        let p = if rng.below(3) == 0 { rng.below(mb as u64 + 1) as u8 } else { 0 };
        let kind = rng.below(7) as u32;
        let v = fill(&mut rng, kind, w, h, mb);
        check(&v, w, h, mb, p, rng.next() & 1 == 0, &format!("kind {kind}"));
    }
}

#[test]
fn placeholders_move_the_bit_planes() {
    let mut rng = Rng(5);
    for ph in 0..12u8 {
        let (w, h, mb) = (32, 32, 12);
        let v = fill(&mut rng, 2, w, h, mb);
        let e = encode_with(&v, w, w, h, mb, 0, Options { placeholders: ph, ..Default::default() });
        let n = ph.min(mb - 1);
        assert_eq!(e.passes, 1 + 3 * n);
        assert_eq!(e.zero, mb - 1 - n);
        let mut out = vec![0; w * h];
        let c = Coded { data: &e.data, cleanup: e.cleanup, passes: e.passes, mb, zero: e.zero, width: w, height: h, causal: false };
        assert_eq!(decode(&c, &mut out, w), Ok(0));
        assert_eq!(out, v);
    }
}

/// Refinement passes give what T.814 7.4 and 7.5 say (as `mini::expect_refined` reads them), both context modes, every size; the
/// passes say 3, or 2 to leave out the MagRef pass.
#[test]
fn refinement_passes() {
    let mut rng = Rng(99);
    let cut = |x: i32, p: u8| ((x.unsigned_abs() >> p << p) as i32) * x.signum();
    let mut reached = 0;
    for (w, h) in sizes() {
        for kind in [0u32, 1, 2, 3, 5] {
            let mb = [3u8, 9, 12, 17, 30][rng.below(5) as usize];
            let p = rng.below(mb as u64 - 1) as u8;
            let causal = rng.next() & 1 == 0;
            let v = fill(&mut rng, kind, w, h, mb);
            let e = encode_with(&v, w, w, h, mb, p, Options { refine: true, causal, placeholders: rng.below(2) as u8 });
            if e.passes == 0 {
                continue;
            }
            for passes in [e.passes, e.passes - 1] {
                let mut out = vec![0; w * h];
                let c = Coded { data: &e.data, cleanup: e.cleanup, passes, mb, zero: e.zero, width: w, height: h, causal };
                let low = decode(&c, &mut out, w).unwrap();
                if e.passes % 3 == 1 {
                    // nothing above p: a cleanup pass of bit-plane p alone
                    if passes == e.passes {
                        assert_eq!(low, p);
                        assert!(v.iter().zip(&out).all(|(&x, &q)| q == cut(x, p)));
                    }
                    continue;
                }
                assert_eq!(low, p, "{w}x{h} kind {kind}");
                let want = mini::expect_refined(&v, w, h, p, causal, passes % 3 == 0);
                assert_eq!(out, want, "{w}x{h} kind {kind} mb {mb} p {p} causal {causal} passes {passes}");
                reached += v.iter().zip(&out).filter(|&(&x, &q)| x.unsigned_abs() >> (p + 1) == 0 && q != 0).count();
            }
        }
    }
    assert!(reached > 1000, "the SigProp pass had little to do: {reached}");
}
