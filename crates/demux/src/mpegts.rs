//! MPEG transport streams: .ts (188 bytes), AVCHD .mts/.m2ts (192), 204-byte packets. The whole file is scanned once, in parallel chunks.
//! Elementary stream data is scattered over packets: `Sample::offset` is the file position of the first payload byte and `size` the number of
//! elementary stream bytes; read it with `Container::read_sample`.
use crate::bytes::*;
use crate::*;

/// Access unit bytes kept for analysis: until the first slice header is in, at most MAX_HEAD.
const HEAD: usize = 1536;
const MAX_HEAD: usize = 32768;
const MAX_AU: usize = 3_000_000;

/// (packet size, position of the first sync byte).
pub fn sniff(b: &[u8]) -> Option<(usize, usize)> {
    for size in [188usize, 192, 204] {
        for at in 0..size {
            let n = (b.len().saturating_sub(at)).div_ceil(size).min(12);
            if n >= 4 && (0..n).all(|i| b.get(at + i * size).is_none_or(|x| *x == 0x47)) {
                return Some((size, at));
            }
        }
    }
    None
}
/// Payload range of a packet: (pid, payload unit start, random access, payload offset in the packet).
fn packet(p: &[u8]) -> Option<(u16, bool, bool, usize)> {
    if p.len() < 188 || p[0] != 0x47 || p[1] & 0x80 != 0 {
        return None;
    }
    let pid = be16(p, 1) & 0x1fff;
    let afc = p[3] >> 4 & 3;
    let (mut at, mut rai) = (4, false);
    if afc & 2 != 0 {
        let n = p[4] as usize;
        rai = n > 0 && p[5] & 0x40 != 0;
        at = 5 + n;
    }
    if afc & 1 == 0 || at > 188 {
        at = 188;
    }
    Some((pid, p[1] & 0x40 != 0, rai, at))
}
/// PES header: (header length, pts, dts).
fn pes(p: &[u8]) -> Option<(usize, Option<i64>, Option<i64>)> {
    if p.len() < 9 || p[..3] != [0, 0, 1] {
        return None;
    }
    if matches!(p[3], 0xbc | 0xbe | 0xbf | 0xf0 | 0xf1 | 0xff | 0xf2 | 0xf8) {
        return Some((6, None, None));
    }
    let ts = |o: usize| -> Option<i64> { let b = p.get(o..o + 5)?; Some(((b[0] >> 1 & 7) as i64) << 30 | (b[1] as i64) << 22 | ((b[2] >> 1) as i64) << 15 | (b[3] as i64) << 7 | (b[4] >> 1) as i64) };
    let f = p[7] >> 6;
    Some((9 + p[8] as usize, if f & 2 != 0 { ts(9) } else { None }, if f == 3 { ts(14) } else { None }))
}

