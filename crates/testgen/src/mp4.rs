//! ISO-BMFF box editing: enough to turn a plainly muxed movie into one laid out like a camera original
//! (vendor metadata boxes, timed-metadata tracks, sample-entry extensions).
use pn_base::*;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Node { pub t: [u8; 4], /* raw bytes before the children (full-box header, sample-entry fields) or the whole payload of a leaf */ pub head: Vec<u8>, pub kids: Option<Vec<Node>>, /* raw bytes after the children */ pub tail: Vec<u8> }
fn u32be(d: &[u8], o: usize) -> u32 { d.get(o..o + 4).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap())) }
fn prefix(t: &[u8; 4], parent: &[u8; 4]) -> Option<usize> {
    Some(match t {
        b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"edts" | b"dinf" | b"gmhd" => 0,
        b"udta" => 0,
        b"stsd" => 8,
        b"hvc1" | b"avc1" | b"apch" | b"apcn" | b"hev1" if parent == b"stsd" => 78,
        _ => return None,
    })
}
impl Node {
    pub fn leaf(t: &[u8; 4], d: impl Into<Vec<u8>>) -> Node { Node { t: *t, head: d.into(), kids: None, tail: vec![] } }
    pub fn full(t: &[u8; 4], version: u8, flags: u32, d: &[u8]) -> Node { let mut v = ((version as u32) << 24 | flags).to_be_bytes().to_vec(); v.extend_from_slice(d); Node::leaf(t, v) }
    pub fn group(t: &[u8; 4], kids: Vec<Node>) -> Node { Node { t: *t, head: vec![], kids: Some(kids), tail: vec![] } }
    pub fn parse(t: [u8; 4], d: &[u8], parent: &[u8; 4]) -> Node {
        match prefix(&t, parent) {
            Some(p) if d.len() >= p => {
                let (kids, rest) = parse_list(&d[p..], &t);
                Node { t, head: d[..p].to_vec(), kids: Some(kids), tail: rest.to_vec() }
            }
            _ => Node::leaf(&t, d),
        }
    }
    pub fn bytes(&self) -> Vec<u8> {
        let mut o = vec![0; 4];
        o.extend(self.t);
        o.extend(&self.head);
        for k in self.kids.iter().flatten() { o.extend(k.bytes()) }
        o.extend(&self.tail);
        let n = o.len() as u32;
        o[..4].copy_from_slice(&n.to_be_bytes());
        o
    }
    pub fn child(&self, t: &[u8; 4]) -> Option<&Node> { self.kids.as_ref()?.iter().find(|k| k.t == *t) }
    pub fn child_mut(&mut self, t: &[u8; 4]) -> Option<&mut Node> { self.kids.as_mut()?.iter_mut().find(|k| k.t == *t) }
    pub fn path(&self, p: &[&[u8; 4]]) -> Option<&Node> { let mut n = self; for t in p { n = n.child(t)? } Some(n) }
    pub fn path_mut(&mut self, p: &[&[u8; 4]]) -> Option<&mut Node> { let mut n = self; for t in p { n = n.child_mut(t)? } Some(n) }
    pub fn push(&mut self, n: Node) { self.kids.get_or_insert_with(Vec::new).push(n) }
    pub fn remove(&mut self, t: &[u8; 4]) { if let Some(k) = self.kids.as_mut() { k.retain(|n| n.t != *t) } }
    /// Child box, created when missing.
    pub fn ensure(&mut self, t: &[u8; 4]) -> &mut Node { if self.child(t).is_none() { self.push(Node::group(t, vec![])) } self.child_mut(t).unwrap() }
}
fn parse_list<'a>(d: &'a [u8], parent: &[u8; 4]) -> (Vec<Node>, &'a [u8]) {
    let mut o = vec![];
    let mut i = 0;
    while i + 8 <= d.len() {
        let n = u32be(d, i) as usize;
        if n < 8 || i + n > d.len() { break }
        let t: [u8; 4] = d[i + 4..i + 8].try_into().unwrap();
        o.push(Node::parse(t, &d[i + 8..i + n], parent));
        i += n;
    }
    (o, &d[i..])
}
/// A finished movie whose moov is the last box.
pub struct Movie { f: std::fs::File, pub moov: Node, moov_at: u64, pub trailer: Vec<Node>, extra: Vec<Vec<u8>>, ftyp_space: u64 }
impl Movie {
    pub fn open(p: &Path) -> Result<Movie> {
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open(p)?;
        let len = f.metadata()?.len();
        let (mut at, mut moov, mut ftyp_space) = (0u64, None, 0);
        while at + 8 <= len {
            f.seek(SeekFrom::Start(at))?;
            let mut h = [0u8; 16];
            let k = f.read(&mut h)?;
            ensure!(k >= 8, "truncated movie");
            let mut n = u32be(&h, 0) as u64;
            if n == 1 { n = u64::from_be_bytes(h[8..16].try_into().unwrap()) } else if n == 0 { n = len - at }
            ensure!(n >= 8 && at + n <= len, "broken box at {at}");
            match &h[4..8] {
                b"mdat" if ftyp_space == 0 => ftyp_space = at,
                b"moov" => { f.seek(SeekFrom::Start(at + 8))?; let mut d = vec![0; n as usize - 8]; f.read_exact(&mut d)?; moov = Some((at, Node::parse(*b"moov", &d, b"file"))) }
                _ => {}
            }
            at += n;
        }
        let (moov_at, moov): (u64, Node) = moov.context("no moov box")?;
        ensure!(ftyp_space < moov_at, "media data must come before the movie header");
        Ok(Movie { f, moov, moov_at, trailer: vec![], extra: vec![], ftyp_space })
    }
    /// Append sample data in an extra mdat before the moov; returns the absolute offset of the first byte.
    pub fn add_data(&mut self, d: Vec<u8>) -> u64 { let used: u64 = self.extra.iter().map(|e| e.len() as u64 + 8).sum(); self.extra.push(d); self.moov_at + used + 8 }
    /// Rewrite the file header within the space the muxer left in front of mdat (padded with a free box).
    pub fn set_brand(&mut self, major: &[u8; 4], minor: u32, compat: &[&[u8; 4]]) -> Result<()> {
        let mut b = vec![];
        b.extend((16 + 4 * compat.len() as u32).to_be_bytes());
        b.extend(b"ftyp");
        b.extend(major);
        b.extend(minor.to_be_bytes());
        for c in compat { b.extend(*c) }
        let pad = self.ftyp_space as i64 - b.len() as i64;
        if pad != 0 && pad < 8 { logw!("testgen", "file header has no room for the camera brand"); return Ok(()) }
        if pad > 0 { b.extend((pad as u32).to_be_bytes()); b.extend(b"free"); b.resize(self.ftyp_space as usize, 0) }
        self.f.seek(SeekFrom::Start(0))?;
        self.f.write_all(&b)?;
        Ok(())
    }
    pub fn traks(&self) -> impl Iterator<Item = &Node> { self.moov.kids.iter().flatten().filter(|k| &k.t == b"trak") }
    /// Track with the given handler type.
    pub fn trak_mut(&mut self, handler: &[u8; 4]) -> Option<&mut Node> { self.moov.kids.as_mut()?.iter_mut().find(|k| &k.t == b"trak" && k.path(&[b"mdia", b"hdlr"]).is_some_and(|h| h.head.get(8..12) == Some(handler))) }
    /// Visual sample entry of the first video track.
    pub fn visual_entry(&mut self) -> Result<&mut Node> {
        let t = self.trak_mut(b"vide").context("no video track")?;
        let s = t.path_mut(&[b"mdia", b"minf", b"stbl", b"stsd"]).context("no stsd")?;
        s.kids.as_mut().and_then(|k| k.first_mut()).context("no sample entry")
    }
    pub fn save(mut self) -> Result<()> {
        self.f.seek(SeekFrom::Start(self.moov_at))?;
        self.f.set_len(self.moov_at)?;
        for e in &self.extra { self.f.write_all(&(e.len() as u32 + 8).to_be_bytes())?; self.f.write_all(b"mdat")?; self.f.write_all(e)? }
        self.f.write_all(&self.moov.bytes())?;
        for t in &self.trailer { self.f.write_all(&t.bytes())? }
        self.f.sync_all()?;
        Ok(())
    }
    pub fn timescale(&self) -> u32 { self.moov.child(b"mvhd").map(|m| if m.head.first() == Some(&1) { u32be(&m.head, 20) } else { u32be(&m.head, 12) }).unwrap_or(1000) }
    pub fn duration(&self) -> u64 { self.moov.child(b"mvhd").map(|m| if m.head.first() == Some(&1) { u64::from_be_bytes(m.head[24..32].try_into().unwrap()) } else { u32be(&m.head, 16) as u64 }).unwrap_or(0) }
    pub fn set_creation(&mut self, unix: u64) {
        let t = (unix + 2_082_844_800) as u32;
        let patch = |n: &mut Node| if n.head.first() == Some(&0) && n.head.len() > 12 { n.head[4..8].copy_from_slice(&t.to_be_bytes()); n.head[8..12].copy_from_slice(&t.to_be_bytes()) };
        if let Some(m) = self.moov.child_mut(b"mvhd") { patch(m) }
        for k in self.moov.kids.iter_mut().flatten().filter(|k| &k.t == b"trak") {
            if let Some(h) = k.child_mut(b"tkhd") { patch(h) }
            if let Some(h) = k.path_mut(&[b"mdia", b"mdhd"]) { patch(h) }
        }
    }
    fn next_track_id(&mut self) -> u32 {
        let id = self.traks().filter_map(|t| t.child(b"tkhd")).map(|h| u32be(&h.head, 12)).max().unwrap_or(0) + 1;
        if let Some(m) = self.moov.child_mut(b"mvhd") { let n = m.head.len(); m.head[n - 4..].copy_from_slice(&(id + 1).to_be_bytes()) }
        id
    }
    /// Timed-metadata track: constant duration samples stored contiguously.
    pub fn add_meta_track(&mut self, handler: &[u8; 4], name: &str, entry: &[u8; 4], timescale: u32, dur: u32, samples: &[Vec<u8>]) {
        let at = self.add_data(samples.concat());
        let id = self.next_track_id();
        let vid = self.traks().find(|k| k.path(&[b"mdia", b"hdlr"]).is_some_and(|h| h.head.get(8..12) == Some(b"vide"))).and_then(|k| k.child(b"tkhd")).map(|h| u32be(&h.head, 12)).unwrap_or(1);
        let n = samples.len() as u32;
        let total = n as u64 * dur as u64;
        let movie_dur = (total * self.timescale() as u64 / timescale as u64) as u32;
        let be = |v: &[u32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
        let mut tkhd = be(&[0, 0, id, 0, movie_dur, 0, 0, 0, 0]);
        tkhd.extend(be(&[0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000, 0, 0]));
        let mut hd = be(&[0, 0]);
        hd.extend(handler);
        hd.extend([0; 12]);
        hd.extend(name.as_bytes());
        hd.push(0);
        let mut e = vec![0u8; 6];
        e.extend(1u16.to_be_bytes());
        let mut stsd = Node { t: *b"stsd", head: be(&[0, 1]), kids: Some(vec![Node::leaf(entry, e)]), tail: vec![] };
        stsd.kids.as_mut().unwrap()[0].kids = None;
        let sizes = { let mut v = vec![0u32, 0, n]; v.extend(samples.iter().map(|s| s.len() as u32)); be(&v) };
        let stbl = Node::group(b"stbl", vec![stsd, Node::leaf(b"stts", be(&[0, 1, n, dur])), Node::leaf(b"stsc", be(&[0, 1, 1, n, 1])), Node::leaf(b"stsz", sizes), Node::leaf(b"co64", { let mut v = be(&[0, 1]); v.extend(at.to_be_bytes()); v })]);
        let dinf = Node::group(b"dinf", vec![Node::leaf(b"dref", { let mut v = be(&[0, 1]); v.extend(Node::full(b"url ", 0, 1, &[]).bytes()); v })]);
        let minf = Node::group(b"minf", vec![Node::full(b"nmhd", 0, 0, &[]), dinf, stbl]);
        let mdia = Node::group(b"mdia", vec![Node::leaf(b"mdhd", be(&[0, 0, 0, timescale, total as u32, 0x55c4_0000])), Node::leaf(b"hdlr", hd), minf]);
        let trak = Node::group(b"trak", vec![Node::full(b"tkhd", 0, 2, &tkhd), Node::leaf(b"tref", Node::leaf(b"cdsc", be(&[vid])).bytes()), mdia]);
        // after the last track
        let k = self.moov.kids.as_mut().unwrap();
        let i = k.iter().rposition(|n| &n.t == b"trak").map_or(k.len(), |i| i + 1);
        k.insert(i, trak);
    }
    /// moov-level QuickTime metadata (hdlr mdta, keys, ilst).
    pub fn set_mdta(&mut self, items: &[(String, String)]) {
        let hdlr = { let mut d = vec![0u8; 8]; d.extend(b"mdta"); d.extend([0; 12]); d.push(0); Node::leaf(b"hdlr", d) };
        let mut keys = vec![0u8; 4];
        keys.extend((items.len() as u32).to_be_bytes());
        for (k, _) in items { keys.extend((k.len() as u32 + 8).to_be_bytes()); keys.extend(b"mdta"); keys.extend(k.as_bytes()) }
        let ilst = Node::group(b"ilst", items.iter().enumerate().map(|(i, (_, v))| { let mut d = vec![0, 0, 0, 1, 0, 0, 0, 0]; d.extend(v.as_bytes()); Node { t: (i as u32 + 1).to_be_bytes(), head: vec![], kids: Some(vec![Node::leaf(b"data", d)]), tail: vec![] } }).collect());
        self.moov.remove(b"meta");
        self.moov.push(Node::group(b"meta", vec![hdlr, Node::leaf(b"keys", keys), ilst]));
    }
    /// iTunes-style udta/meta/ilst with text items (and an optional JPEG cover).
    pub fn set_ilst(&mut self, items: &[(&[u8; 4], String)], cover: Option<&[u8]>) {
        let hdlr = { let mut d = vec![0u8; 8]; d.extend(b"mdir"); d.extend(b"appl"); d.extend([0; 9]); Node::leaf(b"hdlr", d) };
        let mut kids: Vec<Node> = items.iter().map(|(t, v)| { let mut d = vec![0, 0, 0, 1, 0, 0, 0, 0]; d.extend(v.as_bytes()); Node::group(t, vec![Node::leaf(b"data", d)]) }).collect();
        if let Some(c) = cover { let mut d = vec![0, 0, 0, 13, 0, 0, 0, 0]; d.extend(c); kids.push(Node::group(b"covr", vec![Node::leaf(b"data", d)])) }
        let mut meta = vec![0u8; 4];
        meta.extend(hdlr.bytes());
        meta.extend(Node::group(b"ilst", kids).bytes());
        let u = self.moov.ensure(b"udta");
        u.remove(b"meta");
        u.push(Node::leaf(b"meta", meta));
    }
}
impl Movie {
    /// Replace the constant frame duration of the video track by explicit durations (timescale units); the track must not reorder frames.
    pub fn set_video_timing(&mut self, timescale: u32, durs: &[u32]) -> Result<()> {
        let mts = self.timescale();
        let total: u64 = durs.iter().map(|d| *d as u64).sum();
        let be = |v: &[u32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
        let movie = (total * mts as u64 / timescale as u64) as u32;
        let t = self.trak_mut(b"vide").context("no video track")?;
        ensure!(t.path(&[b"mdia", b"minf", b"stbl", b"ctts"]).is_none(), "variable timing needs a stream without frame reordering");
        let h = t.path_mut(&[b"mdia", b"mdhd"]).context("mdhd")?;
        ensure!(h.head[0] == 0, "64-bit mdhd");
        h.head[12..16].copy_from_slice(&timescale.to_be_bytes());
        h.head[16..20].copy_from_slice(&(total as u32).to_be_bytes());
        let mut runs: Vec<(u32, u32)> = vec![];
        for d in durs { match runs.last_mut() { Some(r) if r.1 == *d => r.0 += 1, _ => runs.push((1, *d)) } }
        let mut v = vec![0, runs.len() as u32];
        v.extend(runs.iter().flat_map(|r| [r.0, r.1]));
        t.path_mut(&[b"mdia", b"minf", b"stbl", b"stts"]).context("stts")?.head = be(&v);
        t.remove(b"edts");
        if let Some(k) = t.child_mut(b"tkhd") { if k.head[0] == 0 { k.head[20..24].copy_from_slice(&movie.to_be_bytes()) } }
        if let Some(m) = self.moov.child_mut(b"mvhd") { if m.head[0] == 0 { let cur = u32be(&m.head, 16); m.head[16..20].copy_from_slice(&cur.max(movie).to_be_bytes()) } }
        Ok(())
    }
    /// Display rotation of 90 degrees clockwise.
    pub fn set_rotation_90(&mut self, coded_h: u32) {
        if let Some(k) = self.trak_mut(b"vide").and_then(|t| t.child_mut(b"tkhd")) {
            let o = if k.head[0] == 0 { 40 } else { 52 };
            let m: [u32; 9] = [0, 0x10000, 0, 0xffff_0000, 0, 0, coded_h << 16, 0, 0x4000_0000];
            for (i, v) in m.iter().enumerate() { k.head[o + i * 4..o + i * 4 + 4].copy_from_slice(&v.to_be_bytes()) }
        }
    }
}
/// Protocol-buffers writer (varint, float, string, message).
#[derive(Default, Clone)]
pub struct Pb(pub Vec<u8>);
impl Pb {
    fn var(&mut self, mut v: u64) { loop { let b = (v & 127) as u8; v >>= 7; if v == 0 { self.0.push(b); break } self.0.push(b | 128) } }
    pub fn int(mut self, f: u32, v: u64) -> Pb { self.var((f << 3) as u64); self.var(v); self }
    pub fn f32(mut self, f: u32, v: f32) -> Pb { self.var((f << 3 | 5) as u64); self.0.extend(v.to_le_bytes()); self }
    pub fn str(self, f: u32, s: &str) -> Pb { self.raw(f, s.as_bytes()) }
    fn raw(mut self, f: u32, d: &[u8]) -> Pb { self.var((f << 3 | 2) as u64); self.var(d.len() as u64); self.0.extend_from_slice(d); self }
    pub fn msg(self, f: u32, m: Pb) -> Pb { self.raw(f, &m.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boxes_round_trip() {
        let stsd = { let mut e = vec![0u8; 78]; e[7] = 1; let entry = Node { t: *b"hvc1", head: e, kids: Some(vec![Node::leaf(b"hvcC", vec![1, 2, 3]), Node::leaf(b"colr", b"nclx".to_vec())]), tail: vec![0; 4] }; Node { t: *b"stsd", head: vec![0, 0, 0, 0, 0, 0, 0, 1], kids: Some(vec![entry]), tail: vec![] } };
        let moov = Node::group(b"moov", vec![Node::full(b"mvhd", 0, 0, &[0; 96]), Node::group(b"trak", vec![Node::group(b"mdia", vec![Node::group(b"minf", vec![Node::group(b"stbl", vec![stsd])])])])]);
        let b = moov.bytes();
        let mut p = Node::parse(*b"moov", &b[8..], b"file");
        assert_eq!(p.bytes(), b);
        let e = p.path_mut(&[b"trak", b"mdia", b"minf", b"stbl", b"stsd", b"hvc1"]).unwrap();
        e.remove(b"colr");
        assert!(e.child(b"hvcC").is_some() && e.child(b"colr").is_none() && e.tail == [0; 4]);
        assert_eq!(p.bytes().len(), b.len() - 12);
    }
    #[test]
    fn protobuf() { assert_eq!(Pb::default().msg(2, Pb::default().int(1, 300)).str(3, "x").0, [0x12, 3, 0x08, 0xac, 0x02, 0x1a, 1, b'x']) }
}
