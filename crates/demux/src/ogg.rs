//! Ogg (RFC 3533) with Opus (RFC 7845) and Vorbis (Vorbis I specification, annex A). What else is in such files (pictures, FLAC) is none of this.
//! Files that were joined by their bytes (RFC 3533, 4: chained) are one after the other: every part has its own decoder, what its last packet is filled with and
//! what its first one begins with are left out (RFC 7845, 4.2 to 4.6). A part that is of another form than the first one is not heard, and that is said.
use crate::bytes::*;
use crate::*;
use std::collections::BTreeMap;

/// How a track says that its samples are read by its pages (`Track::ts`), and the name of the atom that has them: where the payload of each begins and ends.
pub const LAYOUT: TsLayout = TsLayout { pid: 0, packet: 0, first: 0 };
pub const PAGES: &str = "ogg pages";
/// The atom of what a later part of the track is decoded with (`Track::desc_runs`).
pub const PART: &str = "cookie";
/// Parts of a chained file, and packets of all of them.
const MAX_PARTS: usize = 1 << 16;
const MAX_PACKETS: usize = 4 << 20;

/// One page: its header is `len` bytes long.
struct Page {
    flags: u8,
    granule: i64,
    serial: u32,
    /// Sizes of the pieces of packets, the last of which goes on where it is 255.
    lacing: Vec<u8>,
    head: usize,
}
fn page(h: &[u8]) -> Option<Page> {
    if h.len() < 27 || !h.starts_with(b"OggS") || h[4] != 0 {
        return None;
    }
    let n = h[26] as usize;
    Some(Page { flags: h[5], granule: le64(h, 6) as i64, serial: le32(h, 14), lacing: h.get(27..27 + n)?.to_vec(), head: 27 + n })
}
/// The file, piece by piece.
struct Window<'a> {
    r: &'a Reader,
    at: u64,
    d: Vec<u8>,
}
impl Window<'_> {
    fn get(&mut self, at: u64, n: usize) -> &[u8] {
        if at < self.at || at + n as u64 > self.at + self.d.len() as u64 {
            (self.at, self.d) = (at, self.r.read_some(at, n.max(1 << 20)));
        }
        let k = ((at - self.at) as usize).min(self.d.len());
        &self.d[k..(k + n).min(self.d.len())]
    }
}
enum Kind {
    Opus { head: Vec<u8>, skip: i64 },
    Vorbis { headers: Vec<Vec<u8>>, setup: Option<Box<pn_vorbis::Setup>> },
}
struct Stream {
    serial: u32,
    kind: Kind,
    pages: Vec<(u64, u64)>,
    /// A packet that goes on: where it begins, how long it is, and what of it is kept (headers, else its first bytes).
    open: Option<(u64, usize, Vec<u8>)>,
    /// Packets of headers that are still to come.
    headers: usize,
    samples: Vec<Sample>,
    /// Where the next packet begins, in frames; the block before it (Vorbis).
    at: i64,
    block: usize,
    /// Granule position that is 0.
    base: Option<i64>,
    end: Option<i64>,
    meta: Vec<(String, String)>,
    /// Its headers make no sense (of a part behind the first one, which is heard all the same).
    broken: bool,
}
impl Stream {
    fn new(serial: u32, first: &[u8]) -> Option<Stream> {
        let kind = if first.starts_with(b"OpusHead") && first.len() >= 19 {
            Kind::Opus { head: first.to_vec(), skip: le16(first, 10) as i64 }
        } else if first.starts_with(b"\x01vorbis") && first.len() >= 30 {
            Kind::Vorbis { headers: vec![first.to_vec()], setup: None }
        } else {
            return None;
        };
        let headers = if matches!(kind, Kind::Opus { .. }) { 1 } else { 2 };
        Some(Stream { serial, kind, pages: vec![], open: None, headers, samples: vec![], at: 0, block: 0, base: None, end: None, meta: vec![], broken: false })
    }
    /// Frames of a packet, by its first bytes.
    fn frames(&mut self, d: &[u8]) -> i64 {
        match &self.kind {
            Kind::Opus { .. } => matroska::opus_frames(d),
            Kind::Vorbis { setup, .. } => {
                let Some(n) = setup.as_ref().and_then(|s| s.block(d)) else { return 0 };
                let before = std::mem::replace(&mut self.block, n);
                if before == 0 { 0 } else { (before / 4 + n / 4) as i64 }
            }
        }
    }
    fn header(&mut self, d: Vec<u8>) -> Result<()> {
        self.headers -= 1;
        let tags = match &mut self.kind {
            Kind::Opus { .. } => d.strip_prefix(b"OpusTags").map(<[u8]>::to_vec),
            Kind::Vorbis { headers, setup } => {
                let tags = d.strip_prefix(b"\x03vorbis").map(<[u8]>::to_vec);
                headers.push(d);
                if self.headers == 0 {
                    let s = pn_vorbis::Setup::new(&headers[0], &headers[2]).map_err(|e| anyhow!("Vorbis: {e}"))?;
                    *setup = Some(Box::new(s));
                }
                tags
            }
        };
        // (Vorbis comments: vendor, how many, each with its length)
        let t = tags.unwrap_or_default();
        let mut c = Cur::new(&t);
        let word = |c: &mut Cur| { let n = c.lu32() as usize; String::from_utf8_lossy(c.take(n.min(1 << 16))).into_owned() };
        let vendor = word(&mut c);
        self.meta.push(("encoder".into(), vendor));
        for _ in 0..c.lu32().min(256) {
            if let Some((k, v)) = word(&mut c).split_once('=').filter(|x| !x.0.is_empty() && x.1.len() < 4096) {
                self.meta.push((k.to_lowercase(), v.into()));
            }
        }
        Ok(())
    }
    /// Packets that end on a page: their places and frames; the page says where the last of them ends.
    fn came(&mut self, done: Vec<(u64, usize, i64)>, granule: i64, last: bool) {
        let sum: i64 = done.iter().map(|d| d.2).sum();
        if granule >= 0 && !done.is_empty() {
            match self.base {
                // the first page: what it says less than there is was cut off at the beginning
                None => {
                    let first = granule - self.at - sum;
                    self.base = Some(if last && first < 0 { 0 } else { first.max(0) });
                    if first < 0 && !last {
                        self.at += first;
                    }
                }
                // pages are missing
                Some(b) if granule - b > self.at + sum => self.at = granule - b - sum,
                _ => {}
            }
            self.end = Some(granule - self.base.unwrap_or(0));
        }
        for (offset, size, n) in done {
            if self.samples.len() < MAX_PACKETS {
                self.samples.push(Sample { offset, size: size as u32, dts: self.at, pts: self.at, dur: n as u32, sync: true });
            }
            self.at += n;
        }
    }
    /// What is heard of it; None: nothing.
    fn part(self) -> Option<Part> {
        if self.headers > 0 || self.samples.is_empty() || self.broken {
            return None;
        }
        let (codec, fourcc, rate, channels, cookie, fpp, skip) = match self.kind {
            Kind::Opus { head, skip } => ("opus", *b"Opus", 48000, head[9] as u32, head, 960, skip),
            Kind::Vorbis { headers, setup } => {
                let s = setup?;
                // as Matroska keeps them
                let mut laced = vec![2];
                for h in &headers[..2] {
                    laced.extend(std::iter::repeat_n(255, h.len() / 255));
                    laced.push((h.len() % 255) as u8);
                }
                laced.extend(headers.concat());
                ("vorbis", *b"vorb", s.rate, s.channels as u32, laced, 0, 0)
            }
        };
        let mut samples = self.samples;
        samples.iter_mut().for_each(|s| (s.pts, s.dts) = (s.pts - skip, s.dts - skip));
        let whole = samples.last().map_or(0, |s| s.pts + s.dur as i64);
        let frames = self.end.map_or(whole, |e| (e - skip).min(whole)).max(0);
        Some(Part { codec, fourcc, rate, channels, cookie, fpp, samples, frames, pages: self.pages, meta: self.meta })
    }
}
/// A sound of one part of a file.
struct Part {
    codec: &'static str,
    fourcc: [u8; 4],
    rate: u32,
    channels: u32,
    cookie: Vec<u8>,
    fpp: u32,
    samples: Vec<Sample>,
    frames: i64,
    pages: Vec<(u64, u64)>,
    meta: Vec<(String, String)>,
}
impl Part {
    /// The two can be one sound.
    fn joins(&self, o: &Part) -> bool {
        let family = |p: &Part| if p.codec == "opus" { p.cookie.get(18).copied() } else { None };
        (self.codec, self.rate, self.channels, family(self)) == (o.codec, o.rate, o.channels, family(o))
    }
    fn form(&self) -> String {
        format!("{} {} Hz {} ch", self.codec, self.rate, self.channels)
    }
    /// With those that come behind it.
    fn track(self, id: u32, behind: Vec<Part>) -> Track {
        let a = AudioDesc { sample_rate: self.rate as f64, channels: self.channels.max(1), signed: true, frames_per_packet: self.fpp, layout_tag: audio::layout(self.channels), cookie: self.cookie, ..Default::default() };
        let mut t = audio::track(self.codec, self.fourcc, a);
        t.id = id;
        let (mut samples, mut frames, mut pages) = (self.samples, self.frames, self.pages);
        for p in behind {
            t.joins.push((samples.len(), frames));
            t.desc_runs.push(DescRun { first: samples.len() as u32, fourcc: p.fourcc, codec: p.codec.into(), atoms: vec![(PART.into(), p.cookie)], framing: Framing::Raw });
            samples.extend(p.samples.into_iter().map(|s| Sample { pts: s.pts + frames, dts: s.dts + frames, ..s }));
            frames += p.frames;
            pages.extend(p.pages)
        }
        t.duration = Time::from_scale(frames, self.rate as i64);
        t.samples = Arc::new(samples);
        t.ts = Some(LAYOUT);
        t.atoms.push((PAGES.into(), pages.iter().flat_map(|p| [p.0.to_le_bytes(), p.1.to_le_bytes()]).flatten().collect()));
        t
    }
}
/// An Ogg file, by how it begins.
pub fn is(path: &std::path::Path) -> bool {
    Reader::open(path).is_ok_and(|r| r.read_some(0, 4) == b"OggS")
}
pub fn open(r: Reader) -> Result<Container> {
    let mut w = Window { r: &r, at: 0, d: vec![] };
    // one part after the other: the streams of each
    let mut parts: Vec<Vec<Stream>> = vec![vec![]];
    let (mut at, mut lost, mut sound, mut packets) = (0u64, 0u64, false, 0usize);
    while at + 27 <= r.len {
        let Some(p) = page(w.get(at, 27 + 255)) else {
            // the next one that there is
            let d = w.get(at + 1, 1 << 16);
            let Some(k) = find(d, b"OggS") else {
                let n = d.len().saturating_sub(3).max(1) as u64;
                (at, lost) = (at + n, lost + n);
                ensure!(lost < 64 << 20, "this Ogg file is damaged");
                continue;
            };
            at += 1 + k as u64;
            continue;
        };
        let size: usize = p.lacing.iter().map(|l| *l as usize).sum();
        let from = at + p.head as u64;
        at = from + size as u64;
        if p.flags & 2 != 0 {
            // streams that begin behind sound are the next part
            if sound {
                if parts.len() >= MAX_PARTS || packets >= MAX_PACKETS {
                    break;
                }
                parts.push(vec![]);
                sound = false;
            }
            let Some(streams) = parts.last_mut() else { break };
            let d = w.get(from, size).to_vec();
            let n = p.lacing.iter().position(|l| *l < 255).map_or(0, |k| p.lacing[..=k].iter().map(|l| *l as usize).sum());
            if let Some(s) = d.get(..n).and_then(|d| Stream::new(p.serial, d)).filter(|s| streams.len() < 64 && streams.iter().all(|x| x.serial != s.serial)) {
                streams.push(s);
            }
            continue;
        }
        let (begins, serial) = (parts.len() == 1, p.serial);
        let Some(s) = parts.last_mut().and_then(|p| p.iter_mut().find(|s| s.serial == serial)) else { continue };
        if s.pages.len() >= 8 << 20 || from + size as u64 > r.len {
            break;
        }
        s.pages.push((from, from + size as u64));
        // (a page that does not go on with what the one before left is the next one after a gap)
        if p.flags & 1 == 0 {
            s.open = None;
        }
        let mut skip = p.flags & 1 != 0 && s.open.is_none();
        let (mut k, mut done) = (from, vec![]);
        let (mut begin, mut n) = (from, 0usize);
        for (i, l) in p.lacing.iter().enumerate() {
            n += *l as usize;
            if *l == 255 && i + 1 < p.lacing.len() {
                continue;
            }
            // a piece: the whole rest of a packet, or what goes on on the next page
            let over = *l < 255;
            let keep = if s.headers > 0 { n } else { n.min(2) };
            if !skip {
                let (first, len, mut d) = s.open.take().unwrap_or((begin, 0, vec![]));
                if s.headers > 0 || d.len() < 2 {
                    ensure!(d.len() + keep <= 1 << 24, "the headers of this Ogg file are too large");
                    d.extend_from_slice(w.get(k, keep));
                }
                let len = len + n;
                if !over {
                    ensure!(len <= 1 << 26, "a packet of this Ogg file is too large");
                    s.open = Some((first, len, d));
                } else if s.headers > 0 {
                    match s.header(d) {
                        Err(e) if begins => return Err(e),
                        Err(_) => (s.headers, s.broken) = (0, true),
                        Ok(()) => {}
                    }
                } else if len > 0 {
                    (sound, packets) = (true, packets + 1);
                    let f = s.frames(&d);
                    done.push((first, len, f));
                }
            }
            skip = skip && !over;
            k += n as u64;
            (begin, n) = (k, 0);
        }
        s.came(done, p.granule, p.flags & 4 != 0);
    }
    let mut meta = BTreeMap::new();
    let mut parts = parts.into_iter().map(|p| p.into_iter().map(|s| (s.serial, s.part())).collect::<Vec<_>>());
    let first: Vec<(u32, Part)> = parts.next().into_iter().flatten().filter_map(|(n, p)| Some((n, p?))).collect();
    let mut behind: Vec<Vec<Part>> = first.iter().map(|_| vec![]).collect();
    let (mut unheard, mut forms, mut damaged) = (0.0, vec![], 0);
    for part in parts {
        // each goes on with the one of its number, else with the next of its form (two that are joined to themselves have the same numbers)
        let mut taken = vec![false; first.len()];
        for (n, p) in part {
            let Some(p) = p else {
                damaged += 1;
                continue;
            };
            let free = |i: &usize| !taken[*i] && first[*i].1.joins(&p);
            let k = (0..first.len()).find(|i| free(i) && first[*i].0 == n).or_else(|| (0..first.len()).find(free));
            match k {
                Some(k) => {
                    taken[k] = true;
                    behind[k].push(p)
                }
                None => {
                    unheard += p.frames as f64 / p.rate.max(1) as f64;
                    let f = p.form();
                    if !forms.contains(&f) && forms.len() < 8 {
                        forms.push(f)
                    }
                }
            }
        }
    }
    let mut not = vec![];
    if unheard > 0.0 {
        not.push(format!("{unheard:.1} s ({})", forms.join(", ")))
    }
    if damaged > 0 {
        not.push(format!("{damaged} damaged"))
    }
    if !not.is_empty() {
        meta.insert("sound.unheard".into(), format!("of a chained file: {}", not.join("; ")));
    }
    let mut tracks = vec![];
    for ((i, (_, p)), b) in first.into_iter().enumerate().zip(behind) {
        for (k, v) in &p.meta {
            meta.entry(k.clone()).or_insert_with(|| v.clone());
        }
        tracks.push(p.track(i as u32 + 1, b))
    }
    ensure!(!tracks.is_empty(), "this Ogg file has neither Opus nor Vorbis");
    let duration = tracks.iter().map(|t| t.duration).max().unwrap_or(Time::ZERO);
    Ok(Container { format: "ogg".into(), reader: r, tracks, meta, duration, blobs: vec![] })
}
/// `n` bytes of a stream from a place in one of its pages on.
pub fn read(r: &Reader, pages: &[u8], offset: u64, n: usize) -> Result<Vec<u8>> {
    let at = |i: usize| (le64(pages, i * 16), le64(pages, i * 16 + 8));
    let (mut lo, mut hi) = (0, pages.len() / 16);
    while lo < hi {
        let m = (lo + hi) / 2;
        if at(m).1 <= offset { lo = m + 1 } else { hi = m }
    }
    let (mut out, mut from) = (Vec::with_capacity(n.min(1 << 20)), offset);
    while out.len() < n {
        ensure!(lo < pages.len() / 16, "the file ends inside a packet");
        let (begin, end) = at(lo);
        from = from.max(begin);
        let k = (end - from.min(end)).min((n - out.len()) as u64) as usize;
        out.extend(r.read_vec(from, k)?);
        lo += 1;
    }
    Ok(out)
}
