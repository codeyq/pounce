//! V-6, W3: an edit never leaves a pair apart because one of the two lies on a locked track. One oracle for every edit: what it would do if the
//! track were not locked. Would it move, cut or change the locked partner (of something it touches): it is refused, the refusal names the track, and
//! nothing has changed. Else it does what it would do without the lock, and the locked track is as it was.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::collections::HashMap;

fn abc() -> (Rig, [(Id, Id); 3]) {
    let mut g = Rig::new(R24);
    let x = [g.put(100, 100, 200), g.put(200, 300, 400), g.put(300, 600, 700)];
    (g, x)
}
#[track_caller]
fn refused<R: std::fmt::Debug>(g: &mut Rig, lock: &str, what: &str, f: impl FnOnce(&mut Project, Id) -> Result<R>) {
    let before = g.p.clone();
    let (s, want) = (g.s, format!("{lock}, which is locked"));
    let e = match f(&mut g.p, s) {
        Ok(r) => panic!("{what} with {lock} locked was accepted ({r:?}): {}", g.show()),
        Err(e) => e.to_string(),
    };
    assert!(e.contains(&want) || e.contains(&format!("{lock} is locked")), "{what}: {lock} is not named: {e}");
    assert!(g.p == before, "{what}: something changed");
}
/// The reviewer's list, on each of the two tracks.
#[test]
fn a_locked_partner_stops_every_edit_of_its_clip() {
    let f = |n: i64| R24.from_frame(n);
    for (lock, side) in [("A1", 0), ("V1", 1)] {
        let pick = |x: &(Id, Id)| if side == 0 { x.0 } else { x.1 };
        type Op = fn(&mut Project, Id, [Id; 3]) -> Result<()>;
        let ops: Vec<(&str, Op)> = vec![
            ("move", |p, s, x| move_clips(p, s, &[x[2]], R24.from_frame(10), 0, PlaceMode::Overwrite, false, true).map(drop)),
            ("move to the left over its neighbour", |p, s, x| move_clips(p, s, &[x[1]], R24.from_frame(-10), 0, PlaceMode::Overwrite, false, true).map(drop)),
            ("insert-move", |p, s, x| move_clips(p, s, &[x[2]], R24.from_frame(-200), 0, PlaceMode::Insert, false, true).map(drop)),
            ("duplicate", |p, s, x| move_clips(p, s, &[x[2]], R24.from_frame(200), 0, PlaceMode::Overwrite, true, true).map(drop)),
            ("delete", |p, s, x| remove_clips(p, s, &[x[1]], false, true)),
            ("ripple delete", |p, s, x| remove_clips(p, s, &[x[1]], true, true)),
            ("split", |p, s, x| split_clip(p, s, x[1], R24.from_frame(240), true).map(drop)),
            ("split everything", |p, s, _| split(p, s, R24.from_frame(240), &[], true).map(drop)),
            ("lift", |p, s, _| lift(p, s, R24.from_frame(220), R24.from_frame(240), &[])),
            ("lift whole clips", |p, s, _| lift(p, s, R24.from_frame(200), R24.from_frame(300), &[])),
            ("extract", |p, s, _| extract(p, s, R24.from_frame(220), R24.from_frame(240), &[])),
            ("extract whole clips at the end", |p, s, _| extract(p, s, R24.from_frame(300), R24.from_frame(400), &[])),
            ("trim of the head", |p, s, x| trim(p, s, x[1], true, R24.from_frame(10), false, true).map(drop)),
            ("trim of the tail", |p, s, x| trim(p, s, x[1], false, R24.from_frame(-10), false, true).map(drop)),
            ("ripple trim", |p, s, x| trim(p, s, x[1], false, R24.from_frame(-10), true, true).map(drop)),
            ("roll", |p, s, x| roll(p, s, x[0], x[1], R24.from_frame(10), true).map(drop)),
            ("slip", |p, s, x| slip(p, s, x[1], R24.from_frame(10), true).map(drop)),
            ("slide", |p, s, x| slide(p, s, x[1], R24.from_frame(10), true).map(drop)),
            ("extend", |p, s, x| extend_edits(p, s, &[(x[1], false)], R24.from_frame(310), ExtendBy::Roll, true).map(drop)),
            ("faster", |p, s, x| set_speed(p, s, x[1], 2.0, false, false, false, true)),
            ("faster, rippled", |p, s, x| set_speed(p, s, x[1], 2.0, false, true, false, true)),
            ("faster, as long", |p, s, x| set_speed(p, s, x[1], 1.5, false, false, true, true)),
            ("backwards", |p, s, x| set_speed(p, s, x[1], 1.0, true, false, true, true)),
            ("other part of the media", |p, s, x| set_source(p, s, x[1], R24.from_frame(320), R24.from_frame(380), true).map(drop)),
        ];
        for (what, op) in ops {
            let (mut g, x) = abc();
            let ids = [0, 1, 2].map(|i| pick(&x[i]));
            g.tm(lock).locked = true;
            refused(&mut g, lock, what, |p, s| op(p, s, ids));
            // unlocked it goes, and both are still together
            let (mut g, x) = abc();
            let ids = [0, 1, 2].map(|i| pick(&x[i]));
            op(&mut g.p, g.s, ids).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            assert!(apart(&g).is_empty(), "{what}: {}", g.show());
        }
        // a cut that can be joined again
        let (mut g, x) = abc();
        let s = g.s;
        split_clip(&mut g.p, s, pick(&x[1]), f(240), true).unwrap();
        g.tm(lock).locked = true;
        refused(&mut g, lock, "join", |p, s| join_through(p, s, pick(&x[1])));
    }
}
/// What goes where: nothing is put on another track than the one that is meant, and nothing there is cut.
#[test]
fn nothing_is_placed_past_a_locked_track() {
    for (lock, mode) in ["A1", "V1"].into_iter().flat_map(|l| [PlaceMode::Overwrite, PlaceMode::Insert, PlaceMode::Append, PlaceMode::FitToFill, PlaceMode::RippleOverwrite, PlaceMode::Replace].map(|m| (l, m))) {
        let (mut g, _) = abc();
        let (narration, title) = (g.put_a(0, 0, 400, "A2"), g.put_v(0, 0, 400, "V2"));
        g.tm(lock).locked = true;
        let src = range(g.m, R24, 800, 830);
        let fill = (mode == PlaceMode::FitToFill).then(|| R24.from_frame(60));
        refused(&mut g, lock, &format!("place {mode:?}"), |p, s| place(p, s, &src, mode, R24.from_frame(220), None, None, fill));
        assert!(g.c(narration).dur == g.f(400) && g.c(title).dur == g.f(400));
    }
    // the second stream of a recording goes to the track after the first one, not to one behind a locked one
    let mut g = Rig::new(R24);
    g.m = footage(&mut g.p, R24, 1000, 2);
    add_track(&mut g.p, g.s, TrackKind::Audio, None, "").unwrap();
    let bed = g.put_a(0, 0, 400, "A3");
    g.tm("A2").locked = true;
    let src = range(g.m, R24, 800, 830);
    refused(&mut g, "A2", "place of two sounds", |p, s| place(p, s, &src, PlaceMode::Overwrite, R24.from_frame(220), None, None, None));
    assert_eq!(g.c(bed).dur, g.f(400));
    // a track that is named, and one that is not targeted
    let (mut g, _) = abc();
    g.tm("A1").locked = true;
    let (s, a2) = (g.s, g.tid("A2"));
    let src = range(g.m, R24, 800, 830);
    place(&mut g.p, s, &src, PlaceMode::Overwrite, R24.from_frame(500), None, Some(a2), None).unwrap();
    g.tm("A1").target = false;
    place(&mut g.p, s, &src, PlaceMode::Overwrite, R24.from_frame(600), None, None, None).unwrap();
    assert!(g.show().contains("A2 500-530@800 600-630@800"), "{}", g.show());
    // on top looks for a free one: that is what it is for
    g.tm("A1").target = true;
    place(&mut g.p, s, &src, PlaceMode::PlaceOnTop, R24.from_frame(220), None, None, None).unwrap();
    assert!(g.show().contains("V2 220-250@800") && g.show().contains("A2 220-250@800"), "{}", g.show());
}
/// What moves nothing of the partner, and what is meant for one of the two.
#[test]
fn what_leaves_the_partner_alone_goes() {
    let f = |n: i64| R24.from_frame(n);
    for (lock, side) in [("A1", 0), ("V1", 1)] {
        let (mut g, x) = abc();
        let pick = |i: usize| if side == 0 { x[i].0 } else { x[i].1 };
        let (s, was) = (g.s, g.track(lock).clone());
        g.tm(lock).locked = true;
        // alone, on purpose
        move_clips(&mut g.p, s, &[pick(2)], f(10), 0, PlaceMode::Overwrite, false, false).unwrap();
        trim(&mut g.p, s, pick(0), false, f(-10), false, false).unwrap();
        slip(&mut g.p, s, pick(0), f(5), false).unwrap();
        split_clip(&mut g.p, s, pick(1), f(250), false).unwrap();
        remove_clips(&mut g.p, s, &[pick(2)], false, false).unwrap();
        // nothing of it moves
        set_enabled(&mut g.p, s, &[pick(0)], false).unwrap();
        move_clips(&mut g.p, s, &[pick(0)], Time::ZERO, 1, PlaceMode::Overwrite, false, true).unwrap();
        // a picture over the picture (the other sound over the sound): the partner stays whole under it
        let (src, on) = (SourceSpec { want_audio: side == 1, want_video: side == 0, ..range(g.m, R24, 800, 820) }, g.tid(if side == 0 { "V1" } else { "A1" }));
        let (v, a) = if side == 0 { (Some(on), None) } else { (None, Some(on)) };
        place(&mut g.p, s, &src, PlaceMode::Overwrite, f(210), v, a, None).unwrap();
        lift(&mut g.p, s, f(260), f(270), &[on]).unwrap();
        // unlinked
        unlink(&mut g.p, s, &[pick(1)]).unwrap();
        slip(&mut g.p, s, pick(1), f(5), true).unwrap();
        // what can change nothing
        let (w, b) = (g.track(lock).clips.clone(), was.clips.clone());
        assert!(w == b, "{lock} changed");
        g.ok();
    }
}
/// Pairs of which the content does not lie as it was shot: (link, frames).
fn apart(g: &Rig) -> Vec<(Id, i64)> {
    let mut zero: HashMap<Id, Vec<Time>> = HashMap::new();
    for c in g.seq().tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0 && c.kind == ClipKind::Media && !c.freeze && c.remap.len() < 2) {
        let at = if c.reverse { c.start + c.src_in.mul_f64(1.0 / c.speed) + c.dur } else { c.start - c.src_in.mul_f64(1.0 / c.speed) };
        zero.entry(c.link).or_default().push(at);
    }
    zero.into_iter().filter_map(|(l, v)| Some((l, g.r.to_frame_round(*v.iter().max()? - *v.iter().min()?)))).filter(|x| x.1 != 0).collect()
}

