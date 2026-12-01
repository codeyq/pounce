//! V-6, run 6: a pair stays a pair through every trim and through disable and enable (N4, N10); what a track ducks under (N2); the track of an angle (N6).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    media: String,
    _home: Home,
}
/// Three pairs on V1 and A1 (0 to 100, to 200, to 300), music over all of it on A2.
fn kit() -> Kit {
    let _home = Home::new();
    let app = App::new(Engine::new());
    let mut k = Kit { app, media: String::new(), _home };
    k.ok("project", json!({"op": "new", "name": "film", "discard": true}));
    k.ok("timeline", json!({"op": "create", "name": "Doc", "rate": "25", "size": [64, 64], "video_tracks": 2, "audio_tracks": 2}));
    let r = FrameRate::new(25, 1);
    let mut add = |name: &str, picture: bool| {
        k.app.engine.doc.edit("footage", "", |p| {
            let mut m = MediaItem { name: name.into(), path: format!("/no/{name}").into(), ..Default::default() };
            m.info.duration = r.from_frame(1000);
            if picture {
                m.info.video.push(VideoStream { width: 640, height: 360, rate: r, frames: 1000, duration: m.info.duration, ..Default::default() });
            }
            m.info.audio.push(AudioStream { channels: 2, sample_rate: 48000, duration: m.info.duration, ..Default::default() });
            Ok(p.add_media(m))
        }).unwrap()
    };
    let (m, voice) = (add("a.mov", true), add("music.wav", false));
    k.media = format!("media:{m}");
    for i in 0..3 {
        k.ok("place", json!({"source": {"media": k.media, "in": format!("{}f", 100 + i * 200), "duration": "100f"}, "mode": "append", "track": "V1", "audio_track": "A1"}));
    }
    k.ok("place", json!({"source": {"media": format!("media:{voice}"), "duration": "300f"}, "mode": "overwrite", "at": "0f", "audio_track": "A2"}));
    k
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        let before = self.state();
        let e = match self.run(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {o}"),
            Err(e) => format!("{e:#}"),
        };
        assert!(self.state() == before, "{tool} {a}: something changed");
        e
    }
    fn state(&self) -> String {
        serde_json::to_string(&*self.app.project()).unwrap()
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    fn on(&self, track: &str) -> Vec<ClipRef> {
        let s = self.seq();
        s.tracks().find(|t| s.track_label(t.id) == track).unwrap().clips.clone()
    }
    fn id(&self, track: &str, i: usize) -> String {
        format!("clip:{}", self.on(track)[i].id)
    }
    /// (start, end) in frames.
    fn span(&self, track: &str, i: usize) -> (i64, i64) {
        let c = self.on(track)[i].clone();
        let r = FrameRate::new(25, 1);
        (r.to_frame_round(c.start), r.to_frame_round(c.end()))
    }
    fn findings(&self, kind: &str) -> Vec<String> {
        let o = self.ok("project", json!({"op": "validate"}));
        o["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == kind).map(|f| f["message"].as_str().unwrap().to_string()).collect()
    }
    fn undo(&self) {
        self.app.engine.doc.undo();
    }
}
/// N4: every trim takes the linked half along, and `linked=false` leaves it; a half on a locked track stops it.
#[test]
fn every_trim_takes_the_linked_half() {
    let b = |k: &Kit| k.id("V1", 1);
    type Args = fn(&Kit) -> Value;
    let trims: Vec<(&str, Args)> = vec![
        ("resize tail", |k| json!({"op": "resize", "clip": k.id("V1", 1), "edge": "tail", "delta": "-20f"})),
        ("resize head", |k| json!({"op": "resize", "clip": k.id("V1", 1), "edge": "head", "delta": "20f"})),
        ("ripple tail", |k| json!({"op": "ripple", "clip": k.id("V1", 1), "edge": "tail", "delta": "-20f"})),
        ("ripple head", |k| json!({"op": "ripple", "clip": k.id("V1", 1), "edge": "head", "delta": "20f"})),
        ("roll", |k| json!({"op": "roll", "clip": k.id("V1", 1), "edge": "tail", "delta": "-20f"})),
        ("slip", |k| json!({"op": "slip", "clip": k.id("V1", 1), "delta": "20f"})),
        ("slide", |k| json!({"op": "slide", "clip": k.id("V1", 1), "delta": "20f"})),
        ("to_playhead tail", |k| json!({"op": "to_playhead", "clips": [k.id("V1", 1)], "edge": "tail", "at": "160f"})),
        ("to_playhead head", |k| json!({"op": "to_playhead", "clips": [k.id("V1", 1)], "edge": "head", "at": "140f"})),
        ("to_playhead tail ripple", |k| json!({"op": "to_playhead", "clips": [k.id("V1", 1)], "edge": "tail", "at": "160f", "ripple": true})),
        ("to_playhead head ripple", |k| json!({"op": "to_playhead", "clips": [k.id("V1", 1)], "edge": "head", "at": "140f", "ripple": true})),
        ("to_playhead out", |k| json!({"op": "to_playhead", "clips": [k.id("V1", 2)], "edge": "tail", "at": "320f"})),
        ("set_source", |k| json!({"op": "set_source", "clip": k.id("V1", 1), "in": "310f", "out": "380f"})),
    ];
    for (what, args) in trims {
        let k = kit();
        let before = k.on("V1");
        let o = k.ok("trim", args(&k));
        assert!(k.on("V1") != before, "{what}: nothing happened");
        for i in 0..3 {
            let (v, a) = (k.on("V1")[i].clone(), k.on("A1")[i].clone());
            assert_eq!(((v.start, v.dur, v.src_in), v.link), ((a.start, a.dur, a.src_in), a.link), "{what}: pair {i} ({o})");
        }
        assert!(k.findings("sync").is_empty(), "{what}");
        // from the sound's side it is the same
        // alone: the sound is as it was (unless it moved with a ripple of its own track)
        let k = kit();
        let (a, mut x) = (k.on("A1"), args(&k));
        x["linked"] = json!(false);
        k.ok("trim", x);
        if !what.contains("ripple") && what != "set_source" {
            assert_eq!(k.on("A1"), a, "{what} alone");
        }
        // a locked half
        let k = kit();
        k.ok("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
        let e = k.no("trim", args(&k));
        assert!(e.contains("A1") && e.contains("locked"), "{what}: {e}");
    }
    // with ripple it is the ripple: also for what is linked to what moves, on a third track
    for (op, edge, at, delta) in [("tail", "tail", "160f", "-40f"), ("head", "head", "140f", "40f")] {
        for linked in [true, false] {
            let third = |a: Value| {
                let k = kit();
                k.ok("track", json!({"op": "add", "kind": "audio"}));
                k.ok("place", json!({"source": {"media": k.media, "in": "700f", "duration": "60f"}, "mode": "overwrite", "at": "220f", "track": "V2", "audio_track": "A3"}));
                k.ok("edit", json!({"op": "link", "clips": [k.id("V1", 2), k.id("A1", 2), k.id("V2", 0), k.id("A3", 0)]}));
                k.ok("track", json!({"op": "set", "track": "A3", "values": {"sync_lock": false}}));
                k.ok("track", json!({"op": "set", "track": "V2", "values": {"sync_lock": false}}));
                let mut a = a;
                a["linked"] = json!(linked);
                for x in ["clip", "clips"] {
                    if !a[x].is_null() {
                        a[x] = if x == "clip" { json!(k.id("V1", 1)) } else { json!([k.id("V1", 1)]) }
                    }
                }
                k.ok("trim", a);
                ["V1", "V2", "A1", "A2", "A3"].map(|t| (0..k.on(t).len()).map(|i| k.span(t, i)).collect::<Vec<_>>())
            };
            let one = third(json!({"op": "to_playhead", "clips": 1, "edge": edge, "at": at, "ripple": true}));
            let two = third(json!({"op": "ripple", "clip": 1, "edge": edge, "delta": delta}));
            assert_eq!(one, two, "{op} linked={linked}");
        }
    }
    // a cut for the sound: where the playhead lies in it too it goes there, where it does not it stays
    let k = kit();
    k.ok("trim", json!({"op": "resize", "clip": b(&k), "edge": "head", "delta": "30f", "linked": false}));
    k.ok("trim", json!({"op": "to_playhead", "clips": [b(&k)], "edge": "tail", "at": "160f"}));
    assert_eq!((k.span("V1", 1), k.span("A1", 1)), ((130, 160), (100, 160)));
    let k = kit();
    k.ok("trim", json!({"op": "resize", "clip": k.id("A1", 1), "edge": "tail", "delta": "-60f", "linked": false}));
    k.ok("trim", json!({"op": "to_playhead", "clips": [b(&k)], "edge": "tail", "at": "160f"}));
    assert_eq!((k.span("V1", 1), k.span("A1", 1)), ((100, 160), (100, 140)));
}
/// N10: enable takes back what disable did, and nothing else.
#[test]
fn enable_is_the_way_back_from_disable() {
    let k = kit();
    let on = |k: &Kit, t: &str, i: usize| k.on(t)[i].enabled;
    let (v, a) = (k.id("V1", 0), k.id("A1", 0));
    let go = |op: &str, c: &str, alone: bool| {
        let mut x = json!({"op": op, "clips": [c]});
        if alone {
            x["linked"] = json!(false);
        }
        k.ok("edit", x)
    };
    // together and back
    go("disable", &v, false);
    assert!(!on(&k, "V1", 0) && !on(&k, "A1", 0));
    go("enable", &v, false);
    assert!(on(&k, "V1", 0) && on(&k, "A1", 0));
    go("disable", &a, false);
    go("enable", &v, false);
    assert!(on(&k, "V1", 0) && on(&k, "A1", 0), "from the other half");
    // the sound was off before
    go("disable", &a, true);
    let before = k.state();
    go("disable", &v, false);
    go("enable", &v, false);
    assert!(on(&k, "V1", 0) && !on(&k, "A1", 0), "the sound that was off stays off");
    assert_eq!(serde_json::from_str::<Value>(&k.state()).unwrap()["sequences"], serde_json::from_str::<Value>(&before).unwrap()["sequences"], "the state before comes back");
    // enabling what is on touches nobody
    go("enable", &v, false);
    assert!(!on(&k, "A1", 0));
    // by name it comes on
    go("enable", &a, false);
    assert!(on(&k, "A1", 0) && on(&k, "V1", 0));
    // alone
    go("disable", &v, false);
    go("enable", &v, true);
    assert!(on(&k, "V1", 0) && !on(&k, "A1", 0));
    // through a file, a cut and param_set
    go("enable", &a, true);
    go("disable", &v, false);
    let text = serde_json::to_string(&serialize::project_value(&k.app.project()).unwrap()).unwrap();
    let q = serialize::project_from_str(&text, None).unwrap();
    assert!(q.sequences == k.app.project().sequences);
    k.ok("edit", json!({"op": "split", "clips": [v], "at": "50f"}));
    go("enable", &v, false);
    assert!(on(&k, "V1", 0) && on(&k, "A1", 0) && !on(&k, "V1", 1) && !on(&k, "A1", 1));
    k.ok("param_set", json!({"target": k.id("V1", 1), "values": {"enabled": true}}));
    assert!(on(&k, "V1", 1) && !on(&k, "A1", 1));
}
/// N2 as commands: the source is named, whatever is done with the tracks, and one that is gone is said.
#[test]
fn the_source_of_ducking_is_named() {
    let k = kit();
    k.ok("track", json!({"op": "add", "kind": "audio"}));
    let of = |t: &str| k.ok("param_get", json!({"target": t, "params": ["duck_source"]}))["params"][0]["value"].clone();
    let music = k.seq().audio[1].id;
    let source = || of(&format!("track:{music}"));
    k.ok("track", json!({"op": "set", "track": "A2", "values": {"name": "Music"}}));
    k.ok("track", json!({"op": "set", "track": "A1", "values": {"name": "Voice"}}));
    for by in ["Voice".to_string(), "A1".into(), "track:A1".into(), format!("track:{}", k.seq().audio[0].id)] {
        k.ok("param_set", json!({"target": "track:Music", "values": {"duck_on": true, "duck_source": by}}));
        assert_eq!(source(), "A1", "{by}");
        k.ok("param_set", json!({"target": "track:Music", "values": {"duck_source": null}}));
    }
    assert!(k.findings("ducking").iter().any(|m| m.contains("no source was chosen")), "{:?}", k.findings("ducking"));
    let o = k.ok("param_set", json!({"target": "track:Music", "values": {"duck_source": "Voice"}}));
    assert!(o["diff"].to_string().contains("duck_source none→A1"), "{o}");
    assert!(k.findings("ducking").is_empty());
    let tracks = || k.ok("timeline_get", json!({}))["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Music").unwrap()["duck_source"].clone();
    // moved, pushed by another, duplicated
    k.ok("track", json!({"op": "move", "track": "Voice", "index": 2}));
    assert_eq!((source(), tracks()), (json!("A3"), json!("A3")));
    k.ok("track", json!({"op": "add", "kind": "audio", "index": 0}));
    assert_eq!(source(), "A4");
    let o = k.ok("track", json!({"op": "duplicate", "track": "Music"}));
    assert_eq!(of(&format!("track:{}", o["track"].as_str().unwrap())), source(), "a second music ducks under the same voice");
    k.ok("track", json!({"op": "remove", "track": o["track"]}));
    // both together: each copy listens to its own
    let o = k.ok("track", json!({"op": "duplicate", "tracks": ["Music", "Voice"]}));
    let made: Vec<Id> = o["tracks"].as_array().unwrap().iter().map(|t| t["id"].as_u64().unwrap()).collect();
    let s = k.seq();
    assert_eq!(duck::source(&s.track(made[0]).unwrap().audio), Some(made[1]));
    assert_eq!(duck::source(&s.track(music).unwrap().audio), s.audio.iter().find(|t| t.name == "Voice").map(|t| t.id));
    k.undo();
    // gone
    let before = k.state();
    let gone = k.seq().audio.iter().find(|t| t.name == "Voice").unwrap().id;
    k.ok("track", json!({"op": "remove", "track": "Voice"}));
    assert_eq!((source(), tracks()), (json!(format!("track:{gone} (gone)")), json!(format!("track:{gone} (gone)"))));
    let m = k.findings("ducking");
    assert!(m.len() == 1 && m[0].contains("not there any more") && m[0].contains("A2 of 'Doc'"), "{m:?}");
    assert!(k.ok("render", json!({"op": "check"}))["findings"].to_string().contains("duck under nothing"));
    k.undo();
    assert_eq!(k.state(), before);
    // muted
    k.ok("track", json!({"op": "set", "track": "Voice", "values": {"muted": true}}));
    assert!(k.findings("ducking")[0].contains("is muted"));
}
/// N6: a track that a multicam clip shows is not removed without a word.
#[test]
fn the_track_of_an_angle_is_not_removed_unseen() {
    let k = kit();
    let doc = k.app.project().active_sequence;
    let o = k.ok("compound", json!({"op": "multicam", "media": [k.media, k.media, k.media], "offsets": [0, 0, 0], "name": "Cams"}));
    let cams = o["timeline"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"kind": "multicam", "timeline": cams, "duration": "100f"}, "mode": "overwrite", "at": "400f"}));
    let clip = k.id("V1", 3);
    k.ok("param_set", json!({"target": clip, "values": {"angle": 1}}));
    k.ok("timeline", json!({"op": "activate", "timeline": cams}));
    // one that nobody shows: the number follows
    let o = k.ok("track", json!({"op": "remove", "track": "V3"}));
    assert!(o["angles_lost"].is_null(), "{o}");
    k.undo();
    let o = k.ok("track", json!({"op": "remove", "track": "V1"}));
    assert!(o["angles_lost"].is_null() && k.app.project().seq(doc).unwrap().video[0].clips[3].angle == 0, "{o}");
    k.undo();
    // the one that is shown
    let e = k.no("track", json!({"op": "remove", "track": "V2"}));
    assert!(e.contains(&clip) && e.contains("'Doc'") && e.contains("angle") && e.contains("force"), "{e}");
    let o = k.ok("batch", json!({"ops": [{"tool": "track", "args": {"op": "remove", "track": "V2"}}], "force": true}));
    assert!(o.to_string().contains(&clip), "{o}");
    k.undo();
    // a person is told
    let o = k.app.call(&Ctx { actor: "person", ..Ctx::none() }, "track", json!({"op": "remove", "track": "V2"})).unwrap().json;
    assert!(o["angles_lost"][0]["clip"] == clip.as_str(), "{o}");
}

