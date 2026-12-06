//! Content credentials (C2PA): what a movie says of how it was made, bound to its bytes and signed. Written from the C2PA specification 2.5 (spec.c2pa.org), whose clauses
//! stand beside what they say; CBOR is RFC 8949 (its deterministic form), the signature COSE_Sign1 of RFC 9052, the boxes JUMBF. Cryptography is the system's.
//!
//! What Pounce writes is signed with a key that is made for this one movie and kept nowhere: it shows that nothing was changed since, and says nothing about who made it.
//! Checkers call such a signer unknown. Nothing of the person is in it but the name that they write for it.
use pn_base::sys::{Sha256, keys, tls::sha256, unguessable};
use pn_base::*;
use std::path::Path;

/// One thing that was done: by what, how that counts, where in the film.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Did {
    /// An action of Table 4 ("c2pa.adjustedColor").
    pub action: String,
    pub by: String,
    /// The end of an IPTC digital source type ("algorithmicallyEnhanced"); "" = not said.
    pub source: String,
    pub what: String,
    /// Seconds of the film; empty: all of it.
    pub spans: Vec<(f64, f64)>,
}
/// What goes into a movie.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    /// Of this program.
    pub version: String,
    /// What the person wants to be called; "" = nothing.
    pub name: String,
    pub did: Vec<Did>,
}
/// What a file says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub made_with: String,
    /// Whom the certificate names. Nobody here knows whether that is so.
    pub signer: String,
    pub name: String,
    pub did: Vec<Did>,
    /// The film is as it was when this was signed. None: bound in a way that is not looked at here.
    pub whole: Option<bool>,
    /// The signature is that of the certificate. None: of a kind that is not looked at here.
    pub signed: Option<bool>,
}

