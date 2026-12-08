//! ISO-BMFF / QuickTime: MP4, MOV, M4A, 3GP, CMAF. `mdat` is never read except for a few bytes of first samples (codec headers, timecode, metadata).
use crate::bytes::*;
use crate::codec;
use crate::*;

/// Upper bound for a movie header we load (a 24 h, 60 fps, 8-track movie needs about 100 MB).
const MAX_MOOV: u64 = 192 << 20;
const MAX_SAMPLES: usize = 6_000_000;
/// PCM and other constant-bitrate audio is described as runs of frames, at most this many frames each.
const PCM_RUN: u32 = 1 << 16;

// ------------------------------------------------------------------ boxes
#[derive(Copy, Clone, Debug)]
pub struct Bx<'a> {
    pub t: [u8; 4],
    pub d: &'a [u8],
}
/// Iterates sibling boxes; stops at the first malformed one and clips overlong ones.
#[derive(Clone)]
pub struct Boxes<'a>(pub &'a [u8]);
impl<'a> Iterator for Boxes<'a> {
    type Item = Bx<'a>;
    fn next(&mut self) -> Option<Bx<'a>> {
        let b = self.0;
        if b.len() < 8 {
            return None;
        }
        let t: [u8; 4] = [b[4], b[5], b[6], b[7]];
        let (hdr, size) = match be32(b, 0) {
            1 => (16, be64(b, 8)),
            0 => (8, b.len() as u64),
            s => (8usize, s as u64),
        };
        if size < hdr as u64 || b.len() < hdr {
            self.0 = &[];
            return None;
        }
        let end = size.min(b.len() as u64) as usize;
        self.0 = &b[end..];
        Some(Bx { t, d: &b[hdr..end] })
    }
}
pub fn child<'a>(d: &'a [u8], t: &[u8; 4]) -> Option<&'a [u8]> { Boxes(d).find(|b| b.t == *t).map(|b| b.d) }
/// `meta` is a FullBox in ISO files and a plain container in QuickTime.
pub fn meta_children(d: &[u8]) -> &[u8] { if d.get(4..8) == Some(b"hdlr") || d.get(4..8) == Some(b"keys") || d.get(4..8) == Some(b"ilst") { d } else { d.get(4..).unwrap_or(&[]) } }

#[derive(Default)]
struct Top {
    ftyp: Vec<u8>,
    moov: Option<(u64, u64)>,
    moofs: Vec<(u64, u64, u64)>,
    /// meta / uuid / udta / free boxes at file level: (type, payload offset, payload size).
    extra: Vec<([u8; 4], u64, u64)>,
    truncated: bool,
}
fn scan(r: &Reader) -> Top {
    let mut o = Top::default();
    let mut pos = 0u64;
    let mut win = Peek::new(r, 512);
    for _ in 0..1_200_000 {
        if pos.saturating_add(8) > r.len {
            break;
        }
        let h = win.get(pos, 16);
        let t: [u8; 4] = h.get(4..8).and_then(|s| s.first_chunk()).copied().unwrap_or_default();
        let (hdr, size) = match be32(h, 0) {
            1 => (16u64, be64(h, 8)),
            0 => (8, r.len - pos),
            s => (8, s as u64),
        };
        if size < hdr || h.len() < hdr as usize || !t.iter().all(|c| (32..127).contains(c) || *c == 0xa9) {
            break;
        }
        o.truncated |= pos.saturating_add(size) > r.len;
        let end = pos.saturating_add(size).min(r.len);
        let (p, n) = (pos + hdr, end.saturating_sub(pos + hdr));
        match &t {
            b"ftyp" => o.ftyp = r.read_some(p, n.min(256) as usize),
            b"moov" if o.moov.is_none() => o.moov = Some((p, n)),
            b"moof" => o.moofs.push((pos, p, n)),
            b"meta" | b"uuid" | b"udta" if o.extra.len() < 64 => o.extra.push((t, p, n)),
            _ => {}
        }
        pos = end;
    }
    if o.moov.is_none() {
        o.moov = find_moov(r, pos);
    }
    o
}
/// Last resort for wrong mdat sizes: look for a movie header near the point where parsing failed and at the end of the file.
fn find_moov(r: &Reader, from: u64) -> Option<(u64, u64)> {
    const W: u64 = 16 << 20;
    for start in [r.len.saturating_sub(W), from.min(r.len)] {
        let b = r.read_some(start, W.min(r.len) as usize);
        let mut at = 0;
        while let Some(i) = b.get(at..).and_then(|s| find(s, b"moov")) {
            let i = at + i;
            at = i + 4;
            if i >= 4 && b.get(i + 8..i + 12) == Some(b"mvhd") {
                let size = be32(&b, i - 4) as u64;
                let p = start + i as u64 + 4;
                if size >= 100 {
                    return Some((p, (size - 8).min(r.len - p)));
                }
            }
        }
    }
    None
}

// ------------------------------------------------------------------ track structures
#[derive(Copy, Clone, Debug)]
struct Edit {
    dur: u64,
    /// Media time, -1 = empty edit.
    mt: i64,
    rate: i32,
}
#[derive(Default, Clone)]
struct Stbl<'a> {
    stsd: &'a [u8],
    stts: &'a [u8],
    ctts: &'a [u8],
    stsc: &'a [u8],
    stsz: &'a [u8],
    stz2: &'a [u8],
    stco: &'a [u8],
    co64: &'a [u8],
    stss: Option<&'a [u8]>,
    stps: &'a [u8],
    sgpd: Vec<&'a [u8]>,
    sbgp: Vec<&'a [u8]>,
}
#[derive(Default)]
struct Trak<'a> {
    id: u32,
    flags: u32,
    matrix: [f64; 4],
    tw: f64,
    th: f64,
    ts: i64,
    mdur: u64,
    lang: String,
    /// Extended language tag ("zh-Hans"): more than the three letters say.
    tag: String,
    handler: [u8; 4],
    edits: Vec<Edit>,
    refs: Vec<([u8; 4], Vec<u32>)>,
    st: Stbl<'a>,
    external: bool,
    premultiplied: bool,
    projection: String,
    reel: String,
    trex: Trex,
    samples: Vec<Sample>,
    next_dts: i64,
    fragmented: bool,
    descs: Vec<Desc>,
    /// (first sample, stsd index) runs.
    runs: Vec<(u32, u32)>,
    truncated: bool,
}
#[derive(Copy, Clone, Default)]
struct Trex { dur: u32, size: u32, flags: u32 }
/// One parsed sample entry.
#[derive(Clone, Debug, Default)]
pub struct Desc {
    pub fourcc: [u8; 4],
    pub codec: String,
    pub atoms: Vec<(String, Vec<u8>)>,
    pub framing: Framing,
    pub video: Option<VideoDesc>,
    pub audio: Option<AudioDesc>,
    pub tc: Option<(FrameRate, bool)>,
    /// QuickTime clean aperture / pixel aspect were explicit.
    has_pasp: bool,
    /// Bytes and frames per packet for constant-bitrate audio.
    cbr: Option<(u32, u32)>,
    reel: String,
}

fn mat2(m: &[u8]) -> [f64; 4] { [0, 4, 12, 16].map(|o| be32(m, o) as i32 as f64 / 65536.0) }
fn lang(code: u16) -> String {
    match code {
        0x55c4 | 0x7fff => "und".into(),
        c if c < 0x400 => match c {
            0 => "eng",
            1 => "fra",
            2 => "deu",
            3 => "ita",
            4 => "nld",
            5 => "swe",
            6 => "spa",
            11 => "jpn",
            19 => "zho",
            23 => "kor",
            32 => "rus",
            33 => "zho",
            _ => "und",
        }
        .into(),
        c => [10, 5, 0].iter().map(|s| (((c >> s) & 31) as u8 + 0x60) as char).collect::<String>().chars().filter(|c| c.is_ascii_lowercase()).collect(),
    }
}
fn full(b: &[u8]) -> Cur<'_> { Cur::new(b.get(4..).unwrap_or(&[])) }
fn ver(b: &[u8]) -> u8 { b.first().copied().unwrap_or(0) }

