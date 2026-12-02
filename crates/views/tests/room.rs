//! aud-monitor-control by command and by hand, with devices that are not there (none of the Mac is opened).
use pn_audio::device::ports::{self, Setup, Virtual};
use pn_base::Home;
use pn_commands::{App, Ctx};
use pn_views::prefs;
use serde_json::{Value, json};

/// One process, one set of devices: all of it in one test.
#[test]
fn the_control_room_is_set_with_a_command() {
    let _home = Home::new();
    let hw = Virtual::new();
    hw.plug(Virtual::device("speakers", 2));
    hw.plug(Virtual::device("desk", 8));
    ports::pretend(hw.clone());
    let app = App::new(pn_engine::Engine::new());
    prefs::install(&app);
    let call = |v: Value| app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "audio_monitor", v).map(|o| o.json).map_err(|e| format!("{e:#}"));
    let rev = app.engine.doc.revision();
    let s = call(json!({"op": "state"})).unwrap();
    assert_eq!(s, json!({"mode": "stereo", "dim": 0.0, "mute": false, "level": 0.0, "reference": -6.0, "at_reference": false, "source": "main", "speakers": "", "trim": [0.0, 0.0], "delay": [0.0, 0.0], "signal": "off", "input": false, "input_cut": false}));
    // what is set is what is told
    let s = call(json!({"op": "set", "mode": "mono", "dim": -20, "mute": true, "level": -12.5, "reference": -8, "at_reference": true})).unwrap();
    assert_eq!([&s["mode"], &s["dim"], &s["mute"], &s["level"], &s["reference"], &s["at_reference"]], [&json!("mono"), &json!(-20.0), &json!(true), &json!(-12.5), &json!(-8.0), &json!(true)]);
    call(json!({"op": "set", "mode": "stereo", "dim": 0, "mute": false, "level": 0, "at_reference": false})).unwrap();
    // a set of loudspeakers: kept, used, and what comes out of the device is it
    assert_eq!(call(json!({"op": "speakers"})).unwrap(), json!({"speakers": [], "used": "", "reference": -8.0}));
    call(json!({"op": "speakers_save", "name": "Near", "device": "desk (virtual)", "channels": [5, 6], "trim": [-1.5, 2], "delay": [10, 0]})).unwrap();
    call(json!({"op": "speakers_save", "name": "Small", "trim": [-3, -3]})).unwrap();
    let running = || hw.running().unwrap().0;
    assert_eq!(running().uid, None);
    let l = call(json!({"op": "speakers_use", "name": "Near"})).unwrap();
    assert_eq!(l["speakers"][0], json!({"name": "Near", "used": true, "trim": [-1.5, 2.0], "delay": [10.0, 0.0], "device": "desk (virtual)", "connected": true, "channels": [5, 6]}));
    assert_eq!(running(), Setup { uid: Some("desk".into()), rate: 48000, buffer: 0, pair: [5, 6] });
    let s = call(json!({"op": "state"})).unwrap();
    assert_eq!([&s["speakers"], &s["trim"], &s["delay"]], [&json!("Near"), &json!([-1.5, 2.0]), &json!([10.0, 0.0])]);
    call(json!({"op": "signal", "signal": "tone", "hz": 1000, "dbfs": -20})).unwrap();
    hw.pump(4800, 1_000_000_000).unwrap();
    let x = hw.pump(4800, 1_100_000_000).unwrap();
    let peak = |x: &[f32], n: usize, k: usize| x.iter().skip(k).step_by(n).fold(0.0f32, |m, v| m.max(v.abs()));
    for k in 0..8 {
        let want = [(4, -21.5f32), (5, -18.0)].iter().find(|c| c.0 == k).map_or(0.0, |c| 10f32.powf(c.1 / 20.0));
        let is = peak(&x, 8, k);
        assert!(if want == 0.0 { is == 0.0 } else { (20.0 * (is / want).log10()).abs() < 0.05 }, "channel {}: {is} of {want}", k + 1);
    }
    // another one, in a moment; the device of the settings again
    call(json!({"op": "speakers_use", "name": "Small"})).unwrap();
    assert_eq!(running().uid, None);
    hw.pump(4800, 1_200_000_000).unwrap();
    let x = hw.pump(4800, 1_300_000_000).unwrap();
    assert!((20.0 * (peak(&x, 2, 0) / 10f32.powf(-23.0 / 20.0)).log10()).abs() < 0.05);
    let s = call(json!({"op": "signal", "signal": "beep", "every": 2, "to": "left"})).unwrap();
    assert_eq!([&s["signal"], &s["every"], &s["to"], &s["hz"]], [&json!("beep"), &json!(2.0), &json!("left"), &json!(1000.0)]);
    assert_eq!(call(json!({"op": "signal", "signal": "off"})).unwrap()["signal"], json!("off"));
    // changed where it stands, and taken away
    call(json!({"op": "speakers_save", "name": "Small", "trim": [-4, -4], "overwrite": true})).unwrap();
    assert_eq!(call(json!({"op": "state"})).unwrap()["trim"], json!([-4.0, -4.0]));
    call(json!({"op": "speakers_remove", "name": "Small"})).unwrap();
    let s = call(json!({"op": "state"})).unwrap();
    assert_eq!([&s["speakers"], &s["trim"]], [&json!(""), &json!([0.0, 0.0])]);
    // what cannot be is refused, and nothing is kept of it
    let was = call(json!({"op": "speakers"})).unwrap();
    for (v, why) in [
        (json!({"op": "speakers_save", "name": "Near"}), "overwrite"),
        (json!({"op": "speakers_save", "name": "X", "device": "nothing"}), "speakers (virtual), desk (virtual)"),
        (json!({"op": "speakers_save", "name": "X", "channels": [3, 4]}), "has 2 channels"),
        (json!({"op": "speakers_save", "name": "X", "channels": [1, 1]}), "two different"),
        (json!({"op": "speakers_save", "name": "X", "trim": [1]}), "trim: expected"),
        (json!({"op": "speakers_save", "name": "X", "delay": [0, 101]}), "from 0 to 100"),
        (json!({"op": "speakers_save", "name": " "}), "name"),
        (json!({"op": "speakers_use", "name": "X"}), "There are: Near"),
        (json!({"op": "speakers_remove", "name": "X"}), "There are: Near"),
        (json!({"op": "set", "source": "B9"}), "without a timeline"),
        (json!({"op": "set", "mode": "wide"}), "stereo"),
        (json!({"op": "set", "level": 13}), "12"),
        (json!({"op": "signal", "signal": "hum"}), "pink"),
        (json!({"op": "signal"}), "signal is required"),
        (json!({"op": "signal", "signal": "tone", "every": 2}), "beep only"),
    ] {
        let e = call(v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
    }
    assert_eq!(call(json!({"op": "speakers"})).unwrap(), was);
    // a device that is not there any more cannot be used, and what is in use says so
    hw.unplug("desk");
    assert!(call(json!({"op": "speakers_use", "name": "Near"})).unwrap_err().contains("not connected"));
    assert_eq!(call(json!({"op": "speakers"})).unwrap()["speakers"][0]["connected"], json!(false));
    hw.plug(Virtual::device("desk", 8));
    // it is there when Pounce begins again
    call(json!({"op": "speakers_use", "name": "Near"})).unwrap();
    let again = App::new(pn_engine::Engine::new());
    prefs::install(&again);
    let s = again.call(&Ctx::none(), "audio_monitor", json!({"op": "state"})).unwrap().json;
    assert_eq!([&s["speakers"], &s["trim"], &s["reference"]], [&json!("Near"), &json!([-1.5, 2.0]), &json!(-8.0)]);
    assert_eq!(running(), Setup { uid: Some("desk".into()), rate: 48000, buffer: 0, pair: [5, 6] });
    // nothing of it is in the project
    assert_eq!(app.engine.doc.revision(), rev);
}
