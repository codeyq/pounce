//! External mattes: the key of a node that is the picture of another medium ("media:7" in its parameters, as the picture of a transition is). An item and not a
//! file: it is found again, archived and counted as used like every other.
use crate::model::*;
use pn_base::*;
use std::sync::Arc;

/// Parameter of `schemas::node()`.
pub const MATTE: &str = "matte";
/// What of its picture is the key, by index of `matte_channel`.
pub const CHANNELS: &[&str] = &["luma", "alpha", "red", "green", "blue"];

/// The medium of a node's key.
pub fn matte(n: &Node) -> Option<Id> {
    if n.kind != NodeType::Corrector {
        return None;
    }
    let s = n.params.text(MATTE).trim();
    s.strip_prefix("media:").unwrap_or(s).parse().ok().filter(|i| *i != 0)
}
pub fn set_matte(n: &mut Node, id: Option<Id>) {
    match id {
        Some(i) => n.params.set_text(MATTE, &format!("media:{i}")),
        None => n.params.reset(MATTE),
    }
}
pub fn of_grade(g: &Grade) -> impl Iterator<Item = Id> + '_ {
    g.nodes.iter().filter_map(matte)
}
/// Of the grade that is in use and of its versions.
pub fn of_clip(c: &Clip) -> impl Iterator<Item = Id> + '_ {
    c.grade.iter().chain(&c.versions).flat_map(|g| of_grade(g))
}
/// Every matte gets another id; None takes it away. A grade without one is left alone.
pub fn map(g: &mut Arc<Grade>, to: &mut dyn FnMut(Id) -> Option<Id>) {
    if of_grade(g).next().is_none() {
        return;
    }
    for n in &mut Arc::make_mut(g).nodes {
        if let Some(i) = matte(n) {
            let x = to(i);
            if x != Some(i) {
                set_matte(n, x)
            }
        }
    }
}
/// A grade that goes where the media of its project are not.
pub fn without(g: &mut Grade) -> usize {
    let had = of_grade(g).count();
    g.nodes.iter_mut().filter(|n| matte(n).is_some()).for_each(|n| set_matte(n, None));
    had
}
