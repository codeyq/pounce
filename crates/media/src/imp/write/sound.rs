//! Sound files: AIFF, M4A (AAC, Apple Lossless), FLAC and MP3, with their tags. Encoders are AudioToolbox's, in software; of MP3, which the system has
//! none of, it is `pn-mp3`. (WAV is written by the mixer itself; its tags come from here.)
use super::audio_enc::{self, Block, Converter};
use super::mux::{Brand, Media, Muxer, Track};
use crate::{AudioCodec, SoundFormat, SoundSettings, SoundWriter, WriterSettings};
use objc2_audio_toolbox::*;
use objc2_core_audio_types::*;
use pn_base::*;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

type Tags = [(String, String)];

/// An encoder for a format is there.
fn has_encoder(id: u32) -> bool {
    let mut n = 0u32;
    // SAFETY: the specifier is a format id of the size that is given; the size is written.
    let r = unsafe { AudioFormatGetPropertyInfo(kAudioFormatProperty_Encoders, 4, NonNull::from(&id).as_ptr().cast(), NonNull::from(&mut n)) };
    r == 0 && n > 0
}
pub fn can_write(f: SoundFormat) -> bool {
    static FLAC: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    match f {
        SoundFormat::Flac => *FLAC.get_or_init(|| has_encoder(kAudioFormatFLAC)),
        _ => true,
    }
}
pub fn create(path: &Path, s: &SoundSettings) -> Result<Box<dyn SoundWriter>> {
    ensure!((8000..=384_000).contains(&s.rate) && (1..=2).contains(&s.channels), "{} Hz with {} channels is not supported", s.rate, s.channels);
    ensure!(can_write(s.format), "this Mac has no encoder for {:?}", s.format);
    Ok(match s.format {
        SoundFormat::Wav => bail!("WAV files are written by the mixer"),
        SoundFormat::Aiff => Box::new(Aiff::new(path, s)?),
        SoundFormat::M4a => Box::new(M4a::new(path, s)?),
        SoundFormat::Flac => Box::new(Flac::new(path, s)?),
        SoundFormat::Mp3 => Box::new(Mp3::new(path, s)?),
    })
}
pub fn problem(s: &SoundSettings) -> Option<String> {
    let f = s.format;
    if !can_write(f) {
        return Some(format!("this Mac has no encoder for {}; choose AAC or Apple Lossless (.m4a), FLAC, WAV or AIFF", f.name()));
    }
    if !f.takes(s.codec) {
        return Some(match f {
            SoundFormat::Wav | SoundFormat::Aiff => format!("{} files hold PCM; choose 16, 24 or 32 bit PCM", f.name()),
            SoundFormat::M4a => "M4A files hold AAC or Apple Lossless; choose one of them, or WAV for PCM".into(),
            SoundFormat::Flac => "FLAC files hold 16 or 24 bit; choose PCM 16 bit or PCM 24 bit".into(),
            SoundFormat::Mp3 => "there is no sound codec; choose AAC for the bit rate of MP3".into(),
        });
    }
    let (rate, ch) = (s.rate, s.channels);
    let e = match (f, s.codec) {
        (SoundFormat::Wav | SoundFormat::Aiff, _) => return None,
        (SoundFormat::Flac, c) => Converter::raw(kAudioFormatFLAC, if c == AudioCodec::Pcm16 { kAppleLosslessFormatFlag_16BitSourceData } else { kAppleLosslessFormatFlag_24BitSourceData }, 4096, rate, ch, 0).err(),
        (SoundFormat::Mp3, _) => return pn_mp3::Encoder::new(rate, ch, s.bitrate / 1000).err(),
        (SoundFormat::M4a, c) => {
            let w = WriterSettings { audio: c, audio_rate: rate, audio_channels: ch, audio_bitrate: s.bitrate, ..Default::default() };
            audio_enc::Encoder::new(&w).err()
        }
    };
    e.map(|e| format!("{e:#}"))
}
fn output(path: &Path, s: &SoundSettings) -> Result<std::io::BufWriter<Output>> {
    Ok(std::io::BufWriter::with_capacity(1 << 20, Output::create(path, s.taken)?))
}
fn commit(mut f: std::io::BufWriter<Output>) -> Result<(u64, PathBuf)> {
    f.flush()?;
    let at = f.into_inner().map_err(|e| e.into_error())?.commit()?;
    Ok((std::fs::metadata(&at)?.len(), at))
}
/// Plain name of a tag: "com.apple.quicktime.title" is "title".
fn plain(k: &str) -> &str {
    k.strip_prefix("com.apple.quicktime.").unwrap_or(k)
}

