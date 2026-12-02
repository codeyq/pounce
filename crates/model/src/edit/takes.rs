//! Takes: other sources for the place of a clip, one of which is in use. Linked clips change theirs together.
use super::SourceSpec;
use super::primitives::{refresh_src_in, trim_head, trim_tail};
use super::source::{Plan, SLOP, Want, plan};
use super::transaction::{Ed, Sel, Tr, in_place};
use crate::model::*;
use pn_base::*;

/// What happens to the place when a take of another length is chosen.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TakeLength {
    /// The place keeps its length.
    Keep,
    /// The clip takes the length of the take; what follows moves.
    Ripple,
}
impl Clip {
    /// The source in use, as a take.
    fn as_take(&self) -> Take {
        let had = self.takes.get(self.take as usize);
        Take {
            kind: self.kind,
            media: self.media,
            sequence: self.sequence,
            stream: self.stream,
            input: self.input.clone(),
            angle: self.angle,
            name: self.name.clone(),
            src_in: self.src_in,
            dur: self.dur,
            key_origin: self.key_origin,
            speed: self.speed,
            reverse: self.reverse,
            freeze: self.freeze,
            remap: self.remap.clone(),
            stabilization: self.stabilization.clone(),
            rating: had.map_or(0, |t| t.rating),
            note: had.map(|t| t.note.clone()).unwrap_or_default(),
        }
    }
    /// The same place and settings with the source of a take, in its own length.
    fn with_take(&self, t: &Take) -> Clip {
        Clip {
            kind: t.kind,
            media: t.media,
            sequence: t.sequence,
            stream: t.stream,
            input: t.input.clone(),
            angle: t.angle,
            name: t.name.clone(),
            src_in: t.src_in,
            dur: t.dur,
            key_origin: t.key_origin,
            speed: t.speed,
            reverse: t.reverse,
            freeze: t.freeze,
            remap: t.remap.clone(),
            stabilization: t.stabilization.clone(),
            ..self.clone()
        }
    }
    /// Media this clip and its takes refer to.
    pub fn all_media(&self) -> impl Iterator<Item = Id> {
        [self.media].into_iter().chain(self.takes.iter().map(|t| t.media)).filter(|m| *m != 0)
    }
    /// Timelines this clip and its takes refer to.
    pub fn all_sequences(&self) -> impl Iterator<Item = Id> {
        [self.sequence].into_iter().chain(self.takes.iter().map(|t| t.sequence)).filter(|m| *m != 0)
    }
}
/// The clip and its linked partners that share its takes: its sound, in the same place.
fn slot(e: &Ed, clip: Id) -> Result<Vec<Sel>> {
    let (tr, i) = e.target(clip)?;
    let c = e.c(tr, i);
    ensure!(c.has_source(), "'{}' has no source: takes are for media, compound and multicam clips", c.name);
    let same = |x: &Clip| x.has_source() && x.start < c.end() && x.end() > c.start;
    let mut v = vec![Sel { tr, i, id: clip, explicit: true }];
    v.extend(e.companions(tr, i).into_iter().filter(|s| same(e.c(s.tr, s.i))));
    Ok(v)
}
/// Makes sure the source in use stands among the takes.
fn settle_takes(c: &mut Clip) {
    let now = c.as_take();
    if c.takes.is_empty() {
        (c.takes, c.take) = (vec![now], 0);
    } else if let Some(t) = c.takes.get_mut(c.take as usize) {
        *t = now;
    }
}
/// Another take for the place of a clip and its linked sound. It is not shown yet. `sound` false: the sound keeps what it has.
/// Returns its index.
pub fn add_take(p: &mut Project, seq: Id, clip: Id, src: &SourceSpec, sound: bool) -> Result<usize> {
    in_place(p, seq, |e| {
        let all = slot(e, clip)?;
        let pl: Plan = plan(e, src, Want::Natural)?;
        ensure!(pl.clip.has_source(), "'{}' has no source: a take is media, a compound or a multicam clip", pl.clip.name);
        let mut audio = pl.audio.iter();
        let mut n = 0;
        for s in &all {
            let is_sound = s.tr.0 == TrackKind::Audio;
            let mut t = pl.clip.clone();
            if is_sound {
                if !sound {
                    continue;
                }
                let stream = audio.next();
                ensure!(stream.is_some(), "'{}' has no sound for '{}': unlink the sound, or add the take without it", pl.clip.name, e.label(s.tr));
                t.stream = stream.copied().unwrap_or(0);
                super::multicam::first_angle(e.p, TrackKind::Audio, &mut t);
            } else {
                ensure!(pl.video.is_some(), "'{}' has no picture", pl.clip.name);
                t.stream = pl.video.unwrap_or(0);
                super::multicam::first_angle(e.p, TrackKind::Video, &mut t);
            }
            let c = e.cm(s.tr, s.i);
            settle_takes(c);
            // content begins where the place begins, also after the place was trimmed
            t.key_origin = c.key_origin;
            c.takes.push(t.as_take());
            n = c.takes.len() - 1;
        }
        Ok(n)
    })
}
/// Shows take `to` in the place of the clip and its linked sound. Everything set on the clips stays; the take comes as it was when it was last
/// in use, with what was trimmed since trimmed from it too (`Keep`), or in its own length (`Ripple`).
pub fn select_take(p: &mut Project, seq: Id, clip: Id, to: usize, length: TakeLength) -> Result<()> {
    in_place(p, seq, |e| {
        let all = slot(e, clip)?;
        let main = e.c(all[0].tr, all[0].i).clone();
        ensure!(!main.takes.is_empty(), "'{}' has no takes", main.name);
        ensure!(to < main.takes.len(), "'{}' has no take {}: it has {}, counted from 0", main.name, to, main.takes.len());
        if main.take as usize == to {
            return Ok(());
        }
        let mut news: Vec<(Sel, Clip)> = vec![];
        let mut d = Time::ZERO;
        for s in &all {
            let c = e.c(s.tr, s.i).clone();
            let Some(t) = c.takes.get(to).cloned() else { continue };
            let there = if t.kind == ClipKind::Media { e.p.media_item(t.media).is_some() } else { e.p.seq(t.sequence).is_some() };
            ensure!(there, "the source of take {} '{}' is no longer in the project", to + 1, t.name);
            let mut settled = c.clone();
            settle_takes(&mut settled);
            let mut n = Clip { takes: settled.takes, take: to as u32, ..c.with_take(&t) };
            let src = e.src(s.tr, &n);
            let dur = match length {
                TakeLength::Keep => c.dur,
                TakeLength::Ripple if s.id == clip => {
                    let dur = e.s.rate.snap_down(n.dur).max(e.fd());
                    d = dur - c.dur;
                    dur
                }
                TakeLength::Ripple => c.dur + d,
            };
            // what lies at the head of the place stays there, whichever take is shown
            let head = if length == TakeLength::Keep { c.key_origin - n.key_origin } else { Time::ZERO };
            let tail = dur - (n.dur - head);
            let (a, b) = src.room(&n, SLOP);
            if length == TakeLength::Keep {
                ensure!(
                    head >= -a && tail <= b,
                    "take {} '{}' is too short for this place ({}): choose it with length=ripple, or trim the place first",
                    to + 1,
                    n.name,
                    dur.clock()
                );
            }
            trim_head(&mut n, head, &src);
            trim_tail(&mut n, tail.min(b), &src);
            n.start = c.start;
            n.key_origin = c.key_origin;
            refresh_src_in(&mut n);
            ensure!(n.dur.0 > 0, "take {} '{}' is shorter than a frame", to + 1, n.name);
            news.push((*s, n));
        }
        let old: Vec<Sel> = news.iter().map(|x| x.0).collect();
        let own: Vec<(Tr, Time)> = old.iter().map(|s| (s.tr, e.c(s.tr, s.i).end())).collect();
        let edited: Vec<Tr> = own.iter().map(|x| x.0).collect();
        let links: Vec<Id> = old.iter().map(|s| e.c(s.tr, s.i).link).filter(|l| *l != 0).collect();
        e.take(&old);
        let end = main.end();
        if d.0 > 0 {
            e.open_time(end, d, &own)?;
        } else if d.0 < 0 {
            let ranges: Vec<_> = e.free_ranges(end + d, end, &edited).into_iter().map(|(x, y)| (x, y, edited.clone())).collect();
            e.close_ranges_of(&ranges, &links)?;
        }
        for (s, n) in news {
            ensure!(e.is_free(s.tr, n.start, n.end()), "there is no room for take {} on {}", to + 1, e.label(s.tr));
            e.put(s.tr, n);
        }
        Ok(())
    })
}
/// -1 rejected, 0 unrated, 1 to 5; the note of a take. On the clip and its linked sound.
pub fn rate_take(p: &mut Project, seq: Id, clip: Id, take: usize, rating: Option<i8>, note: Option<&str>) -> Result<()> {
    ensure!(rating.is_none_or(|r| (-1..=5).contains(&r)), "a rating is -1 (rejected), 0 or 1 to 5");
    each(p, seq, clip, |c| {
        ensure!(take < c.takes.len(), "'{}' has no take {}: it has {}, counted from 0", c.name, take, c.takes.len());
        if let Some(r) = rating {
            c.takes[take].rating = r;
        }
        if let Some(n) = note {
            c.takes[take].note = n.into();
        }
        Ok(())
    })
}
/// Takes one away; that in use stays.
pub fn remove_take(p: &mut Project, seq: Id, clip: Id, take: usize) -> Result<()> {
    each(p, seq, clip, |c| {
        ensure!(take < c.takes.len(), "'{}' has no take {}: it has {}, counted from 0", c.name, take, c.takes.len());
        ensure!(take != c.take as usize, "take {} is in use: choose another one first", take + 1);
        c.takes.remove(take);
        c.take -= (c.take as usize > take) as u32;
        if c.takes.len() == 1 {
            c.takes.clear();
            c.take = 0;
        }
        Ok(())
    })
}
/// The take in use becomes the clip; the others are gone.
pub fn finalise_takes(p: &mut Project, seq: Id, clip: Id) -> Result<()> {
    each(p, seq, clip, |c| {
        c.takes.clear();
        c.take = 0;
        Ok(())
    })
}
fn each(p: &mut Project, seq: Id, clip: Id, f: impl Fn(&mut Clip) -> Result<()>) -> Result<()> {
    in_place(p, seq, |e| {
        let all = slot(e, clip)?;
        ensure!(!e.c(all[0].tr, all[0].i).takes.is_empty(), "'{}' has no takes", e.c(all[0].tr, all[0].i).name);
        for s in all {
            if !e.c(s.tr, s.i).takes.is_empty() {
                f(e.cm(s.tr, s.i))?;
            }
        }
        Ok(())
    })
}
