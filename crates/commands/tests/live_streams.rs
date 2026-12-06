//! play-remote-monitor and play-ndi as commands: off until the person has switched it on, begun by the person alone and each time, read by agents without the code,
//! ended by one press of the person, and when the switch goes off.
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn app() -> (Arc<App>, Home) {
    let home = Home::new();
    let app = App::new(Engine::new());
    app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]})).unwrap();
    (app, home)
}
fn by(app: &App, actor: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor, ..Ctx::none() }, "device", a).map(|o| o.json)
}
#[test]
fn only_the_person_shows_it_and_ends_it() {
    let (app, _home) = app();
    for op in ["remote_monitor", "stream_out"] {
        let start = json!({"op": op, "action": "start"});
        let e = format!("{:#}", by(&app, "person", start.clone()).unwrap_err());
        assert!(e.contains("off on this Mac") && e.contains("streams"), "off by default: {e}");
        app.doors.set(&[Door::Streams]);
        for who in ["agent:claude", "cli"] {
            let e = format!("{:#}", by(&app, who, start.clone()).unwrap_err());
            assert!(e.contains("only the person at this Mac"), "{who}: {e}");
        }
        assert!(!app.engine.live.on(), "an agent began nothing");
        let o = by(&app, "person", start.clone()).unwrap();
        let s = &o["streams"][0];
        let secret = if op == "remote_monitor" { s["code"].as_str().unwrap().to_string() } else { s["urls"][0].as_str().unwrap().split("passphrase=").nth(1).unwrap().to_string() };
        assert!(secret.len() >= 9 && s["urls"][0].as_str().unwrap().contains("127.0.0.1"), "{o}");
        // an agent sees that it is on, and nothing with which to look
        let seen = by(&app, "agent:claude", json!({"op": op})).unwrap();
        assert!(seen["streams"].as_array().unwrap().len() == 1 && !seen.to_string().contains(&secret), "{seen}");
        for a in ["stop", "new_code"] {
            let e = format!("{:#}", by(&app, "agent:claude", json!({"op": op, "action": a})).unwrap_err());
            assert!(e.contains("person at this Mac"), "{e}");
        }
        assert!(app.engine.live.on());
        let e = format!("{:#}", by(&app, "person", start.clone()).unwrap_err());
        assert!(e.contains("on already"), "{e}");
        // one press
        by(&app, "person", json!({"op": op, "action": "stop"})).unwrap();
        assert!(!app.engine.live.on());
        // and the switch: what goes on ends with it
        by(&app, "person", start).unwrap();
        app.doors.set(&[]);
        let end = Instant::now() + Duration::from_secs(5);
        while app.engine.live.on() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5))
        }
        assert!(!app.engine.live.on(), "it ends when it is switched off");
    }
    app.doors.set(&[Door::Streams]);
    let e = format!("{:#}", by(&app, "person", json!({"op": "stream_out", "kind": "ndi", "action": "start"})).unwrap_err());
    assert!(e.contains("NDI") && e.contains("SRT"), "{e}");
    let e = format!("{:#}", by(&app, "person", json!({"op": "remote_monitor", "action": "start", "height": 480})).unwrap_err());
    assert!(e.contains("1080") && e.contains("720"), "{e}");
}
#[test]
fn what_is_on_is_said_in_the_window() {
    let (app, _home) = app();
    app.doors.set(&[Door::Streams]);
    by(&app, "person", json!({"op": "remote_monitor", "action": "start"})).unwrap();
    let words = app.doors.now();
    assert!(words.iter().any(|(d, w)| *d == Door::Streams && w.contains("page")), "{words:?}");
    by(&app, "person", json!({"op": "stream_out", "action": "start", "name": "Cut 3"})).unwrap();
    assert!(app.doors.now().iter().any(|(d, w)| *d == Door::Streams && w.contains("page") && w.contains("SRT")));
    by(&app, "person", json!({"op": "remote_monitor", "action": "stop"})).unwrap();
    by(&app, "person", json!({"op": "stream_out", "action": "stop"})).unwrap();
    assert!(app.doors.now().iter().all(|(d, w)| *d != Door::Streams || w.is_empty()));
    let _: Value = by(&app, "agent:x", json!({"op": "remote_monitor"})).unwrap();
}