fn parse_trak<'a>(d: &'a [u8]) -> Trak<'a> {
    let mut t = Trak { matrix: [1., 0., 0., 1.], ts: 1, ..Default::default() };
    for b in Boxes(d) {
        match &b.t {
            b"tkhd" => {
                t.flags = be32(b.d, 0) & 0xff_ffff;
                let mut c = full(b.d);
                let v1 = ver(b.d) == 1;
                c.skip(if v1 { 16 } else { 8 });
                t.id = c.u32();
                c.skip(if v1 { 12 } else { 8 } + 16);
                t.matrix = mat2(c.take(36));
                t.tw = c.u32() as f64 / 65536.0;
                t.th = c.u32() as f64 / 65536.0;
            }
            b"edts" => {
                if let Some(e) = child(b.d, b"elst") {
                    let mut c = full(e);
                    let n = c.u32().min(100_000);
                    for _ in 0..n {
                        let (dur, mt) = if ver(e) == 1 { (c.u64(), c.i64()) } else { (c.u32() as u64, c.i32() as i64) };
                        let rate = c.i32();
                        if !c.ok {
                            break;
                        }
                        t.edits.push(Edit { dur, mt, rate });
                    }
                }
            }
            b"uuid" => crate::around::uuid(b.d, &mut t.projection),
            b"tref" => t.refs = Boxes(b.d).take(64).map(|x| (x.t, x.d.as_chunks::<4>().0.iter().take(256).map(|c| be32(c, 0)).collect())).collect(),
            b"mdia" => {
                for m in Boxes(b.d) {
                    match &m.t {
                        b"mdhd" => {
                            let mut c = full(m.d);
                            let v1 = ver(m.d) == 1;
                            c.skip(if v1 { 16 } else { 8 });
                            t.ts = (c.u32() as i64).max(1);
                            t.mdur = if v1 { c.u64() } else { c.u32() as u64 };
                            t.lang = lang(c.u16());
                        }
                        b"elng" => {
                            let tag = m.d.get(4..).unwrap_or(&[]).split(|b| *b == 0).next().unwrap_or(&[]);
                            if (2..=64).contains(&tag.len()) && tag.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-') {
                                t.tag = String::from_utf8_lossy(tag).into_owned()
                            }
                        }
                        b"hdlr" => t.handler = m.d.get(8..12).and_then(|s| s.first_chunk()).copied().unwrap_or_default(),
                        b"minf" => {
                            for x in Boxes(m.d) {
                                match &x.t {
                                    b"stbl" => t.st = stbl(x.d),
                                    b"dinf" => t.external = child(x.d, b"dref").is_some_and(|r| be32(r, 4) == 1 && Boxes(r.get(8..).unwrap_or(&[])).next().is_some_and(|e| be32(e.d, 0) & 1 == 0 && e.d.len() > 16)),
                                    // "alpha premultiplied with white", ".. with black"
                                    b"vmhd" => t.premultiplied = x.d.len() >= 6 && matches!(be16(x.d, 4), 0x101 | 0x102),
                                    b"gmhd" => {
                                        // tmcd/tcmi carries no reel; the name lives in the sample entry
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    t
}
fn stbl(d: &[u8]) -> Stbl<'_> {
    let mut s = Stbl::default();
    for b in Boxes(d) {
        match &b.t {
            b"stsd" => s.stsd = b.d,
            b"stts" => s.stts = b.d,
            b"ctts" => s.ctts = b.d,
            b"stsc" => s.stsc = b.d,
            b"stsz" => s.stsz = b.d,
            b"stz2" => s.stz2 = b.d,
            b"stco" => s.stco = b.d,
            b"co64" => s.co64 = b.d,
            b"stss" => s.stss = Some(b.d),
            b"stps" => s.stps = b.d,
            b"sgpd" if s.sgpd.len() < 16 => s.sgpd.push(b.d),
            b"sbgp" if s.sbgp.len() < 16 => s.sbgp.push(b.d),
            _ => {}
        }
    }
    s
}

// ------------------------------------------------------------------ sample entries
fn parse_stsd(t: &Trak, mmat: &[f64; 4]) -> Vec<Desc> {
    let d = t.st.stsd;
    let n = be32(d, 4).min(256) as usize;
    Boxes(d.get(8..).unwrap_or(&[]))
        .take(n)
        .map(|b| match &t.handler {
            b"soun" => audio_entry(b, ver(d), t),
            b"tmcd" => tmcd_entry(b),
            b"vide" | b"pict" | b"auxv" => video_entry(b, t, mmat),
            // a broken or missing handler: guess from the entry itself
            _ if t.handler == [0; 4] && codec::is_video_fourcc(&b.t) => video_entry(b, t, mmat),
            _ if t.handler == [0; 4] && codec::is_audio_fourcc(&b.t) => audio_entry(b, ver(d), t),
            // timed metadata says by keys what it is
            _ if b.t == *b"mebx" => Desc { fourcc: b.t, codec: "mebx".into(), atoms: child(b.d.get(8..).unwrap_or(&[]), b"keys").map(|k| ("keys".to_string(), k[..k.len().min(1 << 16)].to_vec())).into_iter().collect(), ..Default::default() },
            _ => Desc { fourcc: b.t, codec: fcc(&b.t).trim().to_string(), ..Default::default() },
        })
        .collect()
}
fn video_entry(b: Bx, t: &Trak, mmat: &[f64; 4]) -> Desc {
    let mut c = Cur::new(b.d);
    c.skip(24);
    let (w, h) = (c.u16() as u32, c.u16() as u32);
    c.skip(14);
    let name = c.take(32);
    let name = name.first().and_then(|n| name.get(1..1 + *n as usize)).map(text).unwrap_or_default();
    let (depth, ctab) = (c.u16(), c.i16());
    let mut ext = c.rest();
    let mut table: &[u8] = &[];
    if ctab == 0 && matches!(depth, 1..=8 | 33..=40) && ext.len() >= 8 && ext.get(4..8).is_some_and(|x| !x.iter().all(u8::is_ascii_alphanumeric)) {
        let n = 8 + (be16(ext, 6) as usize + 1) * 8;
        (table, ext) = (ext.get(..n).unwrap_or(ext), ext.get(n..).unwrap_or(&[]));
    }
    let mut o = Desc { fourcc: b.t, ..Default::default() };
    let mut v = VideoDesc { coded_w: w, coded_h: h, par: (1, 1), premultiplied: t.premultiplied, projection: t.projection.clone(), ..Default::default() };
    (v.rotation, v.mirrored) = orientation(&t.matrix, mmat);
    for x in Boxes(ext) {
        let d = x.d;
        match &x.t {
            b"sinf" => {
                if let Some(f) = child(d, b"frma").and_then(|f| f.first_chunk::<4>()) {
                    o.fourcc = *f;
                }
            }
            b"pasp" => {
                let (a, b) = (be32(d, 0), be32(d, 4));
                if a > 0 && b > 0 && a < 1 << 20 && b < 1 << 20 {
                    v.par = (a, b);
                    o.has_pasp = true;
                }
            }
            b"clap" => {
                let f = |i: usize| { let (n, q) = (be32(d, i) as i32 as f64, be32(d, i + 4) as i32 as f64); if q == 0. { f64::NAN } else { n / q } };
                let (cw, ch, x, y) = (f(0), f(8), f(16), f(24));
                if cw >= 1. && ch >= 1. && x.is_finite() && y.is_finite() && cw <= w as f64 && ch <= h as f64 {
                    let r = [(w as f64 - cw) / 2. + x, (h as f64 - ch) / 2. + y, cw, ch];
                    if r[0] >= -0.5 && r[1] >= -0.5 && r[0] + cw <= w as f64 + 0.5 && r[1] + ch <= h as f64 + 0.5 {
                        v.clap = Some([r[0].max(0.), r[1].max(0.), cw, ch]);
                    }
                }
            }
            b"vexu" | b"hfov" | b"sv3d" | b"st3d" => crate::around::entry(&x.t, d, &mut v),
            b"colr" => codec::colr(d, &mut v.tags),
            b"logs" => v.tags.log_transfer = text(d),
            b"mdcv" => codec::mdcv(d, &mut v.tags),
            b"clli" => (v.tags.max_cll, v.tags.max_fall) = (be16(d, 0) as f32, be16(d, 2) as f32),
            // VP9 carries version/flags here
            b"SmDm" => codec::mdcv(d.get(4..).unwrap_or(&[]), &mut v.tags),
            b"CoLL" => (v.tags.max_cll, v.tags.max_fall) = (be16(d, 4) as f32, be16(d, 6) as f32),
            b"fiel" => {
                let (n, ord) = (d.first().copied().unwrap_or(1), d.get(1).copied().unwrap_or(0));
                v.interlaced = n == 2;
                v.top_field_first = n == 2 && matches!(ord, 1 | 9 | 0);
            }
            _ => {}
        }
        if x.t != [0; 4] && o.atoms.len() < 64 && d.len() <= 1 << 20 {
            o.atoms.push((fcc(&x.t), d.to_vec()));
        }
    }
    if !o.has_pasp && w > 0 && h > 0 && t.tw >= 1. && t.th >= 1. {
        // presentation size without pasp: trust it only when the aspect clearly differs
        let (cw, ch) = v.clap.map_or((w as f64, h as f64), |c| (c[2], c[3]));
        let a = (t.tw / t.th) / (cw / ch);
        // a track as large as the whole raster says nothing about the pixels of its clean aperture
        let whole = v.clap.is_some() && (0.98..=1.02).contains(&((t.tw / t.th) / (w as f64 / h as f64)));
        if !whole && !(0.98..=1.02).contains(&a) && (0.2..5.).contains(&a) {
            let (n, q) = small_ratio((a * 10000.).round() / 10000.).filter(|r| r.1 <= 256).unwrap_or(((a * 1000.).round() as i64, 1000));
            v.par = (n as u32, q as u32);
        }
    }
    if o.fourcc == *b"rle " {
        // QuickTime Animation: depth, colour table ID and the table that follows it (QuickTime File Format, Video Sample Description)
        o.atoms.push((codec::ANIMATION.into(), [&depth.to_be_bytes()[..], &ctab.to_be_bytes(), table].concat()));
    }
    o.codec = codec::video_codec(&o.fourcc, &o.atoms, &name);
    o.framing = codec::framing_for(&o.codec, &o.atoms);
    codec::describe_video(&mut v, &o.fourcc, &o.codec, &o.atoms, depth);
    // H.264 whose parameters say no cropping codes whole macroblocks: a sample entry that is smaller by less than one says what is shown, from the top left
    // (its width and height are "the maximum visual width and height", ISO/IEC 14496-12, 12.1.3, the visual sample entry; Canon's cameras write 1920 by 1080 over 1088 coded lines)
    if o.codec == "h264" && v.clap.is_none() && w > 0 && h > 0 && (v.coded_w, v.coded_h) != (w, h) {
        let less = |a: u32, b: u32| a <= b && b - a < 16 && b % 16 == 0;
        if less(w, v.coded_w) && less(h, v.coded_h) {
            v.clap = Some([0., 0., w as f64, h as f64]);
        }
    }
    o.video = Some(v);
    o
}
/// Clockwise rotation and mirroring (mirror is applied to the coded picture first, then the rotation).
fn orientation(t: &[f64; 4], m: &[f64; 4]) -> (u16, bool) {
    // row vectors: [x y] * track * movie
    let a = [t[0] * m[0] + t[1] * m[2], t[0] * m[1] + t[1] * m[3], t[2] * m[0] + t[3] * m[2], t[2] * m[1] + t[3] * m[3]];
    let mir = a[0] * a[3] - a[1] * a[2] < 0.;
    let th = if mir { (-a[1]).atan2(-a[0]) } else { a[1].atan2(a[0]) };
    (((th.to_degrees() / 90.).round() as i32).rem_euclid(4) as u16 * 90, mir)
}
fn tmcd_entry(b: Bx) -> Desc {
    let mut c = Cur::new(b.d);
    c.skip(12);
    let flags = c.u32();
    let (ts, dur, n) = (c.u32(), c.u32(), c.u8());
    c.skip(1);
    let mut o = Desc { fourcc: b.t, codec: "timecode".into(), ..Default::default() };
    // flag 8: a plain counter, not time code
    if c.ok && ts > 0 && dur > 0 && flags & 8 == 0 {
        let f = ts as f64 / dur as f64;
        // counters store one unit per second in some files; fall back to the frame count
        let rate = FrameRate::from_f64(f).filter(|r| n == 0 || (r.nominal() - n as i64).abs() <= 1 || r.nominal() % n.max(1) as i64 == 0);
        let rate = rate.or_else(|| FrameRate::from_f64(n as f64)).or_else(|| FrameRate::from_f64(f));
        o.tc = rate.map(|r| (r, flags & 1 != 0 && r.den == 1001 && r.nominal() % 30 == 0));
    }
    for x in Boxes(c.rest()) {
        if x.t == *b"name" {
            o.reel = text(x.d.get(4..4 + be16(x.d, 0) as usize).unwrap_or(&[]));
        }
    }
    o
}
fn audio_entry(b: Bx, stsd_ver: u8, t: &Trak) -> Desc {
    let mut c = Cur::new(b.d);
    c.skip(8);
    let v = c.u16();
    c.skip(6);
    let (mut ch, mut bits) = (c.u16() as u32, c.u16() as u32);
    let comp = c.i16();
    c.skip(2);
    let mut rate = c.u32() as f64 / 65536.0;
    let mut o = Desc { fourcc: b.t, ..Default::default() };
    let mut a = AudioDesc::default();
    let (mut spp, mut bpp, mut bpf) = (0u32, 0u32, 0u32);
    let mut lpcm_flags = None;
    if stsd_ver == 0 && v == 1 {
        (spp, bpp, bpf) = (c.u32(), c.u32(), c.u32());
        c.skip(4);
    } else if stsd_ver == 0 && v == 2 {
        c.skip(4);
        rate = c.f64();
        ch = c.u32();
        c.skip(4);
        bits = c.u32();
        lpcm_flags = Some(c.u32());
        bpf = c.u32();
        spp = c.u32();
    }
    let ext = c.rest();
    let mut enda = None;
    let mut asc = None;
    let mut walk = vec![(ext, 0)];
    while let Some((d, depth)) = walk.pop() {
        for x in Boxes(d).take(64) {
            match &x.t {
                b"wave" | b"sinf" if depth < 3 => walk.push((x.d, depth + 1)),
                b"frma" => {
                    if let Some(f) = x.d.first_chunk::<4>() {
                        o.fourcc = *f;
                    }
                }
                b"enda" => enda = Some(be16(x.d, 0) & 0xff != 0),
                b"pcmC" => {
                    a.big_endian = x.d.get(4).copied().unwrap_or(0) & 1 == 0;
                    bits = x.d.get(5).copied().unwrap_or(0) as u32;
                    enda = Some(!a.big_endian);
                }
                b"chan" => a.layout_tag = chan_tag(x.d.get(4..).unwrap_or(&[]), ch),
                // spatial audio of Google: version, periphonic, order, ACN, SN3D, channels
                b"SA3D" if x.d.get(..2) == Some(&[0, 0]) && x.d.get(6..8) == Some(&[0, 0]) && be32(x.d, 8) == ch => a.layout_tag = 190 << 16 | ch & 0xffff,
                // Apple Positional Audio: what its decoder is told
                b"dapa" => a.cookie = [&(x.d.len() as u32 + 8).to_be_bytes()[..], b"dapa", x.d].concat(),
                b"srat" => rate = be32(x.d, 4) as f64,
                b"esds" => asc = Some(x.d.get(4..).unwrap_or(&[])),
                _ => {}
            }
            if x.t != [0; 4] && o.atoms.len() < 32 && x.d.len() <= 1 << 20 && !matches!(&x.t, b"wave") && o.atoms.iter().all(|a| a.0 != fcc(&x.t)) {
                o.atoms.push((fcc(&x.t), x.d.to_vec()));
            }
        }
    }
    if !rate.is_finite() || rate < 1. || rate > 1e7 {
        rate = t.ts as f64;
    }
    ch = ch.min(4096);
    bits = bits.min(64);
    (a.sample_rate, a.channels, a.bits) = (rate, ch, bits);
    codec::describe_audio(&mut o, &mut a, asc, enda, lpcm_flags, (spp, bpp, bpf), comp, t.ts);
    if a.layout_tag == 0 {
        a.layout_tag = match a.channels {
            1 => 100 << 16 | 1,
            2 => 101 << 16 | 2,
            _ => 0,
        };
    }
    o.cbr = codec::cbr_layout(&o.codec, &o.fourcc, &a, (spp, bpp, bpf), v);
    o.audio = Some(a);
    o
}
/// CoreAudio channel layout tag from a `chan` payload (bitmaps and explicit labels are folded into the common tags).
fn chan_tag(d: &[u8], ch: u32) -> u32 {
    let (tag, map, n) = (be32(d, 0), be32(d, 4), be32(d, 8).min(64));
    match tag {
        0 => {
            let labels: Vec<u32> = (0..n as usize).map(|i| be32(d, 12 + i * 20)).collect();
            match labels.as_slice() {
                [42] | [3] => 100 << 16 | 1,
                [1, 2] => 101 << 16 | 2,
                [1, 2, 3, 4, 5, 6] => 121 << 16 | 6,
                [1, 2, 3, 4, 33, 34, 5, 6] | [1, 2, 3, 4, 5, 6, 33, 34] => 128 << 16 | 8,
                _ => 0,
            }
        }
        0x1_0000 => match map {
            3 => 101 << 16 | 2,
            4 => 100 << 16 | 1,
            0x3f | 0x60f => 121 << 16 | 6,
            0x63f => 128 << 16 | 8,
            0xff => 126 << 16 | 8,
            _ => 0,
        },
        t if t & 0xffff == ch => t,
        _ => 0,
    }
}

// ------------------------------------------------------------------ sample tables
/// Run-length (count, value) table.
#[derive(Clone)]
struct Runs<'a> {
    b: &'a [u8],
    left: u32,
    val: u32,
}
impl<'a> Runs<'a> {
    fn new(d: &'a [u8]) -> Self {
        let b = d.get(8..).unwrap_or(&[]);
        Runs { b: &b[..(be32(d, 4) as usize).min(b.len() / 8) * 8], left: 0, val: 0 }
    }
    #[inline]
    fn next(&mut self) -> Option<u32> {
        while self.left == 0 {
            let (h, t) = self.b.split_first_chunk::<8>()?;
            (self.left, self.val, self.b) = (be32(h, 0), be32(h, 4), t);
        }
        self.left -= 1;
        Some(self.val)
    }
    /// Sum of the next n values (the last value repeats past the end).
    fn advance(&mut self, mut n: u64) -> i64 {
        let mut s = 0i64;
        while n > 0 {
            if self.left == 0 {
                match self.b.split_first_chunk::<8>() {
                    Some((h, t)) => (self.left, self.val, self.b) = (be32(h, 0), be32(h, 4), t),
                    None => return s.saturating_add((n as i64).saturating_mul(delta(self.val) as i64)),
                }
                continue;
            }
            let k = n.min(self.left as u64);
            s = s.saturating_add((k as i64).saturating_mul(delta(self.val) as i64));
            self.left -= k as u32;
            n -= k;
        }
        s
    }
}
/// Negative or absurd stts deltas are treated as one tick.
#[inline]
fn delta(v: u32) -> u32 { if v > i32::MAX as u32 { 1 } else { v } }
enum Sizes<'a> {
    Uniform(u32, usize),
    T32(&'a [u8]),
    Compact(&'a [u8], u8, usize),
}
impl<'a> Sizes<'a> {
    fn new(st: &Stbl<'a>) -> Self {
        if st.stsz.len() >= 12 {
            let (u, n) = (be32(st.stsz, 4), be32(st.stsz, 8) as usize);
            if u != 0 {
                return Sizes::Uniform(u, n);
            }
            let b = &st.stsz[12..];
            return Sizes::T32(&b[..n.min(b.len() / 4) * 4]);
        }
        if st.stz2.len() >= 12 {
            let (f, n) = (st.stz2[7], be32(st.stz2, 8) as usize);
            let b = &st.stz2[12..];
            if matches!(f, 4 | 8 | 16) {
                return Sizes::Compact(b, f, n.min(b.len() * 8 / f as usize));
            }
        }
        Sizes::Uniform(0, 0)
    }
    fn len(&self) -> usize { match self { Sizes::Uniform(_, n) | Sizes::Compact(_, _, n) => *n, Sizes::T32(b) => b.len() / 4 } }
    #[inline]
    fn get(&self, i: usize) -> u32 {
        match self {
            Sizes::Uniform(u, _) => *u,
            Sizes::T32(b) => be32(b, i * 4),
            Sizes::Compact(b, 16, _) => be16(b, i * 2) as u32,
            Sizes::Compact(b, 8, _) => b.get(i).copied().unwrap_or(0) as u32,
            Sizes::Compact(b, _, _) => { let v = b.get(i / 2).copied().unwrap_or(0); (if i & 1 == 0 { v >> 4 } else { v & 15 }) as u32 }
        }
    }
}
/// Calls f(chunk offset, samples in chunk, stsd index) for every chunk until it returns false.
fn for_chunks(st: &Stbl, mut f: impl FnMut(u64, u32, u32) -> bool) {
    let (tab, w) = if st.co64.len() > 8 { (st.co64, 8) } else { (st.stco, 4) };
    let b = tab.get(8..).unwrap_or(&[]);
    let n = (be32(tab, 4) as usize).min(b.len() / w);
    let sb = st.stsc.get(8..).unwrap_or(&[]);
    let mut sc = sb[..(be32(st.stsc, 4) as usize).min(sb.len() / 12) * 12].as_chunks::<12>().0.iter().peekable();
    let (mut spc, mut sdi) = (1, 1);
    for i in 0..n {
        while sc.peek().is_some_and(|e| be32(*e, 0) as usize <= i + 1) {
            if let Some(e) = sc.next() {
                (spc, sdi) = (be32(e, 4), be32(e, 8));
            }
        }
        let off = if w == 8 { be64(b, i * 8) } else { be32(b, i * 4) as u64 };
        if !f(off, spc, sdi) {
            return;
        }
    }
}
/// Expands stbl into samples with raw pts = dts + composition offset.
fn build(t: &mut Trak, file_len: u64, budget: &mut usize) {
    let st = t.st.clone();
    let sizes = Sizes::new(&st);
    let cap = sizes.len().min(MAX_SAMPLES).min(*budget);
    let mut stts = Runs::new(st.stts);
    let mut out: Vec<Sample> = Vec::new();
    let mut runs: Vec<(u32, u32)> = vec![];
    let mut trunc = false;
    let cbr = t.descs.first().and_then(|d| d.cbr);
    if let (Some((bpp, fpp)), Sizes::Uniform(u, n)) = (cbr, &sizes) {
        // every stsz entry is one PCM frame (or one packetized block for modern writers)
        let (n, u) = (*n as u64, *u as u64);
        let unit = if fpp == 1 && u > bpp as u64 { u } else { bpp as u64 };
        let per_packet = if fpp == 1 { 1 } else { fpp as u64 };
        let old = fpp > 1 && be32(st.stts, 12) == 1;
        let (mut i, mut dts) = (0u64, 0i64);
        let max = cap.max(1024).min(*budget);
        for_chunks(&st, |off, spc, sdi| {
            let k = (spc as u64).min(n - i);
            i += k;
            let bytes = if old { k.div_ceil(per_packet).saturating_mul(bpp as u64) } else { k.saturating_mul(if fpp == 1 { unit } else { u }) };
            let room = file_len.saturating_sub(off);
            let usable = bytes.min(room);
            trunc |= usable < bytes;
            let total = stts.advance(k);
            let (mut o, mut left, mut ldur) = (off, usable, if bytes == 0 { 0 } else { (total as i128 * usable as i128 / bytes as i128) as i64 });
            let mut d = dts;
            dts = dts.saturating_add(total);
            let run_bytes = ((PCM_RUN as u64 / per_packet).max(1)).saturating_mul(bpp as u64).clamp(bpp.max(1) as u64, 1 << 24);
            while left > 0 && out.len() < max {
                let sz = left.min(run_bytes) / bpp.max(1) as u64 * bpp.max(1) as u64;
                if sz == 0 {
                    break;
                }
                let dur = ((ldur as i128 * sz as i128 / left as i128) as i64).clamp(0, u32::MAX as i64);
                match out.last_mut() {
                    Some(p) if p.offset + p.size as u64 == o && p.size as u64 + sz <= run_bytes && p.dts + p.dur as i64 == d && runs.last().is_some_and(|r| r.1 == sdi) => {
                        p.size += sz as u32;
                        p.dur = p.dur.saturating_add(dur as u32);
                    }
                    _ => {
                        if runs.last().is_none_or(|r| r.1 != sdi) {
                            runs.push((out.len() as u32, sdi));
                        }
                        out.push(Sample { offset: o, size: sz as u32, dts: d, pts: d, dur: dur as u32, sync: true });
                    }
                }
                o += sz;
                left -= sz;
                ldur -= dur;
                d = d.saturating_add(dur);
            }
            i < n && out.len() < max
        });
    } else {
        let mut ctts = Runs::new(st.ctts);
        out.reserve_exact(cap);
        let (mut i, mut dts, mut shift) = (0usize, 0i64, 0i64);
        let mut last = 0u32;
        for_chunks(&st, |off, spc, sdi| {
            let mut o = off;
            if spc > 0 && runs.last().is_none_or(|r| r.1 != sdi) {
                runs.push((out.len() as u32, sdi));
            }
            for _ in 0..spc {
                if i >= cap {
                    return false;
                }
                let size = sizes.get(i);
                last = stts.next().map_or(last, delta);
                let ct = ctts.next().unwrap_or(0) as i32 as i64;
                shift = shift.max(-ct);
                let e = o.saturating_add(size as u64);
                // samples beyond the end of the file keep their place until sync flags are assigned by number
                let missing = e > file_len;
                trunc |= missing;
                out.push(Sample { offset: if missing { u64::MAX } else { o }, size, dts, pts: dts + ct, dur: last, sync: true });
                dts += last as i64;
                o = e;
                i += 1;
            }
            true
        });
        if shift > 1 << 28 {
            // corrupt ctts
            out.iter_mut().for_each(|s| s.pts = s.dts);
            shift = 0;
        }
        if let Some(ss) = st.stss {
            mark_syncs(&mut out, ss, st.stps);
            group_syncs(&mut out, &st);
        }
        if trunc {
            let kept = |n: u32, out: &[Sample]| out[..(n as usize).min(out.len())].iter().filter(|s| s.offset != u64::MAX).count() as u32;
            if runs.len() <= 64 {
                runs.iter_mut().for_each(|r| r.0 = kept(r.0, &out));
            } else {
                runs.truncate(1);
            }
            out.retain(|s| s.offset != u64::MAX);
        }
        if shift > 0 {
            out.iter_mut().for_each(|s| s.dts -= shift);
        }
        t.next_dts = dts;
    }
    *budget = budget.saturating_sub(out.len());
    (t.samples, t.runs, t.truncated) = (out, runs, trunc);
}
fn mark_syncs(out: &mut [Sample], stss: &[u8], stps: &[u8]) {
    let list = |d: &[u8]| -> Vec<u32> { let b = d.get(8..).unwrap_or(&[]); b[..(be32(d, 4) as usize).min(b.len() / 4) * 4].as_chunks::<4>().0.iter().map(|c| be32(c, 0)).collect() };
    let (a, b) = (list(stss), list(stps));
    if a.is_empty() && b.is_empty() {
        // an empty stss means "no sync samples"; the first one must still be usable
        out.iter_mut().skip(1).for_each(|s| s.sync = false);
        return;
    }
    out.iter_mut().for_each(|s| s.sync = false);
    for n in a.into_iter().chain(b) {
        if let Some(s) = (n as usize).checked_sub(1).and_then(|i| out.get_mut(i)) {
            s.sync = true;
        }
    }
    if !out.is_empty() && !out.iter().any(|s| s.sync) {
        out[0].sync = true;
    }
}

/// Random access points that are only listed as sample groups: 'rap ' (open GOP) and 'sync' with an IRAP NAL type.
fn group_syncs(out: &mut [Sample], st: &Stbl) {
    for g in &st.sbgp {
        let ty = g.get(4..8).unwrap_or(&[]);
        if ty != b"rap " && ty != b"sync" {
            continue;
        }
        let desc = st.sgpd.iter().find(|d| d.get(4..8) == Some(ty));
        let irap: Vec<bool> = match desc {
            Some(d) if ty == b"sync" => {
                let at = if ver(d) >= 1 { 12 } else { 8 };
                let step = if ver(d) == 1 { be32(d, 8).clamp(1, 64) as usize } else { 1 };
                (0..be32(d, at).min(256) as usize).map(|i| d.get(at + 4 + i * step).is_some_and(|b| (16..=21).contains(&(b & 63)))).collect()
            }
            _ => vec![true; 256],
        };
        let mut c = full(g);
        c.skip(if ver(g) == 1 { 8 } else { 4 });
        let mut at = 0usize;
        for _ in 0..c.u32() {
            let (n, i) = (c.u32() as usize, c.u32() as usize);
            if !c.ok || at >= out.len() {
                break;
            }
            let end = at.saturating_add(n).min(out.len());
            if i > 0 && irap.get(i - 1) == Some(&true) {
                out[at..end].iter_mut().for_each(|s| s.sync = true);
            }
            at = end;
        }
    }
}

// ------------------------------------------------------------------ fragments
fn moof(d: &[u8], moof_off: u64, traks: &mut [Trak], file_len: u64, budget: &mut usize) {
    let mut data_end = moof_off;
    for tf in Boxes(d).filter(|b| b.t == *b"traf") {
        let Some(h) = child(tf.d, b"tfhd") else { continue };
        let fl = be32(h, 0) & 0xff_ffff;
        let mut c = full(h);
        let id = c.u32();
        let Some(t) = traks.iter_mut().find(|t| t.id == id) else { continue };
        t.fragmented = true;
        let base = if fl & 1 != 0 { c.u64() } else if fl & 0x2_0000 != 0 { moof_off } else { data_end };
        if fl & 2 != 0 {
            let sdi = c.u32();
            if t.runs.last().is_none_or(|r| r.1 != sdi) {
                t.runs.push((t.samples.len() as u32, sdi));
            }
        }
        let mut def = t.trex;
        if fl & 8 != 0 {
            def.dur = c.u32();
        }
        if fl & 16 != 0 {
            def.size = c.u32();
        }
        if fl & 32 != 0 {
            def.flags = c.u32();
        }
        if let Some(b) = child(tf.d, b"tfdt") {
            let v = if ver(b) == 1 { be64(b, 4) } else { be32(b, 4) as u64 };
            if v < 1 << 60 {
                t.next_dts = v as i64;
            }
        }
        let mut off = base;
        for tr in Boxes(tf.d).filter(|b| b.t == *b"trun") {
            let fl = be32(tr.d, 0) & 0xff_ffff;
            let mut c = full(tr.d);
            let n = c.u32();
            if fl & 1 != 0 {
                off = base.saturating_add_signed(c.i32() as i64);
            }
            let first = (fl & 4 != 0).then(|| c.u32());
            if let (Some((_, 1)), 0, 1..) = (t.descs.first().and_then(|d| d.cbr), fl & 0xf00, def.size) {
                // PCM with one entry per frame: whole runs at once
                let (mut left, dur) = ((n as u64).min(file_len.saturating_sub(off) / def.size as u64), delta(def.dur));
                t.truncated |= left < n as u64;
                let most = (PCM_RUN as u64).min((1 << 24) / def.size as u64).max(1);
                while left > 0 && *budget > 0 {
                    let k = left.min(most) as u32;
                    t.samples.push(Sample { offset: off, size: k.saturating_mul(def.size), dts: t.next_dts, pts: t.next_dts, dur: k.saturating_mul(dur), sync: true });
                    *budget -= 1;
                    t.next_dts = (t.next_dts + k as i64 * dur as i64).min(1 << 60);
                    off += k as u64 * def.size as u64;
                    left -= k as u64;
                }
                data_end = off;
                continue;
            }
            for i in 0..n {
                if *budget == 0 || t.samples.len() >= MAX_SAMPLES {
                    return;
                }
                let dur = if fl & 0x100 != 0 { c.u32() } else { def.dur };
                let size = if fl & 0x200 != 0 { c.u32() } else { def.size };
                let flags = if fl & 0x400 != 0 { c.u32() } else if i == 0 { first.unwrap_or(def.flags) } else { def.flags };
                let ct = if fl & 0x800 != 0 { c.i32() as i64 } else { 0 };
                if !c.ok {
                    break;
                }
                let dur = delta(dur);
                let e = off.saturating_add(size as u64);
                if e > file_len {
                    // offsets only grow from here
                    t.truncated = true;
                    break;
                }
                let sync = flags & 0x1_0000 == 0 && flags >> 24 & 3 != 1;
                t.samples.push(Sample { offset: off, size, dts: t.next_dts, pts: t.next_dts + ct, dur, sync });
                *budget -= 1;
                t.next_dts = t.next_dts.saturating_add(dur as i64);
                off = e;
            }
            data_end = off;
        }
    }
}
/// Fragmented audio with one sample per PCM frame would explode; merge contiguous constant-size runs.
fn merge_cbr(t: &mut Trak) {
    let Some((bpp, 1)) = t.descs.first().and_then(|d| d.cbr) else { return };
    let max = (PCM_RUN as u64 * bpp as u64).min(1 << 24);
    let mut out: Vec<Sample> = Vec::with_capacity(t.samples.len().min(4096));
    for s in &t.samples {
        match out.last_mut() {
            Some(p) if p.offset + p.size as u64 == s.offset && p.size as u64 + s.size as u64 <= max && p.dts + p.dur as i64 == s.dts => {
                p.size += s.size;
                p.dur = p.dur.saturating_add(s.dur);
            }
            _ => out.push(*s),
        }
    }
    t.samples = out;
}

// ------------------------------------------------------------------ edit lists
/// Applies the edit list. Returns (start on the movie clock, presented duration) and leaves pts = 0 at the first presented sample.
fn apply_edits(t: &mut Trak, mts: i64, kind: Kind, open_gop: Option<u32>) -> (Time, Time) {
    let ts = t.ts;
    let to_media = |v: u64| -> i64 { mul_div(v.min(1 << 60) as i64, ts, mts) };
    let mut lead = 0i64;
    let mut segs: Vec<(i64, i64, i64, bool)> = vec![]; // (start on track clock, media start, length, dwell)
    let mut at = 0i64;
    for e in &t.edits {
        if e.mt < 0 || e.mt == u32::MAX as i64 {
            if segs.is_empty() {
                lead = lead.saturating_add(e.dur.min(1 << 60) as i64);
            } else {
                at = at.saturating_add(to_media(e.dur));
            }
            continue;
        }
        let len = if e.dur == 0 { i64::MAX / 4 } else { to_media(e.dur) };
        match segs.last_mut() {
            Some(s) if s.1.saturating_add(s.2) == e.mt && !s.3 && s.0.saturating_add(s.2) == at => s.2 = s.2.saturating_add(len),
            _ => segs.push((at, e.mt, len, e.rate >> 16 == 0 && e.rate & 0xffff == 0)),
        }
        at = at.saturating_add(len);
    }
    let lead = Time(mul_div(lead, FLICKS, mts));
    let media_end = t.samples.iter().map(|s| s.pts.saturating_add(s.dur as i64)).max().unwrap_or(0);
    let tol = mul_div(1, ts, mts).max(0) + 1;
    if segs.len() > 1 && flatten(t, &segs, kind) {
        return (lead, Time::from_scale(t.samples.iter().filter(|s| s.pts >= 0).map(|s| s.pts + s.dur as i64).max().unwrap_or(0).min(segs.iter().map(|s| s.0.saturating_add(s.2)).max().unwrap_or(i64::MAX)), ts));
    }
    let (mut mt, mut len) = segs.first().map_or((0, i64::MAX / 4), |s| (s.1, if segs.len() > 1 { i64::MAX / 4 } else { s.2 }));
    if t.fragmented {
        // written before the fragments existed: only the media time means something
        len = i64::MAX / 4;
    }
    // XDCAM EX: an edit from 0 on, as long as all pictures together, of which the first is shown a picture later (they come out of order). It means all of them, with
    // the sound from the first one on
    let first = t.samples.iter().map(|s| s.pts).min().unwrap_or(0);
    if kind == Kind::Video && mt == 0 && first > 0 && segs.len() == 1 && t.descs.iter().all(|d| d.codec == "mpeg2") && (len - t.samples.iter().map(|s| s.dur as i64).sum::<i64>()).abs() <= tol {
        mt = first;
    }
    // an edit that shows nothing is bogus: ignore it
    if !t.samples.is_empty() && !t.samples.iter().any(|s| s.pts + s.dur as i64 > mt && s.pts < mt.saturating_add(len)) {
        (mt, len) = (0, i64::MAX / 4);
    }
    let end = mt.saturating_add(len);
    // leading pictures of an open GOP at the very start can never be decoded: present from the first sync sample on
    let floor = t.samples.iter().position(|s| s.sync).filter(|k| open_gop == Some(*k as u32)).map_or(i64::MIN, |k| t.samples[k].pts);
    let shift = match kind {
        // whole frames only: the first frame that is at least half visible becomes frame 0
        Kind::Video => t.samples.iter().filter(|s| s.pts >= floor && (s.pts >= mt || (s.pts * 2).saturating_add(s.dur as i64) > mt.saturating_mul(2))).map(|s| s.pts).min().unwrap_or(mt),
        _ => t.samples.iter().map(|s| s.pts).min().unwrap_or(mt).max(mt),
    };
    for s in t.samples.iter_mut() {
        s.pts -= shift;
        s.dts -= shift;
    }
    let mut last = media_end.min(end);
    if kind == Kind::Audio && media_end - last <= tol.min(ts / 100) {
        // the whole media, rounded to the movie timescale
        last = media_end;
    }
    if kind == Kind::Video && end < media_end {
        // never leave a sliver of a frame at the end because of movie-timescale rounding
        let f = t.samples.iter().filter(|s| s.pts + shift < end).max_by_key(|s| s.pts).copied();
        if let Some(f) = f {
            let shown = end - (f.pts + shift);
            if shown <= tol && shown * 4 < f.dur as i64 {
                last = f.pts + shift;
            } else if shown + tol >= f.dur as i64 {
                last = f.pts + shift + f.dur as i64;
            }
        }
    }
    if let (Kind::Audio, Some((bpp, 1))) = (kind, t.descs.first().and_then(|d| d.cbr)) {
        // PCM is cut exactly: no pre-roll, nothing beyond the end
        let n = last.saturating_sub(shift);
        let (mut i, mut first) = (0, None);
        t.samples.retain_mut(|s| {
            let keep = cut_pcm(s, bpp, 0, n);
            first = first.or(keep.then_some(i));
            i += 1;
            keep
        });
        t.runs.iter_mut().for_each(|r| r.0 = r.0.saturating_sub(first.unwrap_or(0)));
    }
    (lead + Time::from_scale(shift - mt, ts), Time::from_scale((last - shift).max(0), ts))
}
/// Restricts a PCM run to [from, to) in track time; false when nothing is left. Runs whose duration is not in frames stay whole.
fn cut_pcm(s: &mut Sample, bpp: u32, from: i64, to: i64) -> bool {
    let (bpp, dur) = (bpp.max(1) as u64, s.dur as i64);
    if s.size as u64 / bpp != s.dur as u64 {
        return s.pts.saturating_add(dur) > from && s.pts < to;
    }
    let (a, b) = (from.saturating_sub(s.pts).clamp(0, dur), to.saturating_sub(s.pts).clamp(0, dur));
    if b <= a {
        return false;
    }
    (s.offset, s.size, s.dur) = (s.offset + a as u64 * bpp, ((b - a) as u64 * bpp) as u32, (b - a) as u32);
    (s.pts, s.dts) = (s.pts + a, s.dts + a);
    true
}
/// Multi-segment edit lists: rewrites the sample list so that every segment is decodable in sequence. Pre-roll samples get negative pts.
fn flatten(t: &mut Trak, segs: &[(i64, i64, i64, bool)], kind: Kind) -> bool {
    let src = &t.samples;
    let pcm = t.descs.first().and_then(|d| d.cbr).filter(|c| c.1 == 1 && kind == Kind::Audio).map(|c| c.0);
    let cap = src.len().saturating_mul(4).saturating_add(1024).min(MAX_SAMPLES);
    let mut out: Vec<Sample> = vec![];
    let mut runs: Vec<(u32, u32)> = vec![];
    let mut hidden = 0i64;
    let mut dts = 0i64;
    for &(at, mt, len, dwell) in segs {
        let end = mt.saturating_add(if dwell { 1 } else { len });
        let vis = |s: &Sample| s.pts + (s.dur as i64).max(1) > mt && s.pts < end;
        let (Some(a), Some(b)) = (src.iter().position(vis), src.iter().rposition(vis)) else { continue };
        let a0 = if kind == Kind::Video {
            let key = |i: usize| src[..=i].iter().rposition(|s| s.sync).unwrap_or(0);
            let k = key(a);
            if k > 0 && src[a..=b].iter().any(|s| vis(s) && s.pts < src[k].pts) { key(k - 1) } else { k }
        } else {
            a.saturating_sub(pcm.is_none() as usize)
        };
        if out.len() + (b - a0 + 1) > cap {
            return false;
        }
        for (i, s) in src.iter().enumerate().take(b + 1).skip(a0) {
            let mut s = *s;
            let mut shown = vis(&s);
            if let (true, Some(bpp)) = (shown, pcm) {
                shown = cut_pcm(&mut s, bpp, mt, end);
            }
            if shown {
                s.pts = at.saturating_add((s.pts - mt).max(if kind == Kind::Video { 0 } else { i64::MIN / 4 }));
                if dwell {
                    s.dur = len.clamp(1, u32::MAX as i64) as u32;
                }
            } else if pcm.is_some() {
                continue;
            } else {
                hidden += 1;
                s.pts = -hidden;
            }
            s.dts = dts;
            dts += 1;
            let sdi = t.runs[..t.runs.partition_point(|r| r.0 as usize <= i)].last().map_or(1, |r| r.1);
            if runs.last().is_none_or(|r| r.1 != sdi) {
                runs.push((out.len() as u32, sdi));
            }
            out.push(s);
        }
    }
    if out.is_empty() {
        return false;
    }
    // dts: evenly spaced, never after pts for presented samples (decoders only need the order)
    let first = out.len() as i64;
    for (i, s) in out.iter_mut().enumerate() {
        s.dts = (i as i64 - first).min(s.pts);
    }
    (t.samples, t.runs) = (out, runs);
    true
}

// ------------------------------------------------------------------ open
pub fn open(r: Reader) -> Result<Container> {
    let top = scan(&r);
    let (mo, ml) = top.moov.with_context(|| if top.moofs.is_empty() { "no movie header (moov): the recording is incomplete or the file is damaged" } else { "fragments without an initialization segment" })?;
    let moov = r.read_some(mo, ml.min(MAX_MOOV) as usize);
    ensure!(child(&moov, b"cmov").is_none(), "compressed QuickTime movie headers are not supported");
    let mut c = Container { format: "mp4".into(), reader: r.clone(), tracks: vec![], meta: BTreeMap::new(), duration: Time::ZERO, blobs: vec![] };
    let major: [u8; 4] = top.ftyp.first_chunk().copied().unwrap_or_default();
    c.format = match &major {
        b"qt  " | [0, 0, 0, 0] => "mov",
        b"M4A " | b"M4B " => "m4a",
        b"3gp4" | b"3gp5" | b"3gp6" | b"3g2a" => "3gp",
        _ => "mp4",
    }
    .into();
    if major != [0; 4] {
        c.meta.insert("ftyp".into(), top.ftyp.chunks(4).enumerate().filter(|(i, b)| *i != 1 && b.len() == 4).take(16).map(|(_, b)| b.first_chunk().map(fcc).unwrap_or_default()).collect::<Vec<_>>().join(","));
    }
    let mut mts = 1i64;
    let mut mmat = [1., 0., 0., 1.];
    let mut traks: Vec<Trak> = vec![];
    let mut trex: Vec<(u32, Trex)> = vec![];
    for b in Boxes(&moov) {
        match &b.t {
            b"mvhd" => {
                let mut k = full(b.d);
                let v1 = ver(b.d) == 1;
                let created = if v1 { k.u64() } else { k.u32() as u64 };
                k.skip(if v1 { 8 } else { 4 });
                mts = (k.u32() as i64).max(1);
                k.skip(if v1 { 8 } else { 4 } + 4 + 2 + 10);
                mmat = mat2(k.take(36));
                if mmat[0] * mmat[3] - mmat[1] * mmat[2] == 0. {
                    mmat = [1., 0., 0., 1.];
                }
                // seconds since 1904; some writers use the Unix epoch
                if created > 0 {
                    c.meta.insert("x.created".into(), created.to_string());
                    let unix = if created > 2_082_844_800 { created - 2_082_844_800 } else { created };
                    if (86400 * 365..1 << 34).contains(&unix) {
                        c.meta.insert("creation_time".into(), crate::meta::iso_utc(unix as i64));
                    }
                }
            }
            b"trak" if traks.len() < 256 => traks.push(parse_trak(b.d)),
            b"mvex" => {
                for x in Boxes(b.d).filter(|x| x.t == *b"trex").take(256) {
                    let mut k = full(x.d);
                    let id = k.u32();
                    k.skip(4);
                    trex.push((id, Trex { dur: k.u32(), size: k.u32(), flags: k.u32() }));
                }
            }
            _ => {}
        }
    }
    // all tracks together: real samples take bytes in the file and, unless they are all the same size, entries in the tables
    let tables = moov.len() as u64 + top.moofs.iter().map(|m| m.2.min(16 << 20)).sum::<u64>();
    let mut budget = (r.len / 4).min(tables / 2 + 1_000_000).clamp(4096, 8_000_000) as usize;
    for t in traks.iter_mut() {
        t.descs = parse_stsd(t, &mmat);
        t.trex = trex.iter().find(|x| x.0 == t.id).map(|x| x.1).unwrap_or_default();
        build(t, r.len, &mut budget);
    }
    // fragment headers are small; a file that says otherwise is not worth gigabytes of reading
    let mut quota = 1u64 << 30;
    for &(off, p, n) in &top.moofs {
        let n = n.min(16 << 20);
        if budget == 0 || quota < n {
            break;
        }
        quota -= n;
        moof(&r.read_some(p, n as usize), off, &mut traks, r.len, &mut budget);
    }
    crate::meta::movie_metadata(&moov, &mut c);
    for (t, p, n) in &top.extra {
        crate::meta::file_level_box(t, &r.read_some(*p, (*n).min(8 << 20) as usize), &mut c);
    }
    if top.truncated || traks.iter().any(|t| t.truncated) {
        c.meta.insert("truncated".into(), "1".into());
    }
    // iTunes gapless info stands in for a missing edit list: " 00000000 priming remainder valid ..."
    if let Some(v) = c.meta.remove("iTunSMPB") {
        let n: Vec<u64> = v.split_whitespace().take(4).filter_map(|x| u64::from_str_radix(x, 16).ok()).collect();
        if let (4, Some(t)) = (n.len(), traks.iter_mut().find(|t| t.handler == *b"soun").filter(|t| t.edits.is_empty())) {
            if n[1] > 0 && n[1] < 16384 && n[3] > 0 && n[3] < 1 << 40 {
                t.edits.push(Edit { dur: mul_div(n[3] as i64, mts, t.ts).max(1) as u64, mt: n[1] as i64, rate: 1 << 16 });
            }
        }
    }
    let chapters: Vec<u32> = traks.iter().flat_map(|t| t.refs.iter().filter(|r| r.0 == *b"chap").flat_map(|r| r.1.clone())).collect();
    let tc_ref: Vec<u32> = traks.iter().filter(|t| t.handler == *b"vide").flat_map(|t| t.refs.iter().filter(|r| r.0 == *b"tmcd").flat_map(|r| r.1.clone())).collect();
    let many_video = traks.iter().filter(|t| t.handler == *b"vide").count() > 1;
    for mut t in traks {
        c.tracks.push(finish(&mut t, mts, &r, &chapters, many_video));
        if !t.reel.is_empty() {
            c.meta.entry("reel".into()).or_insert(t.reel.clone());
        }
    }
    c.tracks.iter_mut().for_each(|t| whole_packets(t, &r));
    // several time code tracks: the one the picture refers to comes first
    let is_tc = |t: &Track| t.kind == Kind::Timecode;
    if let (Some(a), Some(b)) = (c.tracks.iter().position(is_tc), c.tracks.iter().position(|t| is_tc(t) && tc_ref.contains(&t.id) && t.timecode.is_some())) {
        c.tracks.swap(a, b);
    }
    rebase(&mut c.tracks);
    c.duration = c.tracks.iter().filter(|t| matches!(t.kind, Kind::Video | Kind::Audio)).map(|t| t.start + t.duration).max().unwrap_or_else(|| c.tracks.iter().map(|t| t.start + t.duration).max().unwrap_or_default());
    Ok(c)
}
/// The last packet of lossless sound is mostly shorter than the others, and says so also where the tables do not.
fn whole_packets(t: &mut Track, r: &Reader) {
    if t.kind != Kind::Audio || !matches!(t.codec.as_str(), "alac" | "flac") {
        return;
    }
    let Some(l) = t.samples.last().copied() else { return };
    let Some(n) = codec::packet_frames(&t.codec, &r.read_some(l.offset, l.size.min(32) as usize)).filter(|n| *n < l.dur) else { return };
    // (in the unit of the track, which is that of the sound)
    if t.audio.as_ref().is_none_or(|a| (a.sample_rate.round() as i64) != t.timescale) {
        return;
    }
    let end = Time::from_scale(l.pts + n as i64, t.timescale);
    Arc::make_mut(&mut t.samples).last_mut().expect("there is one").dur = n;
    t.duration = t.duration.min(end.max(Time::ZERO));
}
/// The media clock starts with the first frame of the first video track (or the earliest track when there is no video).
pub(crate) fn rebase(tracks: &mut [Track]) {
    let base = tracks.iter().find(|t| t.kind == Kind::Video && !t.samples.is_empty()).map(|t| t.start).or_else(|| tracks.iter().filter(|t| !t.samples.is_empty()).map(|t| t.start).min()).unwrap_or_default();
    for t in tracks.iter_mut() {
        t.start -= base;
    }
}
fn finish(t: &mut Trak, mts: i64, r: &Reader, chapters: &[u32], many_video: bool) -> Track {
    let enabled = t.flags & 1 != 0;
    // the entry most samples use is the one the decoder is configured with
    let main = main_desc(t);
    let mut d = t.descs.get(main).cloned().unwrap_or_default();
    let kind = match &t.handler {
        _ if chapters.contains(&t.id) => Kind::Other,
        b"vide" | b"pict" if many_video && !enabled && matches!(d.codec.as_str(), "mjpeg" | "png") && t.samples.len() <= 1 => Kind::Other,
        b"vide" | b"pict" => Kind::Video,
        b"soun" => Kind::Audio,
        b"tmcd" => Kind::Timecode,
        b"meta" | b"mdta" | b"camm" | b"data" => Kind::Metadata,
        [0, 0, 0, 0] if d.video.is_some() => Kind::Video,
        [0, 0, 0, 0] if d.audio.is_some() => Kind::Audio,
        _ => Kind::Other,
    };
    if kind != Kind::Video {
        d.framing = Framing::Raw;
    }
    if chapters.contains(&t.id) {
        // titles of chapters, not subtitles
        d.atoms.push(("chap".into(), vec![]));
    }
    if t.fragmented {
        merge_cbr(t);
        // negative composition offsets: keep dts <= pts
        let sh = t.samples.iter().map(|s| s.dts - s.pts).max().unwrap_or(0);
        if sh > 0 && kind == Kind::Video {
            t.samples.iter_mut().for_each(|s| s.dts -= sh);
        }
    }
    let mut open_gop = if kind == Kind::Video { codec::open_gop(&d.codec, &d.atoms, d.framing, &t.samples, |s| r.read_some(s.offset, s.size.min(1 << 14) as usize)) } else { None };
    let before = t.samples.len();
    let (start, duration) = apply_edits(t, mts, kind, open_gop);
    if t.samples.len() != before {
        // rewritten by a multi-segment edit list
        open_gop = open_gop.map(|_| 0);
    }
    let mut desc_runs = vec![];
    if t.descs.len() > 1 && t.runs.len() > 1 && t.runs.len() < 4096 {
        desc_runs = t.runs.iter().filter_map(|r| t.descs.get((r.1 as usize).checked_sub(1)?).map(|e| DescRun { first: r.0, fourcc: e.fourcc, codec: e.codec.clone(), atoms: e.atoms.clone(), framing: e.framing })).collect();
    }
    let mut timecode = None;
    let mut meta_head = vec![];
    if let Some(s) = t.samples.iter().find(|s| s.pts + s.dur as i64 > 0 || s.dur == 0).or(t.samples.first()).copied() {
        match kind {
            Kind::Timecode => {
                let b = r.read_some(s.offset, s.size.min(8) as usize);
                let n = if b.len() >= 8 && d.fourcc == *b"tc64" { be64(&b, 0) as i64 } else { be32(&b, 0) as i64 };
                if let Some((rate, drop)) = d.tc {
                    // a trimmed timecode track starts part-way into its sample
                    let skip = if s.pts < 0 { rate.to_frame_round(Time::from_scale(-s.pts, t.ts)) } else { 0 };
                    timecode = Some((if b.len() >= 4 { n.saturating_add(skip) } else { 0 }, rate, drop));
                }
                t.reel = d.reel.clone();
            }
            Kind::Metadata | Kind::Other => meta_head = r.read_some(s.offset, s.size.min(1 << 16) as usize),
            Kind::Video => {
                if let Some(v) = d.video.as_mut() {
                    let first = t.samples.iter().find(|s| s.sync).copied().unwrap_or(s);
                    let head = r.read_some(first.offset, first.size.min(1 << 16) as usize);
                    codec::peek_video(v, &mut d.codec, &mut d.atoms, &mut d.framing, &head, first.size);
                    // (pictures of DV say their shape where the movie says none)
                    if let Some(x) = codec::dv_header(&head).filter(|x| d.codec == "dv" && !d.has_pasp && v.par == (1, 1) && (x.w, x.h) == (v.coded_w, v.coded_h)) {
                        v.par = x.par
                    }
                }
            }
            Kind::Audio => {}
        }
    }
    Track {
        id: t.id,
        kind,
        fourcc: d.fourcc,
        codec: d.codec,
        timescale: t.ts,
        samples: Arc::new(std::mem::take(&mut t.samples)),
        atoms: d.atoms,
        framing: d.framing,
        video: d.video,
        audio: d.audio,
        // subtitles of one language in two scripts are two languages
        language: if kind == Kind::Other && !t.tag.is_empty() { std::mem::take(&mut t.tag) } else { std::mem::take(&mut t.lang) },
        start,
        duration,
        timecode,
        meta_head,
        open_gop,
        desc_runs,
        joins: vec![],
        nominal_rate: None,
        ts: None,
    }
}
fn main_desc(t: &Trak) -> usize {
    if t.descs.len() < 2 {
        return 0;
    }
    let mut count = vec![0usize; t.descs.len()];
    for (i, r) in t.runs.iter().enumerate() {
        let end = t.runs.get(i + 1).map_or(t.samples.len(), |n| n.0 as usize);
        if let Some(c) = (r.1 as usize).checked_sub(1).and_then(|k| count.get_mut(k)) {
            *c += end.saturating_sub(r.0 as usize);
        }
    }
    count.iter().enumerate().max_by_key(|(i, c)| (**c, usize::MAX - i)).map_or(0, |x| x.0)
}
