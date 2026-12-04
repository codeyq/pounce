//! Objects of AAF as they are stored in a compound file: "AAF Low-Level Container Specification v1.0.1" (AMWA). An object is a storage with a stream
//! `properties`; objects that it owns are storages inside of it, objects that it names are found by their key.
use super::cfb::{Cfb, Content, Entry, Guid, Item, Storage, by_name};
use pn_base::*;
use std::collections::BTreeMap;

/// Objects of a file, and how deep they lie in each other, at most.
const OBJECTS: usize = 400_000;
const DEEP: usize = 64;
/// A value of a property that is no stream of its own.
const VALUE: u64 = 64 << 20;

/// `0d010101-0101-0100-060e-2b3402060101` as it is stored (the first three parts with their low bytes first).
pub(crate) const fn auid(s: &str) -> Guid {
    let b = s.as_bytes();
    let mut v = [0u8; 16];
    let (mut i, mut n) = (0, 0);
    while i < b.len() && n < 32 {
        let d = match b[i] {
            c @ b'0'..=b'9' => c - b'0',
            c @ b'a'..=b'f' => c - b'a' + 10,
            _ => {
                i += 1;
                continue;
            }
        };
        v[n / 2] |= if n % 2 == 0 { d << 4 } else { d };
        n += 1;
        i += 1
    }
    [v[3], v[2], v[1], v[0], v[5], v[4], v[7], v[6], v[8], v[9], v[10], v[11], v[12], v[13], v[14], v[15]]
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Prop {
    Data(Vec<u8>),
    /// A stream: where it is in a file that is read, what it holds in one that is written.
    Stream(usize),
    Put(Content),
    One(Box<Obj>),
    List(Vec<Obj>),
    /// By their keys.
    Set(Vec<(Vec<u8>, Obj)>),
    /// Which path of the table of references, the property that is the key, the key.
    Weak(Path, Vec<u8>),
    WeakList(Path, Vec<Vec<u8>>),
}
/// Where what is named lies: the numbers of the properties from the root on, the last one a set.
pub(crate) type Path = &'static [u16];
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Obj {
    pub class: Guid,
    pub props: BTreeMap<u16, Prop>,
}
impl Obj {
    pub fn new(class: Guid) -> Obj {
        Obj { class, props: BTreeMap::new() }
    }
    pub fn data(&self, pid: u16) -> Option<&[u8]> {
        match self.props.get(&pid) {
            Some(Prop::Data(d)) => Some(d),
            _ => None,
        }
    }
    pub fn one(&self, pid: u16) -> Option<&Obj> {
        match self.props.get(&pid) {
            Some(Prop::One(o)) => Some(o),
            _ => None,
        }
    }
    pub fn list(&self, pid: u16) -> &[Obj] {
        match self.props.get(&pid) {
            Some(Prop::List(v)) => v,
            _ => &[],
        }
    }
    pub fn set(&self, pid: u16) -> &[(Vec<u8>, Obj)] {
        match self.props.get(&pid) {
            Some(Prop::Set(v)) => v,
            _ => &[],
        }
    }
    /// Objects of a list or of a set.
    pub fn all(&self, pid: u16) -> Vec<&Obj> {
        match self.props.get(&pid) {
            Some(Prop::List(v)) => v.iter().collect(),
            Some(Prop::Set(v)) => v.iter().map(|x| &x.1).collect(),
            Some(Prop::One(o)) => vec![o],
            _ => vec![],
        }
    }
    pub fn weak(&self, pid: u16) -> Option<Guid> {
        match self.props.get(&pid) {
            Some(Prop::Weak(_, k)) => k.as_slice().try_into().ok(),
            Some(Prop::Data(d)) => d.as_slice().try_into().ok(),
            _ => None,
        }
    }
    pub fn int(&self, pid: u16) -> Option<i64> {
        let d = self.data(pid)?;
        Some(match d.len() {
            1 => d[0] as i64,
            2 => u16::from_le_bytes(d.try_into().ok()?) as i64,
            4 => i32::from_le_bytes(d.try_into().ok()?) as i64,
            8 => i64::from_le_bytes(d.try_into().ok()?),
            _ => return None,
        })
    }
    /// What is said of a component beside what it is, under a name.
    pub fn tagged(&self, name: &str) -> Option<String> {
        let v = self.list(0x0205).iter().find(|t| t.text(0x5001).as_deref() == Some(name))?;
        Some(utf16(v.indirect(0x5003)?.1))
    }
    pub fn text(&self, pid: u16) -> Option<String> {
        Some(utf16(self.data(pid)?))
    }
    /// Two numbers of 32 bits.
    pub fn ratio(&self, pid: u16) -> Option<(i64, i64)> {
        let d: [u8; 8] = self.data(pid)?.try_into().ok()?;
        Some((i32::from_le_bytes(d[..4].try_into().ok()?) as i64, i32::from_le_bytes(d[4..].try_into().ok()?) as i64))
    }
    pub fn guid(&self, pid: u16) -> Option<Guid> {
        self.data(pid)?.try_into().ok()
    }
    /// A value that says its own type: the type and its bytes.
    pub fn indirect(&self, pid: u16) -> Option<(Guid, &[u8])> {
        let d = self.data(pid)?;
        (d.len() >= 17 && d[0] == b'L').then(|| (d[1..17].try_into().expect("sixteen"), &d[17..]))
    }
    // ---- what is written
    pub fn put(&mut self, pid: u16, d: impl Into<Vec<u8>>) -> &mut Obj {
        self.props.insert(pid, Prop::Data(d.into()));
        self
    }
    pub fn put_text(&mut self, pid: u16, s: &str) -> &mut Obj {
        self.put(pid, words(s))
    }
    pub fn put_prop(&mut self, pid: u16, p: Prop) -> &mut Obj {
        self.props.insert(pid, p);
        self
    }
    pub fn put_ratio(&mut self, pid: u16, n: i64, d: i64) -> &mut Obj {
        self.put(pid, ratio(n, d))
    }
}
pub(crate) fn ratio(n: i64, d: i64) -> Vec<u8> {
    [(n as i32).to_le_bytes(), (d as i32).to_le_bytes()].concat()
}
pub(crate) fn indirect(t: Guid, d: &[u8]) -> Vec<u8> {
    [&[b'L'][..], &t, d].concat()
}
/// UTF-16 with a nought behind it.
pub(crate) fn words(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
pub(crate) fn utf16(d: &[u8]) -> String {
    let v: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&v)
}

// ------------------------------------------------------------------ reading
struct Reader<'c, 'a> {
    c: &'c Cfb<'a>,
    objects: usize,
}
/// Everything below the root but what describes the model (`skip`: numbers of properties of the root).
pub(crate) fn read(c: &Cfb, skip: &[u16]) -> Result<Obj> {
    let mut r = Reader { c, objects: 0 };
    r.object(0, 0, skip)
}
impl Reader<'_, '_> {
    fn object(&mut self, at: usize, deep: usize, skip: &[u16]) -> Result<Obj> {
        self.objects += 1;
        ensure!(self.objects <= OBJECTS, "it holds more than {OBJECTS} objects");
        ensure!(deep <= DEEP, "its objects lie more than {DEEP} deep in each other");
        let names = by_name(self.c, at)?;
        let mut o = Obj::new(self.c.entries[at].clsid);
        let Some(p) = names.get("properties").filter(|i| self.c.entries[**i].kind == 2) else { return Ok(o) };
        let b = self.c.stream(*p, VALUE)?;
        // "L", the version, how many; then the number, the form and the size of each, then their values
        ensure!(b.len() >= 4 && b[0] == b'L', "properties of this byte order are not read");
        let n = u16::from_le_bytes([b[2], b[3]]) as usize;
        let mut v = 4 + 6 * n;
        for i in 0..n {
            let h = b.get(4 + 6 * i..10 + 6 * i).context("properties end before they are all there")?;
            let [pid, form, size] = [0, 2, 4].map(|k| u16::from_le_bytes([h[k], h[k + 1]]));
            let d = b.get(v..v + size as usize).context("properties end before they are all there")?;
            v += size as usize;
            if skip.contains(&pid) {
                continue;
            }
            let dir = |e: &Entry| e.kind == 1;
            let value = match form {
                0x82 => Prop::Data(d.to_vec()),
                // a stream: the byte order, then its name
                0x42 => match names.get(&utf16(d.get(1..).unwrap_or(&[]))).filter(|i| self.c.entries[**i].kind == 2) {
                    Some(i) => Prop::Stream(*i),
                    None => continue,
                },
                0x22 => match names.get(&utf16(d)).filter(|i| dir(&self.c.entries[**i])) {
                    Some(i) => Prop::One(Box::new(self.object(*i, deep + 1, &[])?)),
                    None => continue,
                },
                0x32 | 0x3a => {
                    let name = utf16(d);
                    let Some(ix) = names.get(&format!("{name} index")).filter(|i| self.c.entries[**i].kind == 2) else { continue };
                    let x = self.c.stream(*ix, VALUE)?;
                    let u = |i: usize| x.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                    let count = u(0).context("an index is too short")? as usize;
                    if form == 0x32 {
                        ensure!(x.len() >= 12 + 4 * count, "an index ends before all of it is there");
                        let mut list = vec![];
                        for k in 0..count {
                            let key = u(12 + 4 * k).unwrap_or(0);
                            if let Some(i) = names.get(&format!("{name}{{{key:x}}}")).filter(|i| dir(&self.c.entries[**i])) {
                                list.push(self.object(*i, deep + 1, &[])?)
                            }
                        }
                        Prop::List(list)
                    } else {
                        let size = *x.get(14).context("an index is too short")? as usize;
                        ensure!(matches!(size, 16 | 32) && x.len() >= 15 + count * (8 + size), "an index ends before all of it is there");
                        let mut set = vec![];
                        for k in 0..count {
                            let e = 15 + k * (8 + size);
                            let key = u(e).unwrap_or(0);
                            if let Some(i) = names.get(&format!("{name}{{{key:x}}}")).filter(|i| dir(&self.c.entries[**i])) {
                                set.push((x[e + 8..e + 8 + size].to_vec(), self.object(*i, deep + 1, &[])?))
                            }
                        }
                        Prop::Set(set)
                    }
                }
                // what is named: which path, which key, how long it is, the key
                0x02 => match d.get(5..) {
                    Some(k) if d[4] as usize == k.len() => Prop::Weak(&[], k.to_vec()),
                    _ => continue,
                },
                0x12 | 0x1a => {
                    let Some(ix) = names.get(&format!("{} index", utf16(d))).filter(|i| self.c.entries[**i].kind == 2) else { continue };
                    let x = self.c.stream(*ix, VALUE)?;
                    let size = *x.get(8).context("an index is too short")? as usize;
                    let count = x.get(..4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) as usize;
                    ensure!(matches!(size, 16 | 32) && x.len() >= 9 + count * size, "an index ends before all of it is there");
                    Prop::WeakList(&[], x[9..9 + count * size].chunks(size).map(|c| c.to_vec()).collect())
                }
                // (a form that is not known says nothing)
                _ => continue,
            };
            o.props.insert(pid, value);
        }
        Ok(o)
    }
}

// ------------------------------------------------------------------ writing
/// The paths of weak references, in the order in which they are named.
#[derive(Default)]
pub(crate) struct Table(Vec<Path>);
impl Table {
    fn of(&mut self, p: Path) -> u16 {
        let i = self.0.iter().position(|x| *x == p).unwrap_or_else(|| {
            self.0.push(p);
            self.0.len() - 1
        });
        i as u16
    }
    /// The stream `referenced properties`.
    pub fn bytes(&self) -> Vec<u8> {
        let n: usize = self.0.iter().map(|p| p.len() + 1).sum();
        let mut b = vec![b'L'];
        b.extend((self.0.len() as u16).to_le_bytes());
        b.extend((n as u32).to_le_bytes());
        for p in &self.0 {
            p.iter().chain(&[0]).for_each(|x| b.extend(x.to_le_bytes()))
        }
        b
    }
}
/// Which property of what is named is its key: that of definitions, of classes and types, of packages.
fn key_of(p: Path) -> u16 {
    if p.first() == Some(&1) { 0x0005 } else { 0x1b01 }
}
/// An object as a storage. `name`: what a property is called in the model. `unique`: the number of the property that is the key of what a set holds.
pub(crate) fn storage(o: &Obj, t: &mut Table, name: &dyn Fn(u16) -> String, unique: &dyn Fn(u16) -> u16) -> Result<Storage> {
    let mut s = Storage { clsid: o.class, items: vec![] };
    let (mut heads, mut values) = (vec![], vec![]);
    // (names are at most 31 letters long, with what stands behind them)
    let called = |pid: u16| {
        let n: String = name(pid).chars().filter(char::is_ascii_alphanumeric).take(31 - 10 - 1 - 4).collect();
        format!("{n}-{pid:x}")
    };
    for (pid, p) in &o.props {
        let n = called(*pid);
        let (form, value): (u16, Vec<u8>) = match p {
            Prop::Data(d) => (0x82, d.clone()),
            Prop::Stream(_) => bail!("a stream of another file cannot be written"),
            Prop::Put(c) => {
                s.items.push((n.clone(), Item::Stream(c.clone())));
                (0x42, [&[b'L'][..], &words(&n)].concat())
            }
            Prop::One(x) => {
                s.items.push((n.clone(), Item::Storage(storage(x, t, name, unique)?)));
                (0x22, words(&n))
            }
            Prop::List(v) => {
                let mut ix: Vec<u8> = [v.len() as u32, v.len() as u32, u32::MAX].iter().flat_map(|x| x.to_le_bytes()).collect();
                for (k, x) in v.iter().enumerate() {
                    ix.extend((k as u32).to_le_bytes());
                    s.items.push((format!("{n}{{{k:x}}}"), Item::Storage(storage(x, t, name, unique)?)))
                }
                s.items.push((format!("{n} index"), Item::Stream(Content::Bytes(ix))));
                (0x32, words(&n))
            }
            Prop::Set(v) => {
                // (by their keys, as whoever looks for one expects it)
                let mut all: Vec<&(Vec<u8>, Obj)> = v.iter().collect();
                all.sort_by(|a, b| a.0.cmp(&b.0));
                let size = all.first().map_or(16, |x| x.0.len());
                ensure!(all.iter().all(|x| x.0.len() == size) && all.windows(2).all(|w| w[0].0 != w[1].0), "a set holds one key twice");
                let mut ix: Vec<u8> = [v.len() as u32, v.len() as u32, u32::MAX].iter().flat_map(|x| x.to_le_bytes()).collect();
                ix.extend(unique(*pid).to_le_bytes());
                ix.push(size as u8);
                for (k, (key, x)) in all.into_iter().enumerate() {
                    ix.extend((k as u32).to_le_bytes());
                    ix.extend(1u32.to_le_bytes());
                    ix.extend(key);
                    s.items.push((format!("{n}{{{k:x}}}"), Item::Storage(storage(x, t, name, unique)?)))
                }
                s.items.push((format!("{n} index"), Item::Stream(Content::Bytes(ix))));
                (0x3a, words(&n))
            }
            Prop::Weak(path, key) => {
                let mut d: Vec<u8> = t.of(path).to_le_bytes().to_vec();
                d.extend(key_of(path).to_le_bytes());
                d.push(key.len() as u8);
                d.extend(key);
                (0x02, d)
            }
            Prop::WeakList(path, keys) => {
                let mut ix: Vec<u8> = (keys.len() as u32).to_le_bytes().to_vec();
                ix.extend(t.of(path).to_le_bytes());
                ix.extend(key_of(path).to_le_bytes());
                ix.push(16);
                keys.iter().for_each(|k| ix.extend(k));
                s.items.push((format!("{n} index"), Item::Stream(Content::Bytes(ix))));
                (0x12, words(&n))
            }
        };
        ensure!(value.len() <= u16::MAX as usize, "property {pid:x} is too long: {} bytes", value.len());
        heads.extend([*pid, form, value.len() as u16].iter().flat_map(|x| x.to_le_bytes()));
        values.extend(value)
    }
    let mut b = vec![b'L', 0x20];
    b.extend((o.props.len() as u16).to_le_bytes());
    b.extend(heads);
    b.extend(values);
    s.items.push(("properties".into(), Item::Stream(Content::Bytes(b))));
    Ok(s)
}
