//! MXF files as small as a reader takes them (SMPTE ST 377-1), written as cameras and programs of others do and no encoder here does.
#![allow(dead_code)]
/// A set, a partition, an element: key and value.
pub fn klv(key: &str, v: &[u8]) -> Vec<u8> {
    let k: Vec<u8> = (0..key.len() / 2).map(|i| u8::from_str_radix(&key[i * 2..i * 2 + 2], 16).unwrap()).collect();
    [&k[..], &[0x83], &(v.len() as u32).to_be_bytes()[1..], v].concat()
}
pub fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect()
}
pub fn ratio(a: u32, b: u32) -> Vec<u8> {
    [a.to_be_bytes(), b.to_be_bytes()].concat()
}
/// Field by field: local tag and value.
pub type Tags = Vec<(u16, Vec<u8>)>;
fn id(n: u8) -> Vec<u8> {
    vec![0xa0, n, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
}
fn set(kind: u8, n: u8, tags: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut v = [&[0x3c, 0x0a, 0, 16][..], &id(n)].concat();
    for (t, b) in tags {
        v.extend([&t.to_be_bytes()[..], &(b.len() as u16).to_be_bytes(), b].concat());
    }
    klv(&format!("060e2b34025301010d0101010101{kind:02x}00"), &v)
}
fn refs(n: &[u8]) -> Vec<u8> {
    [&(n.len() as u32).to_be_bytes()[..], &16u32.to_be_bytes(), &n.iter().flat_map(|n| id(*n)).collect::<Vec<_>>()].concat()
}
/// A track of the file.
pub struct T {
    /// The data definition, as a label.
    pub what: &'static str,
    pub number: u32,
    /// 0x28 CDCI, 0x51 MPEG, 0x48 wave.
    pub kind: u8,
    pub descriptor: Tags,
}
pub const PICTURE: &str = "060e2b34040101010103020201000000";
pub const SOUND: &str = "060e2b34040101010103020202000000";
pub fn picture(number: u32, container: &str, coding: &str, (w, h): (u32, u32), more: Tags) -> T {
    let kind = if coding.contains("04010202010") { 0x51 } else { 0x28 };
    let descriptor = [vec![(0x3004, hex(container)), (0x3201, hex(coding)), (0x3203, w.to_be_bytes().to_vec()), (0x3202, h.to_be_bytes().to_vec())], more].concat();
    T { what: PICTURE, number, kind, descriptor }
}
/// An index segment of pictures: (temporal offset, flags, where in the essence) of each.
pub fn index(start: i64, duration: i64, entries: &[(i8, u8, u64)]) -> Vec<u8> {
    let mut v = [&[0x3c, 0x0a, 0, 16][..], &id(99), &[0x3f, 0x0b, 0, 8], &ratio(25, 1), &[0x3f, 0x0c, 0, 8], &start.to_be_bytes(), &[0x3f, 0x0d, 0, 8], &duration.to_be_bytes(), &[0x3f, 6, 0, 4, 0, 0, 0, 2, 0x3f, 7, 0, 4, 0, 0, 0, 1]].concat();
    let e: Vec<u8> = entries.iter().flat_map(|(t, f, at)| [&[*t as u8, 0, *f][..], &at.to_be_bytes()].concat()).collect();
    v.extend([&[0x3f, 0x0a][..], &(e.len() as u16 + 8).to_be_bytes(), &(entries.len() as u32).to_be_bytes(), &11u32.to_be_bytes(), &e].concat());
    klv("060e2b34025301010d01020101100100", &v)
}
fn partition(kind: u8, at: u64, before: u64, footer: u64, body: u32) -> Vec<u8> {
    let v = [&[0, 1, 0, 3, 0, 0, 0, 1][..], &at.to_be_bytes(), &before.to_be_bytes(), &footer.to_be_bytes(), &[0; 8], &[0; 8], &[0; 4], &[0; 8], &body.to_be_bytes(), &[6, 14, 0x2b, 0x34, 4, 1, 1, 1, 0x0d, 1, 2, 1, 1, 1, 1, 0], &[0, 0, 0, 0, 0, 0, 0, 16]].concat();
    klv(&format!("060e2b34020501010d01020101{kind:02x}0400"), &v)
}
/// A file of `units` edit units at 25 a second. `dark`: what lies among the header metadata and is nobody's; `essence`: elements, one after the other.
pub fn file(tracks: &[T], units: i64, dark: &[u8], essence: &[u8], indexes: &[Vec<u8>]) -> Vec<u8> {
    let (clip, own) = ([1u8; 32].to_vec(), [2u8; 32].to_vec());
    let mut sets = dark.to_vec();
    let n = tracks.len() as u8;
    for (package, umid, from) in [(0x36u8, &clip, 10u8), (0x37, &own, 50)] {
        let mut t = vec![(0x4401, umid.clone()), (0x4403, refs(&(0..n).map(|i| from + 1 + 4 * i).collect::<Vec<_>>()))];
        if package == 0x37 {
            t.push((0x4701, id(200)));
        }
        sets.extend(set(package, from, &t));
        for (i, x) in tracks.iter().enumerate() {
            let k = from + 1 + 4 * i as u8;
            let number = if package == 0x37 { x.number } else { 0 };
            let source = if package == 0x36 { own.clone() } else { vec![0; 32] };
            sets.extend(set(0x3b, k, &[(0x4801, (i as u32 + 2).to_be_bytes().to_vec()), (0x4804, number.to_be_bytes().to_vec()), (0x4b01, ratio(25, 1)), (0x4b02, vec![0; 8]), (0x4803, id(k + 1))]));
            sets.extend(set(0x0f, k + 1, &[(0x0201, hex(x.what)), (0x0202, units.to_be_bytes().to_vec()), (0x1001, refs(&[k + 2]))]));
            sets.extend(set(0x11, k + 2, &[(0x0201, hex(x.what)), (0x0202, units.to_be_bytes().to_vec()), (0x1201, vec![0; 8]), (0x1101, source), (0x1102, (i as u32 + 2).to_be_bytes().to_vec())]));
        }
    }
    sets.extend(set(0x44, 200, &[(0x3001, ratio(25, 1)), (0x3f01, refs(&(0..n).map(|i| 201 + i).collect::<Vec<_>>()))]));
    for (i, x) in tracks.iter().enumerate() {
        sets.extend(set(x.kind, 201 + i as u8, &[vec![(0x3006, (i as u32 + 2).to_be_bytes().to_vec()), (0x3001, ratio(25, 1))], x.descriptor.clone()].concat()));
    }
    sets.extend(set(0x23, 250, &[(0x2701, own), (0x3f07, 1u32.to_be_bytes().to_vec()), (0x3f06, 2u32.to_be_bytes().to_vec())]));
    let body = (partition(2, 0, 0, 0, 0).len() + sets.len()) as u64;
    let footer = body + (partition(3, 0, 0, 0, 1).len() + essence.len()) as u64;
    [partition(2, 0, 0, footer, 0), sets, partition(3, body, 0, footer, 1), essence.to_vec(), partition(4, footer, body, footer, 0), indexes.concat()].concat()
}
/// An element of pictures or sound, by its number.
pub fn element(number: u32, d: &[u8]) -> Vec<u8> {
    klv(&format!("060e2b34010201010d010301{number:08x}"), d)
}
