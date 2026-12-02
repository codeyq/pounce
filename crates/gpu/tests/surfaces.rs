//! Surfaces of pictures that were let go of are given back whenever the cache of textures is looked through. A program of its own: what another test lets go of meanwhile would give them back as well.
use pn_gpu::*;
use std::time::{Duration, Instant};

/// The thread that gives memory back may look at any moment, also right after a decoder has let go of its last pictures: what is too young to be given back then is
/// looked for again, and given back without anybody using the GPU.
#[test]
fn surfaces_that_are_too_young_are_looked_at_again() {
    gpu().trim(0.0);
    let start = gpu().allocated();
    autorelease(|| {
        let v: Vec<Tex> = (0..24).map(|_| PixelBuffer::new(1920, 1080, fourcc(b"x420")).unwrap().freeze().texture(0, fmt::R16).unwrap()).collect();
        let full = gpu().allocated();
        assert!(full > start + (80 << 20), "{} MB", (full - start) >> 20);
        drop(v);
    });
    let (t0, down) = (Instant::now(), || gpu().allocated() <= start + (8 << 20));
    for ms in [0, 300, 600, 900] {
        std::thread::sleep(Duration::from_millis(ms).saturating_sub(t0.elapsed()));
        assert!(gpu().trim(IDLE) || down(), "there is something to look at again");
    }
    while !down() && t0.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(20))
    }
    let left = gpu().allocated().saturating_sub(start);
    assert!(left <= 8 << 20, "{} MB are still held after {:?}", left >> 20, t0.elapsed());
    // and nobody goes on looking
    while gpu().trim(IDLE) {
        assert!(t0.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(100))
    }
}
