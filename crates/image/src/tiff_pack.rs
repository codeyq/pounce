//! TIFF files that the system wrote without compression, compressed afterwards: LZW with the horizontal predictor, strip by strip on several threads. Every other
//! entry and directory of the file (its profile, EXIF, GPS, IPTC, XMP) is kept as it was, byte for byte.
//!
//! Written from the TIFF 6.0 specification (Adobe, 1992): the file and its directories, section 2; LZW, section 13; the predictor, section 14. The system's own LZW has
//! no predictor, and its 16-bit files are larger than the same without compression.

/// Compression (259): none, LZW.
const NONE: u16 = 1;
const LZW: u16 = 5;
/// Predictor (317): horizontal differencing.
const HORIZONTAL: u16 = 2;
const WIDTH: u16 = 256;
const LENGTH: u16 = 257;
const BITS: u16 = 258;
const COMPRESSION: u16 = 259;
const FILL: u16 = 266;
const STRIP_AT: u16 = 273;
const SAMPLES: u16 = 277;
const ROWS: u16 = 278;
const STRIP_LEN: u16 = 279;
const PLANAR: u16 = 284;
const PREDICTOR: u16 = 317;
const FORMAT: u16 = 339;
/// Directories that an entry points to: EXIF, GPS, interoperability.
const DIRS: [u16; 3] = [34665, 34853, 40965];
/// Entries whose values are places in the file that are not known here (free space, tiles, sub-images, JPEG of TIFF 6.0, the private data of DNG): such a file is
/// left as it is.
const PLACES: [u16; 10] = [288, 289, 322, 323, 324, 325, 330, 513, 514, 50740];
/// Directories of one file that are looked at, entries of one directory.
const MOST_DIRS: usize = 16;
const MOST_ENTRIES: usize = 4096;
/// Field types: their sizes (section 2, and TIFF technical note 1 for IFD).
fn size(kind: u16) -> Option<usize> {
    Some(match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}
#[derive(Clone, Copy)]
struct Order(bool);
impl Order {
    fn u16(self, b: &[u8]) -> u16 {
        let b = [b[0], b[1]];
        if self.0 { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) }
    }
    fn u32(self, b: &[u8]) -> u32 {
        let b = [b[0], b[1], b[2], b[3]];
        if self.0 { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) }
    }
    fn put16(self, v: u16) -> [u8; 2] {
        if self.0 { v.to_be_bytes() } else { v.to_le_bytes() }
    }
    fn put32(self, v: u32) -> [u8; 4] {
        if self.0 { v.to_be_bytes() } else { v.to_le_bytes() }
    }
}
/// An entry with its values as they stand in the file, or the directory that it points to.
struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    data: Vec<u8>,
    dir: Option<Vec<Entry>>,
}
/// `seen`: directories read so far.
fn dir(file: &[u8], o: Order, at: usize, seen: &mut usize) -> Option<(Vec<Entry>, u32)> {
    *seen += 1;
    if *seen > MOST_DIRS {
        return None;
    }
    let n = o.u16(file.get(at..at + 2)?) as usize;
    if n == 0 || n > MOST_ENTRIES {
        return None;
    }
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let e = file.get(at + 2 + i * 12..at + 14 + i * 12)?;
        let (tag, kind, count) = (o.u16(&e[0..]), o.u16(&e[2..]), o.u32(&e[4..]));
        if PLACES.contains(&tag) {
            return None;
        }
        let len = size(kind)?.checked_mul(count as usize)?;
        let data = if len <= 4 { e[8..8 + len].to_vec() } else { file.get(o.u32(&e[8..]) as usize..)?.get(..len)?.to_vec() };
        let points = DIRS.contains(&tag);
        // (a directory that is not known to be one is a place that is not known)
        if kind == 13 && !points {
            return None;
        }
        let dir = if points {
            if count != 1 || !matches!(kind, 4 | 13) {
                return None;
            }
            let (d, next) = dir(file, o, o.u32(&data) as usize, seen)?;
            if next != 0 {
                return None;
            }
            Some(d)
        } else {
            None
        };
        v.push(Entry { tag, kind, count, data, dir });
    }
    let next = o.u32(file.get(at + 2 + n * 12..at + 6 + n * 12)?);
    Some((v, next))
}
/// The numbers of an entry of SHORT or LONG values.
fn numbers(e: &Entry, o: Order) -> Option<Vec<u32>> {
    match e.kind {
        3 => Some(e.data.chunks_exact(2).map(|b| o.u16(b) as u32).collect()),
        4 => Some(e.data.chunks_exact(4).map(|b| o.u32(b)).collect()),
        _ => None,
    }
}
/// The picture as the first directory says it: strips of chunky samples of 8 or 16 bits, without compression.
struct Picture {
    w: usize,
    samples: usize,
    bytes: usize,
    strips: Vec<(usize, usize)>,
}
fn picture(d: &[Entry], o: Order, file: &[u8]) -> Option<Picture> {
    let get = |tag: u16| d.iter().find(|e| e.tag == tag);
    let one = |tag: u16| get(tag).and_then(|e| numbers(e, o)).filter(|v| v.len() == 1).map(|v| v[0]);
    let (w, h) = (one(WIDTH)? as usize, one(LENGTH)? as usize);
    let samples = get(SAMPLES).map_or(Some(1), |_| one(SAMPLES))? as usize;
    let bits = numbers(get(BITS)?, o)?;
    if w == 0 || h == 0 || !(1..=8).contains(&samples) || bits.len() != samples || !bits.iter().all(|b| *b == bits[0]) || !matches!(bits[0], 8 | 16) {
        return None;
    }
    let all = |tag: u16, want: u32| get(tag).is_none_or(|e| numbers(e, o).is_some_and(|v| v.iter().all(|x| *x == want)));
    // unsigned numbers in one plane, the first bit of a byte first, not compressed, nothing predicted yet
    if one(COMPRESSION)? != NONE as u32 || !all(PLANAR, 1) || !all(FILL, 1) || !all(FORMAT, 1) || !all(PREDICTOR, 1) {
        return None;
    }
    let bytes = bits[0] as usize / 8;
    let rows = get(ROWS).map_or(Some(u32::MAX), |_| one(ROWS))?.max(1) as usize;
    let (at, len) = (numbers(get(STRIP_AT)?, o)?, numbers(get(STRIP_LEN)?, o)?);
    let n = h.div_ceil(rows.min(h));
    let row = w.checked_mul(samples * bytes)?;
    if at.len() != n || len.len() != n {
        return None;
    }
    let mut strips = Vec::with_capacity(n);
    for (k, (a, l)) in at.iter().zip(&len).enumerate() {
        let (a, l) = (*a as usize, *l as usize);
        let want = row.checked_mul(rows.min(h - k * rows.min(h)))?;
        if l != want || file.len() < a.checked_add(l)? {
            return None;
        }
        strips.push((a, l));
    }
    Some(Picture { w, samples, bytes, strips })
}
/// LZW of section 13: codes of 9 to 12 bits, the highest bit first; each strip begins with a Clear code and ends with EndOfInformation.
pub fn lzw(data: &[u8], out: &mut Vec<u8>) {
    const CLEAR: u32 = 256;
    const END: u32 = 257;
    const FIRST: u32 = 258;
    /// The table is begun anew before a code would need 13 bits.
    const FULL: u32 = 4094;
    /// Strings of the table: open addressing by prefix code and byte, told apart from those of an earlier table by a generation.
    const SLOTS: usize = 1 << 14;
    struct Table {
        keys: Vec<u32>,
        codes: Vec<u16>,
        generation: u32,
    }
    impl Table {
        fn clear(&mut self) {
            self.generation += 1;
            if self.generation == 1 << 12 {
                self.keys.iter_mut().for_each(|k| *k = 0);
                self.generation = 1;
            }
        }
        #[inline]
        fn slot(key: u32) -> usize {
            (key.wrapping_mul(0x9e37_79b1) >> (32 - 14)) as usize
        }
        /// The code of a string, or the place where it goes.
        #[inline]
        fn find(&self, key: u32) -> Result<u32, usize> {
            let want = self.generation << 20 | key;
            let mut i = Table::slot(key);
            loop {
                let k = self.keys[i];
                if k == want {
                    return Ok(self.codes[i] as u32);
                }
                if k >> 20 != self.generation {
                    return Err(i);
                }
                i = (i + 1) & (SLOTS - 1)
            }
        }
    }
    struct Bits<'a> {
        out: &'a mut Vec<u8>,
        acc: u64,
        n: u32,
    }
    impl Bits<'_> {
        #[inline]
        fn put(&mut self, code: u32, width: u32) {
            self.acc = self.acc << width | code as u64;
            self.n += width;
            if self.n >= 32 {
                self.n -= 32;
                self.out.extend_from_slice(&((self.acc >> self.n) as u32).to_be_bytes());
            }
        }
        fn end(self) {
            let mut n = self.n;
            while n >= 8 {
                n -= 8;
                self.out.push((self.acc >> n) as u8)
            }
            if n > 0 {
                self.out.push((self.acc << (8 - n)) as u8)
            }
        }
    }
    let mut bits = Bits { out, acc: 0, n: 0 };
    bits.put(CLEAR, 9);
    let Some((&first, rest)) = data.split_first() else {
        bits.put(END, 9);
        return bits.end();
    };
    let mut t = Table { keys: vec![0; SLOTS], codes: vec![0; SLOTS], generation: 1 };
    let (mut width, mut next, mut w) = (9u32, FIRST, first as u32);
    for &k in rest {
        let key = w << 8 | k as u32;
        match t.find(key) {
            Ok(c) => w = c,
            Err(i) => {
                bits.put(w, width);
                t.keys[i] = t.generation << 20 | key;
                t.codes[i] = next as u16;
                next += 1;
                // whoever reads adds each string one code later, and takes the wider codes one code earlier than it would need them
                if next == FULL {
                    bits.put(CLEAR, width);
                    t.clear();
                    (width, next) = (9, FIRST);
                } else if next == 1 << width {
                    width += 1
                }
                w = k as u32
            }
        }
    }
    bits.put(w, width);
    // (the reader adds a string for the last code too, and may then read the end in wider codes)
    if next + 1 == 1 << width && width < 12 {
        width += 1
    }
    bits.put(END, width);
    bits.end()
}
/// Horizontal differencing of section 14: each sample less the one of the pixel before it, of rows of `w` pixels of `samples` samples of `bytes` bytes, in the byte
/// order of the file.
fn predict(from: &[u8], to: &mut Vec<u8>, w: usize, samples: usize, bytes: usize, o: Order) {
    to.clear();
    to.resize(from.len(), 0);
    let row = w * samples * bytes;
    for (f, t) in from.chunks_exact(row).zip(to.chunks_exact_mut(row)) {
        if bytes == 1 {
            t[..samples].copy_from_slice(&f[..samples]);
            for i in samples..row {
                t[i] = f[i].wrapping_sub(f[i - samples])
            }
            continue;
        }
        let k = samples * 2;
        t[..k].copy_from_slice(&f[..k]);
        let (fv, tv) = (f.as_chunks::<2>().0, t.as_chunks_mut::<2>().0);
        if o.0 {
            for i in samples..fv.len() {
                tv[i] = u16::from_be_bytes(fv[i]).wrapping_sub(u16::from_be_bytes(fv[i - samples])).to_be_bytes()
            }
        } else {
            for i in samples..fv.len() {
                tv[i] = u16::from_le_bytes(fv[i]).wrapping_sub(u16::from_le_bytes(fv[i - samples])).to_le_bytes()
            }
        }
    }
}
/// Threads that compress at most.
const THREADS: usize = 8;
/// One strip in so many is compressed first: where those are not smaller by a thirtieth, the file is left without compression. (Photographs of 16 bits have noise
/// in their lowest bits that leaves LZW nothing to find: their files of 2026-12 were 0.95 to 1.0 of what they are without; drawings and pictures of 8 bits are smaller.)
const SAMPLE: usize = 16;
/// The same file with its strips compressed by LZW with the horizontal predictor. None: it is not a file of one picture in strips without compression of 8 or 16 bits
/// a sample that is understood here, or it would not be smaller.
pub fn lzw_predicted(file: &[u8]) -> Option<Vec<u8>> {
    let (mut v, n) = lzw_predicted_in(file, |n| Some(vec![0; n]))?;
    v.truncate(n);
    Some(v)
}
/// Bytes that are compressed at a time: what that becomes goes into its place in the file, and is not held for all of it. (Files of tests are small.)
const ROUND: usize = if cfg!(test) { 20_000 } else { 32 << 20 };
/// The same into memory of the caller's, who is asked for as much as it can take at the most; and how much of it it took.
pub fn lzw_predicted_in<B: std::ops::DerefMut<Target = [u8]>>(file: &[u8], room: impl FnOnce(usize) -> Option<B>) -> Option<(B, usize)> {
    let o = match file.get(..4)? {
        b"II\x2a\0" => Order(false),
        b"MM\0\x2a" => Order(true),
        _ => return None,
    };
    let (mut d, next) = dir(file, o, o.u32(file.get(4..8)?) as usize, &mut 0)?;
    if next != 0 {
        return None;
    }
    let p = picture(&d, o, file)?;
    // strips compressed on several threads, each thread a run of them
    let compress = |strips: &[(usize, usize)]| -> Vec<(Vec<u8>, Vec<usize>)> {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(THREADS).min(strips.len()).max(1);
        let each = strips.len().div_ceil(threads).max(1);
        std::thread::scope(|s| {
            let all: Vec<_> = strips.chunks(each).map(|run| {
                let p = &p;
                s.spawn(move || {
                    let (mut out, mut ends, mut scratch) = (Vec::new(), Vec::with_capacity(run.len()), Vec::new());
                    for &(a, l) in run {
                        predict(&file[a..a + l], &mut scratch, p.w, p.samples, p.bytes, o);
                        lzw(&scratch, &mut out);
                        // (each strip begins on a word)
                        if out.len() % 2 == 1 {
                            out.push(0)
                        }
                        ends.push(out.len())
                    }
                    (out, ends)
                })
            }).collect();
            all.into_iter().map(|t| t.join().unwrap_or_default()).collect()
        })
    };
    // first one strip in so many, from all over the picture
    if p.strips.len() >= 2 * SAMPLE {
        let some: Vec<(usize, usize)> = p.strips.iter().step_by(SAMPLE).copied().collect();
        let packed: usize = compress(&some).iter().map(|x| x.0.len()).sum();
        if packed * 30 > some.iter().map(|s| s.1).sum::<usize>() * 29 {
            return None;
        }
    }
    let plain: usize = p.strips.iter().map(|s| s.1).sum();
    // what the first directory says of them now (where they are and how long they are is not known yet)
    let long = |v: &[u32]| v.iter().flat_map(|x| o.put32(*x)).collect::<Vec<u8>>();
    let n = p.strips.len();
    for e in d.iter_mut() {
        match e.tag {
            COMPRESSION => (e.kind, e.count, e.data) = (3, 1, o.put16(LZW).to_vec()),
            STRIP_LEN | STRIP_AT => (e.kind, e.count, e.data) = (4, n as u32, vec![0; n * 4]),
            _ => {}
        }
    }
    if !d.iter().any(|e| e.tag == PREDICTOR) {
        let at = d.partition_point(|e| e.tag < PREDICTOR);
        d.insert(at, Entry { tag: PREDICTOR, kind: 3, count: 1, data: o.put16(HORIZONTAL).to_vec(), dir: None });
    } else if let Some(e) = d.iter_mut().find(|e| e.tag == PREDICTOR) {
        (e.kind, e.count, e.data) = (3, 1, o.put16(HORIZONTAL).to_vec())
    }
    // the header, the directories with their values, then the strips
    let begin = |d: &[Entry]| {
        let mut out = file[..4].to_vec();
        out.extend_from_slice(&o.put32(8));
        write(&mut out, d, o);
        out
    };
    let first = begin(&d).len();
    let mut out = room(first + plain)?;
    let (mut end, mut place, mut lens) = (first, Vec::with_capacity(n), Vec::with_capacity(n));
    let mut rest = &p.strips[..];
    while !rest.is_empty() {
        let mut held = 0;
        let k = rest.iter().take_while(|s| { let fits = held < ROUND; held += s.1; fits }).count();
        let (now, later) = rest.split_at(k);
        rest = later;
        let parts = compress(now);
        if parts.iter().map(|x| x.1.len()).sum::<usize>() != now.len() {
            return None;
        }
        for (buf, ends) in &parts {
            let mut from = 0;
            for &e in ends {
                place.push(u32::try_from(end + from).ok()?);
                lens.push((e - from) as u32);
                from = e
            }
            // (it is not smaller)
            out.get_mut(end..end + buf.len())?.copy_from_slice(buf);
            end += buf.len()
        }
    }
    u32::try_from(end).ok()?;
    if end - first >= plain {
        return None;
    }
    for e in d.iter_mut() {
        match e.tag {
            STRIP_LEN => e.data = long(&lens),
            STRIP_AT => e.data = long(&place),
            _ => {}
        }
    }
    let begun = begin(&d);
    debug_assert_eq!(begun.len(), first);
    out[..first].copy_from_slice(&begun);
    Some((out, end))
}
/// Writes a directory where `out` ends, its values after it, then the directories that it points to.
fn write(out: &mut Vec<u8>, d: &[Entry], o: Order) {
    let start = out.len();
    out.extend_from_slice(&o.put16(d.len() as u16));
    out.resize(start + 2 + d.len() * 12 + 4, 0);
    let mut later = vec![];
    for (i, e) in d.iter().enumerate() {
        let at = start + 2 + i * 12;
        out[at..at + 2].copy_from_slice(&o.put16(e.tag));
        out[at + 2..at + 4].copy_from_slice(&o.put16(e.kind));
        out[at + 4..at + 8].copy_from_slice(&o.put32(e.count));
        if e.dir.is_some() {
            later.push((at + 8, i))
        } else if e.data.len() <= 4 {
            out[at + 8..at + 8 + e.data.len()].copy_from_slice(&e.data)
        } else {
            // (values begin on a word)
            if out.len() % 2 == 1 {
                out.push(0)
            }
            let v = out.len();
            out[at + 8..at + 12].copy_from_slice(&o.put32(v as u32));
            out.extend_from_slice(&e.data)
        }
    }
    for (at, i) in later {
        if out.len() % 2 == 1 {
            out.push(0)
        }
        let v = out.len() as u32;
        out[at..at + 4].copy_from_slice(&o.put32(v));
        write(out, d[i].dir.as_deref().unwrap_or_default(), o)
    }
    if out.len() % 2 == 1 {
        out.push(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// LZW read back as section 13 says a reader does it (the system's reader is asked in `pn-media`'s tests).
    fn unlzw(d: &[u8]) -> Vec<u8> {
        let (mut at, mut out) = (0usize, vec![]);
        let mut code = |width: u32| -> u32 {
            let mut v = 0;
            for _ in 0..width {
                v = v << 1 | (d[at / 8] >> (7 - at % 8)) as u32 & 1;
                at += 1
            }
            v
        };
        let mut table: Vec<Vec<u8>> = vec![];
        let (mut width, mut old): (u32, Option<u32>) = (9, None);
        loop {
            let c = code(width);
            if c == 257 {
                return out;
            }
            if c == 256 {
                table = (0..=255u8).map(|b| vec![b]).chain([vec![], vec![]]).collect();
                (width, old) = (9, None);
                continue;
            }
            let s = match (old, (c as usize) < table.len()) {
                (_, true) => table[c as usize].clone(),
                (Some(o), false) => {
                    let mut s = table[o as usize].clone();
                    s.push(s[0]);
                    s
                }
                (None, false) => panic!("code {c} before any string"),
            };
            out.extend_from_slice(&s);
            if let Some(o) = old {
                let mut n = table[o as usize].clone();
                n.push(s[0]);
                table.push(n);
            }
            if table.len() + 1 >= 1 << width && width < 12 {
                width += 1
            }
            old = Some(c)
        }
    }
    fn noise(n: usize, seed: u64) -> Vec<u8> {
        let mut x = seed;
        (0..n).map(|_| { x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(0x14057b7ef767814f); (x >> 37) as u8 }).collect()
    }
    #[test]
    fn what_is_compressed_is_read_back() {
        let mut cases: Vec<Vec<u8>> = vec![vec![], vec![7], vec![1, 1], b"TOBEORNOTTOBEORTOBEORNOT#".to_vec(), vec![0; 100_000]];
        // past each width, and tables that are full many times
        for n in [253, 254, 255, 256, 257, 510, 511, 512, 513, 1022, 1023, 1024, 2046, 2047, 2048, 3836, 3837, 4093, 4094, 4095, 20_000, 300_000] {
            cases.push(noise(n, n as u64));
            cases.push((0..n).map(|i| (i / 7 % 13) as u8 ^ (i / 1000) as u8).collect());
        }
        for c in &cases {
            let mut out = vec![];
            lzw(c, &mut out);
            assert_eq!(&unlzw(&out), c, "{} bytes", c.len());
        }
    }
    /// A small file as the system writes one: a strip of rows, a profile, EXIF in a directory of its own, and XMP.
    fn file(w: usize, h: usize, rows: usize, big: bool, px: &dyn Fn(usize) -> u16) -> Vec<u8> {
        let o = Order(big);
        let row = w * 6;
        let n = h.div_ceil(rows);
        let mut f = if big { b"MM\0\x2a".to_vec() } else { b"II\x2a\0".to_vec() };
        f.extend(o.put32(0));
        // EXIF first, as the system has it
        let exif = f.len();
        f.extend(o.put16(2));
        f.extend([&o.put16(33434)[..], &o.put16(5), &o.put32(1), &o.put32(0)].concat());
        f.extend([&o.put16(42036)[..], &o.put16(2), &o.put32(4), b"35mm"].concat());
        f.extend(o.put32(0));
        let rational = f.len();
        f.extend([o.put32(1), o.put32(60)].concat());
        f[exif + 2 + 8..exif + 2 + 12].copy_from_slice(&o.put32(rational as u32));
        let data = f.len();
        f.extend((0..w * h * 3).flat_map(|i| o.put16(px(i))));
        let (profile, said) = (&b"a profile of the colours"[..], &b"<x:xmpmeta>keywords</x:xmpmeta>"[..]);
        let icc = f.len();
        f.extend(profile);
        let xmp = f.len();
        f.extend(said);
        if f.len() % 2 == 1 {
            f.push(0)
        }
        let at_list = f.len();
        f.extend((0..n).flat_map(|k| o.put32((data + k * rows * row) as u32)));
        let len_list = f.len();
        f.extend((0..n).flat_map(|k| o.put32((rows.min(h - k * rows) * row) as u32)));
        let bits = f.len();
        f.extend([o.put16(16), o.put16(16), o.put16(16)].concat());
        let ifd = f.len();
        f[4..8].copy_from_slice(&o.put32(ifd as u32));
        let one = |p: &[u8], v: u32, kind: u16| -> Vec<u8> { if kind == 3 { [p, &o.put16(v as u16), &[0, 0]].concat() } else { [p, &o.put32(v)].concat() } };
        let entries: Vec<(u16, u16, u32, u32)> = vec![
            (WIDTH, 3, 1, w as u32),
            (LENGTH, 3, 1, h as u32),
            (BITS, 3, 3, bits as u32),
            (COMPRESSION, 3, 1, 1),
            (262, 3, 1, 2),
            (STRIP_AT, 4, n as u32, if n == 1 { data as u32 } else { at_list as u32 }),
            (SAMPLES, 3, 1, 3),
            (ROWS, 3, 1, rows as u32),
            (STRIP_LEN, 4, n as u32, if n == 1 { (h * row) as u32 } else { len_list as u32 }),
            (700, 1, said.len() as u32, xmp as u32),
            (34665, 4, 1, exif as u32),
            (34675, 7, profile.len() as u32, icc as u32),
        ];
        f.extend(o.put16(entries.len() as u16));
        for (tag, kind, count, v) in entries {
            let head = [o.put16(tag), o.put16(kind)].concat();
            f.extend([&head[..], &o.put32(count)].concat());
            f.extend(one(&[], v, if count == 1 { kind } else { 4 }));
        }
        f.extend(o.put32(0));
        f
    }
    /// Reads a file of `file` back: its picture, and its values but those of the strips.
    fn read(f: &[u8]) -> (Vec<u8>, Vec<(u16, u16, u32, Vec<u8>)>) {
        let o = Order(&f[..2] == b"MM");
        let (d, next) = dir(f, o, o.u32(&f[4..]) as usize, &mut 0).unwrap();
        assert_eq!(next, 0);
        let get = |t: u16| numbers(d.iter().find(|e| e.tag == t).unwrap(), o).unwrap();
        let (w, rows) = (get(WIDTH)[0] as usize, get(ROWS)[0] as usize);
        let lzw = get(COMPRESSION)[0] == LZW as u32;
        let mut px = vec![];
        for (a, l) in get(STRIP_AT).into_iter().zip(get(STRIP_LEN)) {
            let s = &f[a as usize..(a + l) as usize];
            if !lzw {
                px.extend_from_slice(s);
                continue;
            }
            assert_eq!(get(PREDICTOR), [2]);
            let mut b = unlzw(s);
            assert_eq!(b.len() % (w * 6), 0);
            assert!(b.len() / (w * 6) <= rows);
            for r in b.chunks_exact_mut(w * 6) {
                for i in 3..w * 3 {
                    let v = o.u16(&r[i * 2..]).wrapping_add(o.u16(&r[i * 2 - 6..]));
                    r[i * 2..i * 2 + 2].copy_from_slice(&o.put16(v))
                }
            }
            px.extend(b)
        }
        let mut vals = vec![];
        let mut all: Vec<&Entry> = d.iter().collect();
        while let Some(e) = all.pop() {
            if let Some(sub) = &e.dir {
                all.extend(sub.iter())
            } else if ![STRIP_AT, STRIP_LEN, COMPRESSION, PREDICTOR].contains(&e.tag) {
                vals.push((e.tag, e.kind, e.count, e.data.clone()))
            }
        }
        vals.sort();
        (px, vals)
    }
    /// The same picture and every value of the file as it was; smaller; with the predictor; in both byte orders, of one strip and of many.
    #[test]
    fn the_same_file_smaller() {
        for (big, rows, w, h) in [(true, 3, 101, 40), (false, 3, 101, 40), (true, 1000, 64, 9), (false, 7, 2000, 30)] {
            // a smooth picture with some noise in the lowest bits, as photographs are
            let n = noise(w * h * 3, 9);
            let px = |i: usize| ((i % (w * 3)) * 300 + (i / (w * 3)) * 500) as u16 ^ (n[i] & 15) as u16;
            let f = file(w, h, rows, big, &px);
            let packed = lzw_predicted(&f).expect("compressed");
            assert!(packed.len() < f.len() * 3 / 4, "{} of {}", packed.len(), f.len());
            let ((a, va), (b, vb)) = (read(&f), read(&packed));
            assert!(a == b, "{big} {rows}: another picture");
            assert_eq!(va, vb);
            assert!(va.iter().any(|v| v.0 == 34675) && va.iter().any(|v| v.0 == 42036) && va.iter().any(|v| v.0 == 700));
            // nothing more is done to what is done
            assert!(lzw_predicted(&packed).is_none());
        }
    }
    /// What would not be smaller, and what is not understood, is left as it is.
    #[test]
    fn what_is_left_as_it_is() {
        let n = noise(64 * 20 * 6, 3);
        let f = file(64, 20, 4, false, &|i| u16::from_le_bytes([n[i * 2], n[i * 2 + 1]]));
        assert!(lzw_predicted(&f).is_none(), "noise is not smaller");
        // a picture of many strips with noise in its lowest ten bits, as photographs of 16 bits have: a part of it says so
        let n = noise(96 * 200 * 3 * 2, 5);
        let at = |i: usize, bits: u32| ((i % 288) * 150 + i / 288 * 40) as u16 / 2 + (u16::from_le_bytes([n[i * 2], n[i * 2 + 1]]) >> (16 - bits));
        let f = file(96, 200, 3, true, &|i| at(i, 10));
        assert!(lzw_predicted(&f).is_none(), "the noise of a photograph");
        let f = file(96, 200, 3, true, &|i| at(i, 2));
        assert!(lzw_predicted(&f).is_some(), "a quiet one");
        let f = file(64, 20, 4, true, &|i| (i * 3) as u16);
        assert!(lzw_predicted(&f).is_some());
        for cut in [3, 8, 40, f.len() - 3] {
            assert!(lzw_predicted(&f[..cut]).is_none(), "{cut}")
        }
        // tiles
        let mut t = f.clone();
        let o = Order(true);
        let at = o.u32(&t[4..]) as usize;
        t[at + 2 + 12..at + 2 + 14].copy_from_slice(&o.put16(322));
        assert!(lzw_predicted(&t).is_none());
        // another directory after it
        let mut t = f.clone();
        let end = at + 2 + 12 * 12;
        t[end..end + 4].copy_from_slice(&o.put32(8));
        assert!(lzw_predicted(&t).is_none());
        let mut x = 0x9e3779b97f4a7c15u64;
        for _ in 0..3000 {
            let mut d = f.clone();
            for _ in 0..1 + x % 4 {
                x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(0x14057b7ef767814f);
                let i = at + (x >> 33) as usize % (d.len() - at);
                d[i] = (x >> 17) as u8;
            }
            let _ = lzw_predicted(&d);
        }
    }
}
