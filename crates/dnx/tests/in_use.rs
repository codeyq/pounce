// SPDX-License-Identifier: LGPL-2.1-or-later. Written for Pounce; see NOTICE.md.
//! Files of a codec in use are read as they were coded: DNxHR of Avid's codec, as the samples of FFmpeg's test suite have it
//! (https://fate-suite.ffmpeg.org/dnxhd/: dnxhr_cid1271_12bit.mov, colour bars of 12 bits written through Core Media; dnxhr444_cid1270.mov). They are
//! not in the repository: the tests read them from `target/scratch/samples/dnxhd`, and say so when they are not there.
mod common;
use common::*;
use pn_dnx::*;
use std::path::Path;

fn sample(name: &str) -> Option<Vec<u8>> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/samples/dnxhd").join(name);
    let d = std::fs::read(&p).ok();
    if d.is_none() {
        pn_base::skips::missing(&format!("{name} (fate-suite.ffmpeg.org/dnxhd)"));
    }
    d
}
/// The frames in a file: where a header of header version 1 to 3 with a compression id of Annex C starts.
fn frames(d: &[u8]) -> Vec<Vec<u8>> {
    let mut at = vec![];
    let mut i = 0;
    while i + 0x30 < d.len() {
        let size = u32::from_be_bytes(d[i..i + 4].try_into().unwrap());
        let cid = u32::from_be_bytes(d[i + 0x28..i + 0x2c].try_into().unwrap());
        if matches!(d[i + 4], 1..=3)
            && (0x280..0x3000).contains(&size)
            && size & 3 == 0
            && (1235..=1274).contains(&cid)
            && info(&d[i..]).is_ok()
        {
            at.push(i);
            i += 0x280;
        } else {
            i += 1;
        }
    }
    at.iter().enumerate().map(|(k, a)| d[*a..*at.get(k + 1).unwrap_or(&d.len())].to_vec()).collect()
}
/// Samples 3 to 8 from an edge of a line of flat bars, off the level of their bar: (root mean square, most).
fn ripple(x: &[i32]) -> (f64, i32) {
    let big = 64;
    let mut edges: Vec<usize> = vec![];
    for i in 1..x.len() {
        if (x[i] - x[i - 1]).abs() > big && edges.last().is_none_or(|e| i - e > 3) {
            edges.push(i);
        }
    }
    let bounds: Vec<usize> = std::iter::once(0).chain(edges).chain(std::iter::once(x.len())).collect();
    let (mut sum, mut n, mut most) = (0f64, 0usize, 0);
    for k in 0..bounds.len() - 1 {
        let (s, e) = (bounds[k], bounds[k + 1]);
        if e - s < 24 {
            continue;
        }
        let level = x[(s + e) / 2];
        for i in s..e {
            let near = (k > 0 && i - s < 9) || (k + 2 < bounds.len() && e - 1 - i < 9);
            if (i - s).min(e - 1 - i) >= 3 && near {
                let d = x[i] - level;
                sum += (d * d) as f64;
                n += 1;
                most = most.max(d.abs());
            }
        }
    }
    ((sum / n.max(1) as f64).sqrt(), most)
}
/// DNxHR HQX (1271) is weighted by the matrix with which Avid's codec coded it: beside every edge of the bars the samples are flat to their bar
/// (with Table D.1, which ST 2019-1 Table C.2 names for 1271, they ring by up to 34 codes of 4096). And ffmpeg reads it as this crate does.
#[test]
fn hqx_of_avids_codec_comes_back_flat_beside_its_edges() {
    let Some(d) = sample("dnxhr_cid1271_12bit.mov") else { return };
    let f = frames(&d);
    assert_eq!(f.len(), 1);
    let i = info(&f[0]).unwrap();
    assert_eq!((i.cid, i.bits, i.width, i.height, i.chroma), (1271, 12, 1920, 1080, Chroma::C422));
    let (planar, r) = decode_planar(&f[0], 4).unwrap();
    assert!(r.rows.is_empty() && !r.color_switch);
    let s: Vec<i32> = planar.as_chunks::<2>().0.iter().map(|x| u16::from_le_bytes(*x) as i32).collect();
    let (w, cw, h) = (1920, 960, 1080);
    for y in [100, 200, 300, 400, 500, 680, 700] {
        for (plane, line) in [("luma", &s[y * w..][..w]), ("Cb", &s[w * h + y * cw..][..cw]), ("Cr", &s[w * h + cw * h + y * cw..][..cw])] {
            let (rms, most) = ripple(line);
            assert!(rms <= 1.0 && most <= 3, "line {y}, {plane}: {rms:.2} codes off the bars in the mean, {most} at most");
        }
    }
    let want = reference("avid_1271", &f, &["-timelimit", "60"]).unwrap();
    assert_eq!(first_difference(&i, &planar, &want), None);
}
/// DNxHR 444 (1270) of Avid's codec says CLF 1 with every macroblock of ACF 1: a picture of Y'CbCr, as ffmpeg reads it too.
#[test]
fn dnxhr_444_of_avids_codec_is_ycbcr() {
    let Some(d) = sample("dnxhr444_cid1270.mov") else { return };
    let f = frames(&d);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0][0x2c], 0xc1, "the coding control B of the sample");
    let i = info(&f[0]).unwrap();
    assert_eq!((i.cid, i.bits, i.chroma, i.matrix), (1270, 10, Chroma::C444, 1));
    let (planar, r) = decode_planar(&f[0], 4).unwrap();
    assert!(r.rows.is_empty() && !r.color_switch, "{r:?}");
    let want = reference("avid_1270", &f, &["-timelimit", "60"]).unwrap();
    assert_eq!(first_difference(&i, &planar, &want), None);
}
