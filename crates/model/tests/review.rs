//! Findings of the review of 2026-11-25 that concern edits .
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
fn named(p: &mut Project, path: &str, fingerprint: u64) -> Id {
    let m = footage(p, R24, 1000, 1);
    let x = p.media_mut(m).unwrap();
    (x.name, x.path, x.info.fingerprint) = (path.rsplit('/').next().unwrap().into(), path.into(), fingerprint);
    m
}
fn nested(sequence: Id) -> SourceSpec {
    SourceSpec { kind: ClipKind::Compound, sequence, ..Default::default() }
}
fn lay(p: &mut Project, s: Id, src: &SourceSpec, at: i64) -> Placed {
    place(p, s, src, PlaceMode::Overwrite, f(at), None, None, None).unwrap()
}

// ---------------------------------------------------------------- A-3: paste between copies of a file
#[test]
fn a_paste_never_takes_other_media() {
    let mut a = Rig::new(R24).p;
    let s = a.active_sequence;
    (a.uuid, a.path) = ("0123456789abcdef".into(), "/p/a.pounce".into());
    let mut b = a.clone(); // copied in the Finder: the same uuid
    b.path = "/p/b.pounce".into();
    for (pa, pb, fp) in [("/m/interview.mov", "/m/cat.mov", 0), ("/m/interview.mov", "/m/cat.mov", 7)] {
        let (mut a, mut b) = (a.clone(), b.clone());
        let (ma, mb) = (named(&mut a, pa, fp), named(&mut b, pb, fp + 1));
        assert_eq!(ma, mb);
        let v = lay(&mut a, s, &range(ma, R24, 0, 50), 200).video[0];
        let clip = copy_clips(&a, s, &[v]).unwrap();
        let new = paste_clips(&mut b, s, &clip, f(400), PlaceMode::Overwrite, 0).unwrap();
        let c = b.sequences[&s].clip(new[0]).unwrap().clone();
        assert_eq!(b.media[&c.media].path, pa);
        // a file that was relinked or moved is recognised by its content
        if fp != 0 {
            let n = a.media.len();
            a.media_mut(ma).unwrap().path = "/elsewhere/x.mov".into();
            let new = paste_clips(&mut a, s, &clip, f(600), PlaceMode::Overwrite, 0).unwrap();
            assert!(a.sequences[&s].clip(new[0]).unwrap().media == ma && a.media.len() == n);
        }
    }
}
#[test]
fn nested_timelines_are_reused_only_when_they_are_the_same() {
    let mut g = Rig::new(R24);
    (g.p.uuid, g.p.path) = ("0123456789abcdef".into(), "/p/a.pounce".into());
    let (v, a) = g.put(0, 0, 100);
    let (inner, c) = make_compound(&mut g.p, g.s, &[v, a], "C").unwrap();
    let clip = copy_clips(&g.p, g.s, &[c]).unwrap();
    let paste = |p: &mut Project| {
        let new = paste_clips(p, g.s, &clip, f(400), PlaceMode::Overwrite, 0).unwrap();
        assert!(validate::validate(p).is_empty());
        p.sequences[&g.s].clip(new[0]).unwrap().sequence
    };
    // at home also after the timeline was edited
    let mut p = g.p.clone();
    p.seq_mut(inner).unwrap().name = "changed".into();
    assert_eq!(paste(&mut p), inner);
    // in a copy of the file: as long as nothing differs, whatever the uuid
    for uuid in ["0123456789abcdef", "fedcba9876543210"] {
        let mut p = g.p.clone();
        (p.uuid, p.path) = (uuid.into(), "/p/b.pounce".into());
        assert_eq!(paste(&mut p.clone()), inner);
        let mut q = p.clone();
        q.seq_mut(inner).unwrap().name = "changed".into();
        assert_ne!(paste(&mut q), inner);
        // equal, but its media is something else here
        p.media_mut(g.m).unwrap().path = "/m/cat.mov".into();
        assert_ne!(paste(&mut p), inner);
    }
}

