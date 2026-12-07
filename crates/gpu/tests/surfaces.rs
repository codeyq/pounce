//! Surfaces of pictures that were let go of are given back at once. A program of its own: what another test holds meanwhile would be counted as well.
use pn_gpu::*;

/// A decoder that is read fast lets go of gigabytes in a second (0.5.0: a cache of textures held on to all of them for one or two, beside the frames that were meant to be
/// kept). Nothing has to look for them, and no time has to pass.
#[test]
fn surfaces_are_given_back_at_once() {
    let picture = || PixelBuffer::new(1920, 1080, fourcc(b"x420")).unwrap().freeze();
    // (what the first one takes for good)
    autorelease(|| drop(picture().texture(0, fmt::R16).unwrap()));
    let start = gpu().allocated();
    for round in 0..4 {
        autorelease(|| {
            let v: Vec<Tex> = (0..24).map(|_| picture().texture(0, fmt::R16).unwrap()).collect();
            let full = gpu().allocated();
            assert!(full > start + (80 << 20), "{} MB", full.saturating_sub(start) >> 20);
            drop(v);
        });
        let left = gpu().allocated().saturating_sub(start);
        assert!(left <= 8 << 20, "round {round}: {} MB are still held", left >> 20);
    }
}
