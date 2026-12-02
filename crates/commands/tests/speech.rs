//! Transcripts, text editing and captions through the commands, with a recogniser that has read the answers.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_speech::recognise::Heard;
use pn_speech::script::{Script, voice};
use pn_speech::{State, recogniser, use_recogniser};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

/// The recogniser belongs to the process.
static ONE: Mutex<()> = Mutex::new(());
fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/speech");
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn fails(app: &App, tool: &str, a: Value) -> String {
    match app.call(&Ctx::none(), tool, a.clone()) {
        Ok(o) => panic!("{tool} {a} should fail: {}", o.json),
        Err(e) => format!("{e:#}"),
    }
}
fn ms(v: i64) -> Time {
    Time::from_scale(v, 1000)
}
/// Sentences with their seconds; words by their length.
fn heard(lines: &[(f64, f64, &str)]) -> Vec<Heard> {
    let mut out = vec![];
    for (a, b, t) in lines {
        let w: Vec<&str> = t.split(' ').collect();
        let total: usize = w.iter().map(|w| w.chars().count()).sum();
        let mut at = 0;
        for t in w {
            let x = a + (b - a) * at as f64 / total as f64;
            at += t.chars().count();
            out.push(Heard { start: x, end: a + (b - a) * at as f64 / total as f64, text: t.into(), confidence: 0.9 })
        }
    }
    out
}
const TALK: [(f64, f64, &str); 5] = [
    (0.5, 3.0, "Before sunrise, the valley is completely silent."),
    (4.0, 7.5, "Um, the first light uh touches the summit."),
    (8.5, 10.5, "We had driven all night to see this."),
    (13.0, 16.0, "Out on the open sea, the wind never really stops."),
    (17.0, 19.0, "And we forgot what day it was."),
];
/// A real file with a voice at the times of the talk.
fn record(name: &str, lines: &[(f64, f64, &str)], seconds: f64) -> PathBuf {
    let path = scratch(name);
    let said: Vec<(f64, f64)> = lines.iter().map(|l| (l.0, l.1)).collect();
    let x = voice(seconds, &said, 48000);
    pn_audio::offline::write_wav(&path, 48000, 1, 16, &x).unwrap();
    path
}
/// An application with a talk on a timeline: picture (offline) and sound linked, over a bed of music that nothing may change.
struct Kit {
    app: Arc<App>,
    talk: Id,
    seq: Id,
    music: Arc<Clip>,
}
fn nothing_kept() {
    let _ = std::fs::remove_dir_all(cache_dir().join("transcripts"));
}
fn kit(name: &str) -> Kit {
    nothing_kept();
    let path = record(&format!("{name}.wav"), &TALK, 20.0);
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "new"}));
    let o = call(&app, "media_import", json!({"paths": [path]}));
    let talk = app.project().media.values().next().unwrap_or_else(|| panic!("{o}")).id;
    let mut p = Project::clone(&app.project());
    let r = FrameRate::new(25, 1);
    // a picture of its own: the sound file has none
    let info = MediaInfo {
        duration: Time::SECOND * 20,
        video: vec![VideoStream {
            codec: "h264".into(),
            width: 640,
            height: 360,
            rate: r,
            frames: 500,
            duration: Time::SECOND * 20,
            par: 1.0,
            ..Default::default()
        }],
        ..Default::default()
    };
    let film = p.add_media(MediaItem { name: "film".into(), path: "/film.mov".into(), offline: true, info, ..Default::default() });
    let bed = p.add_media(MediaItem {
        name: "bed".into(),
        path: "/bed.wav".into(),
        offline: true,
        info: MediaInfo {
            duration: Time::SECOND * 60,
            audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: Time::SECOND * 60, ..Default::default() }],
            ..Default::default()
        },
        ..Default::default()
    });
    let link = p.new_id();
    let clip =
        |p: &mut Project, media, link, d| Arc::new(Clip { id: p.new_id(), media, link, dur: Time::SECOND * d, ..Default::default() });
    let (v, a, m) = (clip(&mut p, film, link, 20), clip(&mut p, talk, link, 20), clip(&mut p, bed, 0, 40));
    let music = m.clone();
    let mut track = |kind, c: ClipRef| Arc::new(Track { id: p.new_id(), kind, clips: vec![c], ..Default::default() });
    let (v, a, m) = (track(TrackKind::Video, v), track(TrackKind::Audio, a), track(TrackKind::Audio, m));
    let seq = p.add_sequence(Sequence {
        name: "cut".into(),
        rate: r,
        width: 1920,
        height: 1080,
        video: vec![v],
        audio: vec![a, m],
        ..Default::default()
    });
    p.active_sequence = seq;
    app.engine.doc.reset(p);
    Kit { app, talk, seq, music }
}
impl Kit {
    fn seq(&self) -> SequenceRef {
        self.app.project().seq(self.seq).cloned().unwrap()
    }
    fn text(&self) -> String {
        call(&self.app, "transcript", json!({"op": "get", "detail": "text"}))["text"].as_str().unwrap().replace('\n', " ")
    }
    fn listen(&self) {
        use_recogniser(Arc::new(Script::new("en", heard(&TALK))));
        call(&self.app, "transcribe", json!({"op": "create", "ids": [format!("media:{}", self.talk)], "language": "en"}));
    }
    /// Picture and sound of the talk are cut alike; the music is the same clip; the project is sound.
    fn in_sync(&self) {
        let s = self.seq();
        assert_eq!(s.audio[1].clips, [self.music.clone()], "the music was touched");
        assert_eq!(s.video[0].clips.len(), s.audio[0].clips.len());
        for (v, a) in s.video[0].clips.iter().zip(&s.audio[0].clips) {
            assert_eq!((v.start, v.dur, v.src_in, v.link), (a.start, a.dur, a.src_in, a.link));
        }
        assert_eq!(validate::validate(&self.app.project()), Vec::<String>::new());
    }
    /// As `in_sync`, where the sound was cut to the sample and the picture at a frame: picture and sound of every piece play the same moment of the recording, and their
    /// edges lie less than a frame from each other, the picture's on frames.
    fn in_step(&self) {
        let s = self.seq();
        assert_eq!(s.audio[1].clips, [self.music.clone()], "the music was touched");
        assert_eq!(s.video[0].clips.len(), s.audio[0].clips.len());
        let f = s.rate.frame_dur();
        for (v, a) in s.video[0].clips.iter().zip(&s.audio[0].clips) {
            let origin = |c: &Clip| c.start - Time((c.src_in.0 as f64 / c.speed) as i64);
            assert!((origin(v) - origin(a)).abs() <= Time(64), "{:?} and {:?}: out of step", origin(v), origin(a));
            assert!((v.start - a.start).abs() < f && (v.end() - a.end()).abs() < f && v.link == a.link, "{v:?}\n{a:?}");
            assert!(v.start.0 % f.0 == 0 && v.end().0 % f.0 == 0, "pictures lie on frames");
        }
        assert_eq!(validate::validate(&self.app.project()), Vec::<String>::new());
    }
    fn undo(&self) {
        call(&self.app, "history", json!({"op": "undo"}));
    }
}
fn bytes(app: &App) -> String {
    let p = app.project();
    serde_json::to_string(&(&p.media, &p.sequences, &p.next_id)).unwrap()
}
const ALL: &str = "Before sunrise, the valley is completely silent. Um, the first light uh touches the summit. We had driven all night to see this. Out on the open sea, the wind never really stops. And we forgot what day it was.";

// ------------------------------------------------------------------ listening
/// `txt-transcribe`: how sure the recogniser was of a word is in the transcript, word by word, where it is read of a medium and on the timeline, after it was
/// saved and opened, and with a word that is corrected by hand it is sure.
#[test]
fn how_sure_a_word_is_is_told() {
    let _g = ONE.lock();
    let k = kit("sure");
    let media = format!("media:{}", k.talk);
    let sure = |i: usize| (((i * 37) % 90 + 7) as f32) / 100.0;
    use_recogniser(Arc::new(Script::new("en", heard(&TALK).into_iter().enumerate().map(|(i, h)| Heard { confidence: sure(i), ..h }).collect())));
    call(&k.app, "transcribe", json!({"op": "create", "ids": [media], "language": "en"}));
    let words = |what: serde_json::Value| -> Vec<f64> {
        let mut a = json!({"op": "get", "detail": "words"});
        a.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
        let o = call(&k.app, "transcript", a);
        let list = o["transcripts"][0]["words"].as_array().or(o["words"].as_array()).unwrap_or_else(|| panic!("{o}"));
        list.iter().map(|w| w["confidence"].as_f64().unwrap_or(-1.0)).collect()
    };
    let of_media = words(json!({"ids": [media]}));
    assert_eq!(of_media.len(), 40);
    for (i, c) in of_media.iter().enumerate() {
        assert!((c - sure(i) as f64).abs() < 0.006, "word {i}: {c} instead of {}", sure(i));
    }
    // kept with the project
    let p = serde_json::to_string(&*k.app.project()).unwrap();
    let q: Project = serde_json::from_str(&p).unwrap();
    let kept: Vec<f32> = q.media[&k.talk].transcripts[0].words.iter().map(|w| w.confidence).collect();
    assert_eq!(kept.len(), 40);
    assert!(kept.iter().enumerate().all(|(i, c)| (c - sure(i)).abs() < 1e-6), "{kept:?}");
}
#[test]
fn transcripts_are_made_kept_and_undone() {
    let _g = ONE.lock();
    let k = kit("made");
    let fresh = format!("media:{}", k.talk);
    use_recogniser(Arc::new(Script::new("en", heard(&TALK))));
    let before = bytes(&k.app);
    // a dry run listens and changes nothing
    let o = call(&k.app, "transcribe", json!({"op": "create", "ids": [fresh], "language": "en", "dry_run": true}));
    assert_eq!((o["dry_run"].as_bool(), bytes(&k.app) == before), (Some(true), true), "{o}");
    let e = fails(&k.app, "transcribe", json!({"op": "create", "clips": "audio", "language": "en"}));
    assert!(e.contains("bed") && e.contains("offline"), "every sound of the selector is meant: {e}");
    let o = call(&k.app, "transcribe", json!({"op": "create", "ids": [fresh], "language": "en"}));
    let t = &o["transcripts"][0];
    assert_eq!(
        (t["words"].as_u64(), t["language"].as_str(), t["from_cache"].as_bool()),
        (Some(40), Some("en"), Some(true)),
        "the dry run had listened: {o}"
    );
    assert!(o["diff"].to_string().contains("transcript"), "{o}");
    assert_eq!(k.text(), ALL);
    // times: within 120 ms of the truth, on the media and on the timeline
    let w = call(&k.app, "transcript", json!({"op": "get", "ids": [fresh], "detail": "words"}));
    for (w, h) in w["transcripts"][0]["words"].as_array().unwrap().iter().zip(heard(&TALK)) {
        assert_eq!(w["text"], h.text);
        assert!((w["start"].as_f64().unwrap() - h.start).abs() <= 0.12 && (w["end"].as_f64().unwrap() - h.end).abs() <= 0.12, "{w} {h:?}");
    }
    let rev = k.app.engine.doc.revision();
    k.undo();
    assert_eq!(bytes(&k.app), before, "undo restores every byte");
    assert!(fails(&k.app, "transcript", json!({"op": "get"})).contains("transcribe"));
    // it is not listened to again
    let r = Arc::new(Script::new("en", heard(&TALK)));
    use_recogniser(r.clone());
    let o = call(&k.app, "transcribe", json!({"op": "create", "ids": [fresh], "language": "en"}));
    assert_eq!((o["transcripts"][0]["from_cache"].as_bool(), r.asked().len()), (Some(true), 0), "{o}");
    let o = call(&k.app, "transcribe", json!({"op": "create", "ids": [fresh], "language": "en", "again": true}));
    assert_eq!((o["transcripts"][0]["from_cache"].as_bool(), r.asked().is_empty()), (Some(false), false), "{o}");
    assert!(k.app.engine.doc.revision() > rev);
    // saved and opened
    let f = scratch("kept.pounce");
    let _ = std::fs::remove_file(&f);
    call(&k.app, "project", json!({"op": "save", "path": f}));
    let other = App::new(Engine::new());
    call(&other, "project", json!({"op": "open", "path": f}));
    assert_eq!(other.project().media[&k.talk].transcripts, k.app.project().media[&k.talk].transcripts);
}
#[test]
fn languages_are_found_out() {
    let _g = ONE.lock();
    let k = kit("auto");
    let mut r = Script::new("en", heard(&TALK));
    r.add("zh-Hans", heard(&TALK).into_iter().map(|h| Heard { confidence: 0.2, ..h }).collect());
    use_recogniser(Arc::new(r));
    let o = call(&k.app, "transcribe", json!({"op": "create", "ids": [k.talk]}));
    assert_eq!(o["transcripts"][0]["language"], "en");
    // a second language stands beside the first, which is read from then on
    let o = call(&k.app, "transcribe", json!({"op": "create", "ids": [k.talk], "language": "zh"}));
    assert_eq!(o["transcripts"][0]["language"], "zh-Hans");
    let t = &k.app.project().media[&k.talk].transcripts;
    assert_eq!(t.iter().map(|t| t.language.as_str()).collect::<Vec<_>>(), ["zh-Hans", "en"]);
}
#[test]
fn what_is_missing_is_said_and_nobody_is_asked() {
    let _g = ONE.lock();
    let k = kit("missing");
    let before = bytes(&k.app);
    for (s, word) in [
        (State::NotAsked, "Allow"),
        (State::Refused, "System Settings"),
        (State::NotInstalled, "Dictation"),
        (State::Unsupported, "no speech recognition"),
        (State::Restricted, "administrator"),
    ] {
        let r = Arc::new(Script::new("en", vec![]).with_state(s));
        use_recogniser(r.clone());
        for l in ["en", "auto"] {
            let e = fails(&k.app, "transcribe", json!({"op": "create", "ids": [k.talk], "language": l}));
            assert!(e.contains(word), "{e}");
        }
        assert!(r.asked().is_empty());
        let o = call(&k.app, "transcript", json!({"op": "languages"}));
        assert_eq!(o["languages"][0]["state"], s.id(), "{o}");
        assert!(o["languages"][0]["say"].as_str().unwrap().contains(word));
    }
    assert_eq!(bytes(&k.app), before);
    let e = fails(&k.app, "transcript", json!({"op": "allow"}));
    assert!(e.contains("person"), "{e}");
    // as an agent and as a script
    for actor in ["cli", "agent:test"] {
        let c = Ctx { progress: &|_, _| {}, cancelled: &|| false, actor };
        assert!(k.app.call(&c, "transcript", json!({"op": "allow"})).is_err());
    }
    use_recogniser(Arc::new(Script::new("en", heard(&TALK))));
    assert!(fails(&k.app, "transcribe", json!({"op": "create", "ids": [k.talk], "language": "xx"})).contains("zh-Hans"));
    let film = k.app.project().media.values().find(|m| m.name == "film").unwrap().id;
    assert!(fails(&k.app, "transcribe", json!({"op": "create", "ids": [film]})).contains("offline"));
    assert!(fails(&k.app, "transcribe", json!({"op": "create"})).contains("ids"));
}
#[test]
fn a_run_that_is_cancelled_goes_on_where_it_stopped() {
    let _g = ONE.lock();
    let lines: Vec<(f64, f64, &str)> = (0..30).map(|i| (i as f64 * 5.0 + 0.5, i as f64 * 5.0 + 4.0, "one two three four")).collect();
    nothing_kept();
    let path = record("long.wav", &lines, 150.0);
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "new"}));
    call(&app, "media_import", json!({"paths": [path]}));
    let id = app.project().media.values().next().unwrap().id;
    let r = Arc::new(Script::new("en", heard(&lines)));
    use_recogniser(r.clone());
    // cancelled when it has been asked twice
    let c = Ctx { progress: &|_, _| {}, cancelled: &|| r.asked().len() >= 2, actor: "cli" };
    let before = bytes(&app);
    let e = app.call(&c, "transcribe", json!({"op": "create", "ids": [id], "language": "en"})).map(|o| o.json).unwrap_err();
    assert!(format!("{e:#}").contains("cancelled"), "{e:#}");
    assert_eq!(bytes(&app), before);
    let first = r.asked();
    let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": "en"}));
    assert_eq!(o["transcripts"][0]["words"], 120);
    // nothing that was kept was heard twice: at most the stretch that was cancelled
    let again = r.asked()[first.len()..].to_vec();
    assert!(again[0].0 >= first[0].1 - 0.6, "{first:?} {again:?}");
}

// ------------------------------------------------------------------ reading
#[test]
fn words_are_read_searched_and_corrected() {
    let _g = ONE.lock();
    let k = kit("read");
    k.listen();
    let o = call(&k.app, "transcript", json!({"op": "get"}));
    let s = o["sentences"].as_array().unwrap();
    assert_eq!((s.len(), s[2]["text"].as_str()), (5, Some("We had driven all night to see this.")), "{o}");
    assert_eq!(s[2]["words"], json!([15, 22]));
    let o = call(&k.app, "transcript", json!({"op": "get", "from": 8, "to": 11}));
    assert_eq!(o["sentences"].as_array().unwrap().len(), 1);
    // everywhere it is said, as the truth has it
    let all: Vec<String> = ALL.split(' ').map(|w| w.trim_matches(['.', ',']).to_lowercase()).collect();
    let truth: Vec<u64> = (0..all.len()).filter(|i| all[*i] == "the").map(|i| i as u64).collect();
    let o = call(&k.app, "transcript", json!({"op": "search", "query": "The", "in": "media"}));
    let hits: Vec<u64> = o["hits"].as_array().unwrap().iter().map(|h| h["words"][0].as_u64().unwrap()).collect();
    assert_eq!(hits, truth);
    let o = call(&k.app, "transcript", json!({"op": "search", "query": "drivin all nite", "fuzzy": true, "in": "timeline"}));
    assert_eq!(
        (o["count"].as_u64(), o["hits"][0]["words"].clone(), o["hits"][0]["text"].as_str().unwrap().contains("«driven all night»")),
        (Some(1), json!([17, 19]), true),
        "{o}"
    );
    // not in what was cut out of the timeline, but in the recording
    call(&k.app, "transcript", json!({"op": "delete", "text": "the open sea,"}));
    assert_eq!(call(&k.app, "transcript", json!({"op": "search", "query": "open sea"}))["count"], 1);
    k.undo();
    let o = call(&k.app, "transcript", json!({"op": "search", "query": "silent", "mark": true, "timeline": "cut", "in": "timeline"}));
    assert_eq!((o["marked"].as_u64(), k.seq().markers.len(), k.seq().markers[0].name.as_str()), (Some(1), 1, "silent"), "{o}");
    k.undo();
    // spelling
    let o =
        call(&k.app, "transcript", json!({"op": "set", "id": k.talk, "words": [15, 22], "text": "We'd driven all night, to see that."}));
    assert_eq!(o["words"], json!([15, 21]), "{o}");
    assert!(k.text().contains("We'd driven all night, to see that. Out on"));
    let t = k.app.project().media[&k.talk].transcripts[0].clone();
    assert!(t.words[15].edited && !t.words[16].edited && t.words[22].text == "Out");
    let e = fails(&k.app, "transcribe", json!({"op": "create", "ids": [k.talk], "language": "en"}));
    assert!(e.contains("corrected words") && e.contains("again=true"), "{e}");
    k.undo();
    assert_eq!(k.text(), ALL);
    for (bad, word) in [
        (json!({"op": "set", "id": k.talk, "words": [39, 99], "text": "x"}), "no word 99"),
        (json!({"op": "set", "id": k.talk, "words": [5, 2], "text": "x"}), "after"),
        (json!({"op": "search", "query": "?!"}), "letters"),
        (json!({"op": "get", "ids": [k.seq]}), "media"),
    ] {
        let e = fails(&k.app, "transcript", bad);
        assert!(e.contains(word), "{e}");
    }
    // speakers by hand
    call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": 1, "words": [0, 22], "name": "Anna", "color": "teal"}));
    call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": 2, "words": [23, 39]}));
    let o = call(&k.app, "transcript", json!({"op": "get"}));
    assert_eq!((o["sentences"][0]["speaker"].as_str(), o["sentences"][4]["speaker"].as_str()), (Some("Anna"), Some("Speaker 2")), "{o}");
    let o = call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": 2, "into": 1}));
    assert_eq!((o["speakers"].as_array().unwrap().len(), o["speakers"][0]["words"].as_u64()), (1, Some(40)), "{o}");
    call(&k.app, "transcript", json!({"op": "remove", "ids": [k.talk]}));
    assert!(k.app.project().media[&k.talk].transcripts.is_empty());
}

