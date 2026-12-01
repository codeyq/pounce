//! Groups of linked items, and stereo clips that were written as two mono ones.
use super::read::{Item, Lane, Ref, stream_of};
use crate::build::TrackDraft;
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;

/// Group number of every item, by its id.
pub(super) fn link_groups(video: &[Lane], audio: &[Lane]) -> HashMap<String, Id> {
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut spots: HashMap<(bool, usize, usize), usize> = HashMap::new();
    let mut parent: Vec<usize> = vec![];
    let mut items: Vec<&Item> = vec![];
    for (sound, lanes) in [(false, video), (true, audio)] {
        for (t, lane) in lanes.iter().enumerate() {
            for (c, item) in lane.items.iter().enumerate() {
                let n = parent.len();
                parent.push(n);
                items.push(item);
                spots.insert((sound, t + 1, c + 1), n);
                if !item.id.is_empty() {
                    ids.entry(&item.id).or_insert(n);
                }
            }
        }
    }
    fn root(parent: &mut [usize], mut n: usize) -> usize {
        while parent[n] != n {
            parent[n] = parent[parent[n]];
            n = parent[n];
        }
        n
    }
    for (n, item) in items.iter().enumerate() {
        for r in &item.links {
            let other = match r {
                Ref::Id(id) => ids.get(id.as_str()),
                Ref::Spot(a, t, c) => spots.get(&(*a, *t, *c)),
            };
            if let Some(&o) = other {
                let (a, b) = (root(&mut parent, n), root(&mut parent, o));
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    items.iter().enumerate().filter(|(_, i)| !i.id.is_empty()).map(|(n, i)| (i.id.clone(), root(&mut parent, n) as Id + 1)).collect()
}
/// Two mono tracks that carry the sides of stereo clips become one track again.
pub(super) fn join_stereo(lanes: Vec<Lane>) -> Vec<Lane> {
    let mut out: Vec<Lane> = vec![];
    let mut open = false;
    for lane in lanes {
        let Some(left) = out.last_mut().filter(|_| open) else {
            out.push(lane);
            open = true;
            continue;
        };
        let pairs = sides(&left.items, &lane.items);
        let joined = match (left.part, lane.part) {
            (Some((0, 2)), Some((1, 2))) => true,
            (None, None) => !lane.items.is_empty() && pairs.iter().all(Option::is_some) && lane.items.iter().all(|b| b.group.is_some()),
            _ => false,
        };
        if !joined {
            out.push(lane);
            continue;
        }
        for (b, pair) in lane.items.into_iter().zip(pairs) {
            let Some(x) = pair.map(|i| &mut left.items[i]) else {
                left.items.push(b);
                continue;
            };
            x.clip.channel_mode = 0;
            // each side panned to its own speaker is plain stereo
            let pan = |c: &Clip| c.audio.float(schemas::clip_audio(), "pan", Time::ZERO);
            if (pan(&x.clip), pan(&b.clip)) == (-100.0, 100.0) {
                x.clip.audio.reset("pan");
            }
        }
        open = false;
    }
    out
}
/// For every item of the right track the left side of the same clip.
pub(super) fn sides(left: &[Item], right: &[Item]) -> Vec<Option<usize>> {
    let key = |c: &Clip| (c.start, c.dur, c.media, c.sequence, c.src_in, c.stream, c.reverse, c.speed.to_bits());
    let mut by_key: HashMap<_, usize> = HashMap::new();
    for (i, a) in left.iter().enumerate().filter(|(_, a)| stream_of(&a.channels, a.channel).1 == 0) {
        by_key.insert((key(&a.clip), a.channel + 1), i);
    }
    right.iter().map(|b| by_key.get(&(key(&b.clip), b.channel)).copied()).collect()
}
pub(super) fn finish(lane: Lane, kind: TrackKind, links: &HashMap<String, Id>) -> TrackDraft {
    let mut t = TrackDraft::new(kind, "");
    (t.track.muted, t.track.locked, t.cuts) = (lane.muted, lane.locked, lane.cuts);
    t.clips = lane.items.into_iter().map(|i| Clip { link: links.get(&i.id).copied().unwrap_or(0), ..i.clip }).collect();
    t
}
