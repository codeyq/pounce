//! V-6, N2: what a track ducks under is a track, not a place: after every change of the tracks it is the same one, or it is gone and is said so. Files
//! of earlier minor versions counted the tracks.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use serde_json::{Value, json};

fn kit() -> (Rig, Id, Id, Id) {
    let mut g = Rig::new(R24);
    let s = g.s;
    add_track(&mut g.p, s, TrackKind::Audio, None, "").unwrap();
    for (t, at) in [("A1", 0), ("A2", 10), ("A3", 0)] {
        g.put_a(at, 0, 100, t);
    }
    let (cam, voice, music) = (g.tid("A1"), g.tid("A2"), g.tid("A3"));
    let t = g.tm("A3");
    t.audio.set_f(schemas::track_audio(), "duck_on", 1.0).unwrap();
    duck::set_source(&mut t.audio, Some(voice));
    (g, cam, voice, music)
}
fn listens(g: &Rig, t: Id) -> Option<Id> {
    let s = g.seq();
    duck::place(s, s.track(t).unwrap()).map(|i| s.audio[i].id)
}
#[test]
fn it_is_the_same_track_wherever_it_lies() {
    let (mut g, cam, voice, music) = kit();
    let s = g.s;
    assert_eq!(listens(&g, music), Some(voice));
    move_track(&mut g.p, s, voice, 0).unwrap();
    assert_eq!(listens(&g, music), Some(voice));
    add_track(&mut g.p, s, TrackKind::Audio, Some(0), "").unwrap();
    assert_eq!(listens(&g, music), Some(voice));
    move_track(&mut g.p, s, music, 0).unwrap();
    assert_eq!(listens(&g, music), Some(voice));
    remove_track(&mut g.p, s, cam).unwrap();
    assert_eq!((listens(&g, music), duck::fault(g.seq(), g.seq().track(music).unwrap())), (Some(voice), None));
    // gone: it ducks nothing, and does not listen to the one that comes into its place
    let before = g.p.clone();
    remove_track(&mut g.p, s, voice).unwrap();
    assert_eq!((listens(&g, music), duck::fault(g.seq(), g.seq().track(music).unwrap())), (None, Some(duck::Why::Gone(voice))));
    add_track(&mut g.p, s, TrackKind::Audio, Some(1), "").unwrap();
    assert_eq!(listens(&g, music), None);
    g.p = before;
    assert_eq!(listens(&g, music), Some(voice));
    // muted, itself, none, and a picture's track
    g.p.track_mut(s, voice).unwrap().muted = true;
    assert_eq!(duck::fault(g.seq(), g.seq().track(music).unwrap()), Some(duck::Why::Muted(voice)));
    for (of, why) in [(Some(music), Some(duck::Why::Itself)), (None, Some(duck::Why::None)), (Some(g.tid("V1")), Some(duck::Why::Gone(g.tid("V1"))))] {
        duck::set_source(&mut g.p.track_mut(s, music).unwrap().audio, of);
        assert_eq!((duck::fault(g.seq(), g.seq().track(music).unwrap()), listens(&g, music)), (why, None));
    }
    // what is off has no fault
    g.p.track_mut(s, music).unwrap().audio.set_f(schemas::track_audio(), "duck_on", 0.0).unwrap();
    assert_eq!(duck::fault(g.seq(), g.seq().track(music).unwrap()), None);
}
#[test]
fn copies_listen_to_copies() {
    let (mut g, _, voice, _) = kit();
    let s = g.s;
    let t = duplicate_sequence(&mut g.p, s, "").unwrap();
    let q = g.p.seq(t).unwrap();
    let place = duck::place(q, &q.audio[2]);
    assert_eq!((place, q.audio[1].id != voice), (Some(1), true), "the copy listens to its own voice");
    g.ok();
}
/// The project as a file of minor version 2 wrote it.
fn old(g: &Rig, set: &dyn Fn(&mut Value)) -> String {
    let mut v = serialize::project_value(&g.p).unwrap();
    v["minor"] = json!(2);
    set(&mut v);
    serde_json::to_string(&v).unwrap()
}
#[test]
fn files_of_earlier_versions_counted() {
    let (mut g, cam, voice, music) = kit();
    let s = g.s;
    g.p.track_mut(s, music).unwrap().audio.reset("duck_source");
    let at = format!("/sequences/{s}/audio/2/audio");
    let sound = |v: &mut Value| -> Value { v.pointer(&at).unwrap_or_else(|| panic!("{v:#}")).clone() };
    let mut v = serialize::project_value(&g.p).unwrap();
    assert!(sound(&mut v).to_string().contains("duck_on"), "{}", sound(&mut v));
    for (n, want, why) in [(Some(1.0), Some(voice), None), (Some(0.0), Some(cam), None), (None, Some(cam), None), (Some(2.0), None, Some(duck::Why::Itself)), (Some(7.0), None, Some(duck::Why::None))] {
        let text = old(&g, &|v| {
            if let Some(n) = n {
                v.pointer_mut(&at).unwrap()["duck_source"] = json!(n);
            }
        });
        let p = serialize::project_from_str(&text, None).unwrap();
        assert_eq!((p.minor, p.foreign.repairs().len()), (FORMAT_MINOR, 0), "{n:?}: {:?}", p.foreign.repairs());
        let h = Rig { p, s, m: g.m, r: R24 };
        assert_eq!((listens(&h, music), duck::fault(h.seq(), h.seq().track(music).unwrap())), (want, why), "{n:?}");
        // and again, as it is written now
        let again = serialize::project_from_str(&serde_json::to_string(&serialize::project_value(&h.p).unwrap()).unwrap(), None).unwrap();
        assert!(again.sequences == h.p.sequences && again.minor == FORMAT_MINOR);
    }
    // the same word in a file of this version is damage, and is said
    let mut v = serialize::project_value(&g.p).unwrap();
    v.pointer_mut(&at).unwrap()["duck_source"] = json!(1.0);
    let p = serialize::project_from_str(&v.to_string(), None).unwrap();
    assert!(!p.foreign.repairs().is_empty());
    // a track that has nothing to do with ducking stays as it was
    let text = old(&g, &|_| ());
    let p = serialize::project_from_str(&text, None).unwrap();
    assert!(p.seq(s).unwrap().audio[0].audio.is_empty());
}
/// What a gate and a compressor listen to is a track like that of ducking: the same one after every change, its copy in a copy, gone when it is
/// gone. No key and its own track are its own sound.
#[test]
fn keys_of_gates_and_compressors_are_tracks() {
    let (mut g, cam, voice, music) = kit();
    let s = g.s;
    let ear = |g: &Rig, t: Id, k: &str| {
        let q = g.seq();
        match duck::ear(q, t, &q.track(t).unwrap().audio, k) {
            duck::Ear::Track(i) => Some(q.audio[i].id),
            duck::Ear::Own => Some(t),
            duck::Ear::Gone(_) => None,
        }
    };
    let sc = schemas::track_audio();
    for (k, on) in [(duck::GATE_KEY, "gate_on"), (duck::COMP_KEY, "comp_on")] {
        assert_eq!(ear(&g, music, k), Some(music));
        duck::set_named(&mut g.tm("A3").audio, k, Some(voice));
        // off: it is remembered, and nothing listens
        assert!(!duck::ears(music, &g.seq().track(music).unwrap().audio).iter().any(|x| x.0 == k));
        g.tm("A3").audio.set_f(sc, on, 1.0).unwrap();
        assert_eq!(ear(&g, music, k), Some(voice));
    }
    let faults = |g: &Rig| duck::key_faults(g.seq(), music, &g.seq().track(music).unwrap().audio);
    assert!(faults(&g).is_empty());
    let keep = g.p.clone();
    move_track(&mut g.p, s, voice, 0).unwrap();
    add_track(&mut g.p, s, TrackKind::Audio, Some(0), "").unwrap();
    remove_track(&mut g.p, s, cam).unwrap();
    for k in [duck::GATE_KEY, duck::COMP_KEY] {
        assert_eq!(ear(&g, music, k), Some(voice));
    }
    g.p.track_mut(s, voice).unwrap().muted = true;
    assert_eq!(faults(&g), [(duck::GATE_KEY, duck::Why::Muted(voice)), (duck::COMP_KEY, duck::Why::Muted(voice))]);
    remove_track(&mut g.p, s, voice).unwrap();
    assert_eq!(faults(&g), [(duck::GATE_KEY, duck::Why::Gone(voice)), (duck::COMP_KEY, duck::Why::Gone(voice))]);
    assert_eq!((ear(&g, music, duck::GATE_KEY), ear(&g, music, duck::COMP_KEY)), (None, None));
    // its own track, however it came there, is its own sound
    duck::set_named(&mut g.p.track_mut(s, music).unwrap().audio, duck::GATE_KEY, Some(music));
    assert_eq!((ear(&g, music, duck::GATE_KEY), faults(&g).len()), (Some(music), 1));
    // a copy listens to copies, whatever it was listening to
    g.p = keep;
    let t = duplicate_sequence(&mut g.p, s, "").unwrap();
    let q = g.p.seq(t).unwrap();
    for k in [duck::GATE_KEY, duck::COMP_KEY] {
        assert_eq!(duck::ear(q, q.audio[2].id, &q.audio[2].audio, k), duck::Ear::Track(1), "{k}");
        assert_ne!(duck::named(&q.audio[2].audio, k), Some(voice));
    }
    // and is written and read
    let again = serialize::project_from_str(&serde_json::to_string(&serialize::project_value(&g.p).unwrap()).unwrap(), None).unwrap();
    assert!(again.sequences == g.p.sequences);
    g.ok();
}
