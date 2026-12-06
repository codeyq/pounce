//! MXF (SMPTE ST 377) OP1a and OP-Atom: XDCAM, XAVC, XF-AVC, AVC-Intra, ProRes, DNx, IMX; PCM/AES3 sound; index tables with temporal offsets.
//! Essence is never scanned when an index table exists: element positions are predicted from the index and verified on a sample of edit units.
use crate::bytes::*;
use crate::*;
use std::collections::HashMap;

const MAX_UNITS: usize = 4_000_000;
/// Clip-wrapped sound is listed in pieces of this size.
const CLIP_STEP: u64 = 1 << 30;
type Ul = [u8; 16];

// ------------------------------------------------------------------ KLV
#[derive(Copy, Clone, Debug)]
struct Klv {
    key: Ul,
    start: u64,
    val: u64,
    len: u64,
}
impl Klv {
    fn end(&self) -> u64 { self.val.saturating_add(self.len) }
    fn is_fill(&self) -> bool { self.key[..7] == [6, 14, 0x2b, 0x34, 1, 1, 1] && self.key[8..12] == [3, 1, 2, 0x10] }
    fn is_essence(&self) -> bool { self.key[..6] == [6, 14, 0x2b, 0x34, 1, 2] && matches!(self.key[8..12], [0x0d, 1, 3, 1] | [0x0e, 4, 3, 1] | [0x0e, 0x0f, 3, 1] | [0x0e, 0x15, ..]) }
    fn is_system(&self) -> bool { self.key[..5] == [6, 14, 0x2b, 0x34, 2] && self.key[8..11] == [0x0d, 1, 3] }
    fn is_partition(&self) -> bool { self.key[..7] == [6, 14, 0x2b, 0x34, 2, 5, 1] && self.key[8..13] == [0x0d, 1, 2, 1, 1] }
    fn track(&self) -> u32 { be32(&self.key, 12) }
}
/// Parses a KLV header from bytes at file position `at`.
fn klv(b: &[u8], at: u64) -> Option<Klv> { klv_any(b, at).filter(|k| k.key[..4] == [6, 14, 0x2b, 0x34]) }
/// The same with a key that is no label of SMPTE (those of Avid's object directory, which lie among the header metadata).
fn klv_any(b: &[u8], at: u64) -> Option<Klv> {
    let key: Ul = *b.first_chunk::<16>()?;
    let l = *b.get(16)?;
    let (len, n) = if l < 0x80 { (l as u64, 1) } else {
        let k = (l & 0x7f) as usize;
        if k > 8 || b.len() < 17 + k {
            return None;
        }
        (b[17..17 + k].iter().fold(0u64, |a, x| a << 8 | *x as u64), 1 + k)
    };
    Some(Klv { key, start: at, val: at + 16 + n as u64, len })
}
fn klv_at(r: &Reader, at: u64) -> Option<Klv> {
    let mut b = [0u8; 32];
    let n = r.len.saturating_sub(at).min(32) as usize;
    r.read_at(at, &mut b[..n]).ok()?;
    klv(&b[..n], at)
}
/// Sequential KLV walk with a read-ahead window for small items.
struct Walk<'a> {
    r: &'a Reader,
    pos: u64,
    end: u64,
    win: Vec<u8>,
    win_at: u64,
}
impl<'a> Walk<'a> {
    fn new(r: &'a Reader, pos: u64, end: u64) -> Self { Walk { r, pos, end: end.min(r.len), win: vec![], win_at: 0 } }
    fn next(&mut self) -> Option<Klv> {
        if self.pos.saturating_add(17) > self.end {
            return None;
        }
        let have = |s: &Self| s.pos >= s.win_at && s.pos + 32 <= s.win_at + s.win.len() as u64;
        if !have(self) {
            self.win = self.r.read_some(self.pos, 1 << 16);
            self.win_at = self.pos;
        }
        // what nobody but its maker knows is passed over (ST 377-1, 6.4: dark metadata), as long as it can be one: it has a length, and ends
        let b = &self.win[(self.pos - self.win_at) as usize..];
        let k = klv(b, self.pos).or_else(|| klv_any(b, self.pos).filter(|k| k.key[0] != 0 && b[16] >= 0x80 && k.len > 0 && k.end() <= self.end))?;
        self.pos = k.end().max(self.pos + 17);
        Some(k)
    }
    fn value(&self, k: &Klv, max: u64) -> Vec<u8> {
        let n = k.len.min(max);
        if k.val >= self.win_at && k.val + n <= self.win_at + self.win.len() as u64 {
            let a = (k.val - self.win_at) as usize;
            return self.win[a..a + n as usize].to_vec();
        }
        self.r.read_some(k.val, n as usize)
    }
}

// ------------------------------------------------------------------ partitions, sets, index segments
#[derive(Clone, Debug, Default)]
struct Partition {
    at: u64,
    prev: u64,
    footer: u64,
    body_sid: u32,
    body_offset: u64,
    /// First KLV after the pack.
    first: u64,
    /// First essence KLV and the value of it (clip wrapping).
    essence: Option<Klv>,
    end: u64,
}
fn partition(r: &Reader, at: u64) -> Option<Partition> {
    let k = klv_at(r, at).filter(|k| k.is_partition() && (2..=4).contains(&k.key[13]))?;
    let b = r.read_some(k.val, k.len.min(4096) as usize);
    let mut c = Cur::new(&b);
    c.skip(8);
    let _this = c.u64();
    let (prev, footer) = (c.u64(), c.u64());
    c.skip(16);
    c.u32();
    let (body_offset, body_sid) = (c.u64(), c.u32());
    c.ok.then_some(Partition { at, prev, footer, body_sid, body_offset, first: k.end(), essence: None, end: r.len })
}
#[derive(Clone, Debug, Default)]
struct Set {
    kind: u8,
    tags: Vec<(u16, Vec<u8>)>,
}
impl Set {
    fn get(&self, t: u16) -> &[u8] { self.tags.iter().find(|x| x.0 == t).map_or(&[], |x| x.1.as_slice()) }
    fn has(&self, t: u16) -> bool { self.tags.iter().any(|x| x.0 == t) }
    fn u8(&self, t: u16) -> u8 { self.get(t).first().copied().unwrap_or(0) }
    fn u16(&self, t: u16) -> u16 { be16(self.get(t), 0) }
    fn u32(&self, t: u16) -> u32 { be32(self.get(t), 0) }
    fn i64(&self, t: u16) -> i64 { be64(self.get(t), 0) as i64 }
    fn ratio(&self, t: u16) -> Option<(i64, i64)> { let b = self.get(t); (b.len() >= 8 && be32(b, 0) > 0 && be32(b, 4) > 0).then(|| (be32(b, 0) as i64, be32(b, 4) as i64)) }
    fn ul(&self, t: u16) -> Ul { self.get(t).first_chunk().copied().unwrap_or_default() }
    fn tail(&self, t: u16) -> String { self.get(t).get(8..16).map(|b| b.iter().map(|x| format!("{x:02x}")).collect()).unwrap_or_default() }
    fn refs(&self, t: u16) -> Vec<Ul> {
        let b = self.get(t);
        if b.len() == 16 { vec![self.ul(t)] } else { b.get(8..).unwrap_or(&[]).as_chunks::<16>().0.iter().take(be32(b, 0).min(4096) as usize).copied().collect() }
    }
    fn text(&self, t: u16) -> String { utf16be(&self.get(t)[..self.get(t).len().min(512)]) }
}
#[derive(Clone, Debug, Default)]
struct Segment {
    start: i64,
    dur: i64,
    unit_bytes: u32,
    sid: u32,
    body_sid: u32,
    deltas: Vec<(u8, u32)>,
    entries: Vec<u8>,
    entry_len: usize,
    n: usize,
}
#[derive(Default)]
struct Meta {
    sets: HashMap<Ul, Set>,
    primer: HashMap<u16, Ul>,
    segments: Vec<Segment>,
    bytes: usize,
    klvs: usize,
}
impl Meta {
    fn add(&mut self, w: &Walk, k: &Klv) {
        let key = &k.key;
        if key[..7] == [6, 14, 0x2b, 0x34, 2, 5, 1] && key[8..15] == [0x0d, 1, 2, 1, 1, 5, 1] {
            let b = w.value(k, 1 << 20);
            for e in b.get(8..).unwrap_or(&[]).as_chunks::<18>().0.iter().take(be32(&b, 0) as usize) {
                if let Some(u) = e[2..].first_chunk() {
                    self.primer.insert(be16(e, 0), *u);
                }
            }
        } else if key[..4] == [6, 14, 0x2b, 0x34] && key[4] == 2 && key[5] == 0x53 && key[8..14] == [0x0d, 1, 1, 1, 1, 1] {
            if self.sets.len() >= 65536 || k.len > 1 << 24 || self.bytes > 64 << 20 {
                return;
            }
            let b = w.value(k, 1 << 24);
            self.bytes += b.len();
            let mut s = Set { kind: key[14], tags: vec![] };
            let mut c = Cur::new(&b);
            while c.left() >= 4 && s.tags.len() < 1024 {
                let (t, n) = (c.u16(), c.u16() as usize);
                let v = c.take(n);
                if !c.ok {
                    break;
                }
                s.tags.push((t, v.to_vec()));
            }
            let id = s.ul(0x3c0a);
            // later partitions carry the more complete copy
            self.sets.insert(id, s);
        } else if key[..7] == [6, 14, 0x2b, 0x34, 2, 0x53, 1] && key[8..14] == [0x0d, 1, 2, 1, 1, 0x10] {
            if k.len > 128 << 20 || self.bytes > 160 << 20 || self.segments.len() > 100_000 {
                return;
            }
            let b = w.value(k, 128 << 20);
            self.bytes += b.len();
            let mut s = Segment::default();
            let mut c = Cur::new(&b);
            while c.left() >= 4 {
                let (t, n) = (c.u16(), c.u16() as usize);
                // large entry arrays overflow the 16-bit length: trust the batch header instead
                let batch = matches!(t, 0x3f0a | 0x3f09).then(|| { let h = c.b.get(c.p..).unwrap_or(&[]); (be32(h, 0) as usize).saturating_mul(be32(h, 4) as usize).saturating_add(8) });
                let n = match batch {
                    Some(x) if x > n && (x & 0xffff) == n && x <= c.left() => x,
                    _ => n,
                };
                let v = c.take(n);
                if !c.ok {
                    break;
                }
                match t {
                    0x3f0c => s.start = be64(v, 0) as i64,
                    0x3f0d => s.dur = be64(v, 0) as i64,
                    0x3f05 => s.unit_bytes = be32(v, 0),
                    0x3f06 => s.sid = be32(v, 0),
                    0x3f07 => s.body_sid = be32(v, 0),
                    0x3f09 => {
                        let l = be32(v, 4) as usize;
                        if l >= 6 {
                            s.deltas = v.get(8..).unwrap_or(&[]).chunks_exact(l).take(be32(v, 0).min(256) as usize).map(|e| (e[1], be32(e, 2))).collect();
                        }
                    }
                    0x3f0a => {
                        let l = be32(v, 4) as usize;
                        let body = v.get(8..).unwrap_or(&[]);
                        if l >= 11 {
                            s.n = (be32(v, 0) as usize).min(body.len() / l);
                            s.entry_len = l;
                            s.entries = body[..s.n * l].to_vec();
                        }
                    }
                    _ => {}
                }
            }
            // Avid's index of pictures of two fields has an entry for each of them, and one for the end
            if s.dur > 1 && s.n as i64 == s.dur.saturating_mul(2).saturating_add(1) {
                s.entries = s.entries.chunks_exact(s.entry_len).step_by(2).flat_map(|e| [&[(e[0] as i8 / 2) as u8], &e[1..]].concat()).collect();
                s.n = s.dur as usize + 1;
            }
            if s.start >= 0 && (s.n > 0 || s.unit_bytes > 0) {
                self.segments.push(s);
            }
        }
    }
}
/// Header metadata, index segments and the first essence element of a partition.
fn read_partition(r: &Reader, p: &mut Partition, m: &mut Meta) {
    let mut w = Walk::new(r, p.first, p.end);
    while m.klvs < 1_000_000 {
        m.klvs += 1;
        let Some(k) = w.next() else { break };
        if k.is_partition() {
            if k.start > p.at && (2..=4).contains(&k.key[13]) {
                p.end = p.end.min(k.start);
                break;
            }
            m.add(&w, &k);
        } else if k.is_essence() || k.is_system() {
            p.essence = Some(k);
            break;
        } else if !k.is_fill() {
            m.add(&w, &k);
        }
    }
}
/// KLVs of a file that is being written (media-growing), one after the other: the next look goes on where this one ended. None of a file that does not grow.
#[derive(Clone)]
struct Chain { first: u64, tail: u64, ks: Vec<Klv> }
static CHAINS: std::sync::Mutex<Vec<((u64, u64), Chain)>> = std::sync::Mutex::new(Vec::new());
impl Chain {
    /// What stands before the end of what was read: another recording is read from its beginning.
    fn tail(r: &Reader, ks: &[Klv]) -> u64 {
        let end = ks.last().map_or(0, Klv::end);
        hash64(&r.read_some(end.saturating_sub(1 << 16), 1 << 16), end)
    }
    fn of(r: &Reader, first: u64) -> Option<Vec<Klv>> {
        let id = r.alone()?;
        let grew = grew(r, r.len);
        let kept = { let mut g = CHAINS.lock().unwrap_or_else(|e| e.into_inner()); g.iter().position(|c| c.0 == id).map(|i| g.swap_remove(i).1) };
        let kept = kept.filter(|c| c.first == first && c.ks.last().is_none_or(|k| k.end() <= r.len) && c.tail == Chain::tail(r, &c.ks));
        if kept.is_none() && !grew {
            return None;
        }
        let mut ks = kept.map_or(vec![], |c| c.ks);
        let mut at = ks.last().map_or(first, |k| k.end().max(k.start + 17));
        let mut w = Peek::new(r, 1024);
        let mut more = vec![];
        while ks.len() + more.len() < MAX_UNITS {
            let Some(k) = klv(w.get(at, 32), at) else { break };
            at = k.end().max(at + 17);
            // (the last one may not be there to its end)
            if k.end() <= r.len && more.is_empty() { ks.push(k) } else { more.push(k) }
        }
        let c = Chain { first, tail: Chain::tail(r, &ks), ks: ks.clone() };
        let mut g = CHAINS.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|c| c.0 != id);
        g.truncate(3);
        g.insert(0, (id, c));
        ks.extend(more);
        Some(ks)
    }
}
fn partitions(r: &Reader, base: u64, chain: &mut Option<Vec<Klv>>) -> Vec<Partition> {
    let mut at: Vec<u64> = vec![];
    // random index pack
    let tail = r.read_some(r.len.saturating_sub(4), 4);
    let n = be32(&tail, 0) as u64;
    if (16..1 << 24).contains(&n) && n <= r.len {
        if let Some(k) = klv_at(r, r.len - n).filter(|k| k.is_partition() && k.key[13] == 0x11) {
            let b = r.read_some(k.val, k.len.min(1 << 24) as usize);
            at = b.as_chunks::<12>().0.iter().map(|e| base.saturating_add(be64(e, 4))).take(100_000).collect();
        }
    }
    let Some(head) = partition(r, base) else { return vec![] };
    if at.is_empty() && head.footer > 0 {
        // footer chain
        let mut next = head.footer;
        for _ in 0..100_000 {
            let Some(p) = partition(r, base.saturating_add(next)) else { break };
            at.push(p.at);
            if p.prev >= next || p.prev == 0 {
                break;
            }
            next = p.prev;
        }
    }
    at.push(base);
    at.sort();
    at.dedup();
    let mut o: Vec<Partition> = at.iter().filter_map(|a| partition(r, *a)).collect();
    if o.len() <= 1 {
        // open file without footer: scan for body partitions
        *chain = Chain::of(r, head.first);
        let mut at = head.first;
        let mut w = Peek::new(r, 1024);
        for i in 0..MAX_UNITS {
            let k = match &chain {
                Some(c) => c.get(i).copied(),
                None => klv(w.get(at, 32), at),
            };
            let Some(k) = k else { break };
            at = k.end().max(at + 17);
            if k.is_partition() && (2..=4).contains(&k.key[13]) {
                if let Some(p) = partition(r, k.start) {
                    o.push(p);
                }
                if o.len() > 100_000 {
                    break;
                }
            }
        }
    }
    for i in 0..o.len() {
        o[i].end = o.get(i + 1).map_or(r.len, |n| n.at);
    }
    o
}

