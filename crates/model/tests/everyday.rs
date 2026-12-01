//! Gaps, replacing, lengths, sound between frames, timelines of many sources: every rule once, with numbers.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::validate::validate;
use pn_model::*;
use std::sync::Arc;

#[test]
fn gaps_are_found_trimmed_and_set() {
    let mut g = Rig::new(R24);
    g.put(10, 100, 148);
    g.put(100, 300, 348);
    let (s, v) = (g.s, g.tid("V1"));
    let f = |n| R24.from_frame(n);
    let at = |g: &Rig| gaps_of(g.seq(), &[v]).iter().map(|x| (R24.to_frame(x.from), R24.to_frame(x.to))).collect::<Vec<_>>();
    assert_eq!(at(&g), [(0, 10), (58, 100)]);
    assert!(gap_at(g.seq(), v, f(58)).is_some() && gap_at(g.seq(), v, f(100)).is_none() && gap_at(g.seq(), v, f(148)).is_none());
    // with ripple the gap gets longer, linked sound and what has sync lock go along
    assert_eq!(trim_gap(&mut g.p, s, v, f(60), false, f(8), true, true).unwrap(), f(8));
    g.is("V1 10-58@100 108-156@300 | A1 10-58@100 108-156@300");
    // its head later: shorter
    assert_eq!(trim_gap(&mut g.p, s, v, f(60), true, f(20), true, true).unwrap(), f(20));
    g.is("V1 10-58@100 88-136@300 | A1 10-58@100 88-136@300");
    // no further than closed
    assert_eq!(trim_gap(&mut g.p, s, v, f(60), false, f(-100), true, true).unwrap(), f(-30));
    g.is("V1 10-58@100 58-106@300 | A1 10-58@100 58-106@300");
    assert_eq!(at(&g), [(0, 10)]);
    assert!(trim_gap(&mut g.p, s, v, f(60), false, f(3), true, true).is_err());
    // without ripple the clip on that side is trimmed
    set_gap(&mut g.p, s, v, f(0), f(50)).unwrap();
    g.is("V1 50-98@100 98-146@300 | A1 50-98@100 98-146@300");
    assert_eq!(trim_gap(&mut g.p, s, v, f(0), false, f(-12), false, true).unwrap(), f(-12));
    g.is("V1 38-98@88 98-146@300 | A1 38-98@88 98-146@300");
    let e = trim_gap(&mut g.p, s, v, f(0), true, f(2), false, true).unwrap_err().to_string();
    assert!(e.contains("begins where the timeline begins"), "{e}");
    assert_eq!(set_gap(&mut g.p, s, v, f(0), Time::ZERO).unwrap(), f(-38));
    g.is("V1 0-60@88 60-108@300 | A1 0-60@88 60-108@300");
}
#[test]
fn gaps_on_several_tracks_close_in_one_ripple() {
    let mut g = Rig::new(R24);
    g.put(10, 100, 148);
    g.put(100, 300, 348);
    // music across both gaps stays whole and where it is
    let music = g.put_a(0, 0, 400, "A2");
    let before = g.c(music).clone();
    let (s, v, a) = (g.s, g.tid("V1"), g.tid("A1"));
    let all: Vec<(Id, Time)> = gaps_of(g.seq(), &[v, a]).iter().map(|x| (x.track, x.from)).collect();
    assert_eq!(all.len(), 4);
    assert_eq!(close_gaps(&mut g.p, s, &all).unwrap(), 4);
    g.is("V1 0-48@100 48-96@300 | A1 0-48@100 48-96@300 | A2 0-400@0");
    assert!(*g.c(music) == before);
    // the length of a gap somewhere else: the named track is divided, the rest moves whole
    let t = g.f(20);
    paste_gap(&mut g.p, s, t, R24.from_frame(5), &[v]).unwrap();
    assert!(g.show().starts_with("V1 0-20@100 25-53@120 53-101@300"), "{}", g.show());
    g.ok();
}
#[test]
fn locked_tracks_refuse_gap_edits() {
    let mut g = Rig::new(R24);
    g.put_v(10, 100, 148, "V1");
    g.tm("V1").locked = true;
    let (s, v, before) = (g.s, g.tid("V1"), g.p.clone());
    let t = g.f(0);
    for r in [trim_gap(&mut g.p, s, v, t, false, t + Time::SECOND, true, true).map(drop), set_gap(&mut g.p, s, v, t, Time::SECOND).map(drop), close_gaps(&mut g.p, s, &[(v, t)]).map(drop), paste_gap(&mut g.p, s, t, Time::SECOND, &[v])] {
        assert!(r.unwrap_err().to_string().contains("locked"));
    }
    assert!(g.p == before);
}
/// Every alignment puts exactly the frames it promises into the slot, at every rate.
#[test]
fn replaced_clips_show_the_frames_that_were_asked_for() {
    for r in RATES {
        let mut g = Rig::new(r);
        let m = footage(&mut g.p, r, 600, 1);
        let (v, a) = g.put(50, 100, 148);
        let (s, f) = (g.s, |n| r.from_frame(n));
        let base = g.p.clone();
        let shown = |g: &Rig, n: i64| r.to_frame(g.c(v).source_time(f(n)));
        let heard = |g: &Rig, n: i64| r.to_frame(g.c(a).source_time(f(n)));
        let slot = |g: &Rig| (r.to_frame(g.c(v).start), r.to_frame(g.c(v).end()), g.c(v).link == g.c(a).link && g.c(v).link != 0, g.c(v).media == m && g.c(a).media == m);
        for (align, src, first) in [
            (ReplaceAlign::Head, range(m, r, 200, 300), 200),
            (ReplaceAlign::Tail, range(m, r, 200, 300), 252),
            (ReplaceAlign::Tail, media(m), 552),
            (ReplaceAlign::Sync { at: f(60), source: f(400) }, media(m), 390),
            (ReplaceAlign::Sync { at: f(50), source: f(0) }, media(m), 0),
            (ReplaceAlign::Sync { at: f(97), source: f(599) }, media(m), 552),
        ] {
            g.p = base.clone();
            replace_clip(&mut g.p, s, v, &src, align, ReplaceKeep::default()).unwrap();
            g.ok();
            assert_eq!(slot(&g), (50, 98, true, true), "{align:?}");
            for k in [0, 1, 20, 47] {
                assert_eq!((shown(&g, 50 + k), heard(&g, 50 + k)), (first + k, first + k), "{r} {align:?} +{k}");
            }
        }
        // the whole range at the speed that fills the slot
        g.p = base.clone();
        replace_clip(&mut g.p, s, v, &range(m, r, 200, 296), ReplaceAlign::Fit, ReplaceKeep::default()).unwrap();
        g.ok();
        assert_eq!((slot(&g), g.c(v).speed, shown(&g, 50), shown(&g, 97)), ((50, 98, true, true), 2.0, 200, 294), "{r}");
        // kept speed
        g.p = base.clone();
        set_speed(&mut g.p, s, v, 0.5, false, true, true, true).unwrap();
        replace_clip(&mut g.p, s, v, &media(m), ReplaceAlign::Sync { at: f(60), source: f(400) }, ReplaceKeep { speed: true, ..Default::default() }).unwrap();
        g.ok();
        assert_eq!((g.c(v).speed, shown(&g, 60), shown(&g, 62)), (0.5, 400, 401), "{r}");
        // backwards: the frame lies under the place, what comes before it is later
        g.p = base.clone();
        replace_clip(&mut g.p, s, v, &SourceSpec { speed: -1.0, ..media(m) }, ReplaceAlign::Sync { at: f(60), source: f(400) }, ReplaceKeep::default()).unwrap();
        g.ok();
        assert_eq!((shown(&g, 59), shown(&g, 60), shown(&g, 61)), (401, 400, 399), "{r}");
        // what does not cover the slot is refused, with numbers, and nothing changes
        g.p = base.clone();
        for (at, source, says) in [(f(60), f(5), "5 of 10 frames before it"), (f(60), f(590), "10 of 38 from it on")] {
            let e = replace_clip(&mut g.p, s, v, &media(m), ReplaceAlign::Sync { at, source }, ReplaceKeep::default()).unwrap_err().to_string();
            assert!(e.contains(says), "{r}: {e}");
        }
        assert!(g.p == base);
    }
}
#[test]
fn what_stays_of_a_replaced_clip_is_chosen() {
    let mut g = Rig::new(R24);
    let m = footage(&mut g.p, R24, 600, 1);
    let (v, a) = g.put(0, 100, 148);
    let s = g.s;
    add_node(&mut g.p, s, v, NodeType::Corrector, 0, false, false).unwrap();
    {
        let id = g.p.new_id();
        let c = g.p.clip_mut(s, v).unwrap();
        c.fx.push(Effect::new(id, "glow"));
        c.video.set_f(schemas::clip_video(), "opacity", 50.0).unwrap();
        c.fade_in = R24.from_frame(6);
        g.p.clip_mut(s, a).unwrap().audio.set_f(schemas::clip_audio(), "volume", -6.0).unwrap();
    }
    let base = g.p.clone();
    for (keep, want) in [
        (ReplaceKeep::default(), (true, true, true, true)),
        (ReplaceKeep { grade: false, ..Default::default() }, (false, true, true, true)),
        (ReplaceKeep { fx: false, transform: false, ..Default::default() }, (true, false, false, true)),
        (ReplaceKeep { audio: false, ..Default::default() }, (true, true, true, false)),
    ] {
        g.p = base.clone();
        replace_clip(&mut g.p, s, v, &media(m), ReplaceAlign::Head, keep).unwrap();
        g.ok();
        let (c, d) = (g.c(v), g.c(a));
        assert_eq!((c.grade.is_some(), !c.fx.is_empty(), !c.video.is_empty(), !d.audio.is_empty()), want);
        assert_eq!((c.fade_in, c.media, d.media), (R24.from_frame(6), m, m));
    }
}
/// Lengths are exact; what cannot be is refused as a whole, with what is possible.
#[test]
fn many_lengths_in_one_edit() {
    for r in RATES {
        let mut g = Rig::new(r);
        let s = g.s;
        let photo = still(&mut g.p);
        let v1 = g.tid("V1");
        let ids: Vec<Id> = (0..4).map(|i| place(&mut g.p, s, &SourceSpec { media: photo, ..Default::default() }, PlaceMode::Overwrite, r.from_frame(i * 200), Some(v1), None, Some(r.from_frame(100))).unwrap().video[0]).collect();
        let f = |n| r.from_frame(n);
        let out = set_lengths(&mut g.p, s, &ids, Length::To(f(37)), LengthBy::Trim, true, true, false).unwrap();
        assert_eq!(out.iter().map(|x| (x.clip, r.to_frame(x.was), r.to_frame(x.now))).collect::<Vec<_>>(), ids.iter().map(|i| (*i, 100, 37)).collect::<Vec<_>>());
        // the gaps between them stay as long as they were
        g.is("V1 0-37@0 137-174@0 274-311@0 411-448@0");
        set_lengths(&mut g.p, s, &ids, Length::By(f(3)), LengthBy::Trim, true, true, false).unwrap();
        g.is("V1 0-40@0 140-180@0 280-320@0 420-460@0");
    }
    let mut g = Rig::new(R24);
    let (s, f) = (g.s, |n| R24.from_frame(n));
    let (v, _) = g.put(0, 900, 948);
    let (w, _) = g.put(48, 100, 148);
    let base = g.p.clone();
    // 1000 frames of media: 100 can be had
    let e = set_lengths(&mut g.p, s, &[v, w], Length::To(f(200)), LengthBy::Trim, true, true, false).unwrap_err().to_string();
    assert!(e.contains(&format!("clip:{v} can be at most 100 frames long, its media end there")) && !e.contains(&format!("clip:{w} can")), "{e}");
    assert!(g.p == base);
    let out = set_lengths(&mut g.p, s, &[v, w], Length::To(f(200)), LengthBy::Trim, true, true, true).unwrap();
    assert_eq!(out.iter().map(|x| (R24.to_frame(x.now), R24.to_frame(x.want))).collect::<Vec<_>>(), [(100, 200), (200, 200)]);
    g.is("V1 0-100@900 100-300@100 | A1 0-100@900 100-300@100");
    // at another speed the source range stays
    g.p = base.clone();
    set_lengths(&mut g.p, s, &[v, w], Length::To(f(96)), LengthBy::Speed, true, true, false).unwrap();
    g.is("V1 0-96@900x0.5 96-192@100x0.5 | A1 0-96@900x0.5 96-192@100x0.5");
    for n in [7, 13, 48, 61, 101, 960, 4800] {
        g.p = base.clone();
        set_lengths(&mut g.p, s, &[v], Length::To(f(n)), LengthBy::Speed, true, true, false).unwrap();
        g.ok();
        let c = g.c(v);
        assert_eq!(R24.to_frame_round(c.dur), n);
        let (lo, hi) = c.source_range();
        assert!((lo - f(900)).abs() <= Time(64) && (hi - f(948)).abs() <= f(48).mul_f64(1.0 / n as f64) + Time(64), "{n}: {lo:?} {hi:?}");
    }
    // without ripple there has to be room
    g.p = base.clone();
    let e = set_lengths(&mut g.p, s, &[v], Length::To(f(60)), LengthBy::Trim, false, true, false).unwrap_err().to_string();
    assert!(e.contains("at most 48 frames long, the next clip is there"), "{e}");
    let e = set_lengths(&mut g.p, s, &[v], Length::By(f(-48)), LengthBy::Trim, true, true, false).unwrap_err().to_string();
    assert!(e.contains("keeps at least one frame"), "{e}");
    assert!(g.p == base);
}
#[test]
fn sound_moves_between_frames() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(48, 100, 148);
    let b = g.put_a(100, 300, 348, "A1");
    let (s, fd) = (g.s, R24.frame_dur());
    assert!(out_of_sync(g.seq()).is_empty());
    let tenth = Time(fd.0 / 10);
    assert_eq!(nudge_sound(&mut g.p, s, &[a], tenth, SoundBy::Move).unwrap(), tenth);
    g.ok();
    assert_eq!((g.c(a).start, g.c(a).src_in, out_of_sync(g.seq())), (g.f(48) + tenth, g.f(100), vec![(v, a, tenth)]));
    // as far as the next clip, and the start of the timeline
    assert_eq!(nudge_sound(&mut g.p, s, &[a], fd * 40, SoundBy::Move).unwrap(), fd * 4 - tenth);
    assert_eq!(g.c(a).end(), g.c(b).start);
    assert_eq!(nudge_sound(&mut g.p, s, &[a, b], -fd * 400, SoundBy::Move).unwrap(), -fd * 52);
    assert_eq!(g.c(a).start, Time::ZERO);
    g.ok();
    // slipped: the edges stay, the sample that was heard at t is heard at t + d
    let mut g = Rig::new(R24);
    let (v, a) = g.put(48, 100, 148);
    let s = g.s;
    let at = g.f(60);
    let was = g.c(a).source_time(at);
    for d in [Time(14_700), Time(-1_234_567), tenth, -fd * 3] {
        let now = g.c(a).source_time(at);
        assert_eq!(nudge_sound(&mut g.p, s, &[a], d, SoundBy::Slip).unwrap(), d);
        assert_eq!((g.c(a).source_time(at + d), g.c(a).start, g.c(a).dur), (now, g.f(48), g.f(48)));
        g.ok();
    }
    let sum = Time(14_700 - 1_234_567) + tenth - fd * 3;
    assert_eq!((g.c(a).source_time(at), out_of_sync(g.seq())), (was - sum, vec![(v, a, sum)]));
    // no further than its media reach
    assert_eq!(nudge_sound(&mut g.p, s, &[a], fd * 5000, SoundBy::Slip).unwrap(), g.c(a).src_in + fd * 100 - g.c(a).src_in - sum + Time(32));
    g.ok();
    assert!(nudge_sound(&mut g.p, s, &[v], tenth, SoundBy::Move).unwrap_err().to_string().contains("is not sound"));
}
#[test]
fn timelines_of_many_sources() {
    let mut g = Rig::new(R24);
    let (a, b) = (footage(&mut g.p, R24, 100, 1), footage(&mut g.p, R24, 60, 1));
    let f = |n| R24.from_frame(n);
    let p0 = g.p.clone();
    let one = |m| SourceSpec { media: m, ..Default::default() };
    let x = build_sequence(&mut g.p, &[one(a), one(b)], &Build { name: "x".into(), gap: f(12), ..Default::default() }).unwrap();
    assert_eq!(show(&g.p, x.seq), "V1 0-100@0 112-172@0 | A1 0-100@0 112-172@0");
    assert_eq!((x.clips.len(), x.notes.len()), (4, 0));
    // ends are left for the transitions
    let t = Transition { dur: f(16), ..Default::default() };
    let y = build_sequence(&mut g.p, &[one(a), one(b), one(a)], &Build { trim_ends: f(8), transition: Some(t), ..Default::default() }).unwrap();
    assert_eq!(show(&g.p, y.seq), "V1 0-84@8 84-128@8 128-212@8 | A1 0-84@8 84-128@8 128-212@8");
    let q = &g.p.sequences[&y.seq];
    assert!(q.video[0].clips.iter().skip(1).all(|c| c.head.as_ref().is_some_and(|h| h.kind == "cross_dissolve" && h.dur == f(16))) && y.notes.is_empty(), "{:?}", y.notes);
    assert!(q.audio[0].clips.iter().skip(1).all(|c| c.head.as_ref().is_some_and(|h| h.kind == "audio_fade")));
    // marked ranges get handles as far as there are any
    let z = build_sequence(&mut g.p, &[range(a, R24, 5, 40)], &Build { handles: f(10), ..Default::default() }).unwrap();
    assert_eq!((show(&g.p, z.seq).as_str(), z.notes.len()), ("V1 0-50@0 | A1 0-50@0", 1));
    assert!(validate(&g.p).is_empty());
    // all or nothing
    let before = g.p.clone();
    assert!(build_sequence(&mut g.p, &[one(a), one(987)], &Build::default()).is_err());
    assert!(build_sequence(&mut g.p, &[one(a), one(b)], &Build { gap: f(1), transition: Some(Transition::default()), ..Default::default() }).unwrap_err().to_string().contains("touch"));
    assert!(g.p == before && p0.sequences.len() == 1);
}
#[test]
fn every_clip_once_more_with_handles() {
    let mut g = Rig::new(R24);
    let (s, f) = (g.s, |n| R24.from_frame(n));
    let (v, _) = g.put(0, 4, 52);
    let (w, _) = g.put(48, 500, 548);
    set_speed(&mut g.p, s, w, 2.0, false, true, false, true).unwrap();
    add_node(&mut g.p, s, w, NodeType::Corrector, 0, false, false).unwrap();
    let title = place(&mut g.p, s, &SourceSpec { kind: ClipKind::Title, ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    let before = g.p.sequences[&s].clone();
    let b = with_handles(&mut g.p, s, &[], f(10), f(5), "").unwrap();
    // 4 frames before the first one, 10 frames of the timeline are 20 of the fast one
    assert_eq!(show(&g.p, b.seq), "V1 0-62@0 67-111@480x2");
    assert!(b.notes.iter().any(|n| n.contains(&format!("clip:{v} has handles of 4 and 10 of 10"))) && b.notes.iter().any(|n| n.contains(&format!("clip:{title} is left out"))), "{:?}", b.notes);
    let q = &g.p.sequences[&b.seq];
    assert!(q.video[0].clips[1].grade.is_some() && q.video[0].clips.iter().all(|c| c.link == 0 && c.id != v && c.id != w));
    assert!(Arc::ptr_eq(&before, &g.p.sequences[&s]) && validate(&g.p).is_empty());
}

#[test]
fn a_gap_is_filled_exactly_and_nothing_else_changes() {
    let mut g = Rig::new(R24);
    g.put(10, 100, 148);
    g.put(100, 300, 348);
    let (s, v, a) = (g.s, g.tid("V1"), g.tid("A1"));
    let gap = |g: &Rig, t: Id| gap_at(g.seq(), t, R24.from_frame(70)).unwrap();
    let src = range(g.m, R24, 500, 600);
    // the picture's track alone: no sound comes along
    let (x, y) = (gap(&g, v), gap(&g, a));
    let r = fill_gap(&mut g.p, s, &[x], &src, false).unwrap();
    assert_eq!((r.video.len(), r.audio.len()), (1, 0));
    g.is("V1 10-58@100 58-100@500 100-148@300 | A1 10-58@100 100-148@300");
    let mut g2 = Rig::new(R24);
    g2.put(10, 100, 148);
    g2.put(100, 300, 348);
    let (both, t) = ([gap(&g2, g2.tid("V1")), gap(&g2, g2.tid("A1"))], g2.s);
    let r = fill_gap(&mut g2.p, t, &both, &src, true).unwrap();
    g2.ok();
    let (c, d) = (g2.c(r.video[0]).clone(), g2.c(r.audio[0]).clone());
    assert_eq!((c.start, c.end(), d.start, d.end()), (R24.from_frame(58), R24.from_frame(100), R24.from_frame(58), R24.from_frame(100)));
    assert!(c.link != 0 && c.link == d.link && (c.speed - 100.0 / 42.0).abs() < 1e-9);
    // not enough media, another time, a gap that is gone: refused, nothing changes
    let before = g.p.clone();
    let short = range(g.m, R24, 980, 1000);
    for (gaps, src) in [(vec![y], &short), (vec![x], &src), (vec![], &src)] {
        assert!(fill_gap(&mut g.p, s, &gaps, src, false).is_err());
        assert!(g.p == before);
    }
}
