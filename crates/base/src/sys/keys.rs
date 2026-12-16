//! Keys and certificates with the cryptography of the system (Security.framework): keys that are made here, certificates that are made of them or read, signatures, and
//! what only the holder of a certificate opens. A key is in no keychain unless somebody puts it there, and nothing here writes one anywhere.
use super::cf::{self, Own, Ref};
use std::ffi::CStr;
use std::io::{Error, Result as IoResult};

mod sec {
    use super::*;
    crate::system! { "/System/Library/Frameworks/Security.framework/Security";
        fn SecKeyCreateRandomKey(attributes: Ref, e: *mut Ref) -> Ref;
        fn SecKeyCreateWithData(data: Ref, attributes: Ref, e: *mut Ref) -> Ref;
        fn SecKeyCopyExternalRepresentation(k: Ref, e: *mut Ref) -> Ref;
        fn SecKeyCopyPublicKey(k: Ref) -> Ref;
        fn SecKeyCreateSignature(k: Ref, algorithm: Ref, data: Ref, e: *mut Ref) -> Ref;
        fn SecKeyVerifySignature(k: Ref, algorithm: Ref, data: Ref, signature: Ref, e: *mut Ref) -> u8;
        fn SecKeyCreateEncryptedData(k: Ref, algorithm: Ref, data: Ref, e: *mut Ref) -> Ref;
        fn SecKeyCreateDecryptedData(k: Ref, algorithm: Ref, data: Ref, e: *mut Ref) -> Ref;
        fn SecCertificateCreateWithData(a: Ref, der: Ref) -> Ref;
        fn SecCertificateCopyKey(c: Ref) -> Ref;
    }
    pub(super) fn get() -> IoResult<&'static Api> {
        api().ok_or_else(|| oops("this macOS has no Security.framework"))
    }
    pub(super) fn constant(name: &CStr) -> Ref {
        crate::sys::lazy::symbol(c"/System/Library/Frameworks/Security.framework/Security", name).map_or(std::ptr::null(), |p| {
            // SAFETY: the header declares a pointer of that name.
            unsafe { *(p as *const Ref) }
        })
    }
}
fn oops(what: &str) -> Error {
    Error::other(what.to_string())
}

// ------------------------------------------------------------------ DER (X.690), the little that certificates need
pub fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    match body.len() {
        n if n < 128 => v.push(n as u8),
        n => {
            let b: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|x| *x == 0).collect();
            v.push(0x80 | b.len() as u8);
            v.extend(b)
        }
    }
    v.extend(body);
    v
}
fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}
/// The next element: its tag, what is in it, all of it, and what follows.
fn next(b: &[u8]) -> Option<(u8, &[u8], &[u8], &[u8])> {
    let (tag, first) = (*b.first()?, *b.get(1)? as usize);
    let (n, at) = match first {
        0..=127 => (first, 2),
        0x81..=0x84 => (b.get(2..2 + (first & 15))?.iter().fold(0usize, |a, x| a << 8 | *x as usize), 2 + (first & 15)),
        _ => return None,
    };
    let end = at.checked_add(n)?;
    Some((tag, b.get(at..end)?, &b[..end], &b[end..]))
}
fn all(mut b: &[u8]) -> Vec<(u8, &[u8], &[u8])> {
    let mut v = vec![];
    while let Some((t, body, whole, rest)) = next(b) {
        v.push((t, body, whole));
        b = rest
    }
    v
}
/// 1.2.840.113549.1.1.1 and .11: a key of RSA, and RSA with SHA-256 (RFC 8017, A.1 and A.2.4).
const RSA: [u8; 11] = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const RSA_SHA256: [u8; 11] = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b];
/// Attributes of names (RFC 5280, A.1; dnQualifier: X.520, 5.2.8).
const NAMES: [(&str, u8); 5] = [("CN", 3), ("O", 10), ("OU", 11), ("dnQualifier", 46), ("C", 6)];