// ------------------------------------------------------------------ tags
/// ID3v2.4, the whole tag.
pub fn id3(tags: &Tags, cover: &[u8]) -> Vec<u8> {
    let safe = |n: usize| [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f];
    let mut body = vec![];
    let mut frame = |id: &[u8; 4], data: Vec<u8>| {
        body.extend(id);
        body.extend(safe(data.len()));
        body.extend([0, 0]);
        body.extend(data);
    };
    for (k, v) in tags {
        let text = || [&[3u8], v.as_bytes()].concat();
        match plain(k) {
            "title" => frame(b"TIT2", text()),
            "artist" | "author" => frame(b"TPE1", text()),
            "album" => frame(b"TALB", text()),
            "genre" => frame(b"TCON", text()),
            "date" | "creationdate" => frame(b"TDRC", text()),
            "copyright" => frame(b"TCOP", text()),
            "software" | "encoder" => frame(b"TSSE", text()),
            "comment" => frame(b"COMM", [b"\x03und\0".as_slice(), v.as_bytes()].concat()),
            x => frame(b"TXXX", [&[3u8], x.as_bytes(), &[0], v.as_bytes()].concat()),
        }
    }
    if let Some(mime) = mime(cover) {
        frame(b"APIC", [&[3u8], mime.as_bytes(), &[0, 3, 0], cover].concat());
    }
    if body.is_empty() {
        return vec![];
    }
    [b"ID3\x04\0\0".as_slice(), &safe(body.len()), &body].concat()
}
fn mime(cover: &[u8]) -> Option<&'static str> {
    match cover {
        [0xff, 0xd8, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        _ => None,
    }
}
/// Chunks of a WAV file that follow its sound: LIST INFO, and everything once more as ID3.
pub fn wav_tags(tags: &Tags, cover: &[u8]) -> Vec<u8> {
    let chunk = |id: &[u8], data: &[u8]| {
        let mut o = [id, &(data.len() as u32).to_le_bytes(), data].concat();
        if data.len() % 2 == 1 {
            o.push(0)
        }
        o
    };
    let mut info = b"INFO".to_vec();
    for (k, v) in tags {
        let id = match plain(k) {
            "title" => b"INAM",
            "artist" | "author" => b"IART",
            "album" => b"IPRD",
            "genre" => b"IGNR",
            "date" | "creationdate" => b"ICRD",
            "copyright" => b"ICOP",
            "software" | "encoder" => b"ISFT",
            "comment" => b"ICMT",
            _ => continue,
        };
        info.extend(chunk(id, &[v.as_bytes(), &[0]].concat()));
    }
    let mut out = if info.len() > 4 { chunk(b"LIST", &info) } else { vec![] };
    let id3 = id3(tags, cover);
    if !id3.is_empty() {
        out.extend(chunk(b"id3 ", &id3))
    }
    out
}

