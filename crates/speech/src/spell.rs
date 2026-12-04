//! Spelling, by the checker of macOS: on this Mac, with the dictionaries that are installed. Nothing is learnt and nothing is ignored for anybody else.
//! Who checks is [`Speller`]; the calls of AppKit are in `apple::spell`.
use std::sync::{Arc, OnceLock, RwLock};

pub use crate::apple::spell::{Apple, preferred};

/// A word that is in no dictionary: its characters in the text, and what may be meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Miss {
    pub from: usize,
    pub to: usize,
    pub word: String,
    pub guesses: Vec<String>,
}
pub trait Speller: Send + Sync {
    /// Languages that there are dictionaries of ("en", "en_GB", "de").
    fn languages(&self) -> Vec<String>;
    /// `language`: one of those.
    fn check(&self, text: &str, language: &str) -> Vec<Miss>;
}
fn current() -> &'static RwLock<Option<Arc<dyn Speller>>> {
    static S: OnceLock<RwLock<Option<Arc<dyn Speller>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
/// Another one for this process (tests); None = the one of macOS.
pub fn use_speller(s: Option<Arc<dyn Speller>>) {
    *current().write().unwrap_or_else(|e| e.into_inner()) = s
}
pub fn speller() -> Arc<dyn Speller> {
    current().read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| Arc::new(Apple))
}
/// The dictionary for a language: its own, that of its region, that of the language alone.
pub fn dictionary(language: &str) -> Option<String> {
    let all = speller().languages();
    let l = language.replace('-', "_");
    let base = l.split('_').next().unwrap_or("").to_string();
    let is = |x: &str| all.iter().find(|a| a.eq_ignore_ascii_case(x)).cloned();
    if base.is_empty() || crate::language::wide(&base) {
        return None;
    }
    is(&l).or_else(|| is(&base)).or_else(|| all.iter().find(|a| a.split('_').next() == Some(&base)).cloned())
}
/// What is misspelled in a text, without words that somebody knows.
pub fn check(text: &str, dictionary: &str, known: &[String]) -> Vec<Miss> {
    let knows = |w: &str| known.iter().any(|k| k.to_lowercase() == w.to_lowercase());
    speller().check(text, dictionary).into_iter().filter(|m| !knows(&m.word)).collect()
}
/// What is in none of several dictionaries; what may be meant is of all of them.
pub fn check_all(text: &str, dictionaries: &[String], known: &[String]) -> Vec<Miss> {
    let mut out: Option<Vec<Miss>> = None;
    for d in dictionaries {
        let here = check(text, d, known);
        out = Some(match out {
            None => here,
            Some(v) => v
                .into_iter()
                .filter_map(|mut m| {
                    let o = here.iter().find(|o| (o.from, o.to) == (m.from, m.to))?;
                    let more: Vec<String> = o.guesses.iter().filter(|g| !m.guesses.contains(g)).cloned().collect();
                    m.guesses.extend(more);
                    m.guesses.truncate(8);
                    Some(m)
                })
                .collect(),
        })
    }
    out.unwrap_or_default()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_checker_of_the_system() {
        let l = Apple.languages();
        assert!(l.iter().any(|x| x.starts_with("en")), "{l:?}");
        assert_eq!((dictionary("zh-Hans"), dictionary("ja"), dictionary("")), (None, None, None));
        let en = dictionary("en-US").unwrap();
        assert!(Apple.check("The quick brown fox jumps over the lazy dog.", &en).is_empty());
        // characters outside of the first plane in front of it, two in one text, at its ends
        let t = "Teh 🎬 valley is completly sielnt";
        let m = Apple.check(t, &en);
        assert_eq!(m.iter().map(|m| m.word.as_str()).collect::<Vec<_>>(), ["Teh", "completly", "sielnt"], "{m:?}");
        for x in &m {
            assert_eq!(t.chars().skip(x.from).take(x.to - x.from).collect::<String>(), x.word);
        }
        assert!(m[1].guesses.contains(&"completely".to_string()) && m[2].guesses.contains(&"silent".to_string()), "{m:?}");
        assert!(check("Saliimu is a lake", &en, &["saliimu".into()]).is_empty());
        assert_eq!(check("Saliimu is a lake", &en, &[]).len(), 1);
        if let Some(de) = dictionary("de") {
            assert!(Apple.check("Vor Sonnenaufgang ist das Tal vollkommen still.", &de).is_empty());
            assert!(!Apple.check("Before sunrise the valley was silent.", &de).is_empty(), "another language");
            // a word of one of two languages is a word
            let words = |d: &[String]| check_all("Sonnenaufgang sielnt sunrise Sonenaufgagn", d, &[]).into_iter().map(|m| m.word).collect::<Vec<_>>();
            assert_eq!(words(&[en.clone(), de.clone()]), ["sielnt", "Sonenaufgagn"]);
            assert_eq!((words(&[en.clone()]).len(), words(&[de.clone()]).len()), (3, 3));
        }
        assert!(Apple.check("", &en).is_empty());
    }
}
