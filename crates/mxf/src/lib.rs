//! An MXF writer, written from SMPTE ST 377-1:2019, ST 378:2004 (OP1a), ST 390:2011 (OP-Atom), ST 379-2:2010 (generic container), ST 382:2023
//! (wave sound), ST 2019-4:2016 (VC-3), ST 422:2022 (JPEG 2000, `j2k`), ST 410 (generic stream partitions), ST 429-3:2023 and ST 429-5:2023
//! (track files of D-Cinema), ST 377-4:2021 (labels of channels) and the SMPTE metadata registry (labels.rs names each one).
//!
//! The parts that other mappings use: a picture is described by [`Picture`] (any coding: its labels, its element types, the descriptor's
//! values, sub-descriptors of other mappings in `extra`), sound by [`Sound`]; [`Pattern::Op1a`] interleaves them frame by frame (content
//! packages of ST 379-2 8.4.1) with an index of variable sizes and slices (ST 377-1 11.2); [`Pattern::Atom`] holds one track, clip wrapped,
//! with an index of constant sizes or of every edit unit. The header partition is written open and incomplete first (durations unknown: -1), so
//! that a file that is being written can be read; when it is finished, the footer holds the complete metadata and the index, the random index
//! pack follows, and the header is written again, closed and complete, in the same bytes. A track file of a package (`header_only`) has its
//! metadata in the header alone (ST 429-3 6.3.5, 9.1).
#![forbid(unsafe_code)]
pub mod cut;
pub mod j2k;
pub mod labels;
pub mod prores;
mod sets;
use labels::Ul;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

