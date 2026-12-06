//! How caption data lies in a movie: in the user data of pictures (ATSC A/53: "GA94", type 3; a SEI message of H.264 and HEVC, behind the header of a picture
//! of MPEG-2) and in ancillary packets (caption distribution packets of SMPTE ST 334-2).
use crate::stream::Triplet;

/// What codes the pictures.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Coding {
    H264,
    Hevc,
    Mpeg2,
}
/// User data of ATSC: who says it, what it is, the data and what ends it.
fn a53(v: &[Triplet]) -> Vec<u8> {
    let mut d = b"GA94".to_vec();
    // a reserved bit, caption data are to be used, a zero, how many; the byte behind is reserved
    d.extend([0x03, 0xc0 | (v.len() as u8 & 31), 0xff]);
    v.iter().for_each(|t| d.extend(t));
    d.push(0xff);
    d
}
/// The triplets of user data from its identifier on; None: it is something else.
fn of_a53(d: &[u8]) -> Option<Vec<Triplet>> {
    let d = d.strip_prefix(b"GA94\x03")?;
    let n = (d.first()? & 31) as usize;
    (d[0] & 0x40 != 0).then_some(())?;
    Some(d.get(2..)?.as_chunks::<3>().0.iter().take(n).copied().collect())
}
/// The country and the provider in front of it (Rec. ITU-T T.35: the United States; ATSC).
const T35: [u8; 3] = [0xb5, 0x00, 0x31];

