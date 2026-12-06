//! SHA-1 (FIPS 180-4 6.1): the digest that packing lists (ST 429-8 Hash, ST 2067-2 Annex) carry of every asset.
//! A film of 90 minutes is 170 GB: the processor has instructions for it.
pub use pn_base::sys::Sha1;
use std::io::Read;

pub fn sha1(b: &[u8]) -> [u8; 20] {
    let mut s = Sha1::default();
    s.update(b);
    s.finish()
}
/// The digest of a file (and of nothing else), read a megabyte at a time.
pub fn of_file(p: &std::path::Path) -> std::io::Result<[u8; 20]> {
    watched(p, &mut |_| true)
}
/// The same; `on` is told how many bytes were read since it was asked last, and says whether it goes on.
pub fn watched(p: &std::path::Path, on: &mut dyn FnMut(u64) -> bool) -> std::io::Result<[u8; 20]> {
    let mut f = pn_base::bounded::open(p)?.0;
    let mut s = Sha1::default();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        s.update(&buf[..n]);
        if !on(n as u64) {
            return Err(std::io::Error::other("cancelled"));
        }
    }
    Ok(s.finish())
}
