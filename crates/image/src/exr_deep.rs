//! Deep scan lines and deep tiles of OpenEXR (comp-deep), as "OpenEXR File Layout" (openexr.com, Deep Data) lays them out: a chunk is a line (16 of ZIP) or a
//! tile (of the first level), its place, the packed sizes of its table of offsets and of its samples, the size of its samples unpacked, the table (per line of the
//! chunk, how many samples there are up to and with each pixel of it), then the samples (per line of the chunk, each channel in the order of the list of
//! channels, the samples of every pixel one after the other; that a line of a tile is laid out so is what the OpenEXR library does, ImfDeepTiledInputFile.cpp,
//! which the layout leaves open). Deep data are packed as none, RLE, ZIPS or ZIP only. A picture is its display window: samples outside of it are left out, its
//! pixels that the data window does not cover have none.
use super::*;

/// The samples of a deep picture, pixel by pixel from the top left: `first[i]..first[i + 1]` are those of pixel i. Colours are premultiplied, as stored.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deep {
    pub w: usize,
    pub h: usize,
    pub first: Vec<u32>,
    pub z: Vec<f32>,
    /// The far end of a sample that has a depth; as near as it begins where the file has none.
    pub zback: Vec<f32>,
    pub rgba: Vec<[f32; 4]>,
    /// The colour space of its light as the file names it (an id of Pounce's spaces); "" where nobody said.
    pub space: String,
}
impl Deep {
    pub fn empty(w: usize, h: usize) -> Deep {
        Deep { w, h, first: vec![0; w * h + 1], ..Default::default() }
    }
    pub fn samples(&self, i: usize) -> std::ops::Range<usize> {
        self.first[i] as usize..self.first[i + 1] as usize
    }
    /// Made pixel by pixel: (z, zback, rgba) of every sample.
    pub fn of(w: usize, h: usize, px: impl Fn(usize, usize) -> Vec<(f32, f32, [f32; 4])>) -> Deep {
        let mut d = Deep { w, h, first: Vec::with_capacity(w * h + 1), ..Default::default() };
        d.first.push(0);
        for j in 0..h {
            for i in 0..w {
                for (z, zb, c) in px(i, j) {
                    d.z.push(z);
                    d.zback.push(zb.max(z));
                    d.rgba.push(c);
                }
                d.first.push(d.z.len() as u32)
            }
        }
        d
    }
}
/// Samples of one part at most.
const MOST_SAMPLES: usize = 1 << 28;
fn value(k: Kind, b: &[u8]) -> f32 {
    match k {
        Kind::Half => half::f16::from_le_bytes([b[0], b[1]]).to_f32(),
        Kind::Float => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        Kind::Uint => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
    }
}
fn unpacked(c: Compression, d: &[u8], n: usize, inflate: &Inflate) -> Res<Vec<u8>> {
    // (what did not become smaller is stored as it is)
    if d.len() == n || c == Compression::None {
        return if d.len() == n { Ok(d.to_vec()) } else { bad("deep data have the wrong size") };
    }
    match c {
        Compression::Zip | Compression::Zips => Ok(undo(inflate(d, n).ok_or(Error("compressed deep data make no sense".into()))?)),
        Compression::Rle => Ok(undo(rle(d, n)?)),
        _ => bad(format!("deep data are not packed as {}", c.name())),
    }
}
impl Exr<'_> {
    /// The deep part `pi` in its display window: depth (Z, and ZBack where there is one), colour and alpha (R, G, B, A; what is missing is nothing, an alpha
    /// one).
    pub fn deep(&self, pi: usize, inflate: &Inflate) -> Res<Deep> {
        let Some(p) = self.parts.get(pi) else { return bad("there is no such part") };
        if !p.deep {
            return bad("this part is not deep");
        }
        if !matches!(p.compression, Compression::None | Compression::Rle | Compression::Zips | Compression::Zip) {
            return bad(format!("deep data are not packed as {}", p.compression.name()));
        }
        let find = |n: &str| p.channels.iter().position(|c| c.name == n);
        let Some(z) = find("Z") else { return bad("a deep picture without depth (Z)") };
        let (zb, rgba) = (find("ZBack"), [find("R"), find("G"), find("B"), find("A")]);
        let (w, h) = (p.data.width() as usize, p.data.height() as usize);
        let lines = p.compression.lines();
        let mut d = Deep { w, h, first: vec![0; w * h + 1], ..Default::default() };
        let mut counts = vec![0u32; w * h];
        // (chunks first, then samples: chunks may come in any order); where a chunk lies: x, y, width, height
        let mut blocks: Vec<([usize; 4], Vec<u8>)> = vec![];
        for k in 0..p.chunks {
            let mut c = Cur { d: self.d, p: self.offset(p, k)? };
            if self.multi && c.i32()? != pi as i32 {
                return bad("a chunk belongs to another part");
            }
            let at = match p.tiles {
                Some((tw, th)) => {
                    let (tx, ty, lx, ly) = (c.i32()?, c.i32()?, c.i32()?, c.i32()?);
                    let (Ok(tx), Ok(ty)) = (usize::try_from(tx), usize::try_from(ty)) else { return bad("a tile lies nowhere") };
                    if (lx, ly) != (0, 0) || tx >= w.div_ceil(tw) || ty >= h.div_ceil(th) {
                        return bad("a tile lies nowhere");
                    }
                    [tx * tw, ty * th, tw.min(w - tx * tw), th.min(h - ty * th)]
                }
                None => {
                    let y = c.i32()? as i64 - p.data.y0 as i64;
                    if y < 0 || y >= h as i64 || y as usize % lines != 0 {
                        return bad("a line lies nowhere");
                    }
                    [0, y as usize, w, lines.min(h - y as usize)]
                }
            };
            let [x, y, bw, bh] = at;
            let (table, packed, size) = (c.u64()? as usize, c.u64()? as usize, c.u64()? as usize);
            if size > MOST_SAMPLES * 32 || table > bh * bw * 4 + 64 {
                return bad("a chunk of deep data is too large");
            }
            let t = unpacked(p.compression, c.take(table)?, bh * bw * 4, inflate)?;
            // (running totals of every line of the chunk)
            for l in 0..bh {
                let mut last = 0u32;
                for i in 0..bw {
                    let at = (l * bw + i) * 4;
                    let all = i32::from_le_bytes([t[at], t[at + 1], t[at + 2], t[at + 3]]);
                    let Ok(all) = u32::try_from(all) else { return bad("a count of samples is less than nothing") };
                    if all < last {
                        return bad("the counts of samples of a line go down");
                    }
                    counts[(y + l) * w + x + i] = all - last;
                    last = all
                }
            }
            let data = unpacked(p.compression, c.take(packed)?, size, inflate)?;
            blocks.push((at, data));
        }
        let mut sum = 0usize;
        for (i, c) in counts.iter().enumerate() {
            sum += *c as usize;
            if sum > MOST_SAMPLES {
                return bad("a deep picture has too many samples");
            }
            d.first[i + 1] = sum as u32
        }
        d.z = vec![0.0; sum];
        d.zback = vec![f32::NAN; sum];
        d.rgba = vec![[0.0, 0.0, 0.0, if rgba[3].is_some() { 0.0 } else { 1.0 }]; sum];
        for ([x, y, bw, bh], data) in blocks {
            let mut at = 0usize;
            for l in 0..bh {
                // (the samples of a line of a chunk lie one after the other in the picture too)
                let row = (y + l) * w + x;
                let (from, to) = (d.first[row] as usize, d.first[row + bw] as usize);
                for (ci, ch) in p.channels.iter().enumerate() {
                    let b = ch.kind.bytes();
                    let Some(bytes) = data.get(at..at + (to - from) * b) else { return bad("deep data end too early") };
                    for (k, v) in bytes.chunks_exact(b).enumerate() {
                        let v = value(ch.kind, v);
                        let s = from + k;
                        if ci == z {
                            d.z[s] = v
                        } else if Some(ci) == zb {
                            d.zback[s] = v
                        } else if let Some(c) = rgba.iter().position(|x| *x == Some(ci)) {
                            d.rgba[s][c] = v
                        }
                    }
                    at += bytes.len()
                }
            }
            if at != data.len() {
                return bad("deep data have the wrong size");
            }
        }
        for (zb, z) in d.zback.iter_mut().zip(&d.z) {
            if !zb.is_finite() || *zb < *z {
                *zb = *z
            }
        }
        Ok(shown(d, p))
    }
}
/// The pixels of the display window: those of the data window that lie in it, none elsewhere.
fn shown(d: Deep, p: &Part) -> Deep {
    let (dw, dh) = (p.display.width() as usize, p.display.height() as usize);
    let (ox, oy) = (p.data.x0 as i64 - p.display.x0 as i64, p.data.y0 as i64 - p.display.y0 as i64);
    if (ox, oy, d.w, d.h) == (0, 0, dw, dh) {
        return d;
    }
    let mut o = Deep { w: dw, h: dh, first: Vec::with_capacity(dw * dh + 1), space: d.space.clone(), ..Default::default() };
    o.first.push(0);
    for j in 0..dh as i64 {
        for i in 0..dw as i64 {
            let (x, y) = (i - ox, j - oy);
            if (0..d.w as i64).contains(&x) && (0..d.h as i64).contains(&y) {
                let s = d.samples(y as usize * d.w + x as usize);
                o.z.extend(&d.z[s.clone()]);
                o.zback.extend(&d.zback[s.clone()]);
                o.rgba.extend(&d.rgba[s]);
            }
            o.first.push(o.z.len() as u32)
        }
    }
    o
}
/// How a deep picture is written: packed as ZIPS (else not at all), in tiles of this size (else scan lines), with the primaries and white of its light (EXR's
/// `chromaticities`), the picture as the data window at this place of a display window of that size (else both are the picture).
#[derive(Clone, Debug, Default)]
pub struct DeepOut {
    pub zips: bool,
    pub tiles: Option<(usize, usize)>,
    pub chromaticities: Option<[f32; 8]>,
    pub display: Option<(i32, i32, usize, usize)>,
}
/// A file of one deep part of scan lines: channels A, B, G, R as halves, Z and ZBack as floats, packed as none or ZIPS.
pub fn write_deep(d: &Deep, zips: bool, zlib: &dyn Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    write_deep_as(d, &DeepOut { zips, ..Default::default() }, zlib)
}
/// A file of one deep part as `how` says: channels A, B, G, R as halves, Z and ZBack as floats.
pub fn write_deep_as(d: &Deep, how: &DeepOut, zlib: &dyn Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let (w, h) = (d.w, d.h);
    let mut o = vec![0x76, 0x2f, 0x31, 0x01];
    // version 2, with parts that are not plain pictures
    o.extend((2u32 | 0x800).to_le_bytes());
    let mut attr = |name: &str, kind: &str, data: &[u8]| {
        o.extend(name.as_bytes());
        o.push(0);
        o.extend(kind.as_bytes());
        o.push(0);
        o.extend((data.len() as u32).to_le_bytes());
        o.extend(data);
    };
    const CH: [(&str, u32); 6] = [("A", 1), ("B", 1), ("G", 1), ("R", 1), ("Z", 2), ("ZBack", 2)];
    let mut ch = vec![];
    for (n, kind) in CH {
        ch.extend(n.as_bytes());
        ch.push(0);
        for v in [kind, 0, 1, 1] {
            ch.extend(v.to_le_bytes())
        }
    }
    ch.push(0);
    let comp = if how.zips { Compression::Zips } else { Compression::None };
    let (x0, y0, dw, dh) = how.display.unwrap_or((0, 0, w, h));
    let window = |x0: i32, y0: i32, w: usize, h: usize| -> Vec<u8> { [x0, y0, x0 + w as i32 - 1, y0 + h as i32 - 1].iter().flat_map(|v| v.to_le_bytes()).collect() };
    let most = (0..w * h).map(|i| d.first[i + 1] - d.first[i]).max().unwrap_or(0);
    // (blocks: x, y, width, height)
    let blocks: Vec<[usize; 4]> = match how.tiles {
        Some((tw, th)) => (0..h.div_ceil(th)).flat_map(|ty| (0..w.div_ceil(tw)).map(move |tx| [tx * tw, ty * th, tw.min(w - tx * tw), th.min(h - ty * th)])).collect(),
        None => (0..h).map(|y| [0, y, w, 1]).collect(),
    };
    attr("channels", "chlist", &ch);
    if let Some(c) = how.chromaticities {
        attr("chromaticities", "chromaticities", &c.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
    }
    attr("chunkCount", "int", &(blocks.len() as i32).to_le_bytes());
    attr("compression", "compression", &[comp.number()]);
    attr("dataWindow", "box2i", &window(x0, y0, w, h));
    attr("displayWindow", "box2i", &window(0, 0, dw, dh));
    attr("lineOrder", "lineOrder", &[0]);
    attr("maxSamplesPerPixel", "int", &(most as i32).to_le_bytes());
    attr("name", "string", b"deep");
    attr("pixelAspectRatio", "float", &1f32.to_le_bytes());
    attr("screenWindowCenter", "v2f", &[0; 8]);
    attr("screenWindowWidth", "float", &1f32.to_le_bytes());
    if let Some((tw, th)) = how.tiles {
        // (one level, rounded down)
        let mut t = (tw as u32).to_le_bytes().to_vec();
        t.extend((th as u32).to_le_bytes());
        t.push(0);
        attr("tiles", "tiledesc", &t);
    }
    attr("type", "string", if how.tiles.is_some() { b"deeptile".as_slice() } else { b"deepscanline".as_slice() });
    attr("version", "int", &1i32.to_le_bytes());
    o.push(0);
    // packed as a flat chunk is: halves of words apart, then differences, then deflated
    let pack = |v: &[u8]| -> Vec<u8> {
        if !how.zips {
            return v.to_vec();
        }
        let (mut even, mut odd) = (vec![], vec![]);
        for (i, b) in v.iter().enumerate() {
            if i % 2 == 0 { even.push(*b) } else { odd.push(*b) }
        }
        even.extend(odd);
        let mut last = even.first().copied().unwrap_or(0);
        for i in 1..even.len() {
            let now = even[i];
            even[i] = now.wrapping_sub(last).wrapping_add(128);
            last = now
        }
        let z = zlib(&even);
        if z.len() < v.len() { z } else { v.to_vec() }
    };
    let mut chunks = vec![];
    for (k, [x, y, bw, bh]) in blocks.iter().copied().enumerate() {
        let (mut table, mut data) = (vec![], vec![]);
        for l in 0..bh {
            let row = (y + l) * w + x;
            let base = d.first[row];
            table.extend((0..bw).flat_map(|i| ((d.first[row + i + 1] - base) as i32).to_le_bytes()));
            let s = d.first[row] as usize..d.first[row + bw] as usize;
            for (n, _) in CH {
                for k in s.clone() {
                    match n {
                        "Z" => data.extend(d.z[k].to_le_bytes()),
                        "ZBack" => data.extend(d.zback[k].to_le_bytes()),
                        c => data.extend(half::f16::from_f32(d.rgba[k][match c { "R" => 0, "G" => 1, "B" => 2, _ => 3 }]).to_le_bytes()),
                    }
                }
            }
        }
        let (t, p) = (pack(&table), pack(&data));
        let mut c = match how.tiles {
            Some((tw, th)) => [(x / tw) as i32, (y / th) as i32, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect(),
            None => (y0 + k as i32).to_le_bytes().to_vec(),
        };
        c.extend((t.len() as u64).to_le_bytes());
        c.extend((p.len() as u64).to_le_bytes());
        c.extend((data.len() as u64).to_le_bytes());
        c.extend(t);
        c.extend(p);
        chunks.push(c)
    }
    let mut at = (o.len() + chunks.len() * 8) as u64;
    for c in &chunks {
        o.extend(at.to_le_bytes());
        at += c.len() as u64
    }
    chunks.iter().for_each(|c| o.extend(c));
    o
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A file laid out by hand as the layout says: two pixels of one line, the first with two samples, the second with one; channels A, B, G, R as halves, Z
    /// as floats, unpacked.
    #[test]
    fn a_deep_file_laid_out_by_hand_is_read() {
        let mut o = vec![0x76, 0x2f, 0x31, 0x01];
        o.extend((2u32 | 0x800).to_le_bytes());
        let attr = |o: &mut Vec<u8>, n: &str, k: &str, d: &[u8]| {
            o.extend(n.as_bytes());
            o.push(0);
            o.extend(k.as_bytes());
            o.push(0);
            o.extend((d.len() as u32).to_le_bytes());
            o.extend(d)
        };
        let mut ch = vec![];
        for (n, k) in [("A", 1u32), ("B", 1), ("G", 1), ("R", 1), ("Z", 2)] {
            ch.extend(n.as_bytes());
            ch.extend([0]);
            [k, 0, 1, 1].iter().for_each(|v| ch.extend(v.to_le_bytes()));
        }
        ch.push(0);
        let win: Vec<u8> = [0i32, 0, 1, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        attr(&mut o, "channels", "chlist", &ch);
        attr(&mut o, "chunkCount", "int", &1i32.to_le_bytes());
        attr(&mut o, "compression", "compression", &[0]);
        attr(&mut o, "dataWindow", "box2i", &win);
        attr(&mut o, "displayWindow", "box2i", &win);
        attr(&mut o, "lineOrder", "lineOrder", &[0]);
        attr(&mut o, "name", "string", b"d");
        attr(&mut o, "pixelAspectRatio", "float", &1f32.to_le_bytes());
        attr(&mut o, "screenWindowCenter", "v2f", &[0; 8]);
        attr(&mut o, "screenWindowWidth", "float", &1f32.to_le_bytes());
        attr(&mut o, "type", "string", b"deepscanline");
        attr(&mut o, "version", "int", &1i32.to_le_bytes());
        o.push(0);
        let h = |v: f32| half::f16::from_f32(v).to_le_bytes();
        let table: Vec<u8> = [2i32, 3].iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut data = vec![];
        for v in [[0.5f32, 0.25, 1.0], [0.1, 0.2, 0.3], [0.2, 0.1, 0.4], [0.3, 0.05, 0.5]] {
            v.iter().for_each(|x| data.extend(h(*x)))
        }
        [1.5f32, 4.0, 2.0].iter().for_each(|z| data.extend(z.to_le_bytes()));
        let at = (o.len() + 8) as u64;
        o.extend(at.to_le_bytes());
        o.extend(0i32.to_le_bytes());
        o.extend((table.len() as u64).to_le_bytes());
        o.extend((data.len() as u64).to_le_bytes());
        o.extend((data.len() as u64).to_le_bytes());
        o.extend(&table);
        o.extend(&data);
        let x = Exr::open(&o).unwrap();
        let d = x.deep(0, &|_, _| None).unwrap();
        assert_eq!((d.w, d.h, d.first.clone()), (2, 1, vec![0, 2, 3]));
        assert_eq!(d.z, vec![1.5, 4.0, 2.0]);
        assert_eq!(d.zback, d.z, "without ZBack a sample is a point");
        assert_eq!(d.rgba[1], [0.05, 0.1, 0.2, 0.25].map(|v| half::f16::from_f32(v).to_f32()), "R, G, B, A of the second sample");
        // what is written is read back as it was
        let again = write_deep(&d, false, &|v| v.to_vec());
        assert_eq!(Exr::open(&again).unwrap().deep(0, &|_, _| None).unwrap(), d);
    }
    /// Deep tiles laid out by hand: a data window of 3 by 2 pixels from (1, 1) of a display window of 5 by 4, in tiles of 2 by 2 (the second one narrower); the
    /// counts of every line of a tile are running totals of that line; the samples line by line of the tile, A (halves) and then Z (floats) of each.
    #[test]
    fn a_tiled_deep_file_laid_out_by_hand_is_read() {
        let mut o = vec![0x76, 0x2f, 0x31, 0x01];
        o.extend((2u32 | 0x800).to_le_bytes());
        let attr = |o: &mut Vec<u8>, n: &str, k: &str, d: &[u8]| {
            o.extend(n.as_bytes());
            o.push(0);
            o.extend(k.as_bytes());
            o.push(0);
            o.extend((d.len() as u32).to_le_bytes());
            o.extend(d)
        };
        let mut ch = vec![];
        for (n, k) in [("A", 1u32), ("Z", 2)] {
            ch.extend(n.as_bytes());
            ch.extend([0]);
            [k, 0, 1, 1].iter().for_each(|v| ch.extend(v.to_le_bytes()));
        }
        ch.push(0);
        let win = |v: [i32; 4]| -> Vec<u8> { v.iter().flat_map(|v| v.to_le_bytes()).collect() };
        attr(&mut o, "channels", "chlist", &ch);
        attr(&mut o, "chunkCount", "int", &2i32.to_le_bytes());
        attr(&mut o, "compression", "compression", &[0]);
        attr(&mut o, "dataWindow", "box2i", &win([1, 1, 3, 2]));
        attr(&mut o, "displayWindow", "box2i", &win([0, 0, 4, 3]));
        attr(&mut o, "lineOrder", "lineOrder", &[0]);
        attr(&mut o, "name", "string", b"d");
        attr(&mut o, "pixelAspectRatio", "float", &1f32.to_le_bytes());
        attr(&mut o, "screenWindowCenter", "v2f", &[0; 8]);
        attr(&mut o, "screenWindowWidth", "float", &1f32.to_le_bytes());
        attr(&mut o, "tiles", "tiledesc", &[2, 0, 0, 0, 2, 0, 0, 0, 0]);
        attr(&mut o, "type", "string", b"deeptile");
        attr(&mut o, "version", "int", &1i32.to_le_bytes());
        o.push(0);
        // samples by pixel of the data window: 1, 0, 2 in the first line, 2, 1, 0 in the second; Z of sample k of (x, y) is 10 y + x + k / 4
        let z = |x: i32, y: i32, k: i32| 10.0 * y as f32 + x as f32 + k as f32 * 0.25;
        let a = |x: i32, y: i32, k: i32| 0.125 * (1 + x + 2 * y + k) as f32;
        let tile = |tx: i32, table: &[i32], lines: &[&[(i32, i32, i32)]]| -> Vec<u8> {
            let mut data = vec![];
            for l in lines {
                l.iter().for_each(|(x, y, k)| data.extend(half::f16::from_f32(a(*x, *y, *k)).to_le_bytes()));
                l.iter().for_each(|(x, y, k)| data.extend(z(*x, *y, *k).to_le_bytes()));
            }
            let mut c: Vec<u8> = [tx, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
            let t: Vec<u8> = table.iter().flat_map(|v| v.to_le_bytes()).collect();
            c.extend((t.len() as u64).to_le_bytes());
            c.extend((data.len() as u64).to_le_bytes());
            c.extend((data.len() as u64).to_le_bytes());
            c.extend(t);
            c.extend(data);
            c
        };
        let t0 = tile(0, &[1, 1, 2, 3], &[&[(0, 0, 0)], &[(0, 1, 0), (0, 1, 1), (1, 1, 0)]]);
        let t1 = tile(1, &[2, 0], &[&[(2, 0, 0), (2, 0, 1)], &[]]);
        let at = (o.len() + 16) as u64;
        o.extend(at.to_le_bytes());
        o.extend((at + t0.len() as u64).to_le_bytes());
        o.extend(t0);
        o.extend(t1);
        let d = Exr::open(&o).unwrap().deep(0, &|_, _| None).unwrap();
        assert_eq!((d.w, d.h), (5, 4), "the display window");
        for j in 0..4i32 {
            for i in 0..5i32 {
                let (x, y) = (i - 1, j - 1);
                let n = if (0..3).contains(&x) && (0..2).contains(&y) { [[1, 0, 2], [2, 1, 0]][y as usize][x as usize] } else { 0 };
                let s = d.samples((j * 5 + i) as usize);
                assert_eq!(s.len(), n, "({i}, {j})");
                for (k, s) in s.enumerate() {
                    assert_eq!((d.z[s], d.rgba[s][3]), (z(x, y, k as i32), a(x, y, k as i32)), "({i}, {j}) {k}");
                }
            }
        }
        // written in tiles of other sizes, or as lines, it is the same (packed: render/tests/b_comp_deep.rs)
        let lines = Exr::open(&write_deep(&d, false, &|v| v.to_vec())).unwrap().deep(0, &|_, _| None).unwrap();
        assert_eq!(lines, d);
        for tiles in [(2, 3), (4, 1), (5, 4)] {
            let f = write_deep_as(&d, &DeepOut { tiles: Some(tiles), ..Default::default() }, &|v| v.to_vec());
            assert_eq!(Exr::open(&f).unwrap().deep(0, &|_, _| None).unwrap(), d, "{tiles:?}");
        }
    }
}
