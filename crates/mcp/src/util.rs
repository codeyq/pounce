//! Small self-contained helpers: SHA-256/HMAC, randomness, strict Base64, time stamps, spelling distance.

use serde_json::Value;
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

#[rustfmt::skip]
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    msg.resize(msg.len() + (120 - msg.len() % 64) % 64, 0);
    msg.extend((data.len() as u64 * 8).to_be_bytes());
    for block in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (w, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *w = u32::from_be_bytes(*b);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let t1 = v[7].wrapping_add(s1).wrapping_add((v[4] & v[5]) ^ (!v[4] & v[6])).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let t2 = s0.wrapping_add((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (h, v) in h.iter_mut().zip(v) {
            *h = h.wrapping_add(v);
        }
    }
    let mut out = [0; 32];
    for (o, h) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *o = h.to_be_bytes();
    }
    out
}
pub fn hmac_sha256(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    let pad = |x: u8| (0..64).map(|i| key.get(i).copied().unwrap_or(0) ^ x).collect::<Vec<u8>>();
    let inner = sha256(&[&pad(0x36)[..], data].concat());
    sha256(&[&pad(0x5c)[..], &inner].concat())
}
/// Constant-time comparison (the length is not secret).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).expect("/dev/urandom");
    b
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
/// A fresh 256-bit bearer token.
pub fn new_token() -> String {
    hex(&random::<32>())
}

pub fn b64url(b: &[u8]) -> String {
    pn_base::base64_encode(b).trim_end_matches('=').replace('+', "-").replace('/', "_")
}
/// Decodes only what `b64url` produces: a lenient decoder would accept tampered suffixes.
pub fn b64url_strict(s: &str) -> Option<Vec<u8>> {
    pn_base::base64_decode(s).ok().filter(|d| b64url(d) == s)
}
pub fn b64_strict(s: &str) -> Option<Vec<u8>> {
    pn_base::base64_decode(s).ok().filter(|d| pn_base::base64_encode(d) == s)
}

/// `2026-11-24T14:03:07Z`
pub fn iso8601(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let (days, s) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// JSON text with object keys sorted at every level.
pub fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut k: Vec<_> = m.iter().collect();
            k.sort_by(|a, b| a.0.cmp(b.0));
            let body: Vec<String> = k.into_iter().map(|(k, v)| format!("{}:{}", Value::from(k.as_str()), canonical(v))).collect();
            format!("{{{}}}", body.join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        v => v.to_string(),
    }
}

/// Letters and digits only, lower case: `clipId`, `clip-id` and `clip_id` compare equal.
pub fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
/// Edit distance with adjacent transpositions.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let sub = rows[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize;
            let mut d = sub.min(row[j - 1] + 1).min(rows[i - 1][j] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[i - 2][j - 2] + 1);
            }
            row.push(d);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}
/// The option a misspelled `word` most likely meant.
pub fn nearest<'a>(word: &str, options: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let w: Vec<char> = squash(word).chars().take(64).collect();
    let score = |o: &str| {
        let o: Vec<char> = squash(o).chars().take(64).collect();
        let d = distance(&w, &o);
        let (short, long) = (w.len().min(o.len()), w.len().max(o.len()));
        let contained = short >= 3 && (w.starts_with(&o) || o.starts_with(&w) || w.ends_with(&o) || o.ends_with(&w));
        if d <= 1.max(long / 3) { Some(d * 2) } else { contained.then_some(d * 2 + 1) }
    };
    options.into_iter().filter_map(|o| score(o).map(|s| (s, o))).min_by_key(|x| x.0).map(|x| x.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hashes() {
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&sha256(&[b'a'; 1_000_000])), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
        for n in 0..200 {
            sha256(&vec![7; n]);
        }
        let mut key = [0; 32];
        key[..4].copy_from_slice(b"Jefe");
        assert_eq!(
            hex(&hmac_sha256(&key, b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert!(ct_eq(b"ab", b"ab") && !ct_eq(b"ab", b"ac") && !ct_eq(b"ab", b"abc"));
        assert_ne!(random::<16>(), random::<16>());
        assert_eq!(new_token().len(), 64);
    }
    #[test]
    fn strict_base64() {
        for n in 0..40u8 {
            let d: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37)).collect();
            assert_eq!(b64url_strict(&b64url(&d)).unwrap(), d);
            assert_eq!(b64_strict(&pn_base::base64_encode(&d)).unwrap(), d);
        }
        assert!(
            b64url_strict("QQ").is_some()
                && b64url_strict("QR").is_none()
                && b64url_strict("QQ==").is_none()
                && b64url_strict("Q Q").is_none()
        );
        assert!(b64_strict("QQ==").is_some() && b64_strict("QQ").is_none() && b64_strict("QR==").is_none() && b64_strict("****").is_none());
    }
    #[test]
    fn text_helpers() {
        assert_eq!(iso8601(UNIX_EPOCH + std::time::Duration::from_secs(1795528987)), "2026-11-24T14:03:07Z");
        assert_eq!(iso8601(UNIX_EPOCH + std::time::Duration::from_secs(951782400)), "2000-02-29T00:00:00Z");
        assert_eq!(nearest("tiem", ["time", "clip", "edge"]), Some("time"));
        assert_eq!(nearest("jpg", ["jpeg", "png"]), Some("jpeg"));
        assert_eq!(nearest("clipId", ["clip_id", "id"]), Some("clip_id"));
        assert_eq!(nearest("zzz", ["time", "clip"]), None);
        assert_eq!(canonical(&serde_json::json!({"b": [1, {"d": 1, "c": 2}], "a": "x\n"})), r#"{"a":"x\n","b":[1,{"c":2,"d":1}]}"#);
    }
}
