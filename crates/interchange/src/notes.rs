//! What happened to the parts of a document or a timeline that could not be taken over exactly as they were (E-3).
use serde::Serialize;
use std::collections::HashMap;
use std::fmt::Display;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Not carried over.
    Dropped,
    /// Carried over, not exactly.
    Approximated,
    /// Carried where only Pounce reads it back; other applications ignore it.
    Private,
    /// Not stated by the document: the stated assumption was used.
    Assumed,
    /// Invalid in the document: corrected.
    Repaired,
}
/// One kind of loss with how often it happened and where it happened first.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Warning {
    pub outcome: Outcome,
    pub what: String,
    pub count: usize,
    pub first: String,
}
impl Display for Warning {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let verb = match self.outcome {
            Outcome::Dropped => "not carried over",
            Outcome::Approximated => "approximated",
            Outcome::Private => "only Pounce reads this back",
            Outcome::Assumed => "assumed",
            Outcome::Repaired => "repaired",
        };
        write!(f, "{verb}: {}", self.what)?;
        match (self.count, self.first.is_empty()) {
            (0 | 1, true) => Ok(()),
            (0 | 1, false) => write!(f, " ({})", self.first),
            (n, true) => write!(f, " ({n}×)"),
            (n, false) => write!(f, " ({n}×, first: {})", self.first),
        }
    }
}

/// Distinct kinds kept; a hostile document cannot grow the report without bound.
const MAX_KINDS: usize = 400;
/// Collects warnings, one per kind, in order of first occurrence.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    list: Vec<Warning>,
    index: HashMap<(Outcome, String), usize>,
    more: usize,
}
impl Notes {
    /// `what` names the kind and must not contain per-item details; those go into `at`.
    pub fn add(&mut self, outcome: Outcome, what: &str, at: impl Display) {
        self.add_many(outcome, what, 1, at)
    }
    pub fn add_many(&mut self, outcome: Outcome, what: &str, count: usize, at: impl Display) {
        let what = clip(what, 240);
        if let Some(&i) = self.index.get(&(outcome, what.clone())) {
            self.list[i].count += count;
        } else if self.list.len() < MAX_KINDS {
            self.index.insert((outcome, what.clone()), self.list.len());
            self.list.push(Warning { outcome, what, count, first: clip(&at.to_string(), 160) });
        } else {
            self.more += count;
        }
    }
    pub fn dropped(&mut self, what: &str, at: impl Display) {
        self.add(Outcome::Dropped, what, at)
    }
    pub fn approximated(&mut self, what: &str, at: impl Display) {
        self.add(Outcome::Approximated, what, at)
    }
    pub fn assumed(&mut self, what: &str, at: impl Display) {
        self.add(Outcome::Assumed, what, at)
    }
    pub fn repaired(&mut self, what: &str, at: impl Display) {
        self.add(Outcome::Repaired, what, at)
    }
    pub fn into_vec(mut self) -> Vec<Warning> {
        if self.more > 0 {
            self.list.push(Warning {
                outcome: Outcome::Dropped,
                what: "further kinds of warnings".into(),
                count: self.more,
                first: String::new(),
            });
        }
        self.list
    }
}
/// At most `max` bytes, on a character boundary, one line.
pub(crate) fn clip(s: &str, max: usize) -> String {
    let one_line = s.replace(['\n', '\r', '\t'], " ");
    if one_line.len() <= max {
        return one_line;
    }
    let end = (0..=max).rev().find(|i| one_line.is_char_boundary(*i)).unwrap_or(0);
    format!("{}…", &one_line[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aggregates_and_bounds() {
        let mut n = Notes::default();
        n.dropped("grade", "V1 'a'");
        n.dropped("grade", "V1 'b'");
        n.assumed("grade", "");
        for i in 0..1000 {
            n.repaired(&format!("kind {i}"), "");
        }
        let v = n.into_vec();
        assert_eq!(v.len(), MAX_KINDS + 1);
        assert_eq!(v[0].to_string(), "not carried over: grade (2×, first: V1 'a')");
        assert_eq!(v[1].to_string(), "assumed: grade");
        assert_eq!(clip("日本語", 4), "日…");
    }
}
