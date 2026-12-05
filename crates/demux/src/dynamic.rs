//! The dynamic HDR metadata of every picture of a movie of HEVC (`pn_model::dynamic_hdr`), in the order in which its pictures are shown.
use crate::*;
use pn_model::dynamic_hdr::{self as dh, Kind as Format};

#[derive(Clone, Debug, Default)]
pub struct Found {
    /// The payloads of every frame that is shown, in that order.
    pub frames: Vec<Vec<Vec<u8>>>,
    /// The media time of every one of them.
    pub times: Vec<Time>,
    /// Frames that carry none of a format that others carry.
    pub without: Vec<(Format, usize)>,
    pub rate: FrameRate,
}
impl Found {
    pub fn kinds(&self) -> Vec<Format> {
        let mut k: Vec<Format> = self.frames.iter().flatten().filter_map(|p| Format::of(p)).collect();
        k.sort();
        k.dedup();
        k
    }
    /// The payloads of one format, frame by frame (empty where a frame has none).
    pub fn of(&self, k: Format) -> Vec<Vec<u8>> {
        self.frames.iter().map(|f| f.iter().find(|p| Format::of(p) == Some(k)).cloned().unwrap_or_default()).collect()
    }
    /// Of the frame shown at a media time.
    pub fn at(&self, t: Time) -> &[Vec<u8>] {
        let i = self.times.partition_point(|x| *x <= t);
        if i == 0 { &[] } else { &self.frames[i - 1] }
    }
}

/// The SEI in front of the first picture of a sample: only the units before it are read, of files whose samples lie in one piece.
fn of_sample(c: &Container, t: &Track, s: &Sample, len_size: usize) -> Result<Vec<Vec<u8>>> {
    if t.ts.is_some() || t.framing == Framing::AnnexB || t.atom("icpf").is_some() {
        let d = c.read_sample(t, s)?;
        let nals: Vec<&[u8]> = if t.framing == Framing::AnnexB { codec::annexb(&d) } else { codec::length_prefixed(&d, len_size, true).unwrap_or_default() };
        return Ok(nals.iter().flat_map(|n| dh::t35_of_nal(n)).filter(|p| Format::of(p).is_some()).collect());
    }
    let (mut at, end, mut out) = (s.offset, s.offset + s.size as u64, vec![]);
    while at + len_size as u64 + 2 <= end {
        let mut h = vec![0u8; len_size + 2];
        c.reader.read_at(at, &mut h)?;
        let n = h[..len_size].iter().fold(0u64, |a, b| a << 8 | *b as u64);
        let kind = h[len_size] >> 1 & 63;
        if kind < 32 || n == 0 || at + len_size as u64 + n > end {
            break;
        }
        if kind == 39 {
            let nal = c.reader.read_vec(at + len_size as u64, n.min(1 << 20) as usize)?;
            out.extend(dh::t35_of_nal(&nal).into_iter().filter(|p| Format::of(p).is_some()));
        }
        at += len_size as u64 + n;
    }
    Ok(out)
}

/// Every frame of the first picture track; `stop` is asked between frames.
pub fn read(path: &Path, stop: &dyn Fn() -> bool) -> Result<Found> {
    let c = open(path)?;
    let t = c.nth(Kind::Video, 0).context("no pictures in the file")?;
    ensure!(t.codec == "hevc", "dynamic metadata is read of HEVC; the pictures of this file are {}", t.codec);
    let len_size = t.atom("hvcC").and_then(|h| h.get(21)).map_or(4, |b| (b & 3) as usize + 1);
    let ix = frame_index(t);
    let mut o = Found { rate: ix.rate, ..Default::default() };
    for (k, (sample, pts, _)) in ix.frames.iter().enumerate() {
        if k % 256 == 0 && stop() {
            bail!("stopped")
        }
        let s = t.samples.get(*sample as usize).context("a frame without its sample")?;
        o.frames.push(of_sample(&c, t, s, len_size)?);
        o.times.push(*pts);
    }
    for k in o.kinds() {
        let n = o.frames.iter().filter(|f| !f.iter().any(|p| Format::of(p) == Some(k))).count();
        if n > 0 {
            o.without.push((k, n))
        }
    }
    Ok(o)
}

/// The formats that the first picture of a track has.
pub fn first(c: &Container, t: &Track) -> Vec<Format> {
    if t.codec != "hevc" {
        return vec![];
    }
    let len_size = t.atom("hvcC").and_then(|h| h.get(21)).map_or(4, |b| (b & 3) as usize + 1);
    let Some(s) = frame_index(t).frames.first().and_then(|f| t.samples.get(f.0 as usize)).copied() else { return vec![] };
    let mut k: Vec<Format> = of_sample(c, t, &s, len_size).unwrap_or_default().iter().filter_map(|p| Format::of(p)).collect();
    k.dedup();
    k
}
