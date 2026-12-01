//! Files of MPEG sound (MP3): the header in front of it (Xing/Info with LAME's words, VBRI), what of the samples is sound, and the frames, found while
//! they are read.
use crate::audio::{Mpa, mpa_frame, mpa_start};
use crate::bytes::*;
use crate::*;

/// Every decoder of layer 3 is late by its filters: 528 samples and one. What an encoder adds it says in its header, or nobody knows it.
pub const MPEG_LATE: i64 = 529;

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Tag {
    pub frames: Option<u64>,
    /// Of the sound, the header's own frame included.
    pub bytes: Option<u64>,
    /// Samples before and behind the sound that the encoder added.
    pub added: Option<(u32, u32)>,
}
/// The header that takes the place of the first frame. It lies behind the side information, which is as long as the version and the channels say (and
/// behind a checksum, with some encoders); Fraunhofer's always behind 32 bytes.
pub(crate) fn tag(h: &[u8], f: &Mpa) -> Option<Tag> {
    if f.layer != 3 {
        return None;
    }
    let side = 4 + match (f.lsf, f.channels) { (false, 1) => 17, (false, _) => 32, (true, 1) => 9, _ => 17 };
    let sum = if h.get(1).is_some_and(|b| b & 1 == 0) { 2 } else { 0 };
    let at = |x: usize| matches!(h.get(x..x + 4), Some(b"Xing" | b"Info")).then_some(x);
    if let Some(x) = at(side).or_else(|| at(side + sum)) {
        let flags = be32(h, x + 4);
        let mut p = x + 8;
        let mut field = |bit: u32, n: usize| (flags & bit != 0).then(|| { p += n; p - n });
        let (frames, bytes) = (field(1, 4).map(|p| be32(h, p) as u64), field(2, 4).map(|p| be32(h, p) as u64));
        let _ = (field(4, 100), field(8, 4));
        // name and version of the encoder, nine bytes; 21 behind its beginning twelve bits for each end
        let named = h.get(p..p + 4).is_some_and(|b| b.iter().all(u8::is_ascii_graphic));
        let ends = h.get(p + 21..p + 24).map_or(0, |b| be32(&[0, b[0], b[1], b[2]], 0));
        return Some(Tag { frames, bytes, added: (named && ends != 0).then_some((ends >> 12, ends & 0xfff)) });
    }
    (h.get(36..40) == Some(b"VBRI")).then(|| Tag { frames: Some(be32(h, 50) as u64), bytes: Some(be32(h, 46) as u64), added: None })
}

