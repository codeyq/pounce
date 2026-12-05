//! Matroska / WebM. There is no global sample table: cluster positions come from hopping over cluster headers, block headers are then read in
//! parallel (payload is never touched).
use crate::bytes::*;
use crate::*;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// More than a day of picture and eight tracks of sound; a file with more is refused, never cut short.
const MAX_BLOCKS: usize = 40_000_000;
/// Block headers with lacing: 255 sizes.
const MAX_LACING: usize = 1 << 17;

// ------------------------------------------------------------------ EBML
/// (value, length); `keep` leaves the length marker in (element IDs).
fn vint(b: &[u8], keep: bool) -> Option<(u64, usize)> {
    let f = *b.first()?;
    let n = f.leading_zeros() as usize + 1;
    if n > 8 || b.len() < n {
        return None;
    }
    let mut v = if keep { f as u64 } else { (f as u64) & (0x7f >> (n - 1)) };
    for x in &b[1..n] {
        v = v << 8 | *x as u64;
    }
    // all ones = unknown size
    if !keep && v == (1u64 << (7 * n)) - 1 {
        v = u64::MAX;
    }
    Some((v, n))
}
#[derive(Copy, Clone, Debug)]
struct El {
    id: u32,
    /// Payload position and size (u64::MAX = unknown).
    at: u64,
    len: u64,
}
impl El {
    fn end(&self) -> u64 { self.at.saturating_add(self.len) }
}
fn el(b: &[u8], pos: u64) -> Option<El> {
    let (id, n) = vint(b, true)?;
    let (len, k) = vint(b.get(n..)?, false)?;
    (n <= 4).then_some(El { id: id as u32, at: pos + (n + k) as u64, len })
}
fn el_at(r: &mut Peek, pos: u64) -> Option<El> { el(r.get(pos, 12), pos) }
/// Children of an in-memory master element.
struct Kids<'a>(&'a [u8]);
impl<'a> Iterator for Kids<'a> {
    type Item = (u32, &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        let e = el(self.0, 0)?;
        let a = e.at as usize;
        let b = e.len.min((self.0.len() - a) as u64) as usize + a;
        let v = &self.0[a..b];
        self.0 = &self.0[b..];
        Some((e.id, v))
    }
}
fn kid(d: &[u8], id: u32) -> Option<&[u8]> { Kids(d).find(|k| k.0 == id).map(|k| k.1) }
/// Children of an element, for `texts`.
pub(crate) fn kids(d: &[u8]) -> impl Iterator<Item = (u32, &[u8])> { Kids(d) }
pub(crate) fn number(b: &[u8]) -> u64 { uint(b) }
fn uint(b: &[u8]) -> u64 { b.iter().take(8).fold(0, |a, x| a << 8 | *x as u64) }
fn float(b: &[u8]) -> f64 {
    match b.len() {
        4 => f32::from_bits(be32(b, 0)) as f64,
        8 => f64::from_bits(be64(b, 0)),
        _ => 0.,
    }
}
fn ku(d: &[u8], id: u32) -> Option<u64> { kid(d, id).map(uint) }
fn kf(d: &[u8], id: u32) -> Option<f64> { kid(d, id).map(float).filter(|v| v.is_finite()) }
fn ks(d: &[u8], id: u32) -> String { kid(d, id).map(|b| text(&b[..b.len().min(4096)])).unwrap_or_default() }

// ------------------------------------------------------------------ tracks
struct Trk {
    num: u64,
    t: Track,
    /// Nominal frame duration in ns, 0 = unknown.
    default_dur: u64,
    delay: i64,
    encoded: bool,
    blocks: Vec<Blk>,
}
/// One frame: file position, size, pts in ns, duration in ns (0 = unknown), keyframe, ns at its end that are not heard.
#[derive(Copy, Clone)]
struct Blk { at: u64, size: u32, pts: i64, dur: i64, key: bool, pad: i64, lead: Option<[u8; 2]> }

