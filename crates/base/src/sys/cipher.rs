//! AES of the system (CommonCrypto, which every program has in libSystem), as SRT needs it: a key of a passphrase (RFC 8018), keys in keys (RFC 3394), and a
//! stream of bytes (CTR of SP 800-38A).
use std::ffi::{c_char, c_void};

unsafe extern "C" {
    fn CCKeyDerivationPBKDF(algorithm: u32, password: *const c_char, n: usize, salt: *const u8, salt_n: usize, prf: u32, rounds: u32, out: *mut u8, out_n: usize) -> i32;
    fn CCSymmetricKeyWrap(algorithm: u32, iv: *const u8, iv_len: usize, kek: *const u8, kek_len: usize, key: *const u8, key_len: usize, out: *mut u8, out_len: *mut usize) -> i32;
    fn CCSymmetricKeyUnwrap(algorithm: u32, iv: *const u8, iv_len: usize, kek: *const u8, kek_len: usize, wrapped: *const u8, wrapped_len: usize, out: *mut u8, out_len: *mut usize) -> i32;
    fn CCCryptorCreateWithMode(op: u32, mode: u32, algorithm: u32, padding: u32, iv: *const u8, key: *const u8, key_len: usize, tweak: *const u8, tweak_len: usize, rounds: i32, options: u32, out: *mut *mut c_void) -> i32;
    fn CCCryptorUpdate(c: *mut c_void, from: *const u8, n: usize, to: *mut u8, room: usize, moved: *mut usize) -> i32;
    fn CCCryptorRelease(c: *mut c_void) -> i32;
}
/// How long it takes says nothing about where they differ.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| std::hint::black_box(d | x ^ y)) == 0
}
/// RFC 3394, 2.2.3.1.
const WRAP: [u8; 8] = [0xa6; 8];
fn is_key(n: usize) -> bool {
    matches!(n, 16 | 24 | 32)
}
/// PBKDF2 with HMAC-SHA1.
pub fn key_of(pass: &[u8], salt: &[u8], rounds: u32, len: usize) -> Option<Vec<u8>> {
    let mut k = vec![0; len];
    // SAFETY: every pointer comes with its length. (2: PBKDF2, 1: HMAC with SHA-1)
    let r = unsafe { CCKeyDerivationPBKDF(2, pass.as_ptr().cast(), pass.len(), salt.as_ptr(), salt.len(), 1, rounds.max(1), k.as_mut_ptr(), len) };
    (r == 0).then_some(k)
}
pub fn wrap(kek: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    if !is_key(kek.len()) || key.len() < 16 || !key.len().is_multiple_of(8) {
        return None;
    }
    let mut out = vec![0; key.len() + 8];
    let mut n = out.len();
    // SAFETY: as above; 1 is AES.
    let r = unsafe { CCSymmetricKeyWrap(1, WRAP.as_ptr(), 8, kek.as_ptr(), kek.len(), key.as_ptr(), key.len(), out.as_mut_ptr(), &mut n) };
    (r == 0 && n == out.len()).then_some(out)
}
/// None: it was not wrapped with this key.
pub fn unwrap(kek: &[u8], wrapped: &[u8]) -> Option<Vec<u8>> {
    if !is_key(kek.len()) || wrapped.len() < 24 || !wrapped.len().is_multiple_of(8) {
        return None;
    }
    let mut out = vec![0; wrapped.len() - 8];
    let mut n = out.len();
    // SAFETY: as above.
    let r = unsafe { CCSymmetricKeyUnwrap(1, WRAP.as_ptr(), 8, kek.as_ptr(), kek.len(), wrapped.as_ptr(), wrapped.len(), out.as_mut_ptr(), &mut n) };
    (r == 0 && n == out.len()).then_some(out)
}
/// Encrypts where it lies, or decrypts: it is the same.
pub fn ctr(key: &[u8], first: &[u8; 16], data: &mut [u8]) -> bool {
    if !is_key(key.len()) {
        return false;
    }
    let mut c = std::ptr::null_mut();
    // SAFETY: as above; the input may be the output. (0: encrypt, 4: CTR, 0: AES, 0: no padding, 2: the counter is big-endian)
    unsafe {
        if CCCryptorCreateWithMode(0, 4, 0, 0, first.as_ptr(), key.as_ptr(), key.len(), std::ptr::null(), 0, 0, 2, &mut c) != 0 {
            return false;
        }
        let mut n = 0;
        let r = CCCryptorUpdate(c, data.as_ptr(), data.len(), data.as_mut_ptr(), data.len(), &mut n);
        CCCryptorRelease(c);
        r == 0 && n == data.len()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }
    /// The vectors of the documents.
    #[test]
    fn as_the_documents_say() {
        // RFC 6070
        assert_eq!(key_of(b"password", b"salt", 4096, 20), Some(hex("4b007901b765489abead49d926f721d065a429c1")));
        // RFC 3394, 4.1
        let (kek, key) = (hex("000102030405060708090A0B0C0D0E0F"), hex("00112233445566778899AABBCCDDEEFF"));
        let w = hex("1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5");
        assert_eq!(wrap(&kek, &key), Some(w.clone()));
        assert_eq!(unwrap(&kek, &w), Some(key));
        let mut bad = w;
        bad[3] ^= 1;
        assert_eq!(unwrap(&kek, &bad), None);
        assert_eq!(unwrap(&kek, &[]), None);
        // SP 800-38A, F.5.1
        let k = hex("2b7e151628aed2a6abf7158809cf4f3c");
        let iv: [u8; 16] = hex("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff").try_into().unwrap();
        let mut d = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        assert!(ctr(&k, &iv, &mut d));
        assert_eq!(d, hex("874d6191b620e3261bef6864990db6ce9806f66b7970fdff8617187bb9fffdff"));
        assert!(!ctr(&k[..3], &iv, &mut d));
        assert!(same(b"abc", b"abc") && !same(b"abc", b"abd") && !same(b"abc", b"ab"));
    }
}
