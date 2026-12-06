//! The file around the model: RIFF, RF64 (EBU Tech 3306) and BW64 (ITU-R BS.2088-1). Chunks are found and put there; the sound stays where it is, untouched.
use crate::{Scene, read, write};
use pn_base::*;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::path::Path;

/// A size of 32 bits that says: look into `ds64`.
const SEE: u32 = u32::MAX;
/// What `ds64` has before its table (ITU-R BS.2088-1 4.1), and the same with its name and size.
const DS64: u64 = 28;
const DS64_CHUNK: u64 = DS64 + 8;
/// The largest model that is read into memory, and the most chunks and bytes before the sound.
const XML: u64 = 1 << 30;
const LIST: u64 = 1 << 24;
const CHUNKS: usize = 10_000;
const HEAD: u64 = 1 << 24;

/// How the sound is stored.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Format {
    pub rate: u32,
    pub channels: usize,
    /// Of the container of a sample.
    pub bits: u16,
    pub float: bool,
    /// Where the sound begins in the file, and how many bytes it has.
    pub offset: u64,
    pub len: u64,
}
impl Format {
    pub fn frames(&self) -> u64 {
        self.len / (self.channels as u64 * self.bits as u64 / 8).max(1)
    }
}
/// What a file has.
#[derive(Clone, Debug)]
pub struct Found {
    /// `None` where the file has no model.
    pub scene: Option<Scene>,
    /// What was left out or not understood.
    pub notes: Vec<String>,
    pub format: Format,
}
/// `at` is where the content begins, behind the name and the size.
#[derive(Clone, Copy, Debug)]
struct Chunk {
    id: [u8; 4],
    at: u64,
    len: u64,
}
impl Chunk {
    /// With the byte that makes the length even.
    fn end(&self) -> u64 {
        self.at + self.len + self.len % 2
    }
    fn filler(&self) -> bool {
        matches!(&self.id, b"JUNK" | b"junk" | b"FLLR" | b"PAD ")
    }
    fn model(&self) -> bool {
        matches!(&self.id, b"chna" | b"axml" | b"bxml")
    }
}
struct Wave {
    chunks: Vec<Chunk>,
    format: Format,
    /// Where the last chunk ends.
    end: u64,
}
fn le32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
fn le64(b: &[u8], at: usize) -> u64 {
    le32(b, at) as u64 | (le32(b, at + 4) as u64) << 32
}
fn bytes(f: &mut File, at: u64, n: u64) -> Result<Vec<u8>> {
    f.seek(SeekFrom::Start(at))?;
    let mut v = vec![];
    f.take(n).read_to_end(&mut v)?;
    Ok(v)
}
fn word(id: &[u8; 4]) -> String {
    id.iter().map(|c| if c.is_ascii_graphic() { *c as char } else { ' ' }).collect::<String>().trim().to_string()
}
impl Wave {
    fn open(f: &mut File, size: u64) -> Result<Wave> {
        let head = bytes(f, 0, 12)?;
        ensure!(
            head.len() == 12 && &head[8..] == b"WAVE" && matches!(&head[..4], b"RIFF" | b"RF64" | b"BW64"),
            "it is no WAV file (RIFF, RF64 or BW64)"
        );
        let (mut chunks, mut large, mut at): (Vec<Chunk>, Vec<u8>, u64) = (vec![], vec![], 12);
        let (mut format, mut data) = (None, None);
        // (what a recorder that was cut off wrote into the size of the whole is not asked for)
        let mut stated = match le32(&head, 4) {
            0 | SEE => size,
            n => (n as u64 + 8).min(size),
        };
        while at + 8 <= size && (at < stated || data.is_none()) {
            let h = bytes(f, at, 8)?;
            if data.is_some() && h == [0; 8] {
                // (room that was taken and never used)
                break;
            }
            let mut c = Chunk { id: [h[0], h[1], h[2], h[3]], at: at + 8, len: le32(&h, 4) as u64 };
            if c.len == SEE as u64 && large.len() as u64 >= DS64 {
                // ITU-R BS.2088-1 4.2: the sound has a place of its own there, others are in the table
                let table = large[DS64 as usize..].as_chunks::<12>().0.iter().take(le32(&large, 24) as usize);
                let mut row = table.filter(|r| r[..4] == c.id).map(|r| le64(r, 4));
                c.len = if &c.id == b"data" { Some(le64(&large, 8)) } else { row.next() }.unwrap_or(c.len);
            }
            ensure!(
                c.at.checked_add(c.len).is_some_and(|e| e <= size),
                "its chunk \"{}\" says that it has {} bytes, the file ends before that",
                word(&c.id),
                c.len
            );
            match &c.id {
                b"ds64" => {
                    ensure!(chunks.is_empty() && c.len >= DS64, "its 64-bit sizes (ds64) are damaged");
                    ensure!(c.len <= HEAD, "its 64-bit sizes (ds64) are damaged");
                    large = bytes(f, c.at, c.len)?;
                    ensure!(le32(&large, 24) as u64 * 12 <= c.len - DS64, "its 64-bit sizes (ds64) are damaged");
                    if le32(&head, 4) == SEE && le64(&large, 0) > 0 {
                        stated = le64(&large, 0).saturating_add(8).min(size);
                    }
                }
                b"fmt " if format.is_none() => format = Some(bytes(f, c.at, c.len.min(40))?),
                b"data" if data.is_none() => data = Some(c),
                _ => {}
            }
            chunks.push(c);
            ensure!(chunks.len() <= CHUNKS, "it has more than {CHUNKS} chunks");
            at = c.end();
        }
        let b = format.context("it has no format (fmt)")?;
        let data = data.context("it has no sound (data)")?;
        let n16 = |at: usize| le32(&[b.get(at).copied().unwrap_or(0), b.get(at + 1).copied().unwrap_or(0), 0, 0], 0) as u16;
        ensure!(b.len() >= 16, "its format (fmt) is too short");
        // (the extensible format has the same numbers in the beginning of its GUID)
        let tag = if n16(0) == 0xfffe { n16(24) } else { n16(0) };
        ensure!(matches!(tag, 1 | 3), "its sound is compressed (format {tag:#06x})");
        let (channels, rate, frame) = (n16(2) as usize, le32(&b, 4), n16(12) as usize);
        ensure!(
            channels > 0 && rate > 0 && frame > 0 && frame % channels == 0 && frame / channels <= 8,
            "its format says {channels} channels, {rate} Hz and {frame} bytes for a sample of all"
        );
        let format = Format { rate, channels, bits: (frame / channels * 8) as u16, float: tag == 3, offset: data.at, len: data.len };
        Ok(Wave { end: at.min(size), chunks, format })
    }
    fn first(&self, id: &[u8; 4]) -> Option<Chunk> {
        self.chunks.iter().find(|c| c.id == *id).copied()
    }
}
/// The model and the format of a WAV file. A damaged file is an error, a model that cannot be read as well; what it has and is not known here is a note.
pub fn read_file(path: &Path) -> Result<Found> {
    let (mut f, size) = bounded::open(path)?;
    let w = Wave::open(&mut f, size)?;
    let mut part = |id: &[u8; 4], most: u64| -> Result<Vec<u8>> {
        let Some(c) = w.first(id) else { return Ok(vec![]) };
        ensure!(c.len <= most, "its chunk \"{}\" is larger than {} MB", word(id), most >> 20);
        bytes(&mut f, c.at, c.len)
    };
    let (chna, axml) = (part(b"chna", LIST)?, part(b"axml", XML)?);
    let mut notes = vec![];
    for (id, what) in [(b"bxml", "a compressed model (bxml)"), (b"sxml", "a model in pieces (sxml)")] {
        if w.first(id).is_some() {
            notes.push(format!("the file has {what}: it is not read"));
        }
    }
    let axml = String::from_utf8(axml).map_err(|_| anyhow!("its model (axml) is not UTF-8"))?;
    let (scene, more) = read(&axml, &chna, w.format.rate, w.format.channels, w.format.frames())?;
    notes.extend(more);
    // (`axml` can hold other things than a model)
    let scene = (!chna.is_empty() || !scene.items.is_empty()).then_some(scene);
    Ok(Found { scene, notes, format: w.format })
}
/// Puts the scene into a WAV file that is there already, in the place of one that it had, and gives what is to be said about it. The sound is not moved and not
/// written. The model stands behind the sound; where there is room for `ds64` before it (a JUNK chunk, or other filling), the file becomes a BW64 file, else it
/// stays what it is, as long as it has less than 4 GB: ITU-R BS.2088-1 2.5 has that too.
pub fn attach(path: &Path, scene: &Scene) -> Result<Vec<String>> {
    let (axml, chna) = write(scene)?;
    let (mut f, size) = bounded::open(path)?;
    let w = Wave::open(&mut f, size)?;
    let o = w.format;
    ensure!(scene.rate == o.rate, "the model has {} samples in a second, the file {}", scene.rate, o.rate);
    ensure!(scene.frames == o.frames(), "the model has {} samples, the file {}", scene.frames, o.frames());
    let most = scene.items.iter().flat_map(|i| &i.tracks).max().map_or(0, |t| t + 1);
    ensure!(most <= o.channels, "the model uses channel {most}, the file has {}", o.channels);
    ensure!(size <= w.end + 1, "the file has {} bytes behind its last chunk: they would be lost", size - w.end);
    let mut notes = vec![];
    let sound = w.chunks.iter().position(|c| c.at == o.offset).context("it has no sound (data)")?;
    // behind the last chunk that stays; an old model further ahead becomes filling
    let keep = w.chunks.iter().rposition(|c| !c.model() && !c.filler()).unwrap_or(sound).max(sound);
    let from = w.chunks[keep].end();
    let mut tail = vec![];
    if from > size {
        tail.push(0);
    }
    for (id, body) in [(b"chna", chna.as_slice()), (b"axml", axml.as_bytes())] {
        tail.extend(id);
        tail.extend(u32::try_from(body.len()).ok().filter(|n| *n < SEE).context("the model is larger than 4 GB")?.to_le_bytes());
        tail.extend(body);
        tail.resize(tail.len() + body.len() % 2, 0);
    }
    let start = from.min(size);
    let total = start + tail.len() as u64;
    let head = head(&mut f, &w, sound, total)?;
    if head.is_none() {
        ensure!(
            total - 8 < SEE as u64,
            "with its model the file would have more than 4 GB, and it has no room for larger sizes before its sound (a JUNK chunk of {DS64} bytes)"
        );
        notes.push("the file stays a RIFF file: it has no room for the sizes of a BW64 file before its sound".to_string());
    }
    let old: Vec<&Chunk> = w.chunks[..keep].iter().filter(|c| c.model()).collect();
    if w.chunks.iter().any(|c| &c.id == b"axml" || &c.id == b"bxml") {
        notes.push("the model that the file had is replaced".to_string());
    }
    let f = std::fs::OpenOptions::new().write(true).open(path)?;
    // (the sizes come last: until then the file is what it was, with the same sound)
    f.write_all_at(&tail, start)?;
    f.set_len(total)?;
    for c in old {
        f.write_all_at(b"JUNK", c.at - 8)?;
    }
    match head {
        Some(h) => f.write_all_at(&h, 0)?,
        None => f.write_all_at(&((total - 8) as u32).to_le_bytes(), 4)?,
    }
    f.sync_all()?;
    Ok(notes)
}
/// The file up to its first chunk of sound, as that of a BW64 file with `total` bytes; `None` where it has no room for the sizes.
fn head(f: &mut File, w: &Wave, sound: usize, total: u64) -> Result<Option<Vec<u8>>> {
    let end = w.format.offset - 8;
    let has = w.first(b"ds64");
    let before = &w.chunks[..sound];
    let mut o = b"BW64\xff\xff\xff\xffWAVE".to_vec();
    match has {
        Some(c) => {
            o.extend(bytes(f, 12, c.at + DS64 - 12)?);
        }
        None => {
            let stays = |c: &&Chunk| !c.filler() && !c.model();
            let kept: u64 = before.iter().filter(stays).map(|c| c.end() + 8 - c.at).sum();
            // (a chunk that fills the rest needs 8 bytes itself)
            let Some(rest) = (end - 12).checked_sub(kept + DS64_CHUNK).filter(|r| *r == 0 || *r >= 8) else { return Ok(None) };
            if end > HEAD {
                return Ok(None);
            }
            o.extend(b"ds64");
            o.extend((DS64 as u32).to_le_bytes());
            o.resize(o.len() + DS64 as usize, 0);
            for c in before.iter().filter(stays) {
                o.extend(bytes(f, c.at - 8, c.end() + 8 - c.at)?);
            }
            if rest > 0 {
                o.extend(b"JUNK");
                o.extend((rest as u32 - 8).to_le_bytes());
                o.resize(end as usize, 0);
            }
        }
    }
    // 4.1: the size of the whole without its first 8 bytes, then that of the sound
    o[20..28].copy_from_slice(&(total - 8).to_le_bytes());
    o[28..36].copy_from_slice(&w.format.len.to_le_bytes());
    Ok(Some(o))
}
