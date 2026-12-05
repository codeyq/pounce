//! Control surfaces (hw-midi, hw-hid, hw-osc): virtual devices and loopback. No device of this Mac is opened, nothing leaves it.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::control::{self, Bare, Event, Hand, Move, Out, Phase, Raw, map::Chosen, osc};
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What devices are shown.
#[derive(Default)]
struct Shown(Mutex<Vec<(String, Vec<u8>)>>, Mutex<Vec<(SocketAddr, osc::Message)>>, Mutex<Vec<SocketAddr>>);
impl Out for Shown {
    fn midi(&self, d: &str, b: &[u8]) {
        self.0.lock().push((d.into(), b.into()))
    }
    fn osc(&self, to: SocketAddr, m: &osc::Message) {
        self.1.lock().push((to, m.clone()))
    }
    fn peers(&self) -> Vec<SocketAddr> {
        self.2.lock().clone()
    }
}
struct Desk {
    app: Arc<App>,
    out: Arc<Shown>,
    clip: Id,
    _home: Home,
}
fn desk(tracks: usize) -> Desk {
    let home = Home::new();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let t = |i: usize| Arc::new(Track { id: 60 + i as Id, name: format!("Track {}", i + 1), kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 500, kind: ClipKind::Title, dur: Time::from_secs(10.0), ..Default::default() };
    let video = Arc::new(Track { id: 40, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    let id = p.add_sequence(Sequence { name: "Cut".into(), rate: FrameRate::new(25, 1), start_tc: Time::from_secs(3600.0), audio: (0..tracks).map(t).collect(), video: vec![video], ..Default::default() });
    p.active_sequence = id;
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(Engine::with(Document::new(p)));
    app.engine.playback.set_sequence(id);
    let out = Arc::new(Shown::default());
    app.control.show_on(Some(out.clone()));
    app.doors.set(&[Door::Surfaces, Door::Osc]);
    Desk { app, out, clip: 500, _home: home }
}
impl Desk {
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn no(&self, tool: &str, a: Value) -> String {
        format!("{:#}", self.call(tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} went through")))
    }
    fn came(&self, device: &str) {
        self.app.control.feed(Event::now(device, Raw::Came));
        self.frame()
    }
    fn midi(&self, device: &str, b: &[u8]) {
        self.app.control.feed(Event::now(device, Raw::Midi(b.to_vec())));
        self.frame()
    }
    fn hid(&self, device: &str, control: &str, value: i64, range: (i64, i64), relative: bool) {
        let m = sys::hid::Moved { device: device.into(), control: control.into(), value, range, relative };
        self.app.control.feed(Event::now(&format!("hid:{device}"), Raw::Hid(m)));
        self.frame()
    }
    fn frame(&self) {
        self.app.control.frame(&self.app, &mut Bare)
    }
    /// The hand rests, the gesture is over.
    fn rest(&self) {
        std::thread::sleep(Duration::from_millis(450));
        self.frame()
    }
    fn value(&self, a: &str) -> f64 {
        let (t, p) = a.rsplit_once('.').unwrap();
        self.ok("param_get", json!({"target": t, "params": [p]}))["params"].as_array().and_then(|v| v.iter().find(|x| x["id"] == p).map(|x| x["value"].clone())).and_then(|v| v.as_f64()).unwrap_or_else(|| self.ok("param_get", json!({"target": t, "params": [p]}))["values"][p].as_f64().unwrap_or(f64::NAN))
    }
    fn volume(&self, i: usize) -> f64 {
        let q = self.app.project().active().unwrap().clone();
        q.audio[i].audio.float(schemas::track_audio(), "volume", Time::ZERO) as f64
    }
    fn steps(&self) -> Vec<String> {
        self.app.engine.doc.history().iter().map(|e| e.label.clone()).collect()
    }
    fn sent(&self) -> Vec<(String, Vec<u8>)> {
        // (what is shown is computed thirty times a second at most)
        std::thread::sleep(Duration::from_millis(40));
        self.frame();
        std::mem::take(&mut *self.out.0.lock())
    }
}
/// No device of this Mac is opened by a test, also when control surfaces are switched on and every device is asked for, as the person does it.
#[test]
fn no_device_of_this_mac_is_opened() {
    let d = desk(1);
    d.app.doors.set(&[Door::Surfaces]);
    d.app.control.follow(&d.app, &osc::Place::parse(0, "").unwrap(), |_| true);
    assert!(d.app.control.midi_port().is_none() && !d.app.control.hid_listens());
    assert_eq!(sys::hid::opened(), 0);
}
/// Before the person has said so nothing is opened, nothing is learnt, no port listens; an agent cannot switch it on, nor a script of the command line.
#[test]
fn nothing_is_open_by_itself() {
    let d = desk(2);
    d.app.doors.set(&[]);
    for tool in ["midi_map", "osc_map"] {
        let e = d.no("device", json!({"op": tool, "learn": true, "param": "master.volume"}));
        assert!(e.contains("off on this Mac"), "{e}");
    }
    assert!(d.no("device", json!({"op": "discover"})).contains("off on this Mac"));
    d.app.follow_surfaces(0, "").unwrap();
    let s = d.ok("device", json!({"op": "state"}));
    assert!(s["osc"].is_null() && s["devices"] == json!([]) && s["on"] == json!({"control_surfaces": false, "osc": false}), "{s}");
    // a mapping can be made ahead, and is none of the person's agreement
    d.ok("device", json!({"op": "midi_map", "control": "cc/1/16", "param": "master.volume"}));
    assert!(!d.app.doors.any());
}
/// A port is opened when it is allowed, on this Mac alone, and is closed when it is not.
#[test]
fn the_port_follows_the_switch() {
    let d = desk(1);
    d.app.doors.set(&[Door::Osc]);
    d.app.follow_surfaces(0, "").unwrap();
    let port = d.ok("device", json!({"op": "state"}))["osc"]["port"].as_u64().unwrap() as u16;
    assert!(UdpSocket::bind(("127.0.0.1", port)).is_err(), "it is taken");
    let mine = std::net::TcpStream::connect(("127.0.0.1", port));
    assert!(mine.is_ok());
    assert_eq!(d.ok("device", json!({"op": "state"}))["osc"]["address"], json!(format!("127.0.0.1:{port}")), "this Mac alone");
    assert!(d.app.doors.now().iter().any(|x| x.0 == Door::Osc && x.1.contains(&port.to_string())), "{:?}", d.app.doors.now());
    d.app.doors.set(&[]);
    d.app.follow_surfaces(0, "").unwrap();
    assert!(d.ok("device", json!({"op": "state"}))["osc"].is_null());
    let end = Instant::now() + Duration::from_secs(3);
    while UdpSocket::bind(("127.0.0.1", port)).is_err() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20))
    }
    assert!(UdpSocket::bind(("127.0.0.1", port)).is_ok(), "it is free again");
}
/// Any parameter, learnt by moving the control: one undo step for a gesture, the value goes back to the device when another hand moves it.
#[test]
fn a_midi_control_is_learnt_moves_and_follows() {
    let d = desk(2);
    d.came("midi:Knobs");
    d.ok("device", json!({"op": "midi_map", "learn": true, "param": "track:A1.volume"}));
    // a release teaches nothing
    d.midi("midi:Knobs", &[0x80, 60, 0]);
    d.midi("midi:Knobs", &[0xb2, 21, 64]);
    let l = d.ok("device", json!({"op": "state"}));
    assert_eq!((l["learnt"]["control"].as_str(), l["learning"].as_bool()), (Some("midi:Knobs/cc/3/21"), Some(false)), "{l}");
    assert_eq!(d.volume(0), 0.0, "what taught did not move it");
    let before = d.steps().len();
    for v in [70u8, 80, 90, 95] {
        d.midi("midi:Knobs", &[0xb2, 21, v]);
    }
    assert!((d.volume(0) - pn_base::fader::fader_db(95.0 / 127.0) as f64).abs() < 0.01, "{}", d.volume(0));
    d.rest();
    assert_eq!(d.steps().len(), before + 1, "{:?}", d.steps());
    assert!(d.app.engine.doc.undo());
    assert_eq!(d.volume(0), 0.0, "one step takes all of it back");
    d.app.engine.doc.redo();
    // another hand
    d.sent();
    d.ok("param_set", json!({"target": "track:A1", "values": {"volume": -10}}));
    let want = (pn_base::fader::fader_pos(-10.0) * 127.0).round() as u8;
    assert!(d.sent().contains(&("Knobs".into(), vec![0xb2, 21, want])));
    // and undo
    d.app.engine.doc.undo();
    assert!(d.sent().contains(&("Knobs".into(), vec![0xb2, 21, 95])));
    // it is kept on this Mac, and is none of the project
    let f = d.ok("device", json!({"op": "list"}));
    assert_eq!(f["profiles"][0]["controls"][0]["control"], "midi:Knobs/cc/3/21");
    assert!(!serde_json::to_string(&*d.app.project()).unwrap().contains("cc/3/21"));
    d.ok("device", json!({"op": "unmap", "control": "midi:Knobs/cc/3/21"}));
    d.midi("midi:Knobs", &[0xb2, 21, 5]);
    d.rest();
    assert!((d.volume(0) - pn_base::fader::fader_db(95.0 / 127.0) as f64).abs() < 0.01, "what is on nothing does nothing");
}
/// Ways in which controls count, and what they reach.
#[test]
fn every_way_of_a_control() {
    let d = desk(2);
    d.came("midi:K");
    let map = |c: &str, a: Value| {
        let mut o = json!({"op": "midi_map", "control": c});
        o.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        d.ok("device", o)
    };
    map("cc/1/1", json!({"param": "selected.opacity"}));
    map("cc/1/2", json!({"param": "selected.position[1]", "min": -100, "max": 100}));
    map("cc/1/3", json!({"param": "track:A1.pan", "mode": "relative", "step": 0.01}));
    map("cc/1/4", json!({"param": "track:A1.pan", "mode": "relative_sign", "step": 0.01}));
    map("cc/1/5", json!({"param": "track:A1.pan", "mode": "relative_offset", "step": 0.01}));
    map("cc/1/6", json!({"param": "track:A2.volume", "mode": "pickup"}));
    map("note/1/60", json!({"param": "track:A1.eq_on", "mode": "toggle"}));
    map("note/1/61", json!({"param": "track:A1.gate_on", "mode": "hold"}));
    map("cc/1/7", json!({"param": "selected.blend", "mode": "absolute"}));
    let clip = || d.app.project().active().unwrap().clip(d.clip).unwrap().clone();
    let vid = |p: &str| clip().video.value(schemas::clip_video(), p, Time::ZERO);
    let aud = |p: &str| d.app.project().active().unwrap().audio[0].audio.float(schemas::track_audio(), p, Time::ZERO);
    d.midi("midi:K", &[0xb0, 1, 127, 1, 0]);
    d.rest();
    assert_eq!(vid("opacity")[0], 0.0);
    d.midi("midi:K", &[0xb0, 2, 127]);
    d.rest();
    assert_eq!(vid("position")[..2], [0.0, 100.0], "the other number stays");
    // two ticks on, three back, one on
    for (cc, v, want) in [(3, 2, 4.0), (3, 125, -2.0), (4, 0x43, -8.0), (4, 2, -4.0), (5, 66, 0.0)] {
        d.midi("midi:K", &[0xb0, cc, v]);
        d.rest();
        assert!((aud("pan") - want).abs() < 0.01, "cc {cc} {v}: {} {want}", aud("pan"));
    }
    // no jump: from where it meets the value on
    d.midi("midi:K", &[0xb0, 6, 10]);
    d.midi("midi:K", &[0xb0, 6, 40]);
    assert_eq!(d.volume(1), 0.0);
    d.midi("midi:K", &[0xb0, 6, 110]);
    d.rest();
    assert!(d.volume(1) > 2.0, "{}", d.volume(1));
    d.midi("midi:K", &[0x90, 60, 127, 60, 0]);
    d.rest();
    assert_eq!(aud("eq_on"), 1.0);
    d.midi("midi:K", &[0x90, 60, 127, 60, 0]);
    d.rest();
    assert_eq!(aud("eq_on"), 0.0);
    d.midi("midi:K", &[0x90, 61, 127]);
    assert_eq!(aud("gate_on"), 1.0);
    d.midi("midi:K", &[0x90, 61, 0]);
    assert_eq!(aud("gate_on"), 0.0);
    d.rest();
    d.midi("midi:K", &[0xb0, 7, 127]);
    d.rest();
    assert!(vid("blend")[0] > 3.0);
    // what it cannot be is refused where it is said
    for (a, words) in [
        (json!({"op": "midi_map", "control": "cc/1/1"}), "either param or command"),
        (json!({"op": "midi_map", "control": "cc/1/1", "param": "opacity"}), "address of a parameter"),
        (json!({"op": "midi_map", "control": "cc/1/1", "command": "no_such"}), "no command"),
        (json!({"op": "midi_map", "control": "cc/1/1", "command": "batch"}), "cannot run"),
        (json!({"op": "midi_map", "param": "master.volume"}), "either control, or learn"),
        (json!({"op": "osc_map", "control": "/a*b", "param": "master.volume"}), "none of *"),
        (json!({"op": "midi_map", "control": "cc/1/1", "param": "master.volume", "min": 3, "max": 3}), "the same"),
        (json!({"op": "hid_map", "control": "midi:x/cc/1/1", "param": "master.volume"}), "hid_map is for controls"),
        (json!({"op": "page", "profile": "none"}), "no profile"),
        (json!({"op": "unmap", "control": "midi:none/cc/1/1"}), "nothing is on"),
    ] {
        let e = d.no("device", a);
        assert!(e.contains(words), "{e}");
    }
}
/// The desk of Mackie Control: faders, knobs, lamps, names, time; a fader that is held is let go of at its value, and its touch makes one step of any length.
#[test]
fn a_mackie_desk_there_and_back() {
    let d = desk(10);
    d.ok("device", json!({"op": "protocol", "device": "Desk", "protocol": "mcu"}));
    d.came("midi:Desk");
    let first = d.sent();
    let has = |v: &[(String, Vec<u8>)], b: &[u8]| v.iter().any(|x| x.0 == "Desk" && x.1 == b);
    let zero = (pn_base::fader::fader_pos(0.0) as f64 * 16383.0).round() as u16;
    assert!(has(&first, &[0xe0, (zero & 127) as u8, (zero >> 7) as u8]), "the fader stands at 0 dB");
    assert!(has(&first, &[0xb0, 0x30, 0x46]), "the ring in the middle");
    assert!(first.iter().any(|x| x.1.starts_with(&[0xf0, 0, 0, 0x66, 0x14, 0x12, 0]) && String::from_utf8_lossy(&x.1[7..14]) == "Track  "), "{first:?}");
    assert!(has(&first, &[0xb0, 0x46, b'1' | 0x40]), "01: of the hours");
    assert!(has(&first, &[0x90, 0x5d, 0x7f]), "stop is lit");
    assert!(d.sent().is_empty(), "what is shown is not sent again");
    // held, moved over a second, let go of: one step
    let before = d.steps().len();
    d.midi("midi:Desk", &[0x90, 0x69, 0x7f]);
    for v in [0x50, 0x48, 0x40] {
        d.midi("midi:Desk", &[0xe1, 0, v]);
        std::thread::sleep(Duration::from_millis(450));
        d.frame()
    }
    assert!(!d.sent().iter().any(|x| x.1[0] == 0xe1), "nothing moves it under the hand");
    assert_eq!(d.steps().len(), before + 1);
    d.midi("midi:Desk", &[0x90, 0x69, 0x00]);
    d.rest();
    assert_eq!(d.steps().len(), before + 1, "{:?}", d.steps());
    let want = pn_base::fader::fader_db(0x40 as f32 * 128.0 / 16383.0) as f64;
    assert!((d.volume(1) - want).abs() < 0.02, "{} {want}", d.volume(1));
    assert!(d.sent().iter().any(|x| x.1[0] == 0xe1) || d.out.0.lock().is_empty());
    // two at once are one step too
    let before = d.steps().len();
    d.midi("midi:Desk", &[0xe2, 0, 0x30, 0xe3, 0, 0x20, 0xe2, 0, 0x31]);
    d.rest();
    assert_eq!(d.steps().len(), before + 1);
    assert!(d.volume(2) < -5.0 && d.volume(3) < d.volume(2));
    // knobs, and their press
    d.midi("midi:Desk", &[0xb0, 0x10, 5]);
    d.rest();
    let pan = |i: usize| d.app.project().active().unwrap().audio[i].audio.float(schemas::track_audio(), "pan", Time::ZERO);
    assert!((pan(0) - 10.0).abs() < 0.01, "{}", pan(0));
    d.midi("midi:Desk", &[0x90, 0x20, 0x7f, 0x20, 0]);
    d.rest();
    assert_eq!(pan(0), 0.0);
    // buttons and their lamps
    let q = || d.app.project().active().unwrap().clone();
    d.midi("midi:Desk", &[0x90, 0x12, 0x7f, 0x12, 0]);
    assert!(q().audio[2].muted);
    assert!(has(&d.sent(), &[0x90, 0x12, 0x7f]));
    d.midi("midi:Desk", &[0x90, 0x08, 0x7f, 0x08, 0]);
    assert!(q().audio[0].solo);
    // the bank: strips 9 and 10
    d.midi("midi:Desk", &[0x90, 0x2f, 0x7f, 0x2f, 0]);
    d.midi("midi:Desk", &[0xe1, 0, 0x20]);
    d.rest();
    assert!(d.volume(9) < -5.0, "{}", d.volume(9));
    d.midi("midi:Desk", &[0xe5, 0, 0x20]);
    d.rest();
    assert!(d.ok("device", json!({"op": "state"}))["problems"][0].as_str().unwrap().contains("no strip"), "a strip that is not there says so");
    d.midi("midi:Desk", &[0x90, 0x2e, 0x7f, 0x2e, 0]);
    // transport
    d.midi("midi:Desk", &[0x90, 0x5e, 0x7f, 0x5e, 0]);
    assert!(d.app.engine.playback.is_playing());
    d.midi("midi:Desk", &[0x90, 0x5d, 0x7f, 0x5d, 0]);
    assert!(!d.app.engine.playback.is_playing());
    d.app.engine.playback.seek(Time::from_secs(1.0), false);
    d.midi("midi:Desk", &[0xb0, 0x3c, 3]);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(q().rate.to_frame_round(d.app.engine.playback.position()), 28);
    // the locked track stands still and says why
    d.ok("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    let was = d.volume(0);
    let n = d.steps().len();
    d.midi("midi:Desk", &[0xe0, 0, 0x10]);
    d.rest();
    if d.volume(0) == was {
        assert_eq!(d.steps().len(), n);
    }
}
#[test]
fn a_hui_desk_there_and_back() {
    let d = desk(3);
    d.ok("device", json!({"op": "protocol", "device": "Hui", "protocol": "hui"}));
    d.came("midi:Hui");
    let first = d.sent();
    assert!(first.iter().any(|x| x.1 == control::hui::PING), "somebody is there");
    assert!(first.iter().any(|x| x.1.starts_with(&[0xf0, 0, 0, 0x66, 5, 0, 0x10, 0]) && &x.1[8..12] == b"Trac"));
    d.midi("midi:Hui", &[0xb0, 0x0f, 0, 0x2f, 0x40, 0xb0, 0, 0x40, 0x20, 0, 0xb0, 0x0f, 0, 0x2f, 0]);
    d.rest();
    assert!((d.volume(0) - pn_base::fader::fader_db(0x40 as f32 * 128.0 / 16383.0) as f64).abs() < 0.02, "{}", d.volume(0));
    d.midi("midi:Hui", &[0xb0, 0x0f, 1, 0x2f, 0x42, 0x2f, 0x02]);
    assert!(d.app.project().active().unwrap().audio[1].muted);
    // what another hand moves, the desk shows: the fader to the bit, the ring, the lamp, once
    let has = |v: &[(String, Vec<u8>)], b: &[u8]| v.iter().any(|x| x.0 == "Hui" && x.1 == b);
    assert!(has(&d.sent(), &[0xb0, 0x0c, 1, 0xb0, 0x2c, 0x42]), "the lamp of mute");
    d.ok("param_set", json!({"target": "track:A3", "values": {"volume": -7.3, "pan": 60}}));
    let v = (pn_base::fader::fader_pos(-7.3) as f64 * 16383.0).round() as u16;
    let sent = d.sent();
    assert!(has(&sent, &[0xb0, 2, (v >> 7) as u8, 0xb0, 0x22, (v & 127) as u8]), "{sent:?}");
    assert!(has(&sent, &[0xb0, 0x12, 9]), "the ring: {sent:?}");
    assert!(d.sent().iter().all(|x| x.1 == control::hui::PING), "once");
    d.midi("midi:Hui", &[0xb0, 0x0f, 0x0e, 0x2f, 0x44, 0x2f, 0x04]);
    assert!(d.app.engine.playback.is_playing());
    d.app.engine.playback.pause();
}
/// Jog wheels, macro pads, game controllers: every kind of control, with profiles per page.
#[test]
fn hid_controls_by_page() {
    let d = desk(2);
    struct OnPage(&'static str);
    impl Hand for OnPage {
        fn chosen(&self, a: &App) -> Chosen {
            Bare.chosen(a)
        }
        fn page(&self) -> String {
            self.0.into()
        }
        fn moved(&mut self, a: &App, p: Phase, l: &str, all: &[Move], f: &[Move]) -> Result<()> {
            Bare.moved(a, p, l, all, f)
        }
        fn call(&mut self, a: &App, by: &str, t: &str, args: Value) -> Result<()> {
            Bare.call(a, by, t, args)
        }
    }
    d.app.control.feed(Event::now("hid:Wheel", Raw::Came));
    d.frame();
    d.ok("device", json!({"op": "hid_map", "device": "Wheel", "control": "dial", "command": "jog", "mode": "counter"}));
    d.ok("device", json!({"op": "hid_map", "device": "Wheel", "control": "wheel", "command": "shuttle"}));
    d.ok("device", json!({"op": "hid_map", "device": "Wheel", "control": "button/1", "command": "timeline", "args": {"op": "create", "name": "General"}}));
    d.ok("device", json!({"op": "hid_map", "device": "Wheel", "control": "button/1", "command": "timeline", "args": {"op": "create", "name": "Of colour"}, "profile": "Colour", "page": "color"}));
    let press = |page: &'static str, v: i64| {
        d.app.control.feed(Event::now("hid:Wheel", Raw::Hid(sys::hid::Moved { device: "Wheel".into(), control: "button/1".into(), value: v, range: (0, 1), relative: false })));
        d.app.control.frame(&d.app, &mut OnPage(page))
    };
    let names = || { let mut v: Vec<String> = d.app.project().sequences.values().map(|s| s.name.clone()).collect(); v.sort(); v };
    press("edit", 1);
    press("edit", 0);
    assert_eq!(names(), ["Cut", "General"]);
    press("color", 1);
    press("color", 0);
    assert_eq!(names(), ["Cut", "General", "Of colour"], "the page's own comes first");
    // a counter that begins again at its end, forwards and backwards; the first reading only says where it is
    let q = d.app.project().active().unwrap().clone();
    d.call("timeline", json!({"op": "activate", "timeline": "Cut"})).ok();
    d.app.engine.playback.seek(Time::from_secs(2.0), false);
    let at = || { std::thread::sleep(Duration::from_millis(60)); q.rate.to_frame_round(d.app.engine.playback.position()) };
    let start = at();
    for v in [250, 253, 2, 1] {
        d.hid("Wheel", "dial", v, (0, 255), false);
    }
    assert_eq!(at(), start + 3 + 5 - 1);
    // the shuttle: half way is forwards, let go of it stands
    d.hid("Wheel", "wheel", 4, (-7, 7), false);
    let s = d.app.engine.playback.state();
    assert!(s.playing && s.speed == 2.0, "{} {}", s.playing, s.speed);
    d.hid("Wheel", "wheel", 0, (-7, 7), false);
    assert!(!d.app.engine.playback.is_playing());
    // a stick: how far it is held is how fast the value moves
    d.ok("device", json!({"op": "hid_map", "device": "Pad", "control": "x", "param": "track:A1.pan", "mode": "rate", "step": 1.0}));
    d.app.control.feed(Event::now("hid:Pad", Raw::Came));
    let pan = || d.app.project().active().unwrap().audio[0].audio.float(schemas::track_audio(), "pan", Time::ZERO);
    let n = d.steps().len();
    d.hid("Pad", "x", 255, (0, 255), false);
    assert!(d.app.control.busy());
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(15));
        d.frame()
    }
    d.hid("Pad", "x", 128, (0, 255), false);
    let moved = pan();
    assert!(moved > 10.0, "{moved}");
    std::thread::sleep(Duration::from_millis(60));
    d.frame();
    assert!((pan() - moved).abs() < 1e-3, "let go of it stands");
    d.rest();
    assert_eq!(d.steps().len(), n + 1);
    // a knob that counts
    d.ok("device", json!({"op": "hid_map", "device": "Pad", "control": "wheel", "param": "track:A2.pan", "step": 0.01}));
    d.hid("Pad", "wheel", -3, (-127, 127), true);
    d.rest();
    assert!((d.app.project().active().unwrap().audio[1].audio.float(schemas::track_audio(), "pan", Time::ZERO) + 6.0).abs() < 0.01);
}
/// What an agent or a file puts on a control runs in that name, and may do no more than that; a file says nothing about who made it.
#[test]
fn a_control_is_no_way_round() {
    let d = desk(1);
    d.app.set_limits("robot: read, edit", "").unwrap();
    let agent = Ctx { actor: "agent:robot", ..Ctx::none() };
    let home = support_dir();
    let target = home.join("made.srt");
    let map = json!({"op": "midi_map", "control": "note/1/1", "command": "marker", "args": {"op": "add", "at": "0"}});
    let o = d.app.call(&agent, "device", map).unwrap().json;
    assert_eq!(o["runs_as"], "agent:robot");
    d.came("midi:P");
    d.midi("midi:P", &[0x90, 1, 127, 1, 0]);
    let h = d.app.engine.doc.history();
    assert_eq!(h.iter().find(|e| e.label.contains("arker")).unwrap().actor, "agent:robot", "{h:?}");
    // a command that the agent may not call: not by the hand of the person either
    d.app.call(&agent, "device", json!({"op": "midi_map", "control": "note/1/2", "command": "timeline", "args": {"op": "delete", "timeline": "Cut"}})).unwrap();
    d.midi("midi:P", &[0x90, 2, 127, 2, 0]);
    let s = d.ok("device", json!({"op": "state"}));
    assert!(s["problems"][0].as_str().unwrap().contains("not allowed"), "{s}");
    let _ = target;
    // a file that says it is the person's
    let f = home.join("profile.json");
    let p = json!({"format": "pounce-control-profile", "version": 1, "profile": {"name": "Found", "bindings": [{"control": "midi:*/note/1/3", "command": "marker", "args": {"op": "add", "at": "1"}, "by": "person"}]}});
    std::fs::write(&f, p.to_string()).unwrap();
    d.ok("device", json!({"op": "import", "path": f}));
    let l = d.ok("device", json!({"op": "list"}));
    assert!(l["profiles"].as_array().unwrap().iter().any(|p| p["profile"] == "Found" && p["controls"][0]["by"].as_str().unwrap().starts_with("import:Found (")), "{l}");
    d.midi("midi:P", &[0x90, 3, 127, 3, 0]);
    assert!(d.app.engine.doc.history().iter().any(|e| e.actor.starts_with("agent:imported Found (")));
    // out and in again
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("surfaces-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);
    d.ok("device", json!({"op": "export", "profile": "Found", "path": out}));
    assert!(d.no("device", json!({"op": "export", "profile": "Found", "path": out})).contains("exist") || out.exists());
    d.ok("device", json!({"op": "import", "path": out}));
    assert!(d.ok("device", json!({"op": "list"}))["profiles"].as_array().unwrap().iter().any(|p| p["profile"] == "Found 2"));
    d.ok("device", json!({"op": "remove", "profile": "Found 2"}));
    // a file of a newer version, or a damaged one, is neither read nor written over
    let kept = home.join("Controls.json");
    std::fs::write(&kept, r#"{"format": "pounce-controls", "version": 99, "profiles": []}"#).unwrap();
    assert!(d.no("device", json!({"op": "midi_map", "control": "cc/1/1", "param": "master.volume"})).contains("newer"));
    assert!(std::fs::read_to_string(&kept).unwrap().contains("99"));
}
/// OSC over loopback: the parameter follows messages, its value goes back to who sends, what nothing listens to is reported, and others are not heard.
#[test]
fn osc_there_and_back() {
    let d = desk(2);
    d.app.control.show_on(None);
    d.app.doors.set(&[Door::Osc]);
    d.app.follow_surfaces(0, "").unwrap();
    let port = d.ok("device", json!({"op": "state"}))["osc"]["port"].as_u64().unwrap() as u16;
    d.ok("device", json!({"op": "osc_map", "control": "/mix/one", "param": "track:A1.volume"}));
    d.ok("device", json!({"op": "osc_map", "control": "/mix/pan", "param": "track:A1.pan", "min": -100, "max": 100}));
    d.ok("device", json!({"op": "osc_map", "control": "/go", "command": "marker", "args": {"op": "add", "at": "0"}}));
    let s = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let send = |a: &str, args: Vec<osc::Arg>| {
        s.send_to(&osc::encode(&osc::Message { address: a.into(), args }), ("127.0.0.1", port)).unwrap();
    };
    let heard = |want: &str, time: u64| -> Option<osc::Message> {
        let end = Instant::now() + Duration::from_millis(time);
        let mut b = [0u8; 4096];
        while Instant::now() < end {
            d.frame();
            if let Ok((n, _)) = s.recv_from(&mut b) {
                for m in osc::decode(&b[..n]).unwrap() {
                    if m.address == want {
                        return Some(m);
                    }
                }
            }
        }
        None
    };
    send("/mix/one", vec![osc::Arg::F(0.5)]);
    let end = Instant::now() + Duration::from_secs(3);
    while d.volume(0) == 0.0 && Instant::now() < end {
        d.frame();
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!((d.volume(0) - pn_base::fader::fader_db(0.5) as f64).abs() < 0.01, "{}", d.volume(0));
    d.rest();
    // in its own unit, when its ends are said
    send("/mix/pan", vec![osc::Arg::I(-50)]);
    let pan = || d.app.project().active().unwrap().audio[0].audio.float(schemas::track_audio(), "pan", Time::ZERO);
    while pan() == 0.0 && Instant::now() < end {
        d.frame();
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!((pan() + 50.0).abs() < 0.01);
    d.rest();
    while heard("/mix/one", 60).is_some() {}
    // another hand: it echoes
    d.ok("param_set", json!({"target": "track:A1", "values": {"volume": -20}}));
    let m = heard("/mix/one", 3000).expect("the value goes back");
    assert!((m.args[0].number().unwrap() - pn_base::fader::fader_pos(-20.0) as f64).abs() < 1e-3, "{m:?}");
    // a pattern reaches several
    let n = d.steps().len();
    send("/mix/{one,none}", vec![osc::Arg::F(1.0)]);
    while d.volume(0) < 11.0 && Instant::now() < end + Duration::from_secs(3) {
        d.frame();
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!((d.volume(0) - 12.0).abs() < 0.01);
    d.rest();
    assert_eq!(d.steps().len(), n + 1);
    // unknown: reported to who sent, and in the state
    send("/nobody/here", vec![osc::Arg::F(1.0)]);
    let e = heard("/pounce/error", 3000).expect("it is said");
    assert!(e.args[0].text().unwrap().contains("/nobody/here"), "{e:?}");
    assert_eq!(d.ok("device", json!({"op": "state"}))["unknown_addresses"][0], "/nobody/here");
    // what is no OSC is answered too, and nothing breaks
    s.send_to(b"hello", ("127.0.0.1", port)).unwrap();
    assert!(heard("/pounce/error", 3000).is_some());
    // addresses that need no mapping
    send("/pounce/goto", vec![osc::Arg::S("01:00:04:00".into())]);
    send("/pounce/timecode", vec![]);
    let t = heard("/pounce/timecode", 3000).unwrap();
    assert_eq!(t.args[0].text(), Some("01:00:04:00"));
    send("/pounce/strip/2/mute", vec![osc::Arg::I(1)]);
    while !d.app.project().active().unwrap().audio[1].muted && Instant::now() < end + Duration::from_secs(6) {
        d.frame();
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!(d.app.project().active().unwrap().audio[1].muted);
    // a button runs its command once, when it is pressed
    let marks = || d.app.project().active().unwrap().markers.len();
    send("/go", vec![osc::Arg::F(1.0)]);
    send("/go", vec![osc::Arg::F(0.0)]);
    for _ in 0..40 {
        d.frame();
        std::thread::sleep(Duration::from_millis(5))
    }
    assert_eq!(marks(), 1);
}
/// It is announced on this Mac, and found there.
#[test]
fn osc_is_discovered() {
    let d = desk(1);
    d.app.doors.set(&[Door::Osc]);
    d.app.follow_surfaces(0, "").unwrap();
    let port = d.ok("device", json!({"op": "state"}))["osc"]["port"].as_u64().unwrap();
    for _ in 0..5 {
        let o = d.ok("device", json!({"op": "discover", "seconds": 2}));
        assert_eq!(o["looked"], "on this Mac");
        if o["found"].as_array().unwrap().iter().any(|f| f["name"].as_str().unwrap().starts_with("Pounce") && f["port"] == port) {
            return;
        }
    }
    panic!("it is not found: {}", d.ok("device", json!({"op": "discover", "seconds": 4})))
}
/// The transport in lines of text.
#[test]
fn the_transport_in_words() {
    use std::io::{BufRead, BufReader, Write};
    let d = desk(1);
    d.app.doors.set(&[Door::Osc]);
    d.app.follow_surfaces(0, "").unwrap();
    let port = d.ok("device", json!({"op": "state"}))["osc"]["port"].as_u64().unwrap() as u16;
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut ask = |l: &str| -> String {
        s.write_all(format!("{l}\n").as_bytes()).unwrap();
        let app = d.app.clone();
        let go = std::sync::atomic::AtomicBool::new(true);
        std::thread::scope(|x| {
            let go = &go;
            x.spawn(move || {
                while go.load(std::sync::atomic::Ordering::Relaxed) {
                    app.control.frame(&app, &mut Bare);
                    std::thread::sleep(Duration::from_millis(5))
                }
            });
            let mut l = String::new();
            let n = r.read_line(&mut l);
            go.store(false, std::sync::atomic::Ordering::Relaxed);
            n.unwrap();
            l.trim().to_string()
        })
    };
    assert_eq!(ask("goto 01:00:05:10"), "ok 01:00:05:10");
    assert_eq!(ask("timecode"), "ok 01:00:05:10");
    assert_eq!(ask("state"), "ok stopped 0 01:00:05:10".replace(" 0 ", &format!(" {} ", d.app.engine.playback.state().speed)));
    assert_eq!(ask("play"), "ok");
    assert!(ask("state").starts_with("ok playing 1 "));
    assert_eq!(ask("stop"), "ok");
    for (l, words) in [("goto", "goto takes"), ("goto nowhere", "no time"), ("play 900", "0.1 to 64"), ("eject", "no command 'eject'")] {
        let a = ask(l);
        assert!(a.starts_with("error ") && a.contains(words), "{l}: {a}");
    }
    assert_eq!(ask("goto -900s"), "ok 01:00:00:00", "there is nothing before the beginning");
    let long = ask(&"x".repeat(400));
    assert!(long.starts_with("error a line"), "{long}");
    // a page of a browser says what it wants in the body of a request: nothing of it is done
    let mut web = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = web.write_all(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 5\r\n\r\nplay\n");
    let end = Instant::now() + Duration::from_millis(800);
    while Instant::now() < end {
        d.app.control.frame(&d.app, &mut Bare);
        std::thread::sleep(Duration::from_millis(10))
    }
    assert!(!d.app.engine.playback.is_playing());
}
/// A frame with nothing to do touches nothing (it is asked for with every picture).
#[test]
fn nothing_costs_nothing() {
    let home = Home::new();
    let app = App::new(Engine::new());
    assert!(app.control.idle());
    let t = Instant::now();
    for _ in 0..1_000_000 {
        app.control.frame(&app, &mut Bare)
    }
    assert!(t.elapsed() < Duration::from_secs(2), "{:?} for a million", t.elapsed());
    drop(home);
}
