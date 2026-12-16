//! Key delivery messages (SMPTE ST 430-1, in the envelope of ST 430-3): the keys of a composition, sealed for one device of one cinema, good from one moment to another.
//! Elements and their order are those of the published schemas (SMPTE-430-1-2006-KDM.xsd, SMPTE-430-3-2006-ETM.xsd); what is sealed is laid out as ClairMeta (BSD) reads it
//! by ST 430-1 (7.2.3 of 2023). Interop messages differ in names alone and are not written.
use crate::crypt::ContentKey;
use crate::sign::{self, DSIG, Part, Signer};
use crate::xml::escape;
use crate::{Id, Ids, base64};
use pn_base::sys::keys::{Certificate, Key, said};
use std::io;

const ETM: &str = "http://www.smpte-ra.org/schemas/430-3/2006/ETM";
const KDM: &str = "http://www.smpte-ra.org/schemas/430-1/2006/KDM";
const TYPE: &str = "http://www.smpte-ra.org/430-1/2006/KDM#kdm-key-type";
/// What the sealed block of a SMPTE message begins with (ST 430-1:2023, 7.2.3, Structure ID).
const STRUCTURE: [u8; 16] = [0xf1, 0xdc, 0x12, 0x44, 0x60, 0x16, 0x9a, 0x0e, 0x85, 0xbc, 0x30, 0x06, 0x42, 0xf8, 0x66, 0xab];
/// Any device may play it (ST 430-1, the thumbprint of "assume trust"): the SHA-1 of nothing.
const ANYBODY: &str = "2jmj7l5rSw0yVb/vlWAYkK/YBwk=";

