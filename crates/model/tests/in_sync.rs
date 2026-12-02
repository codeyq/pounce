//! edit-ripple-sync-safe: a ripple trim that keeps sync. Whatever lies on the other tracks, what is behind the edit is shown and heard the same time later
//! or earlier on every track, what is in front of it stays, and what spans the place is padded or loses what is closed.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, a: i64, b: i64) -> i64 {
        a + (self.next() % (b - a) as u64) as i64
    }
}
/// What a track shows at a frame: the medium and the frame of it (half frames of the sound, which need not lie on the grid of pictures).
fn shows(s: &Sequence, track: Id, n: i64) -> Option<(Id, i64, u32)> {
    let t = s.tracks().find(|t| t.id == track).unwrap();
    t.at(f(n)).map(|(_, c)| (c.media, (c.source_time(f(n)).0 as f64 / f(1).0 as f64 * 2.0).round() as i64, c.stream))
}
/// Pictures and their sound on V1/A1, inserts on V2, music and effects with lengths of their own on A2 and A3, gaps everywhere.
fn timeline(r: &mut Rng) -> (Rig, Vec<Id>) {
    let mut g = Rig::new(R24);
    add_track(&mut g.p, g.s, TrackKind::Audio, None, "").unwrap();
    let mut own = vec![];
    let mut at = r.range(0, 10);
    while at < 400 {
        let (n, a) = (r.range(6, 70), r.range(60, 500));
        own.push(g.put(at, a, a + n).0);
        at += n + if r.range(0, 3) == 0 { r.range(1, 20) } else { 0 };
    }
    for (track, sound) in [("V2", false), ("A2", true), ("A3", true)] {
        let mut at = r.range(0, 80);
        while at < 420 {
            let (n, a) = (r.range(3, 160), r.range(60, 400));
            if sound { g.put_a(at, a, a + n, track) } else { g.put_v(at, a, a + n, track) };
            at += n + r.range(0, 60);
        }
    }
    // (whether a track follows ordinary ripples makes no difference)
    for t in ["V2", "A2", "A3"] {
        g.tm(t).sync_lock = r.range(0, 2) == 0;
    }
    (g, own)
}
#[test]
fn nothing_behind_the_edit_loses_sync_on_any_track() {
    let (mut padded, mut trimmed, mut done) = (0, 0, 0);
    for seed in 1..400u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut g, own) = timeline(&mut r);
        g.ok();
        let id = own[r.range(0, own.len() as i64) as usize];
        let (head, want) = (r.range(0, 2) == 0, r.range(-60, 60));
        let before = g.seq().clone();
        let c = before.clip(id).unwrap().clone();
        let s = g.s;
        let (d, told) = trim_in_sync(&mut g.p, s, id, head, f(want), true).unwrap_or_else(|e| panic!("seed {seed}: {e:#}"));
        g.ok();
        let d = R24.to_frame_round(d);
        // how much later what follows is, and what of the old timeline is gone
        let (n, a, b) = match head {
            true => (-d, R24.to_frame_round(c.start), R24.to_frame_round(c.start) + d.max(0)),
            false => (d, R24.to_frame_round(c.end()) + d.min(0), R24.to_frame_round(c.end())),
        };
        let after = g.seq().clone();
        let end = R24.to_frame_round(before.duration()) + 5;
        let mine = before.find(id).unwrap().0.id;
        let sound = before.tracks().find(|t| t.kind == TrackKind::Audio && t.clips.iter().any(|x| x.link != 0 && x.link == c.link)).map(|t| t.id);
        for t in before.tracks() {
            for x in b..end {
                assert_eq!(shows(&after, t.id, x + n), shows(&before, t.id, x), "seed {seed}: {} at {x}, {n} later ({want} of {}, head {head})", before.track_label(t.id), c.name);
            }
            for x in 0..a {
                // (a head that opens keeps its place: what it shows there is what was trimmed away before)
                if t.id != mine && Some(t.id) != sound || x < R24.to_frame_round(c.start) {
                    assert_eq!(shows(&after, t.id, x), shows(&before, t.id, x), "seed {seed}: {} at {x}, in front of the edit", before.track_label(t.id));
                }
            }
            // opened: nothing on the other tracks
            if n > 0 && t.id != mine && Some(t.id) != sound {
                for x in b..b + n {
                    assert_eq!(shows(&after, t.id, x), None, "seed {seed}: {} in what was opened", before.track_label(t.id));
                }
            }
        }
        // the clip itself is as much longer or shorter, and what is told is what happened
        let now = after.clip(id).unwrap();
        assert_eq!(R24.to_frame_round(now.dur - c.dur), n, "seed {seed}");
        for (track, clip, by) in &told {
            let t = before.tracks().find(|t| t.id == *track).unwrap();
            let was = t.clips.iter().find(|x| x.id == *clip).unwrap();
            assert!(was.start < f(b) && was.end() > f(a) && *track != mine, "seed {seed}");
            if by.0 > 0 {
                padded += 1;
                assert_eq!(*by, f(n), "seed {seed}");
            } else {
                trimmed += 1;
                assert_eq!(*by, was.start.max(f(a)) - was.end().min(f(b)), "seed {seed}");
            }
        }
        let spanning = |t: &TrackRef| t.clips.iter().filter(|x| if n > 0 { x.start < f(b) && x.end() > f(b) } else { x.start < f(b) && x.end() > f(a) && n != 0 }).count();
        let others: usize = before.tracks().filter(|t| t.id != mine && Some(t.id) != sound).map(spanning).sum();
        assert_eq!(told.len(), if n == 0 { 0 } else { others }, "seed {seed}: {told:?}");
        done += (n != 0) as i32;
    }
    assert!(done > 250 && padded > 60 && trimmed > 60, "{done} {padded} {trimmed}");
}
/// What an ordinary ripple leaves out of sync: music across the cut stays whole there, and what lies behind it moves; with keep_sync it is cut.
#[test]
fn it_differs_from_a_ripple_where_something_spans_the_cut() {
    let mut g = Rig::new(R24);
    let a = g.put(0, 100, 200).0;
    g.put(100, 300, 400);
    g.put_a(50, 0, 100, "A2");
    let s = g.s;
    let mut plain = g.p.clone();
    trim(&mut plain, s, a, false, f(-20), true, true).unwrap();
    assert_eq!(show(&plain, s), "V1 0-80@100 80-180@300 | A1 0-80@100 80-180@300 | A2 50-150@0");
    trim_in_sync(&mut g.p, s, a, false, f(-20), true).unwrap();
    g.is("V1 0-80@100 80-180@300 | A1 0-80@100 80-180@300 | A2 50-80@0 80-130@50");
    // and opened again
    trim_in_sync(&mut g.p, s, a, false, f(10), true).unwrap();
    g.is("V1 0-90@100 90-190@300 | A1 0-90@100 90-190@300 | A2 50-80@0 90-140@50");
    g.ok();
}
#[test]
fn a_locked_track_behind_the_edit_stops_it() {
    let mut g = Rig::new(R24);
    let a = g.put(0, 100, 200).0;
    g.put(100, 300, 400);
    g.put_a(50, 0, 100, "A2");
    g.tm("A2").locked = true;
    let (s, was) = (g.s, g.p.clone());
    let e = trim_in_sync(&mut g.p, s, a, false, f(-20), true).unwrap_err().to_string();
    assert!(e.contains("A2 is locked") && g.p == was, "{e}");
    // one that ends in front of it does not
    g.tm("A2").locked = false;
    let long = g.track("A2").clips[0].id;
    trim(&mut g.p, s, long, false, f(-60), false, false).unwrap();
    g.tm("A2").locked = true;
    trim_in_sync(&mut g.p, s, a, false, f(-5), true).unwrap();
    g.ok();
}
/// Trims to a place (the keys Q and W, with several clips and split edits) and extended edits: behind them nothing loses sync either; of one pair that is
/// cut at one time both are the ripple of the same length.
#[test]
fn trims_to_a_place_keep_sync_too() {
    let (mut split, mut whole, mut longer) = (0, 0, 0);
    for seed in 1..400u64 {
        let mut r = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
        let (mut g, own) = timeline(&mut r);
        let s = g.s;
        let id = own[r.range(0, own.len() as i64) as usize];
        let head = r.range(0, 2) == 0;
        // every other pair is cut at two times
        let link = g.seq().clip(id).unwrap().link;
        let sound = g.seq().tracks().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| t.clips.clone()).find(|c| c.link == link && link != 0).map(|c| c.id);
        if let Some(a) = sound.filter(|_| r.range(0, 2) == 0) {
            let by = f(r.range(1, 5) * if head { 1 } else { -1 });
            trim(&mut g.p, s, a, head, by, false, false).unwrap();
        }
        let before = g.seq().clone();
        let at = |q: &Sequence, c: Id| q.clip(c).map(|c| if head { c.start } else { c.end() }).unwrap();
        let ends: Vec<i64> = [Some(id), sound].into_iter().flatten().map(|c| R24.to_frame_round(at(&before, c))).collect();
        let (lo, hi) = (*ends.iter().min().unwrap(), *ends.iter().max().unwrap());
        let c = before.clip(id).unwrap().clone();
        let (from, to) = (R24.to_frame_round(c.start), R24.to_frame_round(c.end()));
        // inside of the clip, or (at one time) further out
        let out = lo == hi && r.range(0, 4) == 0;
        let t = match (out, head) {
            (true, true) => lo - r.range(1, 30),
            (true, false) => hi + r.range(1, 30),
            (_, true) if hi + 1 < to => r.range(hi + 1, to),
            (_, false) if from + 1 < lo => r.range(from + 1, lo),
            _ => continue,
        };
        let base = g.p.clone();
        let Ok(told) = trim_to_in_sync(&mut g.p, s, &[id], f(t), head, true) else {
            assert!(out, "seed {seed}: refused inside of the clip");
            assert_eq!(g.p, base, "seed {seed}: refused and changed");
            continue;
        };
        g.ok();
        let after = g.seq().clone();
        // closed: as much as all of them lose
        let n = if head { hi - t } else { t - lo };
        let (b, a) = if head { (t.max(hi), t.min(lo)) } else { (hi, t.min(lo)) };
        for k in before.tracks() {
            for x in b..R24.to_frame_round(before.duration()) + 5 {
                assert_eq!(shows(&after, k.id, x + n), shows(&before, k.id, x), "seed {seed}: {} at {x}, {n} later (to {t}, head {head})", before.track_label(k.id));
            }
            for x in 0..a {
                assert_eq!(shows(&after, k.id, x), shows(&before, k.id, x), "seed {seed}: {} at {x}, in front of it", before.track_label(k.id));
            }
        }
        split += (lo != hi) as i32;
        longer += out as i32;
        if lo == hi {
            whole += 1;
            let mut p = base.clone();
            let (d, same) = trim_in_sync(&mut p, s, id, head, f(t - lo), true).unwrap();
            assert_eq!((d, &same, p.seq(s)), (f(t - lo), &told, g.p.seq(s)), "seed {seed}");
            let mut p = base.clone();
            let (moved, same) = extend_in_sync(&mut p, s, &[(id, head)], f(t), true).unwrap();
            assert_eq!((moved[0].1, &same, p.seq(s)), (f(t - lo), &told, g.p.seq(s)), "seed {seed}");
        }
    }
    assert!(split > 60 && whole > 60 && longer > 15, "{split} {whole} {longer}");
}
