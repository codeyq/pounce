//! Sony's lossless compressed camera RAW, unpacked on all cores. The system's engine unpacks it on one, one photo at a time: 0.5 s for 60 MP. It gets the same file
//! with its sensels as they are and develops the same picture, to the bit (`raw.rs`, tests of it; .
//! After: TIFF Revision 6.0; lossless JPEG: Rec. ITU-T T.81 (09/92), annex H. How four components of a tile lie on the sensor, and by which number such a file says
//! that nothing is compressed, was measured: in the first every neighbour must be like its neighbours, with the second the engine makes the same picture.
use super::{Tiff, lossless};
use pn_base::*;

/// How a file of Sony says what its sensor data are: compressed without loss in tiles; not compressed.
const KIND: (u16, f64, u32) = (28672, 4.0, 0);

/// Where the directory of the sensor data is written down, and where it lies.
fn main(t: &Tiff) -> Option<(usize, usize)> {
    let (root, _) = t.dir(t.u32(4)? as usize)?;
    let e = t.entry(&root, 330).filter(|e| e.count == 1 && e.kind == 4)?;
    Some((e.at, t.u32(e.at)? as usize))
}
/// By the beginning of a file: its sensor data are tiles of lossless JPEG.
pub fn packed(d: &[u8]) -> bool {
    let of = || {
        let t = Tiff::open(d).filter(|t| !t.big)?;
        let (dir, _) = t.dir(main(&t)?.1)?;
        // a mosaic (32803) of lossless JPEG (7), one sample a place
        Some([(262, 32803.0), (259, 7.0), (277, 1.0), (KIND.0, KIND.1)].iter().all(|(tag, n)| t.number(&dir, *tag) == Some(*n)))
    };
    of().unwrap_or(false)
}
/// The whole file anew, without compression, in what `room` gives for so many bytes; None: it is another kind of file, or one that the engine has to read itself.
pub fn unpacked<B: std::ops::DerefMut<Target = [u8]>>(d: &[u8], room: impl FnOnce(usize) -> Result<B>) -> Result<Option<B>> {
    let Some(t) = Tiff::open(d).filter(|_| packed(d)) else { return Ok(None) };
    let Some((main, at)) = main(&t) else { return Ok(None) };
    let Some((dir, _)) = t.dir(at) else { return Ok(None) };
    let n = |tag: u16| t.number(&dir, tag).unwrap_or(-1.0);
    let (w, h, tw, th) = (n(256) as usize, n(257) as usize, n(322) as usize, n(323) as usize);
    let (from, len) = (t.numbers(&dir, 324), t.numbers(&dir, 325));
    let whole = tw > 0 && th > 0 && tw.is_multiple_of(2) && th.is_multiple_of(2) && w.is_multiple_of(tw) && h.is_multiple_of(th);
    if !whole || w == 0 || h == 0 || w * h > 1 << 28 || from.len() != (w / tw) * (h / th) || len.len() != from.len() {
        return Ok(None);
    }
    let tile = |i: usize| -> Option<&[u8]> {
        let a = from[i] as usize;
        d.get(a..a.checked_add(len[i] as usize)?)
    };
    if !(0..from.len()).all(|i| tile(i).is_some_and(|b| four(b, tw / 2, th / 2))) {
        return Ok(None);
    }
    // everything that is said of the photo lies before its sensels
    let head = from.iter().fold(f64::MAX, |a, b| a.min(*b)) as usize;
    let bytes = w * h * 2;
    // the directory anew behind them, without its tiles. (As long as it has to be from the beginning: one that grew by it would be copied, and twice as large as long as the
    // photo is kept.)
    let dir = directory(&t, at, head, bytes).context("its directory")?;
    let place = head + bytes;
    let mut out = room(place + dir.len())?;
    out[..head].copy_from_slice(&d[..head]);
    out[place..].copy_from_slice(&dir);
    let band = w * 2 * th;
    let work = parking_lot::Mutex::new((out[head..place].chunks_mut(band).enumerate().collect::<Vec<_>>(), Ok(())));
    let many = std::thread::available_parallelism().map_or(4, |n| n.get());
    let across = w / tw;
    let one = || loop {
        let Some((r, to)) = ({
            let mut g = work.lock();
            if g.1.is_err() { None } else { g.0.pop() }
        }) else { return };
        for c in 0..across {
            let i = r * across + c;
            match tile(i).context("cut short").and_then(|b| lossless(b, tw * th)) {
                Ok(v) => {
                    for (y, row) in v.chunks_exact(tw * 2).enumerate() {
                        let (a, b) = to[y * 2 * w * 2..][..w * 4].split_at_mut(w * 2);
                        let (a, b) = (&mut a[c * tw * 2..][..tw * 2], &mut b[c * tw * 2..][..tw * 2]);
                        for ((q, a), b) in row.as_chunks::<4>().0.iter().zip(a.as_chunks_mut::<4>().0).zip(b.as_chunks_mut::<4>().0) {
                            let [p, r, s, t] = q.map(u16::to_le_bytes);
                            *a = [p[0], p[1], r[0], r[1]];
                            *b = [s[0], s[1], t[0], t[1]];
                        }
                    }
                }
                Err(e) => {
                    work.lock().1 = Err(e);
                    return;
                }
            }
        }
    };
    std::thread::scope(|s| (0..many.min(h / th)).for_each(|_| drop(s.spawn(one))));
    work.into_inner().1?;
    out[main..main + 4].copy_from_slice(&(place as u32).to_le_bytes());
    Ok(Some(out))
}
/// Does a tile say that it has four components of this size?
fn four(d: &[u8], w: usize, h: usize) -> bool {
    let n = |i: usize| d.get(i..i + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]) as usize);
    // the segments before its picture begins
    let mut at = 2;
    while n(0) == 0xffd8 && n(at) > 0xff00 && n(at) != 0xffda && n(at + 2) >= 2 {
        if n(at) == 0xffc3 {
            return n(at + 5) == h && n(at + 7) == w && d.get(at + 9) == Some(&4);
        }
        at += 2 + n(at + 2);
    }
    false
}
fn directory(t: &Tiff, at: usize, from: usize, len: usize) -> Option<Vec<u8>> {
    let mut v: Vec<u8> = vec![0; 2];
    for i in 0..t.u16(at)? as usize {
        let e: [u8; 12] = t.d.get(at + 2 + i * 12..at + 14 + i * 12)?.try_into().ok()?;
        let tag = u16::from_le_bytes([e[0], e[1]]);
        let new = match tag {
            322..=325 => continue,
            259 => Some(1),
            273 => Some(from as u32),
            279 => Some(len as u32),
            t if t == KIND.0 => Some(KIND.2),
            _ => None,
        };
        v.extend(&e[..8]);
        v.extend(new.map_or([e[8], e[9], e[10], e[11]], u32::to_le_bytes));
    }
    let n = ((v.len() - 2) / 12) as u16;
    v[..2].copy_from_slice(&n.to_le_bytes());
    v.extend([0; 4]);
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::super::tests::made;
    use super::*;
    fn plain(d: &[u8]) -> Result<Option<Vec<u8>>> {
        unpacked(d, |n| Ok(vec![0u8; n]))
    }
    const W: usize = 96;
    const H: usize = 64;
    const T: usize = 32;
    fn sensel(x: usize, y: usize) -> u16 {
        (x * 61 + y * 127 + (x ^ y) * 7) as u16 & 0x3fff
    }
    /// A file like those of the camera: four components of a tile are the four colours of the sensor.
    fn file(kind: u16) -> Vec<u8> {
        let tiles: Vec<Vec<u8>> = (0..(W / T) * (H / T))
            .map(|i| {
                let (c, r) = (i % (W / T) * T, i / (W / T) * T);
                let v: Vec<u16> = (0..T * T / 4).flat_map(|k| [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| sensel(c + k % (T / 2) * 2 + a, r + k / (T / 2) * 2 + b))).collect();
                made::jpeg(&v, (T / 2, T / 2, 4), 14, 1, 0)
            })
            .collect();
        let mut d = b"II\x2a\0\x08\0\0\0".to_vec();
        let entry = |d: &mut Vec<u8>, tag: u16, kind: u16, n: u32, v: u32| {
            d.extend(tag.to_le_bytes());
            d.extend(kind.to_le_bytes());
            d.extend(n.to_le_bytes());
            d.extend(v.to_le_bytes())
        };
        let (n, main) = (tiles.len() as u32, 8 + 2 + 12 + 4);
        d.extend(1u16.to_le_bytes());
        entry(&mut d, 330, 4, 1, main);
        d.extend([0; 4]);
        let lists = main + 2 + 12 * 13 + 4;
        let first = lists + n * 8;
        d.extend(13u16.to_le_bytes());
        for (tag, k, v) in [(256, 3, W as u32), (257, 3, H as u32), (258, 3, 14), (259, 3, 7), (262, 3, 32803), (273, 4, first), (277, 3, 1), (279, 4, 1)] {
            entry(&mut d, tag, k, 1, v)
        }
        entry(&mut d, 322, 3, 1, T as u32);
        entry(&mut d, 323, 3, 1, T as u32);
        entry(&mut d, 324, 4, n, lists);
        entry(&mut d, 325, 4, n, lists + n * 4);
        entry(&mut d, KIND.0, 3, 1, kind as u32);
        d.extend([0; 4]);
        let mut at = first;
        for t in &tiles {
            d.extend(at.to_le_bytes());
            at += t.len() as u32
        }
        tiles.iter().for_each(|t| d.extend((t.len() as u32).to_le_bytes()));
        tiles.iter().for_each(|t| d.extend(t));
        d
    }
    /// Every sensel lies where it was, and the file says that nothing is compressed.
    #[test]
    fn sensels_lie_where_they_were() {
        let out = plain(&file(4)).unwrap().expect("it is such a file");
        let t = Tiff::open(&out).unwrap();
        let (dir, _) = t.dir(main(&t).unwrap().1).unwrap();
        let n = |tag: u16| t.number(&dir, tag);
        assert_eq!((n(259), n(KIND.0), n(322), n(325), n(279)), (Some(1.0), Some(0.0), None, None, Some((W * H * 2) as f64)));
        let from = n(273).unwrap() as usize;
        for (i, b) in out[from..from + W * H * 2].as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(u16::from_le_bytes(*b), sensel(i % W, i / W), "{}, {}", i % W, i / W);
        }
    }
    /// What is none of these files, or is hurt, is the engine's to read: nothing is made up.
    #[test]
    fn others_are_left_alone() {
        assert!(plain(&file(2)).unwrap().is_none() && plain(b"II").unwrap().is_none() && !packed(&file(2)));
        let d = file(4);
        assert!(packed(&d[..400]));
        for n in (1..d.len()).step_by(97) {
            assert!(!matches!(plain(&d[..n]), Ok(Some(_))), "{n} bytes of it");
        }
    }
}
