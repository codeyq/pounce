//! Meshes that are kept: what is made of numbers is made once.
use crate::*;
use pn_three::Mesh;
use pn_three::solid::{Shape, solid};

/// Meshes by what they are made of; the least used first, beyond so many bytes.
struct Kept {
    list: Vec<(u64, Arc<Mesh>)>,
    bytes: usize,
}
static KEPT: Mutex<Kept> = Mutex::new(Kept { list: vec![], bytes: 0 });
const MOST: usize = 256 << 20;

pub(crate) fn kept(key: u64, make: impl FnOnce() -> Mesh) -> Arc<Mesh> {
    {
        let mut k = KEPT.lock();
        if let Some(i) = k.list.iter().rposition(|x| x.0 == key) {
            let x = k.list.remove(i);
            k.list.push(x.clone());
            return x.1;
        }
    }
    let m = Arc::new(make());
    let mut k = KEPT.lock();
    // (somebody else made it meanwhile: one object for one thing)
    if let Some(x) = k.list.iter().find(|x| x.0 == key) {
        return x.1.clone();
    }
    k.bytes += m.bytes();
    k.list.push((key, m.clone()));
    while k.list.len() > 1 && (k.bytes > MOST || k.list.len() > 4096) {
        let x = k.list.remove(0);
        k.bytes -= x.1.bytes()
    }
    m
}
/// A solid; numbers as they are set.
pub(crate) fn of(shape: Shape, size: [f64; 3], around: usize) -> Arc<Mesh> {
    let text = format!("{shape:?} {:?} {around}", size.map(f64::to_bits));
    kept(hash64(text.as_bytes(), 0x736f_6c69), || solid(shape, size, around))
}
