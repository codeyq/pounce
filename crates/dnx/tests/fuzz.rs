// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! Hostile and damaged frames: no panic, no hang, and what is not damaged stays exact. `FUZZ_N` overrides the number of mutations.
mod common;
use common::*;
use pn_dnx::*;
use std::time::Instant;

/// A frame with a correct header and row table whose rows are random bits; needs no encoder.
fn synthetic(rng: &mut Rng, cid: u32, width: u16, height: u16, flags: u8, bits: u8) -> Vec<u8> {
    let fields = flags & 2 != 0;
    let rows = (height as usize).div_ceil(16);
    let start = if rows > 68 { 0x170 + rows * 4 } else { 0x280 };
    let row = 200 + rng.below(600) * 4;
    let mut f = vec![0u8; start + rows * row];
    f[..4].copy_from_slice(&(start as u32).to_be_bytes());
    f[4] = if cid >= 1270 { 3 } else { 1 };
    f[5] = flags;
    f[0x18..0x1a].copy_from_slice(&height.to_be_bytes());
    f[0x1a..0x1c].copy_from_slice(&width.to_be_bytes());
    f[0x21] = match bits {
        8 => 0x38,
        10 => 0x58,
        _ => 0x78,
    };
    f[0x28..0x2c].copy_from_slice(&cid.to_be_bytes());
    f[0x2c] = if matches!(cid, 1256 | 1270) { 0xc0 | (rng.next() & 1) as u8 } else { 0x80 };
    f[0x16c..0x16e].copy_from_slice(&(rows as u16).to_be_bytes());
    for r in 0..rows {
        f[0x170 + r * 4..][..4].copy_from_slice(&((r * row) as u32).to_be_bytes());
    }
    // low bytes make short codes likely, so that rows get far
    let mask = [0xff, 0x7f, 0x3f, 0x11][rng.below(4)];
    f[start..].iter_mut().for_each(|b| *b = rng.next() as u8 & mask);
    if fields {
        let unit = [(1241, 458752), (1242, 303104), (1260, 417792)].iter().find(|u| u.0 == cid).expect("interlaced id").1;
        f.resize(unit, 0);
        let mut g = f.clone();
        g[5] ^= 1;
        f.extend(g);
    }
    f
}
/// Decodes if the header lets it; returns the report. Panics on violations.
fn attempt(f: &[u8], threads: usize, what: &str) -> Option<(Vec<u8>, Report)> {
    let t = Instant::now();
    let i = info(f).ok()?;
    if (i.width as u64) * (i.height as u64) > 2 << 20 {
        // big pictures only cost memory here; the planes are checked before anything is written
        let mut p = Planes { luma: &mut [0; 100], luma_stride: 1 << 20, chroma: &mut [0; 100], chroma_stride: 1 << 20 };
        assert!(decode(f, &mut p, 1).is_err(), "{what}");
        return None;
    }
    let mut p = Picture::new(i);
    let r = decode(f, &mut p.planes(), threads);
    assert!(t.elapsed().as_secs_f64() < 2.0, "{what}: {:?}", t.elapsed());
    let r = r.ok()?;
    for b in &r.rows {
        assert!((b.row as u32) < i.height.div_ceil(16) && b.unit < 2, "{what}: {b:?}");
    }
    assert!(r.rows.is_sorted(), "{what}");
    Some((p.planar(), r))
}
fn bases(rng: &mut Rng) -> Vec<Vec<u8>> {
    let mut v = vec![
        synthetic(rng, 1272, 64, 80, 1, 8),
        synthetic(rng, 1271, 70, 50, 1, 10),
        synthetic(rng, 1271, 64, 33, 1, 12),
        synthetic(rng, 1270, 47, 64, 1, 10),
        synthetic(rng, 1270, 64, 64, 1, 12),
        synthetic(rng, 1274, 16, 1200, 1, 8),
    ];
    if have_ffmpeg() {
        for (pix_fmt, args) in [
            ("yuv422p", "dnxhr_hq"),
            ("yuv422p", "dnxhr_lb"),
            ("yuv422p10le", "dnxhr_hqx"),
            ("yuv444p10le", "dnxhr_444"),
            ("gbrp10le", "dnxhr_444"),
        ] {
            let a = format!("-profile:v {args}");
            let s = Spec { name: "fuzz", source: "testsrc2|noise=alls=30:allf=t", size: (256, 136), pix_fmt, args: a.leak(), cid: 0 };
            v.extend(encode(&s, 1));
        }
    }
    v
}
fn count(n: usize) -> usize {
    std::env::var("FUZZ_N").ok().and_then(|s| s.parse().ok()).unwrap_or(n)
}

