//! Photoshop documents (PSD, PSB): their layers, one by one, and the flattened picture of those in RGB and grey. (The system reads that one as well, but
//! multiplies what is transparent by its alpha without saying so, and leaves it on the white that it was saved on.)
use std::fmt;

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
    channels: Vec<Channel>,
    mask: Option<Mask>,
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
    pub width: u32,
    pub height: u32,
    pub depth: u16,
    mode: u16,
    channels: u16,
    /// The flattened picture is transparent: its colours lie on white, as Photoshop writes them.
    matted: bool,
    /// Where the flattened picture begins.
    flat_at: usize,
    /// From the lowest to the uppermost.
    pub layers: Vec<Layer>,
}
/// More is no document that anybody made.
const MOST_LAYERS: usize = 8192;
/// Pixels of one layer.
const MOST: u64 = 1 << 28;
#[derive(Clone)]
struct Cur<'a> {
    d: &'a [u8],
    p: usize,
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
        Ok(u16::from_be_bytes(self.arr()?))
    }
    fn u32(&mut self) -> Res<u32> {
        Ok(u32::from_be_bytes(self.arr()?))
    }
    fn i32(&mut self) -> Res<i32> {
        Ok(i32::from_be_bytes(self.arr()?))
    }
    /// A length: 64 bits in large documents, where it is one of those that grew.
    fn len(&mut self, big: bool) -> Res<usize> {
        let n = if big { u64::from_be_bytes(self.arr()?) } else { self.u32()? as u64 };
        usize::try_from(n).map_err(|_| Error("a length makes no sense".into()))
    }
    fn part(&mut self, n: usize) -> Res<Cur<'a>> {
        Ok(Cur { d: self.take(n)?, p: 0 })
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
impl<'a> Psd<'a> {
    pub fn open(d: &'a [u8]) -> Res<Psd<'a>> {
        let mut c = Cur { d, p: 0 };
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
        c.take(n)?;
        let mut psd = Psd { d, big, width, height, depth, mode, channels, matted: false, flat_at: 0, layers: vec![] };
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
        let mut c = Cur { d: &self.d[..start + n], p: start };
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
        while self.layers.is_empty() && c.p + 12 <= start + n {
            let sig = c.arr::<4>()?;
            if !matches!(&sig, b"8BIM" | b"8B64") {
                break;
            }
            let key = c.arr::<4>()?;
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
        let mut c = Cur { d: &self.d[..at + len], p: at };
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
        if c.take(4)? != b"8BIM" {
            return bad("a layer is damaged");
        }
        let blend = latin(c.take(4)?);
        let (opacity, clipping, flags) = (c.u8()?, c.u8()?, c.u8()?);
        c.u8()?;
        let len = c.u32()? as usize;
        let mut x = c.part(len)?;
        let n = x.u32()? as usize;
        let mut m = x.part(n)?;
        let mask = if n >= 18 {
            let (top, left, bottom, right) = (m.i32()?, m.i32()?, m.i32()?, m.i32()?);
            let (outside, f) = (m.u8()?, m.u8()?);
            let sound = bottom >= top && right >= left;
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
            let sig = x.arr::<4>()?;
            if !matches!(&sig, b"8BIM" | b"8B64") {
                break;
            }
            let key = x.arr::<4>()?;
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
                b"lsct" | b"lsdk" => kind = b.u32().unwrap_or(0),
                k if ADJUST.contains(&k) => adjustment = true,
                _ => {}
            }
            let _ = x.take(len % 2);
        }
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
                channels,
                mask,
            },
            kind,
        ))
    }
    /// Groups: their layers know their names, and are as hidden as they are. The marks themselves are no layers.
    fn nest(&mut self) {
        // from the top down a group begins with its own record and ends with a mark
        let mut open: Vec<(String, bool)> = vec![];
        let mut out: Vec<Layer> = vec![];
        for mut l in std::mem::take(&mut self.layers).into_iter().rev() {
            match l.groups.first().map(String::as_str) {
                Some("<open") => open.push((l.name.clone(), l.visible)),
                Some(">close") => {
                    open.pop();
                }
                _ => {
                    l.groups = open.iter().map(|g| g.0.clone()).collect();
                    l.visible &= open.iter().all(|g| g.1);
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
        let mut r = Cur { d: self.d.get(c.at..c.at + c.len).ok_or(Error("the file ends too early".into()))?, p: 0 };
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
                    unpredict(&mut v, w, bytes);
                }
                v
            }
            k => return bad(format!("compression {k} is not known")),
        };
        Ok(match bytes {
            1 => raw.iter().map(|v| *v as f32 / 255.0).collect(),
            2 => raw.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b) as f32 / 65535.0).collect(),
            _ => raw.as_chunks::<4>().0.iter().map(|b| f32::from_be_bytes(*b)).map(|v| if v.is_finite() { v } else { 0.0 }).collect(),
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
        let mask = match (l.mask.filter(|m| !m.off), find(-2)) {
            (Some(m), Some(c)) => {
                let (mw, mh) = ((m.right as i64 - m.left as i64) as usize, (m.bottom as i64 - m.top as i64) as usize);
                if mw as u64 * mh as u64 > MOST {
                    return bad("a mask is too large");
                }
                Some((m, mw, self.channel(c, mw, mh, inflate)?))
            }
            _ => None,
        };
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let c = |k: usize| planes[if color == 1 { 0 } else { k }][i];
                let mut a = alpha.as_ref().map_or(1.0, |a| a[i]);
                if let Some((m, mw, v)) = &mask {
                    let (mx, my) = (l.left as i64 + x as i64 - m.left as i64, l.top as i64 + y as i64 - m.top as i64);
                    let inside = mx >= 0 && my >= 0 && (mx as usize) < *mw;
                    a *= if inside { v.get(my as usize * mw + mx as usize).copied() } else { None }.unwrap_or(m.outside as f32 / 255.0);
                }
                px.push([c(0), c(1), c(2), a]);
            }
        }
        Ok(Pixels { width: l.width, height: l.height, px })
    }
}
impl Psd<'_> {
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
        let mut c = Cur { d: self.d, p: self.flat_at };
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
            let one = [c(0), c(1), c(2), a];
            if bytes == 4 { one } else { one.map(|x| x.min(1.0)) }
        });
        Ok(Some(Pixels { width: self.width, height: self.height, px: px.collect() }))
    }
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
    pub fn psd(w: u32, h: u32, bits: u16, layers: &[L], flat: &[[u16; 4]]) -> Vec<u8> {
        psd_as(w, h, bits, layers, flat, false, 4)
    }
    /// `packed`: the flattened picture is in PackBits; `channels`: 3 or 4 of it.
    pub fn psd_as(w: u32, h: u32, bits: u16, layers: &[L], flat: &[[u16; 4]], packed: bool, channels: u16) -> Vec<u8> {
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
        for l in layers {
            for v in l.rect {
                info.extend(v.to_be_bytes())
            }
            let lw = (l.rect[3] - l.rect[1]) as usize;
            info.extend(4u16.to_be_bytes());
            for (id, c) in [(-1i16, 3), (0, 0), (1, 1), (2, 2)] {
                let p = plane(&l.px, c, lw, bits, l.packed);
                info.extend(id.to_be_bytes());
                info.extend((p.len() as u32).to_be_bytes());
                data.extend(p);
            }
            info.extend(b"8BIM");
            info.extend(l.blend);
            info.extend([l.opacity, 0, if l.visible { 0 } else { 2 }, 0]);
            let mut extra = vec![0u8; 8];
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
