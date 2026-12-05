//! Time code and the sampler of foley on MIDI (aud-chase, aud-adr): MIDI time code to and from a virtual device of CoreMIDI, LTC chased by the command, keys
//! that play sounds of the pool. Devices of this Mac, MIDI and HID, are opened only when their names begin with "Pounce MIDI test"; the output is the null device.
use parking_lot::Mutex;
use pn_audio::device::host_time_ns;
use pn_audio::device::midi::Virtual;
use pn_audio::mtc;
use pn_base::*;
use pn_commands::control::osc;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

const PREFIX: &str = "Pounce MIDI test";
fn ours(n: &str) -> bool {
    n.starts_with(PREFIX)
}
struct Rig {
    app: Arc<App>,
    seqs: Vec<(Id, FrameRate, bool)>,
    _home: Home,
    /// One test at a time: a listener hears the virtual devices of every test of this program.
    _turn: parking_lot::MutexGuard<'static, ()>,
}
static TURN: Mutex<()> = Mutex::new(());
/// Timelines of a minute at these rates (start 01:00:00:00), the first one open; MIDI devices of the tests are switched on, as the person does.
fn rig(rates: &[(FrameRate, bool)]) -> Rig {
    let turn = TURN.lock();
    let home = Home::new();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let mut seqs = vec![];
    for (k, (rate, drop)) in rates.iter().enumerate() {
        let c = Arc::new(Clip { id: 30 + k as Id * 10, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 60, ..Default::default() });
        let v = Arc::new(Track { id: 31 + k as Id * 10, kind: TrackKind::Video, clips: vec![c], ..Default::default() });
        let a = Arc::new(Track { id: 32 + k as Id * 10, kind: TrackKind::Audio, name: "Foley".into(), ..Default::default() });
        let start = rate.from_frame(rate.parse_timecode(if *drop { "01:00:00;00" } else { "01:00:00:00" }).unwrap().0);
        let id = p.add_sequence(Sequence { name: format!("T{k}"), rate: *rate, drop_frame: *drop, start_tc: start, video: vec![v], audio: vec![a], ..Default::default() });
        seqs.push((id, *rate, *drop));
    }
    p.active_sequence = seqs[0].0;
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let app = App::new(e);
    app.engine.playback.set_sequence(seqs[0].0);
    app.doors.set(&[Door::Surfaces]);
    pn_audio::device::midi::name_virtual(PREFIX);
    app.control.follow(&app, &osc::Place::parse(0, "").unwrap(), ours);
    Rig { app, seqs, _home: home, _turn: turn }
}
impl Rig {
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn no(&self, tool: &str, a: Value) -> String {
        format!("{:#}", self.call(tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} went through")))
    }
    fn open(&self, k: usize) {
        let pb = &self.app.engine.playback;
        pb.pause();
        self.app.engine.doc.edit_in(None, None, "open", "", |p| {
            p.active_sequence = self.seqs[k].0;
            Ok(())
        })
        .unwrap();
        pb.set_sequence(self.seqs[k].0);
    }
    /// A virtual device is seen by the listener of the control layer.
    fn device(&self, name: &str, got: impl Fn(Vec<u8>) + Send + Sync + 'static) -> Virtual {
        let v = Virtual::new(name, got).expect("a virtual MIDI device");
        until("the device is there", 8.0, || self.app.control.midi_port().and_then(|w| w.upgrade()).is_some_and(|m| m.devices().iter().any(|d| d.name == name)));
        v
    }
}
fn until(what: &str, secs: f64, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while !f() {
        assert!(Instant::now() < end, "{what}: not within {secs} s");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn midi_there() -> bool {
    static THERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *THERE.get_or_init(|| {
        let ok = Virtual::new(&format!("{PREFIX} probe {}", std::process::id()), |_| {}).is_some();
        if !ok {
            eprintln!("this Mac has no MIDI server: not run");
        }
        ok
    })
}
/// Frames of the code from midnight where the transport is heard now.
fn code_now(app: &App) -> f64 {
    let q = app.engine.playback.sequence().unwrap();
    let words = if q.rate.nominal() > 30 { pn_audio::ltc::halved(q.rate) } else { q.rate };
    (q.start_tc + app.engine.playback.position()).secs() * words.fps()
}

/// MIDI time code goes out at every rate of a timeline that it has (pairs of frames above 30), locked to the transport: every time that is read where it comes
/// is the transport's within a frame; a full frame says where it rests and where it jumps to. Rates that MIDI time code has none of are refused.
#[test]
fn mtc_goes_out_at_every_rate_locked_to_the_transport() {
    if !midi_there() {
        return;
    }
    let rates = [
        (FrameRate::new(24000, 1001), false),
        (FrameRate::new(24, 1), false),
        (FrameRate::new(25, 1), false),
        (FrameRate::new(30000, 1001), true),
        (FrameRate::new(30000, 1001), false),
        (FrameRate::new(30, 1), false),
        (FrameRate::new(48, 1), false),
        (FrameRate::new(50, 1), false),
        (FrameRate::new(60000, 1001), true),
        (FrameRate::new(60, 1), false),
        (FrameRate::new(120, 1), false),
    ];
    let r = rig(&rates);
    let name = format!("{PREFIX} out {}", std::process::id());
    // what comes, when, and where the transport was heard then
    let got: Arc<Mutex<Vec<(u64, Vec<u8>, f64)>>> = Arc::default();
    let (g, app) = (got.clone(), r.app.clone());
    let _v = r.device(&name, move |b| g.lock().push((host_time_ns(), b, code_now(&app))));
    let mut worst: f64 = 0.0;
    for (k, (rate, drop)) in rates.iter().enumerate() {
        r.open(k);
        let words = if rate.nominal() > 30 { pn_audio::ltc::halved(*rate) } else { *rate };
        if k == rates.len() - 1 {
            let e = r.no("device", json!({"op": "timecode", "mode": "generate", "device": name}));
            assert!(e.contains("MIDI time code counts 24, 25, 29.97 and 30"), "{e}");
            break;
        }
        let pb = &r.app.engine.playback;
        pb.seek(Time::SECOND * 10, false);
        r.ok("device", json!({"op": "timecode", "mode": "generate", "device": name}));
        // resting: a full frame of where it rests
        until("a full frame", 5.0, || got.lock().iter().any(|x| x.1.len() == 10));
        let mut rd = mtc::Reader::new(Some(words));
        let mut heard = vec![];
        for (h, b, x) in got.lock().drain(..) {
            rd.push(&b, h as f64 * 1e-9, &mut |t| heard.push((t, x)));
        }
        let (f, x) = heard.iter().find(|x| x.0.located).unwrap_or_else(|| panic!("{rate}: {heard:?}"));
        assert_eq!((f.frame, f.rate, f.drop), ((x + 1e-6).floor() as i64, words, *drop), "{rate} rests");
        // playing: every time that is read is where the transport is
        pb.play(1.0);
        std::thread::sleep(Duration::from_millis(1200));
        // (what comes after it is of before: the transport rests on a whole frame by then)
        let stopped = host_time_ns();
        pb.pause();
        std::thread::sleep(Duration::from_millis(100));
        r.ok("device", json!({"op": "timecode", "mode": "off"}));
        let mut rd = mtc::Reader::new(Some(words));
        let (mut n, mut late, mut far): (usize, f64, usize) = (0, 0.0, 0);
        for (h, b, x) in got.lock().drain(..).filter(|m| m.0 < stopped) {
            rd.push(&b, h as f64 * 1e-9, &mut |t| {
                if !t.located {
                    // the time that is read begins a quarter of a frame after its last piece came
                    let off = t.frame as f64 - (x + 0.25);
                    assert_eq!((t.rate, t.drop), (words, *drop), "{rate}");
                    late = if off.abs() > late.abs() { off } else { late };
                    far += (off.abs() >= 0.5) as usize;
                    n += 1;
                }
            });
        }
        // a time every two frames
        let want = 1.2 * words.fps() / 2.0;
        assert!(n as f64 > want * 0.7, "{rate}: {n} times of {want}");
        // (a Mac that is busy calls this late now and then; what is beside always is seen)
        assert!(late.abs() < 1.0 && far * 10 <= n, "{rate}: {late} frames off, {far} of {n} by half a frame or more");
        worst = worst.max(late.abs());
        println!("{rate}{}: {n} times, at most {late:+.3} frames off", if *drop { " drop frame" } else { "" });
    }
    println!("worst {worst:.3} frames");
}

/// MIDI time code of a device is chased: the transport plays where the code is (offset added) within a frame in 2 s, runs on through 10 frames without
/// code, stops after the freewheel; a full frame while it rests puts the playhead there. The code is read where it comes and is not handed to controls.
#[test]
fn mtc_of_a_device_is_chased() {
    if !midi_there() {
        return;
    }
    let r = rig(&[(FrameRate::new(25, 1), false)]);
    let name = format!("{PREFIX} in {}", std::process::id());
    let v = r.device(&name, |_| {});
    let woken = Arc::new(AtomicU64::new(0));
    let w = woken.clone();
    r.app.control.set_waker(move || _ = w.fetch_add(1, AcqRel));
    let e = r.no("device", json!({"op": "timecode", "mode": "chase", "source": "mtc", "device": "none of that name"}));
    assert!(e.contains("there is no MIDI device 'none of that name'") && e.contains(&name), "{e}");
    r.ok("device", json!({"op": "timecode", "mode": "chase", "source": "mtc", "device": name, "offset": 5}));
    let rate = FrameRate::new(25, 1);
    let first = rate.parse_timecode("01:00:10:00").unwrap().0;
    let pb = &r.app.engine.playback;
    let (t0, start) = (Instant::now(), host_time_ns());
    let (mut at2, mut gone, mut after) = (None, vec![], None);
    let mut q = 0usize;
    while t0.elapsed() < Duration::from_secs(8) {
        let secs = (host_time_ns() - start) as f64 * 1e-9;
        // a quarter frame at the start of each quarter, 10 frames none at 3 s, none after 5 s
        while (q as f64) / 100.0 <= secs {
            let at = q as f64 / 100.0;
            if !(3.0..3.4).contains(&at) && at < 5.0 {
                let k = q as i64;
                let f = (first + k / 4) - (first + k / 4).rem_euclid(2);
                v.send(&mtc::quarter_frame(f, ((first + k / 4).rem_euclid(2) * 4 + k % 4) as u8, rate, false));
            }
            q += 1;
        }
        // where the code is, as the clock of the test says it, against where the playhead is
        let truth = Time::from_secs((first as f64 + secs * 25.0 + 5.0) / 25.0) - Time::SECOND * 3600;
        let off = (pb.position() - truth).secs() * 25.0;
        let state = || r.ok("device", json!({"op": "timecode"}))["chase"]["state"].as_str().unwrap_or("").to_string();
        if (2.0..2.05).contains(&secs) && at2.is_none() {
            at2 = Some((pb.is_playing(), off, state()));
        }
        if (3.1..3.5).contains(&secs) {
            gone.push((pb.is_playing(), off, state()));
        }
        if secs > 6.5 && after.is_none() {
            after = Some((pb.is_playing(), state()));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let (playing, off, state) = at2.unwrap();
    assert!(playing && off.abs() < 1.0 && state == "locked", "at 2 s: {off} frames, {state}");
    assert!(gone.iter().all(|g| g.0 && g.1.abs() < 1.0 && g.2 != "off"), "{gone:?}");
    assert!(gone.iter().any(|g| g.2 == "freewheel"), "{gone:?}");
    assert_eq!(after, Some((false, "off".to_string())));
    println!("at 2 s {off:+.3} frames; without code at most {:+.3}", gone.iter().map(|g| g.1).fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a }));
    // resting: a full frame is a locate (offset added)
    v.send(&mtc::full_frame(rate.parse_timecode("01:00:20:00").unwrap().0, rate, false));
    until("located", 3.0, || ((pb.position() - Time::SECOND * 20).secs() * 25.0 - 5.0).abs() < 0.5);
    assert!(!pb.is_playing());
    // the code never went to the controls
    assert_eq!(woken.load(Acquire), 0, "time code woke the controls");
    // without a freewheel it holds as long as code comes (a time comes every two frames)
    r.ok("device", json!({"op": "timecode", "mode": "chase", "source": "mtc", "device": name, "freewheel": 0}));
    let (start, mut q, mut held) = (host_time_ns(), 0i64, 0);
    while q < 150 {
        while q as f64 / 100.0 <= (host_time_ns() - start) as f64 * 1e-9 {
            let f = first + q / 4;
            v.send(&mtc::quarter_frame(f - f.rem_euclid(2), (f.rem_euclid(2) * 4 + q % 4) as u8, rate, false));
            q += 1;
        }
        held += (r.ok("device", json!({"op": "timecode"}))["chase"]["state"] == "locked") as u32;
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(held > 50, "held {held} times it was asked");
    r.ok("device", json!({"op": "timecode", "mode": "off"}));
    assert!(r.ok("device", json!({"op": "timecode"}))["chase"].is_null());
}

/// LTC on a channel of the input is chased by the command, as the engine chases it; what is wrong is said.
#[test]
fn ltc_is_chased_by_the_command() {
    let r = rig(&[(FrameRate::new(25, 1), false)]);
    let e = r.no("device", json!({"op": "timecode", "mode": "chase", "source": "ltc"}));
    assert!(e.contains("sound devices are not used here"), "{e}");
    let fake = pn_audio::record::Fake::new(2, 48_000.0);
    r.app.engine.voice.set_fake(Some(fake.clone()));
    for (a, want) in [
        (json!({"channel": 3}), "channel 3: the input has channels 1 to 2"),
        (json!({"freewheel": 300}), "freewheel"),
        (json!({"source": "mtc", "channel": 2, "device": "x"}), "channel is of LTC"),
        (json!({"mode": "generate", "source": "ltc"}), "the generator ltc"),
        (json!({"mode": "absolute"}), "chase, generate or off"),
    ] {
        let mut x = json!({"op": "timecode", "mode": "chase"});
        x.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        let e = r.no("device", x);
        assert!(e.contains(want), "{a}: {e}");
    }
    r.app.doors.set(&[]);
    assert!(r.no("device", json!({"op": "timecode", "mode": "chase", "source": "mtc", "device": "x"})).contains("off on this Mac"));
    assert!(r.no("device", json!({"op": "timecode", "mode": "generate", "device": "x"})).contains("off on this Mac"));
    let o = r.ok("device", json!({"op": "timecode", "mode": "chase", "source": "ltc", "channel": 2, "offset": -25}));
    assert_eq!((o["chase"]["source"].as_str(), o["chase"]["state"].as_str()), (Some("ltc"), Some("off")), "{o}");
    let rate = FrameRate::new(25, 1);
    let first = rate.parse_timecode("01:00:10:00").unwrap().0;
    let mut w = pn_audio::ltc::Writer::new(rate, false, 48_000, first);
    let (block, t0, start) = (480usize, Instant::now(), host_time_ns());
    let (mut mono, mut x, mut n) = (vec![0f32; block], vec![0f32; 2 * block], 0usize);
    let pb = &r.app.engine.playback;
    let mut at2 = None;
    while t0.elapsed() < Duration::from_millis(2600) {
        let due = start + (n as f64 * 1e9 / 48_000.0) as u64;
        if host_time_ns() < due {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        w.fill(&mut mono);
        for (k, v) in mono.iter().enumerate() {
            x[2 * k + 1] = *v;
        }
        fake.push(&x, due);
        n += block;
        let secs = n as f64 / 48_000.0;
        let truth = Time::from_secs((first as f64 + secs * 25.0 - 25.0) / 25.0) - Time::SECOND * 3600;
        if secs >= 2.0 && at2.is_none() {
            let o = r.ok("device", json!({"op": "timecode"}));
            at2 = Some((pb.is_playing(), (pb.position() - truth).secs() * 25.0, o));
        }
    }
    let (playing, off, o) = at2.unwrap();
    assert!(playing && off.abs() < 1.0 && o["chase"]["state"] == "locked", "at 2 s {off} frames: {o}");
    assert!(o["chase"]["timecode"].as_str().is_some_and(|t| t.starts_with("01:00:")), "{o}");
    r.ok("device", json!({"op": "timecode", "mode": "off"}));
    assert!(!fake.heard(), "the input is let go");
    println!("LTC by the command: {off:+.3} frames at 2 s");
}

const SR: u32 = 48_000;
/// A sound of `secs` at a constant level.
fn wav(dir: &std::path::Path, name: &str, level: f32, secs: f64) -> std::path::PathBuf {
    let n = (secs * SR as f64) as usize;
    let x: Vec<f32> = (0..2 * n).map(|_| level).collect();
    let p = dir.join(format!("{name}.wav"));
    pn_audio::offline::write_wav(&p, SR, 2, 24, &x).unwrap();
    p
}
fn clips(r: &Rig) -> Vec<(String, Arc<Clip>)> {
    let q = r.app.project().active().unwrap().clone();
    q.audio.iter().flat_map(|t| t.clips.iter().map(|c| (q.track_label(t.id), c.clone()))).collect()
}

/// Keys of a device play sounds of the pool; while the timeline plays what is played is laid where it was heard (within a frame of where the key came),
/// as loud as struck; a sound of a choke group ends where the next of its group begins, one that sounds at once goes under it; one undo step a pass.
/// Keys never reach the controls.
#[test]
fn keys_play_sounds_and_are_laid_in_time() {
    if !midi_there() {
        return;
    }
    let r = rig(&[(FrameRate::new(25, 1), false)]);
    let dir = std::env::temp_dir().join(format!("pounce-b-midi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ids: Vec<String> = [("step", 0.5), ("scuff", 0.25), ("door", 0.1)]
        .iter()
        .map(|(n, l)| r.ok("media_import", json!({"paths": [wav(&dir, n, *l, 0.3)]}))["imported"][0]["id"].as_str().unwrap().to_string())
        .collect();
    assert!(r.no("audio_record", json!({"op": "foley", "on": true, "track": "A1"})).contains("no sound has a key"));
    r.ok("audio_record", json!({"op": "pad", "media": ids[0], "note": 36, "group": 1}));
    r.ok("audio_record", json!({"op": "pad", "media": ids[1], "note": 38, "group": 1}));
    let o = r.ok("audio_record", json!({"op": "pad", "media": ids[2], "note": 40}));
    assert_eq!(o["pads"].as_array().unwrap().iter().map(|p| (p["note"].as_u64().unwrap(), p["group"].as_u64().unwrap())).collect::<Vec<_>>(), [(36, 1), (38, 1), (40, 0)], "{o}");
    let name = format!("{PREFIX} keys {}", std::process::id());
    let v = r.device(&name, |_| {});
    let woken = Arc::new(AtomicU64::new(0));
    let w = woken.clone();
    r.app.control.set_waker(move || _ = w.fetch_add(1, AcqRel));
    r.ok("audio_record", json!({"op": "foley", "on": true, "track": "A1", "device": name}));
    let pb = &r.app.engine.playback;
    // resting: heard, not laid
    v.send(&[0x90, 36, 100]);
    until("struck", 3.0, || r.app.engine.foley.status().played == 1);
    until("it sounds in the output", 3.0, || r.app.engine.foley.status().heard == 1);
    pb.seek(Time::SECOND * 2, false);
    pb.play(1.0);
    std::thread::sleep(Duration::from_millis(300));
    // where the transport was when each key went
    let mut sent = vec![];
    for (key, vel, wait) in [(36u8, 127u8, 100u64), (38, 64, 50), (40, 100, 400), (36, 90, 50), (41, 100, 50)] {
        let before = pb.position();
        v.send(&[0x90, key, vel, 0x80, key, 0]);
        sent.push((key, vel, before));
        std::thread::sleep(Duration::from_millis(wait));
    }
    until("all came", 3.0, || r.app.engine.foley.status().played + r.app.engine.foley.status().silent == 6);
    until("every key with a sound was heard", 3.0, || r.app.engine.foley.status().heard == 5);
    pb.pause();
    until("the pass is laid", 3.0, || !r.app.engine.foley.status().laid.is_empty());
    let all = clips(&r);
    assert_eq!(all.len(), 4, "a key without a sound lays nothing: {all:?}");
    let ca = schemas::clip_audio();
    let mut worst = 0.0f64;
    for (key, vel, before) in sent.iter().filter(|s| s.0 != 41) {
        let media = ids[match key {
            36 => 0,
            38 => 1,
            _ => 2,
        }]
        .trim_start_matches("media:")
        .parse::<Id>()
        .unwrap();
        let (track, c) = all.iter().find(|(_, c)| c.media == media && c.start >= *before && c.start < *before + Time::from_secs(0.2)).unwrap_or_else(|| panic!("key {key}: {all:?}"));
        let late = (c.start - *before).secs() * 25.0;
        worst = worst.max(late);
        assert!(late < 1.0, "key {key} laid {late} frames after it came");
        let vol = c.audio.float(ca, "volume", Time::ZERO);
        assert!((vol - 20.0 * (*vel as f32 / 127.0).log10()).abs() < 0.01, "key {key}: {vol} dB");
        // 40 sounds while 38 does: under it
        assert_eq!(track, if *key == 40 { "A2" } else { "A1" }, "key {key}");
    }
    // 36 is ended by 38 where it begins, with a fade; 38 sounds out (the next 36 comes after it)
    let mut ones: Vec<&Arc<Clip>> = all.iter().filter(|x| x.0 == "A1").map(|x| &x.1).collect();
    ones.sort_by_key(|c| c.start);
    assert_eq!(ones[0].end(), ones[1].start, "choked where the next of its group begins");
    assert_eq!(ones[0].fade_out, Time::from_secs(0.005));
    assert!((ones[1].dur.secs() - 0.3).abs() < 1e-6 && ones[1].fade_out == Time::ZERO, "{:?}", ones[1]);
    // one step
    let labels: Vec<String> = r.app.engine.doc.history().iter().map(|e| e.label.clone()).collect();
    assert_eq!(labels.iter().filter(|l| *l == "Foley").count(), 1, "{labels:?}");
    r.ok("history", json!({"op": "undo"}));
    assert!(clips(&r).is_empty());
    let s = r.ok("audio_record", json!({"op": "foley", "on": false}));
    assert_eq!((s["on"].as_bool(), s["keys_without_sound"].as_u64()), (Some(false), Some(1)), "{s}");
    assert_eq!(woken.load(Acquire), 0, "keys woke the controls");
    println!("keys laid at most {worst:.3} frames after they came");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An agent strikes keys as a device does; a key goes to the sound that was given it last, one step each; what is wrong is said.
#[test]
fn an_agent_strikes_keys() {
    let r = rig(&[(FrameRate::new(25, 1), false)]);
    let dir = std::env::temp_dir().join(format!("pounce-b-midi-a-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a = r.ok("media_import", json!({"paths": [wav(&dir, "a", 0.5, 0.2)]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let b = r.ok("media_import", json!({"paths": [wav(&dir, "b", 0.5, 0.2)]}))["imported"][0]["id"].as_str().unwrap().to_string();
    assert!(r.no("audio_record", json!({"op": "hit", "note": 36})).contains("the sampler is off"));
    assert!(r.no("audio_record", json!({"op": "pad", "media": a})).contains("note is required"));
    assert!(r.no("audio_record", json!({"op": "pad", "media": a, "note": 128})).contains("127"));
    r.ok("audio_record", json!({"op": "pad", "media": a, "note": 36}));
    r.ok("audio_record", json!({"op": "pad", "media": b, "note": 36}));
    let p = r.ok("audio_record", json!({"op": "pads"}));
    assert_eq!(p["pads"].as_array().unwrap().len(), 1, "one sound a key: {p}");
    assert_eq!(p["pads"][0]["media"], json!(b));
    r.ok("history", json!({"op": "undo"}));
    assert_eq!(r.ok("audio_record", json!({"op": "pads"}))["pads"][0]["media"], json!(a));
    // no track armed, none named
    assert!(r.no("audio_record", json!({"op": "foley", "on": true})).contains("track is required"));
    r.ok("audio_record", json!({"op": "arm", "tracks": ["A1"]}));
    let o = r.ok("audio_record", json!({"op": "foley", "on": true}));
    assert_eq!(o["track"], "A1");
    // a key given while it is on plays at once (resting: heard, not laid)
    r.ok("audio_record", json!({"op": "pad", "media": b, "note": 37}));
    until("the new key plays", 2.0, || r.call("audio_record", json!({"op": "hit", "note": 37})).is_ok());
    let pb = &r.app.engine.playback;
    pb.seek(Time::SECOND, false);
    pb.play(1.0);
    std::thread::sleep(Duration::from_millis(200));
    let before = pb.position();
    let h = r.ok("audio_record", json!({"op": "hit", "note": 36, "velocity": 127}));
    assert!(r.no("audio_record", json!({"op": "hit", "note": 38})).contains("key 38 plays no sound"));
    assert_eq!(h["laid_when_it_stops"], true);
    pb.pause();
    let s = r.ok("audio_record", json!({"op": "foley", "on": false}));
    let c = clips(&r);
    assert_eq!(c.len(), 1, "{s}");
    assert!(c[0].1.start >= before && c[0].1.start - before < Time::from_secs(0.04), "{:?} {before:?}", c[0].1.start);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Timelines of 50 and 60 frames (the code says pairs): the transport holds within a frame after two seconds, and plays: it is not sent to its place over and over.
#[test]
fn ltc_is_chased_at_high_rates() {
    let mut said = vec![];
    for (rate, drop) in [(FrameRate::new(50, 1), false), (FrameRate::new(60000, 1001), true), (FrameRate::new(60, 1), false)] {
        let r = rig(&[(rate, drop)]);
        let fake = pn_audio::record::Fake::new(1, 48_000.0);
        r.app.engine.voice.set_fake(Some(fake.clone()));
        r.ok("device", json!({"op": "timecode", "mode": "chase", "source": "ltc"}));
        let words = pn_audio::ltc::halved(rate);
        let first = words.parse_timecode(if drop { "01:00:10;00" } else { "01:00:10:00" }).unwrap().0;
        let mut w = pn_audio::ltc::Writer::new(words, drop, 48_000, first);
        let (t0, start, mut n, mut x) = (Instant::now(), host_time_ns(), 0usize, vec![0f32; 480]);
        let pb = r.app.engine.playback.clone();
        let mut seen = vec![];
        while t0.elapsed() < Duration::from_millis(3000) {
            let due = start + (n as f64 * 1e9 / 48_000.0) as u64;
            if host_time_ns() < due {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            w.fill(&mut x);
            fake.push(&x, due);
            n += 480;
            if n % 9600 == 0 && n >= 96_000 {
                // where the code is now, by the clock that it is fed by
                let secs = (host_time_ns() - start) as f64 * 1e-9;
                let truth = first as f64 / words.fps() + secs - words.from_frame(words.parse_timecode(if drop { "01:00:00;00" } else { "01:00:00:00" }).unwrap().0).secs();
                let o = r.ok("device", json!({"op": "timecode"}));
                seen.push((((pb.position().secs() - truth) * rate.fps() * 100.0).round() / 100.0, o["chase"]["located"].as_u64().unwrap_or(0)));
            }
        }
        r.ok("device", json!({"op": "timecode", "mode": "off"}));
        said.push(format!("{rate}: (frames beside the code, times it was sent there) from 2 s on {seen:?}"));
    }
    println!("{}", said.join("\n"));
    let ok = said.iter().all(|s| {
        let v: Vec<f64> = s.split(" on ").nth(1).unwrap().split(['(', ')', '[', ']', ',']).filter_map(|x| x.trim().parse().ok()).collect();
        v.chunks(2).all(|p| p[0].abs() < 1.0) && v.chunks(2).last().unwrap()[1] < 6.0
    });
    assert!(ok, "{said:#?}");
}
