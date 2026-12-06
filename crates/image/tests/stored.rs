//! The previews that cameras store beside their RAW data are found by their places; files that mean harm lead nowhere.
use pn_image::stored::{Pictures, pictures};

fn of(d: &[u8]) -> Option<Pictures> {
    pictures(d.len() as u64, &mut |at, b| d.get(at as usize..at as usize + b.len()).map(|s| b.copy_from_slice(s)).is_some())
}
/// The marks of a JPEG of this size, and nothing in it.
fn jpeg(w: u16, h: u16, colours: u8) -> Vec<u8> {
    let mut d = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc0, 0, 17, 8];
    d.extend([h.to_be_bytes(), w.to_be_bytes()].concat());
    d.push(colours);
    d.extend([0; 40]);
    d
}
/// A directory whose entries are one number each, and what it leads to.
fn file(entries: &[(u16, u32)], rest: &[u8]) -> Vec<u8> {
    let mut d = b"II\x2a\0\x08\0\0\0".to_vec();
    d.extend((entries.len() as u16).to_le_bytes());
    for (tag, v) in entries {
        d.extend([&tag.to_le_bytes()[..], &4u16.to_le_bytes(), &1u32.to_le_bytes(), &v.to_le_bytes()].concat());
    }
    d.extend([0; 4]);
    d.extend(rest);
    d
}
/// Directories of one preview each, the second one in the chain of the first.
fn two(a: &[u8], b: &[u8], orientation: u32) -> Vec<u8> {
    let first = 8 + 2 + 3 * 12 + 4;
    let second = first + 2 + 2 * 12 + 4;
    let mut d = file(&[(513, second as u32), (514, a.len() as u32), (274, orientation)], &[]);
    let n = d.len();
    d[n - 4..].copy_from_slice(&(first as u32).to_le_bytes());
    d.extend(2u16.to_le_bytes());
    for (tag, v) in [(513u16, (second + a.len()) as u32), (514, b.len() as u32)] {
        d.extend([&tag.to_le_bytes()[..], &4u16.to_le_bytes(), &1u32.to_le_bytes(), &v.to_le_bytes()].concat());
    }
    d.extend([0; 4]);
    d.extend(a);
    d.extend(b);
    d
}
#[test]
fn the_smallest_that_is_large_enough() {
    let (a, b) = (jpeg(1620, 1080, 3), jpeg(6048, 4032, 3));
    let p = of(&two(&b, &a, 6)).unwrap();
    assert_eq!((p.jpegs.len(), p.orientation, p.taken.as_deref()), (2, 6, None));
    assert_eq!([324, 1620, 1621, 9000].map(|s| p.for_side(s).unwrap().w), [1620, 1620, 6048, 6048]);
    // where it says it is
    let f = two(&b, &a, 6);
    assert!(p.jpegs.iter().all(|j| f[j.at as usize..][..3] == [0xff, 0xd8, 0xff]));
    // a thumbnail with borders is another picture
    assert_eq!(of(&two(&jpeg(160, 120, 3), &a, 1)).unwrap().jpegs.len(), 1);
    // a map of grey is none
    assert_eq!(of(&two(&jpeg(2016, 1512, 1), &a, 1)).unwrap().jpegs.len(), 1);
}
#[test]
fn hostile_files_end() {
    assert_eq!(of(b""), None);
    assert_eq!(of(b"FUJIFILMCCD-RAW 0201"), None);
    let base = [two(&jpeg(1620, 1080, 3), &jpeg(6048, 4032, 3), 1), [b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom\0\0\0\x40moov\0\0\0\x38uuid".to_vec(), vec![0; 300]].concat()];
    let mut x = 0x9e3779b97f4a7c15u64;
    for k in 0..40_000 {
        let mut d = base[k % 2].clone();
        for _ in 0..1 + x % 6 {
            x = x.wrapping_mul(0x5851f42d4c957f2d).wrapping_add(0x14057b7ef767814f);
            let i = (x >> 33) as usize % d.len();
            d[i] = (x >> 17) as u8;
        }
        let _ = of(&d);
        let _ = of(&d[..(x >> 40) as usize % d.len()]);
    }
}