pub fn make_esds(asc: &[u8]) -> Vec<u8> {
    let n = asc.len().min(64) as u8;
    let mut o = vec![3, 25 + n - 2, 0, 0, 0, 4, 15 + n, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, n];
    o.extend_from_slice(&asc[..n as usize]);
    o.extend_from_slice(&[6, 1, 2]);
    o
}
fn entry(d: &[u8], id: u32) -> Option<Trk> {
    let num = ku(d, 0xd7)?;
    let ty = ku(d, 0x83)?;
    let codec_id = ks(d, 0x86);
    let private = kid(d, 0x63a2).unwrap_or(&[]);
    let private = &private[..private.len().min(1 << 20)];
    let mut t = Track { id, kind: match ty { 1 => Kind::Video, 2 => Kind::Audio, _ => Kind::Other }, fourcc: *b"mkv ", codec: String::new(), timescale: 1_000_000_000, samples: Arc::new(vec![]), atoms: vec![], framing: Framing::Raw, video: None, audio: None, language: [0x22b59d, 0x22b59c].into_iter().map(|id| ks(d, id)).find(|l| !l.is_empty()).unwrap_or_else(|| "eng".into()), start: Time::ZERO, duration: Time::ZERO, timecode: None, meta_head: vec![], open_gop: None, desc_runs: vec![], joins: vec![], nominal_rate: None, ts: None };
    let default_dur = ku(d, 0x23e383).unwrap_or(0).min(1 << 50);
    // content encodings (header stripping, compression) change the stored bytes
    let encoded = kid(d, 0x6d80).is_some();
    if ty == 1 {
        let v = kid(d, 0xe0).unwrap_or(&[]);
        let dim = |id| ku(v, id).unwrap_or(0).min(65536) as u32;
        let mut o = VideoDesc { coded_w: dim(0xb0), coded_h: dim(0xba), par: (1, 1), bit_depth: 8, chroma: 420, ..Default::default() };
        let (cb, ct, cl, cr) = (dim(0x54aa), dim(0x54bb), dim(0x54cc), dim(0x54dd));
        if cb + ct + cl + cr > 0 && cl + cr < o.coded_w && ct + cb < o.coded_h {
            o.clap = Some([cl as f64, ct as f64, (o.coded_w - cl - cr) as f64, (o.coded_h - ct - cb) as f64]);
        }
        let (dw, dh) = (dim(0x54b0) as u64, dim(0x54ba) as u64);
        let (pw, ph) = o.clap.map_or((o.coded_w as u64, o.coded_h as u64), |c| (c[2] as u64, c[3] as u64));
        if dw > 0 && dh > 0 && pw > 0 && ph > 0 && matches!(ku(v, 0x54b2).unwrap_or(0), 0 | 3) {
            let (a, b) = (dw * ph, dh * pw);
            let g = codec::gcd(a, b).max(1);
            if (a / g, b / g) != (1, 1) && a / g < 1 << 16 && b / g < 1 << 16 {
                o.par = ((a / g) as u32, (b / g) as u32);
            }
        }
        if ku(v, 0x9a) == Some(1) {
            o.interlaced = true;
            o.top_field_first = !matches!(ku(v, 0x9d), Some(6 | 9));
        }
        o.alpha = ku(v, 0x53c0) == Some(1);
        let kind = kid(v, 0x7670).and_then(|p| ku(p, 0x7671)).unwrap_or(0);
        if let Some(p) = kid(v, 0x7670).filter(|_| kind == 0) {
            let roll = kf(p, 0x7675).unwrap_or(0.);
            // pose roll is counter-clockwise
            o.rotation = ((-roll / 90.).round() as i64).rem_euclid(4) as u16 * 90;
        }
        let p = kid(v, 0x7670).unwrap_or(&[]);
        let pose = [0x7673, 0x7674, 0x7675].map(|id| kf(p, id).unwrap_or(0.));
        if let Some(s) = crate::around::matroska(kind, kid(p, 0x7672).unwrap_or(&[]), pose, ku(v, 0x53b8).unwrap_or(0)) {
            o.projection = s
        }
        if let Some(c) = kid(v, 0x55b0) {
            let g = |id| ku(c, id).unwrap_or(2).min(255) as u16;
            (o.tags.matrix, o.tags.transfer, o.tags.primaries) = (g(0x55b1), g(0x55ba), g(0x55bb));
            o.tags.full_range = ku(c, 0x55b9) == Some(2);
            o.range_said = ku(c, 0x55b9).is_some_and(|r| r > 0);
            o.tags.max_cll = ku(c, 0x55bc).unwrap_or(0).min(1 << 20) as f32;
            o.tags.max_fall = ku(c, 0x55bd).unwrap_or(0).min(1 << 20) as f32;
            if let Some(md) = kid(c, 0x55d0) {
                o.tags.master_max = kf(md, 0x55d9).unwrap_or(0.) as f32;
                o.tags.master_min = kf(md, 0x55da).unwrap_or(0.) as f32;
            }
        }
        let range = o.tags.full_range;
        let (f, name): ([u8; 4], Option<&str>) = match codec_id.as_str() {
            "V_MPEG4/ISO/AVC" => (*b"avc1", Some("avcC")),
            "V_MPEGH/ISO/HEVC" => (*b"hvc1", Some("hvcC")),
            "V_MPEGI/ISO/VVC" => (*b"vvc1", Some("vvcC")),
            "V_AV1" => (*b"av01", Some("av1C")),
            "V_VP9" => (*b"vp09", None),
            "V_VP8" => (*b"vp08", None),
            "V_PRORES" => (private.first_chunk().copied().unwrap_or(*b"apcn"), None),
            "V_MJPEG" => (*b"jpeg", None),
            "V_MPEG2" => (*b"mp2v", None),
            "V_MPEG1" => (*b"mp1v", None),
            "V_MPEG4/ISO/ASP" | "V_MPEG4/ISO/SP" | "V_MPEG4/ISO/AP" => (*b"mp4v", None),
            // (the configuration record of version 3, kept as ISO BMFF keeps it: RFC 9043 4.3.3)
            "V_FFV1" => (*b"FFV1", Some("glbl")),
            "V_THEORA" => (*b"theo", None),
            "V_MS/VFW/FOURCC" => (private.get(16..20).and_then(|s| s.first_chunk()).copied().unwrap_or(*b"mkv "), None),
            // a QuickTime sample entry
            "V_QUICKTIME" => (private.get(4..8).and_then(|s| s.first_chunk()).copied().unwrap_or(*b"mkv "), None),
            _ => (*b"mkv ", None),
        };
        t.fourcc = f;
        if let Some(n) = name.filter(|_| private.len() >= 4) {
            t.atoms.push((n.into(), private.to_vec()));
        }
        t.codec = match codec_id.as_str() {
            "V_FFV1" => "ffv1".into(),
            "V_MPEG4/ISO/ASP" | "V_MPEG4/ISO/SP" | "V_MPEG4/ISO/AP" => "mpeg4".into(),
            "V_UNCOMPRESSED" => "raw_video".into(),
            _ => codec::video_codec(&f, &t.atoms, ""),
        };
        t.framing = codec::framing_for(&t.codec, &t.atoms);
        if t.codec.starts_with("prores") {
            // Matroska strips the 8-byte frame header (size + 'icpf')
            t.atoms.push(("icpf".into(), vec![]));
        }
        if t.codec == "mpeg2" {
            if let Some(m) = codec::mpeg2_sequence(private) {
                codec::apply_mpeg2(&mut o, &m);
            }
        } else {
            let depth = if o.alpha { 32 } else { 24 };
            codec::describe_video(&mut o, &f, &t.codec, &t.atoms, depth);
        }
        if t.codec == "vp9" || t.codec == "vp8" {
            o.tags.full_range = range;
            // codec private: feature id, length, value (1 profile, 3 bit depth, 4 chroma)
            let mut c = Cur::new(private);
            while c.left() >= 3 {
                let (k, n) = (c.u8(), c.u8());
                let v = c.take(n as usize).first().copied().unwrap_or(0);
                match k {
                    1 => o.profile = format!("Profile {v}"),
                    3 if v >= 8 => o.bit_depth = v.min(12),
                    4 => o.chroma = match v { 0 | 1 => 420, 2 => 422, _ => 444 },
                    _ => {}
                }
            }
            if let Some(b) = kid(v, 0x55b0).and_then(|c| ku(c, 0x55b2)).filter(|b| matches!(b, 8 | 10 | 12)) {
                o.bit_depth = b as u8;
            }
        }
        if default_dur > 0 {
            t.nominal_rate = FrameRate::from_f64(1e9 / default_dur as f64);
        }
        t.video = Some(o);
    } else if ty == 2 {
        let s = kid(d, 0xe1).unwrap_or(&[]);
        let rate = kf(s, 0xb5).unwrap_or(8000.).clamp(1., 1e7);
        let mut a = AudioDesc { sample_rate: rate, channels: ku(s, 0x9f).unwrap_or(1).clamp(1, 1024) as u32, bits: ku(s, 0x6264).unwrap_or(0).min(64) as u32, signed: true, frames_per_packet: 1, ..Default::default() };
        let mut set = |f: &[u8; 4], c: &str, fpp: u32| {
            t.fourcc = *f;
            t.codec = c.into();
            a.frames_per_packet = fpp;
        };
        match codec_id.as_str() {
            x if x.starts_with("A_AAC") => set(b"mp4a", "aac", 1024),
            "A_AC3" | "A_AC3/BSID9" | "A_AC3/BSID10" => set(b"ac-3", "ac3", 1536),
            "A_EAC3" => set(b"ec-3", "eac3", 1536),
            "A_MPEG/L3" => set(b".mp3", "mp3", if rate < 32000. { 576 } else { 1152 }),
            "A_MPEG/L2" => set(b".mp2", "mp2", 1152),
            "A_OPUS" => set(b"Opus", "opus", 960),
            "A_VORBIS" => set(b"vorb", "vorbis", 0),
            "A_FLAC" => set(b"fLaC", "flac", 0),
            "A_ALAC" => set(b"alac", "alac", 4096),
            x if x.starts_with("A_DTS") => set(b"dtsc", "dts", 512),
            "A_TRUEHD" => set(b"mlpa", "truehd", 40),
            "A_PCM/INT/LIT" => set(b"sowt", "pcm", 1),
            "A_PCM/INT/BIG" => set(b"twos", "pcm", 1),
            "A_PCM/FLOAT/IEEE" => set(b"fl32", "pcm", 1),
            _ => set(b"mkv ", "", 0),
        }
        match t.codec.as_str() {
            "pcm" => {
                a.bits = if a.bits == 0 { 16 } else { a.bits };
                (a.float, a.big_endian) = (codec_id.ends_with("IEEE"), codec_id.ends_with("BIG"));
                a.signed = a.bits > 8 || a.float;
                a.bytes_per_frame = a.channels * a.bits.div_ceil(8);
            }
            "aac" => {
                a.bits = 0;
                if let Some(s) = codec::asc(private) {
                    a.cookie = make_esds(private);
                    if s.out_rate > 0 {
                        a.sample_rate = s.out_rate as f64;
                    }
                    if s.channels > 0 {
                        a.channels = if s.ps && s.channels == 1 { 2 } else { s.channels };
                    }
                    a.frames_per_packet = s.frame * if s.sbr && s.out_rate >= s.rate * 2 { 2 } else { 1 };
                }
            }
            "opus" => {
                a.sample_rate = 48000.;
                a.cookie = private.to_vec();
            }
            "vorbis" => a.cookie = private.to_vec(),
            "alac" => {
                a.cookie = private.to_vec();
                if private.len() >= 24 {
                    a.frames_per_packet = be32(private, 0);
                    a.bits = private[5] as u32;
                }
            }
            "flac" => {
                a.cookie = private.to_vec();
                if let Some(i) = find(private, b"fLaC") {
                    a.frames_per_packet = be16(private, i + 10) as u32;
                }
            }
            _ => {}
        }
        a.layout_tag = match a.channels { 1 => 100 << 16 | 1, 2 => 101 << 16 | 2, _ => 0 };
        t.audio = Some(a);
    } else {
        t.codec = codec_id.clone();
    }
    if t.codec.is_empty() {
        t.codec = codec_id.to_ascii_lowercase();
    }
    Some(Trk { num, t, default_dur, delay: ku(d, 0x56aa).unwrap_or(0).min(1 << 40) as i64, encoded, blocks: vec![] })
}