#[derive(Copy, Clone, PartialEq, Debug)]
enum Es { Avc, Hevc, Mpeg2, Adts, Ac3, Mpa, Lpcm, Other }
#[derive(Clone)]
struct Pid { pid: u16, es: Es, codec: &'static str, kind: Kind, lang: String }
#[derive(Clone, Default, Debug)]
struct Au { off: u64, size: u64, pts: Option<i64>, dts: Option<i64>, key: bool, idr: bool, b: bool, /// 0 frame, 1 top field, 2 bottom field
    field: u8, frame_num: u32 }
/// Audio frames that a part reads of the next one, which begins inside a frame and may take data for a header.
const TAIL: u32 = 8;
/// Two fields are one picture.
fn join_fields(p: &Pid, aus: &mut Vec<Au>) {
    if !matches!(p.es, Es::Avc | Es::Mpeg2) {
        return;
    }
    let mut n = 0;
    for i in 0..aus.len() {
        let a = aus[i].clone();
        match aus[..n].last_mut() {
            Some(l) if a.field != 0 && l.field != 0 && l.field < 3 && a.field != l.field && a.frame_num == l.frame_num && !a.idr && l.size + a.size <= u32::MAX as u64 => {
                l.size += a.size;
                l.field = 3;
            }
            _ => {
                aus[n] = a;
                n += 1;
            }
        }
    }
    aus.truncate(n);
}
/// Elementary stream state of one PID in one chunk.
#[derive(Default)]
struct Stream {
    on: bool,
    done: bool,
    scan: bool,
    es: u64,
    /// File positions of the last four bytes fed.
    last: [u64; 4],
    word: u32,
    cur: Option<Au>,
    cur_es: u64,
    head: Vec<u8>,
    want: usize,
    /// Timestamps waiting for the next access unit.
    pending: Option<(Option<i64>, Option<i64>, bool)>,
    /// MPEG-2: slices seen since the last picture header.
    slices: bool,
    /// Audio: bytes of the current frame still to come.
    need: u64,
    out: Vec<Au>,
    first_head: Vec<u8>,
    bytes: u64,
    sps: Option<codec::Sps>,
    samples_per: u32,
    /// File positions of `head` (audio headers).
    hpos: Vec<u64>,
    /// Audio frames read beyond the part.
    tail: u32,
}
impl Stream {
    /// Collects the start of an access unit; parameter sets and SEI can be long.
    fn keep(&mut self, p: &Pid, d: &[u8]) {
        if self.head.len() >= self.want {
            return;
        }
        let n = (self.want - self.head.len()).min(d.len());
        self.head.extend_from_slice(&d[..n]);
        if self.head.len() >= self.want && self.want < MAX_HEAD {
            let vcl = match p.es {
                Es::Avc => codec::annexb(&self.head).iter().any(|n| matches!(n[0] & 31, 1 | 5)),
                Es::Hevc => codec::annexb(&self.head).iter().any(|n| n[0] >> 1 & 63 < 32),
                _ => true,
            };
            if !vcl {
                self.want *= 2;
            }
        }
    }
    fn open(&mut self, off: u64, at_es: u64) {
        let (pts, dts, rai) = self.pending.take().unwrap_or_default();
        self.cur = Some(Au { off, pts, dts, key: rai, ..Default::default() });
        self.cur_es = at_es;
        self.head.clear();
        self.want = HEAD;
    }
    fn close(&mut self, p: &Pid, end_es: u64) {
        let Some(mut a) = self.cur.take() else { return };
        a.size = end_es.saturating_sub(self.cur_es);
        self.analyze(p, &mut a);
        if self.out.len() >= MAX_AU || a.size == 0 || a.size > u32::MAX as u64 {
            return;
        }
        if a.key && (self.first_head.is_empty()) {
            self.first_head = self.head.clone();
        }
        self.out.push(a);
    }
    fn analyze(&mut self, p: &Pid, a: &mut Au) {
        match p.es {
            Es::Avc => {
                let nals = codec::annexb(&self.head);
                let (mut idr, mut rp, mut vcl) = (false, false, None);
                for n in &nals {
                    match n[0] & 31 {
                        5 => idr = true,
                        6 => rp |= codec::sei(n, 1).iter().any(|s| s.0 == 6),
                        7 => self.sps = codec::avc_sps(n).or(self.sps.take()),
                        _ => {}
                    }
                    if matches!(n[0] & 31, 1 | 5) && vcl.is_none() {
                        vcl = Some(*n);
                    }
                }
                (a.idr, a.key) = (idr, idr || rp);
                if let Some((n, s)) = vcl.zip(self.sps.as_ref()) {
                    let raw = rbsp(&n[..n.len().min(32)]);
                    let mut b = Bits::new(&raw);
                    b.u(8);
                    b.ue();
                    let ty = b.ue() % 5;
                    b.ue();
                    if s.separate_planes {
                        b.u(2);
                    }
                    a.frame_num = b.u(s.log2_max_frame_num);
                    if !s.frame_mbs_only && b.u1() {
                        a.field = if b.u1() { 2 } else { 1 };
                    }
                    a.b = ty == 1;
                    // an I picture with parameter sets is a usable entry point even without recovery point SEI
                    a.key |= ty == 2 && nals.iter().any(|n| n[0] & 31 == 7);
                }
            }
            Es::Hevc => {
                let t = codec::annexb(&self.head).iter().map(|n| n[0] >> 1 & 63).find(|t| *t < 32);
                (a.key, a.idr) = (t.is_some_and(|t| (16..=21).contains(&t)), t.is_some_and(|t| matches!(t, 19 | 20)));
            }
            Es::Mpeg2 => {
                if let Some(i) = find(&self.head, &[0, 0, 1, 0]) {
                    let x = be16(&self.head, i + 4);
                    let ty = x >> 3 & 7;
                    (a.key, a.b) = (ty == 1, ty == 3);
                    // (two fields of one picture have the same temporal_reference: Rec. ITU-T H.262, 6.3.9)
                    (a.field, a.frame_num) = (self.mpeg2_field(), x as u32 >> 6);
                }
                a.idr = find(&self.head, &[0, 0, 1, 0xb8]).is_some_and(|i| self.head.get(i + 7).is_some_and(|b| b & 0x40 != 0));
            }
            _ => (a.key, a.idr) = (true, true),
        }
    }
    /// Which field a picture of MPEG-2 is (picture_structure: Rec. ITU-T H.262, 6.3.10), 0 for a whole one.
    fn mpeg2_field(&self) -> u8 {
        let mut h = &self.head[..];
        while let Some(i) = find(h, &[0, 0, 1, 0xb5]) {
            h = &h[i + 4..];
            if h.first().is_some_and(|b| b >> 4 == 8) {
                return h.get(2).map_or(0, |b| b & 3) % 3;
            }
        }
        0
    }
    fn pos_back(&self, pos: u64, i: usize, k: usize) -> u64 { if k <= i { pos + (i - k) as u64 } else { self.last[4 - (k - i).min(4)] } }
    /// Elementary stream bytes at file position `pos`.
    fn feed(&mut self, p: &Pid, d: &[u8], pos: u64) {
        if d.is_empty() || !self.on {
            return;
        }
        self.bytes += d.len() as u64;
        match p.es {
            Es::Adts | Es::Ac3 | Es::Mpa => self.audio(p, d, pos),
            _ if !self.scan => {
                if self.cur.is_none() && self.pending.is_some() {
                    self.open(pos, self.es);
                }
                self.keep(p, d);
            }
            _ => {
                for (i, &b) in d.iter().enumerate() {
                    self.word = self.word << 8 | b as u32;
                    if self.word & 0xffff_ff00 == 0x100 {
                        let start = match p.es {
                            Es::Avc => b & 31 == 9,
                            Es::Hevc => b >> 1 & 63 == 35,
                            _ => {
                                let hdr = matches!(b, 0xb3 | 0xb8 | 0);
                                let s = hdr && (self.slices || self.cur.is_none());
                                if hdr {
                                    self.slices = false;
                                }
                                if (1..=0xaf).contains(&b) {
                                    self.slices = true;
                                }
                                s
                            }
                        };
                        if start {
                            let es = self.es + i as u64 + 1 - 4;
                            self.close(p, es);
                            if self.done {
                                return;
                            }
                            let off = self.pos_back(pos, i, 3);
                            self.open(off, es);
                            self.head.extend_from_slice(&[0, 0, 1]);
                        }
                    }
                    if self.cur.is_some() && self.head.len() < self.want {
                        self.keep(p, &[b]);
                    }
                }
            }
        }
        self.es += d.len() as u64;
        for k in d.len().saturating_sub(4)..d.len() {
            self.last.rotate_left(1);
            self.last[3] = pos + k as u64;
        }
    }
    fn audio(&mut self, p: &Pid, mut d: &[u8], mut pos: u64) {
        while !d.is_empty() {
            if self.need > 0 {
                // inside a frame
                let n = self.need.min(d.len() as u64) as usize;
                if let Some(a) = self.cur.as_mut() {
                    if a.size == 0 {
                        a.off = pos;
                    }
                    a.size += n as u64;
                }
                self.need -= n as u64;
                if self.need == 0 {
                    if let Some(mut a) = self.cur.take() {
                        (a.key, a.idr) = (true, true);
                        if let (9, Some(l)) = (a.field, self.out.last_mut()) {
                            // dependent E-AC-3 substream
                            l.size += a.size;
                        } else if self.out.len() < MAX_AU {
                            self.out.push(a);
                        }
                    }
                    if self.done {
                        self.tail += 1;
                        if self.tail >= TAIL {
                            self.on = false;
                            return;
                        }
                    }
                }
                (d, pos) = (&d[n..], pos + n as u64);
                continue;
            }
            // collect a header, dropping bytes until one starts
            self.head.push(d[0]);
            self.hpos.push(pos);
            (d, pos) = (&d[1..], pos + 1);
            loop {
                match if self.head.is_empty() { Hdr::More } else { header(p.es, &self.head) } {
                    Hdr::More => break,
                    Hdr::Bad => {
                        self.head.remove(0);
                        self.hpos.remove(0);
                    }
                    Hdr::Frame { skip, size, samples, dependent } => {
                        if self.first_head.is_empty() {
                            self.first_head = self.head.clone();
                        }
                        self.samples_per = samples;
                        let n = self.head.len();
                        let (pts, dts, _) = self.pending.take().unwrap_or_default();
                        // ADTS headers are not part of the packet, AC-3 and MPEG audio headers are
                        let (off, have) = if skip > 0 { (0, 0) } else { (self.hpos[0], n as u64) };
                        self.cur = Some(Au { off, size: have, pts, dts, field: if dependent { 9 } else { 0 }, ..Default::default() });
                        self.need = (size as u64).saturating_sub(n as u64);
                        self.head.clear();
                        self.hpos.clear();
                        break;
                    }
                }
            }
        }
    }
}
enum Hdr { More, Bad, Frame { skip: usize, size: usize, samples: u32, dependent: bool } }
fn header(es: Es, h: &[u8]) -> Hdr {
    match es {
        Es::Adts => {
            if h[0] != 0xff || h.len() > 1 && h[1] & 0xf6 != 0xf0 {
                return Hdr::Bad;
            }
            let n = if h.len() > 1 && h[1] & 1 == 0 { 9 } else { 7 };
            if h.len() < n {
                return Hdr::More;
            }
            let size = ((h[3] & 3) as usize) << 11 | (h[4] as usize) << 3 | (h[5] >> 5) as usize;
            if size <= n || h[2] >> 2 & 15 > 12 { Hdr::Bad } else { Hdr::Frame { skip: n, size, samples: 1024 * ((h[6] & 3) as u32 + 1), dependent: false } }
        }
        Es::Ac3 => {
            if h[0] != 0x0b || h.len() > 1 && h[1] != 0x77 {
                return Hdr::Bad;
            }
            if h.len() < 8 {
                return Hdr::More;
            }
            match crate::audio::ac3_frame(h) {
                Some(f) => Hdr::Frame { skip: 0, size: f.size, samples: f.samples, dependent: f.dependent },
                None => Hdr::Bad,
            }
        }
        _ => {
            if h[0] != 0xff || h.len() > 1 && h[1] & 0xe0 != 0xe0 {
                return Hdr::Bad;
            }
            if h.len() < 4 {
                return Hdr::More;
            }
            match crate::audio::mpa_frame(h) {
                Some(f) => Hdr::Frame { skip: 0, size: f.size, samples: f.samples, dependent: false },
                None => Hdr::Bad,
            }
        }
    }
}

// ------------------------------------------------------------------ program tables
/// Reassembles PSI sections of one PID from the start of the file and calls f until it returns true.
fn sections(b: &[u8], (size, first): (usize, usize), pid: u16, mut f: impl FnMut(&[u8]) -> bool) {
    let mut cur: Vec<u8> = vec![];
    for p in b.get(first..).unwrap_or(&[]).chunks(size) {
        let Some((_, pusi, _, at)) = packet(p).filter(|x| x.0 == pid) else { continue };
        let mut d = &p[at..188];
        if pusi && !d.is_empty() {
            let skip = d[0] as usize;
            let head = d.get(1..1 + skip).unwrap_or(&[]);
            if !cur.is_empty() {
                cur.extend_from_slice(head);
                if f(&cur) {
                    return;
                }
            }
            cur.clear();
            d = d.get(1 + skip..).unwrap_or(&[]);
        } else if cur.is_empty() {
            continue;
        }
        if cur.len() < 4096 {
            cur.extend_from_slice(d);
        }
        let n = 3 + (be16(&cur, 1) & 0xfff) as usize;
        if cur.len() >= n && n > 3 {
            if f(&cur[..n]) {
                return;
            }
            cur.clear();
        }
    }
}
/// The stream is sound in DTS: what its first PES packets hold begins with the words that begin a frame of it (ETSI TS 102 114: the core, and the extension
/// substream that HD and Express have alone).
fn dts(b: &[u8], (size, first): (usize, usize), pid: u16) -> bool {
    const BEGINS: [[u8; 4]; 2] = [[0x7f, 0xfe, 0x80, 0x01], [0x64, 0x58, 0x20, 0x25]];
    let units = b.get(first..).unwrap_or(&[]).chunks(size).filter_map(|p| packet(p).filter(|x| x.0 == pid && x.1 && x.3 < 188).map(|x| &p[x.3..188]));
    units.filter_map(|d| d.get(pes(d)?.0..)?.first_chunk::<4>()).take(16).any(|w| BEGINS.contains(w))
}
fn program(b: &[u8], layout: (usize, usize)) -> Vec<Pid> {
    let mut pmts = vec![];
    sections(b, layout, 0, |s| {
        if s.first() != Some(&0) || s.len() < 12 {
            return false;
        }
        pmts = s[8..s.len() - 4].as_chunks::<4>().0.iter().filter(|e| be16(*e, 0) != 0).map(|e| be16(e, 2) & 0x1fff).take(64).collect();
        true
    });
    let mut out: Vec<Pid> = vec![];
    let hdmv = layout.0 == 192;
    for pmt in pmts {
        sections(b, layout, pmt, |s| {
            if s.first() != Some(&2) || s.len() < 16 {
                return false;
            }
            let mut c = Cur::new(&s[10..s.len() - 4]);
            let n = (c.u16() & 0xfff) as usize;
            c.skip(n);
            while c.left() >= 5 && out.len() < 64 {
                let (ty, pid, n) = (c.u8(), c.u16() & 0x1fff, (c.u16() & 0xfff) as usize);
                let d = c.take(n);
                let (mut reg, mut lang, mut desc) = ([0u8; 4], String::new(), 0u8);
                let mut k = Cur::new(d);
                while k.left() >= 2 {
                    let (t, l) = (k.u8(), k.u8() as usize);
                    let v = k.take(l);
                    match t {
                        5 => reg = v.first_chunk().copied().unwrap_or_default(),
                        10 => lang = v.get(..3).map(text).unwrap_or_default(),
                        0x6a | 0x7a | 0x7b => desc = t,
                        _ => {}
                    }
                }
                let (es, codec, kind) = match ty {
                    1 => (Es::Mpeg2, "mpeg1", Kind::Video),
                    2 => (Es::Mpeg2, "mpeg2", Kind::Video),
                    0x80 if !hdmv && &reg != b"HDMV" => (Es::Mpeg2, "mpeg2", Kind::Video),
                    3 | 4 => (Es::Mpa, "mp2", Kind::Audio),
                    0x0f => (Es::Adts, "aac", Kind::Audio),
                    0x1b => (Es::Avc, "h264", Kind::Video),
                    0x24 => (Es::Hevc, "hevc", Kind::Video),
                    0x80 => (Es::Lpcm, "pcm", Kind::Audio),
                    0x81 => (Es::Ac3, "ac3", Kind::Audio),
                    0x84 | 0x87 | 0xa1 => (Es::Ac3, "eac3", Kind::Audio),
                    6 if &reg == b"AC-3" || desc == 0x6a => (Es::Ac3, "ac3", Kind::Audio),
                    6 if &reg == b"EAC3" || desc == 0x7a => (Es::Ac3, "eac3", Kind::Audio),
                    6 if &reg == b"HEVC" => (Es::Hevc, "hevc", Kind::Video),
                    0x82 | 0x85 | 0x86 if hdmv => (Es::Other, "dts", Kind::Audio),
                    0x83 => (Es::Other, "truehd", Kind::Audio),
                    // (what others call it differs from broadcast to broadcast, and one of the numbers means something else there: it is known by how it begins)
                    6 if desc == 0x7b => (Es::Other, "dts", Kind::Audio),
                    6 | 0x80.. if dts(b, layout, pid) => (Es::Other, "dts", Kind::Audio),
                    _ => (Es::Other, "data", Kind::Other),
                };
                if out.iter().all(|p| p.pid != pid) {
                    out.push(Pid { pid, es, codec, kind, lang });
                }
            }
            true
        });
        if out.iter().any(|p| p.kind != Kind::Other) {
            break;
        }
    }
    out
}

// ------------------------------------------------------------------ scan
/// The streams of a part, and whether it was read to its end: every stream went on behind it, or is not there (and not: the file ended).
fn scan(r: &Reader, pids: &[Pid], (size, first): (usize, usize), range: (u64, u64), modes: &[bool], sps: &[Option<codec::Sps>]) -> (Vec<Stream>, bool) {
    let mut st: Vec<Stream> = modes.iter().enumerate().map(|(i, m)| Stream { scan: *m, sps: sps.get(i).cloned().flatten(), ..Default::default() }).collect();
    let mut map = [255u8; 8192];
    pids.iter().enumerate().for_each(|(i, p)| map[p.pid as usize & 0x1fff] = i as u8);
    let batch = 8192u64;
    let limit = range.1 + 400_000;
    let mut skip = vec![0usize; pids.len()];
    let mut i = range.0;
    'outer: while i < limit {
        let at = first as u64 + i * size as u64;
        let b = r.read_some(at, (batch as usize) * size);
        if b.len() < 188 {
            break;
        }
        for (k, p) in b.chunks(size).enumerate() {
            let n = i + k as u64;
            if n == range.1 && st.iter().all(|s| !s.on) {
                break 'outer;
            }
            let Some((pid, pusi, rai, pay)) = packet(p) else { continue };
            let x = map[pid as usize] as usize;
            if x == 255 || pay >= 188 {
                continue;
            }
            let (s, pd) = (&mut st[x], &pids[x]);
            if s.done && !s.on {
                continue;
            }
            let mut d = &p[pay..188];
            let mut pos = at + (k * size) as u64 + pay as u64;
            if pusi {
                if n >= range.1 {
                    s.done = true;
                    let unfinished = if matches!(pd.es, Es::Adts | Es::Ac3 | Es::Mpa) { s.tail < TAIL } else { s.scan && s.cur.is_some() };
                    if !unfinished {
                        s.close(pd, s.es);
                        s.on = false;
                        if st.iter().all(|s| !s.on) {
                            break 'outer;
                        }
                        continue;
                    }
                }
                let Some((h, pts, dts)) = pes(d) else { continue };
                if !s.on {
                    s.on = true;
                    s.head.clear();
                    s.word = u32::MAX;
                }
                if !s.scan && !matches!(pd.es, Es::Adts | Es::Ac3 | Es::Mpa) {
                    s.close(pd, s.es);
                }
                if pts.is_some() || s.pending.is_none() {
                    s.pending = Some((pts, dts.or(pts), rai));
                }
                if h >= d.len() {
                    skip[x] = h - d.len();
                    continue;
                }
                skip[x] = 0;
                (d, pos) = (&d[h..], pos + h as u64);
            } else if skip[x] > 0 {
                let n = skip[x].min(d.len());
                skip[x] -= n;
                (d, pos) = (&d[n..], pos + n as u64);
            }
            if s.on {
                s.feed(pd, d, pos);
                if s.done && s.scan && s.cur.is_none() {
                    s.on = false;
                }
                if s.done && !s.on && st.iter().all(|s| !s.on) {
                    break 'outer;
                }
            }
        }
        i += batch;
    }
    let whole = st.iter().all(|s| !s.on);
    for (s, p) in st.iter_mut().zip(pids) {
        if s.on && !matches!(p.es, Es::Adts | Es::Ac3 | Es::Mpa) {
            s.close(p, s.es);
        }
    }
    (st, whole)
}
/// What parts of a file hold of a stream, one after the other.
#[derive(Clone, Default)]
struct Held {
    aus: Vec<Au>,
    first_head: Vec<u8>,
    samples_per: u32,
}
impl Held {
    fn add(&mut self, p: &Pid, s: &Stream) {
        // what the part before has read of this one counts: it was in step
        let seen = self.aus.last().map(|l| l.off).filter(|_| matches!(p.es, Es::Adts | Es::Ac3 | Es::Mpa));
        let new = s.out.iter().filter(|a| seen.is_none_or(|o| a.off >= o));
        if seen.is_some() && new.clone().next().map(|a| a.off) == seen {
            self.aus.pop();
        }
        self.aus.extend(new.cloned());
        if self.first_head.is_empty() {
            self.first_head = s.first_head.clone();
        }
        self.samples_per = self.samples_per.max(s.samples_per);
    }
}

