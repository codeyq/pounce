// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! What recordings of broadcasters have and no encoder here writes .
mod common;
use common::*;
use pn_dnx::*;

/// The last bit of a macroblock's header is 0 (SMPTE ST 2019-1:2016, figure 30). DNxHD of playout servers and older Avids has it set in every macroblock: the picture is
/// whole. Where only some have it something is wrong.
#[test]
fn a_bit_that_is_set_everywhere_is_no_damage() {
    if !have_ffmpeg() {
        return;
    }
    let s = Spec { name: "real_flat", source: "color|lutyuv=y=128", size: (1920, 1080), pix_fmt: "yuv422p", args: "-b:v 120M -r 25", cid: 1237 };
    let f = encode(&s, 1).remove(0);
    let whole = decode_planar(&f, 2).unwrap();
    assert!(whole.1.rows.is_empty());
    let row = |k: usize| 0x280 + u32::from_be_bytes(f[0x170 + 4 * k..][..4].try_into().unwrap()) as usize;
    let bit = |d: &[u8], at: usize| d[at / 8] >> (7 - at % 8) & 1;
    // every macroblock of a flat row has the same bits
    let long = |r: usize| (20..400).find(|n| (0..119 * n).all(|i| bit(&f[row(r)..], i) == bit(&f[row(r)..], i + n)));
    let rows: Vec<(usize, usize)> = (0..67).filter_map(|r| Some((r, long(r)?))).collect();
    assert_eq!(rows.len(), 67);
    let set = |every: usize| {
        let mut d = f.clone();
        for (r, long) in &rows {
            (0..120).filter(|m| m % every == 0).for_each(|m| d[row(*r) + (m * long + 11) / 8] |= 0x80 >> ((m * long + 11) % 8));
        }
        decode_planar(&d, 2).unwrap()
    };
    let all = set(1);
    assert!(all.1.rows.is_empty() && all.0 == whole.0, "{:?}", all.1.rows.len());
    assert_eq!(set(2).1.rows.len(), 67);
}
