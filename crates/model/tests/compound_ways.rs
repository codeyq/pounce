//! Compound clips on a mixer with buses, sends and groups: the sound goes the way it went, and what a bus ducks under is the same track in copies.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::mixing::{Bus, Feed, SendTo, Vca};
use pn_model::*;
use std::sync::Arc;

/// Two tracks with a clip each, the first one with settings of its own; a bus, a second bus and a group.
fn kit() -> (Rig, [Id; 2], [Id; 3]) {
    let mut g = Rig::new(R24);
    g.put_a(0, 0, 100, "A1");
    g.put_a(0, 100, 200, "A2");
    let ids = [g.p.new_id(), g.p.new_id(), g.p.new_id()];
    let s = g.s;
    let q = g.p.seq_mut(s).unwrap();
    q.buses = ids[..2].iter().map(|id| Arc::new(Bus { id: *id, name: format!("B{id}"), ..Default::default() })).collect();
    q.vcas = vec![Vca { id: ids[2], name: "all".into(), ..Default::default() }];
    g.tm("A1").audio.set_f(schemas::track_audio(), "volume", -6.0).unwrap();
    let clips = [g.track("A1").clips[0].id, g.track("A2").clips[0].id];
    (g, clips, ids)
}
fn feed(g: &mut Rig, track: &str, out: Id, vca: Id, send: Option<Id>, pre: f32) {
    let id = g.p.new_id();
    let mut x = SendTo { id, bus: send.unwrap_or(0), ..Default::default() };
    x.params.set_f(schemas::send(), "pre", pre).unwrap();
    g.tm(track).feed = Feed { out, vca, sends: send.map(|_| x).into_iter().collect(), ..Default::default() };
}
/// The track that the sound of a compound clip is on.
fn home(g: &Rig, clip: Id) -> Track {
    Track::clone(g.seq().audio.iter().find(|t| t.clips.iter().any(|c| c.id == clip)).unwrap())
}