// ------------------------------------------------------------------ CBOR
#[derive(Clone, Debug, PartialEq)]
enum C {
    /// Whole numbers, also below nought.
    N(i64),
    B(Vec<u8>),
    T(String),
    A(Vec<C>),
    M(Vec<(C, C)>),
    Tag(u64, Box<C>),
    Yes(bool),
    Null,
    F(f64),
}
fn t(s: impl Into<String>) -> C {
    C::T(s.into())
}
fn map(v: Vec<(&str, C)>) -> C {
    C::M(v.into_iter().map(|(k, x)| (t(k), x)).collect())
}
fn head(o: &mut Vec<u8>, major: u8, n: u64) {
    match n {
        0..=23 => o.push(major << 5 | n as u8),
        24..=0xff => o.extend([major << 5 | 24, n as u8]),
        0x100..=0xffff => o.extend([&[major << 5 | 25][..], &(n as u16).to_be_bytes()].concat()),
        0x1_0000..=0xffff_ffff => o.extend([&[major << 5 | 26][..], &(n as u32).to_be_bytes()].concat()),
        _ => o.extend([&[major << 5 | 27][..], &n.to_be_bytes()].concat()),
    }
}
impl C {
    fn write(&self, o: &mut Vec<u8>) {
        match self {
            C::N(n) if *n >= 0 => head(o, 0, *n as u64),
            C::N(n) => head(o, 1, !*n as u64),
            C::B(b) => {
                head(o, 2, b.len() as u64);
                o.extend(b)
            }
            C::T(s) => {
                head(o, 3, s.len() as u64);
                o.extend(s.as_bytes())
            }
            C::A(v) => {
                head(o, 4, v.len() as u64);
                v.iter().for_each(|x| x.write(o))
            }
            // (keys in the order of their bytes: RFC 8949, 4.2.1)
            C::M(v) => {
                head(o, 5, v.len() as u64);
                let mut all: Vec<(Vec<u8>, &C)> = v.iter().map(|(k, x)| (k.bytes(), x)).collect();
                all.sort_by(|a, b| a.0.cmp(&b.0));
                for (k, x) in all {
                    o.extend(k);
                    x.write(o)
                }
            }
            C::Tag(n, x) => {
                head(o, 6, *n);
                x.write(o)
            }
            C::Yes(y) => o.push(0xf4 + *y as u8),
            C::Null => o.push(0xf6),
            C::F(x) => o.extend([&[0xfb][..], &x.to_be_bytes()].concat()),
        }
    }
    fn bytes(&self) -> Vec<u8> {
        let mut o = vec![];
        self.write(&mut o);
        o
    }
    /// One value and what follows it. Nothing that lies about its length or is nested without end is read.
    fn read(b: &[u8], deep: u32) -> Option<(C, &[u8])> {
        if deep > 32 {
            return None;
        }
        let (first, mut b) = (*b.first()?, &b[1..]);
        let (major, low) = (first >> 5, first & 31);
        let mut take = |n: usize| -> Option<&[u8]> {
            let x = b.get(..n)?;
            b = &b[n..];
            Some(x)
        };
        if major == 7 {
            let c = match low {
                20 | 21 => C::Yes(low == 21),
                25 => C::F(half(u16::from_be_bytes(take(2)?.try_into().ok()?))),
                26 => C::F(f32::from_be_bytes(take(4)?.try_into().ok()?) as f64),
                27 => C::F(f64::from_be_bytes(take(8)?.try_into().ok()?)),
                _ => C::Null,
            };
            return Some((c, b));
        }
        let n = match low {
            0..=23 => low as u64,
            24..=27 => take(1 << (low - 24))?.iter().fold(0u64, |a, x| a << 8 | *x as u64),
            31 if major > 1 && major < 6 => u64::MAX,
            _ => return None,
        };
        let endless = n == u64::MAX && low == 31;
        Some(match major {
            0 => (C::N(i64::try_from(n).ok()?), b),
            1 => (C::N(!i64::try_from(n).ok()?), b),
            2 | 3 => {
                let body = if endless {
                    let mut v = vec![];
                    while *b.first()? != 0xff {
                        let (x, rest) = C::read(b, deep + 1)?;
                        match x {
                            C::B(x) => v.extend(x),
                            C::T(x) => v.extend(x.into_bytes()),
                            _ => return None,
                        }
                        b = rest
                    }
                    b = &b[1..];
                    v
                } else {
                    let x = b.get(..usize::try_from(n).ok()?)?.to_vec();
                    b = &b[x.len()..];
                    x
                };
                (if major == 2 { C::B(body) } else { C::T(String::from_utf8(body).ok()?) }, b)
            }
            4 | 5 => {
                let mut v = vec![];
                let many = if major == 4 { n } else { n.saturating_mul(2) };
                while if endless { *b.first()? != 0xff } else { (v.len() as u64) < many } {
                    let (x, rest) = C::read(b, deep + 1)?;
                    v.push(x);
                    b = rest
                }
                if endless {
                    b = &b[1..]
                }
                let c = if major == 4 { C::A(v) } else { C::M(v.as_chunks::<2>().0.iter().map(|p| (p[0].clone(), p[1].clone())).collect()) };
                (c, b)
            }
            _ => {
                let (x, rest) = C::read(b, deep + 1)?;
                (C::Tag(n, x.into()), rest)
            }
        })
    }
    fn of(b: &[u8]) -> Option<C> {
        C::read(b, 0).map(|x| x.0)
    }
    fn get(&self, k: &str) -> &C {
        self.at(&t(k))
    }
    fn at(&self, k: &C) -> &C {
        match self {
            C::M(v) => v.iter().find(|x| x.0 == *k).map_or(&C::Null, |x| &x.1),
            _ => &C::Null,
        }
    }
    fn text(&self) -> &str {
        if let C::T(s) = self { s } else { "" }
    }
    fn list(&self) -> &[C] {
        if let C::A(v) = self { v } else { &[] }
    }
    fn raw(&self) -> &[u8] {
        if let C::B(b) = self { b } else { &[] }
    }
}
/// A number of 16 bits (RFC 8949, Appendix D).
fn half(h: u16) -> f64 {
    let (e, m) = ((h >> 10 & 31) as i32, (h & 1023) as f64);
    let v = match e {
        0 => m * 2f64.powi(-24),
        31 => if m == 0.0 { f64::INFINITY } else { f64::NAN },
        _ => (m + 1024.0) * 2f64.powi(e - 25),
    };
    if h & 0x8000 == 0 { v } else { -v }
}