/// The frames of a file of MPEG sound, one after the other, over damage and tags in between.
pub struct MpaFrames {
    r: Reader,
    at: u64,
    rate: u32,
    layer: u8,
    /// Frames that are still to come, where the header says it and the file agrees.
    left: Option<u64>,
    win: Vec<u8>,
    win_at: u64,
    lost: u64,
    /// Samples of one frame.
    pub per: i64,
    /// Samples that a decoder gives before the sound begins.
    pub before: i64,
}
impl MpaFrames {
    pub(crate) fn new(r: &Reader, at: u64, f: &Mpa) -> MpaFrames {
        MpaFrames { r: r.clone(), at, rate: f.rate, layer: f.layer, left: None, win: vec![], win_at: 0, lost: 0, per: f.samples as i64, before: MPEG_LATE }
    }
    /// Place and size of the next one. A read that fails is an error: the sound is not over there.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<(u64, u32)>> {
        const GARBAGE: u64 = 4 << 20;
        let (rate, layer) = (self.rate, self.layer);
        let same = |b: &[u8]| mpa_frame(b).filter(|g| g.rate == rate && g.layer == layer);
        while self.at + 4 <= self.r.len && self.lost < GARBAGE && self.left != Some(0) {
            let at = self.at;
            if at < self.win_at || at + 4 > self.win_at + self.win.len() as u64 {
                let n = (self.r.len - at).min(1 << 20) as usize;
                self.win = self.r.read_some(at, n);
                self.win_at = at;
                ensure!(self.win.len() == n, "short read of {n} bytes at {at}");
            }
            let Some(b) = self.win.get((at - self.win_at) as usize..).filter(|b| b.len() >= 4) else { break };
            match same(b) {
                Some(g) if self.lost == 0 || at + g.size as u64 + 4 > self.r.len || same(&self.r.read_some(at + g.size as u64, 4)).is_some() => {
                    // a last frame that is cut off is not decoded
                    if at + g.size as u64 > self.r.len {
                        break;
                    }
                    self.lost = 0;
                    self.at += g.size as u64;
                    self.left = self.left.map(|n| n - 1);
                    return Ok(Some((at, g.size as u32)));
                }
                _ => {
                    self.lost += 1;
                    self.at += 1;
                }
            }
        }
        Ok(None)
    }
}
/// How long the sound that begins at `at` is, what is known about its ends (None: nothing), and its frames.
pub(crate) fn sound(r: &Reader, at: u64, f: &Mpa) -> (u64, Option<(u32, u32)>, MpaFrames) {
    let per = f.samples as u64;
    let t = tag(&r.read_some(at, 4096), f);
    let mut w = MpaFrames::new(r, if t.is_some() { at + f.size as u64 } else { at }, f);
    let t = t.unwrap_or_default();
    // the header is of this file: nothing is cut off, and no other sound was put behind (some count without the header's own frame)
    let more = |mut end: u64| {
        if r.read_some(end, 3) == b"TAG" {
            end += 128
        }
        end += audio::id3(&r.read_some(end, 10), &mut BTreeMap::new());
        mpa_start(r, end, &r.read_some(end, 4096)).is_some_and(|(_, g)| g.rate == f.rate && g.layer == f.layer)
    };
    let own = f.size as u64;
    let whole = t.bytes.is_some_and(|n| n <= r.len && at + n <= r.len + own && !more(at + n) && !more(at + n + own));
    let (frames, added) = match t.frames {
        Some(n) if whole && n > 0 => {
            w.left = Some(n);
            (n, t.added)
        }
        _ => {
            let (mut n, mut c) = (0, MpaFrames::new(r, w.at, f));
            while matches!(c.next(), Ok(Some(_))) {
                n += 1
            }
            // (what it says of the end is not true any more)
            (n, t.added.map(|a| (a.0, 0)))
        }
    };
    w.before += added.map_or(0, |a| a.0 as i64);
    let cut = added.map_or(0, |a| a.0 as u64 + a.1 as u64);
    ((frames * per).saturating_sub(cut), added, w)
}
/// The frames of a file that is MP3 from its beginning to its end; None: it is something else, or has them in its table.
pub fn mpa_frames(c: &Container) -> Option<MpaFrames> {
    c.tracks.first().filter(|t| c.format == "mp3" && t.codec == "mp3" && t.samples.is_empty())?;
    let (at, f) = audio::mpa_at(&c.reader)?;
    Some(sound(&c.reader, at, &f).2)
}
/// The file is MPEG sound, or may hold a stream of it without a table (AVI).
pub fn mpeg_sound(path: &Path) -> bool {
    let Ok(r) = Reader::open(path) else { return false };
    let h = r.read_some(0, 4096);
    h.starts_with(b"RIFF") && h.get(8..12) == Some(b"AVI ") || h.starts_with(b"ID3") || audio::maybe_mp3(&r, &h)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A frame's header for a version, channels and a checksum, with a tag at a place.
    fn head(lsf: bool, mono: bool, sum: bool, place: usize, tag: &[u8]) -> (Vec<u8>, Mpa) {
        let mut h = vec![0xff, (if lsf { 0xf3 } else { 0xfb }) & !(sum as u8), if lsf { 0x80 } else { 0x90 }, if mono { 0xc0 } else { 0x40 }];
        let f = mpa_frame(&h).unwrap();
        h.resize(place, 0);
        h.extend(tag);
        h.resize(4096, 0);
        (h, f)
    }
    fn lame(flags: u32, name: &[u8; 9], ends: (u32, u32)) -> Vec<u8> {
        let mut t = [b"Info", &flags.to_be_bytes()[..]].concat();
        for (bit, n) in [(1, 4), (2, 4), (4, 100), (8, 4)] {
            if flags & bit != 0 {
                t.extend(vec![if n == 4 { bit as u8 } else { 9 }; n])
            }
        }
        t.extend(name);
        t.extend([7; 12]);
        t.extend(&(ends.0 << 12 | ends.1).to_be_bytes()[1..]);
        t
    }
    #[test]
    fn the_header_is_found_where_it_lies() {
        let x = |n: u8| u32::from_be_bytes([n; 4]) as u64;
        for (lsf, mono, place) in [(false, false, 36), (false, true, 21), (true, false, 21), (true, true, 13)] {
            for (sum, more) in [(false, 0), (true, 0), (true, 2)] {
                for flags in 0..16 {
                    let (h, f) = head(lsf, mono, sum, place + more, &lame(flags, b"LAME3.100", (576, 1234)));
                    assert_eq!((f.lsf, f.channels), (lsf, if mono { 1 } else { 2 }));
                    let want = Tag { frames: (flags & 1 != 0).then(|| x(1)), bytes: (flags & 2 != 0).then(|| x(2)), added: Some((576, 1234)) };
                    assert_eq!(tag(&h, &f), Some(want), "{lsf} {mono} {sum} {more} {flags}");
                }
            }
        }
        // the ends are of who says who it is, and says something
        let of = |name: &[u8; 9], ends| { let (h, f) = head(false, false, false, 36, &lame(15, name, ends)); tag(&h, &f).unwrap().added };
        assert_eq!((of(b"Lavc62.11", (1, 0)), of(b"LAME3.100", (0, 0)), of(&[0; 9], (576, 9))), (Some((1, 0)), None, None));
        let mut v = b"VBRI\0\x01\x12\x60\0\x64\0\0\x10\0\0\0\0\x50".to_vec();
        v.resize(40, 0);
        for mono in [false, true] {
            let (h, f) = head(false, mono, false, 36, &v);
            assert_eq!(tag(&h, &f), Some(Tag { frames: Some(0x50), bytes: Some(0x1000), added: None }));
        }
        assert_eq!(tag(&head(false, true, false, 36, b"Info").0, &head(false, true, false, 36, b"").1), None);
    }
    /// A file that cannot be read on is not at its end; what is MPEG sound is known by its beginning.
    #[test]
    fn a_read_that_fails_is_no_end() {
        let d = std::env::temp_dir().join(format!("pn-mpa-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (p, other) = (d.join("a"), d.join("b.wav"));
        let (mut frame, f) = head(false, false, false, 36, b"");
        frame.truncate(f.size);
        std::fs::write(&p, frame.repeat(6000)).unwrap();
        std::fs::write(&other, b"RIFF\0\0\0\0WAVEfmt ").unwrap();
        assert!(mpeg_sound(&p) && !mpeg_sound(&other) && !mpeg_sound(&d.join("none")));
        let count = |w: &mut MpaFrames| {
            let mut n = 0;
            loop {
                match w.next() {
                    Ok(Some(_)) => n += 1,
                    Ok(None) => return (n, false),
                    Err(_) => return (n, true),
                }
            }
        };
        let r = Reader::open(&p).unwrap();
        assert_eq!(count(&mut MpaFrames::new(&r, 0, &f)), (6000, false));
        std::fs::File::options().write(true).open(&p).unwrap().set_len(f.size as u64 * 3000).unwrap();
        let (n, failed) = count(&mut MpaFrames::new(&r, 0, &f));
        assert!(failed && n <= 3000, "{n}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
