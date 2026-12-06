//! What recordings of broadcast cameras and Avid's files have and no encoder here writes : small MXF files with the same.
#[path = "common/mxf.rs"]
mod mxf;
use mxf::*;
use pn_demux::*;

fn open(name: &str, d: Vec<u8>) -> Container {
    let p = std::env::temp_dir().join(format!("pn-real-{}-{name}.mxf", std::process::id()));
    std::fs::write(&p, d).unwrap();
    let c = pn_demux::open(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
    std::fs::remove_file(p).unwrap();
    c
}
const MPEG: (&str, &str) = ("060e2b34040101020d01030102046001", "060e2b34040101030401020201040300");
const DV: (&str, &str) = ("060e2b34040101010d01030102024001", "060e2b34040101010401020202010200");
const AVC: &str = "060e2b340401010a0d01030102106001";
fn sequence(w: u32, h: u32, aspect: u8) -> Vec<u8> {
    let s = [0, 0, 1, 0xb3, (w >> 4) as u8, (w << 4) as u8 | (h >> 8) as u8, h as u8, aspect << 4 | 3, 0xff, 0xff, 0xe0, 0x18];
    // 4:2:2, interlaced
    [&s[..], &[0, 0, 1, 0xb5, 0x18, 0x52, 0, 1, 0, 0]].concat()
}
/// I, P and B (1, 2, 3) with their places in the group; a group begins.
fn mpeg(kind: u8, at: u16, group: bool, fill: usize) -> Vec<u8> {
    let begins = if group { [sequence(720, 576, 2), vec![0, 0, 1, 0xb8, 0, 8, 0, 0x40]].concat() } else { vec![] };
    [&begins[..], &[0, 0, 1, 0, (at >> 2) as u8, (at << 6) as u8 | kind << 3, 0xff, 0xf8, 0, 0, 1, 1], &vec![0x55; fill]].concat()
}
fn shown(t: &Track) -> Vec<i64> {
    t.samples.iter().map(|s| s.pts / s.dur as i64).collect()
}
/// Avid's files: its own keys lie before the sets (6.3.2: what nobody knows is passed over), the tracks have the definitions that AAF had before it had
/// labels, and the index has an entry for each field.
#[test]
fn op_atom_as_avid_writes_it() {
    let number = 0x15010500;
    let pictures: Vec<Vec<u8>> = [(1, 0, true), (2, 3, false), (3, 1, false), (3, 2, false)].iter().map(|(k, a, g)| mpeg(*k, *a, *g, 400)).collect();
    let data = pictures.concat();
    let mut at = vec![0u64];
    pictures.iter().for_each(|p| at.push(at.last().unwrap() + p.len() as u64));
    let mut e: Vec<(i8, u8, u64)> = (0..4).flat_map(|i| [([0, 1, 1, -2][i] * 2, if i == 0 { 0xc0 } else { 0x20 }, at[i]); 2]).collect();
    e.push((0, 0, at[4]));
    let dark = [klv("8053080036210804b3b398a51c9011d4", &[7; 300]), klv("060e2b34025301010d01010102010000", &[9; 60])].concat();
    let t = T { what: "807d006008143e6f6f3c8ce16cef11d2", ..picture(number, MPEG.0, MPEG.1, (720, 576), vec![]) };
    let c = open("avid", file(&[t], 4, &dark, &element(number, &data), &[index(0, 4, &e)]));
    let v = c.nth(Kind::Video, 0).expect("the picture track");
    assert_eq!((v.codec.as_str(), shown(v)), ("mpeg2", vec![0, 3, 1, 2]));
    assert_eq!(v.samples.iter().map(|s| s.size as usize).collect::<Vec<_>>(), pictures.iter().map(Vec::len).collect::<Vec<_>>());
}
/// Without an index MPEG-2 is in the order of decoding: every picture says where in its group it is shown. Empty elements behind the last picture are none;
/// sound that has the number of the picture has the elements of sound.
#[test]
fn mpeg2_without_an_index() {
    let (p, s) = (0x15010500, 0x16010100);
    let order = [(1, 0, true), (2, 3, false), (3, 1, false), (3, 2, false), (1, 2, true), (3, 0, false), (3, 1, false), (2, 3, false)];
    let mut d: Vec<u8> = order.iter().enumerate().flat_map(|(i, (k, a, g))| [element(p, &mpeg(*k, *a, *g, 300 + i)), element(s, &[0; 3840])].concat()).collect();
    d.extend([element(p, &[]), element(s, &[0; 3840])].concat());
    let wave: Tags = vec![(0x3004, hex("060e2b34040101020d01030102060100")), (0x3d03, ratio(48000, 1)), (0x3d07, vec![0, 0, 0, 1]), (0x3d01, vec![0, 0, 0, 16]), (0x3d0a, vec![0, 2])];
    let sound = T { what: SOUND, number: p, kind: 0x48, descriptor: wave };
    let c = open("order", file(&[picture(p, MPEG.0, MPEG.1, (720, 576), vec![]), sound], 9, &[], &d, &[]));
    let v = c.nth(Kind::Video, 0).unwrap();
    assert_eq!(shown(v), [0, 3, 1, 2, 6, 4, 5, 7]);
    assert_eq!(v.samples.iter().map(|s| s.sync).collect::<Vec<_>>(), [true, false, false, false, true, false, false, false]);
    let a = c.nth(Kind::Audio, 0).unwrap();
    assert!(a.samples.len() == 9 && a.samples.iter().all(|s| s.size == 3840), "{:?}", a.samples);
}
/// A first picture that is larger than two later ones together does not make one element of the file (AVC-LongG: a key picture has twenty times the bytes of others).
#[test]
fn a_large_first_picture_is_one() {
    let n = 0x15010500;
    let sizes = [60_000usize, 400, 400, 400, 400, 400];
    let d: Vec<Vec<u8>> = sizes.iter().enumerate().map(|(i, s)| element(n, &mpeg(if i == 0 { 1 } else { 2 }, i as u16, i == 0, *s))).collect();
    let mut at = 0;
    let e: Vec<(i8, u8, u64)> = d.iter().enumerate().map(|(i, x)| { at += x.len() as u64; (0, if i == 0 { 0xc0 } else { 0x20 }, at - x.len() as u64) }).collect();
    let c = open("large", file(&[picture(n, MPEG.0, MPEG.1, (720, 576), vec![])], 6, &[], &d.concat(), &[index(0, 3, &e[..3]), index(3, 3, &e[3..])]));
    let v = c.nth(Kind::Video, 0).unwrap();
    assert_eq!(v.samples.len(), 6);
    assert!(v.samples.iter().zip(sizes).all(|(s, n)| (n..n + 64).contains(&(s.size as usize))), "{:?}", v.samples);
}
/// FieldDominance says which field is first, not which lines: the first field of DV has the lower ones (line map 23, 335).
#[test]
fn the_first_field_of_dv_has_the_lower_lines() {
    let mut d = vec![0xffu8; 144_000];
    for (b, section) in [(0, 0x1f), (1, 0x3f), (2, 0x3f), (3, 0x5f), (4, 0x5f), (5, 0x5f)] {
        d[b * 80] = section;
    }
    (d[3], d[4]) = (0xbf, 0xf8);
    for (dominance, top) in [(Some(1u8), false), (Some(2), true), (None, false)] {
        let mut more = vec![(0x320c, vec![1]), (0x320d, hex("0000000200000004000000170000014f"))];
        more.extend(dominance.map(|v| (0x3212, vec![v])));
        let n = 0x18010100;
        let c = open("dv", file(&[picture(n, DV.0, DV.1, (720, 288), more)], 2, &[], &element(n, &d).repeat(2), &[]));
        let v = c.nth(Kind::Video, 0).unwrap().video.clone().unwrap();
        assert_eq!((v.interlaced, v.top_field_first), (true, top), "{dominance:?}");
    }
}
/// AspectRatio is of what is shown (G.2.4): IMX has 608 lines, of which 576 are; and it is right where Panasonic's AVC says 3:4 of its samples. Where it comes to square
/// samples and the pictures say others, those are right.
#[test]
fn the_shape_is_that_of_what_is_shown() {
    let n = 0x15010500;
    let shape = |lines: u32, shown: u32, ratio_: (u32, u32), head: Vec<u8>| {
        let more = vec![(0x320c, vec![1]), (0x3209, 720u32.to_be_bytes().to_vec()), (0x3208, (shown / 2).to_be_bytes().to_vec()), (0x320b, ((lines - shown) / 2).to_be_bytes().to_vec()), (0x320e, ratio(ratio_.0, ratio_.1))];
        let p = [&head[..], &mpeg(1, 0, false, 200)].concat();
        let c = open("shape", file(&[picture(n, MPEG.0, MPEG.1, (720, lines / 2), more)], 1, &[], &element(n, &p), &[]));
        let v = c.nth(Kind::Video, 0).unwrap().video.clone().unwrap();
        (v.par, v.clap.map(|c| c[3]))
    };
    assert_eq!(shape(608, 576, (4, 3), sequence(720, 608, 2)), ((16, 15), Some(576.0)));
    assert_eq!(shape(576, 576, (16, 9), sequence(720, 576, 2)), ((64, 45), None));
    assert_eq!(shape(576, 576, (5, 4), sequence(720, 576, 2)), ((16, 15), None));
}
/// AVC-Intra of class 50 without its parameter sets in a file that says 1920: the label says the class (Labels: 04.01.02.02.01.32.21).
#[test]
fn the_class_is_that_of_the_label() {
    let n = 0x15010500;
    for (label, w, chroma) in [("2101", 1440, 420), ("3102", 1920, 422)] {
        let d = [&[0, 0, 1, 9, 0x10, 0, 0, 1, 0x65, 0x88, 0x80][..], &vec![0x55; if w == 1440 { 232_000 } else { 472_000 }]].concat();
        let more = vec![(0x320c, vec![1]), (0x320e, ratio(16, 9)), (0x3301, vec![0, 0, 0, 10]), (0x3302, vec![0, 0, 0, 2]), (0x3308, vec![0, 0, 0, if chroma == 420 { 2 } else { 1 }])];
        let c = open("class", file(&[picture(n, AVC, &format!("060e2b340401010a040102020132{label}"), (1920, 540), more)], 1, &[], &element(n, &d), &[]));
        let t = c.nth(Kind::Video, 0).unwrap();
        let v = t.video.clone().unwrap();
        assert_eq!((v.coded_w, v.coded_h, v.chroma, v.bit_depth, v.par), (w, 1080, chroma, 10, if w == 1440 { (4, 3) } else { (1, 1) }), "{label}");
    }
}
/// AVC-Intra in MXF whose parameters say full range. Measured (FFmpeg's decode of the first 30 pictures, codes of 10 bits; : the 13 recordings
/// in MXF of Panasonic's P2 cameras, Sony, Avid, Matrox, Omneon, Premiere and Building4Media all flag full range. Their codes, the lowest thousandth and the
/// highest hundredth: Avid 46 and 940, with 10 % of all at 64 and 5 % at 940; Matrox 189 and 942, 3.7 % at 940; Building4Media 64 and 940; Premiere 65 and
/// 945, 90 % at 940; Omneon 69 and 917 to 931; Panasonic's 57 to 125 and 609 to 1015. Matrox, Building4Media and Sony's FS7 say 64 and 940 in their descriptors; Panasonic, Avid and
/// Premiere say no levels. A file of full range that FFmpeg writes says 0 and 1023 (x264, class 100, its codes down to nought). So: the levels that the
/// descriptor says are the range; where it says none, video range.
#[test]
fn avc_intra_has_the_range_of_video() {
    // High 4:2:2 Intra, 1920 by 1088 in frames, with a VUI that says full range and BT.709
    let mut bits: Vec<u8> = vec![];
    let mut u = |v: u32, n: u32| (0..n).rev().for_each(|i| bits.push((v >> i & 1) as u8));
    let ue = |u: &mut dyn FnMut(u32, u32), v: u32| { let n = (v + 1).ilog2(); u(0, n); u(v + 1, n + 1) };
    (u(122, 8), u(0x10, 8), u(41, 8));
    for v in [0, 2, 2, 2] { ue(&mut u, v) }
    (u(0, 2), ue(&mut u, 0), ue(&mut u, 2), ue(&mut u, 0), u(0, 1));
    (ue(&mut u, 119), ue(&mut u, 67), u(0b110, 3));
    (u(0b1_0_0_1, 4), u(5, 3), u(1, 1), u(1, 1), u(0x010101, 24), u(0, 6), u(1, 1));
    let sps: Vec<u8> = bits.chunks(8).map(|b| b.iter().enumerate().fold(0, |v, (i, x)| v | x << (7 - i))).collect();
    let n = 0x15010500;
    let d = [&[0, 0, 1, 0x67][..], &sps, &[0, 0, 1, 0x68, 0xce, 0x3c, 0x80, 0, 0, 1, 0x65, 0x88, 0x80], &[0x55; 60_000]].concat();
    // (label; the levels that the descriptor says; the range hint: 0 video, -1 as the stream says)
    for (label, levels, hint) in [("323102", None, 0), ("323102", Some((64u32, 940u32)), 0), ("323102", Some((0, 1023)), -1), ("323001", None, -1)] {
        let p = std::env::temp_dir().join(format!("pn-real-{}-range-{label}-{levels:?}.mxf", std::process::id()));
        let mut more = vec![(0x320c, vec![0]), (0x320e, ratio(16, 9)), (0x3301, vec![0, 0, 0, 10])];
        if let Some((b, w)) = levels {
            more.extend([(0x3304, b.to_be_bytes().to_vec()), (0x3305, w.to_be_bytes().to_vec())]);
        }
        std::fs::write(&p, file(&[picture(n, AVC, &format!("060e2b340401010a0401020201{label}"), (1920, 1088), more)], 1, &[], &element(n, &d), &[])).unwrap();
        let i = probe(&p).unwrap();
        std::fs::remove_file(p).unwrap();
        assert_eq!((i.video[0].tags.full_range, i.range_hint), (true, hint), "{label} {levels:?}: {:?} {}", i.video[0], i.color_reason);
        // (the reason says what the file said)
        assert!(hint < 0 || i.color_reason.contains(if levels.is_some() { "descriptor says the levels of video" } else { "without its levels" }), "{}", i.color_reason);
    }
}
/// Sound by its label: what XDCAM's proxies have is A-law; IMX has words of AES3, of as many channels as it says.
#[test]
fn sound_is_what_its_label_says() {
    let n = 0x16010100;
    for (container, coding, codec, channels, bytes) in [("060e2b34040101010d010301020a0300", "060e2b34040101040402020203010100", "alaw", 2u8, 2u32), ("060e2b34040101010d01030102010101", "060e2b3404010101040202017f000000", "aes3_d10", 4, 32), ("060e2b34040101010d01030102060300", "060e2b34040101030402020203030100", "aac", 2, 2)] {
        let d: Tags = vec![(0x3004, hex(container)), (0x3d06, hex(coding)), (0x3d03, ratio(48000, 1)), (0x3d07, vec![0, 0, 0, channels]), (0x3d01, vec![0, 0, 0, 8])];
        let c = open("sound", file(&[T { what: SOUND, number: n, kind: 0x42, descriptor: d }], 2, &[], &element(n, &[0; 4100]).repeat(2), &[]));
        let t = c.nth(Kind::Audio, 0).unwrap();
        let a = t.audio.clone().unwrap();
        assert_eq!((t.codec.as_str(), a.channels, a.bytes_per_frame), (codec, channels as u32, bytes));
    }
}