// ------------------------------------------------------------------ essence
/// Maps essence-container stream offsets to file offsets.
struct Stream { parts: Vec<(u64, u64, u64)> }
impl Stream {
    fn file(&self, off: u64) -> Option<u64> {
        let i = self.parts.partition_point(|p| p.0 <= off).checked_sub(1)?;
        let (s, f, n) = self.parts[i];
        (off - s < n).then(|| f.saturating_add(off - s))
    }
}
#[derive(Copy, Clone, Debug)]
struct Elem { track: u32, rel: u64, hdr: u64, len: u64 }
/// Elements of the content package at `pos` (frame wrapping).
fn elements(r: &Reader, pos: u64, limit: u64) -> Vec<Elem> {
    let mut o: Vec<Elem> = vec![];
    let mut at = pos;
    for _ in 0..96 {
        if at >= limit {
            break;
        }
        let Some(k) = klv_at(r, at) else { break };
        if k.is_partition() && !k.is_system() {
            break;
        }
        if k.is_essence() {
            if o.iter().any(|e| e.track == k.track()) {
                break;
            }
            o.push(Elem { track: k.track(), rel: k.start - pos, hdr: k.val - k.start, len: k.len });
        } else if k.is_system() && at > pos && !o.is_empty() {
            break;
        }
        at = k.end();
    }
    o
}
struct Units { off: Vec<u64>, flags: Vec<u8>, temporal: Vec<i8>, slices: Vec<u32>, per: usize, deltas: Vec<(u8, u32)>, cbe: bool }
/// Edit unit table from index segments: stream offsets, random access flags, temporal offsets and slice offsets.
fn units(segs: &[Segment], count: usize, stream_len: u64, clip: bool) -> Units {
    let mut u = Units { off: vec![], flags: vec![], temporal: vec![], slices: vec![], per: 0, deltas: vec![], cbe: false };
    let mut segs: Vec<&Segment> = segs.iter().collect();
    segs.sort_by_key(|s| (s.start, std::cmp::Reverse(s.n)));
    let mut base = 0u64;
    let mut seen = false;
    for s in segs {
        if s.unit_bytes > 0 {
            // smaller than a KLV header and a frame of sound: not a content package
            if s.unit_bytes < 24 && !clip {
                continue;
            }
            if seen && s.start < u.off.len() as i64 {
                continue;
            }
            seen = true;
            u.cbe = true;
            let room = (stream_len.saturating_sub(base) / s.unit_bytes as u64).min(MAX_UNITS as u64) as usize;
            let n = if s.dur > 0 { s.dur as usize } else { count };
            let n = n.min(room).min(MAX_UNITS.saturating_sub(u.off.len()));
            u.off.extend((0..n as u64).map(|i| base + i * s.unit_bytes as u64));
            base += n as u64 * s.unit_bytes as u64;
            if u.deltas.is_empty() {
                u.deltas = s.deltas.clone();
            }
        } else if s.n > 0 {
            let skip = (u.off.len() as i64 - s.start).max(0) as usize;
            if skip >= s.n || s.start > u.off.len() as i64 {
                continue;
            }
            let per = (s.entry_len - 11) / 4;
            if u.off.is_empty() {
                u.per = per.min(255);
                u.deltas = s.deltas.clone();
            }
            for e in s.entries.chunks_exact(s.entry_len).skip(skip) {
                if u.off.len() >= MAX_UNITS {
                    break;
                }
                u.off.push(be64(e, 3));
                u.flags.push(e[2]);
                u.temporal.push(e[0] as i8);
                for k in 0..u.per {
                    u.slices.push(be32(e, 11 + k * 4));
                }
            }
        }
    }
    u
}
impl Units {
    /// Offset of delta entry `i` inside edit unit `n`.
    fn delta(&self, i: usize, n: usize) -> Option<u64> {
        let (slice, d) = *self.deltas.get(i)?;
        let s = if slice == 0 { 0 } else { *self.slices.get(n * self.per + slice as usize - 1).filter(|_| slice as usize <= self.per)? };
        Some(s as u64 + d as u64)
    }
}
enum Off { Const(u64), Delta(usize) }
enum Len { Const(u64), Cadence(Vec<u64>), ToNext }
/// Element table for all edit units: (track number -> per-unit (file offset, size)).
fn frame_wrapped(r: &Reader, u: &Units, st: &Stream, limit: u64) -> HashMap<u32, Vec<(u64, u32)>> {
    let n = u.off.len();
    let file = |i: usize| st.file(u.off[i]);
    let unit_end = |i: usize| -> u64 { if i + 1 < n && u.off[i + 1] > u.off[i] { file(i).map_or(limit, |f| f.saturating_add(u.off[i + 1] - u.off[i])) } else { limit } };
    let walk = |i: usize| -> Vec<Elem> { file(i).map(|f| elements(r, f, unit_end(i).max(f.saturating_add(1)))).unwrap_or_default() };
    let mut out: HashMap<u32, Vec<(u64, u32)>> = HashMap::new();
    if n == 0 {
        return out;
    }
    // sample the first units and a spread over the file
    let mut probe: Vec<usize> = (0..n.min(24)).collect();
    probe.extend((1..=12).map(|k| n * k / 13).filter(|i| *i >= 24 && *i < n));
    if n > 24 {
        probe.push(n - 1);
    }
    let seen: Vec<(usize, Vec<Elem>)> = probe.iter().map(|&i| (i, walk(i))).filter(|x| !x.1.is_empty()).collect();
    let Some((_, first)) = seen.first() else { return out };
    let mut plan: Vec<(u32, u64, Off, Len)> = vec![];
    for (k, e) in first.iter().enumerate() {
        let all: Option<Vec<(usize, Elem)>> = seen.iter().map(|(i, v)| v.get(k).filter(|x| x.track == e.track && x.hdr == e.hdr).map(|x| (*i, *x))).collect();
        let Some(all) = all else { break };
        let off = if all.iter().all(|x| x.1.rel == e.rel) { Some(Off::Const(e.rel)) } else { (0..u.deltas.len()).find(|d| all.iter().all(|x| u.delta(*d, x.0) == Some(x.1.rel))).map(Off::Delta) };
        let next = |x: &(usize, Elem)| -> u64 { seen.iter().find(|s| s.0 == x.0).and_then(|s| s.1.get(k + 1)).map(|n| n.rel).unwrap_or_else(|| unit_end(x.0).saturating_sub(file(x.0).unwrap_or(0))) };
        let len = if all.iter().all(|x| x.1.len == e.len) {
            Some(Len::Const(e.len))
        } else if let Some(p) = (2..=10).find(|p| all.iter().all(|x| seen.get(x.0 % p).and_then(|s| s.1.get(k)).is_some_and(|y| y.len == x.1.len))) {
            Some(Len::Cadence((0..p).filter_map(|i| seen.get(i).and_then(|s| s.1.get(k)).map(|y| y.len)).collect()))
        } else if all.iter().all(|x| x.1.rel.saturating_add(x.1.hdr).saturating_add(x.1.len) == next(x)) {
            Some(Len::ToNext)
        } else {
            None
        };
        match (off, len) {
            (Some(o), Some(l)) => plan.push((e.track, e.hdr, o, l)),
            _ => break,
        }
    }
    if plan.len() == first.len() && seen.len() == probe.len() {
        for i in 0..n {
            let Some(f) = file(i) else { continue };
            let rels: Vec<u64> = plan.iter().map(|p| match p.2 { Off::Const(v) => v, Off::Delta(d) => u.delta(d, i).unwrap_or(u64::MAX / 4) }).collect();
            for (k, (track, hdr, _, l)) in plan.iter().enumerate() {
                let len = match l {
                    Len::Const(v) => *v,
                    Len::Cadence(v) => v[i % v.len()],
                    Len::ToNext => rels.get(k + 1).copied().unwrap_or_else(|| unit_end(i).saturating_sub(f)).saturating_sub(rels[k] + hdr),
                };
                let at = f.saturating_add(rels[k]).saturating_add(*hdr);
                push(out.entry(*track).or_default(), i, at, len, r.len);
            }
        }
        return out;
    }
    // irregular packages: read every KLV header, in parallel
    if n > 2_000_000 {
        return HashMap::new();
    }
    let threads = 4.min(n.div_ceil(256));
    let run = |t: usize| (n * t / threads..n * (t + 1) / threads).filter_map(|i| Some((i, file(i)?, walk(i)))).collect::<Vec<_>>();
    let parts: Vec<Vec<(usize, u64, Vec<Elem>)>> = if threads <= 1 { vec![run(0)] } else { std::thread::scope(|sc| {
        let h: Vec<_> = (0..threads).map(|t| { let run = &run; sc.spawn(move || run(t)) }).collect();
        h.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    }) };
    for (i, f, v) in parts.into_iter().flatten() {
        for e in v {
            push(out.entry(e.track).or_default(), i, f.saturating_add(e.rel).saturating_add(e.hdr), e.len, r.len);
        }
    }
    out
}
/// Keeps the per-unit vector dense: missing units are zero-sized.
fn push(v: &mut Vec<(u64, u32)>, i: usize, at: u64, len: u64, file_len: u64) {
    v.resize(v.len().max(i), (0, 0));
    if v.len() == i {
        v.push(if len <= u32::MAX as u64 && at.checked_add(len).is_some_and(|e| e <= file_len) { (at, len as u32) } else { (0, 0) });
    }
}
/// No index table: read every KLV header of the essence container.
fn scan(r: &Reader, parts: &[&Partition], chain: Option<&[Klv]>) -> HashMap<u32, Vec<(u64, u32)>> {
    let mut out: HashMap<u32, Vec<(u64, u32)>> = HashMap::new();
    let mut total = 0;
    for p in parts {
        let Some(e) = p.essence else { continue };
        let mut at = e.start;
        let mut w = Peek::new(r, 256);
        // (where that is in what was read of a file that grows)
        let mut known = chain.map(|c| c[c.partition_point(|k| k.start < at)..].iter());
        while at < p.end && total < MAX_UNITS {
            total += 1;
            let k = match &mut known {
                Some(c) => c.next().copied(),
                None => klv(w.get(at, 32), at),
            };
            let Some(k) = k else { break };
            if k.is_partition() && !k.is_system() {
                break;
            }
            if k.is_essence() {
                let v = out.entry(k.track()).or_default();
                let n = v.len();
                push(v, n, k.val, k.len, r.len);
            }
            at = k.end().max(at + 17);
        }
    }
    out
}