/// A SEI unit with one message, without its length.
fn sei(coding: Coding, payload: &[u8]) -> Vec<u8> {
    // user_data_registered_itu_t_t35
    let mut raw = vec![4u8];
    raw.extend(std::iter::repeat_n(0xff, payload.len() / 255));
    raw.push((payload.len() % 255) as u8);
    raw.extend(payload);
    raw.push(0x80);
    let mut out = if coding == Coding::Hevc { vec![39 << 1, 1] } else { vec![6] };
    escape(&raw, &mut out);
    out
}
/// Two zeros are never followed by a byte of 3 or less.
fn escape(raw: &[u8], out: &mut Vec<u8>) {
    let mut zeros = 0;
    for b in raw {
        if zeros >= 2 && *b <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if *b == 0 { zeros + 1 } else { 0 };
        out.push(*b);
    }
}
fn plain(d: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::with_capacity(d.len()), 0);
    for b in d {
        if zeros >= 2 && *b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if *b == 0 { zeros + 1 } else { 0 };
        out.push(*b);
    }
    out
}
/// The messages of a SEI unit: kind and data.
fn messages(unit: &[u8], coding: Coding) -> Vec<(usize, Vec<u8>)> {
    let d = plain(unit.get(if coding == Coding::Hevc { 2.. } else { 1.. }).unwrap_or(&[]));
    let (mut at, mut out) = (0, vec![]);
    while at + 2 <= d.len() && !(d[at] == 0x80 && at + 1 == d.len()) {
        let mut number = || {
            let mut n = 0;
            while d.get(at) == Some(&0xff) {
                n += 255;
                at += 1;
            }
            at += 1;
            n + d.get(at - 1).map_or(0, |b| *b as usize)
        };
        let (kind, size) = (number(), number());
        let Some(x) = d.get(at..at + size) else { break };
        out.push((kind, x.to_vec()));
        at += size;
    }
    out
}
fn is_sei(unit: &[u8], coding: Coding) -> bool {
    match coding {
        Coding::Hevc => unit.first().is_some_and(|b| b >> 1 & 63 == 39),
        _ => unit.first().is_some_and(|b| b & 31 == 6),
    }
}
/// A unit that is a picture, or a part of one.
fn is_picture(unit: &[u8], coding: Coding) -> bool {
    match coding {
        Coding::Hevc => unit.first().is_some_and(|b| b >> 1 & 63 < 32),
        _ => unit.first().is_some_and(|b| (1..=5).contains(&(b & 31))),
    }
}
/// Units behind lengths of so many bytes. None: the lengths do not add up.
fn units(d: &[u8], len: usize) -> Option<Vec<&[u8]>> {
    let (mut at, mut out) = (0, vec![]);
    while at < d.len() {
        let n = d.get(at..at + len)?.iter().fold(0usize, |v, b| v << 8 | *b as usize);
        out.push(d.get(at + len..(at + len).checked_add(n)?)?);
        at += len + n;
    }
    Some(out)
}
/// Where start codes (00 00 01) are.
fn starts(d: &[u8]) -> Vec<usize> {
    let mut v = vec![];
    let mut i = 0;
    while i + 3 <= d.len() {
        match d[i + 2] {
            0 => i += 1,
            1 if d[i] == 0 && d[i + 1] == 0 => {
                v.push(i);
                i += 3
            }
            _ => i += 3,
        }
    }
    v
}
/// A picture as it lies in a MOV or MP4 (units behind lengths of four bytes; MPEG-2 as it is) with the captions of its frame. What it had of such is gone:
/// a frame has one set of captions.
pub fn into_picture(coding: Coding, d: &[u8], v: &[Triplet]) -> Option<Vec<u8>> {
    if coding == Coding::Mpeg2 {
        return into_mpeg2(d, v);
    }
    let payload = [&T35[..], &a53(v)].concat();
    let new = sei(coding, &payload);
    let mut out = Vec::with_capacity(d.len() + new.len() + 4);
    let mut put = |u: &[u8]| {
        out.extend((u.len() as u32).to_be_bytes());
        out.extend(u)
    };
    let mut done = false;
    for u in units(d, 4)? {
        if is_picture(u, coding) && !std::mem::replace(&mut done, true) {
            put(&new);
        }
        if is_sei(u, coding) && u.len() < 1 << 16 {
            let m = messages(u, coding);
            if m.iter().any(captions) {
                // (the other messages of the unit stay)
                m.iter().filter(|m| !captions(m)).for_each(|(kind, x)| put(&again(coding, *kind, x)));
                continue;
            }
        }
        put(u);
    }
    done.then_some(out)
}
fn captions(m: &(usize, Vec<u8>)) -> bool {
    m.0 == 4 && m.1.strip_prefix(&T35[..]).is_some_and(|d| d.starts_with(b"GA94\x03"))
}
fn again(coding: Coding, kind: usize, x: &[u8]) -> Vec<u8> {
    let mut raw = vec![0xff; kind / 255];
    raw.push((kind % 255) as u8);
    raw.extend(std::iter::repeat_n(0xff, x.len() / 255));
    raw.push((x.len() % 255) as u8);
    raw.extend(x);
    raw.push(0x80);
    let mut out = if coding == Coding::Hevc { vec![39 << 1, 1] } else { vec![6] };
    escape(&raw, &mut out);
    out
}
/// User data stand behind the header of the picture and its extensions, in front of the first slice (ISO/IEC 13818-2 6.2.2.2).
fn into_mpeg2(d: &[u8], v: &[Triplet]) -> Option<Vec<u8>> {
    let mut s = starts(d);
    s.push(d.len());
    let code = |i: usize| d.get(s[i] + 3).copied();
    let slice = (0..s.len() - 1).find(|i| matches!(code(*i), Some(0x01..=0xaf)))?;
    (0..slice).rfind(|i| code(*i) == Some(0))?;
    let mut out = Vec::with_capacity(d.len() + 128);
    out.extend(&d[..s[0]]);
    for i in 0..s.len() - 1 {
        if i == slice {
            out.extend([0, 0, 1, 0xb2]);
            out.extend(a53(v));
        }
        let part = &d[s[i]..s[i + 1]];
        if part.get(3) == Some(&0xb2) && part[4..].starts_with(b"GA94\x03") {
            continue;
        }
        out.extend(part);
    }
    Some(out)
}
/// The captions of a picture. `len`: bytes of the lengths of its units; 0: start codes. (The head of a picture will do: they stand in front of its first slice.)
pub fn of_picture(coding: Coding, d: &[u8], len: usize) -> Vec<Triplet> {
    if coding == Coding::Mpeg2 || len == 0 {
        let mut s = starts(d);
        s.push(d.len());
        let mut out = vec![];
        for w in s.windows(2) {
            let u = &d[w[0] + 3..w[1]];
            match coding {
                Coding::Mpeg2 => match u.first() {
                    Some(0x01..=0xaf) => break,
                    Some(0xb2) => out.extend(of_a53(&u[1..]).unwrap_or_default()),
                    _ => {}
                },
                _ if is_picture(u, coding) => break,
                _ => out.extend(of_sei(u, coding)),
            }
        }
        return out;
    }
    let (mut at, mut out) = (0, vec![]);
    while let Some(h) = d.get(at..at + len) {
        let n = h.iter().fold(0usize, |v, b| v << 8 | *b as usize);
        let u = &d[at + len..(at + len).saturating_add(n).min(d.len())];
        if is_picture(u, coding) {
            break;
        }
        out.extend(of_sei(u, coding));
        at = (at + len).saturating_add(n);
    }
    out
}
fn of_sei(u: &[u8], coding: Coding) -> Vec<Triplet> {
    if !is_sei(u, coding) {
        return vec![];
    }
    messages(u, coding).into_iter().filter(|m| m.0 == 4).filter_map(|m| of_a53(m.1.strip_prefix(&T35[..])?)).flatten().collect()
}

