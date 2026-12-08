//! Codec identification and headers: AVC/HEVC parameter sets, ProRes, AV1, VP9, MPEG-2, DNx, MJPEG and audio configurations.
use crate::bytes::*;
use crate::isobmff::Desc;
use crate::*;

// ------------------------------------------------------------------ identification
pub fn is_video_fourcc(f: &[u8; 4]) -> bool { video_codec_of(f).is_some() }
pub fn is_audio_fourcc(f: &[u8; 4]) -> bool { audio_codec_of(f).is_some() }
fn video_codec_of(f: &[u8; 4]) -> Option<&'static str> {
    Some(match f {
        b"avc1" | b"avc2" | b"avc3" | b"avc4" | b"dva1" | b"dvav" | b"DVAV" | b"H264" | b"h264" | b"X264" | b"x264" | b"rv64" | b"xalg" | b"xavc" | b"AVCB" => "h264",
        [b'a', b'i', b'5' | b'1' | b'v', _] | [b'A', b'V', b'i', b'n'] => "h264",
        b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" | b"hvt1" | b"HEVC" | b"hevc" | b"H265" | b"hev2" | b"hvc2" | b"muxa" => "hevc",
        b"vvc1" | b"vvi1" => "vvc",
        b"apv1" => "apv",
        b"apco" => "prores_422_proxy",
        b"apcs" => "prores_422_lt",
        b"apcn" => "prores_422",
        b"apch" => "prores_422_hq",
        b"ap4h" => "prores_4444",
        b"ap4x" => "prores_4444_xq",
        b"aprn" => "prores_raw",
        b"aprh" => "prores_raw_hq",
        b"av01" | b"dav1" => "av1",
        b"vp08" | b"VP80" => "vp8",
        b"vp09" | b"VP90" => "vp9",
        b"jpeg" | b"mjpg" | b"mjpa" | b"mjpb" | b"MJPG" | b"AVDJ" | b"dmb1" | b"AVRn" => "mjpeg",
        b"png " => "png",
        b"FFV1" => "ffv1",
        b"mp4v" | b"XVID" | b"DIVX" | b"DX50" | b"3IV2" | b"FMP4" => "mpeg4",
        b"AVdn" | b"AVdh" => "dnxhd",
        b"m2v1" | b"mpg2" | b"mp2v" | b"mpeg" | b"mmes" | b"m2t1" | b"AVmp" => "mpeg2",
        b"m1v " | b"mp1v" | b"m1v1" => "mpeg1",
        [b'h', b'd', b'v', _] | [b'x', b'd', b'v', _] | [b'x', b'd', b'5', _] | [b'x', b'd', b'h', _] | [b'm', b'x', b'3' | b'4' | b'5', b'n' | b'p'] => "mpeg2",
        b"dvc " | b"dvcp" | b"dvpp" | b"dvsd" | b"dv5n" | b"dv5p" | b"dvh5" | b"dvh6" | b"dvh3" | b"dvh2" | b"dvhq" | b"dvhp" | b"AVdv" | b"AVd1" | b"dv1n" | b"dv1p" => "dv",
        b"icod" => "aic",
        b"CFHD" => "cineform",
        b"brst" | b"brhq" | b"brvn" | b"brs2" | b"brxq" => "braw",
        b"CRAW" => "canon_raw",
        b"v210" => "v210",
        b"2vuy" | b"2Vuy" | b"UYVY" => "uyvy",
        b"yuv2" | b"yuvs" | b"YUY2" => "yuyv",
        b"v216" | b"v308" | b"v408" | b"v410" | b"r210" | b"R210" | b"R10k" | b"r10k" | b"b64a" | b"b48r" | b"BGRA" | b"raw " | b"RGB " | b"WRLE" => "raw_video",
        // QuickTime Animation, read by Pounce's own decoder (`pn_qtrle`)
        b"rle " => "qtrle",
        b"SVQ1" | b"SVQ3" | b"cvid" | b"rpza" | b"smc " | b"h263" | b"s263" => "legacy_video",
        b"Hap1" | b"Hap5" | b"HapY" | b"HapM" | b"HapA" | b"Hap7" | b"HapH" => "hap",
        b"mjp2" | b"mjp3" | b"mj2k" | b"MJ2C" => "jpeg2000",
        _ => return None,
    })
}
fn audio_codec_of(f: &[u8; 4]) -> Option<&'static str> {
    Some(match f {
        b"mp4a" | b"aac " | b"aach" | b"aacl" | b"aace" | b"aacp" => "aac",
        b"sowt" | b"twos" | b"lpcm" | b"in24" | b"in32" | b"fl32" | b"fl64" | b"ipcm" | b"fpcm" | b"raw " | b"NONE" | b"23ni" | b"42ni" | b"23lf" | b"46lf" | b"none" => "pcm",
        b"ulaw" | b"ULAW" => "mulaw",
        b"alaw" | b"ALAW" => "alaw",
        b"alac" => "alac",
        b".mp3" | b"mp3 " | b"ms\0U" => "mp3",
        b".mp2" | b".mp1" => "mp2",
        b"ac-3" | b"sac3" | b"AC-3" => "ac3",
        b"ec-3" => "eac3",
        b"ac-4" => "ac4",
        b"Opus" => "opus",
        b"fLaC" => "flac",
        b"dtsc" | b"dtse" | b"dtsh" | b"dtsl" | b"dtsx" => "dts",
        b"mlpa" => "truehd",
        b"ima4" => "ima4",
        b"apac" => "apac",
        b"samr" | b"sawb" => "amr",
        b"mha1" | b"mhm1" => "mpegh",
        b"iamf" => "iamf",
        _ => return None,
    })
}
/// The atom in which a track of QuickTime Animation ('rle ') hands on what its sample description says of its pixels: depth (2 bytes), colour table
/// ID (2) and the table that follows an ID of 0, as they lie there. (Not a name of four letters: no atom of a file has it.)
pub const ANIMATION: &str = "rle depth";
/// Codec id for a sample entry; refines `mp4v` through its esds object type.
pub fn video_codec(f: &[u8; 4], atoms: &[(String, Vec<u8>)], name: &str) -> String {
    let get = |n: &str| atoms.iter().find(|a| a.0 == n).map(|a| a.1.as_slice());
    if f == b"mp4v" {
        if let Some(e) = get("esds").and_then(|e| esds(e.get(4..).unwrap_or(&[]))) {
            return match e.oti {
                0x21 => "h264",
                0x23 => "hevc",
                0x60..=0x65 => "mpeg2",
                0x6a => "mpeg1",
                0x6c => "mjpeg",
                0x6d => "png",
                _ => "mpeg4",
            }
            .into();
        }
    }
    if let Some(c) = video_codec_of(f) {
        return c.into();
    }
    if get("avcC").is_some() {
        return "h264".into();
    }
    if get("hvcC").is_some() {
        return "hevc".into();
    }
    if name.to_ascii_lowercase().contains("prores") {
        return "prores_422".into();
    }
    fcc(f).trim().to_ascii_lowercase()
}
pub fn framing_for(codec: &str, atoms: &[(String, Vec<u8>)]) -> Framing {
    let has = |n: &str| atoms.iter().any(|a| a.0 == n && a.1.len() >= 7);
    match codec {
        "h264" => if has("avcC") { Framing::LengthPrefixed } else { Framing::AnnexB },
        "hevc" => if has("hvcC") { Framing::LengthPrefixed } else { Framing::AnnexB },
        "vvc" => Framing::LengthPrefixed,
        _ => Framing::Raw,
    }
}

// ------------------------------------------------------------------ colour boxes
pub fn colr(d: &[u8], t: &mut ColorTags) {
    match d.get(..4) {
        Some(b"nclx") if d.len() >= 11 => (t.primaries, t.transfer, t.matrix, t.full_range) = (be16(d, 4), be16(d, 6), be16(d, 8), d[10] & 0x80 != 0),
        Some(b"nclx" | b"nclc") if d.len() >= 10 => (t.primaries, t.transfer, t.matrix) = (be16(d, 4), be16(d, 6), be16(d, 8)),
        _ => {}
    }
}
pub fn mdcv(d: &[u8], t: &mut ColorTags) {
    if d.len() >= 24 {
        t.master_max = be32(d, 16) as f32 / 10000.0;
        t.master_min = be32(d, 20) as f32 / 10000.0;
    }
}
/// Frames of a packet that says itself how many it holds, from its first bytes: the last one of lossless sound is mostly shorter than the others.
pub fn packet_frames(codec: &str, b: &[u8]) -> Option<u32> {
    match codec {
        // element, instance, unused, whether the count follows, two bits of shift, whether it is packed
        "alac" => {
            let mut b = Bits::new(b);
            let kind = b.u(3);
            b.u(16);
            let counted = b.u1();
            b.u(3);
            let n = b.u(32);
            (kind <= 1 && counted && b.ok && n > 0).then_some(n)
        }
        "flac" => {
            if b.len() < 6 || b[0] != 0xff || b[1] & 0xfc != 0xf8 {
                return None;
            }
            // the number of the frame or of its first sample, as long as its first byte says
            let at = 4 + (b[4].leading_ones() as usize).max(1);
            match b[2] >> 4 {
                1 => Some(192),
                n @ 2..=5 => Some(576 << (n - 2)),
                6 => b.get(at).map(|n| *n as u32 + 1),
                7 => Some(be16(b.get(at..at + 2)?, 0) as u32 + 1),
                n @ 8..=15 => Some(256 << (n - 8)),
                _ => None,
            }
        }
        _ => None,
    }
}
fn unset(v: u16) -> bool { v == 2 || v == 0 }
/// Container tags win; stream tags fill the gaps. The matrix value 0 (RGB) is meaningful. The range is always the stream's own flag when there is
/// one, because that is what hardware decoders follow; a contradicting container flag is only a hint (see `detect`).
fn fill_tags(t: &mut ColorTags, prim: u16, trc: u16, mtx: u16, full: Option<bool>) {
    if unset(t.primaries) {
        t.primaries = prim;
    }
    if unset(t.transfer) {
        t.transfer = trc;
    }
    if t.matrix == 2 {
        t.matrix = mtx;
    }
    if let Some(f) = full {
        t.full_range = f;
    }
}