// ------------------------------------------------------------------ every edit
struct Dice(u64);
impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
    fn range(&mut self, a: i64, b: i64) -> i64 {
        a + self.below((b - a) as u64) as i64
    }
    fn chance(&mut self, p: u64) -> bool {
        self.below(100) < p
    }
}
/// A timeline of pairs, J and L cuts, sound and picture alone, and a pair across tracks.
fn timeline(d: &mut Dice) -> Rig {
    let mut g = Rig::new(R24);
    let mut at = d.range(0, 30);
    for _ in 0..d.range(3, 7) {
        let (len, src) = (d.range(20, 60), d.range(50, 700));
        let on = if d.chance(75) { ("V1", "A1") } else { ("V2", "A2") };
        let (v, _) = g.put_on(at, src, src + len, on.0, on.1);
        if d.chance(25) {
            // a cut that can be joined again
            let (s, t) = (g.s, g.f(at + d.range(1, len)));
            split_clip(&mut g.p, s, v, t, true).unwrap();
        } else if d.chance(35) {
            // a J or L cut
            let (s, by) = (g.s, g.f(d.range(-8, 9)));
            let _ = trim(&mut g.p, s, v, d.chance(50), by, false, false);
        }
        at += len + if d.chance(40) { d.range(0, 15) } else { 0 };
    }
    if d.chance(40) {
        let a = d.range(0, at);
        g.put_a(a, 0, d.range(10, 80), "A2");
    }
    if d.chance(40) {
        let a = d.range(0, at);
        g.put_v(a, 0, d.range(10, 80), "V2");
    }
    g
}
type Edit = Box<dyn Fn(&mut Project, Id) -> Result<()>>;
fn edit(d: &mut Dice, g: &Rig) -> (String, Edit) {
    let all: Vec<Id> = g.seq().tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let end = g.r.to_frame(g.seq().duration());
    let c = all[d.below(all.len() as u64) as usize];
    let c2 = all[d.below(all.len() as u64) as usize];
    let by = g.f(d.range(-30, 31));
    let t = g.f(d.range(0, end));
    let len = g.f(d.range(1, 40));
    let (head, ripple, copy) = (d.chance(50), d.chance(35), d.chance(30));
    let tracks: Vec<Id> = match d.below(3) {
        0 => vec![],
        _ => vec![g.tid(["V1", "V2", "A1", "A2"][d.below(4) as usize])],
    };
    let speed = [0.5, 0.8, 1.25, 2.0][d.below(4) as usize];
    let (dtr, mode) = (d.range(-1, 2) as i32, if d.chance(30) { PlaceMode::Insert } else { PlaceMode::Overwrite });
    let src = { let a = d.range(0, 900); SourceSpec { want_video: d.chance(80), want_audio: d.chance(80), ..range(g.m, g.r, a, a + d.range(5, 60)) } };
    let pm = [PlaceMode::Insert, PlaceMode::Overwrite, PlaceMode::Append, PlaceMode::PlaceOnTop, PlaceMode::Replace, PlaceMode::FitToFill, PlaceMode::RippleOverwrite][d.below(7) as usize];
    let named = d.chance(30).then(|| (g.tid(["V1", "V2"][d.below(2) as usize]), g.tid(["A1", "A2"][d.below(2) as usize])));
    let (slo, shi) = { let a = d.range(0, 800); (g.f(a), g.f(a + d.range(5, 80))) };
    let payload = d.chance(50).then(|| copy_clips(&g.p, g.s, &expand_linked(g.seq(), &[c2])).unwrap());
    let what = d.below(24);
    let say = format!("{what}: clip {c} {c2}, by {}, t {}, len {}, head {head}, ripple {ripple}, copy {copy}, tracks {tracks:?}, speed {speed}, dtrack {dtr}, {mode:?} {pm:?} {named:?} {src:?}", by.secs() * 24.0, t.secs() * 24.0, len.secs() * 24.0);
    let f: Edit = match what {
        0..=2 => Box::new(move |p, s| move_clips(p, s, &[c], by, dtr, mode, copy, true).map(drop)),
        3 => Box::new(move |p, s| if c == c2 { remove_clips(p, s, &[c], ripple, true) } else { remove_clips(p, s, &[c, c2], ripple, true) }),
        4 => Box::new(move |p, s| split_clip(p, s, c, t, true).map(drop)),
        5 => Box::new(move |p, s| split(p, s, t, &tracks, true).map(drop)),
        6 => Box::new(move |p, s| lift(p, s, t, t + len, &tracks)),
        7 => Box::new(move |p, s| extract(p, s, t, t + len, &tracks)),
        8 | 9 => Box::new(move |p, s| trim(p, s, c, head, by, ripple, true).map(drop)),
        10 => Box::new(move |p, s| roll(p, s, c, 0, by, true).map(drop)),
        11 => Box::new(move |p, s| slip(p, s, c, by, true).map(drop)),
        12 => Box::new(move |p, s| slide(p, s, c, by, true).map(drop)),
        13 => Box::new(move |p, s| extend_edits(p, s, &[(c, head)], t, ExtendBy::Roll, true).map(drop)),
        14 => Box::new(move |p, s| set_speed(p, s, c, speed, head, ripple, copy, true)),
        15 => Box::new(move |p, s| set_source(p, s, c, slo, shi, true).map(drop)),
        16 | 17 => Box::new(move |p, s| place(p, s, &src, pm, t, named.map(|n| n.0), named.map(|n| n.1), (pm == PlaceMode::FitToFill).then_some(len)).map(drop)),
        18 => Box::new(move |p, s| join_through(p, s, c)),
        19 => Box::new(move |p, s| insert_freeze(p, s, c, t, len).map(drop)),
        20 => Box::new(move |p, s| paste_clips(p, s, payload.as_ref().context("nothing copied")?, t, mode, dtr).map(drop)),
        21 => Box::new(move |p, s| { let tr = p.sequences[&s].find(c).map(|x| x.0.id).unwrap(); close_all_gaps(p, s, tr).map(drop) }),
        22 => Box::new(move |p, s| insert_gap(p, s, t, len)),
        _ => Box::new(move |p, s| make_compound(p, s, &[c], "").map(drop)),
    };
    (say, f)
}
/// Where a clip lies and what it shows.
fn timing(c: &Clip) -> (Time, Time, Time, u64, bool, bool, usize) {
    (c.start, c.dur, c.src_in, c.speed.to_bits(), c.reverse, c.freeze, c.remap.len())
}
/// The clips of every track but `lock`, without ids that are given in another order.
fn others(p: &Project, s: Id, lock: Id) -> Vec<(Id, Vec<(Id, (Time, Time, Time, u64, bool, bool, usize), bool)>)> {
    let known = p.next_id;
    let _ = known;
    p.sequences[&s].tracks().filter(|t| t.id != lock).map(|t| (t.id, t.clips.iter().map(|c| (c.media, timing(c), c.link != 0)).collect())).collect()
}
#[test]
fn all_of_it_or_nothing() {
    let (mut d, mut kinds) = (Dice(std::env::var("PN_SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(0x5eed_1234_abcd)), HashMap::<(String, &str), usize>::new());
    let n = std::env::var("PN_ROUNDS").ok().and_then(|n| n.parse().ok()).unwrap_or(12000);
    for round in 0..n {
        let g = timeline(&mut d);
        let (say, f) = edit(&mut d, &g);
        for lock in ["V1", "A1", "V2", "A2"] {
            let id = g.tid(lock);
            // what it does without the lock
            let mut free = g.p.clone();
            let done = f(&mut free, g.s);
            let mut p = g.p.clone();
            p.track_mut(g.s, id).unwrap().locked = true;
            let before = p.clone();
            let got = f(&mut p, g.s);
            let at = || format!("round {round}, {lock} locked, {say}\nbefore {}\nfree   {} {done:?}\nnow    {} {got:?}", show(&before, g.s), show(&free, g.s), show(&p, g.s));
            let kind = say.split(':').next().unwrap().to_string();
            let named = |e: &AnyError| e.to_string().contains(&format!("{lock}, which is locked")) || e.to_string().contains(&format!("{lock} is locked"));
            if let Err(e) = &got {
                assert!(p == before, "{}\nrefused, and something changed", at());
                assert!(done.is_err() || named(e), "{}\nthe refusal does not name the track", at());
                *kinds.entry((kind, if done.is_err() { "fails anyway" } else { "refused" })).or_default() += 1;
                continue;
            }
            // the locked track is as it was
            assert!(p.sequences[&g.s].track(id).unwrap().clips == before.sequences[&g.s].track(id).unwrap().clips, "{}\nthe locked track changed", at());
            // a partner that the edit would have moved or cut, of something that it touches
            let old = &before.sequences[&g.s];
            if done.is_ok() {
                let freed = &free.sequences[&g.s];
                let state = |s: &Sequence, c: &Clip| s.clip(c.id).map(|x| timing(x));
                let touched: Vec<Id> = old.tracks().filter(|t| t.id != id).flat_map(|t| &t.clips).filter(|c| c.link != 0 && state(&p.sequences[&g.s], c) != Some(timing(c))).map(|c| c.link).collect();
                let hurt = old.track(id).unwrap().clips.iter().find(|c| touched.contains(&c.link) && state(freed, c) != Some(timing(c)));
                assert!(hurt.is_none(), "{}\nwithout the lock the edit changes clip {} on {lock}, which is linked to what it touches", at(), hurt.unwrap().id);
                // nothing linked: the same as without the lock on every other track, as far as the lock had no part in it
                let same = freed.track(id).is_some_and(|t| t.clips == old.track(id).unwrap().clips);
                if same {
                    assert!(others(&p, g.s, id) == others(&free, g.s, id), "{}\nit did something else than without the lock", at());
                }
            }
            // no pair of which one lies on the locked track has moved apart
            let now = &p.sequences[&g.s];
            for l in old.track(id).unwrap().clips.iter().filter(|c| c.link != 0) {
                for c in old.tracks().filter(|t| t.id != id).flat_map(|t| &t.clips).filter(|c| c.link == l.link) {
                    let Some(x) = now.clip(c.id) else { continue };
                    // what the edit means by itself (another sound in the place of this one)
                    let freed = &free.sequences[&g.s];
                    if done.is_ok() && freed.clip(c.id).map(|y| timing(y)) == Some(timing(x)) && freed.clip(l.id).map(|y| timing(y)) == Some(timing(l)) {
                        continue;
                    }
                    let zero = |c: &Clip| c.start - c.src_in.mul_f64(1.0 / c.speed);
                    let plain = |c: &Clip| !c.reverse && !c.freeze && c.remap.len() < 2;
                    assert!(!plain(c) || !plain(x) || x.speed != c.speed || (zero(x) - zero(c)).abs() < g.f(1), "{}\nclip {} left clip {} on {lock}", at(), c.id, l.id);
                }
            }
            assert!(pn_model::validate::validate(&p).is_empty(), "{}", at());
            *kinds.entry((kind, "done")).or_default() += 1;
        }
    }
    // the dice reach both ends of every edit
    let mut k: Vec<_> = kinds.iter().collect();
    k.sort();
    println!("{k:?}");
    for what in 0..24 {
        for end in ["done", "refused"] {
            let n = kinds.get(&(what.to_string(), end)).copied().unwrap_or(0);
            assert!(n > 10, "{what} {end}: {n}");
        }
    }
}
