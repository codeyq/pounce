//! Parts of an MXF file without decoding: the edit units of the part are copied as they are (content packages whole, KLV for KLV, or the
//! bytes of a clip), so pictures and sound stay bit for bit what was recorded; the header metadata is the source's, with its durations,
//! start time codes and start positions made true of the part; the index is written anew. Only for recordings whose every edit unit can be
//! decoded by itself: long groups of pictures are copied whole.
//!
//! Written from SMPTE ST 377-1:2019 (KLV fill 6.3.3, partitions 7, header metadata 9 and Annex A to F, index tables 11, the random index
//! pack 12), ST 379-2:2010 (content packages and the keys of their elements), ST 378 (OP1a), ST 390 (OP-Atom), ST 382 (sound) and the
//! register of labels.
use crate::labels::{self, Ul, kind};
use crate::{Rate, Tags, ber4, rational};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// What of an MXF file can be cut without decoding.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Cuttable {
    /// The edit rate: of the pictures, or of the samples of a file of sound alone.
    pub rate: Rate,
    /// Edit units in the essence.
    pub units: u64,
}

/// Ok(Ok(..)): it can be cut; Ok(Err(why)): it is copied whole, `why` in plain words for a person; Err: it cannot be read.
pub fn cuttable(path: &Path) -> io::Result<Result<Cuttable, String>> {
    let p = match Plan::of(Src::open(path)?)? {
        Ok(p) => p,
        Err(why) => return Ok(Err(why)),
    };
    Ok(p.check()?.map(|()| Cuttable { rate: p.rate, units: p.n }))
}

/// Writes edit units [units.start, units.end) of `src` into a new file `dst` (which must not exist). `step(f)` is told how far it is (0..1)
/// and stops it by returning Err. Nothing is left at `dst` when it fails.
pub fn cut(src: &Path, dst: &Path, units: Range<u64>, step: &mut dyn FnMut(f64) -> io::Result<()>) -> io::Result<()> {
    let p = match Plan::of(Src::open(src)?)? {
        Ok(p) => p,
        Err(why) => return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} cannot be cut: {why}", src.display()))),
    };
    if units.start >= units.end || units.end > p.n {
        let what = format!("the part {}..{} is not inside the {} edit units of {}", units.start, units.end, p.n, src.display());
        return Err(io::Error::new(io::ErrorKind::InvalidInput, what));
    }
    if fs::symlink_metadata(dst).is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is there already", dst.display())));
    }
    // a name of its own beside it until it is whole
    let name = dst.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no name of a file"))?;
    let tmp = dst.with_file_name(format!(".{}.{}.cutting", name.to_string_lossy(), std::process::id()));
    let file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let done = p.write(file, (units.start, units.end), step).and_then(|()| settle(&tmp, dst));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}
/// The finished file takes its name, unless another one has taken it meanwhile (a hard link does not replace; where a volume has none,
/// a rename after a look).
fn settle(tmp: &Path, dst: &Path) -> io::Result<()> {
    match fs::hard_link(tmp, dst) {
        Ok(()) => {
            let _ = fs::remove_file(tmp);
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        Err(_) if fs::symlink_metadata(dst).is_ok() => {
            Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is there already", dst.display())))
        }
        Err(_) => fs::rename(tmp, dst),
    }
}

// ------------------------------------------------------------------ bytes, keys
const NO_MXF: &str = "it is no MXF file";
const LONG: &str = "the pictures depend on each other (long groups)";
const MISMATCH: &str = "its index does not match its essence";
/// Values that are read whole (header metadata, index segments) are smaller than this.
const MAX_READ: u64 = 512 << 20;

fn be16(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).and_then(|x| x.try_into().ok()).map_or(0, u16::from_be_bytes)
}
fn be32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).and_then(|x| x.try_into().ok()).map_or(0, u32::from_be_bytes)
}
fn be64(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 8).and_then(|x| x.try_into().ok()).map_or(0, u64::from_be_bytes)
}
fn damaged(what: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}
/// A length of BER (ST 336): the length and how many bytes say it.
fn ber(b: &[u8]) -> Option<(u64, usize)> {
    let l = *b.first()?;
    if l < 0x80 {
        return Some((l as u64, 1));
    }
    let n = (l & 0x7f) as usize;
    if n == 0 || n > 8 || b.len() < 1 + n {
        return None;
    }
    Some((b[1..1 + n].iter().fold(0u64, |a, x| a << 8 | *x as u64), 1 + n))
}
/// A length of BER in `size` bytes, as the source had it (more where it does not fit).
fn ber_in(n: u64, size: usize) -> Vec<u8> {
    if size <= 1 && n < 0x80 {
        return vec![n as u8];
    }
    let need = (8 - n.leading_zeros() as usize / 8).max(1);
    let k = need.max(size.saturating_sub(1)).min(8);
    let mut o = vec![0x80 | k as u8];
    o.extend(&n.to_be_bytes()[8 - k..]);
    o
}
#[derive(Copy, Clone, Debug)]
struct Klv {
    key: Ul,
    at: u64,
    val: u64,
    len: u64,
}
impl Klv {
    fn end(&self) -> u64 {
        self.val.saturating_add(self.len)
    }
}
fn klv(b: &[u8], at: u64) -> Option<Klv> {
    let key: Ul = b.get(..16)?.try_into().ok()?;
    let (len, n) = ber(&b[16..])?;
    Some(Klv { key, at, val: at + 16 + n as u64, len })
}
/// ST 377-1:2019 Table 4: a partition pack; byte 14 its kind (02h header, 03h body, 04h footer), byte 15 its status (Tables 6 to 8: 01h
/// open and incomplete … 04h closed and complete), byte 16 11h of a generic stream partition (ST 410).
fn is_partition(k: &Ul) -> bool {
    k[..13] == labels::partition(0, 0)[..13] && (2..=4).contains(&k[13])
}
/// The same key but for its version (byte 8), which writers give as they like.
fn same(k: &Ul, l: &Ul) -> bool {
    k[..7] == l[..7] && k[8..] == l[8..]
}
/// An element of a content package or its system item (ST 379-2:2010 Tables 3 and 4: 0d 01 03 01; an encrypted triplet of ST 429-6 has
/// it too), and the private elements that Pounce's reader knows (crates/demux/src/mxf.rs).
fn is_essence(k: &Ul) -> bool {
    k[..4] == [6, 14, 0x2b, 0x34]
        && (matches!(k[8..12], [0x0d, 1, 3, 1] | [0x0e, 4, 3, 1] | [0x0e, 0x0f, 3, 1]) || k[8..10] == [0x0e, 0x15])
}

/// The file, read where it is asked.
struct Src {
    f: File,
    len: u64,
}
impl Src {
    fn open(p: &Path) -> io::Result<Src> {
        let f = File::open(p)?;
        let len = f.metadata()?.len();
        Ok(Src { f, len })
    }
    fn read(&self, at: u64, n: u64) -> io::Result<Vec<u8>> {
        if at.checked_add(n).is_none_or(|e| e > self.len) || n > MAX_READ {
            return Err(damaged(format!("{n} bytes at {at} are not in the file")));
        }
        let mut b = vec![0; n as usize];
        self.f.read_exact_at(&mut b, at)?;
        Ok(b)
    }
    /// The KLV at `at`, when the file holds it whole.
    fn klv(&self, at: u64) -> io::Result<Option<Klv>> {
        let n = self.len.saturating_sub(at).min(25);
        if n < 17 {
            return Ok(None);
        }
        Ok(klv(&self.read(at, n)?, at).filter(|k| k.end() <= self.len))
    }
}