// ------------------------------------------------------------------ cutting
/// A subclip says what is said in its range; the numbers of its words are those of the recording.
#[test]
fn a_subclip_has_its_own_words() {
    let _g = ONE.lock();
    let k = kit("subclip");
    k.listen();
    let o = call(&k.app, "media_subclip", json!({"op": "create", "id": format!("media:{}", k.talk), "in": 8, "out": 12}));
    let sub = o["id"].clone();
    let t = call(&k.app, "transcript", json!({"op": "get", "ids": [sub]}));
    let v = t["transcripts"][0]["sentences"].as_array().unwrap();
    assert_eq!((v.len(), v[0]["text"].as_str()), (1, Some("We had driven all night to see this.")), "{t}");
    assert_eq!(v[0]["words"], json!([15, 22]));
    let hits = |q: &str| call(&k.app, "transcript", json!({"op": "search", "query": q, "in": "media", "ids": [sub]}))["count"].clone();
    assert_eq!((hits("driven"), hits("valley")), (json!(1), json!(0)));
    // what is placed stays inside
    let o = call(&k.app, "transcript", json!({"op": "place", "id": sub, "words": [15, 22], "handles": 5}));
    let p = k.app.project();
    let id = p.media.values().find(|m| m.limit.is_some()).unwrap().id;
    let clips: Vec<ClipRef> = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).filter(|c| c.media == id).cloned().collect();
    assert!(!clips.is_empty(), "{o}");
    for c in clips {
        let (a, b) = c.source_range();
        assert!(a >= ms(8000) - ms(41) && b <= ms(12000) + ms(41), "{} to {}", a.secs(), b.secs());
    }
}
#[test]
fn deleting_words_ripples_the_timeline() {
    let _g = ONE.lock();
    let k = kit("delete");
    k.listen();
    let before = bytes(&k.app);
    let o = call(&k.app, "transcript", json!({"op": "delete", "text": "We had driven all night to see this."}));
    assert_eq!(k.text(), ALL.replace("We had driven all night to see this. ", ""), "{o}");
    k.in_sync();
    // from the middle of the pause before it to the middle of the pause after it
    let (a, b) = (o["ranges"][0]["from"]["s"].as_f64().unwrap(), o["ranges"][0]["to"]["s"].as_f64().unwrap());
    assert!((a - 8.0).abs() < 0.1 && (b - 11.75).abs() < 0.1, "{o}");
    assert!(o["ripple"]["moved"].as_array().is_some_and(|m| !m.is_empty()), "{o}");
    k.undo();
    assert_eq!(bytes(&k.app), before, "one step of history");
    // a gap instead
    call(&k.app, "transcript", json!({"op": "delete", "words": [[15, 22]], "close": false}));
    let s = k.seq();
    assert_eq!((s.duration(), s.audio[0].clips.len()), (Time::SECOND * 40, 2));
    k.in_sync();
    k.undo();
    // several runs at once, and what cannot be told apart
    let e = fails(&k.app, "transcript", json!({"op": "delete", "text": "the"}));
    assert!(e.contains("5 times") && e.contains("all=true"), "{e}");
    call(&k.app, "transcript", json!({"op": "delete", "words": [[7, 14], 23, [33, 39]]}));
    assert_eq!(
        k.text(),
        "Before sunrise, the valley is completely silent. We had driven all night to see this. on the open sea, the wind never really stops."
    );
    k.in_sync();
    k.undo();
    // a locked partner refuses, and says why
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    let e = fails(&k.app, "transcript", json!({"op": "delete", "words": [0, 3]}));
    assert!(e.contains("V1") && e.contains("lock"), "{e}");
    assert_eq!(k.text(), ALL);
}
#[test]
fn fillers_and_pauses() {
    let _g = ONE.lock();
    let k = kit("fillers");
    k.listen();
    let before = bytes(&k.app);
    let o = call(&k.app, "transcript", json!({"op": "fillers"}));
    assert_eq!(
        (o["count"].as_u64(), o["preview"].as_bool(), o["found"][0]["text"].as_str(), bytes(&k.app) == before),
        (Some(2), Some(true), Some("Um,"), true),
        "{o}"
    );
    let o = call(&k.app, "transcript", json!({"op": "fillers", "action": "delete"}));
    assert_eq!(k.text(), ALL.replace("Um, ", "").replace("uh ", ""), "{o}");
    k.in_step();
    k.undo();
    call(&k.app, "transcript", json!({"op": "fillers", "action": "mark"}));
    assert_eq!(k.seq().markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Um,", "uh"]);
    k.undo();
    assert_eq!(bytes(&k.app), before);
    // pauses: 1, 1, 2.5 and 1 s long
    let o = call(&k.app, "transcript", json!({"op": "pauses", "longest": 1.5, "keep": 0.2}));
    assert_eq!(o["count"], 1, "{o}");
    let o = call(&k.app, "transcript", json!({"op": "pauses", "longest": 0.8, "keep": 0.2, "action": "delete"}));
    assert_eq!((o["count"].as_u64(), k.text() == ALL), (Some(4), true), "{o}");
    k.in_step();
    let w = pn_speech::timeline::said(&k.app.project(), &k.seq(), true);
    for p in w.windows(2) {
        // within half a frame on both sides
        assert!((p[1].start - p[0].end).secs() <= 0.45, "{p:?}");
    }
}
#[test]
fn silence_is_removed_by_level() {
    let _g = ONE.lock();
    let k = kit("silence");
    // no transcript is needed
    let a = k.seq().audio[0].clips[0].id;
    let o = call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "min_silence": 0.8, "pad": 0.1}));
    let v: Vec<(f64, f64)> =
        o["found"].as_array().unwrap().iter().map(|f| (f["start"].as_f64().unwrap(), f["end"].as_f64().unwrap())).collect();
    let truth = [(3.0, 4.0), (7.5, 8.5), (10.5, 13.0), (16.0, 17.0), (19.0, 20.0)];
    assert_eq!(o["preview"], true);
    for (x, y) in truth {
        let hit = v.iter().find(|f| f.0 < y && f.1 > x).unwrap_or_else(|| panic!("{x}..{y} not in {v:?}"));
        assert!((hit.0 - (x + 0.1)).abs() <= 0.02, "{hit:?} {x}");
        assert!((hit.1 - if y == 20.0 { 20.0 } else { y - 0.1 }).abs() <= 0.02, "{hit:?} {y}");
    }
    let o =
        call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "min_silence": 0.8, "pad": 0.1, "action": "delete"}));
    k.in_step();
    assert!((o["removed_s"].as_f64().unwrap() - v.iter().map(|f| f.1 - f.0).sum::<f64>()).abs() < 0.2, "{o}");
    k.undo();
    k.listen();
    call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "action": "delete"}));
    assert_eq!(k.text(), ALL);
}
/// Where something is heard on the timeline, in seconds (the mix itself, in steps of a millisecond; what is closer than 60 ms is one).
fn heard_at(app: &App) -> Vec<(f64, f64)> {
    let mut p = Project::clone(&app.project());
    let id = p.active_sequence;
    // (the music of the kit is offline)
    Arc::make_mut(&mut p.seq_mut(id).unwrap().audio[1]).clips.clear();
    let q = p.active().unwrap().clone();
    let mut x = vec![0f32; (q.audio[0].end().secs() * 48000.0) as usize * 2];
    pn_audio::OfflineMix::new(&Arc::new(p), &q, 48000, app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
    let mut out: Vec<(f64, f64)> = vec![];
    for (i, c) in x.chunks(96).enumerate().filter(|(_, c)| c.iter().any(|v| v.abs() > 0.004)) {
        let (a, b) = (i as f64 * 1e-3, i as f64 * 1e-3 + c.len() as f64 / 96e3);
        match out.last_mut() {
            Some(l) if a - l.1 < 0.06 => l.1 = b,
            _ => out.push((a, b)),
        }
    }
    out
}
/// txt-filler: what is heard when the silence is out. Nothing of what was said is lost or comes twice; what stays of every pause is the pad on both its
/// sides, each within 6 ms and a quarter of a frame, which is less than 20 ms at every rate: the sound is cut to the sample, the picture at a frame, and they stay in step,
/// at four rates and three pads, with a clip that has a speed of its own and with a second microphone.
#[test]
fn what_is_heard_when_silence_is_out() {
    let _g = ONE.lock();
    let k = kit("silence out");
    let a = k.seq().audio[0].clips[0].id;
    let before = heard_at(&k.app);
    assert_eq!(before.len(), 5, "{before:?}");
    let long: Vec<f64> = before.iter().map(|r| r.1 - r.0).collect();
    let mut worst = 0f64;
    for (n, d) in [(24000, 1001), (25, 1), (30, 1), (50, 1)] {
        let rate = FrameRate::new(n, d);
        let frame = rate.frame_dur().secs();
        for pad in [0.06, 0.1, 0.3] {
            for speed in [1.0, 1.5] {
                let what = format!("{n}/{d}, pad {pad}, speed {speed}");
                k.app
                    .engine
                    .doc
                    .edit("rate", "", |p| {
                        let q = p.seq_mut(k.seq)?;
                        q.rate = rate;
                        for t in [&mut q.video[0], &mut q.audio[0]] {
                            let c = Arc::make_mut(&mut Arc::make_mut(t).clips[0]);
                            (c.speed, c.dur) = (speed, rate.from_frame((20.0 / speed / frame) as i64));
                        }
                        Ok(())
                    })
                    .unwrap();
                let was = k.seq();
                let o = call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "min_silence": 0.8 / speed, "pad": pad, "action": "delete"}));
                k.in_step();
                // the pauses inside of the talk, and what follows its last word
                assert_eq!(o["count"], 5, "{what}: {o}");
                let now = heard_at(&k.app);
                assert_eq!(now.len(), 5, "{what}: {now:?}");
                for (r, l) in now.iter().zip(&long) {
                    assert!((r.1 - r.0 - l / speed).abs() < if speed == 1.0 { 0.012 } else { 0.04 }, "{what}: {} s of {} are left", r.1 - r.0, l / speed);
                }
                let q = k.seq();
                let v = &q.audio[0].clips;
                assert_eq!((v.len(), v[0].start, v[0].src_in), (5, Time::ZERO, Time::ZERO), "{what}");
                assert!(v.windows(2).all(|w| w[0].end() == w[1].start), "{what}: no gap");
                for (i, c) in v.iter().enumerate() {
                    let (lo, hi) = c.source_range();
                    // what is kept in front of and behind what is said, in seconds of the timeline
                    let (front, behind) = ((TALK[i].0 - lo.secs()) / speed, (hi.secs() - TALK[i].1) / speed);
                    for (which, kept) in [("in front of", front), ("behind", behind)] {
                        if (i, which) != (0, "in front of") {
                            worst = worst.max((kept - pad).abs() - 0.25 * frame);
                            assert!((kept - pad).abs() <= 0.006 + 0.25 * frame && (kept - pad).abs() <= 0.02, "{what}: {kept} s are kept {which} sentence {i}");
                        }
                    }
                }
                let sum = (was.duration().secs() - q.audio[0].end().secs(), o["removed_s"].as_f64().unwrap());
                // (the music goes on to 40 s: the length of the timeline is its)
                assert!((q.video[0].end().secs() - (was.video[0].end().secs() - sum.1)).abs() < 1e-3, "{what}: {sum:?}");
                assert!((q.audio[0].end().secs() - q.video[0].end().secs()).abs() < frame, "{what}: the sound ends with the picture");
                assert_eq!(q.video[0].end().0 % rate.frame_dur().0, 0, "{what}: on the frames");
                k.undo();
                assert_eq!(k.seq(), was, "{what}: one step");
            }
        }
    }
    println!("beyond a quarter of a frame: {:.1} ms at most", worst * 1e3);
}
/// The other two ways: gaps in place of a ripple, and markers; with a second microphone and one that says something where the first is silent.
#[test]
fn silence_is_lifted_or_marked_on_all_that_is_linked() {
    let _g = ONE.lock();
    let k = kit("silence lifted");
    let q = k.seq();
    let (a, link) = (q.audio[0].clips[0].id, q.audio[0].clips[0].link);
    // a second microphone, on a track of its own, in the same link
    k.app
        .engine
        .doc
        .edit("second", "", |p| {
            let (id, tid) = (p.new_id(), p.new_id());
            let c = Arc::new(Clip { id, media: k.talk, link, dur: Time::SECOND * 20, ..Default::default() });
            p.seq_mut(k.seq)?.audio.push(Arc::new(Track { id: tid, kind: TrackKind::Audio, clips: vec![c], ..Default::default() }));
            Ok(())
        })
        .unwrap();
    let was = k.seq();
    let args = |action: &str| json!({"op": "remove_silence", "clips": [a], "min_silence": 0.8, "pad": 0.1, "action": action});
    let shape = |t: &TrackRef| t.clips.iter().map(|c| (c.start, c.dur, c.src_in)).collect::<Vec<_>>();
    let o = call(&k.app, "audio_process", args("lift"));
    let s = k.seq();
    assert_eq!((s.duration(), s.video[0].clips.len(), o["count"].as_u64()), (was.duration(), 5, Some(5)), "{o}");
    assert!(shape(&s.audio[2]) == shape(&s.audio[0]), "both sounds alike");
    k.in_step();
    assert_eq!(s.audio[1].clips, [k.music.clone()]);
    for (i, c) in s.audio[0].clips.iter().enumerate() {
        assert_eq!(c.start, c.src_in, "everything is where it was");
        // (the sound to the sample: what is found is within 6 ms)
        assert!(i == 0 || (c.start.secs() - (TALK[i].0 - 0.1)).abs() <= 0.0065 && c.start > s.audio[0].clips[i - 1].end(), "{i}: {}", c.start.secs());
        assert!((c.end().secs() - (TALK[i].1 + 0.1)).abs() <= 0.0065 || i == 4, "{i}: {}", c.end().secs());
    }
    k.undo();
    // marks: one on each, on the frames, with its length; the clips are the same
    call(&k.app, "audio_process", args("mark"));
    let m = k.seq();
    assert_eq!((m.markers.len(), m.audio.clone(), m.video.clone()), (5, was.audio.clone(), was.video.clone()));
    for (i, x) in m.markers.iter().enumerate() {
        let (from, to) = (TALK[i].1 + 0.1, if i == 4 { 20.0 } else { TALK[i + 1].0 - 0.1 });
        assert!(x.name == "silence" && x.t.0 % m.rate.frame_dur().0 == 0, "{x:?}");
        assert!((x.t.secs() - from).abs() <= 0.06 && ((x.t + x.dur).secs() - to).abs() <= 0.06, "{i}: {} to {}", x.t.secs(), (x.t + x.dur).secs());
    }
    k.undo();
    // deleted: one ripple for all three, whichever of them is named
    let video = was.video[0].clips[0].id;
    for id in [a, video, was.audio[2].clips[0].id] {
        call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [id], "min_silence": 0.8, "pad": 0.1, "action": "delete"}));
        let s = k.seq();
        assert!(s.audio[0].clips.len() == 5 && shape(&s.audio[2]) == shape(&s.audio[0]), "{id}");
        k.in_step();
        assert_eq!(s.audio[1].clips, [k.music.clone()]);
        k.undo();
    }
    assert_eq!(k.seq(), was);
    // a threshold above everything: all of it is silent; below everything: nothing is
    let o = call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "threshold": -90}));
    assert_eq!(o["count"], 0, "{o}");
    let o = call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "threshold": -1}));
    assert_eq!((o["count"].as_u64(), o["seconds"].as_f64()), (Some(1), Some(20.0)), "{o}");
    // what is shorter stays, in front of the first word and behind the last one too (0.5 and 1 s there)
    for (min, count) in [(0.3, 6), (0.6, 5), (1.2, 1), (2.6, 0)] {
        let o = call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "min_silence": min}));
        assert_eq!(o["count"], count, "{min}: {o}");
        if count == 1 {
            let f = &o["found"][0];
            assert!((f["start"].as_f64().unwrap() - 10.6).abs() < 0.05 && (f["end"].as_f64().unwrap() - 12.9).abs() < 0.05, "{f}");
        }
    }
    // seconds are those of the timeline: played twice as fast the same pauses are half as long
    call(&k.app, "speed", json!({"op": "set", "clips": [a], "speed": 2.0}));
    for (min, count) in [(0.6, 1), (0.4, 5), (0.15, 6)] {
        let o = call(&k.app, "audio_process", json!({"op": "remove_silence", "clips": [a], "min_silence": min, "pad": 0.05}));
        assert_eq!(o["count"], count, "twice as fast, {min}: {o}");
    }
}
#[test]
fn words_move_and_are_placed() {
    let _g = ONE.lock();
    let k = kit("move");
    k.listen();
    let before = bytes(&k.app);
    call(&k.app, "transcript", json!({"op": "move", "words": [15, 22], "before": 0}));
    assert_eq!(
        k.text(),
        "We had driven all night to see this. Before sunrise, the valley is completely silent. Um, the first light uh touches the summit. Out on the open sea, the wind never really stops. And we forgot what day it was."
    );
    k.in_sync();
    assert_eq!(k.seq().video[0].end(), Time::SECOND * 20);
    k.undo();
    call(&k.app, "transcript", json!({"op": "move", "words": [0, 6], "before": "end"}));
    assert!(k.text().ends_with("what day it was. Before sunrise, the valley is completely silent."), "{}", k.text());
    k.in_sync();
    k.undo();
    call(&k.app, "transcript", json!({"op": "move", "words": [23, 32], "before": 7}));
    assert!(
        k.text().starts_with("Before sunrise, the valley is completely silent. Out on the open sea, the wind never really stops. Um,"),
        "{}",
        k.text()
    );
    k.in_sync();
    k.undo();
    assert_eq!(bytes(&k.app), before);
    assert!(fails(&k.app, "transcript", json!({"op": "move", "words": [3, 6], "before": 5})).contains("there already"));
    // from the recording into the timeline
    let o = call(&k.app, "transcript", json!({"op": "place", "id": k.talk, "words": [33, 39], "at": 0, "handles": 0.2}));
    assert!(k.text().starts_with("And we forgot what day it was. Before"), "{}", k.text());
    let s = o["source"].as_array().unwrap();
    assert!((s[0].as_f64().unwrap() - 16.8).abs() < 0.05 && (s[1].as_f64().unwrap() - 19.2).abs() < 0.05, "{o}");
    k.undo();
    call(&k.app, "transcript", json!({"op": "place", "id": k.talk, "from": 0.5, "to": 3.0, "mode": "append"}));
    assert!(k.text().ends_with("And we forgot what day it was. Before sunrise, the valley is completely silent."));
}
/// What of which recording lies where, by track.
fn lies(q: &Sequence) -> Vec<Vec<(Id, Time, Time, Time)>> {
    q.video.iter().chain(&q.audio).map(|t| t.clips.iter().map(|c| (c.media, c.start, c.dur, c.src_in)).collect()).collect()
}
/// txt-edit: words put on the timeline are the stretch of the recording that says them, put there as the command for sources does it, inserted, written over
/// and at the end; what was said around it is as it was, and picture and sound keep to each other.
#[test]
fn placed_words_are_their_source() {
    let _g = ONE.lock();
    let k = kit("placed");
    k.listen();
    let start = k.seq();
    let all: Vec<&str> = ALL.split(' ').collect();
    for (words, at) in [((33, 39), 3.5), ((15, 22), 0.0), ((23, 23), 12.0), ((25, 27), 12.0), ((7, 14), 20.0)] {
        let said = all[words.0..=words.1].join(" ");
        for (mode, handles) in [("insert", 0.0), ("overwrite", 0.2), ("append", 0.05)] {
            let what = format!("{words:?} at {at}, {mode}");
            let mut args = json!({"op": "place", "id": k.talk, "words": [words.0, words.1], "mode": mode, "handles": handles});
            let mut own = json!({"mode": mode});
            if mode != "append" {
                (args["at"], own["at"]) = (json!(at), json!(at));
            }
            let o = call(&k.app, "transcript", args);
            let (a, b) = (o["source"][0].as_f64().unwrap(), o["source"][1].as_f64().unwrap());
            let now = lies(&k.seq());
            let text = k.text();
            // where its words begin and end, and as much around them as was asked for (and is no word)
            let w = &k.app.project().media[&k.talk].transcripts[0].words;
            let (from, to) = (w[words.0].start.secs(), w[words.1].end.secs());
            // (at most to the middle of the pause beside it)
            let lo = words.0.checked_sub(1).map_or(0.0, |i| (w[i].end.secs() + from) / 2.0);
            let hi = w.get(words.1 + 1).map_or(20.0, |n| (n.start.secs() + to) / 2.0);
            assert!((a - (from - handles).max(lo)).abs() < 0.002 && (b - (to + handles).min(hi)).abs() < 0.002, "{what}: {a} to {b}, said {from} to {to}");
            // the same as the command for sources
            k.undo();
            own["sources"] = json!([{"media": k.talk, "in": a, "out": b}]);
            call(&k.app, "place", own);
            assert_eq!(lies(&k.seq()), now, "{what}");
            k.undo();
            assert_eq!(k.seq(), start, "{what}");
            match mode {
                "append" => assert_eq!(text, format!("{ALL} {said}"), "{what}"),
                "insert" => {
                    // (the place is between two sentences)
                    let n = heard(&TALK).iter().filter(|w| w.end <= at).count();
                    assert_eq!(text, [&all[..n], &[said.as_str()], &all[n..]].concat().join(" "), "{what}");
                }
                _ => assert!(text.contains(&said), "{what}: {text}"),
            }
        }
    }
    // written over: what was there is not said any more, what is beside it is
    call(&k.app, "transcript", json!({"op": "place", "id": k.talk, "words": [33, 39], "mode": "overwrite", "at": 4.0, "handles": 0}));
    assert!(k.text().starts_with("Before sunrise, the valley is completely silent. And we forgot what day it was."), "{}", k.text());
    assert!(!k.text().contains("Um, the first") && k.text().ends_with("And we forgot what day it was."), "{}", k.text());
    assert_eq!(k.seq().duration(), start.duration());
}
/// Two recordings one behind the other: words are numbered through, taken out over the cut, moved from the one in front of the other; what is linked goes
/// with them, every cut lies in a pause.
#[test]
fn words_of_several_recordings() {
    let _g = ONE.lock();
    let k = kit("several");
    k.listen();
    const MORE: [(f64, f64, &str); 3] = [(0.5, 2.0, "Nobody had slept."), (3.0, 5.0, "Then the sun came up."), (6.5, 8.0, "It was cold.")];
    let path = record("several more.wav", &MORE, 9.0);
    call(&k.app, "media_import", json!({"paths": [path]}));
    let more = k.app.project().media.values().find(|m| m.name.starts_with("several more")).unwrap().id;
    let items: Vec<Value> = MORE.iter().map(|l| json!({"text": l.2, "start": l.0, "end": l.1})).collect();
    call(&k.app, "transcript", json!({"op": "import", "id": more, "items": items, "language": "en"}));
    call(&k.app, "place", json!({"sources": [{"media": more}], "mode": "overwrite", "at": 20.0, "audio_track": "A1"}));
    let more_text = "Nobody had slept. Then the sun came up. It was cold.";
    assert_eq!(k.text(), format!("{ALL} {more_text}"));
    let (start, before) = (k.seq(), bytes(&k.app));
    let sound = |k: &Kit| {
        let s = k.seq();
        assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
        assert_eq!(s.audio[1].clips, [k.music.clone()], "the music was touched");
        // the picture stands where the sound of its recording does
        let of = |t: &TrackRef, link: bool| t.clips.iter().filter(|c| (c.link != 0) == link).map(|c| (c.start, c.dur, c.src_in, c.link)).collect::<Vec<_>>();
        assert_eq!(of(&s.video[0], true), of(&s.audio[0], true));
        // no cut lies in a word, in either recording (a frame of grace)
        for c in &s.audio[0].clips {
            let w = &k.app.project().media[&c.media].transcripts[0].words;
            for (edge, at) in [("begins", c.src_in), ("ends", c.src_in + c.dur)] {
                let hit = w.iter().find(|w| at > w.start + ms(40) && at < w.end - ms(40));
                assert!(hit.is_none(), "a clip {edge} at {} in '{}'", at.secs(), hit.unwrap().text);
            }
        }
    };
    sound(&k);
    let all = format!("{ALL} {more_text}");
    let all: Vec<&str> = all.split(' ').collect();
    assert_eq!(all.len(), 51);
    // over the cut between the two: the last sentence of the one and the first of the other
    call(&k.app, "transcript", json!({"op": "delete", "words": [33, 42]}));
    sound(&k);
    assert_eq!(k.text(), [&all[..33], &all[43..]].concat().join(" "));
    k.undo();
    // several pieces of both at once
    call(&k.app, "transcript", json!({"op": "delete", "words": [[0, 6], 23, [40, 42], [48, 50]]}));
    sound(&k);
    assert_eq!(k.text(), [&all[7..23], &all[24..40], &all[43..48]].concat().join(" "));
    k.undo();
    // said in both
    let e = fails(&k.app, "transcript", json!({"op": "delete", "text": "was"}));
    assert!(e.contains("2 times"), "{e}");
    // a sentence of the second in front of the first, one of the first to the end, and back
    for (words, at) in [((43, 47), json!(0)), ((43, 47), json!(15)), ((7, 14), json!("end")), ((33, 42), json!(7)), ((0, 6), json!(43)), ((48, 50), json!(33))] {
        let what = format!("{words:?} to {at}");
        call(&k.app, "transcript", json!({"op": "move", "words": [words.0, words.1], "before": at}));
        sound(&k);
        let (moved, rest): (Vec<usize>, Vec<usize>) = (0..51).partition(|i| (words.0..=words.1).contains(i));
        let to = at.as_u64().map_or(rest.len(), |x| rest.iter().position(|r| *r as u64 == x).unwrap());
        let want: Vec<&str> = rest[..to].iter().chain(&moved).chain(&rest[to..]).map(|i| all[*i]).collect();
        assert_eq!(k.text(), want.join(" "), "{what}");
        let end = |q: &Sequence| q.audio[0].end();
        assert_eq!(end(&k.seq()), end(&start), "{what}: nothing is lost");
        k.undo();
        assert_eq!(bytes(&k.app), before, "{what}: one step");
    }
    // a stretch of the second in the middle of the first
    call(&k.app, "transcript", json!({"op": "place", "id": more, "words": [3, 7], "at": 8.0, "handles": 0.1}));
    assert_eq!(k.text(), [&all[..15], &all[43..48], &all[15..]].concat().join(" "));
    // the music of the kit is cut by an insert, as by every other: it is of the timeline
    assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
}
#[test]
fn a_rough_cut_on_paper() {
    let _g = ONE.lock();
    let k = kit("paper");
    k.listen();
    let o = call(
        &k.app,
        "transcript",
        json!({"op": "assemble", "name": "Story", "handles": 0.1, "spans": [{"id": k.talk, "words": [33, 39]}, {"id": format!("media:{}", k.talk), "words": [[0, 6]]}, {"id": k.talk, "from": 8.5, "to": 10.5}]}),
    );
    let p = k.app.project();
    let s = p.active().unwrap();
    assert_eq!((s.name.as_str(), s.audio[0].clips.len(), o["count"].as_u64()), ("Story", 3, Some(3)), "{o}");
    assert_eq!(
        k.text(),
        "And we forgot what day it was. Before sunrise, the valley is completely silent. We had driven all night to see this."
    );
    // order and lengths are those of the spans
    let want = [(16.9, 19.1), (0.4, 3.1), (8.5, 10.5)];
    let mut at = Time::ZERO;
    for (c, (a, b)) in s.audio[0].clips.iter().zip(want) {
        assert_eq!(c.start, at);
        assert!((c.src_in.secs() - a).abs() < 0.06 && (c.dur.secs() - (b - a)).abs() < 0.08, "{c:?}");
        at = c.end()
    }
    k.undo();
    assert_eq!(k.app.project().sequences.len(), 1);
    // a script: lines in its order, spelled nearly right
    let script = "# Opening\nAnna: We had driven all nite to see this.\n\nThe wind never really stops\nSomething nobody ever says at all\nbefore sunrise the valley is completely silent";
    let o = call(&k.app, "transcript", json!({"op": "assemble", "text": script}));
    assert_eq!((o["count"].as_u64(), o["not_found"].clone()), (Some(3), json!(["Opening", "Something nobody ever says at all"])), "{o}");
    assert_eq!(
        k.text(),
        "We had driven all night to see this. the wind never really stops. Before sunrise, the valley is completely silent."
    );
    let f = scratch("script.txt");
    std::fs::write(&f, "Nobody said it\n").unwrap();
    assert!(fails(&k.app, "transcript", json!({"op": "assemble", "path": f})).contains("none of the 1 lines"));
}
/// txt-paper-edit: a document from a file, over recordings of several rates: the parts lie in its order, each as long as its sentence with the handles (to
/// the frame), nothing between them; on a timeline of its own, which is as the first picture is, or behind what is on one that is there.
#[test]
fn a_rough_cut_of_several_recordings() {
    let _g = ONE.lock();
    let k = kit("papers");
    k.listen();
    // two more: one of another sample rate, one with a picture of another frame rate (offline: only its words are asked for)
    const MORE: [(f64, f64, &str); 3] = [(0.5, 2.0, "Nobody had slept."), (3.0, 5.0, "Then the sun came up over the ridge."), (6.5, 8.0, "It was cold.")];
    let path = scratch("papers more.wav");
    pn_audio::offline::write_wav(&path, 44100, 1, 16, &voice(9.0, &[(0.5, 2.0), (3.0, 5.0), (6.5, 8.0)], 44100)).unwrap();
    call(&k.app, "media_import", json!({"paths": [path]}));
    let more = k.app.project().media.values().find(|m| m.name.starts_with("papers more")).unwrap().id;
    let film = k
        .app
        .engine
        .doc
        .edit("film", "", |p| {
            let d = Time::SECOND * 12;
            let video = vec![VideoStream { codec: "h264".into(), width: 1280, height: 720, rate: FrameRate::new(30000, 1001), frames: 359, duration: d, par: 1.0, ..Default::default() }];
            let audio = vec![AudioStream { sample_rate: 48000, channels: 2, duration: d, ..Default::default() }];
            Ok(p.add_media(MediaItem { name: "film30".into(), path: "/film30.mov".into(), offline: true, info: MediaInfo { duration: d, video, audio, ..Default::default() }, ..Default::default() }))
        })
        .unwrap();
    let import = |id: Id, v: &[(f64, f64, &str)]| {
        let items: Vec<Value> = v.iter().map(|l| json!({"text": l.2, "start": l.0, "end": l.1})).collect();
        call(&k.app, "transcript", json!({"op": "import", "id": id, "items": items, "language": "en"}))
    };
    import(more, &MORE);
    import(film, &[(1.0, 3.0, "I looked down from the pass."), (4.0, 6.0, "There were lights everywhere."), (11.0, 12.0, "That was all.")]);
    let before = bytes(&k.app);
    // (recording, its seconds, what is said)
    let want = [
        (film, 4.0, 6.0, "There were lights everywhere."),
        (k.talk, 8.5, 10.5, "We had driven all night to see this."),
        (more, 3.0, 5.0, "Then the sun came up over the ridge."),
        (film, 11.0, 12.0, "That was all."),
        (k.talk, 17.0, 19.0, "And we forgot what day it was."),
        (more, 0.5, 2.0, "Nobody had slept."),
    ];
    let document = "# 第一场\r\n\r\n- There were lights everywhere.\r\nAnna: We had driven all night to see this\r\n(she laughs)\r\n> Then the sun came up, over the ridge!\r\nThat was all\r\n* and we forgot what day it was\r\nNobody had slept";
    let f = scratch("papers.txt");
    std::fs::write(&f, document).unwrap();
    let parts = |q: &Sequence, from: usize, handles: f64, what: &str| {
        let v = &q.audio[0].clips[from..];
        assert_eq!(v.len(), want.len(), "{what}");
        let frame = q.rate.frame_dur();
        let mut at = v[0].start;
        for (c, (media, a, b, t)) in v.iter().zip(want) {
            let (lo, hi) = c.source_range();
            assert_eq!((c.media, c.start), (media, at), "{what}: '{t}' lies at {}", c.start.secs());
            // the end of a recording is the end of its handle
            let len = if media == film { 12.0 } else if media == more { 9.0 } else { 20.0 };
            let (x, y) = ((a - handles).max(0.0), (b + handles).min(len));
            assert!((lo.secs() - x).abs() <= frame.secs() && (hi.secs() - y).abs() <= frame.secs() + 1e-3, "{what}: '{t}' is {} to {}, not {x} to {y}", lo.secs(), hi.secs());
            // its picture with it
            let v: Vec<_> = q.video[0].clips.iter().filter(|v| v.link == c.link && v.link != 0).map(|v| (v.media, v.start, v.dur, v.src_in)).collect();
            assert_eq!(v, if media == film { vec![(c.media, c.start, c.dur, c.src_in)] } else { vec![] }, "{what}: '{t}'");
            at = c.end();
        }
        let said: Vec<&str> = want.iter().map(|w| w.3).collect();
        let all = pn_speech::timeline::said(&k.app.project(), q, true);
        let n = heard(&[(0.0, 1.0, &said.join(" "))]).len();
        assert_eq!(pn_speech::timeline::text(&all[all.len() - n..]), said.join(" "), "{what}");
        assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
    };
    for handles in [0.0, 0.1, 0.4] {
        let what = format!("handles {handles}");
        let o = call(&k.app, "transcript", json!({"op": "assemble", "path": f, "handles": handles, "name": "Cut"}));
        assert_eq!((o["count"].as_u64(), o["not_found"].clone()), (Some(6), json!(["第一场"])), "{o}");
        let q = k.app.project().active().unwrap().clone();
        assert_eq!((q.name.as_str(), q.width, q.height, q.rate), ("Cut", 1280, 720, FrameRate::new(30000, 1001)), "as the first picture");
        parts(&q, 0, handles, &what);
        let sum: f64 = o["parts"].as_array().unwrap().iter().map(|p| p["source"][1].as_f64().unwrap() - p["source"][0].as_f64().unwrap()).sum();
        assert!((q.duration().secs() - sum).abs() < 6.0 * q.rate.frame_dur().secs(), "{what}: {sum} s of sources, {} s", q.duration().secs());
        k.undo();
        assert_eq!(bytes(&k.app), before, "one step");
    }
    // behind what is there
    let was = k.seq();
    call(&k.app, "transcript", json!({"op": "assemble", "path": f, "handles": 0.1, "timeline": "cut"}));
    let q = k.seq();
    assert!(q.audio[0].clips[0] == was.audio[0].clips[0] && q.video[0].clips[0] == was.video[0].clips[0] && q.audio[1].clips == was.audio[1].clips);
    assert_eq!(q.audio[0].clips[1].start, was.duration().max(was.audio[0].end()).min(q.audio[0].clips[1].start));
    parts(&q, 1, 0.1, "behind");
    k.undo();
    // the same by spans, with a part of a recording (a subclip keeps its limits)
    let o = call(&k.app, "media_subclip", json!({"op": "create", "id": format!("media:{}", k.talk), "in": 8.3, "out": 10.7}));
    call(&k.app, "transcript", json!({"op": "assemble", "spans": [{"id": film, "words": [6, 9]}, {"id": o["id"], "words": [15, 22]}, {"id": more, "from": 3.0, "to": 5.0}], "handles": 1.0}));
    let q = k.app.project().active().unwrap().clone();
    let v: Vec<(f64, f64)> = q.audio[0].clips.iter().map(|c| c.source_range()).map(|(a, b)| (a.secs(), b.secs())).collect();
    let near = |x: (f64, f64), y: (f64, f64)| (x.0 - y.0).abs() < 0.05 && (x.1 - y.1).abs() < 0.05;
    // (a second of handles reaches to the middle of the pause, and not out of the subclip)
    assert!(v.len() == 3 && near(v[0], (3.5, 7.0)) && near(v[1], (8.3, 10.7)) && near(v[2], (3.0, 5.0)), "{v:?}");
    k.undo();
    // a subclip alone: it says what is said in it and nothing else
    k.app.engine.doc.edit("alone", "", |p| Ok(p.media_mut(k.talk)?.transcripts.clear())).unwrap();
    let o = call(&k.app, "transcript", json!({"op": "assemble", "text": "We had driven all night to see this\nAnd we forgot what day it was", "handles": 1.0}));
    assert_eq!((o["count"].as_u64(), o["not_found"].clone()), (Some(1), json!(["And we forgot what day it was"])), "{o}");
    let q = k.app.project().active().unwrap().clone();
    let (a, b) = q.audio[0].clips[0].source_range();
    assert!(near((a.secs(), b.secs()), (8.3, 10.7)), "{} to {}", a.secs(), b.secs());
}
#[test]
fn voices_are_told_apart() {
    let _g = ONE.lock();
    let k = kit("voices");
    k.listen();
    let o = call(&k.app, "transcribe", json!({"op": "speakers", "ids": [k.talk], "count": 1}));
    assert_eq!(o["transcripts"][0]["speakers"].as_array().unwrap().len(), 1, "one voice: {o}");
    let t = k.app.project().media[&k.talk].transcripts[0].clone();
    assert!(t.words.iter().all(|w| w.speaker == 1) && t.speakers[0].label != LabelColor::None);
    assert!(fails(&k.app, "transcribe", json!({"op": "speakers", "ids": [k.talk], "count": 99})).contains("32"));
}

