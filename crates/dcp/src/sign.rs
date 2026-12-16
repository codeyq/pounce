//! Signatures of the documents of cinemas (W3C XML Signature of 2002, Canonical XML 1.0; ST 429-7 6.12 and 6.13, ST 429-8 5.9 and 5.10), and who signs: a chain of
//! certificates with a key of RSA (ST 430-2). Keys are the system's (`pn_base::sys::keys`).
use crate::base64;
use crate::xml::escape;
use pn_base::sys::keys::{self, Certificate, Key, Kind, Name};
use pn_base::sys::tls::sha256;
use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

pub const DSIG: &str = "http://www.w3.org/2000/09/xmldsig#";
const C14N: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
const RSA_SHA256: &str = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256";

// ------------------------------------------------------------------ canonical XML
fn plain(s: &str) -> String {
    ["&lt;", "&gt;", "&quot;", "&apos;", "&amp;"].iter().zip(["<", ">", "\"", "'", "&"]).fold(s.to_string(), |s, (a, b)| s.replace(a, b))
}
fn in_text(s: &str) -> String {
    plain(s).replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\r', "&#xD;")
}
fn in_value(s: &str) -> String {
    let s = plain(s).replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    s.replace('\t', "&#x9;").replace('\n', "&#xA;").replace('\r', "&#xD;")
}
/// What is signed of a document: an element (the first for which `is` holds, by its tag), without those that `not` names. Of documents that are written here and what is
/// like them: no DTD, no CDATA, no comments. None: there is no such element.
pub fn canonical(doc: &str, is: &dyn Fn(&str) -> bool, not: &str) -> Option<String> {
    type Names = BTreeMap<String, String>;
    let (mut out, mut rest) = (String::new(), doc);
    // of every open element: names in its scope, those that were written, whether it is written
    let mut open: Vec<(Names, Names, bool)> = vec![(Names::new(), Names::new(), false)];
    let mut skip = 0usize;
    while let Some(at) = rest.find('<') {
        let inside = open.last().is_some_and(|o| o.2) && skip == 0;
        if inside {
            out += &in_text(&rest[..at])
        }
        rest = &rest[at..];
        if rest.starts_with("<?") {
            rest = &rest[rest.find("?>")? + 2..];
            continue;
        }
        // (the writer escapes > in values)
        let end = rest.find('>')?;
        let (tag, after) = (&rest[1..end], &rest[end + 1..]);
        rest = after;
        if let Some(name) = tag.strip_prefix('/') {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let was = open.pop()?;
            if was.2 {
                out += &format!("</{}>", name.trim());
                if !open.last()?.2 {
                    return Some(out);
                }
            }
            continue;
        }
        let empty = tag.ends_with('/');
        let tag = tag.trim_end_matches('/').trim();
        let (name, mut left) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        if skip > 0 || name == not && open.last()?.2 {
            skip += !empty as usize;
            continue;
        }
        let (mut attrs, mut scope) = (vec![], open.last()?.0.clone());
        while let Some((k, v)) = left.split_once('=') {
            let v = v.trim_start();
            let q = v.chars().next()?;
            let n = v[1..].find(q)?;
            match k.trim() {
                "xmlns" => _ = scope.insert(String::new(), v[1..1 + n].into()),
                k if k.starts_with("xmlns:") => _ = scope.insert(k[6..].into(), v[1..1 + n].into()),
                k => attrs.push((k.to_string(), v[1..1 + n].to_string())),
            }
            left = v[n + 2..].trim_start()
        }
        let inside = open.last()?.2 || is(tag);
        let mut written = open.last()?.1.clone();
        if inside {
            out += &format!("<{name}");
            for (p, uri) in scope.iter().filter(|(p, u)| open.last().is_none_or(|o| o.1.get(*p) != Some(u))) {
                out += &if p.is_empty() { format!(" xmlns=\"{}\"", in_value(uri)) } else { format!(" xmlns:{p}=\"{}\"", in_value(uri)) }
            }
            written = scope.clone();
            // (by the name space of their prefix, those without one first)
            attrs.sort_by_key(|(k, _)| k.split_once(':').map_or((String::new(), k.clone()), |(p, n)| (scope.get(p).cloned().unwrap_or_default(), n.into())));
            for (k, v) in &attrs {
                out += &format!(" {k}=\"{}\"", in_value(v))
            }
            out.push('>')
        }
        if !empty {
            open.push((scope, written, inside));
        } else if inside {
            out += &format!("</{name}>");
            if !open.last()?.2 {
                return Some(out);
            }
        }
    }
    None
}

