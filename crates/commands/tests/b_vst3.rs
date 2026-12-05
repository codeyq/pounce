//! aud-vst3 by command: scan, look, add, parameters, presets, the notes of an instrument, its window, what is blocked and why. With the helper
//! that pn-audio builds (`cargo build -p pn-audio --bins`) and the plug-ins of tools/qa/vst3_plugins.py in target/scratch/vst3/plugins; no
//! folder of the system is looked at, no window is shown.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Once};

const HAND: &str = "vst3:50A0C001111122223333444400000002";
const NOTES: &str = "vst3:50A0C001111122223333444400000006";
const NAN: &str = "vst3:50A0C001111122223333444400000007";

fn setup() {
    static S: Once = Once::new();
    S.call_once(|| {
        let plugins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vst3/plugins");
        assert!(plugins.join("PounceTests.vst3").is_dir(), "the test plug-ins are not built: python3 -I tools/qa/vst3_plugins.py");
        let exe = std::env::current_exe().unwrap();
        let helper = exe
            .ancestors()
            .map(|d| d.join("pounce-vst3-host"))
            .find(|f| f.is_file())
            .expect("the helper is not built: cargo build -p pn-audio --bins");
        pn_audio::vst3::set_helper(helper, &[]);
        let home = std::env::temp_dir().join(format!("pn-cmd-vst3-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        // SAFETY: set once, before this binary starts any helper
        unsafe {
            std::env::set_var("POUNCE_VST3_PATH", &plugins);
            std::env::set_var("POUNCE_VST3_PRESETS", home.join("presets"));
            std::env::set_var("POUNCE_AU_NO_WINDOWS", "1");
        }
    });
}
struct Rig {
    app: Arc<App>,
}
impl Rig {
    fn new() -> Rig {
        setup();
        let mut p = Project { next_id: 100, ..Default::default() };
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), ..Default::default() });
        p.active_sequence = id;
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let r = Rig { app: App::new(e) };
        r.run("track", json!({"op": "add", "kind": "audio"}));
        r
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, v).map(|o| o.json)
    }
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    fn no(&self, tool: &str, v: Value) -> String {
        format!("{:#}", self.call(tool, v.clone()).err().unwrap_or_else(|| panic!("{tool} {v} was done")))
    }
    fn fx(&self) -> Effect {
        self.app.engine.project().active().unwrap().audio[0].afx.last().unwrap().clone()
    }
}

#[test]
fn plug_ins_are_found_added_set_and_blocked_by_command() {
    let r = Rig::new();
    let s = r.run("audio_units", json!({"op": "scan"}));
    let names: Vec<&str> = s["vst3"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Hand") && names.contains(&"ADelay") && names.contains(&"mda Piano"), "{s}");
    let blocked = s["blocked"].to_string();
    assert!(blocked.contains("PounceCrashAtLoad.vst3") && blocked.contains("PounceHangAtLoad.vst3"), "{blocked}");
    let l = r.run("audio_units", json!({"op": "list", "text": "hand"}));
    assert!(l["hosting_vst3"] == true && l["vst3"].as_array().unwrap().len() == 1 && l["vst3"][0]["effect"] == HAND, "{l}");
    let k = r.run("audio_units", json!({"op": "look", "id": HAND}));
    assert!(k["usable"] == true && k["effect"] == HAND && k["instrument"] == false && k["params"][0]["name"] == "Gain", "{k}");
    // an effect like any other: added, set, undone in one step
    let f = r.run("fx", json!({"op": "add", "target": "track:A1", "type": HAND}))["fx"][0].clone();
    r.run("param_set", json!({"target": f, "values": {"p0": -12.0}}));
    let s = schemas::audio_fx(HAND).unwrap();
    assert_eq!(r.fx().params.float(s, "p0", Time::ZERO), -12.0);
    // a preset of its list: one step, the values it gives
    let p = r.run("audio_units", json!({"op": "presets", "id": HAND}));
    assert_eq!(p["presets"][1]["name"], "Quiet", "{p}");
    r.run("audio_units", json!({"op": "preset", "fx": f, "number": 1}));
    assert!((r.fx().params.float(s, "p0", Time::ZERO) + 20.0).abs() < 1e-3 && !r.fx().params.text("state").is_empty());
    r.run("history", json!({"op": "undo"}));
    assert_eq!(r.fx().params.float(s, "p0", Time::ZERO), -12.0);
    // one that fails when it is looked at cannot be added, and says why
    let k = r.run("audio_units", json!({"op": "look", "id": NAN}));
    assert!(k["usable"] == false && k["problem"].as_str().unwrap().contains("numbers that are none"), "{k}");
    assert!(r.no("fx", json!({"op": "add", "target": "track:A1", "type": NAN})).contains("cannot be used"));
    assert!(
        r.no("fx", json!({"op": "add", "target": "track:A1", "type": "vst3:00000000000000000000000000000000"})).contains("not installed")
    );
}
#[test]
fn an_instrument_plays_a_score_of_the_project() {
    let r = Rig::new();
    r.run("audio_units", json!({"op": "scan"}));
    let f = r.run("fx", json!({"op": "add", "target": "track:A1", "type": NOTES}))["fx"][0].clone();
    // a score as a MIDI file brings it
    let notes = vec![score::Note { t: Time::from_secs(0.5), dur: Time::from_secs(0.25), channel: 0, note: 60, velocity: 100 }];
    r.app
        .engine
        .doc
        .edit("score", "", |p| {
            let id = p.new_id();
            Arc::make_mut(&mut p.scores).push(score::Score { id, name: "tune.mid".into(), notes: notes.clone(), controls: vec![] });
            Ok(id)
        })
        .unwrap();
    let id = r.app.engine.project().scores[0].id;
    assert!(r.no("audio_units", json!({"op": "notes", "fx": f, "score": "@midi:99999"})).contains(&format!("@midi:{id} tune.mid")));
    r.run("audio_units", json!({"op": "notes", "fx": f, "score": format!("@midi:{id}")}));
    let e = r.fx();
    assert_eq!(
        (e.params.text("score"), serde_json::from_str::<Vec<score::Note>>(e.params.text("notes")).unwrap()),
        (format!("@midi:{id}").as_str(), notes)
    );
    r.run("history", json!({"op": "undo"}));
    assert!(r.fx().params.text("notes").is_empty());
    // an effect plays no notes
    let g = r.run("fx", json!({"op": "add", "target": "track:A1", "type": HAND}))["fx"][0].clone();
    assert!(r.no("audio_units", json!({"op": "notes", "fx": g, "score": format!("@midi:{id}")})).contains("plays no notes"));
}
#[test]
fn the_window_of_a_vst3_plug_in_is_opened_by_command() {
    use pn_audio::au::control;
    let r = Rig::new();
    r.run("audio_units", json!({"op": "scan"}));
    let f = r.run("fx", json!({"op": "add", "target": "track:A1", "type": HAND}))["fx"][0].clone();
    let id: Id = f.as_str().unwrap().trim_start_matches("fx:").parse().unwrap();
    let o = r.run("audio_units", json!({"op": "window", "fx": f}));
    assert!(o["shown"] == true && control::shown(id), "{o}");
    assert_eq!(r.run("audio_units", json!({"op": "window", "fx": f, "show": false}))["shown"], false);
    // one without a window says so
    let n = r.run("fx", json!({"op": "add", "target": "track:A1", "type": NOTES}))["fx"][0].clone();
    let e = r.no("audio_units", json!({"op": "window", "fx": n}));
    assert!(e.contains("has no window of its own"), "{e}");
}