// ------------------------------------------------------------------ JUMBF (11.5)
/// Types of boxes (Table 2, and the content types of ISO 19566-5, Annex B): four letters, and the end that all of them have.
fn kind(letters: &[u8; 4]) -> [u8; 16] {
    let mut k = *b"____\x00\x11\x00\x10\x80\x00\x00\xaa\x00\x38\x9b\x71";
    k[..4].copy_from_slice(letters);
    k
}
fn bx(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], name, body].concat()
}
/// A box of boxes: what it is, its label (requestable: 11.5.3.2), what is in it. `.0` is what a hash of it is made of (9.4.2.3).
fn jumb(of: &[u8; 4], label: &str, body: &[u8]) -> Vec<u8> {
    let d = [&kind(of)[..], &[3], label.as_bytes(), &[0]].concat();
    [bx(b"jumd", &d), body.to_vec()].concat()
}
fn boxes(mut b: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut v = vec![];
    while b.len() >= 8 {
        let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
        let (at, n) = match n {
            0 => (8, b.len()),
            1 => (16, b.get(8..16).map_or(0, |x| x.iter().fold(0usize, |a, y| a << 8 | *y as usize))),
            _ => (8, n),
        };
        let Some(body) = b.get(at..n) else { break };
        v.push((&b[4..8], body));
        b = &b[n..]
    }
    v
}
/// The label of a box of boxes, its type and what follows the description.
fn label(body: &[u8]) -> Option<(String, [u8; 4], Vec<&[u8]>)> {
    let all = boxes(body);
    let d = all.first().filter(|x| x.0 == b"jumd")?.1;
    let text = d.get(17..)?.split(|b| *b == 0).next()?;
    Some((String::from_utf8_lossy(text).into_owned(), d[..4].try_into().ok()?, all.iter().skip(1).map(|x| x.1).collect()))
}

// ------------------------------------------------------------------ the film (16.3.2, A.5)
/// The box with the credentials (A.5.1.1).
const UUID: [u8; 16] = [0xd8, 0xfe, 0xc3, 0xd6, 0x1b, 0x0e, 0x48, 0x3c, 0x92, 0x97, 0x58, 0x28, 0x87, 0x7e, 0xc4, 0x81];
/// Reads so many bytes from a place.
pub type ReadAt<'a> = &'a dyn Fn(&mut [u8], u64) -> std::io::Result<()>;
/// The boxes of a file: name, the first sixteen bytes behind it, place, size.
fn top(read: ReadAt, len: u64) -> std::io::Result<Vec<([u8; 4], [u8; 16], u64, u64)>> {
    let (mut v, mut at) = (vec![], 0u64);
    while at + 8 <= len {
        let mut h = [0u8; 24];
        let n = (len - at).min(24) as usize;
        read(&mut h[..n], at)?;
        let size = match u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64 {
            0 => len - at,
            1 => h[8..16].iter().fold(0u64, |a, x| a << 8 | *x as u64),
            n => n,
        };
        if size < 8 || size > len - at {
            return Err(std::io::Error::other("the boxes of the file do not fit into each other"));
        }
        v.push(([h[4], h[5], h[6], h[7]], h[8..24].try_into().unwrap_or_default(), at, size));
        at += size
    }
    Ok(v)
}
/// What is bound (16.3.2.2): every box that is not left out, its place in front of it.
fn hash(read: ReadAt, len: u64, out: &dyn Fn(&[u8; 4], &[u8; 16]) -> bool) -> std::io::Result<[u8; 32]> {
    let (mut s, mut buf) = (Sha256::default(), vec![0u8; 8 << 20]);
    for (name, next, at, size) in top(read, len)? {
        if out(&name, &next) {
            continue;
        }
        s.update(&at.to_be_bytes());
        let mut done = 0;
        while done < size {
            let n = (size - done).min(buf.len() as u64) as usize;
            read(&mut buf[..n], at + done)?;
            s.update(&buf[..n]);
            done += n as u64
        }
    }
    Ok(s.finish())
}
/// The exclusions that there always are (A.5.5).
fn left_out(name: &[u8; 4], next: &[u8; 16]) -> bool {
    name == b"uuid" && *next == UUID || name == b"mfra"
}

