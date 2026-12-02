//! The pace of a cut (`pn_model::cut_pace`): what is seen as shots, and of these the long, the short, jump cuts and what is shown twice.
use super::*;
use pn_model::cut_pace::{self as pace, Pace};

/// Longer than this is long, shorter is short, where nothing is said.
pub(crate) const LONG: f64 = 10.0;
pub(crate) const SHORT: i64 = 8;
pub(crate) fn limits(rate: FrameRate, long: Option<Time>, short: Option<Time>) -> pace::Limits {
    pace::Limits { long: long.unwrap_or(Time::from_secs(LONG)), short: short.unwrap_or(rate.from_frame(SHORT)) }
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let l = limits(seq.rate, a.dur("long", seq.rate)?, a.dur("short", seq.rate)?);
    ensure!(l.long >= l.short, "long ({} s) is less than short ({} s): a shot would be both", l.long.secs(), l.short.secs());
    let (from, to) = crate::there::range(app, a, &seq)?;
    let (from, to) = (from.unwrap_or_default(), to.unwrap_or(seq.duration().max(Time(1))));
    let (shots, flagged) = pace::check(&seq, l);
    let here = |i: usize| shots[i].from < to && shots[i].to > from;
    let f = |t: Time| seq.rate.to_frame_round(t);
    let clips = |i: usize| json!(shots[i].clips.iter().map(|c| cid(*c)).collect::<Vec<_>>());
    let list: Vec<Value> = flagged
        .iter()
        .filter(|x| here(x.shot))
        .map(|x| {
            let s = &shots[x.shot];
            let mut o = json!({"what": x.what.id(), "shot": x.shot + 1, "clips": clips(x.shot), "from_f": f(s.from), "to_f": f(s.to), "tc": tc(&seq, s.from), "length_s": ((s.to - s.from).secs() * 1e3).round() / 1e3});
            if let Some(j) = x.with {
                o["with"] = json!({"shot": j + 1, "clips": clips(j), "tc": tc(&seq, shots[j].from)})
            }
            o
        })
        .collect();
    let mine: Vec<&pace::Shot> = (0..shots.len()).filter(|i| here(*i)).map(|i| &shots[i]).collect();
    let mut len: Vec<f64> = mine.iter().map(|s| (s.to - s.from).secs()).collect();
    len.sort_by(f64::total_cmp);
    let r = |x: f64| (x * 1e3).round() / 1e3;
    let mut o = json!({"shots": mine.len(), "flagged": list, "limits": {"long_s": l.long.secs(), "short_f": f(l.short)}});
    if !len.is_empty() {
        o["length_s"] = json!({"shortest": r(len[0]), "median": r(len[len.len() / 2]), "mean": r(len.iter().sum::<f64>() / len.len() as f64), "longest": r(len[len.len() - 1])})
    }
    for p in Pace::ALL {
        let n = flagged.iter().filter(|x| x.what == p && here(x.shot)).count();
        if n > 0 {
            o["counts"][p.id()] = json!(n)
        }
    }
    Ok(o.into())
}
