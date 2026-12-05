//! OpenEXR: scan lines and tiles, one part or several, any layer, every compression of the format, data windows of any place. What lossless modes hold
//! is exactly what was stored. (Deep pictures are told as such.)
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

#[derive(Clone, Debug, PartialEq)]
pub struct Error(pub String);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
type Res<T> = Result<T, Error>;
fn bad<T>(why: impl Into<String>) -> Res<T> {
    Err(Error(why.into()))
}
const ENDS: &str = "the file ends before its picture data";
/// Inflates a zlib stream to exactly so many bytes.
pub type Inflate<'a> = dyn Fn(&[u8], usize) -> Option<Vec<u8>> + Sync + 'a;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind { Uint, Half, Float }
impl Kind {
    fn bytes(self) -> usize { if self == Kind::Half { 2 } else { 4 } }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// With its layer: "diffuse.R".
    pub name: String,
    pub kind: Kind,
    linear: bool,
    xs: usize,
    ys: usize,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Compression { None, Rle, Zips, Zip, Piz, Pxr24, B44, B44a, Dwaa, Dwab }
impl Compression {
    fn of(n: u8) -> Option<Compression> {
        use Compression::*;
        [None, Rle, Zips, Zip, Piz, Pxr24, B44, B44a, Dwaa, Dwab].get(n as usize).copied()
    }
    /// As a file counts them.
    pub fn number(self) -> u8 { self as u8 }
    /// Lines of a chunk.
    pub fn lines(self) -> usize {
        use Compression::*;
        match self {
            None | Rle | Zips => 1,
            Zip | Pxr24 => 16,
            Piz | B44 | B44a | Dwaa => 32,
            Dwab => 256,
        }
    }
    pub fn name(self) -> &'static str {
        use Compression::*;
        match self {
            None => "none",
            Rle => "RLE",
            Zips => "ZIPS",
            Zip => "ZIP",
            Piz => "PIZ",
            Pxr24 => "PXR24",
            B44 => "B44",
            B44a => "B44A",
            Dwaa => "DWAA",
            Dwab => "DWAB",
        }
    }
}
/// From and to of both directions, the ends included.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Window { pub x0: i32, pub y0: i32, pub x1: i32, pub y1: i32 }
impl Window {
    pub fn width(&self) -> i64 { self.x1 as i64 - self.x0 as i64 + 1 }
    pub fn height(&self) -> i64 { self.y1 as i64 - self.y0 as i64 + 1 }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub view: String,
    pub deep: bool,
    /// Size of tiles; None = scan lines.
    pub tiles: Option<(usize, usize)>,
    pub compression: Compression,
    pub channels: Vec<Channel>,
    pub data: Window,
    pub display: Window,
    pub pixel_aspect: f32,
    pub timecode: Option<u32>,
    pub rate: Option<(i32, u32)>,
    /// Attributes of mattes by name (`cryptomatte/...`): key, text.
    pub mattes: Vec<(String, String)>,
    /// Where the offsets of its chunks are, and how many chunks of its largest size there are.
    table: usize,
    chunks: usize,
}
/// What can be taken as a picture: the channels of one layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub part: usize,
    /// "" = the channels without a layer of the only part.
    pub name: String,
    /// Names of its channels, without that of the layer.
    pub channels: Vec<String>,
    of: Of,
    /// Its channels have no layer in their names.
    plain: bool,
}
#[derive(Clone, Debug, PartialEq)]
enum Of {
    /// Places of red, green, blue; alpha.
    Rgb([usize; 3], Option<usize>),
    /// Luminance and two differences at half the size.
    Yc([usize; 3], Option<usize>),
    /// Luminance, depth, an id: the same three times.
    One(usize, Option<usize>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// As they are stored: colours are premultiplied by alpha.
    pub px: Vec<[f32; 4]>,
    pub alpha: bool,
}
pub struct Exr<'a> {
    d: &'a [u8],
    pub parts: Vec<Part>,
    multi: bool,
}
const MOST_PARTS: usize = 1024;
const MOST_CHANNELS: usize = 1024;
/// Pixels of a window.
const MOST: i64 = 1 << 27;
/// Pixels that a byte of a file stands for at most (a flat picture, well packed).
const DENSEST: i64 = 4096;

#[derive(Clone)]
struct Cur<'a> { d: &'a [u8], p: usize }
impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> Res<&'a [u8]> {
        match self.p.checked_add(n).and_then(|e| self.d.get(self.p..e)) {
            Some(s) => {
                self.p += n;
                Ok(s)
            }
            None => bad("the file ends too early"),
        }
    }
    fn arr<const N: usize>(&mut self) -> Res<[u8; N]> {
        self.take(N)?.first_chunk::<N>().copied().ok_or(Error("the file ends too early".into()))
    }
    fn u8(&mut self) -> Res<u8> { Ok(self.arr::<1>()?[0]) }
    fn u16(&mut self) -> Res<u16> { Ok(u16::from_le_bytes(self.arr()?)) }
    fn u32(&mut self) -> Res<u32> { Ok(u32::from_le_bytes(self.arr()?)) }
    fn i32(&mut self) -> Res<i32> { Ok(i32::from_le_bytes(self.arr()?)) }
    fn u64(&mut self) -> Res<u64> { Ok(u64::from_le_bytes(self.arr()?)) }
    fn f32(&mut self) -> Res<f32> { Ok(f32::from_le_bytes(self.arr()?)) }
    fn text(&mut self) -> Res<String> {
        let rest = self.d.get(self.p..).unwrap_or(&[]);
        let Some(n) = rest.iter().take(256).position(|c| *c == 0) else { return bad("a name has no end") };
        self.p += n + 1;
        Ok(String::from_utf8_lossy(&rest[..n]).into_owned())
    }
    fn window(&mut self) -> Res<Window> { Ok(Window { x0: self.i32()?, y0: self.i32()?, x1: self.i32()?, y1: self.i32()? }) }
}
pub fn is_exr(d: &[u8]) -> bool { d.starts_with(&[0x76, 0x2f, 0x31, 0x01]) }

