//! An hour of speech: what the panel and the commands do with it, timed. Run with --nocapture for the numbers.
use pn_base::*;
use pn_model::*;
use pn_speech::captions::{self, Rules};
use pn_speech::{breaks, filler, rules, search, timeline};
use std::sync::Arc;
use std::time::Instant;

fn ms(v: i64) -> Time {
    Time::from_scale(v, 1000)
}
/// Ten thousand words, every fiftieth a filler, sentences of twelve.
fn talk() -> (Project, Id) {
    let r = FrameRate::new(25, 1);
    let vocabulary = [
        "valley", "light", "summit", "before", "the", "road", "we", "had", "driven", "night", "sea", "wind", "and", "nobody", "forgot",
        "city",
    ];
    let words: Vec<Word> = (0..10_000i64)
        .map(|i| {
            let at = i * 360;
            let text = if i % 50 == 25 {
                "um,".to_string()
            } else {
                format!("{}{}", vocabulary[(i * 7 % 16) as usize], if i % 12 == 11 { "." } else { "" })
            };
            Word { confidence: 0.9, ..Word::new(ms(at), ms(at + 300), &text) }
        })
        .collect();
    let d = Time::SECOND * 3600;
    let mut p = Project::default();
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream {
            codec: "h264".into(),
            width: 64,
            height: 64,
            rate: r,
            frames: 90_000,
            duration: d,
            par: 1.0,
            ..Default::default()
        }],
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        ..Default::default()
    };
    let m = p.add_media(MediaItem {
        name: "talk".into(),
        path: "/talk.mov".into(),
        info,
        transcripts: vec![Arc::new(Transcript { language: "en".into(), words, ..Default::default() })],
        ..Default::default()
    });
    // cut into 600 clips of six seconds
    let mut track = |kind| {
        let clips = (0..600)
            .map(|i| {
                Arc::new(Clip {
                    id: p.new_id(),
                    media: m,
                    link: 1000 + i as u64,
                    start: r.from_frame(i * 150),
                    dur: r.from_frame(150),
                    src_in: r.from_frame(i * 150),
                    ..Default::default()
                })
            })
            .collect();
        Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() })
    };
    let (v, a) = (track(TrackKind::Video), track(TrackKind::Audio));
    p.next_id = p.next_id.max(2000);
    let id = p.add_sequence(Sequence { rate: r, width: 64, height: 64, video: vec![v], audio: vec![a], ..Default::default() });
    p.active_sequence = id;
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    (p, id)
}
fn timed<R>(what: &str, most_ms: u128, f: impl FnOnce() -> R) -> R {
    let t = Instant::now();
    let r = f();
    let took = t.elapsed();
    println!("{what}: {:.1} ms", took.as_secs_f64() * 1e3);
    assert!(took.as_millis() <= most_ms, "{what} took {took:?}");
    r
}
/// The limits are many times what this takes on the reference machine: they catch what grows with the square of the length.
#[test]
fn an_hour_of_speech() {
    let (mut p, id) = talk();
    let s = p.seq(id).unwrap().clone();
    let w = timed("words of the timeline", 300, || timeline::said(&p, &s, true));
    assert!(w.len() > 9_900, "{}", w.len());
    let hits = timed("search", 300, || search::Index::of(&w).find("the wind", false).len());
    let near = timed("fuzzy search", 1500, || search::Index::of(&w).find("nobodi the wind", true).len());
    assert!(hits > 0 && near > 0);
    let found = timed("fillers", 300, || filler::find(&w, &filler::tongues(&p), true, true, &[]));
    assert!(found.len() >= 199, "{}", found.len());
    let cuts: Vec<Time> = s.video[0].clips.iter().map(|c| c.start).collect();
    let caps = timed("captions", 4000, || captions::make(&w, &cuts, s.rate, &Rules::of("en")));
    assert!(caps.len() > 800);
    let list: Vec<rules::Cap> = caps.iter().map(|c| rules::Cap { id: 0, start: c.start, end: c.end, text: c.text.clone() }).collect();
    timed("rules", 1000, || rules::check(&list, &cuts, s.rate, &|_: &str| Rules::of("en"), &[]));
    timed("lines", 300, || list.iter().filter(|c| breaks::lines(&c.text, None, 42.0, 2, false).is_some()).count());
    let chosen: Vec<usize> = found.iter().flat_map(|f| f.from..f.to).collect();
    let parts = timed("cuts", 1500, || timeline::parts(&s, &w, &chosen));
    let took = timed("ripple of all of them", 4000, || timeline::take_out(&mut p, id, &parts, true).unwrap());
    assert!(took.len() >= 190);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let json = timed("into the file", 1500, || serde_json::to_vec(&p.media.values().next().unwrap().transcripts).unwrap());
    println!("{} kB for {} words", json.len() / 1024, w.len());
    let back: Vec<Arc<Transcript>> = timed("out of the file", 1500, || serde_json::from_slice(&json).unwrap());
    assert_eq!(back, p.media.values().next().unwrap().transcripts);
}
