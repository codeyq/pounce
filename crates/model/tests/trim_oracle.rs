//! Every way to trim, and to place a part of a source, beside a model of its own: what each moment of the timeline shows, worked out from the fields of a clip alone and not
//! with the product's code. A sign, a side or a limit that is wrong shows here: speeds, reversed clips, ramps, freezes, linked pairs,
//! transitions, media of other rates. POUNCE_TRIM = edits (default 20 000, 300 000 in release), POUNCE_TRIM_SEED, POUNCE_TRIM_ONE.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::collections::BTreeMap;
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n.max(1)
    }
    fn range(&mut self, a: i64, b: i64) -> i64 { a + self.below((b - a).max(1) as usize) as i64 }
    fn chance(&mut self, percent: usize) -> bool { self.below(100) < percent }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T { v[self.below(v.len())] }
}
/// Media time of a clip at a moment of the timeline, also beyond its ends (as if it went on); None = nothing that moves.
fn shows(c: &Clip, t: Time) -> Option<f64> {
    if !matches!(c.kind, ClipKind::Media) { return None }
    let x = (t - c.start).0 as f64;
    Some(if c.freeze {
        c.src_in.0 as f64
    } else if c.remap.len() > 1 {
        let l = (c.key_origin + (t - c.start)).0 as f64;
        let r = &c.remap;
        let (f, k) = (|p: &RemapPoint| p.t.0 as f64, |p: &RemapPoint| p.src.0 as f64);
        let n = r.len();
        if l <= f(&r[0]) { k(&r[0]) + (l - f(&r[0])) }
        else if l >= f(&r[n - 1]) { k(&r[n - 1]) + (l - f(&r[n - 1])) }
        else {
            let i = r.iter().rposition(|p| f(p) <= l).unwrap();
            k(&r[i]) + (l - f(&r[i])) * (k(&r[i + 1]) - k(&r[i])) / (f(&r[i + 1]) - f(&r[i]))
        }
    } else if c.reverse {
        c.src_in.0 as f64 + (c.dur.0 as f64 - x) * c.speed
    } else {
        c.src_in.0 as f64 + x * c.speed
    })
}
fn local(c: &Clip, t: Time) -> Time { c.key_origin + (t - c.start) }
/// Where the media of a clip ends, for the kind of its track.
fn media_end(p: &Project, s: Id, c: Id) -> Time {
    let q = &p.sequences[&s];
    let (t, _, c) = q.find(c).unwrap();
    let i = &p.media[&c.media].info;
    if i.video.is_empty() || t.kind == TrackKind::Audio && i.duration > i.video[0].duration { i.duration } else { i.video[0].duration }
}
/// Off by rounding: source positions are whole flicks, at most a few per cut.
const NEAR: f64 = 400.0;
fn near(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) { (Some(a), Some(b)) => (a - b).abs() <= NEAR, (a, b) => a == b }
}
struct World { p: Project, s: Id, r: FrameRate, v: Vec<Id> }
fn world(g: &mut Rng) -> World {
    let r = g.pick(&[R24, FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(60, 1)]);
    let mut rig = Rig::new(r);
    let other = footage(&mut rig.p, g.pick(&[r, R24, FrameRate::new(30000, 1001), FrameRate::new(50, 1)]), 400, 1);
    if g.chance(30) {
        // it ends inside a frame
        let m = rig.p.media_mut(other).unwrap();
        let d = m.info.video[0].rate.from_frame(400) + Time(m.info.video[0].rate.frame_dur().0 * g.range(1, 10) / 10);
        (m.info.duration, m.info.video[0].duration, m.info.audio[0].duration) = (d, d, d);
    }
    let m = [rig.m, other];
    let (s, v1, a1) = (rig.s, rig.tid("V1"), rig.tid("A1"));
    let mut v = vec![];
    let mut at = 0i64;
    for _ in 0..3 + g.below(4) {
        if g.chance(25) { at += g.range(1, 30) }
        let id = g.pick(&m);
        let rate = rig.p.media[&id].info.video[0].rate;
        let (a, n) = (g.range(20, 200), g.range(4, 90));
        let x = place(&mut rig.p, s, &range(id, rate, a, a + n), PlaceMode::Overwrite, r.from_frame(at), Some(v1), Some(a1), None).unwrap();
        let (c, linked) = (x.video[0], g.chance(80));
        match g.below(9) {
            0 | 1 => drop(set_speed(&mut rig.p, s, c, g.pick(&[0.5, 2.0, 1.0 / 3.0, 1.5, 0.7, 1.001]), false, true, false, true)),
            2 => drop(set_speed(&mut rig.p, s, c, g.pick(&[1.0, 2.0, 0.5]), true, true, false, true)),
            3 => {
                // a ramp over what is there: slower, then faster
                let c = rig.p.clip_mut(s, c).unwrap();
                let (o, d) = (c.key_origin, c.dur);
                c.remap = vec![RemapPoint { t: o, src: c.src_in, interp: Interp::Linear, ..Default::default() }, RemapPoint { t: o + Time(d.0 / 2), src: c.src_in + Time(d.0 / 4), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: o + d, src: c.src_in + d, interp: Interp::Linear, ..Default::default() }];
            }
            4 => {
                let c = rig.p.clip_mut(s, c).unwrap();
                c.freeze = true;
            }
            _ => {}
        }
        if !linked { drop(unlink(&mut rig.p, s, &[c])) }
        at = r.to_frame(rig.p.sequences[&s].clip(c).unwrap().end());
        v.push(c);
        if v.len() > 1 && g.chance(15) { drop(set_transition(&mut rig.p, s, c, true, Some(Transition { dur: r.from_frame(g.range(1, 8)), ..Default::default() }))) }
    }
    let e = pn_model::validate::validate(&rig.p);
    assert!(e.is_empty(), "{e:?}");
    World { p: rig.p, s, r, v }
}
impl World {
    fn seq(&self) -> &Sequence { &self.p.sequences[&self.s] }
    fn f(&self, n: i64) -> Time { self.r.from_frame(n) }
}
/// The clip and its partners that lie over it: those that an edit takes along.
fn group(q: &Sequence, c: Id, linked: bool) -> Vec<Id> {
    let Some(me) = q.clip(c) else { return vec![] };
    let mut out = vec![c];
    if linked && me.link != 0 {
        out.extend(q.tracks().flat_map(|t| &t.clips).filter(|x| x.link == me.link && x.id != c && x.start < me.end() && me.start < x.end()).map(|x| x.id));
    }
    out
}
fn content_stays(old: &Clip, new: &Clip, at: &str) -> Result<(), String> {
    for t in [new.start, new.start + Time(new.dur.0 / 2), new.end()] {
        if !near(shows(old, t), shows(new, t)) { return Err(format!("{at}: other content at {}: {:?}, want {:?}", t.clock(), shows(new, t), shows(old, t))) }
        if local(old, t) != local(new, t) { return Err(format!("{at}: keyframes left their content")) }
    }
    Ok(())
}
/// Whether a clip has the media for what it shows, and is as long as a clip is.
fn fits(p: &Project, s: Id, c: &Clip, start: Time, end: Time, fd: Time) -> bool {
    if end - start < fd { return false }
    if c.freeze { return true }
    let last = media_end(p, s, c.id).0 as f64;
    let (a, b) = (shows(c, start).unwrap(), shows(c, end).unwrap());
    a.min(b) >= -NEAR && a.max(b) <= last + NEAR
}
#[derive(Debug, Clone, Copy)]
enum Op { Trim { head: bool, ripple: bool }, Roll, Slip, Slide, To { head: bool }, Extend { head: bool }, Source, Place }
/// A part of a source, now and then one that is not there, and often one that ends with it or a frame later.
fn part_of(g: &mut Rng, frames: i64) -> (i64, i64) {
    if g.chance(12) { return (g.range(-20, frames + 20), g.range(-20, frames + 40)) }
    let a = g.range(0, frames - 2);
    if g.chance(10) { return (a.max(frames - 60), frames + g.range(0, 3)) }
    (a, g.range(a + 1, frames + 1).min(a + 1 + g.range(0, 120)))
}
/// One edit: Err = what is wrong.
fn check(w: &World, g: &mut Rng, tally: &mut BTreeMap<String, (usize, usize)>) -> Result<(), String> {
    let (q, fd) = (w.seq(), w.r.frame_dur());
    let c = g.pick(&w.v);
    let old = q.clip(c).unwrap().clone();
    let linked = g.chance(80);
    let op = match g.below(11) { 0 | 1 => Op::Trim { head: g.chance(50), ripple: g.chance(50) }, 2 => Op::Roll, 3 => Op::Slip, 4 => Op::Slide, 5 => Op::To { head: g.chance(50) }, 6 => Op::Extend { head: g.chance(50) }, 7 | 8 => Op::Place, _ => Op::Source };
    let d = w.f(if g.chance(15) { g.range(-400, 400) } else { g.range(-30, 31) });
    let mut p = w.p.clone();
    let s = w.s;
    let (t, i, _) = q.find(c).unwrap();
    let next = t.clips.get(i + 1).filter(|n| n.start == old.end()).cloned();
    let prev = i.checked_sub(1).map(|k| &t.clips[k]).filter(|x| x.end() == old.start).cloned();
    let all = group(q, c, linked);
    // partners that begin or end elsewhere have rules of their own
    let even = all.iter().all(|x| { let x = q.clip(*x).unwrap(); (x.start, x.end()) == (old.start, old.end()) });
    let rep = std::cell::RefCell::new(None);
    let run = |p: &mut Project, f: &dyn Fn(&mut Project) -> Result<Time>| -> Result<Time> {
        let (r, x) = rippling(RippleOptions::default(), || f(p))?;
        *rep.borrow_mut() = Some(x);
        Ok(r)
    };
    let count = |what: &str, ok: bool, tally: &mut BTreeMap<String, (usize, usize)>| { let e = tally.entry(what.into()).or_default(); e.0 += 1; e.1 += ok as usize };
    let name = format!("{op:?} {} d {} linked {linked} speed {} rev {} freeze {} ramp {}", c, w.r.to_frame(d), old.speed, old.reverse, old.freeze, old.remap.len());
    let now = |p: &Project, id: Id| p.sequences[&s].clip(id).cloned().ok_or_else(|| format!("{name}: clip {id} is gone"));
    let sign = |got: Time| if got.0 != 0 && (got.0 > 0) != (d.0 > 0) || got.abs() > d.abs() { Err(format!("{name}: went {} of {}", got.0, d.0)) } else { Ok(()) };
    match op {
        Op::Trim { head, ripple } => {
            let r = run(&mut p, &|p| trim(p, s, c, head, d, ripple, linked));
            count("trim", r.is_ok(), tally);
            let Ok(got) = r else { return Ok(()) };
            sign(got)?;
            for id in &all {
                let (o, n) = (q.clip(*id).unwrap(), now(&p, *id)?);
                if !even { break }
                if !ripple || !head {
                    let want = if head { (o.start + got, o.end()) } else { (o.start, o.end() + got) };
                    if (n.start, n.end()) != want { return Err(format!("{name}: clip {id} lies {}..{}, want {}..{}", w.r.to_frame(n.start), w.r.to_frame(n.end()), w.r.to_frame(want.0), w.r.to_frame(want.1))) }
                    content_stays(o, &n, &name)?;
                } else {
                    if (n.start, n.dur) != (o.start, o.dur - got) { return Err(format!("{name}: clip {id} {} + {}", n.start.0, n.dur.0)) }
                    let mut x = Clip::clone(&n);
                    x.start += got;
                    content_stays(o, &x, &name)?;
                }
            }
            // what stopped it: one frame more is too much for somebody
            if got != d && even {
                let more = got + if d.0 > 0 { fd } else { -fd };
                let free = all.iter().all(|id| {
                    let (t, i, o) = q.find(*id).unwrap();
                    let (a, b) = if head { (o.start + more, o.end()) } else { (o.start, o.end() + more) };
                    let beside = if head { i == 0 || t.clips[i - 1].end() <= a } else { t.clips.get(i + 1).is_none_or(|n| n.start >= b) };
                    let at_zero = !head || ripple || a.0 >= 0;
                    fits(&w.p, s, o, a, b, fd) && (ripple || beside) && at_zero
                });
                if free { return Err(format!("{name}: stopped at {} although one more frame is there", w.r.to_frame(got))) }
            }
            if ripple {
                let grow = if head { -got } else { got };
                for x in q.tracks().find(|x| x.id == t.id).unwrap().clips.iter().filter(|x| x.start >= old.end()) {
                    let n = now(&p, x.id)?;
                    if n.start - x.start != grow { return Err(format!("{name}: what follows went {} instead of {}", n.start.0 - x.start.0, grow.0)) }
                }
            }
        }
        Op::Roll => {
            let Some(n) = &next else { return Ok(()) };
            let r = run(&mut p, &|p| roll(p, s, c, n.id, d, linked));
            count("roll", r.is_ok(), tally);
            let Ok(got) = r else { return Ok(()) };
            sign(got)?;
            let (x, y) = (now(&p, c)?, now(&p, n.id)?);
            if (x.start, x.end(), y.start, y.end()) != (old.start, old.end() + got, n.start + got, n.end()) { return Err(format!("{name}: the cut is elsewhere")) }
            content_stays(&old, &x, &name)?;
            content_stays(n, &y, &name)?;
        }
        Op::Slip => {
            let r = run(&mut p, &|p| slip(p, s, c, d, linked));
            count("slip", r.is_ok(), tally);
            let Ok(got) = r else { return Ok(()) };
            sign(got)?;
            for id in &all {
                let (o, n) = (q.clip(*id).unwrap(), now(&p, *id)?);
                if (n.start, n.dur) != (o.start, o.dur) { return Err(format!("{name}: clip {id} moved")) }
                for t in [o.start, o.start + Time(o.dur.0 / 2)] {
                    let want = if o.remap.len() > 1 && !o.freeze { shows(o, t + got) } else { shows(o, t).map(|x| x + got.0 as f64 * o.speed) };
                    if !near(shows(&n, t), want) { return Err(format!("{name}: clip {id} shows {:?}, want {want:?}", shows(&n, t))) }
                }
                let (a, b) = (shows(&n, n.start).unwrap(), shows(&n, n.end()).unwrap());
                if a.min(b) < -NEAR || a.max(b) > media_end(&w.p, s, *id).0 as f64 + NEAR { return Err(format!("{name}: clip {id} left its media: {a} {b}")) }
            }
        }
        Op::Slide => {
            let r = run(&mut p, &|p| slide(p, s, c, d, linked));
            count("slide", r.is_ok(), tally);
            let Ok(got) = r else { return Ok(()) };
            sign(got)?;
            for id in &all {
                let (o, n) = (q.clip(*id).unwrap(), now(&p, *id)?);
                if (n.start, n.dur) != (o.start + got, o.dur) { return Err(format!("{name}: clip {id} lies at {}", w.r.to_frame(n.start))) }
                let mut x = Clip::clone(&n);
                x.start = o.start;
                content_stays(o, &x, &name)?;
            }
            for (x, head) in [(&prev, false), (&next, true)] {
                let Some(o) = x else { continue };
                let n = now(&p, o.id)?;
                let want = if head { (o.start + got, o.end()) } else { (o.start, o.end() + got) };
                if (n.start, n.end()) != want { return Err(format!("{name}: the neighbour lies {}..{}", w.r.to_frame(n.start), w.r.to_frame(n.end()))) }
                content_stays(o, &n, &name)?;
            }
        }
        Op::To { head } | Op::Extend { head } => {
            let at = if head { old.start } else { old.end() } + d;
            if at.0 < 0 { return Ok(()) }
            let to = matches!(op, Op::To { .. });
            let r = run(&mut p, &|p| if to { trim_to(p, s, &[c], at, head, false).map(|_| Time::ZERO) } else { extend_edits(p, s, &[(c, head)], at, ExtendBy::Roll, true).map(|v| v[0].0 - v[0].1) });
            count(if to { "to_playhead" } else { "extend" }, r.is_ok(), tally);
            // (it goes as far as there is something to show)
            let Ok(short) = r else { return Ok(()) };
            let at = at - short;
            let n = now(&p, c)?;
            let want = if head { (at, old.end()) } else { (old.start, at) };
            if (n.start, n.end()) != want { return Err(format!("{name}: lies {}..{}", w.r.to_frame(n.start), w.r.to_frame(n.end()))) }
            content_stays(&old, &n, &name)?;
            if let (false, Some(o)) = (to, if head { &prev } else { &next }) {
                let n = now(&p, o.id)?;
                if (if head { n.end() } else { n.start }) != at { return Err(format!("{name}: the neighbour does not meet it")) }
                content_stays(o, &n, &name)?;
            }
        }
        Op::Place => {
            // a new clip behind everything: what it shows is what was asked for, what is not there is refused
            let m = w.p.media[&old.media].clone();
            let (v, end) = (m.info.video[0].clone(), m.info.video[0].duration);
            let frames = v.rate.to_frame(end);
            let (a, b) = part_of(g, frames);
            let (lo, hi) = (v.rate.from_frame(a), v.rate.from_frame(b));
            let speed = g.pick(&[1.0, 1.0, 1.0, 2.0, 0.5, 1.5, 1.001, -1.0, -2.0, -0.7]);
            let src = SourceSpec { speed, ..range(old.media, v.rate, a, b) };
            let at = q.duration() + w.f(g.range(0, 20));
            let fits = a >= 0 && b > a && lo < end && hi < end + v.rate.frame_dur();
            let r = place(&mut p, s, &src, PlaceMode::Overwrite, at, None, None, None);
            count("place", r.is_ok(), tally);
            let name = format!("{name}: place {a}..{b} of {frames} x{speed}");
            let hi = hi.min(end);
            let want = (hi - lo).0 as f64 / speed.abs();
            let x = match r {
                Ok(_) if !fits => return Err(format!("{name}: was accepted")),
                Ok(x) => x,
                Err(e) if fits && want > 2.0 * fd.0 as f64 => return Err(format!("{name}: was refused: {e:#}")),
                Err(e) => return if format!("{e:#}").contains(&format!("'{}'", m.name)) { Ok(()) } else { Err(format!("{name}: refused without the source: {e:#}")) },
            };
            for id in x.video.iter().chain(&x.audio) {
                let n = now(&p, *id)?;
                if n.start != at || (n.dur.0 as f64 - want).abs() > fd.0 as f64 { return Err(format!("{name}: {} + {}, want a length of {want}", n.start.0, n.dur.0)) }
                let first = if speed < 0.0 { hi } else { lo };
                // one whole frame of the timeline may be left out, nothing is shown that was not asked for beyond it
                let (x, y) = (shows(&n, n.start).unwrap(), shows(&n, n.end()).unwrap());
                let slack = fd.0 as f64 * speed.abs() + NEAR;
                if (x - first.0 as f64).abs() > NEAR && speed > 0.0 || (x - first.0 as f64).abs() > slack { return Err(format!("{name}: begins with {x}, want {}", first.0)) }
                if x.min(y) < lo.0 as f64 - slack || x.max(y) > hi.0 as f64 + slack || x.min(y) < -NEAR || x.max(y) > end.0 as f64 + NEAR { return Err(format!("{name}: shows {x}..{y} of {}", end.0)) }
            }
            for t in q.tracks() {
                for c in &t.clips {
                    if now(&p, c.id)? != *c { return Err(format!("{name}: clip {} is another", c.id)) }
                }
            }
        }
        Op::Source => {
            let m = &w.p.media[&old.media].info.video[0];
            let end = media_end(&w.p, s, c);
            let frames = m.rate.to_frame(end);
            let (a, b) = part_of(g, frames);
            let (lo, hi) = (m.rate.from_frame(a), m.rate.from_frame(b));
            let r = run(&mut p, &|p| set_source(p, s, c, lo, hi, linked));
            count("set_source", r.is_ok(), tally);
            let plain = !old.freeze && old.remap.len() < 2;
            let inside = a >= 0 && b > a && lo < end && b <= frames;
            // the last frame of a file may be a part of one
            let fits = a >= 0 && b > a && lo < end && hi < end + m.rate.frame_dur();
            let e = match r {
                Ok(_) if !plain || !fits => return Err(format!("{name}: {a}..{b} of {frames} was accepted")),
                Err(e) if plain && inside && all.len() == 1 && old.speed <= 1.0 => return Err(format!("{name}: {a}..{b} of {frames} was refused: {e:#}")),
                Err(e) => {
                    let e = format!("{e:#}");
                    // a refusal says the clip, and the range where it is about one
                    return if e.contains(&format!("'{}'", old.name)) || e.contains("track") { Ok(()) } else { Err(format!("{name}: refused without the clip: {e}")) };
                }
                Ok(e) => e,
            };
            let hi = hi.min(end);
            let n = now(&p, c)?;
            let want = ((hi - lo).0 as f64 / old.speed).round();
            if n.start != old.start || (n.dur.0 as f64 - want).abs() > fd.0 as f64 || n.dur != old.dur + e { return Err(format!("{name}: {a}..{b}: {} + {}, want a length of {want}", n.start.0, n.dur.0)) }
            let first = if old.reverse { hi } else { lo };
            if !near(shows(&n, n.start), Some(first.0 as f64)) { return Err(format!("{name}: {a}..{b}: begins with {:?}, want {}", shows(&n, n.start), first.0)) }
            let (x, y) = (shows(&n, n.start).unwrap(), shows(&n, n.end()).unwrap());
            if x.min(y) < lo.0 as f64 - fd.0 as f64 * old.speed - NEAR || x.max(y) > hi.0 as f64 + fd.0 as f64 * old.speed + NEAR { return Err(format!("{name}: {a}..{b}: shows {x}..{y}")) }
            // keyframes stay on what they were set on
            let by = shows(&n, n.start).unwrap() - shows(&old, old.start).unwrap();
            let k = by / old.speed * if old.reverse { -1.0 } else { 1.0 };
            if ((local(&n, n.start) - local(&old, old.start)).0 as f64 - k).abs() > NEAR / old.speed { return Err(format!("{name}: {a}..{b}: keyframes went {} instead of {k}", (local(&n, n.start) - local(&old, old.start)).0)) }
            for id in all.iter().skip(1).filter(|_| even) {
                let (o, n) = (q.clip(*id).unwrap(), now(&p, *id)?);
                if (n.start, n.dur - o.dur) != (o.start, e) { return Err(format!("{name}: partner {id}")) }
                let went = shows(&n, n.start).unwrap() - shows(o, o.start).unwrap();
                if o.speed == old.speed && o.reverse == old.reverse && (went - by).abs() > NEAR { return Err(format!("{name}: {a}..{b}: the partner went {went}, the clip {by}")) }
            }
            for x in t.clips.iter().filter(|x| x.start >= old.end()) {
                let n = now(&p, x.id)?;
                if n.start - x.start != e { return Err(format!("{name}: what follows went {}", (n.start - x.start).0)) }
            }
        }
    }
    let bad = pn_model::validate::validate(&p);
    if !bad.is_empty() { return Err(format!("{name}: {bad:?}")) }
    Ok(())
}
type Named = (Id, bool);
/// What moves when these edges are named, worked out from links and places alone: edges that only move, and steps of a ripple (each with the time
/// at which the other tracks move). None: partners that begin or end elsewhere, which have rules of their own.
#[allow(clippy::type_complexity)]
fn expected(q: &Sequence, named: &[Named], by: TrimBy, linked: bool) -> Option<(Vec<Named>, Vec<(Time, Vec<Named>)>)> {
    let clip = |c: Id| q.clip(c).unwrap().clone();
    let at = |x: &Named| if x.1 { clip(x.0).start } else { clip(x.0).end() };
    let along = |x: &Named| -> Option<Vec<Named>> {
        let g = group(q, x.0, linked);
        let me = clip(x.0);
        let even = g.iter().all(|c| (clip(*c).start, clip(*c).end()) == (me.start, me.end()));
        let one_per_track = g.iter().map(|c| q.find(*c).unwrap().0.id).collect::<std::collections::BTreeSet<_>>().len() == g.len();
        (even && one_per_track).then(|| g.into_iter().map(|c| (c, x.1)).collect())
    };
    // the two sides of the cut at an edge
    let cut = |x: &Named| -> Option<(Id, Id)> {
        let (t, i, c) = q.find(x.0).unwrap();
        if x.1 { i.checked_sub(1).map(|k| &t.clips[k]).filter(|l| l.end() == c.start).map(|l| (l.id, c.id)) } else { t.clips.get(i + 1).filter(|r| r.start == c.end()).map(|r| (c.id, r.id)) }
    };
    let rolls = |x: &Named| cut(x).filter(|(l, r)| by == TrimBy::Roll || named.contains(&(*l, false)) && named.contains(&(*r, true)));
    let mut moving: Vec<Named> = vec![];
    for x in named {
        let mut with = match rolls(x) {
            Some((l, r)) => {
                let mut v = along(&(l, false))?;
                v.extend(along(&(r, true))?);
                for y in v.clone().iter().filter(|y| ![l, r].contains(&y.0)) {
                    let Some((a, b)) = cut(y) else { continue };
                    let (other, side) = if y.1 { (a, l) } else { (b, r) };
                    if clip(other).link == 0 && clip(side).link == 0 {
                        // that side was freed: the partner's edge stays
                        v.retain(|z| z != y);
                    } else {
                        v.extend([(a, false), (b, true)]);
                    }
                }
                v
            }
            None if by == TrimBy::Ripple => continue,
            None => along(x)?,
        };
        // (a lone side with by = Roll rolls what is linked to it at its own cut as well)
        if by == TrimBy::Roll && rolls(x).is_none() {
            for y in with.clone().iter().skip(1) {
                let Some((a, b)) = cut(y) else { continue };
                with.extend([(a, false), (b, true)]);
            }
        }
        moving.extend(with);
    }
    moving.sort();
    moving.dedup();
    let mut order: Vec<&Named> = named.iter().filter(|x| by == TrimBy::Ripple && rolls(x).is_none()).collect();
    let track = |x: &Named| q.find(x.0).unwrap().0.id;
    order.sort_by_key(|x| (at(x), track(x), q.find(x.0).unwrap().1, x.1));
    let mut steps: Vec<(Time, Vec<Named>)> = vec![];
    for x in order {
        if moving.contains(x) || steps.iter().any(|s| s.1.contains(x)) { continue }
        let with = along(x)?;
        match steps.iter_mut().find(|s| s.0 == at(x) && s.1.iter().all(|y| with.iter().all(|w| track(w) != track(y)))) {
            Some(s) => s.1.extend(with),
            None => steps.push((at(x), with)),
        }
    }
    Some((moving, steps))
}
/// The same with a second track of pictures, whose clips have their edges where the first one has some, and are linked to nothing.
fn two_tracks(g: &mut Rng) -> World {
    let mut w = world(g);
    if g.chance(20) {
        // split edits: an edge of one of a pair, or both sides of a cut of one track, a few frames away
        for _ in 0..1 + g.below(3) {
            let all: Vec<Id> = w.seq().tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
            let (c, d) = (g.pick(&all), w.f(g.range(-9, 10)));
            let s = w.s;
            let (t, i, _) = w.seq().find(c).unwrap();
            let next = t.adjacent_next(i).map(|n| n.id);
            let mut p = w.p.clone();
            let r = match next { Some(n) if g.chance(60) => roll(&mut p, s, c, n, d, false), _ => trim(&mut p, s, c, g.chance(50), d, false, false) };
            if r.is_ok() { w.p = p }
        }
    }
    if g.chance(40) { return w }
    let v: Vec<ClipRef> = w.seq().video[0].clips.clone();
    let mut at = Time::ZERO;
    let mut out = vec![];
    for c in &v {
        // a clip of its own media, as long as another or a frame off
        let start = c.start.max(at) + if g.chance(15) { w.f(g.range(0, 4)) } else { Time::ZERO };
        let end = if g.chance(70) { c.end() } else { c.end() - w.f(g.range(0, 6)) };
        if g.chance(30) || end - start < w.r.frame_dur() { continue }
        let src = w.f(g.range(30, 80));
        let m = &w.p.media[&c.media].info;
        if src + (end - start) >= m.video[0].duration { continue }
        out.push(Clip { id: w.p.next_id + out.len() as Id, media: c.media, name: "top".into(), start, dur: end - start, src_in: src, ..Default::default() });
        at = end;
    }
    w.p.next_id += out.len() as Id;
    let s = w.s;
    let q = w.p.seq_mut(s).unwrap();
    Arc::make_mut(&mut q.video[1]).clips = out.into_iter().map(Arc::new).collect();
    let e = pn_model::validate::validate(&w.p);
    assert!(e.is_empty(), "{e:?}");
    w
}
/// One set of edges: Err = what is wrong.
fn check_set(w: &World, g: &mut Rng, tally: &mut BTreeMap<String, (usize, usize)>) -> Result<(), String> {
    let (q, s, fd) = (w.seq(), w.s, w.r.frame_dur());
    let all: Vec<Id> = q.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let mut named: Vec<Named> = vec![];
    for _ in 0..1 + g.below(5) {
        let c = g.pick(&all);
        let x = (c, g.chance(50));
        if !named.contains(&x) { named.push(x) }
        // often the other side of the cut too
        let (t, i, me) = q.find(c).unwrap();
        let other = if x.1 { i.checked_sub(1).map(|k| (t.clips[k].id, false)).filter(|o| q.clip(o.0).unwrap().end() == me.start) } else { t.clips.get(i + 1).filter(|n| n.start == me.end()).map(|n| (n.id, true)) };
        if let Some(o) = other.filter(|o| !named.contains(o)).filter(|_| g.chance(40)) { named.push(o) }
    }
    let by = g.pick(&[TrimBy::Roll, TrimBy::Edge, TrimBy::Edge, TrimBy::Over, TrimBy::Ripple, TrimBy::Ripple]);
    let linked = g.chance(80);
    let d = w.f(if g.chance(15) { g.range(-400, 400) } else { g.range(-30, 31) });
    let name = format!("{by:?} {named:?} d {} linked {linked}", w.r.to_frame(d));
    let mut p = w.p.clone();
    let r = rippling(RippleOptions::default(), || trim_set(&mut p, s, &named, by, d, linked));
    let e = tally.entry(format!("{by:?}")).or_default();
    e.0 += 1;
    let (r, said) = match r {
        Ok(x) => x,
        Err(e) => {
            let e = format!("{e:#}");
            return if e.contains("would move twice") { if p == w.p { Ok(()) } else { Err(format!("{name}: refused and changed")) } } else { Err(format!("{name}: refused: {e}")) };
        }
    };
    e.1 += (r.by.0 != 0) as usize;
    let got = r.by;
    if got.0 != 0 && (got.0 > 0) != (d.0 > 0) || got.abs() > d.abs() { return Err(format!("{name}: went {} of {}", got.0, d.0)) }
    if r.stop.is_some() != (got != d) { return Err(format!("{name}: went {} of {} and says {:?}", got.0, d.0, r.stop)) }
    let bad = pn_model::validate::validate(&p);
    if !bad.is_empty() { return Err(format!("{name}: {bad:?}")) }
    // which of them is named first only says the direction of a ripple; who is linked may be named or not
    let turned = {
        let mut v = named[1..].to_vec();
        v.reverse();
        let v = [&named[..1], &v].concat();
        let mut p = w.p.clone();
        let r2 = trim_set(&mut p, s, &v, by, d, linked).map_err(|e| format!("{name}: in another order: {e:#}"))?;
        (p, r2.by)
    };
    if turned.1 != got || turned.0.sequences[&s] != p.sequences[&s] { return Err(format!("{name}: another order, another result: {} and {}", got.0, turned.1.0)) }
    let Some((moving, steps)) = expected(q, &named, by, linked) else { return Ok(()) };
    e.0 += 1000000;
    let against = |x: &Named| {
        let first = named[0];
        let flip = first.1 && steps.iter().any(|s| s.1.contains(&first));
        x.1 != flip
    };
    let grow = { let first = named[0]; if first.1 && steps.iter().any(|s| s.1.contains(&first)) { -1 } else { 1 } };
    let sign = |x: &Named| if moving.contains(x) { 1 } else if steps.iter().any(|s| s.1.contains(x)) { if against(x) { -1 } else { 1 } } else { 0 };
    // what it says it moved is what moves
    let mut told: Vec<(Id, bool, bool)> = r.edges.clone();
    told.sort();
    let mut want: Vec<(Id, bool, bool)> = moving.iter().map(|x| (x.0, x.1, false)).chain(steps.iter().flat_map(|s| s.1.iter().map(|x| (x.0, x.1, against(x))))).collect();
    want.sort();
    if told != want { return Err(format!("{name}: moved {told:?}, want {want:?}")) }
    // where everything lies after moving by x: None = it cannot be
    let place = |x: Time| -> Option<BTreeMap<Id, (Time, Time)>> {
        let mut out = BTreeMap::new();
        for t in q.tracks() {
            let mut v: Vec<(Time, Time, bool, Id)> = vec![];
            for c in &t.clips {
                let (a, b) = (sign(&(c.id, true)), sign(&(c.id, false)));
                let touched = a != 0 || b != 0;
                let ra = steps.iter().any(|s| s.1.contains(&(c.id, true)));
                // a head that ripples leaves the clip where it begins and moves the rest
                let (start, end) = (c.start + if ra { Time::ZERO } else { x * a }, c.end() + x * b - if ra { x * a } else { Time::ZERO });
                if touched && !fits(&w.p, s, c, c.start + x * a, c.end() + x * b, fd) { return None }
                // time that opens or closes before it, where it begins then: what rolls does so before time closes and after it opens
                let g = x * grow;
                let begins = c.start + if g.0 < 0 && !ra { x * a } else { Time::ZERO };
                let shift = steps.iter().filter(|st| {
                    let own = st.1.iter().find(|y| q.find(y.0).unwrap().0.id == t.id);
                    match own {
                        Some(y) if y.1 => c.id != y.0 && begins > q.clip(y.0).unwrap().start,
                        Some(y) => begins >= q.clip(y.0).unwrap().end(),
                        // another track: closing behind a head takes what begins behind where the head is then
                        None => begins >= st.0 + if g.0 < 0 && st.1.iter().all(|y| y.1) { -g } else { Time::ZERO },
                    }
                }).count() as i64;
                let (start, end) = (start + g * shift, end + g * shift);
                if start.0 < 0 { return None }
                v.push((start, end, touched, c.id));
            }
            if by != TrimBy::Over && v.windows(2).any(|w| w[0].1 > w[1].0 && (w[0].2 || w[1].2)) { return None }
            out.extend(v.into_iter().map(|x| (x.3, (x.0, x.1))));
        }
        Some(out)
    };
    // (who is linked to something that lies elsewhere may be pulled along by a ripple)
    let split = q.tracks().flat_map(|t| &t.clips).any(|c| group(q, c.id, true).iter().any(|o| { let o = q.clip(*o).unwrap(); (o.start, o.end()) != (c.start, c.end()) }));
    let quiet = said.stayed.is_empty() && (steps.is_empty() || !split);
    let Some(want) = place(got) else { return if quiet { Err(format!("{name}: went {}, further than there is", w.r.to_frame(got))) } else { Ok(()) } };
    for t in q.tracks() {
        for c in &t.clips {
            let (a, b) = (sign(&(c.id, true)), sign(&(c.id, false)));
            let Some(n) = p.sequences[&s].clip(c.id) else {
                // covered as a whole
                if by == TrimBy::Over && a == 0 && b == 0 { continue }
                return Err(format!("{name}: clip {} is gone", c.id));
            };
            let (x, y) = want[&c.id];
            if by == TrimBy::Over && (a == 0 || b == 0) {
                // the edges that went are where they go; another is there too, or covered
                if a != 0 && n.start != x || b != 0 && n.end() != y { return Err(format!("{name}: clip {} lies {}..{}", c.id, w.r.to_frame(n.start), w.r.to_frame(n.end()))) }
                content_stays(&Clip { start: c.start, ..Clip::clone(c) }, n, &name)?;
                continue;
            }
            if n.dur != y - x { return Err(format!("{name}: clip {} is {} long, want {}", c.id, w.r.to_frame(n.dur), w.r.to_frame(y - x))) }
            if quiet && n.start != x { return Err(format!("{name}: clip {} begins at {}, want {}", c.id, w.r.to_frame(n.start), w.r.to_frame(x))) }
            // what it shows: the same at the same moment, moved by what the clip moved
            let mut back = Clip::clone(n);
            back.start = c.start + got * a;
            content_stays(c, &back, &name)?;
        }
    }
    // the tightest of them: one frame more is too much for somebody
    // (what a ripple opens between an edge that rolls alone and the clip beside it is not counted on)
    let lone = !steps.is_empty() && moving.iter().any(|x| {
        let (t, i, c) = q.find(x.0).unwrap();
        let other = if x.1 { i.checked_sub(1).map(|k| &t.clips[k]).filter(|l| l.end() == c.start).map(|l| (l.id, false)) } else { t.clips.get(i + 1).filter(|r| r.start == c.end()).map(|r| (r.id, true)) };
        other.is_none_or(|o| !moving.contains(&o))
    });
    if got != d && quiet && !lone {
        let more = got + if d.0 > 0 { fd } else { -fd };
        if place(more).is_some() { return Err(format!("{name}: stopped at {} although one more frame is there ({:?})", w.r.to_frame(got), r.stop)) }
    }
    // linked pictures and sounds that lie over each other are as far apart as they were
    if quiet && linked {
        let after = &p.sequences[&s];
        let pairs = q.video.iter().flat_map(|t| &t.clips).filter(|c| c.link != 0).flat_map(|v| q.audio.iter().flat_map(|t| &t.clips).filter(move |a| a.link == v.link && a.start < v.end() && v.start < a.end()).map(move |a| (v, a)));
        for (v, a) in pairs {
            let (Some(x), Some(y)) = (after.clip(v.id), after.clip(a.id)) else { continue };
            let off = |v: &Clip, a: &Clip| (v.start - v.key_origin) - (a.start - a.key_origin);
            if off(v, a) != off(x, y) { return Err(format!("{name}: clips {} and {} are apart by {}", v.id, a.id, (off(x, y) - off(v, a)).0)) }
        }
    }
    // one edge alone is what the commands for one do
    if named.len() == 1 && by != TrimBy::Over {
        let (c, head) = named[0];
        let mut one = w.p.clone();
        let (t, i, _) = q.find(c).unwrap();
        let r = rippling(RippleOptions::default(), || match by {
            TrimBy::Roll => {
                let (l, r) = if head { (t.adjacent_prev(i).map_or(0, |c| c.id), c) } else { (c, t.adjacent_next(i).map_or(0, |c| c.id)) };
                roll(&mut one, s, l, r, d, linked)
            }
            _ => trim(&mut one, s, c, head, d, by == TrimBy::Ripple, linked),
        });
        match r {
            Ok((x, also)) => if x != got || one.sequences[&s] != p.sequences[&s] || also != said { return Err(format!("{name}: the command for one goes {}, the set {}", x.0, got.0)) },
            Err(e) => return Err(format!("{name}: the command for one refuses: {e:#}")),
        }
    }
    Ok(())
}
#[test]
fn every_set_of_edges_moves_as_one() {
    let get = |k: &str| std::env::var(k).ok().and_then(|x| x.parse::<u64>().ok());
    let n = get("POUNCE_TRIM").unwrap_or(if cfg!(debug_assertions) { 20_000 } else { 300_000 });
    let seed = get("POUNCE_TRIM_SEED").unwrap_or(2);
    let only = get("POUNCE_TRIM_ONE");
    let mut tally: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut found: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for k in only.map_or(0..n, |k| k..k + 1) {
        let mut g = Rng((seed << 40 ^ (k + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        (0..6).for_each(|_| _ = g.below(2));
        let w = two_tracks(&mut g);
        if let Err(e) = check_set(&w, &mut g, &mut tally) {
            let class: String = e.split_whitespace().next().unwrap_or("").to_string() + &e.split(": ").skip(1).collect::<String>().chars().filter(|c| c.is_alphabetic()).take(24).collect::<String>();
            let x = found.entry(class).or_insert((0, format!("POUNCE_TRIM_ONE={k} (seed {seed}): {e}\n  {}", show(&w.p, w.s))));
            x.0 += 1;
        }
    }
    println!("{tally:?}");
    assert!(found.is_empty(), "{}", found.values().map(|(n, x)| format!("{n} x {x}")).collect::<Vec<_>>().join("\n"));
    // most of them were looked at in full, and many moved
    if only.is_none() && n >= 10_000 {
        for (k, (seen, moved)) in &tally {
            let (looked, seen) = (seen / 1_000_000, seen % 1_000_000);
            assert!(looked * 2 > seen && moved * 4 > seen, "{k}: {seen} seen, {looked} in full, {moved} moved");
        }
    }
}
#[test]
fn every_trim_does_what_it_says() {
    let get = |k: &str| std::env::var(k).ok().and_then(|x| x.parse::<u64>().ok());
    let n = get("POUNCE_TRIM").unwrap_or(if cfg!(debug_assertions) { 20_000 } else { 300_000 });
    let seed = get("POUNCE_TRIM_SEED").unwrap_or(1);
    let only = get("POUNCE_TRIM_ONE");
    let mut tally: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut found: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for k in only.map_or(0..n, |k| k..k + 1) {
        let mut g = Rng((seed << 40 ^ (k + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        (0..6).for_each(|_| _ = g.below(2));
        let w = world(&mut g);
        if let Err(e) = check(&w, &mut g, &mut tally) {
            let class: String = e.split_whitespace().next().unwrap_or("").to_string() + &e.split(": ").skip(1).collect::<String>().chars().filter(|c| c.is_alphabetic()).take(24).collect::<String>();
            let x = found.entry(class).or_insert((0, format!("POUNCE_TRIM_ONE={k} (seed {seed}): {e}\n  {}", show(&w.p, w.s))));
            x.0 += 1;
        }
    }
    println!("{tally:?}");
    assert!(found.is_empty(), "{}", found.values().map(|(n, x)| format!("{n} x {x}")).collect::<Vec<_>>().join("\n"));
}
