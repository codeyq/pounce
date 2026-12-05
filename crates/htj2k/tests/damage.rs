//! Damage: random bytes, and coded blocks with bits flipped, cut short or lengthened, decode to an error or to something, never to a
//! panic, an endless loop or a write outside the block.

mod mini;

use mini::Rng;
use pn_htj2k::{Coded, Error, Options, decode, encode_with};

/// More rounds for a longer search: HTJ2K_FUZZ=<factor>.
fn rounds(n: usize) -> usize {
    n * std::env::var("HTJ2K_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(1)
}

const SIZES: &[(usize, usize)] =
    &[(64, 64), (32, 32), (16, 16), (4, 4), (1, 1), (5, 3), (64, 7), (3, 64), (1024, 4), (4, 1024), (128, 32), (17, 9), (2, 1)];

/// Decodes into a buffer with a border; the border must stay.
fn try_decode(c: &Coded, rng: &mut Rng) -> Result<u8, Error> {
    let stride = c.width + rng.below(3) as usize;
    let len = (c.height - 1) * stride + c.width;
    let mut out = vec![0x3C3C_3C3Ci32; len + 5];
    let r = decode(c, &mut out[..len], stride);
    assert!(out[len..].iter().all(|&v| v == 0x3C3C_3C3C));
    for y in 0..c.height {
        for x in c.width..stride {
            if y * stride + x < len {
                assert_eq!(out[y * stride + x], 0x3C3C_3C3C, "written outside the block");
            }
        }
    }
    if r.is_err() {
        assert!((0..c.height).all(|y| out[y * stride..y * stride + c.width].iter().all(|&v| v == 0)), "an error leaves 0");
    }
    r
}

#[test]
fn random_bytes() {
    let mut rng = Rng(0x5EED ^ rounds(1) as u64);
    let (mut ok, mut err) = (0, 0);
    for _ in 0..rounds(40_000) {
        let n = match rng.below(4) {
            0 => rng.below(8) as usize,
            1 => rng.below(64) as usize,
            _ => rng.below(3000) as usize,
        };
        let mut data: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
        if rng.below(4) == 0 && n >= 2 {
            // a plausible suffix length
            let s = 2 + rng.below(n.min(300) as u64 - 1) as usize;
            data[n - 1] = (s >> 4) as u8;
            data[n - 2] = (data[n - 2] & 0xF0) | (s & 15) as u8;
        }
        let cleanup = if rng.below(3) == 0 { rng.below(n as u64 + 2) as usize } else { n };
        let (w, h) = SIZES[rng.below(SIZES.len() as u64) as usize];
        let mb = rng.below(33) as u8;
        let c = Coded {
            data: &data,
            cleanup,
            passes: if rng.below(4) == 0 { rng.next() as u8 } else { 1 + rng.below(3) as u8 },
            mb,
            zero: if rng.below(4) == 0 { rng.next() as u8 } else { rng.below(mb as u64 + 1) as u8 },
            width: w,
            height: h,
            causal: rng.next() & 1 == 0,
        };
        match try_decode(&c, &mut rng) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    eprintln!("random bytes: {ok} decoded, {err} errors");
    assert!(err > 1000, "damage goes unnoticed");
}

#[test]
fn damaged_blocks() {
    let mut rng = Rng(0xBAD ^ rounds(1) as u64);
    let (mut ok, mut err) = (0, 0);
    for round in 0..rounds(6000) {
        let (w, h) = SIZES[rng.below(SIZES.len() as u64) as usize];
        let mb = 2 + rng.below(29) as u8;
        let v: Vec<i32> =
            (0..w * h).map(|_| (rng.below(1 << mb) as i32 >> rng.below(mb as u64)) * if rng.next() & 1 == 0 { 1 } else { -1 }).collect();
        let causal = rng.next() & 1 == 0;
        let o = Options { refine: round % 2 == 0, causal, placeholders: rng.below(3) as u8 };
        let e = encode_with(&v, w, w, h, mb, rng.below(3) as u8, o);
        if e.passes == 0 {
            continue;
        }
        let mut data = e.data.clone();
        let mut cleanup = e.cleanup;
        match rng.below(6) {
            0 => {
                for _ in 0..1 + rng.below(4) {
                    let i = rng.below(data.len() as u64) as usize;
                    data[i] ^= 1 << rng.below(8);
                }
            }
            1 => {
                let i = rng.below(data.len() as u64) as usize;
                data[i] = 0xFF;
            }
            2 => {
                let cut = rng.below(data.len() as u64) as usize;
                data.truncate(cut);
                cleanup = cleanup.min(cut);
            }
            3 => {
                for _ in 0..1 + rng.below(40) {
                    data.insert(cleanup, rng.next() as u8);
                }
                cleanup += rng.below(41) as usize;
            }
            4 => cleanup = rng.below(data.len() as u64 + 1) as usize,
            _ => {
                let i = rng.below(data.len() as u64) as usize;
                data[i] = rng.next() as u8;
            }
        }
        let cleanup = cleanup.min(data.len() + rng.below(2) as usize);
        let c = Coded { data: &data, cleanup, passes: e.passes, mb, zero: e.zero, width: w, height: h, causal };
        match try_decode(&c, &mut rng) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    eprintln!("damaged blocks: {ok} decoded, {err} errors");
    assert!(err > 500, "damage goes unnoticed");
}

/// What T.800 does not allow is said, not decoded.
#[test]
fn what_is_refused() {
    let d = [0u8; 16];
    let c = |w, h, mb, zero, passes| Coded { data: &d, cleanup: 16, passes, mb, zero, width: w, height: h, causal: false };
    let mut out = vec![0; 1 << 20];
    assert!(matches!(decode(&c(2048, 2, 10, 0, 1), &mut out, 2048), Err(Error::Unsupported(_))));
    assert!(matches!(decode(&c(128, 64, 10, 0, 1), &mut out, 128), Err(Error::Unsupported(_))));
    assert!(matches!(decode(&c(64, 64, 31, 0, 1), &mut out, 64), Err(Error::Unsupported(_))));
    assert!(matches!(decode(&c(64, 64, 10, 0, 1), &mut out[..100], 64), Err(Error::Unsupported(_))));
    assert!(matches!(decode(&c(64, 64, 10, 0, 1), &mut out, usize::MAX), Err(Error::Unsupported(_))));
    assert!(matches!(decode(&c(64, 64, 10, 10, 1), &mut out, 64), Err(Error::Damaged(_))));
    assert!(matches!(decode(&c(64, 64, 10, 8, 7), &mut out, 64), Err(Error::Damaged(_))));
    // nothing included: all 0
    out[..4096].fill(7);
    assert_eq!(decode(&c(64, 64, 10, 3, 0), &mut out, 64), Ok(10));
    assert!(out[..4096].iter().all(|&v| v == 0));
}
