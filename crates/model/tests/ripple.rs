//! Ripple (docs/design/ui-spec.md, G-97): what begins at or after the edit point moves; nothing on other tracks is cut.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
/// V1+A1: A [0,100) B [100,150) C [150,250); source frames 0, 300, 600.
fn abc() -> (Rig, [(Id, Id); 3]) {
    let mut g = Rig::new(R24);
    let ids = [g.put(0, 0, 100), g.put(100, 300, 350), g.put(150, 600, 700)];
    (g, ids)
}
/// Runs an edit and returns the labels of the tracks that stayed.
fn go<R>(g: &mut Rig, tracks: RippleTracks, e: impl FnOnce(&mut Project, Id) -> Result<R>) -> Result<(R, RippleReport, Vec<String>)> {
    let s = g.s;
    let (r, report) = rippling(RippleOptions { tracks }, || e(&mut g.p, s))?;
    g.ok();
    let stayed = report.stayed.iter().map(|t| g.seq().track_label(*t)).collect();
    Ok((r, report, stayed))
}
type Op = fn(&mut Project, Id, &[(Id, Id); 3]) -> Result<()>;
/// Every edit that opens or closes time, on B (frames 100 to 150) of `abc`, with how much what follows moves.
const OPS: &[(&str, i64, Op)] = &[
    ("ripple delete", -50, |p, s, x| remove_clips(p, s, &[x[1].0], true, true)),
    ("ripple trim of a tail", -20, |p, s, x| trim(p, s, x[1].0, false, f(-20), true, true).map(drop)),
    ("ripple trim of a head", -20, |p, s, x| trim(p, s, x[1].0, true, f(20), true, true).map(drop)),
    ("longer tail", 20, |p, s, x| trim(p, s, x[1].0, false, f(20), true, true).map(drop)),
    ("Q", -20, |p, s, x| trim_to(p, s, &[x[1].0, x[1].1], f(120), true, true)),
    ("W", -30, |p, s, x| trim_to(p, s, &[x[1].0, x[1].1], f(120), false, true)),
    ("insert", 30, |p, s, _| place(p, s, &range(1, R24, 800, 830), PlaceMode::Insert, f(120), None, None, None).map(drop)),
    ("paste insert", 100, |p, s, x| {
        let c = copy_clips(p, s, &[x[0].0, x[0].1])?;
        paste_clips(p, s, &c, f(120), PlaceMode::Insert, 0).map(drop)
    }),
    ("duplicate with insert", 50, |p, s, x| move_clips(p, s, &[x[1].0], f(50), 0, PlaceMode::Insert, true, true).map(drop)),
    ("faster", -25, |p, s, x| set_speed(p, s, x[1].0, 2.0, false, true, false, true)),
    ("slower", 50, |p, s, x| set_speed(p, s, x[1].0, 0.5, false, true, false, true)),
    ("ripple overwrite", 10, |p, s, _| {
        place(p, s, &range(1, R24, 800, 860), PlaceMode::RippleOverwrite, f(120), None, None, None).map(drop)
    }),
    ("extract", -20, |p, s, _| {
        let t = [p.sequences[&s].video[0].id, p.sequences[&s].audio[0].id];
        extract(p, s, f(110), f(130), &t)
    }),
];