/// Samples of sound in edit unit `n` of pictures at `rate`, of a track of `sample_rate`: the same sum over any stretch as the clock says.
pub fn samples(rate: Rate, sample_rate: u32, n: u64) -> u64 {
    let at = |n: u64| (n as u128 * sample_rate as u128 * rate.den as u128 / rate.num as u128) as u64;
    at(n + 1) - at(n)
}
/// Frames (or samples) a second.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Rate {
    pub num: u32,
    pub den: u32,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Pictures and sound interleaved, a content package a frame.
    Op1a,
    /// One track (OP-Atom, one source clip).
    Atom,
}
/// How the essence lies in the body: a KLV for every edit unit (content packages), or one KLV for all of it (one track).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Wrapping {
    Frame,
    Clip,
}
/// Where the partitions of a file of one track lie.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The essence in one body partition, the index in the footer.
    Plain,
    /// A track file of IMF (ST 2067-5 and ST 2067-2 5.1.3, 5.1.4): 8 KB of fill after the metadata, the essence in body partitions of
    /// `spacing` edit units, each followed by a partition of its index alone; every set names the generation that wrote it.
    Imf { spacing: u64 },
    /// ProRes in partitions (RDD 44 5.3.3, which RDD 45 6.3 asks for): the index of a body partition is in the one after it, all of it once
    /// more in the footer.
    ProRes { spacing: u64 },
}
/// A picture track: what its descriptor says (ST 377-1 Annex F.4 and G; ST 2019-4 Tables 5 to 7 for VC-3).
#[derive(Clone, Debug)]
pub struct Picture {
    pub coding: Ul,
    /// Essence container labels, frame and clip wrapped, and the element types of each (byte 15 of the key).
    pub container: (Ul, Ul),
    pub element: (u8, u8),
    pub width: u32,
    pub height: u32,
    /// Of the coded picture: a multiple of 16 for VC-3.
    pub stored: (u32, u32),
    /// Width over height of the whole picture as it is shown.
    pub aspect: (u32, u32),
    /// First line of each field (ST 377-1 G.2.12); (0, 0) where none is defined.
    pub line_map: (i32, i32),
    /// Component depth, horizontal and vertical subsampling.
    pub depth: u32,
    pub subsampling: (u32, u32),
    /// Black, white and colour range (ST 377-1 G.2.x of CDCI).
    pub levels: (u32, u32, u32),
    pub transfer: Option<Ul>,
    pub primaries: Option<Ul>,
    pub equations: Option<Ul>,
    /// SMPTE signal standard (ST 377-1 G.2.33): 4 = ST 274, 5 = ST 296, 0 = none.
    pub signal_standard: u8,
    /// Bytes of every frame, when they are all of one size.
    pub constant: Option<u32>,
    /// An RGBA descriptor in place of the CDCI one (ST 377-1 G.4): then `depth`, `subsampling` and `levels` are not written.
    pub rgba: Option<Rgba>,
}
/// What an RGBA descriptor says (ST 377-1 G.4; register: PixelLayout, ComponentMaxRef, ComponentMinRef).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub min: u32,
    pub max: u32,
    /// (component code, bits) of every component in order (ST 377-1:2019 G.2.40; `j2k::RGB`, `j2k::XYZ`).
    pub layout: Vec<(u8, u8)>,
}
/// A data track: clip wrapped (ST 429-5: the XML of timed text), or a piece for every frame beside others (ST 436).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    /// The key of its descriptor set, the essence container label and the key of its element.
    pub descriptor: Ul,
    pub container: Ul,
    pub element: Ul,
}
/// Ancillary data of every frame (ST 436), in content packages beside pictures and sound.
pub fn ancillary() -> Data {
    Data { descriptor: labels::ANC_DESCRIPTOR, container: labels::ANC_CONTAINER, element: labels::element(labels::DATA_ITEM, 1, labels::ANC_FRAME, 1) }
}
/// A sub-descriptor set (ST 377-1 G.1 SubDescriptors): its key and properties, each under a dynamic tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sub {
    pub key: Ul,
    pub props: Vec<(Ul, Vec<u8>)>,
}
/// A sound track of PCM in wave form (ST 382).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sound {
    pub channels: u32,
    pub bits: u32,
    pub rate: u32,
}
#[derive(Clone, Debug)]
pub enum Track {
    Picture(Picture),
    Sound(Sound),
    Data(Data),
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Timecode {
    /// Frames since midnight.
    pub start: i64,
    /// 24, 25, 30, 50, 60 …
    pub base: u16,
    pub drop: bool,
}
/// AMWA AS-11 core metadata (register: DM_AS_11_Core_Framework), on a static track of the material package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct As11 {
    pub series_title: String,
    pub programme_title: String,
    pub episode_title_number: String,
    pub shim_name: String,
    pub shim_version: (u8, u8),
    /// AS_11_Audio_Track_Layout_Enum: 0 = EBU R 48 1a, 3 = 2a …
    pub audio_track_layout: u8,
    /// ISO 639-2.
    pub primary_audio_language: String,
    pub closed_captions_present: bool,
}
#[derive(Clone, Debug)]
pub struct Description {
    pub pattern: Pattern,
    /// Frames a second: the edit rate of pictures and of the time code (a track of sound alone in OP-Atom is edited by its samples).
    pub rate: Rate,
    pub tracks: Vec<Track>,
    pub timecode: Option<Timecode>,
    pub name: String,
    /// Identification (ST 377-1 A.3).
    pub company: String,
    pub product: String,
    pub version: String,
    pub product_uid: [u8; 16],
    /// Year, month, day, hour, minute, second (UTC).
    pub when: (u16, u8, u8, u8, u8, u8),
    /// Instance and package ids are made from it, so that the same input gives the same bytes.
    pub seed: [u8; 16],
    pub as11: Option<As11>,
    pub wrapping: Wrapping,
    /// The material number of the top-level file package, where a package names the file by it (ST 429-3 9.3, ST 2067-2); else of `seed`.
    pub package_id: Option<[u8; 16]>,
    /// Header metadata in the header partition alone (ST 429-3 9.1); else the footer holds it too.
    pub header_only: bool,
    /// Properties of the descriptor of track k under dynamic tags (other mappings: ChannelAssignment, the timed text's …).
    pub extra: Vec<(usize, Ul, Vec<u8>)>,
    /// Sub-descriptors of track k (ST 422 JPEG 2000, ST 377-4 labels of channels, ST 429-5 resources).
    pub subs: Vec<(usize, Sub)>,
    /// The labels of MXF Interop, which Interop DCPs have: OP-Atom of version 01h and SubDescriptors of version 02h (as asdcplib's MDD.cpp
    /// names them: MXFInterop_OPAtom, MXFInterop_GenericDescriptor_SubDescriptors).
    pub interop: bool,
    pub layout: Layout,
}
/// How the essence of a file is sealed: AES-128 with chained blocks, HMAC-SHA-1 over each element (the cryptographic framework of ST 429-6). No key is in it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Crypt {
    /// What every element names.
    pub context: [u8; 16],
    /// The name of the key.
    pub key_id: [u8; 16],
}

