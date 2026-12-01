//! Clips brought into sync: each to the moment at which its content belongs.
use super::primitives::{trim_head, trim_tail, unscale};
use super::source::SLOP;
use super::transaction::{Sel, Tr, tx};
use crate::model::*;
use pn_base::*;
use std::collections::HashSet;

/// For each clip the timeline time at which the content of its head belongs. `slip` false: the clip moves there with its linked partners, by
/// whole frames, and the rest of a frame moves the source under it. `slip` true: the clips stay and show what belongs there. Nothing else is
/// changed: where something is in the way, or media is missing, nothing happens at all.
pub fn align_clips(p: &mut Project, seq: Id, heads: &[(Id, Time)], slip: bool) -> Result<()> {
    tx(p, seq, |e| {
        // (what moves, by how much)
        let mut plan: Vec<(Sel, Time)> = vec![];
        let mut seen = HashSet::new();
        for (id, head) in heads {
            let (tr, i) = e.target(*id)?;
            let by = *head - e.c(tr, i).start;
            let mut all = vec![Sel { tr, i, id: *id, explicit: true }];
            all.extend(e.companions(tr, i));
            plan.extend(all.into_iter().filter(|s| seen.insert(s.id)).map(|s| (s, by)));
        }
        let mut news: Vec<(Tr, Clip)> = vec![];
        for (s, by) in &plan {
            let mut c = e.c(s.tr, s.i).clone();
            let src = e.src(s.tr, &c);
            let whole = if slip { Time::ZERO } else { e.s.rate.snap(*by) };
            let rest = *by - whole;
            c.start += whole;
            ensure!(c.start.0 >= 0, "'{}' belongs {} before the start of the timeline: move the reference first", c.name, (-c.start).clock());
            // later by `rest` of a frame (slip: by all of it): what is shown was `rest` earlier
            if c.has_source() && !src.still && rest.0 != 0 {
                let d = scale_up(rest.abs(), c.speed);
                c.src_in -= if rest.0 > 0 { d } else { -d };
                if slip {
                    let end = src.end.unwrap_or(Time::MAX);
                    ensure!(
                        c.src_in >= -SLOP && c.source_range().1 <= end + e.fd(),
                        "'{}' has not enough media to slip by {}: move it instead",
                        c.name,
                        rest.abs().clock()
                    );
                    c.src_in = c.src_in.max(Time::ZERO);
                } else if c.src_in.0 < 0 {
                    // the first frame was not recorded whole
                    let cut = if s.tr.0 == TrackKind::Audio { unscale(-c.src_in, c.speed) } else { e.fd() };
                    trim_head(&mut c, cut, &src);
                }
                let (_, tail) = src.room(&c, SLOP);
                let over = c.source_range().1 - src.end.unwrap_or(Time::MAX);
                if !slip && tail.0 == 0 && over > SLOP {
                    let cut = if s.tr.0 == TrackKind::Audio { over } else { e.fd() };
                    trim_tail(&mut c, -cut, &src);
                }
            }
            ensure!(c.dur.0 > 0, "'{}' is shorter than a frame", c.name);
            news.push((s.tr, c));
        }
        let old: Vec<Sel> = plan.iter().map(|x| x.0).collect();
        e.take(&old);
        for (tr, c) in news {
            if let Some((_, x)) = e.t(tr).at(c.start).or_else(|| e.t(tr).at(c.end() - Time(1))) {
                let x = x.name.clone();
                bail!("'{}' belongs from {} to {} on {}, where '{x}' is: make room there first", c.name, e.tc(c.start), e.tc(c.end()), e.label(tr));
            }
            ensure!(e.is_free(tr, c.start, c.end()), "'{}' belongs from {} to {} on {}, where other clips are: make room there first", c.name, e.tc(c.start), e.tc(c.end()), e.label(tr));
            e.put(tr, c);
        }
        Ok(())
    })
}
