//! Pictures in the place of others inside a movie whose pictures stand alone (out-patch): nothing else of the file is made again. The file is a clone of the one
//! that was there; the new pictures lie behind everything, a new movie header behind them says where, and what they replace is wiped. Safe code.
use pn_base::*;
use pn_demux::{Container, Kind, Sample};
use std::path::{Path, PathBuf};

/// Movie headers that are read, at most.
const HEADER: u64 = 512 << 20;

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}
/// Boxes inside of some bytes: (kind, begin of the box, begin of its body, end).
fn boxes(b: &[u8]) -> Result<Vec<([u8; 4], usize, usize, usize)>> {
    let (mut out, mut at) = (vec![], 0);
    while at + 8 <= b.len() {
        let kind: [u8; 4] = b[at + 4..at + 8].try_into()?;
        let (head, size) = match be32(b, at) {
            Some(1) => (16, usize::try_from(be64(b, at + 8).context("a box is cut off")?)?),
            Some(0) => (8, b.len() - at),
            Some(n) => (8, n as usize),
            None => bail!("a box is cut off"),
        };
        ensure!(size >= head && at.checked_add(size).is_some_and(|e| e <= b.len()), "a box of the movie header is damaged");
        out.push((kind, at, at + head, at + size));
        at += size;
    }
    Ok(out)
}
fn one<'a>(b: &'a [u8], kind: &[u8; 4]) -> Result<Option<&'a [u8]>> {
    Ok(boxes(b)?.into_iter().find(|x| x.0 == *kind).map(|x| &b[x.2..x.3]))
}
fn path<'a>(b: &'a [u8], kinds: &[&[u8; 4]]) -> Result<&'a [u8]> {
    let mut at = b;
    for k in kinds {
        at = one(at, k)?.with_context(|| format!("the movie header has no {}", String::from_utf8_lossy(*k)))?;
    }
    Ok(at)
}
/// The body of a box made anew: children of `kind` through `f` (None: as it is).
fn rebuilt(b: &[u8], f: &mut dyn FnMut(&[u8; 4], &[u8]) -> Result<Option<Vec<u8>>>) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(b.len() + 64);
    let mut end = 0;
    for (kind, from, body, to) in boxes(b)? {
        match f(&kind, &b[body..to])? {
            None => out.extend(&b[from..to]),
            Some(x) => {
                // (an empty body takes the box away)
                if !x.is_empty() {
                    out.extend((u32::try_from(x.len() + 8)?).to_be_bytes());
                    out.extend(kind);
                    out.extend(x);
                }
            }
        }
        end = to;
    }
    // (what is behind the last box: QuickTime ends lists with four zeros)
    out.extend(&b[end..]);
    Ok(out)
}
/// Which sample entry every sample is of, from 1.
fn descriptions(stbl: &[u8], n: usize) -> Result<Vec<u32>> {
    let stsc = path(stbl, &[b"stsc"])?;
    let chunks = match (one(stbl, b"stco")?, one(stbl, b"co64")?) {
        (Some(b), _) | (_, Some(b)) => be32(b, 4).context("a table is cut off")? as usize,
        _ => bail!("the movie has no table of its pictures"),
    };
    let runs = be32(stsc, 4).context("a table is cut off")? as usize;
    ensure!(stsc.len() >= 8 + runs * 12, "a table is cut off");
    let at = |i: usize| -> (usize, usize, u32) { (be32(stsc, 8 + i * 12).unwrap_or(0) as usize, be32(stsc, 12 + i * 12).unwrap_or(0) as usize, be32(stsc, 16 + i * 12).unwrap_or(1)) };
    let mut out = Vec::with_capacity(n);
    for i in 0..runs {
        let (first, per, of) = at(i);
        let until = if i + 1 < runs { at(i + 1).0 } else { chunks + 1 };
        let k = until.saturating_sub(first).saturating_mul(per).min(n - out.len());
        out.extend(std::iter::repeat_n(of, k));
    }
    ensure!(out.len() == n, "the tables of the movie do not agree");
    Ok(out)
}
/// What a ProRes picture says of itself that has to agree: size, sampling and scanning, colours, alpha (SMPTE RDD 36, 6.1.1: frame_header).
fn said(d: &[u8]) -> Option<([u8; 4], u8, [u8; 3], u8)> {
    if d.get(4..8)? != b"icpf" {
        return None;
    }
    let h = d.get(8..28)?;
    Some((h[8..12].try_into().ok()?, h[12] & 0xfc, [h[14], h[15], h[16]], h[17] & 0x0f))
}
struct Pictures {
    c: Container,
    track: usize,
}
impl Pictures {
    fn open(f: &Path) -> Result<Pictures> {
        let c = pn_demux::open(f)?;
        let track = c.tracks.iter().position(|t| t.kind == Kind::Video).with_context(|| format!("{} has no pictures", f.display()))?;
        Ok(Pictures { c, track })
    }
    fn t(&self) -> &pn_demux::Track {
        &self.c.tracks[self.track]
    }
    fn samples(&self) -> &[Sample] {
        &self.t().samples
    }
    fn read(&self, i: usize) -> Result<Vec<u8>> {
        let s = &self.samples()[i];
        self.c.reader.read_vec(s.offset, s.size as usize)
    }
}
/// Why pictures cannot be put into a movie; None: they can. (`with`: the movie of the new ones, when it is there.)
pub fn problem(master: &Path) -> Option<String> {
    check(master).err().map(|e| format!("{e:#}"))
}
fn check(master: &Path) -> Result<Pictures> {
    let m = Pictures::open(master)?;
    let t = m.t();
    ensure!(matches!(m.c.format.as_str(), "mov" | "mp4"), "{} is no MOV or MP4 ({})", master.display(), m.c.format);
    ensure!(!t.samples.is_empty(), "{} has no pictures", master.display());
    ensure!(t.samples.iter().all(|s| s.sync) && t.codec != "av1" && t.codec != "vp9", "the pictures of {} need one another: only a movie whose pictures stand alone (ProRes, or all intra) takes others in their place", master.display());
    Ok(m)
}
/// How many pictures a movie has that can be patched, and the number that its timecode begins with.
pub fn facts(master: &Path) -> Result<(usize, Option<i64>)> {
    let m = check(master)?;
    Ok((m.samples().len(), m.c.tracks.iter().find_map(|t| t.timecode).map(|t| t.0)))
}
/// Puts the pictures of `piece` into `master` from its picture `first` on. Returns the bytes of the file and the name that it got.
pub fn patch(master: &Path, piece: &Path, first: usize, taken: Taken) -> Result<(u64, PathBuf)> {
    patch_to(master, piece, first, master, taken)
}
/// The same into a file of its own; the master stays as it is.
pub fn patch_to(master: &Path, piece: &Path, first: usize, to: &Path, taken: Taken) -> Result<(u64, PathBuf)> {
    let (m, p) = (check(master)?, Pictures::open(piece)?);
    let (n, k) = (m.samples().len(), p.samples().len());
    ensure!(k > 0 && first.checked_add(k).is_some_and(|e| e <= n), "pictures {first} to {} do not lie in {}, which has {n}", first + k, master.display());
    ensure!(p.samples().iter().all(|s| s.sync), "the new pictures need one another");
    let (a, b) = (m.t(), p.t());
    ensure!(a.fourcc == b.fourcc, "{} holds {}, the new pictures are {}", master.display(), String::from_utf8_lossy(&a.fourcc), String::from_utf8_lossy(&b.fourcc));
    let (x, y) = (a.video.as_ref().context("no picture")?, b.video.as_ref().context("no picture")?);
    ensure!((x.coded_w, x.coded_h) == (y.coded_w, y.coded_h), "{} has {} × {} pixels, the new pictures {} × {}", master.display(), x.coded_w, x.coded_h, y.coded_w, y.coded_h);
    // every picture says what it is: those that come in have to say the same
    let prores = said(&m.read(first)?);
    if let Some(of) = &prores {
        for i in 0..k {
            ensure!(said(&p.read(i)?).as_ref() == Some(of), "the new pictures have another sampling, scanning, colour or alpha than those of {}", master.display());
        }
    } else {
        ensure!((x.tags.primaries, x.tags.transfer, x.tags.matrix, x.bit_depth, x.chroma) == (y.tags.primaries, y.tags.transfer, y.tags.matrix, y.bit_depth, y.chroma), "the new pictures have other colours, depth or sampling than those of {}", master.display());
    }
    // the boxes of the file
    let len = std::fs::metadata(master)?.len();
    let (mut at, mut header, mut parts) = (0u64, None, 0);
    while at + 8 <= len {
        let h = m.c.reader.read_vec(at, (len - at).min(16) as usize)?;
        let size = match be32(&h, 0) {
            Some(1) => be64(&h, 8).unwrap_or(0),
            Some(0) => len - at,
            Some(s) => s as u64,
            None => 0,
        };
        ensure!(size >= 8 && at.checked_add(size).is_some_and(|e| e <= len), "{} is damaged at byte {at}", master.display());
        match &h[4..8] {
            b"moov" => header = Some((at, size)),
            b"moof" => parts += 1,
            _ => {}
        }
        at += size;
    }
    ensure!(parts == 0, "{} is made of fragments, whose headers lie between the pictures: make a file of one piece of it first", master.display());
    let (from, size) = header.with_context(|| format!("{} has no movie header", master.display()))?;
    ensure!(size <= HEADER, "the movie header of {} is too large", master.display());
    let moov = m.c.reader.read_vec(from, size as usize)?;
    let skip = if be32(&moov, 0) == Some(1) { 16 } else { 8 };
    let body = &moov[skip..];
    // everything new lies behind what is there
    let data = len + 16;
    let mut sizes: Vec<u32> = m.samples().iter().map(|s| s.size).collect();
    let mut places: Vec<u64> = m.samples().iter().map(|s| s.offset).collect();
    // (a picture keeps the closed captions of the one that it replaces)
    let new = |i: usize| -> Result<Vec<u8>> {
        let d = p.read(i)?;
        Ok(if prores.is_some() { d } else { super::closed::kept(a, &m.read(first + i)?, d) })
    };
    let mut next = data;
    for (i, s) in p.samples().iter().enumerate() {
        let size = if prores.is_some() { s.size } else { new(i)?.len() as u32 };
        (sizes[first + i], places[first + i]) = (size, next);
        next += size as u64;
    }
    let total = next - data;
    // the same settings of the codec are the same sample entry; others are one more
    let same = prores.is_some() || ["avcC", "hvcC"].iter().all(|k| a.atom(k) == b.atom(k));
    let entry = if same { None } else { Some(entry_of(piece, &p)?) };
    let mut done = false;
    let mut place = 0usize;
    // (tracks are told apart by their order: the first one with pictures)
    let moov = rebuilt(body, &mut |kind, trak| {
        if kind != b"trak" {
            return Ok(None);
        }
        let hdlr = path(trak, &[b"mdia", b"hdlr"])?;
        if hdlr.get(8..12) != Some(b"vide") {
            return Ok(None);
        }
        let id = path(trak, &[b"tkhd"])?;
        let id = be32(id, if id.first() == Some(&1) { 20 } else { 12 });
        place += 1;
        if id != Some(a.id) && !(place == 1 && a.id == 0) {
            return Ok(None);
        }
        done = true;
        let mut in_stbl = |stbl: &[u8]| -> Result<Vec<u8>> {
            let mut of = descriptions(stbl, n)?;
            let stsd = path(stbl, &[b"stsd"])?;
            let entries = be32(stsd, 4).context("a table is cut off")?;
            if entry.is_some() {
                of[first..first + k].fill(entries + 1);
            }
            let mut out = rebuilt(stbl, &mut |kind, b| {
                Ok(match (kind, &entry) {
                    (b"stsz" | b"stz2" | b"stsc" | b"stco" | b"co64", _) => Some(vec![]),
                    (b"stsd", Some(e)) => Some([&b[..4], &(entries + 1).to_be_bytes(), &b[8..], e].concat()),
                    _ => None,
                })
            })?;
            let full = |kind: &[u8; 4], body: Vec<u8>| -> Result<Vec<u8>> { Ok([&(u32::try_from(body.len() + 12)?).to_be_bytes()[..], kind, &[0; 4], &body].concat()) };
            // a chunk for every picture
            let mut runs: Vec<(u32, u32)> = vec![];
            for (i, d) in of.iter().enumerate() {
                if runs.last().is_none_or(|r| r.1 != *d) {
                    runs.push((i as u32 + 1, *d))
                }
            }
            let mut b = (runs.len() as u32).to_be_bytes().to_vec();
            runs.iter().for_each(|(c, d)| b.extend([c.to_be_bytes(), 1u32.to_be_bytes(), d.to_be_bytes()].concat()));
            out.extend(full(b"stsc", b)?);
            let mut b = [0u32.to_be_bytes(), (n as u32).to_be_bytes()].concat();
            sizes.iter().for_each(|s| b.extend(s.to_be_bytes()));
            out.extend(full(b"stsz", b)?);
            let mut b = (n as u32).to_be_bytes().to_vec();
            places.iter().for_each(|o| b.extend(o.to_be_bytes()));
            out.extend(full(b"co64", b)?);
            Ok(out)
        };
        let t = rebuilt(trak, &mut |k, b| {
            if k != b"mdia" {
                return Ok(None);
            }
            rebuilt(b, &mut |k, b| {
                if k != b"minf" {
                    return Ok(None);
                }
                rebuilt(b, &mut |k, b| if k == b"stbl" { in_stbl(b).map(Some) } else { Ok(None) }).map(Some)
            })
            .map(Some)
        })?;
        Ok(Some(t))
    })?;
    ensure!(done, "the pictures of {} are not found in its movie header", master.display());
    let o = Output::clone_of(to, master, taken)?;
    let mut head = vec![0, 0, 0, 1];
    head.extend(b"mdat");
    head.extend((total + 16).to_be_bytes());
    o.write_all_at(&head, len)?;
    let mut at = data;
    for i in 0..k {
        let d = new(i)?;
        o.write_all_at(&d, at)?;
        at += d.len() as u64;
    }
    let mut h = u32::try_from(moov.len() + 8)?.to_be_bytes().to_vec();
    h.extend(b"moov");
    h.extend(&moov);
    o.write_all_at(&h, at)?;
    // the old header is room that nothing uses, and what was replaced is no more in the file
    o.write_all_at(b"free", from + 4)?;
    let zero = vec![0u8; 1 << 20];
    for s in &m.samples()[first..first + k] {
        let (mut at, end) = (s.offset, s.offset + s.size as u64);
        while at < end {
            let part = (end - at).min(zero.len() as u64) as usize;
            o.write_all_at(&zero[..part], at)?;
            at += part as u64;
        }
    }
    let bytes = at + h.len() as u64;
    let at = o.commit()?;
    Ok((bytes, at))
}
/// The sample entry of the pictures of a movie, whole.
fn entry_of(f: &Path, p: &Pictures) -> Result<Vec<u8>> {
    let len = std::fs::metadata(f)?.len();
    let mut at = 0u64;
    while at + 8 <= len {
        let h = p.c.reader.read_vec(at, (len - at).min(16) as usize)?;
        let size = match be32(&h, 0) {
            Some(1) => be64(&h, 8).unwrap_or(0),
            Some(0) => len - at,
            Some(s) => s as u64,
            None => 0,
        };
        ensure!(size >= 8 && at + size <= len, "{} is damaged", f.display());
        if &h[4..8] == b"moov" && size <= HEADER {
            let b = p.c.reader.read_vec(at, size as usize)?;
            let skip = if be32(&b, 0) == Some(1) { 16 } else { 8 };
            for (kind, _, body, to) in boxes(&b[skip..])? {
                if &kind != b"trak" {
                    continue;
                }
                let trak = &b[skip..][body..to];
                if path(trak, &[b"mdia", b"hdlr"])?.get(8..12) == Some(b"vide") {
                    let stsd = path(trak, &[b"mdia", b"minf", b"stbl", b"stsd"])?;
                    let e = boxes(stsd.get(8..).context("a table is cut off")?)?;
                    let first = e.first().context("no sample entry")?;
                    return Ok(stsd[8 + first.1..8 + first.3].to_vec());
                }
            }
        }
        at += size;
    }
    bail!("{} has no movie header", f.display())
}
