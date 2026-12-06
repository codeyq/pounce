//! Essence that opens with a key alone (SMPTE ST 429-6): every frame is an encrypted triplet. Written from asdcplib (BSD; AS_DCP_MXF.cpp, AS_DCP_AES.cpp, KM_prng.cpp),
//! which names the clauses; ciphers and digests are the system's. A key is shown by nothing: not by `Debug`, not in a document, not in a log.
use crate::Id;
use pn_base::sys::{aes128, hmac_sha1, sha1_block, unguessable};
use std::io;

/// A content key with its name and what it is for (ST 430-1: MDIK pictures, MDAK sound, MDSK subtitles).
#[derive(Clone, PartialEq, Eq)]
pub struct ContentKey {
    pub id: Id,
    pub kind: &'static str,
    key: [u8; 16],
}
impl std::fmt::Debug for ContentKey {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "ContentKey({}, {})", self.kind, self.id)
    }
}
pub const KINDS: [&str; 3] = ["MDIK", "MDAK", "MDSK"];
impl ContentKey {
    /// A new one, of what nobody can guess.
    pub fn fresh(kind: &'static str) -> ContentKey {
        let mut id = unguessable::<16>();
        (id[6], id[8]) = (id[6] & 15 | 0x40, id[8] & 63 | 0x80);
        ContentKey { id: Id(id), kind, key: unguessable() }
    }
    pub fn of(id: Id, kind: &str, key: [u8; 16]) -> Option<ContentKey> {
        KINDS.into_iter().find(|k| *k == kind).map(|kind| ContentKey { id, kind, key })
    }
    /// The key itself: for whoever seals it, and nobody else.
    pub fn secret(&self) -> &[u8; 16] {
        &self.key
    }
}
/// What shows that a key is the right one (ST 429-6, the check value of an encrypted source value).
const CHECK: &[u8; 16] = b"CHUKCHUKCHUKCHUK";
/// The key of the marks over frames: the second number that FIPS 186-2 (3.1, with G of 3.3) makes of the content key, as a seed of 160 bits. Interop: SHA-1 of the key and a
/// number that everybody knows.
fn mic_key(key: &[u8; 16], interop: bool) -> [u8; 16] {
    let cut = |b: [u8; 20]| -> [u8; 16] { b[..16].try_into().unwrap_or_default() };
    if interop {
        return cut(crate::sha1::sha1(&[&key[..], &std::array::from_fn::<u8, 16, _>(|i| i as u8 * 0x11)].concat()));
    }
    let mut x = [0u8; 64];
    x[..16].copy_from_slice(key);
    let first = sha1_block(&x);
    // XKEY = (1 + XKEY + x) mod 2^160
    let mut carry = 1u32;
    for i in (0..20).rev() {
        let n = x[i] as u32 + first[i] as u32 + carry;
        (x[i], carry) = (n as u8, n >> 8)
    }
    cut(sha1_block(&x))
}
/// Seals the frames of one track file.
pub struct Sealer {
    key: ContentKey,
    mic: [u8; 16],
    pub context: [u8; 16],
    file: Id,
    n: u64,
}
fn item(b: &[u8]) -> Vec<u8> {
    let n = (b.len() as u32).to_be_bytes();
    [&[0x83, n[1], n[2], n[3]][..], b].concat()
}
impl Sealer {
    /// `file`: the id of the track file.
    pub fn new(key: ContentKey, file: Id, interop: bool) -> Sealer {
        Sealer { mic: mic_key(&key.key, interop), key, context: unguessable(), file, n: 0 }
    }
    pub fn how(&self) -> pn_mxf::Crypt {
        pn_mxf::Crypt { context: self.context, key_id: self.key.id.0 }
    }
    /// The value of the next triplet: `source` is the key that the element would have had.
    pub fn seal(&mut self, source: &[u8; 16], frame: &[u8]) -> io::Result<Vec<u8>> {
        self.n += 1;
        let iv = unguessable::<16>();
        // the check value, the frame, and 00 01 02 … up to a whole block (one of its own where the frame has whole ones)
        let mut body = [&CHECK[..], frame].concat();
        body.extend(0..(16 - frame.len() % 16) as u8);
        if !aes128(true, &self.key.key, &iv, &mut body) {
            return Err(io::Error::other("macOS did not encrypt a frame"));
        }
        let value = [&iv[..], &body].concat();
        let n = value.len() as u32;
        // (a value of 16 MB and more has a length of five bytes)
        let len = if n < 1 << 24 { item(&[])[..1].iter().copied().chain(n.to_be_bytes()[1..].iter().copied()).collect() } else { [&[0x84][..], &n.to_be_bytes()].concat() };
        let mark = [item(&self.file.0), item(&self.n.to_be_bytes()), vec![0x83, 0, 0, 20]].concat();
        let mic = hmac_sha1(&self.mic, &[&value, &mark]);
        Ok([item(&self.context), item(&0u64.to_be_bytes()), item(source), item(&(frame.len() as u64).to_be_bytes()), len, value, mark, mic.to_vec()].concat())
    }
}
/// What was sealed (the value of a triplet), opened again; why not, in words. `at`: which of its file.
pub fn open(key: &ContentKey, interop: bool, at: u64, b: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut rest = b;
    let mut next = || -> Option<&[u8]> {
        let first = *rest.first()?;
        let k = (first & 15) as usize;
        let n = rest.get(1..1 + k).filter(|_| first & 0x80 != 0 && k <= 4)?.iter().fold(0usize, |a, x| a << 8 | *x as usize);
        let v = rest.get(1 + k..1 + k + n)?;
        rest = &rest[1 + k + n..];
        Some(v)
    };
    let parts: Vec<&[u8]> = std::iter::from_fn(&mut next).collect();
    let [_, _, _, len, value, _, seq, mic] = parts[..] else { return Err("this is no encrypted triplet") };
    let (n, got) = (len.iter().fold(0usize, |a, x| a << 8 | *x as usize), seq.iter().fold(0u64, |a, x| a << 8 | *x as u64));
    let (Some((iv, body)), true) = (value.split_first_chunk::<16>(), value.len() >= 48) else { return Err("this is no encrypted triplet") };
    let mut body = body.to_vec();
    if !aes128(false, &key.key, iv, &mut body) || !body.starts_with(CHECK) {
        return Err("it was sealed with another key");
    }
    let end = b.len() - 20;
    let from = value.as_ptr() as usize - b.as_ptr() as usize;
    if got != at || hmac_sha1(&mic_key(&key.key, interop), &[&b[from..end]])[..] != *mic {
        return Err("it was changed since it was sealed");
    }
    body.get(16..16 + n).map(<[u8]>::to_vec).ok_or("it ends too soon")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_open_with_their_key_alone() {
        let (k, other) = (ContentKey::fresh("MDIK"), ContentKey::fresh("MDIK"));
        for interop in [false, true] {
            let mut s = Sealer::new(k.clone(), Id([7; 16]), interop);
            for (i, n) in [1usize, 15, 16, 17, 4096, 100_001].into_iter().enumerate() {
                let frame: Vec<u8> = (0..n).map(|i| (i * 7) as u8).collect();
                let t = s.seal(&[9; 16], &frame).unwrap();
                assert_eq!(open(&k, interop, i as u64 + 1, &t).unwrap(), frame);
                assert!(open(&other, interop, i as u64 + 1, &t).is_err() && open(&k, interop, i as u64 + 2, &t).is_err() && open(&k, !interop, i as u64 + 1, &t).is_err());
                let mut x = t.clone();
                let at = x.len() - 60;
                x[at] ^= 1;
                assert!(open(&k, interop, i as u64 + 1, &x).is_err());
                assert!(n < 16 || !t.windows(16).any(|w| w == &frame[..16]));
            }
        }
        let said = format!("{k:?}");
        assert!(said.contains("MDIK") && !k.secret().iter().map(|b| format!("{b:02x}")).collect::<String>().is_empty() && !said.contains(&k.secret().iter().map(|b| format!("{b:02x}")).collect::<String>()));
    }
}
