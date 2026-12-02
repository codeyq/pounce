//! Pictures of a recording as they are, for a movie that takes over what nothing has changed (out-smart-copy): which of them can be taken without those beside
//! them, and their bytes in the order in which they are decoded. Safe code.
use crate::VideoCodec;
use pn_base::*;
use pn_demux::{Container, FrameIndex, Framing, Kind};
use std::path::Path;
use std::sync::Arc;

pub type Atoms = Arc<Vec<(String, Vec<u8>)>>;
/// A picture as it is coded.
#[derive(Clone, Debug)]
pub struct Packet {
    /// Which frame of the movie it is, in the order in which they are seen.
    pub frame: i64,
    pub sync: bool,
    pub data: Vec<u8>,
    /// What the decoder is set up with.
    pub atoms: Atoms,
}
/// A group of pictures that needs none outside of it: seen from frame `at` on, so many; from this sample on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Group {
    at: usize,
    n: usize,
    sample: usize,
}
pub struct Copyable {
    c: Container,
    track: usize,
    index: FrameIndex,
    groups: Vec<Group>,
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub par: (u32, u32),
    pub tags: pn_model::ColorTags,
    atoms: Atoms,
}
fn codec(t: &pn_demux::Track) -> Result<VideoCodec> {
    use VideoCodec::*;
    let v = t.video.as_ref().context("no picture")?;
    Ok(match (&t.fourcc, v.bit_depth, v.chroma) {
        (b"avc1", 8, 420) => H264,
        (b"hvc1", 8, 420) => Hevc,
        (b"hvc1", 10, 420) => Hevc10,
        (b"hvc1", 10, 422) => Hevc42210,
        (b"apco", ..) => Prores422Proxy,
        (b"apcs", ..) => Prores422Lt,
        (b"apcn", ..) => Prores422,
        (b"apch", ..) => Prores422Hq,
        (b"ap4h", ..) => Prores4444,
        (b"ap4x", ..) => Prores4444Xq,
        _ => bail!("{} of {} bits {} is not written by Pounce", String::from_utf8_lossy(&t.fourcc), v.bit_depth, v.chroma),
    })
}
/// Whether a picture that begins a group refers to nothing before it and lets nothing behind it do so: an IDR (Rec. ITU-T H.264, table 7-1; H.265, table 7-1).
/// `read`: so many bytes of it from a place on. Only the heads of its units are looked at.
fn begins_anew(codec: VideoCodec, len: u64, read: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> bool {
    let mut at = 0u64;
    while at + 5 <= len {
        let Some(d) = read(at, 5).filter(|d| d.len() == 5) else { return false };
        let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as u64;
        if n == 0 || at + 4 + n > len {
            return false;
        }
        match (codec, d[4] & 0x1f, d[4] >> 1 & 0x3f) {
            (VideoCodec::H264, 5, _) => return true,
            (VideoCodec::H264, 1..=4, _) => return false,
            (VideoCodec::H264, ..) => {}
            (_, _, 19 | 20) => return true,
            (_, _, 0..=31) => return false,
            _ => {}
        }
        at += 4 + n;
    }
    false
}
impl Copyable {
    /// A recording whose pictures can be taken as they are; an error says why they cannot.
    pub fn open(f: &Path, stream: u32) -> Result<Copyable> {
        let c = pn_demux::open(f)?;
        let track = c.tracks.iter().enumerate().filter(|t| t.1.kind == Kind::Video).nth(stream as usize).map(|t| t.0).context("no picture")?;
        let t = &c.tracks[track];
        let codec = codec(t)?;
        let v = t.video.clone().unwrap_or_default();
        ensure!(v.rotation == 0 && !v.mirrored && v.clap.is_none() && !v.interlaced && !v.spatial, "its pictures are turned, cropped, of fields or of two eyes");
        ensure!(t.desc_runs.is_empty(), "its coding changes inside of it");
        ensure!(codec.is_prores() || t.framing == Framing::LengthPrefixed, "its pictures lie in it in another form than in a MOV or MP4");
        ensure!(!v.alpha, "it has alpha");
        let index = pn_demux::frame_index(t);
        ensure!(!index.vfr && !index.frames.is_empty(), "its pictures come at irregular times");
        let mut seen = vec![usize::MAX; t.samples.len()];
        for (i, f) in index.frames.iter().enumerate() {
            if let Some(s) = seen.get_mut(f.0 as usize) {
                *s = i
            }
        }
        let mut groups = vec![];
        let anew = |i: usize| {
            let s = &t.samples[i];
            codec.is_prores() || begins_anew(codec, s.size as u64, &|at, n| c.reader.read_vec(s.offset + at, n).ok())
        };
        if codec.is_prores() || index.intra_only {
            // (pictures that stand alone may be counted on from the one that began, and are nothing without it)
            for (i, at) in seen.iter().enumerate().filter(|x| *x.1 != usize::MAX && anew(x.0)) {
                groups.push(Group { at: *at, n: 1, sample: i })
            }
        } else {
            for (k, from) in index.syncs.iter().enumerate() {
                let (from, to) = (*from as usize, index.syncs.get(k + 1).map_or(t.samples.len(), |s| *s as usize));
                let places = &seen[from..to];
                let Some(lo) = places.iter().copied().min() else { continue };
                // all of them are seen, one after the other, and none needs a picture before the group
                let whole = !places.contains(&usize::MAX) && places.iter().copied().max() == Some(lo + (to - from) - 1) && !(from..to).any(|s| index.leading.binary_search(&(s as u32)).is_ok());
                if whole && anew(from) {
                    groups.push(Group { at: lo, n: to - from, sample: from })
                }
            }
        }
        groups.sort_by_key(|g| g.at);
        let atoms = Arc::new(t.atoms.clone());
        Ok(Copyable { track, codec, width: v.coded_w, height: v.coded_h, par: v.par, tags: v.tags, groups, index, atoms, c })
    }
    pub fn rate(&self) -> FrameRate {
        self.index.rate
    }
    pub fn frames(&self) -> usize {
        self.index.frames.len()
    }
    /// The frame that is seen at a time of the recording.
    pub fn at(&self, t: Time) -> Option<usize> {
        self.index.at(t)
    }
    /// Of frames [from, to) those that can be taken as they are: the longest run of whole groups.
    pub fn whole(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let i = self.groups.partition_point(|g| g.at < from);
        let (mut best, mut run): (Option<(usize, usize)>, Option<(usize, usize)>) = (None, None);
        for g in self.groups[i..].iter().take_while(|g| g.at + g.n <= to) {
            run = match run {
                Some((a, b)) if b == g.at => Some((a, g.at + g.n)),
                _ => Some((g.at, g.at + g.n)),
            };
            if run.map(|r| r.1 - r.0) > best.map(|r| r.1 - r.0) {
                best = run
            }
        }
        best
    }
    /// The pictures of frames [from, to), which are whole groups, in the order in which they are decoded; the first one is frame `as_` of the movie.
    pub fn packets(&self, from: usize, to: usize, as_: i64) -> Result<Vec<Packet>> {
        let t = &self.c.tracks[self.track];
        let mut out = Vec::with_capacity(to - from);
        for g in self.groups.iter().filter(|g| g.at >= from && g.at + g.n <= to) {
            for s in g.sample..g.sample + g.n {
                let i = self.index.frames.iter().skip(g.at).take(g.n).position(|f| f.0 as usize == s).context("a picture is not seen")?;
                out.push(Packet { frame: as_ + (g.at + i - from) as i64, sync: s == g.sample, data: self.c.read_sample(t, &t.samples[s])?, atoms: self.atoms.clone() });
            }
        }
        ensure!(out.len() == to - from, "frames {from} to {to} are no whole groups of pictures");
        Ok(out)
    }
}
