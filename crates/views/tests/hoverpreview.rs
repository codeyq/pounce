//! A preset shows what it does (G-81): still at once, moving after a rest of the pointer or of the keys.
use looked::*;
use pn_base::*;
use pn_views::Obj;
use std::time::{Duration, Instant};

mod looked;

/// Preview 11: the label named a title that was not in the picture. Every preset that is named is seen: with an entrance (at rest it stands), with the
/// playhead somewhere else afterwards, behind what was placed last, after a change of the project.
#[test]
fn what_is_named_is_seen() {
    let mut t = T::new();
    t.sh.s.prefs.reduce_motion = reduced();
    t.away();
    t.frames(4);
    let bare = t.picture();
    for (n, id) in [("Basic", "basic"), ("Typewriter", "typewriter"), ("Lower", "lower_third"), ("Rolling", "credits"), ("Cinematic", "cinematic"), ("Quote", "quote"), ("Subtitle", "subtitle")] {
        t.find("titles", n);
        t.go(&format!("click title:{id}/row"));
        t.frames(3);
        assert!(t.sh.s.preview.is_some() && t.titles().len() == 1, "{id}: {:?} {:?}", t.sh.s.preview, t.titles());
        let x = t.picture();
        assert!(points(&bare, &x, 8) > 600, "{id}: named, and {} points of it are seen", points(&bare, &x, 8));
    }
    // the playhead goes on while it stays chosen
    t.away();
    t.sh.s.place_playhead(Time::SECOND * 6, false);
    t.frames(4);
    assert_eq!(t.titles().len(), 1, "it is where it is looked at");
    let x = t.picture();
    t.sh.s.sel.clear();
    t.frames(4);
    let bare = t.picture();
    assert!(points(&bare, &x, 8) > 600);
    // the playhead on the last picture of what was placed: the next one would go behind it, and is seen all the same
    let c = t.sh.s.seq().unwrap().video[0].clips[0].id;
    t.sh.s.placed = c;
    t.sh.s.place_playhead(Time::SECOND * 4 - FrameRate::new(25, 1).frame_dur(), false);
    t.frames(4);
    t.find("titles", "Basic");
    t.away();
    t.sh.s.sel.clear();
    t.frames(3);
    let bare = t.picture();
    t.go("click title:basic/row");
    t.frames(3);
    assert_eq!(t.titles().len(), 1);
    let x = t.picture();
    assert!(points(&bare, &x, 8) > 600, "behind what was placed");
    // the project changes while it is looked at: what is shown is not of before
    t.hover("title:basic");
    t.frames(2);
    t.sh.s.app.call(&pn_commands::Ctx::none(), "marker", serde_json::json!({"op": "add", "at": "0f", "name": "x"})).unwrap();
    t.frames(3);
    let p = t.sh.s.app.engine.playback.program().expect("still looked at");
    assert_eq!(p.project.seq(p.seq).unwrap().markers.len(), 1);
}
/// A quarter of a second of rest; a pointer that still moves does not rest; once it plays it goes on in its row.
#[test]
fn it_rests_before_it_moves() {
    let mut t = T::new();
    t.find("titles", "Typewriter");
    t.hover("title:typewriter");
    t.pass(1.0 / 60.0);
    for k in 1..=14 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None, "after {:.3} s", k as f64 / 60.0);
    }
    assert_eq!(t.made(), (0, 0));
    // (0.233 s) it moves on: the rest begins again
    let r = t.row("title:typewriter");
    t.hl.mouse_move(r.x + 220.0, r.cy());
    for _ in 0..14 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None);
    }
    t.pass(1.0 / 60.0);
    t.pass(1.0 / 60.0);
    assert_eq!(t.playing().as_deref(), Some("title:typewriter"));
    for k in 0..30 {
        t.hl.mouse_move(r.x + 100.0 + k as f32 * 4.0, r.cy());
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing().as_deref(), Some("title:typewriter"), "it goes on");
    }
    // before it plays the state at rest is seen: all of it
    t.away();
    t.pass(1.0 / 60.0);
    t.hover("title:typewriter");
    t.pass(1.0 / 60.0);
    assert!((t.tau() - 1.7).abs() < 0.05, "{}", t.tau());
}
/// In the viewer and in the row, at three places of its entrance; what lies under it stands still; it begins again after its pause.
#[test]
fn a_typewriter_types() {
    let mut t = T::new();
    t.away();
    t.frames(3);
    let bare = t.picture();
    t.find("titles", "Typewriter");
    t.play("title:typewriter");
    let o = Obj::Preset("title:typewriter".into());
    let mut now = t.tau();
    let mut seen = vec![];
    let mut rows = vec![];
    for at in [0.15, 0.6, 1.4] {
        let mut n = 0;
        while now < at {
            t.pass(1.0 / 60.0);
            now = t.tau();
            n += 1;
            assert!(n < 300, "the viewer does not come to {at} s of it: {now}");
        }
        assert!((now - at).abs() < 0.1, "{now} for {at}");
        let x = t.picture();
        seen.push(points(&bare, &x, 8));
        // the picture of the row: of this moment, when it is made
        let before = t.made().0;
        let mut n = 0;
        while t.made().0 == before {
            t.pass_made(1.0 / 60.0);
            n += 1;
            assert!(n < 120, "no picture of the row is made");
        }
        let m = &t.sh.s.moving;
        let hang = Instant::now();
        let mut lit = 0;
        while lit == 0 || t.sh.s.app.engine.thumbs.stats().running + t.sh.s.app.engine.thumbs.stats().waiting > 0 {
            if let Some(x) = m.picture(&t.sh.s, &o, true) {
                let v = read(&x);
                lit = v.chunks(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 40).count().max(1);
            }
            assert!(hang.elapsed() < Duration::from_secs(120), "no picture of the row");
            std::thread::sleep(Duration::from_millis(5));
        }
        rows.push(lit);
    }
    assert!(seen[0] > 0 && seen[0] * 3 / 2 < seen[1] && seen[1] * 3 / 2 < seen[2], "letters come one after another in the viewer: {seen:?}");
    assert!(rows[0] < rows[1] && rows[1] < rows[2], "and in the row: {rows:?}");
    // named in the header of the viewer
    assert!(t.hl.dump().contains("Preview Typewriter"), "{}", t.hl.dump());
    // what lies under it is the picture of the playhead
    let p = t.sh.s.app.engine.playback.program().unwrap();
    let q = p.project.seq(p.seq).unwrap();
    assert_eq!(q.video[0].clips, t.sh.s.seq().unwrap().video[0].clips);
    // 1.2 in, 1.0 standing, 0.8 held, and again
    let mut steps = 0;
    while t.tau() > 1.0 {
        t.pass(1.0 / 60.0);
        steps += 1;
        assert!(steps < 300, "it does not begin again");
    }
    assert!(t.tau() < 0.1, "{}", t.tau());
}
/// Leaving the row ends it in the same pass, and nothing of it is kept.
#[test]
fn leaving_ends_it() {
    let mut t = T::new();
    t.find("titles", "Typewriter");
    t.play("title:typewriter");
    for _ in 0..60 {
        t.pass_made(1.0 / 60.0);
    }
    let made = t.made();
    assert!(made.0 > 5 && made.1 > 10, "{made:?}");
    t.away();
    t.pass(1.0 / 60.0);
    assert_eq!(t.playing(), None);
    t.pass(1.0 / 60.0);
    assert!(t.sh.s.preview.is_none() && t.sh.s.app.engine.playback.program().is_none());
    let hang = Instant::now();
    while t.sh.s.moving.left() > 0 {
        t.pass(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(3));
        assert!(hang.elapsed() < Duration::from_secs(120), "the picture of the row is kept");
    }
    for _ in 0..120 {
        t.pass(1.0 / 60.0);
    }
    assert_eq!(t.made(), made, "nothing is made any more");
}
/// Pressed, and the pointer goes away: it stays named and seen, standing.
#[test]
fn what_is_chosen_stands() {
    let mut t = T::new();
    t.find("titles", "Typewriter");
    t.go("click title:typewriter/row");
    t.away();
    t.pass(1.0 / 60.0);
    for _ in 0..60 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None);
    }
    assert_eq!(t.sh.s.preview.as_deref(), Some("Typewriter"));
    assert!((t.tau() - 1.7).abs() < 0.05, "{}", t.tau());
}
/// A press and Esc end it at once. Pressed it stands, ended by Esc it is not seen; when something else was looked at it moves again.
#[test]
fn a_press_and_esc_end_it() {
    let mut t = T::new();
    t.find("titles", "Typewriter");
    t.play("title:typewriter");
    let r = t.row("title:typewriter");
    t.hl.mouse_down(r.x + 200.0, r.cy());
    t.pass(1.0 / 60.0);
    assert_eq!(t.playing(), None, "pressed");
    t.hl.mouse_up(r.x + 200.0, r.cy());
    let made = t.made();
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert_eq!(t.playing(), None, "it stands while the pointer stays");
    }
    assert_eq!(t.made(), made);
    assert!((t.tau() - 1.7).abs() < 0.05, "standing: {}", t.tau());
    t.away();
    t.pass(1.0 / 60.0);
    t.play("title:typewriter");
    // Esc: it is over, and what is selected stays; the next one takes the selection
    let sel = t.sh.s.sel.to_vec();
    assert_eq!(sel.len(), 1);
    t.go("key escape");
    t.pass(1.0 / 60.0);
    assert!(t.playing().is_none() && t.sh.s.preview.is_none(), "{:?}", t.sh.s.preview);
    assert_eq!(t.sh.s.sel.to_vec(), sel);
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
        assert!(t.playing().is_none() && t.sh.s.preview.is_none());
    }
    t.go("key escape");
    t.pass(1.0 / 60.0);
    assert!(t.sh.s.sel.is_empty());
    t.away();
    t.pass(1.0 / 60.0);
    t.play("title:typewriter");
}
/// The keys do the same; a pointer that rests on another row does not count.
#[test]
fn the_keys_do_the_same() {
    let mut t = T::new();
    t.tab("titles");
    t.go("click title:cinematic/row");
    t.pass(1.0 / 60.0);
    t.go("key down");
    t.pass(1.0 / 60.0);
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Preset("title:quote".into())]);
    assert_eq!(t.playing(), None, "the pointer is still on the other one");
    t.pass(0.2);
    assert_eq!(t.playing(), None);
    t.pass(0.06);
    t.pass(1.0 / 60.0);
    assert_eq!(t.playing().as_deref(), Some("title:quote"));
    assert_eq!(t.sh.s.preview.as_deref(), Some("Quote"));
    t.go("key down");
    t.pass(1.0 / 1000.0);
    assert_ne!(t.playing().as_deref(), Some("title:quote"), "the next one rests first");
}
/// While something else moves, or nothing shall: the state at rest, or nothing.
#[test]
fn nothing_moves_where_it_may_not() {
    let mut t = T::new();
    t.find("titles", "Typewriter");
    let still = |t: &mut T, what: &str| {
        let made = t.made();
        t.hover("title:typewriter");
        for _ in 0..40 {
            t.pass(1.0 / 60.0);
            assert_eq!(t.playing(), None, "{what}");
        }
        assert_eq!(t.made(), made, "{what}");
    };
    // reduced motion: standing
    t.sh.s.prefs.reduce_motion = reduced();
    still(&mut t, "reduced motion");
    assert!((t.tau() - 1.7).abs() < 0.05, "the state at rest: {}", t.tau());
    t.sh.s.prefs.reduce_motion = Default::default();
    t.away();
    t.frames(2);
    // playback
    t.sh.s.app.engine.playback.set_loop(true);
    t.sh.s.app.engine.playback.play(1.0);
    still(&mut t, "playback");
    t.sh.s.app.engine.playback.pause();
    t.frames(3);
    // a render
    let d = std::env::temp_dir().join(format!("pounce-hover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let set = pn_engine::export::ExportSettings { kind: pn_engine::export::Kind::ImageSequence, image_format: pn_media::ImageFormat::Png8, width: 320, height: 180, audio: pn_media::AudioCodec::None, ..Default::default() };
    let id = t.sh.s.app.engine.exporter.add(0, &d.join("f.png").to_string_lossy(), set, None).unwrap();
    t.hover("title:typewriter");
    let live = |t: &T| t.sh.s.app.engine.exporter.list().iter().any(|j| j.id == id && j.live() && !j.paused);
    let mut passes = 0;
    while live(&t) {
        t.pass(1.0 / 60.0);
        let playing = t.playing();
        if live(&t) {
            assert_eq!(playing, None, "a render runs");
            passes += 1;
        }
    }
    assert!(passes > 0, "the render was over too soon to look");
    t.pass(1.0 / 60.0);
    t.pass(0.26);
    t.pass(1.0 / 60.0);
    assert_eq!(t.playing().as_deref(), Some("title:typewriter"), "and then it plays");
    let _ = std::fs::remove_dir_all(&d);
    // a drag
    let r = t.row("title:typewriter");
    t.hl.mouse_down(r.x + 200.0, r.cy());
    t.pass(1.0 / 60.0);
    for k in 0..40 {
        t.hl.mouse_move(r.x + 200.0 + k as f32, r.cy() + k as f32 * 0.2);
        t.pass(1.0 / 60.0);
    }
    assert_eq!(t.playing(), None, "a drag is on");
    assert!(t.sh.s.preview.is_none(), "and nothing is previewed: {:?}", t.sh.s.preview);
    t.hl.mouse_move(900.0, 1100.0);
    t.hl.mouse_up(900.0, 1100.0);
    t.frames(3);
}
/// Looking changes nothing: the project, its history, what is selected, where the playhead is.
#[test]
fn looking_changes_nothing() {
    let mut t = T::new();
    t.away();
    t.frames(4);
    let state = |t: &T| {
        let d = &t.sh.s.app.engine.doc;
        (serde_json::to_string(&*d.snapshot()).unwrap(), d.position(), d.revision(), t.sh.s.sel.to_vec(), t.sh.s.f.t, t.sh.s.app.engine.playback.position())
    };
    let before = state(&t);
    for (tab, name, key) in [("titles", "Typewriter", "title:typewriter"), ("titles", "Rolling", "title:credits"), ("generators", "Countdown", "generator:countdown"), ("transitions", "Wipe", "transition:wipe"), ("effects", "Glitch", "fx:glitch")] {
        t.find(tab, name);
        t.hover(key);
        for _ in 0..150 {
            t.pass(1.0 / 60.0);
        }
        t.away();
        t.frames(3);
    }
    assert_eq!(state(&t), before);
    assert!(t.sh.s.preview.is_none() && t.sh.s.app.engine.playback.program().is_none() && t.sh.s.app.engine.playback.peeked().is_none());
}
/// What it costs is counted: no more than thirty pictures a second, one in a pass, whatever the display does, and one picture of a row is kept.
#[test]
fn what_it_costs() {
    for dt in [1.0 / 24.0, 1.0 / 60.0, 1.0 / 120.0] {
        for (tab, name, key) in [("titles", "Typewriter", "title:typewriter"), ("generators", "Countdown", "generator:countdown"), ("transitions", "Wipe", "transition:wipe")] {
            let mut t = T::new();
            t.find(tab, name);
            t.play(key);
            // (let the still pictures of the rows come first)
            t.pass_made(1.0 / 1000.0);
            t.pass_made(1.0 / 1000.0);
            let kept = t.sh.s.app.engine.thumbs.stats().ready;
            let first = t.made();
            t.picture();
            let serial = t.sh.s.app.engine.playback.current().map_or(0, |c| c.serial);
            let n = (4.0 / dt) as usize;
            let mut last = first;
            for _ in 0..n {
                t.pass_made(dt);
                let m = t.made();
                assert!(m.0 - last.0 + m.1 - last.1 <= 1, "{key} {dt}: {last:?} {m:?}: more than one in a pass");
                last = m;
            }
            let all = last.0 - first.0 + last.1 - first.1;
            assert!(all <= 4 * 30 + 1, "{key} at {:.0} passes a second: {all} pictures in 4 s", 1.0 / dt);
            assert!(last.1 - first.1 >= 20 && last.0 - first.0 >= 8, "{key} {dt}: it moves: {:?}", (last.0 - first.0, last.1 - first.1));
            // the player has drawn no more than was asked of it
            t.picture();
            let drawn = t.sh.s.app.engine.playback.current().map_or(0, |c| c.serial) - serial;
            assert!(drawn <= last.1 - first.1 + 2, "{key} {dt}: {drawn} drawn for {}", last.1 - first.1);
            assert!(t.sh.s.app.engine.thumbs.stats().ready <= kept + 1, "{key}: {} pictures kept, {kept} before", t.sh.s.app.engine.thumbs.stats().ready);
        }
    }
}
/// The others with the same means: a generator that moves, a transition on its cut; what does not move stands.
#[test]
fn generators_and_transitions() {
    let mut t = T::new();
    t.find("generators", "Countdown");
    t.play("generator:countdown");
    let start = |t: &T| {
        let p = t.sh.s.app.engine.playback.program().unwrap();
        let q = p.project.seq(p.seq).unwrap();
        q.video.iter().flat_map(|k| k.clips.iter()).find(|c| c.generator == "countdown").map(|c| (t.sh.s.f.t - c.start).secs()).unwrap()
    };
    let a = start(&t);
    for _ in 0..60 {
        t.pass(1.0 / 60.0);
    }
    assert!((start(&t) - a - 1.0).abs() < 0.12, "at its real speed: {a} {}", start(&t));
    t.find("generators", "Checkerboard");
    t.hover("generator:checkerboard");
    for _ in 0..40 {
        t.pass(1.0 / 60.0);
    }
    assert_eq!(t.playing(), None, "it does not move");
    assert_eq!(t.sh.s.preview.as_deref(), Some("Checkerboard"));
    // on the cut at four seconds, half before and half behind it
    t.find("transitions", "Wipe");
    t.play("transition:wipe");
    let mut at: Vec<f64> = vec![];
    for _ in 0..110 {
        t.pass(1.0 / 60.0);
        at.push(t.sh.s.app.engine.playback.peeked().expect("the cut is looked at").secs());
    }
    let (lo, hi) = at.iter().fold((9.0f64, 0.0f64), |m, x| (m.0.min(*x), m.1.max(*x)));
    assert!((lo - 3.5).abs() < 0.1 && (hi - 4.5).abs() < 0.1, "{lo} {hi}");
    assert!(at.windows(2).filter(|w| w[1] < w[0]).count() == 1, "once through, held, and again");
    t.away();
    t.pass(1.0 / 60.0);
    assert!(t.sh.s.app.engine.playback.peeked().is_none());
}