// ------------------------------------------------------------------ writing
/// Who signs: a key and its certificate, made for one file (13.5.1), and what it says.
pub struct Maker {
    key: keys::Key,
    certificate: Vec<u8>,
    ids: [String; 2],
    wanted: Wanted,
}
/// c2pa-kp-claimSigning (13.4.1), and id-kp-emailProtection, which older checkers ask for.
const PURPOSES: [&[u8]; 2] = [&[0x2b, 6, 1, 4, 1, 0x83, 0xe8, 0x5e, 2, 1], &[0x2b, 6, 1, 5, 5, 7, 3, 4]];
/// What the certificate calls the signer.
pub const SIGNER: &str = "Unknown person (key made by Pounce)";
fn uuid4() -> String {
    let mut b = unguessable::<16>();
    (b[6], b[8]) = (b[6] & 15 | 0x40, b[8] & 63 | 0x80);
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    [&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]].join("-")
}
impl Maker {
    pub fn new(wanted: Wanted) -> std::io::Result<Maker> {
        // a certificate that signs may not have signed itself: above it stands another one, whose key is gone when this function ends
        let (above, key) = (keys::Key::make(keys::Kind::P256)?, keys::Key::make(keys::Kind::P256)?);
        let name = |cn: &str| vec![("O".to_string(), SIGNER.to_string()), ("CN".to_string(), cn.to_string())];
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        // (whole days: of the hour nothing is said. It holds for thirty years: there is nobody who would make it anew)
        let day = now - now.rem_euclid(86400) - 86400;
        let w = keys::Wanted { of: &name("For one film"), from: &name("For one certificate"), valid: (day, day + 30 * 365 * 86400), authority: None, purposes: &PURPOSES };
        let certificate = keys::certificate(&key.public(), &w, &above)?;
        Ok(Maker { key, certificate, ids: [uuid4(), uuid4()], wanted })
    }
    fn assertions(&self, hash: &[u8; 32]) -> Vec<(&'static str, Vec<u8>)> {
        let w = &self.wanted;
        let agent = |n: &str| map(vec![("name", t(n))]);
        // a timeline is begun with nothing (16.4.1.2)
        let begun = map(vec![("action", t("c2pa.created")), ("digitalSourceType", t("http://c2pa.org/digitalsourcetype/empty")), ("softwareAgent", agent("Pounce"))]);
        let one = |d: &Did| {
            let mut m = vec![("action", t(d.action.as_str())), ("softwareAgent", agent(&d.by))];
            if !d.what.is_empty() {
                m.push(("description", t(d.what.as_str())))
            }
            if !d.source.is_empty() {
                m.push(("digitalSourceType", t(format!("{IPTC}{}", d.source))))
            }
            if !d.spans.is_empty() {
                let range = |(a, b): &(f64, f64)| map(vec![("type", t("temporal")), ("time", map(vec![("type", t("npt")), ("start", t(format!("{a:.3}"))), ("end", t(format!("{b:.3}")))]))]);
                m.push(("changes", C::A(vec![map(vec![("region", C::A(d.spans.iter().map(range).collect()))])])))
            }
            map(m)
        };
        // (what people did by hand is not listed: there may be more than this)
        let actions = map(vec![("actions", C::A([begun].into_iter().chain(w.did.iter().map(one)).collect())), ("allActionsIncluded", C::Yes(false))]);
        let exclusions = C::A(vec![
            map(vec![("xpath", t("/uuid")), ("data", C::A(vec![map(vec![("offset", C::N(8)), ("value", C::B(UUID.to_vec()))])]))]),
            map(vec![("xpath", t("/mfra"))]),
        ]);
        let bound = map(vec![("exclusions", exclusions), ("alg", t("sha256")), ("hash", C::B(hash.to_vec())), ("name", t("the whole movie"))]);
        let cbor = |l: &'static str, c: C| (l, jumb(b"cbor", l, &bx(b"cbor", &c.bytes())));
        let mut v = vec![cbor("c2pa.actions.v2", actions), cbor("c2pa.hash.bmff.v3", bound)];
        if !w.name.is_empty() {
            // the metadata assertion of CAWG: what a person says, which the signer does not answer for (10.2.2, gathered)
            let j = serde_json::json!({"@context": {"dc": "http://purl.org/dc/elements/1.1/"}, "dc:creator": [w.name]}).to_string();
            v.push(("cawg.metadata", jumb(b"json", "cawg.metadata", &bx(b"json", j.as_bytes()))))
        }
        v
    }
    /// The box with all of it, for a film of this hash. It is as long for every hash.
    pub fn boxed(&self, hash: &[u8; 32]) -> std::io::Result<Vec<u8>> {
        let urn = format!("urn:c2pa:{}", self.ids[0]);
        let parts = self.assertions(hash);
        let uri = |(l, b): &(&str, Vec<u8>)| map(vec![("url", t(format!("self#jumbf=c2pa.assertions/{l}"))), ("hash", C::B(sha256(b).to_vec()))]);
        let (said, own): (Vec<_>, Vec<_>) = parts.iter().partition(|p| p.0 == "cawg.metadata");
        let mut claim = vec![
            ("instanceID", t(format!("urn:uuid:{}", self.ids[1]))),
            ("claim_generator_info", map(vec![("name", t("Pounce")), ("version", t(self.wanted.version.as_str())), ("specVersion", t("2.5.0"))])),
            ("signature", t(format!("self#jumbf=/c2pa/{urn}/c2pa.signature"))),
            ("created_assertions", C::A(own.into_iter().map(uri).collect())),
            ("alg", t("sha256")),
        ];
        if !said.is_empty() {
            claim.push(("gathered_assertions", C::A(said.into_iter().map(uri).collect())))
        }
        let claim = map(claim).bytes();
        // ES256 (RFC 9053, 2.1) and the certificate (RFC 9360), both protected (13.5)
        let protected = C::M(vec![(C::N(1), C::N(-7)), (C::N(33), C::B(self.certificate.clone()))]).bytes();
        let signature = self.key.sign(&to_sign(&protected, &claim))?;
        let cose = C::Tag(18, C::A(vec![C::B(protected), C::M(vec![]), C::Null, C::B(signature)]).into()).bytes();
        let wrap = |of: &[u8; 4], l: &str, body: &[u8]| bx(b"jumb", &jumb(of, l, body));
        let store: Vec<u8> = parts.iter().flat_map(|p| bx(b"jumb", &p.1)).collect();
        let manifest = [wrap(b"c2as", "c2pa.assertions", &store), wrap(b"c2cl", "c2pa.claim.v2", &bx(b"cbor", &claim)), wrap(b"c2cs", "c2pa.signature", &bx(b"cbor", &cose))].concat();
        let all = wrap(b"c2pa", "c2pa", &wrap(b"c2ma", &urn, &manifest));
        // (A.5.1.2: no version, no flags; no auxiliary boxes)
        Ok(bx(b"uuid", &[&UUID[..], &[0; 4], b"manifest\0", &[0; 8], &all].concat()))
    }
    /// Writes it into the room that was left for it (a box of `boxed` of any hash) in a movie of this length.
    pub fn seal(&self, read: ReadAt, write: &dyn Fn(&[u8], u64) -> std::io::Result<()>, len: u64) -> std::io::Result<()> {
        let at = top(read, len)?.into_iter().find(|b| left_out(&b.0, &b.1) && &b.0 == b"uuid");
        let b = self.boxed(&hash(read, len, &left_out)?)?;
        match at {
            Some((_, _, at, size)) if size == b.len() as u64 => write(&b, at),
            _ => Err(std::io::Error::other("no room was left for the content credentials")),
        }
    }
}
/// What a signature is made of (RFC 9052, 4.4).
fn to_sign(protected: &[u8], claim: &[u8]) -> Vec<u8> {
    C::A(vec![t("Signature1"), C::B(protected.to_vec()), C::B(vec![]), C::B(claim.to_vec())]).bytes()
}
/// Where the source types of actions are described.
const IPTC: &str = "http://cv.iptc.org/newscodes/digitalsourcetype/";

