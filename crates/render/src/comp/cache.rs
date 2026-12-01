//! Pictures of values that do not change: kept under what they are, with the decoded frames they were made of (the same moment of the same file
//! can be a proxy, a draft, or another picture after a relink). Only what has been asked for twice is kept, and only after the GPU has made it.
use crate::*;
use pn_media::{FrameRef, VideoFrame};
use std::sync::Weak;

/// Bytes of pictures that are kept at most.
const MAX: u64 = 1 << 30;
/// Frames a picture was made of. A frame that is gone cannot come back as another one while this is held.
pub(crate) type Made = Vec<Weak<VideoFrame>>;
struct Entry {
    tex: Tex,
    rect: [i32; 4],
    used: u64,
    from: Made,
}
pub(crate) fn made_of(f: &[FrameRef]) -> Made {
    f.iter().map(Arc::downgrade).collect()
}
#[derive(Default)]
struct Kept {
    map: HashMap<u64, Entry>,
    bytes: u64,
    now: u64,
    /// What was made recently, and when.
    seen: HashMap<u64, u64>,
}
static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
fn kept() -> &'static Mutex<Kept> {
    KEPT.get_or_init(Default::default)
}
fn bytes(t: &Tex) -> u64 {
    t.width() as u64 * t.height() as u64 * pn_gpu::bytes_per_pixel(t.format()) as u64
}
pub(crate) fn get(key: u64, from: &[FrameRef]) -> Option<(Tex, [i32; 4])> {
    let mut k = kept().lock();
    k.now += 1;
    let now = k.now;
    let e = k.map.get_mut(&key)?;
    let same = e.from.len() == from.len() && e.from.iter().zip(from).all(|(a, b)| std::ptr::eq(a.as_ptr(), Arc::as_ptr(b)));
    if !same {
        return None;
    }
    e.used = now;
    Some((e.tex.clone(), e.rect))
}
/// It was made before: worth keeping this time.
pub(crate) fn worth(key: u64) -> bool {
    let mut k = kept().lock();
    let now = k.now;
    if k.seen.len() > 4096 {
        k.seen.retain(|_, t| now.saturating_sub(*t) < 2000)
    }
    k.seen.insert(key, now).is_some()
}
pub(crate) fn put(key: u64, t: Tex, rect: [i32; 4], from: Made) {
    let n = bytes(&t);
    if n > MAX / 2 {
        return;
    }
    let mut k = kept().lock();
    k.now += 1;
    let now = k.now;
    if let Some(old) = k.map.insert(key, Entry { tex: t, rect, used: now, from }) {
        k.bytes -= bytes(&old.tex)
    }
    k.bytes += n;
    while k.bytes > MAX {
        let Some(old) = k.map.iter().min_by_key(|e| e.1.used).map(|e| *e.0) else { break };
        if let Some(e) = k.map.remove(&old) {
            k.bytes -= bytes(&e.tex)
        }
    }
}
/// Forgets everything (memory pressure, tests).
pub fn purge() {
    *kept().lock() = Kept::default()
}
/// (pictures, bytes)
pub fn size() -> (usize, u64) {
    let k = kept().lock();
    (k.map.len(), k.bytes)
}
