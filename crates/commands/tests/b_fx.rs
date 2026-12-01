//! Presets of effects (fx-presets) and effects of tracks, timelines and grade groups (fx-on-tracks), through commands and in pictures.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig(Arc<App>);
impl Rig {
    /// Two shots of a generator on V1 (2 s each), a smaller one on V2 over the second half.
    fn new() -> Rig {
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let shot = |id: Id, g: &str, at: i64, dur: i64| Clip { id, name: format!("Shot {id}"), kind: ClipKind::Generator, generator: g.into(), start: Time::SECOND * at, dur: Time::SECOND * dur, ..Default::default() };
        let mut top = shot(53, "color_checker", 1, 2);
        top.video.set_json(schemas::clip_video(), "zoom", &json!([0.5, 0.5]), None).unwrap();
        top.video.set_json(schemas::clip_video(), "position", &json!([80, 40]), None).unwrap();
        let v = |id: Id, clips: Vec<Clip>| Arc::new(Track { id, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
        p.active_sequence = p.add_sequence(Sequence {
            name: "T".into(),
            width: 320,
            height: 180,
            rate: FrameRate::new(25, 1),
            video: vec![v(5, vec![shot(51, "smpte_bars", 0, 2), shot(52, "noise", 2, 2)]), v(6, vec![top])],
            audio: vec![Arc::new(Track { id: 7, kind: TrackKind::Audio, ..Default::default() })],
            ..Default::default()
        });
        Rig(App::new(Engine::with(Document::new(p))))
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.0.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    /// One step that one undo takes back, to the byte.
    #[track_caller]
    fn step(&self, tool: &str, a: Value) -> Value {
        let before = self.bytes();
        let out = self.ok(tool, a.clone());
        let after = self.bytes();
        assert!(before != after, "{tool} {a} changed nothing");
        self.ok("history", json!({"op": "undo"}));
        assert!(self.bytes() == before, "{tool} {a}: undo is not exact");
        self.ok("history", json!({"op": "redo"}));
        assert!(self.bytes() == after, "{tool} {a}: redo is not exact");
        out
    }
    fn p(&self) -> ProjectRef {
        self.0.engine.doc.snapshot()
    }
    fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&*self.p()).unwrap()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.p().active().unwrap().clip(id).unwrap().clone()
    }
    fn picture(&self, t: f64, output: &str) -> Vec<[f32; 4]> {
        self.of(&self.p().active().unwrap().clone(), t, output)
    }
    fn of(&self, q: &SequenceRef, t: f64, output: &str) -> Vec<[f32; 4]> {
        let o = pn_render::RenderOpts { exact: true, output: Some(output.into()), ..pn_render::RenderOpts::new(320, 180) };
        self.0.engine.render_frame(q, Time::from_secs(t), &o).unwrap().px
    }
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(x, y)| (0..4).map(move |k| (x[k] - y[k]).abs())).fold(0.0, f32::max)
}
fn bare(e: &Effect) -> Effect {
    Effect { id: 0, masks: e.masks.iter().map(|m| Arc::new(vector::VShape { id: 0, ..(**m).clone() })).collect(), ..e.clone() }
}
/// Three effects with keyframes, an outline that moves, and one that is off.
fn stack(r: &Rig, clip: &str) -> Vec<String> {
    let add = |v: Value| r.ok("fx", v)["fx"][0].as_str().unwrap().to_string();
    let a = add(json!({"op": "add", "target": clip, "type": "gaussian_blur", "values": {"radius": {"keys": [{"t": 0, "v": 0}, {"t": 1, "v": 30, "interp": "bezier", "ease": [0.3, 0, 0.1, 1]}]}}}));
    if clip.starts_with("clip:") {
        r.ok("mask", json!({"op": "add", "target": a, "shape": "ellipse", "feather": [0, 12]}));
        r.ok("mask", json!({"op": "place", "target": a, "values": {"track_pos": {"keys": [{"t": 0.2, "v": [0, 0]}, {"t": 0.8, "v": [0.2, 0.1]}]}}}));
    }
    let b = add(json!({"op": "add", "target": clip, "type": "vignette", "values": {"amount": 70}}));
    r.ok("fx", json!({"op": "disable", "fx": b}));
    let c = add(json!({"op": "add", "target": clip, "type": "split_tone", "values": {"balance": -40, "shadows": "#103060"}}));
    vec![a, b, c]
}
#[test]
fn a_stack_of_effects_is_kept_and_comes_back_whole() {
    let _home = pn_base::Home::new();
    let r = Rig::new();
    let ids = stack(&r, "clip:51");
    let own = r.ok("library", json!({"op": "save", "from": "clip:51", "kind": "fx", "name": "Dream"}));
    assert_eq!((own["kind"].as_str(), own["effects"].as_array().map(Vec::len)), (Some("fx"), Some(3)), "{own}");
    let key = own["key"].as_str().unwrap().to_string();
    // on another clip it is what it was, with ids of its own
    let o = r.step("fx", json!({"op": "add", "target": "clip:53", "type": key}));
    assert_eq!(o["fx"].as_array().unwrap().len(), 3, "{o}");
    let (a, b) = (r.clip(51), r.clip(53));
    assert_eq!(a.fx.iter().map(bare).collect::<Vec<_>>(), b.fx.iter().map(bare).collect::<Vec<_>>());
    assert!(a.fx.iter().zip(&b.fx).all(|(x, y)| x.id != y.id) && a.fx[0].masks[0].id != b.fx[0].masks[0].id && validate::validate(&r.p()).is_empty());
    assert!(b.fx[0].params.animated("radius") && b.fx[0].mask_params.animated("track_pos") && !b.fx[1].enabled);
    // keyframes count from the beginning of what is seen: a clip whose head was cut off has them at its head
    r.ok("trim", json!({"op": "resize", "clip": "clip:52", "edge": "head", "to": "00:00:02:10"}));
    let c = r.clip(52);
    let head = c.local_time(c.start);
    assert_eq!(head, Time::from_secs(0.4));
    r.ok("fx", json!({"op": "add", "target": "clip:52", "type": key}));
    let e = r.clip(52).fx[0].clone();
    let t = |e: &Effect, id: &str| e.params.keys(id).unwrap().iter().map(|k| k.t).collect::<Vec<_>>();
    assert_eq!(t(&e, "radius"), vec![head, head + Time::SECOND], "from the head of the clip");
    // and saved from there it is the same preset again
    let again = r.ok("library", json!({"op": "save", "from": "clip:52", "kind": "fx", "name": "Dream again"}));
    assert_eq!(again["effects"], own["effects"]);
    // single effects bring their keyframes too, and are one value set
    let one = r.ok("library", json!({"op": "save", "from": ids[2], "name": "Teal"}));
    assert!(one.get("effects").is_none() && one["values"]["balance"].as_f64() == Some(-40.0), "{one}");
    let blur = r.ok("library", json!({"op": "save", "from": ids[0], "name": "Breath"}));
    assert_eq!(blur["effects"].as_array().map(Vec::len), Some(1), "an outline makes it more than its values: {blur}");
    let plain = r.ok("fx", json!({"op": "add", "target": "clip:51", "type": "glow", "values": {"intensity": {"keys": [{"t": 0, "v": 0}, {"t": 1, "v": 120}]}}}))["fx"][0].as_str().unwrap().to_string();
    let glow = r.ok("library", json!({"op": "save", "from": plain, "name": "Pulse"}));
    assert_eq!(glow["values"]["intensity"]["keys"].as_array().map(Vec::len), Some(2), "{glow}");
    // what a call says goes over the one, and is refused for many
    let o = r.ok("fx", json!({"op": "add", "target": "clip:53", "type": one["key"], "values": {"balance": 10}}));
    let id: Id = o["fx"][0].as_str().unwrap()[3..].parse().unwrap();
    let e = r.clip(53).fx.iter().find(|e| e.id == id).unwrap().clone();
    assert_eq!(e.params.value(schemas::video_fx("split_tone").unwrap(), "balance", Time::ZERO)[0], 10.0);
    assert!(r.no("fx", json!({"op": "add", "target": "clip:53", "type": key, "values": {"radius": 3}})).contains("stack of 3"));
    assert!(r.no("library", json!({"op": "set", "keys": [key], "values": {"radius": 3}})).contains("stack"));
    assert!(r.no("library", json!({"op": "save", "from": "clip:53", "kind": "afx", "name": "x"})).contains("no effects of its sound"));
    assert!(r.no("library", json!({"op": "save", "from": "track:A1", "name": "x"})).contains("no effects"));
    // of a track and of the timeline they count from its beginning
    stack(&r, "track:V2");
    let t = r.ok("library", json!({"op": "save", "from": "track:V2", "name": "Track"}));
    assert_eq!(t["effects"].as_array().map(Vec::len), Some(3), "{t}");
    r.ok("fx", json!({"op": "clear", "target": "track:V2"}));
    let e = r.no("fx", json!({"op": "add", "target": "track:A1", "type": key}));
    assert!(e.contains("is a track of sound"), "{e}");
    // a copy has all of it, a removed one comes back with all of it
    let copy = r.ok("library", json!({"op": "duplicate", "keys": [key]}))["made"][0].as_str().unwrap().to_string();
    r.ok("library", json!({"op": "remove", "keys": [copy]}));
    r.ok("library", json!({"op": "restore", "keys": [copy]}));
    let list = r.ok("library", json!({"op": "list", "kind": "fx"}));
    let of = |k: &str| list["own"].as_array().unwrap().iter().find(|o| o["key"] == k).unwrap().clone();
    assert_eq!(of(&copy)["effects"], of(&key)["effects"]);
}
#[test]
fn presets_go_to_another_mac_in_a_file() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b_fx");
    std::fs::create_dir_all(&dir).unwrap();
    let path = |n: &str| dir.join(format!("{n}-{}.pouncepresets", std::process::id())).to_string_lossy().to_string();
    let file = path("mine");
    let (effects, stored) = {
        let _home = pn_base::Home::new();
        let r = Rig::new();
        let ids = stack(&r, "clip:51");
        let a = r.ok("library", json!({"op": "save", "from": "clip:51", "kind": "fx", "name": "Dream"}))["key"].clone();
        let b = r.ok("library", json!({"op": "save", "from": ids[2], "name": "Teal"}))["key"].clone();
        let t = r.ok("library", json!({"op": "save", "type": "title:neon", "values": {"size": 80}, "name": "Sign"}))["key"].clone();
        r.ok("library", json!({"op": "default", "keys": [b]}));
        let before = r.bytes();
        r.ok("library", json!({"op": "export", "keys": [a, b, t], "path": file}));
        assert!(r.bytes() == before, "a file of presets changes no project");
        assert!(r.no("library", json!({"op": "export", "keys": [a], "path": file})).contains("exists"), "it is not written over unasked");
        r.ok("library", json!({"op": "export", "keys": [a, b, t], "path": file, "overwrite": true}));
        assert!(r.no("library", json!({"op": "export", "keys": ["fx:glow"], "path": path("no")})).contains("delivered"));
        (r.clip(51).fx.iter().map(bare).collect::<Vec<_>>(), pn_engine::library::shelf().own.clone())
    };
    {
        let _home = pn_base::Home::new();
        let r = Rig::new();
        let o = r.ok("library", json!({"op": "import", "path": file}));
        let keys: Vec<String> = o["made"].as_array().unwrap().iter().map(|x| x["key"].as_str().unwrap().to_string()).collect();
        // as stored, whatever their numbers
        let now = pn_engine::library::shelf();
        let same = |x: &pn_engine::library::Own| pn_engine::library::Own { id: 0, ..x.clone() };
        assert_eq!(now.own.iter().map(same).collect::<Vec<_>>(), stored.iter().map(same).collect::<Vec<_>>());
        r.ok("fx", json!({"op": "add", "target": "clip:53", "type": keys[0]}));
        assert_eq!(r.clip(53).fx.iter().map(bare).collect::<Vec<_>>(), effects);
        // defaults only when they are asked for
        assert!(now.defaults.is_empty());
        r.ok("library", json!({"op": "import", "path": file, "defaults": true}));
        assert_eq!(pn_engine::library::shelf().default_of("fx:split_tone").map(|o| o.name.clone()).as_deref(), Some("Teal 2"), "names stay apart");
        let n = pn_engine::library::shelf().own.len();
        // what does not fit comes in as a whole or not at all
        for (name, text, says) in [
            ("later", r#"{"pounce":"presets","version":9,"presets":[]}"#, "later"),
            ("other", r#"{"pounce":"template","version":1}"#, "no file of presets"),
            ("empty", r#"{"pounce":"presets","version":1,"presets":[]}"#, "no presets"),
            ("gone", r#"{"pounce":"presets","version":1,"presets":[{"name":"ok","kind":"fx","base":"glow"},{"name":"x","kind":"fx","base":"none_such"}]}"#, "none_such"),
            ("value", r#"{"pounce":"presets","version":1,"presets":[{"name":"x","kind":"fx","base":"glow","values":{"radios":3}}]}"#, "radios"),
            ("text", "not json", "no file of presets"),
        ] {
            std::fs::write(path(name), text).unwrap();
            let e = r.no("library", json!({"op": "import", "path": path(name)}));
            assert!(e.contains(says), "{name}: {e}");
            std::fs::remove_file(path(name)).unwrap();
        }
        assert_eq!(pn_engine::library::shelf().own.len(), n, "nothing came in");
    }
    std::fs::remove_file(&file).unwrap();
}
#[test]
fn an_effect_starts_with_its_default() {
    let _home = pn_base::Home::new();
    let r = Rig::new();
    let s = schemas::video_fx("vignette").unwrap();
    let key = r.ok("library", json!({"op": "save", "type": "fx:vignette", "values": {"amount": 33, "feather": 90}, "name": "Mine"}))["key"].clone();
    let added = |r: &Rig, v: Value| {
        let o = r.ok("fx", v);
        let id: Id = o["fx"][0].as_str().unwrap()[3..].parse().unwrap();
        (o, r.clip(51).fx.iter().find(|e| e.id == id).unwrap().params.clone())
    };
    let plain = json!({"op": "add", "target": "clip:51", "type": "vignette"});
    let (o, p) = added(&r, plain.clone());
    assert!(o.get("default").is_none() && p.is_empty());
    assert_eq!(r.ok("library", json!({"op": "default", "keys": [key]}))["defaults"], json!({"fx:vignette": key}));
    let (o, p) = added(&r, plain.clone());
    assert_eq!((o["default"].clone(), p.value(s, "amount", Time::ZERO)[0], p.value(s, "feather", Time::ZERO)[0]), (key.clone(), 33.0, 90.0), "and it is said");
    // what the call says goes over it
    let (_, p) = added(&r, json!({"op": "add", "target": "clip:51", "type": "vignette", "values": {"amount": -20}}));
    assert_eq!((p.value(s, "amount", Time::ZERO)[0], p.value(s, "feather", Time::ZERO)[0]), (-20.0, 90.0));
    // the list shows it; a removed preset is no default, and put back it is again
    let of = |r: &Rig| r.ok("library", json!({"op": "list", "kind": "fx"}))["own"].as_array().unwrap().iter().any(|o| o["default"] == true);
    assert!(of(&r));
    r.ok("library", json!({"op": "remove", "keys": [key]}));
    assert!(added(&r, plain.clone()).1.is_empty());
    r.ok("library", json!({"op": "restore", "keys": [key]}));
    assert_eq!(added(&r, plain.clone()).1.value(s, "amount", Time::ZERO)[0], 33.0);
    // as delivered again
    r.ok("library", json!({"op": "default", "keys": ["fx:vignette"]}));
    assert!(added(&r, plain).1.is_empty() && !of(&r));
    // a stack and what is no effect are refused
    stack(&r, "clip:53");
    let many = r.ok("library", json!({"op": "save", "from": "clip:53", "kind": "fx", "name": "Many"}))["key"].clone();
    assert!(r.no("library", json!({"op": "default", "keys": [many]})).contains("stack of 3"));
    let t = r.ok("library", json!({"op": "save", "type": "title:neon", "name": "Sign"}))["key"].clone();
    assert!(r.no("library", json!({"op": "default", "keys": [t]})).contains("title"));
    assert!(r.no("library", json!({"op": "default", "keys": ["transition:wipe"]})).contains("no effect"));
}

// ------------------------------------------------------------------ fx-on-tracks
/// The stack of the tests: what looks around, what is keyed in timeline time, what paints.
const STACK: [&str; 4] = ["gaussian_blur", "vignette", "split_tone", "glow"];
fn values(id: &str) -> Value {
    match id {
        // in seconds of the timeline
        "gaussian_blur" => json!({"radius": {"keys": [{"t": 0.5, "v": 2}, {"t": 3.5, "v": 40}]}}),
        "vignette" => json!({"amount": {"keys": [{"t": 1, "v": 0}, {"t": 2, "v": 90}]}}),
        "split_tone" => json!({"strength": 80}),
        _ => json!({"intensity": 60}),
    }
}
fn put(r: &Rig, target: &str) -> Vec<String> {
    STACK.iter().map(|k| r.ok("fx", json!({"op": "add", "target": target, "type": k, "values": values(k)}))["fx"][0].as_str().unwrap().to_string()).collect()
}
const TIMES: [f64; 5] = [0.2, 1.0, 1.52, 2.4, 3.6];
#[test]
fn effects_of_a_timeline_are_those_of_an_adjustment_clip() {
    for output in ["rec709", "pq", "hlg"] {
        let (a, b) = (Rig::new(), Rig::new());
        let plain: Vec<_> = TIMES.map(|t| a.picture(t, output)).to_vec();
        let ids = put(&a, "timeline");
        let o = b.ok("place", json!({"source": {"kind": "adjustment", "duration": "4"}, "mode": "on_top", "at": "0"}));
        put(&b, o["video"][0].as_str().unwrap());
        for (t, bare) in TIMES.iter().zip(&plain) {
            let (x, y) = (a.picture(*t, output), b.picture(*t, output));
            assert_eq!(far(&x, &y), 0.0, "{output} at {t}");
            assert!(far(&x, bare) > 0.02, "{output} at {t}: nothing happened");
        }
        // bypass: one, then all
        a.ok("fx", json!({"op": "disable", "fx": ids[0]}));
        b.ok("fx", json!({"op": "disable", "fx": format!("fx:{}", b.p().active().unwrap().video[2].clips[0].fx[0].id)}));
        assert_eq!(far(&a.picture(2.4, output), &b.picture(2.4, output)), 0.0);
        a.ok("fx", json!({"op": "disable", "fxs": ids}));
        assert!(TIMES.iter().zip(&plain).all(|(t, p)| far(&a.picture(*t, output), p) == 0.0), "off is off");
    }
}
#[test]
fn effects_of_a_track_work_on_what_it_shows() {
    // V1 alone: an adjustment clip over it
    let (a, b) = (Rig::new(), Rig::new());
    for r in [&a, &b] {
        r.ok("edit", json!({"op": "delete", "clips": ["clip:53"]}));
    }
    let plain = a.picture(2.4, "rec709");
    put(&a, "track:V1");
    let o = b.ok("place", json!({"source": {"kind": "adjustment", "duration": "4"}, "mode": "overwrite", "at": "0", "track": "V2"}));
    put(&b, o["video"][0].as_str().unwrap());
    for (t, output) in TIMES.iter().flat_map(|t| ["rec709", "pq", "hlg"].map(|o| (*t, o))) {
        let (x, y) = (a.picture(t, output), b.picture(t, output));
        assert!(far(&x, &y) < 2e-3, "{output} at {t}: {}", far(&x, &y));
    }
    assert!(far(&a.picture(2.4, "rec709"), &plain) > 0.02);
    // V2 is a smaller picture: V1 is not touched where that is not, and the effect goes beyond its edge
    let r = Rig::new();
    let plain = r.picture(1.5, "rec709");
    r.ok("fx", json!({"op": "add", "target": "track:V2", "type": "invert"}));
    let x = r.picture(1.5, "rec709");
    let inside = |i: usize| ((81 + 80)..(80 + 160 + 79)).contains(&(i % 320)) && ((46 + 40)..(45 + 90 + 39)).contains(&(i / 320));
    let (mut inner, mut outer) = (0, 0);
    for (i, (p, q)) in plain.iter().zip(&x).enumerate() {
        let same = (0..3).all(|k| (p[k] - q[k]).abs() < 1e-3);
        if inside(i) {
            inner += (!same) as u32
        } else if (i % 320) < 158 || (i / 320) < 84 {
            assert!(same, "{},{} is of V1", i % 320, i / 320);
            outer += 1
        }
    }
    assert!(inner > 9000 && outer > 30000, "{inner} {outer}");
    // a track that is hidden, or has nothing there, shows nothing
    r.ok("track", json!({"op": "set", "track": "V2", "values": {"muted": true}}));
    let hidden = r.picture(1.5, "rec709");
    r.ok("fx", json!({"op": "clear", "target": "track:V2"}));
    assert_eq!(far(&r.picture(1.5, "rec709"), &hidden), 0.0);
}
#[test]
fn effects_of_a_group_come_after_those_of_its_clips() {
    let (a, b) = (Rig::new(), Rig::new());
    for r in [&a, &b] {
        r.ok("edit", json!({"op": "delete", "clips": ["clip:53"]}));
        r.ok("fx", json!({"op": "add", "target": "clip:51", "type": "posterize"}));
    }
    let o = a.ok("grade_group", json!({"op": "add", "clips": ["clip:51", "clip:52"], "name": "Scene"}));
    let group = o["group"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    put(&a, &group);
    let o = b.ok("place", json!({"source": {"kind": "adjustment", "duration": "4"}, "mode": "overwrite", "at": "0", "track": "V2"}));
    put(&b, o["video"][0].as_str().unwrap());
    for (t, output) in TIMES.iter().flat_map(|t| ["rec709", "pq", "hlg"].map(|o| (*t, o))) {
        let (x, y) = (a.picture(t, output), b.picture(t, output));
        assert!(far(&x, &y) < 4e-3, "{output} at {t}: {}", far(&x, &y));
    }
    // a clip that leaves the group leaves them
    a.ok("grade_group", json!({"op": "remove", "clips": ["clip:52"]}));
    let plain = Rig::new();
    plain.ok("edit", json!({"op": "delete", "clips": ["clip:53"]}));
    assert_eq!(far(&a.picture(2.4, "rec709"), &plain.picture(2.4, "rec709")), 0.0);
}
#[test]
fn delivered_presets_are_an_effect_with_their_values() {
    let _home = pn_base::Home::new();
    let r = Rig::new();
    let l = r.ok("library", json!({"op": "list", "kind": "fx"}));
    assert_eq!(l["delivered"].as_array().map(Vec::len), Some(schemas::FX_PRESETS.len()));
    for p in schemas::FX_PRESETS {
        let o = r.step("fx", json!({"op": "add", "target": "clip:51", "type": p.id}));
        let id: Id = o["fx"][0].as_str().unwrap()[3..].parse().unwrap();
        let e = r.clip(51).fx.iter().find(|e| e.id == id).unwrap().clone();
        let s = schemas::video_fx(p.fx()).unwrap();
        assert_eq!(e.kind, p.fx());
        for d in s.defs {
            let want = p.values.iter().find(|v| v.0 == d.id).map(|v| v.1);
            assert_eq!(e.params.value(s, d.id, Time::ZERO)[0], want.unwrap_or(d.def[0]), "{}: {}", p.id, d.id);
        }
    }
    // with a value of the call over it, by its key too
    let o = r.ok("fx", json!({"op": "add", "target": "clip:52", "type": "fx:film_grain/mono_400", "values": {"amount": 5}}));
    let id = o["fx"][0].as_str().unwrap().to_string();
    let v = r.ok("param_get", json!({"target": id}))["values"].clone();
    assert_eq!((v["amount"].as_f64(), v["size"].as_f64()), (Some(5.0), Some(1.8)), "{v}");
    assert!(r.no("fx", json!({"op": "add", "target": "clip:52", "type": "film_grain/none"})).contains("film_grain/none"));
    // they stay as they are delivered; a copy is one's own
    let key = "fx:film_look/album";
    assert!(r.no("library", json!({"op": "set", "keys": [key], "values": {"grain": 1}})).contains("duplicate"));
    assert!(r.no("library", json!({"op": "remove", "keys": [key]})).contains("built in"));
    assert!(r.no("library", json!({"op": "default", "keys": [key]})).contains("duplicate"));
    assert!(r.no("library", json!({"op": "export", "keys": [key], "path": "/tmp/never.pouncepresets"})).contains("delivered"));
    let made = r.ok("library", json!({"op": "duplicate", "keys": [key], "name": "Mine"}))["made"][0].as_str().unwrap().to_string();
    assert!(made.starts_with("own:"));
    r.ok("library", json!({"op": "set", "keys": [made], "values": {"grain": 1}}));
    let o = r.ok("library", json!({"op": "list", "kind": "fx"}))["own"][0].clone();
    assert_eq!((o["values"]["grain"].as_f64(), o["values"]["fade"].as_f64()), (Some(1.0), None.or(o["values"]["fade"].as_f64())), "{o}");
}
#[test]
fn effects_that_are_no_clips_are_effects_like_the_others() {
    let r = Rig::new();
    let group = r.ok("grade_group", json!({"op": "add", "clips": ["clip:52"], "name": "Scene"}))["group"].as_str().unwrap().to_string();
    for target in ["timeline", "track:V2", "V1", &group] {
        let o = r.step("fx", json!({"op": "add", "target": target, "type": "gaussian_blur", "values": {"radius": 10}}));
        let id = o["fx"][0].as_str().unwrap().to_string();
        let l = r.ok("fx", json!({"op": "list", "target": target}));
        assert_eq!(l["effects"][0]["video"][0]["fx"], json!(id), "{target}: {l}");
        // values and keyframes, at timeline times
        r.step("param_set", json!({"target": id, "values": {"radius": 22}}));
        assert_eq!(r.ok("param_get", json!({"target": id}))["values"]["radius"].as_f64(), Some(22.0), "{target}");
        r.step("keyframe", json!({"op": "add", "target": id, "param": "radius", "at": "00:00:01:00", "value": 5}));
        r.step("keyframe", json!({"op": "add", "target": id, "param": "radius", "at": "00:00:03:00", "value": 25}));
        let k = r.ok("keyframe", json!({"op": "list", "target": id, "param": "radius"}));
        assert!(k.to_string().contains("3.0") || k.to_string().contains("00:00:03:00"), "{target}: {k}");
        assert_eq!(r.ok("param_get", json!({"target": id, "at": "00:00:02:00"}))["values"]["radius"]["now"].as_f64(), Some(15.0), "{target}: in timeline time");
        r.step("fx", json!({"op": "disable", "fx": id}));
        r.step("fx", json!({"op": "enable", "fx": id}));
        let second = r.ok("fx", json!({"op": "add", "target": target, "type": "sharpen", "index": 0}))["fx"][0].as_str().unwrap().to_string();
        r.step("fx", json!({"op": "reorder", "fx": second, "index": 1}));
        // an outline in which it works, in timeline time as well
        r.step("mask", json!({"op": "add", "target": id, "shape": "ellipse"}));
        r.step("mask", json!({"op": "place", "target": id, "values": {"track_pos": [0.1, 0]}, "key": true, "at": "00:00:02:00"}));
        let m = r.ok("mask", json!({"op": "get", "target": id}));
        assert_eq!((m["shapes"].as_array().map(Vec::len), m["place"]["track_pos"]["keys"][0]["t"].as_f64()), (Some(1), Some(2.0)), "{target}: {m}");
        assert!(r.no("mask", json!({"op": "add", "target": "fx:99999", "shape": "ellipse"})).contains("fx:99999"));
        // its switch is an own property like that of any other
        r.step("param_set", json!({"target": id, "values": {"enabled": false}}));
        assert_eq!(r.ok("param_get", json!({"target": id}))["own"]["values"]["enabled"], json!(false), "{target}");
        r.step("param_set", json!({"target": id, "values": {"enabled": true}}));
        // onto a clip and back
        r.step("fx", json!({"op": "copy", "fx": second, "target": "clip:51"}));
        r.step("fx", json!({"op": "reset", "fx": id}));
        assert!(validate::validate(&r.p()).is_empty(), "{target}: {:?}", validate::validate(&r.p()));
    }
    // a copy of the timeline has them with ids of its own, and shows the same
    let q = r.p().active().unwrap().clone();
    let o = r.step("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{}", q.id)}));
    let id: Id = o["timeline"].as_str().unwrap()[9..].parse().unwrap();
    let copy = r.p().seq(id).unwrap().clone();
    assert_eq!((copy.fx.len(), copy.video[0].fx.len(), copy.video[1].fx.len()), (2, 2, 2));
    assert!(copy.picture_fx().zip(q.picture_fx()).all(|(x, y)| x.id != y.id && x.kind == y.kind) && validate::validate(&r.p()).is_empty());
    assert_eq!(far(&r.of(&copy, 2.4, "rec709"), &r.of(&q, 2.4, "rec709")), 0.0);
    // a timeline inside of another one brings them along
    let mut p = (*r.p()).clone();
    let outer = p.add_sequence(Sequence {
        width: 320,
        height: 180,
        rate: FrameRate::new(25, 1),
        video: vec![Arc::new(Track { id: 900, clips: vec![Arc::new(Clip { id: 901, kind: ClipKind::Compound, sequence: q.id, dur: Time::SECOND * 4, ..Default::default() })], ..Default::default() })],
        ..Default::default()
    });
    let app = Rig(App::new(Engine::with(Document::new(p))));
    let o = app.p().seq(outer).unwrap().clone();
    assert!(far(&app.of(&o, 2.4, "rec709"), &r.of(&q, 2.4, "rec709")) < 4e-3, "{}", far(&app.of(&o, 2.4, "rec709"), &r.of(&q, 2.4, "rec709")));
    // a track that is duplicated has them, files keep them
    let n = r.ok("track", json!({"op": "duplicate", "track": "V2"}));
    assert!(validate::validate(&r.p()).is_empty() && r.p().active().unwrap().video.iter().filter(|t| t.fx.len() == 2).count() == 3, "{n}");
    let text = serde_json::to_string(&*r.p()).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    assert!(back.active().unwrap().fx == r.p().active().unwrap().fx && back.groups == r.p().groups);
    // what does not apply is refused with a reason
    for (target, kind, says) in [
        ("timeline", "compressor", "sound"),
        ("track:V1", "compressor", "picture"),
        ("track:A1", "gaussian_blur", "sound"),
        ("master", "gaussian_blur", "target=timeline"),
        (&group[..], "compressor", "sound"),
        ("timeline:77777", "gaussian_blur", "77777"),
    ] {
        let e = r.no("fx", json!({"op": "add", "target": target, "type": kind}));
        assert!(e.contains(says), "{target} {kind}: {e}");
    }
    // cleared, there are none
    let with: Vec<String> = r.p().active().unwrap().video.iter().enumerate().filter(|t| !t.1.fx.is_empty()).map(|t| format!("track:V{}", t.0 + 1)).collect();
    for target in with.iter().map(String::as_str).chain(["timeline", &group]) {
        r.step("fx", json!({"op": "clear", "target": target}));
    }
    assert!(with.len() > 1 && r.p().active().unwrap().picture_fx().next().is_none() && r.p().groups.iter().all(|g| g.fx.is_empty()));
}

// ------------------------------------------------------------------ fx-pip-collage
/// How much of each pixel something covers: the part of the frame where `px` is not the ground.
fn covered(px: &[[f32; 4]], on: impl Fn([f32; 4]) -> f64) -> ([f64; 4], f64) {
    let (mut b, mut n) = ([f64::MAX, f64::MAX, 0.0f64, 0.0f64], 0.0);
    for (i, c) in px.iter().enumerate() {
        let w = on(*c);
        n += w;
        if w > 0.5 {
            let (x, y) = ((i % 320) as f64, (i / 320) as f64);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0), b[3].max(y + 1.0)]
        }
    }
    (b, n)
}
/// Four plain clips in a row on V1, 2 s each, red, green, blue, white.
fn four() -> Rig {
    let r = Rig::new();
    r.ok("edit", json!({"op": "delete", "clips": ["clip:51", "clip:52", "clip:53"]}));
    for (i, c) in ["#ff0000", "#00ff00", "#0000ff", "#ffffff"].iter().enumerate() {
        r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2", "params": {"color": c}}, "mode": "overwrite", "at": format!("00:00:0{}:00", i * 2), "track": "V1"}));
    }
    r
}
fn ids(r: &Rig) -> Vec<String> {
    let q = r.p().active().unwrap().clone();
    let mut v: Vec<(Time, Id)> = q.video.iter().flat_map(|t| &t.clips).map(|c| (c.start, c.id)).collect();
    v.sort();
    v.iter().map(|x| format!("clip:{}", x.1)).collect()
}
/// Tiles are where the arithmetic has them, to the pixel: in the answer, and in the picture of SDR and HDR.
#[test]
fn a_collage_is_its_tiles() {
    let r = four();
    let v = ids(&r);
    // 320 x 180: spacing 12 and margin 24 at 1080 lines are 2 and 4 pixels
    let o = r.step("fx", json!({"op": "collage", "clips": v, "values": {"layout": "2x2", "spacing": 12, "margin": 24}}));
    let (w, h) = ((320.0 - 8.0 - 2.0) / 2.0, (180.0 - 8.0 - 2.0) / 2.0);
    let want: Vec<[f64; 4]> = (0..4).map(|i| [4.0 + (i % 2) as f64 * (w + 2.0), 4.0 + (i / 2) as f64 * (h + 2.0), w, h]).collect();
    for (i, t) in o["tiles"].as_array().unwrap().iter().enumerate() {
        assert_eq!(t["clip"], json!(v[i]));
        (0..4).for_each(|k| assert!((t["rect"][k].as_f64().unwrap() - want[i][k]).abs() < 1e-3, "{t} {:?}", want[i]));
    }
    assert!(validate::validate(&r.p()).is_empty());
    // all of them play from the first one's beginning to the end of the shortest, each on its own track
    let q = r.p().active().unwrap().clone();
    let on: Vec<(usize, Time, Time)> = v.iter().map(|c| q.video.iter().enumerate().find_map(|(i, t)| t.clips.iter().find(|x| format!("clip:{}", x.id) == *c).map(|x| (i, x.start, x.end()))).unwrap()).collect();
    assert!(on.iter().all(|x| (x.1, x.2) == (Time::ZERO, Time::SECOND * 2)), "{on:?}");
    assert_eq!(on.iter().map(|x| x.0).collect::<std::collections::BTreeSet<_>>().len(), 4);
    for output in ["rec709", "pq"] {
        let px = r.picture(1.0, output);
        for (i, t) in want.iter().enumerate() {
            // which of the four colours a pixel has
            let is = |c: [f32; 4]| {
                let m = c[0].max(c[1]).max(c[2]);
                let hit = match i {
                    0 => c[0] > 0.9 * m && c[1] < 0.7 * m && c[2] < 0.7 * m,
                    1 => c[1] > 0.9 * m && c[0] < 0.9 * m && c[2] < 0.8 * m,
                    2 => c[2] > 0.9 * m && c[0] < 0.8 * m && c[1] < 0.8 * m,
                    _ => c[0] > 0.95 * m && c[1] > 0.95 * m && c[2] > 0.95 * m,
                };
                (m > 0.3 && hit) as u8 as f64
            };
            let (b, n) = covered(&px, is);
            assert_eq!((b, n), ([t[0], t[1], t[0] + t[2], t[1] + t[3]], t[2] * t[3]), "{output}, tile {i}");
        }
        // between them there is nothing
        let black = covered(&px, |c| (c[0].max(c[1]).max(c[2]) < 0.02) as u8 as f64).1;
        assert_eq!(black, 320.0 * 180.0 - 4.0 * w * h, "{output}");
    }
    // again with another grid: what was made is replaced, and five places take four in a row and a half
    r.step("fx", json!({"op": "collage", "clips": v, "values": {"layout": "3x2", "spacing": 0, "sync": false}}));
    let px = r.picture(1.0, "rec709");
    let (b, _) = covered(&px, |c| (c[0] > 0.9 && c[1] > 0.9 && c[2] > 0.9) as u8 as f64);
    assert!((b[0] - 320.0 / 3.0).abs() <= 1.0 && (b[2] - 640.0 / 3.0).abs() <= 1.0 && b[1] == 90.0, "the last row is in the middle: {b:?}");
}
/// The picture fills its tile and is cropped evenly; a picture of another shape too.
#[test]
fn tiles_show_the_middle_of_their_picture() {
    let r = Rig::new();
    let o = r.ok("fx", json!({"op": "collage", "clips": ["clip:51", "clip:52"], "values": {"layout": "2x1", "spacing": 0}}));
    assert_eq!(o["tiles"][1]["rect"], json!([160.0, 0.0, 160.0, 180.0]), "{o}");
    r.ok("edit", json!({"op": "delete", "clips": ["clip:53"]}));
    let plain = Rig::new();
    plain.ok("edit", json!({"op": "delete", "clips": ["clip:53"]}));
    let (a, b) = (r.picture(1.0, "rec709"), plain.picture(1.0, "rec709"));
    // a half of a frame shows the middle half of the bars, as large as they were
    for x in 0..160 {
        let (p, q) = (a[90 * 320 + x], b[90 * 320 + x + 80]);
        assert!((0..3).all(|k| (p[k] - q[k]).abs() < 0.01), "{x}: {p:?} {q:?}");
    }
}
/// Stagger: the tiles come one after another and play together all the same.
#[test]
fn staggered_tiles_stay_together() {
    let r = Rig::new();
    let before = [r.clip(51), r.clip(52)];
    r.ok("fx", json!({"op": "collage", "clips": ["clip:51", "clip:52"], "values": {"stagger": 0.4, "anim": "fade", "anim_dur": 0.2}}));
    let (a, b) = (r.clip(51), r.clip(52));
    assert_eq!((a.start, b.start, a.end(), b.end()), (Time::ZERO, Time::from_secs(0.4), Time::SECOND * 2, Time::SECOND * 2));
    // at any moment each shows what it would show without the stagger
    let source = |c: &Clip, t: Time| c.local_time(t);
    assert_eq!(source(&b, Time::SECOND) - source(&before[1], Time::SECOND * 3), Time::ZERO, "the second lost its first 0.4 s");
    assert_eq!(source(&a, Time::SECOND), source(&before[0], Time::SECOND));
    // fading in from its own beginning, out to its own end
    let o = |c: &Clip, t: f64| c.video.float(schemas::clip_video(), "opacity", c.local_time(Time::from_secs(t)));
    assert!(o(&b, 0.4) == 0.0 && o(&b, 0.6) == 100.0 && o(&b, 1.8) == 100.0 && o(&b, 2.0) == 0.0 && o(&b, 0.5) > 50.0, "{} {}", o(&b, 0.4), o(&b, 0.5));
    assert!(r.no("fx", json!({"op": "collage", "clips": ["clip:51", "clip:52"], "values": {"stagger": 3}})).contains("stagger"));
}
/// A picture in picture: its place, its edge, its shape, its shadow, its coming and going.
#[test]
fn a_picture_in_picture_is_where_it_is_put() {
    let solid = |r: &Rig| {
        r.ok("edit", json!({"op": "delete", "clips": ["clip:53"]}));
        r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2", "params": {"color": "#00ff00"}}, "mode": "overwrite", "at": "00:00:00:00", "track": "V2"}));
        format!("clip:{}", r.p().active().unwrap().video[1].clips[0].id)
    };
    let green = |c: [f32; 4]| (c[1] > 0.9 && c[0] < 0.45 && c[2] < 0.35) as u8 as f64;
    // only the small one in the picture
    let alone = |r: &Rig, t: f64| {
        r.ok("track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
        r.picture(t, "rec709")
    };
    for (anchor, x, y) in [("top_left", 10.0, 10.0), ("top", 120.0, 10.0), ("bottom_right", 230.0, 125.0), ("center", 120.0, 67.5), ("left", 10.0, 67.5)] {
        let r = Rig::new();
        let c = solid(&r);
        // 25 % of 320 wide, 16:9; margin 10 of 180 lines
        let o = r.step("fx", json!({"op": "pip", "clips": [c], "values": {"anchor": anchor, "width": 25, "margin": 100.0 / 18.0}}));
        let rect: Vec<f64> = o["tiles"][0]["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!((rect[0] - x).abs() < 0.01 && (rect[1] - y).abs() < 0.01 && (rect[2] - 80.0).abs() < 0.01 && (rect[3] - 45.0).abs() < 0.01, "{anchor}: {rect:?}");
        let (b, n) = covered(&alone(&r, 1.0), green);
        assert!((n - 80.0 * 45.0).abs() <= 82.0 && (b[0] - x).abs() <= 0.5 && (b[3] - y - 45.0).abs() <= 0.5, "{anchor}: {b:?} {n}");
    }
    // a square out of a wide one, with a white edge inside of it and a shadow
    let r = Rig::new();
    let c = solid(&r);
    let o = r.ok("fx", json!({"op": "pip", "clips": [c], "values": {"anchor": "center", "width": 25, "ratio": "1:1", "border": 24, "color": "#ff0000", "shadow": true}}));
    assert_eq!(o["tiles"][0]["rect"], json!([120.0, 50.0, 80.0, 80.0]));
    let px = alone(&r, 1.0);
    let at = |x: usize, y: usize| px[y * 320 + x];
    assert!(green(at(160, 90)) == 1.0 && green(at(124, 90)) == 1.0 && at(121, 90)[0] > 0.9 && at(121, 90)[1] < 0.4 && at(160, 52)[0] > 0.9, "{:?} {:?}", at(121, 90), at(124, 90));
    let (b, n) = covered(&px, green);
    assert!(b == [124.0, 54.0, 196.0, 126.0] && (n - 72.0 * 72.0).abs() < 10.0, "the edge is 24 at 1080 lines, 4 pixels: {b:?} {n}");
    // another shape: an ellipse in its tile
    r.ok("fx", json!({"op": "pip", "clips": [c], "values": {"anchor": "center", "width": 50, "shape": "ellipse"}}));
    let px = alone(&r, 1.0);
    let (b, n) = covered(&px, green);
    let area = std::f64::consts::PI * 80.0 * 45.0;
    assert!((n / area - 1.0).abs() < 0.02 && (b[0] - 80.0).abs() <= 2.0 && (b[2] - 240.0).abs() <= 2.0, "{n} of {area}, {b:?}");
    assert_eq!(r.p().active().unwrap().clip(c[5..].parse().unwrap()).unwrap().fx.len(), 1, "what was made before is replaced");
    // rounded: nothing in the corners, the rest as it was
    r.ok("fx", json!({"op": "pip", "clips": [c], "values": {"anchor": "center", "width": 50, "shape": "rounded", "radius": 120}}));
    let px = alone(&r, 1.0);
    let n = covered(&px, green).1;
    let want = 160.0 * 90.0 - (4.0 - std::f64::consts::PI) * 20.0 * 20.0;
    assert!((n - want).abs() < 0.01 * want && green(px[46 * 320 + 81]) == 0.0, "{n}, not {want}");
    // it pops up, stands, and goes
    r.ok("fx", json!({"op": "pip", "clips": [c], "values": {"anchor": "center", "width": 50, "anim": "pop", "anim_dur": 0.4}}));
    let size = |t: f64| covered(&alone(&r, t), green).1;
    assert!(size(0.0) < 20.0 && size(0.12) > 2000.0 && (size(1.0) - 160.0 * 90.0).abs() < 2.0 && size(1.96) < size(1.8), "{} {} {} {}", size(0.0), size(0.12), size(1.0), size(1.96));
    // it slides in from the nearest side
    r.ok("fx", json!({"op": "pip", "clips": [c], "values": {"anchor": "right", "width": 25, "margin": 0, "anim": "slide", "anim_dur": 0.4}}));
    assert_eq!(covered(&alone(&r, 0.0), green).1, 0.0);
    let (b, _) = covered(&alone(&r, 1.0), green);
    assert_eq!((b[0], b[2]), (240.0, 320.0));
    assert!(covered(&alone(&r, 0.08), green).0[0] > 240.0 && covered(&alone(&r, 0.08), green).1 > 0.0);
    // refused with a reason
    for (v, why) in [(json!({"anchor": "middle"}), "values.anchor"), (json!({"width": 0}), "values.width"), (json!({"layout": "2x2"}), "values.layout"), (json!({"ratio": 2}), "values.ratio"), (json!({"anim": "spin"}), "none of none, fade")] {
        let e = r.no("fx", json!({"op": "pip", "clips": [c], "values": v}));
        assert!(e.contains(why), "{v}: {e}");
    }
    for (v, why) in [(json!({"layout": "1x1"}), "1x1 has 1 places"), (json!({"spacing": 500, "layout": "16x1"}), "nothing is left"), (json!({"stagger": 1, "sync": false}), "stagger")] {
        let e = r.no("fx", json!({"op": "collage", "clips": ["clip:51", "clip:52"], "values": v}));
        assert!(e.contains(why), "{v}: {e}");
    }
    assert!(r.no("fx", json!({"op": "collage", "clips": ["clip:51"]})).contains("two clips"));
}
/// The shapes of a collage are in every tile, as large as their geometry; a shadow falls on what lies below, to its side, and not into the picture.
#[test]
fn collages_have_shapes_and_shadows() {
    use std::f64::consts::PI;
    for (shape, share) in [("rectangle", 1.0), ("ellipse", PI / 4.0), ("rounded", 0.0)] {
        let r = four();
        let v = ids(&r);
        let o = r.step("fx", json!({"op": "collage", "clips": v, "values": {"layout": "2x2", "spacing": 24, "margin": 48, "shape": shape, "radius": 60}}));
        let px = r.picture(1.0, "rec709");
        for (i, t) in o["tiles"].as_array().unwrap().iter().enumerate() {
            let t: Vec<f64> = t["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let is = |c: [f32; 4]| {
                let m = c[0].max(c[1]).max(c[2]);
                (m > 0.5 && [c[0] > 0.9 * m && c[1] < 0.7 * m, c[1] > 0.9 * m && c[0] < 0.9 * m && c[2] < 0.8 * m, c[2] > 0.9 * m && c[0] < 0.8 * m && c[1] < 0.8 * m, c[0] > 0.95 * m && c[1] > 0.95 * m && c[2] > 0.95 * m][i]) as u8 as f64
            };
            let (b, n) = covered(&px, is);
            // (60 at 1080 lines are 10 pixels)
            let want = t[2] * t[3] * share.max(0.0) + if shape == "rounded" { t[2] * t[3] - (4.0 - PI) * 100.0 } else { 0.0 };
            // half of the rim is covered in part
            let rim = if shape == "rectangle" { 4.0 } else { 0.35 * PI * (t[2] + t[3]) / 2.0 + 4.0 };
            assert!((n - want).abs() < rim, "{shape}, tile {i}: {n} of {want:.0}");
            let e = [t[0], t[1], t[0] + t[2], t[1] + t[3]];
            assert!((0..4).all(|k| (b[k] - e[k]).abs() <= 1.5), "{shape}, tile {i}: {b:?} of {e:?}");
        }
    }
    // a small white card over a grey picture: the shadow
    let r = Rig::new();
    r.ok("edit", json!({"op": "delete", "clips": ["clip:51", "clip:52", "clip:53"]}));
    for (track, c) in [("V1", "#808080"), ("V2", "#ffffff")] {
        r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2", "params": {"color": c}}, "mode": "overwrite", "at": "00:00:00:00", "track": track}));
    }
    let c = format!("clip:{}", r.p().active().unwrap().video[1].clips[0].id);
    let shot = |shadow: bool| {
        r.ok("fx", json!({"op": "pip", "clips": [c], "values": {"anchor": "center", "width": 40, "shadow": shadow}}));
        r.picture(1.0, "rec709")
    };
    let (none, with) = (shot(false), shot(true));
    let at = |p: &[[f32; 4]], x: usize, y: usize| p[y * 320 + x][1];
    // 128 x 72 in the middle: it lies on the grey as a plain card without a shadow
    let ground = at(&none, 20, 20);
    assert!((0..320 * 180).all(|i| none[i][1] > 0.99 || (none[i][1] - ground).abs() < 4e-3), "{ground}");
    // darkest just outside of it, nothing far away, the card itself untouched; no light is added anywhere
    let dark = (0..320 * 180).map(|i| ground - with[i][1]).fold(0f32, f32::max);
    assert!(dark > 0.05, "{dark}");
    assert!((98..222).all(|x| at(&with, x, 90) > 0.99) && (at(&with, 8, 8) - ground).abs() < 4e-3 && (0..320 * 180).all(|i| with[i][1] <= none[i][1] + 1e-3));
    let below: f32 = (100..220).map(|x| ground - at(&with, x, 128)).sum::<f32>() / 120.0;
    let above: f32 = (100..220).map(|x| ground - at(&with, x, 51)).sum::<f32>() / 120.0;
    assert!(below > 0.02 && below > above, "it falls down: {below} {above}");
}
/// What is saved of a track: the look of its captions, or the effects that it has; and what is missing is said.
#[test]
fn a_track_has_a_look_of_captions_or_a_stack() {
    let r = Rig::new();
    r.ok("subtitle", json!({"op": "add", "text": "Hello", "at": "0s", "dur": "1s"}));
    let track = |q: &Rig| q.p().active().unwrap().subs[0].id;
    for from in ["track:S1".to_string(), "S1".into(), format!("track:{}", track(&r))] {
        let o = r.ok("library", json!({"op": "save", "from": from, "name": "Look"}));
        assert_eq!(o["kind"], "caption", "{from}: {o}");
        r.ok("library", json!({"op": "remove", "keys": [o["key"]]}));
    }
    let e = r.no("library", json!({"op": "save", "from": "track:S1", "kind": "fx", "name": "x"}));
    assert!(e.contains("has no effects"), "{e}");
    let e = r.no("library", json!({"op": "save", "from": "track:V1", "name": "x"}));
    assert!(e.contains("has no effects") && e.contains("subtitle track"), "{e}");
    let e = r.no("library", json!({"op": "save", "from": "track:S9", "name": "x"}));
    assert!(e.contains("no subtitle track S9"), "{e}");
    r.ok("fx", json!({"op": "add", "target": "track:V1", "type": "gaussian_blur"}));
    r.ok("fx", json!({"op": "add", "target": "track:V1", "type": "glow"}));
    let o = r.ok("library", json!({"op": "save", "from": "track:V1", "name": "Stack"}));
    assert_eq!(o["kind"], "fx", "{o}");
    r.ok("library", json!({"op": "remove", "keys": [o["key"]]}));
}
