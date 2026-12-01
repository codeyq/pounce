//! Transcripts in projects: damaged ones are made sound when a file is opened, edits that would damage one are refused, and what a newer version
//! says about words is not lost.
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

fn word(a: i64, b: i64, t: &str) -> Word {
    Word::new(Time::from_scale(a, 1000), Time::from_scale(b, 1000), t)
}
fn project(t: Vec<Transcript>) -> (Project, Id) {
    let mut p = Project::default();
    let info = MediaInfo {
        duration: Time::SECOND * 60,
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: Time::SECOND * 60, ..Default::default() }],
        ..Default::default()
    };
    let id = p.add_media(MediaItem {
        name: "talk".into(),
        path: "/talk.wav".into(),
        info,
        transcripts: t.into_iter().map(Arc::new).collect(),
        ..Default::default()
    });
    (p, id)
}
fn good() -> Transcript {
    Transcript {
        language: "en".into(),
        source: "apple".into(),
        speakers: vec![Speaker { id: 1, name: "Anna".into(), ..Default::default() }],
        words: vec![word(0, 400, "Hello,"), Word { speaker: 1, confidence: 0.5, ..word(400, 900, "world.") }],
        ..Default::default()
    }
}
#[test]
fn files_keep_every_word() {
    let (p, id) = project(vec![good()]);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let v = serde_json::to_value(&p).unwrap();
    let back: Project = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(back.media[&id].transcripts, p.media[&id].transcripts);
    // nothing of it in files without any
    let (plain, _) = project(vec![]);
    let s = serde_json::to_string(&plain).unwrap();
    assert!(!s.contains("transcripts"), "{s}");
}
#[test]
fn damaged_transcripts_are_made_sound() {
    let mut t = good();
    t.words = vec![
        word(900, 100, "backwards"),
        word(0, 700, "long"),
        word(500, 800, "over"),
        word(5, 6, " "),
        Word { speaker: 9, confidence: f32::NAN, ..word(1000, 1200, "who") },
    ];
    t.speakers.push(Speaker { id: 1, name: "again".into(), ..Default::default() });
    t.speakers.push(Speaker::default());
    let (mut p, id) = project(vec![]);
    let damaged = [t, good(), Transcript { language: "ja".into(), words: vec![word(0, 1, "あ")], ..Default::default() }];
    // media that are added are brought inside the limits at once
    p.media_mut(id).unwrap().transcripts = damaged.into_iter().map(Arc::new).collect();
    assert!(validate::validate(&p).iter().any(|e| e.contains("transcript")), "{:?}", validate::validate(&p));
    validate::repair(&mut p);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let v = &p.media[&id].transcripts;
    assert_eq!(v.iter().map(|t| t.language.as_str()).collect::<Vec<_>>(), ["en", "ja"], "one per language");
    let text: Vec<&str> = v[0].words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(text, ["long", "over", "backwards", "who"]);
    assert_eq!((v[0].speakers.len(), v[0].words[3].speaker, v[0].words[3].confidence), (1, 0, 0.0));
}
#[test]
fn edits_that_damage_one_are_noticed() {
    let (p, id) = project(vec![good()]);
    let mut q = p.clone();
    let m = q.media_mut(id).unwrap();
    Arc::make_mut(&mut m.transcripts[0]).words[1].end = Time::ZERO;
    assert!(!validate::surely_sound(&p, &q));
    assert!(!validate::validate_edit(&p, &q).is_empty());
    // an honest one passes without the full check
    let mut q = p.clone();
    Arc::make_mut(&mut q.media_mut(id).unwrap().transcripts[0]).words[1].text = "World!".into();
    assert!(validate::surely_sound(&p, &q) && validate::validate_edit(&p, &q).is_empty());
}
#[test]
fn a_newer_version_may_say_more() {
    let (p, id) = project(vec![good()]);
    let mut v = serde_json::to_value(&p).unwrap();
    let t = &mut v["media"][id.to_string()]["transcripts"][0];
    t["mood"] = serde_json::json!("calm");
    t["words"][0].as_array_mut().unwrap().extend([
        serde_json::json!(0.5),
        serde_json::json!(0),
        serde_json::json!(false),
        serde_json::json!({"pitch": 120}),
    ]);
    let back: Project = serde_json::from_value(v).unwrap();
    assert_eq!(back.media[&id].transcripts[0].words.len(), 2);
    assert_eq!(back.media[&id].transcripts[0].words[0].text, "Hello,");
}

/// A file that was cut begins later: what is said in it moves along, what is said elsewhere goes.
#[test]
fn a_part_of_the_recording_has_its_part_of_the_words() {
    let ms = |n| Time::from_scale(n, 1000);
    let mut t = good();
    t.fingerprint = 7;
    t.words.push(word(1000, 1500, "later"));
    t.part(ms(300), ms(1200));
    let v: Vec<_> = t.words.iter().map(|w| (w.start, w.end, w.text.as_str())).collect();
    assert_eq!(v, [(ms(0), ms(100), "Hello,"), (ms(100), ms(600), "world."), (ms(700), ms(900), "later")]);
    assert_eq!(t.fingerprint, 0, "of no known file");
    t.part(ms(100), ms(600));
    assert_eq!(t.words.len(), 1);
    let (p, _) = project(vec![t]);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
}
/// Projects that come together: what was heard in the same file comes along, words that are here stay and are told.
#[test]
fn merged_projects_keep_what_was_heard() {
    let ja = Transcript { language: "ja".into(), words: vec![word(0, 100, "あ")], ..Default::default() };
    let (mut here, id) = project(vec![good()]);
    let mut other = good();
    other.words[0].text = "Hallo,".into();
    let (there, _) = project(vec![other, ja.clone()]);
    let r = merge::absorb(&mut here, there, "x");
    assert_eq!((r.media_shared, r.media_added.len()), (1, 0));
    assert_eq!(here.media[&id].transcripts, [Arc::new(good()), Arc::new(ja)]);
    assert!(r.left_out.iter().any(|l| l.starts_with("1 transcripts")), "{:?}", r.left_out);
    assert_eq!(validate::validate(&here), Vec::<String>::new());
    // the same words are nothing to tell
    let (there, _) = project(vec![good()]);
    assert_eq!(merge::absorb(&mut here, there, "y").left_out, Vec::<String>::new());
}
