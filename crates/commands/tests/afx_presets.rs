//! aud-fx-chain: presets of audio effects. What is kept from an effect of a strip is what comes back on another one: the same values, and the same
//! sound bit for bit; presets stay with the library for the next project; a preset of a picture is refused where a sound is meant.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    _home: Option<pn_base::Home>,
    d: std::path::PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn project(f: &std::path::Path) -> Document {
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, layout: "stereo".into(), duration: Time::SECOND * 2, ..Default::default() }];
    p.add_media(MediaItem { id: 7, name: "in.wav".into(), path: f.to_string_lossy().into(), info: MediaInfo { duration: Time::SECOND * 2, audio, ..Default::default() }, ..Default::default() });
    let t = |id: Id| Arc::new(Track { id, kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: id + 100, media: 7, dur: Time::SECOND * 2, ..Default::default() })], ..Default::default() });
    let v = Arc::new(Track { id: 10, clips: vec![Arc::new(Clip { id: 300, kind: ClipKind::Generator, dur: Time::SECOND * 2, ..Default::default() })], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), video: vec![v], audio: vec![t(20), t(21)], ..Default::default() });
    Document::new(p)
}
fn kit(name: &str) -> Kit {
    let _home = Some(pn_base::Home::new());
    let d = std::env::temp_dir().join(format!("pn-afx-presets-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("in.wav");
    let mut s = 5u32;
    let x: Vec<f32> = (0..96000 * 2)
        .map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 8) as f32 / (1 << 24) as f32 * 0.4 - 0.2
        })
        .collect();
    pn_audio::offline::write_wav(&f, 48000, 2, 32, &x).unwrap();
    let e = Engine::with(project(&f));
    e.sound.set_silent();
    Kit { app: App::new(e), _home, d }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    /// The sound of one track alone.
    fn sound(&self, track: usize) -> Vec<f32> {
        let mut p = Project::clone(&self.app.project());
        let mut q = Sequence::clone(p.active().unwrap());
        for (i, t) in q.audio.iter_mut().enumerate() {
            Arc::make_mut(t).muted = i != track;
        }
        let q = Arc::new(q);
        p.sequences.insert(q.id, q.clone());
        let mut x = vec![0f32; 48000 * 2];
        pn_audio::OfflineMix::new(&Arc::new(p), &q, 48000, self.app.engine.sound.assets.clone()).render(4800, &mut x).unwrap();
        x
    }
}
#[test]
fn a_preset_is_the_effect_it_was_made_of() {
    let k = kit("same");
    let dry = k.sound(1);
    for (i, (kind, values)) in [
        ("compressor", json!({"threshold": -31.5, "ratio": 5.5, "attack": 12.0, "release": 222.0, "makeup": 3.0})),
        ("eq", json!({"eq2_type": "bell", "eq2_freq": 640.0, "eq2_gain": 7.5, "eq2_q": 1.3})),
        ("reverb", json!({"mix": 35.0})),
        ("gate", json!({"threshold": -14.0, "range": 40.0, "hold": 75.0})),
    ]
    .into_iter()
    .enumerate()
    {
        k.ok("fx", json!({"op": "add", "target": "track:A1", "type": kind, "values": values}));
        let made = k.seq().audio[0].afx.last().unwrap().clone();
        let o = k.ok("library", json!({"op": "save", "name": format!("My {kind}"), "from": format!("fx:{}", made.id)}));
        let key = o["key"].as_str().or(o["keys"][0].as_str()).map(str::to_string).unwrap_or_else(|| panic!("{o}"));
        let list = k.ok("library", json!({"op": "list", "kind": "afx"})).to_string();
        assert!(list.contains(&format!("My {kind}")) && list.contains(&key), "{list}");
        let o = k.ok("fx", json!({"op": "add", "target": "track:A2", "type": key}));
        let got = k.seq().audio[1].afx.last().unwrap().clone();
        assert!(got.kind == kind && got.id != made.id && got.enabled, "{o}");
        let s = schemas::audio_fx(kind).unwrap();
        for d in s.defs {
            assert_eq!(got.params.value(s, d.id, Time::ZERO), made.params.value(s, d.id, Time::ZERO), "{kind} {}", d.id);
        }
        let (a, b) = (k.sound(0), k.sound(1));
        assert!(a == b, "{kind}: the same sound");
        assert!(a.iter().zip(&dry).any(|(x, y)| (x - y).abs() > 1e-3), "{kind} is heard");
        // what is changed afterwards changes that one, not the preset, and not the other
        let d = s.defs.iter().find(|d| d.ty == ParamType::Float).unwrap();
        k.ok("param_set", json!({"target": format!("fx:{}", got.id), "values": {d.id: d.def[0] + 1.0}}));
        assert_eq!(k.seq().audio[0].afx[i].params, made.params);
        k.ok("fx", json!({"op": "remove", "fx": format!("fx:{}", got.id)}));
        k.ok("fx", json!({"op": "add", "target": "track:A2", "type": key}));
        assert!(k.sound(0) == k.sound(1), "{kind}: the preset is as it was");
    }
    // a chain in its order: the same four on both, sounding the same
    assert_eq!(k.seq().audio[0].afx.iter().map(|e| e.kind.clone()).collect::<Vec<_>>(), k.seq().audio[1].afx.iter().map(|e| e.kind.clone()).collect::<Vec<_>>());
}
#[test]
fn presets_belong_to_the_library() {
    let k = kit("library");
    k.ok("fx", json!({"op": "add", "target": "track:A1", "type": "compressor", "values": {"threshold": -33.0}}));
    let id = k.seq().audio[0].afx[0].id;
    let o = k.ok("library", json!({"op": "save", "name": "Press", "from": format!("fx:{id}")}));
    let key = o["key"].as_str().or(o["keys"][0].as_str()).unwrap().to_string();
    // another project, in the same library
    let other = Kit { app: App::new(Engine::with(project(&k.d.join("in.wav")))), _home: None, d: std::env::temp_dir().join("pn-none") };
    other.ok("fx", json!({"op": "add", "target": "master", "type": key}));
    let s = schemas::audio_fx("compressor").unwrap();
    assert_eq!(other.seq().master_fx[0].params.float(s, "threshold", Time::ZERO), -33.0);
    // of a clip, and of a bus
    other.ok("fx", json!({"op": "add", "target": "clip:120", "type": key}));
    assert_eq!(other.seq().clip(120).unwrap().afx[0].params.float(s, "threshold", Time::ZERO), -33.0);
    // removed it is not found, and says so; restored it is
    k.ok("library", json!({"op": "remove", "keys": [key]}));
    let e = k.call("fx", json!({"op": "add", "target": "track:A2", "type": key})).unwrap_err();
    assert!(e.contains(&key) || e.contains("preset"), "{e}");
    k.ok("library", json!({"op": "restore", "keys": [key]}));
    k.ok("fx", json!({"op": "add", "target": "track:A2", "type": key}));
    // what the call gives goes over the preset; what it does not name is the preset's; the preset stays
    let o = k.ok("fx", json!({"op": "add", "target": "track:A2", "type": key, "values": {"ratio": 7.0}}));
    let e = k.seq().audio[1].afx.last().unwrap().clone();
    assert_eq!((e.params.float(s, "threshold", Time::ZERO), e.params.float(s, "ratio", Time::ZERO)), (-33.0, 7.0), "{o}");
    k.ok("fx", json!({"op": "add", "target": "track:A2", "type": key}));
    assert!(k.seq().audio[1].afx.last().unwrap().params.float(s, "ratio", Time::ZERO) != 7.0);
    // a preset of a picture is none of sound, and the other way round; what is no preset of an effect is none
    let rev = k.ok("project_get", json!({}))["revision"].clone();
    let no = |t: &str, kind: &str, part: &str| {
        let e = k.call("fx", json!({"op": "add", "target": t, "type": kind})).map_or_else(|e| e, |o| panic!("{t} {kind}: {o}"));
        assert!(e.contains(part), "{e}");
    };
    no("track:A2", "gaussian_blur", "is an effect for pictures, A2 is a track of sound");
    no("clip:300", &key, "is a preset of a sound effect, and that is a picture");
    no("track:A2", "own:987654", "there is no preset own:987654");
    no("track:A2", "own:", "there is no preset own:");
    assert_eq!(k.ok("project_get", json!({}))["revision"], rev);
    k.ok("fx", json!({"op": "add", "target": "clip:300", "type": "gaussian_blur"}));
    let blur = k.seq().clip(300).unwrap().fx[0].id;
    let o = k.ok("library", json!({"op": "save", "name": "Soft", "from": format!("fx:{blur}")}));
    let soft = o["key"].as_str().or(o["keys"][0].as_str()).unwrap().to_string();
    no("track:A2", &soft, "is an effect for pictures, A2 is a track of sound");
    // what exists as both is of what it was made from
    k.ok("fx", json!({"op": "add", "target": "clip:300", "type": "noise_reduction"}));
    let nr = k.seq().clip(300).unwrap().fx.last().unwrap().id;
    let o = k.ok("library", json!({"op": "save", "name": "Clean", "from": format!("fx:{nr}")}));
    let clean = o["key"].as_str().or(o["keys"][0].as_str()).unwrap().to_string();
    no("track:A2", &clean, "is a preset of a picture effect, and that is sound");
    k.ok("fx", json!({"op": "remove", "fx": format!("fx:{nr}")}));
    k.ok("fx", json!({"op": "add", "target": "clip:300", "type": soft}));
    assert_eq!(k.seq().clip(300).unwrap().fx.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["gaussian_blur"; 2]);
    // rehearsed, nothing is put on
    let n = k.seq().audio[1].afx.len();
    k.ok("fx", json!({"op": "add", "target": "track:A2", "type": key, "dry_run": true}));
    assert_eq!(k.seq().audio[1].afx.len(), n);
}