// ------------------------------------------------------------------ codecs and colour
fn video_codec(coding: &Ul, container: &Ul) -> String {
    let (c, e) = (&coding[8..], &container[8..]);
    match c {
        [4, 1, 2, 2, 3, 6, p, ..] => return ["", "prores_422_proxy", "prores_422_lt", "prores_422", "prores_422_hq", "prores_4444", "prores_4444_xq"].get(*p as usize).filter(|s| !s.is_empty()).unwrap_or(&"prores_422").to_string(),
        [4, 1, 2, 2, 1, 0x31..=0x3f, ..] => return "h264".into(),
        [4, 1, 2, 2, 1, 0x41..=0x4f, ..] => return "hevc".into(),
        [4, 1, 2, 2, 1, 1..=0x10, ..] => return "mpeg2".into(),
        [4, 1, 2, 2, 1, 0x20..=0x2f, ..] => return "mpeg4".into(),
        [4, 1, 2, 2, 2, ..] => return "dv".into(),
        [4, 1, 2, 2, 3, 1, ..] => return "jpeg2000".into(),
        [4, 1, 2, 2, 0x71, ..] => return "dnxhd".into(),
        [0x0e, 4, 2, 1, 2, 4, ..] => return "dnxhd".into(),
        [0x0e, 4, 2, 1, 2, 0x11, ..] => return "prores_422".into(),
        _ => {}
    }
    match e {
        [0x0d, 1, 3, 1, 2, 1, ..] => "mpeg2",
        [0x0d, 1, 3, 1, 2, 2, ..] => "dv",
        [0x0d, 1, 3, 1, 2, 4 | 6 | 7 | 8, ..] => "mpeg2",
        [0x0d, 1, 3, 1, 2, 5, ..] => "raw_video",
        [0x0d, 1, 3, 1, 2, 0x0c, ..] => "jpeg2000",
        [0x0d, 1, 3, 1, 2, 0x10, ..] => "h264",
        [0x0d, 1, 3, 1, 2, 0x11, ..] => "dnxhd",
        [0x0d, 1, 3, 1, 2, 0x1c, ..] => "prores_422",
        // DNxUncompressed (SMPTE RDD 50:2019 Table 4)
        [0x0d, 1, 3, 1, 2, 0x1e, ..] => "dnxuc",
        // (register, Labels: MXFGCHEVCNALUnitStream, 021fh)
        [0x0d, 1, 3, 1, 2, 0x1f, ..] => "hevc",
        [0x0e, 0x15, 0, 4, 2, 0x10, ..] => "hevc",
        [0x0e, 6, ..] => "xocn",
        [0x0e, 0x17, ..] => "arriraw",
        [0x0e, 4, 3, 1, ..] => "dnxhd",
        _ => "",
    }
    .into()
}
/// The packings of the components of a DNxUncompressed picture of `n` bytes at `o`, in their order: a 'pack' of boxes of a 32-bit little-endian size
/// and a fourcc (SMPTE RDD 50:2019 5, 5.1), a component an 'icmp' of a 'sinf' and an 'sdat' or, if it is the only one, the two alone (5.3, 5.3.3); the
/// 'sinf' holds width, height, then the packing (5.3.1). Only the heads of the boxes are read.
fn dnxuc_kinds(r: &Reader, o: u64, n: u64) -> Vec<[u8; 4]> {
    let head = |at: u64, len: usize| -> Option<(u64, Vec<u8>)> {
        let h = r.read_some(o + at, 8 + len);
        let size = u32::from_le_bytes(h.get(..4)?.try_into().ok()?) as u64;
        (size >= 8).then_some((size, h))
    };
    let sinf = |h: &[u8]| -> Option<[u8; 4]> { h.get(4..8).filter(|k| *k == b"sinf")?; h.get(16..20)?.try_into().ok() };
    let mut out = vec![];
    let Some((size, _)) = head(0, 0).filter(|(_, h)| h.get(4..8) == Some(b"pack")) else { return out };
    let end = size.min(n);
    let mut at = 8;
    while let Some((size, h)) = head(at, 20).filter(|(s, _)| at + s <= end) {
        if h.get(4..8) == Some(b"icmp") {
            // its first box that is a 'sinf'
            let mut inner = at + 8;
            while let Some((s, h2)) = head(inner, 12).filter(|(s, _)| inner + s <= at + size) {
                if let Some(k) = sinf(&h2) {
                    out.push(k);
                    break;
                }
                inner += s;
            }
        } else if let Some(k) = sinf(&h) {
            out.push(k);
        }
        at += size;
    }
    out
}
/// Looks at the first frame when the labels do not tell.
fn sniff(h: &[u8]) -> &'static str {
    if h.get(4..8) == Some(b"icpf") {
        return "prores_422";
    }
    if codec::dnx_header(h).is_some() {
        return "dnxhd";
    }
    if h.starts_with(&[0xff, 0x4f, 0xff, 0x51]) {
        return "jpeg2000";
    }
    if h.starts_with(&[0, 0, 1, 0xb3]) || h.starts_with(&[0, 0, 1, 0]) {
        return "mpeg2";
    }
    let nals = codec::annexb(&h[..h.len().min(4096)]);
    let t: Vec<u8> = nals.iter().filter_map(|n| n.first().copied()).collect();
    if t.iter().any(|b| matches!(b >> 1 & 63, 32..=35)) && t.iter().any(|b| b >> 1 & 63 == 33) {
        return "hevc";
    }
    if t.iter().any(|b| b & 31 == 7) || t.first().is_some_and(|b| b & 31 == 9) {
        return "h264";
    }
    ""
}
fn h273(v: &mut VideoDesc, d: &Set) {
    let code = |t: u16, base: &str| -> u8 { let s = d.tail(t); if s.starts_with(base) { u8::from_str_radix(&s[base.len()..base.len() + 2], 16).unwrap_or(0) } else { 0 } };
    v.tags.transfer = match code(0x3210, "0401010101") { 1 => 5, 2 => 1, 3 => 7, 6 | 0x12 => 8, 7 => 17, 8 => 11, 9 => 14, 0x0a => 16, 0x0b => 18, 0x0d => 13, _ => v.tags.transfer };
    v.tags.primaries = match code(0x3219, "0401010103") { 1 => 6, 2 => 5, 3 => 1, 4 => 9, 5 => 10, 6 => 12, 0x0a => 11, _ => v.tags.primaries };
    v.tags.matrix = match code(0x321a, "0401010102") { 1 => 6, 2 => 1, 3 => 7, 4 => 8, 5 => 0, 6 => 9, 7 => 14, _ => v.tags.matrix };
}