// ------------------------------------------------------------------ parameter sets
#[derive(Clone, Debug, Default)]
pub struct Sps {
    pub profile_idc: u8, pub level_idc: u8, pub constraints: u64, pub high_tier: bool,
    pub w: u32, pub h: u32, pub coded_w: u32, pub coded_h: u32,
    pub chroma_idc: u8, pub bits: u8, pub interlaced: bool, pub sar: (u32, u32),
    pub has_vui_colour: bool, pub prim: u16, pub trc: u16, pub mtx: u16, pub full: Option<bool>,
    pub ticks: Option<(u32, u32)>,
    pub reorder: Option<u32>,
    pub log2_max_poc: u32, pub poc_type: u32, pub frame_mbs_only: bool, pub log2_max_frame_num: u32,
    pub separate_planes: bool,
    /// AVC: picture timing SEI layout (cpb + dpb delay bits) and pic_struct presence.
    pub delay_bits: u32, pub pic_struct: bool,
    /// HEVC: what it says about reference pictures, when it could be read.
    pub refs: Option<crate::refs::Rules>,
}
const SAR: [(u32, u32); 17] = [(1, 1), (1, 1), (12, 11), (10, 11), (16, 11), (40, 33), (24, 11), (20, 11), (32, 11), (80, 33), (18, 11), (15, 11), (64, 33), (160, 99), (4, 3), (3, 2), (2, 1)];
fn vui_head(b: &mut Bits, s: &mut Sps) {
    if b.u1() {
        s.sar = match b.u(8) as usize {
            255 => (b.u(16), b.u(16)),
            i => SAR.get(i).copied().unwrap_or((1, 1)),
        };
    }
    if b.u1() {
        b.u1();
    }
    if b.u1() {
        b.u(3);
        let full = b.u1();
        s.full = Some(full);
        if b.u1() {
            s.has_vui_colour = true;
            (s.prim, s.trc, s.mtx) = (b.u(8) as u16, b.u(8) as u16, b.u(8) as u16);
        }
    }
    if b.u1() {
        b.ue();
        b.ue();
    }
}
/// `nal` includes the one-byte NAL header.
pub fn avc_sps(nal: &[u8]) -> Option<Sps> {
    if nal.len() < 4 || nal[0] & 31 != 7 {
        return None;
    }
    let raw = rbsp(&nal[..nal.len().min(4096)]);
    let mut b = Bits::new(&raw);
    b.skip(8);
    let mut s = Sps { chroma_idc: 1, bits: 8, sar: (1, 1), prim: 2, trc: 2, mtx: 2, ..Default::default() };
    s.profile_idc = b.u(8) as u8;
    s.constraints = b.u(8) as u64;
    s.level_idc = b.u(8) as u8;
    b.ue();
    if matches!(s.profile_idc, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
        s.chroma_idc = b.ue().min(3) as u8;
        if s.chroma_idc == 3 {
            s.separate_planes = b.u1();
        }
        s.bits = (b.ue() + 8).min(16) as u8;
        b.ue();
        b.u1();
        if b.u1() {
            for i in 0..if s.chroma_idc == 3 { 12 } else { 8 } {
                if b.u1() {
                    let (mut last, mut next) = (8i32, 8i32);
                    for _ in 0..if i < 6 { 16 } else { 64 } {
                        if next != 0 {
                            next = last.wrapping_add(b.se()).wrapping_add(256).rem_euclid(256);
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    s.log2_max_frame_num = b.ue().min(12) + 4;
    s.poc_type = b.ue();
    match s.poc_type {
        0 => s.log2_max_poc = b.ue().min(12) + 4,
        1 => {
            b.u1();
            b.se();
            b.se();
            for _ in 0..b.ue().min(255) {
                b.se();
            }
        }
        _ => {}
    }
    b.ue();
    b.u1();
    let (mbw, mbh) = (b.ue().saturating_add(1), b.ue().saturating_add(1));
    s.frame_mbs_only = b.u1();
    s.interlaced = !s.frame_mbs_only;
    if s.interlaced {
        b.u1();
    }
    b.u1();
    let (cw, ch) = (mbw.min(4096) * 16, mbh.min(4096) * 16 * if s.interlaced { 2 } else { 1 });
    (s.coded_w, s.coded_h) = (cw, ch);
    (s.w, s.h) = (cw, ch);
    if b.u1() {
        let c = [b.ue(), b.ue(), b.ue(), b.ue()].map(|v| v.min(1 << 16));
        let (sx, sy) = match s.chroma_idc {
            1 => (2, 2),
            2 => (2, 1),
            _ => (1, 1),
        };
        let sy = sy * if s.interlaced { 2 } else { 1 };
        s.w = cw.saturating_sub((c[0] + c[1]) * sx);
        s.h = ch.saturating_sub((c[2] + c[3]) * sy);
    }
    if !b.ok || s.w == 0 || s.h == 0 {
        return None;
    }
    if b.u1() {
        vui_head(&mut b, &mut s);
        if b.u1() {
            let (n, t) = (b.u(32), b.u(32));
            b.u1();
            if b.ok && n > 0 && t > 0 {
                s.ticks = Some((n.saturating_mul(2), t));
            }
        }
        let mut hrd = false;
        for _ in 0..2 {
            if b.u1() {
                hrd = true;
                let n = b.ue().min(31) + 1;
                b.skip(8);
                for _ in 0..n {
                    b.ue();
                    b.ue();
                    b.u1();
                }
                b.skip(5);
                s.delay_bits = b.u(5) + 1 + b.u(5) + 1;
                b.skip(5);
            }
        }
        if hrd {
            b.u1();
        }
        s.pic_struct = b.u1() && b.ok;
        if b.u1() {
            b.u1();
            for _ in 0..4 {
                b.ue();
            }
            let r = b.ue();
            if b.ok {
                s.reorder = Some(r);
            }
        }
    }
    Some(s)
}
/// `nal` includes the two-byte NAL header.
pub fn hevc_sps(nal: &[u8]) -> Option<Sps> {
    if nal.len() < 8 || (nal[0] >> 1) & 63 != 33 {
        return None;
    }
    let raw = rbsp(&nal[..nal.len().min(4096)]);
    let mut b = Bits::new(&raw);
    b.skip(16);
    let mut s = Sps { chroma_idc: 1, bits: 8, sar: (1, 1), prim: 2, trc: 2, mtx: 2, frame_mbs_only: true, ..Default::default() };
    b.skip(4);
    let sub = b.u(3);
    b.u1();
    b.u(2);
    s.high_tier = b.u1();
    s.profile_idc = b.u(5) as u8;
    let compat = b.u(32);
    if s.profile_idc == 0 {
        s.profile_idc = (1..32).find(|i| compat >> (31 - i) & 1 == 1).unwrap_or(0) as u8;
    }
    // progressive, interlaced, non-packed, frame-only, then the 43 profile specific bits
    let c = (b.u(32) as u64) << 16 | b.u(16) as u64;
    s.constraints = c;
    s.interlaced = c >> 46 & 3 == 1;
    s.level_idc = b.u(8) as u8;
    let flags: Vec<(bool, bool)> = (0..sub).map(|_| (b.u1(), b.u1())).collect();
    if sub > 0 {
        b.skip(2 * (8 - sub as usize));
    }
    for (p, l) in flags {
        b.skip(if p { 88 } else { 0 } + if l { 8 } else { 0 });
    }
    b.ue();
    s.chroma_idc = b.ue().min(3) as u8;
    if s.chroma_idc == 3 {
        s.separate_planes = b.u1();
    }
    (s.coded_w, s.coded_h) = (b.ue(), b.ue());
    (s.w, s.h) = (s.coded_w, s.coded_h);
    if b.u1() {
        let c = [b.ue(), b.ue(), b.ue(), b.ue()].map(|v| v.min(1 << 16));
        let (sx, sy) = match s.chroma_idc {
            1 => (2, 2),
            2 => (2, 1),
            _ => (1, 1),
        };
        s.w = s.w.saturating_sub((c[0] + c[1]) * sx);
        s.h = s.h.saturating_sub((c[2] + c[3]) * sy);
    }
    s.bits = (b.ue().min(8) + 8) as u8;
    b.ue();
    s.log2_max_poc = b.ue().min(12) + 4;
    let all = b.u1();
    for i in if all { 0 } else { sub }..=sub {
        b.ue();
        let r = b.ue();
        b.ue();
        if i == sub && b.ok {
            s.reorder = Some(r);
        }
    }
    if !b.ok || s.w == 0 || s.h == 0 || s.w > 65536 || s.h > 65536 {
        return None;
    }
    // everything below only refines colour information
    let base = s.clone();
    for _ in 0..6 {
        b.ue();
    }
    if b.u1() && b.u1() {
        for sz in 0..4 {
            let mut m = 0;
            while m < 6 {
                if !b.u1() {
                    b.ue();
                } else {
                    let n = 64.min(1 << (4 + (sz << 1)));
                    if sz > 1 {
                        b.se();
                    }
                    for _ in 0..n {
                        b.se();
                    }
                }
                m += if sz == 3 { 3 } else { 1 };
            }
        }
    }
    b.u(2);
    if b.u1() {
        b.u(8);
        b.ue();
        b.ue();
        b.u1();
    }
    let n = b.ue();
    if n > 64 || !b.ok {
        return Some(base);
    }
    let mut rules = crate::refs::Rules::default();
    for _ in 0..n {
        match crate::refs::set(&mut b, &rules.sets, false) {
            Some(r) => rules.sets.push(r),
            None => return Some(base),
        }
    }
    if b.u1() {
        rules.long = true;
        for _ in 0..b.ue().min(32) {
            b.u(s.log2_max_poc);
            b.u1();
        }
    }
    if b.ok {
        s.refs = Some(rules);
    }
    b.u(2);
    if b.u1() {
        vui_head(&mut b, &mut s);
        b.u1();
        // field_seq_flag: each picture is a field
        let field_seq = b.u1();
        if let Some(r) = &mut s.refs {
            r.fields |= field_seq;
        }
        b.u1();
        if b.u1() {
            for _ in 0..4 {
                b.ue();
            }
        }
        if b.u1() {
            let (n, t) = (b.u(32), b.u(32));
            if b.ok && n > 0 && t > 0 {
                s.ticks = Some((n, t));
            }
        }
        if !b.ok {
            let (full, prim, trc, mtx, has) = (s.full, s.prim, s.trc, s.mtx, s.has_vui_colour);
            return Some(if has { Sps { full, prim, trc, mtx, has_vui_colour: has, ..base } } else { base });
        }
        s.interlaced |= field_seq;
    }
    Some(s)
}
/// Field order of an interlaced-capable AVC stream from its first access unit: Some(Some(top first)), Some(None) = progressive content.
pub fn avc_field_order(s: &Sps, nals: &[&[u8]], pps: Option<&[u8]>) -> Option<Option<bool>> {
    if s.pic_struct {
        for n in nals.iter().filter(|n| n.first().is_some_and(|b| b & 31 == 6)) {
            for (ty, d) in sei(n, 1) {
                if ty == 1 {
                    let mut b = Bits::new(&d);
                    b.skip(s.delay_bits as usize);
                    let v = b.u(4);
                    if b.ok {
                        return Some(match v {
                            1 | 3 | 5 => Some(true),
                            2 | 4 | 6 => Some(false),
                            _ => None,
                        });
                    }
                }
            }
        }
    }
    let slice = nals.iter().find(|n| n.first().is_some_and(|b| matches!(b & 31, 1 | 5)))?;
    let raw = rbsp(&slice[..slice.len().min(64)]);
    let mut b = Bits::new(&raw);
    let idr = b.u(8) & 31 == 5;
    for _ in 0..3 {
        b.ue();
    }
    if s.separate_planes {
        b.u(2);
    }
    b.u(s.log2_max_frame_num);
    if b.u1() {
        return Some(Some(!b.u1()));
    }
    if idr {
        b.ue();
    }
    let mut p = Bits::new(pps?.get(1..)?);
    p.ue();
    p.ue();
    p.u1();
    if s.poc_type != 0 || !p.u1() {
        return None;
    }
    b.u(s.log2_max_poc);
    match b.se() {
        _ if !b.ok => None,
        0 => Some(None),
        d => Some(Some(d > 0)),
    }
}
/// SEI messages (payload type, payload) of a SEI NAL unit with the given header size.
pub fn sei(nal: &[u8], hdr: usize) -> Vec<(u32, Vec<u8>)> {
    let raw = rbsp(nal.get(hdr..nal.len().min(1 << 16)).unwrap_or(&[]));
    let mut c = Cur::new(&raw);
    let mut o = vec![];
    while c.left() >= 2 && o.len() < 64 {
        let mut v = [0u32; 2];
        for x in v.iter_mut() {
            loop {
                let b = c.u8();
                *x = x.saturating_add(b as u32);
                if b != 255 {
                    break;
                }
            }
        }
        let d = c.take((v[1] as usize).min(c.left()));
        o.push((v[0], d.to_vec()));
    }
    o
}
fn chroma_of(idc: u8) -> u16 {
    match idc {
        0 => 400,
        1 => 420,
        2 => 422,
        _ => 444,
    }
}
pub fn avc_profile(p: u8, c: u8) -> String {
    let intra = c & 0x10 != 0;
    match p {
        66 => if c & 0x40 != 0 { "Constrained Baseline" } else { "Baseline" }.into(),
        77 => "Main".into(),
        88 => "Extended".into(),
        100 => if c & 0x0c == 0x0c { "Constrained High" } else if c & 8 != 0 { "Progressive High" } else { "High" }.into(),
        110 => if intra { "High 10 Intra" } else { "High 10" }.into(),
        122 => if intra { "High 4:2:2 Intra" } else { "High 4:2:2" }.into(),
        244 => if intra { "High 4:4:4 Intra" } else { "High 4:4:4 Predictive" }.into(),
        44 => "CAVLC 4:4:4 Intra".into(),
        118 => "Multiview High".into(),
        128 => "Stereo High".into(),
        _ => format!("profile {p}"),
    }
}
pub fn hevc_profile(p: u8, constraints: u64, bits: u8, chroma: u16) -> String {
    match p {
        1 => "Main".into(),
        2 => "Main 10".into(),
        3 => "Main Still Picture".into(),
        4 | 5 | 9 | 10 | 11 => {
            // general_{max_12bit,max_10bit,max_8bit,max_422chroma,max_420chroma,max_monochrome,intra,one_picture_only,lower_bit_rate}_constraint_flag
            let f = |i: u32| constraints >> (43 - i) & 1 == 1;
            let depth = if f(2) { 8 } else if f(1) { 10 } else if f(0) { 12 } else if constraints & 0xfff_ffff_ffff == 0 { bits } else { 16 };
            let ch = if f(5) { "Monochrome" } else if f(4) { "" } else if f(3) { "4:2:2" } else if constraints & 0xfff_ffff_ffff == 0 { match chroma { 400 => "Monochrome", 420 => "", 422 => "4:2:2", _ => "4:4:4" } } else { "4:4:4" };
            let mut o = String::from(if p == 5 { "High Throughput" } else if p == 9 || p == 11 { "Screen" } else { "Main" });
            if p == 4 && ch == "Monochrome" {
                o = "Monochrome".into();
            } else if !ch.is_empty() {
                o += " ";
                o += ch;
            }
            if depth != 8 || o == "Monochrome" {
                o += &format!(" {depth}");
            }
            if f(6) {
                o += if f(7) { " Still Picture" } else { " Intra" };
            }
            o
        }
        6 => "Multiview Main".into(),
        _ => format!("profile {p}"),
    }
}
/// Level and tier as text, e.g. "5.1" or "5.0 High".
pub fn level_text(t: &Track) -> String {
    match t.codec.as_str() {
        "hevc" => t.atom("hvcC").filter(|c| c.len() >= 13).map(|c| { let l = c[12] as f32 / 30.0; format!("{l:.1}{}", if c[1] & 0x20 != 0 { " High" } else { "" }) }),
        "h264" => t.atom("avcC").filter(|c| c.len() >= 4).map(|c| if c[3] == 9 { "1b".into() } else { format!("{}.{}", c[3] / 10, c[3] % 10) }),
        "av1" => t.atom("av1C").filter(|c| c.len() >= 4).map(|c| { let l = c[1] & 31; format!("{}.{}{}", 2 + (l >> 2), l & 3, if c[2] & 0x80 != 0 { " High" } else { "" }) }),
        _ => None,
    }
    .unwrap_or_default()
}
/// Colour description inside the bitstream (VUI or ProRes frame header) when it is specified: (primaries, transfer, matrix).
pub fn stream_colour(t: &Track, r: &Reader) -> Option<(u16, u16, u16)> {
    let c = match t.codec.as_str() {
        "h264" => avcc_nals(t.atom("avcC")?).iter().find_map(|n| avc_sps(n)).filter(|s| s.has_vui_colour).map(|s| (s.prim, s.trc, s.mtx))?,
        "hevc" => hvcc_nals(t.atom("hvcC")?).iter().find_map(|n| hevc_sps(n)).filter(|s| s.has_vui_colour).map(|s| (s.prim, s.trc, s.mtx))?,
        x if x.starts_with("prores_4") => prores_header(&r.read_some(t.samples.first()?.offset, 64)).map(|p| (p.prim, p.trc, p.mtx))?,
        _ => return None,
    };
    (!unset(c.0) && !unset(c.1)).then_some(c)
}
/// The bitstream's own range flag, when it has one.
pub fn stream_range(t: &Track) -> Option<bool> {
    match t.codec.as_str() {
        "h264" => avcc_nals(t.atom("avcC")?).iter().find_map(|n| avc_sps(n))?.full,
        "hevc" => hvcc_nals(t.atom("hvcC")?).iter().find_map(|n| hevc_sps(n))?.full,
        "av1" => Some(t.video.as_ref()?.tags.full_range),
        _ => None,
    }
}
/// NAL units of a configuration record: (nal type, bytes).
pub fn avcc_nals(d: &[u8]) -> Vec<&[u8]> {
    let mut c = Cur::new(d);
    c.skip(5);
    let mut o = vec![];
    for pass in 0..2 {
        let n = c.u8() & if pass == 0 { 31 } else { 255 };
        for _ in 0..n {
            let len = c.u16() as usize;
            let s = c.take(len);
            if !c.ok {
                return o;
            }
            o.push(s);
        }
    }
    o
}
pub fn hvcc_nals(d: &[u8]) -> Vec<&[u8]> {
    let mut c = Cur::new(d);
    c.skip(22);
    let mut o = vec![];
    for _ in 0..c.u8() {
        c.skip(1);
        for _ in 0..c.u16().min(1024) {
            let len = c.u16() as usize;
            let s = c.take(len);
            if !c.ok {
                return o;
            }
            o.push(s);
        }
    }
    o
}
/// The message that says that a second layer is alpha, and whether colours are multiplied with it (a second layer alone may be another eye).
fn hevc_alpha(nal: &[u8]) -> Option<bool> {
    if nal.first()? >> 1 & 63 != 39 {
        return None;
    }
    let b = sei(nal, 2).into_iter().find_map(|(ty, d)| (ty == 165).then(|| d.first().copied())?)?;
    // not cancelled; 0: straight, 1: multiplied
    (b & 0x80 == 0).then_some(b >> 4 & 7 == 1)
}
/// Splits Annex-B data into NAL units (without start codes).
pub fn annexb(d: &[u8]) -> Vec<&[u8]> {
    let mut o = vec![];
    let mut start = None;
    let mut i = 0;
    while i + 3 <= d.len() {
        if d[i + 2] > 1 {
            i += 3;
        } else if d[i] == 0 && d[i + 1] == 0 && d[i + 2] == 1 {
            if let Some(s) = start {
                o.push(trim_zeros(&d[s..i]));
            }
            start = Some(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    if let Some(s) = start {
        o.push(trim_zeros(&d[s..]));
    }
    o.retain(|n| !n.is_empty());
    o
}
fn trim_zeros(mut s: &[u8]) -> &[u8] {
    while let [r @ .., 0] = s {
        s = r;
    }
    s
}
/// Splits length-prefixed data; None when the lengths do not add up (Annex-B data in disguise). A truncated last NAL is returned as is.
pub fn length_prefixed(d: &[u8], len_size: usize, complete: bool) -> Option<Vec<&[u8]>> {
    let mut c = Cur::new(d);
    let mut o = vec![];
    while c.left() >= len_size {
        let n = (0..len_size).fold(0usize, |a, _| a << 8 | c.u8() as usize);
        if n > c.left() {
            if complete {
                return None;
            }
            o.push(c.rest());
            break;
        }
        if n > 0 {
            o.push(c.take(n));
        }
    }
    Some(o)
}
/// avcC record from parameter sets.
pub fn make_avcc(sps: &[&[u8]], pps: &[&[u8]]) -> Vec<u8> {
    let Some(s0) = sps.first().filter(|s| s.len() >= 4) else { return vec![] };
    let mut o = vec![1, s0[1], s0[2], s0[3], 0xff, 0xe0 | sps.len().min(31) as u8];
    for s in sps.iter().take(31) {
        o.extend_from_slice(&(s.len().min(65535) as u16).to_be_bytes());
        o.extend_from_slice(&s[..s.len().min(65535)]);
    }
    o.push(pps.len().min(255) as u8);
    for s in pps.iter().take(255) {
        o.extend_from_slice(&(s.len().min(65535) as u16).to_be_bytes());
        o.extend_from_slice(&s[..s.len().min(65535)]);
    }
    if let Some(p) = avc_sps(s0) {
        if matches!(p.profile_idc, 100 | 110 | 122 | 244 | 44) {
            o.extend_from_slice(&[0xfc | p.chroma_idc, 0xf8 | (p.bits - 8), 0xf8 | (p.bits - 8), 0]);
        }
    }
    o
}
/// hvcC record from parameter sets.
pub fn make_hvcc(vps: &[&[u8]], sps: &[&[u8]], pps: &[&[u8]]) -> Vec<u8> {
    let Some((s0, p)) = sps.first().and_then(|s| Some((*s, hevc_sps(s)?))) else { return vec![] };
    let raw = rbsp(&s0[..s0.len().min(64)]);
    if raw.len() < 16 {
        return vec![];
    }
    let mut o = vec![1];
    // profile space/tier/idc, compatibility, constraints, level straight from profile_tier_level
    o.extend_from_slice(&raw[3..15]);
    let sub = (raw[2] >> 1 & 7) + 1;
    o.extend_from_slice(&[0xf0, 0, 0xfc, 0xfc | p.chroma_idc, 0xf8 | (p.bits - 8), 0xf8 | (p.bits - 8), 0, 0, sub << 3 | (raw[2] & 1) << 2 | 3, 3]);
    for (t, list) in [(32u8, vps), (33, sps), (34, pps)] {
        o.push(0x80 | t);
        o.extend_from_slice(&(list.len().min(64) as u16).to_be_bytes());
        for s in list.iter().take(64) {
            o.extend_from_slice(&(s.len().min(65535) as u16).to_be_bytes());
            o.extend_from_slice(&s[..s.len().min(65535)]);
        }
    }
    o
}

// ------------------------------------------------------------------ video description
fn atom<'a>(atoms: &'a [(String, Vec<u8>)], n: &str) -> Option<&'a [u8]> { atoms.iter().find(|a| a.0 == n).map(|a| a.1.as_slice()) }
pub fn apply_sps(v: &mut VideoDesc, s: &Sps, codec: &str) {
    if s.w > 0 && s.h > 0 {
        // the decoder outputs the cropped SPS size; a sample entry that disagrees is wrong
        if v.coded_w == 0 || v.coded_h == 0 || (v.coded_w, v.coded_h) != (s.w, s.h) {
            (v.coded_w, v.coded_h) = (s.w, s.h);
            if v.clap.is_some_and(|c| c[0] + c[2] > s.w as f64 + 0.5 || c[1] + c[3] > s.h as f64 + 0.5) {
                v.clap = None;
            }
        }
    }
    v.bit_depth = s.bits;
    v.chroma = chroma_of(s.chroma_idc);
    if s.interlaced && !v.interlaced {
        v.interlaced = true;
        v.top_field_first = true;
    }
    if v.par == (1, 1) && s.sar.0 > 0 && s.sar.1 > 0 && s.sar.0 < 1 << 16 && s.sar.1 < 1 << 16 {
        v.par = s.sar;
    }
    fill_tags(&mut v.tags, s.prim, s.trc, s.mtx, Some(s.full == Some(true)));
    v.profile = if codec == "h264" { avc_profile(s.profile_idc, s.constraints as u8) } else { hevc_profile(s.profile_idc, s.constraints, s.bits, v.chroma) };
}
/// Fills everything the sample entry tells about the picture format.
pub fn describe_video(v: &mut VideoDesc, f: &[u8; 4], codec: &str, atoms: &[(String, Vec<u8>)], depth: u16) {
    (v.bit_depth, v.chroma) = (8, 420);
    match codec {
        "h264" => {
            if let Some(c) = atom(atoms, "avcC").filter(|c| c.len() >= 7) {
                v.profile = avc_profile(c[1], c[2]);
                if let Some(s) = avcc_nals(c).iter().find_map(|n| avc_sps(n)) {
                    apply_sps(v, &s, codec);
                } else if matches!(c[1], 110 | 122 | 244) {
                    v.bit_depth = 10;
                    v.chroma = if c[1] == 110 { 420 } else if c[1] == 122 { 422 } else { 444 };
                }
            } else if f.starts_with(b"ai") || f == b"AVin" {
                // AVC-Intra without configuration record
                v.bit_depth = 10;
                v.chroma = if f[2] == b'5' { 420 } else { 422 };
                v.profile = if v.chroma == 420 { "High 10 Intra" } else { "High 4:2:2 Intra" }.into();
                // ai15, ai16, ai55, ai56: 1080i50 and 60
                if matches!(f[3], b'5' | b'6') {
                    (v.interlaced, v.top_field_first) = (true, true);
                }
                // what Avid's codec writes beside it: an id, the width, the lines of a field and how many fields there are
                if f == b"AVin" && atom(atoms, "ARES").is_some_and(|a| be32(a, 20) == 2) {
                    (v.interlaced, v.top_field_first) = (true, true);
                }
            }
        }
        "hevc" => {
            if let Some(c) = atom(atoms, "hvcC").filter(|c| c.len() >= 23) {
                v.bit_depth = (c[17] & 7) + 8;
                v.chroma = chroma_of(c[16] & 3);
                let k = be64(c, 4) & 0x0000_ffff_ffff_ffff;
                v.profile = hevc_profile(c[1] & 31, k, v.bit_depth, v.chroma);
                if let Some(s) = hvcc_nals(c).iter().find_map(|n| hevc_sps(n)) {
                    apply_sps(v, &s, codec);
                }
                if let Some(p) = hvcc_nals(c).iter().find_map(|n| hevc_alpha(n)) {
                    (v.alpha, v.premultiplied) = (true, p);
                }
            }
        }
        "prores_422_proxy" | "prores_422_lt" | "prores_422" | "prores_422_hq" => (v.bit_depth, v.chroma, v.profile) = (10, 422, prores_name(codec).into()),
        "prores_4444" | "prores_4444_xq" => (v.bit_depth, v.chroma, v.profile, v.alpha) = (12, 444, prores_name(codec).into(), depth == 32),
        "prores_raw" | "prores_raw_hq" => (v.bit_depth, v.chroma, v.profile) = (12, 0, prores_name(codec).into()),
        "av1" => {
            if let Some(c) = atom(atoms, "av1C").filter(|c| c.len() >= 4) {
                let (prof, hi, twelve, mono, sx, sy) = (c[1] >> 5, c[2] >> 6 & 1, c[2] >> 5 & 1, c[2] >> 4 & 1, c[2] >> 3 & 1, c[2] >> 2 & 1);
                v.bit_depth = if twelve == 1 { 12 } else if hi == 1 { 10 } else { 8 };
                v.chroma = if mono == 1 { 400 } else if sx == 1 && sy == 1 { 420 } else if sx == 1 { 422 } else { 444 };
                v.profile = ["Main", "High", "Professional"].get(prof as usize).unwrap_or(&"").to_string();
                if let Some(s) = av1_sequence(c.get(4..).unwrap_or(&[])) {
                    apply_av1(v, &s);
                }
            }
        }
        "vp9" => {
            if let Some(c) = atom(atoms, "vpcC").filter(|c| c.len() >= 10) {
                v.profile = format!("Profile {}", c[4]);
                v.bit_depth = (c[6] >> 4).clamp(8, 12);
                v.chroma = match c[6] >> 1 & 7 {
                    0 | 1 => 420,
                    2 => 422,
                    _ => 444,
                };
                fill_tags(&mut v.tags, c[7] as u16, c[8] as u16, c[9] as u16, Some(c[6] & 1 == 1));
            }
        }
        "mjpeg" => {
            v.tags.full_range = true;
            v.profile = "JPEG".into();
        }
        "dnxhd" => {
            v.chroma = 422;
            if let Some(r) = atom(atoms, "ACLR") {
                // ACLR: 'ACLR' '0001' then u32 1 = CCIR-601, 2 = full range
                let i = find(r, b"0001").map_or(4, |i| i + 4);
                v.tags.full_range = be32(r, i) == 2;
            }
            // (behind each picture one of its alpha: Avid's QuickTime codec, as files of it have it)
            v.alpha = atom(atoms, "AALP").is_some_and(|r| find(r, b"0001").is_some_and(|i| be32(r, i + 4) != 0));
        }
        "v210" => (v.bit_depth, v.chroma) = (10, 422),
        "uyvy" | "yuyv" => v.chroma = 422,
        "raw_video" => {
            (v.bit_depth, v.chroma, v.alpha) = match f {
                b"r210" | b"R210" | b"R10k" | b"r10k" => (10, 0, false),
                b"b48r" => (16, 0, false),
                b"b64a" => (16, 0, true),
                b"v410" => (10, 444, false),
                b"v308" => (8, 444, false),
                b"v408" => (8, 444, true),
                b"v216" => (16, 422, false),
                _ => (8, 0, depth == 32),
            }
        }
        "png" => (v.chroma, v.alpha) = (0, depth == 32),
        // (QuickTime Animation: RGB, 32 bits with alpha)
        "qtrle" => (v.bit_depth, v.chroma, v.alpha) = (8, 0, depth == 32),
        "cineform" => (v.bit_depth, v.chroma) = (10, 422),
        "braw" | "canon_raw" => (v.bit_depth, v.chroma) = (12, 0),
        "mpeg2" => {
            // XDCAM HD422 flavours
            if f.starts_with(b"xd5") || f.starts_with(b"mx5") {
                v.chroma = 422;
            }
        }
        _ => {}
    }
}
pub fn prores_name(codec: &str) -> &'static str {
    match codec {
        "prores_422_proxy" => "422 Proxy",
        "prores_422_lt" => "422 LT",
        "prores_422" => "422",
        "prores_422_hq" => "422 HQ",
        "prores_4444" => "4444",
        "prores_4444_xq" => "4444 XQ",
        "prores_raw" => "RAW",
        "prores_raw_hq" => "RAW HQ",
        _ => "",
    }
}
/// Refines the description from the first sync sample (`head` may be shorter than the sample).
pub fn peek_video(v: &mut VideoDesc, codec: &mut String, atoms: &mut Vec<(String, Vec<u8>)>, framing: &mut Framing, head: &[u8], size: u32) {
    let complete = head.len() >= size as usize;
    match codec.as_str() {
        "h264" | "hevc" => {
            let hevc = codec == "hevc";
            let cfg = if hevc { "hvcC" } else { "avcC" };
            let len_size = atom(atoms, cfg).map_or(4, |c| (c.get(if hevc { 21 } else { 4 }).copied().unwrap_or(3) & 3) as usize + 1);
            let start_code = head.starts_with(&[0, 0, 0, 1]) || head.starts_with(&[0, 0, 1]);
            let nals = match (*framing, length_prefixed(head, len_size, complete)) {
                (Framing::LengthPrefixed, Some(n)) if !(start_code && len_size >= 3 && n.first().is_some_and(|x| x.len() <= 2)) => n,
                _ if start_code => {
                    *framing = Framing::AnnexB;
                    annexb(head)
                }
                (_, Some(n)) if *framing == Framing::AnnexB && !n.is_empty() => {
                    *framing = Framing::LengthPrefixed;
                    n
                }
                _ => return,
            };
            let have = atom(atoms, cfg).map_or(vec![], |c| if hevc { hvcc_nals(c) } else { avcc_nals(c) });
            let is_sps = |n: &&[u8]| n.first().is_some_and(|b| if hevc { b >> 1 & 63 == 33 } else { b & 31 == 7 });
            if !hevc && v.interlaced && !atoms.iter().any(|a| a.0 == "fiel") {
                let find = |t: u8| have.iter().chain(&nals).copied().find(|n| n.first().is_some_and(|b| b & 31 == t));
                if let Some(r) = find(7).and_then(avc_sps).and_then(|s| avc_field_order(&s, &nals, find(8))) {
                    (v.interlaced, v.top_field_first) = (r.is_some(), r == Some(true));
                }
            }
            let is_sei = |n: &&&[u8]| n.first().is_some_and(|b| if hevc { matches!(b >> 1 & 63, 39 | 40) } else { b & 31 == 6 });
            for (ty, d) in have.iter().chain(&nals).filter(|n| is_sei(n)).flat_map(|n| sei(n, if hevc { 2 } else { 1 })) {
                match ty {
                    137 if v.tags.master_max == 0. => mdcv(&d, &mut v.tags),
                    144 if d.len() >= 4 && v.tags.max_cll == 0. => (v.tags.max_cll, v.tags.max_fall) = (be16(&d, 0) as f32, be16(&d, 2) as f32),
                    // alternative transfer characteristics: backward compatible HLG
                    147 if d.first() == Some(&18) && matches!(v.tags.transfer, 1 | 2 | 6 | 14 | 15) => v.tags.transfer = 18,
                    _ => {}
                }
            }
            if have.iter().any(is_sps) {
                return;
            }
            // in-band parameter sets (avc3/hev1/AVC-Intra): build a configuration record
            let pick = |t: u8| nals.iter().copied().filter(|n| n.first().is_some_and(|b| if hevc { b >> 1 & 63 == t } else { b & 31 == t })).collect::<Vec<_>>();
            let mut rec = if hevc { make_hvcc(&pick(32), &pick(33), &pick(34)) } else { make_avcc(&pick(7), &pick(8)) };
            if rec.is_empty() && !hevc {
                rec = crate::avci::config(v, &nals, size);
            }
            if !rec.is_empty() {
                let sps = if hevc { pick(33).iter().find_map(|n| hevc_sps(n)) } else { avcc_nals(&rec).iter().find_map(|n| avc_sps(n)) };
                if let Some(s) = sps {
                    apply_sps(v, &s, codec);
                }
                atoms.retain(|a| a.0 != cfg);
                atoms.push((cfg.into(), rec));
            }
        }
        c if c.starts_with("prores") && !c.contains("raw") => {
            if let Some(p) = prores_header(head) {
                if p.w > 0 && p.h > 0 {
                    (v.coded_w, v.coded_h) = (p.w, p.h);
                }
                v.alpha = p.alpha;
                v.chroma = if p.is444 { 444 } else { 422 };
                v.bit_depth = if p.is444 { 12 } else { 10 };
                if p.interlace > 0 {
                    v.interlaced = true;
                    v.top_field_first = p.interlace == 1;
                }
                fill_tags(&mut v.tags, p.prim, p.trc, p.mtx, None);
            }
            // ProRes has one range: what a box says of another is of no picture that a decoder hands out
            v.tags.full_range = false;
        }
        "prores_raw" | "prores_raw_hq" => {
            if head.get(4..8) == Some(b"prrf") {
                let (w, h) = (be16(head, 16) as u32, be16(head, 18) as u32);
                if w >= 16 && h >= 16 {
                    (v.coded_w, v.coded_h) = (w, h);
                }
                v.raw_kelvin = be16(head, 76);
            }
        }
        "av1" => {
            if let Some(s) = av1_sequence(head) {
                apply_av1(v, &s);
            }
        }
        "vp9" => {
            if let Some((profile, bits, chroma, full, space)) = vp9_key_header(head) {
                (v.bit_depth, v.chroma, v.profile) = (bits, chroma, format!("Profile {profile}"));
                v.tags.full_range |= full;
                // (color_space: VP9 Bitstream and Decoding Process Specification 0.6, 7.2.2; it says nothing of the transfer)
                let (primaries, matrix) = [(2, 2), (6, 6), (1, 1), (6, 6), (7, 7), (9, 9), (2, 2), (1, 0)][space as usize & 7];
                fill_tags(&mut v.tags, primaries, 2, matrix, None);
            }
        }
        "mpeg2" | "mpeg1" => {
            if let Some(m) = mpeg2_sequence(head) {
                apply_mpeg2(v, &m);
            }
        }
        "dnxhd" => {
            if let Some((bits, chroma, interlaced, w, h, hr)) = dnx_header(head) {
                (v.bit_depth, v.chroma) = (bits, chroma);
                v.interlaced |= interlaced;
                if interlaced {
                    // (the first unit says which field it is: SMPTE ST 2019-1, the field count of coding control A)
                    v.top_field_first = head[5] & 1 == 0;
                }
                // (a frame of the resolution independent ids says its size; MXF stores it to a multiple of 16: ST 2019-4 Table 5)
                if hr && w > 0 && h > 0 {
                    (v.coded_w, v.coded_h) = (w, h);
                }
                v.profile = if hr { format!("VC-3 {}", dnxhr_name(be32(head, 0x28))) } else { "VC-3 HD".into() };
                // (ALP, LLA and PMA of coding control A: SMPTE ST 2019-1:2016 7.2.2 and amendment 1:2023)
                v.alpha |= head[4] >= 3 && head[7] & 1 != 0;
                v.premultiplied |= head[4] >= 3 && head[7] & 5 == 5;
                // RGB without a word about its range has the full one, as RGB has elsewhere
                let said = v.range_said || atom(atoms, "ACLR").is_some() || atom(atoms, "colr").is_some_and(|c| c.starts_with(b"nclx"));
                if head.get(0x2c).is_some_and(|b| b & 0x41 == 0x40) && !said {
                    v.tags.full_range = true;
                }
                // the colour volume that the frame header states, primaries and matrix; 3: none of these. A container that says it goes first
                if let Some((prim, m)) = head.get(0x2c).and_then(|b| [Some((1, 1)), Some((9, 9)), Some((9, 10)), None][(b >> 1 & 3) as usize]) {
                    fill_tags(&mut v.tags, prim, 2, m, None);
                }
            }
        }
        "ffv1" => apply_ffv1(v, atom(atoms, "glbl"), head),
        "cineform" => {
            if let Some(c) = cineform_header(head) {
                apply_cineform(v, &c);
            }
        }
        "jpeg2000" => {
            if let Some(j) = j2k_header(head) {
                apply_j2k(v, &j);
            }
        }
        "mjpeg" => {
            if let Some((bits, chroma, w, h)) = jpeg_header(head) {
                (v.bit_depth, v.chroma) = (bits, chroma);
                if v.coded_w == 0 || v.coded_h == 0 {
                    (v.coded_w, v.coded_h) = (w, h);
                }
            }
        }
        _ => {
            // unknown FourCC: ProRes is self-describing
            if head.get(4..8) == Some(b"icpf") {
                *codec = "prores_422".into();
                peek_video(v, codec, atoms, framing, head, size);
            }
        }
    }
}
fn dnxhr_name(cid: u32) -> &'static str {
    match cid {
        1270 => "444",
        1271 => "HQX",
        1272 => "HQ",
        1273 => "SQ",
        1274 => "LB",
        _ => "",
    }
}
/// closed_gop of the group header of MPEG-1 and 2 (Rec. ITU-T H.262, 6.3.8), if there is one.
fn closed_gop(head: &[u8]) -> Option<bool> {
    Some(head.get(find(head, &[0, 0, 1, 0xb8])? + 7)? & 0x40 != 0)
}
/// A picture of MPEG-1 or 2 begins a group whose pictures need none before it, also those that are shown before it.
pub fn closed_group(picture: &[u8]) -> bool {
    closed_gop(&picture[..picture.len().min(1 << 14)]) == Some(true)
}
/// Whether a sync sample can be followed by decodable leading pictures (IDR / closed GOP): None when the codec has no such notion.
pub fn closed_sync(codec: &str, atoms: &[(String, Vec<u8>)], framing: Framing, head: &[u8]) -> Option<bool> {
    match codec {
        "h264" | "hevc" => {
            let hevc = codec == "hevc";
            let len_size = atom(atoms, if hevc { "hvcC" } else { "avcC" }).map_or(4, |c| (c.get(if hevc { 21 } else { 4 }).copied().unwrap_or(3) & 3) as usize + 1);
            let nals = if framing == Framing::AnnexB { annexb(head) } else { length_prefixed(head, len_size, false)? };
            nals.iter().filter_map(|n| n.first()).find_map(|b| if hevc { match b >> 1 & 63 { 19 | 20 => Some(true), 0..=31 => Some(false), _ => None } } else { match b & 31 { 5 => Some(true), 1..=4 => Some(false), _ => None } })
        }
        "mpeg2" | "mpeg1" => closed_gop(head),
        _ => None,
    }
}
/// First sync sample (decode order) whose leading pictures need the previous GOP: those that are shown before it but stored after it, unless it is an
/// IDR picture (Sony XAVC and AVCHD store decodable leading pictures after IDR). Only the first few candidates are read.
pub fn open_gop(t: &str, atoms: &[(String, Vec<u8>)], framing: Framing, s: &[Sample], read: impl Fn(&Sample) -> Vec<u8>) -> Option<u32> {
    let (mut k, mut checked, mut peeked) = (0, usize::MAX, 0);
    for i in 0..s.len() {
        if s[i].sync {
            k = i;
        } else if s[i].pts < s[k].pts && checked != k {
            checked = k;
            peeked += 1;
            if closed_sync(t, atoms, framing, &read(&s[k])) == Some(false) {
                return Some(k as u32);
            }
            if peeked >= 3 {
                return None;
            }
        }
    }
    None
}
pub struct ProRes { pub w: u32, pub h: u32, pub is444: bool, pub interlace: u8, pub prim: u16, pub trc: u16, pub mtx: u16, pub alpha: bool }
/// Frame header of an `icpf` frame (SMPTE RDD 36).
pub fn prores_header(d: &[u8]) -> Option<ProRes> {
    if d.get(4..8) != Some(b"icpf") || d.len() < 28 {
        return None;
    }
    let h = &d[8..];
    Some(ProRes { w: be16(h, 8) as u32, h: be16(h, 10) as u32, is444: h[12] >> 6 == 3, interlace: h[12] >> 2 & 3, prim: h[14] as u16, trc: h[15] as u16, mtx: h[16] as u16, alpha: h[17] & 15 != 0 })
}
#[derive(Clone, Debug, Default)]
pub struct Av1 { pub profile: u8, pub level: u8, pub tier: u8, pub siting: u8, pub high: bool, pub twelve: bool, pub bits: u8, pub chroma: u16, pub w: u32, pub h: u32, pub prim: u16, pub trc: u16, pub mtx: u16, pub full: bool, pub fps: Option<(u32, u32)> }
/// First sequence header OBU in low-overhead OBU data.
pub fn av1_sequence(d: &[u8]) -> Option<Av1> {
    let mut c = Cur::new(d);
    for _ in 0..16 {
        if c.left() == 0 {
            return None;
        }
        let h = c.u8();
        if h & 0x80 != 0 {
            return None;
        }
        if h & 4 != 0 {
            c.skip(1);
        }
        let mut n = c.left();
        if h & 2 != 0 {
            n = 0;
            for i in 0..8 {
                let b = c.u8();
                n |= ((b & 127) as usize) << (i * 7);
                if b & 128 == 0 {
                    break;
                }
            }
        }
        let body = c.take(n.min(c.left()));
        if h >> 3 & 15 == 1 {
            return av1_seq_body(body);
        }
    }
    None
}
fn av1_seq_body(d: &[u8]) -> Option<Av1> {
    let mut b = Bits::new(d);
    let mut s = Av1 { profile: b.u(3) as u8, bits: 8, chroma: 420, prim: 2, trc: 2, mtx: 2, ..Default::default() };
    b.u1();
    let reduced = b.u1();
    if reduced {
        s.level = b.u(5) as u8;
    } else {
        let mut decoder_model = false;
        let mut delay_len = 0;
        if b.u1() {
            let (n, t) = (b.u(32), b.u(32));
            s.fps = (n > 0 && t > 0).then_some((t, n));
            if b.u1() {
                b.ue();
            }
            decoder_model = b.u1();
            if decoder_model {
                delay_len = b.u(5) + 1;
                b.skip(32 + 10);
            }
        }
        let initial_delay = b.u1();
        for k in 0..b.u(5) + 1 {
            b.u(12);
            let level = b.u(5) as u8;
            let tier = level > 7 && b.u1();
            if k == 0 {
                (s.level, s.tier) = (level, tier as u8);
            }
            if decoder_model && b.u1() {
                b.skip(delay_len as usize * 2 + 1);
            }
            if initial_delay && b.u1() {
                b.u(4);
            }
        }
    }
    let (wb, hb) = (b.u(4) + 1, b.u(4) + 1);
    (s.w, s.h) = (b.u(wb) + 1, b.u(hb) + 1);
    if !reduced && b.u1() {
        b.u(7);
    }
    b.u(3);
    if !reduced {
        b.u(4);
        let order = b.u1();
        if order {
            b.u(2);
        }
        let screen = if b.u1() { 2 } else { b.u(1) };
        if screen > 0 && !b.u1() {
            b.u(1);
        }
        if order {
            b.u(3);
        }
    }
    b.u(3);
    // color_config
    let high = b.u1();
    s.high = high;
    if s.profile == 2 && high {
        s.twelve = b.u1();
        s.bits = if s.twelve { 12 } else { 10 };
    } else if high {
        s.bits = 10;
    }
    let mono = s.profile != 1 && b.u1();
    if b.u1() {
        (s.prim, s.trc, s.mtx) = (b.u(8) as u16, b.u(8) as u16, b.u(8) as u16);
    }
    if mono {
        s.full = b.u1();
        s.chroma = 400;
    } else if (s.prim, s.trc, s.mtx) == (1, 13, 0) {
        s.full = true;
        s.chroma = 444;
    } else {
        s.full = b.u1();
        s.chroma = match s.profile {
            0 => 420,
            1 => 444,
            _ if s.bits == 12 => if b.u1() { if b.u1() { 420 } else { 422 } } else { 444 },
            _ => 422,
        };
        if s.chroma == 420 {
            s.siting = b.u(2) as u8;
        }
    }
    (b.ok && s.w > 0).then_some(s)
}
/// The configuration that a file has of a stream of AV1, of its sequence header unit (AV1 Codec ISO Media File Format Binding 1.2.0, 2.3.3).
pub fn av1_config(sequence: &[u8]) -> Option<Vec<u8>> {
    let s = av1_sequence(sequence)?;
    let (mono, sx, sy) = (s.chroma == 400, s.chroma != 444, matches!(s.chroma, 400 | 420));
    let bits = s.tier << 7 | (s.high as u8) << 6 | (s.twelve as u8) << 5 | (mono as u8) << 4 | (sx as u8) << 3 | (sy as u8) << 2 | s.siting & 3;
    Some([&[0x81, s.profile << 5 | s.level & 31, bits, 0], sequence].concat())
}
fn apply_av1(v: &mut VideoDesc, s: &Av1) {
    (v.bit_depth, v.chroma) = (s.bits, s.chroma);
    v.profile = ["Main", "High", "Professional"].get(s.profile as usize).unwrap_or(&"").to_string();
    if v.coded_w == 0 || v.coded_h == 0 {
        (v.coded_w, v.coded_h) = (s.w, s.h);
    }
    fill_tags(&mut v.tags, s.prim, s.trc, s.mtx, Some(s.full));
}
/// (profile, bits, chroma, full range, color_space) of a VP9 key frame.
fn vp9_key_header(d: &[u8]) -> Option<(u32, u8, u16, bool, u32)> {
    let mut b = Bits::new(d);
    if b.u(2) != 2 {
        return None;
    }
    let profile = b.u(1) | b.u(1) << 1;
    if profile == 3 {
        b.u1();
    }
    // show_existing_frame, frame_type (0 = key), show_frame, error_resilient
    if b.u1() || b.u1() {
        return None;
    }
    b.u(2);
    if b.u(24) != 0x49_8342 {
        return None;
    }
    let bits = if profile >= 2 { if b.u1() { 12 } else { 10 } } else { 8 };
    let cs = b.u(3);
    let (mut full, mut chroma) = (true, 444);
    if cs != 7 {
        full = b.u1();
        chroma = if profile & 1 == 1 { match (b.u1(), b.u1()) { (true, true) => 420, (true, false) => 422, _ => 444 } } else { 420 };
    }
    b.ok.then_some((profile, bits, chroma, full, cs))
}
#[derive(Clone, Debug, Default)]
pub struct Mpeg2 { pub w: u32, pub h: u32, pub chroma: u16, pub progressive: bool, pub rate: Option<(u32, u32)>, pub aspect: u8, pub prim: u16, pub trc: u16, pub mtx: u16, pub tff: bool, pub profile: String, pub mpeg1: bool }
pub fn mpeg2_sequence(d: &[u8]) -> Option<Mpeg2> {
    let i = find(d, &[0, 0, 1, 0xb3])?;
    let h = d.get(i + 4..)?;
    if h.len() < 8 {
        return None;
    }
    const R: [(u32, u32); 9] = [(0, 1), (24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (50, 1), (60000, 1001), (60, 1)];
    let mut m = Mpeg2 { w: (h[0] as u32) << 4 | (h[1] as u32) >> 4, h: ((h[1] & 15) as u32) << 8 | h[2] as u32, chroma: 420, progressive: true, aspect: h[3] >> 4, mpeg1: true, prim: 2, trc: 2, mtx: 2, ..Default::default() };
    m.rate = R.get((h[3] & 15) as usize).copied().filter(|r| r.0 > 0);
    let mut at = 0;
    let win = &h[..h.len().min(4096)];
    while let Some(k) = win.get(at..).and_then(|s| find(s, &[0, 0, 1, 0xb5])) {
        let e = &win[at + k + 4..];
        at += k + 4;
        match e.first().map_or(0, |b| b >> 4) {
            1 if e.len() >= 6 => {
                let mut b = Bits::new(e);
                b.u(4);
                let (pl, prog, chroma, wx, hx) = (b.u(8), b.u1(), b.u(2), b.u(2), b.u(2));
                m.mpeg1 = false;
                m.progressive = prog;
                m.chroma = [420, 420, 422, 444][chroma as usize];
                m.w |= wx << 12;
                m.h |= hx << 12;
                b.skip(12 + 1 + 8 + 1);
                let (n, q) = (b.u(2), b.u(5));
                if let Some(r) = m.rate.as_mut() {
                    *r = (r.0 * (n + 1), r.1 * (q + 1));
                }
                m.profile = match pl >> 4 & 7 {
                    1 => "High",
                    2 => "Spatial",
                    3 => "SNR",
                    4 => "Main",
                    5 => "Simple",
                    _ if pl & 0x80 != 0 => "4:2:2",
                    _ => "",
                }
                .into();
            }
            2 if e.len() >= 5 => {
                let mut b = Bits::new(e);
                b.u(4);
                b.u(3);
                if b.u1() {
                    (m.prim, m.trc, m.mtx) = (b.u(8) as u16, b.u(8) as u16, b.u(8) as u16);
                }
            }
            8 if e.len() >= 4 => {
                // (a picture that is one field is the first of two)
                m.tff = if e[2] & 3 == 3 { e[3] & 0x80 != 0 } else { e[2] & 3 == 1 };
                break;
            }
            _ => {}
        }
    }
    (m.w > 0 && m.h > 0).then_some(m)
}
pub fn apply_mpeg2(v: &mut VideoDesc, m: &Mpeg2) {
    (v.bit_depth, v.chroma) = (8, m.chroma);
    // IMX codes 32 lines more than a movie says, above the picture (SMPTE ST 356)
    let above = m.h.saturating_sub(v.coded_h);
    let imx = m.w == 720 && (v.coded_h == 576 && m.h == 608 || (480..=486).contains(&v.coded_h) && m.h == 512);
    if imx {
        v.clap = Some([0., above as f64, 720., v.coded_h as f64]);
        v.coded_h = m.h;
    }
    if v.coded_w == 0 || v.coded_h == 0 {
        (v.coded_w, v.coded_h) = (m.w, m.h);
    }
    if !m.progressive {
        v.interlaced = true;
        v.top_field_first = m.tff;
    }
    if v.par == (1, 1) && v.coded_w > 0 && v.coded_h > 0 {
        let dar = match m.aspect {
            2 => Some((4u32, 3u32)),
            3 => Some((16, 9)),
            4 => Some((221, 100)),
            _ => None,
        };
        if let Some((a, b)) = dar.filter(|_| !m.mpeg1) {
            let (n, q) = (a as u64 * (m.h - if imx { above } else { 0 }) as u64, b as u64 * m.w as u64);
            let g = gcd(n, q);
            if g > 0 && !(0.98..1.02).contains(&(n as f64 / q as f64)) {
                v.par = ((n / g) as u32, (q / g) as u32);
            }
        }
    }
    v.profile = m.profile.clone();
    fill_tags(&mut v.tags, m.prim, m.trc, m.mtx, None);
}
pub fn gcd(a: u64, b: u64) -> u64 { if b == 0 { a } else { gcd(b, a % b) } }
/// What the first sample of CineForm says of itself (its tags: CODEC_TAG_* of the SDK's `Codec/codec.h`, github.com/gopro/cineform-sdk).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CineformHead {
    /// 1 = Y'CbCr 4:2:2, 3 = RGB 4:4:4, 4 = RGBA 4:4:4:4 (ENCODED_FORMAT).
    pub format: u16,
    pub channels: u16,
    /// Pictures coded together: 1, or 2 for a group.
    pub frames: u16,
    pub width: u16,
    pub height: u16,
    pub interlaced: bool,
    /// RGB at video levels.
    pub studio: bool,
}
/// The header tags of a CineForm sample, up to its first channel.
pub fn cineform_header(d: &[u8]) -> Option<CineformHead> {
    let tag = |i: usize| Some((i16::from_be_bytes([*d.get(i)?, *d.get(i + 1)?]), u16::from_be_bytes([*d.get(i + 2)?, *d.get(i + 3)?])));
    let (first, kind) = tag(0)?;
    // a picture alone (9) or the first of a group (2)
    if first != 1 || !matches!(kind, 2 | 9) {
        return None;
    }
    let mut h = CineformHead { format: 1, channels: 3, frames: 1, width: 0, height: 0, interlaced: false, studio: false };
    let mut flags = None;
    let mut i = 4;
    while i < d.len().min(4096) {
        let (t, v) = tag(i)?;
        i += 4;
        match t.unsigned_abs() {
            // the sizes of the channels follow their count
            2 => i += 4 * v as usize,
            4 if v == 0x1a4a => break,
            11 => h.frames = v,
            12 => h.channels = v,
            20 => h.width = v,
            21 => h.height = v,
            68 => flags = Some(v),
            84 => h.format = v,
            85 if v > 0 => h.height = h.height.min(v).max(1),
            91 => h.studio = v & 4 != 0,
            t if t & 0x4000 != 0 => i += 4 * v as usize,
            _ => {}
        }
    }
    // (a sample without flags has its lines in two fields: `ParseSampleHeader` of the SDK)
    h.interlaced = flags.is_none_or(|f| f & 1 == 0);
    (h.width > 0 && h.height > 0).then_some(h)
}
/// Depth, sampling, alpha and range of CineForm as its first sample says.
pub fn apply_cineform(v: &mut VideoDesc, c: &CineformHead) {
    let rgb = matches!(c.format, 3 | 4);
    (v.bit_depth, v.chroma) = if rgb { (12, 0) } else { (10, 422) };
    v.alpha = c.format == 4 && c.channels == 4;
    v.interlaced |= c.interlaced;
    if rgb {
        v.tags.full_range = !c.studio;
        v.tags.matrix = 0;
    }
    let kind = match (c.format, c.channels) {
        (3, _) | (4, 3) => "RGB 4:4:4",
        (4, _) => "RGBA 4:4:4:4",
        (2, _) => "RAW",
        _ => "4:2:2",
    };
    v.profile = format!("CineForm {kind}{}", if c.frames == 2 { ", groups of two pictures" } else { "" });
}
/// (bit depth, chroma, interlaced, width, height, is DNxHR).
pub fn dnx_header(d: &[u8]) -> Option<(u8, u16, bool, u32, u32, bool)> {
    // header size, then 1 = DNxHD, 2 = DNxHD 4:4:4, 3 = DNxHR, 4 = DNxHD with alpha
    if d.len() < 0x40 || !(0x280..=0x2170).contains(&be32(d, 0)) || !(1..=4).contains(&d[4]) {
        return None;
    }
    let (h, w) = (be16(d, 0x18) as u32, be16(d, 0x1a) as u32);
    let cid = be32(d, 0x28);
    let bits = match d[0x21] >> 5 {
        2 => 10,
        3 => 12,
        _ => 8,
    };
    // (SSC of coding control B, SMPTE ST 2019-1:2016 7.2.5)
    let chroma = if matches!(cid, 1256 | 1270) { 444 } else if d[4] >= 3 && d[0x2c] >> 5 & 3 == 1 { 420 } else { 422 };
    Some((bits, chroma, d[5] & 2 != 0, w, h, (1270..=1274).contains(&cid)))
}
/// What a picture of DV says it is: how QuickTime calls it, its size, its colours, whether it has fields, the upper one first.
pub struct Dv {
    pub fourcc: [u8; 4],
    pub w: u32,
    pub h: u32,
    pub chroma: u16,
    pub fields: Option<bool>,
    /// As wide as a pixel is high: of 4:3, or of 16:9 where it says so, or is of more than 576 lines.
    pub par: (u32, u32),
    /// The time code of the picture, in frames, and whether it drops some; none is said: None.
    pub timecode: Option<(i64, bool)>,
}
/// IEC 61834-2 and -4, SMPTE 314M, 370M: a picture is sequences of blocks of 80 bytes, of which the first three say what the block is (the section is in
/// the three highest bits). A sequence begins with a block of the header, two of subcodes and three of auxiliary data of the picture (VAUX); each of those
/// three has fifteen packs of five bytes, whose first one says which pack it is.
pub fn dv_header(d: &[u8]) -> Option<Dv> {
    const BLOCK: usize = 80;
    let block = |n: usize| d.get(n * BLOCK..(n + 1) * BLOCK);
    let section = |n: usize| block(n).map(|b| b[0] >> 5);
    if [0, 1, 5].map(section) != [Some(0), Some(1), Some(2)] {
        return None;
    }
    let head = block(0)?;
    // DSF: twelve sequences a picture, of 50 fields a second; APT: 0 is IEC 61834, 1 SMPTE 314M
    let (fifty, professional) = (head[3] >> 7 == 1, head[4] & 7 == 1);
    // the pack VAUX SOURCE (60h): STYPE is in the five lowest bits of its fourth byte
    let packs = (3..6).filter_map(block).flat_map(|b| b[3..78].as_chunks::<5>().0);
    let stype = packs.clone().filter(|p| p[0] == 0x60).map(|p| p[3] & 0x1f).next().unwrap_or(0);
    // VAUX SOURCE CONTROL (61h): DISP is in the three lowest bits of its third byte; 2 is 16:9 (what `ffmpeg -c:v dvvideo -aspect` writes of each shape was looked at: 0 and 2), and 7
    // in DV of IEC 61834
    let disp = packs.filter(|p| p[0] == 0x61).map(|p| p[2] & 7).next().unwrap_or(0);
    let wide = disp == 2 || disp == 7 && !professional;
    // the subcodes: six of eight bytes in each of two blocks, three that say what they are and a pack; TIME CODE (13h) has frames, seconds, minutes and hours in digits
    let two = |b: u8, most: u8| ((b >> 4 & most) as i64) * 10 + (b & 15) as i64;
    let code = |p: &[u8]| -> Option<(i64, bool)> {
        let fps = if fifty { 25 } else { 30 };
        let [f, s, m, h] = [two(p[1], 3), two(p[2], 7), two(p[3], 7), two(p[4], 3)];
        let drop = !fifty && p[1] & 0x40 != 0;
        let all = (h * 3600 + m * 60 + s) * fps + f;
        let minutes = h * 60 + m;
        (f < fps && s < 60 && m < 60 && h < 24).then(|| (if drop { all - 2 * (minutes - minutes / 10) } else { all }, drop))
    };
    let timecode = (1..3).filter_map(block).flat_map(|b| b[3..51].as_chunks::<8>().0).filter(|p| p[3] == 0x13).find_map(|p| code(&p[3..]));
    let (fourcc, w, h, chroma, fields) = match (stype, fifty) {
        // 370M: 1080 lines, 720 lines
        (0x14, false) => (b"dvh6", 1280, 1080, 422, Some(true)),
        (0x14, true) => (b"dvh5", 1440, 1080, 422, Some(true)),
        (0x18, false) => (b"dvhp", 960, 720, 422, None),
        (0x18, true) => (b"dvhq", 960, 720, 422, None),
        // 314M: 50 Mb/s
        (4, false) => (b"dv5n", 720, 480, 422, Some(false)),
        (4, true) => (b"dv5p", 720, 576, 422, Some(false)),
        // 25 Mb/s: 4:1:1, but DV of 625 lines, which is 4:2:0
        (_, false) => (b"dvc ", 720, 480, 411, Some(false)),
        (_, true) if professional => (b"dvpp", 720, 576, 411, Some(false)),
        _ => (b"dvcp", 720, 576, 420, Some(false)),
    };
    let par = match (h, wide) {
        (480, false) => (8, 9),
        (480, true) => (32, 27),
        (576, false) => (16, 15),
        (576, true) => (64, 45),
        (1080, _) if w == 1280 => (3, 2),
        _ => (4, 3),
    };
    Some(Dv { fourcc: *fourcc, w, h, chroma, fields, par, timecode })
}
/// (bits, chroma, width, height) of a baseline/progressive JPEG.
pub fn jpeg_header(d: &[u8]) -> Option<(u8, u16, u32, u32)> {
    let mut i = find(d, &[0xff, 0xd8])? + 2;
    for _ in 0..256 {
        while d.get(i) == Some(&0xff) && d.get(i + 1) == Some(&0xff) {
            i += 1;
        }
        if d.get(i)? != &0xff {
            return None;
        }
        let m = *d.get(i + 1)?;
        let n = be16(d, i + 2) as usize;
        if matches!(m, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            let s = d.get(i + 4..)?;
            let comps = *s.get(5)?;
            let f = |i: usize| s.get(7 + i * 3).map_or((1, 1), |v| ((v >> 4).max(1), (v & 15).max(1)));
            let ((yh, yv), (ch, cv)) = (f(0), f(1));
            let chroma = if comps < 3 { 400 } else if comps == 4 { 0 } else { match (yh / ch, yv / cv) { (2.., 2..) => 420, (2.., _) => 422, _ => 444 } };
            return Some((*s.first()?, chroma, be16(s, 3) as u32, be16(s, 1) as u32));
        }
        if n < 2 {
            return None;
        }
        i += 2 + n;
    }
    None
}

// ------------------------------------------------------------------ audio
pub struct Esds<'a> { pub oti: u8, pub dsi: &'a [u8] }
fn desc_len(c: &mut Cur) -> usize {
    let mut n = 0usize;
    for _ in 0..4 {
        let b = c.u8();
        n = n << 7 | (b & 127) as usize;
        if b & 128 == 0 {
            break;
        }
    }
    n
}
/// ES descriptor (esds payload without version/flags).
/// The configuration of AAC in the descriptor that MP4 has of it.
pub fn aac_config(d: &[u8]) -> Option<Vec<u8>> {
    let d = if d.len() > 4 && d[..4] == [0; 4] && d[4] == 3 { &d[4..] } else { d };
    esds(d).map(|e| e.dsi.to_vec()).filter(|c| c.len() >= 2)
}
pub fn esds(d: &[u8]) -> Option<Esds<'_>> {
    let mut c = Cur::new(d);
    if c.u8() == 3 {
        desc_len(&mut c);
        c.skip(2);
        let f = c.u8();
        c.skip(if f & 0x80 != 0 { 2 } else { 0 });
        if f & 0x40 != 0 {
            let n = c.u8();
            c.skip(n as usize);
        }
        c.skip(if f & 0x20 != 0 { 2 } else { 0 });
    } else {
        c = Cur::new(d);
        c.skip(2);
    }
    if c.u8() != 4 {
        return None;
    }
    desc_len(&mut c);
    let oti = c.u8();
    c.skip(12);
    if !c.ok {
        return None;
    }
    let mut dsi: &[u8] = &[];
    if c.u8() == 5 {
        let n = desc_len(&mut c);
        dsi = c.take(n.min(c.left()));
    }
    Some(Esds { oti, dsi })
}
pub const AAC_RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
#[derive(Clone, Debug, Default)]
pub struct Asc { pub aot: u8, pub rate: u32, pub out_rate: u32, pub ch_cfg: u8, pub channels: u32, pub frame: u32, pub sbr: bool, pub ps: bool }
pub fn asc(d: &[u8]) -> Option<Asc> {
    let mut b = Bits::new(d);
    fn aot(b: &mut Bits) -> u8 { match b.u(5) { 31 => 32 + b.u(6) as u8, v => v as u8 } }
    fn rate(b: &mut Bits) -> u32 { match b.u(4) { 15 => b.u(24), i => AAC_RATES.get(i as usize).copied().unwrap_or(0) } }
    let mut a = Asc { aot: aot(&mut b), ..Default::default() };
    a.rate = rate(&mut b);
    a.out_rate = a.rate;
    a.ch_cfg = b.u(4) as u8;
    if a.aot == 5 || a.aot == 29 {
        a.sbr = true;
        a.ps = a.aot == 29;
        a.out_rate = rate(&mut b);
        a.aot = aot(&mut b);
    }
    a.frame = match a.aot {
        1..=4 | 6 | 7 | 17 | 19..=22 => if b.u1() { 960 } else { 1024 },
        23 | 39 => if b.u1() { 480 } else { 512 },
        _ => 1024,
    };
    if !b.ok || a.rate == 0 {
        return None;
    }
    a.channels = match a.ch_cfg {
        1..=6 => a.ch_cfg as u32,
        7 | 12 | 14 => 8,
        11 => 7,
        13 => 24,
        _ => 0,
    };
    if a.ch_cfg == 0 && matches!(a.aot, 1..=4) {
        // program config element
        if b.u1() {
            b.u(14);
        }
        b.u1();
        a.channels = pce_channels(&mut b);
    }
    // backward compatible SBR signalling at the end
    if !a.sbr && a.ch_cfg != 0 && b.left() >= 16 {
        let mut k = b.clone();
        if k.u1() {
            k.u(14);
        }
        k.u1();
        if k.left() >= 16 && k.u(11) == 0x2b7 && aot(&mut k) == 5 && k.u1() {
            a.sbr = true;
            a.out_rate = rate(&mut k);
            a.ps = k.left() >= 12 && k.u(11) == 0x548 && k.u1();
        }
    }
    Some(a)
}
fn pce_channels(b: &mut Bits) -> u32 {
    b.skip(4 + 2 + 4);
    let (f, s, k, l, d, c) = (b.u(4), b.u(4), b.u(4), b.u(2), b.u(3), b.u(4));
    let _ = (d, c);
    for n in [4, 4] {
        if b.u1() {
            b.u(n);
        }
    }
    if b.u1() {
        b.u(3);
    }
    let mut ch = l;
    for _ in 0..f + s + k {
        ch += if b.u1() { 2 } else { 1 };
        b.u(4);
    }
    if b.ok { ch } else { 0 }
}
/// Resolves codec, PCM layout and codec configuration of a sound sample entry.
pub fn describe_audio(o: &mut Desc, a: &mut AudioDesc, es: Option<&[u8]>, enda: Option<bool>, lpcm: Option<u32>, (_spp, _bpp, bpf): (u32, u32, u32), _comp: i16, ts: i64) {
    let f = o.fourcc;
    o.codec = match &f {
        [b'm', b's', 0, x] => match x {
            0x11 => "adpcm_ima_wav",
            0x02 => "adpcm_ms",
            0x55 => "mp3",
            0x50 => "mp2",
            0x01 => "pcm",
            _ => "",
        }
        .into(),
        _ => audio_codec_of(&f).map(String::from).unwrap_or_else(|| fcc(&f).trim().to_ascii_lowercase()),
    };
    let (le, bits) = (enda == Some(true), a.bits);
    (a.signed, a.frames_per_packet) = (true, 1);
    let mut pcm = |bits: u32, float: bool, be: bool, signed: bool| {
        (a.bits, a.float, a.big_endian, a.signed) = (bits, float, be, signed);
        a.bytes_per_frame = a.channels.saturating_mul(bits.div_ceil(8));
    };
    match &f {
        b"sowt" => pcm(if bits == 0 { 16 } else { bits.clamp(8, 32) }, false, false, true),
        b"twos" => pcm(if bits == 0 { 16 } else { bits.clamp(8, 32) }, false, true, true),
        b"raw " | b"NONE" | b"none" => pcm(bits.clamp(8, 32), false, true, bits > 8),
        b"in24" => pcm(24, false, !le, true),
        b"in32" => pcm(32, false, !le, true),
        b"fl32" => pcm(32, true, !le, true),
        b"fl64" => pcm(64, true, !le, true),
        b"42ni" => pcm(24, false, false, true),
        b"23ni" => pcm(32, false, false, true),
        b"23lf" => pcm(32, true, false, true),
        b"46lf" => pcm(64, true, false, true),
        [b'm', b's', 0, 1] => pcm(bits.max(8), false, false, bits > 8),
        b"ipcm" => pcm(bits.max(8), false, !le, true),
        b"fpcm" => pcm(bits.max(32), true, !le, true),
        b"lpcm" => {
            let fl = lpcm.unwrap_or(4 | 2);
            pcm(bits.max(8), fl & 1 != 0, fl & 2 != 0, fl & 4 != 0 || fl & 1 != 0);
            if bpf > 0 && bpf < 1 << 16 {
                a.bytes_per_frame = bpf;
            }
        }
        b"ulaw" | b"alaw" | b"ULAW" | b"ALAW" => (a.bits, a.bytes_per_frame) = (16, a.channels),
        _ => {}
    }
    if o.codec == "pcm" && f != *b"lpcm" && bpf > 0 && a.channels > 0 && bpf == a.channels * a.bits.div_ceil(8) {
        a.bytes_per_frame = bpf;
    }
    if let Some(e) = es.and_then(|e| esds(e).map(|x| (x, e))) {
        let (x, raw) = e;
        match x.oti {
            0x40 | 0x66..=0x68 => o.codec = "aac".into(),
            0x69 | 0x6b => o.codec = "mp3".into(),
            0xa5 => o.codec = "ac3".into(),
            0xa6 => o.codec = "eac3".into(),
            0xa9..=0xac => o.codec = "dts".into(),
            0xad => o.codec = "opus".into(),
            0xc1 => o.codec = "flac".into(),
            0xdd => o.codec = "vorbis".into(),
            _ => {}
        }
        if o.codec == "aac" {
            a.cookie = raw.to_vec();
            (a.bits, a.frames_per_packet, a.bytes_per_frame) = (0, 1024, 0);
            if let Some(s) = asc(x.dsi) {
                // (Extended HE AAC: audio object type 42 of ISO/IEC 14496-3 is MPEG-D USAC)
                if s.aot == 42 {
                    o.codec = "usac".into();
                }
                let implicit = !s.sbr && s.rate <= 24000 && ts == s.rate as i64 * 2;
                let (sbr, rate) = (s.sbr || implicit, if implicit { s.rate * 2 } else { s.out_rate });
                if rate > 0 {
                    a.sample_rate = rate as f64;
                }
                if s.channels > 0 {
                    a.channels = if s.ps && s.channels == 1 { 2 } else { s.channels };
                }
                a.frames_per_packet = s.frame * if sbr && rate >= s.rate * 2 { 2 } else { 1 };
                a.layout_tag = aac_layout(s.ch_cfg, a.channels);
            }
        }
    }
    match o.codec.as_str() {
        "alac" => {
            // the inner 'alac' box: version/flags + ALACSpecificConfig
            if let Some(c) = o.atoms.iter().find(|x| x.0 == "alac").map(|x| x.1.as_slice()) {
                let c = if c.len() >= 28 { &c[4..] } else { c };
                a.cookie = c.to_vec();
                if c.len() >= 24 {
                    a.frames_per_packet = be32(c, 0);
                    a.bits = c[5] as u32;
                    if c[9] > 0 {
                        a.channels = c[9] as u32;
                    }
                    if be32(c, 20) > 0 {
                        a.sample_rate = be32(c, 20) as f64;
                    }
                }
            }
            a.bytes_per_frame = 0;
        }
        "mp3" => (a.frames_per_packet, a.bits, a.bytes_per_frame) = (if a.sample_rate < 32000. { 576 } else { 1152 }, 0, 0),
        "mp2" => (a.frames_per_packet, a.bits, a.bytes_per_frame) = (1152, 0, 0),
        "ac3" | "eac3" => {
            (a.frames_per_packet, a.bits, a.bytes_per_frame) = (1536, 0, 0);
            if let Some(d) = o.atoms.iter().find(|x| x.0 == "dac3" || x.0 == "dec3") {
                let mut b = Bits::new(&d.1);
                let eac = d.0 == "dec3";
                if eac {
                    b.u(13);
                    b.u(3);
                }
                let fs = b.u(2);
                b.u(5);
                if eac {
                    b.u(5);
                } else {
                    b.u(3);
                }
                let (acmod, lfe) = (b.u(3), b.u(1));
                if b.ok {
                    a.channels = [2, 1, 2, 3, 3, 4, 4, 5][acmod as usize & 7] + lfe;
                    if fs < 3 {
                        a.sample_rate = [48000., 44100., 32000.][fs as usize];
                    }
                }
            }
        }
        "opus" => {
            (a.sample_rate, a.frames_per_packet, a.bits, a.bytes_per_frame) = (48000., 960, 0, 0);
            if let Some(d) = o.atoms.iter().find(|x| x.0 == "dOps").map(|x| x.1.as_slice()) {
                a.cookie = d.to_vec();
                if d.len() > 1 && d[1] > 0 {
                    a.channels = d[1] as u32;
                }
            }
        }
        "flac" => {
            if let Some(d) = o.atoms.iter().find(|x| x.0 == "dfLa").map(|x| x.1.as_slice()) {
                a.cookie = d.to_vec();
                // version/flags, METADATA_BLOCK_HEADER, STREAMINFO
                let mut b = Bits::new(d.get(8..).unwrap_or(&[]));
                b.u(16);
                a.frames_per_packet = b.u(16);
                b.skip(48);
                let (r, c, bits) = (b.u(20), b.u(3) + 1, b.u(5) + 1);
                if b.ok && r > 0 {
                    (a.sample_rate, a.channels, a.bits) = (r as f64, c, bits);
                }
            }
            a.bytes_per_frame = 0;
        }
        _ => {}
    }
}
/// CoreAudio layout tag for an MPEG-4 channel configuration.
fn aac_layout(cfg: u8, ch: u32) -> u32 {
    match cfg {
        1 => 100 << 16 | 1,
        2 => 101 << 16 | 2,
        3 => 113 << 16 | 3,
        4 => 116 << 16 | 4,
        5 => 120 << 16 | 5,
        6 => 124 << 16 | 6,
        7 => 127 << 16 | 8,
        11 => 142 << 16 | 7,
        12 => 143 << 16 | 8,
        _ => match ch {
            1 => 100 << 16 | 1,
            2 => 101 << 16 | 2,
            _ => 0,
        },
    }
}
/// (bytes, frames) per packet for formats whose stsz counts frames instead of packets.
pub fn cbr_layout(codec: &str, f: &[u8; 4], a: &AudioDesc, (spp, bpp, bpf): (u32, u32, u32), ver: u16) -> Option<(u32, u32)> {
    match codec {
        "pcm" | "mulaw" | "alaw" => (a.bytes_per_frame > 0).then_some((a.bytes_per_frame, 1)),
        "ima4" => Some((34 * a.channels.max(1), 64)),
        "aac" | "usac" | "alac" | "opus" | "flac" => None,
        _ if ver == 1 && spp > 1 && bpf > 0 && !matches!(f, b"mp4a" | b"ac-3" | b"ec-3") => Some((bpf.max(bpp), spp)),
        _ => None,
    }
}

/// What the parameters of FFV1 say (RFC 9043 4.2): depth, how colours are cut, transparency. They are in its configuration record (version 3), or in its first
/// frame.
pub fn apply_ffv1(v: &mut VideoDesc, record: Option<&[u8]>, first: &[u8]) {
    let p = match record {
        Some(r) => pn_ffv1::configuration(r).ok(),
        None => pn_ffv1::key_frame_parameters(first).ok().flatten(),
    };
    let Some(p) = p else { return };
    v.bit_depth = p.bits as u8;
    v.chroma = match (p.colorspace, p.chroma_planes, p.log2_h, p.log2_v) {
        (1, ..) => 0,
        (_, false, ..) => 400,
        (_, _, 1, 1) => 420,
        (_, _, 1, 0) => 422,
        (_, _, 0, 1) => 440,
        (_, _, 2, 2) => 410,
        (_, _, 2, 0) => 411,
        _ => 444,
    };
    v.alpha = p.extra_plane;
}

/// What the main header of a JPEG 2000 codestream says (T.800 A.5.1 SIZ, A.6.1 COD; T.814 A.3 CAP).
#[derive(Debug, PartialEq)]
pub struct J2k {
    pub rsiz: u16,
    pub width: u32,
    pub height: u32,
    /// (bits, signed, dx, dy) of every component.
    pub comps: Vec<(u8, bool, u8, u8)>,
    pub mct: bool,
    pub reversible: bool,
    pub ht: bool,
}
pub fn j2k_header(h: &[u8]) -> Option<J2k> {
    // (a JP2 or JPH file: the codestream is in its jp2c box)
    let h = if h.starts_with(&[0, 0, 0, 12, b'j', b'P']) { &h[h.windows(4).position(|w| w == b"jp2c")? + 4..] } else { h };
    if !h.starts_with(&[0xff, 0x4f, 0xff, 0x51]) {
        return None;
    }
    let len = be16(h, 4) as usize;
    let n = be16(h, 40) as usize;
    if len < 38 + 3 * n || h.len() < 4 + len {
        return None;
    }
    let comps = (0..n).map(|i| { let c = &h[42 + 3 * i..]; ((c[0] & 0x7f) + 1, c[0] & 0x80 != 0, c[1], c[2]) }).collect();
    let mut j = J2k { rsiz: be16(h, 6), width: be32(h, 8).saturating_sub(be32(h, 16)), height: be32(h, 12).saturating_sub(be32(h, 20)), comps, mct: false, reversible: false, ht: false };
    let mut at = 4 + len;
    while at + 4 <= h.len() {
        let (m, l) = (be16(h, at), be16(h, at + 2) as usize);
        match m {
            0xff52 if at + 13 <= h.len() => {
                j.mct = h[at + 8] == 1;
                j.ht = j.ht || h[at + 12] & 0x40 != 0;
                j.reversible = h.get(at + 13) == Some(&1);
            }
            0xff50 => j.ht = true,
            0xff90 | 0xff93 | 0xffd9 => break,
            _ => {}
        }
        at += 2 + l;
    }
    j.ht |= j.rsiz & 0x4000 != 0;
    Some(j)
}
fn apply_j2k(v: &mut VideoDesc, j: &J2k) {
    let Some(&(bits, _, _, _)) = j.comps.first() else { return };
    v.bit_depth = bits;
    if let Some(&(_, _, dx, dy)) = j.comps.get(1).filter(|_| j.comps.len() >= 3) {
        match (dx, dy) {
            (2, 2) => v.chroma = 420,
            (2, 1) => v.chroma = 422,
            // (three components of one size: RGB after the transform; what the container said otherwise)
            _ if j.mct => v.chroma = 0,
            _ => {}
        }
    }
    v.alpha |= j.comps.len() == 4;
    let kind = if j.ht { "HTJ2K" } else { "JPEG 2000" };
    let profile = match j.rsiz & !0x4000 {
        3 => ", Cinema 2K",
        4 => ", Cinema 4K",
        0x0100..=0x03ff => ", Broadcast",
        0x0400..=0x09ff => ", IMF",
        _ => "",
    };
    v.profile = format!("{kind}{}{profile}", if j.reversible { ", reversible" } else { "" });
    // the profiles of cinema are of X'Y'Z' (SMPTE ST 428-1: primaries 10 and transfer 17 of H.273) where the container says nothing of the colours;
    // what it says is read as it says
    if (3..=7).contains(&(j.rsiz & !0x4000)) && unset(v.tags.primaries) && unset(v.tags.transfer) {
        fill_tags(&mut v.tags, 10, 17, 0, Some(true));
    }
    // XYZ has the curve of ST 428-1 where nothing says another one
    if v.tags.primaries == 10 && unset(v.tags.transfer) {
        v.tags.transfer = 17;
    }
}
