//! Vorbis I, after the specification of the Xiph.Org Foundation (2020-07-04); the numbers of its sections stand beside what they say. No dependency, no `unsafe`:
//! what makes no sense is an error, and takes no more memory than its packet could have said.
#![forbid(unsafe_code)]
mod bits;
mod book;
mod floor;
mod mdct;
mod residue;
mod tables;

use bits::{Bits, End, ilog};
use book::Book;
use floor::Floor;
use mdct::Mdct;
use residue::Residue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(pub &'static str);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Error {}
impl From<End> for Error {
    fn from(_: End) -> Error {
        Error("a header is cut")
    }
}
struct Mapping {
    coupling: Vec<(usize, usize)>,
    mux: Vec<usize>,
    submaps: Vec<(usize, usize)>,
}
/// What the headers say.
pub struct Setup {
    pub channels: usize,
    pub rate: u32,
    blocks: [usize; 2],
    books: Vec<Book>,
    floors: Vec<Floor>,
    residues: Vec<Residue>,
    mappings: Vec<Mapping>,
    modes: Vec<(bool, usize)>,
}
/// Numbers that all codebooks together may hold.
const ROOM: usize = 1 << 25;
impl Setup {
    /// The first and the third packet of a stream (4.2).
    pub fn new(id: &[u8], setup: &[u8]) -> Result<Setup, Error> {
        let mut b = Bits::new(id);
        let begins = |d: &[u8], kind: u8| d.first() == Some(&kind) && d.get(1..7) == Some(b"vorbis");
        if !begins(id, 1) || !begins(setup, 5) {
            return Err(Error("these are no headers of Vorbis"));
        }
        b.skip(56)?;
        let (version, channels, rate) = (b.u(32)?, b.u(8)? as usize, b.u(32)?);
        b.skip(96)?;
        let (small, large) = (b.u(4)?, b.u(4)?);
        if version != 0 || channels == 0 || rate == 0 || !(6..=13).contains(&small) || !(small..=13).contains(&large) {
            return Err(Error("the first header makes no sense"));
        }
        let mut b = Bits::new(setup);
        b.skip(56)?;
        let mut room = ROOM;
        let books = (0..b.u(8)? + 1).map(|_| Book::read(&mut b, &mut room)).collect::<Result<Vec<_>, _>>()?;
        for _ in 0..b.u(6)? + 1 {
            if b.u(16)? != 0 {
                return Err(Error("a time domain transform that there is not"));
            }
        }
        let floors = (0..b.u(6)? + 1).map(|_| Floor::read(&mut b, &books)).collect::<Result<Vec<_>, _>>()?;
        let residues = (0..b.u(6)? + 1).map(|_| Residue::read(&mut b, &books)).collect::<Result<Vec<_>, _>>()?;
        let mut mappings = vec![];
        for _ in 0..b.u(6)? + 1 {
            if b.u(16)? != 0 {
                return Err(Error("a mapping of another kind"));
            }
            let n = if b.flag()? { b.u(4)? as usize + 1 } else { 1 };
            let bits = ilog(channels as u32 - 1);
            let mut coupling = vec![];
            if b.flag()? {
                for _ in 0..b.u(8)? + 1 {
                    let (m, a) = (b.u(bits)? as usize, b.u(bits)? as usize);
                    if m == a || m >= channels || a >= channels {
                        return Err(Error("channels that cannot be coupled"));
                    }
                    coupling.push((m, a));
                }
            }
            if b.u(2)? != 0 {
                return Err(Error("a mapping makes no sense"));
            }
            let mux = (0..channels).map(|_| Ok(if n > 1 { b.u(4)? as usize } else { 0 })).collect::<Result<Vec<_>, Error>>()?;
            let mut submaps = vec![];
            for _ in 0..n {
                b.skip(8)?;
                submaps.push((b.u(8)? as usize, b.u(8)? as usize));
            }
            if mux.iter().any(|m| *m >= n) || submaps.iter().any(|s| s.0 >= floors.len() || s.1 >= residues.len()) {
                return Err(Error("a mapping of what is not there"));
            }
            mappings.push(Mapping { coupling, mux, submaps });
        }
        let mut modes = vec![];
        for _ in 0..b.u(6)? + 1 {
            let long = b.flag()?;
            if b.u(16)? != 0 || b.u(16)? != 0 {
                return Err(Error("a mode of another kind"));
            }
            let m = b.u(8)? as usize;
            if m >= mappings.len() {
                return Err(Error("a mode of a mapping that is not there"));
            }
            modes.push((long, m));
        }
        if !b.flag()? {
            return Err(Error("the headers do not end as they should"));
        }
        Ok(Setup { channels, rate, blocks: [1 << small, 1 << large], books, floors, residues, mappings, modes })
    }
    /// How many samples the block of a packet has; its frames are a quarter of it and a quarter of that before (4.3.8). None: it is no packet of sound.
    pub fn block(&self, packet: &[u8]) -> Option<usize> {
        let mut b = Bits::new(packet);
        if b.flag().ok()? {
            return None;
        }
        let m = b.u(ilog(self.modes.len() as u32 - 1)).ok()? as usize;
        self.modes.get(m).map(|m| self.blocks[m.0 as usize])
    }
    /// Which channel of a packet is the n-th in the order of film (left, right, centre, deep, left and right beside, left and right behind, behind): 4.3.9.
    pub fn film_order(channels: usize) -> &'static [usize] {
        match channels {
            3 => &[0, 2, 1],
            5 => &[0, 2, 1, 3, 4],
            6 => &[0, 2, 1, 5, 3, 4],
            7 => &[0, 2, 1, 6, 3, 4, 5],
            8 => &[0, 2, 1, 7, 3, 4, 5, 6],
            _ => &[],
        }
    }
}
pub struct Decoder {
    s: Setup,
    mdct: [Mdct; 2],
    slopes: [Vec<f32>; 2],
    /// The right half of the block before, of each channel.
    before: Vec<Vec<f32>>,
    spectra: Vec<Vec<f32>>,
    time: Vec<f32>,
}
impl Decoder {
    pub fn new(s: Setup) -> Decoder {
        // 4.3.1
        let slope = |n: usize| (0..n / 2).map(|i| (std::f64::consts::FRAC_PI_2 * ((i as f64 + 0.5) / n as f64 * std::f64::consts::PI).sin().powi(2)).sin() as f32).collect();
        Decoder { mdct: s.blocks.map(Mdct::new), slopes: s.blocks.map(slope), before: vec![], spectra: vec![], time: vec![], s }
    }
    pub fn setup(&self) -> &Setup {
        &self.s
    }
    /// What comes next does not follow what was before.
    pub fn reset(&mut self) {
        self.before.clear();
    }
    /// The frames of a packet, interleaved, appended: the first one of a run has none. Channels are in the order of the stream. Err: it is no packet of sound.
    pub fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<usize, Error> {
        let s = &self.s;
        let bad = |_| Error("a packet is cut");
        let mut b = Bits::new(packet);
        if b.flag().map_err(bad)? {
            return Err(Error("a packet that is none of sound"));
        }
        let (long, mapping) = *s.modes.get(b.u(ilog(s.modes.len() as u32 - 1)).map_err(bad)? as usize).ok_or(Error("a packet of a mode that is not there"))?;
        let map = &s.mappings[mapping];
        let n = s.blocks[long as usize];
        let (ends, begins) = if long { (b.flag().map_err(bad)?, b.flag().map_err(bad)?) } else { (false, false) };
        // floors
        let mut curves = Vec::with_capacity(s.channels);
        for c in 0..s.channels {
            let f = &s.floors[map.submaps[map.mux[c]].0];
            // (a packet that is over here has no sound in this channel)
            curves.push(f.decode(&mut b, &s.books).unwrap_or(None));
        }
        // 4.3.3
        let mut none: Vec<bool> = curves.iter().map(Option::is_none).collect();
        for &(m, a) in &map.coupling {
            if !(none[m] && none[a]) {
                (none[m], none[a]) = (false, false);
            }
        }
        self.spectra.resize(s.channels, vec![]);
        for v in &mut self.spectra {
            v.clear();
            v.resize(n / 2, 0.0);
        }
        for (k, sub) in map.submaps.iter().enumerate() {
            let skip: Vec<bool> = (0..s.channels).filter(|c| map.mux[*c] == k).map(|c| none[c]).collect();
            let mut v: Vec<&mut [f32]> = self.spectra.iter_mut().enumerate().filter(|x| map.mux[x.0] == k).map(|x| &mut x.1[..]).collect();
            s.residues[sub.1].decode(&mut b, &s.books, &mut v, &skip);
        }
        // 4.3.5
        for &(m, a) in map.coupling.iter().rev() {
            for i in 0..n / 2 {
                let (x, y) = (self.spectra[m][i], self.spectra[a][i]);
                let (p, q) = match (x > 0.0, y > 0.0) {
                    (true, true) => (x, x - y),
                    (true, false) => (x + y, x),
                    (false, true) => (x, x + y),
                    (false, false) => (x - y, x),
                };
                (self.spectra[m][i], self.spectra[a][i]) = (p, q);
            }
        }
        // 4.3.6 to 4.3.8
        let first = self.before.len() != s.channels;
        let was = if first { 0 } else { self.before[0].len() * 2 };
        let frames = if first { 0 } else { was / 4 + n / 4 };
        let at = out.len();
        out.resize(at + frames * s.channels, 0.0);
        if first {
            self.before = vec![vec![]; s.channels];
        }
        self.time.resize(s.blocks[1], 0.0);
        let side = |whole: bool| if long && !whole { (n / 4 - s.blocks[0] / 4, 0usize) } else { (0, long as usize) };
        let ((left_at, left), (right_at, right)) = (side(ends), side(begins));
        for (c, curve) in curves.iter().enumerate() {
            let y = &mut self.time[..n];
            match curve {
                Some(k) => {
                    s.floors[map.submaps[map.mux[c]].0].apply(k, &mut self.spectra[c]);
                    self.mdct[long as usize].inverse(&self.spectra[c], y);
                }
                None => y.fill(0.0),
            }
            y[..left_at].fill(0.0);
            let l = &self.slopes[left];
            y[left_at..].iter_mut().zip(l).for_each(|(y, w)| *y *= w);
            let r = &self.slopes[right];
            y[n / 2 + right_at..].iter_mut().zip(r.iter().rev()).for_each(|(y, w)| *y *= w);
            y[n / 2 + right_at + r.len()..].fill(0.0);
            let old = &self.before[c];
            for (t, o) in out[at + c.min(frames * s.channels)..].iter_mut().step_by(s.channels).enumerate() {
                let mut v = old.get(t).copied().unwrap_or(0.0);
                if t + n / 4 >= was / 4 && t + n / 4 - was / 4 < n / 2 {
                    v += y[t + n / 4 - was / 4];
                }
                *o = if v.is_finite() { v } else { 0.0 };
            }
            self.before[c].clear();
            self.before[c].extend_from_slice(&y[n / 2..]);
        }
        Ok(frames)
    }
}
/// The three headers of a stream as Matroska keeps them (CodecPrivate of A_VORBIS: how many packets less one, and sizes of all but the last in pieces of 255).
pub fn laced(d: &[u8]) -> Option<[&[u8]; 3]> {
    if d.first() != Some(&2) {
        return None;
    }
    let mut at = 1;
    let mut size = || {
        let mut n = 0usize;
        loop {
            let b = *d.get(at)?;
            at += 1;
            n += b as usize;
            if b < 255 {
                return Some(n);
            }
        }
    };
    let (a, b) = (size()?, size()?);
    let d = &d[at..];
    Some([d.get(..a)?, d.get(a..a + b)?, d.get(a + b..)?])
}