// ------------------------------------------------------------------ open
pub fn open(r: Reader) -> Result<Container> {
    let head = r.read_some(0, 70_000);
    let base = head.windows(14).position(|w| w[..7] == [6, 14, 0x2b, 0x34, 2, 5, 1] && w[8..13] == [0x0d, 1, 2, 1, 1] && w[13] == 2).context("no MXF header partition")? as u64;
    let mut chain = None;
    let mut parts = partitions(&r, base, &mut chain);
    ensure!(!parts.is_empty(), "damaged MXF header partition");
    let mut m = Meta::default();
    // the footer repeats the header metadata in its final form: read it last
    for p in parts.iter_mut() {
        read_partition(&r, p, &mut m);
    }
    let mut c = Container { format: "mxf".into(), reader: r.clone(), tracks: vec![], meta: BTreeMap::new(), duration: Time::ZERO, blobs: vec![] };
    let by_kind = |k: u8| { let mut v: Vec<&Set> = m.sets.values().filter(|s| s.kind == k).collect(); v.sort_by_key(|s| s.ul(0x3c0a)); v };
    for s in by_kind(0x30) {
        let (co, pr) = (s.text(0x3c01), s.text(0x3c02));
        meta::put(&mut c.meta, "encoder", format!("{co} {pr}").trim());
        let b = s.get(0x3c06);
        if b.len() >= 8 && be16(b, 0) > 1970 {
            meta::put(&mut c.meta, "creation_time", format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", be16(b, 0), b[2], b[3], b[4], b[5], b[6]));
        }
        if co.eq_ignore_ascii_case("sony") {
            meta::put(&mut c.meta, "camera.make", "Sony");
        } else if co.eq_ignore_ascii_case("canon") {
            meta::put(&mut c.meta, "camera.make", "Canon");
        } else if co.to_ascii_lowercase().contains("panasonic") {
            meta::put(&mut c.meta, "camera.make", "Panasonic");
        } else if co.to_ascii_lowercase().contains("arri") {
            meta::put(&mut c.meta, "camera.make", "ARRI");
        }
    }
    let get = |id: &Ul| m.sets.get(id);
    let sids: Vec<(Vec<u8>, u32, u32)> = by_kind(0x23).iter().map(|s| (s.get(0x2701).to_vec(), s.u32(0x3f07), s.u32(0x3f06))).collect();
    let source = |umid: &[u8]| m.sets.values().find(|s| s.kind == 0x37 && s.get(0x4401) == umid && !umid.is_empty());
    let tracks_of = |p: &Set| -> Vec<&Set> { p.refs(0x4403).iter().filter_map(get).filter(|t| matches!(t.kind, 0x39..=0x3b)).collect() };
    let comps = |t: &Set| -> Vec<&Set> { get(&t.ul(0x4803)).map(|s| if s.kind == 0x0f { s.refs(0x1001).iter().filter_map(get).collect() } else { vec![s] }).unwrap_or_default() };
    // (the two that Avid writes are those of AAF before it had labels: DataDef_LegacyPicture, DataDef_LegacySound)
    let datadef = |t: &Set| -> u8 { get(&t.ul(0x4803)).map(|s| s.tail(0x0201)).map_or(0, |s| if s == "6f3c8ce16cef11d2" { 1 } else if s == "78e1ebe16cef11d2" { 2 } else if s.starts_with("01030202010") || s.starts_with("0103020201") { 1 } else if s.starts_with("0103020202") { 2 } else if s.starts_with("0103020203") { 3 } else if s.starts_with("01030201") { 4 } else { 0 }) };
    let mut elem_cache: HashMap<u32, (HashMap<u32, Vec<(u64, u32)>>, Units, bool)> = HashMap::new();
    let mut tc: Option<(i64, FrameRate, bool)> = None;
    let timecode = |t: &Set| -> Option<(i64, FrameRate, bool)> {
        let k = *comps(t).iter().find(|s| s.kind == 0x14)?;
        let (er, base) = (t.ratio(0x4b01)?, k.u16(0x1502) as i64);
        let rate = if base > 0 && er.0 * 1000 == er.1 * base * 1000 { FrameRate::new(base as i32, 1) } else { FrameRate::from_f64(er.0 as f64 / er.1 as f64)? };
        // a track edited at twice the time code rate (60p with 30-frame time code)
        let rate = if base > 0 && (rate.nominal() - base).abs() > 1 { if er.1 == 1001 { FrameRate::new(base as i32 * 1000, 1001) } else { FrameRate::new(base as i32, 1) } } else { rate };
        Some((k.i64(0x1501).clamp(-(1 << 40), 1 << 40), rate, k.u8(0x1503) != 0 && rate.den == 1001 && rate.nominal() % 30 == 0))
    };
    let mats = by_kind(0x36);
    let mut entries: Vec<(&Set, &Set, i64, i64, Option<(i64, i64)>)> = vec![]; // (file package, its track, start position, duration, material edit rate)
    for mp in mats.iter().take(1) {
        for t in tracks_of(mp) {
            if tc.is_none() {
                tc = timecode(t);
            }
            let clips: Vec<&Set> = comps(t).into_iter().filter(|s| s.kind == 0x11).collect();
            if let Some(sc) = clips.first() {
                if let Some(sp) = source(sc.get(0x1101)) {
                    if let Some(st) = tracks_of(sp).into_iter().find(|x| x.u32(0x4801) == sc.u32(0x1102)) {
                        entries.push((sp, st, sc.i64(0x1201).max(0), if clips.len() == 1 { sc.i64(0x0202) } else { -1 }, t.ratio(0x4b01)));
                    }
                }
            }
        }
        let n = mp.text(0x4402);
        meta::put(&mut c.meta, "title", n);
    }
    if entries.is_empty() {
        // no usable material package: take the tracks of the file packages
        for sp in by_kind(0x37).into_iter().filter(|s| s.has(0x4701)) {
            for t in tracks_of(sp) {
                entries.push((sp, t, 0, -1, None));
            }
        }
    }
    // the package that a file's package is taken from (its source clip names it: ST 377-1, the source package; Avid writes one of the tape, with the time code):
    // its time code, from where in it the file begins (StartPosition of the clip, in edit units of the track that holds it) and where the material begins in
    // the file. (The four files of Avid and issue 2160 that FFmpeg reads 01:00:00:00, 02:09:36:04 and 00:02:55;10 of have it so)
    let taken_from = |st: &Set, start_pos: i64, mat_rate: Option<(i64, i64)>| -> Option<(i64, FrameRate, bool)> {
        let sc = *comps(st).iter().find(|s| s.kind == 0x11)?;
        let tape = source(sc.get(0x1101))?;
        let (n, rate, drop) = tracks_of(tape).into_iter().find_map(|t| timecode(t))?;
        let frames = |at: i64, (en, ed): (i64, i64)| if en <= 0 || ed <= 0 { 0 } else { (at.clamp(0, 1 << 40) as f64 * rate.num as f64 * ed as f64 / (rate.den as f64 * en as f64)).round() as i64 };
        let own = st.ratio(0x4b01)?;
        Some((n + frames(sc.i64(0x1201), own) + frames(start_pos, mat_rate.unwrap_or(own)), rate, drop))
    };
    let mut next_id = 1;
    for (sp, st, start_pos, clip_dur, mat_rate) in entries {
        if tc.is_none() {
            tc = timecode(st).or_else(|| taken_from(st, start_pos, mat_rate));
        }
        let dd = datadef(st);
        if !(1..=3).contains(&dd) || c.tracks.len() >= 128 {
            continue;
        }
        let number = st.u32(0x4804);
        let (body, index) = sids.iter().find(|s| s.0 == sp.get(0x4401)).map_or((parts.iter().find(|p| p.body_sid != 0).map_or(1, |p| p.body_sid), 0), |s| (s.1, s.2));
        // descriptor
        let d = get(&sp.ul(0x4701));
        let sub: Vec<&Set> = d.map(|d| if d.kind == 0x44 { d.refs(0x3f01).iter().filter_map(get).collect() } else { vec![d] }).unwrap_or_default();
        let is_video = |k: u8| matches!(k, 0x27 | 0x28 | 0x29 | 0x51);
        let is_audio = |k: u8| matches!(k, 0x42 | 0x47 | 0x48);
        let want = |s: &&&Set| match dd { 1 => is_video(s.kind), 2 => is_audio(s.kind), _ => true };
        let Some(desc) = sub.iter().find(|s| s.has(0x3006) && s.u32(0x3006) == st.u32(0x4801) && want(s)).or_else(|| sub.iter().find(|s| want(s) && !s.has(0x3006))).or_else(|| sub.iter().find(want)).copied() else { continue };
        let (rn, rd) = st.ratio(0x4b01).or(mat_rate).or(desc.ratio(0x3001)).unwrap_or((25, 1));
        let container = desc.ul(0x3004);
        // essence
        let body_parts: Vec<&Partition> = parts.iter().filter(|p| p.body_sid == body && p.essence.is_some()).collect();
        let label_clip = container[8..13] == [0x0d, 1, 3, 1, 2] && match container[13] { 6 => matches!(container[14], 2 | 4), 4 | 1 | 2 | 5 => container[15] == 2, 0x10 | 0x11 | 0x1c | 0x0a => container[14] == 2 || container[15] == 2, _ => false };
        let (table, uts, wrapped) = elem_cache.entry(body).or_insert_with(|| {
            let segs: Vec<Segment> = m.segments.iter().filter(|s| (index == 0 || s.sid == index || s.sid == 0) && (s.body_sid == body || s.body_sid == 0)).cloned().collect();
            let k0 = body_parts.first().and_then(|p| p.essence);
            // one KLV that covers several edit units is clip wrapping, whatever the label says
            // (where the index begins: the pictures of later segments say nothing about the first one)
            let from = body_parts.first().map_or(0, |p| p.body_offset);
            let several = k0.filter(|k| k.is_essence()).is_some_and(|k| segs.iter().any(|s| s.unit_bytes > 0 && k.len >= s.unit_bytes as u64 * 2 || s.n > 1 && (from.saturating_add(1)..from.saturating_add(k.len)).contains(&be64(&s.entries, s.entry_len + 3)) && be64(&s.entries, 3) == from));
            let clip = several || label_clip && k0.is_some_and(|k| k.is_essence());
            let stream = Stream { parts: { let mut v: Vec<(u64, u64, u64)> = body_parts.iter().filter_map(|p| p.essence.map(|k| if clip { (p.body_offset, k.val, k.len.min(r.len.saturating_sub(k.val))) } else { (p.body_offset, k.start, p.end.saturating_sub(k.start)) })).collect(); v.sort(); v } };
            let total: u64 = stream.parts.iter().map(|p| p.2).sum();
            let count = st_duration(&comps(st)).max(0) as usize;
            let mut t = HashMap::new();
            if clip && dd == 2 {
                // sample-addressed sound: the whole clip
                // ... in as many pieces as there are partitions with it
                let mut v: Vec<(u64, u64, u64)> = body_parts.iter().filter_map(|p| p.essence.filter(|k| k0.is_some_and(|f| f.key == k.key)).map(|k| (p.body_offset, k.val, k.len))).collect();
                v.sort();
                // sizes over 4 GB are told in steps
                let steps = v.iter().flat_map(|(_, at, n)| (0..n.div_ceil(CLIP_STEP)).map(move |k| (at + k * CLIP_STEP, (n - k * CLIP_STEP).min(CLIP_STEP) as u32)));
                t.insert(0xffff_ffff, steps.take(MAX_UNITS).collect());
                return (t, units(&[], 0, 0, clip), clip);
            }
            let u = units(&segs, if count > 0 { count } else { usize::MAX }, total, clip);
            if clip {
                if let Some(k) = k0 {
                    let n = u.off.len();
                    let v: Vec<(u64, u32)> = (0..n).filter_map(|i| { let a = u.off[i]; let e = if i + 1 < n { u.off[i + 1] } else if u.cbe { a.saturating_add(u.off.get(1).map_or(total, |x| x.saturating_sub(u.off[0]))) } else { total }; let f = stream.file(a)?; let len = e.checked_sub(a)?; (len <= u32::MAX as u64 && f.checked_add(len)? <= r.len).then_some((f, len as u32)) }).collect();
                    t.insert(k.track(), v);
                }
            } else if !u.off.is_empty() {
                t = frame_wrapped(&r, &u, &stream, body_parts.last().map_or(r.len, |p| p.end));
            }
            if t.values().all(|v: &Vec<(u64, u32)>| v.iter().all(|x| x.1 == 0)) && !clip {
                t = scan(&r, &body_parts, chain.as_deref());
            }
            (t, u, clip)
        });
        let mut t = Track { id: next_id, kind: match dd { 1 => Kind::Video, 2 => Kind::Audio, _ => Kind::Metadata }, fourcc: *b"mxf ", codec: String::new(), timescale: rn, samples: Arc::new(vec![]), atoms: vec![], framing: Framing::Raw, video: None, audio: None, language: String::new(), start: Time::ZERO, duration: Time::ZERO, timecode: None, meta_head: vec![], open_gop: None, desc_runs: vec![], joins: vec![], nominal_rate: None, ts: None };
        next_id += 1;
        let origin = st.i64(0x4b02).clamp(-1000, 1 << 32).saturating_add(start_pos.min(1 << 32));
        if dd == 3 {
            let v = table.get(&number);
            t.codec = "anc".into();
            if let Some((o, n)) = v.and_then(|v| v.first()) {
                t.meta_head = r.read_some(*o, (*n).min(1 << 16) as usize);
            }
            anc(&t.meta_head, &mut c.meta);
            // a packet of ancillary data for every frame
            let one = |(i, (o, n)): (usize, &(u64, u32))| (*n > 0 && o.checked_add(*n as u64).is_some_and(|e| e <= r.len)).then(|| Sample { offset: *o, size: *n, dts: (i as i64 - origin) * rd, pts: (i as i64 - origin) * rd, dur: rd.clamp(1, u32::MAX as i64) as u32, sync: true });
            t.samples = Arc::new(v.map_or(vec![], |v| v.iter().enumerate().filter_map(one).collect()));
            c.tracks.push(t);
            continue;
        }
        if dd == 1 {
            let mut list = table.get(&number).cloned().unwrap_or_default();
            if list.is_empty() {
                // track number does not match the element key: take the only picture element
                let pic = |k: &u32| matches!(k >> 24, 0x05 | 0x15 | 0x17);
                list = table.iter().find(|(k, _)| pic(k)).map(|x| x.1.clone()).unwrap_or_default();
            }
            video_track(&r, &mut t, desc, &container, &list, uts, rd, origin, clip_dur);
            color_ids(desc, &m, &mut c.meta, &mut t);
        } else {
            // (ST 379-1: what an element is says the first byte of its number; some give sound the number of the picture)
            let picture = |k: u32| matches!(k >> 24, 0x05 | 0x15);
            let number = if picture(number) { table.keys().copied().filter(|k| matches!(k >> 24, 0x06 | 0x16)).min().unwrap_or(number) } else { number };
            let list = if *wrapped { table.get(&0xffff_ffff).cloned().unwrap_or_default() } else { table.get(&number).cloned().unwrap_or_default() };
            audio_track(&r, &mut t, desc, &container, &list, *wrapped, (rn, rd), origin, clip_dur);
        }
        if !t.samples.is_empty() || t.kind == Kind::Video {
            c.tracks.push(t);
        }
    }
    ensure!(!c.tracks.is_empty(), "no essence tracks found in MXF file");
    c.duration = c.tracks.iter().filter(|t| matches!(t.kind, Kind::Video | Kind::Audio)).map(|t| t.duration).max().unwrap_or_default();
    if let Some((n, rate, drop)) = tc {
        c.tracks.push(vendor::synthetic_tc(*b"mxf ", n, rate, drop, c.duration));
    }
    Ok(c)
}
fn st_duration(comps: &[&Set]) -> i64 { comps.iter().filter(|s| s.kind == 0x11).map(|s| s.i64(0x0202)).filter(|d| *d > 0).fold(0i64, |a, d| a.saturating_add(d)) }
fn video_track(r: &Reader, t: &mut Track, d: &Set, container: &Ul, list: &[(u64, u32)], u: &Units, rd: i64, origin: i64, clip_dur: i64) {
    let mut v = VideoDesc { par: (1, 1), bit_depth: 8, chroma: 420, ..Default::default() };
    let layout = d.u8(0x320c);
    let fields = layout == 1 || layout == 3;
    v.coded_w = d.u32(0x3203).min(65536);
    v.coded_h = d.u32(0x3202).min(32768) * if fields || layout == 2 { 2 } else { 1 };
    let (dw, dh) = (d.u32(0x3209).min(65536), d.u32(0x3208).min(32768) * if fields { 2 } else { 1 });
    if dw > 0 && dh > 0 && (dw < v.coded_w || dh < v.coded_h) && dw <= v.coded_w && dh <= v.coded_h {
        let (dx, dy) = (d.u32(0x320a) as i32, d.u32(0x320b) as i32 * if fields { 2 } else { 1 });
        if dx >= 0 && dy >= 0 && dx as u32 + dw <= v.coded_w && dy as u32 + dh <= v.coded_h {
            v.clap = Some([dx as f64, dy as f64, dw as f64, dh as f64]);
        }
    }
    v.interlaced = fields || layout == 2;
    v.top_field_first = v.interlaced && d.u8(0x3212) != 2;
    match d.kind {
        0x29 => (v.bit_depth, v.chroma) = (8, 0),
        _ => {
            if d.has(0x3301) {
                v.bit_depth = d.u32(0x3301).clamp(8, 16) as u8;
            }
            v.chroma = match (d.u32(0x3302), d.u32(0x3308)) { (1, _) => 444, (2, 2) => 420, (2, _) => 422, (4, _) => 411, _ => 420 };
            let (b, w) = (d.u32(0x3304), d.u32(0x3305));
            v.tags.full_range = d.has(0x3304) && b == 0 && w + 1 >= 1 << v.bit_depth;
        }
    }
    // of RGB the least code that is black
    let rgb = (d.kind == 0x29 && d.has(0x3407)).then(|| d.u32(0x3407) == 0);
    v.range_said = rgb.is_some() || d.kind != 0x29 && d.has(0x3304);
    h273(&mut v, d);
    t.codec = video_codec(&d.ul(0x3201), container);
    let valid: Vec<(usize, (u64, u32))> = list.iter().copied().enumerate().filter(|x| x.1.1 > 0).collect();
    let mut keys: Vec<Option<bool>> = { let pred = u.flags.iter().any(|f| f & 0x30 != 0); let ra = u.flags.iter().any(|f| f & 0x80 != 0); (0..list.len()).map(|i| u.flags.get(i).and_then(|f| if pred { Some(f & 0x30 == 0) } else if ra { Some(f & 0x80 != 0) } else { None })).collect() };
    let first = valid.iter().find(|x| keys[x.0].unwrap_or(true)).or(valid.first()).map(|x| x.1);
    let head = first.map(|(o, n)| r.read_some(o, n.min(1 << 18) as usize)).unwrap_or_default();
    let s = sniff(&head);
    if !s.is_empty() && (t.codec.is_empty() || !t.codec.starts_with(&s[..s.len().min(4)])) {
        t.codec = s.into();
    }
    let mut alpha = None;
    if t.codec == "dnxuc" {
        // the packing of the first component of the first picture that is not alpha, and whether one is (RDD 50 Tables 1 and 2)
        let kinds = first.map(|(o, n)| dnxuc_kinds(r, o, n as u64)).unwrap_or_default();
        let is_alpha = |k: &[u8; 4]| matches!(k, b" a08" | b" a16" | b"rl08" | b"rl16");
        if let Some(k) = kinds.iter().find(|k| !is_alpha(k)) {
            let (bits, chroma) = match k {
                b"y208" => (8, 422),
                b"y408" | b"rg08" => (8, 444),
                b"y210" | b"y2p6" => (10, 422),
                b"y410" | b"rg10" | b"y4p6" | b"rgp6" => (10, 444),
                b"y212" | b"y2p4" => (12, 422),
                b"y412" | b"rg12" | b"y4p4" | b"rgp4" => (12, 444),
                b"y216" | b"y2S1" | b" y2h" => (16, 422),
                b"y416" | b"rg16" | b"y4S1" | b"rgS1" | b" y4h" | b" rgh" => (16, 444),
                b" y2f" => (32, 422),
                b" y4f" | b" rgf" => (32, 444),
                _ => (v.bit_depth, v.chroma),
            };
            (v.bit_depth, v.chroma) = (bits, chroma);
            alpha = Some(kinds.iter().any(is_alpha));
            // (the packing of the picture, then that of its alpha)
            let mut said = k.to_vec();
            said.extend(kinds.iter().find(|k| is_alpha(k)).into_iter().flatten());
            t.atoms.push(("plain".into(), said));
        }
    }
    if t.codec == "prores_422" && head.get(4..8) == Some(b"icpf") && head.get(20).is_some_and(|b| b >> 6 == 3) {
        t.codec = "prores_4444".into();
    }
    t.fourcc = *match t.codec.as_str() { "h264" => b"avc1", "hevc" => b"hvc1", "mpeg2" => b"mp2v", "prores_422_proxy" => b"apco", "prores_422_lt" => b"apcs", "prores_422" => b"apcn", "prores_422_hq" => b"apch", "prores_4444" => b"ap4h", "prores_4444_xq" => b"ap4x", "dnxhd" => b"AVdn", "dv" => b"dvc ", "jpeg2000" => b"mjp2", _ => b"mxf " };
    t.framing = codec::framing_for(&t.codec, &[]);
    let (cw, ch) = (v.coded_w, v.coded_h);
    let (bits, chroma, tags) = (v.bit_depth, v.chroma, v.tags.clone());
    codec::describe_video(&mut v, &t.fourcc, &t.codec, &[], 24);
    (v.bit_depth, v.chroma, v.tags) = (bits, chroma, tags);
    if let Some(a) = alpha {
        v.alpha = a;
    }
    if t.codec == "mpeg2" {
        // stored height is the macroblock-aligned one; the decoder outputs the sequence header size
        (v.coded_w, v.coded_h) = (0, 0);
    }
    // AVC-Intra (SMPTE RP 2027) by its label, with what the descriptor says of its levels (BlackRefLevel, WhiteRefLevel of the CDCI descriptor, ST 377-1
    // Annex G): [1] those of full range, [0] others, nothing where it says none
    if matches!(d.ul(0x3201)[8..15], [4, 1, 2, 2, 1, 0x32, 0x21 | 0x31 | 0x32]) {
        let (b, w) = (d.u32(0x3304), d.u32(0x3305));
        let levels = (d.kind != 0x29 && d.has(0x3304)).then(|| (b == 0 && w + 1 >= 1 << bits) as u8);
        t.atoms.push(("rp2027".into(), levels.into_iter().collect()));
    }
    // AVC-Intra of class 50 (its label: 04.01.02.02.01.32.21) has three quarters of the width, whatever the descriptor says; its pictures may not say it
    if d.ul(0x3201)[8..15] == [4, 1, 2, 2, 1, 0x32, 0x21] {
        v.coded_w = match v.coded_w { 1920 => 1440, 1280 => 960, w => w };
    }
    codec::peek_video(&mut v, &mut t.codec, &mut t.atoms, &mut t.framing, &head, first.map_or(0, |f| f.1));
    // what kind of DV it is the pictures say; which field comes first they do where nothing else does
    if let Some(x) = codec::dv_header(&head).filter(|_| t.codec == "dv") {
        t.fourcc = x.fourcc;
        (v.coded_w, v.coded_h) = (x.w, x.h);
        v.interlaced = x.fields.is_some();
        // (FieldDominance counts fields and not lines: the first field of DV of 525 and 625 lines has the lower ones; ST 377-1, G.2.12 and G.2.19)
        v.top_field_first = v.interlaced && (x.fields == Some(true)) == (d.u8(0x3212) != 2);
    }
    if let Some(full) = rgb.filter(|_| t.codec == "dnxhd") {
        v.tags.full_range = full
    }
    if v.coded_w == 0 || v.coded_h == 0 {
        (v.coded_w, v.coded_h) = (cw, ch);
    }
    if v.clap.is_some_and(|c| c[0] + c[2] > v.coded_w as f64 || c[1] + c[3] > v.coded_h as f64 || (c[2], c[3]) == (v.coded_w as f64, v.coded_h as f64)) {
        v.clap = None;
    }
    // AspectRatio is of what is shown (G.2.4), without the lines above it that IMX has; cameras write wrong shapes into their AVC. One that comes to square samples
    // may be the size alone, and gives way to what the pictures say
    if let Some((a, b)) = d.ratio(0x320e).filter(|_| v.coded_w > 0 && v.coded_h > 0) {
        let (w, h) = v.clap.map_or((v.coded_w as u64, v.coded_h as u64), |c| (c[2] as u64, c[3] as u64));
        let (n, q) = (a as u64 * h, b as u64 * w);
        let g = codec::gcd(n, q).max(1);
        if n > 0 && q > 0 && !(0.98..1.02).contains(&(n as f64 / q as f64)) && n / g < 1 << 16 && q / g < 1 << 16 {
            v.par = ((n / g) as u32, (q / g) as u32);
        }
    }
    // presentation order from temporal offsets: display position p is stored at p + offset[p]
    let n = list.len();
    let mut pts: Vec<i64> = vec![-1; n];
    if u.temporal.len() >= n && u.temporal.iter().any(|x| *x != 0) {
        for (p, o) in u.temporal.iter().enumerate() {
            let c = p as i64 + *o as i64;
            if (0..n as i64).contains(&c) && pts[c as usize] < 0 {
                pts[c as usize] = p as i64;
            }
        }
        // a group that is cut (FFmpeg's ticket 5152: it ends I2 B0 B1 P5 B3, B4 is not there): the place of the picture that is not there points behind the
        // end, and P5 is shown at no place. Pictures that no place names take the places that are left over, in their order, where they are near: they are
        // decoded, and what refers to them is whole (FFmpeg shows P5 behind B3 so)
        let mut named = vec![false; n];
        pts.iter().filter(|p| (0..n as i64).contains(*p)).for_each(|p| named[*p as usize] = true);
        let left: Vec<i64> = (0..n).filter(|p| !named[*p]).map(|p| p as i64).collect();
        let unnamed: Vec<usize> = (0..n).filter(|i| pts[*i] < 0 && list[*i].1 > 0).collect();
        if !left.is_empty() && left.len() == unnamed.len() && left.iter().zip(&unnamed).all(|(p, i)| (p - *i as i64).abs() < 16) {
            left.iter().zip(unnamed).for_each(|(p, i)| pts[i] = *p);
        }
    } else if let Some((o, alone)) = (t.codec == "mpeg2" && valid.last().is_some_and(|v| v.0 + 1 == valid.len()) && !keys.contains(&Some(true))).then(|| crate::order::mpeg2(valid.len(), |i, k| r.read_some(list[i].0, k.min(list[i].1 as usize)))).flatten() {
        // without an index (and some have empty elements behind the last picture)
        pts[..o.len()].copy_from_slice(&o);
        keys = (0..n).map(|i| Some(alone.get(i) == Some(&true))).collect();
    } else {
        pts.iter_mut().enumerate().for_each(|(i, p)| *p = i as i64);
        // the index says nothing about an order of its own: the pictures may
        let all_stand_alone = keys.iter().all(|k| *k == Some(true));
        if valid.len() == n
            && !all_stand_alone
            && t.framing == Framing::AnnexB
            && let Some(o) = crate::order::shown(&t.codec, &t.atoms, n, |i, k| r.read_some(list[i].0, k.min(list[i].1 as usize)))
        {
            pts = o;
        }
    }
    let delay = pts.iter().enumerate().filter(|x| *x.1 >= 0).map(|(i, p)| i as i64 - p).max().unwrap_or(0).max(0);
    let intra = matches!(t.codec.as_str(), "dnxhd" | "dv" | "jpeg2000" | "raw_video") || t.codec.starts_with("prores");
    let has_keys = keys.iter().all(Option::is_some) && keys.contains(&Some(true));
    let mut hidden = 0;
    let samples: Vec<Sample> = valid
        .iter()
        .map(|&(i, (offset, size))| {
            let p = match pts[i] {
                -1 => {
                    hidden += 1;
                    i64::MIN
                }
                p => (p - origin) * rd,
            };
            Sample { offset, size, dts: (i as i64 - delay - origin) * rd, pts: if p == i64::MIN { -hidden * rd - origin.max(0) * rd } else { p }, dur: rd.clamp(1, u32::MAX as i64) as u32, sync: intra || !has_keys && i == 0 || has_keys && keys[i] == Some(true) }
        })
        .collect();
    if !samples.is_empty() && !samples.iter().any(|s| s.sync) || (!has_keys && !intra && u.temporal.is_empty() && u.cbe) {
        // CBE without flags: constant-size frames are intra coded
        t.samples = Arc::new(samples.into_iter().map(|s| Sample { sync: true, ..s }).collect());
    } else {
        t.samples = Arc::new(samples);
    }
    let s = &t.samples;
    let last = s.iter().map(|s| s.pts + s.dur as i64).max().unwrap_or(0).max(0);
    t.duration = Time::from_scale(if clip_dur > 0 { last.min(clip_dur.saturating_mul(rd)) } else { last }, t.timescale);
    let open = codec::open_gop(&t.codec, &t.atoms, t.framing, s, |s| r.read_some(s.offset, s.size.min(1 << 14) as usize));
    t.open_gop = open;
    t.video = Some(v);
}
fn color_ids(d: &Set, m: &Meta, meta: &mut BTreeMap<String, String>, t: &mut Track) {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    // private gamma / primaries labels are resolved by `detect`
    if d.get(0x3210).len() == 16 {
        meta::put(meta, "x.mxf.gamma", hex(d.get(0x3210)));
    }
    if d.get(0x3219).len() == 16 {
        meta::put(meta, "x.mxf.primaries", hex(d.get(0x3219)));
    }
    // mastering display (ST 2067-21): dynamic tags
    let Some(v) = t.video.as_mut() else { return };
    for (tag, ul) in &m.primer {
        if ul[8..13] == [4, 0x20, 4, 1, 1] && d.has(*tag) {
            match ul[13] {
                3 => v.tags.master_max = d.u32(*tag) as f32 / 10000.,
                4 => v.tags.master_min = d.u32(*tag) as f32 / 10000.,
                _ => {}
            }
        }
    }
}
fn audio_track(r: &Reader, t: &mut Track, d: &Set, container: &Ul, list: &[(u64, u32)], clip: bool, (rn, rd): (i64, i64), origin: i64, clip_dur: i64) {
    let rate = d.ratio(0x3d03).map_or(48000., |r| r.0 as f64 / r.1 as f64).clamp(1., 1e7);
    let mut a = AudioDesc { sample_rate: rate, channels: d.u32(0x3d07).clamp(1, 256), bits: d.u32(0x3d01).clamp(8, 32), signed: true, frames_per_packet: 1, ..Default::default() };
    let align = d.u16(0x3d0a) as u32;
    a.bits = a.bits.div_ceil(8) * 8;
    a.bytes_per_frame = if align > 0 && align.is_multiple_of(a.channels) && align / a.channels >= a.bits / 8 { align } else { a.channels * a.bits / 8 };
    if a.bytes_per_frame > a.channels * a.bits / 8 {
        a.bits = a.bytes_per_frame / a.channels * 8;
    }
    let d10 = container[8..14] == [0x0d, 1, 3, 1, 2, 1];
    t.codec = match d.tail(0x3d06).as_str() {
        // (SMPTE register of labels: A-law, MPEG-2 AAC, A/52)
        "0402020203010100" => "alaw".into(),
        "0402020203030100" => "aac".into(),
        "0402020203020100" => "ac3".into(),
        _ if d10 => "aes3_d10".into(),
        _ if container[8..14] == [0x0d, 1, 3, 1, 2, 4] => "mp2".into(),
        _ => "pcm".into(),
    };
    t.fourcc = *b"sowt";
    t.timescale = rate.round().max(1.) as i64;
    a.layout_tag = match a.channels { 1 => 100 << 16 | 1, 2 => 101 << 16 | 2, _ => 0 };
    if d10 {
        // ST 331: a header of 4 bytes, then words of 32 bits, eight a frame, of which those beyond the channels are empty
        (a.channels, a.bytes_per_frame) = (a.channels.min(8), 32);
    }
    let bpf = a.bytes_per_frame.max(1) as u64;
    let mut out: Vec<Sample> = vec![];
    if clip {
        let block = 65536 * bpf;
        let mut p = 0i64;
        // pieces that follow each other are one
        let mut runs: Vec<(u64, u64)> = vec![];
        for (at, n) in list {
            match runs.last_mut() {
                Some(r) if r.0 + r.1 == *at => r.1 += *n as u64,
                _ => runs.push((*at, *n as u64)),
            }
        }
        for (at, n) in runs {
            let len = n.min(r.len.saturating_sub(at)) / bpf * bpf;
            let mut o = 0u64;
            while o < len && out.len() < MAX_UNITS {
                let n = block.min(len - o);
                let f = n / bpf;
                out.push(Sample { offset: at + o, size: n as u32, dts: p, pts: p, dur: f as u32, sync: true });
                o += n;
                p += f as i64;
            }
        }
    } else {
        // the nominal position of an edit unit keeps long files in sync even with gaps
        let pos = |i: i64| mul_div(i, t.timescale * rd, rn);
        let mut p = pos(-origin);
        for (i, (offset, size)) in list.iter().enumerate() {
            let (offset, size) = if d10 { (offset + 4, size.saturating_sub(4)) } else { (*offset, *size) };
            let f = (size as u64 / bpf) as u32;
            let want = pos(i as i64 - origin);
            if (p - want).abs() > t.timescale / 50 || size == 0 {
                p = want;
            }
            if f > 0 {
                out.push(Sample { offset, size: f * bpf as u32, dts: p, pts: p, dur: f, sync: true });
                p += f as i64;
            }
        }
    }
    let last = out.iter().map(|s| s.pts + s.dur as i64).max().unwrap_or(0).max(0);
    let want = if clip_dur > 0 { mul_div(clip_dur, t.timescale * rd, rn) } else { i64::MAX };
    t.duration = Time::from_scale(last.min(want), t.timescale);
    t.samples = Arc::new(out);
    t.audio = Some(a);
}
/// ST 436 ancillary data: Sony and Canon acquisition metadata (RDD 18) in VANC packets DID 43h SDID 05h.
fn anc(d: &[u8], m: &mut BTreeMap<String, String>) {
    let mut c = Cur::new(d);
    let n = c.u16().min(256);
    let mut joined = vec![];
    for _ in 0..n {
        c.skip(2 + 1 + 1 + 2);
        let (cnt, sz) = (c.u32() as usize, c.u32() as usize);
        let v = c.take(cnt.saturating_mul(sz).min(1 << 16));
        if !c.ok {
            break;
        }
        // DID, SDID, data count, then packet number and RDD 18 payload
        if v.len() > 4 && v[0] == 0x43 && v[1] == 0x05 {
            joined.extend_from_slice(&v[4..(3 + v[2] as usize).min(v.len())]);
        }
    }
    if !joined.is_empty() {
        vendor::rdd18(&joined, m);
    }
}
