//! A project whose file nobody reads without its key (core-revert-readonly): what is written of it is sealed (AES-256, and a mark over all of it), the key lies in the
//! keychain of the person. Whatever Pounce writes of such a project is (its file, its older states, its unsaved work); what it makes for others (a package, a bin, a list)
//! is as it always was.
use pn_base::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// The main number of a file that is sealed: a version that knows nothing of it refuses the file, and writes nothing over it.
pub const VERSION: u32 = 2;
const SERVICE: &str = "Pounce project key";
/// Keys of this process: those that were asked for, and (tests) those that go nowhere else.
static KEYS: Mutex<Option<HashMap<String, [u8; 64]>>> = Mutex::new(None);
static NO_KEYCHAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Keys stay in this process (tests: nothing is left in the keychain of whoever runs them).
#[doc(hidden)]
pub fn keep_keys_here() {
    NO_KEYCHAIN.store(true, std::sync::atomic::Ordering::Relaxed)
}
/// As if this were another Mac.
#[doc(hidden)]
pub fn forget_keys() {
    *KEYS.lock().unwrap_or_else(|e| e.into_inner()) = None
}
fn known(id: &str) -> Option<[u8; 64]> {
    KEYS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(id).copied()
}
fn learn(id: &str, key: [u8; 64]) {
    KEYS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(id.into(), key);
}
fn store(id: &str, key: &[u8; 64], name: &str) -> Result<()> {
    if !NO_KEYCHAIN.load(std::sync::atomic::Ordering::Relaxed) {
        sys::keychain::set(SERVICE, id, &format!("Pounce: {name}"), key).map_err(|e| anyhow!("the key could not be kept: {e}"))?;
    }
    learn(id, *key);
    Ok(())
}
fn key(id: &str) -> Result<[u8; 64]> {
    if let Some(k) = known(id) {
        return Ok(k);
    }
    let missing = || format!("its key ({id}) is not in the keychain of this Mac: project(op=open, recovery=...) opens it with the recovery code that was shown when it was locked");
    ensure!(!NO_KEYCHAIN.load(std::sync::atomic::Ordering::Relaxed), "{}", missing());
    let k = sys::keychain::get(SERVICE, id).map_err(|e| anyhow!("its key cannot be had: {e}"))?.with_context(missing)?;
    let k: [u8; 64] = k.try_into().ok().with_context(missing)?;
    learn(id, k);
    Ok(k)
}
/// A new key, in the keychain. Its name, and the code that opens the project where that keychain is not.
pub fn new_key(name: &str) -> Result<(String, String)> {
    let key = sys::unguessable::<64>();
    let id: String = name_of(&key);
    store(&id, &key, name)?;
    Ok((id, code(&key)))
}
/// A key is called by what it is: a code that is wrong is known at once.
fn name_of(key: &[u8; 64]) -> String {
    sys::hmac(key, &[b"name"])[..8].iter().map(|b| format!("{b:02x}")).collect()
}
fn code(key: &[u8; 64]) -> String {
    base64_encode(key)
}
/// The code of a project that is open here.
pub fn recovery(id: &str) -> Result<String> {
    Ok(code(&key(id)?))
}
/// A code that somebody has kept: the key is in the keychain of this Mac from now on.
pub fn recover(recovery: &str, name: &str) -> Result<String> {
    let k = of_code(recovery)?;
    let id = name_of(&k);
    store(&id, &k, name)?;
    Ok(id)
}
fn of_code(recovery: &str) -> Result<[u8; 64]> {
    base64_decode(recovery.trim()).ok().and_then(|k| <[u8; 64]>::try_from(k).ok()).context("this is no recovery code: it has 88 characters")
}
/// The same for the file that it is to open: kept only when it is that file's code (what it seals is what was written with it); nothing else goes into the
/// keychain.
pub fn recover_for(recovery: &str, file: &Path) -> Result<String> {
    let k = of_code(recovery)?;
    let id = name_of(&k);
    let text = pn_base::bounded::text(file, pn_base::bounded::PROJECT).with_context(|| format!("cannot read {}", file.display()))?;
    let v = envelope(&text)?.with_context(|| format!("{} is not locked: it needs no recovery code", file.display()))?;
    let word = |k: &str| v["sealed"][k].as_str().unwrap_or("").to_string();
    let (_, m) = halves(&k);
    let iv = base64_decode(&word("iv")).unwrap_or_default();
    let data = base64_decode(&word("data")).unwrap_or_default();
    let mark = sys::hmac(m, &[v["uuid"].as_str().unwrap_or("").as_bytes(), &iv, &data]);
    ensure!(word("key") == id && base64_decode(&word("mark")).is_ok_and(|x| x[..] == mark[..]), "this recovery code is not that of {}: nothing was kept", file.display());
    store(&id, &k, &file_stem(&file.to_string_lossy()))?;
    Ok(id)
}
fn halves(k: &[u8; 64]) -> ([u8; 32], &[u8]) {
    let mut e = [0; 32];
    e.copy_from_slice(&k[..32]);
    (e, &k[32..])
}
/// The same text gives the same bytes, under one key: the place where it begins is made of it.
fn wrap(text: &str, id: &str, uuid: &str, about: Option<&Value>) -> Result<String> {
    let k = key(id)?;
    let (e, m) = halves(&k);
    let mut iv = [0; 16];
    iv.copy_from_slice(&sys::hmac(m, &[b"iv", text.as_bytes()])[..16]);
    let data = sys::aes(true, &e, &iv, text.as_bytes()).context("it cannot be sealed")?;
    let mark = sys::hmac(m, &[uuid.as_bytes(), &iv, &data]);
    let mut o = serde_json::Map::new();
    if let Some(a) = about {
        o.insert("journal".into(), a.clone());
    }
    o.extend([("format".to_string(), json!("pounce")), ("version".into(), json!(VERSION)), ("uuid".into(), json!(uuid)), ("name".into(), json!(""))]);
    o.insert("sealed".into(), json!({"key": id, "iv": base64_encode(&iv), "mark": base64_encode(&mark), "data": base64_encode(&data)}));
    Ok(serde_json::to_string_pretty(&Value::Object(o))?)
}
pub(crate) fn seal(text: String, p: &crate::Project) -> Result<String> {
    match &p.sealed {
        None => Ok(text),
        Some(id) => wrap(&text, id, &p.uuid, None),
    }
}
pub(crate) fn seal_journal(text: Vec<u8>, about: &Value, p: &crate::Project) -> Result<Vec<u8>> {
    match &p.sealed {
        None => Ok(text),
        Some(id) => Ok(wrap(std::str::from_utf8(&text)?, id, &p.uuid, Some(about))?.into_bytes()),
    }
}
/// One line of something that is kept of a project beside its file (the log of calls), sealed as that is.
pub fn line(text: &str, id: &str, uuid: &str) -> Result<String> {
    let v: Value = serde_json::from_str(&wrap(text, id, uuid, None)?)?;
    Ok(json!({"uuid": uuid, "sealed": v["sealed"]}).to_string())
}
/// What such a line says; None: it is none, or its key is not here.
pub fn line_opened(v: &Value) -> Option<String> {
    if !v["sealed"]["data"].is_string() {
        return None;
    }
    let whole = json!({"format": "pounce", "version": VERSION, "uuid": v["uuid"], "sealed": v["sealed"]});
    opened(&whole.to_string()).ok().flatten().map(|x| x.0)
}
/// A file that Pounce keeps of a project (an older state, a copy of a timeline, work that is in no file) and that was written before the project was locked: locked
/// with its key as it is, and of the same moment.
pub fn lock(file: &Path, id: &str) -> Result<()> {
    let text = pn_base::bounded::text(file, pn_base::bounded::PROJECT).with_context(|| format!("cannot read {}", file.display()))?;
    if envelope(&text)?.is_some() {
        return Ok(());
    }
    let v: Value = serde_json::from_str(&text)?;
    let out = wrap(&text, id, v["uuid"].as_str().unwrap_or(""), v.get("journal").filter(|j| j.is_object()))?;
    let at = std::fs::metadata(file)?.modified()?;
    write_atomic(file, out.as_bytes())?;
    // (when it was kept is when it was written)
    std::fs::File::options().write(true).open(file)?.set_modified(at).map_err(Into::into)
}
/// What a file of a project says, whether it is locked or not; None: it is locked, and its key is not here.
pub fn read(text: &str) -> Option<std::borrow::Cow<'_, str>> {
    match opened(text).ok()? {
        Some((t, _)) => Some(t.into()),
        None => Some(text.into()),
    }
}
/// What is sealed is so in its first kilobytes: it is not looked for in all of a large file. A file that has what is sealed and is not as a sealed file is
/// written (any byte of its frame that is another one) is damaged: it is no project of before, and nothing of it is read.
fn envelope(s: &str) -> Result<Option<Value>> {
    let mut end = s.len().min(64 << 10);
    while !s.is_char_boundary(end) {
        end -= 1
    }
    if !s[..end].contains("\"sealed\"") {
        return Ok(None);
    }
    let Ok(v) = serde_json::from_str::<Value>(s) else { return Ok(None) };
    if !v["sealed"].is_object() {
        return Ok(None);
    }
    ensure!(v["format"] == "pounce" && v["version"] == VERSION && v["sealed"]["data"].is_string(), "the file is damaged: what is sealed in it cannot be read (it is not as a locked project is written)");
    Ok(Some(v))
}
/// What is sealed is in it (also where that is damaged).
pub fn is(file: &Path) -> bool {
    pn_base::bounded::text(file, pn_base::bounded::PROJECT).is_ok_and(|s| !matches!(envelope(&s), Ok(None)))
}
/// The text of a file, and the name of its key when it was sealed.
pub(crate) fn opened(s: &str) -> Result<Option<(String, String)>> {
    let Some(v) = envelope(s)? else { return Ok(None) };
    let word = |k: &str| v["sealed"][k].as_str().unwrap_or("").to_string();
    let bytes = |k: &str| base64_decode(&word(k)).context("the file is damaged: what is sealed in it cannot be read");
    let id = word("key");
    let k = key(&id).context("the project is locked")?;
    let (e, m) = halves(&k);
    let iv: [u8; 16] = bytes("iv")?.try_into().ok().context("the file is damaged: what is sealed in it cannot be read")?;
    let data = bytes("data")?;
    let mark = sys::hmac(m, &[v["uuid"].as_str().unwrap_or("").as_bytes(), &iv, &data]);
    ensure!(mark[..] == bytes("mark")?[..], "the file is damaged: what is sealed in it is not what was written");
    let text = sys::aes(false, &e, &iv, &data).context("the file is damaged: what is sealed in it cannot be read")?;
    Ok(Some((String::from_utf8(text).ok().context("the file is damaged: what is sealed in it is no text")?, id)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_its_key_opens_it() {
        keep_keys_here();
        let (id, code) = new_key("Film").unwrap();
        let p = crate::Project { uuid: "0123456789abcdef".into(), sealed: Some(id.as_str().into()), name: "Secret".into(), ..Default::default() };
        let text = crate::serialize::project_bytes(&p, None).unwrap();
        assert!(!text.contains("Secret") && text.contains("\"version\": 2"), "{text}");
        assert_eq!(crate::serialize::project_bytes(&p, None).unwrap(), text, "the same bytes");
        let (plain, k) = opened(&text).unwrap().unwrap();
        assert!(plain.contains("Secret") && k == id);
        assert_eq!(crate::identity::identity_of(text.as_bytes()).unwrap().0, p.uuid, "whose it is, is known without it");
        let q = crate::serialize::project_from_str(&text, None).unwrap();
        assert_eq!((q.name.as_str(), q.sealed.as_deref()), ("Secret", Some(id.as_str())));
        // changed anywhere, or of another project
        for (a, b) in [("\"data\": \"", "\"data\": \"AAAA"), ("0123456789abcdef", "0123456789abcdee"), ("\"iv\": \"", "\"iv\": \"BBBB")] {
            let e = crate::serialize::project_from_str(&text.replacen(a, b, 1), None).unwrap_err();
            assert!(format!("{e:#}").contains("damaged"), "{e:#}");
        }
        // unsaved work of it
        let j = crate::serialize::journal_bytes(&json!({"path": "/x"}), &p).unwrap();
        let t = String::from_utf8(j).unwrap();
        assert!(!t.contains("Secret") && t.starts_with("{") && t.contains("\"journal\""));
        assert!(opened(&t).unwrap().unwrap().0.contains("Secret"));
        // a line of its log
        let l = line("{\"text\": \"Secret\"}", &id, &p.uuid).unwrap();
        assert!(!l.contains("Secret") && !l.contains('\n'));
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(line_opened(&v).unwrap(), "{\"text\": \"Secret\"}");
        assert!(line_opened(&json!({"tool": "x"})).is_none());
        // another Mac: named, and opened with the code
        forget_keys();
        let e = format!("{:#}", crate::serialize::project_from_str(&text, None).unwrap_err());
        assert!(e.contains(&id) && e.contains("recovery"), "{e}");
        for bad in ["", "x", "AAAA"] {
            assert!(recover(bad, "").is_err());
        }
        let other = base64_encode(&[7; 64]);
        assert_ne!(recover(&other, "").unwrap(), id, "a key of something else");
        assert!(crate::serialize::project_from_str(&text, None).is_err());
        assert_eq!(recover(&code, "Film").unwrap(), id);
        assert!(crate::serialize::project_from_str(&text, None).is_ok());
    }
}
