//! What changes over time is seen changing; nothing else moves (G-81): the animations of titles and captions in the Inspector, transitions between
//! the clips of their cut, and every list and control that offers choices, asked whether its preview moves when its choice does.
use looked::*;
use pn_base::*;
use pn_model::*;
use pn_ui::prelude::Role;
use pn_views::{Edge, Obj};
use pn_engine::thumbs::Prio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod looked;

/// A title and a subtitle over the first colour, each for three seconds.
fn written() -> (T, Id, Id) {
    let mut ids = (0, 0);
    let t = T::with(2400.0, |p, q| {
        let (a, b) = (text(p, "Hello moving world", 0.4, 3.0), text(p, "one two three four", 0.6, 3.0));
        ids = (a.id, b.id);
        let k = Track { id: p.new_id(), clips: vec![Arc::new(a)], ..Default::default() };
        q.video.push(Arc::new(k));
        let k = Track { id: p.new_id(), kind: TrackKind::Subtitle, clips: vec![Arc::new(b)], ..Default::default() };
        q.subs.push(Arc::new(k));
    });
    (t, ids.0, ids.1)
}
/// A way in: letter by letter in the picture, at its real speed; the rest of the picture stands; then it stands, holds, and begins again.
#[test]
fn a_way_in_is_seen() {
    let (mut t, a, _) = written();
    // (it has a way out as well: that is not what is looked at)
    set(&t, a, serde_json::json!({"anim_out": "fade"}));
    t.frames(2);
    t.select(Obj::Clip(a));
    let before = t.state();
    let bare = {
        let x = t.picture();
        assert!(x.iter().any(|b| *b != 0));
        x
    };
    t.list("title∕animation", "anim_in");
    t.go("type typew");
    t.frames(2);
    t.over("Typewriter");
    assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains("Typewriter")), "{:?}", t.sh.s.preview);
    // at rest before it plays: all of it is there
    let x = t.along(a);
    assert!((0.6..2.0).contains(&x), "{x}");
    t.rests();
    assert!(t.playing().is_some(), "{:?}", t.sh.s.preview);
    let v = t.course(a, 2.2);
    // 0.6 s of letters, 1 s standing, held, and again
    assert!(near(ends(&v).0, 0.0) && near(ends(&v).1, 1.6), "{:?}", ends(&v));
    // at its real speed
    let (i, j) = (v.iter().position(|x| *x >= 0.5).unwrap(), v.iter().position(|x| *x >= 1.5).unwrap());
    assert!(((j - i) as f64 / 60.0 - 1.0).abs() < 0.12, "{}", (j - i) as f64 / 60.0);
    assert!(v.windows(2).all(|w| w[1] >= w[0] - 1e-9 || near(w[1], 0.0)), "it goes back only to begin again");
    // three places of it
    let mut seen = vec![];
    t.until("it begins", |t| near(t.along(a), 0.0));
    for at in [0.15, 0.35, 0.58] {
        t.until("it goes on", |t| t.along(a) >= at);
        let x = t.picture();
        seen.push(points(&bare, &x, 8));
    }
    assert!(seen[0] > seen[1] && seen[1] > seen[2], "letter by letter it comes near to the whole title: {seen:?}");
    // under it: the picture of the playhead
    let p = t.sh.s.app.engine.playback.program().unwrap();
    let q = p.project.seq(p.seq).unwrap();
    assert_eq!(q.video[0].clips, t.sh.s.seq().unwrap().video[0].clips);
    assert_eq!(t.state(), before, "nothing is changed");
    // Esc closes the list, and it is over
    t.go("key escape");
    t.pass(1.0 / 60.0);
    assert!(t.playing().is_none() && t.sh.s.preview.is_none() && t.sh.s.app.engine.playback.program().is_none());
    assert_eq!(t.state(), before);
}
/// A way out begins a little before it and goes to the end; what a title does while it stands is seen twice; both ways for what belongs to both.
#[test]
fn ways_out_and_what_it_does_while_it_stands() {
    let (mut t, a, _) = written();
    set(&t, a, serde_json::json!({"anim_in": "fade"}));
    t.frames(2);
    t.select(Obj::Clip(a));
    t.list("title∕animation", "anim_out");
    t.go("type fade");
    t.frames(2);
    t.over("Fade");
    let x = t.along(a);
    assert!((2.1..2.5).contains(&x), "at rest it is there, before it goes: {x}");
    t.rests();
    // 0.5 s of three seconds
    let v = t.course(a, 1.9);
    assert!(near(ends(&v).0, 2.1) && near(ends(&v).1, 3.0), "{:?}", ends(&v));
    t.go("key escape");
    t.frames(2);
    set(&t, a, serde_json::json!({"anim_in": "none"}));
    t.frames(2);
    t.list("title∕hold", "anim_hold");
    let names: Vec<String> = t.rows().iter().map(|n| n.label.clone()).collect();
    t.over(&names[1]);
    t.rests();
    let period = 2.0 * schemas::title().defs[schemas::title().find("hold_period").unwrap()].def[0] as f64;
    let v = t.course(a, period + 0.7);
    assert!(near(ends(&v).0, 0.0) && near(ends(&v).1, period.min(3.0)), "{:?} {period}", ends(&v));
    t.go("key escape");
    t.frames(2);
    // a shape belongs to both ways; without one it does nothing
    t.list("title∕animation", "anim_ease");
    let names: Vec<String> = t.rows().iter().map(|n| n.label.clone()).collect();
    t.over(&names[2]);
    t.pass(0.3);
    t.pass(1.0 / 60.0);
    assert!(t.playing().is_none() && t.sh.s.preview.is_some(), "there is no way in or out that it could change");
    t.go("key escape");
    t.frames(2);
    set(&t, a, serde_json::json!({"anim_in": "fade", "anim_out": "fade"}));
    t.frames(3);
    t.list("title∕animation", "anim_ease");
    t.over(&names[2]);
    t.rests();
    let v = t.course(a, 2.9);
    assert!(near(ends(&v).0, 0.0) && near(ends(&v).1, 3.0), "{:?}", ends(&v));
    assert!(v.iter().all(|x| *x < 1.7 || *x > 2.43), "in, one second, out: not what is between them");
}
/// Word by word: a title and a subtitle for all of their time, with their words where they are said. Without times of its words nothing moves.
#[test]
fn word_by_word() {
    let (mut t, a, _) = written();
    t.select(Obj::Clip(a));
    t.list("title∕words", "word_anim");
    t.over("Build");
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert!(t.playing().is_none() && t.sh.s.preview.is_some());
    }
    for which in [0, 1] {
        let (mut t, a, b) = written();
        let id = [a, b][which];
        t.sh.s.app.engine.doc.edit("words", "", |p| {
            let q = p.active_sequence;
            let c = p.clip_mut(q, id)?;
            let said: Vec<&str> = if which == 0 { vec!["Hello", "moving", "world"] } else { vec!["one", "two", "three"] };
            c.words = said.iter().enumerate().map(|(i, w)| CaptionWord { text: w.to_string(), t: Time::from_secs(0.4 + i as f64 * 0.8), dur: Time::from_secs(0.7) }).collect();
            Ok(())
        }).unwrap();
        t.frames(3);
        t.select(Obj::Clip(id));
        let before = t.state();
        t.list("title∕words", "word_anim");
        t.over("Build");
        t.rests();
        let v = t.course(id, 3.6);
        assert!(near(ends(&v).0, 0.0) && near(ends(&v).1, 3.0), "{which}: {:?}", ends(&v));
        // words come one after another
        let mut seen = vec![];
        t.until("it begins", |t| near(t.along(id), 0.0));
        let first = t.picture();
        for at in [0.8, 1.6, 2.6] {
            t.until("it goes on", |t| t.along(id) >= at);
            let x = t.picture();
            seen.push(points(&first, &x, 8));
        }
        assert!(seen[0] < seen[1] && seen[1] < seen[2], "{which}: {seen:?}");
        // the other one stays what it is
        let p = t.sh.s.app.engine.playback.program().unwrap();
        let (q, r) = (p.project.seq(p.seq).unwrap(), t.sh.s.seq().unwrap().clone());
        let other = [b, a][which];
        assert_eq!(q.clip(other), r.clip(other));
        assert_eq!(t.state(), before);
    }
}
/// A preset for the whole title: it moves when the preset does, and stands when it does not.
#[test]
fn a_preset_in_the_inspector() {
    let (mut t, a, b) = written();
    t.select(Obj::Clip(a));
    let before = t.state();
    t.list("title∕text", "preset");
    t.go("key down");
    t.frames(1);
    let of = |id: &str| schemas::TITLE_PRESETS.iter().find(|p| p.id == id).unwrap().en;
    t.over(of("cinematic"));
    t.rests();
    assert!(t.playing().is_some());
    let v = t.course(a, 4.0);
    assert!(near(ends(&v).0, 0.0) && near(ends(&v).1, 3.0), "{:?}", ends(&v));
    t.over(of("basic"));
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None, "it stands");
    }
    assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains(of("basic"))));
    assert_eq!(t.state(), before);
    // the same for a subtitle
    t.go("key escape");
    t.select(Obj::Clip(b));
    t.list("title∕text", "preset");
    t.go("key down");
    t.frames(1);
    t.over(of("cinematic"));
    t.rests();
    assert!(t.playing().is_some());
    let v = t.course(b, 4.0);
    assert!(near(ends(&v).0, 0.0) && near(ends(&v).1, 3.0), "{:?}", ends(&v));
}
/// What rules the presets rules the lists of the Inspector: reduced motion, playback, the keys, a press, and what it costs.
#[test]
fn the_rules_of_lists() {
    let (mut t, a, _) = written();
    t.select(Obj::Clip(a));
    // reduced motion: the state at rest
    t.sh.s.prefs.reduce_motion = reduced();
    t.list("title∕animation", "anim_in");
    t.go("type typew");
    t.frames(2);
    t.over("Typewriter");
    let x = t.along(a);
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert!(t.playing().is_none() && t.along(a) == x);
    }
    assert!((0.6..2.0).contains(&x), "all of it is there: {x}");
    t.sh.s.prefs.reduce_motion = Default::default();
    t.go("key escape");
    t.frames(3);
    // the keys
    t.list("title∕animation", "anim_in");
    t.go("type typew");
    t.pass(1.0 / 1000.0);
    assert!(t.sh.s.preview.as_deref().is_some_and(|n| n.contains("Typewriter")), "{:?}", t.sh.s.preview);
    t.rests();
    assert!(t.playing().is_some());
    // what it costs
    let pb = t.sh.s.app.engine.playback.clone();
    for dt in [1.0 / 24.0, 1.0 / 60.0, 1.0 / 120.0] {
        t.picture();
        let (m, serial) = (t.made(), pb.current().map_or(0, |c| c.serial));
        let mut last = m;
        for _ in 0..(4.0 / dt) as usize {
            t.pass(dt);
            assert!(t.made().1 - last.1 <= 1 && t.made().0 == m.0, "one picture in a pass, and none of a row");
            last = t.made();
        }
        t.picture();
        let (all, drawn) = (last.1 - m.1, pb.current().map_or(0, |c| c.serial) - serial);
        assert!((30..=4 * 30 + 1).contains(&all), "{dt}: {all} pictures in 4 s");
        assert!(drawn <= all + 2, "{dt}: {drawn} drawn for {all}");
    }
    // playback: it is not seen at all
    pb.set_loop(true);
    pb.play(1.0);
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None);
    }
    pb.pause();
    t.frames(3);
    // a press chooses it, and it is over
    let steps = t.state().1;
    t.go("key enter");
    t.frames(3);
    assert_eq!(t.state().1, steps + 1);
    assert!(t.playing().is_none() && t.sh.s.preview.is_none() && pb.program().is_none(), "{:?}", t.sh.s.preview);
}
/// Red, green and blue in the middle of the picture of a row, 0..1.
fn middle(x: &pn_gpu::Tex) -> [f32; 3] {
    let v = read(x);
    let i = (x.height() as usize / 2 * x.width() as usize + x.width() as usize / 2) * 4;
    let p = u32::from_le_bytes(v[i..i + 4].try_into().unwrap());
    [p >> 20 & 1023, p >> 10 & 1023, p & 1023].map(|c| c as f32 / 1023.0)
}
/// Two cuts between colours that are told from each other; a clip above next to a gap, the playhead under it; another one over the first cut.
fn cuts() -> (T, [Id; 4]) {
    let mut ids = [0; 4];
    let t = T::with(1117.0, |p, q| {
        let v = vec![solid(p, [0.5, 0.0, 0.0], 0, 4), solid(p, [0.0, 0.5, 0.0], 4, 4), solid(p, [0.0, 0.0, 0.5], 8, 4)];
        for (i, c) in v.iter().enumerate() {
            ids[i] = c.id;
        }
        Arc::make_mut(&mut q.video[0]).clips = v;
        let c = solid(p, [0.3, 0.3, 0.3], 2, 1);
        ids[3] = c.id;
        q.video.push(Arc::new(Track { id: p.new_id(), clips: vec![c], ..Default::default() }));
        // and one that covers the first cut
        let c = solid(p, [0.6, 0.6, 0.6], 3, 2);
        q.video.push(Arc::new(Track { id: p.new_id(), clips: vec![c], ..Default::default() }));
    });
    (t, ids)
}
const WIPE: &str = "transition:wipe";
/// The colours of the row in one turn: at its beginning and at its end; with how long it ran.
fn turn(t: &mut T) -> ([f32; 3], [f32; 3]) {
    let o = Obj::Preset(WIPE.into());
    let mut seen: Vec<(f64, [f32; 3])> = vec![];
    let begun = t.made().0;
    for _ in 0..180 {
        t.pass_made(1.0 / 60.0);
        if let (Some(x), Some(c)) = (t.sh.s.moving.picture(&t.sh.s, &o, true), t.sh.s.moving.course()) {
            seen.push((c.whole, middle(&x)));
        }
    }
    assert!(t.made().0 - begun > 12, "the row moves");
    let hi = |k: usize| seen.iter().map(|x| x.1).fold([0.0f32; 3], |m, x| if x[k] > m[k] { x } else { m });
    let first = seen[0].1;
    let k = (0..3).max_by(|a, b| first[*a].total_cmp(&first[*b])).unwrap();
    let last = seen.iter().map(|x| x.1).find(|x| x[k] < first[k] * 0.5).unwrap_or(first);
    (hi(k), last)
}
/// A transition is played between the two clips of the cut that it would go to, in the row and in the viewer, for as long as it would last, with
/// nothing that lies above; its outgoing side is the picture before the cut and not black.
#[test]
fn a_transition_between_the_clips_of_its_cut() {
    let (mut t, ids) = cuts();
    t.sh.s.sel.clear();
    t.frames(2);
    let before = t.state();
    for (chosen, at, from, to) in [(None, 4.0, 0, 1), (Some(ids[2]), 8.0, 1, 2)] {
        match chosen {
            Some(c) => t.sh.s.sel.replace(Obj::Cut(c, Edge::Head)),
            None => t.sh.s.sel.clear(),
        }
        t.away();
        t.frames(4);
        t.find("transitions", "Wipe");
        t.play(WIPE);
        let (a, b) = turn(&mut t);
        let dark = |c: [f32; 3]| c.iter().all(|x| *x < 0.1);
        assert!(a[from] > 0.4 && !dark(a), "the outgoing side: {a:?}");
        assert!(b[to] > 0.4 && b[from] < 0.2, "the incoming side: {b:?}");
        assert!(a.iter().filter(|x| **x > 0.1).count() == 1, "without what lies above: {a:?} {b:?}");
        // the viewer: on that cut, through all of it at its speed
        let mut v = vec![];
        for _ in 0..130 {
            t.pass(1.0 / 60.0);
            v.push(t.sh.s.app.engine.playback.peeked().expect("its cut is looked at").secs());
        }
        assert!((ends(&v).0 - (at - 0.5)).abs() < 0.07 && (ends(&v).1 - (at + 0.5)).abs() < 0.07, "{at}: {:?}", ends(&v));
        let i = v.iter().position(|x| *x < at - 0.3).unwrap();
        let j = i + v[i..].iter().position(|x| *x > at + 0.3).unwrap();
        assert!(((j - i) as f64 / 60.0 - 0.8).abs() < 0.12, "{}", (j - i) as f64 / 60.0);
        assert_eq!(t.sh.s.preview.as_deref(), Some("Wipe"));
        t.away();
        t.frames(2);
        assert!(t.sh.s.app.engine.playback.peeked().is_none() && t.sh.s.preview.is_none());
    }
    t.sh.s.sel.clear();
    t.frames(2);
    let after = t.state();
    assert!(after.0 == before.0 && after.1 == before.1 && after.3 == before.3 && after.2 == before.2, "{:?} {:?}", (after.1, after.2, after.3), (before.1, before.2, before.3));
    // the beginning of the clip above is chosen: nothing is before it. The viewer shows that, the row what the transition is like.
    t.sh.s.sel.replace(Obj::Cut(ids[3], Edge::Head));
    t.frames(4);
    t.find("transitions", "Wipe");
    t.play(WIPE);
    let (a, b) = turn(&mut t);
    assert!(a[0] > 0.4 && b[1] > 0.4, "{a:?} {b:?}");
    let x = t.sh.s.app.engine.playback.peeked().expect("its edge is looked at").secs();
    assert!((1.4..=3.0).contains(&x), "{x}");
}
/// In the Inspector and in the command palette: the kinds and the courses of a transition run through it, on its cut.
#[test]
fn transitions_elsewhere() {
    let (mut t, ids) = cuts();
    t.sh.s.app.call(&pn_commands::Ctx::none(), "transition", serde_json::json!({"op": "set", "clips": [format!("clip:{}", ids[1])], "edge": "head", "type": "cross_dissolve", "dur": "1"})).unwrap();
    t.frames(3);
    t.sh.s.click(Obj::Transition(ids[1], Edge::Head), None);
    t.sh.s.hold();
    t.away();
    t.frames(12);
    let before = t.state();
    let name = t.hl.tree().nodes.iter().find(|n| n.role == Role::Dropdown && n.path.ends_with("/type/value")).expect("its kind").path.clone();
    t.go(&format!("click {name}"));
    t.go("type wip");
    t.frames(2);
    t.over("Wipe");
    let peeked = |t: &T| t.sh.s.app.engine.playback.peeked().expect("its cut is looked at").secs();
    assert!((peeked(&t) - 4.0).abs() < 0.1, "in its middle at rest");
    t.rests();
    let mut v = vec![];
    for _ in 0..130 {
        t.pass(1.0 / 60.0);
        v.push(peeked(&t));
    }
    assert!((ends(&v).0 - 3.5).abs() < 0.07 && (ends(&v).1 - 4.5).abs() < 0.07, "{:?}", ends(&v));
    let p = t.sh.s.app.engine.playback.program().unwrap();
    assert_eq!(p.project.seq(p.seq).unwrap().clip(ids[1]).unwrap().head.as_ref().unwrap().kind, "wipe");
    t.go("key escape");
    t.pass(1.0 / 60.0);
    assert!(t.playing().is_none() && t.sh.s.app.engine.playback.peeked().is_none() && t.sh.s.preview.is_none());
    assert_eq!(t.state(), before);
    // the palette: a transition goes to the beginning of the clip that is meant
    t.sh.s.click(Obj::Clip(ids[2]), None);
    t.sh.s.hold();
    t.frames(4);
    let before = t.state();
    t.go("command app.palette");
    t.frames(3);
    t.go("type iris");
    t.pass(1.0 / 1000.0);
    assert_eq!(t.sh.s.preview.as_deref(), Some("Iris"), "{}", t.hl.dump());
    t.pass(0.26);
    t.pass(1.0 / 1000.0);
    assert!(t.playing().is_some());
    let mut v = vec![];
    for _ in 0..130 {
        t.pass(1.0 / 60.0);
        v.push(peeked(&t));
    }
    assert!((ends(&v).0 - 7.5).abs() < 0.07 && (ends(&v).1 - 8.5).abs() < 0.07, "{:?}", ends(&v));
    t.go("key escape");
    t.frames(2);
    assert!(t.playing().is_none() && t.sh.s.preview.is_none());
    // a title of the palette, where the playhead is
    t.go("command app.palette");
    t.frames(3);
    t.go("type typewriter");
    t.pass(1.0 / 1000.0);
    assert_eq!(t.sh.s.preview.as_deref(), Some("Typewriter"));
    t.pass(0.26);
    t.pass(1.0 / 1000.0);
    assert_eq!(t.playing().as_deref(), Some("title:typewriter"));
    let a = t.tau();
    for _ in 0..30 {
        t.pass(1.0 / 60.0);
    }
    assert!((t.tau() - a - 0.5).abs() < 0.08, "{a} {}", t.tau());
    t.go("key escape");
    t.frames(2);
    assert!(t.playing().is_none() && t.sh.s.preview.is_none());
    assert_eq!(t.state(), before);
}
/// One at a time: what the keys came to in a library moves until a list is open over it; then only what is looked at there.
#[test]
fn one_at_a_time() {
    let mut t = T::new();
    t.tab("titles");
    t.go("click title:cinematic/row");
    t.away();
    t.go("key down");
    t.pass(0.3);
    t.pass(1.0 / 60.0);
    assert_eq!(t.playing().as_deref(), Some("title:quote"), "by the keys");
    t.go("command app.palette");
    t.frames(3);
    t.go("type typewriter");
    t.frames(1);
    assert_eq!(t.sh.s.preview.as_deref(), Some("Typewriter"));
    t.pass(0.26);
    t.pass(1.0 / 1000.0);
    let m = t.made();
    for _ in 0..120 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing().as_deref(), Some("title:typewriter"));
        assert_eq!(t.sh.s.preview.as_deref(), Some("Typewriter"));
        assert_eq!(t.titles().len(), 1);
    }
    assert_eq!(t.made().0, m.0, "no row moves");
    assert!(t.made().1 - m.1 <= 61, "{}", t.made().1 - m.1);
    // it is closed: the one of the library is looked at again
    t.go("key escape");
    t.pass(1.0 / 60.0);
    t.pass(0.3);
    t.pass(1.0 / 60.0);
    assert_eq!(t.playing().as_deref(), Some("title:quote"));
}
/// A pass of the interface never waits for a picture: with every worker busy it goes on, and one picture of the row is asked for and no more.
#[test]
fn a_pass_never_waits() {
    let mut t = T::new();
    t.find("titles", "Typewriter");
    t.frames(4);
    t.pass_made(1.0 / 1000.0);
    let free = Arc::new(AtomicBool::new(false));
    let th = t.sh.s.app.engine.thumbs.clone();
    let hang = std::time::Instant::now();
    // (a worker that the processor has no time for comes late: they are asked for until all three have one)
    while th.stats().running < 3 {
        for k in 0..64 {
            let free = free.clone();
            th.draft(0xb10c + k, 36, Prio::Pointer, move || {
                while !free.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(anyhow!("it was only busy"))
            });
        }
        std::thread::sleep(Duration::from_millis(2));
        assert!(hang.elapsed() < Duration::from_secs(300), "the workers are not busy: {}", th.stats().running);
    }
    t.play("title:typewriter");
    let m = t.made();
    for _ in 0..120 {
        t.pass(1.0 / 60.0);
    }
    assert!(th.stats().running >= 3);
    assert!(t.made().0 - m.0 <= 1, "the one picture of the row is still being made");
    assert!(t.made().1 - m.1 > 30, "the viewer goes on");
    free.store(true, Ordering::Release);
    t.pass_made(1.0 / 60.0);
    for _ in 0..30 {
        t.pass_made(1.0 / 60.0);
    }
    assert!(t.made().0 - m.0 > 3, "and then the row does");
}
