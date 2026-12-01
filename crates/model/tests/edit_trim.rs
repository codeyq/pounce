//! Trimming: ripple, roll, slip, slide, trim to, extend.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time { R24.from_frame(n) }
/// V1+A1: A [0,100)@100 B [100,150)@300 C [150,250)@600, media 1000 frames.
fn abc() -> (Rig, [(Id, Id); 3]) {
    let mut g = Rig::new(R24);
    let ids = [g.put(0, 100, 200), g.put(100, 300, 350), g.put(150, 600, 700)];
    (g, ids)
}
#[test]
fn trim_moves_one_edge_of_a_linked_pair() {
    let (mut g, [a, _, c]) = abc();
    let s = g.s;
    assert_eq!(trim(&mut g.p, s, a.0, false, f(-30), false, true).unwrap(), f(-30));
    assert_eq!(trim(&mut g.p, s, c.1, true, f(10), false, true).unwrap(), f(10));
    g.is("V1 0-70@100 100-150@300 160-250@610 | A1 0-70@100 100-150@300 160-250@610");
    // neighbours limit the way back, both ways
    assert_eq!(trim(&mut g.p, s, a.0, false, f(500), false, true).unwrap(), f(30));
    assert_eq!(trim(&mut g.p, s, c.0, true, f(-500), false, true).unwrap(), f(-10));
    g.is("V1 0-100@100 100-150@300 150-250@600 | A1 0-100@100 100-150@300 150-250@600");
    // one frame minimum
    assert_eq!(trim(&mut g.p, s, a.0, false, f(-500), false, true).unwrap(), f(-99));
    assert_eq!(trim(&mut g.p, s, c.0, true, f(500), false, true).unwrap(), f(99));
    g.is("V1 0-1@100 100-150@300 249-250@699 | A1 0-1@100 100-150@300 249-250@699");
    assert_eq!(trim(&mut g.p, s, a.0, false, f(0), false, true).unwrap(), f(0));
}
#[test]
fn trim_stops_at_the_end_of_the_media() {
    for r in RATES {
        for ripple in [false, true] {
            let mut g = Rig::new(r);
            let (v, _) = g.put(500, 20, 970);
            let (s, f) = (g.s, |n| r.from_frame(n));
            assert_eq!(trim(&mut g.p, s, v, true, f(-100), ripple, true).unwrap(), f(-20));
            assert_eq!(trim(&mut g.p, s, v, false, f(100), ripple, true).unwrap(), f(30));
            assert_eq!(trim(&mut g.p, s, v, false, f(1), ripple, true).unwrap(), f(0));
            g.is(if ripple { "V1 500-1500@0 | A1 500-1500@0" } else { "V1 480-1480@0 | A1 480-1480@0" });
        }
    }
}
#[test]
fn trim_without_link_makes_a_split_edit() {
    let (mut g, [a, b, _]) = abc();
    let s = g.s;
    assert_eq!(trim(&mut g.p, s, b.1, true, f(15), false, false).unwrap(), f(15));
    assert_eq!(trim(&mut g.p, s, a.1, false, f(15), false, false).unwrap(), f(15));
    g.is("V1 0-100@100 100-150@300 150-250@600 | A1 0-115@100 115-150@315 150-250@600");
    // linked trim of the split edit: both ends move by the same amount
    assert_eq!(trim(&mut g.p, s, a.0, false, f(-20), false, true).unwrap(), f(-20));
    g.is("V1 0-80@100 100-150@300 150-250@600 | A1 0-95@100 115-150@315 150-250@600");
}
#[test]
fn ripple_trim_moves_everything_behind() {
    let (mut g, [a, b, _]) = abc();
    g.put_v(130, 900, 960, "V2");
    let (s, music) = (g.s, g.put_a(0, 0, 250, "A2"));
    assert_eq!(trim(&mut g.p, s, a.0, false, f(20), true, true).unwrap(), f(20));
    g.is("V1 0-120@100 120-170@300 170-270@600 | V2 150-210@900 | A1 0-120@100 120-170@300 170-270@600 | A2 0-250@0");
    assert_eq!(trim(&mut g.p, s, a.0, false, f(-20), true, true).unwrap(), f(-20));
    g.is("V1 0-100@100 100-150@300 150-250@600 | V2 130-190@900 | A1 0-100@100 100-150@300 150-250@600 | A2 0-250@0");
    // head: the clip stays where it is, its content starts later and the rest moves left
    assert_eq!(trim(&mut g.p, s, b.0, true, f(10), true, true).unwrap(), f(10));
    g.is("V1 0-100@100 100-140@310 140-240@600 | V2 120-180@900 | A1 0-100@100 100-140@310 140-240@600 | A2 0-250@0");
    assert_eq!(trim(&mut g.p, s, b.0, true, f(-30), true, true).unwrap(), f(-30));
    g.is("V1 0-100@100 100-170@280 170-270@600 | V2 150-210@900 | A1 0-100@100 100-170@280 170-270@600 | A2 0-250@0");
    assert_eq!(g.c(music).dur, f(250));
}
#[test]
fn ripple_trim_of_a_split_edit_uses_each_tracks_own_edit() {
    let (mut g, [a, b, _]) = abc();
    let s = g.s;
    trim(&mut g.p, s, b.1, true, f(15), false, false).unwrap();
    trim(&mut g.p, s, a.1, false, f(15), false, false).unwrap();
    trim(&mut g.p, s, a.0, false, f(-40), true, true).unwrap();
    g.is("V1 0-60@100 60-110@300 110-210@600 | A1 0-75@100 75-110@315 110-210@600");
    trim(&mut g.p, s, a.0, false, f(40), true, true).unwrap();
    g.is("V1 0-100@100 100-150@300 150-250@600 | A1 0-115@100 115-150@315 150-250@600");
}
#[test]
fn roll_moves_the_cut_only() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(20), true).unwrap(), f(20));
    g.is("V1 0-120@100 120-150@320 150-250@600 | A1 0-120@100 120-150@320 150-250@600");
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(90), true).unwrap(), f(29), "one frame of B stays");
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(-1000), true).unwrap(), f(-148), "one frame of A stays");
    g.is("V1 0-1@100 1-150@201 150-250@600 | A1 0-1@100 1-150@201 150-250@600");
    // the last edit has a gap behind it
    assert_eq!(roll(&mut g.p, s, c.0, 0, f(1000), true).unwrap(), f(300));
    assert_eq!(roll(&mut g.p, s, 0, a.0, f(-10), true).unwrap(), f(0), "nothing left of the start");
    assert!(roll(&mut g.p, s, a.0, c.0, f(1), true).is_err() && roll(&mut g.p, s, 0, 0, f(1), true).is_err());
    g.ok();
}
#[test]
fn roll_is_limited_by_handles() {
    let mut g = Rig::new(R24);
    let (a, b) = (g.put(0, 0, 995), g.put(995, 3, 100));
    let s = g.s;
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(50), true).unwrap(), f(5));
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(-50), true).unwrap(), f(-8));
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(-50), true).unwrap(), f(0), "zero handles");
    g.is("V1 0-992@0 992-1092@0 | A1 0-992@0 992-1092@0");
}
#[test]
fn roll_takes_split_edits_and_foreign_partners_along() {
    let (mut g, [a, b, _]) = abc();
    let s = g.s;
    // sound cut 15 frames later than picture: both cuts move
    trim(&mut g.p, s, b.1, true, f(15), false, false).unwrap();
    trim(&mut g.p, s, a.1, false, f(15), false, false).unwrap();
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(10), true).unwrap(), f(10));
    g.is("V1 0-110@100 110-150@310 150-250@600 | A1 0-125@100 125-150@325 150-250@600");
    // both on the right are unlinked: that side was freed, the sound's edit stays where it is
    let (mut g, [a, b, _]) = abc();
    unlink(&mut g.p, s, &[b.0, b.1]).unwrap();
    assert_eq!(roll(&mut g.p, s, a.0, b.0, f(10), true).unwrap(), f(10));
    g.is("V1 0-110@100 110-150@310 150-250@600 | A1 0-100@100 100-150@300 150-250@600");
}
#[test]
fn slip_changes_content_only() {
    for reverse in [false, true] {
        let (mut g, [a, b, c]) = abc();
        let s = g.s;
        let beside = |g: &Rig| [a.0, a.1, c.0, c.1].map(|i| g.c(i).clone());
        let were = beside(&g);
        if reverse {
            set_speed(&mut g.p, s, b.0, 1.0, true, false, false, true).unwrap();
        }
        g.p.clip_mut(s, b.0).unwrap().video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(7), 50.0)).unwrap();
        let shown = |g: &Rig, n: i64| R24.to_frame(g.c(b.0).source_time(f(100 + n)));
        let keyed = |g: &Rig| { let c = g.c(b.0); let tl = c.start + (f(7) - c.key_origin); R24.to_frame(c.source_time(tl)) };
        let (first, at_key) = (shown(&g, 0), keyed(&g));
        assert_eq!(slip(&mut g.p, s, b.0, f(5), true).unwrap(), f(5));
        assert_eq!((shown(&g, 0), keyed(&g)), (first + 5, at_key), "keys stay on content");
        assert_eq!((g.c(b.0).start, g.c(b.0).dur), (f(100), f(50)));
        assert_eq!(g.c(b.0).src_in, g.c(b.1).src_in);
        assert!((g.c(b.1).start, g.c(b.1).dur) == (f(100), f(50)) && beside(&g) == were, "its sound and its neighbours stay where they are");
        assert_eq!(slip(&mut g.p, s, b.0, f(-5000), true).unwrap(), f(-305));
        assert_eq!(slip(&mut g.p, s, b.0, f(5000), true).unwrap(), f(950));
        g.ok();
    }
    let mut g = Rig::new(R24);
    let (s, photo) = (g.s, still(&mut g.p));
    let x = place(&mut g.p, s, &media(photo), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    assert!(slip(&mut g.p, s, x.video[0], f(5), true).is_err());
}
#[test]
fn slide_takes_from_one_neighbour_and_gives_to_the_other() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    assert_eq!(slide(&mut g.p, s, b.0, f(10), true).unwrap(), f(10));
    g.is("V1 0-110@100 110-160@300 160-250@610 | A1 0-110@100 110-160@300 160-250@610");
    assert_eq!(slide(&mut g.p, s, b.0, f(-500), true).unwrap(), f(-109), "one frame of A stays");
    g.is("V1 0-1@100 1-51@300 51-250@501 | A1 0-1@100 1-51@300 51-250@501");
    assert_eq!(slide(&mut g.p, s, b.0, f(500), true).unwrap(), f(198), "one frame of C stays");
    remove_clips(&mut g.p, s, &[c.0], false, true).unwrap();
    assert_eq!(slide(&mut g.p, s, b.0, f(5000), true).unwrap(), f(701), "A runs out of media");
    g.is("V1 0-900@100 900-950@300 | A1 0-900@100 900-950@300");
    let _ = a;
}
#[test]
fn slide_next_to_gaps_moves_into_them() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    remove_clips(&mut g.p, s, &[a.0], false, true).unwrap();
    assert_eq!(slide(&mut g.p, s, b.0, f(-1000), true).unwrap(), f(-100));
    g.is("V1 0-50@300 50-250@500 | A1 0-50@300 50-250@500");
    let _ = c;
}
#[test]
fn trim_to_the_playhead() {
    let (mut g, [_, b, _]) = abc();
    let s = g.s;
    trim_to(&mut g.p, s, &[b.0, b.1], f(120), true, false).unwrap();
    g.is("V1 0-100@100 120-150@320 150-250@600 | A1 0-100@100 120-150@320 150-250@600");
    trim_to(&mut g.p, s, &[b.0, b.1], f(130), false, true).unwrap();
    g.is("V1 0-100@100 120-130@320 130-230@600 | A1 0-100@100 120-130@320 130-230@600");
    trim_to(&mut g.p, s, &[b.0, b.1], f(100), true, false).unwrap();
    g.is("V1 0-100@100 100-130@300 130-230@600 | A1 0-100@100 100-130@300 130-230@600");
    trim_to(&mut g.p, s, &[b.0, b.1], f(115), true, true).unwrap();
    g.is("V1 0-100@100 100-115@315 115-215@600 | A1 0-100@100 100-115@315 115-215@600");
    trim_to(&mut g.p, s, &[b.0, b.1], f(125), false, true).unwrap();
    g.is("V1 0-100@100 100-125@315 125-225@600 | A1 0-100@100 100-125@315 125-225@600");
    for (t, head) in [(125, true), (500, true), (100, false), (126, false)] {
        let e = trim_to(&mut g.p, s, &[b.0], f(t), head, false).unwrap_err().to_string();
        assert!(e.contains("can only move between"), "{e}");
    }
}
#[test]
fn extend_edit_rolls_or_fills_the_gap() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    let extend = |g: &mut Rig, c: Id, head: bool, n: i64| extend_edits(&mut g.p, s, &[(c, head)], f(n), ExtendBy::Roll, true).unwrap();
    assert_eq!(extend(&mut g, b.0, true, 80), [(f(-20), f(-20))]);
    g.is("V1 0-80@100 80-150@280 150-250@600 | A1 0-80@100 80-150@280 150-250@600");
    extend(&mut g, c.0, false, 300);
    g.is("V1 0-80@100 80-150@280 150-300@600 | A1 0-80@100 80-150@280 150-300@600");
    extend(&mut g, a.0, false, 100);
    g.is("V1 0-100@100 100-150@300 150-300@600 | A1 0-100@100 100-150@300 150-300@600");
    // the media ends at frame 1000: 00:00:22:22, not 00:00:37:12
    assert_eq!(extend(&mut g, c.0, false, 900), [(f(600), f(250))], "as far as the media goes, and says so");
    g.is("V1 0-100@100 100-150@300 150-550@600 | A1 0-100@100 100-150@300 150-550@600");
}
/// Every chosen edit gets to the playhead as the trim of the same kind, one after the other, would bring it there; what does not get there says how far it went.
#[test]
fn extending_several_edits_equals_explicit_trims() {
    let mut g = Rng(7);
    let mut seen = std::collections::BTreeMap::<(String, &str), usize>::new();
    for _ in 0..400 {
        // two to four clips on each of three tracks, some linked, some with gaps between
        let mut rig = Rig::new(R24);
        let s = rig.s;
        let mut all: Vec<Id> = vec![];
        for track in ["V1", "V2"] {
            let mut t = g.int(0, 30);
            for _ in 0..g.int(2, 4) {
                let (len, src) = (g.int(5, 60), g.int(0, 900));
                let len = len.min(990 - src);
                all.extend(if track == "V1" { let (v, a) = rig.put(t, src, src + len); vec![v, a] } else { vec![rig.put_v(t, src, src + len, track)] });
                t += len + if g.int(0, 2) == 0 { g.int(1, 20) } else { 0 };
            }
        }
        rig.ok();
        let (t, linked) = (R24.from_frame(g.int(0, 200)), g.int(0, 1) == 0);
        let n = g.int(1, 4) as usize;
        let edits: Vec<(Id, bool)> = (0..n).map(|_| (all[g.int(0, all.len() as i64 - 1) as usize], g.int(0, 1) == 0)).collect();
        for by in [ExtendBy::Roll, ExtendBy::Resize, ExtendBy::Ripple] {
            let edits = if by == ExtendBy::Ripple { &edits[..1] } else { &edits[..] };
            let (mut one, mut many) = (rig.p.clone(), rig.p.clone());
            let want: Result<Vec<(Time, Time)>> = edits
                .iter()
                .map(|(c, head)| {
                    let (tr, i, clip) = one.seq(s).unwrap().find(*c).map(|(t, i, c)| (t.clone(), i, c.clone())).unwrap();
                    let d = t - if *head { clip.start } else { clip.end() };
                    let got = match by {
                        ExtendBy::Roll => {
                            let (l, r) = if *head { (tr.adjacent_prev(i).map_or(0, |c| c.id), *c) } else { (*c, tr.adjacent_next(i).map_or(0, |c| c.id)) };
                            roll(&mut one, s, l, r, d, linked)
                        }
                        _ => trim(&mut one, s, *c, *head, d, by == ExtendBy::Ripple, linked),
                    };
                    got.map(|x| (d, x))
                })
                .collect();
            let got = extend_edits(&mut many, s, edits, t, by, linked);
            match (&want, &got) {
                (Ok(w), Ok(x)) => {
                    assert_eq!(w, x, "{by:?} {edits:?} to {}", R24.to_frame(t));
                    assert!(one.seq(s).unwrap() == many.seq(s).unwrap(), "{by:?} {edits:?}");
                    let k = if x.iter().any(|(a, b)| a != b) { "limited" } else { "there" };
                    *seen.entry((format!("{by:?}"), k)).or_default() += 1;
                }
                (Err(_), Err(_)) => *seen.entry((format!("{by:?}"), "refused")).or_default() += 1,
                _ => panic!("{by:?} {edits:?}: {want:?} {got:?}"),
            }
        }
    }
    for by in ["Roll", "Resize", "Ripple"] {
        for k in ["there", "limited"] {
            assert!(seen.get(&(by.to_string(), k)).is_some_and(|n| *n > 20), "{by} {k}: {seen:?}");
        }
    }
}
struct Rng(u64);
impl Rng {
    /// a to b, both of them too.
    fn int(&mut self, a: i64, b: i64) -> i64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        a + ((self.0 >> 33) % (b - a + 1) as u64) as i64
    }
}
/// A ripple of several edits at one time opens or closes that time once.
#[test]
fn rippled_edits_at_one_time_move_what_follows_once() {
    let (mut g, [a, _, _]) = abc();
    let s = g.s;
    let v2 = g.put_v(60, 100, 140, "V2");
    g.put_v(120, 500, 540, "V2");
    g.is("V1 0-100@100 100-150@300 150-250@600 | V2 60-100@100 120-160@500 | A1 0-100@100 100-150@300 150-250@600");
    let before = g.p.clone();
    let got = extend_edits(&mut g.p, s, &[(a.0, false), (v2, false)], f(110), ExtendBy::Ripple, true).unwrap();
    assert_eq!(got, [(f(10), f(10)); 2]);
    g.is("V1 0-110@100 110-160@300 160-260@600 | V2 60-110@100 130-170@500 | A1 0-110@100 110-160@300 160-260@600");
    // by what the shortest of them can give
    g.p = before.clone();
    let got = extend_edits(&mut g.p, s, &[(a.0, false), (v2, false)], f(40), ExtendBy::Ripple, true).unwrap();
    assert_eq!(got, [(f(-60), f(-39)); 2], "a clip keeps a frame");
    // at different times what follows would move twice
    g.p = before.clone();
    let e = extend_edits(&mut g.p, s, &[(a.0, false), (v2, true)], f(110), ExtendBy::Ripple, true).unwrap_err().to_string();
    assert!(e.contains("one by one") && g.p == before, "{e}");
}
#[test]
fn trims_respect_locked_partners() {
    let (mut g, [a, _, _]) = abc();
    g.tm("A1").locked = true;
    let s = g.s;
    // W3: without a ripple as with one
    let before = g.p.clone();
    let e = trim(&mut g.p, s, a.0, false, f(-30), false, true).unwrap_err().to_string();
    assert!(e.contains("on V1 is linked to a clip on A1, which is locked") && g.p == before, "{e}");
    trim(&mut g.p, s, a.0, false, f(-30), false, false).unwrap();
    g.is("V1 0-70@100 100-150@300 150-250@600 | A1 0-100@100 100-150@300 150-250@600");
    assert!(trim(&mut g.p, s, a.1, false, f(-30), false, true).is_err());
    // a ripple would take the rest out of sync: it stops, unless links are ignored
    let before = g.p.clone();
    let e = trim(&mut g.p, s, a.0, false, f(-30), true, true).unwrap_err().to_string();
    assert!(e.contains("on V1 is linked to a clip on A1, which is locked") && g.p == before, "{e}");
    trim(&mut g.p, s, a.0, false, f(-30), true, false).unwrap();
    g.is("V1 0-40@100 70-120@300 120-220@600 | A1 0-100@100 100-150@300 150-250@600");
}
#[test]
fn keys_fades_and_transitions_survive_trims() {
    let (mut g, [_, b, _]) = abc();
    let s = g.s;
    {
        let c = g.p.clip_mut(s, b.0).unwrap();
        c.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(0), 0.0)).unwrap();
        c.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(50), 100.0)).unwrap();
        (c.fade_in, c.fade_out) = (f(10), f(10));
        c.head = Some(Transition { dur: f(24), ..Default::default() });
    }
    let op = |g: &Rig, n: i64| { let c = g.c(b.0); c.video.float(schemas::clip_video(), "opacity", c.local_time(f(n))) };
    let before = op(&g, 130);
    trim(&mut g.p, s, b.0, true, f(20), false, true).unwrap();
    assert_eq!(op(&g, 130), before);
    trim(&mut g.p, s, b.0, true, f(-30), false, true).unwrap();
    assert_eq!(op(&g, 130), before);
    trim(&mut g.p, s, b.0, false, f(-45), false, true).unwrap();
    let c = g.c(b.0);
    assert_eq!((c.dur, c.fade_in, c.fade_out), (f(5), f(5), f(0)), "fades clamp");
    assert!(c.head.as_ref().is_some_and(|h| h.dur == f(10)), "transition clamps to the clip: {:?}", c.head);
    g.ok();
}

