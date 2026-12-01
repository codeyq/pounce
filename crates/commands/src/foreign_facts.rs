//! What a project says of its media that was not made on this Mac: the words of transcripts. They are used like any others, and what is found by them says
//! so: nobody here has listened. (Facts of pictures are measured on this Mac, and are in its own cache.)
use crate::*;
use std::collections::BTreeSet;
use std::path::PathBuf;

fn file(uuid: &str) -> Option<PathBuf> {
    let sound = !uuid.is_empty() && uuid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    sound.then(|| support_dir().join("Elsewhere").join(format!("{uuid}.json")))
}
fn sum(t: &pn_model::Transcript) -> String {
    format!("{:016x}", hash64(serde_json::to_string(t).unwrap_or_default().as_bytes(), 0x7e57))
}
fn read(uuid: &str) -> BTreeSet<String> {
    file(uuid).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
/// This Mac has had the project before: what is in it is as it left it, or as it was told then.
pub(crate) fn had(uuid: &str) -> bool {
    !pn_model::saves::projects_of(uuid).is_empty()
}
/// A project was opened that this Mac has not had: what it says was made elsewhere.
pub(crate) fn note(p: &Project) {
    let mut all = read(&p.uuid);
    let n = all.len();
    all.extend(p.media.values().flat_map(|m| m.transcripts.iter().map(|t| sum(t))));
    if all.len() > n {
        if let Some(f) = file(&p.uuid) {
            let r = std::fs::create_dir_all(f.parent().unwrap_or(&f)).map_err(AnyError::from).and_then(|()| Ok(write_atomic(&f, &serde_json::to_vec(&all)?)?));
            if let Err(e) = r {
                logw!("project", "{}: {e:#}", f.display())
            }
        }
    }
}
/// For an answer that rests on what was said: the media whose words came with the project.
pub(crate) fn told(p: &Project, ids: impl IntoIterator<Item = Id>, o: &mut Value) {
    let of = read(&p.uuid);
    if of.is_empty() {
        return;
    }
    let mut seen = BTreeSet::new();
    let l: Vec<String> = ids
        .into_iter()
        .filter(|i| seen.insert(*i))
        .filter_map(|i| p.media.get(&i))
        .filter(|m| m.transcripts.iter().any(|t| of.contains(&sum(t))))
        .map(|m| format!("media:{} {}", m.id, m.name))
        .collect();
    if !l.is_empty() {
        o["words_from_elsewhere"] = json!({"media": l, "note": "their transcripts came with the project and were not made on this Mac: transcribe(op=create) makes them here"});
    }
}