// ------------------------------------------------------------------ AIFF
struct Aiff {
    f: std::io::BufWriter<Output>,
    s: SoundSettings,
    bits: u32,
    frames: u64,
    bytes: u64,
    dither: Dither,
}
/// Triangular dither for 16 bit, the same noise every time.
struct Dither(u32);
impl Dither {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn next(&mut self) -> f32 {
        self.unit() + self.unit() - 1.0
    }
}
/// 80-bit extended number of a sample rate.
fn extended(rate: u32) -> [u8; 10] {
    let e = 31 - rate.leading_zeros();
    let m = (rate as u64) << (63 - e);
    let mut o = [0; 10];
    o[..2].copy_from_slice(&(16383 + e as u16).to_be_bytes());
    o[2..].copy_from_slice(&m.to_be_bytes());
    o
}
fn be_chunk(id: &[u8], data: &[u8]) -> Vec<u8> {
    let mut o = [id, &(data.len() as u32).to_be_bytes(), data].concat();
    if data.len() % 2 == 1 {
        o.push(0)
    }
    o
}
impl Aiff {
    fn new(path: &Path, s: &SoundSettings) -> Result<Aiff> {
        let bits = match s.codec {
            AudioCodec::Pcm16 => 16,
            AudioCodec::Pcm24 => 24,
            AudioCodec::Pcm32f => 32,
            _ => bail!("AIFF files hold PCM; choose 16, 24 or 32 bit PCM"),
        };
        let mut a = Aiff { f: output(path, s)?, s: s.clone(), bits, frames: 0, bytes: 0, dither: Dither(0x5eed) };
        let h = a.head();
        a.f.write_all(&h)?;
        Ok(a)
    }
    fn head(&self) -> Vec<u8> {
        let float = self.bits == 32;
        let mut comm = [(self.s.channels as u16).to_be_bytes().as_slice(), &(self.frames as u32).to_be_bytes(), &(self.bits as u16).to_be_bytes(), &extended(self.s.rate)].concat();
        let mut o = vec![];
        if float {
            comm.extend(b"fl32");
            // an even Pascal string
            comm.extend(b"\x0332f");
            o.extend(be_chunk(b"FVER", &0xA280_5140u32.to_be_bytes()));
        }
        o.extend(be_chunk(b"COMM", &comm));
        o.extend(b"SSND");
        o.extend((self.bytes as u32 + 8).to_be_bytes());
        o.extend([0; 8]);
        let tail = self.tail();
        let size = 4 + o.len() as u64 + self.bytes + (self.bytes & 1) + tail.len() as u64;
        [b"FORM".as_slice(), &(size as u32).to_be_bytes(), if float { b"AIFC" } else { b"AIFF" }, &o].concat()
    }
    fn tail(&self) -> Vec<u8> {
        let mut o = vec![];
        for (k, v) in &self.s.tags {
            let id = match plain(k) {
                "title" => b"NAME",
                "artist" | "author" => b"AUTH",
                "copyright" => b"(c) ",
                "comment" => b"ANNO",
                _ => continue,
            };
            o.extend(be_chunk(id, v.as_bytes()));
        }
        let id3 = id3(&self.s.tags, &self.s.cover);
        if !id3.is_empty() {
            o.extend(be_chunk(b"ID3 ", &id3));
        }
        o
    }
}
impl SoundWriter for Aiff {
    fn write(&mut self, x: &[f32]) -> Result<()> {
        ensure!(self.bytes + (x.len() as u64) * 4 < u32::MAX as u64 - (64 << 20), "AIFF files end at 4 GB: choose WAV");
        let mut o = Vec::with_capacity(x.len() * 4);
        for v in x {
            match self.bits {
                16 => o.extend(((*v * 32768.0 + self.dither.next()).round().clamp(-32768.0, 32767.0) as i16).to_be_bytes()),
                24 => o.extend(&((*v as f64 * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32).to_be_bytes()[1..]),
                _ => o.extend(v.to_be_bytes()),
            }
        }
        self.f.write_all(&o)?;
        self.bytes += o.len() as u64;
        self.frames += (x.len() / self.s.channels as usize) as u64;
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<(u64, PathBuf)> {
        if self.bytes & 1 == 1 {
            self.f.write_all(&[0])?;
        }
        let tail = self.tail();
        self.f.write_all(&tail)?;
        self.f.seek(SeekFrom::Start(0))?;
        let h = self.head();
        self.f.write_all(&h)?;
        commit(self.f)
    }
}

// ------------------------------------------------------------------ M4A
struct M4a {
    m: Option<Muxer>,
    enc: audio_enc::Encoder,
    packets: i64,
    unit: i64,
}
impl M4a {
    fn new(path: &Path, s: &SoundSettings) -> Result<M4a> {
        ensure!(matches!(s.codec, AudioCodec::Aac | AudioCodec::Alac), "M4A files hold AAC or Apple Lossless");
        let w = WriterSettings { audio: s.codec, audio_rate: s.rate, audio_channels: s.channels, audio_bitrate: s.bitrate, ..Default::default() };
        let enc = audio_enc::Encoder::new(&w)?.context("no audio codec")?;
        let mut m = Muxer::create(path, Brand::Mp4, true, 256 << 10, s.taken)?;
        m.audio_only = true;
        m.metadata = s.tags.clone();
        m.cover = s.cover.clone();
        m.chapters = s.chapters.clone();
        let mut t = Track::new(Media::Audio, s.rate, 1);
        t.entry = audio_enc::entry(&w, &enc, Brand::Mp4, None);
        if let audio_enc::Encoder::Conv(c) = &enc {
            t.unit = c.frames_per_packet;
        }
        t.roll = s.codec == AudioCodec::Aac;
        let unit = t.unit as i64;
        m.tracks.push(t);
        Ok(M4a { m: Some(m), enc, packets: 0, unit })
    }
    fn put(&mut self, b: Block) -> Result<()> {
        let m = self.m.as_mut().context("writer is closed")?;
        if let Block::Packets(v) = b {
            for d in v {
                m.sample(0, &d, self.packets * self.unit, true)?;
                self.packets += 1;
            }
        }
        Ok(())
    }
}
impl SoundWriter for M4a {
    fn write(&mut self, x: &[f32]) -> Result<()> {
        let b = self.enc.push(x)?;
        self.put(b)
    }
    fn finish(mut self: Box<Self>) -> Result<(u64, PathBuf)> {
        let (b, s) = self.enc.finish()?;
        self.put(b)?;
        let mut m = self.m.take().context("writer is closed")?;
        m.tracks[0].edit = Some((s.leading as i64, s.frames));
        m.write_chapters(s.frames as i64)?;
        m.finish()
    }
}

// ------------------------------------------------------------------ FLAC
struct Flac {
    f: std::io::BufWriter<Output>,
    s: SoundSettings,
    bits: u32,
    c: Converter,
    frames: u64,
    /// Smallest and largest packet.
    sizes: (u32, u32),
}
impl Flac {
    fn new(path: &Path, s: &SoundSettings) -> Result<Flac> {
        let (bits, flag) = match s.codec {
            AudioCodec::Pcm16 => (16, kAppleLosslessFormatFlag_16BitSourceData),
            AudioCodec::Pcm24 => (24, kAppleLosslessFormatFlag_24BitSourceData),
            _ => bail!("FLAC files hold 16 or 24 bit: choose PCM 16 bit or PCM 24 bit"),
        };
        let c = Converter::raw(kAudioFormatFLAC, flag, 4096, s.rate, s.channels, 0)?;
        let mut f = Flac { f: output(path, s)?, s: s.clone(), bits, c, frames: 0, sizes: (u32::MAX, 0) };
        let h = f.head();
        f.f.write_all(&h)?;
        Ok(f)
    }
    /// "fLaC", STREAMINFO, the comments and the cover.
    fn head(&self) -> Vec<u8> {
        let block = |kind: u8, last: bool, d: &[u8]| [&[kind | (last as u8) << 7][..], &(d.len() as u32).to_be_bytes()[1..], d].concat();
        let n = self.c.frames_per_packet as u16;
        let mut info = vec![];
        info.extend(n.to_be_bytes());
        info.extend(n.to_be_bytes());
        let (a, b) = if self.sizes.1 == 0 { (0, 0) } else { self.sizes };
        info.extend(&a.to_be_bytes()[1..]);
        info.extend(&b.to_be_bytes()[1..]);
        let x = (self.s.rate as u64) << 44 | (self.s.channels as u64 - 1) << 41 | (self.bits as u64 - 1) << 36 | (self.frames & 0xf_ffff_ffff);
        info.extend(x.to_be_bytes());
        // no signature of the sound
        info.extend([0; 16]);
        let vendor = b"Pounce";
        let mut notes = [&(vendor.len() as u32).to_le_bytes()[..], vendor].concat();
        let list: Vec<String> = self
            .s
            .tags
            .iter()
            .map(|(k, v)| {
                let k = match plain(k) {
                    "author" => "artist",
                    "creationdate" => "date",
                    "software" => "encoder",
                    x => x,
                };
                // (what a name of a comment may hold)
                let k: String = k.chars().filter(|c| matches!(c, ' '..='}') && *c != '=').collect();
                format!("{}={v}", k.to_uppercase())
            })
            .collect();
        notes.extend((list.len() as u32).to_le_bytes());
        for l in &list {
            notes.extend((l.len() as u32).to_le_bytes());
            notes.extend(l.as_bytes());
        }
        let mut out = b"fLaC".to_vec();
        out.extend(block(0, false, &info));
        match mime(&self.s.cover) {
            Some(m) => {
                out.extend(block(4, false, &notes));
                let mut p = vec![];
                p.extend(3u32.to_be_bytes());
                p.extend((m.len() as u32).to_be_bytes());
                p.extend(m.as_bytes());
                // no description; size, depth and colours as the picture says
                p.extend([0; 4 + 16]);
                p.extend((self.s.cover.len() as u32).to_be_bytes());
                p.extend(&self.s.cover);
                out.extend(block(6, true, &p));
            }
            None => out.extend(block(4, true, &notes)),
        }
        out
    }
    fn put(&mut self, v: Vec<Vec<u8>>) -> Result<()> {
        for d in v {
            self.sizes = (self.sizes.0.min(d.len() as u32), self.sizes.1.max(d.len() as u32));
            self.f.write_all(&d)?;
        }
        Ok(())
    }
}
impl SoundWriter for Flac {
    fn write(&mut self, x: &[f32]) -> Result<()> {
        self.frames += (x.len() / self.s.channels as usize) as u64;
        let v = self.c.push(x)?;
        self.put(v)
    }
    fn finish(mut self: Box<Self>) -> Result<(u64, PathBuf)> {
        let v = self.c.end()?;
        self.put(v)?;
        self.f.seek(SeekFrom::Start(0))?;
        let h = self.head();
        self.f.write_all(&h)?;
        commit(self.f)
    }
}

// ------------------------------------------------------------------ MP3
struct Mp3 {
    f: std::io::BufWriter<Output>,
    e: pn_mp3::Encoder,
    /// Where the first frame lies, which says how long everything is.
    head: u64,
    out: Vec<u8>,
}
impl Mp3 {
    fn new(path: &Path, s: &SoundSettings) -> Result<Mp3> {
        let e = pn_mp3::Encoder::new(s.rate, s.channels, s.bitrate / 1000).map_err(|e| anyhow!(e))?;
        let mut f = output(path, s)?;
        let tags = id3(&s.tags, &s.cover);
        f.write_all(&tags)?;
        f.write_all(&vec![0; e.head_len()])?;
        Ok(Mp3 { f, e, head: tags.len() as u64, out: vec![] })
    }
}
impl SoundWriter for Mp3 {
    fn write(&mut self, x: &[f32]) -> Result<()> {
        self.out.clear();
        self.e.push(x, &mut self.out);
        Ok(self.f.write_all(&self.out)?)
    }
    fn finish(self: Box<Self>) -> Result<(u64, PathBuf)> {
        let Mp3 { mut f, e, head, mut out } = *self;
        out.clear();
        let first = e.finish(&mut out);
        f.write_all(&out)?;
        f.seek(SeekFrom::Start(head))?;
        f.write_all(&first)?;
        commit(f)
    }
}