// ------------------------------------------------------------------ partitions, index segments
#[derive(Clone, Debug, Default)]
struct Part {
    at: u64,
    kind: u8,
    status: u8,
    /// A generic stream partition (ST 410).
    stream: bool,
    prev: u64,
    footer: u64,
    header: u64,
    body_offset: u64,
    body_sid: u32,
    op: Ul,
    /// The batch of essence container labels as it stands.
    containers: Vec<u8>,
    /// After the pack; where the next partition (or the random index pack) begins.
    first: u64,
    end: u64,
    /// What is in it: header metadata (from the primer to its end), index segments, the first KLV of essence.
    meta: Option<(u64, u64)>,
    segments: Vec<Segment>,
    essence: Option<Klv>,
}
/// ST 377-1 Table 5 (versions, KAG, this, previous and footer partition, header and index byte counts, IndexSID at 48, BodyOffset at 52,
/// BodySID at 60, the pattern at 64, the essence containers at 80), of the partition pack at `at` (`base`: where the header partition is, after a run-in).
fn part(s: &Src, base: u64, at: u64) -> io::Result<Option<Part>> {
    let Some(k) = s.klv(at)?.filter(|k| is_partition(&k.key) && k.len >= 88 && k.len < 1 << 20) else { return Ok(None) };
    let v = s.read(k.val, k.len)?;
    let n = (be32(&v, 80) as u64).saturating_mul(be32(&v, 84) as u64).saturating_add(8).min(v.len() as u64 - 80) as usize;
    Ok(Some(Part {
        at,
        kind: k.key[13],
        status: k.key[14],
        stream: k.key[15] == labels::GENERIC_STREAM,
        prev: base.saturating_add(be64(&v, 16)),
        footer: be64(&v, 24),
        header: be64(&v, 32),
        body_offset: be64(&v, 52),
        body_sid: be32(&v, 60),
        op: v[64..80].try_into().unwrap_or_default(),
        containers: v[80..80 + n].to_vec(),
        first: k.end(),
        end: s.len,
        ..Default::default()
    }))
}
/// Every partition: from the random index pack (ST 377-1 12), else back from the footer, else by walking the file.
fn partitions(s: &Src, base: u64) -> io::Result<Vec<Part>> {
    let Some(head) = part(s, base, base)? else { return Ok(vec![]) };
    let mut at = vec![base];
    let mut end = s.len;
    if s.len >= base + 24 {
        let n = be32(&s.read(s.len - 4, 4)?, 0) as u64;
        if n >= 24
            && n <= s.len - base
            && let Some(k) = s.klv(s.len - n)?.filter(|k| same(&k.key, &labels::RIP) && k.len < MAX_READ)
        {
            let b = s.read(k.val, k.len)?;
            at.extend(b.as_chunks::<12>().0.iter().map(|e| base.saturating_add(be64(e, 4))).take(1_000_000));
            end = s.len - n;
        }
    }
    if at.len() == 1 && head.footer > 0 {
        let mut next = base.saturating_add(head.footer);
        while let Some(p) = part(s, base, next)?.filter(|_| at.len() < 1_000_000) {
            at.push(p.at);
            if p.prev >= next || p.prev <= base {
                break;
            }
            next = p.prev;
        }
    }
    if at.len() == 1 {
        // a file without footer: every KLV is looked at
        let mut k = head.first;
        while let Some(x) = s.klv(k)?.filter(|_| at.len() < 1_000_000) {
            if is_partition(&x.key) {
                at.push(x.at);
            }
            k = x.end().max(k + 17);
        }
    }
    at.sort_unstable();
    at.dedup();
    let mut o = vec![];
    for a in at.into_iter().filter(|a| *a < end) {
        o.extend(part(s, base, a)?);
    }
    for i in 0..o.len() {
        o[i].end = o.get(i + 1).map_or(end, |n| n.at);
    }
    Ok(o)
}
/// What lies in a partition after its pack, in the order of ST 377-1 7.1: header metadata, index segments, essence.
fn look_inside(s: &Src, p: &mut Part) -> io::Result<()> {
    let mut at = p.first;
    let mut meta: Option<u64> = None;
    let mut meta_end: Option<u64> = None;
    for _ in 0..1_000_000 {
        let Some(k) = s.klv(at)?.filter(|k| k.end() <= p.end) else { break };
        let ends_meta = |m: &mut Option<u64>| {
            if meta.is_some() && m.is_none() {
                *m = Some(k.at);
            }
        };
        if same(&k.key, &labels::FILL) {
        } else if same(&k.key, &labels::PRIMER) && meta.is_none() {
            meta = Some(k.at);
            // the metadata and the fill after it are as long as the pack says (HeaderByteCount), where that ends at a KLV
            let end = k.at.saturating_add(p.header);
            if p.header > 0 && (end == p.end || end < p.end && s.klv(end)?.is_some_and(|x| x.key[..4] == [6, 14, 0x2b, 0x34])) {
                meta_end = Some(end);
                at = end;
                continue;
            }
        } else if same(&k.key, &labels::INDEX_SEGMENT) {
            ends_meta(&mut meta_end);
            p.segments.push(segment(&s.read(k.val, k.len)?));
        } else if is_essence(&k.key) {
            ends_meta(&mut meta_end);
            p.essence = Some(k);
            break;
        } else if is_partition(&k.key) {
            ends_meta(&mut meta_end);
            break;
        }
        at = k.end();
    }
    if let Some(m) = meta {
        p.meta = Some((m, meta_end.unwrap_or(at.min(p.end))));
    }
    Ok(())
}
/// An index table segment (ST 377-1 11.2.2, Table 25).
#[derive(Clone, Debug, Default)]
struct Segment {
    rate: Option<Rate>,
    start: u64,
    dur: u64,
    unit_bytes: u32,
    index_sid: u32,
    body_sid: u32,
    slices: u8,
    pos: u8,
    deltas: Option<Vec<u8>>,
    /// Bytes of an entry, and the entries.
    len: usize,
    entries: Vec<u8>,
}
fn rate_of(v: &[u8]) -> Option<Rate> {
    let r = Rate { num: be32(v, 0), den: be32(v, 4) };
    (v.len() >= 8 && r.num > 0 && r.den > 0).then_some(r)
}
fn segment(b: &[u8]) -> Segment {
    let mut s = Segment::default();
    let mut p = 0;
    while p + 4 <= b.len() {
        let (t, mut n) = (be16(b, p), be16(b, p + 2) as usize);
        let v = &b[p + 4..];
        // an array of entries larger than a local length can say: its batch says how long it is (so Pounce's reader takes it)
        if t == 0x3f0a && v.len() >= 8 {
            let x = (be32(v, 0) as usize).saturating_mul(be32(v, 4) as usize).saturating_add(8);
            if x > n && x & 0xffff == n && x <= v.len() {
                n = x;
            }
        }
        let Some(v) = v.get(..n) else { break };
        match t {
            0x3f0b => s.rate = rate_of(v),
            0x3f0c => s.start = (be64(v, 0) as i64).max(0) as u64,
            0x3f0d => s.dur = (be64(v, 0) as i64).max(0) as u64,
            0x3f05 => s.unit_bytes = be32(v, 0),
            0x3f06 => s.index_sid = be32(v, 0),
            0x3f07 => s.body_sid = be32(v, 0),
            0x3f08 => s.slices = v.first().copied().unwrap_or(0),
            0x3f0e => s.pos = v.first().copied().unwrap_or(0),
            0x3f09 => s.deltas = Some(v.to_vec()),
            0x3f0a if v.len() >= 8 => {
                let (c, l) = (be32(v, 0) as usize, be32(v, 4) as usize);
                if l >= 11 && c <= (v.len() - 8) / l {
                    s.len = l;
                    s.entries = v[8..8 + c * l].to_vec();
                }
            }
            _ => {}
        }
        p += 4 + n;
    }
    s
}

// ------------------------------------------------------------------ header metadata
/// The header metadata as it stands (from the primer pack to the end of its fill), and where the values of its local sets are, so that
/// they can be changed in place (ST 377-1 9.3: 2-byte tags and lengths).
#[derive(Clone)]
struct Meta {
    bytes: Vec<u8>,
    sets: Vec<Set>,
    by_id: HashMap<[u8; 16], usize>,
}
#[derive(Clone)]
struct Set {
    /// Byte 15 of the key of a structural set (ST 377-1 Table 17), 0 of other sets.
    kind: u8,
    /// Tag, where its value is, how long.
    tags: Vec<(u16, usize, usize)>,
}
impl Meta {
    fn parse(bytes: Vec<u8>) -> Meta {
        let mut sets = vec![];
        let mut by_id = HashMap::new();
        let mut at = 0;
        while let Some(k) = klv(bytes.get(at..).unwrap_or(&[]), at as u64) {
            let (val, end) = (k.val as usize, k.end() as usize);
            if end > bytes.len() || k.end() > usize::MAX as u64 {
                break;
            }
            if k.key[..6] == [6, 14, 0x2b, 0x34, 2, 0x53] {
                let mut tags = vec![];
                let mut p = val;
                while p + 4 <= end {
                    let n = be16(&bytes, p + 2) as usize;
                    if p + 4 + n > end {
                        break;
                    }
                    tags.push((be16(&bytes, p), p + 4, n));
                    p += 4 + n;
                }
                if p == end {
                    let kind = if k.key[8..14] == [0x0d, 1, 1, 1, 1, 1] { k.key[14] } else { 0 };
                    if let Some(&(_, v, 16)) = tags.iter().find(|t| t.0 == 0x3c0a) {
                        by_id.insert(bytes[v..v + 16].try_into().unwrap_or_default(), sets.len());
                    }
                    sets.push(Set { kind, tags });
                }
            }
            at = end;
        }
        Meta { bytes, sets, by_id }
    }
    fn get(&self, s: usize, tag: u16) -> Option<&[u8]> {
        self.sets[s].tags.iter().find(|t| t.0 == tag).map(|t| &self.bytes[t.1..t.1 + t.2])
    }
    fn u32(&self, s: usize, tag: u16) -> Option<u32> {
        self.get(s, tag).filter(|v| v.len() == 4).map(|v| be32(v, 0))
    }
    fn i64(&self, s: usize, tag: u16) -> Option<i64> {
        self.get(s, tag).filter(|v| v.len() == 8).map(|v| be64(v, 0) as i64)
    }
    fn rate(&self, s: usize, tag: u16) -> Option<Rate> {
        self.get(s, tag).and_then(rate_of)
    }
    /// The set that a strong reference names.
    fn one(&self, s: usize, tag: u16) -> Option<usize> {
        self.get(s, tag).filter(|v| v.len() == 16).and_then(|v| self.by_id.get(v)).copied()
    }
    /// The sets that a batch of references names (ST 377-1 4.3).
    fn many(&self, s: usize, tag: u16) -> Vec<usize> {
        let v = self.get(s, tag).unwrap_or(&[]);
        let n = (be32(v, 0) as usize).min(v.len().saturating_sub(8) / 16);
        (0..n).filter(|_| be32(v, 4) == 16).filter_map(|i| self.by_id.get(&v[8 + i * 16..24 + i * 16])).copied().collect()
    }
    fn of(&self, kind: u8) -> Vec<usize> {
        (0..self.sets.len()).filter(|s| self.sets[*s].kind == kind).collect()
    }
    /// A value of the same size in place of the one that is there.
    fn put(&mut self, s: usize, tag: u16, v: &[u8]) {
        if let Some(t) = self.sets[s].tags.iter().find(|t| t.0 == tag && t.2 == v.len()) {
            self.bytes[t.1..t.1 + t.2].copy_from_slice(v);
        }
    }
}
/// What the descriptors of a file package are (the multiple descriptor and those it holds: ST 377-1 F.3).
fn descriptors(m: &Meta, fp: usize) -> Vec<usize> {
    let Some(d) = m.one(fp, 0x4701) else { return vec![] };
    let mut v = vec![d];
    if m.sets[d].kind == kind::MULTIPLE {
        v.extend(m.many(d, 0x3f01));
    }
    v
}

