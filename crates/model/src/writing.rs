//! What is written in a project (title-font-tools): the fonts that may be used in it, and words that are right though no dictionary has them.
use serde::{Deserialize, Serialize};

/// As many as are kept of each.
pub const MOST: usize = 10_000;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Writing {
    /// Families by their names; none = all may be used.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<String>,
    /// In alphabetical order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
}
impl Writing {
    pub fn allows(&self, font: &str) -> bool {
        self.fonts.is_empty() || font.is_empty() || self.fonts.iter().any(|f| f.eq_ignore_ascii_case(font))
    }
    /// Upper and lower case are the same; what is written with capitals on purpose is too.
    pub fn knows(&self, word: &str) -> bool {
        let w = word.to_lowercase();
        self.words.binary_search_by(|x| x.to_lowercase().as_str().cmp(&w)).is_ok()
    }
    pub fn teach(&mut self, word: &str, on: bool) -> bool {
        let w = word.trim();
        if w.is_empty() || w.chars().count() > 100 || on == self.knows(w) || on && self.words.len() >= MOST {
            return false;
        }
        if on {
            self.words.push(w.into())
        } else {
            let l = w.to_lowercase();
            self.words.retain(|x| x.to_lowercase() != l)
        }
        self.tidy();
        true
    }
    fn tidy(&mut self) {
        self.words.sort_by_key(|w| w.to_lowercase());
        self.words.dedup_by_key(|w| w.to_lowercase());
        let mut seen = std::collections::HashSet::new();
        self.fonts.retain(|f| !f.trim().is_empty() && seen.insert(f.to_lowercase()));
        self.words.truncate(MOST);
        self.fonts.truncate(MOST)
    }
    pub(crate) fn errors(&self) -> bool {
        let mut t = self.clone();
        t.repair();
        t != *self
    }
    pub(crate) fn repair(&mut self) {
        self.words.retain(|w| !w.trim().is_empty() && w.chars().count() <= 100);
        self.tidy()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_and_fonts() {
        let mut w = Writing::default();
        assert!(w.teach("Pounce", true) && w.teach("扑", true) && w.teach("äther", true) && !w.teach("pounce", true) && !w.teach("  ", true));
        assert!(w.knows("POUNCE") && w.knows("扑") && w.knows("Äther") && !w.knows("Poun"));
        assert!(w.teach("POUNCE", false) && !w.knows("pounce") && !w.errors());
        assert!(w.allows("Anything") && w.allows(""));
        w.fonts = vec!["Helvetica".into(), "helvetica".into(), " ".into()];
        assert!(w.errors());
        w.repair();
        assert!(w.fonts == ["Helvetica"] && w.allows("HELVETICA") && !w.allows("Arial") && w.allows(""));
    }
}
