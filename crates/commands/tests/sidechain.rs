//! The external key of a gate and a compressor as commands take and tell it: a track, by name, kept by its id; what cannot be is refused, what goes
//! away is said (aud-dynamics).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit(Arc<App>);
/// A1 "Voice", A2 "Music", A3: a clip on each; a bus "Band" that A3 goes to.
fn kit() -> Kit {
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let audio = vec![AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND * 10, ..Default::default() }];
    p.add_media(MediaItem { id: 7, name: "m.wav".into(), path: "/nowhere/m.wav".into(), info: MediaInfo { duration: Time::SECOND * 10, audio, ..Default::default() }, ..Default::default() });
    let t = |id: Id, name: &str| Arc::new(Track { id, name: name.into(), kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: id + 100, media: 7, dur: Time::SECOND * 4, ..Default::default() })], ..Default::default() });
    let mut q = Sequence { name: "T".into(), rate: FrameRate::new(25, 1), audio: vec![t(20, "Voice"), t(21, "Music"), t(22, "A3")], buses: vec![Arc::new(Bus { id: 60, name: "Band".into(), ..Default::default() })], ..Default::default() };
    Arc::make_mut(&mut q.audio[2]).feed.out = 60;
    p.active_sequence = p.add_sequence(q);
    Kit(App::new(Engine::with(Document::new(p))))
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.0.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    #[track_caller]
    fn err(&self, tool: &str, v: Value) -> String {
        let before = self.0.project();
        let e = self.call(tool, v.clone()).err().unwrap_or_else(|| panic!("{tool} {v} was taken"));
        assert!(Arc::ptr_eq(&before, &self.0.project()), "{v}: something was done");
        e
    }
    fn seq(&self) -> SequenceRef {
        self.0.project().active().unwrap().clone()
    }
    fn key(&self, track: Id, k: &str) -> Option<Id> {
        duck::named(&self.seq().track(track).unwrap().audio, k)
    }
    fn get(&self, target: &str, k: &str) -> Value {
        let o = self.ok("param_get", json!({"target": target, "all": true}));
        fn find(o: &Value, k: &str) -> Option<Value> {
            match o {
                Value::Array(a) => a.iter().find_map(|x| find(x, k)),
                Value::Object(m) if m.get("id") == Some(&json!(k)) => m.get("value").cloned(),
                Value::Object(m) => m.values().find_map(|x| find(x, k)),
                _ => None,
            }
        }
        let all = find(&o, k).unwrap_or_else(|| panic!("{k} in {o}"));
        // the short answer says the same, where it says anything
        let o = self.ok("param_get", json!({"target": target}));
        if let Some(v) = o["values"].get(k) {
            assert_eq!(*v, all, "{o}");
        }
        all
    }
}
const KEYS: [(&str, &str, &str); 2] = [("gate_key", "gate_on", "gate"), ("comp_key", "comp_on", "compressor")];
#[test]
fn a_key_is_a_track() {
    for (k, on, what) in KEYS {
        let t = kit();
        // by label, by name, by address; it is kept by its id and told by its label
        for name in ["A1", "Voice", "track:A1", "track:20"] {
            t.ok("param_set", json!({"target": "track:A2", "values": {on: true, k: name}}));
            assert_eq!(t.key(21, k), Some(20), "{name}");
            assert_eq!(t.get("track:A2", k), json!("A1"));
            let o = t.ok("param_set", json!({"target": "track:A2", "values": {k: "own"}}));
            assert!(t.key(21, k).is_none(), "{o}");
            assert_eq!(t.get("track:A2", k), json!("own"));
        }
        // a bus listens as well; null is its own sound too
        t.ok("param_set", json!({"target": "bus:Band", "values": {on: true, k: "A3"}}));
        assert_eq!(duck::named(&t.seq().buses[0].audio, k), Some(22));
        t.ok("param_set", json!({"target": "bus:Band", "values": {k: null}}));
        assert_eq!(duck::named(&t.seq().buses[0].audio, k), None);
        // what is none is refused, with what there is
        for (target, v, why) in [
            ("track:A2", json!("A9"), "use one of A1, A2, A3"),
            ("track:A2", json!("Nobody"), "use one of"),
            ("track:A2", json!("V1"), "use one of"),
            ("track:A2", json!("bus:Band"), "use one of"),
            ("track:A2", json!(1), "use one of"),
            ("track:A2", json!(0), "use one of"),
            ("track:A2", json!("A2"), "cannot be its own key"),
            ("master", json!("A1"), "the main output listens to itself"),
        ] {
            let e = t.err("param_set", json!({"target": target, "values": {k: v}}));
            assert!(e.contains(why) && e.contains(k), "{target} {v}: {e}");
        }
        let e = t.err("param_set", json!({"target": "track:A2", "values": {k: "A9"}}));
        assert!(e.contains("\"own\" for its own sound"), "{e}");
        // off, it has no effect, and that is said
        let o = t.ok("param_set", json!({"target": "track:A3", "values": {k: "A1"}}));
        assert!(o.to_string().contains(&format!("{on} is off")), "{what}: {o}");
        // a rehearsal answers what is done, and does nothing
        let before = t.0.project();
        let v = json!({"target": "track:A2", "values": {on: true, k: "A1"}, "dry_run": true});
        t.ok("param_set", v);
        assert!(Arc::ptr_eq(&before, &t.0.project()));
        assert!(t.err("param_set", json!({"target": "track:A2", "values": {k: "A9"}, "dry_run": true})).contains("use one of"));
    }
}
#[test]
fn what_is_lost_is_said() {
    for (k, on, what) in KEYS {
        let t = kit();
        t.ok("param_set", json!({"target": "track:A2", "values": {on: true, k: "A1"}}));
        // the same track wherever it lies
        t.ok("track", json!({"op": "move", "track": "A1", "index": 2}));
        assert_eq!(t.key(21, k), Some(20));
        t.ok("history", json!({"op": "undo"}));
        // duplicated together, the copy listens to the copy
        let o = t.ok("track", json!({"op": "duplicate", "tracks": ["A1", "A2"]}));
        let s = t.seq();
        let copies: Vec<&TrackRef> = s.audio.iter().filter(|x| ![20, 21, 22].contains(&x.id)).collect();
        assert!(copies.iter().any(|x| duck::named(&x.audio, k).is_some_and(|of| copies.iter().any(|c| c.id == of))), "{o}");
        t.ok("history", json!({"op": "undo"}));
        // muted and removed: said once, and by the check
        for (tool, v, why) in [("track", json!({"op": "set", "track": "A1", "values": {"muted": true}}), "is muted"), ("track", json!({"op": "remove", "track": "A1"}), "is not there any more")] {
            let o = t.ok(tool, v).to_string();
            assert!(o.contains(&format!("the {what} of")) && o.contains("listens to nothing") && o.contains(why) && o.contains("own"), "{why}: {o}");
            let o = t.ok("param_set", json!({"target": "master", "values": {"volume": -3}})).to_string();
            assert!(!o.contains("listens to nothing"), "once: {o}");
            let o = t.ok("render", json!({"op": "check", "job": "job:0"}));
            let f = o["findings"].as_array().unwrap_or_else(|| panic!("{o}")).iter().find(|f| f["kind"] == "sidechain").cloned().unwrap_or_else(|| panic!("{o}"));
            assert!(f["message"].as_str().is_some_and(|m| m.contains(why) && m.contains(what)), "{f}");
            if tool == "track" && why == "is muted" {
                t.ok("history", json!({"op": "undo"}));
                t.ok("history", json!({"op": "undo"}));
            }
        }
        // it stays the track that is gone, nobody comes into its place
        assert!(t.get("track:A1", k).as_str().is_some_and(|s| s.contains("gone")), "{}", t.get("track:A1", k));
        t.ok("track", json!({"op": "add", "kind": "audio"}));
        assert_eq!(t.key(21, k), Some(20));
    }
}
/// A compound sounds like what it was made of, and comes apart the same way: what listens takes what it listens to along, or it is said.
#[test]
fn compounds_take_their_keys_along() {
    for (k, on, what) in KEYS {
        let t = kit();
        t.ok("param_set", json!({"target": "track:A2", "values": {on: true, k: "A1"}}));
        t.ok("track", json!({"op": "set", "track": "A2", "values": {"muted": false}}));
        // both inside
        let o = t.ok("compound", json!({"op": "create", "clips": ["clip:120", "clip:121"], "name": "both"}));
        let p = t.0.project();
        let inner = p.sequences.values().find(|s| s.name == "both").unwrap();
        let x = inner.audio.iter().find(|x| duck::switch(&x.audio, on));
        match x {
            Some(x) => assert!(matches!(duck::ear(inner, x.id, &x.audio, k), duck::Ear::Track(_)), "{what}: {o}"),
            // (it was kept outside: then it is said)
            None => assert!(o.to_string().contains("listens to"), "{what}: {o}"),
        }
        t.ok("history", json!({"op": "undo"}));
        // the key alone goes inside: that is said
        let o = t.ok("compound", json!({"op": "create", "clips": ["clip:120"], "name": "key"})).to_string();
        assert!(o.contains(&format!("has a {what} that listens to")) || t.seq().track(20).is_some_and(|x| !x.clips.is_empty()), "{o}");
    }
}