#[test]
fn a_music_bed_is_never_touched() {
    for (what, by, op) in OPS {
        let (mut g, x) = abc();
        let bed = g.put_a(30, 0, 250, "A2");
        let before = g.c(bed).clone();
        let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| op(p, s, &x)).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(
            std::sync::Arc::ptr_eq(&before, g.c(bed)) && g.track("A2").clips.len() == 1 && stayed.is_empty(),
            "{what}: {stayed:?} {}",
            g.show()
        );
        assert_eq!(g.c(x[2].0).start, f(150 + by), "{what}");
        assert_eq!(g.c(x[2].1).start, f(150 + by), "{what}");
    }
}
#[test]
fn what_follows_the_bed_moves_when_there_is_room() {
    for (what, by, op) in OPS {
        for room in [0, 10, 19, 20, 60] {
            let (mut g, x) = abc();
            let bed = g.put_a(30, 0, 250, "A2");
            let (a, b) = (g.put_a(280 + room, 0, 40, "A2"), g.put_a(400 + room, 0, 40, "A2"));
            let starts = |g: &Rig| (g.c(bed).start, g.c(a).start, g.c(b).start);
            let old = starts(&g);
            let (_, r, stayed) = go(&mut g, RippleTracks::Locked, |p, s| op(p, s, &x)).unwrap();
            let fits = *by > 0 || room >= -by;
            assert_eq!(stayed, if fits { vec![] } else { vec!["A2".to_string()] }, "{what} {room}");
            let d = if fits { f(*by) } else { Time::ZERO };
            assert_eq!(starts(&g), (old.0, old.1 + d, old.2 + d), "{what} {room}");
            // and the report says how much
            let on = |label: &str| r.moved.iter().find(|m| m.track == g.tid(label)).map(|m| (m.by, m.clips));
            assert_eq!(on("A2"), fits.then_some((d, 2)), "{what}");
            assert_eq!(on("V1").map(|m| m.0), Some(f(*by)), "{what}");
        }
    }
}
#[test]
fn items_inside_the_closed_time_stay() {
    let (mut g, x) = abc();
    let title = g.put_v(110, 900, 920, "V2");
    let later = g.put_v(170, 950, 960, "V2");
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| remove_clips(p, s, &[x[1].0], true, true)).unwrap();
    // 40 frames lie between the two, 50 are closed
    assert_eq!((stayed, g.c(title).start, g.c(later).start), (vec!["V2".to_string()], f(110), f(170)));
    let (mut g, x) = abc();
    let (title, later) = (g.put_v(110, 900, 920, "V2"), g.put_v(180, 950, 960, "V2"));
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| remove_clips(p, s, &[x[1].0], true, true)).unwrap();
    assert_eq!((stayed.len(), g.c(title).start, g.c(later).start), (0, f(110), f(130)));
    // picture below the edited track neither: it used to be cut
    let (mut g, _) = abc();
    let title = g.put_v(20, 900, 940, "V2");
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| remove_clips(p, s, &[title], true, true)).unwrap();
    assert_eq!(stayed, ["V1", "A1"]);
    g.is("V1 0-100@0 100-150@300 150-250@600 | A1 0-100@0 100-150@300 150-250@600");
}
/// Clips that touch close one time, not one after the other: what begins between them stays, and moves with nobody.
#[test]
fn touching_removals_are_one_closed_time() {
    // B [100,150) and C [150,250) go; the sound of neither follows because it is not linked here
    let world = |at: i64| {
        let (mut g, x) = abc();
        g.put(250, 900, 1000);
        let inside = g.put_v(at, 900, 920, "V2");
        (g, x, inside)
    };
    for at in [150, 120, 100, 249] {
        let (mut g, x, inside) = world(at);
        let (_, report, stayed) = go(&mut g, RippleTracks::Locked, |p, s| remove_clips(p, s, &[x[1].0, x[2].0], true, true)).unwrap();
        assert_eq!((g.c(inside).start, stayed.len()), (f(at), 0), "begins at {at}: {report:?}");
        let own: Vec<(Time, Time)> = g.seq().video[0].clips.iter().map(|c| (c.start, c.end())).collect();
        assert_eq!(own, [(f(0), f(100)), (f(100), f(200))], "begins at {at}");
    }
    // at its end and behind it: the whole amount
    for at in [250, 300] {
        let (mut g, x, behind) = world(at);
        go(&mut g, RippleTracks::Locked, |p, s| remove_clips(p, s, &[x[1].0, x[2].0], true, true)).unwrap();
        assert_eq!(g.c(behind).start, f(at - 150));
    }
    // it blocks like an item that spans the edit point: what is behind has no room, the track is named
    let (mut g, x, inside) = world(150);
    let behind = g.put_v(260, 940, 960, "V2");
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| remove_clips(p, s, &[x[1].0, x[2].0], true, true)).unwrap();
    assert_eq!((stayed, g.c(inside).start, g.c(behind).start), (vec!["V2".to_string()], f(150), f(260)));
    // removals that do not touch are closed each for itself
    let (mut g, x) = abc();
    g.put(250, 900, 1000);
    g.put(350, 0, 100);
    let between = g.put_v(160, 900, 920, "V2");
    let d = g.seq().video[0].clips[3].id;
    go(&mut g, RippleTracks::Locked, |p, s| remove_clips(p, s, &[x[1].0, d], true, true)).unwrap();
    assert_eq!(g.c(between).start, f(110));
}
#[test]
fn the_caller_chooses_the_tracks() {
    for (tracks, want) in [(RippleTracks::Locked, (130, 180)), (RippleTracks::All, (130, 130)), (RippleTracks::Only(vec![]), (180, 180))] {
        let (mut g, x) = abc();
        let (a, b) = (g.put_v(180, 900, 920, "V2"), g.put_a(180, 0, 20, "A2"));
        g.tm("A2").sync_lock = false;
        go(&mut g, tracks.clone(), |p, s| remove_clips(p, s, &[x[1].0], true, true)).unwrap();
        assert_eq!((g.c(a).start, g.c(b).start), (f(want.0), f(want.1)), "{tracks:?}");
    }
    let (mut g, x) = abc();
    let (a, b) = (g.put_v(180, 900, 920, "V2"), g.put_a(180, 0, 20, "A2"));
    let only = RippleTracks::Only(vec![g.tid("A2")]);
    go(&mut g, only, |p, s| remove_clips(p, s, &[x[1].0], true, true)).unwrap();
    assert_eq!((g.c(a).start, g.c(b).start, g.c(x[2].0).start), (f(180), f(130), f(100)));
    assert!(go(&mut g, RippleTracks::Only(vec![987654]), |p, s| remove_clips(p, s, &[x[0].0], true, true)).is_err());
    // outside of `rippling` again by sync lock, also after a failure inside
    remove_clips(&mut g.p, g.s, &[x[0].0], true, true).unwrap();
    assert_eq!((g.c(a).start, g.c(b).start), (f(80), f(30)));
}
#[test]
fn linked_items_follow() {
    // sound on a track without sync lock, and sound that begins before its picture
    for (lock, early) in [(false, 0), (true, 0), (true, 15), (false, 15)] {
        let mut g = Rig::new(R24);
        let (a, x) = (g.put_v(0, 0, 100, "V1"), g.put_on(120, 300, 400, "V1", "A1"));
        trim(&mut g.p, g.s, x.1, true, f(-early), false, false).unwrap();
        g.tm("A1").sync_lock = lock;
        let s = g.s;
        // own track is V1 alone: A has no sound
        let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, _| trim(p, s, a, false, f(-30), true, true)).unwrap();
        assert_eq!((g.c(x.0).start, g.c(x.1).start, stayed.len()), (f(90), f(90 - early), 0), "{lock} {early}");
        // opening right where the picture begins: the sound spans that point
        let t = g.c(x.0).start;
        go(&mut g, RippleTracks::Locked, |p, _| insert_gap(p, s, t, f(40))).unwrap();
        assert_eq!((g.c(x.0).start, g.c(x.1).start), (f(130), f(130 - early)), "{lock} {early}");
    }
}
#[test]
fn a_linked_item_without_room_is_named() {
    let mut g = Rig::new(R24);
    let (a, x) = (g.put_v(0, 0, 100, "V1"), g.put_on(100, 300, 400, "V1", "A1"));
    trim(&mut g.p, g.s, x.1, true, f(-20), false, false).unwrap();
    let (wall, later) = (g.put_a(0, 0, 80, "A1"), g.put_a(300, 0, 10, "A1"));
    let s = g.s;
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, _| trim(p, s, a, false, f(-30), true, true)).unwrap();
    // the sound cannot move, what begins behind the edit has room
    assert_eq!((g.c(x.0).start, g.c(x.1).start, g.c(wall).start, g.c(later).start), (f(70), f(80), f(0), f(270)));
    assert_eq!(stayed, ["A1"]);
    // on a track without sync lock
    g.tm("A1").sync_lock = false;
    let gap = g.c(x.0).start;
    trim(&mut g.p, s, a, false, f(-10), false, true).unwrap();
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| {
        let v1 = p.sequences[&s].video[0].id;
        close_gap(p, s, v1, gap - f(5))
    })
    .unwrap();
    assert_eq!((stayed, g.c(x.1).start), (vec!["A1".to_string()], f(80)));
}
#[test]
fn an_insert_cuts_the_partners_of_what_it_falls_into() {
    // G-97 (a): a source with picture alone, with sound alone, with both; the sound of the picture that it falls into is cut with it, also
    // on a track without sync lock
    for (picture, sound, want) in [
        (true, false, "V1 0-50@0 50-80@800 80-130@50 130-180@300 180-280@600 | A1 0-50@0 80-130@50 130-180@300 180-280@600"),
        (false, true, "V1 0-50@0 80-130@50 130-180@300 180-280@600 | A1 0-50@0 50-80@800 80-130@50 130-180@300 180-280@600"),
        (true, true, "V1 0-50@0 50-80@800 80-130@50 130-180@300 180-280@600 | A1 0-50@0 50-80@800 80-130@50 130-180@300 180-280@600"),
    ] {
        for locked in [true, false] {
            let (mut g, x) = abc();
            g.tm("A1").sync_lock = locked;
            let src = SourceSpec { want_video: picture, want_audio: sound, ..range(g.m, R24, 800, 830) };
            let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| place(p, s, &src, PlaceMode::Insert, f(50), None, None, None)).unwrap();
            g.is(want);
            assert!(stayed.is_empty(), "{picture} {sound} {locked}: {stayed:?}");
            // the left parts stay linked, the right ones are with each other
            let link = |t: &str, at: i64| g.track(t).at(f(at)).unwrap().1.link;
            assert_eq!(link("V1", 10), link("A1", 10));
            assert_eq!(link("V1", 90), link("A1", 90));
            assert!(link("V1", 10) != 0 && link("V1", 90) != 0 && link("V1", 10) != link("V1", 90) && g.c(x[0].1).start == Time::ZERO);
        }
    }
    // what is not linked is not cut; links that are ignored are not followed, and what is out of sync is named
    let (mut g, _) = abc();
    g.put_a(20, 0, 60, "A2");
    let src = SourceSpec { want_audio: false, ..range(g.m, R24, 800, 830) };
    let insert = |p: &mut Project, s: Id| place(p, s, &src, PlaceMode::Insert, f(50), None, None, None);
    go(&mut g, RippleTracks::Locked, insert).unwrap();
    assert_eq!(g.track("A2").clips.len(), 1);
    let (mut g, _) = abc();
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| following_links(false, || insert(p, s))).unwrap();
    g.is("V1 0-50@0 50-80@800 80-130@50 130-180@300 180-280@600 | A1 0-100@0 130-180@300 180-280@600");
    assert_eq!(stayed, ["A1"]);
    // also where nothing lies behind it that could follow
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| following_links(false, || insert(p, s))).unwrap();
    assert_eq!((g.show(), stayed), ("V1 0-50@0 50-80@800 80-130@50 | A1 0-100@0".to_string(), vec!["A1".to_string()]));
    // a partner on a locked track stops it (e)
    let (mut g, _) = abc();
    g.tm("A1").locked = true;
    let was = g.p.clone();
    let e = go(&mut g, RippleTracks::Locked, insert).unwrap_err().to_string();
    assert!(e.contains("A1, which is locked") && g.p == was, "{e}");
}
/// The same for a paste, for a second one and for what is carried there.
#[test]
fn a_paste_and_a_second_one_cut_the_partners_of_what_they_fall_into() {
    let (mut g, x) = abc();
    let load = copy_clips(&g.p, g.s, &[x[2].0]).unwrap();
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| paste_clips(p, s, &load, f(50), PlaceMode::Insert, 0)).unwrap();
    g.is("V1 0-50@0 50-150@600 150-200@50 200-250@300 250-350@600 | A1 0-50@0 150-200@50 200-250@300 250-350@600");
    assert!(stayed.is_empty(), "{stayed:?}");
    let (mut g, x) = abc();
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| move_clips(p, s, &[x[1].0], f(-50), 0, PlaceMode::Insert, true, false)).unwrap();
    g.is("V1 0-50@0 50-100@300 100-150@50 150-200@300 200-300@600 | A1 0-100@0 150-200@300 200-300@600");
    // links were ignored: what is out of sync is named
    assert_eq!(stayed, ["A1"]);
}
#[test]
fn locked_tracks_stop_the_edit_or_are_named() {
    for (what, _, op) in OPS {
        // the partner of an edited or moved clip is locked
        for lock in ["A1", "V1"] {
            let (mut g, x) = abc();
            g.tm(lock).locked = true;
            let before = g.p.clone();
            if let Err(e) = go(&mut g, RippleTracks::Locked, |p, s| op(p, s, &x)) {
                assert!(
                    e.to_string().contains(&format!("{lock} is locked")) || e.to_string().contains(&format!("{lock}, which is locked")),
                    "{what} {lock}: {e}"
                );
                assert!(g.p == before, "{what} {lock}");
            } else {
                // an insert that avoids the locked track
                assert!(before.sequences[&g.s].track(g.tid(lock)).unwrap() == g.track(lock), "{what} {lock}");
                panic!("{what} with {lock} locked was accepted");
            }
        }
        // a locked track with nothing linked: it does not change and is named when it has something behind the edit
        for (at, named) in [(0, false), (260, true)] {
            let (mut g, x) = abc();
            g.put_a(at, 0, 40, "A2");
            g.tm("A2").locked = true;
            let was = g.track("A2").clone();
            let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, s| op(p, s, &x)).unwrap();
            assert!(was == *g.track("A2"), "{what}");
            assert_eq!(stayed, if named { vec!["A2"] } else { vec![] }, "{what}");
        }
    }
}
#[test]
fn links_that_are_ignored_do_not_count() {
    let (mut g, x) = abc();
    g.tm("A1").locked = true;
    let s = g.s;
    trim(&mut g.p, s, x[0].0, false, f(-10), true, false).unwrap();
    remove_clips(&mut g.p, s, &[x[1].0], true, false).unwrap();
    g.is("V1 0-90@0 90-190@600 | A1 0-100@0 100-150@300 150-250@600");
    let (mut g, x) = abc();
    g.tm("A1").sync_lock = false;
    trim(&mut g.p, g.s, x[0].0, false, f(-10), true, false).unwrap();
    g.is("V1 0-90@0 90-140@300 140-240@600 | A1 0-100@0 100-150@300 150-250@600");
}
#[test]
fn several_ranges_close_at_once() {
    let mut g = Rig::new(R24);
    let ids: Vec<(Id, Id)> = (0..4).map(|k| g.put(k * 50, k * 100, k * 100 + 50)).collect();
    let (bed, fx) = (g.put_a(60, 0, 80, "A2"), [g.put_a(150, 0, 10, "A2"), g.put_a(170, 0, 10, "A2"), g.put_a(300, 0, 10, "A2")]);
    let s = g.s;
    // closes 0-50 and 100-150: what lies behind the second moves by 100, the bed would move by 50
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, _| remove_clips(p, s, &[ids[0].0, ids[2].0], true, true)).unwrap();
    assert_eq!((g.c(ids[1].0).start, g.c(ids[3].0).start), (f(0), f(50)));
    assert_eq!((stayed, g.c(bed).start, g.c(fx[0]).start, g.c(fx[2]).start), (vec!["A2".to_string()], f(60), f(150), f(300)));
}
#[test]
fn reports_add_up_and_failures_report_nothing() {
    let (mut g, x) = abc();
    let s = g.s;
    let (_, r, _) = go(&mut g, RippleTracks::Locked, |p, _| {
        trim(p, s, x[0].0, false, f(-10), true, true)?;
        trim(p, s, x[1].0, false, f(-10), true, true)
    })
    .unwrap();
    let v1 = r.moved.iter().find(|m| m.track == g.tid("V1")).unwrap();
    assert_eq!((v1.by, v1.clips), (f(-20), 2));
    let (_, r, _) = go(&mut g, RippleTracks::Locked, |p, _| {
        let _ = trim(p, s, 424242, false, f(-10), true, true);
        Ok(())
    })
    .unwrap();
    assert_eq!(r, RippleReport::default());
    // no report without a ripple
    let (_, r, _) = go(&mut g, RippleTracks::Locked, |p, _| trim(p, s, x[0].0, false, f(-10), false, true)).unwrap();
    assert_eq!(r, RippleReport::default());
}
/// Q-046: what is linked to a clip that stays, stays. V2 cannot follow (the bed spans the edit point, the picture behind it would run into
/// it); the sound of that picture lies on a track without sync lock and must not go alone.
#[test]
fn what_is_linked_to_what_stays_stays_too() {
    let mut g = Rig::new(R24);
    let cut = g.put(0, 0, 50);
    let bed = g.put_v(20, 0, 60, "V2");
    let (v, a) = g.put_on(100, 100, 150, "V2", "A2");
    g.tm("A2").sync_lock = false;
    let s = g.s;
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, _| remove_clips(p, s, &[cut.0, cut.1], true, true)).unwrap();
    assert_eq!((g.c(bed).start, g.c(v).start), (f(20), f(100)), "{stayed:?}");
    assert!(stayed.contains(&"V2".to_string()), "{stayed:?}");
    assert_eq!(g.c(a).start, f(100), "the sound of a picture that stays went alone");
}
/// Q-047, G-97 (e): an edit that cuts a clip whose partner lies on a locked track stops and says why, also when nothing behind it moves.
#[test]
fn an_extract_stops_at_a_partner_on_a_locked_track() {
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    g.tm("A1").locked = true;
    let (s, v1) = (g.s, g.tid("V1"));
    let before = g.show();
    // the middle, the tail, the head of the only clip
    for (from, to) in [(60, 80), (90, 110), (0, 20)] {
        let e = go(&mut g, RippleTracks::Locked, |p, _| extract(p, s, f(from), f(to), &[v1])).map(drop);
        assert!(e.as_ref().is_err_and(|e| e.to_string().contains("locked")), "{from} to {to}: {e:?}");
        assert_eq!(g.show(), before, "{from} to {to}");
    }
    // unlocked it goes on
    g.tm("A1").locked = false;
    go(&mut g, RippleTracks::Locked, |p, _| extract(p, s, f(60), f(80), &[v1])).map(drop).unwrap();
}
/// Q-049, G-97 (e) after (b): the edit is judged by what it really cuts, changes or moves. V2 cannot follow and stays; that a clip on it is
/// linked to one on a locked track is no reason to refuse.
#[test]
fn what_stays_is_no_reason_to_refuse() {
    let mut g = Rig::new(R24);
    let cut = g.put(0, 0, 50);
    g.put_v(20, 0, 60, "V2");
    let (v, a) = g.put_on(100, 100, 150, "V2", "A2");
    g.tm("A2").locked = true;
    let s = g.s;
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |p, _| remove_clips(p, s, &[cut.0, cut.1], true, true)).unwrap();
    assert!(stayed.contains(&"V2".to_string()), "{stayed:?}");
    assert_eq!((g.c(v).start, g.c(a).start), (f(100), f(100)));
    // without the bed V2 would follow: its picture would move, its sound cannot
    let mut g = Rig::new(R24);
    let cut = g.put(0, 0, 50);
    g.put_on(100, 100, 150, "V2", "A2");
    g.tm("A2").locked = true;
    let (s, before) = (g.s, g.show());
    let e = go(&mut g, RippleTracks::Locked, |p, _| remove_clips(p, s, &[cut.0, cut.1], true, true)).map(drop).unwrap_err().to_string();
    assert!(e.contains("A2") && e.contains("locked"), "{e}");
    assert_eq!(g.show(), before);
}
/// Q-048: linking joins groups. Nobody is dropped; a member on a locked track keeps its link and the others join it; two locked members of
/// different groups cannot be joined.
#[test]
fn linking_joins_groups() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 0, 50);
    let (w, b) = g.put_on(0, 100, 150, "V2", "A2");
    let s = g.s;
    let l = |g: &Rig, i: Id| g.c(i).link;
    // three: the third is on a locked track, two members are linked again
    link(&mut g.p, s, &[v, w]).unwrap();
    let all = l(&g, v);
    assert!(all != 0 && [a, w, b].iter().all(|i| l(&g, *i) == all), "the union of both groups");
    g.tm("A2").locked = true;
    link(&mut g.p, s, &[v, a]).unwrap();
    assert_eq!([v, a, w, b].map(|i| l(&g, i)), [all; 4], "nobody is dropped, the locked one keeps its link");
    // another group joins the locked one's
    let (x, y) = g.put(100, 200, 250);
    link(&mut g.p, s, &[x, v]).unwrap();
    assert_eq!([v, a, w, b, x, y].map(|i| l(&g, i)), [all; 6]);
    g.tm("A2").locked = false;
    g.ok();
    // unlinking is the way out
    unlink(&mut g.p, s, &[x]).unwrap();
    assert!(l(&g, x) == 0 && l(&g, v) == all);
    // two locked members of different groups
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 0, 50);
    let (w, b) = g.put_on(0, 100, 150, "V2", "A2");
    (g.tm("A1").locked, g.tm("A2").locked) = (true, true);
    let (s, before) = (g.s, [v, a, w, b].map(|i| l(&g, i)));
    let e = link(&mut g.p, s, &[v, w]).unwrap_err().to_string();
    assert!(e.contains("A1") && e.contains("A2") && e.contains("locked"), "{e}");
    assert_eq!([v, a, w, b].map(|i| l(&g, i)), before);
}
/// G-97 (e2): a ripple trim that can change nothing (one frame cannot get shorter) is no reason to speak of a locked partner.
#[test]
fn a_trim_that_changes_nothing_is_not_refused() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 1);
    g.tm("A1").locked = true;
    let (s, before) = (g.s, g.show());
    assert_eq!(trim(&mut g.p, s, v, false, f(-30), true, true).unwrap(), Time::ZERO);
    assert_eq!(g.show(), before);
    // longer it would be, and then the locked partner counts
    let e = trim(&mut g.p, s, v, false, f(10), true, true).unwrap_err().to_string();
    assert!(e.contains("A1") && e.contains("locked"), "{e}");
    assert_eq!(g.show(), before);
}
/// Q-051, G-97 (d) before (b): two removals touch on different tracks and are one closed time. The sound on A2 begins inside it, but its
/// picture on V2 comes forward by its own gap: the sound goes with it, or its track is named.
#[test]
fn a_partner_inside_the_closed_time_goes_with_its_picture() {
    let mut g = Rig::new(R24);
    let p = g.put_v(0, 0, 10, "V2");
    let (v, a) = g.put_on(10, 100, 150, "V2", "A2");
    let q = g.put_a(10, 300, 320, "A1");
    let s = g.s;
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |x, _| remove_clips(x, s, &[p, q], true, true)).unwrap();
    assert_eq!(g.c(v).start, f(0), "the picture closes the gap of its own track");
    assert_eq!((g.c(a).start, stayed.contains(&"A2".to_string())), (f(0), false), "{stayed:?}");
    // where it has no room it stays, and its track is named
    let mut g = Rig::new(R24);
    let p = g.put_v(0, 0, 10, "V2");
    let (v, a) = g.put_on(10, 100, 150, "V2", "A2");
    let q = g.put_a(10, 300, 320, "A1");
    g.put_a(0, 400, 410, "A2");
    let s = g.s;
    let (_, _, stayed) = go(&mut g, RippleTracks::Locked, |x, _| remove_clips(x, s, &[p, q], true, true)).unwrap();
    assert!(g.c(a).start == g.c(v).start || stayed.contains(&"A2".to_string()), "silent: {stayed:?} {}", g.show());
}