// ------------------------------------------------------------------ ancillary data
/// A caption distribution packet (SMPTE ST 334-2): its header, the data, the number again and the sum. None: a rate that it has no code for.
pub fn cdp(v: &[Triplet], fps: u32, ntsc: bool, number: u16) -> Option<Vec<u8>> {
    let rate = match (fps, ntsc) {
        (24, true) => 1u8,
        (24, false) => 2,
        (25, false) => 3,
        (30, true) => 4,
        (30, false) => 5,
        (50, false) => 6,
        (60, true) => 7,
        (60, false) => 8,
        _ => return None,
    };
    // (flags: no time code, caption data, no list of services, captions are active, one that is reserved)
    let mut d = vec![0x96, 0x69, 0, rate << 4 | 0x0f, 0x43];
    d.extend(number.to_be_bytes());
    d.extend([0x72, 0xe0 | (v.len() as u8 & 31)]);
    v.iter().for_each(|t| d.extend(t));
    d.push(0x74);
    d.extend(number.to_be_bytes());
    d.push(0);
    d[2] = d.len() as u8;
    // all bytes together are 0 (mod 256)
    let sum = d.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    d.pop();
    d.push(sum.wrapping_neg());
    Some(d)
}
/// The triplets of a caption distribution packet.
pub fn of_cdp(d: &[u8]) -> Vec<Triplet> {
    let mut out = vec![];
    if d.len() < 7 || d[..2] != [0x96, 0x69] {
        return out;
    }
    let end = (d[2] as usize).min(d.len());
    let mut p = 7;
    while p + 2 <= end {
        match d[p] {
            0x71 => p += 5,
            0x72 => {
                let n = (d[p + 1] & 31) as usize;
                out.extend(d.get(p + 2..(p + 2 + n * 3).min(d.len())).unwrap_or(&[]).as_chunks::<3>().0);
                p += 2 + n * 3;
            }
            0x73 => p += 2 + (d[p + 1] & 15) as usize * 7,
            _ => break,
        }
    }
    out
}
/// Ancillary packets of a frame in MXF (SMPTE ST 436): how many, and of each its line, how it lies and what it says: (DID, SDID, data).
pub fn anc(packets: &[(u16, u8, u8, &[u8])]) -> Vec<u8> {
    let mut o = (packets.len() as u16).to_be_bytes().to_vec();
    for (line, did, sdid, d) in packets {
        let body = [&[*did, *sdid, d.len() as u8][..], d].concat();
        o.extend(line.to_be_bytes());
        // a frame in the vertical ancillary space, luma in samples of eight bits; so many samples, then so many bytes of one byte
        o.extend([1, 4]);
        o.extend((body.len() as u16).to_be_bytes());
        let padded = body.len().next_multiple_of(4);
        o.extend((padded as u32).to_be_bytes());
        o.extend(1u32.to_be_bytes());
        o.extend(&body);
        o.resize(o.len() + padded - body.len(), 0);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{DATA, START, triplet};
    /// Triplets with many zeros, which must not look like the beginning of a unit.
    fn data(seed: u32) -> Vec<Triplet> {
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if x & 0x300 == 0 { (x >> 16) as u8 & 3 } else if x & 0x400 == 0 { 0 } else { (x >> 16) as u8 }
        };
        (0..20).map(|i| triplet(if i == 0 { START } else { DATA }, next() & 1 == 0, [next(), next()])).collect()
    }
    fn unit(head: &[u8], n: usize) -> Vec<u8> {
        [&((head.len() + n) as u32).to_be_bytes()[..], head, &vec![0xaa; n]].concat()
    }
    #[test]
    fn user_data_comes_back_and_hides_no_start_code() {
        for seed in 0..400 {
            let v = data(seed);
            for coding in [Coding::H264, Coding::Hevc] {
                // parameter sets, a SEI of something else, two slices
                let (sets, other, slice): (&[u8], &[u8], &[u8]) = if coding == Coding::Hevc { (&[0x42, 1], &[0x4e, 1, 137, 1, 7, 0x80], &[0x26, 1]) } else { (&[0x67], &[0x06, 137, 1, 7, 0x80], &[0x65]) };
                let d = [unit(sets, 9), unit(other, 0), unit(slice, 40), unit(slice, 30)].concat();
                let q = into_picture(coding, &d, &v).unwrap();
                assert_eq!(of_picture(coding, &q, 4), v, "{seed}");
                let u = units(&q, 4).unwrap();
                assert_eq!(u.len(), 5);
                // in front of the first slice, behind what was there
                assert_eq!((u[1], u[3]), (other, units(&unit(slice, 40), 4).unwrap()[0]));
                assert!(u[2].windows(3).all(|w| !(w[0] == 0 && w[1] == 0 && w[2] < 3)), "a start code in {:x?}", u[2]);
                // other captions take the place of these
                let w = data(seed + 1000);
                let r = into_picture(coding, &q, &w).unwrap();
                assert_eq!((of_picture(coding, &r, 4), r.len().abs_diff(q.len()) < 12), (w, true));
                // start codes instead of lengths, and cut anywhere: less, never a panic
                let b: Vec<u8> = u.iter().flat_map(|u| [&[0, 0, 1][..], u].concat()).collect();
                assert_eq!(of_picture(coding, &b, 0), v);
                for n in (0..q.len()).step_by(7) {
                    of_picture(coding, &q[..n], 4);
                    of_picture(coding, &b[..n.min(b.len())], 0);
                    into_picture(coding, &q[..n], &v);
                }
            }
            // MPEG-2: a picture header, its extension, two slices
            let d = [&[0, 0, 1, 0, 0x11, 0x22][..], &[0, 0, 1, 0xb5, 0x8f], &[0, 0, 1, 1, 9, 9, 9], &[0, 0, 1, 2, 8, 8]].concat();
            let q = into_picture(Coding::Mpeg2, &d, &v).unwrap();
            assert_eq!(&q[..15], [&d[..11], &[0, 0, 1, 0xb2]].concat());
            assert_eq!(of_picture(Coding::Mpeg2, &q, 0).first(), v.first());
        }
        assert!(into_picture(Coding::H264, &[0, 0, 0, 9, 1], &[]).is_none() && into_picture(Coding::Mpeg2, &[0, 0, 1, 1], &[]).is_none());
    }
    /// What another program said beside captions in one unit stays, to the letter.
    #[test]
    fn other_messages_stay() {
        for coding in [Coding::H264, Coding::Hevc] {
            let theirs = [&T35[..], &a53(&data(3))].concat();
            let note = [7u8, 0, 0, 1, 0, 0, 0, 3, 9];
            let mut both = vec![];
            let mut raw = vec![5u8, note.len() as u8];
            raw.extend(note);
            raw.extend([4, theirs.len() as u8]);
            raw.extend(&theirs);
            raw.push(0x80);
            both.extend(if coding == Coding::Hevc { &[39 << 1, 1][..] } else { &[6][..] });
            escape(&raw, &mut both);
            let slice: &[u8] = if coding == Coding::Hevc { &[0x26, 1] } else { &[0x65] };
            let d = [unit(&both, 0), unit(slice, 20)].concat();
            let q = into_picture(coding, &d, &data(4)).unwrap();
            let u = units(&q, 4).unwrap();
            assert_eq!(u.iter().filter(|u| is_sei(u, coding)).flat_map(|u| messages(u, coding)).filter(|m| m.0 == 5).collect::<Vec<_>>(), [(5, note.to_vec())]);
            assert!(u.iter().all(|u| u.windows(3).all(|w| !(w[0] == 0 && w[1] == 0 && w[2] < 3))), "{u:x?}");
            assert_eq!(of_picture(coding, &q, 4), data(4));
        }
    }
    #[test]
    fn distribution_packets() {
        for (n, v) in [(0u16, data(1)), (0xffff, data(2))] {
            let d = cdp(&v, 30, true, n).unwrap();
            assert_eq!((d.iter().fold(0u8, |a, b| a.wrapping_add(*b)), d[2] as usize, d[3], of_cdp(&d)), (0, d.len(), 0x4f, v));
            for k in 0..d.len() {
                of_cdp(&d[..k]);
            }
        }
        assert!(cdp(&[], 48, false, 0).is_none());
    }
}
