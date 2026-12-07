//! aud-voice-tools: text said into a clip at the playhead as one step of undo, kept so that it is said again; a voice turned into another one; the word of
//! a real person before their voice is used, written down by the person only; what the credentials say. The voices of the system are a stand-in here
//! (`voices::pretend`): pn-speech said_and_changed has them speak for real, into memory.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_speech::apple::voices::{self, Said, Voice};
use pn_vision::forms::{Form, halves};
use pn_vision::nets::{self, For, Manifest, Package, Words};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
fn tone_at(f: impl Fn(f64) -> f64, rate: u32, secs: f64, a: f32) -> Vec<f32> {
    let mut ph = 0.0;
    (0..(secs * rate as f64) as usize)
        .map(|i| {
            ph += std::f64::consts::TAU * f(i as f64 / rate as f64) / rate as f64;
            a * ph.sin() as f32
        })
        .collect()
}
fn pitch(x: &[f32], rate: u32) -> f64 {
    let ups: Vec<f64> = (1..x.len()).filter(|i| x[i - 1] < 0.0 && x[*i] >= 0.0).map(|i| i as f64 - 1.0 + (-x[i - 1] / (x[i] - x[i - 1])) as f64).collect();
    if ups.len() < 3 { 0.0 } else { (ups.len() - 1) as f64 * rate as f64 / (ups[ups.len() - 1] - ups[0]) }
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
/// The voices of the system, in place of macOS: one voice; what it says is a tone of 300 Hz at its own pitch, 50 ms a letter at its own speed.
fn stand_in() {
    voices::pretend(Some(Box::new(|q| {
        let v = vec![Voice { id: "test.voice".into(), name: "Test".into(), language: "en-US".into(), quality: "default".into() }];
        Ok((v, q.map(|(text, _, way)| Said { rate: 22050, samples: tone_at(|_| 300.0 * way.pitch as f64, 22050, text.chars().count() as f64 * 0.05 / way.speed as f64, 0.3) })))
    })))
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        for f in ["voice.pouncenet", "speech.pouncenet", "real.pouncenet", "tone.wav"] {
            let _ = std::fs::remove_file(self.dir.join(f));
        }
        let _ = std::fs::remove_dir(&self.dir);
    }
}
fn rig(name: &str) -> Rig {
    stand_in();
    let _home = pn_base::Home::new();
    let dir = std::env::temp_dir().join(format!("pounce-voices-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { next_id: 1000, ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), audio: vec![Arc::new(Track { id: 6, kind: TrackKind::Audio, ..Default::default() })], ..Default::default() });
    Rig { app: App::new(Engine::with(Document::new(p))), dir, _home }
}
impl Rig {
    fn call_as(&self, actor: &str, tool: &str, a: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call_as("person", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value, says: &[&str]) -> String {
        let e = self.call_as("person", tool, a.clone()).expect_err(&a.to_string());
        assert!(says.iter().all(|s| e.contains(s)), "{a}: {e}");
        e
    }
    fn seq(&self) -> Arc<Sequence> {
        let p = self.app.project();
        p.seq(p.active_sequence).unwrap().clone()
    }
    fn clip(&self, id: &str) -> Clip {
        let n: Id = id.trim_start_matches("clip:").parse().unwrap();
        (**self.seq().find(n).unwrap().2).clone()
    }
    fn media(&self, id: Id) -> MediaItem {
        (**self.app.project().media.get(&id).unwrap()).clone()
    }
    /// What a medium plays, mono at 48 kHz, from second `from` on for `secs`.
    fn heard(&self, m: Id, from: f64, secs: f64) -> Vec<f32> {
        use pn_audio::Assets;
        let a = self.app.engine.sound.assets.get(&self.media(m), 0, SR).unwrap();
        let (at, n) = ((from * SR as f64) as i64, (secs * SR as f64) as usize);
        a.wait_ready(at + n as i64).unwrap();
        let ch = a.channels() as usize;
        let mut v = vec![0.0; n * ch];
        a.read(at, &mut v);
        v.chunks_exact(ch).map(|s| s[0]).collect()
    }
    fn install(&self, file: &str, k: &Package) {
        let f = self.dir.join(file);
        std::fs::write(&f, k.write().unwrap()).unwrap();
        self.ok("model", json!({"op": "install", "path": f}));
    }
    fn undo(&self) {
        self.ok("history", json!({"op": "undo"}));
    }
}
fn package(id: &str, f: For, form: Form, numbers: Vec<u8>) -> Package {
    let licence = "Anybody may use it for anything.".to_string();
    let manifest = Manifest {
        pounce_network: 1,
        id: id.into(),
        name: Words { en: format!("Voice {id}"), zh: String::new() },
        version: "1".into(),
        is_for: f.id().into(),
        by: "Somebody".into(),
        made_of: String::new(),
        licence: "Free".into(),
        licence_sha256: nets::sha256(licence.as_bytes()),
        bytes: numbers.len() as u64,
        sha256: nets::sha256(&numbers),
        needs: Default::default(),
        form,
    };
    Package { manifest, is_for: f, numbers, licence }
}
/// A voice of sounds: "a", "b", "c" tones of 200, 300 and 400 Hz, a tenth of a second each; whose it is: `who` ("" nobody's).
fn speech(id: &str, who: &str) -> Package {
    let mut s = vec![];
    for f in [200.0, 300.0, 400.0] {
        s.extend(tone_at(move |_| f, 16000, 0.1, 0.4))
    }
    let form = Form { rate: 16000, units: vec!["a".into(), "b".into(), "c".into()], lengths: vec![1600; 3], person: Some(who.into()), language: "en".into(), ..Default::default() };
    package(id, For::Speech, form, halves(&s))
}
/// A voice that another becomes: twice as loud (the logarithm of 4 added to the energy of every band), an octave higher; the voice of `who`.
fn voice(id: &str, who: &str) -> Package {
    let b = 8;
    let mut v: Vec<f32> = (0..b * b).map(|i| if i % (b + 1) == 0 { 1.0 } else { 0.0 }).collect();
    v.extend(vec![4f32.ln(); b]);
    let form = Form { rate: SR, bands: b as u32, semitones: 12.0, person: Some(who.into()), ..Default::default() };
    package(id, For::Voice, form, halves(&v))
}
fn credits(r: &Rig) -> Vec<(String, String)> {
    let o = r.ok("deliver", json!({"op": "credentials"}));
    o["film"].as_array().unwrap().iter().map(|x| (x["by"].as_str().unwrap().to_string(), x["what"].as_str().unwrap().to_string())).collect()
}

/// A text is said into a recording of its own, a clip at the playhead on a track that is free there, in one step of undo; its text, voice and settings stay
/// with it, and it is said again from them; the credentials say that a voice of a model made it.
#[test]
fn a_text_is_said_at_the_playhead_and_again() {
    let r = rig("tts");
    let o = r.ok("audio_process", json!({"op": "tts", "text": "Hello there", "voice": "test.voice", "at": "2", "speed": 125}));
    let c = r.clip(o["clip"].as_str().unwrap());
    assert_eq!((c.start, o["track"].as_str()), (Time::SECOND * 2, Some("A1")), "{o}");
    assert!((c.dur.secs() - 0.44).abs() < 0.01, "{}", c.dur.secs());
    let m = r.media(c.media);
    assert_eq!((m.fields["speech_text"].as_str(), m.fields["speech_voice"].as_str(), m.fields["speech_speed"].as_str()), ("Hello there", "test.voice", "125"));
    assert!((pitch(&r.heard(c.media, 0.1, 0.3), SR) - 300.0).abs() < 2.0);
    let o2 = r.ok("audio_process", json!({"op": "tts", "text": "Over it", "voice": "test.voice", "at": "2.2", "speed": 200}));
    assert_eq!(o2["track"], "A2", "{o2}");
    // (0.175 s: to the end of its fifth frame, which is silent after it)
    assert!((r.clip(o2["clip"].as_str().unwrap()).dur.secs() - 0.2).abs() < 0.001, "{}", r.clip(o2["clip"].as_str().unwrap()).dur.secs());
    // undo takes it back in one step: the clip, its media item, the new track
    r.undo();
    assert_eq!((r.seq().audio.len(), r.app.project().media.len()), (1, 1));
    // said again: the text that is given, the voice and the speed that were kept
    let again = r.ok("audio_process", json!({"op": "tts", "clip": o["clip"], "text": "Hello there, all of you"}));
    let k = r.clip(o["clip"].as_str().unwrap());
    let m2 = r.media(k.media);
    assert!(k.media != c.media && k.start == c.start && (k.dur.secs() - 0.92).abs() < 0.01, "{again}");
    assert_eq!((m2.fields["speech_text"].as_str(), m2.fields["speech_voice"].as_str()), ("Hello there, all of you", "test.voice"));
    // the credentials say who made it
    assert!(credits(&r).contains(&("macOS (speech synthesis, Test)".into(), "speech".into())), "{:?}", credits(&r));
    r.undo();
    assert_eq!(r.clip(o["clip"].as_str().unwrap()).media, c.media);
    // the pitch is given to the voice (an octave up: twice the tone), and kept with what was said
    let up = r.ok("audio_process", json!({"op": "tts", "text": "Up high", "voice": "test.voice", "at": "8", "pitch": 12}));
    let u = r.clip(up["clip"].as_str().unwrap());
    assert!((pitch(&r.heard(u.media, 0.05, 0.25), SR) - 600.0).abs() < 4.0, "{}", pitch(&r.heard(u.media, 0.05, 0.25), SR));
    assert_eq!(r.media(u.media).fields["speech_pitch"], "12");
    r.undo();
    // what cannot be said says why
    r.no("audio_process", json!({"op": "tts", "text": " ", "voice": "test.voice"}), &["nothing to say"]);
    r.no("audio_process", json!({"op": "tts", "text": "x", "voice": "no.voice"}), &["no voice no.voice", "op=voices"]);
    r.no("audio_process", json!({"op": "tts", "text": "x", "voice": "test.voice", "speed": 400}), &["speed"]);
    r.no("audio_process", json!({"op": "tts", "text": "x", "voice": "test.voice", "pitch": 13}), &["pitch"]);
    // what is named and is not there is said
    r.no("audio_process", json!({"op": "tts", "text": "x", "voice": "test.voice", "track": "A9"}), &["no track A9"]);
    r.no("audio_process", json!({"op": "tts", "clip": "clip:99999"}), &["99999"]);
    let list = r.ok("audio_process", json!({"op": "voices"}));
    assert_eq!(list["system"][0]["id"], "test.voice", "{list}");
}
/// A voice that a person gave says what it has sounds for and names the rest; a voice of a real person speaks only with their word, which only the person
/// at this Mac writes down; a later no is a no; taken back, it is needed again.
#[test]
fn a_real_persons_voice_needs_their_word() {
    let r = rig("consent");
    r.install("speech.pouncenet", &speech("made.voice", ""));
    let o = r.ok("audio_process", json!({"op": "tts", "text": "abx", "voice": "made.voice", "at": "0"}));
    assert_eq!(o["unsaid"], "x", "{o}");
    let c = r.clip(o["clip"].as_str().unwrap());
    // (0.196 s, to the end of its fifth frame)
    assert!((c.dur.secs() - 0.2).abs() < 0.001, "{}", c.dur.secs());
    assert!(credits(&r).contains(&("Voice made.voice (voice network)".into(), "speech".into())), "{:?}", credits(&r));
    r.install("real.pouncenet", &speech("ann.voice", "Ann Example"));
    let said = r.no("audio_process", json!({"op": "tts", "text": "ab", "voice": "ann.voice"}), &["Ann Example, a real person", "op=consent", "Nothing was made"]);
    assert!(!said.is_empty() && r.app.project().media.len() == 1);
    // an agent cannot say that somebody agreed
    let e = r.call_as("agent:test", "audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": true, "when": "2026-12-01", "for": "the film"})).unwrap_err();
    assert!(r.app.project().consents.is_empty(), "{e}");
    r.no("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": true, "when": "2126-12-01", "for": "the film"}), &["after today"]);
    r.no("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": true, "when": "2026-02-30", "for": "the film"}), &["no day"]);
    r.no("audio_process", json!({"op": "consent", "who": "Ann Example", "when": "2026-12-01", "for": "the film"}), &["agreed"]);
    let w = r.ok("audio_process", json!({"op": "consent", "who": "ann example", "agreed": true, "when": "2026-12-01", "for": "the film", "voice": "ann.voice"}));
    let rec = &r.app.project().consents[0];
    assert!(rec.agreed && rec.who == "ann example" && rec.when == "2026-12-01" && rec.purpose == "the film" && rec.written_by == "person" && rec.written > 0, "{w}");
    r.ok("audio_process", json!({"op": "tts", "text": "ab", "voice": "ann.voice", "at": "1"}));
    // a later no
    r.ok("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": false, "when": "2026-12-02", "for": "the film"}));
    r.no("audio_process", json!({"op": "tts", "text": "ab", "voice": "ann.voice"}), &["did not agree"]);
    r.undo();
    r.ok("audio_process", json!({"op": "tts", "text": "ab", "voice": "ann.voice", "at": "2"}));
    // taken back: needed again
    let id = r.app.project().consents[0].id;
    r.ok("audio_process", json!({"op": "consent_remove", "id": id}));
    r.no("audio_process", json!({"op": "consent_remove", "id": 99999}), &["no record 99999"]);
    r.no("audio_process", json!({"op": "tts", "text": "ab", "voice": "ann.voice"}), &["a real person"]);
    // the record is the project's: it is saved and opened with it
    let f = r.dir.join("p.pounce");
    r.ok("project", json!({"op": "save_as", "path": f}));
    let text = std::fs::read_to_string(&f).unwrap();
    let _ = std::fs::remove_file(&f);
    assert!(!text.contains("consents"), "taken back, and gone from the file");
    r.undo();
    r.ok("project", json!({"op": "save_as", "path": f, "overwrite": true}));
    let back = pn_model::serialize::load_project(&f).unwrap();
    let _ = std::fs::remove_file(&f);
    assert_eq!(back.consents, r.app.project().consents);
}
/// A clip's voice is turned into a voice that was given, at the same moments of the recording; a real person's needs their word; nothing else is touched.
#[test]
fn a_clips_voice_becomes_another() {
    let r = rig("convert");
    // 220 Hz for two seconds, then 330; the clip plays 1.5 to 2.5 of it
    let x = tone_at(|t| if t < 2.0 { 220.0 } else { 330.0 }, SR, 3.0, 0.2);
    let f = r.dir.join("tone.wav");
    pn_audio::offline::write_wav(&f, SR, 1, 32, &x).unwrap();
    let m = r.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let placed = r.ok("place", json!({"source": {"media": m, "in": "1.5", "out": "2.5"}, "mode": "overwrite", "at": "0", "track": "A1"}));
    let id = placed["audio"][0].as_str().unwrap().to_string();
    let was = r.clip(&id);
    r.no("audio_process", json!({"op": "convert", "clips": [id], "voice": "nobody.voice"}), &["no network for voice", "model(op=install"]);
    r.install("voice.pouncenet", &voice("bo.voice", "Bo Example"));
    r.no("audio_process", json!({"op": "convert", "clips": [id], "voice": "bo.voice"}), &["Bo Example, a real person", "Nothing was made"]);
    r.ok("audio_process", json!({"op": "consent", "who": "Bo Example", "agreed": true, "when": "2026-11-30", "for": "a test"}));
    let o = r.ok("audio_process", json!({"op": "convert", "clips": [id], "voice": "bo.voice"}));
    let k = r.clip(&id);
    assert!(k.media != was.media && (k.start, k.dur) == (was.start, was.dur), "{o}");
    // the new recording begins a second before what the clip uses: the clip begins a second into it, at the same moment of the voice
    assert_eq!((was.src_in, k.src_in), (Time::from_secs(1.5), Time::SECOND), "{o}");
    // second 1.7 of the old recording (220 Hz) and 2.2 (330 Hz) are 1.2 and 1.7 of the new one, an octave higher and twice as loud
    let (new, old) = (r.heard(k.media, 1.1, 0.2), r.heard(was.media, 1.6, 0.2));
    assert!((pitch(&new, SR) - 440.0).abs() < 4.0 && (pitch(&old, SR) - 220.0).abs() < 2.0, "{} {}", pitch(&new, SR), pitch(&old, SR));
    assert!((rms(&new) / rms(&old) - 2.0).abs() < 0.15, "{}", rms(&new) / rms(&old));
    let new = r.heard(k.media, 1.75, 0.2);
    assert!((pitch(&new, SR) - 660.0).abs() < 5.0, "{}", pitch(&new, SR));
    assert!(credits(&r).contains(&("Voice bo.voice (voice network)".into(), "voice_converted".into())), "{:?}", credits(&r));
    r.undo();
    assert_eq!(r.clip(&id), was);
    // a voice that says text changes none
    stand_in();
    r.no("audio_process", json!({"op": "convert", "clips": [id], "voice": "test.voice"}), &["says text, it changes none"]);
}