// ---------------------------------------------------------------- A-17: angles
#[test]
fn angles_follow_the_tracks_of_their_kind() {
    let mut g = Rig::new(R24);
    let (s, m2) = (g.s, footage(&mut g.p, R24, 1000, 1));
    let mc = make_multicam(&mut g.p, &[g.m, m2], &[Time::ZERO; 2], "MC", R24).unwrap();
    let x = lay(&mut g.p, s, &SourceSpec { kind: ClipKind::Multicam, sequence: mc, ..Default::default() }, 0);
    let (v, a) = (x.video[0], x.audio[0]);
    switch_angle(&mut g.p, s, v, f(0), 1, false).unwrap();
    switch_angle(&mut g.p, s, a, f(0), 1, false).unwrap();
    // whatever happens to the tracks, the clips show and play the same ones (or a neighbour when theirs is gone)
    for flag in [true, false] {
        let mut p = g.p.clone();
        p.seq_mut(mc).unwrap().multicam = flag;
        let shown = |p: &Project| {
            let (q, n) = (&p.sequences[&s], &p.sequences[&mc]);
            (n.video[q.clip(v).unwrap().angle as usize].id, n.audio[q.clip(a).unwrap().angle as usize].id)
        };
        let before = shown(&p);
        for k in [TrackKind::Video, TrackKind::Audio] {
            for at in [0, 1, 3] {
                add_track(&mut p, mc, k, Some(at), "").unwrap();
                assert_eq!(shown(&p), before, "{k:?} {at}");
            }
            let ids: Vec<Id> = p.sequences[&mc].list(k).iter().map(|t| t.id).collect();
            for (id, to) in ids.iter().zip([4, 0, 2, 1, 3]) {
                move_track(&mut p, mc, *id, to).unwrap();
                assert_eq!(shown(&p), before);
            }
            for id in ids.into_iter().filter(|id| *id != before.0 && *id != before.1) {
                remove_track(&mut p, mc, id).unwrap();
                assert_eq!(shown(&p), before);
            }
        }
        remove_track(&mut p, mc, before.1).unwrap_or_else(|e| panic!("{e}"));
        assert!(validate::validate(&p).is_empty(), "{:?}", validate::validate(&p));
    }
    // a file with an angle that does not exist is repaired, an edit that makes one is refused
    let before = g.p.clone();
    g.p.clip_mut(s, a).unwrap().angle = 9;
    assert!(!validate::validate(&g.p).is_empty() && !validate::validate_edit(&before, &g.p).is_empty());
    validate::repair(&mut g.p);
    assert!(validate::validate(&g.p).is_empty() && g.c(a).angle == 1);
    let mut p = before.clone();
    Arc::make_mut(p.sequences.get_mut(&mc).unwrap()).audio.pop();
    assert!(!validate::validate_edit(&before, &p).is_empty());
}

// ---------------------------------------------------------------- A-20: nesting
#[test]
fn nesting_stops_where_it_would_not_be_shown() {
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    let mut chain = vec![g.s];
    for _ in 0..MAX_NESTING {
        let s = new_sequence(&mut g.p, "", R24, 1920, 1080, 1, 1).unwrap();
        lay(&mut g.p, s, &nested(*chain.last().unwrap()), 0);
        chain.push(s);
    }
    let s = new_sequence(&mut g.p, "", R24, 1920, 1080, 1, 1).unwrap();
    let put = |p: &mut Project, into: Id, what: Id| place(p, into, &nested(what), PlaceMode::Overwrite, f(0), None, None, None).map(drop);
    // at the top, at the bottom, in the middle: the whole chain counts
    let top = *chain.last().unwrap();
    assert!(put(&mut g.p.clone(), s, top).unwrap_err().to_string().contains("9 deep"));
    let small = new_sequence(&mut g.p, "", R24, 1920, 1080, 1, 1).unwrap();
    lay(&mut g.p, small, &range(g.m, R24, 0, 20), 0);
    assert!(put(&mut g.p.clone(), chain[0], small).is_err() && put(&mut g.p.clone(), chain[1], small).is_ok());
    let mut p = g.p.clone();
    put(&mut p, small, chain[0]).unwrap();
    assert!(put(&mut p.clone(), chain[1], small).is_err() && put(&mut p, chain[2], small).is_ok());
    // a compound clip adds a level, a pasted clip brings its own
    let c = g.p.sequences[&top].video[0].clips[0].id;
    assert!(make_compound(&mut g.p.clone(), top, &[c], "").is_err());
    let deep = g.p.sequences[&g.s].video[0].clips[0].id;
    assert!(make_compound(&mut g.p.clone(), g.s, &[deep], "").is_err());
    // a file that is deeper still opens, and says so
    let mut deep = g.p.clone();
    let id = deep.new_id();
    let x = Clip { id, ..Clip::clone(&deep.sequences[&top].video[0].clips[0]) };
    deep.seq_mut(s).unwrap().video[0] =
        Arc::new(Track { clips: vec![Arc::new(Clip { sequence: top, link: 0, ..x })], ..Track::clone(&deep.sequences[&s].video[0]) });
    let open = |p: &Project| serialize::project_from_str(&serialize::project_bytes(p, None).unwrap(), None).unwrap();
    assert!(open(&deep).foreign.notes[0].contains("9 deep") && open(&g.p).foreign.notes.is_empty());
    let clip = copy_clips(&g.p, top, &[c]).unwrap();
    let before = g.p.clone();
    assert!(paste_clips(&mut g.p, chain[1], &clip, f(500), PlaceMode::Overwrite, 0).is_err());
    assert!(g.p == before);
    paste_clips(&mut g.p, s, &clip, f(0), PlaceMode::Overwrite, 0).unwrap();
    g.ok();
}

