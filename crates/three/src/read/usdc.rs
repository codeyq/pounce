//! The binary form of USD (OpenUSD's "crate" files, versions 0.4 to 0.12; layout as pxr/usd/sdf/crateFile of OpenUSD writes it, Tomorrow Open Source Technology License
//! 1.0): tokens, fields and paths packed with LZ4 and differences of integers.
use super::bytes::{Bytes, lz4};
use super::usd::{self, Prim, Prop, Stage, Val};
use super::*;
use std::collections::HashMap;

struct File<'a> {
    b: &'a [u8],
    ver: [u8; 3],
    tokens: Vec<String>,
    strings: Vec<u32>,
    paths: Vec<String>,
    count: std::cell::Cell<usize>,
}
/// Chunks of LZ4 behind a byte that says how many they are (0: one, without a length).
fn unpack(b: &[u8], most: usize) -> Result<Vec<u8>> {
    ensure!(most <= 1 << 30, "a block is too long");
    let (n, rest) = b.split_first().context("an empty block")?;
    if *n == 0 {
        return lz4(rest, most);
    }
    let mut r = Bytes::new(rest);
    let mut out = vec![];
    for _ in 0..*n {
        let k = r.i32()?;
        let k = usize::try_from(k)?;
        out.extend(lz4(r.take(k)?, most - out.len())?)
    }
    Ok(out)
}
/// `n` integers: the commonest difference, two bits for each, and what the bits do not say.
fn ints(b: &[u8], n: usize, wide: bool) -> Result<Vec<i64>> {
    if n == 0 {
        return Ok(vec![]);
    }
    let size = if wide { 8 } else { 4 };
    ensure!(n <= SAMPLES * 2, "{n} integers");
    let raw = unpack(b, size + n.div_ceil(4) + n * size)?;
    let mut r = Bytes::new(&raw);
    let common = if wide { i64::from_le_bytes(r.array()?) } else { r.i32()? as i64 };
    let codes = r.take(n.div_ceil(4))?;
    let mut out = Vec::with_capacity(n);
    let mut v = 0i64;
    for i in 0..n {
        let d = match (codes[i / 4] >> (i % 4 * 2) & 3, wide) {
            (0, _) => common,
            (1, false) => r.u8()? as i8 as i64,
            (2, false) => r.u16()? as i16 as i64,
            (1, true) => r.u16()? as i16 as i64,
            (2, true) | (3, false) => r.i32()? as i64,
            _ => i64::from_le_bytes(r.array()?),
        };
        v = v.wrapping_add(d);
        if !wide {
            v = v as i32 as i64
        }
        out.push(v)
    }
    Ok(out)
}
fn half(h: u16) -> f64 {
    let (s, e, m) = ((h >> 15) as i32, (h >> 10 & 31) as i32, (h & 1023) as f64);
    let v = match e {
        0 => m * 2f64.powi(-24),
        31 => 0.0,
        _ => (1.0 + m / 1024.0) * 2f64.powi(e - 15),
    };
    if s == 1 { -v } else { v }
}
/// What a type of number is: how many of which.
fn kind(t: u8) -> Option<(usize, char)> {
    Some(match t {
        1 | 2 => (1, 'b'),
        3 => (1, 'i'),
        4 => (1, 'u'),
        5 => (1, 'l'),
        6 => (1, 'U'),
        7 => (1, 'h'),
        8 => (1, 'f'),
        9 | 56 => (1, 'd'),
        13 => (4, 'd'),
        14 => (9, 'd'),
        15 => (16, 'd'),
        16 => (4, 'd'),
        17 => (4, 'f'),
        18 => (4, 'h'),
        19 => (2, 'd'),
        20 => (2, 'f'),
        21 => (2, 'h'),
        22 => (2, 'i'),
        23 => (3, 'd'),
        24 => (3, 'f'),
        25 => (3, 'h'),
        26 => (3, 'i'),
        27 => (4, 'd'),
        28 => (4, 'f'),
        29 => (4, 'h'),
        30 => (4, 'i'),
        _ => return None,
    })
}
fn size(c: char) -> usize {
    match c {
        'b' => 1,
        'h' => 2,
        'i' | 'u' | 'f' => 4,
        _ => 8,
    }
}
fn number(c: char, b: &[u8]) -> f64 {
    let u = |n: usize| b[..n].iter().rev().fold(0u64, |a, x| a << 8 | *x as u64);
    let v = match c {
        'b' => b[0] as f64,
        'h' => half(u(2) as u16),
        'i' => u(4) as u32 as i32 as f64,
        'u' => u(4) as f64,
        'f' => f32::from_bits(u(4) as u32) as f64,
        'l' => u(8) as i64 as f64,
        'U' => u(8) as f64,
        _ => f64::from_bits(u(8)),
    };
    finite(v)
}
/// (what is no number is nothing; what has no end is far)
fn finite(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v.clamp(-1e30, 1e30) }
}
impl<'a> File<'a> {
    fn at(&self, at: u64) -> Result<Bytes<'a>> {
        let at = usize::try_from(at)?;
        ensure!(at <= self.b.len(), "a value lies outside of the file");
        Ok(Bytes { b: self.b, at })
    }
    fn token(&self, i: u64) -> Result<String> {
        Ok(self.tokens.get(usize::try_from(i)?).context("a word that is not there")?.clone())
    }
    fn string(&self, i: u64) -> Result<String> {
        let t = *self.strings.get(usize::try_from(i)?).context("a text that is not there")?;
        self.token(t as u64)
    }
    fn many(&self, n: u64, each: usize, left: usize) -> Result<usize> {
        let n = usize::try_from(n)?;
        ensure!(n.checked_mul(each).is_some_and(|b| b <= left), "a list is longer than the file");
        let c = self.count.get().saturating_add(n);
        ensure!(c <= SAMPLES * 2, "it has more than {} numbers", SAMPLES * 2);
        self.count.set(c);
        Ok(n)
    }
    /// Numbers of an array.
    fn array(&self, t: u8, rep: u64) -> Result<Val> {
        let at = rep & 0xffff_ffff_ffff;
        if at == 0 {
            return Ok(if kind(t).is_some() { Val::Nums(vec![]) } else { Val::Texts(vec![]) });
        }
        let mut r = self.at(at)?;
        if self.ver < [0, 5, 0] {
            r.u32()?;
        }
        let n = if self.ver < [0, 7, 0] { r.u32()? as u64 } else { r.u64()? };
        if matches!(t, 10..=12) {
            let n = self.many(n, 4, r.left())?;
            let mut out = vec![];
            for _ in 0..n {
                let i = r.u32()? as u64;
                out.push(if t == 10 { self.string(i)? } else { self.token(i)? })
            }
            return Ok(Val::Texts(out));
        }
        let Some((wide, c)) = kind(t) else { return Ok(Val::Other) };
        let packed = rep >> 61 & 1 == 1;
        if packed && n >= 16 {
            ensure!(n as usize <= SAMPLES, "{n} numbers");
            let n = self.many(n, 0, 0)?;
            match c {
                'i' | 'u' | 'l' | 'U' => {
                    let k = r.u64()?;
                    let b = r.take(usize::try_from(k)?)?;
                    let v = ints(b, n, matches!(c, 'l' | 'U'))?;
                    return Ok(Val::Nums(v.into_iter().map(|x| if c == 'u' { x as u32 as f64 } else { x as f64 }).collect()));
                }
                'h' | 'f' | 'd' if wide == 1 => {
                    return match r.u8()? {
                        b'i' => {
                            let k = r.u64()?;
                            Ok(Val::Nums(ints(r.take(usize::try_from(k)?)?, n, false)?.into_iter().map(|x| x as f64).collect()))
                        }
                        b't' => {
                            let m = r.u32()? as usize;
                            let lut = r.take(m.checked_mul(size(c)).context("a table")?)?;
                            let lut: Vec<f64> = lut.chunks_exact(size(c)).map(|b| number(c, b)).collect();
                            let k = r.u64()?;
                            let v = ints(r.take(usize::try_from(k)?)?, n, false)?;
                            Ok(Val::Nums(v.into_iter().map(|i| lut.get(i as u32 as usize).copied().unwrap_or(0.0)).collect()))
                        }
                        _ => bail!("numbers that are packed in an unknown way"),
                    };
                }
                _ => {}
            }
        }
        let each = wide * size(c);
        let n = self.many(n, each, r.left())?;
        let c_ = self.count.get().saturating_add(n * (wide - 1));
        ensure!(c_ <= SAMPLES * 2, "it has more than {} numbers", SAMPLES * 2);
        self.count.set(c_);
        let b = r.take(n * each)?;
        let mut v: Vec<f64> = b.chunks_exact(size(c)).map(|x| number(c, x)).collect();
        if matches!(t, 16..=18) {
            // stored with the real part last; written with it first
            v.chunks_exact_mut(4).for_each(|q| q.rotate_right(1))
        }
        Ok(Val::Nums(v))
    }
    fn value(&self, rep: u64, deep: usize) -> Result<Val> {
        ensure!(deep < 8, "values lie in one another too deep");
        let t = (rep >> 48 & 255) as u8;
        let p = rep & 0xffff_ffff_ffff;
        if rep >> 63 & 1 == 1 {
            return self.array(t, rep);
        }
        let inline = rep >> 62 & 1 == 1;
        if inline {
            let low = p as u32;
            return Ok(match t {
                1 | 2 => Val::Nums(vec![(low & 255) as f64]),
                3 | 5 => Val::Nums(vec![low as i32 as f64]),
                4 | 6 => Val::Nums(vec![low as f64]),
                7 => Val::Nums(vec![half(low as u16)]),
                8 | 9 | 56 => Val::Nums(vec![number('f', &low.to_le_bytes())]),
                10 => Val::Text(self.string(p)?),
                11 | 12 => Val::Text(self.token(p)?),
                // diagonals, and small whole numbers, a byte each
                13..=15 => {
                    let n = t as usize - 11;
                    let d = p.to_le_bytes();
                    Val::Nums((0..n * n).map(|i| if i % (n + 1) == 0 { d[i / (n + 1)] as i8 as f64 } else { 0.0 }).collect())
                }
                19..=30 => {
                    let (n, _) = kind(t).context("a type")?;
                    Val::Nums(p.to_le_bytes()[..n].iter().map(|v| *v as i8 as f64).collect())
                }
                42..=44 => Val::Nums(vec![low as f64]),
                _ => Val::Other,
            });
        }
        let mut r = self.at(p)?;
        Ok(match t {
            10 => Val::Text(self.string(r.u32()? as u64)?),
            11 | 12 => Val::Text(self.token(r.u32()? as u64)?),
            41 | 50 => {
                let n = r.u64()?;
                let n = self.many(n, 4, r.left())?;
                let mut v = vec![];
                for _ in 0..n {
                    let i = r.u32()? as u64;
                    v.push(if t == 50 { self.string(i)? } else { self.token(i)? })
                }
                Val::Texts(v)
            }
            48 => {
                let n = r.u64()?;
                let n = self.many(n, 8, r.left())?;
                Val::Nums((0..n).map(|_| r.f64().map(finite)).collect::<Result<_>>()?)
            }
            40 => {
                let n = r.u64()?;
                let n = self.many(n, 4, r.left())?;
                Val::Texts((0..n).map(|_| Ok(self.paths.get(r.u32()? as usize).cloned().unwrap_or_default())).collect::<Result<_>>()?)
            }
            32..=34 => {
                let head = r.u8()?;
                let mut v = vec![];
                // explicit, added, prepended, appended; what is taken away or ordered is of no interest
                for bit in [2u8, 4, 32, 64, 8, 16] {
                    if head & bit == 0 {
                        continue;
                    }
                    let n = r.u64()?;
                    let n = self.many(n, 4, r.left())?;
                    for _ in 0..n {
                        let i = r.u32()? as u64;
                        let s = match t {
                            34 => self.paths.get(i as usize).cloned().unwrap_or_default(),
                            33 => self.string(i)?,
                            _ => self.token(i)?,
                        };
                        if bit & (8 | 16) == 0 {
                            v.push(s)
                        }
                    }
                }
                Val::Texts(v)
            }
            52 => {
                let rep = r.u64()?;
                return self.value(rep, deep + 1);
            }
            // references and payloads, alone or in lists: a file, a prim, the offset and the scale of its time
            35 | 47 | 55 => {
                // (each with the offset and scale of its time behind it, as text: taken apart where they are put into the prim)
                let one = |r: &mut Bytes| -> Result<[String; 4]> {
                    let (file, prim) = (self.string(r.u32()? as u64)?, self.paths.get(r.u32()? as usize).cloned().unwrap_or_default());
                    let (offset, scale) = (f64::from_bits(r.u64()?), f64::from_bits(r.u64()?));
                    if t == 35 {
                        // what is said of it: a word and a value, so many
                        let n = r.u64()?;
                        let n = self.many(n, 12, r.left())?;
                        r.take(n * 12)?;
                    }
                    Ok([file, prim, offset.to_string(), scale.to_string()])
                };
                let mut v = vec![];
                if t == 47 {
                    v.extend(one(&mut r)?)
                } else {
                    let head = r.u8()?;
                    for bit in [2u8, 4, 32, 64, 8, 16] {
                        if head & bit == 0 {
                            continue;
                        }
                        let n = r.u64()?;
                        let n = self.many(n, 24, r.left())?;
                        for _ in 0..n {
                            let x = one(&mut r)?;
                            if bit & (8 | 16) == 0 {
                                v.extend(x)
                            }
                        }
                    }
                }
                Val::Texts(v)
            }
            // LayerOffsetVector (OpenUSD crateDataTypes.h, 49): offsets and scales of the times of layers below, pairs of doubles
            49 => {
                let n = r.u64()?;
                let n = self.many(n, 16, r.left())?;
                let mut v = vec![];
                for _ in 0..n {
                    v.extend([f64::from_bits(r.u64()?), f64::from_bits(r.u64()?)])
                }
                Val::Nums(v)
            }
            45 => {
                let n = r.u64()?;
                let n = self.many(n, 8, r.left())?;
                let mut v = vec![];
                for _ in 0..n {
                    v.push(self.string(r.u32()? as u64)?);
                    v.push(self.string(r.u32()? as u64)?)
                }
                Val::Texts(v)
            }
            _ => match kind(t) {
                Some((n, c)) => {
                    let b = r.take(n * size(c))?;
                    let mut v: Vec<f64> = b.chunks_exact(size(c)).map(|x| number(c, x)).collect();
                    if matches!(t, 16..=18) {
                        v.rotate_right(1)
                    }
                    Val::Nums(v)
                }
                None => Val::Other,
            },
        })
    }
    fn samples(&self, rep: u64) -> Result<Vec<(f64, Val)>> {
        let mut r = self.at(rep & 0xffff_ffff_ffff)?;
        let mut jump = |r: &mut Bytes<'a>| -> Result<()> {
            let from = r.at as i64;
            let by = r.u64()? as i64;
            let to = from.checked_add(by).and_then(|v| usize::try_from(v).ok()).filter(|v| *v <= self.b.len()).context("a value lies outside of the file")?;
            r.at = to;
            Ok(())
        };
        jump(&mut r)?;
        let times = self.value(r.u64()?, 0)?;
        jump(&mut r)?;
        let n = r.u64()?;
        let n = self.many(n, 8, r.left())?;
        ensure!(n <= 1_000_000, "too many samples");
        let mut out = vec![];
        for t in times.nums().iter().take(n) {
            let v = self.value(r.u64()?, 0)?;
            if t.abs() < 1e12 {
                out.push((*t, v))
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(out)
    }
}
pub fn read(b: &[u8]) -> Result<Stage> {
    let mut r = Bytes::new(b);
    ensure!(r.take(8)? == b"PXR-USDC", "not a binary USD file");
    let v: [u8; 8] = r.array()?;
    let ver = [v[0], v[1], v[2]];
    ensure!(ver >= [0, 4, 0] && ver < [0, 13, 0], "version {}.{}.{} of binary USD", v[0], v[1], v[2]);
    let toc = r.u64()?;
    let mut r = Bytes::new(Bytes::part(b, toc, (b.len() as u64).saturating_sub(toc))?);
    let n = r.u64()?;
    ensure!(n <= 64, "{n} sections");
    let mut parts: HashMap<String, &[u8]> = HashMap::new();
    for _ in 0..n {
        let name: [u8; 16] = r.array()?;
        let (at, len) = (r.u64()?, r.u64()?);
        let name = String::from_utf8_lossy(&name).trim_end_matches('\0').to_string();
        parts.insert(name, Bytes::part(b, at, len)?);
    }
    let part = |n: &str| parts.get(n).map(|b| Bytes::new(b)).with_context(|| format!("no {n} in it"));
    let packed = |r: &mut Bytes, n: u64| -> Result<Vec<i64>> {
        let n = usize::try_from(n)?;
        ensure!(n <= 8_000_000, "{n} elements");
        let k = usize::try_from(r.u64()?)?;
        ints(r.take(k)?, n, false)
    };
    // words
    let mut r = part("TOKENS")?;
    let n = usize::try_from(r.u64()?)?;
    let (raw, k) = (usize::try_from(r.u64()?)?, usize::try_from(r.u64()?)?);
    let text = unpack(r.take(k)?, raw)?;
    let tokens: Vec<String> = text.split(|c| *c == 0).take(n).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
    ensure!(tokens.len() == n, "words are missing");
    let mut strings = vec![];
    if let Ok(mut r) = part("STRINGS") {
        let n = r.u64()?;
        ensure!(n <= r.left() as u64 / 4, "texts are missing");
        for _ in 0..n {
            strings.push(r.u32()?)
        }
    }
    // fields: a word and a value
    let mut r = part("FIELDS")?;
    let n = r.u64()?;
    let names = packed(&mut r, n)?;
    let k = usize::try_from(r.u64()?)?;
    let reps = unpack(r.take(k)?, names.len() * 8)?;
    ensure!(reps.len() == names.len() * 8, "values are missing");
    let fields: Vec<(u64, u64)> = names.iter().zip(reps.chunks_exact(8)).map(|(n, r)| (*n as u32 as u64, u64::from_le_bytes(r.try_into().unwrap_or_default()))).collect();
    let mut r = part("FIELDSETS")?;
    let n = r.u64()?;
    let sets = packed(&mut r, n)?;
    // paths: a tree, told by how far it is to the next beside
    let mut r = part("PATHS")?;
    let total = usize::try_from(r.u64()?)?;
    let n = r.u64()?;
    ensure!(total <= 4_000_000, "{total} paths");
    let (index, elements, jumps) = (packed(&mut r, n)?, packed(&mut r, n)?, packed(&mut r, n)?);
    let mut paths = vec![String::new(); total];
    let mut seen = vec![false; index.len()];
    let mut todo = vec![(0usize, String::new())];
    let mut bytes = 0usize;
    while let Some((mut at, mut up)) = todo.pop() {
        loop {
            if at >= index.len() || seen[at] {
                break;
            }
            seen[at] = true;
            let here = at;
            at += 1;
            let t = elements[here];
            let own = if up.is_empty() {
                "/".to_string()
            } else {
                let word = tokens.get(t.unsigned_abs() as usize).context("a path of a word that is not there")?;
                if t < 0 { format!("{up}.{word}") } else if word.starts_with('{') { format!("{up}{word}") } else { format!("{}/{word}", up.trim_end_matches('/')) }
            };
            bytes += own.len();
            ensure!(own.len() < 4096 && bytes < 256 << 20, "paths are too long");
            if let Some(p) = paths.get_mut(index[here] as u32 as usize) {
                *p = own.clone()
            }
            let j = jumps[here];
            let (child, beside) = (j > 0 || j == -1, j >= 0);
            if child {
                if beside {
                    ensure!(todo.len() < 1_000_000, "paths cannot be read");
                    todo.push((here + j as usize, up.clone()))
                }
                up = own
            } else if !beside {
                break;
            } else if up.is_empty() {
                up = "/".into()
            }
        }
    }
    let f = File { b, ver, tokens, strings, paths, count: std::cell::Cell::new(0) };
    let mut r = part("SPECS")?;
    let n = r.u64()?;
    let (which, of, types) = (packed(&mut r, n)?, packed(&mut r, n)?, packed(&mut r, n)?);
    // what is said of every path
    let mut specs: Vec<(String, i64, HashMap<String, u64>)> = vec![];
    for i in 0..which.len() {
        let path = f.paths.get(which[i] as u32 as usize).cloned().unwrap_or_default();
        let mut map = HashMap::new();
        let mut k = of[i] as u32 as usize;
        while let Some(x) = sets.get(k).filter(|x| **x as i32 != -1) {
            if let Some((n, rep)) = fields.get(*x as u32 as usize) {
                map.insert(f.token(*n)?, *rep);
            }
            k += 1;
            ensure!(map.len() < 4096, "too much is said of '{path}'")
        }
        specs.push((path, types[i], map))
    }
    let mut s = Stage::new();
    let mut prims: HashMap<String, usize> = HashMap::from([("/".to_string(), 0)]);
    let text = |m: &HashMap<String, u64>, k: &str| -> String { m.get(k).and_then(|r| f.value(*r, 0).ok()).map_or(String::new(), |v| v.text().to_string()) };
    let by: HashMap<&str, usize> = specs.iter().enumerate().map(|(i, x)| (x.0.as_str(), i)).collect();
    if let Some(i) = by.get("/") {
        for k in ["upAxis", "metersPerUnit", "timeCodesPerSecond", "framesPerSecond", "startTimeCode", "defaultPrim"] {
            if let Some(r) = specs[*i].2.get(k) {
                s.prims[0].meta.insert(k.into(), f.value(*r, 0)?);
            }
        }
        if let Some(r) = specs[*i].2.get("subLayers") {
            s.prims[0].meta.insert("subLayers".into(), f.value(*r, 0)?);
        }
        if let Some(r) = specs[*i].2.get("subLayerOffsets") {
            s.prims[0].meta.insert("subLayers.times".into(), f.value(*r, 0)?);
        }
    }
    // prims in the order of their parents, and every variant of them as a prim that is held beside them (`usd::HELD`): their specs lie at paths of their own,
    // `/Prim{set=choice}`, and the one that is chosen is said of the prim when the stage is composed
    let mut todo: Vec<String> = vec!["/".into()];
    let mut of_prim: HashMap<&str, Vec<&str>> = HashMap::new();
    for (path, _, _) in &specs {
        if let Some((up, sc)) = path.strip_suffix('}').and_then(|p| p.rsplit_once('{'))
            && sc.split_once('=').is_some_and(|x| !x.0.is_empty() && !x.1.is_empty())
        {
            of_prim.entry(up).or_default().push(path)
        }
    }
    let arcs = |m: &HashMap<String, u64>, meta: &mut HashMap<String, Val>| {
        for (k, to) in [("references", "references"), ("payload", "payload"), ("inheritPaths", "inherits"), ("specializes", "specializes")] {
            let Some(v) = m.get(k).and_then(|r| f.value(*r, 0).ok()) else { continue };
            // (classes are prims of this file)
            let v = if matches!(k, "inheritPaths" | "specializes") { Val::Texts(v.texts().into_iter().flat_map(|p| [String::new(), p]).collect()) } else { v };
            // (of references and payloads: a file, a prim, an offset, a scale)
            let v = if matches!(k, "references" | "payload") {
                let t = v.texts();
                let num = |x: &String| x.parse::<f64>().ok().filter(|v| v.is_finite());
                let times: Vec<f64> = t.chunks_exact(4).flat_map(|c| [num(&c[2]).unwrap_or(0.0), num(&c[3]).unwrap_or(1.0)]).collect();
                meta.insert(format!("{to}.times"), Val::Nums(times));
                Val::Texts(t.chunks_exact(4).flat_map(|c| [c[0].clone(), c[1].clone()]).collect())
            } else {
                v
            };
            meta.insert(to.into(), v);
        }
        if let Some(v) = m.get("variantSelection").and_then(|r| f.value(*r, 0).ok()) {
            meta.insert("variants".into(), Val::Texts(v.texts()));
        }
    };
    while let Some(up) = todo.pop() {
        let Some(i) = by.get(up.as_str()) else { continue };
        let base = prims.get(&up).copied().unwrap_or(0);
        // (in the order of the sets of the prim and of the variants of each set, as they are named)
        let names = |at: &str, k: &str| -> Vec<String> { by.get(at).and_then(|i| specs[*i].2.get(k)).and_then(|r| f.value(*r, 0).ok()).map(|v| v.texts()).unwrap_or_default() };
        let sets = names(&up, "variantSetNames");
        let mut held: Vec<&str> = of_prim.get(up.as_str()).cloned().unwrap_or_default();
        held.sort_by_cached_key(|v| {
            let (set, choice) = v[up.len()..].trim_matches(['{', '}']).split_once('=').unwrap_or(("", ""));
            let order = names(&format!("{up}{{{set}=}}"), "variantChildren");
            (sets.iter().position(|x| x == set).unwrap_or(usize::MAX), set.to_string(), order.iter().position(|x| x == choice).unwrap_or(usize::MAX), choice.to_string())
        });
        for v in &held {
            if prims.contains_key(*v) {
                continue;
            }
            let Some(k) = by.get(v) else { continue };
            let mut meta = HashMap::new();
            arcs(&specs[*k].2, &mut meta);
            let held = s.add(base, Prim { name: v[up.len()..].to_string(), spec: usd::HELD, meta, ..Default::default() })?;
            prims.insert(v.to_string(), held);
            todo.push(v.to_string())
        }
        let Some(rep) = specs[*i].2.get("primChildren") else { continue };
        let names = f.value(*rep, 0)?.texts();
        for n in names.iter().take(PARTS) {
            let path = format!("{}/{n}", up.trim_end_matches('/'));
            ensure!(path.len() < 4096, "parts lie in one another too deep");
            let Some(k) = by.get(path.as_str()) else { continue };
            if prims.contains_key(&path) {
                continue;
            }
            let m = &specs[*k].2;
            let spec = m.get("specifier").and_then(|r| f.value(*r, 0).ok()).and_then(|v| v.num()).unwrap_or(0.0) as u8;
            let i = s.add(base, Prim { name: n.clone(), ty: text(m, "typeName"), spec: spec.min(2), ..Default::default() })?;
            let mut meta = std::mem::take(&mut s.prims[i].meta);
            arcs(m, &mut meta);
            s.prims[i].meta = meta;
            prims.insert(path.clone(), i);
            todo.push(path)
        }
    }
    for (path, ty, m) in &specs {
        let Some((up, name)) = path.rsplit_once('.').filter(|_| *ty == 1 || *ty == 8) else { continue };
        let Some(p) = prims.get(up) else { continue };
        let num = |k: &str| m.get(k).and_then(|r| f.value(*r, 0).ok()).and_then(|v| v.num());
        let mut x = Prop { ty: text(m, "typeName"), interp: text(m, "interpolation"), size: num("elementSize").map_or(0, |v| v.clamp(1.0, 64.0) as usize), weight: num("weight"), ..Default::default() };
        if let Some(r) = m.get("default") {
            x.val = Some(f.value(*r, 0)?)
        }
        if let Some(r) = m.get("timeSamples").filter(|r| (**r >> 48 & 255) == 46) {
            x.samples = f.samples(*r)?
        }
        for k in ["connectionPaths", "targetPaths"] {
            if let Some(r) = m.get(k) {
                x.targets = f.value(*r, 0)?.texts()
            }
        }
        s.prims[*p].props.insert(name.to_string(), x);
    }
    Ok(s)
}
