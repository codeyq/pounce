//! Where the items of a track stand and what their filters show, read from frames, transitions and the Time Remap filter.
use super::*;
use crate::exact::{bounded, from_percent};

/// A transition in frames and what it joins.
pub(super) struct Over {
    pub start: i64,
    pub cut: i64,
    pub end: i64,
    pub left: bool,
    pub right: bool,
}
pub(super) fn over(row: &[&Element], i: usize) -> Option<Over> {
    let e = row[i];
    if e.name != "transitionitem" {
        return None;
    }
    let (start, end) = (e.integer("start")?, e.integer("end")?);
    if !(0..1_000_000_000).contains(&start) || end <= start || end > 1_000_000_000 {
        return None;
    }
    let align = e.value("alignment").unwrap_or("center").to_ascii_lowercase();
    let clip = |j: Option<usize>| j.and_then(|j| row.get(j)).filter(|c| c.name != "transitionitem");
    let left = align != "start-black" && clip(i.checked_sub(1)).is_some_and(|c| c.integer("end").is_some_and(|x| x == -1 || x >= start));
    let right = align != "end-black" && clip(Some(i + 1)).is_some_and(|c| c.integer("start").is_some_and(|x| x == -1 || x <= end));
    let cut = match (left, right) {
        (true, false) => end,
        (false, true) => start,
        _ => {
            // Premiere's exact place, in ticks after the start
            let rate = e.child("rate").into_iter().chain(row.iter().filter_map(|c| c.child("rate"))).find_map(read_rate);
            let ticks = e.value("cutPointTicks").and_then(|t| t.parse::<i128>().ok()).and_then(|t| bounded(t / TICKS));
            let exact = ticks.zip(rate).map(|(t, r)| start + r.to_frame_round(t)).filter(|c| (start..=end).contains(c));
            exact.unwrap_or(match align.as_str() {
                "start" => start,
                "end" => end,
                _ => (start + end) / 2,
            })
        }
    };
    Some(Over { start, cut, end, left, right })
}
/// Visible frames of an item and the filter frames they show.
pub(super) struct Span {
    pub start: i64,
    pub end: i64,
    /// `in` at the first visible frame, and as written.
    pub first: i64,
    pub raw_first: i64,
    pub last: i64,
}
impl Span {
    pub fn of(e: &Element, before: Option<&Over>, after: Option<&Over>) -> Option<Span> {
        let small = |v: i64| (-1..1_000_000_000).contains(&v).then_some(v);
        let (start, end) = (e.integer("start").and_then(small)?, e.integer("end").and_then(small)?);
        let first = e.integer("in").and_then(small).filter(|v| *v >= 0).unwrap_or(0);
        let written_out = e.integer("out").and_then(small).filter(|v| *v > first);
        // -1: as far as the transition
        let mut a = if start >= 0 { start } else { before.map(|o| o.start)? };
        let mut b = match (end >= 0, after) {
            (true, _) => end,
            (false, Some(o)) => o.end,
            (false, None) => a + written_out? - first,
        };
        let (mut i, mut o) = (first, written_out.unwrap_or(first + (b - a)));
        if let Some(x) = before.filter(|x| x.left && x.right && a < x.cut) {
            i += x.cut - a;
            a = x.cut;
        }
        if let Some(x) = after.filter(|x| x.left && x.right && b > x.cut) {
            o -= b - x.cut;
            b = x.cut;
        }
        (b > a).then_some(Span { start: a, end: b, first: i, raw_first: first, last: o })
    }
}
/// The Time Remap filter.
pub(super) struct Remap {
    pub speed: f64,
    pub reverse: bool,
    pub blend: bool,
    pub variable: bool,
    pub graph: Vec<(i64, f64)>,
}
impl Remap {
    pub fn of(effects: &[&Element]) -> Remap {
        let mut r = Remap { speed: 1.0, reverse: false, blend: false, variable: false, graph: vec![] };
        let Some(x) = effects.iter().find(|x| {
            x.value("effectid")
                .or(x.value("name"))
                .is_some_and(|i| i.eq_ignore_ascii_case("timeremap") || i.eq_ignore_ascii_case("time remap"))
        }) else {
            return r;
        };
        for p in x.all("parameter") {
            match p.value("parameterid").or(p.value("name")).unwrap_or("").to_ascii_lowercase().as_str() {
                "speed" => r.speed = p.value("value").and_then(from_percent).unwrap_or(1.0),
                "reverse" => r.reverse = p.flag("value") == Some(true),
                "frameblending" => r.blend = p.flag("value") == Some(true),
                "variablespeed" => r.variable = p.number("value").is_some_and(|v| v != 0.0) || p.flag("value") == Some(true),
                "graphdict" => {
                    r.graph = p
                        .all("keyframe")
                        .filter_map(|k| {
                            Some((k.integer("when").filter(|w| w.abs() < 1_000_000_000)?, k.number("value").filter(|v| v.abs() < 1e9)?))
                        })
                        .collect();
                    r.graph.sort_by_key(|g| g.0);
                    r.graph.dedup_by_key(|g| g.0);
                }
                _ => {}
            }
        }
        r
    }
}
