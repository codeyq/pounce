//! What a film draws with that is neither in its file nor named there by a path: the templates of its HTML graphics, which each Mac keeps in its own library
//! of graphics under their keys (`pn_media::web::ograf`). Whatever way a film goes to another place, they go along: one list (`keys`), of which everything
//! that writes a film for another place takes what goes with it (`of`: an archive, a package, a hand-off, a job for another Mac), and which every film
//! that is read asks for what lies beside it and is not here yet (`taken`, told by `pn_model::serialize` of every film: opened, opened beside another one,
//! merged, come home, shared). Tests that walk the ways: commands `along.rs`.
use pn_media::web::ograf;
use pn_model::Project;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The folder beside a film that holds them, each in a folder of its own (`dir`).
pub const FOLDER: &str = "Graphics";
/// The folder of the graphic `key` beside a film.
pub fn dir(key: &str) -> String {
    format!("{FOLDER}/{}", key.trim_start_matches(ograf::OGRAF))
}
/// The graphics of a film, by their keys, wherever it holds one: on its tracks, in what was rendered in place and comes back (`MediaItem::original`), in the
/// variants of a story, in compositions, and in its named states. They are found in what the film says (a key is nothing that anything else says), so that
/// no place can be forgotten.
pub fn keys(p: &Project) -> BTreeSet<String> {
    serde_json::to_string(p).map(|t| keys_in(&t)).unwrap_or_default()
}
fn keys_in(text: &str) -> BTreeSet<String> {
    // a text that is a key and nothing else: "ograf:" and 16 digits; a node of a composition says "gen." before it
    const DIGITS: usize = 16;
    let key = |at: usize| {
        let before = &text[..at];
        let (k, rest) = text[at..].split_at_checked(ograf::OGRAF.len() + DIGITS)?;
        let is = (before.ends_with('"') || before.ends_with("\"gen.")) && rest.starts_with('"') && k[ograf::OGRAF.len()..].bytes().all(|b| b.is_ascii_hexdigit());
        is.then(|| k.to_string())
    };
    text.match_indices(ograf::OGRAF).filter_map(|(at, _)| key(at)).collect()
}
/// What goes along with a film.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Along {
    /// Files: the way below the folder of the film (or inside of a package), and where each lies on this Mac.
    pub files: Vec<(String, PathBuf)>,
    /// Graphics whose template is not in the library of this Mac: their keys, and why.
    pub missing: Vec<(String, String)>,
}
/// What goes along with the film `p`.
pub fn of(p: &Project) -> Along {
    let mut a = Along::default();
    for key in keys(p) {
        match ograf::kept(&key) {
            // (by the names that the template's files have: its modules name each other so, and its note begins with a dot)
            Ok((from, files)) => a.files.extend(files.into_iter().map(|f| (format!("{}/{f}", dir(&key)), from.join(f)))),
            Err(e) => a.missing.push((key, format!("{e:#}"))),
        }
    }
    a
}
/// Of a film that was read and lies at `film`: what lies beside it comes into the library of this Mac where it is not there yet, so that its graphics
/// draw. What is said of what could not come.
pub fn taken(p: &Project, film: &Path) -> Vec<String> {
    if let Some(at) = film.parent() {
        super::package::analyses_of(p, at)
    }
    let Some(at) = film.parent().filter(|d| d.join(FOLDER).is_dir()) else { return vec![] };
    let here = keys(p).into_iter().map(|k| (at.join(dir(&k)), k)).filter(|x| x.0.is_dir());
    here.filter_map(|(d, k)| ograf::take_in(&d, &k).err()).map(|e| format!("{e:#}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A key is found wherever a film says one, and nowhere else.
    #[test]
    fn keys_are_found_wherever_they_are_said() {
        let t = r#"{"generator": "ograf:0123456789abcdef", "kind":"gen.ograf:00000000000000aa", "a": {"r": "ograf:fedcba9876543210"}, "notes": "see ograf:1111111111111111, and \"ograf:2222222222222222\"", "x": "ograf:short", "y": "ograf:333333333333333g", "z": "ograf:4444444444444444x"}"#;
        assert_eq!(keys_in(t).into_iter().collect::<Vec<_>>(), ["ograf:00000000000000aa", "ograf:0123456789abcdef", "ograf:fedcba9876543210"]);
    }
}
