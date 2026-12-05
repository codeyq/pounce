//! Controls by another hand (hw-midi, hw-hid, hw-osc): any parameter on a control and back on it, a desk that is driven as its protocol says, the timecode of the
//! transport. Virtual devices alone.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::control::{Bare, Event, Out, Raw, osc};
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
struct Shown(Mutex<Vec<(String, Vec<u8>)>>, Mutex<Vec<osc::Message>>);
impl Out for Shown {
    fn midi(&self, d: &str, b: &[u8]) {
        self.0.lock().push((d.into(), b.into()))
    }
    fn osc(&self, _: SocketAddr, m: &osc::Message) {
        self.1.lock().push(m.clone())
    }
}
struct Desk {
    app: Arc<App>,
    out: Arc<Shown>,
    _home: Home,
}
fn desk(tracks: usize, rate: FrameRate, drop: bool) -> Desk {
    let home = Home::new();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let t = |i: usize| Arc::new(Track { id: 60 + i as Id, name: format!("T{}", i + 1), kind: TrackKind::Audio, clips: if i == 0 { vec![Arc::new(Clip { id: 510, kind: ClipKind::Generator, generator: "tone".into(), dur: Time::from_secs(20.0), ..Default::default() })] } else { vec![] }, ..Default::default() });
    let clip = Clip { id: 500, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::from_secs(1200.0), ..Default::default() };
    let video = Arc::new(Track { id: 40, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    let start = rate.from_frame(rate.parse_timecode(if drop { "01:00:00;00" } else { "01:00:00:00" }).unwrap().0);
    let id = p.add_sequence(Sequence { name: "Cut".into(), rate, drop_frame: drop, start_tc: start, audio: (0..tracks).map(t).collect(), video: vec![video], ..Default::default() });
    p.active_sequence = id;
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let app = App::new(e);
    app.engine.playback.set_sequence(id);
    let out = Arc::new(Shown::default());
    app.control.show_on(Some(out.clone()));
    app.doors.set(&[Door::Surfaces, Door::Osc]);
    Desk { app, out, _home: home }
}
impl Desk {
    fn call(&self, tool: &str, a: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    fn midi(&self, b: &[u8]) {
        self.app.control.feed(Event::now("midi:K", Raw::Midi(b.to_vec())));
        self.app.control.frame(&self.app, &mut Bare);
    }
    /// The hand is taken away.
    fn over(&self) {
        self.app.control.settle(&self.app, &mut Bare)
    }
    /// What is shown now.
    fn sent(&self) -> Vec<(String, Vec<u8>)> {
        std::thread::sleep(Duration::from_millis(40));
        self.app.control.frame(&self.app, &mut Bare);
        std::mem::take(&mut *self.out.0.lock())
    }
}
/// Every parameter of a clip, its effects, its grade, a track, a bus and the main output that is not a text: it is put on a control, its ends are reached, what another hand
/// sets is shown on the control, and what the control shows is what it sets.
#[test]
fn any_parameter_is_on_a_control() {
    let d = desk(1, FrameRate::new(25, 1), false);
    d.ok("fx", json!({"op": "add", "clips": ["clip:500"], "type": "gaussian_blur"}));
    d.ok("grade_node", json!({"op": "add", "clip": "clip:500"}));
    let seq = || d.app.project().active().unwrap().clone();
    let (fx, node) = {
        let q = seq();
        let c = q.clip(500).unwrap();
        (c.fx.first().map(|e| e.id), c.grade.as_ref().and_then(|g| g.nodes.first()).map(|n| n.id))
    };
    d.app.control.feed(Event::now("midi:K", Raw::Came));
    let (fx, node) = (fx.expect("an effect"), node.expect("a node"));
    type Get = fn(&Sequence) -> ParamSet;
    let sets: [(String, &ParamSchema, Get); 6] = [
        ("clip:500".into(), schemas::clip_video(), |q| q.clip(500).unwrap().video.clone()),
        ("clip:510".into(), schemas::clip_audio(), |q| q.clip(510).unwrap().audio.clone()),
        ("track:A1".into(), schemas::track_audio(), |q| q.audio[0].audio.clone()),
        ("master".into(), schemas::track_audio(), |q| q.master.clone()),
        (format!("fx:{fx}"), schemas::video_fx("gaussian_blur").unwrap(), |q| q.clip(500).unwrap().fx[0].params.clone()),
        (format!("node:500/{node}"), schemas::node(), |q| q.clip(500).unwrap().grade.as_ref().unwrap().nodes[0].params.clone()),
    ];
    let (mut n, mut no, mut off) = (0, vec![], vec![]);
    for (t, table, get) in &sets {
        for d0 in table.defs.iter().filter(|x| x.ty != ParamType::Str && x.id != "curve_shape") {
            let id = d0.id;
            let comps = d0.ty.comps();
            let param = if comps > 1 { format!("{t}.{id}[0]") } else { format!("{t}.{id}") };
            // one control sets it, another one shows it (what a hand has moved shows nothing for a moment)
            let (a, z) = (10 + 2 * (n % 16) as u8, 11 + 2 * (n % 16) as u8);
            if let Err(e) = [a, z].into_iter().try_for_each(|c| d.call("device", json!({"op": "midi_map", "control": format!("cc/1/{c}"), "param": param})).map(drop)) {
                no.push(format!("{param}: {e}"));
                continue;
            }
            let now = || get(&seq()).value(table, id, Time::ZERO)[0] as f64;
            let mut got = vec![];
            for x in [0u8, 127] {
                d.midi(&[0xb0, a, x]);
                d.over();
                got.push(now())
            }
            n += 1;
            if (got[0] - got[1]).abs() < 1e-9 {
                let s = d.ok("device", json!({"op": "state"}));
                no.push(format!("{param} ({:?}): 0 and 127 are both {} ({})", d0.ty, got[0], s["problems"]));
                continue;
            }
            // another hand sets it: the control shows it, and what it shows sets the same
            d.sent();
            let mid = match d0.ty {
                ParamType::Bool | ParamType::Choice | ParamType::Int => got[0],
                _ => ((got[0] + 0.3 * (got[1] - got[0])) * 1e3).round() / 1e3,
            };
            let one = match d0.ty {
                ParamType::Bool => json!(mid > 0.5),
                ParamType::Choice => json!(d0.choices[mid as usize]),
                _ => json!(mid),
            };
            let full = if comps > 1 { Value::Array((0..comps).map(|i| if i == 0 { one.clone() } else { Value::Null }).collect()) } else { one };
            if let Err(e) = d.call("param_set", json!({"target": t, "values": {id: full}})) {
                // (it means nothing for this clip, and says what it is of)
                if e.contains("nothing was done") && (e.contains(" is of ") || e.contains("main output") || e.contains("makes more pixels") || e.contains("stabilised") || e.contains(" turns a ")) {
                    continue;
                }
                off.push(format!("{param}: what its control set is refused by hand: {e}"));
                continue;
            }
            let at = now();
            let shown = d.sent();
            let Some((_, b)) = shown.iter().rev().find(|x| x.1.len() == 3 && x.1[0] == 0xb0 && x.1[1] == z).cloned() else {
                off.push(format!("{param}: set to {at} by another hand, nothing is shown on the control"));
                continue;
            };
            d.midi(&b);
            d.over();
            // (a step of 127 along the way of the control; frequencies and faders have a law of their own)
            let (law, back) = (d0.unit == "Hz" || matches!(id, "volume" | "level"), now());
            if (back - at).abs() > if law { 0.08 * (at.abs() + 1.0) } else { 0.6 / 127.0 * (got[1] - got[0]).abs() + 0.51 * (d0.ty == ParamType::Int) as u8 as f64 + 1e-3 } {
                off.push(format!("{param}: {at} is shown as {}, which sets {back} (0..127 is {} to {})", b[2], got[0], got[1]))
            }
        }
    }
    eprintln!("{n} parameters");
    assert!(n > 60 && no.is_empty() && off.is_empty(), "{n} parameters; cannot: {no:#?}\nother than shown: {off:#?}");
}
/// Mackie Control as its protocol is known: a fader is a pitch bend of 14 bits on the channel of its strip, its place comes back as one, and a bank further it is
/// another track's; the display of two lines of 56 letters has the names.
#[test]
fn a_mackie_desk_of_eleven_tracks() {
    let d = desk(11, FrameRate::new(25, 1), false);
    d.app.control.feed(Event::now("midi:K", Raw::Came));
    d.app.control.frame(&d.app, &mut Bare);
    d.ok("device", json!({"op": "protocol", "device": "K", "protocol": "mcu"}));
    let s = d.sent();
    let text: String = s.iter().filter(|x| x.1.starts_with(&[0xf0, 0, 0, 0x66])).filter(|x| x.1.get(5) == Some(&0x12) && x.1.get(6) == Some(&0)).map(|x| String::from_utf8_lossy(&x.1[7..x.1.len() - 1]).into_owned()).collect();
    assert!(text.contains("T1 ") && text.contains("T8") && !text.contains("T9"), "{text:?} {:?}", s.len());
    let vol = |i: usize| d.app.project().active().unwrap().audio[i].audio.float(schemas::track_audio(), "volume", Time::ZERO);
    // strip 3 to the top, touched and let go of
    d.midi(&[0x90, 0x6a, 127]);
    d.midi(&[0xe2, 127, 127]);
    d.midi(&[0x90, 0x6a, 0]);
    d.over();
    let top = vol(2);
    assert!(top >= 6.0 && vol(1) == 0.0 && vol(3) == 0.0, "{top}");
    // the next bank: strip 1 is track 9
    d.midi(&[0x90, 0x2f, 127]);
    d.midi(&[0x90, 0x2f, 0]);
    d.midi(&[0xe0, 0, 0]);
    d.over();
    assert!(vol(8) < -60.0 && vol(0) == 0.0, "{} {}", vol(8), vol(0));
    std::thread::sleep(Duration::from_millis(260));
    // what another hand sets moves the motor, and its place is the value
    d.sent();
    d.ok("param_set", json!({"target": "track:A10", "values": {"volume": -12.0}}));
    let m = d.sent();
    let f = m.iter().find(|x| x.1[0] == 0xe1).unwrap_or_else(|| panic!("{m:?}")).1.clone();
    d.ok("param_set", json!({"target": "track:A10", "values": {"volume": 0.0}}));
    d.midi(&f);
    d.over();
    assert!((vol(9) + 12.0).abs() < 0.05, "{}", vol(9));
}
/// goto and timecode of the transport are those of the timeline, in drop frame too, for every label over a minute where two are left out.
#[test]
fn the_transport_says_where_it_was_sent() {
    use std::io::{BufRead, BufReader, Write};
    for (rate, drop) in [(FrameRate::new(30000, 1001), true), (FrameRate::new(24000, 1001), false), (FrameRate::new(60000, 1001), true)] {
        let d = desk(1, rate, drop);
        d.app.control.show_on(None);
        d.app.follow_surfaces(0, "").unwrap();
        let port = d.ok("device", json!({"op": "state"}))["osc"]["port"].as_u64().unwrap() as u16;
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        let mut say = |l: &str| -> String {
            s.write_all(format!("{l}\n").as_bytes()).unwrap();
            // (the answer comes with a frame of the window)
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (app, s2) = (d.app.clone(), stop.clone());
            let t = std::thread::spawn(move || {
                while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                    app.control.frame(&app, &mut Bare);
                    std::thread::sleep(Duration::from_millis(2))
                }
            });
            let mut x = String::new();
            let got = r.read_line(&mut x);
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            t.join().unwrap();
            got.unwrap();
            x.trim().to_string()
        };
        let labels: &[&str] = if drop { &["01:00:59;29", "01:01:00;02", "01:01:00;03", "01:10:00;00", "01:09:59;28"] } else { &["01:00:59:23", "01:01:00:00", "01:01:00:01"] };
        for l in labels {
            let l = if rate.nominal() == 60 && *l == "01:01:00;02" { "01:01:00;04" } else if rate.nominal() == 60 && *l == "01:01:00;03" { "01:01:00;05" } else { l };
            assert_eq!(say(&format!("goto {l}")), format!("ok {l}"), "{rate}");
            assert_eq!(say("timecode"), format!("ok {l}"), "{rate}");
        }
    }
}
/// Lamps and buttons of a Mackie desk and of a HUI where they are by the protocols: solo is not mute; the buttons beside the transport do what stands on them.
#[test]
fn lamps_and_buttons_are_where_they_are() {
    let d = desk(3, FrameRate::new(25, 1), false);
    d.app.control.feed(Event::now("midi:K", Raw::Came));
    d.app.control.frame(&d.app, &mut Bare);
    d.ok("device", json!({"op": "protocol", "device": "K", "protocol": "mcu"}));
    d.sent();
    let lamp = |s: &[(String, Vec<u8>)], note: u8| s.iter().rev().find(|x| x.1.len() == 3 && x.1[0] == 0x90 && x.1[1] == note).map(|x| x.1[2]);
    d.ok("track", json!({"op": "set", "track": "A2", "values": {"solo": true}}));
    let s = d.sent();
    assert_eq!((lamp(&s, 0x09), lamp(&s, 0x11)), (Some(127), None), "solo of the second strip: {s:?}");
    d.ok("track", json!({"op": "set", "track": "A2", "values": {"solo": false, "muted": true}}));
    let s = d.sent();
    assert_eq!((lamp(&s, 0x09), lamp(&s, 0x11)), (Some(0), Some(127)), "mute: {s:?}");
    let press = |n: u8| {
        d.midi(&[0x90, n, 127]);
        d.midi(&[0x90, n, 0]);
    };
    // undo
    press(0x51);
    let t = || d.app.project().active().unwrap().audio[1].clone();
    assert!(t().solo && !t().muted, "taken back");
    // touch: the strips write automation so
    press(0x4d);
    let modes = serde_json::to_string(&*d.app.project()).unwrap();
    assert!(modes.contains("\"touch\""), "automation");
    // a HUI
    d.ok("device", json!({"op": "protocol", "device": "K", "protocol": "hui"}));
    d.ok("track", json!({"op": "set", "track": "A2", "values": {"solo": false, "muted": false}}));
    d.sent();
    d.ok("track", json!({"op": "set", "track": "A2", "values": {"solo": true}}));
    let all: Vec<u8> = d.sent().into_iter().flat_map(|x| x.1).collect();
    let has = |port: u8| all.windows(6).any(|w| w[..3] == [0xb0, 0x0c, 1] && w[4] == 0x2c && w[5] == 0x40 | port) || all.windows(5).any(|w| w[..3] == [0xb0, 0x0c, 1] && w[3] == 0x2c && w[4] == 0x40 | port);
    assert!(has(3) && !has(2), "solo is port 3 of its zone, mute port 2: {all:02x?}");
}
/// Cycle of a Mackie desk: the transport loops, and does not.
#[test]
fn the_cycle_button_loops() {
    let d = desk(1, FrameRate::new(25, 1), false);
    d.app.control.feed(Event::now("midi:K", Raw::Came));
    d.app.control.frame(&d.app, &mut Bare);
    d.ok("device", json!({"op": "protocol", "device": "K", "protocol": "mcu"}));
    let was = d.app.engine.playback.state().looping;
    for want in [!was, was] {
        d.midi(&[0x90, 0x56, 127]);
        d.midi(&[0x90, 0x56, 0]);
        let s = d.ok("device", json!({"op": "state"}));
        assert_eq!(d.app.engine.playback.state().looping, want, "{}", s["problems"]);
    }
}
