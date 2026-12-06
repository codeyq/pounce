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
/// Boxes that say that pictures are Dolby Vision.
fn of_dolby(name: &str) -> bool {
    matches!(name, "dvcC" | "dvvC" | "dvwC" | "hvcE")
}
impl Packet {
    /// The picture without metadata of Dolby Vision (H.265: units of type 62, and those of a second layer, 63), as if it had never had any.
    pub fn without_dolby_vision(mut self) -> Packet {
        if !self.atoms.iter().any(|a| of_dolby(&a.0)) {
            return self;
        }
        self.atoms = Arc::new(self.atoms.iter().filter(|a| !of_dolby(&a.0)).cloned().collect());
        let d = &self.data;
        let read = |at: u64, n: usize| d.get(at as usize..at as usize + n).map(<[u8]>::to_vec);
        if let Some(v) = units(d.len() as u64, &read) {
            let kept = v.into_iter().map(|(at, n)| (at as usize, n as usize)).filter(|(at, _)| !matches!(d[*at] >> 1 & 63, 62 | 63));
            self.data = kept.flat_map(|(at, n)| d[at - 4..at + n].iter().copied()).collect()
        }
        self
    }
}
/// A group of pictures that lie one after the other: seen from frame `at` on, so many; from this sample on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Group {
    at: usize,
    n: usize,
    sample: usize,
    /// It needs no picture outside of it. One that is open needs the group before it (Rec. ITU-T H.265, 3.81 and 8.3.2: pictures that are decoded behind a clean
    /// random access and seen before it may use what was decoded before it), and is whole behind that one alone.
    closed: bool,
    /// The frame from which on it can be taken without anything before it: its first that is seen where it is closed; where it is open, that of its first
    /// picture, which begins a random access, its leading pictures left out (see `Begins`). None: only behind the group before it.
    start: Option<usize>,
    /// It begins with an IDR.
    anew: bool,
}
/// How the first picture of a group begins (Rec. ITU-T H.264 and H.265, tables 7-1).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Begins {
    /// An IDR: nothing before it is referred to, nor by anything behind it.
    Anew,
    /// A random access from which every picture that is seen from it on is decoded without one before it, and none of those refers to a picture that is seen
    /// before it: an H.265 CRA or BLA (3.14, 3.18; 8.3.2: no trailing picture refers to one that precedes its random access in decoding or output order), with
    /// which a stream may begin (7.4.2.4.4: an IRAP). Of H.264 there is none: a stream begins with an IDR (3.30); an I picture with a recovery point is no
    /// beginning (the pictures behind x264's still unmark pictures before it, 8.2.5.4.1: "mmco: unref short failure" of strict decoders).
    Here,
    No,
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
/// The units of a picture as it lies in a MOV or MP4 (lengths of four bytes): where each begins and how long it is. `read`: so many bytes of it from a place on.
fn units(len: u64, read: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> Option<Vec<(u64, u64)>> {
    let (mut at, mut out) = (0u64, vec![]);
    while at + 5 <= len {
        let d = read(at, 4).filter(|d| d.len() == 4)?;
        let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as u64;
        if n == 0 || at + 4 + n > len {
            return None;
        }
        out.push((at + 4, n));
        at += 4 + n;
    }
    Some(out)
}
/// The kind of the first unit of a picture that is one (VCL): of H.264 its nal_unit_type (1 to 5), of H.265 its nal_unit_type (0 to 31). Only the heads of its
/// units are looked at.
fn first_kind(codec: VideoCodec, len: u64, read: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> Option<u8> {
    for (at, _) in units(len, read)? {
        let d = read(at, 1).filter(|d| d.len() == 1)?;
        match codec {
            VideoCodec::H264 if (1..=5).contains(&(d[0] & 0x1f)) => return Some(d[0] & 0x1f),
            VideoCodec::H264 => {}
            _ if d[0] >> 1 & 0x3f <= 31 => return Some(d[0] >> 1 & 0x3f),
            _ => {}
        }
    }
    None
}
/// How the first picture of a group begins.
fn begins(codec: VideoCodec, len: u64, read: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> Begins {
    match (codec == VideoCodec::H264, first_kind(codec, len, read)) {
        (true, Some(5)) | (false, Some(19 | 20)) => Begins::Anew,
        (false, Some(16..=18 | 21)) => Begins::Here,
        _ => Begins::No,
    }
}
/// A leading picture of H.265 can be left out with nothing behind its random access missing it: a RASL or RADL picture (8.3.2).
fn left_out(codec: VideoCodec, len: u64, read: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> bool {
    codec != VideoCodec::H264 && matches!(first_kind(codec, len, read), Some(6..=9))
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
        let read = |i: usize, at: u64, n: usize| c.reader.read_vec(t.samples[i].offset + at, n).ok();
        let how = |i: usize| if codec.is_prores() { Begins::Anew } else { begins(codec, t.samples[i].size as u64, &|at, n| read(i, at, n)) };
        if codec.is_prores() || index.intra_only {
            // (pictures that stand alone may be counted on from the one that began, and are nothing without it)
            for (i, at) in seen.iter().enumerate().filter(|x| *x.1 != usize::MAX && how(x.0) == Begins::Anew) {
                groups.push(Group { at: *at, n: 1, sample: i, closed: true, start: Some(*at), anew: true })
            }
        } else {
            for (k, from) in index.syncs.iter().enumerate() {
                let (from, to) = (*from as usize, index.syncs.get(k + 1).map_or(t.samples.len(), |s| *s as usize));
                let places = &seen[from..to];
                let Some(lo) = places.iter().copied().min() else { continue };
                // all of them are seen, one after the other
                let whole = !places.contains(&usize::MAX) && places.iter().copied().max() == Some(lo + (to - from) - 1);
                if whole {
                    let b = how(from);
                    let anew = b == Begins::Anew;
                    let closed = !(from..to).any(|s| index.leading.binary_search(&(s as u32)).is_ok()) && anew;
                    // what is seen before its first picture, and whether it can be left out
                    let first = seen[from];
                    let lead: Vec<usize> = (from..to).filter(|s| seen[*s] < first).collect();
                    let start = match () {
                        _ if closed => Some(lo),
                        _ if b != Begins::No && lead.iter().all(|s| left_out(codec, t.samples[*s].size as u64, &|at, n| read(*s, at, n))) => Some(first),
                        _ => None,
                    };
                    groups.push(Group { at: lo, n: to - from, sample: from, closed, start, anew })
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
    /// Its pictures have metadata of Dolby Vision.
    pub fn dolby_vision(&self) -> bool {
        self.atoms.iter().any(|a| of_dolby(&a.0))
    }
    /// The frame that is seen at a time of the recording.
    pub fn at(&self, t: Time) -> Option<usize> {
        self.index.at(t)
    }
    /// Of frames [from, to) those that can be taken as they are: the first run of whole groups. The first of them is closed, or begins a random access (its
    /// pictures that are seen before its first one left out); an open one is behind the one that it needs.
    pub fn whole(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let i = self.groups.partition_point(|g| g.at + g.n <= from);
        let mut run: Option<(usize, Group)> = None;
        for g in self.groups[i..].iter().take_while(|g| g.at + g.n <= to) {
            match &mut run {
                Some((_, last)) if last.at + last.n == g.at && last.sample + last.n == g.sample => *last = *g,
                Some(_) => break,
                None => run = g.start.filter(|s| *s >= from).map(|s| (s, *g)),
            }
        }
        run.map(|(a, g)| (a, g.at + g.n))
    }
    /// A run that `whole` gave from `at` on begins with an IDR. Where it does not, its first picture is decoded as it was only where a decoder begins there:
    /// behind pictures of the same coding what it refers to and when it is seen are counted on those (H.264, 8.2.1; H.265, 8.3.1).
    pub fn anew(&self, at: usize) -> bool {
        self.groups.iter().find(|g| g.start == Some(at)).is_some_and(|g| g.anew)
    }
    /// The picture that is seen at this frame is an I picture of H.264 that is no IDR (slices of type I in a unit of type 1, Rec. ITU-T H.264, 7.4.1 and
    /// table 7-6): no stream begins with it (3.30), and what is decoded behind it may refer to pictures before it (8.2.5.4.1).
    pub fn no_idr(&self, frame: usize) -> bool {
        let t = &self.c.tracks[self.track];
        let Some(s) = self.index.frames.get(frame).and_then(|f| t.samples.get(f.0 as usize)).filter(|_| self.codec == VideoCodec::H264) else { return false };
        let Ok(d) = self.c.read_sample(t, s) else { return false };
        let read = |at: u64, n: usize| d.get(at as usize..at as usize + n).map(<[u8]>::to_vec);
        let first = units(d.len() as u64, &read).into_iter().flatten().map(|(at, n)| &d[at as usize..(at + n) as usize]).find(|u| matches!(u[0] & 0x1f, 1 | 5));
        first.is_some_and(|u| u[0] & 0x1f == 1 && crate::imp::nal::is_i_slice(u))
    }
    /// Some of its groups need the one before them.
    pub fn needs_before(&self) -> bool {
        self.groups.iter().any(|g| !g.closed)
    }
    /// What the decoder is set up with.
    pub fn atoms(&self) -> &Atoms {
        &self.atoms
    }
    /// Where the last group ends that lies in frames [from, to) whole; `to` where none does. Frame `from` begins a group (or a run, see `whole`).
    pub fn ends(&self, from: usize, to: usize) -> usize {
        let i = self.groups.partition_point(|g| g.at + g.n <= from);
        self.groups[i..].iter().map(|g| g.at + g.n).take_while(|e| *e <= to).last().unwrap_or(to)
    }
    /// The pictures of frames [from, to), which are whole groups (the first of them from where a run may begin in it, see `whole`), in the order in which they
    /// are decoded; the first one is frame `as_` of the movie.
    pub fn packets(&self, from: usize, to: usize, as_: i64) -> Result<Vec<Packet>> {
        let t = &self.c.tracks[self.track];
        let mut out = Vec::with_capacity(to - from);
        for g in self.groups.iter().filter(|g| g.at + g.n > from && g.at + g.n <= to) {
            ensure!(g.at >= from || g.start == Some(from), "frame {from} begins no group");
            for s in g.sample..g.sample + g.n {
                let i = self.index.frames.iter().skip(g.at).take(g.n).position(|f| f.0 as usize == s).context("a picture is not seen")?;
                // (what is seen before the first picture of the run is left out)
                if g.at + i < from {
                    continue;
                }
                out.push(Packet { frame: as_ + (g.at + i - from) as i64, sync: s == g.sample, data: self.c.read_sample(t, &t.samples[s])?, atoms: self.atoms.clone() });
            }
        }
        ensure!(out.len() == to - from, "frames {from} to {to} are no whole groups of pictures");
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A picture of these units, as a MOV or MP4 has it.
    fn sample(units: &[&[u8]]) -> Vec<u8> {
        units.iter().flat_map(|u| (u.len() as u32).to_be_bytes().into_iter().chain(u.iter().copied())).collect()
    }
    fn how(codec: VideoCodec, units: &[&[u8]]) -> (Begins, bool) {
        let s = sample(units);
        let read = |at: u64, n: usize| s.get(at as usize..at as usize + n).map(<[u8]>::to_vec);
        (begins(codec, s.len() as u64, &read), left_out(codec, s.len() as u64, &read))
    }
    /// A picture of a phone in a movie that is no Dolby Vision: its metadata goes, all else stays.
    #[test]
    fn a_picture_without_its_metadata() {
        let (sei, slice, meta): (&[u8], &[u8], &[u8]) = (&[0x4e, 0x01, 0x05, 0x80], &[0x26, 0x01, 0xaf, 0x10], &[0x7c, 0x01, 0x19, 0x08]);
        let atoms = |v: &[&str]| Arc::new(v.iter().map(|a| (a.to_string(), vec![1u8])).collect::<Vec<_>>());
        let p = |atoms| Packet { frame: 3, sync: true, data: sample(&[sei, slice, meta]), atoms };
        let q = p(atoms(&["hvcC", "dvvC", "colr"])).without_dolby_vision();
        assert_eq!((q.data, q.atoms), (sample(&[sei, slice]), atoms(&["hvcC", "colr"])));
        // (where nothing is said of it the units are somebody else's)
        assert_eq!(p(atoms(&["hvcC"])).without_dolby_vision().data, sample(&[sei, slice, meta]));
    }
    /// How a group begins and which pictures before its first one can be left out: Rec. ITU-T H.264 and H.265, tables 7-1.
    #[test]
    fn random_access_and_leading_pictures() {
        use Begins::*;
        let h264 = VideoCodec::H264;
        // SEI with an exact recovery point, an I slice, an IDR slice, a B slice of no reference
        let (sei, i, idr, b): (&[u8], &[u8], &[u8], &[u8]) = (&[0x06, 0x06, 0x01, 0xc4, 0x80], &[0x61, 0x88, 0x84], &[0x65, 0x88, 0x84], &[0x01, 0x9c, 0x84]);
        assert_eq!(how(h264, &[sei, idr]).0, Anew);
        assert_eq!(how(h264, &[sei, i]).0, No, "an I picture with a recovery point begins no stream");
        assert!(!how(h264, &[b]).1);
        let hevc = VideoCodec::Hevc10;
        let vps: &[u8] = &[0x40, 0x01, 0x0c];
        for (unit, b) in [(&[0x26u8, 0x01][..], Anew), (&[0x28, 0x01], Anew), (&[0x2a, 0x01], Here), (&[0x20, 0x01], Here), (&[0x24, 0x01], Here), (&[0x02, 0x01], No), (&[0x00, 0x01], No)] {
            assert_eq!(how(hevc, &[vps, unit]).0, b, "{unit:x?}");
        }
        for (unit, out) in [(&[0x10u8, 0x01][..], true), (&[0x12, 0x01], true), (&[0x0c, 0x01], true), (&[0x0e, 0x01], true), (&[0x00, 0x01], false), (&[0x02, 0x01], false)] {
            assert_eq!(how(hevc, &[vps, unit]).1, out, "{unit:x?}");
        }
    }
}