// ------------------------------------------------------------------ what is cut
/// Picture codings by their labels (PictureEssenceCoding, ST 377-1 G.2.3) and, where none says it, by the essence container (FileDescriptor
/// ContainerFormat), as the register has them.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Coding {
    /// Every picture stands alone.
    Alone,
    /// Groups may be long: the index says whether they are.
    Groups,
    Unknown,
}
fn coding(pic: Option<&[u8]>, container: Option<&[u8]>) -> Coding {
    match pic.and_then(|p| p.get(8..14)) {
        // uncompressed (ST 384), DV (ST 383), JPEG 2000 (ST 422), ProRes (RDD 44), VC-3 (ST 2019-4 Table 3), AVC of the intra profiles (ST 381-3)
        Some(
            [4, 1, 2, 1, ..] | [4, 1, 2, 2, 2, _] | [4, 1, 2, 2, 3, 1] | [4, 1, 2, 2, 3, 6] | [4, 1, 2, 2, 0x71, _] | [4, 1, 2, 2, 1, 0x32],
        ) => {
            return Coding::Alone;
        }
        // Avid's own labels of DNxHD and ProRes, as Pounce's reader knows them
        Some([0x0e, 4, 2, 1, 2, 4 | 0x11]) => return Coding::Alone,
        // MPEG-2, MPEG-4 visual, AVC, HEVC (ST 381-1, -2, -3, -4)
        Some([4, 1, 2, 2, 1, _]) => return Coding::Groups,
        _ => {}
    }
    match container.and_then(|c| c.get(8..14)) {
        // D-10 (ST 386: MPEG-2 of I pictures), DV, uncompressed, JPEG 2000, VC-3, ProRes, DNxUncompressed (RDD 50)
        Some([0x0d, 1, 3, 1, 2, 1 | 2 | 5 | 0x0c | 0x11 | 0x1c | 0x1e]) => Coding::Alone,
        // MPEG elementary streams, AVC, HEVC
        Some([0x0d, 1, 3, 1, 2, 4 | 0x10 | 0x1f]) => Coding::Groups,
        _ => Coding::Unknown,
    }
}
/// The index as it is for the part: one size of every edit unit (CBE, with where its elements are), or entries (VBE).
#[derive(Clone)]
enum Ix {
    Const(u32, Option<Vec<u8>>),
    Entries(Entries),
}
#[derive(Clone)]
struct Entries {
    /// Bytes of an entry; entries of an edit unit (Avid has one of every field); the entries of every edit unit; one after the last that
    /// says where it ends, where the source has it.
    len: usize,
    per: usize,
    list: Vec<u8>,
    end: Option<Vec<u8>>,
    slices: u8,
    pos: u8,
    deltas: Option<Vec<u8>>,
}
/// Clip wrapping: the one KLV of the essence.
#[derive(Clone, Copy)]
struct Clip {
    key: Ul,
    /// Bytes of its length; where its value is and how long; what the stream offsets of the index count from it beyond the value (0, or
    /// its key and length where they count from the key).
    ber: usize,
    val: u64,
    len: u64,
    rel: u64,
}
struct Plan {
    s: Src,
    /// Edit rate (the index's) and edit units.
    rate: Rate,
    n: u64,
    sid: u32,
    index_sid: u32,
    op: Ul,
    containers: Vec<u8>,
    meta: Meta,
    ix: Ix,
    /// Frame wrapping: the essence of every partition, in the order of the stream (its stream offset, where it is in the file, bytes).
    regions: Vec<(u64, u64, u64)>,
    clip: Option<Clip>,
    /// The material packages and the file packages of the essence.
    mps: Vec<usize>,
    fps: Vec<usize>,
}
fn same_rate(a: Rate, b: Rate) -> bool {
    a.num as u64 * b.den as u64 == b.num as u64 * a.den as u64
}
/// Edit unit `x` of the essence (at `from`) on a track of rate `to`, rounded: so sound runs beside pictures of 29.97 frames a second
/// (1602, 1601, 1602, 1601, 1602 samples).
fn at_rate(x: u64, from: Rate, to: Rate) -> u64 {
    if same_rate(from, to) || from.num == 0 || to.den == 0 {
        return x;
    }
    let n = x as u128 * to.num as u128 * from.den as u128;
    let d = to.den as u128 * from.num as u128;
    ((n + d / 2) / d) as u64
}
impl Plan {
    fn of(s: Src) -> io::Result<Result<Plan, String>> {
        // the header partition: at the beginning, after a run-in of less than 64 KB (ST 377-1 6.5)
        let head = s.read(0, s.len.min(65536 + 16))?;
        let base = head.windows(16).position(|w| w[..13] == labels::partition(0, 0)[..13] && w[13] == labels::HEADER);
        let Some(base) = base else { return Ok(Err(NO_MXF.into())) };
        let mut parts = partitions(&s, base as u64)?;
        if parts.is_empty() {
            return Ok(Err(NO_MXF.into()));
        }
        for p in &mut parts {
            look_inside(&s, p)?;
        }
        if parts.iter().any(|p| p.stream) {
            return Ok(Err("it holds streams beside its essence (generic stream partitions)".into()));
        }
        // the most complete metadata: the header's when it is closed and complete, else the footer's, else the latest complete one
        let with: Vec<&Part> = parts.iter().filter(|p| p.meta.is_some()).collect();
        let rank = |p: &Part| match (p.kind, p.status) {
            (labels::HEADER, labels::CLOSED_COMPLETE) => 0,
            (labels::FOOTER, _) => 1,
            (_, 3 | 4) => 2,
            _ => 3,
        };
        let Some(mp) = with.iter().min_by_key(|p| (rank(p), std::cmp::Reverse(p.at))) else {
            return Ok(Err("it has no header metadata".into()));
        };
        let (m0, m1) = mp.meta.unwrap_or_default();
        let meta = Meta::parse(s.read(m0, m1 - m0)?);
        let head = &parts[0];
        let (op, containers) = (head.op, head.containers.clone());
        // the packages and the essence containers (ST 377-1 Annex A.4, A.5)
        let storage =
            meta.of(kind::PREFACE).first().and_then(|p| meta.one(*p, 0x3b03)).or_else(|| meta.of(kind::CONTENT_STORAGE).first().copied());
        let (packages, ecds) = match storage {
            Some(c) => (meta.many(c, 0x1901), meta.many(c, 0x1902)),
            None => ([meta.of(kind::MATERIAL_PACKAGE), meta.of(kind::SOURCE_PACKAGE)].concat(), meta.of(kind::ESSENCE_CONTAINER_DATA)),
        };
        let ecds: Vec<(Vec<u8>, u32, u32)> = ecds
            .iter()
            .filter_map(|e| Some((meta.get(*e, 0x2701)?.to_vec(), meta.u32(*e, 0x3f07).unwrap_or(0), meta.u32(*e, 0x3f06).unwrap_or(0))))
            .filter(|e| e.1 != 0)
            .collect();
        let mut sids: Vec<u32> = ecds.iter().map(|e| e.1).collect();
        if sids.is_empty() {
            sids = parts.iter().filter(|p| p.essence.is_some() && p.body_sid != 0).map(|p| p.body_sid).collect();
        }
        sids.sort_unstable();
        sids.dedup();
        let sid = match sids[..] {
            [] => return Ok(Err("it has no essence".into())),
            [x] => x,
            _ => return Ok(Err("it holds more than one essence container".into())),
        };
        let mps: Vec<usize> = packages.iter().copied().filter(|p| meta.sets[*p].kind == kind::MATERIAL_PACKAGE).collect();
        let linked = |p: usize| meta.get(p, 0x4401).is_some_and(|u| ecds.iter().any(|e| e.0 == u && e.1 == sid));
        let has_container = |p: usize| descriptors(&meta, p).iter().any(|d| meta.get(*d, 0x3004).is_some());
        let sps = packages.iter().copied().filter(|p| meta.sets[*p].kind == kind::SOURCE_PACKAGE);
        let fps: Vec<usize> =
            if ecds.is_empty() { sps.filter(|p| has_container(*p)).collect() } else { sps.filter(|p| linked(*p)).collect() };
        // the index of the essence
        let isid = ecds.iter().find(|e| e.1 == sid).map_or(0, |e| e.2);
        let segs: Vec<&Segment> = parts
            .iter()
            .flat_map(|p| &p.segments)
            .filter(|g| (g.body_sid == sid || g.body_sid == 0) && (isid == 0 || g.index_sid == isid || g.index_sid == 0))
            .filter(|g| g.unit_bytes > 0 || !g.entries.is_empty())
            .collect();
        let index_sid =
            if isid != 0 { isid } else { segs.iter().map(|g| g.index_sid).find(|x| *x != 0).unwrap_or(if sid == 2 { 3 } else { 2 }) };
        let rate = segs.iter().find_map(|g| g.rate).or_else(|| {
            let tracks = fps.iter().flat_map(|f| meta.many(*f, 0x4403));
            tracks.filter(|t| meta.sets[*t].kind == kind::TIMELINE_TRACK).find_map(|t| meta.rate(t, 0x4b01))
        });
        let Some(rate) = rate else { return Ok(Err("it does not say its edit rate".into())) };
        // the essence of every partition of the container, in the order of the stream
        let mut regions: Vec<(u64, u64, u64)> = vec![];
        let mut firsts: Vec<Klv> = vec![];
        let mut ps: Vec<&Part> = parts.iter().filter(|p| p.body_sid == sid && p.essence.is_some()).collect();
        ps.sort_by_key(|p| (p.body_offset, p.at));
        let mut sum = 0u64;
        let said = ps.iter().all(|p| {
            let (o, ok) = (p.body_offset, p.body_offset == sum);
            sum = o + p.end - p.essence.map_or(p.end, |k| k.at);
            ok
        });
        if !said {
            ps.sort_by_key(|p| p.at);
        }
        let mut at = 0u64;
        for p in ps {
            let k = p.essence.unwrap_or(Klv { key: [0; 16], at: p.end, val: p.end, len: 0 });
            let stream = if said { p.body_offset } else { at };
            regions.push((stream, k.at, p.end - k.at));
            firsts.push(k);
            at = stream + p.end - k.at;
        }
        let Some(&k0) = firsts.first() else { return Ok(Err("it has no essence".into())) };
        let stream_len = at;
        // the index: one size, or entries
        let (cbe, vbe): (Vec<&Segment>, Vec<&Segment>) = segs.iter().partition(|g| g.unit_bytes > 0);
        let ix = match (&cbe[..], &vbe[..]) {
            ([], [])
                if k0.len > 0
                    && firsts.len() == 1
                    && parts.iter().filter(|p| p.body_sid == sid).count() == 1
                    && !regions_hold_more(&s, &k0, regions[0])? =>
            {
                return Ok(Err("the essence is in one piece (clip-wrapped) without an index".into()));
            }
            ([], []) => return Ok(Err("it has no index of its edit units".into())),
            (c, []) => {
                let b = c[0].unit_bytes;
                if c.iter().any(|g| g.unit_bytes != b) {
                    return Ok(Err("its index changes the size of its edit units".into()));
                }
                Ix::Const(b, c[0].deltas.clone())
            }
            ([], v) => match entries(v) {
                Ok(e) => Ix::Entries(e),
                Err(why) => return Ok(Err(why)),
            },
            _ => return Ok(Err("its index mixes edit units of one size with others".into())),
        };
        // one KLV for many edit units is clip wrapping, whatever the labels say
        let unit0 = match &ix {
            Ix::Const(b, _) => *b as u64,
            Ix::Entries(e) => {
                let off = |i: usize| e.list.get(i * e.per * e.len..).map(|x| be64(x, 3));
                match (off(0), off(1).or(e.end.as_ref().map(|x| be64(x, 3)))) {
                    (Some(a), Some(b)) if b > a => b - a,
                    _ => u64::MAX,
                }
            }
        };
        let kl = k0.val - k0.at;
        let clip = (unit0 < kl + k0.len && is_essence(&k0.key) && k0.key[4] == 1).then(|| {
            let rel = match &ix {
                Ix::Entries(e) if be64(&e.list, 3) == kl => kl,
                _ => 0,
            };
            Clip { key: k0.key, ber: kl as usize - 16, val: k0.val, len: k0.len, rel }
        });
        if clip.is_some() && (firsts.len() != 1 || regions[0].2 < kl + k0.len) {
            return Ok(Err("its clip is in pieces".into()));
        }
        let room = clip.map_or(stream_len, |c| c.len);
        let n = match &ix {
            Ix::Const(b, _) => {
                let all = cbe.iter().all(|g| g.dur > 0);
                let said = cbe.iter().map(|g| g.start + g.dur).max().unwrap_or(0);
                if all { said.min(room / *b as u64) } else { room / *b as u64 }
            }
            Ix::Entries(e) => (e.list.len() / e.len / e.per) as u64,
        };
        let plan = Plan { s, rate, n, sid, index_sid, op, containers, meta, ix, regions, clip, mps, fps };
        if n == 0 {
            return Ok(Err("it has no essence".into()));
        }
        // the stream offsets go forward and stay inside the essence
        if let Ix::Entries(_) = plan.ix {
            let mut last = None;
            for i in 0..=n {
                let o = plan.off(i);
                if last.is_some_and(|l| o <= l) || o > room {
                    return Ok(Err(MISMATCH.into()));
                }
                last = Some(o);
            }
        }
        if let Err(why) = plan.alone() {
            return Ok(Err(why));
        }
        Ok(Ok(plan))
    }
    /// Stream offset of edit unit `i` (from the value of a clip); of `n`, where the essence ends.
    fn off(&self, i: u64) -> u64 {
        let rel = self.clip.map_or(0, |c| c.rel);
        let end = match self.clip {
            Some(c) => c.len,
            None => self.regions.last().map_or(0, |r| r.0 + r.2),
        };
        match &self.ix {
            Ix::Const(b, _) => (i * *b as u64).min(end),
            Ix::Entries(e) if i < self.n => be64(&e.list, (i as usize * e.per) * e.len + 3).saturating_sub(rel),
            Ix::Entries(e) => e.end.as_ref().map_or(end, |x| be64(x, 3).saturating_sub(rel)),
        }
    }
    /// Where content package `i` is in the file, how long, and whether it ends its partition.
    fn span(&self, i: u64) -> io::Result<(u64, u64, bool)> {
        let (a, b) = (self.off(i), self.off(i + 1));
        let k = self.regions.partition_point(|r| r.0 <= a).checked_sub(1);
        let r =
            k.map(|k| self.regions[k]).filter(|r| a < r.0 + r.2 && b > a).ok_or_else(|| damaged(format!("{MISMATCH} at edit unit {i}")))?;
        let e = b.min(r.0 + r.2);
        Ok((r.1 + (a - r.0), e - a, e == r.0 + r.2))
    }
    /// Every edit unit can be decoded by itself: what the index says of them (ST 377-1 11.2.4, Table 30: temporal and key frame offsets, the
    /// flags of random access (bit 7) and of prediction (bits 5, 4)), else what the coding of the pictures is.
    fn alone(&self) -> Result<(), String> {
        let m = &self.meta;
        // descriptors of pictures: those that name a coding, and by their keys (ST 377-1 Table 17: generic picture 27h, CDCI 28h, RGBA 29h;
        // ST 381-1: MPEG video 51h)
        let picture = |d: &usize| m.get(*d, 0x3201).is_some() || matches!(m.sets[*d].kind, 0x27..=0x29 | 0x51);
        let pictures: Vec<usize> = self.fps.iter().flat_map(|f| descriptors(m, *f)).filter(picture).collect();
        if pictures.is_empty() {
            return Ok(());
        }
        let worst = pictures.iter().map(|d| coding(m.get(*d, 0x3201), m.get(*d, 0x3004))).max().unwrap_or(Coding::Unknown);
        if let Ix::Entries(e) = &self.ix {
            let all = e.list.chunks_exact(e.len);
            if all.clone().any(|x| x[0] != 0 || x[1] != 0 || x[2] & 0x30 != 0) {
                return Err(LONG.into());
            }
            let random = all.clone().filter(|x| x[2] & 0x80 != 0).count();
            if random == e.list.len() / e.len {
                return Ok(());
            }
            // (a writer that gives no flags at all says nothing)
            if random > 0 {
                return Err(LONG.into());
            }
        }
        match worst {
            Coding::Alone => Ok(()),
            Coding::Groups => Err(format!("{LONG}, as far as its index tells")),
            Coding::Unknown => Err("its picture coding is not known, and its index does not say that every picture stands alone".into()),
        }
    }
    /// The index matches the essence: the first, a middle and the last content package are whole KLVs.
    fn check(&self) -> io::Result<Result<(), String>> {
        if self.clip.is_some() {
            return Ok(Ok(()));
        }
        for i in [0, self.n / 2, self.n - 1] {
            let Ok((at, len, last)) = self.span(i) else { return Ok(Err(MISMATCH.into())) };
            if len > MAX_READ {
                return Ok(Err(MISMATCH.into()));
            }
            if tile(&self.s.read(at, len)?, last, &mut HashMap::new()).is_none() {
                return Ok(Err(MISMATCH.into()));
            }
        }
        Ok(Ok(()))
    }