// ------------------------------------------------------------------ keys
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// ECDSA on P-256.
    P256,
    /// RSA of 2048 bits.
    Rsa,
}
/// A private key. It is not shown by anything (`Debug`).
pub struct Key {
    kind: Kind,
    of: Own,
}
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Key({:?})", self.kind)
    }
}
fn attributes(kind: Kind, private: bool) -> Own {
    let (c, bits) = (sec::constant, cf::number(if kind == Kind::P256 { 256 } else { 2048 }));
    let mut v = vec![
        (c(c"kSecAttrKeyType"), if kind == Kind::P256 { c(c"kSecAttrKeyTypeECSECPrimeRandom") } else { c(c"kSecAttrKeyTypeRSA") }),
        (c(c"kSecAttrKeySizeInBits"), bits.0),
    ];
    if private {
        v.push((c(c"kSecAttrKeyClass"), c(c"kSecAttrKeyClassPrivate")))
    }
    cf::dictionary(&v)
}
impl Key {
    /// A new one.
    pub fn make(kind: Kind) -> IoResult<Key> {
        let (s, a, mut e) = (sec::get()?, attributes(kind, false), std::ptr::null());
        // SAFETY: the dictionary is valid for the call, what comes back is ours.
        let of = Own(unsafe { (s.SecKeyCreateRandomKey)(a.0, &mut e) });
        if of.0.is_null() { Err(oops("macOS makes no key")) } else { Ok(Key { kind, of }) }
    }
    /// One that was made before: X9.63 of P-256, PKCS#1 of RSA.
    pub fn load(kind: Kind, raw: &[u8]) -> IoResult<Key> {
        let (s, a, d, mut e) = (sec::get()?, attributes(kind, true), cf::data(raw), std::ptr::null());
        // SAFETY: as above.
        let of = Own(unsafe { (s.SecKeyCreateWithData)(d.0, a.0, &mut e) });
        if of.0.is_null() { Err(oops("this is no private key of the kind that is needed")) } else { Ok(Key { kind, of }) }
    }
    /// A private key of RSA as files have it: PEM or DER, PKCS#1 or PKCS#8 without a password.
    pub fn rsa_of_file(b: &[u8]) -> IoResult<Key> {
        let text = String::from_utf8_lossy(b);
        if text.contains("ENCRYPTED") {
            return Err(oops("the private key has a password: save it without one for this, or keep the key where it is and sign there"));
        }
        let der = pem(&text, "PRIVATE KEY").into_iter().next().unwrap_or_else(|| b.to_vec());
        // PKCS#8 (RFC 5208, 5): version, algorithm, the key of PKCS#1 in an octet string
        let inner = next(&der).filter(|x| x.0 == 0x30).and_then(|x| all(x.1).get(2).filter(|k| k.0 == 4).map(|k| k.1.to_vec()));
        Key::load(Kind::Rsa, inner.as_deref().unwrap_or(&der))
    }
    /// What `load` takes: whoever asks for it keeps it secret.
    pub fn secret(&self) -> Vec<u8> {
        let mut e = std::ptr::null();
        // SAFETY: the key is ours and valid.
        sec::get().map_or(vec![], |s| cf::bytes(Own(unsafe { (s.SecKeyCopyExternalRepresentation)(self.of.0, &mut e) }).0))
    }
    /// The public key as it stands in a certificate (RFC 5280, 4.1.2.7).
    pub fn public(&self) -> Vec<u8> {
        let mut e = std::ptr::null();
        let Ok(s) = sec::get() else { return vec![] };
        // SAFETY: as above.
        let raw = unsafe { cf::bytes(Own((s.SecKeyCopyExternalRepresentation)(Own((s.SecKeyCopyPublicKey)(self.of.0)).0, &mut e)).0) };
        let algorithm = match self.kind {
            Kind::P256 => tlv(0x30, &super::tls::EC_P256),
            Kind::Rsa => seq(&[RSA.to_vec(), vec![5, 0]]),
        };
        seq(&[algorithm, tlv(3, &[&[0u8][..], &raw].concat())])
    }
    fn signed(&self, name: &CStr, data: &[u8]) -> IoResult<Vec<u8>> {
        let (s, d, mut e) = (sec::get()?, cf::data(data), std::ptr::null());
        // SAFETY: as above.
        let b = cf::bytes(Own(unsafe { (s.SecKeyCreateSignature)(self.of.0, sec::constant(name), d.0, &mut e) }).0);
        if b.is_empty() { Err(oops("macOS does not sign with this key")) } else { Ok(b) }
    }
    /// With SHA-256: both numbers of ECDSA one behind the other (RFC 4754, as COSE has them), or PKCS#1 of RSA.
    pub fn sign(&self, data: &[u8]) -> IoResult<Vec<u8>> {
        let s = self.signed(of_kind(self.kind), data)?;
        Ok(if self.kind == Kind::P256 { plain(&s) } else { s })
    }
    /// What was sealed for the certificate of this key. None: it was not.
    pub fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let (s, d, mut e) = (sec::get().ok()?, cf::data(sealed), std::ptr::null());
        // SAFETY: as above.
        let b = Own(unsafe { (s.SecKeyCreateDecryptedData)(self.of.0, sec::constant(OAEP), d.0, &mut e) });
        (!b.0.is_null()).then(|| cf::bytes(b.0))
    }
}
/// Signatures of certificates: X9.62 of ECDSA, PKCS#1 of RSA, both with SHA-256.
fn of_kind(k: Kind) -> &'static CStr {
    if k == Kind::P256 { c"kSecKeyAlgorithmECDSASignatureMessageX962SHA256" } else { c"kSecKeyAlgorithmRSASignatureMessagePKCS1v15SHA256" }
}
/// Both numbers of an X9.62 signature, 32 bytes each (the algorithm of the system that gives them so, RFC 4754, gave 144 bytes on macOS 27.2).
fn plain(der: &[u8]) -> Vec<u8> {
    let two = next(der).map_or(vec![], |x| all(x.1));
    two.iter().flat_map(|n| { let d: Vec<u8> = n.1.iter().copied().skip_while(|b| *b == 0).collect(); [vec![0; 32usize.saturating_sub(d.len())], d].concat() }).collect()
}
fn x962(two: &[u8]) -> Vec<u8> {
    let one = |n: &[u8]| {
        let d: Vec<u8> = n.iter().copied().skip_while(|b| *b == 0).collect();
        tlv(2, &if d.first().is_none_or(|b| b & 128 != 0) { [vec![0], d].concat() } else { d })
    };
    seq(&two.chunks(32).map(one).collect::<Vec<_>>())
}
/// RSAES-OAEP with SHA-1 and MGF1 (RFC 8017, 7.1), which is `rsa-oaep-mgf1p` of XML Encryption.
const OAEP: &CStr = c"kSecKeyAlgorithmRSAEncryptionOAEPSHA1";

