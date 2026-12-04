//! Advanced Authoring Format (AMWA): timelines with where their media are, levels, dissolves, speeds and sound of several channels, read and written.
//! `cfb`: the compound file it is kept in; `store`: objects in it; `model`: what it carries of its own model; `read`, `write`: the timeline.
mod cfb;
mod model;
mod read;
mod store;
mod write;
use crate::notes::{Notes, Warning};
use pn_base::*;
use pn_model::*;
use std::path::{Path, PathBuf};
pub use write::{AafOptions, Piece};

pub(crate) use read::read;
pub(crate) fn is(bytes: &[u8]) -> bool {
    cfb::is(bytes)
}
/// A timeline as a document in memory.
pub(crate) fn bytes(p: &Project, s: &Sequence, notes: &mut Notes) -> Result<Vec<u8>> {
    let mut w = std::io::Cursor::new(vec![]);
    write::write(&mut w, p, s, &AafOptions::default(), notes)?;
    Ok(w.into_inner())
}
/// A timeline as a file that is open, with sound that goes into it and what else is said (`AafOptions`).
pub fn export_aaf<W: std::io::Write + std::io::Seek>(f: &mut W, p: &Project, seq: Id, o: &AafOptions) -> Result<Vec<Warning>> {
    let mut notes = Notes::default();
    let seen = crate::resolved::resolved(p, seq, &mut notes);
    let s = seen.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
    write::write(&mut w, &seen, s, o, &mut notes)?;
    std::io::Write::flush(&mut w)?;
    Ok(notes.into_vec())
}
/// Sound that a document holds itself: where it is taken out to, and its bytes as a WAVE file.
pub struct Inside {
    pub path: PathBuf,
    pub name: String,
    channels: u32,
    rate: u32,
    bits: u32,
    stream: usize,
    pub bytes: u64,
    /// It is a WAVE file, or an AIFF file, as it lies.
    headed: bool,
    aiff: bool,
}
/// What a document holds of its media itself. `folder`: where it is taken out to.
pub fn inside(bytes: &[u8], folder: &Path) -> Result<Vec<Inside>> {
    let c = cfb::Cfb::open(bytes)?;
    let f = read::File::open(&c)?;
    let mobs = f.mobs();
    let mut out = vec![];
    for (id, stream) in f.essence() {
        let Some((_, m)) = mobs.iter().find(|m| m.0 == id) else { continue };
        let name = m.text(0x4402).unwrap_or_default();
        let Some(d) = m.one(0x4701) else { continue };
        let n = |pid: u16| d.int(pid).filter(|x| *x > 0).map(|x| x as u32);
        let rate = d.ratio(0x3d03).or(d.ratio(0x3001)).filter(|r| r.0 > 0 && r.1 > 0).map_or(48_000, |r| (r.0 / r.1) as u32);
        let size = c.entries.get(stream).map_or(0, |e| e.size);
        let mut h: Vec<u8> = vec![];
        let _ = c.each(stream, bytes.len() as u64, &mut |b| {
            h.extend_from_slice(&b[..b.len().min(16)]);
            bail!("enough")
        });
        out.push(Inside { path: read::out_of(folder, &name, id), name, channels: n(0x3d07).unwrap_or(1).min(512), rate, bits: n(0x3d01).unwrap_or(16).min(64), stream, bytes: size, headed: h.starts_with(b"RIFF") || h.starts_with(b"RF64"), aiff: h.starts_with(b"FORM") })
    }
    Ok(out)
}
impl Inside {
    /// Bytes of the file that it becomes; where the document holds a whole file it is that.
    pub fn whole(&self) -> u64 {
        self.bytes + self.bytes % 2 + if self.headed { 0 } else { 44 }
    }
}
/// Gives what a document holds of one medium as a WAVE file, in pieces (as it is where it is one already).
pub fn take_out(bytes: &[u8], i: &Inside, w: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let c = cfb::Cfb::open(bytes)?;
    let most = bytes.len() as u64;
    ensure!(!i.aiff, "'{}' is AIFF, which is not taken out", i.name);
    if !i.headed {
        let frame = i.channels * i.bits / 8;
        ensure!(matches!(i.bits, 8 | 16 | 24 | 32) && frame > 0 && i.bytes < u32::MAX as u64 - 44, "'{}' is no sound that a WAVE file holds ({} bits, {} bytes)", i.name, i.bits, i.bytes);
        let n = i.bytes as u32;
        let mut h: Vec<u8> = b"RIFF".to_vec();
        h.extend((36 + n + n % 2).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend((i.channels as u16).to_le_bytes());
        h.extend(i.rate.to_le_bytes());
        h.extend(i.rate.saturating_mul(frame).to_le_bytes());
        h.extend((frame as u16).to_le_bytes());
        h.extend((i.bits as u16).to_le_bytes());
        h.extend(b"data");
        h.extend(n.to_le_bytes());
        w(&h)?
    }
    c.each(i.stream, most, w)?;
    if i.bytes % 2 == 1 {
        w(&[0])?
    }
    Ok(())
}