fn channels(v: &[u8]) -> Res<Vec<Channel>> {
    let mut c = Cur { d: v, p: 0 };
    let mut out = vec![];
    loop {
        let name = c.text()?;
        if name.is_empty() {
            break;
        }
        let kind = match c.i32()? {
            0 => Kind::Uint,
            1 => Kind::Half,
            2 => Kind::Float,
            k => return bad(format!("a channel of kind {k} is not known")),
        };
        let linear = c.u8()? != 0;
        c.take(3)?;
        let (xs, ys) = (c.i32()?, c.i32()?);
        if !(1..=64).contains(&xs) || !(1..=64).contains(&ys) {
            return bad("the sampling of a channel makes no sense");
        }
        if out.len() >= MOST_CHANNELS {
            return bad("there are too many channels");
        }
        out.push(Channel { name, kind, linear, xs: xs as usize, ys: ys as usize });
    }
    if out.is_empty() {
        return bad("there are no channels");
    }
    Ok(out)
}
/// A header; None where there is an empty one.
fn header(c: &mut Cur, single_tiled: bool) -> Res<Option<(Part, Option<u32>)>> {
    let (mut chans, mut comp, mut data, mut display) = (None, None, None, None);
    let (mut name, mut view, mut kind, mut tiles, mut count) = (String::new(), String::new(), String::new(), None, None);
    let (mut pixel_aspect, mut timecode, mut rate) = (1.0, None, None);
    let mut mattes = vec![];
    let mut first = true;
    loop {
        let k = c.text()?;
        if k.is_empty() {
            if first {
                return Ok(None);
            }
            break;
        }
        first = false;
        c.text()?;
        let n = c.i32()?;
        let Ok(n) = usize::try_from(n) else { return bad("an attribute has no size") };
        let v = c.take(n)?;
        let mut a = Cur { d: v, p: 0 };
        let string = || String::from_utf8_lossy(v).trim_end_matches('\0').to_string();
        match k.as_str() {
            "channels" => chans = Some(channels(v)?),
            "compression" => comp = Some(a.u8()?),
            "dataWindow" => data = Some(a.window()?),
            "displayWindow" => display = Some(a.window()?),
            "pixelAspectRatio" => pixel_aspect = a.f32()?,
            "name" => name = string(),
            "view" => view = string(),
            "type" => kind = string(),
            "tiles" => tiles = Some((a.u32()? as usize, a.u32()? as usize, a.u8()?)),
            "chunkCount" => count = Some(a.u32()?),
            "timeCode" => timecode = Some(a.u32()?),
            "framesPerSecond" => rate = Some((a.i32()?, a.u32()?)),
            x if x.starts_with("cryptomatte/") && mattes.len() < 256 => mattes.push((k.clone(), string())),
            _ => {}
        }
    }
    let Some(channels) = chans else { return bad("there are no channels") };
    let Some(compression) = comp.and_then(Compression::of) else { return bad(format!("compression {} is not known", comp.unwrap_or(255))) };
    let (Some(data), Some(display)) = (data, display) else { return bad("there is no window") };
    for w in [&data, &display] {
        if w.width() < 1 || w.height() < 1 || w.width() > 1 << 24 || w.height() > 1 << 24 || w.width() * w.height() > MOST {
            return bad(format!("a window of {} x {} makes no sense", w.width(), w.height()));
        }
    }
    let tiled = kind.contains("tile") || kind.is_empty() && single_tiled;
    let tiles = match (tiled, tiles) {
        (false, _) => None,
        (true, Some((w, h, _))) if (1..=1 << 16).contains(&w) && (1..=1 << 16).contains(&h) => Some((w, h)),
        _ => return bad("the size of the tiles makes no sense"),
    };
    let (w, h) = (data.width() as usize, data.height() as usize);
    let chunks = match tiles {
        Some((tw, th)) => w.div_ceil(tw) * h.div_ceil(th),
        None => h.div_ceil(compression.lines()),
    };
    let p = Part { name, view, deep: kind.starts_with("deep"), tiles, compression, channels, data, display, pixel_aspect, timecode, rate, mattes, table: 0, chunks };
    Ok(Some((p, count)))
}
/// How many of from..=to a channel has that takes every n-th.
fn samples(from: i64, to: i64, n: usize) -> usize {
    let n = n as i64;
    (to.div_euclid(n) - (from - 1).div_euclid(n)).max(0) as usize
}
impl<'a> Exr<'a> {
    pub fn open(d: &'a [u8]) -> Res<Exr<'a>> {
        if !is_exr(d) {
            return bad("this is no OpenEXR file");
        }
        let mut c = Cur { d, p: 4 };
        let version = c.u32()?;
        if version & 0xff != 2 {
            return bad(format!("version {} of OpenEXR is not known", version & 0xff));
        }
        let (tiled, deep, multi) = (version & 0x200 != 0, version & 0x800 != 0, version & 0x1000 != 0);
        let mut parts = vec![];
        let mut counts = vec![];
        loop {
            match header(&mut c, tiled)? {
                Some((mut p, n)) => {
                    p.deep |= deep && !multi;
                    parts.push(p);
                    counts.push(n);
                }
                None if multi && !parts.is_empty() => break,
                None => return bad("there is no header"),
            }
            if !multi {
                break;
            }
            if parts.len() > MOST_PARTS {
                return bad("there are too many parts");
            }
        }
        // the tables of offsets follow, one behind the other
        let mut at = c.p;
        for (p, n) in parts.iter_mut().zip(counts) {
            p.table = at;
            // (levels of tiles that are smaller come after the first one)
            let n = n.map_or(p.chunks, |n| n as usize);
            if !p.deep && n < p.chunks {
                return bad("there are fewer parts of the picture than it needs");
            }
            at = n.checked_mul(8).and_then(|n| at.checked_add(n)).ok_or(Error("a table makes no sense".into()))?;
        }
        Ok(Exr { d, parts, multi })
    }
    /// Every layer of every part, the one that stands for the file first.
    pub fn layers(&self) -> Vec<Layer> {
        let mut out: Vec<Layer> = vec![];
        for (i, p) in self.parts.iter().enumerate() {
            let mut names: Vec<(&str, Vec<(usize, &str)>)> = vec![];
            for (k, c) in p.channels.iter().enumerate() {
                let (l, n) = c.name.rsplit_once('.').unwrap_or(("", c.name.as_str()));
                match names.iter_mut().find(|x| x.0 == l) {
                    Some(x) => x.1.push((k, n)),
                    None => names.push((l, vec![(k, n)])),
                }
            }
            for (l, ch) in names {
                let find = |w: &[&str]| ch.iter().find(|c| w.iter().any(|w| c.1.eq_ignore_ascii_case(w))).map(|c| c.0);
                let alpha = find(&["a", "alpha"]);
                let whole = |k: usize| p.channels[k].xs == 1 && p.channels[k].ys == 1;
                let part = if self.parts.len() > 1 && !p.name.is_empty() { p.name.as_str() } else { "" };
                let name = [part, l].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(".");
                let mut put = |of: Of, name: String, channels: Vec<String>| out.push(Layer { part: i, name, channels, of, plain: l.is_empty() });
                let said = || ch.iter().map(|c| c.1.to_string()).collect::<Vec<_>>();
                let rgb = [find(&["r", "red"]), find(&["g", "green"]), find(&["b", "blue"])];
                // normals, positions, vectors: as they come
                let xyz = [find(&["x", "u"]), find(&["y", "v"]), find(&["z", "w"])];
                match (rgb, find(&["y"]), find(&["ry"]), find(&["by"])) {
                    ([Some(r), Some(g), Some(b)], ..) if [r, g, b].into_iter().chain(alpha).all(whole) => {
                        put(Of::Rgb([r, g, b], alpha), name.clone(), ch.iter().filter(|c| [Some(r), Some(g), Some(b), alpha].contains(&Some(c.0))).map(|c| c.1.to_string()).collect());
                        // depth and the like beside the colours
                        for (k, n) in ch.iter().filter(|c| ![Some(r), Some(g), Some(b), alpha].contains(&Some(c.0)) && whole(c.0)) {
                            put(Of::One(*k, None), [name.as_str(), *n].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("."), vec![n.to_string()]);
                        }
                    }
                    (_, Some(y), Some(ry), Some(by)) if whole(y) && alpha.is_none_or(whole) => put(Of::Yc([y, ry, by], alpha), name, said()),
                    _ => match xyz {
                        [Some(x), Some(y), Some(z)] if [x, y, z].into_iter().all(whole) => put(Of::Rgb([x, y, z], None), name, said()),
                        _ => {
                            let all: Vec<_> = ch.iter().filter(|c| whole(c.0) && Some(c.0) != alpha).collect();
                            match all.as_slice() {
                                [one] => put(Of::One(one.0, alpha.filter(|a| whole(*a))), name, said()),
                                [] => {
                                    if let Some(a) = alpha.filter(|a| whole(*a)) {
                                        put(Of::One(a, None), name, said())
                                    }
                                }
                                all => {
                                    for c in all {
                                        put(Of::One(c.0, None), [name.as_str(), c.1].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("."), vec![c.1.to_string()]);
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
        // what a viewer shows: colours without a layer, else the first colours
        let best = (0..out.len()).min_by_key(|i| {
            let l = &out[*i];
            (self.parts[l.part].deep, matches!(l.of, Of::One(..)), !l.plain, l.part, *i)
        });
        if let Some(b) = best {
            let l = out.remove(b);
            out.insert(0, l);
        }
        out
    }
    fn offset(&self, p: &Part, k: usize) -> Res<usize> {
        let b = p.table.checked_add(k * 8).and_then(|a| self.d.get(a..a + 8)).and_then(|b| b.first_chunk::<8>());
        let Some(b) = b else { return bad(ENDS) };
        match usize::try_from(u64::from_le_bytes(*b)) {
            Ok(v) if v > 0 && v < self.d.len() => Ok(v),
            // a file that was still being written has none yet
            _ => bad(ENDS),
        }
    }
    /// The values of some channels of a chunk: (x, y, width, height, planes), in the data window.
    fn chunk(&self, pi: usize, k: usize, want: &[usize], inflate: &Inflate) -> Res<Block> {
        let (x, y, w, h, data) = self.raw(pi, k, inflate)?;
        let p = &self.parts[pi];
        let area = Area { channels: &p.channels, x0: p.data.x0 as i64 + x as i64, y0: p.data.y0 as i64 + y as i64, w, h };
        Ok(Block { x, y, w, h, planes: area.planes(&data, want) })
    }
    /// Unpacked: where a chunk lies in the data window, and its lines, in each of them one channel after the other.
    fn raw(&self, pi: usize, k: usize, inflate: &Inflate) -> Res<(usize, usize, usize, usize, std::borrow::Cow<'a, [u8]>)> {
        let p = &self.parts[pi];
        let mut c = Cur { d: self.d, p: self.offset(p, k)? };
        if self.multi && c.i32()? != pi as i32 {
            return bad("a chunk belongs to another part");
        }
        let (w, h) = (p.data.width() as usize, p.data.height() as usize);
        let (x, y, bw, bh) = match p.tiles {
            Some((tw, th)) => {
                let (tx, ty, lx, ly) = (c.i32()?, c.i32()?, c.i32()?, c.i32()?);
                let (Ok(tx), Ok(ty)) = (usize::try_from(tx), usize::try_from(ty)) else { return bad("a tile lies nowhere") };
                if (lx, ly) != (0, 0) || tx >= w.div_ceil(tw) || ty >= h.div_ceil(th) {
                    return bad("a tile lies nowhere");
                }
                (tx * tw, ty * th, tw.min(w - tx * tw), th.min(h - ty * th))
            }
            None => {
                let y = c.i32()? as i64 - p.data.y0 as i64;
                if y < 0 || y >= h as i64 || y as usize % p.compression.lines() != 0 {
                    return bad("a line lies nowhere");
                }
                (0, y as usize, w, p.compression.lines().min(h - y as usize))
            }
        };
        let n = c.i32()?;
        let Ok(n) = usize::try_from(n) else { return bad("a chunk has no size") };
        let Ok(raw) = c.take(n) else { return bad(ENDS) };
        let (x0, y0) = (p.data.x0 as i64 + x as i64, p.data.y0 as i64 + y as i64);
        let area = Area { channels: &p.channels, x0, y0, w: bw, h: bh };
        let size = area.bytes();
        if size > 1 << 31 || size > self.d.len().saturating_mul(DENSEST as usize * 4) {
            return bad("a chunk is too large");
        }
        // (what did not become smaller is stored as it is)
        let data = if n == size || p.compression == Compression::None { std::borrow::Cow::Borrowed(raw) } else { std::borrow::Cow::Owned(unpack(p.compression, raw, &area, inflate)?) };
        if data.len() != size {
            return bad("a chunk has the wrong size");
        }
        Ok((x, y, bw, bh, data))
    }
    /// A layer on the display window; what lies outside of the data window is nothing.
    pub fn pixels(&self, l: &Layer, inflate: &Inflate) -> Res<Pixels> {
        let Some(p) = self.parts.get(l.part) else { return bad("there is no such part") };
        if p.deep {
            return bad("deep pictures are not read; write it flat");
        }
        if p.data.width() * p.data.height() > self.d.len() as i64 * DENSEST || p.chunks > self.d.len() / 8 {
            return bad(ENDS);
        }
        // the first of them has to be there before anything is made ready
        self.offset(p, 0)?;
        self.offset(p, p.chunks - 1)?;
        let (want, alpha): (Vec<usize>, _) = match &l.of {
            Of::Rgb(c, a) | Of::Yc(c, a) => (c.iter().copied().chain(*a).collect(), a.is_some()),
            Of::One(c, a) => (std::iter::once(*c).chain(*a).collect(), a.is_some()),
        };
        let (w, h) = (p.display.width() as usize, p.display.height() as usize);
        let blocks = self.blocks(l.part, &want, inflate)?;
        let mut px = vec![[0.0, 0.0, 0.0, if alpha { 0.0 } else { 1.0 }]; w * h];
        // where the data window lies on the display window
        let (dx, dy) = (p.data.x0 as i64 - p.display.x0 as i64, p.data.y0 as i64 - p.display.y0 as i64);
        let colours = want.len() - alpha as usize;
        let yc = matches!(l.of, Of::Yc(..));
        for b in &blocks {
            for y in 0..b.h {
                let oy = dy + (b.y + y) as i64;
                if oy < 0 || oy >= h as i64 {
                    continue;
                }
                let ox = dx + b.x as i64;
                let from = (-ox).clamp(0, b.w as i64) as usize;
                let to = (w as i64 - ox).clamp(from as i64, b.w as i64) as usize;
                for x in from..to {
                    let o = &mut px[oy as usize * w + (ox + x as i64) as usize];
                    for (k, v) in b.planes.iter().enumerate() {
                        let v = v.at(x, y);
                        if colours == 1 && k == 0 {
                            o[..3].fill(v)
                        } else if k < colours {
                            o[k] = v
                        } else {
                            o[3] = v
                        }
                    }
                    if yc {
                        // (R - Y) / Y and (B - Y) / Y
                        let [y, ry, by, a] = *o;
                        let (r, b) = ((ry + 1.0) * y, (by + 1.0) * y);
                        *o = [r, (y - r * 0.2126 - b * 0.0722) / 0.7152, b, a];
                    }
                }
            }
        }
        Ok(Pixels { width: w as u32, height: h as u32, px, alpha })
    }
    /// Straight RGBA in halves, as a layer of halves holds them, into rows of `row` bytes: without a way through floats. False (and nothing is
    /// written): the layer is of another kind, or of tiles.
    pub fn halves(&self, l: &Layer, out: &mut [u8], row: usize, inflate: &Inflate) -> Res<bool> {
        let (Some(p), Of::Rgb(rgb, alpha)) = (self.parts.get(l.part), &l.of) else { return Ok(false) };
        let used: Vec<usize> = rgb.iter().copied().chain(*alpha).collect();
        if p.deep || p.tiles.is_some() || used.iter().any(|k| p.channels[*k].kind != Kind::Half) {
            return Ok(false);
        }
        let (w, h) = (p.display.width() as usize, p.display.height() as usize);
        if row < w * 8 || out.len() < row * h {
            return bad("the buffer is too small");
        }
        if p.data.width() * p.data.height() > self.d.len() as i64 * DENSEST || p.chunks > self.d.len() / 8 {
            return bad(ENDS);
        }
        self.offset(p, 0)?;
        self.offset(p, p.chunks - 1)?;
        let (dx, dy) = (p.data.x0 as i64 - p.display.x0 as i64, p.data.y0 as i64 - p.display.y0 as i64);
        let lines = p.compression.lines() as i64;
        // what lies outside of the data window is nothing; opaque where there is no alpha
        let nothing: [u8; 8] = if alpha.is_some() { [0; 8] } else { [0, 0, 0, 0, 0, 0, 0, 0x3c] };
        let (dw, dh) = (p.data.width(), p.data.height());
        if dx > 0 || dy > 0 || dx + dw < w as i64 || dy + dh < h as i64 {
            out[..row * h].chunks_exact_mut(row).for_each(|r| r[..w * 8].as_chunks_mut::<8>().0.iter_mut().for_each(|c| *c = nothing));
        }
        // the rows of every chunk, which are nobody else's: (chunk, its first row, rows)
        let mut tasks = Vec::with_capacity(p.chunks);
        let mut rest = &mut out[..row * h];
        let mut at = 0i64;
        for k in 0..p.chunks as i64 {
            let (a, b) = ((dy + k * lines).clamp(at, h as i64), (dy + ((k + 1) * lines).min(dh)).clamp(at, h as i64));
            let (_, tail) = rest.split_at_mut((a - at) as usize * row);
            let (mine, tail) = tail.split_at_mut((b - a) as usize * row);
            if !mine.is_empty() {
                tasks.push((k as usize, a, mine));
            }
            (rest, at) = (tail, b);
        }
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(tasks.len().max(1));
        let tasks = std::sync::Mutex::new(tasks.into_iter());
        let run = || -> Res<()> {
            let mut buf = vec![];
            loop {
                let Some((k, first, rows)) = tasks.lock().unwrap_or_else(|e| e.into_inner()).next() else { return Ok(()) };
                let (_, y, bw, bh) = self.lines_of(l.part, k, inflate, &mut buf)?;
                let area = Area { channels: &p.channels, x0: p.data.x0 as i64, y0: p.data.y0 as i64 + y as i64, w: bw, h: bh };
                let at = area.starts(&used);
                for (j, r) in rows.chunks_exact_mut(row).enumerate() {
                    let cy = (first + j as i64 - dy - y as i64) as usize;
                    let from = (-dx).clamp(0, bw as i64) as usize;
                    let to = (w as i64 - dx).clamp(from as i64, bw as i64) as usize;
                    let line = |k: usize| buf.get(at[cy][k] + from * 2..at[cy][k] + to * 2).unwrap_or(&[]).as_chunks::<2>().0;
                    let o = &mut r[((dx.max(0)) as usize) * 8..][..(to - from) * 8];
                    let (red, green, blue) = (line(0), line(1), line(2));
                    if alpha.is_some() {
                        for (((o, r), (g, b)), a) in o.as_chunks_mut::<8>().0.iter_mut().zip(red).zip(green.iter().zip(blue)).zip(line(3)) {
                            let c = half::f16::from_le_bytes(*a).to_f32();
                            // straight, as it is premultiplied in the file
                            let s = |v: &[u8; 2]| if c != 0.0 && c != 1.0 { half::f16::from_f32(half::f16::from_le_bytes(*v).to_f32() / c).to_le_bytes() } else { *v };
                            let (r, g, b) = (s(r), s(g), s(b));
                            *o = [r[0], r[1], g[0], g[1], b[0], b[1], a[0], a[1]];
                        }
                    } else {
                        for ((o, r), (g, b)) in o.as_chunks_mut::<8>().0.iter_mut().zip(red).zip(green.iter().zip(blue)) {
                            *o = [r[0], r[1], g[0], g[1], b[0], b[1], 0, 0x3c];
                        }
                    }
                }
            }
        };
        std::thread::scope(|s| {
            let all: Vec<_> = (0..threads).map(|_| s.spawn(run)).collect();
            for t in all {
                match t.join() {
                    Ok(r) => r?,
                    Err(_) => return bad("a chunk cannot be read"),
                }
            }
            Ok(true)
        })
    }
    /// The lines of a chunk as a file without compression has them: (x, y, width, height) in the data window.
    fn lines_of(&self, pi: usize, k: usize, inflate: &Inflate, out: &mut Vec<u8>) -> Res<(usize, usize, usize, usize)> {
        let (x, y, bw, bh, data) = self.raw(pi, k, inflate)?;
        out.clear();
        out.extend_from_slice(&data);
        Ok((x, y, bw, bh))
    }
    fn blocks(&self, part: usize, want: &[usize], inflate: &Inflate) -> Res<Vec<Block>> {
        let n = self.parts[part].chunks;
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(n);
        let next = AtomicUsize::new(0);
        let run = || -> Res<Vec<Block>> {
            let mut out = vec![];
            loop {
                let k = next.fetch_add(1, Relaxed);
                if k >= n {
                    return Ok(out);
                }
                match self.chunk(part, k, want, inflate) {
                    Ok(b) => out.push(b),
                    Err(e) => {
                        next.store(n, Relaxed);
                        return Err(e);
                    }
                }
            }
        };
        std::thread::scope(|s| {
            let all: Vec<_> = (0..threads).map(|_| s.spawn(run)).collect();
            let mut out = vec![];
            for t in all {
                match t.join() {
                    Ok(v) => out.extend(v?),
                    Err(_) => return bad("a chunk cannot be read"),
                }
            }
            Ok(out)
        })
    }
}
struct Block { x: usize, y: usize, w: usize, h: usize, planes: Vec<Plane> }
/// Values of a channel; `xs`, `ys`: how many pixels each stands for, from which place on.
struct Plane { v: Vec<f32>, w: usize, h: usize, xs: usize, ys: usize, x0: i64, y0: i64 }
impl Plane {
    fn at(&self, x: usize, y: usize) -> f32 {
        if self.xs == 1 && self.ys == 1 {
            return self.v[y * self.w + x];
        }
        let place = |p: i64, n: usize, first: i64, most: usize| (p.div_euclid(n as i64) - first).clamp(0, most.max(1) as i64 - 1) as usize;
        // the first one in here is the first whole multiple
        let first = |from: i64, n: usize| (from + n as i64 - 1).div_euclid(n as i64);
        let i = place(self.x0 + x as i64, self.xs, first(self.x0, self.xs), self.w);
        let j = place(self.y0 + y as i64, self.ys, first(self.y0, self.ys), self.h);
        self.v.get(j * self.w + i).copied().unwrap_or(0.0)
    }
}
/// A rectangle of some channels: their values lie line by line, in every line one channel after the other.
struct Area<'a> { channels: &'a [Channel], x0: i64, y0: i64, w: usize, h: usize }
/// The size of a channel in an area, and where its data begin when all of one channel lie together.
struct Span { w: usize, h: usize, at: usize, bytes: usize }
impl Area<'_> {
    fn span(&self, c: &Channel) -> (usize, usize) {
        (samples(self.x0, self.x0 + self.w as i64 - 1, c.xs), samples(self.y0, self.y0 + self.h as i64 - 1, c.ys))
    }
    fn bytes(&self) -> usize {
        self.channels.iter().map(|c| { let (w, h) = self.span(c); w * h * c.kind.bytes() }).sum()
    }
    fn spans(&self) -> Vec<Span> {
        let mut at = 0;
        self.channels.iter().map(|c| {
            let (w, h) = self.span(c);
            let s = Span { w, h, at, bytes: c.kind.bytes() };
            at += w * h * c.kind.bytes();
            s
        }).collect()
    }
    fn has_line(&self, c: &Channel, y: usize) -> bool { (self.y0 + y as i64).rem_euclid(c.ys as i64) == 0 }
    /// Data that lie channel by channel, line by line as a file without compression has them.
    fn by_lines(&self, v: &[u8]) -> Vec<u8> {
        let spans = self.spans();
        let mut done = vec![0usize; spans.len()];
        let mut out = Vec::with_capacity(v.len());
        for y in 0..self.h {
            for (k, c) in self.channels.iter().enumerate() {
                if self.has_line(c, y) {
                    let n = spans[k].w * spans[k].bytes;
                    let at = spans[k].at + done[k] * n;
                    out.extend_from_slice(v.get(at..at + n).unwrap_or(&[]));
                    done[k] += 1;
                }
            }
        }
        out
    }
    /// For every line where the data of some channels begin (they have every line).
    fn starts(&self, want: &[usize]) -> Vec<Vec<usize>> {
        let spans = self.spans();
        let mut at = 0;
        (0..self.h)
            .map(|y| {
                let mut line = vec![0; want.len()];
                for (k, _) in self.channels.iter().enumerate().filter(|x| self.has_line(x.1, y)) {
                    want.iter().zip(&mut line).filter(|x| *x.0 == k).for_each(|x| *x.1 = at);
                    at += spans[k].w * spans[k].bytes;
                }
                line
            })
            .collect()
    }
    fn planes(&self, d: &[u8], want: &[usize]) -> Vec<Plane> {
        let spans = self.spans();
        let mut out: Vec<Plane> = want.iter().map(|k| {
            let (c, s) = (&self.channels[*k], &spans[*k]);
            Plane { v: Vec::with_capacity(s.w * s.h), w: s.w, h: s.h, xs: c.xs, ys: c.ys, x0: self.x0, y0: self.y0 }
        }).collect();
        let mut at = 0;
        for y in 0..self.h {
            for (k, c) in self.channels.iter().enumerate() {
                if !self.has_line(c, y) {
                    continue;
                }
                let n = spans[k].w * spans[k].bytes;
                let line = d.get(at..at + n).unwrap_or(&[]);
                at += n;
                for (o, _) in out.iter_mut().zip(want).filter(|x| *x.1 == k) {
                    match c.kind {
                        Kind::Half => o.v.extend(line.as_chunks::<2>().0.iter().map(|b| half::f16::from_le_bytes(*b).to_f32())),
                        Kind::Float => o.v.extend(line.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b))),
                        Kind::Uint => o.v.extend(line.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b) as f32)),
                    }
                }
            }
        }
        out
    }
}
// ------------------------------------------------------------------ compressions
fn unpack(c: Compression, d: &[u8], a: &Area, inflate: &Inflate) -> Res<Vec<u8>> {
    let n = a.bytes();
    let zip = |d: &[u8], n: usize| inflate(d, n).ok_or(Error("compressed data make no sense".into()));
    match c {
        Compression::None => Ok(d.to_vec()),
        Compression::Zip | Compression::Zips => Ok(undo(zip(d, n)?)),
        Compression::Rle => Ok(undo(rle(d, n)?)),
        Compression::Piz => piz(d, a),
        Compression::Pxr24 => pxr24(d, a, inflate),
        Compression::B44 | Compression::B44a => b44(d, a),
        Compression::Dwaa | Compression::Dwab => dwa(d, a, inflate),
    }
}
/// Differences of bytes, and the halves of words apart from each other.
fn undo(mut v: Vec<u8>) -> Vec<u8> {
    let mut last = 128u8;
    for b in &mut v {
        last = last.wrapping_add(*b).wrapping_sub(128);
        *b = last;
    }
    let (even, odd) = v.split_at(v.len().div_ceil(2));
    let mut out = vec![0u8; v.len()];
    for (o, (a, b)) in out.as_chunks_mut::<2>().0.iter_mut().zip(even.iter().zip(odd)) {
        *o = [*a, *b];
    }
    // an odd one at the end
    if let (Some(o), true) = (out.last_mut(), even.len() > odd.len()) {
        *o = even[even.len() - 1];
    }
    out
}
fn rle(d: &[u8], n: usize) -> Res<Vec<u8>> {
    let mut out = Vec::with_capacity(n);
    let mut c = Cur { d, p: 0 };
    while c.p < d.len() {
        let k = c.u8()? as i8;
        if k < 0 {
            out.extend_from_slice(c.take(-(k as i32) as usize)?)
        } else {
            let b = c.u8()?;
            out.extend(std::iter::repeat_n(b, k as usize + 1))
        }
        if out.len() > n {
            return bad("a run is too long");
        }
    }
    if out.len() != n { bad("runs are too short") } else { Ok(out) }
}
fn pxr24(d: &[u8], a: &Area, inflate: &Inflate) -> Res<Vec<u8>> {
    // half 2 bytes, float 3, uint 4
    let per = |c: &Channel| match c.kind { Kind::Half => 2, Kind::Float => 3, Kind::Uint => 4 };
    let n: usize = a.channels.iter().map(|c| { let (w, h) = a.span(c); w * h * per(c) }).sum();
    let Some(v) = inflate(d, n) else { return bad("compressed data make no sense") };
    let mut out = Vec::with_capacity(a.bytes());
    let mut at = 0;
    for y in 0..a.h {
        for c in a.channels.iter().filter(|c| a.has_line(c, y)) {
            let (w, k) = (a.span(c).0, per(c));
            let line = &v[at..at + w * k];
            at += w * k;
            let mut x = 0u32;
            for i in 0..w {
                // the bytes lie apart, the highest first
                let mut diff = 0u32;
                for b in 0..k {
                    diff = diff << 8 | line[b * w + i] as u32;
                }
                if c.kind == Kind::Float {
                    diff <<= 8;
                }
                x = x.wrapping_add(diff);
                match c.kind {
                    Kind::Half => out.extend((x as u16).to_le_bytes()),
                    _ => out.extend(x.to_le_bytes()),
                }
            }
        }
    }
    Ok(out)
}
fn b44(d: &[u8], a: &Area) -> Res<Vec<u8>> {
    let mut c = Cur { d, p: 0 };
    let mut out = vec![0u8; a.bytes()];
    for (ch, s) in a.channels.iter().zip(a.spans()) {
        if ch.kind != Kind::Half {
            let n = s.w * s.h * s.bytes;
            out[s.at..s.at + n].copy_from_slice(c.take(n)?);
            continue;
        }
        for y in (0..s.h).step_by(4) {
            for x in (0..s.w).step_by(4) {
                let head: [u8; 3] = c.arr()?;
                let mut v = [0u16; 16];
                if head[2] >= 13 << 2 {
                    v.fill(u16::from_be_bytes([head[0], head[1]]));
                } else {
                    let rest: [u8; 11] = c.arr()?;
                    let mut b = [0u8; 14];
                    b[..3].copy_from_slice(&head);
                    b[3..].copy_from_slice(&rest);
                    // a value, a shift, and fifteen differences of six bits
                    let bits = b[2..].iter().fold(0u128, |v, x| v << 8 | *x as u128);
                    let shift = (b[2] >> 2) as u32;
                    let part = |i: usize| ((bits >> (84 - 6 * i)) & 63) as u32;
                    let bias = 0x20u32 << shift;
                    let diff = |from: u16, i: usize| (from as u32).wrapping_add(part(i) << shift).wrapping_sub(bias) as u16;
                    v[0] = u16::from_be_bytes([b[0], b[1]]);
                    // down the first column, then along the lines
                    const FROM: [(usize, usize); 15] = [(4, 0), (8, 4), (12, 8), (1, 0), (5, 4), (9, 8), (13, 12), (2, 1), (6, 5), (10, 9), (14, 13), (3, 2), (7, 6), (11, 10), (15, 14)];
                    for (i, (to, from)) in FROM.into_iter().enumerate() {
                        v[to] = diff(v[from], i);
                    }
                }
                for (i, s16) in v.iter().enumerate() {
                    let (px, py) = (x + i % 4, y + i / 4);
                    if px >= s.w || py >= s.h {
                        continue;
                    }
                    let mut h = if s16 & 0x8000 != 0 { s16 & 0x7fff } else { !s16 };
                    if ch.linear {
                        let f = half::f16::from_bits(h);
                        h = if !f.is_finite() { 0 } else if f.to_f32() >= 8.0 * 65504f32.ln() { half::f16::MAX.to_bits() } else { half::f16::from_f32((f.to_f32() / 8.0).exp()).to_bits() };
                    }
                    let at = s.at + (py * s.w + px) * 2;
                    out[at..at + 2].copy_from_slice(&h.to_le_bytes());
                }
            }
        }
    }
    Ok(a.by_lines(&out))
}
// ------------------------------------------------------------------ PIZ
/// Bits, the highest of a byte first.
struct Bits<'a> { d: &'a [u8], p: usize, acc: u64, n: u32 }
impl Bits<'_> {
    fn fill(&mut self) {
        while self.n <= 56 {
            let b = self.d.get(self.p).copied().unwrap_or(0);
            self.p += 1;
            self.acc |= (b as u64) << (56 - self.n);
            self.n += 8;
        }
    }
    fn get(&mut self, k: u32) -> u32 {
        self.fill();
        let v = (self.acc >> (64 - k)) as u32;
        self.drop(k);
        v
    }
    fn drop(&mut self, k: u32) {
        self.acc = if k >= 64 { 0 } else { self.acc << k };
        self.n -= k.min(self.n);
    }
    /// More was taken than there is.
    fn over(&self) -> bool { self.p.saturating_sub(self.n as usize / 8) > self.d.len() }
}
/// Longest code of a table.
const LONGEST: usize = 58;
const FAST: u32 = 12;
struct Codes {
    /// First code and place of its symbol, by length; how many there are.
    first: [(u64, usize, u64); LONGEST + 1],
    symbols: Vec<u32>,
    fast: Vec<(u32, u8)>,
}
impl Codes {
    /// Lengths of the codes of symbols from `from` on.
    fn new(lengths: &[u8], from: usize) -> Res<Codes> {
        let mut n = [0u64; LONGEST + 1];
        lengths.iter().for_each(|l| n[*l as usize] += 1);
        n[0] = 0;
        let mut first = [(0u64, 0usize, 0u64); LONGEST + 1];
        let mut code = 0u64;
        for l in (1..=LONGEST).rev() {
            first[l] = (code, 0, n[l]);
            code = (code + n[l]) >> 1;
        }
        let mut at = 0;
        for f in first.iter_mut().skip(1) {
            f.1 = at;
            at += f.2 as usize;
        }
        let mut symbols = vec![0u32; at];
        let mut next = [0usize; LONGEST + 1];
        let mut fast = vec![(0u32, 0u8); 1 << FAST];
        for (i, l) in lengths.iter().enumerate().filter(|x| *x.1 > 0) {
            let l = *l as usize;
            let code = first[l].0 + next[l] as u64;
            symbols[first[l].1 + next[l]] = (from + i) as u32;
            next[l] += 1;
            if l < 64 && code >> l != 0 {
                return bad("a table of codes makes no sense");
            }
            if l as u32 <= FAST {
                let k = (code << (FAST - l as u32)) as usize;
                fast[k..k + (1 << (FAST - l as u32))].fill(((from + i) as u32, l as u8));
            }
        }
        Ok(Codes { first, symbols, fast })
    }
    fn next(&self, b: &mut Bits) -> Res<u32> {
        b.fill();
        let (s, l) = self.fast[(b.acc >> (64 - FAST)) as usize];
        if l > 0 {
            b.drop(l as u32);
            return Ok(s);
        }
        // (a fill leaves at least 57 bits; the one code that can be longer does not occur in what is written)
        for l in FAST as usize + 1..=LONGEST.min(57) {
            let code = b.acc >> (64 - l);
            let (first, at, n) = self.first[l];
            if code >= first && code - first < n {
                b.drop(l as u32);
                return Ok(self.symbols[at + (code - first) as usize]);
            }
        }
        bad("a code makes no sense")
    }
}
/// Words that were packed with codes of Huffman and runs.
fn huffman(d: &[u8], n: usize) -> Res<Vec<u16>> {
    if d.is_empty() && n == 0 {
        return Ok(vec![]);
    }
    let mut c = Cur { d, p: 0 };
    let (from, to) = (c.u32()? as usize, c.u32()? as usize);
    let _table = c.u32()?;
    let bits = c.u32()? as usize;
    c.u32()?;
    if from > 65536 || to > 65536 || from > to {
        return bad("a table of codes makes no sense");
    }
    // lengths of the codes, six bits each; long and short runs of those that have none
    let mut b = Bits { d: &d[c.p..], p: 0, acc: 0, n: 0 };
    let mut lengths = vec![0u8; to - from + 1];
    let mut i = 0;
    while i < lengths.len() {
        let l = b.get(6) as usize;
        if l < 59 {
            lengths[i] = l as u8;
            i += 1;
            continue;
        }
        i += if l == 63 { b.get(8) as usize + 6 } else { l - 59 + 2 };
        if i > lengths.len() {
            return bad("a table of codes makes no sense");
        }
    }
    if b.over() {
        return bad(ENDS);
    }
    // the data begin with the next whole byte
    let start = c.p + (b.p - b.n as usize / 8);
    let Some(body) = d.get(start..).filter(|x| x.len() >= bits.div_ceil(8)) else { return bad(ENDS) };
    let codes = Codes::new(&lengths, from)?;
    let mut b = Bits { d: &body[..bits.div_ceil(8)], p: 0, acc: 0, n: 0 };
    let mut out: Vec<u16> = Vec::with_capacity(n);
    while out.len() < n {
        let s = codes.next(&mut b)? as usize;
        if s == to {
            // the one before again
            let k = b.get(8) as usize;
            let Some(l) = out.last().copied() else { return bad("a run has no beginning") };
            if out.len() + k > n {
                return bad("a run is too long");
            }
            out.extend(std::iter::repeat_n(l, k));
        } else {
            out.push(s as u16);
        }
        if b.over() {
            return bad(ENDS);
        }
    }
    Ok(out)
}
fn decode14(l: u16, h: u16) -> (u16, u16) {
    let (ls, hs) = (l as i16 as i32, h as i16 as i32);
    let a = ls + (hs & 1) + (hs >> 1);
    (a as u16, (a as i16 as i32 - hs) as u16)
}
fn decode16(l: u16, h: u16) -> (u16, u16) {
    let (m, d) = (l as i32, h as i32);
    let b = (m - (d >> 1)) & 0xffff;
    ((d + b - 0x8000) as u16, b as u16)
}
/// Two-dimensional wavelet of `w` by `h` values, `step` apart along a line and `line` from one to the next.
fn wavelet(v: &mut [u16], w: usize, step: usize, h: usize, line: usize, most: u16) {
    let pair = |a: u16, b: u16| if most < 1 << 14 { decode14(a, b) } else { decode16(a, b) };
    let n = w.min(h);
    if n == 0 {
        return;
    }
    let mut p2 = 1usize;
    while p2 <= n {
        p2 <<= 1;
    }
    p2 >>= 1;
    let mut p = p2 >> 1;
    while p >= 1 {
        let mut y = 0;
        while y + p2 <= h {
            let mut x = 0;
            while x + p2 <= w {
                let at = [y * line + x * step, y * line + (x + p) * step, (y + p) * line + x * step, (y + p) * line + (x + p) * step];
                let (a, c) = pair(v[at[0]], v[at[2]]);
                let (b, d) = pair(v[at[1]], v[at[3]]);
                (v[at[0]], v[at[1]]) = pair(a, b);
                (v[at[2]], v[at[3]]) = pair(c, d);
                x += p2;
            }
            // the odd column
            if w & p != 0 {
                let (i, j) = (y * line + x * step, (y + p) * line + x * step);
                (v[i], v[j]) = pair(v[i], v[j]);
            }
            y += p2;
        }
        // the odd line
        if h & p != 0 {
            let mut x = 0;
            while x + p2 <= w {
                let (i, j) = (y * line + x * step, y * line + (x + p) * step);
                (v[i], v[j]) = pair(v[i], v[j]);
                x += p2;
            }
        }
        p2 = p;
        p >>= 1;
    }
}
fn piz(d: &[u8], a: &Area) -> Res<Vec<u8>> {
    let mut c = Cur { d, p: 0 };
    // which values there are
    let (lo, hi) = (c.u16()? as usize, c.u16()? as usize);
    let mut there = vec![0u8; 8192];
    if hi >= 8192 {
        return bad("a table of values makes no sense");
    }
    if lo <= hi {
        there[lo..=hi].copy_from_slice(c.take(hi - lo + 1)?);
    }
    let mut lut = vec![0u16; 65536];
    let mut k = 0;
    for i in 0..65536usize {
        if i == 0 || there[i >> 3] >> (i & 7) & 1 != 0 {
            lut[k] = i as u16;
            k += 1;
        }
    }
    let most = (k - 1) as u16;
    let n = c.i32()?;
    let Ok(n) = usize::try_from(n) else { return bad("compressed data make no sense") };
    let mut v = huffman(c.take(n)?, a.bytes() / 2)?;
    for s in a.spans() {
        let words = s.bytes / 2;
        let all = &mut v[s.at / 2..s.at / 2 + s.w * s.h * words];
        for j in 0..words {
            if j < all.len() {
                wavelet(&mut all[j..], s.w, words, s.h, s.w * words, most);
            }
        }
    }
    let bytes: Vec<u8> = v.iter().flat_map(|x| lut[*x as usize].to_le_bytes()).collect();
    Ok(a.by_lines(&bytes))
}
// ------------------------------------------------------------------ DWA
#[derive(Copy, Clone, Debug, PartialEq)]
enum Scheme { Unknown, Dct, Rle }
struct Rule { suffix: String, scheme: Scheme, kind: Kind, colour: Option<usize>, any_case: bool }
/// What files of the first version mean without saying it.
fn old_rules() -> Vec<Rule> {
    let mut v = vec![];
    for (names, colour) in [(&["r", "red"][..], Some(0)), (&["g", "grn", "green"], Some(1)), (&["b", "blu", "blue"], Some(2)), (&["y", "by", "ry"], None)] {
        for n in names {
            for kind in [Kind::Half, Kind::Float] {
                v.push(Rule { suffix: n.to_string(), scheme: Scheme::Dct, kind, colour, any_case: true });
            }
        }
    }
    for kind in [Kind::Uint, Kind::Half, Kind::Float] {
        v.push(Rule { suffix: "a".into(), scheme: Scheme::Rle, kind, colour: None, any_case: true });
    }
    v
}
/// Where a coefficient of a block lies.
pub(crate) const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63,
];
/// The transform back, of lines and then of columns.
fn idct(v: &mut [f32; 64], basis: &[[f32; 8]; 8]) {
    let mut t = [0f32; 64];
    for y in 0..8 {
        for x in 0..8 {
            t[y * 8 + x] = (0..8).map(|k| v[y * 8 + k] * basis[k][x]).sum();
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            v[y * 8 + x] = (0..8).map(|k| t[k * 8 + x] * basis[k][y]).sum();
        }
    }
}
pub(crate) fn basis() -> [[f32; 8]; 8] {
    std::array::from_fn(|k| std::array::from_fn(|x| if k == 0 { 0.125f32.sqrt() } else { 0.5 * ((2 * x + 1) as f32 * k as f32 * std::f32::consts::PI / 16.0).cos() }))
}
/// Values are kept in a curve that is more even to the eye.
fn to_linear(bits: u16) -> u16 {
    let f = half::f16::from_bits(bits);
    if !f.is_finite() || f.to_f32() == 0.0 {
        return 0;
    }
    let x = f.to_f32().abs();
    let y = if x <= 1.0 { x.powf(2.2) } else { 9.025_013f32.powf(x - 1.0) };
    half::f16::from_f32(y.copysign(f.to_f32())).to_bits()
}
/// Blocks of 8 by 8 of one channel or of three: words of `w` by `h` each.
#[allow(clippy::too_many_arguments)]
fn blocks(n: usize, w: usize, h: usize, ac: &mut &[u16], dc: &mut &[u16], lut: Option<&[u16]>, b: &[[f32; 8]; 8]) -> Res<Vec<Vec<u16>>> {
    let (bw, bh) = (w.div_ceil(8), h.div_ceil(8));
    if dc.len() < n * bw * bh {
        return bad(ENDS);
    }
    let (mine, rest) = dc.split_at(n * bw * bh);
    *dc = rest;
    let mut out = vec![vec![0u16; w * h]; n];
    let mut v = vec![[0f32; 64]; n];
    for by in 0..bh {
        for bx in 0..bw {
            for (k, v) in v.iter_mut().enumerate() {
                v.fill(0.0);
                v[0] = half::f16::from_bits(mine[k * bw * bh + by * bw + bx]).to_f32();
                let mut i = 1;
                while i < 64 {
                    let Some((x, rest)) = ac.split_first() else { return bad(ENDS) };
                    *ac = rest;
                    if *x == 0xff00 {
                        break;
                    } else if x >> 8 == 0xff {
                        i += (x & 0xff) as usize;
                    } else {
                        v[ZIGZAG[i]] = half::f16::from_bits(*x).to_f32();
                        i += 1;
                    }
                }
                idct(v, b);
            }
            if n == 3 {
                for i in 0..64 {
                    let (y, cb, cr) = (v[0][i], v[1][i], v[2][i]);
                    (v[0][i], v[1][i], v[2][i]) = (y + 1.5747 * cr, y - 0.1873 * cb - 0.4682 * cr, y + 1.8556 * cb);
                }
            }
            for (o, v) in out.iter_mut().zip(&v) {
                for y in 0..8.min(h - by * 8) {
                    for x in 0..8.min(w - bx * 8) {
                        let x16 = half::f16::from_f32(v[y * 8 + x]).to_bits();
                        o[(by * 8 + y) * w + bx * 8 + x] = lut.map_or(x16, |l| l[x16 as usize]);
                    }
                }
            }
        }
    }
    Ok(out)
}
fn dwa(d: &[u8], a: &Area, inflate: &Inflate) -> Res<Vec<u8>> {
    static LINEAR: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    if d.is_empty() {
        return bad(ENDS);
    }
    let mut c = Cur { d, p: 0 };
    let mut n = [0usize; 11];
    for v in &mut n {
        // (nothing in a chunk is larger than what it becomes, by far)
        *v = match usize::try_from(c.u64()?) {
            Ok(x) if x <= a.bytes().saturating_mul(4).max(1 << 20) => x,
            _ => return bad("the sizes of a chunk make no sense"),
        };
    }
    let [version, unknown_n, unknown_z, ac_z, dc_z, rle_z, rle_n, rle_raw, ac_n, dc_n, ac_kind] = n;
    let rules = if version < 2 {
        old_rules()
    } else {
        let size = c.u16()? as usize;
        if size < 2 {
            return bad("the rules of a chunk make no sense");
        }
        let mut r = Cur { d: c.take(size - 2)?, p: 0 };
        let mut v = vec![];
        while r.p < r.d.len() {
            let suffix = r.text()?;
            let (x, kind) = (r.u8()?, r.u8()?);
            let scheme = match x >> 2 & 3 { 0 => Scheme::Unknown, 1 => Scheme::Dct, 2 => Scheme::Rle, _ => return bad("the rules of a chunk make no sense") };
            let kind = match kind { 0 => Kind::Uint, 1 => Kind::Half, 2 => Kind::Float, _ => return bad("the rules of a chunk make no sense") };
            let colour = match x >> 4 { 0 => None, k @ 1..=3 => Some(k as usize - 1), _ => return bad("the rules of a chunk make no sense") };
            v.push(Rule { suffix, scheme, kind, colour, any_case: x & 1 != 0 });
        }
        v
    };
    let unzip = |d: &[u8], n: usize| inflate(d, n).ok_or(Error("compressed data make no sense".into()));
    let packed = [c.take(unknown_z)?, c.take(ac_z)?, c.take(dc_z)?, c.take(rle_z)?];
    let unknown = if unknown_z > 0 { unzip(packed[0], unknown_n)? } else { vec![] };
    let words = |v: &[u8]| v.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<u16>>();
    let ac = match (ac_z, ac_kind) {
        (0, _) => vec![],
        (_, 0) => huffman(packed[1], ac_n)?,
        (_, 1) => words(&unzip(packed[1], ac_n * 2)?),
        _ => return bad("the coefficients of a chunk are packed in a way that is not known"),
    };
    let dc = if dc_z > 0 { words(&undo(unzip(packed[2], dc_n * 2)?)) } else { vec![] };
    let runs = if rle_raw > 0 { rle(&unzip(packed[3], rle_n)?, rle_raw)? } else { vec![] };
    // what becomes of each channel, and which three belong together
    let mut scheme = vec![Scheme::Unknown; a.channels.len()];
    let mut sets: std::collections::BTreeMap<&str, [Option<usize>; 3]> = Default::default();
    for (k, ch) in a.channels.iter().enumerate() {
        let (prefix, suffix) = ch.name.rsplit_once('.').unwrap_or(("", ch.name.as_str()));
        for r in rules.iter().filter(|r| r.kind == ch.kind && if r.any_case { r.suffix.eq_ignore_ascii_case(suffix) } else { r.suffix == suffix }) {
            scheme[k] = r.scheme;
            if let Some(i) = r.colour {
                sets.entry(prefix).or_default()[i] = Some(k);
            }
        }
    }
    let spans = a.spans();
    let mut out = vec![0u8; a.bytes()];
    // halves, or the same as floats
    let put = |out: &mut [u8], k: usize, v: &[u16]| {
        let s = &spans[k];
        match a.channels[k].kind {
            Kind::Half => v.iter().enumerate().for_each(|(i, x)| out[s.at + i * 2..s.at + i * 2 + 2].copy_from_slice(&x.to_le_bytes())),
            _ => v.iter().enumerate().for_each(|(i, x)| out[s.at + i * 4..s.at + i * 4 + 4].copy_from_slice(&half::f16::from_bits(*x).to_f32().to_le_bytes())),
        }
    };
    let lut: &[u16] = LINEAR.get_or_init(|| (0..=u16::MAX).map(to_linear).collect());
    let b = basis();
    let (mut ac, mut dc) = (ac.as_slice(), dc.as_slice());
    let mut done = vec![false; a.channels.len()];
    for set in sets.values() {
        let [Some(r), Some(g), Some(bl)] = *set else { continue };
        let of = [r, g, bl];
        let alike = of.iter().all(|k| (a.channels[*k].xs, a.channels[*k].ys) == (a.channels[r].xs, a.channels[r].ys));
        if !alike {
            continue;
        }
        let v = blocks(3, spans[r].w, spans[r].h, &mut ac, &mut dc, Some(lut), &b)?;
        for (k, v) in of.into_iter().zip(&v) {
            put(&mut out, k, v);
            done[k] = true;
        }
    }
    let (mut at_unknown, mut at_runs) = (0usize, 0usize);
    for k in 0..a.channels.len() {
        let s = &spans[k];
        let n = s.w * s.h * s.bytes;
        match scheme[k] {
            _ if done[k] => {}
            Scheme::Dct => {
                let v = blocks(1, s.w, s.h, &mut ac, &mut dc, (!a.channels[k].linear).then_some(lut), &b)?;
                put(&mut out, k, &v[0]);
            }
            Scheme::Rle | Scheme::Unknown => {}
        }
        // (counted for every channel of its kind)
        match scheme[k] {
            Scheme::Rle => {
                let Some(v) = runs.get(at_runs..at_runs + n) else { return bad(ENDS) };
                at_runs += n;
                // the bytes of the words lie apart
                for i in 0..s.w * s.h {
                    for j in 0..s.bytes {
                        out[s.at + i * s.bytes + j] = v[j * s.w * s.h + i];
                    }
                }
            }
            Scheme::Unknown => {
                let Some(v) = unknown.get(at_unknown..at_unknown + n) else { return bad(ENDS) };
                at_unknown += n;
                out[s.at..s.at + n].copy_from_slice(v);
            }
            Scheme::Dct => {}
        }
    }
    Ok(a.by_lines(&out))
}
#[path = "exr_deep.rs"]
mod deep;
pub use deep::{Deep, DeepOut, write_deep, write_deep_as};