/// txt-speakers: one person's words alone, read and searched, by number or name, with the numbers that the words have among all; marks for theirs only; a number
/// that is two people in two recordings is not taken for one.
#[test]
fn words_of_one_speaker() {
    let _g = ONE.lock();
    let k = kit("one speaker");
    k.listen();
    let e = fails(&k.app, "transcript", json!({"op": "get", "speaker": 1}));
    assert!(e.contains("nobody called 1") && e.contains("op=speakers"), "{e}");
    for (n, words, name) in [(1, [0, 14], "Anna"), (2, [15, 32], "Bo"), (1, [33, 39], "Anna")] {
        call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": n, "words": words, "name": name}));
    }
    let all: Vec<&str> = ALL.split(' ').collect();
    let (anna, bo) = ([&all[..15], &all[33..]].concat().join(" "), all[15..33].join(" "));
    let text = |a: Value| call(&k.app, "transcript", a)["text"].as_str().unwrap().replace('\n', " ");
    for (who, want) in [(json!({"speaker": 1}), &anna), (json!({"speaker": 2}), &bo), (json!({"name": "anna"}), &anna), (json!({"name": "BO"}), &bo)] {
        for scope in [json!({}), json!({"ids": [k.talk]})] {
            let mut a = json!({"op": "get"});
            for x in [&who, &scope] {
                a.as_object_mut().unwrap().extend(x.as_object().unwrap().clone());
            }
            let of = |o: &Value| if scope["ids"].is_array() { o["transcripts"][0].clone() } else { o.clone() };
            let mut b = a.clone();
            b["detail"] = json!("text");
            assert_eq!(of(&call(&k.app, "transcript", b))["text"].as_str().unwrap().replace('\n', " "), *want, "{a}");
            let mut b = a.clone();
            b["detail"] = json!("words");
            let o = of(&call(&k.app, "transcript", b));
            let w = o["words"].as_array().unwrap();
            // the numbers are those among all words
            assert_eq!(w.iter().map(|w| all[w["i"].as_u64().unwrap() as usize]).collect::<Vec<_>>().join(" "), *want, "{a}");
            assert_eq!(o["count"], 40, "{a}");
            let o = of(&call(&k.app, "transcript", a.clone()));
            let s = o["sentences"].as_array().unwrap();
            let said: Vec<String> = s.iter().map(|s| all[s["words"][0].as_u64().unwrap() as usize..=s["words"][1].as_u64().unwrap() as usize].join(" ")).collect();
            assert_eq!(said.join(" "), *want, "{a}");
            assert!(s.iter().zip(&said).all(|(s, t)| s["text"] == json!(t) && s["speaker"] == json!(if want == &bo { "Bo" } else { "Anna" })), "{o}");
        }
    }
    // a part of it; a part in which somebody else speaks
    assert_eq!(text(json!({"op": "get", "detail": "text", "name": "Anna", "words": [10, 20]})), all[10..15].join(" "));
    assert_eq!(text(json!({"op": "get", "detail": "text", "name": "Anna", "words": [16, 20]})), "");
    // searched: as the truth has it
    let hits = |a: Value| -> Vec<u64> {
        let mut a = a;
        (a["op"], a["query"]) = (json!("search"), json!("the"));
        call(&k.app, "transcript", a)["hits"].as_array().unwrap().iter().map(|h| h["words"][0].as_u64().unwrap()).collect()
    };
    let the: Vec<u64> = (0..40).filter(|i| all[*i].trim_matches(['.', ',']).eq_ignore_ascii_case("the")).map(|i| i as u64).collect();
    let of = |bo: bool| the.iter().copied().filter(|i| (15..33).contains(i) == bo).collect::<Vec<_>>();
    assert!(!of(true).is_empty() && !of(false).is_empty());
    for place in ["media", "timeline"] {
        assert_eq!(hits(json!({"in": place, "speaker": 2})), of(true), "{place}");
        assert_eq!(hits(json!({"in": place, "name": "anna"})), of(false), "{place}");
        assert_eq!(hits(json!({"in": place})), the, "{place}");
    }
    let o = call(&k.app, "transcript", json!({"op": "search", "query": "the", "in": "timeline", "name": "Bo", "mark": true}));
    assert_eq!((o["marked"].as_u64(), k.seq().markers.len()), (Some(of(true).len() as u64), of(true).len()), "{o}");
    k.undo();
    let e = fails(&k.app, "transcript", json!({"op": "search", "query": "the", "name": "Cem"}));
    assert!(e.contains("cem") && e.contains("Anna, Bo"), "{e}");
    assert!(fails(&k.app, "transcript", json!({"op": "get", "speaker": 1, "name": "Anna"})).contains("not both"));
    // another recording, in which 1 is somebody else
    let path = record("one speaker more.wav", &[(0.5, 2.0, "x")], 4.0);
    call(&k.app, "media_import", json!({"paths": [path]}));
    let more = k.app.project().media.values().find(|m| m.name.starts_with("one speaker more")).unwrap().id;
    call(&k.app, "transcript", json!({"op": "import", "id": more, "items": [{"text": "So the sun rose.", "start": 0.5, "end": 2}], "language": "en"}));
    call(&k.app, "transcript", json!({"op": "speaker", "id": more, "speaker": 1, "words": [0, 3], "name": "Cem"}));
    let e = fails(&k.app, "transcript", json!({"op": "search", "query": "the", "in": "media", "speaker": 1}));
    assert!(e.contains("anna and cem") && e.contains("name"), "{e}");
    assert_eq!(call(&k.app, "transcript", json!({"op": "search", "query": "the", "in": "media", "name": "cem"}))["count"], 1);
    assert_eq!(call(&k.app, "transcript", json!({"op": "search", "query": "the", "in": "media", "speaker": 1, "ids": [more]}))["count"], 1);
    assert_eq!(hits(json!({"in": "timeline", "name": "anna"})), of(false), "and the timeline says what it did");
}
/// Who speaks is written into files of captions, in the way of each format; a name that captions have already is not there twice; without names nothing is.
#[test]
fn files_say_who_speaks() {
    let _g = ONE.lock();
    let k = kit("who speaks");
    k.listen();
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let file = |k: &Kit, ext: &str, a: Value| -> String {
        let f = scratch(&format!("who.{ext}"));
        // (of an earlier run: not Pounce's own for this one)
        let _ = std::fs::remove_file(&f);
        let mut a = a;
        (a["op"], a["path"], a["overwrite"]) = (json!("export"), json!(f), json!(true));
        call(&k.app, "subtitle", a);
        std::fs::read_to_string(f).unwrap()
    };
    let _ = std::fs::remove_file(scratch("who.vtt"));
    let e = fails(&k.app, "subtitle", json!({"op": "export", "path": scratch("who.vtt"), "speakers": "name", "overwrite": true}));
    assert!(e.contains("do not say who speaks"), "{e}");
    call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": 1, "words": [0, 22], "name": "Anna & Co"}));
    call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": 2, "words": [23, 39], "name": "Bo"}));
    assert!(fails(&k.app, "subtitle", json!({"op": "export", "path": scratch("who.vtt"), "speakers": "color", "overwrite": true})).contains("style"));
    let q = k.seq();
    let want: Vec<(&str, String)> = q.subs[0].clips.iter().map(|c| (if c.start < ms(12000) { "Anna & Co" } else { "Bo" }, c.gen_params.text("text").to_string())).collect();
    assert!(want.iter().any(|w| w.0 == "Bo") && want[0].0 != "Bo");
    let check = |k: &Kit, what: &str| {
        let t = file(k, "vtt", json!({"speakers": "name"}));
        for (who, text) in &want {
            assert!(t.contains(&format!("<v {}>{}</v>", who.replace('&', "&amp;"), text)), "{what}, vtt: {who}: {text}\n{t}");
        }
        let t = file(k, "srt", json!({"speakers": "name"}));
        for (who, text) in &want {
            assert!(t.contains(&format!("\n{who}: {text}\n")), "{what}, srt: {t}");
        }
        assert!(!t.contains(&format!("{0}: {0}:", want[0].0)), "{what}: {t}");
        let t = file(k, "txt", json!({"speakers": "name"}));
        assert!(want.iter().all(|(who, text)| t.contains(&format!("{who}: {text}"))) && !t.contains("Bo: Bo:"), "{what}, txt: {t}");
        let t = file(k, "ass", json!({"speakers": "name"}));
        let lines: Vec<&str> = t.lines().filter(|l| l.starts_with("Dialogue:")).collect();
        assert_eq!(lines.len(), want.len());
        for (l, (who, _)) in lines.iter().zip(&want) {
            assert_eq!(l.split(',').nth(4), Some(*who), "{what}, ass: {l}");
        }
        assert!(!lines[0].contains("Anna & Co: "), "{what}: {}", lines[0]);
    };
    check(&k, "plain");
    for ext in ["vtt", "srt", "txt", "ass"] {
        let t = file(&k, ext, json!({}));
        assert!(!t.contains("Anna") && !t.contains("Bo:") && t == file(&k, ext, json!({"speakers": "none"})), "{ext}: {t}");
    }
    // captions that have the names already
    call(&k.app, "subtitle", json!({"op": "from_speech", "speakers": "name"}));
    assert!(k.seq().subs[0].clips[0].gen_params.text("text").starts_with("Anna & Co: "));
    let with: Vec<String> = k.seq().subs[0].clips.iter().map(|c| c.gen_params.text("text").to_string()).collect();
    let t = file(&k, "vtt", json!({"speakers": "name"}));
    assert!(t.contains("<v Anna &amp; Co>Before") && !t.contains("Anna &amp; Co: ") && t.matches("<v ").count() == with.len(), "{t}");
    let t = file(&k, "srt", json!({"speakers": "name"}));
    assert!(t.contains("\nAnna & Co: Before") && !t.contains("Anna & Co: Anna"), "{t}");
}