// ------------------------------------------------------------------ who signs
/// What every certificate of a cinema has (SMPTE ST 430-2:2006, Table 2; 6.2 of 2017 as ClairMeta (BSD) checks it): a key of RSA of 2048 bits, signed
/// with SHA-256 and RSA.
pub const BITS: usize = 2048;
pub const SIGNED_WITH: &str = "sha256WithRSAEncryption";
/// Why no cinema takes a certificate of this key, in words.
pub fn short(c: &Certificate) -> String {
    format!("the certificate {} has a key of RSA of {} bits: cinemas take keys of {BITS} bits alone (SMPTE ST 430-2)", keys::said(&c.of), c.bits)
}
/// What keeps every cinema from taking what a certificate of a signer signs, whenever it is (its key and how it was signed), in words.
fn unfit(c: &Certificate) -> Option<String> {
    match () {
        _ if !c.rsa => Some(format!("the certificate {} has no key of RSA: cinemas take keys of RSA of {BITS} bits alone (SMPTE ST 430-2)", keys::said(&c.of))),
        _ if c.bits != BITS => Some(short(c)),
        _ if c.algorithm != SIGNED_WITH => {
            Some(format!("the certificate {} is signed with {}: cinemas take certificates signed with {SIGNED_WITH} alone (SMPTE ST 430-2)", keys::said(&c.of), c.algorithm))
        }
        _ => None,
    }
}
/// A certificate with its key, and those that it stands on, the last one first.
#[derive(Clone)]
pub struct Signer {
    pub chain: Vec<Certificate>,
    key: Arc<Key>,
}
impl std::fmt::Debug for Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Signer({})", keys::said(&self.chain[0].of))
    }
}
impl PartialEq for Signer {
    fn eq(&self, o: &Signer) -> bool {
        self.chain == o.chain
    }
}
impl Signer {
    /// One of one's own: three certificates of ST 430-2 (a root, one between, the one that signs), with nobody's name. They are good for twenty years.
    pub fn make() -> io::Result<Signer> {
        let keys: Vec<Key> = (0..3).map(|_| Key::make(Kind::Rsa)).collect::<io::Result<_>>()?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let day = now - now.rem_euclid(86400) - 86400;
        // (the qualifier of a name is the mark of its key; a name that signs content begins with its role)
        let name = |k: &Key, cn: &str| -> Name {
            [("O", "Pounce"), ("OU", "Cinema packages"), ("CN", cn), ("dnQualifier", &base64(&keys::thumb_of_key(&k.public())))].map(|(a, b)| (a.to_string(), b.to_string())).to_vec()
        };
        let names = [name(&keys[0], ".Pounce root"), name(&keys[1], ".Pounce intermediate"), name(&keys[2], "CS.Pounce")];
        let mut chain = vec![];
        for (k, over, authority) in [(0, 0, Some(3)), (1, 0, Some(2)), (2, 1, None)] {
            // (each lies within the time of the one above)
            let w = keys::Wanted { of: &names[k], from: &names[over], valid: (day + k as i64, day + 20 * 365 * 86400 - k as i64), authority, purposes: &[] };
            chain.insert(0, Certificate::read(&keys::certificate(&keys[k].public(), &w, &keys[over])?)?)
        }
        Ok(Signer { chain, key: Arc::new(keys.into_iter().next_back().ok_or_else(|| io::Error::other("no key"))?) })
    }
    /// Of files: certificates (PEM, in any order) and the private key of one of them. What is missing or does not fit is said.
    pub fn of(certificates: &[u8], key: &[u8]) -> io::Result<Signer> {
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        let key = Key::rsa_of_file(key)?;
        let mut all = Certificate::all(certificates)?;
        let at = all.iter().position(|c| c.is_of(&key)).ok_or_else(|| bad("the private key belongs to none of these certificates"))?;
        let mut chain = vec![all.swap_remove(at)];
        loop {
            let l = chain.last().ok_or_else(|| bad("no certificate"))?;
            // (what no cinema takes is said as such, before anything is looked for above it: a signature of SHA-1 is one that is not checked here)
            if let Some(why) = unfit(l) {
                return Err(bad(&why));
            }
            let Some(k) = all.iter().position(|c| l.is_from(c)) else { break };
            chain.push(all.swap_remove(k))
        }
        let last = chain.last().ok_or_else(|| bad("no certificate"))?;
        if !last.is_from(last) {
            return Err(bad(&format!("the certificate above {} is missing: a cinema asks for all of them up to the root", keys::said(&last.of))));
        }
        Ok(Signer { chain, key: Arc::new(key) })
    }
    /// Why no cinema takes what it signs at this moment (Unix seconds), in words: a certificate of its chain is not good then, or is of a key or a signature
    /// that no cinema takes.
    pub fn problem(&self, at: i64) -> Option<String> {
        let day = |t: i64| crate::date(crate::utc(t))[..10].to_string();
        self.chain.iter().find_map(|c| {
            unfit(c).or_else(|| {
                (!(c.valid.0..=c.valid.1).contains(&at)).then(|| {
                    format!(
                        "the certificate {} that signs is good from {} to {}: no cinema takes what it signs on {}; renew it, or leave signer out and this Mac signs",
                        keys::said(&c.of),
                        day(c.valid.0),
                        day(c.valid.1),
                        day(at)
                    )
                })
            })
        })
    }
    /// Its names are written as cinemas read them (`Certificate::names_printable`).
    pub fn names_printable(&self) -> bool {
        self.chain.iter().all(Certificate::names_printable)
    }
    /// What keeps it: for a keychain, and nothing else.
    pub fn secret(&self) -> (String, Vec<u8>) {
        (self.chain.iter().map(|c| keys::to_pem(&c.der, "CERTIFICATE")).collect(), self.key.secret())
    }
}
/// `X509IssuerSerial`, as every document names a certificate.
pub fn issuer_serial(c: &Certificate, p: &str, between: &str) -> String {
    format!("<{p}X509IssuerName>{}</{p}X509IssuerName>{between}<{p}X509SerialNumber>{}</{p}X509SerialNumber>", escape(&keys::said(&c.from)), c.serial)
}
/// A part that is signed: where it is named, how it is found, with which digest.
pub struct Part<'a> {
    pub uri: &'a str,
    pub is: &'a dyn Fn(&str) -> bool,
    pub sha256: bool,
    /// It holds its own signature.
    pub enveloped: bool,
}
/// Puts a signature of these parts into a document, before the end of its root element.
pub fn sign(doc: &str, by: &Signer, parts: &[Part], comments: bool) -> io::Result<String> {
    if let Some(why) = by.problem(crate::unix_now()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    }
    let bad = || io::Error::other("the document cannot be signed");
    let end = doc.rfind("</").ok_or_else(bad)?;
    let mark = |k: usize| format!("@digest{k}@");
    let of = |p: &Part, k: usize| {
        let t = if p.enveloped { format!("<dsig:Transforms><dsig:Transform Algorithm=\"{DSIG}enveloped-signature\"/></dsig:Transforms>") } else { String::new() };
        let d = if p.sha256 { "http://www.w3.org/2001/04/xmlenc#sha256" } else { "http://www.w3.org/2000/09/xmldsig#sha1" };
        format!("<dsig:Reference URI=\"{}\">{t}<dsig:DigestMethod Algorithm=\"{d}\"/><dsig:DigestValue>{}</dsig:DigestValue></dsig:Reference>", p.uri, mark(k))
    };
    let refs: String = parts.iter().enumerate().map(|(k, p)| of(p, k)).collect();
    let chain: String = by.chain.iter().map(|c| format!("<dsig:X509Data><dsig:X509IssuerSerial>{}</dsig:X509IssuerSerial><dsig:X509Certificate>{}</dsig:X509Certificate></dsig:X509Data>", issuer_serial(c, "dsig:", ""), base64(&c.der))).collect();
    let how = if comments { format!("{C14N}#WithComments") } else { C14N.into() };
    let signature = format!(
        "  <dsig:Signature xmlns:dsig=\"{DSIG}\"><dsig:SignedInfo><dsig:CanonicalizationMethod Algorithm=\"{how}\"/><dsig:SignatureMethod Algorithm=\"{RSA_SHA256}\"/>{refs}</dsig:SignedInfo>\
         <dsig:SignatureValue>@signature@</dsig:SignatureValue><dsig:KeyInfo>{chain}</dsig:KeyInfo></dsig:Signature>\n"
    );
    let mut out = [&doc[..end], &signature, &doc[end..]].concat();
    let whole = out.clone();
    for (k, p) in parts.iter().enumerate() {
        let c = canonical(&whole, p.is, if p.enveloped { "dsig:Signature" } else { "" }).ok_or_else(bad)?;
        let d = if p.sha256 { sha256(c.as_bytes()).to_vec() } else { crate::sha1::sha1(c.as_bytes()).to_vec() };
        out = out.replace(&mark(k), &base64(&d))
    }
    let info = canonical(&out, &|t| t.starts_with("dsig:SignedInfo"), "").ok_or_else(bad)?;
    Ok(out.replace("@signature@", &base64(&by.key.sign(info.as_bytes())?)))
}
/// Why a document is not what somebody signed, in words; whose certificate stands at the beginning of the chain otherwise.
pub fn check(doc: &str) -> Result<Certificate, String> {
    let root = crate::xml::parse(doc)?;
    let s = root.child("Signature").ok_or("it is not signed")?;
    let info = s.child("SignedInfo").ok_or("its signature says nothing")?;
    let chain: Vec<Certificate> = s.child("KeyInfo").into_iter().flat_map(|k| k.all("X509Data")).filter_map(|x| Certificate::read(&crate::unbase64(&x.text_of("X509Certificate"))?).ok()).collect();
    let first = chain.first().ok_or("no certificate stands in its signature")?;
    if !chain.windows(2).all(|w| w[0].is_from(&w[1])) || !chain.last().is_some_and(|c| c.is_from(c)) {
        return Err("the certificates of its signature are no chain".into());
    }
    for r in info.all("Reference") {
        let id = r.attr("URI").unwrap_or("").trim_start_matches('#').to_string();
        let is = |t: &str| id.is_empty() || t.contains(&format!("Id=\"{id}\""));
        let prefix = s.qname.clone();
        let c = canonical(doc, &is, if id.is_empty() { &prefix } else { "" }).ok_or("a part that is signed is missing")?;
        let sha = r.child("DigestMethod").and_then(|d| d.attr("Algorithm")).unwrap_or("").ends_with("sha256");
        let d = if sha { sha256(c.as_bytes()).to_vec() } else { crate::sha1::sha1(c.as_bytes()).to_vec() };
        if crate::unbase64(&r.text_of("DigestValue")) != Some(d) {
            return Err("it was changed since it was signed".into());
        }
    }
    let q = info.qname.clone();
    let c = canonical(doc, &|t| t.starts_with(&q), "").ok_or("its signature says nothing")?;
    let v = crate::unbase64(&s.text_of("SignatureValue")).unwrap_or_default();
    if first.signed(c.as_bytes(), &v) { Ok(first.clone()) } else { Err("its signature is not that of its certificate".into()) }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Canonical XML 1.0, as its examples 3.3 and 3.4 have it, as far as they are of documents like these; and an element by itself (its names stand with it).
    #[test]
    fn documents_have_one_form() {
        let all = |d: &str| canonical(d, &|_| true, "").unwrap();
        assert_eq!(all("<?xml version=\"1.0\"?>\n<doc>\n   <e1   />\n   <e3   name = \"elem3\"   id=\"elem3\"   />\n</doc>\n"), "<doc>\n   <e1></e1>\n   <e3 id=\"elem3\" name=\"elem3\"></e3>\n</doc>");
        let d = "<doc xmlns=\"http://a\" xmlns:b=\"http://b\"><x b:attr=\"1\" z='2 &amp; &quot;'/><b:y xmlns:b=\"http://b\">a &gt; &apos;b&apos;</b:y></doc>";
        assert_eq!(all(d), "<doc xmlns=\"http://a\" xmlns:b=\"http://b\"><x z=\"2 &amp; &quot;\" b:attr=\"1\"></x><b:y>a &gt; 'b'</b:y></doc>");
        assert_eq!(canonical(d, &|t| t.starts_with("b:y"), "").unwrap(), "<b:y xmlns=\"http://a\" xmlns:b=\"http://b\">a &gt; 'b'</b:y>");
        assert_eq!(canonical(d, &|_| true, "x").unwrap(), "<doc xmlns=\"http://a\" xmlns:b=\"http://b\"><b:y>a &gt; 'b'</b:y></doc>");
        assert_eq!(canonical(d, &|t| t == "none", ""), None);
    }
    #[test]
    fn what_is_signed_stays_as_it_is() {
        let by = Signer::make().unwrap();
        let doc = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<A xmlns=\"http://a\">\n  <Id>1 &amp; 2</Id>\n  <E/>\n</A>\n";
        let s = sign(doc, &by, &[Part { uri: "", is: &|_| true, sha256: false, enveloped: true }], false).unwrap();
        assert_eq!(check(&s).unwrap(), by.chain[0]);
        for (a, b) in [("1 &amp; 2", "1 &amp; 3"), ("<E/>", "<F/>"), ("enveloped-signature", "enveloped-signaturE"), ("CN=CS.Pounce", "CN=CS.pounce")] {
            assert!(s.contains(a) || a.starts_with("CN"), "{a}");
            assert!(!s.contains(a) || check(&s.replacen(a, b, 1)).is_err(), "{a}");
        }
        assert!(check(doc).is_err());
        // a chain of files, in any order; a key that is not theirs; one that is missing
        let (pem, key) = by.secret();
        let mut parts: Vec<&str> = pem.split_inclusive("-----END CERTIFICATE-----\n").collect();
        parts.reverse();
        let k = keys::to_pem(&key, "RSA PRIVATE KEY");
        assert_eq!(Signer::of(parts.concat().as_bytes(), k.as_bytes()).unwrap(), by);
        assert!(Signer::of(parts[1..].concat().as_bytes(), k.as_bytes()).unwrap_err().to_string().contains("is missing"));
        let other = keys::to_pem(&Key::make(Kind::Rsa).unwrap().secret(), "RSA PRIVATE KEY");
        assert!(Signer::of(pem.as_bytes(), other.as_bytes()).unwrap_err().to_string().contains("none of these"));
    }
}
