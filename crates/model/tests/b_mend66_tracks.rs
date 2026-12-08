//! Two hands on one timeline of tracks (fault 5 of judge 48b): edits that each move all that lies behind them both hold, also where they move it as far; what both did counts once.
use pn_base::*;
use pn_model::edit as ed;
use pn_model::*;

fn f(n: i64) -> Time {
    FrameRate::new(25, 1).from_frame(n)
}
fn fr(t: Time) -> i64 {
    FrameRate::new(25, 1).to_frame_round(t)
}
struct Film {
    p: Project,
    s: Id,
    /// Eight shots of fifty frames on V1; five titles on V2, all behind the sixth.
    shots: Vec<Id>,
    over: Vec<Id>,
}
fn film() -> Film {
    let mut p = Project::default();
    let s = ed::new_sequence(&mut p, "A", FrameRate::new(25, 1), 64, 64, 3, 1).unwrap();
    let mut put = |p: &mut Project, track: usize, at: i64, long: i64| {
        let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_in: Some(Time::ZERO), src_out: Some(f(long)), ..Default::default() };
        let track = p.seq(s).unwrap().video[track].id;
        ed::place(p, s, &spec, ed::PlaceMode::Overwrite, f(at), Some(track), None, None).unwrap().video[0]
    };
    let shots = (0..8).map(|i| put(&mut p, 0, i * 50, 50)).collect();
    let over = (0..5).map(|i| put(&mut p, 1, 305 + i * 15, 10)).collect();
    for (n, t) in [("early", 20), ("between", 210), ("late", 390)] {
        ed::add_marker(&mut p, s, Marker { t: f(t), name: n.into(), ..Default::default() }).unwrap();
    }
    Film { p, s, shots, over }
}
/// Where everything is.
fn places(p: &Project, s: Id) -> Vec<String> {
    let q = p.seq(s).unwrap();
    let mut out: Vec<String> = q.video.iter().enumerate().flat_map(|(i, t)| t.clips.iter().map(move |c| format!("V{} {} +{}", i + 1, fr(c.start), fr(c.dur)))).collect();
    out.extend(q.markers.iter().map(|m| format!("{} {}", m.name, fr(m.t))));
    out
}
type Edit<'a> = &'a dyn Fn(&mut Project);
/// Two files come together as one edit after the other, whichever is the first; nothing is asked.
#[track_caller]
fn both(k: &Film, a: Edit, b: Edit) {
    let of = |l: &[Edit]| {
        let mut p = k.p.clone();
        l.iter().for_each(|e| e(&mut p));
        p
    };
    let (pa, pb, ab) = (of(&[a]), of(&[b]), of(&[a, b]));
    assert_eq!(places(&ab, k.s), places(&of(&[b, a]), k.s), "the order counts");
    for (x, y) in [(&pa, &pb), (&pb, &pa)] {
        let j = ways::join(&k.p, x, y, &|_| None).unwrap();
        assert_eq!(j.open, vec![]);
        assert_eq!(places(&j.p, k.s), places(&ab, k.s));
    }
    // and the first is taken back from under the second, or it is said what stands in the way (a clip that it moved is out; where there was a gap nothing says what moved)
    for (x, y) in [(&pa, &pb), (&pb, &pa)] {
        match merge3::merge(x, &ab, &k.p) {
            Ok(q) => assert_eq!(places(&q, k.s), places(y, k.s)),
            Err(e) => assert!(e.iter().all(|c| c.text == "was deleted meanwhile" || c.text.contains("would lie over")), "{e:?}"),
        }
    }
}
#[test]
fn edits_that_move_the_rest_as_far_both_hold() {
    let k = film();
    let (s, c) = (k.s, k.shots.clone());
    let out = |i: usize| { let id = c[i]; move |p: &mut Project| ed::remove_clips(p, s, &[id], true, true).unwrap() };
    let trim = |i: usize, head: bool, d: i64| { let id = c[i]; move |p: &mut Project| drop(ed::trim(p, s, id, head, f(d), true, true).unwrap()) };
    let gap = |at: i64| move |p: &mut Project| ed::insert_gap(p, s, f(at), f(12)).unwrap();
    for (i, j) in [(1, 5), (0, 1), (2, 3), (0, 7), (4, 6)] {
        both(&k, &out(i), &out(j));
        both(&k, &trim(i, false, -9), &trim(j, false, -9));
        both(&k, &trim(i, true, 9), &trim(j, true, 9));
        both(&k, &trim(i, false, -9), &trim(j, false, -11));
        both(&k, &trim(i, false, -9), &trim(j, false, 9));
        // (the last clip with a gap before it may have been moved by a hand)
        if j < 7 {
            both(&k, &gap(i as i64 * 50), &gap(j as i64 * 50));
            both(&k, &gap(i as i64 * 50), &out(j));
        }
    }
}
/// The same clip taken out by both, or made as long; one of them does more.
#[test]
fn what_both_did_counts_once() {
    let k = film();
    let (s, c) = (k.s, &k.shots);
    let with = |out: &[usize], trim: &[(usize, i64)]| {
        let mut p = k.p.clone();
        trim.iter().for_each(|(i, d)| drop(ed::trim(&mut p, s, c[*i], false, f(*d), true, true).unwrap()));
        out.iter().for_each(|i| ed::remove_clips(&mut p, s, &[c[*i]], true, true).unwrap());
        p
    };
    for (a, b, want) in [
        (with(&[1], &[]), with(&[1], &[]), with(&[1], &[])),
        (with(&[1], &[]), with(&[1, 4], &[]), with(&[1, 4], &[])),
        (with(&[1, 5], &[]), with(&[1, 4], &[]), with(&[1, 4, 5], &[])),
        (with(&[], &[(2, -9)]), with(&[5], &[(2, -9)]), with(&[5], &[(2, -9)])),
        (with(&[0], &[(2, -9)]), with(&[5], &[(2, -9)]), with(&[0, 5], &[(2, -9)])),
    ] {
        for (x, y) in [(&a, &b), (&b, &a)] {
            let j = ways::join(&k.p, x, y, &|_| None).unwrap();
            assert_eq!((j.open, places(&j.p, s)), (vec![], places(&want, s)));
        }
    }
    // a clip that both put to the same place lies there
    let mut a = k.p.clone();
    ed::move_clips(&mut a, s, &[k.over[4]], f(7), 0, ed::PlaceMode::Overwrite, false, true).unwrap();
    let mut b = a.clone();
    b.clip_mut(s, k.over[4]).unwrap().name = "b".into();
    for (x, y) in [(&a, &b), (&b, &a)] {
        let j = ways::join(&k.p, x, y, &|_| None).unwrap();
        assert_eq!((j.open, places(&j.p, s)), (vec![], places(&a, s)));
    }
}
/// One puts a clip onto another track, the other changes something else of it: both hold.
#[test]
fn a_clip_that_one_put_onto_another_track_is_there() {
    let k = film();
    let (s, x) = (k.s, k.over[0]);
    let mut a = k.p.clone();
    ed::move_clips(&mut a, s, &[x], Time::ZERO, 1, ed::PlaceMode::Overwrite, false, true).unwrap();
    let v3 = a.seq(s).unwrap().video[2].id;
    let mut b = k.p.clone();
    b.clip_mut(s, x).unwrap().video.set_f(schemas::clip_video(), "opacity", 40.0).unwrap();
    for (p, q) in [(&a, &b), (&b, &a)] {
        let j = ways::join(&k.p, p, q, &|_| None).unwrap();
        let t = j.p.seq(s).unwrap().find(x).unwrap().0;
        assert_eq!((j.open.len(), t.id), (0, v3));
        assert_eq!(j.p.seq(s).unwrap().clip(x).unwrap().video.float(schemas::clip_video(), "opacity", Time::ZERO), 40.0);
    }
}
/// What one puts behind the place where the other makes all of it shorter or longer goes along: clips between two that were there, markers.
#[test]
fn what_one_puts_behind_the_place_goes_along() {
    let k = film();
    let (s, c) = (k.s, k.shots.clone());
    let title = |p: &mut Project| {
        let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_in: Some(Time::ZERO), src_out: Some(f(5)), ..Default::default() };
        let track = p.seq(s).unwrap().video[1].id;
        ed::place(p, s, &spec, ed::PlaceMode::Overwrite, f(260), Some(track), None, None).unwrap();
    };
    let mark = |p: &mut Project| drop(ed::add_marker(p, s, Marker { t: f(260), name: "new".into(), ..Default::default() }).unwrap());
    for i in [0, 2, 4] {
        for d in [-9, 11] {
            let id = c[i];
            let trim = move |p: &mut Project| drop(ed::trim(p, s, id, false, f(d), true, true).unwrap());
            for put in [&title as Edit, &mark as Edit] {
                let of = |l: &[Edit]| {
                    let mut p = k.p.clone();
                    l.iter().for_each(|e| e(&mut p));
                    p
                };
                let (pa, pb, want) = (of(&[put]), of(&[&trim]), of(&[put, &trim]));
                for (x, y) in [(&pa, &pb), (&pb, &pa)] {
                    let j = ways::join(&k.p, x, y, &|_| None).unwrap();
                    assert_eq!((j.open, places(&j.p, s)), (vec![], places(&want, s)), "shot {i} by {d}");
                }
            }
        }
    }
}