// ------------------------------------------------------------------ certificates
/// Who a certificate is of or from: attributes in the order in which they stand there.
pub type Name = Vec<(String, String)>;
fn name_der(n: &Name) -> Vec<u8> {
    let one = |(k, v): &(String, String)| {
        let id = NAMES.iter().find(|x| x.0 == k).map_or(3, |x| x.1);
        // (PrintableString wherever the letters allow it, as certificates of cinemas name O, OU, CN and dnQualifier: ST 430-2:2006 5.3.2; else UTF8String)
        tlv(0x31, &seq(&[vec![0x06, 0x03, 0x55, 0x04, id], tlv(if printable(v) { 0x13 } else { 0x0c }, v.as_bytes())]))
    };
    seq(&n.iter().map(one).collect::<Vec<_>>())
}
/// Letters of a PrintableString (X.680, 41.4): A to Z, a to z, 0 to 9, space and ' ( ) + , - . / : = ?
fn printable(v: &str) -> bool {
    !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b" '()+,-./:=?".contains(&b))
}
/// A name as XML signatures write it (RFC 2253): the last one first, signs that mean something behind a stroke.
pub fn said(n: &Name) -> String {
    let safe = |v: &str| {
        let mut o = String::new();
        for (i, c) in v.chars().enumerate() {
            if matches!(c, ',' | '+' | '"' | '\\' | '<' | '>' | ';') || i == 0 && matches!(c, '#' | ' ') {
                o.push('\\')
            }
            o.push(c)
        }
        o
    };
    n.iter().rev().map(|(k, v)| format!("{k}={}", safe(v))).collect::<Vec<_>>().join(",")
}
/// What a certificate that is made here says.
pub struct Wanted<'a> {
    pub of: &'a Name,
    pub from: &'a Name,
    /// Unix seconds.
    pub valid: (i64, i64),
    /// It signs certificates: how many may stand between it and the last one.
    pub authority: Option<u8>,
    /// Purposes, as object identifiers (RFC 5280, 4.2.1.12).
    pub purposes: &'a [&'a [u8]],
}
fn sha1(b: &[u8]) -> Vec<u8> {
    let mut s = super::Sha1::default();
    s.update(b);
    s.finish().to_vec()
}
/// SHA-1 of the bits of a public key (RFC 5280, 4.2.1.2, the first way; the qualifier of names of cinemas).
pub fn thumb_of_key(public: &[u8]) -> Vec<u8> {
    let bits = next(public).and_then(|x| all(x.1).get(1).map(|k| k.1.get(1..).unwrap_or_default().to_vec())).unwrap_or_default();
    sha1(&bits)
}
/// A certificate for `public`, signed by `by` (whose public key it names).
pub fn certificate(public: &[u8], w: &Wanted, by: &Key) -> IoResult<Vec<u8>> {
    // (64 bits of chance, as RFC 5280 has room for; longer ones are no numbers to readers of XML that count in 24 digits)
    let mut serial = super::unguessable::<8>();
    serial[0] = serial[0] & 0x3f | 0x40;
    let ext = |id: u8, critical: bool, body: Vec<u8>| {
        let mut v = vec![vec![0x06, 0x03, 0x55, 0x1d, id]];
        if critical {
            v.push(vec![1, 1, 0xff])
        }
        v.push(tlv(4, &body));
        seq(&v)
    };
    let mut x = vec![
        ext(19, true, match w.authority {
            Some(n) => seq(&[vec![1, 1, 0xff], vec![2, 1, n]]),
            None => seq(&[]),
        }),
        // keyCertSign and cRLSign, or digitalSignature (and, of a key that opens what is sealed for it, keyEncipherment)
        ext(15, true, if w.authority.is_some() { vec![3, 2, 1, 6] } else if by.kind == Kind::Rsa { vec![3, 2, 5, 0xa0] } else { vec![3, 2, 7, 0x80] }),
        ext(14, false, tlv(4, &thumb_of_key(public))),
        ext(35, false, seq(&[tlv(0x80, &thumb_of_key(&by.public()))])),
    ];
    if !w.purposes.is_empty() {
        x.push(ext(37, false, seq(&w.purposes.iter().map(|p| tlv(6, p)).collect::<Vec<_>>())))
    }
    let algorithm = match by.kind {
        Kind::P256 => tlv(0x30, &super::tls::ECDSA_SHA256),
        Kind::Rsa => seq(&[RSA_SHA256.to_vec(), vec![5, 0]]),
    };
    let tbs = seq(&[
        vec![0xa0, 3, 2, 1, 2],
        tlv(2, &serial),
        algorithm.clone(),
        name_der(w.from),
        seq(&[super::tls::time(w.valid.0), super::tls::time(w.valid.1)]),
        name_der(w.of),
        public.to_vec(),
        tlv(0xa3, &seq(&x)),
    ]);
    let sig = by.signed(of_kind(by.kind), &tbs)?;
    Ok(seq(&[tbs, algorithm, tlv(3, &[&[0u8][..], &sig].concat())]))
}
/// A certificate, as it is read.
#[derive(Clone, PartialEq)]
pub struct Certificate {
    pub der: Vec<u8>,
    pub of: Name,
    pub from: Name,
    /// The number that its issuer gave it, in decimal.
    pub serial: String,
    /// Unix seconds.
    pub valid: (i64, i64),
    /// The public key (RFC 5280, 4.1.2.7).
    pub public: Vec<u8>,
    pub rsa: bool,
    /// Bits of its key of RSA (of the modulus, RFC 8017 A.1.1); 0 of another key.
    pub bits: usize,
    /// How its issuer signed it, by name (RFC 4055 and RFC 5758): "sha256WithRSAEncryption", "sha1WithRSAEncryption", …; else the object identifier.
    pub algorithm: String,
    /// It signs other certificates.
    pub authority: bool,
}
impl std::fmt::Debug for Certificate {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Certificate({})", said(&self.of))
    }
}
impl Certificate {
    /// All of them in a file (PEM one after the other, or one of DER), in its order.
    pub fn all(b: &[u8]) -> IoResult<Vec<Certificate>> {
        let text = String::from_utf8_lossy(b);
        let list = pem(&text, "CERTIFICATE");
        if list.is_empty() {
            return Certificate::read(b).map(|c| vec![c]);
        }
        list.iter().map(|d| Certificate::read(d)).collect()
    }
    pub fn read(der: &[u8]) -> IoResult<Certificate> {
        Certificate::parse(der).ok_or_else(|| oops("this is no certificate (X.509, PEM or DER)"))
    }
    fn parse(der: &[u8]) -> Option<Certificate> {
        let (tag, body, whole, _) = next(der)?;
        let tbs = all(next(body)?.1);
        // (a version before the third has none)
        let k = (tbs.first()?.0 == 0xa0) as usize;
        let at = |i: usize| tbs.get(i + k).copied();
        let name = |b: &[u8]| -> Name {
            let one = |set: &(u8, &[u8], &[u8])| {
                let pair = all(next(set.1)?.1);
                let (id, v) = (pair.first()?.1, pair.get(1)?);
                let key = match id {
                    [0x55, 4, n] => NAMES.iter().find(|x| x.1 == *n).map(|x| x.0.to_string()),
                    _ => None,
                };
                Some((key.unwrap_or_else(|| dotted(id)), text_of(v.0, v.1)))
            };
            all(b).iter().filter_map(one).collect()
        };
        let times = all(at(3)?.1);
        let public = at(5)?.2.to_vec();
        let authority = tbs.iter().find(|x| x.0 == 0xa3).and_then(|x| next(x.1)).is_some_and(|x| {
            all(x.1).iter().any(|e| {
                let e = all(e.1);
                e.first().is_some_and(|i| i.1 == [0x55, 0x1d, 19]) && e.last().and_then(|v| next(v.1)).is_some_and(|v| v.1.starts_with(&[1, 1, 0xff]))
            })
        });
        let rsa = public.windows(RSA.len()).any(|w| w == RSA);
        // (SubjectPublicKeyInfo: the algorithm, and a bit string of RSAPublicKey: the modulus, the exponent)
        let modulus = |p: &[u8]| -> Option<usize> {
            let key = all(next(p)?.1).get(1)?.1.get(1..)?;
            let n = all(next(key)?.1).first()?.1;
            let n = &n[n.iter().position(|b| *b != 0)?..];
            Some(n.len() * 8 - n[0].leading_zeros() as usize)
        };
        let outer = all(body);
        let algorithm = outer.get(1).and_then(|a| all(a.1).first().map(|o| o.1.to_vec())).unwrap_or_default();
        let c = Certificate {
            der: whole.to_vec(),
            serial: decimal(at(0)?.1),
            from: name(at(2)?.1),
            valid: (unix(times.first()?)?, unix(times.get(1)?)?),
            of: name(at(4)?.1),
            bits: if rsa { modulus(&public).unwrap_or(0) } else { 0 },
            rsa,
            algorithm: algorithm_name(&algorithm),
            public,
            authority,
        };
        (tag == 0x30).then_some(c)
    }
    /// SHA-1 of the part of it that is signed (SMPTE ST 430-2, 5.4): how devices and signers of cinemas are named.
    pub fn thumbprint(&self) -> Vec<u8> {
        sha1(next(&self.der).and_then(|x| next(x.1)).map_or(&[], |x| x.2))
    }
    fn key(&self) -> IoResult<Own> {
        let (s, d) = (sec::get()?, cf::data(&self.der));
        // SAFETY: valid for the call, what comes back is ours; null is asked for.
        let k = unsafe {
            let c = Own((s.SecCertificateCreateWithData)(std::ptr::null(), d.0));
            if c.0.is_null() { Own(std::ptr::null()) } else { Own((s.SecCertificateCopyKey)(c.0)) }
        };
        if k.0.is_null() { Err(oops("macOS cannot read the key of this certificate")) } else { Ok(k) }
    }
    /// Only the holder of its private key opens it.
    pub fn seal(&self, data: &[u8]) -> IoResult<Vec<u8>> {
        let (s, k, d, mut e) = (sec::get()?, self.key()?, cf::data(data), std::ptr::null());
        // SAFETY: as above.
        let b = cf::bytes(Own(unsafe { (s.SecKeyCreateEncryptedData)(k.0, sec::constant(OAEP), d.0, &mut e) }).0);
        if b.is_empty() { Err(oops("nothing can be sealed for this certificate: it has no key of RSA")) } else { Ok(b) }
    }
    /// The holder of its key signed this (`Key::sign`).
    pub fn signed(&self, data: &[u8], signature: &[u8]) -> bool {
        if self.rsa { self.verifies(data, signature) } else { signature.len() == 64 && self.verifies(data, &x962(signature)) }
    }
    fn kind(&self) -> Kind {
        if self.rsa { Kind::Rsa } else { Kind::P256 }
    }
    fn verifies(&self, data: &[u8], signature: &[u8]) -> bool {
        let (Ok(s), Ok(k)) = (sec::get(), self.key()) else { return false };
        let (d, g, mut e) = (cf::data(data), cf::data(signature), std::ptr::null());
        // SAFETY: as above.
        unsafe { (s.SecKeyVerifySignature)(k.0, sec::constant(of_kind(self.kind())), d.0, g.0, &mut e) != 0 }
    }
    /// `other` signed this one: its name and its key.
    pub fn is_from(&self, other: &Certificate) -> bool {
        let Some((_, body, _, _)) = next(&self.der) else { return false };
        let parts = all(body);
        let (Some(tbs), Some(sig)) = (parts.first(), parts.get(2)) else { return false };
        self.from == other.of && other.verifies(tbs.2, sig.1.get(1..).unwrap_or_default())
    }
    /// Its names (of whom and from whom) are written as a cinema reads them: CN, O, OU and dnQualifier as PrintableString wherever their letters allow it
    /// (ST 430-2:2006 5.3.2). Pounce's own were once written with UTF8String.
    pub fn names_printable(&self) -> bool {
        let d = &self.der;
        (0..d.len().saturating_sub(7)).all(|i| {
            if d[i..i + 4] != [6, 3, 0x55, 4] || !matches!(d[i + 4], 3 | 10 | 11 | 46) || d[i + 5] == 0x13 {
                return true;
            }
            // (a name of more than 127 bytes is none of a cinema's)
            let n = d[i + 6] as usize;
            n > 127 || d.get(i + 7..i + 7 + n).is_some_and(|v| !std::str::from_utf8(v).is_ok_and(printable))
        })
    }
    /// It belongs to this private key.
    pub fn is_of(&self, k: &Key) -> bool {
        self.public == k.public()
    }
}
/// Names of the signatures of certificates (RFC 4055 5, RFC 3279 2.2.1, RFC 5758 3.2).
fn algorithm_name(id: &[u8]) -> String {
    const KNOWN: [(&[u8], &str); 7] = [
        (&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 11], "sha256WithRSAEncryption"),
        (&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 12], "sha384WithRSAEncryption"),
        (&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 13], "sha512WithRSAEncryption"),
        (&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 5], "sha1WithRSAEncryption"),
        (&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 4], "md5WithRSAEncryption"),
        (&[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 10], "RSASSA-PSS"),
        (&[0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 2], "ecdsa-with-SHA256"),
    ];
    KNOWN.iter().find(|k| k.0 == id).map_or_else(|| dotted(id), |k| k.1.to_string())
}
/// What stands in a PEM file (RFC 7468) under a label that ends so.
fn pem(text: &str, label: &str) -> Vec<Vec<u8>> {
    let mut v = vec![];
    for part in text.split("-----BEGIN ").skip(1) {
        let Some((name, rest)) = part.split_once("-----") else { continue };
        let Some((body, _)) = rest.split_once("-----END ").filter(|_| name.ends_with(label)) else { continue };
        let s: String = body.chars().filter(|c| !c.is_whitespace()).collect();
        v.extend(crate::base64_decode(&s).ok())
    }
    v
}
/// The same the other way.
pub fn to_pem(der: &[u8], label: &str) -> String {
    let b = crate::base64_encode(der);
    let lines: Vec<&str> = (0..b.len()).step_by(64).map(|i| &b[i..(i + 64).min(b.len())]).collect();
    format!("-----BEGIN {label}-----\n{}\n-----END {label}-----\n", lines.join("\n"))
}
fn dotted(id: &[u8]) -> String {
    let (mut v, mut n) = (vec![], 0u64);
    for b in id {
        n = n << 7 | (b & 127) as u64;
        if b & 128 == 0 {
            if v.is_empty() {
                let a = (n / 40).min(2);
                v.extend([a, n - a * 40])
            } else {
                v.push(n)
            }
            n = 0
        }
    }
    v.iter().map(u64::to_string).collect::<Vec<_>>().join(".")
}
fn text_of(tag: u8, b: &[u8]) -> String {
    match tag {
        // BMPString
        0x1e => String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}
/// A number of any length.
fn decimal(b: &[u8]) -> String {
    let mut d = vec![0u8];
    for x in b {
        let mut carry = *x as u32;
        for v in d.iter_mut() {
            let n = *v as u32 * 256 + carry;
            (*v, carry) = ((n % 10) as u8, n / 10)
        }
        while carry > 0 {
            d.push((carry % 10) as u8);
            carry /= 10
        }
    }
    d.iter().rev().map(|x| (b'0' + x) as char).collect()
}
/// UTCTime and GeneralizedTime (RFC 5280, 4.1.2.5).
fn unix(t: &(u8, &[u8], &[u8])) -> Option<i64> {
    let s = std::str::from_utf8(t.1).ok()?.strip_suffix('Z')?;
    let (year, rest) = match t.0 {
        0x17 => {
            let y: i64 = s.get(..2)?.parse().ok()?;
            (if y < 50 { 2000 + y } else { 1900 + y }, s.get(2..)?)
        }
        _ => (s.get(..4)?.parse().ok()?, s.get(4..)?),
    };
    let n = |i: usize| rest.get(2 * i..2 * i + 2)?.parse::<i64>().ok();
    let (m, d) = (n(0)?, n(1)?);
    // (days from the civil calendar: H. Hinnant's algorithm, public domain)
    let y = year - (m <= 2) as i64;
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86400 + n(2)? * 3600 + n(3)? * 60 + n(4).unwrap_or(0))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn name(cn: &str) -> Name {
        vec![("O".into(), "Test, Ltd".into()), ("CN".into(), cn.into())]
    }
    #[test]
    fn a_chain_that_is_made_here_is_read_and_holds() {
        for kind in [Kind::P256, Kind::Rsa] {
            let (root, leaf) = (Key::make(kind).unwrap(), Key::make(kind).unwrap());
            let (r, l) = (name("root"), name("leaf"));
            let t = 1_800_000_000;
            let top = Certificate::read(&certificate(&root.public(), &Wanted { of: &r, from: &r, valid: (t, t + 100), authority: Some(0), purposes: &[] }, &root).unwrap()).unwrap();
            let c = Certificate::read(&certificate(&leaf.public(), &Wanted { of: &l, from: &r, valid: (t, t + 100), authority: None, purposes: &[&[0x2b, 6, 1, 5, 5, 7, 3, 4]] }, &root).unwrap()).unwrap();
            assert_eq!((said(&c.of), said(&c.from), c.valid, c.authority, top.authority), ("CN=leaf,O=Test\\, Ltd".into(), "CN=root,O=Test\\, Ltd".into(), (t, t + 100), false, true));
            assert!(c.is_from(&top) && top.is_from(&top) && !top.is_from(&c) && c.is_of(&leaf) && !c.is_of(&root));
            let (bits, alg) = if kind == Kind::Rsa { (2048, "sha256WithRSAEncryption") } else { (0, "ecdsa-with-SHA256") };
            assert_eq!((c.bits, c.algorithm.as_str(), top.bits), (bits, alg, bits));
            let s = leaf.sign(b"words").unwrap();
            assert_eq!((s.len(), c.signed(b"words", &s), c.signed(b"other words", &s), top.signed(b"words", &s)), (if kind == Kind::Rsa { 256 } else { 64 }, true, false, false));
            // what is in a file comes back
            let file = to_pem(&c.der, "CERTIFICATE") + &to_pem(&top.der, "CERTIFICATE");
            assert_eq!(Certificate::all(file.as_bytes()).unwrap(), [c.clone(), top]);
            let again = Key::load(kind, &leaf.secret()).unwrap();
            assert!(c.is_of(&again) && !format!("{again:?}").contains(&crate::base64_encode(&leaf.secret())[..8]));
        }
        assert!(Certificate::read(b"0123").is_err() && Certificate::all(b"").is_err());
    }
    #[test]
    fn what_is_sealed_is_opened_by_its_key_alone() {
        let (k, other) = (Key::make(Kind::Rsa).unwrap(), Key::make(Kind::Rsa).unwrap());
        let n = name("x");
        let c = Certificate::read(&certificate(&k.public(), &Wanted { of: &n, from: &n, valid: (0, 1), authority: None, purposes: &[] }, &k).unwrap()).unwrap();
        let s = c.seal(b"a key").unwrap();
        assert_eq!((k.open(&s).as_deref(), other.open(&s)), (Some(&b"a key"[..]), None));
        // as files have it
        let f = to_pem(&k.secret(), "RSA PRIVATE KEY");
        assert!(c.is_of(&Key::rsa_of_file(f.as_bytes()).unwrap()));
        let p8 = seq(&[vec![2, 1, 0], seq(&[RSA.to_vec(), vec![5, 0]]), tlv(4, &k.secret())]);
        assert!(c.is_of(&Key::rsa_of_file(to_pem(&p8, "PRIVATE KEY").as_bytes()).unwrap()));
        assert!(Key::rsa_of_file(b"-----BEGIN ENCRYPTED PRIVATE KEY-----").unwrap_err().to_string().contains("password"));
    }
    #[test]
    fn numbers_and_times() {
        assert_eq!((decimal(&[1, 0, 0]), decimal(&[0]), decimal(&[0xff; 16])), ("65536".into(), "0".into(), "340282366920938463463374607431768211455".into()));
        for t in [0, 951_782_399, 951_782_400, 1_800_000_000, 2_600_000_000] {
            let d = super::super::tls::time(t);
            assert_eq!(unix(&(d[0], &d[2..], &d)), Some(t));
        }
    }
}