// ---------------------------------------------------------------- A-21: decompose
#[test]
fn decompose_refuses_what_it_would_lose() {
    type Change = fn(&mut Project, Id, Id, Id);
    let cases: &[(&str, Change)] = &[
        // of two pictures at once: neither could have it alone
        ("transition", |p, s, v, i| {
            let over = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: f(20), ..Default::default() };
            let t = Track { id: p.new_id(), clips: vec![Arc::new(over)], ..Default::default() };
            p.seq_mut(i).unwrap().video.push(Arc::new(t));
            drop(set_transition(p, s, v, true, Some(Transition { dur: f(20), ..Default::default() })).unwrap())
        }),
        ("fade", |p, s, v, _| p.clip_mut(s, v).unwrap().fade_out = f(30)),
        ("note", |p, s, v, _| p.clip_mut(s, v).unwrap().note = "x".into()),
        ("settings", |p, s, v, _| p.clip_mut(s, v).unwrap().channel_mode = 1),
        ("a grade", |p, s, v, _| {
            let g = Arc::new(default_grade(p));
            p.clip_mut(s, v).unwrap().versions.push(g)
        }),
        ("stabilisation", |p, s, v, _| p.clip_mut(s, v).unwrap().stabilization = Some(Box::new(Default::default()))),
        ("timeline grade", |p, _, _, i| {
            let g = Arc::new(default_grade(p));
            p.seq_mut(i).unwrap().grade = Some(g)
        }),
        ("master", |p, _, _, i| p.seq_mut(i).unwrap().master.set_f(schemas::track_audio(), "volume", -6.0).unwrap()),
        ("faders", |p, s, _, i| {
            for q in [s, i] {
                let t = &mut p.seq_mut(q).unwrap().audio[0];
                Arc::make_mut(t).audio.set_f(schemas::track_audio(), "volume", -6.0).unwrap()
            }
        }),
        ("subtitles", |p, s, _, i| {
            _ = add_subtitle(p, i, None, f(0), f(10), "x").unwrap();
            let t = add_track(p, s, TrackKind::Video, None, "").unwrap();
            let g = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: f(20), ..Default::default() };
            p.seq_mut(s).unwrap().track_mut(t).unwrap().clips.push(Arc::new(g))
        }),
        ("frame size", |p, _, _, i| p.seq_mut(i).unwrap().width = 1280),
    ];
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 0, 100);
    let (inner, c) = make_compound(&mut g.p, g.s, &[v, a], "C").unwrap();
    let sound = expand_linked(g.seq(), &[c])[1];
    for (what, change) in cases {
        let mut p = g.p.clone();
        change(&mut p, g.s, c, inner);
        let before = p.clone();
        // asked for by either half
        for clip in [c, sound] {
            let e = decompose(&mut p, g.s, clip).unwrap_err().to_string();
            assert!(e.contains(what) && e.contains("would be lost"), "{what}: {e}");
        }
        assert!(p == before, "{what}");
    }
    decompose(&mut g.p, g.s, c).unwrap();
    g.ok();
}
#[test]
fn decompose_brings_markers_and_label_out() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(50, 0, 100);
    let (inner, c) = make_compound(&mut g.p, g.s, &[v, a], "C").unwrap();
    trim(&mut g.p, g.s, c, true, f(10), false, true).unwrap();
    let mark = |p: &mut Project, t: i64, name: &str| Marker { id: p.new_id(), t: f(t), name: name.into(), ..Default::default() };
    let (x, y, z) = (mark(&mut g.p, 30, "inside"), mark(&mut g.p, 5, "cut off"), mark(&mut g.p, 20, "on the clip"));
    g.p.seq_mut(inner).unwrap().markers = vec![y, x];
    let q = g.p.clip_mut(g.s, c).unwrap();
    q.label = LabelColor::Pink;
    q.markers.push(z);
    let local = |g: &Rig| g.c(c).start + f(20) - g.c(c).key_origin;
    let at = local(&g);
    decompose(&mut g.p, g.s, c).unwrap();
    g.ok();
    let got: Vec<(Time, &str)> = g.seq().markers.iter().map(|m| (m.t, m.name.as_str())).collect();
    let mut want = vec![(f(80), "inside"), (at, "on the clip")];
    want.sort();
    assert_eq!(got, want);
    assert!(g.track("V1").clips.iter().all(|c| c.label == LabelColor::Pink));
}

