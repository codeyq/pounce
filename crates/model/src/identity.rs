//! Which project a file holds, read from its beginning: also of a file whose end is missing, and of one that is large.
use serde_json::Value;
use std::path::{Path, PathBuf};

fn head_of(file: &Path) -> Option<String> {
    use std::io::Read;
    let mut head = vec![];
    std::fs::File::open(file).ok()?.take(64 << 10).read_to_end(&mut head).ok()?;
    Some(String::from_utf8_lossy(&head).into_owned())
}
/// The first value of a key. What is looked for stands at the beginning, before anything that could be called the same.
fn first(head: &str, key: &str) -> Option<Value> {
    let rest = head.split_once(&format!("\"{key}\""))?.1.trim_start().strip_prefix(':')?.trim_start();
    serde_json::Deserializer::from_str(rest).into_iter::<Value>().next()?.ok()
}
/// (uuid, name) of the project in a file, also of one whose end is missing.
pub fn identity(file: &Path) -> Option<(String, String)> {
    in_head(head_of(file)?)
}
/// The same of the bytes of one.
pub fn identity_of(bytes: &[u8]) -> Option<(String, String)> {
    in_head(String::from_utf8_lossy(&bytes[..bytes.len().min(64 << 10)]).into_owned())
}
fn in_head(head: String) -> Option<(String, String)> {
    ensure_format(&head).then_some(())?;
    let word = |k: &str| first(&head, k).and_then(|v| Some(v.as_str()?.to_string()));
    Some((word("uuid").filter(|u| !u.is_empty())?, word("name").unwrap_or_default()))
}
/// What an autosave says of itself: the file that it belongs to, when, by whom.
pub fn journal(autosave: &Path) -> Option<Value> {
    first(&head_of(autosave)?, "journal").filter(Value::is_object)
}
/// The file that an autosave belongs to; None = the project had none, or an older version wrote the autosave.
pub fn belongs_to(autosave: &Path) -> Option<PathBuf> {
    crate::unsaved::read(autosave)?.of
}
fn ensure_format(head: &str) -> bool {
    head.trim_start().starts_with('{') && head.split_once("\"format\"").is_some_and(|(_, r)| r.trim_start().trim_start_matches(':').trim_start().starts_with("\"pounce\""))
}
