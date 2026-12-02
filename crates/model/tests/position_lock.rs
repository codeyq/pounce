//! edit-position-lock: clips of a track or of a whole timeline stay where they are. Every edit that moves, trims or takes away one of them, or puts something
//! on their tracks, is refused with a reason that says so and leaves the project as it was; grades, effects, levels, fades, transitions, links, names,
//! markers and takes go on. Ripples of other tracks leave it where it is, and say so.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

type Op = (&'static str, Box<dyn Fn(&mut Project) -> Result<()>>);
struct Kit {
    g: Rig,
    /// Pictures on V1 (linked with sounds on A1), one of V2, one of V3, a song on A2, a caption.
    v: [Id; 3],
    a: [Id; 3],
    top: Id,
    fast: Id,
    song: Id,
    said: Id,
    mc: Id,
    other: Id,
}
fn kit() -> Kit {
    let mut g = Rig::new(R24);
    let s = g.s;
    let mut put = |at, from, to| g.put(at, from, to);
    let pairs = [put(0, 100, 200), put(100, 200, 300), put(300, 400, 500)];
    let top = g.put_v(400, 0, 80, "V2");
    let fast = g.put_v(0, 300, 360, "V2");
    let m = song(&mut g.p, 60.0);
    let other = footage(&mut g.p, R24, 800, 0);
    let (f0, a2) = (g.f(0), g.tid("A2"));
    g.p.clip_mut(s, top).unwrap().video.set(schemas::clip_video(), "rotation", [5.0; 4], None).unwrap();
    let song = place(&mut g.p, s, &media(m), PlaceMode::Overwrite, f0, None, Some(a2), Some(R24.from_frame(400))).unwrap().audio[0];
    let said = add_subtitle(&mut g.p, s, None, R24.from_frame(10), R24.from_frame(40), "said").unwrap();
    let cam = make_multicam(&mut g.p, &[g.m, g.m], &[Time::ZERO, Time::ZERO], "cam", R24).unwrap();
    let v3 = add_track(&mut g.p, s, TrackKind::Video, None, "").unwrap();
    let mc = place(&mut g.p, s, &SourceSpec { kind: ClipKind::Multicam, sequence: cam, want_audio: false, src_out: Some(R24.from_frame(90)), ..Default::default() }, PlaceMode::Overwrite, R24.from_frame(600), Some(v3), None, None).unwrap().video[0];
    let take = SourceSpec { want_audio: false, ..range(g.m, R24, 600, 650) };
    add_take(&mut g.p, s, pairs[1].0, &take, false).unwrap();
    Kit { v: pairs.map(|x| x.0), a: pairs.map(|x| x.1), top, fast, song, said, mc, other, g }
}
fn bytes(p: &Project) -> Vec<u8> {
    pn_model::serialize::project_bytes(p, None).unwrap().into_bytes()
}
/// Everything that moves, trims, takes away or puts.
fn moving(k: &Kit) -> Vec<Op> {
    let (s, f) = (k.g.s, |n: i64| R24.from_frame(n));
    let (v, a, top, fast, song, said, mc, m) = (k.v, k.a, k.top, k.fast, k.song, k.said, k.mc, k.g.m);
    let [v1, v2, a1, a2] = ["V1", "V2", "A1", "A2"].map(|t| k.g.tid(t));
    let s1 = k.g.seq().subs[0].id;
    let v3 = k.g.tid("V3");
    let src = move || SourceSpec { media: m, src_in: Some(f(0)), src_out: Some(f(30)), ..Default::default() };
    let put = move |mode: PlaceMode, at: i64, fill: Option<i64>| -> Box<dyn Fn(&mut Project) -> Result<()>> { Box::new(move |p| place(p, s, &src(), mode, f(at), Some(v1), Some(a1), fill.map(f)).map(drop)) };
    let copied = copy_clips(&k.g.p, s, &[fast]).unwrap();
    let load = copied.clone();
    vec![
        ("insert", put(PlaceMode::Insert, 50, None)),
        ("insert behind all", put(PlaceMode::Insert, 900, None)),
        ("overwrite", put(PlaceMode::Overwrite, 50, None)),
        ("overwrite a gap", put(PlaceMode::Overwrite, 210, None)),
        ("append", put(PlaceMode::Append, 0, None)),
        ("ripple overwrite", put(PlaceMode::RippleOverwrite, 20, None)),
        ("fit to fill", put(PlaceMode::FitToFill, 100, Some(60))),
        ("three points", Box::new(move |p| place_range(p, s, &src(), PlaceMode::Overwrite, f(0), Range { start: Some(f(20)), end: Some(f(60)), ..Default::default() }, FourPoint::Fit, Some(v1), Some(a1)).map(drop))),
        ("remove", Box::new(move |p| remove_clips(p, s, &[v[0]], false, true))),
        ("remove a sound", Box::new(move |p| remove_clips(p, s, &[song], false, true))),
        ("ripple remove", Box::new(move |p| remove_clips(p, s, &[v[0]], true, true))),
        ("remove alone", Box::new(move |p| remove_clips(p, s, &[top], false, false))),
        ("move", Box::new(move |p| move_clips(p, s, &[v[2]], f(5), 0, PlaceMode::Overwrite, false, true).map(drop))),
        ("move up", Box::new(move |p| move_clips(p, s, &[top], f(0), 1, PlaceMode::Overwrite, false, true).map(drop))),
        ("move by insert", Box::new(move |p| move_clips(p, s, &[v[0]], f(150), 0, PlaceMode::Insert, false, true).map(drop))),
        ("copy onto it", Box::new(move |p| move_clips(p, s, &[fast], f(200), 0, PlaceMode::Overwrite, true, true).map(drop))),
        ("split", Box::new(move |p| split(p, s, f(50), &[v1], true).map(drop))),
        ("split a clip", Box::new(move |p| split_clip(p, s, top, f(420), true).map(drop))),
        ("cut out", Box::new(move |p| cut_out(p, s, f(20), f(30), &[v1], true).map(drop))),
        ("trim", Box::new(move |p| trim(p, s, v[0], false, f(-5), false, true).map(drop))),
        ("trim the head", Box::new(move |p| trim(p, s, v[2], true, f(5), false, true).map(drop))),
        ("ripple trim", Box::new(move |p| trim(p, s, v[0], false, f(-5), true, true).map(drop))),
        ("trim in sync", Box::new(move |p| trim_in_sync(p, s, v[0], false, f(-5), true).map(drop))),
        ("trim of several edges", Box::new(move |p| trim_set(p, s, &[(v[0], false), (v[1], false)], TrimBy::Edge, f(-3), true).map(drop))),
        ("roll", Box::new(move |p| roll(p, s, v[0], v[1], f(3), true).map(drop))),
        ("slip", Box::new(move |p| slip(p, s, v[1], f(3), true).map(drop))),
        ("slide", Box::new(move |p| slide(p, s, v[1], f(3), true).map(drop))),
        ("trim to", Box::new(move |p| trim_to(p, s, &[v[0]], f(50), false, false))),
        ("ripple to", Box::new(move |p| trim_to(p, s, &[v[0]], f(50), false, true))),
        ("to the playhead in sync", Box::new(move |p| trim_to_in_sync(p, s, &[v[0]], f(50), false, true).map(drop))),
        ("extend", Box::new(move |p| extend_edits(p, s, &[(v[1], false)], f(230), ExtendBy::Resize, true).map(drop))),
        ("extend in sync", Box::new(move |p| extend_in_sync(p, s, &[(v[1], false)], f(230), true).map(drop))),
        ("another part of its source", Box::new(move |p| set_source(p, s, v[2], f(10), f(60), true).map(drop))),
        ("the same length, another part", Box::new(move |p| set_source(p, s, v[2], f(10), f(110), true).map(drop))),
        ("lift", Box::new(move |p| lift(p, s, f(20), f(30), &[v1]))),
        ("extract", Box::new(move |p| extract(p, s, f(20), f(30), &[v1]))),
        ("extract of ranges", Box::new(move |p| extract_ranges(p, s, &[(f(20), f(30), vec![a2])]))),
        ("close a gap", Box::new(move |p| close_gap(p, s, v1, f(250)))),
        ("close all gaps", Box::new(move |p| close_all_gaps(p, s, v1).and_then(|n| { ensure!(n > 0, "no gap: locked in place"); Ok(()) }))),
        ("close gaps", Box::new(move |p| close_gaps(p, s, &[(v1, f(200))]).map(drop))),
        ("a gap trimmed", Box::new(move |p| trim_gap(p, s, v1, f(200), false, f(-5), true, true).map(drop))),
        ("a gap of a length", Box::new(move |p| set_gap(p, s, v1, f(200), f(10)).map(drop))),
        ("a gap pasted", Box::new(move |p| paste_gap(p, s, f(50), f(10), &[v1]))),
        ("speed", Box::new(move |p| set_speed(p, s, v[2], 2.0, false, true, false, true))),
        ("speed, the length stays", Box::new(move |p| set_speed(p, s, v[2], 0.5, false, false, true, true))),
        ("backwards", Box::new(move |p| set_speed(p, s, top, 1.0, true, false, true, true))),
        ("a ramp", Box::new(move |p| { let o = p.seq(s).unwrap().clip(top).unwrap().key_origin; set_remap(p, s, top, vec![RemapPoint::new(o, f(0)), RemapPoint::new(o + f(40), f(100))], false) })),
        ("freeze", Box::new(move |p| set_freeze(p, s, top, f(420)))),
        ("a freeze inserted", Box::new(move |p| insert_freeze(p, s, v[0], f(50), f(10)).map(drop))),
        ("lengths", Box::new(move |p| set_lengths(p, s, &[v[2]], Length::To(f(40)), LengthBy::Trim, false, true, true).map(drop))),
        ("lengths by speed", Box::new(move |p| set_lengths(p, s, &[v[2]], Length::To(f(40)), LengthBy::Speed, true, true, true).map(drop))),
        ("swap", Box::new(move |p| swap_clips(p, s, v[0], v[1], true))),
        ("align", Box::new(move |p| align_clips(p, s, &[(v[2], f(320))], false))),
        ("align by a slip", Box::new(move |p| align_clips(p, s, &[(v[2], f(290))], true))),
        ("sound between frames", Box::new(move |p| nudge_sound(p, s, &[song], Time(1_000_000), SoundBy::Slip).map(drop))),
        ("parts of a sound", Box::new(move |p| sound_parts(p, s, song, &[SoundPart { from: f(0), to: f(100), track: a2, fade_in: f(0), fade_out: f(0) }, SoundPart { from: f(100), to: f(400), track: a2, fade_in: f(0), fade_out: f(0) }]).map(drop))),
        ("a compound", Box::new(move |p| make_compound_with(p, s, &[v[0], v[1]], "c", true).map(drop))),
        ("a composition of two", Box::new(move |p| comp_of_clips_with(p, s, &[v[0], fast], "c", true).map(drop))),
        ("angles that are cut", Box::new(move |p| switch_angle(p, s, mc, f(640), 1, true))),
        ("a take of another length", Box::new(move |p| select_take(p, s, v[1], 1, TakeLength::Ripple))),
        ("paste", Box::new(move |p| paste_clips(p, s, &load, f(120), PlaceMode::Overwrite, 0).map(drop))),
        ("paste by insert", Box::new(move |p| paste_clips(p, s, &copied, f(120), PlaceMode::Insert, 0).map(drop))),
        ("remove a track", Box::new(move |p| remove_track(p, s, v2))),
        ("remove a track of sound", Box::new(move |p| remove_track(p, s, a2))),
        ("remove a track of captions", Box::new(move |p| remove_track(p, s, s1))),
        ("a caption", Box::new(move |p| add_subtitle(p, s, None, f(20), f(10), "x").map(drop))),
        ("a caption is moved", Box::new(move |p| move_clips(p, s, &[said], f(5), 0, PlaceMode::Overwrite, false, true).map(drop))),
        ("another angle's clip", Box::new(move |p| remove_clips(p, s, &[mc], false, true))),
        ("all of a track", Box::new(move |p| remove_track(p, s, v3))),
    ]
}
/// Everything that leaves places alone.
fn staying(k: &Kit) -> Vec<Op> {
    let (s, f) = (k.g.s, |n: i64| R24.from_frame(n));
    let (v, a, top, song, mc, m) = (k.v, k.a, k.top, k.song, k.mc, k.other);
    let [v1, v2, a2] = ["V1", "V2", "A2"].map(|t| k.g.tid(t));
    let grade = Grade { nodes: vec![Node { id: 1, ..Default::default() }], ..Default::default() };
    vec![
        ("a grade", Box::new(move |p| set_grade(p, s, &[v[0]], &grade, None))),
        ("a node", Box::new(move |p| add_node(p, s, v[1], NodeType::Corrector, 0, false, false).map(drop))),
        ("an effect", Box::new(move |p| { let id = p.new_id(); p.clip_mut(s, v[0])?.fx.push(Effect::new(id, "gaussian_blur")); Ok(()) })),
        ("an opacity", Box::new(move |p| p.clip_mut(s, top)?.video.set(schemas::clip_video(), "opacity", [50.0; 4], None))),
        ("a level", Box::new(move |p| p.clip_mut(s, song)?.audio.set(schemas::clip_audio(), "volume", [-6.0; 4], None))),
        ("a keyframe", Box::new(move |p| p.clip_mut(s, a[0])?.audio.add_key(schemas::clip_audio(), "volume", Keyframe::new(f(10), -3.0)))),
        ("a fader", Box::new(move |p| p.track_mut(s, a2)?.audio.set(schemas::track_audio(), "volume", [-6.0; 4], None))),
        ("a fade", Box::new(move |p| { p.clip_mut(s, song)?.set_fade_in(f(12)); Ok(()) })),
        ("a transition", Box::new(move |p| set_transition(p, s, v[1], true, Some(Transition { kind: "cross_dissolve".into(), dur: f(10), align: 0.5, ..Default::default() })).map(drop))),
        ("attributes", Box::new(move |p| { let from = copy_clips(p, s, &[top])?; paste_attributes(p, s, &from, &[v[0]], &PasteAttrs { grade: true, transform: true, fx: true, ..Default::default() }) })),
        ("off", Box::new(move |p| set_enabled(p, s, &[v[0]], false))),
        ("unlink", Box::new(move |p| unlink(p, s, &[v[0], a[0]]))),
        ("link", Box::new(move |p| link(p, s, &[v[0], song]))),
        ("a marker", Box::new(move |p| add_marker(p, s, Marker { t: f(30), ..Default::default() }).map(drop))),
        ("a marker of a clip", Box::new(move |p| add_clip_marker(p, s, v[0], Marker { t: f(30), ..Default::default() }).map(drop))),
        ("another angle", Box::new(move |p| switch_angle(p, s, mc, f(640), 1, false))),
        ("another take of the same length", Box::new(move |p| select_take(p, s, v[1], 1, TakeLength::Keep))),
        ("replaced by something as long", Box::new(move |p| replace_clip(p, s, top, &SourceSpec { want_audio: false, ..range(m, R24, 500, 580) }, ReplaceAlign::Head, Default::default()).map(drop))),
        ("a track more", Box::new(move |p| add_track(p, s, TrackKind::Video, None, "").map(drop))),
        ("the order of tracks", Box::new(move |p| move_track(p, s, v2, 0))),
        ("the destination of a source", Box::new(move |p| set_destination(p, s, v1, 1))),
        ("a composition in its place", Box::new(move |p| comp_of_clips_with(p, s, &[v[0]], "c", true).map(drop))),
        ("a name", Box::new(move |p| { p.clip_mut(s, v[0])?.name = "x".into(); Ok(()) })),
        ("muted", Box::new(move |p| { p.track_mut(s, v1)?.muted = true; Ok(()) })),
        ("what is copied", Box::new(move |p| copy_range(p, s, f(20), f(60), &[v1]).and_then(|x| { x.context("nothing")?; p.seq_mut(s)?.notes = "copied".into(); Ok(()) }))),
    ]
}
fn refused(k: &Kit, p: &Project, only: &[&str]) {
    let was = bytes(p);
    for (name, op) in moving(k).into_iter().filter(|o| only.is_empty() || only.contains(&o.0)) {
        let mut q = p.clone();
        let e = op(&mut q).err().unwrap_or_else(|| panic!("{name} was done"));
        assert!(e.to_string().contains("locked in place"), "{name}: {e:#}");
        assert!(q == *p && bytes(&q) == was, "{name} changed something");
    }
}
#[test]
fn a_timeline_that_is_locked_in_place_moves_nothing() {
    let k = kit();
    // all of them are possible without the lock
    for (name, op) in moving(&k) {
        let mut q = k.g.p.clone();
        if let Err(e) = op(&mut q) {
            panic!("{name} is refused without a lock: {e:#}");
        }
        assert!(q != k.g.p, "{name} does nothing");
    }
    let mut p = k.g.p.clone();
    p.seq_mut(k.g.s).unwrap().position_lock = true;
    refused(&k, &p, &[]);
}
#[test]
fn every_track_by_itself() {
    let k = kit();
    let mut p = k.g.p.clone();
    let ids: Vec<Id> = k.g.seq().tracks().map(|t| t.id).collect();
    for t in ids {
        p.track_mut(k.g.s, t).unwrap().position_lock = true;
    }
    refused(&k, &p, &[]);
    // one track alone: what is of it is refused
    let one = |label: &str| {
        let mut p = k.g.p.clone();
        p.track_mut(k.g.s, k.g.tid(label)).unwrap().position_lock = true;
        p
    };
    refused(&k, &one("V1"), &["insert", "overwrite", "append", "remove", "ripple remove", "move", "move by insert", "split", "trim", "ripple trim", "roll", "slip", "slide", "lift", "extract", "speed", "swap", "close a gap", "a compound"]);
    refused(&k, &one("V2"), &["remove alone", "move up", "split a clip", "backwards", "freeze", "remove a track"]);
    refused(&k, &one("A2"), &["remove a sound", "extract of ranges", "sound between frames", "remove a track of sound"]);
    // a linked partner on it stops the edit of its clip (as a locked track does)
    refused(&k, &one("A1"), &["remove", "move", "trim", "slip", "speed", "swap"]);
    refused(&k, &one("S1"), &["a caption", "a caption is moved", "remove a track of captions"]);
    // what is not of it goes
    let mut p = one("V2");
    trim(&mut p, k.g.s, k.v[0], false, k.g.f(-5), false, true).unwrap();
    move_clips(&mut p, k.g.s, &[k.v[2]], k.g.f(20), 0, PlaceMode::Overwrite, false, true).unwrap();
}
#[test]
fn grades_effects_and_levels_go_on() {
    let k = kit();
    for all in [true, false] {
        for (name, op) in staying(&k) {
            let mut p = k.g.p.clone();
            if all {
                p.seq_mut(k.g.s).unwrap().position_lock = true;
            } else {
                let ids: Vec<Id> = k.g.seq().tracks().map(|t| t.id).collect();
                ids.iter().for_each(|t| p.track_mut(k.g.s, *t).unwrap().position_lock = true);
            }
            let was = p.clone();
            op(&mut p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert!(p != was, "{name} did nothing");
            kept_places(was.seq(k.g.s).unwrap(), p.seq(k.g.s).unwrap()).unwrap();
            // the lock is as it was, and no track is locked by it
            let s = p.seq(k.g.s).unwrap();
            assert!(s.tracks().all(|t| !t.locked), "{name} locked a track");
            assert_eq!(s.position_lock, all, "{name}");
            let e = pn_model::validate::validate(&p);
            assert!(e.is_empty(), "{name}: {e:?}");
        }
    }
}
#[test]
fn ripples_leave_it_where_it_is_and_say_so() {
    let k = kit();
    let (s, a2, v2) = (k.g.s, k.g.tid("A2"), k.g.tid("V2"));
    let ripple = |p: &mut Project| rippling(RippleOptions { tracks: RippleTracks::Locked }, || trim(p, s, k.v[0], false, k.g.f(-5), true, true));
    // without a lock what begins behind the edit on V2 comes along
    let mut p = k.g.p.clone();
    ripple(&mut p).unwrap();
    assert_eq!(p.seq(s).unwrap().clip(k.top).unwrap().start, k.g.f(395));
    for (track, clip) in [(v2, k.top)] {
        let mut p = k.g.p.clone();
        p.track_mut(s, track).unwrap().position_lock = true;
        let was = p.seq(s).unwrap().track(track).unwrap().clone();
        let (_, report) = ripple(&mut p).unwrap();
        assert!(report.stayed.contains(&track), "{report:?}");
        let q = p.seq(s).unwrap();
        assert_eq!(q.clip(clip).unwrap().start, k.g.f(400));
        assert!(Arc::ptr_eq(q.track(track).unwrap(), &was), "the track is the same object");
        // the others went
        assert_eq!(q.clip(k.v[1]).unwrap().start, k.g.f(95));
    }
    // what is not named passes it by, as it does a locked one
    let mut p = k.g.p.clone();
    p.track_mut(s, a2).unwrap().position_lock = true;
    split(&mut p, s, k.g.f(50), &[], true).unwrap();
    assert_eq!(p.seq(s).unwrap().track(a2).unwrap().clips.len(), 1);
    assert_eq!(p.seq(s).unwrap().track(k.g.tid("V1")).unwrap().clips.len(), 4);
}
#[test]
fn it_is_kept_in_the_file() {
    let k = kit();
    let mut p = k.g.p.clone();
    let plain = pn_model::serialize::project_bytes(&p, None).unwrap();
    assert!(!plain.contains("position_lock"), "a project without it says nothing of it");
    p.seq_mut(k.g.s).unwrap().position_lock = true;
    p.track_mut(k.g.s, k.g.tid("V2")).unwrap().position_lock = true;
    let text = pn_model::serialize::project_bytes(&p, None).unwrap();
    let back = pn_model::serialize::project_from_str(&text, None).unwrap();
    assert!(back.seq(k.g.s).unwrap().position_lock);
    assert!(back.seq(k.g.s).unwrap().track(k.g.tid("V2")).unwrap().position_lock);
    assert!(!back.seq(k.g.s).unwrap().track(k.g.tid("V1")).unwrap().position_lock);
}