// ------------------------------------------------------------------ V-6, R2: every trim and the linked halves
/// What lies between A and C: a pair, a picture alone, a pair whose sound is cut elsewhere, a picture whose sound is linked to nothing, a sound alone.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Middle { Pair, Picture, Split, Freed, Sound }
fn three(m: Middle) -> (Rig, Id, [(Id, Id); 2]) {
    let mut g = Rig::new(R24);
    let s = g.s;
    let a = g.put(0, 100, 200);
    let (v, au) = g.put(100, 300, 400);
    let c = g.put(200, 500, 600);
    match m {
        Middle::Pair => {}
        Middle::Picture => { unlink(&mut g.p, s, &[v, au]).unwrap(); remove_clips(&mut g.p, s, &[au], false, false).unwrap(); }
        Middle::Split => {
            roll(&mut g.p, s, a.1, au, f(-12), false).unwrap();
            roll(&mut g.p, s, au, c.1, f(9), false).unwrap();
        }
        Middle::Freed => unlink(&mut g.p, s, &[v, au]).unwrap(),
        Middle::Sound => { unlink(&mut g.p, s, &[v, au]).unwrap(); remove_clips(&mut g.p, s, &[v], false, false).unwrap(); }
    }
    let x = if m == Middle::Sound { au } else { v };
    (g, x, [a, c])
}
type Trim = fn(&mut Project, Id, Id, Id, Id, bool) -> Result<()>;
/// (name, moves with a cut of a neighbour, goes to a time, what is done: to the middle clip between two others)
const TRIMS: &[(&str, bool, Trim)] = &[
    ("resize head", false, |p, s, x, _, _, l| trim(p, s, x, true, f(10), false, l).map(drop)),
    ("resize tail", false, |p, s, x, _, _, l| trim(p, s, x, false, f(-10), false, l).map(drop)),
    ("ripple head", false, |p, s, x, _, _, l| trim(p, s, x, true, f(10), true, l).map(drop)),
    ("ripple tail", false, |p, s, x, _, _, l| trim(p, s, x, false, f(-10), true, l).map(drop)),
    ("roll left", true, |p, s, x, a, _, l| roll(p, s, a, x, f(7), l).map(drop)),
    ("roll right", true, |p, s, x, _, c, l| roll(p, s, x, c, f(-7), l).map(drop)),
    ("slip", false, |p, s, x, _, _, l| slip(p, s, x, f(8), l).map(drop)),
    ("slide later", true, |p, s, x, _, _, l| slide(p, s, x, f(8), l).map(drop)),
    ("slide earlier", true, |p, s, x, _, _, l| slide(p, s, x, f(-8), l).map(drop)),
    ("slide far", true, |p, s, x, _, _, l| slide(p, s, x, f(500), l).map(drop)),
    ("slide far back", true, |p, s, x, _, _, l| slide(p, s, x, f(-500), l).map(drop)),
    ("to_playhead head", false, |p, s, x, _, _, l| trim_to_with(p, s, &[x], f(120), true, false, l)),
    ("to_playhead tail", false, |p, s, x, _, _, l| trim_to_with(p, s, &[x], f(180), false, false, l)),
    ("to_playhead ripple", false, |p, s, x, _, _, l| trim_to_with(p, s, &[x], f(180), false, true, l)),
    ("extend head", true, |p, s, x, _, _, _| extend_edits(p, s, &[(x, true)], f(106), ExtendBy::Roll, true).map(drop)),
    ("extend tail", true, |p, s, x, _, _, _| extend_edits(p, s, &[(x, false)], f(194), ExtendBy::Roll, true).map(drop)),
    ("set_source", false, |p, s, x, _, _, l| set_source(p, s, x, f(310), f(390), l).map(drop)),
];
#[test]
fn every_trim_takes_both_halves() {
    let mut moved = 0;
    for m in [Middle::Pair, Middle::Picture, Middle::Split, Middle::Freed, Middle::Sound] {
        for (what, cut, op) in TRIMS {
            // the sound alone has no neighbour on its track in a roll of pictures
            let side = |a: &(Id, Id)| if m == Middle::Sound { a.1 } else { a.0 };
            let offsets = |g: &Rig| -> Vec<(Id, Time, Time)> {
                let q = g.seq();
                q.video[0].clips.iter().filter(|v| v.link != 0).filter_map(|v| {
                    let a = q.audio.iter().flat_map(|t| &t.clips).find(|a| a.link == v.link)?;
                    Some((v.id, v.start - a.start, v.end() - a.end()))
                }).collect()
            };
            // linked: no pair comes apart, whatever is trimmed
            let (mut g, x, [a, c]) = three(m);
            let (before, all) = (offsets(&g), g.show());
            assert_eq!(before.len(), if matches!(m, Middle::Pair | Middle::Split) { 3 } else { 2 });
            // (a time is the same time for both halves; a ripple names what cannot follow: the sound that was freed spans the cut)
            let own = m == Middle::Split && what.starts_with("to_playhead") || m == Middle::Freed && (*cut || what.contains("ripple") || *what == "set_source");
            let sound = g.track("A1").clips.clone();
            if op(&mut g.p, g.s, x, side(&a), side(&c), true).is_ok() && !own {
                assert_eq!(offsets(&g), before, "{what}, {m:?}: {all} -> {}", g.show());
                moved += 1;
            } else if m == Middle::Freed && *cut {
                // the cut of the sound was freed on one side: it stays where it is, in a slide as in a roll
                assert!(g.track("A1").clips == sound, "{what}: {}", g.show());
            }
            g.ok();
            // both halves are whole: nothing of the neighbours is lost or shown twice where a cut moves
            if *cut && m == Middle::Pair {
                assert!(g.show().matches(" | ").count() == 1 && g.seq().tracks().all(|t| t.clips.windows(2).all(|w| w[0].end() == w[1].start)), "{what}: {}", g.show());
            }
            // alone: the other kind stays as it is
            let (mut g, x, [a, c]) = three(m);
            let other = |g: &Rig| if m == Middle::Sound { g.track("V1").clips.clone() } else { g.track("A1").clips.clone() };
            let was = other(&g);
            let done = op(&mut g.p, g.s, x, side(&a), side(&c), false).is_ok();
            if done && !what.contains("ripple") && !what.contains("extend") && *what != "set_source" {
                assert!(other(&g) == was, "{what} alone, {m:?}: {}", g.show());
            }
            // a half on a locked track: refused, or nothing on it would have changed
            let (mut g, x, [a, c]) = three(m);
            let lock = if m == Middle::Sound { "V1" } else { "A1" };
            let (mut free, t) = (g.p.clone(), g.tid(lock));
            let changes = op(&mut free, g.s, x, side(&a), side(&c), true).is_ok() && free.seq(g.s).unwrap().track(t).unwrap().clips != g.track(lock).clips;
            g.p.track_mut(g.s, t).unwrap().locked = true;
            let before = g.p.clone();
            match op(&mut g.p, g.s, x, side(&a), side(&c), true) {
                Err(e) => assert!(g.p == before && (!changes || e.to_string().contains(lock) && e.to_string().contains("locked")), "{what}, {m:?}: {e}"),
                Ok(()) => assert!(!changes, "{what}, {m:?}: {}", g.show()),
            }
        }
    }
    assert!(moved > 60, "{moved}");
}
/// R2 as it was found: the sound of the neighbours, with a gap under the picture that slides.
#[test]
fn a_picture_slides_with_the_sound_of_its_neighbours() {
    let (mut g, x, [a, c]) = three(Middle::Picture);
    let s = g.s;
    assert_eq!(slide(&mut g.p, s, x, f(5), true).unwrap(), f(5));
    g.is("V1 0-105@100 105-205@300 205-300@505 | A1 0-105@100 205-300@505");
    assert_eq!(slide(&mut g.p, s, x, f(-15), true).unwrap(), f(-15));
    g.is("V1 0-90@100 90-190@300 190-300@490 | A1 0-90@100 190-300@490");
    // what the sound of a neighbour has no room for stops it: another clip lies there
    let music = g.put_a(120, 800, 880, "A1");
    assert_eq!(slide(&mut g.p, s, x, f(60), true).unwrap(), f(30));
    g.is("V1 0-120@100 120-220@300 220-300@520 | A1 0-120@100 120-200@800 230-300@530");
    assert_eq!(slide(&mut g.p, s, x, f(60), false).unwrap(), f(60), "alone it is not stopped by it");
    let _ = (music, a, c);
    g.ok();
    // the halves of both neighbours move together: the gap between them is no limit
    let mut g = Rig::new(R24);
    let s = g.s;
    g.put(0, 100, 200);
    let x = g.put_v(100, 300, 306, "V1");
    g.put(106, 500, 600);
    assert_eq!(slide(&mut g.p, s, x, f(-40), true).unwrap(), f(-40));
    g.is("V1 0-60@100 60-66@300 66-206@460 | A1 0-60@100 66-206@460");
    // between gaps a clip moves as far as they go
    for (by, got, want) in [(500, 20, "V1 0-100@100 150-200@300 200-300@500"), (-500, -30, "V1 0-100@100 100-150@300 200-300@500")] {
        let mut g = Rig::new(R24);
        let s = g.s;
        g.put_v(0, 100, 200, "V1");
        let x = g.put_v(130, 300, 350, "V1");
        g.put_v(200, 500, 600, "V1");
        assert_eq!(slide(&mut g.p, s, x, f(by), true).unwrap(), f(got));
        g.is(want);
    }
}