// ------------------------------------------------------------------ clusters
#[derive(Copy, Clone)]
struct Cluster { at: u64, end: u64 }
const CLUSTER: u32 = 0x1f43_b675;
fn top_level(id: u32) -> bool { matches!(id, CLUSTER | 0x1c53_bb6b | 0x1254_c367 | 0x1941_a469 | 0x1043_a770 | 0x1549_a966 | 0x1654_ae6b | 0x114d_9b74) }
/// Blocks of one cluster: (track number, frame). `pos` hops over payloads; a small window covers runs of tiny blocks.
fn blocks(r: &Reader, c: Cluster, scale: i64, out: &mut Vec<(u64, Blk)>, budget: usize) {
    let mut w = Peek::new(r, 4096);
    let mut ts = 0i64;
    let mut pos = c.at;
    // elements that are not blocks; real clusters have a handful
    let (mut junk, mut found) = (0, 0);
    while pos < c.end && out.len() < budget && junk < 1 << 16 {
        (junk, found) = if out.len() > found { (0, out.len()) } else { (junk + 1, found) };
        let Some(e) = el_at(&mut w, pos) else { break };
        match e.id {
            0xe7 if e.len <= 8 => {
                ts = uint(w.get(e.at, e.len as usize)).min(1 << 50) as i64;
            }
            0xa3 => {
                if !block(w.get(e.at, e.len.min(512) as usize), e, ts, scale, None, 0, out) {
                    block(w.get(e.at, e.len.min(MAX_LACING as u64) as usize), e, ts, scale, None, 0, out);
                }
            }
            0xa0 if e.len != u64::MAX => {
                // BlockGroup: headers of the children only
                let mut p = e.at;
                let (mut blk, mut dur, mut refs, mut pad) = (None, 0i64, false, 0i64);
                let end = e.end().min(c.end);
                for _ in 0..64 {
                    if p >= end {
                        break;
                    }
                    let Some(k) = el_at(&mut w, p) else { break };
                    match k.id {
                        0xa1 => blk = Some((k, w.get(k.at, k.len.min(512) as usize).to_vec())),
                        0x9b => dur = uint(w.get(k.at, k.len.min(8) as usize)).min(1 << 40) as i64,
                        0xfb => refs = true,
                        // (signed: below zero it is at the beginning)
                        0x75a2 if (1..=8).contains(&k.len) => {
                            let b = w.get(k.at, k.len as usize);
                            pad = b.iter().fold(if b.first().is_some_and(|x| x & 0x80 != 0) { -1i64 } else { 0 }, |v, x| v << 8 | *x as i64)
                        }
                        _ => {}
                    }
                    p = k.end().max(p + 2);
                }
                if let Some((k, b)) = blk {
                    let dur = dur.saturating_mul(scale).min(1 << 60);
                    let had = out.len();
                    if !block(&b, k, ts, scale, Some(!refs), dur, out) {
                        block(w.get(k.at, k.len.min(MAX_LACING as u64) as usize), k, ts, scale, Some(!refs), dur, out);
                    }
                    if let Some(l) = out.get_mut(had..).and_then(|v| v.last_mut()) {
                        l.1.pad = pad.max(0)
                    }
                }
            }
            // unknown-size cluster: the next top-level element ends it
            id if top_level(id) => break,
            _ => {}
        }
        if e.len == u64::MAX {
            break;
        }
        pos = e.end().max(pos + 2);
    }
}
/// False when `b` does not hold the whole header.
fn block(b: &[u8], e: El, ts: i64, scale: i64, key: Option<bool>, dur: i64, out: &mut Vec<(u64, Blk)>) -> bool {
    // only clusters may have an unknown size
    let Some((num, n)) = vint(b, false).filter(|_| e.len < 1 << 56) else { return true };
    let Some(h) = b.get(n..n + 3) else { return true };
    let rel = be16(h, 0) as i16 as i64;
    let flags = h[2];
    let pts = ts.saturating_add(rel).saturating_mul(scale).clamp(-(1 << 60), 1 << 60);
    let key = key.unwrap_or(flags & 0x80 != 0);
    let data = e.at + n as u64 + 3;
    let total = e.len.saturating_sub(n as u64 + 3);
    let mut add = |at: u64, size: u64| {
        if size <= u32::MAX as u64 {
            // the first two bytes, where they came along with the header (a packet of Opus says in them how long it is)
            let lead = at.checked_sub(e.at).and_then(|k| b.get(k as usize..)?.first_chunk().copied()).filter(|_| size > 1);
            out.push((num, Blk { lead, at, size: size as u32, pts: if out.last().is_some_and(|l| l.0 == num && l.1.pts == pts && l.1.at < at && at < e.end()) { i64::MIN } else { pts }, dur, key, pad: 0 }));
        }
    };
    let lace = flags >> 1 & 3;
    if lace == 0 {
        add(data, total);
        return true;
    }
    let rest = &b[(n + 3).min(b.len())..];
    let count = rest.first().copied().unwrap_or(0) as u64 + 1;
    let mut sizes: Vec<u64> = vec![];
    let mut p = 1usize;
    match lace {
        2 => sizes = vec![(total.saturating_sub(1)) / count; count as usize],
        1 => {
            for _ in 1..count {
                let mut s = 0u64;
                loop {
                    let Some(x) = rest.get(p) else { return false };
                    p += 1;
                    s += *x as u64;
                    if *x != 255 {
                        break;
                    }
                }
                sizes.push(s);
            }
        }
        _ => {
            for i in 1..count {
                let Some((v, k)) = rest.get(p..).and_then(|s| vint(s, false)) else { return false };
                p += k;
                let s = if i == 1 { v as i64 } else { let bias = (1i64 << (7 * k - 1)) - 1; sizes.last().copied().unwrap_or(0) as i64 + v as i64 - bias };
                sizes.push(s.clamp(0, 1 << 40) as u64);
            }
        }
    }
    if lace != 2 {
        let used: u64 = sizes.iter().sum();
        sizes.push(total.saturating_sub(p as u64).saturating_sub(used));
    }
    let mut at = data + p as u64;
    for s in sizes {
        if at + s > e.end() {
            break;
        }
        add(at, s);
        at += s;
    }
    true
}

