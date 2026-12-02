//! What keyframes do when their clip is trimmed or gets another speed (`Clip::keys_go`): they stay on what they were set on, as far from its edges as they were,
//! or on the same part of it. Every list goes by one map of times that keeps their order, so that nothing is lost and what is trimmed back is there again.
//! A cut, and what an overwrite takes of a clip, are no trims: what is left shows what it showed.
use super::retime::each_params;
use crate::model::*;
use pn_base::*;

/// The clip has another length than when its time began at `origin` and it was `dur` long; its keyframes follow.
///
/// They are computed from where they were set, not from where the last trim has put them (`Clip::keys_from`): who trims to and fro has what they had. What was set
/// or moved since then is where it is, and goes with the edge that it is nearer to, unless it lies before one of the head or behind one of the tail.
pub(super) fn go(c: &mut Clip, origin: Time, dur: Time) {
    if c.keys_go == KeysGo::Content || (c.key_origin, c.dur) == (origin, dur) || dur.0 <= 0 || c.dur.0 <= 0 {
        return;
    }
    let (o, d) = (c.key_origin, c.dur);
    let by_edges = c.keys_go == KeysGo::Edges;
    let mut times: Vec<Time> = vec![];
    each_time(c, &mut |t| times.push(t - origin));
    times.sort_unstable();
    times.dedup();
    // (what was cut since has begun anew, and what a file says is not trusted)
    let was = c.keys_from.take().filter(|f| f.go == c.keys_go && f.len == dur && sound(f));
    let known = |t: Time| {
        let l = &was.as_ref()?.keys;
        l.binary_search_by_key(&t, |k| k.0).ok().map(|i| &l[i])
    };
    let shared = was.as_ref().map_or(!by_edges, |f| f.shared);
    let base = was.as_ref().map_or(dur, |f| f.base);
    // the last that goes with the head, the first that goes with the tail
    // (of those that are still there)
    let of = |tail: bool| was.iter().flat_map(|f| &f.keys).filter(|k| times.binary_search(&k.0).is_ok()).filter(move |k| k.2 == tail).map(|k| k.0);
    let (heads, tails) = (of(false).max(), of(true).min());
    // as far from the edges as they are, they were set for the length that there is now; those that share it keep the length that they share
    let begin_anew = !shared && times.iter().any(|t| known(*t).is_none());
    let base_now = if begin_anew { dur } else { base };
    let mut keys: Vec<(Time, Time, bool)> = times
        .iter()
        .map(|&t| match known(t) {
            Some(k) if begin_anew => (t, if k.2 { dur - (base - k.1) } else { k.1 }, k.2),
            Some(k) => (t, k.1, k.2),
            None => {
                let tail = by_edges && (tails.is_some_and(|x| t >= x) || heads.is_none_or(|x| t > x) && t.0.saturating_mul(2) > dur.0);
                (t, if shared { part(t, base, dur) } else { t }, tail)
            }
        })
        .collect();
    // (in their order also where a part was rounded)
    (1..keys.len()).for_each(|i| keys[i].1 = keys[i].1.max(keys[i - 1].1));
    // of those of the head how far from it, of the others how far from the tail
    let head = keys.iter().filter(|k| !k.2).map(|k| k.1).max().unwrap_or_default().max(Time::ZERO);
    let tail = keys.iter().filter(|k| k.2).map(|k| base_now - k.1).max().unwrap_or_default().max(Time::ZERO);
    // (where they would pass each other they share what there is)
    let shared = !by_edges || head + tail >= d;
    let to = |k: &(Time, Time, bool)| match (shared, k.2) {
        (true, _) => part(k.1, d, base_now),
        (false, true) => d - (base_now - k.1),
        (false, false) => k.1,
    };
    let mut table: Vec<(Time, Time)> = keys.iter().map(|k| (k.0, to(k))).collect();
    // (two that are a tick apart are two afterwards)
    (1..table.len()).for_each(|i| table[i].1 = table[i].1.max(table[i - 1].1 + Time(1)));
    keys.iter_mut().zip(&table).for_each(|(k, t)| k.0 = t.1);
    let map = move |t: Time| o + between(&table, t - origin);
    each_params(c, &mut |s, p| p.retime_keys_in(s, &map, false));
    // (outlines of effects that move are keyframes too)
    for m in c.fx.iter_mut().flat_map(|e| &mut e.masks).filter(|m| m.animated()) {
        std::sync::Arc::make_mut(m).retime(&map, false)
    }
    // (and each goes with the edge that it would go with anyway)
    let as_set = d == base_now && keys.iter().all(|k| k.0 == k.1 && (!by_edges || k.2 == (k.1.0.saturating_mul(2) > d.0)));
    c.keys_from = (!as_set && !keys.is_empty()).then(|| std::sync::Arc::new(KeysFrom { base: base_now, len: d, shared, go: c.keys_go, keys }));
}
const FAR: i64 = 1 << 52;
fn sound(f: &KeysFrom) -> bool {
    (1..FAR).contains(&f.base.0) && f.keys.iter().all(|k| k.0.0.unsigned_abs() < FAR as u64 && k.1.0.unsigned_abs() < FAR as u64) && f.keys.is_sorted_by(|a, b| a.0 < b.0 && a.1 <= b.1)
}
fn part(t: Time, to: Time, of: Time) -> Time {
    let (a, b) = (t.0 as i128 * to.0 as i128, of.0.max(1) as i128);
    Time((a * 2 + b).div_euclid(b * 2).clamp(-(1 << 60), 1 << 60) as i64)
}
/// Where a time goes: a keyframe to its place, what lies between two of them between these, what lies outside as far outside.
fn between(l: &[(Time, Time)], t: Time) -> Time {
    let i = l.partition_point(|k| k.0 < t);
    match (i.checked_sub(1).map(|i| l[i]), l.get(i)) {
        (_, Some(b)) if b.0 == t => b.1,
        (Some(a), Some(b)) => a.1 + part(t - a.0, b.1 - a.1, b.0 - a.0),
        (Some(a), None) => a.1 + (t - a.0),
        (None, Some(b)) => b.1 - (b.0 - t),
        (None, None) => t,
    }
}
/// The time of every keyframe, those of moving outlines as well.
fn each_time(c: &mut Clip, f: &mut dyn FnMut(Time)) {
    each_params(c, &mut |_, p| p.each_key_time(f));
    c.fx.iter().flat_map(|e| &e.masks).filter(|m| m.animated()).flat_map(|m| &m.states).for_each(|s| f(s.t));
}
/// The keyframes are those of `from` again.
pub(super) fn restore(c: &mut Clip, from: &Clip) {
    (c.video, c.audio, c.gen_params) = (from.video.clone(), from.audio.clone(), from.gen_params.clone());
    (c.fx, c.afx) = (from.fx.clone(), from.afx.clone());
    (c.grade, c.versions) = (from.grade.clone(), from.versions.clone());
    (c.head, c.tail) = (from.head.clone(), from.tail.clone());
}
