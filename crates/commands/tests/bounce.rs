//! aud-bounce: clips, tracks, buses or the mix become a file, in place or on a track of its own, and what is heard is what was heard: before, after and
//! outside of it, whatever goes on on the way. Nothing is written over, nothing is left behind by what did not come about.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

const SR: u32 = 48000;
const SECS: f64 = 8.0;
struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn noise(seed: u32, secs: f64, level: f32) -> Vec<f32> {
    let mut s = seed;
    (0..(secs * SR as f64) as usize * 2)
        .map(|i| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let t = (i / 2) as f32 / SR as f32;
            ((s >> 8) as f32 / (1 << 23) as f32 - 1.0) * level * (0.2 + 0.8 * (t * 5.0).sin().abs())
        })
        .collect()
}
/// A1: voice, two clips (1..3 and 4..6); A2: music, all along; A3: something else, on a bus of its own with an equaliser; B1 is that bus.
fn kit(name: &str) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-bounce-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    for (id, seed, level) in [(7, 11, 0.5), (8, 12, 0.3), (9, 13, 0.3)] {
        let f = d.join(format!("in{id}.wav"));
        pn_audio::offline::write_wav(&f, SR, 2, 32, &noise(seed, 12.0, level)).unwrap();
        let dur = Time::SECOND * 12;
        let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR, layout: "stereo".into(), duration: dur, ..Default::default() }];
        p.add_media(MediaItem { id, name: format!("in{id}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
    }
    let c = |id: Id, media: Id, at: f64, dur: f64, from: f64| Arc::new(Clip { id, name: format!("c{id}"), media, start: Time::from_secs(at), dur: Time::from_secs(dur), src_in: Time::from_secs(from), ..Default::default() });
    let t = |id: Id, clips: Vec<ClipRef>| Arc::new(Track { id, kind: TrackKind::Audio, clips, ..Default::default() });
    let mut q = Sequence {
        name: "T".into(),
        rate: FrameRate::new(25, 1),
        audio: vec![t(20, vec![c(120, 7, 1.0, 2.0, 0.5), c(121, 7, 4.0, 2.0, 3.0)]), t(21, vec![c(122, 8, 0.0, SECS, 0.0)]), t(22, vec![c(123, 9, 0.5, 7.0, 1.0)])],
        buses: vec![Arc::new(Bus { id: 60, name: "Sub".into(), ..Default::default() }), Arc::new(Bus { id: 61, name: "Verb".into(), ..Default::default() })],
        ..Default::default()
    };
    Arc::make_mut(&mut q.audio[2]).feed.out = 60;
    p.active_sequence = p.add_sequence(q);
    p.path = d.join("test.pounce").to_string_lossy().into_owned();
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), d }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    #[track_caller]
    fn bounce(&self, mut v: Value) -> Value {
        v["op"] = json!("bounce");
        self.run("audio_process", v)
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    /// The mix, from the beginning to the end of the programme.
    fn mix(&self) -> Vec<f32> {
        self.heard(SECS)
    }
    fn heard(&self, secs: f64) -> Vec<f32> {
        let p = self.app.project();
        let q = p.active().unwrap().clone();
        let mut x = vec![0f32; (secs * SR as f64) as usize * 2];
        pn_audio::OfflineMix::new(&p, &q, SR, self.app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
        x
    }
    fn files(&self) -> Vec<PathBuf> {
        let mut v = vec![];
        let mut dirs = vec![self.d.clone()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                if e.path().is_dir() { dirs.push(e.path()) } else { v.push(e.path()) }
            }
        }
        v.sort();
        v
    }
}
/// The difference against what it was, dB, and where it is worst (seconds).
fn null(a: &[f32], b: &[f32]) -> (f64, f64) {
    let e = |x: &[f32]| x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
    let d: Vec<f32> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    let worst = (0..d.len()).max_by(|x, y| d[*x].abs().total_cmp(&d[*y].abs())).unwrap_or(0);
    (10.0 * ((e(&d) + 1e-30) / (e(a) + 1e-30)).log10(), worst as f64 / 2.0 / SR as f64)
}
#[track_caller]
fn same(a: &[f32], b: &[f32], what: &str) {
    let (d, at) = null(a, b);
    assert!(d < -90.0, "{what}: {d:.1} dB, worst at {at:.3} s");
}
/// In place: effects, volume and its keys, pan, fades, speed, direction, channels, what rings on behind the clip. One step, undone in one.
#[test]
fn a_clip_is_bounced_in_place() {
    type Do = fn(&Kit);
    let set = |k: &Kit, v: Value| drop(k.run("param_set", json!({"target": "clip:120", "values": v})));
    let cases: Vec<(&str, Do)> = vec![
        ("plain", |_| {}),
        ("effects", |k| {
            k.run("fx", json!({"op": "add", "target": "clip:120", "type": "compressor", "values": {"threshold": -30}}));
            k.run("fx", json!({"op": "add", "target": "clip:120", "type": "eq", "values": {"eq2_type": "bell", "eq2_gain": 6}}));
        }),
        ("an effect that looks ahead", |k| drop(k.run("fx", json!({"op": "add", "target": "clip:120", "type": "limiter", "values": {"lookahead": 8, "ceiling": -18}})))),
        ("one that rings on", |k| drop(k.run("fx", json!({"op": "add", "target": "clip:120", "type": "reverb", "values": {"mix": 50, "decay": 2.0}})))),
        ("volume with keys", |k| {
            for (t, v) in [(1.0, -20), (2.0, 3), (2.9, -8)] {
                k.run("keyframe", json!({"op": "add", "target": "clip:120", "param": "volume", "at": t, "value": v}));
            }
        }),
        ("a pitch", |k| drop(k.run("param_set", json!({"target": "clip:120", "values": {"pitch": -5}})))),
        ("a speed", |k| drop(k.app.engine.doc.edit("s", "", |p| { let s = p.active_sequence; p.clip_mut(s, 120)?.speed = 1.4; Ok(()) }).unwrap())),
        ("backwards", |k| drop(k.app.engine.doc.edit("s", "", |p| { let s = p.active_sequence; p.clip_mut(s, 120)?.reverse = true; Ok(()) }).unwrap())),
    ];
    for (what, f) in cases {
        let k = kit("place");
        set(&k, json!({"volume": -4, "pan": 25, "fade_in": "8f", "fade_out": "13f"}));
        k.run("param_set", json!({"target": "track:A1", "values": {"eq_on": true, "eq2_gain": 4, "volume": -2, "pan": -30}}));
        f(&k);
        let (before, p) = (k.heard(SECS + 4.0), k.app.project());
        let steps = k.app.engine.doc.position().0;
        let o = k.bounce(json!({"clips": ["clip:120"]}));
        assert_eq!(k.app.engine.doc.position().0, steps + 1, "{what}: one step");
        same(&before, &k.heard(SECS + 4.0), what);
        let c = k.seq().clip(120).unwrap().clone();
        assert!((c.start, c.dur) == (Time::from_secs(1.0), Time::from_secs(2.0)) && c.afx.is_empty() && c.speed == 1.0, "{what}: {o}");
        assert!(p.media.keys().all(|m| k.app.project().media.contains_key(m)), "what it was made of stays");
        k.app.engine.doc.undo();
        assert!(k.seq() == *p.active().unwrap(), "{what}: undone");
    }
}
/// A track: its strip, its effects, what it ducks under and listens to, its group; and where it goes: the bus it feeds, its sends.
#[test]
fn a_track_goes_where_it_went() {
    type Do = fn(&Kit);
    let cases: Vec<(&str, &str, Do)> = vec![
        ("plain", "A1", |_| {}),
        ("a strip", "A1", |k| drop(k.run("param_set", json!({"target": "track:A1", "values": {"eq_on": true, "eq2_gain": 5, "comp_on": true, "comp_threshold": -30, "volume": -3, "pan": 40, "width": 60, "delay": 20}})))),
        ("effects that ring on", "A1", |k| drop(k.run("fx", json!({"op": "add", "target": "track:A1", "type": "reverb", "values": {"mix": 40, "decay": 2.0}})))),
        ("ducking", "A2", |k| drop(k.run("param_set", json!({"target": "track:A2", "values": {"duck_on": true, "duck_source": "A1", "duck_amount": 12}})))),
        ("a key", "A2", |k| drop(k.run("param_set", json!({"target": "track:A2", "values": {"comp_on": true, "comp_key": "A1", "comp_threshold": -40, "comp_ratio": 8}})))),
        ("a bus with a strip", "A3", |k| drop(k.run("param_set", json!({"target": "bus:Sub", "values": {"eq_on": true, "eq3_gain": -9, "volume": -5, "comp_on": true, "comp_threshold": -30}})))),
        ("a send", "A1", |k| {
            k.run("audio_bus", json!({"op": "send", "source": "track:A1", "to": "bus:Verb", "level": -6}));
            k.run("fx", json!({"op": "add", "target": "bus:Verb", "type": "delay", "values": {"mix": 100, "time": 250}}));
        }),
        ("a main output with everything", "A1", |k| drop(k.run("param_set", json!({"target": "master", "values": {"volume": -4, "lim_on": true, "lim_ceiling": -12, "eq_on": true, "eq2_gain": 3}})))),
        ("fader keys", "A1", |k| {
            for (t, v) in [(1.0, -20), (2.0, 3), (5.5, -8)] {
                k.run("keyframe", json!({"op": "add", "target": "track:A1", "param": "volume", "at": t, "value": v}));
            }
        }),
        ("somebody ducks under it", "A1", |k| {
            k.run("param_set", json!({"target": "track:A1", "values": {"volume": -3}}));
            k.run("param_set", json!({"target": "track:A2", "values": {"duck_on": true, "duck_source": "A1", "duck_amount": 15}}));
        }),
        ("it opens a gate", "A1", |k| drop(k.run("param_set", json!({"target": "bus:Sub", "values": {"gate_on": true, "gate_key": "A1", "gate_threshold": -30, "gate_range": 40}})))),
        ("muted", "A1", |k| drop(k.run("track", json!({"op": "set", "track": "A1", "values": {"muted": true}})))),
        ("only its sends", "A1", |k| {
            k.run("audio_bus", json!({"op": "send", "source": "track:A1", "to": "bus:Verb", "level": -6}));
            k.run("audio_bus", json!({"op": "route", "sources": ["track:A1"], "to": "none"}));
        }),
        ("a group", "A1", |k| {
            k.run("audio_bus", json!({"op": "group", "sources": ["track:A1", "track:A2"], "name": "G"}));
            let g = k.seq().vcas[0].id;
            k.run("param_set", json!({"target": format!("group:{g}"), "values": {"volume": -7}}));
        }),
        ("heard alone", "A1", |k| drop(k.run("track", json!({"op": "set", "track": "A1", "values": {"solo": true}})))),
    ];
    for (what, track, f) in cases {
        let k = kit("track");
        f(&k);
        let (before, was) = (k.mix(), k.seq());
        let o = k.bounce(json!({"target": format!("track:{track}"), "from": 0, "to": SECS}));
        same(&before, &k.mix(), &format!("{what}: {o}"));
        let q = k.seq();
        assert_eq!((q.audio.len(), o["track"].as_str(), o["muted"].as_str()), (4, Some("A4"), Some(format!("track:{track}").as_str())), "{what}: {o}");
        let told = o["warnings"].to_string();
        assert_eq!(told.contains("listen to track:A4 now"), ["somebody ducks under it", "it opens a gate"].contains(&what), "{what}: {told}");
        k.app.engine.doc.undo();
        assert!(k.seq() == was, "{what}: undone");
    }
    // a send before the fader is none any more, and that is said
    let k = kit("pre");
    k.run("audio_bus", json!({"op": "send", "source": "track:A1", "to": "bus:Verb", "level": -6, "pre": true}));
    let o = k.bounce(json!({"target": "track:A1", "from": 0, "to": SECS}));
    assert!(o["warnings"].to_string().contains("a send before its fader"), "{o}");
}
/// A bus, through another one, in a group, with what it is sent.
#[test]
fn a_bus_goes_where_it_went() {
    let k = kit("bus");
    k.run("audio_bus", json!({"op": "route", "sources": ["bus:Sub"], "to": "bus:Verb"}));
    k.run("param_set", json!({"target": "bus:Verb", "values": {"volume": -6, "eq_on": true, "eq3_gain": 7}}));
    k.run("fx", json!({"op": "add", "target": "bus:Sub", "type": "limiter", "values": {"lookahead": 5, "ceiling": -20}}));
    k.run("audio_bus", json!({"op": "send", "source": "track:A1", "to": "bus:Sub", "level": -3}));
    let (before, was) = (k.mix(), k.seq());
    let o = k.bounce(json!({"target": "bus:Sub", "from": 0, "to": SECS}));
    same(&before, &k.mix(), &format!("{o}"));
    assert_eq!(o["muted"], "bus:B1", "{o}");
    k.app.engine.doc.undo();
    assert!(k.seq() == was);
    // the mix stands beside what it was made of and is not heard twice
    k.run("param_set", json!({"target": "master", "values": {"volume": -4, "lim_on": true, "lim_ceiling": -12}}));
    let before = k.mix();
    let o = k.bounce(json!({"target": "master", "from": 0, "to": SECS}));
    same(&before, &k.mix(), "the mix");
    // alone it is the mix
    k.app.engine.doc.edit("alone", "", |p| {
        let s = p.active_sequence;
        let q = p.seq_mut(s)?;
        q.master = Default::default();
        for t in &mut q.audio { let t = Arc::make_mut(t); t.muted = !t.muted }
        Ok(())
    }).unwrap();
    let n = (SECS * SR as f64) as usize * 2;
    same(&before[..n], &k.mix()[..n], &format!("{o}"));
}
/// A part of it: inside it is what it was, and what is outside, which the muted original does not play any more, is said.
#[test]
fn a_part_says_what_it_leaves_out() {
    let k = kit("part");
    let before = k.mix();
    let o = k.bounce(json!({"target": "track:A1", "from": 4, "to": 6}));
    let (a, b) = (4 * SR as usize * 2, 6 * SR as usize * 2);
    same(&before[a..b], &k.mix()[a..b], "inside");
    let w = o["warnings"].to_string();
    assert!(w.contains("outside of it track:A1 is not heard any more"), "{o}");
    k.app.engine.doc.undo();
    // what lies wholly inside leaves nothing out
    let o = k.bounce(json!({"target": "track:A1", "from": 1, "to": 6}));
    assert!(o["warnings"].is_null(), "{o}");
    same(&before, &k.mix(), "all of it");
}
/// The file: its own name every time, 32 bit float at the rate of the timeline, as long as it should be, in the bin for it; what was there stays.
#[test]
fn the_file_is_new_and_whole() {
    let k = kit("file");
    k.run("project_settings", json!({"op": "set", "values": {"timeline_sample_rate": 96000}}));
    let (a, b) = (k.bounce(json!({"clips": ["clip:120"]})), k.bounce(json!({"clips": ["clip:120"]})));
    let path = |o: &Value| PathBuf::from(o["bounced"][0]["path"].as_str().unwrap());
    assert!(path(&a) != path(&b) && path(&a).exists() && path(&b).exists(), "{a} {b}");
    let o = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=codec_name,sample_rate,channels,duration_ts", "-of", "csv=p=0"]).arg(path(&a)).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "pcm_f32le,96000,2,192000");
    let p = k.app.project();
    let id: Id = a["bounced"][0]["media"].as_str().unwrap()[6..].parse().unwrap();
    let m = p.media.get(&id).unwrap();
    assert!(p.bins.iter().any(|b| b.id == m.bin && b.name == "Bounces"));
    assert_eq!(p.bins.iter().filter(|b| b.name == "Bounces").count(), 1);
}
/// What cannot be done says why and writes nothing; what is cancelled on the way leaves nothing; a rehearsal does nothing and says so.
#[test]
fn what_does_not_come_about_leaves_nothing() {
    let k = kit("not");
    let (files, p) = (k.files(), k.app.project());
    let no = |v: Value, why: &str| {
        let mut v = v;
        v["op"] = json!("bounce");
        let e = k.call("audio_process", v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
        assert_eq!(k.files(), files, "{v}");
    };
    no(json!({"clips": ["clip:999"]}), "999");
    no(json!({"target": "track:A9"}), "A9");
    no(json!({"target": "track:A1", "from": 3, "to": 3}), "empty");
    let told = k.call("audio_process", json!({"op": "bounce", "clips": ["clip:120"], "dry_run": true})).unwrap();
    assert!(told["done"] == false && told["would"].is_string() && k.files() == files, "{told}");
    no(json!({"clips": ["clip:120"], "target": "track:A1"}), "clips or target");
    no(json!({"clips": ["clip:120"], "from": 1}), "from and to");
    assert!(k.app.project() == p);
    // cancelled after the first of two
    let n = AtomicU32::new(0);
    let cancelled = || n.fetch_add(1, SeqCst) > 6;
    let c = Ctx { actor: "agent:test", cancelled: &cancelled, ..Ctx::none() };
    let e = k.app.call(&c, "audio_process", json!({"op": "bounce", "clips": ["clip:120", "clip:121", "clip:122"]})).err().map(|e| format!("{e:#}")).expect("cancelled");
    assert!(e.contains("cancelled"), "{e}");
    assert!(k.app.project() == p && k.files() == files, "{:?}", k.files());
    // locked; offline
    k.run("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    no(json!({"clips": ["clip:122", "clip:120"]}), "locked");
    k.run("track", json!({"op": "set", "track": "A1", "values": {"locked": false}}));
    // (one that nobody has heard yet)
    std::fs::rename(k.d.join("in9.wav"), k.d.join("elsewhere.wav")).unwrap();
    let files = k.files();
    let e = k.call("audio_process", json!({"op": "bounce", "clips": ["clip:123"]})).unwrap_err();
    assert!(e.contains("in9.wav"), "{e}");
    assert_eq!(k.files(), files);
}
