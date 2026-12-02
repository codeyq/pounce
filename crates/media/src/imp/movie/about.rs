//! Somebody looks about in a group of pictures: a hand drags the playhead to and fro, the pointer goes over a card. Every look begins at the key picture
//! again, however much of the group was decoded for the looks before it. So all of the group is made meanwhile, by a decoder of its own that takes turns
//! with the looks, and after it every look is one into memory.
//!
//! A single look makes nothing beside itself, nor does anything that plays, or a Mac that is hot or saves energy; what does not fit into the cache, or
//! does not stay there, is left.
use super::cursor::{Cursor, Job};
use super::*;

/// So many looks, none of them beside the one before it, and none so long after it. Then the group is made to its end.
const LOOKS: u32 = 3;
const LATELY: Duration = Duration::from_secs(2);
const BESIDE: i64 = 8;
/// Groups that are looked into in turns.
const GROUPS: usize = 4;
/// Pictures of the group under way: what a look finds in front of it, and enough that the decoder does not wait.
const UNDER_WAY: usize = 2;
/// The same while somebody waits for one of them: the decoder is never without work.
const WAITED_FOR: usize = 8;
/// A look leaves out what no other picture is made of: it takes one of so many.
const LEFT_OUT: u32 = 2;
/// A disk that takes longer for a picture, again and again, has enough to do with the looks.
const SLOW: Duration = Duration::from_millis(6);
const SLOW_ONES: u8 = 4;

