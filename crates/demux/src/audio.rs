//! Audio-only files: WAV (RF64, BW64, W64, bext/iXML time code), AIFF/AIFC, CAF, FLAC, MP3, ADTS. PCM gets a sample table; compressed streams are
//! decoded by AudioToolbox from the file, so only their parameters and duration are needed.
use crate::bytes::*;
use crate::codec;
use crate::*;

const BLOCK: u64 = 65536;
const W64: &[u8] = &[0x72, 0x69, 0x66, 0x66, 0x2e, 0x91, 0xcf, 0x11];

pub fn known(h: &[u8]) -> bool {
    matches!((h.get(..4), h.get(8..12)), (Some(b"RIFF" | b"RF64" | b"BW64"), Some(b"WAVE")) | (Some(b"FORM"), Some(b"AIFF" | b"AIFC"))) || h.starts_with(b"caff") || h.starts_with(b"fLaC") || h.starts_with(b"ID3") || h.starts_with(W64)
}
/// Headerless MPEG audio or ADTS: two consecutive frame headers.
pub fn maybe_mp3(r: &Reader, h: &[u8]) -> bool { is_ac3(r, h) || mpa_start(r, 0, h).is_some() || adts_len(h).is_some_and(|n| adts_len(&r.read_some(n as u64, 9)).is_some()) }
pub struct Mpa { pub size: usize, pub samples: u32, pub rate: u32, pub channels: u32, pub layer: u8, pub lsf: bool, pub kbps: u32 }
pub fn mpa_frame(h: &[u8]) -> Option<Mpa> {
    if h.len() < 4 || h[0] != 0xff || h[1] & 0xe0 != 0xe0 {
        return None;
    }
    let (ver, layer, br, sr, pad) = (h[1] >> 3 & 3, 4 - (h[1] >> 1 & 3), (h[2] >> 4) as usize, (h[2] >> 2 & 3) as usize, (h[2] >> 1 & 1) as usize);
    if ver == 1 || layer == 4 || br == 0 || br == 15 || sr == 3 {
        return None;
    }
    let lsf = ver != 3;
    let rate = [44100, 48000, 32000][sr] >> match ver { 3 => 0, 2 => 1, _ => 2 };
    const T: [[u32; 15]; 5] = [
        [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    let kbps = T[match (lsf, layer) { (false, l) => l as usize - 1, (true, 1) => 3, _ => 4 }][br];
    let samples = match layer { 1 => 384, 3 if lsf => 576, _ => 1152 };
    let size = if layer == 1 { (12 * kbps as usize * 1000 / rate as usize + pad) * 4 } else { samples as usize / 8 * kbps as usize * 1000 / rate as usize + pad };
    (size > 4).then_some(Mpa { size, samples, rate, channels: if h[3] >> 6 == 3 { 1 } else { 2 }, layer, lsf, kbps })
}
pub struct Ac3 { pub size: usize, pub samples: u32, pub rate: u32, pub channels: u32, pub eac3: bool, pub dependent: bool }
/// The loudspeakers of a frame of AC-3 or E-AC-3, as bits: 0 left, 1 right, 2 centre, 3 deep, 4 and 5 beside, 8 behind (ATSC A/52, acmod and lfeon: 5.4.2.3,
/// 5.4.2.7 and E.2.3.1).
pub fn ac3_places(h: &[u8]) -> Option<u32> {
    if h.len() < 8 || h[0] != 0x0b || h[1] != 0x77 {
        return None;
    }
    let (acmod, lfe) = if h[5] >> 3 <= 10 {
        let mut b = Bits::new(&h[6..]);
        let acmod = b.u(3);
        for there in [acmod & 1 != 0 && acmod != 1, acmod & 4 != 0, acmod == 2] {
            if there {
                b.u(2);
            }
        }
        (acmod, b.u(1))
    } else {
        // strmtyp 2, substreamid 3, frmsiz 11, fscod 2, numblkscod or fscod2 2
        let mut b = Bits::new(&h[4..]);
        b.u(4);
        (b.u(3), b.u(1))
    };
    Some([0b11, 0b100, 0b11, 0b111, 0x103, 0x107, 0x33, 0x37][acmod as usize & 7] | lfe << 3)
}
pub fn ac3_frame(h: &[u8]) -> Option<Ac3> {
    if h.len() < 8 || h[0] != 0x0b || h[1] != 0x77 {
        return None;
    }
    let bsid = h[5] >> 3;
    let chans = |acmod: u32, lfe: u32| [2, 1, 2, 3, 3, 4, 4, 5][acmod as usize & 7] + lfe;
    if bsid <= 10 {
        const BR: [u32; 19] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640];
        let (fs, code) = (h[4] >> 6, (h[4] & 63) as usize);
        let br = *BR.get(code / 2)?;
        let (rate, words) = match fs { 0 => (48000, br * 2), 1 => (44100, br * 1000 * 96 / 44100 + (code as u32 & 1)), 2 => (32000, br * 3), _ => return None };
        let mut b = Bits::new(&h[6..]);
        let acmod = b.u(3);
        if acmod & 1 != 0 && acmod != 1 {
            b.u(2);
        }
        if acmod & 4 != 0 {
            b.u(2);
        }
        if acmod == 2 {
            b.u(2);
        }
        let lfe = b.u(1);
        return Some(Ac3 { size: words as usize * 2, samples: 1536, rate, channels: chans(acmod, lfe), eac3: false, dependent: false });
    }
    if bsid > 16 {
        return None;
    }
    let mut b = Bits::new(&h[2..]);
    let (ty, _sub, size, fs) = (b.u(2), b.u(3), (b.u(11) as usize + 1) * 2, b.u(2));
    let code = b.u(2);
    let (rate, blocks) = if fs == 3 { ([24000, 22050, 16000, 0][code as usize], 6) } else { ([48000, 44100, 32000][fs as usize], [1, 2, 3, 6][code as usize]) };
    let (acmod, lfe) = (b.u(3), b.u(1));
    (rate > 0 && size >= 8 && ty < 3).then(|| Ac3 { size, samples: blocks * 256, rate, channels: chans(acmod, lfe), eac3: true, dependent: ty == 1 })
}
fn adts_len(h: &[u8]) -> Option<usize> {
    if h.len() < 7 || h[0] != 0xff || h[1] & 0xf6 != 0xf0 || h[2] >> 2 & 15 > 12 {
        return None;
    }
    let n = ((h[3] & 3) as usize) << 11 | (h[4] as usize) << 3 | (h[5] >> 5) as usize;
    (n > 7).then_some(n)
}
/// First MPEG audio frame confirmed by the one after it.
pub(crate) fn mpa_start(r: &Reader, at: u64, h: &[u8]) -> Option<(u64, Mpa)> {
    for i in 0..h.len().min(4096) {
        if let Some(f) = h.get(i..).and_then(mpa_frame) {
            let n = r.read_some(at + (i + f.size) as u64, 4);
            if mpa_frame(&n).is_some_and(|g| g.rate == f.rate && g.layer == f.layer) {
                return Some((at + i as u64, f));
            }
            if i == 0 && at + f.size as u64 >= r.len && at + f.size as u64 - r.len < 4 {
                return Some((at, f));
            }
        }
    }
    None
}
pub fn track(codec: &str, fourcc: [u8; 4], a: AudioDesc) -> Track {
    let ts = a.sample_rate.round().clamp(1., 1e7) as i64;
    Track { id: 1, kind: Kind::Audio, fourcc, codec: codec.into(), timescale: ts, samples: Arc::new(vec![]), atoms: vec![], framing: Framing::Raw, video: None, audio: Some(a), language: String::new(), start: Time::ZERO, duration: Time::ZERO, timecode: None, meta_head: vec![], open_gop: None, desc_runs: vec![], joins: vec![], nominal_rate: None, ts: None }
}
pub fn layout(ch: u32) -> u32 { match ch { 1 => 100 << 16 | 1, 2 => 101 << 16 | 2, _ => 0 } }
/// PCM runs over a contiguous byte range.
fn runs(t: &mut Track, at: u64, len: u64) {
    let bpf = t.audio.as_ref().map_or(0, |a| a.bytes_per_frame).max(1) as u64;
    let len = len / bpf * bpf;
    let block = BLOCK.min((1 << 24) / bpf).max(1) * bpf;
    let mut v = Vec::with_capacity((len / block + 1).min(4 << 20) as usize);
    let (mut o, mut p) = (0u64, 0i64);
    while o < len && v.len() < 4 << 20 {
        let n = block.min(len - o);
        v.push(Sample { offset: at + o, size: n as u32, dts: p, pts: p, dur: (n / bpf) as u32, sync: true });
        o += n;
        p += (n / bpf) as i64;
    }
    t.duration = Time::from_scale(p, t.timescale);
    t.samples = Arc::new(v);
}
fn container(r: Reader, format: &str, t: Track, meta: BTreeMap<String, String>) -> Container {
    let d = t.duration;
    Container { format: format.into(), reader: r, tracks: vec![t], meta, duration: d, blobs: vec![] }
}

/// AC-3 or E-AC-3 without a container: two frames that follow each other.
fn is_ac3(r: &Reader, h: &[u8]) -> bool {
    ac3_frame(h).is_some_and(|f| ac3_frame(h.get(f.size..).filter(|d| d.len() >= 8).map_or_else(|| r.read_some(f.size as u64, 8), <[u8]>::to_vec).as_slice()).is_some())
}
/// Frames one after the other; a dependent one (more channels) belongs to the one before.
fn ac3(r: Reader, first: Ac3) -> Result<Container> {
    let (mut at, mut lost) = (0u64, 0u64);
    let mut v: Vec<Sample> = vec![];
    let (mut base, mut d) = (0u64, vec![]);
    let mut p = 0i64;
    while at + 8 <= r.len && v.len() < 8 << 20 {
        if at + 8 > base + d.len() as u64 {
            (base, d) = (at, r.read_some(at, 1 << 20));
        }
        let Some(f) = d.get((at - base) as usize..).and_then(ac3_frame).filter(|f| f.eac3 == first.eac3 && f.rate == first.rate) else {
            (at, lost) = (at + 1, lost + 1);
            ensure!(lost < 16 << 20, "this AC-3 file is damaged");
            continue;
        };
        if at + f.size as u64 > r.len {
            break;
        }
        match v.last_mut() {
            Some(s) if f.dependent && s.offset + s.size as u64 == at => s.size += f.size as u32,
            _ => {
                v.push(Sample { offset: at, size: f.size as u32, dts: p, pts: p, dur: f.samples, sync: true });
                p += f.samples as i64;
            }
        }
        at += f.size as u64;
    }
    let a = AudioDesc { sample_rate: first.rate as f64, channels: first.channels, signed: true, frames_per_packet: first.samples, layout_tag: layout(first.channels), ..Default::default() };
    let mut t = if first.eac3 { track("eac3", *b"ec-3", a) } else { track("ac3", *b"ac-3", a) };
    // (a decoder is late by a block: what lies before the first sound is none of it)
    t.start = Time::from_scale(-AC3_LATE, first.rate as i64);
    t.duration = Time::from_scale(p, first.rate as i64);
    t.samples = Arc::new(v);
    let mut c = container(r, if first.eac3 { "eac3" } else { "ac3" }, t, BTreeMap::new());
    c.duration = Time::from_scale((p - AC3_LATE).max(0), first.rate as i64);
    Ok(c)
}
/// Frames that a decoder of AC-3 and E-AC-3 is late: half of a transform (ATSC A/52, 7.9.4).
pub const AC3_LATE: i64 = 256;
pub fn open(r: Reader, h: &[u8]) -> Result<Container> {
    if let Some(f) = ac3_frame(h).filter(|_| is_ac3(&r, h)) {
        return ac3(r, f);
    }
    match h.get(..4) {
        Some(b"RIFF" | b"RF64" | b"BW64") => wav(r, false),
        Some(b"FORM") => aiff(r),
        Some(b"caff") => caf(r),
        Some(b"fLaC") => flac(r, 0, BTreeMap::new()),
        _ if h.starts_with(W64) => wav(r, true),
        _ => mp3(r),
    }
}

// ------------------------------------------------------------------ WAV
fn wav(r: Reader, w64: bool) -> Result<Container> {
    let mut meta = BTreeMap::new();
    let (mut fmt, mut data, mut ds64, mut tref, mut ixml) = (vec![], None, 0u64, None, String::new());
    let mut description = String::new();
    let (mut at, hdr) = if w64 { (40u64, 24u64) } else { (12, 8) };
    for _ in 0..4096 {
        if at.saturating_add(hdr) > r.len {
            break;
        }
        let h = r.read_some(at, hdr as usize);
        let id: [u8; 4] = h.first_chunk().copied().unwrap_or_default();
        let raw = if w64 { le64(&h, 16).saturating_sub(24) } else { le32(&h, 4) as u64 };
        let p = at + hdr;
        let room = r.len - p;
        let mut size = raw;
        let load = |n: u64, max: u64| r.read_some(p, n.min(max) as usize);
        match &id {
            b"ds64" => ds64 = le64(&load(size, 64), 8),
            b"fmt " => fmt = load(size, 256),
            b"data" => {
                if raw == 0xffff_ffff && ds64 > 0 {
                    size = ds64;
                }
                // streaming writers leave 0 or 0xffffffff
                if size > room || raw == 0 && data.is_none() && room > 0 && fmt.len() >= 16 && raw == 0 {
                    size = room;
                }
                if data.is_none() {
                    data = Some((p, size));
                }
            }
            b"bext" => {
                let b = load(size, 1024);
                tref = Some(le64(&b, 338));
                description = b.get(..256).map(text).unwrap_or_default();
                meta::put(&mut meta, "comment", b.get(..256).map(text).unwrap_or_default());
                meta::put(&mut meta, "originator", b.get(256..288).map(text).unwrap_or_default());
                let (d, t) = (b.get(320..330).map(text).unwrap_or_default(), b.get(330..338).map(text).unwrap_or_default());
                if d.len() == 10 && d.is_ascii() {
                    meta::put(&mut meta, "date", format!("{}T{}", d.replace([':', '_', '/'], "-"), t.replace(['-', '_', '.'], ":")));
                }
            }
            b"iXML" => ixml = String::from_utf8_lossy(&load(size, 1 << 18)).into_owned(),
            b"LIST" => {
                let b = load(size, 1 << 16);
                if b.starts_with(b"INFO") {
                    let mut c = Cur::new(&b[4..]);
                    while c.left() >= 8 {
                        let (k, n) = (c.tag(), c.lu32() as usize);
                        let v = text(c.take(n.min(c.left())));
                        c.skip(n % 2);
                        let key = match &k { b"INAM" => "title", b"IART" => "artist", b"ICMT" => "comment", b"ISFT" => "encoder", b"ICRD" => "date", b"ICOP" => "copyright", _ => continue };
                        meta::put(&mut meta, key, v);
                    }
                }
            }
            _ => {}
        }
        at = p.saturating_add(size).saturating_add(if w64 { (8 - size % 8) % 8 } else { size % 2 });
    }
    ensure!(fmt.len() >= 14, "WAV file without fmt chunk");
    let (dp, dn) = data.context("WAV file without data chunk")?;
    let mut tag = le16(&fmt, 0);
    let mut mask = 0;
    if tag == 0xfffe && fmt.len() >= 26 {
        tag = le16(&fmt, 24);
        mask = le32(&fmt, 20);
    }
    let (ch, rate, align, bits) = (le16(&fmt, 2) as u32, le32(&fmt, 4), le16(&fmt, 12) as u32, le16(&fmt, 14) as u32);
    let mut a = AudioDesc { sample_rate: rate.max(1) as f64, channels: ch.clamp(1, 1024), bits, signed: bits > 8, float: tag == 3, frames_per_packet: 1, layout_tag: layout(ch), ..Default::default() };
    a.layout_tag = match (mask, ch) {
        (0x3f | 0x60f, 6) => 121 << 16 | 6,
        (0x63f, 8) => 128 << 16 | 8,
        (0xff, 8) => 126 << 16 | 8,
        _ => a.layout_tag,
    };
    // (DTS for players that know nothing of it: called PCM, and noise to whoever believes that)
    if tag == 1 && (ch, bits) == (2, 16) && dts_inside(&r.read_some(dp + silent(&r, dp, dn), dn.min(1 << 16) as usize)) {
        tag = DTS[0]
    }
    let (codec, fourcc): (&str, [u8; 4]) = match tag {
        x if DTS.contains(&x) => ("dts", *b"dtsc"),
        1 | 3 => ("pcm", if tag == 3 { *b"fl32" } else { *b"sowt" }),
        6 => ("alaw", *b"alaw"),
        7 => ("mulaw", *b"ulaw"),
        0x55 => ("mp3", *b".mp3"),
        0x50 => ("mp2", *b".mp2"),
        2 => ("adpcm_ms", *b"ms\0\x02"),
        0x11 => ("adpcm_ima_wav", *b"ms\0\x11"),
        0xff | 0x1610 => ("aac", *b"mp4a"),
        _ => ("unknown", *b"wav "),
    };
    let pcm = matches!(tag, 1 | 3 | 6 | 7);
    if pcm {
        a.bytes_per_frame = if align > 0 && align.is_multiple_of(a.channels) { align } else { a.channels * bits.div_ceil(8) }.max(1);
        if tag == 1 || tag == 3 {
            a.bits = (a.bytes_per_frame / a.channels * 8).clamp(8, 64);
        } else {
            (a.bits, a.signed) = (16, true);
        }
    }
    let mut t = track(codec, fourcc, a);
    if pcm {
        runs(&mut t, dp, dn);
    } else {
        let avg = le32(&fmt, 8).max(1) as f64;
        t.duration = Time::from_secs((dn as f64 / avg).min(1e9));
    }
    let dur = t.duration;
    let sr = rate.max(1) as i64;
    let mut c = container(r, if w64 { "w64" } else { "wav" }, t, meta);
    // broadcast time reference, at the iXML rate when there is one
    let x = |k: &str| vendor::xml_text(&ixml, k).unwrap_or("").to_string();
    let xr = FrameRate::parse(&x("TIMECODE_RATE"));
    if let Some(n) = tref.filter(|n| *n > 0 && *n < 1 << 48).or_else(|| Some(x("TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_HI").parse::<u64>().ok()? << 32 | x("TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_LO").parse::<u64>().ok()?).filter(|n| *n > 0 && *n < 1 << 48)) {
        c.meta.insert("bext.time_reference".into(), n.to_string());
        let fr = xr.unwrap_or(FrameRate::new(1000, 1));
        let drop = x("TIMECODE_FLAG").eq_ignore_ascii_case("DF") && fr.den == 1001 && fr.nominal() % 30 == 0;
        let frame = fr.to_frame_round(Time::from_scale(n as i64, sr));
        c.tracks.push(vendor::synthetic_tc(*b"bext", frame, fr, drop, dur));
    }
    for (k, to) in [("SCENE", "scene"), ("TAKE", "take"), ("TAPE", "reel"), ("PROJECT", "project"), ("NOTE", "comment")] {
        let v = poly::unescape(&x(k));
        meta::put(&mut c.meta, to, v);
    }
    poly::said(&description, &mut c.meta);
    let channels = c.tracks.first().and_then(|t| t.audio.as_ref()).map_or(0, |a| a.channels);
    poly::names(&ixml, &description, channels, &mut c.meta);
    Ok(c)
}

/// What sound in DTS is called in WAV and AVI (WAVE_FORMAT_DTS and WAVE_FORMAT_DTS2 of mmreg.h).
pub const DTS: [u16; 2] = [8, 0x2001];
/// Stereo of 16 bits holds frames of DTS: the words that begin one (ETSI TS 102 114: 16 bits in either order, or 14 in each word of 16) come again after as many bytes as a
/// frame plays, a multiple of 32 samples.
fn dts_inside(b: &[u8]) -> bool {
    const BEGINS: [[u8; 4]; 3] = [[0xfe, 0x7f, 0x01, 0x80], [0x7f, 0xfe, 0x80, 0x01], [0xff, 0x1f, 0x00, 0xe8]];
    BEGINS.iter().any(|w| {
        let next = |from: usize| b.get(from..).and_then(|b| find(b, w)).map(|i| from + i);
        let Some((x, y)) = next(0).and_then(|x| Some((x, next(x + 4)?))) else { return false };
        (512..=1 << 14).contains(&(y - x)) && (y - x).is_multiple_of(128) && b.get(2 * y - x..).is_some_and(|b| b.starts_with(w))
    })
}
/// How much of the sound that begins at `at` is silence, in whole samples of stereo; 0 where all that is looked at (six minutes) is.
fn silent(r: &Reader, at: u64, n: u64) -> u64 {
    const LOOK: u64 = 64 << 20;
    let parts = (0..n.min(LOOK)).step_by(1 << 20);
    parts.filter_map(|o| Some(o + r.read_some(at + o, (n - o).min(1 << 20) as usize).iter().position(|b| *b != 0)? as u64)).next().unwrap_or(0) & !3
}
// ------------------------------------------------------------------ AIFF
fn ext80(b: &[u8]) -> f64 {
    let e = be16(b, 0) & 0x7fff;
    be64(b, 2) as f64 * 2f64.powi(e as i32 - 16383 - 63)
}
fn aiff(r: Reader) -> Result<Container> {
    let aifc = r.read_some(8, 4) == b"AIFC";
    let (mut comm, mut data, mut meta) = (vec![], None, BTreeMap::new());
    let mut at = 12u64;
    for _ in 0..4096 {
        if at.saturating_add(8) > r.len {
            break;
        }
        let h = r.read_some(at, 8);
        let n = be32(&h, 4) as u64;
        let p = at + 8;
        let load = |max: u64| r.read_some(p, n.min(max) as usize);
        match h.get(..4) {
            Some(b"COMM") => comm = load(512),
            Some(b"SSND") => {
                let off = be32(&load(8), 0) as u64;
                data = Some((p + 8 + off, n.saturating_sub(8 + off).min(r.len.saturating_sub(p + 8 + off))));
            }
            Some(b"NAME") => meta::put(&mut meta, "title", text(&load(512))),
            Some(b"AUTH") => meta::put(&mut meta, "artist", text(&load(512))),
            Some(b"ANNO") => meta::put(&mut meta, "comment", text(&load(512))),
            _ => {}
        }
        at = p.saturating_add(n).saturating_add(n % 2);
    }
    ensure!(comm.len() >= 18, "AIFF file without COMM chunk");
    let (ch, frames, bits) = (be16(&comm, 0) as u32, be32(&comm, 2) as u64, be16(&comm, 6) as u32);
    let rate = ext80(&comm[8..]);
    ensure!((1. ..=1e7).contains(&rate), "AIFF file with a bad sample rate");
    let comp: [u8; 4] = if aifc { comm.get(18..22).and_then(|b| b.first_chunk()).copied().unwrap_or(*b"NONE") } else { *b"NONE" };
    let mut a = AudioDesc { sample_rate: rate, channels: ch.clamp(1, 1024), bits: bits.clamp(1, 64).div_ceil(8) * 8, big_endian: true, signed: true, frames_per_packet: 1, layout_tag: layout(ch), ..Default::default() };
    let mut codec = "pcm";
    let mut f = comp;
    match &comp {
        b"NONE" | b"twos" => f = *b"twos",
        b"sowt" => a.big_endian = false,
        b"in24" => a.bits = 24,
        b"in32" => a.bits = 32,
        b"fl32" | b"FL32" => (a.bits, a.float, f) = (32, true, *b"fl32"),
        b"fl64" | b"FL64" => (a.bits, a.float, f) = (64, true, *b"fl64"),
        b"raw " => a.signed = false,
        b"ulaw" | b"ULAW" => (codec, a.bits) = ("mulaw", 16),
        b"alaw" | b"ALAW" => (codec, a.bits) = ("alaw", 16),
        b"ima4" => codec = "ima4",
        _ => codec = "unknown",
    }
    let pcm = matches!(codec, "pcm" | "mulaw" | "alaw");
    a.bytes_per_frame = match codec { "pcm" => a.channels * a.bits / 8, "mulaw" | "alaw" => a.channels, _ => 0 };
    let bpf = a.bytes_per_frame as u64;
    let mut t = track(codec, f, a);
    if let (true, Some((p, n))) = (pcm, data) {
        runs(&mut t, p, n.min(if frames > 0 { frames * bpf } else { n }));
    } else {
        t.duration = Time::from_scale(frames as i64, t.timescale);
    }
    Ok(container(r, "aiff", t, meta))
}

// ------------------------------------------------------------------ CAF
fn caf(r: Reader) -> Result<Container> {
    let (mut desc, mut data, mut pakt, mut kuki, mut chan, mut meta) = (vec![], None, vec![], vec![], 0u32, BTreeMap::new());
    let mut at = 8u64;
    for _ in 0..4096 {
        if at.saturating_add(12) > r.len {
            break;
        }
        let h = r.read_some(at, 12);
        let p = at + 12;
        let n = match be64(&h, 4) { u64::MAX => r.len - p, n => n };
        let load = |max: u64| r.read_some(p, n.min(max) as usize);
        match h.get(..4) {
            Some(b"desc") => desc = load(64),
            Some(b"data") => data = Some((p + 4, n.saturating_sub(4).min(r.len.saturating_sub(p + 4)))),
            Some(b"pakt") => pakt = load(64 << 20),
            Some(b"kuki") => kuki = load(1 << 20),
            Some(b"chan") => chan = be32(&load(12), 0),
            Some(b"info") => {
                let b = load(1 << 16);
                let mut s = b.get(4..).unwrap_or(&[]).split(|c| *c == 0);
                while let (Some(k), Some(v)) = (s.next(), s.next()) {
                    let k = text(k).to_ascii_lowercase();
                    if !k.is_empty() {
                        meta::put(&mut meta, if k == "encoding application" { "encoder" } else { &k }, text(v));
                    }
                }
            }
            _ => {}
        }
        if n == 0 && h.get(..4) == Some(b"\0\0\0\0") {
            break;
        }
        at = p.saturating_add(n);
    }
    ensure!(desc.len() >= 32, "CAF file without desc chunk");
    let mut d = Cur::new(&desc);
    let (rate, f, flags, bpp, fpp, ch, bits) = (d.f64(), d.tag(), d.u32(), d.u32(), d.u32(), d.u32(), d.u32());
    ensure!((1. ..=1e7).contains(&rate), "CAF file with a bad sample rate");
    let mut a = AudioDesc { sample_rate: rate, channels: ch.clamp(1, 1024), bits: bits.min(64), float: flags & 1 != 0, big_endian: flags & 2 == 0, signed: true, bytes_per_frame: 0, frames_per_packet: fpp, layout_tag: if chan > 0 && chan != 0x10000 { chan } else { layout(ch) }, cookie: kuki };
    let codec = match &f { b"lpcm" => "pcm", b"aac " | b"aach" | b"aacp" => "aac", b"alac" => "alac", b".mp3" => "mp3", b"ac-3" => "ac3", b"ec-3" => "eac3", b"opus" => "opus", b"flac" => "flac", b"usac" => "usac", b"ulaw" => "mulaw", b"alaw" => "alaw", b"ima4" => "ima4", _ => "unknown" }.to_string();
    if fpp <= 1 && bpp > 0 && matches!(codec.as_str(), "pcm" | "mulaw" | "alaw") {
        a.bytes_per_frame = bpp.min(65536);
        a.frames_per_packet = 1;
    }
    if codec == "alac" && a.cookie.len() >= 24 {
        a.bits = a.cookie[a.cookie.len().min(5)] as u32;
    }
    let bpf = a.bytes_per_frame;
    let mut t = track(&codec, f, a);
    let Some((dp, dn)) = data else { bail!("CAF file without data chunk") };
    if bpf > 0 {
        runs(&mut t, dp, dn);
    } else if pakt.len() >= 24 {
        let (packets, valid, priming, rest) = (be64(&pakt, 0), be64(&pakt, 8) as i64, be32(&pakt, 16) as i32 as i64, be32(&pakt, 20) as i32 as i64);
        let mut c = Cur::new(&pakt[24..]);
        let varint = |c: &mut Cur| { let mut v = 0u64; for _ in 0..8 { let b = c.u8(); v = v << 7 | (b & 127) as u64; if b & 128 == 0 { break; } } v };
        let (mut o, mut p) = (dp, -priming.clamp(0, 1 << 20));
        let mut v = vec![];
        for _ in 0..packets.min(4_000_000) {
            let size = if bpp == 0 { varint(&mut c) } else { bpp as u64 };
            let n = if fpp == 0 { varint(&mut c) } else { fpp as u64 };
            if !c.ok || size > u32::MAX as u64 || o.saturating_add(size) > dp.saturating_add(dn) || size == 0 && n == 0 {
                break;
            }
            v.push(Sample { offset: o, size: size as u32, dts: p, pts: p, dur: n.min(1 << 24) as u32, sync: true });
            o += size;
            p += n.min(1 << 24) as i64;
        }
        // a table that counts whole packets only: the last one says itself how much of it there is
        let whole = p;
        let own = v.last().and_then(|s| codec::packet_frames(&codec, &r.read_some(s.offset, (s.size as usize).min(32))));
        if let (Some(s), Some(n)) = (v.last_mut(), own)
            && n < s.dur
        {
            p -= (s.dur - n) as i64;
            s.dur = n;
        }
        t.samples = Arc::new(v);
        // what the table says is behind the end is not heard, nor more than there is
        let told = if valid > 0 && valid < 1 << 50 { valid } else { whole - rest.clamp(0, 1 << 24) };
        t.duration = Time::from_scale(told.min(p).max(0), t.timescale);
    } else if bpp > 0 && fpp > 0 {
        t.duration = Time::from_scale((dn / bpp as u64).saturating_mul(fpp as u64).min(1 << 50) as i64, t.timescale);
    }
    Ok(container(r, "caf", t, meta))
}

// ------------------------------------------------------------------ FLAC, MP3, ADTS
fn flac(r: Reader, at: u64, mut meta: BTreeMap<String, String>) -> Result<Container> {
    let mut p = at + 4;
    let (mut info, mut total) = (vec![], 0u64);
    for _ in 0..1024 {
        let h = r.read_some(p, 4);
        if h.len() < 4 {
            break;
        }
        let (last, ty, n) = (h[0] & 0x80 != 0, h[0] & 0x7f, be32(&h, 0) as u64 & 0xff_ffff);
        match ty {
            0 => info = r.read_some(p + 4, n.min(64) as usize),
            4 => {
                let b = r.read_some(p + 4, n.min(1 << 20) as usize);
                let mut c = Cur::new(&b);
                let k = c.lu32() as usize;
                let v = text(c.take(k));
                meta::put(&mut meta, "encoder", v);
                for _ in 0..c.lu32().min(1024) {
                    let k = c.lu32() as usize;
                    let s = text(c.take(k));
                    if !c.ok {
                        break;
                    }
                    if let Some((k, v)) = s.split_once('=') {
                        meta::put(&mut meta, &k.to_ascii_lowercase(), v);
                    }
                }
            }
            _ => {}
        }
        p = p.saturating_add(4 + n);
        if last {
            break;
        }
    }
    ensure!(info.len() >= 18, "FLAC file without STREAMINFO");
    let mut b = Bits::new(&info[10..]);
    let (rate, ch, bits) = (b.u(20), b.u(3) + 1, b.u(5) + 1);
    total = total.max((b.u(4) as u64) << 32 | b.u(32) as u64);
    ensure!(rate > 0, "FLAC file with a bad sample rate");
    let a = AudioDesc { sample_rate: rate as f64, channels: ch, bits, signed: true, frames_per_packet: be16(&info, 2) as u32, layout_tag: layout(ch), cookie: info.clone(), ..Default::default() };
    let mut t = track("flac", *b"fLaC", a);
    if total == 0 {
        // written to a pipe
        total = flac_total(&r, p, be16(&info, 0) as u64).unwrap_or(0);
    }
    t.duration = Time::from_scale(total as i64, rate as i64);
    Ok(container(r, "flac", t, meta))
}
/// Samples of a FLAC stream whose header does not tell: the last frame says where it begins and how long it is.
fn flac_total(r: &Reader, first: u64, block: u64) -> Option<u64> {
    for back in [64 << 10, 1 << 20, 16 << 20] {
        let at = r.len.saturating_sub(back).max(first);
        let b = r.read_some(at, (r.len - at) as usize);
        if let Some(n) = (0..b.len().saturating_sub(5)).rev().find_map(|i| flac_frame(&b[i..], block)) {
            return Some(n);
        }
        if at == first {
            break;
        }
    }
    None
}
/// End of a frame in samples, when a frame header (RFC 9639) begins here.
fn flac_frame(b: &[u8], block: u64) -> Option<u64> {
    if b[0] != 0xff || b[1] & 0xfe != 0xf8 || b[2] >> 4 == 0 || b[2] & 15 == 15 || b[3] >> 4 > 10 || b[3] & 1 != 0 {
        return None;
    }
    // frame or sample number, coded like UTF-8
    let n = (b[4].leading_ones() as usize).max(1);
    if n > 7 || b[4].leading_ones() == 1 {
        return None;
    }
    let mut v = if b[4] < 0x80 { b[4] as u64 } else { b[4] as u64 & (0x7f >> n) };
    for x in b.get(5..4 + n)? {
        if x >> 6 != 2 {
            return None;
        }
        v = v << 6 | (x & 63) as u64;
    }
    let mut k = 4 + n;
    let size = match b[2] >> 4 {
        1 => 192,
        c @ 2..=5 => 576 << (c - 2),
        6 => {
            k += 1;
            *b.get(k - 1)? as u64 + 1
        }
        7 => {
            k += 2;
            be16(b, k - 2) as u64 + 1
        }
        c => 256 << (c - 8),
    };
    k += match b[2] & 15 { 12 => 1, 13 | 14 => 2, _ => 0 };
    let crc = b.get(..k)?.iter().fold(0u8, |c, x| (0..8).fold(c ^ x, |c, _| if c & 0x80 != 0 { c << 1 ^ 7 } else { c << 1 }));
    (Some(&crc) == b.get(k)).then(|| if b[1] & 1 == 1 { v + size } else { v * block + size })
}
/// ID3v2 text frames; returns the tag size.
pub(crate) fn id3(h: &[u8], m: &mut BTreeMap<String, String>) -> u64 {
    if h.len() < 10 || !h.starts_with(b"ID3") {
        return 0;
    }
    let ss = |b: &[u8]| b.iter().take(4).fold(0u32, |a, x| a << 7 | (*x & 127) as u32);
    let size = ss(&h[6..]) as u64 + 10 + if h[5] & 0x10 != 0 { 10 } else { 0 };
    let mut c = Cur::new(&h[10..]);
    while c.left() >= 10 {
        let (k, n) = (c.tag(), if h[3] >= 4 { ss(c.take(4)) } else { c.u32() } as usize);
        c.skip(2);
        if k[0] == 0 || n == 0 || n > c.left() {
            break;
        }
        let v = c.take(n);
        let key = match &k { b"TIT2" => "title", b"TPE1" => "artist", b"TALB" => "album", b"TDRC" | b"TYER" => "date", b"TSSE" => "encoder", _ => continue };
        let s = match v[0] {
            1 if v.len() > 3 => if v[1] == 0xfe { utf16be(&v[3..]) } else { utf16le(&v[3..]) },
            2 => utf16be(&v[1..]),
            _ => text(&v[1..]),
        };
        meta::put(m, key, s);
    }
    size
}
/// Where the file's tags end, and what lies there.
fn behind_tags(r: &Reader, meta: &mut BTreeMap<String, String>) -> (u64, Vec<u8>) {
    let at = id3(&r.read_some(0, 1 << 16), meta).min(r.len);
    let mut h = r.read_some(at, 8192);
    // padding after the tag
    let z = h.iter().take_while(|b| **b == 0).count();
    h.drain(..z);
    (at + z as u64, h)
}
pub(crate) fn mpa_at(r: &Reader) -> Option<(u64, Mpa)> {
    let (at, h) = behind_tags(r, &mut BTreeMap::new());
    mpa_start(r, at, &h)
}
fn mp3(r: Reader) -> Result<Container> {
    let mut meta = BTreeMap::new();
    let (at, h) = behind_tags(&r, &mut meta);
    if h.starts_with(b"fLaC") {
        return flac(r, at, meta);
    }
    if let Some(n) = adts_len(&h).filter(|n| adts_len(&r.read_some(at + *n as u64, 9)).is_some()) {
        let _ = n;
        return adts(r, at, meta);
    }
    let (at, f) = mpa_start(&r, at, &h).context("no MPEG audio frames found")?;
    let a = AudioDesc { sample_rate: f.rate as f64, channels: f.channels, signed: true, frames_per_packet: f.samples, layout_tag: layout(f.channels), ..Default::default() };
    let mut t = track(if f.layer == 3 { "mp3" } else { "mp2" }, if f.layer == 3 { *b".mp3" } else { *b".mp2" }, a);
    let (total, added, _) = mpa::sound(&r, at, &f);
    t.duration = Time::from_scale(total.min(1 << 50) as i64, f.rate as i64);
    if f.layer == 3 {
        // what is not sound is taken off: of the decoder always, of the encoder where the file says it
        meta::put(&mut meta, "sound.priming", added.map_or("decoder 529, encoder unknown".into(), |a| format!("decoder 529, encoder {} and {}", a.0, a.1)));
    }
    Ok(container(r, "mp3", t, meta))
}
fn adts(r: Reader, at: u64, meta: BTreeMap<String, String>) -> Result<Container> {
    let h = r.read_some(at, 9);
    let (prof, sf, ch) = (be16(&h, 2) >> 14, be16(&h, 2) >> 10 & 15, be16(&h, 2) >> 6 & 7);
    let rate = codec::AAC_RATES.get(sf as usize).copied().unwrap_or(48000);
    let cfg = (prof + 1) << 11 | sf << 7 | ch << 3;
    let channels = if ch == 7 { 8 } else { ch.max(1) as u32 };
    let a = AudioDesc { sample_rate: rate as f64, channels, signed: true, frames_per_packet: 1024, layout_tag: layout(channels), cookie: crate::matroska::make_esds(&cfg.to_be_bytes()), ..Default::default() };
    let mut t = track("aac", *b"mp4a", a);
    let (mut v, mut p, mut k) = (vec![], 0i64, at);
    let (mut win, mut win_at) = (vec![], 0u64);
    while k + 9 <= r.len && v.len() < 4_000_000 {
        if k < win_at || k + 9 > win_at + win.len() as u64 {
            win = r.read_some(k, 1 << 20);
            win_at = k;
        }
        let b = &win[(k - win_at) as usize..];
        let Some(n) = adts_len(b) else { break };
        let hdr = if b[1] & 1 == 0 { 9 } else { 7 };
        if n <= hdr || k + n as u64 > r.len {
            break;
        }
        let dur = 1024 * ((b[6] & 3) as u32 + 1);
        v.push(Sample { offset: k + hdr as u64, size: (n - hdr) as u32, dts: p, pts: p, dur, sync: true });
        p += dur as i64;
        k += n as u64;
    }
    t.duration = Time::from_scale(p, rate as i64);
    t.samples = Arc::new(v);
    Ok(container(r, "aac", t, meta))
}
