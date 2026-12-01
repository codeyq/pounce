//! What was heard, kept by the content of the file and the recogniser: undoing a transcript and making it again does not listen again.
use crate::Language;
use crate::recognise::Progress;
use pn_base::*;
use std::path::PathBuf;

/// Where the result of one listening is. `hints` change what is heard.
pub fn path(fingerprint: u64, stream: u32, language: &Language, recogniser: &str, hints: &[String]) -> PathBuf {
    let key = format!("{recogniser}\n{}\n{}", language.locale, hints.join("\n"));
    cache_dir().join("transcripts").join(format!("{fingerprint:016x}-{stream}-{}-{:016x}.json", language.id, hash64(key.as_bytes(), 5)))
}
/// As far as it was heard; damaged files count as nothing.
pub fn load(p: &std::path::Path) -> Progress {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
pub fn save(p: &std::path::Path, x: &Progress) -> Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?
    }
    write_atomic(p, &serde_json::to_vec(x)?)
}
