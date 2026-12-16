//! Keys of encrypted packages for cinemas (out-dcp-kdm), and who signs them. They lie in the keychain of the person and nowhere else: not in projects, settings, logs or
//! reports. What opens a package for a cinema is a key delivery message, made here for the certificate that the cinema gave, for the days that it may play the film.
use pn_base::sys::keychain;
use pn_base::*;
use pn_media::{CinemaId, ContentKey, Signer, Vault};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Names in the keychain: of the keys of a package (by the id of its playlist), of the signer.
const KEYS: &str = "Pounce cinema keys";
const SIGNER: &str = "Pounce cinema signer";
/// What Cargo starts touches no keychain: secrets stay in the process.
static HERE: Mutex<Option<HashMap<(String, String), Vec<u8>>>> = Mutex::new(None);
fn put(service: &str, account: &str, label: &str, secret: &[u8]) -> Result<()> {
    if person::is_of_cargo() {
        HERE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert((service.into(), account.into()), secret.into());
        return Ok(());
    }
    keychain::set(service, account, label, secret).map_err(|e| anyhow!("{e}"))
}
fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>> {
    if person::is_of_cargo() {
        return Ok(HERE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(&(service.into(), account.into())).cloned());
    }
    keychain::get(service, account).map_err(|e| anyhow!("{e}"))
}
/// Who signs the packages and messages of this Mac: made once, with nobody's name; made again where the one that was kept is one that no cinema takes now
/// (over, or with names that Pounce once wrote otherwise than cinemas read them). What it signed before stays signed: every document has its chain in it.
fn signer() -> Result<Signer> {
    if let Some(b) = get(SIGNER, "signer")? {
        let v: Value = serde_json::from_slice(&b)?;
        let key = base64_decode(v["key"].as_str().unwrap_or(""))?;
        let s = Signer::of(v["chain"].as_str().unwrap_or("").as_bytes(), sys::keys::to_pem(&key, "RSA PRIVATE KEY").as_bytes())?;
        // (a day ahead: it signs what is rendered now)
        if s.problem(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) + 86400).is_none() && s.names_printable() {
            return Ok(s);
        }
    }
    let s = Signer::make()?;
    let (chain, key) = s.secret();
    put(SIGNER, "signer", "Pounce: signs packages for cinemas", json!({"chain": chain, "key": base64_encode(&key)}).to_string().as_bytes())?;
    Ok(s)
}
fn keep(cpl: CinemaId, title: &str, keys: &[ContentKey]) -> Result<()> {
    let all: Vec<Value> = keys.iter().map(|k| json!([k.kind, k.id.to_string(), base64_encode(k.secret())])).collect();
    put(KEYS, &cpl.to_string(), &format!("Pounce: {title}"), json!(all).to_string().as_bytes())
}
/// What an encrypted package is written with. None: it is not to be.
pub(crate) fn vault(on: bool) -> Result<Option<Arc<Vault>>> {
    Ok(if on { Some(Arc::new(Vault { signer: signer().context("who signs the package cannot be had from the keychain")?, keep: Box::new(keep), keys_of: Box::new(keys) })) } else { None })
}
/// The playlists of a package: (id, title, whether it is encrypted).
pub fn playlists(package: &Path) -> Result<Vec<(CinemaId, String, bool)>> {
    let mut v = vec![];
    let dir = std::fs::read_dir(package).with_context(|| format!("{} is no folder that can be read", package.display()))?;
    for f in dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))) {
        let Ok(t) = bounded::text(&f, bounded::DOCUMENT) else { continue };
        if !t.contains("CompositionPlaylist") {
            continue;
        }
        let between = |a: &str, b: &str| t.split_once(a).and_then(|x| x.1.split_once(b)).map(|x| x.0.trim().to_string());
        let id = between("<Id>", "</Id>").and_then(|i| CinemaId::parse(&i));
        v.extend(id.map(|i| (i, plain_text(&between("<ContentTitleText>", "</ContentTitleText>").unwrap_or_default()), t.contains("<KeyId>"))))
    }
    ensure!(!v.is_empty(), "{} is no package for cinemas: no playlist lies in it", package.display());
    Ok(v)
}
fn plain_text(s: &str) -> String {
    ["&lt;", "&gt;", "&quot;", "&apos;", "&amp;"].iter().zip(["<", ">", "\"", "'", "&"]).fold(s.to_string(), |s, (a, b)| s.replace(a, b))
}
/// Keys of a package that was made on this Mac.
fn keys(cpl: CinemaId) -> Result<Vec<ContentKey>> {
    let b = get(KEYS, &cpl.to_string())?.with_context(|| format!("the keys of the composition {cpl} are not in the keychain of this Mac: a message is made on the Mac that has rendered the package"))?;
    let v: Vec<(String, String, String)> = serde_json::from_slice(&b)?;
    let one = |(kind, id, key): &(String, String, String)| ContentKey::of(CinemaId::parse(id)?, kind, base64_decode(key).ok()?.try_into().ok()?);
    v.iter().map(one).collect::<Option<_>>().context("the keys of this package cannot be read from the keychain")
}
/// What a message is made for.
pub struct Asked<'a> {
    pub package: &'a Path,
    /// The certificate of the device that plays it (a file of PEM or DER).
    pub certificate: &'a Path,
    /// Certificates and the private key of somebody else who signs; None: this Mac's own.
    pub signer: Option<(PathBuf, PathBuf)>,
    /// Unix seconds.
    pub window: (i64, i64),
}
/// A message that was made.
pub struct Made {
    pub text: String,
    pub title: String,
    /// Whose device.
    pub device: String,
    pub keys: usize,
    pub cpl: String,
}
/// The device of a certificate (a file of PEM or DER, perhaps with its chain) as it names itself, and its thumbprint (SHA-1 of it, as hex): whom keys go to.
/// The name is the maker's to write: as the person is asked about it, it is one line, and what hides or turns the line round is written out
/// (`plain::line`): what it says of a file or a certificate stands on the line before the real ones.
pub fn device(certificate: &Path) -> Result<(String, String)> {
    let b = bounded::read(certificate, 1 << 20)?;
    let all = sys::keys::Certificate::all(&b).map_err(|e| anyhow!("{e}"))?;
    let c = all.iter().find(|c| !c.authority).or(all.first()).context("no certificate")?;
    Ok((plain::line(&sys::keys::said(&c.of)), c.thumbprint().iter().map(|b| format!("{b:02x}")).collect()))
}
/// A key delivery message for the device of a certificate.
pub fn message(a: &Asked) -> Result<Made> {
    let file = |p: &Path, what: &str| bounded::read(p, 1 << 20).with_context(|| format!("{what} {} cannot be read", p.display()));
    let all = playlists(a.package)?;
    let (cpl, title, _) = all.iter().find(|p| p.2).with_context(|| format!("{} is not encrypted: every cinema can play it", a.package.display()))?.clone();
    let keys = keys(cpl)?;
    let to = sys::keys::Certificate::all(&file(a.certificate, "the certificate")?).map_err(|e| anyhow!("{}: {e}", a.certificate.display()))?;
    // (a file may have the whole chain: the device is the one that signs nobody)
    let to = to.iter().find(|c| !c.authority).or(to.first()).context("no certificate")?;
    let by = match &a.signer {
        Some((c, k)) => Signer::of(&file(c, "the certificate")?, &file(k, "the private key")?).map_err(|e| anyhow!("{e}"))?,
        None => signer()?,
    };
    let issued = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let m = pn_media::kdm::Message { cpl, title: &title, keys: &keys, window: a.window, to, by: &by, issued };
    if let Some(p) = m.problem() {
        bail!("{p}")
    }
    Ok(Made { text: m.write()?, title: title.clone(), device: sys::keys::said(&to.of), keys: keys.len(), cpl: cpl.to_string() })
}
