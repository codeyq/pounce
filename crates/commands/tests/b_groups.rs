//! aud-groups-vca by command: fader groups in fader groups, their automation put into the faders below them, controls that are linked.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// A1 to A4: steady tones of 4 s; a bus B1 that A4 goes through.
fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("pn-b-groups-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dur = Time::SECOND * 4;
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.path = dir.join("g.pounce").to_string_lossy().into_owned();
    let mut audio = vec![];
    for k in 0..4u64 {
        let f = dir.join(format!("{k}.wav"));
        let x: Vec<f32> = (0..SR as usize * 4).map(|i| (i as f64 * 2.0 * std::f64::consts::PI * (300.0 + 170.0 * k as f64) / SR as f64).sin() as f32 * 0.05).collect();
        pn_audio::offline::write_wav(&f, SR, 1, 32, &x).unwrap();
        let a = vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: SR, layout: "mono".into(), duration: dur, ..Default::default() }];
        p.add_media(MediaItem { id: 7 + k, name: format!("{k}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio: a, ..Default::default() }, ..Default::default() });
        let c = Arc::new(Clip { id: 30 + k, media: 7 + k, name: "tone".into(), dur, ..Default::default() });
        audio.push(Arc::new(Track { id: 20 + k, kind: TrackKind::Audio, clips: vec![c], ..Default::default() }));
    }
    let v = Arc::new(Track { id: 110, kind: TrackKind::Video, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![v], audio, ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let r = Rig { app: App::new(e), dir };
    r.run("audio_bus", json!({"op": "add", "name": "Speech", "sources": ["A4"]}));
    r
}
impl Rig {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    #[track_caller]
    fn refused(&self, tool: &str, v: Value) -> String {
        match self.call(tool, v.clone()) {
            Ok(o) => panic!("{tool} {v} was taken: {o}"),
            Err(e) => e,
        }
    }
    fn list(&self) -> Value {
        self.run("audio_bus", json!({"op": "list"}))
    }
    fn sound(&self) -> Vec<f32> {
        let q = self.app.project();
        let s = q.active().unwrap().clone();
        pn_audio::offline::render_range(&q, &s, SR, (0, 4 * SR as i64), &*self.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap()
    }
    fn volume(&self, target: &str) -> Value {
        let v = self.run("param_get", json!({"target": target, "params": ["volume"], "all": true}));
        v["params"]["volume"].clone()
    }
    fn vol(&self, id: Id, t: f64) -> f32 {
        let p = self.app.project();
        p.active().unwrap().strip(id).unwrap().0.float(schemas::track_audio(), "volume", Time::from_secs(t))
    }
}
fn worst(a: &[f32], b: &[f32]) -> f64 {
    // levels of 10 ms, where the gain glides: 0.05 dB
    let lv = |x: &[f32]| -> Vec<f64> { x.chunks(960).map(|c| 10.0 * (c.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / c.len() as f64).max(1e-14).log10()).collect() };
    lv(a).iter().zip(lv(b)).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}
#[test]
fn groups_lie_in_groups() {
    let r = rig("nest");
    let g = |v: Value| v["group"].as_str().unwrap().to_string();
    let a = g(r.run("audio_bus", json!({"op": "group", "sources": ["A1", "A2"], "name": "Dialogue"})));
    let b = g(r.run("audio_bus", json!({"op": "group", "sources": [a, "bus:Speech"], "name": "All"})));
    r.run("param_set", json!({"target": a, "values": {"volume": -4}}));
    r.run("param_set", json!({"target": "group:All", "values": {"volume": -3}}));
    let l = r.list();
    assert_eq!(l["groups"][0]["in"], json!(b));
    assert_eq!(l["groups"][1]["members"], json!(["bus:B1", a]));
    let before = r.sound();
    // mute and solo of the outer one count for all in it
    r.run("audio_bus", json!({"op": "set", "group": b, "values": {"muted": true}}));
    let heard = |l: &Value| -> Vec<bool> { l["tracks"].as_array().unwrap().iter().map(|t| t["heard"] == true).collect() };
    assert_eq!(heard(&r.list()), [false, false, true, false]);
    r.run("audio_bus", json!({"op": "set", "group": b, "values": {"muted": false, "solo": true}}));
    assert_eq!(heard(&r.list()), [true, true, false, true]);
    r.run("audio_bus", json!({"op": "set", "group": b, "values": {"solo": false}}));
    // circles and what is none are refused with words
    for v in [json!({"op": "group", "sources": [b], "group": a}), json!({"op": "group", "sources": [a], "group": a})] {
        assert!(r.refused("audio_bus", v).contains("circle"));
    }
    assert!(r.refused("audio_bus", json!({"op": "set", "group": b, "values": {"group": "Dialogue"}})).contains("circle"));
    assert!(r.refused("audio_bus", json!({"op": "group", "sources": ["group:Nobody"]})).contains("Dialogue"));
    // as a property, out and in again
    r.run("audio_bus", json!({"op": "set", "group": a, "values": {"group": ""}}));
    assert!(r.list()["groups"][0].get("in").is_none());
    r.run("param_set", json!({"target": a, "values": {"group": b}}));
    assert_eq!(r.list()["groups"][0]["in"], json!(b));
    assert!(worst(&before, &r.sound()) < 1e-6);
    // the inner one goes: its members stand under the outer one
    r.run("audio_bus", json!({"op": "group_remove", "group": a}));
    let l = r.list();
    assert_eq!(l["groups"][0]["members"], json!(["track:A1", "track:A2", "bus:B1"]));
    r.run("history", json!({"op": "undo"}));
    assert!(worst(&before, &r.sound()) < 1e-6);
    // a copy of the timeline has groups of its own, as deep
    r.run("timeline", json!({"op": "duplicate"}));
    let p = r.app.project();
    assert!(pn_model::validate::validate(&p).is_empty());
    let copy = p.sequences.values().max_by_key(|s| s.id).unwrap();
    let [x, y] = &copy.vcas[..] else { panic!() };
    assert!(x.vca == y.id && y.vca == 0 && copy.audio[0].feed.vca == x.id && copy.buses[0].feed.vca == y.id && y.id.to_string() != b["group:".len()..]);
    // and the project says it when it is opened again
    let text = serde_json::to_string(&*p).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back.sequences[&copy.id].vcas, copy.vcas);
}
/// What the group does is in the faders, and nothing sounds different.
#[test]
fn a_group_is_put_into_its_members() {
    let r = rig("coalesce");
    let g = |v: Value| v["group"].as_str().unwrap().to_string();
    let inner = g(r.run("audio_bus", json!({"op": "group", "sources": ["A2", "A3"], "name": "Inner"})));
    let outer = g(r.run("audio_bus", json!({"op": "group", "sources": [inner, "A1", "B1"], "name": "Outer"})));
    r.run("param_set", json!({"target": "track:A1", "values": {"volume": -2}}));
    r.run("param_set", json!({"target": inner, "values": {"volume": {"keys": [{"t": 0, "v": -6}, {"t": 2, "v": 2}]}}}));
    r.run("param_set", json!({"target": "track:A3", "values": {"volume": {"keys": [{"t": 0.5, "v": -10, "interp": "bezier"}, {"t": 3, "v": 0}]}}}));
    r.run("param_set", json!({"target": outer, "values": {"volume": {"keys": [{"t": 1, "v": 0}, {"t": 1.5, "v": -12, "interp": "hold"}, {"t": 3, "v": -3}]}}}));
    // (a send before the fader does not go through the group)
    r.run("audio_bus", json!({"op": "add", "name": "Early", "sources": ["A1"], "how": "send", "level": -6}));
    let send = r.list()["tracks"][0]["sends"][0]["send"].as_str().unwrap().to_string();
    r.run("param_set", json!({"target": send, "values": {"pre": true}}));
    let before = r.sound();
    let rev = r.app.engine.doc.snapshot();
    let o = r.run("audio_bus", json!({"op": "coalesce", "group": outer}));
    assert_eq!(o["members"], json!(["track:A1", "bus:B1", inner]));
    let l = r.list();
    let of = |n: &str| l["groups"].as_array().unwrap().iter().find(|x| x["name"] == n).unwrap().clone();
    assert!(of("Outer")["volume"] == 0.0 && of("Outer")["automated"] == false && of("Inner")["automated"] == true, "{l}");
    let d = worst(&before, &r.sound());
    assert!(d < 0.05, "{d} dB");
    r.run("audio_bus", json!({"op": "coalesce", "group": inner}));
    let d = worst(&before, &r.sound());
    assert!(d < 0.05, "{d} dB");
    assert_eq!(r.volume(&inner).to_string().contains("keys"), false);
    assert!(r.vol(20, 2.0) < -13.9 && r.vol(20, 3.5) > -5.1, "{} {}", r.vol(20, 2.0), r.vol(20, 3.5));
    r.run("history", json!({"op": "undo"}));
    r.run("history", json!({"op": "undo"}));
    assert_eq!(r.app.engine.doc.snapshot().sequences, rev.sequences);
    // what would be above the top of a fader is refused, with the strip, and changes nothing
    r.run("param_set", json!({"target": "track:A1", "values": {"volume": 10}}));
    r.run("param_set", json!({"target": outer, "values": {"volume": 6}}));
    let e = r.refused("audio_bus", json!({"op": "coalesce", "group": outer}));
    assert!(e.contains("track:A1") && e.contains("16.0"), "{e}");
    assert_eq!(r.vol(20, 0.0), 10.0);
    let lonely = r.run("audio_bus", json!({"op": "group", "sources": ["A1"], "name": "Lonely"}));
    r.run("audio_bus", json!({"op": "group", "sources": ["A1"], "group": "none"}));
    assert!(r.refused("audio_bus", json!({"op": "coalesce", "group": lonely["group"]})).contains("no members"));
    // the bottom of a group fader is silence, and so are its members after it
    let r = rig("bottom");
    r.run("audio_bus", json!({"op": "group", "sources": ["A1", "A2", "A3", "B1"], "name": "All"}));
    r.run("param_set", json!({"targets": ["track:A1", "track:A2"], "values": {"volume": 12}}));
    r.run("param_set", json!({"target": "group:All", "values": {"volume": -100}}));
    assert!(r.sound().iter().all(|x| *x == 0.0));
    r.run("audio_bus", json!({"op": "coalesce", "group": "All"}));
    assert!(r.sound().iter().all(|x| *x == 0.0));
}
/// What is done so that everything sounds as it did moves nothing that is linked with it, alone and in a batch; that is said. What a person moves afterwards is
/// followed again.
#[test]
fn what_sounds_the_same_is_not_followed() {
    for batch in [false, true] {
        let r = rig("still");
        let g = r.run("audio_bus", json!({"op": "group", "sources": ["A1", "A3"], "name": "g"}))["group"].clone();
        r.run("param_set", json!({"target": g, "values": {"volume": -6}}));
        r.run("audio_bus", json!({"op": "link", "sources": ["A1", "A2", "A3"], "params": ["volume", "eq"]}));
        let before = r.sound();
        let o = match batch {
            false => r.run("audio_bus", json!({"op": "coalesce", "group": g})),
            true => r.run("batch", json!({"ops": [{"tool": "audio_bus", "args": {"op": "coalesce", "group": g}}, {"tool": "track", "args": {"op": "set", "track": "A4", "values": {"name": "four"}}}]})),
        };
        assert!(o.to_string().contains("did not follow") && o.to_string().contains("track:A2"), "{o}");
        let d = worst(&before, &r.sound());
        assert!(d < 0.05, "{d} dB, {batch}");
        assert_eq!([20, 21, 22].map(|i| r.vol(i, 0.0)), [-6.0, 0.0, -6.0]);
        r.run("param_set", json!({"target": "track:A1", "values": {"volume": -4}}));
        assert_eq!([20, 21, 22].map(|i| r.vol(i, 0.0)), [-4.0, 2.0, -4.0]);
        // nothing is said where all of them lie in the group
        let g = r.run("audio_bus", json!({"op": "group", "sources": ["A1", "A2", "A3"], "name": "h"}))["group"].clone();
        r.run("param_set", json!({"target": g, "values": {"volume": -1}}));
        let o = r.run("audio_bus", json!({"op": "coalesce", "group": g}));
        assert!(!o.to_string().contains("did not follow"), "{o}");
        assert_eq!([20, 21, 22].map(|i| r.vol(i, 0.0)), [-5.0, 1.0, -5.0]);
    }
    // a track that is bounced is muted alone
    let r = rig("bounced");
    r.run("audio_bus", json!({"op": "link", "sources": ["A1", "A2", "B1"]}));
    let before = r.sound();
    r.run("audio_process", json!({"op": "bounce", "target": "track:A1"}));
    let s = r.app.project().active().unwrap().clone();
    assert!(s.track(20).unwrap().muted && !s.track(21).unwrap().muted && !s.buses[0].muted);
    let d = worst(&before, &r.sound());
    assert!(d < 0.05, "{d} dB");
}
#[test]
fn linked_controls_move_together() {
    let r = rig("link");
    r.run("param_set", json!({"target": "track:A2", "values": {"volume": -10}}));
    r.run("param_set", json!({"target": "track:A3", "values": {"volume": 11}}));
    let l = r.run("audio_bus", json!({"op": "link", "sources": ["A1", "A2", "A3", "B1"], "params": ["volume", "muted", "compressor"], "name": "Beds"}));
    let id = l["link"].as_str().unwrap().to_string();
    assert_eq!(r.list()["links"], json!([{"link": id, "name": "Beds", "on": true, "members": ["track:A1", "track:A2", "track:A3", "bus:B1"], "params": ["volume", "muted", "compressor"]}]));
    let vols = || [20, 21, 22, 23].map(|i| r.vol(i, 0.0));
    let bus = r.app.project().active().unwrap().buses[0].id;
    // one is moved, all move by as much; what is at its end is said
    let o = r.run("param_set", json!({"target": "track:A1", "values": {"volume": 3}}));
    assert_eq!(vols(), [3.0, -7.0, 12.0, 0.0]);
    assert_eq!(r.vol(bus, 0.0), 3.0);
    assert!(o["warnings"].to_string().contains("track:A3") && o["warnings"].to_string().contains("limit"), "{o}");
    // one step of the history
    r.run("history", json!({"op": "undo"}));
    assert_eq!((vols(), r.vol(bus, 0.0)), ([0.0, -10.0, 11.0, 0.0], 0.0));
    // a rehearsal and a batch say and do the same
    let o = r.run("param_set", json!({"target": "track:A1", "values": {"volume": -1}, "dry_run": true}));
    assert!(o["diff"].to_string().contains("B1") || o["diff"].to_string().contains("bus"), "{o}");
    assert_eq!(vols(), [0.0, -10.0, 11.0, 0.0]);
    r.run("batch", json!({"ops": [{"tool": "param_set", "args": {"target": "track:A1", "values": {"volume": {"add": -1}}}}, {"tool": "param_set", "args": {"target": "track:A1", "values": {"volume": {"add": -1}}}}]}));
    assert_eq!((vols(), r.vol(bus, 0.0)), ([-2.0, -12.0, 9.0, 0.0], -2.0));
    // switches and groups of controls: by the button of one
    r.run("track", json!({"op": "set", "track": "A2", "values": {"muted": true}}));
    r.run("param_set", json!({"target": "bus:B1", "values": {"comp_on": true, "comp_threshold": -30}}));
    let p = r.app.project();
    let s = p.active().unwrap();
    assert!(s.audio[..3].iter().all(|t| t.muted) && s.buses[0].muted && !s.audio[3].muted);
    for id in [20, 21, 22, bus] {
        let a = s.strip(id).unwrap().0;
        assert_eq!((a.float(schemas::track_audio(), "comp_on", Time::ZERO), a.float(schemas::track_audio(), "comp_threshold", Time::ZERO)), (1.0, -30.0), "{id}");
    }
    assert_eq!(s.audio[3].audio.float(schemas::track_audio(), "comp_on", Time::ZERO), 0.0);
    // a ride that is written moves the others as it went
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[1.0, -8.0], [2.0, -2.0], [2.5, -20.0]], "mode": "latch"}));
    for t in [0.2, 1.0, 1.4, 1.9, 2.3, 3.5] {
        assert!((r.vol(21, t) - (r.vol(20, t) - 10.0)).abs() < 0.02, "{t}: {} {}", r.vol(20, t), r.vol(21, t));
    }
    // off for now, changed, a strip out of it, gone
    r.run("audio_bus", json!({"op": "link", "link": "Beds", "on": false}));
    let was = r.vol(21, 0.0);
    r.run("param_set", json!({"target": "track:A1", "values": {"volume": -30}}));
    assert!(r.vol(21, 0.0) == was && r.list()["links"][0]["on"] == false);
    r.run("audio_bus", json!({"op": "link", "link": id, "on": true, "params": ["pan"], "sources": ["A4"]}));
    assert_eq!(r.list()["links"][0]["members"].as_array().unwrap().len(), 5);
    r.run("param_set", json!({"target": "track:A4", "values": {"pan": 40}}));
    assert_eq!(r.app.project().active().unwrap().audio[0].audio.float(schemas::track_audio(), "pan", Time::ZERO), 40.0);
    r.run("audio_bus", json!({"op": "unlink", "link": id, "sources": ["A4", "B1", "A3"]}));
    assert_eq!(r.list()["links"][0]["members"], json!(["track:A1", "track:A2"]));
    // what cannot be is refused
    assert!(r.refused("audio_bus", json!({"op": "link", "sources": ["A1"]})).contains("two strips"));
    let e = r.refused("audio_bus", json!({"op": "link", "link": id, "params": ["loudness"]}));
    assert!(e.contains("loudness") && e.contains("compressor"), "{e}");
    assert!(r.refused("audio_bus", json!({"op": "unlink", "link": id, "sources": ["A4"]})).contains("not in"));
    assert!(r.refused("audio_bus", json!({"op": "unlink", "link": "Nobody"})).contains("Beds"));
    // a track that goes leaves it; one strip alone is none
    r.run("audio_bus", json!({"op": "unlink", "link": id, "sources": ["A2"]}));
    assert_eq!(r.list()["links"], json!([]));
    while r.app.engine.doc.undo() {}
    assert!(r.app.project().active().unwrap().linked.is_empty());
}
