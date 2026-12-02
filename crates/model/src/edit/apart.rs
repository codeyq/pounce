//! The last look of an edit that closed or opened time (G-97 d): linked items that lay over each other and moved apart are never left
//! without a word. Whatever the reason was, the track of the one that stayed behind is named.
use super::transaction::{Ed, Tr};
use crate::model::*;
use pn_base::*;
use crate::ids::{HashMap, HashSet};
use std::sync::Arc;

/// Less is what sound between two frames may be off.
const SAME: Time = Time(4096);

struct At {
    link: Id,
    tr: Tr,
    /// Where it lay, where it lies, how far it went; `whole`: as long as it was.
    was: (Time, Time),
    now: (Time, Time),
    by: Time,
    whole: bool,
}
impl At {
    fn new(tr: Tr, o: &Clip, c: &Clip) -> At {
        let by = (c.start - c.key_origin) - (o.start - o.key_origin);
        At { link: c.link, tr, was: (o.start, o.end()), now: (c.start, c.end()), by, whole: c.dur == o.dur }
    }
}
impl Ed<'_> {
    pub(crate) fn name_apart(&mut self) {
        if !self.links || self.report.moved.is_empty() {
            return;
        }
        for tr in self.moved_apart() {
            let id = self.t(tr).id;
            self.report.stay(id);
        }
    }
    fn moved_apart(&self) -> Vec<Tr> {
        let Some(was) = self.p.seq(self.s.id) else { return vec![] };
        let before: HashMap<Id, &TrackRef> = was.tracks().map(|t| (t.id, t)).collect();
        // tracks that are the same still hold what they held
        let (same, changed): (Vec<(Tr, &TrackRef)>, Vec<_>) = [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle]
            .into_iter()
            .flat_map(|k| self.s.list(k).iter().enumerate().map(move |(i, t)| (Tr(k, i), t)))
            .partition(|(_, t)| before.get(&t.id).is_some_and(|o| Arc::ptr_eq(o, t)));
        // of nearly every clip the old one is found beside the last one
        let mut elsewhere: Option<HashMap<Id, &ClipRef>> = None;
        let mut all: Vec<At> = vec![];
        for (tr, t) in changed {
            let old = before.get(&t.id).map_or(&[][..], |o| &o.clips[..]);
            let mut k = 0;
            for c in &t.clips {
                let mut o = old[k..].iter().take(3).position(|o| o.id == c.id).map(|n| {
                    k += n + 1;
                    &old[k - 1]
                });
                if c.link == 0 {
                    continue;
                }
                if o.is_none() {
                    let there = || was.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect();
                    o = elsewhere.get_or_insert_with(there).get(&c.id).copied();
                }
                // of one that runs at another speed now the beginning says nothing
                let same = |o: &&ClipRef| (o.speed, o.reverse, o.freeze, &o.remap) == (c.speed, c.reverse, c.freeze, &c.remap);
                all.extend(o.filter(same).map(|o| At::new(tr, o, c)));
            }
        }
        all.sort_by_key(|a| a.link);
        // groups of which something moved, in the order of their links
        let groups: Vec<&[At]> = all.chunk_by(|a, b| a.link == b.link).filter(|g| g.iter().any(|a| a.by.0 != 0)).collect();
        if groups.is_empty() {
            return vec![];
        }
        let mut more: HashMap<usize, Vec<At>> = HashMap::default();
        for (tr, t) in same {
            for c in t.clips.iter().filter(|c| c.link != 0) {
                if let Ok(i) = groups.binary_search_by_key(&c.link, |g| g[0].link) {
                    more.entry(i).or_default().push(At::new(tr, c, c));
                }
            }
        }
        let mut out: HashSet<Tr> = HashSet::default();
        let mut order: Vec<Tr> = vec![];
        for (i, g) in groups.into_iter().enumerate() {
            let more = more.get(&i).map_or(&[][..], |m| m);
            if more.is_empty() && g.windows(2).all(|w| w[0].by == w[1].by) {
                continue;
            }
            let mut g: Vec<&At> = g.iter().chain(more).collect();
            g.sort_by_key(|a| a.was);
            for (n, a) in g.iter().enumerate() {
                for b in g[n + 1..].iter().take_while(|b| b.was.0 < a.was.1) {
                    // of one that was cut only what still lies over its partner can be compared
                    let seen = a.whole && b.whole || a.now.0 < b.now.1 && b.now.0 < a.now.1;
                    let apart = (a.by - b.by).abs() > SAME && seen;
                    let said = |tr: Tr| out.contains(&tr) || self.report.stayed.contains(&self.t(tr).id);
                    if apart && !said(a.tr) && !said(b.tr) {
                        let tr = if a.by.abs() < b.by.abs() { a.tr } else { b.tr };
                        out.insert(tr);
                        order.push(tr);
                    }
                }
            }
        }
        order
    }
}