    // -------------------------------------------------------------- writing
    /// ST 377-1 Table 5, closed and complete, with a KAG of one byte (nothing is aligned).
    #[allow(clippy::too_many_arguments)]
    fn pack(&self, kind: u8, this: u64, prev: u64, footer: u64, header: u64, index: u64, index_sid: u32, body_sid: u32) -> Vec<u8> {
        let mut v = vec![];
        v.extend(1u16.to_be_bytes());
        v.extend(3u16.to_be_bytes());
        v.extend(1u32.to_be_bytes());
        for x in [this, prev, footer, header, index] {
            v.extend(x.to_be_bytes());
        }
        v.extend(index_sid.to_be_bytes());
        v.extend(0u64.to_be_bytes());
        v.extend(body_sid.to_be_bytes());
        v.extend(self.op);
        v.extend(&self.containers);
        let mut o = labels::partition(kind, labels::CLOSED_COMPLETE).to_vec();
        o.extend(ber4(v.len()));
        o.extend(v);
        o
    }
    fn write(&self, file: File, (a, b): (u64, u64), step: &mut dyn FnMut(f64) -> io::Result<()>) -> io::Result<()> {
        let mut w = BufWriter::with_capacity(1 << 20, file);
        let mut meta = self.meta.clone();
        // the header; written again at the end, when durations and the footer are known (it keeps its size)
        let head = self.pack(labels::HEADER, 0, 0, 0, meta.bytes.len() as u64, 0, 0, 0);
        w.write_all(&head)?;
        w.write_all(&meta.bytes)?;
        let body_at = (head.len() + meta.bytes.len()) as u64;
        let body = self.pack(labels::BODY, body_at, 0, 0, 0, 0, 0, self.sid);
        w.write_all(&body)?;
        // the essence, and the stream offset of every edit unit of the part and of its end
        let mut new = Vec::with_capacity((b - a + 1).min(1 << 24) as usize);
        let mut sound: HashMap<u32, u64> = HashMap::new();
        match self.clip {
            Some(c) => {
                let (from, to) = (self.off(a), self.off(b));
                let mut kl = c.key.to_vec();
                kl.extend(ber_in(to - from, c.ber));
                if c.rel > 0 && kl.len() as u64 != c.rel {
                    return Err(damaged("the length of the clip does not fit".into()));
                }
                w.write_all(&kl)?;
                copy(&self.s, &mut w, c.val + from, to - from, step)?;
                if let Ix::Entries(_) = self.ix {
                    new.extend((a..=b).map(|i| self.off(i) - from));
                }
            }
            None => {
                let total: u64 = (a..b).map(|i| self.span(i).map_or(0, |s| s.1)).sum();
                let every = (total / 100).clamp(1, 4 << 20);
                let (mut done, mut told) = (0u64, 0u64);
                let mut buf = vec![];
                for i in a..b {
                    let (at, len, last) = self.span(i)?;
                    if len > MAX_READ {
                        return Err(damaged(format!("{MISMATCH} at edit unit {i}")));
                    }
                    buf.resize(len as usize, 0);
                    self.s.f.read_exact_at(&mut buf, at)?;
                    // (edit units of one size stay whole)
                    let used = tile(&buf, last, &mut sound).filter(|u| *u as u64 == len || matches!(self.ix, Ix::Entries(_)));
                    let used = used.ok_or_else(|| damaged(format!("{MISMATCH} at edit unit {i}")))?;
                    w.write_all(&buf[..used])?;
                    new.push(done);
                    done += used as u64;
                    if done - told >= every {
                        step(done as f64 / total.max(1) as f64)?;
                        told = done;
                    }
                }
                new.push(done);
            }
        }
        w.flush()?;
        let footer_at = w.stream_position()?;
        let index = self.index(a, b, &new);
        w.write_all(&self.pack(labels::FOOTER, footer_at, body_at, footer_at, 0, index.len() as u64, self.index_sid, 0))?;
        w.write_all(&index)?;
        // ST 377-1 12: every partition, with the length of the pack at its end
        let mut rip = vec![];
        for (sid, at) in [(0u32, 0u64), (self.sid, body_at), (0, footer_at)] {
            rip.extend(sid.to_be_bytes());
            rip.extend(at.to_be_bytes());
        }
        let mut pack = labels::RIP.to_vec();
        pack.extend(ber4(rip.len() + 4));
        pack.extend(&rip);
        pack.extend(((16 + 4 + rip.len() + 4) as u32).to_be_bytes());
        w.write_all(&pack)?;
        let mut f = w.into_inner().map_err(|e| e.into_error())?;
        // the header again, with what is true of the part
        self.patch(&mut meta, a, b, &sound);
        let head = self.pack(labels::HEADER, 0, 0, footer_at, meta.bytes.len() as u64, 0, 0, 0);
        f.seek(SeekFrom::Start(0))?;
        f.write_all(&head)?;
        f.write_all(&meta.bytes)?;
        f.seek(SeekFrom::Start(body_at + crate::FOOTER_IN_PACK))?;
        f.write_all(&footer_at.to_be_bytes())?;
        f.flush()?;
        step(1.0)
    }
    /// Index table segments of the part (ST 377-1 11.2): its stream offsets `new`, from 0; at most as many entries in a segment as a
    /// local length of two bytes can hold.
    fn index(&self, a: u64, b: u64, new: &[u64]) -> Vec<u8> {
        let mut o = vec![];
        let n = b - a;
        let segment = |o: &mut Vec<u8>,
                       start: u64,
                       dur: u64,
                       unit_bytes: u32,
                       slices: u8,
                       pos: u8,
                       deltas: &Option<Vec<u8>>,
                       entries: Option<Vec<u8>>| {
            let mut s = Tags::default();
            s.put(0x3c0a, &uid());
            s.put(0x3f0b, &rational(self.rate));
            s.put(0x3f0c, &start.to_be_bytes());
            s.put(0x3f0d, &dur.to_be_bytes());
            s.put(0x3f05, &unit_bytes.to_be_bytes());
            s.put(0x3f06, &self.index_sid.to_be_bytes());
            s.put(0x3f07, &self.sid.to_be_bytes());
            s.put(0x3f08, &[slices]);
            if pos > 0 {
                s.put(0x3f0e, &[pos]);
            }
            if let Some(d) = deltas {
                s.put(0x3f09, d);
            }
            if let Some(e) = entries {
                s.put(0x3f0a, &e);
            }
            o.extend(s.set(labels::INDEX_SEGMENT));
        };
        match &self.ix {
            Ix::Const(bytes, deltas) => segment(&mut o, 0, n, *bytes, 0, 0, deltas, None),
            Ix::Entries(e) => {
                let rel = self.clip.map_or(0, |c| c.rel);
                let room = ((0xffff - 8) / e.len - 1) / e.per;
                let mut start = 0u64;
                while start < n {
                    let m = (n - start).min(room as u64);
                    let last = start + m == n;
                    let mut v = vec![];
                    let count = m as usize * e.per + (last && e.end.is_some()) as usize;
                    v.extend((count as u32).to_be_bytes());
                    v.extend((e.len as u32).to_be_bytes());
                    for j in start..start + m {
                        let i = (a + j) as usize;
                        // every entry moves as its edit unit does
                        let first = be64(&e.list, i * e.per * e.len + 3);
                        for x in e.list[i * e.per * e.len..(i + 1) * e.per * e.len].chunks_exact(e.len) {
                            v.extend(&x[..3]);
                            v.extend((be64(x, 3).saturating_sub(first) + new[j as usize] + rel).to_be_bytes());
                            v.extend(&x[11..]);
                        }
                    }
                    if last && let Some(end) = &e.end {
                        let x = if b == self.n { &end[..] } else { &e.list[b as usize * e.per * e.len..][..e.len] };
                        v.extend(&x[..3]);
                        v.extend((new[n as usize] + rel).to_be_bytes());
                        v.extend(&x[11..]);
                    }
                    segment(&mut o, start, m, 0, e.slices, e.pos, &e.deltas, Some(v));
                    start += m;
                }
            }
        }
        o
    }
    /// The header metadata made true of edit units [a, b): durations, start time codes and start positions (`sound`: bytes of every sound
    /// element of the part, by its track number).
    fn patch(&self, m: &mut Meta, a: u64, b: u64, sound: &HashMap<u32, u64>) {
        // the samples of the part, where every track of sound has as many (so durations of tracks edited by their samples are exact)
        let mut counted: Vec<(u64, Rate)> = vec![];
        for fp in &self.fps {
            let ds = descriptors(m, *fp);
            for t in m.many(*fp, 0x4403) {
                let Some(bytes) = m.u32(t, 0x4804).and_then(|n| sound.get(&n)) else { continue };
                let id = m.u32(t, 0x4801);
                let d =
                    ds.iter().copied().filter(|d| m.get(*d, 0x3d0a).is_some()).find(|d| m.u32(*d, 0x3006).is_none_or(|x| Some(x) == id));
                if let Some(d) = d {
                    let align = be16(m.get(d, 0x3d0a).unwrap_or(&[]), 0) as u64;
                    if let (true, Some(r)) = (align > 0, m.rate(d, 0x3d03)) {
                        counted.push((bytes / align, r));
                    }
                }
            }
        }
        let exact = counted.first().copied().filter(|c| counted.iter().all(|x| x.0 == c.0 && same_rate(x.1, c.1)));
        let rate = self.rate;
        let window = |t: Rate| -> (u64, u64) {
            let from = at_rate(a, rate, t);
            match exact {
                Some((c, r)) if same_rate(r, t) && !same_rate(t, rate) => (from, from + c),
                _ => (from, at_rate(b, rate, t)),
            }
        };
        let ours: Vec<Vec<u8>> = self.mps.iter().chain(&self.fps).filter_map(|p| m.get(*p, 0x4401)).map(|u| u.to_vec()).collect();
        for (k, p) in self.mps.iter().chain(&self.fps).enumerate() {
            let file_package = k >= self.mps.len();
            for t in m.many(*p, 0x4403) {
                // (static and event tracks have no time line to cut)
                if m.sets[t].kind != kind::TIMELINE_TRACK {
                    continue;
                }
                let r = m.rate(t, 0x4b01).unwrap_or(rate);
                let (from, to) = window(r);
                if let Some(o) = m.i64(t, 0x4b02).filter(|o| *o > 0 && file_package) {
                    m.put(t, 0x4b02, &(o - (from as i64).min(o)).to_be_bytes());
                }
                if let Some(s) = m.one(t, 0x4803) {
                    trim(m, s, from as i64, to as i64, r, &ours, 0);
                }
            }
        }
        // ContainerDuration in the rate of each descriptor (ST 377-1 F.4: SampleRate)
        for fp in &self.fps {
            for d in descriptors(m, *fp) {
                if m.i64(d, 0x3002).is_some() {
                    let (from, to) = window(m.rate(d, 0x3001).unwrap_or(rate));
                    m.put(d, 0x3002, &((to - from) as i64).to_be_bytes());
                }
            }
        }
        // the essence container data names the index that is written
        for e in m.of(kind::ESSENCE_CONTAINER_DATA) {
            if m.u32(e, 0x3f07) == Some(self.sid) {
                m.put(e, 0x3f06, &self.index_sid.to_be_bytes());
            }
        }
    }
}
/// The part [from, to) of a sequence or component, in edit units of its track (`rate`): returns its new duration. The components of a
/// sequence lie one after the other; a source clip that takes from a package outside the file (a tape) begins further in it, a time code
/// later (ST 377-1 Annex B: Duration, StartPosition, StartTimecode at RoundedTimecodeBase).
fn trim(m: &mut Meta, s: usize, from: i64, to: i64, rate: Rate, ours: &[Vec<u8>], depth: u32) -> i64 {
    let len = (to - from).max(0);
    if m.get(s, 0x1001).is_some() && depth < 8 {
        let (mut at, mut total) = (0i64, 0i64);
        for c in m.many(s, 0x1001) {
            let d = m.i64(c, 0x0202).filter(|d| *d >= 0);
            let (f, t) = ((from - at).max(0), d.map_or(to - at, |d| (to - at).min(d)));
            total += if t > f {
                trim(m, c, f, t, rate, ours, depth + 1)
            } else {
                m.put(c, 0x0202, &0i64.to_be_bytes());
                0
            };
            at = d.map_or(i64::MAX / 4, |d| at.saturating_add(d));
        }
        m.put(s, 0x0202, &total.to_be_bytes());
        return total;
    }
    m.put(s, 0x0202, &len.to_be_bytes());
    if let (Some(p), Some(pkg)) = (m.i64(s, 0x1201), m.get(s, 0x1101))
        && pkg.iter().any(|x| *x != 0)
        && !ours.iter().any(|o| o == pkg)
    {
        m.put(s, 0x1201, &(p + from).to_be_bytes());
    }
    if let Some(tc) = m.i64(s, 0x1501) {
        // time code counts frames at its rounded base, of drop frame too (ST 12-1)
        let base = be16(m.get(s, 0x1502).unwrap_or(&[]), 0) as i64;
        let nominal = ((rate.num as i64 + rate.den as i64 / 2) / rate.den.max(1) as i64).max(1);
        let frames = if base > 0 { from * base / nominal } else { from };
        m.put(s, 0x1501, &(tc + frames).to_be_bytes());
    }
    len
}
/// The entries of a variable index, one after the other from edit unit 0, of segments that may say the same twice (a body partition and
/// the footer).
fn entries(v: &[&Segment]) -> Result<Entries, String> {
    let mut v: Vec<&Segment> = v.to_vec();
    v.sort_by_key(|g| (g.start, std::cmp::Reverse(g.entries.len())));
    let f = v[0];
    let mut e = Entries { len: f.len, per: 0, list: vec![], end: None, slices: f.slices, pos: f.pos, deltas: f.deltas.clone() };
    let mut units = 0u64;
    for g in v {
        let count = (g.entries.len() / g.len) as u64;
        // Avid gives an entry to every field of a picture, and one for the end
        let (per, end) = if g.dur > 1 && count == 2 * g.dur + 1 {
            (2, true)
        } else if g.dur > 0 && count == g.dur + 1 {
            (1, true)
        } else {
            (1, false)
        };
        let here = if end {
            g.dur
        } else if g.dur > 0 {
            g.dur.min(count)
        } else {
            count
        };
        if e.per == 0 {
            e.per = per;
        }
        if e.per != per || e.len != g.len || e.slices != g.slices || e.pos != g.pos {
            return Err("its index changes its form from segment to segment".into());
        }
        if g.start > units {
            break;
        }
        let skip = units - g.start;
        if skip >= here {
            continue;
        }
        e.list.extend(&g.entries[(skip as usize * per) * g.len..(here as usize * per) * g.len]);
        units = g.start + here;
        e.end = end.then(|| g.entries[here as usize * per * g.len..][..g.len].to_vec());
    }
    Ok(e)
}
/// Is the first KLV of essence followed by more of it in its partition (then it is no clip)?
fn regions_hold_more(s: &Src, k0: &Klv, r: (u64, u64, u64)) -> io::Result<bool> {
    Ok(k0.end() < r.1 + r.2 && s.klv(k0.end())?.is_some_and(|k| is_essence(&k.key)))
}
/// The KLVs of a content package, one after the other to its end; their bytes of sound are counted by track number (ST 379-2 Table 3:
/// item 16h; ST 382 Table 1: wave and AES3 elements of frame wrapping, 01h and 03h). Returns how much of it is KLVs: all, or (`last`, of
/// the last one of a partition, which may end in what is no KLV) what comes before that. None when it is no content package.
fn tile(b: &[u8], last: bool, sound: &mut HashMap<u32, u64>) -> Option<usize> {
    let mut p = 0;
    let mut counts = vec![];
    while p < b.len() {
        let k = (b.len() - p >= 17 && b[p..p + 4] == [6, 14, 0x2b, 0x34])
            .then(|| klv(&b[p..], 0))
            .flatten()
            .filter(|k| k.end() <= (b.len() - p) as u64);
        let Some(k) = k else {
            if last && p > 0 {
                break;
            }
            return None;
        };
        if is_essence(&k.key) && k.key[4] == 1 && k.key[12] == 0x16 && matches!(k.key[14], 1 | 3) {
            counts.push((be32(&k.key, 12), k.len));
        }
        p += k.end() as usize;
    }
    for (n, l) in counts {
        *sound.entry(n).or_default() += l;
    }
    Some(p)
}
fn copy(s: &Src, w: &mut impl Write, at: u64, n: u64, step: &mut dyn FnMut(f64) -> io::Result<()>) -> io::Result<()> {
    let mut buf = vec![0u8; (4 << 20).min(n as usize)];
    let mut done = 0;
    while done < n {
        let k = (n - done).min(buf.len() as u64) as usize;
        s.f.read_exact_at(&mut buf[..k], at + done)?;
        w.write_all(&buf[..k])?;
        done += k as u64;
        step(done as f64 / n as f64)?;
    }
    Ok(())
}
/// A UUID of version 4 (ISO/IEC 11578, RFC 4122 4.4) for a set that is new.
fn uid() -> [u8; 16] {
    use std::hash::{BuildHasher, Hasher};
    let mut o = [0u8; 16];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for (i, c) in o.chunks_mut(8).enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(now);
        h.write_usize(i);
        c.copy_from_slice(&h.finish().to_be_bytes());
    }
    o[6] = o[6] & 0x0f | 0x40;
    o[8] = o[8] & 0x3f | 0x80;
    o
}

