//! What recordings of cameras have and no encoder here writes .
mod common;
use common::write::{Bits, Kind, unit};
use pn_avc::*;

const W: usize = 64;
const H: usize = 64;
fn units(d: &[u8]) -> Vec<&[u8]> {
    let at: Vec<usize> = (3..d.len()).filter(|i| d[i - 3..*i] == [0, 0, 1]).collect();
    at.iter().enumerate().map(|(k, a)| &d[*a..at.get(k + 1).map_or(d.len(), |n| n - 4)]).collect()
}
fn kind() -> Kind {
    Kind { w: W, h: H, bits: 10, chroma: 422, cabac: false, apart: true, top_first: true }
}
fn code(p: usize, x: usize, y: usize) -> u32 {
    (x * 13 + y / 2 * 31 + p * 7 + y % 2 * 400) as u32 % 1000 + 10
}
/// Luma of a picture, by lines.
fn luma(write: impl FnOnce(&mut Planes)) -> Vec<Vec<u16>> {
    let (mut y, mut c) = (vec![0u8; W * H * 2], vec![0u8; W * H * 2]);
    write(&mut Planes { width: W as u32, height: H as u32, luma: &mut y, luma_stride: W * 2, chroma: &mut c, chroma_stride: W * 2 });
    y.chunks(W * 2).map(|l| l.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) >> 6).collect()).collect()
}
/// A field of P of which every macroblock is that of the field before it.
fn the_same_again(low: bool) -> Vec<u8> {
    let mut s = Bits::default();
    // (no other number of references, no other order, nothing about what is kept; without the filter)
    s.ue(0).ue(5).ue(0).u(4, 0).u(1, 1).u(1, low as u32).u(4, low as u32).u(1, 0).u(1, 0).u(1, 0).se(0).ue(1).ue((W / 16 * H / 32) as u32);
    unit(0x41, &s.close())
}
/// The groups of XAVC Long and AVC-LongG begin with a field that stands alone and one that needs it: nothing else is needed, and nothing lacks.
#[test]
fn a_second_field_that_needs_the_first_one_alone() {
    let d = kind().picture(0, |_| false, code);
    let first: Vec<&[u8]> = units(&d).into_iter().filter(|u| u[0] & 31 != 1).collect();
    let second = the_same_again(true);
    let mut s = Stream::new(Sets::default());
    let p = s.decode(&[&first[..], &[&second[4..]]].concat(), (W as u32, H as u32), 1).unwrap();
    assert!(p.report.exact(), "{:?}", p.report);
    let l = luma(|o| p.write(o).unwrap());
    for y in 0..H {
        assert_eq!(l[y], (0..W).map(|x| code(0, x, y / 2 * 2) as u16).collect::<Vec<_>>(), "line {y}");
    }
    // begun with two fields that need others: that is said, until a picture stands alone
    let mut s = Stream::new(Sets::default());
    s.decode(&first, (W as u32, H as u32), 1).unwrap();
    s.reset();
    let (a, b) = (the_same_again(false), the_same_again(true));
    assert!(s.decode(&[&a[4..], &b[4..]], (W as u32, H as u32), 1).is_ok_and(|p| p.report.lacking));
    assert!(s.decode(&[&first[..], &[&second[4..]]].concat(), (W as u32, H as u32), 1).is_ok_and(|p| p.report.exact()));
}
/// AVC-Intra has pictures of a fixed size: what some encoders fill them with behind the last slice is not nought. The slice has its end, and is whole.
#[test]
fn what_fills_a_picture_is_no_damage() {
    let d = kind().picture(0, |_| false, code);
    let mut all: Vec<Vec<u8>> = units(&d).into_iter().map(<[u8]>::to_vec).collect();
    let report = |all: &[Vec<u8>]| {
        let nals: Vec<&[u8]> = all.iter().map(Vec::as_slice).collect();
        let mut sets = Sets::default();
        sets.take(&nals).unwrap();
        let mut r = Report::default();
        let l = luma(|o| r = sets.decode(&nals, o, 1).unwrap());
        (r, l)
    };
    let whole = report(&all);
    assert!(whole.0.exact());
    all.last_mut().unwrap().extend([0, 0, 0x8c, 0x7b, 0x8f, 0x93, 0x91, 0x7b]);
    assert_eq!(report(&all), whole);
    // an end that is none is told
    let n = all.last().unwrap().len();
    all.last_mut().unwrap()[n - 9] = 0x13;
    assert_eq!(report(&all).0.damaged, 1);
}
