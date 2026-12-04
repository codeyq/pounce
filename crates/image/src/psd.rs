//! Photoshop documents (PSD, PSB): their layers, one by one, and the flattened picture of those in RGB and grey. (The system reads that one as well, but
//! multiplies what is transparent by its alpha without saying so, and leaves it on the white that it was saved on.)
//!
//! Layers of TIFF files as Photoshop writes them (tag 37724, ImageSourceData: "Adobe Photoshop TIFF Technical Notes", March 22, 2002): the same blocks in the
//! byte order of the file.
use std::fmt;
pub mod kept;
pub use kept::{Kept, Said};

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
/// Inflates a zlib stream to exactly so many bytes.
pub type Inflate<'a> = dyn Fn(&[u8], usize) -> Option<Vec<u8>> + 'a;

#[derive(Clone, Debug, PartialEq)]
struct Channel {
    /// 0.. colours, -1 transparency, -2 mask.
    id: i16,
    at: usize,
    len: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: String,
    /// Names of the groups it is in, from the outside.
    pub groups: Vec<String>,
    /// Place on the canvas; may reach beyond it.
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// 0 to 255.
    pub opacity: u8,
    /// Shown, and in groups that are shown.
    pub visible: bool,
    /// Four letters: "norm", "mul ", "scrn", ...
    pub blend: String,
    /// Drawn only where the layer below is.
    pub clipped: bool,
    /// Text, shapes, adjustments and other things that are not only pixels.
    pub adjustment: bool,
    /// Opacity of the groups it is in, all of them, 0 to 1; and the blend modes of those that are mixed by themselves first.
    pub group_opacity: f32,
    pub group_blends: Vec<String>,
    channels: Vec<Channel>,
    mask: Option<Mask>,
    /// What else its record says (`kept`).
    pub more: kept::More,
    /// Of the groups it is in, from the outside: their places in `Psd::groups`.
    pub within: Vec<usize>,
}
#[derive(Copy, Clone, Debug, PartialEq)]
struct Mask {
    top: i32,
    left: i32,
    bottom: i32,
    right: i32,
    /// What it is outside of its rectangle.
    outside: u8,
    off: bool,
}
/// Straight RGBA of a layer's own rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub px: Vec<[f32; 4]>,
}
pub struct Psd<'a> {
    d: &'a [u8],
    big: bool,
    /// Little-endian (TIFF).
    le: bool,
    pub width: u32,
    pub height: u32,
    pub depth: u16,
    pub mode: u16,
    channels: u16,
    /// The flattened picture is transparent: its colours lie on white, as Photoshop writes them.
    matted: bool,
    /// Where the flattened picture begins.
    flat_at: usize,
    /// From the lowest to the uppermost.
    pub layers: Vec<Layer>,
    /// The records of the groups, by which `Layer::within` names them.
    pub groups: Vec<Layer>,
    /// The flattened picture is the document (resource 1057, "hasRealMergedData"): one that was saved without it holds a placeholder.
    pub merged: bool,
    /// Of a document in grey of 8 or 16 bits: its grey by the tone curve of its profile (resource 1039), as codes of sRGB, at 4096 places from 0 to 1.
    grey: Option<Vec<f32>>,
}
/// More is no document that anybody made.
const MOST_LAYERS: usize = 8192;
/// Pixels of one layer.
const MOST: u64 = 1 << 28;
#[derive(Clone)]
struct Cur<'a> {
    d: &'a [u8],
    p: usize,
    le: bool,
}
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
    fn u8(&mut self) -> Res<u8> {
        Ok(self.arr::<1>()?[0])
    }
    fn u16(&mut self) -> Res<u16> {
        let b = self.arr()?;
        Ok(if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32(&mut self) -> Res<u32> {
        let b = self.arr()?;
        Ok(if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }
    fn i32(&mut self) -> Res<i32> {
        Ok(self.u32()? as i32)
    }
    /// Four letters, which are a number of the byte order of the file.
    fn word(&mut self) -> Res<[u8; 4]> {
        Ok(self.u32()?.to_be_bytes())
    }
    /// A length: 64 bits in large documents, where it is one of those that grew.
    fn len(&mut self, big: bool) -> Res<usize> {
        let n = if big { u64::from_be_bytes(self.arr()?) } else { self.u32()? as u64 };
        usize::try_from(n).map_err(|_| Error("a length makes no sense".into()))
    }
    fn part(&mut self, n: usize) -> Res<Cur<'a>> {
        let le = self.le;
        Ok(Cur { d: self.take(n)?, p: 0, le })
    }
}
fn latin(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.trim_end_matches('\0').into(),
        Err(_) => b.iter().map(|c| *c as char).collect::<String>().trim_end_matches('\0').into(),
    }
}
/// Blocks behind a layer whose lengths have 64 bits in large documents.
const WIDE: [&[u8; 4]; 13] = [b"LMsk", b"Lr16", b"Lr32", b"Layr", b"Mt16", b"Mt32", b"Mtrn", b"Alph", b"FMsk", b"lnk2", b"FEid", b"FXid", b"PxSD"];
/// Blocks that say that a layer is more than its pixels.
const ADJUST: [&[u8; 4]; 18] = [
    b"levl", b"curv", b"brit", b"blnc", b"hue ", b"hue2", b"selc", b"thrs", b"nvrt", b"post", b"grdm", b"mixr", b"expA", b"vibA", b"phfl", b"clrL", b"blwh", b"CgEd",
];
pub fn is_psd(d: &[u8]) -> bool {
    d.starts_with(b"8BPS")
}
/// How many bytes of the beginning of a document `grey_by_profile` reads, as far as `d`, which is read so far, says: the header, the length of the colour mode
/// data, then that of the image resources. None: it is no document.
pub fn head_len(d: &[u8]) -> Option<usize> {
    let be = |at: usize| d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if !b"8BPS".starts_with(&d[..d.len().min(4)]) {
        return None;
    }
    let Some(mode) = be(26) else { return Some(30) };
    let res = 30usize.checked_add(mode)?;
    let Some(n) = be(res) else { return res.checked_add(4) };
    res.checked_add(4)?.checked_add(n)
}
/// Of the beginning of a document, as far as its image resources: it is in grey (of 8 or 16 bits) with a profile whose tone curve is read, so that its pictures
/// are drawn by that curve (`Psd::grey_as_srgb`).
pub fn grey_by_profile(d: &[u8]) -> bool {
    fn head(c: &mut Cur) -> Res<bool> {
        if !is_psd(c.take(4)?) {
            return Ok(false);
        }
        c.take(8)?;
        c.u16()?;
        let (_, _, depth, mode) = (c.u32()?, c.u32()?, c.u16()?, c.u16()?);
        let n = c.u32()? as usize;
        c.take(n)?;
        let n = c.u32()? as usize;
        let res = c.take(n)?;
        Ok(mode == 1 && depth <= 16 && kept::resource(res, 1039).and_then(kept::grey_curve).is_some())
    }
    head(&mut Cur { d, p: 0, le: false }).unwrap_or(false)
}
/// TIFF 6.0, section 2: the tags of the first picture, (type, count, where the values lie).
fn tags(d: &[u8]) -> Option<(bool, std::collections::BTreeMap<u16, (u16, usize, usize)>)> {
    let le = match d.get(..4)? {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return None,
    };
    let mut c = Cur { d, p: 4, le };
    c.p = c.u32().ok()? as usize;
    let n = c.u16().ok()? as usize;
    let mut o = std::collections::BTreeMap::new();
    for _ in 0..n.min(512) {
        let (tag, ty, count) = (c.u16().ok()?, c.u16().ok()?, c.u32().ok()? as usize);
        let size = [0usize, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8].get(ty as usize).copied().unwrap_or(1).checked_mul(count)?;
        let here = c.p;
        let there = c.u32().ok()? as usize;
        o.insert(tag, (ty, count, if size <= 4 { here } else { there }));
    }
    Some((le, o))
}
/// ImageSourceData.
const SOURCE: u16 = 37724;
const HEAD: &[u8] = b"Adobe Photoshop Document Data Block\0";
/// A TIFF file with layers of Photoshop; the head of the file says it, where its tags lie in it.
pub fn is_layered_tiff(d: &[u8]) -> bool {
    tags(d).is_some_and(|(_, t)| t.contains_key(&SOURCE))
}
impl<'a> Psd<'a> {
    /// Layers of a TIFF file.
    pub fn open_tiff(d: &'a [u8]) -> Res<Psd<'a>> {
        let Some((le, t)) = tags(d) else { return bad("it is no TIFF file") };
        let one = |tag: u16, usual: u32| -> Res<u32> {
            let Some((ty, _, at)) = t.get(&tag) else { return Ok(usual) };
            let mut c = Cur { d, p: *at, le };
            if *ty == 3 { Ok(c.u16()? as u32) } else { c.u32() }
        };
        let (width, height, depth, channels) = (one(256, 0)?, one(257, 0)?, one(258, 8)? as u16, one(277, 1)? as u16);
        if width == 0 || height == 0 || width > 300_000 || height > 300_000 || !matches!(depth, 8 | 16 | 32) {
            return bad("its size makes no sense");
        }
        // photometric interpretation: grey, RGB, CMYK, Lab
        let mode = match one(262, 2)? {
            0 | 1 => 1,
            2 => 3,
            5 => 4,
            8 => 9,
            _ => 0,
        };
        let Some((_, n, at)) = t.get(&SOURCE).copied() else { return bad("it has no layers") };
        let Some(end) = at.checked_add(n).filter(|e| *e <= d.len()) else { return bad("the file ends too early") };
        if !d[at..end].starts_with(HEAD) {
            return bad("its layers are not those of Photoshop");
        }
        let mut psd = Psd { d, big: false, le, width, height, depth, mode, channels, matted: false, flat_at: 0, layers: vec![], groups: vec![], merged: true, grey: None };
        psd.blocks(Cur { d: &d[..end], p: at + HEAD.len(), le }, end)?;
        psd.nest();
        Ok(psd)
    }
    pub fn open(d: &'a [u8]) -> Res<Psd<'a>> {
        let mut c = Cur { d, p: 0, le: false };
        if c.take(4)? != b"8BPS" {
            return bad("it is no Photoshop document");
        }
        let big = match c.u16()? {
            1 => false,
            2 => true,
            v => return bad(format!("version {v} is not known")),
        };
        c.take(6)?;
        let channels = c.u16()?;
        let (height, width, depth, mode) = (c.u32()?, c.u32()?, c.u16()?, c.u16()?);
        if width == 0 || height == 0 || width > 300_000 || height > 300_000 {
            return bad(format!("a canvas of {width} x {height} makes no sense"));
        }
        if !matches!(depth, 1 | 8 | 16 | 32) {
            return bad(format!("{depth} bits a channel make no sense"));
        }
        let n = c.u32()? as usize;
        c.take(n)?;
        let n = c.u32()? as usize;
        let res = c.take(n)?;
        let merged = kept::merged(res);
        let grey = kept::resource(res, 1039).filter(|_| mode == 1 && depth <= 16).and_then(kept::grey_curve);
        let mut psd = Psd { d, big, le: false, width, height, depth, mode, channels, matted: false, flat_at: 0, layers: vec![], groups: vec![], merged, grey };
        let n = c.len(big)?;
        if n > 0 {
            let start = c.p;
            c.take(n)?;
            psd.sections(start, n)?;
        }
        psd.flat_at = c.p;
        psd.nest();
        Ok(psd)
    }
    /// Layers lie in the first part of the section; those of 16 and 32 bits in a block behind it.
    fn sections(&mut self, start: usize, n: usize) -> Res<()> {
        let mut c = Cur { d: &self.d[..start + n], p: start, le: self.le };
        let len = c.len(self.big)?;
        if len > 0 {
            let at = c.p;
            c.take(len)?;
            self.read_layers(at, len)?;
        }
        if c.p + 4 <= start + n {
            let len = c.u32()? as usize;
            if c.take(len).is_err() {
                return Ok(());
            }
        }
        self.blocks(c, start + n)
    }
    /// Blocks with layers among others, up to the first that has some.
    fn blocks(&mut self, mut c: Cur, end: usize) -> Res<()> {
        while self.layers.is_empty() && c.p + 12 <= end {
            let sig = c.word()?;
            if !matches!(&sig, b"8BIM" | b"8B64") {
                break;
            }
            let key = c.word()?;
            let len = c.len(self.big && WIDE.contains(&&key))?;
            let at = c.p;
            if c.take(len).is_err() {
                break;
            }
            if matches!(&key, b"Lr16" | b"Lr32" | b"Layr") {
                self.read_layers(at, len)?;
            }
            self.matted |= matches!(&key, b"Mtrn" | b"Mt16" | b"Mt32");
            // padded to four
            let _ = c.take((4 - len % 4) % 4);
        }
        Ok(())
    }
    fn read_layers(&mut self, at: usize, len: usize) -> Res<()> {
        let mut c = Cur { d: &self.d[..at + len], p: at, le: self.le };
        let n = c.u16()? as i16;
        // a negative number: the first alpha of the flattened picture is its transparency
        self.matted |= n < 0;
        let n = n.unsigned_abs() as usize;
        if n > MOST_LAYERS {
            return bad(format!("{n} layers make no sense"));
        }
        let mut list = vec![];
        for _ in 0..n {
            list.push(self.record(&mut c)?);
        }
        for (l, _) in &mut list {
            for ch in &mut l.channels {
                ch.at = c.p;
                c.take(ch.len)?;
            }
        }
        self.layers = list.into_iter().map(|(mut l, kind)| {
            // kept until `nest` has read the groups
            l.groups = match kind {
                1 | 2 => vec!["<open".into()],
                3 => vec![">close".into()],
                _ => vec![],
            };
            l
        }).collect();
        Ok(())
    }
    /// (layer, 1 or 2: a group, 3: the end of one).
    fn record(&self, c: &mut Cur) -> Res<(Layer, u32)> {
        let (top, left, bottom, right) = (c.i32()?, c.i32()?, c.i32()?, c.i32()?);
        let (w, h) = (right as i64 - left as i64, bottom as i64 - top as i64);
        if !(0..=300_000).contains(&w) || !(0..=300_000).contains(&h) {
            return bad("the place of a layer makes no sense");
        }
        let n = c.u16()? as usize;
        if n > 64 {
            return bad(format!("a layer of {n} channels makes no sense"));
        }
        let mut channels = vec![];
        for _ in 0..n {
            let id = c.u16()? as i16;
            channels.push(Channel { id, at: 0, len: c.len(self.big)? });
        }
        if &c.word()? != b"8BIM" {
            return bad("a layer is damaged");
        }
        let mut blend = latin(&c.word()?);
        let (opacity, clipping, flags) = (c.u8()?, c.u8()?, c.u8()?);
        c.u8()?;
        let len = c.u32()? as usize;
        let mut x = c.part(len)?;
        let n = x.u32()? as usize;
        let mut m = x.part(n)?;
        let mut more = kept::More::default();
        let mut mask = if n >= 18 {
            let (top, left, bottom, right) = (m.i32()?, m.i32()?, m.i32()?, m.i32()?);
            let (outside, f) = (m.u8()?, m.u8()?);
            let sound = bottom >= top && right >= left;
            // parameters of the masks (Adobe, "Layer mask / adjustment layer data")
            if f & 16 != 0 {
                if let Ok(k) = m.u8() {
                    if k & 1 != 0 {
                        more.density = m.u8().unwrap_or(255)
                    }
                    if k & 2 != 0 {
                        more.feather = f64::from_be_bytes(m.arr().unwrap_or([0; 8])).clamp(0.0, 1000.0) as f32
                    }
                    if k & 4 != 0 {
                        more.vector_density = m.u8().unwrap_or(255)
                    }
                    if k & 8 != 0 {
                        more.vector_feather = f64::from_be_bytes(m.arr().unwrap_or([0; 8])).clamp(0.0, 1000.0) as f32
                    }
                }
            }
            // where there are both a vector and a user mask, this is the real one
            if n >= 36 && m.d.len() - m.p >= 18 {
                let (rf, rb) = (m.u8()?, m.u8()?);
                let (t, l, b, r) = (m.i32()?, m.i32()?, m.i32()?, m.i32()?);
                more.real = (b >= t && r >= l).then_some((t, l, b, r, rb, rf & 2 != 0));
            }
            sound.then_some(Mask { top, left, bottom, right, outside, off: f & 2 != 0 })
        } else {
            None
        };
        let n = x.u32()? as usize;
        x.take(n)?;
        let n = x.u8()? as usize;
        let mut name = latin(x.take(n)?);
        // the name and its length are padded to four
        let _ = x.take((4 - (n + 1) % 4) % 4);
        let (mut kind, mut adjustment) = (0, false);
        while x.p + 12 <= x.d.len() {
            let sig = x.word()?;
            if !matches!(&sig, b"8BIM" | b"8B64") {
                break;
            }
            let key = x.word()?;
            let len = x.len(self.big && WIDE.contains(&&key))?;
            let Ok(mut b) = x.part(len) else { break };
            match &key {
                b"luni" => {
                    let n = (b.u32().unwrap_or(0) as usize).min(b.d.len() / 2);
                    let t: Vec<u16> = (0..n).map_while(|_| b.u16().ok()).collect();
                    let t = String::from_utf16_lossy(&t);
                    if !t.trim_matches('\0').is_empty() {
                        name = t.trim_matches('\0').into();
                    }
                }
                b"lsct" | b"lsdk" => {
                    kind = b.u32().unwrap_or(0);
                    // the blend mode of a group: that of its record cannot say that it lets its layers through
                    if len >= 12 && b.word().is_ok_and(|s| &s == b"8BIM") {
                        if let Ok(k) = b.word() {
                            blend = latin(&k)
                        }
                    }
                }
                k if ADJUST.contains(&k) => {
                    adjustment = true;
                    more.adjust = Some((*k, b.d.to_vec()))
                }
                k => more.read(k, b.d, self.le),
            }
            let _ = x.take(len % 2);
        }
        let real = channels_has(&channels, -3);
        Ok((
            Layer {
                name,
                groups: vec![],
                left,
                top,
                width: w as u32,
                height: h as u32,
                opacity,
                visible: flags & 2 == 0,
                blend,
                clipped: clipping != 0,
                adjustment,
                group_opacity: 1.0,
                group_blends: vec![],
                channels,
                mask: match more.real {
                    // the user mask of a layer with a vector mask as well: the real one
                    Some((top, left, bottom, right, outside, off)) if real => Some(Mask { top, left, bottom, right, outside, off }),
                    _ => mask.take(),
                },
                more,
                within: vec![],
            },
            kind,
        ))
    }
    /// Groups: their layers know their names, and are as hidden as they are. The marks themselves are no layers.
    fn nest(&mut self) {
        // from the top down a group begins with its own record and ends with a mark
        let mut open: Vec<(String, bool, u8, String, usize)> = vec![];
        let mut out: Vec<Layer> = vec![];
        for mut l in std::mem::take(&mut self.layers).into_iter().rev() {
            match l.groups.first().map(String::as_str) {
                Some("<open") => {
                    open.push((l.name.clone(), l.visible, l.opacity, l.blend.clone(), self.groups.len()));
                    l.groups.clear();
                    l.within = open[..open.len() - 1].iter().map(|g| g.4).collect();
                    self.groups.push(l)
                }
                Some(">close") => {
                    open.pop();
                }
                _ => {
                    l.groups = open.iter().map(|g| g.0.clone()).collect();
                    l.within = open.iter().map(|g| g.4).collect();
                    l.visible &= open.iter().all(|g| g.1);
                    l.group_opacity = open.iter().map(|g| g.2 as f32 / 255.0).product();
                    l.group_blends = open.iter().filter(|g| g.3 != "pass").map(|g| g.3.clone()).collect();
                    out.push(l);
                }
            }
        }
        out.reverse();
        self.layers = out;
    }
    /// One channel of a rectangle as 0 to 1 (32 bits: linear light).
    fn channel(&self, c: &Channel, w: usize, h: usize, inflate: &Inflate) -> Res<Vec<f32>> {
        if w == 0 || h == 0 {
            return Ok(vec![]);
        }
        let bytes = match self.depth {
            8 => 1,
            16 => 2,
            32 => 4,
            _ => return bad("bitmaps have no layers"),
        };
        let n = w * h * bytes;
        let mut r = Cur { d: self.d.get(c.at..c.at + c.len).ok_or(Error("the file ends too early".into()))?, p: 0, le: self.le };
        let kind = r.u16()?;
        let raw: Vec<u8> = match kind {
            0 => r.take(n)?.to_vec(),
            1 => {
                let lens: Vec<usize> = (0..h).map(|_| Ok(if self.big { r.u32()? as usize } else { r.u16()? as usize })).collect::<Res<_>>()?;
                // a row of 128 equal bytes takes two
                if r.d.len().saturating_mul(64) < n {
                    return bad("a layer is damaged");
                }
                let mut out = Vec::with_capacity(n);
                for len in lens {
                    unpack(r.take(len)?, w * bytes, &mut out)?;
                }
                out
            }
            2 | 3 => {
                if r.d.len().saturating_mul(1040) < n {
                    return bad("a layer is damaged");
                }
                let packed = r.take(r.d.len() - r.p)?;
                let mut v = inflate(packed, n).filter(|v| v.len() == n).ok_or(Error("a layer is damaged".into()))?;
                if kind == 3 {
                    if self.le && bytes == 2 {
                        v.as_chunks_mut::<2>().0.iter_mut().for_each(|b| b.swap(0, 1));
                    }
                    unpredict(&mut v, w, bytes);
                    if self.le && bytes == 2 {
                        v.as_chunks_mut::<2>().0.iter_mut().for_each(|b| b.swap(0, 1));
                    }
                }
                v
            }
            k => return bad(format!("compression {k} is not known")),
        };
        Ok(match bytes {
            1 => raw.iter().map(|v| *v as f32 / 255.0).collect(),
            2 => raw.as_chunks::<2>().0.iter().map(|b| if self.le { u16::from_le_bytes(*b) } else { u16::from_be_bytes(*b) } as f32 / 65535.0).collect(),
            // (the planes of bytes of the prediction are those of big-endian numbers in both)
            _ => raw.as_chunks::<4>().0.iter().map(|b| if self.le && kind != 3 { f32::from_le_bytes(*b) } else { f32::from_be_bytes(*b) }).map(|v| if v.is_finite() { v } else { 0.0 }).collect(),
        })
    }
    /// A layer without its opacity and blend mode: those belong to how it is composited. Its mask is part of its transparency.
    pub fn pixels(&self, l: &Layer, inflate: &Inflate) -> Res<Pixels> {
        let color = match self.mode {
            1 | 8 => 1,
            3 => 3,
            4 => return bad("layers in CMYK are not supported; convert the document to RGB"),
            9 => return bad("layers in Lab are not supported; convert the document to RGB"),
            _ => return bad("layers of this colour mode are not supported; convert the document to RGB"),
        };
        let (w, h) = (l.width as usize, l.height as usize);
        if l.width as u64 * l.height as u64 > MOST {
            return bad(format!("a layer of {w} x {h} is too large"));
        }
        let find = |id: i16| l.channels.iter().find(|c| c.id == id);
        let mut planes = vec![];
        for i in 0..color {
            planes.push(match find(i) {
                Some(c) => self.channel(c, w, h, inflate)?,
                None => return bad("a layer lacks a colour"),
            });
        }
        let alpha = find(-1).map(|c| self.channel(c, w, h, inflate)).transpose()?;
        let mask = self.user_mask(l, [l.left as i64, l.top as i64, w as i64, h as i64], inflate)?;
        if let (Some(g), 1) = (&self.grey, color) {
            planes[0].iter_mut().for_each(|v| *v = kept::through(g, *v));
        }
        let mut px = Vec::with_capacity(w * h);
        for i in 0..w * h {
            let c = |k: usize| planes[if color == 1 { 0 } else { k }][i];
            let a = alpha.as_ref().map_or(1.0, |a| a[i]) * mask.as_ref().map_or(1.0, |m| m[i]);
            px.push([c(0), c(1), c(2), a]);
        }
        Ok(Pixels { width: l.width, height: l.height, px })
    }
}
impl Psd<'_> {
    /// Its grey is turned into codes of sRGB by the tone curve of its profile (`kept::grey_curve`): pictures of it are in sRGB, whatever the profile is called.
    pub fn grey_as_srgb(&self) -> bool {
        self.grey.is_some()
    }
    /// The user mask of a layer over a rectangle of the canvas (x, y, w, h), with its density and its feather; None: it has none, or it is off.
    pub(crate) fn user_mask(&self, l: &Layer, [x0, y0, w, h]: [i64; 4], inflate: &Inflate) -> Res<Option<Vec<f32>>> {
        let find = |id: i16| l.channels.iter().find(|c| c.id == id);
        let (Some(m), Some(c)) = (l.mask.filter(|m| !m.off), find(-3).or(find(-2))) else { return Ok(None) };
        let (mw, mh) = ((m.right as i64 - m.left as i64) as usize, (m.bottom as i64 - m.top as i64) as usize);
        if mw as u64 * mh as u64 > MOST || (w * h) as u64 > MOST {
            return bad(format!("its mask of {mw} x {mh} pixels is too large"));
        }
        let v = self.channel(c, mw, mh, inflate)?;
        let sigma = kept::feather_sigma(l.more.feather);
        let pad = (3.0 * sigma).ceil() as i64;
        let (pw, ph) = ((w + 2 * pad) as usize, (h + 2 * pad) as usize);
        let k = l.more.density as f32 / 255.0;
        let mut plane: Vec<f32> = (0..pw * ph)
            .map(|i| {
                let (mx, my) = (x0 - pad + (i % pw) as i64 - m.left as i64, y0 - pad + (i / pw) as i64 - m.top as i64);
                let inside = mx >= 0 && my >= 0 && (mx as usize) < mw && (my as usize) < mh;
                let x = if inside { v[my as usize * mw + mx as usize] } else { m.outside as f32 / 255.0 };
                1.0 - k * (1.0 - x)
            })
            .collect();
        if pad > 0 {
            kept::blur(&mut plane, pw, ph, sigma);
        }
        Ok(Some((0..(w * h) as usize).map(|i| plane[(i / w as usize + pad as usize) * pw + i % w as usize + pad as usize]).collect()))
    }
    /// The flattened picture: straight RGBA, without the white that it lies on. None: it is kept in a way that is not read here (CMYK, Lab, an index).
    pub fn flat(&self) -> Res<Option<Pixels>> {
        let color = match self.mode {
            1 | 8 => 1,
            3 => 3,
            _ => return Ok(None),
        };
        let bytes = match self.depth {
            8 => 1,
            16 => 2,
            32 => 4,
            _ => return Ok(None),
        };
        let (w, h) = (self.width as usize, self.height as usize);
        if (self.channels as usize) < color {
            return bad("the flattened picture lacks a colour");
        }
        if w as u64 * h as u64 > MOST {
            return bad(format!("a picture of {w} x {h} is too large"));
        }
        if self.flat_at == 0 {
            // of a TIFF: the system reads it
            return Ok(None);
        }
        let mut c = Cur { d: self.d, p: self.flat_at, le: self.le };
        let planes = (self.channels as usize).min(color + 1);
        let row = w * bytes;
        let mut v: Vec<Vec<u8>> = vec![];
        match c.u16()? {
            0 => {
                for _ in 0..planes {
                    v.push(c.take(row * h)?.to_vec());
                }
            }
            1 => {
                let rows: Vec<usize> = (0..h * self.channels as usize).map(|_| if self.big { c.u32().map(|n| n as usize) } else { c.u16().map(|n| n as usize) }).collect::<Res<_>>()?;
                for p in rows.chunks_exact(h).take(planes) {
                    let mut out = vec![];
                    for n in p {
                        unpack(c.take(*n)?, row, &mut out)?;
                    }
                    v.push(out);
                }
            }
            _ => return Ok(None),
        }
        let at = |p: &[u8], i: usize| match bytes {
            1 => p[i] as f32 / 255.0,
            2 => u16::from_be_bytes([p[i * 2], p[i * 2 + 1]]) as f32 / 65535.0,
            _ => f32::from_be_bytes([p[i * 4], p[i * 4 + 1], p[i * 4 + 2], p[i * 4 + 3]]),
        };
        let px = (0..w * h).map(|i| {
            let a = v.get(color).map_or(1.0, |p| at(p, i).clamp(0.0, 1.0));
            let c = |k: usize| {
                let x = at(&v[k.min(color - 1)], i);
                match a {
                    _ if !self.matted || a >= 1.0 => x,
                    a if a > 0.0 => ((x - (1.0 - a)) / a).max(0.0),
                    _ => 0.0,
                }
            };
            let one = match (&self.grey, color) {
                (Some(g), 1) => [kept::through(g, c(0)); 3].into_iter().chain([a]).collect::<Vec<f32>>().try_into().unwrap_or([0.0; 4]),
                _ => [c(0), c(1), c(2), a],
            };
            if bytes == 4 { one } else { one.map(|x| x.min(1.0)) }
        });
        Ok(Some(Pixels { width: self.width, height: self.height, px: px.collect() }))
    }
}
fn channels_has(c: &[Channel], id: i16) -> bool {
    c.iter().any(|c| c.id == id)
}
/// PackBits of one row.
fn unpack(d: &[u8], n: usize, out: &mut Vec<u8>) -> Res<()> {
    let end = out.len() + n;
    let mut i = 0;
    while out.len() < end {
        let Some(c) = d.get(i).map(|c| *c as i8) else { return bad("a row of a layer is damaged") };
        i += 1;
        match c {
            -128 => {}
            c if c >= 0 => {
                let k = c as usize + 1;
                match d.get(i..i + k) {
                    Some(s) if out.len() + k <= end => out.extend_from_slice(s),
                    _ => return bad("a row of a layer is damaged"),
                }
                i += k;
            }
            c => {
                let k = 1 - c as isize;
                match d.get(i) {
                    Some(v) if out.len() + k as usize <= end => out.extend(std::iter::repeat_n(*v, k as usize)),
                    _ => return bad("a row of a layer is damaged"),
                }
                i += 1;
            }
        }
    }
    Ok(())
}
/// Undoes the prediction of ZIP: differences along the row; 32 bits have their bytes in planes.
fn unpredict(v: &mut [u8], w: usize, bytes: usize) {
    for row in v.chunks_exact_mut(w * bytes) {
        match bytes {
            1 => (1..w).for_each(|i| row[i] = row[i].wrapping_add(row[i - 1])),
            2 => {
                for i in 1..w {
                    let g = |r: &[u8], i: usize| u16::from_be_bytes([r[i * 2], r[i * 2 + 1]]);
                    let s = g(row, i).wrapping_add(g(row, i - 1));
                    row[i * 2..i * 2 + 2].copy_from_slice(&s.to_be_bytes());
                }
            }
            _ => {
                (1..w * 4).for_each(|i| row[i] = row[i].wrapping_add(row[i - 1]));
                let planes = row.to_vec();
                for i in 0..w {
                    (0..4).for_each(|b| row[i * 4 + b] = planes[b * w + i]);
                }
            }
        }
    }
}
/// Writes documents for tests: layers from the lowest up, RGBA of 8 or 16 bits.
#[doc(hidden)]
pub mod make {
    /// The beginning of a document, as far as its image resources: of this colour mode (1 grey, 3 RGB) and depth, with so many bytes of colour mode data and
    /// an ICC profile as resource 1039 (Photoshop File Formats Specification, "File Header Section", "Image Resource Blocks").
    pub fn head(mode: u16, depth: u16, mode_data: usize, icc: Option<&[u8]>) -> Vec<u8> {
        let mut d = b"8BPS".to_vec();
        d.extend(1u16.to_be_bytes());
        d.extend([0; 6]);
        d.extend(1u16.to_be_bytes());
        d.extend(4u32.to_be_bytes());
        d.extend(4u32.to_be_bytes());
        d.extend(depth.to_be_bytes());
        d.extend(mode.to_be_bytes());
        d.extend((mode_data as u32).to_be_bytes());
        d.extend(vec![0; mode_data]);
        let mut res = vec![];
        if let Some(icc) = icc {
            res.extend(b"8BIM");
            res.extend(1039u16.to_be_bytes());
            res.extend([0, 0]);
            res.extend((icc.len() as u32).to_be_bytes());
            res.extend(icc);
            if icc.len() % 2 == 1 {
                res.push(0)
            }
        }
        d.extend((res.len() as u32).to_be_bytes());
        d.extend(res);
        d
    }
    /// A whole document in grey of `w` x `h` without layers: its flattened picture of these codes (of 16 bits), raw, and the profile as `head` puts it.
    pub fn grey(w: u32, h: u32, depth: u16, icc: Option<&[u8]>, codes: &[u16]) -> Vec<u8> {
        let mut d = head(1, depth, 0, icc);
        d[14..18].copy_from_slice(&h.to_be_bytes());
        d[18..22].copy_from_slice(&w.to_be_bytes());
        d.extend(0u32.to_be_bytes());
        d.extend(0u16.to_be_bytes());
        for c in codes {
            if depth == 8 { d.push((c >> 8) as u8) } else { d.extend(c.to_be_bytes()) }
        }
        d
    }
    pub struct L<'a> {
        pub name: &'a str,
        pub rect: [i32; 4],
        pub opacity: u8,
        pub visible: bool,
        pub blend: &'a [u8; 4],
        /// 1 group, 3 end of a group.
        pub section: u32,
        pub px: Vec<[u16; 4]>,
        /// 0 raw, 1 PackBits.
        pub packed: bool,
    }
    fn row(d: &[u8]) -> Vec<u8> {
        let mut o = vec![];
        let mut i = 0;
        while i < d.len() {
            let n = d[i..].iter().take(128).take_while(|v| **v == d[i]).count();
            if n >= 3 {
                o.extend([(1 - n as i32) as i8 as u8, d[i]]);
                i += n;
            } else {
                let mut k = 1;
                while k < 128 && i + k < d.len() && !(i + k + 2 < d.len() && d[i + k] == d[i + k + 1] && d[i + k] == d[i + k + 2]) {
                    k += 1
                }
                o.push(k as u8 - 1);
                o.extend(&d[i..i + k]);
                i += k;
            }
        }
        o
    }
    fn plane(px: &[[u16; 4]], c: usize, w: usize, bits: u16, packed: bool) -> Vec<u8> {
        let raw: Vec<u8> = px.iter().flat_map(|p| if bits == 8 { vec![(p[c] >> 8) as u8] } else { p[c].to_be_bytes().to_vec() }).collect();
        if !packed || w == 0 {
            return [&0u16.to_be_bytes()[..], &raw].concat();
        }
        let rows: Vec<Vec<u8>> = raw.chunks(w * bits as usize / 8).map(row).collect();
        let mut o = 1u16.to_be_bytes().to_vec();
        rows.iter().for_each(|r| o.extend((r.len() as u16).to_be_bytes()));
        rows.iter().for_each(|r| o.extend(r));
        o
    }
    /// A TIFF file with the same layers: a flattened picture of 8 or 16 bits with alpha, and what Photoshop keeps beside it, little- or big-endian.
    pub fn tiff(w: u32, h: u32, bits: u16, layers: &[L], flat: &[[u16; 4]], le: bool) -> Vec<u8> {
        let n16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let n32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let word = |w: &[u8; 4]| n32(u32::from_be_bytes(*w));
        let mut info = n16((-(layers.len() as i16)) as u16).to_vec();
        let mut data = vec![];
        for l in layers {
            l.rect.iter().for_each(|v| info.extend(n32(*v as u32)));
            let lw = (l.rect[3] - l.rect[1]) as usize;
            info.extend(n16(4));
            for (id, c) in [(-1i16, 3), (0, 0), (1, 1), (2, 2)] {
                let raw: Vec<u8> = l.px.iter().flat_map(|p| if bits == 8 { vec![(p[c] >> 8) as u8] } else { n16(p[c]).to_vec() }).collect();
                let p = if !l.packed || lw == 0 {
                    [&n16(0)[..], &raw].concat()
                } else {
                    let rows: Vec<Vec<u8>> = raw.chunks(lw * bits as usize / 8).map(row).collect();
                    let mut o = n16(1).to_vec();
                    rows.iter().for_each(|r| o.extend(n16(r.len() as u16)));
                    rows.iter().for_each(|r| o.extend(r));
                    o
                };
                info.extend(n16(id as u16));
                info.extend(n32(p.len() as u32));
                data.extend(p);
            }
            info.extend(word(b"8BIM"));
            info.extend(word(l.blend));
            info.extend([l.opacity, 0, if l.visible { 0 } else { 2 }, 0]);
            let mut extra = vec![0u8; 8];
            extra.extend([1, b'x', 0, 0]);
            let uni: Vec<u8> = l.name.encode_utf16().flat_map(n16).collect();
            extra.extend(word(b"8BIM"));
            extra.extend(word(b"luni"));
            extra.extend(n32(uni.len() as u32 + 4));
            extra.extend(n32(uni.len() as u32 / 2));
            extra.extend(&uni);
            if l.section > 0 {
                extra.extend(word(b"8BIM"));
                extra.extend(word(b"lsct"));
                extra.extend(n32(4));
                extra.extend(n32(l.section));
            }
            info.extend(n32(extra.len() as u32));
            info.extend(extra);
        }
        info.extend(data);
        while info.len() % 4 != 0 {
            info.push(0)
        }
        let mut block = super::HEAD.to_vec();
        block.extend(word(b"8BIM"));
        block.extend(word(if bits == 16 { b"Lr16" } else { b"Layr" }));
        block.extend(n32(info.len() as u32));
        block.extend(info);
        let strip: Vec<u8> = flat.iter().flat_map(|p| p.iter().flat_map(|v| if bits == 8 { vec![(v >> 8) as u8] } else { n16(*v).to_vec() }).collect::<Vec<u8>>()).collect();
        // header, strip, bits per sample, block, tags
        let mut o = if le { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        let (strip_at, bps_at) = (8u32, 8 + strip.len() as u32);
        let block_at = bps_at + 8;
        let ifd = (block_at + block.len() as u32 + 1) & !1;
        o.extend(n32(ifd));
        o.extend(&strip);
        (0..4).for_each(|_| o.extend(n16(bits)));
        o.extend(&block);
        while (o.len() as u32) < ifd {
            o.push(0)
        }
        let short = |v: u16| if le { [n16(v)[0], n16(v)[1], 0, 0] } else { [n16(v)[0], n16(v)[1], 0, 0] };
        let tags: [(u16, u16, u32, [u8; 4]); 12] = [
            (256, 4, 1, n32(w)),
            (257, 4, 1, n32(h)),
            (258, 3, 4, n32(bps_at)),
            (259, 3, 1, short(1)),
            (262, 3, 1, short(2)),
            (273, 4, 1, n32(strip_at)),
            (277, 3, 1, short(4)),
            (278, 4, 1, n32(h)),
            (279, 4, 1, n32(strip.len() as u32)),
            (284, 3, 1, short(1)),
            // unassociated alpha
            (338, 3, 1, short(2)),
            (super::SOURCE, 7, block.len() as u32, n32(block_at)),
        ];
        o.extend(n16(tags.len() as u16));
        for (t, ty, n, v) in tags {
            o.extend(n16(t));
            o.extend(n16(ty));
            o.extend(n32(n));
            o.extend(v);
        }
        o.extend([0; 4]);
        o
    }
    pub fn psd(w: u32, h: u32, bits: u16, layers: &[L], flat: &[[u16; 4]]) -> Vec<u8> {
        psd_as(w, h, bits, layers, flat, false, 4)
    }
    /// `packed`: the flattened picture is in PackBits; `channels`: 3 or 4 of it.
    pub fn psd_as(w: u32, h: u32, bits: u16, layers: &[L], flat: &[[u16; 4]], packed: bool, channels: u16) -> Vec<u8> {
        masked(w, h, bits, layers, &[], flat, packed, channels)
    }
    /// The same with a user mask of some layers (a group's on the record that opens it): its place (top, left, bottom, right) and its pixels, 0 to 255
    /// (Photoshop File Formats Specification, "Layer mask / adjustment layer data"; channel -2).
    #[allow(clippy::too_many_arguments)]
    pub fn masked(w: u32, h: u32, bits: u16, layers: &[L], masks: &[Option<([i32; 4], Vec<u8>)>], flat: &[[u16; 4]], packed: bool, channels: u16) -> Vec<u8> {
        let mut o = b"8BPS\0\x01".to_vec();
        o.extend([0; 6]);
        o.extend(channels.to_be_bytes());
        for v in [h, w] {
            o.extend(v.to_be_bytes())
        }
        o.extend([bits.to_be_bytes(), 3u16.to_be_bytes()].concat());
        o.extend([0; 8]);
        let mut info = (-(layers.len() as i16)).to_be_bytes().to_vec();
        let mut data = vec![];
        for (i, l) in layers.iter().enumerate() {
            for v in l.rect {
                info.extend(v.to_be_bytes())
            }
            let lw = (l.rect[3] - l.rect[1]) as usize;
            let mask = masks.get(i).and_then(Option::as_ref);
            info.extend((4 + mask.is_some() as u16).to_be_bytes());
            for (id, c) in [(-1i16, 3), (0, 0), (1, 1), (2, 2)] {
                let p = plane(&l.px, c, lw, bits, l.packed);
                info.extend(id.to_be_bytes());
                info.extend((p.len() as u32).to_be_bytes());
                data.extend(p);
            }
            if let Some((r, m)) = mask {
                let px: Vec<[u16; 4]> = m.iter().map(|v| [*v as u16 * 257; 4]).collect();
                let p = plane(&px, 0, (r[3] - r[1]) as usize, bits, false);
                info.extend((-2i16).to_be_bytes());
                info.extend((p.len() as u32).to_be_bytes());
                data.extend(p);
            }
            info.extend(b"8BIM");
            info.extend(l.blend);
            info.extend([l.opacity, 0, if l.visible { 0 } else { 2 }, 0]);
            let mut extra = vec![0u8; 8];
            if let Some((r, _)) = mask {
                let mut d = 20u32.to_be_bytes().to_vec();
                r.iter().for_each(|v| d.extend(v.to_be_bytes()));
                d.extend([0, 0, 0, 0]);
                extra.splice(0..4, d);
            }
            let short = &l.name.as_bytes()[..l.name.len().min(31)];
            let short: &[u8] = if l.name.is_ascii() { short } else { b"x" };
            extra.push(short.len() as u8);
            extra.extend(short);
            while extra.len() % 4 != 0 {
                extra.push(0)
            }
            let uni: Vec<u8> = l.name.encode_utf16().flat_map(u16::to_be_bytes).collect();
            extra.extend(b"8BIMluni");
            extra.extend((uni.len() as u32 + 4).to_be_bytes());
            extra.extend((uni.len() as u32 / 2).to_be_bytes());
            extra.extend(&uni);
            if l.section > 0 {
                extra.extend(b"8BIMlsct");
                extra.extend(4u32.to_be_bytes());
                extra.extend(l.section.to_be_bytes());
            }
            info.extend((extra.len() as u32).to_be_bytes());
            info.extend(extra);
        }
        info.extend(data);
        if info.len() % 2 == 1 {
            info.push(0)
        }
        let deep = bits > 8;
        let body = if deep {
            // an empty first part, then the block of deep layers
            let mut b = vec![0u8; 8];
            b.extend(b"8BIMLr16");
            b.extend((info.len() as u32).to_be_bytes());
            b.extend(&info);
            while b.len() % 4 != 0 {
                b.push(0)
            }
            b
        } else {
            [&(info.len() as u32).to_be_bytes()[..], &info, &[0; 4]].concat()
        };
        o.extend((body.len() as u32).to_be_bytes());
        o.extend(body);
        o.extend((packed as u16).to_be_bytes());
        let planes: Vec<Vec<u8>> = (0..channels as usize).map(|c| plane(flat, c, w as usize, bits, packed)[2..].to_vec()).collect();
        // the lengths of all rows before the rows
        let table = if packed { h as usize * 2 } else { 0 };
        planes.iter().for_each(|p| o.extend(&p[..table]));
        planes.iter().for_each(|p| o.extend(&p[table..]));
        o
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use make::{L, psd};
    fn none(_: &[u8], _: usize) -> Option<Vec<u8>> {
        None
    }
    fn pic(w: usize, h: usize, seed: u32) -> Vec<[u16; 4]> {
        (0..w * h).map(|i| [(i as u32 * 811 + seed) as u16, (i / w * 977) as u16, (i % w * 1500) as u16, if i % 5 == 0 { 0x8000 } else { 0xffff }]).collect()
    }
    fn doc(bits: u16) -> Vec<u8> {
        let l = |name, rect: [i32; 4], section, packed| {
            let n = ((rect[3] - rect[1]) * (rect[2] - rect[0])) as usize;
            let px = if n == 0 { vec![] } else { pic((rect[3] - rect[1]) as usize, (rect[2] - rect[0]) as usize, 7) };
            L { name, rect, opacity: 200, visible: true, blend: b"mul ", section, px, packed }
        };
        let layers = [
            l("Background", [0, 0, 40, 60], 0, false),
            l("</Layer group>", [0; 4], 3, false),
            l("标题", [-5, 10, 15, 30], 0, true),
            L { visible: false, ..l("Group 1", [0; 4], 1, false) },
            l("top", [30, 50, 50, 70], 0, true),
        ];
        psd(60, 40, bits, &layers, &pic(60, 40, 1))
    }
    #[test]
    fn layers_groups_and_pixels() {
        for bits in [8, 16] {
            let d = doc(bits);
            let p = Psd::open(&d).unwrap();
            assert_eq!((p.width, p.height, p.depth, p.layers.len()), (60, 40, bits, 3));
            let l = &p.layers[1];
            assert_eq!((l.name.as_str(), l.groups.as_slice(), l.visible, l.blend.as_str(), l.opacity), ("标题", &["Group 1".to_string()][..], false, "mul ", 200));
            assert_eq!((l.left, l.top, l.width, l.height), (10, -5, 20, 20));
            assert!(p.layers[0].visible && p.layers[2].visible && p.layers[2].groups.is_empty());
            for (l, want) in [(0, pic(60, 40, 7)), (1, pic(20, 20, 7)), (2, pic(20, 20, 7))] {
                let got = p.pixels(&p.layers[l], &none).unwrap();
                for (g, w) in got.px.iter().zip(&want) {
                    for c in 0..4 {
                        let w = if bits == 8 { (w[c] >> 8) as f32 / 255.0 } else { w[c] as f32 / 65535.0 };
                        assert_eq!(g[c], w);
                    }
                }
            }
        }
    }
    /// TIFF files have the same layers, in their own byte order.
    #[test]
    fn layers_of_tiff() {
        for (bits, le) in [(8, true), (8, false), (16, true), (16, false)] {
            let l = |name, rect: [i32; 4], section, packed| {
                let n = ((rect[3] - rect[1]) * (rect[2] - rect[0])) as usize;
                let px = if n == 0 { vec![] } else { pic((rect[3] - rect[1]) as usize, (rect[2] - rect[0]) as usize, 7) };
                L { name, rect, opacity: 200, visible: true, blend: b"mul ", section, px, packed }
            };
            let layers = [l("Background", [0, 0, 40, 60], 0, false), l("end", [0; 4], 3, false), l("标题", [-5, 10, 15, 30], 0, true), L { opacity: 128, blend: b"norm", ..l("Group 1", [0; 4], 1, false) }, l("top", [30, 50, 50, 70], 0, true)];
            let d = make::tiff(60, 40, bits, &layers, &pic(60, 40, 1), le);
            assert!(is_layered_tiff(&d));
            let p = Psd::open_tiff(&d).unwrap();
            assert_eq!((p.width, p.height, p.depth, p.layers.len()), (60, 40, bits, 3), "{bits} {le}");
            let l = &p.layers[1];
            assert_eq!((l.name.as_str(), l.groups.as_slice(), l.blend.as_str(), l.opacity), ("标题", &["Group 1".to_string()][..], "mul ", 200));
            assert!((l.group_opacity - 128.0 / 255.0).abs() < 1e-6 && p.layers[2].group_opacity == 1.0);
            for (l, want) in [(0, pic(60, 40, 7)), (1, pic(20, 20, 7)), (2, pic(20, 20, 7))] {
                let got = p.pixels(&p.layers[l], &none).unwrap();
                for (g, w) in got.px.iter().zip(&want) {
                    (0..4).for_each(|c| assert_eq!(g[c], if bits == 8 { (w[c] >> 8) as f32 / 255.0 } else { w[c] as f32 / 65535.0 }, "{bits} {le}"));
                }
            }
            for n in (0..d.len()).step_by(7) {
                if let Ok(p) = Psd::open_tiff(&d[..n]) {
                    p.layers.iter().for_each(|l| drop(p.pixels(l, &none)))
                }
            }
        }
        assert!(Psd::open_tiff(b"II*\0\x08\0\0\0\0\0").is_err() && !is_layered_tiff(b"MM\0*"));
    }
    /// The flattened picture is what was painted, not what it looks like on white; of documents without transparency it is what is there.
    #[test]
    fn flattened_pictures_are_without_their_white() {
        for bits in [8u16, 16] {
            let want: Vec<[f32; 4]> = (0..60 * 40).map(|i| [(i % 60) as f32 / 59.0, (i / 60) as f32 / 39.0, 0.25, [1.0, 0.8, 0.4, 0.0][i / 7 % 4]]).collect();
            let code = |v: f32| if bits == 8 { (v * 255.0).round() as u16 * 257 } else { (v * 65535.0).round() as u16 };
            let on_white: Vec<[u16; 4]> = want.iter().map(|p| [0, 1, 2, 3].map(|c| code(if c == 3 { p[3] } else { p[c] * p[3] + 1.0 - p[3] }))).collect();
            let l = L { name: "a", rect: [0, 0, 1, 1], opacity: 255, visible: true, blend: b"norm", section: 0, px: vec![[0; 4]], packed: true };
            for packed in [false, true] {
                let d = make::psd_as(60, 40, bits, std::slice::from_ref(&l), &on_white, packed, 4);
                let f = Psd::open(&d).unwrap().flat().unwrap().unwrap();
                let one = if bits == 8 { 255.0 } else { 65535.0 };
                for (g, w) in f.px.iter().zip(&want) {
                    assert!((g[3] - w[3]).abs() <= 0.5 / one, "{bits}");
                    // (a transparent pixel has no colour)
                    assert!((0..3).all(|c| (g[c] - w[c]).abs() * g[3] <= 1.2 / one && (g[3] > 0.0 || g[c] == 0.0)), "{bits}: {g:?} {w:?}");
                }
                // without layers the fourth channel is a mask that somebody kept: nothing lies on white
                let d = make::psd_as(60, 40, bits, &[], &on_white, packed, 4);
                let f = Psd::open(&d).unwrap().flat().unwrap().unwrap();
                assert!(f.px.iter().zip(&on_white).all(|(g, w)| (0..4).all(|c| (g[c] - w[c] as f32 / 65535.0).abs() < 1.0 / 65535.0)), "{bits}");
                let d = make::psd_as(60, 40, bits, &[], &on_white, packed, 3);
                assert!(Psd::open(&d).unwrap().flat().unwrap().unwrap().px.iter().all(|p| p[3] == 1.0));
            }
        }
    }
    /// Cut short or mutated documents end in an error or in pictures of a sane size.
    #[test]
    fn hostile_documents() {
        for bits in [8, 16] {
            let d = doc(bits);
            for n in 0..d.len() {
                if let Ok(p) = Psd::open(&d[..n]) {
                    p.layers.iter().for_each(|l| drop(p.pixels(l, &none)));
                    drop(p.flat());
                }
            }
            let mut x = 0x2545_f491_4f6c_dd1du64;
            for _ in 0..4000 {
                let mut m = d.clone();
                for _ in 0..1 + x % 5 {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    let i = if x % 3 == 0 { (x >> 20) as usize % m.len() } else { (x >> 20) as usize % 900.min(m.len()) };
                    m[i] = (x >> 8) as u8;
                }
                if let Ok(p) = Psd::open(&m) {
                    p.layers.iter().for_each(|l| drop(p.pixels(l, &none)));
                    drop(p.flat());
                }
            }
        }
    }
    /// Of the beginning of a document alone: grey of 8 and 16 bits with a profile of grey is drawn by it; 32 bits, RGB, no profile, a profile of RGB, a beginning
    /// that is cut short are not. `head_len` says how far to read, step by step.
    #[test]
    fn grey_by_profile_from_the_beginning() {
        let mut icc = vec![0u8; 128];
        icc[16..20].copy_from_slice(b"GRAY");
        icc[20..24].copy_from_slice(b"XYZ ");
        icc.extend(1u32.to_be_bytes());
        icc.extend(b"kTRC");
        icc.extend(144u32.to_be_bytes());
        icc.extend(14u32.to_be_bytes());
        icc.extend(b"curv\0\0\0\0\0\0\0\x01\x02\x33");
        let mut rgb = icc.clone();
        rgb[16..20].copy_from_slice(b"RGB ");
        for (mode, depth, data, p, want) in [(1, 8, 0, Some(&icc), true), (1, 16, 6, Some(&icc), true), (1, 32, 0, Some(&icc), false), (3, 8, 0, Some(&icc), false), (1, 8, 0, None, false), (1, 8, 0, Some(&rgb), false)] {
            let d = make::head(mode, depth, data, p.map(|v| v.as_slice()));
            assert_eq!(grey_by_profile(&d), want, "{mode} {depth}");
            // (read as far as it says, a step at a time)
            let mut n = 0;
            while let Some(m) = head_len(&d[..n]).filter(|m| *m > n) {
                n = m.min(d.len());
            }
            assert_eq!(n, d.len(), "{mode} {depth}");
            assert!(!grey_by_profile(&d[..d.len() - 1]));
        }
        assert!(head_len(b"PNG").is_none() && !grey_by_profile(b"8BPS"));
        // a whole document of 8 and of 16 bits: its picture by the tone curve (a gamma of 2.2), as codes of sRGB (b-mend20: "8 and 16 bits")
        let codes: Vec<u16> = (0..16).map(|i| i * 4369).collect();
        let srgb = |y: f32| if y <= 0.003_130_8 { 12.92 * y } else { 1.055 * y.powf(1.0 / 2.4) - 0.055 };
        for depth in [8u16, 16] {
            let d = make::grey(4, 4, depth, Some(&icc), &codes);
            let p = Psd::open(&d).unwrap();
            assert!(p.grey_as_srgb(), "{depth}");
            let f = p.flat().unwrap().unwrap();
            for (g, c) in f.px.iter().zip(&codes) {
                let v = if depth == 8 { (c >> 8) as f32 / 255.0 } else { *c as f32 / 65535.0 };
                let want = srgb(v.powf(563.0 / 256.0));
                assert!((0..3).all(|k| (g[k] - want).abs() < 2e-3) && g[3] == 1.0, "{depth}: {v} is {g:?}, not {want}");
            }
            // (without a profile: the codes as they are)
            let f = Psd::open(&make::grey(4, 4, depth, None, &codes)).unwrap().flat().unwrap().unwrap();
            assert!(f.px.iter().zip(&codes).all(|(g, c)| (g[0] - if depth == 8 { (c >> 8) as f32 / 255.0 } else { *c as f32 / 65535.0 }).abs() < 1e-6));
        }
    }
    /// The mask of a group is applied to the layers in it (b-mend20: "now applied"): of a red layer in a group whose mask is white on the left half and black
    /// on the right, the left half is red and the right one transparent; without the mask all of it is red.
    #[test]
    fn the_mask_of_a_group_is_applied_to_its_layers() {
        let (w, h) = (8usize, 4usize);
        let red = vec![[65535, 0, 0, 65535]; w * h];
        let l = |name, rect: [i32; 4], section, px: Vec<[u16; 4]>| L { name, rect, opacity: 255, visible: true, blend: b"norm", section, px, packed: false };
        let layers = [l("</Layer group>", [0; 4], 3, vec![]), l("red", [0, 0, h as i32, w as i32], 0, red.clone()), l("Group 1", [0; 4], 1, vec![])];
        let half: Vec<u8> = (0..w * h).map(|i| if i % w < w / 2 { 255 } else { 0 }).collect();
        for (masks, want) in [(vec![None, None, Some(([0, 0, h as i32, w as i32], half))], w / 2), (vec![], w)] {
            for bits in [8, 16] {
                let d = make::masked(w as u32, h as u32, bits, &layers, &masks, &red, false, 4);
                let p = Psd::open(&d).unwrap();
                assert_eq!(p.parts().len(), 1, "the red layer alone is drawn");
                let (x, _) = p.kept_picture(1, &none).unwrap();
                let shown: Vec<usize> = (0..h).map(|y| (0..w).filter(|c| x.px[y * w + c][3] > 0.5).count()).collect();
                assert_eq!(shown, vec![want; h], "{bits} bits, {} masks", masks.len());
            }
        }
    }
    #[test]
    fn predictions() {
        let mut v = vec![1u8, 2, 3, 250, 10];
        unpredict(&mut v, 5, 1);
        assert_eq!(v, [1, 3, 6, 0, 10]);
        let mut v: Vec<u8> = [0x0100u16, 0x0001, 0xffff].iter().flat_map(|v| v.to_be_bytes()).collect();
        unpredict(&mut v, 3, 2);
        assert_eq!(v, [1, 0, 1, 1, 1, 0]);
    }
}