/// One edit unit at a time (OP1a), or the bytes of the one track (OP-Atom); `finish` writes footer, index and the header again.
pub struct Writer<W: Write + Seek = File> {
    f: io::BufWriter<W>,
    d: Description,
    /// Every element is an encrypted triplet (ST 429-6): what comes is sealed already, and this says how.
    crypt: Option<Crypt>,
    meta: sets::Ids,
    /// Bytes written; where the header partition pack, the body partition and the essence begin.
    at: u64,
    header_len: u64,
    body_at: u64,
    /// OP1a: offset of every content package in the essence container, and those of its slices.
    entries: Vec<(u64, Vec<u32>)>,
    /// Edit units written; OP-Atom: bytes of the essence.
    units: u64,
    bytes: u64,
    /// Clip wrapping: where the 8 bytes of the length of the clip are, and whether it is closed.
    clip_len_at: u64,
    clip_closed: bool,
    /// Generic stream partitions (ST 410): their body SIDs.
    streams: Vec<u32>,
    /// Every partition after the header: its body SID and where it begins.
    parts: Vec<(u32, u64)>,
    /// Bytes of the essence container so far; the first edit unit of the body partition that is open.
    stream: u64,
    part_from: u64,
}
impl Writer<File> {
    pub fn create(path: &Path, d: Description) -> io::Result<Writer<File>> {
        Writer::new(File::create(path)?, d)
    }
}
impl<W: Write + Seek> Writer<W> {
    pub fn new(out: W, d: Description) -> io::Result<Writer<W>> {
        Writer::sealed(out, d, None)
    }
    /// The same of essence that comes sealed.
    pub fn sealed(out: W, d: Description, crypt: Option<Crypt>) -> io::Result<Writer<W>> {
        if d.tracks.is_empty() || (d.pattern == Pattern::Atom || d.wrapping == Wrapping::Clip) && d.tracks.len() != 1 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "OP-Atom and clip wrapping hold one track, OP1a at least one"));
        }
        if matches!(d.tracks[0], Track::Data(_)) && d.wrapping != Wrapping::Clip {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "data is clip wrapped"));
        }
        let f = io::BufWriter::with_capacity(1 << 20, out);
        let meta = sets::Ids::new(&d);
        let mut w = Writer {
            f,
            d,
            crypt,
            meta,
            at: 0,
            header_len: 0,
            body_at: 0,
            entries: vec![],
            units: 0,
            bytes: 0,
            clip_len_at: 0,
            clip_closed: false,
            streams: vec![],
            parts: vec![],
            stream: 0,
            part_from: 0,
        };
        let head = w.header(false);
        w.put(&head)?;
        w.header_len = head.len() as u64;
        w.body_at = w.at;
        w.begin_part(&Pack { body_sid: 1, ..Pack::of(labels::BODY) }, &[])?;
        if w.d.wrapping == Wrapping::Clip {
            let mut k = w.written_key(0).to_vec();
            k.push(0x87);
            w.put(&k)?;
            w.clip_len_at = w.at;
            w.put(&[0; 7])?;
        }
        w.f.flush()?;
        Ok(w)
    }
    /// OP1a: a content package, the picture of a frame and the sound of every sound track during it (ST 379-2 8.3, in the order of the
    /// tracks). The sound of frame n is `samples(n)` samples long.
    pub fn frame(&mut self, elements: &[&[u8]]) -> io::Result<()> {
        if self.d.wrapping != Wrapping::Frame || elements.len() != self.d.tracks.len() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a content package has one element for every track"));
        }
        self.spacing(false)?;
        let cp = self.stream;
        let mut slices = vec![];
        let mut variable = false;
        let mut o = 0u64;
        for (k, e) in elements.iter().enumerate() {
            if variable {
                slices.push(o as u32);
            }
            let mut klv = self.written_key(k).to_vec();
            // (four bytes of length are the form of most mappings; a picture of 16 MB and more, and ProRes: RDD 44 6.2.2, has five)
            if e.len() >= 1 << 24 || matches!(self.d.layout, Layout::ProRes { .. }) {
                klv.push(0x84);
                klv.extend(u32::try_from(e.len()).map_err(|_| io::Error::other("a picture of more than 4 GB"))?.to_be_bytes());
            } else {
                klv.extend(ber4(e.len()));
            }
            self.put(&klv)?;
            self.put(e)?;
            o += (klv.len() + e.len()) as u64;
            variable |= !self.constant(k);
        }
        self.entries.push((cp, slices));
        self.stream += o;
        self.units += 1;
        Ok(())
    }
    /// A partition of the body (or the footer) begins here, with what lies in it before the essence.
    fn begin_part(&mut self, p: &Pack, inside: &[u8]) -> io::Result<()> {
        let at = self.at;
        let pack = self.pack(&Pack { this: at, prev: self.parts.last().map_or(0, |x| x.1), ..*p });
        self.put(&pack)?;
        self.put(inside)?;
        self.parts.push((p.body_sid, at));
        Ok(())
    }
    /// The body partition that is open is full (or the essence is complete: `last`): its index, as the layout has it, and the next partition.
    fn spacing(&mut self, last: bool) -> io::Result<()> {
        let (spacing, follows) = match self.d.layout {
            Layout::Plain => return Ok(()),
            Layout::Imf { spacing } => (spacing, true),
            Layout::ProRes { spacing } => (spacing, false),
        };
        if self.d.wrapping == Wrapping::Frame && self.units - self.part_from < spacing.max(1) && !last {
            return Ok(());
        }
        let index = self.index(self.part_from);
        let body = Pack { body_sid: 1, body_offset: self.stream, ..Pack::of(labels::BODY) };
        if follows {
            self.begin_part(&Pack { index: index.len() as u64, index_sid: 2, ..Pack::of(labels::BODY) }, &index)?;
            if !last {
                self.begin_part(&body, &[])?;
            }
        } else if !last {
            self.begin_part(&Pack { index: index.len() as u64, index_sid: 2, ..body }, &index)?;
        }
        self.part_from = self.units;
        Ok(())
    }
    /// Clip wrapping: more of the clip, `units` edit units of it.
    pub fn append(&mut self, bytes: &[u8], units: u64) -> io::Result<()> {
        if self.d.wrapping != Wrapping::Clip || self.clip_closed {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "frame wrapping takes whole content packages"));
        }
        match &self.d.tracks[0] {
            Track::Picture(p) if p.constant.is_none() => self.entries.push((self.bytes, vec![])),
            // (ST 429-5 7.2: one entry, at the beginning of the element)
            Track::Data(_) if self.entries.is_empty() => self.entries.push((0, vec![])),
            _ => {}
        }
        self.put(bytes)?;
        self.bytes += bytes.len() as u64;
        self.units += units;
        Ok(())
    }
    pub fn units(&self) -> u64 {
        self.units
    }
    /// What has been written so far reaches the file, so that it can be read while it grows.
    pub fn flush(&mut self) -> io::Result<()> {
        self.f.flush()
    }
    /// The clip is complete: its length is written in its place.
    fn close_clip(&mut self) -> io::Result<()> {
        if self.d.wrapping == Wrapping::Clip && !self.clip_closed {
            let len = self.bytes;
            self.f.flush()?;
            let end = self.at;
            let file = self.f.get_mut();
            file.seek(SeekFrom::Start(self.clip_len_at))?;
            file.write_all(&len.to_be_bytes()[1..])?;
            file.seek(SeekFrom::Start(end))?;
            self.clip_closed = true;
        }
        Ok(())
    }
    /// A resource in a generic stream partition of its own after the essence (ST 410; ST 429-5 6: one KLV of the default generic stream data
    /// element right after the partition pack, a body SID of its own, in the random index pack, not indexed). The essence is complete then.
    pub fn resource(&mut self, sid: u32, bytes: &[u8]) -> io::Result<()> {
        // (1 is the essence's, 2 the index's: ST 377-1 says every SID of a file is another)
        if sid < 3 || self.streams.contains(&sid) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a resource has a body SID of its own, above 2"));
        }
        self.close_clip()?;
        self.begin_part(&Pack { status: labels::GENERIC_STREAM, body_sid: sid, ..Pack::of(labels::BODY) }, &[])?;
        let mut klv = if self.crypt.is_some() { labels::CRYPT_ESSENCE } else { labels::GENERIC_STREAM_DATA }.to_vec();
        klv.extend(ber8(bytes.len() as u64));
        self.put(&klv)?;
        self.put(bytes)?;
        self.streams.push(sid);
        Ok(())
    }
    /// Footer with the index (and the complete metadata, unless the header alone has it), the random index pack, then the header once more.
    /// Returns the size of the file and where it was written.
    pub fn finish(mut self) -> io::Result<(u64, W)> {
        self.close_clip()?;
        self.spacing(true)?;
        let footer_at = self.at;
        let meta = if self.d.header_only { vec![] } else { self.metadata(true) };
        // (a track file of IMF has its index in partitions of its own)
        let index = if matches!(self.d.layout, Layout::Imf { .. }) { vec![] } else { self.index(0) };
        let mut inside = meta.clone();
        inside.extend(&index);
        let index_sid = if index.is_empty() { 0 } else { 2 };
        self.begin_part(&Pack { header: meta.len() as u64, index: index.len() as u64, index_sid, ..Pack::of(labels::FOOTER) }, &inside)?;
        // ST 377-1 12: every partition, with the overall length at its end
        let mut rip = vec![];
        for (sid, at) in std::iter::once(&(0u32, 0u64)).chain(&self.parts) {
            rip.extend(sid.to_be_bytes());
            rip.extend(at.to_be_bytes());
        }
        let total = 16 + 4 + rip.len() + 4;
        let mut pack = labels::RIP.to_vec();
        pack.extend(ber4(rip.len() + 4));
        pack.extend(rip);
        pack.extend((total as u32).to_be_bytes());
        self.put(&pack)?;
        self.f.flush()?;
        let size = self.at;
        // the header, closed and complete, where the open one was
        let head = self.header_at(true, footer_at);
        if head.len() as u64 != self.header_len {
            return Err(io::Error::other("the header changed its size"));
        }
        let mut file = self.f.into_inner().map_err(|e| e.into_error())?;
        // the partitions of the body say where the footer is
        for (_, at) in self.parts.iter().filter(|x| x.1 < footer_at) {
            file.seek(SeekFrom::Start(at + FOOTER_IN_PACK))?;
            file.write_all(&footer_at.to_be_bytes())?;
        }
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&head)?;
        file.flush()?;
        Ok((size, file))
    }
    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.f.write_all(b)?;
        self.at += b.len() as u64;
        Ok(())
    }
    fn constant(&self, k: usize) -> bool {
        matches!(&self.d.tracks[k], Track::Picture(p) if p.constant.is_some())
    }
    fn clip(&self) -> bool {
        self.d.wrapping == Wrapping::Clip
    }
    /// ST 379-2 Table 3: picture elements are counted among the pictures, sound among the sound; numbers from 1.
    fn element_key(&self, k: usize) -> Ul {
        let clip = self.clip();
        let pictures = self.d.tracks.iter().filter(|t| matches!(t, Track::Picture(_))).count() as u8;
        let sounds = self.d.tracks.iter().filter(|t| matches!(t, Track::Sound(_))).count() as u8;
        let before = |pic: bool| self.d.tracks[..k].iter().filter(|t| if pic { matches!(t, Track::Picture(_)) } else { matches!(t, Track::Sound(_)) }).count() as u8;
        match &self.d.tracks[k] {
            Track::Picture(p) => {
                labels::element(labels::PICTURE_ITEM, pictures, if clip { p.element.1 } else { p.element.0 }, before(true) + 1)
            }
            Track::Sound(_) => {
                labels::element(labels::SOUND_ITEM, sounds, if clip { labels::WAVE_CLIP } else { labels::WAVE_FRAME }, before(false) + 1)
            }
            Track::Data(d) => d.element,
        }
    }
    /// The key that an element of track k has where nothing is sealed (a sealed one names it inside).
    pub fn source_key(&self, k: usize) -> Ul {
        self.element_key(k)
    }
    fn written_key(&self, k: usize) -> Ul {
        if self.crypt.is_some() { labels::CRYPT_ESSENCE } else { self.element_key(k) }
    }
    fn header(&self, done: bool) -> Vec<u8> {
        self.header_at(done, 0)
    }
    /// Header partition pack and the metadata (with the fill after it that a track file of IMF has: ST 2067-5 5.1.1, 14).
    fn header_at(&self, done: bool, footer: u64) -> Vec<u8> {
        let mut meta = self.metadata(done);
        if matches!(self.d.layout, Layout::Imf { .. }) {
            meta.extend(labels::FILL);
            meta.extend(ber4(8192));
            meta.resize(meta.len() + 8192, 0);
        }
        let status = if done { labels::CLOSED_COMPLETE } else { labels::OPEN_INCOMPLETE };
        let mut o = self.pack(&Pack { status, header: meta.len() as u64, ..Pack::of(labels::HEADER) });
        // (the footer is known at the end; the pack has the same size either way)
        let at = FOOTER_IN_PACK as usize;
        o[at..at + 8].copy_from_slice(&footer.to_be_bytes());
        o.extend(meta);
        o
    }
    /// ST 377-1 Table 5.
    fn pack(&self, p: &Pack) -> Vec<u8> {
        let mut v = vec![];
        v.extend(1u16.to_be_bytes());
        v.extend(3u16.to_be_bytes());
        // KAG of one byte: nothing is aligned
        v.extend(1u32.to_be_bytes());
        v.extend(p.this.to_be_bytes());
        v.extend(p.prev.to_be_bytes());
        // (the footer says where it is; what comes before it is told when it is known)
        v.extend((if p.kind == labels::FOOTER { p.this } else { 0 }).to_be_bytes());
        v.extend(p.header.to_be_bytes());
        v.extend(p.index.to_be_bytes());
        v.extend(p.index_sid.to_be_bytes());
        v.extend(p.body_offset.to_be_bytes());
        v.extend(p.body_sid.to_be_bytes());
        v.extend(self.op());
        v.extend(batch(&self.containers()));
        let mut o = labels::partition(p.kind, p.status).to_vec();
        o.extend(ber4(v.len()));
        o.extend(v);
        o
    }
    fn op(&self) -> Ul {
        match self.d.pattern {
            Pattern::Op1a if self.d.layout != Layout::Plain => labels::OP1A_ONE_TRACK,
            Pattern::Op1a => labels::OP1A,
            Pattern::Atom if self.d.interop => labels::OP_ATOM_INTEROP,
            Pattern::Atom => labels::OP_ATOM,
        }
    }
    /// Essence container labels of the tracks (ST 377-1 7.1, EssenceContainers).
    fn containers(&self) -> Vec<Ul> {
        if self.crypt.is_some() {
            return vec![labels::CRYPT_CONTAINER];
        }
        let mut v: Vec<Ul> = self.d.tracks.iter().map(|t| self.container(t)).collect();
        v.dedup();
        v
    }
    fn container(&self, t: &Track) -> Ul {
        let clip = self.clip();
        match t {
            Track::Picture(p) => {
                if clip {
                    p.container.1
                } else {
                    p.container.0
                }
            }
            Track::Sound(_) => {
                if clip {
                    labels::WAVE_CONTAINER_CLIP
                } else {
                    labels::WAVE_CONTAINER_FRAME
                }
            }
            Track::Data(d) => d.container,
        }
    }
    /// Primer pack and the header metadata sets; durations -1 until it is `done`.
    fn metadata(&self, done: bool) -> Vec<u8> {
        sets::build(self, done)
    }
    /// The index of the edit units from `from` on. ST 377-1 11: segments of at most 4096 entries, so that every array fits a local length of two bytes.
    fn index(&self, from: u64) -> Vec<u8> {
        let mut o = vec![];
        let rate = match (&self.d.tracks[0], self.d.wrapping) {
            (Track::Sound(s), Wrapping::Clip) => Rate { num: s.rate, den: 1 },
            _ => self.d.rate,
        };
        let segment =
            |o: &mut Vec<u8>, start: u64, dur: u64, unit_bytes: u32, slices: u8, deltas: &[(u8, u32)], entries: &[u8], uid: [u8; 16]| {
                let mut s = Tags::default();
                s.put(0x3c0a, &uid);
                s.put(0x3f0b, &rational(rate));
                s.put(0x3f0c, &(start as i64).to_be_bytes());
                s.put(0x3f0d, &(dur as i64).to_be_bytes());
                s.put(0x3f05, &unit_bytes.to_be_bytes());
                s.put(0x3f06, &2u32.to_be_bytes());
                s.put(0x3f07, &1u32.to_be_bytes());
                s.put(0x3f08, &[slices]);
                if !deltas.is_empty() {
                    let mut d = vec![];
                    d.extend((deltas.len() as u32).to_be_bytes());
                    d.extend(6u32.to_be_bytes());
                    for (slice, delta) in deltas {
                        d.extend([0, *slice]);
                        d.extend(delta.to_be_bytes());
                    }
                    s.put(0x3f09, &d);
                }
                if unit_bytes == 0 {
                    s.put(0x3f0a, entries);
                }
                o.extend(s.set(labels::INDEX_SEGMENT));
            };
        match self.d.wrapping {
            Wrapping::Clip => {
                let unit = match &self.d.tracks[0] {
                    Track::Picture(p) => p.constant,
                    Track::Sound(s) => Some(s.channels * s.bits.div_ceil(8)),
                    // (ST 429-5 7.2: one entry at the element, no unit of a size)
                    Track::Data(_) => None,
                };
                match unit {
                    Some(u) => segment(&mut o, 0, self.units, u, 0, &[], &[], self.meta.uid(9000)),
                    None => self.entry_segments(&mut o, from, 0, &[], &segment),
                }
            }
            Wrapping::Frame => {
                // the picture at the beginning of the package; every element after one of changing size begins a slice
                let (mut deltas, mut slice, mut off, mut variable) = (vec![], 0u8, 0u32, false);
                for k in 0..self.d.tracks.len() {
                    if variable {
                        slice += 1;
                        off = 0;
                    }
                    deltas.push((slice, off));
                    if let Track::Picture(p) = &self.d.tracks[k] {
                        off += 20 + p.constant.unwrap_or(0);
                    }
                    variable |= !self.constant(k);
                }
                self.entry_segments(&mut o, from, slice, &deltas, &segment);
            }
        }
        o
    }
    #[allow(clippy::type_complexity)]
    fn entry_segments(
        &self,
        o: &mut Vec<u8>,
        from: u64,
        slices: u8,
        deltas: &[(u8, u32)],
        segment: &dyn Fn(&mut Vec<u8>, u64, u64, u32, u8, &[(u8, u32)], &[u8], [u8; 16]),
    ) {
        let len = 11 + 4 * slices as usize;
        let entries = &self.entries[(from as usize).min(self.entries.len())..];
        for (k, part) in entries.chunks(4096).enumerate() {
            let start = from + k as u64 * 4096;
            let mut e = vec![];
            e.extend((part.len() as u32).to_be_bytes());
            e.extend((len as u32).to_be_bytes());
            for (at, s) in part {
                // no temporal offset, no key frame offset; every unit stands alone (random access)
                e.extend([0, 0, 0x80]);
                e.extend(at.to_be_bytes());
                for k in 0..slices as usize {
                    e.extend(s.get(k).copied().unwrap_or(0).to_be_bytes());
                }
            }
            segment(o, start, part.len() as u64, 0, slices, deltas, &e, self.meta.uid(9000 + start));
        }
        if entries.is_empty() {
            segment(o, from, 0, 0, slices, deltas, &[0, 0, 0, 0, 0, 0, 0, len as u8], self.meta.uid(9000));
        }
    }
}
/// A partition pack (ST 377-1 Table 5), as far as it differs from file to file.
#[derive(Copy, Clone)]
struct Pack {
    kind: u8,
    status: u8,
    this: u64,
    prev: u64,
    header: u64,
    index: u64,
    index_sid: u32,
    body_offset: u64,
    body_sid: u32,
}
impl Pack {
    fn of(kind: u8) -> Pack {
        Pack { kind, status: labels::CLOSED_COMPLETE, this: 0, prev: 0, header: 0, index: 0, index_sid: 0, body_offset: 0, body_sid: 0 }
    }
}
/// Where a pack says where the footer is: after its key and length, the versions, the KAG, this and the previous partition.
const FOOTER_IN_PACK: u64 = 16 + 4 + 2 + 2 + 4 + 8 + 8;
/// A local set: 2-byte tags with 2-byte lengths (ST 377-1 9.3).
#[derive(Default)]
pub(crate) struct Tags(Vec<u8>);
impl Tags {
    pub(crate) fn put(&mut self, tag: u16, v: &[u8]) {
        self.0.extend(tag.to_be_bytes());
        self.0.extend((v.len() as u16).to_be_bytes());
        self.0.extend(v);
    }
    pub(crate) fn set(self, key: Ul) -> Vec<u8> {
        let mut o = key.to_vec();
        o.extend(ber4(self.0.len()));
        o.extend(self.0);
        o
    }
}
/// BER long form of four bytes (83h …): ST 379-2 and ST 2019-4 6.2 for frame wrapping.
pub(crate) fn ber4(n: usize) -> [u8; 4] {
    let b = (n as u32).to_be_bytes();
    [0x83, b[1], b[2], b[3]]
}
/// BER long form of eight bytes (87h …).
pub(crate) fn ber8(n: u64) -> [u8; 8] {
    let b = n.to_be_bytes();
    [0x87, b[1], b[2], b[3], b[4], b[5], b[6], b[7]]
}
/// A batch: count, size of one, the items (ST 377-1 4.3).
pub(crate) fn batch<T: AsRef<[u8]>>(items: &[T]) -> Vec<u8> {
    let mut o = vec![];
    o.extend((items.len() as u32).to_be_bytes());
    o.extend((items.first().map_or(16, |x| x.as_ref().len()) as u32).to_be_bytes());
    for i in items {
        o.extend(i.as_ref());
    }
    o
}
pub(crate) fn rational(r: Rate) -> [u8; 8] {
    let mut o = [0u8; 8];
    o[..4].copy_from_slice(&r.num.to_be_bytes());
    o[4..].copy_from_slice(&r.den.to_be_bytes());
    o
}
#[cfg(test)]
mod tests;