/// N1 as commands: the settings of the tracks go inside, what cannot is named and refused, and `force` says what differs.
#[test]
fn a_compound_keeps_the_settings_of_its_tracks() {
    let k = kit();
    k.ok("track", json!({"op": "set", "track": "A2", "values": {"muted": true}}));
    k.ok("param_set", json!({"target": "track:A1", "values": {"volume": -12}}));
    let before = k.state();
    let o = k.ok("compound", json!({"op": "create", "clips": "all", "name": "Whole"}));
    assert!(o["differs"].is_null() && o["warnings"].is_null(), "{o}");
    let inner = k.app.project().seq(o["timeline"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap()).unwrap().clone();
    let v = |t: &Track| t.audio.float(schemas::track_audio(), "volume", Time::ZERO);
    assert_eq!(inner.audio.iter().map(|t| (v(t), t.muted)).collect::<Vec<_>>(), [(-12.0, false), (0.0, true)]);
    let s = k.seq();
    let (t, _, c) = s.find(o["sound"].as_str().unwrap().strip_prefix("clip:").unwrap().parse().unwrap()).unwrap();
    assert!((v(t), t.muted) == (0.0, false) && c.kind == ClipKind::Compound, "on a track that does nothing to it: {}", s.track_label(t.id));
    assert!(k.findings("compound").is_empty() && k.findings("sync").is_empty());
    k.ok("compound", json!({"op": "decompose", "clip": o["clip"]}));
    let on = |k: &Kit, t: &str| k.on(t).iter().map(|c| (c.start, c.dur, c.src_in, c.enabled)).collect::<Vec<_>>();
    let now = [on(&k, "V1"), on(&k, "A1"), on(&k, "A2")];
    k.undo();
    k.undo();
    assert_eq!(k.state(), before);
    assert_eq!(now, [on(&k, "V1"), on(&k, "A1"), on(&k, "A2")], "back on the tracks of these settings");
    // one track: its settings stay with the track
    let o = k.ok("compound", json!({"op": "create", "clips": [k.id("A2", 0)]}));
    assert_eq!(o["clip"], json!(k.id("A2", 0)));
    k.undo();
    // music ducks under a voice that stays outside
    k.ok("track", json!({"op": "set", "track": "A2", "values": {"muted": false}}));
    k.ok("param_set", json!({"target": "track:A2", "values": {"duck_on": true, "duck_source": "A1"}}));
    let picked = json!([k.id("V1", 0), k.id("A1", 0), k.id("A2", 0)]);
    let e = k.no("compound", json!({"op": "create", "clips": picked}));
    assert!(e.contains("A2 ducks under A1") && e.contains(&k.id("A1", 1)) && e.contains("force=true") && e.contains("nothing was changed"), "{e}");
    let o = k.ok("compound", json!({"op": "create", "clips": picked, "force": true}));
    assert!(o["differs"][0].as_str().unwrap().contains("ducks under") && o["warnings"].to_string().contains("sounds different"), "{o}");
    k.undo();
    // music that stays outside ducks under a voice that goes inside, alone on its track: it goes on ducking
    let o = k.ok("compound", json!({"op": "create", "clips": [k.id("V1", 0), k.id("A1", 0)]}));
    assert!(o["differs"].is_null() && k.id("A1", 0) == o["sound"].as_str().unwrap(), "{o}");
    k.undo();
    // with another track it would leave it
    k.ok("track", json!({"op": "add", "kind": "audio"}));
    k.ok("place", json!({"source": {"media": k.media, "duration": "50f"}, "mode": "overwrite", "at": "0f", "track": "V2", "audio_track": "A3"}));
    k.ok("param_set", json!({"target": "track:A3", "values": {"pan": 20}}));
    let e = k.no("compound", json!({"op": "create", "clips": [k.id("A1", 0), k.id("A3", 0)]}));
    assert!(e.contains("A2 ducks under A1, whose sound goes inside"), "{e}");
    // everything of it: the copy inside ducks under the copy inside
    let o = k.ok("compound", json!({"op": "create", "clips": "all"}));
    let inner = k.app.project().seq(o["timeline"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap()).unwrap().clone();
    assert_eq!(duck::place(&inner, &inner.audio[1]), Some(0));
    assert!(k.findings("ducking").is_empty(), "{:?}", k.findings("ducking"));
    // their places were taken meanwhile: new tracks, and the music listens to the voice again
    let before = k.state();
    for t in ["A1", "A2", "A3"] {
        k.ok("place", json!({"source": {"media": k.media, "duration": "300f"}, "mode": "overwrite", "at": "0f", "audio_track": t, "track": "V2"}));
    }
    k.ok("compound", json!({"op": "decompose", "clip": o["sound"]}));
    let s = k.seq();
    let (voice, music) = (s.audio.iter().rposition(|t| t.clips.len() == 3).unwrap(), s.audio.iter().rposition(|t| t.clips.len() == 1 && duck::on(t)).unwrap());
    assert!(voice > 2 && music > 2 && duck::place(&s, &s.audio[music]) == Some(voice), "{:?}", s.audio.iter().map(|t| (t.clips.len(), duck::place(&s, t))).collect::<Vec<_>>());
    while k.state() != before {
        k.undo();
    }
    // the tracks that it came from, not another one of the same settings that listens to somebody else
    k.ok("track", json!({"op": "add", "kind": "audio", "index": 0}));
    k.ok("track", json!({"op": "add", "kind": "audio"}));
    let strip = |t: &str| k.ok("param_get", json!({"target": t, "all": true}));
    let _ = strip;
    let (first, last) = (k.seq().audio[0].id, k.seq().audio.last().unwrap().id);
    k.ok("place", json!({"source": {"media": k.media, "duration": "300f"}, "mode": "overwrite", "at": "0f", "audio_track": format!("track:{last}"), "track": "V2"}));
    k.ok("param_set", json!({"target": format!("track:{first}"), "values": {"duck_on": true, "duck_source": format!("track:{last}")}}));
    k.ok("compound", json!({"op": "decompose", "clip": o["clip"]}));
    let s = k.seq();
    assert_eq!(s.audio[..3].iter().map(|t| (t.clips.len(), duck::place(&s, t))).collect::<Vec<_>>(), [(0, Some(s.audio.len() - 1)), (3, None), (1, Some(1))]);
    while k.state() != before {
        k.undo();
    }
    k.ok("compound", json!({"op": "decompose", "clip": o["clip"]}));
    let s = k.seq();
    assert_eq!(s.audio[..3].iter().map(|t| (t.clips.len(), duck::place(&s, t))).collect::<Vec<_>>(), [(3, None), (1, Some(0)), (1, None)]);
}
/// N3: a transition at the edge stays at the edge, outside, with what it shows beyond the cut; head, tail, sound.
#[test]
fn transitions_at_the_edge_stay_outside() {
    let k = kit();
    let set = |clip: String, edge: &str, f: &str| k.ok("transition", json!({"op": "set", "clips": [clip], "edge": edge, "duration": f}));
    set(k.id("V1", 1), "head", "20f");
    set(k.id("A1", 1), "head", "20f");
    set(k.id("V1", 2), "tail", "10f");
    let x = |c: &ClipRef| (c.head.as_ref().map(|h| h.dur), c.tail.as_ref().map(|h| h.dur));
    let fr = |n: i64| Time(FrameRate::new(25, 1).frame_dur().0 * n);
    // the clip that the dissolve goes into
    let o = k.ok("compound", json!({"op": "create", "clips": [k.id("V1", 1), k.id("A1", 1)]}));
    assert!(o["warnings"].is_null(), "no held frames: {o}");
    let inner = k.app.project().seq(o["timeline"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap()).unwrap().clone();
    assert_eq!((x(&k.on("V1")[1]), x(&k.on("A1")[1])), ((Some(fr(20)), None), (Some(fr(20)), None)));
    assert_eq!((x(&inner.video[0].clips[0]), x(&inner.audio[0].clips[0])), ((None, None), (None, None)));
    // ten frames of it lie before the cut
    assert_eq!((inner.video[0].clips[0].dur, inner.video[0].clips[0].src_in, k.on("V1")[1].src_in), (fr(110), fr(290), fr(10)));
    k.ok("compound", json!({"op": "decompose", "clip": o["clip"]}));
    let now: Vec<_> = k.on("V1").iter().chain(&k.on("A1")).map(|c| (x(c), c.start, c.dur, c.src_in)).collect();
    k.undo();
    k.undo();
    assert_eq!(now, k.on("V1").iter().chain(&k.on("A1")).map(|c| (x(c), c.start, c.dur, c.src_in)).collect::<Vec<_>>());
    // a fade of the sound that sleeps under its transition comes back with it
    k.ok("param_set", json!({"target": k.id("A1", 1), "values": {"fade_in": "0.2s"}}));
    let fades = |k: &Kit| k.on("A1").iter().map(|c| (c.fade_in, c.fade_out)).collect::<Vec<_>>();
    let was = fades(&k);
    assert!(was[1].0.0 > 0);
    let o = k.ok("compound", json!({"op": "create", "clips": [k.id("V1", 1), k.id("A1", 1)]}));
    k.ok("compound", json!({"op": "decompose", "clip": o["clip"]}));
    assert_eq!(fades(&k), was);
    k.undo();
    k.undo();
    k.undo();
    // the clip that it comes out of
    let o = k.ok("compound", json!({"op": "create", "clips": [k.id("V1", 0), k.id("A1", 0)]}));
    assert!(o["warnings"].is_null(), "{o}");
    let inner = k.app.project().seq(o["timeline"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap()).unwrap().clone();
    assert_eq!((inner.video[0].clips[0].dur, k.on("V1")[0].dur, x(&k.on("V1")[1])), (fr(110), fr(100), (Some(fr(20)), None)));
    k.undo();
    // to black at the end
    let o = k.ok("compound", json!({"op": "create", "clips": [k.id("V1", 2), k.id("A1", 2)]}));
    assert_eq!((o["warnings"].clone(), x(&k.on("V1")[2])), (Value::Null, (None, Some(fr(10)))));
    k.undo();
    // a transition of one picture among others: said and refused
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "50f"}, "mode": "overwrite", "at": "100f", "track": "V2"}));
    let e = k.no("compound", json!({"op": "create", "clips": [k.id("V1", 1), k.id("V2", 0)]}));
    assert!(e.contains("transition between") && e.contains("is of that clip alone"), "{e}");
}
/// A track that is a key and has nothing inside comes along, empty: nothing inside ducks under a track that is not there.
#[test]
fn what_is_ducked_under_comes_along() {
    let k = kit();
    k.ok("track", json!({"op": "add", "kind": "audio"}));
    k.ok("track", json!({"op": "add", "kind": "audio"}));
    k.ok("place", json!({"source": {"media": k.media, "duration": "50f"}, "mode": "overwrite", "at": "900f", "audio_track": "A4", "track": "V2"}));
    k.ok("place", json!({"source": {"media": k.media, "duration": "50f"}, "mode": "overwrite", "at": "0f", "audio_track": "A3", "track": "V2"}));
    k.ok("param_set", json!({"target": "track:A2", "values": {"duck_on": true, "duck_source": "A4"}}));
    let o = k.ok("compound", json!({"op": "create", "clips": [k.id("A2", 0), k.id("A3", 0)]}));
    assert!(o["differs"].is_null() && k.findings("ducking").is_empty(), "{o} {:?}", k.findings("ducking"));
    k.ok("compound", json!({"op": "decompose", "clip": o["clip"]}));
    let s = k.seq();
    let music = s.audio.iter().find(|t| duck::on(t)).unwrap();
    assert!((music.clips.len(), duck::place(&s, music)) == (1, Some(3)) && k.findings("ducking").is_empty(), "{:?}", k.findings("ducking"));
}
/// V-6, R2 as a command: a picture that slides takes the sound of its neighbours along, like a roll; a locked half stops it; alone it goes alone.
#[test]
fn a_slide_takes_the_halves_of_the_neighbours() {
    let k = kit();
    k.ok("edit", json!({"op": "delete", "clips": [k.id("A1", 1)], "linked": false}));
    let o = k.ok("trim", json!({"op": "slide", "clip": k.id("V1", 1), "delta": "5f"}));
    assert!(o["applied_f"] == 5 && k.findings("sync").is_empty(), "{o}");
    assert_eq!((k.span("V1", 0), k.span("A1", 0), k.span("V1", 2), k.span("A1", 1)), ((0, 105), (0, 105), (205, 300), (205, 300)));
    k.ok("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    let e = k.no("trim", json!({"op": "slide", "clip": k.id("V1", 1), "delta": "5f"}));
    assert!(e.contains("A1") && e.contains("locked"), "{e}");
    k.ok("trim", json!({"op": "slide", "clip": k.id("V1", 1), "delta": "5f", "linked": false}));
    assert_eq!((k.span("V1", 0), k.span("A1", 0)), ((0, 110), (0, 105)));
}
/// R3 as commands: what a ripple of the sound or of nothing does to the markers of the film; what it does is in the answer.
#[test]
fn markers_stay_with_their_picture() {
    let k = kit();
    k.ok("edit", json!({"op": "delete", "clips": [k.id("A2", 0)]}));
    for (at, d) in [("10f", "30f"), ("80f", "40f"), ("220f", "50f")] {
        k.ok("place", json!({"source": {"media": k.media, "duration": d}, "mode": "overwrite", "at": at, "track": "V2", "audio_track": "A2"}));
    }
    k.ok("edit", json!({"op": "delete", "clips": "track:V2", "linked": false}));
    for f in [5, 50, 100, 150, 250, 299] {
        k.ok("marker", json!({"op": "add", "at": format!("{f}f"), "name": format!("{f}")}));
    }
    let marks = || -> Vec<(i64, i64)> { k.seq().markers.iter().map(|m| (m.name.parse().unwrap(), FrameRate::new(25, 1).to_frame_round(m.t))).collect() };
    let was = marks();
    let v1 = k.on("V1");
    for a in [
        json!({"op": "close_all_gaps", "track": "A2"}),
        json!({"op": "ripple_delete", "clips": [k.id("A2", 1)]}),
        json!({"op": "insert_gap", "at": "120f", "dur": "50f", "ripple_tracks": "same"}),
    ] {
        let before = k.seq();
        let o = k.ok("edit", a.clone());
        assert!(marks() == was && k.on("V1") == v1 && !o["diff"].to_string().contains("marker"), "{a}: {:?} {o}", marks());
        // (what opened no time is no step)
        if k.seq() != before {
            k.undo();
        }
    }
    let o = k.ok("edit", json!({"op": "ripple_delete", "clips": [k.id("V1", 1)]}));
    assert!(marks() == [(5, 5), (50, 50), (100, 100), (150, 100), (250, 150), (299, 199)] && o["diff"].to_string().contains("marker"), "{:?} {o}", marks());
}