// ------------------------------------------------------------------ reading
/// No credentials are longer.
const LONG: u64 = 64 << 20;
/// What a movie says of itself (the last of its manifests), and whether that holds. All of the file is read. None: it says nothing.
pub fn read(file: &Path) -> Result<Option<Found>> {
    use std::os::unix::fs::FileExt;
    let (f, len) = bounded::open(file)?;
    let at = |b: &mut [u8], o: u64| f.read_exact_at(b, o);
    let Ok(all) = top(&at, len) else { return Ok(None) };
    let Some((_, _, o, n)) = all.into_iter().find(|b| &b.0 == b"uuid" && b.1 == UUID) else { return Ok(None) };
    ensure!(n < LONG, "its content credentials are longer than any can be");
    let mut b = vec![0u8; n as usize];
    f.read_exact_at(&mut b, o)?;
    Ok(Some(judge(&b, &at, len).context("its content credentials cannot be read")?))
}
fn judge(b: &[u8], at: ReadAt, len: u64) -> Option<Found> {
    // (behind the box's head and its purpose stands the place of auxiliary boxes)
    let body = b.get(28..)?;
    let end = body.iter().position(|x| *x == 0)?;
    let store = boxes(body.get(end + 9..)?).into_iter().find(|x| x.0 == b"jumb")?.1;
    let last = label(store)?.2.into_iter().rfind(|m| label(m).is_some_and(|l| l.1.starts_with(b"c2m") || l.1 == *b"c2um"))?;
    let part = |of: &[u8; 4]| label(last)?.2.into_iter().find(|p| label(p).is_some_and(|l| l.1 == *of));
    let (assertions, claim, cose) = (label(part(b"c2as")?)?.2, label(part(b"c2cl")?)?.2.first().copied()?, label(part(b"c2cs")?)?.2.first().copied()?);
    let c = C::of(claim)?;
    let find = |l: &str| assertions.iter().find(|a| label(a).is_some_and(|x| x.0 == l)).copied();
    let within = |l: &str| find(l).and_then(|a| label(a)?.2.first().copied());
    // every assertion is what the claim has signed
    let listed = ["created_assertions", "gathered_assertions", "assertions"].into_iter().flat_map(|k| c.get(k).list());
    let mut same = true;
    for u in listed {
        let l = u.get("url").text().rsplit('/').next().unwrap_or("");
        same &= find(l).is_some_and(|a| sha256(a)[..] == *u.get("hash").raw())
    }
    let C::Tag(18, s) = C::of(cose)? else { return None };
    let (protected, open, signature) = (s.list().first()?.raw(), s.list().get(1)?, s.list().get(3)?.raw());
    let head = C::of(protected)?;
    let chain = [head.at(&C::N(33)), head.get("x5chain"), open.at(&C::N(33)), open.get("x5chain")].into_iter().find(|x| **x != C::Null)?;
    let certificate = keys::Certificate::read(if let C::A(v) = chain { v.first()?.raw() } else { chain.raw() }).ok()?;
    let signed = (*head.at(&C::N(1)) == C::N(-7)).then(|| same && certificate.signed(&to_sign(protected, claim), signature));
    let bound = ["c2pa.hash.bmff.v3", "c2pa.hash.bmff.v2"].into_iter().find_map(within).and_then(C::of);
    let whole = bound.and_then(|b| {
        let mut rules = vec![];
        for x in b.get("exclusions").list() {
            // (only whole boxes of the file are known here)
            let path = x.get("xpath").text().strip_prefix('/').filter(|p| p.len() == 4)?;
            let data = match x.get("data").list() {
                [] => None,
                [d] if *d.get("offset") == C::N(8) && d.get("value").raw().len() == 16 => Some(d.get("value").raw().to_vec()),
                _ => return None,
            };
            if [x.get("subset"), x.get("length"), x.get("version"), x.get("flags")].into_iter().any(|v| *v != C::Null) {
                return None;
            }
            rules.push((path.as_bytes().to_vec(), data))
        }
        let out = |name: &[u8; 4], next: &[u8; 16]| rules.iter().any(|r| r.0 == name && r.1.as_ref().is_none_or(|d| d == next));
        if *b.get("merkle") != C::Null || !matches!(b.get("alg").text(), "sha256" | "") {
            return None;
        }
        Some(hash(at, len, &out).is_ok_and(|h| h[..] == *b.get("hash").raw()))
    });
    let actions = ["c2pa.actions.v2", "c2pa.actions"].into_iter().find_map(within).and_then(C::of).unwrap_or(C::Null);
    let did = |a: &C| {
        let spans = a.get("changes").list().iter().flat_map(|c| c.get("region").list()).filter_map(|r| Some((r.get("time").get("start").text().parse().ok()?, r.get("time").get("end").text().parse().ok()?)));
        let by = a.get("softwareAgent");
        Did {
            action: a.get("action").text().into(),
            by: if by.text().is_empty() { by.get("name").text().into() } else { by.text().into() },
            source: a.get("digitalSourceType").text().rsplit('/').next().unwrap_or("").into(),
            what: a.get("description").text().into(),
            spans: spans.collect(),
        }
    };
    let info = c.get("claim_generator_info");
    let info = info.list().first().unwrap_or(info);
    let made_with = [info.get("name").text(), info.get("version").text()].join(" ").trim().to_string();
    let says = within("cawg.metadata").and_then(|j| serde_json::from_slice::<serde_json::Value>(j).ok());
    let name = says.map(|j| j["dc:creator"].as_array().map_or(j["dc:creator"].as_str().unwrap_or("").into(), |l| l.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")));
    let of = |k: &str| certificate.of.iter().find(|n| n.0 == k).map(|n| n.1.clone());
    Some(Found {
        made_with: if made_with.is_empty() { c.get("claim_generator").text().into() } else { made_with },
        signer: of("O").or_else(|| of("CN")).unwrap_or_default(),
        name: name.unwrap_or_default(),
        did: actions.get("actions").list().iter().map(did).collect(),
        whole,
        signed,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// RFC 8949, Appendix A.
    #[test]
    fn numbers_and_texts_are_written_as_published() {
        let hex = |c: &C| c.bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
        for (c, want) in [
            (C::N(0), "00"),
            (C::N(23), "17"),
            (C::N(24), "1818"),
            (C::N(1000), "1903e8"),
            (C::N(1_000_000_000_000), "1b000000e8d4a51000"),
            (C::N(-1), "20"),
            (C::N(-1000), "3903e7"),
            (C::Yes(true), "f5"),
            (C::Null, "f6"),
            (C::F(1.1), "fb3ff199999999999a"),
            (t("水"), "63e6b0b4"),
            (C::B(vec![1, 2, 3, 4]), "4401020304"),
            (C::A(vec![C::N(1), C::A(vec![C::N(2), C::N(3)])]), "8201820203"),
            (map(vec![("b", C::N(2)), ("a", C::N(1))]), "a2616101616202"),
            (C::Tag(1, C::N(1_363_896_240).into()), "c11a514b67b0"),
        ] {
            assert_eq!(hex(&c), want);
            assert_eq!(C::of(&c.bytes()), Some(match &c { C::M(v) => C::M(v.iter().rev().cloned().collect()), c => c.clone() }));
        }
        // (_ [1, "ab"]) without a length, and what lies
        assert_eq!(C::of(&[0x9f, 1, 0x7f, 0x61, b'a', 0x61, b'b', 0xff, 0xff]), Some(C::A(vec![C::N(1), t("ab")])));
        for b in [&[0x9b, 255, 255, 255, 255, 255, 255, 255, 255][..], &[0x5a, 255, 255, 255, 255], &[0x81; 400], &[], &[0x9f]] {
            assert_eq!(C::of(b), None);
        }
        assert_eq!((half(0x3c00), half(0xc400), half(0x0001)), (1.0, -4.0, 5.960464477539063e-8));
    }
}
