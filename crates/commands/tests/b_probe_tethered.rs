//! photo-tether by commands: the person connects a camera (one that stands in: `Simulated`), sets it, sees through it and takes pictures, which come into an album under their names and with
//! their preset; agents read and set, and neither connect it, show what it sees nor take a picture. No camera of this Mac is opened or looked for.
mod common;
use common::*;
use pn_base::Home;
use pn_commands::Ctx;
use pn_commands::doors::Door;
use pn_engine::tether::simulated::Simulated;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Desk {
    k: Kit,
    c: Simulated,
    _home: Home,
}
fn desk(name: &str, c: Simulated) -> Desk {
    let home = Home::new();
    let k = empty(name);
    k.app.call(&Ctx::none(), "project", json!({"op": "new", "path": k.dir.join("film.pounce")})).unwrap();
    k.app.engine.tether.stand_in(c.clone());
    k.app.doors.set(&[Door::Capture]);
    Desk { k, c, _home: home }
}
impl Desk {
    fn person(&self, mut a: Value) -> Result<Value, String> {
        a["op"] = json!("tether");
        self.k.run_as(&Ctx { actor: "person", ..Ctx::none() }, "capture", a).map_err(|e| format!("{e:#}"))
    }
    fn agent(&self, mut a: Value) -> Result<Value, String> {
        a["op"] = json!("tether");
        self.k.run("capture", a).map_err(|e| format!("{e:#}"))
    }
    fn until(&self, what: &str, f: impl Fn(&Desk) -> bool) {
        let end = Instant::now() + Duration::from_secs(40);
        while !f(self) {
            assert!(Instant::now() < end, "never happened: {what}: {:?}", self.agent(json!({})));
            std::thread::sleep(Duration::from_millis(40))
        }
    }
    /// Names of the photos of an album, as they lie in it.
    fn album(&self, name: &str) -> Vec<String> {
        let p = self.k.app.project();
        let s = p.sequences.values().find(|s| s.album && s.name == name);
        s.map_or(vec![], |s| s.video[0].clips.iter().map(|c| pn_base::file_name(&p.media[&c.media].path).to_string()).collect())
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        self.k.app.engine.tether.end();
        self.k.app.engine.watched.end(None);
    }
}
#[test]
fn pictures_come_into_the_album_named_and_developed() {
    let d = desk("b-probe-tether", Simulated::sony());
    let o = d.person(json!({"action": "start", "new_album": "Studio", "name": "Anna_{counter:3}", "preset": {"exposure": 1.5, "saturation": -100}})).unwrap();
    assert_eq!((&o["on"], &o["camera"], &o["battery"]), (&json!(true), &json!("Sony Corporation ILCE-7RM5"), &json!(64)), "{o}");
    assert_eq!(o["folder"], json!(d.k.dir.join("Tethered")), "beside the project");
    // an agent reads its settings and sets them
    let o = d.agent(json!({"action": "set", "setting": "aperture", "value": "f/5.6"})).unwrap();
    assert_eq!(o["settings"][1], json!({"id": "aperture", "value": "f/5.6", "choices": ["f/2.8", "f/4", "f/5.6", "f/8"], "set": true}));
    assert_eq!(d.c.value(0x5007), Some(560));
    d.agent(json!({"action": "set", "setting": "focus", "value": "manual"})).unwrap();
    d.agent(json!({"action": "focus", "steps": 3})).unwrap();
    assert_eq!(d.c.0.lock().focus, 3);
    // what is taken comes into the album
    d.person(json!({"action": "shoot"})).unwrap();
    d.until("the first photo", |d| d.album("Studio") == ["Anna_001.jpg"]);
    d.agent(json!({"action": "set", "setting": "iso", "value": "1600"})).unwrap();
    d.c.pressed().unwrap();
    d.until("the second, taken at the camera", |d| d.album("Studio") == ["Anna_001.jpg", "Anna_002.jpg"]);
    // each has the preset: lighter by a stop and a half, and without colour (the mark of the simulated camera is red)
    let o = d.k.ok("photo", json!({"op": "export", "album": "Studio", "folder": d.k.dir.join("out"), "format": "png", "space": "srgb", "metadata": "none"}));
    for (x, shot) in o["photos"].as_array().unwrap().iter().zip(["Anna_001.jpg", "Anna_002.jpg"]) {
        let (now, was) = (pn_media::load_image(std::path::Path::new(x["path"].as_str().unwrap())).unwrap(), pn_media::load_image(&d.k.dir.join("Tethered").join(shot)).unwrap());
        let at = |m: &pn_media::Image, x: u32, y: u32| m.px[(y * m.w + x) as usize];
        let (mark, was_mark) = (at(&now, 24, 3), at(&was, 24, 3));
        assert!(was_mark[0] > was_mark[1] + 0.3 && (mark[0] - mark[2]).abs() < 0.03, "{shot}: {was_mark:?} {mark:?}");
        assert!(at(&now, 60, 40)[1] > at(&was, 60, 40)[1] + 0.05, "{shot}: {:?} {:?}", at(&was, 60, 40), at(&now, 60, 40));
    }
    let o = d.agent(json!({})).unwrap();
    assert_eq!((&o["shots"], &o["album_name"]), (&json!(2), &json!("Studio")), "{o}");
    // the last one is waited for, and then nothing comes any more
    d.person(json!({"action": "shoot"})).unwrap();
    d.until("it came from the camera", |d| d.agent(json!({})).unwrap()["shots"] == 3);
    assert_eq!(d.person(json!({"action": "stop"})).unwrap(), json!({"on": false}));
    assert_eq!(d.album("Studio").len(), 3);
    assert_eq!(d.k.ok("photo", json!({"op": "follow"}))["follows"], json!([]));
}
/// The person alone connects a camera, shows what it sees and takes pictures.
#[test]
fn an_agent_neither_connects_nor_looks_nor_takes() {
    let d = desk("b-probe-tether-agent", Simulated::sony());
    let e = d.agent(json!({"action": "start"})).unwrap_err();
    assert!(e.contains("only the person") && d.c.0.lock().asked.is_empty(), "{e}");
    d.person(json!({"action": "start"})).unwrap();
    let n = d.c.0.lock().asked.iter().filter(|o| **o == 0x9207).count();
    for a in [json!({"action": "shoot"}), json!({"action": "live", "on": true})] {
        let e = d.agent(a.clone()).unwrap_err();
        assert!(e.contains("only the person"), "{a}: {e}");
    }
    assert!(d.c.0.lock().asked.iter().filter(|o| **o == 0x9207).count() == n && d.k.app.engine.tether.seen().is_none());
    // what it is, is said where everything is said that is open
    let open = |d: &Desk| d.k.app.doors.now().into_iter().find(|x| x.0 == Door::Capture).map(|x| x.1);
    d.until("it is said", |d| open(d).as_deref() == Some("camera"));
    d.person(json!({"action": "live", "on": true})).unwrap();
    d.until("it is seen", |d| d.k.app.engine.tether.seen().is_some());
    // the switch closes it
    d.k.app.doors.set(&[]);
    d.until("it is closed", |d| d.k.app.engine.tether.status().is_none() && d.k.app.engine.tether.seen().is_none());
    assert_eq!(*d.c.0.lock().asked.last().unwrap(), 0x1003);
    assert!(open(&d).is_none());
    let e = d.person(json!({"action": "start"})).unwrap_err();
    assert!(e.contains("Settings") || e.contains("switch"), "{e}");
}
#[test]
fn what_cannot_be_done_says_why() {
    let d = desk("b-probe-tether-no", Simulated::standard());
    for a in ["set", "focus", "live", "shoot", "stop"] {
        assert!(d.person(json!({"action": a, "setting": "iso", "value": "100"})).unwrap_err().contains("no camera is connected"), "{a}");
    }
    for (a, says) in [(json!({"action": "start", "name": "{x}"}), "no word {x}"), (json!({"action": "start", "album": "None"}), "None"), (json!({"action": "start", "preset": {"nothing": 1}}), "a photo has no 'nothing'"), (json!({"action": "start", "preset": {"exposure": 900}}), "exposure"), (json!({"action": "freeze"}), "action:")] {
        let e = d.person(a.clone()).unwrap_err();
        assert!(e.contains(says), "{a}: {e}");
        assert!(d.k.app.engine.tether.status().is_none(), "{a}");
    }
    d.person(json!({"action": "start"})).unwrap();
    for (a, says) in [
        (json!({"action": "start"}), "connected already"),
        (json!({"action": "set", "setting": "iso"}), "value"),
        (json!({"action": "set", "setting": "iso", "value": "12345"}), "this camera takes 100, 200, 400, 800, 1600"),
        (json!({"action": "set", "setting": "program", "value": "auto"}), "cannot be set from here"),
        (json!({"action": "focus"}), "when it takes a picture"),
        (json!({"action": "focus", "steps": 1000}), "steps"),
        (json!({"action": "live"}), "does not show what it sees"),
    ] {
        let e = d.person(a.clone()).unwrap_err();
        assert!(e.contains(says), "{a}: {e}");
    }
    d.c.0.lock().gone = true;
    d.until("it is gone", |d| d.agent(json!({})).unwrap()["on"] == false);
    assert!(d.agent(json!({})).unwrap()["error"].as_str().unwrap().contains("not connected any more"));
}
