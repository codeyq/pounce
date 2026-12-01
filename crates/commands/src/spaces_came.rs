//! What is said when something from a file names colour spaces of one's own: a bin, a saved grade.
use pn_interchange::{Outcome, Warning};
use pn_model::own_spaces::{self, OwnSpace, Told};
use pn_model::*;

pub(crate) const NEW: &str = "colour spaces that are not in the library: the definitions in the file are used";
pub(crate) const OTHER: &str = "colour spaces of which the library has others of the name: those of the file are used";
pub(crate) const UNKNOWN: &str = "colour spaces that are not known here: others stand in for them";

/// As files of other applications say it.
pub(crate) fn lines(t: &Told) -> Vec<String> {
    [(Outcome::Assumed, NEW, &t.new), (Outcome::Assumed, OTHER, &t.other), (Outcome::Approximated, UNKNOWN, &t.unknown)]
        .into_iter()
        .filter(|x| !x.2.is_empty())
        .map(|(outcome, what, v)| Warning { outcome, what: what.into(), count: v.len(), first: v.join(", ") }.to_string())
        .collect()
}
/// A grade from a file, with the definitions that it carries: they are the project's from now on, and what is to be said is said.
pub(crate) fn with_grade(p: &mut Project, g: &Grade, carried: &[OwnSpace]) {
    let names = own_spaces::of_one_grade(g);
    let t = own_spaces::taken_with(carried, &names);
    lines(&t).into_iter().for_each(crate::value::warn);
    let mine: Vec<OwnSpace> = carried.iter().filter(|s| names.contains(&s.id)).cloned().collect();
    own_spaces::remember(p, &mine);
    own_spaces::came(p, names);
}