// ------------------------------------------------------------------ files that grow
/// What was read of a file that is being written (media-growing), as far as it is sure: the next look reads on from there. An hour at 50 Mbit/s has 22 GB, and
/// it is looked at every second.
#[derive(Clone)]
struct Begun {
    layout: (usize, usize),
    /// How long the file was, and what stands at its beginning and before `packets`: another recording under its name is read from its beginning.
    len: u64,
    ends: u64,
    packets: u64,
    pids: Vec<Pid>,
    modes: Vec<bool>,
    sps: Vec<Option<codec::Sps>>,
    held: Vec<Held>,
}
/// What is kept of files that grew, by their numbers.
static FILES: std::sync::Mutex<Vec<((u64, u64), Arc<Begun>)>> = std::sync::Mutex::new(Vec::new());
/// Files of which something is kept, and packets at the end that are read again: those of streams that have nothing there yet.
const GROWING: usize = 4;
const AGAIN: u64 = 40_000;
impl Begun {
    fn ends(r: &Reader, (size, first): (usize, usize), packets: u64) -> u64 {
        let end = first as u64 + packets * size as u64;
        hash64(&r.read_some(end.saturating_sub(1 << 16), 1 << 16), hash64(&r.read_some(0, 1 << 16), packets))
    }
    /// What is kept of the file, if it is still the same recording; whether it grew since it was opened before.
    fn of(r: &Reader, layout: (usize, usize), packets: u64) -> (Option<Arc<Begun>>, bool) {
        let Some(id) = r.alone() else { return (None, false) };
        let kept = FILES.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|b| b.0 == id).map(|b| b.1.clone());
        (kept.filter(|b| b.layout == layout && b.len <= r.len && b.packets <= packets && b.ends == Begun::ends(r, layout, b.packets)), grew(r, layout.1 as u64 + packets * layout.0 as u64))
    }
    fn keep(self, r: &Reader) {
        let Some(id) = r.alone() else { return };
        let mut f = FILES.lock().unwrap_or_else(|e| e.into_inner());
        f.retain(|b| b.0 != id);
        f.truncate(GROWING - 1);
        f.insert(0, (id, Arc::new(self)));
    }
}
/// Where a track's data lives inside transport packets.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TsLayout { pub pid: u16, pub packet: u8, pub first: u8 }
/// `n` elementary stream bytes starting at the payload byte at file position `offset`.
pub fn read(r: &Reader, l: TsLayout, offset: u64, n: usize) -> Result<Vec<u8>> {
    let (size, first) = (l.packet.max(188) as u64, l.first as u64);
    let k = offset.checked_sub(first).context("bad sample offset")? / size;
    let mut at = first + k * size;
    let mut out = Vec::with_capacity(n.min(r.len as usize));
    let mut inside = (offset - at) as usize;
    let (mut skip, mut idle) = (0usize, 0u64);
    while out.len() < n {
        let want = ((n - out.len()) / 184 + 16).clamp(64, 4096) * size as usize;
        let b = r.read_some(at, want);
        ensure!(b.len() >= 188, "transport stream ends inside a sample");
        for p in b.chunks(size as usize) {
            if let Some((pid, pusi, _, pay)) = packet(p) {
                if pid == l.pid && pay < 188 {
                    let mut d = &p[pay..188];
                    if inside > 0 {
                        d = p.get(inside..188).unwrap_or(&[]);
                        inside = 0;
                    } else if pusi {
                        match pes(d) {
                            Some((h, ..)) if h < d.len() => {
                                skip = 0;
                                d = &d[h..];
                            }
                            Some((h, ..)) => {
                                skip = h - d.len();
                                d = &[];
                            }
                            None => {}
                        }
                    } else if skip > 0 {
                        let s = skip.min(d.len());
                        skip -= s;
                        d = &d[s..];
                    }
                    let m = d.len().min(n - out.len());
                    out.extend_from_slice(&d[..m]);
                    idle = 0;
                    if out.len() >= n {
                        break;
                    }
                }
            }
            idle += 1;
        }
        ensure!(idle < 400_000, "transport stream data missing");
        at += b.len() as u64 / size * size;
        if b.len() < size as usize {
            break;
        }
    }
    ensure!(out.len() == n, "transport stream ends inside a sample");
    Ok(out)
}

