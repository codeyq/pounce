//! edit-gapless: a timeline whose first video track is a primary storyline without gaps, and whose other clips are connected to it. Every edit
//! of a timeline of tracks keeps its meaning there or says why it cannot; each is one step of undo; switching the mode loses nothing.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// The primary storyline: (start, end) in frames of each clip, in order.
fn primary(k: &Kit) -> Vec<(i64, i64)> {
    k.seq().video[0].clips.iter().map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.end()))).collect()
}
fn no_gaps(k: &Kit) {
    let mut t = 0;
    for (a, b) in primary(k) {
        assert_eq!(a, t, "a gap in the primary storyline: {:?}", primary(k));
        t = b;
    }
}
/// Where a connection puts its clip: the content of its anchor and its own keep their distance.
fn hangs(k: &Kit, id: Id) -> (Id, i64) {
    let s = k.seq();
    let c = s.clip(id).unwrap();
    let a = s.video[0].clips.iter().find(|a| a.id == c.connected.to).unwrap_or_else(|| panic!("clip:{id} hangs on nothing: {:?}", c.connected));
    // the distance between where their contents begin
    let d = (c.start - c.key_origin) - (a.start - a.key_origin);
    assert_eq!(d, c.connected.at, "clip:{id} is not where its connection says");
    (a.id, R.to_frame_round(c.start - a.start))
}
fn id(v: &Value) -> Id {
    pn_commands::id_of(v).unwrap()
}
/// A gapless kit: the gap of V1 closed, then the mode; a picture on V2 over the middle of b, another over a.
fn gapless() -> (Kit, Id, Id) {
    let k = kit();
    let e = k.no("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
    assert!(e.contains("gap") && e.contains("close_all_gaps"), "{e}");
    k.once("edit", json!({"op": "close_all_gaps", "track": "V1"}));
    let before = k.seq();
    k.once("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
    // nothing moved
    let spans = |s: &Sequence| s.tracks().flat_map(|t| t.clips.iter().map(|c| (c.id, c.start, c.dur))).collect::<Vec<_>>();
    assert_eq!(spans(&k.seq()), spans(&before));
    assert_eq!(k.call("timeline", json!({"op": "settings"}))["settings"]["mode"], "gapless");
    let x = k.once("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 0, "out": 0.8, "audio": false}, "mode": "on_top", "at": "60f"}));
    let y = k.once("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 2, "out": 2.4, "audio": false}, "mode": "on_top", "at": "10f"}));
    let (x, y) = (id(&x["video"][0]), id(&y["video"][0]));
    assert_eq!(hangs(&k, x), (k.v[1], 10), "connected to b where it was placed");
    assert_eq!(hangs(&k, y), (k.v[0], 10));
    (k, x, y)
}
#[test]
fn what_follows_its_anchor() {
    let (k, x, y) = gapless();
    // a ripple of a: b moves, and what hangs on it
    k.once("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": "tail", "delta": "-10f"}));
    no_gaps(&k);
    assert_eq!(k.at(k.v[1]), (40, 90));
    assert_eq!(hangs(&k, x), (k.v[1], 10));
    assert_eq!(hangs(&k, y), (k.v[0], 10));
    // resize on the primary storyline ripples: there is no gap to leave
    k.once("trim", json!({"op": "resize", "clip": c(k.v[0]), "edge": "tail", "delta": "6f"}));
    no_gaps(&k);
    assert_eq!(k.at(k.v[1]), (46, 96));
    assert_eq!(hangs(&k, x), (k.v[1], 10));
    // a head trim of the anchor: what hangs on it stays with its content, which comes 4 frames earlier
    let was = k.clip(x).start;
    k.once("trim", json!({"op": "ripple", "clip": c(k.v[1]), "edge": "head", "delta": "4f"}));
    no_gaps(&k);
    assert_eq!(k.clip(x).start, was - f(4), "x stays with the content of b, whose head was trimmed");
    // a cut of the anchor: what hangs on the part behind it goes with that part
    k.once("edit", json!({"op": "split", "at": "50f", "tracks": ["V1", "A1"]}));
    let s = k.seq();
    let right = s.video[0].clips.iter().find(|c| c.start == f(50)).unwrap().id;
    let (to, _) = hangs(&k, x);
    assert_eq!(to, right, "x begins over the part behind the cut");
    k.once("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": "tail", "delta": "-6f"}));
    no_gaps(&k);
    assert_eq!(hangs(&k, x), (right, 2));
}
#[test]
fn deleting_closes_and_lifting_is_refused() {
    let (k, x, y) = gapless();
    let e = k.no("edit", json!({"op": "lift", "from": "10f", "to": "20f"}));
    assert!(e.contains("gapless") && e.contains("extract"), "{e}");
    let e = k.no("edit", json!({"op": "insert_gap", "at": "10f", "dur": "10f"}));
    assert!(e.contains("no gaps"), "{e}");
    // a lift of V2 alone leaves its gap there
    k.once("edit", json!({"op": "lift", "from": "10f", "to": "12f", "tracks": ["V2"]}));
    k.undo();
    // a delete of b closes its time; what hung on b stays where it was, hung on what is under it now
    let at = k.clip(x).start;
    k.once("edit", json!({"op": "delete", "clips": [c(k.v[1])]}));
    no_gaps(&k);
    assert_eq!(primary(&k), vec![(0, 50), (50, 100)]);
    assert_eq!(k.clip(x).start, at);
    assert_eq!(hangs(&k, x).0, k.v[2]);
    assert_eq!(hangs(&k, y), (k.v[0], 10));
    // an overwrite beyond the end goes on where the storyline ends
    k.once("place", json!({"source": {"media": format!("media:{}", k.m[0]), "in": 0, "out": 1}, "mode": "overwrite", "at": "300f", "track": "V1"}));
    no_gaps(&k);
    assert_eq!(primary(&k).last(), Some(&(100, 125)));
}
#[test]
fn what_is_moved_is_connected_where_it_lies_and_nothing_covers_another() {
    let (k, x, _y) = gapless();
    k.once("edit", json!({"op": "move", "clips": [c(x)], "dt": "-30f"}));
    assert_eq!(hangs(&k, x), (k.v[0], 30), "moved by hand: connected where it lies now");
    // z on V2 begins where x ends, hung on b; b moves up under x: z would cover x
    let z = k.once("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 4, "out": 5, "audio": false}, "mode": "on_top", "at": "50f"}));
    let z = id(&z["video"][0]);
    assert_eq!(hangs(&k, z), (k.v[1], 0));
    k.once("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": "tail", "delta": "-15f"}));
    no_gaps(&k);
    assert_eq!(hangs(&k, z), (k.v[1], 0), "z went with b");
    let s = k.seq();
    let (tr, _, _) = s.find(z).unwrap();
    assert_ne!(tr.id, s.video[1].id, "z left V2, where x is");
    for t in s.video.iter().chain(&s.audio) {
        for w in t.clips.windows(2) {
            assert!(w[0].end() <= w[1].start, "{} covers {} on {}", w[0].name, w[1].name, s.track_label(t.id));
        }
    }
}
#[test]
fn switching_the_mode_loses_nothing() {
    let (k, x, y) = gapless();
    let on = k.app.project();
    k.once("timeline", json!({"op": "settings", "values": {"mode": "tracks"}}));
    let off = k.seq();
    assert!(!off.gapless);
    // nothing moved, every connection is kept
    for t in off.tracks() {
        for c in &t.clips {
            assert!(**on.seq(k.s).unwrap().clip(c.id).unwrap() == **c, "{} changed", c.name);
        }
    }
    // in tracks, a delete leaves its gap and nothing follows
    k.once("edit", json!({"op": "delete", "clips": [c(k.v[0])]}));
    assert_eq!(primary(&k)[0], (50, 100));
    k.undo();
    k.once("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
    assert!(*k.app.project().seq(k.s).unwrap().clone() == **on.seq(k.s).unwrap(), "on, off and on again is as it was");
    let _ = (x, y);
    // connect names another anchor; the place stays
    let at = k.clip(x).start;
    let o = k.once("edit", json!({"op": "connect", "clips": [c(x)], "clip": c(k.v[0])}));
    assert_eq!(o["connected"][0]["to"], c(k.v[0]));
    assert_eq!(k.clip(x).start, at);
    k.once("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": "tail", "delta": "-5f"}));
    assert_eq!(k.clip(x).start, at, "x hangs on a now, which did not move");
    let e = k.no("edit", json!({"op": "connect", "clips": [c(k.v[1])]}));
    assert!(e.contains("primary storyline"), "{e}");
}
/// The track of a clip.
fn on(k: &Kit, id: Id) -> String {
    let s = k.seq();
    let t = s.find(id).expect("the clip is gone").0.id;
    s.track_label(t)
}
/// Two connected clips meet: the one that moved goes to another track, the one that lay there stays.
#[test]
fn of_two_that_meet_the_one_that_moved_goes() {
    let (k, x, _y) = gapless();
    k.once("edit", json!({"op": "move", "clips": [c(x)], "dt": "-30f"}));
    let z = k.once("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 4, "out": 5, "audio": false}, "mode": "on_top", "at": "50f"}));
    let z = id(&z["video"][0]);
    let (was, home) = (k.at(x), on(&k, x));
    assert_eq!(on(&k, z), home, "they begin on one track");
    k.once("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": "tail", "delta": "-15f"}));
    assert_eq!((k.at(x), on(&k, x)), (was, home.clone()), "x stays, as it lay there");
    assert_eq!(k.at(z).0, 35);
    assert_ne!(on(&k, z), home);
    // and one that is put over another by hand lies beside it: nothing is covered
    let dur = k.clip(x).dur;
    k.once("edit", json!({"op": "move", "clips": [c(z)], "dt": "-5f", "dtrack": -1}));
    assert_eq!((k.at(x), k.clip(x).dur, k.at(z).0), (was, dur, 30));
    assert_ne!(on(&k, z), on(&k, x));
}
/// What lies behind the end of the film hangs on its last clip; captions, clips of the storyline and clips on locked tracks hang on nothing that is chosen for them.
#[test]
fn what_can_be_connected() {
    let (k, x, _y) = gapless();
    let z = k.once("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 4, "out": 5, "audio": false}, "mode": "on_top", "at": "170f"}));
    let z = id(&z["video"][0]);
    assert_eq!(hangs(&k, z), (k.v[2], 70), "behind the end: on the last clip");
    k.once("edit", json!({"op": "delete", "clips": [c(k.v[0])]}));
    assert_eq!(hangs(&k, z), (k.v[2], 70));
    k.undo();
    let o = k.call("subtitle", json!({"op": "add", "text": "said", "at": "60f", "duration": "20f"}));
    let s = k.seq().subs[0].clips[0].id;
    let e = k.no("edit", json!({"op": "connect", "clips": [c(s)]}));
    assert!(e.contains("subtitle"), "{e} {o}");
    k.call("track", json!({"op": "set", "track": on(&k, x), "values": {"locked": true}}));
    let e = k.no("edit", json!({"op": "connect", "clips": [c(x)], "clip": c(k.v[0])}));
    assert!(e.contains("locked"), "{e}");
}
/// A connected clip on a locked track stays where it is, and the answer names the track; the film goes on. What belongs to a picture that would move stops the edit.
#[test]
fn locked_tracks_stay_and_are_named() {
    let (k, x, _y) = gapless();
    let (at, home) = (k.at(x), on(&k, x));
    k.call("track", json!({"op": "set", "track": home, "values": {"locked": true}}));
    for v in [json!({"op": "delete", "clips": [c(k.v[0])]}), json!({"op": "ripple_delete", "clips": [c(k.v[0])]})] {
        let o = k.once("edit", v);
        no_gaps(&k);
        assert_eq!((primary(&k).len(), k.at(x)), (2, at));
        assert!(o["ripple"]["stayed"].as_array().is_some_and(|t| t.contains(&json!(home))), "{o}");
        k.undo();
    }
    // unlocked again it hangs on what lies under it
    k.once("edit", json!({"op": "delete", "clips": [c(k.v[0])]}));
    k.call("track", json!({"op": "set", "track": home, "values": {"locked": false}}));
    k.once("trim", json!({"op": "ripple", "clip": c(k.v[1]), "edge": "tail", "delta": "-5f"}));
    assert_eq!(hangs(&k, x).0, k.v[2], "{:?}", primary(&k));
    k.call("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    let e = k.no("edit", json!({"op": "delete", "clips": [c(k.v[1])], "linked": false}));
    assert!(e.contains("A1"), "{e}");
}
/// Clips that are pulled along the storyline change their order; nothing of it is covered, and where a clip would lie where it lay nothing changes.
#[test]
fn pulled_along_the_storyline() {
    let (k, x, y) = gapless();
    let order = |k: &Kit| k.seq().video[0].clips.iter().map(|c| c.id).collect::<Vec<_>>();
    let [a, b, d] = k.v;
    for dt in [10, -10, 24, -24] {
        let before = k.app.project();
        k.call("edit", json!({"op": "move", "clips": [c(b)], "dt": format!("{dt}f")}));
        assert!(*k.app.project().seq(k.s).unwrap() == *before.seq(k.s).unwrap(), "{dt}");
    }
    let total = primary(&k).last().unwrap().1;
    for (dt, want) in [(60, [a, d, b]), (-40, [b, a, d]), (900, [a, d, b])] {
        k.once("edit", json!({"op": "move", "clips": [c(b)], "dt": format!("{dt}f")}));
        no_gaps(&k);
        assert_eq!((order(&k), primary(&k).last().unwrap().1), (want.to_vec(), total), "by {dt}");
        // its sound and what hangs on each of them go along
        assert_eq!((k.clip(b).start, hangs(&k, x), hangs(&k, y)), (k.clip(k.a[1]).start, (b, 10), (a, 10)), "by {dt}");
        k.undo();
    }
    // from another track onto the storyline it goes between two clips
    let o = k.once("edit", json!({"op": "move", "clips": [c(x)], "dt": "45f", "dtrack": -1}));
    no_gaps(&k);
    assert_eq!((order(&k), primary(&k).last().unwrap().1), (vec![a, b, x, d], total + 20), "{o}");
    k.undo();
    // the storyline stays the first track
    let e = k.no("track", json!({"op": "move", "track": "V1", "index": 1}));
    assert!(e.contains("primary storyline"), "{e}");
}
/// What lies over a clip stays where it is when that is slipped, and a connected clip when it is slipped itself.
#[test]
fn a_slip_moves_nothing() {
    let (k, x, y) = gapless();
    let was = (k.at(x), k.at(y));
    for (who, d) in [(k.v[1], 5), (k.v[1], -5), (x, 7)] {
        k.once("trim", json!({"op": "slip", "clip": c(who), "delta": format!("{d}f")}));
        assert_eq!((k.at(x), k.at(y)), was, "{who} by {d}");
        hangs(&k, x);
    }
}
/// An edit of several steps is one: the storyline has no gaps when it is done, not after each of them. (A clip that is taken out and another one put in its place leaves
/// what lies behind it where it is.)
#[test]
fn an_edit_of_several_steps() {
    use pn_model::edit as ed;
    let (k, x, _y) = gapless();
    let (d, at) = (k.at(k.v[2]), k.at(x));
    let a = pn_commands::Args::new(json!({})).unwrap();
    let src = ed::SourceSpec { media: k.m[1], src_in: Some(f(100)), src_out: Some(f(150)), ..Default::default() };
    let go = |p: &mut Project| {
        ed::remove_clips(p, k.s, &[k.v[1]], false, true)?;
        ed::place(p, k.s, &src, ed::PlaceMode::Overwrite, f(50), None, None, None)
    };
    k.app.mutate(&a, "Another one", go).unwrap();
    no_gaps(&k);
    assert_eq!((primary(&k), k.at(k.v[2]), k.at(x)), (vec![(0, 50), (50, 100), (100, 150)], d, at));
}
/// Sound of a picture that another clip is put into is cut where the picture is, also where a timeline of tracks has no room for its parts: each goes with its own picture.
#[test]
fn sound_is_cut_where_its_pictures_part() {
    let k = kit();
    k.call("edit", json!({"op": "close_all_gaps", "track": "V1"}));
    k.call("edit", json!({"op": "unlink", "clips": [c(k.v[1])]}));
    k.call("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
    // b alone into the middle of c; its sound is linked to nothing, and stands in the way of that of c until it follows b
    k.once("edit", json!({"op": "move", "clips": [c(k.v[1])], "dt": "25f", "mode": "insert"}));
    no_gaps(&k);
    assert_eq!(primary(&k), vec![(0, 50), (50, 75), (75, 125), (125, 150)]);
    let s = k.seq();
    for v in s.video[0].clips.iter().filter(|v| v.link != 0) {
        let sound: Vec<_> = s.audio.iter().flat_map(|t| &t.clips).filter(|a| a.link == v.link).collect();
        assert_eq!(sound.iter().map(|a| (a.start, a.dur, a.src_in)).collect::<Vec<_>>(), [(v.start, v.dur, v.src_in)], "{}", v.name);
    }
    assert_eq!(k.at(k.a[1]), (75, 125), "the sound of b lies under b");
}
/// What lies behind the end of the film stays there when the last clip goes elsewhere, and comes nearer when the film gets shorter. Linked clips that lie apart go each with
/// what is under them.
#[test]
fn behind_the_end_and_apart() {
    let (k, x, _y) = gapless();
    let new = |at: &str| id(&k.once("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 4, "out": 5, "audio": false}, "mode": "on_top", "at": at}))["video"][0]);
    let z = new("170f");
    k.once("edit", json!({"op": "move", "clips": [c(k.v[2])], "dt": "-100f"}));
    assert_eq!((k.at(k.v[2]).0, k.at(z).0), (0, 170));
    k.undo();
    k.once("edit", json!({"op": "ripple_delete", "clips": [c(k.v[2])]}));
    assert_eq!(k.at(z).0, 120);
    k.undo();
    // x lies over b at 60, w over c at 110, linked to each other: time goes between them
    let w = new("110f");
    k.call("edit", json!({"op": "link", "clips": [c(x), c(w)]}));
    k.once("edit", json!({"op": "extract", "from": "85f", "to": "95f", "tracks": ["V1", "A1"]}));
    assert_eq!((k.at(x).0, k.at(w).0), (60, 100));
}