#[derive(Copy, Clone)]
struct Group {
    /// The key picture.
    start: u32,
    last: i64,
    /// The look before that: what was made for it has to be there still, or the group would be made for nothing.
    before: i64,
    looks: u32,
    since: Instant,
    /// The first sample that was missing when one was asked for last; None when what was made is gone.
    made: Option<u32>,
    turns: u32,
}
/// The groups that were looked into lately, the last one at the end.
#[derive(Default)]
pub(super) struct About {
    groups: Vec<Group>,
    /// Which one is made: to its end, before another one is begun.
    on: Option<u32>,
}
#[derive(Default)]
pub(super) struct Reads(AtomicU8);
impl Reads {
    pub(super) fn took(&self, t: Duration) {
        if t < SLOW {
            self.0.store(0, Relaxed)
        } else {
            let _ = self.0.try_update(Relaxed, Relaxed, |n| Some(n.saturating_add(1)));
        }
    }
    fn slow(&self) -> bool {
        self.0.load(Relaxed) >= SLOW_ONES
    }
}
impl About {
    /// Somebody looks for a frame that is not there, in the group that begins at `start`.
    pub(super) fn looked(&mut self, start: u32, frame: i64, now: Instant) {
        let v = &mut self.groups;
        let g = v.iter().position(|g| g.start == start).map(|k| v.remove(k));
        let new = Group { start, last: frame, before: i64::MIN, looks: 1, since: now, made: Some(0), turns: 0 };
        v.push(g.filter(|g| now.saturating_duration_since(g.since) < LATELY).map_or(new, |g| {
            let beside = (g.last - frame).abs() <= BESIDE;
            Group { looks: g.looks + u32::from(!beside), before: if beside { g.before } else { g.last }, last: frame, since: now, ..g }
        }));
        if v.len() > GROUPS {
            v.remove(0);
        }
    }
}
impl Inner {
    /// The decoder of the group that begins at `start` is on its way to sample `s`, and sooner there than another one that leaves out what it does not need.
    pub(super) fn group_comes_to(&self, st: &State, cursors: &[Cursor], start: u32, s: u32) -> bool {
        // (what it has under way wakes whoever waits here: one that has come to rest is not waited for)
        st.about.on == Some(start) && cursors.iter().any(|c| c.about && st.inflight(c.id) > 0 && c.valid && (start..=s).contains(&c.pos) && s - c.pos <= self.alone_to(cursors, start, s))
    }
    /// About how many pictures another decoder would take to it.
    fn alone_to(&self, cursors: &[Cursor], start: u32, s: u32) -> u32 {
        let from = cursors.iter().filter(|c| !c.about && c.valid && (start..=s).contains(&c.pos)).map(|c| s - c.pos).min();
        from.unwrap_or(u32::MAX).min((s - start) / LEFT_OUT)
    }
    /// Somebody waits for a look that the group's decoder comes to: it goes on, whoever else has their turn.
    pub(super) fn look_by_group(&self, st: &State, cursors: &[Cursor]) -> bool {
        let Some(on) = st.about.on else { return false };
        st.reqs.iter().filter(|r| r.prio == Priority::Interactive && !st.flying.contains(&r.frame)).any(|r| {
            let s = self.t.sample_of(r.frame.max(self.t.first_decodable()));
            let start = self.t.start_for(s);
            start == on && cursors.iter().any(|c| c.about && c.valid && (start..=s).contains(&c.pos) && s - c.pos <= self.alone_to(cursors, start, s))
        })
    }
    /// The next picture of a group that somebody looks about in. `idle`: there is nothing else to do.
    pub(super) fn pick_about(&self, st: &mut State, cursors: &mut Vec<Cursor>, idle: bool) -> Option<Job> {
        if st.about.groups.iter().all(|g| g.looks < LOOKS) {
            return None;
        }
        // what plays, here or elsewhere, has the decoder, and what is wrong with the file is found out by those who want something
        let plays = !(idle || st.streams.is_empty()) || millis().saturating_sub(PLAYED.load(Relaxed)) < 700;
        let elsewhere = !st.interactive && INTERACTIVE.load(Relaxed) > 0;
        if self.t.intra() || !self.t.plain() || plays || elsewhere || !st.troubles.none() || self.reads.slow() {
            return None;
        }
        let on = st.about.on.and_then(|s| st.about.groups.iter().position(|g| g.start == s));
        let mut order = on.into_iter().chain((0..st.about.groups.len()).rev().filter(|k| Some(*k) != on)).collect::<Vec<_>>().into_iter();
        order.find_map(|k| match self.of_group(st, cursors, k) {
            Next::Job(j) => {
                st.about.on = Some(j.start);
                Some(Some(j))
            }
            // it has enough under way
            Next::Wait => Some(None),
            Next::Done => None,
        })?
    }
    fn of_group(&self, st: &mut State, cursors: &mut Vec<Cursor>, k: usize) -> Next {
        let g = st.about.groups[k];
        let Some(made) = g.made.filter(|_| g.looks >= LOOKS) else { return Next::Done };
        if g.turns == 0 && crate::strained() {
            st.about.groups[k].made = None;
            return Next::Done;
        }
        if g.turns == 0 && !cache().contains(self.id, g.before) {
            return Next::Done;
        }
        // what is shown between two key pictures (of an open group the last ones are decoded behind the second)
        let (lo, hi) = self.t.segment(g.last);
        let lo = lo.max(self.t.first_decodable());
        if hi - lo > cache().allowance(self.frame_bytes.load(Relaxed), 1) || g.turns as i64 > 2 * (hi - lo) + 64 {
            return Next::Done;
        }
        let missing = (lo..hi).filter(|f| !st.flying.contains(f) && !cache().contains(self.id, *f)).map(|f| self.t.sample_of(f));
        let ends = missing.fold(None, |o: Option<(u32, u32)>, p| Some(o.map_or((p, p), |(a, b)| (a.min(p), b.max(p)))));
        let Some((first, target)) = ends else { return Next::Done };
        if first < g.start || first < made {
            // the cache has no room for it, or somebody wants none of it
            st.about.groups[k].made = None;
            return Next::Done;
        }
        let cur = match cursors.iter().position(|c| c.about) {
            Some(k) => k,
            None if cursors.len() < MAX_CURSORS => {
                let k = self.another(st, cursors, true);
                cursors[k].about = true;
                k
            }
            // (every decoder there may be has something to do)
            None => return Next::Done,
        };
        cursors[cur].used = Instant::now();
        let most = if self.look_by_group(st, cursors) { WAITED_FOR } else { UNDER_WAY };
        if self.barred(&cursors[cur], g.start, first) || st.inflight(cursors[cur].id) >= most {
            return Next::Wait;
        }
        st.about.groups[k] = Group { made: Some(first), turns: g.turns + 1, ..g };
        Next::Job(Job { cur, start: g.start, first, target, keep: NONE, whole: (lo, hi - 1) })
    }
}
enum Next {
    Job(Job),
    Wait,
    Done,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_a_look() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let looks = |a: &About, start: u32| a.groups.iter().find(|g| g.start == start).map(|g| g.looks);
        let mut a = About::default();
        // beside each other it is a step, or a slow hand
        (0..20).for_each(|k| a.looked(0, k, at(k as u64)));
        assert_eq!(looks(&a, 0), Some(1));
        [40, 10, 30].iter().for_each(|f| a.looked(0, *f, at(100)));
        assert_eq!(looks(&a, 0), Some(4));
        assert_eq!((a.groups[0].last, a.groups[0].before), (30, 10));
        // groups in turns are counted each for itself, but not all that there ever were
        (1..=4).for_each(|k| a.looked(k * 60, k as i64 * 60 + 30, at(200)));
        assert_eq!((looks(&a, 0), looks(&a, 60), a.groups.len()), (None, Some(1), GROUPS));
        a.looked(60, 62, at(300));
        a.looked(60, 100, at(1900));
        assert_eq!((looks(&a, 60), a.groups.last().unwrap().start), (Some(3), 60));
        // long ago
        a.looked(60, 70, at(4000));
        assert_eq!(looks(&a, 60), Some(1));
    }
}