#[test]
fn mutations() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let bases = bases(&mut rng);
    let (mut decoded, mut damaged) = (0, 0);
    let n = count(6000);
    for k in 0..n {
        let mut f = bases[rng.below(bases.len())].clone();
        match rng.below(5) {
            // header and row table
            0 => (0..1 + rng.below(3)).for_each(|_| {
                let at = rng.below(0x300.min(f.len()));
                f[at] = rng.next() as u8;
            }),
            // the fields that matter
            1 => {
                let at = [4, 5, 6, 7, 0x18, 0x19, 0x1a, 0x1b, 0x21, 0x22, 0x28, 0x2a, 0x2b, 0x2c, 0x16c, 0x16d, 0x170, 0x172, 0x175]
                    [rng.below(19)];
                f[at] = rng.next() as u8;
            }
            2 => (0..1 + rng.below(20)).for_each(|_| {
                let at = rng.below(f.len());
                f[at] ^= 1 << rng.below(8);
            }),
            3 => f.truncate(rng.below(f.len() + 1)),
            _ => {
                let at = 0x280 + rng.below(f.len() - 0x280);
                let end = (at + rng.below(400)).min(f.len());
                f[at..end].iter_mut().for_each(|b| *b = rng.next() as u8);
            }
        }
        if let Some((_, r)) = attempt(&f, 1 + (k % 50 == 0) as usize * 3, &format!("case {k}")) {
            decoded += 1;
            damaged += usize::from(!r.rows.is_empty());
        }
    }
    println!("{n} cases, {decoded} decoded, {damaged} of them with damage");
    assert!(decoded > n / 2 && damaged > n / 4);
}
#[test]
fn random_bytes() {
    let mut rng = Rng(77);
    for k in 0..count(6000) / 2 {
        let mut f: Vec<u8> = (0..rng.below(3000)).map(|_| rng.next() as u8).collect();
        if k % 2 == 0 && f.len() > 0x180 {
            f[..6].copy_from_slice(&[0, 0, 2, 0x80, 3, 1]);
            f[0x28..0x2c].copy_from_slice(&(1270 + (k as u32 / 2) % 5).to_be_bytes());
            f[0x18] &= 1;
            f[0x1a] &= 1;
            f[0x16c] = 0;
            f[0x16d] &= 7;
        }
        attempt(&f, 1, &format!("case {k}"));
    }
    // interlaced units with random rows, and with the second unit cut off at every stage
    let f = synthetic(&mut rng, 1242, 1920, 540, 2, 8);
    let full = attempt_full(&f);
    assert!(!full.rows.is_empty());
    for cut in [0x100, 0x280, 303104, 303104 + 10, 303104 + 0x170, 303104 + 0x280, 303104 + 5000] {
        if let Ok(i) = info(&f[..cut]) {
            let mut p = Picture::new(i);
            let r = decode(&f[..cut], &mut p.planes(), 4);
            assert_eq!(r.is_ok(), cut >= 0x280, "{cut}");
            if let Ok(r) = r {
                assert!(r.rows.iter().filter(|b| b.unit == 1 && b.concealed).count() >= 34 - 4, "{cut}: {r:?}");
            }
        }
    }
}
fn attempt_full(f: &[u8]) -> Report {
    let mut p = Picture::new(info(f).expect("header"));
    decode(f, &mut p.planes(), 4).expect("decodes")
}
/// Lines of a planar picture that belong to a row of macroblocks, compared.
fn rows_equal(i: &Info, a: &[u8], b: &[u8], row: usize) -> bool {
    let bytes = if i.bits == 8 { 1 } else { 2 };
    let (w, h) = (i.width as usize, i.height as usize);
    let cw = if i.chroma == Chroma::C422 { w.div_ceil(2) } else { w };
    let mut at = 0;
    [w, cw, cw].iter().all(|pw| {
        let line = pw * bytes;
        let r = at + row * 16 * line..at + ((row + 1) * 16).min(h) * line;
        at += h * line;
        a[r.clone()] == b[r]
    })
}
#[test]
fn damage_stays_in_its_row() {
    if !have_ffmpeg() {
        return;
    }
    let mut rng = Rng(4242);
    let (mut reported, mut n) = (0, 0);
    for (pix_fmt, args) in
        [("yuv422p", "-profile:v dnxhr_hq"), ("yuv422p10le", "-profile:v dnxhr_hqx"), ("gbrp10le", "-profile:v dnxhr_444")]
    {
        let s = Spec { name: "damage", source: "testsrc2|noise=alls=30:allf=t", size: (322, 168), pix_fmt, args, cid: 0 };
        let f = encode(&s, 1).remove(0);
        let i = info(&f).expect("header");
        let (good, r) = decode_planar(&f, 1).expect("decodes");
        assert_eq!(r, Report::default());
        let rows = i.height.div_ceil(16) as usize;
        let start = |row: usize| 0x280 + u32::from_be_bytes(f[0x170 + row * 4..][..4].try_into().expect("4 bytes")) as usize;
        for _ in 0..count(6000) / 20 {
            let row = rng.below(rows - 1);
            let mut g = f.clone();
            let end = start(row + 1);
            for _ in 0..1 + rng.below(4) {
                g[start(row) + rng.below(end - start(row))] ^= 1 << rng.below(8);
            }
            let (d, r) = decode_planar(&g, 1 + rng.below(4)).expect("decodes");
            assert!(r.rows.iter().all(|b| b.row as usize == row), "{r:?}, damaged {row}");
            for k in (0..rows).filter(|&k| k != row) {
                assert!(rows_equal(&i, &good, &d, k), "row {k} changed, damaged {row}");
            }
            n += 1;
            reported += usize::from(!r.rows.is_empty());
        }
        // cut short
        for _ in 0..count(6000) / 100 {
            let cut = 0x280 + rng.below(f.len() - 0x280);
            let (d, r) = decode_planar(&f[..cut], 2).expect("decodes");
            for k in 0..rows {
                let bad = r.rows.iter().any(|b| b.row as usize == k);
                if cut <= start(k) {
                    assert!(bad, "row {k} starts at {}, cut at {cut}", start(k));
                } else if !bad {
                    assert!(rows_equal(&i, &good, &d, k), "row {k} changed, cut at {cut}");
                }
                if k + 1 < rows && cut >= start(k + 1) {
                    assert!(!bad, "row {k} is complete, cut at {cut}");
                }
            }
        }
    }
    println!("{reported} of {n} damaged rows noticed");
    // a changed sign or DC bit leaves everything else in step; nothing in the format tells
    assert!(reported * 2 > n);
}
/// Lost rows repeat their neighbours; a frame without a single good row is grey.
#[test]
fn concealment() {
    if !have_ffmpeg() {
        return;
    }
    let s = Spec {
        name: "conceal",
        source: "testsrc2|noise=alls=30:allf=t",
        size: (256, 120),
        pix_fmt: "yuv422p",
        args: "-profile:v dnxhr_hq",
        cid: 0,
    };
    let f = encode(&s, 1).remove(0);
    let mut lost = f.clone();
    // row 2 points behind the data
    lost[0x170 + 8..0x170 + 12].copy_from_slice(&u32::MAX.to_be_bytes());
    let (good, _) = decode_planar(&f, 1).expect("decodes");
    let (d, r) = decode_planar(&lost, 3).expect("decodes");
    assert!(r.rows.contains(&BadRow { row: 2, unit: 0, concealed: true }), "{r:?}");
    for y in 32..48 {
        assert_eq!(d[y * 256..][..256], good[31 * 256..][..256], "line {y}");
    }
    assert_eq!(d[48 * 256..120 * 256], good[48 * 256..120 * 256]);
    let (d, r) = decode_planar(&f[..0x280], 1).expect("header is complete");
    assert_eq!(r.rows.len(), 8);
    assert!(d.iter().all(|&b| b == 0x80));
    let f = synthetic(&mut Rng(9), 1271, 100, 40, 1, 10);
    let (d, _) = decode_planar(&f[..0x280], 1).expect("header is complete");
    assert!(d.chunks(2).all(|s| u16::from_le_bytes([s[0], s[1]]) == 512));
}
#[test]
fn planes_are_checked() {
    let f = synthetic(&mut Rng(5), 1271, 100, 40, 1, 10);
    let (mut y, mut c) = (vec![0; 200 * 40], vec![0; 200 * 40]);
    let mut run = |yl: usize, ys: usize, cl: usize, cs: usize| {
        decode(&f, &mut Planes { luma: &mut y[..yl], luma_stride: ys, chroma: &mut c[..cl], chroma_stride: cs }, 1)
    };
    assert!(run(8000, 200, 8000, 200).is_ok());
    for bad in [
        run(7999, 200, 8000, 200),
        run(8000, 199, 8000, 200),
        run(8000, 200, 7999, 200),
        run(8000, 200, 8000, 198),
        run(8000, usize::MAX, 8000, 200),
    ] {
        assert!(matches!(bad, Err(Error::Planes(_))), "{bad:?}");
    }
    // one line needs no stride
    let f = synthetic(&mut Rng(5), 1271, 100, 1, 1, 10);
    let mut p = Planes { luma: &mut y[..200], luma_stride: usize::MAX, chroma: &mut c[..200], chroma_stride: usize::MAX };
    assert!(decode(&f, &mut p, 4).is_ok());
    assert_eq!(info(&f[..4]), Err(Error::Truncated { need: 0x170, have: 4 }));
    assert_eq!(info(b"moov of some file"), Err(Error::NotDnx));
}