// ------------------------------------------------------------------ captions
#[test]
fn captions_from_speech() {
    let _g = ONE.lock();
    let k = kit("captions");
    k.listen();
    let before = bytes(&k.app);
    let o = call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let s = k.seq();
    let t = &s.subs[0];
    assert_eq!((t.language.as_str(), o["track"].as_str(), o["count"].as_u64()), ("en", Some("S1"), Some(t.clips.len() as u64)), "{o}");
    let text: Vec<String> = t.clips.iter().map(|c| c.gen_params.text("text").replace('\n', " ")).collect();
    assert_eq!(text.join(" "), ALL);
    let h = heard(&TALK);
    for c in &t.clips {
        assert!(c.gen_params.text("text").lines().all(|l| l.chars().count() <= 42));
        // it begins with its first word and stays until its last one has been said
        let first = h.iter().find(|h| h.text == c.words[0].text && (c.start.secs() - h.start).abs() <= 0.12);
        assert!(first.is_some(), "{c:?}");
        let last = c.words.last().unwrap();
        assert!(c.end() >= c.start + last.t + last.dur - ms(120), "{c:?}");
    }
    let o = call(&k.app, "subtitle", json!({"op": "check"}));
    assert_eq!(o["count"], 0, "{o}");
    // again replaces, not beside
    call(&k.app, "subtitle", json!({"op": "from_speech", "rules": {"max_chars": 24, "max_lines": 1}}));
    assert_eq!(
        (
            k.seq().subs.len(),
            k.seq().subs[0]
                .clips
                .iter()
                .all(|c| !c.gen_params.text("text").contains('\n') && c.gen_params.text("text").chars().count() <= 24)
        ),
        (1, true)
    );
    k.undo();
    k.undo();
    assert_eq!(bytes(&k.app), before);
    assert!(fails(&k.app, "subtitle", json!({"op": "from_speech", "rules": {"max_chars": 1}})).contains("max_chars"));
    assert!(fails(&k.app, "subtitle", json!({"op": "from_speech", "rules": {"nonsense": 1}})).contains("nonsense"));
    assert!(fails(&k.app, "subtitle", json!({"op": "from_speech", "from": 10.6, "to": 12.9})).contains("nobody"));
    // only a part, with names of speakers
    call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": 1, "words": [0, 14], "name": "Anna"}));
    call(&k.app, "transcript", json!({"op": "speaker", "id": k.talk, "speaker": 2, "words": [15, 39], "name": "Bo"}));
    let o = call(&k.app, "subtitle", json!({"op": "from_speech", "from": 0, "to": 11, "speakers": "name"}));
    let v: Vec<&str> = o["subtitles"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap()).collect();
    assert!(v[0].starts_with("Anna: Before") && v.last().unwrap().replace('\n', " ").starts_with("Bo: We had"), "{v:?}");
    call(&k.app, "subtitle", json!({"op": "from_speech", "speakers": "color"}));
    let c = |i: usize| k.seq().subs[0].clips[i].gen_params.value(schemas::title(), "color", Time::ZERO);
    assert_ne!(c(0), c(k.seq().subs[0].clips.len() - 1));
    // looks: each is complete, so that one after the other leaves nothing of the first
    for look in ["pop", "boxed", "karaoke", "plain", "field", "build", "highlight"] {
        call(&k.app, "subtitle", json!({"op": "style", "preset": look}));
        let s = k.seq();
        let shown = |id: &str| pn_render::titles::params(&s, &s.subs[0].clips[0]).value(schemas::title(), id, Time::ZERO)[0];
        assert_eq!((shown("box") > 0.5, shown("size")), (look == "boxed", 46.0), "{look}");
        assert_eq!(shown("word_anim") > 0.5, !matches!(look, "boxed" | "plain"), "{look}");
    }
    // the words of a caption light up when they are said
    call(&k.app, "subtitle", json!({"op": "style", "values": {"word_anim": "highlight"}}));
    let k2 = &k.seq().subs[0].clips[0];
    let w = k2.words[2].clone();
    assert_eq!(pn_render::titles::words::lit(&k2.words, w.t + w.dur / 2), Some(2));
}
/// sub-auto over the languages: what is said, the characters of a line (full-width ones count 1 and half-width ones a half where `wide`), what can be read
/// in a second, and the punctuation that captions of it do not have.
type Spoken = (&'static str, usize, f64, bool, &'static str, &'static [(f64, f64, &'static str)]);
const SPOKEN: [Spoken; 9] = [
    ("en", 42, 20.0, false, "", &[
        (0.5, 3.4, "Before sunrise, the valley is completely silent."),
        (4.0, 9.6, "The first light touches the summit, and for a few short minutes everything turns to gold, even the road."),
        (10.2, 13.0, "We had driven all night (through snow) to see this."),
        (13.2, 15.4, "Nobody spoke: \"Look,\" she said."),
        (17.5, 20.0, "Then it was over."),
    ]),
    ("zh-Hans", 16, 9.0, true, "，。；：", &[
        (0.5, 3.45, "日出 之前， 山谷 里 一片 寂静。"),
        (4.85, 10.21, "第一缕 光 落在 山顶， 短短 几分钟， 一切 都 变成 了 金色； 连 路 也 是。"),
        (11.0, 15.6, "我们 用 Zf 拍 了 120 帧 的 画面， 为了 《这一刻》 开 了 一整夜 的 车。"),
        (16.0, 18.4, "她 说： “你 看！” 没有 人 说话。"),
        // (33 characters without a pause: two lines of 17 and 16, if a line could hold 17)
        (19.0, 25.0, "在 开阔 的 海面 上 风 从来 不会 真正 停下来 而 我们 已经 习惯 了 这样 的 生活 和 声音。"),
    ]),
    ("ja", 13, 8.0, true, "", &[
        (0.5, 3.6, "日の出 の 前、 谷 は 静まり返って います。"),
        (4.4, 10.6, "最初 の 光 が 頂 に 触れ、 ほんの 数分 だけ、 すべて が 金色 に 変わります。"),
        (11.2, 15.0, "この 瞬間 の ため に、 一晩中 車 を 走らせました。"),
        (15.4, 17.6, "「見て！」と 彼女 は 言った。"),
        // (29: 15 and 14)
        (18.4, 24.0, "この 広い 海 の 上 で は 風 が 本当 に 止む こと は 一度 も なかった の です。"),
    ]),
    ("ko", 16, 12.0, true, "", &[
        (0.5, 3.4, "해가 뜨기 전, 계곡은 완전히 고요합니다."),
        (4.2, 9.4, "첫 빛이 정상에 닿으면 몇 분 동안 모든 것이 금빛으로 변합니다."),
        (10.0, 13.6, "우리는 이것을 보려고 밤새 120 킬로미터를 달렸습니다."),
    ]),
    ("fr", 42, 17.0, false, "", &[
        (0.5, 3.8, "Avant l'aube, la vallée est tout à fait silencieuse."),
        (4.5, 11.4, "La première lumière touche le sommet et, pendant quelques minutes, tout devient doré, même les 12\u{202f}000 mètres."),
        (12.0, 15.8, "Nous avions roulé toute la nuit pour voir ça\u{a0}!"),
        // (57 characters in 2.2 s: it has to stay longer than it is said)
        (18.0, 20.2, "Personne ne disait rien, et le vent ne s'arrêtait jamais."),
    ]),
    ("de", 42, 17.0, false, "", &[
        (0.5, 3.9, "Vor Sonnenaufgang ist das Tal vollkommen still."),
        (4.5, 12.4, "Das erste Licht berührt den Gipfel, und für ein paar Minuten wird alles golden, sogar die Donaudampfschifffahrtsgesellschaft."),
        (13.0, 16.4, "Wir waren die ganze Nacht gefahren, um das zu sehen."),
    ]),
    ("es", 42, 17.0, false, "", &[
        (0.5, 3.6, "Antes del amanecer, el valle está en silencio."),
        (4.2, 10.8, "La primera luz toca la cima y, durante unos minutos, todo se vuelve dorado, incluso el camino."),
        (11.4, 14.6, "¿Lo ves? Condujimos toda la noche para esto."),
    ]),
    ("it", 42, 17.0, false, "", &[
        (0.5, 3.8, "Prima dell'alba la valle è completamente silenziosa."),
        (4.4, 11.2, "La prima luce tocca la cima e, per pochi minuti, tutto diventa d'oro, persino la strada."),
        (11.8, 15.2, "Avevamo guidato tutta la notte per vederlo."),
    ]),
    ("ru", 42, 17.0, false, "", &[
        (0.5, 3.4, "Перед рассветом в долине совершенно тихо."),
        (4.0, 10.6, "Первый свет касается вершины, и на несколько минут всё становится золотым, даже дорога."),
        (11.2, 14.6, "Мы ехали всю ночь, чтобы это увидеть."),
    ]),
];
/// sub-auto: in every one of nine languages, at three rates, of a clip that begins in the middle of a timeline and of its recording: the captions say
/// every word once and nothing else, in lines that are not too long, not too fast to be read, apart from each other, with the punctuation of the language;
/// each begins within 120 ms of its first word and does not go before its last one is said.
#[test]
fn captions_by_the_rules_of_every_language() {
    let _g = ONE.lock();
    nothing_kept();
    for (n, (lang, chars, cps, wide, without, lines)) in SPOKEN.into_iter().enumerate() {
        let rate = [FrameRate::new(24, 1), FrameRate::new(25, 1), FrameRate::new(30000, 1001)][n % 3];
        let path = record(&format!("lang-{lang}.wav"), lines, 28.0);
        let app = App::new(Engine::new());
        call(&app, "project", json!({"op": "new"}));
        call(&app, "media_import", json!({"paths": [path]}));
        let id = app.project().media.values().next().unwrap().id;
        use_recogniser(Arc::new(Script::new(lang, heard(lines))));
        call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": lang}));
        call(&app, "timeline", json!({"op": "create", "name": "t", "rate": rate.to_string(), "size": [1920, 1080]}));
        let (from, at) = (rate.from_frame(6), rate.from_frame(50));
        call(&app, "place", json!({"source": {"media": id, "in": "6f", "out": "27.8s"}, "mode": "overwrite", "at": "50f"}));
        let o = call(&app, "subtitle", json!({"op": "from_speech"}));
        let s = app.project().active().unwrap().clone();
        let clips = &s.subs[0].clips;
        assert_eq!((o["language"].as_str(), s.subs[0].language.as_str(), s.rate), (Some(lang), lang, rate));
        // every word once, in its order, and what is not written of them
        let words = heard(lines);
        let bare = |t: &str| t.chars().filter(|c| !c.is_whitespace() && !without.contains(*c)).collect::<String>();
        let said: String = clips.iter().map(|c| bare(c.gen_params.text("text"))).collect();
        assert_eq!(said, bare(&words.iter().map(|w| w.text.as_str()).collect::<String>()), "{lang}");
        assert!(clips.len() >= lines.len(), "{lang}: {} captions", clips.len());
        if !wide || lang == "ko" {
            let flat: Vec<String> = clips.iter().map(|c| c.gen_params.text("text").replace('\n', " ")).collect();
            assert_eq!(flat.join(" "), words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), "{lang}: the spaces between words");
        }
        let half = |c: char| c.is_ascii() || matches!(c, '“' | '”');
        let room = |t: &str| t.chars().map(|c| if wide && half(c) { 0.5 } else { 1.0 }).sum::<f64>();
        let on = |t: f64| at.secs() + (t - from.secs());
        let mut k = 0;
        for (i, c) in clips.iter().enumerate() {
            let text = c.gen_params.text("text");
            let what = format!("{lang} {i} {text:?}");
            assert!(text.lines().count() <= 2 && text.lines().all(|l| room(l) <= chars as f64 && l == l.trim() && !l.contains("  ")), "{what}");
            // a line begins with nothing that closes and ends with nothing that opens
            for l in text.lines() {
                assert!(!l.starts_with(['，', '。', '、', '！', '”', '」', '》', ')', ',', '.', '!', '?']), "{what}");
                assert!(!l.ends_with(['“', '「', '《', '(', '¿']), "{what}");
            }
            assert!(!text.contains(|c: char| without.contains(c)), "{what}");
            assert_eq!((s.rate.snap_down(c.start), s.rate.snap_down(c.end())), (c.start, c.end()), "{what}: on frames");
            let dur = c.dur.secs();
            let read = text.lines().map(room).sum::<f64>();
            assert!(read / dur <= cps + 0.01, "{what}: {:.2} a second in {dur:.2} s", read / dur);
            assert!(dur >= 5.0 / 6.0 - s.rate.frame_dur().secs() && dur <= 7.0 + s.rate.frame_dur().secs(), "{what}: {dur}");
            if let Some(next) = clips.get(i + 1) {
                assert!(s.rate.to_frame(next.start - c.end()) >= 2, "{what}: {} frames", s.rate.to_frame(next.start - c.end()));
            }
            // its own words, at their times
            let count = c.words.len();
            let own = &words[k..k + count];
            assert_eq!(bare(&own.iter().map(|w| w.text.as_str()).collect::<String>()), bare(text), "{what}");
            let (first, last) = (on(own[0].start), on(own[count - 1].end));
            assert!((c.start.secs() - first).abs() <= 0.12, "{what}: begins at {:.3}, the word at {first:.3}", c.start.secs());
            assert!(c.end().secs() >= last - 0.12 && c.end().secs() <= last + 1.2, "{what}: ends at {:.3}, the word at {last:.3}", c.end().secs());
            for (w, h) in c.words.iter().zip(own) {
                let is = (c.start - c.local_time(c.start) + w.t).secs();
                assert!((is - on(h.start)).abs() <= 0.12, "{what}: {} at {is:.3}, heard at {:.3}", w.text, on(h.start));
            }
            k += count
        }
        assert_eq!(k, words.len(), "{lang}");
        assert_eq!(call(&app, "subtitle", json!({"op": "check"}))["count"], 0, "{lang}");
        println!("{lang} at {rate}: {:?}", clips.iter().map(|c| c.gen_params.text("text")).collect::<Vec<_>>());
    }
}
#[test]
fn captions_are_edited() {
    let _g = ONE.lock();
    let k = kit("edited");
    k.listen();
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let list =
        |k: &Kit| k.seq().subs[0].clips.iter().map(|c| (c.id, c.gen_params.text("text").to_string(), c.start, c.end())).collect::<Vec<_>>();
    let all = list(&k);
    let (first, text) = (all[0].0, all[0].1.replace('\n', " "));
    assert_eq!(text, "Before sunrise, the valley is completely silent.");
    // split where a word is said: the parts have their own words
    let o = call(&k.app, "subtitle", json!({"op": "split", "clips": [first], "at": 1.3}));
    let v = o["subtitles"].as_array().unwrap();
    assert_eq!(
        (v[0]["text"].as_str(), v[1]["text"].as_str(), v[1]["start"]["s"].as_f64()),
        (Some("Before sunrise,"), Some("the valley is completely silent."), Some(1.32)),
        "{o}"
    );
    let c = k.seq().subs[0].clips[1].clone();
    assert_eq!((c.words.len(), c.words[0].text.as_str(), c.local_time(c.start) <= c.words[0].t), (5, "the", true));
    // and together again as they were
    let ids: Vec<Id> = list(&k)[..2].iter().map(|c| c.0).collect();
    call(&k.app, "subtitle", json!({"op": "merge", "clips": ids}));
    assert_eq!(list(&k), all);
    assert_eq!(k.seq().subs[0].clips[0].words.len(), 7);
    // without words: at the best place in the text
    call(&k.app, "subtitle", json!({"op": "add", "text": "第一缕光落在山顶，短短几分钟。", "at": 20, "dur": 4}));
    let zh = list(&k).last().unwrap().0;
    let o = call(&k.app, "subtitle", json!({"op": "split", "clips": [zh]}));
    assert_eq!(o["subtitles"][0]["text"], "第一缕光落在山顶，", "{o}");
    let o = call(&k.app, "subtitle", json!({"op": "split", "clips": [zh], "index": 4}));
    assert_eq!((o["subtitles"][0]["text"].as_str(), o["subtitles"][1]["text"].as_str()), (Some("第一缕光"), Some("落在山顶，")));
    assert!(fails(&k.app, "subtitle", json!({"op": "split", "clips": [zh], "index": 0})).contains("one side"));
    // times: no overlap, no negative ones
    let v = list(&k);
    let e = fails(&k.app, "subtitle", json!({"op": "set", "clips": [v[0].0], "end": v[1].2.secs() + 0.5}));
    assert!(e.contains("over"), "{e}");
    assert!(fails(&k.app, "subtitle", json!({"op": "shift", "by": -5})).contains("before the timeline"));
    call(&k.app, "subtitle", json!({"op": "shift", "clips": [v[1].0], "by": "5f", "ripple": true}));
    let n = list(&k);
    assert_eq!((n[0].2, n[1].2 - v[1].2, n.last().unwrap().2 - v.last().unwrap().2), (v[0].2, ms(200), ms(200)));
    k.undo();
    // to what is said, to the edits
    call(&k.app, "subtitle", json!({"op": "set", "clips": [v[2].0], "start": v[2].2.secs() + 0.4}));
    let o = call(&k.app, "subtitle", json!({"op": "snap", "clips": [v[2].0], "to": "speech"}));
    assert_eq!(o["count"], 1);
    assert!((list(&k)[2].2 - v[2].2).abs() <= ms(40));
    let s = k.seq();
    let blade = s.rate.from_frame(s.rate.to_frame(v[3].2) - 3);
    call(&k.app, "edit", json!({"op": "split", "at": blade.secs(), "tracks": ["V1", "A1"]}));
    call(&k.app, "subtitle", json!({"op": "snap", "clips": [v[3].0], "to": "edits", "within": 0.2}));
    assert_eq!(list(&k)[3].2, blade);
    // looks of single ones win over the track
    call(&k.app, "subtitle", json!({"op": "style", "values": {"size": 60, "color": "#ff0000"}}));
    call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [v[0].0], "values": {"size": 72, "position": [0.5, 0.2]}}));
    let s = k.seq();
    let shown = |i: usize| pn_render::titles::params(&s, &s.subs[0].clips[i]).value(schemas::title(), "size", Time::ZERO)[0];
    assert_eq!((shown(0), shown(1)), (72.0, 60.0), "72 is the default of titles, and still an override here");
    call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [v[0].0], "reset": true}));
    let s = k.seq();
    assert_eq!(pn_render::titles::params(&s, &s.subs[0].clips[0]).value(schemas::title(), "size", Time::ZERO)[0], 60.0);
    let o = call(&k.app, "subtitle", json!({"op": "list", "query": "SUNRISE the valley"}));
    assert_eq!(o["count"], 1, "{o}");
    assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
}
#[test]
fn two_languages_stand_together() {
    let _g = ONE.lock();
    let k = kit("pair");
    k.listen();
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let n = k.seq().subs[0].clips.len();
    let texts: Vec<String> = (0..n).map(|i| format!("第{i}行字幕")).collect();
    let before = bytes(&k.app);
    assert!(fails(&k.app, "subtitle", json!({"op": "pair", "texts": ["一"]})).contains("1 given"));
    let o = call(&k.app, "subtitle", json!({"op": "pair", "texts": texts, "language": "zh"}));
    assert_eq!((o["upper"].as_str(), o["lower"].as_str(), o["paired"].as_u64()), (Some("S1"), Some("S2"), Some(n as u64)), "{o}");
    let s = k.seq();
    assert_eq!((s.subs[1].language.as_str(), s.subs[0].clips.len(), s.subs[1].clips.len()), ("zh-Hans", n, n));
    for (a, b) in s.subs[0].clips.iter().zip(&s.subs[1].clips) {
        assert_eq!((a.start, a.dur, a.link != 0, a.link), (b.start, b.dur, true, b.link));
        // one above the other, nothing lies over anything
        let (x, y) =
            (pn_render::titles::measure(&s, a, a.start, 1920, 1080).text, pn_render::titles::measure(&s, b, b.start, 1920, 1080).text);
        assert!(x.y + x.h <= y.y + 0.5, "{x:?} {y:?}");
    }
    let o = call(&k.app, "subtitle", json!({"op": "check"}));
    assert!(!o.to_string().contains("\"safe\""), "{o}");
    // linked: both move
    call(&k.app, "subtitle", json!({"op": "shift", "clips": [s.subs[0].clips[n - 1].id], "by": "4f"}));
    let t = k.seq();
    assert_eq!(
        (t.subs[0].clips[n - 1].start, t.subs[1].clips[n - 1].start),
        (s.subs[0].clips[n - 1].start + ms(160), s.subs[1].clips[n - 1].start + ms(160))
    );
    k.undo();
    // files: one, or one per language
    let f = scratch("pair.srt");
    let _ = std::fs::remove_file(&f);
    call(&k.app, "subtitle", json!({"op": "export", "path": f, "merged": true}));
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.contains("Before sunrise,\nthe valley is completely silent.\n第0行字幕\n"), "{text}");
    // a file that is not written is not in the way
    for x in ["pair.en.srt", "pair.zh-Hans.srt"] {
        let _ = std::fs::remove_file(scratch(x));
    }
    let o = call(&k.app, "subtitle", json!({"op": "export", "path": f}));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), text);
    // one that is in the way: none of them is written
    std::fs::remove_file(scratch("pair.en.srt")).unwrap();
    assert!(fails(&k.app, "subtitle", json!({"op": "export", "path": f})).contains("pair.zh-Hans.srt exists"));
    assert!(!scratch("pair.en.srt").exists());
    let files: Vec<String> =
        o["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap().rsplit('/').next().unwrap().to_string()).collect();
    assert_eq!(files, ["pair.en.srt", "pair.zh-Hans.srt"]);
    call(&k.app, "subtitle", json!({"op": "unpair", "track": "S1"}));
    assert!(k.seq().subs.iter().all(|t| t.clips.iter().all(|c| c.link == 0)));
    k.undo();
    k.undo();
    assert_eq!(bytes(&k.app), before);
}
/// sub-translate: the caller gets the texts, gives them back, and they stand as the other track of a pair: as many, at the very same times, linked. A term of
/// the glossary that is not translated as it says is refused and nothing is written; given again they go into the same track; a part alone; and nothing else
/// translates here, which is said by name.
#[test]
fn captions_are_translated_by_the_caller() {
    let _g = ONE.lock();
    let k = kit("translated");
    let en = [(1.0, 3.0, "Before sunrise the valley\nis completely silent."), (3.5, 6.0, "We stayed at Sayram Lake."), (6.5, 8.0, "The lakes were frozen."), (9.0, 11.0, "Nobody spoke."), (12.0, 14.0, "Sayram lake, again.")];
    for (a, b, t) in en {
        call(&k.app, "subtitle", json!({"op": "add", "text": t, "at": a, "dur": b - a}));
    }
    call(&k.app, "subtitle", json!({"op": "language", "language": "en"}));
    let start = k.seq();
    let before = bytes(&k.app);
    let glossary = json!({"Sayram Lake": "赛里木湖", "valley": "山谷"});
    // what there is to do
    let o = call(&k.app, "subtitle", json!({"op": "translate", "language": "zh", "glossary": glossary}));
    assert_eq!((o["count"].as_u64(), o["from"].as_str(), o["to"].as_str(), bytes(&k.app) == before), (Some(5), Some("en"), Some("zh-Hans"), true), "{o}");
    let items = o["items"].as_array().unwrap();
    assert_eq!(items[0]["text"], "Before sunrise the valley is completely silent.");
    assert_eq!(items.iter().map(|i| i["terms"].as_object().map_or(0, |t| t.len())).collect::<Vec<_>>(), [1, 1, 0, 0, 1], "{o}");
    assert_eq!((items[0]["seconds"].as_f64(), items[0]["most"].as_f64()), (Some(2.0), Some(18.0)), "nine characters a second, two lines of sixteen");
    let rev = o["rev"].clone();
    // given back
    let zh = ["日出之前，山谷里一片寂静。", "我们住在赛里木湖边。", "湖面都结了冰。", "没有人说话。", "又是赛里木湖。"];
    let again = |texts: &[&str]| json!({"op": "translate", "language": "zh", "glossary": glossary, "texts": texts});
    for (bad, words) in [
        (again(&zh[..4]), vec!["4 given", "5 subtitles"]),
        (again(&["日出之前，山谷里一片寂静。", "我们住在湖边。", "湖面都结了冰。", "没有人说话。", "又是那个湖。"]), vec!["2 terms", "1: 'Sayram Lake' is '赛里木湖'", "4:"]),
        (again(&["日出", " ", "c", "d", "e"]), vec!["texts"]),
        (json!({"op": "translate", "language": "zh", "glossary": {"valley": ""}}), vec!["glossary"]),
        (json!({"op": "translate", "language": "zh", "glossary": {"valley": 5}}), vec!["glossary", "'valley' is a text"]),
        (json!({"op": "translate", "language": "zh", "glossary": ["valley"]}), vec!["glossary"]),
        (json!({"op": "translate", "language": "en"}), vec!["in English already"]),
        (json!({"op": "translate", "language": "en", "track": "S1"}), vec!["S1 is in English already"]),
        (json!({"op": "translate", "language": "xx"}), vec!["not known"]),
        (json!({"op": "translate", "language": "zh", "provider": "deepl"}), vec!["no 'deepl'", "network"]),
        (json!({"op": "translate", "language": "zh", "track": "A1"}), vec!["subtitle track"]),
    ] {
        let e = fails(&k.app, "subtitle", bad.clone());
        assert!(words.iter().all(|w| e.contains(w)), "{bad}: {e}");
        assert_eq!(bytes(&k.app), before, "{bad}");
    }
    let mut a = again(&zh);
    a["expect_rev"] = rev;
    let o = call(&k.app, "subtitle", a.clone());
    assert_eq!((o["count"].as_u64(), o["new"].as_u64(), o["into"].as_str()), (Some(5), Some(5), Some("S2")), "{o}");
    let s = k.seq();
    let (x, y) = (&s.subs[0], &s.subs[1]);
    assert_eq!((y.language.as_str(), y.clips.len()), ("zh-Hans", 5));
    for (i, ((c, t), was)) in x.clips.iter().zip(&y.clips).zip(&start.subs[0].clips).enumerate() {
        assert_eq!((t.start, t.dur), (c.start, c.dur));
        assert!(c.link != 0 && c.link == t.link && (c.start, c.dur, c.gen_params.text("text")) == (was.start, was.dur, was.gen_params.text("text")), "{i}");
        assert_eq!(t.gen_params.text("text").replace('\n', ""), zh[i]);
        assert!(t.gen_params.text("text").lines().all(|l| l.chars().count() <= 16));
        // the first above the second, nothing over anything
        let (p, q) = (pn_render::titles::measure(&s, c, c.start, 1920, 1080).text, pn_render::titles::measure(&s, t, t.start, 1920, 1080).text);
        assert!(p.y + p.h <= q.y + 0.5, "{i}: {p:?} {q:?}");
    }
    assert!(s.video == start.video && s.audio == start.audio);
    // what it was asked for is not the state any more
    assert!(fails(&k.app, "subtitle", a).contains("rev"));
    k.undo();
    assert_eq!(bytes(&k.app), before, "one step");
    call(&k.app, "subtitle", again(&zh));
    // again, in other words: the same track, the same clips
    let ids: Vec<Id> = k.seq().subs[1].clips.iter().map(|c| c.id).collect();
    let other = ["日出前，山谷寂静无声。", "我们住在赛里木湖畔。", "湖都冻住了。", "无人言语。", "还是赛里木湖。"];
    let mut b = again(&other);
    b["track"] = json!("S1");
    let o = call(&k.app, "subtitle", b);
    let s = k.seq();
    assert_eq!((o["new"].as_u64(), s.subs.len(), s.subs[1].clips.iter().map(|c| c.id).collect::<Vec<_>>()), (Some(0), 2, ids), "{o}");
    assert_eq!(s.subs[1].clips.iter().map(|c| c.gen_params.text("text").replace('\n', "")).collect::<Vec<_>>(), other);
    // two of them alone
    let some: Vec<String> = [1, 3].iter().map(|i| format!("clip:{}", s.subs[0].clips[*i].id)).collect();
    call(&k.app, "subtitle", json!({"op": "translate", "language": "zh", "clips": some, "texts": ["一", "二"]}));
    let t = k.seq();
    assert_eq!(t.subs[1].clips.iter().map(|c| c.gen_params.text("text").replace('\n', "")).collect::<Vec<_>>(), [other[0], "一", other[2], "二", other[4]]);
    // moved, both go: the pair is one
    call(&k.app, "subtitle", json!({"op": "shift", "clips": [some[1]], "by": "5f"}));
    let t = k.seq();
    assert_eq!(t.subs[1].clips[3].start, t.subs[0].clips[3].start);
    // locked, it is refused
    call(&k.app, "track", json!({"op": "set", "track": "S2", "values": {"locked": true}}));
    let e = fails(&k.app, "subtitle", json!({"op": "translate", "language": "zh", "track": "S1", "texts": other}));
    assert!(e.contains("S2") && e.contains("locked"), "{e}");
    // what cannot be read in its time is told, not cut
    call(&k.app, "track", json!({"op": "set", "track": "S2", "values": {"locked": false}}));
    let long = ["日出之前，山谷里一片寂静，没有任何声音，连风也停了下来。", "赛里木湖", "三", "四", "赛里木湖"];
    let o = call(&k.app, "subtitle", json!({"op": "translate", "language": "zh", "track": "S1", "texts": long}));
    assert!(o["warnings"].to_string().contains("1 of them"), "{o}");
    let first = k.seq().subs[1].clips[0].gen_params.text("text").to_string();
    assert!(first.replace('\n', "") == long[0] && first.lines().count() == 2 && first.lines().all(|l| l.chars().count() <= 16), "{first}");
    // a term that stands over two lines
    let o = call(&k.app, "subtitle", json!({"op": "translate", "language": "de", "track": "S1", "glossary": {"Valley is": "Tal ist"}}));
    assert_eq!(o["items"].as_array().unwrap().iter().filter(|i| i["terms"].is_object()).count(), 1, "{o}");
    // words, not parts of words: "lakes" is no "lake", Chinese has no words that are parted
    let o = call(&k.app, "subtitle", json!({"op": "translate", "language": "de", "track": "S1", "glossary": {"lake": "See"}}));
    assert_eq!(o["items"].as_array().unwrap().iter().map(|i| i["terms"].is_object()).collect::<Vec<_>>(), [false, true, false, false, true], "{o}");
    let o = call(&k.app, "subtitle", json!({"op": "translate", "language": "en-GB", "track": "S2", "glossary": {"山谷": "valley"}}));
    assert_eq!(o["items"][0]["terms"]["山谷"], "valley", "{o}");
}
/// sub-find-replace: spelling of captions, with the dictionaries of this Mac: words that are in none of them, where they are and what may be meant; names that
/// are known; a language without a dictionary is told and not taken for right; nothing is changed.
#[test]
fn spelling_of_captions() {
    let _g = ONE.lock();
    let k = kit("spelling");
    for (i, t) in ["Teh valley is completly\nsilent.", "We stayed at Sayram Lake.", "Nothing wrong here."].iter().enumerate() {
        call(&k.app, "subtitle", json!({"op": "add", "text": t, "at": 1 + 4 * i, "dur": 3}));
    }
    call(&k.app, "subtitle", json!({"op": "language", "language": "en"}));
    let before = bytes(&k.app);
    let o = call(&k.app, "subtitle", json!({"op": "spell"}));
    let found = |o: &Value| o["found"].as_array().unwrap().iter().map(|f| f["word"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!((found(&o), o["subtitles"].as_u64(), bytes(&k.app) == before), (vec!["Teh".to_string(), "completly".into(), "Sayram".into()], Some(3), true), "{o}");
    for f in o["found"].as_array().unwrap() {
        let (a, b) = (f["chars"][0].as_u64().unwrap() as usize, f["chars"][1].as_u64().unwrap() as usize);
        assert_eq!(f["text"].as_str().unwrap().chars().skip(a).take(b - a).collect::<String>(), f["word"].as_str().unwrap());
    }
    assert!(o["found"][1]["guesses"].as_array().unwrap().contains(&json!("completely")), "{o}");
    assert_eq!(found(&call(&k.app, "subtitle", json!({"op": "spell", "known": ["sayram", "Teh"]}))), ["completly"]);
    let last = format!("clip:{}", k.seq().subs[0].clips[2].id);
    assert_eq!(call(&k.app, "subtitle", json!({"op": "spell", "clips": [last]}))["count"], 0);
    // put right with the other half of it
    let o = call(&k.app, "subtitle", json!({"op": "replace", "find": "completly", "with": "completely", "whole": true}));
    assert_eq!(o["count"], 1);
    k.undo();
    // a second track in a language without words that are parted
    call(&k.app, "subtitle", json!({"op": "pair", "track": "S1", "texts": ["山谷里一片寂静。", "赛里木湖。", "没有错。"], "language": "zh"}));
    let o = call(&k.app, "subtitle", json!({"op": "spell"}));
    assert_eq!((found(&o).len(), o["not_checked"][0]["track"].as_str(), o["not_checked"][0]["language"].as_str()), (3, Some("S2"), Some("zh-Hans")), "{o}");
    let e = fails(&k.app, "subtitle", json!({"op": "spell", "track": "S2"}));
    assert!(e.contains("S2") && e.contains("no dictionary"), "{e}");
    // in another language everything is wrong
    if pn_speech::spell::dictionary("de").is_some() {
        assert!(call(&k.app, "subtitle", json!({"op": "spell", "track": "S1", "language": "de"}))["count"].as_u64() > Some(4));
    }
    assert!(fails(&k.app, "subtitle", json!({"op": "spell", "language": "xx"})).contains("not known"));
}
#[test]
fn files_in_old_encodings_and_words_for_them() {
    let _g = ONE.lock();
    let k = kit("files");
    k.listen();
    // GBK without a word about it
    let f = scratch("gbk.srt");
    let mut b = b"1\r\n00:00:01,000 --> 00:00:02,500\r\n".to_vec();
    b.extend([
        0xC8, 0xD5, 0xB3, 0xF6, 0xD6, 0xAE, 0xC7, 0xB0, 0xA3, 0xAC, 0xC9, 0xBD, 0xB9, 0xC8, 0xC0, 0xEF, 0xD2, 0xBB, 0xC6, 0xAC, 0xBC, 0xC5,
        0xBE, 0xB2, 0xA1, 0xA3,
    ]);
    b.extend(b"\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\n");
    b.extend([0xBA, 0xC3, 0xB5, 0xC4]);
    b.extend(b"\r\n");
    std::fs::write(&f, &b).unwrap();
    let o = call(&k.app, "subtitle", json!({"op": "import_srt", "path": f, "offset": 1}));
    let c = k.seq().subs[0].clips[0].clone();
    assert_eq!((c.gen_params.text("text"), c.start), ("日出之前，山谷里一片寂静。", Time::SECOND * 2), "{o}");
    // in which encoding it was read, and how sure that is
    assert_eq!((&o["encoding"]["read_as"], &o["encoding"]["how"]), (&json!("gb18030"), &json!("guessed")), "{o}");
    assert!(o["encoding"]["sure"].as_f64().unwrap() > 0.95 && o["encoding"]["others"].as_array().is_some_and(|v| v.contains(&json!("windows1252"))), "{o}");
    assert!(o["warnings"].to_string().contains("text encoding (GB18030, 99 %)"), "{o}");
    k.undo();
    let kr = scratch("kr.srt");
    std::fs::write(&kr, b"1\n00:00:01,000 --> 00:00:02,000\n\xbe\xc8\xb3\xe7\xc7\xcf\xbc\xbc\xbf\xe4\n").unwrap();
    for (args, how, read_as) in [(json!({}), "guessed", "euc_kr"), (json!({"encoding": "euc_kr"}), "stated", "euc_kr"), (json!({"encoding": "gb18030"}), "stated", "gb18030")] {
        let mut a = json!({"op": "import_srt", "path": kr});
        a.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
        let o = call(&k.app, "subtitle", a);
        assert_eq!((&o["encoding"]["how"], &o["encoding"]["read_as"]), (&json!(how), &json!(read_as)), "{o}");
        assert_eq!(k.seq().subs[0].clips[0].gen_params.text("text") == "안녕하세요", read_as == "euc_kr", "{o}");
        k.undo();
    }
    let o = call(&k.app, "interchange", json!({"op": "import", "path": kr}));
    assert!(o["encoding"]["read_as"] == "euc_kr" && o["encoding"]["sure"].as_f64().unwrap() > 0.9, "{o}");
    k.undo();
    // the same file as a transcript of the recording
    let o = call(&k.app, "transcript", json!({"op": "import", "id": k.talk, "path": f}));
    assert_eq!((o["language"].as_str(), o["words"].as_u64()), (Some("zh-Hans"), Some(13)), "{o}");
    assert_eq!(k.text(), "日出之前，山谷里一片寂静。好的");
    k.undo();
    call(
        &k.app,
        "transcript",
        json!({"op": "import", "id": k.talk, "items": [{"text": "one two", "start": 1, "end": 2}, {"text": "three", "start": "2.5", "end": 3}]}),
    );
    let w = k.app.project().media[&k.talk].transcripts[0].clone();
    assert_eq!((w.source.as_str(), w.words[1].start, w.words[2].end, w.words.len()), ("import", ms(1500), ms(3000), 3));
    assert!(
        fails(&k.app, "transcript", json!({"op": "import", "id": k.talk, "items": [{"text": "x", "start": 2, "end": 1}]}))
            .contains("behind its start")
    );
    k.undo();
    // typed captions get the times of their words from the sound
    call(
        &k.app,
        "subtitle",
        json!({"op": "add_many", "items": [{"text": "We had driven all nite to see this", "start": 8.4, "end": 10.8}, {"text": "没有人说过的话", "start": 14, "end": 15}]}),
    );
    let o = call(&k.app, "subtitle", json!({"op": "words"}));
    assert_eq!((o["count"].as_u64(), o["not_found"].as_array().unwrap().len()), (Some(1), 1), "{o}");
    let c = k.seq().subs[0].clips[0].clone();
    assert_eq!(
        (c.words.len(), c.words[3].text.as_str(), (c.start + c.words[0].t - ms(8500)).abs() <= ms(50)),
        (8, "all", true),
        "{:?}",
        c.words
    );
}
#[test]
fn broken_rules_are_found_and_put_right() {
    let _g = ONE.lock();
    let k = kit("rules");
    let items = json!([
        {"text": "This says far too much for so short a time.", "start": 1, "end": 1.4},
        {"text": "a line that is much longer than the forty-two characters that are allowed", "start": 3, "end": 8},
        {"text": "Hi.", "start": 9, "end": 9.2},
        {"text": "A little later.", "start": 9.5, "end": 11},
        {"text": "Right behind it.", "start": 11.04, "end": 12.5},
    ]);
    call(&k.app, "subtitle", json!({"op": "add_many", "items": items}));
    call(&k.app, "subtitle", json!({"op": "language", "language": "en"}));
    let o = call(&k.app, "subtitle", json!({"op": "check", "profanity": ["allowed"]}));
    let f: Vec<&str> = o["tracks"][0]["findings"].as_array().unwrap().iter().map(|f| f["rule"].as_str().unwrap()).collect();
    for r in ["cps", "short", "line_length", "gap", "profanity"] {
        assert!(f.contains(&r), "{r}: {o}");
    }
    let before = bytes(&k.app);
    let o = call(&k.app, "subtitle", json!({"op": "fix", "dry_run": true}));
    assert!(bytes(&k.app) == before && o["changed"].as_u64() > Some(2), "{o}");
    let o = call(&k.app, "subtitle", json!({"op": "fix"}));
    assert!(o["changed"].as_u64() >= Some(3), "{o}");
    let o = call(&k.app, "subtitle", json!({"op": "check"}));
    assert_eq!(o["count"], 0, "{o}");
    k.undo();
    assert_eq!(bytes(&k.app), before);
    // a style that leaves the frame is seen
    call(&k.app, "subtitle", json!({"op": "style", "values": {"position": [0.5, 1.02]}}));
    assert!(call(&k.app, "subtitle", json!({"op": "check"})).to_string().contains("\"safe\""));
}
/// sub-rules: every rule by itself, in wide, tall and square frames: what is just right is no fault, what is one step beyond is this fault of this caption
/// and no other, told alike by the check and by the scan; fixing it leaves nothing (but a word that is not wanted), and touches nothing else.
#[test]
fn every_rule_by_itself() {
    let _g = ONE.lock();
    for (w, h) in [(1920, 1080), (1080, 1920), (1080, 1080)] {
        let k = kit("each rule");
        let f = |n: i64| FrameRate::new(25, 1).from_frame(n);
        k.app
            .engine
            .doc
            .edit("frame", "", |p| {
                let q = p.seq_mut(k.seq)?;
                (q.width, q.height) = (w, h);
                q.duration();
                Ok(())
            })
            .unwrap();
        // (a subtitle track with captions that are right, around the place where the others come)
        let good = [(25, 75, "The first one."), (100, 150, "And the second.\nIt has two lines."), (900, 950, "The last one.")];
        for (a, b, t) in good {
            call(&k.app, "subtitle", json!({"op": "add", "text": t, "at": f(a).secs(), "dur": f(b - a).secs()}));
        }
        call(&k.app, "subtitle", json!({"op": "language", "language": "en"}));
        let r = call(&k.app, "subtitle", json!({"op": "check"}))["tracks"][0]["rules"].clone();
        let of = |x: &str| r[x].as_f64().unwrap_or_else(|| panic!("{x} in {r}"));
        let (chars, cps, snap, gap) = (of("max_chars") as usize, of("max_cps") as usize, of("snap") as i64, of("min_gap") as i64);
        let (short, long) = ((of("min_dur") * 25.0).ceil() as i64, (of("max_dur") * 25.0) as i64);
        let x = |n: usize| "x".repeat(n);
        let hi = || "Hello there.".to_string();
        // the shot changes at frame 500
        type Case = (&'static str, Vec<(i64, i64, String)>, Vec<(i64, i64, String)>);
        let cases: Vec<Case> = vec![
            ("cps", vec![(200, 250, x(2 * cps))], vec![(200, 250, x(2 * cps + 1))]),
            ("line_length", vec![(200, 300, x(chars))], vec![(200, 300, format!("{} {}", x(chars - 20), x(20)))]),
            ("lines", vec![(200, 250, "one\ntwo".into())], vec![(200, 250, "one\ntwo\nthree".into())]),
            ("short", vec![(200, 200 + short, "Hi.".into())], vec![(200, 200 + short - 1, "Hi.".into())]),
            ("long", vec![(200, 200 + long, hi())], vec![(200, 200 + long + 1, hi())]),
            ("gap", vec![(200, 250, hi()), (250 + gap, 300, hi())], vec![(200, 250, hi()), (250 + gap - 1, 300, hi())]),
            ("shot", vec![(500 - snap - 1, 560, hi())], vec![(500 - snap, 560, hi())]),
            ("shot", vec![(440, 500 + snap + 1, hi())], vec![(440, 500 + snap, hi())]),
            ("spacing", vec![(200, 250, "Two spaces here".into())], vec![(200, 250, "Two  spaces here".into())]),
            ("spacing", vec![(200, 250, "Two\nlines".into())], vec![(200, 250, "Two \nlines".into())]),
            ("profanity", vec![(200, 250, "Oh shitake.".into())], vec![(200, 250, "Oh shit.".into())]),
            ("empty", vec![(200, 250, "Not nothing".into())], vec![(200, 250, " ".into())]),
        ];
        let start = k.seq();
        let state = |v: &[(i64, i64, String)]| {
            let v = v.to_vec();
            k.app
                .engine
                .doc
                .edit("captions", "", |p| {
                    let mut t = Vec::from_iter(start.subs[0].clips.iter().cloned());
                    for (a, b, text) in v {
                        let mut c = Clip { id: p.new_id(), kind: start.subs[0].clips[0].kind, start: f(a), dur: f(b - a), name: text.clone(), ..Default::default() };
                        c.gen_params.set_text("text", &text);
                        t.push(Arc::new(c))
                    }
                    t.sort_by_key(|c| c.start);
                    let q = p.seq_mut(k.seq)?;
                    Arc::make_mut(&mut q.subs[0]).clips = t;
                    Ok(())
                })
                .unwrap()
        };
        let found = |k: &Kit| -> Vec<(String, i64)> {
            let o = call(&k.app, "subtitle", json!({"op": "check"}));
            let v = o["tracks"][0]["findings"].as_array().unwrap();
            let q = k.seq();
            let at = |f: &Value| q.clip(f["clip"].as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap().start;
            v.iter().map(|f| (f["rule"].as_str().unwrap().to_string(), q.rate.to_frame_round(at(f)))).collect()
        };
        let scanned = |k: &Kit| -> Vec<(String, i64)> {
            let o = call(&k.app, "qc", json!({"op": "scan", "rules": ["captions"]}));
            let v = o["faults"].as_array().unwrap_or_else(|| panic!("{o}"));
            v.iter().map(|f| (f["text"].as_str().unwrap().split(':').next().unwrap().to_string(), f["frame"].as_i64().unwrap())).collect()
        };
        for (n, (rule, right, wrong)) in cases.into_iter().enumerate() {
            let what = format!("{w}x{h} {rule} {n}");
            state(&right);
            assert_eq!(found(&k), [], "{what}");
            assert_eq!(scanned(&k), [], "{what}");
            state(&wrong);
            let want = vec![(rule.to_string(), wrong[0].0)];
            assert_eq!(found(&k), want, "{what}");
            assert_eq!(scanned(&k), want, "{what}");
            let was = k.seq();
            // a rehearsal tells the same and changes nothing
            let dry = call(&k.app, "subtitle", json!({"op": "fix", "dry_run": true}));
            assert_eq!(*k.seq(), *was, "{what}");
            let o = call(&k.app, "subtitle", json!({"op": "fix"}));
            assert_eq!((o["changed"].clone(), o["left"].clone()), (dry["changed"].clone(), dry["left"].clone()), "{what}");
            let left = if rule == "profanity" { want } else { vec![] };
            assert_eq!(found(&k), left, "{what}: {o}");
            assert_eq!(o["changed"].as_u64(), Some(left.is_empty() as u64), "{what}: {o}");
            assert_eq!(o["left"][0]["changed"], o["changed"], "{what}: of the only track");
            let now = k.seq();
            for c in start.subs[0].clips.iter() {
                assert!(now.clip(c.id).is_some_and(|x| **x == **c), "{what}: '{}' was touched", c.name);
            }
            assert!(now.subs[0].style == start.subs[0].style && now.video == start.video && now.audio == start.audio, "{what}");
        }
    }
}
/// What stands out of the safe area comes back into it and no further: one caption by a place of its own, all of them by that of the track, what is too large
/// gets smaller; what is keyed or would come to lie over the other language stays and is told.
#[test]
fn captions_come_back_into_the_safe_area() {
    let _g = ONE.lock();
    for (w, h) in [(1920u32, 1080u32), (1080, 1920), (1080, 1080)] {
        let k = kit("safe");
        k.app
            .engine
            .doc
            .edit("frame", "", |p| {
                let q = p.seq_mut(k.seq)?;
                (q.width, q.height) = (w, h);
                Ok(())
            })
            .unwrap();
        for i in 0..5 {
            call(&k.app, "subtitle", json!({"op": "add", "text": format!("Caption number {i}"), "at": 1 + 3 * i, "dur": 2}));
        }
        call(&k.app, "subtitle", json!({"op": "language", "language": "en"}));
        let safe = pn_render::titles::title_safe(w as f32 / h as f32);
        let rect = |k: &Kit, i: usize| {
            let q = k.seq();
            let c = &q.subs[0].clips[i];
            let b = pn_render::titles::measure(&q, c, c.start, w, h).text;
            [b.x / w as f32, b.y / h as f32, (b.x + b.w) / w as f32, (b.y + b.h) / h as f32]
        };
        let count = |k: &Kit| call(&k.app, "subtitle", json!({"op": "check"}))["count"].as_u64().unwrap();
        let start = k.seq();
        let ids: Vec<String> = start.subs[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        // one of five, out of each side: it stands at that side of the area then, and moved along one axis only
        for (i, (pos, side)) in [([0.5, 1.05], 3usize), ([0.5, 0.01], 1), ([1.0, 0.6], 2), ([0.0, 0.6], 0)].into_iter().enumerate() {
            let what = format!("{w}x{h} {pos:?}");
            call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [ids[i]], "values": {"position": pos}}));
            let was = rect(&k, i);
            assert_eq!(count(&k), 1, "{what}: {was:?}");
            let o = call(&k.app, "subtitle", json!({"op": "fix"}));
            assert_eq!((count(&k), o["changed"].as_u64(), o["left"][0]["moved"].as_u64()), (0, Some(1), Some(1)), "{what}: {o}");
            let now = rect(&k, i);
            assert!((now[side] - safe[side]).abs() < 0.004, "{what}: {now:?} and {safe:?}");
            let other = 1 - side % 2;
            assert!((now[other] - was[other]).abs() < 0.002 && (now[2] - now[0] - was[2] + was[0]).abs() < 0.002, "{what}: {was:?} to {now:?}");
            let q = k.seq();
            assert!(q.subs[0].style == start.subs[0].style);
            assert!((0..5).filter(|j| *j != i).all(|j| q.subs[0].clips[j] == start.subs[0].clips[j]), "{what}");
            k.undo();
            k.undo();
            assert_eq!(k.seq(), start);
        }
        // a hundredth of the frame is out of it, too
        call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [ids[4]], "values": {"position": [0.5, safe[3] + 0.01]}}));
        assert_eq!(count(&k), 1, "{w}x{h}");
        k.undo();
        // a track at the right: one of its captions is too long for that, and the others are not moved for it
        call(&k.app, "subtitle", json!({"op": "style", "values": {"position": [safe[2] - 0.14, safe[3] - 0.02], "max_width": 2}}));
        call(&k.app, "subtitle", json!({"op": "set", "clips": [ids[3]], "text": if w > h { "A caption longer than all the others" } else { "This one is longer" }}));
        for i in [0, 1, 2, 4] {
            call(&k.app, "subtitle", json!({"op": "set", "clips": [ids[i]], "text": "Hi"}));
        }
        let was = k.seq();
        assert_eq!(count(&k), 1, "{w}x{h}: {:?}", rect(&k, 3));
        call(&k.app, "subtitle", json!({"op": "fix"}));
        let q = k.seq();
        assert!(count(&k) == 0 && q.subs[0].style == was.subs[0].style && [0, 1, 2, 4].iter().all(|i| q.subs[0].clips[*i] == was.subs[0].clips[*i]), "{w}x{h}: {:?}", rect(&k, 3));
        assert!((rect(&k, 3)[2] - safe[2]).abs() < 0.004, "{w}x{h}: {:?}", rect(&k, 3));
        (0..7).for_each(|_| k.undo());
        assert_eq!(k.seq(), start, "{w}x{h}");
        // the whole track, which has two with places of their own that are right
        call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [ids[1]], "values": {"position": [0.5, 0.5]}}));
        call(&k.app, "subtitle", json!({"op": "style", "values": {"position": [0.5, 1.04]}}));
        let was = k.seq();
        assert_eq!(count(&k), 4);
        let o = call(&k.app, "subtitle", json!({"op": "fix"}));
        assert_eq!((count(&k), o["changed"].as_u64()), (0, Some(4)), "{w}x{h}: {o}");
        let q = k.seq();
        assert!(q.subs[0].clips == was.subs[0].clips && q.subs[0].style != was.subs[0].style, "{w}x{h}: the track moved, its captions have no places of their own");
        assert!((rect(&k, 0)[3] - safe[3]).abs() < 0.004, "{w}x{h}: {:?}", rect(&k, 0));
        (0..3).for_each(|_| k.undo());
        assert_eq!(k.seq(), start);
        // far too large
        call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [ids[2]], "values": {"size": if h > w { 150 } else if h == w { 180 } else { 260 }, "max_width": 2}}));
        let was = rect(&k, 2);
        assert!(was[2] - was[0] > safe[2] - safe[0], "{w}x{h}: {was:?}");
        call(&k.app, "subtitle", json!({"op": "fix"}));
        let now = rect(&k, 2);
        assert!(count(&k) == 0 && now[2] - now[0] > 0.85 * (safe[2] - safe[0]), "{w}x{h}: {was:?} to {now:?}");
        k.undo();
        k.undo();
        // twice as large as that: not to less than a half, and it is told
        call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [ids[2]], "values": {"size": 800, "max_width": 9}}));
        call(&k.app, "subtitle", json!({"op": "fix"}));
        let size = k.seq().subs[0].clips[2].gen_params.value(schemas::title(), "size", Time::ZERO)[0];
        assert!(size >= 399.0 && count(&k) == 1, "{w}x{h}: {size}");
        k.undo();
        k.undo();
        // a place that has keyframes
        k.app
            .engine
            .doc
            .edit("keys", "", |p| {
                let c = p.clip_mut(k.seq, start.subs[0].clips[0].id)?;
                let key = |t: f64, y: f32| Keyframe { v: [0.5, y, 0.0, 0.0], ..Keyframe::new(Time::from_secs(t), 0.0) };
                c.gen_params.set_keys(schemas::title(), "position", vec![key(0.0, 1.06), key(2.0, 0.9)])
            })
            .unwrap();
        let was = k.seq();
        let o = call(&k.app, "subtitle", json!({"op": "fix"}));
        assert_eq!((o["changed"].as_u64(), o["left"][0]["count"].as_u64()), (Some(0), Some(1)), "{w}x{h}: {o}");
        assert_eq!(k.seq().subs, was.subs);
        k.undo();
        // two languages: the upper one would be pushed onto the lower one
        call(&k.app, "subtitle", json!({"op": "pair", "texts": ["一", "二", "三", "四", "五"], "language": "zh"}));
        let low = k.seq().subs[1].clips[3].id;
        call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [low], "values": {"position": [0.5, 1.04]}}));
        let upper = k.seq().subs[0].clips[3].id;
        call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [upper], "values": {"position": [0.5, safe[3] - 0.02]}}));
        let was = k.seq();
        call(&k.app, "subtitle", json!({"op": "fix"}));
        let q = k.seq();
        assert_eq!(q.subs, was.subs, "{w}x{h}: it would lie over the other language");
        assert_eq!(count(&k), 1, "{w}x{h}");
        assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
    }
}
/// Words that are not wanted: only when asked for, with words of one's own; the letters are as many, the times of the words and the looks of single letters
/// stay, the recording keeps what was said.
#[test]
fn words_that_are_not_wanted_are_masked() {
    let _g = ONE.lock();
    let k = kit("masked");
    k.listen();
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    call(&k.app, "subtitle", json!({"op": "language", "language": "en"}));
    let text = |q: &SequenceRef| q.subs[0].clips.iter().map(|c| c.gen_params.text("text").to_string()).collect::<Vec<_>>();
    let start = k.seq();
    let c = start.subs[0].clips.iter().find(|c| c.gen_params.text("text").contains("valley")).unwrap().clone();
    let at = c.gen_params.text("text").find("valley").unwrap();
    call(&k.app, "title", json!({"op": "style", "clips": [format!("clip:{}", c.id)], "find": "valley", "values": {"color": "#ff0000"}}));
    let was = k.seq();
    let runs = was.clip(c.id).unwrap().runs.clone();
    assert_eq!(runs.len(), 1);
    let said = k.app.project().media[&k.talk].transcripts.clone();
    // found, and nothing is masked unasked
    let o = call(&k.app, "subtitle", json!({"op": "check", "profanity": ["valley", "night"]}));
    assert_eq!(o["count"], 2, "{o}");
    let o = call(&k.app, "subtitle", json!({"op": "fix", "profanity": ["valley", "night"]}));
    assert_eq!((o["changed"].as_u64(), o["left"][0]["count"].as_u64(), text(&k.seq())), (Some(0), Some(2), text(&was)), "{o}");
    let o = call(&k.app, "subtitle", json!({"op": "fix", "profanity": ["valley", "night"], "mask": true}));
    assert_eq!((o["changed"].as_u64(), o["left"][0]["masked"].as_u64(), o["left"][0]["count"].as_u64()), (Some(2), Some(2), Some(0)), "{o}");
    let now = k.seq();
    let want: Vec<String> = text(&was).iter().map(|t| t.replace("valley", "v*****").replace("night", "n****")).collect();
    assert_eq!(text(&now), want);
    for (a, b) in was.subs[0].clips.iter().zip(&now.subs[0].clips) {
        assert_eq!((a.start, a.dur, &a.runs, a.words.len()), (b.start, b.dur, &b.runs, b.words.len()));
        for (x, y) in a.words.iter().zip(&b.words) {
            assert_eq!((x.t, x.dur, x.text.replace("valley", "v*****").replace("night", "n****")), (y.t, y.dur, y.text.clone()));
        }
    }
    let m = now.clip(c.id).unwrap();
    assert_eq!((m.runs.clone(), &m.gen_params.text("text")[at..at + 6]), (runs, "v*****"));
    assert_eq!(k.app.project().media[&k.talk].transcripts, said, "what was said is what was said");
    // again: nothing
    let o = call(&k.app, "subtitle", json!({"op": "fix", "profanity": ["valley", "night"], "mask": true}));
    assert_eq!(o["changed"], 0, "{o}");
    // one that was heard in two pieces: the pieces say what the text does
    let o = call(&k.app, "subtitle", json!({"op": "add", "text": "这他妈的天气", "at": 25, "dur": 3}));
    let id: Id = o["clips"][0].as_str().or_else(|| o["clip"].as_str()).unwrap_or_else(|| panic!("{o}")).trim_start_matches("clip:").parse().unwrap();
    k.app
        .engine
        .doc
        .edit("words", "", |p| {
            let w = |i: i64, t: &str| CaptionWord { t: ms(i * 500), dur: ms(500), text: t.into() };
            p.clip_mut(k.seq, id)?.words = vec![w(0, "这"), w(1, "他妈"), w(2, "的"), w(3, "天气")];
            Ok(())
        })
        .unwrap();
    call(&k.app, "subtitle", json!({"op": "fix", "mask": true}));
    let q = k.seq();
    let c = q.clip(id).unwrap();
    assert_eq!((c.gen_params.text("text"), c.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>()), ("这他**天气", vec!["这", "他*", "*", "天气"]));
}
/// What is drawn of each word of a caption at a time: pixels of the colour of words that are said (pure magenta here), and white ones.
fn drawn(app: &App, q: &SequenceRef, c: &Clip, t: Time) -> Vec<(usize, usize)> {
    let (w, h) = (640u32, 360u32);
    let img = app.engine.render_frame(q, t, &pn_render::RenderOpts::new(w, h)).unwrap();
    let b = pn_render::titles::measure(q, c, t, w, h);
    let spans = pn_model::transcript::caption_spans(c.gen_params.text("text"), &c.words);
    let of = |s: &std::ops::Range<usize>| {
        let l = b.lines.iter().find(|l| l.start <= s.start && l.end >= s.end).unwrap();
        let x = |i: usize| l.carets.iter().find(|c| c.0 >= i).map_or(l.rect.r(), |c| c.1);
        let (mut magenta, mut white) = (0, 0);
        // (the middle of it: a field reaches over its letters)
        for y in (l.rect.y + 0.25 * l.rect.h) as u32..((l.rect.b() - 0.25 * l.rect.h) as u32).min(h) {
            for x in x(s.start).round() as u32 + 1..(x(s.end).round() as u32).min(w) - 1 {
                let p = img.px[(y * w + x) as usize];
                magenta += (p[0] > 0.6 && p[2] > 0.6 && p[1] < 0.35) as usize;
                white += (0..3).all(|c| p[c] > 0.7) as usize
            }
        }
        (magenta, white)
    };
    spans.iter().map(of).collect()
}
/// sub-animated: a template of one's own, with the words that light up: what a track looks like is kept in the library and worn by other tracks, here and in another
/// project, exactly it but for where they stand; the words of it are lit as those of the track that it was made from.
#[test]
fn a_look_of_captions_is_kept_and_worn() {
    let _g = ONE.lock();
    let _home = pn_base::Home::new();
    let k = kit("own look");
    k.listen();
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let set = json!({"word_anim": "pop", "word_color": "#ff00ff", "color": "#ffffff", "size": 60, "stroke_width": 0, "shadow": false, "uppercase": false, "weight": 900, "tracking": 25, "position": [0.45, 0.7]});
    call(&k.app, "subtitle", json!({"op": "style", "preset": "karaoke"}));
    call(&k.app, "subtitle", json!({"op": "style", "values": set}));
    let shown = |k: &Kit, id: &str| { let s = k.seq(); pn_render::titles::params(&s, &s.subs[0].clips[0]).value(schemas::title(), id, Time::ZERO) };
    let worn = k.seq().subs[0].style.clone();
    // which words are lit, and when (the sample of every third frame)
    let lit = |k: &Kit| -> Vec<Vec<(usize, usize)>> {
        let q = k.seq();
        let c = q.subs[0].clips[1].clone();
        (q.rate.to_frame(c.start) + 3..q.rate.to_frame(c.end()) - 3).step_by(6).map(|f| drawn(&k.app, &q, &c, q.rate.from_frame(f))).collect()
    };
    let before = lit(&k);
    assert!(before.iter().flatten().any(|w| w.0 > 4) && before.iter().flatten().any(|w| w.0 <= 4 && w.1 > 4), "some are lit and some are not: {before:?}");
    let o = call(&k.app, "library", json!({"op": "save", "from": "track:S1", "name": "Mine"}));
    let key = o["key"].as_str().unwrap().to_string();
    assert_eq!((o["kind"].as_str(), o["name"].as_str()), (Some("caption"), Some("Mine")), "{o}");
    assert_eq!(pn_commands::tools::subtitle_own_look_of(&worn).as_deref(), Some(&*key));
    assert_eq!(pn_commands::tools::subtitle_own_looks(), vec![(key.clone(), "Mine".to_string())]);
    // where it stands is not in it
    assert!(o["values"].get("position").is_none() && o["values"]["word_anim"] == "pop", "{o}");
    // over a look that has nothing in common with it, at another place, of another size: the look comes back, the place stays
    call(&k.app, "subtitle", json!({"op": "style", "preset": "boxed", "values": {"color": "#ff0000", "size": 30, "position": [0.4, 0.3], "line": true, "glow": true}}));
    assert_ne!(lit(&k), before);
    let mid = k.seq();
    call(&k.app, "subtitle", json!({"op": "style", "preset": key}));
    let now = k.seq();
    assert_eq!(now.subs[0].style.value(schemas::title(), "position", Time::ZERO)[0], 0.4, "the place stays");
    for (id, want) in [("word_anim", shown(&k, "word_anim")[0]), ("size", 60.0)] {
        assert!((shown(&k, id)[0] - want).abs() < 1e-4, "{id}");
    }
    for id in ["glow", "line", "box"] {
        assert!(shown(&k, id)[0] < 0.5, "{id} is gone with the look before it");
    }
    assert_eq!(pn_commands::tools::subtitle_own_look_of(&now.subs[0].style).as_deref(), Some(&*key), "it is worn wherever it stands");
    k.undo();
    assert_eq!(k.seq(), mid, "one step");
    k.app.engine.doc.edit("home", "", |p| { let s = p.active_sequence; Arc::make_mut(&mut p.seq_mut(s)?.subs[0]).style = worn.clone(); Ok(()) }).unwrap();
    call(&k.app, "subtitle", json!({"op": "style", "preset": key}));
    assert_eq!(lit(&k), before, "the words are lit as before");
    // in another project it is the same look
    let k2 = kit("own look 2");
    k2.listen();
    call(&k2.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    call(&k2.app, "subtitle", json!({"op": "from_speech"}));
    call(&k2.app, "subtitle", json!({"op": "style", "preset": key}));
    assert_eq!(pn_commands::tools::subtitle_own_look_of(&k2.seq().subs[0].style).as_deref(), Some(&*key), "the look of it, at its own place");
    // and at the place of the first one it is the same to the last value, and lit as it was
    call(&k2.app, "subtitle", json!({"op": "style", "values": {"position": [0.45, 0.7]}}));
    assert_eq!(k2.seq().subs[0].style, worn);
    assert_eq!(lit(&k2), before);
    // only where it is asked for
    call(&k2.app, "subtitle", json!({"op": "translate", "language": "zh", "texts": k2.seq().subs[0].clips.iter().map(|_| "字").collect::<Vec<_>>()}));
    let two = k2.seq();
    call(&k2.app, "subtitle", json!({"op": "style", "track": "S2", "preset": key, "values": {"size": 40}}));
    let now = k2.seq();
    let is = |t: &TrackRef, id: &str| t.style.value(schemas::title(), id, Time::ZERO)[0];
    assert!(is(&now.subs[1], "size") == 40.0 && is(&now.subs[1], "word_anim") == is(&now.subs[0], "word_anim"), "values win over the look");
    // (the two stay on each other: the places may change, the look of the first does not)
    assert!(now.subs[0].clips == two.subs[0].clips && pn_commands::tools::subtitle_own_look_of(&now.subs[0].style).as_deref() == Some(&*key), "of the other track the look does not change");
    // refused: no such look, no such track, and what it is called when it is not there
    for (a, words) in [
        (json!({"op": "style", "track": "S1", "preset": "own:999"}), vec!["own:999", "library"]),
        (json!({"op": "style", "track": "S1", "preset": "nope"}), vec!["nope", "karaoke", "own"]),
    ] {
        let e = fails(&k2.app, "subtitle", a.clone());
        assert!(words.iter().all(|w| e.contains(w)), "{a}: {e}");
    }
    let e = fails(&k2.app, "library", json!({"op": "save", "from": "track:A1", "name": "x"}));
    assert!(e.contains("subtitle track"), "{e}");
    // gone from the library, what wears it stays as it is, and it is named no more
    call(&k2.app, "library", json!({"op": "remove", "keys": [key]}));
    assert_eq!(pn_commands::tools::subtitle_own_looks(), vec![]);
    assert!(pn_commands::tools::subtitle_own_look_of(&worn).is_none() && k2.seq().subs[0].style.value(schemas::title(), "size", Time::ZERO)[0] == 60.0 && fails(&k2.app, "subtitle", json!({"op": "style", "track": "S1", "preset": key})).contains("own:"));
    // what a track has not set is in its look too, with what it is
    k2.app.engine.doc.edit("bare", "", |p| { let s = p.active_sequence; Arc::make_mut(&mut p.seq_mut(s)?.subs[0]).style = Default::default(); Ok(()) }).unwrap();
    let o = call(&k2.app, "library", json!({"op": "save", "from": "track:S1", "name": "Bare"}));
    for id in ["word_anim", "weight", "stroke_width", "box", "shadow"] {
        assert!(o["values"].get(id).is_some(), "{id}: {o}");
    }
    // a look of a kind that Pounce has is the same thing with its values
    let o = call(&k2.app, "library", json!({"op": "save", "type": "caption:build", "name": "B"}));
    assert_eq!((o["values"]["word_anim"].as_str(), o["kind"].as_str()), (Some("build"), Some("caption")), "{o}");
}
/// sub-animated: in every look the words of captions are shown as said when they are said, in the picture of the timeline, also when captions were split,
/// joined, shifted, put back to what is said, moved and trimmed: the times are those of the recording, not those that a caption keeps.
#[test]
fn words_are_shown_when_they_are_said() {
    let _g = ONE.lock();
    let k = kit("shown words");
    k.listen();
    // (no picture behind them)
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let truth: Vec<(f64, f64)> = heard(&TALK).iter().map(|w| (w.start, w.end)).collect();
    let ids = |k: &Kit| k.seq().subs[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>();
    let looks = |k: &Kit, which: &[&str], late: f64, what: &str| {
        let mut seen = 0;
        for look in which {
            let what = format!("{what}, {look}");
            call(&k.app, "subtitle", json!({"op": "style", "preset": look, "values": {"word_color": "#ff00ff", "color": "#ffffff", "stroke_width": 0, "shadow": false, "size": 60}}));
            let q = k.seq();
            let mut n = 0;
            for c in &q.subs[0].clips {
                let words = &truth[n..n + c.words.len()];
                n += c.words.len();
                for f in (q.rate.to_frame(c.start)..q.rate.to_frame_round(c.end())).step_by(3) {
                    let t = q.rate.from_frame(f).secs() - late;
                    // (not within a frame of where something begins or ends, nor while it appears)
                    if words.iter().any(|w| [w.0, w.1].iter().any(|x| t > x - 0.05 && t < x + 0.1) || t > w.1 + 0.2 && t < w.1 + 0.4) {
                        continue;
                    }
                    let begun = words.iter().rposition(|w| w.0 <= t);
                    let lit = begun.filter(|i| t < words[*i].1 || words.get(i + 1).is_some_and(|n| n.0 - words[*i].1 <= 0.3));
                    let d = drawn(&k.app, &q, c, q.rate.from_frame(f));
                    for (i, (magenta, white)) in d.iter().enumerate() {
                        let at = format!("{what}: word {i} ('{}') of '{}' at {t:.2} s: {magenta} magenta, {white} white", c.words[i].text, c.name);
                        match *look {
                            // (the letters stay as they are, the field is behind them)
                            "field" => assert!((*magenta > 8) == (lit == Some(i)) && *white > 4, "{at}"),
                            "highlight" | "pop" => assert!((*magenta > 4) == (lit == Some(i)) && (*white > 4) == (lit != Some(i)), "{at}"),
                            "karaoke" => {
                                // how far it is through the word that is said
                                let far = (t - words[i].0) / (words[i].1 - words[i].0);
                                let share = *magenta as f64 / (magenta + white).max(1) as f64;
                                let (lo, hi) = if far <= 0.0 { (0.0, 0.0) } else if far >= 1.0 { (0.97, 1.0) } else { (far - 0.3, far + 0.3) };
                                assert!(share >= lo - 1e-9 && share <= hi + 1e-9, "{at}, {far:.2} of it is said")
                            }
                            "build" => assert!((magenta + white > 4) == begun.is_some_and(|b| i <= b) && *magenta == 0, "{at}"),
                            _ => assert!(*magenta == 0 && *white > 4, "{at}"),
                        }
                        seen += 1
                    }
                }
            }
            assert_eq!(n, truth.len(), "{what}: every word is in a caption");
        }
        assert!(seen > 80 * which.len(), "{what}: {seen}");
    };
    looks(&k, &["highlight", "karaoke", "field", "pop", "build", "plain"], 0.0, "as made");
    let start = ids(&k);
    call(&k.app, "subtitle", json!({"op": "split", "clips": [start[0]], "at": 1.3}));
    looks(&k, &["highlight", "karaoke"], 0.0, "split");
    let v = ids(&k);
    assert_eq!(v.len(), start.len() + 1);
    call(&k.app, "subtitle", json!({"op": "merge", "clips": v[..2]}));
    looks(&k, &["highlight", "build"], 0.0, "joined");
    // a later beginning and an earlier one: what is said is said when it was
    let c = k.seq().subs[0].clips.iter().find(|c| c.name.starts_with("Out on")).unwrap().clone();
    call(&k.app, "subtitle", json!({"op": "set", "clips": [format!("clip:{}", c.id)], "start": c.start.secs() - 0.4}));
    looks(&k, &["highlight"], 0.0, "begun earlier");
    call(&k.app, "subtitle", json!({"op": "set", "clips": [format!("clip:{}", c.id)], "start": c.start.secs() + 0.08}));
    looks(&k, &["highlight"], 0.0, "begun later");
    call(&k.app, "subtitle", json!({"op": "snap", "track": "S1", "to": "speech"}));
    looks(&k, &["highlight"], 0.0, "put back to what is said");
    // shifted and moved, they are later
    call(&k.app, "subtitle", json!({"op": "shift", "track": "S1", "by": "8f"}));
    looks(&k, &["highlight", "karaoke"], 0.32, "shifted");
    let all = ids(&k);
    call(&k.app, "edit", json!({"op": "move", "clips": all, "dt": "-8f"}));
    looks(&k, &["highlight", "build"], 0.0, "moved");
    // two sentences in one caption, with the pause between them in which nothing is said
    let v = ids(&k);
    call(&k.app, "subtitle", json!({"op": "merge", "clips": v[v.len() - 2..]}));
    assert_eq!(ids(&k).len(), v.len() - 1);
    looks(&k, &["highlight", "karaoke"], 0.0, "two sentences joined");
    // and the same out of the file
    let p = Project::clone(&k.app.project());
    let p: Project = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    k.app.engine.doc.reset(p);
    looks(&k, &["karaoke"], 0.0, "out of the file");
}
#[test]
fn two_languages_on_one_timeline() {
    let _g = ONE.lock();
    nothing_kept();
    let zh: [(f64, f64, &str); 2] =
        [(0.5, 3.0, "日出 之前， 山谷 里 一片 寂静。"), (4.0, 8.0, "第一缕 光 落在 山顶， 短短 几分钟， 一切 都 变成 了 金色。")];
    let (a, b) = (record("zh.wav", &zh, 9.0), record("en.wav", &TALK, 20.0));
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "new"}));
    call(&app, "media_import", json!({"paths": [a, b]}));
    let id = |n: &str| app.project().media.values().find(|m| m.name.starts_with(n)).unwrap().id;
    let mut r = Script::new("en", heard(&TALK));
    r.add("zh-Hans", heard(&zh));
    use_recogniser(Arc::new(r));
    call(&app, "transcribe", json!({"op": "create", "ids": [id("zh")], "language": "zh"}));
    call(&app, "transcribe", json!({"op": "create", "ids": [id("en")], "language": "en"}));
    call(&app, "timeline", json!({"op": "create", "name": "both", "rate": "25", "size": [1920, 1080]}));
    call(&app, "place", json!({"sources": [{"media": id("zh")}, {"media": id("en")}], "mode": "append"}));
    let o = call(&app, "subtitle", json!({"op": "from_speech"}));
    assert_eq!(o["language"], "en", "most of it: {o}");
    let v: Vec<String> = o["subtitles"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(v[0], "日出之前 山谷里一片寂静");
    assert!(v.iter().filter(|t| pn_speech::language::looks_wide(t)).all(|t| t.lines().all(|l| l.chars().count() <= 16)), "{v:?}");
    assert!(v.iter().any(|t| t.contains("valley")));
    assert_eq!(call(&app, "subtitle", json!({"op": "check"}))["count"], 0);
}
/// What is not as the definition has it (txt-transcribe, sub-auto): more than 0.15 of the words wrong, a line that begins or ends more than 120 ms from where
/// it is said, less than ten times real time.
fn short_of(lines: &[(f64, f64, String)], t: &Transcript, times: f64) -> Vec<String> {
    let mut out = vec![];
    let truth: String = lines.iter().map(|l| format!("{} ", l.2)).collect();
    let e = pn_speech::text::error_rate(&truth, &t.text());
    if e > 0.15 {
        out.push(format!("words: {e:.3} wrong"))
    }
    if times < 10.0 {
        out.push(format!("speed: {times} times real time"))
    }
    // letter by letter, whatever the recogniser takes for a word
    let said: Vec<(char, usize)> = lines.iter().enumerate().flat_map(|(i, l)| pn_speech::text::key(&l.2).into_iter().map(move |c| (c, i))).collect();
    let heard: Vec<(char, usize)> = t.words.iter().enumerate().flat_map(|(i, w)| pn_speech::text::key(&w.text).into_iter().map(move |c| (c, i))).collect();
    let pairs = pn_speech::text::matches(&said.iter().map(|x| x.0).collect::<Vec<_>>(), &heard.iter().map(|x| x.0).collect::<Vec<_>>());
    for (i, l) in lines.iter().enumerate() {
        let of: Vec<usize> = pairs.iter().filter(|p| said[p.0].1 == i).map(|p| heard[p.1].1).collect();
        let (Some(a), Some(b)) = (of.first(), of.last()) else {
            out.push(format!("line {i}: not heard"));
            continue;
        };
        for (what, got, want) in [("begins", t.words[*a].start.secs(), l.0), ("ends", t.words[*b].end.secs(), l.1)] {
            if (got - want).abs() > 0.12 {
                out.push(format!("line {i} {what} at {got:.3}, not {want:.3}"))
            }
        }
    }
    out
}
/// The measure itself, with a recogniser of the test: what is heard as it is said is not short of anything; a word of six, 200 ms and nine times are.
#[test]
fn what_is_asked_of_a_recogniser_can_fail() {
    let lines: Vec<(f64, f64, String)> = TALK.iter().map(|l| (l.0, l.1, l.2.to_string())).collect();
    let made = |f: &dyn Fn(usize, &mut Heard)| {
        let mut h = heard(&TALK);
        h.iter_mut().enumerate().for_each(|(i, w)| f(i, w));
        Transcript { language: "en".into(), words: pn_speech::recognise::words(&h), ..Default::default() }
    };
    assert_eq!(short_of(&lines, &made(&|_, _| ()), 10.0), [""; 0]);
    let late = |from: usize, by: f64| made(&|i, w| if i >= from { (w.start, w.end) = (w.start + by, w.end + by) });
    assert_eq!(short_of(&lines, &late(0, 0.1), 10.0), [""; 0]);
    let f = short_of(&lines, &late(33, 0.2), 10.0);
    assert!(f.len() == 2 && f.iter().all(|f| f.starts_with("line 4")), "{f:?}");
    assert_eq!(short_of(&lines, &late(0, -0.2), 10.0).len(), 10);
    let wrong = |every: usize| made(&|i, w| if i % every == 3 { w.text = "xyz".into() });
    assert_eq!(short_of(&lines, &wrong(8), 10.0), [""; 0], "5 of 40");
    let f = short_of(&lines, &wrong(5), 10.0);
    assert!(f.iter().any(|f| f.starts_with("words: 0.2")), "{f:?}");
    assert_eq!(short_of(&lines, &made(&|_, _| ()), 9.9), ["speed: 9.9 times real time"]);
    let mut t = made(&|_, _| ());
    t.words.drain(7..15);
    assert!(short_of(&lines, &t, 10.0).contains(&"line 1: not heard".to_string()));
}
/// txt-transcribe: everything but the recogniser (reading the file, finding the pauses, cutting it into stretches, putting the words together, keeping
/// them) is many times faster than the recording; every second of it is listened to, once, in stretches that the recogniser takes, and no word is lost.
#[test]
fn all_but_the_recogniser_is_fast() {
    let _g = ONE.lock();
    nothing_kept();
    let lines: Vec<(f64, f64, &str)> = (0..120).map(|i| (i as f64 * 5.0 + 0.5, i as f64 * 5.0 + 4.0, "one two three four five six")).collect();
    let path = record("ten minutes.wav", &lines, 600.0);
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "new"}));
    call(&app, "media_import", json!({"paths": [path]}));
    let id = app.project().media.values().next().unwrap().id;
    let r = Arc::new(Script::new("en", heard(&lines)));
    use_recogniser(r.clone());
    let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": "en"}));
    let x = o["transcripts"][0]["times_realtime"].as_f64().unwrap();
    println!("{x} times real time");
    assert!(x >= 40.0, "{o}");
    let t = app.project().media[&id].transcripts[0].clone();
    assert_eq!(t.words.len(), 720);
    assert!(t.words.windows(2).all(|w| w[0].end <= w[1].start));
    let mut asked = r.asked();
    asked.sort_by(|a, b| a.0.total_cmp(&b.0));
    for l in &lines {
        assert_eq!(asked.iter().filter(|a| a.0 <= l.0 && a.1 >= l.1).count(), 1, "{l:?} in {asked:?}");
    }
    assert!(asked.windows(2).all(|w| w[0].1 <= w[1].0 + 1e-6) && asked.iter().all(|a| a.1 - a.0 <= 60.0), "{asked:?}");
    // once more it is there at once
    let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": "en"}));
    assert!(r.asked().len() == asked.len(), "{o}");
    nothing_kept();
    let _ = std::fs::remove_file(path);
}
/// The real recogniser on the narration of the kit. It needs the permission (which belongs to the program this runs in) and the languages on
/// this Mac; without them it says what is missing.
#[test]
#[ignore = "needs speech recognition to be allowed for the program that runs it"]
fn real_narration() {
    let _g = ONE.lock();
    use_recogniser(Arc::new(pn_speech::apple::Apple));
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit");
    let manifest: Value = serde_json::from_slice(&std::fs::read(dir.join(".meta/audio.json")).unwrap()).unwrap();
    for (lang, file) in [("en", "Audio/narration-en.wav"), ("zh-Hans", "Audio/narration-zh.wav")] {
        let l = pn_speech::Language::find(lang).unwrap();
        let s = recogniser().state(&l);
        if s != State::Ready {
            println!("{lang}: {}", s.say(&l.en));
            continue;
        }
        let app = App::new(Engine::new());
        call(&app, "project", json!({"op": "new"}));
        call(&app, "media_import", json!({"paths": [dir.join(file)]}));
        let id = app.project().media.values().next().unwrap().id;
        let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": lang, "again": true}));
        let lines: Vec<(f64, f64, String)> = manifest.as_array().unwrap().iter().find(|m| m["file"] == file).unwrap()["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| (l["start"].as_f64().unwrap(), l["end"].as_f64().unwrap(), l["text"].as_str().unwrap().to_string()))
            .collect();
        let t = app.project().media[&id].transcripts[0].clone();
        println!("{lang}: {}x realtime: {}", o["transcripts"][0]["times_realtime"], t.text());
        assert_eq!(short_of(&lines, &t, o["transcripts"][0]["times_realtime"].as_f64().unwrap()), [""; 0], "{lang}");
    }
}
/// txt-export: a transcript as TXT, CSV and SRT says when and who; a document that was not changed changes nothing; a corrected one puts its words where they
/// are said, within 80 ms, whatever the recogniser had made of them; who speaks is taken over.
#[test]
fn a_corrected_transcript_keeps_its_times() {
    let _g = ONE.lock();
    nothing_kept();
    let mut r = 11u32;
    let mut next = |n: u32| {
        r = r.wrapping_mul(1664525).wrapping_add(1013904223);
        (r >> 9) % n
    };
    const LEXICON: [&str; 16] = ["we", "had", "driven", "all", "night", "to", "see", "this", "valley", "before", "sunrise", "and", "nobody", "believed", "mountains", "could"];
    // what is said: (from, to in ms, word, speaker)
    let mut truth: Vec<(i64, i64, String, u32)> = vec![];
    let mut at = 800i64;
    for k in 0..300 {
        let who = 1 + (k / 30) as u32 % 2;
        let mut w = LEXICON[next(16) as usize].to_string();
        let len = (w.len() as i64 * 60 * (70 + next(60) as i64) / 100).max(120);
        if k % 10 == 9 {
            w.push('.')
        }
        truth.push((at, at + len, w, who));
        at += len + if k % 30 == 29 { 2500 } else if k % 10 == 9 { 520 } else { 40 + next(50) as i64 };
    }
    let seconds = at as f64 / 1000.0 + 1.0;
    let said: Vec<(f64, f64)> = truth.iter().map(|w| (w.0 as f64 / 1000.0, w.1 as f64 / 1000.0)).collect();
    let path = scratch("corrected.wav");
    let mut x: Vec<f32> = { let mut r = pn_audio::dsp::math::Rng(5); (0..(seconds * 48000.0) as usize).map(|_| r.bipolar() * 0.0004).collect() };
    for (a, b) in said {
        let (a, b) = ((a * 48000.0) as usize, (b * 48000.0) as usize);
        for i in a..b {
            let edge = ((i - a).min(b - i) as f32 / 480.0).min(1.0);
            let t = i as f32 / 48000.0;
            x[i] += edge * (0.2 * (t * 880.0).sin() + 0.08 * (t * 5200.0).sin());
        }
    }
    pn_audio::offline::write_wav(&path, 48000, 1, 16, &x).unwrap();
    let app = App::new(Engine::new());
    call(&app, "project", json!({"op": "new"}));
    call(&app, "media_import", json!({"paths": [path]}));
    let id = app.project().media.values().next().unwrap().id;
    // what a recogniser has made of it
    let mut heard: Vec<Word> = vec![];
    let mut k = 0;
    while k < truth.len() {
        let (a, b, t, who) = truth[k].clone();
        let mut say = |a: i64, b: i64, t: String| heard.push(Word { speaker: who, confidence: 0.5, ..Word::new(ms(a + next(31) as i64 - 15), ms(b + next(31) as i64 - 15), &t) });
        let inner = k % 10 > 0 && k % 10 < 8;
        match k % 23 {
            3 | 11 => say(a, b, format!("{}x", &t[..t.len() - 1])),
            5 if inner => {
                say(a, truth[k + 1].1, format!("{}q", t));
                k += 1
            }
            8 if b - a > 300 => {
                say(a, (a + b) / 2 - 20, "bla".into());
                say((a + b) / 2 + 20, b, "blub".into())
            }
            14 if inner => {}
            _ => say(a, b, t),
        }
        k += 1
    }
    let mut was = Transcript { language: "en".into(), source: "script".into(), words: heard, speakers: (1..=2).map(|id| Speaker { id, label: LabelColor::Teal, ..Default::default() }).collect(), ..Default::default() };
    was.tidy();
    app.engine.doc.edit("heard", "", |p| { p.media_mut(id)?.transcripts = vec![Arc::new(was.clone())]; Ok(()) }).unwrap();
    let now = || app.project().media[&id].transcripts[0].clone();
    let doc = |n: &str| { let f = scratch(n); let _ = std::fs::remove_file(&f); f };
    let mid = format!("media:{id}");
    // written with time and speaker, and nothing is different when it comes back as it is
    for (n, extra) in [("t.txt", json!({})), ("t.csv", json!({})), ("words.csv", json!({"detail": "words"})), ("t.srt", json!({}))] {
        let f = doc(n);
        let mut a = json!({"op": "export", "id": mid, "path": f});
        a.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let o = call(&app, "transcript", a.clone());
        assert_eq!(o["words"], was.words.len(), "{o}");
        let s = std::fs::read_to_string(&f).unwrap();
        let clock = |t: Time| { let m = (t.secs() * 1000.0).round() as i64; format!("{:02}:{:02}:{:02}.{:03}", m / 3600000, m / 60000 % 60, m / 1000 % 60, m % 1000) };
        match n {
            "t.txt" => {
                assert!(s.starts_with(&format!("[{}] Speaker 1\n", clock(was.words[0].start))), "{s}");
                assert_eq!((s.matches("Speaker 1\n").count(), s.matches("Speaker 2\n").count()), (5, 5));
            }
            "t.csv" => {
                let v: Vec<&str> = s.lines().collect();
                assert!(v[0] == "Start,End,Start (s),End (s),Speaker,Text" && v.len() >= 20 && v[1].starts_with(&format!("{},", clock(was.words[0].start))) && v[1].contains(",Speaker 1,"), "{s}");
            }
            "words.csv" => assert_eq!(s.lines().count(), was.words.len() + 1),
            _ => assert!(s.starts_with("1\n") && s.contains(" --> ") && s.contains("Speaker 1: ") && s.contains("Speaker 2: "), "{s}"),
        }
        assert!(fails(&app, "transcript", a).contains("exists"));
        let o = call(&app, "transcript", json!({"op": "import", "id": mid, "path": f, "corrected": true}));
        assert_eq!((o["changed"].as_u64(), o["timed_by"].as_str()), (Some(0), Some("sound")), "{n}: {o}");
        assert_eq!(*now(), was, "{n}");
    }
    // corrected, and Speaker 1 has a name
    let mut text = String::new();
    for (i, turn) in truth.chunks(30).enumerate() {
        let name = if i % 2 == 0 { "Anna" } else { "Speaker 2" };
        text += &format!("[00:00:00.000] {name}\n{}\n\n", turn.iter().map(|w| w.2.as_str()).collect::<Vec<_>>().join(" "));
    }
    let f = doc("fixed.txt");
    std::fs::write(&f, &text).unwrap();
    let o = call(&app, "transcript", json!({"op": "import", "id": mid, "path": f}));
    assert_eq!(o["words"], truth.len(), "{o}");
    let t = now();
    assert!(t.speakers.len() == 2 && t.speaker_name(1) == "Anna" && t.speaker_name(2) == "Speaker 2" && t.speakers[0].label == LabelColor::Teal, "{:?}", t.speakers);
    let mut worst = 0.0f64;
    for (w, (a, b, s, who)) in t.words.iter().zip(&truth) {
        assert_eq!((w.text.as_str(), w.speaker), (s.as_str(), *who));
        for (x, y) in [(w.start, *a), (w.end, *b)] {
            let e = (x.secs() * 1000.0 - y as f64).abs();
            worst = worst.max(e);
            assert!(e <= 80.0, "{:?}\n{:?}\n'{s}' of {a} to {b} ms is at {} to {}", was.words.iter().filter(|w| (w.start.secs() * 1000.0 - *a as f64).abs() < 1500.0).map(|w| (w.text.as_str(), w.start.secs(), w.end.secs())).collect::<Vec<_>>(), truth.iter().filter(|w| (w.0 - *a).abs() < 1500).map(|w| (w.2.as_str(), w.0, w.1)).collect::<Vec<_>>(), w.start.secs(), w.end.secs());
        }
    }
    assert!(worst > 5.0, "{worst}");
    app.engine.doc.undo();
    assert_eq!(*now(), was, "one step");
    // the same in a table, with a new speaker
    let mut table = String::from("Speaker,Text\n");
    for (i, turn) in truth.chunks(30).enumerate() {
        table += &format!("{},\"{}\"\n", if i == 2 { "Carl" } else { ["Speaker 1", "Speaker 2"][i % 2] }, turn.iter().map(|w| w.2.as_str()).collect::<Vec<_>>().join(" "));
    }
    let f = doc("fixed.csv");
    std::fs::write(&f, &table).unwrap();
    call(&app, "transcript", json!({"op": "import", "id": mid, "path": f}));
    assert!(now().speakers.len() == 3 && now().speaker_name(3) == "Carl" && now().words[60..90].iter().all(|w| w.speaker == 3) && now().words[..30].iter().all(|w| w.speaker == 1), "{:?}", now().speakers);
    // a part of it, of one speaker, and of a timeline by its timecode
    let f = doc("carl.txt");
    let o = call(&app, "transcript", json!({"op": "export", "id": mid, "path": f, "name": "Carl"}));
    assert_eq!((o["words"].as_u64(), o["parts"].as_u64()), (Some(30), Some(1)), "{o}");
    call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25"}));
    call(&app, "place", json!({"source": {"media": mid}, "at": 2.0, "mode": "overwrite"}));
    let seq = app.project().active_sequence;
    app.engine.doc.edit("tc", "", |p| { p.seq_mut(seq)?.start_tc = Time::SECOND * 3600; Ok(()) }).unwrap();
    let f = doc("line.txt");
    call(&app, "transcript", json!({"op": "export", "path": f}));
    let s = std::fs::read_to_string(&f).unwrap();
    assert!(s.starts_with("[01:00:02:"), "{}", &s[..40]);
    // refused, and nothing is changed
    let was = now();
    let other = doc("other.txt");
    std::fs::write(&other, "A recipe for bread: flour, water, salt. Knead it well and let it rest for an hour in a warm place.").unwrap();
    let odd = doc("odd.csv");
    std::fs::write(&odd, "a,b\n1,2\n").unwrap();
    for (a, words) in [
        (json!({"op": "import", "id": mid, "path": other}), "little in common"),
        (json!({"op": "import", "id": mid, "path": odd}), "'Text'"),
        (json!({"op": "import", "id": mid, "path": scratch("corrected.wav"), "corrected": true}), "is not read"),
        (json!({"op": "export", "id": mid, "path": doc("t.pdf")}), ".txt"),
        (json!({"op": "export", "id": mid, "path": doc("x.txt"), "name": "Nobody"}), "nobody called"),
    ] {
        let e = fails(&app, "transcript", a.clone());
        assert!(e.contains(words), "{a}: {e}");
    }
    assert_eq!(now(), was);
}
/// sub-link-convert: captions that are linked go with their clip, to the frame, whatever is done with it; they are not cut, trimmed or slipped with it, and
/// belong to the part that most of them lies over when it is divided.
#[test]
fn linked_captions_go_with_their_clips() {
    let _g = ONE.lock();
    let k = kit("linked captions");
    k.listen();
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let seq = k.seq();
    let n = seq.subs[0].clips.len();
    assert!(n >= 5);
    // one above nothing
    call(&k.app, "subtitle", json!({"op": "add", "text": "The end", "at": seq.duration().secs() + 1.0, "dur": 2.0, "track": "S1"}));
    let o = call(&k.app, "subtitle", json!({"op": "link", "track": "S1"}));
    assert_eq!((o["linked"].as_u64(), o["alone"].as_array().map(Vec::len)), (Some(n as u64), Some(1)), "{o}");
    let q = k.seq();
    let (v, a) = (q.video[0].clips[0].clone(), q.audio[0].clips[0].clone());
    assert!(a.link != 0 && q.subs[0].clips[..n].iter().all(|c| c.link == a.link) && q.subs[0].clips[n].link == 0 && v.link == a.link);
    let undone = |k: &Kit| { k.undo(); let s = k.seq(); assert_eq!((&s.video, &s.audio), (&q.video, &q.audio)); assert_eq!(s.subs, q.subs); assert_eq!(s, q) };
    let offsets = |s: &Sequence| -> Vec<(Id, Time, Time)> {
        let home = s.audio[0].clips.iter().find(|c| c.id == a.id).unwrap().start;
        s.subs[0].clips.iter().filter(|c| c.link != 0).map(|c| (c.id, c.start - home, c.dur)).collect()
    };
    let was = offsets(&q);
    // moved by many ways: picture, sound, or a caption itself
    for (id, by) in [(v.id, 3.0), (a.id, 7.48), (q.subs[0].clips[2].id, 1.2), (v.id, 11.04)] {
        call(&k.app, "edit", json!({"op": "move", "clips": [format!("clip:{id}")], "dt": by}));
        let s = k.seq();
        assert_eq!(offsets(&s), was, "by {by}");
        assert_eq!(s.audio[0].clips[0].start, Time::from_secs(by).max(Time::ZERO));
        undone(&k);
    }
    // without the link only what is named
    call(&k.app, "edit", json!({"op": "move", "clips": [format!("clip:{}", v.id)], "dt": 3.0, "linked": false}));
    assert_eq!(k.seq().subs, q.subs);
    undone(&k);
    // trims, slips: the captions stay as they are
    for (tool, args) in [
        ("trim", json!({"op": "resize", "clip": format!("clip:{}", v.id), "edge": "head", "delta": 0.2})),
        ("trim", json!({"op": "resize", "clip": format!("clip:{}", v.id), "edge": "tail", "delta": -0.4})),
        ("trim", json!({"op": "resize", "clip": format!("clip:{}", q.subs[0].clips[1].id), "edge": "tail", "delta": -0.2})),
    ] {
        call(&k.app, tool, args.clone());
        let s = k.seq();
        let same = |x: &ClipRef, y: &ClipRef| (x.start, x.dur, &x.gen_params) == (y.start, y.dur, &y.gen_params);
        if args["clip"] != format!("clip:{}", q.subs[0].clips[1].id) {
            assert!(s.subs[0].clips.iter().zip(&q.subs[0].clips).all(|(x, y)| same(x, y)), "{args}");
            assert_eq!(s.video[0].clips[0].dur, s.audio[0].clips[0].dur, "{args}");
        } else {
            assert_eq!((&s.video, &s.audio), (&q.video, &q.audio), "a caption takes no clip along");
            assert_ne!(s.subs, q.subs);
        }
        undone(&k);
    }
    call(&k.app, "trim", json!({"op": "resize", "clip": format!("clip:{}", a.id), "edge": "tail", "delta": -2}));
    let short = k.seq();
    let o = call(&k.app, "trim", json!({"op": "slip", "clip": format!("clip:{}", a.id), "delta": 0.4}));
    let s = k.seq();
    assert!(o["applied_f"] == 10 && s.audio[0].clips[0].src_in != short.audio[0].clips[0].src_in && s.subs == short.subs, "{o}");
    k.undo();
    undone(&k);
    // divided in the middle of a caption: the caption stays whole, and belongs to the part that most of it lies over
    let c = q.subs[0].clips[2].clone();
    let at = c.start + c.dur * 3 / 4;
    let at = q.rate.snap(at);
    call(&k.app, "edit", json!({"op": "split", "clips": [format!("clip:{}", v.id)], "at": at.secs()}));
    let s = k.seq();
    assert_eq!(s.subs[0].clips.len(), q.subs[0].clips.len());
    assert_eq!((s.video[0].clips.len(), s.audio[0].clips.len()), (2, 2));
    let (l, r) = (s.audio[0].clips[0].link, s.audio[0].clips[1].link);
    assert!(l != 0 && r != 0 && l != r && s.video[0].clips[1].link == r);
    for c in s.subs[0].clips[..n].iter() {
        assert_eq!(c.link, if c.start + c.dur / 2 < at { l } else { r }, "{:?}", c.name);
    }
    call(&k.app, "edit", json!({"op": "move", "clips": [format!("clip:{}", s.audio[0].clips[1].id)], "dt": 4.0}));
    let m = k.seq();
    for (x, y) in m.subs[0].clips[..n].iter().zip(&s.subs[0].clips[..n]) {
        assert_eq!(x.start - y.start, if y.link == r { Time::SECOND * 4 } else { Time::ZERO });
    }
    k.undo();
    undone(&k);
    // gone with it, and let go
    call(&k.app, "edit", json!({"op": "delete", "clips": [format!("clip:{}", v.id)]}));
    assert_eq!(k.seq().subs[0].clips.len(), 1);
    undone(&k);
    let o = call(&k.app, "subtitle", json!({"op": "unlink", "clips": [format!("clip:{}", q.subs[0].clips[0].id)]}));
    assert_eq!(o["unlinked"], 1);
    assert!(k.seq().subs[0].clips[0].link == 0 && k.seq().subs[0].clips[1].link != 0);
    assert!(fails(&k.app, "subtitle", json!({"op": "unlink", "clips": [format!("clip:{}", q.subs[0].clips[n].id)]})).contains("linked"));
    assert!(fails(&k.app, "subtitle", json!({"op": "link", "clips": [format!("clip:{}", q.subs[0].clips[n].id)]})).contains("no clip"));
    // on locked tracks nothing
    call(&k.app, "track", json!({"op": "set", "track": "S1", "values": {"locked": true}}));
    assert!(fails(&k.app, "subtitle", json!({"op": "link", "track": "S1"})).contains("locked"));
}
/// sub-link-convert: a caption that is linked is not divided, has edges of its own, belongs to the part that says most of it, and is let go when its clip goes alone.
#[test]
fn a_linked_caption_is_itself() {
    let _g = ONE.lock();
    let k = kit("caption itself");
    k.listen();
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    call(&k.app, "subtitle", json!({"op": "link", "track": "S1"}));
    let q = k.seq();
    let (v, a) = (q.video[0].clips[0].clone(), q.audio[0].clips[0].clone());
    let cl = |c: &Clip| format!("clip:{}", c.id);
    let c = q.subs[0].clips[2].clone();
    // a cut of a track divides what is linked on others, and no caption
    call(&k.app, "edit", json!({"op": "split", "tracks": ["V1"], "at": q.rate.snap(c.start + c.dur / 2).secs()}));
    let s = k.seq();
    assert_eq!((s.video[0].clips.len(), s.audio[0].clips.len(), s.subs[0].clips.len()), (2, 2, q.subs[0].clips.len()));
    k.undo();
    // most of it lies behind the cut; linked again by what is said, where the words are
    let at = q.rate.snap(c.start + c.dur / 4);
    call(&k.app, "edit", json!({"op": "split", "clips": [cl(&v)], "at": at.secs()}));
    let s = k.seq();
    assert_eq!(s.subs[0].clips[2].link, s.audio[0].clips[1].link);
    call(&k.app, "subtitle", json!({"op": "unlink", "clips": [cl(&c)]}));
    call(&k.app, "subtitle", json!({"op": "link", "clips": [cl(&c)]}));
    assert_eq!(k.seq().subs[0].clips[2].link, s.audio[0].clips[1].link, "the part that says most of it");
    (0..3).for_each(|_| k.undo());
    assert_eq!(k.seq(), q);
    // its clips go alone: it stays, and is linked to nothing
    call(&k.app, "edit", json!({"op": "delete", "clips": [cl(&v), cl(&a)], "linked": false}));
    let s = k.seq();
    assert!(s.subs[0].clips.len() == q.subs[0].clips.len() && s.subs[0].clips.iter().all(|c| c.link == 0), "{:?}", s.subs[0].clips.iter().map(|c| c.link).collect::<Vec<_>>());
    k.undo();
    // one alone in the group has edges of its own
    let others: Vec<String> = q.subs[0].clips.iter().filter(|x| x.id != c.id).map(|x| cl(x)).collect();
    call(&k.app, "subtitle", json!({"op": "unlink", "clips": others}));
    for (edge, d) in [("head", 0.2), ("tail", -0.4)] {
        call(&k.app, "trim", json!({"op": "resize", "clip": cl(&v), "edge": edge, "delta": d}));
        let x = k.seq().subs[0].clips[2].clone();
        assert_eq!((x.start, x.dur), (c.start, c.dur), "{edge}");
        k.undo();
    }
    // one that begins with its clip is cut with it there, and takes it nowhere
    let first = q.subs[0].clips[0].clone();
    call(&k.app, "subtitle", json!({"op": "set", "clips": [cl(&first)], "start": 0.0}));
    call(&k.app, "subtitle", json!({"op": "link", "clips": [cl(&first)]}));
    let s = k.seq();
    call(&k.app, "trim", json!({"op": "resize", "clip": cl(&first), "edge": "head", "delta": 0.2}));
    assert!((&k.seq().video, &k.seq().audio) == (&s.video, &s.audio) && k.seq().subs != s.subs);
    k.undo();
    call(&k.app, "trim", json!({"op": "resize", "clip": cl(&v), "edge": "head", "delta": 0.2}));
    assert_eq!((k.seq().video[0].clips[0].start, k.seq().subs[0].clips[0].start), (Time::SECOND / 5, Time::SECOND / 5));
    k.undo();
    // where nobody speaks and nothing is seen it belongs to what is heard
    call(&k.app, "subtitle", json!({"op": "add", "text": "(music)", "at": k.music.end().secs() - 2.5, "dur": 2.0, "track": "S1"}));
    let m = k.seq().subs[0].clips.last().unwrap().clone();
    call(&k.app, "subtitle", json!({"op": "link", "clips": [cl(&m)]}));
    let s = k.seq();
    let music = s.audio.iter().flat_map(|t| &t.clips).find(|c| c.id == k.music.id).unwrap();
    assert!(music.link != 0 && s.subs[0].clips.last().unwrap().link == music.link);
}
/// sub-link-convert: translations of a caption stay its pair and come along: linked, moved, shifted, translated again, unlinked; a pair alone is divided and
/// trimmed as one, as ever.
#[test]
fn translations_come_along() {
    let _g = ONE.lock();
    let k = kit("caption twins");
    k.listen();
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    let n = k.seq().subs[0].clips.len();
    let texts: Vec<String> = (0..n).map(|i| format!("第{i}句")).collect();
    call(&k.app, "subtitle", json!({"op": "translate", "track": "S1", "language": "zh-Hans", "texts": texts}));
    let q = k.seq();
    let links = |s: &Sequence, t: usize| s.subs[t].clips.iter().map(|c| c.link).collect::<Vec<_>>();
    assert!(q.subs.len() == 2 && links(&q, 0) == links(&q, 1) && links(&q, 0).iter().all(|l| *l != 0));
    // a pair alone: one cut divides both, one trim takes both along
    let c = q.subs[0].clips[1].clone();
    call(&k.app, "edit", json!({"op": "split", "clips": [format!("clip:{}", c.id)], "at": q.rate.snap(c.start + c.dur / 2).secs()}));
    let s = k.seq();
    assert_eq!((s.subs[0].clips.len(), s.subs[1].clips.len(), links(&s, 0) == links(&s, 1)), (n + 1, n + 1, true));
    assert!(links(&s, 0)[1] != 0 && links(&s, 0)[2] != 0 && links(&s, 0)[1] != links(&s, 0)[2], "two pairs: {:?}", links(&s, 0));
    k.undo();
    call(&k.app, "trim", json!({"op": "resize", "clip": format!("clip:{}", c.id), "edge": "tail", "delta": -0.2}));
    assert_eq!(k.seq().subs[0].clips[1].dur, k.seq().subs[1].clips[1].dur);
    assert_ne!(k.seq().subs[1].clips[1].dur, c.dur);
    k.undo();
    assert_eq!(k.seq(), q);
    // of three languages one goes: the other two stay a pair
    call(&k.app, "subtitle", json!({"op": "translate", "track": "S1", "language": "de", "texts": (0..n).map(|i| format!("Satz {i}")).collect::<Vec<_>>()}));
    let s = k.seq();
    assert!(s.subs.len() == 3 && links(&s, 2) == links(&s, 0));
    call(&k.app, "edit", json!({"op": "delete", "clips": [format!("clip:{}", s.subs[2].clips[1].id)], "linked": false}));
    let m = k.seq();
    assert!(m.subs[2].clips.len() == n - 1 && links(&m, 0) == links(&q, 0) && links(&m, 1) == links(&q, 1), "{:?}", links(&m, 0));
    k.undo();
    k.undo();
    // linked to the clip that says them: both
    let o = call(&k.app, "subtitle", json!({"op": "link", "track": "S1"}));
    let s = k.seq();
    let home = s.audio[0].clips[0].link;
    assert!(home != 0 && links(&s, 0).iter().chain(&links(&s, 1)).all(|l| *l == home), "{o}");
    // one that is shifted takes its translation along, and no other
    call(&k.app, "subtitle", json!({"op": "shift", "clips": [format!("clip:{}", c.id)], "by": 0.08}));
    let m = k.seq();
    for t in 0..2 {
        for (i, (x, y)) in m.subs[t].clips.iter().zip(&s.subs[t].clips).enumerate() {
            assert_eq!(x.start != y.start, i == 1, "S{} {i}", t + 1);
        }
    }
    k.undo();
    // where a translation is missing, nothing else is taken for it
    call(&k.app, "edit", json!({"op": "delete", "clips": [format!("clip:{}", s.subs[1].clips[1].id)], "linked": false}));
    let less = k.seq();
    call(&k.app, "subtitle", json!({"op": "shift", "clips": [format!("clip:{}", c.id)], "by": 0.08}));
    assert!(k.seq().subs[1] == less.subs[1] && k.seq().subs[0] != less.subs[0]);
    k.undo();
    k.undo();
    // translated again: the same ones have the new text
    let again: Vec<String> = (0..n).map(|i| format!("又{i}句")).collect();
    let o = call(&k.app, "subtitle", json!({"op": "translate", "track": "S1", "language": "zh-Hans", "texts": again}));
    let m = k.seq();
    assert!(o["new"] == 0 && m.subs[1].clips.len() == n && m.subs[1].clips.iter().enumerate().all(|(i, c)| c.gen_params.text("text") == format!("又{i}句")), "{o}");
    k.undo();
    // let go: pairs again, each of its own
    call(&k.app, "subtitle", json!({"op": "unlink", "track": "S1"}));
    let m = k.seq();
    let v = links(&m, 0);
    let set: std::collections::HashSet<Id> = v.iter().copied().collect();
    assert!(v == links(&m, 1) && set.len() == n && !set.contains(&home) && !set.contains(&0), "{v:?}");
    assert!(fails(&k.app, "subtitle", json!({"op": "unlink", "track": "S1"})).contains("linked"), "a translation is no clip");
    k.undo();
    // unpaired while it is linked: the first stays with the clip
    call(&k.app, "subtitle", json!({"op": "unpair", "track": "S1"}));
    let m = k.seq();
    assert!(links(&m, 0).iter().all(|l| *l == home) && links(&m, 1).iter().all(|l| *l == 0), "{:?} {:?}", links(&m, 0), links(&m, 1));
    assert!(fails(&k.app, "subtitle", json!({"op": "unpair", "track": "S1"})).contains("no pair"));
    // and paired again: the translation goes with the clip as well
    call(&k.app, "subtitle", json!({"op": "pair", "track": "S1", "with": "S2"}));
    assert!(links(&k.seq(), 1).iter().all(|l| *l == home));
}
/// sub-link-convert: captions become titles that look the same, over everything, and titles become captions that look the same; back and forth it is what it was.
#[test]
fn captions_become_titles_and_back() {
    let _g = ONE.lock();
    let k = kit("captions to titles");
    k.listen();
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    call(&k.app, "subtitle", json!({"op": "from_speech"}));
    call(&k.app, "subtitle", json!({"op": "style", "preset": "karaoke", "values": {"size": 60, "position": [0.45, 0.7]}}));
    let first = k.seq().subs[0].clips[0].id;
    call(&k.app, "subtitle", json!({"op": "clip_style", "clips": [format!("clip:{first}")], "values": {"color": "#ff0000", "italic": true}}));
    call(&k.app, "title", json!({"op": "style", "clips": [format!("clip:{first}")], "values": {"underline": true}, "find": "valley"}));
    let was = k.seq();
    // the picture at many times: the letters with their looks
    let picture = |q: &SequenceRef, c: &ClipRef, f: i64| { let t = q.rate.from_frame(f); (pn_render::titles::params(q, c).into_owned(), drawn(&k.app, q, c, t)) };
    let at = |c: &Clip, r: FrameRate| -> Vec<i64> { (r.to_frame(c.start)..r.to_frame(c.end())).step_by(7).collect() };
    let all: Vec<_> = was.subs[0].clips.iter().map(|c| at(c, was.rate).into_iter().map(|f| picture(&was, c, f)).collect::<Vec<_>>()).collect();
    let o = call(&k.app, "subtitle", json!({"op": "convert", "into": "titles", "track": "S1"}));
    let now = k.seq();
    assert!(now.subs[0].clips.is_empty() && now.video.len() == 2, "{o}");
    let ids = |v: &[ClipRef]| v.iter().map(|c| (c.id, c.start, c.dur, c.words.clone(), c.runs.clone())).collect::<Vec<_>>();
    assert_eq!(ids(&now.video[1].clips), ids(&was.subs[0].clips));
    let values = |p: &ParamSet| -> Vec<String> { schemas::title().defs.iter().map(|d| format!("{} {:?} {:?} {}", d.id, p.value(schemas::title(), d.id, Time::ZERO), p.keys(d.id), p.text(d.id))).collect() };
    for (c, a) in now.video[1].clips.iter().zip(&all) {
        for (f, x) in at(c, now.rate).into_iter().zip(a) {
            let y = picture(&now, c, f);
            assert_eq!((values(&x.0), &x.1), (values(&y.0), &y.1), "'{}' at {f}", c.name);
        }
    }
    assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
    // and back
    let o = call(&k.app, "subtitle", json!({"op": "convert", "into": "captions", "clips": now.video[1].clips.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>()}));
    let back = k.seq();
    assert_eq!((o["track"].as_str(), back.subs[0].clips.clone()), (Some("S1"), was.subs[0].clips.clone()), "{o}");
    // each way is one step
    k.undo();
    assert_eq!(k.seq(), now);
    k.undo();
    assert_eq!(k.seq(), was);
    // above everything that is seen there, although a track below is free
    call(&k.app, "track", json!({"op": "add", "kind": "video"}));
    call(&k.app, "edit", json!({"op": "move", "clips": [format!("clip:{}", was.video[0].clips[0].id)], "dtrack": 1, "dt": 0, "linked": false}));
    call(&k.app, "subtitle", json!({"op": "convert", "into": "titles", "track": "S1"}));
    let q = k.seq();
    let of = |f: &dyn Fn(&Clip) -> bool| q.video.iter().position(|t| t.clips.iter().any(|c| f(c))).unwrap();
    assert!(q.video[0].clips.is_empty() && of(&|c| c.kind == ClipKind::Title) > of(&|c| c.kind == ClipKind::Media), "{:?}", q.video.iter().map(|t| t.clips.len()).collect::<Vec<_>>());
    (0..3).for_each(|_| k.undo());
    assert_eq!(k.seq(), was);
    // a title that somebody placed, in a look of its own: the caption of a fresh track has the same letters
    call(&k.app, "title", json!({"op": "add", "text": "Chapter one", "preset": "lower_third", "at": 1.0, "dur": 2.0}));
    let q = k.seq();
    let t = q.video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).unwrap().clone();
    let x = picture(&q, &t, q.rate.to_frame(t.start) + 20);
    call(&k.app, "subtitle", json!({"op": "convert", "into": "captions", "clips": [format!("clip:{}", t.id)]}));
    let q = k.seq();
    let (tr, c) = q.subs.iter().find_map(|s| s.clips.iter().find(|c| c.id == t.id).map(|c| (s, c))).unwrap();
    assert!(q.subs.len() == 2 && tr.id == q.subs[1].id, "S1 has captions at that time");
    let y = picture(&q, c, q.rate.to_frame(c.start) + 20);
    assert_eq!((values(&x.0), x.1), (values(&y.0), y.1));
    // refused: what is no title, two at one time, a track that is in use
    let (v, a) = (was.video[0].clips[0].id, was.audio[0].clips[0].id);
    for id in [v, a] {
        assert!(fails(&k.app, "subtitle", json!({"op": "convert", "into": "captions", "clips": [format!("clip:{id}")]})).contains("no title"));
    }
    k.undo();
    assert!(fails(&k.app, "subtitle", json!({"op": "convert", "into": "captions", "track": "S1", "clips": [format!("clip:{}", t.id)]})).contains("another track"));
    assert!(fails(&k.app, "subtitle", json!({"op": "convert", "into": "titles", "clips": [format!("clip:{v}")]})).to_lowercase().contains("subtitle"));
}
/// sub-link-convert: a nested timeline shows its captions, in the picture of the one it is in.
#[test]
fn a_nested_timeline_shows_its_captions() {
    let _g = ONE.lock();
    let k = kit("nested captions");
    call(&k.app, "subtitle", json!({"op": "add", "text": "INSIDE", "at": 2.0, "dur": 2.0}));
    let inner = k.seq();
    call(&k.app, "timeline", json!({"op": "create", "name": "outer", "rate": "25"}));
    call(&k.app, "place", json!({"source": {"kind": "compound", "timeline": format!("timeline:{}", inner.id)}, "at": 0.0, "mode": "overwrite"}));
    let q = k.app.project().active().unwrap().clone();
    // white letters on black: the picture of the film is offline, so it is hidden inside
    k.app.engine.doc.edit("hide", "", |p| { Arc::make_mut(&mut p.seq_mut(inner.id)?.video[0]).muted = true; Ok(()) }).unwrap();
    let q = k.app.project().seq(q.id).cloned().unwrap();
    let white = |t: f64| k.app.engine.render_frame(&q, Time::from_secs(t), &pn_render::RenderOpts::new(640, 360)).unwrap().px.iter().filter(|p| p[0] > 0.7 && p[1] > 0.7 && p[2] > 0.7).count();
    let inside = k.app.project().seq(inner.id).cloned().unwrap();
    // (as much light as it has inside; a picture in a picture is a little softer)
    let light = |q: &SequenceRef| k.app.engine.render_frame(q, Time::from_secs(3.0), &pn_render::RenderOpts::new(640, 360)).unwrap().px.iter().map(|p| p[0] as f64).sum::<f64>();
    let (here, there) = (light(&q), light(&inside));
    assert!(there > 20.0 && (here / there - 1.0).abs() < 0.1, "{here} and {there}");
    assert!(white(3.0) > 30 && white(5.0) == 0 && white(1.0) == 0, "{} {} {}", white(3.0), white(5.0), white(1.0));
    // and one that is hidden inside is hidden
    k.app.engine.doc.edit("hide", "", |p| { Arc::make_mut(&mut p.seq_mut(inner.id)?.subs[0]).muted = true; Ok(()) }).unwrap();
    let q = k.app.project().seq(q.id).cloned().unwrap();
    assert_eq!(k.app.engine.render_frame(&q, Time::from_secs(3.0), &pn_render::RenderOpts::new(640, 360)).unwrap().px.iter().filter(|p| p[0] > 0.7).count(), 0);
}
/// aud-checkerboard: what each speaker says goes to a track of its own, by the labels of the transcript, at the time at which it is; the crossfades add up to
/// what was there; shot by shot two tracks take turns.
#[test]
fn mixed_dialogue_is_parted_onto_tracks() {
    let _g = ONE.lock();
    let k = kit("checkerboard");
    let a = k.seq().audio[0].clips[0].clone();
    assert!(fails(&k.app, "audio_process", json!({"op": "checkerboard", "clips": [a.id], "by": "speaker"})).contains("told apart"));
    k.listen();
    // Anna, Bo, Anna, Cy, Anna: by sentences; one word nobody is known to say
    let who = |t: Time| match t.secs() { t if t < 3.5 => 1, t if t < 8.0 => 2, t if t < 11.0 => 1, t if t < 16.5 => 3, _ => 1 };
    k.app.engine.doc.edit("who", "", |p| {
        let m = p.media_mut(k.talk)?;
        let t = Arc::make_mut(&mut m.transcripts[0]);
        t.speakers = ["Anna", "Bo", "Cy"].iter().enumerate().map(|(i, n)| Speaker { id: i as u32 + 1, name: n.to_string(), ..Default::default() }).collect();
        t.words.iter_mut().for_each(|w| w.speaker = who(w.start));
        t.words[3].speaker = 0;
        Ok(())
    }).unwrap();
    call(&k.app, "param_set", json!({"target": "track:A1", "values": {"volume": -3.0, "pan": 20.0}}));
    let was = k.seq();
    let mix = |s: &SequenceRef| -> Vec<f32> {
        let mut p = Project::clone(&k.app.project());
        // (the music of the kit is offline)
        let music = k.music.id;
        for t in &mut p.seq_mut(s.id).unwrap().audio {
            Arc::make_mut(t).clips.retain(|c| c.id != music)
        }
        let q = p.active().unwrap().clone();
        let mut x = vec![0f32; 48000 * 20 * 2];
        pn_audio::OfflineMix::new(&Arc::new(p), &q, 48000, k.app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
        x
    };
    let before = mix(&was);
    let o = call(&k.app, "audio_process", json!({"op": "checkerboard", "clips": [a.id], "by": "speaker"}));
    let q = k.seq();
    assert_eq!((o["count"].as_u64(), q.audio.len()), (Some(5), 4), "{o}");
    let names: Vec<&str> = q.audio.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names[..3], ["Anna", "Bo", "Cy"], "{names:?}");
    assert_eq!(q.audio.iter().map(|t| t.clips.len()).collect::<Vec<_>>(), [3, 1, 1, 1]);
    // every word that is heard is on the track of who says it, once
    let said = pn_speech::timeline::said(&k.app.project(), &q, false);
    assert_eq!(said.len(), 40, "every word once");
    for w in &said {
        let t = q.audio.iter().find(|t| t.id == w.track).unwrap();
        assert_eq!(t.name, ["Anna", "Bo", "Cy"][who(w.start) as usize - 1], "'{}' at {}", w.text, w.start.secs());
    }
    // the cuts lie in the pauses, the parts overlap by the crossfade, and each plays what was there
    let mut parts: Vec<ClipRef> = q.audio[..3].iter().flat_map(|t| t.clips.clone()).collect();
    parts.sort_by_key(|c| c.start);
    for (x, y) in parts.iter().zip(&parts[1..]) {
        assert_eq!((x.end() - y.start, x.fade_out, y.fade_in), (ms(20), ms(20), ms(20)));
        let mid = x.end() - ms(10);
        assert!(said.iter().all(|w| w.end <= mid || w.start >= mid), "{}", mid.secs());
        // in the middle of the pause
        let (e, s) = (said.iter().filter(|w| w.end <= mid).map(|w| w.end).max().unwrap(), said.iter().filter(|w| w.start >= mid).map(|w| w.start).min().unwrap());
        assert!((mid - e - (s - mid)).abs() <= Time::SECOND / 20_000, "{} to {} is parted at {}", e.secs(), s.secs(), mid.secs());
    }
    assert!(parts.iter().all(|c| c.start - c.src_in == a.start - a.src_in && c.link == a.link) && parts[0].id == a.id);
    assert_eq!((parts[0].start, parts[4].end()), (a.start, a.end()));
    let worst = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    let after = mix(&q);
    assert!(worst(&before, &after) < 2e-4, "{}", worst(&before, &after));
    // the strips of the new tracks are the one they come from
    assert!(q.audio[1].audio == q.audio[0].audio && q.audio[2].audio == q.audio[0].audio);
    assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
    k.undo();
    assert_eq!(k.seq(), was, "one step");
    // without crossfades the parts lie edge to edge
    call(&k.app, "audio_process", json!({"op": "checkerboard", "clips": [a.id], "by": "speaker", "crossfade": 0}));
    let mut parts: Vec<ClipRef> = k.seq().audio[..3].iter().flat_map(|t| t.clips.clone()).collect();
    parts.sort_by_key(|c| c.start);
    assert!(parts.windows(2).all(|w| w[0].end() == w[1].start));
    k.undo();
    // by the shots: two tracks in turn
    k.app.engine.doc.edit("shots", "", |p| {
        for t in [5.0, 9.0, 14.0] {
            pn_model::edit::split(p, k.seq, Time::from_secs(t), &[was.video[0].id], false)?;
        }
        Ok(())
    }).unwrap();
    let was = k.seq();
    let o = call(&k.app, "audio_process", json!({"op": "checkerboard", "clips": [was.audio[0].clips[0].id], "by": "shot"}));
    let q = k.seq();
    assert_eq!((o["count"].as_u64(), q.audio.len()), (Some(4), 3), "{o}");
    let spans = |t: &TrackRef| t.clips.iter().map(|c| ((c.start.secs() * 100.0).round() / 100.0, (c.end().secs() * 100.0).round() / 100.0)).collect::<Vec<_>>();
    assert_eq!(spans(&q.audio[0]), [(0.0, 5.01), (8.99, 14.01)]);
    assert_eq!(spans(&q.audio[1]), [(4.99, 9.01), (13.99, 20.0)]);
    assert!(worst(&before, &mix(&q)) < 2e-4);
    k.undo();
    // refused: no cut, pictures, a crossfade that is too long, a locked track; and nothing is changed
    let v = was.video[0].clips[0].id;
    call(&k.app, "track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    let locked = k.seq();
    for (args, words) in [
        (json!({"op": "checkerboard", "clips": [v], "by": "shot"}), "not sound"),
        (json!({"op": "checkerboard", "clips": [a.id], "by": "speaker", "crossfade": 3}), "1 second"),
        (json!({"op": "checkerboard", "clips": [a.id], "by": "speaker"}), "locked"),
    ] {
        let e = fails(&k.app, "audio_process", args.clone());
        assert!(e.contains(words), "{args}: {e}");
    }
    assert_eq!(k.seq(), locked);
}
/// aud-checkerboard: a clip whose volume moves, one that plays a quarter faster: the parts together are what was heard (judged on fcab7fa9).
#[test]
fn parts_of_a_clip_with_a_volume_and_a_speed_add_up() {
    parts_add_up(&[("plain", 100.0, false), ("volume", 100.0, false), ("faster", 125.0, false), ("short fades", 100.0, false)]);
}
/// The same of fades that are longer than what the first and the last speaker say.
#[test]
fn parts_of_a_clip_with_long_fades_add_up() {
    parts_add_up(&[("fades", 100.0, true)]);
}
/// Fades of every curve that reach over several parts from both sides, of a clip whose volume moves too, and at another speed.
#[test]
fn parts_of_a_clip_with_fades_over_several_of_them_add_up() {
    parts_add_up(&[("fades linear", 100.0, false), ("fades logarithmic", 100.0, false), ("fades exponential ridden", 100.0, false), ("fades s_curve", 80.0, false), ("fades equal_power ridden", 100.0, false)]);
}
fn parts_add_up(cases: &[(&str, f64, bool)]) {
    let _g = ONE.lock();
    for &(what, percent, long) in cases {
        let k = kit(&format!("checkerboard {what}"));
        let a = k.seq().audio[0].clips[0].clone();
        k.listen();
        let who = |t: Time| match t.secs() { t if t < 3.5 => 1, t if t < 8.0 => 2, t if t < 11.0 => 1, t if t < 16.5 => 3, _ => 1 };
        k.app.engine.doc.edit("who", "", |p| {
            let m = p.media_mut(k.talk)?;
            let t = Arc::make_mut(&mut m.transcripts[0]);
            t.speakers = ["安娜", "Bo", "Cy"].iter().enumerate().map(|(i, n)| Speaker { id: i as u32 + 1, name: n.to_string(), ..Default::default() }).collect();
            t.words.iter_mut().for_each(|w| w.speaker = who(w.start));
            Ok(())
        }).unwrap();
        let cl = format!("clip:{}", a.id);
        if let Some(curve) = what.strip_prefix("fades ").map(|x| x.trim_end_matches(" ridden")) {
            // (the one that rises and the one that falls are not the same curve)
            let out = if what.ends_with("ridden") { curve } else { "exponential" };
            call(&k.app, "fade", json!({"op": "set", "clips": [cl], "in": 9.5, "out": 10.0, "curve_in": curve, "curve_out": out}));
        }
        if what == "volume" || what.ends_with("ridden") {
            for (t, v) in [(0.5, -12.0), (6.0, 0.0), (9.0, -9.0), (19.0, 3.0)] {
                call(&k.app, "keyframe", json!({"op": "add", "target": cl, "param": "volume", "at": t, "value": v}));
            }
        }
        // (an equaliser of the track: every part goes through one)
        if what == "plain" {
            let o = call(&k.app, "fx", json!({"op": "add", "target": "track:A1", "type": "eq"}));
            let fx = o["fx"][0].clone();
            call(&k.app, "param_set", json!({"target": fx, "values": {"eq3_gain": 9.0}}));
        }
        if percent != 100.0 {
            call(&k.app, "speed", json!({"op": "set", "clips": [cl], "percent": percent, "preserve_pitch": false}));
        }
        if long {
            call(&k.app, "fade", json!({"op": "set", "clips": [cl], "in": 6.0, "out": 5.0}));
        }
        if what == "short fades" {
            call(&k.app, "fade", json!({"op": "set", "clips": [cl], "in": 2.0, "out": 1.5, "curve_in": "logarithmic", "curve_out": "exponential"}));
        }
        let was = k.seq();
        let mix = |s: &SequenceRef| -> Vec<f32> {
            let mut p = Project::clone(&k.app.project());
            let music = k.music.id;
            for t in &mut p.seq_mut(s.id).unwrap().audio {
                Arc::make_mut(t).clips.retain(|c| c.id != music)
            }
            let q = p.active().unwrap().clone();
            let mut x = vec![0f32; 48000 * 20 * 2];
            pn_audio::OfflineMix::new(&Arc::new(p), &q, 48000, k.app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
            x
        };
        let before = mix(&was);
        call(&k.app, "audio_process", json!({"op": "checkerboard", "clips": [a.id], "by": "speaker"}));
        let q = k.seq();
        let names: Vec<&str> = q.audio.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names[..3], ["安娜", "Bo", "Cy"], "{what}: {names:?}");
        for w in pn_speech::timeline::said(&k.app.project(), &q, false) {
            let t = q.audio.iter().find(|t| t.id == w.track).unwrap();
            let there = was.clip(a.id).unwrap();
            assert_eq!(t.name, ["安娜", "Bo", "Cy"][who(there.source_time(w.start)) as usize - 1], "{what}: '{}' at {}", w.text, w.start.secs());
        }
        let after = mix(&q);
        let (at, worst) = before.iter().zip(&after).map(|(a, b)| (a - b).abs()).enumerate().fold((0, 0f32), |m, (i, d)| if d > m.1 { (i, d) } else { m });
        println!("{what}: {worst} at {:.3} s", at as f64 / 96000.0);
        assert!(worst < 1e-3, "{what}: {worst} at {:.3} s", at as f64 / 96000.0);
        k.undo();
        assert_eq!(k.seq(), was, "{what}: one step");
    }
}
/// What ripples behind a caption that spans what is closed goes along too.
#[test]
fn a_ripple_under_a_caption_moves_those_behind_it() {
    captions_follow(&|c: &dyn Fn(Id) -> String, v: &[Id], _: &[Id]| {
        vec![
            ("the first is trimmed under its last caption", "trim", json!({"op": "ripple", "clip": c(v[0]), "edge": "tail", "delta": -2.0})),
            ("the first is twice as fast", "speed", json!({"op": "set", "clips": [c(v[0])], "percent": 200})),
        ]
    });
}
/// What a ripple takes of the captions of its clip is told, nothing is left behind, and a clip that is faster has its captions where their words are.
#[test]
fn what_a_ripple_takes_of_captions_is_told() {
    let _g = ONE.lock();
    let k = kit("captions told");
    call(&k.app, "edit", json!({"op": "split", "tracks": ["V1"], "at": 6.0}));
    for (t, d, w) in [(0.6, 2.0, "一"), (3.0, 2.5, "二"), (5.5, 0.4, "三"), (7.0, 2.0, "四")] {
        call(&k.app, "subtitle", json!({"op": "add", "text": w, "at": t, "dur": d}));
    }
    call(&k.app, "subtitle", json!({"op": "link", "track": "S1"}));
    let q = k.seq();
    let v = format!("clip:{}", q.video[0].clips[0].id);
    let at = |s: &Sequence| s.subs[0].clips.iter().map(|c| (c.gen_params.text("text").to_string(), (c.start.secs() * 100.0).round() / 100.0, (c.end().secs() * 100.0).round() / 100.0)).collect::<Vec<_>>();
    let is = |v: &[(&str, f64, f64)]| v.iter().map(|x| (x.0.to_string(), x.1, x.2)).collect::<Vec<_>>();
    let o = call(&k.app, "trim", json!({"op": "ripple", "clip": v, "edge": "tail", "delta": -2.0}));
    assert_eq!(at(&k.seq()), is(&[("一", 0.6, 2.6), ("二", 3.0, 4.0), ("四", 5.0, 7.0)]));
    assert!(o["ripple"]["captions"] == json!({"shortened": 1, "removed": 1}) && o["ripple"]["stayed"] == json!([]) && o["warnings"].is_null(), "{o}");
    k.undo();
    assert_eq!(k.seq(), q);
    let o = call(&k.app, "trim", json!({"op": "ripple", "clip": v, "edge": "head", "delta": 1.0}));
    assert_eq!(at(&k.seq()), is(&[("一", 0.0, 1.6), ("二", 2.0, 4.52), ("三", 4.52, 4.92), ("四", 6.0, 8.0)]), "{o}");
    k.undo();
    for (percent, want) in [(200, [("一", 0.3, 1.3), ("二", 1.5, 2.75), ("三", 2.75, 2.95), ("四", 4.0, 6.0)]), (50, [("一", 1.2, 5.2), ("二", 6.0, 11.0), ("三", 11.0, 11.8), ("四", 13.0, 15.0)])] {
        let o = call(&k.app, "speed", json!({"op": "set", "clips": [v], "percent": percent}));
        let frame = q.rate.frame_dur().secs();
        let now = at(&k.seq());
        assert!(now.len() == 4 && now.iter().zip(&want).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() <= frame && (a.2 - b.2).abs() <= frame), "{percent} %: {now:?} ({o})");
        assert!(o["warnings"].is_null() && o["ripple"]["stayed"] == json!([]), "{o}");
        k.undo();
        assert_eq!(k.seq(), q, "one step");
    }
    // a ramp of a picture whose sound is another recording and keeps its speed: the captions stay with the sound, and end where it ends
    let o = call(&k.app, "speed", json!({"op": "ramp", "clip": v, "segments": [{"part": 0.5, "percent": 200}, {"part": 0.5, "percent": 100}], "smooth": 0}));
    let now = at(&k.seq());
    assert_eq!(now, is(&[("一", 0.6, 2.6), ("二", 3.0, 4.48), ("四", 5.48, 7.48)]), "{o}");
    k.undo();
    // links that are ignored: the captions are nobody's
    let o = call(&k.app, "trim", json!({"op": "ripple", "clip": v, "edge": "tail", "delta": -2.0, "linked": false}));
    assert!(o["ripple"]["captions"].is_null() && k.seq().subs[0].clips[..3] == q.subs[0].clips[..3], "{o}");
}
/// sub-link-convert, "linked move preserves offset", as a property: whatever moves the clip as a whole (moves, ripples before it, inserts in front of it, another
/// place in the order), its captions stay as far from its head as they were (judged on fcab7fa9).
#[test]
fn whatever_moves_a_clip_moves_its_captions() {
    captions_follow(&|c: &dyn Fn(Id) -> String, v: &[Id], s: &[Id]| {
        vec![
            ("moved by its sound", "edit", json!({"op": "move", "clips": [c(s[2])], "dt": 3.2})),
            ("two moved", "edit", json!({"op": "move", "clips": [c(v[1]), c(v[2])], "dt": 7.0})),
            ("the first ripples away", "edit", json!({"op": "ripple_delete", "clips": [c(v[0])]})),
            ("the second ripples away", "edit", json!({"op": "ripple_delete", "clips": [c(v[1])]})),
            ("time is opened", "edit", json!({"op": "insert_gap", "at": 6.0, "dur": 2.0})),
            ("the first is trimmed with a ripple", "trim", json!({"op": "ripple", "clip": c(v[0]), "edge": "tail", "delta": -0.2})),
            ("another place in the order", "edit", json!({"op": "swap", "clips": [c(v[0]), c(v[1])]})),
            ("moved between", "edit", json!({"op": "move", "clips": [c(v[2])], "to": 0.0, "mode": "insert"})),
            ("the first is trimmed behind its last caption", "trim", json!({"op": "ripple", "clip": c(v[0]), "edge": "tail", "delta": -0.4})),
            ("the second is trimmed at its head", "trim", json!({"op": "ripple", "clip": c(v[1]), "edge": "head", "delta": 0.3})),
            ("an insert before all", "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s"}, "mode": "insert", "at": 0.0})),
        ]
    });
}
type Edits<'a> = &'a dyn Fn(&dyn Fn(Id) -> String, &[Id], &[Id]) -> Vec<(&'static str, &'static str, Value)>;
fn captions_follow(edits: Edits) {
    let _g = ONE.lock();
    let k = kit("captions property");
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    // three clips in a row of the talk, each with captions of its own
    for t in [6.0, 12.0] {
        call(&k.app, "edit", json!({"op": "split", "tracks": ["V1"], "at": t}));
    }
    for (t, d, w) in [(0.6, 2.0, "一"), (3.0, 2.5, "二"), (6.4, 1.5, "三"), (9.0, 2.0, "四"), (12.5, 2.0, "五"), (16.0, 3.0, "六")] {
        call(&k.app, "subtitle", json!({"op": "add", "text": w, "at": t, "dur": d}));
    }
    let o = call(&k.app, "subtitle", json!({"op": "link", "track": "S1"}));
    assert_eq!(o["linked"], 6, "{o}");
    let q = k.seq();
    let heads = |s: &Sequence| -> std::collections::HashMap<Id, Time> { s.audio[0].clips.iter().filter(|c| c.link != 0).map(|c| (c.link, c.start)).collect() };
    let offsets = |s: &Sequence| -> std::collections::BTreeMap<String, (Time, Time)> {
        let h = heads(s);
        s.subs[0].clips.iter().map(|c| (c.gen_params.text("text").to_string(), (h.get(&c.link).map_or(Time(-1), |t| c.start - *t), c.dur))).collect()
    };
    let was = offsets(&q);
    assert!(was.len() == 6 && was.values().all(|x| x.0 >= Time::ZERO), "{was:?}");
    let v: Vec<Id> = q.video[0].clips.iter().map(|c| c.id).collect();
    let s: Vec<Id> = q.audio[0].clips.iter().map(|c| c.id).collect();
    assert_eq!((v.len(), s.len()), (3, 3));
    let cl = |i: Id| format!("clip:{i}");
    let mut wrong = vec![];
    for (what, tool, args) in edits(&cl, &v, &s) {
        match k.app.call(&Ctx::none(), tool, args.clone()) {
            Err(e) => panic!("{what}: {e:#}"),
            Ok(_) => {
                let n = k.seq();
                let now = offsets(&n);
                let (hw, hn) = (heads(&q), heads(&n));
                let moved = hw.iter().filter(|(l, t)| hn.get(l).is_some_and(|x| x != *t)).count();
                println!("{what}: {moved} moved");
                for (w, x) in &now {
                    // (what became of the captions of the clip that was made faster or trimmed is not asked)
                    let own: &[&str] = if what.starts_with("the first is trimmed under") || what.ends_with("fast") { &["一", "二"] } else if what.starts_with("the second is trimmed at its head") { &["三", "四"] } else { &[] };
                    if own.contains(&&**w) {
                        continue;
                    }
                    let want = was[w];
                    if *x != want {
                        wrong.push(format!("{what}: {w} is {:.2} s behind the head of its clip, it was {:.2}", x.0.secs(), want.0.secs()))
                    }
                }
                k.undo();
                assert_eq!(k.seq(), q, "{what}");
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
/// sub-link-convert: a clip that is copied takes its captions along as captions of the copy, as far from its head, and keeps its own
/// (judged on fcab7fa9).
#[test]
fn copies_of_a_clip_have_captions_of_their_own() {
    let _g = ONE.lock();
    let k = kit("captions copies");
    call(&k.app, "track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    for (t, d, w) in [(0.6, 2.0, "一"), (4.0, 2.5, "二"), (9.0, 2.0, "三")] {
        call(&k.app, "subtitle", json!({"op": "add", "text": w, "at": t, "dur": d}));
    }
    call(&k.app, "subtitle", json!({"op": "link", "track": "S1"}));
    let q = k.seq();
    let (v, a) = (q.video[0].clips[0].clone(), q.audio[0].clips[0].clone());
    let words = |s: &Sequence, link: Id, head: Time| -> Vec<(String, Time, Time)> { s.subs.iter().flat_map(|t| &t.clips).filter(|c| c.link == link).map(|c| (c.gen_params.text("text").to_string(), c.start - head, c.dur)).collect() };
    let own = words(&q, a.link, a.start);
    assert_eq!(own.len(), 3);
    // the same, 40 s later
    for (tool, args) in [("edit", json!({"op": "duplicate", "clips": [format!("clip:{}", v.id)], "dt": 40.0})), ("edit", json!({"op": "copy", "clips": [format!("clip:{}", v.id)]}))] {
        call(&k.app, tool, args.clone());
        if args["op"] == "copy" {
            call(&k.app, "edit", json!({"op": "paste", "at": 40.0}));
        }
        let s = k.seq();
        let copy = s.audio.iter().flat_map(|t| &t.clips).find(|c| c.start == Time::SECOND * 40).unwrap_or_else(|| panic!("{args}: {:?}", s.audio.iter().map(|t| t.clips.iter().map(|c| c.start.secs()).collect::<Vec<_>>()).collect::<Vec<_>>())).clone();
        println!("{args}: {:?}", words(&s, copy.link, copy.start));
        assert!(copy.link != 0 && copy.link != a.link, "{args}");
        assert_eq!(words(&s, copy.link, copy.start), own, "{args}");
        assert_eq!(words(&s, a.link, a.start), own, "{args}: those of the clip stay");
        k.undo();
        if args["op"] == "copy" && k.seq() != q {
            k.undo();
        }
        assert_eq!(k.seq(), q, "{args}");
    }
}