pub struct Message<'a> {
    pub cpl: Id,
    pub title: &'a str,
    pub keys: &'a [ContentKey],
    /// Unix seconds: the keys are good from the first to the second.
    pub window: (i64, i64),
    /// Of the device that plays it.
    pub to: &'a Certificate,
    pub by: &'a Signer,
    pub issued: i64,
}
fn date(t: i64) -> String {
    crate::date(crate::utc(t))
}
impl Message<'_> {
    /// Why it cannot be made, in words.
    pub fn problem(&self) -> Option<String> {
        let (a, b) = self.window;
        match () {
            _ if self.keys.is_empty() => Some("the package has no keys: it is not encrypted".into()),
            _ if a >= b => Some("the keys would be good until before they are good: the end comes after the beginning".into()),
            _ if !self.to.rsa => Some(format!("the certificate {} has no key of RSA: a device of a cinema has one", said(&self.to.of))),
            _ if self.to.bits != sign::BITS => Some(sign::short(self.to)),
            _ if self.to.authority => Some(format!("the certificate {} signs others and belongs to no device: choose that of the server, not of its maker", said(&self.to.of))),
            _ if a < self.to.valid.0 || b > self.to.valid.1 => {
                Some(format!("the certificate of the device is good from {} to {}: the keys cannot be good for longer", &date(self.to.valid.0)[..10], &date(self.to.valid.1)[..10]))
            }
            _ => self.by.problem(self.issued),
        }
    }
    /// The message, signed.
    pub fn write(&self) -> io::Result<String> {
        if let Some(p) = self.problem() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, p));
        }
        let mut ids = Ids::new(pn_base::sys::unguessable());
        let (from, to) = (date(self.window.0), date(self.window.1));
        let ids_of: String = self.keys.iter().map(|k| format!("            <TypedKeyId>\n              <KeyType scope=\"{TYPE}\">{}</KeyType>\n              <KeyId>{}</KeyId>\n            </TypedKeyId>\n", k.kind, k.id.urn())).collect();
        let mut sealed = String::new();
        for k in self.keys {
            let b = [&STRUCTURE[..], &self.by.chain[0].thumbprint(), &self.cpl.0, k.kind.as_bytes(), &k.id.0, from.as_bytes(), to.as_bytes(), k.secret()].concat();
            let v = base64(&self.to.seal(&b)?);
            sealed += &format!(
                "    <enc:EncryptedKey>\n      <enc:EncryptionMethod Algorithm=\"http://www.w3.org/2001/04/xmlenc#rsa-oaep-mgf1p\">\n        <dsig:DigestMethod Algorithm=\"{DSIG}sha1\"/>\n      </enc:EncryptionMethod>\n      \
                 <enc:CipherData>\n        <enc:CipherValue>{v}</enc:CipherValue>\n      </enc:CipherData>\n    </enc:EncryptedKey>\n"
            )
        }
        let title = escape(self.title);
        let doc = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<DCinemaSecurityMessage xmlns=\"{ETM}\" xmlns:dsig=\"{DSIG}\" xmlns:enc=\"http://www.w3.org/2001/04/xmlenc#\">\n  \
             <AuthenticatedPublic Id=\"ID_AuthenticatedPublic\">\n    <MessageId>{}</MessageId>\n    <MessageType>{TYPE}</MessageType>\n    \
             <AnnotationText>{title}</AnnotationText>\n    <IssueDate>{}</IssueDate>\n    <Signer>{}</Signer>\n    <RequiredExtensions>\n      <KDMRequiredExtensions xmlns=\"{KDM}\">\n        \
             <Recipient>\n          <X509IssuerSerial>{}</X509IssuerSerial>\n          <X509SubjectName>{}</X509SubjectName>\n        </Recipient>\n        \
             <CompositionPlaylistId>{}</CompositionPlaylistId>\n        <ContentTitleText>{title}</ContentTitleText>\n        \
             <ContentKeysNotValidBefore>{from}</ContentKeysNotValidBefore>\n        <ContentKeysNotValidAfter>{to}</ContentKeysNotValidAfter>\n        \
             <AuthorizedDeviceInfo>\n          <DeviceListIdentifier>{}</DeviceListIdentifier>\n          <DeviceList>\n            <CertificateThumbprint>{ANYBODY}</CertificateThumbprint>\n          \
             </DeviceList>\n        </AuthorizedDeviceInfo>\n        <KeyIdList>\n{ids_of}        </KeyIdList>\n      </KDMRequiredExtensions>\n    </RequiredExtensions>\n    \
             <NonCriticalExtensions/>\n  </AuthenticatedPublic>\n  <AuthenticatedPrivate Id=\"ID_AuthenticatedPrivate\">\n{sealed}  </AuthenticatedPrivate>\n</DCinemaSecurityMessage>\n",
            ids.fresh().urn(),
            date(self.issued),
            sign::issuer_serial(&self.by.chain[0], "dsig:", ""),
            sign::issuer_serial(self.to, "dsig:", ""),
            escape(&said(&self.to.of)),
            self.cpl.urn(),
            ids.fresh().urn(),
        );
        let part = |id: &'static str, is: &'static dyn Fn(&str) -> bool| Part { uri: id, is, sha256: true, enveloped: false };
        sign::sign(&doc, self.by, &[part("#ID_AuthenticatedPublic", &|t| t.starts_with("AuthenticatedPublic")), part("#ID_AuthenticatedPrivate", &|t| t.starts_with("AuthenticatedPrivate"))], true)
    }
}
/// What a device finds in a message.
#[derive(Debug)]
pub struct Opened {
    pub cpl: Id,
    pub title: String,
    pub keys: Vec<ContentKey>,
    /// Unix seconds.
    pub window: (i64, i64),
}
/// A device with this key opens a message at a moment. Why it does not, in words.
pub fn open(doc: &str, key: &Key, now: i64) -> Result<Opened, String> {
    let signer = sign::check(doc)?;
    let root = crate::xml::parse(doc)?;
    let req = root.child("AuthenticatedPublic").and_then(|a| a.child("RequiredExtensions")).and_then(|r| r.child("KDMRequiredExtensions")).ok_or("this is no key delivery message")?;
    let cpl = Id::parse(&req.text_of("CompositionPlaylistId")).ok_or("it names no composition")?;
    let mut keys = vec![];
    let mut window = None;
    for e in root.child("AuthenticatedPrivate").into_iter().flat_map(|p| p.all("EncryptedKey")) {
        let v = e.child("CipherData").map(|c| c.text_of("CipherValue")).and_then(|v| crate::unbase64(&v)).ok_or("a key is damaged")?;
        let b = key.open(&v).ok_or("it was made for another device")?;
        if b.len() != 138 || b[16..36] != signer.thumbprint()[..] || b[36..52] != cpl.0 {
            return Err("what is sealed in it is not what it says".into());
        }
        let text = |a: usize, n: usize| std::str::from_utf8(&b[a..a + n]).unwrap_or("").to_string();
        // (the window that is sealed counts, not the one that anybody can write)
        let w = (unix(&text(72, 25)).ok_or("a time in it cannot be read")?, unix(&text(97, 25)).ok_or("a time in it cannot be read")?);
        if window.replace(w).is_some_and(|o| o != w) {
            return Err("its keys are good at different times".into());
        }
        let id = Id(b[56..72].try_into().unwrap_or_default());
        keys.push(ContentKey::of(id, &text(52, 4), b[122..138].try_into().unwrap_or_default()).ok_or("a key of a kind that is not known")?)
    }
    let window = window.ok_or("it has no keys")?;
    if now < window.0 {
        return Err(format!("its keys are good from {} on", date(window.0)));
    }
    if now >= window.1 {
        return Err(format!("its keys were good until {}", date(window.1)));
    }
    Ok(Opened { cpl, title: req.text_of("ContentTitleText"), keys, window })
}
/// Days of a month of the Gregorian calendar; 0 of a month that is none.
pub fn days_in(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}
/// Seconds since 1970 of "2026-12-05T10:00:00+01:00" (xs:dateTime as ST 430-1 writes it). None of a day, an hour or a zone that the calendar and the clock do
/// not have: nothing is moved into the next month or day.
pub fn unix(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b).filter(|t| t.bytes().all(|x| x.is_ascii_digit()))?.parse::<i64>().ok();
    let (y, m, d, h, min, sec) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let at = |i: usize, c: u8| s.as_bytes().get(i) == Some(&c);
    if !(at(4, b'-') && at(7, b'-') && at(10, b'T') && at(13, b':') && at(16, b':')) || !(1..=days_in(y, m)).contains(&d) || h > 23 || min > 59 || sec > 59 {
        return None;
    }
    let y2 = y - (m <= 2) as i64;
    let (era, yoe) = (y2.div_euclid(400), y2.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    let zone = match s.get(19..)? {
        "" | "Z" => 0,
        z if z.len() == 6 && matches!(z.as_bytes()[0], b'+' | b'-') && at(22, b':') => {
            let (zh, zm) = (n(20, 22)?, n(23, 25)?);
            if zh > 14 || zm > 59 {
                return None;
            }
            (if z.starts_with('-') { -1 } else { 1 }) * (zh * 3600 + zm * 60)
        }
        _ => return None,
    };
    Some(days * 86400 + h * 3600 + min * 60 + sec - zone)
}
