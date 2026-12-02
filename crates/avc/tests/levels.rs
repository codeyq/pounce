//! What the level of a stream bounds (Rec. ITU-T H.264, A.3.1): a stream that asks for more pictures than any level keeps says that pictures are lacking, where it needs
//! them; one that its level has room for says nothing.
mod common;
use common::write::{Bits, unit};
use common::*;
use pn_avc::*;

/// Parameter sets of 8 bits 4:2:0 in frames, with so many references, numbers may be left out.
fn sets(w: u32, h: u32, level: u32, refs: u32) -> Vec<u8> {
    let mut sps = Bits::default();
    sps.u(8, 77).u(8, 0).u(8, level).ue(0).ue(4).ue(2).ue(refs).u(1, 1).ue(w / 16 - 1).ue(h / 16 - 1).u(1, 1).u(1, 1).u(1, 0).u(1, 0);
    let mut pps = Bits::default();
    pps.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).se(0).se(0).se(0).u(3, 0);
    [unit(0x67, &sps.close()), unit(0x68, &pps.close())].concat()
}
fn idr() -> Vec<u8> {
    let mut s = Bits::default();
    s.ue(0).ue(7).ue(0).u(8, 0).ue(0).u(2, 0).se(0).ue(25);
    unit(0x65, &s.close())
}
fn p(num: u32, all: u32) -> Vec<u8> {
    let mut s = Bits::default();
    s.ue(0).ue(5).ue(0).u(8, num).u(1, 0).u(1, 0).u(1, 0).se(0).ue(all);
    unit(0x41, &s.close())
}
#[test]
fn pictures_that_no_level_keeps_are_said() {
    // (6.2 keeps five of the largest pictures, sixteen of small ones)
    for (w, h, level, refs, said) in [(8192u32, 4352u32, 62, 16, true), (1920, 1088, 62, 16, false), (640, 352, 10, 16, false)] {
        let mut s = Stream::new(Sets::default());
        s.decode(&units(&[sets(w, h, level, refs), idr()].concat()), (w, h), 4).expect("a picture");
        // (one number that was left out, then so many that nothing of it is there any more)
        let one = s.decode(&units(&p(2, w * h / 256)), (w, h), 4).expect("a picture").report;
        let far = s.decode(&units(&p(40, w * h / 256)), (w, h), 4).expect("a picture").report;
        assert_eq!((one.lacking, far.lacking), (false, said), "{w} by {h}: {one:?} {far:?}");
        assert!(s.bytes() as u64 <= 17 * (w as u64 * h as u64 * 3 + 200 * (w as u64 * h as u64 / 256)), "{} MB", s.bytes() >> 20);
    }
}
