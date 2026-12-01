//! AVC-Intra (SMPTE RP 2027) is also recorded without its parameter sets: what they say is laid down for each class and size.
use crate::codec;
use crate::VideoDesc;

struct Class { w: u32, h: u32, fields: bool, sps: &'static str, pps: &'static str }
const CAVLC: &str = "68ce3348d0";
const CAVLC_720: &str = "68ce311211";
const CABAC: &str = "68ee311211";
const fn c(w: u32, h: u32, fields: bool, sps: &'static str, pps: &'static str) -> Class { Class { w, h, fields, sps, pps } }
const C100P: &str = "677a1029b6d420223319c6632321011198ce331918210256b93d7d7e4fe33f11f19e08b88c5443c0780227e27016a02020280000030008000003019420";
const C100I: &str = "677a1029b6d420223319c6632321011198ce33191821033a46656a6524ade91232141a2634ada441822301502b1a24694830402e111208c68c0441284c34f01e0113f2e02d404040500000030010000003032840";
/// Class 50 and 100; class 200 has the matrices of 100 and only another level.
const CLASSES: [Class; 6] = [
    c(1440, 1080, false, "676e1028a6d42032330c7118886210191986388c44302102564e6f37cdf9bf816bf37cde6e6cd33c05a0227e5c39a808080a0000030002000003006508", CABAC),
    c(1440, 1080, true, "676e1028a6d42032330c7118886210191986388c44302102564e6e61873e734d980c03069c0b73e6c0b518630d39e05b02d4c6191a798c323424f0168113f7873501010140000003004000000ca1", CABAC),
    c(960, 720, false, "676e101fa6d42032330c7118886210191986388c44302102564e6f37cdf9bf816bf37cde6e6cd33c0f016ec39a808080a000000300200000065080", CABAC),
    c(1920, 1080, false, C100P, CAVLC),
    c(1920, 1080, true, C100I, CAVLC),
    c(1280, 720, false, "677a101fb6d4202a331dc762a1084054663b8ec542021025642c89e885e4214b90830695d106469720c8d7430811c21e4c910f014016ec05a808080a0000030002000003006508", CAVLC_720),
];
fn bytes(hex: &str) -> Vec<u8> { hex.as_bytes().as_chunks::<2>().0.iter().map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap_or("0"), 16).unwrap_or(0)).collect() }
/// The configuration of pictures that have slices and no sets: only where the container says a size that a class has, and every picture stands alone.
pub fn config(v: &VideoDesc, nals: &[&[u8]], size: u32) -> Vec<u8> {
    let kinds = || nals.iter().filter_map(|n| n.first()).map(|b| b & 31);
    // (an intra picture of these classes has some hundred thousand bytes)
    if !kinds().any(|k| matches!(k, 1 | 5)) || kinds().any(|k| matches!(k, 7 | 8)) || size < 50_000 {
        return vec![];
    }
    let Some(c) = CLASSES.iter().find(|c| (c.w, c.h) == (v.coded_w, if v.coded_h == 1088 { 1080 } else { v.coded_h }) && c.fields == (v.interlaced && c.h == 1080)) else { return vec![] };
    let (mut sps, pps) = (bytes(c.sps), bytes(c.pps));
    // class 200 has twice the bytes of 100 (417,083 for a picture at 29.97) and a higher level
    if c.w >= 1280 && size as f64 / (c.w * c.h) as f64 > 0.4 && c.h == 1080 {
        sps[3] = 50;
    }
    codec::make_avcc(&[&sps], &[&pps])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sets_are_of_their_size() {
        for c in &CLASSES {
            let s = codec::avc_sps(&bytes(c.sps)).unwrap();
            assert_eq!((s.w, s.h, s.frame_mbs_only, s.bits, s.chroma_idc), (c.w, c.h, !c.fields, 10, if c.w == 1440 || c.w == 960 { 1 } else { 2 }));
        }
        let v = VideoDesc { coded_w: 1920, coded_h: 1080, ..Default::default() };
        let slice: &[u8] = &[0x65, 0x88, 0x80];
        assert!(config(&v, &[&[9, 16], slice], 560_000).len() > 60);
        // class 200 has another level, and is known by its size
        let level = |size: u32| config(&v, &[slice], size)[3];
        assert_eq!((level(400_000), level(560_000), level(1_100_000)), (41, 41, 50));
        // pictures that bring their sets, small ones, other sizes: nothing is assumed
        assert!(config(&v, &[&[0x67, 1], slice], 560_000).is_empty() && config(&v, &[slice], 9_000).is_empty());
        assert!(config(&VideoDesc { coded_w: 1440, coded_h: 720, ..Default::default() }, &[slice], 560_000).is_empty());
    }
}