#[cfg(test)]
mod tests {
    //! Recordings that FFmpeg makes are cut, and the parts read back with Pounce's reader (`pn_demux`) and with ffprobe.
    use super::*;
    use pn_demux::Kind;
    use std::path::PathBuf;
    use std::process::Command;

    /// A folder of the test's own, removed by its path at the end.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Option<Dir> {
            if Command::new("ffmpeg").arg("-version").output().is_err() || Command::new("ffprobe").arg("-version").output().is_err() {
                println!("skipped: no ffmpeg or ffprobe here");
                return None;
            }
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            let d = std::env::temp_dir().join(format!("pn-mxf-cut-{name}-{}-{t}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            Some(Dir(d))
        }
        fn at(&self, f: &str) -> PathBuf {
            self.0.join(f)
        }
        /// Runs ffmpeg (software encoders, two threads) to make `out`.
        fn make(&self, out: &str, args: &[&str]) -> PathBuf {
            let p = self.at(out);
            let o = Command::new("nice")
                .args(["-n", "10", "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y"])
                .args(args)
                .args(["-threads", "2"])
                .arg(&p)
                .output()
                .unwrap();
            assert!(o.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&o.stderr));
            p
        }
        /// The same of a writer that cannot go back (to a pipe): the header stays open and incomplete.
        fn piped(&self, out: &str, args: &[&str]) -> PathBuf {
            let p = self.at(out);
            let o = Command::new("nice")
                .args(["-n", "10", "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error"])
                .args(args)
                .args(["-threads", "2", "-f", "mxf", "-"])
                .stdout(File::create(&p).unwrap())
                .output()
                .unwrap();
            assert!(o.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&o.stderr));
            p
        }
        /// What is in the folder.
        fn names(&self) -> Vec<String> {
            let mut v: Vec<String> =
                fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    /// Pictures and sound of `n` frames, 640 x 360, with sound that never repeats itself.
    fn recording(rate: &str, frames: u32, video: &[&str], timecode: &str) -> Vec<String> {
        let secs = frames as f64 / 20.0;
        let mut v: Vec<String> = ["-f", "lavfi", "-i"].iter().map(|s| s.to_string()).collect();
        v.push(format!("testsrc2=size=640x360:rate={rate},trim=end_frame={frames}"));
        v.extend(["-f", "lavfi", "-i"].iter().map(|s| s.to_string()));
        v.push(format!("anoisesrc=d={secs}:r=48000:seed=7"));
        v.extend(video.iter().map(|s| s.to_string()));
        v.extend(["-c:a", "pcm_s16le", "-timecode", timecode, "-shortest"].iter().map(|s| s.to_string()));
        v
    }
    fn dnxhr(rate: &str, frames: u32, timecode: &str) -> Vec<String> {
        recording(rate, frames, &["-c:v", "dnxhd", "-profile:v", "dnxhr_lb", "-pix_fmt", "yuv422p"], timecode)
    }
    fn strs(v: &[String]) -> Vec<&str> {
        v.iter().map(|s| s.as_str()).collect()
    }
    fn open(p: &Path) -> pn_demux::Container {
        pn_demux::open(p).unwrap_or_else(|e| panic!("{}: {e:?}", p.display()))
    }
    /// The bytes of every sample of the first track of a kind.
    fn samples(c: &pn_demux::Container, k: Kind) -> Vec<Vec<u8>> {
        let t = c.tracks.iter().find(|t| t.kind == k).unwrap();
        t.samples.iter().map(|s| c.read_sample(t, s).unwrap()).collect()
    }
    /// The pictures of the part are those of the source from `from` on, the sound is the source's sound of the same frames.
    fn same_part(src: &Path, part: &Path, from: usize, n: usize, sound: bool) {
        let (a, b) = (open(src), open(part));
        let (pa, pb) = (samples(&a, Kind::Video), samples(&b, Kind::Video));
        assert_eq!(pb.len(), n, "pictures of the part");
        for (i, p) in pb.iter().enumerate() {
            assert!(*p == pa[from + i], "picture {i} of the part is not picture {} of the source", from + i);
        }
        if sound {
            let (sa, sb) = (samples(&a, Kind::Audio), samples(&b, Kind::Audio));
            assert_eq!(sb.len(), n, "sound elements of the part");
            assert!(sb.concat() == sa[from..from + n].concat(), "the sound of the part is not the source's");
        }
    }
    /// (first frame, drop frame) of the time code that Pounce reads.
    fn timecode(p: &Path) -> (i64, bool) {
        let c = open(p);
        let t = c.tracks.iter().find(|t| t.kind == Kind::Timecode).and_then(|t| t.timecode).expect("a time code");
        (t.0, t.2)
    }
    /// ffprobe decodes every picture without a word: how many, and the time code it reads.
    fn probe(p: &Path) -> (u64, String) {
        let o = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=nb_read_frames:format_tags=timecode",
                "-of",
                "default=nw=1",
            ])
            .arg(p)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.success() && err.trim().is_empty(), "ffprobe: {err}");
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        let get = |k: &str| out.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
        (get("nb_read_frames=").parse().unwrap_or(0), get("TAG:timecode="))
    }
    fn quiet(_: f64) -> io::Result<()> {
        Ok(())
    }

    #[test]
    fn cut_a_part_of_dnxhr() {
        let Some(d) = Dir::new("dnxhr") else { return };
        let src = d.make("source.mxf", &strs(&dnxhr("25", 250, "01:00:00:00")));
        let c = cuttable(&src).unwrap().unwrap();
        assert_eq!(c, Cuttable { rate: Rate { num: 25, den: 1 }, units: 250 });
        let part = d.at("part.mxf");
        let mut told = vec![];
        cut(&src, &part, 95..130, &mut |f| {
            told.push(f);
            Ok(())
        })
        .unwrap();
        assert_eq!(told.last(), Some(&1.0));
        same_part(&src, &part, 95, 35, true);
        assert_eq!(cuttable(&part).unwrap().unwrap().units, 35);
        assert_eq!(timecode(&part), ((3600 * 25) + 3 * 25 + 20, false));
        let (sa, sb) = (fs::metadata(&src).unwrap().len(), fs::metadata(&part).unwrap().len());
        assert!(sb * 5 < sa, "the part has {sb} bytes, the source {sa}");
        assert_eq!(probe(&part), (35, "01:00:03:20".into()));
        // a part of a part
        let again = d.at("again.mxf");
        cut(&part, &again, 5..7, &mut quiet).unwrap();
        same_part(&src, &again, 100, 2, true);
        assert_eq!(probe(&again), (2, "01:00:04:00".into()));
        assert_eq!(d.names(), ["again.mxf", "part.mxf", "source.mxf"]);
    }

    #[test]
    fn cut_time_codes_of_29_97_drop_frame_and_23_976() {
        let Some(d) = Dir::new("rates") else { return };
        // 00:00:59;00 is frame 1770; 120 later is 1890, which drop frame calls 00:01:03;02 (frames 00 and 01 of minute 1 are not counted)
        let src = d.make("df.mxf", &strs(&dnxhr("30000/1001", 200, "00:00:59;00")));
        assert_eq!(cuttable(&src).unwrap().unwrap().rate, Rate { num: 30000, den: 1001 });
        let part = d.at("df-part.mxf");
        cut(&src, &part, 120..150, &mut quiet).unwrap();
        same_part(&src, &part, 120, 30, true);
        assert_eq!(timecode(&part), (1890, true));
        assert_eq!(probe(&part), (30, "00:01:03;02".into()));
        let src = d.make("24.mxf", &strs(&dnxhr("24000/1001", 120, "10:00:00:00")));
        let part = d.at("24-part.mxf");
        cut(&src, &part, 95..100, &mut quiet).unwrap();
        same_part(&src, &part, 95, 5, true);
        assert_eq!(timecode(&part), (10 * 3600 * 24 + 95, false));
        assert_eq!(probe(&part), (5, "10:00:03:23".into()));
    }

    #[test]
    fn cut_refuses_long_groups_and_what_is_no_mxf() {
        let Some(d) = Dir::new("refuse") else { return };
        let src = d.make(
            "gop.mxf",
            &strs(&recording(
                "25",
                60,
                &["-c:v", "mpeg2video", "-g", "12", "-bf", "2", "-b:v", "8M", "-pix_fmt", "yuv422p"],
                "01:00:00:00",
            )),
        );
        let why = cuttable(&src).unwrap().unwrap_err();
        assert!(why.contains("long groups"), "{why}");
        let part = d.at("gop-part.mxf");
        assert!(cut(&src, &part, 12..24, &mut quiet).is_err());
        let text = d.at("text.mxf");
        fs::write(&text, "these are words and no pictures\n".repeat(100)).unwrap();
        assert_eq!(cuttable(&text).unwrap(), Err(NO_MXF.to_string()));
        assert!(cut(&text, &d.at("text-part.mxf"), 0..1, &mut quiet).is_err());
        assert!(cuttable(&d.at("not-there.mxf")).is_err());
        assert_eq!(d.names(), ["gop.mxf", "text.mxf"]);
    }

    #[test]
    fn cut_leaves_nothing_when_it_fails() {
        let Some(d) = Dir::new("errors") else { return };
        let src = d.make("source.mxf", &strs(&dnxhr("25", 50, "01:00:00:00")));
        let part = d.at("part.mxf");
        let e = cut(&src, &part, 40..51, &mut quiet).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(cut(&src, &part, 10..10, &mut quiet).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        #[allow(clippy::reversed_empty_ranges)]
        let backwards = 20..10;
        assert!(cut(&src, &part, backwards, &mut quiet).is_err());
        // stopped half way
        let mut calls = 0;
        let e = cut(&src, &part, 0..50, &mut |f| {
            calls += 1;
            if f > 0.3 { Err(io::Error::new(io::ErrorKind::Interrupted, "stopped")) } else { Ok(()) }
        })
        .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
        assert!(calls > 0);
        assert_eq!(d.names(), ["source.mxf"]);
        // what is there stays as it is
        fs::write(&part, b"mine").unwrap();
        assert_eq!(cut(&src, &part, 0..5, &mut quiet).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&part).unwrap(), b"mine");
        assert_eq!(d.names(), ["part.mxf", "source.mxf"]);
    }

    #[test]
    fn cut_variable_sizes_across_body_partitions() {
        let Some(d) = Dir::new("vbe") else { return };
        // FFmpeg writes a body partition every 250 frames, with the index of the one before
        let src = d.make(
            "prores.mxf",
            &strs(&recording("25", 300, &["-c:v", "prores_ks", "-profile:v", "0", "-pix_fmt", "yuv422p10le"], "01:00:00:00")),
        );
        assert_eq!(cuttable(&src).unwrap().unwrap().units, 300);
        let part = d.at("part.mxf");
        cut(&src, &part, 240..262, &mut quiet).unwrap();
        same_part(&src, &part, 240, 22, true);
        assert_eq!(probe(&part), (22, "01:00:09:15".into()));
        let tail = d.at("tail.mxf");
        cut(&src, &tail, 280..300, &mut quiet).unwrap();
        same_part(&src, &tail, 280, 20, true);
    }

    #[test]
    fn cut_clip_wrapped_op_atom() {
        let Some(d) = Dir::new("atom") else { return };
        let src = d.make(
            "v.mxf",
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=25,trim=end_frame=100",
                "-c:v",
                "dnxhd",
                "-profile:v",
                "dnxhr_lb",
                "-pix_fmt",
                "yuv422p",
                "-timecode",
                "01:00:00:00",
                "-f",
                "mxf_opatom",
            ],
        );
        assert_eq!(cuttable(&src).unwrap().unwrap().units, 100);
        let part = d.at("v-part.mxf");
        cut(&src, &part, 10..40, &mut quiet).unwrap();
        same_part(&src, &part, 10, 30, false);
        assert_eq!(probe(&part), (30, "01:00:00:10".into()));
        // sound alone is edited by its samples
        let src = d.make(
            "a.mxf",
            &[
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=d=4:r=48000:seed=3",
                "-c:a",
                "pcm_s24le",
                "-timecode",
                "01:00:00:00",
                "-f",
                "mxf_opatom",
                "-mxf_audio_edit_rate",
                "25",
            ],
        );
        let c = cuttable(&src).unwrap().unwrap();
        assert_eq!((c.rate, c.units), (Rate { num: 48000, den: 1 }, 192000));
        let part = d.at("a-part.mxf");
        cut(&src, &part, 48000..96000, &mut quiet).unwrap();
        let (a, b) = (samples(&open(&src), Kind::Audio).concat(), samples(&open(&part), Kind::Audio).concat());
        assert!(b == a[48000 * 3..96000 * 3], "the sound of the part is not the source's");
        assert_eq!(timecode(&part).0, 3600 * 25 + 25);
    }

    /// Durations of the sets of the header metadata, and start positions with what they take from.
    fn values(p: &Path) -> (Vec<i64>, Vec<(Vec<u8>, i64)>) {
        let plan = Plan::of(Src::open(p).unwrap()).unwrap().unwrap();
        let m = &plan.meta;
        let sets = 0..m.sets.len();
        let durations = sets.clone().filter_map(|s| m.i64(s, 0x0202)).collect();
        let starts = sets.filter_map(|s| Some((m.get(s, 0x1101)?.to_vec(), m.i64(s, 0x1201)?))).collect();
        (durations, starts)
    }

    #[test]
    fn cut_an_open_header_of_unknown_durations() {
        let Some(d) = Dir::new("open") else { return };
        let src = d.piped("source.mxf", &strs(&dnxhr("25", 100, "01:00:00:00")));
        assert!(values(&src).0.contains(&-1));
        let part = d.at("part.mxf");
        cut(&src, &part, 10..30, &mut quiet).unwrap();
        same_part(&src, &part, 10, 20, true);
        let (durations, _) = values(&part);
        assert!(durations.len() >= 8 && durations.iter().all(|d| *d == 20), "{durations:?}");
        assert_eq!(probe(&part), (20, "01:00:00:10".into()));
    }

    #[test]
    fn cut_goes_further_into_the_tape() {
        let Some(d) = Dir::new("tape") else { return };
        let src = d.make("source.mxf", &strs(&dnxhr("25", 100, "01:00:00:00")));
        // the clips of the file package take from a tape (a package that is not in the file), those of the material package from the file
        let tape: Vec<u8> =
            [&[0x06, 0x0a, 0x2b, 0x34, 0x01, 0x01, 0x01, 0x05, 0x01, 0x01, 0x0f, 0x20, 0x13, 0, 0, 0][..], &[0x77; 16]].concat();
        let mut b = fs::read(&src).unwrap();
        let mut n = 0;
        for i in 0..65536 {
            if b[i..i + 4] == [0x11, 0x01, 0x00, 0x20] && b[i + 4..i + 36].iter().all(|x| *x == 0) {
                b[i + 4..i + 36].copy_from_slice(&tape);
                n += 1;
            }
        }
        assert_eq!(n, 2);
        fs::write(&src, b).unwrap();
        let part = d.at("part.mxf");
        cut(&src, &part, 30..50, &mut quiet).unwrap();
        let again = d.at("again.mxf");
        cut(&part, &again, 5..10, &mut quiet).unwrap();
        for (p, at) in [(&part, 30), (&again, 35)] {
            let (_, starts) = values(p);
            assert_eq!(starts.len(), 4);
            for (from, start) in starts {
                assert_eq!(start, if from == tape { at } else { 0 }, "{}", p.display());
            }
        }
        same_part(&src, &again, 35, 5, true);
        assert_eq!(probe(&again), (5, "01:00:01:10".into()));
    }

    /// A file that Pounce's writer makes: VC-3 of 256 x 144 whose picture is a level that says its number, and sound whose every sample
    /// says its place.
    fn written(path: &Path, pattern: crate::Pattern, layout: crate::Layout, sound: bool, frames: u64) {
        use crate::*;
        let e = pn_vc3::Encoder::new(pn_vc3::Class::Hq, 256, 144, pn_vc3::Volume::Bt709).unwrap();
        let picture = Picture {
            coding: labels::vc3_coding(e.cid()).unwrap(),
            container: (labels::VC3_CONTAINER_FRAME, labels::VC3_CONTAINER_CLIP),
            element: (labels::VC3_FRAME, labels::VC3_CLIP),
            width: 256,
            height: 144,
            stored: (256, 144),
            aspect: (16, 9),
            line_map: (0, 0),
            depth: 8,
            subsampling: (2, 1),
            levels: (16, 235, 225),
            transfer: Some(labels::TRANSFER_709),
            primaries: Some(labels::PRIMARIES_709),
            equations: Some(labels::EQUATIONS_709),
            signal_standard: 0,
            // (sizes that are not said: an index of every edit unit)
            constant: None,
            rgba: None,
        };
        let rate = Rate { num: 25, den: 1 };
        let mut tracks = vec![Track::Picture(picture)];
        if sound {
            tracks.push(Track::Sound(Sound { channels: 2, bits: 24, rate: 48000 }));
        }
        let clip = pattern == Pattern::Atom;
        let d = Description {
            pattern,
            rate,
            tracks,
            timecode: Some(Timecode { start: 10 * 3600 * 25, base: 25, drop: false }),
            name: "a title".into(),
            company: "Pounce".into(),
            product: "Pounce".into(),
            version: "0.0.0".into(),
            product_uid: [7; 16],
            when: (2026, 12, 13, 10, 0, 0),
            seed: [3; 16],
            as11: None,
            wrapping: if clip { Wrapping::Clip } else { Wrapping::Frame },
            package_id: None,
            header_only: false,
            extra: vec![],
            subs: vec![],
            interop: false,
            layout,
        };
        let mut w = Writer::create(path, d).unwrap();
        let mut at = 0u64;
        for n in 0..frames {
            let y = vec![(32 + n * 5 % 200) as u8; 256 * 144];
            let c = vec![128u8; 256 * 144];
            let p = e.encode(&pn_vc3::Picture { luma: &y, luma_stride: 256, chroma: &c, chroma_stride: 256, words: false }, 1).unwrap();
            if clip {
                w.append(&p, 1).unwrap();
                continue;
            }
            let k = samples(rate, 48000, n);
            let s: Vec<u8> = (at * 2..(at + k) * 2).flat_map(|v| (v as u32 * 7).to_le_bytes()[..3].to_vec()).collect();
            at += k;
            w.frame(&[&p, &s]).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn cut_what_pounce_writes() {
        let Some(d) = Dir::new("written") else { return };
        // the essence in partitions of 7 edit units, each followed by a partition of its index alone
        let src = d.at("imf.mxf");
        written(&src, crate::Pattern::Op1a, crate::Layout::Imf { spacing: 7 }, true, 40);
        assert_eq!(cuttable(&src).unwrap().unwrap().units, 40);
        let part = d.at("imf-part.mxf");
        cut(&src, &part, 9..23, &mut quiet).unwrap();
        same_part(&src, &part, 9, 14, true);
        assert_eq!(timecode(&part), (10 * 3600 * 25 + 9, false));
        assert_eq!(probe(&part).0, 14);
        // one clip with an entry for every picture
        let src = d.at("atom.mxf");
        written(&src, crate::Pattern::Atom, crate::Layout::Plain, false, 30);
        let part = d.at("atom-part.mxf");
        cut(&src, &part, 5..12, &mut quiet).unwrap();
        same_part(&src, &part, 5, 7, false);
        assert_eq!(timecode(&part), (10 * 3600 * 25 + 5, false));
        assert_eq!(probe(&part).0, 7);
    }
}
