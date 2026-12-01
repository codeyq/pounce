//! aud-devices as settings and as a command: output device, its channels, buffer, input, with devices that are not there (none of the Mac is opened).
use pn_audio::device::ports::{self, Setup, Virtual};
use pn_audio::record::Source;
use pn_base::Home;
use pn_commands::{App, Ctx};
use pn_views::prefs::{self, Prefs};
use serde_json::{Value, json};

/// One process, one set of devices: all of it in one test.
#[test]
fn devices_are_chosen_with_a_command() {
    let _home = Home::new();
    let hw = Virtual::new();
    hw.plug(Virtual::device("speakers", 2));
    hw.plug(Virtual::device("desk", 8));
    ports::pretend(hw.clone());
    let app = App::new(pn_engine::Engine::new());
    prefs::install(&app);
    let call = |v: Value| app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "prefs", v).map(|o| o.json).map_err(|e| format!("{e:#}"));
    let get = |id: &str| call(json!({"op": "get", "keys": [id]})).unwrap()["settings"][0].clone();
    let player = app.engine.sound.player().unwrap().clone();
    assert_eq!(hw.running().unwrap().0, Setup { uid: None, rate: 48000, buffer: 0, pair: [0, 0] });
    // what there is
    let d = get("audio_device");
    assert_eq!((&d["choices"], &d["names"]), (&json!(["", "speakers", "desk"]), &json!(["System default", "speakers (virtual)", "desk (virtual)"])));
    assert_eq!(d["devices"][1], json!({"id": "desk", "name": "desk (virtual)", "channels": 8, "rate": 48000.0, "latency_ms": 0.0, "default": false, "outputs": ""}));
    assert_eq!(get("audio_outputs")["choices"], json!(["", "1-2", "2-1"]));
    assert_eq!(get("audio_buffer")["choices"], json!(["auto", "64", "128", "256", "512", "1024", "2048"]));
    assert_eq!((get("audio_buffer")["value"].clone(), get("audio_input")["value"].clone()), (json!("auto"), json!("")));
    // buffer and channels take effect at once, on the device that sounds
    call(json!({"op": "set", "values": {"audio_buffer": "128", "audio_outputs": "2-1"}})).unwrap();
    assert_eq!(hw.running().unwrap().0, Setup { uid: None, rate: 48000, buffer: 128, pair: [2, 1] });
    // of another device than the one in use, by its name: nothing is opened for that
    let n = hw.running().unwrap().1;
    call(json!({"op": "set", "values": {"audio_outputs": {"desk (virtual)": "5-6"}}})).unwrap();
    assert_eq!(hw.running().unwrap().1, n);
    assert_eq!(Prefs::load().audio_pairs.get("desk"), Some(&[5, 6]));
    assert_eq!(get("audio_device")["devices"][1]["outputs"], json!("5-6"));
    call(json!({"op": "set", "values": {"audio_device": "desk"}})).unwrap();
    assert_eq!((hw.running().unwrap().0.pair, player.pair()), ([5, 6], Some([5, 6])));
    assert_eq!(app.engine.sound.sync()["device_channels"], json!([5, 6]));
    call(json!({"op": "set", "values": {"audio_device": ""}})).unwrap();
    // what cannot be is refused, and nothing is kept of it
    let was = Prefs::load();
    for (v, why) in [
        (json!({"audio_outputs": "3-4"}), "has 2 channels, not 3-4"),
        (json!({"audio_outputs": {"desk": "8-9"}}), "has 8 channels, not 8-9"),
        (json!({"audio_outputs": "1-1"}), "two different channels"),
        (json!({"audio_outputs": "left"}), "two different channels"),
        (json!({"audio_outputs": {"nothing": "1-2"}}), "no output device 'nothing'"),
        (json!({"audio_buffer": "100"}), "auto, 64, 128"),
        (json!({"audio_device": "gone"}), "audio_device:"),
        (json!({"audio_input": "no such microphone"}), "audio_input:"),
        // together with one that could be
        (json!({"audio_buffer": "64", "audio_outputs": "9-10"}), "has 2 channels"),
    ] {
        let e = call(json!({"op": "set", "values": v})).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
        assert!(Prefs::load() == was, "{v}");
    }
    // back to what the device has by itself
    call(json!({"op": "reset", "keys": ["audio_outputs", "audio_buffer"]})).unwrap();
    call(json!({"op": "set", "values": {"audio_outputs": {"desk": ""}}})).unwrap();
    assert_eq!((hw.running().unwrap().0.buffer, hw.running().unwrap().0.pair), (0, [0, 0]));
    assert!(Prefs::load().audio_pairs.is_empty());
    // the device itself
    call(json!({"op": "set", "values": {"audio_device": "desk (virtual)", "audio_outputs": ""}})).unwrap();
    assert_eq!((hw.running().unwrap().0.uid.as_deref(), Prefs::load().audio_device.as_str()), (Some("desk"), "desk"));
    call(json!({"op": "reset", "keys": ["audio_device"]})).unwrap();
    assert_eq!(hw.running().unwrap().0.uid, None);
    // the input of recordings that name none
    let voice = &app.engine.voice;
    assert!(matches!(voice.source(""), Source::Default) && matches!(voice.source("x"), Source::Uid(u) if u == "x"));
    Prefs { audio_input: "mic-2".into(), ..Prefs::load() }.apply_sound(&app);
    assert!(matches!(voice.source(""), Source::Uid(u) if u == "mic-2") && matches!(voice.source("x"), Source::Uid(u) if u == "x"));
    // a preset of another Mac: what is not here stays out and is said, the rest comes
    let f = std::env::temp_dir().join(format!("pn-devices-{}.pouncesettings", std::process::id()));
    call(json!({"op": "set", "values": {"around": 3.0}})).unwrap();
    call(json!({"op": "export", "path": f.to_string_lossy(), "overwrite": true})).unwrap();
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    let m = v["values"].as_object_mut().unwrap();
    m.insert("audio_device".into(), json!("studio"));
    m.insert("audio_input".into(), json!("studio mic"));
    m.insert("audio_outputs".into(), json!("7-8"));
    m.insert("around".into(), json!(4.0));
    std::fs::write(&f, v.to_string()).unwrap();
    let o = call(json!({"op": "import", "path": f.to_string_lossy()})).unwrap();
    let _ = std::fs::remove_file(&f);
    assert_eq!(Prefs::load().around, 4.0, "{o}");
    for w in ["studio is not connected here", "studio mic is not connected here", "7-8 are not channels of the device here"] {
        assert!(o.to_string().contains(w), "{o}");
    }
    assert_eq!((Prefs::load().audio_device.as_str(), Prefs::load().audio_input.as_str()), ("", ""));
    // the table keeps what the file had before there were these settings
    let old: Prefs = serde_json::from_value(json!({"audio_device": "desk", "audio_offsets": {"desk": 20.0}})).unwrap();
    assert_eq!((old.audio_buffer, old.audio_pairs.len(), old.audio_input.as_str(), old.offset("desk")), (0, 0, "", 20.0));
}