// ------------------------------------------------------------------ open
pub fn open(r: Reader) -> Result<Container> {
    let mut w = Peek::new(&r, 512);
    let head = el_at(&mut w, 0).filter(|e| e.id == 0x1a45_dfa3).context("not an EBML file")?;
    let hb = r.read_some(head.at, head.len.min(4096) as usize);
    let doc = ks(&hb, 0x4282);
    let mut c = Container { format: if doc == "webm" { "webm".into() } else { "mkv".into() }, reader: r.clone(), tracks: vec![], meta: BTreeMap::new(), duration: Time::ZERO, blobs: vec![] };
    let seg = el_at(&mut w, head.end()).filter(|e| e.id == 0x1853_8067).context("no Matroska segment")?;
    let seg_end = seg.end().min(r.len);
    let (mut scale, mut duration) = (1_000_000i64, 0f64);
    let mut trks: Vec<Trk> = vec![];
    let mut clusters: Vec<Cluster> = vec![];
    let mut later: Vec<u64> = vec![];
    let mut seen_tags = false;
    let mut pos = seg.at;
    for k in 0..MAX_BLOCKS {
        if pos >= seg_end {
            break;
        }
        ensure!(k + 1 < MAX_BLOCKS, "Matroska file with more than {MAX_BLOCKS} elements");
        let Some(e) = el_at(&mut w, pos) else { break };
        let end = e.end().min(seg_end);
        match e.id {
            CLUSTER => {
                let end = if e.len == u64::MAX { unknown_end(&mut w, e.at, seg_end) } else { end };
                clusters.push(Cluster { at: e.at, end });
                pos = end.max(pos + 2);
                continue;
            }
            0x114d_9b74 => {
                let b = r.read_some(e.at, e.len.min(1 << 16) as usize);
                later.extend(Kids(&b).filter(|k| k.0 == 0x4dbb).take(64).filter_map(|s| Some(seg.at.saturating_add(ku(s.1, 0x53ac)?))));
            }
            _ => segment_element(&r, e, &mut scale, &mut duration, &mut trks, &mut c, &mut seen_tags),
        }
        if e.len == u64::MAX {
            break;
        }
        pos = end.max(pos + 2);
    }
    if !seen_tags {
        for p in later {
            if let Some(e) = el_at(&mut w, p).filter(|e| e.id == 0x1254_c367 || e.id == 0x1043_a770 && !c.blobs.iter().any(|b| b.0 == "mkv.chapters")) {
                segment_element(&r, e, &mut scale, &mut duration, &mut trks, &mut c, &mut seen_tags);
            }
        }
    }
    ensure!(!trks.is_empty(), "no tracks in Matroska file");
    // block headers in parallel, kept in file order
    let threads = 4.min(clusters.len().div_ceil(8).max(1));
    // what is real takes two bytes at least
    let most = (r.len as usize / 2).clamp(1 << 16, MAX_BLOCKS);
    let found = AtomicUsize::new(0);
    let run = |t: usize| {
        let mut o = vec![];
        for k in &clusters[clusters.len() * t / threads..clusters.len() * (t + 1) / threads] {
            let n = o.len();
            blocks(&r, *k, scale, &mut o, most + 1);
            if found.fetch_add(o.len() - n, Relaxed) > most {
                break;
            }
        }
        o
    };
    let parts: Vec<Vec<(u64, Blk)>> = if threads <= 1 { vec![run(0)] } else { std::thread::scope(|sc| {
        let h: Vec<_> = (0..threads).map(|t| { let run = &run; sc.spawn(move || run(t)) }).collect();
        h.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    }) };
    ensure!(found.into_inner() <= most, "Matroska file with more than {most} blocks");
    for (num, b) in parts.into_iter().flatten() {
        if b.at + b.size as u64 > r.len {
            c.meta.insert("truncated".into(), "1".into());
            continue;
        }
        if let Some(t) = trks.iter_mut().find(|t| t.num == num) {
            t.blocks.push(b);
        }
    }
    let mut starts = vec![];
    for t in trks.iter_mut() {
        starts.push(finish(&r, t, scale));
    }
    let base = trks.iter().zip(&starts).find(|(t, s)| t.t.kind == Kind::Video && s.is_some()).map(|x| *x.1).unwrap_or_else(|| starts.iter().flatten().min().copied()).unwrap_or(0);
    for (t, s) in trks.into_iter().zip(starts) {
        let mut t2 = t.t;
        t2.start = Time::from_scale(s.unwrap_or(base) - base, 1_000_000_000);
        if t.encoded {
            t2.atoms.push(("content_encoding".into(), vec![]));
        }
        c.tracks.push(t2);
    }
    c.duration = c.tracks.iter().filter(|t| matches!(t.kind, Kind::Video | Kind::Audio)).map(|t| t.start + t.duration).max().unwrap_or_default();
    Ok(c)
}
fn unknown_end(w: &mut Peek, at: u64, limit: u64) -> u64 {
    let mut p = at;
    for _ in 0..MAX_BLOCKS {
        if p >= limit {
            break;
        }
        match el_at(w, p) {
            Some(e) if top_level(e.id) => return p,
            Some(e) if e.len != u64::MAX => p = e.end().max(p + 2),
            _ => return p,
        }
    }
    p.min(limit)
}
fn segment_element(r: &Reader, e: El, scale: &mut i64, duration: &mut f64, trks: &mut Vec<Trk>, c: &mut Container, seen_tags: &mut bool) {
    let load = || r.read_some(e.at, e.len.min(16 << 20) as usize);
    match e.id {
        0x1549_a966 => {
            let b = load();
            *scale = ku(&b, 0x2a_d7b1).unwrap_or(1_000_000).clamp(1, 1_000_000_000) as i64;
            *duration = kf(&b, 0x4489).unwrap_or(0.);
            meta::put(&mut c.meta, "title", ks(&b, 0x7ba9));
            meta::put(&mut c.meta, "encoder", ks(&b, 0x5741));
            meta::put(&mut c.meta, "muxer", ks(&b, 0x4d80));
            if let Some(d) = kid(&b, 0x4461).filter(|d| d.len() == 8) {
                // ns since 2001-01-01
                meta::put(&mut c.meta, "creation_time", meta::iso_utc((be64(d, 0) as i64) / 1_000_000_000 + 978_307_200));
            }
        }
        0x1654_ae6b if trks.is_empty() => {
            let b = load();
            *trks = Kids(&b).filter(|k| k.0 == 0xae).take(128).enumerate().filter_map(|(i, k)| entry(k.1, i as u32 + 1)).collect();
        }
        0x1043_a770 => c.blobs.push(("mkv.chapters".into(), r.read_some(e.at, e.len.min(1 << 20) as usize))),
        0x1254_c367 => {
            *seen_tags = true;
            let b = load();
            for t in Kids(&b).filter(|k| k.0 == 0x7373).take(64) {
                for s in Kids(t.1).filter(|k| k.0 == 0x67c8).take(64) {
                    let (n, v) = (ks(s.1, 0x45a3), ks(s.1, 0x4487));
                    let key = match n.to_ascii_uppercase().as_str() {
                        "DURATION" | "" | "BPS" | "NUMBER_OF_FRAMES" | "NUMBER_OF_BYTES" => continue,
                        "TIMECODE" => "x.mkv.timecode".to_string(),
                        "MAKE" => "camera.make".into(),
                        "MODEL" => "camera.model".into(),
                        "DATE" | "DATE_RECORDED" => "date".into(),
                        "ENCODER" => "encoder".into(),
                        _ => n.to_ascii_lowercase(),
                    };
                    meta::put(&mut c.meta, &key, v);
                }
            }
        }
        _ => {}
    }
}
/// Builds samples from blocks; returns the presentation start in ns. Video keeps the container's own clock (normally milliseconds).
fn finish(r: &Reader, t: &mut Trk, scale: i64) -> Option<i64> {
    let mut b = std::mem::take(&mut t.blocks);
    if b.is_empty() {
        return None;
    }
    if t.t.kind == Kind::Video {
        // laced frames carry no timestamp of their own
        let step = if t.default_dur > 0 { t.default_dur as i64 } else { 40_000_000 };
        for i in 0..b.len() {
            if b[i].pts == i64::MIN {
                b[i].pts = if i > 0 { (b[i - 1].pts + step).min(1 << 60) } else { 0 };
            }
        }
    }
    if t.t.kind == Kind::Video {
        let mut sorted: Vec<i64> = b.iter().map(|x| x.pts).filter(|p| *p != i64::MIN).collect();
        sorted.sort();
        let first_key = b.iter().find(|x| x.key).copied().unwrap_or(b[0]);
        // decode times: the sorted presentation times, delayed enough to never pass them
        let delay = b.iter().enumerate().map(|(i, x)| sorted.get(i).copied().unwrap_or(0).saturating_sub(x.pts)).max().unwrap_or(0).max(0);
        let nominal = if t.default_dur > 0 { t.default_dur as i64 } else if sorted.len() > 1 { (sorted[sorted.len() - 1] - sorted[0]) / (sorted.len() as i64 - 1) } else { 40_000_000 };
        let unit = if 1_000_000_000 % scale == 0 { scale } else { 1 };
        t.t.timescale = 1_000_000_000 / unit;
        let mut samples: Vec<Sample> = b
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let k = sorted.partition_point(|p| *p <= x.pts);
                let dur = if x.dur > 0 { x.dur } else { sorted.get(k).map_or(nominal, |n| n - x.pts) };
                Sample { offset: x.at, size: x.size, dts: (sorted.get(i).copied().unwrap_or(x.pts) - delay) / unit, pts: x.pts / unit, dur: ((dur + unit / 2) / unit).clamp(1, u32::MAX as i64) as u32, sync: x.key }
            })
            .collect();
        let head = r.read_some(first_key.at, first_key.size.min(1 << 16) as usize);
        if let Some(v) = t.t.video.as_mut() {
            let stripped = t.t.atoms.iter().any(|a| a.0 == "icpf");
            let h = if stripped { [&(first_key.size + 8).to_be_bytes()[..], b"icpf", &head].concat() } else { head };
            codec::peek_video(v, &mut t.t.codec, &mut t.t.atoms, &mut t.t.framing, &h, first_key.size);
        }
        t.t.open_gop = codec::open_gop(&t.t.codec, &t.t.atoms, t.t.framing, &samples, |s| r.read_some(s.offset, s.size.min(1 << 14) as usize));
        let floor = if t.t.open_gop.is_some_and(|k| samples[k as usize].offset == first_key.at) { first_key.pts / unit } else { i64::MIN };
        let start = samples.iter().map(|s| s.pts).filter(|p| *p >= floor).min().unwrap_or(0);
        samples.iter_mut().for_each(|s| {
            s.pts -= start;
            s.dts -= start;
        });
        t.t.duration = Time::from_scale(samples.iter().map(|s| s.pts + s.dur as i64).max().unwrap_or(0).max(0), t.t.timescale);
        t.t.samples = Arc::new(samples);
        return Some(start * unit);
    }
    let Some(a) = t.t.audio.clone() else {
        t.t.samples = Arc::new(b.iter().map(|x| Sample { offset: x.at, size: x.size, dts: x.pts.max(0), pts: x.pts.max(0), dur: x.dur.clamp(0, u32::MAX as i64) as u32, sync: true }).collect());
        return None;
    };
    // sound: sample-exact positions as long as the millisecond timestamps agree
    let rate = a.sample_rate.round().max(1.) as i64;
    t.t.timescale = rate;
    let to = |ns: i64| mul_div(ns, rate, 1_000_000_000);
    let first = b.iter().map(|x| x.pts).find(|p| *p != i64::MIN).unwrap_or(0) - t.delay;
    let frames = |i: usize, x: &Blk| -> i64 {
        match t.t.codec.as_str() {
            "pcm" if a.bytes_per_frame > 0 => (x.size / a.bytes_per_frame) as i64,
            "opus" => opus_frames(&x.lead.map_or_else(|| r.read_some(x.at, x.size.min(2) as usize), |l| l.to_vec())),
            "aac" | "ac3" | "eac3" | "mp3" | "mp2" | "alac" | "flac" | "dts" if a.frames_per_packet > 0 => a.frames_per_packet as i64,
            _ if x.dur > 0 => to(x.dur),
            _ if t.default_dur > 0 => to(t.default_dur as i64),
            _ => b.get(i + 1).filter(|n| n.pts > x.pts).map_or(0, |n| to(n.pts.saturating_sub(x.pts))),
        }
        .clamp(0, 1 << 24)
    };
    let mut p = 0i64;
    let mut samples: Vec<Sample> = Vec::with_capacity(b.len());
    // the last packet of lossless sound is mostly shorter, and says so
    let last = b.last().and_then(|x| codec::packet_frames(&t.t.codec, &r.read_some(x.at, x.size.min(32) as usize))).map(|n| (b.len() - 1, n as i64));
    // (nothing but the last packet itself says how long it is where the file does not)
    let last = last.or_else(|| {
        let s = pn_vorbis::laced(&a.cookie).filter(|_| t.t.codec == "vorbis").and_then(|h| pn_vorbis::Setup::new(h[0], h[2]).ok())?;
        let of = |x: &Blk| s.block(&r.read_some(x.at, 2));
        let (x, before) = (b.last().filter(|x| x.dur <= 0)?, b.get(b.len().checked_sub(2)?)?);
        Some((b.len() - 1, (of(before)? / 4 + of(x)? / 4) as i64))
    });
    let own = last.filter(|_| t.t.codec == "vorbis");
    for (i, x) in b.iter().enumerate() {
        let n = frames(i, x);
        let n = last.filter(|l| l.0 == i && (l.1 < n || own.is_some())).map_or(n, |l| l.1);
        if x.pts != i64::MIN {
            let want = to(x.pts - t.delay - first);
            if (want - p).abs() > rate / 250 {
                p = want;
            }
        }
        samples.push(Sample { offset: x.at, size: x.size, dts: p, pts: p, dur: n as u32, sync: true });
        p += n;
    }
    // negative timestamps (codec delay) are pre-roll
    let skip = (-first).max(0);
    if skip > 0 {
        let k = to(skip);
        samples.iter_mut().for_each(|s| {
            s.pts -= k;
            s.dts -= k;
        });
    }
    // what lies at the end of the last packet to fill it up
    let pad = b.last().map_or(0, |x| to(x.pad)).min(samples.last().map_or(0, |s| s.dur as i64));
    t.t.duration = Time::from_scale((samples.iter().map(|s| s.pts + s.dur as i64).max().unwrap_or(0) - pad).max(0), rate);
    t.t.samples = Arc::new(samples);
    Some(first.max(0))
}
/// Frames (48 kHz) in an Opus packet from its TOC byte.
pub fn opus_frames(b: &[u8]) -> i64 {
    let Some(&t) = b.first() else { return 960 };
    let per = match t >> 3 {
        0..=11 => [480, 960, 1920, 2880][(t >> 3 & 3) as usize],
        12..=15 => [480, 960][(t >> 3 & 1) as usize],
        c => [120, 240, 480, 960][(c & 3) as usize],
    };
    // (3.2.5: 120 ms at most)
    (per * match t & 3 { 0 => 1, 1 | 2 => 2, _ => (b.get(1).copied().unwrap_or(1) & 63).max(1) as i64 }).min(5760)
}