#[test]
fn the_way_stays_outside() {
    let (mut g, clips, [bus, other, group]) = kit();
    let s = g.s;
    for t in ["A1", "A2"] {
        feed(&mut g, t, bus, group, Some(other), 0.0);
    }
    g.tm("A1").feed.format = pn_model::mixing::ChannelFormat::Mono;
    let was = g.track("A1").feed.clone();
    let n = make_compound_with(&mut g.p, s, &clips, "both", false).unwrap();
    let t = home(&g, n.audio);
    assert!(t.feed.same_way(&was) && t.feed.format == Default::default(), "{:?}", t.feed);
    assert!(t.audio.is_empty(), "the settings went inside");
    let inner = g.p.seq(n.timeline).unwrap();
    assert!(inner.audio.iter().all(|t| t.feed.straight()) && inner.buses.is_empty());
    assert_eq!(inner.audio[0].feed.format, pn_model::mixing::ChannelFormat::Mono);
    // no send has the id of another
    let mut ids: Vec<Id> = g.seq().audio.iter().flat_map(|t| &t.feed.sends).map(|x| x.id).collect();
    let all = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all);
    assert_eq!(validate::validate(&g.p), Vec::<String>::new());
    // and back: each clip on its way, with its settings
    decompose(&mut g.p, s, n.audio).unwrap();
    let used: Vec<&TrackRef> = g.seq().audio.iter().filter(|t| !t.clips.is_empty()).collect();
    assert!(used.len() == 2 && used.iter().all(|t| t.feed.same_way(&was)), "{used:?}");
    let set = |t: &Track| (t.audio.float(schemas::track_audio(), "volume", Time::ZERO), t.feed.format);
    let mut v: Vec<_> = used.iter().map(|t| set(t)).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(v, [(-6.0, pn_model::mixing::ChannelFormat::Mono), (0.0, Default::default())]);
    assert_eq!(validate::validate(&g.p), Vec::<String>::new());
}
#[test]
fn ways_that_differ_are_said() {
    let (mut g, clips, [bus, other, _]) = kit();
    let s = g.s;
    feed(&mut g, "A1", bus, 0, None, 0.0);
    let e = format!("{:#}", make_compound(&mut g.p, s, &clips, "x").unwrap_err());
    assert!(e.contains("go different ways"), "{e}");
    let n = make_compound_with(&mut g.p.clone(), s, &clips, "x", true).unwrap();
    assert!(n.differs.iter().any(|w| w.contains("go different ways")), "{:?}", n.differs);
    // one track alone keeps all of its own
    let one = make_compound_with(&mut g.p.clone(), s, &clips[..1], "x", false).unwrap();
    assert!(one.differs.is_empty(), "{:?}", one.differs);
    // before the fader: what is inside of the compound clip is not there any more
    for t in ["A1", "A2"] {
        feed(&mut g, t, bus, 0, Some(other), 1.0);
    }
    let e = format!("{:#}", make_compound(&mut g.p, s, &clips, "x").unwrap_err());
    assert!(e.contains("before its fader"), "{e}");
}
#[test]
fn a_bus_listens_to_the_same_track() {
    let (mut g, clips, [bus, _, _]) = kit();
    let s = g.s;
    let voice = g.tid("A1");
    {
        let b = g.p.seq_mut(s).unwrap().bus_mut(bus).unwrap();
        b.audio.set_f(schemas::track_audio(), "duck_on", 1.0).unwrap();
        duck::set_source(&mut b.audio, Some(voice));
    }
    let e = format!("{:#}", make_compound(&mut g.p.clone(), s, &clips, "x").unwrap_err());
    assert!(e.contains("ducks under A1, whose sound goes inside"), "{e}");
    // in a copy it is the copy
    let two = duplicate_sequence(&mut g.p, s, "two").unwrap();
    let q = g.p.seq(two).unwrap();
    assert_eq!(duck::source(&q.buses[0].audio), Some(q.audio[0].id));
    assert!(q.audio[0].id != voice && duck::place_of_bus(q, &q.buses[0]) == Some(0));
    // gone with the track, and said
    remove_track(&mut g.p, s, voice).unwrap();
    let q = g.seq();
    assert_eq!((duck::place_of_bus(q, &q.buses[0]), duck::fault_of(q, bus, &q.buses[0].audio)), (None, Some(duck::Why::Gone(voice))));
    // a file that counted the tracks
    let mut v = serde_json::to_value(&g.p).unwrap();
    v["minor"] = serde_json::json!(2);
    let at = format!("/sequences/{two}/buses/0/audio");
    v.pointer_mut(&at).unwrap()["duck_source"] = serde_json::json!(1.0);
    let f = std::env::temp_dir().join(format!("pn-ways-{}.pounce", std::process::id()));
    std::fs::write(&f, serde_json::to_vec(&v).unwrap()).unwrap();
    let p = serialize::load_project(&f).unwrap();
    let _ = std::fs::remove_file(&f);
    let q = p.seq(two).unwrap();
    assert_eq!(duck::source(&q.buses[0].audio), Some(q.audio[1].id));
}
/// A picture that is mixed with what is behind: as long as one that fills the frame lies there, nothing of that is seen. What is smaller than the frame
/// has a border, by the clip, by the timeline, by a key, or because a picture of its sequence has another shape.
#[test]
fn what_is_smaller_than_the_frame_does_not_cover() {
    let sc = schemas::clip_video();
    type Set = fn(&mut Rig, Id);
    let own: Set = |g, c| g.p.clip_mut(g.s, c).unwrap().video.set_f(schemas::clip_video(), "fit", 3.0).unwrap();
    let none: Set = |_, _| {};
    let cases: [(&str, (u32, u32), Set, bool); 8] = [
        ("as large as the frame", (1920, 1080), none, true),
        ("smaller, fitted", (1280, 720), none, true),
        ("smaller, as large as it is", (1280, 720), own, false),
        ("larger, as large as it is", (3840, 2160), own, true),
        ("smaller, the timeline fits nothing", (1280, 720), |g, _| g.p.seq_mut(g.s).unwrap().scaling = 3, false),
        ("the timeline fits nothing, the clip says it is filled", (1280, 720), |g, c| {
            g.p.seq_mut(g.s).unwrap().scaling = 3;
            g.p.clip_mut(g.s, c).unwrap().video.set_f(schemas::clip_video(), "fit", 1.0).unwrap()
        }, true),
        ("keyed", (1280, 720), |g, c| g.p.clip_mut(g.s, c).unwrap().video.add_key(schemas::clip_video(), "fit", params::Keyframe::new(Time::ZERO, 0.0)).unwrap(), false),
        ("a sequence with a picture of another shape", (1920, 1080), |g, _| drop(g.p.media_mut(g.m).unwrap().info.meta.insert("sequence.shapes".into(), "2:36x64".into())), false),
    ];
    for (what, size, set, covers) in cases {
        let mut g = Rig::new(R24);
        let v = &mut g.p.media_mut(g.m).unwrap().info.video[0];
        (v.width, v.height) = size;
        let below = g.put_v(0, 0, 100, "V1");
        let top = g.put_v(0, 200, 300, "V2");
        g.p.clip_mut(g.s, top).unwrap().video.set_json(sc, "blend", &serde_json::json!("multiply"), None).unwrap();
        set(&mut g, below);
        let s = g.s;
        let n = make_compound_with(&mut g.p, s, &[below, top], "both", true).unwrap();
        assert_eq!(n.differs.iter().any(|w| w.contains("what is behind the pictures")), !covers, "{what}: {:?}", n.differs);
    }
}