#[test]
fn decompose_keeps_linked_compound_clips_apart() {
    // found by fuzzing: the contents of two linked compound clips on two tracks landed on one
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 0, 100);
    let top = g.put_v(0, 300, 400, "V2");
    let (_, c) = make_compound(&mut g.p, g.s, &[v, a, top], "C").unwrap();
    let sound = expand_linked(g.seq(), &[c])[1];
    let copy = move_clips(&mut g.p, g.s, &[c], f(60), 1, PlaceMode::Overwrite, true, false).unwrap()[0];
    g.put_v(60, 500, 520, "V1");
    link(&mut g.p, g.s, &[c, sound, copy]).unwrap();
    g.is("V1 0-60@0 60-80@500 80-100@80 | V2 60-160@0 | A1 0-100@0");
    let part = g.track("V1").clips[2].id;
    link(&mut g.p, g.s, &[c, sound, copy, part]).unwrap();
    decompose(&mut g.p, g.s, sound).unwrap();
    g.is("V1 0-60@0 60-80@500 80-100@80 | V2 80-100@380 | V3 0-60@300 60-160@0 | V4 60-160@300 | A1 0-100@0");
}

// ---------------------------------------------------------------- A-22: outlines
#[test]
fn outlines_have_a_limit() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 100);
    let (s, p) = (g.s, &mut g.p);
    let node = mutate_grade(p, s, v, |g| Ok(g.nodes[0].id)).unwrap();
    let wid = p.new_id();
    let set = |p: &mut Project, kind, n: usize| {
        mutate_grade(p, s, v, |g| {
            let w = Window { id: wid, kind, points: vec![[0.5, 0.5]; n], ..Default::default() };
            g.nodes.iter_mut().find(|n| n.id == node).unwrap().windows = vec![w];
            Ok(())
        })
    };
    for (kind, most, per) in [(WindowType::Polygon, MAX_POLYGON, 1), (WindowType::Bezier, MAX_BEZIER, 3)] {
        set(p, kind, most * per).unwrap();
        let before = p.clone();
        assert!(set(p, kind, (most + 1) * per).unwrap_err().to_string().contains("at most"));
        assert!(*p == before);
    }
    // what a file brought along can still be edited
    let c = p.clip_mut(s, v).unwrap();
    let mut gr = Grade::clone(c.grade.as_ref().unwrap());
    gr.nodes[0].windows = vec![Window { id: wid, kind: WindowType::Polygon, points: vec![[0.5; 2]; 400], ..Default::default() }];
    c.grade = Some(Arc::new(gr));
    mutate_grade(p, s, v, |g| {
        g.nodes[0].windows[0].invert = true;
        Ok(())
    })
    .unwrap();
    assert!(set(p, WindowType::Polygon, 399).is_ok() && set(p, WindowType::Polygon, 400).is_err());
}
