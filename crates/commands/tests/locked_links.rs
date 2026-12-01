//! V-6, W3 and W5 as commands. A clip whose linked partner lies on a locked track: every edit that would change the partner is refused, with the track
//! and the call that unlocks it; alone (linked=false) it goes, and what is left apart is said. `validate` and `check` know a pair that lies out of sync.
//! A compound: what an edit inside of its timeline leaves black is said, with who shows it; leaving nothing is refused without force.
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
/// Three pairs on V1 and A1 (0 to 100, to 200, to 300), a narration over all of it on A2.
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
    let (m, voice) = (add("a.mov", true), add("voice.wav", false));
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
    /// Refused, and nothing changed: why.
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        let (before, steps) = (self.state(), self.app.engine.doc.history().len());
        let e = match self.run(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {o}"),
            Err(e) => format!("{e:#}"),
        };
        assert_eq!((self.state() == before, self.app.engine.doc.history().len()), (true, steps), "{tool} {a}: something changed");
        e
    }
    fn state(&self) -> String {
        serde_json::to_string(&*self.app.project()).unwrap()
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    fn on(&self, track: &str) -> Vec<String> {
        let s = self.seq();
        s.tracks().find(|t| s.track_label(t.id) == track).unwrap().clips.iter().map(|c| format!("clip:{}", c.id)).collect()
    }
    fn lock(&self, track: &str, on: bool) {
        self.ok("track", json!({"op": "set", "track": track, "values": {"locked": on}}));
    }
    fn findings(&self, o: &Value, kind: &str) -> Vec<String> {
        o["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == kind).map(|f| f["message"].as_str().unwrap().to_string()).collect()
    }
}
#[test]
fn a_locked_partner_stops_every_command() {
    for (lock, of) in [("A1", "V1"), ("V1", "A1")] {
        let k = kit();
        let c = k.on(of);
        k.lock(lock, true);
        let (a, b, z) = (&c[0], &c[1], &c[2]);
        for (tool, x) in [
            ("edit", json!({"op": "move", "clips": [z], "dt": "10f"})),
            ("edit", json!({"op": "nudge", "clips": [z], "dt": "1f"})),
            ("edit", json!({"op": "move", "clips": [z], "dt": "-150f", "mode": "insert"})),
            ("edit", json!({"op": "duplicate", "clips": [z], "dt": "200f"})),
            ("edit", json!({"op": "delete", "clips": [b]})),
            ("edit", json!({"op": "ripple_delete", "clips": [b]})),
            ("edit", json!({"op": "cut", "clips": [b]})),
            ("edit", json!({"op": "split", "clips": [b], "at": "150f"})),
            ("edit", json!({"op": "split", "at": "150f"})),
            ("edit", json!({"op": "disable", "clips": [b]})),
            ("edit", json!({"op": "lift", "from": "120f", "to": "140f"})),
            ("edit", json!({"op": "extract", "from": "120f", "to": "140f"})),
            ("edit", json!({"op": "extract", "from": "200f", "to": "300f"})),
            ("trim", json!({"op": "resize", "clip": b, "edge": "head", "delta": "10f"})),
            ("trim", json!({"op": "resize", "clip": b, "edge": "tail", "delta": "10f", "overwrite": true})),
            ("trim", json!({"op": "ripple", "clip": b, "edge": "tail", "delta": "-10f"})),
            ("trim", json!({"op": "roll", "clip": b, "edge": "head", "delta": "10f"})),
            ("trim", json!({"op": "slip", "clip": b, "delta": "10f"})),
            ("trim", json!({"op": "slide", "clip": b, "delta": "10f"})),
            ("trim", json!({"op": "extend", "clip": b, "edge": "tail", "to": "210f"})),
            ("trim", json!({"op": "extend", "edits": [{"clip": a, "edge": "tail"}, {"clip": b, "edge": "tail"}], "to": "190f", "mode": "resize"})),
            ("trim", json!({"op": "extend", "clip": b, "edge": "tail", "to": "210f", "mode": "ripple"})),
            ("trim", json!({"op": "set_source", "clip": b, "in": "310f", "out": "390f"})),
            ("speed", json!({"op": "set", "clip": b, "speed": 2, "ripple": false})),
            ("speed", json!({"op": "set", "clip": b, "speed": 2})),
            ("speed", json!({"op": "set", "clip": b, "reverse": true, "keep_duration": true})),
            ("param_set", json!({"target": b, "values": {"speed": 2}})),
            ("batch", json!({"ops": [{"tool": "edit", "args": {"op": "rename", "clips": [a], "name": "x"}}, {"tool": "edit", "args": {"op": "move", "clips": [z], "dt": "10f"}}]})),
        ] {
            let e = k.no(tool, x.clone());
            assert!(e.contains(&format!("{lock}, which is locked")) || e.contains(&format!("{lock} is locked")), "{tool} {x}: {lock} is not named: {e}");
            assert!(e.contains(&format!("track(op=set, track={lock}, values={{\"locked\":false}})")), "{tool} {x}: no call that unlocks it: {e}");
            // what does without, where the operation can be told so
            let alone = e.contains("which is locked") && !matches!(tool, "param_set" | "batch");
            assert!(!alone || e.contains("linked=false"), "{tool} {x}: {e}");
        }
        // what moves nothing of the partner
        for (tool, x) in [
            ("edit", json!({"op": "rename", "clips": [b], "name": "x"})),
            ("edit", json!({"op": "label", "clips": [b], "value": "blue"})),
            ("edit", json!({"op": "enable", "clips": [b]})),
            ("edit", json!({"op": "disable", "clips": [b], "linked": false})),
            ("edit", json!({"op": "move", "clips": [z], "dt": "0f"})),
            ("trim", json!({"op": "slip", "clip": b, "delta": "0f"})),
        ] {
            k.ok(tool, x);
        }
        assert_eq!(k.findings(&k.ok("project", json!({"op": "validate"})), "sync"), Vec::<String>::new());
    }
}
#[test]
fn alone_it_goes_and_what_is_left_apart_is_said() {
    for (lock, of) in [("A1", "V1"), ("V1", "A1")] {
        let k = kit();
        let (c, p) = (k.on(of), k.on(lock));
        k.lock(lock, true);
        let was = k.on(lock);
        // (the picture is what the sound is held against)
        let (by, sign) = ("10", if lock == "A1" { "-" } else { "+" });
        let o = k.ok("edit", json!({"op": "move", "clips": [c[2]], "dt": "10f", "linked": false}));
        assert!(o["out_of_sync"][0]["by"] == format!("{sign}{by}f") && o["warnings"].to_string().contains("out of sync"), "{lock} {o}");
        let o = k.ok("trim", json!({"op": "slip", "clip": c[0], "delta": "5f", "linked": false}));
        assert!(!o["out_of_sync"].is_null(), "{o}");
        let o = k.ok("edit", json!({"op": "delete", "clips": [c[1]], "linked": false}));
        assert!(o["left_alone"] == json!([{"clip": p[1], "track": lock, "of": c[1], "why": "it was removed"}]), "{o}");
        assert_eq!(k.on(lock), was);
        // validate and check say it, with where
        let o = k.ok("project", json!({"op": "validate"}));
        let m = k.findings(&o, "sync");
        assert!(m.len() == 1 && m[0].starts_with("2 linked clips lie out of sync") && m[0].contains("linked=false"), "{o}");
        let o = k.ok("render", json!({"op": "check"}));
        assert_eq!(k.findings(&o, "sync").len(), 1, "{o}");
        // speed, lift, extract by themselves
        let k = kit();
        let c = k.on(of);
        k.lock(lock, true);
        let o = k.ok("speed", json!({"op": "set", "clip": c[1], "speed": 2, "ripple": false, "linked": false}));
        assert!(o["left_alone"][0]["why"] == "it runs at another speed", "{o}");
        k.ok("edit", json!({"op": "lift", "from": "20f", "to": "40f", "linked": false}));
        k.ok("edit", json!({"op": "lift", "from": "60f", "to": "80f", "tracks": [of]}));
        assert!(k.on(of).len() > 3 && k.on(lock).len() == 3);
    }
    // in sync with nothing locked: a cut for the sound (J, L) is no loss; unlinked is meant
    let k = kit();
    let (v, a) = (k.on("V1"), k.on("A1"));
    let o = k.ok("trim", json!({"op": "resize", "clip": v[0], "edge": "tail", "delta": "-10f", "linked": false}));
    assert!(o["out_of_sync"].is_null() && o["left_alone"].is_null(), "{o}");
    assert!(k.findings(&k.ok("project", json!({"op": "validate"})), "sync").is_empty());
    k.ok("edit", json!({"op": "move", "clips": [a[2]], "dt": "7f", "linked": false}));
    assert_eq!(k.findings(&k.ok("project", json!({"op": "validate"})), "sync").len(), 1);
    k.ok("edit", json!({"op": "unlink", "clips": [a[2], v[2]]}));
    assert!(k.findings(&k.ok("project", json!({"op": "validate"})), "sync").is_empty());
}
#[test]
fn nothing_is_placed_past_a_locked_track() {
    for (lock, name) in [("A1", "audio_track"), ("V1", "track")] {
        let k = kit();
        k.lock(lock, true);
        let voice = k.on("A2");
        for mode in ["append", "overwrite", "insert", "ripple_overwrite", "replace"] {
            let at = if mode == "append" { Value::Null } else { json!("150f") };
            let mut x = json!({"source": {"media": k.media, "in": "800f", "duration": "20f"}, "mode": mode});
            if !at.is_null() {
                x["at"] = at;
            }
            let e = k.no("place", x);
            assert!(e.contains(&format!("{lock} is locked")) && (e.contains(&format!("({name})")) || mode == "ripple_overwrite") || mode == "replace" && e.contains(lock), "{mode}: {e}");
            assert!(e.contains(&format!("track(op=set, track={lock}")), "{mode}: {e}");
        }
        assert_eq!(k.on("A2"), voice);
        // where it is named it goes; and on top, which looks for a free place
        let other = if lock == "A1" { json!({"audio_track": "A2", "track": "V2"}) } else { json!({"track": "V2", "audio_track": "A2"}) };
        let mut x = json!({"source": {"media": k.media, "in": "800f", "duration": "20f"}, "mode": "overwrite", "at": "150f"});
        for (n, v) in other.as_object().unwrap() {
            x[n] = v.clone();
        }
        k.ok("place", x);
        k.ok("place", json!({"source": {"media": k.media, "in": "800f", "duration": "20f"}, "mode": "on_top", "at": "150f"}));
    }
}

// ------------------------------------------------------------------ compounds
/// "Doc" shows "Inner" twice (clip:.., 100 frames; and 40 frames of it), which holds two pictures of 60 and 40 frames and sound.
fn nest() -> (Kit, Id, Vec<String>) {
    let k = kit();
    let doc = k.app.project().active_sequence;
    k.ok("timeline", json!({"op": "create", "name": "Inner", "rate": "25", "size": [64, 64], "video_tracks": 1, "audio_tracks": 1}));
    let inner = k.app.project().active_sequence;
    for (a, n) in [("100f", "60f"), ("400f", "40f")] {
        k.ok("place", json!({"source": {"media": k.media, "in": a, "duration": n}, "mode": "append"}));
    }
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{doc}")}));
    for (at, x) in [("300f", json!({"kind": "compound", "timeline": format!("timeline:{inner}")})), ("500f", json!({"kind": "compound", "timeline": format!("timeline:{inner}"), "in": "0f", "out": "40f"}))] {
        k.ok("place", json!({"source": x, "mode": "overwrite", "at": at, "track": "V1", "audio_track": "A1"}));
    }
    let shows = k.seq().video[0].clips.iter().filter(|c| c.is_nested()).map(|c| format!("clip:{}", c.id)).collect();
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{inner}")}));
    (k, doc, shows)
}
#[test]
fn an_edit_says_who_shows_what_it_empties() {
    let (k, doc, shows) = nest();
    assert!(k.findings(&k.ok("project", json!({"op": "validate"})), "compound").is_empty());
    let v = k.on("V1");
    // shorter: the first clip that shows it has 40 frames of black at its end, the second none
    let o = k.ok("edit", json!({"op": "delete", "clips": [v[1]], "linked": false}));
    let s = &o["shown_in"];
    assert!(s.as_array().unwrap().len() == 1 && s[0]["clip"] == shows[0].as_str() && s[0]["timeline"] == format!("timeline:{doc}") && s[0]["name"] == "Doc", "{o}");
    assert!(s[0]["empty_f"] == 40 && s[0]["of_f"] == 100 && s[0]["was_empty_f"] == 0 && s[0]["from"] == "00:00:14:10", "{o}");
    assert!(o["warnings"].to_string().contains("black for 40 of its 100 frames"), "{o}");
    // check and validate say it as long as it is so, with the length
    for (tool, x) in [("project", json!({"op": "validate"})), ("render", json!({"op": "check", "timeline": format!("timeline:{doc}")}))] {
        let o = k.ok(tool, x);
        let m = k.findings(&o, "compound");
        assert!(m.len() == 1 && m[0].contains(&shows[0]) && m[0].contains("black for 40 of its 100 frames") && m[0].contains("00:00:14:10"), "{tool}: {o}");
    }
    // the rest of it: refused, with who shows it; nothing changed; a rehearsal and a batch say the same
    for (tool, x) in [
        ("edit", json!({"op": "delete", "clips": [v[0]]})),
        ("edit", json!({"op": "delete", "clips": [v[0]], "dry_run": true})),
        ("edit", json!({"op": "lift", "from": "0f", "to": "60f"})),
        ("edit", json!({"op": "extract", "from": "0f", "to": "60f"})),
        ("edit", json!({"op": "disable", "clips": [v[0]]})),
        ("track", json!({"op": "remove", "track": "V1"})),
        ("track", json!({"op": "set", "track": "V1", "values": {"hidden": true}})),
        ("batch", json!({"ops": [{"tool": "edit", "args": {"op": "delete", "clips": [v[0]]}}]})),
    ] {
        let e = k.no(tool, x.clone());
        assert!(e.contains("would leave nothing") && e.contains("force=true") && e.contains(&shows[0]) && e.contains("'Doc'"), "{tool} {x}: {e}");
    }
    // a batch that puts something in its place is judged by its end
    let o = k.ok("batch", json!({"ops": [{"tool": "edit", "args": {"op": "delete", "clips": [v[0]]}}, {"tool": "place", "args": {"source": {"media": k.media, "in": "700f", "duration": "100f"}, "mode": "overwrite", "at": "0f"}}]}));
    assert!(o["shown_in"].is_null(), "{o}");
    assert!(k.findings(&k.ok("project", json!({"op": "validate"})), "compound").is_empty());
    // asked so it does it, says it, and one undo brings it back
    let before = k.state();
    let all: Vec<String> = k.on("V1");
    let o = k.ok("edit", json!({"op": "delete", "clips": all, "force": true}));
    assert!(o["shown_in"].as_array().unwrap().len() == 4 && o["shown_in"].to_string().contains("\"sound\":true"), "pictures and sounds of both: {o}");
    let o = k.ok("project", json!({"op": "validate"}));
    assert_eq!(k.findings(&o, "compound").len(), 4, "{o}");
    assert!(k.findings(&o, "compound").iter().any(|m| m.contains("is silent for")));
    assert!(k.app.engine.doc.undo() && k.state() == before);
    k.ok("batch", json!({"ops": [{"tool": "edit", "args": {"op": "delete", "clips": all}}], "force": true}));
    k.app.engine.doc.undo();
    k.ok("batch", json!({"ops": [{"tool": "edit", "args": {"op": "delete", "clips": all, "force": true}}]}));
    k.app.engine.doc.undo();
    // a person sees what they do: told, not stopped
    let o = k.app.call(&Ctx { actor: "person", ..Ctx::none() }, "edit", json!({"op": "delete", "clips": all})).unwrap().json;
    assert_eq!(o["shown_in"].as_array().unwrap().len(), 4, "{o}");
    k.app.engine.doc.undo();
    assert_eq!(k.state(), before);
}
#[test]
fn deeper_and_elsewhere() {
    let (k, doc, shows) = nest();
    let inner = k.app.project().active_sequence;
    // a timeline that shows Doc
    k.ok("timeline", json!({"op": "create", "name": "Reel", "rate": "25", "size": [64, 64], "video_tracks": 1, "audio_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "compound", "timeline": format!("timeline:{doc}")}, "mode": "append"}));
    let reel = k.on("V1");
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{inner}")}));
    let v = k.on("V1");
    let o = k.ok("edit", json!({"op": "delete", "clips": [v[1]], "linked": false}));
    let who: Vec<&str> = o["shown_in"].as_array().unwrap().iter().map(|x| x["clip"].as_str().unwrap()).collect();
    assert!(who.contains(&shows[0].as_str()) && who.contains(&reel[0].as_str()) && who.len() == 2, "{o}");
    // an edit that takes nothing away, and one in a timeline that nobody shows, say nothing
    for x in [json!({"op": "rename", "clips": [v[0]], "name": "x"}), json!({"op": "split", "clips": [v[0]], "at": "20f"})] {
        let o = k.ok("edit", x);
        assert!(o["shown_in"].is_null(), "{o}");
    }
    k.ok("timeline", json!({"op": "activate", "timeline": "Reel"}));
    let o = k.ok("edit", json!({"op": "delete", "clips": reel}));
    assert!(o["shown_in"].is_null(), "{o}");
}