/// Edges that are trimmed as one: each moves once, by what the tightest can give.
#[test]
fn sets_of_edges() {
    let (g, [a, b, c]) = abc();
    let s = g.s;
    let start = g.p.clone();
    let mut g = g;
    let mut set = |by: TrimBy, v: &[(Id, bool)], n: i64, linked: bool, want: &str| {
        g.p = start.clone();
        let r = trim_set(&mut g.p, s, v, by, f(n), linked).unwrap();
        g.is(want);
        (R24.to_frame(r.by), r.stop, r.edges.len())
    };
    // two cuts: what is between them goes along, further than it is long
    let cuts = [(a.0, false), (b.0, true), (b.0, false), (c.0, true)];
    let want = "V1 0-160@100 160-210@360 210-250@660 | A1 0-160@100 160-210@360 210-250@660";
    assert_eq!(set(TrimBy::Edge, &cuts, 60, true, want), (60, None, 8));
    assert_eq!(set(TrimBy::Roll, &[(a.0, false), (c.1, true)], 60, true, want), (60, None, 8));
    // named by the sound as well, it is the same
    assert_eq!(set(TrimBy::Edge, &[cuts.as_slice(), &[(a.1, false), (c.1, true)]].concat(), 60, true, want), (60, None, 8));
    // the last one keeps a frame: that is all that all of them have
    let want = "V1 0-199@100 199-249@399 249-250@699 | A1 0-199@100 199-249@399 249-250@699";
    assert_eq!(set(TrimBy::Edge, &cuts, 120, true, want), (99, Some(Stop::Short(c.0)), 8));
    // a head and a tail at one time that are not linked: all open, or all close, and everything stays in sync
    let want = "V1 0-110@100 110-160@300 160-260@600 | A1 0-100@100 100-160@290 160-260@600";
    assert_eq!(set(TrimBy::Ripple, &[(a.0, false), (b.1, true)], 10, false, want), (10, None, 2));
    assert_eq!(set(TrimBy::Ripple, &[(b.1, true), (a.0, false)], -10, false, want), (-10, None, 2));
    let want = "V1 0-90@100 90-140@300 140-240@600 | A1 0-100@100 100-140@310 140-240@600";
    assert_eq!(set(TrimBy::Ripple, &[(b.1, true), (a.0, false)], 10, false, want), (10, None, 2));
    // at two times: what follows the second moves by both; a clip that opens at both its ends
    let want = "V1 0-110@100 110-160@300 160-270@600 | A1 0-110@100 110-160@300 160-270@600";
    assert_eq!(set(TrimBy::Ripple, &[(a.0, false), (c.0, false)], 10, true, want), (10, None, 4));
    let want = "V1 0-100@100 100-170@290 170-270@600 | A1 0-100@100 100-170@290 170-270@600";
    assert_eq!(set(TrimBy::Ripple, &[(b.0, false), (b.0, true)], 10, true, want), (10, None, 4));
    let want = "V1 0-100@100 100-102@324 102-202@600 | A1 0-100@100 100-102@324 102-202@600";
    assert_eq!(set(TrimBy::Ripple, &[(b.0, false), (b.0, true)], -80, true, want), (-24, Some(Stop::Short(b.0)), 4));
    // one cut rolls and an edge ripples
    let want = "V1 0-110@100 110-150@310 150-260@600 | A1 0-110@100 110-150@310 150-260@600";
    assert_eq!(set(TrimBy::Ripple, &[(a.0, false), (b.0, true), (c.0, false)], 10, true, want), (10, None, 6));
    // what stops it
    assert_eq!(set(TrimBy::Edge, &[(a.0, false), (c.0, false)], 10, true, "V1 0-100@100 100-150@300 150-250@600 | A1 0-100@100 100-150@300 150-250@600"), (0, Some(Stop::Beside(b.0, a.0)), 4));
    assert_eq!(set(TrimBy::Edge, &[(a.0, true)], -10, true, "V1 0-100@100 100-150@300 150-250@600 | A1 0-100@100 100-150@300 150-250@600"), (0, Some(Stop::Start(a.0)), 2));
    assert_eq!(set(TrimBy::Edge, &[(c.0, false)], 900, true, "V1 0-100@100 100-150@300 150-550@600 | A1 0-100@100 100-150@300 150-550@600"), (300, Some(Stop::Media(c.0, false)), 2));
    // over what is beside it, also beside the sound that ends elsewhere
    assert_eq!(set(TrimBy::Over, &[(a.0, false), (c.0, false)], 20, true, "V1 0-120@100 120-150@320 150-270@600 | A1 0-120@100 120-150@320 150-270@600"), (20, None, 4));
    assert_eq!(set(TrimBy::Over, &[(c.0, true)], -60, true, "V1 0-90@100 90-250@540 | A1 0-90@100 90-250@540"), (-60, None, 2));
    assert_eq!(set(TrimBy::Over, &[(a.0, false), (b.0, false)], 60, true, "V1 0-160@100 160-210@360 210-250@660 | A1 0-160@100 160-210@360 210-250@660"), (60, None, 4));
}
/// What a set opens or closes takes the markers along, and needs everybody's unlocked track.
#[test]
fn sets_of_edges_markers_and_locks() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    g.p.seq_mut(s).unwrap().markers = [50, 120, 148, 240, 260].iter().map(|n| Marker { id: 900 + *n as Id, t: f(*n), ..Default::default() }).collect();
    let before = g.p.clone();
    let at = |p: &Project| p.sequences[&s].markers.iter().map(|m| R24.to_frame(m.t)).collect::<Vec<_>>();
    let two = [(a.0, false), (c.0, false)];
    trim_set(&mut g.p, s, &two, TrimBy::Ripple, f(10), true).unwrap();
    assert_eq!(at(&g.p), [50, 130, 158, 250, 280]);
    g.p = before.clone();
    // what closes: a marker inside goes to where it closes, behind heads and before tails
    trim_set(&mut g.p, s, &two, TrimBy::Ripple, f(-10), true).unwrap();
    assert_eq!(at(&g.p), [50, 110, 138, 230, 240]);
    g.p = before.clone();
    trim_set(&mut g.p, s, &[(b.0, true), (c.0, true)], TrimBy::Ripple, f(30), true).unwrap();
    assert_eq!(at(&g.p), [50, 100, 118, 180, 200]);
    g.p = before.clone();
    trim_set(&mut g.p, s, &[(a.0, false), (b.0, true)], TrimBy::Edge, f(10), true).unwrap();
    assert_eq!(at(&g.p), [50, 120, 148, 240, 260]);
    // a locked partner: nothing of it, also where it would only be pushed
    for by in [TrimBy::Roll, TrimBy::Edge, TrimBy::Over, TrimBy::Ripple] {
        g.p = before.clone();
        g.tm("A1").locked = true;
        let held = g.p.clone();
        let e = trim_set(&mut g.p, s, &two, by, f(-10), true).unwrap_err().to_string();
        assert!(e.contains("A1") && g.p == held, "{by:?} {e}");
        let e = trim_set(&mut g.p, s, &[(a.1, false)], by, f(-10), true).unwrap_err().to_string();
        assert!(e.contains("A1 is locked") && g.p == held, "{by:?} {e}");
    }
    assert!(trim_set(&mut g.p, s, &[(a.0, false), (99, true)], TrimBy::Edge, f(1), true).is_err());
    // also a partner that does not go along, because the link has several clips of its track
    g.p = before.clone();
    let late = g.put_a(250, 700, 720, "A1");
    g.p.clip_mut(s, late).unwrap().link = g.p.sequences[&s].clip(c.0).unwrap().link;
    trim(&mut g.p, s, c.1, false, f(-5), false, false).unwrap();
    g.tm("A1").locked = true;
    let held = g.p.clone();
    let one = trim(&mut g.p, s, c.0, false, f(-10), true, true).unwrap_err().to_string();
    let e = trim_set(&mut g.p, s, &[(c.0, false)], TrimBy::Ripple, f(-10), true).unwrap_err().to_string();
    assert!(e == one && g.p == held, "{e} / {one}");
    g.p = before.clone();
    assert_eq!(trim_set(&mut g.p, s, &[], TrimBy::Ripple, f(5), true).unwrap().edges.len(), 0);
    assert!(g.p.sequences[&s] == before.sequences[&s]);
}
#[test]
fn sets_of_edges_and_links() {
    // the sound is cut ten frames later: it goes along once, named or not, and covers what is beside it
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    trim_set(&mut g.p, s, &[(a.1, false), (b.1, true)], TrimBy::Edge, f(10), false).unwrap();
    g.is("V1 0-100@100 100-150@300 150-250@600 | A1 0-110@100 110-150@310 150-250@600");
    let split = g.p.clone();
    for v in [vec![(a.0, false), (b.0, true)], vec![(a.0, false), (b.0, true), (a.1, false), (b.1, true)], vec![(b.1, true), (a.0, false), (b.0, true)]] {
        g.p = split.clone();
        assert_eq!(trim_set(&mut g.p, s, &v, TrimBy::Edge, f(3), true).unwrap().edges.len(), 4);
        g.is("V1 0-103@100 103-150@303 150-250@600 | A1 0-113@100 113-150@313 150-250@600");
    }
    g.p = split.clone();
    trim_set(&mut g.p, s, &[(a.0, false)], TrimBy::Over, f(5), true).unwrap();
    g.is("V1 0-105@100 105-150@305 150-250@600 | A1 0-115@100 115-150@315 150-250@600");
    // what follows the first of its cuts ripples on the other tracks, once
    g.p = split.clone();
    let top = g.put_v(120, 500, 540, "V2");
    trim_set(&mut g.p, s, &[(a.1, false), (a.0, false)], TrimBy::Ripple, f(5), true).unwrap();
    g.is("V1 0-105@100 105-155@300 155-255@600 | V2 125-165@500 | A1 0-115@100 115-155@310 155-255@600");
    let _ = top;
    // the clips behind the cut are not linked, those before it are: all four sides named, each moves once
    let (mut g, [a, b, _]) = abc();
    unlink(&mut g.p, s, &[b.0]).unwrap();
    for v in [[(a.0, false), (b.0, true), (a.1, false), (b.1, true)], [(b.1, true), (a.1, false), (b.0, true), (a.0, false)]] {
        let mut p = g.p.clone();
        assert_eq!(trim_set(&mut p, s, &v, TrimBy::Edge, f(5), true).unwrap().edges.len(), 4);
        std::mem::swap(&mut g.p, &mut p);
        g.is("V1 0-105@100 105-150@305 150-250@600 | A1 0-105@100 105-150@305 150-250@600");
        std::mem::swap(&mut g.p, &mut p);
    }
    // two that each take a third one along, which is neither: it moves once; a ripple would open twice for it and is refused
    let (mut g, [_, _, c2]) = abc();
    let _ = c;
    let s = g.s;
    let (p1, p2) = (g.put_v(150, 500, 540, "V2"), g.put_v(190, 540, 600, "V2"));
    for id in [p1, p2] {
        let link = g.p.sequences[&s].clip(c2.0).unwrap().link;
        g.p.clip_mut(s, id).unwrap().link = link;
    }
    // the sound ends elsewhere, and is alone on its track
    trim(&mut g.p, s, c2.1, false, f(5), false, false).unwrap();
    g.is("V1 0-100@100 100-150@300 150-250@600 | V2 150-190@500 190-250@540 | A1 0-100@100 100-150@300 150-255@600");
    let before = g.p.clone();
    let r = trim_set(&mut g.p, s, &[(p2, false), (c2.1, false)], TrimBy::Edge, f(-2), true).unwrap();
    assert_eq!(r.edges.len(), 3);
    g.is("V1 0-100@100 100-150@300 150-248@600 | V2 150-190@500 190-248@540 | A1 0-100@100 100-150@300 150-253@600");
    g.p = before.clone();
    let e = trim_set(&mut g.p, s, &[(p2, false), (c2.1, false)], TrimBy::Ripple, f(-2), true).unwrap_err().to_string();
    assert!(e.contains(&format!("clip:{} would move twice", c2.0)) && g.p == before, "{e}");
}