// ------------------------------------------------------------------ open
/// Sound and pictures of one moment lie no farther apart in a file.
const NEAR: u64 = 8 << 20;
/// 33-bit timestamps relative to the previous one.
fn unwrap(prev: i64, t: i64) -> i64 {
    const W: i64 = 1 << 33;
    let d = (t - prev).rem_euclid(W);
    prev + if d >= W / 2 { d - W } else { d }
}
pub fn open(r: Reader, layout: (usize, usize)) -> Result<Container> {
    let (size, first) = layout;
    let packets = written(&r, layout, r.len.saturating_sub(first as u64).div_ceil(size as u64));
    let (kept, grew) = Begun::of(&r, layout, packets);
    let b = match kept {
        Some(b) => Begun::clone(&b),
        None => begin(&r, layout, packets)?,
    };
    let b = b.go_on(&r, packets, grew);
    built(r, b)
}
/// Packets that are written: a recorder may take its room before it needs it, and then there are zeros behind them (a packet begins with 0x47).
fn written(r: &Reader, (size, first): (usize, usize), packets: u64) -> u64 {
    let none = |k: u64| r.read_some(first as u64 + k * size as u64, 188).iter().all(|b| *b == 0);
    if packets < 2 || !none(packets - 2) {
        return packets;
    }
    let (mut some, mut free) = (0, packets - 2);
    while free - some > 1 {
        let k = some + (free - some) / 2;
        if none(k) { free = k } else { some = k }
    }
    free
}
/// Which streams there are, and how their pictures lie in packets.
fn begin(r: &Reader, layout: (usize, usize), packets: u64) -> Result<Begun> {
    let head = r.read_some(0, (16 << 20).min(r.len as usize));
    let pids = program(&head, layout);
    ensure!(pids.iter().any(|p| p.kind != Kind::Other), "no program in transport stream");
    let pids: Vec<Pid> = pids.into_iter().filter(|p| p.kind != Kind::Other).collect();
    // a short trial tells whether PES packets hold exactly one picture
    let mut modes: Vec<bool> = pids.iter().map(|p| p.es == Es::Mpeg2).collect();
    let trial_end = packets.min(60_000);
    let all: Vec<bool> = pids.iter().map(|p| matches!(p.es, Es::Avc | Es::Hevc | Es::Mpeg2)).collect();
    let (mut one, mut many) = (scan(r, &pids, layout, (0, trial_end), &all.iter().map(|_| false).collect::<Vec<_>>(), &[]).0, scan(r, &pids, layout, (0, trial_end), &all, &[]).0);
    for i in (0..pids.len()).filter(|i| all[*i]) {
        join_fields(&pids[i], &mut one[i].out);
        join_fields(&pids[i], &mut many[i].out);
        let (one, many) = (one[i].out.len(), many[i].out.len());
        // (a picture of MPEG-2 may lie in several packets too)
        modes[i] = many > one + 1 || pids[i].es == Es::Mpeg2 && one > many + 1;
    }
    // a part that begins between two key frames has to know that its pictures are fields
    let sps: Vec<Option<codec::Sps>> = one.into_iter().zip(many).map(|(a, b)| a.sps.or(b.sps)).collect();
    let held = vec![Held::default(); pids.len()];
    Ok(Begun { layout, len: 0, ends: 0, packets: 0, pids, modes, sps, held })
}
impl Begun {
    /// The packets from where it ended on. What is sure of them is kept where the file grows.
    fn go_on(mut self, r: &Reader, packets: u64, grew: bool) -> Begun {
        let from = self.packets.min(packets);
        // (the last part of a growing file is read again the next time)
        let sure = if grew { packets.saturating_sub(AGAIN).max(from) } else { from };
        let threads = 4.min((packets - from) / 80_000 + 1);
        let end = if sure > from { sure } else { packets };
        let mut ranges: Vec<(u64, u64)> = (0..threads).map(|t| (from + (end - from) * t / threads, from + (end - from) * (t + 1) / threads)).collect();
        let first = if sure > from { ranges.len() } else { 0 };
        if first > 0 {
            ranges.push((sure, packets));
        }
        let run = |range: (u64, u64)| scan(r, &self.pids, self.layout, range, &self.modes, &self.sps);
        let parts: Vec<(Vec<Stream>, bool)> = if ranges.len() <= 1 { ranges.iter().map(|r| run(*r)).collect() } else { std::thread::scope(|sc| {
            let h: Vec<_> = ranges.iter().map(|r| { let run = &run; sc.spawn(move || run(*r)) }).collect();
            h.into_iter().map(|h| h.join().unwrap_or_default()).collect()
        }) };
        for (k, (part, _)) in parts.iter().enumerate() {
            for ((h, p), s) in self.held.iter_mut().zip(&self.pids).zip(part) {
                h.add(p, s);
            }
            // (a stream that has nothing behind it yet may go on before it: then all of it is read again the next time)
            if k + 1 == first && parts[..first].iter().all(|p| p.1) {
                (self.len, self.packets, self.ends) = (r.len, sure, Begun::ends(r, self.layout, sure));
                self.clone().keep(r);
            }
        }
        self
    }
}
fn built(r: Reader, b: Begun) -> Result<Container> {
    let Begun { layout: (size, first), pids, mut held, .. } = b;
    let mut c = Container { format: if size == 192 { "mts".into() } else { "ts".into() }, reader: r.clone(), tracks: vec![], meta: BTreeMap::new(), duration: Time::ZERO, blobs: vec![] };
    let mut tracks: Vec<(Track, i64)> = vec![];
    // timestamps of all streams are unwrapped around the first one seen
    let base = held.iter().flat_map(|s| s.aus.first()).find_map(|a| a.dts.or(a.pts)).unwrap_or(0);
    // the pictures first: where their clock jumps, that of the sound does
    let mut order: Vec<usize> = (0..pids.len()).collect();
    order.sort_by_key(|i| pids[*i].kind != Kind::Video);
    let mut splices: Vec<(u64, i64)> = vec![];
    for i in order {
        let p = &pids[i];
        let Held { aus, first_head: head, samples_per: per, .. } = std::mem::take(&mut held[i]);
        if aus.is_empty() {
            continue;
        }
        let ts = TsLayout { pid: p.pid, packet: size as u8, first: first as u8 };
        let mut t = Track { id: p.pid as u32, kind: p.kind, fourcc: *b"ts  ", codec: p.codec.into(), timescale: 90_000, samples: Arc::new(vec![]), atoms: vec![], framing: Framing::Raw, video: None, audio: None, language: p.lang.clone(), start: Time::ZERO, duration: Time::ZERO, timecode: None, meta_head: vec![], open_gop: None, desc_runs: vec![], joins: vec![], nominal_rate: None, ts: Some(ts) };
        let start = if p.kind == Kind::Video {
            let mut own = vec![];
            let x = video(&r, &mut t, p, aus, ts, base, &mut c.meta, &mut own);
            if splices.is_empty() {
                splices = own;
            }
            x
        } else {
            audio(&r, &mut t, p, aus, ts, base, per, &head, &splices)
        };
        if let Some(s) = start {
            tracks.push((t, s));
        }
    }
    let origin = tracks.iter().find(|t| t.0.kind == Kind::Video).or(tracks.iter().min_by_key(|t| t.1)).map_or(0, |t| t.1);
    let no_picture = tracks.iter().all(|t| t.0.kind != Kind::Video);
    for (mut t, s) in tracks {
        t.start = Time::from_scale(s - origin, 90_000);
        // (sound alone begins with what the decoder is late: that is none of it)
        if no_picture && matches!(t.codec.as_str(), "ac3" | "eac3") {
            t.start -= Time::from_scale(crate::audio::AC3_LATE, t.timescale);
        }
        c.tracks.push(t);
    }
    c.tracks.sort_by_key(|t| t.kind != Kind::Video);
    ensure!(!c.tracks.is_empty(), "no usable streams in transport stream");
    c.duration = c.tracks.iter().map(|t| t.start + t.duration).max().unwrap_or_default();
    Ok(c)
}
/// `splices`: where in the file the clock jumps, and what is added to times from there on.
#[allow(clippy::too_many_arguments)]
fn video(r: &Reader, t: &mut Track, p: &Pid, mut aus: Vec<Au>, ts: TsLayout, base: i64, meta: &mut BTreeMap<String, String>, splices: &mut Vec<(u64, i64)>) -> Option<i64> {
    let k = aus.iter().position(|a| a.key)?;
    aus.drain(..k);
    join_fields(p, &mut aus);
    let head = read(r, ts, aus[0].off, (aus[0].size as usize).min(1 << 16)).unwrap_or_default();
    let mut v = VideoDesc { par: (1, 1), bit_depth: 8, chroma: 420, ..Default::default() };
    t.fourcc = *match p.codec { "h264" => b"avc1", "hevc" => b"hvc1", "mpeg1" => b"mp1v", _ => b"mp2v" };
    t.framing = codec::framing_for(p.codec, &[]);
    codec::peek_video(&mut v, &mut t.codec, &mut t.atoms, &mut t.framing, &head, aus[0].size as u32);
    let tick = match p.codec {
        "h264" | "hevc" => {
            let sps = if p.codec == "h264" { codec::annexb(&head).iter().find_map(|n| codec::avc_sps(n)) } else { codec::annexb(&head).iter().find_map(|n| codec::hevc_sps(n)) };
            if p.codec == "h264" {
                for n in codec::annexb(&head).iter().filter(|n| n[0] & 31 == 6) {
                    codec::sei(n, 1).iter().filter(|s| s.0 == 5).for_each(|s| mdpm(&s.1, meta));
                }
            }
            sps.and_then(|s| s.ticks).map(|(n, d)| (d, n))
        }
        _ => codec::mpeg2_sequence(&head).and_then(|m| m.rate),
    };
    t.nominal_rate = tick.and_then(|(n, d)| FrameRate::from_f64(n as f64 / d as f64)).filter(|r| (5. ..300.).contains(&r.fps()));
    // decode times
    let (mut prev, mut jump) = (base, 0i64);
    let nominal = t.nominal_rate.map_or(3600, |r| (90_000. / r.fps()).round() as i64).max(1);
    let mut dts: Vec<i64> = vec![];
    // times of decoding never go back; times of showing do, in streams that have no others
    let back = if aus.iter().any(|a| a.dts.is_some()) { 0 } else { 90_000 };
    for a in &aus {
        let d = match a.dts.or(a.pts) {
            Some(x) => {
                let x = unwrap(prev, x);
                // concatenated or spliced streams: continue seamlessly
                if !dts.is_empty() && (x < prev - back || x > prev + 900_000) {
                    // (from where the pictures before it have got to)
                    let next = dts.last().map_or(prev + jump, |l| *l) + nominal;
                    jump = next - x;
                    if splices.len() < 1 << 16 {
                        splices.push((a.off, jump));
                    }
                }
                prev = x;
                x + jump
            }
            None => dts.last().map_or(base, |l| l + nominal),
        };
        dts.push(d);
    }
    // presentation times; pictures without PTS follow the MPEG rule: B = DTS, others = DTS of the next reference
    let n = aus.len();
    let mut pts: Vec<i64> = (0..n).map(|i| match (aus[i].pts, aus[i].dts) { (Some(x), Some(d)) => dts[i] + (unwrap(d, x) - d), (Some(_), None) => dts[i], _ => i64::MIN }).collect();
    let reorder = aus.iter().any(|a| a.b);
    let mut next_ref = None;
    for i in (0..n).rev() {
        if pts[i] == i64::MIN {
            pts[i] = if aus[i].b || !reorder { dts[i] } else { next_ref.unwrap_or(dts[i] + nominal) };
        }
        if !aus[i].b {
            next_ref = Some(dts[i]);
        }
    }
    let first = pts[0];
    let mut key = 0;
    for i in 0..n {
        if aus[i].key {
            key = i;
        } else if pts[i] < pts[key] && !aus[key].idr {
            t.open_gop = Some(key as u32);
            break;
        }
    }
    let start = if t.open_gop == Some(0) { first } else { pts.iter().copied().min().unwrap_or(first) };
    let mut sorted = pts.clone();
    sorted.sort();
    let samples: Vec<Sample> = (0..n)
        .map(|i| {
            let k = sorted.partition_point(|p| *p <= pts[i]);
            let dur = sorted.get(k).map_or(nominal, |x| x - pts[i]).clamp(1, 90_000 * 60);
            Sample { offset: aus[i].off, size: aus[i].size as u32, dts: dts[i].min(pts[i]) - start, pts: pts[i] - start, dur: dur as u32, sync: aus[i].key }
        })
        .collect();
    t.duration = Time::from_scale(samples.iter().map(|s| s.pts + s.dur as i64).max().unwrap_or(0).max(0), 90_000);
    t.samples = Arc::new(samples);
    t.video = Some(v);
    Some(start)
}
#[allow(clippy::too_many_arguments)]
fn audio(r: &Reader, t: &mut Track, p: &Pid, aus: Vec<Au>, ts: TsLayout, base: i64, per: u32, head: &[u8], splices: &[(u64, i64)]) -> Option<i64> {
    let mut a = AudioDesc { sample_rate: 48000., channels: 2, signed: true, frames_per_packet: per.max(1), ..Default::default() };
    let mut skip = 0u64;
    match p.es {
        Es::Adts => {
            // AudioSpecificConfig from the ADTS header
            let (prof, sf, ch) = (be16(head, 2) >> 14, be16(head, 2) >> 10 & 15, be16(head, 2) >> 6 & 7);
            a.sample_rate = codec::AAC_RATES.get(sf as usize).copied().unwrap_or(48000) as f64;
            a.channels = if ch == 7 { 8 } else { ch.max(1) as u32 };
            let cfg = (prof + 1) << 11 | sf << 7 | ch << 3;
            a.cookie = crate::matroska::make_esds(&cfg.to_be_bytes());
            t.fourcc = *b"mp4a";
        }
        Es::Ac3 => {
            let f = crate::audio::ac3_frame(head)?;
            (a.sample_rate, a.channels) = (f.rate as f64, f.channels);
            t.codec = if f.eac3 { "eac3".into() } else { "ac3".into() };
            t.fourcc = if f.eac3 { *b"ec-3" } else { *b"ac-3" };
        }
        Es::Mpa => {
            let f = crate::audio::mpa_frame(head)?;
            (a.sample_rate, a.channels) = (f.rate as f64, f.channels);
            t.codec = if f.layer == 3 { "mp3".into() } else { "mp2".into() };
            t.fourcc = if f.layer == 3 { *b".mp3" } else { *b".mp2" };
        }
        Es::Lpcm => {
            // HDMV: size, channel layout / rate, bits
            let h = read(r, ts, aus[0].off, 4).ok()?;
            a.channels = [0, 1, 0, 2, 3, 3, 4, 4, 5, 6, 7, 8, 0, 0, 0, 0][(h[2] >> 4) as usize].max(1);
            a.sample_rate = match h[2] & 15 { 4 => 96000., 5 => 192_000., _ => 48000. };
            a.bits = match h[3] >> 6 { 2 | 3 => 24, _ => 16 };
            a.big_endian = true;
            // odd channel counts are padded to even
            a.bytes_per_frame = (a.channels + a.channels % 2) * a.bits / 8;
            t.fourcc = *b"twos";
            skip = 4;
        }
        _ => {}
    }
    a.layout_tag = match a.channels { 1 => 100 << 16 | 1, 2 => 101 << 16 | 2, _ => 0 };
    let rate = a.sample_rate.round() as i64;
    t.timescale = rate;
    let frames = |s: u64| -> i64 { if p.es == Es::Lpcm { (s.saturating_sub(4) / a.bytes_per_frame.max(1) as u64) as i64 } else { per.max(1) as i64 } };
    // positions in samples; resynchronize only when timestamps really disagree
    let first = unwrap(base, aus.iter().find_map(|a| a.pts).unwrap_or(base));
    let (mut pos, mut prev, mut jump, mut end, mut k) = (0i64, first, 0i64, 0i64, 0usize);
    let mut out: Vec<Sample> = Vec::with_capacity(aus.len());
    for x in &aus {
        if let Some(v) = x.pts {
            let y = unwrap(prev, v);
            let by = |j: i64| mul_div(y + j - first, rate, 90_000);
            let mut want = by(jump);
            let odd = !out.is_empty() && (y < prev - 4500 || y > prev + 900_000);
            // where the clock of the pictures jumps, near here in the file, that of the sound does: it lies to the pictures after it as it did
            while let Some((off, j)) = splices.get(k).filter(|s| x.off + NEAR >= s.0) {
                let (there, here) = ((by(*j) - pos).abs(), (want - pos).abs());
                if there < here && there < if odd { rate * 60 } else { rate * 2 } {
                    (jump, want, k, end) = (*j, by(*j), k + 1, pos);
                } else if x.off > off + NEAR {
                    // it did not
                    k += 1;
                } else {
                    break;
                }
            }
            // a jump of its own: it goes on without a hole
            if odd && (want < pos - rate || want > pos + rate * 60) {
                jump = mul_div(pos, 90_000, rate) + first - y;
                want = pos;
            }
            prev = y;
            if (want - pos).abs() > rate / 100 {
                pos = want;
            }
        }
        let n = frames(x.size);
        // (at a jump what lies before the end of what was heard is left out: time does not go back)
        if x.size > skip && n > 0 && pos >= end {
            out.push(Sample { offset: x.off + skip, size: (x.size - skip) as u32, dts: pos, pts: pos, dur: n.min(u32::MAX as i64) as u32, sync: true });
        }
        pos += n;
    }
    if t.codec == "pcm" {
        // one sample per PES: contiguous in the elementary stream only
        a.frames_per_packet = 1;
    }
    t.duration = Time::from_scale(out.iter().map(|s| s.pts + s.dur as i64).max().unwrap_or(0).max(0), rate);
    t.samples = Arc::new(out);
    t.audio = Some(a);
    Some(first)
}
/// AVCHD camera metadata (MDPM) in user data SEI: date, time and manufacturer.
fn mdpm(d: &[u8], m: &mut BTreeMap<String, String>) {
    let Some(i) = find(d, b"MDPM") else { return };
    let n = d.get(i + 4).copied().unwrap_or(0) as usize;
    let mut date = None;
    for e in d.get(i + 5..).unwrap_or(&[]).as_chunks::<5>().0.iter().take(n) {
        let bcd = |b: u8| (b >> 4) as u32 * 10 + (b & 15) as u32;
        match e[0] {
            0x18 => date = Some(format!("{:02}{:02}-{:02}", bcd(e[2]), bcd(e[3]), bcd(e[4]))),
            0x19 => {
                if let Some(d) = date.take() {
                    meta::put(m, "date", format!("{d}-{:02}T{:02}:{:02}:{:02}", bcd(e[1]), bcd(e[2]), bcd(e[3]), bcd(e[4])));
                }
            }
            0xe0 => {
                let make = match be16(e, 1) { 0x0103 => "Panasonic", 0x0108 => "Sony", 0x1011 => "Canon", 0x1104 => "JVC", _ => "" };
                meta::put(m, "camera.make", make);
            }
            _ => {}
        }
    }
}
