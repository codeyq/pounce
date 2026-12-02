//! out-audio-only as commands take it: the kind of file is that of the path, the codec one that it holds, one track or bus by its name; what cannot
//! be is refused before anything is written, a rehearsal says what the call does, what is there is not replaced unasked.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn kit(name: &str) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-sound-cmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    for (id, hz) in [(7, 440.0), (8, 1000.0)] {
        let f = d.join(format!("in{id}.wav"));
        let x: Vec<f32> = (0..96000).flat_map(|i| [((i as f64 * hz * std::f64::consts::TAU / 48000.0).sin() * 0.25) as f32; 2]).collect();
        pn_audio::offline::write_wav(&f, 48000, 2, 24, &x).unwrap();
        let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, layout: "stereo".into(), duration: Time::SECOND * 2, ..Default::default() }];
        p.add_media(MediaItem { id, name: format!("in{id}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: Time::SECOND * 2, audio, ..Default::default() }, ..Default::default() });
    }
    let t = |id: Id, name: &str, media: Id| Arc::new(Track { id, name: name.into(), kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: id + 100, media, dur: Time::SECOND * 2, ..Default::default() })], ..Default::default() });
    let mut q = Sequence { name: "T".into(), rate: FrameRate::new(25, 1), audio: vec![t(20, "Voice", 7), t(21, "Music", 8)], buses: vec![Arc::new(Bus { id: 60, name: "Band".into(), ..Default::default() })], ..Default::default() };
    Arc::make_mut(&mut q.audio[1]).feed.out = 60;
    p.active_sequence = p.add_sequence(q);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), d }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn path(&self, n: &str) -> PathBuf {
        self.d.join(n)
    }
    #[track_caller]
    fn add(&self, file: &str, settings: Value) -> (Value, Value) {
        let o = self.ok("render", json!({"op": "add", "path": self.path(file), "settings": settings}));
        let w = self.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        assert_eq!(w["state"], "done", "{file}: {w}");
        (o, w)
    }
    /// Level of a tone in a file, dB of its amplitude.
    fn tone(&self, file: &str, hz: f64) -> f64 {
        let a = pn_media::open_audio(&self.path(file), 0, 48000).unwrap();
        a.wait_ready(a.frames()).unwrap();
        let ch = a.channels() as usize;
        let mut x = vec![0f32; 48000 * ch];
        a.read(24000, &mut x);
        let (mut s, mut c) = (0.0, 0.0);
        for (i, f) in x.chunks_exact(ch).enumerate() {
            let w = std::f64::consts::TAU * hz * (i as f64 + 24000.0) / 48000.0;
            s += f[0] as f64 * w.sin();
            c += f[0] as f64 * w.cos();
        }
        20.0 * (2.0 * (s * s + c * c).sqrt() / 48000.0).max(1e-9).log10()
    }
}
const HERE: f64 = -12.04;
#[test]
fn the_file_is_what_its_path_says() {
    let k = kit("path");
    for (file, words, ext) in [("a.wav", "WAV · PCM 24 bit · 48 kHz", "wav"), ("a.aiff", "AIFF · PCM 24 bit · 48 kHz", "aiff"), ("a.aif", "AIFF · PCM 24 bit", "aif"), ("a.m4a", "M4A · AAC 320 kb/s · 48 kHz", "m4a"), ("a.flac", "FLAC · 24 bit · 48 kHz", "flac"), ("a.mp3", "MP3 · 320 kb/s · 48 kHz", "mp3")] {
        let r = k.call("render", json!({"op": "add", "path": k.path(file), "settings": {"kind": "audio_only"}}));
        // (a name that would become another one is refused, not changed)
        if ext == "aif" {
            assert!(r.as_ref().is_err_and(|e| e.contains("the extension would be .aiff")), "{r:?}");
            continue;
        }
        let o = r.unwrap_or_else(|e| panic!("{file}: {e}"));
        let w = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        assert!(w["state"] == "done" && w["summary"].as_str().is_some_and(|s| s.contains(words)), "{file}: {w}");
        assert!((k.tone(file, 440.0) - HERE).abs() < 0.1 && (k.tone(file, 1000.0) - HERE).abs() < 0.1, "{file}: {} {}", k.tone(file, 440.0), k.tone(file, 1000.0));
    }
    // what was said stays, or is refused with what would do
    let (_, w) = k.add("b.m4a", json!({"kind": "audio_only", "audio": "alac"}));
    assert!(w["summary"].as_str().unwrap().contains("Apple Lossless"), "{w}");
    for (file, s, why) in [
        ("c.flac", json!({"kind": "audio_only", "audio": "pcm32f"}), "16 or 24 bit"),
        ("c.wav", json!({"kind": "audio_only", "audio": "aac"}), "WAV files hold PCM"),
        ("c.wav", json!({"kind": "audio_only", "audio_file": "flac"}), "FLAC files need a .flac file"),
        ("c.ogg", json!({"kind": "audio_only"}), "need a .wav file"),
        ("c.m4a", json!({"kind": "audio_only", "audio": "aac", "sample_rate": 96000}), "96000"),
        ("c.mov", json!({"codec": "hevc", "audio_file": "flac"}), "kind is audio_only"),
        ("c.flac", json!({"kind": "audio_only", "audio_file": "ogg"}), "ogg"),
        ("c.mov", json!({"codec": "hevc", "audio_of": "A1"}), "audio only"),
    ] {
        for op in ["add", "validate"] {
            let e = k.call("render", json!({"op": op, "path": k.path(file), "settings": s.clone()})).err().unwrap_or_else(|| panic!("{op} {file} {s} was taken"));
            assert!(e.contains(why), "{op} {file} {s}: {e}");
        }
        assert!(!k.path(file).exists());
    }
    for (more, why) in [(json!({"sample_rate": 96000}), "44100, 48000, 32000"), (json!({"audio_bitrate_kbps": 300}), "224, 256, 320")] {
        let mut v = json!({"kind": "audio_only"});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let e = k.call("render", json!({"op": "add", "path": k.path("c.mp3"), "settings": v})).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    // a job: what is asked for by name is held by the file, or is refused; the kind of file and the codec go together
    let no = |v: Value, why: &str| {
        for (tool, a) in [("param_set", json!({"target": "job:0", "values": v})), ("render", json!({"op": "set", "job": "job:0", "values": v}))] {
            let e = k.call(tool, a).err().unwrap_or_else(|| panic!("{tool} {v} was taken"));
            assert!(e.contains(why), "{tool} {v}: {e}");
        }
    };
    let set = |v: Value| k.ok("param_set", json!({"target": "job:0", "values": v}));
    no(json!({"kind": "audio_only", "audio": "aac"}), "WAV files hold PCM");
    set(json!({"kind": "audio_only"}));
    no(json!({"audio": "aac"}), "audio_file and audio go together");
    no(json!({"audio_file": "flac", "audio": "pcm32f"}), "16 or 24 bit");
    no(json!({"audio_file": "m4a", "audio": "pcm16"}), "AAC or Apple Lossless");
    set(json!({"audio_file": "m4a", "audio": "aac"}));
    set(json!({"audio_file": "flac", "audio": "pcm16"}));
    set(json!({"kind": "movie", "audio": "aac"}));
    // a preset of one's own from before, which says nothing of the kind of file, is a WAV of 24 bit
    let w = k.ok("render", json!({"op": "add", "path": k.path("e.wav"), "preset": "wav", "settings": {"audio_bitrate_kbps": 192}}));
    let w = k.ok("job", json!({"op": "wait", "job": w["job"], "timeout": 25}));
    assert!(w["state"] == "done" && w["summary"].as_str().unwrap().contains("24"), "{w}");
    // a bit rate where there is none is said
    let o = k.ok("render", json!({"op": "add", "path": k.path("d.flac"), "settings": {"kind": "audio_only", "audio_bitrate_kbps": 128}, "start": false}));
    assert!(o.to_string().contains("audio_bitrate_kbps has no effect"), "{o}");
}
#[test]
fn one_track_or_bus_by_its_name() {
    let k = kit("of");
    for (of, kept, shown, voice, music) in [("A1", "track:20", "A1", true, false), ("Voice", "track:20", "A1", true, false), ("track:A2", "track:21", "A2", false, true), ("track:21", "track:21", "A2", false, true), ("bus:Band", "bus:60", "B1", false, true), ("B1", "bus:60", "B1", false, true), ("main", "", "main", true, true)] {
        let file = format!("{}.wav", of.replace(':', "_"));
        let (o, w) = k.add(&file, json!({"kind": "audio_only", "audio": "pcm24", "audio_of": of}));
        let job = o["job"].as_str().unwrap().to_string();
        let id: Id = job[4..].parse().unwrap();
        let j = k.app.project().queue.iter().find(|j| j.id == id).cloned().unwrap();
        assert_eq!(j.params.text("audio_of"), kept, "{of}");
        let g = k.ok("param_get", json!({"target": job, "params": ["audio_of"], "all": true}));
        assert!(g.to_string().contains(&format!("\"value\":\"{shown}\"")), "{of}: {g}");
        assert_eq!(w["summary"].as_str().unwrap().ends_with(shown), shown != "main", "{w}");
        let here = |hz: f64| (k.tone(&file, hz) - HERE).abs() < 0.1;
        let gone = |hz: f64| k.tone(&file, hz) < -90.0;
        assert!(if voice { here(440.0) } else { gone(440.0) } && if music { here(1000.0) } else { gone(1000.0) }, "{of}: {} {}", k.tone(&file, 440.0), k.tone(&file, 1000.0));
    }
    for (of, why) in [("A9", "use main"), ("V1", "use main"), ("Nobody", "bus:Band"), ("bus:Nobody", "bus:Band"), ("track:60", "use main")] {
        for op in ["add", "validate"] {
            let e = k.call("render", json!({"op": op, "path": k.path("no.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "audio_of": of}})).err().unwrap_or_else(|| panic!("{of} was taken"));
            assert!(e.contains(why) && e.contains("audio_of"), "{of}: {e}");
        }
    }
    let e = k.call("render", json!({"op": "add", "path": k.path("no.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "audio_of": 20}})).unwrap_err();
    assert!(e.contains("audio_of"), "{e}");
    // as a parameter of a job, looked up in the timeline of that job
    let other = k.ok("timeline", json!({"op": "create", "name": "other", "rate": "25", "size": [320, 180]}));
    let o = k.ok("render", json!({"op": "add", "start": false, "path": k.path("p.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}, "timeline": "T"}));
    k.ok("param_set", json!({"target": o["job"], "values": {"audio_of": "Music"}}));
    let id: Id = o["job"].as_str().unwrap()[4..].parse().unwrap();
    assert_eq!(k.app.project().queue.iter().find(|j| j.id == id).unwrap().params.text("audio_of"), "track:21", "{other}");
    // a preset of one's own keeps nothing that is of one timeline
    let name = format!("Voice {}", std::process::id());
    let s = k.ok("render_preset", json!({"op": "save", "name": name, "job": o["job"]}));
    let j = k.ok("render", json!({"op": "add", "start": false, "preset": s["id"], "path": k.path("by.wav"), "timeline": "T"}))["job"].clone();
    let g = k.ok("param_get", json!({"target": j, "params": ["audio_of", "kind"], "all": true}));
    let is = |k: &str| g["params"].as_array().unwrap().iter().find(|x| x["id"] == k).unwrap()["value"].clone();
    assert_eq!((is("audio_of"), is("kind")), (json!("main"), json!("audio_only")), "{g}");
    k.ok("render", json!({"op": "remove", "job": j}));
    k.ok("render_preset", json!({"op": "remove", "id": s["id"]}));
    let e = k.call("param_set", json!({"target": o["job"], "values": {"audio_of": "A7"}})).unwrap_err();
    assert!(e.contains("of 'T'"), "{e}");
    // the track goes: the job says so and is not started
    k.ok("timeline", json!({"op": "activate", "timeline": "T"}));
    k.ok("track", json!({"op": "remove", "track": "A2"}));
    let e = k.call("render", json!({"op": "start", "job": o["job"]})).err().unwrap_or_default();
    assert!(e.contains("track:21 is not an audio track or a bus"), "{e}");
    assert!(!k.path("p.wav").exists());
}
/// Only the sound has to be there: pictures that are gone, and tracks that are not in it, keep nothing from being written.
#[test]
fn what_is_not_in_it_need_not_be_there() {
    let k = kit("gone");
    k.app.engine.doc.edit("gone", "", |p| { p.media_mut(8)?.offline = true; Ok(()) }).unwrap();
    let e = k.call("render", json!({"op": "add", "path": k.path("all.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}})).unwrap_err();
    assert!(e.contains("in8.wav"), "{e}");
    let (_, w) = k.add("voice.flac", json!({"kind": "audio_only", "audio_of": "A1"}));
    assert_eq!(w["state"], "done");
    // what it ducks under is needed, though it is not heard
    k.ok("param_set", json!({"target": "track:A1", "values": {"duck_on": true, "duck_source": "A2"}}));
    let e = k.call("render", json!({"op": "add", "path": k.path("ducked.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "audio_of": "A1"}})).unwrap_err();
    assert!(e.contains("in8.wav"), "{e}");
}
/// A rehearsal answers what the call does, and nothing is done; a file that is there is not replaced unasked.
#[test]
fn rehearsals_and_rights() {
    let k = kit("rights");
    let v = json!({"op": "add", "path": k.path("a.flac"), "settings": {"kind": "audio_only", "audio_of": "A1", "metadata": [["title", "One"]]}});
    let mut dry = v.clone();
    dry["dry_run"] = json!(true);
    let before = k.app.project();
    let a = k.ok("render", dry);
    assert!(Arc::ptr_eq(&before, &k.app.project()) && !k.path("a.flac").exists());
    let b = k.ok("render", v.clone());
    for key in ["path", "summary", "frames"] {
        if !b[key].is_null() {
            assert_eq!(a[key], b[key], "{key}: {a} {b}");
        }
    }
    k.ok("job", json!({"op": "wait", "job": b["job"], "timeout": 25}));
    let was = std::fs::read(k.path("a.flac")).unwrap();
    let e = k.call("render", v.clone()).unwrap_err();
    assert!(e.contains("exists"), "{e}");
    assert_eq!(std::fs::read(k.path("a.flac")).unwrap(), was);
    // an original of the project is never replaced
    let e = k.call("render", json!({"op": "add", "path": k.path("in7.wav"), "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}})).unwrap_err();
    assert!(e.contains("in7.wav"), "{e}");
    // presets
    for (p, ext) in [("wav", "wav"), ("aiff", "aiff"), ("m4a", "m4a"), ("alac", "m4a"), ("flac", "flac")] {
        let o = k.ok("render", json!({"op": "add", "preset": p, "path": k.path(&format!("preset-{p}.{ext}"))}));
        assert_eq!(k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}))["state"], "done", "{p}");
    }
}
